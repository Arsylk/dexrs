//! Core coroutine state-machine analysis, plan checking, and IR inversion
//! (`docs/KOTLIN.md` §3.1, §4.2, §6.2; `docs/VERIFY.md` §6.1).

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use dexrs_idioms::RefKey;
use dexrs_ir::{
    BinOp, BlockId, Catch, Cond, ConstValue, EdgeKind, FieldTarget, InstId, InvokeKind,
    InvokeTarget, IrBuilder, MethodIr, Op, Operands, SwitchCase, SwitchTable, Terminator, TypeHint,
    ValueId,
};
use dexrs_model::{ClassId, FieldId, MethodId, Program, TypeId};

use super::builders::{BuilderRow, check_machineless_builder};
use super::canon::{
    DispatchSwitch, WorkScope, charge_work, compute_sentinel_vals, compute_value_aliases,
    const_i32, def_op_any, edge_key, extract_continuation_callback_owner_ext,
    extract_dispatch_switch, find_invoke_suspend, follow_empty_gotos, has_suspend_jvm_signature,
    ir_pass_cost, is_kotlin_library_runtime_class, is_label_or_id_field_type,
    is_library_suspend_function, is_rbi_default_block, is_sentinel_op, is_sentinel_val,
    is_suspend_function_with, is_val_alias, null_out_spill_call, throw_on_failure_arg, unwrap_cast,
};
use super::merged::{MergedMachineKind, extract_continuation_callback_owner, merged_machine_info};
use crate::cx::{KotlinRefusal, PlanCx};
use crate::kir::{DeletedRole, Inversion};
use crate::plan::{RuntimeMap, RuntimeRole, shape};

/// Maximum BFS steps in CFG traversals.
const MAX_CFG_STEPS: usize = 1 << 16;

/// Plan check for a coroutine state-machine class (`docs/KOTLIN.md` §6.2).
///
/// Runs the coroutine inversion step on the machine's owning function(s) or `invokeSuspend` and
/// returns `None` when the machine inverts cleanly, or `Some(KotlinRefusal)` with
/// `coroutine: <reason>` so its unit falls back cleanly to Java.
#[must_use]
pub(crate) fn plan_check(cx: &PlanCx<'_>, class: ClassId) -> Option<KotlinRefusal> {
    let mc = cx.kotlin().facts().machine(class)?;

    // Check R8-merged continuation or suspend-lambda class first.
    if let Some(merged) = merged_machine_info(cx, class) {
        if cx.exhausted() {
            return Some(KotlinRefusal::new("budget"));
        }
        match merged.kind {
            MergedMachineKind::Continuation { cases } => {
                for (_, owner) in cases {
                    let Some(ir) = cx.lift(owner) else {
                        return Some(KotlinRefusal::new(if cx.exhausted() {
                            "budget"
                        } else {
                            "coroutine: cannot lift owner function"
                        }));
                    };
                    match invert(&ir, cx) {
                        Ok(Some((new_ir, _))) => {
                            if dexrs_ir::verify_with(&new_ir, cx.program().symbols()).is_err() {
                                return Some(KotlinRefusal::new("coroutine: inverted IR invalid"));
                            }
                        }
                        Ok(None) => {
                            return Some(KotlinRefusal::new(
                                "coroutine: merged owner function not a machine",
                            ));
                        }
                        Err(r) => return Some(r),
                    }
                }
                return None;
            }
            MergedMachineKind::SuspendLambda { .. } => {
                let Some(ir) = cx.lift(merged.invoke_suspend) else {
                    return Some(KotlinRefusal::new(if cx.exhausted() {
                        "budget"
                    } else {
                        "coroutine: cannot lift invokeSuspend"
                    }));
                };
                return match invert(&ir, cx) {
                    Ok(Some((new_ir, _))) => {
                        if dexrs_ir::verify_with(&new_ir, cx.program().symbols()).is_err() {
                            Some(KotlinRefusal::new("coroutine: inverted IR invalid"))
                        } else {
                            None
                        }
                    }
                    Ok(None) => Some(KotlinRefusal::new(
                        "coroutine: merged suspend lambda not recognised",
                    )),
                    Err(r) => Some(r),
                };
            }
        }
    }

    if mc.kind.is_suspend_lambda() {
        let Some(invoke_suspend) = find_invoke_suspend(cx.program(), class) else {
            return Some(KotlinRefusal::new(
                "coroutine: suspend lambda missing invokeSuspend",
            ));
        };
        let Some(ir) = cx.lift(invoke_suspend) else {
            return Some(KotlinRefusal::new(if cx.exhausted() {
                "budget"
            } else {
                "coroutine: cannot lift invokeSuspend"
            }));
        };
        match invert(&ir, cx) {
            Ok(Some((new_ir, _))) => {
                if dexrs_ir::verify_with(&new_ir, cx.program().symbols()).is_err() {
                    Some(KotlinRefusal::new("coroutine: inverted IR invalid"))
                } else {
                    None
                }
            }
            Ok(None) => Some(KotlinRefusal::new(
                "coroutine: suspend lambda has no state machine",
            )),
            Err(r) => Some(r),
        }
    } else {
        // Single-owner ContinuationImpl / RestrictedContinuationImpl.
        let owner = match find_single_continuation_owner(cx, class) {
            Ok(m) => m,
            Err(r) => return Some(r),
        };
        let Some(ir) = cx.lift(owner) else {
            return Some(KotlinRefusal::new(if cx.exhausted() {
                "budget"
            } else {
                "coroutine: cannot lift owner function"
            }));
        };
        match invert(&ir, cx) {
            Ok(Some((new_ir, _))) => {
                if dexrs_ir::verify_with(&new_ir, cx.program().symbols()).is_err() {
                    Some(KotlinRefusal::new("coroutine: inverted IR invalid"))
                } else {
                    None
                }
            }
            Ok(None) => Some(KotlinRefusal::new(
                "coroutine: owner function has no state machine",
            )),
            Err(r) => Some(r),
        }
    }
}

/// Plan check of the suspend functions of `class` that have no continuation class: the
/// tail-call and no-point rows of `docs/KOTLIN.md` §4.2, and `suspendCoroutine` bodies
/// (§6.2). `None` when every such function of `class` has a Kotlin form as a `suspend fun`,
/// else the first refusal (`coroutine: <reason>`), so the unit falls back to Java.
///
/// For each such function it runs the coroutine step (§3.1) and requires of `kir_of(m)`
/// what the AST rows require: the completion (the last parameter, and its casts) is used
/// only as the continuation argument of a suspend call that holds (E6), as the receiver of
/// `Continuation.getContext()`, or, in a `suspendCoroutine` body, as the argument of
/// `intercepted` / `probeCoroutineSuspended` (when the runtime map resolves the row's three
/// roles); and no `COROUTINE_SUSPENDED` test survives outside such a body.
/// A body with `CancellableContinuationImpl` (`suspendCancellableCoroutine`, kotlinx's
/// inlined builder) refuses with `coroutine: kotlinx builder`.
#[must_use]
pub(crate) fn suspend_fns_plan_check(cx: &PlanCx<'_>, class: ClassId) -> Option<KotlinRefusal> {
    let program = cx.program();
    let kp = cx.kotlin();
    if kp.facts().machine(class).is_some() {
        return None;
    }
    let def = program.get_class_by_id(class)?;
    for md in &def.methods {
        if md.code.is_none() {
            continue;
        }
        let lift = |id| cx.lift(id);
        let is_named_suspend = is_suspend_function_with(program, kp, Some(&lift), md.id)
            || (md.access.is_static() && is_renamed_suspend_impl(cx, class, md.id));
        if !is_named_suspend {
            continue;
        }
        let Some(ir) = cx.lift(md.id) else {
            return Some(KotlinRefusal::new(if cx.exhausted() {
                "budget"
            } else {
                "coroutine: cannot lift suspend function"
            }));
        };
        // A function with a continuation class in this same unit is judged by its machine's
        // `plan_check`. If its continuation class lives in another unit (e.g. an R8-merged
        // continuation), invert and verify it here too so this unit checks E6 and records its
        // cross-unit `suspend_deps`.
        let my_unit = cx.unit_of(class);
        let mut has_same_unit_machine = false;
        let mut has_other_unit_machine = false;
        for inst in &ir.insts {
            if let Op::NewInstance { ty, .. }
            | Op::InstanceOf { ty, .. }
            | Op::CheckCast { ty, .. } = inst.op
            {
                if let Some(c) = program.class_id(ty) {
                    if kp
                        .facts()
                        .machine(c)
                        .is_some_and(|mc| mc.kind.is_continuation())
                    {
                        if cx.unit_of(c) == my_unit {
                            has_same_unit_machine = true;
                        } else {
                            has_other_unit_machine = true;
                        }
                    }
                }
            }
        }
        if has_same_unit_machine {
            continue;
        }
        if has_other_unit_machine {
            match invert(&ir, cx) {
                Ok(Some((new_ir, _))) => {
                    if dexrs_ir::verify_with(&new_ir, cx.program().symbols()).is_err() {
                        return Some(KotlinRefusal::new("coroutine: inverted IR invalid"));
                    }
                }
                Ok(None) => {
                    return Some(KotlinRefusal::new(
                        "coroutine: owner function has no state machine",
                    ));
                }
                Err(r) => return Some(r),
            }
            continue;
        }
        let check_res = match invert(&ir, cx) {
            Ok(Some((new_ir, _))) => {
                // If `invert_tail_call` inverted a Unit-tail (b) machine-less builder, `new_ir`
                // no longer has `if (r == S'') return r` (deleted as `ExitTest` + `Sentinel`).
                // Verify `ir` (a strict superset of `new_ir`'s completion uses) with that
                // accepted `BuilderSite`.
                let unit_tail_site = ir
                    .params
                    .last()
                    .copied()
                    .and_then(|c| check_machineless_builder(&ir, cx, c).ok().flatten())
                    .filter(|s| s.unit_tail.is_some());
                if let Some(site) = unit_tail_site {
                    check_completion_uses_with_site(&ir, cx, Some(&site))
                } else {
                    check_completion_uses(&new_ir, cx)
                }
            }
            Ok(None) => check_completion_uses(&ir, cx),
            Err(r) => return Some(r),
        };
        if let Err(r) = check_res {
            return Some(r);
        }
    }
    None
}

/// The completion-use condition of [`suspend_fns_plan_check`] on `kir_of(m)`.
fn check_completion_uses(ir: &MethodIr, cx: &PlanCx<'_>) -> Result<(), KotlinRefusal> {
    let Some(&completion) = ir.params.last() else {
        return Ok(());
    };
    let site = check_machineless_builder(ir, cx, completion)?;
    check_completion_uses_with_site(ir, cx, site.as_ref())
}

fn check_completion_uses_with_site(
    ir: &MethodIr,
    cx: &PlanCx<'_>,
    site: Option<&super::builders::BuilderSite>,
) -> Result<(), KotlinRefusal> {
    let program = cx.program();
    let runtime = cx.kotlin().runtime();
    if !charge_work(ir_pass_cost(ir).saturating_mul(2)) || !cx.charge(ir_pass_cost(ir)) {
        return Err(KotlinRefusal::new("budget"));
    }
    let Some(&completion) = ir.params.last() else {
        return Ok(());
    };
    // A `CancellableContinuationImpl` (by name, or the resolved role and its subclasses, so an
    // R8-renamed kotlinx body outside the row refuses too).
    let builder = ir.insts.iter().any(|inst| {
        matches!(inst.op, Op::NewInstance { ty, .. } if super::builders::names_cci_role(program, runtime, ty))
    });
    if builder
        && !site
            .as_ref()
            .is_some_and(|b| b.row == BuilderRow::Cancellable)
    {
        return Err(KotlinRefusal::new("coroutine: kotlinx builder"));
    }
    // `suspendCoroutine` bodies are the SUSPEND_COROUTINE row's, which needs all three of its
    // roles (R8 inlining `intercepted` or `getOrThrow` leaves the body to Java).
    let sc_ty = runtime.safe_continuation().filter(|_| {
        runtime.safe_continuation_get_or_throw().is_some() && runtime.intercepted().is_some()
    });
    let has_safe_cont = sc_ty.is_some_and(|sc| {
        ir.insts
            .iter()
            .any(|inst| matches!(inst.op, Op::NewInstance { ty, .. } if ty == sc))
    });
    let aliases = compute_value_aliases(
        ir,
        &BTreeSet::from([completion]),
        &BTreeSet::new(),
        &BTreeSet::new(),
    );
    let escapes = || KotlinRefusal::new("coroutine: completion stored or passed elsewhere");
    for (ii, inst) in ir.insts.iter().enumerate() {
        if !ir.uses_of(inst).any(|u| aliases.contains(&u)) {
            continue;
        }
        if let Some(b) = &site {
            // Every other completion use of a builder function refuses: the AST row prints
            // only the builder (no `coroutineContext`, no other suspend call).
            let id = u32::try_from(ii).ok().map(InstId);
            if id.is_some_and(|id| b.k_insts.contains(&id)) {
                continue;
            }
            match inst.op {
                Op::CheckCast { dst, .. } | Op::Phi { dst, .. } if aliases.contains(&dst) => {
                    continue;
                }
                _ => return Err(escapes()),
            }
        }
        match inst.op {
            Op::CheckCast { dst, .. } if aliases.contains(&dst) => {}
            Op::Phi { dst, .. } if aliases.contains(&dst) => {}
            Op::Invoke {
                target: InvokeTarget::Method(callee),
                args,
                ..
            } => {
                let ops = ir.operands_of(args);
                let only_arg = ops.len() == 1 && ops.first().is_some_and(|u| aliases.contains(u));
                if only_arg && runtime.is_continuation_context_getter(callee) {
                    continue;
                }
                if has_safe_cont
                    && only_arg
                    && (runtime.is_intercepted(callee)
                        || runtime.is_probe_coroutine_suspended(callee))
                {
                    continue;
                }
                let Some(pos) = suspend_call_cont_arg_pos(program, cx.kotlin(), callee, ops) else {
                    return Err(escapes());
                };
                let at_pos_only = ops.iter().enumerate().all(|(idx, u)| {
                    if idx == pos {
                        aliases.contains(u)
                    } else {
                        !aliases.contains(u)
                    }
                });
                if !at_pos_only {
                    return Err(escapes());
                }
                check_suspend_callee_e6(cx, callee)?;
            }
            _ => return Err(escapes()),
        }
    }
    for (bi, blk) in ir.blocks.iter().enumerate() {
        if blk
            .term
            .uses()
            .into_iter()
            .flatten()
            .any(|u| aliases.contains(&u))
        {
            let b = u32::try_from(bi).ok().map(BlockId);
            if site
                .as_ref()
                .is_some_and(|s| b.is_some_and(|b| s.k_terms.contains(&b)))
            {
                continue;
            }
            return Err(escapes());
        }
    }
    if site.is_some() {
        // `check_machineless_builder` accounted for every sentinel of the function.
        return Ok(());
    }
    if !has_safe_cont
        && ir
            .insts
            .iter()
            .any(|inst| is_sentinel_op(&inst.op, program, runtime))
    {
        return Err(KotlinRefusal::new(
            "coroutine: COROUTINE_SUSPENDED test not inverted",
        ));
    }
    Ok(())
}

/// Finds the single owner function of a non-merged `ContinuationImpl` class `class` by inspecting
/// its `invokeSuspend` body, following kotlinc's synthetic `access$f` forwarder for private
/// suspend functions (e.g. `La1/m;->c` forwarding straight to `private static final f`).
fn find_single_continuation_owner(
    cx: &PlanCx<'_>,
    class: ClassId,
) -> Result<MethodId, KotlinRefusal> {
    let program = cx.program();
    let def = program
        .get_class_by_id(class)
        .ok_or_else(|| KotlinRefusal::new("coroutine: missing continuation class"))?;
    let invoke_suspend = find_invoke_suspend(program, class)
        .ok_or_else(|| KotlinRefusal::new("coroutine: continuation missing invokeSuspend"))?;
    let ir = cx.lift(invoke_suspend).ok_or_else(|| {
        KotlinRefusal::new(if cx.exhausted() {
            "budget"
        } else {
            "coroutine: cannot lift continuation invokeSuspend"
        })
    })?;
    let raw_owner = extract_continuation_callback_owner(
        program,
        cx.kotlin(),
        def.ty,
        &ir,
        ir.entry,
        false,
        false,
    )
    .or_else(|| {
        extract_continuation_callback_owner_ext(program, cx.kotlin(), def.ty, &ir, ir.entry)
    })
    .ok_or_else(|| KotlinRefusal::new("coroutine: non-canonical continuation invokeSuspend"))?;
    Ok(unwrap_synthetic_suspend_forwarder(cx, raw_owner))
}

/// If `m` is a 1-call synthetic/bridge forwarder (same-class `access$f` or generic bridge,
/// `invoke-super` bridge forwarding to a superclass method, or a `k = 4` `MultiFileClassFacade`
/// static forwarder to its `k = 5` part — even when R8 renamed facade and part methods
/// differently!), returns the forwarded target; otherwise returns `m`.
fn unwrap_synthetic_suspend_forwarder(cx: &PlanCx<'_>, m: MethodId) -> MethodId {
    unwrap_synthetic_suspend_forwarder_with(cx.program(), cx.kotlin(), &|id| cx.lift(id), m)
}

pub(crate) fn unwrap_synthetic_suspend_forwarder_with(
    program: &Program<'_>,
    kp: &crate::plan::KotlinProgram,
    lift: &dyn Fn(MethodId) -> Option<MethodIr>,
    m: MethodId,
) -> MethodId {
    let mut cur = m;
    let mut seen = BTreeSet::new();
    seen.insert(cur);
    for _ in 0..4 {
        let next = unwrap_one_forwarder_with(program, kp, lift, cur);
        if next == cur || !seen.insert(next) {
            break;
        }
        cur = next;
    }
    cur
}

fn unwrap_one_forwarder_with(
    program: &Program<'_>,
    kp: &crate::plan::KotlinProgram,
    lift: &dyn Fn(MethodId) -> Option<MethodIr>,
    m: MethodId,
) -> MethodId {
    let Some((c_def, m_def)) = shape::method_def(program, m) else {
        return m;
    };
    let is_mf_facade = matches!(
        kp.metadata(c_def.id).map(|meta| &meta.metadata),
        Some(crate::metadata::KotlinMetadata::MultiFileClassFacade(_))
    );
    if (!m_def.access.is_synthetic() && !m_def.access.is_bridge() && !is_mf_facade)
        || m_def.access.is_synchronized()
        || m_def.code.is_none()
    {
        return m;
    }
    let Some(ir) = lift(m) else {
        return m;
    };
    if ir.blocks.len() != 1 {
        return m;
    }
    let Some(blk) = ir.blocks.first() else {
        return m;
    };
    if !blk.catches.is_empty() {
        return m;
    }
    let calls: Vec<_> = shape::calls(&ir)
        .filter(|(_, c, _, _)| crate::pass::lambdas::fold::is_unbox_method(program, *c).is_none())
        .collect();
    let [(kind, callee, call_args, Some(dst))] = calls.as_slice() else {
        return m;
    };
    if *callee == m {
        return m;
    }
    // Verify `ir` has no side-effecting instructions other than the single forwarding call
    // (and allowed primitive unboxing helpers).
    let mut saw_forward_call = false;
    for &ii in &blk.insts {
        let Some(inst) = ir.inst(ii) else {
            return m;
        };
        match inst.op {
            Op::Const { .. }
            | Op::Phi { .. }
            | Op::Unary { .. }
            | Op::Compare { .. }
            | Op::InstanceOf { .. }
            | Op::CheckCast { .. }
            | Op::InstanceGet { .. } => {}
            Op::Invoke {
                kind: k,
                target: InvokeTarget::Method(cm),
                dst: d,
                ..
            } if !saw_forward_call && k == *kind && cm == *callee && d == Some(*dst) => {
                saw_forward_call = true;
            }
            Op::Invoke {
                target: InvokeTarget::Method(cm),
                ..
            } if crate::pass::lambdas::fold::is_unbox_method(program, cm).is_some() => {}
            _ => return m,
        }
    }
    if !saw_forward_call {
        return m;
    }
    let target_ty = program.symbols().method(*callee).class;
    let cls_desc = program.symbols().type_desc(c_def.ty);
    let target_desc = program.symbols().type_desc(target_ty);
    let is_default_impls_cls = cls_desc.ends_with("$DefaultImpls;") || cls_desc.ends_with("$-CC;");
    let is_default_impls_target =
        target_desc.ends_with("$DefaultImpls;") || target_desc.ends_with("$-CC;");
    let is_default_impls_of_target = cls_desc
        .strip_suffix("$DefaultImpls;")
        .or_else(|| cls_desc.strip_suffix("$-CC;"))
        .is_some_and(|stem| target_desc.strip_suffix(';') == Some(stem));
    let forwards_exact_params = call_args.len() == ir.params.len()
        && call_args
            .iter()
            .zip(&ir.params)
            .all(|(&arg, &param)| unwrap_cast(&ir, arg) == param);
    let is_companion_static_forward = *kind == InvokeKind::Static
        && m_def.access.is_synthetic()
        && m_def.access.is_static()
        && forwards_exact_params
        && (shape::signature(program, m).is_some_and(|(ps, _)| ps.first() == Some(&target_ty))
            || is_default_impls_cls
            || is_default_impls_target);
    // Subclass `access$` virtual/interface forwarders (e.g. `RoktViewModel.access$call` ->
    // `BaseViewModel.call`) AND `$DefaultImpls` / `$-CC` static synthetic accessors forwarding to
    // the interface method (`Iface$DefaultImpls.access$executeWithinCallContext` ->
    // `Iface.executeWithinCallContext`).
    let is_subclass_or_iface_access_forward =
        matches!(*kind, InvokeKind::Virtual | InvokeKind::Interface)
            && m_def.access.is_synthetic()
            && m_def.access.is_static()
            && forwards_exact_params
            && (program.is_subtype(c_def.ty, target_ty) == dexrs_model::Subtype::Yes
                || is_default_impls_of_target);
    let allowed_target = target_ty == c_def.ty
        || (*kind == InvokeKind::Super
            && (m_def.access.is_bridge() || m_def.access.is_synthetic()))
        || (*kind == InvokeKind::Static && is_mf_facade)
        || is_companion_static_forward
        || is_subclass_or_iface_access_forward;
    if !allowed_target {
        return m;
    }
    if matches!(blk.term, Terminator::Return(Some(v)) if unwrap_cast(&ir, v) == *dst) {
        return *callee;
    }
    m
}

/// Inverts the coroutine state machine of `ir` (`ir_of(m)`), returning:
/// - `Ok(Some((new_ir, inversion)))` when `ir` is a recognised state machine (or tail-call suspend
///   function with exit checks) that was inverted;
/// - `Ok(None)` when `ir` is not a state machine (including suspend functions without points and
///   pure tail-call suspend functions with no sentinel exit check);
/// - `Err(refusal)` when `ir` is a state machine that cannot be inverted exactly.
pub(crate) fn invert(
    ir: &MethodIr,
    cx: &PlanCx<'_>,
) -> Result<Option<(MethodIr, Inversion)>, KotlinRefusal> {
    if !cx.charge(1) {
        return Err(KotlinRefusal::new("budget"));
    }
    // Every whole-IR pass of the inversion is charged to `cx` (`docs/KOTLIN.md` §2.1): the
    // scope meters them against the fuel left and memoises the alias sets per IR.
    let scope = WorkScope::open(cx.fuel_left());
    let res = invert_metered(ir, cx);
    if !scope.is_outer() {
        // A nested inversion: the outer scope charges the shared meter once.
        return res;
    }
    let (used, exhausted) = scope.usage();
    if exhausted {
        let _ = cx.charge(used);
        return Err(KotlinRefusal::new("budget"));
    }
    if !cx.charge(used) {
        return Err(KotlinRefusal::new("budget"));
    }
    res
}

fn invert_metered(
    ir: &MethodIr,
    cx: &PlanCx<'_>,
) -> Result<Option<(MethodIr, Inversion)>, KotlinRefusal> {
    let program = cx.program();
    let kp = cx.kotlin();
    let Some((class_def, _)) = shape::method_def(program, ir.method) else {
        return Ok(None);
    };

    // 1. Is `ir.method` the `invokeSuspend` of a suspend-lambda class?
    if let Some(mc) = kp.facts().machine(class_def.id) {
        if mc.kind.is_suspend_lambda()
            && find_invoke_suspend(program, class_def.id) == Some(ir.method)
        {
            return invert_suspend_lambda(ir, cx, class_def.id);
        }
        // A continuation class's own `invokeSuspend` is never inverted (it is hidden with the class).
        return Ok(None);
    }

    // 2. Is `ir.method` a named `suspend` function (metadata, override, `$suspendImpl`, or
    //    R8-renamed `$suspendImpl`)?
    let lift = |id| cx.lift(id);
    let is_named_suspend = is_suspend_function_with(program, kp, Some(&lift), ir.method)
        || shape::method_def(program, ir.method).is_some_and(|(cd, md)| {
            md.access.is_static() && is_renamed_suspend_impl(cx, cd.id, ir.method)
        });
    if !is_named_suspend {
        return Ok(None);
    }

    // Check if `ir` has a named-function continuation prologue.
    if let Some(prologue) = match_named_prologue(ir, cx)? {
        return invert_named_machine(ir, cx, &prologue);
    }

    // Otherwise check for a tail-call suspend function with sentinel exit checks to delete.
    invert_tail_call(ir, cx)
}

