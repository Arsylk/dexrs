//! Independent Braun et al. on-the-fly SSA construction for re-lowering ASTs to [`MethodIr`]
//! (`docs/VERIFY.md` §2).
//!
//! Variables are keyed by [`VarKey`] (AST locals plus lowering temporaries). Reading a variable
//! across a catch edge reads the predecessor block's *entry* state (its phis and `Exception`),
//! never instructions inside the predecessor, matching `docs/IR.md` §2.
//!
//! Inside active try regions, [`SsaBuilder`] splits blocks before every instruction that can
//! throw (and before `Throw` terminators) so catch edges always carry the exact state before the
//! throwing operation. At [`SsaBuilder::finish`], unreachable blocks and dead phis are pruned and
//! the result is compacted into a [`MethodIr`] obeying IR invariants 1 to 6 and 9.

use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};

use dexrs_ast::Provenance;
use dexrs_ir::{
    ArrayData, BlockId, Cond, ConstValue, ExternField, ExternFieldId, ExternId, ExternMethod, Fuel,
    InstId, IrBuilder, MethodIr, MethodMeta, NumKind, Op, SwitchCase, SwitchId, SwitchTable,
    Terminator, TextId, TypeHint, ValueId,
};
use dexrs_model::{CodeUnit, MethodId, TypeId};

use crate::canon::FxBuildHasher;

/// A variable slot tracked by [`SsaBuilder`]: either an AST local (`LocalId`) or a fresh
/// temporary allocated by lowering.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) struct VarKey(pub(crate) u32);

/// Draft block id inside [`SsaBuilder`], before final compaction into [`BlockId`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) struct DraftBlock(pub(crate) u32);

impl DraftBlock {
    #[inline]
    pub(crate) const fn index(self) -> usize {
        self.0 as usize
    }
}

/// Draft value id inside [`SsaBuilder`], before final compaction into [`ValueId`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) struct DraftVal(pub(crate) u32);

impl DraftVal {
    #[inline]
    pub(crate) const fn index(self) -> usize {
        self.0 as usize
    }
}

/// Draft instruction id inside [`SsaBuilder`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
struct DraftInst(u32);

impl DraftInst {
    #[inline]
    const fn index(self) -> usize {
        self.0 as usize
    }
}

/// One catch handler active on the try stack.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ActiveCatch {
    /// Caught exception type, `None` for catch-all.
    pub(crate) ty: Option<TypeId>,
    /// Handler entry block.
    pub(crate) handler: DraftBlock,
}

/// Draft terminator using [`DraftBlock`] and [`DraftVal`].
#[derive(Clone, Debug)]
enum DraftTerm {
    Unset,
    Goto(DraftBlock),
    If {
        cond: Cond,
        lhs: DraftVal,
        rhs: Option<DraftVal>,
        then_: DraftBlock,
        else_: DraftBlock,
    },
    Switch {
        key: DraftVal,
        cases: Vec<(i32, DraftBlock)>,
        default: DraftBlock,
    },
    Return(Option<DraftVal>),
    Throw(DraftVal),
}

/// Draft instruction operation mirroring [`Op`] over [`DraftVal`].
#[derive(Clone, Debug)]
pub(crate) enum DraftOp {
    Const {
        dst: DraftVal,
        value: ConstValue,
    },
    Phi {
        dst: DraftVal,
        args: Vec<DraftVal>,
    },
    Exception {
        dst: DraftVal,
    },
    Unary {
        dst: DraftVal,
        op: dexrs_ir::UnOp,
        src: DraftVal,
    },
    Binary {
        dst: DraftVal,
        op: dexrs_ir::BinOp,
        kind: NumKind,
        lhs: DraftVal,
        rhs: DraftVal,
    },
    Compare {
        dst: DraftVal,
        op: dexrs_ir::CmpOp,
        lhs: DraftVal,
        rhs: DraftVal,
    },
    InstanceOf {
        dst: DraftVal,
        obj: DraftVal,
        ty: TypeId,
    },
    CheckCast {
        dst: DraftVal,
        obj: DraftVal,
        ty: TypeId,
    },
    ArrayLength {
        dst: DraftVal,
        array: DraftVal,
    },
    NewInstance {
        dst: DraftVal,
        ty: TypeId,
    },
    NewArray {
        dst: DraftVal,
        ty: TypeId,
        len: DraftVal,
    },
    ArrayGet {
        dst: DraftVal,
        kind: dexrs_ir::ElemKind,
        array: DraftVal,
        index: DraftVal,
    },
    ArrayPut {
        kind: dexrs_ir::ElemKind,
        array: DraftVal,
        index: DraftVal,
        value: DraftVal,
    },
    InstanceGet {
        dst: DraftVal,
        kind: dexrs_ir::ElemKind,
        obj: DraftVal,
        field: dexrs_model::FieldId,
    },
    InstancePut {
        kind: dexrs_ir::ElemKind,
        obj: DraftVal,
        field: dexrs_model::FieldId,
        value: DraftVal,
    },
    StaticGet {
        dst: DraftVal,
        kind: dexrs_ir::ElemKind,
        field: dexrs_ir::FieldTarget,
    },
    StaticPut {
        kind: dexrs_ir::ElemKind,
        field: dexrs_model::FieldId,
        value: DraftVal,
    },
    Invoke {
        dst: Option<DraftVal>,
        kind: dexrs_ir::InvokeKind,
        target: dexrs_ir::InvokeTarget,
        args: Vec<DraftVal>,
    },
    MonitorEnter {
        obj: DraftVal,
    },
    MonitorExit {
        obj: DraftVal,
    },
}

impl DraftOp {
    /// Whether this operation can throw a Dalvik exception (matching `dexrs-insn` `CAN_THROW`,
    /// excluding `Const` which canonicalisation inlines).
    pub(crate) fn can_throw(&self) -> bool {
        match self {
            Self::Const { .. }
            | Self::Phi { .. }
            | Self::Exception { .. }
            | Self::Unary { .. }
            | Self::Compare { .. } => false,
            Self::Binary { op, kind, .. } => {
                matches!(op, dexrs_ir::BinOp::Div | dexrs_ir::BinOp::Rem)
                    && matches!(kind, NumKind::Int | NumKind::Long)
            }
            Self::InstanceOf { .. }
            | Self::CheckCast { .. }
            | Self::ArrayLength { .. }
            | Self::NewInstance { .. }
            | Self::NewArray { .. }
            | Self::ArrayGet { .. }
            | Self::ArrayPut { .. }
            | Self::InstanceGet { .. }
            | Self::InstancePut { .. }
            | Self::StaticGet { .. }
            | Self::StaticPut { .. }
            | Self::Invoke { .. }
            | Self::MonitorEnter { .. }
            | Self::MonitorExit { .. } => true,
        }
    }

    fn dst(&self) -> Option<DraftVal> {
        match *self {
            Self::Const { dst, .. }
            | Self::Phi { dst, .. }
            | Self::Exception { dst }
            | Self::Unary { dst, .. }
            | Self::Binary { dst, .. }
            | Self::Compare { dst, .. }
            | Self::InstanceOf { dst, .. }
            | Self::CheckCast { dst, .. }
            | Self::ArrayLength { dst, .. }
            | Self::NewInstance { dst, .. }
            | Self::NewArray { dst, .. }
            | Self::ArrayGet { dst, .. }
            | Self::InstanceGet { dst, .. }
            | Self::StaticGet { dst, .. } => Some(dst),
            Self::Invoke { dst, .. } => dst,
            Self::ArrayPut { .. }
            | Self::InstancePut { .. }
            | Self::StaticPut { .. }
            | Self::MonitorEnter { .. }
            | Self::MonitorExit { .. } => None,
        }
    }

    fn for_each_use(&self, mut f: impl FnMut(DraftVal)) {
        match self {
            Self::Const { .. }
            | Self::Exception { .. }
            | Self::NewInstance { .. }
            | Self::StaticGet { .. } => {}
            Self::Phi { args, .. } | Self::Invoke { args, .. } => {
                for &v in args {
                    f(v);
                }
            }
            Self::Unary { src: v, .. }
            | Self::InstanceOf { obj: v, .. }
            | Self::CheckCast { obj: v, .. }
            | Self::ArrayLength { array: v, .. }
            | Self::NewArray { len: v, .. }
            | Self::InstanceGet { obj: v, .. }
            | Self::StaticPut { value: v, .. }
            | Self::MonitorEnter { obj: v }
            | Self::MonitorExit { obj: v } => f(*v),
            Self::Binary { lhs, rhs, .. } | Self::Compare { lhs, rhs, .. } => {
                f(*lhs);
                f(*rhs);
            }
            Self::ArrayGet { array, index, .. } => {
                f(*array);
                f(*index);
            }
            Self::InstancePut { obj, value, .. } => {
                f(*obj);
                f(*value);
            }
            Self::ArrayPut {
                array,
                index,
                value,
                ..
            } => {
                f(*array);
                f(*index);
                f(*value);
            }
        }
    }
}

struct DraftInstEntry {
    op: DraftOp,
    prov: Option<Provenance>,
    removed: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct DraftPred {
    block: DraftBlock,
    is_catch: bool,
}

struct DraftBlockData {
    phis: Vec<DraftInst>,
    exception: Option<DraftInst>,
    insts: Vec<DraftInst>,
    term: DraftTerm,
    term_prov: Option<Provenance>,
    catches: Vec<ActiveCatch>,
    preds: Vec<DraftPred>,
    sealed: bool,
    current_def: HashMap<VarKey, DraftVal, FxBuildHasher>,
    entry_def: HashMap<VarKey, DraftVal, FxBuildHasher>,
    incomplete_phis: Vec<(VarKey, DraftInst, DraftVal)>,
    has_throwing: bool,
}

impl DraftBlockData {
    fn new() -> Self {
        Self {
            phis: Vec::new(),
            exception: None,
            insts: Vec::new(),
            term: DraftTerm::Unset,
            term_prov: None,
            catches: Vec::new(),
            preds: Vec::new(),
            sealed: false,
            current_def: HashMap::with_hasher(FxBuildHasher),
            entry_def: HashMap::with_hasher(FxBuildHasher),
            incomplete_phis: Vec::new(),
            has_throwing: false,
        }
    }

