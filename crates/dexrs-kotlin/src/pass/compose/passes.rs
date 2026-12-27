//! The 12 AST passes of `docs/KOTLIN.md` §4.4 (Compose elision), in table order.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use dexrs_ast::{
    Body, ClassAst, ComposeElision, ComposeRole, Expr, ExprKind, HiddenReason, HideKind, JBinOp,
    JType, JTypeVarOwner, KArg, KBlock, KCall, KClassKind, KFlags, KFunType, KLambda, KLog,
    KModifiers, KParam, KType, KTypeArg, KTypeParam, KVariance, KVisibility, KotlinClassDecl,
    KotlinFunDecl, KotlinHide, LambdaBody, LambdaOrigin, LambdaParam, Literal, LocalId, MemberAst,
    MemberKey, MethodAst, MethodKind, Modality, PropRef, PropertyAst, Stmt, UnitAst,
};
use dexrs_idioms::{IdiomTarget, Pass, RefKey, UnitFacts, hide, printed_refs_without};
use dexrs_ir::{Fuel, InvokeTarget};
use dexrs_model::{
    AccessFlags, ClassId, CodeUnit, FieldId, MethodId, Prim, Program, ProgramValue, TypeId,
};

use super::analysis::{
    AnalyzedCompose, ComposableCallSite, ConsumeSite, MovableGroupSite, ParamSlotKind,
    RememberKeySpec, RememberSite, analyze_method, function_interface_arity,
};
use super::holders::{find_block_impl_method, translate_block_method_to_klambda};
use super::roles::ComposeRoles;
use crate::cx::{KotlinRefusal, PlanCx};
use crate::km::{
    KmClassifier, KmFunction, KmModality, KmType, KmTypeProjection, KmVariance, KmVisibility,
};
use crate::pass::lambdas::fold::{
    ChildMut, InlineSubst, MAX_DEPTH, apply_subst_stmts, const_i64, copy_locals_into, final_locals,
    find_instance_field, for_each_expr_child_mut, is_safe_capture, is_unbox_method, kotlin_plan,
    next_label, stmts_to_kblock, unwrap_box_expr, visit_stmt_children_mut, visit_stmt_exprs_mut,
};
use crate::pass::metadata::km_ast::jvm_body_modifiers;
use crate::plan::KotlinPlanned;

// --- Pass structs and static instances (in §4.4 table order) ---

macro_rules! compose_pass {
    ($struct_name:ident, $static_name:ident, $pass_name:literal, $run_fn:ident) => {
        pub(crate) struct $struct_name;
        pub(crate) static $static_name: $struct_name = $struct_name;
        impl Pass for $struct_name {
            fn name(&self) -> &'static str {
                $pass_name
            }
            fn targets(&self) -> &'static [IdiomTarget] {
                &[IdiomTarget::Kotlin]
            }
            fn run(&self, unit: &mut UnitAst, facts: &UnitFacts<'_>, fuel: &mut Fuel) -> bool {
                $run_fn(unit, facts, fuel)
            }
        }
    };
}

compose_pass!(
    ComposableSignaturePass,
    COMPOSABLE_SIGNATURE,
    "composable signature",
    run_composable_signature
);
compose_pass!(
    RestartGroupPass,
    RESTART_GROUP,
    "restart group",
    run_restart_group
);
compose_pass!(SkipPass, SKIP, "skip", run_skip);
compose_pass!(TracePass, TRACE, "trace", run_trace);
compose_pass!(
    DefaultsGroupPass,
    DEFAULTS_GROUP,
    "defaults group",
    run_defaults_group
);
compose_pass!(RememberPass, REMEMBER, "remember", run_remember);
compose_pass!(
    ReplaceGroupPass,
    REPLACE_GROUP,
    "replace group",
    run_replace_group
);
compose_pass!(
    MovableGroupPass,
    MOVABLE_GROUP,
    "movable group (key)",
    run_movable_group
);
compose_pass!(
    ComposableLambdaPass,
    COMPOSABLE_LAMBDA,
    "composable lambda",
    run_composable_lambda
);
compose_pass!(
    SingletonHolderPass,
    SINGLETON_HOLDER,
    "singleton holder",
    run_singleton_holder
);
compose_pass!(
    ComposableCallPass,
    COMPOSABLE_CALL,
    "composable call",
    run_composable_call
);
compose_pass!(
    StabilityFieldPass,
    STABILITY_FIELD,
    "stability field",
    run_stability_field
);

/// Builds a [`PlanCx`] over the final unit languages and analyses method `m` over `ir_of(m)`,
/// charging the caller's `fuel` for all work performed.
fn analyze_in_unit(
    facts: &UnitFacts<'_>,
    kp: &KotlinPlanned,
    m: MethodId,
    fuel: &mut Fuel,
) -> Result<AnalyzedCompose, KotlinRefusal> {
    if kp.program.options().compose_plain {
        return Err(KotlinRefusal::new("compose"));
    }
    let Some(ir) = facts.ir(m) else {
        return Err(KotlinRefusal::new("compose: missing method IR"));
    };
    let lang_fn = |u| kp.units.is_kotlin_unit(u);
    let unit_of = |c| facts.plan.unit_of(c);
    let added = facts.plan.stage().map(dexrs_idioms::StagePlan::added_refs);
    let start_rem = fuel.remaining();
    let cx = PlanCx::new(
        facts.program,
        &kp.program,
        &lang_fn,
        &unit_of,
        added,
        facts.lift_other,
        Fuel::new(start_rem),
    );
    let res = analyze_method(&cx, m, &ir);
    let spent = start_rem.saturating_sub(cx.fuel_left());
    let _ = fuel.consume(spent);
    res
}

fn log_plan_mismatch(m: &mut MethodAst, pass_name: &'static str, err: &KotlinRefusal) {
    let msg = format!("kotlin: plan mismatch: {}", err.as_str());
    if !m
        .kotlin_log
        .iter()
        .any(|(p, l)| *p == pass_name && matches!(l, KLog::Refused(r) if r.as_ref() == msg))
    {
        m.kotlin_log.push((pass_name, KLog::Refused(msg.into())));
    }
}

// ============================================================================
// 1. composable signature
// ============================================================================

fn run_composable_signature(unit: &mut UnitAst, facts: &UnitFacts<'_>, fuel: &mut Fuel) -> bool {
    let Some(kp) = kotlin_plan(facts) else {
        return false;
    };
    if kp.program.options().compose_plain {
        return false;
    }
    let mut changed = false;
    for c in &mut unit.classes {
        if c.hidden.is_some() {
            continue;
        }
        let class_id = c.id;
        let class_ty = c.ty;
        let boxed_by = value_class_results(c, facts, kp);
        for member in &mut c.members {
            let MemberAst::Method(m) = member else {
                continue;
            };
            if m.hidden.is_some() || m.has_no_body() {
                continue;
            }
            if !kp.program.facts().is_composable(m.id) {
                continue;
            }
            if m.compose.is_some() {
                continue;
            }
            if fuel.consume(1).is_err() {
                return changed;
            }
            let analyzed = match analyze_in_unit(facts, kp, m.id, fuel) {
                Ok(a) => a,
                Err(e) => {
                    log_plan_mismatch(m, "composable signature", &e);
                    continue;
                }
            };
            if analyzed.is_lambda_block && analyzed.calls.is_empty() && boxed_by.contains_key(&m.id)
            {
                continue;
            }
            m.compose = Some(Box::new(analyzed.elision.clone()));
            if !analyzed.is_lambda_block {
                apply_composable_fun_decl(m, class_id, class_ty, &analyzed, facts, kp);
            }
            m.kotlin_log.push(("composable signature", KLog::Rewrite));
            changed = true;
        }
    }
    changed
}

/// The `invoke` methods of a lambda class whose bridge boxes their result into a value class
/// (`{ MaterialTheme.colors.primary }` as `@Composable () -> Color`: `invoke-<hash>` returns the
/// `long`, `invoke(Object, Object)` its box), with the boxing method. The composable-lambda row
/// folds the class where it is created once. Elsewhere the method prints as a plain function that
/// takes the `Composer`, unless it calls composables: without the scaffolding it would need a
/// `@Composable` its bridge cannot call.
fn value_class_results(
    c: &dexrs_ast::ClassAst,
    facts: &UnitFacts<'_>,
    kp: &KotlinPlanned,
) -> BTreeMap<MethodId, MethodId> {
    let s = facts.symbols();
    let values = kp.program.index().value_classes();
    let mut out = BTreeMap::new();
    for bridge in c.methods().filter(|m| m.access.is_bridge()) {
        let Some(ir) = facts.ir(bridge.id) else {
            continue;
        };
        let calls: Vec<MethodId> = ir
            .insts
            .iter()
            .filter_map(|i| match &i.op {
                dexrs_ir::Op::Invoke {
                    target: InvokeTarget::Method(m),
                    ..
                } => Some(*m),
                _ => None,
            })
            .collect();
        // The casts and unboxings of the arguments, the typed method, the box of its result.
        let [.., typed, boxing] = calls.as_slice() else {
            continue;
        };
        let class = |m: MethodId| s.get_method(m).map(|x| x.class);
        let boxes = s.get_method(*boxing).is_some_and(|x| {
            values.contains_key(&x.class)
                && s.get_proto(x.proto)
                    .is_some_and(|p| p.ret == x.class && p.params.len() == 1)
        });
        if boxes && ir.blocks.len() == 1 && class(*typed) == Some(c.ty) {
            out.insert(*typed, *boxing);
        }
    }
    out
}

fn apply_composable_fun_decl(
    m: &mut MethodAst,
    class_id: ClassId,
    class_ty: TypeId,
    analyzed: &AnalyzedCompose,
    facts: &UnitFacts<'_>,
    kp: &KotlinPlanned,
) {
    let real_count = analyzed.composer_ast_param.unwrap_or(0);
    let is_ovr = is_overriding_method(facts.program, class_ty, m);
    if let Some(kd) = &mut m.kotlin {
        kd.modifiers.flags = kd.modifiers.flags.with(KFlags::COMPOSABLE);
        if is_ovr {
            kd.modifiers.flags = kd.modifiers.flags.with(KFlags::OVERRIDE);
        }
        let expected_value_params = analyzed
            .slots
            .iter()
            .filter(|s| matches!(s.kind, ParamSlotKind::ValueParam(_)))
            .count();
        if kd.params.len() > expected_value_params {
            kd.params.truncate(expected_value_params);
        }
        for p in &mut kd.params {
            if let Some(jvm_ty) = m.body.local(p.local).and_then(|d| d.ty.class_id()) {
                upgrade_composable_fun_type(&mut p.ty, jvm_ty, facts.program, &kp.program);
            }
        }
        return;
    }

    let kdecl = if let Some(km_fn) = kp
        .program
        .decl_of_method(m.id)
        .and_then(|decl| kp.program.index().function(decl))
    {
        build_fun_decl_from_km(m, class_id, class_ty, km_fn, real_count, facts, kp)
    } else {
        build_fun_decl_from_jvm(m, class_id, class_ty, real_count, is_ovr, facts, kp)
    };
    m.kotlin = Some(Box::new(kdecl));
}

/// Restores `KFunType::composable = true` when R8 stripped `@Composable` from `KmType::annotations`,
/// proven by the exact Compose JVM `FunctionN` arity expansion `n == k + 1 + ceil(k / 10).max(1)`.
fn upgrade_composable_fun_type(
    kty: &mut KType,
    jvm_ty: TypeId,
    program: &Program<'_>,
    kp: &crate::plan::KotlinProgram,
) {
    let Some(ft) = kty.fun_type.as_deref_mut() else {
        return;
    };
    if ft.composable || ft.suspend {
        return;
    }
    let Some(jvm_n) = function_interface_arity(program, kp, jvm_ty) else {
        return;
    };
    let k = ft.params.len() + usize::from(ft.receiver.is_some());
    let expected = k + 1 + k.div_ceil(10).max(1);
    if jvm_n == expected {
        ft.composable = true;
    }
}

/// Synthesizes a [`KotlinFunDecl`] for a metadata-stripped `@Composable` function from its JVM
/// signature, truncating trailing `Composer` + `$changed` + `$default` parameters.
fn build_fun_decl_from_jvm(
    m: &MethodAst,
    class_id: ClassId,
    class_ty: TypeId,
    real_ast_params: usize,
    is_override: bool,
    facts: &UnitFacts<'_>,
    kp: &KotlinPlanned,
) -> KotlinFunDecl {
    let visibility = if m.access.is_private() {
        KVisibility::Private
    } else if m.access.is_protected() {
        KVisibility::Protected
    } else {
        KVisibility::Public
    };
    let class_is_final = facts
        .program
        .class(class_ty)
        .is_some_and(|c| c.access.is_final() && !c.access.is_interface());
    let modality = if m.access.is_abstract() {
        Modality::Abstract
    } else if !m.access.is_final()
        && !m.access.is_static()
        && !m.access.is_private()
        && !class_is_final
    {
        Modality::Open
    } else {
        Modality::Final
    };
    let mut flags = KFlags::COMPOSABLE;
    if is_override {
        flags = flags.with(KFlags::OVERRIDE);
    }
    let (modality, flags) = jvm_body_modifiers(m.access, modality, flags);
    let mut jvm = Vec::new();
    let is_companion = kp.program.facts().companions().contains_key(&class_id)
        || (kp.program.options().stripped != crate::plan::StrippedKotlinMode::Off
            && kp
                .program
                .facts()
                .structural_companions()
                .contains_key(&class_id));
    if m.access.is_static() && (kp.program.facts().objects().contains(&class_id) || is_companion) {
        jvm.push(dexrs_ast::JvmAnnotation::Static);
    }
    if m.access.is_declared_synchronized() || (m.access.is_synchronized() && m.access.is_native()) {
        jvm.push(dexrs_ast::JvmAnnotation::Synchronized);
    }
    if m.access.is_strict() {
        jvm.push(dexrs_ast::JvmAnnotation::Strictfp);
    }
    let modifiers = KModifiers {
        visibility,
        modality,
        flags,
        jvm,
    };

    let mut params = Vec::with_capacity(real_ast_params.min(m.params.len()));
    for (vi, jp) in m.params.iter().take(real_ast_params).enumerate() {
        let jty = m.body.local(jp.local).map_or_else(
            || JType::class(facts.program.object_type()),
            |d| d.ty.clone(),
        );
        let kty = if jty.is_primitive() {
            KType::not_null(jty)
        } else {
            KType::platform(jty)
        };
        params.push(KParam {
            local: jp.local,
            name: format!("p{vi}").into_boxed_str(),
            ty: kty,
            default: None,
            vararg: false,
        });
    }

    let ret = if m.ret.is_void() || m.ret.is_primitive() {
        KType::not_null(m.ret.clone())
    } else {
        KType::platform(m.ret.clone())
    };
    let name = facts
        .symbols()
        .get_string(facts.symbols().method(m.id).name)
        .unwrap_or("m")
        .into();

    KotlinFunDecl {
        name,
        modifiers,
        type_params: Vec::new(),
        receiver: None,
        receiver_local: None,
        params,
        ret,
    }
}

/// Checks whether non-static, non-private method `m` overrides a method of the same name and JVM
/// descriptor in a superclass or interface of `class_ty`.
fn is_overriding_method(program: &Program<'_>, class_ty: TypeId, m: &MethodAst) -> bool {
    if m.access.is_static()
        || m.access.is_private()
        || matches!(m.kind, MethodKind::Constructor | MethodKind::StaticInit)
    {
        return false;
    }
    let s = program.symbols();
    let sym = s.method(m.id);
    let Some(name) = s.get_string(sym.name) else {
        return false;
    };
    let proto_desc = s.proto_descriptor(sym.proto);

    let mut visited: BTreeSet<String> = BTreeSet::new();
    let mut queue: VecDeque<String> = VecDeque::new();
    if let Some(def) = program.class(class_ty) {
        if let Some(sup) = def.superclass {
            queue.push_back(s.type_desc(sup).to_owned());
        }
        for &iface in def.interfaces.iter() {
            queue.push_back(s.type_desc(iface).to_owned());
        }
    }
    let mut steps = 0usize;
    while let Some(desc) = queue.pop_front() {
        if !visited.insert(desc.clone()) {
            continue;
        }
        steps += 1;
        if steps > 128 {
            break;
        }
        if let Some(ty) = s.lookup_type(&desc) {
            if let Some(def) = program.class(ty) {
                for dm in &def.methods {
                    if dm.access.is_static() || dm.access.is_private() {
                        continue;
                    }
                    let dsym = s.method(dm.id);
                    if s.get_string(dsym.name) == Some(name)
                        && s.proto_descriptor(dsym.proto) == proto_desc
                    {
                        return true;
                    }
                }
                if let Some(sup) = def.superclass {
                    queue.push_back(s.type_desc(sup).to_owned());
                }
                for &iface in def.interfaces.iter() {
                    queue.push_back(s.type_desc(iface).to_owned());
                }
                continue;
            }
        }
        if let Some(fw) = program.framework() {
            if let Some(ci) = fw.find(&desc) {
                for fm in ci.methods() {
                    let facc = AccessFlags(fm.access());
                    if !facc.is_static()
                        && !facc.is_private()
                        && fm.name() == name
                        && fm.descriptor() == proto_desc
                    {
                        return true;
                    }
                }
                if let Some(sup) = ci.superclass() {
                    queue.push_back(sup.to_owned());
                }
                for iface in ci.interfaces() {
                    queue.push_back(iface.to_owned());
                }
            }
        }
    }
    false
}

/// Type-parameter resolution table mapping Kotlin metadata `KmTypeParameter::id` to
/// `(JTypeVarOwner, index, name)`.
type TypeParamScope = BTreeMap<i32, (JTypeVarOwner, u16, Box<str>)>;

/// `ty`, or the primitive `slot` holds: only a value class passes unboxed as a primitive its
/// metadata type is not, and the body sees the primitive.
fn unboxed_slot(ty: KType, slot: Option<&JType>) -> KType {
    match slot {
        Some(p @ JType::Prim(x)) if *x != Prim::Void && !ty.ty.is_primitive() => {
            KType::not_null(p.clone())
        }
        _ => ty,
    }
}

/// Builds a [`KotlinFunDecl`] for a `@Composable` function from its `KmFunction` metadata
/// (works both standalone before K2a runs and compatibly when K2a is present).
fn build_fun_decl_from_km(
    m: &MethodAst,
    class_id: ClassId,
    class_ty: TypeId,
    km_fn: &KmFunction,
    real_ast_params: usize,
    facts: &UnitFacts<'_>,
    kp: &KotlinPlanned,
) -> KotlinFunDecl {
    let visibility = match km_fn.flags.visibility() {
        Some(KmVisibility::Private | KmVisibility::PrivateToThis) => KVisibility::Private,
        Some(KmVisibility::Protected) => KVisibility::Protected,
        Some(KmVisibility::Internal) => KVisibility::Internal,
        _ => KVisibility::Public,
    };
    let modality = match km_fn.flags.modality() {
        KmModality::Open => Modality::Open,
        KmModality::Abstract => Modality::Abstract,
        KmModality::Sealed => Modality::Sealed,
        KmModality::Final => Modality::Final,
    };
    let mut flags = KFlags::COMPOSABLE;
    if km_fn.flags.is_inline() {
        flags = flags.with(KFlags::INLINE);
    }
    if km_fn.flags.is_operator() {
        flags = flags.with(KFlags::OPERATOR);
    }
    if km_fn.flags.is_infix() {
        flags = flags.with(KFlags::INFIX);
    }
    if is_overriding_method(facts.program, class_ty, m) {
        flags = flags.with(KFlags::OVERRIDE);
    }
    let (modality, flags) = jvm_body_modifiers(m.access, modality, flags);
    let modifiers = KModifiers {
        visibility,
        modality,
        flags,
        jvm: Vec::new(),
    };

    // Build type-parameter scope from enclosing class + function `KmTypeParameter`s so
    // `KmClassifier::TypeParameter(id)` resolves to `JType::TypeVar` rather than `Any`.
    let mut tp_scope: TypeParamScope = BTreeMap::new();
    if let Some(meta) = kp.program.metadata(class_id) {
        if let crate::metadata::KotlinMetadata::Class(km_cls) = &meta.metadata {
            for (idx, tp) in km_cls.type_parameters.iter().enumerate() {
                if let Ok(i) = u16::try_from(idx) {
                    tp_scope.insert(
                        tp.id,
                        (
                            JTypeVarOwner::Class(class_ty),
                            i,
                            tp.name.clone().into_boxed_str(),
                        ),
                    );
                }
            }
        }
    }
    for (idx, tp) in km_fn.type_parameters.iter().enumerate() {
        if let Ok(i) = u16::try_from(idx) {
            tp_scope.insert(
                tp.id,
                (
                    JTypeVarOwner::Method(m.id),
                    i,
                    tp.name.clone().into_boxed_str(),
                ),
            );
        }
    }

    let type_params: Vec<KTypeParam> = km_fn
        .type_parameters
        .iter()
        .map(|tp| KTypeParam {
            name: tp.name.clone().into_boxed_str(),
            variance: match tp.variance {
                KmVariance::In => KVariance::In,
                KmVariance::Out => KVariance::Out,
                KmVariance::Invariant => KVariance::Invariant,
            },
            reified: tp.flags.is_reified(),
            bounds: tp
                .upper_bounds
                .iter()
                .map(|b| km_type_to_ktype(b, facts.program, &tp_scope))
                .collect(),
        })
        .collect();

    let ctx_n = km_fn.context_parameters.len();
    let has_ext = km_fn.receiver_parameter_type.is_some();
    let receiver = km_fn
        .receiver_parameter_type
        .as_ref()
        .map(|t| km_type_to_ktype(t, facts.program, &tp_scope))
        .map(|t| {
            let slot = m.params.get(ctx_n).and_then(|p| m.body.local(p.local));
            unboxed_slot(t, slot.map(|d| &d.ty))
        });
    let receiver_local = if has_ext {
        m.params.get(ctx_n).map(|p| p.local)
    } else {
        None
    };

    let val_start = ctx_n + usize::from(has_ext);
    let mut params = Vec::with_capacity(km_fn.value_parameters.len());
    for (vi, vp) in km_fn.value_parameters.iter().enumerate() {
        let ast_idx = val_start + vi;
        if ast_idx >= real_ast_params {
            break;
        }
        let Some(jp) = m.params.get(ast_idx) else {
            break;
        };
        let slot = m.body.local(jp.local).map(|d| d.ty.clone());
        let mut kty = unboxed_slot(
            km_type_to_ktype(&vp.type_, facts.program, &tp_scope),
            slot.as_ref(),
        );
        if let Some(jvm_ty) = m.body.local(jp.local).and_then(|d| d.ty.class_id()) {
            upgrade_composable_fun_type(&mut kty, jvm_ty, facts.program, &kp.program);
        }
        params.push(KParam {
            local: jp.local,
            name: vp.name.clone().into_boxed_str(),
            ty: kty,
            default: None,
            vararg: vp.vararg_element_type.is_some(),
        });
    }

    let ret = unboxed_slot(
        km_type_to_ktype(&km_fn.return_type, facts.program, &tp_scope),
        Some(&m.ret),
    );

    KotlinFunDecl {
        name: km_fn.name.clone().into_boxed_str(),
        modifiers,
        type_params,
        receiver,
        receiver_local,
        params,
        ret,
    }
}

