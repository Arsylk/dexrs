//! `docs/KOTLIN.md` §4.12, Delegated properties: `delegated property` and
//! `local delegated property`.

use std::collections::{BTreeMap, BTreeSet};

use dexrs_ast::{
    CtorKind, Expr, ExprKind, HideKind, JType, KBlock, KClassKind, KFlags, KInit, KLog, KModifiers,
    KVisibility, KotlinHide, Literal, LocalId, MemberAst, MemberKey, MethodAst, MethodKind,
    Modality, PropRef, PropertyAst, PropertyId, RefTarget, Stmt, Tier, UnitAst,
};
use dexrs_idioms::{IdiomTarget, Pass, RefKey, UnitFacts, hide, walk};
use dexrs_ir::{ConstValue, Fuel, InvokeKind, InvokeTarget, MethodIr, Op, ValueId};
use dexrs_model::{ClassId, FieldId, MethodId, Program, TypeId};

use super::metadata::km_ast::{
    OverrideCache, class_km_properties, class_tp_scope, collect_used_locals_in_stmts,
    ensure_class_kotlin, expr_uses_only_locals, find_property_slot, hidden_by, insert_property_at,
    km_modality, km_prop_index, km_to_ktype, km_visibility, merge_referenced_locals, planned_of,
    prop_id, substitute_local_in_expr, target_property_slot_indexed,
};
use super::properties::{inline_preceding_temps, rewrite_kotlin_property_calls};
use super::{KotlinRow, RowScope};
use crate::km::KmProperty;
use crate::plan::facts::PropertyGroup;
use crate::plan::runtime::RuntimeRole;
use crate::plan::{KotlinProgram, shape};

static DELEGATED_PROPERTY: DelegatedPropertyPass = DelegatedPropertyPass;
static LOCAL_DELEGATED_PROPERTY: LocalDelegatedPropertyPass = LocalDelegatedPropertyPass;

/// This section's rows, in the order of `docs/KOTLIN.md` §4.12's table.
pub(crate) static ROWS: &[KotlinRow] = &[
    KotlinRow::late(&DELEGATED_PROPERTY, RowScope::Class, "4.12"),
    KotlinRow::late(&LOCAL_DELEGATED_PROPERTY, RowScope::Body, "4.12"),
];

// ---------------------------------------------------------------------------
// Row 1: `delegated property`
// ---------------------------------------------------------------------------

struct DelegatedPropertyPass;

impl Pass for DelegatedPropertyPass {
    fn name(&self) -> &'static str {
        "delegated property"
    }

    fn targets(&self) -> &'static [IdiomTarget] {
        &[IdiomTarget::Kotlin]
    }

    fn run(&self, unit: &mut UnitAst, facts: &UnitFacts<'_>, fuel: &mut Fuel) -> bool {
        let Some(planned) = planned_of(facts) else {
            return false;
        };
        let kp = &planned.program;
        let program = facts.program;
        let mut changed = false;
        let mut overrides_cache = OverrideCache::default();

        let class_ids: Vec<ClassId> = unit
            .classes
            .iter()
            .filter(|c| {
                c.hidden
                    .as_ref()
                    .is_none_or(|h| h.why == HideKind::Anonymous)
            })
            .map(|c| c.id)
            .collect();

        for cid in class_ids {
            if fuel.consume(1).is_err() {
                return changed;
            }
            let km_props = class_km_properties(kp, cid);
            if km_props.is_empty() {
                continue;
            }
            let prop_idx_map = km_prop_index(km_props);
            let groups = kp.facts().property_groups(cid);
            let is_iface = unit.class(cid).is_some_and(|c| c.kind.is_interface());
            let class_ty = unit.class(cid).map_or(TypeId(0), |c| c.ty);
            let mut first_folded_pid: Option<PropertyId> = None;

            for (i, km_prop) in km_props.iter().enumerate() {
                if !km_prop.flags.is_delegated()
                    || km_prop.receiver_parameter_type.is_some()
                    || !km_prop.context_parameters.is_empty()
                {
                    continue;
                }
                if fuel.consume(1).is_err() {
                    return changed;
                }
                let Some(group) = groups.get(i) else {
                    continue;
                };
                // Already folded?
                if let Some(existing_idx) = unit
                    .class(cid)
                    .and_then(|c| c.kotlin.as_deref())
                    .and_then(|kd| find_property_slot(kd, &km_prop.name, group.field, group.getter))
                {
                    if unit
                        .class(cid)
                        .and_then(|c| c.kotlin.as_deref())
                        .and_then(|kd| kd.properties.get(existing_idx as usize))
                        .is_some_and(|p| p.delegate.is_some())
                    {
                        first_folded_pid.get_or_insert(prop_id(cid, existing_idx));
                        continue;
                    }
                }

                // Exactness & extraction: field-backed delegate vs optimised `$delegate` method.
                let extracted = if let Some(df) = group.field {
                    extract_field_delegate(unit, facts, kp, cid, df, km_prop, group)
                } else if let Some(dm) = group.delegate {
                    extract_method_delegate(unit, program, kp, cid, dm, group)
                } else {
                    Err("delegated property has neither delegate field nor $delegate method")
                };

                let (delegate_expr, init_placement) = match extracted {
                    Ok(v) => v,
                    Err(why) => {
                        if let Some(c) = unit.class_mut(cid) {
                            log_once(
                                &mut c.kotlin_log,
                                "delegated property",
                                KLog::Refused(why.into()),
                            );
                        }
                        continue;
                    }
                };

                let fb = group
                    .getter
                    .and_then(|g| unit.method(g).map(|(_, m)| m.ret.clone()))
                    .filter(|t| !t.is_void());
                let scope = class_tp_scope(program, kp, cid);
                let ty = km_to_ktype(
                    program.symbols(),
                    &scope,
                    &km_prop.return_type,
                    false,
                    fb.as_ref(),
                );
                let mut flags = KFlags::NONE;
                if group.getter.is_some_and(|g| {
                    overrides_cache.is_override_method(program, kp, class_ty, g, fuel)
                }) {
                    flags = flags.with(KFlags::OVERRIDE);
                }
                let visibility = km_visibility(km_prop.flags.visibility());
                let modality = if is_iface && visibility != KVisibility::Private {
                    Modality::Open
                } else {
                    km_modality(km_prop.flags.modality())
                };
                let setter_access = if km_prop.flags.is_var() {
                    km_prop
                        .setter
                        .as_ref()
                        .and_then(|s| s.flags.visibility())
                        .map(|v| km_visibility(Some(v)))
                        .filter(|&sv| sv != visibility)
                } else {
                    None
                };

                let prop_ast = PropertyAst {
                    name: km_prop.name.as_str().into(),
                    ty,
                    mutable: km_prop.flags.is_var(),
                    field: group.field,
                    getter: group.getter,
                    setter: group.setter,
                    setter_access,
                    lateinit: false,
                    constant: false,
                    jvm_field: false,
                    init: None,
                    delegate: Some(delegate_expr),
                    get_body: None,
                    set_body: None,
                    annotations: Vec::new(),
                    modifiers: KModifiers {
                        visibility,
                        modality,
                        flags,
                        jvm: Vec::new(),
                    },
                };

                let pos = {
                    let Some(c) = unit.class_mut(cid) else {
                        continue;
                    };
                    let kd = ensure_class_kotlin(program, kp, c, KClassKind::Class);
                    target_property_slot_indexed(kd, &prop_idx_map, i)
                };
                let prop_slot = insert_property_at(unit, cid, pos, prop_ast, fuel);
                let pid = prop_id(cid, prop_slot);
                first_folded_pid.get_or_insert(pid);

                // Place `KInit::Property(prop_slot)` into `init_order` at the recorded slot.
                if let Some(c) = unit.class_mut(cid) {
                    if let Some(kd) = c.kotlin.as_deref_mut() {
                        match init_placement {
                            InitPlacement::AtOrder(ord) => {
                                let at = ord.min(kd.init_order.len());
                                kd.init_order.insert(at, KInit::Property(prop_slot));
                            }
                            InitPlacement::Append => {
                                kd.init_order.push(KInit::Property(prop_slot));
                            }
                            InitPlacement::None => {}
                        }
                    }
                    c.kotlin_log.push(("delegated property", KLog::Rewrite));
                }

                // Hide delegate field, getter, setter, and `$delegate` helper method.
                let reason = hidden_by(
                    HideKind::Kotlin(KotlinHide::Delegate(pid)),
                    MemberKey::Class(cid),
                );
                if let Some(f) = group.field {
                    hide::hide(unit, MemberKey::Field(f), reason.clone());
                }
                if let Some(g) = group.getter {
                    hide::hide(unit, MemberKey::Method(g), reason.clone());
                }
                if let Some(s) = group.setter {
                    hide::hide(unit, MemberKey::Method(s), reason.clone());
                }
                if let Some(dm) = group.delegate {
                    hide::hide(unit, MemberKey::Method(dm), reason);
                }
                changed = true;
            }

            // Clean up `$$delegatedProperties` static array when no remaining code uses it.
            if let Some(pid) = first_folded_pid {
                changed |= cleanup_delegated_properties_array(unit, facts, kp, cid, pid);
            }
        }

        if changed {
            rewrite_kotlin_property_calls(unit, facts, planned, fuel);
        }
        changed
    }
}

