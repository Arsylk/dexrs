//! IR utilities of the scan: the use lists of a method's values, straight-line prefixes
//! without a simulation (§4.5 for constructors and exact class-init helpers), and what a
//! `Class` value may denote (§4.2, §4.3).

use std::cell::RefCell;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::rc::Rc;

use dexrs_ir::{
    BlockId, ConstValue, Def, DomTree, InstId, InvokeTarget, MethodIr, Op, TypeHint, ValueId,
};
use dexrs_model::{Program, ProtoId, Symbols, TypeId};

use crate::prefix::{can_throw, handler_always_throws};

/// Where a value is used: an instruction, or the terminator of a block.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Use {
    /// An instruction reads the value.
    Inst(InstId),
    /// A block's terminator reads the value.
    Term(BlockId),
}

/// The uses of every value of one method.
#[derive(Debug, Default)]
pub(crate) struct Uses {
    of: Vec<Vec<Use>>,
}

impl Uses {
    /// The use lists of `ir`, one pass over its instructions and terminators.
    pub(crate) fn new(ir: &MethodIr) -> Self {
        let mut of: Vec<Vec<Use>> = vec![Vec::new(); ir.values.len()];
        for b in ir.block_ids() {
            for (i, inst) in ir.insts_of(b) {
                for v in ir.uses_of(inst) {
                    if let Some(list) = of.get_mut(v.index()) {
                        list.push(Use::Inst(i));
                    }
                }
            }
            if let Some(block) = ir.block(b) {
                for v in block.term.uses().into_iter().flatten() {
                    if let Some(list) = of.get_mut(v.index()) {
                        list.push(Use::Term(b));
                    }
                }
            }
        }
        Self { of }
    }

    /// The uses of `v`.
    pub(crate) fn of(&self, v: dexrs_ir::ValueId) -> &[Use] {
        self.of.get(v.index()).map_or(&[], Vec::as_slice)
    }
}

/// The loop headers of `ir`: blocks with a predecessor they dominate, indexed by block.
pub(crate) fn loop_headers(ir: &MethodIr) -> Vec<bool> {
    let dom = DomTree::new(ir);
    ir.block_ids()
        .map(|me| {
            ir.block(me)
                .is_some_and(|b| b.preds.iter().any(|p| dom.dominates(me, p.block)))
        })
        .collect()
}

/// A straight-line prefix computed without a simulation (§4.5).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct StraightPrefix {
    /// The instructions of the prefix, phis and exceptions excluded, in order.
    pub insts: Vec<InstId>,
    /// Whether the prefix reaches a `Return`.
    pub returns: bool,
}

/// The straight-line prefix of `ir` without a simulation: from the entry block through
/// single normal successors that have no other normal predecessor and head no loop, up to
/// the first `If`, `Switch`, `Return`, `Throw` or `Unreachable`.
///
/// With `cut_at_catch`, an instruction that can throw and has a catch edge to a handler
/// that can complete normally ends the prefix before it (a constructor's prefix, which
/// nothing simulates). Without it, the walk follows the blocks only (the path an exact
/// class-init helper ran, which reached its return).
pub(crate) fn straight_prefix(ir: &MethodIr, cut_at_catch: bool) -> StraightPrefix {
    let headers = loop_headers(ir);
    let mut out = StraightPrefix::default();
    let mut visited = BTreeSet::new();
    let mut block = ir.entry;
    loop {
        if !visited.insert(block) {
            return out;
        }
        let Some(b) = ir.block(block) else {
            return out;
        };
        let catches = !b.catches.is_empty();
        for &i in &b.insts {
            let Some(inst) = ir.inst(i) else { continue };
            if inst.op.is_phi() || inst.op.is_exception() {
                continue;
            }
            if cut_at_catch
                && catches
                && can_throw(&inst.op)
                && !b
                    .catches
                    .iter()
                    .all(|c| handler_always_throws(ir, c.handler))
            {
                return out;
            }
            out.insts.push(i);
        }
        match b.term {
            dexrs_ir::Terminator::Goto(next) => {
                let normal_preds = ir
                    .block(next)
                    .map_or(0, |n| n.preds.iter().filter(|p| !p.edge.is_catch()).count());
                if normal_preds != 1 || headers.get(next.index()).copied().unwrap_or(true) {
                    return out;
                }
                block = next;
            }
            dexrs_ir::Terminator::Return(_) => {
                out.returns = true;
                return out;
            }
            _ => return out,
        }
    }
}