// ---------------------------------------------------------------------------
// Prologue matching for named suspend functions
// ---------------------------------------------------------------------------

#[derive(Clone, Debug)]
struct NamedPrologue {
    cont_class: ClassId,
    cont_ty: TypeId,
    cont_val: ValueId,
    completion_val: ValueId,
    label_field: FieldId,
    result_field: Option<FieldId>,
    result_val: Option<ValueId>,
    result_read_inst: Option<InstId>,
    class_id: Option<i32>,
    /// The join block where `cont_val` is defined (entry of `kir_of`).
    join_block: BlockId,
    /// Prologue blocks strictly before `join_block` (skipped in `kir_of`, instructions marked
    /// `DeletedRole::Prologue` in `Inversion`).
    pre_join_blocks: BTreeSet<BlockId>,
    /// Non-prologue instructions hoisted by R8 into `ir.entry` before `instanceof C` (e.g.
    /// `v0 = p0.field`), which must stay alive in both `kir_of` and V2's pruned original IR.
    entry_hoisted_insts: BTreeSet<InstId>,
    /// Prologue instructions inside `join_block` itself (e.g., `K = phi(...)`).
    join_prologue_insts: BTreeSet<InstId>,
}

/// Attempts to recognise a named suspend function's prologue at `ir.entry`.
///
/// Returns `Ok(None)` if `ir.entry` does not begin with a continuation `instanceof` check (so the
/// function is a tail-call or no-point suspend function), `Ok(Some(..))` on match, or `Err(..)`
/// if it begins with a continuation prologue that fails a condition.
fn match_named_prologue(
    ir: &MethodIr,
    cx: &PlanCx<'_>,
) -> Result<Option<NamedPrologue>, KotlinRefusal> {
    let program = cx.program();
    let kp = cx.kotlin();
    let Some(&completion_val) = ir.params.last() else {
        return Ok(None);
    };
    let Some(entry_blk) = ir.block(ir.entry) else {
        return Ok(None);
    };

    // Find `instanceof C` on `completion_val` in `ir.entry`, where `C` is a continuation class.
    let mut inst_of: Option<(InstId, ValueId, ClassId, TypeId)> = None;
    for &ii in &entry_blk.insts {
        let Some(inst) = ir.inst(ii) else { continue };
        if let Op::InstanceOf { dst, obj, ty } = inst.op {
            if unwrap_cast(ir, obj) == completion_val {
                if let Some(cid) = program.class_id(ty) {
                    if kp
                        .facts()
                        .machine(cid)
                        .is_some_and(|m| m.kind.is_continuation())
                    {
                        inst_of = Some((ii, dst, cid, ty));
                        break;
                    }
                }
            }
        }
    }
    let Some((inst_of_ii, inst_of_dst, cont_class, cont_ty)) = inst_of else {
        return Ok(None);
    };

    // Identify any non-prologue instructions hoisted by R8 into `ir.entry` before `instanceof C`
    // (such as `iget` of a parameter's field used throughout the method body).
    let mut entry_hoisted_insts: BTreeSet<InstId> = BTreeSet::new();
    if entry_blk.catches.is_empty() {
        // Collect the `CheckCast` chain on `completion_val` feeding `inst_of_ii` (prologue-only).
        let mut prologue_entry_insts: BTreeSet<InstId> = BTreeSet::from([inst_of_ii]);
        if let Some(Op::InstanceOf { mut obj, .. }) = ir.inst(inst_of_ii).map(|i| i.op) {
            for _ in 0..8 {
                if obj == completion_val {
                    break;
                }
                if let Some(di) = ir.value(obj).and_then(|v| v.def.inst()) {
                    if let Some(Op::CheckCast { obj: inner, .. }) = ir.inst(di).map(|i| i.op) {
                        prologue_entry_insts.insert(di);
                        obj = inner;
                        continue;
                    }
                }
                break;
            }
        }
        // Track all prologue-derived values transitively across `entry_blk.insts` so no hoisted
        // instruction can ever reference a deleted prologue value.
        let mut prologue_vals: BTreeSet<ValueId> = BTreeSet::from([completion_val, inst_of_dst]);
        for &pii in &prologue_entry_insts {
            if let Some(d) = ir.inst(pii).and_then(|i| i.op.dst()) {
                prologue_vals.insert(d);
            }
        }
        let mut hoisted_vals: BTreeSet<ValueId> = BTreeSet::new();
        for &ii in &entry_blk.insts {
            let Some(inst) = ir.inst(ii) else { continue };
            if prologue_entry_insts.contains(&ii) {
                if let Some(d) = inst.op.dst() {
                    prologue_vals.insert(d);
                }
                continue;
            }
            if matches!(inst.op, Op::Const { .. }) {
                continue;
            }
            let touches_prologue = ir
                .uses_of(inst)
                .any(|u| prologue_vals.contains(&u) || unwrap_cast(ir, u) == completion_val);
            if touches_prologue {
                if let Some(d) = inst.op.dst() {
                    prologue_vals.insert(d);
                }
            } else {
                entry_hoisted_insts.insert(ii);
                if let Some(d) = inst.op.dst() {
                    hoisted_vals.insert(d);
                }
            }
        }
        // Any `Const` in `ir.entry` consumed by a hoisted instruction must stay alive with it.
        if !entry_hoisted_insts.is_empty() {
            let mut needed_consts: BTreeSet<ValueId> = BTreeSet::new();
            for &ii in &entry_hoisted_insts {
                if let Some(inst) = ir.inst(ii) {
                    for u in ir.uses_of(inst) {
                        if !hoisted_vals.contains(&u) {
                            needed_consts.insert(u);
                        }
                    }
                }
            }
            for &ii in &entry_blk.insts {
                if let Some(inst) = ir.inst(ii) {
                    if let Op::Const { dst, .. } = inst.op {
                        if needed_consts.contains(&dst) {
                            entry_hoisted_insts.insert(ii);
                        }
                    }
                }
            }
        }
    }

    // Entry must branch on `inst_of_dst == 0` / `!= 0`.
    let Terminator::If {
        cond,
        lhs,
        rhs: None,
        then_,
        else_,
    } = entry_blk.term
    else {
        return Err(KotlinRefusal::new(
            "coroutine: malformed prologue instanceof branch",
        ));
    };
    if lhs != inst_of_dst {
        return Err(KotlinRefusal::new(
            "coroutine: malformed prologue instanceof test",
        ));
    }
    let (check_blk, alloc_from_instof) = match cond {
        Cond::Eq => (else_, then_),
        Cond::Ne => (then_, else_),
        _ => {
            return Err(KotlinRefusal::new(
                "coroutine: malformed prologue instanceof cond",
            ));
        }
    };

    // Walk `check_blk` (possibly 2 blocks if merged class-id check is separate from label-mask check).
    let mut pre_join_blocks: BTreeSet<BlockId> = BTreeSet::new();
    pre_join_blocks.insert(ir.entry);

    let mut cur = check_blk;
    let mut k_reuse_vals: BTreeSet<ValueId> = BTreeSet::new();
    k_reuse_vals.insert(completion_val);
    let mut label_field: Option<FieldId> = None;
    let mut label_vals: BTreeSet<ValueId> = BTreeSet::new();
    let mut masked_val: Option<ValueId> = None;
    let mut alloc_blocks: BTreeSet<BlockId> = BTreeSet::new();
    alloc_blocks.insert(alloc_from_instof);
    let mut class_id: Option<i32> = None;
    let mut reuse_blk: Option<BlockId> = None;

    for _ in 0..4 {
        if !pre_join_blocks.insert(cur) {
            return Err(KotlinRefusal::new("coroutine: cycle in prologue"));
        }
        let Some(blk) = ir.block(cur) else {
            return Err(KotlinRefusal::new("coroutine: missing prologue block"));
        };
        let mut id_read_val: Option<ValueId> = None;
        for &ii in &blk.insts {
            let Some(inst) = ir.inst(ii) else { continue };
            match inst.op {
                Op::CheckCast { dst, obj, ty }
                    if ty == cont_ty && k_reuse_vals.contains(&unwrap_cast(ir, obj)) =>
                {
                    k_reuse_vals.insert(dst);
                }
                Op::InstanceGet {
                    dst, obj, field, ..
                } if k_reuse_vals.contains(&unwrap_cast(ir, obj))
                    && program.symbols().field(field).class == cont_ty =>
                {
                    if program
                        .symbols()
                        .type_desc(program.symbols().field(field).ty)
                        == "I"
                    {
                        // Could be `label` or `$r8$classId`. Disambiguated by `And` with `i32::MIN`.
                        label_vals.insert(dst);
                        if label_field.is_none() {
                            label_field = Some(field);
                        }
                        id_read_val = Some(dst);
                    } else if is_label_or_id_field_type(program, field) {
                        id_read_val = Some(dst);
                    }
                }
                Op::Binary {
                    dst,
                    op: BinOp::And,
                    lhs: a,
                    rhs: b,
                    ..
                } => {
                    let is_min_a = const_i32(ir, a) == Some(i32::MIN);
                    let is_min_b = const_i32(ir, b) == Some(i32::MIN);
                    if (is_min_a && label_vals.contains(&b))
                        || (is_min_b && label_vals.contains(&a))
                    {
                        masked_val = Some(dst);
                        // Confirm exact `label_field` from the operand of `And`.
                        let lbl_op = if is_min_a { b } else { a };
                        if let Some(Op::InstanceGet { field, .. }) = shape::def_op(ir, lbl_op) {
                            label_field = Some(*field);
                        }
                    }
                }
                _ => {}
            }
        }
        match blk.term {
            Terminator::If {
                cond,
                lhs,
                rhs: None,
                then_,
                else_,
            } if Some(lhs) == masked_val => {
                let (nz_target, z_target) = match cond {
                    Cond::Eq => (else_, then_),
                    Cond::Ne => (then_, else_),
                    _ => {
                        return Err(KotlinRefusal::new(
                            "coroutine: malformed prologue mask cond",
                        ));
                    }
                };
                reuse_blk = Some(nz_target);
                alloc_blocks.insert(z_target);
                break;
            }
            // Optional merged `$r8$classId` equality test before the mask test.
            Terminator::If {
                cond: cond @ (Cond::Eq | Cond::Ne),
                lhs,
                rhs,
                then_,
                else_,
            } if id_read_val.is_some_and(|v| v == lhs || rhs == Some(v)) => {
                let id_const = match rhs {
                    None => Some(0),
                    Some(r) if Some(lhs) == id_read_val => const_i32(ir, r),
                    Some(r) if Some(r) == id_read_val => const_i32(ir, lhs),
                    _ => None,
                };
                class_id = id_const;
                let (eq_t, ne_t) = if cond == Cond::Eq {
                    (then_, else_)
                } else {
                    (else_, then_)
                };
                alloc_blocks.insert(ne_t);
                cur = eq_t;
            }
            _ => return Err(KotlinRefusal::new("coroutine: malformed prologue check")),
        }
    }

    let (Some(reuse_b), Some(label_field)) = (reuse_blk, label_field) else {
        return Err(KotlinRefusal::new("coroutine: prologue missing mask check"));
    };

    // Inspect `reuse_b`: `k_reuse.label = label - MIN_VALUE` (or `+ MIN_VALUE` / `^ MIN_VALUE`),
    // ending in `Goto(join_block)`.
    pre_join_blocks.insert(reuse_b);
    let Some(r_blk) = ir.block(reuse_b) else {
        return Err(KotlinRefusal::new(
            "coroutine: missing prologue reuse block",
        ));
    };
    let mut saw_label_unmask = false;
    let mut unmasked_vals: BTreeSet<ValueId> = BTreeSet::new();
    let mut reuse_lbl_vals = label_vals;
    for &ii in &r_blk.insts {
        let Some(inst) = ir.inst(ii) else { continue };
        match inst.op {
            Op::InstanceGet {
                dst, obj, field, ..
            } if field == label_field && k_reuse_vals.contains(&unwrap_cast(ir, obj)) => {
                reuse_lbl_vals.insert(dst);
            }
            Op::Binary {
                dst,
                op: BinOp::Sub | BinOp::Add | BinOp::Xor,
                lhs,
                rhs,
                ..
            } => {
                let is_min =
                    const_i32(ir, lhs) == Some(i32::MIN) || const_i32(ir, rhs) == Some(i32::MIN);
                let uses_lbl = reuse_lbl_vals.contains(&lhs) || reuse_lbl_vals.contains(&rhs);
                if is_min && uses_lbl {
                    unmasked_vals.insert(dst);
                }
            }
            Op::InstancePut {
                obj, field, value, ..
            } if field == label_field
                && k_reuse_vals.contains(&unwrap_cast(ir, obj))
                && unmasked_vals.contains(&value) =>
            {
                saw_label_unmask = true;
            }
            Op::Const { .. } | Op::CheckCast { .. } => {}
            _ => {
                return Err(KotlinRefusal::new(
                    "coroutine: unexpected inst in prologue reuse",
                ));
            }
        }
    }
    if !saw_label_unmask {
        return Err(KotlinRefusal::new(
            "coroutine: prologue reuse missing label unmask",
        ));
    }
    let Terminator::Goto(reuse_next) = r_blk.term else {
        return Err(KotlinRefusal::new(
            "coroutine: prologue reuse does not goto join",
        ));
    };
    let join_block = follow_empty_gotos(ir, reuse_next);
    // Add any intermediate empty goto blocks between reuse_b and join_block.
    collect_goto_chain_into(ir, reuse_next, join_block, &mut pre_join_blocks);

    // Inspect every allocation block: `k_new = new C; <init>(k_new, ...)`, reaching `join_block`.
    let mut k_new_vals: BTreeSet<ValueId> = BTreeSet::new();
    let bases = kp.runtime().machine_bases();
    for alloc_b in alloc_blocks {
        pre_join_blocks.insert(alloc_b);
        let Some(ab) = ir.block(alloc_b) else {
            return Err(KotlinRefusal::new(
                "coroutine: missing prologue alloc block",
            ));
        };
        let mut created: Option<ValueId> = None;
        let mut saw_init = false;
        for &ii in &ab.insts {
            let Some(inst) = ir.inst(ii) else { continue };
            match inst.op {
                Op::Const { .. } | Op::CheckCast { .. } => {}
                Op::NewInstance { dst, ty } if ty == cont_ty => {
                    created = Some(dst);
                    k_new_vals.insert(dst);
                }
                Op::Invoke {
                    kind: InvokeKind::Direct,
                    target: InvokeTarget::Method(m),
                    args,
                    dst: None,
                    ..
                } if shape::name(program, m) == "<init>" => {
                    let ops = ir.operands_of(args);
                    let cls = program.symbols().method(m).class;
                    let valid_ctor_class = cls == cont_ty || bases.contains(&cls);
                    if valid_ctor_class && ops.first().copied() == created && created.is_some() {
                        // Must pass `completion_val` among constructor arguments.
                        let passes_comp = ops
                            .iter()
                            .skip(1)
                            .any(|&a| unwrap_cast(ir, a) == completion_val);
                        if !passes_comp {
                            return Err(KotlinRefusal::new(
                                "coroutine: prologue ctor does not pass completion",
                            ));
                        }
                        saw_init = true;
                    } else {
                        return Err(KotlinRefusal::new(
                            "coroutine: unexpected call in prologue alloc",
                        ));
                    }
                }
                // R8 may inline a continuation constructor's field store (e.g., `this$0` or
                // `$r8$classId`) directly into the allocation block before calling `Base.<init>`.
                Op::InstancePut {
                    obj, field, value, ..
                } if Some(unwrap_cast(ir, obj)) == created
                    && program.symbols().field(field).class == cont_ty =>
                {
                    if let Some(k) = const_i32(ir, value) {
                        if class_id.is_none() {
                            class_id = Some(k);
                        }
                    }
                }
                _ => {
                    return Err(KotlinRefusal::new(
                        "coroutine: unexpected inst in prologue alloc",
                    ));
                }
            }
        }
        if !saw_init {
            return Err(KotlinRefusal::new(
                "coroutine: prologue alloc missing <init>",
            ));
        }
        let Terminator::Goto(alloc_next) = ab.term else {
            return Err(KotlinRefusal::new(
                "coroutine: prologue alloc does not goto join",
            ));
        };
        if follow_empty_gotos(ir, alloc_next) != join_block {
            return Err(KotlinRefusal::new(
                "coroutine: prologue branches do not join",
            ));
        }
        collect_goto_chain_into(ir, alloc_next, join_block, &mut pre_join_blocks);
    }

    // Find the phi defining `cont_val` (joining `k_reuse` and `k_new`) in `join_block` OR in an
    // intermediate phi-only goto block along `reuse_next -> ... -> join_block` (e.g. R8's
    // `:goto_0: move-object v9, v1; goto :goto_1`).
    let mut phi_search_blocks: Vec<BlockId> = Vec::new();
    {
        let mut cur_b = reuse_next;
        for _ in 0..16 {
            phi_search_blocks.push(cur_b);
            if cur_b == join_block {
                break;
            }
            if let Some(Terminator::Goto(n)) = ir.block(cur_b).map(|b| b.term) {
                cur_b = n;
            } else {
                break;
            }
        }
    }
    let mut cont_val: Option<ValueId> = None;
    let mut join_prologue_insts: BTreeSet<InstId> = BTreeSet::new();
    for search_b in phi_search_blocks {
        let Some(sb) = ir.block(search_b) else {
            continue;
        };
        for &ii in &sb.insts {
            let Some(inst) = ir.inst(ii) else { continue };
            if let Op::Phi { dst, args } = inst.op {
                let ops = ir.operands_of(args);
                let all_cont = !ops.is_empty()
                    && ops.iter().all(|v| {
                        let u = unwrap_cast(ir, *v);
                        k_reuse_vals.contains(&u) || k_new_vals.contains(&u)
                    });
                if all_cont {
                    cont_val = Some(dst);
                    if search_b == join_block {
                        join_prologue_insts.insert(ii);
                    }
                    break;
                }
            }
        }
        if cont_val.is_some() {
            break;
        }
    }
    let Some(cont_val) = cont_val else {
        return Err(KotlinRefusal::new(
            "coroutine: prologue join missing continuation phi",
        ));
    };
    let Some(jb) = ir.block(join_block) else {
        return Err(KotlinRefusal::new("coroutine: missing prologue join block"));
    };

    // Find optional `$result = K.result` in `join_block` (an `Object` field of `cont_ty` read
    // directly after the prologue).
    let obj_ty = program.object_type();
    let mut result_field = None;
    let mut result_val = None;
    let mut result_read_inst = None;
    for &ii in &jb.insts {
        let Some(inst) = ir.inst(ii) else { continue };
        if let Op::InstanceGet {
            dst, obj, field, ..
        } = inst.op
        {
            if unwrap_cast(ir, obj) == cont_val
                && program.symbols().field(field).class == cont_ty
                && field != label_field
                && program.symbols().field(field).ty == obj_ty
            {
                result_field = Some(field);
                result_val = Some(dst);
                result_read_inst = Some(ii);
                break;
            }
        }
    }

    Ok(Some(NamedPrologue {
        cont_class,
        cont_ty,
        cont_val,
        completion_val,
        label_field,
        result_field,
        result_val,
        result_read_inst,
        class_id,
        join_block,
        pre_join_blocks,
        entry_hoisted_insts,
        join_prologue_insts,
    }))
}

fn collect_goto_chain_into(
    ir: &MethodIr,
    mut cur: BlockId,
    stop: BlockId,
    out: &mut BTreeSet<BlockId>,
) {
    for _ in 0..16 {
        if cur == stop || !out.insert(cur) {
            break;
        }
        let Some(blk) = ir.block(cur) else { break };
        if let Terminator::Goto(next) = blk.term {
            cur = next;
        } else {
            break;
        }
    }
}

// ---------------------------------------------------------------------------
// E5 check for ContinuationImpl classes
// ---------------------------------------------------------------------------

fn check_continuation_class_e5(
    cx: &PlanCx<'_>,
    cont_class: ClassId,
    owner: MethodId,
    expected_class_id: Option<i32>,
) -> Result<BTreeSet<MethodId>, KotlinRefusal> {
    let program = cx.program();
    let def = program
        .get_class_by_id(cont_class)
        .ok_or_else(|| KotlinRefusal::new("coroutine: missing continuation class"))?;

    // `C` must have no `<clinit>`.
    if def
        .methods
        .iter()
        .any(|m| shape::name(program, m.id) == "<clinit>")
    {
        return Err(KotlinRefusal::new("coroutine: continuation has <clinit>"));
    }

    // `C`'s constructors (if any — R8 may remove them) must only store parameters and call super.
    for m in &def.methods {
        if shape::name(program, m.id) == "<init>" {
            let Some(c_ir) = cx.lift(m.id) else {
                return Err(KotlinRefusal::new(if cx.exhausted() {
                    "budget"
                } else {
                    "coroutine: cannot lift continuation ctor"
                }));
            };
            if !is_pure_storing_ctor(program, &c_ir, def.ty, def.superclass) {
                return Err(KotlinRefusal::new(
                    "coroutine: continuation ctor has side effects",
                ));
            }
        }
    }

    // Collect allowed external referrers: the owner function(s) that share `cont_class`.
    let mut allowed_owners: BTreeSet<MethodId> = BTreeSet::new();
    if let Some(merged) = merged_machine_info(cx, cont_class) {
        if let MergedMachineKind::Continuation { cases } = merged.kind {
            let mut matched = false;
            for (cid_opt, fn_id) in cases {
                allowed_owners.insert(fn_id);
                if fn_id == owner
                    && (expected_class_id.is_none()
                        || cid_opt.is_none()
                        || cid_opt == expected_class_id)
                {
                    matched = true;
                }
            }
            if !matched {
                return Err(KotlinRefusal::new(
                    "coroutine: merged continuation invokeSuspend mismatch",
                ));
            }
        } else {
            return Err(KotlinRefusal::new(
                "coroutine: continuation class is merged suspend lambda",
            ));
        }
    } else {
        let single_owner = find_single_continuation_owner(cx, cont_class)?;
        if single_owner != owner {
            return Err(KotlinRefusal::new(
                "coroutine: continuation invokeSuspend calls different function",
            ));
        }
        allowed_owners.insert(owner);
    }

    // Check E5 xrefs: `C` is named only by `allowed_owners`, `C`'s own members, and hidden
    // `$$forInline` duplicates of an allowed owner on the same class (`KotlinHide::ForInline`).
    let own_methods: BTreeSet<MethodId> = def.methods.iter().map(|m| m.id).collect();
    let owner_class_names: BTreeSet<(ClassId, &str)> = allowed_owners
        .iter()
        .filter_map(|&m| {
            shape::method_def(program, m).map(|(c, _)| (c.id, shape::name(program, m)))
        })
        .collect();
    for site in program.xrefs_to_type(def.ty) {
        if !own_methods.contains(&site.method) && !allowed_owners.contains(&site.method) {
            let is_for_inline_dup = shape::name(program, site.method)
                .strip_suffix("$$forInline")
                .is_some_and(|stem| {
                    shape::method_def(program, site.method).is_some_and(|(c, m_def)| {
                        owner_class_names.contains(&(c.id, stem))
                            && m_def.access.is_private()
                            && m_def.access.is_static()
                            && program.xrefs_to_method(site.method).is_empty()
                            && cx.added_refs().is_none_or(|added| {
                                added.of(RefKey::Method(site.method)).is_empty()
                            })
                            && cx.kotlin().metadata(c.id).is_some_and(|meta| {
                                let fns = match &meta.metadata {
                                    crate::metadata::KotlinMetadata::Class(k) => {
                                        k.functions.as_slice()
                                    }
                                    crate::metadata::KotlinMetadata::FileFacade(p)
                                    | crate::metadata::KotlinMetadata::MultiFileClassPart {
                                        package: p,
                                        ..
                                    } => p.functions.as_slice(),
                                    _ => &[],
                                };
                                fns.iter().any(|f| {
                                    f.flags.is_inline() && f.flags.is_suspend() && f.name == stem
                                })
                            })
                    })
                });
            if !is_for_inline_dup {
                return Err(KotlinRefusal::new(
                    "coroutine: continuation class referenced externally",
                ));
            }
        }
    }
    if let Some(added) = cx.added_refs() {
        let allowed_classes: BTreeSet<ClassId> = std::iter::once(cont_class)
            .chain(
                allowed_owners
                    .iter()
                    .filter_map(|&m| shape::method_def(program, m).map(|(c, _)| c.id)),
            )
            .collect();
        for &from_cid in added.of(RefKey::Class(def.ty)) {
            if !allowed_classes.contains(&from_cid) {
                return Err(KotlinRefusal::new(
                    "coroutine: continuation class referenced by IR stage",
                ));
            }
        }
    }

    Ok(allowed_owners)
}