    fn is_terminated(&self) -> bool {
        !matches!(self.term, DraftTerm::Unset)
    }
}

/// Output of [`SsaBuilder::finish`]: the compacted [`MethodIr`] together with per-value static
/// types (erased [`TypeId`], for §3.7 cast elimination) and per-instruction provenance.
#[derive(Clone, Debug)]
pub(crate) struct LoweredMethod {
    pub(crate) ir: MethodIr,
    /// Erased JVM type per `ValueId` in `ir`, when known from the AST.
    pub(crate) value_types: Vec<Option<TypeId>>,
    /// Provenance per `InstId` in `ir`.
    pub(crate) inst_provs: Vec<Option<Provenance>>,
    /// Provenance per `BlockId` terminator in `ir`.
    pub(crate) term_provs: Vec<Option<Provenance>>,
}

/// Errors that can occur while building SSA IR from an AST.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum SsaError {
    Budget,
    Build(String),
}

/// On-the-fly SSA builder implementing Braun et al. (2013) over AST variables, with half-block
/// exception semantics and automatic block splitting inside try regions.
pub(crate) struct SsaBuilder {
    method: MethodId,
    entry: DraftBlock,
    current: Option<DraftBlock>,
    blocks: Vec<DraftBlockData>,
    insts: Vec<DraftInstEntry>,
    /// Union-find / forwarding table for trivial phis.
    forward: Vec<DraftVal>,
    hints: Vec<TypeHint>,
    value_types: Vec<Option<TypeId>>,
    params: Vec<DraftVal>,
    texts: Vec<Box<[u16]>>,
    externs: Vec<ExternMethod>,
    extern_fields: Vec<ExternField>,
    array_data: Vec<ArrayData>,
    /// Stack of active try-catch scopes (innermost last).
    try_stack: Vec<Vec<ActiveCatch>>,
    /// Next fresh temporary variable key.
    next_temp: u32,
    /// Type hints remembered per variable key for phis / fallback defaults.
    var_hints: HashMap<VarKey, (TypeHint, Option<TypeId>), FxBuildHasher>,
    /// Users of each value (only tracked for phis to cascade trivial-phi removal).
    phi_users: HashMap<DraftVal, Vec<DraftInst>, FxBuildHasher>,
}

enum ReadFrame {
    /// Need to read `var` at `block` (`at_entry`) and return value to parent frame.
    Read { block: DraftBlock, at_entry: bool },
    /// After a single-predecessor read completes, cache in `block` (`at_entry`) and pass up.
    FinishSinglePred { block: DraftBlock, at_entry: bool },
    /// Accumulating operands for a phi in `block`.
    FillPhi {
        block: DraftBlock,
        at_entry: Option<bool>,
        phi: DraftInst,
        dst: DraftVal,
        preds: Vec<DraftPred>,
        next_idx: usize,
        args: Vec<DraftVal>,
    },
}

impl SsaBuilder {
    /// Creates a new SSA builder for `method`, with entry block sealed and selected.
    pub(crate) fn new(method: MethodId, first_temp: u32) -> Self {
        let mut entry_data = DraftBlockData::new();
        entry_data.sealed = true;
        let entry = DraftBlock(0);
        Self {
            method,
            entry,
            current: Some(entry),
            blocks: vec![entry_data],
            insts: Vec::new(),
            forward: Vec::new(),
            hints: Vec::new(),
            value_types: Vec::new(),
            params: Vec::new(),
            texts: Vec::new(),
            externs: Vec::new(),
            extern_fields: Vec::new(),
            array_data: Vec::new(),
            try_stack: Vec::new(),
            next_temp: first_temp,
            var_hints: HashMap::with_hasher(FxBuildHasher),
            phi_users: HashMap::with_hasher(FxBuildHasher),
        }
    }

    /// Allocates a fresh temporary [`VarKey`] that cannot collide with AST locals.
    pub(crate) fn fresh_temp(&mut self) -> VarKey {
        self.fresh_var(TypeHint::Unknown, None)
    }

    pub(crate) fn add_str(&mut self, s: &str) -> TextId {
        let units: Vec<u16> = s.encode_utf16().collect();
        self.add_text(&units)
    }

    pub(crate) fn fresh_var(&mut self, hint: TypeHint, ty: Option<TypeId>) -> VarKey {
        let k = VarKey(self.next_temp);
        self.next_temp = self.next_temp.saturating_add(1);
        self.var_hints.insert(k, (hint, ty));
        k
    }

    /// Registers a variable's type hint and optional erased `TypeId`.
    pub(crate) fn set_var_hint(&mut self, var: VarKey, hint: TypeHint, ty: Option<TypeId>) {
        self.var_hints.insert(var, (hint, ty));
    }

    /// Adds a parameter value in declaration order.
    pub(crate) fn add_param(&mut self, hint: TypeHint, ty: Option<TypeId>) -> DraftVal {
        let v = self.alloc_val(hint, ty);
        self.params.push(v);
        v
    }

    fn alloc_val(&mut self, hint: TypeHint, ty: Option<TypeId>) -> DraftVal {
        let v = DraftVal(self.forward.len() as u32);
        self.forward.push(v);
        self.hints.push(hint);
        self.value_types.push(ty);
        v
    }

    /// Creates a new unsealed block.
    pub(crate) fn new_block(&mut self, fuel: &mut Fuel) -> Result<DraftBlock, SsaError> {
        fuel.consume(1).map_err(|_| SsaError::Budget)?;
        let id = DraftBlock(self.blocks.len() as u32);
        self.blocks.push(DraftBlockData::new());
        Ok(id)
    }

    /// The currently active insertion block, `None` when control flow is unreachable.
    pub(crate) const fn current_block(&self) -> Option<DraftBlock> {
        self.current
    }

    /// Switches insertion to `block`.
    pub(crate) fn switch_to(&mut self, block: DraftBlock) {
        self.current = Some(block);
    }

    /// Marks the current insertion point unreachable (after `return`, `throw`, `break`, etc.).
    pub(crate) fn set_unreachable(&mut self) {
        self.current = None;
    }

    /// Returns the current try-stack depth.
    pub(crate) fn try_depth(&self) -> usize {
        self.try_stack.len()
    }

    /// Saves and truncates `try_stack` down to `depth` (splitting the current block if its
    /// attached catch list differs from the truncated scope).
    pub(crate) fn truncate_try_to(
        &mut self,
        depth: usize,
        fuel: &mut Fuel,
    ) -> Result<Vec<Vec<ActiveCatch>>, SsaError> {
        let saved = if depth < self.try_stack.len() {
            self.try_stack.split_off(depth)
        } else {
            Vec::new()
        };
        if let Some(cur) = self.current {
            let cur_catches = self
                .blocks
                .get(cur.index())
                .map_or(&[][..], |b| b.catches.as_slice());
            if !cur_catches.is_empty() && cur_catches != self.effective_catches().as_slice() {
                let next = self.new_block(fuel)?;
                self.terminate_goto(next, None)?;
                self.seal_block(next, fuel)?;
                self.switch_to(next);
            }
        }
        Ok(saved)
    }

    /// Restores previously saved try scopes onto `try_stack`.
    pub(crate) fn restore_try(&mut self, saved: Vec<Vec<ActiveCatch>>) {
        self.try_stack.extend(saved);
    }

    /// Pushes a try-catch scope onto the active stack.
    pub(crate) fn push_try(&mut self, catches: Vec<ActiveCatch>) {
        self.try_stack.push(catches);
    }

    /// Pops the innermost try-catch scope, splitting to a fresh block if the current block
    /// already carries catch edges from the popped scope.
    pub(crate) fn pop_try(&mut self, fuel: &mut Fuel) -> Result<(), SsaError> {
        self.try_stack.pop();
        if let Some(cur) = self.current {
            let cur_catches = self
                .blocks
                .get(cur.index())
                .map_or(&[][..], |b| b.catches.as_slice());
            if !cur_catches.is_empty() && cur_catches != self.effective_catches().as_slice() {
                let next = self.new_block(fuel)?;
                self.terminate_goto(next, None)?;
                self.seal_block(next, fuel)?;
                self.switch_to(next);
            }
        }
        Ok(())
    }

    /// Collects the active catch handlers in priority order (innermost try first), deduplicated
    /// by type and stopping at the first catch-all.
    fn effective_catches(&self) -> Vec<ActiveCatch> {
        let mut out = Vec::new();
        let mut seen: BTreeSet<TypeId> = BTreeSet::new();
        for scope in self.try_stack.iter().rev() {
            for &c in scope {
                if let Some(ty) = c.ty {
                    if seen.insert(ty) {
                        out.push(c);
                    }
                } else {
                    out.push(c);
                    return out;
                }
            }
        }
        out
    }

    /// Attaches `catches` to `block` (recording catch edges on handler blocks).
    fn attach_catches(&mut self, block: DraftBlock, catches: Vec<ActiveCatch>) {
        if catches.is_empty() {
            return;
        }
        for &c in &catches {
            if let Some(h) = self.blocks.get_mut(c.handler.index()) {
                h.preds.push(DraftPred {
                    block,
                    is_catch: true,
                });
            }
        }
        if let Some(b) = self.blocks.get_mut(block.index()) {
            b.catches = catches;
        }
    }

