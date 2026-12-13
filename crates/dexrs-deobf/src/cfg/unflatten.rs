//! Switch-dispatcher state-machine unflattening over [`MethodIr`].
//!
//! Detects OLLVM / `DexGuard` / `BlackObfuscator`-style flattened dispatcher loops (a switch over
//! a loop-header state phi `s` updated to constant state IDs at the end of case blocks),
//! rewires direct constant and conditional/bridge transitions to jump directly to their target
//! case blocks, reconstructs minimal SSA for any carried variables across the eliminated
//! dispatcher (Braun et al.), collapses trivial phis, prunes unreachable dispatcher blocks and
//! dead state constants, and verifies every candidate IR with [`dexrs_ir::verify`] (failing
//! closed if verification ever fails).

use std::collections::btree_map::Entry;
use std::collections::{BTreeMap, BTreeSet, VecDeque};

use dexrs_ir::{
    BlockId, Def, EdgeKind, Fuel, InstId, InvokeTarget, IrBuilder, MethodIr, Op, Operands,
    SwitchId, SwitchTable, Terminator, TypeHint, ValueId,
};
use dexrs_model::{CodeUnit, InvokeKind, Program, Resolution, Symbols, TypeId};
use dexrs_plugin::{FoldKind, FoldRecord, FoldRoot};
use dexrs_vm::EvalFacts;

use super::opaque::{
    StrConst, compute_facts_for_unflatten, is_string_or_object_hashcode, str_const_hash,
};
use super::{
    EdgeKey, collapse_trivial_phis, exception_hints_for_reachable, is_reducible, prune_dead_pure,
    remap_op, set_list, verify_candidate,
};

/// Maximum number of dispatchers unflattened per pass.
const MAX_UNFLATTEN_ROUNDS: usize = 8;

/// Output of running switch-dispatcher unflattening.
pub(crate) struct UnflattenRun {
    /// New IR if at least one dispatcher was unflattened and verified.
    pub ir: Option<MethodIr>,
    /// Number of dispatchers unflattened.
    pub dispatchers_unflattened: u32,
    /// Number of transitions rewired.
    pub transitions_rewired: u32,
    /// Number of unreachable blocks pruned.
    pub blocks_pruned: u32,
    /// Fold records for unflattened dispatchers.
    pub folds: Vec<FoldRecord>,
    /// Whether fuel ran out.
    pub fuel_exhausted: bool,
}

/// Information about a carried (non-state) phi in the dispatcher block.
#[derive(Clone, Copy, Debug)]
struct CarriedPhi {
    /// Old `ValueId` defined by this phi in `D`.
    old_val: ValueId,
    /// Type hint of this carried value.
    hint: TypeHint,
    /// Index of this phi's instruction in `ir.insts`.
    inst: InstId,
}

/// One redirected edge into a switch case target `target`.
#[derive(Clone, Debug)]
struct Redirect {
    /// Destination case block (in old `ir`).
    target: BlockId,
    /// Original edge kind from `D` into `target` (`Switch(k)` or `SwitchDefault`).
    d_edge: EdgeKind,
    /// Incoming old `ValueId` for each carried phi of `D` (in `carried_phis` order).
    carried: Vec<ValueId>,
}

/// An incoming edge in the rewritten CFG (used before emitting instructions into `IrBuilder`).
#[derive(Clone, Copy, Debug)]
struct RewrittenPred {
    old_pred: BlockId,
    new_pred: BlockId,
    edge: EdgeKind,
    /// Index into the redirect slice if this edge was redirected, else `None`.
    redirect_idx: Option<usize>,
}

/// Unflattens switch-dispatcher state machines in `ir`.
pub(crate) fn unflatten_dispatchers(
    ir: &MethodIr,
    symbols: Option<&dexrs_model::Symbols>,
    throwable: Option<TypeId>,
    eval_facts: Option<&EvalFacts>,
    program: Option<&Program<'_>>,
    fuel: &mut Fuel,
) -> UnflattenRun {
    let mut current: Option<MethodIr> = None;
    let mut dispatchers: u32 = 0;
    let mut transitions: u32 = 0;
    let mut blocks_pruned: u32 = 0;
    let mut folds: Vec<FoldRecord> = Vec::new();
    let mut fuel_exhausted = false;

    for _round in 0..MAX_UNFLATTEN_ROUNDS {
        let src = current.as_ref().unwrap_or(ir);
        let Ok(was_reducible) = is_reducible(src, fuel) else {
            fuel_exhausted = true;
            break;
        };
        let Ok(uf_facts) =
            compute_facts_for_unflatten(src, symbols, eval_facts, program, src.method, fuel)
        else {
            fuel_exhausted = true;
            break;
        };

        // Find the first unflatten-able dispatcher in deterministic `BlockId` order.
        let mut applied = false;
        for bi in 0..src.blocks.len() {
            if fuel.consume(1).is_err() {
                fuel_exhausted = true;
                break;
            }
            let d = BlockId(bi as u32);
            let plan = match analyze_dispatcher(
                src,
                d,
                &uf_facts.i32s,
                &uf_facts.strs,
                symbols,
                eval_facts,
                program,
                fuel,
            ) {
                Ok(Some(p)) => p,
                Ok(None) => continue,
                Err(()) => {
                    fuel_exhausted = true;
                    break;
                }
            };
            let old_blocks = src.blocks.len();
            let num_rewired = plan.redirects.len() as u32;
            let at = src
                .block(d)
                .map_or(CodeUnit(0), |blk| blk.term_at.unwrap_or(blk.start));
            let rebuilt = match rebuild_unflattened(src, &plan, throwable, fuel) {
                Ok(Some(new_ir)) => new_ir,
                Ok(None) | Err(false) => continue,
                Err(true) => {
                    fuel_exhausted = true;
                    break;
                }
            };
            if !verify_candidate(&rebuilt, symbols) {
                // Fail closed on this candidate; try next candidate or stop cleanly.
                continue;
            }
            if was_reducible {
                match is_reducible(&rebuilt, fuel) {
                    Ok(true) => {}
                    Ok(false) => continue,
                    Err(_) => {
                        fuel_exhausted = true;
                        break;
                    }
                }
            }
            let pruned = old_blocks.saturating_sub(rebuilt.blocks.len()) as u32;
            dispatchers = dispatchers.saturating_add(1);
            transitions = transitions.saturating_add(num_rewired);
            blocks_pruned = blocks_pruned.saturating_add(pruned);
            folds.push(FoldRecord {
                at,
                kind: FoldKind::Branch,
                value: None,
                root: FoldRoot::Other,
                assumption: None,
            });
            current = Some(rebuilt);
            applied = true;
            break;
        }
        if !applied || fuel_exhausted {
            break;
        }
    }

    UnflattenRun {
        ir: current,
        dispatchers_unflattened: dispatchers,
        transitions_rewired: transitions,
        blocks_pruned,
        folds,
        fuel_exhausted,
    }
}

/// Complete plan for unflattening one dispatcher block `dispatcher`.
struct DispatcherPlan {
    dispatcher: BlockId,
    carried_phis: Vec<CarriedPhi>,
    /// Redirects keyed by deterministic `(old_pred_block, edge_key)`.
    redirects: BTreeMap<EdgeKey, Redirect>,
}

/// Whether `target` is an exception handler block in `ir`.
fn is_handler_block(ir: &MethodIr, target: BlockId) -> bool {
    ir.block(target).is_some_and(|blk| {
        blk.preds.iter().any(|p| p.edge.is_catch())
            || blk
                .insts
                .iter()
                .any(|&i| ir.inst(i).is_some_and(|x| x.op.is_exception()))
    })
}

