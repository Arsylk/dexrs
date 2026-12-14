//! Inference over one method: the constraints of `docs/TYPES.md` §3, the solver of §4
//! with its repairs and defaults, and the table of §5.
//!
//! Two planes are solved. The reference plane computes the class, array, generic or
//! type-variable type of every reference value forward from its definition (a phi's
//! operands joined through the hierarchy, an array read through the array's type, a call
//! or field read through its generic declaration with the receiver's type arguments
//! substituted). The primitive plane gives every value and every constant use a
//! candidate set and adds the constraints in priority order: what the definitions and
//! hints prove, then the phi joins, then the declared types of debug locals, then what
//! each use requires. A constraint that would leave a set empty is rejected and becomes
//! a repair (a conversion at the use or at the merge) or, when none applies, `Bottom`.
//! Defaults then decide what is still open.

mod nullness;
mod refs;
mod solver;

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, VecDeque};

use dexrs_ir::{
    BinOp, Block, Cond, ConstValue, ElemKind, ExternId, FieldTarget, Fuel, InstId, InvokeKind,
    InvokeTarget, LocalBinding, MethodIr, NumKind, Op, Terminator, TypeHint, ValueId,
};
use dexrs_model::{AccessFlags, Prim, Program, Symbols, TypeId};

use crate::declared::DeclaredTypes;
use crate::lattice::{Candidates, MAX_TYPE_DEPTH, Nullability, Type, TypeVarOwner};
use crate::sigs::{GenericScope, UnitSignatures};
use crate::table::{Conversion, LocalCopy, Marks, Repair, RepairKind, TypeTable, UseAt, UseSite};

use solver::{Con, Solver};

/// The most work units one inference spends, whatever the fuel: a bound on hostile
/// input when the fuel is unlimited.
const HARD_LIMIT: u64 = 1 << 25;

/// Priority levels of the constraints.
const DEFS: usize = 0;
const LOGIC: usize = 1;
const JOINS: usize = 2;
const DECLARED: usize = 3;
const USES: usize = 4;

/// The integral category of the verifier: `boolean`, `byte`, `char`, `short`, `int`.
const INTEGRAL: Candidates = Candidates::INT_FAMILY.union(Candidates::Z);

/// The primitive type (or `void`) descriptor `d` names, `None` for a reference type.
fn desc_prim(d: &str) -> Option<Prim> {
    Some(match d {
        "Z" => Prim::Boolean,
        "B" => Prim::Byte,
        "S" => Prim::Short,
        "C" => Prim::Char,
        "I" => Prim::Int,
        "J" => Prim::Long,
        "F" => Prim::Float,
        "D" => Prim::Double,
        "V" => Prim::Void,
        _ => return None,
    })
}

/// Infers the types of method `ir`: every value, every use of a constant, the repairs,
/// the erasure casts and the local copies (`docs/TYPES.md`).
///
/// `decl` holds the method's own declarations ([`DeclaredTypes::of_method`]), `sigs` the
/// unit's generic declarations. The work is charged to `fuel`; when it runs out, what was
/// not decided yet stays a hole, the table records the reason `budget`
/// ([`TypeTable::budget_exhausted`]) and `fuel` is empty. Inference never fails and never
/// panics on malformed IR; it is deterministic.
///
/// For a method of a Kotlin unit (`decl.kotlin` is `Some`), the nullability of every
/// value and of every use ([`TypeTable::nullability`], [`TypeTable::nullability_at`]) is
/// then computed by the forward dataflow of `docs/KOTLIN.md` §2.3 over `ir` (the driver
/// passes `kir_of`), with the callee and field facts and the null-check members of
/// `sigs`; it changes no type. Every other method keeps the per-value rules: `this`,
/// allocations, constants and a caught exception are `NotNull`, the `null` constant is
/// `Nullable`, everything else is `Unknown`. The dataflow is charged to `fuel` after
/// the types; when what is left runs out, only its own facts are cut short
/// ([`TypeTable::nullability_exhausted`]), never the types.
pub fn infer(
    ir: &MethodIr,
    program: &Program<'_>,
    decl: &DeclaredTypes,
    sigs: &UnitSignatures,
    fuel: &mut Fuel,
) -> TypeTable {
    let limit = fuel.remaining().min(HARD_LIMIT);
    let mut cx = Cx::new(ir, program, decl, sigs, limit);
    cx.run();
    let (mut table, used, exhausted) = cx.finish();
    if exhausted || fuel.consume(used).is_err() {
        table.budget_exhausted = true;
        let _ = fuel.consume(fuel.remaining().saturating_add(1));
        if decl.kotlin.is_some() {
            // Nothing is left for the dataflow: the definitions' facts only.
            let _ = nullness::run(ir, program, decl, sigs, &mut table, 0);
            table.nullability_exhausted = true;
        }
        return table;
    }
    if decl.kotlin.is_some() {
        // The dataflow takes what the type fixpoint left of the budget, and running out
        // marks only its own facts: nullability never changes a type or a tier.
        let left = fuel.remaining().min(HARD_LIMIT.saturating_sub(used));
        let (work, out) = nullness::run(ir, program, decl, sigs, &mut table, left);
        let _ = fuel.consume(work.min(left));
        table.nullability_exhausted = out;
    }
    table
}

/// Why a constraint was added, which decides what its rejection means.
#[derive(Clone, Copy, Debug)]
enum Role {
    /// What the definition or the hint proves: a rejection is a conflict.
    Def { term: u32 },
    /// A phi operand joining the phi: a rejection splits the phi.
    Join { site: UseSite, arg: u32, phi: u32 },
    /// A debug local's declared type: a rejection marks the conflict.
    Declared { value: ValueId },
    /// What a use requires of an operand: a rejection is repaired at the use.
    Use {
        site: UseSite,
        term: u32,
        want: Prim,
    },
    /// A use group (boolean or int operators, `==` and `!=`).
    Group {
        sites: [Option<(UseSite, u32)>; 2],
        dst: Option<u32>,
        refs: bool,
    },
}

/// Where a reference use's declared type comes from (computed once the reference
/// plane is solved).
#[derive(Clone, Debug)]
enum RefBound {
    /// Any reference.
    Any,
    /// A fixed type.
    Fixed(Type),
    /// The declared type of parameter `index` of the callee, substituted through the
    /// receiver's type arguments.
    Param {
        method: dexrs_model::MethodId,
        index: usize,
        recv: Option<ValueId>,
    },
    /// The declared type of parameter `index` of an `Extern` callee (the declaration its
    /// entry resolves to, `docs/DEOBF.md` §2.2), substituted through the receiver's type
    /// arguments.
    ExternParam {
        ext: ExternId,
        index: usize,
        recv: Option<ValueId>,
    },
    /// The declared type of a field, substituted through the receiver's type arguments.
    Field {
        field: dexrs_model::FieldId,
        recv: Option<ValueId>,
    },
    /// The element type of an array value, for the value an `aput-object` stores. The
    /// store is covariant: a value that does not provably fit is not cast, the array is
    /// (to `Object[]`), so the run-time store check stays the bytecode's.
    Element(ValueId),
    /// The array operand of an array access: any array the access reads, else (repair 2)
    /// this array type, which the operand's definition or the access proves.
    Array(Type),
}

/// A use of a reference: the value (or constant), the site and its bound.
#[derive(Clone, Debug)]
struct RefUse {
    value: ValueId,
    site: UseSite,
    bound: RefBound,
}

/// The state of one inference.
struct Cx<'c, 'a> {
    ir: &'c MethodIr,
    program: &'c Program<'a>,
    symbols: &'c Symbols,
    decl: &'c DeclaredTypes,
    sigs: &'c UnitSignatures,
    object: TypeId,
    /// The number of values; terms `0..nv` are values, the rest constant uses.
    nv: usize,
    /// Every operand position whose operand is a `Const`, sorted; term `nv + i` is
    /// `const_sites[i]`.
    const_sites: Vec<UseSite>,
    /// The constant of each constant-use term.
    const_values: Vec<ValueId>,
    /// The uses of each value: `use_start[v]..use_start[v + 1]` in `use_list`.
    use_start: Vec<u32>,
    use_list: Vec<(UseSite, ValueId)>,
    /// The values each value's definition reads, for the reference plane.
    refs: refs::RefPlane,
    ref_uses: Vec<RefUse>,
    /// The reference uses of each value: `ref_use_start[v]..ref_use_start[v + 1]` in
    /// `ref_use_list`, which holds indices into `ref_uses`.
    ref_use_start: Vec<u32>,
    ref_use_list: Vec<u32>,
    /// The constraints to add, in priority order, with their roles: what definitions,
    /// hints and the verifier's operand categories prove; the phi joins; the declared
    /// types of locals; what uses require.
    pending: [Vec<(Con, Role)>; 5],
    solver: Solver,
    /// Rejected constraints, in order.
    rejected: Vec<Role>,
    /// Values whose type is decided by a default.
    defaulted: Vec<bool>,
    bottom: Vec<bool>,
    declared_conflict: Vec<bool>,
    /// The array accesses, whose element constraints need the reference plane.
    arrays: Vec<InstId>,
    /// The owning local of each value and its declared type.
    owners: Vec<Option<(dexrs_ir::LocalRangeId, Option<Type>)>>,
    /// The values owned by a stale parameter range other than the parameter itself, whose
    /// declared type gives way to a narrower type of their own ([`Self::own_type_wins`]).
    stale_owned: Vec<bool>,
    copies: Vec<LocalCopy>,
    /// The type-variable owners in scope in this method.
    scope: Vec<TypeVarOwner>,
    /// Values that are the constant 0 on every path: a `const 0` or a phi of such
    /// values. They may be `null`.
    zero: Vec<bool>,
    /// Values that hold a boolean by their definitions: a `boolean`-typed result, a
    /// constant 0 or 1, or a phi or boolean operator over such values.
    boolish: Vec<bool>,
    /// The `and`, `or` and `xor` operators of `int` kind: result and operand terms with
    /// their sites, for the conversions of boolean operands of int results.
    logic: Vec<(u32, [(UseSite, u32); 2])>,
    /// The work units charged outside the solver; a cell, so that the reference plane's
    /// read-only evaluations charge what their substitutions and scans cost.
    work: Cell<u64>,
    limit: u64,
    work_exhausted: Cell<bool>,
    /// The answers of [`crate::sigs::class_subtype`] given so far: the reference plane asks
    /// the same pair again for every use of a value (an `invoke-super` of one interface
    /// method, called thousands of times on one receiver), and the model walks the class's
    /// interfaces for each.
    subtypes: RefCell<HashMap<(TypeId, TypeId), dexrs_model::Subtype>>,
}