    /// Ensures the current block can accept a throwing instruction under `try_stack`, splitting
    /// into a fresh block before it when necessary (`docs/IR.md` §2).
    fn prepare_for_throwing(
        &mut self,
        prov: Option<Provenance>,
        fuel: &mut Fuel,
    ) -> Result<DraftBlock, SsaError> {
        let cur = self
            .current
            .ok_or_else(|| SsaError::Build("emitting into unreachable block".into()))?;
        let catches = self.effective_catches();
        let cur_catches = self
            .blocks
            .get(cur.index())
            .map_or(&[][..], |b| b.catches.as_slice());
        if catches.is_empty() {
            if !cur_catches.is_empty() {
                let next = self.new_block(fuel)?;
                self.terminate_goto(next, prov)?;
                self.seal_block(next, fuel)?;
                self.switch_to(next);
                return Ok(next);
            }
            return Ok(cur);
        }
        let need_split = self.blocks.get(cur.index()).is_some_and(|b| {
            !b.insts.is_empty()
                || b.exception.is_some()
                || b.has_throwing
                || b.current_def != b.entry_def
                || (!b.catches.is_empty() && b.catches != catches)
        });
        let target = if need_split {
            let next = self.new_block(fuel)?;
            self.terminate_goto(next, prov)?;
            self.seal_block(next, fuel)?;
            self.switch_to(next);
            next
        } else {
            cur
        };
        let has_catches = self
            .blocks
            .get(target.index())
            .is_some_and(|b| !b.catches.is_empty());
        if !has_catches {
            self.attach_catches(target, catches);
        }
        if let Some(b) = self.blocks.get_mut(target.index()) {
            b.has_throwing = true;
        }
        Ok(target)
    }

    /// Emits `Exception` as the handler entry instruction of `block` and returns its value.
    pub(crate) fn emit_exception(
        &mut self,
        block: DraftBlock,
        hint: TypeHint,
        ty: Option<TypeId>,
        prov: Option<Provenance>,
        fuel: &mut Fuel,
    ) -> Result<DraftVal, SsaError> {
        fuel.consume(1).map_err(|_| SsaError::Budget)?;
        let dst = self.alloc_val(hint, ty);
        let id = DraftInst(self.insts.len() as u32);
        self.insts.push(DraftInstEntry {
            op: DraftOp::Exception { dst },
            prov,
            removed: false,
        });
        if let Some(b) = self.blocks.get_mut(block.index()) {
            b.exception = Some(id);
        }
        Ok(dst)
    }

    /// Emits an instruction in the current block (splitting first if it can throw inside a try
    /// scope).
    pub(crate) fn emit(
        &mut self,
        op: DraftOp,
        prov: Option<Provenance>,
        fuel: &mut Fuel,
    ) -> Result<(), SsaError> {
        fuel.consume(1).map_err(|_| SsaError::Budget)?;
        let block = if op.can_throw() {
            self.prepare_for_throwing(prov, fuel)?
        } else {
            self.current
                .ok_or_else(|| SsaError::Build("emitting into unreachable block".into()))?
        };
        let id = DraftInst(self.insts.len() as u32);
        self.insts.push(DraftInstEntry {
            op,
            prov,
            removed: false,
        });
        if let Some(b) = self.blocks.get_mut(block.index()) {
            b.insts.push(id);
        }
        Ok(())
    }

    /// Allocates a value and emits an instruction defining it.
    pub(crate) fn emit_val(
        &mut self,
        hint: TypeHint,
        ty: Option<TypeId>,
        prov: Option<Provenance>,
        fuel: &mut Fuel,
        make: impl FnOnce(DraftVal) -> DraftOp,
    ) -> Result<DraftVal, SsaError> {
        let dst = self.alloc_val(hint, ty);
        let op = make(dst);
        self.emit(op, prov, fuel)?;
        Ok(dst)
    }

    /// Emits a constant instruction.
    pub(crate) fn emit_const(
        &mut self,
        value: ConstValue,
        hint: TypeHint,
        ty: Option<TypeId>,
        prov: Option<Provenance>,
        fuel: &mut Fuel,
    ) -> Result<DraftVal, SsaError> {
        self.emit_val(hint, ty, prov, fuel, |dst| DraftOp::Const { dst, value })
    }

    /// Adds a UTF-16 text constant to the IR's `texts` table.
    pub(crate) fn add_text(&mut self, units: &[u16]) -> TextId {
        let id = TextId(self.texts.len() as u32);
        self.texts.push(units.to_vec().into_boxed_slice());
        id
    }

    /// Adds an extern method entry to the IR's `externs` table.
    pub(crate) fn add_extern(&mut self, method: ExternMethod) -> ExternId {
        let id = ExternId(self.externs.len() as u32);
        self.externs.push(method);
        id
    }

    /// Adds an extern field entry to the IR's `extern_fields` table.
    pub(crate) fn add_extern_field(&mut self, field: ExternField) -> ExternFieldId {
        let id = ExternFieldId(self.extern_fields.len() as u32);
        self.extern_fields.push(field);
        id
    }

    /// Records the definition `val` for variable `var` in the current block.
    pub(crate) fn write_var(&mut self, var: VarKey, val: DraftVal) {
        let Some(block) = self.current else {
            return;
        };
        let resolved = self.resolve(val);
        if let Some(b) = self.blocks.get_mut(block.index()) {
            b.current_def.insert(var, resolved);
        }
    }

    /// Records `val` for `var` at the entry of `block` (used for parameters in entry block and
    /// caught exceptions in handler blocks).
    pub(crate) fn write_var_in(&mut self, block: DraftBlock, var: VarKey, val: DraftVal) {
        let resolved = self.resolve(val);
        if let Some(b) = self.blocks.get_mut(block.index()) {
            b.entry_def.insert(var, resolved);
            b.current_def.insert(var, resolved);
        }
    }

    /// Method id being lowered by this builder.
    pub(crate) fn method_id(&self) -> MethodId {
        self.method
    }

    /// Whether the builder is currently inside a `try` catch region.
    pub(crate) fn in_catch_region(&self) -> bool {
        !self.try_stack.is_empty()
    }

    /// Whether `v` is defined by a zero constant (`0` / `0L` / `false` / `null`).
    pub(crate) fn is_zero_const(&mut self, val: DraftVal) -> bool {
        let rv = self.resolve(val);
        self.insts.iter().any(|e| {
            matches!(
                e.op,
                DraftOp::Const {
                    dst,
                    value: ConstValue::I32(0) | ConstValue::I64(0),
                } if dst == rv
            )
        })
    }

    /// Whether `var` has been written in any block of this method.
    pub(crate) fn has_any_def(&self, var: VarKey) -> bool {
        self.blocks
            .iter()
            .any(|b| b.current_def.contains_key(&var) || b.entry_def.contains_key(&var))
    }

    /// Reads the current SSA value of `var` in the active block.
    pub(crate) fn read_var(&mut self, var: VarKey, fuel: &mut Fuel) -> Result<DraftVal, SsaError> {
        let block = self
            .current
            .ok_or_else(|| SsaError::Build("reading var in unreachable block".into()))?;
        self.read_var_in(var, block, false, fuel)
    }

    /// Reads the SSA value of `var` in `block` (at entry when `at_entry` is true, else at end).
    fn read_var_in(
        &mut self,
        var: VarKey,
        block: DraftBlock,
        at_entry: bool,
        fuel: &mut Fuel,
    ) -> Result<DraftVal, SsaError> {
        fuel.consume(1).map_err(|_| SsaError::Budget)?;
        if let Some(b) = self.blocks.get(block.index()) {
            let found = if at_entry {
                b.entry_def.get(&var).copied()
            } else {
                b.current_def.get(&var).copied()
            };
            if let Some(v) = found {
                return Ok(self.resolve(v));
            }
        }
        self.drive_read_frames(var, vec![ReadFrame::Read { block, at_entry }], fuel)
    }