enum InitPlacement {
    AtOrder(usize),
    Append,
    None,
}

/// Validates and extracts `<delegate_expr>` for a field-backed delegated property `df`.
fn extract_field_delegate(
    unit: &mut UnitAst,
    facts: &UnitFacts<'_>,
    kp: &KotlinProgram,
    cid: ClassId,
    df: FieldId,
    km_prop: &KmProperty,
    group: &PropertyGroup,
) -> Result<(Expr, InitPlacement), &'static str> {
    let program = facts.program;

    // 1. Exactness: delegate field written at most once in the program (never written twice).
    let writes: Vec<MethodId> = program.field_writes(df).map(|s| s.method).collect();
    let unique_writes: BTreeSet<MethodId> = writes.iter().copied().collect();
    if writes.len() > 1 && unique_writes.len() > 1 {
        return Err("delegate field written in multiple methods");
    }
    if writes.len() > 1 {
        return Err("delegate field written more than once");
    }

    // 2. Exactness: delegate field read only by its own getter, setter, `$delegate` helper,
    //    or companion `$cp` accessor, and not referenced outside `cid`/`comp_outer` in `decl_refs`.
    let allowed_readers: BTreeSet<MethodId> = [group.getter, group.setter, group.delegate]
        .into_iter()
        .flatten()
        .collect();
    let comp_outer = kp.facts().companions().get(&cid).copied();
    if !facts
        .plan
        .decl_refs()
        .of(RefKey::Field(df))
        .iter()
        .all(|&cid_ref| cid_ref == cid || Some(cid_ref) == comp_outer)
    {
        return Err("delegate field referenced outside owning class");
    }
    for site in program.field_reads(df) {
        if allowed_readers.contains(&site.method) {
            continue;
        }
        let is_cp = comp_outer.is_some()
            && program.method_def(site.method).is_some_and(|(cd, idx)| {
                Some(cd.id) == comp_outer
                    && cd
                        .methods
                        .get(idx)
                        .is_some_and(|md| md.access.is_static() && md.access.is_synthetic())
            });
        if !is_cp {
            return Err("delegate field read outside accessors");
        }
    }

    // 3. Exactness (KOTLIN §4.12): require getter and setter (when present) to be Tier 1-2 and
    //    strictly match forwarding to `getValue(this/null, $$delegatedProperties[i])` /
    //    `setValue(this/null, $$delegatedProperties[i], p0)`, `Lazy.getValue()` (or `.value`),
    //    or `MapsKt.getOrImplicitDefaultNullable(map, $$delegatedProperties[i].getName())`,
    //    plus optional cast/unbox, and verify `$$delegatedProperties[i]` names this property.
    if let Some(gm) = group.getter {
        let Some((_, m)) = unit.method(gm) else {
            return Err("delegate getter not in unit");
        };
        if m.has_no_body() || m.tier >= Tier::Listing {
            return Err("delegate getter has no tier 1-2 body");
        }
        verify_delegate_getter(unit, facts, kp, cid, m, df, km_prop, group)?;
    }
    if let Some(sm) = group.setter {
        let Some((_, m)) = unit.method(sm) else {
            return Err("delegate setter not in unit");
        };
        if m.has_no_body() || m.tier >= Tier::Listing {
            return Err("delegate setter has no tier 1-2 body");
        }
        verify_delegate_setter(unit, facts, kp, cid, m, df, km_prop, group)?;
    }

    // 4. Locate and extract the single assignment `this.df = <expr>` or `C.df = <expr>`:
    //    (a) in `cid.kotlin.init_order` (`KInit::Block`) — already moved from primary ctor or `<clinit>`;
    //    (b) in `cid.<clinit>` (for facades, objects, or companion moved fields);
    //    (c) in outer class's `<clinit>` (for companion delegated properties);
    //    (d) in a single non-hidden `<init>` on `cid` (when primary ctor wasn't folded).
    if let Some(res) = extract_delegate_from_init_order(unit, cid, df) {
        return Ok(res);
    }
    if let Some(res) = extract_delegate_from_method(unit, program, kp, cid, cid, df, true) {
        return Ok(res);
    }
    if let Some(&outer_cid) = kp.facts().companions().get(&cid) {
        if facts.in_unit(outer_cid) {
            if let Some(res) =
                extract_delegate_from_method(unit, program, kp, outer_cid, cid, df, true)
            {
                return Ok(res);
            }
        }
    }
    if let Some(res) = extract_delegate_from_method(unit, program, kp, cid, cid, df, false) {
        return Ok(res);
    }

    Err("delegate field initialiser not found")
}

/// Unwraps casts and primitive unbox calls (`intValue()`, `booleanValue()`, etc.).
fn unwrap_cast_and_unbox<'a>(program: &Program<'_>, mut expr: &'a Expr) -> &'a Expr {
    for _ in 0..8 {
        match &expr.kind {
            ExprKind::Cast { e, .. } | ExprKind::NotNull(e) => expr = e,
            ExprKind::Call {
                recv: Some(r),
                target: InvokeTarget::Method(m),
                args,
                ..
            } if args.is_empty()
                && matches!(
                    shape::name(program, *m),
                    "intValue"
                        | "longValue"
                        | "doubleValue"
                        | "floatValue"
                        | "booleanValue"
                        | "byteValue"
                        | "shortValue"
                        | "charValue"
                ) =>
            {
                expr = r;
            }
            _ => break,
        }
    }
    expr
}

/// Checks whether `e` reads `df` (either `this.df`, `C.df`, or `Outer.access$get<X>$cp()`).
fn expr_reads_delegate_field(program: &Program<'_>, e: &Expr, df: FieldId) -> bool {
    let inner = walk::strip_casts(e);
    match &inner.kind {
        ExprKind::Field { obj: None, field } => *field == df,
        ExprKind::Field {
            obj: Some(o),
            field,
        } => *field == df && matches!(o.kind, ExprKind::This | ExprKind::ObjectRef(_)),
        ExprKind::Call {
            recv: None,
            target: InvokeTarget::Method(cm),
            kind: InvokeKind::Static,
            args,
            ..
        } if args.is_empty() => {
            let name = shape::name(program, *cm);
            name.starts_with("access$get") && name.ends_with("$cp")
        }
        _ => false,
    }
}

/// Resolves a delegate-accessor body containing optional single-use temp declarations
/// (e.g. `val d = this.df; return d.getValue(...)` or `val v = ...; return v;`) into its single
/// core expression.
fn inline_small_accessor_temps(stmts: &[Stmt]) -> Option<(&Stmt, BTreeMap<LocalId, &Expr>)> {
    let non_comment: Vec<&Stmt> = stmts
        .iter()
        .filter(|s| !matches!(s, Stmt::Comment(_)))
        .collect();
    let (last, prefix) = non_comment.split_last()?;
    if prefix.len() > 3 {
        return None;
    }
    let mut temps = BTreeMap::new();
    for &st in prefix {
        let Stmt::Declare {
            local,
            init: Some(init_e),
        } = st
        else {
            return None;
        };
        temps.insert(*local, init_e);
    }
    Some((*last, temps))
}

fn resolve_temp<'a>(mut expr: &'a Expr, temps: &BTreeMap<LocalId, &'a Expr>) -> &'a Expr {
    for _ in 0..4 {
        if let ExprKind::Local(l) = expr.kind {
            if let Some(&init) = temps.get(&l) {
                expr = init;
                continue;
            }
        }
        break;
    }
    expr
}

