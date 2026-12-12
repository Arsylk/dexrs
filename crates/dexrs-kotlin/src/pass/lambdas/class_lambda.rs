//! `docs/KOTLIN.md` §4.3 "class lambda" row (early `Class` pass, runs before `COMMON`'s
//! "anonymous classes" and "lambdas" rows).
//!
//! Folds:
//! - subclasses of `kotlin.jvm.internal.Lambda` (`-Xlambdas=class`, LV < 2.0),
//! - `Object`-extending Kotlin class lambdas (kotlinc 2.x),
//! - d8 / R8 synthetic lambda classes (including those with R8-inlined multi-statement bodies or
//!   non-synthetic `$lambda$` helpers that `COMMON`'s Java-typed lambda pass skips), and
//! - R8 horizontally merged lambda groups (`switch (this.classId)`).
//!
//! Compose restart lambdas and composable-lambda block classes are left for §4.4's rows, and
//! coroutine state machines / function references are left for K4 / `function reference`.

use std::collections::{BTreeMap, BTreeSet};

use dexrs_ast::{
    Body, CaseLabel, ClassAst, Expr, ExprKind, HiddenReason, HideKind, JType, JTypeArg, KBlock,
    KInit, KLambda, KLocal, KLog, KType, KotlinHide, LambdaBody, LambdaOrigin, LambdaParam,
    LocalId, LocalRole, MemberAst, MemberKey, MethodAst, MethodKind, NameHint, Stmt, UnitAst,
};
use dexrs_idioms::{
    IdiomTarget, Pass, RefKey, UnitFacts, hide, printed_refs, printed_refs_without,
};
use dexrs_ir::{Fuel, InvokeKind, InvokeTarget};
use dexrs_model::{ClassId, FieldId, MethodId, Prim, TypeId};

use super::fold::{
    ChildMut, InlineSubst, MAX_DEPTH, SiteOwner, UnitSiteIndex, apply_subst_stmts, const_i64,
    copy_locals_into, final_locals, find_instance_field, fold_at_indexed_owner,
    for_each_expr_child_mut, function_family_arity, is_safe_capture, is_unbox_method,
    is_unit_instance, kotlin_plan, next_label, owner_body_mut, sam_interface_arity,
    stmts_to_kblock, ty_mentions, visit_stmt_children_mut, visit_stmt_exprs_mut,
};
use crate::plan::RuntimeRole;

/// The early `class lambda` pass (`docs/KOTLIN.md` §4.3).
pub(crate) struct ClassLambdaPass;

/// Registered instance.
pub(crate) static CLASS_LAMBDA: ClassLambdaPass = ClassLambdaPass;

impl Pass for ClassLambdaPass {
    fn name(&self) -> &'static str {
        "class lambda"
    }

    fn targets(&self) -> &'static [IdiomTarget] {
        &[IdiomTarget::Kotlin]
    }

    fn run(&self, unit: &mut UnitAst, facts: &UnitFacts<'_>, fuel: &mut Fuel) -> bool {
        let Some(kp) = kotlin_plan(facts) else {
            return false;
        };
        let pf = kp.program.facts();
        let obj_ty = facts.program.object_type();
        let lambda_bases = kp.program.runtime().types(RuntimeRole::Lambda);
        // Filter candidates by cheap O(1) class-shape checks BEFORE scanning the whole unit
        // for Compose-reserved classes (which also iterates `singleton_holders`) or building
        // `UnitSiteIndex`.
        let mut candidates: Vec<ClassId> = unit
            .classes
            .iter()
            .filter(|c| {
                if c.id == unit.top || c.hidden.is_some() || c.interfaces.len() != 1 {
                    return false;
                }
                if pf.machine(c.id).is_some()
                    || pf.function_references().contains(&c.id)
                    || pf.is_singleton_holder(c.id)
                    || pf.is_mapping_class(c.id)
                {
                    return false;
                }
                // Neither single-lambda nor R8-group folding touches user-declared Kotlin classes
                // (`k = 1`, `KotlinMetadata::Class`) unless `d8_lambdas` recognises an R8 group.
                let is_d8 = pf.d8_lambdas().contains(&c.id);
                if !is_d8
                    && matches!(
                        kp.program.metadata(c.id).map(|m| &m.metadata),
                        Some(crate::metadata::KotlinMetadata::Class(_))
                    )
                {
                    return false;
                }
                let super_ty = c.superclass.as_ref().and_then(JType::class_id);
                let base_ok = super_ty.is_none()
                    || super_ty == Some(obj_ty)
                    || super_ty.is_some_and(|t| lambda_bases.contains(&t));
                base_ok || is_d8
            })
            .map(|c| c.id)
            .collect();
        if candidates.is_empty() {
            return false;
        }
        let compose_reserved = collect_compose_reserved_classes(unit, facts);
        if !compose_reserved.is_empty() {
            candidates.retain(|cid| !compose_reserved.contains(cid));
            if candidates.is_empty() {
                return false;
            }
        }

        // Pre-index all candidate creation/`INSTANCE` sites and other references in ONE O(S)
        // pass over `unit` so folding `N` lambdas is O(S) instead of O(N * S).
        let index_specs: Vec<(ClassId, TypeId, Option<FieldId>)> = candidates
            .iter()
            .filter_map(|&cid| {
                let c = unit.class(cid)?;
                let inst = find_instance_field(unit, cid, facts);
                Some((cid, c.ty, inst))
            })
            .collect();
        let site_index = UnitSiteIndex::build(unit, facts, &index_specs);

        let mut finals_cache: BTreeMap<SiteOwner, BTreeSet<LocalId>> = BTreeMap::new();
        let mut label_cache: BTreeMap<SiteOwner, u32> = BTreeMap::new();
        // Pre-pass snapshots of mutated enclosing bodies for atomic rollback if `printed_refs`
        // detects any remaining reference or truncation.
        let mut body_snapshots: BTreeMap<SiteOwner, Body> = BTreeMap::new();
        let mut folded_single: Vec<(ClassId, SiteOwner, Option<MethodId>)> = Vec::new();
        let mut r8_group_candidates: Vec<ClassId> = Vec::new();

        for cid in candidates {
            if fuel.consume(1).is_err() {
                break;
            }
            if let Some((owner, helper_to_hide)) = try_fold_single_lambda_indexed(
                unit,
                facts,
                cid,
                &site_index,
                &mut finals_cache,
                &mut label_cache,
                &mut body_snapshots,
            ) {
                folded_single.push((cid, owner, helper_to_hide));
            } else {
                r8_group_candidates.push(cid);
            }
        }

        // Verify in ONE `printed_refs` pass that every folded single-site lambda class has zero
        // remaining references in `unit`. If any class fails (or `refs.truncated`), atomically
        // roll back every enclosing body that absorbed it and unhide the affected classes/helpers.
        let mut changed = false;
        if !folded_single.is_empty() {
            let mut active: BTreeMap<ClassId, (SiteOwner, Option<MethodId>)> = BTreeMap::new();
            for (cid, owner, helper) in folded_single {
                active.insert(cid, (owner, helper));
            }
            loop {
                let refs = printed_refs(unit, facts.symbols());
                let bad_owners: BTreeSet<SiteOwner> = active
                    .iter()
                    .filter_map(|(&cid, &(owner, _))| {
                        (refs.truncated || refs.refers_to(unit, MemberKey::Class(cid)))
                            .then_some(owner)
                    })
                    .collect();
                if bad_owners.is_empty() {
                    break;
                }
                // Roll back every body in `bad_owners` and unhide all classes/helpers folded into it.
                for &owner in &bad_owners {
                    if let Some(saved) = body_snapshots.remove(&owner) {
                        if let Some(b) = owner_body_mut(unit, owner) {
                            *b = saved;
                        }
                    }
                }
                let to_unhide: Vec<(ClassId, Option<MethodId>)> = active
                    .iter()
                    .filter_map(|(&cid, &(owner, helper))| {
                        bad_owners.contains(&owner).then_some((cid, helper))
                    })
                    .collect();
                for (cid, helper) in to_unhide {
                    active.remove(&cid);
                    if let Some(c) = unit.class_mut(cid) {
                        c.hidden = None;
                    }
                    if let Some(hid) = helper {
                        if let Some(m) = unit.method_mut(hid) {
                            m.hidden = None;
                        }
                    }
                }
                if active.is_empty() {
                    break;
                }
            }
            for &cid in active.keys() {
                if let Some(c) = unit.class_mut(cid) {
                    c.kotlin_log.push(("class lambda", KLog::Rewrite));
                }
                changed = true;
            }
        }

        // Now try R8 lambda groups on remaining non-folded candidates (multi-site classes).
        for cid in r8_group_candidates {
            if fuel.consume(1).is_err() {
                break;
            }
            // Fast skip using pre-indexed site count: a group must have >= 1 creation site.
            if site_index.get(cid).is_some_and(|e| e.sites == 0) {
                continue;
            }
            if try_fold_r8_lambda_group(unit, facts, cid, fuel) {
                changed = true;
            }
        }
        changed
    }
}

/// Collects classes created directly as arguments to Compose `updateScope`,
/// `rememberComposableLambda`, `composableLambda`, or `composableLambdaInstance` (or stored
/// into a `ScopeUpdateScope` field), so `class lambda` leaves them to §4.4's Compose rows.
fn collect_compose_reserved_classes(unit: &UnitAst, facts: &UnitFacts<'_>) -> BTreeSet<ClassId> {
    let mut out = BTreeSet::new();
    let Some(kp) = kotlin_plan(facts) else {
        return out;
    };
    let rt = kp.program.runtime();
    let mut reserved_callees: BTreeSet<MethodId> = BTreeSet::new();
    for role in [
        RuntimeRole::UpdateScope,
        RuntimeRole::RememberComposableLambda,
        RuntimeRole::ComposableLambda,
        RuntimeRole::ComposableLambdaInstance,
    ] {
        reserved_callees.extend(rt.methods(role));
    }
    // Also reserve any block class owned by a SingletonHolder.
    for holder in kp.program.facts().singleton_holders().values() {
        for g in &holder.getters {
            out.insert(g.block_class);
        }
    }
    let end_restart: BTreeSet<MethodId> = rt
        .methods(RuntimeRole::EndRestartGroup)
        .into_iter()
        .collect();
    let scope_types: BTreeSet<TypeId> = end_restart
        .iter()
        .filter_map(|&m| {
            facts
                .symbols()
                .get_method(m)
                .and_then(|s| facts.symbols().get_proto(s.proto))
                .map(|p| p.ret)
        })
        .collect();

    for c in &unit.classes {
        if c.hidden.is_some() {
            continue;
        }
        for m in c.methods() {
            if m.hidden.is_some() {
                continue;
            }
            scan_compose_reserved_stmts(
                &m.body.stmts,
                facts,
                &reserved_callees,
                &scope_types,
                &mut out,
                0,
            );
        }
    }
    out
}

