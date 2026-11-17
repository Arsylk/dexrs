//! Building a method's IR, as the lifter does in one forward pass.

use std::collections::HashSet;

use dexrs_insn::CodeUnit;
use dexrs_model::{MethodId, TypeId};

use crate::block::{Block, Catch, EdgeKind, Pred, Succ, Terminator, derive_succs};
use crate::error::{Error, Result};
use crate::ids::{
    ArrayDataId, BlockId, ExternFieldId, ExternId, InstId, LocalRangeId, SwitchId, TextId, ValueId,
};
use crate::meta::MethodMeta;
use crate::method::{LocalBinding, MethodIr};
use crate::op::{ArrayData, ExternField, ExternMethod, Inst, Op, Operands, SwitchTable};
use crate::value::{Def, TypeHint, Value};
use crate::work;

/// The position of an edge among its source block's successors: the source block, then 0
/// for the terminator's successors or 1 for the catches, then the index in that group (a
/// catch-all takes `u32::MAX`, since it always comes last). Sorting a block's predecessors
/// by this key gives the order [`IrBuilder::finish`] derives.
type EdgeKey = (u32, u8, u32);

/// The number of typed catches of a block up to which [`IrBuilder::add_catch`] finds a
/// repeated type by scanning them; past it, a set indexes them.
const SCAN_LIMIT: u32 = 16;

/// A block while it is being built.
#[derive(Clone, Debug)]
struct Draft {
    start: CodeUnit,
    phis: Vec<InstId>,
    excs: Vec<InstId>,
    body: Vec<InstId>,
    term: Option<(Terminator, Option<CodeUnit>)>,
    catches: Vec<Catch>,
    /// How many of `catches` have a type.
    typed: u32,
    /// Whether `catches` ends with a catch-all.
    catch_all: bool,
    /// The incoming edges and their positions, in the order they were added.
    pred_keys: Vec<EdgeKey>,
    preds: Vec<Pred>,
    /// Whether `pred_keys` ascend, so `preds` is in its final order.
    preds_sorted: bool,
}

/// Builds one [`MethodIr`]: the API `dexrs-lift` constructs SSA with.
///
/// # How the lifter uses it
///
/// 1. [`new_block`](Self::new_block) for every block, the entry first (or name it with
///    [`set_entry`](Self::set_entry)), and [`new_param`](Self::new_param) for every
///    incoming value, `this` first.
/// 2. Per instruction: [`new_value`](Self::new_value) for its result, then
///    [`push_inst`](Self::push_inst), which records the definition. Pool operands
///    (invoke arguments, `filled-new-array` elements) come from
///    [`operands`](Self::operands). Phis are pushed like any instruction, with
///    [`Operands::EMPTY`] while incomplete; they are placed before every other
///    instruction of their block whenever they are pushed, and an `Exception` right
///    after them. [`set_phi_args`](Self::set_phi_args) gives a phi its arguments once
///    the block is sealed, one per entry of [`preds`](Self::preds), in that order.
/// 3. Per block: [`set_term`](Self::set_term) with the code unit of the terminating
///    instruction, or `None` when the block falls through, and
///    [`add_catch`](Self::add_catch) per handler in priority order.
///    [`add_switch_table`](Self::add_switch_table) and
///    [`add_array_data`](Self::add_array_data) store the payload contents first.
/// 4. Trivial phis go with [`replace_phi`](Self::replace_phi), which forwards every use of
///    the phi's value, past and future, to the replacement; [`resolve`](Self::resolve)
///    gives the value a variable currently stands for. Dead phis go with
///    [`remove_inst`](Self::remove_inst).
/// 5. [`bind_local`](Self::bind_local) records a value a debug local holds and
///    [`set_locals_ended`](Self::set_locals_ended) the count of local ranges a write ended
///    early (`docs/IR.md` §6).
/// 6. [`finish`](Self::finish) rewrites every operand through the forwarding, drops what
///    was removed and renumbers the rest in creation order
///    ([`finish_with_remap`](Self::finish_with_remap) also returns the renumbering), and
///    derives `succs` and `preds`. The local bindings are renumbered the same way.
///    [`MethodMeta`] holds no value or instruction ids, so it is carried over unchanged.
///
/// # Edge order
///
/// A block's predecessors are ordered by the predecessor's id, then by the position of the
/// edge among the predecessor's successors (see [`derive_succs`]). Edges may be added in
/// any order: each is appended, and [`preds`](Self::preds) puts a block's edges in that
/// order when it is asked for them, so its answer is final once every edge into the block
/// has been added: seal a block only then. [`add_catch`](Self::add_catch) keeps typed
/// catches in the order they are added and puts a catch-all after them, as DEX tries
/// them; a type the block already catches, or a second catch-all, adds nothing. Every
/// edge costs constant time to add, however many a block has.
///
/// # Misuse
///
/// No method panics. A call naming an id the builder did not hand out, or one it cannot
/// carry out, records the first [`Error`] and is otherwise ignored; `finish` returns it.
/// A misuse the IR can represent (an `Exception` outside a handler, a use before its
/// definition, a block without a terminator) is built as given and left to
/// [`verify`](crate::verify()).
#[derive(Clone, Debug)]
pub struct IrBuilder {
    method: MethodId,
    meta: MethodMeta,
    entry: Option<BlockId>,
    blocks: Vec<Draft>,
    insts: Vec<Inst>,
    removed: Vec<bool>,
    defs: Vec<Option<Def>>,
    hints: Vec<TypeHint>,
    forward: Vec<ValueId>,
    operands: Vec<ValueId>,
    switch_tables: Vec<SwitchTable>,
    array_data: Vec<ArrayData>,
    texts: Vec<Box<[u16]>>,
    externs: Vec<ExternMethod>,
    extern_fields: Vec<ExternField>,
    params: Vec<ValueId>,
    bindings: Vec<LocalBinding>,
    locals_ended: u32,
    error: Option<Error>,
    scratch: Vec<Succ>,
    /// The typed catches of the blocks with more than [`SCAN_LIMIT`] of them.
    catch_index: HashSet<(u32, TypeId)>,
    /// Scratch for putting a block's predecessors in order.
    pred_scratch: Vec<(EdgeKey, Pred)>,
}

/// How [`IrBuilder::finish_with_remap`] renumbered the builder's ids.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Remap {
    values: Vec<Option<ValueId>>,
    insts: Vec<Option<InstId>>,
}

impl Remap {
    /// The id in the finished method of the builder's value `old`: the value itself, or
    /// what it was forwarded to by [`replace_phi`](IrBuilder::replace_phi); `None` when
    /// its definition was removed.
    #[must_use]
    pub fn value(&self, old: ValueId) -> Option<ValueId> {
        self.values.get(old.index()).copied().flatten()
    }

