//! Working-copy CFG canonicalisation and shared IR/annotation helpers for coroutine inversion
//! (`docs/KOTLIN.md` §4.2).

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use dexrs_format::EncodedValue;
use dexrs_ir::{
    BinOp, BlockId, Cond, ConstValue, EdgeKind, FieldTarget, Inst, InvokeKind, InvokeTarget,
    MethodIr, Op, Terminator, ValueId,
};
use dexrs_model::{ClassId, FieldId, MethodId, Program, StringId, TypeId};

use crate::plan::{ProgramFacts, RuntimeMap, RuntimeRole, shape};

/// The fixed message of kotlinc's state-machine default throw.
pub(crate) const RESUME_BEFORE_INVOKE: &str = "call to 'resume' before 'invoke' with coroutine";

/// Maximum chain length when following empty `Goto` blocks or `If` dispatch chains.
const MAX_CHAIN_STEPS: usize = 256;

// ---------------------------------------------------------------------------
// Work meter: charges the whole-IR passes of one inversion (`docs/KOTLIN.md` §2.1)
// ---------------------------------------------------------------------------

/// Classification of a tiny R8 1-arg `IllegalStateException(String)` outline helper.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Rbi1ArgKind {
    /// `static void helper(String msg) { throw new IllegalStateException(msg); }`
    Throws,
    /// `static IllegalStateException helper(String msg) { return new IllegalStateException(msg); }`
    ReturnsIse,
}

/// The work of the active [`WorkScope`]: (units used, units allowed), and the per-scope
/// memo of alias sets keyed by (IR address, method, instruction count, seed).
struct WorkState {
    used: u64,
    limit: u64,
    active: bool,
    aliases: BTreeMap<(usize, MethodId, usize, ValueId), std::rc::Rc<BTreeSet<ValueId>>>,
    sentinels: BTreeMap<(usize, MethodId, usize), std::rc::Rc<BTreeSet<ValueId>>>,
    rbi_1arg: BTreeMap<(usize, MethodId), Option<Rbi1ArgKind>>,
}