fn scan_compose_reserved_stmts(
    stmts: &[Stmt],
    facts: &UnitFacts<'_>,
    reserved_callees: &BTreeSet<MethodId>,
    scope_types: &BTreeSet<TypeId>,
    out: &mut BTreeSet<ClassId>,
    depth: usize,
) {
    if depth >= MAX_DEPTH {
        return;
    }
    for s in stmts {
        s.for_each_expr(|e| {
            scan_compose_reserved_expr(e, facts, reserved_callees, scope_types, out, depth + 1);
        });
        for list in s.child_lists() {
            scan_compose_reserved_stmts(list, facts, reserved_callees, scope_types, out, depth + 1);
        }
    }
}

fn scan_compose_reserved_expr(
    e: &Expr,
    facts: &UnitFacts<'_>,
    reserved_callees: &BTreeSet<MethodId>,
    scope_types: &BTreeSet<TypeId>,
    out: &mut BTreeSet<ClassId>,
    depth: usize,
) {
    if depth >= MAX_DEPTH {
        return;
    }
    match &e.kind {
        ExprKind::Call {
            target: InvokeTarget::Method(m),
            args,
            ..
        } if reserved_callees.contains(m) => {
            for a in args {
                if let Some(cid) = new_or_instance_class(a, facts) {
                    out.insert(cid);
                }
            }
        }
        ExprKind::Assign { target, value, .. } => {
            if let ExprKind::Field {
                obj: Some(_),
                field,
            } = &target.kind
            {
                let f_cls = facts.symbols().field(*field).class;
                if scope_types.contains(&f_cls) {
                    if let Some(cid) = new_or_instance_class(value, facts) {
                        out.insert(cid);
                    }
                }
            }
        }
        _ => {}
    }
    e.for_each_child(|c| {
        scan_compose_reserved_expr(c, facts, reserved_callees, scope_types, out, depth + 1);
    });
}

fn new_or_instance_class(e: &Expr, facts: &UnitFacts<'_>) -> Option<ClassId> {
    match &e.kind {
        ExprKind::New { ty, body: None, .. } => {
            ty.class_id().and_then(|t| facts.program.class_id(t))
        }
        ExprKind::Cast { e: inner, .. } => new_or_instance_class(inner, facts),
        ExprKind::Field { obj: None, field } => {
            let cls_ty = facts.symbols().field(*field).class;
            facts.program.class_id(cls_ty)
        }
        _ => None,
    }
}

/// Information extracted from a class lambda's constructor.
struct CtorMapping {
    /// Maps each capture field to its constructor parameter index.
    field_to_param: BTreeMap<FieldId, usize>,
    /// Number of constructor parameters.
    param_count: usize,
    /// If `super(arity)` was called on `Lambda`, its constant arity.
    super_arity: Option<usize>,
}

/// Parses a lambda class's constructor(s): each parameter stored into a distinct instance field
/// and `super()` or `super(arity)` called. Falls back to `facts.ir(ctor.id)` when the constructor
/// dropped to Tier 3/4 (e.g. `no Kotlin form: package-private constructor` on `Lambda` subclasses).
fn parse_lambda_ctor(
    class: &ClassAst,
    is_kotlin_lambda_base: bool,
    facts: &UnitFacts<'_>,
) -> Option<CtorMapping> {
    let ctors: Vec<&MethodAst> = class
        .methods()
        .filter(|m| m.kind == MethodKind::Constructor && m.hidden.is_none())
        .collect();
    if ctors.is_empty() {
        // R8 may strip a 0-arg constructor on a capture-less lambda class and invoke `Object.<init>()`.
        if !is_kotlin_lambda_base && class.fields().all(|f| f.access.is_static()) {
            return Some(CtorMapping {
                field_to_param: BTreeMap::new(),
                param_count: 0,
                super_arity: None,
            });
        }
        return None;
    }
    let [ctor] = ctors.as_slice() else {
        return None;
    };
    if ctor.has_no_body()
        || matches!(
            ctor.tier,
            dexrs_ast::Tier::Listing | dexrs_ast::Tier::Bytecode
        )
    {
        let ir = facts.ir(ctor.id)?;
        return parse_lambda_ctor_ir(class, &ir, ctor.params.len(), is_kotlin_lambda_base, facts);
    }
    let param_index: BTreeMap<LocalId, usize> = ctor
        .params
        .iter()
        .enumerate()
        .map(|(i, p)| (p.local, i))
        .collect();
    let mut field_to_param: BTreeMap<FieldId, usize> = BTreeMap::new();
    let mut super_arity: Option<usize> = None;
    let mut saw_super = false;

    for s in &ctor.body.stmts {
        match s {
            Stmt::Comment(_) | Stmt::Return(None) => {}
            Stmt::CtorCall {
                kind: dexrs_ast::CtorKind::Super,
                outer: None,
                args,
                ..
            } => {
                if saw_super {
                    return None;
                }
                saw_super = true;
                if is_kotlin_lambda_base {
                    let [a0] = args.as_slice() else {
                        return None;
                    };
                    let n = const_i64(a0)?;
                    super_arity = usize::try_from(n).ok();
                    super_arity?;
                } else if !args.is_empty() {
                    return None;
                }
            }
            Stmt::Expr(e) => {
                let ExprKind::Assign {
                    target,
                    op: None,
                    value,
                } = &e.kind
                else {
                    return None;
                };
                let ExprKind::Field {
                    obj: Some(obj),
                    field,
                } = &target.kind
                else {
                    return None;
                };
                if !matches!(obj.kind, ExprKind::This) {
                    return None;
                }
                let ExprKind::Local(l) = value.kind else {
                    return None;
                };
                let &pi = param_index.get(&l)?;
                if field_to_param.insert(*field, pi).is_some() {
                    return None;
                }
            }
            _ => return None,
        }
    }
    if !saw_super {
        return None;
    }
    // Every non-static field of the class must be initialised by the constructor.
    let instance_fields: Vec<FieldId> = class
        .fields()
        .filter(|f| !f.access.is_static())
        .map(|f| f.id)
        .collect();
    if field_to_param.len() != instance_fields.len() || field_to_param.len() != ctor.params.len() {
        return None;
    }
    Some(CtorMapping {
        field_to_param,
        param_count: ctor.params.len(),
        super_arity,
    })
}

/// IR fallback for [`parse_lambda_ctor`] when `<init>` is Tier 3/4 (e.g. package-private).
fn parse_lambda_ctor_ir(
    class: &ClassAst,
    ir: &dexrs_ir::MethodIr,
    param_count: usize,
    is_kotlin_lambda_base: bool,
    facts: &UnitFacts<'_>,
) -> Option<CtorMapping> {
    if ir.blocks.len() != 1 {
        return None;
    }
    let blk = ir.blocks.first()?;
    if !matches!(blk.term, dexrs_ir::Terminator::Return(None)) {
        return None;
    }
    let this_val = *ir.params.first()?;
    let param_index: BTreeMap<dexrs_ir::ValueId, usize> = ir
        .params
        .iter()
        .skip(1)
        .enumerate()
        .map(|(i, &v)| (v, i))
        .collect();
    let s = facts.symbols();
    let mut field_to_param: BTreeMap<FieldId, usize> = BTreeMap::new();
    let mut super_arity: Option<usize> = None;
    let mut saw_super = false;

    for &ii in &blk.insts {
        let inst = ir.inst(ii)?;
        match inst.op {
            dexrs_ir::Op::Const { .. } => {}
            dexrs_ir::Op::InstancePut {
                obj, field, value, ..
            } if obj == this_val => {
                let &pi = param_index.get(&value)?;
                if field_to_param.insert(field, pi).is_some() {
                    return None;
                }
            }
            dexrs_ir::Op::Invoke {
                kind: InvokeKind::Direct,
                target: InvokeTarget::Method(m),
                args,
                ..
            } if !saw_super => {
                let sym = s.method(m);
                let ops = ir.operands_of(args);
                if s.get_string(sym.name) != Some("<init>")
                    || ops.first().copied() != Some(this_val)
                {
                    return None;
                }
                saw_super = true;
                let super_args = ops.get(1..)?;
                if is_kotlin_lambda_base {
                    let [a0] = super_args else {
                        return None;
                    };
                    let c_ii = ir.value(*a0)?.def.inst()?;
                    let dexrs_ir::Op::Const {
                        value: dexrs_ir::ConstValue::I32(n),
                        ..
                    } = ir.inst(c_ii)?.op
                    else {
                        return None;
                    };
                    super_arity = usize::try_from(n).ok();
                    super_arity?;
                } else if !super_args.is_empty() {
                    return None;
                }
            }
            _ => return None,
        }
    }
    if !saw_super {
        return None;
    }
    let instance_fields: Vec<FieldId> = class
        .fields()
        .filter(|f| !f.access.is_static())
        .map(|f| f.id)
        .collect();
    if field_to_param.len() != instance_fields.len() || field_to_param.len() != param_count {
        return None;
    }
    Some(CtorMapping {
        field_to_param,
        param_count,
        super_arity,
    })
}

/// Checks whether `bridge` only casts/unboxes its parameters, forwards to `typed`, and returns
/// (optionally boxing or returning `Unit.INSTANCE`). Falls back to `facts.ir(bridge.id)` when
/// the bridge dropped to Tier 3/4.
fn is_forwarding_bridge(bridge: &MethodAst, typed: MethodId, facts: &UnitFacts<'_>) -> bool {
    if bridge.has_no_body()
        || matches!(
            bridge.tier,
            dexrs_ast::Tier::Listing | dexrs_ast::Tier::Bytecode
        )
    {
        return facts
            .ir(bridge.id)
            .is_some_and(|ir| is_forwarding_bridge_ir(&ir, typed, facts));
    }
    let mut found_call = false;
    for s in &bridge.body.stmts {
        match s {
            Stmt::Comment(_) => {}
            Stmt::Return(Some(e)) => {
                if expr_is_forward_call(e, typed, &bridge.params, facts) {
                    found_call = true;
                } else if found_call && is_unit_instance(e, facts) {
                    // `this.invoke(...); return Unit.INSTANCE;`
                } else {
                    return false;
                }
            }
            Stmt::Return(None) => {
                if !found_call {
                    return false;
                }
            }
            Stmt::Expr(e)
                if !found_call && expr_is_forward_call(e, typed, &bridge.params, facts) =>
            {
                found_call = true;
            }
            _ => return false,
        }
    }
    found_call
}