    /// The id in the finished method of the builder's instruction `old`, `None` when it
    /// was removed.
    #[must_use]
    pub fn inst(&self, old: InstId) -> Option<InstId> {
        self.insts.get(old.index()).copied().flatten()
    }
}

impl IrBuilder {
    /// A builder for `method` with the code item's `meta`.
    #[must_use]
    pub fn new(method: MethodId, meta: MethodMeta) -> Self {
        Self {
            method,
            meta,
            entry: None,
            blocks: Vec::new(),
            insts: Vec::new(),
            removed: Vec::new(),
            defs: Vec::new(),
            hints: Vec::new(),
            forward: Vec::new(),
            operands: Vec::new(),
            switch_tables: Vec::new(),
            array_data: Vec::new(),
            texts: Vec::new(),
            externs: Vec::new(),
            extern_fields: Vec::new(),
            params: Vec::new(),
            bindings: Vec::new(),
            locals_ended: 0,
            error: None,
            scratch: Vec::new(),
            catch_index: HashSet::new(),
            pred_scratch: Vec::new(),
        }
    }

    /// Reserves room for `blocks` more blocks, `insts` more instructions and `values`
    /// more values, as sized from the code item.
    pub fn reserve(&mut self, blocks: usize, insts: usize, values: usize) {
        self.blocks.reserve(blocks);
        self.insts.reserve(insts);
        self.removed.reserve(insts);
        self.defs.reserve(values);
        self.hints.reserve(values);
        self.forward.reserve(values);
    }

    /// The method being built.
    #[must_use]
    pub const fn method(&self) -> MethodId {
        self.method
    }

    /// The code item's metadata.
    #[must_use]
    pub const fn meta(&self) -> &MethodMeta {
        &self.meta
    }

    /// The code item's metadata, to fill in while lifting.
    pub const fn meta_mut(&mut self) -> &mut MethodMeta {
        &mut self.meta
    }

    /// The first error recorded, which [`finish`](Self::finish) will return.
    #[must_use]
    pub const fn error(&self) -> Option<Error> {
        self.error
    }

    fn fail(&mut self, e: Error) {
        if self.error.is_none() {
            self.error = Some(e);
        }
    }

    fn has_block(&self, b: BlockId) -> bool {
        b.index() < self.blocks.len()
    }

    fn has_value(&self, v: ValueId) -> bool {
        v.index() < self.defs.len()
    }

    // ---- blocks ----

    /// A new block whose first code unit is `start`. The first block created is the
    /// entry unless [`set_entry`](Self::set_entry) names another.
    pub fn new_block(&mut self, start: CodeUnit) -> BlockId {
        let Some(id) = BlockId::from_index(self.blocks.len()) else {
            self.fail(Error::TooMany { what: "blocks" });
            return BlockId(u32::MAX);
        };
        self.blocks.push(Draft {
            start,
            phis: Vec::new(),
            excs: Vec::new(),
            body: Vec::new(),
            term: None,
            catches: Vec::new(),
            typed: 0,
            catch_all: false,
            pred_keys: Vec::new(),
            preds: Vec::new(),
            preds_sorted: true,
        });
        id
    }

    /// Makes `block` the entry.
    pub fn set_entry(&mut self, block: BlockId) {
        if self.has_block(block) {
            self.entry = Some(block);
        } else {
            self.fail(Error::UnknownBlock {
                call: "set_entry",
                block,
            });
        }
    }

    /// The entry block: the one [`set_entry`](Self::set_entry) named, else the first.
    #[must_use]
    pub fn entry(&self) -> Option<BlockId> {
        self.entry
            .or_else(|| (!self.blocks.is_empty()).then_some(BlockId(0)))
    }

    /// The number of blocks created.
    #[must_use]
    pub fn block_count(&self) -> usize {
        self.blocks.len()
    }

    /// The first code unit of `block`.
    #[must_use]
    pub fn block_start(&self, block: BlockId) -> Option<CodeUnit> {
        self.blocks.get(block.index()).map(|b| b.start)
    }

    /// The incoming edges of `block` added so far, in their final order: the order a phi
    /// of the block takes its arguments in once every edge into it is added.
    ///
    /// It takes `&mut self` because edges are appended as they come and put in order here,
    /// once per block for each batch of out-of-order additions, so that adding an edge
    /// costs constant time whatever order the lifter adds them in.
    pub fn preds(&mut self, block: BlockId) -> &[Pred] {
        self.sort_preds(block.index());
        self.blocks
            .get(block.index())
            .map_or(&[], |b| b.preds.as_slice())
    }

    /// Puts the predecessors of block `b` in their final order.
    fn sort_preds(&mut self, b: usize) {
        let Some(draft) = self.blocks.get_mut(b) else {
            return;
        };
        if draft.preds_sorted {
            return;
        }
        let scratch = &mut self.pred_scratch;
        scratch.clear();
        scratch.extend(
            draft
                .pred_keys
                .iter()
                .copied()
                .zip(draft.preds.iter().copied()),
        );
        // Keys are unique: a source block, its edge group and the edge's index in it.
        scratch.sort_unstable_by_key(|&(k, _)| k);
        draft.pred_keys.clear();
        draft.preds.clear();
        for &(k, p) in scratch.iter() {
            draft.pred_keys.push(k);
            draft.preds.push(p);
        }
        draft.preds_sorted = true;
    }

    /// The terminator [`set_term`](Self::set_term) gave `block` and its position, as given
    /// (before forwarding); `None` before the call.
    #[must_use]
    pub fn term(&self, block: BlockId) -> Option<(Terminator, Option<CodeUnit>)> {
        self.blocks.get(block.index()).and_then(|b| b.term)
    }

    /// The handlers [`add_catch`](Self::add_catch) gave `block` so far, in priority order.
    #[must_use]
    pub fn catches(&self, block: BlockId) -> &[Catch] {
        self.blocks
            .get(block.index())
            .map_or(&[], |b| b.catches.as_slice())
    }

    // ---- values ----

    /// A new value with type hint `hint`, defined by the instruction that names it as its
    /// destination in [`push_inst`](Self::push_inst).
    pub fn new_value(&mut self, hint: TypeHint) -> ValueId {
        let Some(id) = ValueId::from_index(self.defs.len()) else {
            self.fail(Error::TooMany { what: "values" });
            return ValueId(u32::MAX);
        };
        self.defs.push(None);
        self.hints.push(hint);
        self.forward.push(id);
        id
    }