thread_local! {
    static WORK: std::cell::RefCell<WorkState> = const {
        std::cell::RefCell::new(WorkState {
            used: 0,
            limit: 0,
            active: false,
            aliases: BTreeMap::new(),
            sentinels: BTreeMap::new(),
            rbi_1arg: BTreeMap::new(),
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
            w.rbi_1arg.clear();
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
                w.rbi_1arg.clear();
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

/// Maximum code units of a 1-arg R8 `IllegalStateException(String)` outline helper.
const MAX_RBI_1ARG_CODE_UNITS: usize = 16;

/// Returns whether `v` evaluates to `rbi_str` (either defined in `rbi_vals` in the default block,
/// or defined by `ConstValue::String(rbi_str)` in a dominating block before the dispatch switch,
/// tracing through `CheckCast` and constant-only `Phi` nodes).
fn is_rbi_string_val(
    ir: &MethodIr,
    v: ValueId,
    rbi_str: Option<StringId>,
    rbi_vals: &BTreeSet<ValueId>,
) -> bool {
    let Some(want) = rbi_str else {
        return false;
    };
    if rbi_vals.contains(&v) {
        return true;
    }
    let base = unwrap_cast(ir, v);
    if rbi_vals.contains(&base) {
        return true;
    }
    match def_op_any(ir, base) {
        Some(Op::Const {
            value: ConstValue::String(sid),
            ..
        }) => *sid == want,
        Some(Op::Phi { .. }) => {
            let mut seen = BTreeSet::new();
            let mut stack = vec![base];
            let mut saw_const = false;
            let mut steps = 0usize;
            while let Some(cur) = stack.pop() {
                steps += 1;
                if steps > 32 {
                    return false;
                }
                let u = unwrap_cast(ir, cur);
                if !seen.insert(u) {
                    continue;
                }
                if rbi_vals.contains(&u) {
                    saw_const = true;
                    continue;
                }
                match def_op_any(ir, u) {
                    Some(Op::Const {
                        value: ConstValue::String(sid),
                        ..
                    }) if *sid == want => {
                        saw_const = true;
                    }
                    Some(Op::Phi { args, .. }) => {
                        for &arg in ir.operands_of(*args) {
                            if arg != u {
                                stack.push(arg);
                            }
                        }
                    }
                    _ => return false,
                }
            }
            saw_const
        }
        _ => false,
    }
}

/// Checks whether `m` is a tiny R8 1-arg `IllegalStateException(String)` outline helper:
/// - `static void helper(String msg) { throw new IllegalStateException(msg); }` -> `Some(Throws)`
/// - `static IllegalStateException helper(String msg) { return new IllegalStateException(msg); }`
///   -> `Some(ReturnsIse)`
///
/// Decodes `m`'s raw DEX code (`<= 16` code units, zero try/catch, straight-line) directly
/// without lifting IR, memoised in the active [`WorkScope`].
fn classify_rbi_1arg_ise_helper(program: &Program<'_>, m: MethodId) -> Option<Rbi1ArgKind> {
    let key = (std::ptr::from_ref(program) as usize, m);
    if let Some(cached) = WORK.with(|w| {
        let w = w.borrow();
        if w.active {
            w.rbi_1arg.get(&key).copied()
        } else {
            None
        }
    }) {
        return cached;
    }
    let res = classify_rbi_1arg_ise_helper_uncached(program, m);
    WORK.with(|w| {
        let mut w = w.borrow_mut();
        if w.active {
            w.rbi_1arg.insert(key, res);
        }
    });
    res
}

fn classify_rbi_1arg_ise_helper_uncached(
    program: &Program<'_>,
    m: MethodId,
) -> Option<Rbi1ArgKind> {
    use dexrs_format::{MethodIdx, TypeIdx};
    use dexrs_insn::{Opcode as O, RefKind};

    #[derive(Clone, Copy, PartialEq, Eq)]
    enum RegRole {
        Msg,
        RawIse,
        InitedIse,
    }

    let (class, def) = shape::method_def(program, m)?;
    if !def.access.is_static() {
        return None;
    }
    let (ps, ret) = shape::signature(program, m)?;
    let s = program.symbols();
    let [p0_ty] = ps else {
        return None;
    };
    if !matches!(
        s.type_desc(*p0_ty),
        "Ljava/lang/String;" | "Ljava/lang/Object;"
    ) {
        return None;
    }
    let ret_is_void = s.type_desc(ret) == "V";
    let dex = program.get_dex(class.dex)?;
    let code = dex.code(def.code?).ok()?;
    if code.tries_size() != 0
        || code.ins_size != 1
        || code.insns.len() / 2 > MAX_RBI_1ARG_CODE_UNITS
    {
        return None;
    }
    let p0_reg = code.registers_size.checked_sub(1)?;

    let mut roles: BTreeMap<u16, RegRole> = BTreeMap::new();
    roles.insert(p0_reg, RegRole::Msg);
    let mut created_ise = false;
    let mut insns = dexrs_insn::real_insns(code.insns);

    while let Some(res) = insns.next() {
        let insn = res.ok()?;
        match insn.opcode() {
            O::Nop => {}
            O::MoveObject | O::MoveObjectFrom16 | O::MoveObject16 => {
                let dst = insn.va();
                let src = insn.vb();
                if let Some(&r) = roles.get(&src) {
                    roles.insert(dst, r);
                } else {
                    roles.remove(&dst);
                }
            }
            O::CheckCast => {
                let reg = insn.va();
                let Some((RefKind::Type, idx)) = insn.index() else {
                    return None;
                };
                if dex.type_desc(TypeIdx(idx)).ok()? == "Ljava/lang/String;"
                    && roles.get(&reg) == Some(&RegRole::Msg)
                {
                    // Casting `Object` msg param to `String` preserves `Msg`.
                } else {
                    return None;
                }
            }
            O::NewInstance => {
                if created_ise {
                    return None;
                }
                let Some((RefKind::Type, idx)) = insn.index() else {
                    return None;
                };
                if dex.type_desc(TypeIdx(idx)).ok()? != "Ljava/lang/IllegalStateException;" {
                    return None;
                }
                created_ise = true;
                roles.insert(insn.va(), RegRole::RawIse);
            }
            O::InvokeDirect | O::InvokeDirectRange => {
                let Some((RefKind::Method, idx)) = insn.index() else {
                    return None;
                };
                let m_item = dex.method(MethodIdx(idx)).ok()?;
                if dex.type_desc(m_item.class).ok()? != "Ljava/lang/IllegalStateException;" {
                    return None;
                }
                if dex.string(m_item.name).ok()? != "<init>" {
                    return None;
                }
                let proto = dex.proto(m_item.proto).ok()?;
                if dex.type_desc(proto.return_type).ok()? != "V" || proto.params.len() != 1 {
                    return None;
                }
                let param0_idx = proto.params.get(0)?;
                if dex.type_desc(param0_idx).ok()? != "Ljava/lang/String;" {
                    return None;
                }
                let mut args = insn.arg_regs();
                let recv = args.next()?;
                let msg = args.next()?;
                if args.next().is_some() {
                    return None;
                }
                if roles.get(&recv) != Some(&RegRole::RawIse)
                    || roles.get(&msg) != Some(&RegRole::Msg)
                {
                    return None;
                }
                // Single `NewInstance` guarantees every `RawIse` register aliases `recv`.
                for role in roles.values_mut() {
                    if *role == RegRole::RawIse {
                        *role = RegRole::InitedIse;
                    }
                }
            }
            O::Throw => {
                let reg = insn.va();
                if insns.next().is_some() || roles.get(&reg) != Some(&RegRole::InitedIse) {
                    return None;
                }
                return Some(Rbi1ArgKind::Throws);
            }
            O::ReturnObject => {
                let reg = insn.va();
                if ret_is_void
                    || insns.next().is_some()
                    || roles.get(&reg) != Some(&RegRole::InitedIse)
                {
                    return None;
                }
                return Some(Rbi1ArgKind::ReturnsIse);
            }
            _ => return None,
        }
    }
    None
}

/// Verifies that starting from `start`, control reaches a `Throw` of
/// `IllegalStateException("call to 'resume' before 'invoke' with coroutine")` (directly, via a
/// 0-arg R8 outline helper in `facts.resume_before_invoke_outlines()`, or via a 1-arg R8
/// `IllegalStateException(String)` outline helper called with the RBI string), with no other
/// observable side effects along the way.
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
                Op::CheckCast { dst, obj, .. } => {
                    if rbi_vals.contains(&obj) {
                        rbi_vals.insert(dst);
                    }
                    if inited_ise.contains(&obj) {
                        inited_ise.insert(dst);
                    }
                }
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
                    let msg_is_rbi = is_rbi_string_val(ir, msg, rbi_str, &rbi_vals);
                    if created_ise.contains(&recv) && msg_is_rbi {
                        inited_ise.insert(recv);
                    } else {
                        return false;
                    }
                }
                Op::Invoke {
                    kind: InvokeKind::Static,
                    target: InvokeTarget::Method(m),
                    args,
                    dst,
                    ..
                } => {
                    if outlines.contains(&m) {
                        if blk.catches.is_empty()
                            && s.type_desc(s.proto(s.method(m).proto).ret) == "V"
                        {
                            // Unconditional void-throwing 0-arg RBI outline: any trailing dead
                            // instructions (e.g. `const 0; return` or `goto :shared_ret`) never execute.
                            return true;
                        }
                        called_rbi_outline = true;
                        if let Some(d) = dst {
                            inited_ise.insert(d);
                        }
                    } else if ise_ty.is_some() {
                        let ops = ir.operands_of(args);
                        let [msg] = ops else {
                            return false;
                        };
                        if !is_rbi_string_val(ir, *msg, rbi_str, &rbi_vals) {
                            return false;
                        }
                        match classify_rbi_1arg_ise_helper(program, m) {
                            Some(Rbi1ArgKind::Throws) => {
                                if blk.catches.is_empty() {
                                    // Unconditional throwing 1-arg RBI outline: execution throws
                                    // `IllegalStateException(RBI)` immediately with no side effects.
                                    return true;
                                }
                                called_rbi_outline = true;
                            }
                            Some(Rbi1ArgKind::ReturnsIse) => {
                                let Some(d) = dst else {
                                    return false;
                                };
                                inited_ise.insert(d);
                            }
                            None => return false,
                        }
                    } else {
                        return false;
                    }
                }
                _ => return false,
            }
        }
        match blk.term {
            Terminator::Throw(v) => {
                return inited_ise.contains(&unwrap_cast(ir, v)) || called_rbi_outline;
            }
            Terminator::Goto(next) => cur = next,
            Terminator::Return(_) if called_rbi_outline => return true,
            _ => return false,
        }
    }
    false
}

