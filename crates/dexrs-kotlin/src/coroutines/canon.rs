//! Working-copy CFG canonicalisation and shared IR/annotation helpers for coroutine inversion
//! (`docs/KOTLIN.md` §4.2).

use std::collections::{BTreeMap, BTreeSet};

use dexrs_format::EncodedValue;
use dexrs_ir::{
    BlockId, Cond, ConstValue, EdgeKind, FieldTarget, Inst, InvokeKind, InvokeTarget, MethodIr, Op,
    Terminator, ValueId,
};
use dexrs_model::{ClassId, FieldId, MethodId, Program, TypeId};

use crate::plan::{ProgramFacts, RuntimeMap, RuntimeRole, shape};

/// The fixed message of kotlinc's state-machine default throw.
pub(crate) const RESUME_BEFORE_INVOKE: &str = "call to 'resume' before 'invoke' with coroutine";

/// Maximum chain length when following empty `Goto` blocks or `If` dispatch chains.
const MAX_CHAIN_STEPS: usize = 256;

// ---------------------------------------------------------------------------
// Work meter: charges the whole-IR passes of one inversion (`docs/KOTLIN.md` §2.1)
// ---------------------------------------------------------------------------

/// The work of the active [`WorkScope`]: (units used, units allowed), and the per-scope
/// memo of alias sets keyed by (IR address, method, instruction count, seed).
struct WorkState {
    used: u64,
    limit: u64,
    active: bool,
    aliases: BTreeMap<(usize, MethodId, usize, ValueId), std::rc::Rc<BTreeSet<ValueId>>>,
    sentinels: BTreeMap<(usize, MethodId, usize), std::rc::Rc<BTreeSet<ValueId>>>,
}

thread_local! {
    static WORK: std::cell::RefCell<WorkState> = const {
        std::cell::RefCell::new(WorkState {
            used: 0,
            limit: 0,
            active: false,
            aliases: BTreeMap::new(),
            sentinels: BTreeMap::new(),
        })
    };
}

/// A scope of one inversion: every whole-IR pass inside it ([`compute_value_aliases`], the
/// instruction scans of the arm checks) charges [`charge_work`], and the alias sets of the
/// scope's IRs are computed once ([`is_val_alias`], [`is_sentinel_val`]). Scopes nest: an
/// inner scope shares the outer one's meter and memo.
pub(crate) struct WorkScope {
    outer: bool,
}

impl WorkScope {
    /// Opens a scope allowing `limit` units, or joins the active one.
    pub(crate) fn open(limit: u64) -> Self {
        WORK.with(|w| {
            let mut w = w.borrow_mut();
            if w.active {
                return Self { outer: false };
            }
            w.active = true;
            w.used = 0;
            w.limit = limit;
            w.aliases.clear();
            w.sentinels.clear();
            Self { outer: true }
        })
    }

    /// Whether this scope opened the meter (an inner scope joined an active one).
    pub(crate) const fn is_outer(&self) -> bool {
        self.outer
    }

    /// The units charged in the scope so far, and whether they went past its limit (only an
    /// outer scope reads them; an inner one shares its meter).
    pub(crate) fn usage(&self) -> (u64, bool) {
        WORK.with(|w| {
            let w = w.borrow();
            (w.used, self.outer && w.active && w.used > w.limit)
        })
    }
}

impl Drop for WorkScope {
    fn drop(&mut self) {
        if self.outer {
            WORK.with(|w| {
                let mut w = w.borrow_mut();
                w.active = false;
                w.aliases.clear();
                w.sentinels.clear();
            });
        }
    }
}

/// Charges `units` of work to the active [`WorkScope`]; false once the scope is exhausted
/// (then the caller may stop early: the inversion is refused with `budget`). Always true
/// outside a scope.
pub(crate) fn charge_work(units: u64) -> bool {
    WORK.with(|w| {
        let mut w = w.borrow_mut();
        if !w.active {
            return true;
        }
        w.used = w.used.saturating_add(units);
        w.used <= w.limit
    })
}

/// The cost of one pass over `ir`: its instructions plus its blocks.
pub(crate) fn ir_pass_cost(ir: &MethodIr) -> u64 {
    (ir.insts.len() as u64)
        .saturating_add(ir.blocks.len() as u64)
        .max(1)
}

fn memo_key(ir: &MethodIr) -> (usize, MethodId, usize) {
    (std::ptr::from_ref(ir) as usize, ir.method, ir.insts.len())
}

/// The alias set of `target` in `ir` (no deleted parts), memoised in the active scope.
fn alias_set_of(ir: &MethodIr, target: ValueId) -> std::rc::Rc<BTreeSet<ValueId>> {
    let (p, m, n) = memo_key(ir);
    let key = (p, m, n, target);
    if let Some(hit) = WORK.with(|w| {
        let w = w.borrow();
        if w.active {
            w.aliases.get(&key).cloned()
        } else {
            None
        }
    }) {
        return hit;
    }
    let seeds = BTreeSet::from([target]);
    let set = std::rc::Rc::new(compute_value_aliases(
        ir,
        &seeds,
        &BTreeSet::new(),
        &BTreeSet::new(),
    ));
    WORK.with(|w| {
        let mut w = w.borrow_mut();
        if w.active {
            w.aliases.insert(key, std::rc::Rc::clone(&set));
        }
    });
    set
}

/// [`compute_sentinel_vals`] memoised in the active scope.
fn sentinel_set_of(
    ir: &MethodIr,
    program: &Program<'_>,
    runtime: &RuntimeMap,
) -> std::rc::Rc<BTreeSet<ValueId>> {
    let key = memo_key(ir);
    if let Some(hit) = WORK.with(|w| {
        let w = w.borrow();
        if w.active {
            w.sentinels.get(&key).cloned()
        } else {
            None
        }
    }) {
        return hit;
    }
    let set = std::rc::Rc::new(compute_sentinel_vals(ir, program, runtime));
    WORK.with(|w| {
        let mut w = w.borrow_mut();
        if w.active {
            w.sentinels.insert(key, std::rc::Rc::clone(&set));
        }
    });
    set
}

/// Like `shape::def_op`, but also returns `Some(&Op::Phi { .. })` / `Some(&Op::Exception { .. })`
/// (whereas `shape::def_op` only matches `Def::Inst`).
#[must_use]
pub(crate) fn def_op_any(ir: &MethodIr, v: ValueId) -> Option<&Op> {
    let i = ir.value(v)?.def.inst()?;
    Some(&ir.inst(i)?.op)
}