/// What a `Class` value may denote (§4.2, §4.3): one class, a class and its subtypes, every
/// class, or no program class.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) enum Denote {
    /// No program class (a primitive's `TYPE`, an array class).
    Nothing,
    /// This class (`const-class`, `Class.forName` with a constant name).
    One(TypeId),
    /// This type and every program class that is its subtype (`getClass()` on a value of
    /// static type T).
    Sub(TypeId),
    /// Any class.
    All,
}

impl Denote {
    /// The least denotation that covers both.
    pub(crate) fn join(self, other: Self) -> Self {
        match (self, other) {
            (Self::Nothing, x) | (x, Self::Nothing) => x,
            (a, b) if a == b => a,
            _ => Self::All,
        }
    }
}

/// The most definitions a denotation trace follows (phis and casts).
const TRACE_LIMIT: usize = 64;

/// The definition of `v` as an instruction of `ir`, with its id.
pub(crate) fn def_inst(ir: &MethodIr, v: dexrs_ir::ValueId) -> Option<(InstId, &dexrs_ir::Inst)> {
    match ir.value(v)?.def {
        Def::Inst(i) => ir.inst(i).map(|inst| (i, inst)),
        _ => None,
    }
}

/// The method an invoke names, borrowed from the symbols (no allocation).
#[derive(Clone, Copy, Debug)]
pub(crate) struct Callee<'p> {
    /// The class the reference names.
    pub class: &'p str,
    /// The method's name.
    pub name: &'p str,
    /// Its prototype.
    pub proto: ProtoId,
    /// The parameter types, in order.
    pub params: &'p [TypeId],
    /// The return type.
    pub ret: TypeId,
}

impl Callee<'_> {
    /// Whether the descriptor is `(params)ret`.
    pub(crate) fn is(&self, s: &Symbols, params: &[&str], ret: &str) -> bool {
        self.params.len() == params.len()
            && s.type_desc(self.ret) == ret
            && self
                .params
                .iter()
                .zip(params)
                .all(|(&t, &d)| s.type_desc(t) == d)
    }
}

/// The method an invoke names.
pub(crate) fn invoke_names<'p>(
    program: &'p Program<'_>,
    target: InvokeTarget,
) -> Option<Callee<'p>> {
    let m = target.method()?;
    let s = program.symbols();
    let sym = s.get_method(m)?;
    let proto = s.get_proto(sym.proto)?;
    Some(Callee {
        class: s.type_desc(sym.class),
        name: s.get_string(sym.name)?,
        proto: sym.proto,
        params: &proto.params,
        ret: proto.ret,
    })
}

/// The method descriptors a scan has needed, built once per prototype (the JDK table and the
/// read-only list are keyed by descriptor).
#[derive(Debug, Default)]
pub(crate) struct Descs {
    map: RefCell<HashMap<ProtoId, Rc<str>>>,
}

impl Descs {
    /// The descriptor of prototype `p`.
    pub(crate) fn of(&self, s: &Symbols, p: ProtoId) -> Rc<str> {
        if let Some(d) = self.map.borrow().get(&p) {
            return Rc::clone(d);
        }
        let d: Rc<str> = Rc::from(s.proto_descriptor(p));
        self.map.borrow_mut().insert(p, Rc::clone(&d));
        d
    }
}