/// IR fallback for [`is_forwarding_bridge`] when a synthetic bridge dropped to Tier 3/4.
fn is_forwarding_bridge_ir(
    ir: &dexrs_ir::MethodIr,
    typed: MethodId,
    facts: &UnitFacts<'_>,
) -> bool {
    if ir.blocks.len() != 1 {
        return false;
    }
    let Some(blk) = ir.blocks.first() else {
        return false;
    };
    let Some(&this_val) = ir.params.first() else {
        return false;
    };
    let bridge_params = ir.params.get(1..).unwrap_or(&[]);
    let mut param_origin: BTreeMap<dexrs_ir::ValueId, usize> = bridge_params
        .iter()
        .enumerate()
        .map(|(i, &v)| (v, i))
        .collect();
    let mut call_dst: Option<dexrs_ir::ValueId> = None;
    let mut saw_call = false;
    let mut unit_val: Option<dexrs_ir::ValueId> = None;
    let unit_tys: BTreeSet<TypeId> = kotlin_plan(facts)
        .map(|kp| {
            kp.program
                .runtime()
                .types(RuntimeRole::Unit)
                .into_iter()
                .collect()
        })
        .unwrap_or_default();
    let s = facts.symbols();

    for &ii in &blk.insts {
        let Some(inst) = ir.inst(ii) else {
            return false;
        };
        match inst.op {
            dexrs_ir::Op::CheckCast { obj, dst, .. } => {
                if let Some(&pi) = param_origin.get(&obj) {
                    param_origin.insert(dst, pi);
                } else if Some(obj) == call_dst {
                    call_dst = Some(dst);
                } else {
                    return false;
                }
            }
            dexrs_ir::Op::Invoke {
                dst,
                target: InvokeTarget::Method(m),
                args,
                ..
            } => {
                let ops = ir.operands_of(args);
                if m == typed && !saw_call {
                    if ops.first().copied() != Some(this_val)
                        || ops.len() != bridge_params.len() + 1
                    {
                        return false;
                    }
                    let args_ok = ops
                        .iter()
                        .skip(1)
                        .enumerate()
                        .all(|(i, v)| param_origin.get(v) == Some(&i));
                    if !args_ok {
                        return false;
                    }
                    saw_call = true;
                    call_dst = dst;
                } else if !saw_call && is_unbox_method(facts.program, m).is_some() && ops.len() == 1
                {
                    if let (Some(d), Some(&pi)) =
                        (dst, ops.first().and_then(|v| param_origin.get(v)))
                    {
                        param_origin.insert(d, pi);
                    } else {
                        return false;
                    }
                } else if saw_call
                    && super::fold::is_box_value_of(facts.program, m).is_some()
                    && ops.len() == 1
                    && ops.first().copied() == call_dst
                {
                    call_dst = dst;
                } else {
                    return false;
                }
            }
            dexrs_ir::Op::StaticGet {
                field: dexrs_ir::FieldTarget::Field(f),
                dst,
                ..
            } if saw_call => {
                let fty = s.field(f).ty;
                if s.type_desc(fty) == "Lkotlin/Unit;" || unit_tys.contains(&fty) {
                    unit_val = Some(dst);
                } else {
                    return false;
                }
            }
            _ => return false,
        }
    }
    if !saw_call {
        return false;
    }
    match blk.term {
        dexrs_ir::Terminator::Return(None) => true,
        dexrs_ir::Terminator::Return(Some(v)) => Some(v) == call_dst || Some(v) == unit_val,
        _ => false,
    }
}

fn expr_is_forward_call(
    e: &Expr,
    typed: MethodId,
    bridge_params: &[dexrs_ast::JParam],
    facts: &UnitFacts<'_>,
) -> bool {
    match &e.kind {
        ExprKind::Cast { e: inner, .. } => expr_is_forward_call(inner, typed, bridge_params, facts),
        ExprKind::Call {
            recv: None,
            target: InvokeTarget::Method(m),
            kind: InvokeKind::Static,
            args,
            ..
        } if args.len() == 1 && super::fold::is_box_value_of(facts.program, *m).is_some() => args
            .first()
            .is_some_and(|a| expr_is_forward_call(a, typed, bridge_params, facts)),
        ExprKind::Call {
            recv: Some(r),
            target: InvokeTarget::Method(m),
            args,
            ..
        } if *m == typed
            && matches!(r.kind, ExprKind::This)
            && args.len() == bridge_params.len() =>
        {
            args.iter()
                .zip(bridge_params)
                .all(|(a, p)| arg_unwraps_param(a, p.local, facts))
        }
        _ => false,
    }
}

fn arg_unwraps_param(e: &Expr, param: LocalId, facts: &UnitFacts<'_>) -> bool {
    match &e.kind {
        ExprKind::Local(l) => *l == param,
        ExprKind::Cast { e: inner, .. } => arg_unwraps_param(inner, param, facts),
        ExprKind::Call {
            recv: Some(r),
            target: InvokeTarget::Method(m),
            args,
            ..
        } if args.is_empty() && is_unbox_method(facts.program, *m).is_some() => {
            arg_unwraps_param(r, param, facts)
        }
        _ => false,
    }
}

/// Identifies `(impl_method, has_bridge)` on a lambda class `class`.
fn find_lambda_impl_method<'a>(
    class: &'a ClassAst,
    expected_arity: usize,
    facts: &UnitFacts<'_>,
) -> Option<&'a MethodAst> {
    let mut non_ctor: Vec<&MethodAst> = Vec::new();
    for m in class.methods() {
        if m.hidden.is_some() {
            continue;
        }
        if matches!(m.kind, MethodKind::Constructor | MethodKind::StaticInit) {
            continue;
        }
        if m.access.is_static() {
            return None;
        }
        non_ctor.push(m);
    }
    match non_ctor.as_slice() {
        [only] => {
            if !only.has_no_body() && only.params.len() == expected_arity {
                Some(*only)
            } else {
                None
            }
        }
        [a, b] => {
            let (bridge, typed) = if a.access.is_bridge() && !b.access.is_bridge() {
                (*a, *b)
            } else if b.access.is_bridge() && !a.access.is_bridge() {
                (*b, *a)
            } else {
                return None;
            };
            if typed.has_no_body()
                || typed.params.len() != expected_arity
                || bridge.params.len() != expected_arity
            {
                return None;
            }
            if is_forwarding_bridge(bridge, typed.id, facts) {
                Some(typed)
            } else {
                None
            }
        }
        _ => None,
    }
}

/// Describes a single-call forwarder body inside a d8 lambda's `invoke` method:
/// `invoke(p0, ..., pn)` -> `[return [Box.valueOf(]] H(args...) [)]; [return Unit.INSTANCE;]`.
struct ForwardedHelper {
    helper: MethodId,
    /// For an instance helper, which capture field supplies its receiver (or `None` for static).
    recv_field: Option<FieldId>,
    /// Ordered arguments passed to `helper`: each is either a capture field or a lambda param.
    args: Vec<ForwardArg>,
    returns_unit: bool,
}

#[derive(Clone, Copy)]
enum ForwardArg {
    Capture(FieldId),
    Param(usize),
}

fn match_forwarded_helper(
    impl_method: &MethodAst,
    capture_fields: &BTreeMap<FieldId, usize>,
    facts: &UnitFacts<'_>,
) -> Option<ForwardedHelper> {
    let mut call_expr: Option<&Expr> = None;
    let mut saw_unit_return = false;
    let mut local_defs: BTreeMap<LocalId, &Expr> = BTreeMap::new();

    for s in &impl_method.body.stmts {
        match s {
            Stmt::Comment(_) => {}
            Stmt::Declare {
                local,
                init: Some(init),
            } if call_expr.is_none() => {
                local_defs.insert(*local, init);
            }
            Stmt::Expr(e) => {
                if call_expr.is_none() {
                    call_expr = Some(e);
                } else {
                    return None;
                }
            }
            Stmt::Return(Some(e)) => {
                if call_expr.is_none() {
                    call_expr = Some(e);
                } else if is_unit_instance(e, facts) {
                    saw_unit_return = true;
                } else {
                    return None;
                }
            }
            Stmt::Return(None) => {
                call_expr?;
                saw_unit_return = true;
            }
            _ => return None,
        }
    }
    let call_expr = call_expr?;
    let call = unwrap_call_for_forward(call_expr, &local_defs, facts, 0)?;
    let ExprKind::Call {
        recv,
        target: InvokeTarget::Method(helper),
        kind,
        args,
        ..
    } = &call.kind
    else {
        return None;
    };
    if matches!(kind, InvokeKind::Super) {
        return None;
    }

    let recv_field = match recv {
        None => None,
        Some(r) => Some(extract_this_field(r, capture_fields, &local_defs, 0)?),
    };

    let mut mapped_args = Vec::with_capacity(args.len());
    let mut seen_params = BTreeSet::new();
    for a in args {
        if let Some(f) = extract_this_field(a, capture_fields, &local_defs, 0) {
            mapped_args.push(ForwardArg::Capture(f));
        } else {
            let pi = extract_lambda_param(a, &impl_method.params, &local_defs, facts, 0)?;
            if !seen_params.insert(pi) {
                return None;
            }
            mapped_args.push(ForwardArg::Param(pi));
        }
    }
    if seen_params.len() != impl_method.params.len() {
        return None;
    }
    let helper_ret_unit = facts
        .symbols()
        .get_method(*helper)
        .and_then(|s| facts.symbols().get_proto(s.proto))
        .is_some_and(|p| {
            let d = facts.symbols().type_desc(p.ret);
            d == "V" || d == "Lkotlin/Unit;"
        });

    Some(ForwardedHelper {
        helper: *helper,
        recv_field,
        args: mapped_args,
        returns_unit: saw_unit_return || helper_ret_unit,
    })
}

