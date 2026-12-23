//! Kotlin AST re-lowering and verification (`docs/VERIFY.md` §2.2, §5.2, §6).
//!
//! Lowers Kotlin units via the shared [`SsaBuilder`] and [`MethodLowerer`], handles every
//! [`KotlinHide`] hidden-member category (§5.2), applies original-side coroutine (§6.1) and
//! Compose elision (§6.3) checks and canonicalisations, trims R8-removed parameter null checks
//! (§3.10 D6(a), `param_check_added`), and compares canonical IRs with [`crate::sim::compare`].

pub(crate) mod canon_orig;
pub(crate) mod expr;
pub(crate) mod stmt;

use std::collections::{BTreeMap, BTreeSet, HashMap};

use dexrs_ast::{
    ClassAst, DefaultCall, Expr, ExprKind, HideKind, JType, KArg, KFlags, KInit, KNew,
    KotlinClassDecl, KotlinHide, LambdaBody, Literal, MemberAst, MemberKey, MethodAst, MethodKind,
    PropertyAst, Stmt, Tier,
};
use dexrs_ir::{
    BinOp, BlockId, Cond, ConstValue, ElemKind, FieldTarget, Fuel, InvokeKind, InvokeTarget,
    MethodIr, NumKind, Op, Terminator, TypeHint,
};
use dexrs_kotlin::{Inversion, KotlinProgram};
use dexrs_model::{ClassId, CodeUnit, FieldId, MethodId, Prim, Program, Subtype, TypeId};

use crate::canon::{
    self, CanonBlock, CanonBlockId, CanonCatch, CanonConst, CanonCtx, CanonField, CanonInst,
    CanonInvokeKind, CanonIr, CanonMethod, CanonOp, CanonOperand, CanonPred, CanonProv, CanonTerm,
    CanonValueId, FxBuildHasher,
};
use crate::java::expr::{lower_expr_to_type, lower_expr_to_type_id};
use crate::java::lower::{self, MethodLowerer};
use crate::java::{
    JavaUnitCx, PendingLambda, erase_jtype, field_elem_kind, ssa_to_unverified, type_hint_of_jtype,
    type_hint_of_type_id,
};
use crate::ssa::{DraftOp, DraftVal, LoweredMethod, SsaBuilder};
use crate::{Checked, MethodVerdict, UnitVerdicts, Unverified, Verdict, VerifyInput};

/// Extra Kotlin metadata supplied to [`crate::verify_unit`] for Kotlin units.
#[derive(Clone, Copy)]
pub struct KotlinVerifyInput<'a> {
    /// The Kotlin program plan (runtime map, metadata index, pass facts).
    pub program: &'a KotlinProgram,
    /// Coroutine inversions produced by `kir_of` for methods in this unit.
    pub inversions: &'a BTreeMap<MethodId, Inversion>,
    /// Optional additional references introduced by an `IrStage` (e.g. `string-decrypt`), so
    /// xref-indexed verifier checks inspect stage-added callers/readers without scanning the whole
    /// program.
    pub stage_added_refs: Option<&'a dexrs_idioms::DeclRefs>,
}

/// Verifies a Kotlin unit (`docs/VERIFY.md` §2.2, §5.2, §6).
pub(crate) fn verify_kotlin_unit(
    input: &VerifyInput<'_>,
    seen: BTreeMap<MethodId, Checked>,
    printed: &BTreeSet<ClassId>,
) -> UnitVerdicts {
    let Some(k_in) = input.kotlin else {
        let methods = seen
            .into_iter()
            .map(|(method, checked)| MethodVerdict {
                method,
                checked,
                verdict: Verdict::Unverified(Unverified::NoLowering(crate::NOT_BUILT.into())),
                passes: input.passes.get(&method).cloned().unwrap_or_default(),
            })
            .collect();
        return UnitVerdicts {
            kotlin: true,
            methods,
            param_check_added: 0,
        };
    };

    let kp = k_in.program;
    // 0. Pre-normalise only those methods / `KotlinClassDecl`s that contain an `ExprKind::New` or
    //    `Stmt::CtorCall` with omitted trailing default constructor arguments (so R8-renamed
    //    `DefaultConstructorMarker` types and `Stmt::CtorCall` `$default` delegations are lowered
    //    to the exact `$default` constructor stub without mutating `input.unit`).
    let mut patched_methods: BTreeMap<MethodId, MethodAst> = BTreeMap::new();
    let mut patched_kotlin: BTreeMap<ClassId, KotlinClassDecl> = BTreeMap::new();
    for class in &input.unit.classes {
        if !printed.contains(&class.id) {
            continue;
        }
        if let Some(kc) = class.kotlin.as_deref() {
            if kc_needs_default_ctor_norm(input.program, kp, kc) {
                let mut kc_clone = kc.clone();
                normalise_default_ctors_in_kc(input.program, kp, &mut kc_clone);
                patched_kotlin.insert(class.id, kc_clone);
            }
        }
        for member in &class.members {
            let MemberAst::Method(m) = member else {
                continue;
            };
            if m.hidden.is_some() || m.tier > Tier::Statement || !seen.contains_key(&m.id) {
                continue;
            }
            if stmts_need_default_ctor_norm(input.program, kp, &m.body.stmts, 0) {
                let mut m_clone = m.clone();
                normalise_default_ctors_in_stmts(input.program, kp, &mut m_clone.body.stmts, 0);
                patched_methods.insert(m.id, m_clone);
            }
        }
    }

    let mut unit_fuel = Fuel::new(input.budget.saturating_mul(4).max(1_000_000));
    let cx = JavaUnitCx::new_with_kotlin(
        input.program,
        input.unit,
        input.reference,
        input.aliases,
        Some(kp),
        Some(k_in.inversions),
        &mut unit_fuel,
    );

    let mut lowered_methods: BTreeMap<MethodId, (Result<LoweredMethod, Unverified>, Fuel)> =
        BTreeMap::new();
    let mut absorbed_accepted: BTreeSet<MethodId> = BTreeSet::new();
    let mut canonical_accepted: BTreeSet<MethodId> = BTreeSet::new();
    let mut lambda_tasks: Vec<PendingLambda<'_>> = Vec::new();

    // 1. Lower every printed tier-1/2 method, plus custom property getters/setters and primary ctors.
    for class in &input.unit.classes {
        let class_printed = printed.contains(&class.id);
        if !class_printed {
            continue;
        }
        // Lower primary constructor & property accessors stored in `class.kotlin`.
        let kc_opt = patched_kotlin.get(&class.id).or(class.kotlin.as_deref());
        if let Some(kc) = kc_opt {
            if let Some(primary) = &kc.primary {
                if let std::collections::btree_map::Entry::Vacant(e) =
                    lowered_methods.entry(primary.ctor)
                {
                    if let Some((_, m)) = cx.method_by_id.get(&primary.ctor) {
                        let m_ref = patched_methods.get(&m.id).unwrap_or(m);
                        let mut fuel = Fuel::new(input.budget);
                        let res = lower_primary_ctor(
                            &cx,
                            kp,
                            class,
                            kc,
                            primary,
                            m_ref,
                            &mut lambda_tasks,
                            &mut fuel,
                        );
                        e.insert((res, fuel));
                    }
                }
            }
            for prop in &kc.properties {
                if let Some(gid) = prop.getter {
                    if let std::collections::btree_map::Entry::Vacant(e) =
                        lowered_methods.entry(gid)
                    {
                        if let Some((_, m)) = cx.method_by_id.get(&gid) {
                            let mut fuel = Fuel::new(input.budget);
                            let res = lower_property_getter(
                                &cx,
                                kp,
                                class,
                                kc,
                                prop,
                                m,
                                &mut lambda_tasks,
                                &mut fuel,
                            );
                            e.insert((res, fuel));
                        }
                    }
                }
                if let Some(sid) = prop.setter {
                    if let std::collections::btree_map::Entry::Vacant(e) =
                        lowered_methods.entry(sid)
                    {
                        if let Some((_, m)) = cx.method_by_id.get(&sid) {
                            let mut fuel = Fuel::new(input.budget);
                            let res = lower_property_setter(
                                &cx,
                                kp,
                                class,
                                kc,
                                prop,
                                m,
                                &mut lambda_tasks,
                                &mut fuel,
                            );
                            e.insert((res, fuel));
                        }
                    }
                }
            }
        }

        for member in &class.members {
            let MemberAst::Method(m) = member else {
                continue;
            };
            if m.hidden.is_some() || m.tier > Tier::Statement || !seen.contains_key(&m.id) {
                continue;
            }
            if lowered_methods.contains_key(&m.id) {
                continue;
            }
            let m_ref = patched_methods.get(&m.id).unwrap_or(m);
            let mut fuel = Fuel::new(input.budget);
            let res = lower_kotlin_method(&cx, kp, class, m_ref, &mut lambda_tasks, &mut fuel);
            lowered_methods.insert(m.id, (res, fuel));
        }
    }

    // 2. Lower any queued lambda bodies.
    let mut idx = 0;
    while let Some(task) = lambda_tasks.get(idx).cloned() {
        idx += 1;
        if lowered_methods.contains_key(&task.impl_method) {
            continue;
        }
        let mut fuel = Fuel::new(input.budget);
        let res = lower::lower_lambda_impl(&cx, &task, &mut lambda_tasks, &mut fuel);
        lowered_methods.insert(task.impl_method, (res, fuel));
    }

    // 3. Process hidden members (§5.2).
    for class in &input.unit.classes {
        let class_printed = printed.contains(&class.id);
        for member in &class.members {
            let MemberAst::Method(m) = member else {
                continue;
            };
            if !seen.contains_key(&m.id) || lowered_methods.contains_key(&m.id) {
                continue;
            }
            let why = m.hidden.as_ref().map(|h| &h.why).or_else(|| {
                (!class_printed)
                    .then(|| class.hidden.as_ref().map(|h| &h.why))
                    .flatten()
            });
            let absorbed_flag = m.hidden.as_ref().is_some_and(|h| h.absorbed_by.is_some())
                || (!class_printed
                    && class
                        .hidden
                        .as_ref()
                        .is_some_and(|h| h.absorbed_by.is_some()));

            match why {
                Some(HideKind::Kotlin(KotlinHide::ComposeRestart)) => {
                    if canon_orig::verify_compose_restart(input.unit, class.id, m.id) {
                        canonical_accepted.insert(m.id);
                    }
                }
                Some(HideKind::Kotlin(KotlinHide::ComposeSingletons)) => {
                    if canon_orig::verify_compose_singletons(kp, class.id) {
                        canonical_accepted.insert(m.id);
                    }
                }
                Some(HideKind::Kotlin(
                    KotlinHide::LambdaClass
                    | KotlinHide::WhenMapping
                    | KotlinHide::Continuation { .. }
                    | KotlinHide::MarkerAccessor { .. }
                    | KotlinHide::ForInline
                    | KotlinHide::Annotations(_)
                    | KotlinHide::Delegate(_),
                )) => {
                    absorbed_accepted.insert(m.id);
                }
                Some(HideKind::Kotlin(KotlinHide::DefaultStub { target })) => {
                    let mut fuel = Fuel::new(input.budget);
                    let kc_opt = patched_kotlin.get(&class.id).or(class.kotlin.as_deref());
                    let res = lower_default_stub(
                        &cx,
                        class,
                        kc_opt,
                        m,
                        *target,
                        &mut lambda_tasks,
                        &mut fuel,
                    );
                    lowered_methods.insert(m.id, (res, fuel));
                }
                Some(HideKind::Kotlin(KotlinHide::JvmStaticProxy)) => {
                    let mut fuel = Fuel::new(input.budget);
                    let res = lower_jvm_static_proxy(&cx, class, m, &mut fuel);
                    lowered_methods.insert(m.id, (res, fuel));
                }
                Some(HideKind::Kotlin(KotlinHide::Accessor(pid))) => {
                    if absorbed_flag {
                        absorbed_accepted.insert(m.id);
                    } else if let Some((kc, prop)) = patched_kotlin
                        .get(&pid.class)
                        .or_else(|| {
                            cx.class_by_id
                                .get(&pid.class)
                                .and_then(|c| c.kotlin.as_deref())
                        })
                        .and_then(|kc| kc.properties.get(pid.index as usize).map(|p| (kc, p)))
                    {
                        let mut fuel = Fuel::new(input.budget);
                        let res = if prop.getter == Some(m.id) {
                            lower_property_getter(
                                &cx,
                                kp,
                                class,
                                kc,
                                prop,
                                m,
                                &mut lambda_tasks,
                                &mut fuel,
                            )
                        } else if prop.setter == Some(m.id) {
                            lower_property_setter(
                                &cx,
                                kp,
                                class,
                                kc,
                                prop,
                                m,
                                &mut lambda_tasks,
                                &mut fuel,
                            )
                        } else {
                            Err(Unverified::NoLowering("hidden: kotlin accessor".into()))
                        };
                        lowered_methods.insert(m.id, (res, fuel));
                    }
                }
                Some(
                    HideKind::Kotlin(_)
                    | HideKind::Accessor
                    | HideKind::AccessConstructor
                    | HideKind::Lambda,
                ) if absorbed_flag => {
                    absorbed_accepted.insert(m.id);
                }
                Some(other) => {
                    let mut fuel = Fuel::new(input.budget);
                    let res = crate::java::lower_regenerated_public(
                        &cx,
                        class,
                        m,
                        other,
                        &mut lambda_tasks,
                        &mut fuel,
                    );
                    lowered_methods.insert(m.id, (res, fuel));
                }
                None => {}
            }
        }
    }

    // 4. Compare every checked method against its reference IR (§3, §4, §6).
    let unit_cache = canon::UnitCanonCache::default();
    let mut total_param_check_added = 0u64;
    let methods = seen
        .into_iter()
        .map(|(method, checked)| {
            let (verdict, added) = verify_kotlin_method(
                input,
                kp,
                k_in.inversions,
                &cx,
                &unit_cache,
                &lowered_methods,
                &absorbed_accepted,
                &canonical_accepted,
                method,
                checked,
            );
            total_param_check_added = total_param_check_added.saturating_add(added);
            MethodVerdict {
                method,
                checked,
                verdict,
                passes: input.passes.get(&method).cloned().unwrap_or_default(),
            }
        })
        .collect();

    UnitVerdicts {
        kotlin: true,
        methods,
        param_check_added: total_param_check_added,
    }
}

#[allow(clippy::too_many_arguments)]
fn verify_kotlin_method(
    input: &VerifyInput<'_>,
    kp: &KotlinProgram,
    inversions: &BTreeMap<MethodId, Inversion>,
    cx: &JavaUnitCx<'_>,
    unit_cache: &canon::UnitCanonCache,
    lowered: &BTreeMap<MethodId, (Result<LoweredMethod, Unverified>, Fuel)>,
    absorbed_accepted: &BTreeSet<MethodId>,
    canonical_accepted: &BTreeSet<MethodId>,
    method: MethodId,
    checked: Checked,
) -> (Verdict, u64) {
    if canonical_accepted.contains(&method) {
        return (Verdict::AcceptedCanonical, 0);
    }
    if checked == Checked::Absorbed && absorbed_accepted.contains(&method) {
        return (Verdict::Accepted, 0);
    }
    let Some((low_res, remaining_fuel)) = lowered.get(&method) else {
        return (
            Verdict::Unverified(Unverified::NoLowering("missing lowered kotlin body".into())),
            0,
        );
    };
    let low = match low_res {
        Ok(l) => l,
        Err(u) => return (Verdict::Unverified(u.clone()), 0),
    };
    let Some(mut ref_ir) = (input.reference)(method) else {
        return (
            Verdict::Unverified(Unverified::NoLowering("missing reference IR".into())),
            0,
        );
    };

    let calling_class = input
        .program
        .symbols()
        .get_method(method)
        .map(|ms| ms.class);
    let is_instance_method = input
        .program
        .method_def(method)
        .and_then(|(c, i)| c.methods.get(i))
        .is_some_and(|d| !d.access.is_static());
    let is_clinit = input
        .program
        .symbols()
        .get_method(method)
        .and_then(|ms| input.program.symbols().get_string(ms.name))
        == Some("<clinit>");
    let mut fuel = Fuel::new(remaining_fuel.remaining());

    let mut used_canonical = false;

    // Open/interface `suspend` function whose body was inlined from its static `$suspendImpl`
    // (or R8-renamed equivalent) helper: verify that `method`'s original IR is strictly a pure
    // 1-call forwarding stub `return impl(this, params..., cont)` and verify against `impl`'s IR
    // (and `impl`'s coroutine `Inversion`, if any).
    let mut inv_method = method;
    if let Some((cls, _)) = cx.method_by_id.get(&method) {
        if let Some(impl_id) = absorbed_suspend_impl(cls, method, &ref_ir) {
            let Some(impl_ir) = (input.reference)(impl_id) else {
                return (
                    Verdict::Unverified(Unverified::NoLowering(
                        "missing reference IR for $suspendImpl".into(),
                    )),
                    0,
                );
            };
            ref_ir = impl_ir;
            inv_method = impl_id;
            used_canonical = true;
        }
    }

    // §6.1: Original-side coroutine canonicalisation & independent checks (1..3).
    if let Some(inv) = inversions.get(&inv_method) {
        let is_sl = inv_method == method
            && cx.method_by_id.get(&method).is_some_and(|(cls, m)| {
                canon_orig::is_suspend_lambda_method(input.program, kp, cls.ty, m)
            });
        let stage_added_refs = input.kotlin.as_ref().and_then(|k| k.stage_added_refs);
        match canon_orig::apply_coroutine_orig(
            input.program,
            kp,
            Some(input.unit),
            stage_added_refs,
            input.reference,
            &ref_ir,
            inv,
            is_sl,
            &mut fuel,
        ) {
            canon_orig::OrigOutcome::Ok(pruned) => {
                ref_ir = *pruned;
                used_canonical = true;
            }
            canon_orig::OrigOutcome::Rejected(rej) => return (Verdict::Rejected(rej), 0),
            canon_orig::OrigOutcome::Budget => return (Verdict::Unverified(Unverified::Budget), 0),
        }
    }

    // §6.3: Original-side Compose elision canonicalisation & independent checks.
    if let Some((_, ma)) = cx.method_by_id.get(&method) {
        if let Some(elision) = &ma.compose {
            let stage_added_refs = input.kotlin.as_ref().and_then(|k| k.stage_added_refs);
            match canon_orig::apply_compose_orig(
                input.program,
                kp,
                input.unit,
                stage_added_refs,
                ma,
                input.reference,
                &ref_ir,
                elision,
                &mut fuel,
            ) {
                canon_orig::OrigOutcome::Ok(pruned) => {
                    ref_ir = *pruned;
                    used_canonical = true;
                }
                canon_orig::OrigOutcome::Rejected(rej) => return (Verdict::Rejected(rej), 0),
                canon_orig::OrigOutcome::Budget => {
                    return (Verdict::Unverified(Unverified::Budget), 0);
                }
            }
        }
    }

    let low_ctx = CanonCtx {
        program: input.program,
        calling_class,
        is_instance_method,
        is_clinit,
        reference: input.reference,
        value_types: Some(&low.value_types),
        inst_provs: Some(&low.inst_provs),
        term_provs: Some(&low.term_provs),
        kotlin: Some(kp),
        unit_cache: Some(unit_cache),
    };
    let mut canon_l = match canon::canonicalise(&low.ir, &low_ctx, &mut fuel) {
        Ok(c) => c,
        Err(canon::CanonError::Budget) => return (Verdict::Unverified(Unverified::Budget), 0),
        Err(canon::CanonError::InvalidIr(msg)) => {
            return (Verdict::Unverified(Unverified::NoLowering(msg.into())), 0);
        }
    };

    let ref_ctx = CanonCtx {
        program: input.program,
        calling_class,
        is_instance_method,
        is_clinit,
        reference: input.reference,
        value_types: None,
        inst_provs: None,
        term_provs: None,
        kotlin: Some(kp),
        unit_cache: Some(unit_cache),
    };
    let mut canon_r = match canon::canonicalise(&ref_ir, &ref_ctx, &mut fuel) {
        Ok(c) => c,
        Err(canon::CanonError::Budget) => return (Verdict::Unverified(Unverified::Budget), 0),
        Err(canon::CanonError::InvalidIr(msg)) => {
            return (Verdict::Unverified(Unverified::NoLowering(msg.into())), 0);
        }
    };

    // Dominator-based exact redundant `CheckCast` elimination on both sides: a `CheckCast(x, T)`
    // dominated by an `InstanceOf(x, S)` true-edge or a prior `CheckCast(x, S)` (with `S <= T`)
    // on the same SSA value `x` cannot throw and is an identity.
    if eliminate_dominated_checks(&mut canon_l, input.program, false, &mut fuel).is_none()
        || eliminate_dominated_checks(&mut canon_r, input.program, false, &mut fuel).is_none()
    {
        return (Verdict::Unverified(Unverified::Budget), 0);
    }

    // Eliminate dead (unused) `Unit.INSTANCE` singleton reads (dropped by `ImplicitUnitPass`, e.g.
    // at the end of a `synchronized` block returning `Unit`) and contract resulting empty `Goto`
    // pass-through blocks on both sides.
    if eliminate_dead_unit_reads(&mut canon_l, input.program, kp, &mut fuel).is_none()
        || eliminate_dead_unit_reads(&mut canon_r, input.program, kp, &mut fuel).is_none()
    {
        return (Verdict::Unverified(Unverified::Budget), 0);
    }

    // §3.10 D6(a): strip R8-removed synthetic parameter null checks on lowered entry (both before
    // `super()` and immediately after a leading strict `super(..)` call in constructors).
    let synthetic_checked_params = collect_synthetic_param_checks(low, input.program, kp);
    let added = strip_added_param_checks_kotlin(
        &mut canon_l,
        &canon_r,
        input.program,
        calling_class,
        Some(&synthetic_checked_params),
    );

    // Null checks an earlier test or use of the same value makes redundant, then the blocks the
    // steps above left empty, on both sides.
    for (c, ctx) in [(&mut canon_l, &low_ctx), (&mut canon_r, &ref_ctx)] {
        if eliminate_dominated_checks(c, input.program, true, &mut fuel).is_none()
            || canon::settle_cfg(c, ctx, &mut fuel).is_none()
        {
            return (Verdict::Unverified(Unverified::Budget), 0);
        }
    }

    // For regenerated `$default` stubs on R8-obfuscated non-final methods, kotlinc's
    // `"Super calls with default arguments not supported in this target, function: <name>"`
    // message retains the pre-R8 name in bytecode while the regenerated stub prints the post-R8
    // Kotlin name; normalise only that exact message prefix on both sides of `DefaultStub`
    // verification (never on printed user methods).
    if checked == Checked::Regenerated
        && cx.method_by_id.get(&method).is_some_and(|(_, ma)| {
            matches!(
                ma.hidden.as_ref().map(|h| &h.why),
                Some(HideKind::Kotlin(KotlinHide::DefaultStub { .. }))
            )
        })
    {
        normalise_default_stub_super_msg(&mut canon_l, input.program.symbols());
        normalise_default_stub_super_msg(&mut canon_r, input.program.symbols());
    }

    let verdict = match crate::sim::compare(&canon_l, &canon_r, &mut fuel) {
        crate::sim::SimResult::Accepted => {
            if used_canonical {
                Verdict::AcceptedCanonical
            } else {
                Verdict::Accepted
            }
        }
        crate::sim::SimResult::Rejected(rej) => Verdict::Rejected(rej),
        crate::sim::SimResult::Budget => Verdict::Unverified(Unverified::Budget),
    };
    (verdict, added)
}