/// Checks that constructor `ir` of `class_ty` only stores parameters/constants into fields of
/// `class_ty` and calls one `super.<init>` (with `this` and parameter/constant args).
pub(crate) fn is_pure_storing_ctor(
    program: &Program<'_>,
    ir: &MethodIr,
    class_ty: TypeId,
    super_ty: Option<TypeId>,
) -> bool {
    if ir.blocks.len() != 1 {
        return false;
    }
    let Some(blk) = ir.blocks.first() else {
        return false;
    };
    if !blk.catches.is_empty() || !matches!(blk.term, Terminator::Return(None)) {
        return false;
    }
    let Some(this_val) = shape::param(ir, 0) else {
        return false;
    };
    let mut saw_super = false;
    for &ii in &blk.insts {
        let Some(inst) = ir.inst(ii) else {
            return false;
        };
        match inst.op {
            Op::Const { .. } | Op::CheckCast { .. } => {}
            Op::InstancePut {
                obj, field, value, ..
            } => {
                if unwrap_cast(ir, obj) != this_val
                    || program.symbols().field(field).class != class_ty
                {
                    return false;
                }
                let ok_val =
                    ir.params.contains(&unwrap_cast(ir, value)) || const_i32(ir, value).is_some();
                if !ok_val {
                    return false;
                }
            }
            Op::Invoke {
                kind: InvokeKind::Direct,
                target: InvokeTarget::Method(m),
                args,
                dst: None,
                ..
            } if !saw_super && shape::name(program, m) == "<init>" => {
                let cls = program.symbols().method(m).class;
                let ops = ir.operands_of(args);
                if (Some(cls) == super_ty || cls == class_ty)
                    && ops.first().copied().map(|v| unwrap_cast(ir, v)) == Some(this_val)
                {
                    saw_super = true;
                } else {
                    return false;
                }
            }
            _ => return false,
        }
    }
    saw_super
}

// ---------------------------------------------------------------------------
// Named suspend function inversion
// ---------------------------------------------------------------------------

fn invert_named_machine(
    ir: &MethodIr,
    cx: &PlanCx<'_>,
    prologue: &NamedPrologue,
) -> Result<Option<(MethodIr, Inversion)>, KotlinRefusal> {
    let allowed_owners =
        check_continuation_class_e5(cx, prologue.cont_class, ir.method, prologue.class_id)?;

    let mut ctx = MachineAnalyzeCtx {
        ir,
        cx,
        cont_class: prologue.cont_class,
        cont_ty: prologue.cont_ty,
        cont_val: prologue.cont_val,
        result_val: prologue.result_val,
        result_field: prologue.result_field,
        expected_label_field: Some(prologue.label_field),
        is_lambda: false,
        param_fields: BTreeSet::new(),
        capture_fields: BTreeSet::new(),
        allowed_field_readers: allowed_owners,
    };

    let arm = analyze_machine_arm(&mut ctx, prologue.join_block, None)?;

    // Collect deleted edges, unreachable blocks `B_d`, and deleted instructions `I_d`.
    let mut deleted_edges = arm.deleted_edges;
    deleted_edges.sort_by_key(|(b, _)| *b);
    deleted_edges.dedup();

    let deleted_blocks = compute_unreachable_without(ir, ir.entry, &deleted_edges)?;

    // Check E2: every non-0 dispatch target and default must be in `deleted_blocks`.
    if let Some(disp) = &arm.dispatch {
        verify_e2_dispatch_unreachable(disp, &deleted_blocks)?;
    }

    // Build `deleted_insts` over remaining blocks (not in `deleted_blocks`).
    let mut del_map: BTreeMap<InstId, DeletedRole> = BTreeMap::new();
    for &b in &prologue.pre_join_blocks {
        if deleted_blocks.contains(&b) {
            continue;
        }
        if let Some(blk) = ir.block(b) {
            for &ii in &blk.insts {
                if b == ir.entry && prologue.entry_hoisted_insts.contains(&ii) {
                    continue;
                }
                del_map.insert(ii, DeletedRole::Prologue);
            }
        }
    }
    for &ii in &prologue.join_prologue_insts {
        del_map.insert(ii, DeletedRole::Prologue);
    }
    if let Some(rr) = prologue.result_read_inst {
        del_map.insert(rr, DeletedRole::ResultRead);
    }
    for (ii, role) in arm.deleted_insts {
        if let Some(inst) = ir.inst(ii) {
            if !deleted_blocks.contains(&inst.block) {
                del_map.entry(ii).or_insert(role);
            }
        }
    }

    // Check E4 (dead stores), E7 (continuation escape), and sentinel liveness.
    finalize_arm_checks(
        ir,
        cx,
        &ctx,
        &deleted_blocks,
        &deleted_edges,
        &arm.matched_points,
        &mut del_map,
    )?;

    // Rebuild `kir_of` starting at `prologue.join_block`, skipping `prologue.pre_join_blocks`.
    let mut value_subst: BTreeMap<ValueId, ValueId> = BTreeMap::new();
    value_subst.insert(prologue.cont_val, prologue.completion_val);

    let mut term_overrides: BTreeMap<BlockId, Terminator> = BTreeMap::new();
    // Replace the dispatch chain's first block terminator with `Goto(b_start)`.
    if let Some(first_disp) = arm
        .dispatch
        .as_ref()
        .and_then(|d| d.chain_blocks.first().copied())
    {
        term_overrides.insert(first_disp, Terminator::Goto(arm.start_block));
    }
    for pt in &arm.matched_points {
        term_overrides.insert(pt.if_block, Terminator::Goto(pt.fallthrough));
    }

    let (new_ir, remap) = build_inverted_ir(
        ir,
        cx.program(),
        prologue.join_block,
        &prologue.pre_join_blocks,
        &deleted_blocks,
        &del_map,
        &term_overrides,
        &value_subst,
    )?;

    let inversion = Inversion {
        deleted_edges,
        deleted_blocks: deleted_blocks.into_iter().collect(),
        deleted_insts: del_map.into_iter().collect(),
        remap,
    };
    Ok(Some((new_ir, inversion)))
}

// ---------------------------------------------------------------------------
// Suspend lambda & merged suspend lambda inversion
// ---------------------------------------------------------------------------

/// Summary of a suspend lambda class's capture and parameter fields.
#[derive(Clone, Debug, Default)]
pub(crate) struct LambdaFieldLayout {
    /// Capture fields stored by `<init>` (and copied in `create`).
    pub capture_fields: BTreeSet<FieldId>,
    /// Parameter fields stored by `create` from its non-completion parameters, in parameter order.
    pub param_fields: Vec<(usize, FieldId)>,
}

/// Inspects a suspend-lambda class's constructors and `create` method to extract its capture
/// fields and parameter fields (`docs/KOTLIN.md` §4.2).
pub(crate) fn analyze_suspend_lambda_fields(
    program: &Program<'_>,
    kp: &crate::plan::KotlinProgram,
    class: ClassId,
    lift: &dyn Fn(MethodId) -> Option<MethodIr>,
) -> Result<LambdaFieldLayout, KotlinRefusal> {
    let def = program
        .get_class_by_id(class)
        .ok_or_else(|| KotlinRefusal::new("coroutine: missing lambda class"))?;
    let mut layout = LambdaFieldLayout::default();

    // 1. Inspect constructors: fields stored from constructor parameters are capture fields
    //    (excluding `$r8$classId` if present, handled separately).
    for m in &def.methods {
        if shape::name(program, m.id) != "<init>" || m.code.is_none() {
            continue;
        }
        let Some(c_ir) = lift(m.id) else {
            return Err(KotlinRefusal::new("coroutine: cannot lift lambda ctor"));
        };
        if !is_pure_storing_ctor(program, &c_ir, def.ty, def.superclass) {
            // R8 may call `ContinuationImpl.<init>` directly instead of `SuspendLambda.<init>`!
            let bases = kp.runtime().machine_bases();
            if !is_pure_storing_ctor_to_bases(program, &c_ir, def.ty, bases) {
                return Err(KotlinRefusal::new(
                    "coroutine: lambda ctor has side effects",
                ));
            }
        }
        let Some(this_v) = shape::param(&c_ir, 0) else {
            continue;
        };
        for inst in &c_ir.insts {
            if let Op::InstancePut {
                obj, field, value, ..
            } = inst.op
            {
                if unwrap_cast(&c_ir, obj) == this_v
                    && program.symbols().field(field).class == def.ty
                    && c_ir.params.contains(&unwrap_cast(&c_ir, value))
                {
                    layout.capture_fields.insert(field);
                }
            }
        }
    }

    // 2. Inspect `create` method(s) (returning `Continuation` with trailing `Continuation` param)
    //    AND `invoke` method(s) (returning `Object` with trailing `Continuation` param, when R8
    //    inlined `create` directly into `invoke` as in `Function3`+ lambdas on mobywatel!).
    let cont_types: BTreeSet<TypeId> = kp
        .runtime()
        .types(RuntimeRole::Continuation)
        .into_iter()
        .collect();
    let obj_ty = program.object_type();
    let invoke_suspend_id = find_invoke_suspend(program, class);
    let create_methods: Vec<(MethodId, bool)> = def
        .methods
        .iter()
        .filter_map(|m| {
            if m.access.is_static()
                || m.access.is_abstract()
                || m.access.is_bridge()
                || m.code.is_none()
                || Some(m.id) == invoke_suspend_id
            {
                return None;
            }
            let (ps, ret) = shape::signature(program, m.id)?;
            if ps.is_empty() || !ps.last().is_some_and(|t| cont_types.contains(t)) {
                return None;
            }
            if cont_types.contains(&ret) {
                Some((m.id, false))
            } else if ret == obj_ty {
                Some((m.id, true))
            } else {
                None
            }
        })
        .collect();

    for (cm, is_inlined_invoke) in create_methods {
        let Some(c_ir) = lift(cm) else {
            return Err(KotlinRefusal::new("coroutine: cannot lift lambda create"));
        };
        // Skip merged-lambda `create`/`invoke` (which switches on `$r8$classId`); handled per-case.
        if c_ir
            .blocks
            .iter()
            .any(|b| matches!(b.term, Terminator::Switch { .. } | Terminator::If { .. }))
        {
            continue;
        }
        let Some(this_v) = shape::param(&c_ir, 0) else {
            continue;
        };
        if is_inlined_invoke && !shape::new_types(&c_ir).any(|t| t == def.ty) {
            continue;
        }
        // Last param of `create`/`invoke` is `completion`; params `1..len-1` are the lambda's
        // parameters.
        let param_count = c_ir.params.len().saturating_sub(2);
        let mut created_obj: Option<ValueId> = None;
        let mut unboxed_from_param: BTreeMap<ValueId, usize> = BTreeMap::new();
        for pi in 0..param_count {
            if let Some(&pv) = c_ir.params.get(1 + pi) {
                unboxed_from_param.insert(pv, pi);
            }
        }
        for blk in &c_ir.blocks {
            if !blk.catches.is_empty() {
                if is_inlined_invoke {
                    break;
                }
                return Err(KotlinRefusal::new(
                    "coroutine: create has exception handler",
                ));
            }
            for &ii in &blk.insts {
                let Some(inst) = c_ir.inst(ii) else { continue };
                match inst.op {
                    Op::Const { .. } => {}
                    Op::StaticGet { .. } if is_inlined_invoke => {}
                    Op::CheckCast { dst, obj, .. } => {
                        if let Some(&pi) = unboxed_from_param.get(&obj) {
                            unboxed_from_param.insert(dst, pi);
                        }
                    }
                    Op::NewInstance { dst, ty } if ty == def.ty => {
                        created_obj = Some(dst);
                    }
                    Op::InstanceGet { obj, field, .. }
                        if unwrap_cast(&c_ir, obj) == this_v
                            && program.symbols().field(field).class == def.ty =>
                    {
                        layout.capture_fields.insert(field);
                    }
                    Op::Invoke {
                        kind: InvokeKind::Direct,
                        target: InvokeTarget::Method(m),
                        args,
                        dst: None,
                        ..
                    } if shape::name(program, m) == "<init>" => {
                        let ops = c_ir.operands_of(args);
                        if ops.first().copied() != created_obj {
                            if is_inlined_invoke {
                                break;
                            }
                            return Err(KotlinRefusal::new(
                                "coroutine: create calls unexpected ctor",
                            ));
                        }
                    }
                    Op::Invoke {
                        target: InvokeTarget::Method(m),
                        args,
                        ..
                    } if is_inlined_invoke && Some(m) == invoke_suspend_id => {
                        let ops = c_ir.operands_of(args);
                        if ops.first().copied().map(|v| unwrap_cast(&c_ir, v)) != created_obj {
                            break;
                        }
                    }
                    // Unboxing a boxed `Object` parameter (e.g. `((Number) p1).intValue()`) or a
                    // Kotlin `@JvmInline value class` parameter (`((ValueClass) p1).unbox-impl()`,
                    // including R8-renamed `unbox-impl`) before storing into the parameter field.
                    Op::Invoke {
                        kind,
                        target: InvokeTarget::Method(m),
                        args,
                        dst: Some(dst),
                    } if kind != InvokeKind::Static
                        && (crate::pass::lambdas::fold::is_unbox_method(program, m).is_some()
                            || is_value_class_unbox(program, kp, m, lift)) =>
                    {
                        let ops = c_ir.operands_of(args);
                        if ops.len() == 1 {
                            if let Some(&pi) = ops.first().and_then(|v| unboxed_from_param.get(v)) {
                                unboxed_from_param.insert(dst, pi);
                            } else if !is_inlined_invoke {
                                return Err(KotlinRefusal::new(
                                    "coroutine: create does more than store",
                                ));
                            }
                        } else if !is_inlined_invoke {
                            return Err(KotlinRefusal::new(
                                "coroutine: create does more than store",
                            ));
                        }
                    }
                    Op::InstancePut {
                        obj, field, value, ..
                    } if Some(unwrap_cast(&c_ir, obj)) == created_obj
                        && program.symbols().field(field).class == def.ty =>
                    {
                        if let Some(&pi) = unboxed_from_param.get(&unwrap_cast(&c_ir, value)) {
                            if !layout.param_fields.iter().any(|(_, f)| *f == field) {
                                layout.param_fields.push((pi, field));
                            }
                        } else {
                            // Could be an R8-inlined capture store from `this.<cap>`.
                            let from_this_cap = matches!(
                                shape::def_op(&c_ir, unwrap_cast(&c_ir, value)),
                                Some(Op::InstanceGet { obj: g_obj, .. }) if unwrap_cast(&c_ir, *g_obj) == this_v
                            );
                            if from_this_cap {
                                layout.capture_fields.insert(field);
                            } else if !is_inlined_invoke {
                                return Err(KotlinRefusal::new(
                                    "coroutine: create does more than store",
                                ));
                            }
                        }
                    }
                    _ => {
                        if !is_inlined_invoke {
                            return Err(KotlinRefusal::new(
                                "coroutine: create does more than store",
                            ));
                        }
                    }
                }
            }
        }
    }
    layout.param_fields.sort_by_key(|(pi, _)| *pi);
    Ok(layout)
}

/// Checks whether `m` is provably a Kotlin `@JvmInline value class` `unbox-impl()` method (either
/// un-obfuscated `unbox-impl` on a program/library value class, or an R8-renamed 0-arg instance
/// method on a program value class whose body is solely `return this.<only_instance_field>`).
fn is_value_class_unbox(
    program: &Program<'_>,
    kp: &crate::plan::KotlinProgram,
    m: MethodId,
    lift: &dyn Fn(MethodId) -> Option<MethodIr>,
) -> bool {
    let Some((ps, ret_ty)) = shape::signature(program, m) else {
        return false;
    };
    if !ps.is_empty() {
        return false;
    }
    let mname = shape::name(program, m);
    if let Some((vc_def, vc_m)) = shape::method_def(program, m) {
        if vc_m.access.is_static()
            || vc_m.access.is_abstract()
            || (!vc_def.access.is_final() && !vc_m.access.is_final())
        {
            return false;
        }
        let is_value_cls = matches!(
            kp.metadata(vc_def.id).map(|meta| &meta.metadata),
            Some(crate::metadata::KotlinMetadata::Class(kc)) if kc.flags.is_value()
        );
        if !is_value_cls {
            return false;
        }
        // A value class has exactly one instance field whose type matches `ret_ty`.
        let mut only_field = None;
        for f in &vc_def.fields {
            if !f.is_static {
                if only_field.is_some() {
                    return false;
                }
                only_field = Some(f.id);
            }
        }
        let Some(uf) = only_field else {
            return false;
        };
        if program.symbols().field(uf).ty != ret_ty {
            return false;
        }
        // Inspect raw DEX code first for all program value-class methods (including `unbox-impl`)
        // to bound work to O(1) before lifting and verify the body is strictly `return this.<uf>`.
        let Some(code_off) = vc_m.code else {
            return false;
        };
        let Some(code) = program
            .get_dex(vc_def.dex)
            .and_then(|d| d.code(code_off).ok())
        else {
            return false;
        };
        if code.tries_size() != 0 || code.insns.len() / 2 > 8 {
            return false;
        }
        let Some(ir) = lift(m) else {
            return false;
        };
        let Some(this_v) = shape::param(&ir, 0) else {
            return false;
        };
        if ir.blocks.len() != 1 {
            return false;
        }
        let Some(blk) = ir.blocks.first() else {
            return false;
        };
        if !blk.catches.is_empty() || blk.insts.len() != 1 {
            return false;
        }
        let Some(&ii) = blk.insts.first() else {
            return false;
        };
        let Some(inst) = ir.inst(ii) else {
            return false;
        };
        matches!(
            (inst.op, blk.term),
            (
                Op::InstanceGet { dst, obj, field, .. },
                Terminator::Return(Some(rv))
            ) if obj == this_v && field == uf && rv == dst
        )
    } else if mname == "unbox-impl" {
        let cls_ty = program.symbols().method(m).class;
        matches!(
            kp.library().metadata(cls_ty).map(|meta| &meta.metadata),
            Some(crate::metadata::KotlinMetadata::Class(kc)) if kc.flags.is_value()
        )
    } else {
        false
    }
}

fn is_pure_storing_ctor_to_bases(
    program: &Program<'_>,
    ir: &MethodIr,
    class_ty: TypeId,
    bases: &BTreeSet<TypeId>,
) -> bool {
    if ir.blocks.len() != 1 {
        return false;
    }
    let Some(blk) = ir.blocks.first() else {
        return false;
    };
    if !blk.catches.is_empty() || !matches!(blk.term, Terminator::Return(None)) {
        return false;
    }
    let Some(this_val) = shape::param(ir, 0) else {
        return false;
    };
    let mut saw_super = false;
    for &ii in &blk.insts {
        let Some(inst) = ir.inst(ii) else {
            return false;
        };
        match inst.op {
            Op::Const { .. } | Op::CheckCast { .. } => {}
            Op::InstancePut {
                obj, field, value, ..
            } => {
                if unwrap_cast(ir, obj) != this_val
                    || program.symbols().field(field).class != class_ty
                {
                    return false;
                }
                if !ir.params.contains(&unwrap_cast(ir, value)) && const_i32(ir, value).is_none() {
                    return false;
                }
            }
            Op::Invoke {
                kind: InvokeKind::Direct,
                target: InvokeTarget::Method(m),
                args,
                dst: None,
                ..
            } if !saw_super && shape::name(program, m) == "<init>" => {
                let cls = program.symbols().method(m).class;
                let ops = ir.operands_of(args);
                if (cls == class_ty || bases.contains(&cls))
                    && ops.first().copied().map(|v| unwrap_cast(ir, v)) == Some(this_val)
                {
                    saw_super = true;
                } else {
                    return false;
                }
            }
            _ => return false,
        }
    }
    saw_super
}

fn invert_suspend_lambda(
    ir: &MethodIr,
    cx: &PlanCx<'_>,
    class: ClassId,
) -> Result<Option<(MethodIr, Inversion)>, KotlinRefusal> {
    let program = cx.program();
    let def = program
        .get_class_by_id(class)
        .ok_or_else(|| KotlinRefusal::new("coroutine: missing lambda class"))?;

    // Check `<clinit>`: suspend lambdas have no `<clinit>` (except possibly a singleton INSTANCE,
    // which is disallowed for suspend lambdas since each invocation has its own `label` state).
    if def
        .methods
        .iter()
        .any(|m| shape::name(program, m.id) == "<clinit>")
    {
        return Err(KotlinRefusal::new("coroutine: suspend lambda has <clinit>"));
    }

    // Check if this is an R8 horizontally-merged SuspendLambda (`$r8$classId` dispatch).
    if let Some(merged) = merged_machine_info(cx, class) {
        if matches!(merged.kind, MergedMachineKind::SuspendLambda { .. }) {
            return invert_merged_suspend_lambda(ir, cx, class, merged.id_field);
        }
    }

    // Verify all external creation sites pass `null` for completion (E5 for suspend lambdas).
    check_suspend_lambda_creation_sites(cx, class)?;

    let lift = |m: MethodId| cx.lift(m);
    let layout = analyze_suspend_lambda_fields(program, cx.kotlin(), class, &lift)?;
    if cx.exhausted() {
        return Err(KotlinRefusal::new("budget"));
    }

    let this_val = shape::param(ir, 0)
        .ok_or_else(|| KotlinRefusal::new("coroutine: invokeSuspend missing this"))?;
    let result_val = shape::param(ir, 1);

    let param_fields: BTreeSet<FieldId> = layout.param_fields.iter().map(|(_, f)| *f).collect();
    let mut allowed_readers: BTreeSet<MethodId> = BTreeSet::new();
    for m in &def.methods {
        allowed_readers.insert(m.id);
    }

    let mut ctx = MachineAnalyzeCtx {
        ir,
        cx,
        cont_class: class,
        cont_ty: def.ty,
        cont_val: this_val,
        result_val,
        result_field: None,
        expected_label_field: None,
        is_lambda: true,
        param_fields,
        capture_fields: layout.capture_fields,
        allowed_field_readers: allowed_readers,
    };

    let arm = analyze_machine_arm(&mut ctx, ir.entry, None)?;

    let mut deleted_edges = arm.deleted_edges;
    deleted_edges.sort_by_key(|(b, _)| *b);
    deleted_edges.dedup();

    let deleted_blocks = compute_unreachable_without(ir, ir.entry, &deleted_edges)?;
    if let Some(disp) = &arm.dispatch {
        verify_e2_dispatch_unreachable(disp, &deleted_blocks)?;
    }

    let mut del_map: BTreeMap<InstId, DeletedRole> = BTreeMap::new();
    for (ii, role) in arm.deleted_insts {
        if let Some(inst) = ir.inst(ii) {
            if !deleted_blocks.contains(&inst.block) {
                del_map.entry(ii).or_insert(role);
            }
        }
    }

    finalize_arm_checks(
        ir,
        cx,
        &ctx,
        &deleted_blocks,
        &deleted_edges,
        &arm.matched_points,
        &mut del_map,
    )?;

    let mut term_overrides: BTreeMap<BlockId, Terminator> = BTreeMap::new();
    if let Some(first_disp) = arm
        .dispatch
        .as_ref()
        .and_then(|d| d.chain_blocks.first().copied())
    {
        term_overrides.insert(first_disp, Terminator::Goto(arm.start_block));
    }
    for pt in &arm.matched_points {
        term_overrides.insert(pt.if_block, Terminator::Goto(pt.fallthrough));
    }

    let (new_ir, remap) = build_inverted_ir(
        ir,
        program,
        ir.entry,
        &BTreeSet::new(),
        &deleted_blocks,
        &del_map,
        &term_overrides,
        &BTreeMap::new(),
    )?;

    let inversion = Inversion {
        deleted_edges,
        deleted_blocks: deleted_blocks.into_iter().collect(),
        deleted_insts: del_map.into_iter().collect(),
        remap,
    };
    Ok(Some((new_ir, inversion)))
}