/// Converts a decoded `KmType` to a `dexrs-ast` [`KType`], including `@Composable`, `suspend`,
/// extension-receiver function types, all 8 nullable boxed primitives, primitive arrays, `Array<T>`,
/// and type parameters.
pub(crate) fn km_type_to_ktype(
    km: &KmType,
    program: &Program<'_>,
    tp_scope: &TypeParamScope,
) -> KType {
    km_type_to_ktype_depth(km, program, tp_scope, 0)
}

fn km_type_to_ktype_depth(
    km: &KmType,
    program: &Program<'_>,
    tp_scope: &TypeParamScope,
    depth: usize,
) -> KType {
    if depth >= MAX_DEPTH {
        return KType::nullable(JType::class(program.object_type()));
    }
    let nullable = km.flags.is_nullable();
    let is_composable_ann = km
        .annotations
        .iter()
        .any(|a| a.class_name == "androidx/compose/runtime/Composable");
    let is_ext_fn = km
        .annotations
        .iter()
        .any(|a| a.class_name == "kotlin/ExtensionFunctionType");
    match &km.classifier {
        KmClassifier::Class(name) => {
            // Kotlin function type (`kotlin/FunctionN` or `kotlin/coroutines/SuspendFunctionN`)!
            let fn_kind = name
                .strip_prefix("kotlin/Function")
                .map(|s| (s, false))
                .or_else(|| {
                    name.strip_prefix("kotlin/coroutines/SuspendFunction")
                        .map(|s| (s, true))
                });
            if let Some((arity_s, is_suspend)) = fn_kind {
                if let Ok(arity) = arity_s.parse::<usize>() {
                    if arity <= 255 && arity.checked_add(1) == Some(km.arguments.len()) {
                        let mut param_tys = Vec::with_capacity(arity);
                        for a in km.arguments.iter().take(arity) {
                            let pt = match a {
                                KmTypeProjection::Type { type_, .. } => {
                                    km_type_to_ktype_depth(type_, program, tp_scope, depth + 1)
                                }
                                KmTypeProjection::Star => {
                                    KType::nullable(JType::class(program.object_type()))
                                }
                            };
                            param_tys.push(pt);
                        }
                        let receiver = if is_ext_fn && !param_tys.is_empty() {
                            Some(param_tys.remove(0))
                        } else {
                            None
                        };
                        let ret_ty = match km.arguments.last() {
                            Some(KmTypeProjection::Type { type_, .. }) => {
                                km_type_to_ktype_depth(type_, program, tp_scope, depth + 1)
                            }
                            _ => KType::not_null(JType::VOID),
                        };
                        let jvm_arity = arity.saturating_add(usize::from(is_suspend));
                        let jvm_fn_desc = format!("Lkotlin/jvm/functions/Function{jvm_arity};");
                        let base_ty = program
                            .symbols()
                            .lookup_type(&jvm_fn_desc)
                            .unwrap_or_else(|| program.object_type());
                        return KType {
                            ty: JType::class(base_ty),
                            nullable,
                            flexible: false,
                            mutable: false,
                            args: Vec::new(),
                            fun_type: Some(Box::new(KFunType {
                                receiver,
                                params: param_tys,
                                ret: ret_ty,
                                suspend: is_suspend,
                                composable: is_composable_ann,
                            })),
                        };
                    }
                }
            }

            // `kotlin/Array<T>` -> `JType::Array(elem)` with `args: [T]`.
            if name == "kotlin/Array" {
                let (elem_jty, kargs) = match km.arguments.first() {
                    Some(KmTypeProjection::Type { variance, type_ }) => {
                        let inner = km_type_to_ktype_depth(type_, program, tp_scope, depth + 1);
                        let elem = inner.ty.clone();
                        let ka = match variance {
                            KmVariance::In => KTypeArg::In(inner),
                            KmVariance::Out => KTypeArg::Out(inner),
                            KmVariance::Invariant => KTypeArg::Type(inner),
                        };
                        (elem, vec![ka])
                    }
                    Some(KmTypeProjection::Star) => {
                        (JType::class(program.object_type()), vec![KTypeArg::Star])
                    }
                    None => (JType::class(program.object_type()), Vec::new()),
                };
                return KType {
                    ty: JType::Array(Box::new(elem_jty)),
                    nullable,
                    flexible: false,
                    mutable: false,
                    args: kargs,
                    fun_type: None,
                };
            }

            let (jty, mutable) = km_class_to_jtype(name, nullable, program);
            let args: Vec<KTypeArg> = km
                .arguments
                .iter()
                .map(|a| match a {
                    KmTypeProjection::Star => KTypeArg::Star,
                    KmTypeProjection::Type { variance, type_ } => {
                        let inner = km_type_to_ktype_depth(type_, program, tp_scope, depth + 1);
                        match variance {
                            KmVariance::In => KTypeArg::In(inner),
                            KmVariance::Out => KTypeArg::Out(inner),
                            KmVariance::Invariant => KTypeArg::Type(inner),
                        }
                    }
                })
                .collect();
            let mut kt = KType {
                ty: jty,
                nullable,
                flexible: false,
                mutable,
                args,
                fun_type: None,
            };
            if kt.ty.is_void() {
                kt.nullable = false;
            }
            kt
        }
        KmClassifier::TypeParameter(id) => {
            let ty = if let Some((owner, index, name)) = tp_scope.get(id) {
                JType::TypeVar {
                    owner: *owner,
                    index: *index,
                    name: name.clone(),
                }
            } else {
                JType::class(program.object_type())
            };
            KType {
                ty,
                nullable,
                flexible: false,
                mutable: false,
                args: Vec::new(),
                fun_type: None,
            }
        }
        KmClassifier::TypeAlias(_) => KType {
            ty: JType::class(program.object_type()),
            nullable,
            flexible: false,
            mutable: false,
            args: Vec::new(),
            fun_type: None,
        },
    }
}

fn km_class_to_jtype(name: &str, nullable: bool, program: &Program<'_>) -> (JType, bool) {
    let s = program.symbols();
    let cls =
        |desc: &str| JType::class(s.lookup_type(desc).unwrap_or_else(|| program.object_type()));
    match name {
        "kotlin/Unit" => return (JType::VOID, false),
        "kotlin/Boolean" if !nullable => return (JType::Prim(Prim::Boolean), false),
        "kotlin/Byte" if !nullable => return (JType::Prim(Prim::Byte), false),
        "kotlin/Short" if !nullable => return (JType::Prim(Prim::Short), false),
        "kotlin/Char" if !nullable => return (JType::Prim(Prim::Char), false),
        "kotlin/Int" if !nullable => return (JType::Prim(Prim::Int), false),
        "kotlin/Long" if !nullable => return (JType::Prim(Prim::Long), false),
        "kotlin/Float" if !nullable => return (JType::Prim(Prim::Float), false),
        "kotlin/Double" if !nullable => return (JType::Prim(Prim::Double), false),
        // All 8 nullable boxed primitives:
        "kotlin/Boolean" => return (cls("Ljava/lang/Boolean;"), false),
        "kotlin/Byte" => return (cls("Ljava/lang/Byte;"), false),
        "kotlin/Short" => return (cls("Ljava/lang/Short;"), false),
        "kotlin/Char" => return (cls("Ljava/lang/Character;"), false),
        "kotlin/Int" => return (cls("Ljava/lang/Integer;"), false),
        "kotlin/Long" => return (cls("Ljava/lang/Long;"), false),
        "kotlin/Float" => return (cls("Ljava/lang/Float;"), false),
        "kotlin/Double" => return (cls("Ljava/lang/Double;"), false),
        // All 8 primitive arrays:
        "kotlin/BooleanArray" => {
            return (JType::Array(Box::new(JType::Prim(Prim::Boolean))), false);
        }
        "kotlin/ByteArray" => return (JType::Array(Box::new(JType::Prim(Prim::Byte))), false),
        "kotlin/ShortArray" => return (JType::Array(Box::new(JType::Prim(Prim::Short))), false),
        "kotlin/CharArray" => return (JType::Array(Box::new(JType::Prim(Prim::Char))), false),
        "kotlin/IntArray" => return (JType::Array(Box::new(JType::Prim(Prim::Int))), false),
        "kotlin/LongArray" => return (JType::Array(Box::new(JType::Prim(Prim::Long))), false),
        "kotlin/FloatArray" => return (JType::Array(Box::new(JType::Prim(Prim::Float))), false),
        "kotlin/DoubleArray" => return (JType::Array(Box::new(JType::Prim(Prim::Double))), false),
        // Standard Kotlin/JVM mapped classes:
        "kotlin/String" => return (cls("Ljava/lang/String;"), false),
        "kotlin/CharSequence" => return (cls("Ljava/lang/CharSequence;"), false),
        "kotlin/Number" => return (cls("Ljava/lang/Number;"), false),
        "kotlin/Comparable" => return (cls("Ljava/lang/Comparable;"), false),
        "kotlin/Throwable" => return (cls("Ljava/lang/Throwable;"), false),
        "kotlin/Any" => return (JType::class(program.object_type()), false),
        "kotlin/collections/Iterable" => return (cls("Ljava/lang/Iterable;"), false),
        "kotlin/collections/MutableIterable" => return (cls("Ljava/lang/Iterable;"), true),
        "kotlin/collections/Iterator" => return (cls("Ljava/util/Iterator;"), false),
        "kotlin/collections/MutableIterator" => return (cls("Ljava/util/Iterator;"), true),
        "kotlin/collections/Collection" => return (cls("Ljava/util/Collection;"), false),
        "kotlin/collections/MutableCollection" => return (cls("Ljava/util/Collection;"), true),
        "kotlin/collections/List" => return (cls("Ljava/util/List;"), false),
        "kotlin/collections/MutableList" => return (cls("Ljava/util/List;"), true),
        "kotlin/collections/Set" => return (cls("Ljava/util/Set;"), false),
        "kotlin/collections/MutableSet" => return (cls("Ljava/util/Set;"), true),
        "kotlin/collections/Map" => return (cls("Ljava/util/Map;"), false),
        "kotlin/collections/MutableMap" => return (cls("Ljava/util/Map;"), true),
        _ => {}
    }
    let desc = crate::class_descriptor(name);
    let ty = s
        .lookup_type(&desc)
        .unwrap_or_else(|| program.object_type());
    (JType::class(ty), false)
}

// ============================================================================
// 2. restart group
// ============================================================================

fn run_restart_group(unit: &mut UnitAst, facts: &UnitFacts<'_>, fuel: &mut Fuel) -> bool {
    let Some(kp) = kotlin_plan(facts) else {
        return false;
    };
    if kp.program.options().compose_plain {
        return false;
    }

    let mut tails_to_hide: Vec<(ClassId, Option<MethodId>)> = Vec::new();
    let mut changed = false;

    'outer: for c in &mut unit.classes {
        if c.hidden.is_some() {
            continue;
        }
        for member in &mut c.members {
            let MemberAst::Method(m) = member else {
                continue;
            };
            if m.hidden.is_some() || m.has_no_body() || m.compose.is_none() {
                continue;
            }
            if fuel.consume(1).is_err() {
                break 'outer;
            }
            let analyzed = match analyze_in_unit(facts, kp, m.id, fuel) {
                Ok(a) => a,
                Err(e) => {
                    log_plan_mismatch(m, "restart group", &e);
                    continue;
                }
            };
            let composer_local = analyzed
                .composer_ast_param
                .and_then(|idx| m.params.get(idx))
                .map(|p| p.local);
            let mut local_changed = false;
            let mut replaced_composer_locals: Vec<LocalId> = Vec::new();
            remove_restart_stmts(
                &mut m.body.stmts,
                &analyzed,
                &mut replaced_composer_locals,
                &mut local_changed,
                0,
            );
            if let Some(cl) = composer_local {
                for dead_c in replaced_composer_locals {
                    if dead_c != cl {
                        replace_local_in_stmts(&mut m.body.stmts, dead_c, cl, 0);
                    }
                }
            }
            for t in &analyzed.elision.restart {
                tails_to_hide.push((t.class, t.implementation));
            }
            if local_changed {
                m.kotlin_log.push(("restart group", KLog::Rewrite));
                changed = true;
            }
        }
    }

    let mut seen_tails: BTreeSet<(ClassId, Option<MethodId>)> = BTreeSet::new();
    let mut ext_restart_cache: BTreeMap<(ClassId, MethodId), bool> = BTreeMap::new();
    for (cid, imp) in tails_to_hide {
        if !seen_tails.insert((cid, imp)) {
            continue;
        }
        let reason = HiddenReason::new(HideKind::Kotlin(KotlinHide::ComposeRestart));
        let can_hide_class =
            can_hide_restart_class(unit, facts, kp, cid, fuel, &mut ext_restart_cache);
        if can_hide_class && hide::hide(unit, MemberKey::Class(cid), reason.clone()) {
            changed = true;
        }
        if let Some(mid) = imp {
            let refs = printed_refs_without(unit, facts.symbols(), MemberKey::Method(mid));
            if !refs.truncated
                && !refs.refers_to(unit, MemberKey::Method(mid))
                && hide::hide(unit, MemberKey::Method(mid), reason)
            {
                changed = true;
            }
        }
    }
    changed
}

/// Checks whether restart lambda class `cid` residing in `unit` can be safely hidden.
///
/// Same-unit references are verified directly on the transformed AST via `printed_refs_without`.
/// Every cross-unit reference (from another unit `B`, across type, method, and field xrefs) must
/// belong to a Kotlin composable whose verified Compose analysis owns `cid` in `elision.restart`
/// and leaves no surviving reference to `cid` outside its deleted Compose scaffolding.
fn can_hide_restart_class(
    unit: &UnitAst,
    facts: &UnitFacts<'_>,
    kp: &KotlinPlanned,
    cid: ClassId,
    fuel: &mut Fuel,
    ext_cache: &mut BTreeMap<(ClassId, MethodId), bool>,
) -> bool {
    let Some(c) = unit.class(cid) else {
        return false;
    };
    let Some(def) = facts.program.get_class_by_id(cid) else {
        return false;
    };
    let tail_methods: BTreeSet<MethodId> = def.methods.iter().map(|m| m.id).collect();
    let mut ext_methods: BTreeSet<MethodId> = BTreeSet::new();
    for site in facts.program.xrefs_to_type(c.ty) {
        if !tail_methods.contains(&site.method) {
            ext_methods.insert(site.method);
        }
    }
    for &tm in &tail_methods {
        for site in facts.program.xrefs_to_method(tm) {
            if !tail_methods.contains(&site.method) {
                ext_methods.insert(site.method);
            }
        }
    }
    for f in &def.fields {
        for site in facts.program.xrefs_to_field(f.id) {
            if !tail_methods.contains(&site.method) {
                ext_methods.insert(site.method);
            }
        }
    }

    for ext_m in ext_methods {
        let Some((rc, _)) = facts.program.method_def(ext_m) else {
            return false;
        };
        let Some(ru) = facts.plan.unit_of(rc.id) else {
            return false;
        };
        if ru == facts.unit {
            // Same-unit references are checked below via `printed_refs_without`.
            continue;
        }
        let verified = if let Some(&cached) = ext_cache.get(&(cid, ext_m)) {
            cached
        } else {
            let ok = verify_external_restart_owner(facts, kp, cid, c.ty, ru, ext_m, fuel);
            ext_cache.insert((cid, ext_m), ok);
            ok
        };
        if !verified {
            return false;
        }
    }

    let refs = printed_refs_without(unit, facts.symbols(), MemberKey::Class(cid));
    !refs.truncated && !refs.refers_to(unit, MemberKey::Class(cid))
}

fn verify_external_restart_owner(
    facts: &UnitFacts<'_>,
    kp: &KotlinPlanned,
    cid: ClassId,
    class_ty: TypeId,
    ext_unit: dexrs_idioms::UnitId,
    ext_m: MethodId,
    fuel: &mut Fuel,
) -> bool {
    if !kp.units.is_kotlin_unit(ext_unit)
        || !kp.program.facts().is_composable(ext_m)
        || kp.program.options().compose_plain
    {
        return false;
    }
    if fuel.consume(1).is_err() {
        return false;
    }
    let Some(ext_ir) = (facts.lift_other)(ext_m) else {
        return false;
    };
    let lang_fn = |u| kp.units.is_kotlin_unit(u);
    let unit_of = |c| facts.plan.unit_of(c);
    let added = facts.plan.stage().map(dexrs_idioms::StagePlan::added_refs);
    let start_rem = fuel.remaining();
    let cx = PlanCx::new(
        facts.program,
        &kp.program,
        &lang_fn,
        &unit_of,
        added,
        facts.lift_other,
        Fuel::new(start_rem),
    );
    let res = analyze_method(&cx, ext_m, &ext_ir);
    let spent = start_rem.saturating_sub(cx.fuel_left());
    let _ = fuel.consume(spent);
    let Ok(ext_analyzed) = res else {
        return false;
    };
    if !ext_analyzed.elision.restart.iter().any(|t| t.class == cid) {
        return false;
    }
    let del_bbs: BTreeSet<dexrs_ir::BlockId> = ext_analyzed
        .elision
        .deleted_blocks
        .iter()
        .copied()
        .collect();
    let del_iis: BTreeSet<dexrs_ir::InstId> = ext_analyzed
        .elision
        .deleted_insts
        .iter()
        .map(|&(ii, _)| ii)
        .collect();
    for (bi, blk) in ext_ir.blocks.iter().enumerate() {
        let bid = dexrs_ir::BlockId(u32::try_from(bi).unwrap_or(u32::MAX));
        if del_bbs.contains(&bid) {
            continue;
        }
        for &ii in &blk.insts {
            if del_iis.contains(&ii) {
                continue;
            }
            if inst_references_type(facts.program, &ext_ir, ii, class_ty) {
                return false;
            }
        }
    }
    true
}

fn inst_references_type(
    program: &Program<'_>,
    ir: &dexrs_ir::MethodIr,
    ii: dexrs_ir::InstId,
    target_ty: TypeId,
) -> bool {
    let Some(inst) = ir.inst(ii) else {
        return false;
    };
    let s = program.symbols();
    let matches_ty = |ty: TypeId| -> bool {
        ty == target_ty || s.type_desc(ty).trim_start_matches('[') == s.type_desc(target_ty)
    };
    match inst.op {
        dexrs_ir::Op::Const {
            value: dexrs_ir::ConstValue::Class(ty),
            ..
        }
        | dexrs_ir::Op::InstanceOf { ty, .. }
        | dexrs_ir::Op::CheckCast { ty, .. }
        | dexrs_ir::Op::NewInstance { ty, .. }
        | dexrs_ir::Op::NewArray { ty, .. }
        | dexrs_ir::Op::FilledNewArray { ty, .. } => matches_ty(ty),
        dexrs_ir::Op::StaticGet {
            field: dexrs_ir::FieldTarget::Field(f),
            ..
        }
        | dexrs_ir::Op::StaticPut { field: f, .. }
        | dexrs_ir::Op::InstanceGet { field: f, .. }
        | dexrs_ir::Op::InstancePut { field: f, .. } => {
            let fs = s.field(f);
            matches_ty(fs.class) || matches_ty(fs.ty)
        }
        dexrs_ir::Op::Invoke {
            target: InvokeTarget::Method(m),
            ..
        } => matches_ty(s.method(m).class),
        _ => false,
    }
}

fn remove_restart_stmts(
    stmts: &mut Vec<Stmt>,
    analyzed: &AnalyzedCompose,
    replaced_composer_locals: &mut Vec<LocalId>,
    changed: &mut bool,
    depth: usize,
) {
    if depth >= MAX_DEPTH {
        return;
    }
    let mut i = 0usize;
    while i < stmts.len() {
        let remove = match stmts.get(i) {
            Some(s) => is_restart_scaffolding_stmt(s, analyzed),
            None => false,
        };
        if remove {
            if let Some(s) = stmts.get(i) {
                match s {
                    Stmt::Declare {
                        local,
                        init: Some(init),
                    } if expr_is_start_restart(init, analyzed) => {
                        replaced_composer_locals.push(*local);
                    }
                    Stmt::Expr(e) => {
                        if let ExprKind::Assign { target, value, .. } = &e.kind {
                            if let ExprKind::Local(l) = target.kind {
                                if expr_is_start_restart(value, analyzed) {
                                    replaced_composer_locals.push(l);
                                }
                            }
                        }
                    }
                    _ => {}
                }
            }
            stmts.remove(i);
            *changed = true;
            continue;
        }
        if let Some(s) = stmts.get_mut(i) {
            visit_stmt_children_mut(s, &mut |list| {
                remove_restart_stmts(list, analyzed, replaced_composer_locals, changed, depth + 1);
            });
        }
        i += 1;
    }
}

fn expr_is_start_restart(e: &Expr, analyzed: &AnalyzedCompose) -> bool {
    e.prov
        .and_then(|p| analyzed.deleted_ats.get(&p.at))
        .is_some_and(|&r| r == ComposeRole::StartRestartGroup)
        || matches!(&e.kind, ExprKind::Cast { e: inner, .. } if expr_is_start_restart(inner, analyzed))
}