    /// A new incoming value: the next entry of the method's parameters (`this` first).
    pub fn new_param(&mut self, hint: TypeHint) -> ValueId {
        let Ok(k) = u16::try_from(self.params.len()) else {
            self.fail(Error::TooMany { what: "parameters" });
            return ValueId(u32::MAX);
        };
        let v = self.new_value(hint);
        if let Some(slot) = self.defs.get_mut(v.index()) {
            *slot = Some(Def::Param(k));
            self.params.push(v);
        }
        v
    }

    /// The number of values created.
    #[must_use]
    pub fn value_count(&self) -> usize {
        self.defs.len()
    }

    /// The type hint of `value`.
    #[must_use]
    pub fn hint(&self, value: ValueId) -> Option<TypeHint> {
        self.hints.get(value.index()).copied()
    }

    /// Replaces the type hint of `value`, for what a later use proves (a `const 0` that
    /// flows into a reference use becomes [`TypeHint::Null`]).
    pub fn set_hint(&mut self, value: ValueId, hint: TypeHint) {
        match self.hints.get_mut(value.index()) {
            Some(slot) => *slot = hint,
            None => self.fail(Error::UnknownValue {
                call: "set_hint",
                value,
            }),
        }
    }

    /// The definition of `value` recorded so far, `None` before its instruction is pushed.
    #[must_use]
    pub fn def(&self, value: ValueId) -> Option<Def> {
        self.defs.get(value.index()).copied().flatten()
    }

    /// The value `value` stands for after the replacements made so far: itself, or the
    /// end of its chain of [`replace_phi`](Self::replace_phi) forwardings.
    pub fn resolve(&mut self, value: ValueId) -> ValueId {
        let mut root = value;
        while let Some(&next) = self.forward.get(root.index()) {
            if next == root {
                break;
            }
            root = next;
        }
        let mut cur = value;
        while cur != root {
            let Some(slot) = self.forward.get_mut(cur.index()) else {
                break;
            };
            let next = *slot;
            *slot = root;
            cur = next;
        }
        root
    }

    // ---- instructions ----

    /// Appends an instruction with operation `op`, lifted from code unit `at`, to `block`,
    /// and records it as the definition of `op`'s destination.
    ///
    /// A [`Phi`](Op::Phi) goes after the block's other phis and before everything else,
    /// an [`Exception`](Op::Exception) after the phis, anything else at the end.
    pub fn push_inst(&mut self, block: BlockId, op: Op, at: CodeUnit) -> InstId {
        let Some(id) = InstId::from_index(self.insts.len()) else {
            self.fail(Error::TooMany {
                what: "instructions",
            });
            return InstId(u32::MAX);
        };
        self.insts.push(Inst { op, block, at });
        self.removed.push(false);
        self.check_operands("push_inst", id, &op);
        let Some(draft) = self.blocks.get_mut(block.index()) else {
            self.fail(Error::UnknownBlock {
                call: "push_inst",
                block,
            });
            return id;
        };
        let def = match op {
            Op::Phi { .. } => {
                draft.phis.push(id);
                Def::Phi(id)
            }
            Op::Exception { .. } => {
                draft.excs.push(id);
                Def::Exception(id)
            }
            _ => {
                draft.body.push(id);
                Def::Inst(id)
            }
        };
        if let Some(dst) = op.dst() {
            match self.defs.get_mut(dst.index()) {
                None => self.fail(Error::UnknownValue {
                    call: "push_inst",
                    value: dst,
                }),
                Some(slot) => match *slot {
                    None => *slot = Some(def),
                    Some(first) => {
                        self.fail(Error::ValueDefinedTwice {
                            value: dst,
                            first,
                            inst: id,
                        });
                    }
                },
            }
        }
        id
    }

    fn check_operands(&mut self, call: &'static str, inst: InstId, op: &Op) {
        for v in op.fixed_uses().into_iter().flatten() {
            if !self.has_value(v) {
                self.fail(Error::UnknownValue { call, value: v });
            }
        }
        if let Some(ops) = op.list() {
            if ops.range().is_none_or(|r| r.end > self.operands.len()) {
                self.fail(Error::OperandsOutOfPool {
                    call,
                    inst,
                    operands: ops,
                    pool: self.operands.len(),
                });
            }
        }
    }

    /// Instruction `inst` as pushed (its operands as given, before forwarding).
    #[must_use]
    pub fn inst(&self, inst: InstId) -> Option<&Inst> {
        self.insts.get(inst.index())
    }

    /// The number of instructions pushed, removed ones included.
    #[must_use]
    pub fn inst_count(&self) -> usize {
        self.insts.len()
    }

    /// Whether `inst` was removed by [`replace_phi`](Self::replace_phi) or
    /// [`remove_inst`](Self::remove_inst).
    #[must_use]
    pub fn is_removed(&self, inst: InstId) -> bool {
        self.removed.get(inst.index()).copied().unwrap_or(false)
    }

    /// Appends `values` to the operand pool and returns the slice that names them.
    pub fn operands(&mut self, values: &[ValueId]) -> Operands {
        if values.is_empty() {
            return Operands::EMPTY;
        }
        for &v in values {
            if !self.has_value(v) {
                self.fail(Error::UnknownValue {
                    call: "operands",
                    value: v,
                });
            }
        }
        let (Ok(start), Ok(len)) = (
            u32::try_from(self.operands.len()),
            u32::try_from(values.len()),
        ) else {
            self.fail(Error::TooMany { what: "operands" });
            return Operands::EMPTY;
        };
        if start.checked_add(len).is_none() {
            self.fail(Error::TooMany { what: "operands" });
            return Operands::EMPTY;
        }
        self.operands.extend_from_slice(values);
        Operands { start, len }
    }

    /// The values of the pool slice `ops`, as stored (before forwarding).
    #[must_use]
    pub fn operands_of(&self, ops: Operands) -> &[ValueId] {
        ops.range()
            .and_then(|r| self.operands.get(r))
            .unwrap_or(&[])
    }

    fn live_phi(&mut self, call: &'static str, phi: InstId) -> Option<ValueId> {
        let Some(inst) = self.insts.get(phi.index()) else {
            self.fail(Error::UnknownInst { call, inst: phi });
            return None;
        };
        let Op::Phi { dst, .. } = inst.op else {
            self.fail(Error::NotAPhi { call, inst: phi });
            return None;
        };
        if self.is_removed(phi) {
            self.fail(Error::InstRemoved { call, inst: phi });
            return None;
        }
        Some(dst)
    }

    /// Gives phi `phi` its arguments, one per entry of its block's
    /// [`preds`](Self::preds), in that order.
    pub fn set_phi_args(&mut self, phi: InstId, args: &[ValueId]) {
        if self.live_phi("set_phi_args", phi).is_none() {
            return;
        }
        let ops = self.operands(args);
        if let Some(inst) = self.insts.get_mut(phi.index()) {
            inst.op.set_list(ops);
        }
    }