/// Inverts every case of an R8 horizontally-merged `SuspendLambda`'s `invokeSuspend` in one pass,
/// preserving the outer `switch (this.<id_field>)` so each arm holds its linearized body.
fn invert_merged_suspend_lambda(
    ir: &MethodIr,
    cx: &PlanCx<'_>,
    class: ClassId,
    id_field: FieldId,
) -> Result<Option<(MethodIr, Inversion)>, KotlinRefusal> {
    let program = cx.program();
    let def = program
        .get_class_by_id(class)
        .ok_or_else(|| KotlinRefusal::new("coroutine: missing merged lambda class"))?;
    let this_val = shape::param(ir, 0)
        .ok_or_else(|| KotlinRefusal::new("coroutine: invokeSuspend missing this"))?;
    let result_val = shape::param(ir, 1);

    // Find the outer switch on `this.<id_field>` in `ir.entry`.
    let entry_blk = ir
        .block(ir.entry)
        .ok_or_else(|| KotlinRefusal::new("coroutine: missing entry block"))?;
    let id_val = entry_blk
        .insts
        .iter()
        .find_map(|&ii| match ir.inst(ii)?.op {
            Op::InstanceGet {
                dst, obj, field, ..
            } if field == id_field && unwrap_cast(ir, obj) == this_val => Some(dst),
            _ => None,
        })
        .ok_or_else(|| KotlinRefusal::new("coroutine: merged lambda missing id read"))?;
    let outer_sw = extract_dispatch_switch(ir, ir.entry, id_val)
        .ok_or_else(|| KotlinRefusal::new("coroutine: merged lambda missing id switch"))?;

    // Collect capture/param fields conservatively from constructors & create.
    let lift = |m: MethodId| cx.lift(m);
    let mut capture_fields: BTreeSet<FieldId> = BTreeSet::new();
    capture_fields.insert(id_field);
    for m in &def.methods {
        if shape::name(program, m.id) != "<init>" || m.code.is_none() {
            continue;
        }
        if let Some(c_ir) = lift(m.id) {
            if let Some(c_this) = shape::param(&c_ir, 0) {
                for inst in &c_ir.insts {
                    if let Op::InstancePut {
                        obj, field, value, ..
                    } = inst.op
                    {
                        if unwrap_cast(&c_ir, obj) == c_this
                            && program.symbols().field(field).class == def.ty
                            && c_ir.params.contains(&unwrap_cast(&c_ir, value))
                        {
                            capture_fields.insert(field);
                        }
                    }
                }
            }
        }
    }
    let mut allowed_readers: BTreeSet<MethodId> = def.methods.iter().map(|m| m.id).collect();
    allowed_readers.insert(ir.method);

    // Collect every arm of `outer_sw` and analyze each independently.
    let mut all_deleted_edges: Vec<(BlockId, EdgeKind)> = Vec::new();
    let mut all_deleted_insts: Vec<(InstId, DeletedRole)> = Vec::new();
    let mut all_points: Vec<MatchedPoint> = Vec::new();
    let mut all_dispatches: Vec<DispatchSwitch> = Vec::new();
    let mut term_overrides: BTreeMap<BlockId, Terminator> = BTreeMap::new();

    let arm_starts: Vec<BlockId> = outer_sw.arms().into_iter().map(|(_, b)| b).collect();
    let mut other_arm_starts: BTreeSet<BlockId> = arm_starts.iter().copied().collect();

    for &arm_start in &arm_starts {
        other_arm_starts.remove(&arm_start);
        // Find any fields read in `arm_start` before the label dispatch (merged-case param fields).
        let mut arm_param_fields: BTreeSet<FieldId> = BTreeSet::new();
        if let Some(ab) = ir.block(arm_start) {
            for &ii in &ab.insts {
                if let Some(inst) = ir.inst(ii) {
                    if let Op::InstanceGet { obj, field, .. } = inst.op {
                        if unwrap_cast(ir, obj) == this_val
                            && program.symbols().field(field).class == def.ty
                            && !capture_fields.contains(&field)
                        {
                            arm_param_fields.insert(field);
                        }
                    }
                }
            }
        }
        let mut ctx = MachineAnalyzeCtx {
            ir,
            cx,
            cont_class: class,
            cont_ty: def.ty,
            cont_val: this_val,
            result_val,
            result_field: None,
            expected_label_field: None,
            is_lambda: true,
            param_fields: arm_param_fields,
            capture_fields: capture_fields.clone(),
            allowed_field_readers: allowed_readers.clone(),
        };
        let arm = analyze_machine_arm(&mut ctx, arm_start, Some(&other_arm_starts))?;
        other_arm_starts.insert(arm_start);

        all_deleted_edges.extend(arm.deleted_edges);
        all_deleted_insts.extend(arm.deleted_insts);
        if let Some(disp) = arm.dispatch {
            if let Some(&first_disp) = disp.chain_blocks.first() {
                term_overrides.insert(first_disp, Terminator::Goto(arm.start_block));
            }
            all_dispatches.push(disp);
        }
        for pt in &arm.matched_points {
            term_overrides.insert(pt.if_block, Terminator::Goto(pt.fallthrough));
        }
        all_points.extend(arm.matched_points);
    }

    all_deleted_edges.sort_by_key(|(b, _)| *b);
    all_deleted_edges.dedup();
    let deleted_blocks = compute_unreachable_without(ir, ir.entry, &all_deleted_edges)?;
    for disp in &all_dispatches {
        verify_e2_dispatch_unreachable(disp, &deleted_blocks)?;
    }

    let mut del_map: BTreeMap<InstId, DeletedRole> = BTreeMap::new();
    for (ii, role) in all_deleted_insts {
        if let Some(inst) = ir.inst(ii) {
            if !deleted_blocks.contains(&inst.block) {
                del_map.entry(ii).or_insert(role);
            }
        }
    }

    // Shared check context across the whole merged `invokeSuspend`.
    let shared_ctx = MachineAnalyzeCtx {
        ir,
        cx,
        cont_class: class,
        cont_ty: def.ty,
        cont_val: this_val,
        result_val,
        result_field: None,
        expected_label_field: None,
        is_lambda: true,
        param_fields: BTreeSet::new(),
        capture_fields,
        allowed_field_readers: allowed_readers,
    };
    finalize_arm_checks(
        ir,
        cx,
        &shared_ctx,
        &deleted_blocks,
        &all_deleted_edges,
        &all_points,
        &mut del_map,
    )?;

    let (new_ir, remap) = build_inverted_ir(
        ir,
        program,
        ir.entry,
        &BTreeSet::new(),
        &deleted_blocks,
        &del_map,
        &term_overrides,
        &BTreeMap::new(),
    )?;

    let inversion = Inversion {
        deleted_edges: all_deleted_edges,
        deleted_blocks: deleted_blocks.into_iter().collect(),
        deleted_insts: del_map.into_iter().collect(),
        remap,
    };
    Ok(Some((new_ir, inversion)))
}

/// Whether type `t` equals `target` or is an array whose element type is `target`.
fn type_mentions_class(program: &Program<'_>, t: TypeId, target: TypeId) -> bool {
    if t == target {
        return true;
    }
    let s = program.symbols();
    let d = s.type_desc(t);
    d.starts_with('[') && d.trim_start_matches('[') == s.type_desc(target)
}

/// Whether method `m`'s parameter list or return type mentions `class_ty`.
fn method_sig_mentions_class(program: &Program<'_>, m: MethodId, class_ty: TypeId) -> bool {
    let s = program.symbols();
    let proto = s.proto(s.method(m).proto);
    type_mentions_class(program, proto.ret, class_ty)
        || proto
            .params
            .iter()
            .any(|&p| type_mentions_class(program, p, class_ty))
}

/// Whether `ir` references `class_ty` or any of its methods/fields/types.
fn ir_names_class(ir: &MethodIr, program: &Program<'_>, class_ty: TypeId) -> bool {
    let s = program.symbols();
    ir.insts.iter().any(|i| match &i.op {
        Op::Invoke {
            target: InvokeTarget::Method(m) | InvokeTarget::Polymorphic { method: m, .. },
            ..
        } => s.method(*m).class == class_ty || method_sig_mentions_class(program, *m, class_ty),
        Op::Invoke {
            target: InvokeTarget::CallSite(_),
            ..
        }
        | Op::Const {
            value: ConstValue::MethodHandle(_) | ConstValue::MethodType(_),
            ..
        } => true,
        Op::InstanceGet { field: f, .. }
        | Op::InstancePut { field: f, .. }
        | Op::StaticPut { field: f, .. }
        | Op::StaticGet {
            field: FieldTarget::Field(f),
            ..
        } => {
            s.field(*f).class == class_ty || type_mentions_class(program, s.field(*f).ty, class_ty)
        }
        Op::NewInstance { ty, .. }
        | Op::CheckCast { ty, .. }
        | Op::InstanceOf { ty, .. }
        | Op::NewArray { ty, .. }
        | Op::FilledNewArray { ty, .. }
        | Op::Const {
            value: ConstValue::Class(ty),
            ..
        } => type_mentions_class(program, *ty, class_ty),
        _ => false,
    })
}

/// If `ir` is a 1-block pure static forwarding accessor `class_ty.self_id(p0..pn) ->
/// class_ty.target(p0..pn)` (the d8/R8 bridge accessor `M` forwarding to a `private static`
/// nested-lambda body `O` on the same suspend-lambda class), returns `Some(target)`.
fn static_forward_target(
    ir: &MethodIr,
    program: &Program<'_>,
    class_ty: TypeId,
    self_id: MethodId,
) -> Option<MethodId> {
    if ir.blocks.len() != 1 {
        return None;
    }
    let blk = ir.blocks.first()?;
    if !blk.catches.is_empty() {
        return None;
    }
    let mut found: Option<(MethodId, Option<ValueId>)> = None;
    for &ii in &blk.insts {
        let inst = ir.inst(ii)?;
        match inst.op {
            Op::CheckCast { .. } => {}
            Op::Invoke {
                kind: InvokeKind::Static,
                target: InvokeTarget::Method(m),
                args,
                dst,
                ..
            } if found.is_none() => {
                if m == self_id || program.symbols().method(m).class != class_ty {
                    return None;
                }
                let ops = ir.operands_of(args);
                if ops.len() != ir.params.len() {
                    return None;
                }
                if !ops
                    .iter()
                    .zip(&ir.params)
                    .all(|(&a, &p)| unwrap_cast(ir, a) == p)
                {
                    return None;
                }
                found = Some((m, dst));
            }
            _ => return None,
        }
    }
    let (target, dst) = found?;
    match (blk.term, dst) {
        (Terminator::Return(None), None) => Some(target),
        (Terminator::Return(Some(v)), Some(d)) if unwrap_cast(ir, v) == d => Some(target),
        _ => None,
    }
}

/// Whether the outside call from `site` of the static method `member` of suspend-lambda class
/// `def` is a nested lambda's call of its own body: kotlinc 2.x compiles a lambda inside the
/// suspend lambda's body with `invokedynamic`, so its body is a static method of the
/// suspend-lambda class (`invokeSuspend$lambda$0`, R8-renamed) — either called directly or
/// through a 1-call `public static synthetic` forwarding accessor `M -> O` generated by d8/R8 —
/// and d8 desugars the `invokedynamic` into a synthetic lambda class whose one method calls it.
/// The member is a part of the suspend lambda (`docs/KOTLIN.md` §4.2 E5) when:
///
/// - `member` is static and synthetic, is no constructor, and its signature does not mention
///   `def.ty`;
/// - either `member`'s IR does not name `def.ty` at all, OR `member` is a pure 1-call static
///   forwarding accessor to a private/synthetic static non-constructor method `O` of `def`
///   whose only caller is `member`, whose signature does not mention `def.ty`, and whose IR
///   does not name `def.ty`;
/// - `site`'s class `S` is a d8 lambda class (`lambda.d8`, KOTLIN §6.3) in the suspend lambda's
///   unit, other than the suspend-lambda class;
/// - every reference to `S` and its members outside `S` lies in a method of `def`, so `S`
///   belongs exclusively to the suspend lambda and `SUSPEND_LAMBDA` inlines `O` (or `member`)
///   before hiding `def`.
fn is_nested_lambda_body(
    cx: &PlanCx<'_>,
    def: &dexrs_model::ClassDef,
    own_methods: &BTreeSet<MethodId>,
    member: MethodId,
    site: MethodId,
) -> bool {
    let program = cx.program();
    let Some((_, md_idx)) = program.method_def(member) else {
        return false;
    };
    let Some(md) = def.methods.get(md_idx).filter(|m| m.id == member) else {
        return false;
    };
    let mname = shape::name(program, member);
    let is_lambda_helper = md.access.is_synthetic() || mname.starts_with("$r8$lambda$");
    if !md.access.is_static()
        || !is_lambda_helper
        || matches!(mname, "<init>" | "<clinit>")
        || method_sig_mentions_class(program, member, def.ty)
    {
        return false;
    }
    let Some(body) = cx.lift(member) else {
        return false;
    };
    if ir_names_class(&body, program, def.ty) {
        let Some(target) = static_forward_target(&body, program, def.ty, member) else {
            return false;
        };
        let Some((_, t_idx)) = program.method_def(target) else {
            return false;
        };
        let Some(t_md) = def.methods.get(t_idx).filter(|m| m.id == target) else {
            return false;
        };
        if !t_md.access.is_static()
            || matches!(shape::name(program, target), "<init>" | "<clinit>")
            || (!t_md.access.is_private()
                && !t_md.access.is_synthetic()
                && (t_md.access.is_public() || t_md.access.is_protected()))
            || method_sig_mentions_class(program, target, def.ty)
        {
            return false;
        }
        let target_xrefs = program.xrefs_to_method(target);
        if target_xrefs.is_empty() || !target_xrefs.iter().all(|xr| xr.method == member) {
            return false;
        }
        let Some(t_body) = cx.lift(target) else {
            return false;
        };
        if ir_names_class(&t_body, program, def.ty) {
            return false;
        }
    }
    let s_ty = program.symbols().method(site).class;
    let Some(s_cid) = program.class_id(s_ty) else {
        return false;
    };
    if s_ty == def.ty
        || !cx.kotlin().facts().d8_lambdas().contains(&s_cid)
        || cx.unit_of(s_cid).is_none()
        || cx.unit_of(s_cid) != cx.unit_of(def.id)
    {
        return false;
    }
    let Some(s_def) = program.get_class_by_id(s_cid) else {
        return false;
    };
    let s_methods: BTreeSet<MethodId> = s_def.methods.iter().map(|m| m.id).collect();
    if !s_methods.contains(&site) {
        return false;
    }
    let mut created = false;
    for xr in program.xrefs_to_type(s_ty) {
        if s_methods.contains(&xr.method) {
            continue;
        }
        if !own_methods.contains(&xr.method) {
            return false;
        }
        created = true;
    }
    // Its members, too, are named only by the suspend lambda (its creation's constructor).
    for m in &s_def.methods {
        for xr in program.xrefs_to_method(m.id) {
            if !s_methods.contains(&xr.method) && !own_methods.contains(&xr.method) {
                return false;
            }
        }
    }
    for f in &s_def.fields {
        for xr in program.xrefs_to_field(f.id) {
            if !s_methods.contains(&xr.method) && !own_methods.contains(&xr.method) {
                return false;
            }
        }
    }
    created
}

