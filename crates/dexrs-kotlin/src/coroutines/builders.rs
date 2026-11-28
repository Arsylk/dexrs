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
    BlockId, Cond, ConstValue, DomTree, InstId, InvokeKind, InvokeTarget, MethodIr, Op,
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
    /// Sentinel definitions the row accounts for (`S'` and body sentinels in the region).
    pub(crate) sentinels: BTreeSet<InstId>,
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
    let Some(probe) = runtime.probe_coroutine_suspended() else {
        return Vec::new();
    };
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
                    }) if m == probe && probe_inst.is_none() => {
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

    // Use (a): `r` returned. The not-taken successor holds only casts of `r` and returns it.
    let ret_b = follow_empty_gotos(ir, skip_b);
    let ret_blk = ir.block(ret_b).ok_or_else(tail_unrecognised)?;
    if !ret_blk.catches.is_empty() {
        return Err(tail_unrecognised());
    }
    for &ii in &ret_blk.insts {
        match ir.inst(ii).map(|x| x.op) {
            Some(Op::CheckCast { obj, .. }) if unwrap_cast(ir, obj) == tail.r => {}
            _ => return Err(tail_unrecognised()),
        }
    }
    match ret_blk.term {
        Terminator::Return(Some(v)) if unwrap_cast(ir, v) == tail.r => {}
        _ => return Err(tail_unrecognised()),
    }
    // `r` has no use other than the test and the return (and casts there).
    if uses.get(&tail.r).is_some_and(|us| {
        us.iter().any(|u| match *u {
            UseAt::Term(b) => b != tail.test && b != ret_b,
            UseAt::Inst(i) => {
                ir.inst(i).map(|x| x.block) != Some(ret_b)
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
    let names_cci = |ty: TypeId| cci.is_some_and(|c| c.impl_ty == ty) || is_cci_name(program, ty);

    let mut site = BuilderSite {
        row: BuilderRow::UninterceptedOrReturn,
        k_insts: BTreeSet::from([tail.probe_inst]),
        k_terms: BTreeSet::new(),
        sentinels: BTreeSet::from([tail.s_prime]),
    };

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
        let Some(intercepted) = runtime.intercepted() else {
            return Err(kotlinx());
        };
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
                if m == intercepted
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
                } if m == intercepted && icpt.is_none() => {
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
    for (i, inst) in ir.insts.iter().enumerate() {
        let Some(id) = inst_id(i) else { continue };
        let in_region = region.has_inst(ir, id);
        if is_sentinel_op(&inst.op, program, runtime) && id != tail.s_prime {
            if !in_region {
                return Err(KotlinRefusal::new(
                    "coroutine: COROUTINE_SUSPENDED test not inverted",
                ));
            }
            site.sentinels.insert(id);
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
    // A body sentinel (any besides the tail's `S'`, which `sentinels` starts with) prints as
    // the `IntrinsicsKt` facade property `COROUTINE_SUSPENDED`; the fold
    // (`passes::replace_builder_sentinels`) needs the facade interned to print it, so the
    // plan refuses exactly when the fold would.
    if site.sentinels.len() > 1 && program.symbols().lookup_type(INTRINSICS_FACADE).is_none() {
        return Err(tail_unrecognised());
    }
    Ok(Some(site))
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
            if Some(m) == runtime.intercepted() {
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
                    let class = program.symbols().method(m).class;
                    if cont_ty.is_none_or(|ct| program.is_subtype(class, ct) != Subtype::No) {
                        return Err(KotlinRefusal::new("coroutine: kotlinx builder"));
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
                    if class != iface && Some(class) != cont_ty {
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