    /// The arguments of phi `phi` as stored (before forwarding).
    #[must_use]
    pub fn phi_args(&self, phi: InstId) -> Option<&[ValueId]> {
        match self.insts.get(phi.index())?.op {
            Op::Phi { args, .. } => Some(self.operands_of(args)),
            _ => None,
        }
    }

    /// Removes the trivial phi `phi` and forwards every use of its value to `by` (to what
    /// `by` stands for, once resolved).
    pub fn replace_phi(&mut self, phi: InstId, by: ValueId) {
        let Some(dst) = self.live_phi("replace_phi", phi) else {
            return;
        };
        if !self.has_value(by) {
            self.fail(Error::UnknownValue {
                call: "replace_phi",
                value: by,
            });
            return;
        }
        let target = self.resolve(by);
        if target == dst {
            self.fail(Error::PhiReplacedByItself {
                inst: phi,
                value: dst,
            });
            return;
        }
        if let (Some(r), Some(f)) = (
            self.removed.get_mut(phi.index()),
            self.forward.get_mut(dst.index()),
        ) {
            *r = true;
            *f = target;
        }
    }

    /// Removes instruction `inst`. The value it defines, if any, is dropped by
    /// [`finish`](Self::finish), which fails if anything still uses it.
    pub fn remove_inst(&mut self, inst: InstId) {
        match self.removed.get_mut(inst.index()) {
            Some(r) => *r = true,
            None => self.fail(Error::UnknownInst {
                call: "remove_inst",
                inst,
            }),
        }
    }

    // ---- local bindings ----

    /// Records that debug local `local` (an index into the `locals` of the method's
    /// [`MethodMeta`]) acquires `value` at code unit `at` (`docs/IR.md` §6).
    ///
    /// [`finish`](Self::finish) renumbers the value as it renumbers every operand, so a
    /// binding of a phi replaced by [`replace_phi`](Self::replace_phi) names its
    /// replacement; a binding whose value was removed is dropped.
    pub fn bind_local(&mut self, local: LocalRangeId, value: ValueId, at: CodeUnit) {
        if local.index() >= self.meta.locals.len() {
            self.fail(Error::UnknownLocal {
                call: "bind_local",
                local,
            });
        } else if value.index() >= self.defs.len() {
            self.fail(Error::UnknownValue {
                call: "bind_local",
                value,
            });
        } else {
            self.bindings.push(LocalBinding { local, value, at });
        }
    }

    /// The bindings recorded so far, in the order they were recorded.
    #[must_use]
    pub fn local_bindings(&self) -> &[LocalBinding] {
        &self.bindings
    }

    /// Sets how many local ranges a write ended before their end
    /// ([`MethodIr::locals_ended`]).
    pub fn set_locals_ended(&mut self, count: u32) {
        self.locals_ended = count;
    }

    // ---- payloads ----

    /// Stores a switch table and returns its id.
    pub fn add_switch_table(&mut self, table: SwitchTable) -> SwitchId {
        let Some(id) = SwitchId::from_index(self.switch_tables.len()) else {
            self.fail(Error::TooMany {
                what: "switch tables",
            });
            return SwitchId(u32::MAX);
        };
        self.switch_tables.push(table);
        id
    }

    /// Stores the contents of a `fill-array-data` payload and returns its id.
    pub fn add_array_data(&mut self, data: ArrayData) -> ArrayDataId {
        let Some(id) = ArrayDataId::from_index(self.array_data.len()) else {
            self.fail(Error::TooMany {
                what: "array payloads",
            });
            return ArrayDataId(u32::MAX);
        };
        self.array_data.push(data);
        id
    }

    /// Stores a string the program's pool does not hold, as UTF-16 code units, and returns
    /// its id for a [`ConstValue::Text`](crate::ConstValue::Text) (`docs/IR.md` §1).
    pub fn add_text(&mut self, units: impl Into<Box<[u16]>>) -> TextId {
        let Some(id) = TextId::from_index(self.texts.len()) else {
            self.fail(Error::TooMany { what: "texts" });
            return TextId(u32::MAX);
        };
        self.texts.push(units.into());
        id
    }

    /// Stores a framework method without a `MethodId` and returns its id for an
    /// [`InvokeTarget::Extern`](crate::InvokeTarget::Extern) call (`docs/IR.md` §1).
    pub fn add_extern(&mut self, method: ExternMethod) -> ExternId {
        let Some(id) = ExternId::from_index(self.externs.len()) else {
            self.fail(Error::TooMany { what: "externs" });
            return ExternId(u32::MAX);
        };
        self.externs.push(method);
        id
    }

    /// Stores a framework static field without a `FieldId` and returns its id for a
    /// [`FieldTarget::Extern`](crate::FieldTarget::Extern) read (`docs/IR.md` §1).
    pub fn add_extern_field(&mut self, field: ExternField) -> ExternFieldId {
        let Some(id) = ExternFieldId::from_index(self.extern_fields.len()) else {
            self.fail(Error::TooMany {
                what: "extern fields",
            });
            return ExternFieldId(u32::MAX);
        };
        self.extern_fields.push(field);
        id
    }

    // ---- edges ----

    /// Ends `block` with `term`, lifted from the instruction at `at`, or `at: None` when
    /// the block falls through (a [`Goto`](Terminator::Goto) without an instruction). A
    /// second call replaces the first, edges included.
    pub fn set_term(&mut self, block: BlockId, term: Terminator, at: Option<CodeUnit>) {
        if !self.has_block(block) {
            self.fail(Error::UnknownBlock {
                call: "set_term",
                block,
            });
            return;
        }
        let mut succs = core::mem::take(&mut self.scratch);
        succs.clear();
        if let Err(table) = derive_succs(&term, at, &[], &self.switch_tables, &mut succs) {
            self.scratch = succs;
            self.fail(Error::UnknownSwitch { block, table });
            return;
        }
        if let Some(bad) = succs.iter().find(|s| !self.has_block(s.block)) {
            let target = bad.block;
            self.scratch = succs;
            self.fail(Error::UnknownBlock {
                call: "set_term",
                block: target,
            });
            return;
        }
        if let Some(v) = term
            .uses()
            .into_iter()
            .flatten()
            .find(|&v| !self.has_value(v))
        {
            self.scratch = succs;
            self.fail(Error::UnknownValue {
                call: "set_term",
                value: v,
            });
            return;
        }
        let old = self
            .blocks
            .get_mut(block.index())
            .and_then(|d| d.term.take());
        if let Some((old_term, old_at)) = old {
            let mut old_succs = Vec::new();
            if derive_succs(&old_term, old_at, &[], &self.switch_tables, &mut old_succs).is_ok() {
                for s in old_succs {
                    if let Some(d) = self.blocks.get_mut(s.block.index()) {
                        remove_edges(d, block.0, 0);
                    }
                }
            }
        }
        for (i, s) in succs.iter().enumerate() {
            if let Some(d) = self.blocks.get_mut(s.block.index()) {
                insert_edge(
                    d,
                    (block.0, 0, i as u32),
                    Pred {
                        block,
                        edge: s.edge,
                    },
                );
            }
        }
        if let Some(d) = self.blocks.get_mut(block.index()) {
            d.term = Some((term, at));
        }
        self.scratch = succs;
    }