/// Returns the integer constant value of `v` if `v` is defined by `Op::Const { I32(k) }`,
/// tracing through `Op::CheckCast` and multi-phi loop cycles via greatest fixpoint.
#[must_use]
pub(crate) fn const_i32(ir: &MethodIr, v: ValueId) -> Option<i32> {
    let base = unwrap_cast(ir, v);
    match def_op_any(ir, base)? {
        Op::Const {
            value: ConstValue::I32(k),
            ..
        } => Some(*k),
        Op::Phi { .. } => {
            // Find a candidate constant value reachable backward from `base` through phis/casts,
            // then verify via greatest fixpoint that EVERY incoming value in the phi SCC equals `k`.
            let mut seen = BTreeSet::new();
            let mut stack = vec![base];
            let mut candidate: Option<i32> = None;
            let mut steps = 0usize;
            while let Some(cur) = stack.pop() {
                steps += 1;
                if steps > 128 || !seen.insert(cur) {
                    continue;
                }
                match def_op_any(ir, cur) {
                    Some(Op::Const {
                        value: ConstValue::I32(k),
                        ..
                    }) => match candidate {
                        None => candidate = Some(*k),
                        Some(prev) if prev == *k => {}
                        Some(_) => return None,
                    },
                    Some(Op::CheckCast { obj, .. }) => stack.push(*obj),
                    Some(Op::Phi { args, .. }) => {
                        for &op_v in ir.operands_of(*args) {
                            stack.push(op_v);
                        }
                    }
                    _ => return None,
                }
            }
            let k = candidate?;
            if !charge_work(ir_pass_cost(ir)) {
                return None;
            }
            let mut seeds = BTreeSet::new();
            for inst in &ir.insts {
                if let Op::Const {
                    dst,
                    value: ConstValue::I32(val),
                } = inst.op
                {
                    if val == k {
                        seeds.insert(dst);
                    }
                }
            }
            compute_value_aliases(ir, &seeds, &BTreeSet::new(), &BTreeSet::new())
                .contains(&base)
                .then_some(k)
        }
        _ => None,
    }
}

/// Unwraps up to 8 layers of `Op::CheckCast` on `v`.
#[must_use]
pub(crate) fn unwrap_cast(ir: &MethodIr, mut v: ValueId) -> ValueId {
    for _ in 0..8 {
        if let Some(Op::CheckCast { obj, .. }) = def_op_any(ir, v) {
            v = *obj;
        } else {
            break;
        }
    }
    v
}

/// Greatest-fixpoint value alias set over `ir`: returns every `ValueId` that equals one of
/// `seeds` modulo `Op::CheckCast` and `Op::Phi` (including multi-phi loop cycles!), ignoring edges
/// from `deleted_blocks` or in `deleted_edges`.
///
/// Every value in the returned set is either in `seeds` or defined by a `CheckCast`/`Phi` whose
/// surviving non-self operands all lie in the set AND is reachable from `seeds`.
#[must_use]
pub(crate) fn compute_value_aliases(
    ir: &MethodIr,
    seeds: &BTreeSet<ValueId>,
    deleted_blocks: &BTreeSet<BlockId>,
    deleted_edges: &BTreeSet<(BlockId, (u8, i64))>,
) -> BTreeSet<ValueId> {
    if seeds.is_empty() {
        return BTreeSet::new();
    }
    // Every pass is charged to the active `WorkScope`; once it is exhausted the inversion is
    // refused with `budget`, so the (then partial) answer is never used.
    if !charge_work(ir_pass_cost(ir)) {
        return seeds.clone();
    }
    // Optimistically include all `seeds` + all `CheckCast` / `Phi` destinations in surviving blocks.
    let mut cand: BTreeSet<ValueId> = seeds.clone();
    let mut defs: Vec<(ValueId, BlockId, Op)> = Vec::new();
    for inst in &ir.insts {
        if deleted_blocks.contains(&inst.block) {
            continue;
        }
        match inst.op {
            Op::CheckCast { dst, .. } | Op::Phi { dst, .. } => {
                cand.insert(dst);
                defs.push((dst, inst.block, inst.op));
            }
            _ => {}
        }
    }

    // Greatest fixpoint: remove any non-seed candidate that has a surviving operand outside `cand`.
    let round_cost = (defs.len() as u64).saturating_add(1);
    loop {
        if !charge_work(round_cost) {
            return seeds.clone();
        }
        let mut removed = false;
        for &(dst, blk_id, op) in &defs {
            if seeds.contains(&dst) || !cand.contains(&dst) {
                continue;
            }
            let ok = match op {
                Op::CheckCast { obj, .. } => cand.contains(&obj),
                Op::Phi { args, .. } => {
                    if let Some(blk) = ir.block(blk_id) {
                        let ops = ir.operands_of(args);
                        let mut saw_any = false;
                        let mut all_in = true;
                        for (p, &v) in blk.preds.iter().zip(ops) {
                            if deleted_blocks.contains(&p.block)
                                || deleted_edges.contains(&(p.block, edge_key(p.edge)))
                                || v == dst
                            {
                                continue;
                            }
                            saw_any = true;
                            if !cand.contains(&v) {
                                all_in = false;
                                break;
                            }
                        }
                        saw_any && all_in
                    } else {
                        false
                    }
                }
                _ => false,
            };
            if !ok {
                cand.remove(&dst);
                removed = true;
            }
        }
        if !removed {
            break;
        }
    }

    // Keep only values reachable forward from `seeds` within `cand` (excludes empty self-cycles
    // with no seed entry).
    let mut reached: BTreeSet<ValueId> = seeds.clone();
    loop {
        if !charge_work(round_cost) {
            return seeds.clone();
        }
        let mut added = false;
        for &(dst, blk_id, op) in &defs {
            if !cand.contains(&dst) || reached.contains(&dst) {
                continue;
            }
            let touches = match op {
                Op::CheckCast { obj, .. } => reached.contains(&obj),
                Op::Phi { args, .. } => ir.block(blk_id).is_some_and(|blk| {
                    blk.preds.iter().zip(ir.operands_of(args)).any(|(p, &v)| {
                        !deleted_blocks.contains(&p.block)
                            && !deleted_edges.contains(&(p.block, edge_key(p.edge)))
                            && reached.contains(&v)
                    })
                }),
                _ => false,
            };
            if touches {
                reached.insert(dst);
                added = true;
            }
        }
        if !added {
            break;
        }
    }
    reached
}

/// Computes the set of all sentinel values (`COROUTINE_SUSPENDED` loads plus `CheckCast` and
/// loop-carried `Phi` aliases) in `ir`.
#[must_use]
pub(crate) fn compute_sentinel_vals(
    ir: &MethodIr,
    program: &Program<'_>,
    runtime: &RuntimeMap,
) -> BTreeSet<ValueId> {
    let mut seeds = BTreeSet::new();
    if !charge_work(ir_pass_cost(ir)) {
        return seeds;
    }
    for inst in &ir.insts {
        if is_sentinel_op(&inst.op, program, runtime) {
            if let Some(dst) = inst.op.dst() {
                seeds.insert(dst);
            }
        }
    }
    compute_value_aliases(ir, &seeds, &BTreeSet::new(), &BTreeSet::new())
}

