//! Plan check of the two K4-8 builder rows in a suspend function without a machine
//! (`docs/KOTLIN.md` §4.2 as amended by `decisions-K4.md` K4-8; the row text is in
//! `.orchestration/plugins/reports/k4-builders-design.md` §2, §3 and its review amendments):
//!
//! - `suspendCoroutineUninterceptedOrReturn { c -> body }` (stdlib intrinsic): the inlined body
//!   uses the completion `K` as `c`; its value `r` is followed by the builder tail
//!   `if (r == S') probeCoroutineSuspended(K)` and returned.
//! - `suspendCancellableCoroutine { c -> body }` (kotlinx): `s = new CCI(intercepted(K), 1)`,
//!   `s.initCancellability()`, the body with `s` as `c`, `r = s.getResult()`, the builder tail,
//!   and `return r`.
//!
//! Only the tail-return use of `r` (use (a)) in a function without a machine is accepted here;
//! every other shape keeps its refusal (`refuse when unsure`).

use std::collections::{BTreeMap, BTreeSet};

use dexrs_ir::{
    BlockId, Cond, ConstValue, DomTree, EdgeKind, FieldTarget, InstId, InvokeKind, InvokeTarget,
    MethodIr, Op,
};
use dexrs_ir::{Def, Terminator, ValueId};
use dexrs_model::{MethodId, Program, Subtype, TypeId};

use super::canon::{charge_work, follow_empty_gotos, ir_pass_cost, is_sentinel_op, unwrap_cast};
use crate::cx::{KotlinRefusal, PlanCx};
use crate::plan::{RuntimeMap, RuntimeRole, shape};

/// The descriptor of the stdlib facade that holds `COROUTINE_SUSPENDED` and
/// `suspendCoroutineUninterceptedOrReturn` (the AST prints body sentinels through it).
pub(crate) const INTRINSICS_FACADE: &str = "Lkotlin/coroutines/intrinsics/IntrinsicsKt;";

/// Which builder row a tail belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum BuilderRow {
    /// `suspendCoroutineUninterceptedOrReturn`.
    UninterceptedOrReturn,
    /// `suspendCancellableCoroutine`.
    Cancellable,
}

/// The Unit tail-call check (`if (r == S'') return r; return Unit`) following a machine-less
/// builder's probe tail (`k4-builders-design.md` §1.4 (b)).
#[derive(Clone, Copy, Debug)]
pub(crate) struct UnitTail {
    /// Block whose terminator is `if (r == S'') return r else return Unit`.
    pub(crate) test_block: BlockId,
    /// The `r == S''` edge deleted by `invert_tail_call`.
    pub(crate) eq_edge: EdgeKind,
    /// The `r != S''` successor (returns `Unit`).
    pub(crate) ne_block: BlockId,
    /// The sentinel instruction `S''` deleted by `invert_tail_call`.
    pub(crate) s2_inst: InstId,
}

/// An accepted builder site of a function without a machine.
#[derive(Clone, Debug)]
pub(crate) struct BuilderSite {
    /// The row.
    pub(crate) row: BuilderRow,
    /// Instructions whose uses of the completion the row accounts for (inside the region,
    /// `intercepted(K)` of the prefix, `probe(K)` of the tail).
    pub(crate) k_insts: BTreeSet<InstId>,
    /// Blocks whose terminator may use the completion (branches inside the region).
    pub(crate) k_terms: BTreeSet<BlockId>,
    /// Sentinel definitions the row accounts for (`S'`, optional Unit-tail `S''`, and body
    /// sentinels in the region).
    pub(crate) sentinels: BTreeSet<InstId>,
    /// Present when the builder ends with the Unit tail-call check (use (b)).
    pub(crate) unit_tail: Option<UnitTail>,
}

fn escapes() -> KotlinRefusal {
    KotlinRefusal::new("coroutine: completion stored or passed elsewhere")
}

fn kotlinx() -> KotlinRefusal {
    KotlinRefusal::new("coroutine: kotlinx builder")
}

fn tail_unrecognised() -> KotlinRefusal {
    KotlinRefusal::new("coroutine: builder tail not recognised")
}

fn block_id(i: usize) -> Option<BlockId> {
    u32::try_from(i).ok().map(BlockId)
}

fn inst_id(i: usize) -> Option<InstId> {
    u32::try_from(i).ok().map(InstId)
}

/// Where a value is used: an instruction, or a block's terminator.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum UseAt {
    Inst(InstId),
    Term(BlockId),
}

/// Every use of every value, in instruction order.
fn use_index(ir: &MethodIr) -> BTreeMap<ValueId, Vec<UseAt>> {
    let mut uses: BTreeMap<ValueId, Vec<UseAt>> = BTreeMap::new();
    for (i, inst) in ir.insts.iter().enumerate() {
        let Some(id) = inst_id(i) else { continue };
        for u in ir.uses_of(inst) {
            uses.entry(u).or_default().push(UseAt::Inst(id));
        }
    }
    for (bi, blk) in ir.blocks.iter().enumerate() {
        let Some(b) = block_id(bi) else { continue };
        for u in blk.term.uses().into_iter().flatten() {
            uses.entry(u).or_default().push(UseAt::Term(b));
        }
    }
    uses
}

/// The defining instruction of `v` (`None` for a parameter).
fn def_inst(ir: &MethodIr, v: ValueId) -> Option<InstId> {
    match ir.value(v)?.def {
        Def::Inst(i) | Def::Phi(i) | Def::Exception(i) => Some(i),
        Def::Param(_) => None,
    }
}

/// The position of instruction `i` inside its block.
fn pos_in_block(ir: &MethodIr, i: InstId) -> Option<(BlockId, usize)> {
    let inst = ir.inst(i)?;
    let blk = ir.block(inst.block)?;
    let pos = blk.insts.iter().position(|&x| x == i)?;
    Some((inst.block, pos))
}

/// The region: whole blocks plus a partial start and end block.
struct Region {
    blocks: BTreeSet<BlockId>,
    start: (BlockId, usize),
    end: (BlockId, usize),
}

impl Region {
    fn has_inst(&self, ir: &MethodIr, i: InstId) -> bool {
        let Some((b, pos)) = pos_in_block(ir, i) else {
            return false;
        };
        if !self.blocks.contains(&b) {
            return false;
        }
        if b == self.start.0 && pos < self.start.1 {
            return false;
        }
        if b == self.end.0 && pos >= self.end.1 {
            return false;
        }
        true
    }

    fn has_term(&self, b: BlockId) -> bool {
        b != self.end.0 && self.blocks.contains(&b)
    }

    fn has_use(&self, ir: &MethodIr, u: UseAt) -> bool {
        match u {
            UseAt::Inst(i) => self.has_inst(ir, i),
            UseAt::Term(b) => self.has_term(b),
        }
    }
}

/// Blocks from which a `return` (or an exit other than a `throw`) is reachable without
/// passing `test`.
fn blocks_leaving_without(ir: &MethodIr, test: BlockId) -> BTreeSet<BlockId> {
    let mut bad = BTreeSet::new();
    let mut work = Vec::new();
    for (bi, blk) in ir.blocks.iter().enumerate() {
        let Some(b) = block_id(bi) else { continue };
        if b != test && matches!(blk.term, Terminator::Return(_) | Terminator::Unreachable) {
            bad.insert(b);
            work.push(b);
        }
    }
    while let Some(b) = work.pop() {
        let Some(blk) = ir.block(b) else { continue };
        for p in &blk.preds {
            if p.block != test && bad.insert(p.block) {
                work.push(p.block);
            }
        }
    }
    bad
}