/// How many answers [`Cx::subtypes`] keeps; past that it stops remembering, which changes
/// no answer.
const MAX_SUBTYPE_MEMO: usize = 1 << 16;

impl Cx<'_, '_> {
    /// [`crate::sigs::erased_subtype`] with this method's memo of class subtyping
    /// ([`Self::subtypes`]): the same answer, each class pair asked of the model once.
    fn erased_subtype(&self, sub: &Type, sup: &Type) -> dexrs_model::Subtype {
        crate::sigs::erased_subtype_by(self.program, self.sigs, sub, sup, |x, y| {
            if let Some(&a) = self.subtypes.borrow().get(&(x, y)) {
                return a;
            }
            let a = crate::sigs::class_subtype(self.program, x, y);
            let mut memo = self.subtypes.borrow_mut();
            if memo.len() < MAX_SUBTYPE_MEMO {
                memo.insert((x, y), a);
            }
            a
        })
    }
}

impl<'c, 'a> Cx<'c, 'a> {
    fn new(
        ir: &'c MethodIr,
        program: &'c Program<'a>,
        decl: &'c DeclaredTypes,
        sigs: &'c UnitSignatures,
        limit: u64,
    ) -> Self {
        let nv = ir.values.len();
        Self {
            ir,
            program,
            symbols: program.symbols(),
            decl,
            sigs,
            object: program.object_type(),
            nv,
            const_sites: Vec::new(),
            const_values: Vec::new(),
            use_start: Vec::new(),
            use_list: Vec::new(),
            refs: refs::RefPlane::new(nv),
            ref_uses: Vec::new(),
            ref_use_start: Vec::new(),
            ref_use_list: Vec::new(),
            pending: [Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new()],
            solver: Solver::new(0, limit),
            rejected: Vec::new(),
            defaulted: vec![false; nv],
            bottom: vec![false; nv],
            declared_conflict: vec![false; nv],
            arrays: Vec::new(),
            owners: vec![None; nv],
            stale_owned: vec![false; nv],
            copies: Vec::new(),
            scope: Vec::new(),
            zero: Vec::new(),
            boolish: Vec::new(),
            logic: Vec::new(),
            work: Cell::new(0),
            limit,
            work_exhausted: Cell::new(false),
            subtypes: RefCell::new(HashMap::new()),
        }
    }

    fn exhausted(&self) -> bool {
        self.work_exhausted.get() || self.solver.exhausted
    }

    /// Charges `n` work units; `false` once the limit (shared with the solver's steps)
    /// is passed.
    fn charge(&self, n: u64) -> bool {
        let w = self.work.get().saturating_add(n);
        self.work.set(w);
        if w.saturating_add(self.solver.steps) > self.limit {
            self.work_exhausted.set(true);
        }
        !self.work_exhausted.get()
    }

    /// Charges one unit per item of a scan of `n` items.
    fn charge_len(&self, n: usize) -> bool {
        self.charge(u64::try_from(n).unwrap_or(u64::MAX))
    }

    fn run(&mut self) {
        self.scope = self.scope_owners();
        if !self.index_uses() {
            return;
        }
        self.zero = self.zero_values();
        self.boolish = self.boolish_values();
        self.bind_locals();
        // The constraints first: the reference plane reads the reference uses they record.
        self.generate();
        if self.work_exhausted.get() {
            return;
        }
        self.index_ref_uses();
        self.solve_refs();
        if self.work_exhausted.get() {
            return;
        }
        self.gen_arrays();
        let terms = self.nv + self.const_sites.len();
        self.solver = Solver::new(terms, self.limit.saturating_sub(self.work.get()));
        for level in 0..self.pending.len() {
            let mut list = self
                .pending
                .get_mut(level)
                .map(std::mem::take)
                .unwrap_or_default();
            if level == JOINS {
                self.order_joins(&mut list);
            }
            for (con, role) in list {
                if !self.solver.add(con) {
                    if self.solver.exhausted {
                        return;
                    }
                    self.reject(role);
                }
            }
        }
        self.choose();
    }

    // ---- indexing ----

    /// The owners of the type variables in scope in the method's body: the method's
    /// own; for an instance method also its class's and, outward, an inner class's
    /// enclosing class's, a local or anonymous class's enclosing method's and, when that
    /// method is an instance method, its class's. A static method, a static nested class
    /// and a static enclosing method end the chain (JLS §8.1.3, §8.4.3.2): their bodies
    /// cannot name the outer variables, whatever names a signature resolves to. The
    /// method counts as static when it has no `this` (R8 makes methods static).
    fn scope_owners(&self) -> Vec<TypeVarOwner> {
        const STATIC: AccessFlags = AccessFlags(0x0008);
        let mut out = vec![TypeVarOwner::Method(self.ir.method)];
        if !self.has_this() {
            return out;
        }
        let mut cur = self
            .symbols
            .get_method(self.ir.method)
            .map(|s| GenericScope::Class(s.class));
        for _ in 0..16 {
            match cur {
                Some(GenericScope::Class(c)) => {
                    out.push(TypeVarOwner::Class(c));
                    cur = match self.sigs.class(c).and_then(|i| i.outer) {
                        Some(GenericScope::Class(o)) => {
                            let nested_static = self
                                .program
                                .class_decl(c)
                                .is_none_or(|d| d.access.intersects(STATIC));
                            (!nested_static).then_some(GenericScope::Class(o))
                        }
                        other => other,
                    };
                }
                Some(GenericScope::Method(m)) => {
                    out.push(TypeVarOwner::Method(m));
                    let instance = self
                        .program
                        .method_decl(m)
                        .is_some_and(|d| !d.access.intersects(STATIC));
                    cur = self
                        .sigs
                        .method(m)
                        .filter(|_| instance)
                        .map(|i| GenericScope::Class(i.declaring));
                }
                None => break,
            }
        }
        out
    }

    /// The defining instruction of `v`, when an instruction defines it.
    fn def_op(&self, v: ValueId) -> Option<(InstId, &'c Op)> {
        let ir = self.ir;
        let i = ir.value(v)?.def.inst()?;
        Some((i, &ir.inst(i)?.op))
    }

    fn const_of(&self, v: ValueId) -> Option<ConstValue> {
        match self.def_op(v) {
            Some((_, Op::Const { value, .. })) => Some(*value),
            _ => None,
        }
    }

    fn hint(&self, v: ValueId) -> TypeHint {
        self.ir.value(v).map_or(TypeHint::Unknown, |x| x.hint)
    }

    /// Every operand position in walk order: the blocks in order, each instruction's
    /// operands, then its terminator's.
    fn walk_uses(&self, mut f: impl FnMut(UseSite, ValueId)) {
        let ir = self.ir;
        for (b, block) in ir.blocks.iter().enumerate() {
            for &i in &block.insts {
                let Some(inst) = ir.inst(i) else { continue };
                for (slot, v) in ir.uses_of(inst).enumerate() {
                    f(Self::site(i, slot), v);
                }
            }
            let Some(bid) = dexrs_ir::BlockId::from_index(b) else {
                continue;
            };
            for (slot, v) in block.term.uses().into_iter().enumerate() {
                if let Some(v) = v {
                    f(
                        UseSite {
                            at: UseAt::Term(bid),
                            slot: u32::try_from(slot).unwrap_or(u32::MAX),
                        },
                        v,
                    );
                }
            }
        }
    }

    /// Indexes the uses of every value and the constant uses; `false` when the budget
    /// runs out.
    fn index_uses(&mut self) -> bool {
        let mut list = Vec::new();
        let mut consts = Vec::new();
        let mut count = vec![0u32; self.nv + 1];
        self.walk_uses(|site, v| {
            list.push((site, v));
            if let Some(c) = count.get_mut(v.index()) {
                *c += 1;
            }
        });
        if !self.charge(list.len() as u64 + self.ir.insts.len() as u64) {
            return false;
        }
        for &(site, v) in &list {
            if self.const_of(v).is_some() {
                consts.push((site, v));
            }
        }
        consts.sort_by_key(|&(s, _)| s);
        self.const_sites = consts.iter().map(|&(s, _)| s).collect();
        self.const_values = consts.iter().map(|&(_, v)| v).collect();
        // CSR of uses per value, in walk order.
        let mut start = Vec::with_capacity(self.nv + 1);
        let mut acc = 0u32;
        for c in count.iter().take(self.nv) {
            start.push(acc);
            acc += c;
        }
        start.push(acc);
        let mut fill = start.clone();
        let mut out = vec![
            (
                UseSite {
                    at: UseAt::Inst(InstId(0)),
                    slot: 0
                },
                ValueId(0)
            );
            acc as usize
        ];
        for &(site, v) in &list {
            if let Some(pos) = fill.get_mut(v.index()) {
                if let Some(slot) = out.get_mut(*pos as usize) {
                    *slot = (site, v);
                }
                *pos += 1;
            }
        }
        self.use_start = start;
        self.use_list = out;
        true
    }