/// If `class` has a hidden static `$suspendImpl` helper absorbed into `method`, verifies directly
/// against `orig_ref_ir` that `method`'s original bytecode is strictly a pure 1-block, 0-catch
/// forwarding stub `return invoke-static impl(param_0, ..., param_n)` with exact parameter order
/// and zero extra instructions, and returns `Some(impl_id)`.
pub(crate) fn absorbed_suspend_impl(
    class: &ClassAst,
    method: MethodId,
    orig_ref_ir: &MethodIr,
) -> Option<MethodId> {
    if orig_ref_ir.blocks.len() != 1 {
        return None;
    }
    let blk = orig_ref_ir.blocks.first()?;
    if !blk.catches.is_empty() {
        return None;
    }
    let [only_inst] = blk.insts.as_slice() else {
        return None;
    };
    let inst = orig_ref_ir.inst(*only_inst)?;
    let Op::Invoke {
        kind: InvokeKind::Static,
        target: InvokeTarget::Method(target),
        args,
        dst: Some(dst),
    } = inst.op
    else {
        return None;
    };
    if orig_ref_ir.operands_of(args) != orig_ref_ir.params.as_slice() {
        return None;
    }
    if blk.term != Terminator::Return(Some(dst)) {
        return None;
    }
    class.members.iter().find_map(|mem| {
        let MemberAst::Method(im) = mem else {
            return None;
        };
        if im.id != target || !im.access.is_static() || im.access.is_synchronized() {
            return None;
        }
        let h = im.hidden.as_ref()?;
        let is_coro_absorbed = h.absorbed_by == Some(MemberKey::Method(method))
            && matches!(
                h.why,
                HideKind::Kotlin(KotlinHide::Continuation { function }) if function == method
            );
        let is_accessor_absorbed = im.access.is_synthetic() && matches!(h.why, HideKind::Accessor);
        (is_coro_absorbed || is_accessor_absorbed).then_some(im.id)
    })
}

/// Lowers one printed Kotlin method (including Kotlin entry checks, primary constructor
/// `init_order`, `suspend` `CONT`, `@Composable` `COMPOSE`, and `Unit` implicit returns).
fn lower_kotlin_method<'a>(
    cx: &'a JavaUnitCx<'a>,
    kp: &KotlinProgram,
    class: &'a ClassAst,
    m: &'a MethodAst,
    lambda_tasks: &mut Vec<PendingLambda<'a>>,
    fuel: &mut Fuel,
) -> Result<LoweredMethod, Unverified> {
    // Check if this is a Kotlin primary constructor whose body/locals live in `class.kotlin`.
    if m.kind == MethodKind::Constructor {
        if let Some(kc) = class.kotlin.as_deref() {
            if let Some(primary) = kc.primary.as_ref().filter(|p| p.ctor == m.id) {
                return lower_primary_ctor(cx, kp, class, kc, primary, m, lambda_tasks, fuel);
            }
        }
    }

    // Use the shared Java/Kotlin method lowerer with Kotlin entry + Unit return hooks.
    lower::lower_method_kotlin(cx, kp, class, m, lambda_tasks, fuel)
}

#[allow(clippy::too_many_arguments)]
fn lower_primary_ctor<'a>(
    cx: &'a JavaUnitCx<'a>,
    kp: &KotlinProgram,
    class: &'a ClassAst,
    kc: &'a dexrs_ast::KotlinClassDecl,
    primary: &'a dexrs_ast::PrimaryCtor,
    m: &'a MethodAst,
    lambda_tasks: &mut Vec<PendingLambda<'a>>,
    fuel: &mut Fuel,
) -> Result<LoweredMethod, Unverified> {
    let symbols = cx.symbols();
    let mut ssa = SsaBuilder::new(m.id, m.body.locals.len() as u32 + 64);
    let this_v = ssa.add_param(TypeHint::Exact(class.ty), Some(class.ty));
    let mut param_vals = vec![this_v];

    // Add JVM parameters from `m.id`'s prototype so param count matches `ref_ir` exactly.
    let jvm_params: Vec<TypeId> = symbols
        .get_method(m.id)
        .and_then(|ms| symbols.get_proto(ms.proto))
        .map_or_else(Vec::new, |p| p.params.to_vec());
    let mut enum_ctor_params = None;
    let is_enum = class.kind == dexrs_ast::JClassKind::Enum;
    let mut p_idx = 0usize;
    if is_enum {
        if let (Some(&p0), Some(&p1)) = (jvm_params.first(), jvm_params.get(1)) {
            let name_v = ssa.add_param(type_hint_of_type_id(symbols, p0), Some(p0));
            let ord_v = ssa.add_param(type_hint_of_type_id(symbols, p1), Some(p1));
            param_vals.push(name_v);
            param_vals.push(ord_v);
            enum_ctor_params = Some((name_v, ord_v));
            p_idx = 2;
        }
    }

    let mut low = MethodLowerer::new_kotlin(
        cx,
        class,
        JType::VOID,
        &kc.locals,
        ssa,
        Some(this_v),
        enum_ctor_params,
        lambda_tasks,
    );

    // Bind JVM parameters to `primary.params` (respecting `cx.ctor_folds` for dropped synthetic
    // parameters such as `this$0` or captured `val$x`, plus any trailing JVM params).
    let mut pending_ctor_stores: Vec<(FieldId, DraftVal)> = Vec::new();
    let mut bound_count = p_idx;
    if let Some((dropped, stores)) = cx.ctor_folds.get(&m.id) {
        let mut p_iter = primary.params.iter();
        for (jvm_i, &pty) in jvm_params.iter().enumerate().skip(p_idx) {
            let pv = low
                .ssa
                .add_param(type_hint_of_type_id(symbols, pty), Some(pty));
            param_vals.push(pv);
            if let Some(d_pos) = dropped.iter().position(|&d| d as usize == jvm_i) {
                if let Some(&fid) = stores.get(d_pos) {
                    pending_ctor_stores.push((fid, pv));
                }
            } else if let Some(p) = p_iter.next() {
                let vk = low.var_of(p.local);
                low.ssa.write_var(vk, pv);
            }
        }
    } else {
        for (k_i, p) in primary.params.iter().enumerate() {
            let tid = jvm_params.get(p_idx + k_i).copied();
            let hint = tid.map_or_else(
                || type_hint_of_jtype(symbols, &p.ty.ty),
                |t| type_hint_of_type_id(symbols, t),
            );
            let pv = low.ssa.add_param(hint, tid);
            let vk = low.var_of(p.local);
            low.ssa.write_var(vk, pv);
            param_vals.push(pv);
            bound_count += 1;
        }
        while let Some(&pty) = jvm_params.get(bound_count) {
            let pv = low
                .ssa
                .add_param(type_hint_of_type_id(symbols, pty), Some(pty));
            param_vals.push(pv);
            bound_count += 1;
        }
    }

    // Emit dropped `CtorParams` stores (`this.this$0 = p0; this.val$x = p1;`) BEFORE `super(..)`.
    for (field, val) in pending_ctor_stores {
        let ek = field_elem_kind(symbols, field);
        low.ssa
            .emit(
                DraftOp::InstancePut {
                    kind: ek,
                    obj: this_v,
                    field,
                    value: val,
                },
                None,
                fuel,
            )
            .map_err(ssa_to_unverified)?;
    }

    // Entry parameter checks.
    if !m.access.is_private() && !m.access.is_synthetic() {
        for p in &primary.params {
            if p.vararg
                || (p.ty.null() == dexrs_ast::KNull::NotNull && !matches!(p.ty.ty, JType::Prim(_)))
            {
                let vk = low.var_of(p.local);
                let pv = low.ssa.read_var(vk, fuel).map_err(ssa_to_unverified)?;
                stmt::emit_param_null_check(&mut low, kp, pv, &p.name, fuel)?;
            }
        }
    }

    // `super(..)` delegation call.
    if let Some(super_ty) = class
        .superclass
        .as_ref()
        .and_then(|s| erase_jtype(symbols, s))
    {
        let mut s_args = vec![this_v];
        let mut arg_descs: Vec<&str> = Vec::new();
        let mut arg_tids: Vec<Option<TypeId>> = Vec::new();
        if let Some((nv, ov)) = enum_ctor_params {
            s_args.push(nv);
            s_args.push(ov);
            arg_descs.push("Ljava/lang/String;");
            arg_descs.push("I");
            arg_tids.push(symbols.lookup_type("Ljava/lang/String;"));
            arg_tids.push(symbols.lookup_type("I"));
        }
        let deleg_slice: &[Expr] = primary.delegation.as_deref().unwrap_or(&[]);
        let mut can_exact_lookup = true;
        for a in deleg_slice {
            let is_null_lit = matches!(a.kind, ExprKind::Lit(Literal::Null));
            if matches!(a.ty, JType::Null) {
                can_exact_lookup = false;
                arg_descs.push("Ljava/lang/Object;");
                arg_tids.push(None);
            } else if let Some(t) = erase_jtype(symbols, &a.ty) {
                arg_descs.push(symbols.type_desc(t));
                arg_tids.push((!is_null_lit).then_some(t));
            } else {
                can_exact_lookup = false;
                arg_tids.push(None);
            }
        }
        let resolved_ctor = if can_exact_lookup && arg_descs.len() == arg_tids.len() {
            crate::java::lookup_ctor(symbols, super_ty, &arg_descs)
        } else {
            None
        }
        .or_else(|| resolve_super_ctor_compat(cx.program, super_ty, &arg_tids));
        let super_param_tys: Vec<TypeId> = resolved_ctor
            .and_then(|mid| symbols.get_method(mid))
            .and_then(|ms| symbols.get_proto(ms.proto))
            .map_or_else(Vec::new, |pr| pr.params.to_vec());
        let base = usize::from(enum_ctor_params.is_some()) * 2;
        for (i, a) in deleg_slice.iter().enumerate() {
            let v = if let Some(&pt) = super_param_tys.get(base + i) {
                lower_expr_to_type_id(&mut low, a, pt, fuel)?
            } else {
                crate::java::expr::lower_expr(&mut low, a, true, fuel)?
            };
            s_args.push(v);
        }
        let target = resolved_ctor.map_or_else(
            || {
                let mut desc = String::from("(");
                for d in &arg_descs {
                    desc.push_str(d);
                }
                desc.push_str(")V");
                let em = low.ssa.add_extern(dexrs_ir::ExternMethod {
                    class: super_ty,
                    name: "<init>".into(),
                    descriptor: desc.into(),
                });
                InvokeTarget::Extern(em)
            },
            InvokeTarget::Method,
        );
        low.ssa
            .emit(
                DraftOp::Invoke {
                    dst: None,
                    kind: InvokeKind::Direct,
                    target,
                    args: s_args,
                },
                None,
                fuel,
            )
            .map_err(ssa_to_unverified)?;
    }

    stmt::emit_kotlin_class_inits(&mut low, class, m.id, fuel)?;

    if low.ssa.current_block().is_some() {
        low.ssa
            .terminate_return(None, None)
            .map_err(ssa_to_unverified)?;
    }
    low.ssa.finish(fuel).map_err(ssa_to_unverified)
}

/// Returns whether field `fid` is declared `static` (falling back to `fallback` if unresolved).
fn is_field_static(cx: &JavaUnitCx<'_>, fid: FieldId, fallback: bool) -> bool {
    cx.program
        .field_def(fid)
        .and_then(|(c, i)| c.fields.get(i))
        .map_or(fallback, |f| f.access.is_static())
}

/// Finds a compatible constructor on `super_ty` matching `arg_tids` by arity and subtyping when
/// exact descriptor lookup failed (e.g. a `null` argument or a subtype argument).
fn resolve_super_ctor_compat(
    program: &Program<'_>,
    super_ty: TypeId,
    arg_tids: &[Option<TypeId>],
) -> Option<MethodId> {
    let symbols = program.symbols();
    let cdef = program.class(super_ty)?;
    let mut best: Option<MethodId> = None;
    for md in &cdef.methods {
        let Some(ms) = symbols.get_method(md.id) else {
            continue;
        };
        if symbols.get_string(ms.name) != Some("<init>") {
            continue;
        }
        let Some(pr) = symbols.get_proto(ms.proto) else {
            continue;
        };
        if pr.params.len() != arg_tids.len() {
            continue;
        }
        let compat = pr
            .params
            .iter()
            .zip(arg_tids)
            .all(|(&pt, arg_opt)| match *arg_opt {
                Some(at) => {
                    at == pt
                        || (symbols.prim(at).is_none()
                            && symbols.prim(pt).is_none()
                            && program.is_subtype(at, pt) == Subtype::Yes)
                }
                None => symbols.prim(pt).is_none(),
            });
        if compat {
            if best.is_some() {
                return None;
            }
            best = Some(md.id);
        }
    }
    best
}

/// Lowers a Kotlin property getter (custom `prop.get_body`, delegated getter, or default getter).
#[allow(clippy::too_many_arguments)]
fn lower_property_getter<'a>(
    cx: &'a JavaUnitCx<'a>,
    kp: &KotlinProgram,
    class: &'a ClassAst,
    kc: &'a KotlinClassDecl,
    prop: &'a PropertyAst,
    m: &'a MethodAst,
    lambda_tasks: &mut Vec<PendingLambda<'a>>,
    fuel: &mut Fuel,
) -> Result<LoweredMethod, Unverified> {
    let symbols = cx.symbols();
    let method_is_static = m.access.is_static();
    let field_is_static = prop.field.map_or(method_is_static, |fid| {
        is_field_static(cx, fid, method_is_static)
    });
    if let Some(body) = &prop.get_body {
        let mut ssa = SsaBuilder::new(m.id, m.body.locals.len() as u32 + 64);
        let this_v =
            (!method_is_static).then(|| ssa.add_param(TypeHint::Exact(class.ty), Some(class.ty)));
        let mut low = MethodLowerer::new_kotlin(
            cx,
            class,
            prop.ty.ty.clone(),
            &body.locals,
            ssa,
            this_v,
            None,
            lambda_tasks,
        );
        low.backing_field = prop.field;
        low.backing_is_static = field_is_static;
        low.lower_stmts(&body.stmts, fuel)?;
        if low.ssa.current_block().is_some() {
            low.ssa
                .terminate_return(None, None)
                .map_err(ssa_to_unverified)?;
        }
        return low.ssa.finish(fuel).map_err(ssa_to_unverified);
    }

    if prop.delegate.is_some() {
        return lower_delegated_property_getter(
            cx,
            kp,
            class,
            kc,
            prop,
            m,
            method_is_static,
            field_is_static,
            lambda_tasks,
            fuel,
        );
    }

    // Default getter: `return this.field;` (or `C.field` for `object` / static fields; with
    // lateinit check if `prop.lateinit`).
    let Some(fid) = prop.field else {
        return Err(Unverified::NoLowering(
            "default getter without backing field".into(),
        ));
    };
    let mut ssa = SsaBuilder::new(m.id, m.body.locals.len() as u32 + 64);
    let this_v =
        (!method_is_static).then(|| ssa.add_param(TypeHint::Exact(class.ty), Some(class.ty)));
    let mut low = MethodLowerer::new_kotlin(
        cx,
        class,
        prop.ty.ty.clone(),
        &[],
        ssa,
        this_v,
        None,
        lambda_tasks,
    );
    let ek = field_elem_kind(symbols, fid);
    let tid = symbols
        .get_field(fid)
        .map(|f| f.ty)
        .or_else(|| erase_jtype(symbols, &prop.ty.ty));
    let hint = tid.map_or_else(
        || type_hint_of_jtype(symbols, &prop.ty.ty),
        |t| type_hint_of_type_id(symbols, t),
    );
    let val = if field_is_static {
        low.ssa
            .emit_val(hint, tid, None, fuel, |dst| DraftOp::StaticGet {
                dst,
                kind: ek,
                field: FieldTarget::Field(fid),
            })
            .map_err(ssa_to_unverified)?
    } else {
        let obj =
            this_v.ok_or_else(|| Unverified::NoLowering("instance getter without this".into()))?;
        low.ssa
            .emit_val(hint, tid, None, fuel, |dst| DraftOp::InstanceGet {
                dst,
                kind: ek,
                obj,
                field: fid,
            })
            .map_err(ssa_to_unverified)?
    };
    let val = if prop.lateinit {
        expr::emit_lateinit_check(&mut low, kp, val, &prop.name, None, fuel)?
    } else {
        val
    };
    low.ssa
        .terminate_return(Some(val), None)
        .map_err(ssa_to_unverified)?;
    low.ssa.finish(fuel).map_err(ssa_to_unverified)
}

/// Checks whether `ty` is `kotlin.Lazy` (unobfuscated, Kotlin metadata `kotlin/Lazy` / `value`, or
/// an R8-obfuscated 1-2 method interface with `()Ljava/lang/Object;` and optional `()Z`).
fn is_lazy_delegate_type(program: &Program<'_>, kp: &KotlinProgram, ty: TypeId) -> bool {
    let symbols = program.symbols();
    if symbols.type_desc(ty) == "Lkotlin/Lazy;" {
        return true;
    }
    let Some(cid) = program.class_id(ty) else {
        return false;
    };
    if let Some(dexrs_kotlin::KotlinMetadata::Class(kc)) = kp.metadata(cid).map(|m| &m.metadata) {
        if kc.name == "kotlin/Lazy" || kc.properties.iter().any(|p| p.name == "value") {
            return true;
        }
    }
    let check_iface = |d: &dexrs_model::ClassDef| -> bool {
        if !d.access.is_interface() || d.methods.is_empty() || d.methods.len() > 2 {
            return false;
        }
        let mut has_obj = false;
        for md in &d.methods {
            let Some(pr) = symbols
                .get_method(md.id)
                .and_then(|ms| symbols.get_proto(ms.proto))
            else {
                return false;
            };
            if pr.params.is_empty() && symbols.type_desc(pr.ret) == "Ljava/lang/Object;" {
                has_obj = true;
            } else if !(pr.params.is_empty() && symbols.prim(pr.ret) == Some(Prim::Boolean)) {
                return false;
            }
        }
        has_obj
    };
    let Some(def) = program.get_class_by_id(cid) else {
        return false;
    };
    if check_iface(def) {
        return true;
    }
    def.interfaces.iter().any(|&iface| {
        symbols.type_desc(iface) == "Lkotlin/Lazy;"
            || program.class_id(iface).is_some_and(|icid| {
                matches!(
                    kp.metadata(icid).map(|m| &m.metadata),
                    Some(dexrs_kotlin::KotlinMetadata::Class(kc)) if kc.name == "kotlin/Lazy"
                ) || program.get_class_by_id(icid).is_some_and(check_iface)
            })
    })
}

/// Maximum supertype hop depth searched when resolving Kotlin delegated-property methods.
const MAX_DELEGATE_SUPERTYPE_DEPTH: usize = 64;

/// Finds the `Lazy.getValue()` (`()Ljava/lang/Object;`) method on `df_ty` (or its interfaces /
/// superclasses), supporting R8-renamed method names.
fn find_lazy_get_value(
    program: &Program<'_>,
    kp: &KotlinProgram,
    df_ty: TypeId,
    fuel: &mut Fuel,
) -> Result<Option<(InvokeKind, MethodId)>, Unverified> {
    let symbols = program.symbols();
    let obj_ty = program.object_type();
    let proto = symbols.lookup_proto_desc("()Ljava/lang/Object;");
    if let Some(p) = proto {
        if let Some(mid) = symbols.lookup_method(df_ty, "getValue", p) {
            let kind = expr::invoke_kind_for(program, Some(kp), mid, false);
            return Ok(Some((kind, mid)));
        }
    }
    // Search `df_ty` and its superclasses/interfaces for the unique `()Ljava/lang/Object;` method.
    let mut queue = std::collections::VecDeque::new();
    let mut visited = BTreeSet::new();
    queue.push_back((df_ty, 0usize));
    visited.insert(df_ty);
    while let Some((ty, depth)) = queue.pop_front() {
        fuel.consume(1).map_err(|_| Unverified::Budget)?;
        if let Some(def) = program.class(ty) {
            let mut named_match = None;
            let mut single_match: Option<MethodId> = None;
            let mut count = 0usize;
            for md in &def.methods {
                if md.access.is_static() {
                    continue;
                }
                let Some(ms) = symbols.get_method(md.id) else {
                    continue;
                };
                let Some(pr) = symbols.get_proto(ms.proto) else {
                    continue;
                };
                if pr.params.is_empty() && pr.ret == obj_ty {
                    if symbols.get_string(ms.name) == Some("getValue") {
                        named_match = Some(md.id);
                    }
                    single_match = Some(md.id);
                    count += 1;
                }
            }
            if let Some(mid) =
                named_match.or_else(|| (count == 1).then_some(single_match).flatten())
            {
                let kind = expr::invoke_kind_for(program, Some(kp), mid, false);
                return Ok(Some((kind, mid)));
            }
            if depth < MAX_DELEGATE_SUPERTYPE_DEPTH {
                for &iface in def.interfaces.iter() {
                    if visited.insert(iface) {
                        queue.push_back((iface, depth + 1));
                    }
                }
                if let Some(sup) = def.superclass {
                    if sup != obj_ty && visited.insert(sup) {
                        queue.push_back((sup, depth + 1));
                    }
                }
            }
        }
    }
    Ok(None)
}

/// Finds the `$$delegatedProperties` static `KProperty[]` field on `class` (or its companion
/// outer class) and its element `KProperty` type.
fn find_delegated_properties_field(
    program: &Program<'_>,
    kp: &KotlinProgram,
    class_id: ClassId,
) -> Option<(FieldId, TypeId)> {
    let symbols = program.symbols();
    let search_cids = [
        Some(class_id),
        kp.facts().companions().get(&class_id).copied(),
    ];
    for cid in search_cids.into_iter().flatten() {
        let Some(def) = program.get_class_by_id(cid) else {
            continue;
        };
        // Prefer exact name `$$delegatedProperties`.
        for f in &def.fields {
            if !f.access.is_static() {
                continue;
            }
            let Some(fs) = symbols.get_field(f.id) else {
                continue;
            };
            if symbols.get_string(fs.name) == Some("$$delegatedProperties") {
                if let Some(elem_desc) = symbols.type_desc(fs.ty).strip_prefix('[') {
                    if let Some(elem_ty) = symbols.lookup_type(elem_desc) {
                        return Some((f.id, elem_ty));
                    }
                }
            }
        }
        // R8-renamed fallback: unique static synthetic array field whose element type is an
        // interface (e.g. obfuscated `KProperty`).
        let mut cand: Option<(FieldId, TypeId)> = None;
        let mut count = 0usize;
        for f in &def.fields {
            if !f.access.is_static() || !f.access.is_synthetic() {
                continue;
            }
            let Some(fs) = symbols.get_field(f.id) else {
                continue;
            };
            if let Some(elem_desc) = symbols.type_desc(fs.ty).strip_prefix('[') {
                if let Some(elem_ty) = symbols.lookup_type(elem_desc) {
                    let is_kprop_like = elem_desc.contains("KProperty")
                        || program
                            .class_decl(elem_ty)
                            .is_some_and(|cd| cd.access.is_interface());
                    if is_kprop_like {
                        cand = Some((f.id, elem_ty));
                        count += 1;
                    }
                }
            }
        }
        if count == 1 {
            return cand;
        }
    }
    None
}