/// What the first instruction of a `<clinit>` simulation's prefix that the simulation could
/// not evaluate exactly and that may write memory makes stale (§4.5): after it, what the
/// simulation reads from its heap or its statics may differ from what the program reads.
#[derive(Debug, Default)]
pub(crate) struct Stale {
    /// The prefix instructions of one method that ran after that instruction.
    pub after: HashSet<InstId>,
    /// The values of those instructions that may depend on memory read after it.
    pub values: HashSet<ValueId>,
}

impl Stale {
    /// Whether instruction `i` ran after the first inexact write.
    pub(crate) fn late(&self, i: InstId) -> bool {
        self.after.contains(&i)
    }

    /// Whether value `v` may be stale.
    pub(crate) fn value(&self, v: ValueId) -> bool {
        self.values.contains(&v)
    }
}

/// Whether an instruction may read memory the simulation keeps (its heap or its statics):
/// a read of an array, a field or a static, or a call, which may read either.
pub(crate) fn reads_memory(op: &Op) -> bool {
    matches!(
        op,
        Op::ArrayGet { .. }
            | Op::ArrayLength { .. }
            | Op::InstanceGet { .. }
            | Op::StaticGet { .. }
            | Op::Invoke { .. }
    )
}

/// Whether an instruction may write memory the simulation keeps: a store into an array, a
/// field or a static, or a call.
pub(crate) fn writes_memory(op: &Op) -> bool {
    matches!(
        op,
        Op::ArrayPut { .. }
            | Op::FillArrayData { .. }
            | Op::InstancePut { .. }
            | Op::StaticPut { .. }
            | Op::Invoke { .. }
    )
}

/// The values of prefix `insts` of `ir` (in execution order) that may depend on memory read
/// at an instruction of `after` (§4.5): such a read makes its value stale, and so does an
/// operand that is. A phi takes the staleness of its arguments; an operand defined outside
/// the prefix counts as stale at a late instruction. `None` when the fuel runs out.
pub(crate) fn stale_values(
    ir: &MethodIr,
    insts: &[InstId],
    after: &HashSet<InstId>,
    fuel: &mut dexrs_ir::Fuel,
) -> Option<HashSet<ValueId>> {
    let mut stale: HashSet<ValueId> = HashSet::new();
    if after.is_empty() {
        return Some(stale);
    }
    let mut computed: HashSet<ValueId> = HashSet::new();
    for &i in insts {
        fuel.consume(1).ok()?;
        let Some(inst) = ir.inst(i) else { continue };
        let Some(dst) = inst.op.dst() else { continue };
        let late = after.contains(&i);
        let mut is_stale = late && reads_memory(&inst.op);
        if !is_stale {
            for v in ir.uses_of(inst) {
                fuel.consume(1).ok()?;
                if operand_stale(ir, v, &stale, &computed, late, 0) {
                    is_stale = true;
                    break;
                }
            }
        }
        computed.insert(dst);
        if is_stale {
            stale.insert(dst);
        }
    }
    Some(stale)
}

/// Whether operand `v` of a prefix instruction may be stale (see [`stale_values`]).
fn operand_stale(
    ir: &MethodIr,
    v: ValueId,
    stale: &HashSet<ValueId>,
    computed: &HashSet<ValueId>,
    late: bool,
    depth: usize,
) -> bool {
    if stale.contains(&v) {
        return true;
    }
    if computed.contains(&v) {
        return false;
    }
    match ir.value(v).map(|x| x.def) {
        Some(Def::Phi(p)) if depth < TRACE_LIMIT => match ir.inst(p).map(|x| x.op) {
            Some(Op::Phi { args, .. }) => ir
                .operands_of(args)
                .iter()
                .any(|&a| operand_stale(ir, a, stale, computed, late, depth + 1)),
            _ => late,
        },
        Some(Def::Param(_)) => false,
        _ => late,
    }
}

/// The static type the bytecode declares for `v`, when it names one.
pub(crate) fn value_type(ir: &MethodIr, v: dexrs_ir::ValueId) -> Option<TypeId> {
    match ir.value(v)?.hint {
        TypeHint::Exact(t) => Some(t),
        _ => None,
    }
}