    /// Adds a handler to `block`: exceptions of type `ty` (every type for `None`) thrown in
    /// the block enter `handler`. Returns `false`, adding nothing, when the block already
    /// catches `ty` (or already has a catch-all).
    ///
    /// Takes constant time (amortized), however many catches the block has.
    pub fn add_catch(&mut self, block: BlockId, ty: Option<TypeId>, handler: BlockId) -> bool {
        for b in [block, handler] {
            if !self.has_block(b) {
                self.fail(Error::UnknownBlock {
                    call: "add_catch",
                    block: b,
                });
                return false;
            }
        }
        let Some(draft) = self.blocks.get_mut(block.index()) else {
            return false;
        };
        let known = match ty {
            None => draft.catch_all,
            Some(t) if draft.typed < SCAN_LIMIT => {
                work::tick(draft.typed as usize);
                draft.catches.iter().any(|c| c.ty == Some(t))
            }
            Some(t) => {
                work::tick(1);
                self.catch_index.contains(&(block.0, t))
            }
        };
        if known {
            return false;
        }
        let catch = Catch { ty, handler };
        let key = match ty {
            None => {
                draft.catches.push(catch);
                draft.catch_all = true;
                (block.0, 1, u32::MAX)
            }
            Some(t) => {
                let typed = draft.typed;
                draft.catches.insert(typed as usize, catch);
                draft.typed += 1;
                if draft.typed == SCAN_LIMIT {
                    let types = draft.catches.iter().filter_map(|c| c.ty);
                    self.catch_index.extend(types.map(|t| (block.0, t)));
                } else if draft.typed > SCAN_LIMIT {
                    self.catch_index.insert((block.0, t));
                }
                (block.0, 1, typed)
            }
        };
        if let Some(h) = self.blocks.get_mut(handler.index()) {
            insert_edge(
                h,
                key,
                Pred {
                    block,
                    edge: EdgeKind::Catch(ty),
                },
            );
        }
        true
    }

    // ---- finishing ----

    /// Finishes the method: see [`finish_with_remap`](Self::finish_with_remap).
    pub fn finish(self) -> Result<MethodIr> {
        self.finish_with_remap().map(|(ir, _)| ir)
    }

    /// Finishes the method and reports how ids were renumbered.
    ///
    /// Every operand is rewritten through the forwarding of
    /// [`replace_phi`](Self::replace_phi). Removed instructions and the values they
    /// defined are dropped, and the rest keep their creation order under new dense ids;
    /// the operand pool is rebuilt from the slices still in use. Each block lists its phis,
    /// then its `Exception`, then its other instructions; a block without a terminator
    /// gets [`Terminator::Unreachable`], which [`verify`](crate::verify()) rejects. `succs`
    /// is derived with [`derive_succs`] and `preds` is its transpose in the order
    /// [`preds`](Self::preds) gave while building. The local bindings name the renumbered
    /// values, without those whose value was removed, sorted by
    /// [`LocalBinding::key`] and without repeats.
    ///
    /// Fails with the first misuse recorded, with [`Error::NoBlocks`], with
    /// [`Error::UndefinedValue`] for a value nothing defines, and with
    /// [`Error::RemovedValueUsed`] for a use of a value whose definition was removed.
    pub fn finish_with_remap(mut self) -> Result<(MethodIr, Remap)> {
        if let Some(e) = self.error {
            return Err(e);
        }
        let entry = self.entry().ok_or(Error::NoBlocks)?;

        // Values: keep the defined ones in creation order, map forwarded ones to the value
        // they stand for and drop those whose definition was removed.
        let n_values = self.defs.len();
        let mut value_map: Vec<Option<ValueId>> = vec![None; n_values];
        let mut values: Vec<Value> = Vec::with_capacity(n_values);
        for i in 0..n_values {
            let v = ValueId(i as u32);
            if self.forward.get(i) != Some(&v) {
                continue;
            }
            let def = self
                .defs
                .get(i)
                .copied()
                .flatten()
                .ok_or(Error::UndefinedValue { value: v })?;
            if def.inst().is_some_and(|d| self.is_removed(d)) {
                continue;
            }
            let hint = self.hints.get(i).copied().unwrap_or(TypeHint::Unknown);
            if let Some(slot) = value_map.get_mut(i) {
                *slot = Some(ValueId(values.len() as u32));
            }
            values.push(Value { def, hint });
        }
        for i in 0..n_values {
            let root = self.resolve(ValueId(i as u32));
            let mapped = value_map.get(root.index()).copied().flatten();
            if let Some(slot) = value_map.get_mut(i) {
                *slot = mapped;
            }
        }
        let map_value = |v: ValueId| value_map.get(v.index()).copied().flatten();

        // Instructions: keep the live ones in creation order.
        let mut inst_map: Vec<Option<InstId>> = vec![None; self.insts.len()];
        let mut insts: Vec<Inst> = Vec::with_capacity(self.insts.len());
        let mut operands: Vec<ValueId> = Vec::new();
        for (i, inst) in self.insts.iter().enumerate() {
            if self.removed.get(i).copied().unwrap_or(true) {
                continue;
            }
            let old = InstId(i as u32);
            let mut inst = *inst;
            let block = inst.block;
            let used = |value| Error::RemovedValueUsed {
                value,
                block,
                inst: Some(old),
            };
            inst.op.try_map_values(map_value).map_err(used)?;
            if let Some(ops) = inst.op.list() {
                let start = operands.len();
                for &v in ops
                    .range()
                    .and_then(|r| self.operands.get(r))
                    .unwrap_or(&[])
                {
                    operands.push(map_value(v).ok_or_else(|| used(v))?);
                }
                let (Ok(start), Ok(len)) =
                    (u32::try_from(start), u32::try_from(operands.len() - start))
                else {
                    return Err(Error::TooMany { what: "operands" });
                };
                inst.op.set_list(Operands { start, len });
            }
            if let Some(slot) = inst_map.get_mut(i) {
                *slot = Some(InstId(insts.len() as u32));
            }
            insts.push(inst);
        }
        let map_inst = |i: InstId| inst_map.get(i.index()).copied().flatten();
        for value in &mut values {
            value.def = match value.def {
                Def::Inst(i) => Def::Inst(map_inst(i).unwrap_or(i)),
                Def::Phi(i) => Def::Phi(map_inst(i).unwrap_or(i)),
                Def::Exception(i) => Def::Exception(map_inst(i).unwrap_or(i)),
                Def::Param(k) => Def::Param(k),
            };
        }
        let params = self
            .params
            .iter()
            .map(|&v| map_value(v).unwrap_or(v))
            .collect();

        // Blocks, with their edges derived from the terminators and catches.
        let mut blocks: Vec<Block> = Vec::with_capacity(self.blocks.len());
        for (b, draft) in self.blocks.iter().enumerate() {
            let block = BlockId(b as u32);
            let list = draft.phis.iter().chain(&draft.excs).chain(&draft.body);
            let block_insts = list.filter_map(|&i| map_inst(i)).collect();
            let (mut term, term_at) = draft.term.unwrap_or((Terminator::Unreachable, None));
            term.try_map_values(map_value)
                .map_err(|value| Error::RemovedValueUsed {
                    value,
                    block,
                    inst: None,
                })?;
            let mut succs = Vec::new();
            derive_succs(
                &term,
                term_at,
                &draft.catches,
                &self.switch_tables,
                &mut succs,
            )
            .map_err(|table| Error::UnknownSwitch { block, table })?;
            blocks.push(Block {
                insts: block_insts,
                term,
                term_at,
                preds: Vec::new(),
                succs,
                catches: draft.catches.clone(),
                start: draft.start,
            });
        }
        for b in 0..blocks.len() {
            let block = BlockId(b as u32);
            let succs = blocks
                .get(b)
                .map(|blk| blk.succs.clone())
                .unwrap_or_default();
            for s in succs {
                if let Some(target) = blocks.get_mut(s.block.index()) {
                    target.preds.push(Pred {
                        block,
                        edge: s.edge,
                    });
                }
            }
        }
        if cfg!(debug_assertions) {
            for b in 0..self.blocks.len() {
                self.sort_preds(b);
            }
            debug_assert!(
                blocks
                    .iter()
                    .zip(&self.blocks)
                    .all(|(b, d)| b.preds == d.preds),
                "the predecessors kept while building are the transpose finish derives"
            );
        }

        let mut local_bindings: Vec<LocalBinding> = self
            .bindings
            .iter()
            .filter_map(|b| {
                map_value(b.value).map(|value| LocalBinding {
                    local: b.local,
                    value,
                    at: b.at,
                })
            })
            .collect();
        local_bindings.sort_unstable_by_key(LocalBinding::key);
        local_bindings.dedup();

        let ir = MethodIr {
            method: self.method,
            entry,
            blocks,
            insts,
            values,
            operands,
            switch_tables: self.switch_tables,
            array_data: self.array_data,
            params,
            meta: self.meta,
            local_bindings,
            locals_ended: self.locals_ended,
            texts: self.texts,
            externs: self.externs,
            extern_fields: self.extern_fields,
        };
        Ok((
            ir,
            Remap {
                values: value_map,
                insts: inst_map,
            },
        ))
    }
}