/// Computes the `$$delegatedProperties` index for non-Lazy delegated property `prop` in `kc`.
fn delegated_property_index(
    program: &Program<'_>,
    kp: &KotlinProgram,
    kc: &KotlinClassDecl,
    prop: &PropertyAst,
) -> Option<usize> {
    let symbols = program.symbols();
    let mut idx = 0usize;
    for p in &kc.properties {
        if p.delegate.is_none() {
            continue;
        }
        let is_lazy = p
            .field
            .and_then(|fid| symbols.get_field(fid))
            .is_some_and(|fs| is_lazy_delegate_type(program, kp, fs.ty));
        if is_lazy {
            continue;
        }
        if std::ptr::eq(p, prop) || (p.field.is_some() && p.field == prop.field) {
            return Some(idx);
        }
        idx += 1;
    }
    None
}

/// Finds a 2-arg `getValue(thisRef, kprop)` method on `df_ty` (or its interfaces / superclasses).
fn find_delegate_get_value_2arg(
    program: &Program<'_>,
    kp: &KotlinProgram,
    df_ty: TypeId,
    kprop_ty: TypeId,
    fuel: &mut Fuel,
) -> Result<Option<(InvokeKind, MethodId)>, Unverified> {
    let symbols = program.symbols();
    let obj_ty = program.object_type();
    let mut queue = std::collections::VecDeque::new();
    let mut visited = BTreeSet::new();
    queue.push_back((df_ty, 0usize));
    visited.insert(df_ty);
    while let Some((ty, depth)) = queue.pop_front() {
        fuel.consume(1).map_err(|_| Unverified::Budget)?;
        if let Some(def) = program.class(ty) {
            let mut named_match = None;
            let mut single_match = None;
            let mut count = 0usize;
            for md in &def.methods {
                if md.access.is_static() {
                    continue;
                }
                let Some(ms) = symbols.get_method(md.id) else {
                    continue;
                };
                let Some(pr) = symbols.get_proto(ms.proto) else {
                    continue;
                };
                if pr.params.len() == 2
                    && pr.params.get(1).is_some_and(|&p1| {
                        p1 == kprop_ty
                            || program.is_subtype(kprop_ty, p1) == Subtype::Yes
                            || symbols.type_desc(p1) == "Lkotlin/reflect/KProperty;"
                    })
                    && symbols.prim(pr.ret) != Some(Prim::Void)
                {
                    if symbols.get_string(ms.name) == Some("getValue") {
                        named_match = Some(md.id);
                    }
                    single_match = Some(md.id);
                    count += 1;
                }
            }
            if let Some(mid) =
                named_match.or_else(|| (count == 1).then_some(single_match).flatten())
            {
                let kind = expr::invoke_kind_for(program, Some(kp), mid, false);
                return Ok(Some((kind, mid)));
            }
            if depth < MAX_DELEGATE_SUPERTYPE_DEPTH {
                for &iface in def.interfaces.iter() {
                    if visited.insert(iface) {
                        queue.push_back((iface, depth + 1));
                    }
                }
                if let Some(sup) = def.superclass {
                    if sup != obj_ty && visited.insert(sup) {
                        queue.push_back((sup, depth + 1));
                    }
                }
            }
        }
    }
    // External interface fallback (`ReadOnlyProperty` / `ReadWriteProperty`).
    let kprop_desc = symbols.type_desc(kprop_ty);
    let desc = format!("(Ljava/lang/Object;{kprop_desc})Ljava/lang/Object;");
    if let Some(p) = symbols.lookup_proto_desc(&desc) {
        if let Some(mid) = symbols.lookup_method(df_ty, "getValue", p) {
            let kind = expr::invoke_kind_for(program, Some(kp), mid, false);
            return Ok(Some((kind, mid)));
        }
    }
    Ok(None)
}

/// Finds a 3-arg `setValue(thisRef, kprop, value)` method on `df_ty` (or its interfaces /
/// superclasses).
fn find_delegate_set_value_3arg(
    program: &Program<'_>,
    kp: &KotlinProgram,
    df_ty: TypeId,
    kprop_ty: TypeId,
    fuel: &mut Fuel,
) -> Result<Option<(InvokeKind, MethodId)>, Unverified> {
    let symbols = program.symbols();
    let obj_ty = program.object_type();
    let mut queue = std::collections::VecDeque::new();
    let mut visited = BTreeSet::new();
    queue.push_back((df_ty, 0usize));
    visited.insert(df_ty);
    while let Some((ty, depth)) = queue.pop_front() {
        fuel.consume(1).map_err(|_| Unverified::Budget)?;
        if let Some(def) = program.class(ty) {
            let mut named_match = None;
            let mut single_match = None;
            let mut count = 0usize;
            for md in &def.methods {
                if md.access.is_static() {
                    continue;
                }
                let Some(ms) = symbols.get_method(md.id) else {
                    continue;
                };
                let Some(pr) = symbols.get_proto(ms.proto) else {
                    continue;
                };
                if pr.params.len() == 3
                    && pr.params.get(1).is_some_and(|&p1| {
                        p1 == kprop_ty
                            || program.is_subtype(kprop_ty, p1) == Subtype::Yes
                            || symbols.type_desc(p1) == "Lkotlin/reflect/KProperty;"
                    })
                    && symbols.prim(pr.ret) == Some(Prim::Void)
                {
                    if symbols.get_string(ms.name) == Some("setValue") {
                        named_match = Some(md.id);
                    }
                    single_match = Some(md.id);
                    count += 1;
                }
            }
            if let Some(mid) =
                named_match.or_else(|| (count == 1).then_some(single_match).flatten())
            {
                let kind = expr::invoke_kind_for(program, Some(kp), mid, false);
                return Ok(Some((kind, mid)));
            }
            if depth < MAX_DELEGATE_SUPERTYPE_DEPTH {
                for &iface in def.interfaces.iter() {
                    if visited.insert(iface) {
                        queue.push_back((iface, depth + 1));
                    }
                }
                if let Some(sup) = def.superclass {
                    if sup != obj_ty && visited.insert(sup) {
                        queue.push_back((sup, depth + 1));
                    }
                }
            }
        }
    }
    let kprop_desc = symbols.type_desc(kprop_ty);
    let desc = format!("(Ljava/lang/Object;{kprop_desc}Ljava/lang/Object;)V");
    if let Some(p) = symbols.lookup_proto_desc(&desc) {
        if let Some(mid) = symbols.lookup_method(df_ty, "setValue", p) {
            let kind = expr::invoke_kind_for(program, Some(kp), mid, false);
            return Ok(Some((kind, mid)));
        }
    }
    Ok(None)
}

/// Regenerates a delegated property getter (`Lazy.getValue()`, `ReadOnlyProperty.getValue(...)`,
/// or `MapsKt.getOrImplicitDefaultNullable(...)`) plus cast/unbox to the getter's return type.
#[allow(clippy::too_many_arguments)]
fn lower_delegated_property_getter<'a>(
    cx: &'a JavaUnitCx<'a>,
    kp: &KotlinProgram,
    class: &'a ClassAst,
    kc: &'a KotlinClassDecl,
    prop: &'a PropertyAst,
    m: &'a MethodAst,
    method_is_static: bool,
    field_is_static: bool,
    lambda_tasks: &mut Vec<PendingLambda<'a>>,
    fuel: &mut Fuel,
) -> Result<LoweredMethod, Unverified> {
    let symbols = cx.symbols();
    let Some(fid) = prop.field else {
        return Err(Unverified::NoLowering(
            "delegated getter without backing field".into(),
        ));
    };
    let Some(df_ty) = symbols.get_field(fid).map(|f| f.ty) else {
        return Err(Unverified::NoLowering("delegated field type".into()));
    };
    let mut ssa = SsaBuilder::new(m.id, m.body.locals.len() as u32 + 64);
    let this_v =
        (!method_is_static).then(|| ssa.add_param(TypeHint::Exact(class.ty), Some(class.ty)));
    let mut low = MethodLowerer::new_kotlin(
        cx,
        class,
        prop.ty.ty.clone(),
        &[],
        ssa,
        this_v,
        None,
        lambda_tasks,
    );

    let ek = field_elem_kind(symbols, fid);
    let df_hint = type_hint_of_type_id(symbols, df_ty);
    let del_val = if field_is_static {
        low.ssa
            .emit_val(df_hint, Some(df_ty), None, fuel, |dst| DraftOp::StaticGet {
                dst,
                kind: ek,
                field: FieldTarget::Field(fid),
            })
            .map_err(ssa_to_unverified)?
    } else {
        let obj = this_v.ok_or_else(|| {
            Unverified::NoLowering("instance delegate getter without this".into())
        })?;
        low.ssa
            .emit_val(df_hint, Some(df_ty), None, fuel, |dst| {
                DraftOp::InstanceGet {
                    dst,
                    kind: ek,
                    obj,
                    field: fid,
                }
            })
            .map_err(ssa_to_unverified)?
    };

    let obj_ty = cx.program.object_type();
    let raw_val = if is_lazy_delegate_type(cx.program, kp, df_ty) {
        let (kind, target) =
            if let Some((k, mid)) = find_lazy_get_value(cx.program, kp, df_ty, fuel)? {
                (k, InvokeTarget::Method(mid))
            } else {
                let em = low.ssa.add_extern(dexrs_ir::ExternMethod {
                    class: df_ty,
                    name: "getValue".into(),
                    descriptor: "()Ljava/lang/Object;".into(),
                });
                (InvokeKind::Interface, InvokeTarget::Extern(em))
            };
        low.ssa
            .emit_val(TypeHint::Exact(obj_ty), Some(obj_ty), None, fuel, |dst| {
                DraftOp::Invoke {
                    dst: Some(dst),
                    kind,
                    target,
                    args: vec![del_val],
                }
            })
            .map_err(ssa_to_unverified)?
    } else if let (Some((dp_field, kprop_ty)), Some(dp_idx)) = (
        find_delegated_properties_field(cx.program, kp, class.id),
        delegated_property_index(cx.program, kp, kc, prop),
    ) {
        let dp_arr_ty = symbols.get_field(dp_field).map(|f| f.ty);
        let dp_arr = low
            .ssa
            .emit_val(
                dp_arr_ty.map_or(TypeHint::Ref, |t| type_hint_of_type_id(symbols, t)),
                dp_arr_ty,
                None,
                fuel,
                |dst| DraftOp::StaticGet {
                    dst,
                    kind: ElemKind::Object,
                    field: FieldTarget::Field(dp_field),
                },
            )
            .map_err(ssa_to_unverified)?;
        let idx_v = low
            .ssa
            .emit_const(
                ConstValue::I32(dp_idx as i32),
                TypeHint::Int32,
                symbols.lookup_type("I"),
                None,
                fuel,
            )
            .map_err(ssa_to_unverified)?;
        let kprop_v = low
            .ssa
            .emit_val(
                TypeHint::Exact(kprop_ty),
                Some(kprop_ty),
                None,
                fuel,
                |dst| DraftOp::ArrayGet {
                    dst,
                    kind: ElemKind::Object,
                    array: dp_arr,
                    index: idx_v,
                },
            )
            .map_err(ssa_to_unverified)?;
        if let Some((kind, get_mid)) =
            find_delegate_get_value_2arg(cx.program, kp, df_ty, kprop_ty, fuel)?
        {
            let this_arg = if let Some(tv) = this_v {
                tv
            } else {
                low.ssa
                    .emit_const(ConstValue::I32(0), TypeHint::Null, None, None, fuel)
                    .map_err(ssa_to_unverified)?
            };
            let ret_t = symbols
                .get_method(get_mid)
                .and_then(|ms| symbols.get_proto(ms.proto))
                .map_or(obj_ty, |pr| pr.ret);
            low.ssa
                .emit_val(
                    type_hint_of_type_id(symbols, ret_t),
                    Some(ret_t),
                    None,
                    fuel,
                    |dst| DraftOp::Invoke {
                        dst: Some(dst),
                        kind,
                        target: InvokeTarget::Method(get_mid),
                        args: vec![del_val, this_arg, kprop_v],
                    },
                )
                .map_err(ssa_to_unverified)?
        } else if symbols.type_desc(df_ty) == "Ljava/util/Map;" {
            let get_name_target = crate::java::jdk_invoke_target(
                cx,
                &mut low.ssa,
                symbols.type_desc(kprop_ty),
                "getName",
                "()Ljava/lang/String;",
            )
            .ok_or_else(|| Unverified::NoLowering("KProperty.getName".into()))?;
            let str_ty = symbols.lookup_type("Ljava/lang/String;");
            let name_v = low
                .ssa
                .emit_val(
                    str_ty.map_or(TypeHint::Ref, TypeHint::Exact),
                    str_ty,
                    None,
                    fuel,
                    |dst| DraftOp::Invoke {
                        dst: Some(dst),
                        kind: InvokeKind::Interface,
                        target: get_name_target,
                        args: vec![kprop_v],
                    },
                )
                .map_err(ssa_to_unverified)?;
            let maps_target = crate::java::jdk_invoke_target(
                cx,
                &mut low.ssa,
                "Lkotlin/collections/MapsKt;",
                "getOrImplicitDefaultNullable",
                "(Ljava/util/Map;Ljava/lang/Object;)Ljava/lang/Object;",
            )
            .ok_or_else(|| Unverified::NoLowering("MapsKt.getOrImplicitDefaultNullable".into()))?;
            low.ssa
                .emit_val(TypeHint::Exact(obj_ty), Some(obj_ty), None, fuel, |dst| {
                    DraftOp::Invoke {
                        dst: Some(dst),
                        kind: InvokeKind::Static,
                        target: maps_target,
                        args: vec![del_val, name_v],
                    }
                })
                .map_err(ssa_to_unverified)?
        } else {
            return Err(Unverified::NoLowering(
                "delegated getter getValue method not found".into(),
            ));
        }
    } else {
        return Err(Unverified::NoLowering(
            "delegated getter shape unsupported".into(),
        ));
    };

    // Convert / cast / unbox `raw_val` to the getter's JVM return type.
    let ret_tid = symbols
        .get_method(m.id)
        .and_then(|ms| symbols.get_proto(ms.proto))
        .map(|pr| pr.ret);
    let final_val = if let Some(prim) = ret_tid.and_then(|t| symbols.prim(t)) {
        if low.ssa.val_type(raw_val).and_then(|t| symbols.prim(t)) == Some(prim) {
            raw_val
        } else {
            expr::cast_and_unbox_from_obj(&mut low, raw_val, prim, None, fuel)?
        }
    } else if let Some(rt) = ret_tid {
        let already_sub = low.ssa.val_type(raw_val).is_some_and(|vt| {
            vt == rt || rt == obj_ty || cx.program.is_subtype(vt, rt) == Subtype::Yes
        });
        if already_sub {
            raw_val
        } else {
            low.ssa
                .emit_val(TypeHint::Exact(rt), Some(rt), None, fuel, |dst| {
                    DraftOp::CheckCast {
                        dst,
                        obj: raw_val,
                        ty: rt,
                    }
                })
                .map_err(ssa_to_unverified)?
        }
    } else {
        raw_val
    };
    low.ssa
        .terminate_return(Some(final_val), None)
        .map_err(ssa_to_unverified)?;
    low.ssa.finish(fuel).map_err(ssa_to_unverified)
}

/// Regenerates a delegated property setter (`ReadWriteProperty.setValue(...)` or `MutableMap.put`).
#[allow(clippy::too_many_arguments)]
fn lower_delegated_property_setter<'a>(
    cx: &'a JavaUnitCx<'a>,
    kp: &KotlinProgram,
    class: &'a ClassAst,
    kc: &'a KotlinClassDecl,
    prop: &'a PropertyAst,
    m: &'a MethodAst,
    method_is_static: bool,
    field_is_static: bool,
    p_tid: Option<TypeId>,
    p_hint: TypeHint,
    lambda_tasks: &mut Vec<PendingLambda<'a>>,
    fuel: &mut Fuel,
) -> Result<LoweredMethod, Unverified> {
    let symbols = cx.symbols();
    let Some(fid) = prop.field else {
        return Err(Unverified::NoLowering(
            "delegated setter without backing field".into(),
        ));
    };
    let Some(df_ty) = symbols.get_field(fid).map(|f| f.ty) else {
        return Err(Unverified::NoLowering("delegated field type".into()));
    };
    let Some((dp_field, kprop_ty)) = find_delegated_properties_field(cx.program, kp, class.id)
    else {
        return Err(Unverified::NoLowering(
            "delegated setter missing $$delegatedProperties".into(),
        ));
    };
    let Some(dp_idx) = delegated_property_index(cx.program, kp, kc, prop) else {
        return Err(Unverified::NoLowering(
            "delegated setter property index not found".into(),
        ));
    };

    let mut ssa = SsaBuilder::new(m.id, m.body.locals.len() as u32 + 64);
    let this_v =
        (!method_is_static).then(|| ssa.add_param(TypeHint::Exact(class.ty), Some(class.ty)));
    let pv = ssa.add_param(p_hint, p_tid);
    let mut low =
        MethodLowerer::new_kotlin(cx, class, JType::VOID, &[], ssa, this_v, None, lambda_tasks);
    if !m.access.is_private()
        && prop.ty.null() == dexrs_ast::KNull::NotNull
        && !matches!(prop.ty.ty, JType::Prim(_))
    {
        stmt::emit_param_null_check(&mut low, kp, pv, "<set-?>", fuel)?;
    }

    let ek = field_elem_kind(symbols, fid);
    let df_hint = type_hint_of_type_id(symbols, df_ty);
    let del_val = if field_is_static {
        low.ssa
            .emit_val(df_hint, Some(df_ty), None, fuel, |dst| DraftOp::StaticGet {
                dst,
                kind: ek,
                field: FieldTarget::Field(fid),
            })
            .map_err(ssa_to_unverified)?
    } else {
        let obj = this_v.ok_or_else(|| {
            Unverified::NoLowering("instance delegate setter without this".into())
        })?;
        low.ssa
            .emit_val(df_hint, Some(df_ty), None, fuel, |dst| {
                DraftOp::InstanceGet {
                    dst,
                    kind: ek,
                    obj,
                    field: fid,
                }
            })
            .map_err(ssa_to_unverified)?
    };

    let dp_arr_ty = symbols.get_field(dp_field).map(|f| f.ty);
    let dp_arr = low
        .ssa
        .emit_val(
            dp_arr_ty.map_or(TypeHint::Ref, |t| type_hint_of_type_id(symbols, t)),
            dp_arr_ty,
            None,
            fuel,
            |dst| DraftOp::StaticGet {
                dst,
                kind: ElemKind::Object,
                field: FieldTarget::Field(dp_field),
            },
        )
        .map_err(ssa_to_unverified)?;
    let idx_v = low
        .ssa
        .emit_const(
            ConstValue::I32(dp_idx as i32),
            TypeHint::Int32,
            symbols.lookup_type("I"),
            None,
            fuel,
        )
        .map_err(ssa_to_unverified)?;
    let kprop_v = low
        .ssa
        .emit_val(
            TypeHint::Exact(kprop_ty),
            Some(kprop_ty),
            None,
            fuel,
            |dst| DraftOp::ArrayGet {
                dst,
                kind: ElemKind::Object,
                array: dp_arr,
                index: idx_v,
            },
        )
        .map_err(ssa_to_unverified)?;

    if let Some((kind, set_mid)) =
        find_delegate_set_value_3arg(cx.program, kp, df_ty, kprop_ty, fuel)?
    {
        let this_arg = if let Some(tv) = this_v {
            tv
        } else {
            low.ssa
                .emit_const(ConstValue::I32(0), TypeHint::Null, None, None, fuel)
                .map_err(ssa_to_unverified)?
        };
        let val_param_tid = symbols
            .get_method(set_mid)
            .and_then(|ms| symbols.get_proto(ms.proto))
            .and_then(|pr| pr.params.get(2).copied());
        let val_arg = if let (Some(src_p), Some(dst_t)) =
            (p_tid.and_then(|t| symbols.prim(t)), val_param_tid)
        {
            if symbols.prim(dst_t).is_none() {
                crate::java::expr::box_prim(&mut low, pv, src_p, None, fuel)?
            } else {
                pv
            }
        } else {
            pv
        };
        low.ssa
            .emit(
                DraftOp::Invoke {
                    dst: None,
                    kind,
                    target: InvokeTarget::Method(set_mid),
                    args: vec![del_val, this_arg, kprop_v, val_arg],
                },
                None,
                fuel,
            )
            .map_err(ssa_to_unverified)?;
    } else if symbols.type_desc(df_ty) == "Ljava/util/Map;" {
        let get_name_target = crate::java::jdk_invoke_target(
            cx,
            &mut low.ssa,
            symbols.type_desc(kprop_ty),
            "getName",
            "()Ljava/lang/String;",
        )
        .ok_or_else(|| Unverified::NoLowering("KProperty.getName".into()))?;
        let str_ty = symbols.lookup_type("Ljava/lang/String;");
        let name_v = low
            .ssa
            .emit_val(
                str_ty.map_or(TypeHint::Ref, TypeHint::Exact),
                str_ty,
                None,
                fuel,
                |dst| DraftOp::Invoke {
                    dst: Some(dst),
                    kind: InvokeKind::Interface,
                    target: get_name_target,
                    args: vec![kprop_v],
                },
            )
            .map_err(ssa_to_unverified)?;
        let val_arg = if let Some(src_p) = p_tid.and_then(|t| symbols.prim(t)) {
            crate::java::expr::box_prim(&mut low, pv, src_p, None, fuel)?
        } else {
            pv
        };
        let put_target = crate::java::jdk_invoke_target(
            cx,
            &mut low.ssa,
            "Ljava/util/Map;",
            "put",
            "(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;",
        )
        .ok_or_else(|| Unverified::NoLowering("Map.put".into()))?;
        low.ssa
            .emit(
                DraftOp::Invoke {
                    dst: None,
                    kind: InvokeKind::Interface,
                    target: put_target,
                    args: vec![del_val, name_v, val_arg],
                },
                None,
                fuel,
            )
            .map_err(ssa_to_unverified)?;
    } else {
        return Err(Unverified::NoLowering(
            "delegated setter setValue method not found".into(),
        ));
    }
    low.ssa
        .terminate_return(None, None)
        .map_err(ssa_to_unverified)?;
    low.ssa.finish(fuel).map_err(ssa_to_unverified)
}