/// Computes the region from `start` (block, first instruction) to `end` (the tail test block,
/// the first instruction after the region) and checks single entry, single exit and that no
/// monitor crosses it. `start_block` must dominate `end.0`.
fn build_region(
    ir: &MethodIr,
    dom: &DomTree,
    bad: &BTreeSet<BlockId>,
    start: (BlockId, usize),
    end: (BlockId, usize),
) -> Result<Region, KotlinRefusal> {
    let (sb, _) = start;
    let (tb, _) = end;
    if !dom.dominates(sb, tb) || bad.contains(&sb) {
        return Err(escapes());
    }
    let mut blocks = BTreeSet::new();
    if sb == tb {
        blocks.insert(sb);
    } else {
        for (bi, _) in ir.blocks.iter().enumerate() {
            let Some(b) = block_id(bi) else { continue };
            if b == tb || (dom.is_reachable(b) && dom.dominates(sb, b) && !bad.contains(&b)) {
                blocks.insert(b);
            }
        }
    }
    // Single entry: only the start block is entered from outside, and never from inside.
    for &b in &blocks {
        let Some(blk) = ir.block(b) else {
            return Err(escapes());
        };
        for p in &blk.preds {
            let inside = blocks.contains(&p.block) && !(p.block == tb && sb != tb);
            if b == sb {
                if inside || p.block == sb {
                    return Err(escapes());
                }
            } else if !inside {
                return Err(escapes());
            }
        }
    }
    // Single exit: every edge from a region block other than the test block stays inside.
    for &b in &blocks {
        if b == tb {
            continue;
        }
        let Some(blk) = ir.block(b) else {
            return Err(escapes());
        };
        if blk
            .succs
            .iter()
            .any(|s| !blocks.contains(&s.block) || s.block == sb)
        {
            return Err(escapes());
        }
    }
    let region = Region { blocks, start, end };
    // Every monitor instruction of the function lies in the region.
    for (i, inst) in ir.insts.iter().enumerate() {
        if matches!(inst.op, Op::MonitorEnter { .. } | Op::MonitorExit { .. }) {
            let Some(id) = inst_id(i) else {
                return Err(escapes());
            };
            if !region.has_inst(ir, id) {
                return Err(escapes());
            }
        }
    }
    Ok(region)
}

/// Whether `callee` has the shape of a suspend function whose continuation is its last
/// parameter (`(.., Continuation)Object`), the position `pos` being that parameter.
fn is_suspend_shaped_arg(
    program: &Program<'_>,
    runtime: &RuntimeMap,
    callee: MethodId,
    kind: InvokeKind,
    pos: usize,
    n_ops: usize,
) -> bool {
    let Some((ps, ret)) = shape::signature(program, callee) else {
        return true;
    };
    if pos + 1 != n_ops || ret != program.object_type() {
        return false;
    }
    // The receiver of an instance call is operand 0 but not a parameter.
    let has_recv = !matches!(kind, InvokeKind::Static);
    let param = if has_recv {
        pos.checked_sub(1)
    } else {
        Some(pos)
    };
    param
        .and_then(|i| ps.get(i))
        .is_some_and(|t| runtime.role_of_type(*t) == Some(RuntimeRole::Continuation))
}

/// Whether `m` is a static method of shape `(Continuation)Continuation` (by the
/// `Continuation` role).
fn is_continuation_map(
    program: &Program<'_>,
    runtime: &RuntimeMap,
    kind: InvokeKind,
    m: MethodId,
) -> bool {
    let is_cont = |t: TypeId| runtime.role_of_type(t) == Some(RuntimeRole::Continuation);
    matches!(kind, InvokeKind::Static)
        && shape::signature(program, m)
            .is_some_and(|(ps, ret)| matches!(ps, [p] if is_cont(*p)) && is_cont(ret))
}

/// The `Continuation` role type.
fn continuation_type(runtime: &RuntimeMap) -> Option<TypeId> {
    runtime.types(RuntimeRole::Continuation).first().copied()
}

/// The values that are `seeds` or a cast or phi of them only.
fn aliases_of(ir: &MethodIr, seeds: &BTreeSet<ValueId>) -> BTreeSet<ValueId> {
    super::canon::compute_value_aliases(ir, seeds, &BTreeSet::new(), &BTreeSet::new())
}

/// One recognised builder tail: the test block, `S'`, `r`, the probe block and the return.
struct Tail {
    test: BlockId,
    s_prime: InstId,
    r: ValueId,
    probe_inst: InstId,
}

/// Finds the builder tails of `ir` for completion `k`. A tail is an `if (r == S')` whose `S'`
/// is a sentinel defined last in the test block and used only by the test, and whose taken
/// branch holds only `probeCoroutineSuspended(K)` and falls through to the not-taken successor.
fn find_tails(
    ir: &MethodIr,
    program: &Program<'_>,
    runtime: &RuntimeMap,
    uses: &BTreeMap<ValueId, Vec<UseAt>>,
    k: ValueId,
) -> Vec<(Tail, BlockId, BlockId)> {
    if runtime.probe_coroutine_suspended().is_none() {
        return Vec::new();
    }
    let mut out = Vec::new();
    for (bi, blk) in ir.blocks.iter().enumerate() {
        let Some(b) = block_id(bi) else { continue };
        let Terminator::If {
            cond: cond @ (Cond::Eq | Cond::Ne),
            lhs,
            rhs: Some(rhs),
            then_,
            else_,
        } = blk.term
        else {
            continue;
        };
        let Some(&last) = blk.insts.last() else {
            continue;
        };
        for (sp, r) in [(lhs, rhs), (rhs, lhs)] {
            if sp == r || def_inst(ir, sp) != Some(last) {
                continue;
            }
            let Some(sp_inst) = ir.inst(last) else {
                continue;
            };
            if !is_sentinel_op(&sp_inst.op, program, runtime) {
                continue;
            }
            if uses.get(&sp).map_or(0, Vec::len) != 1 {
                continue;
            }
            let (probe_b, skip_b) = if cond == Cond::Eq {
                (then_, else_)
            } else {
                (else_, then_)
            };
            let Some(pblk) = ir.block(probe_b) else {
                continue;
            };
            if !pblk.catches.is_empty() || pblk.preds.len() != 1 {
                continue;
            }
            let Terminator::Goto(next) = pblk.term else {
                continue;
            };
            if follow_empty_gotos(ir, next) != follow_empty_gotos(ir, skip_b) {
                continue;
            }
            let mut probe_inst = None;
            let mut ok = true;
            for &ii in &pblk.insts {
                match ir.inst(ii).map(|x| x.op) {
                    Some(Op::Invoke {
                        kind: InvokeKind::Static,
                        target: InvokeTarget::Method(m),
                        args,
                        dst: None,
                    }) if runtime.is_probe_coroutine_suspended(m) && probe_inst.is_none() => {
                        let ops = ir.operands_of(args);
                        if ops.len() == 1 && ops.first().is_some_and(|&a| unwrap_cast(ir, a) == k) {
                            probe_inst = Some(ii);
                        } else {
                            ok = false;
                        }
                    }
                    Some(Op::CheckCast { obj, .. }) if unwrap_cast(ir, obj) == k => {}
                    _ => ok = false,
                }
            }
            if let (true, Some(pi)) = (ok, probe_inst) {
                out.push((
                    Tail {
                        test: b,
                        s_prime: last,
                        r,
                        probe_inst: pi,
                    },
                    probe_b,
                    skip_b,
                ));
                break;
            }
        }
    }
    out
}