/// Whether `blk` covers no code of its own (only phis/exception and no terminator position).
fn covers_no_code(ir: &MethodIr, b: BlockId) -> bool {
    let Some(blk) = ir.block(b) else {
        return true;
    };
    if blk.term_at.is_some() {
        return false;
    }
    blk.insts.iter().all(|&i| {
        ir.inst(i)
            .is_some_and(|x| x.op.is_phi() || x.op.is_exception())
    })
}

/// Resolves `key_val` through switch `table` and `default`.
fn resolve_switch(table: &SwitchTable, default: BlockId, key_val: i32) -> (BlockId, EdgeKind) {
    match table.cases.iter().find(|c| c.key == key_val) {
        Some(c) => (c.target, EdgeKind::Switch(key_val)),
        None => (default, EdgeKind::SwitchDefault),
    }
}

/// Checks if block `d` is a valid switch-dispatcher and plans its constant edge redirects.
#[allow(clippy::too_many_arguments, reason = "dispatcher analysis context")]
fn analyze_dispatcher(
    ir: &MethodIr,
    d: BlockId,
    consts: &[Option<i32>],
    str_consts: &[Option<StrConst>],
    symbols: Option<&Symbols>,
    eval_facts: Option<&EvalFacts>,
    program: Option<&Program<'_>>,
    fuel: &mut Fuel,
) -> Result<Option<DispatcherPlan>, ()> {
    if d == ir.entry {
        return Ok(None);
    }
    let Some(dblk) = ir.block(d) else {
        return Ok(None);
    };
    // Dispatcher must have no catch handlers and no catch predecessors.
    if !dblk.catches.is_empty() || dblk.preds.is_empty() {
        return Ok(None);
    }
    if dblk.preds.iter().any(|p| p.edge.is_catch()) {
        return Ok(None);
    }
    // Dispatcher must end in a `Switch` with at least 2 case entries.
    let Terminator::Switch {
        key: state_val,
        table: table_id,
        default,
    } = dblk.term
    else {
        return Ok(None);
    };
    let Some(table) = ir.switch_table(table_id) else {
        return Ok(None);
    };
    if table.cases.len() < 2 {
        return Ok(None);
    }
    // Every instruction in `D` must be an `Op::Phi`.
    if dblk.insts.is_empty() {
        return Ok(None);
    }
    let mut state_phi_inst: Option<InstId> = None;
    let mut state_phi_args: Vec<ValueId> = Vec::new();
    let mut carried_phis: Vec<CarriedPhi> = Vec::new();
    for &i in &dblk.insts {
        fuel.consume(1).map_err(|_| ())?;
        let Some(inst) = ir.inst(i) else {
            return Ok(None);
        };
        let Op::Phi { dst, args } = inst.op else {
            return Ok(None);
        };
        if dst == state_val {
            state_phi_inst = Some(i);
            state_phi_args = ir.operands_of(args).to_vec();
        } else {
            let hint = ir.value(dst).map_or(TypeHint::Int32, |v| v.hint);
            carried_phis.push(CarriedPhi {
                old_val: dst,
                hint,
                inst: i,
            });
        }
    }
    let Some(state_phi_inst) = state_phi_inst else {
        return Ok(None);
    };
    if state_phi_args.len() != dblk.preds.len() {
        return Ok(None);
    }

    // Identify dispatcher-only self-trampolines: empty blocks reached exclusively from `d`
    // that unconditionally jump back to `d` (e.g. Dalvik `packed-switch` default fallthrough
    // `goto :dispatch`). When all external predecessors of `d` are redirected away, both `d`
    // and its self-trampolines become dead together.
    let mut self_trampolines: BTreeSet<BlockId> = BTreeSet::new();
    self_trampolines.insert(d);
    for pred in &dblk.preds {
        let pb = pred.block;
        if pb == d || pb == ir.entry {
            continue;
        }
        if let Some(pblk) = ir.block(pb) {
            if pblk.catches.is_empty()
                && pblk.insts.is_empty()
                && pblk.term == Terminator::Goto(d)
                && !pblk.preds.is_empty()
                && pblk
                    .preds
                    .iter()
                    .all(|q| q.block == d && !q.edge.is_catch())
            {
                self_trampolines.insert(pb);
            }
        }
    }

    // Verify `state_val` is NOT used anywhere outside `D`'s `Switch` (except possibly as a
    // self-reference in `state_phi_inst` on a self-edge or self-trampoline of `D`).
    for (bi, blk) in ir.blocks.iter().enumerate() {
        fuel.consume(1).map_err(|_| ())?;
        let b = BlockId(bi as u32);
        if b != d
            && blk
                .term
                .uses()
                .into_iter()
                .flatten()
                .any(|u| u == state_val)
        {
            return Ok(None);
        }
        for &i in &blk.insts {
            fuel.consume(1).map_err(|_| ())?;
            let Some(inst) = ir.inst(i) else {
                continue;
            };
            if i == state_phi_inst {
                // Only allow `state_val` on self-edges / self-trampolines of `D`.
                for (j, &arg) in state_phi_args.iter().enumerate() {
                    if arg == state_val {
                        let is_self = dblk
                            .preds
                            .get(j)
                            .is_some_and(|p| self_trampolines.contains(&p.block));
                        if !is_self {
                            return Ok(None);
                        }
                    }
                }
                continue;
            }
            if ir.uses_of(inst).any(|u| u == state_val) {
                return Ok(None);
            }
        }
    }

    // Precompute switch targets of `D` (used to ensure bridge blocks are not switch targets).
    let mut switch_targets: BTreeSet<BlockId> = BTreeSet::new();
    for c in &table.cases {
        switch_targets.insert(c.target);
    }
    switch_targets.insert(default);

    // Precompute carried phi arg slices for `D`.
    let carried_arg_slices: Vec<&[ValueId]> = carried_phis
        .iter()
        .map(|cp| match ir.inst(cp.inst).map(|x| x.op) {
            Some(Op::Phi { args, .. }) => ir.operands_of(args),
            _ => &[],
        })
        .collect();
    if carried_arg_slices
        .iter()
        .any(|s| s.len() != dblk.preds.len())
    {
        return Ok(None);
    }

    let valid_target =
        |t: BlockId| !self_trampolines.contains(&t) && t != ir.entry && !is_handler_block(ir, t);

    let mut redirects: BTreeMap<EdgeKey, Redirect> = BTreeMap::new();
    let mut total_non_self: usize = 0;
    let mut redirected_non_self: usize = 0;

    for (j, pred) in dblk.preds.iter().enumerate() {
        fuel.consume(1).map_err(|_| ())?;
        if self_trampolines.contains(&pred.block) {
            continue;
        }
        total_non_self += 1;
        let Some(&sv) = state_phi_args.get(j) else {
            continue;
        };

        // Case A: direct constant state transition on `pred -> D`.
        if let Some(k) = consts.get(sv.index()).copied().flatten() {
            let (target, d_edge) = resolve_switch(table, default, k);
            if valid_target(target) {
                let mut carried = Vec::with_capacity(carried_phis.len());
                for slice in &carried_arg_slices {
                    let Some(&v) = slice.get(j) else {
                        return Ok(None);
                    };
                    carried.push(v);
                }
                redirects.insert(
                    EdgeKey::new(pred.block, pred.edge),
                    Redirect {
                        target,
                        d_edge,
                        carried,
                    },
                );
                redirected_non_self += 1;
            }
            continue;
        }

        // Case B: pure-phi-goto or string-hash-phi-goto bridge block `M -> D`.
        if let Some(bridge_redirects) = try_resolve_bridge(
            ir,
            d,
            state_phi_inst,
            pred.block,
            j,
            sv,
            table,
            default,
            &self_trampolines,
            &switch_targets,
            &carried_arg_slices,
            consts,
            str_consts,
            symbols,
            eval_facts,
            program,
            fuel,
        )? {
            for (edge_key, redir) in bridge_redirects {
                redirects.insert(edge_key, redir);
            }
            redirected_non_self += 1;
        }
    }

    if redirected_non_self == 0 || redirects.is_empty() {
        return Ok(None);
    }

    let is_full = redirected_non_self == total_non_self
        || !dispatcher_reachable_after_redirects(ir, d, &redirects, fuel)?;
    if !is_full {
        // Partial unflattening: `D` (and any self-edges / self-trampolines on `D`) will
        // survive. Redirecting `u -> T` while `D -> T` still exists and `T` can reach `D`
        // creates multi-entry cycles (`structure: irreducible`), and redirecting to a target
        // `T` that can reach another switch target of `D` creates multi-hop switch-case
        // fallthrough chains inside a surviving loop-switch (`structure: malformed`).
        // Restrict partial redirects to exit-only targets `T` that have no `>= 1`-step normal
        // path to `D` or to any switch target of `D`, and also avoid redirecting a synthetic
        // empty fallthrough block sharing `D.start`.
        let mut reaches_d_or_target = vec![false; ir.blocks.len()];
        let mut queue: VecDeque<BlockId> = VecDeque::new();
        if let Some(slot) = reaches_d_or_target.get_mut(d.index()) {
            *slot = true;
            queue.push_back(d);
        }
        // Seed with all normal predecessors (other than `D`) of every switch target of `D`,
        // marking every block with a `>= 1`-step normal path into any switch target.
        for &st in &switch_targets {
            let Some(st_blk) = ir.block(st) else {
                continue;
            };
            for p in &st_blk.preds {
                if p.edge.is_catch() || p.block == d {
                    continue;
                }
                fuel.consume(1).map_err(|_| ())?;
                if let Some(slot) = reaches_d_or_target.get_mut(p.block.index()) {
                    if !*slot {
                        *slot = true;
                        queue.push_back(p.block);
                    }
                }
            }
        }
        while let Some(curr) = queue.pop_front() {
            fuel.consume(1).map_err(|_| ())?;
            let Some(cblk) = ir.block(curr) else {
                continue;
            };
            for p in &cblk.preds {
                if p.edge.is_catch() {
                    continue;
                }
                fuel.consume(1).map_err(|_| ())?;
                if let Some(slot) = reaches_d_or_target.get_mut(p.block.index()) {
                    if !*slot {
                        *slot = true;
                        queue.push_back(p.block);
                    }
                }
            }
        }
        // Compute normal dominators so we can detect predecessors `pb` nested strictly inside
        // a switch arm of `D`: redirecting a sub-branch `pb -> T` out of a surviving loop-switch
        // while its enclosing case block stays in the loop causes `dexrs-structure` to hoist `pb`
        // outside the loop while `fallthrough()` moves `T` inside the switch (`structure: malformed`).
        let dom = super::NormalDom::compute(ir, fuel).map_err(|_| ())?;
        redirects.retain(|&ek, redir| {
            let pb = ek.block;
            let same_start = ir.block(pb).is_some_and(|b| b.start == dblk.start);
            let target_bad = reaches_d_or_target
                .get(redir.target.index())
                .copied()
                .unwrap_or(true);
            let nested_in_arm = dom.as_ref().is_none_or(|dom| {
                dom.dominates(d, pb)
                    && !(switch_targets.contains(&pb)
                        && ir
                            .block(pb)
                            .is_some_and(|b| matches!(b.term, Terminator::Goto(_))))
            });
            !(target_bad || nested_in_arm || same_start && covers_no_code(ir, pb))
        });
        if redirects.is_empty() {
            return Ok(None);
        }
    }

    Ok(Some(DispatcherPlan {
        dispatcher: d,
        carried_phis,
        redirects,
    }))
}

