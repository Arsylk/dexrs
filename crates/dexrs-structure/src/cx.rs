//! The per-method context every stage reads: the IR, the types, the program, the
//! budget, and facts about values and instructions computed once.

use std::collections::HashMap;

use dexrs_ast::{MethodKind, Tier};
use dexrs_ir::{
    Block, BlockId, ConstValue, DomTree, EdgeKind, Fuel, Inst, InstId, InvokeKind, InvokeTarget,
    MethodIr, Op, Terminator, ValueId,
};
use dexrs_model::{AccessFlags, MethodId, Program, Symbols, TypeId};
use dexrs_types::{Type, TypeTable};

use crate::OutputTarget;
use crate::error::{Error, Result};
use crate::jtype::Conv;
use crate::ledger::{Ledger, Removal};

/// One normal edge of the IR: successor `idx` of block `from` (catch edges come after
/// the normal successors in [`Block::succs`] and are never named this way).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(crate) struct IrEdge {
    pub from: BlockId,
    pub idx: u32,
}

/// What the structurer knows about the method itself.
#[derive(Clone, Copy, Debug)]
pub(crate) struct MethodInfo {
    pub id: MethodId,
    pub class: TypeId,
    pub kind: MethodKind,
    pub declared_synchronized: bool,
}

/// Where a value is used.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum UseRef {
    Inst(InstId),
    Term(BlockId),
    Phi(InstId),
    /// A local copy (`docs/TYPES.md` §3.1a), by its index in the type table's copies.
    Copy(usize),
}

/// Per value.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct ValInfo {
    /// Uses by instructions, terminators and phi arguments that are printed.
    pub uses: u32,
    /// The last use counted; the only one when `uses` is 1.
    pub user: Option<UseRef>,
    /// The value must live in a variable (it is read more than once by one printed
    /// construct, such as the array of a `FillArrayData`).
    pub must_var: bool,
}

/// What an instruction becomes besides its plain form.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Special {
    None,
    /// The `<init>` call that completes the `NewInstance` defining this value.
    NewInit(ValueId),
    /// The `<init>` call on `this` in a constructor: `super(..)` or `this(..)`.
    CtorCall {
        this: bool,
    },
    /// An unprinted erasure cast: the value is its operand.
    Transparent,
    /// A `NewInstance` with no `<init>` whose value nothing uses (R8 removed a constructor
    /// call it proved always throws, or whose object nothing uses): it prints its class
    /// initialisation effect as `dexrs$init(X.class)` (`docs/STRUCTURE.md` §2 step 5).
    ClassInit,
}

pub(crate) struct Cx<'a, 'p> {
    pub ir: &'a MethodIr,
    pub table: &'a TypeTable,
    pub program: &'a Program<'p>,
    pub conv: Conv<'a>,
    pub tier: Tier,
    #[allow(
        dead_code,
        reason = "stored for the cache key; both targets structure alike (docs/KOTLIN.md §1.1)"
    )]
    pub target: OutputTarget,
    pub fuel: &'a mut Fuel,
    pub info: MethodInfo,
    pub dom: DomTree,
    pub vals: Vec<ValInfo>,
    pub special: Vec<Special>,
    pub ledger: Ledger,
    /// The position of each edge `(from, kind, to)` among `to`'s predecessors.
    pub pred_slot: HashMap<(BlockId, EdgeKind, BlockId), u32>,
    /// The value of `this` in an instance method.
    pub this: Option<ValueId>,
    /// `java.lang.Throwable`, when interned.
    pub throwable: Option<TypeId>,
    /// Which values share a variable.
    pub vars: crate::coalesce::Vars,
    /// The objects one `NewInstance` allocates for several `<init>` calls on disjoint
    /// paths (`c ? new A(x) : new A(y)`), with the number of calls.
    pub shared_inits: HashMap<ValueId, u32>,
    /// `synchronized` statements inside one block: each `MonitorEnter` with the
    /// `MonitorExit` that ends it.
    pub inline_sync: HashMap<InstId, InstId>,
    /// Whether the region tree is built a second time, with the rules for what R8 does to
    /// ranges and handlers ([`crate::hier::build`]); an uncovered access of an object known
    /// not to be null then counts as code that cannot throw.
    pub second_try: bool,
    /// Where values are known not to be null, built when first needed.
    pub non_null: std::cell::OnceCell<NonNull>,
    /// The readers of every value, built when `finally` recovery first needs them.
    pub users: Option<crate::finally::Users>,
}