/// Checks E5 for a non-merged suspend lambda: external references must only be creation sites
/// inside the same unit passing `null` for the completion argument.
fn check_suspend_lambda_creation_sites(
    cx: &PlanCx<'_>,
    class: ClassId,
) -> Result<(), KotlinRefusal> {
    let program = cx.program();
    let def = program
        .get_class_by_id(class)
        .ok_or_else(|| KotlinRefusal::new("coroutine: missing lambda class"))?;
    let own_methods: BTreeSet<MethodId> = def.methods.iter().map(|m| m.id).collect();
    let own_unit = cx.unit_of(class);

    // Collect external methods referencing `def.ty`.
    let mut ext_methods: BTreeSet<MethodId> = BTreeSet::new();
    for site in program.xrefs_to_type(def.ty) {
        if !own_methods.contains(&site.method) {
            ext_methods.insert(site.method);
        }
    }
    if ext_methods.is_empty() {
        return Err(KotlinRefusal::new(
            "coroutine: suspend lambda has no creation site",
        ));
    }
    if ext_methods.len() > 1 {
        return Err(KotlinRefusal::new(
            "coroutine: suspend lambda created in multiple methods",
        ));
    }
    for &em in &ext_methods {
        if own_unit.is_some() && cx.unit_of_method(em) != own_unit {
            return Err(KotlinRefusal::new(
                "coroutine: suspend lambda created outside its unit",
            ));
        }
        // Check that `em` creates `def.ty` at most once and passes `null` for completion.
        let Some(e_ir) = cx.lift(em) else {
            return Err(KotlinRefusal::new(if cx.exhausted() {
                "budget"
            } else {
                "coroutine: cannot lift lambda creator"
            }));
        };
        let mut creations = 0usize;
        let bases = cx.kotlin().runtime().machine_bases();
        for inst in &e_ir.insts {
            if let Op::NewInstance { dst, ty } = inst.op {
                if ty == def.ty {
                    creations += 1;
                    // Find its `<init>` call (either `def.ty.<init>` or `base.<init>` when R8
                    // removed `def.ty`'s constructor) and verify the actual completion argument
                    // passed to `super(arity, completion)` is `null` (`0` or a phi containing `0`).
                    let cont_types: BTreeSet<TypeId> = cx
                        .kotlin()
                        .runtime()
                        .types(RuntimeRole::Continuation)
                        .into_iter()
                        .collect();
                    let init_ok = e_ir.insts.iter().any(|ci| {
                        let Op::Invoke {
                            kind: InvokeKind::Direct,
                            target: InvokeTarget::Method(cm),
                            args,
                            ..
                        } = ci.op
                        else {
                            return false;
                        };
                        let cls = program.symbols().method(cm).class;
                        if shape::name(program, cm) != "<init>"
                            || (cls != def.ty && !bases.contains(&cls))
                        {
                            return false;
                        }
                        let ops = e_ir.operands_of(args);
                        if ops.first().copied() != Some(dst) {
                            return false;
                        }
                        let arg_is_null = |a: ValueId| -> bool {
                            const_i32(&e_ir, a) == Some(0)
                                || matches!(
                                    def_op_any(&e_ir, a),
                                    Some(Op::Phi { args: pargs, .. })
                                        if e_ir
                                            .operands_of(*pargs)
                                            .iter()
                                            .any(|&pv| const_i32(&e_ir, pv) == Some(0))
                                )
                        };
                        match ctor_completion_arg_index(cx, cm, cls == def.ty, bases, &cont_types) {
                            CtorCompletion::AlwaysNull => true,
                            CtorCompletion::Arg(idx) => {
                                ops.get(idx).is_some_and(|&a| arg_is_null(a))
                            }
                            CtorCompletion::Unknown => false,
                        }
                    });
                    if !init_ok {
                        return Err(KotlinRefusal::new(
                            "coroutine: suspend lambda created with non-null completion",
                        ));
                    }
                }
            }
        }
        if creations != 1 {
            return Err(KotlinRefusal::new(
                "coroutine: suspend lambda created in more than one place",
            ));
        }
    }
    // The fold hides the class: no member of it may be named outside it (other than the one
    // creation's constructor call), and the body it copies into the literal may not name the
    // class's static members (R8 outlines nested lambda bodies into static methods of the
    // lambda class), which would print as `C.m(..)` of the hidden class.
    let invoke_suspend = find_invoke_suspend(program, class);
    for md in &def.methods {
        let is_ctor = shape::name(program, md.id) == "<init>";
        for site in program.xrefs_to_method(md.id) {
            let from_own = own_methods.contains(&site.method);
            if !from_own
                && md.access.is_static()
                && is_nested_lambda_body(cx, def, &own_methods, md.id, site.method)
            {
                continue;
            }
            if !(from_own || (is_ctor && ext_methods.contains(&site.method))) {
                return Err(KotlinRefusal::new(
                    "coroutine: suspend lambda member used outside it",
                ));
            }
            if from_own && md.access.is_static() && Some(site.method) == invoke_suspend {
                return Err(KotlinRefusal::new(
                    "coroutine: suspend lambda body calls its own static method",
                ));
            }
        }
    }
    for fd in &def.fields {
        for site in program.xrefs_to_field(fd.id) {
            let from_own = own_methods.contains(&site.method);
            if !from_own || (fd.access.is_static() && Some(site.method) == invoke_suspend) {
                return Err(KotlinRefusal::new(
                    "coroutine: suspend lambda field used outside it",
                ));
            }
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Shared state-machine arm analyzer
// ---------------------------------------------------------------------------

struct MachineAnalyzeCtx<'a> {
    ir: &'a MethodIr,
    cx: &'a PlanCx<'a>,
    cont_class: ClassId,
    cont_ty: TypeId,
    cont_val: ValueId,
    result_val: Option<ValueId>,
    result_field: Option<FieldId>,
    expected_label_field: Option<FieldId>,
    is_lambda: bool,
    param_fields: BTreeSet<FieldId>,
    capture_fields: BTreeSet<FieldId>,
    allowed_field_readers: BTreeSet<MethodId>,
}

#[derive(Clone, Debug)]
struct MatchedPoint {
    if_block: BlockId,
    fallthrough: BlockId,
    call_inst: InstId,
}

struct AnalyzedArm {
    dispatch: Option<DispatchSwitch>,
    start_block: BlockId,
    deleted_edges: Vec<(BlockId, EdgeKind)>,
    deleted_insts: Vec<(InstId, DeletedRole)>,
    matched_points: Vec<MatchedPoint>,
}

/// Fallback for R8 0-suspension-point `SuspendLambda` arms where R8 dead-code-eliminated the
/// `label` field and `if (label != 0) throw RBI` dispatch completely, leaving `throwOnFailure(p1)`
/// (and optional dead `COROUTINE_SUSPENDED` load) followed by a pure non-suspending body.
fn analyze_labelless_zero_point_lambda_arm(
    ctx: &MachineAnalyzeCtx<'_>,
    dispatch_entry: BlockId,
    stop_blocks: Option<&BTreeSet<BlockId>>,
    deleted_insts: Vec<(InstId, DeletedRole)>,
) -> Result<AnalyzedArm, KotlinRefusal> {
    let ir = ctx.ir;
    let program = ctx.cx.program();
    let runtime = ctx.cx.kotlin().runtime();

    let has_tof = deleted_insts
        .iter()
        .any(|(_, role)| *role == DeletedRole::ThrowOnFailure);
    if !has_tof {
        return Err(KotlinRefusal::new("coroutine: no dispatch label read"));
    }

    let _entry_blk = ir
        .block(dispatch_entry)
        .ok_or_else(|| KotlinRefusal::new("coroutine: missing dispatch block"))?;

    // Walk reachable blocks of this arm and verify there are NO suspension exit tests, NO
    // writes to fields of `ctx.cont_ty`, and NO unexpected reads of non-param/non-capture fields
    // of `ctx.cont_ty` (e.g. sunken `this.label` or spill reads in successor blocks).
    let mut visited: BTreeSet<BlockId> = BTreeSet::new();
    let mut queue: VecDeque<BlockId> = VecDeque::new();
    queue.push_back(dispatch_entry);
    let mut steps = 0usize;
    while let Some(b) = queue.pop_front() {
        steps += 1;
        if steps > MAX_CFG_STEPS {
            return Err(KotlinRefusal::new("budget"));
        }
        if (b != dispatch_entry && stop_blocks.is_some_and(|s| s.contains(&b)))
            || !visited.insert(b)
        {
            continue;
        }
        let Some(blk) = ir.block(b) else { continue };
        if let Terminator::If {
            cond: Cond::Eq | Cond::Ne,
            lhs,
            rhs: Some(rhs),
            ..
        } = blk.term
        {
            if is_sentinel_val(ir, lhs, program, runtime)
                || is_sentinel_val(ir, rhs, program, runtime)
            {
                return Err(KotlinRefusal::new("coroutine: no dispatch label read"));
            }
        }
        for &ii in &blk.insts {
            let Some(inst) = ir.inst(ii) else { continue };
            match inst.op {
                Op::InstancePut { obj, field, .. }
                    if is_val_alias(ir, obj, ctx.cont_val)
                        && program.symbols().field(field).class == ctx.cont_ty =>
                {
                    return Err(KotlinRefusal::new("coroutine: no dispatch label read"));
                }
                Op::InstanceGet { obj, field, .. }
                    if is_val_alias(ir, obj, ctx.cont_val)
                        && program.symbols().field(field).class == ctx.cont_ty
                        && !ctx.param_fields.contains(&field)
                        && !ctx.capture_fields.contains(&field) =>
                {
                    return Err(KotlinRefusal::new(
                        "coroutine: unexpected pre-dispatch field read",
                    ));
                }
                _ => {}
            }
        }
        for succ in &blk.succs {
            if !stop_blocks.is_some_and(|s| s.contains(&succ.block)) {
                queue.push_back(succ.block);
            }
        }
    }

    Ok(AnalyzedArm {
        dispatch: None,
        start_block: dispatch_entry,
        deleted_edges: Vec::new(),
        deleted_insts,
        matched_points: Vec::new(),
    })
}

fn analyze_machine_arm(
    ctx: &mut MachineAnalyzeCtx<'_>,
    dispatch_entry: BlockId,
    stop_blocks: Option<&BTreeSet<BlockId>>,
) -> Result<AnalyzedArm, KotlinRefusal> {
    let ir = ctx.ir;
    let program = ctx.cx.program();
    let kp = ctx.cx.kotlin();
    let runtime = kp.runtime();

    let mut deleted_insts: Vec<(InstId, DeletedRole)> = Vec::new();

    // 1. Scan `dispatch_entry` for `label` read and optional hoisted `throwOnFailure($result)`.
    let entry_blk = ir
        .block(dispatch_entry)
        .ok_or_else(|| KotlinRefusal::new("coroutine: missing dispatch block"))?;

    let mut label_candidate: Option<(InstId, ValueId, FieldId)> = None;
    // Note: if `expected_label_field` is None (suspend lambda), find the field of `cont_ty` read
    // in `dispatch_entry` that feeds a valid dispatch switch whose default throws RBI!
    for &ii in &entry_blk.insts {
        let Some(inst) = ir.inst(ii) else { continue };
        match inst.op {
            Op::InstanceGet {
                dst, obj, field, ..
            } if unwrap_cast(ir, obj) == ctx.cont_val
                && program.symbols().field(field).class == ctx.cont_ty =>
            {
                if let Some(want) = ctx.expected_label_field {
                    if field == want {
                        label_candidate = Some((ii, dst, field));
                    }
                } else if is_label_or_id_field_type(program, field)
                    && !ctx.capture_fields.contains(&field)
                {
                    if let Some(sw) = extract_dispatch_switch(ir, dispatch_entry, dst) {
                        if is_rbi_default_block(ir, sw.default, program, kp.facts()) {
                            label_candidate = Some((ii, dst, field));
                        }
                    }
                }
            }
            Op::Invoke { .. } => {
                if let Some(arg) = throw_on_failure_arg(ir, inst, program, runtime) {
                    if ctx.result_val.is_some_and(|rv| unwrap_cast(ir, arg) == rv) {
                        deleted_insts.push((ii, DeletedRole::ThrowOnFailure));
                    }
                }
            }
            _ => {}
        }
    }

    let Some((label_read_ii, label_val, label_field)) = label_candidate else {
        if ctx.is_lambda {
            return analyze_labelless_zero_point_lambda_arm(
                ctx,
                dispatch_entry,
                stop_blocks,
                deleted_insts,
            );
        }
        return Err(KotlinRefusal::new("coroutine: no dispatch label read"));
    };
    ctx.expected_label_field = Some(label_field);
    // Remove `label_field` from `param_fields` in case merged-lambda pre-scan included it.
    ctx.param_fields.remove(&label_field);
    deleted_insts.push((label_read_ii, DeletedRole::LabelRead));

    let dispatch = extract_dispatch_switch(ir, dispatch_entry, label_val)
        .ok_or_else(|| KotlinRefusal::new("coroutine: no dispatch switch"))?;

    if !is_rbi_default_block(ir, dispatch.default, program, kp.facts()) {
        return Err(KotlinRefusal::new(
            "coroutine: dispatch default not RBI throw",
        ));
    }

    let Some(&start_block) = dispatch.cases.get(&0) else {
        return Err(KotlinRefusal::new("coroutine: dispatch missing case 0"));
    };
    // Refuse if any non-zero key targets `start_block`.
    if dispatch
        .cases
        .iter()
        .any(|(&k, &t)| k != 0 && t == start_block)
    {
        return Err(KotlinRefusal::new("coroutine: dispatch key targets start"));
    }

    // Verify pre-dispatch instructions in a suspend lambda only read param/capture/label fields,
    // load sentinel, or check `throwOnFailure`.
    if ctx.is_lambda {
        for &ii in &entry_blk.insts {
            let Some(inst) = ir.inst(ii) else { continue };
            match inst.op {
                Op::InstanceGet { obj, field, .. }
                    if unwrap_cast(ir, obj) == ctx.cont_val
                        && program.symbols().field(field).class == ctx.cont_ty
                        && field != label_field
                        && !ctx.param_fields.contains(&field)
                        && !ctx.capture_fields.contains(&field) =>
                {
                    return Err(KotlinRefusal::new(
                        "coroutine: unexpected pre-dispatch field read",
                    ));
                }
                _ => {}
            }
        }
    }

    let mut deleted_edges = dispatch.deleted_edges_keeping(0);

    // 2. Collect non-0 dispatch targets & default as stop boundaries for `start_region`.
    let mut stop_set: BTreeSet<BlockId> = dispatch
        .cases
        .iter()
        .filter(|&(&k, _)| k != 0)
        .map(|(_, &b)| b)
        .collect();
    stop_set.insert(dispatch.default);
    if let Some(extra) = stop_blocks {
        stop_set.extend(extra.iter().copied());
    }

    // 3. Walk `start_region` from `start_block` (without entering `stop_set` or crossing exit
    //    edges) to find all suspension points and verify E1 + E6!
    let mut start_region: BTreeSet<BlockId> = BTreeSet::new();
    let mut queue: VecDeque<BlockId> = VecDeque::new();
    let mut matched_points: Vec<MatchedPoint> = Vec::new();
    let mut seen_exit_blocks: BTreeSet<BlockId> = BTreeSet::new();
    queue.push_back(start_block);

    let mut steps = 0usize;
    while let Some(b) = queue.pop_front() {
        steps += 1;
        if steps > MAX_CFG_STEPS {
            return Err(KotlinRefusal::new("budget"));
        }
        if stop_set.contains(&b) || !start_region.insert(b) {
            continue;
        }
        let Some(blk) = ir.block(b) else { continue };

        // Check if `blk.term` compares a value against `COROUTINE_SUSPENDED`.
        if let Terminator::If {
            cond: cond @ (Cond::Eq | Cond::Ne),
            lhs,
            rhs: Some(rhs),
            then_,
            else_,
        } = blk.term
        {
            let lhs_s = is_sentinel_val(ir, lhs, program, runtime);
            let rhs_s = is_sentinel_val(ir, rhs, program, runtime);
            if lhs_s ^ rhs_s {
                let (r_val, s_val) = if rhs_s { (lhs, rhs) } else { (rhs, lhs) };
                let (eq_t, eq_edge, ne_t) = if cond == Cond::Eq {
                    (then_, EdgeKind::IfTrue, else_)
                } else {
                    (else_, EdgeKind::IfFalse, then_)
                };

                // Is this `if (r == S) probeCoroutineSuspended(K)` (from `suspendCoroutine` or
                // `suspendCancellableCoroutine`)?
                if is_probe_branch(ir, blk, eq_t, ne_t, ctx.cont_val, runtime, true) {
                    // Traverse both sides; the actual exit test follows right after `ne_t`.
                    for succ in &blk.succs {
                        if !stop_set.contains(&succ.block) {
                            queue.push_back(succ.block);
                        }
                    }
                    continue;
                }

                // Otherwise it MUST be a suspension point exit test (E1)!
                if !is_sentinel_exit_branch(ir, eq_t, r_val, s_val, program, runtime) {
                    return Err(KotlinRefusal::new(
                        "coroutine: unrecognised sentinel comparison",
                    ));
                }

                // Identify the producer `X_j` of `r_val` and check E6!
                let lambda_class = ctx.is_lambda.then_some(ctx.cont_ty);
                let (call_inst, _is_sc) =
                    verify_suspension_producer(ir, ctx.cx, r_val, ctx.cont_val, lambda_class)?;

                if seen_exit_blocks.insert(b) {
                    deleted_edges.push((b, eq_edge));
                    matched_points.push(MatchedPoint {
                        if_block: b,
                        fallthrough: ne_t,
                        call_inst,
                    });
                }

                // Only follow `ne_t` (NOT `eq_t`, which is the deleted exit edge) and catches!
                if !stop_set.contains(&ne_t) {
                    queue.push_back(ne_t);
                }
                for c in &blk.catches {
                    if !stop_set.contains(&c.handler) {
                        queue.push_back(c.handler);
                    }
                }
                continue;
            }
        }

        for succ in &blk.succs {
            if !stop_set.contains(&succ.block) {
                queue.push_back(succ.block);
            }
        }
    }

    // Named suspend functions must have at least 1 suspension point; suspend lambdas may have 0.
    if !ctx.is_lambda && matched_points.is_empty() {
        return Err(KotlinRefusal::new(
            "coroutine: named machine has no suspension points",
        ));
    }

    // 4. Scan `start_region` for deletable instructions (E3):
    //    - `K.label = k` (`LabelStore`)
    //    - `K.<spill> = v` (`SpillStore`) + `nullOutSpilledVariable` (`NullOutSpill`)
    //    - suspend-lambda `this.<param_field> = <pre_dispatch_val>` (`ParamFieldStore`)
    //    - state-0 `throwOnFailure($result)` (`ThrowOnFailure`)
    let mut null_out_candidates: Vec<(InstId, Option<ValueId>)> = Vec::new();
    for &b in &start_region {
        let Some(blk) = ir.block(b) else { continue };
        for &ii in &blk.insts {
            let Some(inst) = ir.inst(ii) else { continue };
            match inst.op {
                Op::InstancePut {
                    obj, field, value, ..
                } if is_val_alias(ir, obj, ctx.cont_val)
                    && program.symbols().field(field).class == ctx.cont_ty =>
                {
                    if field == label_field {
                        // Label store `K.label = k` (must be a constant).
                        if const_i32(ir, value).is_none() {
                            return Err(KotlinRefusal::new("coroutine: non-constant label store"));
                        }
                        deleted_insts.push((ii, DeletedRole::LabelStore));
                    } else if ctx.is_lambda && ctx.param_fields.contains(&field) {
                        // KOTLIN §4.2: kotlinc spills a live parameter back into its own field
                        // (including post-dispatch `CheckCast` / loop-phi self-spills), clears a
                        // dead parameter slot via `nullOutSpilledVariable` / `null`, or reuses a
                        // dead parameter field as a spill slot after the parameter's last read.
                        // Record tentatively as `ParamFieldStore`; `finalize_arm_checks` proves
                        // exactness (no non-self-spill write can reach any remaining read of
                        // `field` in the remaining CFG, and no other method reads `field`).
                        let null_out_def =
                            ir.value(value).and_then(|v| v.def.inst()).filter(|&d| {
                                ir.inst(d).is_some_and(|di| {
                                    null_out_spill_call(ir, di, program, runtime).is_some()
                                })
                            });
                        deleted_insts.push((ii, DeletedRole::ParamFieldStore));
                        if let Some(def_ii) = null_out_def {
                            null_out_candidates.push((def_ii, Some(value)));
                        }
                    } else if ctx.capture_fields.contains(&field) {
                        return Err(KotlinRefusal::new(
                            "coroutine: suspend lambda modifies capture field",
                        ));
                    } else if Some(field) == ctx.result_field {
                        return Err(KotlinRefusal::new(
                            "coroutine: unexpected write to result field",
                        ));
                    } else {
                        deleted_insts.push((ii, DeletedRole::SpillStore));
                        // If stored value comes from `nullOutSpilledVariable`, mark it too.
                        if let Some(def_ii) = ir.value(value).and_then(|v| v.def.inst()) {
                            if let Some(def_inst) = ir.inst(def_ii) {
                                if null_out_spill_call(ir, def_inst, program, runtime).is_some() {
                                    null_out_candidates.push((def_ii, Some(value)));
                                }
                            }
                        }
                    }
                }
                Op::Invoke { .. } => {
                    if let Some(arg) = throw_on_failure_arg(ir, inst, program, runtime) {
                        if ctx.result_val.is_some_and(|rv| unwrap_cast(ir, arg) == rv) {
                            deleted_insts.push((ii, DeletedRole::ThrowOnFailure));
                        }
                    }
                }
                _ => {}
            }
        }
    }

    for (null_ii, _) in null_out_candidates {
        deleted_insts.push((null_ii, DeletedRole::NullOutSpill));
    }

    Ok(AnalyzedArm {
        dispatch: Some(dispatch),
        start_block,
        deleted_edges,
        deleted_insts,
        matched_points,
    })
}

/// Checks if `eq_t` is `DebugProbesKt.probeCoroutineSuspended(cont_val)` flowing straight into
/// `ne_t`. Inside a state machine (`allow_catches = true`), `eq_t` must carry the exact same
/// catch handlers as `test_blk` (`k4-builders-design.md` §2 & Amendment 1); in a machine-less
/// function (`allow_catches = false`), both must have empty catch handlers.
fn is_probe_branch(
    ir: &MethodIr,
    test_blk: &dexrs_ir::Block,
    eq_t: BlockId,
    ne_t: BlockId,
    cont_val: ValueId,
    runtime: &RuntimeMap,
    allow_catches: bool,
) -> bool {
    if runtime.probe_coroutine_suspended().is_none() {
        return false;
    }
    let Some(blk) = ir.block(eq_t) else {
        return false;
    };
    if allow_catches {
        if blk.catches != test_blk.catches {
            return false;
        }
    } else if !test_blk.catches.is_empty() || !blk.catches.is_empty() {
        return false;
    }
    let Terminator::Goto(next) = blk.term else {
        return false;
    };
    if follow_empty_gotos(ir, next) != follow_empty_gotos(ir, ne_t) {
        return false;
    }
    let mut saw_probe = false;
    for &ii in &blk.insts {
        let Some(inst) = ir.inst(ii) else {
            return false;
        };
        match inst.op {
            Op::Const { .. } | Op::CheckCast { .. } => {}
            Op::Invoke {
                kind: InvokeKind::Static,
                target: InvokeTarget::Method(m),
                args,
                ..
            } if runtime.is_probe_coroutine_suspended(m) => {
                let ops = ir.operands_of(args);
                if ops.first().is_some_and(|&a| is_val_alias(ir, a, cont_val)) {
                    saw_probe = true;
                } else {
                    return false;
                }
            }
            _ => return false,
        }
    }
    saw_probe
}

/// Verifies that `start` reaches `Return(Some(v))` where `v` is `s_val`, `r_val`, or another
/// sentinel load, passing only through blocks holding `Phi` and `Const` (up to 16 blocks).
fn is_sentinel_exit_branch(
    ir: &MethodIr,
    start: BlockId,
    r_val: ValueId,
    s_val: ValueId,
    program: &Program<'_>,
    runtime: &RuntimeMap,
) -> bool {
    let mut cur = start;
    let mut prev: Option<BlockId> = None;
    let mut visited = BTreeSet::new();
    let mut allowed: BTreeSet<ValueId> = BTreeSet::from([r_val, s_val]);

    for _ in 0..16 {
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
                Op::Phi { dst, args } => {
                    let ops = ir.operands_of(args);
                    let from_edge_ok = if let Some(pb) = prev {
                        blk.preds.iter().zip(ops).any(|(p, &v)| {
                            p.block == pb
                                && (allowed.contains(&v)
                                    || is_sentinel_val(ir, v, program, runtime))
                        })
                    } else {
                        ops.iter().any(|&v| {
                            allowed.contains(&v) || is_sentinel_val(ir, v, program, runtime)
                        })
                    };
                    if from_edge_ok {
                        allowed.insert(dst);
                    }
                }
                _ => return false,
            }
        }
        match blk.term {
            Terminator::Return(Some(v)) => {
                return allowed.contains(&v) || is_sentinel_val(ir, v, program, runtime);
            }
            Terminator::Goto(next) => {
                prev = Some(cur);
                cur = next;
            }
            _ => return false,
        }
    }
    false
}

/// Verifies that `r_val` is produced by either:
/// - a suspend call `X_j` whose last argument traces to `cont_val` and satisfies E6, or
/// - `SafeContinuation.getOrThrow()` on a `SafeContinuation` constructed with `intercepted(cont_val)`
///   (`suspendCoroutine`).
///
/// Returns `Ok((call_inst, is_suspend_coroutine))`.
fn verify_suspension_producer(
    ir: &MethodIr,
    cx: &PlanCx<'_>,
    r_val: ValueId,
    cont_val: ValueId,
    lambda_class: Option<TypeId>,
) -> Result<(InstId, bool), KotlinRefusal> {
    let base = unwrap_cast(ir, r_val);
    let Some(call_ii) = ir.value(base).and_then(|v| v.def.inst()) else {
        return Err(KotlinRefusal::new(
            "coroutine: suspension point value not produced by invoke",
        ));
    };
    let Some(inst) = ir.inst(call_ii) else {
        return Err(KotlinRefusal::new(
            "coroutine: suspension point invoke missing",
        ));
    };
    let Op::Invoke {
        target: InvokeTarget::Method(callee),
        args,
        ..
    } = inst.op
    else {
        return Err(KotlinRefusal::new(
            "coroutine: suspension point value not produced by method call",
        ));
    };
    let ops = ir.operands_of(args);
    let runtime = cx.kotlin().runtime();

    // Case A: `SafeContinuation.getOrThrow()` (`suspendCoroutine` inside a state machine).
    if runtime.is_safe_continuation_get_or_throw(callee) {
        if let Some(&sc_recv) = ops.first() {
            if is_safe_continuation_of(ir, sc_recv, cont_val, runtime, cx.program()) {
                return Ok((call_ii, true));
            }
        }
        return Err(KotlinRefusal::new(
            "coroutine: suspendCoroutine receiver mismatch",
        ));
    }

    // Case A': `CancellableContinuationImpl.getResult()` (`suspendCancellableCoroutine` inside
    // a state machine or suspend lambda, `k4-builders-design.md` §3 & §8).
    if runtime
        .kotlinx_cancellable()
        .is_some_and(|c| c.get_result == callee)
    {
        if let Some(&s_recv) = ops.first() {
            if super::builders::is_cancellable_continuation_of(
                ir,
                s_recv,
                cont_val,
                call_ii,
                lambda_class,
                runtime,
                cx.program(),
            ) {
                return Ok((call_ii, true));
            }
        }
        return Err(KotlinRefusal::new("coroutine: kotlinx builder"));
    }

    // Case B: normal suspend call (or `$default` stub for a suspend function) taking `cont_val`
    // as its continuation argument (last arg, or right before trailing `int+, Object` default
    // stub arguments).
    let Some(cont_pos) = suspend_call_cont_arg_pos(cx.program(), cx.kotlin(), callee, ops) else {
        return Err(KotlinRefusal::new(
            "coroutine: suspension invoke has no arguments",
        ));
    };
    let Some(&cont_arg) = ops.get(cont_pos) else {
        return Err(KotlinRefusal::new(
            "coroutine: suspension invoke has no arguments",
        ));
    };
    if !is_val_alias(ir, cont_arg, cont_val) {
        return Err(KotlinRefusal::new(
            "coroutine: suspension invoke does not pass continuation",
        ));
    }

    check_suspend_callee_e6(cx, callee)?;
    Ok((call_ii, false))
}

/// The parameter index of the continuation of `callee` when it is a `$default` stub of a
/// suspend function, `(..., Continuation, int+, Object)Object`; `None` otherwise.
pub(crate) fn default_stub_cont_param(
    program: &Program<'_>,
    kp: &crate::plan::KotlinProgram,
    callee: MethodId,
) -> Option<usize> {
    let (ps, ret) = shape::signature(program, callee)?;
    if ret != program.object_type() || ps.len() < 3 || ps.last() != Some(&program.object_type()) {
        return None;
    }
    let int_ty = program.symbols().lookup_type("I")?;
    let trailing_ints = ps
        .iter()
        .rev()
        .skip(1)
        .take_while(|&&t| t == int_ty)
        .count();
    if trailing_ints == 0 || ps.len() <= trailing_ints + 1 {
        return None;
    }
    let idx = ps.len() - trailing_ints - 2;
    let t = *ps.get(idx)?;
    (kp.runtime().role_of_type(t) == Some(RuntimeRole::Continuation)
        || kp.runtime().machine_bases().contains(&t)
        || program.symbols().type_desc(t) == "Lkotlin/coroutines/Continuation;")
        .then_some(idx)
}

/// Returns the argument index in `ops` (which includes receiver for non-static invokes) where a
/// suspend call (or a `$default` stub of a suspend function) passes `$completion`.
fn suspend_call_cont_arg_pos(
    program: &Program<'_>,
    kp: &crate::plan::KotlinProgram,
    callee: MethodId,
    ops: &[ValueId],
) -> Option<usize> {
    if ops.is_empty() {
        return None;
    }
    // Check if `callee` is a `$default` stub of a suspend function:
    // `(..., Continuation, int+, Object)Object`.
    if let Some((ps, ret)) = shape::signature(program, callee) {
        if ret == program.object_type()
            && ps.len() >= 3
            && ps.last() == Some(&program.object_type())
        {
            let int_ty = program.symbols().lookup_type("I");
            let trailing_ints = ps
                .iter()
                .rev()
                .skip(1)
                .take_while(|&&t| Some(t) == int_ty)
                .count();
            if trailing_ints >= 1 && ps.len() > trailing_ints + 1 {
                let cont_param_idx = ps.len() - trailing_ints - 2;
                let cont_ty_ok = ps.get(cont_param_idx).is_some_and(|t| {
                    kp.runtime().role_of_type(*t) == Some(RuntimeRole::Continuation)
                        || kp.runtime().machine_bases().contains(t)
                        || program.symbols().type_desc(*t) == "Lkotlin/coroutines/Continuation;"
                });
                if cont_ty_ok {
                    // For a static `$default` call, `ops.len() == ps.len()`.
                    let offset = ops.len().checked_sub(ps.len())?;
                    return Some(offset + cont_param_idx);
                }
            }
        }
    }
    Some(ops.len() - 1)
}

fn is_safe_continuation_of(
    ir: &MethodIr,
    sc_val: ValueId,
    cont_val: ValueId,
    runtime: &RuntimeMap,
    program: &Program<'_>,
) -> bool {
    let Some(sc_ty) = runtime.safe_continuation() else {
        return false;
    };
    let sc = unwrap_cast(ir, sc_val);
    if !matches!(shape::def_op(ir, sc), Some(Op::NewInstance { ty, .. }) if *ty == sc_ty) {
        return false;
    }
    if runtime.intercepted().is_none() {
        return false;
    }
    // Find `SafeContinuation.<init>(sc, intercepted(cont_val))`.
    ir.insts.iter().any(|i| {
        let Op::Invoke {
            kind: InvokeKind::Direct,
            target: InvokeTarget::Method(cm),
            args,
            ..
        } = i.op
        else {
            return false;
        };
        if program.symbols().method(cm).class != sc_ty || shape::name(program, cm) != "<init>" {
            return false;
        }
        let ops = ir.operands_of(args);
        if ops.first().copied() != Some(sc) {
            return false;
        }
        let Some(&arg1) = ops.get(1) else {
            return false;
        };
        matches!(
            shape::def_op(ir, unwrap_cast(ir, arg1)),
            Some(Op::Invoke {
                kind: InvokeKind::Static,
                target: InvokeTarget::Method(im),
                args: i_args,
                ..
            }) if runtime.is_intercepted(*im)
                && ir.operands_of(*i_args).first().is_some_and(|&a| unwrap_cast(ir, a) == cont_val)
        )
    })
}

/// Checks condition (E6) of `docs/KOTLIN.md` §4.2 for a suspend call target `callee`.
pub(crate) fn check_suspend_callee_e6(
    cx: &PlanCx<'_>,
    callee: MethodId,
) -> Result<(), KotlinRefusal> {
    let mut visited = BTreeSet::new();
    check_suspend_callee_e6_inner(cx, callee, &mut visited, 0)
}

fn check_suspend_callee_e6_inner(
    cx: &PlanCx<'_>,
    callee: MethodId,
    visited: &mut BTreeSet<MethodId>,
    depth: usize,
) -> Result<(), KotlinRefusal> {
    if depth > 8 || !visited.insert(callee) {
        return Err(KotlinRefusal::new("coroutine: cyclic suspend callee"));
    }
    let program = cx.program();
    let kp = cx.kotlin();
    let runtime = kp.runtime();
    let sym = program.symbols().method(callee);

    // `FunctionN.invoke(..., Continuation)` on a suspend function type value is allowed by (E6).
    if runtime.role_of_type(sym.class) == Some(RuntimeRole::FunctionFamily)
        || program
            .symbols()
            .type_desc(sym.class)
            .starts_with("Lkotlin/jvm/functions/Function")
    {
        return Ok(());
    }

    // Program `$default` stub: check its target suspend function!
    if let Some(stub) = kp.facts().default_stub(callee) {
        return check_suspend_callee_e6_inner(cx, stub.target, visited, depth + 1);
    }

    if let Some((c_def, m_def)) = shape::method_def(program, callee) {
        let lift = |id| cx.lift(id);
        // `k = 4` MultiFileClassFacade (e.g. `BuildersKt`, `FlowKt`): check its `k = 5` part!
        if let Some((part_cid, kf)) =
            super::canon::find_multifile_part_function(program, kp, Some(&lift), callee)
        {
            if !kf.flags.is_suspend() {
                return Err(KotlinRefusal::new("coroutine: non-suspend callee"));
            }
            if !is_kotlin_library_runtime_class(program, kp, part_cid)
                && !is_kotlin_library_runtime_class(program, kp, c_def.id)
            {
                if let Some(u) = cx.unit_of(part_cid) {
                    if !cx.is_kotlin(u) {
                        return Err(KotlinRefusal::new("coroutine: callee in Java unit"));
                    }
                }
            }
            return Ok(());
        }
        // R8-renamed bridge override (e.g. `Ljv1/w1;->G(Object, Cont)` casting `p1` and calling
        // R8-renamed `X9(Ljv1/b0;, Cont)`): check `callee`'s own bridge name against supertypes
        // BEFORE unwrapping same-class bridges!
        let unwrapped = unwrap_synthetic_suspend_forwarder(cx, callee);
        if unwrapped != callee {
            let same_class_bridge_suspend = m_def.access.is_bridge()
                && program.symbols().method(unwrapped).class == c_def.ty
                && is_suspend_function_with(program, kp, Some(&lift), callee);
            if !same_class_bridge_suspend {
                check_suspend_callee_e6_inner(cx, unwrapped, visited, depth + 1)?;
                if !is_kotlin_library_runtime_class(program, kp, c_def.id) {
                    if let Some(u) = cx.unit_of(c_def.id) {
                        if !cx.is_kotlin(u) {
                            return Err(KotlinRefusal::new("coroutine: callee in Java unit"));
                        }
                    }
                }
                return Ok(());
            }
        }
        // Interface `$-CC` / `$DefaultImpls` default suspend helpers (e.g.
        // `NestedScrollConnection$-CC.$default$onPostFling-RZ2iAVY`): validate against the
        // interface method and the interface's own unit.
        if m_def.access.is_static() {
            if let Some(iface_method) = super::canon::find_interface_default_suspend_target(
                program,
                kp,
                Some(&lift),
                callee,
            ) {
                return check_suspend_callee_e6_inner(cx, iface_method, visited, depth + 1);
            }
        }
        if !is_suspend_function_with(program, kp, Some(&lift), callee) {
            // Also check renamed `$suspendImpl` (static method taking `(ThisClass, ..., Continuation)`
            // called by a forwarding `suspend` instance method of `c_def` or a subclass) AND
            // `$default` stubs (on `$DefaultImpls` / `$-CC`, `k = 5` parts, or same class, even when
            // R8 stripped `ACC_SYNTHETIC`).
            if m_def.access.is_static() {
                if is_renamed_suspend_impl(cx, c_def.id, callee) {
                    if !is_kotlin_library_runtime_class(program, kp, c_def.id) {
                        if let Some(u) = cx.unit_of(c_def.id) {
                            if !cx.is_kotlin(u) {
                                return Err(KotlinRefusal::new("coroutine: callee in Java unit"));
                            }
                        }
                    }
                    return Ok(());
                }
                if let Some(target) = find_cross_class_default_stub_target(cx, callee) {
                    return check_suspend_callee_e6_inner(cx, target, visited, depth + 1);
                }
            }
            return Err(KotlinRefusal::new("coroutine: non-suspend callee"));
        }
        if !is_kotlin_library_runtime_class(program, kp, c_def.id) {
            if let Some(u) = cx.unit_of(c_def.id) {
                if !cx.is_kotlin(u) {
                    return Err(KotlinRefusal::new("coroutine: callee in Java unit"));
                }
            }
        }
        Ok(())
    } else if let Some(resolved) = resolve_inherited_method(program, callee) {
        check_suspend_callee_e6_inner(cx, resolved, visited, depth + 1)
    } else if is_library_suspend_function(program, kp, callee)
        || is_library_suspend_default_stub(program, kp, callee)
    {
        Ok(())
    } else {
        Err(KotlinRefusal::new(
            "coroutine: library callee without metadata",
        ))
    }
}