    fn drive_read_frames(
        &mut self,
        var: VarKey,
        mut stack: Vec<ReadFrame>,
        fuel: &mut Fuel,
    ) -> Result<DraftVal, SsaError> {
        let mut last_val: Option<DraftVal> = None;
        while let Some(frame) = stack.pop() {
            fuel.consume(1).map_err(|_| SsaError::Budget)?;
            match frame {
                ReadFrame::Read { block, at_entry } => {
                    if let Some(b) = self.blocks.get(block.index()) {
                        let found = if at_entry {
                            b.entry_def.get(&var).copied()
                        } else {
                            b.current_def.get(&var).copied()
                        };
                        if let Some(v) = found {
                            last_val = Some(self.resolve(v));
                            continue;
                        }
                    }
                    let (sealed, preds) = match self.blocks.get(block.index()) {
                        Some(b) => (b.sealed, b.preds.clone()),
                        None => return Err(SsaError::Build("invalid block in read_var".into())),
                    };
                    let (hint, ty) = self
                        .var_hints
                        .get(&var)
                        .copied()
                        .unwrap_or((TypeHint::Unknown, None));
                    if !sealed {
                        let (phi, dst) = self.new_phi(block, hint, ty);
                        if let Some(b) = self.blocks.get_mut(block.index()) {
                            b.incomplete_phis.push((var, phi, dst));
                            b.entry_def.insert(var, dst);
                            if at_entry {
                                b.current_def.entry(var).or_insert(dst);
                            } else {
                                b.current_def.insert(var, dst);
                            }
                        }
                        last_val = Some(self.resolve(dst));
                    } else if preds.is_empty() {
                        // Uninitialized read (e.g., unreachable block or variable before assignment).
                        let zero = match hint {
                            TypeHint::Wide => ConstValue::I64(0),
                            _ => ConstValue::I32(0),
                        };
                        let dst = self.alloc_val(hint, ty);
                        let id = DraftInst(self.insts.len() as u32);
                        self.insts.push(DraftInstEntry {
                            op: DraftOp::Const { dst, value: zero },
                            prov: None,
                            removed: false,
                        });
                        if let Some(eb) = self.blocks.get_mut(self.entry.index()) {
                            eb.insts.insert(0, id);
                        }
                        if let Some(b) = self.blocks.get_mut(block.index()) {
                            b.entry_def.insert(var, dst);
                            if at_entry {
                                b.current_def.entry(var).or_insert(dst);
                            } else {
                                b.current_def.insert(var, dst);
                            }
                        }
                        last_val = Some(dst);
                    } else if let [p] = preds.as_slice() {
                        let p = *p;
                        stack.push(ReadFrame::FinishSinglePred { block, at_entry });
                        stack.push(ReadFrame::Read {
                            block: p.block,
                            at_entry: p.is_catch,
                        });
                    } else {
                        let (phi, dst) = self.new_phi(block, hint, ty);
                        if let Some(b) = self.blocks.get_mut(block.index()) {
                            b.entry_def.insert(var, dst);
                            b.current_def.entry(var).or_insert(dst);
                        }
                        let cap = preds.len();
                        stack.push(ReadFrame::FillPhi {
                            block,
                            at_entry: Some(at_entry),
                            phi,
                            dst,
                            preds,
                            next_idx: 0,
                            args: Vec::with_capacity(cap),
                        });
                    }
                }
                ReadFrame::FinishSinglePred { block, at_entry } => {
                    let raw = last_val.ok_or_else(|| {
                        SsaError::Build("missing value in single-pred read".into())
                    })?;
                    let val = self.resolve(raw);
                    if let Some(b) = self.blocks.get_mut(block.index()) {
                        b.entry_def.insert(var, val);
                        if at_entry {
                            b.current_def.entry(var).or_insert(val);
                        } else {
                            b.current_def.insert(var, val);
                        }
                    }
                    last_val = Some(val);
                }
                ReadFrame::FillPhi {
                    block,
                    at_entry,
                    phi,
                    dst,
                    preds,
                    mut next_idx,
                    mut args,
                } => {
                    if next_idx > 0 {
                        let raw = last_val
                            .ok_or_else(|| SsaError::Build("missing phi operand value".into()))?;
                        let v = self.resolve(raw);
                        args.push(v);
                        if v != dst {
                            self.phi_users.entry(v).or_default().push(phi);
                        }
                    }
                    if let Some(&p) = preds.get(next_idx) {
                        next_idx += 1;
                        stack.push(ReadFrame::FillPhi {
                            block,
                            at_entry,
                            phi,
                            dst,
                            preds,
                            next_idx,
                            args,
                        });
                        stack.push(ReadFrame::Read {
                            block: p.block,
                            at_entry: p.is_catch,
                        });
                    } else {
                        if let Some(entry) = self.insts.get_mut(phi.index()) {
                            entry.op = DraftOp::Phi { dst, args };
                        }
                        let val = self.try_remove_trivial_phi(phi, dst, fuel)?;
                        let val = self.resolve(val);
                        if let Some(ae) = at_entry {
                            if let Some(b) = self.blocks.get_mut(block.index()) {
                                b.entry_def.insert(var, val);
                                if ae {
                                    b.current_def.entry(var).or_insert(val);
                                } else {
                                    b.current_def.insert(var, val);
                                }
                            }
                        }
                        last_val = Some(val);
                    }
                }
            }
        }
        last_val.ok_or_else(|| SsaError::Build("empty read_var result".into()))
    }

    fn new_phi(
        &mut self,
        block: DraftBlock,
        hint: TypeHint,
        ty: Option<TypeId>,
    ) -> (DraftInst, DraftVal) {
        let dst = self.alloc_val(hint, ty);
        let id = DraftInst(self.insts.len() as u32);
        self.insts.push(DraftInstEntry {
            op: DraftOp::Phi {
                dst,
                args: Vec::new(),
            },
            prov: None,
            removed: false,
        });
        if let Some(b) = self.blocks.get_mut(block.index()) {
            b.phis.push(id);
        }
        (id, dst)
    }

    fn add_phi_operands(
        &mut self,
        var: VarKey,
        block: DraftBlock,
        phi: DraftInst,
        dst: DraftVal,
        fuel: &mut Fuel,
    ) -> Result<DraftVal, SsaError> {
        let preds = match self.blocks.get(block.index()) {
            Some(b) => b.preds.clone(),
            None => return Err(SsaError::Build("invalid block in add_phi_operands".into())),
        };
        let cap = preds.len();
        self.drive_read_frames(
            var,
            vec![ReadFrame::FillPhi {
                block,
                at_entry: None,
                phi,
                dst,
                preds,
                next_idx: 0,
                args: Vec::with_capacity(cap),
            }],
            fuel,
        )
    }

    fn try_remove_trivial_phi(
        &mut self,
        initial_phi: DraftInst,
        initial_dst: DraftVal,
        fuel: &mut Fuel,
    ) -> Result<DraftVal, SsaError> {
        let mut work = vec![(initial_phi, initial_dst)];
        while let Some((phi, dst)) = work.pop() {
            fuel.consume(1).map_err(|_| SsaError::Budget)?;
            let args = match self.insts.get(phi.index()) {
                Some(DraftInstEntry {
                    op: DraftOp::Phi { args, .. },
                    removed: false,
                    ..
                }) => args.clone(),
                _ => continue,
            };
            let mut same: Option<DraftVal> = None;
            let mut non_trivial = false;
            for raw in args {
                let op = self.resolve(raw);
                if op == dst || same == Some(op) {
                    continue;
                }
                if same.is_some() {
                    non_trivial = true;
                    break;
                }
                same = Some(op);
            }
            if non_trivial {
                continue;
            }
            let Some(replacement) = same else {
                continue;
            };
            // Trivial phi: forward `dst` to `replacement` and mark removed.
            if let Some(slot) = self.forward.get_mut(dst.index()) {
                *slot = replacement;
            }
            if let Some(entry) = self.insts.get_mut(phi.index()) {
                entry.removed = true;
            }
            let users = self.phi_users.remove(&dst).unwrap_or_default();
            for u in users {
                if u == phi {
                    continue;
                }
                let u_dst = match self.insts.get(u.index()) {
                    Some(DraftInstEntry {
                        op: DraftOp::Phi { dst: d, .. },
                        removed: false,
                        ..
                    }) => *d,
                    _ => continue,
                };
                self.phi_users.entry(replacement).or_default().push(u);
                work.push((u, u_dst));
            }
        }
        Ok(self.resolve(initial_dst))
    }

    /// Resolves forwarding pointers for a [`DraftVal`].
    pub(crate) fn resolve(&mut self, mut v: DraftVal) -> DraftVal {
        let mut root = v;
        while let Some(&next) = self.forward.get(root.index()) {
            if next == root {
                break;
            }
            root = next;
        }
        while v != root {
            if let Some(slot) = self.forward.get_mut(v.index()) {
                let next = *slot;
                *slot = root;
                v = next;
            } else {
                break;
            }
        }
        root
    }

    /// Seals `block` once all its predecessors (normal and catch) have been added, filling in
    /// any incomplete phis.
    pub(crate) fn seal_block(
        &mut self,
        block: DraftBlock,
        fuel: &mut Fuel,
    ) -> Result<(), SsaError> {
        let incomplete = match self.blocks.get_mut(block.index()) {
            Some(b) => {
                if b.sealed {
                    return Ok(());
                }
                b.sealed = true;
                std::mem::take(&mut b.incomplete_phis)
            }
            None => return Ok(()),
        };
        for (var, phi, dst) in incomplete {
            self.add_phi_operands(var, block, phi, dst, fuel)?;
        }
        Ok(())
    }