/// Returns `true` if dispatcher `d` remains reachable from `ir.entry` (across both normal and
/// catch edges) once `redirects` are applied. When `false`, `d` and all unreachable decoy
/// switch cases are eliminated completely, so unflattening is full even if unreachable decoy
/// cases still hold dynamic next-state expressions.
fn dispatcher_reachable_after_redirects(
    ir: &MethodIr,
    d: BlockId,
    redirects: &BTreeMap<EdgeKey, Redirect>,
    fuel: &mut Fuel,
) -> Result<bool, ()> {
    let mut visited = vec![false; ir.blocks.len()];
    let mut stack = Vec::new();
    if let Some(slot) = visited.get_mut(ir.entry.index()) {
        *slot = true;
        stack.push(ir.entry);
    } else {
        return Ok(true);
    }
    while let Some(ob) = stack.pop() {
        fuel.consume(1).map_err(|_| ())?;
        if ob == d {
            return Ok(true);
        }
        let Some(blk) = ir.block(ob) else {
            continue;
        };
        let mut push_edge = |edge: EdgeKind, orig: BlockId| {
            let target = redirects
                .get(&EdgeKey::new(ob, edge))
                .map_or(orig, |r| r.target);
            if let Some(slot) = visited.get_mut(target.index()) {
                if !*slot {
                    *slot = true;
                    stack.push(target);
                }
            }
        };
        match blk.term {
            Terminator::Goto(t) => {
                let edge = if blk.term_at.is_some() {
                    EdgeKind::Jump
                } else {
                    EdgeKind::Fallthrough
                };
                push_edge(edge, t);
            }
            Terminator::If { then_, else_, .. } => {
                push_edge(EdgeKind::IfTrue, then_);
                push_edge(EdgeKind::IfFalse, else_);
            }
            Terminator::Switch { table, default, .. } => {
                if let Some(st) = ir.switch_table(table) {
                    for c in &st.cases {
                        push_edge(EdgeKind::Switch(c.key), c.target);
                    }
                }
                push_edge(EdgeKind::SwitchDefault, default);
            }
            Terminator::Return(_) | Terminator::Throw(_) | Terminator::Unreachable => {}
        }
        for c in &blk.catches {
            if let Some(slot) = visited.get_mut(c.handler.index()) {
                if !*slot {
                    *slot = true;
                    stack.push(c.handler);
                }
            }
        }
    }
    Ok(false)
}

/// Resolved source of state keys in a bridge block `M -> D`.
enum BridgeSource<'a> {
    /// Direct integer phi in `M` whose incoming operands are constant `i32`s.
    IntPhi(&'a [ValueId]),
    /// String phi in `M` hashed by a single `hashCode` / proxy `Op::Invoke` defining `sv`.
    StrHashPhi {
        args: &'a [ValueId],
        inv_inst: InstId,
        inv_dst: ValueId,
    },
}