/// Returns whether `v` equals `target` modulo `Op::CheckCast` and `Op::Phi` loops.
#[must_use]
pub(crate) fn is_val_alias(ir: &MethodIr, v: ValueId, target: ValueId) -> bool {
    if v == target || unwrap_cast(ir, v) == target {
        return true;
    }
    alias_set_of(ir, target).contains(&v)
}

/// Returns whether `v` (after unwrapping casts and loop-carried phis) is defined by a
/// `COROUTINE_SUSPENDED` load (`getCOROUTINE_SUSPENDED()` call or `sget` of
/// `CoroutineSingletons.COROUTINE_SUSPENDED`).
#[must_use]
pub(crate) fn is_sentinel_val(
    ir: &MethodIr,
    v: ValueId,
    program: &Program<'_>,
    runtime: &RuntimeMap,
) -> bool {
    let base = unwrap_cast(ir, v);
    if let Some(op) = def_op_any(ir, base) {
        if is_sentinel_op(op, program, runtime) {
            return true;
        }
        if !matches!(op, Op::Phi { .. }) {
            return false;
        }
    }
    sentinel_set_of(ir, program, runtime).contains(&v)
}

/// Checks whether `m` (or its resolved declaration via `program.resolve_method`) plays `role`.
///
/// Necessary for inherited Kotlin stdlib facade statics like `IntrinsicsKt.getCOROUTINE_SUSPENDED`
/// (which DEX references on `IntrinsicsKt`, while `RuntimeMap` resolves the defining method on
/// superclass `IntrinsicsKt__IntrinsicsKt`!).
#[must_use]
pub(crate) fn is_role_method(
    program: &Program<'_>,
    runtime: &RuntimeMap,
    m: MethodId,
    role: RuntimeRole,
) -> bool {
    if runtime.is(m, role) {
        return true;
    }
    let resolved = match program.resolve_method(m, InvokeKind::Static) {
        dexrs_model::Resolution::Defined { class, def }
        | dexrs_model::Resolution::DefinedInSuper {
            found: class, def, ..
        } => program
            .get_class_by_id(class)
            .and_then(|c| c.methods.get(def))
            .map(|md| md.id),
        _ => None,
    };
    resolved.is_some_and(|rm| runtime.is(rm, role))
}

/// Checks whether `f` (or its resolved field declaration) is `CoroutineSingletons.COROUTINE_SUSPENDED`.
#[must_use]
pub(crate) fn is_suspended_field(program: &Program<'_>, runtime: &RuntimeMap, f: FieldId) -> bool {
    let Some(want) = runtime.coroutine_suspended_field() else {
        return false;
    };
    if f == want {
        return true;
    }
    match program.resolve_field(f) {
        dexrs_model::Resolution::Defined { class, def }
        | dexrs_model::Resolution::DefinedInSuper {
            found: class, def, ..
        } => program
            .get_class_by_id(class)
            .and_then(|c| c.fields.get(def))
            .is_some_and(|fd| fd.id == want),
        _ => false,
    }
}

/// Returns whether `op` loads `COROUTINE_SUSPENDED`.
#[must_use]
pub(crate) fn is_sentinel_op(op: &Op, program: &Program<'_>, runtime: &RuntimeMap) -> bool {
    match *op {
        Op::Invoke {
            kind: InvokeKind::Static,
            target: InvokeTarget::Method(m),
            ..
        } => is_role_method(program, runtime, m, RuntimeRole::GetCoroutineSuspended),
        Op::StaticGet {
            field: FieldTarget::Field(f),
            ..
        } => is_suspended_field(program, runtime, f),
        _ => false,
    }
}

/// If `inst` is a call to `ResultKt.throwOnFailure(arg)`, returns `Some(arg)`.
#[must_use]
pub(crate) fn throw_on_failure_arg(
    ir: &MethodIr,
    inst: &Inst,
    program: &Program<'_>,
    runtime: &RuntimeMap,
) -> Option<ValueId> {
    let Op::Invoke {
        kind: InvokeKind::Static,
        target: InvokeTarget::Method(m),
        args,
        ..
    } = inst.op
    else {
        return None;
    };
    if !is_role_method(program, runtime, m, RuntimeRole::ThrowOnFailure) {
        return None;
    }
    ir.operands_of(args).first().copied()
}

/// If `inst` is a call to `SpillingKt.nullOutSpilledVariable(arg)`, returns `Some((dst, arg))`.
#[must_use]
pub(crate) fn null_out_spill_call(
    ir: &MethodIr,
    inst: &Inst,
    program: &Program<'_>,
    runtime: &RuntimeMap,
) -> Option<(Option<ValueId>, ValueId)> {
    let Op::Invoke {
        kind: InvokeKind::Static,
        target: InvokeTarget::Method(m),
        args,
        dst,
        ..
    } = inst.op
    else {
        return None;
    };
    if !is_role_method(program, runtime, m, RuntimeRole::NullOutSpilledVariable) {
        return None;
    }
    let arg = ir.operands_of(args).first().copied()?;
    Some((dst, arg))
}

/// Follows empty `Goto` blocks (blocks with only `Const` / `Phi` instructions and `Terminator::Goto`),
/// returning the destination block. Bounded and cycle-safe.
#[must_use]
pub(crate) fn follow_empty_gotos(ir: &MethodIr, mut b: BlockId) -> BlockId {
    let mut visited = BTreeSet::new();
    for _ in 0..MAX_CHAIN_STEPS {
        if !visited.insert(b) {
            break;
        }
        let Some(blk) = ir.block(b) else { break };
        if !blk.catches.is_empty() {
            break;
        }
        let Terminator::Goto(next) = blk.term else {
            break;
        };
        let empty = blk.insts.iter().all(|&ii| {
            ir.inst(ii)
                .is_some_and(|i| matches!(i.op, Op::Const { .. } | Op::Phi { .. }))
        });
        if !empty {
            break;
        }
        b = next;
    }
    b
}

/// A canonicalised dispatch (`Switch` or folded `If`-chain) over one integer-valued key.
#[derive(Clone, Debug)]
pub(crate) struct DispatchSwitch {
    /// Map from case constant `k` to its target block.
    pub cases: BTreeMap<i32, BlockId>,
    /// The default target block.
    pub default: BlockId,
    /// Blocks in `ir_of` that form the switch or if-chain (first element is `start_block`).
    pub chain_blocks: Vec<BlockId>,
    /// Per chain block, every outgoing edge `(block, edge, target, matching_key_or_none)` where
    /// `Some(k)` means this edge is taken ONLY for key `k`, `None` means it is the default or
    /// continues the chain.
    edges: Vec<DispatchEdge>,
}

#[derive(Clone, Copy, Debug)]
struct DispatchEdge {
    from: BlockId,
    edge: EdgeKind,
    to: BlockId,
    /// `Some(k)` if this edge directly dispatches key `k`, `None` if it is a chain-continuation
    /// or default edge.
    direct_key: Option<i32>,
    /// Whether `to` is another block in `chain_blocks`.
    continues_chain: bool,
}