/// The plan check of the builder rows for a suspend function without a machine: `Ok(None)`
/// when the function has no builder tail (or one of the `suspendCoroutine` row, which keeps
/// its own check), `Ok(Some(site))` for an exact site, else the row's refusal.
pub(crate) fn check_machineless_builder(
    ir: &MethodIr,
    cx: &PlanCx<'_>,
    completion: ValueId,
) -> Result<Option<BuilderSite>, KotlinRefusal> {
    let program = cx.program();
    let runtime = cx.kotlin().runtime();
    if !charge_work(ir_pass_cost(ir).saturating_mul(4)) || !cx.charge(ir_pass_cost(ir)) {
        return Err(KotlinRefusal::new("budget"));
    }
    let uses = use_index(ir);
    let tails = find_tails(ir, program, runtime, &uses, completion);
    if tails.len() > 1 {
        return Err(escapes());
    }
    let Some((tail, _probe_b, skip_b)) = tails.into_iter().next() else {
        return Ok(None);
    };
    // The `suspendCoroutine` row takes precedence (its own check in `check_completion_uses`).
    if let Some(sc) = runtime.safe_continuation() {
        if ir
            .insts
            .iter()
            .any(|i| matches!(i.op, Op::NewInstance { ty, .. } if ty == sc))
        {
            return Ok(None);
        }
    }
    let k_aliases = aliases_of(ir, &BTreeSet::from([completion]));

    // Use (a): `r` returned (`return r`).
    // Use (b): Unit tail-call check (`S'' = getCS(); if (r == S'') return r; return Unit`).
    let ret_b = follow_empty_gotos(ir, skip_b);
    let ret_blk = ir.block(ret_b).ok_or_else(tail_unrecognised)?;
    if !ret_blk.catches.is_empty() {
        return Err(tail_unrecognised());
    }
    let (unit_tail, eq_ret_b) = if is_return_r_block(ir, ret_blk, tail.r) {
        (None, None)
    } else if let Some((ut, eq_b)) = match_unit_tail(ir, ret_b, ret_blk, tail.r, program, runtime) {
        (Some(ut), Some(eq_b))
    } else {
        return Err(tail_unrecognised());
    };
    // `r` has no use other than the probe test and its tail return / Unit check (and casts there).
    if uses.get(&tail.r).is_some_and(|us| {
        us.iter().any(|u| match *u {
            UseAt::Term(b) => b != tail.test && b != ret_b && Some(b) != eq_ret_b,
            UseAt::Inst(i) => {
                let ib = ir.inst(i).map(|x| x.block);
                (ib != Some(ret_b) && ib != eq_ret_b)
                    || !matches!(ir.inst(i).map(|x| x.op), Some(Op::CheckCast { .. }))
            }
        })
    }) {
        // A `getResult` value used before the test: the CCI row's adjacency (amendment 4).
        let is_get_result = runtime.kotlinx_cancellable().is_some_and(|c| {
            def_inst(ir, tail.r).and_then(|i| ir.inst(i)).is_some_and(|x| {
                matches!(x.op, Op::Invoke { target: InvokeTarget::Method(m), .. } if m == c.get_result)
            })
        });
        return Err(if is_get_result {
            kotlinx()
        } else {
            tail_unrecognised()
        });
    }

    // No handler over the tail in a function without a machine.
    let test_blk = ir.block(tail.test).ok_or_else(tail_unrecognised)?;
    if !test_blk.catches.is_empty() {
        return Err(KotlinRefusal::new("coroutine: builder inside try"));
    }
    let Some((_, sp_pos)) = pos_in_block(ir, tail.s_prime) else {
        return Err(tail_unrecognised());
    };

    let dom = DomTree::new(ir);
    let bad = blocks_leaving_without(ir, tail.test);
    let cont_ty = continuation_type(runtime);
    let obj_ty = program.object_type();

    let cci = runtime.kotlinx_cancellable();
    let get_result_def = def_inst(ir, tail.r)
        .and_then(|i| ir.inst(i).map(|x| (i, x.op)))
        .and_then(|(i, op)| match (op, cci) {
            (
                Op::Invoke {
                    target: InvokeTarget::Method(m),
                    args,
                    ..
                },
                Some(c),
            ) if m == c.get_result => ir.operands_of(args).first().map(|&s| (i, s)),
            _ => None,
        });
    let names_cci = |ty: TypeId| names_cci_role(program, runtime, ty);

    let mut site = BuilderSite {
        row: BuilderRow::UninterceptedOrReturn,
        k_insts: BTreeSet::from([tail.probe_inst]),
        k_terms: BTreeSet::new(),
        sentinels: BTreeSet::from([tail.s_prime]),
        unit_tail,
    };
    if let Some(ut) = unit_tail {
        site.sentinels.insert(ut.s2_inst);
    }

    let region = if let (Some((gr_inst, s)), Some(c)) = (get_result_def, cci) {
        // ---- suspendCancellableCoroutine ----
        site.row = BuilderRow::Cancellable;
        let Some((gb, gpos)) = pos_in_block(ir, gr_inst) else {
            return Err(kotlinx());
        };
        // `r = s.getResult()` is directly followed by `S'` and the test.
        if gb != tail.test || gpos + 1 != sp_pos {
            return Err(kotlinx());
        }
        if runtime.intercepted().is_none() {
            return Err(kotlinx());
        }
        // The prefix: `new CCI`, `intercepted(K)`, `<init>(s, icpt, 1)`, `initCancellability(s)`.
        let new_inst = def_inst(ir, s).ok_or_else(kotlinx)?;
        if !matches!(ir.inst(new_inst).map(|x| x.op), Some(Op::NewInstance { ty, .. }) if ty == c.impl_ty)
        {
            return Err(kotlinx());
        }
        let (pb, new_pos) = pos_in_block(ir, new_inst).ok_or_else(kotlinx)?;
        let pblk = ir.block(pb).ok_or_else(kotlinx)?;
        if !pblk.catches.is_empty() {
            return Err(KotlinRefusal::new("coroutine: builder inside try"));
        }
        let mut icpt = None;
        let mut icpt_inst = None;
        let mut ctor_seen = false;
        let mut initc_pos = None;
        // `intercepted(K)` may come right before the `new` (R8 scheduling).
        if let Some(prev) = new_pos.checked_sub(1).and_then(|p| pblk.insts.get(p)) {
            if let Some(Op::Invoke {
                target: InvokeTarget::Method(m),
                args,
                dst: Some(d),
                ..
            }) = ir.inst(*prev).map(|x| x.op)
            {
                let ops = ir.operands_of(args);
                if runtime.is_intercepted(m)
                    && ops.len() == 1
                    && ops.first().is_some_and(|a| k_aliases.contains(a))
                {
                    icpt = Some(d);
                    icpt_inst = Some(*prev);
                }
            }
        }
        for (off, &ii) in pblk.insts.iter().enumerate().skip(new_pos + 1) {
            let Some(op) = ir.inst(ii).map(|x| x.op) else {
                return Err(kotlinx());
            };
            match op {
                Op::Const { .. } => {}
                Op::Invoke {
                    target: InvokeTarget::Method(m),
                    args,
                    dst: Some(d),
                    ..
                } if runtime.is_intercepted(m) && icpt.is_none() => {
                    let ops = ir.operands_of(args);
                    if ops.len() != 1 || !ops.first().is_some_and(|a| k_aliases.contains(a)) {
                        return Err(kotlinx());
                    }
                    icpt = Some(d);
                    icpt_inst = Some(ii);
                }
                Op::Invoke {
                    kind: InvokeKind::Direct,
                    target: InvokeTarget::Method(m),
                    args,
                    dst: None,
                } if m == c.ctor && !ctor_seen => {
                    let ops = ir.operands_of(args);
                    let [recv, a, mode] = ops else {
                        return Err(kotlinx());
                    };
                    if *recv != s || Some(*a) != icpt {
                        return Err(kotlinx());
                    }
                    // `MODE_CANCELLABLE`.
                    let mode_ok = matches!(
                        def_inst(ir, *mode).and_then(|i| ir.inst(i)).map(|x| x.op),
                        Some(Op::Const {
                            value: ConstValue::I32(1),
                            ..
                        })
                    );
                    if !mode_ok {
                        return Err(kotlinx());
                    }
                    ctor_seen = true;
                }
                Op::Invoke {
                    target: InvokeTarget::Method(m),
                    args,
                    dst: None,
                    ..
                } if m == c.init_cancellability && ctor_seen => {
                    if ir.operands_of(args) != [s] {
                        return Err(kotlinx());
                    }
                    initc_pos = Some(off);
                    break;
                }
                _ => return Err(kotlinx()),
            }
        }
        let Some(initc_pos) = initc_pos else {
            return Err(kotlinx());
        };
        if let Some(i) = icpt_inst {
            site.k_insts.insert(i);
        }
        let region = build_region(ir, &dom, &bad, (pb, initc_pos + 1), (tail.test, gpos))?;
        // The body (the prefix and `getResult` lie outside the region) names neither the CCI
        // nor the `SafeContinuation` role: no second builder, no cast of `s` to the
        // implementation class.
        if region_names_kotlinx(ir, program, runtime, &region, &names_cci) {
            return Err(kotlinx());
        }
        // The body sees only `s`: K is not used in the region.
        for &kv in &k_aliases {
            if uses
                .get(&kv)
                .is_some_and(|us| us.iter().any(|&u| region.has_use(ir, u)))
            {
                return Err(escapes());
            }
        }
        // `s` and its casts: used only inside the region (as a value or the receiver of a
        // `Continuation` / `CancellableContinuation` member), by the prefix and by `getResult`.
        let s_aliases = aliases_of(ir, &BTreeSet::from([s]));
        let prefix_inst = |i: InstId| {
            pos_in_block(ir, i).is_some_and(|(b, p)| b == pb && p > new_pos && p <= initc_pos)
        };
        for &sv in &s_aliases {
            for &u in uses.get(&sv).map_or(&[][..], Vec::as_slice) {
                match u {
                    UseAt::Term(_) => return Err(kotlinx()),
                    UseAt::Inst(i) => {
                        if i == gr_inst || prefix_inst(i) {
                            continue;
                        }
                        if !region.has_inst(ir, i) {
                            return Err(kotlinx());
                        }
                        let Some(op) = ir.inst(i).map(|x| x.op) else {
                            return Err(kotlinx());
                        };
                        check_s_use(ir, program, runtime, &op, sv, &s_aliases, c.iface)?;
                    }
                }
            }
        }
        region
    } else {
        // ---- suspendCoroutineUninterceptedOrReturn ----
        // The region start: the highest dominator of the test from which no path leaves
        // without reaching the test.
        let mut start = tail.test;
        let mut steps = 0usize;
        while let Some(up) = dom.idom(start) {
            steps += 1;
            if steps > ir.blocks.len() || bad.contains(&up) {
                break;
            }
            start = up;
        }
        let region = build_region(ir, &dom, &bad, (start, 0), (tail.test, sp_pos))?;
        // `r` is defined in the region.
        if !def_inst(ir, tail.r).is_some_and(|i| region.has_inst(ir, i)) {
            return Err(escapes());
        }
        // The region names neither the CCI nor the `SafeContinuation` role.
        if region_names_kotlinx(ir, program, runtime, &region, &names_cci) {
            return Err(kotlinx());
        }
        // K inside the region: a value only.
        for &kv in &k_aliases {
            for &u in uses.get(&kv).map_or(&[][..], Vec::as_slice) {
                match u {
                    UseAt::Term(b) => {
                        if region.has_term(b)
                            && matches!(ir.block(b).map(|x| x.term), Some(Terminator::If { .. }))
                        {
                            site.k_terms.insert(b);
                        }
                    }
                    UseAt::Inst(i) => {
                        if !region.has_inst(ir, i) {
                            continue;
                        }
                        let Some(op) = ir.inst(i).map(|x| x.op) else {
                            return Err(escapes());
                        };
                        check_k_use(ir, program, runtime, &op, kv, &k_aliases, cont_ty, obj_ty)?;
                        site.k_insts.insert(i);
                    }
                }
            }
        }
        region
    };

    // Only `r` (and casts of K) leaves the region; sentinels live only in the region.
    let mut body_sentinels = 0usize;
    let unit_tail_s2 = unit_tail.map(|ut| ut.s2_inst);
    for (i, inst) in ir.insts.iter().enumerate() {
        let Some(id) = inst_id(i) else { continue };
        let in_region = region.has_inst(ir, id);
        if is_sentinel_op(&inst.op, program, runtime)
            && id != tail.s_prime
            && Some(id) != unit_tail_s2
        {
            if !in_region {
                return Err(KotlinRefusal::new(
                    "coroutine: COROUTINE_SUSPENDED test not inverted",
                ));
            }
            site.sentinels.insert(id);
            body_sentinels += 1;
        }
        if !in_region {
            continue;
        }
        let Some(d) = inst.op.dst() else { continue };
        if d == tail.r || k_aliases.contains(&d) {
            continue;
        }
        if uses
            .get(&d)
            .is_some_and(|us| us.iter().any(|&u| !region.has_use(ir, u)))
        {
            return Err(escapes());
        }
    }
    // A body sentinel (any besides the tail's `S'` and Unit-tail `S''`) prints as the
    // `IntrinsicsKt` facade property `COROUTINE_SUSPENDED`; the fold
    // (`passes::replace_builder_sentinels`) needs the facade interned to print it, so the
    // plan refuses exactly when the fold would.
    if body_sentinels > 0 && program.symbols().lookup_type(INTRINSICS_FACADE).is_none() {
        return Err(tail_unrecognised());
    }
    Ok(Some(site))
}