/// IR fallback for [`match_forwarded_helper`] when a synthetic `FunctionN.invoke(Object...)`
/// forwarder dropped to Tier 3 (`dex-rs: types`) due to `check-cast` + unbox + box around a
/// single-caller `$lambda$` helper.
fn match_forwarded_helper_ir(
    ir: &dexrs_ir::MethodIr,
    capture_fields: &BTreeMap<FieldId, usize>,
    expected_params: usize,
    facts: &UnitFacts<'_>,
) -> Option<ForwardedHelper> {
    #[derive(Clone, Copy)]
    enum ValOrigin {
        Capture(FieldId),
        Param(usize),
    }

    if ir.blocks.len() != 1 {
        return None;
    }
    let blk = ir.blocks.first()?;
    let &this_val = ir.params.first()?;
    let lambda_params = ir.params.get(1..)?;
    if lambda_params.len() != expected_params {
        return None;
    }

    let mut origins: BTreeMap<dexrs_ir::ValueId, ValOrigin> = lambda_params
        .iter()
        .enumerate()
        .map(|(i, &v)| (v, ValOrigin::Param(i)))
        .collect();
    let unit_tys: BTreeSet<TypeId> = kotlin_plan(facts)
        .map(|kp| {
            kp.program
                .runtime()
                .types(RuntimeRole::Unit)
                .into_iter()
                .collect()
        })
        .unwrap_or_default();
    let s = facts.symbols();

    let mut helper_call: Option<(
        MethodId,
        InvokeKind,
        Vec<dexrs_ir::ValueId>,
        Option<dexrs_ir::ValueId>,
    )> = None;
    let mut call_res: Option<dexrs_ir::ValueId> = None;
    let mut unit_val: Option<dexrs_ir::ValueId> = None;

    for &ii in &blk.insts {
        let inst = ir.inst(ii)?;
        match inst.op {
            dexrs_ir::Op::InstanceGet {
                obj, field, dst, ..
            } if obj == this_val
                && capture_fields.contains_key(&field)
                && helper_call.is_none() =>
            {
                origins.insert(dst, ValOrigin::Capture(field));
            }
            dexrs_ir::Op::CheckCast { obj, dst, .. } => {
                if let Some(&orig) = origins.get(&obj) {
                    origins.insert(dst, orig);
                } else if Some(obj) == call_res {
                    call_res = Some(dst);
                } else {
                    return None;
                }
            }
            dexrs_ir::Op::Invoke {
                dst,
                kind,
                target: InvokeTarget::Method(m),
                args,
                ..
            } => {
                let ops = ir.operands_of(args);
                if helper_call.is_none()
                    && ops.len() == 1
                    && is_unbox_method(facts.program, m).is_some()
                {
                    let &orig = origins.get(ops.first()?)?;
                    origins.insert(dst?, orig);
                } else if helper_call.is_some()
                    && ops.len() == 1
                    && super::fold::is_box_value_of(facts.program, m).is_some()
                    && ops.first().copied() == call_res
                {
                    call_res = dst;
                } else if helper_call.is_none() && !matches!(kind, InvokeKind::Super) {
                    helper_call = Some((m, kind, ops.to_vec(), dst));
                    call_res = dst;
                } else {
                    return None;
                }
            }
            dexrs_ir::Op::StaticGet {
                field: dexrs_ir::FieldTarget::Field(f),
                dst,
                ..
            } if helper_call.is_some() => {
                let fty = s.field(f).ty;
                if s.type_desc(fty) == "Lkotlin/Unit;" || unit_tys.contains(&fty) {
                    unit_val = Some(dst);
                } else {
                    return None;
                }
            }
            _ => return None,
        }
    }

    let (helper, kind, ops, _) = helper_call?;
    let saw_unit_return = match blk.term {
        dexrs_ir::Terminator::Return(None) => true,
        dexrs_ir::Terminator::Return(Some(v)) => {
            if Some(v) == unit_val {
                true
            } else if Some(v) == call_res {
                false
            } else {
                return None;
            }
        }
        _ => return None,
    };

    let (recv_field, arg_ops) = if kind == InvokeKind::Static {
        (None, ops.as_slice())
    } else {
        let (&r, rest) = ops.split_first()?;
        let ValOrigin::Capture(rf) = *origins.get(&r)? else {
            return None;
        };
        (Some(rf), rest)
    };

    let mut mapped_args = Vec::with_capacity(arg_ops.len());
    let mut seen_params = BTreeSet::new();
    for &a in arg_ops {
        match *origins.get(&a)? {
            ValOrigin::Capture(f) => mapped_args.push(ForwardArg::Capture(f)),
            ValOrigin::Param(pi) => {
                if !seen_params.insert(pi) {
                    return None;
                }
                mapped_args.push(ForwardArg::Param(pi));
            }
        }
    }
    if seen_params.len() != expected_params {
        return None;
    }

    let helper_ret_unit = s
        .get_method(helper)
        .and_then(|sym| s.get_proto(sym.proto))
        .is_some_and(|p| {
            let d = s.type_desc(p.ret);
            d == "V" || d == "Lkotlin/Unit;"
        });

    Some(ForwardedHelper {
        helper,
        recv_field,
        args: mapped_args,
        returns_unit: saw_unit_return || helper_ret_unit,
    })
}

fn unwrap_call_for_forward<'a>(
    e: &'a Expr,
    local_defs: &BTreeMap<LocalId, &'a Expr>,
    facts: &UnitFacts<'_>,
    depth: usize,
) -> Option<&'a Expr> {
    if depth >= 8 {
        return None;
    }
    match &e.kind {
        ExprKind::Local(l) => {
            let def = *local_defs.get(l)?;
            unwrap_call_for_forward(def, local_defs, facts, depth + 1)
        }
        ExprKind::Cast { e: inner, .. } => {
            unwrap_call_for_forward(inner, local_defs, facts, depth + 1)
        }
        ExprKind::Call {
            recv: None,
            target: InvokeTarget::Method(m),
            kind: InvokeKind::Static,
            args,
            ..
        } if args.len() == 1 && super::fold::is_box_value_of(facts.program, *m).is_some() => args
            .first()
            .and_then(|a| unwrap_call_for_forward(a, local_defs, facts, depth + 1)),
        ExprKind::Call { .. } => Some(e),
        _ => None,
    }
}

fn extract_this_field(
    e: &Expr,
    capture_fields: &BTreeMap<FieldId, usize>,
    local_defs: &BTreeMap<LocalId, &Expr>,
    depth: usize,
) -> Option<FieldId> {
    if depth >= 8 {
        return None;
    }
    match &e.kind {
        ExprKind::Local(l) => {
            let def = *local_defs.get(l)?;
            extract_this_field(def, capture_fields, local_defs, depth + 1)
        }
        ExprKind::Cast { e: inner, .. } => {
            extract_this_field(inner, capture_fields, local_defs, depth + 1)
        }
        ExprKind::Field {
            obj: Some(obj),
            field,
        } if matches!(obj.kind, ExprKind::This) && capture_fields.contains_key(field) => {
            Some(*field)
        }
        _ => None,
    }
}

fn extract_lambda_param(
    e: &Expr,
    params: &[dexrs_ast::JParam],
    local_defs: &BTreeMap<LocalId, &Expr>,
    facts: &UnitFacts<'_>,
    depth: usize,
) -> Option<usize> {
    if depth >= 8 {
        return None;
    }
    match &e.kind {
        ExprKind::Local(l) => {
            if let Some(pos) = params.iter().position(|p| p.local == *l) {
                return Some(pos);
            }
            let def = *local_defs.get(l)?;
            extract_lambda_param(def, params, local_defs, facts, depth + 1)
        }
        ExprKind::Cast { e: inner, .. } => {
            extract_lambda_param(inner, params, local_defs, facts, depth + 1)
        }
        ExprKind::Call {
            recv: Some(r),
            target: InvokeTarget::Method(m),
            args,
            ..
        } if args.is_empty() && is_unbox_method(facts.program, *m).is_some() => {
            extract_lambda_param(r, params, local_defs, facts, depth + 1)
        }
        _ => None,
    }
}

/// Checks whether helper method `helper` lives in `unit`, is not hidden, has a body, and is
/// called ONLY by `lambda_class` in the whole program.
fn is_single_caller_helper_in_unit(
    unit: &UnitAst,
    facts: &UnitFacts<'_>,
    lambda_class: ClassId,
    helper: MethodId,
) -> bool {
    let Some((owner_cls, m)) = unit.method(helper) else {
        return false;
    };
    if owner_cls.id == lambda_class
        || m.hidden.is_some()
        || m.has_no_body()
        || matches!(m.tier, dexrs_ast::Tier::Listing | dexrs_ast::Tier::Bytecode)
    {
        return false;
    }
    if !facts.all_refs_in_unit(RefKey::Method(helper)) {
        return false;
    }
    // Every xrefs call site in the program must come from a method of `lambda_class`.
    let Some(lc_def) = facts.program.get_class_by_id(lambda_class) else {
        return false;
    };
    let lc_methods: BTreeSet<MethodId> = lc_def.methods.iter().map(|d| d.id).collect();
    let sites = facts.program.xrefs_to_method(helper);
    if sites.is_empty() || !sites.iter().all(|s| lc_methods.contains(&s.method)) {
        return false;
    }
    // Also verify the helper isn't a public API method (must be synthetic, private, or
    // package-private — kotlinc 2.4.21 marks `$lambda$` helpers `static final`, i.e.,
    // package-private!).
    m.access.is_synthetic()
        || m.access.is_private()
        || (!m.access.is_public() && !m.access.is_protected())
}

/// Returns whether `desc` looks like a compiler-synthesised lambda or anonymous class name
/// (`Outer$1`, `*$$ExternalSyntheticLambda*`, `*$$Lambda*`, `*$lambda$*`).
fn has_synthetic_lambda_name(desc: &str) -> bool {
    let inner = desc.trim_start_matches('L').trim_end_matches(';');
    if inner.contains("$$ExternalSyntheticLambda")
        || inner.contains("$$Lambda")
        || inner.contains("$lambda$")
    {
        return true;
    }
    if let Some((_, tail)) = inner.rsplit_once('$') {
        if !tail.is_empty() && tail.bytes().all(|b| b.is_ascii_digit()) {
            return true;
        }
    }
    false
}