impl<'a> Cx<'a, '_> {
    pub fn symbols(&self) -> &'a Symbols {
        self.program.symbols()
    }

    pub fn charge(&mut self, n: u64) -> Result<()> {
        self.fuel.consume(n).map_err(|_| Error::Budget)
    }

    /// Charges the type nodes converted and copied since the last call.
    pub fn settle(&mut self) -> Result<()> {
        let n = self.conv.take_work();
        self.charge(n)
    }

    pub fn block(&self, b: BlockId) -> Result<&'a Block> {
        self.ir.block(b).ok_or(Error::Malformed {
            what: "a block id outside the method",
            block: Some(b),
        })
    }

    pub fn inst(&self, i: InstId) -> Result<&'a Inst> {
        self.ir.inst(i).ok_or(Error::Malformed {
            what: "an instruction id outside the method",
            block: None,
        })
    }

    pub fn val(&self, v: ValueId) -> ValInfo {
        self.vals.get(v.index()).copied().unwrap_or_default()
    }

    /// Whether value `v`'s only use lies in block `b` (an instruction of it or its
    /// terminator).
    pub fn used_only_in(&self, v: ValueId, b: BlockId) -> bool {
        match self.val(v).user {
            Some(UseRef::Inst(i)) => self.ir.inst(i).is_some_and(|x| x.block == b),
            Some(UseRef::Term(t)) => t == b,
            _ => false,
        }
    }

    pub fn special(&self, i: InstId) -> Special {
        self.special
            .get(i.index())
            .copied()
            .unwrap_or(Special::None)
    }

    pub fn ty(&self, v: ValueId) -> &'a Type {
        self.table.value(v)
    }

    /// The target block of a normal edge.
    pub fn edge_target(&self, e: IrEdge) -> Result<BlockId> {
        self.block(e.from)?
            .succs
            .get(e.idx as usize)
            .filter(|s| !s.edge.is_catch())
            .map(|s| s.block)
            .ok_or(Error::Malformed {
                what: "an edge index past the block's successors",
                block: Some(e.from),
            })
    }

    /// The normal edges of a block, in successor order.
    pub fn normal_edges(&self, b: BlockId) -> Result<Vec<IrEdge>> {
        let blk = self.block(b)?;
        Ok(blk
            .succs
            .iter()
            .enumerate()
            .filter(|(_, s)| !s.edge.is_catch())
            .map(|(i, _)| IrEdge {
                from: b,
                idx: i as u32,
            })
            .collect())
    }

    /// The position of the edge `(from, kind)` among the predecessors of `to`: the phi
    /// argument it selects. A lookup in the table built once per method (the first such
    /// predecessor when an edge is repeated).
    pub fn pred_index(&self, from: BlockId, kind: EdgeKind, to: BlockId) -> Result<usize> {
        self.pred_slot
            .get(&(from, kind, to))
            .map(|&k| k as usize)
            .ok_or(Error::Malformed {
                what: "an edge missing from its target's predecessors",
                block: Some(to),
            })
    }

    /// The phi copies of an edge into `to` through predecessor position `pred`: each phi
    /// of `to` with the argument it takes, the instruction and the argument's slot.
    pub fn copies_at(&self, to: BlockId, pred: usize) -> Result<Vec<PhiCopy>> {
        let mut out = Vec::new();
        for &i in &self.block(to)?.insts {
            let inst = self.inst(i)?;
            // Phis come first in a block (`docs/IR.md` §6, invariant 3).
            let Op::Phi { dst, args } = inst.op else {
                break;
            };
            let src = *self
                .ir
                .operands_of(args)
                .get(pred)
                .ok_or(Error::Malformed {
                    what: "a phi without an argument for an edge",
                    block: Some(to),
                })?;
            out.push(PhiCopy {
                phi: i,
                dst,
                src,
                slot: pred as u32,
            });
        }
        Ok(out)
    }

    /// The phi copies of normal edge `e`.
    pub fn edge_copies(&self, e: IrEdge) -> Result<Vec<PhiCopy>> {
        let blk = self.block(e.from)?;
        let s = blk.succs.get(e.idx as usize).ok_or(Error::Malformed {
            what: "an edge index past the block's successors",
            block: Some(e.from),
        })?;
        if !self.has_phis(s.block) {
            return Ok(Vec::new());
        }
        let pred = self.pred_index(e.from, s.edge, s.block)?;
        self.copies_at(s.block, pred)
    }

    /// The phi copies the catch edges of block `b` carry, handler by handler.
    pub fn exception_copies(&self, b: BlockId) -> Result<Vec<PhiCopy>> {
        let blk = self.block(b)?;
        let mut out = Vec::new();
        let mut seen: std::collections::BTreeSet<BlockId> = std::collections::BTreeSet::new();
        for s in blk.succs.iter().filter(|s| s.edge.is_catch()) {
            if !self.has_phis(s.block) || self.absorbed(s.block) || !seen.insert(s.block) {
                continue;
            }
            let pred = self.pred_index(b, s.edge, s.block)?;
            out.extend(self.copies_at(s.block, pred)?);
        }
        Ok(out)
    }

    /// Whether the catch edges of block `b` carry phi copies.
    pub fn has_exception_copies(&self, b: BlockId) -> bool {
        self.ir.block(b).is_some_and(|blk| {
            blk.succs
                .iter()
                .any(|s| s.edge.is_catch() && self.has_phis(s.block) && !self.absorbed(s.block))
        })
    }

    /// Whether block `b` is a handler block a region absorbed (a monitor handler's, or a
    /// `finally` copy or rethrow): it is never emitted, and neither are the copies into
    /// its phis. Only asked of blocks with phis, which few handler blocks have.
    fn absorbed(&self, b: BlockId) -> bool {
        self.ledger.handler_blocks.contains(&b)
    }

    /// Whether the block has phis.
    pub fn has_phis(&self, b: BlockId) -> bool {
        self.ir.block(b).is_some_and(|blk| {
            blk.insts
                .first()
                .and_then(|&i| self.ir.inst(i))
                .is_some_and(|i| i.op.is_phi())
        })
    }

    /// The `Exception` value of a handler block (right after its phis).
    pub fn exception_value(&self, h: BlockId) -> Option<ValueId> {
        exception_of(self.ir, h)
    }

    /// Whether an instruction of block `b` or its terminator can throw.
    pub fn may_throw(&self, b: BlockId) -> bool {
        let Some(blk) = self.ir.block(b) else {
            return true;
        };
        matches!(blk.term, Terminator::Throw(_))
            || self
                .ir
                .insts_of(b)
                .any(|(i, inst)| op_may_throw(&inst.op) && !self.ledger.is_removed(i))
    }

    /// Whether block `b` holds an instruction that can throw other than one d8 proves
    /// cannot (a field access on `this` or on another object that is not null there, the
    /// length of such an array, a string constant, a division by a constant other than
    /// zero), or ends in a `throw`.
    pub fn may_throw_unsafe(&self, b: BlockId) -> bool {
        let Some(blk) = self.ir.block(b) else {
            return true;
        };
        if matches!(blk.term, Terminator::Throw(_)) {
            return true;
        }
        let mut here: Vec<ValueId> = Vec::new();
        self.ir.insts_of(b).any(|(i, inst)| {
            let safe = !op_may_throw(&inst.op)
                || self.ledger.is_removed(i)
                || self.cannot_throw(&inst.op)
                || match inst.op {
                    Op::InstanceGet { obj, .. }
                    | Op::InstancePut { obj, .. }
                    | Op::ArrayLength { array: obj, .. } => {
                        self.second_try
                            && self
                                .non_null
                                .get_or_init(|| NonNull::new(self.ir))
                                .at(self.ir, &self.dom, obj, b, &here)
                    }
                    _ => false,
                };
            here.extend(dereferenced(self.ir, &inst.op).map(|v| uncast(self.ir, v)));
            !safe
        })
    }

    pub(crate) fn cannot_throw(&self, op: &Op) -> bool {
        match *op {
            Op::InstanceGet { obj, .. } | Op::InstancePut { obj, .. } => Some(obj) == self.this,
            // A folded string reads as the pool string it stands for (`docs/DEOBF.md` §2.2).
            Op::Const {
                value: ConstValue::String(_) | ConstValue::Text(_),
                ..
            } => true,
            // A static call whose callee only computes on its registers (a leaf method of
            // the program that resolves, initialises nothing and holds nothing that can
            // throw) or is a pure arithmetic method of `java.lang` (`Long.signum`, ...).
            Op::Invoke { .. } => self.pure_static_call(op),
            _ => divides_by_constant(self.ir, op),
        }
    }

    /// Whether `op` cannot throw and touches no memory, so it may move across a lock's
    /// release: a string constant, a division by a constant other than zero, or a call
    /// [`pure_static_call`](Self::pure_static_call) accepts. A field access on `this` cannot
    /// throw either, but it reads or writes the object the lock may guard.
    pub(crate) fn pure_cannot_throw(&self, op: &Op) -> bool {
        match *op {
            Op::Const {
                value: ConstValue::String(_) | ConstValue::Text(_),
                ..
            } => true,
            Op::Invoke { .. } => self.pure_static_call(op),
            _ => divides_by_constant(self.ir, op),
        }
    }

    /// Whether `op` is a static call that cannot throw and touches no memory:
    /// [`Program::static_method_cannot_throw`](dexrs_model::Program::static_method_cannot_throw)
    /// from this method's class, or [`pure_framework_static`](Self::pure_framework_static).
    fn pure_static_call(&self, op: &Op) -> bool {
        let Op::Invoke {
            kind: dexrs_ir::InvokeKind::Static,
            target: dexrs_ir::InvokeTarget::Method(m),
            ..
        } = *op
        else {
            return false;
        };
        let caller = self.symbols().method(self.ir.method).class;
        self.program.static_method_cannot_throw(caller, m) || self.pure_framework_static(m)
    }

    /// Whether `m` is one of the static arithmetic methods of `java.lang` that every API
    /// level has (so no `NoSuchMethodError`), whose classes the runtime initialises at boot
    /// and whose bodies neither throw nor touch memory, by its exact prototype.
    fn pure_framework_static(&self, m: dexrs_model::MethodId) -> bool {
        const PURE: [(&str, &[&str]); 5] = [
            (
                "Ljava/lang/Integer;",
                &[
                    "signum(I)I",
                    "numberOfLeadingZeros(I)I",
                    "numberOfTrailingZeros(I)I",
                    "bitCount(I)I",
                    "highestOneBit(I)I",
                    "lowestOneBit(I)I",
                    "rotateLeft(II)I",
                    "rotateRight(II)I",
                    "reverse(I)I",
                    "reverseBytes(I)I",
                ],
            ),
            (
                "Ljava/lang/Long;",
                &[
                    "signum(J)I",
                    "numberOfLeadingZeros(J)I",
                    "numberOfTrailingZeros(J)I",
                    "bitCount(J)I",
                    "highestOneBit(J)J",
                    "lowestOneBit(J)J",
                    "rotateLeft(JI)J",
                    "rotateRight(JI)J",
                    "reverse(J)J",
                    "reverseBytes(J)J",
                ],
            ),
            (
                "Ljava/lang/Math;",
                &[
                    "abs(I)I",
                    "abs(J)J",
                    "abs(F)F",
                    "abs(D)D",
                    "min(II)I",
                    "min(JJ)J",
                    "min(FF)F",
                    "min(DD)D",
                    "max(II)I",
                    "max(JJ)J",
                    "max(FF)F",
                    "max(DD)D",
                    "signum(F)F",
                    "signum(D)D",
                    "floor(D)D",
                    "ceil(D)D",
                    "round(F)I",
                    "round(D)J",
                    "sqrt(D)D",
                ],
            ),
            (
                "Ljava/lang/Float;",
                &[
                    "floatToIntBits(F)I",
                    "floatToRawIntBits(F)I",
                    "intBitsToFloat(I)F",
                    "isNaN(F)Z",
                    "isInfinite(F)Z",
                ],
            ),
            (
                "Ljava/lang/Double;",
                &[
                    "doubleToLongBits(D)J",
                    "doubleToRawLongBits(D)J",
                    "longBitsToDouble(J)D",
                    "isNaN(D)Z",
                    "isInfinite(D)Z",
                ],
            ),
        ];
        let s = self.program.symbols();
        let ms = s.method(m);
        let cls = s.type_desc(ms.class);
        let Some((_, sigs)) = PURE.iter().find(|(c, _)| *c == cls) else {
            return false;
        };
        let name = s.get_string(ms.name).unwrap_or("");
        let proto = s.proto_descriptor(ms.proto);
        sigs.iter()
            .any(|sig| sig.strip_prefix(name).is_some_and(|rest| rest == proto))
    }

    pub fn removed(&self, i: InstId) -> bool {
        self.ledger.is_removed(i)
    }

    pub fn remove(&mut self, i: InstId, why: Removal) {
        self.ledger.remove(i, why);
    }
}