/// Extended single-owner `ContinuationImpl.invokeSuspend` callback extractor for non-merged
/// continuations where `merged::extract_continuation_callback_owner` returns `None`:
///
/// 1. `Nothing`-returning owner (`this.result = p1; this.label |= MIN_VALUE; owner(..., this);
///    return COROUTINE_SUSPENDED`), where R8 replaced `move-result-object` with `COROUTINE_SUSPENDED`;
/// 2. Value-class / `kotlin.Result` boxing tail:
///    `this.result = p1; this.label |= MIN_VALUE; r = owner(..., this);`
///    `if (r == COROUTINE_SUSPENDED) return r/S; else return box(r)`
///    where `box(r)` is `BoxClass.boxMethod(cast(r))`, `new BoxClass(cast(r))`, or
///    nullable R8-inlined `if (r == null) return null else return new BoxClass(cast(r))`.
#[must_use]
pub(crate) fn extract_continuation_callback_owner_ext(
    program: &Program<'_>,
    kp: &crate::plan::KotlinProgram,
    class_ty: TypeId,
    ir: &MethodIr,
    arm_start: BlockId,
) -> Option<MethodId> {
    let this_val = shape::param(ir, 0)?;
    let p1_val = shape::param(ir, 1)?;
    let runtime = kp.runtime();
    let cont_types: BTreeSet<TypeId> = runtime
        .types(RuntimeRole::Continuation)
        .into_iter()
        .collect();
    let bases = runtime.machine_bases();

    let mut cur = arm_start;
    let mut visited = BTreeSet::new();
    let mut saw_result_put = false;
    let mut saw_label_or = false;
    let mut label_or_vals: BTreeSet<ValueId> = BTreeSet::new();
    let mut label_reads: BTreeSet<ValueId> = BTreeSet::new();
    let mut callback: Option<(MethodId, Option<ValueId>)> = None;

    for _ in 0..16 {
        if !visited.insert(cur) {
            return None;
        }
        let blk = ir.block(cur)?;
        if !blk.catches.is_empty() {
            return None;
        }
        for &ii in &blk.insts {
            let inst = ir.inst(ii)?;
            match inst.op {
                Op::Const { .. } | Op::Phi { .. } | Op::CheckCast { .. } => {}
                Op::InstanceGet {
                    dst, obj, field, ..
                } if unwrap_cast(ir, obj) == this_val
                    && program.symbols().field(field).class == class_ty =>
                {
                    if program
                        .symbols()
                        .type_desc(program.symbols().field(field).ty)
                        == "I"
                    {
                        label_reads.insert(dst);
                    }
                }
                Op::Binary {
                    dst,
                    op: BinOp::Or,
                    lhs,
                    rhs,
                    ..
                } => {
                    let is_min = const_i32(ir, lhs) == Some(i32::MIN)
                        || const_i32(ir, rhs) == Some(i32::MIN);
                    let uses_label = label_reads.contains(&lhs) || label_reads.contains(&rhs);
                    if is_min && uses_label {
                        label_or_vals.insert(dst);
                    } else {
                        return None;
                    }
                }
                Op::InstancePut {
                    obj, field, value, ..
                } if unwrap_cast(ir, obj) == this_val
                    && program.symbols().field(field).class == class_ty =>
                {
                    if value == p1_val {
                        saw_result_put = true;
                    } else if label_or_vals.contains(&value) {
                        saw_label_or = true;
                    } else {
                        return None;
                    }
                }
                // Sentinel load after the callback (used by either the `Nothing` return or the
                // `if (r == COROUTINE_SUSPENDED)` boxing check).
                ref op if callback.is_some() && is_sentinel_op(op, program, runtime) => {}
                Op::Invoke {
                    target: InvokeTarget::Method(callee),
                    args,
                    dst,
                    ..
                } if callback.is_none() => {
                    let ops = ir.operands_of(args);
                    let last = ops.last().copied()?;
                    if unwrap_cast(ir, last) != this_val {
                        return None;
                    }
                    let (ps, ret) = shape::signature(program, callee)?;
                    if !is_suspend_return_type(program, kp, ret) {
                        return None;
                    }
                    let last_ty = ps.last().copied()?;
                    if !cont_types.contains(&last_ty)
                        && !bases.contains(&last_ty)
                        && last_ty != class_ty
                    {
                        return None;
                    }
                    callback = Some((callee, dst));
                }
                _ => return None,
            }
        }
        match blk.term {
            Terminator::Goto(next) => cur = next,
            Terminator::Return(Some(v)) => {
                let (callee, dst_opt) = callback?;
                if !saw_result_put || !saw_label_or {
                    return None;
                }
                if dst_opt == Some(v) || is_sentinel_val(ir, v, program, runtime) {
                    return Some(callee);
                }
                return None;
            }
            Terminator::If {
                cond: cond @ (Cond::Eq | Cond::Ne),
                lhs,
                rhs: Some(rhs),
                then_,
                else_,
            } => {
                let Some((callee, Some(call_dst))) = callback else {
                    return None;
                };
                if !saw_result_put || !saw_label_or {
                    return None;
                }
                let lhs_s = is_sentinel_val(ir, lhs, program, runtime);
                let rhs_s = is_sentinel_val(ir, rhs, program, runtime);
                if !(lhs_s ^ rhs_s) {
                    return None;
                }
                let r_val = if rhs_s { lhs } else { rhs };
                if unwrap_cast(ir, r_val) != call_dst {
                    return None;
                }
                let (eq_t, ne_t) = if cond == Cond::Eq {
                    (then_, else_)
                } else {
                    (else_, then_)
                };
                if !is_pure_sentinel_return(ir, eq_t, call_dst, program, runtime) {
                    return None;
                }
                if is_pure_value_class_box_return(ir, ne_t, call_dst, program) {
                    return Some(callee);
                }
                return None;
            }
            _ => return None,
        }
    }
    None
}

/// Checks that `start` reaches `Return(Some(v))` returning `call_dst` or `COROUTINE_SUSPENDED`
/// with no side effects or catches.
fn is_pure_sentinel_return(
    ir: &MethodIr,
    start: BlockId,
    call_dst: ValueId,
    program: &Program<'_>,
    runtime: &RuntimeMap,
) -> bool {
    let mut cur = start;
    let mut visited = BTreeSet::new();
    for _ in 0..8 {
        if !visited.insert(cur) {
            return false;
        }
        let Some(blk) = ir.block(cur) else {
            return false;
        };
        if !blk.catches.is_empty() {
            return false;
        }
        for &ii in &blk.insts {
            let Some(inst) = ir.inst(ii) else {
                return false;
            };
            if !matches!(inst.op, Op::Const { .. } | Op::CheckCast { .. }) {
                return false;
            }
        }
        match blk.term {
            Terminator::Goto(next) => cur = next,
            Terminator::Return(Some(v)) => {
                let u = unwrap_cast(ir, v);
                return u == call_dst || is_sentinel_val(ir, v, program, runtime);
            }
            _ => return false,
        }
    }
    false
}