/// What the `Class` value `v` may denote.
pub(crate) fn denote_class(program: &Program<'_>, ir: &MethodIr, v: dexrs_ir::ValueId) -> Denote {
    let mut seen = BTreeSet::new();
    denote_at(program, ir, v, &mut seen)
}

fn denote_at(
    program: &Program<'_>,
    ir: &MethodIr,
    v: dexrs_ir::ValueId,
    seen: &mut BTreeSet<dexrs_ir::ValueId>,
) -> Denote {
    if !seen.insert(v) || seen.len() > TRACE_LIMIT {
        return Denote::All;
    }
    let Some(value) = ir.value(v) else {
        return Denote::All;
    };
    let inst = match value.def {
        Def::Inst(i) | Def::Phi(i) => ir.inst(i),
        _ => None,
    };
    let Some(inst) = inst else {
        return Denote::All;
    };
    let s = program.symbols();
    match inst.op {
        Op::Const {
            value: ConstValue::Class(t),
            ..
        } => {
            if s.is_class(t) {
                Denote::One(t)
            } else {
                Denote::Nothing
            }
        }
        Op::CheckCast { obj, .. } => denote_at(program, ir, obj, seen),
        Op::Phi { args, .. } => {
            let mut d = Denote::Nothing;
            for &a in ir.operands_of(args) {
                d = d.join(denote_at(program, ir, a, seen));
                if d == Denote::All {
                    break;
                }
            }
            d
        }
        Op::StaticGet { field, .. } => {
            // The primitive classes (`Integer.TYPE` and the others) denote no program class.
            let Some(fs) = field.field().and_then(|f| s.get_field(f)) else {
                return Denote::All;
            };
            let name = s.get_string(fs.name).unwrap_or("");
            if name == "TYPE"
                && s.type_desc(fs.ty) == "Ljava/lang/Class;"
                && program.is_framework(fs.class)
            {
                Denote::Nothing
            } else {
                Denote::All
            }
        }
        Op::Invoke {
            target, args, dst, ..
        } if dst == Some(v) => {
            let Some(callee) = invoke_names(program, target) else {
                return Denote::All;
            };
            let args = ir.operands_of(args);
            let get_class = callee.name == "getClass" && callee.is(s, &[], "Ljava/lang/Class;");
            match (callee.class, callee.name) {
                _ if get_class => match args.first() {
                    Some(&r) => match value_type(ir, r) {
                        Some(t) if s.is_class(t) => Denote::Sub(t),
                        Some(t) if s.is_array(t) => Denote::Nothing,
                        _ => Denote::All,
                    },
                    None => Denote::All,
                },
                ("Ljava/lang/Class;", "forName") => match args.first() {
                    Some(&n) => match const_class_name(program, ir, n) {
                        ClassName::Known(t) => Denote::One(t),
                        ClassName::Other => Denote::Nothing,
                        ClassName::Computed => Denote::All,
                    },
                    None => Denote::All,
                },
                _ => Denote::All,
            }
        }
        _ => Denote::All,
    }
}

/// What a constant class name names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ClassName {
    /// A class the program's symbols know.
    Known(TypeId),
    /// A name that denotes no program class (an array, a class nothing references).
    Other,
    /// Not a constant string.
    Computed,
}

/// What the class named by the constant string `v` (a `Class.forName` binary name such as
/// `a.b.C$D` or `[I`) is.
pub(crate) fn const_class_name(
    program: &Program<'_>,
    ir: &MethodIr,
    v: dexrs_ir::ValueId,
) -> ClassName {
    let Some(units) = ir.const_string(program.symbols(), v) else {
        return ClassName::Computed;
    };
    let Ok(name) = String::from_utf16(&units) else {
        return ClassName::Other;
    };
    if name.starts_with('[') {
        return ClassName::Other;
    }
    let desc = format!("L{};", name.replace('.', "/"));
    program
        .symbols()
        .lookup_type(&desc)
        .map_or(ClassName::Other, ClassName::Known)
}