/// Attempts to resolve a merge bridge block `m` feeding `d` on pred index `d_pred_idx`.
///
/// Supports two sound bridge forms:
/// - **Int-phi bridge**: `m` contains only `Op::Phi`s, `sv` is one of them, and every
///   incoming `sv` operand is a known `i32` constant.
/// - **String-hash bridge**: `m` contains `Op::Phi`s + optional `String`-supertype
///   `Op::CheckCast`s + ONE `Op::Invoke` defining `sv` (calling a verified `hashcode_proxy`
///   or `String.hashCode()` / `Object.hashCode()` on a `str_phi` of `m`), and every incoming
///   `str_phi` operand is a known [`StrConst`].
#[allow(clippy::too_many_arguments, reason = "bridge resolution context")]
fn try_resolve_bridge(
    ir: &MethodIr,
    d: BlockId,
    state_phi_inst: InstId,
    m: BlockId,
    d_pred_idx: usize,
    sv: ValueId,
    table: &SwitchTable,
    default: BlockId,
    self_trampolines: &BTreeSet<BlockId>,
    switch_targets: &BTreeSet<BlockId>,
    carried_arg_slices: &[&[ValueId]],
    consts: &[Option<i32>],
    str_consts: &[Option<StrConst>],
    symbols: Option<&Symbols>,
    eval_facts: Option<&EvalFacts>,
    program: Option<&Program<'_>>,
    fuel: &mut Fuel,
) -> Result<Option<Vec<(EdgeKey, Redirect)>>, ()> {
    if self_trampolines.contains(&m) || m == ir.entry || switch_targets.contains(&m) {
        return Ok(None);
    }
    let Some(mblk) = ir.block(m) else {
        return Ok(None);
    };
    if !mblk.catches.is_empty() || mblk.preds.is_empty() {
        return Ok(None);
    }
    if mblk.term != Terminator::Goto(d) {
        return Ok(None);
    }
    if mblk
        .preds
        .iter()
        .any(|p| p.edge.is_catch() || self_trampolines.contains(&p.block) || p.block == m)
    {
        return Ok(None);
    }

    let eff_symbols = symbols.or_else(|| program.map(Program::symbols));

    // Classify every instruction in `M`: phis, optional safe String-supertype casts, and at
    // most one 1-arg `Invoke` returning `sv`.
    let mut m_phis: BTreeMap<ValueId, &[ValueId]> = BTreeMap::new();
    let mut m_casts: BTreeMap<ValueId, ValueId> = BTreeMap::new();
    let mut m_invoke: Option<(InstId, ValueId, InvokeKind, dexrs_model::MethodId, ValueId)> = None;
    for &i in &mblk.insts {
        fuel.consume(1).map_err(|_| ())?;
        let Some(op) = ir.inst(i).map(|x| x.op) else {
            return Ok(None);
        };
        match op {
            Op::Phi { dst, args } => {
                let slice = ir.operands_of(args);
                if slice.len() != mblk.preds.len() {
                    return Ok(None);
                }
                m_phis.insert(dst, slice);
            }
            Op::CheckCast { dst, obj, ty } => {
                // Only accept casts that cannot throw on a `java.lang.String`.
                let Some(s) = eff_symbols else {
                    return Ok(None);
                };
                if !matches!(
                    s.type_desc(ty),
                    "Ljava/lang/String;"
                        | "Ljava/lang/Object;"
                        | "Ljava/lang/CharSequence;"
                        | "Ljava/io/Serializable;"
                        | "Ljava/lang/Comparable;"
                ) {
                    return Ok(None);
                }
                m_casts.insert(dst, obj);
            }
            Op::Invoke {
                dst: Some(inv_dst),
                kind,
                target: InvokeTarget::Method(mid),
                args,
            } => {
                if m_invoke.is_some() {
                    return Ok(None);
                }
                let &[arg0] = ir.operands_of(args) else {
                    return Ok(None);
                };
                m_invoke = Some((i, inv_dst, kind, mid, arg0));
            }
            _ => return Ok(None),
        }
    }

    let source = if let Some((inv_inst, inv_dst, kind, mid, arg0)) = m_invoke {
        if inv_dst != sv {
            return Ok(None);
        }
        let valid_hash = match kind {
            InvokeKind::Static => {
                let resolved_mid = if let Some(p) = program {
                    match p.resolve_method(mid, InvokeKind::Static) {
                        Resolution::Defined { class, def }
                        | Resolution::DefinedInSuper {
                            found: class, def, ..
                        } => p
                            .get_class_by_id(class)
                            .and_then(|cd| cd.methods.get(def))
                            .map_or(mid, |md| md.id),
                        _ => mid,
                    }
                } else {
                    mid
                };
                if eval_facts.is_some_and(|ef| ef.is_hashcode_proxy(resolved_mid)) {
                    let proxy_class = eff_symbols
                        .and_then(|s| s.get_method(resolved_mid))
                        .map(|ms| ms.class);
                    let cur_class = eff_symbols
                        .and_then(|s| s.get_method(ir.method))
                        .map(|ms| ms.class);
                    match proxy_class {
                        Some(pc) if cur_class == Some(pc) => true,
                        Some(pc) if eval_facts.is_some_and(|ef| ef.init_pure(pc)) => true,
                        Some(pc) => match program {
                            Some(p) => static_init_chain_has_no_clinit(p, pc, fuel)?,
                            None => false,
                        },
                        None => false,
                    }
                } else {
                    false
                }
            }
            InvokeKind::Virtual => is_string_or_object_hashcode(eff_symbols, mid),
            _ => false,
        };
        if !valid_hash {
            return Ok(None);
        }
        // Trace `arg0` back through `m_casts` to a phi of `M`, requiring every cast in `M`
        // to lie strictly on this chain (no unrelated/dropped casts).
        let mut cur = arg0;
        let mut used_casts: BTreeSet<ValueId> = BTreeSet::new();
        for _ in 0..8 {
            if let Some(&src) = m_casts.get(&cur) {
                if !used_casts.insert(cur) {
                    return Ok(None);
                }
                cur = src;
            } else {
                break;
            }
        }
        if used_casts.len() != m_casts.len() {
            return Ok(None);
        }
        let Some(&m_str_args) = m_phis.get(&cur) else {
            return Ok(None);
        };
        BridgeSource::StrHashPhi {
            args: m_str_args,
            inv_inst,
            inv_dst,
        }
    } else {
        if !m_casts.is_empty() {
            return Ok(None);
        }
        let Some(&m_state_args) = m_phis.get(&sv) else {
            return Ok(None);
        };
        BridgeSource::IntPhi(m_state_args)
    };

    // Verify no value defined in `M` escapes in a way that prevents bypassing `M`:
    // - No `m_phis`, `m_casts`, or `inv_dst` may be used by any terminator.
    // - `m_casts` may ONLY be used by casts/invoke inside `M`.
    // - `inv_dst` (in string-hash bridge) may ONLY be used by `D`'s `state_phi_inst`.
    // - `m_phis` may ONLY be used by `D`'s phis or (for string-hash bridge) casts/invoke in `M`.
    let bridge_inv_dst = match source {
        BridgeSource::IntPhi(_) => None,
        BridgeSource::StrHashPhi { inv_dst, .. } => Some(inv_dst),
    };
    let bridge_inv_inst = match source {
        BridgeSource::IntPhi(_) => None,
        BridgeSource::StrHashPhi { inv_inst, .. } => Some(inv_inst),
    };
    let is_m_def = |u: ValueId| {
        m_phis.contains_key(&u) || m_casts.contains_key(&u) || bridge_inv_dst == Some(u)
    };
    for (bi, blk) in ir.blocks.iter().enumerate() {
        fuel.consume(1).map_err(|_| ())?;
        let b = BlockId(bi as u32);
        if blk.term.uses().into_iter().flatten().any(is_m_def) {
            return Ok(None);
        }
        for &i in &blk.insts {
            fuel.consume(1).map_err(|_| ())?;
            let Some(inst) = ir.inst(i) else {
                continue;
            };
            if b == m && (matches!(inst.op, Op::CheckCast { .. }) || Some(i) == bridge_inv_inst) {
                // Inside `M`'s cast/invoke chain, `inv_dst` itself cannot be used.
                if let Some(idst) = bridge_inv_dst {
                    if ir.uses_of(inst).any(|u| u == idst) {
                        return Ok(None);
                    }
                }
                continue;
            }
            if b == d && inst.op.is_phi() {
                // `D`'s phis may read `m_phis`, and `state_phi_inst` may read `inv_dst`;
                // `m_casts` and carried-phi uses of `inv_dst` are forbidden.
                for u in ir.uses_of(inst) {
                    if m_casts.contains_key(&u) {
                        return Ok(None);
                    }
                    if bridge_inv_dst == Some(u) && i != state_phi_inst {
                        return Ok(None);
                    }
                }
                continue;
            }
            if ir.uses_of(inst).any(is_m_def) {
                return Ok(None);
            }
        }
    }

    let mut out = Vec::with_capacity(mblk.preds.len());
    for (k, mp) in mblk.preds.iter().enumerate() {
        fuel.consume(1).map_err(|_| ())?;
        let key_val = match source {
            BridgeSource::IntPhi(m_state_args) => {
                let Some(&sv_k) = m_state_args.get(k) else {
                    return Ok(None);
                };
                let Some(v) = consts.get(sv_k.index()).copied().flatten() else {
                    return Ok(None);
                };
                v
            }
            BridgeSource::StrHashPhi {
                args: m_str_args, ..
            } => {
                let Some(&s_k) = m_str_args.get(k) else {
                    return Ok(None);
                };
                let Some(sc) = str_consts.get(s_k.index()).copied().flatten() else {
                    return Ok(None);
                };
                let Some(h) = str_const_hash(ir, sc, eff_symbols) else {
                    return Ok(None);
                };
                h
            }
        };
        let (target, d_edge) = resolve_switch(table, default, key_val);
        if self_trampolines.contains(&target)
            || target == m
            || target == ir.entry
            || is_handler_block(ir, target)
        {
            return Ok(None);
        }
        let mut carried = Vec::with_capacity(carried_arg_slices.len());
        for slice in carried_arg_slices {
            let Some(&orig_v) = slice.get(d_pred_idx) else {
                return Ok(None);
            };
            let resolved = if let Some(&m_args) = m_phis.get(&orig_v) {
                let Some(&v) = m_args.get(k) else {
                    return Ok(None);
                };
                v
            } else {
                orig_v
            };
            carried.push(resolved);
        }
        out.push((
            EdgeKey::new(mp.block, mp.edge),
            Redirect {
                target,
                d_edge,
                carried,
            },
        ));
    }
    Ok(Some(out))
}