/// Verifies `m` is a pure delegate getter forwarding to:
/// - `this.df.getValue()` / `this.df.value` (Lazy, including rewritten `JavaGetter` form);
/// - `this.df.getValue(this/null, $$delegatedProperties[i])`; or
/// - `MapsKt.getOrImplicitDefaultNullable(this.df, $$delegatedProperties[i].getName())` (Map);
///
/// plus optional cast/unbox.
#[allow(
    clippy::too_many_arguments,
    reason = "validates one delegate getter against metadata"
)]
fn verify_delegate_getter(
    unit: &UnitAst,
    facts: &UnitFacts<'_>,
    kp: &KotlinProgram,
    cid: ClassId,
    m: &MethodAst,
    df: FieldId,
    km_prop: &KmProperty,
    group: &PropertyGroup,
) -> Result<(), &'static str> {
    let program = facts.program;
    if !m.params.is_empty() || m.ret.is_void() {
        return Err("delegate getter signature mismatch");
    }
    let Some((Stmt::Return(Some(ret_e)), temps)) = inline_small_accessor_temps(&m.body.stmts)
    else {
        return Err("delegate getter has non-forwarding statements");
    };
    let core = unwrap_cast_and_unbox(program, resolve_temp(ret_e, &temps));
    let core = resolve_temp(core, &temps);
    let core = unwrap_cast_and_unbox(program, core);

    let s = program.symbols();
    let df_ty = s.field(df).ty;
    let df_desc = s.type_desc(df_ty);
    let df_is_lazy = is_lazy_type(program, kp, df_ty, df_desc);

    // Form A: `PropertyPass` already rewrote `this.df.getValue()` on `kotlin.Lazy` (or an
    // R8-obfuscated `Lazy` interface with Kotlin metadata) into `PropertyRead`.
    if let ExprKind::PropertyRead {
        recv: Some(recv),
        prop,
    } = &core.kind
    {
        let recv_resolved = resolve_temp(recv, &temps);
        if expr_reads_delegate_field(program, recv_resolved, df) {
            match prop {
                PropRef::JavaGetter {
                    get: callee,
                    set: None,
                } if shape::name(program, *callee) == "getValue" || df_is_lazy => {
                    return Ok(());
                }
                PropRef::Kotlin(pid) if df_is_lazy => {
                    // Check the Kotlin property is `Lazy.value` (by metadata name or 0-arg getter).
                    let is_value = class_km_properties(kp, pid.class)
                        .get(pid.index as usize)
                        .is_none_or(|p| p.name == "value");
                    if is_value {
                        return Ok(());
                    }
                }
                _ => {}
            }
        }
    }

    // Form B: `MapsKt.getOrImplicitDefaultNullable(this.df, $$delegatedProperties[i].getName())`
    // (kotlinc's compiled form for `val x by map`).
    if let ExprKind::Call {
        recv: None,
        target: InvokeTarget::Method(callee),
        kind: InvokeKind::Static,
        args,
        ..
    } = &core.kind
    {
        if let [arg0, arg1] = args.as_slice() {
            if shape::name(program, *callee) == "getOrImplicitDefaultNullable" {
                let map_arg = resolve_temp(arg0, &temps);
                if !expr_reads_delegate_field(program, map_arg, df) {
                    return Err("map delegate getter does not read delegate field");
                }
                let key_arg = resolve_temp(arg1, &temps);
                let Some((dp_field, dp_idx)) = match_dp_prop_name_expr(program, key_arg) else {
                    return Err(
                        "map delegate getter key is not $$delegatedProperties[i].getName()",
                    );
                };
                return verify_delegated_property_entry(
                    unit, facts, kp, cid, dp_field, dp_idx, km_prop, group,
                );
            }
        }
    }

    // Form C: instance/interface call `this.df.getValue()` or `this.df.getValue(this/null, dp[i])`.
    let ExprKind::Call {
        recv: Some(recv),
        target: InvokeTarget::Method(callee),
        kind,
        args,
        ..
    } = &core.kind
    else {
        return Err("delegate getter does not forward to getValue");
    };
    if *kind == InvokeKind::Static {
        return Err("delegate getter calls static method instead of delegate");
    }
    let recv_resolved = resolve_temp(recv, &temps);
    if !expr_reads_delegate_field(program, recv_resolved, df) {
        return Err("delegate getter receiver is not delegate field");
    }

    let cname = shape::name(program, *callee);
    match args.as_slice() {
        [] => {
            if cname == "getValue" || df_is_lazy {
                Ok(())
            } else {
                Err("delegate getter 0-arg call is not Lazy.getValue")
            }
        }
        [this_arg, prop_arg] => {
            let this_ok = matches!(
                walk::strip_casts(resolve_temp(this_arg, &temps)).kind,
                ExprKind::This | ExprKind::Lit(Literal::Null) | ExprKind::ObjectRef(_)
            );
            if !this_ok {
                return Err("delegate getter receiver argument mismatch");
            }
            let prop_resolved = walk::strip_casts(resolve_temp(prop_arg, &temps));
            let Some((dp_field, dp_idx)) = match_dp_array_index(prop_resolved) else {
                return Err("delegate getter property argument is not $$delegatedProperties[i]");
            };
            verify_delegated_property_entry(unit, facts, kp, cid, dp_field, dp_idx, km_prop, group)
        }
        _ => Err("delegate getter call arity mismatch"),
    }
}

/// Whether `ty` is `kotlin.Lazy` (unobfuscated descriptor, Kotlin metadata `kotlin/Lazy`, or an
/// R8-obfuscated `Lazy` interface with metadata property `value` or 1 abstract `()Object` getter
/// and optional `()Z` `isInitialized`).
fn is_lazy_type(program: &Program<'_>, kp: &KotlinProgram, ty: TypeId, desc: &str) -> bool {
    if desc == "Lkotlin/Lazy;" {
        return true;
    }
    let Some(cid) = program.class_id(ty) else {
        return false;
    };
    if let Some(crate::metadata::KotlinMetadata::Class(kc)) = kp.metadata(cid).map(|m| &m.metadata)
    {
        if kc.name == "kotlin/Lazy" || kc.properties.iter().any(|p| p.name == "value") {
            return true;
        }
    }
    // R8-stripped `Lazy` interface (or concrete impl like `SynchronizedLazyImpl`):
    // check whether `ty` or any superinterface is a 1-2 method interface with `()Ljava/lang/Object;`.
    let Some(def) = program.get_class_by_id(cid) else {
        return false;
    };
    let check_iface = |d: &dexrs_model::ClassDef| -> bool {
        if !d.access.is_interface() || d.methods.is_empty() || d.methods.len() > 2 {
            return false;
        }
        let mut has_obj = false;
        for m in &d.methods {
            let pd = shape::proto_desc(program, m.id);
            if pd == "()Ljava/lang/Object;" {
                has_obj = true;
            } else if pd != "()Z" {
                return false;
            }
        }
        has_obj
    };
    if check_iface(def) {
        return true;
    }
    def.interfaces.iter().any(|&iface| {
        program.symbols().type_desc(iface) == "Lkotlin/Lazy;"
            || program.class_id(iface).is_some_and(|icid| {
                matches!(
                    kp.metadata(icid).map(|m| &m.metadata),
                    Some(crate::metadata::KotlinMetadata::Class(kc)) if kc.name == "kotlin/Lazy"
                ) || program.get_class_by_id(icid).is_some_and(check_iface)
            })
    })
}

/// Matches `$$delegatedProperties[i].getName()` or `$$delegatedProperties[i].name`.
fn match_dp_prop_name_expr(program: &Program<'_>, expr: &Expr) -> Option<(FieldId, usize)> {
    let e = walk::strip_casts(expr);
    match &e.kind {
        ExprKind::Call {
            recv: Some(r),
            target: InvokeTarget::Method(m),
            args,
            ..
        } if args.is_empty() && shape::name(program, *m) == "getName" => {
            match_dp_array_index(walk::strip_casts(r))
        }
        ExprKind::PropertyRead {
            recv: Some(r),
            prop: PropRef::JavaGetter { get: m, .. },
        } if shape::name(program, *m) == "getName" => match_dp_array_index(walk::strip_casts(r)),
        _ => None,
    }
}