    /// Terminates the current block with `Goto(target)`.
    #[allow(
        clippy::unnecessary_wraps,
        reason = "uniform Result signature matching fallible terminate_throw"
    )]
    pub(crate) fn terminate_goto(
        &mut self,
        target: DraftBlock,
        prov: Option<Provenance>,
    ) -> Result<(), SsaError> {
        let Some(cur) = self.current.take() else {
            return Ok(());
        };
        if let Some(b) = self.blocks.get_mut(cur.index()) {
            if b.is_terminated() {
                return Ok(());
            }
            b.term = DraftTerm::Goto(target);
            b.term_prov = prov;
        }
        if let Some(t) = self.blocks.get_mut(target.index()) {
            t.preds.push(DraftPred {
                block: cur,
                is_catch: false,
            });
        }
        Ok(())
    }

    /// Terminates the current block with `If`.
    #[allow(
        clippy::unnecessary_wraps,
        reason = "uniform Result signature matching fallible terminate_throw"
    )]
    pub(crate) fn terminate_if(
        &mut self,
        cond: Cond,
        lhs: DraftVal,
        rhs: Option<DraftVal>,
        then_: DraftBlock,
        else_: DraftBlock,
        prov: Option<Provenance>,
    ) -> Result<(), SsaError> {
        let Some(cur) = self.current.take() else {
            return Ok(());
        };
        let lhs = self.resolve(lhs);
        let rhs = rhs.map(|r| self.resolve(r));
        if let Some(b) = self.blocks.get_mut(cur.index()) {
            if b.is_terminated() {
                return Ok(());
            }
            b.term = DraftTerm::If {
                cond,
                lhs,
                rhs,
                then_,
                else_,
            };
            b.term_prov = prov;
        }
        if let Some(t) = self.blocks.get_mut(then_.index()) {
            t.preds.push(DraftPred {
                block: cur,
                is_catch: false,
            });
        }
        if let Some(e) = self.blocks.get_mut(else_.index()) {
            e.preds.push(DraftPred {
                block: cur,
                is_catch: false,
            });
        }
        Ok(())
    }

    /// Terminates the current block with `Switch`.
    #[allow(
        clippy::unnecessary_wraps,
        reason = "uniform Result signature matching fallible terminate_throw"
    )]
    pub(crate) fn terminate_switch(
        &mut self,
        key: DraftVal,
        cases: Vec<(i32, DraftBlock)>,
        default: DraftBlock,
        prov: Option<Provenance>,
    ) -> Result<(), SsaError> {
        let Some(cur) = self.current.take() else {
            return Ok(());
        };
        if self
            .blocks
            .get(cur.index())
            .is_none_or(DraftBlockData::is_terminated)
        {
            return Ok(());
        }
        let key = self.resolve(key);
        for &(_, target) in &cases {
            if let Some(t) = self.blocks.get_mut(target.index()) {
                t.preds.push(DraftPred {
                    block: cur,
                    is_catch: false,
                });
            }
        }
        if let Some(d) = self.blocks.get_mut(default.index()) {
            d.preds.push(DraftPred {
                block: cur,
                is_catch: false,
            });
        }
        if let Some(b) = self.blocks.get_mut(cur.index()) {
            b.term = DraftTerm::Switch {
                key,
                cases,
                default,
            };
            b.term_prov = prov;
        }
        Ok(())
    }

    /// Terminates the current block with `Return`.
    #[allow(
        clippy::unnecessary_wraps,
        reason = "uniform Result signature matching fallible terminate_throw"
    )]
    pub(crate) fn terminate_return(
        &mut self,
        val: Option<DraftVal>,
        prov: Option<Provenance>,
    ) -> Result<(), SsaError> {
        let Some(cur) = self.current.take() else {
            return Ok(());
        };
        let val = val.map(|v| self.resolve(v));
        if let Some(b) = self.blocks.get_mut(cur.index()) {
            if b.is_terminated() {
                return Ok(());
            }
            b.term = DraftTerm::Return(val);
            b.term_prov = prov;
        }
        Ok(())
    }

    /// Terminates the current block with `Throw`, splitting before it if inside a try scope.
    pub(crate) fn terminate_throw(
        &mut self,
        val: DraftVal,
        prov: Option<Provenance>,
        fuel: &mut Fuel,
    ) -> Result<(), SsaError> {
        if self.current.is_none() {
            return Ok(());
        }
        let val = self.resolve(val);
        let cur = self.prepare_for_throwing(prov, fuel)?;
        self.current = None;
        if let Some(b) = self.blocks.get_mut(cur.index()) {
            if b.is_terminated() {
                return Ok(());
            }
            b.term = DraftTerm::Throw(val);
            b.term_prov = prov;
        }
        Ok(())
    }

    /// Returns the erased `TypeId` recorded for `val`, if any.
    pub(crate) fn val_type(&mut self, val: DraftVal) -> Option<TypeId> {
        let v = self.resolve(val);
        self.value_types.get(v.index()).copied().flatten()
    }

    /// Returns the `TypeHint` recorded for `val`.
    pub(crate) fn val_hint(&mut self, val: DraftVal) -> TypeHint {
        let v = self.resolve(val);
        self.hints
            .get(v.index())
            .copied()
            .unwrap_or(TypeHint::Unknown)
    }

    /// Compacts reachable blocks and live phis into a verified [`LoweredMethod`].
    pub(crate) fn finish(mut self, fuel: &mut Fuel) -> Result<LoweredMethod, SsaError> {
        // 1. Seal any remaining unsealed blocks.
        for i in 0..self.blocks.len() {
            self.seal_block(DraftBlock(i as u32), fuel)?;
        }

        // 2. Reachability from entry.
        let n_blocks = self.blocks.len();
        let mut reachable = vec![false; n_blocks];
        let mut queue = VecDeque::new();
        if let Some(slot) = reachable.get_mut(self.entry.index()) {
            *slot = true;
        }
        queue.push_back(self.entry);
        while let Some(b) = queue.pop_front() {
            fuel.consume(1).map_err(|_| SsaError::Budget)?;
            let Some(bd) = self.blocks.get(b.index()) else {
                continue;
            };
            let mut push = |t: DraftBlock| {
                if let Some(slot) = reachable.get_mut(t.index()) {
                    if !*slot {
                        *slot = true;
                        queue.push_back(t);
                    }
                }
            };
            match &bd.term {
                DraftTerm::Goto(t) => push(*t),
                DraftTerm::If { then_, else_, .. } => {
                    push(*then_);
                    push(*else_);
                }
                DraftTerm::Switch { cases, default, .. } => {
                    for &(_, t) in cases {
                        push(t);
                    }
                    push(*default);
                }
                DraftTerm::Return(_) | DraftTerm::Throw(_) | DraftTerm::Unset => {}
            }
            for &c in &bd.catches {
                push(c.handler);
            }
        }

        // 3. Remove unreachable predecessors from reachable blocks and trim phi args.
        for i in 0..n_blocks {
            fuel.consume(1).map_err(|_| SsaError::Budget)?;
            if !reachable.get(i).copied().unwrap_or(false) {
                continue;
            }
            let Some(blk_ref) = self.blocks.get(i) else {
                continue;
            };
            let keep: Vec<bool> = blk_ref
                .preds
                .iter()
                .map(|p| reachable.get(p.block.index()).copied().unwrap_or(false))
                .collect();
            if keep.iter().all(|&k| k) {
                continue;
            }
            let phis = if let Some(blk_mut) = self.blocks.get_mut(i) {
                let old_preds = std::mem::take(&mut blk_mut.preds);
                blk_mut.preds = old_preds
                    .into_iter()
                    .zip(keep.iter().copied())
                    .filter_map(|(p, k)| k.then_some(p))
                    .collect();
                blk_mut.phis.clone()
            } else {
                continue;
            };
            for phi in phis {
                fuel.consume(1).map_err(|_| SsaError::Budget)?;
                let mut dst_opt = None;
                if let Some(entry) = self.insts.get_mut(phi.index()) {
                    if !entry.removed {
                        if let DraftOp::Phi { dst, args } = &mut entry.op {
                            let old_args = std::mem::take(args);
                            *args = old_args
                                .into_iter()
                                .zip(keep.iter().copied())
                                .filter_map(|(a, k)| k.then_some(a))
                                .collect();
                            dst_opt = Some(*dst);
                        }
                    }
                }
                if let Some(d) = dst_opt {
                    self.try_remove_trivial_phi(phi, d, fuel)?;
                }
            }
        }

        // 4. Prune dead phis (liveness back-propagation from non-phi instructions & terminators).
        let n_vals = self.forward.len();
        let mut live_val = vec![false; n_vals];
        let mut work: Vec<DraftVal> = Vec::new();
        let mark = |v: DraftVal, live: &mut [bool], work: &mut Vec<DraftVal>| {
            if let Some(slot) = live.get_mut(v.index()) {
                if !*slot {
                    *slot = true;
                    work.push(v);
                }
            }
        };
        let mut phi_of_val: HashMap<DraftVal, DraftInst, FxBuildHasher> =
            HashMap::with_hasher(FxBuildHasher);
        for (i, bd) in self.blocks.iter().enumerate() {
            if !reachable.get(i).copied().unwrap_or(false) {
                continue;
            }
            for &phi in &bd.phis {
                if let Some(entry) = self.insts.get(phi.index()) {
                    if !entry.removed {
                        if let DraftOp::Phi { dst, .. } = entry.op {
                            phi_of_val.insert(dst, phi);
                        }
                    }
                }
            }
        }
        // Seed live values from all reachable non-phi instructions and terminators.
        let mut seeds = Vec::new();
        for (i, bd) in self.blocks.iter().enumerate() {
            if !reachable.get(i).copied().unwrap_or(false) {
                continue;
            }
            for &iid in &bd.insts {
                if let Some(entry) = self.insts.get(iid.index()) {
                    if !entry.removed {
                        entry.op.for_each_use(|v| seeds.push(v));
                    }
                }
            }
            match &bd.term {
                DraftTerm::If { lhs, rhs, .. } => {
                    seeds.push(*lhs);
                    if let Some(r) = rhs {
                        seeds.push(*r);
                    }
                }
                DraftTerm::Switch { key, .. } | DraftTerm::Throw(key) => seeds.push(*key),
                DraftTerm::Return(Some(v)) => seeds.push(*v),
                DraftTerm::Return(None) | DraftTerm::Goto(_) | DraftTerm::Unset => {}
            }
        }
        for s in seeds {
            let r = self.resolve(s);
            mark(r, &mut live_val, &mut work);
        }
        while let Some(v) = work.pop() {
            fuel.consume(1).map_err(|_| SsaError::Budget)?;
            if let Some(&phi) = phi_of_val.get(&v) {
                let args = match self.insts.get(phi.index()) {
                    Some(DraftInstEntry {
                        op: DraftOp::Phi { args, .. },
                        removed: false,
                        ..
                    }) => args.clone(),
                    _ => continue,
                };
                for a in args {
                    let r = self.resolve(a);
                    mark(r, &mut live_val, &mut work);
                }
            }
        }
        for (&dst, &phi) in &phi_of_val {
            if !live_val.get(dst.index()).copied().unwrap_or(false) {
                if let Some(entry) = self.insts.get_mut(phi.index()) {
                    entry.removed = true;
                }
            }
        }

        // 5. Build compacted `MethodIr` using `IrBuilder`.
        let mut max_unit = 0u32;
        for (idx, &r) in reachable.iter().enumerate() {
            if r {
                fuel.consume(1).map_err(|_| SsaError::Budget)?;
                if let Some(bd) = self.blocks.get(idx) {
                    if let Some(p) = bd.term_prov {
                        max_unit = max_unit.max(p.at.0);
                    }
                    for &iid in &bd.insts {
                        fuel.consume(1).map_err(|_| SsaError::Budget)?;
                        if let Some(e) = self.insts.get(iid.index()) {
                            if let Some(p) = e.prov {
                                max_unit = max_unit.max(p.at.0);
                            }
                        }
                    }
                }
            }
        }
        let meta = MethodMeta {
            units: max_unit
                .saturating_add(rev_blocks_bound(&reachable))
                .saturating_add(1),
            ..MethodMeta::default()
        };
        let mut irb = IrBuilder::new(self.method, meta);
        for t in &self.texts {
            irb.add_text(t.clone());
        }
        for e in &self.externs {
            irb.add_extern(e.clone());
        }
        for ef in &self.extern_fields {
            irb.add_extern_field(ef.clone());
        }
        for ad in &self.array_data {
            irb.add_array_data(ad.clone());
        }

        // Map reachable draft blocks -> IR BlockId (entry first, then ascending).
        let mut block_map: Vec<Option<BlockId>> = vec![None; n_blocks];
        let mut rev_blocks: Vec<DraftBlock> = Vec::new();
        let mut used_starts: BTreeSet<u32> = BTreeSet::new();
        let mut next_synth_unit = max_unit.wrapping_add(1);
        for i in 0..n_blocks {
            if !reachable.get(i).copied().unwrap_or(false) {
                continue;
            }
            fuel.consume(1).map_err(|_| SsaError::Budget)?;
            let db = DraftBlock(i as u32);
            let raw_start = self
                .blocks
                .get(i)
                .and_then(|b| {
                    b.insts
                        .first()
                        .and_then(|iid| self.insts.get(iid.index()))
                        .and_then(|e| e.prov)
                        .or(b.term_prov)
                })
                .map(|p| p.at.0);
            let start_u = match raw_start {
                Some(u) if used_starts.insert(u) => u,
                _ => {
                    let mut attempts = 0usize;
                    let limit = used_starts.len().saturating_add(1);
                    while !used_starts.insert(next_synth_unit) {
                        fuel.consume(1).map_err(|_| SsaError::Budget)?;
                        attempts += 1;
                        if attempts > limit {
                            return Err(SsaError::Build(
                                "exhausted synthetic block code units".into(),
                            ));
                        }
                        next_synth_unit = next_synth_unit.wrapping_add(1);
                    }
                    let u = next_synth_unit;
                    next_synth_unit = next_synth_unit.wrapping_add(1);
                    u
                }
            };
            let bid = irb.new_block(CodeUnit(start_u));
            if let Some(slot) = block_map.get_mut(i) {
                *slot = Some(bid);
            }
            rev_blocks.push(db);
        }
        if let Some(eb) = block_map.get(self.entry.index()).copied().flatten() {
            irb.set_entry(eb);
        }

        // Allocate IR values for params and all live instruction outputs.
        let mut val_map: Vec<Option<ValueId>> = vec![None; n_vals];
        let mut ir_val_types: Vec<Option<TypeId>> = Vec::new();
        for &p in &self.params {
            let hint = self
                .hints
                .get(p.index())
                .copied()
                .unwrap_or(TypeHint::Unknown);
            let ty = self.value_types.get(p.index()).copied().flatten();
            let iv = irb.new_param(hint);
            if let Some(slot) = val_map.get_mut(p.index()) {
                *slot = Some(iv);
            }
            if ir_val_types.len() <= iv.index() {
                ir_val_types.resize(iv.index() + 1, None);
            }
            if let Some(slot) = ir_val_types.get_mut(iv.index()) {
                *slot = ty;
            }
        }
        for &db in &rev_blocks {
            let Some(bd) = self.blocks.get(db.index()) else {
                continue;
            };
            let all_insts = bd
                .phis
                .iter()
                .copied()
                .chain(bd.exception)
                .chain(bd.insts.iter().copied());
            for iid in all_insts {
                let Some(entry) = self.insts.get(iid.index()) else {
                    continue;
                };
                if entry.removed {
                    continue;
                }
                if let Some(dst) = entry.op.dst() {
                    if val_map.get(dst.index()).copied().flatten().is_none() {
                        let hint = self
                            .hints
                            .get(dst.index())
                            .copied()
                            .unwrap_or(TypeHint::Unknown);
                        let ty = self.value_types.get(dst.index()).copied().flatten();
                        let iv = irb.new_value(hint);
                        if let Some(slot) = val_map.get_mut(dst.index()) {
                            *slot = Some(iv);
                        }
                        if ir_val_types.len() <= iv.index() {
                            ir_val_types.resize(iv.index() + 1, None);
                        }
                        if let Some(slot) = ir_val_types.get_mut(iv.index()) {
                            *slot = ty;
                        }
                    }
                }
            }
        }

        // Resolve helper for DraftVal -> ValueId.
        let resolve_ir = |builder: &mut Self,
                          v: DraftVal,
                          val_map: &[Option<ValueId>]|
         -> Result<ValueId, SsaError> {
            let r = builder.resolve(v);
            val_map
                .get(r.index())
                .copied()
                .flatten()
                .ok_or_else(|| SsaError::Build(format!("unmapped draft value v{}", r.0)))
        };

        // First set terminators and catches on every reachable block so `irb.preds(bid)` is complete!
        let mut term_provs: Vec<Option<Provenance>> = vec![None; rev_blocks.len()];
        for &db in &rev_blocks {
            let Some(bid) = block_map.get(db.index()).copied().flatten() else {
                continue;
            };
            let (term, term_prov, catches) = {
                let Some(bd) = self.blocks.get(db.index()) else {
                    continue;
                };
                (bd.term.clone(), bd.term_prov, bd.catches.clone())
            };
            let at = term_prov.map(|p| p.at);
            if let Some(slot) = term_provs.get_mut(bid.index()) {
                *slot = term_prov;
            }
            let ir_term =
                match term {
                    DraftTerm::Goto(t) => {
                        let tb =
                            block_map.get(t.index()).copied().flatten().ok_or_else(|| {
                                SsaError::Build("goto to unreachable block".into())
                            })?;
                        Terminator::Goto(tb)
                    }
                    DraftTerm::If {
                        cond,
                        lhs,
                        rhs,
                        then_,
                        else_,
                    } => {
                        let lhs = resolve_ir(&mut self, lhs, &val_map)?;
                        let rhs = match rhs {
                            Some(r) => Some(resolve_ir(&mut self, r, &val_map)?),
                            None => None,
                        };
                        let tb = block_map
                            .get(then_.index())
                            .copied()
                            .flatten()
                            .ok_or_else(|| SsaError::Build("if then unreachable".into()))?;
                        let eb = block_map
                            .get(else_.index())
                            .copied()
                            .flatten()
                            .ok_or_else(|| SsaError::Build("if else unreachable".into()))?;
                        Terminator::If {
                            cond,
                            lhs,
                            rhs,
                            then_: tb,
                            else_: eb,
                        }
                    }
                    DraftTerm::Switch {
                        key,
                        cases,
                        default,
                    } => {
                        let key = resolve_ir(&mut self, key, &val_map)?;
                        let default = block_map
                            .get(default.index())
                            .copied()
                            .flatten()
                            .ok_or_else(|| SsaError::Build("switch default unreachable".into()))?;
                        let mut sc = Vec::with_capacity(cases.len());
                        for (k, t) in cases {
                            let tb =
                                block_map.get(t.index()).copied().flatten().ok_or_else(|| {
                                    SsaError::Build("switch case unreachable".into())
                                })?;
                            sc.push(SwitchCase { key: k, target: tb });
                        }
                        let table: SwitchId = irb.add_switch_table(SwitchTable { cases: sc });
                        Terminator::Switch {
                            key,
                            table,
                            default,
                        }
                    }
                    DraftTerm::Return(v) => {
                        let v = match v {
                            Some(x) => Some(resolve_ir(&mut self, x, &val_map)?),
                            None => None,
                        };
                        Terminator::Return(v)
                    }
                    DraftTerm::Throw(v) => {
                        let v = resolve_ir(&mut self, v, &val_map)?;
                        Terminator::Throw(v)
                    }
                    DraftTerm::Unset => {
                        return Err(SsaError::Build(format!(
                            "reachable block b{} has no terminator",
                            db.0
                        )));
                    }
                };
            irb.set_term(bid, ir_term, at.or(Some(CodeUnit(0))));
            for c in catches {
                if let Some(hb) = block_map.get(c.handler.index()).copied().flatten() {
                    irb.add_catch(bid, c.ty, hb);
                }
            }
        }

        // Push phis (aligned to `irb.preds(bid)` order!), Exception, then regular instructions.
        let mut ir_inst_provs: Vec<Option<Provenance>> = Vec::new();
        for &db in &rev_blocks {
            let Some(bid) = block_map.get(db.index()).copied().flatten() else {
                continue;
            };
            let (phis, exception, insts, draft_preds) = {
                let Some(bd) = self.blocks.get(db.index()) else {
                    continue;
                };
                (
                    bd.phis.clone(),
                    bd.exception,
                    bd.insts.clone(),
                    bd.preds.clone(),
                )
            };

            // Map each `(pred_ir_block, is_catch)` to its index in `draft_preds` (handling duplicate edges!).
            let ir_preds: Vec<(BlockId, bool)> = irb
                .preds(bid)
                .iter()
                .map(|p| (p.block, p.edge.is_catch()))
                .collect();
            let draft_ir_preds: Vec<(BlockId, bool)> = draft_preds
                .iter()
                .filter_map(|p| {
                    block_map
                        .get(p.block.index())
                        .copied()
                        .flatten()
                        .map(|b| (b, p.is_catch))
                })
                .collect();

            // Precompute permutation from `ir_preds` index -> `draft_preds` index in O(P log P).
            let mut by_pair: BTreeMap<(BlockId, bool), VecDeque<usize>> = BTreeMap::new();
            let mut by_block: BTreeMap<BlockId, VecDeque<usize>> = BTreeMap::new();
            for (idx, &(db_id, d_c)) in draft_ir_preds.iter().enumerate() {
                fuel.consume(1).map_err(|_| SsaError::Budget)?;
                by_pair.entry((db_id, d_c)).or_default().push_back(idx);
                by_block.entry(db_id).or_default().push_back(idx);
            }
            let mut used = vec![false; draft_ir_preds.len()];
            let mut pred_perm: Vec<usize> = Vec::with_capacity(ir_preds.len());
            for &(pb, is_c) in &ir_preds {
                fuel.consume(1).map_err(|_| SsaError::Budget)?;
                let mut chosen = None;
                if let Some(q) = by_pair.get_mut(&(pb, is_c)) {
                    while let Some(idx) = q.pop_front() {
                        if !used.get(idx).copied().unwrap_or(true) {
                            chosen = Some(idx);
                            break;
                        }
                    }
                }
                if chosen.is_none() {
                    if let Some(q) = by_block.get_mut(&pb) {
                        while let Some(idx) = q.pop_front() {
                            if !used.get(idx).copied().unwrap_or(true) {
                                chosen = Some(idx);
                                break;
                            }
                        }
                    }
                }
                let idx = chosen.ok_or_else(|| SsaError::Build("pred alignment failed".into()))?;
                if let Some(slot) = used.get_mut(idx) {
                    *slot = true;
                }
                pred_perm.push(idx);
            }

            // Phis
            for phi_id in phis {
                fuel.consume(1).map_err(|_| SsaError::Budget)?;
                let (dst, args, prov) = match self.insts.get(phi_id.index()) {
                    Some(DraftInstEntry {
                        op: DraftOp::Phi { dst, args },
                        prov,
                        removed: false,
                        ..
                    }) => (*dst, args.clone(), *prov),
                    _ => continue,
                };
                let ir_dst = resolve_ir(&mut self, dst, &val_map)?;
                let mut ordered = Vec::with_capacity(pred_perm.len());
                for &idx in &pred_perm {
                    let arg = *args
                        .get(idx)
                        .ok_or_else(|| SsaError::Build("phi arg index out of range".into()))?;
                    ordered.push(resolve_ir(&mut self, arg, &val_map)?);
                }
                let ops = irb.operands(&ordered);
                let ii = irb.push_inst(
                    bid,
                    Op::Phi {
                        dst: ir_dst,
                        args: ops,
                    },
                    prov.map_or(CodeUnit(0), |p| p.at),
                );
                if ir_inst_provs.len() <= ii.index() {
                    ir_inst_provs.resize(ii.index() + 1, None);
                }
                if let Some(slot) = ir_inst_provs.get_mut(ii.index()) {
                    *slot = prov;
                }
            }

            // Exception
            if let Some(exc_id) = exception {
                if let Some((DraftOp::Exception { dst }, prov, false)) = self
                    .insts
                    .get(exc_id.index())
                    .map(|e| (e.op.clone(), e.prov, e.removed))
                {
                    let ir_dst = resolve_ir(&mut self, dst, &val_map)?;
                    let ii = irb.push_inst(
                        bid,
                        Op::Exception { dst: ir_dst },
                        prov.map_or(CodeUnit(0), |p| p.at),
                    );
                    if ir_inst_provs.len() <= ii.index() {
                        ir_inst_provs.resize(ii.index() + 1, None);
                    }
                    if let Some(slot) = ir_inst_provs.get_mut(ii.index()) {
                        *slot = prov;
                    }
                }
            }

            // Regular instructions
            for iid in insts {
                fuel.consume(1).map_err(|_| SsaError::Budget)?;
                let (op, prov) = match self.insts.get(iid.index()) {
                    Some(e) if !e.removed => (e.op.clone(), e.prov),
                    _ => continue,
                };
                let ir_op = self.convert_op(&op, &val_map, &mut irb)?;
                let ii = irb.push_inst(bid, ir_op, prov.map_or(CodeUnit(0), |p| p.at));
                if ir_inst_provs.len() <= ii.index() {
                    ir_inst_provs.resize(ii.index() + 1, None);
                }
                if let Some(slot) = ir_inst_provs.get_mut(ii.index()) {
                    *slot = prov;
                }
            }
        }

        let (ir, remap) = irb
            .finish_with_remap()
            .map_err(|e| SsaError::Build(e.to_string()))?;

        // Map value_types and inst_provs through `remap`.
        let mut final_val_types = vec![None; ir.values.len()];
        for (old_i, &ty) in ir_val_types.iter().enumerate() {
            if let Some(new_v) = remap.value(ValueId(old_i as u32)) {
                if let Some(slot) = final_val_types.get_mut(new_v.index()) {
                    *slot = ty;
                }
            }
        }
        let mut final_inst_provs = vec![None; ir.insts.len()];
        for (old_i, &prov) in ir_inst_provs.iter().enumerate() {
            if let Some(new_i) = remap.inst(InstId(old_i as u32)) {
                if let Some(slot) = final_inst_provs.get_mut(new_i.index()) {
                    *slot = prov;
                }
            }
        }
        term_provs.resize(ir.blocks.len(), None);

        Ok(LoweredMethod {
            ir,
            value_types: final_val_types,
            inst_provs: final_inst_provs,
            term_provs,
        })
    }

    fn convert_op(
        &mut self,
        op: &DraftOp,
        val_map: &[Option<ValueId>],
        irb: &mut IrBuilder,
    ) -> Result<Op, SsaError> {
        let mut map = |v: DraftVal| -> Result<ValueId, SsaError> {
            let r = self.resolve(v);
            val_map
                .get(r.index())
                .copied()
                .flatten()
                .ok_or_else(|| SsaError::Build(format!("unmapped draft value v{}", r.0)))
        };
        Ok(match *op {
            DraftOp::Const { dst, value } => Op::Const {
                dst: map(dst)?,
                value,
            },
            DraftOp::Exception { dst } => Op::Exception { dst: map(dst)? },
            DraftOp::Unary { dst, op, src } => Op::Unary {
                dst: map(dst)?,
                op,
                src: map(src)?,
            },
            DraftOp::Binary {
                dst,
                op,
                kind,
                lhs,
                rhs,
            } => Op::Binary {
                dst: map(dst)?,
                op,
                kind,
                lhs: map(lhs)?,
                rhs: map(rhs)?,
            },
            DraftOp::Compare { dst, op, lhs, rhs } => Op::Compare {
                dst: map(dst)?,
                op,
                lhs: map(lhs)?,
                rhs: map(rhs)?,
            },
            DraftOp::InstanceOf { dst, obj, ty } => Op::InstanceOf {
                dst: map(dst)?,
                obj: map(obj)?,
                ty,
            },
            DraftOp::CheckCast { dst, obj, ty } => Op::CheckCast {
                dst: map(dst)?,
                obj: map(obj)?,
                ty,
            },
            DraftOp::ArrayLength { dst, array } => Op::ArrayLength {
                dst: map(dst)?,
                array: map(array)?,
            },
            DraftOp::NewInstance { dst, ty } => Op::NewInstance { dst: map(dst)?, ty },
            DraftOp::NewArray { dst, ty, len } => Op::NewArray {
                dst: map(dst)?,
                ty,
                len: map(len)?,
            },
            DraftOp::ArrayGet {
                dst,
                kind,
                array,
                index,
            } => Op::ArrayGet {
                dst: map(dst)?,
                kind,
                array: map(array)?,
                index: map(index)?,
            },
            DraftOp::ArrayPut {
                kind,
                array,
                index,
                value,
            } => Op::ArrayPut {
                kind,
                array: map(array)?,
                index: map(index)?,
                value: map(value)?,
            },
            DraftOp::InstanceGet {
                dst,
                kind,
                obj,
                field,
            } => Op::InstanceGet {
                dst: map(dst)?,
                kind,
                obj: map(obj)?,
                field,
            },
            DraftOp::InstancePut {
                kind,
                obj,
                field,
                value,
            } => Op::InstancePut {
                kind,
                obj: map(obj)?,
                field,
                value: map(value)?,
            },
            DraftOp::StaticGet { dst, kind, field } => Op::StaticGet {
                dst: map(dst)?,
                kind,
                field,
            },
            DraftOp::StaticPut { kind, field, value } => Op::StaticPut {
                kind,
                field,
                value: map(value)?,
            },
            DraftOp::Invoke {
                dst,
                kind,
                target,
                ref args,
            } => {
                let dst = match dst {
                    Some(d) => Some(map(d)?),
                    None => None,
                };
                let mut vs = Vec::with_capacity(args.len());
                for &a in args {
                    vs.push(map(a)?);
                }
                let ops = irb.operands(&vs);
                Op::Invoke {
                    dst,
                    kind,
                    target,
                    args: ops,
                }
            }
            DraftOp::MonitorEnter { obj } => Op::MonitorEnter { obj: map(obj)? },
            DraftOp::MonitorExit { obj } => Op::MonitorExit { obj: map(obj)? },
            DraftOp::Phi { .. } => {
                return Err(SsaError::Build(
                    "unexpected phi in regular inst list".into(),
                ));
            }
        })
    }
}