fn replace_local_in_stmts(stmts: &mut [Stmt], from: LocalId, to: LocalId, depth: usize) {
    if depth >= MAX_DEPTH {
        return;
    }
    for s in stmts {
        visit_stmt_exprs_mut(s, &mut |e| replace_local_in_expr(e, from, to, depth + 1));
        visit_stmt_children_mut(s, &mut |list| {
            replace_local_in_stmts(list, from, to, depth + 1);
        });
    }
}

fn replace_local_in_expr(e: &mut Expr, from: LocalId, to: LocalId, depth: usize) {
    if depth >= MAX_DEPTH {
        return;
    }
    if let ExprKind::Local(l) = &mut e.kind {
        if *l == from {
            *l = to;
        }
        return;
    }
    for_each_expr_child_mut(e, &mut |child| match child {
        ChildMut::Expr(c) => replace_local_in_expr(c, from, to, depth + 1),
        ChildMut::Block(b) => {
            replace_local_in_stmts(&mut b.stmts, from, to, depth + 1);
            if let Some(v) = &mut b.value {
                replace_local_in_expr(v, from, to, depth + 1);
            }
        }
        ChildMut::Stmts(list) => replace_local_in_stmts(list, from, to, depth + 1),
    });
}

fn is_restart_scaffolding_stmt(s: &Stmt, analyzed: &AnalyzedCompose) -> bool {
    match s {
        Stmt::Expr(e) | Stmt::Declare { init: Some(e), .. } => expr_has_role(
            e,
            analyzed,
            &[
                ComposeRole::StartRestartGroup,
                ComposeRole::EndRestartGroup,
                ComposeRole::UpdateScope,
                ComposeRole::RestartLambda,
            ],
        ),
        Stmt::If { then, else_, .. } => {
            let then_is_tail = !then.is_empty()
                && then.iter().all(|t| {
                    is_restart_scaffolding_stmt(t, analyzed) || matches!(t, Stmt::Comment(_))
                });
            let else_empty = else_.is_empty()
                || else_.iter().all(|t| {
                    is_restart_scaffolding_stmt(t, analyzed) || matches!(t, Stmt::Comment(_))
                });
            then_is_tail && else_empty
        }
        _ => false,
    }
}

fn expr_has_role(e: &Expr, analyzed: &AnalyzedCompose, wanted: &[ComposeRole]) -> bool {
    if let Some(prov) = e.prov {
        if let Some(&role) = analyzed.deleted_ats.get(&prov.at) {
            if wanted.contains(&role) {
                return true;
            }
        }
    }
    match &e.kind {
        ExprKind::Assign { value, .. } | ExprKind::Cast { e: value, .. } => {
            expr_has_role(value, analyzed, wanted)
        }
        ExprKind::PropertyRead {
            prop: dexrs_ast::PropRef::JavaGetter { get: m, .. },
            ..
        } => {
            (wanted.contains(&ComposeRole::GetSkipping) && analyzed.roles.get_skipping.contains(m))
                || (wanted.contains(&ComposeRole::GetDefaultsInvalid)
                    && analyzed.roles.get_defaults_invalid.contains(m))
                || (wanted.contains(&ComposeRole::IsTraceInProgress)
                    && analyzed.roles.is_trace_in_progress.contains(m))
                || (wanted.contains(&ComposeRole::Empty) && analyzed.roles.get_empty.contains(m))
        }
        ExprKind::Call {
            target: InvokeTarget::Method(m),
            ..
        } => {
            (wanted.contains(&ComposeRole::StartRestartGroup)
                && analyzed.roles.start_restart_group.contains(m))
                || (wanted.contains(&ComposeRole::EndRestartGroup)
                    && analyzed.roles.end_restart_group.contains(m))
                || (wanted.contains(&ComposeRole::UpdateScope)
                    && analyzed.roles.update_scope.contains(m))
                || (wanted.contains(&ComposeRole::SkipToGroupEnd)
                    && analyzed.roles.skip_to_group_end.contains(m))
                || (wanted.contains(&ComposeRole::GetSkipping)
                    && (analyzed.roles.get_skipping.contains(m)
                        || analyzed.roles.should_execute.contains(m)))
                || (wanted.contains(&ComposeRole::IsTraceInProgress)
                    && analyzed.roles.is_trace_in_progress.contains(m))
                || (wanted.contains(&ComposeRole::TraceEventStart)
                    && analyzed.roles.trace_event_start.contains(m))
                || (wanted.contains(&ComposeRole::TraceEventEnd)
                    && analyzed.roles.trace_event_end.contains(m))
                || (wanted.contains(&ComposeRole::StartDefaults)
                    && analyzed.roles.start_defaults.contains(m))
                || (wanted.contains(&ComposeRole::EndDefaults)
                    && analyzed.roles.end_defaults.contains(m))
                || (wanted.contains(&ComposeRole::GetDefaultsInvalid)
                    && analyzed.roles.get_defaults_invalid.contains(m))
                || (wanted.contains(&ComposeRole::StartReplaceGroup)
                    && analyzed.roles.start_replace_group.contains(m))
                || (wanted.contains(&ComposeRole::EndReplaceGroup)
                    && analyzed.roles.end_replace_group.contains(m))
                || (wanted.contains(&ComposeRole::Changed) && analyzed.roles.is_changed(*m))
        }
        ExprKind::PropertyRead { prop, .. } => match prop {
            PropRef::JavaGetter { get, .. } => {
                (wanted.contains(&ComposeRole::GetSkipping)
                    && analyzed.roles.get_skipping.contains(get))
                    || (wanted.contains(&ComposeRole::GetDefaultsInvalid)
                        && analyzed.roles.get_defaults_invalid.contains(get))
                    || (wanted.contains(&ComposeRole::IsTraceInProgress)
                        && analyzed.roles.is_trace_in_progress.contains(get))
            }
            PropRef::Kotlin(_) => {
                // Provenance already checked above; also handle Kotlin property getter on Composer
                // if `prov` was stripped by a pass.
                false
            }
        },
        _ => false,
    }
}

// ============================================================================
// 3. skip
// ============================================================================

fn run_skip(unit: &mut UnitAst, facts: &UnitFacts<'_>, fuel: &mut Fuel) -> bool {
    let Some(kp) = kotlin_plan(facts) else {
        return false;
    };
    if kp.program.options().compose_plain {
        return false;
    }
    let mut changed = false;
    for c in &mut unit.classes {
        if c.hidden.is_some() {
            continue;
        }
        for member in &mut c.members {
            let MemberAst::Method(m) = member else {
                continue;
            };
            if m.hidden.is_some() || m.has_no_body() || m.compose.is_none() {
                continue;
            }
            if fuel.consume(1).is_err() {
                return changed;
            }
            let analyzed = match analyze_in_unit(facts, kp, m.id, fuel) {
                Ok(a) => a,
                Err(e) => {
                    log_plan_mismatch(m, "skip", &e);
                    continue;
                }
            };
            let mut local_changed = false;
            // Collect locals holding `$changed` / `$dirty` masks (initialized from `$changed`
            // params or `ComposeRole::Mask`/`Changed`).
            let dirty_locals = collect_dirty_locals(m, &analyzed);
            elide_skip_stmts(
                &mut m.body.stmts,
                &analyzed,
                &dirty_locals,
                &mut local_changed,
                0,
            );
            if local_changed {
                m.kotlin_log.push(("skip", KLog::Rewrite));
                changed = true;
            }
        }
    }
    changed
}

fn collect_dirty_locals(m: &MethodAst, analyzed: &AnalyzedCompose) -> BTreeSet<LocalId> {
    let mut out = BTreeSet::new();
    let Some(c_pos) = analyzed.composer_ast_param else {
        return out;
    };
    for w in 0..analyzed.changed_count {
        if let Some(p) = m.params.get(c_pos + 1 + w) {
            out.insert(p.local);
        }
    }
    let mut default_locals = BTreeSet::new();
    for d in 0..analyzed.default_count {
        if let Some(p) = m.params.get(c_pos + 1 + analyzed.changed_count + d) {
            default_locals.insert(p.local);
        }
    }
    // Propagate through declarations/assignments from `$changed` / `ComposeRole::Mask` / `Changed`
    // (never absorbing `$default & const` test locals needed by `defaults group`).
    let mut grow = true;
    while grow {
        grow = false;
        for s in &m.body.stmts {
            match s {
                Stmt::Declare {
                    local,
                    init: Some(e),
                } if !out.contains(local)
                    && !is_default_mask_and(
                        e,
                        &default_locals.iter().copied().collect::<Vec<_>>(),
                    )
                    && !expr_mentions_remember(e, analyzed)
                    && is_dirty_expr(e, analyzed, &out, 0) =>
                {
                    out.insert(*local);
                    grow = true;
                }
                Stmt::Expr(e) => {
                    if let ExprKind::Assign { target, value, .. } = &e.kind {
                        if let ExprKind::Local(l) = target.kind {
                            if !out.contains(&l)
                                && !expr_mentions_remember(value, analyzed)
                                && is_dirty_expr(value, analyzed, &out, 0)
                            {
                                out.insert(l);
                                grow = true;
                            }
                        }
                    }
                }
                _ => {}
            }
        }
    }
    out
}

fn is_dirty_expr(
    e: &Expr,
    analyzed: &AnalyzedCompose,
    dirty_locals: &BTreeSet<LocalId>,
    depth: usize,
) -> bool {
    if depth >= MAX_DEPTH {
        return false;
    }
    if expr_has_role(e, analyzed, &[ComposeRole::Mask, ComposeRole::Changed]) {
        return true;
    }
    match &e.kind {
        ExprKind::Local(l) => dirty_locals.contains(l),
        ExprKind::Binary {
            op: JBinOp::And | JBinOp::Or | JBinOp::Shl | JBinOp::Shr | JBinOp::Ushr,
            l,
            r,
        } => {
            let l_dirty = is_dirty_expr(l, analyzed, dirty_locals, depth + 1);
            let r_dirty = is_dirty_expr(r, analyzed, dirty_locals, depth + 1);
            (l_dirty || const_i64(l).is_some())
                && (r_dirty || const_i64(r).is_some())
                && (l_dirty || r_dirty)
        }
        ExprKind::Cond { c, t, e } => {
            (expr_has_role(c, analyzed, &[ComposeRole::Changed, ComposeRole::Mask])
                || is_dirty_expr(c, analyzed, dirty_locals, depth + 1))
                && const_i64(t).is_some()
                && const_i64(e).is_some()
        }
        _ => false,
    }
}

fn elide_skip_stmts(
    stmts: &mut Vec<Stmt>,
    analyzed: &AnalyzedCompose,
    dirty_locals: &BTreeSet<LocalId>,
    changed: &mut bool,
    depth: usize,
) {
    if depth >= MAX_DEPTH {
        return;
    }
    let mut i = 0usize;
    while i < stmts.len() {
        // Case 1a: Skip-test `If` whose one arm ONLY calls `skipToGroupEnd()`: unwrap the other arm!
        // Case 1b: Nested pre-tidy skip-test `if ((changed & M) == V) { if (c.getSkipping()) { skipToGroupEnd(); return; } } body`
        //          or `if ((changed & M) == V) { if (c.getSkipping()) skipToGroupEnd() else body } else { body }`.
        let unwrap_choice = match stmts.get(i) {
            Some(Stmt::If { cond, then, else_ }) => {
                let cond_is_skip = expr_mentions_role(cond, analyzed, &[ComposeRole::GetSkipping]);
                if cond_is_skip {
                    if is_skip_only_branch(else_, analyzed) {
                        Some(true) // keep `then`
                    } else if is_skip_only_branch(then, analyzed) {
                        Some(false) // keep `else_`
                    } else {
                        None
                    }
                } else if is_dirty_test_cond(cond, analyzed, dirty_locals)
                    && else_.is_empty()
                    && is_nested_skip_only_branch(then, analyzed)
                {
                    Some(false) // drop the whole skip-only guard
                } else {
                    None
                }
            }
            _ => None,
        };
        if let Some(keep_then) = unwrap_choice {
            if let Stmt::If {
                mut then,
                mut else_,
                ..
            } = stmts.remove(i)
            {
                let kept = if keep_then {
                    std::mem::take(&mut then)
                } else {
                    std::mem::take(&mut else_)
                };
                stmts.splice(i..i, kept);
                *changed = true;
                continue;
            }
        }

        // Case 1c: `if ((changed & M) == V) { if (c.getSkipping()) skipToGroupEnd(); else body } else { body }`
        let nested_unwrap = match stmts.get(i) {
            Some(Stmt::If { cond, then, else_ })
                if is_dirty_test_cond(cond, analyzed, dirty_locals) && !else_.is_empty() =>
            {
                let mut only_inner_skip = false;
                if let [
                    Stmt::If {
                        cond: ic,
                        then: it,
                        else_: ie,
                    },
                ] = then.as_slice()
                {
                    if expr_mentions_role(ic, analyzed, &[ComposeRole::GetSkipping])
                        && (is_skip_only_branch(it, analyzed) || is_skip_only_branch(ie, analyzed))
                    {
                        only_inner_skip = true;
                    }
                }
                only_inner_skip
            }
            _ => false,
        };
        if nested_unwrap {
            if let Stmt::If { mut else_, .. } = stmts.remove(i) {
                let kept = std::mem::take(&mut else_);
                stmts.splice(i..i, kept);
                *changed = true;
                continue;
            }
        }

        // Case 2: `$dirty` computation statement or `if (($changed & M) == 0) { $dirty |= ... }`
        let drop_dirty = match stmts.get(i) {
            Some(s) => is_dirty_build_stmt(s, analyzed, dirty_locals),
            None => false,
        };
        if drop_dirty {
            stmts.remove(i);
            *changed = true;
            continue;
        }

        if let Some(s) = stmts.get_mut(i) {
            visit_stmt_children_mut(s, &mut |list| {
                elide_skip_stmts(list, analyzed, dirty_locals, changed, depth + 1);
            });
        }
        i += 1;
    }
}

fn is_dirty_test_cond(
    cond: &Expr,
    analyzed: &AnalyzedCompose,
    dirty_locals: &BTreeSet<LocalId>,
) -> bool {
    match &cond.kind {
        ExprKind::Binary {
            op: JBinOp::Eq | JBinOp::Ne,
            l,
            r,
        } => {
            (is_dirty_expr(l, analyzed, dirty_locals, 0) && const_i64(r).is_some())
                || (is_dirty_expr(r, analyzed, dirty_locals, 0) && const_i64(l).is_some())
        }
        ExprKind::Unary { e, .. } => is_dirty_test_cond(e, analyzed, dirty_locals),
        _ => is_dirty_expr(cond, analyzed, dirty_locals, 0),
    }
}

fn is_nested_skip_only_branch(branch: &[Stmt], analyzed: &AnalyzedCompose) -> bool {
    if is_skip_only_branch(branch, analyzed) {
        return true;
    }
    if let [Stmt::If { cond, then, else_ }] = branch {
        if expr_mentions_role(cond, analyzed, &[ComposeRole::GetSkipping])
            && else_.is_empty()
            && is_skip_only_branch(then, analyzed)
        {
            return true;
        }
    }
    false
}

fn is_skip_only_branch(branch: &[Stmt], analyzed: &AnalyzedCompose) -> bool {
    let mut saw_skip = false;
    for s in branch {
        match s {
            Stmt::Comment(_) | Stmt::Return(None) => {}
            Stmt::Return(Some(_)) if saw_skip => {}
            Stmt::Expr(e) if expr_has_role(e, analyzed, &[ComposeRole::SkipToGroupEnd]) => {
                saw_skip = true;
            }
            Stmt::Expr(e) => {
                // Allow dead local copy `v = p` inside skip branch before `endRestartGroup`.
                if matches!(e.kind, ExprKind::Assign { .. }) {
                    continue;
                }
                return false;
            }
            _ => return false,
        }
    }
    saw_skip
}

fn is_dirty_build_stmt(
    s: &Stmt,
    analyzed: &AnalyzedCompose,
    dirty_locals: &BTreeSet<LocalId>,
) -> bool {
    match s {
        Stmt::Declare {
            local,
            init: Some(e),
        } => dirty_locals.contains(local) && !expr_mentions_remember(e, analyzed),
        Stmt::Expr(e) => {
            if let ExprKind::Assign { target, value, .. } = &e.kind {
                if let ExprKind::Local(l) = target.kind {
                    if dirty_locals.contains(&l) && !expr_mentions_remember(value, analyzed) {
                        return true;
                    }
                }
            }
            false
        }
        Stmt::If { then, else_, .. } => {
            !then.is_empty()
                && then.iter().all(|t| {
                    is_dirty_build_stmt(t, analyzed, dirty_locals) || matches!(t, Stmt::Comment(_))
                })
                && else_.iter().all(|t| {
                    is_dirty_build_stmt(t, analyzed, dirty_locals) || matches!(t, Stmt::Comment(_))
                })
        }
        _ => false,
    }
}

fn expr_mentions_remember(e: &Expr, analyzed: &AnalyzedCompose) -> bool {
    if let Some(prov) = e.prov {
        if analyzed.remember_scaffolding_ats.contains(&prov.at) {
            return true;
        }
        if let Some(&role) = analyzed.deleted_ats.get(&prov.at) {
            if matches!(
                role,
                ComposeRole::RememberKey
                    | ComposeRole::RememberedValue
                    | ComposeRole::RememberParam { .. }
            ) {
                return true;
            }
        }
    }
    let mut found = false;
    e.for_each_child(|c| {
        if !found && expr_mentions_remember(c, analyzed) {
            found = true;
        }
    });
    found
}

fn expr_mentions_role(e: &Expr, analyzed: &AnalyzedCompose, wanted: &[ComposeRole]) -> bool {
    if expr_has_role(e, analyzed, wanted) {
        return true;
    }
    let mut found = false;
    e.for_each_child(|c| {
        if !found && expr_mentions_role(c, analyzed, wanted) {
            found = true;
        }
    });
    found
}

// ============================================================================
// 4. trace
// ============================================================================

fn run_trace(unit: &mut UnitAst, facts: &UnitFacts<'_>, fuel: &mut Fuel) -> bool {
    let Some(kp) = kotlin_plan(facts) else {
        return false;
    };
    if kp.program.options().compose_plain {
        return false;
    }
    let mut changed = false;
    for c in &mut unit.classes {
        if c.hidden.is_some() {
            continue;
        }
        for member in &mut c.members {
            let MemberAst::Method(m) = member else {
                continue;
            };
            if m.hidden.is_some() || m.has_no_body() || m.compose.is_none() {
                continue;
            }
            if fuel.consume(1).is_err() {
                return changed;
            }
            let analyzed = match analyze_in_unit(facts, kp, m.id, fuel) {
                Ok(a) => a,
                Err(e) => {
                    log_plan_mismatch(m, "trace", &e);
                    continue;
                }
            };
            let mut local_changed = false;
            remove_trace_stmts(&mut m.body.stmts, &analyzed, &mut local_changed, 0);
            if local_changed {
                m.kotlin_log.push(("trace", KLog::Rewrite));
                changed = true;
            }
        }
    }
    changed
}

fn remove_trace_stmts(
    stmts: &mut Vec<Stmt>,
    analyzed: &AnalyzedCompose,
    changed: &mut bool,
    depth: usize,
) {
    if depth >= MAX_DEPTH {
        return;
    }
    let mut i = 0usize;
    while i < stmts.len() {
        let drop = match stmts.get(i) {
            Some(Stmt::If { cond, then, else_ }) => {
                expr_mentions_role(cond, analyzed, &[ComposeRole::IsTraceInProgress])
                    && else_.is_empty()
                    && then.iter().all(|t| match t {
                        Stmt::Expr(e) => expr_has_role(
                            e,
                            analyzed,
                            &[ComposeRole::TraceEventStart, ComposeRole::TraceEventEnd],
                        ),
                        Stmt::Comment(_) => true,
                        _ => false,
                    })
            }
            Some(Stmt::Expr(e)) => expr_has_role(
                e,
                analyzed,
                &[
                    ComposeRole::IsTraceInProgress,
                    ComposeRole::TraceEventStart,
                    ComposeRole::TraceEventEnd,
                ],
            ),
            _ => false,
        };
        if drop {
            stmts.remove(i);
            *changed = true;
            continue;
        }
        if let Some(s) = stmts.get_mut(i) {
            visit_stmt_children_mut(s, &mut |list| {
                remove_trace_stmts(list, analyzed, changed, depth + 1);
            });
        }
        i += 1;
    }
}

// ============================================================================
// 5. defaults group
// ============================================================================