    /// Which values are the constant 0 on every path (optimistic for phi cycles).
    fn zero_values(&self) -> Vec<bool> {
        let mut out: Vec<bool> = (0..self.nv)
            .map(|v| {
                let v = ValueId(v as u32);
                match self.def_op(v) {
                    Some((_, Op::Const { value, .. })) => matches!(value, ConstValue::I32(0)),
                    Some((_, Op::Phi { .. })) => true,
                    _ => false,
                }
            })
            .collect();
        let mut changed = true;
        let mut rounds = 0;
        while changed && rounds < 64 {
            changed = false;
            rounds += 1;
            // A round reads every value and operand once.
            if !self.charge_len(self.nv.saturating_add(self.use_list.len())) {
                break;
            }
            for v in 0..self.nv {
                if !out.get(v).copied().unwrap_or(false) {
                    continue;
                }
                if let Some((_, Op::Phi { args, .. })) = self.def_op(ValueId(v as u32)) {
                    let all = self
                        .ir
                        .operands_of(*args)
                        .iter()
                        .all(|a| out.get(a.index()).copied().unwrap_or(false));
                    if !all {
                        if let Some(o) = out.get_mut(v) {
                            *o = false;
                        }
                        changed = true;
                    }
                }
            }
        }
        out
    }

    /// The uses of value `v`.
    fn uses(&self, v: ValueId) -> &[(UseSite, ValueId)] {
        let (Some(&s), Some(&e)) = (
            self.use_start.get(v.index()),
            self.use_start.get(v.index() + 1),
        ) else {
            return &[];
        };
        self.use_list.get(s as usize..e as usize).unwrap_or(&[])
    }

    /// Indexes the reference uses by value (after [`generate`](Self::generate)), so that
    /// the reference plane finds the uses of one value without scanning them all.
    fn index_ref_uses(&mut self) {
        let mut start = vec![0u32; self.nv + 1];
        for u in &self.ref_uses {
            if let Some(c) = start.get_mut(u.value.index() + 1) {
                *c += 1;
            }
        }
        for k in 1..start.len() {
            let prev = start.get(k - 1).copied().unwrap_or(0);
            if let Some(c) = start.get_mut(k) {
                *c += prev;
            }
        }
        let mut fill = start.clone();
        let mut list = vec![0u32; self.ref_uses.len()];
        for (k, u) in self.ref_uses.iter().enumerate() {
            let Some(pos) = fill.get_mut(u.value.index()) else {
                continue;
            };
            if let Some(slot) = list.get_mut(*pos as usize) {
                *slot = k as u32;
            }
            *pos += 1;
        }
        self.charge_len(self.ref_uses.len());
        self.ref_use_start = start;
        self.ref_use_list = list;
    }