/// Verifies `m` is a pure delegate setter forwarding to
/// `this.df.setValue(this/null, $$delegatedProperties[i], p0)` or
/// `this.df.put($$delegatedProperties[i].getName(), p0)` (`MutableMap`), allowing parameter null
/// check and boxing of `p0`.
#[allow(
    clippy::too_many_arguments,
    reason = "validates one delegate setter against metadata"
)]
fn verify_delegate_setter(
    unit: &UnitAst,
    facts: &UnitFacts<'_>,
    kp: &KotlinProgram,
    cid: ClassId,
    m: &MethodAst,
    df: FieldId,
    km_prop: &KmProperty,
    group: &PropertyGroup,
) -> Result<(), &'static str> {
    let program = facts.program;
    let Some(p0) = m.params.first().map(|p| p.local) else {
        return Err("delegate setter missing value parameter");
    };
    if m.params.len() != 1 || !m.ret.is_void() {
        return Err("delegate setter signature mismatch");
    }
    let filtered: Vec<Stmt> = m
        .body
        .stmts
        .iter()
        .filter(|s| {
            !matches!(s, Stmt::Comment(_) | Stmt::Return(None))
                && !is_param_null_check(s, p0, program, kp)
        })
        .cloned()
        .collect();
    let Some((Stmt::Expr(call_e), temps)) = inline_small_accessor_temps(&filtered) else {
        return Err("delegate setter has non-forwarding statements");
    };
    let ExprKind::Call {
        recv: Some(recv),
        target: InvokeTarget::Method(callee),
        kind,
        args,
        ..
    } = &call_e.kind
    else {
        return Err("delegate setter does not forward to setValue");
    };
    if *kind == InvokeKind::Static {
        return Err("delegate setter calls static method instead of delegate");
    }
    let recv_resolved = resolve_temp(recv, &temps);
    if !expr_reads_delegate_field(program, recv_resolved, df) {
        return Err("delegate setter receiver is not delegate field");
    }
    match args.as_slice() {
        // `MutableMap.put($$delegatedProperties[i].getName(), p0)`
        [key_arg, val_arg] if shape::name(program, *callee) == "put" => {
            if !expr_is_param_or_boxed(program, resolve_temp(val_arg, &temps), p0) {
                return Err("map delegate setter value argument is not parameter");
            }
            let Some((dp_field, dp_idx)) =
                match_dp_prop_name_expr(program, resolve_temp(key_arg, &temps))
            else {
                return Err("map delegate setter key is not $$delegatedProperties[i].getName()");
            };
            verify_delegated_property_entry(unit, facts, kp, cid, dp_field, dp_idx, km_prop, group)
        }
        // `ReadWriteProperty.setValue(this/null, $$delegatedProperties[i], p0)`
        [this_arg, prop_arg, val_arg] => {
            let this_ok = matches!(
                walk::strip_casts(resolve_temp(this_arg, &temps)).kind,
                ExprKind::This | ExprKind::Lit(Literal::Null) | ExprKind::ObjectRef(_)
            );
            if !this_ok {
                return Err("delegate setter receiver argument mismatch");
            }
            let val_ok = expr_is_param_or_boxed(program, resolve_temp(val_arg, &temps), p0);
            if !val_ok {
                return Err("delegate setter value argument is not parameter");
            }
            let prop_resolved = walk::strip_casts(resolve_temp(prop_arg, &temps));
            let Some((dp_field, dp_idx)) = match_dp_array_index(prop_resolved) else {
                return Err("delegate setter property argument is not $$delegatedProperties[i]");
            };
            verify_delegated_property_entry(unit, facts, kp, cid, dp_field, dp_idx, km_prop, group)
        }
        _ => Err("delegate setter call arity mismatch"),
    }
}

fn expr_is_param_or_boxed(program: &Program<'_>, expr: &Expr, p0: LocalId) -> bool {
    let e = walk::strip_casts(expr);
    if matches!(e.kind, ExprKind::Local(l) if l == p0) {
        return true;
    }
    if let ExprKind::Call {
        target: InvokeTarget::Method(m),
        kind: InvokeKind::Static,
        args,
        ..
    } = &e.kind
    {
        if shape::name(program, *m) == "valueOf" {
            if let [a0] = args.as_slice() {
                return matches!(walk::strip_casts(a0).kind, ExprKind::Local(l) if l == p0);
            }
        }
    }
    false
}

fn is_param_null_check(
    s: &Stmt,
    param: LocalId,
    program: &Program<'_>,
    kp: &KotlinProgram,
) -> bool {
    let Stmt::Expr(e) = s else {
        return false;
    };
    let ExprKind::Call {
        recv,
        target: InvokeTarget::Method(cm),
        args,
        ..
    } = &e.kind
    else {
        return false;
    };
    if matches!(
        kp.runtime().role_of_method(*cm),
        Some(RuntimeRole::CheckNotNullParameter | RuntimeRole::CheckParameterIsNotNull)
    ) {
        return args
            .first()
            .is_some_and(|a| matches!(a.kind, ExprKind::Local(l) if l == param));
    }
    if shape::name(program, *cm) == "getClass"
        && shape::proto_desc(program, *cm) == "()Ljava/lang/Class;"
        && args.is_empty()
    {
        return recv
            .as_deref()
            .is_some_and(|r| matches!(r.kind, ExprKind::Local(l) if l == param));
    }
    false
}

fn match_dp_array_index(expr: &Expr) -> Option<(FieldId, usize)> {
    let ExprKind::ArrayIndex { arr, idx } = &expr.kind else {
        return None;
    };
    let ExprKind::Field { obj: None, field } = &walk::strip_casts(arr).kind else {
        return None;
    };
    let ExprKind::Lit(Literal::Int(n)) = idx.kind else {
        return None;
    };
    let idx_u = usize::try_from(n).ok()?;
    Some((*field, idx_u))
}

/// Verifies per KOTLIN §4.12 that `dp_field[dp_idx]` is initialized in `<clinit>` / `init_order`
/// with a `PropertyReference*` naming `km_prop.name` (and getter signature when present).
#[allow(
    clippy::too_many_arguments,
    reason = "checks $$delegatedProperties[i] entry against metadata"
)]
fn verify_delegated_property_entry(
    unit: &UnitAst,
    facts: &UnitFacts<'_>,
    kp: &KotlinProgram,
    cid: ClassId,
    dp_field: FieldId,
    dp_idx: usize,
    km_prop: &KmProperty,
    group: &PropertyGroup,
) -> Result<(), &'static str> {
    let program = facts.program;
    let owner_ty = program.symbols().field(dp_field).class;
    let Some(owner_cid) = program.class_id(owner_ty) else {
        return Err("$$delegatedProperties owner class not found");
    };
    let expected_getter_name = group.getter.map(|g| shape::name(program, g));

    let check_name_and_sig = |ref_name: &str, ref_sig: Option<&str>| -> Result<(), &'static str> {
        if ref_name != km_prop.name {
            return Err("$$delegatedProperties[i] property name mismatch");
        }
        if let (Some(expected_g), Some(sig)) = (expected_getter_name, ref_sig) {
            if !sig.starts_with(expected_g) {
                return Err("$$delegatedProperties[i] getter signature mismatch");
            }
        }
        Ok(())
    };

    // 1. Check `<clinit>` IR directly when available (handles SSA local reuse of index/class
    //    constants cleanly, e.g. `const/4 v5, 0; aput-object v1, v0, v5`).
    if let Some(def) = program.get_class_by_id(owner_cid) {
        if let Some(clinit_def) = def
            .methods
            .iter()
            .find(|m| m.access.is_static() && shape::name(program, m.id) == "<clinit>")
        {
            if let Some(ir) = facts.ir(clinit_def.id) {
                if let Some((ref_name, ref_sig)) =
                    find_dp_entry_in_ir(program, kp, &ir, dp_field, dp_idx)
                {
                    return check_name_and_sig(&ref_name, ref_sig.as_deref());
                }
            }
        }
    }

    // 2. Fallback: inspect AST statements in owner's `<clinit>`, `init_order`, or companion's
    //    `init_order` (covers synthetic tests without DEX IR).
    let mut candidate_blocks: Vec<&[Stmt]> = Vec::new();
    if let Some(c) = unit.class(owner_cid) {
        for m in c.methods() {
            if m.kind == MethodKind::StaticInit && m.hidden.is_none() {
                candidate_blocks.push(&m.body.stmts);
            }
        }
        if let Some(kd) = c.kotlin.as_deref() {
            for item in &kd.init_order {
                if let KInit::Block(ss) = item {
                    candidate_blocks.push(ss);
                }
            }
            if let Some(comp_id) = kd.companion {
                if let Some(comp) = unit.class(comp_id) {
                    if let Some(ckd) = comp.kotlin.as_deref() {
                        for item in &ckd.init_order {
                            if let KInit::Block(ss) = item {
                                candidate_blocks.push(ss);
                            }
                        }
                    }
                }
            }
        }
    }
    let _ = cid;

    for stmts in candidate_blocks {
        if let Some(elem) = find_dp_array_element_expr(stmts, dp_field, dp_idx) {
            let Some((ref_name, ref_sig)) = extract_prop_ref_name_and_sig(program, kp, elem) else {
                return Err("$$delegatedProperties[i] is not a PropertyReference");
            };
            return check_name_and_sig(&ref_name, ref_sig.as_deref());
        }
    }
    Err("$$delegatedProperties[i] initialiser entry not found")
}