/// Total-order key for [`EdgeKind`] (which implements `Eq + Hash` but not `Ord`) so sets and maps
/// stay deterministic in `BTreeSet` / `BTreeMap`.
#[must_use]
pub(crate) const fn edge_key(edge: EdgeKind) -> (u8, i64) {
    match edge {
        EdgeKind::Fallthrough => (0, 0),
        EdgeKind::Jump => (1, 0),
        EdgeKind::IfTrue => (2, 0),
        EdgeKind::IfFalse => (3, 0),
        EdgeKind::Switch(k) => (4, k as i64),
        EdgeKind::SwitchDefault => (5, 0),
        EdgeKind::Catch(None) => (6, -1),
        EdgeKind::Catch(Some(t)) => (6, t.0 as i64),
    }
}

impl DispatchSwitch {
    /// Returns the `ir_of` edges to delete so that ONLY `keep_key` (typically `0`) remains
    /// reachable from `chain_blocks[0]`.
    #[must_use]
    pub(crate) fn deleted_edges_keeping(&self, keep_key: i32) -> Vec<(BlockId, EdgeKind)> {
        // Find the chain path from chain_blocks[0] to `keep_key`'s target.
        let mut active_chain: BTreeSet<BlockId> = BTreeSet::new();
        let mut keep_edges: BTreeSet<(BlockId, (u8, i64))> = BTreeSet::new();
        let Some(&first) = self.chain_blocks.first() else {
            return Vec::new();
        };
        // Walk from `first`: at each chain block, if an edge has `direct_key == Some(keep_key)`,
        // keep that edge and stop; otherwise follow the `continues_chain` edge (which handles
        // keys other than the one tested at this block).
        let mut cur = first;
        for _ in 0..MAX_CHAIN_STEPS {
            if !active_chain.insert(cur) {
                break;
            }
            if let Some(e) = self
                .edges
                .iter()
                .find(|e| e.from == cur && e.direct_key == Some(keep_key))
            {
                keep_edges.insert((e.from, edge_key(e.edge)));
                break;
            }
            if let Some(e) = self
                .edges
                .iter()
                .find(|e| e.from == cur && e.continues_chain)
            {
                keep_edges.insert((e.from, edge_key(e.edge)));
                cur = e.to;
            } else {
                break;
            }
        }
        // Delete every edge leaving an `active_chain` block that is NOT in `keep_edges`.
        // (Blocks later in `chain_blocks` after `keep_key` was taken become unreachable
        // automatically, so their edges do not need to be in `deleted_edges`.)
        self.edges
            .iter()
            .filter(|e| {
                active_chain.contains(&e.from) && !keep_edges.contains(&(e.from, edge_key(e.edge)))
            })
            .map(|e| (e.from, e.edge))
            .collect()
    }

    /// Returns all arm targets: `(Some(key), target)` for each case and `(None, default)`.
    #[must_use]
    pub(crate) fn arms(&self) -> Vec<(Option<i32>, BlockId)> {
        let mut out: Vec<(Option<i32>, BlockId)> =
            self.cases.iter().map(|(&k, &b)| (Some(k), b)).collect();
        out.push((None, self.default));
        out
    }
}

/// Extracts a `Switch` or `If`-chain dispatch on `key_val` starting at `start_block`.
///
/// Subsequent blocks in an `If`-chain may only hold `Op::Const` instructions (and no catches).
#[must_use]
pub(crate) fn extract_dispatch_switch(
    ir: &MethodIr,
    start_block: BlockId,
    key_val: ValueId,
) -> Option<DispatchSwitch> {
    let blk = ir.block(start_block)?;
    match blk.term {
        Terminator::Switch {
            key,
            table,
            default,
        } if key == key_val => {
            let sw = ir.switch_table(table)?;
            let mut cases = BTreeMap::new();
            let mut edges = Vec::with_capacity(sw.cases.len() + 1);
            for c in &sw.cases {
                cases.insert(c.key, c.target);
                edges.push(DispatchEdge {
                    from: start_block,
                    edge: EdgeKind::Switch(c.key),
                    to: c.target,
                    direct_key: Some(c.key),
                    continues_chain: false,
                });
            }
            edges.push(DispatchEdge {
                from: start_block,
                edge: EdgeKind::SwitchDefault,
                to: default,
                direct_key: None,
                continues_chain: false,
            });
            Some(DispatchSwitch {
                cases,
                default,
                chain_blocks: vec![start_block],
                edges,
            })
        }
        Terminator::If { .. } => extract_if_chain_dispatch(ir, start_block, key_val),
        _ => None,
    }
}

/// Decodes an `If` terminator comparing `key_val` for equality/inequality against an `i32`
/// constant `k`, returning `(k, eq_target, eq_edge, ne_target, ne_edge)`.
fn match_key_eq_if(
    ir: &MethodIr,
    term: Terminator,
    key_val: ValueId,
) -> Option<(i32, BlockId, EdgeKind, BlockId, EdgeKind)> {
    let Terminator::If {
        cond,
        lhs,
        rhs,
        then_,
        else_,
    } = term
    else {
        return None;
    };
    let k = match rhs {
        None if lhs == key_val => 0,
        Some(r) if lhs == key_val => const_i32(ir, r)?,
        Some(r) if r == key_val => const_i32(ir, lhs)?,
        _ => return None,
    };
    match cond {
        Cond::Eq => Some((k, then_, EdgeKind::IfTrue, else_, EdgeKind::IfFalse)),
        Cond::Ne => Some((k, else_, EdgeKind::IfFalse, then_, EdgeKind::IfTrue)),
        _ => None,
    }
}

fn is_const_only_block(ir: &MethodIr, b: BlockId) -> bool {
    let Some(blk) = ir.block(b) else {
        return false;
    };
    if !blk.catches.is_empty() {
        return false;
    }
    blk.insts.iter().all(|&ii| {
        ir.inst(ii)
            .is_some_and(|i| matches!(i.op, Op::Const { .. }))
    })
}