/// The `Exception` value of handler block `h`: its first instruction after the phis.
pub(crate) fn exception_of(ir: &MethodIr, h: BlockId) -> Option<ValueId> {
    for (_, inst) in ir.insts_of(h) {
        match inst.op {
            Op::Phi { .. } => {}
            Op::Exception { dst } => return Some(dst),
            _ => return None,
        }
    }
    None
}

/// The position of every edge `(from, kind, to)` among the predecessors of `to` (the
/// first one when an edge is repeated), built in one pass over the method's edges.
pub(crate) fn pred_slots(ir: &MethodIr) -> HashMap<(BlockId, EdgeKind, BlockId), u32> {
    let mut map = HashMap::with_capacity(ir.blocks.len());
    for to in ir.block_ids() {
        let Some(block) = ir.block(to) else { continue };
        for (k, p) in block.preds.iter().enumerate() {
            map.entry((p.block, p.edge, to)).or_insert(k as u32);
        }
    }
    map
}

/// One phi assignment of an edge: `dst = src` for the phi instruction `phi`, whose
/// argument slot is `slot`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct PhiCopy {
    pub phi: InstId,
    pub dst: ValueId,
    pub src: ValueId,
    pub slot: u32,
}

/// Whether an operation can throw (Dalvik's `CAN_THROW`): what the lifter splits blocks
/// before inside try ranges. Everything that can throw also counts as an effect for
/// expression ordering.
pub(crate) const fn op_may_throw(op: &Op) -> bool {
    match op {
        Op::Const { value, .. } => !matches!(value, ConstValue::I32(_) | ConstValue::I64(_)),
        Op::Phi { .. } | Op::Exception { .. } | Op::Unary { .. } | Op::Compare { .. } => false,
        Op::Binary { op, kind, .. } => {
            matches!(op, dexrs_ir::BinOp::Div | dexrs_ir::BinOp::Rem)
                && matches!(kind, dexrs_ir::NumKind::Int | dexrs_ir::NumKind::Long)
        }
        _ => true,
    }
}