/// Extracts `(name, Option<sig>)` of `dp_field[dp_idx]` directly from `<clinit>`'s SSA IR.
fn find_dp_entry_in_ir(
    program: &Program<'_>,
    kp: &KotlinProgram,
    ir: &MethodIr,
    dp_field: FieldId,
    dp_idx: usize,
) -> Option<(String, Option<String>)> {
    let s = program.symbols();
    // Find `StaticPut { field: dp_field, value: arr_val }`.
    let arr_val = ir.insts.iter().find_map(|inst| match inst.op {
        Op::StaticPut { field, value, .. } if field == dp_field => Some(value),
        _ => None,
    })?;
    // Locate the element value stored at `dp_idx` (either `FilledNewArray` or `ArrayPut`).
    let elem_val = match shape::def_op(ir, arr_val) {
        Some(Op::FilledNewArray { elems, .. }) => *ir.operands_of(*elems).get(dp_idx)?,
        _ => ir.insts.iter().find_map(|inst| match inst.op {
            Op::ArrayPut {
                array,
                index,
                value,
                ..
            } if array == arr_val
                && matches!(
                    shape::def_op(ir, index),
                    Some(Op::Const { value: ConstValue::I32(n), .. })
                        if usize::try_from(*n).ok() == Some(dp_idx)
                ) =>
            {
                Some(value)
            }
            _ => None,
        })?,
    };
    // Unwrap optional `Reflection.property*(new PropertyReference*Impl(...))`.
    let obj_val = match shape::def_op(ir, elem_val) {
        Some(Op::NewInstance { ty, .. }) if is_property_reference_type(program, kp, *ty) => {
            elem_val
        }
        Some(Op::Invoke {
            kind: InvokeKind::Static,
            args,
            ..
        }) => {
            let [a0] = ir.operands_of(*args) else {
                return None;
            };
            match shape::def_op(ir, *a0) {
                Some(Op::NewInstance { ty, .. })
                    if is_property_reference_type(program, kp, *ty) =>
                {
                    *a0
                }
                _ => return None,
            }
        }
        _ => return None,
    };
    // Find `Invoke Direct <init>(obj_val, ...)` to read the constant `name` and `sig` strings.
    let ctor_args = ir.insts.iter().find_map(|inst| match inst.op {
        Op::Invoke {
            dst: None,
            kind: InvokeKind::Direct,
            target: InvokeTarget::Method(m),
            args,
        } if shape::name(program, m) == "<init>" => {
            let ops = ir.operands_of(args);
            (ops.first() == Some(&obj_val)).then_some(ops)
        }
        _ => None,
    })?;
    let const_str = |v: ValueId| match shape::def_op(ir, v) {
        Some(Op::Const {
            value: ConstValue::String(sid),
            ..
        }) => s.get_string(*sid).map(str::to_owned),
        _ => None,
    };
    // `ctor_args[0]` is `obj_val`; remaining args match `(owner, name, sig, flags)` or
    // `(recv, owner, name, sig, flags)` or `(owner, name, sig)`.
    let (name_v, sig_v) = match ctor_args.get(1..)? {
        [_recv, _owner, name, sig, _flags] => (*name, Some(*sig)),
        [_owner, name, sig, _flags] => (*name, Some(*sig)),
        [_owner, name, sig] => (*name, Some(*sig)),
        _ => return None,
    };
    let name = const_str(name_v)?;
    let sig = sig_v.and_then(const_str);
    Some((name, sig))
}

/// Finds the initialiser expression stored at `dp_field[dp_idx]` in `stmts` (either via an array
/// literal `dp = [e0, e1, ...]` or via `arr = new KProperty[n]; arr[i] = e; dp = arr;`).
fn find_dp_array_element_expr(stmts: &[Stmt], dp_field: FieldId, dp_idx: usize) -> Option<&Expr> {
    let store_pos = stmts.iter().position(|s| is_store_to_field(s, dp_field))?;
    let rhs = match stmts.get(store_pos)? {
        Stmt::Expr(Expr {
            kind: ExprKind::Assign { value, .. },
            ..
        }) => value.as_ref(),
        _ => return None,
    };
    match &rhs.kind {
        ExprKind::NewArray {
            init: Some(items), ..
        }
        | ExprKind::ArrayLit(items) => items.get(dp_idx),
        ExprKind::Local(arr_local) => {
            // Check inline `Declare { local: arr_local, init: Some(ArrayLit/NewArray) }` first.
            for st in stmts.get(..store_pos).unwrap_or(&[]).iter().rev() {
                match st {
                    Stmt::Expr(Expr {
                        kind:
                            ExprKind::Assign {
                                target,
                                op: None,
                                value,
                            },
                        ..
                    }) => {
                        if let ExprKind::ArrayIndex { arr, idx } = &target.kind {
                            if matches!(arr.kind, ExprKind::Local(l) if l == *arr_local)
                                && matches!(idx.kind, ExprKind::Lit(Literal::Int(n)) if usize::try_from(n).ok() == Some(dp_idx))
                            {
                                return Some(value.as_ref());
                            }
                        }
                    }
                    Stmt::Declare {
                        local,
                        init: Some(init_e),
                    } if local == arr_local => match &init_e.kind {
                        ExprKind::NewArray {
                            init: Some(items), ..
                        }
                        | ExprKind::ArrayLit(items) => return items.get(dp_idx),
                        _ => {}
                    },
                    _ => {}
                }
            }
            None
        }
        _ => None,
    }
}

/// Extracts `(name, Option<sig>)` from `Reflection.property*(new PropertyReference*Impl(...))` or
/// bare `new PropertyReference*Impl(...)`.
fn extract_prop_ref_name_and_sig(
    program: &Program<'_>,
    kp: &KotlinProgram,
    expr: &Expr,
) -> Option<(String, Option<String>)> {
    let e = walk::strip_casts(expr);
    let new_expr = match &e.kind {
        ExprKind::New { .. } => e,
        ExprKind::Call {
            kind: InvokeKind::Static,
            args,
            ..
        } if args.len() == 1 => walk::strip_casts(args.first()?),
        _ => return None,
    };
    let ExprKind::New { ty, args, .. } = &new_expr.kind else {
        return None;
    };
    let new_ty = ty.class_id()?;
    if !is_property_reference_type(program, kp, new_ty) {
        return None;
    }
    let (name_arg, sig_arg) = match args.as_slice() {
        // Bound 5-arg: `(recv, ownerClass, name, sig, flags)`
        [_recv, _owner, name, sig, _flags] => (name, Some(sig)),
        // Unbound 4-arg: `(ownerClass, name, sig, flags)`
        [_owner, name, sig, _flags] => (name, Some(sig)),
        // Legacy 3-arg: `(owner, name, sig)`
        [_owner, name, sig] => (name, Some(sig)),
        _ => return None,
    };
    let ExprKind::Lit(Literal::Str(js)) = &name_arg.kind else {
        return None;
    };
    let name = String::from_utf16(js.units()).ok()?;
    let sig = sig_arg.and_then(|sa| match &sa.kind {
        ExprKind::Lit(Literal::Str(sjs)) => String::from_utf16(sjs.units()).ok(),
        _ => None,
    });
    Some((name, sig))
}

fn is_property_reference_type(program: &Program<'_>, kp: &KotlinProgram, ty: TypeId) -> bool {
    let desc = program.symbols().type_desc(ty);
    if desc.contains("PropertyReference") {
        return true;
    }
    let ref_bases: BTreeSet<TypeId> = kp
        .runtime()
        .types(RuntimeRole::FunctionReferenceImpl)
        .into_iter()
        .collect();
    let mut cur = Some(ty);
    for _ in 0..16 {
        let Some(t) = cur else { break };
        if ref_bases.contains(&t) {
            return true;
        }
        cur = program.class_decl(t).and_then(|d| d.superclass);
    }
    false
}

/// Extracts `this.df = <expr>` or `C.df = <expr>` from `cid.kotlin.init_order`, splitting the
/// `KInit::Block` so source order is preserved.
fn extract_delegate_from_init_order(
    unit: &mut UnitAst,
    cid: ClassId,
    df: FieldId,
) -> Option<(Expr, InitPlacement)> {
    let c = unit.class_mut(cid)?;
    let kd = c.kotlin.as_deref_mut()?;

    // Only treat actual `PrimaryCtor` parameters as in-scope (never stray `LocalRole::Param`).
    let allowed_params: BTreeSet<LocalId> = kd
        .primary
        .as_ref()
        .map(|p| p.params.iter().map(|kp| kp.local).collect())
        .unwrap_or_default();

    for ord in 0..kd.init_order.len() {
        let Some(KInit::Block(stmts)) = kd.init_order.get(ord) else {
            continue;
        };
        let Some(stmt_pos) = stmts.iter().position(|s| is_store_to_field(s, df)) else {
            continue;
        };
        let mut before: Vec<Stmt> = stmts.get(..stmt_pos).unwrap_or(&[]).to_vec();
        let Some(store_stmt) = stmts.get(stmt_pos).cloned() else {
            continue;
        };
        let after: Vec<Stmt> = stmts.get(stmt_pos + 1..).unwrap_or(&[]).to_vec();

        let mut rhs = extract_store_rhs(&store_stmt)?;
        inline_preceding_temps(&mut before, &mut rhs, &after);
        // Strip dead `Delegates.INSTANCE` / `ObjectRef(Delegates)` expression statement left
        // behind by `Delegates.observable` / `vetoable` inlining.
        if let Some(Stmt::Expr(e)) = before.last() {
            if is_pure_singleton_read(e) {
                before.pop();
            }
        }
        let expr = if expr_uses_only_locals(&rhs, &allowed_params) {
            rhs
        } else {
            // Try wrapping preceding temp declarations in `run { ... }` if self-contained and
            // none of the moved locals are referenced by `after`.
            let (rem_before, run_expr) =
                wrap_in_run_if_self_contained(before, rhs, &after, &allowed_params)?;
            before = rem_before;
            run_expr
        };

        // Rebuild `init_order` around `ord` preserving source order.
        kd.init_order.remove(ord);
        let mut insert_at = ord;
        if !before.is_empty() {
            kd.init_order.insert(insert_at, KInit::Block(before));
            insert_at += 1;
        }
        let prop_pos = insert_at;
        if !after.is_empty() {
            kd.init_order.insert(insert_at, KInit::Block(after));
        }
        return Some((expr, InitPlacement::AtOrder(prop_pos)));
    }
    None
}