/// Resolves an inherited method reference `m` (where `m`'s referenced class inherits the method
/// from a superclass or superinterface defined in `program`).
pub(crate) fn resolve_inherited_method(program: &Program<'_>, m: MethodId) -> Option<MethodId> {
    for kind in [
        InvokeKind::Virtual,
        InvokeKind::Interface,
        InvokeKind::Static,
        InvokeKind::Direct,
    ] {
        match program.resolve_method(m, kind) {
            dexrs_model::Resolution::Defined { class, def }
            | dexrs_model::Resolution::DefinedInSuper {
                found: class, def, ..
            } => {
                if let Some(rm) = program
                    .get_class_by_id(class)
                    .and_then(|c| c.methods.get(def))
                    .map(|md| md.id)
                {
                    if rm != m {
                        return Some(rm);
                    }
                }
            }
            _ => {}
        }
    }
    None
}

/// Checks whether a static method `impl_m` on `class_id` is an R8-renamed `f$suspendImpl` (i.e.
/// an instance `suspend` method on `class_id` or a direct subclass/implementer calls `impl_m`).
fn is_renamed_suspend_impl(cx: &PlanCx<'_>, class_id: ClassId, impl_m: MethodId) -> bool {
    let lift = |id| cx.lift(id);
    is_renamed_suspend_impl_with(cx.program(), cx.kotlin(), Some(&lift), class_id, impl_m)
}

pub(crate) fn is_renamed_suspend_impl_with(
    program: &Program<'_>,
    kp: &crate::plan::KotlinProgram,
    lift: Option<&dyn Fn(MethodId) -> Option<MethodIr>>,
    class_id: ClassId,
    impl_m: MethodId,
) -> bool {
    if !has_suspend_jvm_signature(program, kp, impl_m) {
        return false;
    }
    let Some(def) = program.get_class_by_id(class_id) else {
        return false;
    };
    let Some((impl_ps, impl_ret)) = shape::signature(program, impl_m) else {
        return false;
    };
    if impl_ret != program.object_type() || impl_ps.first() != Some(&def.ty) {
        return false;
    }
    let tail = impl_ps.get(1..).unwrap_or(&[]);
    let matches_on = |c: &dexrs_model::ClassDef| {
        c.methods.iter().any(|other| {
            !other.access.is_static()
                && shape::signature(program, other.id)
                    .is_some_and(|(ops, oret)| oret == impl_ret && ops == tail)
                && program.callees(other.id).any(|(_, cm, _)| cm == impl_m)
                && is_suspend_function_with(program, kp, lift, other.id)
        })
    };
    if matches_on(def) {
        return true;
    }
    for site in program.xrefs_to_method(impl_m) {
        if let Some((caller_c, caller_m)) = shape::method_def(program, site.method) {
            if !caller_m.access.is_static()
                && shape::signature(program, site.method)
                    .is_some_and(|(ops, oret)| oret == impl_ret && ops == tail)
                && is_suspend_function_with(program, kp, lift, site.method)
            {
                let _ = caller_c;
                return true;
            }
        }
    }
    false
}

/// If `stub` is a static suspend `$default` stub (`(params..., Continuation, int+, Object)Object`)
/// — whether on `$DefaultImpls`/`$-CC`, a `k = 5` `MultiFileClassPart` forwarding to its `k = 4`
/// facade, or a same-class stub whose `ACC_SYNTHETIC` flag was stripped by R8 — finds its single
/// forwarded suspend target method.
fn find_cross_class_default_stub_target(cx: &PlanCx<'_>, stub: MethodId) -> Option<MethodId> {
    find_cross_class_default_stub_target_with(cx.program(), cx.kotlin(), &|id| cx.lift(id), stub)
}

pub(crate) fn find_cross_class_default_stub_target_with(
    program: &Program<'_>,
    kp: &crate::plan::KotlinProgram,
    lift: &dyn Fn(MethodId) -> Option<MethodIr>,
    stub: MethodId,
) -> Option<MethodId> {
    let (_, stub_mdef) = shape::method_def(program, stub)?;
    if !stub_mdef.access.is_static() || stub_mdef.code.is_none() {
        return None;
    }
    let (ps, ret) = shape::signature(program, stub)?;
    let obj = program.object_type();
    if ret != obj || ps.len() < 3 || ps.last() != Some(&obj) {
        return None;
    }
    let int_ty = program.symbols().lookup_type("I")?;
    let trailing_ints = ps
        .iter()
        .rev()
        .skip(1)
        .take_while(|&&t| t == int_ty)
        .count();
    if trailing_ints == 0 || ps.len() <= trailing_ints + 1 {
        return None;
    }
    let cont_idx = ps.len() - trailing_ints - 2;
    let cont_ty = *ps.get(cont_idx)?;
    if kp.runtime().role_of_type(cont_ty) != Some(RuntimeRole::Continuation)
        && !kp.runtime().machine_bases().contains(&cont_ty)
        && program.symbols().type_desc(cont_ty) != "Lkotlin/coroutines/Continuation;"
    {
        return None;
    }
    let expected_prefix = ps.get(..=cont_idx)?;
    let mut found: Option<MethodId> = None;
    for (_, callee, _) in program.callees(stub) {
        if callee == stub || shape::name(program, callee) == "<init>" {
            continue;
        }
        let Some((tps, tret)) = shape::signature(program, callee) else {
            continue;
        };
        if tret != obj {
            continue;
        }
        let callee_is_static = shape::method_def(program, callee).map_or_else(
            || tps.len() == expected_prefix.len(),
            |(_, md)| md.access.is_static(),
        );
        let sig_matches = if callee_is_static {
            tps == expected_prefix
        } else if let Some((&recv_ty, rest)) = expected_prefix.split_first() {
            !rest.is_empty() && tps == rest && {
                let callee_cls = program.symbols().method(callee).class;
                callee_cls == recv_ty
                    || program.is_subtype(recv_ty, callee_cls) == dexrs_model::Subtype::Yes
            }
        } else {
            false
        };
        if sig_matches {
            match found {
                None => found = Some(callee),
                Some(prev) if prev == callee => {}
                Some(_) => return None,
            }
        }
    }
    let target = found?;
    // Verify `stub` is genuinely a `$default` stub (not a regular user method that happens to have
    // `(..., Continuation, int, Object)Object`): synthetic, named `*$default`, or body matches
    // `$default` mask/marker shape.
    if stub_mdef.access.is_synthetic() || shape::name(program, stub).ends_with("$default") {
        return Some(target);
    }
    let ir = lift(stub)?;
    if is_suspend_default_stub_body(&ir, cont_idx, trailing_ints, target) {
        Some(target)
    } else {
        None
    }
}

/// Verifies that a non-synthetic method `ir` with signature `(..., Continuation, int+, Object)Object`
/// has the exact body shape of a Kotlin `$default` stub: no catch handlers, the trailing `Object`
/// marker param is unused or only null-checked, the mask `int` param(s) are unused or only used in
/// `And` bit tests, `target` is called exactly once with `cont_param` at the continuation slot,
/// `cont_param` has zero uses outside that single call, and `target`'s return value is returned
/// directly (through optional casts/phis) with zero post-call side effects.
fn is_suspend_default_stub_body(
    ir: &MethodIr,
    cont_idx: usize,
    trailing_ints: usize,
    target: MethodId,
) -> bool {
    let Some(&cont_param) = ir.params.get(cont_idx) else {
        return false;
    };
    let Some(&marker_param) = ir.params.last() else {
        return false;
    };
    let mask_params: &[ValueId] = ir
        .params
        .get(cont_idx + 1..cont_idx + 1 + trailing_ints)
        .unwrap_or(&[]);
    if mask_params.len() != trailing_ints {
        return false;
    }
    if ir.blocks.iter().any(|b| !b.catches.is_empty()) {
        return false;
    }

    // Locate the unique invocation of `target`.
    let mut call_site: Option<(usize, usize, InstId, dexrs_ir::Operands, ValueId)> = None;
    for (bi, blk) in ir.blocks.iter().enumerate() {
        for (pos, &ii) in blk.insts.iter().enumerate() {
            let Some(inst) = ir.inst(ii) else {
                return false;
            };
            if let Op::Invoke {
                target: InvokeTarget::Method(cm),
                args,
                dst,
                ..
            } = inst.op
            {
                if cm == target {
                    if call_site.is_some() {
                        return false;
                    }
                    let Some(d) = dst else {
                        return false;
                    };
                    call_site = Some((bi, pos, ii, args, d));
                }
            }
        }
    }
    let Some((call_bi, call_pos, call_ii, call_args, call_dst)) = call_site else {
        return false;
    };

    // Walk optional `CheckCast` chain from the call's continuation slot back to `cont_param`.
    let ops = ir.operands_of(call_args);
    let Some(&last_arg) = ops.last() else {
        return false;
    };
    let mut allowed_cont_casts: BTreeSet<InstId> = BTreeSet::new();
    let mut cont_chain_vals: BTreeSet<ValueId> = BTreeSet::new();
    let mut cur_v = last_arg;
    cont_chain_vals.insert(cur_v);
    let mut cast_steps = 0usize;
    while cur_v != cont_param {
        cast_steps += 1;
        if cast_steps > 16 {
            return false;
        }
        let Some(def_ii) = ir.value(cur_v).and_then(|v| v.def.inst()) else {
            return false;
        };
        let Some(def_inst) = ir.inst(def_ii) else {
            return false;
        };
        let Op::CheckCast { obj, .. } = def_inst.op else {
            return false;
        };
        allowed_cont_casts.insert(def_ii);
        cur_v = obj;
        if !cont_chain_vals.insert(cur_v) && cur_v != cont_param {
            return false;
        }
    }
    // `cont_param` (and its cast chain) must not appear in any other arg slot of `call_ii`.
    if ops
        .iter()
        .take(ops.len().saturating_sub(1))
        .any(|a| cont_chain_vals.contains(a))
    {
        return false;
    }

    // Check all instructions for marker, mask, and continuation uses.
    for (idx, inst) in ir.insts.iter().enumerate() {
        let Ok(ii_u32) = u32::try_from(idx) else {
            return false;
        };
        let ii = InstId(ii_u32);
        for u in ir.uses_of(inst) {
            if u == marker_param {
                // Marker param may not be used by any non-terminator instruction.
                return false;
            }
            if mask_params.contains(&u)
                && !matches!(
                    inst.op,
                    Op::Binary {
                        op: dexrs_ir::BinOp::And,
                        ..
                    }
                )
            {
                return false;
            }
            if cont_chain_vals.contains(&u) && ii != call_ii && !allowed_cont_casts.contains(&ii) {
                return false;
            }
        }
    }
    for blk in &ir.blocks {
        if let Terminator::If {
            cond: Cond::Eq | Cond::Ne,
            lhs,
            rhs: None,
            ..
        } = blk.term
        {
            if lhs == marker_param {
                continue;
            }
        }
        for u in blk.term.uses().into_iter().flatten() {
            if u == marker_param || mask_params.contains(&u) || cont_chain_vals.contains(&u) {
                return false;
            }
        }
    }

    // Verify `call_dst` is returned directly (through optional casts/phis) with zero post-call
    // side effects.
    let mut ret_vals: BTreeSet<ValueId> = BTreeSet::new();
    ret_vals.insert(call_dst);
    let Some(call_blk) = ir.blocks.get(call_bi) else {
        return false;
    };
    for &ii in call_blk.insts.get(call_pos + 1..).unwrap_or(&[]) {
        let Some(inst) = ir.inst(ii) else {
            return false;
        };
        match inst.op {
            Op::CheckCast { dst, obj, .. } if ret_vals.contains(&obj) => {
                ret_vals.insert(dst);
            }
            Op::Const { .. } => {}
            _ => return false,
        }
    }
    let Ok(call_bid_u32) = u32::try_from(call_bi) else {
        return false;
    };
    let mut prev_bid = BlockId(call_bid_u32);
    let mut visited_blks: BTreeSet<BlockId> = BTreeSet::new();
    visited_blks.insert(prev_bid);
    let mut next_bid = match call_blk.term {
        Terminator::Return(Some(v)) => return ret_vals.contains(&v),
        Terminator::Goto(b) => b,
        _ => return false,
    };
    loop {
        if !visited_blks.insert(next_bid) {
            return false;
        }
        let Some(blk) = ir.block(next_bid) else {
            return false;
        };
        let Some(pred_idx) = blk.preds.iter().position(|p| p.block == prev_bid) else {
            return false;
        };
        for &ii in &blk.insts {
            let Some(inst) = ir.inst(ii) else {
                return false;
            };
            match inst.op {
                Op::Phi { dst, args } => {
                    let Some(&incoming) = ir.operands_of(args).get(pred_idx) else {
                        return false;
                    };
                    if ret_vals.contains(&incoming) {
                        ret_vals.insert(dst);
                    }
                }
                Op::CheckCast { dst, obj, .. } if ret_vals.contains(&obj) => {
                    ret_vals.insert(dst);
                }
                Op::Const { .. } => {}
                _ => return false,
            }
        }
        match blk.term {
            Terminator::Return(Some(v)) => return ret_vals.contains(&v),
            Terminator::Goto(b) => {
                prev_bid = next_bid;
                next_bid = b;
            }
            _ => return false,
        }
    }
}

/// Checks whether a library method `foo$default(params..., Continuation, int+, Object)Object`
/// corresponds to a `suspend` function `foo` in `--kotlin-lib` metadata (including
/// `MultiFileClassFacade`s like `kotlinx.coroutines.flow.FlowKt` via `LibraryMetadata::function`).
pub(crate) fn is_library_suspend_default_stub(
    program: &Program<'_>,
    kp: &crate::plan::KotlinProgram,
    callee: MethodId,
) -> bool {
    let mname = shape::name(program, callee);
    let Some(base_name) = mname.strip_suffix("$default") else {
        return false;
    };
    let sym = program.symbols().method(callee);
    let Some((ps, ret)) = shape::signature(program, callee) else {
        return false;
    };
    if ret != program.object_type() || ps.len() < 3 {
        return false;
    }
    for i in 0u32..4096 {
        let decl = crate::plan::LibraryDecl {
            class: sym.class,
            kind: crate::plan::MemberDeclKind::Function(i),
        };
        let Some(f) = kp.library().function(decl) else {
            break;
        };
        if f.flags.is_suspend() && f.name == base_name {
            return true;
        }
    }
    false
}

/// Computes blocks unreachable from `entry` when `deleted_edges` are removed.
fn compute_unreachable_without(
    ir: &MethodIr,
    entry: BlockId,
    deleted_edges: &[(BlockId, EdgeKind)],
) -> Result<BTreeSet<BlockId>, KotlinRefusal> {
    if !charge_work(ir_pass_cost(ir)) {
        return Err(KotlinRefusal::new("budget"));
    }
    let del_set: BTreeSet<(BlockId, (u8, i64))> = deleted_edges
        .iter()
        .map(|&(b, e)| (b, edge_key(e)))
        .collect();
    let mut reachable: BTreeSet<BlockId> = BTreeSet::new();
    let mut queue: VecDeque<BlockId> = VecDeque::new();
    queue.push_back(entry);
    let mut steps = 0usize;
    while let Some(b) = queue.pop_front() {
        steps += 1;
        if steps > MAX_CFG_STEPS {
            return Err(KotlinRefusal::new("budget"));
        }
        if !reachable.insert(b) {
            continue;
        }
        let Some(blk) = ir.block(b) else { continue };
        for s in &blk.succs {
            if !del_set.contains(&(b, edge_key(s.edge))) {
                queue.push_back(s.block);
            }
        }
    }
    Ok((0..ir.blocks.len())
        .map(|i| BlockId(u32::try_from(i).unwrap_or(u32::MAX)))
        .filter(|b| !reachable.contains(b))
        .collect())
}

fn verify_e2_dispatch_unreachable(
    dispatch: &DispatchSwitch,
    deleted_blocks: &BTreeSet<BlockId>,
) -> Result<(), KotlinRefusal> {
    for (&k, &target) in &dispatch.cases {
        if k != 0 && !deleted_blocks.contains(&target) {
            return Err(KotlinRefusal::new(
                "coroutine: resume entry still reachable",
            ));
        }
    }
    if !deleted_blocks.contains(&dispatch.default) {
        return Err(KotlinRefusal::new(
            "coroutine: dispatch default still reachable",
        ));
    }
    Ok(())
}