/// Whether evaluating an operation can have an effect that orders it against other
/// effects: what can throw, except a division by a constant other than zero.
pub(crate) fn op_effectful(ir: &MethodIr, op: &Op) -> bool {
    op_may_throw(op) && !divides_by_constant(ir, op)
}

/// Whether `op` is a division or remainder by a constant other than zero, which cannot
/// throw (d8 and R8 leave it out of the ranges of its handlers).
fn divides_by_constant(ir: &MethodIr, op: &Op) -> bool {
    let Op::Binary {
        op: dexrs_ir::BinOp::Div | dexrs_ir::BinOp::Rem,
        rhs,
        ..
    } = *op
    else {
        return false;
    };
    ir.value(rhs)
        .and_then(|v| v.def.inst())
        .and_then(|i| ir.inst(i))
        .is_some_and(|i| {
            matches!(i.op, Op::Const { value: ConstValue::I32(x), .. } if x != 0)
                || matches!(i.op, Op::Const { value: ConstValue::I64(x), .. } if x != 0)
        })
}

/// The object `op` dereferences: it throws when that object is null.
fn dereferenced(ir: &MethodIr, op: &Op) -> Option<ValueId> {
    match *op {
        Op::InstanceGet { obj, .. }
        | Op::InstancePut { obj, .. }
        | Op::MonitorEnter { obj }
        | Op::MonitorExit { obj } => Some(obj),
        Op::ArrayLength { array, .. } | Op::ArrayGet { array, .. } | Op::ArrayPut { array, .. } => {
            Some(array)
        }
        Op::Invoke {
            kind:
                dexrs_ir::InvokeKind::Virtual
                | dexrs_ir::InvokeKind::Interface
                | dexrs_ir::InvokeKind::Direct
                | dexrs_ir::InvokeKind::Super,
            args,
            ..
        } => ir.operands_of(args).first().copied(),
        _ => None,
    }
}