fn run_defaults_group(unit: &mut UnitAst, facts: &UnitFacts<'_>, fuel: &mut Fuel) -> bool {
    let Some(kp) = kotlin_plan(facts) else {
        return false;
    };
    if kp.program.options().compose_plain {
        return false;
    }
    let mut changed = false;
    for c in &mut unit.classes {
        if c.hidden.is_some() {
            continue;
        }
        for member in &mut c.members {
            let MemberAst::Method(m) = member else {
                continue;
            };
            if m.hidden.is_some() || m.has_no_body() || m.compose.is_none() {
                continue;
            }
            if fuel.consume(1).is_err() {
                return changed;
            }
            let analyzed = match analyze_in_unit(facts, kp, m.id, fuel) {
                Ok(a) => a,
                Err(e) => {
                    log_plan_mismatch(m, "defaults group", &e);
                    continue;
                }
            };
            if analyzed.default_count == 0 {
                continue;
            }
            let Some(c_pos) = analyzed.composer_ast_param else {
                continue;
            };
            let default_locals: Vec<LocalId> = (0..analyzed.default_count)
                .filter_map(|d| {
                    m.params
                        .get(c_pos + 1 + analyzed.changed_count + d)
                        .map(|p| p.local)
                })
                .collect();
            let mut local_changed = false;
            // 1. Unwrap `startDefaults(); if (($changed & 1) == 0 || c.getDefaultsInvalid()) { defaults } else { c.skipToGroupEnd(); } endDefaults();`.
            unwrap_defaults_group(&mut m.body.stmts, &analyzed, &mut local_changed);
            // 2. Collect locals holding `$default & const` (e.g. `int i2 = i & 2;`).
            let mut default_test_locals: BTreeSet<LocalId> = BTreeSet::new();
            for s in &m.body.stmts {
                if let Stmt::Declare {
                    local,
                    init: Some(e),
                } = s
                {
                    if is_default_mask_and(e, &default_locals) {
                        default_test_locals.insert(*local);
                    }
                }
            }
            // 3. Extract leading `if (($default & (1 << i)) != 0)` / `if (i2 != 0)` into `m.kotlin.params`,
            //    ONLY removing the `if` when `m.kotlin` actually declares that parameter.
            let kotlin_param_locals: BTreeSet<LocalId> = m
                .kotlin
                .as_deref()
                .map(|kd| kd.params.iter().map(|p| p.local).collect())
                .unwrap_or_default();
            let extracted = if kotlin_param_locals.is_empty() {
                Vec::new()
            } else {
                extract_default_assignments(
                    &mut m.body.stmts,
                    &kotlin_param_locals,
                    &default_locals,
                    &default_test_locals,
                )
            };
            // 4. Drop unused `$default & const` local declarations and dead restart-tail copy locals.
            if !default_test_locals.is_empty() {
                let mut i = 0usize;
                while i < m.body.stmts.len() {
                    let drop = matches!(
                        m.body.stmts.get(i),
                        Some(Stmt::Declare { local, .. })
                            if default_test_locals.contains(local)
                                && !stmts_mention_local(
                                    m.body.stmts.get(i + 1..).unwrap_or(&[]),
                                    *local,
                                    0,
                                )
                    );
                    if drop {
                        m.body.stmts.remove(i);
                        local_changed = true;
                        continue;
                    }
                    i += 1;
                }
            }
            // Remove dead `var size2; ... size2 = size;` copies left after restart-tail deletion.
            drop_dead_param_copy_locals(&mut m.body.stmts, &mut local_changed);
            if !extracted.is_empty() {
                if let Some(kd) = &mut m.kotlin {
                    for (param_local, def_expr) in extracted {
                        if let Some(kp_param) =
                            kd.params.iter_mut().find(|p| p.local == param_local)
                        {
                            kp_param.default = Some(def_expr);
                            local_changed = true;
                        }
                    }
                }
            }
            if local_changed {
                m.kotlin_log.push(("defaults group", KLog::Rewrite));
                changed = true;
            }
        }
    }
    changed
}

fn unwrap_defaults_group(stmts: &mut Vec<Stmt>, analyzed: &AnalyzedCompose, changed: &mut bool) {
    let mut i = 0usize;
    while i < stmts.len() {
        let drop = match stmts.get(i) {
            Some(Stmt::Expr(e)) => expr_has_role(
                e,
                analyzed,
                &[ComposeRole::StartDefaults, ComposeRole::EndDefaults],
            ),
            _ => false,
        };
        if drop {
            stmts.remove(i);
            *changed = true;
            continue;
        }
        let unwrap_def = match stmts.get(i) {
            Some(Stmt::If { cond, then, else_ }) => {
                if expr_mentions_role(cond, analyzed, &[ComposeRole::GetDefaultsInvalid]) {
                    if is_skip_only_or_mask_branch(else_, analyzed) {
                        Some(true)
                    } else if is_skip_only_or_mask_branch(then, analyzed) {
                        Some(false)
                    } else {
                        None
                    }
                } else {
                    None
                }
            }
            _ => None,
        };
        if let Some(keep_then) = unwrap_def {
            if let Stmt::If {
                mut then,
                mut else_,
                ..
            } = stmts.remove(i)
            {
                let kept = if keep_then {
                    std::mem::take(&mut then)
                } else {
                    std::mem::take(&mut else_)
                };
                stmts.splice(i..i, kept);
                *changed = true;
                continue;
            }
        }
        i += 1;
    }
}

fn is_skip_only_or_mask_branch(branch: &[Stmt], analyzed: &AnalyzedCompose) -> bool {
    let mut saw_skip = false;
    for s in branch {
        match s {
            Stmt::Comment(_) | Stmt::If { .. } => {}
            Stmt::Expr(e) if expr_has_role(e, analyzed, &[ComposeRole::SkipToGroupEnd]) => {
                saw_skip = true;
            }
            Stmt::Expr(e) if matches!(e.kind, ExprKind::Assign { .. }) => {}
            Stmt::Declare { init: Some(e), .. }
                if expr_has_role(e, analyzed, &[ComposeRole::Mask, ComposeRole::Const]) => {}
            _ => return false,
        }
    }
    saw_skip
}

fn extract_default_assignments(
    stmts: &mut Vec<Stmt>,
    kotlin_param_locals: &BTreeSet<LocalId>,
    default_locals: &[LocalId],
    default_test_locals: &BTreeSet<LocalId>,
) -> Vec<(LocalId, Expr)> {
    let mut out = Vec::new();
    let mut i = 0usize;
    while i < stmts.len() {
        let matched = match stmts.get(i) {
            Some(Stmt::If { cond, then, else_ })
                if else_.is_empty()
                    && cond_tests_default_mask(cond, default_locals, default_test_locals) =>
            {
                extract_param_assign_from_branch(then, kotlin_param_locals)
            }
            _ => None,
        };
        if let Some((plocal, expr)) = matched {
            out.push((plocal, expr));
            stmts.remove(i);
            continue;
        }
        // Skip leading comments, `$default & const` local decls, or uninit dead-copy decls.
        if matches!(
            stmts.get(i),
            Some(Stmt::Comment(_) | Stmt::Declare { init: None, .. })
        ) || matches!(
            stmts.get(i),
            Some(Stmt::Declare { local, .. }) if default_test_locals.contains(local)
        ) {
            i += 1;
            continue;
        }
        break;
    }
    out
}

fn drop_dead_param_copy_locals(stmts: &mut Vec<Stmt>, changed: &mut bool) {
    // Collect uninitialised declarations `var x;` whose only remaining uses are bare assignments
    // `x = p;` (dead copies left after `restart group` deleted `updateScope(new Lambda(..., x))`).
    let mut dead: BTreeSet<LocalId> = BTreeSet::new();
    for s in stmts.iter() {
        if let Stmt::Declare { local, init: None } = s {
            if !stmts_read_local(stmts, *local, 0) {
                dead.insert(*local);
            }
        }
    }
    if dead.is_empty() {
        return;
    }
    let before = stmts.len();
    stmts.retain(|s| match s {
        Stmt::Declare { local, init: None } if dead.contains(local) => false,
        Stmt::Expr(e) => !matches!(
            &e.kind,
            ExprKind::Assign { target, op: None, value }
                if matches!(target.kind, ExprKind::Local(l) if dead.contains(&l))
                    && matches!(value.kind, ExprKind::Local(_))
        ),
        _ => true,
    });
    if stmts.len() != before {
        *changed = true;
    }
}

fn stmts_read_local(stmts: &[Stmt], target: LocalId, depth: usize) -> bool {
    if depth >= MAX_DEPTH {
        return true;
    }
    for s in stmts {
        if let Stmt::Expr(e) = s {
            if let ExprKind::Assign {
                target: lhs,
                op: None,
                value,
            } = &e.kind
            {
                if matches!(lhs.kind, ExprKind::Local(l) if l == target) {
                    if expr_mentions_local(value, target, depth + 1) {
                        return true;
                    }
                    continue;
                }
            }
        }
        let mut hit = false;
        s.for_each_expr(|e| {
            if !hit && expr_mentions_local(e, target, depth + 1) {
                hit = true;
            }
        });
        if hit {
            return true;
        }
        for list in s.child_lists() {
            if stmts_read_local(list, target, depth + 1) {
                return true;
            }
        }
    }
    false
}

fn cond_tests_default_mask(
    cond: &Expr,
    default_locals: &[LocalId],
    default_test_locals: &BTreeSet<LocalId>,
) -> bool {
    match &cond.kind {
        ExprKind::Local(l) => default_test_locals.contains(l),
        ExprKind::Binary {
            op: JBinOp::Ne,
            l,
            r,
        } if const_i64(r) == Some(0) => {
            is_default_mask_and(l, default_locals)
                || matches!(l.kind, ExprKind::Local(x) if default_test_locals.contains(&x))
        }
        ExprKind::Binary {
            op: JBinOp::And,
            l,
            r,
        } => {
            (matches!(l.kind, ExprKind::Local(x) if default_locals.contains(&x))
                && const_i64(r).is_some())
                || (matches!(r.kind, ExprKind::Local(x) if default_locals.contains(&x))
                    && const_i64(l).is_some())
        }
        _ => false,
    }
}

fn is_default_mask_and(e: &Expr, default_locals: &[LocalId]) -> bool {
    matches!(
        &e.kind,
        ExprKind::Binary { op: JBinOp::And, l, r }
            if (matches!(l.kind, ExprKind::Local(x) if default_locals.contains(&x)) && const_i64(r).is_some())
                || (matches!(r.kind, ExprKind::Local(x) if default_locals.contains(&x)) && const_i64(l).is_some())
    )
}

fn extract_param_assign_from_branch(
    branch: &[Stmt],
    param_set: &BTreeSet<LocalId>,
) -> Option<(LocalId, Expr)> {
    let mut found: Option<(LocalId, Expr)> = None;
    for s in branch {
        match s {
            Stmt::Comment(_) => {}
            Stmt::Expr(e) => {
                let ExprKind::Assign {
                    target,
                    op: None,
                    value,
                } = &e.kind
                else {
                    return None;
                };
                let ExprKind::Local(l) = target.kind else {
                    return None;
                };
                if !param_set.contains(&l) || found.is_some() {
                    return None;
                }
                found = Some((l, (**value).clone()));
            }
            _ => return None,
        }
    }
    found
}

// ============================================================================
// 6. remember
// ============================================================================

fn run_remember(unit: &mut UnitAst, facts: &UnitFacts<'_>, fuel: &mut Fuel) -> bool {
    let Some(kp) = kotlin_plan(facts) else {
        return false;
    };
    if kp.program.options().compose_plain {
        return false;
    }
    let mut changed = false;
    for c in &mut unit.classes {
        if c.hidden.is_some() {
            continue;
        }
        let class_ty = c.ty;
        for member in &mut c.members {
            let MemberAst::Method(m) = member else {
                continue;
            };
            if m.hidden.is_some() || m.has_no_body() || m.compose.is_none() {
                continue;
            }
            if fuel.consume(1).is_err() {
                return changed;
            }
            let analyzed = match analyze_in_unit(facts, kp, m.id, fuel) {
                Ok(a) => a,
                Err(e) => {
                    log_plan_mismatch(m, "remember", &e);
                    continue;
                }
            };
            if analyzed.remembers.is_empty() {
                continue;
            }
            let mut local_changed = false;
            let mut stmts = std::mem::take(&mut m.body.stmts);
            let ctx = RememberRewriteCtx {
                body: &m.body,
                params: &m.params,
                class_ty,
                analyzed: &analyzed,
                facts,
            };
            rewrite_remember_stmts(&mut stmts, &ctx, &mut local_changed, 0);
            m.body.stmts = stmts;
            if local_changed {
                m.kotlin_log.push(("remember", KLog::Rewrite));
                changed = true;
            }
        }
    }
    changed
}

struct RememberRewriteCtx<'a, 'p> {
    body: &'a Body,
    params: &'a [dexrs_ast::JParam],
    class_ty: TypeId,
    analyzed: &'a AnalyzedCompose,
    facts: &'a UnitFacts<'p>,
}

fn rewrite_remember_stmts(
    stmts: &mut Vec<Stmt>,
    ctx: &RememberRewriteCtx<'_, '_>,
    changed: &mut bool,
    depth: usize,
) {
    let body = ctx.body;
    let params = ctx.params;
    let class_ty = ctx.class_ty;
    let analyzed = ctx.analyzed;
    let facts = ctx.facts;
    if depth >= MAX_DEPTH {
        return;
    }
    let mut i = 0usize;
    while i < stmts.len() {
        // Look for `v = c.rememberedValue()` matching one of `analyzed.remembers`.
        let rem_match = match stmts.get(i) {
            Some(Stmt::Declare {
                local,
                init: Some(init),
            }) => match_remembered_value_call(init, &analyzed.remembers).map(|rs| (*local, rs)),
            Some(Stmt::Expr(e)) => {
                if let ExprKind::Assign {
                    target,
                    op: None,
                    value,
                } = &e.kind
                {
                    if let ExprKind::Local(local) = target.kind {
                        match_remembered_value_call(value, &analyzed.remembers)
                            .map(|rs| (local, rs))
                    } else {
                        None
                    }
                } else {
                    None
                }
            }
            _ => None,
        };

        if let Some((it_local, rem_site)) = rem_match {
            // Find the following `if (invalid || it_local == Empty)` statement (skipping any
            // `$i$f$cache = 0` marker declarations).
            if let Some((if_idx, calc_block, result_local)) =
                find_remember_if(stmts, i + 1, it_local, rem_site, analyzed, facts)
            {
                let target_local = result_local.unwrap_or(it_local);
                // Check if `stmts[if_idx + 1]` casts/unboxes `target_local` into the final user
                // local (`int doubled = ((Number) it$iv).intValue();`) AND `target_local` is not
                // still used after `if_idx + 1`!
                let after_cast = stmts.get(if_idx + 2..).unwrap_or(&[]);
                let cast_after = matches!(
                    stmts.get(if_idx + 1),
                    Some(Stmt::Declare { init: Some(cast_init), .. })
                    if is_cast_or_unbox_of(cast_init, target_local, facts)
                        && !stmts_mention_local(after_cast, target_local, 0)
                );
                let remove_end = if cast_after { if_idx + 2 } else { if_idx + 1 };

                // Extract keyed expressions from any statements/conditions before `if_idx`.
                let mut key_exprs = Vec::with_capacity(rem_site.keys.len());
                let mut keys_ok = true;
                let mut consumed_prefix_start = i;

                // Seed locals referenced by the remember `if` condition and intermediate setup
                // statements so we ONLY delete prefix `0`/`false`/`None` declarations that
                // actually feed the remember scaffolding (never unrelated user locals!).
                let mut needed_setup_locals: BTreeSet<LocalId> = BTreeSet::new();
                if let Some(Stmt::If { cond, .. }) = stmts.get(if_idx) {
                    collect_expr_locals(cond, &mut needed_setup_locals, 0);
                }
                for mid in stmts.get(i + 1..if_idx).unwrap_or(&[]) {
                    mid.for_each_expr(|e| collect_expr_locals(e, &mut needed_setup_locals, 0));
                }
                needed_setup_locals.insert(it_local);
                if let Some(rl) = result_local {
                    needed_setup_locals.insert(rl);
                }

                // Scan backwards from `i` for the `invalid` / `$this$cache$iv` / `Object it$iv;`
                // declarations feeding this remember.
                let after_if = stmts.get(remove_end..).unwrap_or(&[]);
                let composer_local = analyzed
                    .composer_ast_param
                    .and_then(|idx| params.get(idx))
                    .map(|p| p.local);
                while consumed_prefix_start > 0 {
                    if let Some(prev) = stmts.get(consumed_prefix_start - 1) {
                        if stmt_is_remember_invalid_setup(
                            prev,
                            rem_site,
                            analyzed,
                            body,
                            facts,
                            composer_local,
                            &calc_block,
                            after_if,
                            &needed_setup_locals,
                        ) {
                            collect_stmt_locals(prev, &mut needed_setup_locals, 0);
                            consumed_prefix_start -= 1;
                            continue;
                        }
                    }
                    break;
                }

                for key_spec in &rem_site.keys {
                    match *key_spec {
                        RememberKeySpec::Keyed { at } => {
                            if let Some(k) = find_keyed_arg_in_slice(
                                stmts.get(consumed_prefix_start..=if_idx).unwrap_or(&[]),
                                at,
                            ) {
                                key_exprs.push(k);
                            } else {
                                keys_ok = false;
                                break;
                            }
                        }
                        RememberKeySpec::Intrinsic { slot, .. } => {
                            if let Some(k) = slot_to_expr(slot, analyzed, params, body, class_ty) {
                                key_exprs.push(k);
                            } else {
                                keys_ok = false;
                                break;
                            }
                        }
                    }
                }

                if keys_ok {
                    let target_ty = body.local(target_local).map_or_else(
                        || JType::class(facts.program.object_type()),
                        |d| d.ty.clone(),
                    );
                    let mut calc = calc_block;
                    let already_declared = |loc: LocalId| {
                        stmts
                            .get(..consumed_prefix_start)
                            .unwrap_or(&[])
                            .iter()
                            .any(|s| stmt_declares_local(s, loc, 0))
                    };
                    let make_bind = |loc: LocalId, rhs: Expr| {
                        if already_declared(loc) {
                            let ty = rhs.ty.clone();
                            Stmt::Expr(Expr::synth(
                                ExprKind::Assign {
                                    target: Box::new(Expr::local(loc, ty.clone())),
                                    op: None,
                                    value: Box::new(rhs),
                                },
                                ty,
                            ))
                        } else {
                            Stmt::Declare {
                                local: loc,
                                init: Some(rhs),
                            }
                        }
                    };

                    let final_stmt = if cast_after {
                        if let Some(Stmt::Declare {
                            local: user_local,
                            init: Some(cast_init),
                        }) = stmts.get(if_idx + 1)
                        {
                            let is_unbox = is_unbox_of(cast_init, target_local, facts);
                            if is_unbox {
                                if let Some(val) = calc.value.take() {
                                    calc.value =
                                        Some(Box::new(unwrap_box_expr(*val, facts.program)));
                                }
                            }
                            let user_ty = body
                                .local(*user_local)
                                .map_or_else(|| cast_init.ty.clone(), |d| d.ty.clone());
                            make_bind(
                                *user_local,
                                Expr::synth(
                                    ExprKind::Remember {
                                        keys: key_exprs,
                                        calc: Box::new(calc),
                                    },
                                    user_ty,
                                ),
                            )
                        } else {
                            make_bind(
                                target_local,
                                Expr::synth(
                                    ExprKind::Remember {
                                        keys: key_exprs,
                                        calc: Box::new(calc),
                                    },
                                    target_ty,
                                ),
                            )
                        }
                    } else {
                        make_bind(
                            target_local,
                            Expr::synth(
                                ExprKind::Remember {
                                    keys: key_exprs,
                                    calc: Box::new(calc),
                                },
                                target_ty,
                            ),
                        )
                    };

                    stmts.splice(
                        consumed_prefix_start..remove_end,
                        std::iter::once(final_stmt),
                    );
                    *changed = true;
                    i = consumed_prefix_start + 1;
                    continue;
                }
            }
        }

        if let Some(s) = stmts.get_mut(i) {
            visit_stmt_children_mut(s, &mut |list| {
                rewrite_remember_stmts(list, ctx, changed, depth + 1);
            });
        }
        i += 1;
    }
}

fn match_remembered_value_call<'a>(
    e: &Expr,
    remembers: &'a [RememberSite],
) -> Option<&'a RememberSite> {
    let prov = e.prov?;
    remembers.iter().find(|r| r.remembered_at == prov.at)
}

fn stmt_declares_local(s: &Stmt, target: LocalId, depth: usize) -> bool {
    if depth >= MAX_DEPTH {
        return false;
    }
    if matches!(s, Stmt::Declare { local, .. } if *local == target) {
        return true;
    }
    for list in s.child_lists() {
        if list
            .iter()
            .any(|c| stmt_declares_local(c, target, depth + 1))
        {
            return true;
        }
    }
    false
}

fn is_inline_marker_local(body: &Body, local: LocalId, facts: &UnitFacts<'_>) -> bool {
    let Some(decl) = body.local(local) else {
        return false;
    };
    let name = match &decl.name_hint {
        Some(dexrs_ast::NameHint::Dex(sid)) => facts.symbols().get_string(*sid),
        Some(hint) => hint.text(),
        None => None,
    };
    name.is_some_and(|n| {
        n.starts_with("$i$f$")
            || n.starts_with("$i$a$")
            || n.starts_with("$this$cache")
            || n.starts_with("invalid$iv")
    })
}

fn kblock_mentions_local(b: &KBlock, target: LocalId, depth: usize) -> bool {
    if depth >= MAX_DEPTH {
        return true;
    }
    stmts_mention_local(&b.stmts, target, depth + 1)
        || b.value
            .as_deref()
            .is_some_and(|v| expr_mentions_local(v, target, depth + 1))
}