/// Whether `cd` declares a `<clinit>` static initializer method.
fn class_has_clinit(symbols: &Symbols, cd: &dexrs_model::ClassDef) -> bool {
    cd.methods.iter().any(|md| {
        symbols
            .get_method(md.id)
            .and_then(|ms| symbols.get_string(ms.name))
            == Some("<clinit>")
    })
}

/// Whether interface `cd` declares a default method (an instance method with code).
fn iface_has_default_methods(cd: &dexrs_model::ClassDef) -> bool {
    cd.is_interface()
        && cd
            .methods
            .iter()
            .any(|m| !m.access.is_static() && !m.access.is_abstract() && m.code.is_some())
}

/// Returns `Ok(true)` iff initialising `proxy_class` (JLS §12.4.2: the class itself, its
/// superclasses up to `java.lang.Object`, and any superinterfaces with default methods) is
/// completely resolved within `program` and runs NO `<clinit>`. Any external/unresolved class
/// or superinterface, cycle, hierarchy bound overflow, or `<clinit>` fails closed (`Ok(false)`).
fn static_init_chain_has_no_clinit(
    program: &Program<'_>,
    proxy_class: TypeId,
    fuel: &mut Fuel,
) -> Result<bool, ()> {
    const MAX_INIT_CHAIN_STEPS: usize = 4096;
    let symbols = program.symbols();
    let Some(root_cd) = program.class(proxy_class) else {
        return Ok(false);
    };
    if class_has_clinit(symbols, root_cd) {
        return Ok(false);
    }
    if root_cd.is_interface() {
        return Ok(true);
    }
    let mut seen_classes: BTreeSet<TypeId> = BTreeSet::new();
    seen_classes.insert(proxy_class);
    let mut iface_stack: Vec<TypeId> = root_cd.interfaces.iter().copied().collect();
    let mut cur_sup = root_cd.superclass;
    let mut steps = 0usize;
    while let Some(sup) = cur_sup {
        fuel.consume(1).map_err(|_| ())?;
        steps += 1;
        if steps > MAX_INIT_CHAIN_STEPS {
            return Ok(false);
        }
        if symbols.type_desc(sup) == "Ljava/lang/Object;" {
            break;
        }
        if !seen_classes.insert(sup) {
            return Ok(false);
        }
        let Some(sup_cd) = program.class(sup) else {
            return Ok(false);
        };
        if class_has_clinit(symbols, sup_cd) {
            return Ok(false);
        }
        iface_stack.extend(sup_cd.interfaces.iter().copied());
        cur_sup = sup_cd.superclass;
    }
    let mut seen_ifaces: BTreeSet<TypeId> = BTreeSet::new();
    while let Some(iface) = iface_stack.pop() {
        fuel.consume(1).map_err(|_| ())?;
        steps += 1;
        if steps > MAX_INIT_CHAIN_STEPS {
            return Ok(false);
        }
        if !seen_ifaces.insert(iface) {
            continue;
        }
        let Some(icd) = program.class(iface) else {
            return Ok(false);
        };
        if iface_has_default_methods(icd) && class_has_clinit(symbols, icd) {
            return Ok(false);
        }
        iface_stack.extend(icd.interfaces.iter().copied());
    }
    Ok(true)
}

/// On-demand Braun et al. SSA builder for carried dispatcher variables.
struct BraunSsa<'a> {
    ir: &'a MethodIr,
    carried_phis: &'a [CarriedPhi],
    carried_index: &'a BTreeMap<ValueId, usize>,
    vmap: &'a [Option<ValueId>],
    new_preds: &'a [Vec<RewrittenPred>],
    redirect_list: &'a [Redirect],
    old_of: &'a [BlockId],
    dispatcher_new: Option<BlockId>,
    memo: BTreeMap<(usize, BlockId), ValueId>,
    visiting: BTreeSet<(usize, BlockId)>,
    created_phis: Vec<InstId>,
}

/// One non-recursive step along an incoming edge during iterative Braun SSA lookup.
enum EdgeStep {
    /// Edge directly supplies a mapped `ValueId` without traversing further.
    Value(ValueId),
    /// Edge delegates to reading carried variable `var` at block `nb`.
    Read { var: usize, nb: BlockId },
}

/// Explicit heap-stack frame for iterative [`BraunSsa::read_var`].
enum SsaFrame {
    /// Resolving a single-predecessor block without materializing a phi.
    SinglePred { var: usize, nb: BlockId },
    /// Filling arguments of a materialized phi across all incoming predecessors of `nb`.
    PhiArgs {
        var: usize,
        nb: BlockId,
        phi_inst: InstId,
        phi_dst: ValueId,
        next_pred: usize,
        args: Vec<ValueId>,
    },
}