/// Performs final E4 (dead stores), E7 (continuation escape), sentinel pruning, and deleted-value
/// use checks across remaining blocks.
fn finalize_arm_checks(
    ir: &MethodIr,
    cx: &PlanCx<'_>,
    ctx: &MachineAnalyzeCtx<'_>,
    deleted_blocks: &BTreeSet<BlockId>,
    deleted_edges: &[(BlockId, EdgeKind)],
    matched_points: &[MatchedPoint],
    del_map: &mut BTreeMap<InstId, DeletedRole>,
) -> Result<(), KotlinRefusal> {
    let program = cx.program();
    let runtime = cx.kotlin().runtime();
    let del_edge_set: BTreeSet<(BlockId, (u8, i64))> = deleted_edges
        .iter()
        .map(|&(b, e)| (b, edge_key(e)))
        .collect();

    // 1. E4: every field written by a `SpillStore` or `LabelStore` in `del_map` must not be read
    //    anywhere outside `del_map`, `deleted_blocks`, and `cont_class.invokeSuspend`.
    let cont_invoke_suspend = find_invoke_suspend(program, ctx.cont_class);
    let mut written_fields: BTreeSet<FieldId> = BTreeSet::new();
    for (&ii, &role) in del_map.iter() {
        if matches!(role, DeletedRole::SpillStore | DeletedRole::LabelStore) {
            if let Some(inst) = ir.inst(ii) {
                if let Op::InstancePut { field, .. } = inst.op {
                    written_fields.insert(field);
                }
            }
        }
    }
    for f in written_fields {
        if !charge_work(ir_pass_cost(ir)) {
            return Err(KotlinRefusal::new("budget"));
        }
        for site in program.field_reads(f) {
            if site.method == ir.method {
                // Verify every read in `ir` is either in `deleted_blocks` or in `del_map`.
                continue;
            }
            if Some(site.method) == cont_invoke_suspend {
                continue;
            }
            if ctx.allowed_field_readers.contains(&site.method) {
                // Another owner sharing a merged continuation reads its own `label` in its own
                // prologue/dispatch, which is also inverted.
                continue;
            }
            return Err(KotlinRefusal::new(
                "coroutine: spill field read by another method",
            ));
        }
        if let Some(added) = cx.added_refs() {
            let ok_class = |cid: ClassId| {
                cid == ctx.cont_class
                    || shape::method_def(program, ir.method).is_some_and(|(c, _)| c.id == cid)
            };
            for &from_cid in added.of(RefKey::Field(f)) {
                if !ok_class(from_cid) {
                    return Err(KotlinRefusal::new(
                        "coroutine: spill field referenced by IR stage",
                    ));
                }
            }
        }
        // Check reads inside `ir` itself: must all be in `deleted_blocks` or `del_map`.
        for (i, inst) in ir.insts.iter().enumerate() {
            let iid = InstId(u32::try_from(i).unwrap_or(u32::MAX));
            if deleted_blocks.contains(&inst.block) || del_map.contains_key(&iid) {
                continue;
            }
            if let Op::InstanceGet { field, .. } = inst.op {
                if field == f {
                    return Err(KotlinRefusal::new(
                        "coroutine: spill field read in surviving code",
                    ));
                }
            }
        }
    }

    // 1b. Exact dead-store / self-spill verification for suspend-lambda `ParamFieldStore`s:
    //     For every parameter field `f` written by a deleted `ParamFieldStore` in remaining code:
    //     (a) No other method in the program reads `f` (same whole-program check as E4);
    //     (b) Every write to `f` in remaining blocks is a deleted `ParamFieldStore` on `this`;
    //     (c) Every non-self-spill write `w` to `this.f` (including `null` clears and dead-param
    //         spill-slot reuse) cannot reach any remaining read of `f` in the remaining CFG
    //         (including later instructions in `w.block`, non-deleted successors, and catches).
    //     By induction from `entry`, every remaining read of `this.f` is therefore guaranteed to
    //     observe only the initial parameter stored by `create`, and every deleted store is dead.
    let mut param_written_fields: BTreeSet<FieldId> = BTreeSet::new();
    for (&ii, &role) in del_map.iter() {
        if role == DeletedRole::ParamFieldStore {
            if let Some(inst) = ir.inst(ii) {
                if !deleted_blocks.contains(&inst.block) {
                    if let Op::InstancePut { field, .. } = inst.op {
                        param_written_fields.insert(field);
                    }
                }
            }
        }
    }
    for f in param_written_fields {
        if !charge_work(ir_pass_cost(ir)) {
            return Err(KotlinRefusal::new("budget"));
        }
        for site in program.field_reads(f) {
            if site.method == ir.method
                || Some(site.method) == cont_invoke_suspend
                || ctx.allowed_field_readers.contains(&site.method)
            {
                continue;
            }
            return Err(KotlinRefusal::new(
                "coroutine: suspend lambda modifies parameter field",
            ));
        }
        if let Some(added) = cx.added_refs() {
            let ok_class = |cid: ClassId| {
                cid == ctx.cont_class
                    || shape::method_def(program, ir.method).is_some_and(|(c, _)| c.id == cid)
            };
            for &from_cid in added.of(RefKey::Field(f)) {
                if !ok_class(from_cid) {
                    return Err(KotlinRefusal::new(
                        "coroutine: suspend lambda modifies parameter field",
                    ));
                }
            }
        }
        // Index all remaining reads of `f` by block and position, and collect all remaining writes.
        let mut reads_by_block: BTreeMap<BlockId, Vec<usize>> = BTreeMap::new();
        let mut modifying_writes: Vec<(BlockId, usize)> = Vec::new();
        for (bi, blk) in ir.blocks.iter().enumerate() {
            let b = BlockId(u32::try_from(bi).unwrap_or(u32::MAX));
            if deleted_blocks.contains(&b) {
                continue;
            }
            for (pos, &ii) in blk.insts.iter().enumerate() {
                let Some(inst) = ir.inst(ii) else { continue };
                match inst.op {
                    Op::InstanceGet { field, .. } if field == f => {
                        if !del_map.contains_key(&ii) {
                            reads_by_block.entry(b).or_default().push(pos);
                        }
                    }
                    Op::InstancePut {
                        obj, field, value, ..
                    } if field == f => {
                        if del_map.get(&ii) != Some(&DeletedRole::ParamFieldStore)
                            || !is_val_alias(ir, obj, ctx.cont_val)
                        {
                            return Err(KotlinRefusal::new(
                                "coroutine: suspend lambda modifies parameter field",
                            ));
                        }
                        if !is_self_spill_of_param_field(
                            ir,
                            value,
                            f,
                            ctx.cont_val,
                            deleted_blocks,
                            &del_edge_set,
                            del_map,
                        ) {
                            modifying_writes.push((b, pos));
                        }
                    }
                    _ => {}
                }
            }
        }
        if !reads_by_block.is_empty() {
            for (wb, wpos) in modifying_writes {
                if reads_by_block
                    .get(&wb)
                    .is_some_and(|ps| ps.iter().any(|&rp| rp > wpos))
                {
                    return Err(KotlinRefusal::new(
                        "coroutine: suspend lambda modifies parameter field",
                    ));
                }
                let mut seen: BTreeSet<BlockId> = BTreeSet::new();
                let mut q: VecDeque<BlockId> = VecDeque::new();
                if let Some(wblk) = ir.block(wb) {
                    for succ in &wblk.succs {
                        if !deleted_blocks.contains(&succ.block)
                            && !del_edge_set.contains(&(wb, edge_key(succ.edge)))
                            && seen.insert(succ.block)
                        {
                            q.push_back(succ.block);
                        }
                    }
                    for c in &wblk.catches {
                        if !deleted_blocks.contains(&c.handler) && seen.insert(c.handler) {
                            q.push_back(c.handler);
                        }
                    }
                }
                let mut steps = 0usize;
                while let Some(nb) = q.pop_front() {
                    steps += 1;
                    if steps > MAX_CFG_STEPS {
                        return Err(KotlinRefusal::new("budget"));
                    }
                    if reads_by_block.contains_key(&nb) {
                        return Err(KotlinRefusal::new(
                            "coroutine: suspend lambda modifies parameter field",
                        ));
                    }
                    let Some(nblk) = ir.block(nb) else { continue };
                    for succ in &nblk.succs {
                        if !deleted_blocks.contains(&succ.block)
                            && !del_edge_set.contains(&(nb, edge_key(succ.edge)))
                            && seen.insert(succ.block)
                        {
                            q.push_back(succ.block);
                        }
                    }
                    for c in &nblk.catches {
                        if !deleted_blocks.contains(&c.handler) && seen.insert(c.handler) {
                            q.push_back(c.handler);
                        }
                    }
                }
            }
        }
    }

    // 2. Delete sentinel loads (`DeletedRole::Sentinel`) and any sentinel-only loop-carried phis
    //    whose values have NO surviving non-sentinel, non-exit-test uses.
    let exit_test_blocks: BTreeSet<BlockId> = matched_points.iter().map(|p| p.if_block).collect();
    let sentinel_vals = compute_sentinel_vals(ir, program, runtime);
    let mut sentinel_insts: Vec<(InstId, ValueId)> = Vec::new();
    for (i, inst) in ir.insts.iter().enumerate() {
        let iid = InstId(u32::try_from(i).unwrap_or(u32::MAX));
        if deleted_blocks.contains(&inst.block) || del_map.contains_key(&iid) {
            continue;
        }
        if let Some(dst) = inst.op.dst() {
            if sentinel_vals.contains(&dst) {
                sentinel_insts.push((iid, dst));
            }
        }
    }
    // Compute per-sentinel liveness: a sentinel value (load or sentinel-only phi/cast) is live
    // if any surviving non-sentinel instruction or non-exit-test terminator uses it (e.g. a
    // builder's probe test `S'`), or if it feeds another live sentinel phi/cast. Every dead
    // sentinel (such as the machine's top-level exit-test sentinel `S`) is deleted cleanly,
    // even when a separate probe-test `S'` survives for the AST builder fold.
    let mut live_sentinels: BTreeSet<ValueId> = BTreeSet::new();
    let mut budget_ok = charge_work(ir_pass_cost(ir));
    if budget_ok {
        for (bi, blk) in ir.blocks.iter().enumerate() {
            let b = BlockId(u32::try_from(bi).unwrap_or(u32::MAX));
            if deleted_blocks.contains(&b) {
                continue;
            }
            for &ii in &blk.insts {
                if del_map.contains_key(&ii) {
                    continue;
                }
                let Some(inst) = ir.inst(ii) else { continue };
                if inst.op.dst().is_some_and(|d| sentinel_vals.contains(&d)) {
                    continue;
                }
                if let Op::Phi { args, .. } = inst.op {
                    let ops = ir.operands_of(args);
                    for (p, &v) in blk.preds.iter().zip(ops) {
                        if !deleted_blocks.contains(&p.block)
                            && !del_edge_set.contains(&(p.block, edge_key(p.edge)))
                            && sentinel_vals.contains(&v)
                        {
                            live_sentinels.insert(v);
                        }
                    }
                } else {
                    for u in ir.uses_of(inst) {
                        if sentinel_vals.contains(&u) {
                            live_sentinels.insert(u);
                        }
                    }
                }
            }
            if !exit_test_blocks.contains(&b) {
                for u in blk.term.uses().into_iter().flatten() {
                    if sentinel_vals.contains(&u) {
                        live_sentinels.insert(u);
                    }
                }
            }
        }
        // Back-propagate through surviving sentinel-only phis/casts (bounded by count + 1).
        for _ in 0..=sentinel_insts.len() {
            if !charge_work(u64::try_from(sentinel_insts.len().max(1)).unwrap_or(u64::MAX)) {
                budget_ok = false;
                break;
            }
            let mut grew = false;
            for &(s_ii, dst) in &sentinel_insts {
                if !live_sentinels.contains(&dst) {
                    continue;
                }
                let Some(inst) = ir.inst(s_ii) else { continue };
                if let Op::Phi { args, .. } = inst.op {
                    let Some(blk) = ir.block(inst.block) else {
                        continue;
                    };
                    let ops = ir.operands_of(args);
                    for (p, &v) in blk.preds.iter().zip(ops) {
                        if !deleted_blocks.contains(&p.block)
                            && !del_edge_set.contains(&(p.block, edge_key(p.edge)))
                            && sentinel_vals.contains(&v)
                            && live_sentinels.insert(v)
                        {
                            grew = true;
                        }
                    }
                } else {
                    for u in ir.uses_of(inst) {
                        if sentinel_vals.contains(&u) && live_sentinels.insert(u) {
                            grew = true;
                        }
                    }
                }
            }
            if !grew {
                break;
            }
        }
    }
    if budget_ok {
        for (s_ii, s_val) in sentinel_insts {
            if !live_sentinels.contains(&s_val) {
                del_map.insert(s_ii, DeletedRole::Sentinel);
            }
        }
    }
    // A sentinel load whose result d8 dropped (no point reads it) is deleted too: it has no
    // value, so nothing can use it.
    for (i, inst) in ir.insts.iter().enumerate() {
        let iid = InstId(u32::try_from(i).unwrap_or(u32::MAX));
        if inst.op.dst().is_none()
            && !deleted_blocks.contains(&inst.block)
            && is_sentinel_op(&inst.op, program, runtime)
        {
            del_map.entry(iid).or_insert(DeletedRole::Sentinel);
        }
    }

    // 3. Check if `ResultRead` (`$result = K.result`) has any surviving use: if it does, cannot
    //    delete `$result`, so refuse cleanly!
    let result_reads: Vec<(InstId, ValueId)> = del_map
        .iter()
        .filter(|&(_, r)| *r == DeletedRole::ResultRead)
        .filter_map(|(&ii, _)| Some((ii, ir.inst(ii)?.op.dst()?)))
        .collect();
    for (_, rv) in result_reads {
        if value_has_surviving_use(
            ir,
            rv,
            deleted_blocks,
            &del_edge_set,
            &exit_test_blocks,
            del_map,
        ) {
            return Err(KotlinRefusal::new(
                "coroutine: saved result value used in surviving code",
            ));
        }
    }

    // 4. Verify `NullOutSpill` calls have no surviving non-deleted uses.
    let null_outs: Vec<(InstId, ValueId)> = del_map
        .iter()
        .filter(|&(_, r)| *r == DeletedRole::NullOutSpill)
        .filter_map(|(&ii, _)| Some((ii, ir.inst(ii)?.op.dst()?)))
        .collect();
    for (n_ii, nv) in null_outs {
        if value_has_surviving_use(
            ir,
            nv,
            deleted_blocks,
            &del_edge_set,
            &exit_test_blocks,
            del_map,
        ) {
            del_map.remove(&n_ii);
        }
    }

    // 5. E7: check every surviving use of `ctx.cont_val` (and its cast + loop-carried phi aliases
    //    computed via greatest fixpoint so multi-phi loop cycles are handled cleanly).
    let cont_seeds = BTreeSet::from([ctx.cont_val]);
    let cont_aliases = compute_value_aliases(ir, &cont_seeds, deleted_blocks, &del_edge_set);

    let matched_calls: BTreeSet<InstId> = matched_points.iter().map(|p| p.call_inst).collect();

    for (i, inst) in ir.insts.iter().enumerate() {
        let iid = InstId(u32::try_from(i).unwrap_or(u32::MAX));
        if deleted_blocks.contains(&inst.block) || del_map.contains_key(&iid) {
            continue;
        }
        let uses_cont = ir.uses_of(inst).any(|u| cont_aliases.contains(&u));
        if !uses_cont {
            continue;
        }
        match inst.op {
            Op::CheckCast { .. } => {}
            Op::Phi { dst, args } => {
                // If `dst` is itself a `cont_alias` (every surviving incoming operand is a
                // `cont_alias`, e.g. loop-carried `this` / `$continuation`), that phi is just
                // carrying the continuation around a loop and is allowed!
                if cont_aliases.contains(&dst) {
                    continue;
                }
                if let Some(blk) = ir.block(inst.block) {
                    let ops = ir.operands_of(args);
                    let live_cont = blk.preds.iter().zip(ops).any(|(p, &v)| {
                        !deleted_blocks.contains(&p.block)
                            && !del_edge_set.contains(&(p.block, edge_key(p.edge)))
                            && cont_aliases.contains(&v)
                    });
                    if live_cont {
                        return Err(KotlinRefusal::new(
                            "coroutine: continuation escapes via phi",
                        ));
                    }
                }
            }
            Op::InstanceGet { obj, field, .. }
                if ctx.is_lambda
                    && cont_aliases.contains(&obj)
                    && program.symbols().field(field).class == ctx.cont_ty =>
            {
                // Lambda capture or parameter field read on `this` — allowed!
            }
            Op::Invoke {
                target: InvokeTarget::Method(callee),
                args,
                ..
            } => {
                let ops = ir.operands_of(args);
                // Allowed uses of `K`:
                // (a) receiver of `Continuation.getContext()` (`coroutineContext`)
                let is_ctx_get = runtime.is_continuation_context_getter(callee)
                    && ops.len() == 1
                    && ops.first().is_some_and(|u| cont_aliases.contains(u));
                // (b) continuation argument of a matched suspend call `X_j` (or `$default` stub)
                let cont_pos = suspend_call_cont_arg_pos(program, cx.kotlin(), callee, ops);
                let is_cont_of_matched = (matched_calls.contains(&iid)
                    || check_suspend_callee_e6(cx, callee).is_ok())
                    && cont_pos.is_some_and(|pos| {
                        ops.get(pos).is_some_and(|u| cont_aliases.contains(u))
                            && ops
                                .iter()
                                .enumerate()
                                .all(|(idx, u)| idx == pos || !cont_aliases.contains(u))
                    });
                // (c) argument of `intercepted(K)` or `probeCoroutineSuspended(K)` (`suspendCoroutine`)
                let is_sc_helper = (runtime.is_intercepted(callee)
                    || runtime.is_probe_coroutine_suspended(callee))
                    && ops.len() == 1
                    && ops.first().is_some_and(|u| cont_aliases.contains(u));
                if !(is_ctx_get || is_cont_of_matched || is_sc_helper) {
                    return Err(KotlinRefusal::new("coroutine: continuation escapes"));
                }
            }
            _ => {
                return Err(KotlinRefusal::new("coroutine: continuation escapes"));
            }
        }
    }
    // Check surviving terminators don't return/throw/branch on `cont_val`.
    for (bi, blk) in ir.blocks.iter().enumerate() {
        let b = BlockId(u32::try_from(bi).unwrap_or(u32::MAX));
        if deleted_blocks.contains(&b) {
            continue;
        }
        if blk
            .term
            .uses()
            .into_iter()
            .flatten()
            .any(|u| cont_aliases.contains(&u))
        {
            return Err(KotlinRefusal::new(
                "coroutine: continuation escapes in terminator",
            ));
        }
    }

    Ok(())
}

/// Returns true if `val` is used by any instruction or terminator in a surviving block outside
/// `del_map` (and outside deleted exit-test terminators / dead phi edges).
fn value_has_surviving_use(
    ir: &MethodIr,
    val: ValueId,
    deleted_blocks: &BTreeSet<BlockId>,
    deleted_edges: &BTreeSet<(BlockId, (u8, i64))>,
    exit_test_blocks: &BTreeSet<BlockId>,
    del_map: &BTreeMap<InstId, DeletedRole>,
) -> bool {
    if !charge_work(ir_pass_cost(ir)) {
        // Exhausted: the inversion is refused with `budget`; answer conservatively.
        return true;
    }
    for (bi, blk) in ir.blocks.iter().enumerate() {
        let b = BlockId(u32::try_from(bi).unwrap_or(u32::MAX));
        if deleted_blocks.contains(&b) {
            continue;
        }
        for &ii in &blk.insts {
            if del_map.contains_key(&ii) {
                continue;
            }
            let Some(inst) = ir.inst(ii) else { continue };
            if let Op::Phi { args, .. } = inst.op {
                let ops = ir.operands_of(args);
                for (p, &v) in blk.preds.iter().zip(ops) {
                    if !deleted_blocks.contains(&p.block)
                        && !deleted_edges.contains(&(p.block, edge_key(p.edge)))
                        && v == val
                    {
                        return true;
                    }
                }
            } else if ir.uses_of(inst).any(|u| u == val) {
                return true;
            }
        }
        if !exit_test_blocks.contains(&b) && blk.term.uses().into_iter().flatten().any(|u| u == val)
        {
            return true;
        }
    }
    false
}

/// Where a suspend-lambda constructor `cm` obtains the completion passed to `super(arity, comp)`.
enum CtorCompletion {
    /// The constructor itself passes constant `null` to `super(arity, null)` (R8 constant prop).
    AlwaysNull,
    /// Passed as operand index `idx` (1-based, including `this` at 0) of `cm`.
    Arg(usize),
    /// Could not verify where completion comes from.
    Unknown,
}

fn ctor_completion_arg_index(
    cx: &PlanCx<'_>,
    cm: MethodId,
    is_self_ctor: bool,
    bases: &BTreeSet<TypeId>,
    cont_types: &BTreeSet<TypeId>,
) -> CtorCompletion {
    let program = cx.program();
    if !is_self_ctor {
        // Direct call to `SuspendLambda.<init>(int, Continuation)` (or similar base ctor).
        if let Some((ps, _)) = shape::signature(program, cm) {
            let mut found = None;
            for (i, t) in ps.iter().enumerate() {
                if cont_types.contains(t)
                    || program.symbols().type_desc(*t) == "Lkotlin/coroutines/Continuation;"
                {
                    if found.is_some() {
                        return CtorCompletion::Unknown;
                    }
                    found = Some(i + 1);
                }
            }
            if let Some(idx) = found {
                return CtorCompletion::Arg(idx);
            }
        }
        return CtorCompletion::Unknown;
    }
    let Some(c_ir) = cx.lift(cm) else {
        return CtorCompletion::Unknown;
    };
    let Some(this_v) = shape::param(&c_ir, 0) else {
        return CtorCompletion::Unknown;
    };
    let mut result: Option<CtorCompletion> = None;
    for inst in &c_ir.insts {
        let Op::Invoke {
            kind: InvokeKind::Direct,
            target: InvokeTarget::Method(super_m),
            args,
            ..
        } = inst.op
        else {
            continue;
        };
        let super_cls = program.symbols().method(super_m).class;
        if shape::name(program, super_m) != "<init>" || !bases.contains(&super_cls) {
            continue;
        }
        let sops = c_ir.operands_of(args);
        if sops.first().copied().map(|v| unwrap_cast(&c_ir, v)) != Some(this_v) {
            continue;
        }
        let Some((sps, _)) = shape::signature(program, super_m) else {
            return CtorCompletion::Unknown;
        };
        let mut comp_pos = None;
        for (i, t) in sps.iter().enumerate() {
            if cont_types.contains(t)
                || program.symbols().type_desc(*t) == "Lkotlin/coroutines/Continuation;"
            {
                if comp_pos.is_some() {
                    return CtorCompletion::Unknown;
                }
                comp_pos = Some(i + 1);
            }
        }
        let Some(comp_val) = comp_pos.and_then(|p| sops.get(p).copied()) else {
            return CtorCompletion::Unknown;
        };
        let cur = if const_i32(&c_ir, comp_val) == Some(0) {
            CtorCompletion::AlwaysNull
        } else if let Some(pidx) = c_ir
            .params
            .iter()
            .position(|&p| p == unwrap_cast(&c_ir, comp_val))
        {
            if pidx >= 1 {
                CtorCompletion::Arg(pidx)
            } else {
                CtorCompletion::Unknown
            }
        } else {
            CtorCompletion::Unknown
        };
        if result.is_some() {
            return CtorCompletion::Unknown;
        }
        result = Some(cur);
    }
    result.unwrap_or(CtorCompletion::Unknown)
}

/// Checks whether `value` written into suspend-lambda parameter field `f` is a pure self-spill:
/// every remaining-CFG source of `value` (unwrapping `CheckCast` and traversing phis along
/// non-deleted incoming edges only) is a remaining `InstanceGet` of `this.f`, with at least one
/// base read (no pure cycle).
fn is_self_spill_of_param_field(
    ir: &MethodIr,
    value: ValueId,
    f: FieldId,
    cont_val: ValueId,
    deleted_blocks: &BTreeSet<BlockId>,
    del_edge_set: &BTreeSet<(BlockId, (u8, i64))>,
    del_map: &BTreeMap<InstId, DeletedRole>,
) -> bool {
    #[allow(clippy::too_many_arguments)]
    fn trace(
        ir: &MethodIr,
        v: ValueId,
        f: FieldId,
        cont_val: ValueId,
        deleted_blocks: &BTreeSet<BlockId>,
        del_edge_set: &BTreeSet<(BlockId, (u8, i64))>,
        del_map: &BTreeMap<InstId, DeletedRole>,
        visited: &mut BTreeSet<ValueId>,
        steps: &mut usize,
    ) -> Result<bool, ()> {
        *steps += 1;
        if *steps > 256 {
            return Err(());
        }
        let base = unwrap_cast(ir, v);
        if !visited.insert(base) {
            return Ok(false);
        }
        let Some(vd) = ir.value(base) else {
            return Err(());
        };
        let Some(di) = vd.def.inst() else {
            return Err(());
        };
        let Some(inst) = ir.inst(di) else {
            return Err(());
        };
        if deleted_blocks.contains(&inst.block) || del_map.contains_key(&di) {
            return Err(());
        }
        match inst.op {
            Op::InstanceGet { obj, field, .. } if field == f && is_val_alias(ir, obj, cont_val) => {
                Ok(true)
            }
            Op::Phi { args, .. } => {
                let Some(blk) = ir.block(inst.block) else {
                    return Err(());
                };
                let ops = ir.operands_of(args);
                let mut saw_edge = false;
                let mut saw_base = false;
                for (p, &arg_v) in blk.preds.iter().zip(ops) {
                    if deleted_blocks.contains(&p.block)
                        || del_edge_set.contains(&(p.block, edge_key(p.edge)))
                    {
                        continue;
                    }
                    saw_edge = true;
                    if trace(
                        ir,
                        arg_v,
                        f,
                        cont_val,
                        deleted_blocks,
                        del_edge_set,
                        del_map,
                        visited,
                        steps,
                    )? {
                        saw_base = true;
                    }
                }
                if saw_edge { Ok(saw_base) } else { Err(()) }
            }
            _ => Err(()),
        }
    }

    let mut visited = BTreeSet::new();
    let mut steps = 0usize;
    matches!(
        trace(
            ir,
            value,
            f,
            cont_val,
            deleted_blocks,
            del_edge_set,
            del_map,
            &mut visited,
            &mut steps,
        ),
        Ok(true)
    )
}

// ---------------------------------------------------------------------------
// Tail-call suspend function inversion
// ---------------------------------------------------------------------------

fn invert_tail_call(
    ir: &MethodIr,
    cx: &PlanCx<'_>,
) -> Result<Option<(MethodIr, Inversion)>, KotlinRefusal> {
    let program = cx.program();
    let runtime = cx.kotlin().runtime();
    let Some(&completion_val) = ir.params.last() else {
        return Ok(None);
    };

    // Unit-tail (b) machine-less builder (`if (r == S'') return r; return Unit`): drop the
    // exit test edge and `S''` so `kir_of` leaves the builder + probe tail before `return Unit`.
    match check_machineless_builder(ir, cx, completion_val) {
        Ok(Some(site)) => {
            if let Some(ut) = site.unit_tail {
                let deleted_edges = vec![(ut.test_block, ut.eq_edge)];
                let mut term_overrides = BTreeMap::new();
                term_overrides.insert(ut.test_block, Terminator::Goto(ut.ne_block));
                let deleted_blocks = compute_unreachable_without(ir, ir.entry, &deleted_edges)?;
                let mut del_map = BTreeMap::new();
                if !deleted_blocks.contains(&ut.test_block) {
                    del_map.insert(ut.s2_inst, DeletedRole::Sentinel);
                }
                let (new_ir, remap) = build_inverted_ir(
                    ir,
                    cx.program(),
                    ir.entry,
                    &BTreeSet::new(),
                    &deleted_blocks,
                    &del_map,
                    &term_overrides,
                    &BTreeMap::new(),
                )?;
                let inversion = Inversion {
                    deleted_edges,
                    deleted_blocks: deleted_blocks.into_iter().collect(),
                    deleted_insts: del_map.into_iter().collect(),
                    remap,
                };
                return Ok(Some((new_ir, inversion)));
            }
            return Ok(None);
        }
        Err(_) => return Ok(None),
        Ok(None) => {}
    }

    // Find any `If (r == S) return S/r` exit checks on suspend calls taking `completion_val`.
    let mut deleted_edges: Vec<(BlockId, EdgeKind)> = Vec::new();
    let mut term_overrides: BTreeMap<BlockId, Terminator> = BTreeMap::new();
    let mut exit_test_blocks: BTreeSet<BlockId> = BTreeSet::new();
    let mut matched_calls: BTreeSet<InstId> = BTreeSet::new();

    for (bi, blk) in ir.blocks.iter().enumerate() {
        let b = BlockId(u32::try_from(bi).unwrap_or(u32::MAX));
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
        let lhs_s = is_sentinel_val(ir, lhs, program, runtime);
        let rhs_s = is_sentinel_val(ir, rhs, program, runtime);
        if !(lhs_s ^ rhs_s) {
            continue;
        }
        let (r_val, s_val) = if rhs_s { (lhs, rhs) } else { (rhs, lhs) };
        let (eq_t, eq_edge, ne_t) = if cond == Cond::Eq {
            (then_, EdgeKind::IfTrue, else_)
        } else {
            (else_, EdgeKind::IfFalse, then_)
        };
        if is_probe_branch(ir, blk, eq_t, ne_t, completion_val, runtime, false) {
            continue;
        }
        if !is_sentinel_exit_branch(ir, eq_t, r_val, s_val, program, runtime) {
            // Not a tail-call exit check (e.g. user code or `suspendCoroutineUninterceptedOrReturn`).
            return Ok(None);
        }
        let Ok((call_ii, _)) = verify_suspension_producer(ir, cx, r_val, completion_val, None)
        else {
            return Ok(None);
        };
        deleted_edges.push((b, eq_edge));
        term_overrides.insert(b, Terminator::Goto(ne_t));
        exit_test_blocks.insert(b);
        matched_calls.insert(call_ii);
    }

    let has_dead_sentinel = deleted_edges.is_empty()
        && ir
            .insts
            .iter()
            .any(|inst| is_sentinel_op(&inst.op, program, runtime) && inst.op.dst().is_none());
    if deleted_edges.is_empty() && !has_dead_sentinel {
        // Pure tail-call (`return g(completion)`) or suspend function without points: no IR edits.
        return Ok(None);
    }

    // Verify `completion_val` only flows to matched suspend calls or `getContext()`.
    for (i, inst) in ir.insts.iter().enumerate() {
        let iid = InstId(u32::try_from(i).unwrap_or(u32::MAX));
        if !ir
            .uses_of(inst)
            .any(|u| unwrap_cast(ir, u) == completion_val)
        {
            continue;
        }
        match inst.op {
            Op::CheckCast { .. } => {}
            Op::Invoke {
                target: InvokeTarget::Method(callee),
                args,
                ..
            } => {
                let ops = ir.operands_of(args);
                let is_ctx = runtime.is_continuation_context_getter(callee) && ops.len() == 1;
                let cont_pos = suspend_call_cont_arg_pos(program, cx.kotlin(), callee, ops);
                let is_valid_suspend = (matched_calls.contains(&iid)
                    || check_suspend_callee_e6(cx, callee).is_ok())
                    && cont_pos.is_some_and(|pos| {
                        ops.iter().enumerate().all(|(idx, &u)| {
                            let is_comp = unwrap_cast(ir, u) == completion_val;
                            if idx == pos { is_comp } else { !is_comp }
                        })
                    });
                if !(is_ctx || is_valid_suspend) {
                    return Ok(None);
                }
            }
            _ => return Ok(None),
        }
    }

    deleted_edges.sort_by_key(|(b, _)| *b);
    deleted_edges.dedup();
    let deleted_blocks = compute_unreachable_without(ir, ir.entry, &deleted_edges)?;
    let del_edge_set: BTreeSet<(BlockId, (u8, i64))> = deleted_edges
        .iter()
        .map(|&(b, e)| (b, edge_key(e)))
        .collect();

    let mut del_map: BTreeMap<InstId, DeletedRole> = BTreeMap::new();
    for (i, inst) in ir.insts.iter().enumerate() {
        let iid = InstId(u32::try_from(i).unwrap_or(u32::MAX));
        if deleted_blocks.contains(&inst.block) {
            continue;
        }
        if is_sentinel_op(&inst.op, cx.program(), runtime) && inst.op.dst().is_none() {
            del_map.insert(iid, DeletedRole::Sentinel);
            continue;
        }
        if is_sentinel_op(&inst.op, cx.program(), runtime) {
            if let Some(dst) = inst.op.dst() {
                if !value_has_surviving_use(
                    ir,
                    dst,
                    &deleted_blocks,
                    &del_edge_set,
                    &exit_test_blocks,
                    &del_map,
                ) {
                    del_map.insert(iid, DeletedRole::Sentinel);
                }
            }
        }
    }

    let (new_ir, remap) = build_inverted_ir(
        ir,
        cx.program(),
        ir.entry,
        &BTreeSet::new(),
        &deleted_blocks,
        &del_map,
        &term_overrides,
        &BTreeMap::new(),
    )?;

    let inversion = Inversion {
        deleted_edges,
        deleted_blocks: deleted_blocks.into_iter().collect(),
        deleted_insts: del_map.into_iter().collect(),
        remap,
    };
    Ok(Some((new_ir, inversion)))
}