/// The value `v` is a cast of, through any casts.
fn uncast(ir: &MethodIr, v: ValueId) -> ValueId {
    let mut cur = v;
    for _ in 0..32 {
        match ir
            .value(cur)
            .and_then(|d| d.def.inst())
            .and_then(|i| ir.inst(i))
            .map(|i| i.op)
        {
            Some(Op::CheckCast { obj, .. }) => cur = obj,
            _ => break,
        }
    }
    cur
}

/// Where the values of a method are known not to be null: R8 leaves an access of such an
/// object out of the ranges of its handlers.
#[derive(Debug, Default)]
pub(crate) struct NonNull {
    /// Per value (casts aside): the blocks from whose start on it is not null. Each is
    /// entered only from the test or the access that proves it.
    from: HashMap<ValueId, Vec<BlockId>>,
}

impl NonNull {
    /// The facts of `ir`: after an access of an object, and where a test found it.
    fn new(ir: &MethodIr) -> Self {
        let mut out = Self::default();
        for b in ir.block_ids() {
            let Some(blk) = ir.block(b) else { continue };
            // The block an edge of `b` enters, when nothing else does.
            let alone = |to: BlockId| {
                ir.block(to)
                    .is_some_and(|x| x.preds.len() == 1)
                    .then_some(to)
            };
            let used: Vec<ValueId> = blk
                .insts
                .iter()
                .filter_map(|&i| ir.inst(i))
                .filter_map(|i| dereferenced(ir, &i.op))
                .collect();
            if !used.is_empty() {
                for s in blk.succs.iter().filter(|s| !s.edge.is_catch()) {
                    if let Some(to) = alone(s.block) {
                        for &v in &used {
                            out.from.entry(uncast(ir, v)).or_default().push(to);
                        }
                    }
                }
            }
            if let Terminator::If {
                cond,
                lhs,
                rhs: None,
                then_,
                else_,
            } = blk.term
            {
                let to = match cond {
                    dexrs_ir::Cond::Ne => then_,
                    dexrs_ir::Cond::Eq => else_,
                    _ => continue,
                };
                if let Some(to) = alone(to) {
                    out.from.entry(uncast(ir, lhs)).or_default().push(to);
                }
            }
        }
        out
    }

