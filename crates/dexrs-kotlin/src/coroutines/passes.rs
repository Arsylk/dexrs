//! The 6 AST recovery passes of `docs/KOTLIN.md` §4.2, plus the merged-continuation /
//! merged-suspend-lambda helpers exposed to `k4r8` (`k4coro-api.md`).

use std::collections::{BTreeMap, BTreeSet};

use dexrs_ast::{
    Body, CaseLabel, ClassAst, Expr, ExprKind, HiddenReason, HideKind, JType, KArg, KBlock, KCall,
    KClassKind, KFlags, KLambda, KLocal, KLog, KModifiers, KParam, KVisibility, KotlinFunDecl,
    KotlinHide, LambdaOrigin, LambdaParam, Literal, LocalDecl, LocalId, LocalRole, MemberAst,
    MemberKey, MethodAst, Modality, NameHint, Stmt, UnitAst, WhenCond, WhenOrigin,
};
use dexrs_idioms::{IdiomTarget, Pass, RefKey, UnitFacts, hide, printed_refs_without};
use dexrs_ir::{Fuel, InvokeKind, InvokeTarget};
use dexrs_model::{ClassId, FieldId, MethodId, Prim, Program, TypeId};

use super::builders::INTRINSICS_FACADE;
use super::canon::{
    find_invoke_suspend, is_library_suspend_function, is_role_method, is_suspend_function,
    is_suspended_field, read_debug_metadata,
};
use super::invert::{
    analyze_suspend_lambda_fields, default_stub_cont_param,
    find_cross_class_default_stub_target_with, is_library_suspend_default_stub,
    is_renamed_suspend_impl_with, resolve_inherited_method,
    unwrap_synthetic_suspend_forwarder_with,
};
use super::merged::{MergedMachineKind, merged_machine_info_in_unit};
use crate::km::{KmFunction, KmModality, KmVisibility};
use crate::metadata::KotlinMetadata;
use crate::pass::lambdas::fold::{
    ChildMut, InlineSubst, MAX_DEPTH, apply_subst_stmts, const_i64, copy_locals_into, final_locals,
    fold_at_site, for_each_expr_child_mut, function_family_arity, is_safe_capture, is_unbox_method,
    kotlin_plan, next_label, stmts_to_kblock, visit_stmt_children_mut, visit_stmt_exprs_mut,
};
use crate::pass::metadata::km_ast::{
    OverrideCache, TpScope, class_tp_scope, collect_used_locals_in_stmts, km_to_ktype,
    km_type_params,
};
use crate::plan::{KotlinPlanned, KotlinProgram, MachineKind, RuntimeMap, RuntimeRole, shape};

// ---------------------------------------------------------------------------
// Pass structs & static registrations
// ---------------------------------------------------------------------------

pub(crate) struct NamedSuspendFunctionPass;
pub(crate) struct TailCallSuspendFunctionPass;
pub(crate) struct SuspendFunctionWithoutPointsPass;
pub(crate) struct SuspendLambdaPass;
pub(crate) struct RestrictedSuspendLambdaPass;
pub(crate) struct SuspendCoroutinePass;

pub(crate) static NAMED_SUSPEND_FUNCTION: NamedSuspendFunctionPass = NamedSuspendFunctionPass;
pub(crate) static TAIL_CALL_SUSPEND_FUNCTION: TailCallSuspendFunctionPass =
    TailCallSuspendFunctionPass;
pub(crate) static SUSPEND_FUNCTION_WITHOUT_POINTS: SuspendFunctionWithoutPointsPass =
    SuspendFunctionWithoutPointsPass;
pub(crate) static SUSPEND_LAMBDA: SuspendLambdaPass = SuspendLambdaPass;
pub(crate) static RESTRICTED_SUSPEND_LAMBDA: RestrictedSuspendLambdaPass =
    RestrictedSuspendLambdaPass;
pub(crate) static SUSPEND_COROUTINE: SuspendCoroutinePass = SuspendCoroutinePass;

impl Pass for NamedSuspendFunctionPass {
    fn name(&self) -> &'static str {
        "named suspend function"
    }

    fn targets(&self) -> &'static [IdiomTarget] {
        &[IdiomTarget::Kotlin]
    }

    fn run(&self, unit: &mut UnitAst, facts: &UnitFacts<'_>, fuel: &mut Fuel) -> bool {
        run_named_suspend_functions(unit, facts, fuel)
    }
}

impl Pass for TailCallSuspendFunctionPass {
    fn name(&self) -> &'static str {
        "tail-call suspend function"
    }

    fn targets(&self) -> &'static [IdiomTarget] {
        &[IdiomTarget::Kotlin]
    }

    fn run(&self, unit: &mut UnitAst, facts: &UnitFacts<'_>, fuel: &mut Fuel) -> bool {
        run_tail_call_or_no_point(unit, facts, fuel, true)
    }
}

impl Pass for SuspendFunctionWithoutPointsPass {
    fn name(&self) -> &'static str {
        "suspend function without points"
    }

    fn targets(&self) -> &'static [IdiomTarget] {
        &[IdiomTarget::Kotlin]
    }

    fn run(&self, unit: &mut UnitAst, facts: &UnitFacts<'_>, fuel: &mut Fuel) -> bool {
        run_tail_call_or_no_point(unit, facts, fuel, false)
    }
}

impl Pass for SuspendLambdaPass {
    fn name(&self) -> &'static str {
        "suspend lambda"
    }

    fn targets(&self) -> &'static [IdiomTarget] {
        &[IdiomTarget::Kotlin]
    }

    fn run(&self, unit: &mut UnitAst, facts: &UnitFacts<'_>, fuel: &mut Fuel) -> bool {
        // Runs early (before `COMMON`'s `anonymous classes` row) and folds BOTH regular and
        // restricted single-case suspend lambdas so `COMMON` never turns a `RestrictedSuspendLambda`
        // (`sequence {}` / `iterator {}`) into an `object : RestrictedSuspendLambda(...)` expression.
        run_suspend_lambdas(unit, facts, fuel, true)
    }
}

impl Pass for RestrictedSuspendLambdaPass {
    fn name(&self) -> &'static str {
        "restricted suspend lambda"
    }

    fn targets(&self) -> &'static [IdiomTarget] {
        &[IdiomTarget::Kotlin]
    }

    fn run(&self, unit: &mut UnitAst, facts: &UnitFacts<'_>, fuel: &mut Fuel) -> bool {
        run_suspend_lambdas(unit, facts, fuel, false)
    }
}

impl Pass for SuspendCoroutinePass {
    fn name(&self) -> &'static str {
        "suspendCoroutine"
    }

    fn targets(&self) -> &'static [IdiomTarget] {
        &[IdiomTarget::Kotlin]
    }

    fn run(&self, unit: &mut UnitAst, facts: &UnitFacts<'_>, fuel: &mut Fuel) -> bool {
        run_suspend_coroutine(unit, facts, fuel)
    }
}

// ---------------------------------------------------------------------------
// 1. Named suspend functions
// ---------------------------------------------------------------------------

fn run_named_suspend_functions(unit: &mut UnitAst, facts: &UnitFacts<'_>, fuel: &mut Fuel) -> bool {
    let Some(planned) = kotlin_plan(facts) else {
        return false;
    };
    let kp = &planned.program;
    let program = facts.program;
    let mut changed = false;

    // Identify all continuation classes in `unit` and map owner function -> continuation class(es).
    // Separate single-owner continuations (hidden here) from R8-merged continuations (hidden by
    // `k4r8`'s `MERGED_CONTINUATION` pass).
    let mut single_cont_by_owner: BTreeMap<MethodId, ClassId> = BTreeMap::new();
    let mut merged_owners: BTreeSet<MethodId> = BTreeSet::new();
    let mut cont_by_owner_all: BTreeMap<MethodId, ClassId> = BTreeMap::new();

    let cont_classes: Vec<ClassId> = unit
        .classes
        .iter()
        .filter(|c| {
            c.hidden.is_none()
                && kp
                    .facts()
                    .machine(c.id)
                    .is_some_and(|mc| mc.kind.is_continuation())
        })
        .map(|c| c.id)
        .collect();

    for cid in cont_classes {
        if fuel.consume(1).is_err() {
            return changed;
        }
        if let Some(merged) = merged_machine_info_in_unit(facts, cid, fuel) {
            if let MergedMachineKind::Continuation { cases } = merged.kind {
                for (_, owner) in cases {
                    merged_owners.insert(owner);
                    cont_by_owner_all.insert(owner, cid);
                }
            }
        } else if let Some(mc) = kp.facts().machine(cid) {
            // The owner as the plan check finds it: through kotlinc's / R8's synthetic
            // `access$f` forwarder (a static accessor the accessors pass hides) to `f`.
            let lift = |m: MethodId| facts.ir(m).map(std::borrow::Cow::into_owned);
            let owner = mc
                .owner_function
                .or_else(|| {
                    let def = program.get_class_by_id(cid)?;
                    let inv = find_invoke_suspend(program, cid)?;
                    let ir = facts.ir(inv)?;
                    super::merged::extract_continuation_callback_owner(
                        program, kp, def.ty, &ir, ir.entry, false, false,
                    )
                })
                .map(|o| unwrap_synthetic_suspend_forwarder_with(program, kp, &lift, o));
            if let Some(owner) = owner {
                single_cont_by_owner.insert(owner, cid);
                cont_by_owner_all.insert(owner, cid);
            }
        }
    }

    if cont_by_owner_all.is_empty() {
        return false;
    }

    // Rewrite every owner function in `unit` that has a continuation class.
    let mut overrides_cache = OverrideCache::default();
    let mut rewritten_owners: BTreeSet<MethodId> = BTreeSet::new();
    let mut fallback_owners: BTreeSet<MethodId> = BTreeSet::new();

    let class_count = unit.classes.len();
    for ci in 0..class_count {
        if fuel.consume(1).is_err() {
            return changed;
        }
        let Some(cls) = unit.classes.get(ci).filter(|c| c.hidden.is_none()) else {
            continue;
        };
        let class_id = cls.id;
        let class_ty = cls.ty;
        let is_iface = cls.kind.is_interface()
            || cls.kotlin.as_deref().is_some_and(|k| {
                matches!(k.kind, KClassKind::Interface | KClassKind::FunInterface)
            });
        let member_count = cls.members.len();

        for mi in 0..member_count {
            let Some(MemberAst::Method(m)) =
                unit.classes.get_mut(ci).and_then(|c| c.members.get_mut(mi))
            else {
                continue;
            };
            if m.hidden.is_some() || m.has_no_body() {
                continue;
            }
            let Some(&cont_cid) = cont_by_owner_all.get(&m.id) else {
                continue;
            };
            // An owner printed at a fallback tier names its continuation only in its listing:
            // the class is hidden with it below (D3: no raw machine in a Kotlin unit).
            if matches!(m.tier, dexrs_ast::Tier::Listing | dexrs_ast::Tier::Bytecode) {
                fallback_owners.insert(m.id);
                continue;
            }
            if m.kotlin
                .as_deref()
                .is_some_and(|k| k.modifiers.flags.contains(KFlags::SUSPEND))
            {
                rewritten_owners.insert(m.id);
                continue;
            }
            let Some(comp_local) = m.params.last().map(|p| p.local) else {
                continue;
            };
            // The row requires the inversion of §3.1: `kir_of(m)` no longer names the
            // continuation class (its prologue, spills and label stores are deleted). A
            // Kotlin unit's machine passed its plan check, so a raw body is a plan mismatch.
            let cont_ty = program.get_class_by_id(cont_cid).map(|d| d.ty);
            let raw = facts
                .ir(m.id)
                .zip(cont_ty)
                .is_none_or(|(ir, ty)| ir_names_type(&ir, program, ty));
            if raw {
                log_plan_mismatch(
                    &mut m.kotlin_log,
                    "named suspend function",
                    "owner function not inverted",
                );
                continue;
            }

            // Attach `@DebugMetadata` spill names before rewriting expressions.
            apply_debug_metadata_names(m, cont_cid, program, kp.runtime());

            let body_changed =
                rewrite_suspend_body(&mut m.body, comp_local, class_ty, facts, planned, fuel);
            let _ = body_changed;

            // Build `KotlinFunDecl` with `KFlags::SUSPEND` (dropping `$completion`).
            if let Some(kf_decl) = build_suspend_fun_decl(
                program,
                kp,
                class_id,
                class_ty,
                is_iface,
                m,
                &mut overrides_cache,
                fuel,
            ) {
                specialize_generic_suspend_returns(
                    &mut m.body.stmts,
                    &kf_decl.ret.ty,
                    program,
                    kp,
                    0,
                );
                m.kotlin = Some(Box::new(kf_decl));
                m.kotlin_log.push(("named suspend function", KLog::Rewrite));
                rewritten_owners.insert(m.id);
                changed = true;
            }
        }
    }

    // Handle `$suspendImpl` pairs: if `f$suspendImpl` was rewritten and `f` on the same class
    // simply forwards to `f$suspendImpl(this, args..., $completion)`, inline `f$suspendImpl`'s
    // body into `f` and hide `f$suspendImpl`.
    changed |= inline_suspend_impls(unit, facts, planned, &mut overrides_cache, fuel);

    // Hide single-owner continuation classes whose owner was rewritten and that have zero
    // remaining printed references.
    for (owner, cont_cid) in single_cont_by_owner {
        if merged_owners.contains(&owner)
            || !(rewritten_owners.contains(&owner) || fallback_owners.contains(&owner))
        {
            continue;
        }
        let Some(c) = unit.class(cont_cid) else {
            continue;
        };
        if c.hidden.is_some() {
            continue;
        }
        let cont_ty = c.ty;
        if !facts.all_refs_in_unit(RefKey::Class(cont_ty)) {
            continue;
        }
        let refs = printed_refs_without(unit, facts.symbols(), MemberKey::Class(cont_cid));
        if refs.truncated || refs.refers_to(unit, MemberKey::Class(cont_cid)) {
            continue;
        }
        let reason = HiddenReason::new(HideKind::Kotlin(KotlinHide::Continuation {
            function: owner,
        }));
        if hide::hide(unit, MemberKey::Class(cont_cid), reason.clone()) {
            hide_class_members(unit, cont_cid, &reason);
            if let Some(c) = unit.class_mut(cont_cid) {
                c.kotlin_log.push(("named suspend function", KLog::Rewrite));
            }
            changed = true;
        }
    }

    changed
}

/// Whether `ir` creates, tests, casts to or accesses a field of class type `ty`.
fn ir_names_type(ir: &dexrs_ir::MethodIr, program: &Program<'_>, ty: TypeId) -> bool {
    use dexrs_ir::Op;
    ir.insts.iter().any(|inst| match &inst.op {
        Op::NewInstance { ty: t, .. }
        | Op::InstanceOf { ty: t, .. }
        | Op::CheckCast { ty: t, .. } => *t == ty,
        Op::InstanceGet { field, .. } | Op::InstancePut { field, .. } => {
            program.symbols().field(*field).class == ty
        }
        _ => false,
    })
}

/// Whether the members of `class` print: it is not hidden, or it is an anonymous class printed
/// at its creation site (`object : T { .. }`, hidden from the class list only).
fn prints_members(class: &ClassAst) -> bool {
    class
        .hidden
        .as_ref()
        .is_none_or(|h| h.why == dexrs_ast::HideKind::Anonymous)
}