/// Attempts to fold a single-site class lambda (`Lambda` subclass, kotlinc 2.x `Object` class
/// lambda, or d8/R8 synthetic lambda class) into a `KLambda` using the pre-built
/// [`UnitSiteIndex`]. Returns `Some((owner, optional_hidden_helper))` on success.
fn try_fold_single_lambda_indexed(
    unit: &mut UnitAst,
    facts: &UnitFacts<'_>,
    cid: ClassId,
    site_index: &UnitSiteIndex,
    finals_cache: &mut BTreeMap<SiteOwner, BTreeSet<LocalId>>,
    label_cache: &mut BTreeMap<SiteOwner, u32>,
    body_snapshots: &mut BTreeMap<SiteOwner, Body>,
) -> Option<(SiteOwner, Option<MethodId>)> {
    let kp = kotlin_plan(facts)?;
    let class_ast = unit.class(cid)?;
    if class_ast.hidden.is_some() || class_ast.interfaces.len() != 1 {
        return None;
    }
    let class_ty = class_ast.ty;
    if !facts.all_refs_in_unit(RefKey::Class(class_ty)) {
        return None;
    }
    // Never fold a user-declared Kotlin class (`k = 1`, `KotlinMetadata::Class`).
    let meta = kp.program.metadata(cid);
    if matches!(
        meta.map(|m| &m.metadata),
        Some(crate::metadata::KotlinMetadata::Class(_))
    ) {
        return None;
    }
    let is_synthetic_meta = matches!(
        meta.map(|m| &m.metadata),
        Some(crate::metadata::KotlinMetadata::SyntheticClass(_))
    );

    let lambda_bases: BTreeSet<TypeId> = kp
        .program
        .runtime()
        .types(RuntimeRole::Lambda)
        .into_iter()
        .collect();
    let obj_ty = facts.program.object_type();
    let super_ty = class_ast.superclass.as_ref().and_then(JType::class_id);
    let is_kotlin_lambda_base = super_ty.is_some_and(|t| lambda_bases.contains(&t));
    let is_object_base = super_ty.is_none() || super_ty == Some(obj_ty);
    if !is_kotlin_lambda_base && !is_object_base {
        return None;
    }
    let is_d8 = kp.program.facts().d8_lambdas().contains(&cid);
    // For `Object`-extending non-`Lambda` classes without `k = 3` (`SyntheticClass`) metadata,
    // require synthetic class/capture-field flags, d8-lambda recognition, or anonymous/lambda
    // naming so real user-declared nested classes (e.g. `private class Worker : Runnable`) are
    // never folded and deleted.
    if !is_kotlin_lambda_base && !is_synthetic_meta {
        let has_synth_capture = class_ast
            .fields()
            .any(|f| !f.access.is_static() && f.access.is_synthetic());
        let desc = facts.symbols().type_desc(class_ty);
        if !class_ast.access.is_synthetic()
            && !is_d8
            && !has_synth_capture
            && !has_synthetic_lambda_name(desc)
        {
            return None;
        }
    }

    let iface_jty = class_ast.interfaces.first().cloned()?;
    let iface_ty = iface_jty.class_id()?;
    let is_func_family = function_family_arity(iface_ty, facts).is_some();
    let arity = sam_interface_arity(iface_ty, facts)?;

    // Only final/synthetic instance fields and optional `static final INSTANCE`.
    let instance_field = find_instance_field(unit, cid, facts);
    for f in class_ast.fields() {
        if f.access.is_static() {
            if instance_field != Some(f.id) {
                return None;
            }
        } else if !f.access.is_final() {
            return None;
        }
    }

    let ctor_map = parse_lambda_ctor(class_ast, is_kotlin_lambda_base, facts)?;
    if is_kotlin_lambda_base && ctor_map.super_arity != Some(arity) {
        return None;
    }

    let impl_method = find_lambda_impl_method(class_ast, arity, facts)?;
    let impl_id = impl_method.id;
    let impl_clone = impl_method.clone();

    let origin = if is_d8 {
        LambdaOrigin::D8Class {
            class: cid,
            forwarder: Some(impl_id),
        }
    } else {
        LambdaOrigin::KotlinClass(cid)
    };

    // Check if `impl_method` forwards to a single-caller helper in the same unit (using IR
    // fallback when a synthetic `FunctionN.invoke(Object...)` forwarder dropped to Tier 3).
    let impl_is_fallback = matches!(
        impl_clone.tier,
        dexrs_ast::Tier::Listing | dexrs_ast::Tier::Bytecode
    );
    let matched_helper = if impl_is_fallback {
        facts.ir(impl_id).and_then(|ir| {
            match_forwarded_helper_ir(
                &ir,
                &ctor_map.field_to_param,
                impl_clone.params.len(),
                facts,
            )
        })
    } else {
        match_forwarded_helper(&impl_clone, &ctor_map.field_to_param, facts)
    };
    let helper_plan: Option<(MethodAst, ForwardedHelper)> = matched_helper.and_then(|fh| {
        if is_single_caller_helper_in_unit(unit, facts, cid, fh.helper) {
            let (_, hm) = unit.method(fh.helper)?;
            Some((hm.clone(), fh))
        } else {
            None
        }
    });
    if impl_is_fallback && helper_plan.is_none() {
        return None;
    }
    let helper_to_hide = helper_plan.as_ref().map(|(h, _)| h.id);

    // Consult the pre-built `UnitSiteIndex` instead of rescanning `unit` per candidate.
    let entry = site_index.get(cid)?;
    if instance_field.is_some() && entry.instance_reads > 1 {
        if let Some(c) = unit.class_mut(cid) {
            c.kotlin_log.push((
                "class lambda",
                KLog::Refused("INSTANCE read at multiple sites".into()),
            ));
        }
        return None;
    }
    if entry.sites != 1 || entry.other_refs || entry.depth_exceeded {
        return None;
    }
    let owner = entry.first_owner?;

    // Save a pre-pass snapshot of `owner`'s body before its first mutation in this pass.
    if let std::collections::btree_map::Entry::Vacant(slot) = body_snapshots.entry(owner) {
        if let Some(b) = owner_body_mut(unit, owner) {
            slot.insert(b.clone());
        }
    }

    let sam_ctor = (!is_func_family).then_some(iface_ty);
    let build_ctx = LambdaBuildCtx {
        field_to_param: &ctor_map.field_to_param,
        iface_jty: &iface_jty,
        is_func_family,
        sam_ctor,
        origin,
        facts,
    };

    let folded = fold_at_indexed_owner(
        unit,
        cid,
        class_ty,
        instance_field,
        owner,
        |enclosing_body, captures| {
            if captures.len() != ctor_map.param_count {
                return None;
            }
            let finals = finals_cache
                .entry(owner)
                .or_insert_with(|| final_locals(enclosing_body));
            if !captures.iter().all(|c| is_safe_capture(c, finals)) {
                return None;
            }
            let label_shift = *label_cache
                .entry(owner)
                .or_insert_with(|| next_label(&enclosing_body.stmts));
            let (kl, new_max_label) = if let Some((ref helper_ast, ref fh)) = helper_plan {
                let kl = build_klambda_from_helper(
                    enclosing_body,
                    helper_ast,
                    fh,
                    captures,
                    label_shift,
                    &build_ctx,
                )?;
                let added = next_label(&helper_ast.body.stmts);
                (kl, label_shift.saturating_add(added))
            } else {
                let kl = build_klambda_from_impl(
                    enclosing_body,
                    &impl_clone,
                    captures,
                    label_shift,
                    &build_ctx,
                )?;
                let added = next_label(&impl_clone.body.stmts);
                (kl, label_shift.saturating_add(added))
            };
            label_cache.insert(owner, new_max_label);
            Some(Expr::synth(
                ExprKind::KLambda(Box::new(kl)),
                iface_jty.clone(),
            ))
        },
    );

    if !folded {
        return None;
    }

    let reason = match owner {
        SiteOwner::Method { method_id, .. } => HiddenReason::absorbed(
            HideKind::Kotlin(KotlinHide::LambdaClass),
            MemberKey::Method(method_id),
        ),
        SiteOwner::PropGet { .. } | SiteOwner::PropSet { .. } => {
            HiddenReason::new(HideKind::Kotlin(KotlinHide::LambdaClass))
        }
    };
    if !hide::hide(unit, MemberKey::Class(cid), reason) {
        if let Some(saved) = body_snapshots.remove(&owner) {
            if let Some(b) = owner_body_mut(unit, owner) {
                *b = saved;
            }
        }
        return None;
    }
    if let Some(hid) = helper_to_hide {
        let h_reason = HiddenReason::new(HideKind::Kotlin(KotlinHide::LambdaClass));
        let _ = hide::hide(unit, MemberKey::Method(hid), h_reason);
    }
    Some((owner, helper_to_hide))
}

struct LambdaBuildCtx<'a, 'p> {
    field_to_param: &'a BTreeMap<FieldId, usize>,
    iface_jty: &'a JType,
    is_func_family: bool,
    sam_ctor: Option<TypeId>,
    origin: LambdaOrigin,
    facts: &'a UnitFacts<'p>,
}

/// Builds a [`KLambda`] by inlining a single-caller `helper` method into `enclosing_body`.
fn build_klambda_from_helper(
    enclosing_body: &mut Body,
    helper: &MethodAst,
    fh: &ForwardedHelper,
    captures: &[Expr],
    label_shift: u32,
    ctx: &LambdaBuildCtx<'_, '_>,
) -> Option<KLambda> {
    if fh.args.len() != helper.params.len() {
        return None;
    }
    let this_expr = match fh.recv_field {
        Some(f) => {
            let &ci = ctx.field_to_param.get(&f)?;
            Some(captures.get(ci)?.clone())
        }
        None => None,
    };

    let mut skip_locals = BTreeSet::new();
    let mut local_exprs = BTreeMap::new();
    let mut param_order: Vec<(usize, LocalId)> = Vec::new();

    for (arg, hparam) in fh.args.iter().zip(&helper.params) {
        match *arg {
            ForwardArg::Capture(f) => {
                let &ci = ctx.field_to_param.get(&f)?;
                let cap = captures.get(ci)?.clone();
                skip_locals.insert(hparam.local);
                local_exprs.insert(hparam.local, cap);
            }
            ForwardArg::Param(pi) => {
                param_order.push((pi, hparam.local));
            }
        }
    }
    param_order.sort_by_key(|&(pi, _)| pi);

    let local_map = copy_locals_into(helper, enclosing_body, &skip_locals)?;
    let subst = InlineSubst {
        locals: local_map.clone(),
        local_exprs,
        field_exprs: BTreeMap::new(),
        this_expr,
        label_shift,
        _marker: std::marker::PhantomData,
    };
    let mut stmts = helper.body.stmts.clone();
    apply_subst_stmts(&mut stmts, &subst, 0);

    let non_null_checked = collect_entry_null_checked_locals(&stmts, ctx.facts);
    let typed = needs_explicit_param_types(ctx.iface_jty, ctx.is_func_family);
    let mut kparams = Vec::with_capacity(param_order.len());
    for (_, old_local) in &param_order {
        let &new_local = local_map.get(old_local)?;
        ensure_param_kotlin_type(
            enclosing_body,
            new_local,
            non_null_checked.contains(&new_local),
        );
        kparams.push(LambdaParam {
            local: new_local,
            typed,
            it: false,
        });
    }
    maybe_set_implicit_it(enclosing_body, &mut kparams, ctx.facts);

    let body = stmts_to_kblock(stmts, ctx.facts, fh.returns_unit, ctx.is_func_family);
    Some(KLambda {
        params: kparams,
        body,
        suspend: false,
        composable: false,
        receiver: None,
        sam_ctor: ctx.sam_ctor,
        origin: ctx.origin.clone(),
    })
}