fn extract_if_chain_dispatch(
    ir: &MethodIr,
    start_block: BlockId,
    key_val: ValueId,
) -> Option<DispatchSwitch> {
    let mut cases: BTreeMap<i32, BlockId> = BTreeMap::new();
    let mut chain_blocks = Vec::new();
    let mut edges = Vec::new();
    let mut visited = BTreeSet::new();
    let mut cur = start_block;

    for step in 0..MAX_CHAIN_STEPS {
        if !visited.insert(cur) {
            return None;
        }
        let blk = ir.block(cur)?;
        let Some((k, eq_target, eq_edge, ne_target, ne_edge)) =
            match_key_eq_if(ir, blk.term, key_val)
        else {
            if step == 0 {
                return None;
            }
            // Reached the default block of the chain.
            return Some(DispatchSwitch {
                cases,
                default: cur,
                chain_blocks,
                edges,
            });
        };
        if cases.contains_key(&k) {
            return None;
        }
        chain_blocks.push(cur);
        cases.insert(k, eq_target);
        edges.push(DispatchEdge {
            from: cur,
            edge: eq_edge,
            to: eq_target,
            direct_key: Some(k),
            continues_chain: false,
        });

        // Does `ne_target` continue the if-chain (const-only block comparing `key_val`),
        // or is it the default target?
        let continues = !visited.contains(&ne_target)
            && is_const_only_block(ir, ne_target)
            && ir
                .block(ne_target)
                .is_some_and(|nb| match_key_eq_if(ir, nb.term, key_val).is_some());
        edges.push(DispatchEdge {
            from: cur,
            edge: ne_edge,
            to: ne_target,
            direct_key: None,
            continues_chain: continues,
        });
        if continues {
            cur = ne_target;
        } else {
            return Some(DispatchSwitch {
                cases,
                default: ne_target,
                chain_blocks,
                edges,
            });
        }
    }
    None
}

/// Verifies that starting from `start`, control reaches a `Throw` of
/// `IllegalStateException("call to 'resume' before 'invoke' with coroutine")` (directly or via an
/// R8 outline helper in `facts.resume_before_invoke_outlines()`), with no other observable side
/// effects along the way.
#[must_use]
pub(crate) fn is_rbi_default_block(
    ir: &MethodIr,
    start: BlockId,
    program: &Program<'_>,
    facts: &ProgramFacts,
) -> bool {
    let s = program.symbols();
    let ise_ty = s.lookup_type("Ljava/lang/IllegalStateException;");
    let rbi_str = s.lookup_string(RESUME_BEFORE_INVOKE);
    let outlines = facts.resume_before_invoke_outlines();

    let mut cur = start;
    let mut visited = BTreeSet::new();
    let mut created_ise: BTreeSet<ValueId> = BTreeSet::new();
    let mut rbi_vals: BTreeSet<ValueId> = BTreeSet::new();
    let mut inited_ise: BTreeSet<ValueId> = BTreeSet::new();
    let mut called_rbi_outline = false;

    for _ in 0..16 {
        if !visited.insert(cur) {
            return false;
        }
        let Some(blk) = ir.block(cur) else {
            return false;
        };
        for &ii in &blk.insts {
            let Some(inst) = ir.inst(ii) else {
                return false;
            };
            match inst.op {
                Op::Const {
                    dst,
                    value: ConstValue::String(sid),
                } => {
                    if Some(sid) == rbi_str {
                        rbi_vals.insert(dst);
                    }
                }
                Op::Const { .. } | Op::Phi { .. } => {}
                Op::NewInstance { dst, ty } if Some(ty) == ise_ty => {
                    created_ise.insert(dst);
                }
                Op::Invoke {
                    kind: InvokeKind::Direct,
                    target: InvokeTarget::Method(m),
                    args,
                    dst: None,
                    ..
                } if Some(s.method(m).class) == ise_ty
                    && shape::name(program, m) == "<init>"
                    && shape::proto_desc(program, m) == "(Ljava/lang/String;)V" =>
                {
                    let ops = ir.operands_of(args);
                    let (Some(&recv), Some(&msg)) = (ops.first(), ops.get(1)) else {
                        return false;
                    };
                    let msg_is_rbi = rbi_vals.contains(&msg)
                        || matches!(
                            shape::def_op(ir, msg),
                            Some(Op::Const { value: ConstValue::String(sid), .. }) if Some(*sid) == rbi_str
                        );
                    if created_ise.contains(&recv) && msg_is_rbi {
                        inited_ise.insert(recv);
                    } else {
                        return false;
                    }
                }
                Op::Invoke {
                    kind: InvokeKind::Static,
                    target: InvokeTarget::Method(m),
                    dst,
                    ..
                } if outlines.contains(&m) => {
                    called_rbi_outline = true;
                    if let Some(d) = dst {
                        inited_ise.insert(d);
                    }
                }
                _ => return false,
            }
        }
        match blk.term {
            Terminator::Throw(v) => return inited_ise.contains(&v) || called_rbi_outline,
            Terminator::Goto(next) => cur = next,
            Terminator::Return(_) if called_rbi_outline => return true,
            _ => return false,
        }
    }
    false
}

/// Decoded `@DebugMetadata` annotation elements on a coroutine state-machine class
/// (`docs/KOTLIN.md` §2.4, §4.2).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct DebugMetaInfo {
    /// Spilled local variable names (`n` element), parallel with [`spills`](Self::spills).
    pub names: Vec<String>,
    /// Spill field names (`s` element), parallel with [`names`](Self::names).
    pub spills: Vec<String>,
    /// Original method name (`m` element).
    pub method_name: Option<String>,
    /// Original class name (`c` element).
    pub class_name: Option<String>,
}

impl DebugMetaInfo {
    /// Maps each spill field name (`s[i]`) to its first non-empty local name (`n[i]`).
    #[must_use]
    pub(crate) fn field_to_local_name(&self) -> BTreeMap<&str, &str> {
        let mut map = BTreeMap::new();
        for (field, name) in self.spills.iter().zip(&self.names) {
            if !field.is_empty() && !name.is_empty() {
                map.entry(field.as_str()).or_insert(name.as_str());
            }
        }
        map
    }
}

/// Reads `@DebugMetadata` from `class_id`, if present (`docs/KOTLIN.md` §2.2, §4.2).
#[must_use]
pub(crate) fn read_debug_metadata(
    program: &Program<'_>,
    class_id: ClassId,
    runtime: &RuntimeMap,
) -> Option<DebugMetaInfo> {
    let def = program.get_class_by_id(class_id)?;
    let dex = program.get_dex(def.dex)?;
    let item = dex.class_def(def.def_idx).ok()?;
    let dir = dex.annotations_directory(&item).ok()??;
    let set = dir.class_annotations().ok()??;

    let dm_descs: Vec<&str> = runtime
        .types(RuntimeRole::DebugMetadata)
        .into_iter()
        .map(|t| program.symbols().type_desc(t))
        .chain(std::iter::once(
            "Lkotlin/coroutines/jvm/internal/DebugMetadata;",
        ))
        .collect();

    let mut found = None;
    for desc in dm_descs {
        if let Ok(Some(ann)) = set.find(dex, desc) {
            found = Some(ann);
            break;
        }
    }
    let ann = found?;

    let mut info = DebugMetaInfo::default();
    let mut string_arrays: Vec<Vec<String>> = Vec::new();
    let mut saw_named = false;

    for el in ann.annotation.elements() {
        let Ok(el) = el else { continue };
        let Ok(el_name) = dex.string(el.name) else {
            continue;
        };
        let el_name_str = el_name.to_string();
        match el_name_str.as_str() {
            "n" => {
                if let Some(arr) = decode_string_array(dex, &el.value) {
                    info.names = arr;
                    saw_named = true;
                }
            }
            "s" => {
                if let Some(arr) = decode_string_array(dex, &el.value) {
                    info.spills = arr;
                    saw_named = true;
                }
            }
            "m" => {
                if let Some(s) = decode_string(dex, &el.value) {
                    info.method_name = Some(s);
                    saw_named = true;
                }
            }
            "c" => {
                if let Some(s) = decode_string(dex, &el.value) {
                    info.class_name = Some(s);
                    saw_named = true;
                }
            }
            _ => {
                if let Some(arr) = decode_string_array(dex, &el.value) {
                    string_arrays.push(arr);
                }
            }
        }
    }
    // If element names were obfuscated by R8 (no `n`/`s` found by name), recover the two
    // equal-length string arrays if one holds field-like entries (`L$0`, `I$0`, ...).
    if !saw_named && string_arrays.len() == 2 {
        let a = string_arrays.remove(0);
        let b = string_arrays.remove(0);
        if a.len() == b.len() && !a.is_empty() {
            let a_is_spill = a.iter().all(|x| x.contains('$'));
            let b_is_spill = b.iter().all(|x| x.contains('$'));
            if a_is_spill && !b_is_spill {
                info.spills = a;
                info.names = b;
            } else if b_is_spill && !a_is_spill {
                info.names = a;
                info.spills = b;
            }
        }
    }
    Some(info)
}

