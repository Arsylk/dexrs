//! The 6 AST recovery passes of `docs/KOTLIN.md` §4.2, plus the merged-continuation /
//! merged-suspend-lambda helpers exposed to `k4r8` (`k4coro-api.md`).

use std::collections::{BTreeMap, BTreeSet};

use dexrs_ast::{
    Body, CaseLabel, ClassAst, ElvisDefault, Expr, ExprKind, HiddenReason, HideKind, JType, KArg,
    KBlock, KCall, KClassKind, KFlags, KLambda, KLocal, KLog, KModifiers, KNull, KParam, KType,
    KVisibility, KotlinFunDecl, KotlinHide, LambdaOrigin, LambdaParam, Literal, LocalDecl, LocalId,
    LocalRole, MemberAst, MemberKey, MethodAst, Modality, NameHint, Stmt, UnitAst, WhenCond,
    WhenOrigin,
};
use dexrs_idioms::{IdiomTarget, Pass, RefKey, UnitFacts, hide, printed_refs_without};
use dexrs_ir::{Fuel, InvokeKind, InvokeTarget};
use dexrs_model::{ClassId, FieldId, MethodId, Prim, Program, TypeId};

use super::builders::INTRINSICS_FACADE;
use super::canon::{
    find_invoke_suspend, is_kotlin_library_runtime_class, is_library_suspend_function,
    is_role_method, is_suspend_function_with, is_suspended_field, read_debug_metadata,
};
use super::invert::{
    analyze_suspend_lambda_fields, default_stub_cont_param,
    find_cross_class_default_stub_target_with, is_library_suspend_default_stub,
    is_renamed_suspend_impl_with, resolve_inherited_method,
    unwrap_synthetic_suspend_forwarder_with,
};
use super::merged::{MergedMachineKind, merged_machine_info_in_unit};
use crate::km::{KmFunction, KmVisibility};
use crate::metadata::KotlinMetadata;
use crate::pass::lambdas::fold::{
    ChildMut, InlineSubst, MAX_DEPTH, apply_subst_stmts, const_i64, copy_locals_into, final_locals,
    fold_at_site, for_each_expr_child_mut, function_family_arity, is_box_value_of, is_safe_capture,
    is_unbox_method, is_unit_instance, kotlin_plan, next_label, sam_interface_arity,
    stmts_to_kblock, visit_stmt_children_mut, visit_stmt_exprs_mut,
};
use crate::pass::metadata::km_ast::{
    OverrideCache, TpScope, class_tp_scope, collect_used_locals_in_stmts, fun_type_params,
    jvm_body_modifiers, km_modality, km_to_ktype,
};
use crate::plan::{KotlinPlanned, KotlinProgram, MachineKind, RuntimeMap, RuntimeRole, shape};

// ---------------------------------------------------------------------------
// Per-pass fuel-metered IR memo cache
// ---------------------------------------------------------------------------

/// Per-pass memoizing and fuel-metered IR cache over `facts.ir(id)`.
///
/// Charges `1` fuel unit on every cache miss and returns `None` once `fuel` is exhausted,
/// preventing unbounded repeated cross-unit DEX lifting inside coroutine AST passes.
#[derive(Default)]
struct IrMemo {
    entries: std::cell::RefCell<BTreeMap<MethodId, Option<dexrs_ir::MethodIr>>>,
}

impl IrMemo {
    fn lift_one(
        &self,
        facts: &UnitFacts<'_>,
        fuel: &mut Fuel,
        id: MethodId,
    ) -> Option<dexrs_ir::MethodIr> {
        if let Some(cached) = self.entries.borrow().get(&id) {
            return cached.clone();
        }
        if fuel.consume(1).is_err() {
            return None;
        }
        let ir = facts.ir(id).map(std::borrow::Cow::into_owned);
        self.entries.borrow_mut().insert(id, ir.clone());
        ir
    }

    fn lift_with<'a>(
        &'a self,
        facts: &'a UnitFacts<'a>,
        fuel: &'a mut Fuel,
    ) -> impl Fn(MethodId) -> Option<dexrs_ir::MethodIr> + 'a {
        let fuel = std::cell::RefCell::new(fuel);
        move |id: MethodId| {
            if let Some(cached) = self.entries.borrow().get(&id) {
                return cached.clone();
            }
            if fuel.borrow_mut().consume(1).is_err() {
                return None;
            }
            let ir = facts.ir(id).map(std::borrow::Cow::into_owned);
            self.entries.borrow_mut().insert(id, ir.clone());
            ir
        }
    }
}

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
    let ir_memo = IrMemo::default();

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
            let raw_owner = mc.owner_function.or_else(|| {
                let def = program.get_class_by_id(cid)?;
                let inv = find_invoke_suspend(program, cid)?;
                let ir = ir_memo.lift_one(facts, fuel, inv)?;
                super::merged::extract_continuation_callback_owner(
                    program, kp, def.ty, &ir, ir.entry, false, false,
                )
                .or_else(|| {
                    super::canon::extract_continuation_callback_owner_ext(
                        program, kp, def.ty, &ir, ir.entry,
                    )
                })
            });
            let owner = raw_owner.map(|o| {
                let lift = ir_memo.lift_with(facts, fuel);
                unwrap_synthetic_suspend_forwarder_with(program, kp, &lift, o)
            });
            if let Some(owner) = owner {
                single_cont_by_owner.insert(owner, cid);
                cont_by_owner_all.insert(owner, cid);
            }
        }
    }

    // Rewrite every owner function in `unit` that has a continuation class.
    let mut overrides_cache = OverrideCache::default();
    let mut rewritten_owners: BTreeSet<MethodId> = BTreeSet::new();
    let mut fallback_owners: BTreeSet<MethodId> = BTreeSet::new();

    if !cont_by_owner_all.is_empty() {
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

                let body_changed = rewrite_suspend_body(
                    &mut m.body,
                    comp_local,
                    class_ty,
                    facts,
                    planned,
                    &ir_memo,
                    fuel,
                );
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
                    tighten_suspend_body_nullability(
                        Some(m.id),
                        &mut m.body.stmts,
                        &m.body.locals,
                        Some(&kf_decl),
                        facts,
                        planned,
                        fuel,
                    );
                    m.kotlin = Some(Box::new(kf_decl));
                    m.kotlin_log.push(("named suspend function", KLog::Rewrite));
                    rewritten_owners.insert(m.id);
                    changed = true;
                }
            }
        }
    }

    // Handle `$suspendImpl` pairs (both `<name>$suspendImpl` and R8-renamed static synthetic
    // forwarder targets): if `f` on the same class simply forwards to `impl(this, args..., $completion)`,
    // inline `impl`'s inverted body into `f`, hide `impl`, and mark `impl` as rewritten (or
    // fallback) so its continuation class is hidden below (D3).
    changed |= inline_suspend_impls(
        unit,
        facts,
        planned,
        &cont_by_owner_all,
        &mut rewritten_owners,
        &mut fallback_owners,
        &mut overrides_cache,
        &ir_memo,
        fuel,
    );

    // Any static synthetic `$suspendImpl` owner that was not inlined into its forwarding method
    // (e.g. because the forwarding method is at a fallback tier) cannot print as a Kotlin suspend
    // function outside an object; mark it in `fallback_owners` so its continuation class is still
    // hidden as `"owner at a fallback tier"` (D3 = 0).
    for &owner in single_cont_by_owner.keys() {
        if merged_owners.contains(&owner)
            || rewritten_owners.contains(&owner)
            || fallback_owners.contains(&owner)
        {
            continue;
        }
        if let Some((cd, md)) = shape::method_def(program, owner) {
            if md.access.is_static()
                && md.access.is_synthetic()
                && (shape::name(program, owner).ends_with("$suspendImpl") || {
                    let lift = ir_memo.lift_with(facts, fuel);
                    is_renamed_suspend_impl_with(program, kp, Some(&lift), cd.id, owner)
                })
            {
                fallback_owners.insert(owner);
            }
        }
    }

    // Hide single-owner continuation classes whose owner was rewritten and that have zero
    // remaining printed references.
    for (&owner, &cont_cid) in &single_cont_by_owner {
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
        let is_fallback = fallback_owners.contains(&owner) && !rewritten_owners.contains(&owner);
        let reason = if is_fallback {
            HiddenReason::absorbed(
                HideKind::Pass("owner at a fallback tier"),
                MemberKey::Method(owner),
            )
        } else {
            HiddenReason::new(HideKind::Kotlin(KotlinHide::Continuation {
                function: owner,
            }))
        };
        if hide::hide(unit, MemberKey::Class(cont_cid), reason.clone()) {
            hide_class_members(unit, cont_cid, &reason);
            if let Some(c) = unit.class_mut(cont_cid) {
                if is_fallback {
                    c.kotlin_log.push((
                        "named suspend function",
                        KLog::Refused("owner at a fallback tier: hidden with it".into()),
                    ));
                } else {
                    c.kotlin_log.push(("named suspend function", KLog::Rewrite));
                }
            }
            changed = true;
        }
    }

    if !changed {
        sync_continuation_hide_reasons(unit, facts, kp, fuel);
    }

    changed
}

/// Fuel for one `legalise` run of [`sync_continuation_hide_reasons`]'s trial copy.
const SYNC_LEGALISE_FUEL: u64 = 1_000_000;
/// Fuel for one owner's `check_kotlin` in [`sync_continuation_hide_reasons`].
const SYNC_CHECK_FUEL: u64 = 200_000;

/// Runs `f` on a sub-budget of at most `cap` units of `fuel`, deducts what it spent from `fuel`,
/// and returns whether it finished within the sub-budget.
fn run_charged(fuel: &mut Fuel, cap: u64, f: impl FnOnce(&mut Fuel)) -> bool {
    let start = fuel.remaining().min(cap);
    let mut sub = Fuel::new(start);
    f(&mut sub);
    let spent = start.saturating_sub(sub.remaining());
    let charged = fuel.consume(spent).is_ok();
    charged && !sub.is_exhausted()
}

/// Whether `owner` (or the function its hidden forwarder names) will print at a fallback tier
/// after `legalise`: hidden, without a body, at Tier 3/4, rejected by `verify_kotlin_method`,
/// or rejected by `check_kotlin` (body or a parameter default). A budget miss counts as a
/// failure and sets `exhausted` (fail closed).
fn sync_owner_will_fail(
    owner: MethodId,
    trial: &UnitAst,
    index: &dexrs_idioms::UnitIndex<'_>,
    facts: &UnitFacts<'_>,
    fuel: &mut Fuel,
    exhausted: &mut bool,
) -> bool {
    let mut target = owner;
    if let Some((_, om)) = index.method(owner) {
        if let Some(h) = &om.hidden {
            if let HideKind::Kotlin(KotlinHide::Continuation { function }) = h.why {
                target = function;
            }
        }
    }
    let Some((c, m)) = index.method(target) else {
        return true;
    };
    if m.hidden.is_some()
        || m.has_no_body()
        || m.tier >= dexrs_ast::Tier::Listing
        || dexrs_ast::verify_kotlin_method(c, m, Some(facts.program.symbols())).is_err()
    {
        return true;
    }
    let scope = dexrs_idioms::Scope::for_method(facts, trial, c, m).with_index(index);
    let mut result = Ok(());
    let finished = run_charged(fuel, SYNC_CHECK_FUEL, |f| {
        result = crate::check::check_kotlin_with_fuel(&m.body, &scope, f);
    });
    if !finished || fuel.consume(1).is_err() {
        *exhausted = true;
        return true;
    }
    match result {
        Err(_) => true,
        Ok(()) => m.kotlin.as_deref().is_some_and(|kf| {
            kf.params.iter().any(|p| {
                p.default.as_ref().is_some_and(|def| {
                    crate::check::check_kotlin_expr(def, Some(&p.ty), &scope).is_err()
                })
            })
        }),
    }
}

/// Reconciles the hide reason of single-owner continuation classes once the unit's passes have
/// settled (`!changed`). When an inverted owner method will still fail `verify_kotlin_method`
/// or `check_kotlin` after `legalise` (and therefore drop to Tier 3 on incremental rebuild
/// without re-running `NAMED_SUSPEND_FUNCTION`), mark its continuation class as absorbed by
/// `"owner at a fallback tier"` rather than `KotlinHide::Continuation` so census rewritten
/// counts match the methods that actually survive at Tier 1/2 while keeping D3 = 0.
fn sync_continuation_hide_reasons(
    unit: &mut UnitAst,
    facts: &UnitFacts<'_>,
    kp: &crate::plan::KotlinProgram,
    fuel: &mut Fuel,
) {
    let mut tracked: Vec<(MethodId, ClassId, bool)> = Vec::new();
    for c in &unit.classes {
        let Some(mc) = kp.facts().machine(c.id) else {
            continue;
        };
        if !mc.kind.is_continuation() {
            continue;
        }
        let Some(h) = &c.hidden else {
            continue;
        };
        let entry = match h.why {
            HideKind::Kotlin(KotlinHide::Continuation { function }) => Some((function, c.id, true)),
            HideKind::Pass("owner at a fallback tier") => match h.absorbed_by {
                Some(MemberKey::Method(owner)) => Some((owner, c.id, false)),
                _ => None,
            },
            _ => None,
        };
        let Some((owner, cont_cid, is_cont)) = entry else {
            continue;
        };
        if merged_machine_info_in_unit(facts, cont_cid, fuel).is_some() {
            continue;
        }
        tracked.push((owner, cont_cid, is_cont));
    }
    if tracked.is_empty() {
        return;
    }
    // Every step below is charged to the caller's `fuel` (through bounded sub-budgets whose
    // spend is deducted). When a budget runs out the reconciliation fails closed: every tracked
    // continuation is treated as owned by a fallback-tier function (census: not rewritten).
    let mut exhausted = fuel.consume(tracked.len() as u64).is_err();
    let mut trial = None;
    if !exhausted {
        let mut t = unit.clone();
        exhausted = !run_charged(fuel, SYNC_LEGALISE_FUEL, |f| {
            let _ = crate::check::legalise().run(&mut t, facts, f);
        });
        trial = Some(t);
    }
    let index = trial
        .as_ref()
        .filter(|_| !exhausted)
        .map(dexrs_idioms::UnitIndex::new);

    for (owner, cont_cid, currently_cont) in tracked {
        let will_fail = match (&trial, &index) {
            (Some(trial), Some(index)) if !exhausted => {
                sync_owner_will_fail(owner, trial, index, facts, fuel, &mut exhausted)
            }
            _ => true,
        };

        if will_fail == currently_cont {
            let reason = if will_fail {
                HiddenReason::absorbed(
                    HideKind::Pass("owner at a fallback tier"),
                    MemberKey::Method(owner),
                )
            } else {
                HiddenReason::new(HideKind::Kotlin(KotlinHide::Continuation {
                    function: owner,
                }))
            };
            if let Some(c) = unit.class_mut(cont_cid) {
                c.hidden = Some(reason.clone());
                for mem in &mut c.members {
                    match mem {
                        MemberAst::Method(m) => m.hidden = Some(reason.clone()),
                        MemberAst::Field(f) => f.hidden = Some(reason.clone()),
                        _ => {}
                    }
                }
                c.kotlin_log.retain(|(p, _)| *p != "named suspend function");
                if will_fail {
                    c.kotlin_log.push((
                        "named suspend function",
                        KLog::Refused("owner at a fallback tier: hidden with it".into()),
                    ));
                } else {
                    c.kotlin_log.push(("named suspend function", KLog::Rewrite));
                }
            }
        }
    }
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
/// with `COROUTINE_SUSPENDED` (the inversion deletes every one, leaving only builder probe
/// tests `if (r == S') probeCoroutineSuspended(K)` which the AST builder fold consumes).
fn kir_has_exit_test(ir: &dexrs_ir::MethodIr, program: &Program<'_>, runtime: &RuntimeMap) -> bool {
    let sentinels = super::canon::compute_sentinel_vals(ir, program, runtime);
    if sentinels.is_empty() {
        return false;
    }
    ir.blocks.iter().any(|b| {
        let dexrs_ir::Terminator::If {
            cond: cond @ (dexrs_ir::Cond::Eq | dexrs_ir::Cond::Ne),
            lhs,
            rhs: Some(rhs),
            then_,
            else_,
        } = b.term
        else {
            return false;
        };
        if !(sentinels.contains(&lhs) || sentinels.contains(&rhs)) {
            return false;
        }
        // A builder probe test (`if (r == S') probeCoroutineSuspended(K)`) is NOT an exit test.
        let (eq_t, ne_t) = if cond == dexrs_ir::Cond::Eq {
            (then_, else_)
        } else {
            (else_, then_)
        };
        let is_probe = ir.block(eq_t).is_some_and(|pblk| {
            matches!(pblk.term, dexrs_ir::Terminator::Goto(next)
                if super::canon::follow_empty_gotos(ir, next)
                    == super::canon::follow_empty_gotos(ir, ne_t))
                && pblk.insts.iter().any(|&ii| {
                    matches!(
                        ir.inst(ii).map(|x| x.op),
                        Some(dexrs_ir::Op::Invoke {
                            kind: dexrs_ir::InvokeKind::Static,
                            target: dexrs_ir::InvokeTarget::Method(m),
                            ..
                        }) if runtime.is_probe_coroutine_suspended(m)
                    )
                })
        });
        !is_probe
    })
}

/// Handles `open` / `interface` suspend functions where kotlinc splits the body into a static
/// synthetic `f$suspendImpl(this, params..., $completion)` and `f` merely forwards to it.
#[allow(clippy::too_many_arguments)]
fn inline_suspend_impls(
    unit: &mut UnitAst,
    facts: &UnitFacts<'_>,
    planned: &KotlinPlanned,
    cont_by_owner_all: &BTreeMap<MethodId, ClassId>,
    rewritten_owners: &mut BTreeSet<MethodId>,
    fallback_owners: &mut BTreeSet<MethodId>,
    overrides_cache: &mut OverrideCache,
    ir_memo: &IrMemo,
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

        // Find pairs `(virtual_idx, impl_idx)` where `impl` is `<name>$suspendImpl` or an
        // R8-renamed static synthetic `$suspendImpl` helper on the same class.
        let mut pairs: Vec<(usize, usize, MethodId)> = Vec::new();
        {
            let lift = ir_memo.lift_with(facts, fuel);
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
                if !is_suspend_function_with(program, kp, Some(&lift), m.id) {
                    continue;
                }
                let impl_name = format!("{}$suspendImpl", shape::name(program, m.id));
                if let Some((imi, im)) = c.members.iter().enumerate().find_map(|(j, mm)| {
                    let MemberAst::Method(im) = mm else {
                        return None;
                    };
                    if im.hidden.is_some() || !im.access.is_static() || !im.access.is_synthetic() {
                        return None;
                    }
                    let matches_impl = shape::name(program, im.id) == impl_name
                        || is_renamed_suspend_impl_with(program, kp, Some(&lift), class_id, im.id);
                    (matches_impl && is_single_forward_to(&m.body.stmts, im.id)).then_some((j, im))
                }) {
                    pairs.push((mi, imi, im.id));
                }
            }
        }

        for (mi, imi, impl_id) in pairs {
            if fuel.consume(1).is_err() {
                return changed;
            }
            let Some(MemberAst::Method(mut im_clone)) = unit
                .classes
                .get(ci)
                .and_then(|c| c.members.get(imi))
                .cloned()
            else {
                continue;
            };
            if matches!(
                im_clone.tier,
                dexrs_ast::Tier::Listing | dexrs_ast::Tier::Bytecode
            ) {
                fallback_owners.insert(impl_id);
                continue;
            }
            if let Some(&cont_cid) = cont_by_owner_all.get(&impl_id) {
                let cont_ty = program.get_class_by_id(cont_cid).map(|d| d.ty);
                let raw = facts
                    .ir(impl_id)
                    .zip(cont_ty)
                    .is_none_or(|(ir, ty)| ir_names_type(&ir, program, ty));
                if raw {
                    if let Some(MemberAst::Method(im)) = unit
                        .classes
                        .get_mut(ci)
                        .and_then(|c| c.members.get_mut(imi))
                    {
                        log_plan_mismatch(
                            &mut im.kotlin_log,
                            "named suspend function",
                            "owner function not inverted",
                        );
                    }
                    continue;
                }
                apply_debug_metadata_names(&mut im_clone, cont_cid, program, kp.runtime());
            }
            let Some(MemberAst::Method(m)) =
                unit.classes.get_mut(ci).and_then(|c| c.members.get_mut(mi))
            else {
                continue;
            };
            if matches!(m.tier, dexrs_ast::Tier::Listing | dexrs_ast::Tier::Bytecode) {
                fallback_owners.insert(impl_id);
                continue;
            }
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
                rewrite_suspend_body(
                    &mut new_body,
                    comp_local,
                    class_ty,
                    facts,
                    planned,
                    ir_memo,
                    fuel,
                );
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
                specialize_generic_suspend_returns(
                    &mut m.body.stmts,
                    &kf_decl.ret.ty,
                    program,
                    kp,
                    0,
                );
                tighten_suspend_body_nullability(
                    Some(m.id),
                    &mut m.body.stmts,
                    &m.body.locals,
                    Some(&kf_decl),
                    facts,
                    planned,
                    fuel,
                );
                m.kotlin = Some(Box::new(kf_decl));
                m.kotlin_log.push(("named suspend function", KLog::Rewrite));
                let m_id = m.id;
                let reason = HiddenReason::absorbed(
                    HideKind::Kotlin(KotlinHide::Continuation { function: m_id }),
                    MemberKey::Method(m_id),
                );
                let _ = hide::hide(unit, MemberKey::Method(impl_id), reason);
                rewritten_owners.insert(impl_id);
                changed = true;
            }
        }
    }
    changed
}