fn is_return_r_block(ir: &MethodIr, blk: &dexrs_ir::Block, r: ValueId) -> bool {
    if !blk.catches.is_empty() {
        return false;
    }
    for &ii in &blk.insts {
        match ir.inst(ii).map(|x| x.op) {
            Some(Op::CheckCast { obj, .. }) if unwrap_cast(ir, obj) == r => {}
            _ => return false,
        }
    }
    matches!(blk.term, Terminator::Return(Some(v)) if unwrap_cast(ir, v) == r)
}

/// Matches use (b): `S'' = getCS(); if (r == S'') return r; return Unit.INSTANCE`.
fn match_unit_tail(
    ir: &MethodIr,
    ret_b: BlockId,
    ret_blk: &dexrs_ir::Block,
    r: ValueId,
    program: &Program<'_>,
    runtime: &RuntimeMap,
) -> Option<(UnitTail, BlockId)> {
    let mut s2: Option<(InstId, ValueId)> = None;
    for &ii in &ret_blk.insts {
        let op = ir.inst(ii)?.op;
        if is_sentinel_op(&op, program, runtime) && s2.is_none() {
            s2 = Some((ii, op.dst()?));
        } else if matches!(op, Op::CheckCast { obj, .. } if unwrap_cast(ir, obj) == r) {
            // cast of r
        } else {
            return None;
        }
    }
    let (s2_inst, s2_val) = s2?;
    let Terminator::If {
        cond: cond @ (Cond::Eq | Cond::Ne),
        lhs,
        rhs: Some(rhs),
        then_,
        else_,
    } = ret_blk.term
    else {
        return None;
    };
    let (lhs_u, rhs_u) = (unwrap_cast(ir, lhs), unwrap_cast(ir, rhs));
    if !((lhs_u == r && rhs_u == s2_val) || (rhs_u == r && lhs_u == s2_val)) {
        return None;
    }
    let (eq_t, eq_edge, ne_t) = if cond == Cond::Eq {
        (then_, EdgeKind::IfTrue, else_)
    } else {
        (else_, EdgeKind::IfFalse, then_)
    };
    let eq_b = follow_empty_gotos(ir, eq_t);
    let eq_blk = ir.block(eq_b)?;
    if !eq_blk.catches.is_empty() {
        return None;
    }
    for &ii in &eq_blk.insts {
        match ir.inst(ii)?.op {
            Op::CheckCast { obj, .. } if unwrap_cast(ir, obj) == r => {}
            _ => return None,
        }
    }
    let eq_returns_r = matches!(
        eq_blk.term,
        Terminator::Return(Some(v)) if unwrap_cast(ir, v) == r || unwrap_cast(ir, v) == s2_val
    );
    if !eq_returns_r {
        return None;
    }
    // Not-taken branch returns `Unit.INSTANCE` (`RuntimeRole::Unit` static field).
    let ne_b = follow_empty_gotos(ir, ne_t);
    let ne_blk = ir.block(ne_b)?;
    if !ne_blk.catches.is_empty() {
        return None;
    }
    let unit_fields = runtime.fields(RuntimeRole::Unit);
    let mut unit_val = None;
    for &ii in &ne_blk.insts {
        match ir.inst(ii)?.op {
            Op::StaticGet {
                dst,
                field: FieldTarget::Field(f),
                ..
            } if unit_val.is_none()
                && (unit_fields.contains(&f)
                    || (program
                        .symbols()
                        .type_desc(program.symbols().field(f).class)
                        == "Lkotlin/Unit;"
                        && program
                            .symbols()
                            .get_string(program.symbols().field(f).name)
                            == Some("INSTANCE"))) =>
            {
                unit_val = Some(dst);
            }
            _ => return None,
        }
    }
    let u = unit_val?;
    if !matches!(ne_blk.term, Terminator::Return(Some(v)) if unwrap_cast(ir, v) == u) {
        return None;
    }
    Some((
        UnitTail {
            test_block: ret_b,
            eq_edge,
            ne_block: ne_t,
            s2_inst,
        },
        eq_b,
    ))
}