fn decode_string(dex: &dexrs_format::Dex<'_>, val: &EncodedValue<'_>) -> Option<String> {
    if let EncodedValue::String(idx) = val {
        let s = dex.string(*idx).ok()?;
        Some(s.to_string())
    } else {
        None
    }
}

fn decode_string_array(dex: &dexrs_format::Dex<'_>, val: &EncodedValue<'_>) -> Option<Vec<String>> {
    let EncodedValue::Array(arr) = val else {
        return None;
    };
    if arr.len() > 256 {
        return None;
    }
    let mut out = Vec::with_capacity(arr.len() as usize);
    for item in arr {
        let item = item.ok()?;
        out.push(decode_string(dex, &item)?);
    }
    Some(out)
}

/// Checks whether `ty` is one of the integer-like types that R8 can use for `$r8$classId` or
/// narrowed `label` fields (`I`, `S`, `C`, `B`, `Z`).
#[must_use]
pub(crate) fn is_label_or_id_field_type(program: &Program<'_>, field: FieldId) -> bool {
    let fty = program.symbols().field(field).ty;
    matches!(
        program.symbols().type_desc(fty),
        "I" | "S" | "C" | "B" | "Z"
    )
}

/// Checks whether `ty` is a class-id field type (`I`, `S`, `C`, `B`).
#[must_use]
pub(crate) fn is_class_id_field_type(program: &Program<'_>, field: FieldId) -> bool {
    let fty = program.symbols().field(field).ty;
    matches!(program.symbols().type_desc(fty), "I" | "S" | "C" | "B")
}

/// Finds the `invokeSuspend(Object)Object` method on a state-machine class `class`, skipping
/// `Function1.invoke(Object)Object` bridge/interface methods (which share the `(Object)Object`
/// signature on 0-argument `SuspendLambda` subclasses!).
#[must_use]
pub(crate) fn find_invoke_suspend(program: &Program<'_>, class: ClassId) -> Option<MethodId> {
    let def = program.get_class_by_id(class)?;
    let obj = program.object_type();
    // Collect method names declared by implemented interfaces (e.g. `Function1.invoke` or its
    // R8-renamed equivalent `b0.e(Object)Object`) so we never pick `invoke` over `invokeSuspend`.
    let mut iface_unary_names: BTreeSet<&str> = BTreeSet::new();
    for &iface_ty in def.interfaces.iter() {
        if let Some(ic) = program.class(iface_ty) {
            for im in &ic.methods {
                if !im.access.is_static()
                    && shape::signature(program, im.id)
                        .is_some_and(|(ps, r)| ps == [obj] && r == obj)
                {
                    iface_unary_names.insert(shape::name(program, im.id));
                }
            }
        } else if program
            .symbols()
            .type_desc(iface_ty)
            .starts_with("Lkotlin/jvm/functions/Function")
        {
            iface_unary_names.insert("invoke");
        }
    }

    let cands: Vec<MethodId> = def
        .methods
        .iter()
        .filter(|m| {
            !m.access.is_static()
                && !m.access.is_abstract()
                && !m.access.is_bridge()
                && m.code.is_some()
                && shape::signature(program, m.id).is_some_and(|(ps, r)| ps == [obj] && r == obj)
        })
        .map(|m| m.id)
        .collect();

    // Prefer a method explicitly named `invokeSuspend`.
    if let Some(&m) = cands
        .iter()
        .find(|&&m| shape::name(program, m) == "invokeSuspend")
    {
        return Some(m);
    }
    // Otherwise prefer the candidate whose name is NOT an interface method (e.g. `Function1.invoke`).
    if let Some(&m) = cands
        .iter()
        .find(|&&m| !iface_unary_names.contains(shape::name(program, m)))
    {
        return Some(m);
    }
    cands.first().copied()
}

/// If `m` is declared on a `k = 4` `MultiFileClassFacade`, finds the matching `KmFunction` in
/// one of its `k = 5` `MultiFileClassPart` classes in `program` (returning `(part_class_id, km_fn)`).
#[must_use]
pub(crate) fn find_multifile_part_function<'a>(
    program: &Program<'_>,
    kp: &'a crate::plan::KotlinProgram,
    m: MethodId,
) -> Option<(ClassId, &'a crate::km::KmFunction)> {
    let (c_def, _) = shape::method_def(program, m)?;
    let meta = kp.metadata(c_def.id)?;
    let crate::metadata::KotlinMetadata::MultiFileClassFacade(parts) = &meta.metadata else {
        return None;
    };
    let mname = shape::name(program, m);
    let mdesc = shape::proto_desc(program, m);
    let s = program.symbols();
    for part_name in parts {
        let desc = crate::class_descriptor(part_name);
        let Some(pt) = s.lookup_type(&desc) else {
            continue;
        };
        let Some(pcid) = program.class_id(pt) else {
            continue;
        };
        let Some(pmeta) = kp.metadata(pcid) else {
            continue;
        };
        if let crate::metadata::KotlinMetadata::MultiFileClassPart { package, .. } = &pmeta.metadata
        {
            if let Some(kf) = package.functions.iter().find(|f| {
                f.signature
                    .as_ref()
                    .is_some_and(|sig| sig.name == mname && sig.descriptor == mdesc)
            }) {
                return Some((pcid, kf));
            }
            // Value-class mangled suspend function (e.g. `delay-VtjQ1oo`): `f.name` is `"delay"`,
            // JVM name is `"delay-<hash>"`, and `f.signature` may be absent or stale under R8.
            if let Some(prefix) = mname.split_once('-').map(|(p, _)| p) {
                if let Some((ps, ret)) = shape::signature(program, m) {
                    let cont_last = ps.last().is_some_and(|&t| {
                        kp.runtime().role_of_type(t) == Some(RuntimeRole::Continuation)
                    });
                    if ret == program.object_type() && cont_last {
                        let has_conflicting_non_suspend = package.functions.iter().any(|f| {
                            !f.flags.is_suspend()
                                && f.name == prefix
                                && km_expected_jvm_params(f) == ps.len()
                                && km_last_param_could_be_continuation(f)
                        });
                        if !has_conflicting_non_suspend {
                            if let Some(kf) = package.functions.iter().find(|f| {
                                f.flags.is_suspend()
                                    && f.name == prefix
                                    && km_expected_jvm_params(f) == ps.len()
                            }) {
                                return Some((pcid, kf));
                            }
                        }
                    }
                }
            }
        }
    }
    None
}