/// Checks that `start` is a pure value-class boxing return of `call_dst`:
/// - `return BoxClass.boxMethod(cast(call_dst))`, OR
/// - `return new BoxClass(cast(call_dst))`, OR
/// - `if (cast(call_dst) == null) return null; else return new BoxClass(cast(call_dst))` (or
///   `BoxClass.boxMethod(cast(call_dst))`).
fn is_pure_value_class_box_return(
    ir: &MethodIr,
    start: BlockId,
    call_dst: ValueId,
    program: &Program<'_>,
) -> bool {
    let mut cur = start;
    let mut visited = BTreeSet::new();
    let mut val_aliases: BTreeSet<ValueId> = BTreeSet::from([call_dst]);
    let mut boxed_val: Option<ValueId> = None;
    let mut new_obj: Option<(ValueId, TypeId)> = None;

    for _ in 0..8 {
        if !visited.insert(cur) {
            return false;
        }
        let Some(blk) = ir.block(cur) else {
            return false;
        };
        if !blk.catches.is_empty() {
            return false;
        }
        for &ii in &blk.insts {
            let Some(inst) = ir.inst(ii) else {
                return false;
            };
            match inst.op {
                Op::Const { .. } => {}
                Op::CheckCast { dst, obj, .. } => {
                    if val_aliases.contains(&obj) {
                        val_aliases.insert(dst);
                    } else if boxed_val == Some(obj) {
                        boxed_val = Some(dst);
                    } else {
                        return false;
                    }
                }
                Op::NewInstance { dst, ty } if new_obj.is_none() && boxed_val.is_none() => {
                    new_obj = Some((dst, ty));
                }
                Op::Invoke {
                    kind: InvokeKind::Direct,
                    target: InvokeTarget::Method(m),
                    args,
                    dst: None,
                } if boxed_val.is_none() => {
                    let Some((obj_v, obj_ty)) = new_obj else {
                        return false;
                    };
                    if program.symbols().method(m).class != obj_ty
                        || shape::name(program, m) != "<init>"
                    {
                        return false;
                    }
                    let ops = ir.operands_of(args);
                    let [recv, arg] = ops else {
                        return false;
                    };
                    if *recv != obj_v || !val_aliases.contains(arg) {
                        return false;
                    }
                    boxed_val = Some(obj_v);
                }
                Op::Invoke {
                    kind: InvokeKind::Static,
                    target: InvokeTarget::Method(m),
                    args,
                    dst: Some(d),
                } if new_obj.is_none() && boxed_val.is_none() => {
                    let ops = ir.operands_of(args);
                    let [arg] = ops else {
                        return false;
                    };
                    if !val_aliases.contains(arg) {
                        return false;
                    }
                    let Some((_, ret_ty)) = shape::signature(program, m) else {
                        return false;
                    };
                    if program.symbols().method(m).class != ret_ty {
                        return false;
                    }
                    boxed_val = Some(d);
                }
                _ => return false,
            }
        }
        match blk.term {
            Terminator::Goto(next) => cur = next,
            Terminator::Return(Some(v)) => {
                return boxed_val.is_some_and(|b| unwrap_cast(ir, v) == b);
            }
            Terminator::If {
                cond: cond @ (Cond::Eq | Cond::Ne),
                lhs,
                rhs: None,
                then_,
                else_,
            } if boxed_val.is_none() && new_obj.is_none() && val_aliases.contains(&lhs) => {
                let (null_t, non_null_t) = if cond == Cond::Eq {
                    (then_, else_)
                } else {
                    (else_, then_)
                };
                if !is_pure_null_return(ir, null_t) {
                    return false;
                }
                cur = non_null_t;
            }
            _ => return false,
        }
    }
    false
}