/// Extracts `df = <expr>` from `<clinit>` (`is_clinit = true`) or a single `<init>`
/// (`is_clinit = false`) on `src_cid`, ensuring `dst_cid.kotlin` exists and copying only
/// referenced locals into `dst_cid.kotlin.locals`.
fn extract_delegate_from_method(
    unit: &mut UnitAst,
    program: &Program<'_>,
    kp: &KotlinProgram,
    src_cid: ClassId,
    dst_cid: ClassId,
    df: FieldId,
    is_clinit: bool,
) -> Option<(Expr, InitPlacement)> {
    let target_kind = if is_clinit {
        MethodKind::StaticInit
    } else {
        MethodKind::Constructor
    };
    let (mid, stmts_orig, src_locals, src_params) = {
        let src = unit.class(src_cid)?;
        let mut matches: Vec<&MethodAst> = src
            .methods()
            .filter(|m| {
                m.kind == target_kind
                    && m.hidden.is_none()
                    && m.tier <= Tier::Statement
                    && m.body.stmts.iter().any(|s| is_store_to_field(s, df))
            })
            .collect();
        if matches.len() != 1 {
            return None;
        }
        let m = matches.pop()?;
        if !is_clinit {
            // Refuse extracting from a non-primary constructor if another constructor calls
            // `super(...)` instead of `this(...)`, since moving to class-body init would execute
            // the delegate initialiser on that other constructor too.
            let other_super_ctor = src.methods().any(|other| {
                other.kind == MethodKind::Constructor
                    && other.id != m.id
                    && other.hidden.is_none()
                    && !other.access.is_synthetic()
                    && !other.body.stmts.iter().any(|st| {
                        matches!(
                            st,
                            Stmt::CtorCall {
                                kind: CtorKind::This,
                                ..
                            }
                        )
                    })
            });
            if other_super_ctor {
                return None;
            }
        }
        let params: BTreeSet<LocalId> = m.params.iter().map(|p| p.local).collect();
        (m.id, m.body.stmts.clone(), m.body.locals.clone(), params)
    };

    let stmt_pos = stmts_orig.iter().position(|s| is_store_to_field(s, df))?;
    let mut before: Vec<Stmt> = stmts_orig.get(..stmt_pos).unwrap_or(&[]).to_vec();
    let store_stmt = stmts_orig.get(stmt_pos)?.clone();
    let after: Vec<Stmt> = stmts_orig.get(stmt_pos + 1..).unwrap_or(&[]).to_vec();

    let mut rhs = extract_store_rhs(&store_stmt)?;
    inline_preceding_temps(&mut before, &mut rhs, &after);
    if let Some(Stmt::Expr(e)) = before.last() {
        if is_pure_singleton_read(e) {
            before.pop();
        }
    }

    let empty_allowed = BTreeSet::new();
    let mut expr = if expr_uses_only_locals(&rhs, &empty_allowed) {
        rhs
    } else {
        let (rem_before, run_expr) =
            wrap_in_run_if_self_contained(before, rhs, &after, &empty_allowed)?;
        before = rem_before;
        run_expr
    };

    if !is_clinit {
        // Extracting from `<init>` moves delegate creation to class-body init (running right after
        // `super(...)`), so refuse if `before` has any side-effecting statements other than
        // `CtorCall` / comments / parameter null-checks (which would be reordered).
        let before_ok = before.iter().all(|st| {
            matches!(st, Stmt::Comment(_) | Stmt::CtorCall { .. })
                || src_params
                    .iter()
                    .any(|&pl| is_param_null_check(st, pl, program, kp))
        });
        if !before_ok {
            return None;
        }
    }

    // Ensure `dst_cid.kotlin` exists and remap ONLY locals referenced by `expr` BEFORE mutating
    // the source method body.
    {
        let dst = unit.class_mut(dst_cid)?;
        let kd = ensure_class_kotlin(program, kp, dst, KClassKind::Class);
        merge_referenced_locals(&mut kd.locals, &src_locals, &mut expr);
    }

    // Update source method body.
    if let Some(m) = unit.method_mut(mid) {
        before.extend(after);
        m.body.stmts = before;
    }

    Some((expr, InitPlacement::Append))
}

/// Extracts `<delegate_expr>` from an optimised `$delegate` synthetic method (`getLevel$delegate`
/// or `getOldName$delegate`).
fn extract_method_delegate(
    unit: &UnitAst,
    program: &Program<'_>,
    kp: &KotlinProgram,
    cid: ClassId,
    dm: MethodId,
    group: &PropertyGroup,
) -> Result<(Expr, InitPlacement), &'static str> {
    // Require getter/setter (if present) to be Tier 1-2.
    if let Some(gm) = group.getter {
        if unit
            .method(gm)
            .is_none_or(|(_, m)| m.has_no_body() || m.tier >= Tier::Listing)
        {
            return Err("method-delegated getter has no tier 1-2 body");
        }
    }
    if let Some(sm) = group.setter {
        if unit
            .method(sm)
            .is_none_or(|(_, m)| m.has_no_body() || m.tier >= Tier::Listing)
        {
            return Err("method-delegated setter has no tier 1-2 body");
        }
    }

    let Some((_, m)) = unit.method(dm) else {
        return Err("$delegate method not in unit");
    };
    if m.tier >= Tier::Listing || m.has_no_body() {
        return Err("$delegate method has no tier 1-2 body");
    }
    let stmts: Vec<&Stmt> = m
        .body
        .stmts
        .iter()
        .filter(|s| !matches!(s, Stmt::Comment(_)))
        .collect();
    let [Stmt::Return(Some(ret_expr))] = stmts.as_slice() else {
        return Err("$delegate method not a single return");
    };

    let mut expr = ret_expr.clone();
    // Replace `$this` parameter (param 0 of `private static getX$delegate(Self)`) with `This`.
    if let Some(p0) = m.params.first() {
        let this_ty = unit.class(cid).map_or(JType::Null, |c| JType::class(c.ty));
        let this_expr = Expr {
            kind: ExprKind::This,
            ty: this_ty,
            prov: expr.prov,
        };
        substitute_local_in_expr(&mut expr, p0.local, &this_expr);
    }

    // Check for property-reference delegation (`by this::newName`):
    // `new MutablePropertyReference0Impl(this, Owner::class, "newName", "getNewName()...", 0)`.
    // Never fall back to emitting `new PropertyReference*Impl(...)`, which changes class layout
    // and throws `KotlinReflectionNotSupportedError` at runtime!
    if let ExprKind::New { ty, .. } = &expr.kind {
        if ty
            .class_id()
            .is_some_and(|t| is_property_reference_type(program, kp, t))
        {
            if let Some(cref) = match_property_reference_new(unit, program, kp, &expr) {
                return Ok((cref, InitPlacement::None));
            }
            return Err("unresolved property-reference delegate");
        }
    }

    // Otherwise the expression must not reference any local variables of `$delegate`.
    let empty = BTreeSet::new();
    if !expr_uses_only_locals(&expr, &empty) {
        return Err("$delegate expression references local");
    }
    Ok((expr, InitPlacement::None))
}