/// Builds a [`KLambda`] by inlining `impl_method`'s own body into `enclosing_body`.
fn build_klambda_from_impl(
    enclosing_body: &mut Body,
    impl_method: &MethodAst,
    captures: &[Expr],
    label_shift: u32,
    ctx: &LambdaBuildCtx<'_, '_>,
) -> Option<KLambda> {
    // Check that `impl_method` does not reference `this`/`super` outside capture field reads
    // BEFORE substituting `this.<capture_field>` -> `captures[i]` (since a capture expression
    // may itself be the enclosing class's `ExprKind::This`!).
    if stmts_mention_non_capture_this(&impl_method.body.stmts, ctx.field_to_param, 0) {
        return None;
    }

    let mut field_exprs = BTreeMap::new();
    for (&field, &ci) in ctx.field_to_param {
        field_exprs.insert(field, captures.get(ci)?.clone());
    }
    let skip_locals = BTreeSet::new();
    let local_map = copy_locals_into(impl_method, enclosing_body, &skip_locals)?;
    let subst = InlineSubst {
        locals: local_map.clone(),
        local_exprs: BTreeMap::new(),
        field_exprs,
        this_expr: None,
        label_shift,
        _marker: std::marker::PhantomData,
    };
    let mut stmts = impl_method.body.stmts.clone();
    apply_subst_stmts(&mut stmts, &subst, 0);

    let non_null_checked = collect_entry_null_checked_locals(&stmts, ctx.facts);
    let typed = needs_explicit_param_types(ctx.iface_jty, ctx.is_func_family);
    let mut kparams = Vec::with_capacity(impl_method.params.len());
    for p in &impl_method.params {
        let &new_local = local_map.get(&p.local)?;
        ensure_param_kotlin_type(
            enclosing_body,
            new_local,
            non_null_checked.contains(&new_local),
        );
        kparams.push(LambdaParam {
            local: new_local,
            typed,
            it: false,
        });
    }

    // Unwrap leading `T p' = (T) p;` or `int p' = ((Number) p).intValue();` on Object-typed
    // `FunctionN.invoke(Object...)` parameters.
    unwrap_object_param_casts(
        enclosing_body,
        &mut kparams,
        &mut stmts,
        &non_null_checked,
        ctx.facts,
    );
    maybe_set_implicit_it(enclosing_body, &mut kparams, ctx.facts);

    let returns_unit = is_unit_returning_method(impl_method, &stmts, ctx.facts);
    let body = stmts_to_kblock(stmts, ctx.facts, returns_unit, ctx.is_func_family);
    Some(KLambda {
        params: kparams,
        body,
        suspend: false,
        composable: false,
        receiver: None,
        sam_ctor: ctx.sam_ctor,
        origin: ctx.origin.clone(),
    })
}

fn is_unit_returning_method(m: &MethodAst, stmts: &[Stmt], facts: &UnitFacts<'_>) -> bool {
    if m.ret.is_void() {
        return true;
    }
    if let JType::Class { ty, .. } = m.ret {
        if facts.symbols().type_desc(ty) == "Lkotlin/Unit;" {
            return true;
        }
        if let Some(kp) = kotlin_plan(facts) {
            if kp.program.runtime().types(RuntimeRole::Unit).contains(&ty) {
                return true;
            }
        }
    }
    // Check if every return in `stmts` returns `Unit.INSTANCE`.
    let mut saw_ret = false;
    let all_unit = check_all_returns_unit(stmts, facts, &mut saw_ret, 0);
    saw_ret && all_unit
}

fn check_all_returns_unit(
    stmts: &[Stmt],
    facts: &UnitFacts<'_>,
    saw_ret: &mut bool,
    depth: usize,
) -> bool {
    if depth >= MAX_DEPTH {
        return false;
    }
    for s in stmts {
        match s {
            Stmt::Return(None) => {
                *saw_ret = true;
            }
            Stmt::Return(Some(e)) => {
                *saw_ret = true;
                if !is_unit_instance(e, facts) {
                    return false;
                }
            }
            _ => {
                for list in s.child_lists() {
                    if !check_all_returns_unit(list, facts, saw_ret, depth + 1) {
                        return false;
                    }
                }
            }
        }
    }
    true
}

fn stmts_mention_non_capture_this(
    stmts: &[Stmt],
    capture_fields: &BTreeMap<FieldId, usize>,
    depth: usize,
) -> bool {
    if depth >= MAX_DEPTH {
        return true;
    }
    for s in stmts {
        let mut hit = false;
        s.for_each_expr(|e| {
            if !hit && expr_mentions_non_capture_this(e, capture_fields, depth + 1) {
                hit = true;
            }
        });
        if hit {
            return true;
        }
        for list in s.child_lists() {
            if stmts_mention_non_capture_this(list, capture_fields, depth + 1) {
                return true;
            }
        }
    }
    false
}

fn expr_mentions_non_capture_this(
    e: &Expr,
    capture_fields: &BTreeMap<FieldId, usize>,
    depth: usize,
) -> bool {
    if depth >= MAX_DEPTH {
        return true;
    }
    if let ExprKind::Field {
        obj: Some(obj),
        field,
    } = &e.kind
    {
        if matches!(obj.kind, ExprKind::This) && capture_fields.contains_key(field) {
            return false;
        }
    }
    if matches!(e.kind, ExprKind::This | ExprKind::Super) {
        return true;
    }
    let mut hit = false;
    e.for_each_child(|c| {
        if !hit && expr_mentions_non_capture_this(c, capture_fields, depth + 1) {
            hit = true;
        }
    });
    if hit {
        return true;
    }
    e.for_each_block(|b| {
        if !hit
            && (stmts_mention_non_capture_this(&b.stmts, capture_fields, depth + 1)
                || b.value
                    .as_deref()
                    .is_some_and(|v| expr_mentions_non_capture_this(v, capture_fields, depth + 1)))
        {
            hit = true;
        }
    });
    hit
}

fn needs_explicit_param_types(iface_jty: &JType, is_func_family: bool) -> bool {
    if !is_func_family {
        return false;
    }
    // If `FunctionN` has no concrete type arguments (raw/wildcard), print parameter types
    // explicitly so kotlinc can infer the lambda type.
    match iface_jty {
        JType::Class { args, .. } => {
            args.is_empty() || args.iter().any(|a| matches!(a, JTypeArg::Any))
        }
        _ => true,
    }
}

/// Collects locals verified non-null at method/lambda entry by a `checkNotNullParameter`,
/// `checkParameterIsNotNull`, or `checkNotNull` call before any other side effect.
fn collect_entry_null_checked_locals(stmts: &[Stmt], facts: &UnitFacts<'_>) -> BTreeSet<LocalId> {
    let mut out = BTreeSet::new();
    let Some(kp) = kotlin_plan(facts) else {
        return out;
    };
    let rt = kp.program.runtime();
    let mut null_checks: BTreeSet<MethodId> = BTreeSet::new();
    for role in [
        RuntimeRole::CheckNotNullParameter,
        RuntimeRole::CheckParameterIsNotNull,
        RuntimeRole::CheckNotNull,
    ] {
        null_checks.extend(rt.methods(role));
    }
    for s in stmts {
        match s {
            Stmt::Comment(_) => {}
            Stmt::Declare {
                init: Some(init), ..
            } if matches!(init.kind, ExprKind::Cast { .. } | ExprKind::Call { .. }) => {}
            Stmt::Expr(e) => {
                if let ExprKind::Call {
                    target: InvokeTarget::Method(m),
                    args,
                    ..
                } = &e.kind
                {
                    if null_checks.contains(m) {
                        if let Some(first) = args.first() {
                            if let ExprKind::Local(l) = first.kind {
                                out.insert(l);
                            }
                        }
                        continue;
                    }
                }
                break;
            }
            _ => break,
        }
    }
    out
}

/// Ensures a lambda parameter's `LocalDecl` has a sensible `KLocal` when printed with a type.
/// Reference parameters default to nullable unless proven non-null (metadata or entry null check)
/// so `kotlinc` never injects a spurious `checkNotNullParameter` (`docs/KOTLIN.md` §5.3).
fn ensure_param_kotlin_type(body: &mut Body, local: LocalId, is_checked_non_null: bool) {
    let Some(decl) = body.local_mut(local) else {
        return;
    };
    if decl.kotlin.is_some() {
        return;
    }
    let kt = if decl.ty.is_primitive() || is_checked_non_null {
        KType::not_null(decl.ty.clone())
    } else {
        KType::nullable(decl.ty.clone())
    };
    decl.kotlin = Some(KLocal {
        null: kt.null(),
        ty: kt,
        explicit_type: false,
    });
}

/// Unwraps leading `T x = (T) p;` or `int x = ((Number) p).intValue();` on `Object`-typed
/// lambda parameters when `p` is otherwise unused in the rest of `stmts`.
fn unwrap_object_param_casts(
    body: &mut Body,
    kparams: &mut [LambdaParam],
    stmts: &mut Vec<Stmt>,
    non_null_checked: &BTreeSet<LocalId>,
    facts: &UnitFacts<'_>,
) {
    let obj_ty = facts.program.object_type();
    let mut consumed_prefix = 0usize;
    let mut handled_params = BTreeSet::new();

    for stmt in stmts.iter() {
        let Stmt::Declare {
            local: dst,
            init: Some(init),
        } = stmt
        else {
            break;
        };
        let Some((src_param_idx, new_ty)) = match_param_unwrap(init, kparams, body, obj_ty, facts)
        else {
            break;
        };
        if !handled_params.insert(src_param_idx) {
            break;
        }
        let Some(p) = kparams.get(src_param_idx) else {
            break;
        };
        let old_local = p.local;
        // Verify `old_local` is not used anywhere after this declaration.
        if stmts_use_local(
            stmts.get(consumed_prefix + 1..).unwrap_or(&[]),
            old_local,
            0,
        ) {
            break;
        }
        // Promote `dst` to become the lambda parameter directly (`LocalRole::Var`, as required
        // by `verify_kotlin` for lambda parameters)! Default reference types to nullable unless
        // an entry null-check proves non-nullability.
        if let Some(d) = body.local_mut(*dst) {
            d.role = LocalRole::Var;
            d.ty = new_ty.clone();
            let kt = if new_ty.is_primitive() || non_null_checked.contains(dst) {
                KType::not_null(new_ty)
            } else {
                KType::nullable(new_ty)
            };
            d.kotlin = Some(KLocal {
                null: kt.null(),
                ty: kt,
                explicit_type: false,
            });
        }
        if let Some(slot) = kparams.get_mut(src_param_idx) {
            slot.local = *dst;
        }
        consumed_prefix += 1;
    }
    if consumed_prefix > 0 {
        stmts.drain(..consumed_prefix);
    }
}