/// Steps to the immediately following instruction in linear control flow: the next
/// instruction in the same block, or the first instruction of a unique single-predecessor
/// `Goto` successor carrying the exact same catch handlers (needed inside `try` ranges where
/// `dexrs_ir` splits basic blocks at every potentially throwing instruction).
fn next_linear_inst(ir: &MethodIr, b: BlockId, pos: usize) -> Option<(BlockId, usize, InstId)> {
    let blk = ir.block(b)?;
    if let Some(&ii) = blk.insts.get(pos + 1) {
        return Some((b, pos + 1, ii));
    }
    let catches = &blk.catches;
    let mut cur = b;
    for _ in 0..8 {
        let cblk = ir.block(cur)?;
        let Terminator::Goto(next) = cblk.term else {
            return None;
        };
        let nblk = ir.block(next)?;
        if nblk.preds.len() != 1 || &nblk.catches != catches {
            return None;
        }
        if let Some(&ii) = nblk.insts.first() {
            return Some((next, 0, ii));
        }
        cur = next;
    }
    None
}

/// Steps to the immediately preceding instruction in linear control flow (mirror of
/// [`next_linear_inst`]), used when R8 schedules `intercepted(K)` right before `new CCI`.
fn prev_linear_inst(ir: &MethodIr, b: BlockId, pos: usize) -> Option<(BlockId, usize, InstId)> {
    let blk = ir.block(b)?;
    if let Some(p) = pos.checked_sub(1) {
        return blk.insts.get(p).map(|&ii| (b, p, ii));
    }
    let catches = &blk.catches;
    let mut cur = b;
    for _ in 0..8 {
        let cblk = ir.block(cur)?;
        if cblk.preds.len() != 1 {
            return None;
        }
        let pred = cblk.preds.first()?.block;
        let pblk = ir.block(pred)?;
        if !matches!(pblk.term, Terminator::Goto(t) if t == cur) || &pblk.catches != catches {
            return None;
        }
        if let Some((idx, &ii)) = pblk.insts.iter().enumerate().next_back() {
            return Some((pred, idx, ii));
        }
        cur = pred;
    }
    None
}