/// What the reflective member value `v` (a `Method`, `Field` or `Constructor`) was looked up
/// on: the denotation of the `Class` value of the `getMethod`, `getDeclaredMethod`,
/// `getField`, `getDeclaredField`, `getConstructor` or `getDeclaredConstructor` call that
/// defines it, every class otherwise.
pub(crate) fn denote_member(program: &Program<'_>, ir: &MethodIr, v: dexrs_ir::ValueId) -> Denote {
    let mut cur = v;
    for _ in 0..TRACE_LIMIT {
        let Some((_, inst)) = def_inst(ir, cur) else {
            return Denote::All;
        };
        match inst.op {
            Op::CheckCast { obj, .. } => cur = obj,
            Op::Invoke { target, args, .. } => {
                let Some(callee) = invoke_names(program, target) else {
                    return Denote::All;
                };
                let args = ir.operands_of(args);
                return match (callee.class, callee.name) {
                    (
                        "Ljava/lang/Class;",
                        "getMethod"
                        | "getDeclaredMethod"
                        | "getField"
                        | "getDeclaredField"
                        | "getConstructor"
                        | "getDeclaredConstructor",
                    ) => args
                        .first()
                        .map_or(Denote::All, |&c| denote_class(program, ir, c)),
                    (
                        "Ljava/lang/invoke/MethodHandles$Lookup;",
                        "findVirtual"
                        | "findStatic"
                        | "findSpecial"
                        | "findConstructor"
                        | "findGetter"
                        | "findSetter"
                        | "findStaticGetter"
                        | "findStaticSetter"
                        | "findVarHandle"
                        | "findStaticVarHandle",
                    ) => args
                        .get(1)
                        .map_or(Denote::All, |&c| denote_class(program, ir, c)),
                    (
                        "Ljava/lang/invoke/MethodHandles$Lookup;",
                        "unreflect"
                        | "unreflectSpecial"
                        | "unreflectConstructor"
                        | "unreflectGetter"
                        | "unreflectSetter"
                        | "unreflectVarHandle",
                    ) => args
                        .get(1)
                        .map_or(Denote::All, |&m| denote_member(program, ir, m)),
                    _ => Denote::All,
                };
            }
            _ => return Denote::All,
        }
    }
    Denote::All
}

/// Whether `v` is defined by a `const-string` (or holds a constant string's value through
/// casts).
pub(crate) fn is_const_string(program: &Program<'_>, ir: &MethodIr, v: dexrs_ir::ValueId) -> bool {
    let mut cur = v;
    for _ in 0..TRACE_LIMIT {
        if ir.const_string(program.symbols(), cur).is_some() {
            return true;
        }
        match def_inst(ir, cur) {
            Some((_, inst)) => match inst.op {
                Op::CheckCast { obj, .. } => cur = obj,
                _ => return false,
            },
            None => return false,
        }
    }
    false
}

/// Whether `v` is the `int` constant `k`.
pub(crate) fn is_const_int(ir: &MethodIr, v: dexrs_ir::ValueId, k: i32) -> bool {
    matches!(
        def_inst(ir, v).map(|(_, i)| i.op),
        Some(Op::Const { value: ConstValue::I32(x), .. }) if x == k
    )
}

/// The values that are `this` in a constructor or instance method: its first parameter and
/// the casts of it.
pub(crate) fn this_values(ir: &MethodIr) -> BTreeSet<dexrs_ir::ValueId> {
    let mut out = BTreeSet::new();
    let Some(&this) = ir.params.first() else {
        return out;
    };
    out.insert(this);
    let uses = Uses::new(ir);
    let mut work = vec![this];
    while let Some(v) = work.pop() {
        for u in uses.of(v) {
            if let Use::Inst(i) = *u {
                if let Some(Op::CheckCast { dst, .. }) = ir.inst(i).map(|x| x.op) {
                    if out.insert(dst) {
                        work.push(dst);
                    }
                }
            }
        }
    }
    out
}