/// Lowers a Kotlin property setter (custom `prop.set_body`, delegated setter, or default setter).
#[allow(clippy::too_many_arguments)]
fn lower_property_setter<'a>(
    cx: &'a JavaUnitCx<'a>,
    kp: &KotlinProgram,
    class: &'a ClassAst,
    kc: &'a KotlinClassDecl,
    prop: &'a PropertyAst,
    m: &'a MethodAst,
    lambda_tasks: &mut Vec<PendingLambda<'a>>,
    fuel: &mut Fuel,
) -> Result<LoweredMethod, Unverified> {
    let symbols = cx.symbols();
    let method_is_static = m.access.is_static();
    let field_is_static = prop.field.map_or(method_is_static, |fid| {
        is_field_static(cx, fid, method_is_static)
    });
    let p_tid = symbols
        .get_method(m.id)
        .and_then(|ms| symbols.get_proto(ms.proto))
        .and_then(|pr| pr.params.first().copied());
    let p_hint = p_tid.map_or_else(
        || type_hint_of_jtype(symbols, &prop.ty.ty),
        |t| type_hint_of_type_id(symbols, t),
    );
    if let Some(body) = &prop.set_body {
        let mut ssa = SsaBuilder::new(m.id, m.body.locals.len() as u32 + 64);
        let this_v =
            (!method_is_static).then(|| ssa.add_param(TypeHint::Exact(class.ty), Some(class.ty)));
        let pv = ssa.add_param(p_hint, p_tid);
        let mut low = MethodLowerer::new_kotlin(
            cx,
            class,
            JType::VOID,
            &body.locals,
            ssa,
            this_v,
            None,
            lambda_tasks,
        );
        low.backing_field = prop.field;
        low.backing_is_static = field_is_static;
        let mut param_non_null =
            prop.ty.null() == dexrs_ast::KNull::NotNull && !matches!(prop.ty.ty, JType::Prim(_));
        if let Some((li, decl)) = body
            .locals
            .iter()
            .enumerate()
            .find(|(_, d)| d.role == dexrs_ast::LocalRole::Param)
        {
            let vk = low.var_of(dexrs_ast::LocalId(li as u32));
            low.ssa.write_var(vk, pv);
            if let Some(kl) = &decl.kotlin {
                param_non_null |=
                    kl.ty.null() == dexrs_ast::KNull::NotNull && !matches!(decl.ty, JType::Prim(_));
            }
        }
        if !m.access.is_private() && param_non_null {
            stmt::emit_param_null_check(&mut low, kp, pv, "<set-?>", fuel)?;
        }
        low.lower_stmts(&body.stmts, fuel)?;
        if low.ssa.current_block().is_some() {
            low.ssa
                .terminate_return(None, None)
                .map_err(ssa_to_unverified)?;
        }
        return low.ssa.finish(fuel).map_err(ssa_to_unverified);
    }

    if prop.delegate.is_some() {
        return lower_delegated_property_setter(
            cx,
            kp,
            class,
            kc,
            prop,
            m,
            method_is_static,
            field_is_static,
            p_tid,
            p_hint,
            lambda_tasks,
            fuel,
        );
    }

    let Some(fid) = prop.field else {
        return Err(Unverified::NoLowering(
            "default setter without backing field".into(),
        ));
    };
    let mut ssa = SsaBuilder::new(m.id, m.body.locals.len() as u32 + 64);
    let this_v =
        (!method_is_static).then(|| ssa.add_param(TypeHint::Exact(class.ty), Some(class.ty)));
    let pv = ssa.add_param(p_hint, p_tid);
    let mut low =
        MethodLowerer::new_kotlin(cx, class, JType::VOID, &[], ssa, this_v, None, lambda_tasks);
    if !m.access.is_private()
        && prop.ty.null() == dexrs_ast::KNull::NotNull
        && !matches!(prop.ty.ty, JType::Prim(_))
    {
        stmt::emit_param_null_check(&mut low, kp, pv, "<set-?>", fuel)?;
    }
    let ek = field_elem_kind(symbols, fid);
    if field_is_static {
        low.ssa
            .emit(
                DraftOp::StaticPut {
                    kind: ek,
                    field: fid,
                    value: pv,
                },
                None,
                fuel,
            )
            .map_err(ssa_to_unverified)?;
    } else {
        let obj =
            this_v.ok_or_else(|| Unverified::NoLowering("instance setter without this".into()))?;
        low.ssa
            .emit(
                DraftOp::InstancePut {
                    kind: ek,
                    obj,
                    field: fid,
                    value: pv,
                },
                None,
                fuel,
            )
            .map_err(ssa_to_unverified)?;
    }
    low.ssa
        .terminate_return(None, None)
        .map_err(ssa_to_unverified)?;
    low.ssa.finish(fuel).map_err(ssa_to_unverified)
}

/// Regenerates a hidden `$default` stub (`KotlinHide::DefaultStub`) from the target function's
/// `KotlinFunDecl` (or patched `KotlinClassDecl::primary`) defaults (§5.2).
fn lower_default_stub<'a>(
    cx: &'a JavaUnitCx<'a>,
    class: &'a ClassAst,
    kc_opt: Option<&'a KotlinClassDecl>,
    stub: &'a MethodAst,
    target_id: MethodId,
    lambda_tasks: &mut Vec<PendingLambda<'a>>,
    fuel: &mut Fuel,
) -> Result<LoweredMethod, Unverified> {
    let symbols = cx.symbols();
    let Some((_, target_ma)) = cx.method_by_id.get(&target_id) else {
        return Err(Unverified::NoLowering("default stub target missing".into()));
    };
    let primary_opt = kc_opt.and_then(|kc| {
        kc.primary
            .as_ref()
            .filter(|p| p.ctor == target_id)
            .map(|p| (kc, p))
    });
    let (kparams, locals, receiver_local, is_suspend) =
        match (target_ma.kotlin.as_deref(), primary_opt) {
            (Some(kd), Some((kc, primary))) => {
                if kd.params.iter().any(|p| p.default.is_some())
                    || !primary.params.iter().any(|p| p.default.is_some())
                {
                    (
                        kd.params.as_slice(),
                        target_ma.body.locals.as_slice(),
                        kd.receiver_local,
                        kd.modifiers.flags.contains(KFlags::SUSPEND),
                    )
                } else {
                    (primary.params.as_slice(), kc.locals.as_slice(), None, false)
                }
            }
            (Some(kd), None) => (
                kd.params.as_slice(),
                target_ma.body.locals.as_slice(),
                kd.receiver_local,
                kd.modifiers.flags.contains(KFlags::SUSPEND),
            ),
            (None, Some((kc, primary))) => {
                (primary.params.as_slice(), kc.locals.as_slice(), None, false)
            }
            (None, None) => {
                return Err(Unverified::NoLowering(
                    "default stub target without kotlin decl".into(),
                ));
            }
        };
    let stub_proto = symbols
        .get_method(stub.id)
        .and_then(|ms| symbols.get_proto(ms.proto))
        .ok_or_else(|| Unverified::NoLowering("default stub proto".into()))?;
    let target_is_instance = !target_ma.access.is_static();
    let stub_is_instance = !stub.access.is_static();

    let mut ssa = SsaBuilder::new(stub.id, locals.len() as u32 + 16);
    let mut stub_params =
        Vec::with_capacity(usize::from(stub_is_instance) + stub_proto.params.len());
    if stub_is_instance {
        stub_params.push(ssa.add_param(TypeHint::Exact(class.ty), Some(class.ty)));
    }
    for &pt in &stub_proto.params {
        stub_params.push(ssa.add_param(type_hint_of_type_id(symbols, pt), Some(pt)));
    }
    let mut low = MethodLowerer::new_kotlin(
        cx,
        class,
        target_ma.ret.clone(),
        locals,
        ssa,
        target_is_instance
            .then(|| stub_params.first().copied())
            .flatten(),
        None,
        lambda_tasks,
    );

    let n_masks = kparams.len().div_ceil(32).max(1);
    let trailing = usize::from(is_suspend) + n_masks + 1;
    let fallback_offset = usize::from(target_is_instance) + usize::from(receiver_local.is_some());
    let offset = stub_params
        .len()
        .checked_sub(kparams.len() + trailing)
        .unwrap_or(fallback_offset);
    if let Some(rl) = receiver_local {
        if let Some(&rv) = stub_params.get(usize::from(target_is_instance)) {
            let rvk = low.var_of(rl);
            low.ssa.write_var(rvk, rv);
        }
    }
    let mut param_vars = Vec::with_capacity(kparams.len());
    for (i, p) in kparams.iter().enumerate() {
        let vk = low.var_of(p.local);
        if let Some(&pv) = stub_params.get(offset + i) {
            low.ssa.write_var(vk, pv);
        }
        param_vars.push(vk);
    }

    // Mask params sit right after the target's params (and `CONT` if suspend).
    let mask_idx = offset + kparams.len() + usize::from(is_suspend);
    let mut mask_vks = Vec::with_capacity(n_masks);
    for m_i in 0..n_masks {
        let Some(&mask_val) = stub_params.get(mask_idx + m_i) else {
            return Err(Unverified::NoLowering("default stub mask param".into()));
        };
        let mask_vk = low.ssa.fresh_temp();
        low.ssa.write_var(mask_vk, mask_val);
        mask_vks.push(mask_vk);
    }

    // For non-final instance target methods (e.g. interface or open class methods), kotlinc emits
    // `if (handler != null) throw new UnsupportedOperationException("Super calls with default arguments not supported in this target, function: <name>")`
    // at the start of the `$default` stub (`docs/KOTLIN.md` §4.5).
    let target_is_non_final = target_is_instance
        && target_ma.kind != MethodKind::Constructor
        && !target_ma.access.is_final()
        && !target_ma.access.is_private()
        && !class.access.is_final();
    if target_is_non_final {
        if let Some(&handler_val) = stub_params.last() {
            let uoe_desc = "Ljava/lang/UnsupportedOperationException;";
            let uoe_ty = symbols
                .lookup_type(uoe_desc)
                .or_else(|| cx.program.symbols().lookup_type(uoe_desc));
            let throw_b = low.ssa.new_block(fuel).map_err(ssa_to_unverified)?;
            let body_b = low.ssa.new_block(fuel).map_err(ssa_to_unverified)?;
            low.ssa
                .terminate_if(Cond::Ne, handler_val, None, throw_b, body_b, None)
                .map_err(ssa_to_unverified)?;
            low.ssa
                .seal_block(throw_b, fuel)
                .map_err(ssa_to_unverified)?;
            low.ssa.switch_to(throw_b);
            let target_name: &str = target_ma
                .kotlin
                .as_deref()
                .map(|kd| kd.name.as_ref())
                .or_else(|| {
                    symbols
                        .get_method(target_id)
                        .and_then(|ms| symbols.get_string(ms.name))
                })
                .unwrap_or("");
            let msg = format!(
                "Super calls with default arguments not supported in this target, function: {target_name}"
            );
            let uoe_target_ty = uoe_ty.unwrap_or_else(|| cx.program.object_type());
            let obj_v = low
                .ssa
                .emit_val(
                    TypeHint::Exact(uoe_target_ty),
                    Some(uoe_target_ty),
                    None,
                    fuel,
                    |dst| DraftOp::NewInstance {
                        dst,
                        ty: uoe_target_ty,
                    },
                )
                .map_err(ssa_to_unverified)?;
            let str_ty = symbols.lookup_type("Ljava/lang/String;");
            let tid = low.ssa.add_str(&msg);
            let msg_v = low
                .ssa
                .emit_const(
                    ConstValue::Text(tid),
                    str_ty.map_or(TypeHint::Ref, TypeHint::Exact),
                    str_ty,
                    None,
                    fuel,
                )
                .map_err(ssa_to_unverified)?;
            let ctor_target = crate::java::jdk_invoke_target(
                cx,
                &mut low.ssa,
                uoe_desc,
                "<init>",
                "(Ljava/lang/String;)V",
            )
            .ok_or_else(|| Unverified::NoLowering("UnsupportedOperationException.<init>".into()))?;
            low.ssa
                .emit(
                    DraftOp::Invoke {
                        dst: None,
                        kind: InvokeKind::Direct,
                        target: ctor_target,
                        args: vec![obj_v, msg_v],
                    },
                    None,
                    fuel,
                )
                .map_err(ssa_to_unverified)?;
            low.ssa
                .terminate_throw(obj_v, None, fuel)
                .map_err(ssa_to_unverified)?;
            low.ssa
                .seal_block(body_b, fuel)
                .map_err(ssa_to_unverified)?;
            low.ssa.switch_to(body_b);
        }
    }

    for (i, p) in kparams.iter().enumerate() {
        let Some(def_e) = &p.default else {
            continue;
        };
        let Some(&mask_vk) = mask_vks.get(i / 32) else {
            return Err(Unverified::NoLowering("default stub mask word".into()));
        };
        let bit = 1i32.wrapping_shl((i % 32) as u32);
        let mv = low.ssa.read_var(mask_vk, fuel).map_err(ssa_to_unverified)?;
        let bv = low
            .ssa
            .emit_const(
                ConstValue::I32(bit),
                TypeHint::Int32,
                symbols.lookup_type("I"),
                def_e.prov,
                fuel,
            )
            .map_err(ssa_to_unverified)?;
        let masked = low
            .ssa
            .emit_val(
                TypeHint::Int32,
                symbols.lookup_type("I"),
                def_e.prov,
                fuel,
                |dst| DraftOp::Binary {
                    dst,
                    op: BinOp::And,
                    kind: NumKind::Int,
                    lhs: mv,
                    rhs: bv,
                },
            )
            .map_err(ssa_to_unverified)?;
        let then_b = low.ssa.new_block(fuel).map_err(ssa_to_unverified)?;
        let join_b = low.ssa.new_block(fuel).map_err(ssa_to_unverified)?;
        low.ssa
            .terminate_if(Cond::Ne, masked, None, then_b, join_b, def_e.prov)
            .map_err(ssa_to_unverified)?;
        low.ssa
            .seal_block(then_b, fuel)
            .map_err(ssa_to_unverified)?;
        low.ssa.switch_to(then_b);
        let jvm_param_idx = offset.saturating_sub(usize::from(stub_is_instance)) + i;
        let dv = if let Some(&pt) = stub_proto.params.get(jvm_param_idx) {
            lower_expr_to_type_id(&mut low, def_e, pt, fuel)?
        } else {
            lower_expr_to_type(&mut low, def_e, &p.ty.ty, fuel)?
        };
        if let Some(&vk) = param_vars.get(i) {
            low.ssa.write_var(vk, dv);
        }
        if low.ssa.current_block().is_some() {
            low.ssa
                .terminate_goto(join_b, def_e.prov)
                .map_err(ssa_to_unverified)?;
        }
        low.ssa
            .seal_block(join_b, fuel)
            .map_err(ssa_to_unverified)?;
        low.ssa.switch_to(join_b);
    }

    // Call `target_id` with updated arguments.
    let mut call_args = Vec::new();
    for i in 0..offset {
        if let Some(&v) = stub_params.get(i) {
            call_args.push(v);
        }
    }
    for &vk in &param_vars {
        call_args.push(low.ssa.read_var(vk, fuel).map_err(ssa_to_unverified)?);
    }
    if is_suspend {
        if let Some(&cv) = stub_params.get(offset + kparams.len()) {
            call_args.push(cv);
        }
    }
    let kind = if target_ma.kind == MethodKind::Constructor {
        InvokeKind::Direct
    } else if target_is_instance {
        if target_ma.access.is_private() {
            InvokeKind::Direct
        } else if class.kind.is_interface() {
            InvokeKind::Interface
        } else {
            InvokeKind::Virtual
        }
    } else {
        InvokeKind::Static
    };
    let ret_tid = stub_proto.ret;
    if symbols.prim(ret_tid) == Some(Prim::Void) {
        low.ssa
            .emit(
                DraftOp::Invoke {
                    dst: None,
                    kind,
                    target: InvokeTarget::Method(target_id),
                    args: call_args,
                },
                None,
                fuel,
            )
            .map_err(ssa_to_unverified)?;
        low.ssa
            .terminate_return(None, None)
            .map_err(ssa_to_unverified)?;
    } else {
        let rv = low
            .ssa
            .emit_val(
                type_hint_of_type_id(symbols, ret_tid),
                Some(ret_tid),
                None,
                fuel,
                |dst| DraftOp::Invoke {
                    dst: Some(dst),
                    kind,
                    target: InvokeTarget::Method(target_id),
                    args: call_args,
                },
            )
            .map_err(ssa_to_unverified)?;
        low.ssa
            .terminate_return(Some(rv), None)
            .map_err(ssa_to_unverified)?;
    }
    low.ssa.finish(fuel).map_err(ssa_to_unverified)
}

/// Regenerates a `@JvmStatic` proxy method forwarding to `Companion.<method>(args)` (§5.2).
fn lower_jvm_static_proxy<'a>(
    cx: &'a JavaUnitCx<'a>,
    class: &'a ClassAst,
    proxy: &'a MethodAst,
    fuel: &mut Fuel,
) -> Result<LoweredMethod, Unverified> {
    let symbols = cx.symbols();
    let Some(comp_cid) = class.kotlin.as_deref().and_then(|kc| kc.companion) else {
        return Err(Unverified::NoLowering(
            "JvmStaticProxy without companion".into(),
        ));
    };
    let comp_def = cx
        .program
        .get_class_by_id(comp_cid)
        .ok_or_else(|| Unverified::NoLowering("JvmStaticProxy companion class".into()))?;
    let proxy_sym = symbols
        .get_method(proxy.id)
        .ok_or_else(|| Unverified::NoLowering("JvmStaticProxy sym".into()))?;
    let proxy_proto = symbols
        .get_proto(proxy_sym.proto)
        .ok_or_else(|| Unverified::NoLowering("JvmStaticProxy proto".into()))?;
    let target = comp_def
        .methods
        .iter()
        .find(|m| {
            symbols
                .get_method(m.id)
                .is_some_and(|ms| ms.name == proxy_sym.name && ms.proto == proxy_sym.proto)
        })
        .ok_or_else(|| Unverified::NoLowering("JvmStaticProxy target".into()))?;
    let comp_field = cx
        .program
        .get_class_by_id(class.id)
        .and_then(|d| {
            d.fields.iter().find(|f| {
                f.access.is_static()
                    && symbols
                        .get_field(f.id)
                        .is_some_and(|fs| fs.ty == comp_def.ty)
            })
        })
        .ok_or_else(|| Unverified::NoLowering("JvmStaticProxy Companion field".into()))?;

    let mut ssa = SsaBuilder::new(proxy.id, 16);
    let mut pvals = Vec::with_capacity(proxy_proto.params.len());
    for &pt in &proxy_proto.params {
        pvals.push(ssa.add_param(type_hint_of_type_id(symbols, pt), Some(pt)));
    }
    let comp_v = ssa
        .emit_val(
            TypeHint::Exact(comp_def.ty),
            Some(comp_def.ty),
            None,
            fuel,
            |dst| DraftOp::StaticGet {
                dst,
                kind: ElemKind::Object,
                field: FieldTarget::Field(comp_field.id),
            },
        )
        .map_err(ssa_to_unverified)?;
    let mut argv = vec![comp_v];
    argv.extend(pvals);
    let ret_tid = proxy_proto.ret;
    if symbols.prim(ret_tid) == Some(Prim::Void) {
        ssa.emit(
            DraftOp::Invoke {
                dst: None,
                kind: InvokeKind::Virtual,
                target: InvokeTarget::Method(target.id),
                args: argv,
            },
            None,
            fuel,
        )
        .map_err(ssa_to_unverified)?;
        ssa.terminate_return(None, None)
            .map_err(ssa_to_unverified)?;
    } else {
        let rv = ssa
            .emit_val(
                type_hint_of_type_id(symbols, ret_tid),
                Some(ret_tid),
                None,
                fuel,
                |dst| DraftOp::Invoke {
                    dst: Some(dst),
                    kind: InvokeKind::Virtual,
                    target: InvokeTarget::Method(target.id),
                    args: argv,
                },
            )
            .map_err(ssa_to_unverified)?;
        ssa.terminate_return(Some(rv), None)
            .map_err(ssa_to_unverified)?;
    }
    let _ = (lower_expr_to_type_id, DraftVal::index);
    ssa.finish(fuel).map_err(ssa_to_unverified)
}

const MAX_NORM_DEPTH: usize = 64;

fn zero_lit_for_type_id(symbols: &dexrs_model::Symbols, tid: TypeId) -> Expr {
    match symbols.prim(tid) {
        Some(Prim::Boolean) => Expr::lit(Literal::Bool(false), JType::BOOLEAN),
        Some(Prim::Byte) => Expr::lit(Literal::Byte(0), JType::BYTE),
        Some(Prim::Short) => Expr::lit(Literal::Short(0), JType::SHORT),
        Some(Prim::Char) => Expr::lit(Literal::Char(0), JType::CHAR),
        Some(Prim::Int) => Expr::lit(Literal::Int(0), JType::INT),
        Some(Prim::Long) => Expr::lit(Literal::Long(0), JType::LONG),
        Some(Prim::Float) => Expr::lit(Literal::Float(0), JType::FLOAT),
        Some(Prim::Double) => Expr::lit(Literal::Double(0), JType::DOUBLE),
        Some(Prim::Void) | None => Expr::lit(Literal::Null, JType::Null),
    }
}

fn omitted_default_ctor_match(
    program: &Program<'_>,
    kp: &KotlinProgram,
    ctor: MethodId,
    has_outer: bool,
    args_len: usize,
) -> Option<(MethodId, usize, Vec<TypeId>)> {
    let symbols = program.symbols();
    let ms = symbols.get_method(ctor)?;
    let pr = symbols.get_proto(ms.proto)?;
    let provided = usize::from(has_outer) + args_len;
    if provided >= pr.params.len() {
        return None;
    }
    let (def_mid, n_masks) =
        expr::find_default_ctor_stub(program, Some(kp), ms.class, ctor, &pr.params)?;
    Some((def_mid, n_masks, pr.params.to_vec()))
}

fn stmts_need_default_ctor_norm(
    program: &Program<'_>,
    kp: &KotlinProgram,
    stmts: &[Stmt],
    depth: usize,
) -> bool {
    if depth >= MAX_NORM_DEPTH {
        return false;
    }
    for s in stmts {
        if let Stmt::CtorCall {
            outer,
            ctor: Some(c),
            args,
            ..
        } = s
        {
            if omitted_default_ctor_match(program, kp, *c, outer.is_some(), args.len()).is_some() {
                return true;
            }
        }
        let mut found = false;
        dexrs_idioms::walk::stmt_parts(s, &mut |part| {
            if !found {
                match part {
                    dexrs_idioms::walk::Part::Expr(e) => {
                        found = expr_needs_default_ctor_norm(program, kp, e, depth + 1);
                    }
                    dexrs_idioms::walk::Part::Stmts(ss) => {
                        found = stmts_need_default_ctor_norm(program, kp, ss, depth + 1);
                    }
                }
            }
        });
        if found {
            return true;
        }
    }
    false
}

fn expr_needs_default_ctor_norm(
    program: &Program<'_>,
    kp: &KotlinProgram,
    e: &Expr,
    depth: usize,
) -> bool {
    if depth >= MAX_NORM_DEPTH {
        return false;
    }
    if let ExprKind::New {
        outer,
        ctor: Some(c),
        args,
        body: None,
        ..
    } = &e.kind
    {
        if omitted_default_ctor_match(program, kp, *c, outer.is_some(), args.len()).is_some() {
            return true;
        }
    }
    let mut found = false;
    dexrs_idioms::walk::expr_parts(e, &mut |part| {
        if !found {
            match part {
                dexrs_idioms::walk::Part::Expr(c) => {
                    found = expr_needs_default_ctor_norm(program, kp, c, depth + 1);
                }
                dexrs_idioms::walk::Part::Stmts(ss) => {
                    found = stmts_need_default_ctor_norm(program, kp, ss, depth + 1);
                }
            }
        }
    });
    found
}