    /// The reference uses of value `v`, in generation order, each charged as one unit.
    fn ref_uses_of(&self, v: ValueId) -> impl Iterator<Item = &RefUse> + '_ {
        let (s, e) = match (
            self.ref_use_start.get(v.index()),
            self.ref_use_start.get(v.index() + 1),
        ) {
            (Some(&s), Some(&e)) => (s as usize, e as usize),
            _ => (0, 0),
        };
        let ids = self.ref_use_list.get(s..e).unwrap_or(&[]);
        self.charge_len(ids.len());
        ids.iter().filter_map(|&k| self.ref_uses.get(k as usize))
    }

    /// A declared type as inference may hold it: a type nested deeper than
    /// [`MAX_TYPE_DEPTH`] (only a hand-built declaration can be) is replaced by its
    /// erasure, which is bounded.
    fn bounded(&self, t: &Type) -> Type {
        if t.deeper_than(MAX_TYPE_DEPTH) {
            self.sigs.erasure(self.program, t)
        } else {
            t.clone()
        }
    }

    /// The term of operand `v` at `site`: the constant-use term for a constant, else
    /// the value's own.
    fn term(&self, v: ValueId, site: UseSite) -> u32 {
        if self.const_of(v).is_some() {
            if let Ok(i) = self.const_sites.binary_search(&site) {
                return (self.nv + i) as u32;
            }
        }
        v.0
    }

    fn term_value(&self, t: u32) -> Option<ValueId> {
        let t = t as usize;
        if t < self.nv {
            Some(ValueId(t as u32))
        } else {
            self.const_values.get(t - self.nv).copied()
        }
    }

    // ---- local bindings (docs/TYPES.md §3.1a) ----

    fn bind_locals(&mut self) {
        let mut first: Vec<Option<LocalBinding>> = vec![None; self.nv];
        for b in &self.decl.bindings {
            let Some(slot) = first.get_mut(b.value.index()) else {
                continue;
            };
            let better = match slot {
                None => true,
                Some(cur) => (b.at, b.local) < (cur.at, cur.local),
            };
            if better {
                *slot = Some(*b);
            }
        }
        for b in &self.decl.bindings {
            let Some(Some(owner)) = first.get(b.value.index()) else {
                continue;
            };
            let ty = self
                .decl
                .locals
                .get(b.local.index())
                .and_then(Option::as_ref)
                .map(|t| self.bounded(t));
            if owner.local == b.local {
                if let Some(o) = self.owners.get_mut(b.value.index()) {
                    *o = Some((b.local, ty));
                }
            } else {
                self.copies.push(LocalCopy {
                    local: b.local,
                    value: b.value,
                    at: b.at,
                    ty,
                });
            }
        }
        self.copies.sort_by_key(|c| (c.at, c.local, c.value));
        self.copies.dedup();
        self.mark_stale_parameter_ranges(&first);
    }

    /// Marks the values whose owner is a stale parameter range ([`Self::stale_owned`]).
    ///
    /// A parameter's range is the local that owns a parameter value from code unit 0; a
    /// local that binds a parameter value later (`Object k = o;`) is not one. The ranges
    /// are stale when the debug info keeps nothing else: every local that declares a type
    /// is a parameter's range, as d8 `--release` and R8 leave it (and javac leaves
    /// synthetic bridges and lambda bodies). Their ranges span the method and bind
    /// whatever later reuses the parameter's register (`int[] ints = (int[]) q;` binds the
    /// cast to `Object q`). Where other locals are declared (a d8 `--debug` build), the
    /// ranges are accurate and a value they bind is the parameter reassigned in the
    /// source (`o = (String) o;`), so the declared type keeps its usual strength.
    fn mark_stale_parameter_ranges(&mut self, first: &[Option<LocalBinding>]) {
        let params = &self.ir.params;
        let n = self
            .decl
            .locals
            .len()
            .saturating_add(params.len())
            .saturating_add(self.nv);
        if !self.charge_len(n) {
            return;
        }
        let mut param_locals: Vec<dexrs_ir::LocalRangeId> = params
            .iter()
            .filter_map(|p| first.get(p.index())?.as_ref())
            .filter(|b| b.at.0 == 0)
            .map(|b| b.local)
            .collect();
        // When a method loops back to code unit 0 (e.g. a tail-recursive loop header),
        // the parameter's debug range at 0 binds the header phi carrying the parameter
        // rather than the parameter value itself.
        for (v, slot) in first.iter().enumerate() {
            let Some(b) = slot.as_ref().filter(|b| b.at.0 == 0) else {
                continue;
            };
            if let Some((_, Op::Phi { args, .. })) = self.def_op(ValueId(v as u32)) {
                if self
                    .ir
                    .operands_of(*args)
                    .iter()
                    .any(|a| params.contains(a))
                {
                    param_locals.push(b.local);
                }
            }
        }
        if param_locals.is_empty() {
            return;
        }
        param_locals.sort_unstable();
        param_locals.dedup();
        let only_parameters = self.decl.locals.iter().enumerate().all(|(k, t)| {
            t.is_none()
                || dexrs_ir::LocalRangeId::from_index(k)
                    .is_some_and(|l| param_locals.binary_search(&l).is_ok())
        });
        if !only_parameters {
            return;
        }
        for v in 0..self.nv {
            let Some(Some((local, Some(d)))) = self.owners.get(v) else {
                continue;
            };
            let stale = d.is_reference()
                && param_locals.binary_search(local).is_ok()
                && !params.contains(&ValueId(v as u32));
            if stale {
                if let Some(s) = self.stale_owned.get_mut(v) {
                    *s = true;
                }
            }
        }
    }

    /// The declared type of the local that owns `v`.
    fn declared(&self, v: ValueId) -> Option<&Type> {
        self.owners.get(v.index())?.as_ref()?.1.as_ref()
    }

    /// Whether `own`, the type `v`'s definition gives it, stands against `d`, the declared
    /// type of `v`'s owner (`docs/TYPES.md` §3, the local-binding row): `v` is owned by a
    /// stale parameter range ([`Self::mark_stale_parameter_ranges`]) and `own` has a
    /// different erasure from `d` (a cast, call, field read, allocation, array read, phi or
    /// constant that reuses the parameter's register — including external classes whose
    /// hierarchy against `d` is unknown). The value keeps its owner, so its name, and takes
    /// its own type. A type with `d`'s erasure (a type variable, a parameterization:
    /// `Class<?> c = (Class) o;`) does not stand: the declared type is what the erasure
    /// stood for. Neither does a hole or `null`.
    fn own_type_wins(&self, v: ValueId, own: &Type, d: &Type) -> bool {
        self.stale_owned.get(v.index()).copied().unwrap_or(false)
            && own.is_reference()
            && !matches!(own, Type::Null)
            && self.sigs.erasure(self.program, own) != self.sigs.erasure(self.program, d)
            && self.erased_subtype(d, own) != dexrs_model::Subtype::Yes
    }

    // ---- constraint generation (docs/TYPES.md §3) ----

    fn push(&mut self, level: usize, con: Con, role: Role) {
        if let Some(l) = self.pending.get_mut(level) {
            l.push((con, role));
        }
    }

    fn def_pin(&mut self, term: u32, set: Candidates) {
        self.push(DEFS, Con::Pin { t: term, set }, Role::Def { term });
    }

    /// `v`'s operand at `site` widens to primitive `p`: the verifier's category of `p`
    /// is proven (integral, `float`, `long` or `double`), the narrowing within it is
    /// what the use requires and is repaired when it cannot hold.
    fn use_prim(&mut self, v: ValueId, site: UseSite, p: Prim) {
        let term = self.term(v, site);
        let down = Candidates::down_of(p);
        let category = if INTEGRAL.contains(down) {
            INTEGRAL
        } else {
            down
        };
        self.def_pin(term, category);
        if down != category {
            self.push(
                USES,
                Con::Pin { t: term, set: down },
                Role::Use {
                    site,
                    term,
                    want: p,
                },
            );
        }
    }

    /// Orders the joins of each phi so that operands that cannot be `boolean` join
    /// first: a phi that merges a boolean and an int becomes an `int`, and the boolean
    /// operand is converted exactly (`(z ? 1 : 0)`), never the int (`x != 0` would
    /// change values other than 0 and 1).
    fn order_joins(&self, list: &mut [(Con, Role)]) {
        let key = |c: &(Con, Role)| match c {
            (Con::Le { lo, hi }, _) => {
                let s = self.solver.set(*lo);
                let rank = if !s.has(Prim::Boolean) {
                    0
                } else if s == Candidates::Z {
                    2
                } else {
                    1
                };
                (*hi, rank)
            }
            _ => (u32::MAX, 0),
        };
        // Stable: within a phi, operands keep their order inside each rank.
        list.sort_by_key(key);
    }

    /// `v`'s operand at `site` is a reference within `bound`.
    fn use_ref(&mut self, v: ValueId, site: UseSite, bound: RefBound) {
        let term = self.term(v, site);
        self.push(
            DEFS,
            Con::Pin {
                t: term,
                set: Candidates::REF,
            },
            Role::Def { term },
        );
        self.ref_uses.push(RefUse {
            value: v,
            site,
            bound,
        });
    }

    /// `v`'s operand at `site` takes a value of descriptor type `ty`.
    fn use_desc(&mut self, v: ValueId, site: UseSite, ty: TypeId, bound: RefBound) {
        match self.symbols.prim(ty) {
            Some(Prim::Void) | None if !self.symbols.is_reference(ty) => {}
            Some(p) => self.use_prim(v, site, p),
            None => self.use_ref(v, site, bound),
        }
    }

    /// The candidates a hint allows.
    fn hint_set(&self, v: ValueId) -> Candidates {
        match self.hint(v) {
            TypeHint::Unknown => Candidates::ALL,
            TypeHint::Int32 => {
                if self.zero.get(v.index()).copied().unwrap_or(false) {
                    Candidates::NARROW.union(Candidates::REF)
                } else {
                    Candidates::NARROW
                }
            }
            TypeHint::Wide => Candidates::WIDE,
            TypeHint::Ref | TypeHint::Null => Candidates::REF,
            TypeHint::Prim(p) => Candidates::of(p),
            TypeHint::Exact(t) => self.desc_set(t),
        }
    }

    /// The candidates of descriptor type `t`.
    fn desc_set(&self, t: TypeId) -> Candidates {
        match self.symbols.prim(t) {
            Some(Prim::Void) => Candidates::ALL,
            Some(p) => Candidates::of(p),
            None if self.symbols.is_reference(t) => Candidates::REF,
            None => Candidates::ALL,
        }
    }

    fn site(i: InstId, slot: usize) -> UseSite {
        UseSite {
            at: UseAt::Inst(i),
            slot: u32::try_from(slot).unwrap_or(u32::MAX),
        }
    }

    fn generate(&mut self) {
        let ir = self.ir;
        // Every value: its hint.
        for v in 0..self.nv {
            let v = ValueId(v as u32);
            let set = self.hint_set(v);
            self.def_pin(v.0, set);
        }
        // Parameters: their declared types.
        for (k, &v) in ir.params.iter().enumerate() {
            let set = self
                .decl
                .params
                .get(k)
                .map_or(Candidates::ALL, |t| match t {
                    Type::Prim(p) => Candidates::of(*p),
                    t if t.is_reference() => Candidates::REF,
                    _ => Candidates::ALL,
                });
            self.def_pin(v.0, set);
        }
        // Constant uses: what the constant can be.
        for (i, &v) in self.const_values.clone().iter().enumerate() {
            let set = self.const_set(v);
            self.def_pin((self.nv + i) as u32, set);
        }
        for (b, block) in ir.blocks.iter().enumerate() {
            for &i in &block.insts {
                if !self.charge(1) {
                    return;
                }
                if let Some(inst) = ir.inst(i) {
                    self.gen_inst(i, &inst.op);
                }
            }
            if let Some(bid) = dexrs_ir::BlockId::from_index(b) {
                self.gen_term(bid, block);
            }
        }
        self.gen_declared();
    }

    /// What constant `v` can be: a 32-bit literal only the types its value fits (a
    /// `boolean` is 0 or 1, `null` is 0), a 64-bit one `long` or `double`, the others
    /// references.
    fn const_set(&self, v: ValueId) -> Candidates {
        match self.const_of(v) {
            Some(ConstValue::I32(n)) => {
                let mut c = Candidates::I.union(Candidates::F);
                if n == 0 || n == 1 {
                    c = c.union(Candidates::Z);
                }
                if i8::try_from(n).is_ok() {
                    c = c.union(Candidates::B);
                }
                if i16::try_from(n).is_ok() {
                    c = c.union(Candidates::S);
                }
                if u16::try_from(n).is_ok() {
                    c = c.union(Candidates::C);
                }
                if n == 0 {
                    c = c.union(Candidates::REF);
                }
                c
            }
            Some(ConstValue::I64(_)) => Candidates::WIDE,
            Some(_) => Candidates::REF,
            None => Candidates::ALL,
        }
    }

    fn gen_inst(&mut self, i: InstId, op: &Op) {
        let ir = self.ir;
        let s = |slot| Self::site(i, slot);
        match *op {
            Op::Const { dst, .. } => {
                let set = self.const_set(dst);
                self.def_pin(dst.0, set);
            }
            Op::Phi { dst, args } => {
                for (k, &a) in ir.operands_of(args).iter().enumerate() {
                    let site = s(k);
                    let arg = self.term(a, site);
                    self.push(
                        JOINS,
                        Con::Le { lo: arg, hi: dst.0 },
                        Role::Join {
                            site,
                            arg,
                            phi: dst.0,
                        },
                    );
                }
            }
            Op::Exception { dst } | Op::NewInstance { dst, .. } => {
                self.def_pin(dst.0, Candidates::REF);
            }
            Op::Unary { dst, op, src } => {
                self.use_prim(src, s(0), op.operand());
                self.def_pin(dst.0, Candidates::of(op.result()));
            }
            Op::Binary {
                dst,
                op,
                kind,
                lhs,
                rhs,
            } => self.gen_binary(i, dst, op, kind, lhs, rhs),
            Op::Compare { dst, op, lhs, rhs } => {
                self.use_prim(lhs, s(0), op.operand());
                self.use_prim(rhs, s(1), op.operand());
                self.def_pin(dst.0, Candidates::I);
            }
            Op::InstanceOf { dst, obj, .. } => {
                self.use_ref(obj, s(0), RefBound::Any);
                self.def_pin(dst.0, Candidates::Z);
            }
            Op::CheckCast { dst, obj, .. } => {
                self.use_ref(obj, s(0), RefBound::Any);
                self.def_pin(dst.0, Candidates::REF);
            }
            Op::ArrayLength { dst, array } => {
                let bound = self.array_bound(array, None);
                self.use_ref(array, s(0), bound);
                self.def_pin(dst.0, Candidates::I);
            }
            Op::NewArray { dst, len, .. } => {
                self.use_prim(len, s(0), Prim::Int);
                self.def_pin(dst.0, Candidates::REF);
            }
            Op::FilledNewArray { dst, ty, elems } => {
                let comp =
                    Type::of_descriptor(self.symbols, ty).and_then(|t| t.component().cloned());
                for (k, &e) in ir.operands_of(elems).iter().enumerate() {
                    match &comp {
                        Some(Type::Prim(p)) => self.use_prim(e, s(k), *p),
                        Some(c) => self.use_ref(e, s(k), RefBound::Fixed(c.clone())),
                        None => {}
                    }
                }
                if let Some(d) = dst {
                    self.def_pin(d.0, Candidates::REF);
                }
            }
            Op::FillArrayData { array, .. } => {
                let bound = self.array_bound(array, None);
                self.use_ref(array, s(0), bound);
            }
            Op::ArrayGet {
                kind, array, index, ..
            } => {
                let bound = self.array_bound(array, Some(kind));
                self.use_ref(array, s(0), bound);
                self.use_prim(index, s(1), Prim::Int);
                self.arrays.push(i);
            }
            Op::ArrayPut {
                kind,
                array,
                index,
                value,
            } => {
                let bound = self.array_bound(array, Some(kind));
                self.use_ref(array, s(0), bound);
                self.use_prim(index, s(1), Prim::Int);
                if kind == ElemKind::Object {
                    self.use_ref(value, s(2), RefBound::Element(array));
                } else {
                    self.arrays.push(i);
                }
            }
            Op::InstanceGet {
                dst, obj, field, ..
            } => {
                let sym = self.symbols.get_field(field).copied();
                let bound = sym.map_or(RefBound::Any, |f| self.class_bound(f.class));
                self.use_ref(obj, s(0), bound);
                if let Some(f) = sym {
                    let set = self.desc_set(f.ty);
                    self.def_pin(dst.0, set);
                }
            }
            Op::StaticGet {
                dst,
                field: FieldTarget::Field(field),
                ..
            } => {
                if let Some(f) = self.symbols.get_field(field).copied() {
                    let set = self.desc_set(f.ty);
                    self.def_pin(dst.0, set);
                }
            }
            Op::StaticGet {
                dst,
                field: FieldTarget::Extern(x),
                ..
            } => {
                if let Some(e) = ir.extern_field(x) {
                    let set = match desc_prim(&e.descriptor) {
                        Some(p) => Candidates::of(p),
                        None => Candidates::REF,
                    };
                    self.def_pin(dst.0, set);
                }
            }
            Op::InstancePut {
                obj, field, value, ..
            } => {
                let sym = self.symbols.get_field(field).copied();
                let bound = sym.map_or(RefBound::Any, |f| self.class_bound(f.class));
                self.use_ref(obj, s(0), bound);
                if let Some(f) = sym {
                    self.use_desc(
                        value,
                        s(1),
                        f.ty,
                        RefBound::Field {
                            field,
                            recv: Some(obj),
                        },
                    );
                }
            }
            Op::StaticPut { field, value, .. } => {
                if let Some(f) = self.symbols.get_field(field).copied() {
                    self.use_desc(value, s(0), f.ty, RefBound::Field { field, recv: None });
                }
            }
            Op::Invoke {
                dst,
                kind,
                target,
                args,
            } => self.gen_invoke(i, dst, kind, target, ir.operands_of(args)),
            Op::MonitorEnter { obj } | Op::MonitorExit { obj } => {
                self.use_ref(obj, s(0), RefBound::Any);
            }
        }
    }

    /// The array type the definition of `array` proves (its `Exact` hint: a cast, a field,
    /// a call, an allocation), when an access of element kind `kind` (`None`: any array,
    /// as `array-length` and `fill-array-data` take) can read it.
    fn proven_array(&self, array: ValueId, kind: Option<ElemKind>) -> Option<Type> {
        let TypeHint::Exact(t) = self.hint(array) else {
            return None;
        };
        let a = Type::of_descriptor(self.symbols, t)?;
        let c = a.component()?;
        let fits = match kind {
            None => true,
            Some(ElemKind::Int) => matches!(c, Type::Prim(Prim::Int | Prim::Float)),
            Some(ElemKind::Wide) => matches!(c, Type::Prim(Prim::Long | Prim::Double)),
            Some(ElemKind::Object) => c.is_reference(),
            Some(ElemKind::Boolean) => *c == Type::Prim(Prim::Boolean),
            Some(ElemKind::Byte) => *c == Type::Prim(Prim::Byte),
            Some(ElemKind::Char) => *c == Type::Prim(Prim::Char),
            Some(ElemKind::Short) => *c == Type::Prim(Prim::Short),
        };
        fits.then_some(a)
    }

    /// What an array access of element kind `kind` requires of its array operand, for
    /// repair 2 (`docs/TYPES.md` §4): an array; one that is not typed as an array is cast
    /// to the array type the operand's definition proves, else, for an access that names
    /// one primitive (`boolean`, `byte`, `char`, `short`), to that primitive's array, as
    /// the verifier proves; else nothing is required. A value that a wider local's
    /// declared type widened (`Object k = new int[3];` where the declared type applies, a
    /// stale parameter range's giving way to the definition's own type instead) is cast
    /// back at the access: `((int[]) k).length`. An operand typed as another array is left
    /// alone (`Object[] a = new String[n]; a[i] = o;`); a store whose value does not fit the
    /// cast's component casts the array to `Object[]` instead (`store_covariantly`).
    fn array_bound(&self, array: ValueId, kind: Option<ElemKind>) -> RefBound {
        if let Some(a) = self.proven_array(array, kind) {
            return RefBound::Array(a);
        }
        let elem = match kind {
            Some(ElemKind::Boolean) => Prim::Boolean,
            Some(ElemKind::Byte) => Prim::Byte,
            Some(ElemKind::Char) => Prim::Char,
            Some(ElemKind::Short) => Prim::Short,
            _ => return RefBound::Any,
        };
        RefBound::Array(Type::Array(Box::new(Type::Prim(elem))))
    }

    fn class_bound(&self, class: TypeId) -> RefBound {
        match Type::of_descriptor(self.symbols, class) {
            Some(t) if t.is_reference() => RefBound::Fixed(t),
            _ => RefBound::Any,
        }
    }

    fn gen_binary(
        &mut self,
        i: InstId,
        dst: ValueId,
        op: BinOp,
        kind: NumKind,
        lhs: ValueId,
        rhs: ValueId,
    ) {
        let (l, r) = (Self::site(i, 0), Self::site(i, 1));
        match kind {
            NumKind::Int if matches!(op, BinOp::And | BinOp::Or | BinOp::Xor) => {
                // Boolean when both operands are; else int arithmetic, with a boolean
                // operand converted exactly (recorded when the table is built).
                let (lt, rt) = (self.term(lhs, l), self.term(rhs, r));
                self.def_pin(lt, INTEGRAL);
                self.def_pin(rt, INTEGRAL);
                self.def_pin(dst.0, Candidates::Z.union(Candidates::I));
                self.push(
                    LOGIC,
                    Con::Logic {
                        dst: dst.0,
                        a: lt,
                        b: rt,
                    },
                    Role::Def { term: dst.0 },
                );
                self.logic.push((dst.0, [(l, lt), (r, rt)]));
            }
            NumKind::Int => {
                self.use_prim(lhs, l, Prim::Int);
                self.use_prim(rhs, r, Prim::Int);
                self.def_pin(dst.0, Candidates::I);
            }
            NumKind::Long if op.is_shift() => {
                self.use_prim(lhs, l, Prim::Long);
                self.use_prim(rhs, r, Prim::Int);
                self.def_pin(dst.0, Candidates::J);
            }
            _ => {
                let p = kind.prim();
                self.use_prim(lhs, l, p);
                self.use_prim(rhs, r, p);
                self.def_pin(dst.0, Candidates::of(p));
            }
        }
    }

    fn gen_invoke(
        &mut self,
        i: InstId,
        dst: Option<ValueId>,
        kind: InvokeKind,
        target: InvokeTarget,
        args: &[ValueId],
    ) {
        let s = |slot| Self::site(i, slot);
        let (params, ret, recv_class, method): (Vec<TypeId>, Option<TypeId>, Option<TypeId>, _) =
            match target {
                InvokeTarget::Method(m) => {
                    let Some(sym) = self.symbols.get_method(m).copied() else {
                        return;
                    };
                    let Some(proto) = self.symbols.get_proto(sym.proto) else {
                        return;
                    };
                    let recv = !matches!(kind, InvokeKind::Static | InvokeKind::Custom);
                    (
                        proto.params.to_vec(),
                        Some(proto.ret),
                        recv.then_some(sym.class),
                        Some(m),
                    )
                }
                InvokeTarget::Polymorphic { method, proto } => {
                    let Some(p) = self.symbols.get_proto(proto) else {
                        return;
                    };
                    let class = self.symbols.get_method(method).map(|m| m.class);
                    (p.params.to_vec(), Some(p.ret), class, None)
                }
                InvokeTarget::CallSite(cs) => match self.program.call_site(cs) {
                    Ok(site) => match self.symbols.get_proto(site.proto) {
                        Some(p) => (p.params.to_vec(), Some(p.ret), None, None),
                        None => return,
                    },
                    Err(_) => return,
                },
                InvokeTarget::Extern(x) => return self.gen_extern(i, dst, kind, x, args),
            };
        let offset = usize::from(recv_class.is_some());
        if let (Some(c), Some(&r)) = (recv_class, args.first()) {
            let bound = self.class_bound(c);
            self.use_ref(r, s(0), bound);
        }
        let recv_value = recv_class.and(args.first().copied());
        for (k, &p) in params.iter().enumerate() {
            let Some(&a) = args.get(k + offset) else {
                break;
            };
            let bound = match method {
                Some(m) => RefBound::Param {
                    method: m,
                    index: k,
                    recv: recv_value,
                },
                None => self.class_bound(p),
            };
            self.use_desc(a, s(k + offset), p, bound);
        }
        if let (Some(d), Some(r)) = (dst, ret) {
            let set = self.desc_set(r);
            self.def_pin(d.0, set);
        }
    }

    /// An `Extern` call (`docs/TYPES.md` §3): the receiver takes the entry's class, each
    /// argument the type of its descriptor parameter, generic where the declaration the
    /// entry resolves to is ([`RefBound::ExternParam`]), and the result is its
    /// descriptor's kind. A descriptor type the program does not intern bounds a
    /// reference argument by nothing.
    fn gen_extern(
        &mut self,
        inst: InstId,
        dst: Option<ValueId>,
        kind: InvokeKind,
        ext: ExternId,
        args: &[ValueId],
    ) {
        let site = |slot| Self::site(inst, slot);
        let ir = self.ir;
        let Some(method) = ir.extern_method(ext) else {
            return;
        };
        let Some((params, ret)) = method.descriptor_parts() else {
            return;
        };
        let has_recv = kind != InvokeKind::Static;
        if has_recv {
            if let Some(&r) = args.first() {
                let bound = self.class_bound(method.class);
                self.use_ref(r, site(0), bound);
            }
        }
        let recv_value = if has_recv {
            args.first().copied()
        } else {
            None
        };
        let offset = usize::from(has_recv);
        for (k, param) in params.iter().enumerate() {
            let Some(&arg) = args.get(k + offset) else {
                break;
            };
            if let Some(prim) = desc_prim(param) {
                self.use_prim(arg, site(k + offset), prim);
            } else {
                let bound = RefBound::ExternParam {
                    ext,
                    index: k,
                    recv: recv_value,
                };
                self.use_ref(arg, site(k + offset), bound);
            }
        }
        if let Some(d) = dst {
            let set = match desc_prim(ret) {
                Some(Prim::Void) => Candidates::ALL,
                Some(p) => Candidates::of(p),
                None => Candidates::REF,
            };
            self.def_pin(d.0, set);
        }
    }

    fn gen_term(&mut self, bid: dexrs_ir::BlockId, block: &Block) {
        let s = |slot: u32| UseSite {
            at: UseAt::Term(bid),
            slot,
        };
        match block.term {
            Terminator::If {
                cond,
                lhs,
                rhs: Some(rhs),
                ..
            } => {
                if matches!(cond, Cond::Eq | Cond::Ne) {
                    let (lt, rt) = (self.term(lhs, s(0)), self.term(rhs, s(1)));
                    self.push(
                        USES,
                        Con::Group {
                            m: [lt, rt, lt],
                            n: 2,
                            result: false,
                            refs: true,
                        },
                        Role::Group {
                            sites: [Some((s(0), lt)), Some((s(1), rt))],
                            dst: None,
                            refs: true,
                        },
                    );
                } else {
                    self.use_prim(lhs, s(0), Prim::Int);
                    self.use_prim(rhs, s(1), Prim::Int);
                }
            }
            Terminator::If {
                cond,
                lhs,
                rhs: None,
                ..
            } => {
                if matches!(cond, Cond::Eq | Cond::Ne) {
                    // An integral value or a reference, as the verifier proves.
                    let t = self.term(lhs, s(0));
                    self.def_pin(t, INTEGRAL.union(Candidates::REF));
                } else {
                    self.use_prim(lhs, s(0), Prim::Int);
                }
            }
            Terminator::Switch { key, .. } => self.use_prim(key, s(0), Prim::Int),
            Terminator::Return(Some(v)) => match self.bounded(&self.decl.ret) {
                Type::Prim(Prim::Void) => {}
                Type::Prim(p) => self.use_prim(v, s(0), p),
                t if t.is_reference() => self.use_ref(v, s(0), RefBound::Fixed(t)),
                _ => {}
            },
            Terminator::Throw(v) => {
                let t = Type::class(self.program.throwable_type());
                self.use_ref(v, s(0), RefBound::Fixed(t));
            }
            Terminator::Return(None) | Terminator::Goto(_) | Terminator::Unreachable => {}
        }
    }

    /// The element constraints of the array accesses, once the reference plane knows the
    /// arrays' types: `int[]` or `float[]` for `aget` and `aput`, `long[]` or `double[]`
    /// for their wide forms.
    fn gen_arrays(&mut self) {
        for i in std::mem::take(&mut self.arrays) {
            let s = |slot| Self::site(i, slot);
            match self.ir.inst(i).map(|x| x.op) {
                Some(Op::ArrayGet {
                    dst, kind, array, ..
                }) => {
                    let set = self.element_set(kind, array);
                    self.def_pin(dst.0, set);
                }
                Some(Op::ArrayPut {
                    kind, array, value, ..
                }) => {
                    let set = self.element_set(kind, array);
                    if let Some(Some(p)) = set.single() {
                        self.use_prim(value, s(2), p);
                    } else {
                        let term = self.term(value, s(2));
                        self.def_pin(term, set.down());
                    }
                }
                _ => {}
            }
        }
    }

    /// The candidates of the element an array access of `kind` reads or writes,
    /// narrowed by what the reference plane knows of the array's type, or else by the
    /// array type its definition proves (the type a repair casts it to).
    fn element_set(&self, kind: ElemKind, array: ValueId) -> Candidates {
        let proven = self.proven_array(array, Some(kind));
        let elem = self
            .refs
            .element(array)
            .or_else(|| proven.as_ref().and_then(Type::component));
        let known = elem.map(Type::candidates);
        let by_kind = match kind {
            ElemKind::Int => Candidates::I.union(Candidates::F),
            ElemKind::Wide => Candidates::WIDE,
            ElemKind::Object => Candidates::REF,
            ElemKind::Boolean => Candidates::Z,
            ElemKind::Byte => Candidates::B,
            ElemKind::Char => Candidates::C,
            ElemKind::Short => Candidates::S,
        };
        match known {
            Some(k) if by_kind.intersects(k) => by_kind.meet(k),
            _ => by_kind,
        }
    }

    fn gen_declared(&mut self) {
        for v in 0..self.nv {
            let v = ValueId(v as u32);
            let Some(t) = self.declared(v).cloned() else {
                continue;
            };
            let set = match t {
                Type::Prim(p) => Candidates::of(p),
                t if t.is_reference() => Candidates::REF,
                _ => continue,
            };
            self.push(
                DECLARED,
                Con::Pin { t: v.0, set },
                Role::Declared { value: v },
            );
        }
    }

    // ---- rejections ----

    fn reject(&mut self, role: Role) {
        match role {
            Role::Group { sites, dst, refs } => self.group_fallback(sites, dst, refs),
            Role::Declared { value } => {
                if let Some(d) = self.declared_conflict.get_mut(value.index()) {
                    *d = true;
                }
            }
            other => self.rejected.push(other),
        }
    }

    /// A group that cannot hold as a whole: its members are pinned one by one to int
    /// mode (reference mode for two references), and the ones that do not fit are
    /// repaired. Int mode is the exact fallback: `(z ? 1 : 0)` keeps a boolean's value,
    /// where `x != 0` would change the result of `&`, `|`, `^` or `==` for an `x` other
    /// than 0 or 1.
    fn group_fallback(&mut self, sites: [Option<(UseSite, u32)>; 2], dst: Option<u32>, refs: bool) {
        let members: Vec<(UseSite, u32)> = sites.iter().flatten().copied().collect();
        let reference = refs
            && members
                .iter()
                .any(|&(_, t)| Candidates::REF.contains(self.solver.set(t)));
        for (site, term) in members {
            let set = if reference {
                Candidates::REF
            } else {
                Candidates::INT_FAMILY
            };
            if !self.solver.add(Con::Pin { t: term, set }) && !reference {
                self.rejected.push(Role::Use {
                    site,
                    term,
                    want: Prim::Int,
                });
            }
        }
        if let Some(d) = dst {
            if !self.solver.add(Con::Pin {
                t: d,
                set: Candidates::I,
            }) {
                self.rejected.push(Role::Def { term: d });
            }
        }
    }

    // ---- choice (docs/TYPES.md §4, defaults) ----

    /// Which values hold a boolean by their definitions (optimistic for cycles): a
    /// result the instruction or declaration types `boolean`, a constant 0 or 1, and a
    /// phi or an `and`, `or` or `xor` of `int` kind over such values.
    fn boolish_values(&self) -> Vec<bool> {
        let mut out: Vec<bool> = (0..self.nv)
            .map(|v| {
                let v = ValueId(v as u32);
                if self.hint_set(v) == Candidates::Z {
                    return true;
                }
                match self.def_op(v) {
                    Some((_, Op::Const { value, .. })) => matches!(value, ConstValue::I32(0 | 1)),
                    Some((
                        _,
                        Op::ArrayGet {
                            kind: ElemKind::Boolean,
                            ..
                        }
                        | Op::Phi { .. }
                        | Op::Binary {
                            op: BinOp::And | BinOp::Or | BinOp::Xor,
                            kind: NumKind::Int,
                            ..
                        },
                    )) => true,
                    _ => false,
                }
            })
            .collect();
        let mut changed = true;
        let mut rounds = 0;
        while changed && rounds < 64 {
            changed = false;
            rounds += 1;
            // A round reads every value and operand once.
            if !self.charge_len(self.nv.saturating_add(self.use_list.len())) {
                break;
            }
            for v in 0..self.nv {
                if !out.get(v).copied().unwrap_or(false) {
                    continue;
                }
                let operands: Vec<ValueId> = match self.def_op(ValueId(v as u32)) {
                    Some((_, Op::Phi { args, .. })) => self.ir.operands_of(*args).to_vec(),
                    Some((_, Op::Binary { lhs, rhs, .. })) => vec![*lhs, *rhs],
                    _ => continue,
                };
                if !operands
                    .iter()
                    .all(|a| out.get(a.index()).copied().unwrap_or(false))
                {
                    if let Some(o) = out.get_mut(v) {
                        *o = false;
                    }
                    changed = true;
                }
            }
        }
        out
    }

    /// The order in which a default tries the candidates of `set`.
    fn preferences(set: Candidates, boolean: bool) -> Vec<Candidates> {
        let mut out = Vec::new();
        if boolean && set.has(Prim::Boolean) {
            out.push(Candidates::Z);
        }
        for p in [Prim::Int, Prim::Short, Prim::Char, Prim::Byte] {
            if set.has(p) {
                out.push(Candidates::of(p));
            }
        }
        if !boolean && set.has(Prim::Boolean) {
            out.push(Candidates::Z);
        }
        out
    }

    fn is_phi(&self, v: ValueId) -> bool {
        matches!(self.def_op(v), Some((_, Op::Phi { .. })))
    }

    fn choose(&mut self) {
        let bool_like = self.boolish.clone();
        // Non-phi values first, in IR order.
        let order: Vec<ValueId> = self.value_order();
        for &v in &order {
            if self.is_phi(v) {
                continue;
            }
            let b = bool_like.get(v.index()).copied().unwrap_or(false);
            self.default_term(v.0, b, Some(v));
            if self.solver.exhausted {
                return;
            }
        }
        // Phis: the join of what their operands became, until stable. A phi is looked at
        // again only when one of its operands is decided (a term is decided once), so a
        // chain of phis that each wait for the next is not rescanned whole each time.
        let phis: Vec<ValueId> = order.iter().copied().filter(|&v| self.is_phi(v)).collect();
        let mut queued = vec![false; self.nv];
        let mut queue: VecDeque<ValueId> = VecDeque::with_capacity(phis.len());
        for &v in &phis {
            if let Some(q) = queued.get_mut(v.index()) {
                *q = true;
                queue.push_back(v);
            }
        }
        while let Some(v) = queue.pop_front() {
            if let Some(q) = queued.get_mut(v.index()) {
                *q = false;
            }
            if self.solver.set(v.0).len() <= 1 {
                continue;
            }
            let joined = self.phi_join(v);
            if self.work_exhausted.get() {
                return;
            }
            let Some(p) = joined.filter(|&p| self.solver.set(v.0).has(p)) else {
                continue;
            };
            if !self.solver.add(Con::Pin {
                t: v.0,
                set: Candidates::of(p),
            }) {
                if self.solver.exhausted {
                    return;
                }
                continue;
            }
            // The phis that read a value the pin decided may join now.
            let mut decided: Vec<u32> = self
                .solver
                .changed()
                .filter(|&t| (t as usize) < self.nv && self.solver.set(t).len() == 1)
                .collect();
            decided.sort_unstable();
            decided.dedup();
            for t in decided {
                let uses = self.uses(ValueId(t));
                if !self.charge_len(uses.len()) {
                    return;
                }
                for &(site, _) in uses {
                    let UseAt::Inst(i) = site.at else { continue };
                    let Some(Op::Phi { dst, .. }) = self.ir.inst(i).map(|x| x.op) else {
                        continue;
                    };
                    if self.solver.set(dst.0).len() <= 1 {
                        continue;
                    }
                    if let Some(q) = queued.get_mut(dst.index()) {
                        if !*q {
                            *q = true;
                            queue.push_back(dst);
                        }
                    }
                }
            }
        }
        for &v in &phis {
            let b = bool_like.get(v.index()).copied().unwrap_or(false);
            self.default_term(v.0, b, Some(v));
        }
        // Constant uses: what another use of the same constant became, else the
        // defaults, a lone zero tested against zero being `null`.
        let mut sibling: Vec<Option<Candidates>> = vec![None; self.nv];
        for k in 0..self.const_sites.len() {
            let t = (self.nv + k) as u32;
            let set = self.solver.set(t);
            if set.len() == 1 {
                if let Some(slot) = self.term_value(t).and_then(|c| sibling.get_mut(c.index())) {
                    if slot.is_none() {
                        *slot = Some(set);
                    }
                }
            }
        }
        for k in 0..self.const_sites.len() {
            let t = (self.nv + k) as u32;
            let set = self.solver.set(t);
            if set.len() <= 1 {
                continue;
            }
            let c = self.term_value(t);
            let agreed = c.and_then(|c| sibling.get(c.index()).copied().flatten());
            if let Some(a) = agreed.filter(|&a| set.contains(a)) {
                if self.solver.add(Con::Pin { t, set: a }) {
                    continue;
                }
            }
            let value = c.and_then(|c| self.const_of(c));
            if matches!(value, Some(ConstValue::I32(0)))
                && set.contains(Candidates::REF)
                && self.solver.add(Con::Pin {
                    t,
                    set: Candidates::REF,
                })
            {
                continue;
            }
            let boolean = matches!(value, Some(ConstValue::I32(0 | 1)));
            self.default_term(t, boolean, None);
            if self.solver.exhausted {
                return;
            }
        }
    }

    /// The values in IR order: parameters, then each block's instructions.
    fn value_order(&self) -> Vec<ValueId> {
        let mut out = Vec::with_capacity(self.nv);
        out.extend(self.ir.params.iter().copied());
        for block in &self.ir.blocks {
            for &i in &block.insts {
                if let Some(d) = self.ir.inst(i).and_then(|x| x.op.dst()) {
                    out.push(d);
                }
            }
        }
        out
    }

    /// The least primitive the decided operands of phi `v` widen to.
    fn phi_join(&self, v: ValueId) -> Option<Prim> {
        let Some((i, Op::Phi { args, .. })) = self.def_op(v) else {
            return None;
        };
        let mut acc: Option<Prim> = None;
        let operands = self.ir.operands_of(*args);
        if !self.charge_len(operands.len()) {
            return None;
        }
        for (k, &arg) in operands.iter().enumerate() {
            let term = self.term(arg, Self::site(i, k));
            if term as usize >= self.nv {
                continue;
            }
            let Some(Some(decided)) = self.solver.set(term).single() else {
                continue;
            };
            acc = Some(match acc {
                None => decided,
                Some(joined) => crate::lattice::prim_lub(decided, joined)?,
            });
        }
        acc
    }

    /// Decides a term with several primitive candidates by the default rules.
    fn default_term(&mut self, t: u32, boolean: bool, value: Option<ValueId>) {
        let set = self.solver.set(t);
        if set.len() <= 1 {
            return;
        }
        let prims = set.minus(Candidates::REF);
        // Only int-family and boolean members are defaulted; float/int, long/double and
        // reference/primitive ambiguities stay holes.
        let narrowable = Candidates::INT_FAMILY.union(Candidates::Z);
        if !narrowable.contains(prims) || prims.is_empty() {
            return;
        }
        let candidates = Self::preferences(prims, boolean);
        for c in candidates {
            if self.solver.add(Con::Pin { t, set: c }) {
                if let Some(v) = value {
                    if let Some(d) = self.defaulted.get_mut(v.index()) {
                        *d = true;
                    }
                }
                return;
            }
            if self.solver.exhausted {
                return;
            }
        }
    }

    // ---- the table ----

    /// The table, with the work units spent in all (the solver's steps included) and
    /// whether the budget ran out, the repairs of the reference plane included.
    fn finish(mut self) -> (TypeTable, u64, bool) {
        let mut table = TypeTable::with_values(self.nv);
        for v in 0..self.nv {
            let value = ValueId(v as u32);
            let set = self.solver.set(value.0);
            let t = self.final_type(value, set);
            let mut marks = Marks::NONE;
            if self.defaulted.get(v).copied().unwrap_or(false) {
                marks = marks.with(Marks::DEFAULTED);
            }
            if self.refs.widened(value) && t.is_reference() {
                marks = marks.with(Marks::WIDENED);
            }
            if self.declared_conflict.get(v).copied().unwrap_or(false)
                || self.reference_conflict(value, &t)
            {
                marks = marks.with(Marks::DECLARED_CONFLICT);
            }
            if let Some(slot) = table.values.get_mut(v) {
                *slot = t;
            }
            if let Some(slot) = table.marks.get_mut(v) {
                *slot = marks;
            }
            if self.decl.kotlin.is_none() {
                if let Some(slot) = table.nullability.get_mut(v) {
                    *slot = self.nullability(value);
                }
            }
            if let Some(slot) = table.owners.get_mut(v) {
                *slot = self.owners.get(v).and_then(|o| o.as_ref().map(|(l, _)| *l));
            }
        }
        // Constant uses.
        for k in 0..self.const_sites.len() {
            let t = (self.nv + k) as u32;
            let (Some(&site), Some(&c)) = (self.const_sites.get(k), self.const_values.get(k))
            else {
                continue;
            };
            let ty = self.const_use_type(c, self.solver.set(t));
            table.const_uses.push((site, ty));
        }
        // Constant values: the type their uses agree on.
        for v in 0..self.nv {
            let value = ValueId(v as u32);
            if self.const_of(value).is_some() {
                let t = self.const_value_type(value, &table);
                if let Some(slot) = table.values.get_mut(v) {
                    *slot = t.0;
                }
                if t.1 {
                    if let Some(m) = table.marks.get_mut(v) {
                        *m = m.with(Marks::DEFAULTED);
                    }
                }
            }
        }
        self.repairs(&mut table);
        for v in 0..self.nv {
            if self.bottom.get(v).copied().unwrap_or(false) {
                if let Some(slot) = table.values.get_mut(v) {
                    *slot = Type::Bottom;
                }
            }
            let Some(t) = table.values.get(v).cloned() else {
                continue;
            };
            if let Some(m) = table.marks.get_mut(v) {
                if t.is_hole() {
                    *m = m.with(Marks::HOLE);
                }
                if matches!(t, Type::Bottom) {
                    *m = m.with(Marks::BOTTOM);
                }
            }
        }
        table.repairs.sort_by_key(|r| r.site);
        table.repairs.dedup_by(|a, b| a.site == b.site);
        table.erasure_casts.sort_by_key(|c| c.inst);
        table.copies = std::mem::take(&mut self.copies);
        let used = self.work.get().saturating_add(self.solver.steps);
        (table, used, self.exhausted())
    }

    /// Whether the declared reference type of the local that owns `v` lost to the
    /// bytecode: the value's type is provably not a subtype of it, or a stale parameter
    /// range lost to a different erased type whose subtyping against it is unknown.
    fn reference_conflict(&self, v: ValueId, t: &Type) -> bool {
        match self.declared(v) {
            Some(d) if d.is_reference() && t.is_reference() && *t != Type::Null => {
                match self.erased_subtype(t, d) {
                    dexrs_model::Subtype::No => true,
                    dexrs_model::Subtype::Unknown => self.own_type_wins(v, t, d),
                    dexrs_model::Subtype::Yes => false,
                }
            }
            _ => false,
        }
    }

    /// The final type of a value from its candidates and the reference plane.
    fn final_type(&self, v: ValueId, set: Candidates) -> Type {
        if set.is_empty() && self.exhausted() {
            // The budget ran out before the value was constrained.
            return Type::Hole(self.hint_set(v));
        }
        if set == Candidates::REF {
            if self.refs.get(v).is_none() && self.zero.get(v.index()).copied().unwrap_or(false) {
                return Type::Null;
            }
            return self.refs.final_type(v, self.object);
        }
        match set.single() {
            Some(Some(p)) => Type::Prim(p),
            Some(None) => self.refs.final_type(v, self.object),
            None if set.is_empty() => Type::Bottom,
            None => Type::Hole(set),
        }
    }

    fn const_use_type(&self, c: ValueId, set: Candidates) -> Type {
        if set.is_empty() && self.exhausted() {
            return Type::Hole(self.const_set(c));
        }
        match self.const_of(c) {
            Some(ConstValue::I32(0)) if set == Candidates::REF => Type::Null,
            Some(
                ConstValue::String(_)
                | ConstValue::Text(_)
                | ConstValue::Class(_)
                | ConstValue::MethodHandle(_)
                | ConstValue::MethodType(_),
            ) => self.refs.final_type(c, self.object),
            _ => match set.single() {
                Some(Some(p)) => Type::Prim(p),
                Some(None) => Type::Null,
                None if set.is_empty() => Type::Bottom,
                None => Type::Hole(set),
            },
        }
    }

    /// The type of a constant value: the declared type of the local that owns it when
    /// every use agrees with it, else the type its uses agree on (with the defaulted flag
    /// when they do not agree or there are none). A stale parameter range does not type a
    /// string, class or method constant that reuses its register: the constant keeps its
    /// own type ([`Self::own_type_wins`]).
    fn const_value_type(&self, c: ValueId, table: &TypeTable) -> (Type, bool) {
        let declared = self.declared(c).filter(|d| {
            !self
                .refs
                .get(c)
                .is_some_and(|own| self.own_type_wins(c, own, d))
        });
        if let Some(d) = declared {
            let fits = self
                .uses(c)
                .iter()
                .all(|(site, _)| match table.const_use(*site) {
                    Some(t) if d.is_reference() => matches!(t, Type::Null) || t == d,
                    Some(t) => t == d,
                    None => true,
                });
            let kind_fits = match (d, self.const_of(c)) {
                (Type::Prim(p), Some(ConstValue::I32(_))) => {
                    !matches!(p, Prim::Long | Prim::Double)
                }
                (Type::Prim(p), Some(ConstValue::I64(_))) => matches!(p, Prim::Long | Prim::Double),
                (
                    d,
                    Some(
                        ConstValue::I32(0)
                        | ConstValue::String(_)
                        | ConstValue::Text(_)
                        | ConstValue::Class(_)
                        | ConstValue::MethodHandle(_)
                        | ConstValue::MethodType(_),
                    ),
                ) => d.is_reference(),
                // A non-zero 32-bit or a 64-bit literal is never a reference.
                (_, Some(ConstValue::I32(_) | ConstValue::I64(_)) | None) => false,
            };
            if fits && kind_fits {
                return (d.clone(), false);
            }
        }
        if let Some(
            ConstValue::String(_)
            | ConstValue::Text(_)
            | ConstValue::Class(_)
            | ConstValue::MethodHandle(_)
            | ConstValue::MethodType(_),
        ) = self.const_of(c)
        {
            return (self.refs.final_type(c, self.object), false);
        }
        let mut agreed: Option<&Type> = None;
        let mut same = true;
        for (site, _) in self.uses(c) {
            if let Some(t) = table.const_use(*site) {
                match agreed {
                    None => agreed = Some(t),
                    Some(a) if a == t => {}
                    Some(_) => same = false,
                }
            }
        }
        match (agreed, same) {
            (Some(t), true) => (t.clone(), false),
            _ => match self.const_of(c) {
                Some(ConstValue::I64(_)) => (Type::Prim(Prim::Long), true),
                _ if self.hint(c) == TypeHint::Null => (Type::Null, false),
                _ => (Type::Prim(Prim::Int), true),
            },
        }
    }

    fn nullability(&self, v: ValueId) -> Nullability {
        match self.def_op(v) {
            Some((
                _,
                Op::Const {
                    value: ConstValue::I32(0),
                    ..
                },
            )) if self.hint(v) == TypeHint::Null => Nullability::Nullable,
            Some((
                _,
                Op::Const {
                    value:
                        ConstValue::String(_)
                        | ConstValue::Text(_)
                        | ConstValue::Class(_)
                        | ConstValue::MethodHandle(_)
                        | ConstValue::MethodType(_),
                    ..
                }
                | Op::NewInstance { .. }
                | Op::NewArray { .. }
                | Op::FilledNewArray { .. }
                | Op::Exception { .. },
            )) => Nullability::NotNull,
            _ if self.has_this() && self.ir.params.first() == Some(&v) => Nullability::NotNull,
            _ => Nullability::Unknown,
        }
    }

    /// Whether the method has a `this` parameter.
    fn has_this(&self) -> bool {
        let declared = self
            .symbols
            .get_method(self.ir.method)
            .and_then(|s| self.symbols.get_proto(s.proto))
            .map_or(0, |p| p.params.len());
        self.ir.params.len() > declared
    }

    /// Turns rejected constraints into repairs, or `Bottom`.
    fn repairs(&mut self, table: &mut TypeTable) {
        let rejected = std::mem::take(&mut self.rejected);
        for role in rejected {
            match role {
                Role::Use { site, term, want } => {
                    let have = self.solver.set(term);
                    let conversion = match have.single() {
                        Some(Some(Prim::Boolean)) if want == Prim::Int => {
                            Some((RepairKind::Boolean, Conversion::BoolToInt))
                        }
                        // `(z ? 1 : 0)` is an int: a narrow slot needs the cast too.
                        Some(Some(Prim::Boolean)) if Candidates::INT_FAMILY.has(want) => {
                            Some((RepairKind::Boolean, Conversion::BoolToNarrow(want)))
                        }
                        Some(Some(p)) if want == Prim::Boolean && Candidates::INT_FAMILY.has(p) => {
                            Some((RepairKind::Boolean, Conversion::IntToBool))
                        }
                        Some(Some(p))
                            if Candidates::INT_FAMILY.has(p)
                                && matches!(want, Prim::Byte | Prim::Short | Prim::Char) =>
                        {
                            Some((RepairKind::Narrowing, Conversion::Narrow(want)))
                        }
                        _ if have.is_empty() => None,
                        // An undecided operand whose candidates all convert the same way.
                        _ if Candidates::INT_FAMILY.contains(have.minus(Candidates::REF))
                            && matches!(want, Prim::Byte | Prim::Short | Prim::Char) =>
                        {
                            Some((RepairKind::Narrowing, Conversion::Narrow(want)))
                        }
                        _ => None,
                    };
                    match conversion {
                        Some((kind, conversion)) => {
                            table.repairs.push(Repair {
                                site,
                                kind,
                                conversion,
                            });
                            self.mark_repaired(table, term);
                        }
                        None => self.mark_bottom(term),
                    }
                }
                Role::Join { site, arg, phi } => {
                    let a = self.solver.set(arg).single().flatten();
                    let p = self.solver.set(phi).single().flatten();
                    let conversion = match (a, p) {
                        (Some(Prim::Boolean), Some(Prim::Int)) => Some(Conversion::BoolToInt),
                        (Some(Prim::Boolean), Some(q)) if Candidates::INT_FAMILY.has(q) => {
                            Some(Conversion::BoolToNarrow(q))
                        }
                        (Some(x), Some(Prim::Boolean)) if Candidates::INT_FAMILY.has(x) => {
                            Some(Conversion::IntToBool)
                        }
                        (Some(x), Some(q))
                            if Candidates::INT_FAMILY.has(x)
                                && matches!(q, Prim::Byte | Prim::Short | Prim::Char) =>
                        {
                            Some(Conversion::Narrow(q))
                        }
                        _ => None,
                    };
                    match conversion {
                        Some(conversion) => {
                            table.repairs.push(Repair {
                                site,
                                kind: RepairKind::PhiSplit,
                                conversion,
                            });
                            self.mark_repaired(table, phi);
                        }
                        None => self.mark_bottom(phi),
                    }
                }
                Role::Def { term } => self.mark_bottom(term),
                Role::Declared { .. } | Role::Group { .. } => {}
            }
        }
        // A boolean operand of an int `and`, `or` or `xor` is converted exactly.
        for (dst, operands) in std::mem::take(&mut self.logic) {
            if self.solver.set(dst) != Candidates::I {
                continue;
            }
            for (site, term) in operands {
                if self.solver.set(term) == Candidates::Z {
                    table.repairs.push(Repair {
                        site,
                        kind: RepairKind::Boolean,
                        conversion: Conversion::BoolToInt,
                    });
                    self.mark_repaired(table, term);
                }
            }
        }
        self.ref_repairs(table);
    }

    fn mark_repaired(&self, table: &mut TypeTable, term: u32) {
        if (term as usize) < self.nv {
            if let Some(m) = table.marks.get_mut(term as usize) {
                *m = m.with(Marks::REPAIRED);
            }
        }
    }

    fn mark_bottom(&mut self, term: u32) {
        if let Some(v) = self.term_value(term) {
            if let Some(b) = self.bottom.get_mut(v.index()) {
                *b = true;
            }
        }
    }
}

#[cfg(test)]
mod tests;