impl BraunSsa<'_> {
    /// Resolves one incoming edge step for carried variable `var` without recursion.
    fn step_edge(&self, var: usize, pred: RewrittenPred) -> Result<EdgeStep, bool> {
        if let Some(ridx) = pred.redirect_idx {
            let redir = self.redirect_list.get(ridx).ok_or(false)?;
            let orig_val = *redir.carried.get(var).ok_or(false)?;
            if let Some(&q) = self.carried_index.get(&orig_val) {
                Ok(EdgeStep::Read {
                    var: q,
                    nb: pred.new_pred,
                })
            } else {
                self.vmap
                    .get(orig_val.index())
                    .copied()
                    .flatten()
                    .map(EdgeStep::Value)
                    .ok_or(false)
            }
        } else {
            Ok(EdgeStep::Read {
                var,
                nb: pred.new_pred,
            })
        }
    }

    /// Returns the new `ValueId` of carried variable `var` at the entry of new block `nb`.
    ///
    /// Uses an explicit heap stack so arbitrarily deep linear CFG chains never overflow the
    /// Rust thread stack, charging `fuel` on every traversal and unwind step.
    fn read_var(
        &mut self,
        var: usize,
        nb: BlockId,
        b: &mut IrBuilder,
        fuel: &mut Fuel,
    ) -> Result<ValueId, bool> {
        let mut frames: Vec<SsaFrame> = Vec::new();
        let mut query: Option<(usize, BlockId)> = Some((var, nb));
        let mut value: Option<ValueId> = None;

        loop {
            if let Some((q_var, q_nb)) = query.take() {
                fuel.consume(1).map_err(|_| true)?;
                if let Some(&v) = self.memo.get(&(q_var, q_nb)) {
                    if frames.is_empty() {
                        return Ok(v);
                    }
                    value = Some(v);
                    continue;
                }
                if self.dispatcher_new == Some(q_nb) {
                    let old_v = self.carried_phis.get(q_var).ok_or(false)?.old_val;
                    let mapped = self
                        .vmap
                        .get(old_v.index())
                        .copied()
                        .flatten()
                        .ok_or(false)?;
                    self.memo.insert((q_var, q_nb), mapped);
                    if frames.is_empty() {
                        return Ok(mapped);
                    }
                    value = Some(mapped);
                    continue;
                }
                let preds = self.new_preds.get(q_nb.index()).ok_or(false)?;
                if preds.is_empty() {
                    return Err(false);
                }
                if preds.len() == 1 && !self.visiting.contains(&(q_var, q_nb)) {
                    let p = *preds.first().ok_or(false)?;
                    self.visiting.insert((q_var, q_nb));
                    frames.push(SsaFrame::SinglePred {
                        var: q_var,
                        nb: q_nb,
                    });
                    match self.step_edge(q_var, p)? {
                        EdgeStep::Value(v) => value = Some(v),
                        EdgeStep::Read { var: nv, nb: nnb } => query = Some((nv, nnb)),
                    }
                    continue;
                }
                // Multiple predecessors (or cycle): materialize a phi at `q_nb` and memoize
                // BEFORE descending into predecessors.
                let hint = self.carried_phis.get(q_var).ok_or(false)?.hint;
                let ob = *self.old_of.get(q_nb.index()).ok_or(false)?;
                let start = self.ir.block(ob).ok_or(false)?.start;
                let phi_dst = b.new_value(hint);
                let phi_inst = b.push_inst(
                    q_nb,
                    Op::Phi {
                        dst: phi_dst,
                        args: Operands::EMPTY,
                    },
                    start,
                );
                self.memo.insert((q_var, q_nb), phi_dst);
                self.created_phis.push(phi_inst);
                let first_pred = *preds.first().ok_or(false)?;
                frames.push(SsaFrame::PhiArgs {
                    var: q_var,
                    nb: q_nb,
                    phi_inst,
                    phi_dst,
                    next_pred: 1,
                    args: Vec::with_capacity(preds.len()),
                });
                match self.step_edge(q_var, first_pred)? {
                    EdgeStep::Value(v) => value = Some(v),
                    EdgeStep::Read { var: nv, nb: nnb } => query = Some((nv, nnb)),
                }
                continue;
            }

            let v = value.take().ok_or(false)?;
            let Some(top) = frames.last_mut() else {
                return Ok(v);
            };
            fuel.consume(1).map_err(|_| true)?;
            match top {
                SsaFrame::SinglePred {
                    var: f_var,
                    nb: f_nb,
                } => {
                    let key = (*f_var, *f_nb);
                    frames.pop();
                    self.visiting.remove(&key);
                    self.memo.insert(key, v);
                    value = Some(v);
                }
                SsaFrame::PhiArgs {
                    var: f_var,
                    nb: f_nb,
                    phi_inst,
                    phi_dst,
                    next_pred,
                    args,
                } => {
                    args.push(v);
                    let preds = self.new_preds.get(f_nb.index()).ok_or(false)?;
                    if let Some(&p) = preds.get(*next_pred) {
                        *next_pred += 1;
                        let q_var = *f_var;
                        match self.step_edge(q_var, p)? {
                            EdgeStep::Value(ev) => value = Some(ev),
                            EdgeStep::Read { var: nv, nb: nnb } => query = Some((nv, nnb)),
                        }
                    } else {
                        let phi_inst = *phi_inst;
                        let phi_dst = *phi_dst;
                        let completed_args = std::mem::take(args);
                        frames.pop();
                        b.set_phi_args(phi_inst, &completed_args);
                        value = Some(phi_dst);
                    }
                }
            }
        }
    }

    /// Returns the new `ValueId` of carried variable `var` arriving along edge `pred`.
    fn edge_val(
        &mut self,
        var: usize,
        pred: RewrittenPred,
        b: &mut IrBuilder,
        fuel: &mut Fuel,
    ) -> Result<ValueId, bool> {
        match self.step_edge(var, pred)? {
            EdgeStep::Value(v) => Ok(v),
            EdgeStep::Read { var, nb } => self.read_var(var, nb, b, fuel),
        }
    }
}

/// Computes the outgoing normal edges `(EdgeKind, target_old_block)` of `ob` after redirects.
fn rewritten_normal_succs(
    ir: &MethodIr,
    ob: BlockId,
    redirects: &BTreeMap<EdgeKey, usize>,
    redirect_list: &[Redirect],
) -> Option<Vec<(EdgeKind, BlockId, Option<usize>)>> {
    let blk = ir.block(ob)?;
    let resolve = |edge: EdgeKind, orig: BlockId| -> (EdgeKind, BlockId, Option<usize>) {
        if let Some(&ridx) = redirects.get(&EdgeKey::new(ob, edge)) {
            if let Some(r) = redirect_list.get(ridx) {
                return (edge, r.target, Some(ridx));
            }
        }
        (edge, orig, None)
    };
    let mut out = Vec::new();
    match blk.term {
        Terminator::Goto(t) => {
            let edge = if blk.term_at.is_some() {
                EdgeKind::Jump
            } else {
                EdgeKind::Fallthrough
            };
            out.push(resolve(edge, t));
        }
        Terminator::If { then_, else_, .. } => {
            out.push(resolve(EdgeKind::IfTrue, then_));
            out.push(resolve(EdgeKind::IfFalse, else_));
        }
        Terminator::Switch { table, default, .. } => {
            let t = ir.switch_table(table)?;
            for c in &t.cases {
                out.push(resolve(EdgeKind::Switch(c.key), c.target));
            }
            out.push(resolve(EdgeKind::SwitchDefault, default));
        }
        Terminator::Return(_) | Terminator::Throw(_) | Terminator::Unreachable => {}
    }
    Some(out)
}