fn rev_blocks_bound(reachable: &[bool]) -> u32 {
    reachable.iter().filter(|&&r| r).count() as u32 + 2
}

#[cfg(test)]
mod tests {
    use super::*;
    use dexrs_ir::BinOp;

    #[test]
    fn braun_ssa_builds_verified_diamond_and_loop_phis() {
        let mut fuel = Fuel::new(100_000);
        let mut b = SsaBuilder::new(MethodId(0), 10);
        let p = b.add_param(TypeHint::Int32, None);
        let var_x = VarKey(0);
        b.set_var_hint(var_x, TypeHint::Int32, None);
        let zero = b
            .emit_const(ConstValue::I32(0), TypeHint::Int32, None, None, &mut fuel)
            .unwrap();
        b.write_var(var_x, zero);

        let header = b.new_block(&mut fuel).unwrap();
        let body = b.new_block(&mut fuel).unwrap();
        let exit = b.new_block(&mut fuel).unwrap();
        b.terminate_goto(header, None).unwrap();

        b.switch_to(header);
        let cur = b.read_var(var_x, &mut fuel).unwrap();
        b.terminate_if(Cond::Lt, cur, Some(p), body, exit, None)
            .unwrap();
        b.seal_block(body, &mut fuel).unwrap();
        b.seal_block(exit, &mut fuel).unwrap();

        b.switch_to(body);
        let cur_b = b.read_var(var_x, &mut fuel).unwrap();
        let one = b
            .emit_const(ConstValue::I32(1), TypeHint::Int32, None, None, &mut fuel)
            .unwrap();
        let next = b
            .emit_val(TypeHint::Int32, None, None, &mut fuel, |dst| {
                DraftOp::Binary {
                    dst,
                    op: BinOp::Add,
                    kind: NumKind::Int,
                    lhs: cur_b,
                    rhs: one,
                }
            })
            .unwrap();
        b.write_var(var_x, next);
        b.terminate_goto(header, None).unwrap();
        b.seal_block(header, &mut fuel).unwrap();

        b.switch_to(exit);
        let res = b.read_var(var_x, &mut fuel).unwrap();
        b.terminate_return(Some(res), None).unwrap();

        let lowered = b.finish(&mut fuel).unwrap();
        dexrs_ir::verify(&lowered.ir).expect("lowered loop IR must pass dexrs_ir::verify");
    }