/// Checks whether `get_result_ii` (`r = s.getResult()`) inside a state machine or suspend lambda
/// is an exact `suspendCancellableCoroutine` builder point (`k4-builders-design.md` §3, §8,
/// and Review Amendments 1, 2, 4, 5):
///
/// - `s` is `new CCI`, directly followed by `intercepted(cont_val)` (or right before `new`),
///   `CCI.<init>(s, icpt, 1)` (`MODE_CANCELLABLE`), and `s.initCancellability()`;
/// - `r = s.getResult()` is directly followed by single-use `S'` and
///   `if (r == S') probeCoroutineSuspended(cont_val)` with the same catch handlers `H`;
/// - the region `R` (`initCancellability`..`getResult`) is single-entry, single-exit (modulo
///   catch edges to `H`), covered by `H`, names neither CCI nor `SafeContinuation`, does not
///   use `K` (other than suspend-lambda capture/parameter field reads on `this` when
///   `lambda_class` is `Some`), exports no value other than `r` (including at `H`'s handlers),
///   and has no monitor crossing its boundary;
/// - `s` is only used by prefix, `getResult`, and inside `R` as a value or as a receiver of
///   `Continuation`/`CancellableContinuation` (or devirtualised CCI member implementing the
///   interface), never in terminators, never outside `R`, and never reassigned.
#[allow(clippy::too_many_arguments)]
pub(crate) fn is_cancellable_continuation_of(
    ir: &MethodIr,
    s: ValueId,
    cont_val: ValueId,
    get_result_ii: InstId,
    lambda_class: Option<TypeId>,
    runtime: &RuntimeMap,
    program: &Program<'_>,
) -> bool {
    let Some(c) = runtime.kotlinx_cancellable() else {
        return false;
    };
    if runtime.intercepted().is_none() || runtime.probe_coroutine_suspended().is_none() {
        return false;
    }
    if !charge_work(ir_pass_cost(ir).saturating_mul(4)) {
        return false;
    }
    let Some(new_inst) = def_inst(ir, s) else {
        return false;
    };
    if !matches!(ir.inst(new_inst).map(|x| x.op), Some(Op::NewInstance { ty, .. }) if ty == c.impl_ty)
    {
        return false;
    }
    let Some((pb, new_pos)) = pos_in_block(ir, new_inst) else {
        return false;
    };
    let Some(pblk) = ir.block(pb) else {
        return false;
    };
    let Some((gb, gpos)) = pos_in_block(ir, get_result_ii) else {
        return false;
    };
    let Some(gblk) = ir.block(gb) else {
        return false;
    };
    let uses = use_index(ir);
    let cont_aliases = aliases_of(ir, &BTreeSet::from([cont_val]));

    // Verify `getResult` is followed directly by single-use `S'` and `if (r == S') probe(cont_val)`!
    let Some(r_val) = ir.inst(get_result_ii).and_then(|x| x.op.dst()) else {
        return false;
    };
    let Some((tb, sp_pos, sp_inst)) = next_linear_inst(ir, gb, gpos) else {
        return false;
    };
    let Some(tblk) = ir.block(tb) else {
        return false;
    };
    if sp_pos + 1 != tblk.insts.len() || tblk.catches != gblk.catches {
        return false;
    }
    let Some(sp_op) = ir.inst(sp_inst).map(|x| x.op) else {
        return false;
    };
    if !is_sentinel_op(&sp_op, program, runtime) {
        return false;
    }
    let Some(sp_val) = sp_op.dst() else {
        return false;
    };
    if uses.get(&sp_val).map_or(0, Vec::len) != 1 {
        return false;
    }
    let Terminator::If {
        cond: cond @ (Cond::Eq | Cond::Ne),
        lhs,
        rhs: Some(rhs),
        then_,
        else_,
    } = tblk.term
    else {
        return false;
    };
    let (lu, ru) = (unwrap_cast(ir, lhs), unwrap_cast(ir, rhs));
    if !((lu == r_val && ru == sp_val) || (ru == r_val && lu == sp_val)) {
        return false;
    }
    let (probe_b, skip_b) = if cond == Cond::Eq {
        (then_, else_)
    } else {
        (else_, then_)
    };
    let Some(p_blk) = ir.block(probe_b) else {
        return false;
    };
    // Amendment 1: probe block and tail test block have the exact same catch handlers `H`.
    if p_blk.catches != tblk.catches || p_blk.preds.len() != 1 {
        return false;
    }
    let Terminator::Goto(p_next) = p_blk.term else {
        return false;
    };
    if follow_empty_gotos(ir, p_next) != follow_empty_gotos(ir, skip_b) {
        return false;
    }
    let mut saw_probe = false;
    for &ii in &p_blk.insts {
        match ir.inst(ii).map(|x| x.op) {
            Some(Op::Invoke {
                kind: InvokeKind::Static,
                target: InvokeTarget::Method(m),
                args,
                dst: None,
            }) if runtime.is_probe_coroutine_suspended(m) && !saw_probe => {
                let ops = ir.operands_of(args);
                if ops.len() == 1 && ops.first().is_some_and(|a| cont_aliases.contains(a)) {
                    saw_probe = true;
                } else {
                    return false;
                }
            }
            Some(Op::CheckCast { obj, .. }) if cont_aliases.contains(&obj) => {}
            _ => return false,
        }
    }
    if !saw_probe {
        return false;
    }

    // Amendment 1(b): prefix block has the exact same outer catch handlers `H` as the tail
    // (no extra inner handler wrapping only the prefix without covering `getResult`/tail).
    if pblk.catches != tblk.catches {
        return false;
    }

    // Verify prefix linearly from `new CCI`: optional `intercepted(cont_val)` right before or
    // after `new`, `CCI.<init>(s, icpt, 1)`, and `s.initCancellability()`.
    let mut icpt = None;
    let mut ctor_inst = None;
    let mut initc_pos: Option<(BlockId, usize, InstId)> = None;
    if let Some((_, _, prev_ii)) = prev_linear_inst(ir, pb, new_pos) {
        if let Some(Op::Invoke {
            target: InvokeTarget::Method(m),
            args,
            dst: Some(d),
            ..
        }) = ir.inst(prev_ii).map(|x| x.op)
        {
            let ops = ir.operands_of(args);
            if runtime.is_intercepted(m)
                && ops.len() == 1
                && ops.first().is_some_and(|a| cont_aliases.contains(a))
            {
                icpt = Some(d);
            }
        }
    }
    let mut cur_b = pb;
    let mut cur_p = new_pos;
    for _ in 0..8 {
        let Some((nb, np, ii)) = next_linear_inst(ir, cur_b, cur_p) else {
            return false;
        };
        cur_b = nb;
        cur_p = np;
        let Some(op) = ir.inst(ii).map(|x| x.op) else {
            return false;
        };
        match op {
            Op::Const { .. } => {}
            Op::Invoke {
                target: InvokeTarget::Method(m),
                args,
                dst: Some(d),
                ..
            } if runtime.is_intercepted(m) && icpt.is_none() => {
                let ops = ir.operands_of(args);
                if ops.len() != 1 || !ops.first().is_some_and(|a| cont_aliases.contains(a)) {
                    return false;
                }
                icpt = Some(d);
            }
            Op::Invoke {
                kind: InvokeKind::Direct,
                target: InvokeTarget::Method(m),
                args,
                dst: None,
            } if m == c.ctor && ctor_inst.is_none() => {
                let ops = ir.operands_of(args);
                let [recv, a, mode] = ops else {
                    return false;
                };
                if *recv != s || Some(*a) != icpt {
                    return false;
                }
                let mode_ok = matches!(
                    def_inst(ir, *mode).and_then(|i| ir.inst(i)).map(|x| x.op),
                    Some(Op::Const {
                        value: ConstValue::I32(1),
                        ..
                    })
                );
                if !mode_ok {
                    return false;
                }
                ctor_inst = Some(ii);
            }
            Op::Invoke {
                target: InvokeTarget::Method(m),
                args,
                dst: None,
                ..
            } if m == c.init_cancellability && ctor_inst.is_some() => {
                if ir.operands_of(args) != [s] {
                    return false;
                }
                initc_pos = Some((nb, np, ii));
                break;
            }
            _ => return false,
        }
    }
    let (Some(ctor_ii), Some((initc_b, initc_off, initc_ii))) = (ctor_inst, initc_pos) else {
        return false;
    };

    // Determine region start right after `initCancellability`: if `initCancellability` was
    // the last instruction of a split `try` block, start at `(next_b, 0)` only when `next_b`
    // has `initc_b` as its sole predecessor (single entry strictly after `initCancellability`).
    let Some(initc_blk) = ir.block(initc_b) else {
        return false;
    };
    let region_start = if initc_off + 1 < initc_blk.insts.len() {
        (initc_b, initc_off + 1)
    } else if let Terminator::Goto(next_b) = initc_blk.term {
        if ir.block(next_b).is_none_or(|nb| nb.preds.len() != 1) {
            return false;
        }
        (next_b, 0)
    } else {
        return false;
    };

    // Build and check region `R` = region_start..(gb, gpos) modulo outer handlers `H`
    // (`k4-builders-design.md` §2, §3 & Amendment 1(b, d)).
    let dom = DomTree::new(ir);
    if !dom.dominates(region_start.0, gb) {
        return false;
    }
    let h_handlers: BTreeSet<BlockId> = tblk.catches.iter().map(|ch| ch.handler).collect();
    let bad = blocks_leaving_without_h(ir, gb, &h_handlers);
    let Ok(region) = build_region_with_h(
        ir,
        &dom,
        &bad,
        region_start,
        (gb, gpos),
        &tblk.catches,
        &h_handlers,
    ) else {
        return false;
    };

    // `R` names neither the CCI role nor `SafeContinuation`.
    let names_cci = |ty: TypeId| names_cci_role(program, runtime, ty);
    if region_names_kotlinx(ir, program, runtime, &region, &names_cci) {
        return false;
    }

    // `K` (`cont_val` and its aliases) is NOT used in `R` (except suspend-lambda `this`
    // capture/parameter field reads when `lambda_class` is `Some`).
    for &kv in &cont_aliases {
        for &u in uses.get(&kv).map_or(&[][..], Vec::as_slice) {
            if !region.has_use(ir, u) {
                continue;
            }
            match u {
                UseAt::Term(_) => return false,
                UseAt::Inst(i) => {
                    let allowed_lambda_field = lambda_class.is_some_and(|l_ty| {
                        matches!(
                            ir.inst(i).map(|x| x.op),
                            Some(Op::InstanceGet { obj, field, .. })
                                if obj == kv && program.symbols().field(field).class == l_ty
                        )
                    });
                    if !allowed_lambda_field {
                        return false;
                    }
                }
            }
        }
    }

    // `s` (and its casts): used ONLY by prefix, `getResult`, and inside `R` (passing
    // `check_s_use`), never in terminators, never outside `R`.
    let s_aliases = aliases_of(ir, &BTreeSet::from([s]));
    for &sv in &s_aliases {
        for &u in uses.get(&sv).map_or(&[][..], Vec::as_slice) {
            match u {
                UseAt::Term(_) => return false,
                UseAt::Inst(i) => {
                    if i == ctor_ii || i == initc_ii || i == get_result_ii {
                        continue;
                    }
                    if !region.has_inst(ir, i) {
                        return false;
                    }
                    let Some(op) = ir.inst(i).map(|x| x.op) else {
                        return false;
                    };
                    if check_s_use(ir, program, runtime, &op, sv, &s_aliases, c.iface).is_err() {
                        return false;
                    }
                }
            }
        }
    }

    // Only `r` leaves `R` (including at `H`'s catch handlers, Amendment 1(d)), and no
    // sentinel or monitor crosses `R`.
    let mut region_monitors = BTreeSet::new();
    let mut outside_monitors = BTreeSet::new();
    for (i, inst) in ir.insts.iter().enumerate() {
        let Some(id) = inst_id(i) else { continue };
        let in_r = region.has_inst(ir, id);
        if let Op::MonitorEnter { obj } | Op::MonitorExit { obj } = inst.op {
            if in_r {
                region_monitors.insert(unwrap_cast(ir, obj));
            } else {
                outside_monitors.insert(unwrap_cast(ir, obj));
            }
        }
        if !in_r {
            continue;
        }
        if is_sentinel_op(&inst.op, program, runtime) {
            return false;
        }
        let Some(d) = inst.op.dst() else { continue };
        if d == r_val || cont_aliases.contains(&d) {
            continue;
        }
        if uses
            .get(&d)
            .is_some_and(|us| us.iter().any(|&u| !region.has_use(ir, u)))
        {
            return false;
        }
    }
    if !region_monitors.is_disjoint(&outside_monitors) {
        return false;
    }

    true
}