/// Rebuilds `ir` with `plan`'s redirected transitions and Braun SSA for carried variables.
///
/// Returns `Err(true)` on fuel exhaustion, `Err(false)` on internal rebuild failure.
fn rebuild_unflattened(
    ir: &MethodIr,
    plan: &DispatcherPlan,
    throwable: Option<TypeId>,
    fuel: &mut Fuel,
) -> Result<Option<MethodIr>, bool> {
    let n_blocks = ir.blocks.len();
    fuel.consume((n_blocks + ir.insts.len() + ir.values.len()) as u64)
        .map_err(|_| true)?;

    // Flatten redirect table into a dense slice + index map for Copy access in `RewrittenPred`.
    let mut redirect_list: Vec<Redirect> = Vec::with_capacity(plan.redirects.len());
    let mut redirect_idx_map: BTreeMap<EdgeKey, usize> = BTreeMap::new();
    for (&k, r) in &plan.redirects {
        let idx = redirect_list.len();
        redirect_list.push(r.clone());
        redirect_idx_map.insert(k, idx);
    }

    // 1. Reachability from `ir.entry` in the redirected CFG.
    let mut reachable = vec![false; n_blocks];
    let mut stack = vec![ir.entry];
    if let Some(slot) = reachable.get_mut(ir.entry.index()) {
        *slot = true;
    } else {
        return Err(false);
    }
    while let Some(ob) = stack.pop() {
        let Some(succs) = rewritten_normal_succs(ir, ob, &redirect_idx_map, &redirect_list) else {
            return Err(false);
        };
        for (_, target, _) in succs {
            if let Some(slot) = reachable.get_mut(target.index()) {
                if !*slot {
                    *slot = true;
                    stack.push(target);
                }
            }
        }
        if let Some(blk) = ir.block(ob) {
            for c in &blk.catches {
                if let Some(slot) = reachable.get_mut(c.handler.index()) {
                    if !*slot {
                        *slot = true;
                        stack.push(c.handler);
                    }
                }
            }
        }
    }

    // 2. Allocate blocks and non-carried values in `IrBuilder`.
    let mut b = IrBuilder::new(ir.method, ir.meta.clone());
    for d in &ir.array_data {
        b.add_array_data(d.clone());
    }
    for t in &ir.texts {
        b.add_text(t.clone());
    }
    for e in &ir.externs {
        b.add_extern(e.clone());
    }
    for ef in &ir.extern_fields {
        b.add_extern_field(ef.clone());
    }

    let mut bmap: Vec<Option<BlockId>> = vec![None; n_blocks];
    let mut old_of: Vec<BlockId> = Vec::new();
    for (bi, blk) in ir.blocks.iter().enumerate() {
        if reachable.get(bi).copied().unwrap_or(false) {
            let nb = b.new_block(blk.start);
            if let Some(slot) = bmap.get_mut(bi) {
                *slot = Some(nb);
            }
            old_of.push(BlockId(bi as u32));
        }
    }
    let entry = bmap.get(ir.entry.index()).copied().flatten().ok_or(false)?;
    b.set_entry(entry);

    let dispatcher_new = bmap.get(plan.dispatcher.index()).copied().flatten();
    let exception_hints = exception_hints_for_reachable(ir, &reachable, throwable);

    let mut carried_index: BTreeMap<ValueId, usize> = BTreeMap::new();
    for (idx, cp) in plan.carried_phis.iter().enumerate() {
        carried_index.insert(cp.old_val, idx);
    }

    let mut vmap: Vec<Option<ValueId>> = vec![None; ir.values.len()];
    for &p in &ir.params {
        let hint = ir.value(p).map_or(TypeHint::Ref, |v| v.hint);
        if let Some(slot) = vmap.get_mut(p.index()) {
            *slot = Some(b.new_param(hint));
        }
    }
    for (vi, value) in ir.values.iter().enumerate() {
        let def = match value.def {
            Def::Param(_) => continue,
            Def::Inst(i) | Def::Phi(i) | Def::Exception(i) => i,
        };
        let in_reach = ir
            .inst(def)
            .is_some_and(|x| reachable.get(x.block.index()).copied().unwrap_or(false));
        if !in_reach {
            continue;
        }
        let hint = exception_hints.get(&def).copied().unwrap_or(value.hint);
        if let Some(slot) = vmap.get_mut(vi) {
            *slot = Some(b.new_value(hint));
        }
    }

    // 3. Build canonical `new_preds` for every new block (exact `IrBuilder::finish` order).
    let num_new = old_of.len();
    let mut new_preds: Vec<Vec<RewrittenPred>> = vec![Vec::new(); num_new];
    for (nb_idx, &ob) in old_of.iter().enumerate() {
        let nb = BlockId(nb_idx as u32);
        let succs =
            rewritten_normal_succs(ir, ob, &redirect_idx_map, &redirect_list).ok_or(false)?;
        for (edge, target_ob, ridx) in succs {
            let target_nb = bmap
                .get(target_ob.index())
                .copied()
                .flatten()
                .ok_or(false)?;
            if let Some(list) = new_preds.get_mut(target_nb.index()) {
                list.push(RewrittenPred {
                    old_pred: ob,
                    new_pred: nb,
                    edge,
                    redirect_idx: ridx,
                });
            }
        }
        if let Some(blk) = ir.block(ob) {
            for c in &blk.catches {
                if let Some(h_nb) = bmap.get(c.handler.index()).copied().flatten() {
                    if let Some(list) = new_preds.get_mut(h_nb.index()) {
                        list.push(RewrittenPred {
                            old_pred: ob,
                            new_pred: nb,
                            edge: EdgeKind::Catch(c.ty),
                            redirect_idx: None,
                        });
                    }
                }
            }
        }
    }

    // 4. Build rewritten switch tables per block (since two blocks sharing a table could
    //    theoretically redirect different cases).
    let mut block_tables: BTreeMap<BlockId, SwitchId> = BTreeMap::new();
    for &ob in &old_of {
        let Some(blk) = ir.block(ob) else {
            continue;
        };
        if let Terminator::Switch { table, .. } = blk.term {
            let t = ir.switch_table(table).ok_or(false)?;
            let mut cases = t.cases.clone();
            for c in &mut cases {
                let target_ob = redirect_idx_map
                    .get(&EdgeKey::new(ob, EdgeKind::Switch(c.key)))
                    .and_then(|&idx| redirect_list.get(idx))
                    .map_or(c.target, |r| r.target);
                c.target = bmap
                    .get(target_ob.index())
                    .copied()
                    .flatten()
                    .ok_or(false)?;
            }
            let nid = b.add_switch_table(SwitchTable { cases });
            block_tables.insert(ob, nid);
        }
    }

    // 5. Emit instructions, terminators, and catches using Braun SSA for carried values.
    let mut ssa = BraunSsa {
        ir,
        carried_phis: &plan.carried_phis,
        carried_index: &carried_index,
        vmap: &vmap,
        new_preds: &new_preds,
        redirect_list: &redirect_list,
        old_of: &old_of,
        dispatcher_new,
        memo: BTreeMap::new(),
        visiting: BTreeSet::new(),
        created_phis: Vec::new(),
    };

    let mut existing_phis: Vec<(BlockId, InstId, InstId)> = Vec::new();

    for (nb_idx, &ob) in old_of.iter().enumerate() {
        let nb = BlockId(nb_idx as u32);
        let blk = ir.block(ob).ok_or(false)?;
        for &i in &blk.insts {
            let inst = ir.inst(i).ok_or(false)?;
            if let Op::Phi { dst, .. } = inst.op {
                let new_dst = vmap.get(dst.index()).copied().flatten().ok_or(false)?;
                let id = b.push_inst(
                    nb,
                    Op::Phi {
                        dst: new_dst,
                        args: Operands::EMPTY,
                    },
                    inst.at,
                );
                existing_phis.push((nb, id, i));
                continue;
            }
            let mut op = inst.op;
            let list: Vec<ValueId> = op
                .list()
                .map(|ops| ir.operands_of(ops).to_vec())
                .unwrap_or_default();
            let mut map_err: Option<bool> = None;
            let mapped_ok = remap_op(&mut op, |u, is_dst| {
                if is_dst {
                    vmap.get(u.index()).copied().flatten()
                } else if let Some(&var) = carried_index.get(&u) {
                    match ssa.read_var(var, nb, &mut b, fuel) {
                        Ok(v) => Some(v),
                        Err(e) => {
                            map_err = Some(e);
                            None
                        }
                    }
                } else {
                    vmap.get(u.index()).copied().flatten()
                }
            });
            if let Some(e) = map_err {
                return Err(e);
            }
            if mapped_ok.is_none() {
                return Err(false);
            }
            if op.list().is_some() {
                let mut mapped = Vec::with_capacity(list.len());
                for u in list {
                    let v = if let Some(&var) = carried_index.get(&u) {
                        ssa.read_var(var, nb, &mut b, fuel)?
                    } else {
                        vmap.get(u.index()).copied().flatten().ok_or(false)?
                    };
                    mapped.push(v);
                }
                let ops = b.operands(&mapped);
                set_list(&mut op, ops);
            }
            b.push_inst(nb, op, inst.at);
        }

        // Rewrite terminator targets via `redirect_idx_map` and map values via `ssa` / `vmap`.
        let mut term = blk.term;
        let resolve_target = |edge: EdgeKind, orig: BlockId| -> Option<BlockId> {
            let target_ob = redirect_idx_map
                .get(&EdgeKey::new(ob, edge))
                .and_then(|&idx| redirect_list.get(idx))
                .map_or(orig, |r| r.target);
            bmap.get(target_ob.index()).copied().flatten()
        };
        let mut map_term_val = |u: ValueId| -> Result<ValueId, bool> {
            if let Some(&var) = carried_index.get(&u) {
                ssa.read_var(var, nb, &mut b, fuel)
            } else {
                vmap.get(u.index()).copied().flatten().ok_or(false)
            }
        };
        match &mut term {
            Terminator::Goto(t) => {
                let edge = if blk.term_at.is_some() {
                    EdgeKind::Jump
                } else {
                    EdgeKind::Fallthrough
                };
                *t = resolve_target(edge, *t).ok_or(false)?;
            }
            Terminator::If {
                lhs,
                rhs,
                then_,
                else_,
                ..
            } => {
                *lhs = map_term_val(*lhs)?;
                if let Some(r) = rhs {
                    *r = map_term_val(*r)?;
                }
                *then_ = resolve_target(EdgeKind::IfTrue, *then_).ok_or(false)?;
                *else_ = resolve_target(EdgeKind::IfFalse, *else_).ok_or(false)?;
            }
            Terminator::Switch {
                key,
                table,
                default,
            } => {
                *key = map_term_val(*key)?;
                *table = *block_tables.get(&ob).ok_or(false)?;
                *default = resolve_target(EdgeKind::SwitchDefault, *default).ok_or(false)?;
            }
            Terminator::Return(Some(v)) | Terminator::Throw(v) => {
                *v = map_term_val(*v)?;
            }
            Terminator::Return(None) | Terminator::Unreachable => {}
        }
        b.set_term(nb, term, blk.term_at);
        for c in &blk.catches {
            if let Some(h_nb) = bmap.get(c.handler.index()).copied().flatten() {
                b.add_catch(nb, c.ty, h_nb);
            }
        }
    }

    // Sanity check that `IrBuilder::preds(nb)` matches `new_preds[nb]` 1-to-1 in order.
    for nb_idx in 0..num_new {
        let nb = BlockId(nb_idx as u32);
        let builder_preds = b.preds(nb);
        let expected = new_preds.get(nb_idx).ok_or(false)?;
        if builder_preds.len() != expected.len() {
            return Err(false);
        }
        for (bp, ep) in builder_preds.iter().zip(expected.iter()) {
            if bp.block != ep.new_pred || bp.edge != ep.edge {
                return Err(false);
            }
        }
    }

    // 6. Fill args of pre-existing phis.
    // Precompute `old_preds` index mapping once per block with phis (`O(P log P)` instead of
    // `O(phis * P^2)`), charging `fuel` per phi and per predecessor.
    let mut block_pred_indices: BTreeMap<BlockId, Vec<(RewrittenPred, usize)>> = BTreeMap::new();
    for &(nb, new_phi_id, old_phi_id) in &existing_phis {
        fuel.consume(1).map_err(|_| true)?;
        let Some(Op::Phi { args, .. }) = ir.inst(old_phi_id).map(|x| x.op) else {
            continue;
        };
        let old_args = ir.operands_of(args);
        let resolved_preds = match block_pred_indices.entry(nb) {
            Entry::Occupied(e) => e.into_mut(),
            Entry::Vacant(e) => {
                let ob = *old_of.get(nb.index()).ok_or(false)?;
                let old_preds = &ir.block(ob).ok_or(false)?.preds;
                fuel.consume(old_preds.len() as u64 + 1).map_err(|_| true)?;
                let mut old_pred_map: BTreeMap<EdgeKey, usize> = BTreeMap::new();
                for (j, q) in old_preds.iter().enumerate() {
                    old_pred_map
                        .entry(EdgeKey::new(q.block, q.edge))
                        .or_insert(j);
                }
                let preds = new_preds.get(nb.index()).ok_or(false)?;
                let mut resolved = Vec::with_capacity(preds.len());
                for &p in preds {
                    fuel.consume(1).map_err(|_| true)?;
                    let key = if let Some(ridx) = p.redirect_idx {
                        let redir = redirect_list.get(ridx).ok_or(false)?;
                        EdgeKey::new(plan.dispatcher, redir.d_edge)
                    } else {
                        EdgeKey::new(p.old_pred, p.edge)
                    };
                    let &j = old_pred_map.get(&key).ok_or(false)?;
                    resolved.push((p, j));
                }
                e.insert(resolved)
            }
        };
        let mut mapped = Vec::with_capacity(resolved_preds.len());
        for &(p, j) in resolved_preds.iter() {
            fuel.consume(1).map_err(|_| true)?;
            let old_arg = *old_args.get(j).ok_or(false)?;
            let new_arg = if let Some(&var) = carried_index.get(&old_arg) {
                ssa.edge_val(var, p, &mut b, fuel)?
            } else {
                vmap.get(old_arg.index()).copied().flatten().ok_or(false)?
            };
            mapped.push(new_arg);
        }
        b.set_phi_args(new_phi_id, &mapped);
    }

    // 7. Collapse trivial phis across both existing and Braun-created phis.
    let mut all_phis: Vec<InstId> = existing_phis.iter().map(|&(_, id, _)| id).collect();
    all_phis.extend(ssa.created_phis.iter().copied());
    collapse_trivial_phis(&mut b, &all_phis, fuel).map_err(|()| true)?;

    // 8. Local bindings for surviving values.
    for lb in &ir.local_bindings {
        if let Some(nv) = vmap.get(lb.value.index()).copied().flatten() {
            b.bind_local(lb.local, nv, lb.at);
        }
    }
    b.set_locals_ended(ir.locals_ended);

    let built = b.finish().map_err(|_| false)?;

    // 9. Clean up dead state constants and dead unused phis.
    match prune_dead_pure(&built, fuel) {
        Ok(Some(cleaned)) => Ok(Some(cleaned)),
        Ok(None) => Ok(Some(built)),
        Err(()) => Err(true),
    }
}