/// Recognises `new [Mutable]PropertyReference0Impl(recv, Owner::class, "name", "sig", flags)`
/// and converts it to `ExprKind::CallableRef { recv, target: RefTarget::Property(PropRef::Kotlin(pid)) }`.
fn match_property_reference_new(
    unit: &UnitAst,
    program: &Program<'_>,
    kp: &KotlinProgram,
    expr: &Expr,
) -> Option<Expr> {
    let ExprKind::New { ty, args, .. } = &expr.kind else {
        return None;
    };
    let new_ty = ty.class_id()?;
    if !is_property_reference_type(program, kp, new_ty) {
        return None;
    }
    // 5-arg bound form: `(recv, ownerClass, name, sig, flags)`
    let (recv, owner_arg, name_arg) = match args.as_slice() {
        [recv, owner, name, _sig, _flags] => (Some(Box::new(recv.clone())), owner, name),
        [owner, name, _sig, _flags] => (None, owner, name),
        _ => return None,
    };
    let ExprKind::ClassLit(owner_jty) = &owner_arg.kind else {
        return None;
    };
    let owner_ty = owner_jty.class_id()?;
    let owner_cid = program.class_id(owner_ty)?;
    let ExprKind::Lit(Literal::Str(js)) = &name_arg.kind else {
        return None;
    };
    let prop_name = String::from_utf16(js.units()).ok()?;
    let target_idx = unit
        .class(owner_cid)
        .and_then(|c| c.kotlin.as_deref())
        .and_then(|kd| find_property_slot(kd, &prop_name, None, None))?;
    Some(Expr {
        kind: ExprKind::CallableRef {
            recv,
            target: RefTarget::Property(PropRef::Kotlin(prop_id(owner_cid, target_idx))),
            origin: None,
        },
        ty: expr.ty.clone(),
        prov: expr.prov,
    })
}

fn is_store_to_field(stmt: &Stmt, fid: FieldId) -> bool {
    let Stmt::Expr(e) = stmt else {
        return false;
    };
    let ExprKind::Assign {
        target, op: None, ..
    } = &e.kind
    else {
        return false;
    };
    match &target.kind {
        ExprKind::Field { obj: None, field } => *field == fid,
        ExprKind::Field {
            obj: Some(o),
            field,
        } => *field == fid && matches!(o.kind, ExprKind::This),
        _ => false,
    }
}

fn extract_store_rhs(stmt: &Stmt) -> Option<Expr> {
    let Stmt::Expr(e) = stmt else {
        return None;
    };
    let ExprKind::Assign { value, .. } = &e.kind else {
        return None;
    };
    Some((**value).clone())
}

fn is_pure_singleton_read(e: &Expr) -> bool {
    matches!(
        e.kind,
        ExprKind::ObjectRef(_) | ExprKind::Field { obj: None, .. }
    )
}

/// If `rhs` references locals declared in a contiguous suffix of `before` that itself only
/// depends on `allowed_params` and locals it declares — AND none of the moved locals are
/// referenced in `after` — pops that suffix from `before` and returns
/// `ExprKind::Run(KBlock { stmts: suffix, value: Some(rhs) })`.
fn wrap_in_run_if_self_contained(
    mut before: Vec<Stmt>,
    rhs: Expr,
    after: &[Stmt],
    allowed_params: &BTreeSet<LocalId>,
) -> Option<(Vec<Stmt>, Expr)> {
    let mut needed = collect_free_locals_in_expr(&rhs, allowed_params);
    if needed.is_empty() {
        return Some((before, rhs));
    }
    // Collect locals still referenced in `after` once in O(|after|): moving any of them into
    // `run { ... }` would make them undeclared in `after`.
    let used_in_after = collect_used_locals_in_stmts(after)?;

    let mut suffix: Vec<Stmt> = Vec::new();
    let mut declared_in_suffix: BTreeSet<LocalId> = BTreeSet::new();
    while !needed.is_empty() {
        let st = before.pop()?;
        if let Stmt::Declare { local, .. } = &st {
            if used_in_after.contains(local) {
                return None;
            }
            declared_in_suffix.insert(*local);
            needed.remove(local);
        }
        // Any locals used in `st` that aren't allowed or already declared must also be satisfied.
        let w = walk::for_each_expr(std::slice::from_ref(&st), &mut |e| {
            if let ExprKind::Local(id) = &e.kind {
                if !allowed_params.contains(id) && !declared_in_suffix.contains(id) {
                    needed.insert(*id);
                }
            }
        });
        if w.truncated {
            return None;
        }
        suffix.push(st);
    }
    suffix.reverse();
    // Ensure nothing in `suffix` is a `CtorCall` or `Return`.
    if suffix
        .iter()
        .any(|s| matches!(s, Stmt::CtorCall { .. } | Stmt::Return(_)))
    {
        return None;
    }
    let ty = rhs.ty.clone();
    let prov = rhs.prov;
    let run_expr = Expr {
        kind: ExprKind::Run(Box::new(KBlock {
            stmts: suffix,
            value: Some(Box::new(rhs)),
        })),
        ty,
        prov,
    };
    Some((before, run_expr))
}

fn collect_free_locals_in_expr(expr: &Expr, allowed: &BTreeSet<LocalId>) -> BTreeSet<LocalId> {
    let mut free = BTreeSet::new();
    let _ = walk::for_each_expr_in(expr, &mut |e| {
        if let ExprKind::Local(id) = &e.kind {
            if !allowed.contains(id) {
                free.insert(*id);
            }
        }
    });
    free
}

/// Checks whether `stmts` contains a store initializing `dp` with `PropertyReference*` elements.
fn stmts_init_dp_from_prop_refs(
    program: &Program<'_>,
    kp: &KotlinProgram,
    stmts: &[Stmt],
    dp: FieldId,
) -> bool {
    let Some(store_pos) = stmts.iter().position(|s| is_store_to_field(s, dp)) else {
        return false;
    };
    let Some(rhs) = stmts.get(store_pos).and_then(extract_store_rhs) else {
        return false;
    };
    match &rhs.kind {
        ExprKind::NewArray {
            init: Some(items), ..
        }
        | ExprKind::ArrayLit(items) => {
            !items.is_empty()
                && items
                    .iter()
                    .all(|it| extract_prop_ref_name_and_sig(program, kp, it).is_some())
        }
        ExprKind::Local(arr_local) => {
            let mut saw_elem = false;
            for st in stmts.get(..store_pos).unwrap_or(&[]) {
                if let Stmt::Expr(Expr {
                    kind:
                        ExprKind::Assign {
                            target,
                            op: None,
                            value,
                        },
                    ..
                }) = st
                {
                    if let ExprKind::ArrayIndex { arr, .. } = &target.kind {
                        if matches!(arr.kind, ExprKind::Local(l) if l == *arr_local) {
                            if extract_prop_ref_name_and_sig(program, kp, value).is_none() {
                                return false;
                            }
                            saw_elem = true;
                        }
                    }
                }
            }
            saw_elem
        }
        _ => false,
    }
}

/// Removes the `$$delegatedProperties` static array initialisation and hides the field once
/// no remaining printed code in the unit reads it.
fn cleanup_delegated_properties_array(
    unit: &mut UnitAst,
    facts: &UnitFacts<'_>,
    kp: &KotlinProgram,
    cid: ClassId,
    pid: PropertyId,
) -> bool {
    let program = facts.program;
    let s = program.symbols();
    let self_array_ty = unit
        .class(cid)
        .and_then(|c| s.lookup_type(&format!("[{}", s.type_desc(c.ty))));
    let companion_id = unit
        .class(cid)
        .and_then(|c| c.kotlin.as_deref())
        .and_then(|kd| kd.companion);

    // Find the `$$delegatedProperties` field on `cid`, verified by name, KProperty[] type, OR
    // structural `PropertyReference*` initialisation (never an arbitrary unrelated synthetic array).
    let dp_field = unit.class(cid).and_then(|c| {
        c.fields()
            .find(|f| {
                if f.hidden.is_some()
                    || !f.access.is_static()
                    || !f.access.is_synthetic()
                    || Some(s.field(f.id).ty) == self_array_ty
                    || kp.decl_of_field(f.id).is_some()
                {
                    return false;
                }
                let fdesc = s.type_desc(s.field(f.id).ty);
                if !fdesc.starts_with("[L") {
                    return false;
                }
                if s.get_string(s.field(f.id).name) == Some("$$delegatedProperties")
                    || fdesc == "[Lkotlin/reflect/KProperty;"
                {
                    return true;
                }
                // Structural check for R8-renamed `$$delegatedProperties` array.
                class_inits_dp_from_prop_refs(unit, program, kp, cid, companion_id, f.id)
            })
            .map(|f| f.id)
    });
    let Some(dp) = dp_field else {
        return false;
    };
    if !facts.all_refs_in_unit(RefKey::Field(dp)) {
        return false;
    }

    // Check whether ANY remaining expression in the unit (methods, property inits/delegates/bodies,
    // parameter defaults, primary delegation, field inits, enum constant args, or `init_order`
    // blocks other than the `dp = ...` store itself) still reads `dp`.
    if unit_still_reads_dp_field(unit, dp) {
        return false;
    }

    // Remove `$$delegatedProperties = ...` (and its array-fill statements) from `cid.<clinit>`,
    // `cid.init_order`, and `companion.init_order` (when `cid` has a companion).
    let mut target_classes = vec![cid];
    if let Some(comp_id) = companion_id {
        if comp_id != cid {
            target_classes.push(comp_id);
        }
    }
    for tcid in target_classes {
        if let Some(c) = unit.class_mut(tcid) {
            for mem in &mut c.members {
                if let MemberAst::Method(x) = mem {
                    if x.kind == MethodKind::StaticInit && x.hidden.is_none() {
                        remove_array_init_for_field(&mut x.body.stmts, dp);
                    }
                }
            }
            if let Some(kd) = c.kotlin.as_deref_mut() {
                for item in &mut kd.init_order {
                    if let KInit::Block(ss) = item {
                        remove_array_init_for_field(ss, dp);
                    }
                }
                kd.init_order
                    .retain(|item| !matches!(item, KInit::Block(ss) if ss.is_empty()));
            }
        }
    }

    hide::hide(
        unit,
        MemberKey::Field(dp),
        hidden_by(
            HideKind::Kotlin(KotlinHide::Delegate(pid)),
            MemberKey::Class(cid),
        ),
    )
}