    #[test]
    fn catch_edge_reads_predecessor_entry_state_not_after_write() {
        let mut fuel = Fuel::new(100_000);
        let mut b = SsaBuilder::new(MethodId(0), 10);
        let arr = b.add_param(TypeHint::Ref, None);
        let var_x = VarKey(0);
        b.set_var_hint(var_x, TypeHint::Int32, None);

        let v1 = b
            .emit_const(ConstValue::I32(1), TypeHint::Int32, None, None, &mut fuel)
            .unwrap();
        b.write_var(var_x, v1);

        let handler = b.new_block(&mut fuel).unwrap();
        let after = b.new_block(&mut fuel).unwrap();
        b.push_try(vec![ActiveCatch { ty: None, handler }]);

        // Throwing op inside try; write_var happens AFTER it in the same block!
        let len = b
            .emit_val(TypeHint::Int32, None, None, &mut fuel, |dst| {
                DraftOp::ArrayLength { dst, array: arr }
            })
            .unwrap();
        b.write_var(var_x, len);
        b.pop_try(&mut fuel).unwrap();
        b.terminate_goto(after, None).unwrap();
        b.seal_block(handler, &mut fuel).unwrap();

        b.switch_to(handler);
        let _exc = b
            .emit_exception(
                handler,
                TypeHint::Exact(TypeId(0)),
                Some(TypeId(0)),
                None,
                &mut fuel,
            )
            .unwrap();
        let caught_x = b.read_var(var_x, &mut fuel).unwrap();
        b.terminate_return(Some(caught_x), None).unwrap();

        b.switch_to(after);
        b.seal_block(after, &mut fuel).unwrap();
        let ok_x = b.read_var(var_x, &mut fuel).unwrap();
        b.terminate_return(Some(ok_x), None).unwrap();

        let lowered = b.finish(&mut fuel).unwrap();
        dexrs_ir::verify(&lowered.ir).expect("catch edge IR must pass dexrs_ir::verify");
        // Verify handler returns the pre-try constant `1`, not `len`.
        let handler_block = lowered
            .ir
            .blocks
            .iter()
            .find(|blk| blk.preds.iter().any(|p| p.edge.is_catch()))
            .unwrap();
        let Terminator::Return(Some(ret_v)) = handler_block.term else {
            panic!("expected return in handler");
        };
        let dexrs_ir::Def::Inst(def_i) = lowered.ir.value(ret_v).unwrap().def else {
            panic!("expected inst def");
        };
        assert!(matches!(
            lowered.ir.inst(def_i).unwrap().op,
            Op::Const {
                value: ConstValue::I32(1),
                ..
            }
        ));
    }