fn match_param_unwrap(
    init: &Expr,
    kparams: &[LambdaParam],
    body: &Body,
    obj_ty: TypeId,
    facts: &UnitFacts<'_>,
) -> Option<(usize, JType)> {
    // Pattern 1: `(T) p`
    if let ExprKind::Cast { ty, e } = &init.kind {
        if let ExprKind::Local(l) = e.kind {
            if let Some(idx) = kparams.iter().position(|p| p.local == l) {
                if body
                    .local(l)
                    .is_some_and(|d| d.ty.class_id() == Some(obj_ty))
                {
                    return Some((idx, ty.clone()));
                }
            }
        }
    }
    // Pattern 2: `((Number) p).intValue()` / `((Integer) p).intValue()`
    if let ExprKind::Call {
        recv: Some(r),
        target: InvokeTarget::Method(m),
        args,
        ..
    } = &init.kind
    {
        if args.is_empty() {
            if let Some(prim) = is_unbox_method(facts.program, *m) {
                let inner_local = match &r.kind {
                    ExprKind::Local(l) => Some(*l),
                    ExprKind::Cast { e: inner, .. } => match inner.kind {
                        ExprKind::Local(l) => Some(l),
                        _ => None,
                    },
                    _ => None,
                }?;
                if let Some(idx) = kparams.iter().position(|p| p.local == inner_local) {
                    if body
                        .local(inner_local)
                        .is_some_and(|d| d.ty.class_id() == Some(obj_ty))
                    {
                        return Some((idx, JType::Prim(prim)));
                    }
                }
            }
        }
    }
    None
}

fn stmts_use_local(stmts: &[Stmt], target: LocalId, depth: usize) -> bool {
    if depth >= MAX_DEPTH {
        return true;
    }
    for s in stmts {
        let mut hit = false;
        s.for_each_expr(|e| {
            if !hit && expr_uses_local(e, target, depth + 1) {
                hit = true;
            }
        });
        if hit {
            return true;
        }
        for list in s.child_lists() {
            if stmts_use_local(list, target, depth + 1) {
                return true;
            }
        }
    }
    false
}

fn expr_uses_local(e: &Expr, target: LocalId, depth: usize) -> bool {
    if depth >= MAX_DEPTH {
        return true;
    }
    if matches!(e.kind, ExprKind::Local(l) if l == target) {
        return true;
    }
    let mut hit = false;
    e.for_each_child(|c| {
        if !hit && expr_uses_local(c, target, depth + 1) {
            hit = true;
        }
    });
    if hit {
        return true;
    }
    e.for_each_block(|b| {
        if !hit
            && (stmts_use_local(&b.stmts, target, depth + 1)
                || b.value
                    .as_deref()
                    .is_some_and(|v| expr_uses_local(v, target, depth + 1)))
        {
            hit = true;
        }
    });
    hit
}

/// Sets `it = true` on a single-parameter untyped lambda when the parameter has no non-`it`
/// name from §2.4 (`docs/KOTLIN.md` §4.3).
pub(crate) fn maybe_set_implicit_it(
    body: &Body,
    params: &mut [LambdaParam],
    facts: &UnitFacts<'_>,
) {
    let [p] = params else {
        return;
    };
    if p.typed {
        return;
    }
    let Some(decl) = body.local(p.local) else {
        return;
    };
    let use_it = match &decl.name_hint {
        None => true,
        Some(NameHint::Dex(sid)) => facts
            .symbols()
            .get_string(*sid)
            .is_none_or(|s| s == "it" || s == "<anonymous>" || s.starts_with("p0")),
        Some(hint) => hint
            .text()
            .is_none_or(|s| s == "it" || s == "<anonymous>" || s.starts_with("p0")),
    };
    if use_it {
        p.it = true;
    }
}

/// Attempts to fold an R8 horizontally merged lambda group `cid` (`switch (this.classId)`).
fn try_fold_r8_lambda_group(
    unit: &mut UnitAst,
    facts: &UnitFacts<'_>,
    cid: ClassId,
    fuel: &mut Fuel,
) -> bool {
    let Some(kp) = kotlin_plan(facts) else {
        return false;
    };
    let Some(class_ast) = unit.class(cid) else {
        return false;
    };
    if class_ast.hidden.is_some()
        || !kp.program.facts().d8_lambdas().contains(&cid)
        || class_ast.interfaces.len() != 1
    {
        return false;
    }
    let class_ty = class_ast.ty;
    if !facts.all_refs_in_unit(RefKey::Class(class_ty)) {
        return false;
    }
    let Some(iface_jty) = class_ast.interfaces.first().cloned() else {
        return false;
    };
    let Some(iface_ty) = iface_jty.class_id() else {
        return false;
    };
    let is_func_family = function_family_arity(iface_ty, facts).is_some();
    let Some(arity) = sam_interface_arity(iface_ty, facts) else {
        return false;
    };

    let Some(ctor_map) = parse_lambda_ctor(class_ast, false, facts) else {
        return false;
    };
    let Some(impl_method) = find_lambda_impl_method(class_ast, arity, facts) else {
        return false;
    };
    let impl_id = impl_method.id;

    // Locate the top-level `switch (this.id_field)` inside `impl_method`.
    let Some((id_field, cases, default_idx)) =
        extract_group_switch(impl_method, &ctor_map.field_to_param)
    else {
        return false;
    };
    let Some(&id_param) = ctor_map.field_to_param.get(&id_field) else {
        return false;
    };
    let id_prim = class_ast
        .fields()
        .find(|f| f.id == id_field)
        .and_then(|f| match f.ty {
            JType::Prim(p @ (Prim::Int | Prim::Byte | Prim::Short | Prim::Char)) => Some(p),
            _ => None,
        });
    let Some(id_prim) = id_prim else {
        return false;
    };

    // Verify every `new G(args...)` site in `unit` passes a constant `k` matching a case and
    // has safe captures, and no other references to `G` exist (including non-method initialisers,
    // defaults, property accessors, and nested `KBlock`s).
    let mut site_count = 0usize;
    let mut methods_with_sites: Vec<(usize, usize)> = Vec::new();
    let mut all_valid = true;
    let empty_finals = BTreeSet::new();
    let symbols = facts.symbols();
    for (ci, c) in unit.classes.iter().enumerate() {
        if c.id == cid || c.hidden.is_some() {
            continue;
        }
        // Non-method initialisers/defaults/property accessors must not reference `class_ty`.
        let mut non_method = GroupSiteCheck {
            class_ty,
            symbols,
            param_count: ctor_map.param_count,
            id_param,
            id_prim,
            cases: &cases,
            default_idx,
            finals: &empty_finals,
            allow_sites: false,
            sites: 0,
            bad: false,
        };
        if let Some(sup) = &c.superclass {
            if ty_mentions(sup, class_ty) {
                non_method.bad = true;
            }
        }
        for t in c.interfaces.iter().chain(c.permits.iter()) {
            if ty_mentions(t, class_ty) {
                non_method.bad = true;
            }
        }
        for ec in &c.enum_constants {
            for a in &ec.args {
                non_method.visit_expr(a, 0);
            }
        }
        for (_, ec) in &c.named_enum_constants {
            for a in &ec.args {
                non_method.visit_expr(a, 0);
            }
        }
        for member in &c.members {
            if let MemberAst::Field(f) = member {
                if f.hidden.is_none() {
                    if ty_mentions(&f.ty, class_ty) {
                        non_method.bad = true;
                    }
                    if let Some(init) = &f.init {
                        non_method.visit_expr(init, 0);
                    }
                }
            }
        }
        if let Some(kd) = &c.kotlin {
            if let Some(p) = &kd.primary {
                for param in &p.params {
                    if let Some(d) = &param.default {
                        non_method.visit_expr(d, 0);
                    }
                }
                if let Some(del) = &p.delegation {
                    for e in del {
                        non_method.visit_expr(e, 0);
                    }
                }
            }
            for prop in &kd.properties {
                if ty_mentions(&prop.ty.ty, class_ty) {
                    non_method.bad = true;
                }
                if let Some(e) = &prop.init {
                    non_method.visit_expr(e, 0);
                }
                if let Some(e) = &prop.delegate {
                    non_method.visit_expr(e, 0);
                }
                if let Some(b) = &prop.get_body {
                    non_method.visit_stmts(&b.stmts, 0);
                }
                if let Some(b) = &prop.set_body {
                    non_method.visit_stmts(&b.stmts, 0);
                }
            }
            for init in &kd.init_order {
                if let KInit::Block(stmts) = init {
                    non_method.visit_stmts(stmts, 0);
                }
            }
        }
        if non_method.bad || non_method.sites > 0 {
            all_valid = false;
            break;
        }

        for (mi, member) in c.members.iter().enumerate() {
            let MemberAst::Method(m) = member else {
                continue;
            };
            if m.hidden.is_some() {
                continue;
            }
            if let Some(km) = &m.kotlin {
                let mut def_scan = GroupSiteCheck {
                    class_ty,
                    symbols,
                    param_count: ctor_map.param_count,
                    id_param,
                    id_prim,
                    cases: &cases,
                    default_idx,
                    finals: &empty_finals,
                    allow_sites: false,
                    sites: 0,
                    bad: false,
                };
                for p in &km.params {
                    if let Some(d) = &p.default {
                        def_scan.visit_expr(d, 0);
                    }
                }
                if def_scan.bad || def_scan.sites > 0 {
                    all_valid = false;
                    break;
                }
            }
            let finals = final_locals(&m.body);
            let mut scan = GroupSiteCheck {
                class_ty,
                symbols,
                param_count: ctor_map.param_count,
                id_param,
                id_prim,
                cases: &cases,
                default_idx,
                finals: &finals,
                allow_sites: true,
                sites: 0,
                bad: false,
            };
            scan.visit_stmts(&m.body.stmts, 0);
            if scan.bad {
                all_valid = false;
                break;
            }
            if scan.sites > 0 {
                site_count = site_count.saturating_add(scan.sites);
                methods_with_sites.push((ci, mi));
            }
        }
        if !all_valid {
            break;
        }
    }
    if !all_valid || site_count == 0 {
        return false;
    }

    // Reserve fuel up front before mutating any method body so fuel exhaustion never leaves
    // partial mutations across methods.
    let fuel_needed = u64::try_from(methods_with_sites.len()).unwrap_or(u64::MAX);
    if fuel.consume(fuel_needed).is_err() {
        return false;
    }

    let impl_clone = impl_method.clone();
    let sam_ctor = (!is_func_family).then_some(iface_ty);
    let origin = LambdaOrigin::D8Class {
        class: cid,
        forwarder: Some(impl_id),
    };
    let build_ctx = LambdaBuildCtx {
        field_to_param: &ctor_map.field_to_param,
        iface_jty: &iface_jty,
        is_func_family,
        sam_ctor,
        origin,
        facts,
    };
    let mut replaced = 0usize;
    let mut snapshots: Vec<(usize, usize, Body)> = Vec::with_capacity(methods_with_sites.len());

    for &(ci, mi) in &methods_with_sites {
        let Some(MemberAst::Method(m)) =
            unit.classes.get_mut(ci).and_then(|c| c.members.get_mut(mi))
        else {
            continue;
        };
        snapshots.push((ci, mi, m.body.clone()));
        let before = replaced;
        let mut label_shift = next_label(&m.body.stmts);
        let mut stmts = std::mem::take(&mut m.body.stmts);
        let mut replacer = GroupReplacer {
            body: &mut m.body,
            class_ty,
            id_param,
            impl_method: &impl_clone,
            cases: &cases,
            default_idx,
            ctx: &build_ctx,
            label_shift: &mut label_shift,
            replaced: &mut replaced,
        };
        replacer.stmts(&mut stmts, 0);
        m.body.stmts = stmts;
        if replaced > before {
            for decl in &mut m.body.locals {
                if decl.ty.class_id() == Some(class_ty) {
                    decl.ty = iface_jty.clone();
                    if let Some(kl) = &mut decl.kotlin {
                        if kl.ty.ty.class_id() == Some(class_ty) {
                            kl.ty.ty = iface_jty.clone();
                        }
                    }
                }
            }
        }
    }

    let rollback = |unit: &mut UnitAst, snaps: Vec<(usize, usize, Body)>| {
        for (ci, mi, saved) in snaps {
            if let Some(MemberAst::Method(m)) =
                unit.classes.get_mut(ci).and_then(|c| c.members.get_mut(mi))
            {
                m.body = saved;
            }
        }
    };

    if replaced != site_count {
        rollback(unit, snapshots);
        return false;
    }
    let refs = printed_refs_without(unit, facts.symbols(), MemberKey::Class(cid));
    if refs.truncated || refs.refers_to(unit, MemberKey::Class(cid)) {
        rollback(unit, snapshots);
        return false;
    }
    if !hide::hide(
        unit,
        MemberKey::Class(cid),
        HiddenReason::new(HideKind::Kotlin(KotlinHide::LambdaClass)),
    ) {
        rollback(unit, snapshots);
        return false;
    }
    if let Some(c) = unit.class_mut(cid) {
        c.kotlin_log.push(("class lambda", KLog::Rewrite));
    }
    true
}