#[allow(clippy::too_many_arguments)] // Internal remember-prefix predicate checking calc_block, after_if, and needed setup locals.
fn stmt_is_remember_invalid_setup(
    s: &Stmt,
    rem_site: &RememberSite,
    analyzed: &AnalyzedCompose,
    body: &Body,
    facts: &UnitFacts<'_>,
    composer_local: Option<LocalId>,
    calc_block: &KBlock,
    after_if: &[Stmt],
    needed_setup_locals: &BTreeSet<LocalId>,
) -> bool {
    let key_ats: BTreeSet<CodeUnit> = rem_site
        .keys
        .iter()
        .map(|k| match *k {
            RememberKeySpec::Keyed { at } | RememberKeySpec::Intrinsic { at, .. } => at,
        })
        .collect();
    let is_remember_role_expr = |e: &Expr| -> bool {
        expr_mentions_any_at(e, &key_ats)
            || expr_mentions_remember(e, analyzed)
            || expr_mentions_role(
                e,
                analyzed,
                &[
                    ComposeRole::RememberKey,
                    ComposeRole::Mask,
                    ComposeRole::Changed,
                ],
            )
    };
    match s {
        Stmt::Declare {
            local,
            init: Some(e),
        } => {
            if stmts_mention_local(after_if, *local, 0)
                || kblock_mentions_local(calc_block, *local, 0)
            {
                return false;
            }
            if is_remember_role_expr(e) && is_pure_or_role_remember_expr(e, &key_ats, analyzed, 0) {
                return true;
            }
            if matches!(e.kind, ExprKind::Local(src) if composer_local == Some(src)) {
                return true;
            }
            if needed_setup_locals.contains(local) && is_pure_remember_setup_expr(e, 0) {
                return true;
            }
            matches!(
                e.kind,
                ExprKind::Lit(dexrs_ast::Literal::Int(0) | dexrs_ast::Literal::Bool(false))
            ) && (needed_setup_locals.contains(local)
                || is_inline_marker_local(body, *local, facts))
        }
        Stmt::Declare { local, init: None } => {
            !stmts_mention_local(after_if, *local, 0)
                && !kblock_mentions_local(calc_block, *local, 0)
                && (needed_setup_locals.contains(local)
                    || is_inline_marker_local(body, *local, facts))
        }
        Stmt::Expr(e) => is_remember_setup_expr_stmt(
            e,
            &key_ats,
            analyzed,
            calc_block,
            after_if,
            needed_setup_locals,
        ),
        Stmt::If { cond, then, else_ } => {
            is_pure_or_role_remember_expr(cond, &key_ats, analyzed, 0)
                && (is_remember_role_expr(cond)
                    || stmt_mentions_remember_scaffolding(s, &key_ats, analyzed, 0))
                && then.iter().all(|c| {
                    is_remember_setup_inner_stmt(
                        c,
                        &key_ats,
                        analyzed,
                        calc_block,
                        after_if,
                        needed_setup_locals,
                        0,
                    )
                })
                && else_.iter().all(|c| {
                    is_remember_setup_inner_stmt(
                        c,
                        &key_ats,
                        analyzed,
                        calc_block,
                        after_if,
                        needed_setup_locals,
                        0,
                    )
                })
        }
        Stmt::Labeled { stmt, .. } => {
            stmt_mentions_remember_scaffolding(s, &key_ats, analyzed, 0)
                && is_remember_setup_inner_stmt(
                    stmt,
                    &key_ats,
                    analyzed,
                    calc_block,
                    after_if,
                    needed_setup_locals,
                    0,
                )
        }
        Stmt::Nested(inner) => {
            !inner.is_empty()
                && stmt_mentions_remember_scaffolding(s, &key_ats, analyzed, 0)
                && inner.iter().all(|c| {
                    is_remember_setup_inner_stmt(
                        c,
                        &key_ats,
                        analyzed,
                        calc_block,
                        after_if,
                        needed_setup_locals,
                        0,
                    )
                })
        }
        _ => false,
    }
}

fn stmt_mentions_remember_scaffolding(
    s: &Stmt,
    key_ats: &BTreeSet<CodeUnit>,
    analyzed: &AnalyzedCompose,
    depth: usize,
) -> bool {
    if depth >= MAX_DEPTH {
        return false;
    }
    let mut hit = false;
    s.for_each_expr(|e| {
        if !hit
            && (expr_mentions_any_at(e, key_ats)
                || expr_mentions_remember(e, analyzed)
                || expr_mentions_role(
                    e,
                    analyzed,
                    &[
                        ComposeRole::RememberKey,
                        ComposeRole::Mask,
                        ComposeRole::Changed,
                    ],
                ))
        {
            hit = true;
        }
    });
    if hit {
        return true;
    }
    for list in s.child_lists() {
        if list
            .iter()
            .any(|c| stmt_mentions_remember_scaffolding(c, key_ats, analyzed, depth + 1))
        {
            return true;
        }
    }
    false
}

fn is_direct_remember_role_expr(
    e: &Expr,
    key_ats: &BTreeSet<CodeUnit>,
    analyzed: &AnalyzedCompose,
) -> bool {
    e.prov.is_some_and(|prov| {
        key_ats.contains(&prov.at)
            || analyzed.remember_scaffolding_ats.contains(&prov.at)
            || matches!(
                analyzed.deleted_ats.get(&prov.at),
                Some(
                    ComposeRole::RememberKey
                        | ComposeRole::RememberedValue
                        | ComposeRole::RememberParam { .. }
                        | ComposeRole::Mask
                        | ComposeRole::Changed
                )
            )
    })
}

fn is_pure_or_role_remember_expr(
    e: &Expr,
    key_ats: &BTreeSet<CodeUnit>,
    analyzed: &AnalyzedCompose,
    depth: usize,
) -> bool {
    if depth >= MAX_DEPTH {
        return false;
    }
    if is_direct_remember_role_expr(e, key_ats, analyzed) {
        return true;
    }
    match &e.kind {
        ExprKind::Local(_) | ExprKind::Lit(_) => true,
        ExprKind::Unary { op, e: inner } if !op.is_increment() => {
            is_pure_or_role_remember_expr(inner, key_ats, analyzed, depth + 1)
        }
        ExprKind::Binary { op, l, r } if !matches!(op, JBinOp::Div | JBinOp::Rem) => {
            is_pure_or_role_remember_expr(l, key_ats, analyzed, depth + 1)
                && is_pure_or_role_remember_expr(r, key_ats, analyzed, depth + 1)
        }
        ExprKind::Cond { c, t, e } => {
            is_pure_or_role_remember_expr(c, key_ats, analyzed, depth + 1)
                && is_pure_or_role_remember_expr(t, key_ats, analyzed, depth + 1)
                && is_pure_or_role_remember_expr(e, key_ats, analyzed, depth + 1)
        }
        _ => false,
    }
}

fn is_remember_setup_expr_stmt(
    e: &Expr,
    key_ats: &BTreeSet<CodeUnit>,
    analyzed: &AnalyzedCompose,
    calc_block: &KBlock,
    after_if: &[Stmt],
    needed_setup_locals: &BTreeSet<LocalId>,
) -> bool {
    // Direct remember role call (e.g. standalone `c.changed(k)`).
    if matches!(e.kind, ExprKind::Call { .. }) && is_direct_remember_role_expr(e, key_ats, analyzed)
    {
        return true;
    }
    // Pure/role assignment to a dead/setup local (never an arbitrary compound side-effecting stmt).
    if let ExprKind::Assign { target, op, value } = &e.kind {
        if matches!(op, None | Some(JBinOp::Or | JBinOp::And | JBinOp::Xor)) {
            if let ExprKind::Local(l) = target.kind {
                let is_dead_setup = !stmts_mention_local(after_if, l, 0)
                    && !kblock_mentions_local(calc_block, l, 0);
                let has_role = expr_mentions_any_at(value, key_ats)
                    || expr_mentions_remember(value, analyzed)
                    || expr_mentions_role(
                        value,
                        analyzed,
                        &[
                            ComposeRole::RememberKey,
                            ComposeRole::Mask,
                            ComposeRole::Changed,
                        ],
                    );
                if is_dead_setup
                    && (needed_setup_locals.contains(&l) || has_role)
                    && is_pure_or_role_remember_expr(value, key_ats, analyzed, 0)
                {
                    return true;
                }
            }
        }
    }
    false
}

fn is_remember_setup_inner_stmt(
    s: &Stmt,
    key_ats: &BTreeSet<CodeUnit>,
    analyzed: &AnalyzedCompose,
    calc_block: &KBlock,
    after_if: &[Stmt],
    needed_setup_locals: &BTreeSet<LocalId>,
    depth: usize,
) -> bool {
    if depth >= MAX_DEPTH {
        return false;
    }
    match s {
        Stmt::Break(_) | Stmt::Comment(_) => true,
        Stmt::Declare { local, init } => {
            !stmts_mention_local(after_if, *local, 0)
                && !kblock_mentions_local(calc_block, *local, 0)
                && init
                    .as_ref()
                    .is_none_or(|e| is_pure_or_role_remember_expr(e, key_ats, analyzed, 0))
        }
        Stmt::Expr(e) => is_remember_setup_expr_stmt(
            e,
            key_ats,
            analyzed,
            calc_block,
            after_if,
            needed_setup_locals,
        ),
        Stmt::If { cond, then, else_ } => {
            is_pure_or_role_remember_expr(cond, key_ats, analyzed, 0)
                && then.iter().all(|c| {
                    is_remember_setup_inner_stmt(
                        c,
                        key_ats,
                        analyzed,
                        calc_block,
                        after_if,
                        needed_setup_locals,
                        depth + 1,
                    )
                })
                && else_.iter().all(|c| {
                    is_remember_setup_inner_stmt(
                        c,
                        key_ats,
                        analyzed,
                        calc_block,
                        after_if,
                        needed_setup_locals,
                        depth + 1,
                    )
                })
        }
        Stmt::Labeled { stmt, .. } => is_remember_setup_inner_stmt(
            stmt,
            key_ats,
            analyzed,
            calc_block,
            after_if,
            needed_setup_locals,
            depth + 1,
        ),
        Stmt::Nested(inner) => inner.iter().all(|c| {
            is_remember_setup_inner_stmt(
                c,
                key_ats,
                analyzed,
                calc_block,
                after_if,
                needed_setup_locals,
                depth + 1,
            )
        }),
        _ => false,
    }
}

fn is_pure_remember_setup_expr(e: &Expr, depth: usize) -> bool {
    if depth >= MAX_DEPTH {
        return false;
    }
    match &e.kind {
        ExprKind::Local(_) | ExprKind::Lit(_) => true,
        ExprKind::Unary { op, e: inner } if !op.is_increment() => {
            is_pure_remember_setup_expr(inner, depth + 1)
        }
        ExprKind::Binary { op, l, r } if !matches!(op, JBinOp::Div | JBinOp::Rem) => {
            is_pure_remember_setup_expr(l, depth + 1) && is_pure_remember_setup_expr(r, depth + 1)
        }
        ExprKind::Cond { c, t, e } => {
            is_pure_remember_setup_expr(c, depth + 1)
                && is_pure_remember_setup_expr(t, depth + 1)
                && is_pure_remember_setup_expr(e, depth + 1)
        }
        _ => false,
    }
}

fn collect_stmt_locals(s: &Stmt, out: &mut BTreeSet<LocalId>, depth: usize) {
    if depth >= MAX_DEPTH {
        return;
    }
    s.for_each_expr(|e| collect_expr_locals(e, out, depth + 1));
    for list in s.child_lists() {
        for c in list {
            collect_stmt_locals(c, out, depth + 1);
        }
    }
}

fn collect_expr_locals(e: &Expr, out: &mut BTreeSet<LocalId>, depth: usize) {
    if depth >= MAX_DEPTH {
        return;
    }
    if let ExprKind::Local(l) = e.kind {
        out.insert(l);
    }
    e.for_each_child(|c| collect_expr_locals(c, out, depth + 1));
    e.for_each_block(|b| {
        for s in &b.stmts {
            s.for_each_expr(|se| collect_expr_locals(se, out, depth + 1));
        }
        if let Some(v) = &b.value {
            collect_expr_locals(v, out, depth + 1);
        }
    });
}

fn stmts_mention_local(stmts: &[Stmt], target: LocalId, depth: usize) -> bool {
    if depth >= MAX_DEPTH {
        return true;
    }
    for s in stmts {
        let mut hit = false;
        s.for_each_expr(|e| {
            if !hit && expr_mentions_local(e, target, depth + 1) {
                hit = true;
            }
        });
        if hit {
            return true;
        }
        for list in s.child_lists() {
            if stmts_mention_local(list, target, depth + 1) {
                return true;
            }
        }
    }
    false
}

fn expr_mentions_local(e: &Expr, target: LocalId, depth: usize) -> bool {
    if depth >= MAX_DEPTH {
        return true;
    }
    if matches!(e.kind, ExprKind::Local(l) if l == target) {
        return true;
    }
    let mut hit = false;
    e.for_each_child(|c| {
        if !hit && expr_mentions_local(c, target, depth + 1) {
            hit = true;
        }
    });
    if hit {
        return true;
    }
    e.for_each_block(|b| {
        if !hit && kblock_mentions_local(b, target, depth + 1) {
            hit = true;
        }
    });
    if hit {
        return true;
    }
    if let ExprKind::Lambda {
        body: LambdaBody::Block(stmts),
        ..
    } = &e.kind
    {
        if stmts_mention_local(stmts, target, depth + 1) {
            return true;
        }
    }
    false
}

fn expr_mentions_any_at(e: &Expr, ats: &BTreeSet<CodeUnit>) -> bool {
    if e.prov.is_some_and(|p| ats.contains(&p.at)) {
        return true;
    }
    let mut found = false;
    e.for_each_child(|c| {
        if !found && expr_mentions_any_at(c, ats) {
            found = true;
        }
    });
    found
}

fn find_keyed_arg_in_slice(stmts: &[Stmt], at: CodeUnit) -> Option<Expr> {
    for s in stmts {
        let mut found = None;
        s.for_each_expr(|e| {
            if found.is_none() {
                found = find_keyed_arg_in_expr(e, at, 0);
            }
        });
        if found.is_some() {
            return found;
        }
    }
    None
}

fn find_keyed_arg_in_expr(e: &Expr, at: CodeUnit, depth: usize) -> Option<Expr> {
    if depth >= MAX_DEPTH {
        return None;
    }
    if e.prov.is_some_and(|p| p.at == at) {
        if let ExprKind::Call { args, .. } = &e.kind {
            if let Some(k) = args.first() {
                return Some(k.clone());
            }
        }
    }
    let mut found = None;
    e.for_each_child(|c| {
        if found.is_none() {
            found = find_keyed_arg_in_expr(c, at, depth + 1);
        }
    });
    found
}

fn slot_to_expr(
    slot: u32,
    analyzed: &AnalyzedCompose,
    params: &[dexrs_ast::JParam],
    body: &Body,
    class_ty: TypeId,
) -> Option<Expr> {
    let ps = analyzed.slots.iter().find(|s| s.slot == slot)?;
    match ps.kind {
        ParamSlotKind::DispatchReceiver => {
            let has_ext = analyzed
                .slots
                .iter()
                .any(|s| s.kind == ParamSlotKind::ExtensionReceiver);
            if has_ext {
                Some(Expr::synth(
                    ExprKind::OuterThis(class_ty),
                    JType::class(class_ty),
                ))
            } else {
                Some(Expr::synth(ExprKind::This, JType::class(class_ty)))
            }
        }
        ParamSlotKind::ExtensionReceiver
        | ParamSlotKind::ValueParam(_)
        | ParamSlotKind::Context(_)
        | ParamSlotKind::LambdaParam(_) => {
            let idx = ps.ast_param_index?;
            let jp = params.get(idx)?;
            let ty = body
                .local(jp.local)
                .map_or_else(|| JType::class(class_ty), |d| d.ty.clone());
            Some(Expr::local(jp.local, ty))
        }
    }
}

fn find_remember_if(
    stmts: &[Stmt],
    start: usize,
    it_local: LocalId,
    rem_site: &RememberSite,
    analyzed: &AnalyzedCompose,
    facts: &UnitFacts<'_>,
) -> Option<(usize, KBlock, Option<LocalId>)> {
    for idx in start..stmts.len().min(start + 6) {
        let Stmt::If { then, else_, .. } = stmts.get(idx)? else {
            continue;
        };
        let (calc_branch, _cached_branch) = if branch_has_update(then, rem_site.update_at, analyzed)
        {
            (then, else_)
        } else if branch_has_update(else_, rem_site.update_at, analyzed) {
            (else_, then)
        } else {
            continue;
        };
        let (kblock, res_local) =
            extract_remember_calc(calc_branch, rem_site.update_at, it_local, facts);
        return Some((idx, kblock, res_local));
    }
    None
}

fn branch_has_update(branch: &[Stmt], update_at: CodeUnit, analyzed: &AnalyzedCompose) -> bool {
    branch.iter().any(|s| match s {
        Stmt::Expr(e) => {
            e.prov.is_some_and(|p| p.at == update_at)
                || expr_has_role(e, analyzed, &[ComposeRole::UpdateRememberedValue])
        }
        _ => false,
    })
}

fn extract_remember_calc(
    branch: &[Stmt],
    update_at: CodeUnit,
    it_local: LocalId,
    _facts: &UnitFacts<'_>,
) -> (KBlock, Option<LocalId>) {
    let mut out_stmts = Vec::new();
    let mut stored_expr: Option<Expr> = None;
    let mut stored_local: Option<LocalId> = None;

    for s in branch {
        if let Stmt::Expr(e) = s {
            if e.prov.is_some_and(|p| p.at == update_at) {
                if let ExprKind::Call { args, .. } = &e.kind {
                    if let Some(a0) = args.first() {
                        stored_expr = Some(a0.clone());
                        if let ExprKind::Local(l) = a0.kind {
                            stored_local = Some(l);
                        }
                    }
                }
                continue;
            }
        }
        out_stmts.push(s.clone());
    }

    // Strip trailing `it$iv = value$iv;` (or `res = value$iv;`) copy after `updateRememberedValue(value$iv)`.
    let mut assigned_to: Option<LocalId> = None;
    if let Some(sl) = stored_local {
        if let Some(Stmt::Expr(e)) = out_stmts.last() {
            if let ExprKind::Assign {
                target,
                op: None,
                value: rhs,
            } = &e.kind
            {
                if matches!(rhs.kind, ExprKind::Local(r) if r == sl) {
                    if let ExprKind::Local(lhs_l) = target.kind {
                        if lhs_l != sl {
                            assigned_to = Some(lhs_l);
                            out_stmts.pop();
                        }
                    }
                }
            }
        }
    }

    // If the last statement before `updateRememberedValue(v)` was `v = calc_expr;` (or
    // `Declare { local: v, init: Some(calc_expr) }`), promote `calc_expr` directly to `KBlock::value`!
    let mut value = stored_expr.map(Box::new);
    if let Some(sl) = stored_local {
        if let Some(last) = out_stmts.pop() {
            match last {
                Stmt::Declare {
                    local,
                    init: Some(init),
                } if local == sl => {
                    value = Some(Box::new(init));
                }
                Stmt::Expr(e) => {
                    if let ExprKind::Assign {
                        target,
                        op: None,
                        value: rhs,
                    } = e.kind
                    {
                        if matches!(target.kind, ExprKind::Local(l) if l == sl) {
                            value = Some(rhs);
                        } else {
                            out_stmts.push(Stmt::Expr(Expr {
                                kind: ExprKind::Assign {
                                    target,
                                    op: None,
                                    value: rhs,
                                },
                                ty: e.ty,
                                prov: e.prov,
                            }));
                        }
                    } else {
                        out_stmts.push(Stmt::Expr(e));
                    }
                }
                other => out_stmts.push(other),
            }
        }
    }
    let res_local = assigned_to.or(Some(it_local));
    (
        KBlock {
            stmts: out_stmts,
            value,
        },
        res_local,
    )
}

fn is_cast_or_unbox_of(e: &Expr, target: LocalId, facts: &UnitFacts<'_>) -> bool {
    match &e.kind {
        ExprKind::Local(l) => *l == target,
        ExprKind::Cast { e: inner, .. } => is_cast_or_unbox_of(inner, target, facts),
        ExprKind::Call {
            recv: Some(r),
            target: InvokeTarget::Method(m),
            args,
            ..
        } if args.is_empty() && is_unbox_method(facts.program, *m).is_some() => {
            is_cast_or_unbox_of(r, target, facts)
        }
        _ => false,
    }
}

fn is_unbox_of(e: &Expr, target: LocalId, facts: &UnitFacts<'_>) -> bool {
    matches!(
        &e.kind,
        ExprKind::Call {
            recv: Some(r),
            target: InvokeTarget::Method(m),
            args,
            ..
        } if args.is_empty()
            && is_unbox_method(facts.program, *m).is_some()
            && is_cast_or_unbox_of(r, target, facts)
    )
}

// ============================================================================
// 7. replace group
// ============================================================================

fn run_replace_group(unit: &mut UnitAst, facts: &UnitFacts<'_>, fuel: &mut Fuel) -> bool {
    let Some(kp) = kotlin_plan(facts) else {
        return false;
    };
    if kp.program.options().compose_plain {
        return false;
    }
    let mut changed = false;
    for c in &mut unit.classes {
        if c.hidden.is_some() {
            continue;
        }
        for member in &mut c.members {
            let MemberAst::Method(m) = member else {
                continue;
            };
            if m.hidden.is_some() || m.has_no_body() || m.compose.is_none() {
                continue;
            }
            if fuel.consume(1).is_err() {
                return changed;
            }
            let analyzed = match analyze_in_unit(facts, kp, m.id, fuel) {
                Ok(a) => a,
                Err(e) => {
                    log_plan_mismatch(m, "replace group", &e);
                    continue;
                }
            };
            let mut local_changed = false;
            remove_replace_stmts(&mut m.body.stmts, &analyzed, &mut local_changed, 0);
            if local_changed {
                m.kotlin_log.push(("replace group", KLog::Rewrite));
                changed = true;
            }
        }
    }
    changed
}

fn remove_replace_stmts(
    stmts: &mut Vec<Stmt>,
    analyzed: &AnalyzedCompose,
    changed: &mut bool,
    depth: usize,
) {
    if depth >= MAX_DEPTH {
        return;
    }
    let mut i = 0usize;
    while i < stmts.len() {
        let drop = match stmts.get(i) {
            Some(Stmt::Expr(e)) => expr_has_role(
                e,
                analyzed,
                &[ComposeRole::StartReplaceGroup, ComposeRole::EndReplaceGroup],
            ),
            _ => false,
        };
        if drop {
            stmts.remove(i);
            *changed = true;
            continue;
        }
        if let Some(s) = stmts.get_mut(i) {
            visit_stmt_children_mut(s, &mut |list| {
                remove_replace_stmts(list, analyzed, changed, depth + 1);
            });
        }
        i += 1;
    }
}

// ============================================================================
// 8. movable group (`key`)
// ============================================================================

fn run_movable_group(unit: &mut UnitAst, facts: &UnitFacts<'_>, fuel: &mut Fuel) -> bool {
    let Some(kp) = kotlin_plan(facts) else {
        return false;
    };
    if kp.program.options().compose_plain {
        return false;
    }
    let mut changed = false;
    for c in &mut unit.classes {
        if c.hidden.is_some() {
            continue;
        }
        for member in &mut c.members {
            let MemberAst::Method(m) = member else {
                continue;
            };
            if m.hidden.is_some() || m.has_no_body() || m.compose.is_none() {
                continue;
            }
            if fuel.consume(1).is_err() {
                return changed;
            }
            let analyzed = match analyze_in_unit(facts, kp, m.id, fuel) {
                Ok(a) => a,
                Err(e) => {
                    log_plan_mismatch(m, "movable group (key)", &e);
                    continue;
                }
            };
            if analyzed.movable_groups.is_empty() {
                continue;
            }
            let mut local_changed = false;
            rewrite_movable_stmts(
                &mut m.body.stmts,
                &analyzed,
                facts.program,
                &mut local_changed,
                0,
            );
            if local_changed {
                m.kotlin_log.push(("movable group (key)", KLog::Rewrite));
                changed = true;
            }
        }
    }
    changed
}