fn kc_needs_default_ctor_norm(
    program: &Program<'_>,
    kp: &KotlinProgram,
    kc: &KotlinClassDecl,
) -> bool {
    if let Some(primary) = &kc.primary {
        for p in &primary.params {
            if let Some(def) = &p.default {
                if expr_needs_default_ctor_norm(program, kp, def, 0) {
                    return true;
                }
            }
        }
        if let Some(deleg) = &primary.delegation {
            for a in deleg {
                if expr_needs_default_ctor_norm(program, kp, a, 0) {
                    return true;
                }
            }
        }
    }
    for prop in &kc.properties {
        if prop
            .init
            .as_ref()
            .is_some_and(|e| expr_needs_default_ctor_norm(program, kp, e, 0))
            || prop
                .delegate
                .as_ref()
                .is_some_and(|e| expr_needs_default_ctor_norm(program, kp, e, 0))
            || prop
                .get_body
                .as_ref()
                .is_some_and(|b| stmts_need_default_ctor_norm(program, kp, &b.stmts, 0))
            || prop
                .set_body
                .as_ref()
                .is_some_and(|b| stmts_need_default_ctor_norm(program, kp, &b.stmts, 0))
        {
            return true;
        }
    }
    for item in &kc.init_order {
        if let KInit::Block(ss) = item {
            if stmts_need_default_ctor_norm(program, kp, ss, 0) {
                return true;
            }
        }
    }
    false
}

fn normalise_default_ctors_in_kc(
    program: &Program<'_>,
    kp: &KotlinProgram,
    kc: &mut KotlinClassDecl,
) {
    if let Some(primary) = &mut kc.primary {
        for p in &mut primary.params {
            if let Some(def) = &mut p.default {
                normalise_default_ctors_in_expr(program, kp, def, 0);
            }
        }
        if let Some(deleg) = &mut primary.delegation {
            for a in deleg {
                normalise_default_ctors_in_expr(program, kp, a, 0);
            }
        }
    }
    for prop in &mut kc.properties {
        if let Some(e) = &mut prop.init {
            normalise_default_ctors_in_expr(program, kp, e, 0);
        }
        if let Some(e) = &mut prop.delegate {
            normalise_default_ctors_in_expr(program, kp, e, 0);
        }
        if let Some(b) = &mut prop.get_body {
            normalise_default_ctors_in_stmts(program, kp, &mut b.stmts, 0);
        }
        if let Some(b) = &mut prop.set_body {
            normalise_default_ctors_in_stmts(program, kp, &mut b.stmts, 0);
        }
    }
    for item in &mut kc.init_order {
        if let KInit::Block(ss) = item {
            normalise_default_ctors_in_stmts(program, kp, ss, 0);
        }
    }
}

fn normalise_default_ctors_in_stmts(
    program: &Program<'_>,
    kp: &KotlinProgram,
    stmts: &mut [Stmt],
    depth: usize,
) {
    if depth >= MAX_NORM_DEPTH {
        return;
    }
    let symbols = program.symbols();
    for s in stmts {
        dexrs_idioms::walk::stmt_parts_mut(s, &mut |part| match part {
            dexrs_idioms::walk::PartMut::Expr(e) => {
                normalise_default_ctors_in_expr(program, kp, e, depth + 1);
            }
            dexrs_idioms::walk::PartMut::Stmts(ss) => {
                normalise_default_ctors_in_stmts(program, kp, ss, depth + 1);
            }
            dexrs_idioms::walk::PartMut::Stmt(st) => {
                normalise_default_ctors_in_stmts(program, kp, std::slice::from_mut(st), depth + 1);
            }
        });
        if let Stmt::CtorCall {
            outer,
            ctor: Some(c),
            args,
            ..
        } = s
        {
            if let Some((def_mid, n_masks, prefix_params)) =
                omitted_default_ctor_match(program, kp, *c, outer.is_some(), args.len())
            {
                let base = usize::from(outer.is_some());
                let n_kparams = prefix_params.len().saturating_sub(base);
                let provided = args.len();
                let mut masks = vec![0i32; n_masks];
                for k_idx in provided..n_kparams {
                    if let Some(slot) = masks.get_mut(k_idx / 32) {
                        *slot |= 1i32.wrapping_shl((k_idx % 32) as u32);
                    }
                    if let Some(&pt) = prefix_params.get(base + k_idx) {
                        args.push(zero_lit_for_type_id(symbols, pt));
                    }
                }
                for m in masks {
                    args.push(Expr::lit(Literal::Int(m), JType::INT));
                }
                args.push(Expr::lit(Literal::Null, JType::Null));
                *c = def_mid;
            }
        }
    }
}

fn normalise_default_ctors_in_expr(
    program: &Program<'_>,
    kp: &KotlinProgram,
    e: &mut Expr,
    depth: usize,
) {
    if depth >= MAX_NORM_DEPTH {
        return;
    }
    dexrs_idioms::walk::expr_parts_mut(e, &mut |part| match part {
        dexrs_idioms::walk::PartMut::Expr(c) => {
            normalise_default_ctors_in_expr(program, kp, c, depth + 1);
        }
        dexrs_idioms::walk::PartMut::Stmts(ss) => {
            normalise_default_ctors_in_stmts(program, kp, ss, depth + 1);
        }
        dexrs_idioms::walk::PartMut::Stmt(st) => {
            normalise_default_ctors_in_stmts(program, kp, std::slice::from_mut(st), depth + 1);
        }
    });
    if let ExprKind::Lambda {
        body: LambdaBody::Block(ss),
        ..
    } = &mut e.kind
    {
        normalise_default_ctors_in_stmts(program, kp, ss, depth + 1);
    }
    let matched = if let ExprKind::New {
        outer,
        ctor: Some(c),
        args,
        body: None,
        ..
    } = &e.kind
    {
        omitted_default_ctor_match(program, kp, *c, outer.is_some(), args.len())
            .map(|(def_mid, n_masks, prefix_params)| (*c, def_mid, n_masks, prefix_params))
    } else {
        None
    };
    if let Some((orig_ctor, def_mid, n_masks, prefix_params)) = matched {
        let prov = e.prov;
        let ty = e.ty.clone();
        let owned = std::mem::replace(e, Expr::lit(Literal::Null, JType::Null));
        let ExprKind::New {
            outer,
            ty: new_ty,
            args,
            ..
        } = owned.kind
        else {
            *e = owned;
            return;
        };
        let base = usize::from(outer.is_some());
        let n_kparams = prefix_params.len().saturating_sub(base);
        let provided = args.len();
        let mut masks = vec![0i32; n_masks];
        for k_idx in provided..n_kparams {
            if let Some(slot) = masks.get_mut(k_idx / 32) {
                *slot |= 1i32.wrapping_shl((k_idx % 32) as u32);
            }
        }
        let kargs: Vec<KArg> = args
            .into_iter()
            .enumerate()
            .map(|(i, value)| KArg {
                param: i as u32,
                name: None,
                value,
            })
            .collect();
        *e = Expr::new(
            ExprKind::KNew(Box::new(KNew {
                outer: outer.map(|o| *o),
                ty: new_ty,
                ctor: orig_ctor,
                args: kargs,
                default: Some(DefaultCall {
                    stub: def_mid,
                    masks,
                }),
            })),
            ty,
            prov,
        );
    }
}

/// The value whose being non-zero sends control along the edge into slot `slot` of the
/// predecessors of `blk` (block `bi`): the operand of an `If` against `0` when the slot is its
/// taken edge. A block both of whose edges lead here has two slots, `then` first
/// ([`CanonIr::rebuild_indices`]).
fn true_edge_of(c: &CanonIr, blk: &CanonBlock, bi: usize, slot: usize) -> Option<CanonValueId> {
    let edge = blk.preds.get(slot).filter(|p| !p.is_catch)?;
    let CanonTerm::If {
        pred: CanonPred::Int(cond @ (Cond::Eq | Cond::Ne)),
        lhs: CanonOperand::Val(tv),
        rhs: CanonOperand::Const(CanonConst::I32(0)),
        then_,
        else_,
    } = &c.blocks.get(edge.block.index())?.term
    else {
        return None;
    };
    let earlier = blk.preds.iter().take(slot).any(|p| p == edge);
    let is_then = then_.index() == bi && !earlier;
    if !is_then && else_.index() != bi {
        return None;
    }
    (is_then == (*cond == Cond::Ne)).then_some(*tv)
}

/// Sound dominator-based redundant `CheckCast` elimination on [`CanonIr`].
///
/// If every path from entry to a `CheckCast { dst, obj: Val(x), ty: T2 }` has already either:
/// - taken the unique-predecessor true-edge of `InstanceOf(x, T1)` (with `T1 <= T2`), or
/// - completed a dominating `v = CheckCast(x, T1)` (with `T1 <= T2`, without intervening catch
///   split to the dominated block),
///
/// then the dominated `CheckCast` cannot throw and is an identity (`dst -> witness`, where
/// `witness` is `x` for `InstanceOf` and `v` for a prior `CheckCast`).
///
/// The same holds for a cast of a phi each of whose operands is `null` or a value the edge it
/// comes along has tested (`y as? T` leaves `phi(null, y)` with `y` on the true edge of
/// `y is T`): kotlinc writes the cast after the join, and d8 drops it.
///
/// With `null_checks`, a `NullCheck(x)` is removed the same way when `x` is known non-null
/// where it stands: every path to it has taken the non-null edge of a test of `x` against
/// `null` or the true edge of an `InstanceOf(x, ..)`, or has completed an instruction that
/// dereferences or null-checks `x`. The parameter checks the lowering adds at the entry prove
/// nothing here: a check the body makes itself must stay where the reference has it. The caller
/// asks for this only once §3.10 D6(a) has compared the entry checks.
fn eliminate_dominated_checks(
    c: &mut CanonIr,
    program: &Program<'_>,
    null_checks: bool,
    fuel: &mut Fuel,
) -> Option<()> {
    enum WalkStep {
        Enter {
            block: usize,
            extra_facts: Vec<(CanonValueId, TypeId, CanonValueId)>,
            extra_non_null: Vec<CanonValueId>,
        },
        Leave {
            restore_len: usize,
            restore_non_null: usize,
        },
    }
    let has_cast = c.blocks.iter().any(|b| {
        b.insts.iter().any(|i| match i.op {
            CanonOp::CheckCast { .. } => true,
            CanonOp::NullCheck { .. } => null_checks,
            _ => false,
        })
    });
    if !has_cast {
        return Some(());
    }
    c.rebuild_indices_fueled(fuel)?;
    let n = c.blocks.len();
    if n == 0 {
        return Some(());
    }

    // 1. Compute RPO (iterative DFS from `c.entry`).
    let mut visited = vec![false; n];
    let mut postorder: Vec<usize> = Vec::with_capacity(n);
    let mut dfs: Vec<(usize, usize)> = vec![(c.entry.index(), 0)];
    if let Some(v) = visited.get_mut(c.entry.index()) {
        *v = true;
    }
    while let Some((b, next_idx)) = dfs.pop() {
        fuel.consume(1).ok()?;
        let Some(blk) = c.blocks.get(b) else {
            continue;
        };
        let mut succs: Vec<usize> = blk
            .term
            .targets()
            .into_iter()
            .map(CanonBlockId::index)
            .collect();
        for cat in &blk.catches {
            succs.push(cat.handler.index());
        }
        if next_idx < succs.len() {
            dfs.push((b, next_idx + 1));
            if let Some(&s) = succs.get(next_idx) {
                if let Some(vis) = visited.get_mut(s) {
                    if !*vis {
                        *vis = true;
                        dfs.push((s, 0));
                    }
                }
            }
        } else {
            postorder.push(b);
        }
    }
    postorder.reverse();
    let rpo_order = postorder;
    let n_rpo = rpo_order.len();
    let mut rpo_of: Vec<Option<usize>> = vec![None; n];
    for (rpo, &b) in rpo_order.iter().enumerate() {
        if let Some(slot) = rpo_of.get_mut(b) {
            *slot = Some(rpo);
        }
    }

    // 2. Cooper-Harvey-Kennedy iterative immediate dominators in RPO index space.
    let mut idom: Vec<Option<usize>> = vec![None; n_rpo];
    if let Some(slot) = idom.first_mut() {
        *slot = Some(0);
    }
    let intersect = |mut b1: usize, mut b2: usize, idom: &[Option<usize>]| -> usize {
        while b1 != b2 {
            while b1 > b2 {
                b1 = idom.get(b1).copied().flatten().unwrap_or(0);
            }
            while b2 > b1 {
                b2 = idom.get(b2).copied().flatten().unwrap_or(0);
            }
        }
        b1
    };
    let mut changed = true;
    while changed {
        changed = false;
        for rpo in 1..n_rpo {
            fuel.consume(1).ok()?;
            let Some(&b) = rpo_order.get(rpo) else {
                continue;
            };
            let Some(blk) = c.blocks.get(b) else {
                continue;
            };
            let mut new_idom: Option<usize> = None;
            for pred in &blk.preds {
                let Some(p_rpo) = rpo_of.get(pred.block.index()).copied().flatten() else {
                    continue;
                };
                if idom.get(p_rpo).copied().flatten().is_none() {
                    continue;
                }
                new_idom = Some(match new_idom {
                    None => p_rpo,
                    Some(cur) => intersect(p_rpo, cur, &idom),
                });
            }
            if let Some(ni) = new_idom {
                if idom.get(rpo).copied().flatten() != Some(ni) {
                    if let Some(slot) = idom.get_mut(rpo) {
                        *slot = Some(ni);
                    }
                    changed = true;
                }
            }
        }
    }

    let mut dom_children: Vec<Vec<usize>> = vec![Vec::new(); n];
    for rpo in 1..n_rpo {
        if let (Some(&b), Some(p_rpo)) = (rpo_order.get(rpo), idom.get(rpo).copied().flatten()) {
            if let Some(&p) = rpo_order.get(p_rpo) {
                if let Some(ch) = dom_children.get_mut(p) {
                    ch.push(b);
                }
            }
        }
    }

    // 3. Index `InstanceOf { dst, obj: Val(x), ty }` and single-pred true-edge facts.
    let mut io_defs: HashMap<CanonValueId, (CanonValueId, TypeId), FxBuildHasher> =
        HashMap::with_hasher(FxBuildHasher);
    for blk in &c.blocks {
        for inst in &blk.insts {
            if let CanonOp::InstanceOf {
                dst,
                obj: CanonOperand::Val(x),
                ty,
            } = inst.op
            {
                io_defs.insert(dst, (x, ty));
            }
        }
    }
    let mut edge_fact: Vec<Option<(CanonValueId, TypeId)>> = vec![None; n];
    for (pi, pblk) in c.blocks.iter().enumerate() {
        let true_target = match &pblk.term {
            CanonTerm::If {
                pred: CanonPred::Int(Cond::Ne),
                lhs: CanonOperand::Val(tv),
                rhs: CanonOperand::Const(CanonConst::I32(0)),
                then_,
                ..
            } => Some((*tv, then_.index())),
            CanonTerm::If {
                pred: CanonPred::Int(Cond::Eq),
                lhs: CanonOperand::Val(tv),
                rhs: CanonOperand::Const(CanonConst::I32(0)),
                else_,
                ..
            } => Some((*tv, else_.index())),
            _ => None,
        };
        if let Some((tv, target)) = true_target {
            if let Some(&(x, ty)) = io_defs.get(&tv) {
                if let Some(tblk) = c.blocks.get(target) {
                    if let [only_pred] = tblk.preds.as_slice() {
                        if !only_pred.is_catch && only_pred.block.index() == pi {
                            if let Some(slot) = edge_fact.get_mut(target) {
                                *slot = Some((x, ty));
                            }
                        }
                    }
                }
            }
        }
    }

    // The value the only edge into a block tested to be non-null.
    let mut edge_non_null: Vec<Option<CanonValueId>> = vec![None; n];
    if null_checks {
        for (bi, blk) in c.blocks.iter().enumerate() {
            if let ([only], Some(slot)) = (blk.preds.as_slice(), edge_non_null.get_mut(bi)) {
                if !only.is_catch && bi != c.entry.index() {
                    *slot = true_edge_of(c, blk, bi, 0);
                }
            }
        }
    }

    // The phis that merge only values known non-null on their own edges: `x ?: new C()` leaves
    // `phi(x, new C())` with `x` on its non-null edge.
    let mut non_null_phis: Vec<CanonValueId> = Vec::new();
    if null_checks {
        let mut fresh: BTreeSet<CanonValueId> = BTreeSet::new();
        for inst in c.blocks.iter().flat_map(|b| &b.insts) {
            fuel.consume(1).ok()?;
            if let CanonOp::NewInstance { dst, .. } | CanonOp::NewArray { dst, .. } = inst.op {
                fresh.insert(dst);
            }
        }
        for (bi, blk) in c.blocks.iter().enumerate() {
            for phi in &blk.phis {
                fuel.consume(phi.args.len() as u64).ok()?;
                let ok = !phi.args.is_empty()
                    && phi.args.len() == blk.preds.len()
                    && phi.args.iter().enumerate().all(|(slot, arg)| match arg {
                        CanonOperand::Val(v) => {
                            fresh.contains(v)
                                || true_edge_of(c, blk, bi, slot) == Some(*v)
                                || blk.preds.get(slot).is_some_and(|p| {
                                    !p.is_catch
                                        && edge_non_null.get(p.block.index()).copied().flatten()
                                            == Some(*v)
                                })
                        }
                        CanonOperand::Const(k) => {
                            matches!(k, CanonConst::Str(_) | CanonConst::Class(_))
                        }
                    });
                if ok {
                    non_null_phis.push(phi.dst);
                }
            }
        }
    }

    // The types the non-null operands of each phi were tested for on their edges, for the phis
    // where every operand is `null` or tested.
    let mut phi_types: HashMap<CanonValueId, Vec<TypeId>, FxBuildHasher> =
        HashMap::with_hasher(FxBuildHasher);
    for (bi, blk) in c.blocks.iter().enumerate() {
        fuel.consume(blk.phis.len() as u64).ok()?;
        for phi in &blk.phis {
            let mut types = Vec::new();
            let all_tested = phi.args.len() == blk.preds.len()
                && phi.args.iter().enumerate().all(|(slot, arg)| match arg {
                    CanonOperand::Const(CanonConst::I32(0)) => true,
                    CanonOperand::Val(v) => {
                        let tested = blk.preds.get(slot).and_then(|p| {
                            let on_edge = true_edge_of(c, blk, bi, slot)
                                .and_then(|tv| io_defs.get(&tv).copied());
                            on_edge
                                .filter(|(x, _)| x == v)
                                .or_else(|| {
                                    edge_fact
                                        .get(p.block.index())
                                        .copied()
                                        .flatten()
                                        .filter(|(x, _)| x == v)
                                })
                                .map(|(_, ty)| ty)
                        });
                        types.extend(tested);
                        tested.is_some()
                    }
                    CanonOperand::Const(_) => false,
                });
            if all_tested && !types.is_empty() {
                phi_types.insert(phi.dst, types);
            }
        }
    }

    // 4. Preorder walk of the dominator tree eliminating redundant `CheckCast`s.
    let mut aliases: HashMap<CanonValueId, CanonValueId, FxBuildHasher> =
        HashMap::with_hasher(FxBuildHasher);
    let resolve_val = |mut v: CanonValueId,
                       aliases: &HashMap<CanonValueId, CanonValueId, FxBuildHasher>|
     -> CanonValueId {
        for _ in 0..32 {
            if let Some(&next) = aliases.get(&v) {
                if next == v {
                    break;
                }
                v = next;
            } else {
                break;
            }
        }
        v
    };
    let find_proven = |proven: &[(CanonValueId, TypeId, CanonValueId)],
                       x: CanonValueId,
                       target_ty: TypeId|
     -> Option<CanonValueId> {
        proven.iter().rev().find_map(|&(px, pt, witness)| {
            (px == x && (pt == target_ty || program.is_subtype(pt, target_ty) == Subtype::Yes))
                .then_some(witness)
        })
    };

    let mut proven: Vec<(CanonValueId, TypeId, CanonValueId)> = Vec::new();
    let mut non_null: Vec<CanonValueId> = non_null_phis;
    let mut stack: Vec<WalkStep> = vec![WalkStep::Enter {
        block: c.entry.index(),
        extra_facts: Vec::new(),
        extra_non_null: Vec::new(),
    }];

    while let Some(step) = stack.pop() {
        fuel.consume(1).ok()?;
        match step {
            WalkStep::Leave {
                restore_len,
                restore_non_null,
            } => {
                proven.truncate(restore_len);
                non_null.truncate(restore_non_null);
            }
            WalkStep::Enter {
                block,
                extra_facts,
                extra_non_null,
            } => {
                let restore_len = proven.len();
                let restore_non_null = non_null.len();
                proven.extend(extra_facts);
                non_null.extend(extra_non_null);
                if let Some((x, ty)) = edge_fact.get(block).copied().flatten() {
                    let rx = resolve_val(x, &aliases);
                    proven.push((rx, ty, rx));
                    non_null.push(rx);
                }
                if let Some(x) = edge_non_null.get(block).copied().flatten() {
                    non_null.push(resolve_val(x, &aliases));
                }
                let pre_block_non_null = non_null.len();
                let pre_block_len = proven.len();
                let mut block_facts: Vec<(CanonValueId, TypeId, CanonValueId)> = Vec::new();
                let mut i = 0usize;
                while let Some((op, prov)) = c
                    .blocks
                    .get(block)
                    .and_then(|b| b.insts.get(i))
                    .map(|inst| (inst.op.clone(), inst.prov))
                {
                    fuel.consume(1).ok()?;
                    if let CanonOp::CheckCast {
                        dst,
                        obj: CanonOperand::Val(x),
                        ty,
                    } = op
                    {
                        let rx = resolve_val(x, &aliases);
                        let phi_proven = phi_types.get(&rx).is_some_and(|ts| {
                            ts.iter()
                                .all(|&t| t == ty || program.is_subtype(t, ty) == Subtype::Yes)
                        });
                        if let Some(witness) =
                            find_proven(&proven, rx, ty).or_else(|| phi_proven.then_some(rx))
                        {
                            aliases.insert(dst, witness);
                            if let Some(blk_mut) = c.blocks.get_mut(block) {
                                blk_mut.insts.remove(i);
                            }
                            continue;
                        }
                        // When a later redundant `CheckCast(rx, ty)` is eliminated because `rx` is
                        // already proven to have type `<= ty` on this path, replace the eliminated
                        // cast with `rx` itself (the identity `(T) rx -> rx`) rather than with the
                        // dominating cast's `dst`, so callers like `list.add(obj as T)` match
                        // original bytecode `list.add(obj)` while keeping non-eliminated casts
                        // distinct for mutation sensitivity.
                        let fact1 = (rx, ty, rx);
                        let fact2 = (dst, ty, dst);
                        proven.push(fact1);
                        proven.push(fact2);
                        block_facts.push(fact1);
                        block_facts.push(fact2);
                    }
                    if null_checks {
                        if let CanonOp::NullCheck {
                            obj: CanonOperand::Val(x),
                        } = op
                        {
                            if non_null.contains(&resolve_val(x, &aliases)) {
                                if let Some(blk_mut) = c.blocks.get_mut(block) {
                                    blk_mut.insts.remove(i);
                                }
                                continue;
                            }
                        }
                        let is_entry_check = matches!(op, CanonOp::NullCheck { .. })
                            && is_synthetic_param_check_prov(prov);
                        op.for_each_operand(|a| {
                            if let CanonOperand::Val(x) = a {
                                if !is_entry_check && op.dereferences(a) {
                                    non_null.push(resolve_val(*x, &aliases));
                                }
                            }
                        });
                    }
                    i += 1;
                }
                let block_non_null = non_null.split_off(pre_block_non_null);
                // Truncate block-local `CheckCast` facts before pushing children; only pass
                // `block_facts` to children guaranteed to execute after `block`'s `CheckCast`s.
                proven.truncate(pre_block_len);
                stack.push(WalkStep::Leave {
                    restore_len,
                    restore_non_null,
                });

                let block_has_catches = c.blocks.get(block).is_some_and(|b| !b.catches.is_empty());
                if let Some(children) = dom_children.get(block) {
                    for &ch in children.iter().rev() {
                        let inherits_block_facts = !block_has_catches
                            || c.blocks.get(ch).is_some_and(|cb| {
                                matches!(
                                    cb.preds.as_slice(),
                                    [only] if !only.is_catch && only.block.index() == block
                                )
                            });
                        stack.push(WalkStep::Enter {
                            block: ch,
                            extra_facts: if inherits_block_facts {
                                block_facts.clone()
                            } else {
                                Vec::new()
                            },
                            extra_non_null: if inherits_block_facts {
                                block_non_null.clone()
                            } else {
                                Vec::new()
                            },
                        });
                    }
                }
            }
        }
    }

    if !aliases.is_empty() {
        for blk in &mut c.blocks {
            for phi in &mut blk.phis {
                for arg in &mut phi.args {
                    if let CanonOperand::Val(v) = arg {
                        *v = resolve_val(*v, &aliases);
                    }
                }
            }
            for inst in &mut blk.insts {
                inst.op.for_each_operand_mut(|op| {
                    if let CanonOperand::Val(v) = op {
                        *v = resolve_val(*v, &aliases);
                    }
                });
            }
            blk.term.for_each_operand_mut(|op| {
                if let CanonOperand::Val(v) = op {
                    *v = resolve_val(*v, &aliases);
                }
            });
        }
        c.rebuild_indices_fueled(fuel)?;
    }
    Some(())
}