/// Number of JVM parameters (excluding dispatch `this`) for a `KmFunction`.
fn km_expected_jvm_params(f: &crate::km::KmFunction) -> usize {
    f.context_parameters.len()
        + usize::from(f.receiver_parameter_type.is_some())
        + f.value_parameters.len()
        + usize::from(f.flags.is_suspend())
}

/// Whether a non-suspend `KmFunction`'s last JVM parameter could accept a `Continuation`.
fn km_last_param_could_be_continuation(f: &crate::km::KmFunction) -> bool {
    let last_ty = f
        .value_parameters
        .last()
        .map(|vp| &vp.type_)
        .or(f.receiver_parameter_type.as_ref())
        .or_else(|| f.context_parameters.last().map(|cp| &cp.type_));
    let Some(ty) = last_ty else {
        return false;
    };
    match &ty.classifier {
        crate::km::KmClassifier::Class(name) => {
            name == "kotlin/coroutines/Continuation" || name == "kotlin/Any"
        }
        crate::km::KmClassifier::TypeParameter(_) | crate::km::KmClassifier::TypeAlias(_) => true,
    }
}

/// Fallback for R8-obfuscated classes/facades with stale `@Metadata` `d2` (e.g. `SequenceScope`
/// `La70/l;->c(Object, Lq30/f;)Object`) and value-class mangled suspend methods (`foo-hash`):
/// returns `true` when `m` has `(..., Continuation)Object` and `def`'s Kotlin metadata has a
/// matching unbound `suspend` `KmFunction` (with no ambiguous non-suspend `KmFunction` of the
/// same arity taking a `Continuation`).
fn matches_unbound_suspend_km(
    program: &Program<'_>,
    kp: &crate::plan::KotlinProgram,
    def: &dexrs_model::ClassDef,
    mdef: &dexrs_model::MethodDef,
    m: MethodId,
) -> bool {
    if kp.decl_of_method(m).is_some() {
        return false;
    }
    let mname = shape::name(program, m);
    if mname == "<init>"
        || mname == "<clinit>"
        || mdef.access.is_synthetic()
        || mdef.access.is_bridge()
    {
        return false;
    }
    let Some((ps, ret)) = shape::signature(program, m) else {
        return false;
    };
    if ret != program.object_type() {
        return false;
    }
    if ps
        .last()
        .is_none_or(|&t| kp.runtime().role_of_type(t) != Some(RuntimeRole::Continuation))
    {
        return false;
    }
    let Some(meta) = kp.metadata(def.id) else {
        return false;
    };
    let km_fns: &[crate::km::KmFunction] = match &meta.metadata {
        crate::metadata::KotlinMetadata::Class(kc) if !mdef.access.is_static() => &kc.functions,
        crate::metadata::KotlinMetadata::FileFacade(pkg)
        | crate::metadata::KotlinMetadata::MultiFileClassPart { package: pkg, .. }
            if mdef.access.is_static() =>
        {
            &pkg.functions
        }
        _ => return false,
    };
    if km_fns.is_empty() {
        return false;
    }
    // Value-class mangled name (`foo-<hash>`): match by unmangled `f.name` + arity,
    // guarding against any conflicting non-suspend overload with the same unmangled name.
    if let Some((prefix, _)) = mname.split_once('-') {
        let has_conflicting_non_suspend = km_fns.iter().any(|f| {
            !f.flags.is_suspend()
                && f.name == prefix
                && km_expected_jvm_params(f) == ps.len()
                && km_last_param_could_be_continuation(f)
        });
        if !has_conflicting_non_suspend
            && km_fns.iter().any(|f| {
                f.flags.is_suspend() && f.name == prefix && km_expected_jvm_params(f) == ps.len()
            })
        {
            return true;
        }
    }
    // Collect `KmFunction` indices already bound to some DEX method of `def`.
    let mut bound: BTreeSet<u32> = BTreeSet::new();
    for om in &def.methods {
        if let Some(decl) = kp.decl_of_method(om.id) {
            if decl.class == def.id {
                if let crate::plan::MemberDeclKind::Function(idx) = decl.kind {
                    bound.insert(idx);
                }
            }
        }
    }
    let has_unbound_suspend = km_fns.iter().enumerate().any(|(idx, f)| {
        f.flags.is_suspend()
            && !bound.contains(&(idx as u32))
            && km_expected_jvm_params(f) == ps.len()
    });
    if !has_unbound_suspend {
        return false;
    }
    let has_conflicting_non_suspend = km_fns.iter().any(|f| {
        !f.flags.is_suspend()
            && km_expected_jvm_params(f) == ps.len()
            && km_last_param_could_be_continuation(f)
    });
    !has_conflicting_non_suspend
}

/// Direct (non-override) `suspend` check on `m`'s own declaring class/facade metadata.
fn is_suspend_function_direct(
    program: &Program<'_>,
    kp: &crate::plan::KotlinProgram,
    m: MethodId,
) -> bool {
    if kp
        .decl_of_method(m)
        .and_then(|d| kp.index().function(d))
        .is_some_and(|f| f.flags.is_suspend())
    {
        return true;
    }
    if find_multifile_part_function(program, kp, m).is_some_and(|(_, f)| f.flags.is_suspend()) {
        return true;
    }
    if let Some((def, mdef)) = shape::method_def(program, m) {
        if matches_unbound_suspend_km(program, kp, def, mdef, m) {
            return true;
        }
    }
    false
}