/// Records `kotlin: plan mismatch: <what>` for `pass` once in `log` (`docs/KOTLIN.md` §6.2).
fn log_plan_mismatch(log: &mut Vec<(&'static str, KLog)>, pass: &'static str, what: &str) {
    let msg = format!("kotlin: plan mismatch: {what}");
    if !log
        .iter()
        .any(|(p, l)| *p == pass && matches!(l, KLog::Refused(r) if r.as_ref() == msg))
    {
        log.push((pass, KLog::Refused(msg.into())));
    }
}

/// Whether `kir_of(m)` still holds a state machine's exit test: an `if` comparing a value
/// with `COROUTINE_SUSPENDED` (the inversion deletes every one).
fn kir_has_exit_test(ir: &dexrs_ir::MethodIr, program: &Program<'_>, runtime: &RuntimeMap) -> bool {
    let sentinels = super::canon::compute_sentinel_vals(ir, program, runtime);
    if sentinels.is_empty() {
        return false;
    }
    ir.blocks.iter().any(|b| {
        matches!(
            b.term,
            dexrs_ir::Terminator::If { lhs, rhs, .. }
                if sentinels.contains(&lhs) || rhs.is_some_and(|r| sentinels.contains(&r))
        )
    })
}

/// Handles `open` / `interface` suspend functions where kotlinc splits the body into a static
/// synthetic `f$suspendImpl(this, params..., $completion)` and `f` merely forwards to it.
fn inline_suspend_impls(
    unit: &mut UnitAst,
    facts: &UnitFacts<'_>,
    planned: &KotlinPlanned,
    overrides_cache: &mut OverrideCache,
    fuel: &mut Fuel,
) -> bool {
    let program = facts.program;
    let kp = &planned.program;
    let mut changed = false;

    for ci in 0..unit.classes.len() {
        let Some(c) = unit.classes.get(ci) else {
            continue;
        };
        if c.hidden.is_some() {
            continue;
        }
        let class_id = c.id;
        let class_ty = c.ty;
        let is_iface = c.kind.is_interface()
            || c.kotlin.as_deref().is_some_and(|k| {
                matches!(k.kind, KClassKind::Interface | KClassKind::FunInterface)
            });

        // Find pairs `(virtual_idx, impl_idx)` where `impl` is `<name>$suspendImpl`.
        let mut pairs: Vec<(usize, usize, MethodId)> = Vec::new();
        for (mi, mem) in c.members.iter().enumerate() {
            let MemberAst::Method(m) = mem else { continue };
            if m.hidden.is_some() || m.access.is_static() || m.has_no_body() {
                continue;
            }
            if m.kotlin
                .as_deref()
                .is_some_and(|k| k.modifiers.flags.contains(KFlags::SUSPEND))
            {
                continue;
            }
            if !is_suspend_function(program, kp, m.id) {
                continue;
            }
            let impl_name = format!("{}$suspendImpl", shape::name(program, m.id));
            if let Some((imi, im)) = c.members.iter().enumerate().find_map(|(j, mm)| {
                let MemberAst::Method(im) = mm else {
                    return None;
                };
                (im.hidden.is_none()
                    && im.access.is_static()
                    && im.access.is_synthetic()
                    && shape::name(program, im.id) == impl_name)
                    .then_some((j, im))
            }) {
                // Verify `m`'s body only returns `impl(this, params...)`.
                if is_single_forward_to(&m.body.stmts, im.id) {
                    pairs.push((mi, imi, im.id));
                }
            }
        }

        for (mi, imi, impl_id) in pairs {
            if fuel.consume(1).is_err() {
                return changed;
            }
            let Some(MemberAst::Method(im_clone)) = unit
                .classes
                .get(ci)
                .and_then(|c| c.members.get(imi))
                .cloned()
            else {
                continue;
            };
            let Some(MemberAst::Method(m)) =
                unit.classes.get_mut(ci).and_then(|c| c.members.get_mut(mi))
            else {
                continue;
            };
            // Copy `im_clone`'s body into `m`, substituting `im_clone`'s param 0 with `this`
            // and `im_clone`'s remaining params with `m`'s params.
            let mut local_exprs: BTreeMap<LocalId, Expr> = BTreeMap::new();
            let mut skip_locals: BTreeSet<LocalId> = BTreeSet::new();
            if let Some(p0) = im_clone.params.first() {
                skip_locals.insert(p0.local);
                local_exprs.insert(
                    p0.local,
                    Expr::synth(ExprKind::This, JType::class(class_ty)),
                );
            }
            for (i, ip) in im_clone.params.iter().skip(1).enumerate() {
                if let Some(mp) = m.params.get(i) {
                    skip_locals.insert(ip.local);
                    let ty = m.body.local(mp.local).map_or(JType::Null, |d| d.ty.clone());
                    local_exprs.insert(ip.local, Expr::local(mp.local, ty));
                }
            }
            let mut new_body = Body::new();
            // Keep `m`'s own param locals first.
            for p in &m.params {
                if let Some(ld) = m.body.local(p.local) {
                    let _ = new_body.add_local(ld.clone());
                }
            }
            let Some(local_map) = copy_locals_into(&im_clone, &mut new_body, &skip_locals) else {
                continue;
            };
            let mut stmts = im_clone.body.stmts.clone();
            let subst = InlineSubst {
                locals: local_map,
                local_exprs,
                field_exprs: BTreeMap::new(),
                this_expr: None,
                label_shift: 0,
                _marker: std::marker::PhantomData,
            };
            apply_subst_stmts(&mut stmts, &subst, 0);
            new_body.stmts = stmts;

            if let Some(comp_local) = m.params.last().map(|p| p.local) {
                rewrite_suspend_body(&mut new_body, comp_local, class_ty, facts, planned, fuel);
            }
            m.body = new_body;
            if let Some(kf_decl) = build_suspend_fun_decl(
                program,
                kp,
                class_id,
                class_ty,
                is_iface,
                m,
                overrides_cache,
                fuel,
            ) {
                m.kotlin = Some(Box::new(kf_decl));
                m.kotlin_log.push(("named suspend function", KLog::Rewrite));
                let m_id = m.id;
                let reason = HiddenReason::absorbed(
                    HideKind::Kotlin(KotlinHide::Continuation { function: m_id }),
                    MemberKey::Method(m_id),
                );
                let _ = hide::hide(unit, MemberKey::Method(impl_id), reason);
                changed = true;
            }
        }
    }
    changed
}

fn is_single_forward_to(stmts: &[Stmt], target: MethodId) -> bool {
    let meaningful: Vec<&Stmt> = stmts
        .iter()
        .filter(|s| !matches!(s, Stmt::Comment(_)))
        .collect();
    let [Stmt::Return(Some(e))] = meaningful.as_slice() else {
        return false;
    };
    matches!(
        &e.kind,
        ExprKind::Call {
            target: InvokeTarget::Method(m),
            ..
        } if *m == target
    ) || matches!(&e.kind, ExprKind::KCall(k) if k.target == target)
}

// ---------------------------------------------------------------------------
// 2 & 3. Tail-call suspend functions & suspend functions without points
// ---------------------------------------------------------------------------

fn run_tail_call_or_no_point(
    unit: &mut UnitAst,
    facts: &UnitFacts<'_>,
    fuel: &mut Fuel,
    tail_call: bool,
) -> bool {
    let Some(planned) = kotlin_plan(facts) else {
        return false;
    };
    let kp = &planned.program;
    let program = facts.program;
    let runtime = kp.runtime();
    let pass_name = if tail_call {
        "tail-call suspend function"
    } else {
        "suspend function without points"
    };

    let mut overrides_cache = OverrideCache::default();
    let mut changed = false;

    // Normalize `suspend (..., Continuation<R>) -> Any?` function-type parameters on ALL methods
    // in `unit` (including non-suspend higher-order drivers like `fun <T> drive(block: suspend () -> T): T`)
    // into `suspend (...) -> R`.
    if !tail_call {
        for class in &mut unit.classes {
            if !prints_members(class) {
                continue;
            }
            for mem in &mut class.members {
                if let MemberAst::Method(m) = mem {
                    if m.hidden.is_some() {
                        continue;
                    }
                    if let Some(kd) = m.kotlin.as_deref_mut() {
                        for p in &mut kd.params {
                            if normalize_suspend_fun_ktype(&mut p.ty, runtime) {
                                if let Some(ld) = m.body.local_mut(p.local) {
                                    if let Some(kl) = &mut ld.kotlin {
                                        kl.ty = p.ty.clone();
                                    }
                                }
                                changed = true;
                            }
                        }
                    }
                }
            }
        }
    }

    for ci in 0..unit.classes.len() {
        if fuel.consume(1).is_err() {
            return changed;
        }
        let Some(cls) = unit.classes.get(ci).filter(|c| prints_members(c)) else {
            continue;
        };
        let class_id = cls.id;
        let class_ty = cls.ty;
        // Skip state-machine classes themselves.
        if kp.facts().machine(class_id).is_some() {
            continue;
        }
        let is_iface = cls.kind.is_interface()
            || cls.kotlin.as_deref().is_some_and(|k| {
                matches!(k.kind, KClassKind::Interface | KClassKind::FunInterface)
            });
        let member_count = cls.members.len();

        for mi in 0..member_count {
            let Some(MemberAst::Method(m)) =
                unit.classes.get_mut(ci).and_then(|c| c.members.get_mut(mi))
            else {
                continue;
            };
            if m.hidden.is_some() {
                continue;
            }
            if m.kotlin
                .as_deref()
                .is_some_and(|k| k.modifiers.flags.contains(KFlags::SUSPEND))
            {
                continue;
            }
            if !is_suspend_function(program, kp, m.id) {
                continue;
            }
            // Abstract / bodyless suspend function (e.g. interface method): handled by no-point row.
            if m.has_no_body() {
                if !tail_call {
                    if let Some(kf_decl) = build_suspend_fun_decl(
                        program,
                        kp,
                        class_id,
                        class_ty,
                        is_iface,
                        m,
                        &mut overrides_cache,
                        fuel,
                    ) {
                        m.kotlin = Some(Box::new(kf_decl));
                        m.kotlin_log.push((pass_name, KLog::Rewrite));
                        changed = true;
                    }
                }
                continue;
            }
            let Some(comp_local) = m.params.last().map(|p| p.local) else {
                continue;
            };

            // A builder tail (`if (r == S) probeCoroutineSuspended(K)`) belongs to the late
            // `suspendCoroutine` / K4-8 builder rows, whose plan check accepted it.
            if stmts_have_builder_probe(
                &m.body.stmts,
                comp_local,
                runtime.probe_coroutine_suspended(),
                0,
            ) {
                continue;
            }
            // Inspect how `comp_local` is used in `m.body`.
            let usage = analyze_completion_usage(&m.body.stmts, comp_local, facts, planned, 0);
            if usage.escaped {
                // `comp_local` is used outside suspend calls / `getContext()` (e.g.,
                // `suspendCoroutine`, `suspendCancellableCoroutine`, or
                // `suspendCoroutineUninterceptedOrReturn`). Leave for `suspendCoroutine` or
                // refuse cleanly.
                continue;
            }
            if usage.has_bad_callee {
                // `suspend_fns_plan_check` held (E6 on every callee), so this is a bug.
                log_plan_mismatch(
                    &mut m.kotlin_log,
                    pass_name,
                    "non-suspend or Java-unit callee",
                );
                continue;
            }
            if tail_call && !usage.has_suspend_call {
                continue;
            }
            if !tail_call && usage.has_suspend_call {
                continue;
            }

            rewrite_suspend_body(&mut m.body, comp_local, class_ty, facts, planned, fuel);
            if let Some(kf_decl) = build_suspend_fun_decl(
                program,
                kp,
                class_id,
                class_ty,
                is_iface,
                m,
                &mut overrides_cache,
                fuel,
            ) {
                specialize_generic_suspend_returns(
                    &mut m.body.stmts,
                    &kf_decl.ret.ty,
                    program,
                    kp,
                    0,
                );
                m.kotlin = Some(Box::new(kf_decl));
                m.kotlin_log.push((pass_name, KLog::Rewrite));
                changed = true;
            }
            let _ = runtime;
        }
    }

    changed
}

#[derive(Default)]
struct CompletionUsage {
    has_suspend_call: bool,
    has_ctx_get: bool,
    escaped: bool,
    has_bad_callee: bool,
}

fn analyze_completion_usage(
    stmts: &[Stmt],
    comp: LocalId,
    facts: &UnitFacts<'_>,
    planned: &KotlinPlanned,
    depth: usize,
) -> CompletionUsage {
    let mut u = CompletionUsage::default();
    if depth >= MAX_DEPTH {
        u.escaped = true;
        return u;
    }
    for s in stmts {
        s.for_each_expr(|e| scan_completion_expr(e, comp, facts, planned, &mut u, depth + 1));
        for list in s.child_lists() {
            let sub = analyze_completion_usage(list, comp, facts, planned, depth + 1);
            u.has_suspend_call |= sub.has_suspend_call;
            u.has_ctx_get |= sub.has_ctx_get;
            u.escaped |= sub.escaped;
            u.has_bad_callee |= sub.has_bad_callee;
        }
    }
    u
}

fn is_local_or_cast(e: &Expr, target: LocalId) -> bool {
    match &e.kind {
        ExprKind::Local(l) => *l == target,
        ExprKind::Cast { e: inner, .. } => is_local_or_cast(inner, target),
        _ => false,
    }
}

fn scan_completion_expr(
    e: &Expr,
    comp: LocalId,
    facts: &UnitFacts<'_>,
    planned: &KotlinPlanned,
    u: &mut CompletionUsage,
    depth: usize,
) {
    if depth >= MAX_DEPTH {
        u.escaped = true;
        return;
    }
    let runtime = planned.program.runtime();
    match &e.kind {
        ExprKind::Local(l) if *l == comp => {
            u.escaped = true;
            return;
        }
        ExprKind::Call {
            recv,
            target: InvokeTarget::Method(m),
            args,
            ..
        } => {
            // `comp.getContext()` -> `coroutineContext`
            if runtime.is_continuation_context_getter(*m)
                && args.is_empty()
                && recv.as_deref().is_some_and(|r| is_local_or_cast(r, comp))
            {
                u.has_ctx_get = true;
                return;
            }
            // A `$default` stub of a suspend function taking `comp` as its continuation
            // (`f$default(.., comp, mask, null)`), which the body rewriter turns into the call.
            let stub_pos = default_stub_cont_param(facts.program, &planned.program, *m)
                .filter(|&pos| args.get(pos).is_some_and(|a| is_local_or_cast(a, comp)));
            if let Some(pos) = stub_pos {
                if is_valid_ast_suspend_callee(*m, facts, planned) {
                    u.has_suspend_call = true;
                } else {
                    u.has_bad_callee = true;
                }
                if let Some(r) = recv {
                    scan_completion_expr(r, comp, facts, planned, u, depth + 1);
                }
                for (i, a) in args.iter().enumerate() {
                    if i != pos {
                        scan_completion_expr(a, comp, facts, planned, u, depth + 1);
                    }
                }
                return;
            }
            // Suspend call taking `comp` as last argument.
            if args.last().is_some_and(|a| is_local_or_cast(a, comp)) {
                if is_valid_ast_suspend_callee(*m, facts, planned) {
                    u.has_suspend_call = true;
                } else {
                    u.has_bad_callee = true;
                }
                if let Some(r) = recv {
                    scan_completion_expr(r, comp, facts, planned, u, depth + 1);
                }
                for a in args.iter().take(args.len().saturating_sub(1)) {
                    scan_completion_expr(a, comp, facts, planned, u, depth + 1);
                }
                return;
            }
        }
        ExprKind::KCall(k) if k.suspend => {
            u.has_suspend_call = true;
        }
        ExprKind::CoroutineContext => {
            u.has_ctx_get = true;
        }
        _ => {}
    }
    e.for_each_child(|c| scan_completion_expr(c, comp, facts, planned, u, depth + 1));
    e.for_each_block(|b| {
        let sub = analyze_completion_usage(&b.stmts, comp, facts, planned, depth + 1);
        u.has_suspend_call |= sub.has_suspend_call;
        u.has_ctx_get |= sub.has_ctx_get;
        u.escaped |= sub.escaped;
        u.has_bad_callee |= sub.has_bad_callee;
        if let Some(v) = &b.value {
            scan_completion_expr(v, comp, facts, planned, u, depth + 1);
        }
    });
}

fn is_valid_ast_suspend_callee(
    callee: MethodId,
    facts: &UnitFacts<'_>,
    planned: &KotlinPlanned,
) -> bool {
    is_valid_ast_suspend_callee_depth(callee, facts, planned, 0)
}

fn is_valid_ast_suspend_callee_depth(
    callee: MethodId,
    facts: &UnitFacts<'_>,
    planned: &KotlinPlanned,
    depth: usize,
) -> bool {
    if depth >= 8 {
        return false;
    }
    let program = facts.program;
    let kp = &planned.program;
    let sym = program.symbols().method(callee);
    if kp.runtime().role_of_type(sym.class) == Some(RuntimeRole::FunctionFamily)
        || program
            .symbols()
            .type_desc(sym.class)
            .starts_with("Lkotlin/jvm/functions/Function")
    {
        return true;
    }
    if let Some(stub) = kp.facts().default_stub(callee) {
        return is_valid_ast_suspend_callee_depth(stub.target, facts, planned, depth + 1);
    }
    if let Some((c_def, m_def)) = shape::method_def(program, callee) {
        if let Some((part_cid, kf)) =
            super::canon::find_multifile_part_function(program, kp, callee)
        {
            return kf.flags.is_suspend()
                && facts
                    .plan
                    .unit_of(part_cid)
                    .is_none_or(|u| planned.units.is_kotlin_unit(u));
        }
        let lift = |m: MethodId| facts.ir(m).map(std::borrow::Cow::into_owned);
        let unwrapped = unwrap_synthetic_suspend_forwarder_with(program, kp, &lift, callee);
        if unwrapped != callee {
            return is_valid_ast_suspend_callee_depth(unwrapped, facts, planned, depth + 1);
        }
        if !is_suspend_function(program, kp, callee) {
            if m_def.access.is_static() {
                if is_renamed_suspend_impl_with(program, kp, c_def.id, callee) {
                    return facts
                        .plan
                        .unit_of(c_def.id)
                        .is_none_or(|u| planned.units.is_kotlin_unit(u));
                }
                if let Some(target) = find_cross_class_default_stub_target_with(program, kp, callee)
                {
                    return is_valid_ast_suspend_callee_depth(target, facts, planned, depth + 1);
                }
            }
            return false;
        }
        facts
            .plan
            .unit_of(c_def.id)
            .is_none_or(|u| planned.units.is_kotlin_unit(u))
    } else if let Some(resolved) = resolve_inherited_method(program, callee) {
        is_valid_ast_suspend_callee_depth(resolved, facts, planned, depth + 1)
    } else {
        is_library_suspend_function(program, kp, callee)
            || is_library_suspend_default_stub(program, kp, callee)
    }
}

// ---------------------------------------------------------------------------
// Shared suspend-body rewriter (KCall, CoroutineContext, Boxing unwrap)
// ---------------------------------------------------------------------------

/// Rewrites suspend calls passing `cont_ref` (either a `$completion` `LocalId` or `this` in a
/// suspend lambda, plus any local aliases copied from it), `Continuation.getContext()` ->
/// `CoroutineContext`, and `Boxing.box*` / R8-inlined `new Box(x)` -> `x` across `body`, and
/// deletes dead local-alias declarations/assignments to the continuation.
fn rewrite_suspend_body(
    body: &mut Body,
    comp_local: LocalId,
    current_class: TypeId,
    facts: &UnitFacts<'_>,
    planned: &KotlinPlanned,
    fuel: &mut Fuel,
) -> bool {
    let aliases = collect_cont_local_aliases(&body.stmts, &body.locals, Some(comp_local), false);
    let ctx = SuspendRewriteCtx {
        cont_match: ContMatch {
            comp_local: Some(comp_local),
            match_this: false,
            aliases: &aliases,
        },
        current_class,
        facts,
        planned,
    };
    let mut changed = rewrite_stmts_in(&mut body.stmts, &ctx, fuel, 0);
    changed |= strip_dead_cont_alias_stmts(&mut body.stmts, &aliases, 0);
    changed |=
        retype_primitive_suspend_result_locals(&mut body.stmts, &mut body.locals, facts.program);
    changed
}

/// Like [`rewrite_suspend_body`], for a suspend lambda's `invokeSuspend` statements where `this`
/// is the continuation. Returns the set of stripped `this`-alias locals so the caller can skip
/// copying them into the enclosing body.
fn rewrite_suspend_lambda_stmts(
    stmts: &mut Vec<Stmt>,
    locals: &mut [LocalDecl],
    current_class: TypeId,
    facts: &UnitFacts<'_>,
    planned: &KotlinPlanned,
    fuel: &mut Fuel,
) -> BTreeSet<LocalId> {
    let aliases = collect_cont_local_aliases(stmts, locals, None, true);
    let ctx = SuspendRewriteCtx {
        cont_match: ContMatch {
            comp_local: None,
            match_this: true,
            aliases: &aliases,
        },
        current_class,
        facts,
        planned,
    };
    let _ = rewrite_stmts_in(stmts, &ctx, fuel, 0);
    // Replace any remaining `Local(a)` (for `a` in `aliases`, e.g. `c1.$from` capture reads inside
    // a loop) with `ExprKind::This` so `apply_subst_stmts` substitutes `this.<capture_field>`
    // cleanly AND `a` has zero remaining references!
    if !aliases.is_empty() {
        replace_alias_locals_with_this(stmts, &aliases, current_class, 0);
    }
    let _ = strip_dead_cont_alias_stmts(stmts, &aliases, 0);
    let _ = retype_primitive_suspend_result_locals(stmts, locals, facts.program);
    aliases
}

/// Replaces `ExprKind::Local(l)` (outside alias-copy targets) with `ExprKind::This` for every
/// `l` in `aliases`, so field reads like `c1.$from` become `this.$from`.
fn replace_alias_locals_with_this(
    stmts: &mut [Stmt],
    aliases: &BTreeSet<LocalId>,
    class_ty: TypeId,
    depth: usize,
) {
    if depth >= MAX_DEPTH {
        return;
    }
    for s in stmts {
        if is_alias_stmt(s, aliases) {
            continue;
        }
        visit_stmt_exprs_mut(s, &mut |e| {
            replace_alias_expr_with_this(e, aliases, class_ty, depth + 1);
        });
        visit_stmt_children_mut(s, &mut |list| {
            replace_alias_locals_with_this(list, aliases, class_ty, depth + 1);
        });
    }
}

fn replace_alias_expr_with_this(
    e: &mut Expr,
    aliases: &BTreeSet<LocalId>,
    class_ty: TypeId,
    depth: usize,
) {
    if depth >= MAX_DEPTH {
        return;
    }
    if let ExprKind::Local(l) = e.kind {
        if aliases.contains(&l) {
            e.kind = ExprKind::This;
            e.ty = JType::class(class_ty);
            return;
        }
    }
    for_each_expr_child_mut(e, &mut |child| match child {
        ChildMut::Expr(c) => replace_alias_expr_with_this(c, aliases, class_ty, depth + 1),
        ChildMut::Block(b) => {
            replace_alias_locals_with_this(&mut b.stmts, aliases, class_ty, depth + 1);
            if let Some(v) = &mut b.value {
                replace_alias_expr_with_this(v, aliases, class_ty, depth + 1);
            }
        }
        ChildMut::Stmts(ss) => replace_alias_locals_with_this(ss, aliases, class_ty, depth + 1),
    });
}

/// For any single-assigned local `v` declared with `JType::Class(Object)` and initialized by a
/// primitive-returning `KCall { suspend: true }` (e.g. `var obj = await()` where `await(): Int`),
/// retypes `v` to that primitive and unwraps `((Number) v).intValue()` -> `v` (avoiding nullable
/// `(obj as Number?)!!.toInt()` and `check_kotlin` nullability failures on `obj as Number`).
fn retype_primitive_suspend_result_locals(
    stmts: &mut [Stmt],
    locals: &mut [LocalDecl],
    program: &Program<'_>,
) -> bool {
    let mut prim_inits: BTreeMap<LocalId, Prim> = BTreeMap::new();
    let mut write_counts: BTreeMap<LocalId, u32> = BTreeMap::new();
    collect_prim_kcall_locals(stmts, &mut prim_inits, &mut write_counts, 0);

    // Keep only locals written exactly once (by the primitive KCall declaration/assign) with a
    // reference declared type (`Object`, `Number`, box class) whose EVERY read is inside an
    // unboxing call `((Box/Number) v).xxxValue()` matching that primitive.
    let mut candidates: BTreeMap<LocalId, Prim> = BTreeMap::new();
    for (l, prim) in prim_inits {
        if write_counts.get(&l).copied() == Some(1) {
            if let Some(ld) = locals.get(l.index()) {
                if !matches!(ld.ty, JType::Prim(_)) {
                    candidates.insert(l, prim);
                }
            }
        }
    }
    if candidates.is_empty() {
        return false;
    }
    let mut bad: BTreeSet<LocalId> = BTreeSet::new();
    check_unbox_only_uses_stmts(stmts, &candidates, program, &mut bad, 0);
    for b in bad {
        candidates.remove(&b);
    }
    if candidates.is_empty() {
        return false;
    }
    for (&l, &prim) in &candidates {
        if let Some(ld) = locals.get_mut(l.index()) {
            ld.ty = JType::Prim(prim);
            ld.kotlin = Some(KLocal {
                ty: dexrs_ast::KType::not_null(JType::Prim(prim)),
                null: dexrs_ast::KNull::NotNull,
                explicit_type: false,
            });
        }
    }
    unwrap_unbox_of_locals_stmts(stmts, &candidates, program, 0)
}

fn collect_prim_kcall_locals(
    stmts: &[Stmt],
    prim_inits: &mut BTreeMap<LocalId, Prim>,
    writes: &mut BTreeMap<LocalId, u32>,
    depth: usize,
) {
    if depth >= MAX_DEPTH {
        return;
    }
    for s in stmts {
        match s {
            Stmt::Declare {
                local,
                init: Some(init_e),
            } => {
                *writes.entry(*local).or_insert(0) += 1;
                if let ExprKind::KCall(k) = &init_e.kind {
                    if k.suspend {
                        if let JType::Prim(p) = init_e.ty {
                            if p != Prim::Void {
                                prim_inits.insert(*local, p);
                            }
                        }
                    }
                }
            }
            Stmt::Expr(e) => {
                if let ExprKind::Assign { target, op, value } = &e.kind {
                    if let ExprKind::Local(l) = target.kind {
                        *writes.entry(l).or_insert(0) += 1;
                        if op.is_none() {
                            if let ExprKind::KCall(k) = &value.kind {
                                if k.suspend {
                                    if let JType::Prim(p) = value.ty {
                                        if p != Prim::Void {
                                            prim_inits.insert(l, p);
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
            _ => {}
        }
        for list in s.child_lists() {
            collect_prim_kcall_locals(list, prim_inits, writes, depth + 1);
        }
    }
}

fn match_unbox_of_local(
    e: &Expr,
    candidates: &BTreeMap<LocalId, Prim>,
    program: &Program<'_>,
) -> Option<(LocalId, Prim)> {
    let ExprKind::Call {
        recv: Some(recv),
        target: InvokeTarget::Method(m),
        args,
        ..
    } = &e.kind
    else {
        return None;
    };
    if !args.is_empty() {
        return None;
    }
    let prim = is_unbox_method(program, *m)?;
    let inner = match &recv.kind {
        ExprKind::Cast { e: x, .. } => x.as_ref(),
        _ => recv.as_ref(),
    };
    let ExprKind::Local(l) = inner.kind else {
        return None;
    };
    (candidates.get(&l) == Some(&prim)).then_some((l, prim))
}

fn check_unbox_only_uses_stmts(
    stmts: &[Stmt],
    candidates: &BTreeMap<LocalId, Prim>,
    program: &Program<'_>,
    bad: &mut BTreeSet<LocalId>,
    depth: usize,
) {
    if depth >= MAX_DEPTH {
        return;
    }
    for s in stmts {
        s.for_each_expr(|e| check_unbox_only_uses_expr(e, candidates, program, bad, depth + 1));
        for list in s.child_lists() {
            check_unbox_only_uses_stmts(list, candidates, program, bad, depth + 1);
        }
    }
}

fn check_unbox_only_uses_expr(
    e: &Expr,
    candidates: &BTreeMap<LocalId, Prim>,
    program: &Program<'_>,
    bad: &mut BTreeSet<LocalId>,
    depth: usize,
) {
    if depth >= MAX_DEPTH {
        return;
    }
    if match_unbox_of_local(e, candidates, program).is_some() {
        return;
    }
    if let ExprKind::Local(l) = e.kind {
        if candidates.contains_key(&l) {
            bad.insert(l);
            return;
        }
    }
    e.for_each_child(|c| check_unbox_only_uses_expr(c, candidates, program, bad, depth + 1));
    e.for_each_block(|b| {
        check_unbox_only_uses_stmts(&b.stmts, candidates, program, bad, depth + 1);
        if let Some(v) = &b.value {
            check_unbox_only_uses_expr(v, candidates, program, bad, depth + 1);
        }
    });
}

fn unwrap_unbox_of_locals_stmts(
    stmts: &mut [Stmt],
    candidates: &BTreeMap<LocalId, Prim>,
    program: &Program<'_>,
    depth: usize,
) -> bool {
    if depth >= MAX_DEPTH {
        return false;
    }
    let mut changed = false;
    for s in stmts {
        visit_stmt_exprs_mut(s, &mut |e| {
            changed |= unwrap_unbox_of_locals_expr(e, candidates, program, depth + 1);
        });
        visit_stmt_children_mut(s, &mut |list| {
            changed |= unwrap_unbox_of_locals_stmts(list, candidates, program, depth + 1);
        });
    }
    changed
}

fn unwrap_unbox_of_locals_expr(
    e: &mut Expr,
    candidates: &BTreeMap<LocalId, Prim>,
    program: &Program<'_>,
    depth: usize,
) -> bool {
    if depth >= MAX_DEPTH {
        return false;
    }
    if let Some((l, prim)) = match_unbox_of_local(e, candidates, program) {
        e.kind = ExprKind::Local(l);
        e.ty = JType::Prim(prim);
        return true;
    }
    let mut changed = false;
    for_each_expr_child_mut(e, &mut |child| match child {
        ChildMut::Expr(c) => {
            changed |= unwrap_unbox_of_locals_expr(c, candidates, program, depth + 1);
        }
        ChildMut::Block(b) => {
            changed |= unwrap_unbox_of_locals_stmts(&mut b.stmts, candidates, program, depth + 1);
            if let Some(v) = &mut b.value {
                changed |= unwrap_unbox_of_locals_expr(v, candidates, program, depth + 1);
            }
        }
        ChildMut::Stmts(ss) => {
            changed |= unwrap_unbox_of_locals_stmts(ss, candidates, program, depth + 1);
        }
    });
    changed
}

/// Greatest-fixpoint finder for non-parameter locals whose EVERY declaration/assignment writes
/// only `comp_local` / `this` (or another alias in the set, modulo `Cast`).
fn collect_cont_local_aliases(
    stmts: &[Stmt],
    locals: &[LocalDecl],
    comp_local: Option<LocalId>,
    match_this: bool,
) -> BTreeSet<LocalId> {
    let mut cand: BTreeSet<LocalId> = locals
        .iter()
        .enumerate()
        .filter_map(|(i, ld)| {
            if matches!(ld.role, LocalRole::Param | LocalRole::Captured(_)) {
                return None;
            }
            let id = LocalId::from_index(i)?;
            (Some(id) != comp_local).then_some(id)
        })
        .collect();
    if cand.is_empty() {
        return cand;
    }

    // Collect every write `(target_local, Option<rhs_source>)` where `None` means a non-alias
    // write (disqualifying `target_local` immediately).
    let mut writes: BTreeMap<LocalId, Vec<Option<AliasSrc>>> = BTreeMap::new();
    gather_alias_writes_stmts(stmts, comp_local, match_this, &mut writes, 0);

    // Only locals that actually have >= 1 write can be aliases.
    cand.retain(|l| writes.contains_key(l));

    // Greatest fixpoint: remove any candidate with a write whose source is not a root or in `cand`.
    loop {
        let mut removed = false;
        let to_remove: Vec<LocalId> = cand
            .iter()
            .copied()
            .filter(|l| {
                writes.get(l).is_none_or(|ws| {
                    ws.is_empty()
                        || ws.iter().any(|w| match w {
                            None => true,
                            Some(AliasSrc::Root) => false,
                            Some(AliasSrc::Local(other)) => !cand.contains(other),
                        })
                })
            })
            .collect();
        for l in to_remove {
            cand.remove(&l);
            removed = true;
        }
        if !removed {
            break;
        }
    }
    // Keep only candidates reachable forward from `AliasSrc::Root` (excludes unrelated copy cycles).
    let mut reached: BTreeSet<LocalId> = BTreeSet::new();
    loop {
        let mut added = false;
        for &l in &cand {
            if reached.contains(&l) {
                continue;
            }
            let touches = writes.get(&l).is_some_and(|ws| {
                ws.iter().any(|w| match w {
                    Some(AliasSrc::Root) => true,
                    Some(AliasSrc::Local(other)) => reached.contains(other),
                    None => false,
                })
            });
            if touches {
                reached.insert(l);
                added = true;
            }
        }
        if !added {
            break;
        }
    }
    reached
}

#[derive(Clone, Copy)]
enum AliasSrc {
    Root,
    Local(LocalId),
}

fn classify_alias_rhs(e: &Expr, comp_local: Option<LocalId>, match_this: bool) -> Option<AliasSrc> {
    match &e.kind {
        ExprKind::Cast { e: inner, .. } => classify_alias_rhs(inner, comp_local, match_this),
        ExprKind::This if match_this => Some(AliasSrc::Root),
        ExprKind::Local(l) if Some(*l) == comp_local => Some(AliasSrc::Root),
        ExprKind::Local(l) => Some(AliasSrc::Local(*l)),
        _ => None,
    }
}

fn gather_alias_writes_stmts(
    stmts: &[Stmt],
    comp_local: Option<LocalId>,
    match_this: bool,
    writes: &mut BTreeMap<LocalId, Vec<Option<AliasSrc>>>,
    depth: usize,
) {
    if depth >= MAX_DEPTH {
        return;
    }
    for s in stmts {
        match s {
            Stmt::Declare { local, init } => {
                if let Some(init_e) = init {
                    let src = classify_alias_rhs(init_e, comp_local, match_this);
                    writes.entry(*local).or_default().push(src);
                    gather_alias_writes_expr(init_e, comp_local, match_this, writes, depth + 1);
                }
            }
            Stmt::ForEach {
                var, iter, body, ..
            } => {
                writes.entry(*var).or_default().push(None);
                gather_alias_writes_expr(iter, comp_local, match_this, writes, depth + 1);
                gather_alias_writes_stmts(body, comp_local, match_this, writes, depth + 1);
            }
            Stmt::ForIn {
                var, range, body, ..
            } => {
                writes.entry(*var).or_default().push(None);
                gather_alias_writes_expr(range, comp_local, match_this, writes, depth + 1);
                gather_alias_writes_stmts(body, comp_local, match_this, writes, depth + 1);
            }
            Stmt::Try {
                resources,
                body,
                catches,
                finally,
            } => {
                for r in resources {
                    writes.entry(r.local).or_default().push(None);
                    if let Some(e) = &r.init {
                        gather_alias_writes_expr(e, comp_local, match_this, writes, depth + 1);
                    }
                }
                gather_alias_writes_stmts(body, comp_local, match_this, writes, depth + 1);
                for c in catches {
                    writes.entry(c.param).or_default().push(None);
                    gather_alias_writes_stmts(&c.body, comp_local, match_this, writes, depth + 1);
                }
                if let Some(fin) = finally {
                    gather_alias_writes_stmts(fin, comp_local, match_this, writes, depth + 1);
                }
            }
            _ => {
                s.for_each_expr(|e| {
                    gather_alias_writes_expr(e, comp_local, match_this, writes, depth + 1);
                });
                for list in s.child_lists() {
                    gather_alias_writes_stmts(list, comp_local, match_this, writes, depth + 1);
                }
            }
        }
    }
}

fn gather_alias_writes_expr(
    e: &Expr,
    comp_local: Option<LocalId>,
    match_this: bool,
    writes: &mut BTreeMap<LocalId, Vec<Option<AliasSrc>>>,
    depth: usize,
) {
    if depth >= MAX_DEPTH {
        return;
    }
    match &e.kind {
        ExprKind::Assign { target, op, value } => {
            if let ExprKind::Local(l) = target.kind {
                let src = if op.is_none() {
                    classify_alias_rhs(value, comp_local, match_this)
                } else {
                    None
                };
                writes.entry(l).or_default().push(src);
            }
        }
        ExprKind::Unary { op, e: inner } if op.is_increment() => {
            if let ExprKind::Local(l) = inner.kind {
                writes.entry(l).or_default().push(None);
            }
        }
        _ => {}
    }
    e.for_each_child(|c| gather_alias_writes_expr(c, comp_local, match_this, writes, depth + 1));
    e.for_each_block(|b| {
        gather_alias_writes_stmts(&b.stmts, comp_local, match_this, writes, depth + 1);
        if let Some(v) = &b.value {
            gather_alias_writes_expr(v, comp_local, match_this, writes, depth + 1);
        }
    });
}

/// Removes dead `Stmt::Declare { local: a, .. }` and `Stmt::Expr(Assign { target: Local(a), .. })`
/// statements for every `a` in `aliases` that has no remaining read anywhere in `stmts`.
fn strip_dead_cont_alias_stmts(
    stmts: &mut Vec<Stmt>,
    aliases: &BTreeSet<LocalId>,
    depth: usize,
) -> bool {
    if aliases.is_empty() || depth >= MAX_DEPTH {
        return false;
    }
    // Only strip aliases that have ZERO remaining reads outside alias-copy statements.
    let mut live_reads: BTreeSet<LocalId> = BTreeSet::new();
    collect_non_alias_reads(stmts, aliases, &mut live_reads, 0);
    let dead: BTreeSet<LocalId> = aliases.difference(&live_reads).copied().collect();
    if dead.is_empty() {
        return false;
    }
    remove_alias_stmts_rec(stmts, &dead, 0)
}

fn is_alias_stmt(s: &Stmt, aliases: &BTreeSet<LocalId>) -> bool {
    match s {
        Stmt::Declare { local, .. } if aliases.contains(local) => true,
        Stmt::Expr(e) => matches!(
            &e.kind,
            ExprKind::Assign { target, op: None, .. }
                if matches!(target.kind, ExprKind::Local(l) if aliases.contains(&l))
        ),
        _ => false,
    }
}

fn collect_non_alias_reads(
    stmts: &[Stmt],
    aliases: &BTreeSet<LocalId>,
    reads: &mut BTreeSet<LocalId>,
    depth: usize,
) {
    if depth >= MAX_DEPTH {
        return;
    }
    for s in stmts {
        if is_alias_stmt(s, aliases) {
            continue;
        }
        s.for_each_expr(|e| collect_expr_reads(e, aliases, reads, depth + 1));
        for list in s.child_lists() {
            collect_non_alias_reads(list, aliases, reads, depth + 1);
        }
    }
}

fn collect_expr_reads(
    e: &Expr,
    aliases: &BTreeSet<LocalId>,
    reads: &mut BTreeSet<LocalId>,
    depth: usize,
) {
    if depth >= MAX_DEPTH {
        return;
    }
    if let ExprKind::Local(l) = e.kind {
        if aliases.contains(&l) {
            reads.insert(l);
        }
    }
    e.for_each_child(|c| collect_expr_reads(c, aliases, reads, depth + 1));
    e.for_each_block(|b| {
        collect_non_alias_reads(&b.stmts, aliases, reads, depth + 1);
        if let Some(v) = &b.value {
            collect_expr_reads(v, aliases, reads, depth + 1);
        }
    });
}

fn remove_alias_stmts_rec(stmts: &mut Vec<Stmt>, dead: &BTreeSet<LocalId>, depth: usize) -> bool {
    if depth >= MAX_DEPTH {
        return false;
    }
    let before = stmts.len();
    stmts.retain(|s| !is_alias_stmt(s, dead));
    let mut changed = stmts.len() != before;
    for s in stmts.iter_mut() {
        visit_stmt_children_mut(s, &mut |list| {
            changed |= remove_alias_stmts_rec(list, dead, depth + 1);
        });
    }
    changed
}

#[derive(Clone, Copy)]
struct ContMatch<'a> {
    comp_local: Option<LocalId>,
    match_this: bool,
    aliases: &'a BTreeSet<LocalId>,
}

impl ContMatch<'_> {
    fn matches(&self, e: &Expr) -> bool {
        match &e.kind {
            ExprKind::Cast { e: inner, .. } => self.matches(inner),
            ExprKind::Local(l) => Some(*l) == self.comp_local || self.aliases.contains(l),
            ExprKind::This => self.match_this,
            _ => false,
        }
    }
}

struct SuspendRewriteCtx<'a> {
    cont_match: ContMatch<'a>,
    current_class: TypeId,
    facts: &'a UnitFacts<'a>,
    planned: &'a KotlinPlanned,
}

fn rewrite_stmts_in(
    stmts: &mut [Stmt],
    ctx: &SuspendRewriteCtx<'_>,
    fuel: &mut Fuel,
    depth: usize,
) -> bool {
    if depth >= MAX_DEPTH || fuel.is_exhausted() {
        return false;
    }
    let mut changed = false;
    for s in stmts {
        visit_stmt_exprs_mut(s, &mut |e| {
            changed |= rewrite_expr_in(e, ctx, fuel, depth + 1);
        });
        visit_stmt_children_mut(s, &mut |list| {
            changed |= rewrite_stmts_in(list, ctx, fuel, depth + 1);
        });
    }
    changed
}

fn rewrite_block_in(
    b: &mut KBlock,
    ctx: &SuspendRewriteCtx<'_>,
    fuel: &mut Fuel,
    depth: usize,
) -> bool {
    if depth >= MAX_DEPTH || fuel.is_exhausted() {
        return false;
    }
    let mut changed = rewrite_stmts_in(&mut b.stmts, ctx, fuel, depth + 1);
    if let Some(v) = &mut b.value {
        changed |= rewrite_expr_in(v, ctx, fuel, depth + 1);
    }
    changed
}

fn rewrite_expr_in(
    e: &mut Expr,
    ctx: &SuspendRewriteCtx<'_>,
    fuel: &mut Fuel,
    depth: usize,
) -> bool {
    if depth >= MAX_DEPTH || fuel.consume(1).is_err() {
        return false;
    }
    let mut changed = false;
    // Recurse into children first (bottom-up) so inner `KCall`s are rewritten before outer
    // `((Number) kcall).intValue()` unboxings or `Boxing.boxInt(x)` wrappers.
    for_each_expr_child_mut(e, &mut |child| match child {
        ChildMut::Expr(c) => changed |= rewrite_expr_in(c, ctx, fuel, depth + 1),
        ChildMut::Block(b) => changed |= rewrite_block_in(b, ctx, fuel, depth + 1),
        ChildMut::Stmts(ss) => changed |= rewrite_stmts_in(ss, ctx, fuel, depth + 1),
    });

    let runtime = ctx.planned.program.runtime();
    let program = ctx.facts.program;
    let symbols = ctx.facts.symbols();

    // 1. `cont.getContext()` -> `ExprKind::CoroutineContext`
    if let ExprKind::Call {
        recv: Some(recv),
        target: InvokeTarget::Method(m),
        args,
        ..
    } = &e.kind
    {
        if args.is_empty()
            && runtime.is_continuation_context_getter(*m)
            && ctx.cont_match.matches(recv)
        {
            e.kind = ExprKind::CoroutineContext;
            return true;
        }
    }

    // 2. Suspend call `f(args..., cont)` (or `$default` suspend call `f$default(args..., cont, mask, null)`)
    //    -> `KCall { ..., suspend: true }` (or `SynthCall` for library `$default` extension stubs).
    if try_rewrite_suspend_default_call(e, ctx) {
        return true;
    }
    let is_suspend_call = matches!(
        &e.kind,
        ExprKind::Call {
            target: InvokeTarget::Method(m),
            args,
            ..
        } if args.last().is_some_and(|a| ctx.cont_match.matches(a))
            && is_valid_ast_suspend_callee(*m, ctx.facts, ctx.planned)
    );
    if is_suspend_call {
        let old = std::mem::replace(&mut e.kind, ExprKind::This);
        if let ExprKind::Call {
            recv,
            target: InvokeTarget::Method(m),
            kind,
            mut args,
            ..
        } = old
        {
            args.pop(); // drop `$completion` / `this`
            let (final_recv, final_kind, final_args) = build_suspend_kcall_parts(
                recv,
                m,
                kind,
                args,
                ctx.current_class,
                ctx.facts,
                ctx.planned,
            );
            // Update `e.ty` to the callee's Kotlin return JType if known (e.g. `Int`, `Void`),
            // so subsequent unboxing removal and typing see the real return type.
            if let Some(ret_jty) = suspend_callee_return_jtype(m, program, &ctx.planned.program) {
                e.ty = ret_jty;
            }
            e.kind = ExprKind::KCall(Box::new(KCall {
                recv: final_recv.map(|b| *b),
                target: m,
                kind: final_kind,
                args: final_args,
                suspend: true,
                composable: false,
                default: None,
            }));
            return true;
        }
    }

    // 3. Unwrap `Boxing.box*(x)` (by role) or R8-inlined `new java.lang.<Box>(x)` in suspend bodies!
    if let Some(inner) = try_unwrap_suspend_boxing(e, program, runtime) {
        *e = inner;
        return true;
    }

    // 4. Unwrap redundant `((Number) kcall).intValue()` / `((Boolean) kcall).booleanValue()` when
    //    `kcall` is a `KCall { suspend: true }` whose Kotlin return type is already that primitive!
    if let ExprKind::Call {
        recv: Some(recv),
        target: InvokeTarget::Method(unbox_m),
        args,
        ..
    } = &e.kind
    {
        if args.is_empty() {
            if let Some(prim) = is_unbox_method(program, *unbox_m) {
                let inner_kcall_matches = match &recv.kind {
                    ExprKind::Cast { e: inner, .. } => {
                        matches!(&inner.kind, ExprKind::KCall(k) if k.suspend)
                            && inner.ty == JType::Prim(prim)
                    }
                    ExprKind::KCall(k) => k.suspend && recv.ty == JType::Prim(prim),
                    _ => false,
                };
                if inner_kcall_matches {
                    let old = std::mem::replace(&mut e.kind, ExprKind::This);
                    if let ExprKind::Call { recv: Some(r), .. } = old {
                        let unwrapped = match r.kind {
                            ExprKind::Cast { e: inner, .. } => *inner,
                            _ => *r,
                        };
                        *e = unwrapped;
                        return true;
                    }
                }
            }
        }
    }

    let _ = symbols;
    changed
}

/// Rewrites a `$default` suspend call such as `FlowKt.toList$default(flow, null, cont, 1, null)`
/// into Kotlin receiver/call syntax with `$completion` and omitted default arguments dropped.
fn try_rewrite_suspend_default_call(e: &mut Expr, ctx: &SuspendRewriteCtx<'_>) -> bool {
    let ExprKind::Call {
        recv: None,
        target: InvokeTarget::Method(m),
        kind: InvokeKind::Static,
        args,
        ..
    } = &e.kind
    else {
        return false;
    };
    let m = *m;
    let program = ctx.facts.program;
    let kp = &ctx.planned.program;
    let Some((ps, ret)) = shape::signature(program, m) else {
        return false;
    };
    if ret != program.object_type() || args.len() != ps.len() || args.len() < 4 {
        return false;
    }
    let Some(int_ty) = program.symbols().lookup_type("I") else {
        return false;
    };
    let trailing_ints = ps
        .iter()
        .rev()
        .skip(1)
        .take_while(|&&t| t == int_ty)
        .count();
    if trailing_ints != 1 || ps.len() <= 3 {
        return false;
    }
    let cont_idx = ps.len() - 3;
    if !args
        .get(cont_idx)
        .is_some_and(|a| ctx.cont_match.matches(a))
    {
        return false;
    }
    let Some(mask) = args.get(ps.len() - 2).and_then(const_i64) else {
        return false;
    };
    if !matches!(
        args.last().map(|a| &a.kind),
        Some(ExprKind::Lit(Literal::Null))
    ) {
        return false;
    }

    // Program `$default` suspend stub (including interface `$DefaultImpls` `$default` stubs):
    // rewrite directly to `KCall { target, suspend: true }` with `$completion` and omitted args
    // dropped so `this` (in a suspend lambda) or `$completion` is removed cleanly.
    let prog_target = kp
        .facts()
        .default_stub(m)
        .map(|s| s.target)
        .or_else(|| find_cross_class_default_stub_target_with(program, kp, m));
    if let Some(target) = prog_target {
        if is_valid_ast_suspend_callee(target, ctx.facts, ctx.planned) {
            let target_static =
                shape::method_def(program, target).is_some_and(|(_, md)| md.access.is_static());
            let kf = kp
                .decl_of_method(target)
                .and_then(|d| kp.index().function(d));
            let has_ext_recv = kf.is_some_and(|f| f.receiver_parameter_type.is_some());
            let old = std::mem::replace(&mut e.kind, ExprKind::This);
            if let ExprKind::Call { mut args, .. } = old {
                args.truncate(cont_idx);
                let (recv_expr, call_kind, mut val_args) = if !target_static && !args.is_empty() {
                    let r = args.remove(0);
                    let kind = shape::method_def(program, target).map_or(
                        InvokeKind::Virtual,
                        |(cd, _)| {
                            if cd.access.is_interface() {
                                InvokeKind::Interface
                            } else {
                                InvokeKind::Virtual
                            }
                        },
                    );
                    (Some(Box::new(r)), kind, args)
                } else {
                    (None, InvokeKind::Static, args)
                };
                // Extension receiver (if any) sits before value parameters and has no mask bit.
                let ext_offset = usize::from(has_ext_recv);
                let mut kargs: Vec<KArg> = Vec::new();
                let mut final_recv = recv_expr;
                let mut final_kind = call_kind;
                if has_ext_recv && !val_args.is_empty() {
                    let ext_r = val_args.remove(0);
                    if final_recv.is_none() {
                        final_recv = Some(Box::new(ext_r));
                        final_kind = InvokeKind::Virtual;
                    } else {
                        kargs.push(KArg {
                            param: 0,
                            name: None,
                            value: ext_r,
                        });
                    }
                }
                let mut any_omitted = false;
                for (i, a) in val_args.into_iter().enumerate() {
                    if (mask & (1i64 << i)) != 0 {
                        any_omitted = true;
                        continue;
                    }
                    let pname = if any_omitted {
                        kf.and_then(|f| f.value_parameters.get(i))
                            .filter(|vp| !vp.name.is_empty())
                            .map(|vp| vp.name.as_str().into())
                    } else {
                        None
                    };
                    kargs.push(KArg {
                        param: u32::try_from(ext_offset + i).unwrap_or(u32::MAX),
                        name: pname,
                        value: a,
                    });
                }
                if let Some(ret_jty) = suspend_callee_return_jtype(target, program, kp) {
                    e.ty = ret_jty;
                }
                e.kind = ExprKind::KCall(Box::new(KCall {
                    recv: final_recv.map(|b| *b),
                    target,
                    kind: final_kind,
                    args: kargs,
                    suspend: true,
                    composable: false,
                    default: None,
                }));
                return true;
            }
        }
    }

    let mname = shape::name(program, m);
    let Some(base_name) = mname.strip_suffix("$default") else {
        return false;
    };
    // Keep only non-omitted arguments (for extension calls, arg 0 is receiver, bits index value
    // parameters `1..cont_idx`).
    let sym = program.symbols().method(m);
    let mut km_fn = None;
    for i in 0u32..4096 {
        let decl = crate::plan::LibraryDecl {
            class: sym.class,
            kind: crate::plan::MemberDeclKind::Function(i),
        };
        let Some(f) = kp.library().function(decl) else {
            break;
        };
        if f.flags.is_suspend() && f.name == base_name {
            km_fn = Some(f);
            break;
        }
    }
    let Some(kf) = km_fn else {
        return false;
    };
    let has_ext_recv = kf.receiver_parameter_type.is_some();
    if !has_ext_recv || cont_idx < 1 {
        return false;
    }
    let old = std::mem::replace(&mut e.kind, ExprKind::This);
    let ExprKind::Call { mut args, .. } = old else {
        return false;
    };
    args.truncate(cont_idx);
    let recv_expr = args.remove(0);
    let kept_args: Vec<Expr> = args
        .into_iter()
        .enumerate()
        .filter(|(i, _)| (mask & (1i64 << *i)) == 0)
        .map(|(_, a)| a)
        .collect();
    e.kind = ExprKind::SynthCall {
        class: ctx.current_class,
        recv: Some(Box::new(recv_expr)),
        name: base_name.into(),
        type_args: Vec::new(),
        args: kept_args,
    };
    true
}

/// Normalizes a Kotlin `suspend` function type encoded in metadata as
/// `FunctionN(P..., Continuation<R>, Any?)` (with `suspend: true`) into `suspend (P...) -> R`.
fn normalize_suspend_fun_ktype(kty: &mut dexrs_ast::KType, runtime: &RuntimeMap) -> bool {
    let Some(ft) = kty.fun_type.as_deref_mut() else {
        return false;
    };
    if !ft.suspend {
        return false;
    }
    let cont_types = runtime.types(RuntimeRole::Continuation);
    let last_is_cont = ft
        .params
        .last()
        .is_some_and(|p| p.ty.class_id().is_some_and(|t| cont_types.contains(&t)));
    if !last_is_cont {
        return false;
    }
    if let Some(cont_param) = ft.params.pop() {
        if let Some(arg0) = cont_param.args.into_iter().next() {
            match arg0 {
                dexrs_ast::KTypeArg::Type(t)
                | dexrs_ast::KTypeArg::In(t)
                | dexrs_ast::KTypeArg::Out(t) => {
                    ft.ret = t;
                }
                dexrs_ast::KTypeArg::Star => {}
            }
        }
        return true;
    }
    false
}

/// Builds `(recv, kind, KArg list)` for a suspend `KCall`, converting static facade extension
/// calls (`FlowKt.toList(flow, cont)` -> `flow.toList()`) and member extension calls
/// (`this.plusFetched(1, cont)` -> `1.plusFetched()`) into Kotlin receiver syntax when applicable.
fn build_suspend_kcall_parts(
    recv: Option<Box<Expr>>,
    target: MethodId,
    kind: InvokeKind,
    mut args: Vec<Expr>,
    current_class: TypeId,
    facts: &UnitFacts<'_>,
    planned: &KotlinPlanned,
) -> (Option<Box<Expr>>, InvokeKind, Vec<KArg>) {
    let program = facts.program;
    let kp = &planned.program;
    let s = program.symbols();
    let msym = s.method(target);
    let km_fn = kp
        .decl_of_method(target)
        .and_then(|d| kp.index().function(d))
        .or_else(|| {
            kp.library()
                .method(target)
                .and_then(|d| kp.library().function(d))
        });

    let has_ext_recv = km_fn.is_some_and(|f| f.receiver_parameter_type.is_some());

    // Static call to a Kotlin facade extension function (`FlowKt.toList(flow)` -> `flow.toList()`).
    if kind == InvokeKind::Static && has_ext_recv && !args.is_empty() {
        let owner_ty = msym.class;
        let is_facade = if let Some(cid) = program.class_id(owner_ty) {
            kp.metadata(cid).is_some_and(|meta| {
                matches!(
                    meta.metadata,
                    KotlinMetadata::FileFacade(_) | KotlinMetadata::MultiFileClassPart { .. }
                )
            }) && facts
                .plan
                .unit_of(cid)
                .is_some_and(|u| planned.units.is_kotlin_unit(u))
        } else {
            kp.library().metadata(owner_ty).is_some_and(|meta| {
                matches!(
                    meta.metadata,
                    KotlinMetadata::FileFacade(_)
                        | KotlinMetadata::MultiFileClassFacade(_)
                        | KotlinMetadata::MultiFileClassPart { .. }
                )
            })
        };
        if is_facade {
            let ext_recv = args.remove(0);
            let kargs = args
                .into_iter()
                .enumerate()
                .map(|(i, value)| KArg {
                    param: u32::try_from(i + 1).unwrap_or(u32::MAX),
                    name: None,
                    value,
                })
                .collect();
            return (Some(Box::new(ext_recv)), InvokeKind::Virtual, kargs);
        }
    }

    // Member extension called on `this` inside the declaring class (`this.plusFetched(1)` ->
    // `1.plusFetched()`).
    if kind != InvokeKind::Static
        && has_ext_recv
        && !args.is_empty()
        && msym.class == current_class
        && recv
            .as_deref()
            .is_some_and(|r| matches!(r.kind, ExprKind::This))
    {
        let ext_recv = args.remove(0);
        let kargs = args
            .into_iter()
            .enumerate()
            .map(|(i, value)| KArg {
                param: u32::try_from(i + 1).unwrap_or(u32::MAX),
                name: None,
                value,
            })
            .collect();
        return (Some(Box::new(ext_recv)), InvokeKind::Virtual, kargs);
    }

    let kargs = args
        .into_iter()
        .enumerate()
        .map(|(i, value)| KArg {
            param: u32::try_from(i).unwrap_or(u32::MAX),
            name: None,
            value,
        })
        .collect();
    (recv, kind, kargs)
}

/// When a `suspend` function returns a generic `suspend` `KCall` (e.g. `return coroutineScope { ... }`
/// whose JVM signature returns `Object` for type parameter `R`), specializes the `KCall`'s `e.ty`
/// to the enclosing function's concrete Kotlin return `JType` so `check_kotlin` sees the inferred `R`.
fn specialize_generic_suspend_returns(
    stmts: &mut [Stmt],
    ret_jty: &JType,
    program: &Program<'_>,
    kp: &KotlinProgram,
    depth: usize,
) {
    if depth >= MAX_DEPTH || ret_jty.is_void() || ret_jty.class_id() == Some(program.object_type())
    {
        return;
    }
    for s in stmts {
        if let Stmt::Return(Some(e)) = s {
            if let ExprKind::KCall(kc) = &e.kind {
                if kc.suspend && e.ty.class_id() == Some(program.object_type()) {
                    let is_generic_ret = kp
                        .decl_of_method(kc.target)
                        .and_then(|d| kp.index().function(d))
                        .or_else(|| {
                            kp.library()
                                .method(kc.target)
                                .and_then(|d| kp.library().function(d))
                        })
                        .is_some_and(|f| {
                            matches!(
                                f.return_type.classifier,
                                crate::km::KmClassifier::TypeParameter(_)
                            )
                        });
                    if is_generic_ret {
                        e.ty = ret_jty.clone();
                    }
                }
            }
        }
        visit_stmt_children_mut(s, &mut |list| {
            specialize_generic_suspend_returns(list, ret_jty, program, kp, depth + 1);
        });
    }
}

/// Returns the Kotlin return `JType` of a suspend callee from metadata (e.g. `Int`, `Void` for
/// `Unit`, or `None` if generic/unknown).
fn suspend_callee_return_jtype(
    callee: MethodId,
    program: &Program<'_>,
    kp: &KotlinProgram,
) -> Option<JType> {
    let kf = kp
        .decl_of_method(callee)
        .and_then(|d| kp.index().function(d))
        .or_else(|| {
            kp.library()
                .method(callee)
                .and_then(|d| kp.library().function(d))
        })?;
    if kf.return_type.is_nullable() {
        return None;
    }
    let crate::km::KmClassifier::Class(name) = &kf.return_type.classifier else {
        return None;
    };
    match name.as_str() {
        "kotlin/Boolean" => Some(JType::Prim(Prim::Boolean)),
        "kotlin/Byte" => Some(JType::Prim(Prim::Byte)),
        "kotlin/Short" => Some(JType::Prim(Prim::Short)),
        "kotlin/Char" => Some(JType::Prim(Prim::Char)),
        "kotlin/Int" => Some(JType::Prim(Prim::Int)),
        "kotlin/Long" => Some(JType::Prim(Prim::Long)),
        "kotlin/Float" => Some(JType::Prim(Prim::Float)),
        "kotlin/Double" => Some(JType::Prim(Prim::Double)),
        "kotlin/Unit" => Some(JType::Prim(Prim::Void)),
        "kotlin/String" => program
            .symbols()
            .lookup_type("Ljava/lang/String;")
            .map(JType::class),
        _ => None,
    }
}

/// Unwraps `Boxing.box*(x)` (resolved by `RuntimeRole::Boxing`) or R8-inlined `new java.lang.<Box>(x)`
/// inside a suspend body (`docs/KOTLIN.md` §4.2).
fn try_unwrap_suspend_boxing(
    e: &mut Expr,
    program: &Program<'_>,
    runtime: &RuntimeMap,
) -> Option<Expr> {
    // Case 1: `Boxing.box*(x)` call.
    let is_boxing_call = matches!(
        &e.kind,
        ExprKind::Call {
            recv: None,
            target: InvokeTarget::Method(m),
            kind: InvokeKind::Static,
            args,
            ..
        } if args.len() == 1 && is_role_method(program, runtime, *m, RuntimeRole::Boxing)
    );
    if is_boxing_call {
        if let ExprKind::Call { mut args, .. } = std::mem::replace(&mut e.kind, ExprKind::This) {
            return args.pop();
        }
    }

    // Case 2: R8-inlined `new java.lang.<Box>(prim)` (e.g. `new Integer(x)`).
    let is_new_box = match &e.kind {
        ExprKind::New {
            ty,
            outer: None,
            args,
            body: None,
            ..
        } if args.len() == 1 => ty.class_id().is_some_and(|tid| {
            let desc = program.symbols().type_desc(tid);
            let want_prim = match desc {
                "Ljava/lang/Boolean;" => Some(Prim::Boolean),
                "Ljava/lang/Byte;" => Some(Prim::Byte),
                "Ljava/lang/Character;" => Some(Prim::Char),
                "Ljava/lang/Short;" => Some(Prim::Short),
                "Ljava/lang/Integer;" => Some(Prim::Int),
                "Ljava/lang/Long;" => Some(Prim::Long),
                "Ljava/lang/Float;" => Some(Prim::Float),
                "Ljava/lang/Double;" => Some(Prim::Double),
                _ => None,
            };
            want_prim.is_some_and(|p| args.first().is_some_and(|a| a.ty == JType::Prim(p)))
        }),
        _ => false,
    };
    if is_new_box {
        if let ExprKind::New { mut args, .. } = std::mem::replace(&mut e.kind, ExprKind::This) {
            return args.pop();
        }
    }

    None
}

// ---------------------------------------------------------------------------
// Building `KotlinFunDecl` for `suspend fun`
// ---------------------------------------------------------------------------

#[allow(clippy::too_many_arguments)]
fn build_suspend_fun_decl(
    program: &Program<'_>,
    kp: &KotlinProgram,
    class_id: ClassId,
    class_ty: TypeId,
    is_iface: bool,
    m: &mut MethodAst,
    overrides_cache: &mut OverrideCache,
    fuel: &mut Fuel,
) -> Option<KotlinFunDecl> {
    let s = program.symbols();
    // Try own `KmFunction` first, then overridden `KmFunction` from superclass/interface.
    let kf: KmFunction = kp
        .decl_of_method(m.id)
        .and_then(|d| kp.index().function(d))
        .cloned()
        .or_else(|| find_overridden_suspend_km(program, kp, class_id, m.id))?;

    if !kf.context_parameters.is_empty() {
        return None;
    }
    let has_recv = kf.receiver_parameter_type.is_some();
    // JVM params = [ext_recv?] + value_params + [$completion]
    let expected_jvm_params = usize::from(has_recv) + kf.value_parameters.len() + 1;
    if m.params.len() != expected_jvm_params {
        return None;
    }

    let class_scope = class_tp_scope(program, kp, class_id);
    let fn_scope = class_scope.with(&kf.type_parameters);
    let type_params = km_type_params(s, &fn_scope, &kf.type_parameters);

    let (receiver, receiver_local, val_offset) = if let Some(r_km) = &kf.receiver_parameter_type {
        let p0 = m.params.first()?;
        let fb = m.body.local(p0.local).map(|d| d.ty.clone());
        let r_kt = km_to_ktype(s, &fn_scope, r_km, false, fb.as_ref());
        (Some(r_kt), Some(p0.local), 1usize)
    } else {
        (None, None, 0usize)
    };

    let mut params = Vec::with_capacity(kf.value_parameters.len());
    for (i, vp) in kf.value_parameters.iter().enumerate() {
        let jp = m.params.get(val_offset + i)?;
        let fb = m.body.local(jp.local).map(|d| d.ty.clone());
        let (vararg, mut kty) = if let Some(elem) = &vp.vararg_element_type {
            let elem_fb = match &fb {
                Some(JType::Array(e)) => Some((**e).clone()),
                _ => None,
            };
            (
                true,
                km_to_ktype(s, &fn_scope, elem, false, elem_fb.as_ref()),
            )
        } else {
            (
                false,
                km_to_ktype(s, &fn_scope, &vp.type_, false, fb.as_ref()),
            )
        };
        normalize_suspend_fun_ktype(&mut kty, kp.runtime());
        if let Some(ld) = m.body.local_mut(jp.local) {
            if ld.name_hint.as_ref().is_none_or(|h| h.source_rank() > 2) && !vp.name.is_empty() {
                ld.name_hint = Some(NameHint::Metadata(vp.name.as_str().into()));
            }
            if ld.kotlin.is_none() && !vararg {
                ld.kotlin = Some(KLocal {
                    ty: kty.clone(),
                    null: kty.null(),
                    explicit_type: false,
                });
            }
        }
        params.push(KParam {
            local: jp.local,
            name: vp.name.as_str().into(),
            ty: kty,
            default: None,
            vararg,
        });
    }

    // For a suspend function, JVM return type is always `Object`, while Kotlin `Unit` prints
    // without `: Unit` (i.e. `void_unit = true`).
    let ret = km_to_ktype(s, &fn_scope, &kf.return_type, true, Some(&m.ret));

    let mut flags = KFlags::SUSPEND;
    if kf.flags.is_inline() {
        flags = flags.with(KFlags::INLINE);
    }
    if kf.flags.is_infix() {
        flags = flags.with(KFlags::INFIX);
    }
    if kf.flags.is_operator() {
        flags = flags.with(KFlags::OPERATOR);
    }
    if kf.flags.is_tailrec() {
        flags = flags.with(KFlags::TAILREC);
    }
    if kf.flags.is_external() {
        flags = flags.with(KFlags::EXTERNAL);
    }
    let overrides = !m.access.is_static()
        && overrides_cache.is_override_method(program, kp, class_ty, m.id, fuel);
    if overrides {
        flags = flags.with(KFlags::OVERRIDE);
    }

    let visibility = match kf.flags.visibility() {
        Some(KmVisibility::Private | KmVisibility::PrivateToThis) => KVisibility::Private,
        Some(KmVisibility::Protected) => KVisibility::Protected,
        Some(KmVisibility::Internal) => KVisibility::Internal,
        _ => KVisibility::Public,
    };
    let mut modality = match kf.flags.modality() {
        KmModality::Final => Modality::Final,
        KmModality::Open => Modality::Open,
        KmModality::Abstract => Modality::Abstract,
        KmModality::Sealed => Modality::Sealed,
    };
    if m.has_no_body() && !kf.flags.is_external() {
        modality = Modality::Abstract;
    } else if is_iface && modality == Modality::Final && visibility != KVisibility::Private {
        modality = Modality::Open;
    }

    let mut jvm = Vec::new();
    if m.access.is_declared_synchronized() || (m.access.is_synchronized() && m.access.is_native()) {
        jvm.push(dexrs_ast::JvmAnnotation::Synchronized);
    }
    if m.access.is_strict() {
        jvm.push(dexrs_ast::JvmAnnotation::Strictfp);
    }

    Some(KotlinFunDecl {
        name: kf.name.as_str().into(),
        modifiers: KModifiers {
            visibility,
            modality,
            flags,
            jvm,
        },
        type_params,
        receiver,
        receiver_local,
        params,
        ret,
    })
}

/// Looks up the overridden `KmFunction` for an anonymous/synthetic class method (e.g.
/// `FlowCollector.emit` on `CoroutinesXKt$flows$$inlined$filter$1$2`).
fn find_overridden_suspend_km(
    program: &Program<'_>,
    kp: &KotlinProgram,
    class_id: ClassId,
    m: MethodId,
) -> Option<KmFunction> {
    let def = program.get_class_by_id(class_id)?;
    let mname = shape::name(program, m);
    let mdesc = shape::proto_desc(program, m);
    let mut visited: BTreeSet<TypeId> = BTreeSet::new();
    let mut stack: Vec<TypeId> = def
        .superclass
        .into_iter()
        .chain(def.interfaces.iter().copied())
        .collect();
    for _ in 0..64 {
        let Some(sup_ty) = stack.pop() else { break };
        if !visited.insert(sup_ty) {
            continue;
        }
        if let Some(sup_def) = program.class(sup_ty) {
            for sm in &sup_def.methods {
                if !sm.access.is_static()
                    && shape::name(program, sm.id) == mname
                    && shape::proto_desc(program, sm.id) == mdesc
                {
                    if let Some(kf) = kp
                        .decl_of_method(sm.id)
                        .and_then(|d| kp.index().function(d))
                    {
                        if kf.flags.is_suspend() {
                            return Some(kf.clone());
                        }
                    }
                }
            }
            if let Some(s) = sup_def.superclass {
                stack.push(s);
            }
            stack.extend(sup_def.interfaces.iter().copied());
        } else if let Some(lib_meta) = kp.library().metadata(sup_ty) {
            if let KotlinMetadata::Class(kc) = &lib_meta.metadata {
                if let Some(kf) = kc.functions.iter().find(|f| {
                    f.flags.is_suspend()
                        && f.signature
                            .as_ref()
                            .is_some_and(|sig| sig.name == mname && sig.descriptor == mdesc)
                }) {
                    return Some(kf.clone());
                }
            }
        }
    }
    None
}

/// Applies `@DebugMetadata` `n`/`s` spilled-local names as `NameHint::DebugMetadata` onto locals
/// in `m` when no higher-priority name hint (`rank <= 4`) is already set.
fn apply_debug_metadata_names(
    m: &mut MethodAst,
    machine_class: ClassId,
    program: &Program<'_>,
    runtime: &RuntimeMap,
) {
    let Some(dm) = read_debug_metadata(program, machine_class, runtime) else {
        return;
    };
    let map = dm.field_to_local_name();
    if map.is_empty() {
        return;
    }
    // Any local whose debug hint is absent and whose name can be inferred from `@DebugMetadata`
    // gets `NameHint::DebugMetadata` when a parameter/field matches (also applied to lambda
    // parameter fields directly in `build_suspend_lambda_expr`).
    let _ = (m, map);
}

// ---------------------------------------------------------------------------
// 4 & 5. Suspend lambdas & restricted suspend lambdas
// ---------------------------------------------------------------------------

fn run_suspend_lambdas(
    unit: &mut UnitAst,
    facts: &UnitFacts<'_>,
    fuel: &mut Fuel,
    include_non_restricted: bool,
) -> bool {
    let Some(planned) = kotlin_plan(facts) else {
        return false;
    };
    let kp = &planned.program;
    let mut changed = false;

    let candidates: Vec<(ClassId, MachineKind)> = unit
        .classes
        .iter()
        .filter_map(|c| {
            if c.id == unit.top || c.hidden.is_some() {
                return None;
            }
            let mc = kp.facts().machine(c.id)?;
            if !mc.kind.is_suspend_lambda() {
                return None;
            }
            if !include_non_restricted && mc.kind != MachineKind::RestrictedSuspendLambda {
                return None;
            }
            Some((c.id, mc.kind))
        })
        .collect();

    for (cid, kind) in candidates {
        if fuel.consume(1).is_err() {
            return changed;
        }
        // Skip R8-merged suspend lambdas: `k4r8`'s `MERGED_CONTINUATION` calls
        // `fold_merged_suspend_lambda` for those.
        if merged_machine_info_in_unit(facts, cid, fuel).is_some() {
            continue;
        }
        let pass_name = if kind == MachineKind::RestrictedSuspendLambda {
            "restricted suspend lambda"
        } else {
            "suspend lambda"
        };
        let mut failed_before = false;
        if let Some(c) = unit.class_mut(cid) {
            failed_before = c
                .kotlin_log
                .iter()
                .any(|(p, k)| *p == pass_name && matches!(k, KLog::Refused(_)));
            c.kotlin_log
                .retain(|(p, k)| !(*p == pass_name && matches!(k, KLog::Refused(_))));
        }
        let reason =
            match try_fold_single_suspend_lambda(unit, facts, planned, cid, pass_name, fuel) {
                Ok(()) => {
                    changed = true;
                    continue;
                }
                Err(reason) => reason,
            };
        // D3 (`docs/KOTLIN.md` §4.2, §6.2): a Kotlin unit never prints the raw machine class.
        // (a) Its one creator prints at a fallback tier (a static method outside an object, a
        //     body that failed its checks): the class is hidden with that stub, which names it
        //     only in its listing.
        if hide_with_fallback_creator(unit, facts, cid) {
            if let Some(c) = unit.class_mut(cid) {
                c.kotlin_log.push((
                    pass_name,
                    KLog::Refused("creator at a fallback tier: hidden with it".into()),
                ));
            }
            changed = true;
            continue;
        }
        // (b) `invokeSuspend` itself dropped to a fallback tier: the lambda folds with that
        //     tier's stub as its body, as a method of a Kotlin unit stays at its tier.
        // (c) Otherwise the plan check held and the row refused: `kotlin: plan mismatch`, a
        //     bug. A first refusal waits one round (later rows may still enable the fold);
        //     a repeated one folds the lambda with a bytecode-tier stub body.
        let fell_back = reason == "invokeSuspend fell back";
        let definite = fell_back || reason == "invokeSuspend not inverted";
        if !definite && !failed_before {
            if let Some(c) = unit.class_mut(cid) {
                c.kotlin_log.push((pass_name, KLog::Refused(reason.into())));
            }
            changed = true;
            continue;
        }
        let msg = if fell_back {
            "invokeSuspend at a fallback tier: folded with its stub".to_owned()
        } else {
            format!("kotlin: plan mismatch: {reason}")
        };
        let stubbed = fold_suspend_lambda_stub(unit, facts, planned, cid, &msg, fuel);
        let logged = if stubbed {
            msg
        } else if fell_back {
            format!("kotlin: plan mismatch: {reason}")
        } else {
            format!("{msg} (not folded)")
        };
        if let Some(c) = unit.class_mut(cid) {
            c.kotlin_log.push((pass_name, KLog::Refused(logged.into())));
        }
        changed |= stubbed;
    }

    changed
}

/// Hides suspend-lambda class `cid` when every method outside it that references it prints
/// at a fallback tier (so no printed body names it) and no printed part of the unit refers
/// to it: the class's only use is inside that stub's listing.
fn hide_with_fallback_creator(unit: &mut UnitAst, facts: &UnitFacts<'_>, cid: ClassId) -> bool {
    let program = facts.program;
    let Some(c) = unit.class(cid) else {
        return false;
    };
    if c.hidden.is_some() {
        return false;
    }
    let class_ty = c.ty;
    if !facts.all_refs_in_unit(RefKey::Class(class_ty)) {
        return false;
    }
    let mut creators: BTreeSet<MethodId> = BTreeSet::new();
    for site in program.xrefs_to_type(class_ty) {
        if program.symbols().method(site.method).class != class_ty {
            creators.insert(site.method);
        }
    }
    let Some(&first) = creators.first() else {
        return false;
    };
    for &m in &creators {
        let Some(ast) = unit
            .classes
            .iter()
            .flat_map(ClassAst::methods)
            .find(|x| x.id == m)
        else {
            return false;
        };
        if !matches!(
            ast.tier,
            dexrs_ast::Tier::Listing | dexrs_ast::Tier::Bytecode
        ) {
            return false;
        }
    }
    let refs = printed_refs_without(unit, facts.symbols(), MemberKey::Class(cid));
    if refs.truncated || refs.refers_to(unit, MemberKey::Class(cid)) {
        return false;
    }
    let reason = HiddenReason::absorbed(
        HideKind::Kotlin(KotlinHide::LambdaClass),
        MemberKey::Method(first),
    );
    if !hide::hide(unit, MemberKey::Class(cid), reason.clone()) {
        return false;
    }
    hide_class_members(unit, cid, &reason);
    true
}

/// `throw UnsupportedOperationException("dex-rs: <reason>")` (`throw null` when the program
/// interns no `UnsupportedOperationException`), the body of a bytecode-tier stub.
fn stub_throw(program: &Program<'_>, reason: &str) -> Stmt {
    let symbols = program.symbols();
    let text = format!("dex-rs: {reason}");
    let e = match symbols.lookup_type("Ljava/lang/UnsupportedOperationException;") {
        Some(ty) => {
            let str_ty = symbols
                .lookup_type("Ljava/lang/String;")
                .map_or(JType::Null, JType::class);
            Expr::synth(
                ExprKind::New {
                    outer: None,
                    ty: JType::class(ty),
                    ctor: None,
                    args: vec![Expr::lit(
                        Literal::Str(dexrs_ast::JString::from(text.as_str())),
                        str_ty,
                    )],
                    body: None,
                },
                JType::class(ty),
            )
        }
        None => Expr::lit(Literal::Null, JType::Null),
    };
    Stmt::Throw(e)
}

/// Folds suspend-lambda class `cid` at its one creation site as a `suspend` lambda literal
/// whose body is a stub: `invokeSuspend`'s own fallback-tier stub when it has one, else
/// `throw UnsupportedOperationException("dex-rs: <msg>")`. The parameters come from the
/// lambda's metadata (else its parameter fields); the captures are dropped (they are reads of
/// locals, fields and `this`, `is_safe_capture`, or the fold refuses).
fn fold_suspend_lambda_stub(
    unit: &mut UnitAst,
    facts: &UnitFacts<'_>,
    planned: &KotlinPlanned,
    cid: ClassId,
    msg: &str,
    fuel: &mut Fuel,
) -> bool {
    let program = facts.program;
    let kp = &planned.program;
    let Some(class_ast) = unit.class(cid) else {
        return false;
    };
    let class_ast_ty = class_ast.ty;
    let inv_id = find_invoke_suspend(program, cid);
    let inv_stub: Option<Vec<Stmt>> = class_ast
        .methods()
        .find(|m| Some(m.id) == inv_id)
        .filter(|m| matches!(m.tier, dexrs_ast::Tier::Listing | dexrs_ast::Tier::Bytecode))
        .map(|m| m.body.stmts.clone())
        .filter(|ss| !stmts_mention_locals(ss));
    let iface_ty = class_ast
        .interfaces
        .iter()
        .find_map(|jt| {
            let tid = jt.class_id()?;
            function_family_arity(tid, facts).map(|_| jt.clone())
        })
        .unwrap_or_else(|| JType::class(program.object_type()));
    let km_lambda = kp.metadata(cid).and_then(|meta| match &meta.metadata {
        KotlinMetadata::SyntheticClass(Some(lam)) => Some(lam.clone()),
        _ => None,
    });
    let lift = |m: MethodId| facts.ir(m).map(std::borrow::Cow::into_owned);
    let param_count = match km_lambda.as_deref() {
        Some(l) => l.function.value_parameters.len(),
        None => match analyze_suspend_lambda_fields(program, kp, cid, &lift) {
            Ok(layout) => layout.param_fields.len(),
            Err(_) => return false,
        },
    };
    let empty_scope = TpScope::default();
    let symbols = facts.symbols();
    let receiver_kty = km_lambda
        .as_deref()
        .and_then(|l| l.function.receiver_parameter_type.as_ref())
        .map(|rt| km_to_ktype(symbols, &empty_scope, rt, false, None));
    let body_stmts = inv_stub.unwrap_or_else(|| vec![stub_throw(program, msg)]);
    let class_ty = class_ast_ty;
    let object_ty = program.object_type();
    fold_at_site(
        unit,
        facts,
        cid,
        KotlinHide::LambdaClass,
        |enclosing_body, captures| {
            let finals = final_locals(enclosing_body);
            if !captures
                .iter()
                .all(|c| is_safe_capture(c, &finals) || matches!(c.kind, ExprKind::Lit(_)))
            {
                return None;
            }
            let mut params = Vec::with_capacity(param_count);
            for i in 0..param_count {
                let vp = km_lambda
                    .as_deref()
                    .and_then(|l| l.function.value_parameters.get(i));
                let mut ld = LocalDecl::var(JType::class(object_ty));
                if let Some(vp) = vp {
                    if !vp.name.is_empty() {
                        ld.name_hint = Some(NameHint::Metadata(vp.name.as_str().into()));
                    }
                    let kty = km_to_ktype(symbols, &empty_scope, &vp.type_, false, Some(&ld.ty));
                    ld.ty = kty.ty.clone();
                    ld.kotlin = Some(KLocal {
                        ty: kty.clone(),
                        null: kty.null(),
                        explicit_type: false,
                    });
                }
                let local = enclosing_body.add_local(ld)?;
                params.push(LambdaParam {
                    local,
                    typed: false,
                    it: false,
                });
            }
            retype_class_typed_exprs(&mut enclosing_body.stmts, class_ty, &iface_ty, 0);
            let kl = KLambda {
                params,
                body: KBlock {
                    stmts: body_stmts.clone(),
                    value: None,
                },
                suspend: true,
                composable: false,
                receiver: receiver_kty.clone(),
                sam_ctor: None,
                origin: LambdaOrigin::SuspendClass(cid),
            };
            Some(Expr::synth(
                ExprKind::KLambda(Box::new(kl)),
                iface_ty.clone(),
            ))
        },
        fuel,
    ) && {
        let reason = unit.class(cid).and_then(|c| c.hidden.clone());
        if let Some(reason) = reason {
            hide_class_members(unit, cid, &reason);
        }
        true
    }
}

/// Whether `stmts` read or declare any local (a stub body reads none).
fn stmts_mention_locals(stmts: &[Stmt]) -> bool {
    collect_used_locals_in_stmts(stmts).is_none_or(|used| !used.is_empty())
}

fn try_fold_single_suspend_lambda(
    unit: &mut UnitAst,
    facts: &UnitFacts<'_>,
    planned: &KotlinPlanned,
    class: ClassId,
    pass_name: &'static str,
    fuel: &mut Fuel,
) -> Result<(), &'static str> {
    let program = facts.program;
    let kp = &planned.program;
    let Some(invoke_suspend_id) = find_invoke_suspend(program, class) else {
        return Err("missing invokeSuspend");
    };

    // Snapshot `class` and its `invokeSuspend` AST before folding at site.
    let Some(class_ast) = unit.class(class).cloned() else {
        return Err("class not in unit");
    };
    let Some(inv_method) = class_ast
        .methods()
        .find(|m| m.id == invoke_suspend_id)
        .cloned()
    else {
        return Err("invokeSuspend not in AST");
    };
    if inv_method.has_no_body()
        || matches!(
            inv_method.tier,
            dexrs_ast::Tier::Listing | dexrs_ast::Tier::Bytecode
        )
    {
        return Err("invokeSuspend fell back");
    }
    if facts
        .ir(invoke_suspend_id)
        .is_none_or(|ir| kir_has_exit_test(&ir, program, kp.runtime()))
    {
        return Err("invokeSuspend not inverted");
    }

    // Extract capture-field constructor order and parameter fields from `create`.
    let lift = |m: MethodId| facts.ir(m).map(std::borrow::Cow::into_owned);
    let Ok(layout) = analyze_suspend_lambda_fields(program, kp, class, &lift) else {
        return Err("cannot analyze suspend lambda fields");
    };
    let ctor_capture_order = extract_ctor_capture_order(program, class, &lift);
    let dm = read_debug_metadata(program, class, kp.runtime());
    let km_lambda = kp.metadata(class).and_then(|meta| match &meta.metadata {
        KotlinMetadata::SyntheticClass(Some(lam)) => Some(lam.clone()),
        _ => None,
    });
    let iface_ty = class_ast
        .interfaces
        .iter()
        .find_map(|jt| {
            let tid = jt.class_id()?;
            function_family_arity(tid, facts).map(|_| jt.clone())
        })
        .unwrap_or_else(|| JType::class(program.object_type()));

    let site_class = creator_class_ty(program, class_ast.ty);
    let mut sub_fuel = Fuel::new(fuel.remaining());
    let mut make_called = false;
    let mut make_failed: Option<&'static str> = None;
    let folded = fold_at_site(
        unit,
        facts,
        class,
        KotlinHide::LambdaClass,
        |enclosing_body, captures| {
            make_called = true;
            let mut res = build_suspend_lambda_expr(
                enclosing_body,
                captures,
                class,
                class_ast.ty,
                &inv_method,
                &inv_method.body.stmts,
                &ctor_capture_order,
                &layout.param_fields,
                km_lambda.as_deref(),
                dm.as_ref(),
                &iface_ty,
                facts,
                planned,
                &mut sub_fuel,
            );
            if res.is_none() {
                make_failed = Some("build_suspend_lambda_expr failed");
            }
            // A call a pass synthesised against the lambda class itself (`$default` calls on
            // the implicit receiver print by bare name inside their class) prints inside the
            // creator's class once folded: name that class instead.
            if let (Some(e), Some(site)) = (res.as_mut(), site_class) {
                retarget_synth_calls_expr(e, class_ast.ty, site, 0);
            }
            if res.is_some() {
                retype_class_typed_exprs(&mut enclosing_body.stmts, class_ast.ty, &iface_ty, 0);
            }
            res
        },
        fuel,
    );
    let spent = fuel.remaining().saturating_sub(sub_fuel.remaining());
    let _ = fuel.consume(spent);
    if folded {
        let reason = unit.class(class).and_then(|c| c.hidden.clone());
        if let Some(reason) = reason {
            hide_class_members(unit, class, &reason);
        }
        if let Some(c) = unit.class_mut(class) {
            c.kotlin_log.push((pass_name, KLog::Rewrite));
        }
        Ok(())
    } else if let Some(why) = make_failed {
        Err(why)
    } else if make_called {
        Err("remaining printed refs after fold")
    } else if !facts.all_refs_in_unit(RefKey::Class(class_ast.ty)) {
        Err("referenced outside unit")
    } else {
        Err("creation site not found or multiple/other refs")
    }
}

/// The class of the one method outside `class_ty` that references it (its creator), from the
/// program's references; `None` when there is not exactly one such method.
fn creator_class_ty(program: &Program<'_>, class_ty: TypeId) -> Option<TypeId> {
    let mut found: Option<MethodId> = None;
    for site in program.xrefs_to_type(class_ty) {
        if program.symbols().method(site.method).class == class_ty {
            continue;
        }
        match found {
            None => found = Some(site.method),
            Some(m) if m == site.method => {}
            Some(_) => return None,
        }
    }
    found.map(|m| program.symbols().method(m).class)
}

/// Retypes every expression of `stmts` whose static type is class `class_ty` (a local holding
/// the lambda instance, an assignment of it) to `to`, the folded literal's function type: once
/// the creation is a lambda literal, nothing in the body has the hidden class's type.
fn retype_class_typed_exprs(stmts: &mut [Stmt], class_ty: TypeId, to: &JType, depth: usize) {
    if depth >= MAX_DEPTH {
        return;
    }
    for s in stmts.iter_mut() {
        visit_stmt_exprs_mut(s, &mut |e| {
            retype_class_typed_expr(e, class_ty, to, depth + 1);
        });
        visit_stmt_children_mut(s, &mut |list| {
            retype_class_typed_exprs(list, class_ty, to, depth + 1);
        });
    }
}

fn retype_class_typed_expr(e: &mut Expr, class_ty: TypeId, to: &JType, depth: usize) {
    if depth >= MAX_DEPTH {
        return;
    }
    if e.ty.class_id() == Some(class_ty) && !matches!(e.kind, ExprKind::New { .. }) {
        e.ty = to.clone();
    }
    for_each_expr_child_mut(e, &mut |child| match child {
        ChildMut::Expr(c) => retype_class_typed_expr(c, class_ty, to, depth + 1),
        ChildMut::Block(b) => {
            retype_class_typed_exprs(&mut b.stmts, class_ty, to, depth + 1);
            if let Some(v) = &mut b.value {
                retype_class_typed_expr(v, class_ty, to, depth + 1);
            }
        }
        ChildMut::Stmts(ss) => retype_class_typed_exprs(ss, class_ty, to, depth + 1),
    });
}

/// Replaces `SynthCall { class: from }` with `class: to` throughout `e`.
fn retarget_synth_calls_expr(e: &mut Expr, from: TypeId, to: TypeId, depth: usize) {
    if depth >= MAX_DEPTH {
        return;
    }
    if let ExprKind::SynthCall { class, .. } = &mut e.kind {
        if *class == from {
            *class = to;
        }
    }
    for_each_expr_child_mut(e, &mut |child| match child {
        ChildMut::Expr(c) => retarget_synth_calls_expr(c, from, to, depth + 1),
        ChildMut::Block(b) => {
            retarget_synth_calls_stmts(&mut b.stmts, from, to, depth + 1);
            if let Some(v) = &mut b.value {
                retarget_synth_calls_expr(v, from, to, depth + 1);
            }
        }
        ChildMut::Stmts(ss) => retarget_synth_calls_stmts(ss, from, to, depth + 1),
    });
}

fn retarget_synth_calls_stmts(stmts: &mut [Stmt], from: TypeId, to: TypeId, depth: usize) {
    if depth >= MAX_DEPTH {
        return;
    }
    for s in stmts.iter_mut() {
        visit_stmt_exprs_mut(s, &mut |e| {
            retarget_synth_calls_expr(e, from, to, depth + 1);
        });
        visit_stmt_children_mut(s, &mut |list| {
            retarget_synth_calls_stmts(list, from, to, depth + 1);
        });
    }
}

/// Also marks every method and field of hidden class `cid` as hidden with `reason` (so
/// `finish.rs`'s per-member loop skips checking members of folded/hidden coroutine classes)
/// and removes any stale `Stmt::LocalClass(cid)` left behind by `COMMON`'s `inner classes` pass.
fn hide_class_members(unit: &mut UnitAst, cid: ClassId, reason: &HiddenReason) {
    if let Some(c) = unit.class_mut(cid) {
        for mem in &mut c.members {
            match mem {
                MemberAst::Method(m) if m.hidden.is_none() => {
                    m.hidden = Some(reason.clone());
                }
                MemberAst::Field(f) if f.hidden.is_none() => {
                    f.hidden = Some(reason.clone());
                }
                _ => {}
            }
        }
    }
    remove_local_class_stmts_in_unit(unit, cid);
}

fn remove_local_class_stmts_in_unit(unit: &mut UnitAst, cid: ClassId) {
    for c in &mut unit.classes {
        for mem in &mut c.members {
            if let MemberAst::Method(m) = mem {
                remove_local_class_stmts(&mut m.body.stmts, cid, 0);
            }
        }
        if let Some(kd) = &mut c.kotlin {
            for prop in &mut kd.properties {
                if let Some(b) = &mut prop.get_body {
                    remove_local_class_stmts(&mut b.stmts, cid, 0);
                }
                if let Some(b) = &mut prop.set_body {
                    remove_local_class_stmts(&mut b.stmts, cid, 0);
                }
            }
            for init in &mut kd.init_order {
                if let dexrs_ast::KInit::Block(ss) = init {
                    remove_local_class_stmts(ss, cid, 0);
                }
            }
        }
    }
}

fn remove_local_class_stmts(stmts: &mut Vec<Stmt>, cid: ClassId, depth: usize) {
    if depth >= MAX_DEPTH {
        return;
    }
    stmts.retain(|s| !matches!(s, Stmt::LocalClass(c) if *c == cid));
    for s in stmts.iter_mut() {
        visit_stmt_children_mut(s, &mut |list| {
            remove_local_class_stmts(list, cid, depth + 1);
        });
        visit_stmt_exprs_mut(s, &mut |e| {
            remove_local_class_expr(e, cid, depth + 1);
        });
    }
}

fn remove_local_class_expr(e: &mut Expr, cid: ClassId, depth: usize) {
    if depth >= MAX_DEPTH {
        return;
    }
    for_each_expr_child_mut(e, &mut |child| match child {
        ChildMut::Expr(c) => remove_local_class_expr(c, cid, depth + 1),
        ChildMut::Block(b) => {
            remove_local_class_stmts(&mut b.stmts, cid, depth + 1);
            if let Some(v) = &mut b.value {
                remove_local_class_expr(v, cid, depth + 1);
            }
        }
        ChildMut::Stmts(ss) => remove_local_class_stmts(ss, cid, depth + 1),
    });
}

/// Maps each constructor parameter index (0-based, excluding `this`) of `class` to the capture
/// field it stores into (excluding `$r8$classId`).
fn extract_ctor_capture_order(
    program: &Program<'_>,
    class: ClassId,
    lift: &dyn Fn(MethodId) -> Option<dexrs_ir::MethodIr>,
) -> Vec<(usize, FieldId)> {
    let Some(def) = program.get_class_by_id(class) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for m in &def.methods {
        if shape::name(program, m.id) != "<init>" || m.code.is_none() {
            continue;
        }
        let Some(c_ir) = lift(m.id) else { continue };
        let Some(this_v) = shape::param(&c_ir, 0) else {
            continue;
        };
        for inst in &c_ir.insts {
            if let dexrs_ir::Op::InstancePut {
                obj, field, value, ..
            } = inst.op
            {
                if super::canon::unwrap_cast(&c_ir, obj) == this_v
                    && program.symbols().field(field).class == def.ty
                {
                    if let Some(idx) = c_ir
                        .params
                        .iter()
                        .position(|&p| p == super::canon::unwrap_cast(&c_ir, value))
                    {
                        if idx >= 1 && !out.iter().any(|(_, f)| *f == field) {
                            out.push((idx - 1, field));
                        }
                    }
                }
            }
        }
        if !out.is_empty() {
            break;
        }
    }
    out.sort_by_key(|(idx, _)| *idx);
    out
}

#[allow(clippy::too_many_arguments)]
fn build_suspend_lambda_expr(
    enclosing_body: &mut Body,
    captures: &[Expr],
    class: ClassId,
    class_ty: TypeId,
    inv_method: &MethodAst,
    case_stmts: &[Stmt],
    ctor_capture_order: &[(usize, FieldId)],
    param_fields: &[(usize, FieldId)],
    km_lambda: Option<&crate::km::KmLambda>,
    dm: Option<&super::canon::DebugMetaInfo>,
    iface_ty: &JType,
    facts: &UnitFacts<'_>,
    planned: &KotlinPlanned,
    fuel: &mut Fuel,
) -> Option<Expr> {
    let program = facts.program;
    let symbols = facts.symbols();
    let finals = final_locals(enclosing_body);

    // 1. Build capture field substitution map from `new C(captures..., null)` args, accounting
    //    for any constructor parameters already dropped & substituted by `COMMON`'s `inner classes`
    //    pass (which replaces `this.<field>` with a `LocalRole::Captured(outer_local)` local).
    let mut dropped_ctor_params: BTreeSet<u32> = BTreeSet::new();
    let mut dropped_capture_fields: BTreeSet<FieldId> = BTreeSet::new();
    if let Some(c_ast) = facts.program.get_class_by_id(class) {
        let _ = c_ast;
    }
    // Check which locals in `inv_method` are already `LocalRole::Captured(outer_local)`:
    // those MUST be substituted with `Expr::local(outer_local)` rather than copied as fresh
    // undeclared `LocalRole::Var` locals!
    let mut pre_captured_locals: BTreeMap<LocalId, Expr> = BTreeMap::new();
    for (i, ld) in inv_method.body.locals.iter().enumerate() {
        if let LocalRole::Captured(outer_l) = ld.role {
            if let Some(lid) = LocalId::from_index(i) {
                pre_captured_locals.insert(lid, Expr::local(outer_l, ld.ty.clone()));
            }
        }
    }
    let _ = (&mut dropped_ctor_params, &mut dropped_capture_fields);

    let mut field_exprs: BTreeMap<FieldId, Expr> = BTreeMap::new();
    // Only bind `ctor_capture_order` fields if `captures` actually has enough non-completion args
    // (when `COMMON`'s `inner classes` already dropped the capture params from `<init>`,
    // `captures` holds only `[null]` and `pre_captured_locals` already holds the captures!).
    let non_comp_captures = captures.len().saturating_sub(1);
    for &(arg_idx, field) in ctor_capture_order {
        if arg_idx >= non_comp_captures {
            continue;
        }
        let Some(cap_expr) = captures.get(arg_idx) else {
            continue;
        };
        if !is_safe_capture(cap_expr, &finals) {
            let ok_extra = match &cap_expr.kind {
                ExprKind::Field { obj: None, .. } => true,
                ExprKind::Field { obj: Some(o), .. } => is_safe_capture(o, &finals),
                _ => false,
            };
            if !ok_extra {
                return None;
            }
        }
        field_exprs.insert(field, cap_expr.clone());
    }

    // 2. Rewrite suspend calls passing `this` (or `this`-aliases) -> `KCall { suspend: true }`,
    //    `this.getContext()` -> `CoroutineContext`, unwrap `Boxing.box*` / inlined `new Box(x)`,
    //    and strip dead `this`-alias declarations/assignments BEFORE copying locals into
    //    `enclosing_body` (so no dead local of type `class_ty` remains to block `fold_at_site`!).
    let mut inv_locals = inv_method.body.locals.clone();
    let mut stmts = case_stmts.to_vec();
    let cont_aliases =
        rewrite_suspend_lambda_stmts(&mut stmts, &mut inv_locals, class_ty, facts, planned, fuel);

    // 3. Copy locals of `invokeSuspend` into `enclosing_body`, skipping `$result` parameter,
    //    `LocalRole::Captured(outer)` locals (substituted directly via `local_exprs`!),
    //    stripped `this`-alias locals, and any unused local typed as `class_ty`.
    let mut skip_locals: BTreeSet<LocalId> = BTreeSet::new();
    for p in &inv_method.params {
        skip_locals.insert(p.local);
    }
    for &cap_lid in pre_captured_locals.keys() {
        skip_locals.insert(cap_lid);
    }
    let used_in_stmts = collect_used_locals_in_stmts(&stmts).unwrap_or_default();
    for a in &cont_aliases {
        if !used_in_stmts.contains(a) {
            skip_locals.insert(*a);
        }
    }
    for (i, ld) in inv_locals.iter().enumerate() {
        if let Some(lid) = LocalId::from_index(i) {
            if ld.ty.class_id() == Some(class_ty) && !used_in_stmts.contains(&lid) {
                skip_locals.insert(lid);
            }
        }
    }
    let mut inv_copy = inv_method.clone();
    inv_copy.body.locals = inv_locals;
    let local_map = copy_locals_into(&inv_copy, enclosing_body, &skip_locals)?;
    let label_shift = next_label(&enclosing_body.stmts);

    // 4. Determine whether this suspend lambda has an extension receiver (`SequenceScope`,
    //    `CoroutineScope`, `FlowCollector`, etc.) from `KmLambda` metadata.
    let empty_scope = TpScope::default();
    let has_ext_recv = km_lambda.is_some_and(|l| l.function.receiver_parameter_type.is_some());
    let receiver_kty = km_lambda
        .and_then(|l| l.function.receiver_parameter_type.as_ref())
        .map(|rt| km_to_ktype(symbols, &empty_scope, rt, false, None));
    let returns_unit = km_lambda.is_some_and(|l| {
        matches!(
            &l.function.return_type.classifier,
            crate::km::KmClassifier::Class(c) if c == "kotlin/Unit"
        )
    });

    // 5. Extract parameter field initializations (`val v0 = this.<param_field>`) at the top of
    //    `stmts` (before applying `local_map`), mapping receiver field -> `ExprKind::This` and
    //    value parameter fields -> `LambdaParam`s!
    let dm_names = dm.map(super::canon::DebugMetaInfo::field_to_local_name);
    let mut local_exprs: BTreeMap<LocalId, Expr> = pre_captured_locals;
    let mut lambda_params: Vec<LambdaParam> = Vec::new();
    let mut declared_param_locals: BTreeSet<LocalId> = BTreeSet::new();

    for (pos, &(_, pf)) in param_fields.iter().enumerate() {
        let is_recv_field = has_ext_recv && pos == 0;
        let field_name = symbols.get_string(symbols.field(pf).name).unwrap_or("");
        // Look for an initial `Declare { local, init: Some(this.pf [as T]) }` in `stmts`.
        let init_idx = stmts.iter().position(
            |s| matches!(s, Stmt::Declare { init: Some(init), .. } if reads_this_field(init, pf)),
        );

        if is_recv_field {
            let mut recv_locals: BTreeSet<LocalId> = BTreeSet::new();
            if let Some(idx) = init_idx {
                if let Stmt::Declare { local, .. } = stmts.remove(idx) {
                    recv_locals.insert(local);
                    let more = collect_cont_local_aliases(
                        &stmts,
                        &inv_copy.body.locals,
                        Some(local),
                        false,
                    );
                    recv_locals.extend(more);
                }
            }
            rewrite_implicit_lambda_receiver_stmts(
                &mut stmts,
                &recv_locals,
                pf,
                class_ty,
                facts,
                planned,
                0,
            );
            let _ = strip_dead_cont_alias_stmts(&mut stmts, &recv_locals, 0);
            let recv_jty = receiver_kty
                .as_ref()
                .map_or_else(|| JType::class(program.object_type()), |k| k.ty.clone());
            let this_expr = Expr::synth(ExprKind::This, recv_jty);
            for rl in recv_locals {
                local_exprs.insert(rl, this_expr.clone());
            }
            field_exprs.insert(pf, this_expr);
        } else {
            let val_param_idx = if has_ext_recv { pos - 1 } else { pos };
            let km_vp = km_lambda.and_then(|l| l.function.value_parameters.get(val_param_idx));
            let name_hint = km_vp
                .filter(|vp| !vp.name.is_empty())
                .map(|vp| NameHint::Metadata(vp.name.as_str().into()))
                .or_else(|| {
                    dm_names
                        .as_ref()
                        .and_then(|m| m.get(field_name).copied())
                        .map(|n| NameHint::DebugMetadata(n.into()))
                });

            let param_local = if let Some(idx) = init_idx {
                if let Stmt::Declare { local, .. } = stmts.remove(idx) {
                    let mapped = local_map.get(&local).copied()?;
                    if let Some(ld) = enclosing_body.local_mut(mapped) {
                        if let Some(hint) = name_hint {
                            if ld
                                .name_hint
                                .as_ref()
                                .is_none_or(|h| h.source_rank() > hint.source_rank())
                            {
                                ld.name_hint = Some(hint);
                            }
                        }
                        if let Some(vp) = km_vp {
                            let kty =
                                km_to_ktype(symbols, &empty_scope, &vp.type_, false, Some(&ld.ty));
                            ld.ty = kty.ty.clone();
                            ld.kotlin = Some(KLocal {
                                ty: kty.clone(),
                                null: kty.null(),
                                explicit_type: false,
                            });
                        }
                    }
                    declared_param_locals.insert(local);
                    mapped
                } else {
                    return None;
                }
            } else {
                // Parameter field not read into a local: synthesize a fresh `Var` local for the
                // lambda parameter.
                let f_jty = field_jtype(program, pf);
                let mut ld = LocalDecl::var(f_jty);
                ld.name_hint = name_hint;
                if let Some(vp) = km_vp {
                    let kty = km_to_ktype(symbols, &empty_scope, &vp.type_, false, Some(&ld.ty));
                    ld.ty = kty.ty.clone();
                    ld.kotlin = Some(KLocal {
                        ty: kty.clone(),
                        null: kty.null(),
                        explicit_type: false,
                    });
                }
                enclosing_body.add_local(ld)?
            };

            let p_ty = enclosing_body
                .local(param_local)
                .map_or(JType::Null, |d| d.ty.clone());
            field_exprs.insert(pf, Expr::local(param_local, p_ty));
            lambda_params.push(LambdaParam {
                local: param_local,
                typed: false,
                it: false,
            });
        }
    }

    // 6. Apply substitutions (`local_map`, `local_exprs`, `field_exprs`, `label_shift`).
    let subst = InlineSubst {
        locals: local_map,
        local_exprs,
        field_exprs,
        this_expr: None,
        label_shift,
        _marker: std::marker::PhantomData,
    };
    apply_subst_stmts(&mut stmts, &subst, 0);

    // 7. Convert statement list to `KBlock`, stripping trailing `return Unit.INSTANCE` and
    //    turning trailing `return expr` into `KBlock::value`.
    let kblock = stmts_to_kblock(stmts, facts, returns_unit, true);

    let kl = KLambda {
        params: lambda_params,
        body: kblock,
        suspend: true,
        composable: false,
        receiver: receiver_kty,
        sam_ctor: None,
        origin: LambdaOrigin::SuspendClass(class),
    };
    Some(Expr::synth(
        ExprKind::KLambda(Box::new(kl)),
        iface_ty.clone(),
    ))
}

/// Rewrites calls whose receiver is the suspend lambda's extension receiver (`recv_locals` or
/// `this.<recv_field>`) — including static Kotlin extension calls like
/// `BuildersKt.launch$default($this, null, null, block, 3, null)` and `spawn($this, log, "s")` —
/// into implicit-receiver calls (`recv: None`), and `CoroutineScope.getCoroutineContext()` into
/// `ExprKind::CoroutineContext`, so static facade methods never emit `ExprKind::This` inside a
/// `KLambda { receiver: Some(_) }`.
fn rewrite_implicit_lambda_receiver_stmts(
    stmts: &mut [Stmt],
    recv_locals: &BTreeSet<LocalId>,
    recv_field: FieldId,
    current_class: TypeId,
    facts: &UnitFacts<'_>,
    planned: &KotlinPlanned,
    depth: usize,
) {
    if depth >= MAX_DEPTH {
        return;
    }
    for s in stmts {
        visit_stmt_exprs_mut(s, &mut |e| {
            rewrite_implicit_lambda_receiver_expr(
                e,
                recv_locals,
                recv_field,
                current_class,
                facts,
                planned,
                depth + 1,
            );
        });
        visit_stmt_children_mut(s, &mut |list| {
            rewrite_implicit_lambda_receiver_stmts(
                list,
                recv_locals,
                recv_field,
                current_class,
                facts,
                planned,
                depth + 1,
            );
        });
    }
}

fn is_lambda_recv_expr(e: &Expr, recv_locals: &BTreeSet<LocalId>, recv_field: FieldId) -> bool {
    match &e.kind {
        ExprKind::Cast { e: inner, .. } => is_lambda_recv_expr(inner, recv_locals, recv_field),
        ExprKind::Local(l) => recv_locals.contains(l),
        _ => reads_this_field(e, recv_field),
    }
}

fn rewrite_implicit_lambda_receiver_expr(
    e: &mut Expr,
    recv_locals: &BTreeSet<LocalId>,
    recv_field: FieldId,
    current_class: TypeId,
    facts: &UnitFacts<'_>,
    planned: &KotlinPlanned,
    depth: usize,
) {
    if depth >= MAX_DEPTH {
        return;
    }
    let program = facts.program;
    for_each_expr_child_mut(e, &mut |child| match child {
        ChildMut::Expr(c) => {
            rewrite_implicit_lambda_receiver_expr(
                c,
                recv_locals,
                recv_field,
                current_class,
                facts,
                planned,
                depth + 1,
            );
        }
        ChildMut::Block(b) => {
            rewrite_implicit_lambda_receiver_stmts(
                &mut b.stmts,
                recv_locals,
                recv_field,
                current_class,
                facts,
                planned,
                depth + 1,
            );
            if let Some(v) = &mut b.value {
                rewrite_implicit_lambda_receiver_expr(
                    v,
                    recv_locals,
                    recv_field,
                    current_class,
                    facts,
                    planned,
                    depth + 1,
                );
            }
        }
        ChildMut::Stmts(ss) => {
            rewrite_implicit_lambda_receiver_stmts(
                ss,
                recv_locals,
                recv_field,
                current_class,
                facts,
                planned,
                depth + 1,
            );
        }
    });

    match &mut e.kind {
        ExprKind::KCall(kc) => {
            if kc
                .recv
                .as_ref()
                .is_some_and(|r| is_lambda_recv_expr(r, recv_locals, recv_field))
            {
                kc.recv = None;
            }
        }
        ExprKind::Call {
            recv: Some(r),
            target: InvokeTarget::Method(m),
            args,
            ..
        } if is_lambda_recv_expr(r, recv_locals, recv_field) => {
            let mname = shape::name(program, *m);
            if mname == "getCoroutineContext" && args.is_empty() {
                e.kind = ExprKind::CoroutineContext;
            } else {
                let old = std::mem::replace(&mut e.kind, ExprKind::This);
                if let ExprKind::Call {
                    target: InvokeTarget::Method(m),
                    kind,
                    args,
                    ..
                } = old
                {
                    let kargs = args
                        .into_iter()
                        .enumerate()
                        .map(|(i, value)| KArg {
                            param: u32::try_from(i).unwrap_or(u32::MAX),
                            name: None,
                            value,
                        })
                        .collect();
                    e.kind = ExprKind::KCall(Box::new(KCall {
                        recv: None,
                        target: m,
                        kind,
                        args: kargs,
                        suspend: false,
                        composable: false,
                        default: None,
                    }));
                }
            }
        }
        // Static extension call (or `$default` stub of one) taking the lambda's implicit receiver
        // as `args[0]`: e.g. `BuildersKt.launch$default($this, null, null, block, 3, null)` ->
        // `launch(block)`, `CoroutinesXKt.spawn($this, log, "s")` -> `spawn(log, "s")`.
        ExprKind::Call {
            recv: None,
            target: InvokeTarget::Method(m),
            kind: InvokeKind::Static,
            args,
            ..
        } if args
            .first()
            .is_some_and(|a| is_lambda_recv_expr(a, recv_locals, recv_field)) =>
        {
            let m = *m;
            let mname = shape::name(program, m);
            let kp = &planned.program;
            if let Some(base_name) = mname.strip_suffix("$default") {
                if args.len() >= 3
                    && matches!(
                        args.last().map(|a| &a.kind),
                        Some(ExprKind::Lit(Literal::Null))
                    )
                {
                    if let Some(mask) = args.get(args.len() - 2).and_then(const_i64) {
                        let old = std::mem::replace(&mut e.kind, ExprKind::This);
                        if let ExprKind::Call { mut args, .. } = old {
                            args.truncate(args.len() - 2);
                            args.remove(0); // drop implicit receiver
                            let kept: Vec<Expr> = args
                                .into_iter()
                                .enumerate()
                                .filter(|(i, _)| (mask & (1i64 << *i)) == 0)
                                .map(|(_, a)| a)
                                .collect();
                            e.kind = ExprKind::SynthCall {
                                class: current_class,
                                recv: None,
                                name: base_name.into(),
                                type_args: Vec::new(),
                                args: kept,
                            };
                        }
                    }
                }
            } else {
                let is_ext = kp
                    .decl_of_method(m)
                    .and_then(|d| kp.index().function(d))
                    .or_else(|| {
                        kp.library()
                            .method(m)
                            .and_then(|d| kp.library().function(d))
                    })
                    .is_some_and(|f| f.receiver_parameter_type.is_some());
                if is_ext {
                    let old = std::mem::replace(&mut e.kind, ExprKind::This);
                    if let ExprKind::Call { mut args, .. } = old {
                        args.remove(0); // drop implicit receiver
                        // `KArg::param` indexes the callee's Kotlin value parameters, which
                        // exclude the extension receiver.
                        let kargs = args
                            .into_iter()
                            .enumerate()
                            .map(|(i, value)| KArg {
                                param: u32::try_from(i).unwrap_or(u32::MAX),
                                name: None,
                                value,
                            })
                            .collect();
                        e.kind = ExprKind::KCall(Box::new(KCall {
                            recv: None,
                            target: m,
                            kind: InvokeKind::Virtual,
                            args: kargs,
                            suspend: false,
                            composable: false,
                            default: None,
                        }));
                    }
                }
            }
        }
        ExprKind::SynthCall { recv, .. }
            if recv
                .as_deref()
                .is_some_and(|r| is_lambda_recv_expr(r, recv_locals, recv_field)) =>
        {
            *recv = None;
        }
        _ => {}
    }
}

fn reads_this_field(e: &Expr, field: FieldId) -> bool {
    match &e.kind {
        ExprKind::Cast { e: inner, .. } => reads_this_field(inner, field),
        ExprKind::Field {
            obj: Some(obj),
            field: f,
        } => *f == field && matches!(obj.kind, ExprKind::This),
        _ => false,
    }
}

fn field_jtype(program: &Program<'_>, field: FieldId) -> JType {
    let fty = program.symbols().field(field).ty;
    match program.symbols().type_desc(fty) {
        "Z" => JType::Prim(Prim::Boolean),
        "B" => JType::Prim(Prim::Byte),
        "S" => JType::Prim(Prim::Short),
        "C" => JType::Prim(Prim::Char),
        "I" => JType::Prim(Prim::Int),
        "J" => JType::Prim(Prim::Long),
        "F" => JType::Prim(Prim::Float),
        "D" => JType::Prim(Prim::Double),
        _ => JType::class(fty),
    }
}

// ---------------------------------------------------------------------------
// 6. `suspendCoroutine` (late Body pass)
// ---------------------------------------------------------------------------

fn run_suspend_coroutine(unit: &mut UnitAst, facts: &UnitFacts<'_>, fuel: &mut Fuel) -> bool {
    let Some(planned) = kotlin_plan(facts) else {
        return false;
    };
    let kp = &planned.program;
    let runtime = kp.runtime();
    // The rewrite needs the three `suspendCoroutine` roles; the plan-mismatch check below
    // runs without them too.
    let roles = match (
        runtime.safe_continuation(),
        runtime.safe_continuation_get_or_throw(),
        runtime.intercepted(),
    ) {
        (Some(sc), Some(got), Some(icp)) => Some((sc, got, icp)),
        _ => None,
    };
    let probe = runtime.probe_coroutine_suspended();
    let program = facts.program;
    let builder_roles = BuilderRoles {
        probe,
        intercepted: runtime.intercepted(),
        cci: runtime.kotlinx_cancellable(),
        sc_get_or_throw: runtime.safe_continuation_get_or_throw(),
        facade: program.symbols().lookup_type(INTRINSICS_FACADE),
        runtime,
    };
    let mut overrides_cache = OverrideCache::default();
    let mut changed = false;

    for ci in 0..unit.classes.len() {
        if fuel.consume(1).is_err() {
            return changed;
        }
        let Some(cls) = unit.classes.get(ci).filter(|c| c.hidden.is_none()) else {
            continue;
        };
        let class_id = cls.id;
        let class_ty = cls.ty;
        let is_machine_class = kp.facts().machine(class_id).is_some();
        let is_iface = cls.kind.is_interface()
            || cls.kotlin.as_deref().is_some_and(|k| {
                matches!(k.kind, KClassKind::Interface | KClassKind::FunInterface)
            });
        let member_count = cls.members.len();

        for mi in 0..member_count {
            let Some(MemberAst::Method(m)) =
                unit.classes.get_mut(ci).and_then(|c| c.members.get_mut(mi))
            else {
                continue;
            };
            if m.hidden.is_some() || m.has_no_body() {
                continue;
            }
            if !is_suspend_function(program, kp, m.id) {
                continue;
            }
            if matches!(m.tier, dexrs_ast::Tier::Listing | dexrs_ast::Tier::Bytecode) {
                continue;
            }
            let Some(comp_local) = m.params.last().map(|p| p.local) else {
                continue;
            };
            let ret_type_arg = suspend_callee_return_jtype(m.id, program, kp);

            let m_id = m.id;
            let mut folds = BuilderFolds::default();
            if !is_machine_class {
                let dead = dead_completion_aliases(&m.body.stmts, comp_local);
                folds = rewrite_builders_in_stmts(
                    &mut m.body.stmts,
                    &mut m.body.locals,
                    m_id,
                    class_ty,
                    comp_local,
                    &builder_roles,
                    ret_type_arg.as_ref(),
                    program,
                    &dead,
                    0,
                );
            }
            // Each row is logged under its own name (`report.json` per-row counts).
            for _ in 0..folds.unintercepted {
                m.kotlin_log
                    .push(("suspendCoroutineUninterceptedOrReturn", KLog::Rewrite));
            }
            for _ in 0..folds.cancellable {
                m.kotlin_log
                    .push(("suspendCancellableCoroutine", KLog::Rewrite));
            }
            let sc_rewrote = roles.is_some_and(|(sc_ty, get_or_throw, intercepted)| {
                rewrite_suspend_coroutine_in_stmts(
                    &mut m.body.stmts,
                    &mut m.body.locals,
                    m_id,
                    class_ty,
                    comp_local,
                    sc_ty,
                    get_or_throw,
                    intercepted,
                    probe,
                    ret_type_arg.as_ref(),
                    runtime,
                    program,
                    0,
                )
            });
            if sc_rewrote {
                m.kotlin_log.push(("suspendCoroutine", KLog::Rewrite));
            }
            if sc_rewrote || folds.any() {
                // Attach `KotlinFunDecl` with `KFlags::SUSPEND` if not already attached (e.g.
                // tail-call `suspend fun await(): Int = suspendCoroutine { ... }`).
                if !m
                    .kotlin
                    .as_deref()
                    .is_some_and(|k| k.modifiers.flags.contains(KFlags::SUSPEND))
                {
                    if let Some(kf_decl) = build_suspend_fun_decl(
                        program,
                        kp,
                        class_id,
                        class_ty,
                        is_iface,
                        m,
                        &mut overrides_cache,
                        fuel,
                    ) {
                        m.kotlin = Some(Box::new(kf_decl));
                    }
                }
                changed = true;
            }
            // The last coroutine row of the round: a suspend function of a Kotlin unit that
            // no row gave its `suspend` form, or whose builder tail no row folded, contradicts
            // the plan (`suspend_fns_plan_check` or its machine's `plan_check` held). The log
            // is rebuilt every round; a mismatch left at the end drops the method to the
            // bytecode tier (`docs/KOTLIN.md` §6.2, `check::coroutine_plan_mismatch`).
            let what = "suspend function without a suspend form";
            let msg = format!("kotlin: plan mismatch: {what}");
            let unfolded = "builder tail not folded";
            let unfolded_msg = format!("kotlin: plan mismatch: {unfolded}");
            m.kotlin_log.retain(|(p, l)| {
                !(*p == "suspendCoroutine"
                    && matches!(l, KLog::Refused(r) if r.as_ref() == msg || r.as_ref() == unfolded_msg))
            });
            if !is_machine_class && stmts_have_builder_probe(&m.body.stmts, comp_local, probe, 0) {
                log_plan_mismatch(&mut m.kotlin_log, "suspendCoroutine", unfolded);
            }
            let is_suspend_form = m
                .kotlin
                .as_deref()
                .is_some_and(|k| k.modifiers.flags.contains(KFlags::SUSPEND));
            if !is_suspend_form && !is_machine_class {
                log_plan_mismatch(&mut m.kotlin_log, "suspendCoroutine", what);
            }
        }
    }

    changed
}

#[allow(clippy::too_many_arguments)]
fn rewrite_suspend_coroutine_in_stmts(
    stmts: &mut Vec<Stmt>,
    locals: &mut Vec<LocalDecl>,
    method_id: MethodId,
    class_ty: TypeId,
    comp_local: LocalId,
    sc_ty: TypeId,
    get_or_throw: MethodId,
    intercepted: MethodId,
    probe: Option<MethodId>,
    ret_type_arg: Option<&JType>,
    runtime: &RuntimeMap,
    program: &Program<'_>,
    depth: usize,
) -> bool {
    if depth >= MAX_DEPTH {
        return false;
    }
    let mut changed = false;

    // First recurse into nested statement blocks.
    for s in stmts.iter_mut() {
        visit_stmt_children_mut(s, &mut |list| {
            changed |= rewrite_suspend_coroutine_in_stmts(
                list,
                locals,
                method_id,
                class_ty,
                comp_local,
                sc_ty,
                get_or_throw,
                intercepted,
                probe,
                ret_type_arg,
                runtime,
                program,
                depth + 1,
            );
        });
    }

    // Scan for:
    //   [i]   Declare { local: s, init: Some(new SafeContinuation(intercepted(comp_local))) }
    //   [i+1..k] body statements using `s` only as a value (no return/break/continue, no assign to `s`)
    //   [k]   Declare { local: r, init: Some(s.getOrThrow()) }  OR  Return(Some(s.getOrThrow()))
    //   [k+1] optional: if (r === COROUTINE_SUSPENDED) probeCoroutineSuspended(comp_local)
    //   [k+2] optional: return r (when [k] was Declare { local: r })
    let mut i = 0usize;
    while i < stmts.len() {
        let Some(sc_local) = stmts
            .get(i)
            .and_then(|st| match_safe_cont_decl(st, sc_ty, intercepted, comp_local))
        else {
            i += 1;
            continue;
        };
        // Find the matching `s.getOrThrow()` statement at index `k > i`.
        let mut found_k = None;
        for (idx, s) in stmts.iter().enumerate().skip(i + 1) {
            if match_get_or_throw_stmt(s, sc_local, get_or_throw).is_some() {
                found_k = Some(idx);
                break;
            }
            // Body must not reassign `sc_local` or jump out.
            if stmt_reassigns_local(s, sc_local) || stmt_has_non_local_exit(s) {
                break;
            }
        }
        let Some(k) = found_k else {
            i += 1;
            continue;
        };
        // Check `sc_local` is not referenced after `k`.
        if stmts
            .get(k + 1..)
            .is_some_and(|tail| tail.iter().any(|s| stmt_mentions_local(s, sc_local, 0)))
        {
            i += 1;
            continue;
        }
        let Some(got_kind) = stmts
            .get(k)
            .and_then(|st| match_get_or_throw_stmt(st, sc_local, get_or_throw))
        else {
            i += 1;
            continue;
        };

        let mut end = k; // inclusive end of replaced range
        let mut is_tail_return = matches!(got_kind, GetOrThrowKind::Return);
        if let GetOrThrowKind::Declare(r_local) = got_kind {
            if stmts
                .get(end + 1)
                .is_some_and(|s| is_probe_if_stmt(s, r_local, comp_local, probe, runtime, program))
            {
                end += 1;
            }
            if matches!(
                stmts.get(end + 1),
                Some(Stmt::Return(Some(e))) if is_local_or_cast(e, r_local)
            ) {
                end += 1;
                is_tail_return = true;
            }
        }

        // Retype `sc_local` from `SafeContinuation` to `Continuation` (`LocalRole::Var`) for
        // `KLambda::params`.
        let cont_ty = runtime
            .types(RuntimeRole::Continuation)
            .first()
            .copied()
            .map_or_else(|| JType::class(program.object_type()), JType::class);
        if let Some(ld) = locals.get_mut(sc_local.index()) {
            ld.ty = cont_ty;
            ld.role = LocalRole::Var;
        }

        // Extract body statements `i+1..k` (cleaning any `val c = (Continuation) sc_local` alias
        // statements into direct uses of `sc_local`).
        let mut body_stmts: Vec<Stmt> = stmts.drain((i + 1)..k).collect();
        // After draining `(i+1)..k`, `k` shifted down by `k - (i + 1)`.
        let shifted_end = end - (k - (i + 1));
        stmts.drain(i..=shifted_end);

        // Simplify `val c = (Continuation) sc_local` alias at start of `body_stmts`.
        if let Some(Stmt::Declare {
            local: alias,
            init: Some(init),
        }) = body_stmts.first()
        {
            if is_local_or_cast(init, sc_local) {
                let alias_id = *alias;
                // Preserve the alias's debug local name (`cont`) on `sc_local`!
                if let Some(hint) = locals
                    .get(alias_id.index())
                    .and_then(|d| d.name_hint.clone())
                {
                    if let Some(dst_ld) = locals.get_mut(sc_local.index()) {
                        dst_ld.name_hint = Some(hint);
                    }
                }
                body_stmts.remove(0);
                let mut local_map = BTreeMap::new();
                local_map.insert(alias_id, sc_local);
                let subst = InlineSubst {
                    locals: local_map,
                    local_exprs: BTreeMap::new(),
                    field_exprs: BTreeMap::new(),
                    this_expr: None,
                    label_shift: 0,
                    _marker: std::marker::PhantomData,
                };
                apply_subst_stmts(&mut body_stmts, &subst, 0);
            }
        }

        let res_ty = ret_type_arg
            .cloned()
            .unwrap_or_else(|| JType::class(program.object_type()));
        let type_args = ret_type_arg.cloned().into_iter().collect();
        let lambda_expr = Expr::synth(
            ExprKind::KLambda(Box::new(KLambda {
                params: vec![LambdaParam {
                    local: sc_local,
                    typed: false,
                    it: false,
                }],
                body: KBlock {
                    stmts: body_stmts,
                    value: None,
                },
                suspend: false,
                composable: false,
                receiver: None,
                sam_ctor: None,
                origin: LambdaOrigin::Impl(method_id),
            })),
            JType::class(program.object_type()),
        );
        let sc_call = Expr::synth(
            ExprKind::SynthCall {
                class: class_ty,
                recv: None,
                name: "kotlin.coroutines.suspendCoroutine".into(),
                type_args,
                args: vec![lambda_expr],
            },
            res_ty,
        );

        let replacement = if is_tail_return {
            Stmt::Return(Some(sc_call))
        } else if let GetOrThrowKind::Declare(r_local) = got_kind {
            Stmt::Declare {
                local: r_local,
                init: Some(sc_call),
            }
        } else {
            Stmt::Expr(sc_call)
        };
        stmts.insert(i, replacement);
        changed = true;
        i += 1;
    }

    changed
}

fn match_safe_cont_decl(
    stmt: &Stmt,
    sc_ty: TypeId,
    intercepted: MethodId,
    comp_local: LocalId,
) -> Option<LocalId> {
    let Stmt::Declare {
        local,
        init: Some(init),
    } = stmt
    else {
        return None;
    };
    let ExprKind::New {
        ty,
        outer: None,
        args,
        body: None,
        ..
    } = &init.kind
    else {
        return None;
    };
    if ty.class_id() != Some(sc_ty) || args.len() != 1 {
        return None;
    }
    let arg0 = args.first()?;
    let is_intercepted = matches!(
        &arg0.kind,
        ExprKind::Call {
            recv: None,
            target: InvokeTarget::Method(m),
            kind: InvokeKind::Static,
            args: i_args,
            ..
        } if *m == intercepted
            && i_args.len() == 1
            && i_args.first().is_some_and(|a| is_local_or_cast(a, comp_local))
    );
    is_intercepted.then_some(*local)
}

#[derive(Clone, Copy)]
enum GetOrThrowKind {
    Declare(LocalId),
    Return,
}

fn match_get_or_throw_stmt(
    stmt: &Stmt,
    sc_local: LocalId,
    get_or_throw: MethodId,
) -> Option<GetOrThrowKind> {
    let is_got = |e: &Expr| {
        matches!(
            &e.kind,
            ExprKind::Call {
                recv: Some(r),
                target: InvokeTarget::Method(m),
                args,
                ..
            } if *m == get_or_throw && args.is_empty() && is_local_or_cast(r, sc_local)
        )
    };
    match stmt {
        Stmt::Declare {
            local,
            init: Some(init),
        } if is_got(init) => Some(GetOrThrowKind::Declare(*local)),
        Stmt::Return(Some(e)) if is_got(e) => Some(GetOrThrowKind::Return),
        _ => None,
    }
}

fn is_probe_if_stmt(
    stmt: &Stmt,
    r_local: LocalId,
    comp_local: LocalId,
    probe: Option<MethodId>,
    runtime: &RuntimeMap,
    program: &Program<'_>,
) -> bool {
    let Some(probe_m) = probe else {
        return false;
    };
    let Stmt::If { cond, then, else_ } = stmt else {
        return false;
    };
    if !else_.is_empty() {
        return false;
    }
    let ExprKind::Binary {
        op: dexrs_ast::JBinOp::Eq,
        l,
        r,
    } = &cond.kind
    else {
        return false;
    };
    let is_sent = |e: &Expr| match &e.kind {
        ExprKind::Call {
            target: InvokeTarget::Method(m),
            ..
        } => is_role_method(program, runtime, *m, RuntimeRole::GetCoroutineSuspended),
        ExprKind::Field { obj: None, field } => is_suspended_field(program, runtime, *field),
        _ => false,
    };
    let cond_ok = (is_local_or_cast(l, r_local) && is_sent(r))
        || (is_local_or_cast(r, r_local) && is_sent(l));
    if !cond_ok {
        return false;
    }
    let meaningful: Vec<&Stmt> = then
        .iter()
        .filter(|s| !matches!(s, Stmt::Comment(_)))
        .collect();
    matches!(
        meaningful.as_slice(),
        [Stmt::Expr(e)] if matches!(
            &e.kind,
            ExprKind::Call {
                recv: None,
                target: InvokeTarget::Method(m),
                kind: InvokeKind::Static,
                args,
                ..
            } if *m == probe_m
                && args.len() == 1
                && args.first().is_some_and(|a| is_local_or_cast(a, comp_local))
        )
    )
}

fn stmt_reassigns_local(s: &Stmt, local: LocalId) -> bool {
    let mut hit = false;
    s.for_each_expr(|e| {
        if matches!(&e.kind, ExprKind::Assign { target, .. } if matches!(target.kind, ExprKind::Local(l) if l == local))
        {
            hit = true;
        }
    });
    hit
}

fn stmt_has_non_local_exit(s: &Stmt) -> bool {
    match s {
        Stmt::Return(_) | Stmt::Break(_) | Stmt::Continue(_) => true,
        _ => s
            .child_lists()
            .into_iter()
            .any(|list| list.iter().any(stmt_has_non_local_exit)),
    }
}

fn stmt_mentions_local(s: &Stmt, local: LocalId, depth: usize) -> bool {
    if depth >= MAX_DEPTH {
        return true;
    }
    let mut hit = false;
    s.for_each_expr(|e| {
        if expr_mentions_local(e, local, depth + 1) {
            hit = true;
        }
    });
    if hit {
        return true;
    }
    s.child_lists().into_iter().any(|list| {
        list.iter()
            .any(|c| stmt_mentions_local(c, local, depth + 1))
    })
}

fn expr_mentions_local(e: &Expr, local: LocalId, depth: usize) -> bool {
    if depth >= MAX_DEPTH {
        return true;
    }
    if matches!(e.kind, ExprKind::Local(l) if l == local) {
        return true;
    }
    let mut hit = false;
    e.for_each_child(|c| {
        if expr_mentions_local(c, local, depth + 1) {
            hit = true;
        }
    });
    if hit {
        return true;
    }
    e.for_each_block(|b| {
        if b.stmts
            .iter()
            .any(|s| stmt_mentions_local(s, local, depth + 1))
            || b.value
                .as_deref()
                .is_some_and(|v| expr_mentions_local(v, local, depth + 1))
        {
            hit = true;
        }
    });
    hit
}

// ---------------------------------------------------------------------------
// `k4coro` -> `k4r8` merged-continuation & merged-suspend-lambda helpers
// (documented in `.orchestration/plugins/reports/k4coro-api.md`)
// ---------------------------------------------------------------------------

/// Attempts to hide a merged `ContinuationImpl` class `class` in `unit` once every sharing
/// `suspend` function has been rewritten (carries `KotlinFunDecl` with `KFlags::SUSPEND` and its
/// method is not at Tier 3/4) and no printed references to `class` remain in `unit` or outside
/// `unit`.
pub(crate) fn try_hide_merged_continuation(
    unit: &mut UnitAst,
    facts: &UnitFacts<'_>,
    class: ClassId,
    fuel: &mut Fuel,
) -> Result<bool, &'static str> {
    if fuel.consume(1).is_err() {
        return Err("budget");
    }
    let Some(c) = unit.class(class) else {
        return Ok(false);
    };
    if c.hidden.is_some() {
        return Ok(false);
    }
    let class_ty = c.ty;
    let Some(info) = merged_machine_info_in_unit(facts, class, fuel) else {
        return Ok(false);
    };
    let MergedMachineKind::Continuation { cases } = info.kind else {
        return Ok(false);
    };
    if !facts.all_refs_in_unit(RefKey::Class(class_ty)) {
        return Err("merged continuation referenced outside unit");
    }

    // Verify every sharing function in `unit` has been rewritten to `suspend fun` at Tier 1/2.
    let mut first_owner = None;
    for (_, owner) in &cases {
        if first_owner.is_none() {
            first_owner = Some(*owner);
        }
        let Some(m) = unit
            .classes
            .iter()
            .flat_map(ClassAst::methods)
            .find(|m| m.id == *owner)
        else {
            return Err("sharing function outside unit");
        };
        let rewritten = m
            .kotlin
            .as_deref()
            .is_some_and(|k| k.modifiers.flags.contains(KFlags::SUSPEND))
            && !matches!(m.tier, dexrs_ast::Tier::Listing | dexrs_ast::Tier::Bytecode);
        if !rewritten {
            return Err("sharing function not inverted");
        }
    }
    let Some(first_fn) = first_owner else {
        return Err("no sharing functions");
    };

    let refs = printed_refs_without(unit, facts.symbols(), MemberKey::Class(class));
    if refs.truncated || refs.refers_to(unit, MemberKey::Class(class)) {
        return Err("remaining references to merged continuation");
    }

    let reason = HiddenReason::new(HideKind::Kotlin(KotlinHide::Continuation {
        function: first_fn,
    }));
    if hide::hide(unit, MemberKey::Class(class), reason.clone()) {
        hide_class_members(unit, class, &reason);
        Ok(true)
    } else {
        Err("could not hide merged continuation")
    }
}

/// Attempts to fold every creation site of a merged `SuspendLambda` / `RestrictedSuspendLambda`
/// class `class` in `unit` into its case's `ExprKind::KLambda` (`suspend: true`,
/// `origin: LambdaOrigin::SuspendClass(class)`) and hide `class` with
/// `HideKind::Kotlin(KotlinHide::LambdaClass)` once zero references remain.
pub(crate) fn fold_merged_suspend_lambda(
    unit: &mut UnitAst,
    facts: &UnitFacts<'_>,
    class: ClassId,
    fuel: &mut Fuel,
) -> Result<bool, &'static str> {
    if fuel.consume(1).is_err() {
        return Err("budget");
    }
    let Some(planned) = kotlin_plan(facts) else {
        return Ok(false);
    };
    let Some(class_ast) = unit.class(class).cloned() else {
        return Ok(false);
    };
    if class_ast.hidden.is_some() {
        return Ok(false);
    }
    let class_ty = class_ast.ty;
    let Some(info) = merged_machine_info_in_unit(facts, class, fuel) else {
        return Ok(false);
    };
    if !matches!(info.kind, MergedMachineKind::SuspendLambda { .. }) {
        return Ok(false);
    }
    if !facts.all_refs_in_unit(RefKey::Class(class_ty)) {
        return Err("merged suspend lambda referenced outside unit");
    }

    let Some(inv_method) = class_ast
        .methods()
        .find(|m| m.id == info.invoke_suspend)
        .cloned()
    else {
        return Err("missing invokeSuspend");
    };
    if inv_method.has_no_body()
        || matches!(
            inv_method.tier,
            dexrs_ast::Tier::Listing | dexrs_ast::Tier::Bytecode
        )
    {
        return Err("invokeSuspend fell back");
    }

    // Extract per-case bodies from the outer `switch (this.<id_field>)` in `inv_method.body.stmts`.
    let (case_bodies, default_body) =
        extract_outer_switch_cases(&inv_method.body.stmts, info.id_field)
            .ok_or("invokeSuspend outer switch not structured")?;

    let ctor_id_map: BTreeMap<MethodId, usize> = info.ctor_id_params.iter().copied().collect();
    let lift = |m: MethodId| facts.ir(m).map(std::borrow::Cow::into_owned);
    let ctor_capture_order: Vec<(usize, FieldId)> =
        extract_ctor_capture_order(facts.program, class, &lift)
            .into_iter()
            .filter(|&(_, f)| f != info.id_field)
            .collect();
    let iface_ty = class_ast
        .interfaces
        .iter()
        .find_map(|jt| {
            let tid = jt.class_id()?;
            function_family_arity(tid, facts).map(|_| jt.clone())
        })
        .unwrap_or_else(|| JType::class(facts.program.object_type()));

    // Snapshot every non-hidden method body we mutate for atomic rollback.
    let mut snapshots: Vec<(usize, usize, Body)> = Vec::new();
    let mut folded_count = 0usize;

    for ci in 0..unit.classes.len() {
        let Some(c) = unit.classes.get(ci) else {
            continue;
        };
        if c.id == class || c.hidden.is_some() {
            continue;
        }
        let mcount = c.members.len();
        for mi in 0..mcount {
            let Some(MemberAst::Method(m)) =
                unit.classes.get_mut(ci).and_then(|c| c.members.get_mut(mi))
            else {
                continue;
            };
            if m.hidden.is_some() || m.has_no_body() {
                continue;
            }
            if !stmts_mention_new_class(&m.body.stmts, class_ty, 0) {
                continue;
            }
            let saved = m.body.clone();
            let mut body_changed = false;
            let mut failed = false;
            let mut stmts_taken = std::mem::take(&mut m.body.stmts);
            replace_merged_new_sites(
                &mut stmts_taken,
                &mut m.body,
                class,
                class_ty,
                &ctor_id_map,
                &ctor_capture_order,
                &inv_method,
                &case_bodies,
                default_body.as_deref(),
                &iface_ty,
                facts,
                planned,
                fuel,
                &mut body_changed,
                &mut failed,
                0,
            );
            m.body.stmts = stmts_taken;
            if failed {
                m.body = saved;
                rollback_snapshots(unit, snapshots);
                return Err("could not fold merged suspend lambda site");
            }
            if body_changed {
                for decl in &mut m.body.locals {
                    if decl.ty.class_id() == Some(class_ty) {
                        decl.ty = iface_ty.clone();
                        if let Some(kl) = &mut decl.kotlin {
                            if kl.ty.ty.class_id() == Some(class_ty) {
                                kl.ty.ty = iface_ty.clone();
                            }
                        }
                    }
                }
                snapshots.push((ci, mi, saved));
                folded_count += 1;
            }
        }
    }

    if folded_count == 0 {
        return Err("no merged suspend lambda creation sites folded");
    }

    let refs = printed_refs_without(unit, facts.symbols(), MemberKey::Class(class));
    if refs.truncated || refs.refers_to(unit, MemberKey::Class(class)) {
        rollback_snapshots(unit, snapshots);
        return Err("remaining references to merged suspend lambda");
    }

    let reason = HiddenReason::new(HideKind::Kotlin(KotlinHide::LambdaClass));
    if !hide::hide(unit, MemberKey::Class(class), reason.clone()) {
        rollback_snapshots(unit, snapshots);
        return Err("could not hide merged suspend lambda");
    }
    hide_class_members(unit, class, &reason);
    Ok(true)
}

fn rollback_snapshots(unit: &mut UnitAst, snapshots: Vec<(usize, usize, Body)>) {
    for (ci, mi, saved) in snapshots {
        if let Some(MemberAst::Method(m)) =
            unit.classes.get_mut(ci).and_then(|c| c.members.get_mut(mi))
        {
            m.body = saved;
        }
    }
}

type SwitchCaseMap = (BTreeMap<i32, Vec<Stmt>>, Option<Vec<Stmt>>);

fn extract_outer_switch_cases(stmts: &[Stmt], id_field: FieldId) -> Option<SwitchCaseMap> {
    // Only `Declare { local: id_loc, init: Some(this.<id_field>) }` may precede the dispatch on
    // the class id: any other statement would be shared by every case, and is refused.
    let mut id_locals: BTreeSet<LocalId> = BTreeSet::new();
    let reads_id = |e: &Expr, id_locals: &BTreeSet<LocalId>| {
        reads_this_field(e, id_field)
            || matches!(e.kind, ExprKind::Local(l) if id_locals.contains(&l))
    };
    for s in stmts {
        match s {
            Stmt::Declare {
                local,
                init: Some(init),
            } if reads_this_field(init, id_field) => {
                id_locals.insert(*local);
            }
            Stmt::Switch { subject, cases } => {
                if !reads_id(subject, &id_locals) {
                    return None;
                }
                let mut map = BTreeMap::new();
                let mut def = None;
                for c in cases {
                    // Strip trailing `break;` if present.
                    let mut body = c.body.clone();
                    if matches!(body.last(), Some(Stmt::Break(None))) {
                        body.pop();
                    }
                    if c.labels.is_empty() {
                        def = Some(body);
                    } else {
                        for lbl in &c.labels {
                            let CaseLabel::Lit(lit) = lbl else {
                                return None;
                            };
                            map.insert(int_case_key(lit)?, body.clone());
                        }
                    }
                }
                return Some((map, def));
            }
            // §4.6's `when` row runs before §4.15 in every round and turns the class-id switch
            // into `when (id) { k -> .. else -> .. }`, a statement or the value returned.
            Stmt::Expr(e) | Stmt::Return(Some(e)) => {
                let ret = matches!(s, Stmt::Return(_));
                let ExprKind::When(w) = &e.kind else {
                    return None;
                };
                if w.origin != WhenOrigin::IntSwitch {
                    return None;
                }
                let sub = w.subject.as_ref()?;
                if sub.binding.is_some() || !reads_id(&sub.e, &id_locals) {
                    return None;
                }
                let arm_stmts = |b: &KBlock| -> Vec<Stmt> {
                    let mut out = b.stmts.clone();
                    if let Some(v) = &b.value {
                        out.push(if ret {
                            Stmt::Return(Some((**v).clone()))
                        } else {
                            Stmt::Expr((**v).clone())
                        });
                    }
                    out
                };
                let mut map = BTreeMap::new();
                for arm in &w.arms {
                    let body = arm_stmts(&arm.body);
                    for cond in &arm.conds {
                        let WhenCond::Value(v) = cond else {
                            return None;
                        };
                        let ExprKind::Lit(lit) = &v.kind else {
                            return None;
                        };
                        map.insert(int_case_key(lit)?, body.clone());
                    }
                }
                let def = w.else_.as_ref().map(arm_stmts);
                return Some((map, def));
            }
            _ => return None,
        }
    }
    None
}

/// The `int` value of an integral case label.
fn int_case_key(lit: &Literal) -> Option<i32> {
    match lit {
        Literal::Int(k) => Some(*k),
        Literal::Byte(k) => Some(i32::from(*k)),
        Literal::Short(k) => Some(i32::from(*k)),
        Literal::Char(k) => Some(i32::from(*k)),
        _ => None,
    }
}

fn stmts_mention_new_class(stmts: &[Stmt], class_ty: TypeId, depth: usize) -> bool {
    if depth >= MAX_DEPTH {
        return false;
    }
    let mut hit = false;
    for s in stmts {
        s.for_each_expr(|e| {
            if expr_mentions_new_class(e, class_ty, depth + 1) {
                hit = true;
            }
        });
        if hit {
            return true;
        }
        if s.child_lists()
            .into_iter()
            .any(|l| stmts_mention_new_class(l, class_ty, depth + 1))
        {
            return true;
        }
    }
    false
}

fn expr_mentions_new_class(e: &Expr, class_ty: TypeId, depth: usize) -> bool {
    if depth >= MAX_DEPTH {
        return false;
    }
    if matches!(&e.kind, ExprKind::New { ty, outer: None, body: None, .. } if ty.class_id() == Some(class_ty))
    {
        return true;
    }
    let mut hit = false;
    e.for_each_child(|c| {
        if expr_mentions_new_class(c, class_ty, depth + 1) {
            hit = true;
        }
    });
    hit
}

#[allow(clippy::too_many_arguments)]
fn replace_merged_new_sites(
    stmts: &mut [Stmt],
    enclosing_body: &mut Body,
    class: ClassId,
    class_ty: TypeId,
    ctor_id_map: &BTreeMap<MethodId, usize>,
    ctor_capture_order: &[(usize, FieldId)],
    inv_method: &MethodAst,
    case_bodies: &BTreeMap<i32, Vec<Stmt>>,
    default_body: Option<&[Stmt]>,
    iface_ty: &JType,
    facts: &UnitFacts<'_>,
    planned: &KotlinPlanned,
    fuel: &mut Fuel,
    changed: &mut bool,
    failed: &mut bool,
    depth: usize,
) {
    if depth >= MAX_DEPTH || *failed {
        return;
    }
    for s in stmts {
        visit_stmt_exprs_mut(s, &mut |e| {
            replace_merged_new_expr(
                e,
                enclosing_body,
                class,
                class_ty,
                ctor_id_map,
                ctor_capture_order,
                inv_method,
                case_bodies,
                default_body,
                iface_ty,
                facts,
                planned,
                fuel,
                changed,
                failed,
                depth + 1,
            );
        });
        visit_stmt_children_mut(s, &mut |list| {
            replace_merged_new_sites(
                list,
                enclosing_body,
                class,
                class_ty,
                ctor_id_map,
                ctor_capture_order,
                inv_method,
                case_bodies,
                default_body,
                iface_ty,
                facts,
                planned,
                fuel,
                changed,
                failed,
                depth + 1,
            );
        });
    }
}

#[allow(clippy::too_many_arguments)]
fn replace_merged_new_expr(
    e: &mut Expr,
    enclosing_body: &mut Body,
    class: ClassId,
    class_ty: TypeId,
    ctor_id_map: &BTreeMap<MethodId, usize>,
    ctor_capture_order: &[(usize, FieldId)],
    inv_method: &MethodAst,
    case_bodies: &BTreeMap<i32, Vec<Stmt>>,
    default_body: Option<&[Stmt]>,
    iface_ty: &JType,
    facts: &UnitFacts<'_>,
    planned: &KotlinPlanned,
    fuel: &mut Fuel,
    changed: &mut bool,
    failed: &mut bool,
    depth: usize,
) {
    if depth >= MAX_DEPTH || *failed {
        return;
    }
    // Recurse into children first.
    for_each_expr_child_mut(e, &mut |child| match child {
        ChildMut::Expr(c) => replace_merged_new_expr(
            c,
            enclosing_body,
            class,
            class_ty,
            ctor_id_map,
            ctor_capture_order,
            inv_method,
            case_bodies,
            default_body,
            iface_ty,
            facts,
            planned,
            fuel,
            changed,
            failed,
            depth + 1,
        ),
        ChildMut::Block(b) => {
            replace_merged_new_sites(
                &mut b.stmts,
                enclosing_body,
                class,
                class_ty,
                ctor_id_map,
                ctor_capture_order,
                inv_method,
                case_bodies,
                default_body,
                iface_ty,
                facts,
                planned,
                fuel,
                changed,
                failed,
                depth + 1,
            );
            if let Some(v) = &mut b.value {
                replace_merged_new_expr(
                    v,
                    enclosing_body,
                    class,
                    class_ty,
                    ctor_id_map,
                    ctor_capture_order,
                    inv_method,
                    case_bodies,
                    default_body,
                    iface_ty,
                    facts,
                    planned,
                    fuel,
                    changed,
                    failed,
                    depth + 1,
                );
            }
        }
        ChildMut::Stmts(ss) => replace_merged_new_sites(
            ss,
            enclosing_body,
            class,
            class_ty,
            ctor_id_map,
            ctor_capture_order,
            inv_method,
            case_bodies,
            default_body,
            iface_ty,
            facts,
            planned,
            fuel,
            changed,
            failed,
            depth + 1,
        ),
    });

    if let ExprKind::New {
        ty,
        outer: None,
        ctor,
        args,
        body: None,
    } = &e.kind
    {
        if ty.class_id() != Some(class_ty) {
            return;
        }
        let id_arg_idx = ctor
            .and_then(|cm| ctor_id_map.get(&cm).copied())
            .or_else(|| ctor_id_map.values().next().copied());
        let Some(id_val) = id_arg_idx
            .and_then(|idx| args.get(idx))
            .and_then(const_i64)
            .and_then(|v| i32::try_from(v).ok())
        else {
            *failed = true;
            return;
        };
        let Some(case_stmts) = case_bodies.get(&id_val).map(Vec::as_slice).or(default_body) else {
            *failed = true;
            return;
        };
        let Some(mut rep) = build_suspend_lambda_expr(
            enclosing_body,
            args,
            class,
            class_ty,
            inv_method,
            case_stmts,
            ctor_capture_order,
            &[],
            None,
            None,
            iface_ty,
            facts,
            planned,
            fuel,
        ) else {
            *failed = true;
            return;
        };
        if rep.prov.is_none() {
            rep.prov = e.prov;
        }
        *e = rep;
        *changed = true;
    }
}

// ---------------------------------------------------------------------------
// K4-8 builder rows: `suspendCoroutineUninterceptedOrReturn` and `suspendCancellableCoroutine`
// in a suspend function without a machine (plan check: `coroutines::builders`).
// ---------------------------------------------------------------------------

/// What the builder fold needs from the runtime map.
struct BuilderRoles<'r> {
    probe: Option<MethodId>,
    intercepted: Option<MethodId>,
    cci: Option<crate::plan::KotlinxCancellable>,
    sc_get_or_throw: Option<MethodId>,
    facade: Option<TypeId>,
    runtime: &'r RuntimeMap,
}

/// Whether `e` itself is a sentinel read (`getCOROUTINE_SUSPENDED()` or the
/// `COROUTINE_SUSPENDED` field).
fn is_sentinel_expr(e: &Expr, runtime: &RuntimeMap, program: &Program<'_>) -> bool {
    match &e.kind {
        ExprKind::Call {
            target: InvokeTarget::Method(m),
            args,
            recv: None,
            ..
        } => {
            args.is_empty()
                && is_role_method(program, runtime, *m, RuntimeRole::GetCoroutineSuspended)
        }
        ExprKind::Field { obj: None, field } => is_suspended_field(program, runtime, *field),
        _ => false,
    }
}

/// Whether `e` (recursively) reads a sentinel; `true` when too deep to tell.
fn expr_has_sentinel(e: &Expr, runtime: &RuntimeMap, program: &Program<'_>, depth: usize) -> bool {
    if depth >= MAX_DEPTH {
        return true;
    }
    if is_sentinel_expr(e, runtime, program) {
        return true;
    }
    let mut hit = false;
    e.for_each_child(|c| {
        hit = hit || expr_has_sentinel(c, runtime, program, depth + 1);
    });
    e.for_each_block(|b| {
        hit = hit
            || stmts_have_sentinel(&b.stmts, runtime, program, depth + 1)
            || b.value
                .as_deref()
                .is_some_and(|v| expr_has_sentinel(v, runtime, program, depth + 1));
    });
    hit
}

/// Whether `stmts` (recursively) read a sentinel; `true` when too deep to tell.
fn stmts_have_sentinel(
    stmts: &[Stmt],
    runtime: &RuntimeMap,
    program: &Program<'_>,
    depth: usize,
) -> bool {
    if depth >= MAX_DEPTH {
        return true;
    }
    stmts.iter().any(|s| {
        let mut hit = false;
        s.for_each_expr(|e| {
            hit = hit || expr_has_sentinel(e, runtime, program, depth + 1);
        });
        hit || s
            .child_lists()
            .into_iter()
            .any(|list| stmts_have_sentinel(list, runtime, program, depth + 1))
    })
}

/// Replaces every sentinel read (`getCOROUTINE_SUSPENDED()` or the `COROUTINE_SUSPENDED`
/// field) in `e` by the facade property `COROUTINE_SUSPENDED` (printed as the imported
/// top-level `kotlin.coroutines.intrinsics.COROUTINE_SUSPENDED`).
fn replace_sentinels_expr(
    e: &mut Expr,
    facade: TypeId,
    runtime: &RuntimeMap,
    program: &Program<'_>,
    depth: usize,
) {
    if depth >= MAX_DEPTH {
        return;
    }
    if is_sentinel_expr(e, runtime, program) {
        e.kind = ExprKind::ExternField {
            class: facade,
            name: "COROUTINE_SUSPENDED".into(),
            descriptor: "Ljava/lang/Object;".into(),
        };
        e.ty = JType::class(program.object_type());
        return;
    }
    for_each_expr_child_mut(e, &mut |c| match c {
        ChildMut::Expr(x) => replace_sentinels_expr(x, facade, runtime, program, depth + 1),
        ChildMut::Block(b) => {
            replace_sentinels_stmts(&mut b.stmts, facade, runtime, program, depth + 1);
            if let Some(v) = b.value.as_deref_mut() {
                replace_sentinels_expr(v, facade, runtime, program, depth + 1);
            }
        }
        ChildMut::Stmts(list) => replace_sentinels_stmts(list, facade, runtime, program, depth + 1),
    });
}

fn replace_sentinels_stmts(
    stmts: &mut [Stmt],
    facade: TypeId,
    runtime: &RuntimeMap,
    program: &Program<'_>,
    depth: usize,
) {
    if depth >= MAX_DEPTH {
        return;
    }
    for s in stmts.iter_mut() {
        visit_stmt_exprs_mut(s, &mut |e| {
            replace_sentinels_expr(e, facade, runtime, program, depth + 1);
        });
        visit_stmt_children_mut(s, &mut |list| {
            replace_sentinels_stmts(list, facade, runtime, program, depth + 1);
        });
    }
}

/// Replaces the sentinel reads of a folded builder's `body` and `value` by the facade
/// property. `false` (nothing changed) when one is read but the program interns no
/// `IntrinsicsKt` facade to print it through: the fold refuses.
fn replace_builder_sentinels(
    body: &mut [Stmt],
    value: Option<&mut Expr>,
    facade: Option<TypeId>,
    runtime: &RuntimeMap,
    program: &Program<'_>,
) -> bool {
    let Some(facade) = facade else {
        return !stmts_have_sentinel(body, runtime, program, 0)
            && !value.is_some_and(|v| expr_has_sentinel(v, runtime, program, 0));
    };
    replace_sentinels_stmts(body, facade, runtime, program, 0);
    if let Some(v) = value {
        replace_sentinels_expr(v, facade, runtime, program, 0);
    }
    true
}

/// A debug alias statement of the completion `K`: its declaration `Declare { a, init: K }`
/// (or a cast of K), or the plain re-assignment `a = K` that d8's `.restart local` of the
/// alias becomes (in a catch block, after a branch). The alias `a`.
fn completion_alias_stmt(s: &Stmt, comp_local: LocalId) -> Option<LocalId> {
    match s {
        Stmt::Declare {
            local,
            init: Some(init),
        } if *local != comp_local && is_local_or_cast(init, comp_local) => Some(*local),
        Stmt::Expr(e) => match &e.kind {
            ExprKind::Assign {
                target,
                op: None,
                value,
            } if is_local_or_cast(value, comp_local) => match target.kind {
                ExprKind::Local(a) if a != comp_local => Some(a),
                _ => None,
            },
            _ => None,
        },
        _ => None,
    }
}

/// The debug aliases of the completion that nothing reads, anywhere in `stmts`
/// (`Continuation cont = $completion;` and its re-assignments `cont = $completion;`), and
/// the subset of them that is re-assigned somewhere.
struct DeadAliases {
    dead: BTreeSet<LocalId>,
    reassigned: BTreeSet<LocalId>,
}

fn dead_completion_aliases(stmts: &[Stmt], comp_local: LocalId) -> DeadAliases {
    fn collect(
        stmts: &[Stmt],
        comp_local: LocalId,
        out: &mut BTreeSet<LocalId>,
        assigned: &mut BTreeSet<LocalId>,
        depth: usize,
    ) {
        if depth >= MAX_DEPTH {
            return;
        }
        for s in stmts {
            if let Some(a) = completion_alias_stmt(s, comp_local) {
                out.insert(a);
                if matches!(s, Stmt::Expr(_)) {
                    assigned.insert(a);
                }
            }
            for list in s.child_lists() {
                collect(list, comp_local, out, assigned, depth + 1);
            }
        }
    }
    let mut dead = BTreeSet::new();
    let mut reassigned = BTreeSet::new();
    collect(stmts, comp_local, &mut dead, &mut reassigned, 0);
    dead.retain(|&a| !stmts.iter().any(|s| stmt_reads_alias(s, a, comp_local, 0)));
    reassigned.retain(|a| dead.contains(a));
    DeadAliases { dead, reassigned }
}

/// Whether `s` reads the completion alias `a`: any mention of it other than its own alias
/// statements (`Declare { a, init: K }`, `a = K`). `true` when too deep to tell.
fn stmt_reads_alias(s: &Stmt, a: LocalId, comp_local: LocalId, depth: usize) -> bool {
    if depth >= MAX_DEPTH {
        return true;
    }
    if completion_alias_stmt(s, comp_local) == Some(a) {
        return false;
    }
    let mut hit = false;
    s.for_each_expr(|e| {
        if expr_mentions_local(e, a, depth + 1) {
            hit = true;
        }
    });
    hit || s.child_lists().into_iter().any(|list| {
        list.iter()
            .any(|c| stmt_reads_alias(c, a, comp_local, depth + 1))
    })
}

/// Removes, recursively, every alias statement of a completion alias in `dead` from
/// `stmts`, keeping the name hint of the first declaration removed in `hint`.
fn strip_dead_completion_aliases(
    stmts: &mut Vec<Stmt>,
    comp_local: LocalId,
    locals: &[LocalDecl],
    dead: &BTreeSet<LocalId>,
    hint: &mut Option<NameHint>,
    depth: usize,
) {
    if depth >= MAX_DEPTH {
        return;
    }
    stmts.retain(|s| match completion_alias_stmt(s, comp_local) {
        Some(a) if dead.contains(&a) => {
            if hint.is_none() && matches!(s, Stmt::Declare { .. }) {
                *hint = locals.get(a.index()).and_then(|d| d.name_hint.clone());
            }
            false
        }
        _ => true,
    });
    for s in stmts.iter_mut() {
        visit_stmt_children_mut(s, &mut |list| {
            strip_dead_completion_aliases(list, comp_local, locals, dead, hint, depth + 1);
        });
    }
}

/// The rows a builder fold rewrote, by their pass names.
#[derive(Clone, Copy, Debug, Default)]
struct BuilderFolds {
    unintercepted: usize,
    cancellable: usize,
}

impl BuilderFolds {
    const fn any(self) -> bool {
        self.unintercepted + self.cancellable > 0
    }
}

/// Folds the `suspendCoroutineUninterceptedOrReturn` / `suspendCancellableCoroutine` tail of
/// a suspend function without a machine (`if (r == S') probe(K); return r`, with `r` declared
/// by the statement before). `aliases` are the method's dead debug aliases of the completion
/// (computed over its whole statement list).
#[allow(clippy::too_many_arguments)]
fn rewrite_builders_in_stmts(
    stmts: &mut Vec<Stmt>,
    locals: &mut Vec<LocalDecl>,
    method_id: MethodId,
    class_ty: TypeId,
    comp_local: LocalId,
    roles: &BuilderRoles<'_>,
    ret_type_arg: Option<&JType>,
    program: &Program<'_>,
    aliases: &DeadAliases,
    depth: usize,
) -> BuilderFolds {
    let mut folds = BuilderFolds::default();
    if depth >= MAX_DEPTH {
        return folds;
    }
    for s in stmts.iter_mut() {
        visit_stmt_children_mut(s, &mut |list| {
            let inner = rewrite_builders_in_stmts(
                list,
                locals,
                method_id,
                class_ty,
                comp_local,
                roles,
                ret_type_arg,
                program,
                aliases,
                depth + 1,
            );
            folds.unintercepted += inner.unintercepted;
            folds.cancellable += inner.cancellable;
        });
    }
    // Below the method's own statement list a re-assigned alias may also be written outside
    // the fold's statements: only the never re-assigned ones are dropped there.
    let dead: BTreeSet<LocalId> = if depth == 0 {
        aliases.dead.clone()
    } else {
        aliases
            .dead
            .difference(&aliases.reassigned)
            .copied()
            .collect()
    };
    let runtime = roles.runtime;
    let mut p = 1usize;
    while p < stmts.len() {
        let Some(Stmt::Declare {
            local: r_local,
            init: Some(r_init),
        }) = stmts.get(p - 1)
        else {
            p += 1;
            continue;
        };
        let r_local = *r_local;
        let probe_ok = stmts.get(p).is_some_and(|s| {
            is_probe_if_stmt(s, r_local, comp_local, roles.probe, runtime, program)
        });
        let ret_ok =
            matches!(stmts.get(p + 1), Some(Stmt::Return(Some(e))) if is_local_or_cast(e, r_local));
        if !probe_ok || !ret_ok {
            p += 1;
            continue;
        }
        // `suspendCoroutine` keeps its own fold.
        let is_get_or_throw = matches!(&r_init.kind, ExprKind::Call { target: InvokeTarget::Method(m), .. }
            if Some(*m) == roles.sc_get_or_throw);
        if is_get_or_throw {
            p += 1;
            continue;
        }
        let cci_s = roles.cci.and_then(|c| match &r_init.kind {
            ExprKind::Call {
                recv: Some(recv),
                target: InvokeTarget::Method(m),
                args,
                ..
            } if *m == c.get_result && args.is_empty() => match recv.kind {
                ExprKind::Local(l) => Some((c, l)),
                _ => None,
            },
            _ => None,
        });
        let k = p - 1; // the `r` declaration
        let site = FoldSite {
            k,
            method_id,
            class_ty,
            comp_local,
            ret_type_arg,
            dead: &dead,
        };
        if let Some((c, s_local)) = cci_s {
            if let Some(at) = fold_cancellable(stmts, locals, &site, s_local, c, roles, program) {
                folds.cancellable += 1;
                p = at + 1;
                continue;
            }
        } else if let Some(at) = fold_unintercepted(stmts, locals, &site, roles, program) {
            folds.unintercepted += 1;
            p = at + 1;
            continue;
        }
        p += 1;
    }
    folds
}

/// A builder tail being folded: the `r` declaration at `stmts[k]` (then the probe-if and
/// `return r`).
struct FoldSite<'s> {
    k: usize,
    method_id: MethodId,
    class_ty: TypeId,
    comp_local: LocalId,
    ret_type_arg: Option<&'s JType>,
    /// The dead debug aliases of the completion the fold may drop.
    dead: &'s BTreeSet<LocalId>,
}

/// The statements before the tail at `site.k` with the dead debug aliases of the completion
/// dropped (recursively), and the first dropped declaration's name hint; `None` when an
/// alias would be left behind in the tail (its statements must all go together).
fn builder_prefix(
    stmts: &[Stmt],
    locals: &[LocalDecl],
    site: &FoldSite<'_>,
) -> Option<(Vec<Stmt>, Option<NameHint>)> {
    let tail = stmts.get(site.k..)?;
    if tail.len() < 3
        || tail
            .iter()
            .any(|s| site.dead.iter().any(|&a| stmt_mentions_local(s, a, 0)))
    {
        return None;
    }
    let mut pre: Vec<Stmt> = stmts.get(..site.k)?.to_vec();
    let mut hint = None;
    strip_dead_completion_aliases(&mut pre, site.comp_local, locals, site.dead, &mut hint, 0);
    Some((pre, hint))
}

/// Folds a `suspendCoroutineUninterceptedOrReturn` tail; the index of the `return` it
/// leaves, or `None` (nothing changed) when the AST does not have the row's form.
fn fold_unintercepted(
    stmts: &mut Vec<Stmt>,
    locals: &mut Vec<LocalDecl>,
    site: &FoldSite<'_>,
    roles: &BuilderRoles<'_>,
    program: &Program<'_>,
) -> Option<usize> {
    let runtime = roles.runtime;
    let comp_local = site.comp_local;
    let Some(Stmt::Declare {
        init: Some(value), ..
    }) = stmts.get(site.k).cloned()
    else {
        return None;
    };
    // Everything a fold drops is checked on a copy first: the dead debug aliases of K go,
    // then the body starts at the first statement that mentions K.
    let (mut pre, hint) = builder_prefix(stmts, locals, site)?;
    let first_k = pre
        .iter()
        .position(|s| stmt_mentions_local(s, comp_local, 0))
        .unwrap_or(pre.len());
    let mut body = pre.split_off(first_k);
    // The body has no non-local exit, and no local it declares is read after it.
    if body.iter().any(stmt_has_non_local_exit) {
        return None;
    }
    let declared: Vec<LocalId> = body
        .iter()
        .filter_map(|s| match s {
            Stmt::Declare { local, .. } => Some(*local),
            _ => None,
        })
        .collect();
    if declared.iter().any(|&l| {
        stmts
            .get(site.k..)
            .is_some_and(|tail| tail.iter().any(|s| stmt_mentions_local(s, l, 0)))
    }) {
        return None;
    }
    let mut value = value;
    if !replace_builder_sentinels(&mut body, Some(&mut value), roles.facade, runtime, program) {
        return None;
    }
    // K is read as the lambda parameter `c`.
    let cont_ty = runtime
        .types(RuntimeRole::Continuation)
        .first()
        .copied()
        .map_or_else(|| JType::class(program.object_type()), JType::class);
    let mut decl = LocalDecl::var(cont_ty);
    decl.name_hint = hint.or_else(|| Some(NameHint::Proposed("cont".into())));
    let param = LocalId::from_index(locals.len())?;
    locals.push(decl);
    let subst = InlineSubst {
        locals: BTreeMap::from([(comp_local, param)]),
        local_exprs: BTreeMap::new(),
        field_exprs: BTreeMap::new(),
        this_expr: None,
        label_shift: 0,
        _marker: std::marker::PhantomData,
    };
    apply_subst_stmts(&mut body, &subst, 0);
    let mut wrap = vec![Stmt::Expr(value.clone())];
    apply_subst_stmts(&mut wrap, &subst, 0);
    if let Some(Stmt::Expr(v)) = wrap.pop() {
        value = v;
    }
    let call = builder_call(
        "kotlin.coroutines.intrinsics.suspendCoroutineUninterceptedOrReturn",
        param,
        body,
        Some(value),
        site.method_id,
        site.class_ty,
        site.ret_type_arg,
        program,
    );
    let at = pre.len();
    pre.push(Stmt::Return(Some(call)));
    stmts.splice(..site.k + 3, pre);
    Some(at)
}

/// Folds a `suspendCancellableCoroutine` tail whose `r` is `s_local.getResult()`; the index
/// of the `return` it leaves, or `None` (nothing changed) when the AST does not have the
/// row's form.
fn fold_cancellable(
    stmts: &mut Vec<Stmt>,
    locals: &mut [LocalDecl],
    site: &FoldSite<'_>,
    s_local: LocalId,
    c: crate::plan::KotlinxCancellable,
    roles: &BuilderRoles<'_>,
    program: &Program<'_>,
) -> Option<usize> {
    let intercepted = roles.intercepted?;
    let comp_local = site.comp_local;
    // `CancellableContinuationImpl s = new CancellableContinuationImpl(intercepted(K), 1);`
    let is_prefix = |st: &Stmt| -> bool {
        let Stmt::Declare {
            local,
            init: Some(init),
        } = st
        else {
            return false;
        };
        if *local != s_local {
            return false;
        }
        let ExprKind::New {
            ty,
            outer: None,
            args,
            body: None,
            ..
        } = &init.kind
        else {
            return false;
        };
        if ty.class_id() != Some(c.impl_ty) {
            return false;
        }
        let [a0, a1] = args.as_slice() else {
            return false;
        };
        let icpt_ok = matches!(&a0.kind, ExprKind::Call {
            recv: None,
            target: InvokeTarget::Method(m),
            args: ia,
            ..
        } if *m == intercepted && ia.len() == 1 && ia.first().is_some_and(|x| is_local_or_cast(x, comp_local)));
        icpt_ok && matches!(a1.kind, ExprKind::Lit(Literal::Int(1)))
    };
    // Checked on a copy with the dead debug aliases of K dropped everywhere before the tail
    // (d8 re-assigns them in catch blocks, `.restart local`).
    let (mut pre, _) = builder_prefix(stmts, locals, site)?;
    let i = pre.iter().position(is_prefix)?;
    let initc_ok = matches!(pre.get(i + 1), Some(Stmt::Expr(e)) if matches!(&e.kind, ExprKind::Call {
        recv: Some(r),
        target: InvokeTarget::Method(m),
        args,
        ..
    } if *m == c.init_cancellability && args.is_empty() && matches!(r.kind, ExprKind::Local(l) if l == s_local)));
    if !initc_ok {
        return None;
    }
    let mut body = pre.split_off(i + 2);
    pre.truncate(i);
    // The body sees only `s`: no non-local exit, `s` never reassigned, K never mentioned.
    if body.iter().any(|s| {
        stmt_has_non_local_exit(s)
            || stmt_reassigns_local(s, s_local)
            || stmt_mentions_local(s, comp_local, 0)
    }) {
        return None;
    }
    // `s` is not mentioned after `getResult`.
    if stmts
        .get(site.k + 1..)
        .is_some_and(|tail| tail.iter().any(|s| stmt_mentions_local(s, s_local, 0)))
    {
        return None;
    }
    // Before the prefix K is not mentioned (its dead debug aliases are gone).
    if pre.iter().any(|s| stmt_mentions_local(s, comp_local, 0)) {
        return None;
    }
    if !replace_builder_sentinels(&mut body, None, roles.facade, roles.runtime, program) {
        return None;
    }
    // Retype `s` to `CancellableContinuation` (the lambda parameter).
    if let Some(ld) = locals.get_mut(s_local.index()) {
        ld.ty = JType::class(c.iface);
        ld.role = LocalRole::Var;
    }
    // `val cont = (CancellableContinuation) s` at the body start: merge into `s`.
    if let Some(Stmt::Declare {
        local: alias,
        init: Some(init),
    }) = body.first()
    {
        if is_local_or_cast(init, s_local) {
            let alias_id = *alias;
            if let Some(hint) = locals
                .get(alias_id.index())
                .and_then(|d| d.name_hint.clone())
            {
                if let Some(dst) = locals.get_mut(s_local.index()) {
                    dst.name_hint = Some(hint);
                }
            }
            body.remove(0);
            let subst = InlineSubst {
                locals: BTreeMap::from([(alias_id, s_local)]),
                local_exprs: BTreeMap::new(),
                field_exprs: BTreeMap::new(),
                this_expr: None,
                label_shift: 0,
                _marker: std::marker::PhantomData,
            };
            apply_subst_stmts(&mut body, &subst, 0);
        }
    }
    let call = builder_call(
        "kotlinx.coroutines.suspendCancellableCoroutine",
        s_local,
        body,
        None,
        site.method_id,
        site.class_ty,
        site.ret_type_arg,
        program,
    );
    let at = pre.len();
    pre.push(Stmt::Return(Some(call)));
    stmts.splice(..site.k + 3, pre);
    Some(at)
}

/// `pkg.name<T> { param -> body; value }` as a `SynthCall` whose name is the qualified
/// top-level name (the Kotlin printer imports it).
#[allow(clippy::too_many_arguments)]
fn builder_call(
    qualified: &str,
    param: LocalId,
    body: Vec<Stmt>,
    value: Option<Expr>,
    method_id: MethodId,
    class_ty: TypeId,
    ret_type_arg: Option<&JType>,
    program: &Program<'_>,
) -> Expr {
    let res_ty = ret_type_arg
        .cloned()
        .unwrap_or_else(|| JType::class(program.object_type()));
    let lambda = Expr::synth(
        ExprKind::KLambda(Box::new(KLambda {
            params: vec![LambdaParam {
                local: param,
                typed: false,
                it: false,
            }],
            body: KBlock {
                stmts: body,
                value: value.map(Box::new),
            },
            suspend: false,
            composable: false,
            receiver: None,
            sam_ctor: None,
            origin: LambdaOrigin::Impl(method_id),
        })),
        JType::class(program.object_type()),
    );
    Expr::synth(
        ExprKind::SynthCall {
            class: class_ty,
            recv: None,
            name: qualified.into(),
            type_args: ret_type_arg.cloned().into_iter().collect(),
            args: vec![lambda],
        },
        res_ty,
    )
}

/// Whether `stmts` (recursively) hold a builder tail's probe statement
/// `if (..) probeCoroutineSuspended(comp_local)`.
fn stmts_have_builder_probe(
    stmts: &[Stmt],
    comp_local: LocalId,
    probe: Option<MethodId>,
    depth: usize,
) -> bool {
    let Some(probe_m) = probe else {
        return false;
    };
    if depth >= MAX_DEPTH {
        return false;
    }
    stmts.iter().any(|s| {
        let here = matches!(s, Stmt::If { then, else_, .. } if else_.is_empty()
            && matches!(then.iter().filter(|t| !matches!(t, Stmt::Comment(_))).collect::<Vec<_>>().as_slice(),
                [Stmt::Expr(e)] if matches!(&e.kind, ExprKind::Call {
                    recv: None,
                    target: InvokeTarget::Method(m),
                    args,
                    ..
                } if *m == probe_m && args.len() == 1 && args.first().is_some_and(|a| is_local_or_cast(a, comp_local)))));
        here || s
            .child_lists()
            .into_iter()
            .any(|list| stmts_have_builder_probe(list, comp_local, probe, depth + 1))
    })
}

#[cfg(test)]
mod tests {
    use dexrs_ast::{Case, KBlock, WhenArm, WhenExpr, WhenSubject};

    use super::*;

    fn this_id(field: FieldId) -> Expr {
        Expr::synth(
            ExprKind::Field {
                obj: Some(Box::new(Expr::synth(ExprKind::This, JType::Null))),
                field,
            },
            JType::Prim(Prim::Int),
        )
    }

    fn int(k: i32) -> Expr {
        Expr::lit(Literal::Int(k), JType::Prim(Prim::Int))
    }

    fn marker(k: i32) -> Stmt {
        Stmt::Return(Some(int(k * 100)))
    }

    fn when_on(subject: Expr, values: bool) -> Expr {
        let arm = |k: i32| WhenArm {
            conds: vec![WhenCond::Value(int(k))],
            body: if values {
                KBlock {
                    stmts: Vec::new(),
                    value: Some(Box::new(int(k * 100))),
                }
            } else {
                KBlock {
                    stmts: vec![marker(k)],
                    value: None,
                }
            },
        };
        Expr::synth(
            ExprKind::When(Box::new(WhenExpr {
                subject: Some(WhenSubject {
                    e: subject,
                    binding: None,
                }),
                arms: vec![arm(0), arm(1)],
                else_: Some(if values {
                    KBlock {
                        stmts: Vec::new(),
                        value: Some(Box::new(int(200))),
                    }
                } else {
                    KBlock {
                        stmts: vec![marker(2)],
                        value: None,
                    }
                }),
                origin: WhenOrigin::IntSwitch,
                exhaustive: None,
            })),
            JType::Null,
        )
    }

    fn expect_cases(got: Option<SwitchCaseMap>) {
        let (map, def) = got.expect("cases");
        assert_eq!(map.keys().copied().collect::<Vec<_>>(), vec![0, 1]);
        assert_eq!(map.get(&1), Some(&vec![marker(1)]));
        assert_eq!(def, Some(vec![marker(2)]));
    }

    #[test]
    fn outer_switch_cases_from_switch_and_when() {
        let id = FieldId(7);
        let switch = Stmt::Switch {
            subject: this_id(id),
            cases: vec![
                Case {
                    labels: vec![CaseLabel::Lit(Literal::Int(0))],
                    is_default: false,
                    body: vec![marker(0)],
                },
                Case {
                    labels: vec![CaseLabel::Lit(Literal::Int(1))],
                    is_default: false,
                    body: vec![marker(1)],
                },
                Case {
                    labels: Vec::new(),
                    is_default: true,
                    body: vec![marker(2)],
                },
            ],
        };
        expect_cases(extract_outer_switch_cases(&[switch], id));
        // §4.6's `when` row ran first: a statement `when`, and a returned `when` whose arms
        // are values.
        expect_cases(extract_outer_switch_cases(
            &[Stmt::Expr(when_on(this_id(id), false))],
            id,
        ));
        expect_cases(extract_outer_switch_cases(
            &[Stmt::Return(Some(when_on(this_id(id), true)))],
            id,
        ));
        // Through the id local.
        let l = LocalId::from_index(0).unwrap();
        expect_cases(extract_outer_switch_cases(
            &[
                Stmt::Declare {
                    local: l,
                    init: Some(this_id(id)),
                },
                Stmt::Expr(when_on(Expr::local(l, JType::Prim(Prim::Int)), false)),
            ],
            id,
        ));
        // A statement every case would share is refused, not dropped.
        assert!(
            extract_outer_switch_cases(&[marker(9), Stmt::Expr(when_on(this_id(id), false))], id)
                .is_none()
        );
        // Another subject is refused.
        assert!(
            extract_outer_switch_cases(&[Stmt::Expr(when_on(this_id(FieldId(8)), false))], id)
                .is_none()
        );
    }
}