/// Normalises kotlinc's `$default` super-call guard message string
/// `"Super calls with default arguments not supported in this target, function: <name>"` on both
/// sides of a regenerated `DefaultStub` comparison so R8-renamed method names match soundly.
///
/// Restricted strictly to the string argument of an `InvokeKind::Direct`
/// `java.lang.UnsupportedOperationException.<init>(Ljava/lang/String;)V` call initializing the
/// newly allocated `UnsupportedOperationException` thrown by that block, so regular string
/// literals (e.g. default parameter values with the same prefix) are never normalized.
fn normalise_default_stub_super_msg(c: &mut CanonIr, symbols: &dexrs_model::Symbols) {
    const UOE_DESC: &str = "Ljava/lang/UnsupportedOperationException;";
    const PREFIX: &str =
        "Super calls with default arguments not supported in this target, function: ";
    let prefix_u16: std::rc::Rc<[u16]> = PREFIX.encode_utf16().collect();
    for blk in &mut c.blocks {
        let CanonTerm::Throw(CanonOperand::Val(thrown)) = blk.term else {
            continue;
        };
        let creates_uoe = blk.insts.iter().any(|inst| {
            matches!(
                inst.op,
                CanonOp::NewInstance { dst, ty }
                    if dst == thrown && symbols.type_desc(ty) == UOE_DESC
            )
        });
        if !creates_uoe {
            continue;
        }
        for inst in &mut blk.insts {
            let CanonOp::Invoke {
                dst: None,
                kind: CanonInvokeKind::Direct,
                target,
                args,
            } = &mut inst.op
            else {
                continue;
            };
            if args.len() != 2 || args.first() != Some(&CanonOperand::Val(thrown)) {
                continue;
            }
            let is_uoe_init = match target {
                CanonMethod::External {
                    class, name, desc, ..
                } => {
                    symbols.type_desc(*class) == UOE_DESC
                        && name.as_ref() == "<init>"
                        && desc.as_ref() == "(Ljava/lang/String;)V"
                }
                CanonMethod::Defined(mid) | CanonMethod::Raw(mid) => {
                    symbols.get_method(*mid).is_some_and(|ms| {
                        symbols.type_desc(ms.class) == UOE_DESC
                            && symbols.get_string(ms.name) == Some("<init>")
                            && symbols.get_proto(ms.proto).is_some_and(|pr| {
                                pr.params.len() == 1
                                    && pr.params.first().is_some_and(|&t| {
                                        symbols.type_desc(t) == "Ljava/lang/String;"
                                    })
                                    && symbols.type_desc(pr.ret) == "V"
                            })
                    })
                }
                _ => false,
            };
            if !is_uoe_init {
                continue;
            }
            if let Some(CanonOperand::Const(CanonConst::Str(s))) = args.get_mut(1) {
                if s.starts_with(&prefix_u16) {
                    *s = std::rc::Rc::clone(&prefix_u16);
                }
            }
        }
    }
}

/// Returns `true` iff `prov` identifies a synthetic entry parameter null check emitted by
/// [`stmt::emit_param_null_check`] (which always emits in the entry block with `prov = None`,
/// becoming `CanonProv::BlockAt(BlockId(0), CodeUnit(0))`). Source-AST `x!!` / `x as T` carry
/// `CanonProv::Prov(_)` and are never treated as synthetic parameter null checks.
fn is_synthetic_param_check_prov(prov: CanonProv) -> bool {
    match prov {
        CanonProv::BlockAt(bid, at) => bid == BlockId(0) && at == CodeUnit(0),
        CanonProv::Prov(_) | CanonProv::Empty => false,
        #[cfg(test)]
        CanonProv::Static(s) => s == "param-check",
    }
}

/// Collects the parameter indices in `low.ir` for which [`stmt::emit_param_null_check`] emitted a
/// synthetic `checkNotNullParameter` / `checkParameterIsNotNull` call (with `prov == None`) in
/// the entry block.
fn collect_synthetic_param_checks(
    low: &LoweredMethod,
    program: &Program<'_>,
    kp: &KotlinProgram,
) -> BTreeSet<usize> {
    let mut out = BTreeSet::new();
    let symbols = program.symbols();
    let Some(entry_blk) = low.ir.blocks.get(low.ir.entry.index()) else {
        return out;
    };
    for &iid in &entry_blk.insts {
        // Synthetic parameter null checks are always emitted with `prov = None`.
        if low.inst_provs.get(iid.index()).copied().flatten().is_some() {
            continue;
        }
        let Some(inst) = low.ir.inst(iid) else {
            continue;
        };
        let Op::Invoke {
            dst: None,
            kind: InvokeKind::Static,
            target,
            args,
        } = inst.op
        else {
            continue;
        };
        let checked_idx = match target {
            InvokeTarget::Method(mid) => {
                let role = kp.runtime().role_of_method(mid);
                if matches!(
                    role,
                    Some(
                        dexrs_kotlin::RuntimeRole::CheckNotNullParameter
                            | dexrs_kotlin::RuntimeRole::CheckParameterIsNotNull
                    )
                ) {
                    let is_reversed =
                        symbols
                            .get_method(mid)
                            .and_then(|ms| symbols.get_proto(ms.proto))
                            .is_some_and(|pr| {
                                pr.params.len() == 2
                                    && pr.params.first().is_some_and(|&t| {
                                        symbols.type_desc(t) == "Ljava/lang/String;"
                                    })
                                    && pr.params.get(1).is_some_and(|&t| {
                                        symbols.type_desc(t) == "Ljava/lang/Object;"
                                    })
                            });
                    Some(usize::from(is_reversed))
                } else {
                    None
                }
            }
            InvokeTarget::Extern(eid) => low.ir.extern_method(eid).and_then(|em| {
                matches!(
                    &*em.name,
                    "checkNotNullParameter" | "checkParameterIsNotNull"
                )
                .then(|| usize::from(&*em.descriptor == "(Ljava/lang/String;Ljava/lang/Object;)V"))
            }),
            _ => None,
        };
        let Some(arg_idx) = checked_idx else {
            continue;
        };
        if let Some(&v) = low.ir.operands_of(args).get(arg_idx) {
            if let Some(p_idx) = low.ir.params.iter().position(|&p| p == v) {
                out.insert(p_idx);
            }
        }
    }
    out
}

/// §3.10 D6(a) extension for constructors: strips leading R8-removed synthetic parameter null
/// checks on lowered entry (via [`canon::strip_added_param_checks`] when safe, or
/// provenance-gated leading stripping) AND also strips R8-removed synthetic parameter null checks
/// immediately following a leading strict `super(..)` `<init>` call on `this` (which
/// constructor-prologue canonicalisation sinks after `super(..)`).
fn strip_added_param_checks_kotlin(
    canon_l: &mut CanonIr,
    canon_r: &CanonIr,
    program: &Program<'_>,
    calling_class: Option<TypeId>,
    synthetic_checked_params: Option<&BTreeSet<usize>>,
) -> u64 {
    let symbols = program.symbols();
    let Some(entry_r) = canon_r.blocks.get(canon_r.entry.index()) else {
        return 0;
    };
    let mut ref_checked: BTreeSet<usize> = BTreeSet::new();
    for inst in &entry_r.insts {
        if let CanonOp::NullCheck {
            obj: CanonOperand::Val(v),
        } = &inst.op
        {
            if let Some(idx) = canon_r.params.iter().position(|p| p == v) {
                ref_checked.insert(idx);
            }
        }
    }
    let ref_leading = canon::leading_checked_params(canon_r, &entry_r.insts);
    let is_strippable_leading_check = |inst: &CanonInst, idx: usize| -> bool {
        !ref_leading.contains(&idx) && is_synthetic_param_check_prov(inst.prov)
    };
    let is_strippable_post_super_check = |inst: &CanonInst, idx: usize| -> bool {
        !ref_checked.contains(&idx)
            && is_synthetic_param_check_prov(inst.prov)
            && synthetic_checked_params.is_none_or(|allowed| allowed.contains(&idx))
    };

    // Only delegate leading-prefix stripping to `canon::strip_added_param_checks` when every
    // strippable leading `NullCheck(param)` is a genuine synthetic parameter check (never a body
    // `x!!` on a nullable parameter `x: String?`).
    let leading_all_synthetic = canon_l
        .blocks
        .get(canon_l.entry.index())
        .is_some_and(|entry_l| {
            for inst in &entry_l.insts {
                if matches!(
                    inst.op,
                    CanonOp::ContinuationOf { .. } | CanonOp::ComposeMarker { .. }
                ) {
                    continue;
                }
                if let CanonOp::NullCheck {
                    obj: CanonOperand::Val(v),
                } = &inst.op
                {
                    if let Some(idx) = canon_l.params.iter().position(|p| p == v) {
                        if !ref_leading.contains(&idx) && !is_strippable_leading_check(inst, idx) {
                            return false;
                        }
                    }
                    continue;
                }
                break;
            }
            true
        });

    let mut removed = if leading_all_synthetic {
        canon::strip_added_param_checks(canon_l, canon_r)
    } else if let Some(entry_l) = canon_l.blocks.get_mut(canon_l.entry.index()) {
        let mut r = 0u64;
        let mut kept = Vec::with_capacity(entry_l.insts.len());
        let mut prefix = true;
        for inst in std::mem::take(&mut entry_l.insts) {
            if prefix {
                if matches!(
                    inst.op,
                    CanonOp::ContinuationOf { .. } | CanonOp::ComposeMarker { .. }
                ) {
                    kept.push(inst);
                    continue;
                }
                if let CanonOp::NullCheck {
                    obj: CanonOperand::Val(v),
                } = &inst.op
                {
                    if let Some(idx) = canon_l.params.iter().position(|p| p == v) {
                        if is_strippable_leading_check(&inst, idx) {
                            r += 1;
                            continue;
                        }
                        if ref_leading.contains(&idx) {
                            kept.push(inst);
                            continue;
                        }
                    }
                    prefix = false;
                    kept.push(inst);
                    continue;
                }
                prefix = false;
            }
            kept.push(inst);
        }
        entry_l.insts = kept;
        r
    } else {
        0
    };

    let Some(cls_ty) = calling_class else {
        return removed;
    };
    let Some(&this_v) = canon_l.params.first() else {
        return removed;
    };
    let Some(entry_l) = canon_l.blocks.get_mut(canon_l.entry.index()) else {
        return removed;
    };
    let is_strict_super_init = |op: &CanonOp| -> bool {
        let CanonOp::Invoke {
            dst: None,
            kind: CanonInvokeKind::Direct,
            target,
            args,
        } = op
        else {
            return false;
        };
        if args.first() != Some(&CanonOperand::Val(this_v)) {
            return false;
        }
        match target {
            CanonMethod::Defined(mid) | CanonMethod::Raw(mid) => {
                symbols.get_method(*mid).is_some_and(|ms| {
                    ms.class != cls_ty && symbols.get_string(ms.name) == Some("<init>")
                })
            }
            CanonMethod::External { class, name, .. } => *class != cls_ty && &**name == "<init>",
            CanonMethod::Polymorphic { .. } | CanonMethod::CallSite(_) => false,
        }
    };
    // Find leading strict `super(..)` `<init>` call on `this` (never a delegating `this(..)`).
    let Some(super_pos) = entry_l
        .insts
        .iter()
        .position(|inst| is_strict_super_init(&inst.op))
    else {
        return removed;
    };
    // Require every instruction preceding `super_pos` to be strictly a pure constructor prologue:
    // synthetic own-class `InstancePut` on `this`, parameter `NullCheck`s, or pure const/arg
    // setup (`is_pure()`). Reject any arbitrary call or side effect before `super(..)`.
    let is_pure_ctor_prologue_inst = |inst: &CanonInst| -> bool {
        match &inst.op {
            CanonOp::NullCheck {
                obj: CanonOperand::Val(v),
            } => canon_l.params.contains(v),
            CanonOp::InstancePut {
                obj: CanonOperand::Val(ov),
                field: CanonField::Defined(fid) | CanonField::Raw(fid),
                ..
            } if *ov == this_v => {
                symbols.get_field(*fid).map(|fs| fs.class) == Some(cls_ty)
                    && program
                        .field_def(*fid)
                        .and_then(|(cls, fidx)| cls.fields.get(fidx))
                        .is_some_and(|fd| fd.access.is_synthetic())
            }
            op => op.is_pure(),
        }
    };
    if entry_l
        .insts
        .get(..super_pos)
        .is_none_or(|pre| !pre.iter().all(is_pure_ctor_prologue_inst))
    {
        return removed;
    }
    // Only strip synthetic `NullCheck(param)` immediately after `super_pos` (before any
    // non-check instruction or non-synthetic check such as a body `x!!`).
    let mut kept = Vec::with_capacity(entry_l.insts.len());
    let mut in_post_super_checks = false;
    for (i, inst) in std::mem::take(&mut entry_l.insts).into_iter().enumerate() {
        if i == super_pos {
            kept.push(inst);
            in_post_super_checks = true;
            continue;
        }
        if in_post_super_checks {
            if let CanonOp::NullCheck {
                obj: CanonOperand::Val(v),
            } = &inst.op
            {
                if let Some(idx) = canon_l.params.iter().position(|p| p == v) {
                    if is_strippable_post_super_check(&inst, idx) {
                        removed += 1;
                        continue;
                    }
                    if ref_checked.contains(&idx) {
                        kept.push(inst);
                        continue;
                    }
                }
                in_post_super_checks = false;
                kept.push(inst);
                continue;
            }
            in_post_super_checks = false;
        }
        kept.push(inst);
    }
    entry_l.insts = kept;
    removed
}

/// Removes the phi argument slots (and synchronized `preds` entries) in each handler block
/// corresponding to cleared catch edges from `src`.
fn trim_handler_phis_for_cleared_catches(
    c: &mut CanonIr,
    src: CanonBlockId,
    old_catches: &[CanonCatch],
) {
    let mut drop_counts: BTreeMap<CanonBlockId, usize> = BTreeMap::new();
    for ca in old_catches {
        *drop_counts.entry(ca.handler).or_default() += 1;
    }
    for (handler, drop_n) in drop_counts {
        let Some(hb) = c.blocks.get_mut(handler.index()) else {
            continue;
        };
        let mut dropped = 0usize;
        let mut keep = Vec::with_capacity(hb.preds.len());
        for p in &hb.preds {
            if p.block == src && p.is_catch && dropped < drop_n {
                keep.push(false);
                dropped += 1;
            } else {
                keep.push(true);
            }
        }
        if dropped == 0 {
            continue;
        }
        for phi in &mut hb.phis {
            if phi.args.len() == keep.len() {
                let old = std::mem::take(&mut phi.args);
                phi.args = old
                    .into_iter()
                    .zip(keep.iter().copied())
                    .filter_map(|(a, k)| k.then_some(a))
                    .collect();
            }
        }
        let old_preds = std::mem::take(&mut hb.preds);
        hb.preds = old_preds
            .into_iter()
            .zip(keep)
            .filter_map(|(p, k)| k.then_some(p))
            .collect();
    }
}

/// Eliminates dead (0-use) `StaticGet` reads of `kotlin.Unit.INSTANCE` (including R8-renamed
/// `RuntimeRole::Unit` singleton fields) and contracts any resulting empty `Goto` pass-through
/// blocks (such as the tail of a `synchronized` block returning `Unit` after `ImplicitUnitPass`).
fn eliminate_dead_unit_reads(
    c: &mut CanonIr,
    program: &Program<'_>,
    kp: &KotlinProgram,
    fuel: &mut Fuel,
) -> Option<()> {
    let symbols = program.symbols();
    let mut unit_fields: BTreeSet<FieldId> = kp
        .runtime()
        .fields(dexrs_kotlin::RuntimeRole::Unit)
        .into_iter()
        .collect();
    if let Some(ut) = symbols.lookup_type("Lkotlin/Unit;") {
        if let Some(uf) = symbols.lookup_field(ut, "INSTANCE", ut) {
            unit_fields.insert(uf);
        }
    }
    let is_unit_field = |f: &CanonField| -> bool {
        match f {
            CanonField::Defined(fid) | CanonField::Raw(fid) => unit_fields.contains(fid),
            CanonField::External { class, name, .. } => {
                &**name == "INSTANCE" && symbols.type_desc(*class) == "Lkotlin/Unit;"
            }
        }
    };

    let has_unit_sget = c.blocks.iter().any(|b| {
        b.insts
            .iter()
            .any(|i| matches!(&i.op, CanonOp::StaticGet { field, .. } if is_unit_field(field)))
    });
    if !has_unit_sget {
        return Some(());
    }

    // Count all uses of every `CanonValueId`.
    let mut uses = vec![0u32; c.value_count];
    for blk in &c.blocks {
        fuel.consume(1).ok()?;
        for phi in &blk.phis {
            for arg in &phi.args {
                if let CanonOperand::Val(v) = arg {
                    if let Some(u) = uses.get_mut(v.index()) {
                        *u = u.saturating_add(1);
                    }
                }
            }
        }
        for inst in &blk.insts {
            inst.op.for_each_operand(|op| {
                if let CanonOperand::Val(v) = op {
                    if let Some(u) = uses.get_mut(v.index()) {
                        *u = u.saturating_add(1);
                    }
                }
            });
        }
        blk.term.for_each_operand(|op| {
            if let CanonOperand::Val(v) = op {
                if let Some(u) = uses.get_mut(v.index()) {
                    *u = u.saturating_add(1);
                }
            }
        });
    }

    let mut removed_any = false;
    let mut blocks_to_clear_catches: Vec<usize> = Vec::new();
    for (bi, blk) in c.blocks.iter_mut().enumerate() {
        fuel.consume(1).ok()?;
        let before = blk.insts.len();
        blk.insts.retain(|inst| {
            if let CanonOp::StaticGet { dst, field, .. } = &inst.op {
                if is_unit_field(field) && uses.get(dst.index()).copied().unwrap_or(1) == 0 {
                    return false;
                }
            }
            true
        });
        if blk.insts.len() != before {
            removed_any = true;
            if blk.insts.is_empty()
                && !matches!(blk.term, CanonTerm::Throw(_))
                && !blk.catches.is_empty()
            {
                blocks_to_clear_catches.push(bi);
            }
        }
    }
    if !removed_any {
        return Some(());
    }

    // Ensure `preds` are populated before trimming handler phis or pruning unreachable blocks.
    let has_any_phis = c.blocks.iter().any(|b| !b.phis.is_empty());
    if !blocks_to_clear_catches.is_empty() && has_any_phis {
        c.rebuild_indices_fueled(fuel)?;
    }
    for bi in blocks_to_clear_catches {
        let old_catches = c
            .blocks
            .get_mut(bi)
            .map_or_else(Vec::new, |b| std::mem::take(&mut b.catches));
        if has_any_phis {
            trim_handler_phis_for_cleared_catches(c, CanonBlockId(bi as u32), &old_catches);
        }
    }

    // Contract empty, phi-less, exception-less `Goto(next)` blocks where `next` has no phis and
    // no `exception` (pure CFG identity after dead `Unit.INSTANCE` removal).
    let mut contracted = false;
    let n = c.blocks.len();
    let mut redirect: Vec<Option<CanonBlockId>> = vec![None; n];
    for (bi, blk) in c.blocks.iter().enumerate() {
        if blk.phis.is_empty() && blk.exception.is_none() && blk.insts.is_empty() {
            if let CanonTerm::Goto(next) = blk.term {
                if next.index() != bi
                    && c.blocks
                        .get(next.index())
                        .is_some_and(|nb| nb.phis.is_empty() && nb.exception.is_none())
                {
                    if let Some(slot) = redirect.get_mut(bi) {
                        *slot = Some(next);
                        contracted = true;
                    }
                }
            }
        }
    }
    if contracted {
        // Ensure `preds` reflect the current pre-contraction CFG before pruning unreachable blocks.
        if has_any_phis {
            c.rebuild_indices_fueled(fuel)?;
        }
        let resolve_blk = |mut b: CanonBlockId| -> CanonBlockId {
            for _ in 0..32 {
                if let Some(next) = redirect.get(b.index()).copied().flatten() {
                    if next == b {
                        break;
                    }
                    b = next;
                } else {
                    break;
                }
            }
            b
        };
        // As in `simplify_cfg`, a block other blocks jump to does not become the entry.
        let new_entry = resolve_blk(c.entry);
        let entry_i = c.entry.index();
        let is_shared = c.blocks.iter().enumerate().any(|(i, blk)| {
            i != entry_i
                && redirect.get(i).copied().flatten().is_none()
                && (blk.term.targets().into_iter())
                    .chain(blk.catches.iter().map(|ca| ca.handler))
                    .any(|t| resolve_blk(t) == new_entry)
        });
        if !is_shared {
            c.entry = new_entry;
        }
        for blk in &mut c.blocks {
            blk.term.for_each_target_mut(|t| *t = resolve_blk(*t));
            for cat in &mut blk.catches {
                cat.handler = resolve_blk(cat.handler);
            }
        }
        // Prune unreachable blocks and compact `CanonBlockId`s.
        let mut reachable = vec![false; n];
        let mut q = std::collections::VecDeque::new();
        if let Some(r) = reachable.get_mut(c.entry.index()) {
            *r = true;
            q.push_back(c.entry.index());
        }
        while let Some(bi) = q.pop_front() {
            fuel.consume(1).ok()?;
            let Some(blk) = c.blocks.get(bi) else {
                continue;
            };
            for t in blk.term.targets() {
                if let Some(r) = reachable.get_mut(t.index()) {
                    if !*r {
                        *r = true;
                        q.push_back(t.index());
                    }
                }
            }
            for cat in &blk.catches {
                if let Some(r) = reachable.get_mut(cat.handler.index()) {
                    if !*r {
                        *r = true;
                        q.push_back(cat.handler.index());
                    }
                }
            }
        }
        let mut remap: Vec<Option<CanonBlockId>> = vec![None; n];
        let mut new_blocks = Vec::with_capacity(n);
        for (bi, mut blk) in std::mem::take(&mut c.blocks).into_iter().enumerate() {
            if reachable.get(bi).copied().unwrap_or(false) {
                // Trim any phi arms in live successor blocks that still reference pruned blocks
                // so `phi.args.len() == blk.preds.len()` holds after `rebuild_indices_fueled`.
                if !blk.phis.is_empty() {
                    let keep: Vec<bool> = blk
                        .preds
                        .iter()
                        .map(|p| reachable.get(p.block.index()).copied().unwrap_or(false))
                        .collect();
                    if keep.iter().any(|&k| !k) {
                        for phi in &mut blk.phis {
                            if phi.args.len() == keep.len() {
                                let old = std::mem::take(&mut phi.args);
                                phi.args = old
                                    .into_iter()
                                    .zip(keep.iter().copied())
                                    .filter_map(|(a, k)| k.then_some(a))
                                    .collect();
                            }
                        }
                    }
                }
                let nb = CanonBlockId(new_blocks.len() as u32);
                if let Some(slot) = remap.get_mut(bi) {
                    *slot = Some(nb);
                }
                new_blocks.push(blk);
            }
        }
        if let Some(ne) = remap.get(c.entry.index()).copied().flatten() {
            c.entry = ne;
        }
        for blk in &mut new_blocks {
            blk.term.for_each_target_mut(|t| {
                if let Some(nt) = remap.get(t.index()).copied().flatten() {
                    *t = nt;
                }
            });
            for cat in &mut blk.catches {
                if let Some(nh) = remap.get(cat.handler.index()).copied().flatten() {
                    cat.handler = nh;
                }
            }
        }
        c.blocks = new_blocks;
    }
    c.rebuild_indices_fueled(fuel)?;
    Some(())
}