    #[test]
    fn prepare_for_throwing_splits_after_local_rebind_in_empty_block() {
        // Reproduces: `static int f(int a) { int x = a; try { mayThrow(); } catch (Exception e) { return x; } return 0; }`
        let mut b = SsaBuilder::new(MethodId(2), 10);
        let mut fuel = Fuel::new(100_000);
        let p_a = b.add_param(TypeHint::Int32, None);
        let var_a = VarKey(0);
        let var_x = VarKey(1);
        b.set_var_hint(var_a, TypeHint::Int32, None);
        b.set_var_hint(var_x, TypeHint::Int32, None);
        b.write_var_in(DraftBlock(0), var_a, p_a);

        // `int x = a;` modifies `b0.current_def` ONLY, emitting zero instructions!
        let a_val = b.read_var(var_a, &mut fuel).unwrap();
        b.write_var(var_x, a_val);

        let handler = b.new_block(&mut fuel).unwrap();
        let after = b.new_block(&mut fuel).unwrap();
        b.push_try(vec![ActiveCatch { ty: None, handler }]);
        b.emit(
            DraftOp::Invoke {
                dst: None,
                kind: dexrs_ir::InvokeKind::Static,
                target: dexrs_ir::InvokeTarget::Method(MethodId(9)),
                args: vec![],
            },
            None,
            &mut fuel,
        )
        .unwrap();
        b.pop_try(&mut fuel).unwrap();
        b.terminate_goto(after, None).unwrap();
        b.seal_block(handler, &mut fuel).unwrap();

        b.switch_to(handler);
        let _exc = b
            .emit_exception(
                handler,
                TypeHint::Exact(TypeId(0)),
                Some(TypeId(0)),
                None,
                &mut fuel,
            )
            .unwrap();
        let caught_x = b.read_var(var_x, &mut fuel).unwrap();
        b.terminate_return(Some(caught_x), None).unwrap();

        b.switch_to(after);
        b.seal_block(after, &mut fuel).unwrap();
        let zero = b
            .emit_const(ConstValue::I32(0), TypeHint::Int32, None, None, &mut fuel)
            .unwrap();
        b.terminate_return(Some(zero), None).unwrap();

        let lowered = b.finish(&mut fuel).unwrap();
        dexrs_ir::verify(&lowered.ir).expect("valid IR");
        let handler_block = lowered
            .ir
            .blocks
            .iter()
            .find(|blk| blk.preds.iter().any(|p| p.edge.is_catch()))
            .unwrap();
        let Terminator::Return(Some(ret_v)) = handler_block.term else {
            panic!("expected return in handler");
        };
        assert_eq!(
            ret_v, lowered.ir.params[0],
            "catch handler must return parameter `a`, not fabricated Const(0)"
        );
    }

    #[test]
    fn finish_handles_u32_max_provenance_without_infinite_loop() {
        let mut b = SsaBuilder::new(MethodId(3), 10);
        let mut fuel = Fuel::new(10_000);
        let p = b.add_param(TypeHint::Int32, None);
        let next = b.new_block(&mut fuel).unwrap();
        let max_prov = Some(Provenance {
            method: MethodId(3),
            at: CodeUnit(u32::MAX),
        });
        b.terminate_goto(next, max_prov).unwrap();
        b.seal_block(next, &mut fuel).unwrap();
        b.switch_to(next);
        b.terminate_return(Some(p), None).unwrap();

        let lowered = b
            .finish(&mut fuel)
            .expect("u32::MAX provenance must not hang or fail");
        assert_eq!(lowered.ir.blocks.len(), 2);
    }

    #[test]
    fn terminate_switch_on_already_terminated_block_adds_no_phantom_preds() {
        let mut b = SsaBuilder::new(MethodId(4), 10);
        let mut fuel = Fuel::new(10_000);
        let p = b.add_param(TypeHint::Int32, None);
        let t1 = b.new_block(&mut fuel).unwrap();
        let t2 = b.new_block(&mut fuel).unwrap();
        b.terminate_return(Some(p), None).unwrap();
        // Force current back to already-terminated entry block and call `terminate_switch`.
        b.switch_to(DraftBlock(0));
        b.terminate_switch(p, vec![(1, t1)], t2, None).unwrap();
        assert!(b.blocks[t1.index()].preds.is_empty());
        assert!(b.blocks[t2.index()].preds.is_empty());
    }

    #[test]
    fn deep_read_var_chain_completes_iteratively_without_stack_overflow() {
        let mut b = SsaBuilder::new(MethodId(5), 10);
        let mut fuel = Fuel::new(500_000);
        let p = b.add_param(TypeHint::Int32, None);
        let v = VarKey(0);
        b.set_var_hint(v, TypeHint::Int32, None);
        b.write_var_in(DraftBlock(0), v, p);
        for _ in 0..6000 {
            let next = b.new_block(&mut fuel).unwrap();
            b.terminate_goto(next, None).unwrap();
            b.seal_block(next, &mut fuel).unwrap();
            b.switch_to(next);
        }
        let read = b.read_var(v, &mut fuel).unwrap();
        b.terminate_return(Some(read), None).unwrap();
        let lowered = b.finish(&mut fuel).unwrap();
        assert_eq!(lowered.ir.blocks.len(), 6001);
    }
}