/// Adds the edge `pred` with position `key` to the predecessors of `target`, noting
/// whether they are still in order.
fn insert_edge(target: &mut Draft, key: EdgeKey, pred: Pred) {
    if target.pred_keys.last().is_some_and(|&last| last > key) {
        target.preds_sorted = false;
    }
    target.pred_keys.push(key);
    target.preds.push(pred);
}

/// Removes every edge of group `group` from block `from` out of the predecessors of
/// `target`.
fn remove_edges(target: &mut Draft, from: u32, group: u8) {
    let mut keep = target
        .pred_keys
        .iter()
        .map(|&(b, g, _)| b != from || g != group);
    target.preds.retain(|_| keep.next().unwrap_or(true));
    target
        .pred_keys
        .retain(|&(b, g, _)| b != from || g != group);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::block::Cond;
    use crate::op::{BinOp, ConstValue, NumKind, SwitchCase};

    fn meta() -> MethodMeta {
        MethodMeta {
            registers: 4,
            ins: 1,
            outs: 0,
            units: 32,
            ..MethodMeta::default()
        }
    }

    #[test]
    fn a_diamond_with_a_phi_builds() {
        let mut b = IrBuilder::new(MethodId(7), meta());
        let entry = b.new_block(CodeUnit(0));
        let left = b.new_block(CodeUnit(4));
        let right = b.new_block(CodeUnit(6));
        let join = b.new_block(CodeUnit(8));
        let p = b.new_param(TypeHint::Int32);
        b.set_term(
            entry,
            Terminator::If {
                cond: Cond::Eq,
                lhs: p,
                rhs: None,
                then_: right,
                else_: left,
            },
            Some(CodeUnit(2)),
        );
        let one = b.new_value(TypeHint::Int32);
        b.push_inst(
            left,
            Op::Const {
                dst: one,
                value: ConstValue::I32(1),
            },
            CodeUnit(4),
        );
        b.set_term(left, Terminator::Goto(join), Some(CodeUnit(5)));
        b.set_term(right, Terminator::Goto(join), None);
        let phi_v = b.new_value(TypeHint::Int32);
        let phi = b.push_inst(
            join,
            Op::Phi {
                dst: phi_v,
                args: Operands::EMPTY,
            },
            CodeUnit(8),
        );
        let preds: Vec<_> = b.preds(join).iter().map(|p| (p.block, p.edge)).collect();
        assert_eq!(
            preds,
            [(left, EdgeKind::Jump), (right, EdgeKind::Fallthrough)]
        );
        b.set_phi_args(phi, &[one, p]);
        b.set_term(join, Terminator::Return(Some(phi_v)), Some(CodeUnit(8)));
        let ir = b.finish().unwrap();
        assert_eq!(ir.entry, entry);
        assert_eq!(ir.params, [ValueId(0)]);
        assert_eq!(ir.blocks[3].insts, [InstId(1)]);
        assert_eq!(
            ir.operands_of(ir.phi_args_for_test(InstId(1))),
            [ValueId(1), ValueId(0)]
        );
        let entry_succs: Vec<_> = ir.blocks[0]
            .succs
            .iter()
            .map(|s| (s.block, s.edge))
            .collect();
        assert_eq!(
            entry_succs,
            [(right, EdgeKind::IfTrue), (left, EdgeKind::IfFalse)]
        );
        assert_eq!(
            ir.blocks[1].preds,
            [Pred {
                block: entry,
                edge: EdgeKind::IfFalse
            }]
        );
        assert_eq!(ir.values[2].def, Def::Phi(InstId(1)));
    }

    impl MethodIr {
        fn phi_args_for_test(&self, i: InstId) -> Operands {
            match self.insts[i.index()].op {
                Op::Phi { args, .. } => args,
                _ => panic!("not a phi"),
            }
        }
    }

    #[test]
    fn replaced_phis_forward_their_uses_and_ids_are_compacted() {
        let mut b = IrBuilder::new(MethodId(0), meta());
        let entry = b.new_block(CodeUnit(0));
        let header = b.new_block(CodeUnit(2));
        let exit = b.new_block(CodeUnit(6));
        let p = b.new_param(TypeHint::Int32);
        b.set_term(entry, Terminator::Goto(header), None);
        // A loop header phi that turns out trivial: [entry: p, header: itself].
        let phi_v = b.new_value(TypeHint::Int32);
        let phi = b.push_inst(
            header,
            Op::Phi {
                dst: phi_v,
                args: Operands::EMPTY,
            },
            CodeUnit(2),
        );
        let sum = b.new_value(TypeHint::Int32);
        b.push_inst(
            header,
            Op::Binary {
                dst: sum,
                op: BinOp::Add,
                kind: NumKind::Int,
                lhs: phi_v,
                rhs: phi_v,
            },
            CodeUnit(2),
        );
        b.set_term(
            header,
            Terminator::If {
                cond: Cond::Lt,
                lhs: sum,
                rhs: Some(phi_v),
                then_: header,
                else_: exit,
            },
            Some(CodeUnit(4)),
        );
        b.set_phi_args(phi, &[p, phi_v]);
        assert_eq!(b.preds(header).len(), 2);
        b.replace_phi(phi, p);
        assert!(b.is_removed(phi));
        assert_eq!(b.resolve(phi_v), p);
        b.set_term(exit, Terminator::Return(Some(sum)), Some(CodeUnit(6)));
        let (ir, remap) = b.finish_with_remap().unwrap();
        assert_eq!(remap.value(phi_v), Some(ValueId(0)));
        assert_eq!(remap.value(sum), Some(ValueId(1)));
        assert_eq!(remap.inst(phi), None);
        assert_eq!(remap.inst(InstId(1)), Some(InstId(0)));
        assert_eq!(ir.values.len(), 2);
        assert_eq!(ir.insts.len(), 1);
        assert_eq!(
            ir.insts[0].op.fixed_uses(),
            [Some(ValueId(0)), Some(ValueId(0)), None]
        );
        assert_eq!(ir.blocks[1].insts, [InstId(0)]);
        assert_eq!(
            ir.blocks[1].term,
            Terminator::If {
                cond: Cond::Lt,
                lhs: ValueId(1),
                rhs: Some(ValueId(0)),
                then_: header,
                else_: exit
            }
        );
        assert!(
            ir.operands.is_empty(),
            "the removed phi's arguments are dropped from the pool"
        );
    }

    #[test]
    fn misuse_is_reported_by_finish() {
        let mut b = IrBuilder::new(MethodId(0), meta());
        assert_eq!(b.clone().finish(), Err(Error::NoBlocks));
        let blk = b.new_block(CodeUnit(0));
        let v = b.new_value(TypeHint::Int32);
        b.push_inst(
            blk,
            Op::Const {
                dst: v,
                value: ConstValue::I32(0),
            },
            CodeUnit(0),
        );
        let again = b.push_inst(
            blk,
            Op::Const {
                dst: v,
                value: ConstValue::I32(1),
            },
            CodeUnit(1),
        );
        b.set_term(BlockId(5), Terminator::Return(None), Some(CodeUnit(2)));
        assert_eq!(
            b.error(),
            Some(Error::ValueDefinedTwice {
                value: v,
                first: Def::Inst(InstId(0)),
                inst: again
            })
        );
        assert!(b.finish().is_err());

        let mut b = IrBuilder::new(MethodId(0), meta());
        let blk = b.new_block(CodeUnit(0));
        let _undefined = b.new_value(TypeHint::Int32);
        b.set_term(blk, Terminator::Return(None), Some(CodeUnit(0)));
        assert_eq!(b.finish(), Err(Error::UndefinedValue { value: ValueId(0) }));

        let mut b = IrBuilder::new(MethodId(0), meta());
        let blk = b.new_block(CodeUnit(0));
        let v = b.new_value(TypeHint::Int32);
        let c = b.push_inst(
            blk,
            Op::Const {
                dst: v,
                value: ConstValue::I32(0),
            },
            CodeUnit(0),
        );
        b.remove_inst(c);
        b.set_term(blk, Terminator::Return(Some(v)), Some(CodeUnit(1)));
        assert_eq!(
            b.finish(),
            Err(Error::RemovedValueUsed {
                value: v,
                block: blk,
                inst: None
            })
        );

        let mut b = IrBuilder::new(MethodId(0), meta());
        let blk = b.new_block(CodeUnit(0));
        let v = b.new_value(TypeHint::Int32);
        let phi = b.push_inst(
            blk,
            Op::Phi {
                dst: v,
                args: Operands::EMPTY,
            },
            CodeUnit(0),
        );
        b.replace_phi(phi, v);
        assert_eq!(
            b.error(),
            Some(Error::PhiReplacedByItself {
                inst: phi,
                value: v
            })
        );
        let not_phi = b.new_value(TypeHint::Int32);
        let c = b.push_inst(
            blk,
            Op::Const {
                dst: not_phi,
                value: ConstValue::I32(0),
            },
            CodeUnit(0),
        );
        let mut b2 = b.clone();
        b2.error = None;
        b2.set_phi_args(c, &[]);
        assert_eq!(
            b2.error(),
            Some(Error::NotAPhi {
                call: "set_phi_args",
                inst: c
            })
        );
    }

    #[test]
    fn catches_keep_priority_order_with_the_catch_all_last() {
        let mut b = IrBuilder::new(MethodId(0), meta());
        let blk = b.new_block(CodeUnit(0));
        let h1 = b.new_block(CodeUnit(4));
        let h2 = b.new_block(CodeUnit(8));
        b.set_term(blk, Terminator::Return(None), Some(CodeUnit(0)));
        assert!(b.add_catch(blk, None, h2));
        assert!(b.add_catch(blk, Some(TypeId(3)), h1));
        assert!(b.add_catch(blk, Some(TypeId(1)), h1));
        assert!(
            !b.add_catch(blk, Some(TypeId(3)), h2),
            "a type already caught adds nothing"
        );
        assert!(
            !b.add_catch(blk, None, h1),
            "a second catch-all adds nothing"
        );
        let h1_preds: Vec<_> = b.preds(h1).iter().map(|p| p.edge).collect();
        assert_eq!(
            h1_preds,
            [
                EdgeKind::Catch(Some(TypeId(3))),
                EdgeKind::Catch(Some(TypeId(1)))
            ]
        );
        for h in [h1, h2] {
            b.set_term(h, Terminator::Return(None), Some(CodeUnit(h.0 * 4)));
        }
        let ir = b.finish().unwrap();
        let tys: Vec<_> = ir.blocks[0].catches.iter().map(|c| c.ty).collect();
        assert_eq!(tys, [Some(TypeId(3)), Some(TypeId(1)), None]);
        let succs: Vec<_> = ir.blocks[0].succs.iter().map(|s| s.block).collect();
        assert_eq!(succs, [h1, h1, h2]);
    }

    #[test]
    fn a_slice_outside_the_pool_names_its_instruction() {
        let mut b = IrBuilder::new(MethodId(0), meta());
        let blk = b.new_block(CodeUnit(0));
        let ty = TypeId(2);
        let elems = Operands { start: 5, len: 2 };
        let inst = b.push_inst(
            blk,
            Op::FilledNewArray {
                dst: None,
                ty,
                elems,
            },
            CodeUnit(0),
        );
        let e = Error::OperandsOutOfPool {
            call: "push_inst",
            inst,
            operands: elems,
            pool: 0,
        };
        assert_eq!(b.error(), Some(e));
        assert_eq!(
            e.to_string(),
            "push_inst: the operands 5..+2 of i0 lie outside the pool of 0"
        );
    }

    #[test]
    fn edges_added_in_any_order_take_constant_time_each() {
        // A switch whose 65,535 cases each go to their own block, and every case block
        // jumping to one end block, the case terminators set in decreasing order as a
        // lifter that lowers in reverse postorder sets them.
        let n = 65_535u32;
        let units = MethodMeta {
            units: n + 2,
            ..meta()
        };
        let mut b = IrBuilder::new(MethodId(0), units);
        let entry = b.new_block(CodeUnit(0));
        let cases: Vec<BlockId> = (0..n).map(|i| b.new_block(CodeUnit(i + 1))).collect();
        let end = b.new_block(CodeUnit(n + 1));
        let key = b.new_param(TypeHint::Int32);
        let table = b.add_switch_table(SwitchTable {
            cases: cases
                .iter()
                .enumerate()
                .map(|(k, &target)| SwitchCase {
                    key: k as i32,
                    target,
                })
                .collect(),
        });
        let switch = Terminator::Switch {
            key,
            table,
            default: end,
        };
        b.set_term(entry, switch, Some(CodeUnit(0)));
        for &c in cases.iter().rev() {
            b.set_term(c, Terminator::Goto(end), Some(CodeUnit(c.0)));
        }
        b.set_term(end, Terminator::Return(None), Some(CodeUnit(n + 1)));
        assert!(
            !b.blocks[end.index()].preds_sorted,
            "edges came out of order"
        );
        let preds: Vec<BlockId> = b.preds(end).iter().map(|p| p.block).collect();
        assert_eq!(preds.len(), n as usize + 1);
        assert_eq!(preds[0], entry, "the default edge of B0 comes first");
        assert!(preds.windows(2).all(|w| w[0] < w[1]));
        let ir = b.finish().unwrap();
        crate::verify(&ir).unwrap();
    }

    #[test]
    fn catches_take_constant_time_each() {
        let k = 65_536u32;
        let mut b = IrBuilder::new(MethodId(0), meta());
        let blk = b.new_block(CodeUnit(0));
        let h = b.new_block(CodeUnit(4));
        b.set_term(blk, Terminator::Return(None), Some(CodeUnit(0)));
        crate::work::take();
        assert!(b.add_catch(blk, None, h));
        for t in 0..k {
            assert!(b.add_catch(blk, Some(TypeId(t)), h));
        }
        for t in [0, SCAN_LIMIT - 1, SCAN_LIMIT, k - 1] {
            assert!(!b.add_catch(blk, Some(TypeId(t)), h), "type {t} again");
        }
        assert!(!b.add_catch(blk, None, h), "a second catch-all");
        let steps = crate::work::take();
        assert!(steps <= 2 * u64::from(k), "{steps} steps for {k} catches");
        let catches = b.catches(blk);
        assert_eq!(catches.len(), k as usize + 1);
        assert_eq!(
            catches.last().map(|c| c.ty),
            Some(None),
            "the catch-all last"
        );
        assert_eq!(catches[7].ty, Some(TypeId(7)));
        let edges: Vec<EdgeKind> = b.preds(h).iter().map(|p| p.edge).collect();
        assert_eq!(edges.first(), Some(&EdgeKind::Catch(Some(TypeId(0)))));
        assert_eq!(edges.last(), Some(&EdgeKind::Catch(None)));
    }

    #[test]
    fn a_verify_error_converts_to_the_crate_error() {
        fn check(ir: &MethodIr) -> Result<()> {
            crate::verify(ir)?;
            Ok(())
        }
        let mut b = IrBuilder::new(MethodId(0), meta());
        b.new_block(CodeUnit(0));
        let ir = b.finish().unwrap();
        let e = check(&ir).unwrap_err();
        assert_eq!(
            e,
            Error::Verify(crate::VerifyError::PlaceholderTerminator { block: BlockId(0) })
        );
        assert_eq!(
            e.to_string(),
            "invariant 4 (edges): B0 still ends in the Unreachable placeholder"
        );
    }

    #[test]
    fn replacing_a_terminator_replaces_its_edges() {
        let mut b = IrBuilder::new(MethodId(0), meta());
        let blk = b.new_block(CodeUnit(0));
        let t1 = b.new_block(CodeUnit(2));
        let t2 = b.new_block(CodeUnit(4));
        let key = b.new_param(TypeHint::Int32);
        let table = b.add_switch_table(SwitchTable {
            cases: vec![
                SwitchCase { key: 0, target: t1 },
                SwitchCase { key: 1, target: t1 },
            ],
        });
        b.set_term(
            blk,
            Terminator::Switch {
                key,
                table,
                default: t2,
            },
            Some(CodeUnit(0)),
        );
        assert_eq!(b.preds(t1).len(), 2);
        b.set_term(blk, Terminator::Goto(t2), Some(CodeUnit(0)));
        assert!(b.preds(t1).is_empty());
        assert_eq!(
            b.preds(t2),
            [Pred {
                block: blk,
                edge: EdgeKind::Jump
            }]
        );
        b.set_term(
            blk,
            Terminator::Switch {
                key,
                table: SwitchId(4),
                default: t2,
            },
            None,
        );
        assert_eq!(
            b.error(),
            Some(Error::UnknownSwitch {
                block: blk,
                table: SwitchId(4)
            })
        );
    }
}