fn rewrite_movable_stmts(
    stmts: &mut Vec<Stmt>,
    analyzed: &AnalyzedCompose,
    program: &Program<'_>,
    changed: &mut bool,
    depth: usize,
) {
    if depth >= MAX_DEPTH {
        return;
    }
    let mut i = 0usize;
    while i < stmts.len() {
        let matched_mg = match stmts.get(i) {
            Some(Stmt::Expr(e)) => match_movable_start(e, &analyzed.movable_groups),
            _ => None,
        };
        if let Some((mg, key_arg)) = matched_mg {
            // Find matching `endMovableGroup` at the same statement list level.
            if let Some(end_idx) = (i + 1..stmts.len()).find(|&j| match stmts.get(j) {
                Some(Stmt::Expr(e)) => e.prov.is_some_and(|p| p.at == mg.end_at),
                _ => false,
            }) {
                // Resolve ONLY key locals declared right before `startMovableGroup` that
                // transitively feed `key_arg` (via `joinKey` / boxing) AND are unused anywhere
                // inside `key`'s body or after `endMovableGroup`!
                let inner_slice = stmts.get(i + 1..end_idx).unwrap_or(&[]);
                let after_slice = stmts.get(end_idx + 1..).unwrap_or(&[]);
                let mut needed_key_locals: BTreeSet<LocalId> = BTreeSet::new();
                collect_expr_locals(&key_arg, &mut needed_key_locals, 0);
                let mut key_defs: BTreeMap<LocalId, Expr> = BTreeMap::new();
                let mut prefix_start = i;
                while prefix_start > 0 {
                    if let Some(Stmt::Declare {
                        local,
                        init: Some(init),
                    }) = stmts.get(prefix_start - 1)
                    {
                        if needed_key_locals.contains(local)
                            && is_join_key_or_box_expr(init, mg, &analyzed.roles, program)
                            && !stmts_mention_local(inner_slice, *local, 0)
                            && !stmts_mention_local(after_slice, *local, 0)
                        {
                            collect_expr_locals(init, &mut needed_key_locals, 0);
                            key_defs.insert(*local, init.clone());
                            prefix_start -= 1;
                            continue;
                        }
                    }
                    break;
                }

                let mut keys = Vec::new();
                flatten_movable_keys(&key_arg, &key_defs, &analyzed.roles, program, &mut keys, 0);

                let mut inner_body: Vec<Stmt> = stmts
                    .drain(prefix_start..=end_idx)
                    .skip(i - prefix_start + 1)
                    .collect();
                // Drop the trailing `endMovableGroup` statement.
                inner_body.pop();
                // Recursively rewrite any nested movable groups inside `inner_body`.
                rewrite_movable_stmts(&mut inner_body, analyzed, program, changed, depth + 1);

                stmts.insert(
                    prefix_start,
                    Stmt::ComposeKey {
                        keys,
                        body: inner_body,
                    },
                );
                *changed = true;
                i = prefix_start + 1;
                continue;
            }
        }

        if let Some(s) = stmts.get_mut(i) {
            visit_stmt_children_mut(s, &mut |list| {
                rewrite_movable_stmts(list, analyzed, program, changed, depth + 1);
            });
        }
        i += 1;
    }
}

fn match_movable_start<'a>(
    e: &Expr,
    groups: &'a [MovableGroupSite],
) -> Option<(&'a MovableGroupSite, Expr)> {
    let prov = e.prov?;
    let mg = groups.iter().find(|g| g.start_at == prov.at)?;
    if let ExprKind::Call { args, .. } = &e.kind {
        let key_arg = args.get(1)?.clone();
        return Some((mg, key_arg));
    }
    None
}

fn is_join_key_or_box_expr(
    e: &Expr,
    mg: &MovableGroupSite,
    roles: &ComposeRoles,
    program: &Program<'_>,
) -> bool {
    if let Some(prov) = e.prov {
        if mg.join_key_ats.contains(&prov.at) {
            return true;
        }
    }
    if let ExprKind::Call {
        target: InvokeTarget::Method(m),
        ..
    } = e.kind
    {
        if roles.join_key.contains(&m)
            || crate::pass::lambdas::fold::is_box_value_of(program, m).is_some()
        {
            return true;
        }
    }
    false
}

fn flatten_movable_keys(
    e: &Expr,
    key_defs: &BTreeMap<LocalId, Expr>,
    roles: &ComposeRoles,
    program: &Program<'_>,
    out: &mut Vec<Expr>,
    depth: usize,
) {
    if depth >= 32 {
        out.push(unwrap_box_expr(e.clone(), program));
        return;
    }
    if let ExprKind::Local(l) = e.kind {
        if let Some(def) = key_defs.get(&l) {
            flatten_movable_keys(def, key_defs, roles, program, out, depth + 1);
            return;
        }
    }
    if let ExprKind::Call {
        target: InvokeTarget::Method(m),
        args,
        ..
    } = &e.kind
    {
        if roles.join_key.contains(m) && args.len() == 2 {
            if let (Some(a), Some(b)) = (args.first(), args.get(1)) {
                flatten_movable_keys(a, key_defs, roles, program, out, depth + 1);
                flatten_movable_keys(b, key_defs, roles, program, out, depth + 1);
                return;
            }
        }
    }
    out.push(unwrap_box_expr(e.clone(), program));
}

// ============================================================================
// 9. composable lambda
// ============================================================================

fn run_composable_lambda(unit: &mut UnitAst, facts: &UnitFacts<'_>, fuel: &mut Fuel) -> bool {
    let Some(kp) = kotlin_plan(facts) else {
        return false;
    };
    if kp.program.options().compose_plain {
        return false;
    }
    let bare_changed = run_bare_composable_lambda(unit, facts, kp, fuel);
    let roles = ComposeRoles::from_runtime(facts.program, kp.program.runtime());
    // Fast bail-out when Compose composable-lambda factories are absent from the program (e.g.
    // non-Compose APKs like `hink`): avoids any AST scanning or cloning!
    if roles.remember_composable_lambda.is_empty()
        && roles.composable_lambda.is_empty()
        && roles.composable_lambda_instance.is_empty()
    {
        return bare_changed;
    }

    // Pre-scan `unit` read-only to find which block classes / impl methods are actually referenced
    // by composable-lambda factory calls so we clone ONLY those specific `MethodAst`s (never the
    // whole `UnitAst`).
    let mut referenced_blocks: BTreeSet<ClassId> = BTreeSet::new();
    for c in &unit.classes {
        if c.hidden.is_some() {
            continue;
        }
        for m in c.methods() {
            if m.hidden.is_some() || m.has_no_body() {
                continue;
            }
            scan_composable_lambda_blocks_stmts(
                &m.body.stmts,
                &roles,
                facts,
                &mut referenced_blocks,
                0,
            );
        }
    }
    if referenced_blocks.is_empty() {
        return bare_changed;
    }

    let unit_class_ids: BTreeSet<ClassId> = unit
        .classes
        .iter()
        .filter(|c| c.hidden.is_none())
        .map(|c| c.id)
        .collect();
    let mut impl_methods_snap: BTreeMap<MethodId, MethodAst> = BTreeMap::new();
    let mut block_field_maps: BTreeMap<ClassId, BTreeMap<FieldId, usize>> = BTreeMap::new();
    let mut block_inst_fields: BTreeMap<ClassId, Option<FieldId>> = BTreeMap::new();
    for &bcid in &referenced_blocks {
        let holder = kp
            .program
            .facts()
            .singleton_holders()
            .iter()
            .find_map(|(&h, sh)| {
                sh.getters
                    .iter()
                    .any(|g| g.block_class == bcid)
                    .then_some(h)
            });
        if let Some(impl_mid) =
            find_block_impl_method(facts.program, &kp.program, bcid, holder, &|m| facts.ir(m))
        {
            if let Some((_, m)) = unit.method(impl_mid) {
                if m.hidden.is_none() {
                    impl_methods_snap.insert(impl_mid, m.clone());
                }
            }
        }
        block_inst_fields.insert(bcid, find_instance_field(unit, bcid, facts));
        if let Some(fmap) = parse_block_ctor_fields(facts, bcid) {
            block_field_maps.insert(bcid, fmap);
        }
    }

    let no_bare = BTreeMap::new();
    let mut folded_any = false;
    let mut to_hide_classes: Vec<ClassId> = Vec::new();
    let mut to_hide_methods: Vec<MethodId> = Vec::new();

    'outer: for c in &mut unit.classes {
        if c.hidden.is_some() {
            continue;
        }
        let enclosing_class_ty = c.ty;
        for member in &mut c.members {
            let MemberAst::Method(m) = member else {
                continue;
            };
            if m.hidden.is_some() || m.has_no_body() {
                continue;
            }
            if fuel.consume(1).is_err() {
                break 'outer;
            }
            let mut local_changed = false;
            let finals = final_locals(&m.body);
            let mut stmts = std::mem::take(&mut m.body.stmts);
            let mut repl = ComposableLambdaReplacer {
                body: &mut m.body,
                enclosing_class_ty,
                finals: &finals,
                roles: &roles,
                unit_class_ids: &unit_class_ids,
                methods_snap: &impl_methods_snap,
                block_field_maps: &block_field_maps,
                block_inst_fields: &block_inst_fields,
                bare: &no_bare,
                facts,
                kp,
                fuel,
                hide_classes: &mut to_hide_classes,
                hide_methods: &mut to_hide_methods,
                changed: &mut local_changed,
            };
            repl.stmts(&mut stmts, 0);
            m.body.stmts = stmts;
            if local_changed {
                if m.compose.is_none() {
                    m.compose = Some(Box::new(ComposeElision::default()));
                }
                m.kotlin_log.push(("composable lambda", KLog::Rewrite));
                folded_any = true;
            }
        }
    }

    for cid in to_hide_classes {
        if let Some(c) = unit.class(cid) {
            if !facts.all_refs_in_unit(RefKey::Class(c.ty)) {
                continue;
            }
        }
        let refs = printed_refs_without(unit, facts.symbols(), MemberKey::Class(cid));
        if !refs.truncated && !refs.refers_to(unit, MemberKey::Class(cid)) {
            let _ = hide::hide(
                unit,
                MemberKey::Class(cid),
                HiddenReason::new(HideKind::Kotlin(KotlinHide::LambdaClass)),
            );
        }
    }
    for mid in to_hide_methods {
        let refs = printed_refs_without(unit, facts.symbols(), MemberKey::Method(mid));
        if !refs.truncated && !refs.refers_to(unit, MemberKey::Method(mid)) {
            let _ = hide::hide(
                unit,
                MemberKey::Method(mid),
                HiddenReason::new(HideKind::Kotlin(KotlinHide::LambdaClass)),
            );
        }
    }
    folded_any || bare_changed
}

/// Folds the lambda classes of [`value_class_results`] each created at one site of this unit,
/// `Lambda.INSTANCE` or `new Lambda(captures)`, into the `@Composable` lambda kotlinc compiled
/// them from: the typed method's body with each result boxed as the bridge boxes it.
#[allow(
    clippy::too_many_lines,
    reason = "the classes that fold, then every place that can create one"
)]
fn run_bare_composable_lambda(
    unit: &mut UnitAst,
    facts: &UnitFacts<'_>,
    kp: &KotlinPlanned,
    fuel: &mut Fuel,
) -> bool {
    let mut bare: BTreeMap<ClassId, (MethodId, MethodId)> = BTreeMap::new();
    let mut snaps: BTreeMap<MethodId, MethodAst> = BTreeMap::new();
    let mut field_maps: BTreeMap<ClassId, BTreeMap<FieldId, usize>> = BTreeMap::new();
    let mut inst_fields: BTreeMap<ClassId, Option<FieldId>> = BTreeMap::new();
    for c in &unit.classes {
        if c.hidden.is_some()
            || c.interfaces.len() != 1
            || c.methods()
                .any(|m| m.access.is_static() && m.kind != MethodKind::StaticInit)
            || !facts.all_refs_in_unit(RefKey::Class(c.ty))
        {
            continue;
        }
        if fuel.consume(1).is_err() {
            return false;
        }
        let results = value_class_results(c, facts, kp);
        let Some((&typed, &boxing)) = results.first_key_value() else {
            continue;
        };
        let instance = find_instance_field(unit, c.id, facts);
        let ctors: Vec<MethodId> = c
            .methods()
            .filter(|m| m.kind == MethodKind::Constructor)
            .map(|m| m.id)
            .collect();
        // One creation: a second would repeat the lambda's code.
        let sites = match (instance, ctors.as_slice()) {
            (Some(f), _) => facts.program.field_reads(f).count(),
            (None, [ctor]) => facts.program.xrefs_to_method(*ctor).len(),
            _ => continue,
        };
        let usable = c.methods().find(|m| {
            m.id == typed
                && !m.has_no_body()
                && m.tier <= dexrs_ast::Tier::Statement
                && kp.program.facts().is_composable(m.id)
        });
        let (1, Some(m), Some(fields)) = (sites, usable, parse_block_ctor_fields(facts, c.id))
        else {
            continue;
        };
        if c.fields().filter(|f| !f.access.is_static()).count() != fields.len() {
            continue;
        }
        bare.insert(c.id, (typed, boxing));
        snaps.insert(typed, m.clone());
        field_maps.insert(c.id, fields);
        inst_fields.insert(c.id, instance);
    }
    if bare.is_empty() {
        return false;
    }
    let roles = ComposeRoles::from_runtime(facts.program, kp.program.runtime());
    let unit_class_ids: BTreeSet<ClassId> = unit.classes.iter().map(|c| c.id).collect();
    let mut to_hide: Vec<ClassId> = Vec::new();
    let mut hide_methods: Vec<MethodId> = Vec::new();
    let mut changed = false;
    for c in &mut unit.classes {
        if c.hidden.is_some() || bare.contains_key(&c.id) {
            continue;
        }
        let enclosing_class_ty = c.ty;
        let mut fold = |body: &mut Body, exprs: &mut [Expr], fuel: &mut Fuel| {
            let mut local_changed = false;
            let finals = final_locals(body);
            let mut stmts = std::mem::take(&mut body.stmts);
            let mut repl = ComposableLambdaReplacer {
                body,
                enclosing_class_ty,
                finals: &finals,
                roles: &roles,
                unit_class_ids: &unit_class_ids,
                methods_snap: &snaps,
                block_field_maps: &field_maps,
                block_inst_fields: &inst_fields,
                bare: &bare,
                facts,
                kp,
                fuel,
                hide_classes: &mut to_hide,
                hide_methods: &mut hide_methods,
                changed: &mut local_changed,
            };
            repl.stmts(&mut stmts, 0);
            for e in exprs {
                repl.expr(e, 0);
            }
            body.stmts = stmts;
            local_changed
        };
        for member in &mut c.members {
            let MemberAst::Method(m) = member else {
                continue;
            };
            if m.hidden.is_some() || m.has_no_body() {
                continue;
            }
            if fold(&mut m.body, &mut [], fuel) {
                if m.compose.is_none() {
                    m.compose = Some(Box::new(ComposeElision::default()));
                }
                m.kotlin_log.push(("composable lambda", KLog::Rewrite));
                changed = true;
            }
        }
        // The arguments of enum constants and the initialisers of properties, over their own
        // local tables.
        let mut over = |exprs: &mut [Expr], locals: &mut Vec<dexrs_ast::LocalDecl>| {
            let mut body = Body {
                stmts: Vec::new(),
                locals: std::mem::take(locals),
            };
            let folded = fold(&mut body, exprs, fuel);
            *locals = body.locals;
            folded
        };
        for k in &mut c.enum_constants {
            changed |= over(&mut k.args, &mut k.locals);
        }
        for (_, k) in &mut c.named_enum_constants {
            changed |= over(&mut k.args, &mut k.locals);
        }
        if let Some(k) = c.kotlin.as_deref_mut() {
            for p in &mut k.properties {
                if let Some(init) = &mut p.init {
                    changed |= over(std::slice::from_mut(init), &mut k.locals);
                }
            }
        }
    }
    for cid in to_hide {
        let _ = hide::hide(
            unit,
            MemberKey::Class(cid),
            HiddenReason::new(HideKind::Kotlin(KotlinHide::LambdaClass)),
        );
    }
    changed
}

/// Boxes the result of every `return` of a lambda's own statements with `boxing`, a value
/// class's `box-impl` that takes it.
fn box_returns(stmts: &mut [Stmt], boxing: MethodId, boxed: &JType, depth: usize) {
    if depth >= MAX_DEPTH {
        return;
    }
    for s in stmts {
        if let Stmt::Return(Some(e)) = s {
            let value = dexrs_idioms::walk::take_expr(e);
            *e = Expr::synth(
                ExprKind::Call {
                    recv: None,
                    target: InvokeTarget::Method(boxing),
                    kind: dexrs_ir::InvokeKind::Static,
                    type_args: Vec::new(),
                    args: vec![value],
                },
                boxed.clone(),
            );
            continue;
        }
        visit_stmt_children_mut(s, &mut |list| {
            box_returns(list, boxing, boxed, depth + 1);
        });
    }
}

fn scan_composable_lambda_blocks_stmts(
    stmts: &[Stmt],
    roles: &ComposeRoles,
    facts: &UnitFacts<'_>,
    out: &mut BTreeSet<ClassId>,
    depth: usize,
) {
    if depth >= MAX_DEPTH {
        return;
    }
    for s in stmts {
        s.for_each_expr(|e| scan_composable_lambda_blocks_expr(e, roles, facts, out, depth + 1));
        for list in s.child_lists() {
            scan_composable_lambda_blocks_stmts(list, roles, facts, out, depth + 1);
        }
    }
}

fn scan_composable_lambda_blocks_expr(
    e: &Expr,
    roles: &ComposeRoles,
    facts: &UnitFacts<'_>,
    out: &mut BTreeSet<ClassId>,
    depth: usize,
) {
    if depth >= MAX_DEPTH {
        return;
    }
    if let ExprKind::Call {
        target: InvokeTarget::Method(callee),
        args,
        ..
    } = &e.kind
    {
        if roles.is_composable_lambda_factory(*callee) {
            let block_idx = if roles.composable_lambda.contains(callee) {
                3
            } else {
                2
            };
            if let Some(be) = args.get(block_idx) {
                match &be.kind {
                    ExprKind::New { ty, body: None, .. } => {
                        if let Some(cid) = ty.class_id().and_then(|t| facts.program.class_id(t)) {
                            out.insert(cid);
                        }
                    }
                    ExprKind::Field { obj: None, field } => {
                        let fcls = facts.symbols().field(*field).class;
                        if let Some(cid) = facts.program.class_id(fcls) {
                            out.insert(cid);
                        }
                    }
                    _ => {}
                }
            }
        }
    }
    e.for_each_child(|c| scan_composable_lambda_blocks_expr(c, roles, facts, out, depth + 1));
    e.for_each_block(|b| {
        scan_composable_lambda_blocks_stmts(&b.stmts, roles, facts, out, depth + 1);
        if let Some(v) = &b.value {
            scan_composable_lambda_blocks_expr(v, roles, facts, out, depth + 1);
        }
    });
}

/// Parses a composable-lambda block class's `<init>` IR to map each captured instance field to
/// its constructor parameter index (0-based, excluding `this`).
fn parse_block_ctor_fields(
    facts: &UnitFacts<'_>,
    block_cid: ClassId,
) -> Option<BTreeMap<FieldId, usize>> {
    let def = facts.program.get_class_by_id(block_cid)?;
    let s = facts.symbols();
    let ctor = def.methods.iter().find(|m| {
        !m.access.is_static()
            && m.code.is_some()
            && s.get_string(s.method(m.id).name) == Some("<init>")
    })?;
    let ir = facts.ir(ctor.id)?;
    let mut map = BTreeMap::new();
    for inst in &ir.insts {
        if let dexrs_ir::Op::InstancePut {
            obj, field, value, ..
        } = inst.op
        {
            if ir.params.first() == Some(&obj) {
                if let Some(pos) = ir.params.iter().skip(1).position(|&p| p == value) {
                    map.insert(field, pos);
                }
            }
        }
    }
    Some(map)
}

struct ComposableLambdaReplacer<'a, 'p> {
    body: &'a mut Body,
    enclosing_class_ty: TypeId,
    finals: &'a BTreeSet<LocalId>,
    roles: &'a ComposeRoles,
    unit_class_ids: &'a BTreeSet<ClassId>,
    methods_snap: &'a BTreeMap<MethodId, MethodAst>,
    block_field_maps: &'a BTreeMap<ClassId, BTreeMap<FieldId, usize>>,
    block_inst_fields: &'a BTreeMap<ClassId, Option<FieldId>>,
    /// The lambda classes folded where they are created, without a factory call around them:
    /// the typed method and the method boxing its result ([`run_bare_composable_lambda`]).
    bare: &'a BTreeMap<ClassId, (MethodId, MethodId)>,
    facts: &'a UnitFacts<'p>,
    kp: &'a KotlinPlanned,
    fuel: &'a mut Fuel,
    hide_classes: &'a mut Vec<ClassId>,
    hide_methods: &'a mut Vec<MethodId>,
    changed: &'a mut bool,
}

impl ComposableLambdaReplacer<'_, '_> {
    fn stmts(&mut self, stmts: &mut [Stmt], depth: usize) {
        if depth >= MAX_DEPTH {
            return;
        }
        for s in stmts {
            visit_stmt_exprs_mut(s, &mut |e| self.expr(e, depth + 1));
            visit_stmt_children_mut(s, &mut |list| self.stmts(list, depth + 1));
        }
    }