/// Blocks from which a `return` or `unreachable` is reachable without passing `test` and
/// without traversing catch edges to `h_handlers` (Amendment 1(d)).
fn blocks_leaving_without_h(
    ir: &MethodIr,
    test: BlockId,
    h_handlers: &BTreeSet<BlockId>,
) -> BTreeSet<BlockId> {
    let mut bad = BTreeSet::new();
    let mut work = Vec::new();
    for (bi, blk) in ir.blocks.iter().enumerate() {
        let Some(b) = block_id(bi) else { continue };
        if b != test && matches!(blk.term, Terminator::Return(_) | Terminator::Unreachable) {
            bad.insert(b);
            work.push(b);
        }
    }
    while let Some(b) = work.pop() {
        let Some(blk) = ir.block(b) else { continue };
        let is_h = h_handlers.contains(&b);
        for p in &blk.preds {
            if is_h && matches!(p.edge, EdgeKind::Catch(_)) {
                continue;
            }
            if p.block != test && bad.insert(p.block) {
                work.push(p.block);
            }
        }
    }
    bad
}

/// Like [`build_region`], for a builder inside a state machine where outer catch handlers `H`
/// cover prefix, `R`, and tail (`k4-builders-design.md` Amendment 1(b, d)).
fn build_region_with_h(
    ir: &MethodIr,
    dom: &DomTree,
    bad: &BTreeSet<BlockId>,
    start: (BlockId, usize),
    end: (BlockId, usize),
    outer_catches: &[dexrs_ir::Catch],
    h_handlers: &BTreeSet<BlockId>,
) -> Result<Region, KotlinRefusal> {
    let (sb, _) = start;
    let (tb, _) = end;
    if !dom.dominates(sb, tb) || bad.contains(&sb) {
        return Err(escapes());
    }
    let mut blocks = BTreeSet::new();
    if sb == tb {
        blocks.insert(sb);
    } else {
        for (bi, _) in ir.blocks.iter().enumerate() {
            let Some(b) = block_id(bi) else { continue };
            if b == tb || (dom.is_reachable(b) && dom.dominates(sb, b) && !bad.contains(&b)) {
                blocks.insert(b);
            }
        }
    }
    // Single entry: only `sb` is entered from outside, and never from inside.
    for &b in &blocks {
        let Some(blk) = ir.block(b) else {
            return Err(escapes());
        };
        for p in &blk.preds {
            let inside = blocks.contains(&p.block) && !(p.block == tb && sb != tb);
            if b == sb {
                if inside || p.block == sb {
                    return Err(escapes());
                }
            } else if !inside {
                return Err(escapes());
            }
        }
    }
    // Single exit (modulo catch edges to `H`) and Amendment 1(b) handler coverage.
    for &b in &blocks {
        let Some(blk) = ir.block(b) else {
            return Err(escapes());
        };
        // Every block of `R` must be covered by all handlers of `H`; any additional handler
        // must target a block inside `R` (nested body `try`).
        if !outer_catches.iter().all(|h| blk.catches.contains(h)) {
            return Err(escapes());
        }
        if blk
            .catches
            .iter()
            .any(|ch| !outer_catches.contains(ch) && !blocks.contains(&ch.handler))
        {
            return Err(escapes());
        }
        if b == tb {
            continue;
        }
        if blk.succs.iter().any(|s| {
            let is_outer_catch =
                matches!(s.edge, EdgeKind::Catch(_)) && h_handlers.contains(&s.block);
            !is_outer_catch && (!blocks.contains(&s.block) || s.block == sb)
        }) {
            return Err(escapes());
        }
    }
    Ok(Region { blocks, start, end })
}

/// Whether an instruction of `region` names the `CancellableContinuationImpl` role (`names_cci`)
/// or `SafeContinuation`: their `new`, a cast or `instance-of` to them, a call of one of
/// their members, or of a method returning the CCI role (`getOrCreateCancellableContinuation`).
fn region_names_kotlinx(
    ir: &MethodIr,
    program: &Program<'_>,
    runtime: &RuntimeMap,
    region: &Region,
    names_cci: &dyn Fn(TypeId) -> bool,
) -> bool {
    let sc = runtime.safe_continuation();
    ir.insts.iter().enumerate().any(|(i, inst)| {
        if !inst_id(i).is_some_and(|id| region.has_inst(ir, id)) {
            return false;
        }
        let named = match inst.op {
            Op::NewInstance { ty, .. } | Op::CheckCast { ty, .. } | Op::InstanceOf { ty, .. } => {
                Some(ty)
            }
            Op::Invoke {
                target: InvokeTarget::Method(m),
                ..
            } => Some(program.symbols().method(m).class),
            _ => None,
        };
        if named.is_some_and(|t| names_cci(t) || Some(t) == sc) {
            return true;
        }
        matches!(inst.op, Op::Invoke {
            target: InvokeTarget::Method(m),
            ..
        } if shape::signature(program, m).is_some_and(|(_, ret)| names_cci(ret)))
    })
}

/// Whether `ty` is named `kotlinx.coroutines.CancellableContinuationImpl` (the by-name
/// refusal trigger when the row's roles do not all resolve).
fn is_cci_name(program: &Program<'_>, ty: TypeId) -> bool {
    program.symbols().type_desc(ty) == "Lkotlinx/coroutines/CancellableContinuationImpl;"
}

/// Whether `ty` names the `CancellableContinuationImpl` role: the resolved role type or a
/// program subclass of it (kotlinx's `AwaitContinuation`, `ju/j2$a` on mobywatel), or the
/// by-name type.
pub(crate) fn names_cci_role(program: &Program<'_>, runtime: &RuntimeMap, ty: TypeId) -> bool {
    is_cci_name(program, ty)
        || runtime
            .kotlinx_cancellable()
            .is_some_and(|c| c.impl_ty == ty || program.is_subtype(ty, c.impl_ty) == Subtype::Yes)
}