    /// Whether `v` is not null in block `b`, once the values `here` were accessed in it.
    fn at(&self, ir: &MethodIr, dom: &DomTree, v: ValueId, b: BlockId, here: &[ValueId]) -> bool {
        let v = uncast(ir, v);
        let created = ir
            .value(v)
            .and_then(|d| d.def.inst())
            .and_then(|i| ir.inst(i))
            .is_some_and(|i| {
                matches!(
                    i.op,
                    Op::NewInstance { .. }
                        | Op::NewArray { .. }
                        | Op::FilledNewArray { .. }
                        | Op::Exception { .. }
                )
            });
        created
            || here.contains(&v)
            || self
                .from
                .get(&v)
                .is_some_and(|f| f.iter().any(|&s| dom.dominates(s, b)))
    }
}

/// Facts about the method from the program.
pub(crate) fn method_info(ir: &MethodIr, program: &Program<'_>) -> Result<MethodInfo> {
    let s = program.symbols();
    let sym = s.get_method(ir.method).ok_or(Error::Malformed {
        what: "the method is not interned",
        block: None,
    })?;
    let access = program
        .method_decl(ir.method)
        .map_or_else(|| AccessFlags(0), |d| d.access);
    let name = s.get_string(sym.name).unwrap_or("");
    let mut kind = MethodKind::of(name, access);
    // A method without a declaration: decide by its parameters (an instance method's IR
    // has `this` first, one more parameter than its prototype).
    if program.method_decl(ir.method).is_none() && name != "<init>" && name != "<clinit>" {
        let declared = s.get_proto(sym.proto).map_or(0, |p| p.params.len());
        kind = if ir.params.len() > declared {
            MethodKind::Instance
        } else {
            MethodKind::Static
        };
    }
    Ok(MethodInfo {
        id: ir.method,
        class: sym.class,
        kind,
        declared_synchronized: access.is_declared_synchronized()
            || (access.contains(AccessFlags::SYNCHRONIZED)
                && !access.contains(AccessFlags::NATIVE)),
    })
}

/// Whether `m` is an `<init>` method.
pub(crate) fn is_init(symbols: &Symbols, m: MethodId) -> bool {
    symbols
        .get_method(m)
        .and_then(|sym| symbols.get_string(sym.name))
        .is_some_and(|n| n == "<init>")
}

/// The receiver of a direct `<init>` call, if `op` is one.
pub(crate) fn init_receiver(
    ir: &MethodIr,
    symbols: &Symbols,
    op: &Op,
) -> Option<(ValueId, MethodId)> {
    match *op {
        Op::Invoke {
            kind: InvokeKind::Direct,
            target: InvokeTarget::Method(m),
            args,
            ..
        } if is_init(symbols, m) => ir.operands_of(args).first().map(|&v| (v, m)),
        _ => None,
    }
}