    fn expr(&mut self, e: &mut Expr, depth: usize) {
        if depth >= MAX_DEPTH {
            return;
        }
        if let Some((kl, ty)) = self.try_fold_bare(e) {
            *e = Expr {
                kind: ExprKind::KLambda(Box::new(kl)),
                ty,
                prov: e.prov,
            };
            *self.changed = true;
            return;
        }
        // Check `(FunctionN) rememberComposableLambda(KEY, tracked, new Block(caps..) | Block.INSTANCE, c, changed)`.
        if let Some(kl) = self.try_fold_wrapper(e) {
            let ty = e.ty.clone();
            let prov = e.prov;
            *e = Expr {
                kind: ExprKind::KLambda(Box::new(kl)),
                ty,
                prov,
            };
            *self.changed = true;
            return;
        }
        for_each_expr_child_mut(e, &mut |child| match child {
            ChildMut::Expr(c) => self.expr(c, depth + 1),
            ChildMut::Block(b) => {
                self.stmts(&mut b.stmts, depth + 1);
                if let Some(v) = &mut b.value {
                    self.expr(v, depth + 1);
                }
            }
            ChildMut::Stmts(list) => self.stmts(list, depth + 1),
        });
    }

    fn try_fold_wrapper(&mut self, e: &Expr) -> Option<KLambda> {
        let inner = match &e.kind {
            ExprKind::Cast { e: inner, .. } => inner.as_ref(),
            _ => e,
        };
        let ExprKind::Call {
            target: InvokeTarget::Method(callee),
            args,
            ..
        } = &inner.kind
        else {
            return None;
        };
        if !self.roles.is_composable_lambda_factory(*callee) {
            return None;
        }
        let block_idx = if self.roles.composable_lambda.contains(callee) {
            3
        } else {
            2
        };
        let (block_cid, captures) = self.creation(args.get(block_idx)?)?;

        let holder = self
            .kp
            .program
            .facts()
            .singleton_holders()
            .iter()
            .find_map(|(&h, sh)| {
                sh.getters
                    .iter()
                    .any(|g| g.block_class == block_cid)
                    .then_some(h)
            });
        let impl_mid = find_block_impl_method(
            self.facts.program,
            &self.kp.program,
            block_cid,
            holder,
            &|m| self.facts.ir(m),
        )?;
        self.build(block_cid, impl_mid, &captures, None)
    }

    /// The lambda of `e`, a creation of one of the [`bare`](Self::bare) classes, and its type,
    /// the function interface.
    fn try_fold_bare(&mut self, e: &Expr) -> Option<(KLambda, JType)> {
        if self.bare.is_empty() {
            return None;
        }
        let (class, captures) = self.creation(e)?;
        let &(typed, boxing) = self.bare.get(&class)?;
        let def = self.facts.program.get_class_by_id(class)?;
        let [iface] = &*def.interfaces else {
            return None;
        };
        let iface = JType::class(*iface);
        let kl = self.build(class, typed, &captures, Some(boxing))?;
        Some((kl, iface))
    }

    /// The lambda class `block_expr` creates and its captures.
    fn creation(&self, block_expr: &Expr) -> Option<(ClassId, Vec<Expr>)> {
        let (block_cid, captures) = match &block_expr.kind {
            ExprKind::New {
                ty,
                args: cap_args,
                body: None,
                ..
            } => (
                ty.class_id().and_then(|t| self.facts.program.class_id(t))?,
                cap_args.clone(),
            ),
            ExprKind::Field { obj: None, field } => {
                let fcls = self.facts.symbols().field(*field).class;
                let cid = self.facts.program.class_id(fcls)?;
                if self.block_inst_fields.get(&cid).copied().flatten() != Some(*field) {
                    return None;
                }
                (cid, Vec::new())
            }
            _ => return None,
        };
        if !captures.iter().all(|c| is_safe_capture(c, self.finals)) {
            return None;
        }
        Some((block_cid, captures))
    }

    /// The `@Composable` lambda of class `block_cid` whose body is `impl_mid`'s, its results
    /// boxed by `boxing` when a bridge of the class boxes them.
    #[allow(
        clippy::too_many_lines,
        reason = "the elisions of one body and its substitutions, in order"
    )]
    fn build(
        &mut self,
        block_cid: ClassId,
        impl_mid: MethodId,
        captures: &[Expr],
        boxing: Option<MethodId>,
    ) -> Option<KLambda> {
        let impl_ast = self.methods_snap.get(&impl_mid)?;
        let analyzed = analyze_in_unit(self.facts, self.kp, impl_mid, self.fuel).ok()?;
        let real_param_count = analyzed.composer_ast_param.unwrap_or(0);
        let impl_on_block_class = self
            .facts
            .program
            .method_def(impl_mid)
            .is_some_and(|(c, _)| c.id == block_cid);

        let mut skip_locals = BTreeSet::new();
        let mut local_exprs = BTreeMap::new();
        let mut field_exprs = BTreeMap::new();
        let cap_count = captures.len();

        let user_param_start = if impl_on_block_class && !impl_ast.access.is_static() {
            // Field-capturing class lambda (`Block.invoke(user_params..., Composer, $changed)`):
            // substitute `this.<capture_field>` via `field_exprs`.
            let fmap = self.block_field_maps.get(&block_cid)?;
            for (&fld, &ci) in fmap {
                let cap_e = captures.get(ci)?.clone();
                field_exprs.insert(fld, cap_e);
            }
            0
        } else {
            // Static `$lambda$` helper (`Capturing$lambda$0(captures..., user_params..., Composer, $changed)`).
            if cap_count > real_param_count {
                return None;
            }
            for (ci, cap_e) in captures.iter().enumerate() {
                let jp = impl_ast.params.get(ci)?;
                skip_locals.insert(jp.local);
                local_exprs.insert(jp.local, cap_e.clone());
            }
            cap_count
        };
        // Skip trailing Composer + `$changed` parameters.
        let mut skipped_scaffolding_locals = BTreeSet::new();
        for jp in impl_ast.params.iter().skip(real_param_count) {
            skip_locals.insert(jp.local);
            skipped_scaffolding_locals.insert(jp.local);
        }

        // Elide ALL Compose scaffolding (skip, trace, replace, remember, key, composable calls)
        // on `impl_ast`'s statements BEFORE substituting locals, then verify ZERO references to
        // any skipped Composer/`$changed` local remain (preventing raw `LocalId` aliasing!).
        let mut stmts = impl_ast.body.stmts.clone();
        let dirty_locals = collect_dirty_locals(impl_ast, &analyzed);
        let mut elide_dummy = false;
        elide_skip_stmts(&mut stmts, &analyzed, &dirty_locals, &mut elide_dummy, 0);
        remove_trace_stmts(&mut stmts, &analyzed, &mut elide_dummy, 0);
        remove_replace_stmts(&mut stmts, &analyzed, &mut elide_dummy, 0);
        if !analyzed.remembers.is_empty() {
            let rctx = RememberRewriteCtx {
                body: &impl_ast.body,
                params: &impl_ast.params,
                class_ty: self.enclosing_class_ty,
                analyzed: &analyzed,
                facts: self.facts,
            };
            rewrite_remember_stmts(&mut stmts, &rctx, &mut elide_dummy, 0);
        }
        if !analyzed.movable_groups.is_empty() {
            rewrite_movable_stmts(
                &mut stmts,
                &analyzed,
                self.facts.program,
                &mut elide_dummy,
                0,
            );
        }
        if !analyzed.calls.is_empty() || !analyzed.consume_sites.is_empty() {
            let call_map: BTreeMap<CodeUnit, &ComposableCallSite> =
                analyzed.calls.iter().map(|cs| (cs.at, cs)).collect();
            let consume_map: BTreeMap<CodeUnit, &ConsumeSite> = analyzed
                .consume_sites
                .iter()
                .map(|cs| (cs.at, cs))
                .collect();
            let mut dummy = false;
            rewrite_composable_calls_stmts(
                &mut stmts,
                &call_map,
                &consume_map,
                self.facts,
                self.kp,
                &mut dummy,
                0,
            );
        }

        // Safety gate: refuse to fold if ANY skipped Composer / `$changed` / `$default` local is
        // still referenced anywhere in `stmts` (prevents raw `LocalId` aliasing onto enclosing
        // method locals!).
        for &sl in &skipped_scaffolding_locals {
            if stmts_mention_local(&stmts, sl, 0) {
                return None;
            }
        }

        let local_map = copy_locals_into(impl_ast, self.body, &skip_locals)?;
        let label_shift = next_label(&self.body.stmts);
        let subst = InlineSubst {
            locals: local_map.clone(),
            local_exprs,
            field_exprs,
            this_expr: None,
            label_shift,
            _marker: std::marker::PhantomData,
        };
        apply_subst_stmts(&mut stmts, &subst, 0);

        let user_param_count = real_param_count.saturating_sub(user_param_start);
        let mut kparams = Vec::with_capacity(user_param_count);
        for jp in impl_ast
            .params
            .iter()
            .skip(user_param_start)
            .take(user_param_count)
        {
            let &new_l = local_map.get(&jp.local)?;
            kparams.push(LambdaParam {
                local: new_l,
                typed: false,
                it: user_param_count == 1,
            });
        }

        if let Some(b) = boxing {
            let boxed = JType::class(self.facts.symbols().get_method(b)?.class);
            box_returns(&mut stmts, b, &boxed, 0);
        }
        let body = stmts_to_kblock(stmts, self.facts, boxing.is_none(), true);
        self.hide_classes.push(block_cid);
        if self.unit_class_ids.contains(&block_cid) && !impl_on_block_class {
            self.hide_methods.push(impl_mid);
        }

        Some(KLambda {
            params: kparams,
            body,
            suspend: false,
            composable: true,
            receiver: None,
            sam_ctor: None,
            // A bare lambda's creation is the class's own, with no factory call.
            origin: if boxing.is_some() {
                LambdaOrigin::KotlinClass(block_cid)
            } else {
                LambdaOrigin::D8Class {
                    class: block_cid,
                    forwarder: Some(impl_mid),
                }
            },
        })
    }
}

// ============================================================================
// 10. singleton holder
// ============================================================================

fn run_singleton_holder(unit: &mut UnitAst, facts: &UnitFacts<'_>, fuel: &mut Fuel) -> bool {
    let Some(kp) = kotlin_plan(facts) else {
        return false;
    };
    if kp.program.options().compose_plain || !kp.units.is_kotlin_unit(facts.unit) {
        return false;
    }
    let plan_holders = kp.program.facts().singleton_holders();
    if plan_holders.is_empty() {
        return false;
    }
    let mut changed = false;

    // 1. Hide ONLY holders approved by the plan (`facts.singleton_holders()`) in a Kotlin unit
    //    (where `holder_plan_check` already ran during `languages()`).
    let holder_infos: Vec<(ClassId, crate::plan::SingletonHolder)> = unit
        .classes
        .iter()
        .filter(|c| c.hidden.is_none())
        .filter_map(|c| plan_holders.get(&c.id).cloned().map(|sh| (c.id, sh)))
        .collect();
    for (hcid, sh) in holder_infos {
        if fuel.consume(1).is_err() {
            return changed;
        }
        let reason = HiddenReason::new(HideKind::Kotlin(KotlinHide::ComposeSingletons));
        if hide::hide(unit, MemberKey::Class(hcid), reason.clone()) {
            changed = true;
            if let Some(c) = unit.class_mut(hcid) {
                c.kotlin_log.push(("singleton holder", KLog::Rewrite));
            }
        }
        for g in &sh.getters {
            let _ = hide::hide(unit, MemberKey::Class(g.block_class), reason.clone());
        }
    }

    // 2. In caller Kotlin units, replace `Holder.INSTANCE.getLambda$...()` with `@Composable { .. }`
    //    ONLY when `Holder` is registered in `facts.singleton_holders()` AND its unit is Kotlin!
    for c in &mut unit.classes {
        if c.hidden.is_some() {
            continue;
        }
        for member in &mut c.members {
            let MemberAst::Method(m) = member else {
                continue;
            };
            if m.hidden.is_some() || m.has_no_body() {
                continue;
            }
            if fuel.consume(1).is_err() {
                return changed;
            }
            let mut local_changed = false;
            let mut stmts = std::mem::take(&mut m.body.stmts);
            let mut repl = SingletonGetterReplacer {
                body: &mut m.body,
                facts,
                kp,
                fuel,
                changed: &mut local_changed,
            };
            repl.stmts(&mut stmts, 0);
            m.body.stmts = stmts;
            if local_changed {
                if m.compose.is_none() {
                    m.compose = Some(Box::new(ComposeElision::default()));
                }
                m.kotlin_log.push(("singleton holder", KLog::Rewrite));
                changed = true;
            }
        }
    }
    changed
}

struct SingletonGetterReplacer<'a, 'p> {
    body: &'a mut Body,
    facts: &'a UnitFacts<'p>,
    kp: &'a KotlinPlanned,
    fuel: &'a mut Fuel,
    changed: &'a mut bool,
}

impl SingletonGetterReplacer<'_, '_> {
    fn stmts(&mut self, stmts: &mut [Stmt], depth: usize) {
        if depth >= MAX_DEPTH {
            return;
        }
        for s in stmts {
            visit_stmt_exprs_mut(s, &mut |e| self.expr(e, depth + 1));
            visit_stmt_children_mut(s, &mut |list| self.stmts(list, depth + 1));
        }
    }

    fn expr(&mut self, e: &mut Expr, depth: usize) {
        if depth >= MAX_DEPTH {
            return;
        }
        if let Some(kl) = self.try_fold_getter_call(e) {
            let ty = e.ty.clone();
            let prov = e.prov;
            *e = Expr {
                kind: ExprKind::KLambda(Box::new(kl)),
                ty,
                prov,
            };
            *self.changed = true;
            return;
        }
        for_each_expr_child_mut(e, &mut |child| match child {
            ChildMut::Expr(c) => self.expr(c, depth + 1),
            ChildMut::Block(b) => {
                self.stmts(&mut b.stmts, depth + 1);
                if let Some(v) = &mut b.value {
                    self.expr(v, depth + 1);
                }
            }
            ChildMut::Stmts(list) => self.stmts(list, depth + 1),
        });
    }

    fn try_fold_getter_call(&mut self, e: &Expr) -> Option<KLambda> {
        let ExprKind::Call {
            recv: Some(_),
            target: InvokeTarget::Method(callee),
            args,
            ..
        } = &e.kind
        else {
            return None;
        };
        if !args.is_empty() {
            return None;
        }
        // Only consult pre-computed plan facts (`holder_of_getter` / `singleton_holders`) AND
        // verify the holder's unit is Kotlin (never bypassing `holder_plan_check` or re-lifting
        // arbitrary `<clinit>` methods!).
        let holder_cid = self.kp.program.facts().holder_of_getter(*callee)?;
        let holder_u = self.facts.plan.unit_of(holder_cid)?;
        if !self.kp.units.is_kotlin_unit(holder_u) {
            return None;
        }
        let sh = self
            .kp
            .program
            .facts()
            .singleton_holders()
            .get(&holder_cid)?;
        let getter = sh.getters.iter().copied().find(|g| g.getter == *callee)?;
        let impl_mid = find_block_impl_method(
            self.facts.program,
            &self.kp.program,
            getter.block_class,
            Some(holder_cid),
            &|m| self.facts.ir(m),
        )?;
        let ir = self.facts.ir(impl_mid)?;
        let analyzed = analyze_in_unit(self.facts, self.kp, impl_mid, self.fuel).ok()?;
        translate_block_method_to_klambda(self.body, getter, impl_mid, &ir, &analyzed, self.facts)
    }
}

// ============================================================================
// 11. composable call
// ============================================================================

fn run_composable_call(unit: &mut UnitAst, facts: &UnitFacts<'_>, fuel: &mut Fuel) -> bool {
    let Some(kp) = kotlin_plan(facts) else {
        return false;
    };
    if kp.program.options().compose_plain {
        return false;
    }
    let mut changed = false;
    for c in &mut unit.classes {
        if c.hidden.is_some() {
            continue;
        }
        for member in &mut c.members {
            let MemberAst::Method(m) = member else {
                continue;
            };
            if m.hidden.is_some() || m.has_no_body() || m.compose.is_none() {
                continue;
            }
            if fuel.consume(1).is_err() {
                return changed;
            }
            let analyzed = match analyze_in_unit(facts, kp, m.id, fuel) {
                Ok(a) => a,
                Err(e) => {
                    log_plan_mismatch(m, "composable call", &e);
                    continue;
                }
            };
            if analyzed.calls.is_empty() && analyzed.consume_sites.is_empty() {
                continue;
            }
            let call_map: BTreeMap<CodeUnit, &ComposableCallSite> =
                analyzed.calls.iter().map(|cs| (cs.at, cs)).collect();
            let consume_map: BTreeMap<CodeUnit, &ConsumeSite> = analyzed
                .consume_sites
                .iter()
                .map(|cs| (cs.at, cs))
                .collect();
            let mut local_changed = false;
            rewrite_composable_calls_stmts(
                &mut m.body.stmts,
                &call_map,
                &consume_map,
                facts,
                kp,
                &mut local_changed,
                0,
            );
            if local_changed {
                m.kotlin_log.push(("composable call", KLog::Rewrite));
                changed = true;
            }
        }
    }
    changed
}

fn rewrite_composable_calls_stmts(
    stmts: &mut [Stmt],
    call_map: &BTreeMap<CodeUnit, &ComposableCallSite>,
    consume_map: &BTreeMap<CodeUnit, &ConsumeSite>,
    facts: &UnitFacts<'_>,
    kp: &KotlinPlanned,
    changed: &mut bool,
    depth: usize,
) {
    if depth >= MAX_DEPTH {
        return;
    }
    for s in stmts {
        visit_stmt_exprs_mut(s, &mut |e| {
            rewrite_composable_calls_expr(e, call_map, consume_map, facts, kp, changed, depth + 1);
        });
        visit_stmt_children_mut(s, &mut |list| {
            rewrite_composable_calls_stmts(
                list,
                call_map,
                consume_map,
                facts,
                kp,
                changed,
                depth + 1,
            );
        });
    }
}

fn rewrite_composable_calls_expr(
    e: &mut Expr,
    call_map: &BTreeMap<CodeUnit, &ComposableCallSite>,
    consume_map: &BTreeMap<CodeUnit, &ConsumeSite>,
    facts: &UnitFacts<'_>,
    kp: &KotlinPlanned,
    changed: &mut bool,
    depth: usize,
) {
    if depth >= MAX_DEPTH {
        return;
    }
    for_each_expr_child_mut(e, &mut |child| match child {
        ChildMut::Expr(c) => {
            rewrite_composable_calls_expr(c, call_map, consume_map, facts, kp, changed, depth + 1);
        }
        ChildMut::Block(b) => {
            rewrite_composable_calls_stmts(
                &mut b.stmts,
                call_map,
                consume_map,
                facts,
                kp,
                changed,
                depth + 1,
            );
            if let Some(v) = &mut b.value {
                rewrite_composable_calls_expr(
                    v,
                    call_map,
                    consume_map,
                    facts,
                    kp,
                    changed,
                    depth + 1,
                );
            }
        }
        ChildMut::Stmts(list) => {
            rewrite_composable_calls_stmts(
                list,
                call_map,
                consume_map,
                facts,
                kp,
                changed,
                depth + 1,
            );
        }
    });

    let Some(prov) = e.prov else {
        return;
    };
    if let Some(&cs) = consume_map.get(&prov.at) {
        if matches!(
            &e.kind,
            ExprKind::Call {
                recv: Some(_),
                target: InvokeTarget::Method(m),
                args,
                ..
            } if *m == cs.target && args.len() == 1
        ) {
            let ExprKind::Call {
                target: InvokeTarget::Method(m),
                kind,
                mut args,
                ..
            } = std::mem::replace(&mut e.kind, ExprKind::This)
            else {
                return;
            };
            if let Some(local) = args.pop() {
                e.kind = ExprKind::ComposeConsume {
                    local: Box::new(local),
                    consume: m,
                    kind,
                };
                *changed = true;
            }
            return;
        }
    }
    let Some(&cs) = call_map.get(&prov.at) else {
        return;
    };
    if !matches!(
        &e.kind,
        ExprKind::Call {
            target: InvokeTarget::Method(m),
            ..
        } if *m == cs.target
    ) {
        return;
    }

    let ExprKind::Call {
        recv,
        target: InvokeTarget::Method(target),
        kind,
        args,
        ..
    } = std::mem::replace(&mut e.kind, ExprKind::This)
    else {
        return;
    };

    let has_ext_recv = callee_has_extension_receiver(target, kp);
    let param_names = callee_param_names(target, kp);
    let mut real_args: Vec<Expr> = args.into_iter().take(cs.real_arg_count).collect();
    let (final_recv, final_kind, arg_param_offset) = if has_ext_recv && !real_args.is_empty() {
        // Top-level extension (`7.Badge()`) or member extension on `this` (`"row".Row(3)`):
        // move arg 0 into receiver position so `kt_kcall` prints `extRecv.fn(args...)`.
        let can_use_ext_recv = recv.is_none()
            || recv
                .as_deref()
                .is_some_and(|r| matches!(r.kind, ExprKind::This));
        if can_use_ext_recv {
            let ext_recv = real_args.remove(0);
            (Some(ext_recv), dexrs_ir::InvokeKind::Virtual, 1usize)
        } else {
            (recv.map(|r| *r), kind, 0usize)
        }
    } else {
        (recv.map(|r| *r), kind, 0usize)
    };

    let mut kargs = Vec::new();
    let mut saw_omitted = false;
    for (i, val) in real_args.into_iter().enumerate() {
        let jvm_pi = i + arg_param_offset;
        let omitted = jvm_pi.checked_sub(cs.ext_offset).is_some_and(|val_pi| {
            cs.default_masks
                .get(val_pi / 31)
                .is_some_and(|&mask| (mask & (1 << (val_pi % 31))) != 0)
        });
        if omitted {
            saw_omitted = true;
            continue;
        }
        let name = if saw_omitted {
            jvm_pi
                .checked_sub(cs.ext_offset)
                .and_then(|val_pi| {
                    param_names.get(val_pi).cloned().or_else(|| {
                        (param_names.is_empty() && kp.program.decl_of_method(target).is_none())
                            .then(|| format!("p{val_pi}"))
                    })
                })
                .map(String::into_boxed_str)
        } else {
            None
        };
        kargs.push(KArg {
            param: u32::try_from(jvm_pi).unwrap_or(u32::MAX),
            name,
            value: val,
        });
    }

    let _ = facts;
    e.kind = ExprKind::KCall(Box::new(KCall {
        recv: final_recv,
        target,
        kind: final_kind,
        args: kargs,
        suspend: false,
        composable: true,
        default: None,
    }));
    *changed = true;
}

