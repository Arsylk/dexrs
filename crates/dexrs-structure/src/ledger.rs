//! The accounting of one structured method: what each instruction and edge became.

use dexrs_ir::{BlockId, InstId, MethodIr};

/// A rule that removes an instruction from the printed body (`docs/STRUCTURE.md` §4).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Removal {
    /// The `MonitorEnter` of a recognised `synchronized` region, printed as its lock.
    MonitorEnter,
    /// A `MonitorExit` on a normal exit of a recognised `synchronized` region.
    MonitorExit,
    /// An instruction of the monitor handler (`Exception`, `MonitorExit`, rethrow) that a
    /// `synchronized` statement absorbs.
    MonitorHandler,
    /// A `NewInstance` fused with its `<init>` call into one `new` expression.
    ConstructorFusion,
    /// An erasure cast that `docs/TYPES.md` §3.2 leaves unprinted.
    ErasureCast,
    /// One of several identical argument-free `super()` calls on disjoint paths that
    /// nothing with an effect precedes (R8's horizontal class merging): one `CtorCall`
    /// at the start of the body stands for them all.
    CtorCallHoisted,
    /// An instruction of a copy of a `finally` body on a normal exit of its `try`, which
    /// the `finally` block stands for.
    FinallyCopy,
    /// The `Exception` or the rethrow of a `finally` handler, which `Try { finally }`
    /// absorbs.
    FinallyHandler,
}

impl Removal {
    /// A short name for reports.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::MonitorEnter => "monitor-enter of a synchronized region",
            Self::MonitorExit => "monitor-exit of a synchronized region",
            Self::MonitorHandler => "monitor handler",
            Self::ConstructorFusion => "constructor fusion",
            Self::ErasureCast => "unprinted erasure cast",
            Self::CtorCallHoisted => "constructor call hoisted to the start of the body",
            Self::FinallyCopy => "copy of a finally body",
            Self::FinallyHandler => "finally handler",
        }
    }
}

/// What the structurer emitted for each instruction, block and edge of a method, and
/// what it removed by rule. [`check_completeness`](crate::check_completeness) compares it
/// with the body.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Ledger {
    /// Per instruction ([`InstId`] index): how many expression nodes carry its
    /// provenance. An instruction appears once per emitted copy of its block, a constant
    /// once per use, `FillArrayData` once per element.
    pub heads: Vec<u32>,
    /// Per instruction: the rule that removed it, if one did.
    pub removed: Vec<Option<Removal>>,
    /// Per block ([`BlockId`] index): how many times its code was emitted. Above one for
    /// blocks duplicated in the region tree; zero for blocks a rule absorbed whole.
    pub occurrences: Vec<u32>,
    /// Per block and normal successor (in [`Block::succs`](dexrs_ir::Block::succs)
    /// order, catch edges left out): how many times the edge was represented by a jump, a
    /// fall-through, a branch arm or a switch case.
    pub edges: Vec<Vec<u32>>,
    /// Per block and normal successor: how many times the edge's phi copies were
    /// emitted.
    pub copies: Vec<Vec<u32>>,
    /// `CtorCall` statements emitted for `<init>` calls on `this`.
    pub ctor_calls: u32,
    /// The `<init>` calls on `this` that print as `CtorCall`s.
    pub ctor_insts: Vec<InstId>,
    /// Raw `Monitor` statements emitted for monitor operations no region matched.
    pub monitors: u32,
    /// Blocks absorbed into a compound condition (`a && b`): their code is emitted
    /// inside the condition.
    pub absorbed: Vec<BlockId>,
    /// The blocks a rule absorbed whole, which are never emitted: the blocks of monitor
    /// handlers a `synchronized` statement absorbed, the copies of a `finally` body that
    /// hold nothing else, and the blocks that only rethrow a `finally` handler's
    /// exception.
    pub handler_blocks: Vec<BlockId>,
    /// The `<init>` calls fused with their `NewInstance` into a `new` expression (their
    /// receiver is the new object, not an operand).
    pub fused: Vec<InstId>,
    /// The `MonitorEnter` of a `synchronized` block dropped because the method is
    /// declared `synchronized` on the same lock: its lock is not printed.
    pub method_lock: Option<InstId>,
    /// The first of the `super()` calls one leading `CtorCall` stands for
    /// ([`Removal::CtorCallHoisted`]).
    pub hoisted_ctor: Option<InstId>,
    /// Constants that became variables (they feed a phi they share a variable with):
    /// printed once per emitted copy of their block, as the value assigned to their
    /// variable, and read through it at every use.
    pub const_locals: Vec<InstId>,
    /// The monitor handlers that do not cover themselves (R8's shape) taken as ordinary
    /// catch-all clauses because their `synchronized` region did not match, in the order
    /// they were given up, each with the reason (the `why` of
    /// [`Error::Monitor`](crate::Error::Monitor)): their monitor operations print as raw
    /// `Monitor` statements.
    pub monitor_catch_alls: Vec<(BlockId, &'static str)>,
}

impl Ledger {
    /// An empty ledger sized for `ir`.
    #[must_use]
    pub fn for_method(ir: &MethodIr) -> Self {
        let normal = |b: &dexrs_ir::Block| b.succs.iter().filter(|s| !s.edge.is_catch()).count();
        Self {
            heads: vec![0; ir.insts.len()],
            removed: vec![None; ir.insts.len()],
            occurrences: vec![0; ir.blocks.len()],
            edges: ir.blocks.iter().map(|b| vec![0; normal(b)]).collect(),
            copies: ir.blocks.iter().map(|b| vec![0; normal(b)]).collect(),
            ctor_calls: 0,
            ctor_insts: Vec::new(),
            monitors: 0,
            absorbed: Vec::new(),
            handler_blocks: Vec::new(),
            fused: Vec::new(),
            method_lock: None,
            const_locals: Vec::new(),
            hoisted_ctor: None,
            monitor_catch_alls: Vec::new(),
        }
    }

    pub(crate) fn head(&mut self, i: InstId) {
        if let Some(n) = self.heads.get_mut(i.index()) {
            *n = n.saturating_add(1);
        }
    }

    pub(crate) fn heads_n(&mut self, i: InstId, k: u32) {
        if let Some(n) = self.heads.get_mut(i.index()) {
            *n = n.saturating_add(k);
        }
    }

    pub(crate) fn remove(&mut self, i: InstId, why: Removal) {
        if let Some(r) = self.removed.get_mut(i.index()) {
            *r = Some(why);
        }
    }

    pub(crate) fn is_removed(&self, i: InstId) -> bool {
        self.removed.get(i.index()).is_some_and(Option::is_some)
    }

    pub(crate) fn occur(&mut self, b: BlockId) {
        if let Some(n) = self.occurrences.get_mut(b.index()) {
            *n = n.saturating_add(1);
        }
    }

    pub(crate) fn edge(&mut self, b: BlockId, idx: u32) {
        if let Some(n) = self
            .edges
            .get_mut(b.index())
            .and_then(|v| v.get_mut(idx as usize))
        {
            *n = n.saturating_add(1);
        }
    }

    pub(crate) fn copy(&mut self, b: BlockId, idx: u32) {
        if let Some(n) = self
            .copies
            .get_mut(b.index())
            .and_then(|v| v.get_mut(idx as usize))
        {
            *n = n.saturating_add(1);
        }
    }
}