#[cfg(test)]
#[allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    reason = "unit tests"
)]
mod tests {
    use std::rc::Rc;

    use dexrs_ast::Provenance;
    use dexrs_container::Artifact;
    use dexrs_ir::Fuel;
    use dexrs_kotlin::KotlinOptions;
    use dexrs_model::{MethodId, Program, Role};

    use super::*;
    use crate::canon::{CanonBlock, CanonPhi};

    fn test_program_with_framework() -> Program<'static> {
        let fw = Box::leak(Box::new(
            dexrs_decompile::embedded_framework().expect("embedded framework"),
        ));
        let mut prog = Program::new();
        prog.set_framework(fw).unwrap();
        prog.finish().unwrap();
        prog
    }

    fn test_kotlin_basics_program() -> Program<'static> {
        let fw = Box::leak(Box::new(
            dexrs_decompile::embedded_framework().expect("embedded framework"),
        ));
        let mut prog = Program::new();
        prog.set_framework(fw).unwrap();
        for name in ["kotlin-classes.dex", "kotlin-functions.dex"] {
            let path = dexrs_testkit::fixtures_dir().join(name);
            let artifact = Box::leak(Box::new(
                Artifact::open(&path).expect("open kotlin fixture"),
            ));
            let entries = Box::leak(Box::new(artifact.dex_entries().expect("entries")));
            for entry in entries.iter() {
                let dex = entry.open().expect("open dex");
                prog.add_dex_with(
                    &entry.to_string(),
                    dex,
                    Role::Primary,
                    entry.is_art_loadable(),
                )
                .unwrap();
            }
        }
        prog.finish().unwrap();
        prog
    }

    #[test]
    fn dominated_check_cast_eliminates_after_instanceof_across_blocks() {
        let prog = test_program_with_framework();
        let str_ty = prog.symbols().lookup_type("Ljava/lang/String;").unwrap();
        let obj_ty = prog.object_type();
        // b0: v2 = InstanceOf(v1, String); if (v2 == 0) goto b3 else goto b1
        // b1: if (v0 == 0) goto b3 else goto b2  (intervening block; b2 is dominated by b1)
        // b2: v3 = CheckCast(v1, String); return v3
        // b3: return null
        let mut c = CanonIr {
            entry: CanonBlockId(0),
            params: vec![CanonValueId(0), CanonValueId(1)],
            blocks: vec![
                CanonBlock {
                    phis: vec![],
                    exception: None,
                    insts: vec![CanonInst {
                        op: CanonOp::InstanceOf {
                            dst: CanonValueId(2),
                            obj: CanonOperand::Val(CanonValueId(1)),
                            ty: str_ty,
                        },
                        prov: CanonProv::Static("io"),
                    }],
                    term: CanonTerm::If {
                        pred: CanonPred::Int(Cond::Eq),
                        lhs: CanonOperand::Val(CanonValueId(2)),
                        rhs: CanonOperand::Const(CanonConst::I32(0)),
                        then_: CanonBlockId(3),
                        else_: CanonBlockId(1),
                    },
                    term_prov: CanonProv::Static("b0"),
                    catches: vec![],
                    preds: vec![],
                },
                CanonBlock {
                    phis: vec![],
                    exception: None,
                    insts: vec![],
                    term: CanonTerm::If {
                        pred: CanonPred::Int(Cond::Eq),
                        lhs: CanonOperand::Val(CanonValueId(0)),
                        rhs: CanonOperand::Const(CanonConst::I32(0)),
                        then_: CanonBlockId(3),
                        else_: CanonBlockId(2),
                    },
                    term_prov: CanonProv::Static("b1"),
                    catches: vec![],
                    preds: vec![],
                },
                CanonBlock {
                    phis: vec![],
                    exception: None,
                    insts: vec![CanonInst {
                        op: CanonOp::CheckCast {
                            dst: CanonValueId(3),
                            obj: CanonOperand::Val(CanonValueId(1)),
                            ty: str_ty,
                        },
                        prov: CanonProv::Static("cast"),
                    }],
                    term: CanonTerm::Return(Some(CanonOperand::Val(CanonValueId(3)))),
                    term_prov: CanonProv::Static("b2"),
                    catches: vec![],
                    preds: vec![],
                },
                CanonBlock {
                    phis: vec![],
                    exception: None,
                    insts: vec![],
                    term: CanonTerm::Return(Some(CanonOperand::Const(CanonConst::I32(0)))),
                    term_prov: CanonProv::Static("b3"),
                    catches: vec![],
                    preds: vec![],
                },
            ],
            value_count: 4,
            def_block: vec![],
            def_is_entry: vec![],
            value_types: vec![Some(obj_ty), Some(obj_ty), None, Some(str_ty)],
        };
        let mut fuel = Fuel::new(100_000);
        eliminate_dominated_checks(&mut c, &prog, false, &mut fuel).unwrap();
        assert!(
            c.blocks[2].insts.is_empty(),
            "dominated CheckCast in b2 should be eliminated"
        );
        assert_eq!(
            c.blocks[2].term,
            CanonTerm::Return(Some(CanonOperand::Val(CanonValueId(1))))
        );
    }

    #[test]
    fn dominated_check_cast_keeps_cast_when_not_dominated() {
        let prog = test_program_with_framework();
        let str_ty = prog.symbols().lookup_type("Ljava/lang/String;").unwrap();
        let obj_ty = prog.object_type();
        // b0: v2 = InstanceOf(v1, String); if (v2 != 0) goto b1 else goto b2
        // b1: goto b2  (merge block b2 is NOT dominated by the true edge!)
        // b2: v3 = CheckCast(v1, String); return v3
        let mut c = CanonIr {
            entry: CanonBlockId(0),
            params: vec![CanonValueId(0), CanonValueId(1)],
            blocks: vec![
                CanonBlock {
                    phis: vec![],
                    exception: None,
                    insts: vec![CanonInst {
                        op: CanonOp::InstanceOf {
                            dst: CanonValueId(2),
                            obj: CanonOperand::Val(CanonValueId(1)),
                            ty: str_ty,
                        },
                        prov: CanonProv::Static("io"),
                    }],
                    term: CanonTerm::If {
                        pred: CanonPred::Int(Cond::Ne),
                        lhs: CanonOperand::Val(CanonValueId(2)),
                        rhs: CanonOperand::Const(CanonConst::I32(0)),
                        then_: CanonBlockId(1),
                        else_: CanonBlockId(2),
                    },
                    term_prov: CanonProv::Static("b0"),
                    catches: vec![],
                    preds: vec![],
                },
                CanonBlock {
                    phis: vec![],
                    exception: None,
                    insts: vec![],
                    term: CanonTerm::Goto(CanonBlockId(2)),
                    term_prov: CanonProv::Static("b1"),
                    catches: vec![],
                    preds: vec![],
                },
                CanonBlock {
                    phis: vec![],
                    exception: None,
                    insts: vec![CanonInst {
                        op: CanonOp::CheckCast {
                            dst: CanonValueId(3),
                            obj: CanonOperand::Val(CanonValueId(1)),
                            ty: str_ty,
                        },
                        prov: CanonProv::Static("cast"),
                    }],
                    term: CanonTerm::Return(Some(CanonOperand::Val(CanonValueId(3)))),
                    term_prov: CanonProv::Static("b2"),
                    catches: vec![],
                    preds: vec![],
                },
            ],
            value_count: 4,
            def_block: vec![],
            def_is_entry: vec![],
            value_types: vec![Some(obj_ty), Some(obj_ty), None, Some(str_ty)],
        };
        let mut fuel = Fuel::new(100_000);
        eliminate_dominated_checks(&mut c, &prog, false, &mut fuel).unwrap();
        assert_eq!(
            c.blocks[2].insts.len(),
            1,
            "non-dominated CheckCast must be preserved"
        );
    }

    #[test]
    fn dead_unit_read_eliminated_and_empty_goto_contracted() {
        let prog = test_kotlin_basics_program();
        let unit_ty = prog.symbols().lookup_type("Lkotlin/Unit;").unwrap();
        let lift = |_: MethodId| None;
        let kp = dexrs_kotlin::plan(
            &prog,
            &KotlinOptions::default(),
            &lift,
            &mut Fuel::new(500_000),
        );
        let obj_ty = prog.object_type();
        // b0 (catches=[b3]): MonitorEnter(v0); goto b1
        // b1 (catches=[b3]): v1 = StaticGet(Lkotlin/Unit;->INSTANCE) [dead!]; goto b2
        // b2 (catches=[]):   MonitorExit(v0); return
        // b3 (exc=v2):       MonitorExit(v0); throw v2
        let mut c = CanonIr {
            entry: CanonBlockId(0),
            params: vec![CanonValueId(0)],
            blocks: vec![
                CanonBlock {
                    phis: vec![],
                    exception: None,
                    insts: vec![CanonInst {
                        op: CanonOp::MonitorEnter {
                            obj: CanonOperand::Val(CanonValueId(0)),
                        },
                        prov: CanonProv::Static("enter"),
                    }],
                    term: CanonTerm::Goto(CanonBlockId(1)),
                    term_prov: CanonProv::Static("b0"),
                    catches: vec![CanonCatch {
                        ty: None,
                        handler: CanonBlockId(3),
                    }],
                    preds: vec![],
                },
                CanonBlock {
                    phis: vec![],
                    exception: None,
                    insts: vec![CanonInst {
                        op: CanonOp::StaticGet {
                            dst: CanonValueId(1),
                            kind: ElemKind::Object,
                            field: CanonField::External {
                                class: unit_ty,
                                name: Rc::from("INSTANCE"),
                                desc: Rc::from("Lkotlin/Unit;"),
                            },
                        },
                        prov: CanonProv::Static("unit"),
                    }],
                    term: CanonTerm::Goto(CanonBlockId(2)),
                    term_prov: CanonProv::Static("b1"),
                    catches: vec![CanonCatch {
                        ty: None,
                        handler: CanonBlockId(3),
                    }],
                    preds: vec![],
                },
                CanonBlock {
                    phis: vec![],
                    exception: None,
                    insts: vec![CanonInst {
                        op: CanonOp::MonitorExit {
                            obj: CanonOperand::Val(CanonValueId(0)),
                        },
                        prov: CanonProv::Static("exit"),
                    }],
                    term: CanonTerm::Return(None),
                    term_prov: CanonProv::Static("b2"),
                    catches: vec![],
                    preds: vec![],
                },
                CanonBlock {
                    phis: vec![],
                    exception: Some(CanonValueId(2)),
                    insts: vec![CanonInst {
                        op: CanonOp::MonitorExit {
                            obj: CanonOperand::Val(CanonValueId(0)),
                        },
                        prov: CanonProv::Static("exit_exc"),
                    }],
                    term: CanonTerm::Throw(CanonOperand::Val(CanonValueId(2))),
                    term_prov: CanonProv::Static("b3"),
                    catches: vec![],
                    preds: vec![],
                },
            ],
            value_count: 3,
            def_block: vec![],
            def_is_entry: vec![],
            value_types: vec![Some(obj_ty), Some(unit_ty), Some(obj_ty)],
        };
        let mut fuel = Fuel::new(100_000);
        eliminate_dead_unit_reads(&mut c, &prog, &kp, &mut fuel).unwrap();
        assert_eq!(
            c.blocks.len(),
            3,
            "empty Unit.INSTANCE block must be contracted"
        );
        assert_eq!(c.blocks[0].term, CanonTerm::Goto(CanonBlockId(1)));
        assert_eq!(c.blocks[1].term, CanonTerm::Return(None));
        assert!(c.blocks[1].catches.is_empty());
    }

    #[test]
    fn live_unit_read_is_preserved() {
        let prog = test_kotlin_basics_program();
        let unit_ty = prog.symbols().lookup_type("Lkotlin/Unit;").unwrap();
        let lift = |_: MethodId| None;
        let kp = dexrs_kotlin::plan(
            &prog,
            &KotlinOptions::default(),
            &lift,
            &mut Fuel::new(500_000),
        );
        let mut c = CanonIr {
            entry: CanonBlockId(0),
            params: vec![],
            blocks: vec![CanonBlock {
                phis: vec![],
                exception: None,
                insts: vec![CanonInst {
                    op: CanonOp::StaticGet {
                        dst: CanonValueId(0),
                        kind: ElemKind::Object,
                        field: CanonField::External {
                            class: unit_ty,
                            name: Rc::from("INSTANCE"),
                            desc: Rc::from("Lkotlin/Unit;"),
                        },
                    },
                    prov: CanonProv::Static("unit"),
                }],
                term: CanonTerm::Return(Some(CanonOperand::Val(CanonValueId(0)))),
                term_prov: CanonProv::Static("b0"),
                catches: vec![],
                preds: vec![],
            }],
            value_count: 1,
            def_block: vec![],
            def_is_entry: vec![],
            value_types: vec![Some(unit_ty)],
        };
        let mut fuel = Fuel::new(100_000);
        eliminate_dead_unit_reads(&mut c, &prog, &kp, &mut fuel).unwrap();
        assert_eq!(
            c.blocks[0].insts.len(),
            1,
            "live Unit.INSTANCE read must stay"
        );
    }

    #[test]
    fn strip_added_param_checks_kotlin_strips_post_super_checks() {
        let prog = test_program_with_framework();
        let obj_ty = prog.object_type();
        let sub_ty = prog.symbols().lookup_type("Ljava/lang/String;").unwrap();
        let super_init = CanonInst {
            op: CanonOp::Invoke {
                dst: None,
                kind: CanonInvokeKind::Direct,
                target: CanonMethod::External {
                    class: obj_ty,
                    name: Rc::from("<init>"),
                    desc: Rc::from("()V"),
                    is_std_box_value_of: false,
                },
                args: vec![CanonOperand::Val(CanonValueId(0))],
            },
            prov: CanonProv::Static("super"),
        };
        let mut canon_l = CanonIr {
            entry: CanonBlockId(0),
            params: vec![CanonValueId(0), CanonValueId(1), CanonValueId(2)],
            blocks: vec![CanonBlock {
                phis: vec![],
                exception: None,
                insts: vec![
                    super_init.clone(),
                    CanonInst {
                        op: CanonOp::NullCheck {
                            obj: CanonOperand::Val(CanonValueId(1)),
                        },
                        prov: CanonProv::Static("param-check"),
                    },
                    CanonInst {
                        op: CanonOp::NullCheck {
                            obj: CanonOperand::Val(CanonValueId(2)),
                        },
                        prov: CanonProv::Static("param-check"),
                    },
                ],
                term: CanonTerm::Return(None),
                term_prov: CanonProv::Static("ret"),
                catches: vec![],
                preds: vec![],
            }],
            value_count: 3,
            def_block: vec![],
            def_is_entry: vec![],
            value_types: vec![Some(sub_ty), Some(obj_ty), Some(obj_ty)],
        };
        let canon_r = CanonIr {
            entry: CanonBlockId(0),
            params: vec![CanonValueId(0), CanonValueId(1), CanonValueId(2)],
            blocks: vec![CanonBlock {
                phis: vec![],
                exception: None,
                insts: vec![
                    super_init,
                    CanonInst {
                        op: CanonOp::NullCheck {
                            obj: CanonOperand::Val(CanonValueId(1)),
                        },
                        prov: CanonProv::Static("param-check"),
                    },
                ],
                term: CanonTerm::Return(None),
                term_prov: CanonProv::Static("ret"),
                catches: vec![],
                preds: vec![],
            }],
            value_count: 3,
            def_block: vec![],
            def_is_entry: vec![],
            value_types: vec![Some(sub_ty), Some(obj_ty), Some(obj_ty)],
        };
        let allowed: BTreeSet<usize> = [1, 2].into_iter().collect();
        let removed = strip_added_param_checks_kotlin(
            &mut canon_l,
            &canon_r,
            &prog,
            Some(sub_ty),
            Some(&allowed),
        );
        assert_eq!(removed, 1);
        assert_eq!(canon_l.blocks[0].insts.len(), 2);
    }

    #[test]
    fn strip_added_param_checks_kotlin_keeps_body_notnull_after_side_effect_super() {
        let prog = test_program_with_framework();
        let obj_ty = prog.object_type();
        let sub_ty = prog.symbols().lookup_type("Ljava/lang/String;").unwrap();
        let side_effect = CanonInst {
            op: CanonOp::Invoke {
                dst: Some(CanonValueId(2)),
                kind: CanonInvokeKind::Static,
                target: CanonMethod::External {
                    class: sub_ty,
                    name: Rc::from("sideEffect"),
                    desc: Rc::from("()Ljava/lang/Object;"),
                    is_std_box_value_of: false,
                },
                args: vec![],
            },
            prov: CanonProv::Prov(Provenance {
                method: MethodId(0),
                at: CodeUnit(2),
            }),
        };
        let super_init = CanonInst {
            op: CanonOp::Invoke {
                dst: None,
                kind: CanonInvokeKind::Direct,
                target: CanonMethod::External {
                    class: obj_ty,
                    name: Rc::from("<init>"),
                    desc: Rc::from("(Ljava/lang/Object;)V"),
                    is_std_box_value_of: false,
                },
                args: vec![
                    CanonOperand::Val(CanonValueId(0)),
                    CanonOperand::Val(CanonValueId(2)),
                ],
            },
            prov: CanonProv::Static("super"),
        };
        let body_not_null = CanonInst {
            op: CanonOp::NullCheck {
                obj: CanonOperand::Val(CanonValueId(1)),
            },
            prov: CanonProv::Prov(Provenance {
                method: MethodId(0),
                at: CodeUnit(8),
            }),
        };

        // Case 1: `Base(sideEffect())` followed by body `x!!` — must NOT be stripped.
        let mut canon_l = CanonIr {
            entry: CanonBlockId(0),
            params: vec![CanonValueId(0), CanonValueId(1)],
            blocks: vec![CanonBlock {
                phis: vec![],
                exception: None,
                insts: vec![
                    side_effect.clone(),
                    super_init.clone(),
                    body_not_null.clone(),
                ],
                term: CanonTerm::Return(None),
                term_prov: CanonProv::Static("ret"),
                catches: vec![],
                preds: vec![],
            }],
            value_count: 3,
            def_block: vec![],
            def_is_entry: vec![],
            value_types: vec![Some(sub_ty), Some(obj_ty), Some(obj_ty)],
        };
        let canon_r = CanonIr {
            entry: CanonBlockId(0),
            params: vec![CanonValueId(0), CanonValueId(1)],
            blocks: vec![CanonBlock {
                phis: vec![],
                exception: None,
                insts: vec![side_effect, super_init],
                term: CanonTerm::Return(None),
                term_prov: CanonProv::Static("ret"),
                catches: vec![],
                preds: vec![],
            }],
            value_count: 3,
            def_block: vec![],
            def_is_entry: vec![],
            value_types: vec![Some(sub_ty), Some(obj_ty), Some(obj_ty)],
        };
        let removed =
            strip_added_param_checks_kotlin(&mut canon_l, &canon_r, &prog, Some(sub_ty), None);
        assert_eq!(
            removed, 0,
            "body x!! after Base(sideEffect()) must NOT be stripped"
        );
        assert_eq!(canon_l.blocks[0].insts.len(), 3);

        // Case 2: pure `Base()` followed by body `x!!` (non-synthetic provenance) — must NOT be stripped.
        let pure_super = CanonInst {
            op: CanonOp::Invoke {
                dst: None,
                kind: CanonInvokeKind::Direct,
                target: CanonMethod::External {
                    class: obj_ty,
                    name: Rc::from("<init>"),
                    desc: Rc::from("()V"),
                    is_std_box_value_of: false,
                },
                args: vec![CanonOperand::Val(CanonValueId(0))],
            },
            prov: CanonProv::Static("super"),
        };
        let mut canon_l_pure = CanonIr {
            entry: CanonBlockId(0),
            params: vec![CanonValueId(0), CanonValueId(1)],
            blocks: vec![CanonBlock {
                phis: vec![],
                exception: None,
                insts: vec![pure_super.clone(), body_not_null],
                term: CanonTerm::Return(None),
                term_prov: CanonProv::Static("ret"),
                catches: vec![],
                preds: vec![],
            }],
            value_count: 2,
            def_block: vec![],
            def_is_entry: vec![],
            value_types: vec![Some(sub_ty), Some(obj_ty)],
        };
        let canon_r_pure = CanonIr {
            entry: CanonBlockId(0),
            params: vec![CanonValueId(0), CanonValueId(1)],
            blocks: vec![CanonBlock {
                phis: vec![],
                exception: None,
                insts: vec![pure_super],
                term: CanonTerm::Return(None),
                term_prov: CanonProv::Static("ret"),
                catches: vec![],
                preds: vec![],
            }],
            value_count: 2,
            def_block: vec![],
            def_is_entry: vec![],
            value_types: vec![Some(sub_ty), Some(obj_ty)],
        };
        let removed_pure = strip_added_param_checks_kotlin(
            &mut canon_l_pure,
            &canon_r_pure,
            &prog,
            Some(sub_ty),
            None,
        );
        assert_eq!(
            removed_pure, 0,
            "body x!! after pure Base() must NOT be stripped"
        );
        assert_eq!(canon_l_pure.blocks[0].insts.len(), 2);

        // Case 3: delegating `this.<init>(this)` followed by `NullCheck(param)` — must NOT be stripped.
        let this_init = CanonInst {
            op: CanonOp::Invoke {
                dst: None,
                kind: CanonInvokeKind::Direct,
                target: CanonMethod::External {
                    class: sub_ty,
                    name: Rc::from("<init>"),
                    desc: Rc::from("()V"),
                    is_std_box_value_of: false,
                },
                args: vec![CanonOperand::Val(CanonValueId(0))],
            },
            prov: CanonProv::Static("this_init"),
        };
        let mut canon_l_deleg = CanonIr {
            entry: CanonBlockId(0),
            params: vec![CanonValueId(0), CanonValueId(1)],
            blocks: vec![CanonBlock {
                phis: vec![],
                exception: None,
                insts: vec![
                    this_init.clone(),
                    CanonInst {
                        op: CanonOp::NullCheck {
                            obj: CanonOperand::Val(CanonValueId(1)),
                        },
                        prov: CanonProv::Static("param-check"),
                    },
                ],
                term: CanonTerm::Return(None),
                term_prov: CanonProv::Static("ret"),
                catches: vec![],
                preds: vec![],
            }],
            value_count: 2,
            def_block: vec![],
            def_is_entry: vec![],
            value_types: vec![Some(sub_ty), Some(obj_ty)],
        };
        let canon_r_deleg = CanonIr {
            entry: CanonBlockId(0),
            params: vec![CanonValueId(0), CanonValueId(1)],
            blocks: vec![CanonBlock {
                phis: vec![],
                exception: None,
                insts: vec![this_init],
                term: CanonTerm::Return(None),
                term_prov: CanonProv::Static("ret"),
                catches: vec![],
                preds: vec![],
            }],
            value_count: 2,
            def_block: vec![],
            def_is_entry: vec![],
            value_types: vec![Some(sub_ty), Some(obj_ty)],
        };
        let removed_deleg = strip_added_param_checks_kotlin(
            &mut canon_l_deleg,
            &canon_r_deleg,
            &prog,
            Some(sub_ty),
            None,
        );
        assert_eq!(
            removed_deleg, 0,
            "post-this.<init> check must NOT be stripped"
        );
        assert_eq!(canon_l_deleg.blocks[0].insts.len(), 2);
    }

    #[test]
    fn a_phi_is_what_its_edges_were_tested_for() {
        let prog = test_program_with_framework();
        let obj_ty = prog.object_type();
        let str_ty = prog.symbols().lookup_type("Ljava/lang/String;").unwrap();
        let val = |v: u32| CanonOperand::Val(CanonValueId(v));
        let null = || CanonOperand::Const(CanonConst::I32(0));
        let inst = |op: CanonOp| CanonInst {
            op,
            prov: CanonProv::Static("t"),
        };
        let block = |insts: Vec<CanonInst>, phis: Vec<CanonPhi>, term: CanonTerm| CanonBlock {
            phis,
            exception: None,
            insts,
            term,
            term_prov: CanonProv::Static("t"),
            catches: vec![],
            preds: vec![],
        };
        // `p = (tested is String) ? v0 : null; [checked(p);] return (String) p`: `v0` is the
        // value `tested` names, or the phi takes the untested `v1`.
        let build = |tested: u32, last: CanonOp| {
            let mut c = CanonIr {
                entry: CanonBlockId(0),
                params: vec![CanonValueId(0), CanonValueId(1)],
                blocks: vec![
                    block(
                        vec![inst(CanonOp::InstanceOf {
                            dst: CanonValueId(2),
                            obj: val(tested),
                            ty: str_ty,
                        })],
                        vec![],
                        CanonTerm::If {
                            pred: CanonPred::Int(Cond::Eq),
                            lhs: val(2),
                            rhs: null(),
                            then_: CanonBlockId(1),
                            else_: CanonBlockId(1),
                        },
                    ),
                    block(
                        vec![inst(last)],
                        vec![CanonPhi {
                            dst: CanonValueId(3),
                            args: vec![null(), val(0)],
                        }],
                        CanonTerm::Return(Some(val(3))),
                    ),
                ],
                value_count: 5,
                def_block: vec![],
                def_is_entry: vec![],
                value_types: vec![Some(obj_ty), Some(obj_ty), None, Some(obj_ty), None],
            };
            c.rebuild_indices();
            eliminate_dominated_checks(&mut c, &prog, true, &mut Fuel::new(10_000)).unwrap();
            c.blocks[1].insts.len()
        };
        let cast = || CanonOp::CheckCast {
            dst: CanonValueId(4),
            obj: val(3),
            ty: str_ty,
        };
        assert_eq!(build(0, cast()), 0, "every operand is null or tested");
        assert_eq!(build(1, cast()), 1, "the test was of another value");
        let check = CanonOp::NullCheck { obj: val(3) };
        assert_eq!(build(0, check), 1, "one operand is null");
    }

    #[test]
    fn a_null_check_is_dropped_only_behind_a_check_the_code_makes() {
        let prog = test_program_with_framework();
        let obj_ty = prog.object_type();
        let check = |prov: CanonProv| CanonInst {
            op: CanonOp::NullCheck {
                obj: CanonOperand::Val(CanonValueId(0)),
            },
            prov,
        };
        let body = CanonProv::Prov(Provenance {
            method: MethodId(0),
            at: CodeUnit(8),
        });
        // What the lowering adds for a parameter at the entry.
        let entry = CanonProv::BlockAt(dexrs_ir::BlockId(0), CodeUnit(0));
        let left = |first: CanonProv| {
            let mut c = CanonIr {
                entry: CanonBlockId(0),
                params: vec![CanonValueId(0)],
                blocks: vec![CanonBlock {
                    phis: vec![],
                    exception: None,
                    insts: vec![check(first), check(body)],
                    term: CanonTerm::Return(None),
                    term_prov: CanonProv::Static("ret"),
                    catches: vec![],
                    preds: vec![],
                }],
                value_count: 1,
                def_block: vec![],
                def_is_entry: vec![],
                value_types: vec![Some(obj_ty)],
            };
            eliminate_dominated_checks(&mut c, &prog, true, &mut Fuel::new(10_000)).unwrap();
            c.blocks[0].insts.len()
        };
        assert_eq!(left(body), 1);
        assert_eq!(
            left(entry),
            2,
            "an added entry check must not hide a moved one"
        );
    }

    #[test]
    fn dead_unit_read_trims_catch_handler_phis_and_pruned_predecessor_phis() {
        let prog = test_kotlin_basics_program();
        let unit_ty = prog.symbols().lookup_type("Lkotlin/Unit;").unwrap();
        let lift = |_: MethodId| None;
        let kp = dexrs_kotlin::plan(
            &prog,
            &KotlinOptions::default(),
            &lift,
            &mut Fuel::new(500_000),
        );
        let obj_ty = prog.object_type();
        // b0 (catches=[b3]): MonitorEnter(v0); goto b1
        // b1 (catches=[b3]): v2 = StaticGet(Unit.INSTANCE) [dead!]; goto b2
        // b2 (catches=[]):   MonitorExit(v0); return
        // b3 (exc=v3, phi v4 = [v0 (from b0), v1 (from b1)]): MonitorExit(v4); throw v3
        let mut c = CanonIr {
            entry: CanonBlockId(0),
            params: vec![CanonValueId(0), CanonValueId(1)],
            blocks: vec![
                CanonBlock {
                    phis: vec![],
                    exception: None,
                    insts: vec![CanonInst {
                        op: CanonOp::MonitorEnter {
                            obj: CanonOperand::Val(CanonValueId(0)),
                        },
                        prov: CanonProv::Static("enter"),
                    }],
                    term: CanonTerm::Goto(CanonBlockId(1)),
                    term_prov: CanonProv::Static("b0"),
                    catches: vec![CanonCatch {
                        ty: None,
                        handler: CanonBlockId(3),
                    }],
                    preds: vec![],
                },
                CanonBlock {
                    phis: vec![],
                    exception: None,
                    insts: vec![CanonInst {
                        op: CanonOp::StaticGet {
                            dst: CanonValueId(2),
                            kind: ElemKind::Object,
                            field: CanonField::External {
                                class: unit_ty,
                                name: Rc::from("INSTANCE"),
                                desc: Rc::from("Lkotlin/Unit;"),
                            },
                        },
                        prov: CanonProv::Static("unit"),
                    }],
                    term: CanonTerm::Goto(CanonBlockId(2)),
                    term_prov: CanonProv::Static("b1"),
                    catches: vec![CanonCatch {
                        ty: None,
                        handler: CanonBlockId(3),
                    }],
                    preds: vec![],
                },
                CanonBlock {
                    phis: vec![],
                    exception: None,
                    insts: vec![CanonInst {
                        op: CanonOp::MonitorExit {
                            obj: CanonOperand::Val(CanonValueId(0)),
                        },
                        prov: CanonProv::Static("exit"),
                    }],
                    term: CanonTerm::Return(None),
                    term_prov: CanonProv::Static("b2"),
                    catches: vec![],
                    preds: vec![],
                },
                CanonBlock {
                    phis: vec![CanonPhi {
                        dst: CanonValueId(4),
                        args: vec![
                            CanonOperand::Val(CanonValueId(0)),
                            CanonOperand::Val(CanonValueId(1)),
                        ],
                    }],
                    exception: Some(CanonValueId(3)),
                    insts: vec![CanonInst {
                        op: CanonOp::MonitorExit {
                            obj: CanonOperand::Val(CanonValueId(4)),
                        },
                        prov: CanonProv::Static("exit_exc"),
                    }],
                    term: CanonTerm::Throw(CanonOperand::Val(CanonValueId(3))),
                    term_prov: CanonProv::Static("b3"),
                    catches: vec![],
                    preds: vec![],
                },
            ],
            value_count: 5,
            def_block: vec![],
            def_is_entry: vec![],
            value_types: vec![
                Some(obj_ty),
                Some(obj_ty),
                Some(unit_ty),
                Some(obj_ty),
                Some(obj_ty),
            ],
        };
        c.rebuild_indices();
        assert_eq!(c.blocks[3].preds.len(), 2);
        assert_eq!(c.blocks[3].phis[0].args.len(), 2);

        let mut fuel = Fuel::new(100_000);
        eliminate_dead_unit_reads(&mut c, &prog, &kp, &mut fuel).unwrap();
        assert_eq!(c.blocks.len(), 3, "empty b1 must be contracted");
        for (bi, blk) in c.blocks.iter().enumerate() {
            for phi in &blk.phis {
                assert_eq!(
                    phi.args.len(),
                    blk.preds.len(),
                    "block {bi} phi arg count must match preds"
                );
            }
        }
        // Handler is now block 2 with a single catch pred (block 0) and arg v0.
        assert_eq!(c.blocks[2].preds.len(), 1);
        assert_eq!(
            c.blocks[2].phis[0].args,
            vec![CanonOperand::Val(CanonValueId(0))]
        );

        // Also verify unreachable-block pruning trims live successor phis:
        // b0: goto b1
        // b1 (catches=[b3]): v2 = StaticGet(Unit.INSTANCE) [dead!]; goto b2
        // b2: goto b4
        // b3 (exc=v3): goto b4  (becomes unreachable once b1.catches is cleared & b1 contracted)
        // b4 (phi v4 = [v0 (from b2), v1 (from b3)]): return v4
        let mut c2 = CanonIr {
            entry: CanonBlockId(0),
            params: vec![CanonValueId(0), CanonValueId(1)],
            blocks: vec![
                CanonBlock {
                    phis: vec![],
                    exception: None,
                    insts: vec![CanonInst {
                        op: CanonOp::MonitorEnter {
                            obj: CanonOperand::Val(CanonValueId(0)),
                        },
                        prov: CanonProv::Static("enter"),
                    }],
                    term: CanonTerm::Goto(CanonBlockId(1)),
                    term_prov: CanonProv::Static("b0"),
                    catches: vec![],
                    preds: vec![],
                },
                CanonBlock {
                    phis: vec![],
                    exception: None,
                    insts: vec![CanonInst {
                        op: CanonOp::StaticGet {
                            dst: CanonValueId(2),
                            kind: ElemKind::Object,
                            field: CanonField::External {
                                class: unit_ty,
                                name: Rc::from("INSTANCE"),
                                desc: Rc::from("Lkotlin/Unit;"),
                            },
                        },
                        prov: CanonProv::Static("unit"),
                    }],
                    term: CanonTerm::Goto(CanonBlockId(2)),
                    term_prov: CanonProv::Static("b1"),
                    catches: vec![CanonCatch {
                        ty: None,
                        handler: CanonBlockId(3),
                    }],
                    preds: vec![],
                },
                CanonBlock {
                    phis: vec![],
                    exception: None,
                    insts: vec![CanonInst {
                        op: CanonOp::MonitorExit {
                            obj: CanonOperand::Val(CanonValueId(0)),
                        },
                        prov: CanonProv::Static("exit"),
                    }],
                    term: CanonTerm::Goto(CanonBlockId(4)),
                    term_prov: CanonProv::Static("b2"),
                    catches: vec![],
                    preds: vec![],
                },
                CanonBlock {
                    phis: vec![],
                    exception: Some(CanonValueId(3)),
                    insts: vec![],
                    term: CanonTerm::Goto(CanonBlockId(4)),
                    term_prov: CanonProv::Static("b3"),
                    catches: vec![],
                    preds: vec![],
                },
                CanonBlock {
                    phis: vec![CanonPhi {
                        dst: CanonValueId(4),
                        args: vec![
                            CanonOperand::Val(CanonValueId(0)),
                            CanonOperand::Val(CanonValueId(1)),
                        ],
                    }],
                    exception: None,
                    insts: vec![],
                    term: CanonTerm::Return(Some(CanonOperand::Val(CanonValueId(4)))),
                    term_prov: CanonProv::Static("b4"),
                    catches: vec![],
                    preds: vec![],
                },
            ],
            value_count: 5,
            def_block: vec![],
            def_is_entry: vec![],
            value_types: vec![
                Some(obj_ty),
                Some(obj_ty),
                Some(unit_ty),
                Some(obj_ty),
                Some(obj_ty),
            ],
        };
        c2.rebuild_indices();
        let mut fuel2 = Fuel::new(100_000);
        eliminate_dead_unit_reads(&mut c2, &prog, &kp, &mut fuel2).unwrap();
        assert_eq!(c2.blocks.len(), 3, "b1 and unreachable b3 must be pruned");
        for (bi, blk) in c2.blocks.iter().enumerate() {
            for phi in &blk.phis {
                assert_eq!(
                    phi.args.len(),
                    blk.preds.len(),
                    "c2 block {bi} phi arg count must match preds"
                );
            }
        }
        assert_eq!(
            c2.blocks[2].phis[0].args,
            vec![CanonOperand::Val(CanonValueId(0))]
        );
    }

    #[test]
    fn default_ctor_marker_recognises_standard_descriptor() {
        let prog = test_kotlin_basics_program();
        let marker_ty = prog
            .symbols()
            .lookup_type("Lkotlin/jvm/internal/DefaultConstructorMarker;")
            .unwrap();
        let lift = |_: MethodId| None;
        let kp = dexrs_kotlin::plan(
            &prog,
            &KotlinOptions::default(),
            &lift,
            &mut Fuel::new(500_000),
        );
        let obj_ty = prog.object_type();
        assert!(expr::is_default_ctor_marker(
            prog.symbols(),
            Some(&kp),
            marker_ty
        ));
        assert!(!expr::is_default_ctor_marker(
            prog.symbols(),
            Some(&kp),
            obj_ty
        ));
    }

    #[test]
    fn redundant_dominated_check_cast_resolves_to_original_operand() {
        let prog = test_program_with_framework();
        let str_ty = prog.symbols().lookup_type("Ljava/lang/String;").unwrap();
        let obj_ty = prog.object_type();
        // b0: v2 = CheckCast(v1, String); v3 = CheckCast(v1, String); return v3
        // vs
        // b0: v2 = CheckCast(v1, String); return v1
        let mut lhs = CanonIr {
            entry: CanonBlockId(0),
            params: vec![CanonValueId(0), CanonValueId(1)],
            blocks: vec![CanonBlock {
                phis: vec![],
                exception: None,
                insts: vec![
                    CanonInst {
                        op: CanonOp::CheckCast {
                            dst: CanonValueId(2),
                            obj: CanonOperand::Val(CanonValueId(1)),
                            ty: str_ty,
                        },
                        prov: CanonProv::Static("cast1"),
                    },
                    CanonInst {
                        op: CanonOp::CheckCast {
                            dst: CanonValueId(3),
                            obj: CanonOperand::Val(CanonValueId(1)),
                            ty: str_ty,
                        },
                        prov: CanonProv::Static("cast2"),
                    },
                ],
                term: CanonTerm::Return(Some(CanonOperand::Val(CanonValueId(3)))),
                term_prov: CanonProv::Static("ret"),
                catches: vec![],
                preds: vec![],
            }],
            value_count: 4,
            def_block: vec![],
            def_is_entry: vec![],
            value_types: vec![Some(obj_ty), Some(obj_ty), Some(str_ty), Some(str_ty)],
        };
        let mut rhs = CanonIr {
            entry: CanonBlockId(0),
            params: vec![CanonValueId(0), CanonValueId(1)],
            blocks: vec![CanonBlock {
                phis: vec![],
                exception: None,
                insts: vec![CanonInst {
                    op: CanonOp::CheckCast {
                        dst: CanonValueId(2),
                        obj: CanonOperand::Val(CanonValueId(1)),
                        ty: str_ty,
                    },
                    prov: CanonProv::Static("cast1"),
                }],
                term: CanonTerm::Return(Some(CanonOperand::Val(CanonValueId(1)))),
                term_prov: CanonProv::Static("ret"),
                catches: vec![],
                preds: vec![],
            }],
            value_count: 3,
            def_block: vec![],
            def_is_entry: vec![],
            value_types: vec![Some(obj_ty), Some(obj_ty), Some(str_ty)],
        };
        let mut fuel = Fuel::new(100_000);
        eliminate_dominated_checks(&mut lhs, &prog, false, &mut fuel).unwrap();
        eliminate_dominated_checks(&mut rhs, &prog, false, &mut fuel).unwrap();
        // The redundant 2nd CheckCast is eliminated and resolves to `v1`, keeping the 1st cast.
        assert_eq!(lhs.blocks[0].insts.len(), 1);
        assert_eq!(
            lhs.blocks[0].term,
            CanonTerm::Return(Some(CanonOperand::Val(CanonValueId(1))))
        );
        assert!(matches!(
            crate::sim::compare(&lhs, &rhs, &mut fuel),
            crate::sim::SimResult::Accepted
        ));
        // Soundness: removing the 1st CheckCast on one side must still be rejected.
        let mut bad = rhs;
        bad.blocks[0].insts.clear();
        assert!(matches!(
            crate::sim::compare(&lhs, &bad, &mut fuel),
            crate::sim::SimResult::Rejected(_)
        ));
    }

    #[test]
    fn normalise_default_stub_super_msg_strips_only_kotlinc_prefix() {
        let mut symbols = dexrs_model::Symbols::new();
        let uoe_ty = symbols
            .intern_type("Ljava/lang/UnsupportedOperationException;")
            .unwrap();
        let other_ty = symbols.intern_type("Ljava/lang/Object;").unwrap();
        let msg_a: Rc<[u16]> =
            "Super calls with default arguments not supported in this target, function: dragTo"
                .encode_utf16()
                .collect();
        let msg_b: Rc<[u16]> =
            "Super calls with default arguments not supported in this target, function: a"
                .encode_utf16()
                .collect();
        let user_msg: Rc<[u16]> = "User error message".encode_utf16().collect();

        let make_uoe_throw_ir = |msg: Rc<[u16]>| CanonIr {
            entry: CanonBlockId(0),
            params: vec![],
            blocks: vec![CanonBlock {
                phis: vec![],
                exception: None,
                insts: vec![
                    CanonInst {
                        op: CanonOp::NewInstance {
                            dst: CanonValueId(0),
                            ty: uoe_ty,
                        },
                        prov: CanonProv::Static("new_uoe"),
                    },
                    CanonInst {
                        op: CanonOp::Invoke {
                            dst: None,
                            kind: CanonInvokeKind::Direct,
                            target: CanonMethod::External {
                                class: uoe_ty,
                                name: Rc::from("<init>"),
                                desc: Rc::from("(Ljava/lang/String;)V"),
                                is_std_box_value_of: false,
                            },
                            args: vec![
                                CanonOperand::Val(CanonValueId(0)),
                                CanonOperand::Const(CanonConst::Str(msg)),
                            ],
                        },
                        prov: CanonProv::Static("uoe"),
                    },
                ],
                term: CanonTerm::Throw(CanonOperand::Val(CanonValueId(0))),
                term_prov: CanonProv::Static("throw"),
                catches: vec![],
                preds: vec![],
            }],
            value_count: 1,
            def_block: vec![],
            def_is_entry: vec![],
            value_types: vec![Some(uoe_ty)],
        };

        let make_default_arg_call_ir = |msg: Rc<[u16]>| CanonIr {
            entry: CanonBlockId(0),
            params: vec![],
            blocks: vec![CanonBlock {
                phis: vec![],
                exception: None,
                insts: vec![CanonInst {
                    op: CanonOp::Invoke {
                        dst: None,
                        kind: CanonInvokeKind::Static,
                        target: CanonMethod::External {
                            class: other_ty,
                            name: Rc::from("target"),
                            desc: Rc::from("(Ljava/lang/String;)V"),
                            is_std_box_value_of: false,
                        },
                        args: vec![CanonOperand::Const(CanonConst::Str(msg))],
                    },
                    prov: CanonProv::Static("call"),
                }],
                term: CanonTerm::Return(None),
                term_prov: CanonProv::Static("ret"),
                catches: vec![],
                preds: vec![],
            }],
            value_count: 0,
            def_block: vec![],
            def_is_entry: vec![],
            value_types: vec![],
        };

        // 1. UnsupportedOperationException.<init> + Throw with kotlinc prefix IS normalized.
        let mut a = make_uoe_throw_ir(Rc::clone(&msg_a));
        let mut b = make_uoe_throw_ir(Rc::clone(&msg_b));
        let mut u = make_uoe_throw_ir(Rc::clone(&user_msg));
        normalise_default_stub_super_msg(&mut a, &symbols);
        normalise_default_stub_super_msg(&mut b, &symbols);
        normalise_default_stub_super_msg(&mut u, &symbols);
        let mut fuel = Fuel::new(100_000);
        assert!(matches!(
            crate::sim::compare(&a, &b, &mut fuel),
            crate::sim::SimResult::Accepted
        ));
        assert!(matches!(
            crate::sim::compare(&a, &u, &mut fuel),
            crate::sim::SimResult::Rejected(_)
        ));

        // 2. A regular string literal with the exact same prefix in a default arg is NOT normalized.
        let mut arg_a = make_default_arg_call_ir(msg_a);
        let mut arg_b = make_default_arg_call_ir(msg_b);
        normalise_default_stub_super_msg(&mut arg_a, &symbols);
        normalise_default_stub_super_msg(&mut arg_b, &symbols);
        assert!(
            matches!(
                crate::sim::compare(&arg_a, &arg_b, &mut fuel),
                crate::sim::SimResult::Rejected(_)
            ),
            "non-UnsupportedOperationException string literals must NOT be normalized"
        );
    }
}
