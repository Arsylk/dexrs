//! Kotlin AST re-lowering and verification (`docs/VERIFY.md` §2.2, §5.2, §6).
//!
//! Lowers Kotlin units via the shared [`SsaBuilder`] and [`MethodLowerer`], handles every
//! [`KotlinHide`] hidden-member category (§5.2), applies original-side coroutine (§6.1) and
//! Compose elision (§6.3) checks and canonicalisations, trims R8-removed parameter null checks
//! (§3.10 D6(a), `param_check_added`), and compares canonical IRs with [`crate::sim::compare`].

pub(crate) mod canon_orig;
pub(crate) mod expr;
pub(crate) mod stmt;

use std::collections::{BTreeMap, BTreeSet};

use dexrs_ast::{
    ClassAst, HideKind, JType, KFlags, KotlinHide, MemberAst, MemberKey, MethodAst, MethodKind,
    PropertyAst, Tier,
};
use dexrs_ir::{
    BinOp, Cond, ConstValue, ElemKind, FieldTarget, Fuel, InvokeKind, InvokeTarget, MethodIr,
    NumKind, Op, Terminator, TypeHint,
};
use dexrs_kotlin::{Inversion, KotlinProgram};
use dexrs_model::{ClassId, MethodId, Prim, TypeId};

use crate::canon::{self, CanonCtx};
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
    let mut unit_fuel = Fuel::new(input.budget.saturating_mul(4).max(1_000_000));
    let cx = JavaUnitCx::new_with_kotlin(
        input.program,
        input.unit,
        input.reference,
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
        if let Some(kc) = class.kotlin.as_deref() {
            if let Some(primary) = &kc.primary {
                if let std::collections::btree_map::Entry::Vacant(e) =
                    lowered_methods.entry(primary.ctor)
                {
                    if let Some((_, m)) = cx.method_by_id.get(&primary.ctor) {
                        let mut fuel = Fuel::new(input.budget);
                        let res =
                            lower_kotlin_method(&cx, kp, class, m, &mut lambda_tasks, &mut fuel);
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
            let mut fuel = Fuel::new(input.budget);
            let res = lower_kotlin_method(&cx, kp, class, m, &mut lambda_tasks, &mut fuel);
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
                    let res = lower_default_stub(
                        &cx,
                        kp,
                        class,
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
                    } else if let Some(prop) = cx
                        .class_by_id
                        .get(&pid.class)
                        .and_then(|c| c.kotlin.as_deref())
                        .and_then(|kc| kc.properties.get(pid.index as usize))
                    {
                        let mut fuel = Fuel::new(input.budget);
                        let res = if prop.getter == Some(m.id) {
                            lower_property_getter(
                                &cx,
                                kp,
                                class,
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
    let canon_r = match canon::canonicalise(&ref_ir, &ref_ctx, &mut fuel) {
        Ok(c) => c,
        Err(canon::CanonError::Budget) => return (Verdict::Unverified(Unverified::Budget), 0),
        Err(canon::CanonError::InvalidIr(msg)) => {
            return (Verdict::Unverified(Unverified::NoLowering(msg.into())), 0);
        }
    };

    // §3.10 D6(a): strip R8-removed parameter null checks on lowered entry.
    let added = canon::strip_added_param_checks(&mut canon_l, &canon_r);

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

    // Bind remaining JVM parameters to `primary.params`.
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
    }

    // Entry parameter checks.
    if !m.access.is_private() && !m.access.is_synthetic() {
        for p in &primary.params {
            if p.ty.null() == dexrs_ast::KNull::NotNull && !matches!(p.ty.ty, JType::Prim(_)) {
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
        if let Some((nv, ov)) = enum_ctor_params {
            s_args.push(nv);
            s_args.push(ov);
        }
        let mut arg_tys = Vec::new();
        if let Some(deleg) = &primary.delegation {
            for a in deleg {
                s_args.push(crate::java::expr::lower_expr(&mut low, a, true, fuel)?);
                if let Some(t) = erase_jtype(symbols, &a.ty) {
                    arg_tys.push(t);
                }
            }
        }
        let arg_descs: Vec<&str> = arg_tys.iter().map(|&t| symbols.type_desc(t)).collect();
        let target = crate::java::lookup_ctor(symbols, super_ty, &arg_descs).map_or_else(
            || {
                let em = low.ssa.add_extern(dexrs_ir::ExternMethod {
                    class: super_ty,
                    name: "<init>".into(),
                    descriptor: "()V".into(),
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

/// Lowers a Kotlin property getter (either custom `prop.get_body` or regenerated default getter).
fn lower_property_getter<'a>(
    cx: &'a JavaUnitCx<'a>,
    kp: &KotlinProgram,
    class: &'a ClassAst,
    prop: &'a PropertyAst,
    m: &'a MethodAst,
    lambda_tasks: &mut Vec<PendingLambda<'a>>,
    fuel: &mut Fuel,
) -> Result<LoweredMethod, Unverified> {
    let symbols = cx.symbols();
    let is_static = m.access.is_static();
    if let Some(body) = &prop.get_body {
        let mut ssa = SsaBuilder::new(m.id, m.body.locals.len() as u32 + 64);
        let this_v = (!is_static).then(|| ssa.add_param(TypeHint::Exact(class.ty), Some(class.ty)));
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
        low.backing_is_static = is_static;
        low.lower_stmts(&body.stmts, fuel)?;
        if low.ssa.current_block().is_some() {
            low.ssa
                .terminate_return(None, None)
                .map_err(ssa_to_unverified)?;
        }
        return low.ssa.finish(fuel).map_err(ssa_to_unverified);
    }

    // Default getter: `return this.field;` (with lateinit check if `prop.lateinit`).
    let Some(fid) = prop.field else {
        return Err(Unverified::NoLowering(
            "default getter without backing field".into(),
        ));
    };
    let mut ssa = SsaBuilder::new(m.id, m.body.locals.len() as u32 + 64);
    let this_v = (!is_static).then(|| ssa.add_param(TypeHint::Exact(class.ty), Some(class.ty)));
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
    let tid = erase_jtype(symbols, &prop.ty.ty);
    let hint = type_hint_of_jtype(symbols, &prop.ty.ty);
    let val = if is_static {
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

/// Lowers a Kotlin property setter (either custom `prop.set_body` or regenerated default setter).
fn lower_property_setter<'a>(
    cx: &'a JavaUnitCx<'a>,
    kp: &KotlinProgram,
    class: &'a ClassAst,
    prop: &'a PropertyAst,
    m: &'a MethodAst,
    lambda_tasks: &mut Vec<PendingLambda<'a>>,
    fuel: &mut Fuel,
) -> Result<LoweredMethod, Unverified> {
    let symbols = cx.symbols();
    let is_static = m.access.is_static();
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
        let this_v = (!is_static).then(|| ssa.add_param(TypeHint::Exact(class.ty), Some(class.ty)));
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
        low.backing_is_static = is_static;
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

    let Some(fid) = prop.field else {
        return Err(Unverified::NoLowering(
            "default setter without backing field".into(),
        ));
    };
    let mut ssa = SsaBuilder::new(m.id, m.body.locals.len() as u32 + 64);
    let this_v = (!is_static).then(|| ssa.add_param(TypeHint::Exact(class.ty), Some(class.ty)));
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
    if is_static {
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
/// `KotlinFunDecl` defaults (§5.2).
fn lower_default_stub<'a>(
    cx: &'a JavaUnitCx<'a>,
    _kp: &KotlinProgram,
    class: &'a ClassAst,
    stub: &'a MethodAst,
    target_id: MethodId,
    lambda_tasks: &mut Vec<PendingLambda<'a>>,
    fuel: &mut Fuel,
) -> Result<LoweredMethod, Unverified> {
    let symbols = cx.symbols();
    let Some((_, target_ma)) = cx.method_by_id.get(&target_id) else {
        return Err(Unverified::NoLowering("default stub target missing".into()));
    };
    let Some(kd) = target_ma.kotlin.as_deref() else {
        return Err(Unverified::NoLowering(
            "default stub target without kotlin decl".into(),
        ));
    };
    let stub_proto = symbols
        .get_method(stub.id)
        .and_then(|ms| symbols.get_proto(ms.proto))
        .ok_or_else(|| Unverified::NoLowering("default stub proto".into()))?;
    let target_is_instance = !target_ma.access.is_static();

    let mut ssa = SsaBuilder::new(stub.id, target_ma.body.locals.len() as u32 + 16);
    let mut stub_params = Vec::with_capacity(stub_proto.params.len());
    for &pt in &stub_proto.params {
        stub_params.push(ssa.add_param(type_hint_of_type_id(symbols, pt), Some(pt)));
    }
    let mut low = MethodLowerer::new_kotlin(
        cx,
        class,
        target_ma.ret.clone(),
        &target_ma.body.locals,
        ssa,
        target_is_instance
            .then(|| stub_params.first().copied())
            .flatten(),
        None,
        lambda_tasks,
    );

    let offset = usize::from(target_is_instance) + usize::from(kd.receiver_local.is_some());
    let mut param_vars = Vec::with_capacity(kd.params.len());
    for (i, p) in kd.params.iter().enumerate() {
        let vk = low.var_of(p.local);
        if let Some(&pv) = stub_params.get(offset + i) {
            low.ssa.write_var(vk, pv);
        }
        param_vars.push(vk);
    }

    // Mask param sits right after the target's params (and `CONT` if suspend).
    let mask_idx =
        offset + kd.params.len() + usize::from(kd.modifiers.flags.contains(KFlags::SUSPEND));
    let Some(&mask_val) = stub_params.get(mask_idx) else {
        return Err(Unverified::NoLowering("default stub mask param".into()));
    };
    let mask_vk = low.ssa.fresh_temp();
    low.ssa.write_var(mask_vk, mask_val);

    for (i, p) in kd.params.iter().enumerate() {
        let Some(def_e) = &p.default else {
            continue;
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
        let dv = lower_expr_to_type(&mut low, def_e, &p.ty.ty, fuel)?;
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
    if kd.modifiers.flags.contains(KFlags::SUSPEND) {
        if let Some(&cv) = stub_params.get(offset + kd.params.len()) {
            call_args.push(cv);
        }
    }
    let kind = if target_is_instance {
        if target_ma.access.is_private() {
            InvokeKind::Direct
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