fn is_call_to(e: &Expr, target: MethodId) -> bool {
    matches!(
        &e.kind,
        ExprKind::Call {
            target: InvokeTarget::Method(m),
            ..
        } if *m == target
    ) || matches!(&e.kind, ExprKind::KCall(k) if k.target == target)
}

fn is_single_forward_to(stmts: &[Stmt], target: MethodId) -> bool {
    let meaningful: Vec<&Stmt> = stmts
        .iter()
        .filter(|s| !matches!(s, Stmt::Comment(_)))
        .collect();
    match meaningful.as_slice() {
        [Stmt::Return(Some(e))] => is_call_to(e, target),
        // Tier-2 (statement) form: `var v = target(...); return v`.
        [
            Stmt::Declare {
                local,
                init: Some(init),
                ..
            },
            Stmt::Return(Some(ret)),
        ] => is_call_to(init, target) && matches!(&ret.kind, ExprKind::Local(l) if l == local),
        _ => false,
    }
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
    let ir_memo = IrMemo::default();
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
            let is_suspend = {
                let lift = ir_memo.lift_with(facts, fuel);
                is_suspend_function_with(program, kp, Some(&lift), m.id)
            };
            if !is_suspend {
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
            if stmts_have_builder_probe(&m.body.stmts, comp_local, runtime.probe_refs(), 0) {
                continue;
            }
            // Inspect how `comp_local` is used in `m.body`.
            let usage = analyze_completion_usage(
                &m.body.stmts,
                comp_local,
                facts,
                planned,
                &ir_memo,
                fuel,
                0,
            );
            if fuel.is_exhausted() {
                return changed;
            }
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

            rewrite_suspend_body(
                &mut m.body,
                comp_local,
                class_ty,
                facts,
                planned,
                &ir_memo,
                fuel,
            );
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
                tighten_suspend_body_nullability(
                    Some(m.id),
                    &mut m.body.stmts,
                    &m.body.locals,
                    Some(&kf_decl),
                    facts,
                    planned,
                    fuel,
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
    ir_memo: &IrMemo,
    fuel: &mut Fuel,
    depth: usize,
) -> CompletionUsage {
    let mut u = CompletionUsage::default();
    if depth >= MAX_DEPTH {
        u.escaped = true;
        return u;
    }
    for s in stmts {
        s.for_each_expr(|e| {
            scan_completion_expr(e, comp, facts, planned, ir_memo, fuel, &mut u, depth + 1);
        });
        for list in s.child_lists() {
            let sub =
                analyze_completion_usage(list, comp, facts, planned, ir_memo, fuel, depth + 1);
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

#[allow(clippy::too_many_arguments)]
fn scan_completion_expr(
    e: &Expr,
    comp: LocalId,
    facts: &UnitFacts<'_>,
    planned: &KotlinPlanned,
    ir_memo: &IrMemo,
    fuel: &mut Fuel,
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
                if is_valid_ast_suspend_callee(*m, facts, planned, ir_memo, fuel) {
                    u.has_suspend_call = true;
                } else {
                    u.has_bad_callee = true;
                }
                if let Some(r) = recv {
                    scan_completion_expr(r, comp, facts, planned, ir_memo, fuel, u, depth + 1);
                }
                for (i, a) in args.iter().enumerate() {
                    if i != pos {
                        scan_completion_expr(a, comp, facts, planned, ir_memo, fuel, u, depth + 1);
                    }
                }
                return;
            }
            // Suspend call taking `comp` as last argument.
            if args.last().is_some_and(|a| is_local_or_cast(a, comp)) {
                if is_valid_ast_suspend_callee(*m, facts, planned, ir_memo, fuel) {
                    u.has_suspend_call = true;
                } else {
                    u.has_bad_callee = true;
                }
                if let Some(r) = recv {
                    scan_completion_expr(r, comp, facts, planned, ir_memo, fuel, u, depth + 1);
                }
                for a in args.iter().take(args.len().saturating_sub(1)) {
                    scan_completion_expr(a, comp, facts, planned, ir_memo, fuel, u, depth + 1);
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
    e.for_each_child(|c| {
        scan_completion_expr(c, comp, facts, planned, ir_memo, fuel, u, depth + 1);
    });
    e.for_each_block(|b| {
        let sub =
            analyze_completion_usage(&b.stmts, comp, facts, planned, ir_memo, fuel, depth + 1);
        u.has_suspend_call |= sub.has_suspend_call;
        u.has_ctx_get |= sub.has_ctx_get;
        u.escaped |= sub.escaped;
        u.has_bad_callee |= sub.has_bad_callee;
        if let Some(v) = &b.value {
            scan_completion_expr(v, comp, facts, planned, ir_memo, fuel, u, depth + 1);
        }
    });
}

fn is_valid_ast_suspend_callee(
    callee: MethodId,
    facts: &UnitFacts<'_>,
    planned: &KotlinPlanned,
    ir_memo: &IrMemo,
    fuel: &mut Fuel,
) -> bool {
    is_valid_ast_suspend_callee_depth(callee, facts, planned, ir_memo, fuel, 0)
}

fn is_valid_ast_suspend_callee_depth(
    callee: MethodId,
    facts: &UnitFacts<'_>,
    planned: &KotlinPlanned,
    ir_memo: &IrMemo,
    fuel: &mut Fuel,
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
        return is_valid_ast_suspend_callee_depth(
            stub.target,
            facts,
            planned,
            ir_memo,
            fuel,
            depth + 1,
        );
    }
    if let Some((c_def, m_def)) = shape::method_def(program, callee) {
        let mf_res = {
            let lift = ir_memo.lift_with(facts, fuel);
            super::canon::find_multifile_part_function(program, kp, Some(&lift), callee)
        };
        if let Some((part_cid, kf)) = mf_res {
            return kf.flags.is_suspend()
                && (is_kotlin_library_runtime_class(program, kp, part_cid)
                    || is_kotlin_library_runtime_class(program, kp, c_def.id)
                    || facts
                        .plan
                        .unit_of(part_cid)
                        .is_none_or(|u| planned.units.is_kotlin_unit(u)));
        }
        let unwrapped = {
            let lift = ir_memo.lift_with(facts, fuel);
            unwrap_synthetic_suspend_forwarder_with(program, kp, &lift, callee)
        };
        if unwrapped != callee {
            let same_class_bridge_suspend = m_def.access.is_bridge()
                && program.symbols().method(unwrapped).class == c_def.ty
                && {
                    let lift = ir_memo.lift_with(facts, fuel);
                    is_suspend_function_with(program, kp, Some(&lift), callee)
                };
            if !same_class_bridge_suspend {
                if !is_kotlin_library_runtime_class(program, kp, c_def.id)
                    && facts
                        .plan
                        .unit_of(c_def.id)
                        .is_some_and(|u| !planned.units.is_kotlin_unit(u))
                {
                    return false;
                }
                return is_valid_ast_suspend_callee_depth(
                    unwrapped,
                    facts,
                    planned,
                    ir_memo,
                    fuel,
                    depth + 1,
                );
            }
        }
        if m_def.access.is_static() {
            let iface_method = {
                let lift = ir_memo.lift_with(facts, fuel);
                super::canon::find_interface_default_suspend_target(
                    program,
                    kp,
                    Some(&lift),
                    callee,
                )
            };
            if let Some(iface_method) = iface_method {
                return is_valid_ast_suspend_callee_depth(
                    iface_method,
                    facts,
                    planned,
                    ir_memo,
                    fuel,
                    depth + 1,
                );
            }
        }
        let is_suspend = {
            let lift = ir_memo.lift_with(facts, fuel);
            is_suspend_function_with(program, kp, Some(&lift), callee)
        };
        if !is_suspend {
            if m_def.access.is_static() {
                let is_renamed_impl = {
                    let lift = ir_memo.lift_with(facts, fuel);
                    is_renamed_suspend_impl_with(program, kp, Some(&lift), c_def.id, callee)
                };
                if is_renamed_impl {
                    return is_kotlin_library_runtime_class(program, kp, c_def.id)
                        || facts
                            .plan
                            .unit_of(c_def.id)
                            .is_none_or(|u| planned.units.is_kotlin_unit(u));
                }
                let cross_target = {
                    let lift = ir_memo.lift_with(facts, fuel);
                    find_cross_class_default_stub_target_with(program, kp, &lift, callee)
                };
                if let Some(target) = cross_target {
                    return is_valid_ast_suspend_callee_depth(
                        target,
                        facts,
                        planned,
                        ir_memo,
                        fuel,
                        depth + 1,
                    );
                }
            }
            return false;
        }
        is_kotlin_library_runtime_class(program, kp, c_def.id)
            || facts
                .plan
                .unit_of(c_def.id)
                .is_none_or(|u| planned.units.is_kotlin_unit(u))
    } else if let Some(resolved) = resolve_inherited_method(program, callee) {
        is_valid_ast_suspend_callee_depth(resolved, facts, planned, ir_memo, fuel, depth + 1)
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
    ir_memo: &IrMemo,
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
        ir_memo,
    };
    let mut changed = rewrite_stmts_in(&mut body.stmts, &ctx, fuel, 0);
    changed |= strip_dead_cont_alias_stmts(&mut body.stmts, &aliases, 0);
    changed |=
        retype_primitive_suspend_result_locals(&mut body.stmts, &mut body.locals, facts.program);
    changed |= retype_ref_suspend_result_locals(&mut body.stmts, &mut body.locals, facts.program);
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
    ir_memo: &IrMemo,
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
        ir_memo,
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
    let _ = retype_ref_suspend_result_locals(stmts, locals, facts.program);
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

/// For any single-assigned local `v` declared with `JType::Class(Object)` and initialized by a
/// reference-returning `KCall { suspend: true }` whose Kotlin return type is a concrete class `T`
/// (other than `Object`), retypes `v` to `T` (clearing `v.kotlin` so `typing.rs` infers exact
/// nullability from the `KCall`) and unwraps redundant `check-cast (v, S)` where `T <: S`.
fn retype_ref_suspend_result_locals(
    stmts: &mut [Stmt],
    locals: &mut [LocalDecl],
    program: &Program<'_>,
) -> bool {
    let obj_ty = program.object_type();
    let mut ref_inits: BTreeMap<LocalId, TypeId> = BTreeMap::new();
    let mut write_counts: BTreeMap<LocalId, u32> = BTreeMap::new();
    collect_ref_kcall_locals(stmts, obj_ty, &mut ref_inits, &mut write_counts, 0);

    let mut candidates: BTreeMap<LocalId, TypeId> = BTreeMap::new();
    for (l, ret_ty) in ref_inits {
        if write_counts.get(&l).copied() == Some(1) {
            if let Some(ld) = locals.get(l.index()) {
                if ld.ty.class_id() == Some(obj_ty) {
                    candidates.insert(l, ret_ty);
                }
            }
        }
    }
    for (&l, &ret_ty) in &candidates {
        if let Some(ld) = locals.get_mut(l.index()) {
            ld.ty = JType::class(ret_ty);
            ld.kotlin = None;
        }
    }
    unwrap_ref_casts_of_locals_stmts(stmts, &candidates, program, 0)
}

/// Whether `sub` is known to be a subtype of `sup` (including standard Java collection/string
/// hierarchy not present in the DEX `Program`).
fn is_known_ref_subtype(program: &Program<'_>, sub: TypeId, sup: TypeId) -> bool {
    if sub == sup || sup == program.object_type() {
        return true;
    }
    if program.is_subtype(sub, sup) == dexrs_model::Subtype::Yes {
        return true;
    }
    let s = program.symbols();
    matches!(
        (s.type_desc(sub), s.type_desc(sup)),
        (
            "Ljava/util/List;"
                | "Ljava/util/Set;"
                | "Ljava/util/Queue;"
                | "Ljava/util/Deque;"
                | "Ljava/util/ArrayList;"
                | "Ljava/util/LinkedList;"
                | "Ljava/util/HashSet;"
                | "Ljava/util/LinkedHashSet;"
                | "Ljava/util/TreeSet;"
                | "Ljava/util/Collection;",
            "Ljava/lang/Iterable;" | "Ljava/util/Collection;",
        ) | (
            "Ljava/util/ArrayList;" | "Ljava/util/LinkedList;",
            "Ljava/util/List;"
        ) | (
            "Ljava/util/HashSet;" | "Ljava/util/LinkedHashSet;" | "Ljava/util/TreeSet;",
            "Ljava/util/Set;",
        ) | (
            "Ljava/util/HashMap;" | "Ljava/util/LinkedHashMap;" | "Ljava/util/TreeMap;",
            "Ljava/util/Map;",
        ) | (
            "Ljava/lang/String;" | "Ljava/lang/StringBuilder;" | "Ljava/lang/StringBuffer;",
            "Ljava/lang/CharSequence;",
        )
    )
}

fn collect_ref_kcall_locals(
    stmts: &[Stmt],
    obj_ty: TypeId,
    ref_inits: &mut BTreeMap<LocalId, TypeId>,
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
                        if let Some(tid) = init_e.ty.class_id() {
                            if tid != obj_ty {
                                ref_inits.insert(*local, tid);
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
                                    if let Some(tid) = value.ty.class_id() {
                                        if tid != obj_ty {
                                            ref_inits.insert(l, tid);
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
        for child_list in s.child_lists() {
            collect_ref_kcall_locals(child_list, obj_ty, ref_inits, writes, depth + 1);
        }
    }
}

fn unwrap_ref_casts_of_locals_stmts(
    stmts: &mut [Stmt],
    candidates: &BTreeMap<LocalId, TypeId>,
    program: &Program<'_>,
    depth: usize,
) -> bool {
    if depth >= MAX_DEPTH {
        return false;
    }
    let mut changed = false;
    for s in stmts.iter_mut() {
        visit_stmt_exprs_mut(s, &mut |e| {
            changed |= unwrap_ref_casts_of_locals_expr(e, candidates, program, depth + 1);
        });
        visit_stmt_children_mut(s, &mut |list| {
            changed |= unwrap_ref_casts_of_locals_stmts(list, candidates, program, depth + 1);
        });
    }
    changed
}

fn unwrap_ref_casts_of_locals_expr(
    e: &mut Expr,
    candidates: &BTreeMap<LocalId, TypeId>,
    program: &Program<'_>,
    depth: usize,
) -> bool {
    if depth >= MAX_DEPTH {
        return false;
    }
    let mut changed = false;
    for_each_expr_child_mut(e, &mut |child| match child {
        ChildMut::Expr(c) => {
            changed |= unwrap_ref_casts_of_locals_expr(c, candidates, program, depth + 1);
        }
        ChildMut::Block(b) => {
            changed |=
                unwrap_ref_casts_of_locals_stmts(&mut b.stmts, candidates, program, depth + 1);
            if let Some(v) = &mut b.value {
                changed |= unwrap_ref_casts_of_locals_expr(v, candidates, program, depth + 1);
            }
        }
        ChildMut::Stmts(ss) => {
            changed |= unwrap_ref_casts_of_locals_stmts(ss, candidates, program, depth + 1);
        }
    });
    if let ExprKind::Local(l) = e.kind {
        if let Some(&ret_ty) = candidates.get(&l) {
            if e.ty.class_id() != Some(ret_ty) {
                e.ty = JType::class(ret_ty);
                changed = true;
            }
        }
    }
    if let ExprKind::Cast { ty, e: inner } = &e.kind {
        let obj_ty = program.object_type();
        let redundant_ret = match &inner.kind {
            ExprKind::Local(l) => candidates.get(l).copied(),
            ExprKind::KCall(kc) if kc.suspend => inner.ty.class_id().filter(|&t| t != obj_ty),
            _ => None,
        };
        if let Some(ret_ty) = redundant_ret {
            let redundant = ty
                .class_id()
                .is_some_and(|cast_ty| is_known_ref_subtype(program, ret_ty, cast_ty));
            if redundant {
                let old = std::mem::replace(&mut e.kind, ExprKind::This);
                if let ExprKind::Cast {
                    e: mut inner_box, ..
                } = old
                {
                    inner_box.ty = JType::class(ret_ty);
                    *e = *inner_box;
                    return true;
                }
            }
        }
    }
    changed
}

/// `!!` at a dereference (`docs/KOTLIN.md` §3.3) for inverted suspend bodies (named suspend
/// functions and suspend lambdas): wraps a possibly-null dereference receiver (`r.m(..)`, `r.f`,
/// `r[i]`, `r.size`, `throw r`, `synchronized(r)`, `for (x in r)`) in `NotNull` (`r!!`). Exact:
/// the original dereference throws `NullPointerException` at the same point when `r == null`,
/// and the `!!` stands directly before it with nothing between. Only dereferences are touched;
/// a possibly-null value in an argument, store, cast or return slot is left alone, so the method
/// drops a tier by §5.3 (`kotlin: platform value needs a type`).
fn tighten_suspend_body_nullability(
    method_id: Option<MethodId>,
    stmts: &mut [Stmt],
    locals: &[LocalDecl],
    kf_decl: Option<&KotlinFunDecl>,
    facts: &UnitFacts<'_>,
    planned: &KotlinPlanned,
    fuel: &mut Fuel,
) -> bool {
    let mut non_null_locals: BTreeSet<LocalId> = BTreeSet::new();
    // Only seed parameters whose Kotlin metadata type is a concrete non-null class
    // (`KmClassifier::Class`, never an unconstrained `TypeParameter` which may be instantiated
    // with a nullable type at runtime).
    if let (Some(mid), Some(kf)) = (method_id, kf_decl) {
        let kp = &planned.program;
        if let Some(km_fn) = kp
            .decl_of_method(mid)
            .and_then(|d| kp.index().function(d))
            .or_else(|| {
                kp.library()
                    .method(mid)
                    .and_then(|d| kp.library().function(d))
            })
        {
            for (p, vp) in kf.params.iter().zip(&km_fn.value_parameters) {
                if !p.ty.nullable
                    && !p.ty.flexible
                    && !p.ty.ty.is_primitive()
                    && km_type_is_concrete_non_null(&vp.type_)
                {
                    non_null_locals.insert(p.local);
                }
            }
        }
    }
    let obj_ty = facts.program.object_type();
    for (idx, ld) in locals.iter().enumerate() {
        if let Ok(raw) = u32::try_from(idx) {
            // Skip `Any`/`Object`-erased `KLocal`s (which may come from an unconstrained type
            // parameter `T` instantiated with a nullable type).
            if ld.kotlin.as_ref().is_some_and(|kl| {
                kl.null == dexrs_ast::KNull::NotNull
                    && !kl.ty.ty.is_primitive()
                    && !matches!(kl.ty.ty, JType::TypeVar { .. })
                    && kl.ty.ty.class_id() != Some(obj_ty)
            }) {
                non_null_locals.insert(LocalId(raw));
            }
        }
    }

    let mut writes: BTreeMap<LocalId, u32> = BTreeMap::new();
    let mut nullable_cast_locals: BTreeSet<LocalId> = BTreeSet::new();
    let mut nullable_field_locals: BTreeSet<LocalId> = BTreeSet::new();
    for _ in 0..2 {
        writes.clear();
        nullable_cast_locals.clear();
        nullable_field_locals.clear();
        let mut single_inits: Vec<(LocalId, bool)> = Vec::new();
        collect_nullability_local_hints(
            stmts,
            &non_null_locals,
            facts,
            planned,
            &mut writes,
            &mut nullable_cast_locals,
            &mut nullable_field_locals,
            &mut single_inits,
            0,
        );
        let mut grew = false;
        for (l, is_nn) in single_inits {
            if is_nn && writes.get(&l).copied() == Some(1) && non_null_locals.insert(l) {
                grew = true;
            }
        }
        if !grew {
            break;
        }
    }

    let mut cx = NullTightenCx {
        non_null_locals: &non_null_locals,
        nullable_cast_locals: &nullable_cast_locals,
        nullable_field_locals: &nullable_field_locals,
        locals,
        facts,
        fuel,
    };
    tighten_stmts(stmts, &mut cx, 0)
}

struct NullTightenCx<'a, 'p> {
    non_null_locals: &'a BTreeSet<LocalId>,
    nullable_cast_locals: &'a BTreeSet<LocalId>,
    nullable_field_locals: &'a BTreeSet<LocalId>,
    locals: &'a [LocalDecl],
    facts: &'a UnitFacts<'p>,
    fuel: &'a mut Fuel,
}

#[allow(clippy::too_many_arguments)]
fn collect_nullability_local_hints(
    stmts: &[Stmt],
    seed_nn: &BTreeSet<LocalId>,
    facts: &UnitFacts<'_>,
    planned: &KotlinPlanned,
    writes: &mut BTreeMap<LocalId, u32>,
    nullable_cast_locals: &mut BTreeSet<LocalId>,
    nullable_field_locals: &mut BTreeSet<LocalId>,
    single_inits: &mut Vec<(LocalId, bool)>,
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
                classify_local_init_hint(
                    *local,
                    init_e,
                    seed_nn,
                    facts,
                    planned,
                    nullable_cast_locals,
                    nullable_field_locals,
                    single_inits,
                );
            }
            Stmt::Expr(e) => {
                if let ExprKind::Assign { target, op, value } = &e.kind {
                    if let ExprKind::Local(l) = target.kind {
                        *writes.entry(l).or_insert(0) += 1;
                        if op.is_none() {
                            classify_local_init_hint(
                                l,
                                value,
                                seed_nn,
                                facts,
                                planned,
                                nullable_cast_locals,
                                nullable_field_locals,
                                single_inits,
                            );
                        }
                    }
                }
            }
            _ => {}
        }
        for child_list in s.child_lists() {
            collect_nullability_local_hints(
                child_list,
                seed_nn,
                facts,
                planned,
                writes,
                nullable_cast_locals,
                nullable_field_locals,
                single_inits,
                depth + 1,
            );
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn classify_local_init_hint(
    local: LocalId,
    init: &Expr,
    seed_nn: &BTreeSet<LocalId>,
    facts: &UnitFacts<'_>,
    planned: &KotlinPlanned,
    nullable_cast_locals: &mut BTreeSet<LocalId>,
    nullable_field_locals: &mut BTreeSet<LocalId>,
    single_inits: &mut Vec<(LocalId, bool)>,
) {
    if expr_is_provably_non_null(init, seed_nn, facts, planned) {
        single_inits.push((local, true));
        return;
    }
    match &init.kind {
        ExprKind::Cast { ty, e: inner }
            if !ty.is_primitive() && !dexrs_ast::kotlin_cast_prints_non_null(inner) =>
        {
            if expr_is_provably_non_null(inner, seed_nn, facts, planned) {
                single_inits.push((local, true));
            } else {
                nullable_cast_locals.insert(local);
            }
        }
        ExprKind::Field {
            obj: Some(_),
            field,
        } if !field_is_kotlin_non_null(*field, facts) => {
            nullable_field_locals.insert(local);
        }
        _ => {}
    }
}

fn km_type_is_concrete_non_null(t: &crate::km::KmType) -> bool {
    matches!(t.classifier, crate::km::KmClassifier::Class(_))
        && !t.is_nullable()
        && t.flexible_type_upper_bound.is_none()
}

fn field_is_kotlin_non_null(field: FieldId, facts: &UnitFacts<'_>) -> bool {
    facts
        .sigs
        .kotlin_field(field)
        .is_some_and(|slot| slot.nullability == dexrs_types::Nullability::NotNull && !slot.flexible)
}

fn field_is_concrete_non_null(
    field: FieldId,
    facts: &UnitFacts<'_>,
    planned: &KotlinPlanned,
) -> bool {
    let kp = &planned.program;
    let obj_ty = facts.program.object_type();
    if facts.program.symbols().field(field).ty == obj_ty {
        return false;
    }
    kp.decl_of_field(field)
        .and_then(|d| kp.index().property(d))
        .is_some_and(|prop| km_type_is_concrete_non_null(&prop.return_type))
}

fn method_ret_is_kotlin_non_null(
    m: MethodId,
    facts: &UnitFacts<'_>,
    planned: &KotlinPlanned,
) -> bool {
    let kp = &planned.program;
    if let Some(d) = kp.decl_of_method(m) {
        if let Some(kf) = kp.index().function(d) {
            return km_type_is_concrete_non_null(&kf.return_type);
        }
        if let Some(prop) = kp.index().property(d) {
            return km_type_is_concrete_non_null(&prop.return_type);
        }
    }
    if let Some(d) = kp.library().method(m) {
        if let Some(kf) = kp.library().function(d) {
            return km_type_is_concrete_non_null(&kf.return_type);
        }
        if let Some(prop) = kp.library().property(d) {
            return km_type_is_concrete_non_null(&prop.return_type);
        }
    }
    let _ = facts;
    false
}

fn expr_is_provably_non_null(
    e: &Expr,
    non_null_locals: &BTreeSet<LocalId>,
    facts: &UnitFacts<'_>,
    planned: &KotlinPlanned,
) -> bool {
    match &e.kind {
        ExprKind::This
        | ExprKind::OuterThis(_)
        | ExprKind::Super
        | ExprKind::OuterSuper(_)
        | ExprKind::New { .. }
        | ExprKind::NewArray { .. }
        | ExprKind::ObjectRef(_)
        | ExprKind::ClassLit(_)
        | ExprKind::NotNull(_)
        | ExprKind::KLambda(_)
        | ExprKind::Lambda { .. }
        | ExprKind::CallableRef { .. }
        | ExprKind::MethodRef { .. }
        | ExprKind::StringTemplate(_)
        | ExprKind::CoroutineContext
        | ExprKind::Lit(Literal::Str(_)) => true,
        ExprKind::Local(l) => non_null_locals.contains(l),
        ExprKind::Field { field, .. } => field_is_concrete_non_null(*field, facts, planned),
        ExprKind::Call {
            target: InvokeTarget::Method(m),
            ..
        } => method_ret_is_kotlin_non_null(*m, facts, planned),
        ExprKind::KCall(kc) => method_ret_is_kotlin_non_null(kc.target, facts, planned),
        _ => false,
    }
}

fn expr_may_be_nullable_for_deref(e: &Expr, cx: &NullTightenCx<'_, '_>) -> bool {
    if e.ty.is_primitive() {
        return false;
    }
    match &e.kind {
        ExprKind::Cast { ty, e: inner } => {
            !ty.is_primitive()
                && !dexrs_ast::kotlin_cast_prints_non_null(inner)
                && !matches!(
                    inner.kind,
                    ExprKind::Field { field, .. } if field_is_kotlin_non_null(field, cx.facts)
                )
        }
        ExprKind::Field {
            obj: Some(_),
            field,
        } => !field_is_kotlin_non_null(*field, cx.facts),
        ExprKind::Local(l) => {
            if cx.non_null_locals.contains(l) {
                return false;
            }
            if cx.nullable_cast_locals.contains(l) || cx.nullable_field_locals.contains(l) {
                return true;
            }
            cx.locals.get(l.index()).is_some_and(|ld| {
                ld.kotlin
                    .as_ref()
                    .is_some_and(|kl| kl.null == dexrs_ast::KNull::Nullable)
            })
        }
        _ => false,
    }
}

fn wrap_expr_not_null(e: &mut Expr) {
    if matches!(e.kind, ExprKind::NotNull(_)) {
        return;
    }
    let ty = e.ty.clone();
    let prov = e.prov;
    let inner = std::mem::replace(
        e,
        Expr {
            kind: ExprKind::Lit(Literal::Null),
            ty: JType::Null,
            prov: None,
        },
    );
    *e = Expr {
        kind: ExprKind::NotNull(Box::new(inner)),
        ty,
        prov,
    };
}

fn tighten_stmts(stmts: &mut [Stmt], cx: &mut NullTightenCx<'_, '_>, depth: usize) -> bool {
    if depth >= MAX_DEPTH || cx.fuel.consume(1).is_err() {
        return false;
    }
    let mut changed = false;
    for s in stmts.iter_mut() {
        if cx.fuel.consume(1).is_err() {
            return changed;
        }
        visit_stmt_exprs_mut(s, &mut |e| {
            changed |= tighten_expr(e, cx, depth + 1);
        });
        match s {
            Stmt::Throw(r)
            | Stmt::Synchronized { lock: r, .. }
            | Stmt::ForEach { iter: r, .. }
            | Stmt::ForIn { range: r, .. }
                if expr_may_be_nullable_for_deref(r, cx) =>
            {
                wrap_expr_not_null(r);
                changed = true;
            }
            _ => {}
        }
        visit_stmt_children_mut(s, &mut |list| {
            changed |= tighten_stmts(list, cx, depth + 1);
        });
    }
    changed
}

fn tighten_expr(e: &mut Expr, cx: &mut NullTightenCx<'_, '_>, depth: usize) -> bool {
    if depth >= MAX_DEPTH || cx.fuel.consume(1).is_err() {
        return false;
    }
    let mut changed = false;
    if let ExprKind::NotNull(inner) = &mut e.kind {
        return tighten_expr(inner, cx, depth + 1);
    }
    for_each_expr_child_mut(e, &mut |child| match child {
        ChildMut::Expr(c) => {
            changed |= tighten_expr(c, cx, depth + 1);
        }
        ChildMut::Block(b) => {
            changed |= tighten_stmts(&mut b.stmts, cx, depth + 1);
            if let Some(v) = &mut b.value {
                changed |= tighten_expr(v, cx, depth + 1);
            }
        }
        ChildMut::Stmts(ss) => {
            changed |= tighten_stmts(ss, cx, depth + 1);
        }
    });

    // Transform 1: unconditional dereference receivers.
    match &mut e.kind {
        ExprKind::Field { obj: Some(r), .. }
        | ExprKind::PropertyRead { recv: Some(r), .. }
        | ExprKind::Call { recv: Some(r), .. }
        | ExprKind::ExternCall { recv: Some(r), .. }
        | ExprKind::SynthCall { recv: Some(r), .. } => {
            if !matches!(r.kind, ExprKind::Super | ExprKind::OuterSuper(_))
                && expr_may_be_nullable_for_deref(r, cx)
            {
                wrap_expr_not_null(r);
                changed = true;
            }
        }
        ExprKind::KCall(kc) => {
            if kc.kind != InvokeKind::Static {
                if let Some(r) = &mut kc.recv {
                    if !matches!(r.kind, ExprKind::Super | ExprKind::OuterSuper(_))
                        && expr_may_be_nullable_for_deref(r, cx)
                    {
                        wrap_expr_not_null(r);
                        changed = true;
                    }
                }
            }
        }
        ExprKind::ArrayIndex { arr, .. } | ExprKind::ArrayLength(arr)
            if expr_may_be_nullable_for_deref(arr, cx) =>
        {
            wrap_expr_not_null(arr);
            changed = true;
        }
        _ => {}
    }

    changed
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
    ir_memo: &'a IrMemo,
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
    if try_rewrite_suspend_default_call(e, ctx, fuel) {
        return true;
    }
    let is_suspend_call = match &e.kind {
        ExprKind::Call {
            target: InvokeTarget::Method(m),
            args,
            ..
        } if args.last().is_some_and(|a| ctx.cont_match.matches(a)) => {
            is_valid_ast_suspend_callee(*m, ctx.facts, ctx.planned, ctx.ir_memo, fuel)
        }
        _ => false,
    };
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

    // 5. Unwrap redundant `(T) kcall` when `kcall` is a `KCall { suspend: true }` whose Kotlin
    //    return type is already `T` (or a subtype of `T`). kotlinc emits `check-cast T` only
    //    because the JVM suspend signature erases the return type to `Object`.
    if let ExprKind::Cast { ty, e: inner } = &e.kind {
        if matches!(&inner.kind, ExprKind::KCall(k) if k.suspend) {
            let redundant = match (inner.ty.class_id(), ty.class_id()) {
                (Some(ret_ty), Some(cast_ty)) => {
                    ret_ty == cast_ty
                        || program.is_subtype(ret_ty, cast_ty) == dexrs_model::Subtype::Yes
                }
                _ => inner.ty == *ty,
            };
            if redundant {
                let old = std::mem::replace(&mut e.kind, ExprKind::This);
                if let ExprKind::Cast { e: inner_box, .. } = old {
                    *e = *inner_box;
                    return true;
                }
            }
        }
    }

    let _ = symbols;
    changed
}

/// Rewrites a `$default` suspend call such as `FlowKt.toList$default(flow, null, cont, 1, null)`
/// into Kotlin receiver/call syntax with `$completion` and omitted default arguments dropped.
fn try_rewrite_suspend_default_call(
    e: &mut Expr,
    ctx: &SuspendRewriteCtx<'_>,
    fuel: &mut Fuel,
) -> bool {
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
    if ret != program.object_type() || args.len() != ps.len() || args.len() < 3 {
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
    if trailing_ints == 0 || ps.len() <= trailing_ints + 1 {
        return false;
    }
    let cont_idx = ps.len() - trailing_ints - 2;
    if !args
        .get(cont_idx)
        .is_some_and(|a| ctx.cont_match.matches(a))
    {
        return false;
    }
    let mut masks: Vec<i32> = Vec::with_capacity(trailing_ints);
    for m_arg in args.get(cont_idx + 1..ps.len() - 1).unwrap_or(&[]) {
        let Some(mv) = const_i64(m_arg) else {
            return false;
        };
        masks.push(mv as i32);
    }
    if masks.len() != trailing_ints {
        return false;
    }
    if !matches!(
        args.last().map(|a| &a.kind),
        Some(ExprKind::Lit(Literal::Null))
    ) {
        return false;
    }

    // Program `$default` suspend stub (including interface `$DefaultImpls` / `$-CC`, `k = 4`
    // facade `$default`, and R8-stripped `$default` stubs): rewrite directly to
    // `KCall { target, suspend: true, default: Some(DefaultCall { stub: m, masks }) }` so
    // `$completion` and omitted args are dropped cleanly AND `dexrs-verify` re-lowers back to `m`.
    let stub_m = {
        let lift = ctx.ir_memo.lift_with(ctx.facts, fuel);
        unwrap_synthetic_suspend_forwarder_with(program, kp, &lift, m)
    };
    let prog_target = kp
        .facts()
        .default_stub(m)
        .or_else(|| kp.facts().default_stub(stub_m))
        .map(|s| s.target)
        .or_else(|| {
            let lift = ctx.ir_memo.lift_with(ctx.facts, fuel);
            find_cross_class_default_stub_target_with(program, kp, &lift, stub_m)
        });
    if let Some(target) = prog_target {
        if is_valid_ast_suspend_callee(target, ctx.facts, ctx.planned, ctx.ir_memo, fuel) {
            let target_static =
                shape::method_def(program, target).is_some_and(|(_, md)| md.access.is_static());
            let kf = kp
                .decl_of_method(target)
                .and_then(|d| kp.index().function(d))
                .or_else(|| {
                    let lift = ctx.ir_memo.lift_with(ctx.facts, fuel);
                    super::canon::find_multifile_part_function(program, kp, Some(&lift), target)
                        .map(|(_, f)| f)
                });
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
                // When `recv_expr` is `None` (top-level extension), `ext_r` becomes `final_recv`
                // (JVM param 0), so value params are 0-indexed relative to `param_cursor = 1`.
                // When `recv_expr` is `Some` (member extension), `ext_r` is `KArg { param: 0 }`
                // and value params start at `param = 1`.
                let val_param_offset = usize::from(has_ext_recv && recv_expr.is_some());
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
                    let omitted = masks
                        .get(i / 32)
                        .is_some_and(|&mw| (mw & (1i32 << (i % 32))) != 0);
                    if omitted {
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
                        param: u32::try_from(val_param_offset + i).unwrap_or(u32::MAX),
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
                    default: Some(dexrs_ast::DefaultCall { stub: m, masks }),
                }));
                return true;
            }
        }
    }

    let [only_mask] = masks.as_slice() else {
        return false;
    };
    let mask = i64::from(*only_mask);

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
                    KotlinMetadata::FileFacade(_)
                        | KotlinMetadata::MultiFileClassFacade(_)
                        | KotlinMetadata::MultiFileClassPart { .. }
                )
            }) && (is_kotlin_library_runtime_class(program, kp, cid)
                || facts
                    .plan
                    .unit_of(cid)
                    .is_some_and(|u| planned.units.is_kotlin_unit(u)))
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
/// `Unit`, concrete reference classes, or `None` if generic/unknown).
fn suspend_callee_return_jtype(
    callee: MethodId,
    program: &Program<'_>,
    kp: &KotlinProgram,
) -> Option<JType> {
    let declared = |m: MethodId| {
        kp.decl_of_method(m)
            .and_then(|d| kp.index().function(d))
            .or_else(|| {
                kp.library()
                    .method(m)
                    .and_then(|d| kp.library().function(d))
            })
    };
    // A reference to an inherited function names the class it is called on.
    let kf = declared(callee).or_else(|| {
        let m = super::invert::resolve_inherited_method(program, callee)?;
        declared(m)
    });
    let overridden;
    let kf = if let Some(f) = kf {
        f
    } else {
        // A function R8 renamed has no declaration: the one its class's bridge overrides.
        let (def, _) = shape::method_def(program, callee)?;
        let bridge = def.methods.iter().find(|b| {
            b.access.is_bridge()
                && b.access.is_synthetic()
                && b.id != callee
                && program.callees(b.id).any(|(_, c, _)| c == callee)
        })?;
        overridden = find_overridden_suspend_km(program, kp, def.id, bridge.id)?;
        &overridden
    };
    let crate::km::KmClassifier::Class(name) = &kf.return_type.classifier else {
        return None;
    };
    let nullable = kf.return_type.is_nullable();
    let s = program.symbols();
    let lookup = |desc: &str| s.lookup_type(desc).map(JType::class);
    match name.as_str() {
        "kotlin/Boolean" => {
            if nullable {
                lookup("Ljava/lang/Boolean;")
            } else {
                Some(JType::Prim(Prim::Boolean))
            }
        }
        "kotlin/Byte" => {
            if nullable {
                lookup("Ljava/lang/Byte;")
            } else {
                Some(JType::Prim(Prim::Byte))
            }
        }
        "kotlin/Short" => {
            if nullable {
                lookup("Ljava/lang/Short;")
            } else {
                Some(JType::Prim(Prim::Short))
            }
        }
        "kotlin/Char" => {
            if nullable {
                lookup("Ljava/lang/Character;")
            } else {
                Some(JType::Prim(Prim::Char))
            }
        }
        "kotlin/Int" => {
            if nullable {
                lookup("Ljava/lang/Integer;")
            } else {
                Some(JType::Prim(Prim::Int))
            }
        }
        "kotlin/Long" => {
            if nullable {
                lookup("Ljava/lang/Long;")
            } else {
                Some(JType::Prim(Prim::Long))
            }
        }
        "kotlin/Float" => {
            if nullable {
                lookup("Ljava/lang/Float;")
            } else {
                Some(JType::Prim(Prim::Float))
            }
        }
        "kotlin/Double" => {
            if nullable {
                lookup("Ljava/lang/Double;")
            } else {
                Some(JType::Prim(Prim::Double))
            }
        }
        "kotlin/Unit" => (!nullable).then_some(JType::Prim(Prim::Void)),
        "kotlin/String" => lookup("Ljava/lang/String;"),
        "kotlin/Any" => lookup("Ljava/lang/Object;"),
        "kotlin/CharSequence" => lookup("Ljava/lang/CharSequence;"),
        "kotlin/Number" => lookup("Ljava/lang/Number;"),
        "kotlin/Throwable" => lookup("Ljava/lang/Throwable;"),
        "kotlin/Comparable" => lookup("Ljava/lang/Comparable;"),
        "kotlin/collections/List" | "kotlin/collections/MutableList" => lookup("Ljava/util/List;"),
        "kotlin/collections/Set" | "kotlin/collections/MutableSet" => lookup("Ljava/util/Set;"),
        "kotlin/collections/Map" | "kotlin/collections/MutableMap" => lookup("Ljava/util/Map;"),
        "kotlin/collections/Collection" | "kotlin/collections/MutableCollection" => {
            lookup("Ljava/util/Collection;")
        }
        "kotlin/collections/Iterable" | "kotlin/collections/MutableIterable" => {
            lookup("Ljava/lang/Iterable;")
        }
        "kotlin/collections/Iterator" | "kotlin/collections/MutableIterator" => {
            lookup("Ljava/util/Iterator;")
        }
        other => {
            let desc = format!("L{};", other.replace('.', "$"));
            lookup(&desc)
        }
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
    // Try own `KmFunction` first, then overridden `KmFunction` from superclass/interface;
    // when neither exists (metadata-stripped `suspend fun` or local `suspend fun` absent from
    // `KmClass.functions`), synthesize a clean JVM-fallback `KotlinFunDecl`.
    let Some(kf) = kp
        .decl_of_method(m.id)
        .and_then(|d| kp.index().function(d))
        .cloned()
        .or_else(|| find_overridden_suspend_km(program, kp, class_id, m.id))
    else {
        return build_suspend_fun_decl_jvm_fallback(
            program,
            kp,
            class_id,
            class_ty,
            is_iface,
            m,
            overrides_cache,
            fuel,
        );
    };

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
    let type_params = fun_type_params(s, &fn_scope, m.access, &kf);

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
    let (mut modality, flags) =
        jvm_body_modifiers(m.access, km_modality(kf.flags.modality()), flags);
    if !m.has_no_body()
        && is_iface
        && modality == Modality::Final
        && visibility != KVisibility::Private
    {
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

/// Synthesizes a clean [`KotlinFunDecl`] for a `suspend` function whose `@kotlin.Metadata` is
/// stripped (e.g. `.r8o` / `--kotlin-stripped=auto`) or absent (e.g. a `private static` local
/// `suspend fun` omitted from `KmClass.functions`).
#[allow(clippy::too_many_arguments)]
fn build_suspend_fun_decl_jvm_fallback(
    program: &Program<'_>,
    kp: &KotlinProgram,
    class_id: ClassId,
    class_ty: TypeId,
    is_iface: bool,
    m: &mut MethodAst,
    overrides_cache: &mut OverrideCache,
    fuel: &mut Fuel,
) -> Option<KotlinFunDecl> {
    if m.params.is_empty() {
        return None;
    }
    let runtime = kp.runtime();
    let val_param_count = m.params.len() - 1;

    // Collect unconditional entry-block `checkNotNullParameter` / `checkParameterIsNotNull` checks.
    let mut not_null_locals: BTreeSet<LocalId> = BTreeSet::new();
    let mut check_param_names: BTreeMap<LocalId, String> = BTreeMap::new();
    collect_entry_param_null_checks(
        &m.body.stmts,
        program,
        runtime,
        &mut not_null_locals,
        &mut check_param_names,
    );

    let mut params = Vec::with_capacity(val_param_count);
    for i in 0..val_param_count {
        let jp = m.params.get(i)?;
        let jty = m.body.local(jp.local).map_or(JType::Null, |d| d.ty.clone());
        let existing_not_null = m
            .body
            .local(jp.local)
            .and_then(|d| d.kotlin.as_ref())
            .is_some_and(|kl| kl.null == KNull::NotNull);
        let is_not_null =
            jty.is_primitive() || not_null_locals.contains(&jp.local) || existing_not_null;
        let mut kty = if is_not_null {
            KType::not_null(jty)
        } else {
            KType::platform(jty)
        };
        normalize_suspend_fun_ktype(&mut kty, runtime);

        let checked_name = check_param_names.get(&jp.local).map(String::as_str);
        if let Some(ld) = m.body.local_mut(jp.local) {
            if let Some(cname) = checked_name {
                if ld.name_hint.as_ref().is_none_or(|h| h.source_rank() > 3) {
                    ld.name_hint = Some(NameHint::Intrinsic(cname.into()));
                }
            }
            if ld.kotlin.is_none() {
                ld.kotlin = Some(KLocal {
                    ty: kty.clone(),
                    null: kty.null(),
                    explicit_type: false,
                });
            }
        }
        let pname: Box<str> = m
            .body
            .local(jp.local)
            .and_then(|d| d.name_hint.as_ref())
            .and_then(|h| {
                h.text()
                    .or_else(|| h.dex().and_then(|sid| program.symbols().get_string(sid)))
            })
            .map(Into::into)
            .or_else(|| checked_name.map(Into::into))
            .unwrap_or_else(|| format!("p{i}").into());
        params.push(KParam {
            local: jp.local,
            name: pname,
            ty: kty,
            default: None,
            vararg: false,
        });
    }

    // Infer return type: `Unit` if every return in the inverted body returns `Unit.INSTANCE` or
    // `Return(None)` (void), otherwise `Any?`.
    let mut saw_return = false;
    let is_unit_ret = !m.has_no_body()
        && all_returns_unit(&m.body.stmts, program, runtime, &mut saw_return, 0)
        && saw_return;
    let is_coroutine_singletons_ret = m.ret.class_id().is_some_and(|tid| {
        runtime
            .types(RuntimeRole::CoroutineSingletons)
            .contains(&tid)
    });
    let ret = if is_unit_ret {
        KType::not_null(JType::Prim(Prim::Void))
    } else if !m.ret.is_primitive() && !is_coroutine_singletons_ret {
        KType::nullable(m.ret.clone())
    } else {
        KType::nullable(JType::class(program.object_type()))
    };

    let mut flags = KFlags::SUSPEND;
    let overrides = !m.access.is_static()
        && overrides_cache.is_override_method(program, kp, class_ty, m.id, fuel);
    if overrides {
        flags = flags.with(KFlags::OVERRIDE);
    }

    let visibility = if m.access.is_private() {
        KVisibility::Private
    } else if m.access.is_protected() {
        KVisibility::Protected
    } else {
        KVisibility::Public
    };
    let class_is_final = program
        .get_class_by_id(class_id)
        .is_some_and(|cd| cd.access.is_final());
    let modality = if (is_iface && visibility != KVisibility::Private)
        || (!m.access.is_final()
            && !m.access.is_static()
            && !m.access.is_private()
            && !class_is_final)
    {
        Modality::Open
    } else {
        Modality::Final
    };
    let (modality, flags) = jvm_body_modifiers(m.access, modality, flags);

    let mut jvm = Vec::new();
    if m.access.is_declared_synchronized() || (m.access.is_synchronized() && m.access.is_native()) {
        jvm.push(dexrs_ast::JvmAnnotation::Synchronized);
    }
    if m.access.is_strict() {
        jvm.push(dexrs_ast::JvmAnnotation::Strictfp);
    }

    Some(KotlinFunDecl {
        name: shape::name(program, m.id).into(),
        modifiers: KModifiers {
            visibility,
            modality,
            flags,
            jvm,
        },
        type_params: Vec::new(),
        receiver: None,
        receiver_local: None,
        params,
        ret,
    })
}

/// Scans leading straight-line statements of a method body for unconditional
/// `Intrinsics.checkNotNullParameter(p, "name")` / `checkParameterIsNotNull(p, "name")` calls.
fn collect_entry_param_null_checks(
    stmts: &[Stmt],
    _program: &Program<'_>,
    runtime: &RuntimeMap,
    out_not_null: &mut BTreeSet<LocalId>,
    out_names: &mut BTreeMap<LocalId, String>,
) {
    for s in stmts {
        match s {
            Stmt::Expr(Expr {
                kind:
                    ExprKind::Call {
                        target: InvokeTarget::Method(method),
                        args,
                        ..
                    },
                ..
            }) if matches!(
                runtime.role_of_method(*method),
                Some(RuntimeRole::CheckNotNullParameter | RuntimeRole::CheckParameterIsNotNull)
            ) =>
            {
                if let Some(Expr {
                    kind: ExprKind::Local(lid),
                    ..
                }) = args.first()
                {
                    out_not_null.insert(*lid);
                    if let Some(Expr {
                        kind: ExprKind::Lit(Literal::Str(js)),
                        ..
                    }) = args.get(1)
                    {
                        let name = js.to_string_lossy();
                        if !name.is_empty() && !name.starts_with('$') {
                            out_names.entry(*lid).or_insert(name);
                        }
                    }
                }
            }
            Stmt::Declare { .. } => {}
            _ => break,
        }
    }
}

fn is_unit_return_expr(e: &Expr, program: &Program<'_>, runtime: &RuntimeMap) -> bool {
    let s_sym = program.symbols();
    let is_unit_field = matches!(
        &e.kind,
        ExprKind::Field { obj: None, field }
            if runtime.fields(RuntimeRole::Unit).contains(field)
                || (s_sym.type_desc(s_sym.field(*field).class) == "Lkotlin/Unit;"
                    && s_sym.get_string(s_sym.field(*field).name) == Some("INSTANCE"))
    );
    let is_unit_obj = matches!(
        &e.kind,
        ExprKind::ObjectRef(ty)
            if runtime.role_of_type(*ty) == Some(RuntimeRole::Unit)
                || s_sym.type_desc(*ty) == "Lkotlin/Unit;"
    );
    is_unit_field
        || is_unit_obj
        || e.ty.is_void()
        || e.ty
            .class_id()
            .is_some_and(|t| runtime.role_of_type(t) == Some(RuntimeRole::Unit))
}

/// Returns `true` when every return targeting the enclosing function in `stmts` (including
/// expression-position returns such as `ElvisDefault::Return` and `Stmt::Return` inside `Run` /
/// `IfExpr` / `When` / `TryExpr` blocks, while stopping at nested `Lambda` / `KLambda` /
/// anonymous-class `New { body: Some(_), .. }` boundaries) is `Return(None)` or returns
/// `Unit.INSTANCE` / a `Unit`-typed expression.
fn all_returns_unit(
    stmts: &[Stmt],
    program: &Program<'_>,
    runtime: &RuntimeMap,
    saw_return: &mut bool,
    depth: usize,
) -> bool {
    if depth >= MAX_DEPTH {
        return false;
    }
    for s in stmts {
        match s {
            Stmt::Return(None) => *saw_return = true,
            Stmt::Return(Some(e)) => {
                if !all_returns_unit_expr(e, program, runtime, saw_return, depth + 1) {
                    return false;
                }
                *saw_return = true;
                if !is_unit_return_expr(e, program, runtime) {
                    return false;
                }
            }
            _ => {
                let mut ok = true;
                s.for_each_expr(|e| {
                    if ok && !all_returns_unit_expr(e, program, runtime, saw_return, depth + 1) {
                        ok = false;
                    }
                });
                if !ok {
                    return false;
                }
                for child in s.child_lists() {
                    if !all_returns_unit(child, program, runtime, saw_return, depth + 1) {
                        return false;
                    }
                }
            }
        }
    }
    true
}

fn all_returns_unit_expr(
    e: &Expr,
    program: &Program<'_>,
    runtime: &RuntimeMap,
    saw_return: &mut bool,
    depth: usize,
) -> bool {
    if depth >= MAX_DEPTH {
        return false;
    }
    match &e.kind {
        ExprKind::Lambda { .. } | ExprKind::KLambda(_) => return true,
        ExprKind::New {
            outer,
            args,
            body: Some(_),
            ..
        } => {
            if let Some(o) = outer {
                if !all_returns_unit_expr(o, program, runtime, saw_return, depth + 1) {
                    return false;
                }
            }
            for a in args {
                if !all_returns_unit_expr(a, program, runtime, saw_return, depth + 1) {
                    return false;
                }
            }
            return true;
        }
        ExprKind::Elvis { default, .. } => match &**default {
            ElvisDefault::Return(None) => *saw_return = true,
            ElvisDefault::Return(Some(ret_e)) => {
                *saw_return = true;
                if !is_unit_return_expr(ret_e, program, runtime) {
                    return false;
                }
            }
            _ => {}
        },
        _ => {}
    }
    let mut ok = true;
    e.for_each_child(|c| {
        if ok && !all_returns_unit_expr(c, program, runtime, saw_return, depth + 1) {
            ok = false;
        }
    });
    if !ok {
        return false;
    }
    e.for_each_block(|b| {
        if ok && !all_returns_unit(&b.stmts, program, runtime, saw_return, depth + 1) {
            ok = false;
        }
        if ok {
            if let Some(v) = &b.value {
                if !all_returns_unit_expr(v, program, runtime, saw_return, depth + 1) {
                    ok = false;
                }
            }
        }
    });
    ok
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
        if inline_nested_lambda_helpers(unit, facts, planned, cid, fuel) {
            changed = true;
        }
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

    if include_non_restricted
        && unit.classes.iter().any(|c| {
            kp.facts()
                .machine(c.id)
                .is_some_and(|mc| mc.kind.is_suspend_lambda())
        })
        && inline_static_suspend_lambda_creators(unit, facts, planned, fuel)
    {
        changed = true;
    }

    changed
}

/// Identifies a `static` lambda-body helper `o_id` on `owner_cid` whose only callers in the
/// program are a single lambda class `S` in `unit` (directly, or through `static synthetic`
/// 1-call forwarders `M -> o_id` on `owner_cid` that `COMMON`'s `accessors` pass rewrote
/// before `class lambda` ran). Returns `Some((s_cid, is_hidden, forwarder_ids))` when exact.
fn single_lambda_creator_info(
    unit: &UnitAst,
    facts: &UnitFacts<'_>,
    planned: &KotlinPlanned,
    owner_cid: ClassId,
    owner_ty: TypeId,
    o_id: MethodId,
) -> Option<(ClassId, bool, Vec<MethodId>)> {
    if !facts.all_refs_in_unit(RefKey::Method(o_id)) {
        return None;
    }
    let program = facts.program;
    let pf = planned.program.facts();
    let is_unit_lambda_class =
        |cid: ClassId| -> bool { pf.is_lambda_class(cid) && unit.class(cid).is_some() };
    let xrefs = program.xrefs_to_method(o_id);
    if xrefs.is_empty() {
        return None;
    }
    let mut lambda_classes: BTreeSet<ClassId> = BTreeSet::new();
    let mut forwarders: Vec<MethodId> = Vec::new();
    for xr in xrefs {
        let caller_ty = program.symbols().method(xr.method).class;
        let caller_cid = program.class_id(caller_ty)?;
        if is_unit_lambda_class(caller_cid) {
            lambda_classes.insert(caller_cid);
            continue;
        }
        // Check if `xr.method` is a 1-call `static synthetic` forwarding accessor `M -> o_id`
        // on `owner_cid` whose callers are all in a lambda class in `unit`.
        if caller_cid != owner_cid {
            return None;
        }
        let (_, md_idx) = program.method_def(xr.method)?;
        let owner_def = program.get_class_by_id(owner_cid)?;
        let md = owner_def
            .methods
            .get(md_idx)
            .filter(|m| m.id == xr.method)?;
        if !md.access.is_static() || !md.access.is_synthetic() {
            return None;
        }
        let m_ir = facts.ir(xr.method)?;
        if static_forward_target_ir(&m_ir, program, owner_ty, xr.method) != Some(o_id) {
            return None;
        }
        if !facts.all_refs_in_unit(RefKey::Method(xr.method)) {
            return None;
        }
        let m_xrefs = program.xrefs_to_method(xr.method);
        if m_xrefs.is_empty() {
            return None;
        }
        for mxr in m_xrefs {
            let mc_ty = program.symbols().method(mxr.method).class;
            let mc_cid = program.class_id(mc_ty)?;
            if !is_unit_lambda_class(mc_cid) {
                return None;
            }
            lambda_classes.insert(mc_cid);
        }
        if !forwarders.contains(&xr.method) {
            forwarders.push(xr.method);
        }
    }
    if lambda_classes.len() != 1 {
        return None;
    }
    let s_cid = *lambda_classes.iter().next()?;
    let is_hidden = unit.class(s_cid).is_some_and(|c| c.hidden.is_some());
    Some((s_cid, is_hidden, forwarders))
}

/// Folds an unhidden single-site `d8_lambda` class `s_cid` directly into its creation site
/// with `helper_ast` (`o_id`) inlined as its lambda body, retyping any class-typed locals
/// (`var o2: La32/o`) to the lambda's SAM interface so `fold_at_site` can hide `s_cid`.
fn fold_d8_lambda_with_static_helper(
    unit: &mut UnitAst,
    facts: &UnitFacts<'_>,
    planned: &KotlinPlanned,
    s_cid: ClassId,
    o_id: MethodId,
    fwds: &[MethodId],
    fuel: &mut Fuel,
) -> bool {
    let program = facts.program;
    if !planned.program.facts().d8_lambdas().contains(&s_cid) {
        return false;
    }
    let Some(s_ast) = unit.class(s_cid).cloned() else {
        return false;
    };
    if s_ast.hidden.is_some() || s_ast.interfaces.len() != 1 {
        return false;
    }
    let Some(iface_jty) = s_ast.interfaces.first().cloned() else {
        return false;
    };
    let Some(iface_ty) = iface_jty.class_id() else {
        return false;
    };
    let is_func_family = function_family_arity(iface_ty, facts).is_some();
    let Some(arity) = sam_interface_arity(iface_ty, facts) else {
        return false;
    };
    // Parse constructor capture order from IR (`this.f = param_i`).
    let lift = |m: MethodId| facts.ir(m).map(std::borrow::Cow::into_owned);
    let ctor_order = extract_ctor_capture_order(program, s_cid, &lift);
    let ctor_param_count = program.get_class_by_id(s_cid).and_then(|d| {
        d.methods
            .iter()
            .find(|m| shape::name(program, m.id) == "<init>")
            .map(|m| {
                program
                    .symbols()
                    .proto(program.symbols().method(m.id).proto)
                    .params
                    .len()
            })
    });
    let Some(ctor_param_count) = ctor_param_count else {
        return false;
    };
    if ctor_order.len() != ctor_param_count {
        return false;
    }
    let field_to_param: BTreeMap<FieldId, usize> =
        ctor_order.iter().map(|&(pi, fid)| (fid, pi)).collect();

    // Find the single non-constructor, non-static SAM method of `s_cid`.
    let mut impl_candidates = s_ast.methods().filter(|m| {
        !m.access.is_static()
            && !matches!(
                m.kind,
                dexrs_ast::MethodKind::Constructor | dexrs_ast::MethodKind::StaticInit
            )
            && m.params.len() == arity
    });
    let Some(impl_method) = impl_candidates.next().cloned() else {
        return false;
    };
    if impl_candidates.next().is_some()
        || impl_method.has_no_body()
        || matches!(
            impl_method.tier,
            dexrs_ast::Tier::Listing | dexrs_ast::Tier::Bytecode
        )
    {
        return false;
    }

    let Some((_, helper_ast)) = unit.method(o_id) else {
        return false;
    };
    let helper = helper_ast.clone();
    let mut forwarders_map = BTreeMap::new();
    for &f in fwds {
        forwarders_map.insert(f, o_id);
    }

    let Some((arg_srcs, saw_unit)) = d8_forward_arg_srcs(
        &impl_method,
        &helper,
        o_id,
        &forwarders_map,
        &field_to_param,
        facts,
        planned,
    ) else {
        return false;
    };

    let s_ty = s_ast.ty;
    let impl_id = impl_method.id;
    let sam_ctor = (!is_func_family).then_some(iface_ty);
    let returns_unit = saw_unit || is_unit_return_method(o_id, facts, planned);

    let folded = fold_at_site(
        unit,
        facts,
        s_cid,
        KotlinHide::LambdaClass,
        |enclosing_body, captures| {
            if captures.len() != ctor_param_count {
                return None;
            }
            let finals = final_locals(enclosing_body);
            if !captures
                .iter()
                .all(|c| is_safe_capture(c, &finals) || matches!(c.kind, ExprKind::Lit(_)))
            {
                return None;
            }
            let mut skip_locals = BTreeSet::new();
            let mut local_exprs = BTreeMap::new();
            let mut param_order: Vec<(usize, LocalId)> = Vec::new();
            for (src, hparam) in arg_srcs.iter().zip(&helper.params) {
                match *src {
                    ArgSrc::Capture(ci) => {
                        let cap = captures.get(ci)?.clone();
                        skip_locals.insert(hparam.local);
                        local_exprs.insert(hparam.local, cap);
                    }
                    ArgSrc::Param(pi) => {
                        param_order.push((pi, hparam.local));
                    }
                }
            }
            param_order.sort_by_key(|&(pi, _)| pi);

            let local_map = copy_locals_into(&helper, enclosing_body, &skip_locals)?;
            let label_shift = next_label(&enclosing_body.stmts).saturating_add(1);
            let subst = InlineSubst {
                locals: local_map.clone(),
                local_exprs,
                field_exprs: BTreeMap::new(),
                this_expr: None,
                label_shift,
                _marker: std::marker::PhantomData,
            };
            let mut stmts = helper.body.stmts.clone();
            apply_subst_stmts(&mut stmts, &subst, 0);

            let mut kparams = Vec::with_capacity(param_order.len());
            for (_, old_local) in &param_order {
                let &new_local = local_map.get(old_local)?;
                if let Some(decl) = enclosing_body.local_mut(new_local) {
                    if decl.kotlin.is_none() {
                        let kt = if decl.ty.is_primitive() {
                            dexrs_ast::KType::not_null(decl.ty.clone())
                        } else {
                            dexrs_ast::KType::platform(decl.ty.clone())
                        };
                        decl.kotlin = Some(KLocal {
                            null: kt.null(),
                            ty: kt,
                            explicit_type: false,
                        });
                    }
                }
                kparams.push(LambdaParam {
                    local: new_local,
                    typed: !is_func_family,
                    it: false,
                });
            }
            let body = stmts_to_kblock(stmts, facts, returns_unit, is_func_family);

            // Retype any local declaration or expression in `enclosing_body` still carrying
            // `s_ty` (e.g. `var o2 = new o(this)`) so `fold_at_site`'s `printed_refs_without`
            // sees zero references to `s_cid`.
            for ld in &mut enclosing_body.locals {
                if ld.ty.class_id() == Some(s_ty) {
                    ld.ty = iface_jty.clone();
                    if let Some(kl) = &mut ld.kotlin {
                        if kl.ty.ty.class_id() == Some(s_ty) {
                            kl.ty.ty = iface_jty.clone();
                        }
                    }
                }
            }
            retype_class_typed_exprs(&mut enclosing_body.stmts, s_ty, &iface_jty, 0);

            Some(Expr::synth(
                ExprKind::KLambda(Box::new(KLambda {
                    params: kparams,
                    body,
                    suspend: false,
                    composable: false,
                    receiver: None,
                    sam_ctor,
                    origin: LambdaOrigin::D8Class {
                        class: s_cid,
                        forwarder: Some(impl_id),
                    },
                })),
                iface_jty.clone(),
            ))
        },
        fuel,
    );
    if folded {
        if let Some(reason) = unit.class(s_cid).and_then(|c| c.hidden.clone()) {
            hide_class_members(unit, s_cid, &reason);
        }
    }
    folded
}

/// Where each argument of a d8 lambda's forwarding call comes from: a constructor capture
/// (by constructor parameter index) or a parameter of the SAM method (by index).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ArgSrc {
    Capture(usize),
    Param(usize),
}

/// Matches a d8 lambda's SAM method `impl_method` that only casts and forwards to helper `o_id`
/// (directly or through one of `forwarders_map`), returning each argument's source and whether
/// the method returns `Unit` after the call.
fn d8_forward_arg_srcs(
    impl_method: &MethodAst,
    helper: &MethodAst,
    o_id: MethodId,
    forwarders_map: &BTreeMap<MethodId, MethodId>,
    field_to_param: &BTreeMap<FieldId, usize>,
    facts: &UnitFacts<'_>,
    planned: &KotlinPlanned,
) -> Option<(Vec<ArgSrc>, bool)> {
    // Verify `impl_method` only casts and forwards (`docs/KOTLIN.md` §4.3) directly to `o_id`
    // (or `f in fwds`), mapping every argument to either a capture field `this.f` or a unique
    // parameter of `impl_method`: every `Declare` before the call is a conversion alias that
    // some argument reads, each parameter is converted in parameter order, and a cast of a
    // parameter is to the helper parameter's own type (the bridge's cast once the lambda's
    // parameter takes that type).
    let fwd = match_helper_forward(&impl_method.body.stmts, None, facts)?;
    if resolve_helper_id(fwd.callee, forwarders_map, None) != Some(o_id)
        || fwd.args.len() != helper.params.len()
        || !helper_forward_value_ok(&fwd, o_id, facts, planned)
    {
        return None;
    }
    let mut local_defs: BTreeMap<LocalId, &Expr> = BTreeMap::new();
    for d in &fwd.prefix {
        if let Stmt::Declare {
            local,
            init: Some(init),
        } = d
        {
            if !fwd.args.iter().any(|a| expr_mentions_local(a, *local, 0)) {
                return None;
            }
            local_defs.insert(*local, init);
        }
    }
    let mut seen_params = BTreeSet::new();
    let mut last_pi: Option<usize> = None;
    let mut srcs = Vec::with_capacity(fwd.args.len());
    for (i, a) in fwd.args.iter().enumerate() {
        if let Some(fid) = extract_this_capture_field(a, field_to_param, &local_defs) {
            srcs.push(ArgSrc::Capture(*field_to_param.get(&fid)?));
        } else {
            let pi = extract_method_param_index(a, &impl_method.params, &local_defs, facts)?;
            if !seen_params.insert(pi) || last_pi.is_some_and(|l| pi <= l) {
                return None;
            }
            last_pi = Some(pi);
            let resolved = match &a.kind {
                ExprKind::Local(l) => local_defs.get(l).copied().unwrap_or(a),
                _ => a,
            };
            if let ExprKind::Cast { ty, .. } = &resolved.kind {
                let hty = helper
                    .params
                    .get(i)
                    .and_then(|hp| helper.body.local(hp.local))
                    .map(|d| &d.ty);
                if hty != Some(ty) {
                    return None;
                }
            }
            srcs.push(ArgSrc::Param(pi));
        }
    }
    if seen_params.len() != impl_method.params.len() {
        return None;
    }
    Some((srcs, fwd.saw_unit))
}

fn extract_this_capture_field<'a>(
    mut e: &'a Expr,
    field_to_param: &BTreeMap<FieldId, usize>,
    local_defs: &BTreeMap<LocalId, &'a Expr>,
) -> Option<FieldId> {
    for _ in 0..8 {
        match &e.kind {
            ExprKind::Local(l) => {
                e = local_defs.get(l)?;
            }
            ExprKind::Cast { e: inner, .. } => {
                e = inner;
            }
            ExprKind::Field {
                obj: Some(o),
                field,
            } if matches!(o.kind, ExprKind::This) && field_to_param.contains_key(field) => {
                return Some(*field);
            }
            _ => return None,
        }
    }
    None
}

fn extract_method_param_index<'a>(
    mut e: &'a Expr,
    params: &[dexrs_ast::JParam],
    local_defs: &BTreeMap<LocalId, &'a Expr>,
    facts: &UnitFacts<'_>,
) -> Option<usize> {
    for _ in 0..8 {
        match &e.kind {
            ExprKind::Local(l) => {
                if let Some(pi) = params.iter().position(|p| p.local == *l) {
                    return Some(pi);
                }
                e = local_defs.get(l)?;
            }
            ExprKind::Cast { e: inner, .. } => {
                e = inner;
            }
            ExprKind::Call {
                recv: Some(r),
                target: InvokeTarget::Method(m),
                args,
                ..
            } if args.is_empty() && is_unbox_method(facts.program, *m).is_some() => {
                e = r;
            }
            _ => return None,
        }
    }
    None
}

/// Inlines unhidden `static` lambda-body helper methods in units with suspend lambdas into the
/// `KLambda` literals that call them (or folds their single unhidden `d8_lambda` wrapper class
/// with the helper body directly), and hides them once unreferenced. Without this, kotlinc
/// 2.x + R8's `d8_lambda -> public static synthetic M -> private static final O` chains leave
/// `O` unhidden after `COMMON`'s `accessors` pass rewrites `M` to `O` (before `class lambda`
/// runs), so Kotlin legalisation drops `O` to Tier 4 (`no Kotlin form: static method outside
/// an object`) and destroys every folded suspend lambda inside `O`.
fn inline_static_suspend_lambda_creators(
    unit: &mut UnitAst,
    facts: &UnitFacts<'_>,
    planned: &KotlinPlanned,
    fuel: &mut Fuel,
) -> bool {
    let mut any_changed = false;
    for _ in 0..8 {
        if fuel.consume(1).is_err() {
            break;
        }
        let mut candidates: Vec<(MethodId, ClassId, bool, Vec<MethodId>)> = Vec::new();
        for c in &unit.classes {
            if c.hidden.is_some() {
                continue;
            }
            for m in c.methods() {
                if m.hidden.is_some()
                    || !m.access.is_static()
                    || matches!(
                        m.kind,
                        dexrs_ast::MethodKind::Constructor | dexrs_ast::MethodKind::StaticInit
                    )
                    || m.has_no_body()
                    || matches!(m.tier, dexrs_ast::Tier::Listing | dexrs_ast::Tier::Bytecode)
                {
                    continue;
                }
                let is_non_public = m.access.is_private()
                    || m.access.is_synthetic()
                    || (!m.access.is_public() && !m.access.is_protected());
                if !is_non_public {
                    continue;
                }
                if let Some((s_cid, is_hidden, fwds)) =
                    single_lambda_creator_info(unit, facts, planned, c.id, c.ty, m.id)
                {
                    candidates.push((m.id, s_cid, is_hidden, fwds));
                }
            }
        }
        if candidates.is_empty() {
            break;
        }
        let mut round_changed = false;
        for (o_id, s_cid, is_hidden, fwds) in candidates {
            if fuel.consume(1).is_err() {
                break;
            }
            if unit.method(o_id).is_none_or(|(_, m)| m.hidden.is_some()) {
                continue;
            }
            if !is_hidden {
                if fold_d8_lambda_with_static_helper(unit, facts, planned, s_cid, o_id, &fwds, fuel)
                {
                    let refs = printed_refs_without(unit, facts.symbols(), MemberKey::Method(o_id));
                    if !refs.truncated && !refs.refers_to(unit, MemberKey::Method(o_id)) {
                        let reason = HiddenReason::new(HideKind::Kotlin(KotlinHide::LambdaClass));
                        let _ = hide::hide(unit, MemberKey::Method(o_id), reason.clone());
                        for f in fwds {
                            let f_refs =
                                printed_refs_without(unit, facts.symbols(), MemberKey::Method(f));
                            if !f_refs.truncated && !f_refs.refers_to(unit, MemberKey::Method(f)) {
                                let _ = hide::hide(unit, MemberKey::Method(f), reason.clone());
                            }
                        }
                    }
                    round_changed = true;
                    any_changed = true;
                }
                continue;
            }
            let Some((_, helper_ast)) = unit.method(o_id) else {
                continue;
            };
            let helper_clone = helper_ast.clone();
            let mut helpers = BTreeMap::new();
            helpers.insert(o_id, helper_clone);
            let mut forwarders = BTreeMap::new();
            for &f in &fwds {
                forwarders.insert(f, o_id);
            }

            // Try inlining `o_id` into any enclosing body in `unit`, tracking snapshots so we
            // roll back cleanly if `o_id` still has remaining printed references afterward.
            let mut saved_methods: Vec<(usize, usize, Body)> = Vec::new();
            let mut saved_props: Vec<(usize, usize, bool, Body)> = Vec::new();
            let mut inlined_any = false;

            for (ci, c) in unit.classes.iter_mut().enumerate() {
                if c.hidden.is_some() {
                    continue;
                }
                for (mi, mem) in c.members.iter_mut().enumerate() {
                    let MemberAst::Method(m) = mem else { continue };
                    if m.id == o_id
                        || m.hidden.is_some()
                        || m.has_no_body()
                        || matches!(m.tier, dexrs_ast::Tier::Listing | dexrs_ast::Tier::Bytecode)
                    {
                        continue;
                    }
                    let snap = m.body.clone();
                    if inline_helpers_in_body(
                        &mut m.body,
                        &helpers,
                        &forwarders,
                        None,
                        facts,
                        planned,
                        fuel,
                    ) {
                        saved_methods.push((ci, mi, snap));
                        inlined_any = true;
                    }
                }
                if let Some(kd) = &mut c.kotlin {
                    for (pi, prop) in kd.properties.iter_mut().enumerate() {
                        if let Some(b) = &mut prop.get_body {
                            let snap = b.clone();
                            if inline_helpers_in_body(
                                b,
                                &helpers,
                                &forwarders,
                                None,
                                facts,
                                planned,
                                fuel,
                            ) {
                                saved_props.push((ci, pi, true, snap));
                                inlined_any = true;
                            }
                        }
                        if let Some(b) = &mut prop.set_body {
                            let snap = b.clone();
                            if inline_helpers_in_body(
                                b,
                                &helpers,
                                &forwarders,
                                None,
                                facts,
                                planned,
                                fuel,
                            ) {
                                saved_props.push((ci, pi, false, snap));
                                inlined_any = true;
                            }
                        }
                    }
                }
            }

            if !inlined_any {
                continue;
            }

            let refs = printed_refs_without(unit, facts.symbols(), MemberKey::Method(o_id));
            if !refs.truncated && !refs.refers_to(unit, MemberKey::Method(o_id)) {
                let reason = HiddenReason::new(HideKind::Kotlin(KotlinHide::LambdaClass));
                if hide::hide(unit, MemberKey::Method(o_id), reason.clone()) {
                    for f in fwds {
                        let f_refs =
                            printed_refs_without(unit, facts.symbols(), MemberKey::Method(f));
                        if !f_refs.truncated && !f_refs.refers_to(unit, MemberKey::Method(f)) {
                            let _ = hide::hide(unit, MemberKey::Method(f), reason.clone());
                        }
                    }
                    round_changed = true;
                    any_changed = true;
                    continue;
                }
            }

            // Roll back if `o_id` could not be cleanly hidden.
            for (ci, mi, snap) in saved_methods {
                if let Some(MemberAst::Method(m)) =
                    unit.classes.get_mut(ci).and_then(|c| c.members.get_mut(mi))
                {
                    m.body = snap;
                }
            }
            for (ci, pi, is_get, snap) in saved_props {
                if let Some(prop) = unit
                    .classes
                    .get_mut(ci)
                    .and_then(|c| c.kotlin.as_mut())
                    .and_then(|k| k.properties.get_mut(pi))
                {
                    if is_get {
                        prop.get_body = Some(snap);
                    } else {
                        prop.set_body = Some(snap);
                    }
                }
            }
        }
        if !round_changed {
            break;
        }
    }
    any_changed
}

/// Inlines static nested-lambda body helpers (`C.O`, reached directly or through d8/R8
/// synthetic forwarding accessors `C.M -> C.O`) of suspend-lambda class `cid` into:
///
/// 1. nested `KLambda` literals inside `cid`'s `invokeSuspend` (or inside other static helpers
///    of `cid` for multi-level nested lambdas), where `class lambda` folded the d8 lambda class
///    as `{ p -> C.O(captures..., p) }` because `COMMON`'s `accessors` pass rewrote `S -> C.M`
///    into `S -> C.O` before `class lambda` ran; and
/// 2. any unhidden `d8_lambda` class `S` in `unit` whose SAM method still calls `C.O` / `C.M`.
///
/// After inlining, no printed body names `C.O` or `C.M`, so folding and hiding `cid` leaves
/// zero dangling references and preserves D3.
fn inline_nested_lambda_helpers(
    unit: &mut UnitAst,
    facts: &UnitFacts<'_>,
    planned: &KotlinPlanned,
    cid: ClassId,
    fuel: &mut Fuel,
) -> bool {
    let program = facts.program;
    let Some(class_ast) = unit.class(cid) else {
        return false;
    };
    let class_ty = class_ast.ty;
    let invoke_suspend_id = find_invoke_suspend(program, cid);

    // 1. Identify 1-call static synthetic forwarding accessors `M -> O` on `cid`.
    let mut forwarders: BTreeMap<MethodId, MethodId> = BTreeMap::new();
    for m in class_ast.methods() {
        if !m.access.is_static()
            || !m.access.is_synthetic()
            || matches!(
                m.kind,
                dexrs_ast::MethodKind::Constructor | dexrs_ast::MethodKind::StaticInit
            )
            || Some(m.id) == invoke_suspend_id
        {
            continue;
        }
        if let Some(ir) = facts.ir(m.id) {
            if let Some(target) = static_forward_target_ir(&ir, program, class_ty, m.id) {
                forwarders.insert(m.id, target);
            }
        }
    }

    // 2. Collect static helper body methods `O` on `cid` (not constructors, not `invokeSuspend`,
    //    and not pure forwarders).
    let mut helpers: BTreeMap<MethodId, MethodAst> = BTreeMap::new();
    for m in class_ast.methods() {
        if !m.access.is_static()
            || matches!(
                m.kind,
                dexrs_ast::MethodKind::Constructor | dexrs_ast::MethodKind::StaticInit
            )
            || Some(m.id) == invoke_suspend_id
            || forwarders.contains_key(&m.id)
            || m.has_no_body()
        {
            continue;
        }
        helpers.insert(m.id, m.clone());
    }
    if helpers.is_empty() {
        return false;
    }

    // 3. Bottom-up fixed point: inline calls to inner helpers inside outer helpers (handles
    //    nested lambdas inside nested lambdas).
    let max_rounds = (helpers.len() + 1).min(8);
    let helper_ids: Vec<MethodId> = helpers.keys().copied().collect();
    for _ in 0..max_rounds {
        let mut round_changed = false;
        let snapshot = helpers.clone();
        for &hid in &helper_ids {
            if fuel.consume(1).is_err() {
                break;
            }
            if let Some(hm) = helpers.get_mut(&hid) {
                if inline_helpers_in_body(
                    &mut hm.body,
                    &snapshot,
                    &forwarders,
                    Some(hid),
                    facts,
                    planned,
                    fuel,
                ) {
                    round_changed = true;
                }
            }
        }
        if !round_changed {
            break;
        }
    }

    let mut changed = false;

    // 4. Inline into `cid`'s own `invokeSuspend` body (and write back updated helpers if needed).
    if let Some(inv_id) = invoke_suspend_id {
        if let Some(c) = unit.class_mut(cid) {
            for mem in &mut c.members {
                if let MemberAst::Method(m) = mem {
                    if m.id == inv_id
                        && !m.has_no_body()
                        && !matches!(m.tier, dexrs_ast::Tier::Listing | dexrs_ast::Tier::Bytecode)
                        && inline_helpers_in_body(
                            &mut m.body,
                            &helpers,
                            &forwarders,
                            None,
                            facts,
                            planned,
                            fuel,
                        )
                    {
                        changed = true;
                    }
                }
            }
        }
    }

    // 5. Inline into any unhidden `d8_lambda` class in `unit` whose methods still call `C.O`/`C.M`
    //    (e.g. when `class lambda` could not fold `S` because `S` had multiple creation sites).
    let d8_lambdas = planned.program.facts().d8_lambdas();
    for c in &mut unit.classes {
        if c.id == cid || c.hidden.is_some() || !d8_lambdas.contains(&c.id) {
            continue;
        }
        for mem in &mut c.members {
            let MemberAst::Method(m) = mem else { continue };
            if m.hidden.is_some()
                || m.has_no_body()
                || matches!(m.tier, dexrs_ast::Tier::Listing | dexrs_ast::Tier::Bytecode)
            {
                continue;
            }
            if inline_helpers_in_body(
                &mut m.body,
                &helpers,
                &forwarders,
                None,
                facts,
                planned,
                fuel,
            ) {
                changed = true;
            }
            if inline_helper_into_method_forwarder(m, &helpers, &forwarders, facts, planned, fuel) {
                changed = true;
            }
        }
    }

    changed
}

/// IR check for a 1-block pure static forwarding accessor `class_ty.self_id(p0..pn) ->
/// class_ty.target(p0..pn)`.
fn static_forward_target_ir(
    ir: &dexrs_ir::MethodIr,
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
    let mut found: Option<(MethodId, Option<dexrs_ir::ValueId>)> = None;
    for &ii in &blk.insts {
        let inst = ir.inst(ii)?;
        match inst.op {
            dexrs_ir::Op::CheckCast { .. } => {}
            dexrs_ir::Op::Invoke {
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
                    .all(|(&a, &p)| super::canon::unwrap_cast(ir, a) == p)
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
        (dexrs_ir::Terminator::Return(None), None) => Some(target),
        (dexrs_ir::Terminator::Return(Some(v)), Some(d))
            if super::canon::unwrap_cast(ir, v) == d =>
        {
            Some(target)
        }
        _ => None,
    }
}

fn resolve_helper_id(
    m: MethodId,
    forwarders: &BTreeMap<MethodId, MethodId>,
    skip: Option<MethodId>,
) -> Option<MethodId> {
    let mut cur = m;
    for _ in 0..4 {
        match forwarders.get(&cur) {
            Some(&next) if next != cur => cur = next,
            _ => break,
        }
    }
    if skip == Some(cur) {
        return None;
    }
    Some(cur)
}

fn is_unit_return_method(m: MethodId, facts: &UnitFacts<'_>, planned: &KotlinPlanned) -> bool {
    let s = facts.symbols();
    let Some(ms) = s.get_method(m) else {
        return false;
    };
    let Some(proto) = s.get_proto(ms.proto) else {
        return false;
    };
    let d = s.type_desc(proto.ret);
    d == "V"
        || d == "Lkotlin/Unit;"
        || planned
            .program
            .runtime()
            .types(RuntimeRole::Unit)
            .contains(&proto.ret)
}

/// Recursively walks `body.stmts` and inlines any `KLambda` whose body is a forwarding call to
/// one of `helpers` (or `forwarders` -> `helpers`).
fn inline_helpers_in_body(
    body: &mut Body,
    helpers: &BTreeMap<MethodId, MethodAst>,
    forwarders: &BTreeMap<MethodId, MethodId>,
    skip_helper: Option<MethodId>,
    facts: &UnitFacts<'_>,
    planned: &KotlinPlanned,
    fuel: &mut Fuel,
) -> bool {
    let mut stmts = std::mem::take(&mut body.stmts);
    let mut changed = false;
    inline_helpers_in_stmts(
        &mut stmts,
        body,
        helpers,
        forwarders,
        skip_helper,
        facts,
        planned,
        fuel,
        &mut changed,
        0,
    );
    body.stmts = stmts;
    changed
}

#[allow(clippy::too_many_arguments)]
fn inline_helpers_in_stmts(
    stmts: &mut [Stmt],
    body: &mut Body,
    helpers: &BTreeMap<MethodId, MethodAst>,
    forwarders: &BTreeMap<MethodId, MethodId>,
    skip_helper: Option<MethodId>,
    facts: &UnitFacts<'_>,
    planned: &KotlinPlanned,
    fuel: &mut Fuel,
    changed: &mut bool,
    depth: usize,
) {
    if depth >= MAX_DEPTH {
        return;
    }
    for s in stmts.iter_mut() {
        visit_stmt_exprs_mut(s, &mut |e| {
            inline_helpers_in_expr(
                e,
                body,
                helpers,
                forwarders,
                skip_helper,
                facts,
                planned,
                fuel,
                changed,
                depth + 1,
            );
        });
        visit_stmt_children_mut(s, &mut |list| {
            inline_helpers_in_stmts(
                list,
                body,
                helpers,
                forwarders,
                skip_helper,
                facts,
                planned,
                fuel,
                changed,
                depth + 1,
            );
        });
    }
}

#[allow(clippy::too_many_arguments)]
fn inline_helpers_in_expr(
    e: &mut Expr,
    body: &mut Body,
    helpers: &BTreeMap<MethodId, MethodAst>,
    forwarders: &BTreeMap<MethodId, MethodId>,
    skip_helper: Option<MethodId>,
    facts: &UnitFacts<'_>,
    planned: &KotlinPlanned,
    fuel: &mut Fuel,
    changed: &mut bool,
    depth: usize,
) {
    if depth >= MAX_DEPTH {
        return;
    }
    for_each_expr_child_mut(e, &mut |child| match child {
        ChildMut::Expr(c) => inline_helpers_in_expr(
            c,
            body,
            helpers,
            forwarders,
            skip_helper,
            facts,
            planned,
            fuel,
            changed,
            depth + 1,
        ),
        ChildMut::Block(b) => {
            inline_helpers_in_stmts(
                &mut b.stmts,
                body,
                helpers,
                forwarders,
                skip_helper,
                facts,
                planned,
                fuel,
                changed,
                depth + 1,
            );
            if let Some(v) = &mut b.value {
                inline_helpers_in_expr(
                    v,
                    body,
                    helpers,
                    forwarders,
                    skip_helper,
                    facts,
                    planned,
                    fuel,
                    changed,
                    depth + 1,
                );
            }
        }
        ChildMut::Stmts(ss) => inline_helpers_in_stmts(
            ss,
            body,
            helpers,
            forwarders,
            skip_helper,
            facts,
            planned,
            fuel,
            changed,
            depth + 1,
        ),
    });

    if let ExprKind::KLambda(kl) = &mut e.kind {
        if fuel.consume(1).is_ok()
            && try_inline_helper_into_klambda(
                kl,
                body,
                helpers,
                forwarders,
                skip_helper,
                facts,
                planned,
            )
        {
            *changed = true;
        }
    }
}

/// The forwarding shape of a lambda body or SAM method body that calls a static helper:
/// `D1; ..; Dk; [return] [casts/box](C.M(a1, .., an)); [return Unit]`, where every `Di` is a
/// `Declare` with an initialiser.
struct HelperForward<'a> {
    /// The static callee (a helper or a forwarder to one).
    callee: MethodId,
    /// The call's argument expressions, as written (not resolved through `Di`).
    args: &'a [Expr],
    /// The `Di`, in order, without the one that holds the call itself (`val r = C.M(..);
    /// return r`). They are re-emitted verbatim before the inlined body.
    prefix: Vec<&'a Stmt>,
    /// Reference casts peeled off the call's value, outermost first.
    casts: Vec<TypeId>,
    /// Whether the call's value is discarded (an expression statement).
    discarded: bool,
    /// Whether a trailing `return Unit` / `return` / `Unit` value follows the call.
    trailing_unit: Option<&'a Expr>,
    saw_unit: bool,
}

/// Matches [`HelperForward`] on `stmts` (plus a block's trailing `value`). Returns `None` for
/// any other statement shape.
fn match_helper_forward<'a>(
    stmts: &'a [Stmt],
    value: Option<&'a Expr>,
    facts: &UnitFacts<'_>,
) -> Option<HelperForward<'a>> {
    let mut prefix: Vec<&'a Stmt> = Vec::new();
    let mut call_expr: Option<(&'a Expr, bool)> = None;
    let mut trailing_unit = None;
    let mut saw_unit = false;
    for s in stmts {
        match s {
            Stmt::Comment(_) => {}
            Stmt::Declare { init: Some(_), .. } if call_expr.is_none() => prefix.push(s),
            Stmt::Expr(e) if call_expr.is_none() => call_expr = Some((e, true)),
            Stmt::Return(Some(e)) => {
                if call_expr.is_none() {
                    call_expr = Some((e, false));
                } else if is_unit_instance(e, facts) && trailing_unit.is_none() && !saw_unit {
                    trailing_unit = Some(e);
                    saw_unit = true;
                } else {
                    return None;
                }
            }
            Stmt::Return(None) if call_expr.is_some() && !saw_unit => saw_unit = true,
            _ => return None,
        }
    }
    if let Some(v) = value {
        if call_expr.is_none() {
            call_expr = Some((v, false));
        } else if is_unit_instance(v, facts) && !saw_unit {
            saw_unit = true;
        } else {
            return None;
        }
    }
    let (mut e, discarded) = call_expr?;
    // `val r = C.M(..); return r`: the call is the last `Declare`, dropped from the prefix.
    if let ExprKind::Local(r) = e.kind {
        let Some(Stmt::Declare {
            local,
            init: Some(init),
        }) = prefix.last().copied()
        else {
            return None;
        };
        if *local != r {
            return None;
        }
        e = init;
        prefix.pop();
    }
    let mut casts = Vec::new();
    for _ in 0..8 {
        match &e.kind {
            ExprKind::Cast { ty, e: inner } => {
                casts.push(ty.class_id()?);
                e = inner;
            }
            ExprKind::Call {
                recv: None,
                target: InvokeTarget::Method(m),
                kind: InvokeKind::Static,
                args,
                ..
            } if !discarded && args.len() == 1 && is_box_value_of(facts.program, *m).is_some() => {
                e = args.first()?;
            }
            ExprKind::Call {
                recv: None,
                target: InvokeTarget::Method(m),
                kind: InvokeKind::Static,
                args,
                ..
            } => {
                return Some(HelperForward {
                    callee: *m,
                    args: args.as_slice(),
                    prefix,
                    casts,
                    discarded,
                    trailing_unit,
                    saw_unit,
                });
            }
            _ => return None,
        }
    }
    None
}

/// Whether `fwd`'s value handling is exact for inlining `helper`'s body in place of the call:
/// a discarded value needs a `void`/`Unit` helper (whose returns the inliner turns into the
/// lambda's `Unit` result), and every peeled cast must be a known supertype of the helper's
/// JVM return type (so the cast could never throw).
fn helper_forward_value_ok(
    fwd: &HelperForward<'_>,
    helper_id: MethodId,
    facts: &UnitFacts<'_>,
    planned: &KotlinPlanned,
) -> bool {
    if fwd.discarded && !is_unit_return_method(helper_id, facts, planned) {
        return false;
    }
    if fwd.casts.is_empty() {
        return true;
    }
    let s = facts.symbols();
    let Some(ret) = s
        .get_method(helper_id)
        .and_then(|ms| s.get_proto(ms.proto))
        .map(|p| p.ret)
    else {
        return false;
    };
    fwd.casts
        .iter()
        .all(|&c| is_known_ref_subtype(facts.program, ret, c))
}

/// Whether `stmts` (a helper body) may write `local`: an assignment, an increment or decrement,
/// or a (re)declaration. Conservative (`true`) when the walk is truncated.
fn helper_writes_local(stmts: &[Stmt], local: LocalId, depth: usize) -> bool {
    fn expr_writes(e: &Expr, local: LocalId, depth: usize) -> bool {
        if depth >= MAX_DEPTH {
            return true;
        }
        let is_target = |t: &Expr| matches!(t.kind, ExprKind::Local(l) if l == local);
        match &e.kind {
            ExprKind::Assign { target, .. } if is_target(target) => return true,
            ExprKind::Unary { op, e: t } if op.is_increment() && is_target(t) => return true,
            _ => {}
        }
        let mut hit = false;
        e.for_each_child(|c| hit |= expr_writes(c, local, depth + 1));
        e.for_each_block(|b| {
            hit |= helper_writes_local(&b.stmts, local, depth + 1)
                || b.value
                    .as_deref()
                    .is_some_and(|v| expr_writes(v, local, depth + 1));
        });
        for list in e.kind.stmt_lists() {
            hit |= helper_writes_local(list, local, depth + 1);
        }
        hit
    }
    if depth >= MAX_DEPTH {
        return true;
    }
    stmts.iter().any(|s| {
        let declares = match s {
            Stmt::Declare { local: l, .. }
            | Stmt::ForEach { var: l, .. }
            | Stmt::ForIn { var: l, .. } => *l == local,
            Stmt::Try { catches, .. } => catches.iter().any(|c| c.param == local),
            _ => false,
        };
        let mut hit = declares;
        s.for_each_expr(|e| hit |= expr_writes(e, local, depth + 1));
        hit || s
            .child_lists()
            .any(|list| helper_writes_local(list, local, depth + 1))
    })
}

/// Whether `e` is a value whose reads have no effect, cannot throw, and give the same value
/// wherever the inlined helper body reads its parameter: a literal, `this`, or a local (the
/// helper body cannot name the caller's locals, so it cannot change them).
fn is_stable_inline_arg(e: &Expr) -> bool {
    matches!(
        e.kind,
        ExprKind::Local(_) | ExprKind::This | ExprKind::Lit(_)
    )
}

/// Binds `helper`'s parameters to the call's `args` for an inline at the call site, keeping
/// the call's semantics: arguments are evaluated once, in order, before the helper body. A
/// stable argument (a local, `this`, a literal) whose parameter the helper never writes is
/// substituted at each use; every other argument is bound to a fresh temporary in argument
/// order (`prefix` receives the `Declare`s). Parameters already in `param_local_map` (mapped
/// to a lambda parameter by the caller) are skipped.
fn bind_helper_args(
    helper: &MethodAst,
    args: &[Expr],
    body: &mut Body,
    param_local_map: &mut BTreeMap<LocalId, LocalId>,
    local_exprs: &mut BTreeMap<LocalId, Expr>,
    skip_locals: &mut BTreeSet<LocalId>,
    prefix: &mut Vec<Stmt>,
) -> Option<()> {
    for (arg, hparam) in args.iter().zip(&helper.params) {
        skip_locals.insert(hparam.local);
        if param_local_map.contains_key(&hparam.local) {
            continue;
        }
        if is_stable_inline_arg(arg) && !helper_writes_local(&helper.body.stmts, hparam.local, 0) {
            local_exprs.insert(hparam.local, arg.clone());
            continue;
        }
        let hdecl = helper.body.local(hparam.local);
        let ty = hdecl.map_or_else(|| arg.ty.clone(), |d| d.ty.clone());
        let mut decl = LocalDecl::var(ty);
        if let Some(hdecl) = hdecl {
            decl.name_hint.clone_from(&hdecl.name_hint);
            decl.kotlin.clone_from(&hdecl.kotlin);
        }
        let tmp = body.add_local(decl)?;
        prefix.push(Stmt::Declare {
            local: tmp,
            init: Some(arg.clone()),
        });
        param_local_map.insert(hparam.local, tmp);
    }
    Some(())
}

/// The lambda parameter `e` converts, when `e` is `p`, `p as T` or an unboxing of `p` (the
/// casts and unboxing `docs/KOTLIN.md` §4.3's Kotlin-lambda row allows between a function
/// type's `Object` signature and the implementation's typed one).
fn klambda_param_conversion(
    mut e: &Expr,
    kl_params: &[LambdaParam],
    facts: &UnitFacts<'_>,
) -> Option<LocalId> {
    for _ in 0..4 {
        match &e.kind {
            ExprKind::Local(l) => return kl_params.iter().any(|p| p.local == *l).then_some(*l),
            ExprKind::Cast { e: inner, .. } => e = inner,
            ExprKind::Call {
                recv: Some(r),
                target: InvokeTarget::Method(m),
                args,
                ..
            } if args.is_empty() && is_unbox_method(facts.program, *m).is_some() => e = r,
            _ => return None,
        }
    }
    None
}

/// If `kl.body` is a forwarding call to a static helper in `helpers`, replaces `kl.body` with
/// the helper's inlined body.
///
/// Exact: the body's `Declare`s before the call are kept, in order; the arguments are bound by
/// [`bind_helper_args`] (each evaluated once, in order). A lambda parameter `p` passed directly
/// as `p`, `p as T` or an unboxing of `p` becomes the helper's parameter (retyped to it) only
/// when the body is nothing but the forwarding call (no `Declare`s), every such parameter is
/// converted at most once, in parameter order, no other argument mentions it, and every
/// argument before it is stable: then the conversions are the ones the lambda's bridge performs
/// on entry (§4.3), in the same order, with nothing observable before them.
fn try_inline_helper_into_klambda(
    kl: &mut KLambda,
    body: &mut Body,
    helpers: &BTreeMap<MethodId, MethodAst>,
    forwarders: &BTreeMap<MethodId, MethodId>,
    skip_helper: Option<MethodId>,
    facts: &UnitFacts<'_>,
    planned: &KotlinPlanned,
) -> bool {
    let (helper_id, args, prefix_decls, saw_unit, mapped) = {
        let Some(fwd) = match_helper_forward(&kl.body.stmts, kl.body.value.as_deref(), facts)
        else {
            return false;
        };
        let Some(hid) = resolve_helper_id(fwd.callee, forwarders, skip_helper) else {
            return false;
        };
        let Some(helper) = helpers.get(&hid) else {
            return false;
        };
        if fwd.args.len() != helper.params.len()
            || !helper_forward_value_ok(&fwd, hid, facts, planned)
        {
            return false;
        }
        // Lambda parameters that become the helper's parameters, as (arg index, lambda local).
        let mut mapped: Vec<(usize, LocalId)> = Vec::new();
        if fwd.prefix.is_empty() {
            let mut last_param_pos: Option<usize> = None;
            for (i, a) in fwd.args.iter().enumerate() {
                if let Some(p) = klambda_param_conversion(a, &kl.params, facts) {
                    let pos = kl.params.iter().position(|lp| lp.local == p);
                    let others_clean = fwd
                        .args
                        .iter()
                        .enumerate()
                        .all(|(j, b)| j == i || !expr_mentions_local(b, p, 0));
                    let earlier_stable = fwd.args.iter().take(i).enumerate().all(|(j, b)| {
                        mapped.iter().any(|&(k, _)| k == j) || is_stable_inline_arg(b)
                    });
                    // A cast must be to the helper parameter's own type: that is the cast
                    // the bridge performs once the lambda parameter is retyped to it.
                    let cast_matches = match &a.kind {
                        ExprKind::Cast { ty, .. } => helper
                            .params
                            .get(i)
                            .and_then(|hp| helper.body.local(hp.local))
                            .is_some_and(|d| d.ty == *ty),
                        _ => true,
                    };
                    if others_clean
                        && cast_matches
                        && earlier_stable
                        && pos.is_some()
                        && last_param_pos.is_none_or(|lp| pos > Some(lp))
                    {
                        last_param_pos = pos;
                        mapped.push((i, p));
                    }
                }
            }
        }
        let prefix: Vec<Stmt> = fwd.prefix.iter().map(|s| (*s).clone()).collect();
        (hid, fwd.args.to_vec(), prefix, fwd.saw_unit, mapped)
    };

    let Some(helper) = helpers.get(&helper_id) else {
        return false;
    };
    let obj_ty = facts.program.object_type();
    let mut skip_locals = BTreeSet::new();
    let mut param_local_map = BTreeMap::new();
    let mut local_exprs = BTreeMap::new();
    let mut retyped_params: Vec<(LocalId, JType, Option<dexrs_ast::KLocal>, Option<NameHint>)> =
        Vec::new();
    for &(i, p_local) in &mapped {
        let Some(hparam) = helper.params.get(i) else {
            return false;
        };
        param_local_map.insert(hparam.local, p_local);
        if let Some(hdecl) = helper.body.local(hparam.local) {
            retyped_params.push((
                p_local,
                hdecl.ty.clone(),
                hdecl.kotlin.clone(),
                hdecl.name_hint.clone(),
            ));
        }
    }
    let mut prefix_stmts = prefix_decls;
    if bind_helper_args(
        helper,
        &args,
        body,
        &mut param_local_map,
        &mut local_exprs,
        &mut skip_locals,
        &mut prefix_stmts,
    )
    .is_none()
    {
        return false;
    }

    let Some(mut local_map) = copy_locals_into(helper, body, &skip_locals) else {
        return false;
    };
    local_map.extend(param_local_map);

    // Refine erased `Object` lambda parameter types to the helper parameter's concrete type.
    for (p_local, hty, hkotlin, hhint) in retyped_params {
        if let Some(pdecl) = body.local_mut(p_local) {
            if pdecl.ty.class_id() == Some(obj_ty) && hty.class_id() != Some(obj_ty) {
                pdecl.ty = hty.clone();
                let kt = hkotlin.map_or_else(
                    || {
                        if hty.is_primitive() {
                            dexrs_ast::KType::not_null(hty)
                        } else {
                            dexrs_ast::KType::platform(hty)
                        }
                    },
                    |k| k.ty,
                );
                pdecl.kotlin = Some(KLocal {
                    null: kt.null(),
                    ty: kt,
                    explicit_type: false,
                });
            }
            if pdecl.name_hint.is_none() && hhint.is_some() {
                pdecl.name_hint = hhint;
            }
        }
    }

    let label_shift = next_label(&body.stmts)
        .max(next_label(&kl.body.stmts))
        .saturating_add(1);
    let subst = InlineSubst {
        locals: local_map,
        local_exprs,
        field_exprs: BTreeMap::new(),
        this_expr: None,
        label_shift,
        _marker: std::marker::PhantomData,
    };
    let mut inlined = helper.body.stmts.clone();
    apply_subst_stmts(&mut inlined, &subst, 0);
    if !prefix_stmts.is_empty() {
        prefix_stmts.extend(inlined);
        inlined = prefix_stmts;
    }

    let returns_unit = saw_unit || is_unit_return_method(helper_id, facts, planned);
    kl.body = stmts_to_kblock(inlined, facts, returns_unit, kl.sam_ctor.is_none());
    true
}

/// If an unhidden `d8_lambda` method `m` forwards directly to a static helper in `helpers`,
/// inlines the helper's body into `m.body` (keeping `m`'s signature untouched). Exact as
/// [`try_inline_helper_into_klambda`]: the `Declare`s before the call are kept in order and the
/// arguments are bound by [`bind_helper_args`].
fn inline_helper_into_method_forwarder(
    m: &mut MethodAst,
    helpers: &BTreeMap<MethodId, MethodAst>,
    forwarders: &BTreeMap<MethodId, MethodId>,
    facts: &UnitFacts<'_>,
    planned: &KotlinPlanned,
    fuel: &mut Fuel,
) -> bool {
    if fuel.consume(1).is_err() {
        return false;
    }
    let (helper_id, args, prefix_decls, trailing_unit_expr) = {
        let Some(fwd) = match_helper_forward(&m.body.stmts, None, facts) else {
            return false;
        };
        let Some(hid) = resolve_helper_id(fwd.callee, forwarders, None) else {
            return false;
        };
        let Some(helper) = helpers.get(&hid) else {
            return false;
        };
        if fwd.args.len() != helper.params.len()
            || !helper_forward_value_ok(&fwd, hid, facts, planned)
        {
            return false;
        }
        let prefix: Vec<Stmt> = fwd.prefix.iter().map(|s| (*s).clone()).collect();
        (hid, fwd.args.to_vec(), prefix, fwd.trailing_unit.cloned())
    };

    let Some(helper) = helpers.get(&helper_id) else {
        return false;
    };
    let mut skip_locals = BTreeSet::new();
    let mut param_local_map = BTreeMap::new();
    let mut local_exprs = BTreeMap::new();
    let mut prefix_stmts = prefix_decls;
    if bind_helper_args(
        helper,
        &args,
        &mut m.body,
        &mut param_local_map,
        &mut local_exprs,
        &mut skip_locals,
        &mut prefix_stmts,
    )
    .is_none()
    {
        return false;
    }

    let Some(mut local_map) = copy_locals_into(helper, &mut m.body, &skip_locals) else {
        return false;
    };
    local_map.extend(param_local_map);

    let label_shift = next_label(&m.body.stmts).saturating_add(1);
    let subst = InlineSubst {
        locals: local_map,
        local_exprs,
        field_exprs: BTreeMap::new(),
        this_expr: None,
        label_shift,
        _marker: std::marker::PhantomData,
    };
    let mut inlined = helper.body.stmts.clone();
    apply_subst_stmts(&mut inlined, &subst, 0);
    if let Some(unit_e) = trailing_unit_expr {
        // The helper returned `void` while the SAM method returns `Object` (`Unit.INSTANCE`);
        // `helper_forward_value_ok` checked the helper is `void`/`Unit` when the value is
        // discarded.
        replace_void_returns_with(&mut inlined, &unit_e, 0);
        if !matches!(inlined.last(), Some(Stmt::Return(_) | Stmt::Throw(_))) {
            inlined.push(Stmt::Return(Some(unit_e)));
        }
    }
    if !prefix_stmts.is_empty() {
        prefix_stmts.extend(inlined);
        inlined = prefix_stmts;
    }
    m.body.stmts = inlined;
    true
}

fn replace_void_returns_with(stmts: &mut [Stmt], val: &Expr, depth: usize) {
    if depth >= MAX_DEPTH {
        return;
    }
    for s in stmts.iter_mut() {
        if matches!(s, Stmt::Return(None)) {
            *s = Stmt::Return(Some(val.clone()));
            continue;
        }
        visit_stmt_children_mut(s, &mut |list| {
            replace_void_returns_with(list, val, depth + 1);
        });
    }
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
            if !captures.iter().all(|c| {
                is_safe_capture(c, &finals)
                    || matches!(c.kind, ExprKind::Lit(_) | ExprKind::Local(_))
            }) {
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
                origin: inv_id.map_or(LambdaOrigin::SuspendClass(cid), LambdaOrigin::Impl),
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
    let mut sl_builder_folds = BuilderFolds::default();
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
                &mut sl_builder_folds,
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
            for _ in 0..sl_builder_folds.unintercepted {
                c.kotlin_log
                    .push(("suspendCoroutineUninterceptedOrReturn", KLog::Rewrite));
            }
            for _ in 0..sl_builder_folds.cancellable {
                c.kotlin_log
                    .push(("suspendCancellableCoroutine", KLog::Rewrite));
            }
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
    out_builder_folds: &mut BuilderFolds,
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
    // Only bind `ctor_capture_order` fields if `captures` matches the DEX constructor arity
    // (when `COMMON`'s `inner classes` already dropped the capture params from `<init>`,
    // `captures` is shorter than the DEX ctor arity and `pre_captured_locals` already holds the
    // captures!). Comparing against DEX ctor arity (rather than `captures.len() - 1`) also
    // preserves captures after a non-trailing `Continuation` parameter (e.g. inline suspend
    // lambdas whose `<init>(Continuation, captures...)` puts `Continuation` first).
    let dex_ctor_arity: Option<usize> = program.get_class_by_id(class).and_then(|def| {
        def.methods
            .iter()
            .find(|m| shape::name(program, m.id) == "<init>" && m.code.is_some())
            .and_then(|m| shape::signature(program, m.id).map(|(ps, _)| ps.len()))
    });
    let bind_ctor_captures = dex_ctor_arity.is_none_or(|arity| captures.len() >= arity);
    if bind_ctor_captures {
        for &(arg_idx, field) in ctor_capture_order {
            let Some(cap_expr) = captures.get(arg_idx) else {
                continue;
            };
            if !is_safe_capture(cap_expr, &finals) {
                let ok_extra = match &cap_expr.kind {
                    ExprKind::Field { obj: None, .. } => true,
                    ExprKind::Field { obj: Some(o), .. } => is_safe_capture(o, &finals),
                    ExprKind::Local(l) => {
                        is_local_immutable_after_new(&enclosing_body.stmts, *l, class_ty)
                    }
                    _ => false,
                };
                if !ok_extra {
                    return None;
                }
            }
            field_exprs.insert(field, cap_expr.clone());
        }
    }

    // 2. Rewrite suspend calls passing `this` (or `this`-aliases) -> `KCall { suspend: true }`,
    //    `this.getContext()` -> `CoroutineContext`, unwrap `Boxing.box*` / inlined `new Box(x)`,
    //    and strip dead `this`-alias declarations/assignments BEFORE copying locals into
    //    `enclosing_body` (so no dead local of type `class_ty` remains to block `fold_at_site`!).
    let mut inv_locals = inv_method.body.locals.clone();
    let mut stmts = case_stmts.to_vec();
    let ir_memo = IrMemo::default();
    let cont_aliases = rewrite_suspend_lambda_stmts(
        &mut stmts,
        &mut inv_locals,
        class_ty,
        facts,
        planned,
        &ir_memo,
        fuel,
    );
    // Fold any `suspendCancellableCoroutine` builder points inside `invokeSuspend` (where `this`
    // is the continuation `K`) before step 5 rewrites the scope receiver to `this`.
    {
        let runtime = planned.program.runtime();
        if runtime.kotlinx_cancellable().is_some() && runtime.probe_coroutine_suspended().is_some()
        {
            let builder_roles = BuilderRoles {
                probe: runtime.probe_coroutine_suspended(),
                intercepted: runtime.intercepted(),
                cci: runtime.kotlinx_cancellable(),
                sc_get_or_throw: runtime.safe_continuation_get_or_throw(),
                facade: program.symbols().lookup_type(INTRINSICS_FACADE),
                runtime,
            };
            let empty_aliases = DeadAliases::default();
            let local_info = collect_builder_local_info(&stmts);
            let sl_folds = rewrite_builders_in_stmts(
                &mut stmts,
                &mut inv_locals,
                inv_method.id,
                class_ty,
                BuilderComp::This,
                &builder_roles,
                None,
                facts,
                &empty_aliases,
                &local_info,
                0,
            );
            out_builder_folds.unintercepted += sl_folds.unintercepted;
            out_builder_folds.cancellable += sl_folds.cancellable;
        }
    }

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
                        } else if ld.kotlin.is_none() && !ld.ty.is_primitive() {
                            let kty = dexrs_ast::KType::platform(ld.ty.clone());
                            ld.kotlin = Some(KLocal {
                                null: kty.null(),
                                ty: kty,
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
    tighten_suspend_body_nullability(
        None,
        &mut stmts,
        &enclosing_body.locals,
        None,
        facts,
        planned,
        fuel,
    );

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
    let ir_memo = IrMemo::default();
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
            let is_suspend = {
                let lift = ir_memo.lift_with(facts, fuel);
                is_suspend_function_with(program, kp, Some(&lift), m.id)
            };
            if !is_suspend {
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
                let local_info = collect_builder_local_info(&m.body.stmts);
                folds = rewrite_builders_in_stmts(
                    &mut m.body.stmts,
                    &mut m.body.locals,
                    m_id,
                    class_ty,
                    BuilderComp::Local(comp_local),
                    &builder_roles,
                    ret_type_arg.as_ref(),
                    facts,
                    &dead,
                    &local_info,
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
            let sc_rewrote = roles.is_some_and(|(sc_ty, get_or_throw, _)| {
                rewrite_suspend_coroutine_in_stmts(
                    &mut m.body.stmts,
                    &mut m.body.locals,
                    m_id,
                    class_ty,
                    comp_local,
                    sc_ty,
                    get_or_throw,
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
            if !is_machine_class
                && stmts_have_builder_probe(&m.body.stmts, comp_local, runtime.probe_refs(), 0)
            {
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
            .and_then(|st| match_safe_cont_decl(st, sc_ty, runtime, comp_local))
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
    runtime: &RuntimeMap,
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
        } if runtime.is_intercepted(*m)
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

/// How the completion `K` is represented in the statements being folded for a builder row.
#[derive(Clone, Copy, Debug)]
enum BuilderComp {
    /// Named suspend function: completion parameter local.
    Local(LocalId),
    /// Suspend lambda `invokeSuspend`: `this`.
    This,
}

fn is_comp_or_cast(e: &Expr, comp: BuilderComp) -> bool {
    match comp {
        BuilderComp::Local(l) => is_local_or_cast(e, l),
        BuilderComp::This => match &e.kind {
            ExprKind::This => true,
            ExprKind::Cast { e: inner, .. } => is_comp_or_cast(inner, comp),
            _ => false,
        },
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
    is_probe_if_stmt_comp(
        stmt,
        r_local,
        BuilderComp::Local(comp_local),
        None,
        probe,
        runtime,
        program,
    )
}

fn is_probe_if_stmt_comp(
    stmt: &Stmt,
    r_local: LocalId,
    comp: BuilderComp,
    s_prime_local: Option<LocalId>,
    probe: Option<MethodId>,
    runtime: &RuntimeMap,
    program: &Program<'_>,
) -> bool {
    if probe.is_none() {
        return false;
    }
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
    let is_sent = |e: &Expr| {
        if let Some(sp) = s_prime_local {
            if is_local_or_cast(e, sp) {
                return true;
            }
        }
        match &e.kind {
            ExprKind::Call {
                target: InvokeTarget::Method(m),
                ..
            } => is_role_method(program, runtime, *m, RuntimeRole::GetCoroutineSuspended),
            ExprKind::Field { obj: None, field } => is_suspended_field(program, runtime, *field),
            _ => false,
        }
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
            } if runtime.is_probe_coroutine_suspended(*m)
                && args.len() == 1
                && args.first().is_some_and(|a| is_comp_or_cast(a, comp))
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
        let mut merged_builder_folds = BuilderFolds::default();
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
            &mut merged_builder_folds,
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
#[derive(Default)]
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

/// Whether `local` is never mutated after (or in any loop containing) the single `new class_ty(..)`
/// expression in `stmts`, making a by-value capture of `local` in a folded suspend lambda
/// semantically identical to snapshotting `local` into the lambda class's `final` field (handles
/// locals assigned once per branch of an earlier `if`/`else` before the lambda is created).
fn is_local_immutable_after_new(stmts: &[Stmt], local: LocalId, class_ty: TypeId) -> bool {
    fn expr_has_new(e: &Expr, class_ty: TypeId, depth: usize) -> bool {
        if depth >= MAX_DEPTH {
            return false;
        }
        if matches!(&e.kind, ExprKind::New { ty, .. } if ty.class_id() == Some(class_ty)) {
            return true;
        }
        let mut hit = false;
        e.for_each_child(|c| {
            hit = hit || expr_has_new(c, class_ty, depth + 1);
        });
        e.for_each_block(|b| {
            hit = hit
                || stmts_have_new(&b.stmts, class_ty, depth + 1)
                || b.value
                    .as_deref()
                    .is_some_and(|v| expr_has_new(v, class_ty, depth + 1));
        });
        hit
    }
    fn stmts_have_new(stmts: &[Stmt], class_ty: TypeId, depth: usize) -> bool {
        if depth >= MAX_DEPTH {
            return false;
        }
        stmts.iter().any(|s| {
            let mut hit = false;
            s.for_each_expr(|e| {
                hit = hit || expr_has_new(e, class_ty, depth + 1);
            });
            hit || s
                .child_lists()
                .into_iter()
                .any(|list| stmts_have_new(list, class_ty, depth + 1))
        })
    }
    fn expr_mutates_local(e: &Expr, local: LocalId, depth: usize) -> bool {
        if depth >= MAX_DEPTH {
            return true;
        }
        match &e.kind {
            ExprKind::Assign { target, value, .. } => {
                matches!(target.kind, ExprKind::Local(l) if l == local)
                    || expr_mutates_local(target, local, depth + 1)
                    || expr_mutates_local(value, local, depth + 1)
            }
            ExprKind::Unary {
                op:
                    dexrs_ast::JUnOp::PreInc
                    | dexrs_ast::JUnOp::PreDec
                    | dexrs_ast::JUnOp::PostInc
                    | dexrs_ast::JUnOp::PostDec,
                e: target,
            } => {
                matches!(target.kind, ExprKind::Local(l) if l == local)
                    || expr_mutates_local(target, local, depth + 1)
            }
            _ => {
                let mut hit = false;
                e.for_each_child(|c| {
                    hit = hit || expr_mutates_local(c, local, depth + 1);
                });
                e.for_each_block(|b| {
                    hit = hit
                        || stmts_mutate_local(&b.stmts, local, depth + 1)
                        || b.value
                            .as_deref()
                            .is_some_and(|v| expr_mutates_local(v, local, depth + 1));
                });
                hit
            }
        }
    }
    fn stmts_mutate_local(stmts: &[Stmt], local: LocalId, depth: usize) -> bool {
        if depth >= MAX_DEPTH {
            return true;
        }
        stmts.iter().any(|s| {
            let mut hit = false;
            s.for_each_expr(|e| {
                hit = hit || expr_mutates_local(e, local, depth + 1);
            });
            hit || s
                .child_lists()
                .into_iter()
                .any(|list| stmts_mutate_local(list, local, depth + 1))
        })
    }
    // Returns `Ok(found)` where `Err(())` means unsafe (in loop, mutated after, or multiple).
    fn check_stmts(
        stmts: &[Stmt],
        local: LocalId,
        class_ty: TypeId,
        in_loop: bool,
        depth: usize,
    ) -> Result<bool, ()> {
        if depth >= MAX_DEPTH {
            return Err(());
        }
        let mut found = false;
        for s in stmts {
            if found {
                if stmts_have_new(std::slice::from_ref(s), class_ty, 0)
                    || stmts_mutate_local(std::slice::from_ref(s), local, 0)
                {
                    return Err(());
                }
                continue;
            }
            if !stmts_have_new(std::slice::from_ref(s), class_ty, 0) {
                continue;
            }
            if in_loop {
                return Err(());
            }
            let here_ok = match s {
                Stmt::While { .. }
                | Stmt::DoWhile { .. }
                | Stmt::For { .. }
                | Stmt::ForEach { .. } => return Err(()),
                Stmt::If { cond, then, else_ } => {
                    if expr_has_new(cond, class_ty, 0) {
                        !expr_mutates_local(cond, local, 0)
                            && !stmts_have_new(then, class_ty, 0)
                            && !stmts_have_new(else_, class_ty, 0)
                            && !stmts_mutate_local(then, local, 0)
                            && !stmts_mutate_local(else_, local, 0)
                    } else {
                        let in_then = check_stmts(then, local, class_ty, false, depth + 1)?;
                        let in_else = check_stmts(else_, local, class_ty, false, depth + 1)?;
                        in_then ^ in_else
                    }
                }
                Stmt::Synchronized { body, .. } => {
                    check_stmts(body, local, class_ty, false, depth + 1)?
                }
                Stmt::Try {
                    body,
                    catches,
                    finally,
                    ..
                } => {
                    let in_body = check_stmts(body, local, class_ty, false, depth + 1)?;
                    if in_body {
                        catches.iter().all(|c| {
                            !stmts_have_new(&c.body, class_ty, 0)
                                && !stmts_mutate_local(&c.body, local, 0)
                        }) && finally.as_ref().is_none_or(|f| {
                            !stmts_have_new(f, class_ty, 0) && !stmts_mutate_local(f, local, 0)
                        })
                    } else {
                        return Err(());
                    }
                }
                _ => {
                    let mut expr_ok = true;
                    s.for_each_expr(|e| {
                        if expr_mutates_local(e, local, 0) {
                            expr_ok = false;
                        }
                    });
                    expr_ok && s.child_lists().next().is_none()
                }
            };
            if !here_ok {
                return Err(());
            }
            found = true;
        }
        Ok(found)
    }
    matches!(check_stmts(stmts, local, class_ty, false, 0), Ok(true))
}

/// Whole-method local read/write summary used when folding builders inside nested blocks.
struct BuilderLocalInfo {
    reads: BTreeMap<LocalId, usize>,
    writes: BTreeMap<LocalId, usize>,
    return_reads: BTreeMap<LocalId, usize>,
}

impl BuilderLocalInfo {
    /// Whether `l` is written exactly once (by `l = s.getResult()`), read exactly twice (once
    /// in the probe test and once in `return l`), so its Kotlin type is the enclosing function's
    /// return type.
    fn is_single_return_local(&self, l: LocalId) -> bool {
        self.writes.get(&l).copied() == Some(1)
            && self.reads.get(&l).copied() == Some(2)
            && self.return_reads.get(&l).copied() == Some(1)
    }
}

/// Counts reads, writes, and direct `return l` reads of every local across `stmts`.
fn collect_builder_local_info(stmts: &[Stmt]) -> BuilderLocalInfo {
    fn walk_expr(e: &Expr, info: &mut BuilderLocalInfo, depth: usize) {
        if depth >= MAX_DEPTH {
            return;
        }
        match &e.kind {
            ExprKind::Local(l) => {
                *info.reads.entry(*l).or_default() += 1;
            }
            ExprKind::Assign {
                target,
                op: None,
                value,
            } if matches!(target.kind, ExprKind::Local(_)) => {
                if let ExprKind::Local(l) = target.kind {
                    *info.writes.entry(l).or_default() += 1;
                }
                walk_expr(value, info, depth + 1);
            }
            _ => {
                e.for_each_child(|c| walk_expr(c, info, depth + 1));
                e.for_each_block(|b| {
                    walk_stmts(&b.stmts, info, depth + 1);
                    if let Some(v) = b.value.as_deref() {
                        walk_expr(v, info, depth + 1);
                    }
                });
            }
        }
    }
    fn walk_stmts(stmts: &[Stmt], info: &mut BuilderLocalInfo, depth: usize) {
        if depth >= MAX_DEPTH {
            return;
        }
        for s in stmts {
            if let Stmt::Declare {
                local,
                init: Some(_),
            } = s
            {
                *info.writes.entry(*local).or_default() += 1;
            }
            if let Stmt::Return(Some(e)) = s {
                if let ExprKind::Local(l) = e.kind {
                    *info.return_reads.entry(l).or_default() += 1;
                }
            }
            s.for_each_expr(|e| walk_expr(e, info, depth + 1));
            for list in s.child_lists() {
                walk_stmts(list, info, depth + 1);
            }
        }
    }
    let mut info = BuilderLocalInfo {
        reads: BTreeMap::new(),
        writes: BTreeMap::new(),
        return_reads: BTreeMap::new(),
    };
    walk_stmts(stmts, &mut info, 0);
    info
}

/// How the result `r` of a builder tail is consumed after `if (r == S') probe(K)`.
#[derive(Clone, Copy, Debug)]
enum BuilderTailUse {
    /// Use (a): followed by `return r` (3 statements replaced by `return builder { .. }`).
    ReturnR,
    /// Use (b): followed by `return Unit` / `return` with `r` unused (2 statements replaced by
    /// `builder { .. }`, leaving the return).
    UnitTail,
    /// Use (c): inside a state machine or suspend lambda with `r` declared here and used later
    /// (2 statements replaced by `val r = builder { .. }`).
    Value(LocalId),
    /// Use (c): inside a state machine or suspend lambda with outer-declared `r` assigned here
    /// and read elsewhere (2 statements replaced by `r = builder { .. }`).
    Assign(LocalId),
    /// Use (c): inside a state machine or suspend lambda with `r` unused after the probe test
    /// (2 statements replaced by `builder { .. }`).
    Ignored,
    /// Single-statement inlined form: `if (s.getResult() == S') probe(K)` (1 statement replaced
    /// by `builder { .. }`, emitted when `r = s.getResult()` had only the probe test as its sole
    /// use after `kir_of` deleted the exit test or Unit tail check).
    InlinedIgnored { is_unit_tail: bool },
}

impl BuilderTailUse {
    fn tail_len(self) -> usize {
        match self {
            Self::ReturnR => 3,
            Self::UnitTail | Self::Value(_) | Self::Assign(_) | Self::Ignored => 2,
            Self::InlinedIgnored { .. } => 1,
        }
    }

    fn wrap(self, call: Expr, locals: &[LocalDecl]) -> Stmt {
        match self {
            Self::ReturnR => Stmt::Return(Some(call)),
            Self::UnitTail | Self::Ignored | Self::InlinedIgnored { .. } => Stmt::Expr(call),
            Self::Value(r_local) => Stmt::Declare {
                local: r_local,
                init: Some(call),
            },
            Self::Assign(r_local) => {
                let ty = locals
                    .get(r_local.index())
                    .map_or_else(|| call.ty.clone(), |d| d.ty.clone());
                Stmt::Expr(Expr::synth(
                    ExprKind::Assign {
                        target: Box::new(Expr::local(r_local, ty.clone())),
                        op: None,
                        value: Box::new(call),
                    },
                    ty,
                ))
            }
        }
    }
}

/// Matches the single-statement inlined CCI probe `if (s.getResult() == S') probe(K)` (or
/// `if (S' == s.getResult()) probe(K)`), returning `(c, s_local)`.
fn match_inlined_cci_probe_if(
    stmt: &Stmt,
    comp: BuilderComp,
    roles: &BuilderRoles<'_>,
    program: &Program<'_>,
) -> Option<(crate::plan::KotlinxCancellable, LocalId)> {
    let c = roles.cci?;
    roles.probe?;
    let Stmt::If { cond, then, else_ } = stmt else {
        return None;
    };
    if !else_.is_empty() {
        return None;
    }
    let ExprKind::Binary {
        op: dexrs_ast::JBinOp::Eq,
        l,
        r,
    } = &cond.kind
    else {
        return None;
    };
    let get_cci_s = |e: &Expr| -> Option<LocalId> {
        let inner = match &e.kind {
            ExprKind::Cast { e: inner, .. } => inner.as_ref(),
            _ => e,
        };
        match &inner.kind {
            ExprKind::Call {
                recv: Some(recv),
                target: InvokeTarget::Method(m),
                args,
                ..
            } if *m == c.get_result && args.is_empty() => match recv.kind {
                ExprKind::Local(l) => Some(l),
                _ => None,
            },
            _ => None,
        }
    };
    let s_local = if is_sentinel_expr(r, roles.runtime, program) {
        get_cci_s(l)?
    } else if is_sentinel_expr(l, roles.runtime, program) {
        get_cci_s(r)?
    } else {
        return None;
    };
    let meaningful: Vec<&Stmt> = then
        .iter()
        .filter(|s| !matches!(s, Stmt::Comment(_)))
        .collect();
    let [Stmt::Expr(e)] = meaningful.as_slice() else {
        return None;
    };
    let probe_ok = matches!(&e.kind, ExprKind::Call {
        recv: None,
        target: InvokeTarget::Method(m),
        args,
        ..
    } if roles.runtime.is_probe_coroutine_suspended(*m)
        && args.len() == 1
        && args.first().is_some_and(|a| is_comp_or_cast(a, comp)));
    probe_ok.then_some((c, s_local))
}

/// Folds the `suspendCoroutineUninterceptedOrReturn` / `suspendCancellableCoroutine` tail
/// (`if (r == S') probe(K)` with `r` declared or assigned by the statement before) for use (a)
/// (`return r`), use (b) (Unit tail), and use (c) (inside a state machine or suspend lambda).
#[allow(clippy::too_many_arguments)]
fn rewrite_builders_in_stmts(
    stmts: &mut Vec<Stmt>,
    locals: &mut Vec<LocalDecl>,
    method_id: MethodId,
    class_ty: TypeId,
    comp: BuilderComp,
    roles: &BuilderRoles<'_>,
    ret_type_arg: Option<&JType>,
    facts: &UnitFacts<'_>,
    aliases: &DeadAliases,
    local_info: &BuilderLocalInfo,
    depth: usize,
) -> BuilderFolds {
    let mut folds = BuilderFolds::default();
    if depth >= MAX_DEPTH {
        return folds;
    }
    let program = facts.program;
    for s in stmts.iter_mut() {
        visit_stmt_children_mut(s, &mut |list| {
            let inner = rewrite_builders_in_stmts(
                list,
                locals,
                method_id,
                class_ty,
                comp,
                roles,
                ret_type_arg,
                facts,
                aliases,
                local_info,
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
    let mut p = 0usize;
    while p < stmts.len() {
        // Single-statement inlined CCI probe: `if (s.getResult() == S') probe(K)`.
        if let Some((c, s_local)) = stmts
            .get(p)
            .and_then(|s| match_inlined_cci_probe_if(s, comp, roles, program))
        {
            let is_unit_tail = matches!(stmts.get(p + 1), Some(Stmt::Return(None)))
                || matches!(
                    stmts.get(p + 1),
                    Some(Stmt::Return(Some(e))) if is_unit_instance(e, facts)
                );
            let site = FoldSite {
                k: p,
                extra_s_prime: 0,
                tail_use: BuilderTailUse::InlinedIgnored { is_unit_tail },
                method_id,
                class_ty,
                comp,
                ret_type_arg,
                dead: &dead,
            };
            if let Some(at) =
                fold_cancellable(stmts, locals, &site, s_local, c, roles, local_info, program)
            {
                folds.cancellable += 1;
                p = at + 1;
                continue;
            }
        }
        if p == 0 {
            p += 1;
            continue;
        }
        // Optional single-use `val s_prime = getCOROUTINE_SUSPENDED()` statement between `r = ...`
        // and `if (r == s_prime) probe(K)` (occurs when split `try` blocks keep `S'` uninlined).
        let (r_idx, s_prime_local, extra_s_prime) = match stmts.get(p - 1) {
            Some(Stmt::Declare {
                local: sp,
                init: Some(sp_init),
            }) if p >= 2
                && is_sentinel_expr(sp_init, runtime, program)
                && local_info.reads.get(sp).copied().unwrap_or(0) == 1 =>
            {
                (p - 2, Some(*sp), 1usize)
            }
            _ => (p - 1, None, 0usize),
        };
        let (r_local, is_assign, r_init) = match stmts.get(r_idx) {
            Some(Stmt::Declare {
                local,
                init: Some(init),
            }) => (*local, false, init),
            Some(Stmt::Expr(e)) => {
                let ExprKind::Assign {
                    target,
                    op: None,
                    value,
                } = &e.kind
                else {
                    p += 1;
                    continue;
                };
                let ExprKind::Local(l) = target.kind else {
                    p += 1;
                    continue;
                };
                (l, true, value.as_ref())
            }
            _ => {
                p += 1;
                continue;
            }
        };
        let probe_ok = stmts.get(p).is_some_and(|s| {
            is_probe_if_stmt_comp(
                s,
                r_local,
                comp,
                s_prime_local,
                roles.probe,
                runtime,
                program,
            )
        });
        if !probe_ok {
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
        let r_used_in_rest = stmts
            .get(p + 1..)
            .is_some_and(|rest| rest.iter().any(|s| stmt_mentions_local(s, r_local, 0)));
        // For an outer-declared `r = getResult()` (e.g. inside a `try` block), `r` may be read
        // after the enclosing block even when `stmts[p + 1..]` is empty. Compare against the
        // whole-method read count (1 read is the probe test at `stmts[p]` itself).
        let r_read_elsewhere = if is_assign {
            r_used_in_rest || local_info.reads.get(&r_local).copied().unwrap_or(0) > 1
        } else {
            r_used_in_rest
        };
        let tail_use = if !is_assign
            && matches!(
                stmts.get(p + 1),
                Some(Stmt::Return(Some(e))) if is_local_or_cast(e, r_local)
            ) {
            BuilderTailUse::ReturnR
        } else if !r_read_elsewhere
            && (matches!(stmts.get(p + 1), Some(Stmt::Return(None)))
                || matches!(
                    stmts.get(p + 1),
                    Some(Stmt::Return(Some(e))) if is_unit_instance(e, facts)
                ))
        {
            BuilderTailUse::UnitTail
        } else if cci_s.is_some() {
            if r_read_elsewhere {
                if is_assign {
                    BuilderTailUse::Assign(r_local)
                } else {
                    BuilderTailUse::Value(r_local)
                }
            } else {
                BuilderTailUse::Ignored
            }
        } else {
            p += 1;
            continue;
        };
        let k = r_idx; // the `r` declaration or assignment
        let site = FoldSite {
            k,
            extra_s_prime,
            tail_use,
            method_id,
            class_ty,
            comp,
            ret_type_arg,
            dead: &dead,
        };
        if let Some((c, s_local)) = cci_s {
            if let Some(at) =
                fold_cancellable(stmts, locals, &site, s_local, c, roles, local_info, program)
            {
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

/// A builder tail being folded: the `r` declaration/assignment at `stmts[k]` (then an optional
/// `S'` declaration, then the probe-if, and for `ReturnR` the `return r`).
struct FoldSite<'s> {
    k: usize,
    extra_s_prime: usize,
    tail_use: BuilderTailUse,
    method_id: MethodId,
    class_ty: TypeId,
    comp: BuilderComp,
    ret_type_arg: Option<&'s JType>,
    /// The dead debug aliases of the completion the fold may drop.
    dead: &'s BTreeSet<LocalId>,
}

impl FoldSite<'_> {
    fn total_tail_len(&self) -> usize {
        self.tail_use.tail_len() + self.extra_s_prime
    }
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
    if tail.len() < site.total_tail_len()
        || tail
            .iter()
            .any(|s| site.dead.iter().any(|&a| stmt_mentions_local(s, a, 0)))
    {
        return None;
    }
    let mut pre: Vec<Stmt> = stmts.get(..site.k)?.to_vec();
    let mut hint = None;
    if let BuilderComp::Local(comp_local) = site.comp {
        strip_dead_completion_aliases(&mut pre, comp_local, locals, site.dead, &mut hint, 0);
    }
    Some((pre, hint))
}

/// Folds a `suspendCoroutineUninterceptedOrReturn` tail; the index of the folded statement it
/// leaves, or `None` (nothing changed) when the AST does not have the row's form.
fn fold_unintercepted(
    stmts: &mut Vec<Stmt>,
    locals: &mut Vec<LocalDecl>,
    site: &FoldSite<'_>,
    roles: &BuilderRoles<'_>,
    program: &Program<'_>,
) -> Option<usize> {
    let BuilderComp::Local(comp_local) = site.comp else {
        return None;
    };
    let runtime = roles.runtime;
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
    pre.push(site.tail_use.wrap(call, locals));
    stmts.splice(..site.k + site.total_tail_len(), pre);
    Some(at)
}

/// Folds a `suspendCancellableCoroutine` tail whose `r` is `s_local.getResult()`; the index
/// of the folded statement it leaves, or `None` (nothing changed) when the AST does not have
/// the row's form.
#[allow(clippy::too_many_arguments)]
fn fold_cancellable(
    stmts: &mut Vec<Stmt>,
    locals: &mut [LocalDecl],
    site: &FoldSite<'_>,
    s_local: LocalId,
    c: crate::plan::KotlinxCancellable,
    roles: &BuilderRoles<'_>,
    local_info: &BuilderLocalInfo,
    program: &Program<'_>,
) -> Option<usize> {
    roles.intercepted?;
    let comp = site.comp;
    let is_icpt_call = |e: &Expr| {
        matches!(&e.kind, ExprKind::Call {
            recv: None,
            target: InvokeTarget::Method(m),
            args: ia,
            ..
        } if roles.runtime.is_intercepted(*m) && ia.len() == 1 && ia.first().is_some_and(|x| is_comp_or_cast(x, comp)))
    };
    // `CancellableContinuationImpl s = new CancellableContinuationImpl(intercepted(K), 1);`
    // (or `s = new CCI(...)`, with `intercepted(K)` either inline or in the preceding `Declare`).
    let match_cci_new = |st: &Stmt| -> Option<Option<LocalId>> {
        let init = match st {
            Stmt::Declare {
                local,
                init: Some(init),
            } if *local == s_local => init,
            Stmt::Expr(e) => match &e.kind {
                ExprKind::Assign {
                    target,
                    op: None,
                    value,
                } if matches!(target.kind, ExprKind::Local(l) if l == s_local) => value.as_ref(),
                _ => return None,
            },
            _ => return None,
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
        if ty.class_id() != Some(c.impl_ty) {
            return None;
        }
        let [a0, a1] = args.as_slice() else {
            return None;
        };
        if !matches!(a1.kind, ExprKind::Lit(Literal::Int(1))) {
            return None;
        }
        if is_icpt_call(a0) {
            Some(None)
        } else if let ExprKind::Local(icpt_l) = a0.kind {
            Some(Some(icpt_l))
        } else {
            None
        }
    };
    // Checked on a copy with the dead debug aliases of K dropped everywhere before the tail
    // (d8 re-assigns them in catch blocks, `.restart local`).
    let (mut pre, _) = builder_prefix(stmts, locals, site)?;
    let (prefix_start, i) = pre.iter().enumerate().find_map(|(idx, st)| {
        let opt_icpt = match_cci_new(st)?;
        match opt_icpt {
            None => Some((idx, idx)),
            Some(icpt_l) => {
                let prev_idx = idx.checked_sub(1)?;
                let ok = matches!(pre.get(prev_idx), Some(Stmt::Declare { local, init: Some(init) }) if *local == icpt_l && is_icpt_call(init));
                ok.then_some((prev_idx, idx))
            }
        }
    })?;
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
    pre.truncate(prefix_start);
    // The body sees only `s`: no non-local exit, `s` never reassigned, K never mentioned.
    if body.iter().any(|s| {
        stmt_has_non_local_exit(s)
            || stmt_reassigns_local(s, s_local)
            || matches!(comp, BuilderComp::Local(cl) if stmt_mentions_local(s, cl, 0))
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
    // In a machine-less function, K is not mentioned before the prefix.
    if matches!(
        site.tail_use,
        BuilderTailUse::ReturnR
            | BuilderTailUse::UnitTail
            | BuilderTailUse::InlinedIgnored { is_unit_tail: true }
    ) && matches!(comp, BuilderComp::Local(cl) if pre.iter().any(|s| stmt_mentions_local(s, cl, 0)))
    {
        return None;
    }
    if !replace_builder_sentinels(&mut body, None, roles.facade, roles.runtime, program) {
        return None;
    }
    // Retype `s` to `CancellableContinuation` (the lambda parameter).
    if let Some(ld) = locals.get_mut(s_local.index()) {
        ld.ty = JType::class(c.iface);
        ld.role = LocalRole::Var;
        let kt = dexrs_ast::KType::platform(JType::class(c.iface));
        ld.kotlin = Some(KLocal {
            null: kt.null(),
            ty: kt,
            explicit_type: false,
        });
        if ld.name_hint.is_none() {
            ld.name_hint = Some(NameHint::Proposed("cont".into()));
        }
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
    let call_type_arg: Option<JType> = match site.tail_use {
        BuilderTailUse::ReturnR => site.ret_type_arg.cloned(),
        BuilderTailUse::UnitTail
        | BuilderTailUse::Ignored
        | BuilderTailUse::InlinedIgnored { .. } => Some(JType::Prim(Prim::Void)),
        BuilderTailUse::Value(rl) | BuilderTailUse::Assign(rl) => {
            if let Some(ret_ty) = site
                .ret_type_arg
                .filter(|_| local_info.is_single_return_local(rl))
            {
                if let Some(ld) = locals.get_mut(rl.index()) {
                    if ld.ty == JType::class(program.object_type()) {
                        ld.ty = ret_ty.clone();
                        ld.kotlin = None;
                    }
                }
                Some(ret_ty.clone())
            } else {
                locals
                    .get(rl.index())
                    .map(|d| d.ty.clone())
                    .or_else(|| Some(JType::class(program.object_type())))
            }
        }
    };
    let call = builder_call(
        "kotlinx.coroutines.suspendCancellableCoroutine",
        s_local,
        body,
        None,
        site.method_id,
        site.class_ty,
        call_type_arg.as_ref(),
        program,
    );
    let at = pre.len();
    pre.push(site.tail_use.wrap(call, locals));
    stmts.splice(..site.k + site.total_tail_len(), pre);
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
    probe: &[MethodId],
    depth: usize,
) -> bool {
    if probe.is_empty() || depth >= MAX_DEPTH {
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
                } if probe.contains(m) && args.len() == 1 && args.first().is_some_and(|a| is_local_or_cast(a, comp_local)))));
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

#[cfg(test)]
#[path = "k4f_tests.rs"]
mod k4f_tests;