struct GroupCase {
    labels: Vec<i64>,
    stmts: Vec<Stmt>,
}

/// Returns whether a switch case body terminates cleanly (`Return`, `Throw`, or unlabeled
/// `Break`) so control cannot fall through into the following case.
fn case_terminates(body: &[Stmt]) -> bool {
    let last_real = body.iter().rev().find(|s| !matches!(s, Stmt::Comment(_)));
    matches!(
        last_real,
        Some(Stmt::Return(_) | Stmt::Throw(_) | Stmt::Break(None))
    )
}

fn extract_group_switch(
    m: &MethodAst,
    field_to_param: &BTreeMap<FieldId, usize>,
) -> Option<(FieldId, Vec<GroupCase>, Option<usize>)> {
    let mut sw: Option<&Stmt> = None;
    for s in &m.body.stmts {
        match s {
            Stmt::Comment(_) => {}
            Stmt::Switch { .. } if sw.is_none() => sw = Some(s),
            _ => return None,
        }
    }
    let Stmt::Switch { subject, cases } = sw? else {
        return None;
    };
    let ExprKind::Field {
        obj: Some(obj),
        field,
    } = &subject.kind
    else {
        return None;
    };
    if !matches!(obj.kind, ExprKind::This) || !field_to_param.contains_key(field) {
        return None;
    }
    let mut out = Vec::with_capacity(cases.len());
    let mut default_idx = None;
    let last_idx = cases.len().saturating_sub(1);
    for (i, group) in cases.iter().enumerate() {
        let mut labels = Vec::new();
        for lbl in &group.labels {
            match lbl {
                CaseLabel::Lit(dexrs_ast::Literal::Int(n)) => labels.push(i64::from(*n)),
                CaseLabel::Lit(dexrs_ast::Literal::Byte(n)) => labels.push(i64::from(*n)),
                CaseLabel::Lit(dexrs_ast::Literal::Short(n)) => labels.push(i64::from(*n)),
                CaseLabel::Lit(dexrs_ast::Literal::Char(c)) => labels.push(i64::from(*c)),
                _ => return None,
            }
        }
        if group.is_default {
            default_idx = Some(i);
        }
        // Reject switch fallthrough: every non-last case must terminate (`Return`/`Throw`/`Break`).
        if i < last_idx && !case_terminates(&group.body) {
            return None;
        }
        // Strip trailing `break;` if the switch case falls out of the switch (void SAM).
        let mut body = group.body.clone();
        if matches!(body.last(), Some(Stmt::Break(None))) {
            body.pop();
        }
        out.push(GroupCase {
            labels,
            stmts: body,
        });
    }
    Some((*field, out, default_idx))
}

fn fits_prim(v: i64, p: Prim) -> bool {
    match p {
        Prim::Byte => i8::try_from(v).is_ok(),
        Prim::Short => i16::try_from(v).is_ok(),
        Prim::Char => u16::try_from(v).is_ok(),
        Prim::Int => i32::try_from(v).is_ok(),
        _ => false,
    }
}

struct GroupSiteCheck<'a> {
    class_ty: TypeId,
    symbols: &'a dexrs_model::Symbols,
    param_count: usize,
    id_param: usize,
    id_prim: Prim,
    cases: &'a [GroupCase],
    default_idx: Option<usize>,
    finals: &'a BTreeSet<LocalId>,
    allow_sites: bool,
    sites: usize,
    bad: bool,
}

impl GroupSiteCheck<'_> {
    fn visit_stmts(&mut self, stmts: &[Stmt], depth: usize) {
        if depth >= MAX_DEPTH {
            self.bad = true;
            return;
        }
        for s in stmts {
            s.for_each_expr(|e| self.visit_expr(e, depth + 1));
            for list in s.child_lists() {
                self.visit_stmts(list, depth + 1);
            }
        }
    }

    fn visit_block(&mut self, b: &KBlock, depth: usize) {
        if depth >= MAX_DEPTH {
            self.bad = true;
            return;
        }
        self.visit_stmts(&b.stmts, depth + 1);
        if let Some(v) = &b.value {
            self.visit_expr(v, depth + 1);
        }
    }

    fn visit_expr(&mut self, e: &Expr, depth: usize) {
        if depth >= MAX_DEPTH {
            self.bad = true;
            return;
        }
        if let ExprKind::New {
            ty,
            outer: None,
            args,
            body: None,
            ..
        } = &e.kind
        {
            if ty.class_id() == Some(self.class_ty) {
                if !self.allow_sites || args.len() != self.param_count {
                    self.bad = true;
                    return;
                }
                let ok_k = args
                    .get(self.id_param)
                    .and_then(const_i64)
                    .filter(|&k| fits_prim(k, self.id_prim))
                    .and_then(|k| {
                        self.cases
                            .iter()
                            .position(|c| c.labels.contains(&k))
                            .or(self.default_idx)
                    })
                    .is_some();
                let ok_caps = args
                    .iter()
                    .enumerate()
                    .all(|(i, a)| i == self.id_param || is_safe_capture(a, self.finals));
                if !ok_k || !ok_caps {
                    self.bad = true;
                    return;
                }
                self.sites = self.sites.saturating_add(1);
                for a in args {
                    self.visit_expr(a, depth + 1);
                }
                return;
            }
        }
        match &e.kind {
            ExprKind::Cast { ty, .. }
            | ExprKind::InstanceOf { ty, .. }
            | ExprKind::ClassLit(ty)
            | ExprKind::New { ty, .. }
            | ExprKind::NewArray { ty, .. } => {
                if ty_mentions(ty, self.class_ty) {
                    self.bad = true;
                }
            }
            ExprKind::SafeCast { ty, .. } => {
                if ty_mentions(&ty.ty, self.class_ty) {
                    self.bad = true;
                }
            }
            ExprKind::ObjectRef(t) if *t == self.class_ty => {
                self.bad = true;
            }
            ExprKind::Call {
                target: InvokeTarget::Method(m),
                ..
            } => {
                if self
                    .symbols
                    .get_method(*m)
                    .is_some_and(|s| s.class == self.class_ty)
                {
                    self.bad = true;
                }
            }
            ExprKind::KCall(k) => {
                if self
                    .symbols
                    .get_method(k.target)
                    .is_some_and(|s| s.class == self.class_ty)
                {
                    self.bad = true;
                }
            }
            ExprKind::Field { field, .. }
                if self
                    .symbols
                    .get_field(*field)
                    .is_some_and(|s| s.class == self.class_ty) =>
            {
                self.bad = true;
            }
            _ => {}
        }
        e.for_each_child(|c| self.visit_expr(c, depth + 1));
        e.for_each_block(|b| self.visit_block(b, depth + 1));
        if let ExprKind::Lambda {
            body: LambdaBody::Block(stmts),
            ..
        } = &e.kind
        {
            self.visit_stmts(stmts, depth + 1);
        }
    }
}

struct GroupReplacer<'a, 'p> {
    body: &'a mut Body,
    class_ty: TypeId,
    id_param: usize,
    impl_method: &'a MethodAst,
    cases: &'a [GroupCase],
    default_idx: Option<usize>,
    ctx: &'a LambdaBuildCtx<'a, 'p>,
    label_shift: &'a mut u32,
    replaced: &'a mut usize,
}

impl GroupReplacer<'_, '_> {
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
        // Rewrite children first so nested group creations inside arguments/blocks also fold.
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
        if let ExprKind::New {
            ty,
            outer: None,
            args,
            body: None,
            ..
        } = &e.kind
        {
            if ty.class_id() == Some(self.class_ty) {
                let case_hit = args.get(self.id_param).and_then(const_i64).and_then(|k| {
                    let ci = self
                        .cases
                        .iter()
                        .position(|c| c.labels.contains(&k))
                        .or(self.default_idx)?;
                    Some((ci, k))
                });
                if let Some((ci, k)) = case_hit {
                    if let Some(case) = self.cases.get(ci) {
                        let mut fake_impl = self.impl_method.clone();
                        fake_impl.body.stmts.clone_from(&case.stmts);
                        let shift = *self.label_shift;
                        if let Some(mut kl) =
                            build_klambda_from_impl(self.body, &fake_impl, args, shift, self.ctx)
                        {
                            if let LambdaOrigin::D8Class {
                                class,
                                forwarder: Some(fwd),
                            } = self.ctx.origin
                            {
                                kl.origin = LambdaOrigin::R8Group {
                                    class,
                                    forwarder: fwd,
                                    id_param: self.id_param as u16,
                                    id_value: k as i32,
                                };
                            }
                            let added = next_label(&case.stmts);
                            *self.label_shift = shift.saturating_add(added);
                            let prov = e.prov;
                            *e = Expr {
                                kind: ExprKind::KLambda(Box::new(kl)),
                                ty: self.ctx.iface_jty.clone(),
                                prov,
                            };
                            *self.replaced = self.replaced.saturating_add(1);
                        }
                    }
                }
            }
        }
    }
}