/// Checks that `start` reaches `Return(Some(null))` with no side effects or catches.
fn is_pure_null_return(ir: &MethodIr, start: BlockId) -> bool {
    let mut cur = start;
    let mut visited = BTreeSet::new();
    for _ in 0..8 {
        if !visited.insert(cur) {
            return false;
        }
        let Some(blk) = ir.block(cur) else {
            return false;
        };
        if !blk.catches.is_empty() {
            return false;
        }
        for &ii in &blk.insts {
            let Some(inst) = ir.inst(ii) else {
                return false;
            };
            if !matches!(inst.op, Op::Const { .. } | Op::CheckCast { .. }) {
                return false;
            }
        }
        match blk.term {
            Terminator::Goto(next) => cur = next,
            Terminator::Return(Some(v)) => return const_i32(ir, v) == Some(0),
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

/// Whether a Kotlin `@Metadata` `module_name` belongs to the Kotlin stdlib or `kotlinx.coroutines`
/// runtime library.
fn is_kotlin_runtime_module_name(name: &str) -> bool {
    matches!(
        name,
        "kotlin-stdlib"
            | "kotlin-stdlib-common"
            | "kotlin-stdlib-jdk7"
            | "kotlin-stdlib-jdk8"
            | "kotlinx-coroutines-core"
            | "kotlinx-coroutines-core-jvm"
            | "kotlinx-coroutines-android"
            | "kotlinx-coroutines-common"
            | "kotlinx-coroutines-jdk7"
            | "kotlinx-coroutines-jdk8"
    )
}

/// Whether `class_id` belongs to the Kotlin stdlib or `kotlinx.coroutines` runtime library (by
/// package prefix `Lkotlinx/coroutines/` / `Lkotlin/coroutines/` or by its `@kotlin.Metadata`
/// `KmClass`/`KmPackage` `module_name` matching a known Kotlin stdlib / `kotlinx-coroutines`
/// artifact — which works even under R8 package obfuscation).
#[must_use]
pub(crate) fn is_kotlin_library_runtime_class(
    program: &Program<'_>,
    kp: &crate::plan::KotlinProgram,
    class_id: ClassId,
) -> bool {
    if let Some(def) = program.get_class_by_id(class_id) {
        let desc = program.symbols().type_desc(def.ty);
        if desc.starts_with("Lkotlinx/coroutines/") || desc.starts_with("Lkotlin/coroutines/") {
            return true;
        }
    }
    let Some(meta) = kp.metadata(class_id) else {
        return false;
    };
    match &meta.metadata {
        crate::metadata::KotlinMetadata::Class(kc) => {
            is_kotlin_runtime_module_name(&kc.module_name)
        }
        crate::metadata::KotlinMetadata::FileFacade(pkg)
        | crate::metadata::KotlinMetadata::MultiFileClassPart { package: pkg, .. } => {
            is_kotlin_runtime_module_name(&pkg.module_name)
        }
        crate::metadata::KotlinMetadata::MultiFileClassFacade(parts) => parts.iter().any(|p| {
            let desc = crate::class_descriptor(p);
            if desc.starts_with("Lkotlinx/coroutines/") || desc.starts_with("Lkotlin/coroutines/") {
                return true;
            }
            program
                .symbols()
                .lookup_type(&desc)
                .and_then(|t| program.class_id(t))
                .and_then(|cid| kp.metadata(cid))
                .is_some_and(|pm| match &pm.metadata {
                    crate::metadata::KotlinMetadata::MultiFileClassPart { package, .. } => {
                        is_kotlin_runtime_module_name(&package.module_name)
                    }
                    _ => false,
                })
        }),
        _ => false,
    }
}

/// Checks whether `ir` is a 1-block pure static forwarder calling a single static method with
/// exact matching parameters in order and returning its result directly.
fn extract_pure_static_forward_target(ir: &MethodIr, m: MethodId) -> Option<MethodId> {
    if ir.blocks.len() != 1 {
        return None;
    }
    let blk = ir.blocks.first()?;
    if !blk.catches.is_empty() {
        return None;
    }
    let mut forwarded: Option<(MethodId, dexrs_ir::Operands, ValueId)> = None;
    for &ii in &blk.insts {
        let inst = ir.inst(ii)?;
        match inst.op {
            Op::Const { .. } | Op::Phi { .. } | Op::CheckCast { .. } => {}
            Op::Invoke {
                kind: InvokeKind::Static,
                target: InvokeTarget::Method(cm),
                args,
                dst: Some(dst),
            } if forwarded.is_none() && cm != m => {
                forwarded = Some((cm, args, dst));
            }
            _ => return None,
        }
    }
    let (target, args, dst) = forwarded?;
    let ops = ir.operands_of(args);
    if ops.len() != ir.params.len() {
        return None;
    }
    for (&arg, &param) in ops.iter().zip(&ir.params) {
        if unwrap_cast(ir, arg) != param {
            return None;
        }
    }
    match blk.term {
        Terminator::Return(Some(v)) if unwrap_cast(ir, v) == dst => Some(target),
        _ => None,
    }
}

/// If `m` is declared on a `k = 4` `MultiFileClassFacade`, finds the matching `KmFunction` in
/// one of its `k = 5` `MultiFileClassPart` classes in `program` (returning `(part_class_id, km_fn)`).
#[must_use]
pub(crate) fn find_multifile_part_function<'a>(
    program: &Program<'_>,
    kp: &'a crate::plan::KotlinProgram,
    lift: Option<&dyn Fn(MethodId) -> Option<MethodIr>>,
    m: MethodId,
) -> Option<(ClassId, &'a crate::km::KmFunction)> {
    let (c_def, m_def) = shape::method_def(program, m)?;
    let meta = kp.metadata(c_def.id)?;
    let crate::metadata::KotlinMetadata::MultiFileClassFacade(parts) = &meta.metadata else {
        return None;
    };
    let mname = shape::name(program, m);
    let mdesc = shape::proto_desc(program, m);
    let s = program.symbols();
    let mut part_cids: Vec<ClassId> = Vec::new();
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
            part_cids.push(pcid);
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
    // R8-renamed `k = 4` MultiFileClassFacade forwarder (e.g. `BuildersKt.withContext` ->
    // `Ll70/i;->j` forwarding to `Ll70/k;->e`): inspect `m`'s lifted IR for a 1-block pure static
    // forwarder calling a single static method `part_m` on one of the facade's resolved `k = 5`
    // parts with exact matching params, and resolve `kp.decl_of_method(part_m)`.
    if m_def.access.is_static()
        && shape::code_units(program, m_def, c_def).is_some_and(|cu| cu <= 64)
        && !part_cids.is_empty()
    {
        if let Some(lift_fn) = lift {
            if let Some(ir) = lift_fn(m) {
                if let Some(part_m) = extract_pure_static_forward_target(&ir, m) {
                    let part_ty = s.method(part_m).class;
                    if let Some(part_cid) = program.class_id(part_ty) {
                        if part_cids.contains(&part_cid) {
                            if let Some(kf) = kp
                                .decl_of_method(part_m)
                                .and_then(|d| kp.index().function(d))
                            {
                                return Some((part_cid, kf));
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
    lift: Option<&dyn Fn(MethodId) -> Option<MethodIr>>,
    m: MethodId,
) -> bool {
    if kp
        .decl_of_method(m)
        .and_then(|d| kp.index().function(d))
        .is_some_and(|f| f.flags.is_suspend())
    {
        return true;
    }
    if find_multifile_part_function(program, kp, lift, m).is_some_and(|(_, f)| f.flags.is_suspend())
    {
        return true;
    }
    if let Some((def, mdef)) = shape::method_def(program, m) {
        if matches_unbound_suspend_km(program, kp, def, mdef, m) {
            return true;
        }
    }
    false
}

/// Whether `ret` is a valid JVM return type for a Kotlin `suspend` function: `Ljava/lang/Object;`,
/// `CoroutineSingletons` (`Nothing`-returning), or an R8-narrowed supertype of `CoroutineSingletons`
/// (`Ljava/lang/Enum;`, `Ljava/io/Serializable;`, `Ljava/lang/Comparable;`).
#[must_use]
pub(crate) fn is_suspend_return_type(
    program: &Program<'_>,
    kp: &crate::plan::KotlinProgram,
    ret: TypeId,
) -> bool {
    if ret == program.object_type() {
        return true;
    }
    if kp.runtime().role_of_type(ret) == Some(RuntimeRole::CoroutineSingletons) {
        return true;
    }
    matches!(
        program.symbols().type_desc(ret),
        "Ljava/lang/Enum;" | "Ljava/io/Serializable;" | "Ljava/lang/Comparable;"
    )
}

/// Whether `m` has JVM signature `(..., Continuation)<Object|Enum|Serializable|Comparable>`
/// (excluding `<init>` / `<clinit>`), allowing R8-narrowed continuation parameter types (e.g.
/// `ContinuationImpl` or a concrete subtype of `Continuation`) and R8-narrowed return types.
#[must_use]
pub(crate) fn has_suspend_jvm_signature(
    program: &Program<'_>,
    kp: &crate::plan::KotlinProgram,
    m: MethodId,
) -> bool {
    let mname = shape::name(program, m);
    if mname == "<init>" || mname == "<clinit>" {
        return false;
    }
    let Some((ps, ret)) = shape::signature(program, m) else {
        return false;
    };
    if !is_suspend_return_type(program, kp, ret) {
        return false;
    }
    ps.last().is_some_and(|&t| {
        let rt = kp.runtime();
        rt.role_of_type(t) == Some(RuntimeRole::Continuation)
            || rt.machine_bases().contains(&t)
            || program.symbols().type_desc(t) == "Lkotlin/coroutines/Continuation;"
            || rt
                .types(RuntimeRole::Continuation)
                .iter()
                .any(|&ct| program.is_subtype(t, ct) == dexrs_model::Subtype::Yes)
    })
}

/// Checks whether `invokeSuspend` calls `target` with `this` (param 0) as its final
/// (`Continuation`) argument.
fn invoke_suspend_calls_with_this(ir: &MethodIr, target: MethodId) -> bool {
    let Some(this_val) = shape::param(ir, 0) else {
        return false;
    };
    ir.insts.iter().any(|inst| match inst.op {
        Op::Invoke {
            target: InvokeTarget::Method(cm),
            args,
            ..
        } if cm == target => ir
            .operands_of(args)
            .last()
            .is_some_and(|&a| unwrap_cast(ir, a) == this_val),
        _ => false,
    })
}

/// Whether `m` is the owner function of a `ContinuationImpl` machine in `kp.facts().machines()`
/// (single-owner or R8-merged), checked in O(callers) via `xrefs`.
#[must_use]
pub(crate) fn is_continuation_owner(
    program: &Program<'_>,
    kp: &crate::plan::KotlinProgram,
    lift: Option<&dyn Fn(MethodId) -> Option<MethodIr>>,
    m: MethodId,
) -> bool {
    if !has_suspend_jvm_signature(program, kp, m) {
        return false;
    }
    let check_caller = |caller_mid: MethodId, target_mid: MethodId| -> bool {
        let caller_ty = program.symbols().method(caller_mid).class;
        let Some(caller_cid) = program.class_id(caller_ty) else {
            return false;
        };
        let Some(mc) = kp.facts().machine(caller_cid) else {
            return false;
        };
        if !mc.kind.is_continuation() {
            return false;
        }
        if let Some(owner) = mc.owner_function {
            return owner == target_mid || owner == m;
        }
        // R8-merged machine (`owner_function == None`): verify `caller_mid` is `invokeSuspend`
        // and calls `target_mid` with `this` (param 0) as its continuation argument.
        if find_invoke_suspend(program, caller_cid) != Some(caller_mid) {
            return false;
        }
        let Some(lift_fn) = lift else {
            return false;
        };
        let Some(ir) = lift_fn(caller_mid) else {
            return false;
        };
        invoke_suspend_calls_with_this(&ir, target_mid)
    };
    let mut seen_callers: BTreeSet<MethodId> = BTreeSet::new();
    let mut outer_steps = 0usize;
    for site in program.xrefs_to_method(m) {
        if !seen_callers.insert(site.method) {
            continue;
        }
        if check_caller(site.method, m) {
            return true;
        }
        if outer_steps >= 64 {
            continue;
        }
        if let Some((caller_cdef, caller_mdef)) = shape::method_def(program, site.method) {
            if caller_mdef.access.is_synthetic() {
                // Only traverse through a synthetic forwarder that unwraps to `m` (e.g.
                // `access$f` -> `f`), not an arbitrary synthetic suspend function calling `m`.
                let is_forwarder = lift.map_or_else(
                    || {
                        shape::code_units(program, caller_mdef, caller_cdef)
                            .is_some_and(|cu| cu <= 32)
                            && program.callees(site.method).all(|(_, c, _)| c == m)
                    },
                    |lift_fn| {
                        super::invert::unwrap_synthetic_suspend_forwarder_with(
                            program,
                            kp,
                            lift_fn,
                            site.method,
                        ) == m
                    },
                );
                if !is_forwarder {
                    continue;
                }
                let mut seen_outer: BTreeSet<MethodId> = BTreeSet::new();
                for outer in program.xrefs_to_method(site.method) {
                    if !seen_outer.insert(outer.method) {
                        continue;
                    }
                    outer_steps += 1;
                    if outer_steps > 64 {
                        break;
                    }
                    if check_caller(outer.method, site.method) {
                        return true;
                    }
                }
            }
        }
    }
    false
}

/// Whether `def` is a coroutine runtime infrastructure class (whose own methods taking
/// `Continuation` — such as `IntrinsicsKt.startCoroutineUninterceptedOrReturn` — must never be
/// treated as user `suspend` functions by the metadata-free structural fallback).
fn is_coroutine_runtime_infra_class(
    program: &Program<'_>,
    kp: &crate::plan::KotlinProgram,
    def: &dexrs_model::ClassDef,
) -> bool {
    let rt = kp.runtime();
    if matches!(
        rt.role_of_type(def.ty),
        Some(
            RuntimeRole::Continuation
                | RuntimeRole::BaseContinuationImpl
                | RuntimeRole::ContinuationImpl
                | RuntimeRole::RestrictedContinuationImpl
                | RuntimeRole::SuspendLambda
                | RuntimeRole::RestrictedSuspendLambda
                | RuntimeRole::FunctionFamily
        )
    ) || rt.safe_continuation() == Some(def.ty)
        || super::builders::names_cci_role(program, rt, def.ty)
    {
        return true;
    }
    let desc = program.symbols().type_desc(def.ty);
    desc.starts_with("Lkotlin/coroutines/intrinsics/")
        || desc.starts_with("Lkotlin/coroutines/jvm/internal/")
}

/// If `m` is a static interface-default suspend helper on a companion class (`Iface$-CC` or
/// `Iface$DefaultImpls`, e.g. `NestedScrollConnection$-CC.$default$onPostFling-RZ2iAVY` or
/// `onPostFling-RZ2iAVY$suspendImpl`), returns the corresponding instance `suspend` method on
/// `Iface` (`ps[0]`).
#[must_use]
pub(crate) fn find_interface_default_suspend_target(
    program: &Program<'_>,
    kp: &crate::plan::KotlinProgram,
    lift: Option<&dyn Fn(MethodId) -> Option<MethodIr>>,
    m: MethodId,
) -> Option<MethodId> {
    let mut visited = BTreeSet::new();
    let mut visits = 0usize;
    find_interface_default_suspend_target_inner(program, kp, lift, m, &mut visited, &mut visits, 0)
}

fn find_interface_default_suspend_target_inner(
    program: &Program<'_>,
    kp: &crate::plan::KotlinProgram,
    lift: Option<&dyn Fn(MethodId) -> Option<MethodIr>>,
    m: MethodId,
    visited: &mut BTreeSet<MethodId>,
    visits: &mut usize,
    depth: usize,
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
            && is_suspend_function_inner(program, kp, lift, om.id, visited, visits, depth + 1))
        .then_some(om.id)
    })
}

/// Checks whether non-static method `m` on `def` overrides a `suspend` method in any superclass
/// or superinterface (in `program` or `--kotlin-lib`).
#[allow(clippy::too_many_arguments)]
fn overrides_suspend_in_supertypes(
    program: &Program<'_>,
    kp: &crate::plan::KotlinProgram,
    lift: Option<&dyn Fn(MethodId) -> Option<MethodIr>>,
    def: &dexrs_model::ClassDef,
    m: MethodId,
    visited_methods: &mut BTreeSet<MethodId>,
    visits: &mut usize,
    depth: usize,
) -> bool {
    let mname = shape::name(program, m);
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
        if steps > 64 {
            break;
        }
        if !visited.insert(sup_ty) {
            continue;
        }
        if let Some(sup_def) = program.class(sup_ty) {
            for sm in &sup_def.methods {
                if !sm.access.is_static()
                    && shape::name(program, sm.id) == mname
                    && program.symbols().method(sm.id).proto == mproto
                    && is_suspend_function_inner(
                        program,
                        kp,
                        lift,
                        sm.id,
                        visited_methods,
                        visits,
                        depth + 1,
                    )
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
    false
}

/// Checks whether a metadata-free method `m` (with signature `(..., Continuation)Object`) shows
/// structural coroutine evidence in its body (referencing `COROUTINE_SUSPENDED` /
/// `getCOROUTINE_SUSPENDED` / `SafeContinuation` / `CancellableContinuationImpl` /
/// `throwOnFailure`, or calling another known/structural `suspend` method).
#[allow(clippy::too_many_arguments)]
fn has_structural_suspend_body(
    program: &Program<'_>,
    kp: &crate::plan::KotlinProgram,
    lift: Option<&dyn Fn(MethodId) -> Option<MethodIr>>,
    def: &dexrs_model::ClassDef,
    mdef: &dexrs_model::MethodDef,
    m: MethodId,
    visited: &mut BTreeSet<MethodId>,
    visits: &mut usize,
    depth: usize,
) -> bool {
    let runtime = kp.runtime();
    let sc_ty = runtime.safe_continuation();

    // 1. Fast zero-lift scan over `program.callees(m)`.
    for (_, callee, _) in program.callees(m) {
        if is_role_method(program, runtime, callee, RuntimeRole::GetCoroutineSuspended)
            || is_role_method(program, runtime, callee, RuntimeRole::ThrowOnFailure)
            || runtime.is_probe_coroutine_suspended(callee)
            || runtime.is_intercepted(callee)
            || runtime.safe_continuation_get_or_throw() == Some(callee)
        {
            return true;
        }
        let c_cls = program.symbols().method(callee).class;
        if sc_ty == Some(c_cls) || super::builders::names_cci_role(program, runtime, c_cls) {
            return true;
        }
        if callee == m {
            continue;
        }
        if let Some(stub) = kp.facts().default_stub(callee) {
            if is_suspend_function_inner(program, kp, lift, stub.target, visited, visits, depth + 1)
            {
                return true;
            }
            continue;
        }
        if shape::method_def(program, callee).is_some() {
            if has_suspend_jvm_signature(program, kp, callee)
                && is_suspend_function_inner(program, kp, lift, callee, visited, visits, depth + 1)
            {
                return true;
            }
        } else if let Some(resolved) = super::invert::resolve_inherited_method(program, callee) {
            if has_suspend_jvm_signature(program, kp, resolved)
                && is_suspend_function_inner(
                    program,
                    kp,
                    lift,
                    resolved,
                    visited,
                    visits,
                    depth + 1,
                )
            {
                return true;
            }
        } else if is_library_suspend_function(program, kp, callee)
            || super::invert::is_library_suspend_default_stub(program, kp, callee)
        {
            return true;
        }
    }

    // 2. Bounded IR scan for inlined `COROUTINE_SUSPENDED` static field reads, `SafeContinuation`
    //    / `CancellableContinuationImpl` allocations, or tail-calls to a `suspend` function type
    //    (`FunctionN.invoke(..., $completion)`).
    if let Some(lift_fn) = lift {
        if shape::code_units(program, mdef, def).is_some_and(|cu| cu <= 512) {
            if let Some(ir) = lift_fn(m) {
                let comp_param = ir.params.last().copied();
                for inst in &ir.insts {
                    if is_sentinel_op(&inst.op, program, runtime) {
                        return true;
                    }
                    match inst.op {
                        Op::NewInstance { ty, .. }
                            if sc_ty == Some(ty)
                                || super::builders::names_cci_role(program, runtime, ty) =>
                        {
                            return true;
                        }
                        Op::Invoke {
                            target: InvokeTarget::Method(cm),
                            args,
                            ..
                        } => {
                            let c_cls = program.symbols().method(cm).class;
                            let is_fn_family = runtime.role_of_type(c_cls)
                                == Some(RuntimeRole::FunctionFamily)
                                || program
                                    .symbols()
                                    .type_desc(c_cls)
                                    .starts_with("Lkotlin/jvm/functions/Function");
                            if is_fn_family
                                && comp_param.is_some_and(|cp| {
                                    ir.operands_of(args)
                                        .last()
                                        .is_some_and(|&a| unwrap_cast(&ir, a) == cp)
                                })
                            {
                                return true;
                            }
                        }
                        _ => {}
                    }
                }
            }
        }
    }

    false
}

/// Checks whether a metadata-free abstract/interface/overridable method `m` on `def` is
/// implemented or overridden by a known or structural `suspend` method in `program`.
#[allow(clippy::too_many_arguments)]
fn implemented_by_suspend_in_subtypes(
    program: &Program<'_>,
    kp: &crate::plan::KotlinProgram,
    lift: Option<&dyn Fn(MethodId) -> Option<MethodIr>>,
    def: &dexrs_model::ClassDef,
    m: MethodId,
    visited_methods: &mut BTreeSet<MethodId>,
    visits: &mut usize,
    depth: usize,
) -> bool {
    let mname = shape::name(program, m);
    let mproto = program.symbols().method(m).proto;
    let mut visited_classes: BTreeSet<ClassId> = BTreeSet::new();
    let mut queue: VecDeque<TypeId> = VecDeque::from([def.ty]);
    let mut steps = 0usize;
    while let Some(cur_ty) = queue.pop_front() {
        let children = program
            .subclasses(cur_ty)
            .iter()
            .chain(program.implementers(cur_ty).iter());
        for &sub_cid in children {
            steps += 1;
            if steps > 64 {
                return false;
            }
            if !visited_classes.insert(sub_cid) {
                continue;
            }
            if kp.facts().machine(sub_cid).is_some() {
                continue;
            }
            let Some(sub_def) = program.get_class_by_id(sub_cid) else {
                continue;
            };
            queue.push_back(sub_def.ty);
            for sm in &sub_def.methods {
                if sm.access.is_static()
                    || shape::name(program, sm.id) != mname
                    || program.symbols().method(sm.id).proto != mproto
                {
                    continue;
                }
                if sm.access.is_bridge() {
                    let bridge_n = shape::signature(program, sm.id).map(|(ps, _)| ps.len());
                    for (_, target, _) in program.callees(sm.id) {
                        if target != sm.id
                            && program.symbols().method(target).class == sub_def.ty
                            && bridge_n.is_some()
                            && shape::signature(program, target).map(|(ps, _)| ps.len()) == bridge_n
                            && is_suspend_function_inner(
                                program,
                                kp,
                                lift,
                                target,
                                visited_methods,
                                visits,
                                depth + 1,
                            )
                        {
                            return true;
                        }
                    }
                } else if is_suspend_function_inner(
                    program,
                    kp,
                    lift,
                    sm.id,
                    visited_methods,
                    visits,
                    depth + 1,
                ) {
                    return true;
                }
            }
        }
    }
    false
}

/// Checks whether `m` is a `suspend` function in `program` (by own `KmFunction`, by `k = 4`
/// `MultiFileClassFacade` part metadata, by overriding a `suspend` function in a superclass or
/// interface in program or `--kotlin-lib`, by a same-class bridge overriding a `suspend` function,
/// by stale-`d2`/value-class-mangled metadata, by being a `$suspendImpl` static companion, by
/// being a `$-CC`/`$DefaultImpls` default suspend helper, by being a `private static` local
/// `suspend fun` owned by a `ContinuationImpl`, or — when `m`'s class has no `@kotlin.Metadata` —
/// by structural coroutine evidence).
#[must_use]
pub(crate) fn is_suspend_function_with(
    program: &Program<'_>,
    kp: &crate::plan::KotlinProgram,
    lift: Option<&dyn Fn(MethodId) -> Option<MethodIr>>,
    m: MethodId,
) -> bool {
    let mut visited = BTreeSet::new();
    let mut visits = 0usize;
    is_suspend_function_inner(program, kp, lift, m, &mut visited, &mut visits, 0)
}

fn is_suspend_function_inner(
    program: &Program<'_>,
    kp: &crate::plan::KotlinProgram,
    lift: Option<&dyn Fn(MethodId) -> Option<MethodIr>>,
    m: MethodId,
    visited: &mut BTreeSet<MethodId>,
    visits: &mut usize,
    depth: usize,
) -> bool {
    if depth > 4 || *visits >= 32 || !visited.insert(m) {
        return false;
    }
    *visits += 1;

    if is_suspend_function_direct(program, kp, lift, m) {
        return true;
    }
    let Some((def, mdef)) = shape::method_def(program, m) else {
        return false;
    };
    let mname = shape::name(program, m);
    let mut checked_continuation_owner = false;
    // Open/interface suspend function `$suspendImpl` static helper on the same class, interface
    // default suspend helper, or `private static` local `suspend fun` owning a `ContinuationImpl`.
    if mdef.access.is_static() {
        if let Some(base_name) = mname.strip_suffix("$suspendImpl") {
            let sig_ok = shape::signature(program, m).is_some_and(|(ps, ret)| {
                ret == program.object_type() && ps.first() == Some(&def.ty)
            });
            if mdef.access.is_synthetic() || sig_ok {
                let matches_base = def.methods.iter().any(|other| {
                    !other.access.is_static()
                        && shape::name(program, other.id) == base_name
                        && is_suspend_function_direct(program, kp, lift, other.id)
                });
                if matches_base {
                    return true;
                }
            }
        }
        if find_interface_default_suspend_target_inner(program, kp, lift, m, visited, visits, depth)
            .is_some()
        {
            return true;
        }
        if kp.decl_of_method(m).is_none()
            && kp.facts().machine(def.id).is_none()
            && (kp.metadata(def.id).is_none() || mdef.access.is_private())
        {
            checked_continuation_owner = true;
            if is_continuation_owner(program, kp, lift, m) {
                return true;
            }
        }
    }
    // Overriding a suspend function in a superclass or interface (e.g. anonymous
    // `FlowCollector.emit`), OR being the concrete target of a same-class `ACC_BRIDGE` method
    // whose bridge name overrides a `suspend` function in a supertype (R8-renamed overrides).
    if !mdef.access.is_static() {
        if overrides_suspend_in_supertypes(program, kp, lift, def, m, visited, visits, depth) {
            return true;
        }
        // kotlinc marks a function that only forwards to its supertype's `bridge` too, but the
        // bridge proper is synthetic.
        let is_bridge = mdef.access.is_bridge() && mdef.access.is_synthetic();
        if !is_bridge && has_suspend_jvm_signature(program, kp, m) {
            let my_arity = shape::signature(program, m).map(|(ps, _)| ps.len());
            for bm in &def.methods {
                if bm.access.is_bridge()
                    && !bm.access.is_static()
                    && bm.id != m
                    && my_arity.is_some()
                    && shape::signature(program, bm.id).map(|(ps, _)| ps.len()) == my_arity
                    && program.callees(bm.id).any(|(_, c, _)| c == m)
                    && overrides_suspend_in_supertypes(
                        program, kp, lift, def, bm.id, visited, visits, depth,
                    )
                {
                    return true;
                }
            }
        }
    }
    // Structural fallback for metadata-stripped classes (`.r8o`, `--kotlin-stripped=auto`).
    if kp.metadata(def.id).is_none()
        && kp.facts().machine(def.id).is_none()
        && has_suspend_jvm_signature(program, kp, m)
        && !is_coroutine_runtime_infra_class(program, kp, def)
    {
        if !checked_continuation_owner && is_continuation_owner(program, kp, lift, m) {
            return true;
        }
        if mdef.code.is_some()
            && has_structural_suspend_body(program, kp, lift, def, mdef, m, visited, visits, depth)
        {
            return true;
        }
        if !mdef.access.is_static()
            && !mdef.access.is_private()
            && !mdef.access.is_final()
            && implemented_by_suspend_in_subtypes(program, kp, lift, def, m, visited, visits, depth)
        {
            return true;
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