/// A use of `K` (or an alias `kv`) inside a `suspendCoroutineUninterceptedOrReturn` region.
#[allow(clippy::too_many_arguments)]
fn check_k_use(
    ir: &MethodIr,
    program: &Program<'_>,
    runtime: &RuntimeMap,
    op: &Op,
    kv: ValueId,
    k_aliases: &BTreeSet<ValueId>,
    cont_ty: Option<TypeId>,
    obj_ty: TypeId,
) -> Result<(), KotlinRefusal> {
    match *op {
        Op::CheckCast { ty, .. } => {
            if Some(ty) == cont_ty || ty == obj_ty {
                Ok(())
            } else {
                Err(KotlinRefusal::new("coroutine: continuation escapes"))
            }
        }
        Op::InstanceOf { .. } => Err(KotlinRefusal::new("coroutine: continuation escapes")),
        Op::Phi { .. } => Ok(()),
        Op::StaticPut { value, .. } if value == kv => Ok(()),
        Op::InstancePut { obj, value, .. } if value == kv && !k_aliases.contains(&obj) => Ok(()),
        Op::ArrayPut {
            array,
            index,
            value,
            ..
        } if value == kv && !k_aliases.contains(&array) && !k_aliases.contains(&index) => Ok(()),
        Op::Invoke {
            kind,
            target: InvokeTarget::Method(m),
            args,
            ..
        } => {
            let ops = ir.operands_of(args);
            if runtime.is_intercepted(m) {
                return Err(KotlinRefusal::new("coroutine: kotlinx builder"));
            }
            let has_recv = !matches!(kind, InvokeKind::Static);
            let k_arg = ops
                .iter()
                .enumerate()
                .any(|(pos, a)| k_aliases.contains(a) && !(has_recv && pos == 0));
            if k_arg {
                // K wrapped into another continuation: a renamed or inlined kotlinx/stdlib
                // builder (`CancellableContinuationImpl(intercepted(K), 1)`,
                // `SafeContinuation(intercepted(K))`) whose roles did not resolve. Without the
                // `intercepted` role every `(Continuation)Continuation` static may be it.
                if runtime.intercepted().is_none() && is_continuation_map(program, runtime, kind, m)
                {
                    return Err(KotlinRefusal::new("coroutine: kotlinx builder"));
                }
                if shape::name(program, m) == "<init>" {
                    let Some(ct) = cont_ty else {
                        return Err(KotlinRefusal::new("coroutine: kotlinx builder"));
                    };
                    let class = program.symbols().method(m).class;
                    if program.is_subtype(class, ct) != Subtype::No {
                        // Only refuse `<init>` shapes that match an unrecognised
                        // `CancellableContinuationImpl(Continuation[, int])` or
                        // `SafeContinuation(Continuation[, Object])` builder (when the role itself
                        // did not resolve and `intercepted(K)` was absent/inlined). Do NOT refuse
                        // legitimate `suspendCoroutineUninterceptedOrReturn { uCont -> ... }`
                        // wrappers like `ScopeCoroutine(ctx, uCont)` / `UndispatchedCoroutine` /
                        // `DispatchedCoroutine` / `SupervisorCoroutine` / `FlowCoroutine` /
                        // `TimeoutCoroutine(ms, uCont)`.
                        let unrecognised_builder_ctor =
                            shape::signature(program, m).is_some_and(|(ps, _)| {
                                let p0_is_cont = ps.first() == Some(&ct);
                                let int_ty = program.symbols().lookup_type("I");
                                let is_cci_shape = runtime.kotlinx_cancellable().is_none()
                                    && p0_is_cont
                                    && (ps.len() == 1
                                        || (ps.len() == 2 && ps.get(1).copied() == int_ty));
                                let is_safe_cont_shape = runtime.safe_continuation().is_none()
                                    && p0_is_cont
                                    && (ps.len() == 1
                                        || (ps.len() == 2 && ps.get(1).copied() == Some(obj_ty)));
                                is_cci_shape || is_safe_cont_shape
                            });
                        if unrecognised_builder_ctor {
                            return Err(KotlinRefusal::new("coroutine: kotlinx builder"));
                        }
                    }
                }
            }
            for (pos, a) in ops.iter().enumerate() {
                if !k_aliases.contains(a) {
                    continue;
                }
                if has_recv && pos == 0 {
                    // K as a receiver: `Continuation` members only.
                    let class = program.symbols().method(m).class;
                    if Some(class) != cont_ty && !runtime.is_continuation_context_getter(m) {
                        return Err(escapes());
                    }
                    if shape::name(program, m) == "<init>" {
                        return Err(escapes());
                    }
                } else if is_suspend_shaped_arg(program, runtime, m, kind, pos, ops.len()) {
                    // A suspend call inside the region.
                    return Err(escapes());
                }
            }
            Ok(())
        }
        _ => Err(escapes()),
    }
}

/// A use of `s` (or an alias `sv`) inside a `suspendCancellableCoroutine` region.
#[allow(clippy::too_many_arguments)]
fn check_s_use(
    ir: &MethodIr,
    program: &Program<'_>,
    runtime: &RuntimeMap,
    op: &Op,
    sv: ValueId,
    s_aliases: &BTreeSet<ValueId>,
    iface: TypeId,
) -> Result<(), KotlinRefusal> {
    let cont_ty = continuation_type(runtime);
    let obj_ty = program.object_type();
    match *op {
        Op::CheckCast { ty, .. } => {
            if ty == iface || Some(ty) == cont_ty || ty == obj_ty {
                Ok(())
            } else {
                Err(KotlinRefusal::new("coroutine: kotlinx builder"))
            }
        }
        Op::Phi { .. } => Ok(()),
        Op::StaticPut { value, .. } if value == sv => Ok(()),
        Op::InstancePut { obj, value, .. } if value == sv && !s_aliases.contains(&obj) => Ok(()),
        Op::ArrayPut {
            array,
            index,
            value,
            ..
        } if value == sv && !s_aliases.contains(&array) && !s_aliases.contains(&index) => Ok(()),
        Op::Invoke {
            kind,
            target: InvokeTarget::Method(m),
            args,
            ..
        } => {
            let ops = ir.operands_of(args);
            let has_recv = !matches!(kind, InvokeKind::Static);
            for (pos, a) in ops.iter().enumerate() {
                if !s_aliases.contains(a) {
                    continue;
                }
                if has_recv && pos == 0 {
                    let class = program.symbols().method(m).class;
                    if class != iface
                        && Some(class) != cont_ty
                        && !is_devirtualised_member(program, runtime, m, iface)
                    {
                        return Err(KotlinRefusal::new("coroutine: kotlinx builder"));
                    }
                } else if is_suspend_shaped_arg(program, runtime, m, kind, pos, ops.len()) {
                    return Err(escapes());
                }
            }
            Ok(())
        }
        _ => Err(KotlinRefusal::new("coroutine: kotlinx builder")),
    }
}

/// Whether `m` is an R8-devirtualised call of a `CancellableContinuation` member on the CCI
/// role class (`invoke-virtual Lju/p;->q(..)` for `invokeOnCancellation`): `m`'s class is the
/// resolved CCI type, and `iface` (or a superinterface of it) declares a method with `m`'s name
/// and prototype (`k4-builders-design.md` §3, `suspendCancellableCoroutine` exactness).
fn is_devirtualised_member(
    program: &Program<'_>,
    runtime: &RuntimeMap,
    m: MethodId,
    iface: TypeId,
) -> bool {
    let Some(c) = runtime.kotlinx_cancellable() else {
        return false;
    };
    let s = program.symbols();
    let sym = s.method(m);
    if sym.class != c.impl_ty {
        return false;
    }
    let name = shape::name(program, m);
    if name == "<init>" || m == c.init_cancellability || m == c.get_result {
        return false;
    }
    let mut work = vec![iface];
    let mut seen = BTreeSet::new();
    while let Some(t) = work.pop() {
        if seen.len() > 32 || !seen.insert(t) {
            continue;
        }
        let Some(def) = program.class(t) else {
            continue;
        };
        if !def.access.is_interface() {
            continue;
        }
        if def.methods.iter().any(|d| {
            !d.access.is_static()
                && s.method(d.id).proto == sym.proto
                && shape::name(program, d.id) == name
        }) {
            return true;
        }
        work.extend(def.interfaces.iter().copied());
    }
    false
}