/// If `m` is a static interface-default suspend helper on a companion class (`Iface$-CC` or
/// `Iface$DefaultImpls`, e.g. `NestedScrollConnection$-CC.$default$onPostFling-RZ2iAVY` or
/// `onPostFling-RZ2iAVY$suspendImpl`), returns the corresponding instance `suspend` method on
/// `Iface` (`ps[0]`).
#[must_use]
pub(crate) fn find_interface_default_suspend_target(
    program: &Program<'_>,
    kp: &crate::plan::KotlinProgram,
    m: MethodId,
) -> Option<MethodId> {
    let (def, mdef) = shape::method_def(program, m)?;
    if !mdef.access.is_static() {
        return None;
    }
    let (ps, ret) = shape::signature(program, m)?;
    let obj = program.object_type();
    if ret != obj || ps.len() < 2 {
        return None;
    }
    let last = *ps.last()?;
    if kp.runtime().role_of_type(last) != Some(RuntimeRole::Continuation)
        && !kp.runtime().machine_bases().contains(&last)
    {
        return None;
    }
    let iface_ty = *ps.first()?;
    if iface_ty == def.ty {
        return None;
    }
    let mname = shape::name(program, m);
    let cls_desc = program.symbols().type_desc(def.ty);
    let stripped = mname.strip_prefix("$default$").unwrap_or(mname);
    let base_name = stripped.strip_suffix("$suspendImpl").unwrap_or(stripped);
    let name_marked = base_name != mname;
    let is_companion_holder = cls_desc.ends_with("$-CC;") || cls_desc.ends_with("$DefaultImpls;");
    if !name_marked && !is_companion_holder {
        return None;
    }
    let iface_def = program.class(iface_ty)?;
    let tail = ps.get(1..)?;
    iface_def.methods.iter().find_map(|om| {
        (!om.access.is_static()
            && shape::name(program, om.id) == base_name
            && shape::signature(program, om.id)
                .is_some_and(|(ops, oret)| oret == obj && ops == tail)
            && is_suspend_function(program, kp, om.id))
        .then_some(om.id)
    })
}

/// Checks whether `m` is a `suspend` function in `program` (by own `KmFunction`, by `k = 4`
/// `MultiFileClassFacade` part metadata, by overriding a `suspend` function in a superclass or
/// interface in program or `--kotlin-lib`, by stale-`d2`/value-class-mangled metadata, by being a
/// `$suspendImpl` static companion, or by being a `$-CC`/`$DefaultImpls` default suspend helper).
#[must_use]
pub(crate) fn is_suspend_function(
    program: &Program<'_>,
    kp: &crate::plan::KotlinProgram,
    m: MethodId,
) -> bool {
    if is_suspend_function_direct(program, kp, m) {
        return true;
    }
    let Some((def, mdef)) = shape::method_def(program, m) else {
        return false;
    };
    let mname = shape::name(program, m);
    // Open/interface suspend function `$suspendImpl` static helper on the same class.
    if mdef.access.is_static() {
        if let Some(base_name) = mname.strip_suffix("$suspendImpl") {
            let sig_ok = shape::signature(program, m).is_some_and(|(ps, ret)| {
                ret == program.object_type() && ps.first() == Some(&def.ty)
            });
            if mdef.access.is_synthetic() || sig_ok {
                let matches_base = def.methods.iter().any(|other| {
                    !other.access.is_static()
                        && shape::name(program, other.id) == base_name
                        && is_suspend_function_direct(program, kp, other.id)
                });
                if matches_base {
                    return true;
                }
            }
        }
        if find_interface_default_suspend_target(program, kp, m).is_some() {
            return true;
        }
    }
    // Overriding a suspend function in a superclass or interface (e.g. anonymous `FlowCollector.emit`).
    if !mdef.access.is_static() {
        let mproto = program.symbols().method(m).proto;
        let mdesc = shape::proto_desc(program, m);
        let mut visited: BTreeSet<TypeId> = BTreeSet::new();
        let mut stack: Vec<TypeId> = def
            .superclass
            .into_iter()
            .chain(def.interfaces.iter().copied())
            .collect();
        let mut steps = 0usize;
        while let Some(sup_ty) = stack.pop() {
            steps += 1;
            if steps > 64 || !visited.insert(sup_ty) {
                continue;
            }
            if let Some(sup_def) = program.class(sup_ty) {
                for sm in &sup_def.methods {
                    if !sm.access.is_static()
                        && shape::name(program, sm.id) == mname
                        && program.symbols().method(sm.id).proto == mproto
                        && is_suspend_function_direct(program, kp, sm.id)
                    {
                        return true;
                    }
                }
                if let Some(s) = sup_def.superclass {
                    stack.push(s);
                }
                stack.extend(sup_def.interfaces.iter().copied());
            } else if let Some(lib_meta) = kp.library().metadata(sup_ty) {
                if let crate::metadata::KotlinMetadata::Class(kc) = &lib_meta.metadata {
                    if kc.functions.iter().any(|f| {
                        f.flags.is_suspend()
                            && f.signature
                                .as_ref()
                                .is_some_and(|sig| sig.name == mname && sig.descriptor == mdesc)
                    }) {
                        return true;
                    }
                    // Also follow library supertypes if listed in `kc.supertypes`.
                    for st in &kc.supertypes {
                        if let crate::km::KmClassifier::Class(cname) = &st.classifier {
                            let desc = crate::class_descriptor(cname);
                            if let Some(t) = program.symbols().lookup_type(&desc) {
                                stack.push(t);
                            }
                        }
                    }
                }
            }
        }
    }
    false
}

/// Checks whether a library (non-program) method `callee` is a `suspend` function by
/// `--kotlin-lib` metadata (including overrides in library superinterfaces).
#[must_use]
pub(crate) fn is_library_suspend_function(
    program: &Program<'_>,
    kp: &crate::plan::KotlinProgram,
    callee: MethodId,
) -> bool {
    if kp
        .library()
        .method(callee)
        .and_then(|d| kp.library().function(d))
        .is_some_and(|f| f.flags.is_suspend())
    {
        return true;
    }
    let sym = program.symbols().method(callee);
    let mname = shape::name(program, callee);
    let mdesc = shape::proto_desc(program, callee);
    let mut visited: BTreeSet<TypeId> = BTreeSet::new();
    let mut stack = vec![sym.class];
    let mut steps = 0usize;
    while let Some(ty) = stack.pop() {
        steps += 1;
        if steps > 32 || !visited.insert(ty) {
            continue;
        }
        if let Some(lib_meta) = kp.library().metadata(ty) {
            let fns = match &lib_meta.metadata {
                crate::metadata::KotlinMetadata::Class(kc) => {
                    for st in &kc.supertypes {
                        if let crate::km::KmClassifier::Class(cname) = &st.classifier {
                            let desc = crate::class_descriptor(cname);
                            if let Some(t) = program.symbols().lookup_type(&desc) {
                                stack.push(t);
                            }
                        }
                    }
                    kc.functions.as_slice()
                }
                crate::metadata::KotlinMetadata::FileFacade(p)
                | crate::metadata::KotlinMetadata::MultiFileClassPart { package: p, .. } => {
                    p.functions.as_slice()
                }
                _ => &[],
            };
            if fns.iter().any(|f| {
                f.flags.is_suspend()
                    && f.signature
                        .as_ref()
                        .is_some_and(|sig| sig.name == mname && sig.descriptor == mdesc)
            }) {
                return true;
            }
        }
    }
    false
}