fn class_inits_dp_from_prop_refs(
    unit: &UnitAst,
    program: &Program<'_>,
    kp: &KotlinProgram,
    cid: ClassId,
    companion_id: Option<ClassId>,
    dp: FieldId,
) -> bool {
    let check_cls = |target_cid: ClassId| -> bool {
        let Some(c) = unit.class(target_cid) else {
            return false;
        };
        for m in c.methods() {
            if m.kind == MethodKind::StaticInit
                && m.hidden.is_none()
                && stmts_init_dp_from_prop_refs(program, kp, &m.body.stmts, dp)
            {
                return true;
            }
        }
        if let Some(kd) = c.kotlin.as_deref() {
            for item in &kd.init_order {
                if let KInit::Block(ss) = item {
                    if stmts_init_dp_from_prop_refs(program, kp, ss, dp) {
                        return true;
                    }
                }
            }
        }
        false
    };
    check_cls(cid) || companion_id.is_some_and(check_cls)
}

fn expr_mentions_field(expr: &Expr, fid: FieldId) -> bool {
    let mut hit = false;
    let w = walk::for_each_expr_in(expr, &mut |e| {
        if matches!(e.kind, ExprKind::Field { field, .. } if field == fid) {
            hit = true;
        }
    });
    hit || w.truncated
}

fn stmts_read_field_outside_store(stmts: &[Stmt], fid: FieldId) -> bool {
    for st in stmts {
        if is_store_to_field(st, fid) {
            if let Some(rhs) = extract_store_rhs(st) {
                if expr_mentions_field(&rhs, fid) {
                    return true;
                }
            }
            continue;
        }
        let mut hit = false;
        let w = walk::for_each_expr(std::slice::from_ref(st), &mut |e| {
            if matches!(e.kind, ExprKind::Field { field, .. } if field == fid) {
                hit = true;
            }
        });
        if hit || w.truncated {
            return true;
        }
    }
    false
}

fn unit_still_reads_dp_field(unit: &UnitAst, dp: FieldId) -> bool {
    for c in &unit.classes {
        if c.hidden
            .as_ref()
            .is_some_and(|h| h.why != HideKind::Anonymous)
        {
            continue;
        }
        for k in &c.enum_constants {
            if k.args.iter().any(|a| expr_mentions_field(a, dp)) {
                return true;
            }
        }
        for (_, k) in &c.named_enum_constants {
            if k.args.iter().any(|a| expr_mentions_field(a, dp)) {
                return true;
            }
        }
        for mem in &c.members {
            match mem {
                MemberAst::Method(m) if m.hidden.is_none() => {
                    if m.kind == MethodKind::StaticInit {
                        if stmts_read_field_outside_store(&m.body.stmts, dp) {
                            return true;
                        }
                    } else if stmts_read_field_outside_store(&m.body.stmts, dp) {
                        return true;
                    }
                    if let Some(kf) = m.kotlin.as_deref() {
                        if kf
                            .params
                            .iter()
                            .filter_map(|p| p.default.as_ref())
                            .any(|d| expr_mentions_field(d, dp))
                        {
                            return true;
                        }
                    }
                }
                MemberAst::Synth(m) => {
                    if stmts_read_field_outside_store(&m.body.stmts, dp) {
                        return true;
                    }
                }
                MemberAst::Field(f)
                    if f.hidden.is_none()
                        && f.init.as_ref().is_some_and(|i| expr_mentions_field(i, dp)) =>
                {
                    return true;
                }
                _ => {}
            }
        }
        if let Some(kd) = c.kotlin.as_deref() {
            if let Some(prim) = &kd.primary {
                if prim
                    .params
                    .iter()
                    .filter_map(|p| p.default.as_ref())
                    .any(|d| expr_mentions_field(d, dp))
                {
                    return true;
                }
                if prim
                    .delegation
                    .as_ref()
                    .is_some_and(|args| args.iter().any(|a| expr_mentions_field(a, dp)))
                {
                    return true;
                }
            }
            for p in &kd.properties {
                if p.init.as_ref().is_some_and(|e| expr_mentions_field(e, dp))
                    || p.delegate
                        .as_ref()
                        .is_some_and(|e| expr_mentions_field(e, dp))
                {
                    return true;
                }
                if let Some(gb) = &p.get_body {
                    if stmts_read_field_outside_store(&gb.stmts, dp) {
                        return true;
                    }
                }
                if let Some(sb) = &p.set_body {
                    if stmts_read_field_outside_store(&sb.stmts, dp) {
                        return true;
                    }
                }
            }
            for item in &kd.init_order {
                if let KInit::Block(ss) = item {
                    if stmts_read_field_outside_store(ss, dp) {
                        return true;
                    }
                }
            }
        }
    }
    false
}

/// Removes the `dp = arr` assignment and any preceding local `arr = new KProperty[n]; arr[i] = ...`
/// statements that existed solely to initialise `dp` (O(S) via `retain`).
fn remove_array_init_for_field(stmts: &mut Vec<Stmt>, dp: FieldId) {
    let Some(pos) = stmts.iter().position(|s| is_store_to_field(s, dp)) else {
        return;
    };
    let arr_local = stmts
        .get(pos)
        .and_then(extract_store_rhs)
        .and_then(|e| match e.kind {
            ExprKind::Local(l) => Some(l),
            _ => None,
        });
    stmts.remove(pos);
    if let Some(arr_l) = arr_local {
        stmts.retain(|st| {
            let remove = match st {
                Stmt::Declare { local, .. } if *local == arr_l => true,
                Stmt::Expr(Expr {
                    kind:
                        ExprKind::Assign {
                            target, op: None, ..
                        },
                    ..
                }) => matches!(
                    &target.kind,
                    ExprKind::ArrayIndex { arr, .. } if matches!(arr.kind, ExprKind::Local(l) if l == arr_l)
                ),
                _ => false,
            };
            !remove
        });
    }
}

// ---------------------------------------------------------------------------
// Row 2: `local delegated property`
// ---------------------------------------------------------------------------

struct LocalDelegatedPropertyPass;

impl Pass for LocalDelegatedPropertyPass {
    fn name(&self) -> &'static str {
        "local delegated property"
    }

    fn targets(&self) -> &'static [IdiomTarget] {
        &[IdiomTarget::Kotlin]
    }

    fn run(&self, unit: &mut UnitAst, facts: &UnitFacts<'_>, fuel: &mut Fuel) -> bool {
        // `dexrs-ast`'s `Stmt::Declare` currently has no `by <delegate>` syntax for local
        // delegated properties; record an explicit refusal when a local `$delegate` is seen so
        // the JVM form stays exact and compilable.
        let s = facts.symbols();
        for c in &mut unit.classes {
            if c.hidden.is_some() {
                continue;
            }
            for mem in &mut c.members {
                let MemberAst::Method(m) = mem else {
                    continue;
                };
                if m.hidden.is_some() || m.has_no_body() {
                    continue;
                }
                if fuel.consume(1).is_err() {
                    return false;
                }
                let has_local_delegate = m.body.locals.iter().any(|d| {
                    d.name_hint.as_ref().is_some_and(|h| {
                        let name = match h {
                            dexrs_ast::NameHint::Dex(sid) => s.get_string(*sid),
                            other => other.text(),
                        };
                        name.is_some_and(|n| n.ends_with("$delegate"))
                    })
                });
                if has_local_delegate {
                    log_once(
                        &mut m.kotlin_log,
                        "local delegated property",
                        KLog::Refused("no local delegated property AST node".into()),
                    );
                }
            }
        }
        false
    }
}

fn log_once(log: &mut Vec<(&'static str, KLog)>, pass: &'static str, entry: KLog) {
    if !log.iter().any(|(p, e)| *p == pass && *e == entry) {
        log.push((pass, entry));
    }
}