fn callee_has_extension_receiver(target: MethodId, kp: &KotlinPlanned) -> bool {
    if let Some(decl) = kp.program.decl_of_method(target) {
        if let Some(f) = kp.program.index().function(decl) {
            return f.receiver_parameter_type.is_some();
        }
    }
    if let Some(decl) = kp.program.library().method(target) {
        if let Some(f) = kp.program.library().function(decl) {
            return f.receiver_parameter_type.is_some();
        }
    }
    false
}

fn callee_param_names(target: MethodId, kp: &KotlinPlanned) -> Vec<String> {
    if let Some(decl) = kp.program.decl_of_method(target) {
        if let Some(f) = kp.program.index().function(decl) {
            return f.value_parameters.iter().map(|p| p.name.clone()).collect();
        }
    }
    if let Some(decl) = kp.program.library().method(target) {
        if let Some(f) = kp.program.library().function(decl) {
            return f.value_parameters.iter().map(|p| p.name.clone()).collect();
        }
    }
    Vec::new()
}

// ============================================================================
// 12. stability field
// ============================================================================

fn run_stability_field(unit: &mut UnitAst, facts: &UnitFacts<'_>, fuel: &mut Fuel) -> bool {
    let Some(kp) = kotlin_plan(facts) else {
        return false;
    };
    let compose_plain = kp.program.options().compose_plain;

    let mut to_hide_fields: Vec<(ClassId, FieldId)> = Vec::new();
    // Under `--compose-plain`, `(owner_cid, field_id, const_val)` to place as `const val $stable: Int = v`
    // in the class's companion object (or object itself).
    let mut plain_const_placements: Vec<(ClassId, FieldId, i32)> = Vec::new();
    let mut changed = false;

    for c in &mut unit.classes {
        if c.hidden.is_some() || !kp.program.is_kotlin_class(c.id) {
            continue;
        }
        if fuel.consume(1).is_err() {
            break;
        }
        let stable_fields: Vec<FieldId> = c
            .fields()
            .filter(|f| {
                f.hidden.is_none()
                    && f.access.is_public()
                    && f.access.is_static()
                    && f.access.is_final()
                    && f.ty == JType::INT
                    && kp.program.decl_of_field(f.id).is_none()
                    && facts.symbols().get_string(facts.symbols().field(f.id).name)
                        == Some("$stable")
            })
            .map(|f| f.id)
            .collect();

        if stable_fields.is_empty() {
            continue;
        }

        // Verify each `$stable` field is never written or written once unconditionally by a
        // constant `i32` in `<clinit>` (never written by a non-constant or another method).
        let mut verified: Vec<(FieldId, i32)> = Vec::new();
        for fid in stable_fields {
            if let Some(const_val) = verify_stable_const_init(c, fid, facts.program) {
                verified.push((fid, const_val));
            }
        }
        if verified.is_empty() {
            continue;
        }
        let verified_set: BTreeSet<FieldId> = verified.iter().map(|&(f, _)| f).collect();

        // Remove `$stable = <const>` from `<clinit>` (and hide `<clinit>` if empty).
        for member in &mut c.members {
            let MemberAst::Method(m) = member else {
                continue;
            };
            if m.kind != MethodKind::StaticInit || m.hidden.is_some() {
                continue;
            }
            let before = m.body.stmts.len();
            m.body
                .stmts
                .retain(|s| !is_stable_const_store(s, &verified_set));
            if m.body.stmts.len() != before {
                changed = true;
            }
            let only_empty = m
                .body
                .stmts
                .iter()
                .all(|s| matches!(s, Stmt::Comment(_) | Stmt::Return(None)));
            if only_empty {
                m.hidden = Some(HiddenReason::new(HideKind::Kotlin(
                    KotlinHide::ComposeStability,
                )));
                changed = true;
            }
        }
        for (fid, val) in verified {
            to_hide_fields.push((c.id, fid));
            if compose_plain {
                plain_const_placements.push((c.id, fid, val));
            }
        }
    }

    for (cid, fid) in to_hide_fields {
        if hide::hide(
            unit,
            MemberKey::Field(fid),
            HiddenReason::new(HideKind::Kotlin(KotlinHide::ComposeStability)),
        ) {
            changed = true;
            if !compose_plain {
                if let Some(c) = unit.class_mut(cid) {
                    c.kotlin_log.push(("stability field", KLog::Rewrite));
                }
            }
        }
    }

    // Under `--compose-plain`: emit `const val `$stable`: Int = v` in the class's companion object
    // (synthesising a companion object when absent), or directly inside an `object`/`data object`
    // (`docs/KOTLIN.md` §4.4).
    if compose_plain && !plain_const_placements.is_empty() {
        let mut used_ids: BTreeSet<u32> = unit.classes.iter().map(|c| c.id.0).collect();
        let mut next_synth_id = u32::MAX;
        for (cid, fid, val) in plain_const_placements {
            let prop = PropertyAst {
                name: "$stable".into(),
                ty: KType::not_null(JType::INT),
                mutable: false,
                field: Some(fid),
                getter: None,
                setter: None,
                setter_access: None,
                lateinit: false,
                constant: true,
                jvm_field: false,
                init: Some(Expr::lit(Literal::Int(val), JType::INT)),
                delegate: None,
                get_body: None,
                set_body: None,
                annotations: Vec::new(),
                modifiers: KModifiers::PUBLIC_FINAL,
            };

            let placement = unit.class(cid).map(|c| {
                let is_obj = c.kotlin.as_deref().is_some_and(|kd| {
                    matches!(
                        kd.kind,
                        KClassKind::Object | KClassKind::DataObject | KClassKind::Companion(_)
                    )
                });
                let existing_comp = c.kotlin.as_deref().and_then(|kd| kd.companion);
                (is_obj, existing_comp, c.ty)
            });
            let Some((is_obj, existing_comp, owner_ty)) = placement else {
                continue;
            };

            if is_obj {
                if let Some(c) = unit.class_mut(cid) {
                    if let Some(kd) = c.kotlin.as_deref_mut() {
                        if !kd.properties.iter().any(|p| p.name.as_ref() == "$stable") {
                            kd.properties.push(prop);
                            c.kotlin_log.push(("stability field", KLog::Rewrite));
                            changed = true;
                        }
                    }
                }
            } else if let Some(comp_cid) = existing_comp {
                if let Some(comp_c) = unit.class_mut(comp_cid) {
                    let kd = comp_c.kotlin.get_or_insert_with(|| {
                        Box::new(KotlinClassDecl::new(KClassKind::Companion(None)))
                    });
                    if !kd.properties.iter().any(|p| p.name.as_ref() == "$stable") {
                        kd.properties.push(prop);
                        changed = true;
                    }
                }
                if let Some(c) = unit.class_mut(cid) {
                    c.kotlin_log.push(("stability field", KLog::Rewrite));
                }
            } else {
                // Synthesise a `companion object { const val `$stable`: Int = v }` nested in `cid`.
                while used_ids.contains(&next_synth_id) && next_synth_id > 0 {
                    next_synth_id -= 1;
                }
                let synth_cid = ClassId(next_synth_id);
                used_ids.insert(next_synth_id);

                let mut comp_cls = ClassAst::new(synth_cid, owner_ty, AccessFlags::PUBLIC);
                let mut comp_kd = KotlinClassDecl::new(KClassKind::Companion(None));
                comp_kd.properties.push(prop);
                comp_cls.kotlin = Some(Box::new(comp_kd));
                unit.classes.push(comp_cls);

                if let Some(c) = unit.class_mut(cid) {
                    let kd = c
                        .kotlin
                        .get_or_insert_with(|| Box::new(KotlinClassDecl::new(KClassKind::Class)));
                    kd.companion = Some(synth_cid);
                    c.members.push(MemberAst::Class(synth_cid));
                    c.kotlin_log.push(("stability field", KLog::Rewrite));
                    changed = true;
                }
            }
        }
    }

    changed
}

/// Verifies that `$stable` field `fid` on class `c` is never written outside `<clinit>` and is
/// either never written in `<clinit>` (using its DEX static value or `0`) or written once
/// unconditionally in `<clinit>` by an `i32` constant. Returns `Some(const_val)` iff valid.
fn verify_stable_const_init(c: &ClassAst, fid: FieldId, program: &Program<'_>) -> Option<i32> {
    let clinit_id = c
        .methods()
        .find(|m| m.kind == MethodKind::StaticInit)
        .map(|m| m.id);

    // No method outside `<clinit>` may write `$stable`.
    for site in program.field_writes(fid) {
        if Some(site.method) != clinit_id {
            return None;
        }
    }

    // Inspect `<clinit>` AST for all writes to `fid`.
    let mut top_const_writes: Vec<i32> = Vec::new();
    let mut bad_write = false;
    if let Some(clinit) = c
        .methods()
        .find(|m| m.kind == MethodKind::StaticInit && m.hidden.is_none())
    {
        for s in &clinit.body.stmts {
            if let Stmt::Expr(e) = s {
                if let ExprKind::Assign {
                    target,
                    op: None,
                    value,
                } = &e.kind
                {
                    if matches!(target.kind, ExprKind::Field { obj: None, field } if field == fid) {
                        if let Some(v) = const_i64(value).and_then(|n| i32::try_from(n).ok()) {
                            top_const_writes.push(v);
                            continue;
                        }
                        bad_write = true;
                        break;
                    }
                }
            }
            if stmt_writes_field(s, fid, 0) {
                bad_write = true;
                break;
            }
        }
    }
    if bad_write || top_const_writes.len() > 1 {
        return None;
    }
    if let [only] = top_const_writes.as_slice() {
        return Some(*only);
    }

    // 0 writes in `<clinit>`: check `FieldAst::init` and DEX static constant value.
    if let Some(f) = c.fields().find(|f| f.id == fid) {
        if let Some(init) = &f.init {
            return const_i64(init).and_then(|n| i32::try_from(n).ok());
        }
    }
    if let Some(fdecl) = program.field_decl(fid) {
        return match fdecl.constant {
            Some(ProgramValue::Int(v)) => Some(v),
            None => Some(0),
            _ => None,
        };
    }
    Some(0)
}

fn stmt_writes_field(s: &Stmt, fid: FieldId, depth: usize) -> bool {
    if depth >= MAX_DEPTH {
        return true;
    }
    let mut hit = false;
    s.for_each_expr(|e| {
        if !hit && expr_writes_field(e, fid, depth + 1) {
            hit = true;
        }
    });
    if hit {
        return true;
    }
    for list in s.child_lists() {
        if list.iter().any(|c| stmt_writes_field(c, fid, depth + 1)) {
            return true;
        }
    }
    false
}

fn expr_writes_field(e: &Expr, fid: FieldId, depth: usize) -> bool {
    if depth >= MAX_DEPTH {
        return true;
    }
    match &e.kind {
        ExprKind::Assign { target, .. } => {
            if matches!(target.kind, ExprKind::Field { obj: None, field } if field == fid) {
                return true;
            }
        }
        ExprKind::Unary { op, e: inner } if op.is_increment() => {
            if matches!(inner.kind, ExprKind::Field { obj: None, field } if field == fid) {
                return true;
            }
        }
        _ => {}
    }
    let mut hit = false;
    e.for_each_child(|c| {
        if !hit && expr_writes_field(c, fid, depth + 1) {
            hit = true;
        }
    });
    hit
}

fn is_stable_const_store(s: &Stmt, stable_fields: &BTreeSet<FieldId>) -> bool {
    let Stmt::Expr(e) = s else {
        return false;
    };
    let ExprKind::Assign {
        target,
        op: None,
        value,
    } = &e.kind
    else {
        return false;
    };
    matches!(
        target.kind,
        ExprKind::Field { obj: None, field } if stable_fields.contains(&field)
    ) && const_i64(value).is_some()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::km::{KmAnnotation, KmTypeFlags};

    #[test]
    fn is_dirty_expr_handles_deep_bitwise_chain_in_linear_time() {
        let mut dirty_locals = BTreeSet::new();
        dirty_locals.insert(LocalId(0));
        let analyzed = AnalyzedCompose {
            is_lambda_block: false,
            elision: ComposeElision::default(),
            roles: ComposeRoles::default(),
            slots: Vec::new(),
            changed_count: 1,
            default_count: 0,
            composer_ast_param: Some(0),
            deleted_ats: BTreeMap::new(),
            remember_scaffolding_ats: BTreeSet::new(),
            remembers: Vec::new(),
            calls: Vec::new(),
            consume_sites: Vec::new(),
            movable_groups: Vec::new(),
        };
        // Depth 50 bitwise chain: would take 2^50 calls without computing l/r once!
        let mut e = Expr::local(LocalId(0), JType::INT);
        for k in 1..=50 {
            e = Expr::synth(
                ExprKind::Binary {
                    op: JBinOp::Or,
                    l: Box::new(e),
                    r: Box::new(Expr::lit(Literal::Int(k), JType::INT)),
                },
                JType::INT,
            );
        }
        assert!(is_dirty_expr(&e, &analyzed, &dirty_locals, 0));
    }

    #[test]
    fn km_type_to_ktype_guards_overflow_and_maps_all_kotlin_types() {
        let dex_path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/data/k3_compose/clean-compose.dex");
        let bytes = std::fs::read(&dex_path).expect("read clean-compose.dex");
        let dex = dexrs_format::Dex::open(&bytes).expect("parse dex");
        let mut program = dexrs_model::Program::new();
        program
            .add_dex("classes.dex", dex, dexrs_model::Role::Primary)
            .expect("add dex");

        let empty_scope = TypeParamScope::new();
        // 1. Hostile overflow classifier `kotlin/Function18446744073709551615` must NOT panic!
        let hostile = KmType {
            flags: KmTypeFlags(0),
            classifier: KmClassifier::Class("kotlin/Function18446744073709551615".into()),
            arguments: Vec::new(),
            abbreviated_type: None,
            outer_type: None,
            flexible_type_upper_bound: None,
            is_raw: false,
            annotations: Vec::new(),
        };
        let kt_hostile = km_type_to_ktype(&hostile, &program, &empty_scope);
        assert!(kt_hostile.fun_type.is_none());

        // 2. Primitive arrays (`kotlin/IntArray`) and `kotlin/Array<kotlin/String>`.
        let int_arr = KmType {
            flags: KmTypeFlags(0),
            classifier: KmClassifier::Class("kotlin/IntArray".into()),
            arguments: Vec::new(),
            abbreviated_type: None,
            outer_type: None,
            flexible_type_upper_bound: None,
            is_raw: false,
            annotations: Vec::new(),
        };
        assert_eq!(
            km_type_to_ktype(&int_arr, &program, &empty_scope).ty,
            JType::Array(Box::new(JType::Prim(Prim::Int)))
        );

        // 3. Extension `@Composable` function type `ColumnScope.() -> Unit`.
        let col_scope = KmType {
            flags: KmTypeFlags(0),
            classifier: KmClassifier::Class("kotlin/String".into()),
            arguments: Vec::new(),
            abbreviated_type: None,
            outer_type: None,
            flexible_type_upper_bound: None,
            is_raw: false,
            annotations: Vec::new(),
        };
        let unit_km = KmType {
            flags: KmTypeFlags(0),
            classifier: KmClassifier::Class("kotlin/Unit".into()),
            arguments: Vec::new(),
            abbreviated_type: None,
            outer_type: None,
            flexible_type_upper_bound: None,
            is_raw: false,
            annotations: Vec::new(),
        };
        let ext_comp_fn = KmType {
            flags: KmTypeFlags(0),
            classifier: KmClassifier::Class("kotlin/Function1".into()),
            arguments: vec![
                KmTypeProjection::Type {
                    variance: KmVariance::Invariant,
                    type_: col_scope,
                },
                KmTypeProjection::Type {
                    variance: KmVariance::Invariant,
                    type_: unit_km,
                },
            ],
            abbreviated_type: None,
            outer_type: None,
            flexible_type_upper_bound: None,
            is_raw: false,
            annotations: vec![
                KmAnnotation {
                    class_name: "androidx/compose/runtime/Composable".into(),
                    arguments: Vec::new(),
                },
                KmAnnotation {
                    class_name: "kotlin/ExtensionFunctionType".into(),
                    arguments: Vec::new(),
                },
            ],
        };
        let kt_ext = km_type_to_ktype(&ext_comp_fn, &program, &empty_scope);
        let ft = kt_ext.fun_type.expect("must produce KFunType");
        assert!(ft.composable);
        assert!(
            ft.receiver.is_some(),
            "ExtensionFunctionType must set receiver"
        );
        assert!(ft.params.is_empty(), "receiver must be moved out of params");

        // 4. Type parameter resolution (`KmClassifier::TypeParameter`).
        let mut scope = TypeParamScope::new();
        scope.insert(7, (JTypeVarOwner::Method(MethodId(0)), 0, Box::from("T")));
        let tp_km = KmType {
            flags: KmTypeFlags(0),
            classifier: KmClassifier::TypeParameter(7),
            arguments: Vec::new(),
            abbreviated_type: None,
            outer_type: None,
            flexible_type_upper_bound: None,
            is_raw: false,
            annotations: Vec::new(),
        };
        assert!(matches!(
            km_type_to_ktype(&tp_km, &program, &scope).ty,
            JType::TypeVar { ref name, .. } if name.as_ref() == "T"
        ));
    }

    #[test]
    fn remember_setup_rejects_side_effects_in_if_arms_and_compound_exprs() {
        let role_at = CodeUnit(10);
        let mut deleted_ats = BTreeMap::new();
        deleted_ats.insert(role_at, ComposeRole::Changed);
        let analyzed = AnalyzedCompose {
            is_lambda_block: false,
            elision: ComposeElision::default(),
            roles: super::super::roles::ComposeRoles::default(),
            slots: Vec::new(),
            changed_count: 1,
            default_count: 0,
            composer_ast_param: Some(0),
            deleted_ats,
            remember_scaffolding_ats: BTreeSet::new(),
            remembers: Vec::new(),
            calls: Vec::new(),
            consume_sites: Vec::new(),
            movable_groups: Vec::new(),
        };
        let key_ats: BTreeSet<CodeUnit> = BTreeSet::from([role_at]);
        let calc_block = KBlock {
            stmts: Vec::new(),
            value: None,
        };
        let after_if: Vec<Stmt> = Vec::new();
        let needed_setup_locals: BTreeSet<LocalId> = BTreeSet::from([LocalId(1)]);

        let role_call = Expr {
            kind: ExprKind::Call {
                recv: None,
                target: dexrs_ir::InvokeTarget::Method(MethodId(1)),
                kind: dexrs_ir::InvokeKind::Static,
                type_args: Vec::new(),
                args: Vec::new(),
            },
            ty: JType::BOOLEAN,
            prov: Some(dexrs_ast::Provenance {
                method: MethodId(0),
                at: role_at,
            }),
        };
        let user_call = Expr {
            kind: ExprKind::Call {
                recv: None,
                target: dexrs_ir::InvokeTarget::Method(MethodId(2)),
                kind: dexrs_ir::InvokeKind::Static,
                type_args: Vec::new(),
                args: vec![role_call.clone()],
            },
            ty: JType::VOID,
            prov: Some(dexrs_ast::Provenance {
                method: MethodId(0),
                at: CodeUnit(20),
            }),
        };
        let pure_side_effect = Expr {
            kind: ExprKind::Call {
                recv: None,
                target: dexrs_ir::InvokeTarget::Method(MethodId(3)),
                kind: dexrs_ir::InvokeKind::Static,
                type_args: Vec::new(),
                args: Vec::new(),
            },
            ty: JType::VOID,
            prov: Some(dexrs_ast::Provenance {
                method: MethodId(0),
                at: CodeUnit(30),
            }),
        };

        // 1. Compound side-effecting call wrapping a remember-role subexpression must NOT match
        //    `is_remember_setup_expr_stmt`.
        assert!(
            !is_remember_setup_expr_stmt(
                &user_call,
                &key_ats,
                &analyzed,
                &calc_block,
                &after_if,
                &needed_setup_locals,
            ),
            "compound user call wrapping a role call must be rejected"
        );
        // Direct role call IS allowed.
        assert!(is_remember_setup_expr_stmt(
            &role_call,
            &key_ats,
            &analyzed,
            &calc_block,
            &after_if,
            &needed_setup_locals,
        ));

        // 2. `If` with a role condition whose `then` arm contains a user side effect must be
        //    rejected by `is_remember_setup_inner_stmt` (and `stmt_is_remember_invalid_setup`).
        let bad_if = Stmt::If {
            cond: role_call.clone(),
            then: vec![Stmt::Expr(pure_side_effect)],
            else_: Vec::new(),
        };
        assert!(
            !is_remember_setup_inner_stmt(
                &bad_if,
                &key_ats,
                &analyzed,
                &calc_block,
                &after_if,
                &needed_setup_locals,
                0,
            ),
            "If with role cond and user side-effect in then-branch must be rejected"
        );

        // Clean `If` with role cond and pure assignment to a dead setup local IS allowed.
        let good_if = Stmt::If {
            cond: role_call,
            then: vec![Stmt::Expr(Expr::synth(
                ExprKind::Assign {
                    target: Box::new(Expr::synth(ExprKind::Local(LocalId(1)), JType::BOOLEAN)),
                    op: None,
                    value: Box::new(Expr::synth(
                        ExprKind::Lit(dexrs_ast::Literal::Bool(true)),
                        JType::BOOLEAN,
                    )),
                },
                JType::BOOLEAN,
            ))],
            else_: Vec::new(),
        };
        assert!(is_remember_setup_inner_stmt(
            &good_if,
            &key_ats,
            &analyzed,
            &calc_block,
            &after_if,
            &needed_setup_locals,
            0,
        ));
    }
}