// ---------------------------------------------------------------------------
// Dense IR reconstruction with `IrBuilder::finish_with_remap`
// ---------------------------------------------------------------------------

/// A new edge `(new_pred, new_succ, edge discriminant)` of the inverted IR.
type EdgeKey = (BlockId, BlockId, (u8, i64));

#[allow(clippy::too_many_arguments)]
fn build_inverted_ir(
    ir: &MethodIr,
    program: &Program<'_>,
    kir_entry: BlockId,
    skipped_prologue_blocks: &BTreeSet<BlockId>,
    deleted_blocks: &BTreeSet<BlockId>,
    del_map: &BTreeMap<InstId, DeletedRole>,
    term_overrides: &BTreeMap<BlockId, Terminator>,
    value_subst: &BTreeMap<ValueId, ValueId>,
) -> Result<(MethodIr, dexrs_ir::Remap), KotlinRefusal> {
    let subst_val = |v: ValueId| -> ValueId { value_subst.get(&v).copied().unwrap_or(v) };

    // 1. Determine blocks reachable in `kir_of` starting from `kir_entry` using `term_overrides`.
    let mut kir_reachable: BTreeSet<BlockId> = BTreeSet::new();
    let mut queue: VecDeque<BlockId> = VecDeque::new();
    queue.push_back(kir_entry);
    let mut steps = 0usize;
    while let Some(b) = queue.pop_front() {
        steps += 1;
        if steps > MAX_CFG_STEPS {
            return Err(KotlinRefusal::new("budget"));
        }
        if skipped_prologue_blocks.contains(&b)
            || deleted_blocks.contains(&b)
            || !kir_reachable.insert(b)
        {
            continue;
        }
        let Some(blk) = ir.block(b) else { continue };
        let term = term_overrides.get(&b).copied().unwrap_or(blk.term);
        match term {
            Terminator::Goto(t) => queue.push_back(t),
            Terminator::If { then_, else_, .. } => {
                queue.push_back(then_);
                queue.push_back(else_);
            }
            Terminator::Switch { table, default, .. } => {
                if let Some(sw) = ir.switch_table(table) {
                    for c in &sw.cases {
                        queue.push_back(c.target);
                    }
                }
                queue.push_back(default);
            }
            Terminator::Return(_) | Terminator::Throw(_) | Terminator::Unreachable => {}
        }
        for c in &blk.catches {
            if !deleted_blocks.contains(&c.handler) && !skipped_prologue_blocks.contains(&c.handler)
            {
                queue.push_back(c.handler);
            }
        }
    }

    if kir_reachable.is_empty() {
        return Err(KotlinRefusal::new("coroutine: empty inverted CFG"));
    }

    // Check if any block in `kir_reachable` jumps back to `kir_entry` (so we need an empty
    // synthetic fallthrough entry block to satisfy IR Invariant 4: entry has 0 predecessors).
    let entry_has_preds = kir_reachable.iter().any(|&b| {
        let Some(blk) = ir.block(b) else { return false };
        let term = term_overrides.get(&b).copied().unwrap_or(blk.term);
        let term_hits = match term {
            Terminator::Goto(t) => t == kir_entry,
            Terminator::If { then_, else_, .. } => then_ == kir_entry || else_ == kir_entry,
            Terminator::Switch { table, default, .. } => {
                default == kir_entry
                    || ir
                        .switch_table(table)
                        .is_some_and(|sw| sw.cases.iter().any(|c| c.target == kir_entry))
            }
            Terminator::Return(_) | Terminator::Throw(_) | Terminator::Unreachable => false,
        };
        term_hits || blk.catches.iter().any(|c| c.handler == kir_entry)
    });

    // Check if any `Const` defined in `skipped_prologue_blocks` is used in `kir_reachable`!
    // If so, we hoist it into `kir_entry` (keeping its exact `ValueId` and `InstId`!).
    let mut hoisted_prologue_consts: BTreeSet<InstId> = BTreeSet::new();
    if !skipped_prologue_blocks.is_empty() {
        let mut used_in_kir: BTreeSet<ValueId> = BTreeSet::new();
        for &b in &kir_reachable {
            let Some(blk) = ir.block(b) else { continue };
            for &ii in &blk.insts {
                if del_map.contains_key(&ii) {
                    continue;
                }
                let Some(inst) = ir.inst(ii) else { continue };
                if let Op::Phi { args, .. } = inst.op {
                    for (p, &v) in blk.preds.iter().zip(ir.operands_of(args)) {
                        if kir_reachable.contains(&p.block) {
                            used_in_kir.insert(subst_val(v));
                        }
                    }
                } else {
                    for u in ir.uses_of(inst) {
                        used_in_kir.insert(subst_val(u));
                    }
                }
            }
            let term = term_overrides.get(&b).copied().unwrap_or(blk.term);
            for u in term.uses().into_iter().flatten() {
                used_in_kir.insert(subst_val(u));
            }
        }
        for &pb in skipped_prologue_blocks {
            if let Some(blk) = ir.block(pb) {
                for &ii in &blk.insts {
                    if let Some(inst) = ir.inst(ii) {
                        if let Op::Const { dst, .. } = inst.op {
                            if used_in_kir.contains(&dst) {
                                hoisted_prologue_consts.insert(ii);
                            }
                        }
                    }
                }
            }
        }
    }

    // Pre-compute surviving incoming catch types per handler block so we give each surviving
    // handler's `Op::Exception` the exact `TypeHint` `verify_with` requires.
    let mut handler_catches: BTreeMap<BlockId, BTreeSet<Option<TypeId>>> = BTreeMap::new();
    for &b in &kir_reachable {
        let Some(blk) = ir.block(b) else { continue };
        for c in &blk.catches {
            if kir_reachable.contains(&c.handler) {
                handler_catches.entry(c.handler).or_default().insert(c.ty);
            }
        }
    }
    let throwable_ty = program.throwable_type();
    let mut exc_value_hint_override: BTreeMap<ValueId, TypeHint> = BTreeMap::new();
    for (&h, types) in &handler_catches {
        if let Some(blk) = ir.block(h) {
            for &ii in &blk.insts {
                if let Some(inst) = ir.inst(ii) {
                    if let Op::Exception { dst } = inst.op {
                        let hint = if types.len() == 1 {
                            match types.iter().next().copied().flatten() {
                                Some(t) => TypeHint::Exact(t),
                                None => TypeHint::Exact(throwable_ty),
                            }
                        } else {
                            TypeHint::Ref
                        };
                        exc_value_hint_override.insert(dst, hint);
                    }
                }
            }
        }
    }

    // Check if any non-prologue instruction from `ir.entry` survived deletion (R8-hoisted into
    // `ir.entry` before `instanceof C`). Whenever present, always emit a dedicated catch-free
    // `synthetic_entry` block so hoisted instructions never move into a catch-bearing
    // `new_kir_entry` and always execute strictly before `kir_entry`'s instructions regardless
    // of `InstId` ordering.
    let has_hoisted_entry = skipped_prologue_blocks.contains(&ir.entry)
        && ir
            .block(ir.entry)
            .is_some_and(|blk| blk.insts.iter().any(|ii| !del_map.contains_key(ii)));

    let has_synthetic_code = has_hoisted_entry || !hoisted_prologue_consts.is_empty();
    let need_synthetic_entry = entry_has_preds || has_synthetic_code;

    // 2. Initialize `IrBuilder` and copy auxiliary tables (`texts`, `externs`, `extern_fields`,
    //    `array_data`).
    let mut builder = IrBuilder::new(ir.method, ir.meta.clone());
    builder.reserve(
        kir_reachable.len() + usize::from(need_synthetic_entry),
        ir.insts.len(),
        ir.values.len(),
    );
    for t in &ir.texts {
        builder.add_text(t.clone());
    }
    for e in &ir.externs {
        builder.add_extern(e.clone());
    }
    for ef in &ir.extern_fields {
        builder.add_extern_field(ef.clone());
    }
    for ad in &ir.array_data {
        builder.add_array_data(ad.clone());
    }

    // Create blocks: `entry` first!
    let mut old_to_new: BTreeMap<BlockId, BlockId> = BTreeMap::new();
    let kir_entry_start = ir
        .block(kir_entry)
        .map_or(dexrs_model::CodeUnit(0), |b| b.start);
    let synthetic_entry = if need_synthetic_entry {
        let syn_start = if has_synthetic_code {
            let kir_starts: BTreeSet<dexrs_model::CodeUnit> = kir_reachable
                .iter()
                .filter_map(|&b| ir.block(b).map(|blk| blk.start))
                .collect();
            let entry_start = ir
                .block(ir.entry)
                .map(|b| b.start)
                .filter(|s| skipped_prologue_blocks.contains(&ir.entry) && !kir_starts.contains(s));
            entry_start
                .or_else(|| {
                    skipped_prologue_blocks
                        .iter()
                        .filter_map(|&pb| ir.block(pb).map(|b| b.start))
                        .find(|s| !kir_starts.contains(s))
                })
                .unwrap_or(kir_entry_start)
        } else {
            kir_entry_start
        };
        Some(builder.new_block(syn_start))
    } else {
        None
    };
    let new_kir_entry = builder.new_block(kir_entry_start);
    old_to_new.insert(kir_entry, new_kir_entry);
    for &b in &kir_reachable {
        if b == kir_entry {
            continue;
        }
        let start = ir
            .block(b)
            .map_or(dexrs_model::CodeUnit(0), |blk| blk.start);
        old_to_new.insert(b, builder.new_block(start));
    }
    let dummy_block = synthetic_entry.unwrap_or(new_kir_entry);

    // 3. Allocate all `ir.values.len()` values in exact index order so builder `ValueId`s match
    //    `ir_of` `ValueId`s 1-to-1!
    let mut old_to_bval: Vec<ValueId> = Vec::with_capacity(ir.values.len());
    for (i, v) in ir.values.iter().enumerate() {
        let old_v = ValueId(u32::try_from(i).unwrap_or(u32::MAX));
        let hint = exc_value_hint_override
            .get(&old_v)
            .copied()
            .unwrap_or(v.hint);
        let bv = if matches!(v.def, dexrs_ir::Def::Param(_)) {
            builder.new_param(hint)
        } else {
            builder.new_value(hint)
        };
        old_to_bval.push(bv);
    }
    let map_v = |old_v: ValueId| -> ValueId {
        let sv = subst_val(old_v);
        old_to_bval.get(sv.index()).copied().unwrap_or(sv)
    };
    let raw_v =
        |old_v: ValueId| -> ValueId { old_to_bval.get(old_v.index()).copied().unwrap_or(old_v) };

    // 4. Push all `ir.insts.len()` instructions in exact `0..ir.insts.len()` order so builder
    //    `InstId`s match `ir_of` `InstId`s 1-to-1 (making `finish_with_remap`'s `Remap` index
    //    directly by `ir_of`'s `InstId` and `ValueId`!).
    let mut surviving_phis: Vec<(InstId, InstId, BlockId, BlockId)> = Vec::new();
    for (i, inst) in ir.insts.iter().enumerate() {
        let old_ii = InstId(u32::try_from(i).unwrap_or(u32::MAX));
        let hoisted_entry = skipped_prologue_blocks.contains(&inst.block)
            && inst.block == ir.entry
            && !del_map.contains_key(&old_ii);
        let hoisted_const = hoisted_prologue_consts.contains(&old_ii);
        let alive = hoisted_entry
            || hoisted_const
            || (kir_reachable.contains(&inst.block) && !del_map.contains_key(&old_ii));

        if !alive {
            // Push a dummy removed instruction so `InstId` numbering stays 1:1 with `ir_of`,
            // defining `dst` (if any) with a removed instruction so `finish_with_remap` maps
            // `old_v -> None` and `old_ii -> None`.
            let placeholder = if let Some(dst) = inst.op.dst() {
                Op::Const {
                    dst: raw_v(dst),
                    value: ConstValue::I32(0),
                }
            } else {
                Op::MonitorEnter {
                    obj: raw_v(ir.params.first().copied().unwrap_or(ValueId(0))),
                }
            };
            let bii = builder.push_inst(dummy_block, placeholder, kir_entry_start);
            builder.remove_inst(bii);
            continue;
        }

        let target_block = if hoisted_entry || hoisted_const {
            synthetic_entry.unwrap_or(new_kir_entry)
        } else {
            old_to_new.get(&inst.block).copied().unwrap_or(dummy_block)
        };
        let at = if hoisted_const && !hoisted_entry {
            kir_entry_start
        } else {
            inst.at
        };

        if let Op::Phi { dst, .. } = inst.op {
            let bii = builder.push_inst(
                target_block,
                Op::Phi {
                    dst: raw_v(dst),
                    args: Operands::EMPTY,
                },
                at,
            );
            surviving_phis.push((old_ii, bii, inst.block, target_block));
            continue;
        }

        let op = remap_op(ir, &mut builder, inst.op, &map_v, &raw_v);
        builder.push_inst(target_block, op, at);
    }

    // 5. Emit terminators and catches for all surviving blocks, tracking `(new_pred, new_edge) ->
    //    (old_pred, old_edge)` for exact phi-arg alignment!
    let mut edge_origin: BTreeMap<EdgeKey, (BlockId, EdgeKind)> = BTreeMap::new();
    if let Some(syn) = synthetic_entry {
        builder.set_term(syn, Terminator::Goto(new_kir_entry), None);
    }
    // An edge of a kept block leads to a kept block, or into the skipped prologue (whose
    // code the kir entry starts); an edge into a deleted block is refused, never redirected.
    let map_target = |t: BlockId| -> Result<BlockId, KotlinRefusal> {
        if let Some(&nt) = old_to_new.get(&t) {
            Ok(nt)
        } else if skipped_prologue_blocks.contains(&t) {
            Ok(new_kir_entry)
        } else {
            Err(KotlinRefusal::new("coroutine: edge into deleted block"))
        }
    };
    for &old_b in &kir_reachable {
        let Some(&new_b) = old_to_new.get(&old_b) else {
            continue;
        };
        let Some(blk) = ir.block(old_b) else { continue };
        let orig_term = blk.term;
        let term = term_overrides.get(&old_b).copied().unwrap_or(orig_term);
        let new_term = match term {
            Terminator::Goto(t) => {
                let nt = map_target(t)?;
                // Record what original edge in `old_b` led to `t`.
                let orig_edge = blk
                    .succs
                    .iter()
                    .find(|s| s.block == t && !s.edge.is_catch())
                    .map_or(EdgeKind::Jump, |s| s.edge);
                let new_edge = if blk.term_at.is_some() {
                    EdgeKind::Jump
                } else {
                    EdgeKind::Fallthrough
                };
                edge_origin.insert((new_b, nt, edge_key(new_edge)), (old_b, orig_edge));
                Terminator::Goto(nt)
            }
            Terminator::If {
                cond,
                lhs,
                rhs,
                then_,
                else_,
            } => {
                let nt = map_target(then_)?;
                let ne = map_target(else_)?;
                edge_origin.insert(
                    (new_b, nt, edge_key(EdgeKind::IfTrue)),
                    (old_b, EdgeKind::IfTrue),
                );
                edge_origin.insert(
                    (new_b, ne, edge_key(EdgeKind::IfFalse)),
                    (old_b, EdgeKind::IfFalse),
                );
                Terminator::If {
                    cond,
                    lhs: map_v(lhs),
                    rhs: rhs.map(map_v),
                    then_: nt,
                    else_: ne,
                }
            }
            Terminator::Switch {
                key,
                table,
                default,
            } => {
                let nd = map_target(default)?;
                edge_origin.insert(
                    (new_b, nd, edge_key(EdgeKind::SwitchDefault)),
                    (old_b, EdgeKind::SwitchDefault),
                );
                let new_cases: Vec<SwitchCase> = ir
                    .switch_table(table)
                    .map(|sw| {
                        sw.cases
                            .iter()
                            .filter_map(|c| {
                                let nt = old_to_new.get(&c.target).copied()?;
                                edge_origin.insert(
                                    (new_b, nt, edge_key(EdgeKind::Switch(c.key))),
                                    (old_b, EdgeKind::Switch(c.key)),
                                );
                                Some(SwitchCase {
                                    key: c.key,
                                    target: nt,
                                })
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                let new_table = builder.add_switch_table(SwitchTable { cases: new_cases });
                Terminator::Switch {
                    key: map_v(key),
                    table: new_table,
                    default: nd,
                }
            }
            Terminator::Return(v) => Terminator::Return(v.map(map_v)),
            Terminator::Throw(v) => Terminator::Throw(map_v(v)),
            Terminator::Unreachable => Terminator::Unreachable,
        };
        builder.set_term(new_b, new_term, blk.term_at);

        for Catch { ty, handler } in &blk.catches {
            if let Some(&nh) = old_to_new.get(handler) {
                builder.add_catch(new_b, *ty, nh);
                edge_origin.insert(
                    (new_b, nh, edge_key(EdgeKind::Catch(*ty))),
                    (old_b, EdgeKind::Catch(*ty)),
                );
            }
        }
    }

    // 6. Populate phi arguments in `builder.preds(new_b)` order!
    let mut live_phis: Vec<(InstId, ValueId)> = Vec::new();
    for &(old_ii, bii, old_b, new_b) in &surviving_phis {
        let Some(old_blk) = ir.block(old_b) else {
            continue;
        };
        let Some(old_inst) = ir.inst(old_ii) else {
            continue;
        };
        let Op::Phi { dst, args } = old_inst.op else {
            continue;
        };
        let old_ops = ir.operands_of(args);
        let new_preds = builder.preds(new_b).to_vec();
        let mut new_args = Vec::with_capacity(new_preds.len());
        for pred in &new_preds {
            let (orig_pred_b, orig_edge) = edge_origin
                .get(&(pred.block, new_b, edge_key(pred.edge)))
                .copied()
                .ok_or_else(|| KotlinRefusal::new("coroutine: phi predecessor mismatch"))?;
            let val = old_blk
                .preds
                .iter()
                .zip(old_ops)
                .find(|(p, _)| p.block == orig_pred_b && p.edge == orig_edge)
                .map(|(_, &v)| map_v(v))
                .ok_or_else(|| KotlinRefusal::new("coroutine: phi operand missing"))?;
            new_args.push(val);
        }
        builder.set_phi_args(bii, &new_args);
        live_phis.push((bii, raw_v(dst)));
    }

    // 7. Collapse trivial phis (fixpoint) — e.g. every `L_j` join phi whose resume edge was cut!
    loop {
        if !charge_work((live_phis.len() as u64).saturating_add(1)) {
            return Err(KotlinRefusal::new("budget"));
        }
        let mut collapsed = false;
        live_phis.retain(|&(bii, dst)| {
            let Some(args) = builder.phi_args(bii).map(<[ValueId]>::to_vec) else {
                return false;
            };
            let mut unique: Option<ValueId> = None;
            for v in args {
                let r = builder.resolve(v);
                if r == dst {
                    continue;
                }
                match unique {
                    None => unique = Some(r),
                    Some(prev) if prev == r => {}
                    Some(_) => return true,
                }
            }
            if let Some(rep) = unique {
                builder.replace_phi(bii, rep);
                collapsed = true;
                false
            } else {
                true
            }
        });
        if !collapsed {
            break;
        }
    }

    // 8. Copy local bindings (finish_with_remap drops removed values and follows phi forwards).
    //    A binding of `this` to a local in another register than `this`'s own (d8's copy of
    //    `p0` that a resumed state reloads into a register later reused, debug name `this`)
    //    names a dead copy once the state switch is gone; keeping it would bind the receiver
    //    to the register's later variable (`val squares = this as ReceiveChannel`).
    let is_instance = program
        .method_def(ir.method)
        .and_then(|(c, i)| c.methods.get(i))
        .is_some_and(|md| !md.access.is_static());
    let this_val = ir.params.first().copied().filter(|_| is_instance);
    let this_reg = ir.meta.registers.checked_sub(ir.meta.ins);
    for b in &ir.local_bindings {
        let copy_of_this = this_val
            .is_some_and(|t| builder.resolve(map_v(b.value)) == builder.resolve(map_v(t)))
            && ir
                .local(b.local)
                .zip(this_reg)
                .is_some_and(|(lr, reg)| lr.reg != reg);
        if copy_of_this {
            continue;
        }
        builder.bind_local(b.local, map_v(b.value), b.at);
    }
    builder.set_locals_ended(ir.locals_ended);

    builder
        .finish_with_remap()
        .map_err(|_| KotlinRefusal::new("coroutine: IR rebuild failed"))
}

fn remap_op(
    ir: &MethodIr,
    builder: &mut IrBuilder,
    op: Op,
    map_v: &dyn Fn(ValueId) -> ValueId,
    raw_v: &dyn Fn(ValueId) -> ValueId,
) -> Op {
    match op {
        Op::Const { dst, value } => Op::Const {
            dst: raw_v(dst),
            value,
        },
        Op::Phi { dst, .. } => Op::Phi {
            dst: raw_v(dst),
            args: Operands::EMPTY,
        },
        Op::Exception { dst } => Op::Exception { dst: raw_v(dst) },
        Op::Unary { dst, op, src } => Op::Unary {
            dst: raw_v(dst),
            op,
            src: map_v(src),
        },
        Op::Binary {
            dst,
            op,
            kind,
            lhs,
            rhs,
        } => Op::Binary {
            dst: raw_v(dst),
            op,
            kind,
            lhs: map_v(lhs),
            rhs: map_v(rhs),
        },
        Op::Compare { dst, op, lhs, rhs } => Op::Compare {
            dst: raw_v(dst),
            op,
            lhs: map_v(lhs),
            rhs: map_v(rhs),
        },
        Op::InstanceOf { dst, obj, ty } => Op::InstanceOf {
            dst: raw_v(dst),
            obj: map_v(obj),
            ty,
        },
        Op::CheckCast { dst, obj, ty } => Op::CheckCast {
            dst: raw_v(dst),
            obj: map_v(obj),
            ty,
        },
        Op::ArrayLength { dst, array } => Op::ArrayLength {
            dst: raw_v(dst),
            array: map_v(array),
        },
        Op::NewInstance { dst, ty } => Op::NewInstance {
            dst: raw_v(dst),
            ty,
        },
        Op::NewArray { dst, ty, len } => Op::NewArray {
            dst: raw_v(dst),
            ty,
            len: map_v(len),
        },
        Op::FilledNewArray { dst, ty, elems } => {
            let mapped: Vec<ValueId> = ir.operands_of(elems).iter().map(|&v| map_v(v)).collect();
            let new_elems = builder.operands(&mapped);
            Op::FilledNewArray {
                dst: dst.map(raw_v),
                ty,
                elems: new_elems,
            }
        }
        Op::FillArrayData { array, data } => Op::FillArrayData {
            array: map_v(array),
            data,
        },
        Op::ArrayGet {
            dst,
            kind,
            array,
            index,
        } => Op::ArrayGet {
            dst: raw_v(dst),
            kind,
            array: map_v(array),
            index: map_v(index),
        },
        Op::ArrayPut {
            kind,
            array,
            index,
            value,
        } => Op::ArrayPut {
            kind,
            array: map_v(array),
            index: map_v(index),
            value: map_v(value),
        },
        Op::InstanceGet {
            dst,
            kind,
            obj,
            field,
        } => Op::InstanceGet {
            dst: raw_v(dst),
            kind,
            obj: map_v(obj),
            field,
        },
        Op::InstancePut {
            kind,
            obj,
            field,
            value,
        } => Op::InstancePut {
            kind,
            obj: map_v(obj),
            field,
            value: map_v(value),
        },
        Op::StaticGet { dst, kind, field } => Op::StaticGet {
            dst: raw_v(dst),
            kind,
            field,
        },
        Op::StaticPut { kind, field, value } => Op::StaticPut {
            kind,
            field,
            value: map_v(value),
        },
        Op::Invoke {
            dst,
            kind,
            target,
            args,
        } => {
            let mapped: Vec<ValueId> = ir.operands_of(args).iter().map(|&v| map_v(v)).collect();
            let new_args = builder.operands(&mapped);
            Op::Invoke {
                dst: dst.map(raw_v),
                kind,
                target,
                args: new_args,
            }
        }
        Op::MonitorEnter { obj } => Op::MonitorEnter { obj: map_v(obj) },
        Op::MonitorExit { obj } => Op::MonitorExit { obj: map_v(obj) },
    }
}
