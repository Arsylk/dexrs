//! `docs/KOTLIN.md` §4.9, Properties and accessors: all 8 rows plus primary constructor and
//! property-initialiser folding (§3.2).

use std::collections::{BTreeMap, BTreeSet};

use dexrs_ast::{
    CtorKind, Expr, ExprKind, HideKind, JBinOp, JType, JUnOp, JvmAnnotation, KClassKind, KFlags,
    KInit, KLocal, KLog, KModifiers, KParam, KType, KVisibility, KotlinHide, Literal, LocalId,
    LocalRole, MemberAst, MemberKey, MethodAst, MethodKind, Modality, NameHint, PrimaryCtor,
    PropRef, PropertyAst, PropertyId, Stmt, Tier, UnitAst,
};
use dexrs_idioms::{IdiomTarget, Pass, UnitFacts, hide, walk};
use dexrs_ir::{Fuel, InvokeKind, InvokeTarget};
use dexrs_model::{ClassId, FieldId, MethodId, Prim, Program, TypeId};

use super::metadata::km_ast::{
    OverrideCache, class_km_properties, class_tp_scope, count_local_in_expr, count_local_in_stmts,
    ensure_class_kotlin, expr_uses_only_locals, find_property_slot, hidden_by, insert_property_at,
    is_kotlin_class_in_kotlin_unit, km_modality, km_prop_index, km_to_ktype, km_visibility,
    merge_locals, planned_of, prop_id, remap_expr_locals, remap_stmts_locals,
    rewrite_all_unit_exprs_fuel, specialise_raw_collection_init, substitute_local_in_expr,
    target_property_slot_indexed,
};
use super::{KotlinRow, RowScope};
use crate::km::{KmClass, KmClassKind, KmProperty};
use crate::metadata::KotlinMetadata;
use crate::plan::facts::PropertyGroup;
use crate::plan::index::MemberDeclKind;
use crate::plan::runtime::RuntimeRole;
use crate::plan::{KotlinPlanned, KotlinProgram, shape};

static PROPERTY: PropertyPass = PropertyPass;
static CUSTOM_ACCESSOR: CustomAccessorPass = CustomAccessorPass;
static LATEINIT: LateinitPass = LateinitPass;
static CONST: ConstPass = ConstPass;
static JVM_FIELD: JvmFieldPass = JvmFieldPass;
static TOP_LEVEL_PROPERTY: TopLevelPropertyPass = TopLevelPropertyPass;
static ANNOTATIONS: AnnotationsPass = AnnotationsPass;
static JAVA_PROPERTY_SYNTAX: JavaPropertySyntaxPass = JavaPropertySyntaxPass;

/// This section's rows, in the order of `docs/KOTLIN.md` §4.9's table.
pub(crate) static ROWS: &[KotlinRow] = &[
    KotlinRow::late(&PROPERTY, RowScope::Class, "4.9"),
    KotlinRow::late(&CUSTOM_ACCESSOR, RowScope::Class, "4.9"),
    KotlinRow::late(&LATEINIT, RowScope::Class, "4.9"),
    KotlinRow::late(&CONST, RowScope::Class, "4.9"),
    KotlinRow::late(&JVM_FIELD, RowScope::Class, "4.9"),
    KotlinRow::late(&TOP_LEVEL_PROPERTY, RowScope::Class, "4.9"),
    KotlinRow::late(&ANNOTATIONS, RowScope::Class, "4.9"),
    KotlinRow::late(&JAVA_PROPERTY_SYNTAX, RowScope::Body, "4.9"),
];

// ---------------------------------------------------------------------------
// Shared property building helpers
// ---------------------------------------------------------------------------

fn is_facade_class(unit: &UnitAst, cid: ClassId) -> bool {
    unit.kotlin
        .as_ref()
        .and_then(|ku| ku.facade.as_ref())
        .is_some_and(|f| f.class == cid)
}

fn build_property_type(
    program: &Program<'_>,
    kp: &KotlinProgram,
    cid: ClassId,
    km_prop: &KmProperty,
    fallback: Option<&JType>,
) -> KType {
    let scope = class_tp_scope(program, kp, cid);
    km_to_ktype(
        program.symbols(),
        &scope,
        &km_prop.return_type,
        false,
        fallback,
    )
}

#[allow(
    clippy::too_many_arguments,
    reason = "builds Kotlin property modifiers from metadata and group"
)]
fn build_property_modifiers(
    program: &Program<'_>,
    kp: &KotlinProgram,
    class_ty: TypeId,
    is_iface: bool,
    km_prop: &KmProperty,
    group: &PropertyGroup,
    overrides_cache: &mut OverrideCache,
    fuel: &mut Fuel,
) -> KModifiers {
    let mut flags = KFlags::NONE;
    if km_prop.flags.is_const() {
        flags = flags.with(KFlags::CONST);
    }
    if km_prop.flags.is_lateinit() {
        flags = flags.with(KFlags::LATEINIT);
    }
    if km_prop.flags.is_external() {
        flags = flags.with(KFlags::EXTERNAL);
    }
    let overrides = group
        .getter
        .is_some_and(|g| overrides_cache.is_override_method(program, kp, class_ty, g, fuel));
    if overrides {
        flags = flags.with(KFlags::OVERRIDE);
    }
    let visibility = km_visibility(km_prop.flags.visibility());
    let mut modality = km_modality(km_prop.flags.modality());
    if is_iface && modality == Modality::Final && visibility != KVisibility::Private {
        modality = if group.getter.is_some() {
            Modality::Open
        } else {
            Modality::Abstract
        };
    }
    let mut jvm = Vec::new();
    if let Some(fid) = group.field {
        if let Some((cd, idx)) = program.field_def(fid) {
            if let Some(fd) = cd.fields.get(idx) {
                if fd.access.is_volatile() {
                    jvm.push(JvmAnnotation::Volatile);
                }
                if fd.access.is_transient() {
                    jvm.push(JvmAnnotation::Transient);
                }
            }
        }
    }
    KModifiers {
        visibility,
        modality,
        flags,
        jvm,
    }
}

fn compute_setter_access(km_prop: &KmProperty) -> Option<KVisibility> {
    if !km_prop.flags.is_var() {
        return None;
    }
    let prop_vis = km_visibility(km_prop.flags.visibility());
    let set_vis = km_prop
        .setter
        .as_ref()
        .and_then(|s| s.flags.visibility())
        .map(|v| km_visibility(Some(v)));
    set_vis.filter(|&sv| sv != prop_vis)
}

fn fallback_jtype_of_group(unit: &UnitAst, group: &PropertyGroup) -> Option<JType> {
    if let Some(f) = group.field {
        if let Some((_, fa)) = unit.field(f) {
            return Some(fa.ty.clone());
        }
    }
    if let Some(g) = group.getter {
        if let Some((_, ma)) = unit.method(g) {
            if !ma.ret.is_void() {
                return Some(ma.ret.clone());
            }
        }
    }
    None
}

fn hide_property_members(
    unit: &mut UnitAst,
    cid: ClassId,
    pid: PropertyId,
    field: Option<FieldId>,
    getter: Option<MethodId>,
    setter: Option<MethodId>,
) -> bool {
    let mut changed = false;
    let reason = hidden_by(
        HideKind::Kotlin(KotlinHide::Accessor(pid)),
        MemberKey::Class(cid),
    );
    if let Some(f) = field {
        changed |= hide::hide(unit, MemberKey::Field(f), reason.clone());
    }
    if let Some(g) = getter {
        changed |= hide::hide(unit, MemberKey::Method(g), reason.clone());
    }
    if let Some(s) = setter {
        changed |= hide::hide(unit, MemberKey::Method(s), reason);
    }
    changed
}

/// Checks whether method `m` is a default property getter returning `field` (either `this.f`,
/// `C.f`, or a companion `$cp` accessor call).
fn is_default_getter(m: &MethodAst, field: Option<FieldId>, program: &Program<'_>) -> bool {
    if m.has_no_body() {
        return true;
    }
    if !m.params.is_empty() || m.tier >= Tier::Listing {
        return false;
    }
    let Some(expected) = field else {
        return false;
    };
    let stmts: Vec<&Stmt> = m
        .body
        .stmts
        .iter()
        .filter(|s| !matches!(s, Stmt::Comment(_)))
        .collect();
    let [Stmt::Return(Some(e))] = stmts.as_slice() else {
        return false;
    };
    let field_ty = program.symbols().field(expected).ty;
    let mut inner = e;
    while let ExprKind::Cast { ty, e: sub } = &inner.kind {
        if ty.class_id() == Some(field_ty) {
            inner = sub;
        } else {
            break;
        }
    }
    match &inner.kind {
        ExprKind::Field {
            obj: None,
            field: f,
        } => *f == expected,
        ExprKind::Field {
            obj: Some(o),
            field: f,
        } => *f == expected && matches!(o.kind, ExprKind::This),
        ExprKind::Call {
            recv: None,
            target: InvokeTarget::Method(cm),
            kind: InvokeKind::Static,
            args,
            ..
        } if args.is_empty() => {
            // Companion `$cp` getter (`Outer.access$getX$cp()`).
            let name = shape::name(program, *cm);
            name.starts_with("access$get") && name.ends_with("$cp")
        }
        _ => false,
    }
}

/// Checks whether method `m` is a default property setter assigning `param 0` to `field`
/// (allowing a leading parameter null-check).
fn is_default_setter(
    m: &MethodAst,
    field: Option<FieldId>,
    program: &Program<'_>,
    kp: &KotlinProgram,
) -> bool {
    if m.has_no_body() {
        return true;
    }
    if m.params.len() != 1 || m.tier >= Tier::Listing {
        return false;
    }
    let Some(expected) = field else {
        return false;
    };
    let Some(p0) = m.params.first().map(|p| p.local) else {
        return false;
    };
    let stmts: Vec<&Stmt> = m
        .body
        .stmts
        .iter()
        .filter(|s| {
            !matches!(s, Stmt::Comment(_) | Stmt::Return(None))
                && !is_param_null_check_stmt(s, p0, program, kp)
        })
        .collect();
    let [Stmt::Expr(e)] = stmts.as_slice() else {
        return false;
    };
    match &e.kind {
        ExprKind::Assign {
            target,
            op: None,
            value,
        } => {
            let lhs_ok = match &target.kind {
                ExprKind::Field {
                    obj: None,
                    field: f,
                } => *f == expected,
                ExprKind::Field {
                    obj: Some(o),
                    field: f,
                } => *f == expected && matches!(o.kind, ExprKind::This),
                _ => false,
            };
            lhs_ok && matches!(value.kind, ExprKind::Local(l) if l == p0)
        }
        ExprKind::Call {
            recv: None,
            target: InvokeTarget::Method(cm),
            kind: InvokeKind::Static,
            args,
            ..
        } if args.len() == 1 => {
            let name = shape::name(program, *cm);
            name.starts_with("access$set")
                && name.ends_with("$cp")
                && args
                    .first()
                    .is_some_and(|a| matches!(a.kind, ExprKind::Local(l) if l == p0))
        }
        _ => false,
    }
}

/// Checks whether statement `s` is a parameter null-check (`checkNotNullParameter(p, ..)` or
/// R8's unused `p.getClass()`).
fn is_param_null_check_stmt(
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

/// Checks whether `stmts` contains any read or write of backing field `fid`.
fn stmts_reference_field(stmts: &[Stmt], fid: FieldId) -> bool {
    let mut hit = false;
    let w = walk::for_each_expr(stmts, &mut |e| {
        if matches!(e.kind, ExprKind::Field { field, .. } if field == fid) {
            hit = true;
        }
    });
    hit || w.truncated
}

/// The accessor `body` with every access of backing field `f` rewritten to `field`
/// ([`ExprKind::BackingField`], `docs/KOTLIN.md` §4.9): `this.f` for an instance field, the
/// static `f` for a static one. `None` (refuse) when `body` reaches `f` another way (another
/// receiver), the walk is truncated, or `f` is read outside the property's accessors or
/// written outside them and the constructors of its class (a direct field access elsewhere
/// has no Kotlin form once the accessors are custom; [`backing_field_ctor_init`] judges the
/// constructor writes).
fn backing_field_body(
    program: &Program<'_>,
    body: &dexrs_ast::Body,
    f: FieldId,
    group: &PropertyGroup,
) -> Option<dexrs_ast::Body> {
    let (cd, idx) = program.field_def(f)?;
    let is_static = cd.fields.get(idx)?.access.is_static();
    let owner = cd.ty;
    let in_accessor = |m: MethodId| Some(m) == group.getter || Some(m) == group.setter;
    if !program.field_reads(f).all(|s| in_accessor(s.method)) {
        return None;
    }
    let writes_ok = program.field_writes(f).all(|s| {
        in_accessor(s.method)
            || (!is_static
                && program.symbols().method(s.method).class == owner
                && shape::name(program, s.method) == "<init>")
    });
    if !writes_ok {
        return None;
    }
    let mut b = body.clone();
    let mut ok = true;
    let r = walk::rewrite_exprs(&mut b.stmts, |e| {
        if let ExprKind::Field { obj, field } = &e.kind {
            if *field == f {
                let on_this = match obj {
                    None => is_static,
                    Some(o) => !is_static && matches!(o.kind, ExprKind::This),
                };
                if on_this {
                    e.kind = ExprKind::BackingField;
                    return true;
                }
                ok = false;
            }
        }
        false
    });
    (ok && !r.walked.truncated).then_some(b)
}

/// Whether the getter or setter body of `p` uses its backing field (`field`).
fn uses_backing_field(p: &PropertyAst) -> bool {
    bodies_use_backing_field(p.get_body.as_ref(), p.set_body.as_ref())
}

/// Whether accessor bodies `get` or `set` use the backing field (`field`); `true` when a
/// walk is truncated.
fn bodies_use_backing_field(get: Option<&dexrs_ast::Body>, set: Option<&dexrs_ast::Body>) -> bool {
    [get, set].into_iter().flatten().any(|b| {
        let mut hit = false;
        let w = walk::for_each_expr(&b.stmts, &mut |e| {
            hit |= matches!(e.kind, ExprKind::BackingField);
        });
        hit || w.truncated
    })
}

/// The initialiser of a property whose accessors use backing field `f` of class `c`
/// (instance field), from the constructor stores of `f`: `Ok(None)` when no constructor
/// stores it. A store is exact only once the primary constructor folded (an earlier round)
/// and absorbed it as the literal initialiser of the still-unfolded field, with no `init`
/// block and only literal or parameter initialisers in the class, so the property's
/// initialiser runs in an order nothing observes (a store left in a constructor or an `init`
/// block would print as a write through the custom setter), and with no call of the accessors
/// from another unit (which cannot see that). `Err(true)` refuses, `Err(false)` waits for the
/// primary constructor.
fn backing_field_ctor_init(
    program: &Program<'_>,
    plan: &dexrs_idioms::Plan,
    unit: dexrs_idioms::UnitId,
    c: &dexrs_ast::ClassAst,
    f: FieldId,
    group: &PropertyGroup,
) -> Result<Option<Expr>, bool> {
    let in_accessor = |m: MethodId| Some(m) == group.getter || Some(m) == group.setter;
    let ctor_writers: BTreeSet<MethodId> = program
        .field_writes(f)
        .map(|s| s.method)
        .filter(|&m| !in_accessor(m))
        .collect();
    if ctor_writers.is_empty() {
        return Ok(None);
    }
    // Another unit sees the property only without constructor stores
    // (`cross_unit_property_will_fold`), so its calls of the accessors must stay in this unit.
    let external = [group.getter, group.setter]
        .into_iter()
        .flatten()
        .any(|acc| {
            program.xrefs_to_method(acc).iter().any(|site| {
                program
                    .method_def(site.method)
                    .is_none_or(|(cd, _)| plan.unit_of(cd.id) != Some(unit))
            })
        });
    if external {
        return Err(true);
    }
    let Some(kd) = c.kotlin.as_deref() else {
        return Err(false);
    };
    let Some(primary) = &kd.primary else {
        return Err(false);
    };
    if ctor_writers.iter().any(|&m| m != primary.ctor)
        || kd.init_order.iter().any(|i| matches!(i, KInit::Block(_)))
        || kd.properties.iter().any(|p| {
            p.init
                .as_ref()
                .is_some_and(|e| !matches!(e.kind, ExprKind::Lit(_) | ExprKind::Local(_)))
                || p.delegate.is_some()
        })
    {
        return Err(true);
    }
    let init = c.members.iter().find_map(|m| match m {
        MemberAst::Field(fa) if fa.id == f && fa.hidden.is_none() => Some(fa.init.as_ref()),
        _ => None,
    });
    match init {
        Some(Some(e)) if matches!(e.kind, ExprKind::Lit(_)) => Ok(Some(e.clone())),
        _ => Err(true),
    }
}

/// Whether an accessor of `km_prop` is `native` although the property is not `external`: a packer
/// moved its body into native code, which the metadata does not say. Such a property has no
/// property form (a `val x` with a default accessor would read the field instead of calling it),
/// so its accessors stay plain `external fun`s.
pub(crate) fn has_native_accessor(
    program: &Program<'_>,
    km_prop: &KmProperty,
    group: &PropertyGroup,
) -> bool {
    !km_prop.flags.is_external()
        && [group.getter, group.setter].into_iter().flatten().any(|m| {
            program
                .method_def(m)
                .and_then(|(cd, i)| cd.methods.get(i))
                .is_some_and(|md| md.access.is_native())
        })
}

/// Whether any resolved accessor (getter or setter) of `km_prop` on `cid` is native
/// ([`has_native_accessor`]), or was renamed by R8 to a JVM name that cannot be produced via
/// `@get:JvmName`/`@set:JvmName`, and must stay as a plain `fun <jvm_name>(...)`.
fn property_accessor_requires_plain_fn(
    program: &Program<'_>,
    kp: &KotlinProgram,
    cid: ClassId,
    km_prop: &KmProperty,
    group: &PropertyGroup,
) -> bool {
    if has_native_accessor(program, km_prop, group) {
        return true;
    }
    let Some(def) = program.get_class_by_id(cid) else {
        return false;
    };
    let unit_mod = match kp.metadata(cid).map(|m| &m.metadata) {
        Some(KotlinMetadata::Class(kc)) if !kc.module_name.is_empty() => kc.module_name.as_str(),
        _ => crate::DEFAULT_MODULE_NAME,
    };
    if let Some(gm) = group.getter {
        let vis = km_prop
            .getter
            .flags
            .visibility()
            .or_else(|| km_prop.flags.visibility());
        let mo = km_prop.getter.flags.modality();
        if crate::plan::languages::accessor_jvm_name_requires_plain_fn(
            program,
            def,
            gm,
            &km_prop.name,
            false,
            vis,
            mo,
            unit_mod,
        ) {
            return true;
        }
    }
    if let Some(sm) = group.setter {
        let vis = km_prop
            .setter
            .as_ref()
            .and_then(|s| s.flags.visibility())
            .or_else(|| km_prop.flags.visibility());
        let mo = km_prop
            .setter
            .as_ref()
            .map_or_else(|| km_prop.flags.modality(), |s| s.flags.modality());
        if crate::plan::languages::accessor_jvm_name_requires_plain_fn(
            program,
            def,
            sm,
            &km_prop.name,
            true,
            vis,
            mo,
            unit_mod,
        ) {
            return true;
        }
    }
    false
}

/// Exactness check for direct field reads and writes on a default-accessor Kotlin property
/// (`docs/KOTLIN.md` §4.9):
/// - `val` properties may only be written in `<init>`, `<clinit>`, or `access$set*`.
/// - `Final` `var` properties with default setters may also be written directly via `putfield`
///   from methods of their own class (or companion outer class), matching kotlinc 2.4.21.
/// - Non-`Final` (`open`/`abstract`) properties must not be directly read via `getfield` or
///   written via `putfield` outside their getter/setter/`<init>`/`<clinit>`/`access$*`, since
///   direct field access bypasses subclass overrides.
fn property_field_access_ok(
    program: &Program<'_>,
    kp: &KotlinProgram,
    cid: ClassId,
    km_prop: &KmProperty,
    group: &PropertyGroup,
    fid: FieldId,
) -> bool {
    let is_var = km_prop.flags.is_var();
    let modality = km_modality(km_prop.flags.modality());
    let is_final = modality == Modality::Final;
    let is_private = km_visibility(km_prop.flags.visibility()) == KVisibility::Private;
    let is_private_set = is_var
        && group.setter.is_none()
        && compute_setter_access(km_prop) == Some(KVisibility::Private);
    let comp_outer = kp.facts().companions().get(&cid).copied();

    let writes_ok = program.field_writes(fid).all(|site| {
        Some(site.method) == group.setter
            || program.method_def(site.method).is_some_and(|(cd, _)| {
                let in_owner = cd.id == cid || Some(cd.id) == comp_outer;
                if !in_owner {
                    return false;
                }
                let mname = shape::name(program, site.method);
                if mname == "<init>" || mname == "<clinit>" || mname.starts_with("access$set") {
                    return true;
                }
                if !is_var {
                    return false;
                }
                if is_final || is_private || is_private_set {
                    return true;
                }
                // Same-class delegated-property setter (`by this::x`).
                cd.id == cid
                    && kp.decl_of_method(site.method).is_some_and(|d| {
                        d.class == cid
                            && matches!(d.kind, MemberDeclKind::Setter(_))
                            && kp
                                .index()
                                .property(d)
                                .is_some_and(|p| p.flags.is_delegated())
                    })
            })
    });
    if !writes_ok {
        return false;
    }

    // For `open` / `abstract` properties, a direct `getfield` read in another method bypasses
    // subclass overrides (KOTLIN §4.9).
    if !is_final {
        let reads_ok = program.field_reads(fid).all(|site| {
            Some(site.method) == group.getter
                || program.method_def(site.method).is_some_and(|(cd, _)| {
                    let in_owner = cd.id == cid || Some(cd.id) == comp_outer;
                    if !in_owner {
                        return false;
                    }
                    let mname = shape::name(program, site.method);
                    mname == "<init>" || mname == "<clinit>" || mname.starts_with("access$get")
                })
        });
        if !reads_ok {
            return false;
        }
    }
    true
}

// ---------------------------------------------------------------------------
// Row 1: `property` (+ primary constructor & property-call rewriting)
// ---------------------------------------------------------------------------

struct PropertyPass;

impl Pass for PropertyPass {
    fn name(&self) -> &'static str {
        "property"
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
            .filter(|c| c.hidden.is_none() && !is_facade_class(unit, c.id))
            .map(|c| c.id)
            .collect();

        for &cid in &class_ids {
            if fuel.consume(1).is_err() {
                return changed;
            }
            let Some(KotlinMetadata::Class(kc)) = kp.metadata(cid).map(|m| &m.metadata) else {
                continue;
            };
            // Value classes and annotation classes are handled by their own forms.
            if kc.flags.is_value() || kc.flags.kind() == Some(KmClassKind::AnnotationClass) {
                continue;
            }
            let prop_idx_map = km_prop_index(&kc.properties);
            let groups = kp.facts().property_groups(cid);
            let is_iface = unit.class(cid).is_some_and(|c| c.kind.is_interface());
            let class_ty = unit.class(cid).map_or(TypeId(0), |c| c.ty);

            for (i, km_prop) in kc.properties.iter().enumerate() {
                if fuel.consume(1).is_err() {
                    return changed;
                }
                if km_prop.flags.is_delegated()
                    || km_prop.flags.is_lateinit()
                    || km_prop.flags.is_const()
                    || km_prop.receiver_parameter_type.is_some()
                    || !km_prop.context_parameters.is_empty()
                {
                    continue;
                }
                let Some(group) = groups.get(i) else {
                    continue;
                };
                if (km_prop.getter.flags.is_not_default() && group.getter.is_some())
                    || (km_prop
                        .setter
                        .as_ref()
                        .is_some_and(|s| s.flags.is_not_default())
                        && group.setter.is_some())
                {
                    continue;
                }
                // `@JvmField` (public/protected field with no accessors) is handled by `@JvmField`.
                if group.getter.is_none()
                    && group.setter.is_none()
                    && group.field.is_some_and(|f| {
                        unit.field(f).is_some_and(|(_, fa)| {
                            fa.access.is_public() || fa.access.is_protected()
                        })
                    })
                {
                    continue;
                }
                // Must have at least one member in the program (avoid phantom stripped properties).
                if group.field.is_none() && group.getter.is_none() && group.setter.is_none() {
                    continue;
                }
                // If an accessor is native, or was renamed by R8 to a JVM name that cannot carry
                // `@JvmName` (`open`/`abstract`/`override`/interface), do NOT fold that accessor
                // into a Kotlin property: leave the getter/setter as a plain
                // `fun <jvm_name>(...)`.
                // For a `data class` property with a backing field, fold ONLY the backing field
                // as `private val`/`var` (no accessor hidden) so `data class` still folds cleanly;
                // the same for a native accessor, which keeps the field's source name.
                let plain_fn_accessor =
                    property_accessor_requires_plain_fn(program, kp, cid, km_prop, group);
                let field_only = kc.flags.is_data() || has_native_accessor(program, km_prop, group);
                if plain_fn_accessor && (!field_only || group.field.is_none()) {
                    continue;
                }
                // Already folded?
                if unit
                    .class(cid)
                    .and_then(|c| c.kotlin.as_deref())
                    .is_some_and(|kd| {
                        find_property_slot(kd, &km_prop.name, group.field, group.getter).is_some()
                    })
                {
                    continue;
                }
                // Verify default accessor shapes.
                if let Some(gm) = group.getter {
                    let ok = unit
                        .method(gm)
                        .is_some_and(|(_, m)| is_default_getter(m, group.field, program));
                    if !ok {
                        continue;
                    }
                }
                if let Some(sm) = group.setter {
                    let ok = unit
                        .method(sm)
                        .is_some_and(|(_, m)| is_default_setter(m, group.field, program, kp));
                    if !ok {
                        continue;
                    }
                }
                if let Some(fid) = group.field {
                    if !property_field_access_ok(program, kp, cid, km_prop, group, fid) {
                        continue;
                    }
                }

                let fb = fallback_jtype_of_group(unit, group);
                let ty = build_property_type(program, kp, cid, km_prop, fb.as_ref());
                let mut modifiers = build_property_modifiers(
                    program,
                    kp,
                    class_ty,
                    is_iface,
                    km_prop,
                    group,
                    &mut overrides_cache,
                    fuel,
                );
                let (folded_getter, folded_setter, setter_access) = if plain_fn_accessor {
                    // Keep the native or R8-renamed accessors as plain methods and declare the
                    // backing field as a `private` final property (generates no accessor).
                    modifiers.visibility = KVisibility::Private;
                    modifiers.modality = Modality::Final;
                    modifiers.flags = KFlags::NONE;
                    (None, None, None)
                } else {
                    (group.getter, group.setter, compute_setter_access(km_prop))
                };

                let prop_ast = PropertyAst {
                    name: km_prop.name.as_str().into(),
                    ty,
                    mutable: km_prop.flags.is_var(),
                    field: group.field,
                    getter: folded_getter,
                    setter: folded_setter,
                    setter_access,
                    lateinit: false,
                    constant: false,
                    jvm_field: false,
                    init: None,
                    delegate: None,
                    get_body: None,
                    set_body: None,
                    annotations: Vec::new(),
                    modifiers,
                };

                let pos = {
                    let Some(c) = unit.class_mut(cid) else {
                        continue;
                    };
                    let kd = ensure_class_kotlin(program, kp, c, KClassKind::Class);
                    target_property_slot_indexed(kd, &prop_idx_map, i)
                };
                let idx = insert_property_at(unit, cid, pos, prop_ast, fuel);
                let pid = prop_id(cid, idx);
                hide_property_members(unit, cid, pid, group.field, folded_getter, folded_setter);
                if let Some(c) = unit.class_mut(cid) {
                    c.kotlin_log.push(("property", KLog::Rewrite));
                }
                changed = true;
            }
        }

        // Rewrite Kotlin property getter/setter calls across the unit into `PropertyRead`.
        changed |= rewrite_kotlin_property_calls(unit, facts, planned, fuel);
        changed
    }
}

/// Folds a class's primary constructor into `KotlinClassDecl::primary`, linking constructor
/// parameters to `val`/`var` properties and moving remaining statements into `prop.init` /
/// `init_order`.
fn fold_primary_constructor(
    unit: &mut UnitAst,
    facts: &UnitFacts<'_>,
    kp: &KotlinProgram,
    cid: ClassId,
    kc: &KmClass,
) -> bool {
    let program = facts.program;
    // Objects, companions, interfaces, annotations, and value classes do not use this path.
    if matches!(
        kc.flags.kind(),
        Some(
            KmClassKind::Interface
                | KmClassKind::AnnotationClass
                | KmClassKind::Object
                | KmClassKind::CompanionObject
                | KmClassKind::EnumEntry
        )
    ) || kc.flags.is_value()
    {
        return false;
    }
    // Already built?
    if unit
        .class(cid)
        .and_then(|c| c.kotlin.as_deref())
        .is_some_and(|kd| kd.primary.is_some())
    {
        return false;
    }

    // Find primary constructor in metadata.
    let Some((km_ctor_idx, km_ctor)) = kc
        .constructors
        .iter()
        .enumerate()
        .find(|(_, k)| !k.flags.is_secondary())
    else {
        return false;
    };

    // Resolve primary constructor to its `MethodAst` in `unit`.
    // First try exact `MemberDeclKind::Constructor(km_ctor_idx)`. If a value-class parameter
    // caused `km_ctor.signature` to include a trailing `DefaultConstructorMarker` (stripped by R8),
    // fall back to the unique non-synthetic constructor matching `km_ctor.value_parameters.len()`.
    let primary_mid = unit.class(cid).and_then(|c| {
        let exact = c
            .methods()
            .find(|m| {
                m.kind == MethodKind::Constructor
                    && m.hidden.is_none()
                    && kp.decl_of_method(m.id).is_some_and(|d| {
                        d.class == cid && d.kind == MemberDeclKind::Constructor(km_ctor_idx as u32)
                    })
            })
            .map(|m| m.id);
        if exact.is_some() {
            return exact;
        }
        let matching: Vec<MethodId> = c
            .methods()
            .filter(|m| {
                m.kind == MethodKind::Constructor
                    && m.hidden.is_none()
                    && !m.access.is_synthetic()
                    && m.params.len() == km_ctor.value_parameters.len()
            })
            .map(|m| m.id)
            .collect();
        if let [only] = matching.as_slice() {
            Some(*only)
        } else {
            None
        }
    });
    let Some(primary_mid) = primary_mid else {
        return false;
    };

    // Primary constructor must be at tier 1 or 2 (`docs/KOTLIN.md` §6.1: failed primary prints
    // all constructors as secondary).
    let (ctor_tier, ctor_params_len, ctor_has_code, other_ctors_delegate_to_this) = {
        let Some(c) = unit.class(cid) else {
            return false;
        };
        let Some(ctor) = c.methods().find(|m| m.id == primary_mid) else {
            return false;
        };
        // Check every other non-hidden, non-synthetic constructor delegates via `this(...)`.
        let others_ok = c.methods().all(|m| {
            if m.kind != MethodKind::Constructor
                || m.id == primary_mid
                || m.hidden.is_some()
                || m.access.is_synthetic()
            {
                return true;
            }
            m.body.stmts.iter().any(|st| {
                matches!(
                    st,
                    Stmt::CtorCall {
                        kind: CtorKind::This,
                        ..
                    }
                )
            })
        });
        (ctor.tier, ctor.params.len(), !ctor.has_no_body(), others_ok)
    };
    // A constructor printed for a superclass constructor the program runs on the class
    // (`docs/DECOMPILE.md` §9) calls `super(..)`, which no secondary constructor may do
    // beside a primary one.
    let other_ctors_delegate_to_this =
        other_ctors_delegate_to_this && facts.plan.passed_ctors(cid).is_empty();
    if ctor_tier >= Tier::Listing || !ctor_has_code || !other_ctors_delegate_to_this {
        return false;
    }

    // Parameter count must match `km_ctor.value_parameters` (after COMMON stripped enum/inner
    // synthetic params).
    if ctor_params_len != km_ctor.value_parameters.len() {
        return false;
    }

    // Inspect constructor statements: before `CtorCall`, only comments and param null-checks are
    // allowed (Kotlin forbids statements before `super(...)`).
    let Some(ctor_clone) = unit
        .class(cid)
        .and_then(|c| c.methods().find(|m| m.id == primary_mid))
        .cloned()
    else {
        return false;
    };
    let Some(ctor_call_pos) = ctor_clone
        .body
        .stmts
        .iter()
        .position(|s| matches!(s, Stmt::CtorCall { .. }))
    else {
        return false;
    };
    let param_locals: BTreeSet<LocalId> = ctor_clone.params.iter().map(|p| p.local).collect();
    for st in ctor_clone.body.stmts.get(..ctor_call_pos).unwrap_or(&[]) {
        if matches!(st, Stmt::Comment(_)) {
            continue;
        }
        let is_param_check = param_locals
            .iter()
            .any(|&pl| is_param_null_check_stmt(st, pl, program, kp));
        if !is_param_check {
            return false;
        }
    }

    let (super_kind, super_outer, super_args) = match ctor_clone.body.stmts.get(ctor_call_pos) {
        Some(Stmt::CtorCall {
            kind, outer, args, ..
        }) => (*kind, outer.is_some(), args.clone()),
        _ => return false,
    };
    if super_kind != CtorKind::Super || super_outer {
        return false;
    }

    // Validate `super(...)` arguments and constructor parameter indices BEFORE calling
    // `ensure_class_kotlin` / `merge_locals` so a refusal never leaks phantom locals into
    // `kd.locals` across fixpoint rounds.
    if !super_args
        .iter()
        .all(|a| expr_uses_only_locals(a, &param_locals))
    {
        return false;
    }
    if ctor_clone.params.len() != km_ctor.value_parameters.len()
        || ctor_clone
            .params
            .iter()
            .any(|jp| jp.local.index() >= ctor_clone.body.locals.len())
    {
        return false;
    }

    let s = program.symbols();
    let scope = class_tp_scope(program, kp, cid);
    let mut after_stmts: Vec<Stmt> = ctor_clone
        .body
        .stmts
        .get(ctor_call_pos + 1..)
        .unwrap_or(&[])
        .to_vec();
    while matches!(after_stmts.last(), Some(Stmt::Return(None))) {
        after_stmts.pop();
    }

    // Merge ctor locals into `kd.locals` and remap (cannot fail after pre-validation above).
    let Some(c) = unit.class_mut(cid) else {
        return false;
    };
    let is_enum = c.kind == dexrs_ast::JClassKind::Enum;
    let super_is_object = c
        .superclass
        .as_ref()
        .is_none_or(|sup| sup.class_id() == Some(program.object_type()));
    let unfolded_fields: BTreeSet<FieldId> = c
        .members
        .iter()
        .filter_map(|mem| match mem {
            MemberAst::Field(f)
                if f.hidden.is_none() && !f.access.is_static() && f.init.is_none() =>
            {
                Some(f.id)
            }
            _ => None,
        })
        .collect();
    let kd = ensure_class_kotlin(program, kp, c, KClassKind::Class);
    let map = merge_locals(&mut kd.locals, &ctor_clone.body.locals);

    let mut remapped_super_args = super_args;
    for a in &mut remapped_super_args {
        remap_expr_locals(a, &map);
    }
    remap_stmts_locals(&mut after_stmts, &map);

    // Build `KParam` list for `PrimaryCtor`.
    let mut kparams: Vec<KParam> = Vec::with_capacity(km_ctor.value_parameters.len());
    let mut allowed_params: BTreeSet<LocalId> = BTreeSet::new();
    for (i, vp) in km_ctor.value_parameters.iter().enumerate() {
        let Some(jp) = ctor_clone.params.get(i) else {
            return false;
        };
        let Some(&new_loc) = map.get(jp.local.index()) else {
            return false;
        };
        let fb = kd.locals.get(new_loc.index()).map(|d| d.ty.clone());
        let (vararg, kty) = if let Some(elem) = &vp.vararg_element_type {
            let elem_fb = match &fb {
                Some(JType::Array(e)) => Some((**e).clone()),
                _ => None,
            };
            (true, km_to_ktype(s, &scope, elem, false, elem_fb.as_ref()))
        } else {
            (false, km_to_ktype(s, &scope, &vp.type_, false, fb.as_ref()))
        };
        if let Some(ld) = kd.locals.get_mut(new_loc.index()) {
            ld.role = LocalRole::Param;
            if !vp.name.is_empty() {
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
        allowed_params.insert(new_loc);
        kparams.push(KParam {
            local: new_loc,
            name: vp.name.as_str().into(),
            ty: kty,
            default: None,
            vararg,
        });
    }

    let delegation = if !is_enum && (!super_is_object || !remapped_super_args.is_empty()) {
        Some(remapped_super_args)
    } else {
        None
    };

    // Match statements in `after_stmts` against folded properties of `cid`.
    let prop_by_field: BTreeMap<FieldId, usize> = kd
        .properties
        .iter()
        .enumerate()
        .filter(|(_, p)| p.init.is_none() && p.delegate.is_none() && !p.lateinit && !p.constant)
        .filter_map(|(i, p)| p.field.map(|f| (f, i)))
        .collect();
    let param_index_by_local: BTreeMap<LocalId, usize> = kparams
        .iter()
        .enumerate()
        .map(|(i, p)| (p.local, i))
        .collect();

    let mut prop_links: Vec<Option<u32>> = vec![None; kparams.len()];
    let mut linked_props: BTreeSet<usize> = BTreeSet::new();
    let mut current_init: Vec<Stmt> = Vec::new();
    let mut unfolded_field_inits: Vec<(FieldId, Expr)> = Vec::new();
    let mut i = 0usize;

    while i < after_stmts.len() {
        let Some(stmt) = after_stmts.get(i).cloned() else {
            break;
        };
        // Skip param null-checks inside body after `super()` too (if any).
        if allowed_params
            .iter()
            .any(|&pl| is_param_null_check_stmt(&stmt, pl, program, kp))
        {
            i += 1;
            continue;
        }
        if matches!(stmt, Stmt::Return(None)) {
            i += 1;
            continue;
        }
        if let Some((fid, mut rhs)) = extract_this_field_store(&stmt) {
            if let Some(&pi) = prop_by_field.get(&fid) {
                if !linked_props.contains(&pi)
                    && kd.properties.get(pi).is_some_and(|p| p.init.is_none())
                {
                    // Case 1: `this.f = param` (or `(T) param`) matching primary ctor parameter `j` by name.
                    if let ExprKind::Local(l) = &walk::strip_casts(&rhs).kind {
                        if let Some(&pj) = param_index_by_local.get(l) {
                            let same_name = kd.properties.get(pi).is_some_and(|p| {
                                kparams.get(pj).is_some_and(|kp| kp.name == p.name)
                            });
                            if same_name
                                && prop_links.get(pj).copied().flatten().is_none()
                                && current_init.is_empty()
                                && kd.init_order.is_empty()
                                && prop_links
                                    .get(pj + 1..)
                                    .is_none_or(|tail| tail.iter().all(Option::is_none))
                            {
                                if let Some(slot) = prop_links.get_mut(pj) {
                                    *slot = Some(u32::try_from(pi).unwrap_or(u32::MAX));
                                }
                                linked_props.insert(pi);
                                i += 1;
                                continue;
                            }
                        }
                    }

                    // Case 2: inline immediately preceding single-use temps if needed, rolling
                    // back only the popped suffix (at most 16 statements) on mismatch.
                    let rest_stmts = after_stmts.get(i + 1..).unwrap_or(&[]);
                    if !declares_for(&current_init, rest_stmts)
                        && inline_preceding_temps_if_closed(
                            &mut current_init,
                            &mut rhs,
                            rest_stmts,
                            &allowed_params,
                        )
                    {
                        if !current_init.is_empty() {
                            push_init_block_after_referenced_props(
                                kd,
                                &prop_by_field,
                                &linked_props,
                                std::mem::take(&mut current_init),
                            );
                        }
                        if let Some(p) = kd.properties.get_mut(pi) {
                            specialise_raw_collection_init(program, &mut rhs, &p.ty);
                            p.init = Some(rhs);
                        }
                        kd.init_order
                            .push(KInit::Property(u32::try_from(pi).unwrap_or(u32::MAX)));
                        linked_props.insert(pi);
                        i += 1;
                        continue;
                    }
                }
            } else if current_init.is_empty()
                && unfolded_fields.contains(&fid)
                && !unfolded_field_inits.iter().any(|(f, _)| *f == fid)
                && matches!(rhs.kind, ExprKind::Lit(_))
                && after_stmts.get(i + 1..).is_none_or(|rest| {
                    let mut rest_seen: BTreeSet<FieldId> =
                        unfolded_field_inits.iter().map(|(f, _)| *f).collect();
                    rest_seen.insert(fid);
                    rest.iter().all(|s| {
                        matches!(s, Stmt::Return(None))
                            || extract_this_field_store(s).is_some_and(|(rf, rrhs)| {
                                !prop_by_field.contains_key(&rf)
                                    && unfolded_fields.contains(&rf)
                                    && rest_seen.insert(rf)
                                    && matches!(rrhs.kind, ExprKind::Lit(_))
                            })
                    })
                })
            {
                // Unfolded `MemberAst::Field` (e.g. a refused custom-accessor backing field) prints
                // after `kd.init_order`: only move a pure literal initialiser onto the field itself
                // when no subsequent `init`/property statements would be reordered ahead of it.
                unfolded_field_inits.push((fid, rhs));
                i += 1;
                continue;
            }
        }
        current_init.push(stmt);
        i += 1;
    }
    if !current_init.is_empty() {
        push_init_block_after_referenced_props(kd, &prop_by_field, &linked_props, current_init);
    }

    // Ensure every non-primary, non-abstract backing-field property not initialised by `init_order`
    // gets its JVM default value when kotlinc/R8 omitted a zero/false/null store (e.g. `var puts = 0`).
    let mut assigned_in_init: BTreeSet<FieldId> = BTreeSet::new();
    for item in &kd.init_order {
        if let KInit::Block(ss) = item {
            let _ = walk::for_each_expr(ss, &mut |e| {
                if let ExprKind::Assign { target, .. } = &e.kind {
                    if let ExprKind::Field { field, .. } = &target.kind {
                        assigned_in_init.insert(*field);
                    }
                }
            });
        }
    }
    for (i, p) in kd.properties.iter_mut().enumerate() {
        if !linked_props.contains(&i)
            && p.field.is_some()
            && p.init.is_none()
            && p.delegate.is_none()
            && !p.lateinit
            && !p.constant
            && (p.get_body.is_none() || uses_backing_field(p))
            && p.modifiers.modality != Modality::Abstract
            && p.field.is_none_or(|f| !assigned_in_init.contains(&f))
        {
            if let Some(def) = default_expr_for_ktype(&p.ty) {
                p.init = Some(def);
            }
        }
    }

    kd.primary = Some(PrimaryCtor {
        ctor: primary_mid,
        visibility: km_visibility(km_ctor.flags.visibility()),
        params: kparams,
        property: prop_links,
        delegation,
        jvm: Vec::new(),
    });

    // Attach pure literal initialisers to unfolded `MemberAst::Field`s (avoids
    // `INITIALIZATION_BEFORE_DECLARATION` from `init {}` referencing a field printed later).
    if !unfolded_field_inits.is_empty() {
        if let Some(c) = unit.class_mut(cid) {
            for (fid, rhs) in unfolded_field_inits {
                for mem in &mut c.members {
                    if let MemberAst::Field(f) = mem {
                        if f.id == fid && f.hidden.is_none() {
                            f.init = Some(rhs);
                            break;
                        }
                    }
                }
            }
        }
    }

    // Hide the folded primary constructor method.
    hide::hide(
        unit,
        MemberKey::Method(primary_mid),
        hidden_by(HideKind::DefaultConstructor, MemberKey::Class(cid)),
    );
    true
}

/// Pushes `KInit::Property(pi)` for any non-primary property referenced by `block` that is not
/// yet in `kd.init_order`, then pushes `KInit::Block(block)` (prevents Kotlin's
/// `INITIALIZATION_BEFORE_DECLARATION` error).
fn push_init_block_after_referenced_props(
    kd: &mut dexrs_ast::KotlinClassDecl,
    prop_by_field: &BTreeMap<FieldId, usize>,
    linked_props: &BTreeSet<usize>,
    block: Vec<Stmt>,
) {
    let mut already_in_order: BTreeSet<usize> = BTreeSet::new();
    for item in &kd.init_order {
        if let KInit::Property(i) = item {
            already_in_order.insert(*i as usize);
        }
    }
    let mut referenced: BTreeSet<usize> = BTreeSet::new();
    let _ = walk::for_each_expr(&block, &mut |e| match &e.kind {
        ExprKind::Field { field, .. } => {
            if let Some(&pi) = prop_by_field.get(field) {
                referenced.insert(pi);
            }
        }
        ExprKind::PropertyRead {
            prop: PropRef::Kotlin(pid),
            ..
        } => {
            referenced.insert(pid.index as usize);
        }
        _ => {}
    });
    for pi in referenced {
        if !linked_props.contains(&pi)
            && !already_in_order.contains(&pi)
            && pi < kd.properties.len()
        {
            kd.init_order
                .push(KInit::Property(u32::try_from(pi).unwrap_or(u32::MAX)));
        }
    }
    kd.init_order.push(KInit::Block(block));
}

fn extract_this_field_store(stmt: &Stmt) -> Option<(FieldId, Expr)> {
    let Stmt::Expr(e) = stmt else {
        return None;
    };
    let ExprKind::Assign {
        target,
        op: None,
        value,
    } = &e.kind
    else {
        return None;
    };
    let ExprKind::Field {
        obj: Some(o),
        field,
    } = &target.kind
    else {
        return None;
    };
    if !matches!(o.kind, ExprKind::This) {
        return None;
    }
    Some((*field, (**value).clone()))
}

/// Inlines immediately preceding single-use `Stmt::Declare { local, init: Some(val) }` temps
/// from the end of `preceding` into `expr`, provided the temp is never used in `following`.
pub(crate) fn inline_preceding_temps(
    preceding: &mut Vec<Stmt>,
    expr: &mut Expr,
    following: &[Stmt],
) {
    for _ in 0..16 {
        let Some(Stmt::Declare {
            local,
            init: Some(val),
        }) = preceding.last()
        else {
            break;
        };
        let local = *local;
        let uses_in_expr = count_local_in_expr(expr, local).unwrap_or(2);
        let uses_after = count_local_in_stmts(following, local).unwrap_or(1);
        if uses_in_expr == 1 && uses_after == 0 {
            let val = val.clone();
            preceding.pop();
            substitute_local_in_expr(expr, local, &val);
        } else {
            break;
        }
    }
}

/// Whether `init`, the statements of an `init` block so far, declares a variable `rest` uses:
/// the block cannot end before them, so no property initialiser may stand between.
fn declares_for(init: &[Stmt], rest: &[Stmt]) -> bool {
    init.iter().any(|s| {
        matches!(s, Stmt::Declare { local, .. }
            if count_local_in_stmts(rest, *local) != Some(0))
    })
}

/// Like [`inline_preceding_temps`], but checks `expr_uses_only_locals(expr, allowed)` after
/// inlining and restores ONLY the popped suffix (at most 16 statements) on failure, avoiding
/// deep-cloning the entire `preceding` vector.
fn inline_preceding_temps_if_closed(
    preceding: &mut Vec<Stmt>,
    expr: &mut Expr,
    following: &[Stmt],
    allowed: &BTreeSet<LocalId>,
) -> bool {
    if expr_uses_only_locals(expr, allowed) {
        return true;
    }
    let mut popped: Vec<Stmt> = Vec::new();
    for _ in 0..16 {
        let Some(Stmt::Declare {
            local,
            init: Some(val),
        }) = preceding.last()
        else {
            break;
        };
        let local = *local;
        let uses_in_expr = count_local_in_expr(expr, local).unwrap_or(2);
        let uses_after = count_local_in_stmts(following, local).unwrap_or(1);
        if uses_in_expr == 1 && uses_after == 0 {
            let val = val.clone();
            if let Some(st) = preceding.pop() {
                popped.push(st);
            }
            substitute_local_in_expr(expr, local, &val);
            if expr_uses_only_locals(expr, allowed) {
                return true;
            }
        } else {
            break;
        }
    }
    // Roll back only the popped statements in original order.
    while let Some(st) = popped.pop() {
        preceding.push(st);
    }
    false
}

/// Checks whether a cross-unit Kotlin property `(cid, prop_idx, km_prop)` satisfies the exactness
/// preconditions required for its owning unit to fold it into a Kotlin property declaration
/// (excluding value classes, annotation classes, custom accessors referencing their backing field,
/// delegated properties failing delegate field checks, and regular properties failing field-access
/// checks).
fn cross_unit_property_will_fold(
    program: &Program<'_>,
    kp: &KotlinProgram,
    cid: ClassId,
    prop_idx: usize,
    km_prop: &KmProperty,
) -> bool {
    if km_prop.receiver_parameter_type.is_some()
        || !km_prop.context_parameters.is_empty()
        || km_prop.flags.is_const()
    {
        return false;
    }
    if let Some(KotlinMetadata::Class(kc)) = kp.metadata(cid).map(|m| &m.metadata) {
        if kc.flags.is_value() || kc.flags.kind() == Some(KmClassKind::AnnotationClass) {
            return false;
        }
    }
    let Some(group) = kp.facts().property_groups(cid).get(prop_idx) else {
        return false;
    };
    if group.field.is_none() && group.getter.is_none() && group.setter.is_none() {
        return false;
    }
    if has_native_accessor(program, km_prop, group) {
        return false;
    }
    if km_prop.flags.is_lateinit() {
        return group.field.is_some() && group.getter.is_some() && km_prop.flags.is_var();
    }

    if km_prop.flags.is_delegated() {
        if let Some(df) = group.field {
            if program.field_writes(df).count() > 1 {
                return false;
            }
            let allowed_readers: BTreeSet<MethodId> = [group.getter, group.setter, group.delegate]
                .into_iter()
                .flatten()
                .collect();
            let comp_outer = kp.facts().companions().get(&cid).copied();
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
                    return false;
                }
            }
            if let Some(gm) = group.getter {
                if !program.field_reads(df).any(|s| s.method == gm) {
                    return false;
                }
            }
            if let Some(sm) = group.setter {
                if !program.field_reads(df).any(|s| s.method == sm) {
                    return false;
                }
            }
            return true;
        }
        return group.delegate.is_some();
    }

    if property_accessor_requires_plain_fn(program, kp, cid, km_prop, group) {
        return false;
    }

    let custom_get = km_prop.getter.flags.is_not_default() && group.getter.is_some();
    let custom_set = km_prop
        .setter
        .as_ref()
        .is_some_and(|s| s.flags.is_not_default())
        && group.setter.is_some();
    if custom_get || custom_set {
        if let Some(fid) = group.field {
            let uses_field = |m: Option<MethodId>| {
                m.is_some_and(|m| {
                    program
                        .field_reads(fid)
                        .chain(program.field_writes(fid))
                        .any(|s| s.method == m)
                })
            };
            if (custom_get && uses_field(group.getter)) || (custom_set && uses_field(group.setter))
            {
                // `field` in the accessors (`backing_field_body`): the owner folds it seen from
                // another unit only without constructor stores (`backing_field_ctor_init`).
                let in_accessor = |m: MethodId| Some(m) == group.getter || Some(m) == group.setter;
                return program
                    .field_reads(fid)
                    .chain(program.field_writes(fid))
                    .all(|s| in_accessor(s.method));
            }
        }
        return true;
    }

    if let Some(fid) = group.field {
        if !property_field_access_ok(program, kp, cid, km_prop, group, fid) {
            return false;
        }
    }
    true
}

/// The property that `field` backs, when the property's own unit folds it and an access to the
/// field is an access to the property (no delegate, no custom accessor): what an access from
/// another unit prints by name.
#[must_use]
pub fn field_property(
    program: &Program<'_>,
    kp: &KotlinProgram,
    field: FieldId,
) -> Option<PropertyId> {
    let decl = kp.decl_of_field(field)?;
    let MemberDeclKind::Field(idx) = decl.kind else {
        return None;
    };
    let km_prop = kp.index().property(decl)?;
    let group = kp
        .facts()
        .property_groups(decl.class)
        .get(idx as usize)
        .filter(|g| g.field == Some(field))?;
    if km_prop.flags.is_delegated()
        || km_prop.receiver_parameter_type.is_some()
        || !km_prop.context_parameters.is_empty()
        || (km_prop.getter.flags.is_not_default() && group.getter.is_some())
        || (km_prop
            .setter
            .as_ref()
            .is_some_and(|s| s.flags.is_not_default())
            && group.setter.is_some())
    {
        return None;
    }
    let native = has_native_accessor(program, km_prop, group);
    if property_accessor_requires_plain_fn(program, kp, decl.class, km_prop, group) {
        // The property row then declares the field alone, as a private property.
        let folds = matches!(
            kp.metadata(decl.class).map(|m| &m.metadata),
            Some(KotlinMetadata::Class(kc))
                if !kc.flags.is_value() && (native || kc.flags.is_data())
        ) && !km_prop.flags.is_lateinit()
            && property_field_access_ok(program, kp, decl.class, km_prop, group, field);
        return folds.then(|| prop_id(decl.class, idx));
    }
    // The `const`, `lateinit` and `@JvmField` rows fold on the field alone.
    let field_only = km_prop.flags.is_const()
        || km_prop.flags.is_lateinit()
        || (group.getter.is_none()
            && group.setter.is_none()
            && program
                .field_def(field)
                .and_then(|(cd, i)| cd.fields.get(i))
                .is_some_and(|fd| fd.access.is_public() || fd.access.is_protected()));
    (field_only || cross_unit_property_will_fold(program, kp, decl.class, idx as usize, km_prop))
        .then(|| prop_id(decl.class, idx))
}

/// Shared lookup state and per-pass resolution cache for [`rewrite_kotlin_property_calls`].
struct PropRewriteCx<'a, 'p> {
    program: &'a Program<'p>,
    kp: &'a KotlinProgram,
    facts: &'a UnitFacts<'a>,
    planned: &'a KotlinPlanned,
    local_getters: BTreeMap<MethodId, PropertyId>,
    local_setters: BTreeMap<MethodId, PropertyId>,
    local_facade_classes: BTreeSet<ClassId>,
    cache: BTreeMap<(MethodId, bool), Option<(PropRef, bool)>>,
}

impl PropRewriteCx<'_, '_> {
    fn resolve(
        &mut self,
        m: MethodId,
        is_setter: bool,
        fuel: &mut Fuel,
    ) -> Option<(PropRef, bool)> {
        if let Some(cached) = self.cache.get(&(m, is_setter)) {
            return cached.clone();
        }
        let res = self.resolve_uncached(m, is_setter, fuel);
        self.cache.insert((m, is_setter), res.clone());
        res
    }

    fn resolve_uncached(
        &self,
        m: MethodId,
        is_setter: bool,
        fuel: &mut Fuel,
    ) -> Option<(PropRef, bool)> {
        if let Some(&pid) = if is_setter {
            self.local_setters.get(&m)
        } else {
            self.local_getters.get(&m)
        } {
            let is_facade = self.local_facade_classes.contains(&pid.class);
            return Some((PropRef::Kotlin(pid), is_facade));
        }
        // Direct metadata declaration on another unit's class.
        if let Some(decl) = self.kp.decl_of_method(m) {
            if self.facts.in_unit(decl.class) {
                return None;
            }
            if !is_kotlin_class_in_kotlin_unit(self.facts, self.planned, decl.class) {
                return None;
            }
            let ((MemberDeclKind::Getter(idx), false) | (MemberDeclKind::Setter(idx), true)) =
                (decl.kind, is_setter)
            else {
                return None;
            };
            let km_prop = self.kp.index().property(decl)?;
            if !cross_unit_property_will_fold(
                self.program,
                self.kp,
                decl.class,
                idx as usize,
                km_prop,
            ) {
                return None;
            }
            let is_facade = matches!(
                self.kp.metadata(decl.class).map(|mt| &mt.metadata),
                Some(KotlinMetadata::FileFacade(_) | KotlinMetadata::MultiFileClassPart { .. })
            );
            return Some((PropRef::Kotlin(prop_id(decl.class, idx)), is_facade));
        }
        // Inherited Kotlin property (e.g. `dog.getDisplay()`, `Bike().getLog()`,
        // `Animal.getName()`, or `--kotlin-lib` `KProperty.getName()`).
        self.resolve_inherited(m, is_setter, fuel)
    }

    fn resolve_inherited(
        &self,
        m: MethodId,
        is_setter: bool,
        fuel: &mut Fuel,
    ) -> Option<(PropRef, bool)> {
        let s = self.program.symbols();
        let sym = s.get_method(m)?;
        let mname = s.get_string(sym.name)?;
        let desc = s.proto_descriptor(sym.proto);

        // Walk `sym.class` and its supertype closure looking for a Kotlin class (program or
        // `--kotlin-lib`) declaring a property whose getter/setter has `(mname, desc)`.
        let mut visited: BTreeSet<TypeId> = BTreeSet::new();
        let mut queue = std::collections::VecDeque::from([sym.class]);
        let mut steps = 0usize;
        while let Some(ty) = queue.pop_front() {
            steps += 1;
            if steps > 128 || !visited.insert(ty) || fuel.consume(1).is_err() {
                continue;
            }
            if let Some(cid) = self.program.class_id(ty) {
                let km_props = class_km_properties(self.kp, cid);
                for (i, km_prop) in km_props.iter().enumerate() {
                    if km_prop.receiver_parameter_type.is_some()
                        || !km_prop.context_parameters.is_empty()
                        || km_prop.flags.is_lateinit()
                    {
                        continue;
                    }
                    let sig = if is_setter {
                        km_prop.setter_signature.as_ref()
                    } else {
                        km_prop.getter_signature.as_ref()
                    };
                    if sig.is_some_and(|sg| sg.name == mname && sg.descriptor == desc) {
                        if self.facts.in_unit(cid) {
                            // Must be folded in this unit.
                            let group = self.kp.facts().property_groups(cid).get(i);
                            let pid_opt = group.and_then(|g| {
                                if is_setter {
                                    g.setter.and_then(|sm| self.local_setters.get(&sm).copied())
                                } else {
                                    g.getter.and_then(|gm| self.local_getters.get(&gm).copied())
                                }
                            });
                            if let Some(pid) = pid_opt {
                                return Some((PropRef::Kotlin(pid), false));
                            }
                            return None;
                        }
                        if is_kotlin_class_in_kotlin_unit(self.facts, self.planned, cid)
                            && cross_unit_property_will_fold(self.program, self.kp, cid, i, km_prop)
                        {
                            return Some((
                                PropRef::Kotlin(prop_id(cid, u32::try_from(i).unwrap_or(u32::MAX))),
                                false,
                            ));
                        }
                        return None;
                    }
                }
            } else {
                // Check `--kotlin-lib` metadata (e.g. `kotlin.reflect.KProperty.getName()` -> `.name`,
                // `kotlinx.coroutines.flow.MutableStateFlow.setValue(x)` -> `.value = x`).
                if let Some(KotlinMetadata::Class(kc)) =
                    self.kp.library().metadata(ty).map(|mt| &mt.metadata)
                {
                    if !is_setter {
                        if let Some(lib_prop) = kc.properties.iter().find(|p| {
                            p.receiver_parameter_type.is_none()
                                && p.getter_signature
                                    .as_ref()
                                    .is_some_and(|sg| sg.name == mname && sg.descriptor == desc)
                        }) {
                            let is_bool = desc.ends_with(")Z");
                            if java_property_name(mname, is_bool).as_deref()
                                == Some(lib_prop.name.as_str())
                            {
                                return Some((PropRef::JavaGetter { get: m, set: None }, false));
                            }
                        }
                    } else if let Some(lib_prop) = kc.properties.iter().find(|p| {
                        p.receiver_parameter_type.is_none()
                            && p.setter_signature
                                .as_ref()
                                .is_some_and(|sg| sg.name == mname && sg.descriptor == desc)
                    }) {
                        if let Some(gsig) = &lib_prop.getter_signature {
                            let is_bool = gsig.descriptor.ends_with(")Z");
                            if java_property_name(&gsig.name, is_bool).as_deref()
                                == Some(lib_prop.name.as_str())
                            {
                                if let Some(gproto) = s.lookup_proto_desc(&gsig.descriptor) {
                                    if let Some(gid) = s.lookup_method(ty, &gsig.name, gproto) {
                                        return Some((
                                            PropRef::JavaGetter {
                                                get: gid,
                                                set: Some(m),
                                            },
                                            false,
                                        ));
                                    }
                                }
                            }
                        }
                    }
                }
                // Inherited properties from `kotlin.reflect.KCallable` (e.g. `KProperty.getName()`
                // -> `.name`): `KCallable` itself is often absent from the DEX type pool so
                // `s.lookup_type("Lkotlin/reflect/KCallable;")` returns `None`, but the library
                // classfile supertype closure records it directly.
                if !is_setter
                    && self
                        .kp
                        .library()
                        .class_file_subtype(ty, "Lkotlin/reflect/KCallable;")
                    && matches!(
                        (mname, desc.as_str()),
                        ("getName", "()Ljava/lang/String;")
                            | ("getParameters" | "getTypeParameters", "()Ljava/util/List;")
                            | ("getReturnType", "()Lkotlin/reflect/KType;")
                            | ("getVisibility", "()Lkotlin/reflect/KVisibility;")
                            | ("isFinal" | "isOpen" | "isAbstract" | "isSuspend", "()Z")
                    )
                {
                    return Some((PropRef::JavaGetter { get: m, set: None }, false));
                }
            }
            if let Some(decl) = self.program.class_decl(ty) {
                if let Some(sc) = decl.superclass {
                    queue.push_back(sc);
                }
                for &iface in &decl.interfaces {
                    queue.push_back(iface);
                }
            } else if let Some(KotlinMetadata::Class(kc)) =
                self.kp.library().metadata(ty).map(|mt| &mt.metadata)
            {
                for sup in &kc.supertypes {
                    if let crate::km::KmClassifier::Class(cname) = &sup.classifier {
                        let (sdesc, _) = crate::pass::metadata::km_ast::kotlin_class_to_jvm(cname);
                        if let Some(sup_ty) = s.lookup_type(&sdesc) {
                            queue.push_back(sup_ty);
                        }
                    }
                }
            }
        }
        None
    }
}

/// Rewrites calls to folded Kotlin property getters/setters across the unit into
/// `ExprKind::PropertyRead { recv, prop: PropRef::Kotlin(pid) }`.
pub(crate) fn rewrite_kotlin_property_calls(
    unit: &mut UnitAst,
    facts: &UnitFacts<'_>,
    planned: &KotlinPlanned,
    fuel: &mut Fuel,
) -> bool {
    if fuel.is_exhausted() {
        return false;
    }
    let program = facts.program;
    let kp = &planned.program;

    // Build fast lookup for properties folded in this unit: getter/setter -> PropertyId.
    let mut local_getters: BTreeMap<MethodId, PropertyId> = BTreeMap::new();
    let mut local_setters: BTreeMap<MethodId, PropertyId> = BTreeMap::new();
    let mut local_facade_classes: BTreeSet<ClassId> = BTreeSet::new();
    if let Some(f) = unit.kotlin.as_ref().and_then(|k| k.facade.as_ref()) {
        local_facade_classes.insert(f.class);
    }
    for c in &unit.classes {
        let Some(kd) = c.kotlin.as_deref() else {
            continue;
        };
        for (i, p) in kd.properties.iter().enumerate() {
            let pid = prop_id(c.id, u32::try_from(i).unwrap_or(u32::MAX));
            if let Some(g) = p.getter {
                local_getters.insert(g, pid);
            }
            if let Some(s) = p.setter {
                local_setters.insert(s, pid);
            }
        }
    }

    let mut cx = PropRewriteCx {
        program,
        kp,
        facts,
        planned,
        local_getters,
        local_setters,
        local_facade_classes,
        cache: BTreeMap::new(),
    };

    let mut changed = false;

    // 1. Rewrite setter calls in statement position (`Stmt::Expr(recv.setX(v))` -> `recv.x = v`).
    for c in &mut unit.classes {
        if c.hidden
            .as_ref()
            .is_some_and(|h| h.why != HideKind::Anonymous)
        {
            continue;
        }
        if fuel.consume(1).is_err() {
            return changed;
        }
        for mem in &mut c.members {
            if let MemberAst::Method(m) = mem {
                if m.hidden.is_none() {
                    if fuel.consume(1).is_err() {
                        return changed;
                    }
                    changed |= rewrite_setter_stmts(&mut m.body.stmts, &mut cx, fuel, 0);
                }
            }
        }
        if let Some(kd) = c.kotlin.as_deref_mut() {
            for item in &mut kd.init_order {
                if let KInit::Block(ss) = item {
                    if fuel.consume(1).is_err() {
                        return changed;
                    }
                    changed |= rewrite_setter_stmts(ss, &mut cx, fuel, 0);
                }
            }
            for p in &mut kd.properties {
                if let Some(gb) = &mut p.get_body {
                    if fuel.consume(1).is_err() {
                        return changed;
                    }
                    changed |= rewrite_setter_stmts(&mut gb.stmts, &mut cx, fuel, 0);
                }
                if let Some(sb) = &mut p.set_body {
                    if fuel.consume(1).is_err() {
                        return changed;
                    }
                    changed |= rewrite_setter_stmts(&mut sb.stmts, &mut cx, fuel, 0);
                }
            }
        }
    }

    // 2. Rewrite getter calls in expression position (`recv.getX()` -> `recv.x`).
    //    Use a separate inner fuel budget derived from `fuel` via `rewrite_all_unit_exprs_fuel`
    //    while `cx.resolve` charges `fuel` on cache misses via a local snapshot.
    let mut resolve_fuel = *fuel;
    changed |= rewrite_all_unit_exprs_fuel(unit, fuel, &mut |e| {
        let ExprKind::Call {
            recv,
            target: InvokeTarget::Method(m),
            kind,
            args,
            ..
        } = &mut e.kind
        else {
            return false;
        };
        if !args.is_empty() || *kind == InvokeKind::Super {
            return false;
        }
        let Some((prop_ref, is_facade)) = cx.resolve(*m, false, &mut resolve_fuel) else {
            return false;
        };
        let new_recv = if *kind == InvokeKind::Static {
            if is_facade {
                None
            } else {
                // Static getter on an object/companion -> `ObjectRef` if not current class, else None.
                let owner_ty = program.symbols().method(*m).class;
                Some(Box::new(Expr {
                    kind: ExprKind::ObjectRef(owner_ty),
                    ty: JType::class(owner_ty),
                    prov: e.prov,
                }))
            }
        } else {
            recv.take()
        };
        e.kind = ExprKind::PropertyRead {
            recv: new_recv,
            prop: prop_ref,
        };
        true
    });
    // Account for any BFS fuel spent inside `cx.resolve`.
    let spent = fuel.remaining().saturating_sub(resolve_fuel.remaining());
    if spent > 0 {
        let _ = fuel.consume(spent);
    }

    changed
}

fn rewrite_setter_stmts(
    stmts: &mut [Stmt],
    cx: &mut PropRewriteCx<'_, '_>,
    fuel: &mut Fuel,
    depth: usize,
) -> bool {
    if depth >= 128 || fuel.is_exhausted() {
        return false;
    }
    let mut changed = false;
    for stmt in stmts {
        if let Stmt::Expr(e) = stmt {
            let is_setter_call = matches!(
                &e.kind,
                ExprKind::Call {
                    target: InvokeTarget::Method(_),
                    kind,
                    args,
                    ..
                } if *kind != InvokeKind::Super && args.len() == 1
            );
            if is_setter_call {
                if let ExprKind::Call {
                    recv,
                    target: InvokeTarget::Method(m),
                    kind,
                    args,
                    ..
                } = &mut e.kind
                {
                    if let Some((prop_ref, is_facade)) = cx.resolve(*m, true, fuel) {
                        let new_recv = if *kind == InvokeKind::Static && is_facade {
                            None
                        } else {
                            recv.take()
                        };
                        let val = args.remove(0);
                        let lhs = Expr {
                            kind: ExprKind::PropertyRead {
                                recv: new_recv,
                                prop: prop_ref,
                            },
                            ty: val.ty.clone(),
                            prov: e.prov,
                        };
                        e.kind = ExprKind::Assign {
                            target: Box::new(lhs),
                            op: None,
                            value: Box::new(val),
                        };
                        changed = true;
                        continue;
                    }
                }
            }
        }
        walk::stmt_parts_mut(stmt, &mut |part| {
            if let walk::PartMut::Stmts(ss) = part {
                changed |= rewrite_setter_stmts(ss, cx, fuel, depth + 1);
            }
        });
    }
    changed
}

// ---------------------------------------------------------------------------
// Row 2: `custom accessor`
// ---------------------------------------------------------------------------

struct CustomAccessorPass;

impl Pass for CustomAccessorPass {
    fn name(&self) -> &'static str {
        "custom accessor"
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
            .filter(|c| c.hidden.is_none() && !is_facade_class(unit, c.id))
            .map(|c| c.id)
            .collect();

        for cid in class_ids {
            if fuel.consume(1).is_err() {
                return changed;
            }
            let Some(KotlinMetadata::Class(kc)) = kp.metadata(cid).map(|m| &m.metadata) else {
                continue;
            };
            if kc.flags.is_value() {
                continue;
            }
            let prop_idx_map = km_prop_index(&kc.properties);
            let groups = kp.facts().property_groups(cid);
            let is_iface = unit.class(cid).is_some_and(|c| c.kind.is_interface());
            let class_ty = unit.class(cid).map_or(TypeId(0), |c| c.ty);

            for (i, km_prop) in kc.properties.iter().enumerate() {
                if fuel.consume(1).is_err() {
                    return changed;
                }
                if km_prop.flags.is_delegated()
                    || km_prop.flags.is_lateinit()
                    || km_prop.flags.is_const()
                    || km_prop.receiver_parameter_type.is_some()
                    || !km_prop.context_parameters.is_empty()
                {
                    continue;
                }
                let Some(group) = groups.get(i) else {
                    continue;
                };
                if group.getter.is_none() && group.setter.is_none() {
                    continue;
                }
                if property_accessor_requires_plain_fn(program, kp, cid, km_prop, group) {
                    continue;
                }
                let custom_get = km_prop.getter.flags.is_not_default() && group.getter.is_some();
                let custom_set = km_prop
                    .setter
                    .as_ref()
                    .is_some_and(|s| s.flags.is_not_default())
                    && group.setter.is_some();
                let fieldless_getter = group.field.is_none()
                    && group.getter.is_some_and(|gm| {
                        unit.method(gm)
                            .is_some_and(|(_, m)| !m.has_no_body() && m.tier <= Tier::Statement)
                    });
                if !custom_get && !custom_set && !fieldless_getter {
                    continue;
                }
                if unit
                    .class(cid)
                    .and_then(|c| c.kotlin.as_deref())
                    .is_some_and(|kd| {
                        find_property_slot(kd, &km_prop.name, group.field, group.getter).is_some()
                    })
                {
                    continue;
                }

                let get_body = if custom_get || fieldless_getter {
                    match group.getter.and_then(|gm| unit.method(gm).map(|(_, m)| m)) {
                        Some(m) if !m.has_no_body() && m.tier <= Tier::Statement => {
                            match group.field {
                                Some(f) if stmts_reference_field(&m.body.stmts, f) => {
                                    // `field` (`ExprKind::BackingField`, §4.9) when the field
                                    // is reached only as this property's own backing field.
                                    let Some(b) = backing_field_body(program, &m.body, f, group)
                                    else {
                                        if let Some(c) = unit.class_mut(cid) {
                                            log_once(
                                                &mut c.kotlin_log,
                                                "custom accessor",
                                                KLog::Refused(
                                                    "custom getter references backing field".into(),
                                                ),
                                            );
                                        }
                                        continue;
                                    };
                                    Some(b)
                                }
                                _ => Some(m.body.clone()),
                            }
                        }
                        Some(m) if m.has_no_body() => None,
                        _ => continue,
                    }
                } else {
                    if let Some(gm) = group.getter {
                        if !unit
                            .method(gm)
                            .is_some_and(|(_, m)| is_default_getter(m, group.field, program))
                        {
                            continue;
                        }
                    }
                    None
                };

                let set_body = if custom_set {
                    match group.setter.and_then(|sm| unit.method(sm).map(|(_, m)| m)) {
                        Some(m) if !m.has_no_body() && m.tier <= Tier::Statement => {
                            match group.field {
                                Some(f) if stmts_reference_field(&m.body.stmts, f) => {
                                    // `field` (`ExprKind::BackingField`, §4.9) when the field
                                    // is reached only as this property's own backing field.
                                    let Some(b) = backing_field_body(program, &m.body, f, group)
                                    else {
                                        if let Some(c) = unit.class_mut(cid) {
                                            log_once(
                                                &mut c.kotlin_log,
                                                "custom accessor",
                                                KLog::Refused(
                                                    "custom setter references backing field".into(),
                                                ),
                                            );
                                        }
                                        continue;
                                    };
                                    Some(b)
                                }
                                _ => Some(m.body.clone()),
                            }
                        }
                        Some(m) if m.has_no_body() => None,
                        _ => continue,
                    }
                } else {
                    if let Some(sm) = group.setter {
                        if !unit
                            .method(sm)
                            .is_some_and(|(_, m)| is_default_setter(m, group.field, program, kp))
                        {
                            continue;
                        }
                    }
                    None
                };

                let fb = fallback_jtype_of_group(unit, group);
                let ty = build_property_type(program, kp, cid, km_prop, fb.as_ref());
                let mut modifiers = build_property_modifiers(
                    program,
                    kp,
                    class_ty,
                    is_iface,
                    km_prop,
                    group,
                    &mut overrides_cache,
                    fuel,
                );
                if is_iface
                    && (get_body.is_some() || set_body.is_some())
                    && modifiers.visibility != KVisibility::Private
                {
                    modifiers.modality = Modality::Open;
                }
                let setter_access = compute_setter_access(km_prop);
                // An accessor whose JVM name no `@get:`/`@set:JvmName` can give (an open or
                // overriding property) has no property form: keep the JVM functions.
                let internal = modifiers.visibility == KVisibility::Internal;
                let names_print = [(group.getter, true), (group.setter, false)]
                    .into_iter()
                    .all(|(m, getter)| {
                        m.is_none_or(|m| {
                            let accessor_internal = if getter {
                                internal
                            } else {
                                setter_access == Some(KVisibility::Internal)
                                    || (setter_access.is_none() && internal)
                            };
                            dexrs_ast::kotlin_accessor_name_prints(
                                &modifiers,
                                &km_prop.name,
                                shape::name(program, m),
                                getter,
                                accessor_internal,
                            )
                        })
                    });
                if !names_print {
                    if let Some(c) = unit.class_mut(cid) {
                        log_once(
                            &mut c.kotlin_log,
                            "custom accessor",
                            KLog::Refused("JVM name on open/override property accessor".into()),
                        );
                    }
                    continue;
                }
                // A property whose accessors use `field` takes its initialiser from the
                // constructor store the primary constructor absorbed, if any.
                let mut field_init = None;
                if let Some(f) = group.field {
                    if bodies_use_backing_field(get_body.as_ref(), set_body.as_ref()) {
                        let decided = unit.class(cid).map_or(Err(false), |c| {
                            backing_field_ctor_init(program, facts.plan, facts.unit, c, f, group)
                        });
                        match decided {
                            Ok(i) => field_init = i,
                            Err(definitive) => {
                                if definitive {
                                    if let Some(c) = unit.class_mut(cid) {
                                        log_once(
                                            &mut c.kotlin_log,
                                            "custom accessor",
                                            KLog::Refused(
                                                "backing field stored by a constructor".into(),
                                            ),
                                        );
                                    }
                                }
                                continue;
                            }
                        }
                    }
                }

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
                    init: field_init,
                    delegate: None,
                    get_body,
                    set_body,
                    annotations: Vec::new(),
                    modifiers,
                };

                let pos = {
                    let Some(c) = unit.class_mut(cid) else {
                        continue;
                    };
                    let kd = ensure_class_kotlin(program, kp, c, KClassKind::Class);
                    target_property_slot_indexed(kd, &prop_idx_map, i)
                };
                let idx = insert_property_at(unit, cid, pos, prop_ast, fuel);
                let pid = prop_id(cid, idx);
                hide_property_members(unit, cid, pid, group.field, group.getter, group.setter);
                if let Some(c) = unit.class_mut(cid) {
                    c.kotlin_log.push(("custom accessor", KLog::Rewrite));
                }
                changed = true;
            }

            // Also fold class-delegation property overrides (`class CountingStore(inner: Store) : Store by inner`):
            // a non-hidden instance method `getX()` not named by `cid`'s own metadata that
            // overrides a supertype's Kotlin `KmProperty` becomes `override val x: T get() { ... }`.
            changed |= fold_delegated_interface_property_overrides(unit, program, kp, cid, fuel);
        }

        if changed {
            rewrite_kotlin_property_calls(unit, facts, planned, fuel);
        }
        changed
    }
}

/// Folds JVM getter/setter overrides generated by Kotlin class delegation (`class C : I by d`)
/// where `C`'s metadata omits the property, while a supertype declares a Kotlin `KmProperty`.
fn fold_delegated_interface_property_overrides(
    unit: &mut UnitAst,
    program: &Program<'_>,
    kp: &KotlinProgram,
    cid: ClassId,
    fuel: &mut Fuel,
) -> bool {
    let s = program.symbols();
    let Some(c) = unit.class(cid) else {
        return false;
    };
    if c.kind.is_interface() {
        return false;
    }
    let class_ty = c.ty;
    // Collect non-hidden, non-static 0-arg methods not claimed by `cid`'s own metadata.
    let candidates: Vec<MethodId> = c
        .methods()
        .filter(|m| {
            m.hidden.is_none()
                && !m.access.is_static()
                && !m.access.is_private()
                && !m.has_no_body()
                && m.tier <= Tier::Statement
                && m.params.is_empty()
                && !m.ret.is_void()
                && m.kotlin.is_none()
                && kp.decl_of_method(m.id).is_none()
        })
        .map(|m| m.id)
        .collect();
    if candidates.is_empty() {
        return false;
    }
    let mut changed = false;
    for gm in candidates {
        let Some(sym) = s.get_method(gm) else {
            continue;
        };
        let Some(gname) = s.get_string(sym.name) else {
            continue;
        };
        let gdesc = s.proto_descriptor(sym.proto);

        // Search supertypes for a Kotlin `KmProperty` whose getter signature matches `(gname, gdesc)`.
        let mut found: Option<(ClassId, KmProperty)> = None;
        let mut visited: BTreeSet<TypeId> = BTreeSet::from([class_ty]);
        let mut queue = std::collections::VecDeque::new();
        if let Some(decl) = program.class_decl(class_ty) {
            if let Some(sc) = decl.superclass {
                queue.push_back(sc);
            }
            for &iface in &decl.interfaces {
                queue.push_back(iface);
            }
        }
        let mut steps = 0usize;
        while let Some(sup_ty) = queue.pop_front() {
            steps += 1;
            if steps > 64 || !visited.insert(sup_ty) {
                continue;
            }
            if let Some(sup_cid) = program.class_id(sup_ty) {
                for km_prop in class_km_properties(kp, sup_cid) {
                    if km_prop.receiver_parameter_type.is_none()
                        && km_prop
                            .getter_signature
                            .as_ref()
                            .is_some_and(|sg| sg.name == gname && sg.descriptor == gdesc)
                    {
                        found = Some((sup_cid, km_prop.clone()));
                        break;
                    }
                }
                if found.is_some() {
                    break;
                }
            }
            if let Some(decl) = program.class_decl(sup_ty) {
                if let Some(sc) = decl.superclass {
                    queue.push_back(sc);
                }
                for &iface in &decl.interfaces {
                    queue.push_back(iface);
                }
            }
        }
        let Some((sup_cid, km_prop)) = found else {
            continue;
        };
        // An overriding accessor takes no `@get:`/`@set:JvmName`: where R8 renamed it, the
        // supertype's property prints as functions, and so does this one.
        let overriding = KModifiers {
            visibility: km_visibility(km_prop.flags.visibility()),
            modality: Modality::Open,
            flags: KFlags::OVERRIDE,
            jvm: Vec::new(),
        };
        let setter_name = km_prop
            .setter_signature
            .as_ref()
            .filter(|_| km_prop.flags.is_var());
        if [
            Some((gname, true)),
            setter_name.map(|sg| (sg.name.as_str(), false)),
        ]
        .into_iter()
        .flatten()
        .any(|(jvm, getter)| {
            !dexrs_ast::kotlin_accessor_name_prints(&overriding, &km_prop.name, jvm, getter, false)
        }) {
            continue;
        }
        if unit
            .class(cid)
            .and_then(|cl| cl.kotlin.as_deref())
            .is_some_and(|kd| find_property_slot(kd, &km_prop.name, None, Some(gm)).is_some())
        {
            continue;
        }
        // Optional matching setter on `cid` if the supertype property is `var`.
        let setter_mid = if km_prop.flags.is_var() {
            km_prop.setter_signature.as_ref().and_then(|ssig| {
                unit.class(cid)?.methods().find_map(|m| {
                    if m.hidden.is_none()
                        && !m.access.is_static()
                        && !m.has_no_body()
                        && m.tier <= Tier::Statement
                        && m.params.len() == 1
                        && shape::name(program, m.id) == ssig.name
                        && shape::proto_desc(program, m.id) == ssig.descriptor
                    {
                        Some(m.id)
                    } else {
                        None
                    }
                })
            })
        } else {
            None
        };
        if km_prop.flags.is_var() && setter_mid.is_none() {
            continue;
        }

        let Some(get_body) = unit.method(gm).map(|(_, m)| m.body.clone()) else {
            continue;
        };
        let set_body = setter_mid.and_then(|sm| unit.method(sm).map(|(_, m)| m.body.clone()));
        let fb = unit.method(gm).map(|(_, m)| m.ret.clone());
        let scope = class_tp_scope(program, kp, sup_cid);
        let ty = km_to_ktype(s, &scope, &km_prop.return_type, false, fb.as_ref());

        let prop_ast = PropertyAst {
            name: km_prop.name.as_str().into(),
            ty,
            mutable: km_prop.flags.is_var(),
            field: None,
            getter: Some(gm),
            setter: setter_mid,
            setter_access: None,
            lateinit: false,
            constant: false,
            jvm_field: false,
            init: None,
            delegate: None,
            get_body: Some(get_body),
            set_body,
            annotations: Vec::new(),
            modifiers: overriding,
        };

        let pos = unit.class_mut(cid).map_or(0, |cl| {
            ensure_class_kotlin(program, kp, cl, KClassKind::Class)
                .properties
                .len()
        });
        let idx = insert_property_at(unit, cid, pos, prop_ast, fuel);
        let pid = prop_id(cid, idx);
        hide_property_members(unit, cid, pid, None, Some(gm), setter_mid);
        if let Some(cl) = unit.class_mut(cid) {
            cl.kotlin_log.push(("custom accessor", KLog::Rewrite));
        }
        changed = true;
    }
    changed
}

// ---------------------------------------------------------------------------
// Row 3: `lateinit`
// ---------------------------------------------------------------------------

struct LateinitPass;

impl Pass for LateinitPass {
    fn name(&self) -> &'static str {
        "lateinit"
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
            .filter(|c| c.hidden.is_none())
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
            if !km_props
                .iter()
                .any(|p| p.flags.is_lateinit() && p.receiver_parameter_type.is_none())
            {
                continue;
            }
            let prop_idx_map = km_prop_index(km_props);
            let groups = kp.facts().property_groups(cid);
            let is_iface = unit.class(cid).is_some_and(|c| c.kind.is_interface());
            let class_ty = unit.class(cid).map_or(TypeId(0), |c| c.ty);

            // Collect bare null-checked fields across every method of `cid` ONCE in O(N) instead
            // of walking every method body once per `lateinit` property (O(L * N)).
            let (null_checked_by_field, truncated_methods) = unit
                .class(cid)
                .map(collect_bare_null_checked_fields)
                .unwrap_or_default();

            for (i, km_prop) in km_props.iter().enumerate() {
                if !km_prop.flags.is_lateinit() || km_prop.receiver_parameter_type.is_some() {
                    continue;
                }
                if fuel.consume(1).is_err() {
                    return changed;
                }
                let Some(group) = groups.get(i) else {
                    continue;
                };
                let Some(fid) = group.field else {
                    continue;
                };
                if has_native_accessor(program, km_prop, group) {
                    continue;
                }
                if unit
                    .class(cid)
                    .and_then(|c| c.kotlin.as_deref())
                    .is_some_and(|kd| {
                        find_property_slot(kd, &km_prop.name, group.field, group.getter).is_some()
                    })
                {
                    continue;
                }

                // A bare null check of `fid` in another method is `this::x.isInitialized`
                // (`ExprKind::IsInitialized`); refuse folding when one is on another receiver
                // or a walk was truncated, so reading `this.x` never throws prematurely.
                let in_accessor =
                    |mid: MethodId| Some(mid) == group.getter || Some(mid) == group.setter;
                let checkers: Vec<MethodId> = null_checked_by_field
                    .get(&fid)
                    .map(|ms| ms.iter().copied().filter(|&m| !in_accessor(m)).collect())
                    .unwrap_or_default();
                let is_static = program
                    .field_def(fid)
                    .and_then(|(cd, idx)| cd.fields.get(idx))
                    .is_some_and(|fd| fd.access.is_static());
                let checks_ok = !truncated_methods.iter().any(|&mid| !in_accessor(mid))
                    && unit.class(cid).is_some_and(|c| {
                        c.methods()
                            .filter(|m| checkers.contains(&m.id))
                            .all(|m| null_checks_on_this(&m.body.stmts, fid, is_static))
                    });
                if !checks_ok {
                    if let Some(c) = unit.class_mut(cid) {
                        log_once(
                            &mut c.kotlin_log,
                            "lateinit",
                            KLog::Refused("bare null check not on this property".into()),
                        );
                    }
                    continue;
                }

                let fb = fallback_jtype_of_group(unit, group);
                let ty = build_property_type(program, kp, cid, km_prop, fb.as_ref());
                let modifiers = build_property_modifiers(
                    program,
                    kp,
                    class_ty,
                    is_iface,
                    km_prop,
                    group,
                    &mut overrides_cache,
                    fuel,
                );
                let setter_access = compute_setter_access(km_prop);

                let prop_ast = PropertyAst {
                    name: km_prop.name.as_str().into(),
                    ty,
                    mutable: true,
                    field: Some(fid),
                    getter: group.getter,
                    setter: group.setter,
                    setter_access,
                    lateinit: true,
                    constant: false,
                    jvm_field: false,
                    init: None,
                    delegate: None,
                    get_body: None,
                    set_body: None,
                    annotations: Vec::new(),
                    modifiers,
                };

                let pos = {
                    let Some(c) = unit.class_mut(cid) else {
                        continue;
                    };
                    let kd = ensure_class_kotlin(program, kp, c, KClassKind::Class);
                    target_property_slot_indexed(kd, &prop_idx_map, i)
                };
                let idx = insert_property_at(unit, cid, pos, prop_ast, fuel);
                let pid = prop_id(cid, idx);
                hide_property_members(unit, cid, pid, group.field, group.getter, group.setter);
                if let Some(c) = unit.class_mut(cid) {
                    for member in &mut c.members {
                        if let MemberAst::Method(m) = member {
                            if checkers.contains(&m.id) {
                                rewrite_is_initialized(&mut m.body.stmts, fid, pid);
                            }
                        }
                    }
                    c.kotlin_log.push(("lateinit", KLog::Rewrite));
                }
                changed = true;
            }
        }

        if changed {
            rewrite_kotlin_property_calls(unit, facts, planned, fuel);
        }
        changed
    }
}

/// The field `fid` a bare null check `l == null` / `null == r` (or `!=`) tests, with
/// whether it is `==`.
fn bare_null_check(e: &Expr) -> Option<(&Expr, bool)> {
    let ExprKind::Binary {
        op: op @ (JBinOp::Eq | JBinOp::Ne),
        l,
        r,
    } = &e.kind
    else {
        return None;
    };
    let is_null = |x: &Expr| matches!(x.kind, ExprKind::Lit(Literal::Null));
    let field = if is_null(r) {
        l
    } else if is_null(l) {
        r
    } else {
        return None;
    };
    matches!(field.kind, ExprKind::Field { .. }).then_some((&**field, *op == JBinOp::Eq))
}

/// Whether every bare null check of `fid` in `stmts` tests this object's own field
/// (`this.f`, or the static `f`), the form `this::x.isInitialized` compiles to.
fn null_checks_on_this(stmts: &[Stmt], fid: FieldId, is_static: bool) -> bool {
    let mut ok = true;
    let w = walk::for_each_expr(stmts, &mut |e| {
        if let Some((f, _)) = bare_null_check(e) {
            if let ExprKind::Field { obj, field } = &f.kind {
                if *field == fid {
                    ok &= match obj {
                        None => is_static,
                        Some(o) => !is_static && matches!(o.kind, ExprKind::This),
                    };
                }
            }
        }
    });
    ok && !w.truncated
}

/// Rewrites each bare null check of `fid` in `stmts` to `this::x.isInitialized` (`!=`) or
/// `!this::x.isInitialized` (`==`) of lateinit property `pid` (`docs/KOTLIN.md` §4.9).
fn rewrite_is_initialized(stmts: &mut Vec<Stmt>, fid: FieldId, pid: PropertyId) {
    let _ = walk::rewrite_exprs(stmts, |e| {
        let Some((f, is_eq)) = bare_null_check(e) else {
            return false;
        };
        let ExprKind::Field { obj, field } = &f.kind else {
            return false;
        };
        if *field != fid {
            return false;
        }
        let recv = obj.clone();
        let prov = e.prov;
        let check = Expr::new(
            ExprKind::IsInitialized {
                recv,
                prop: PropRef::Kotlin(pid),
            },
            JType::BOOLEAN,
            prov,
        );
        *e = if is_eq {
            Expr::new(
                ExprKind::Unary {
                    op: JUnOp::Not,
                    e: Box::new(check),
                },
                JType::BOOLEAN,
                prov,
            )
        } else {
            check
        };
        true
    });
}

fn collect_bare_null_checked_fields(
    class: &dexrs_ast::ClassAst,
) -> (BTreeMap<FieldId, BTreeSet<MethodId>>, BTreeSet<MethodId>) {
    let mut by_field: BTreeMap<FieldId, BTreeSet<MethodId>> = BTreeMap::new();
    let mut truncated = BTreeSet::new();
    for m in class.methods() {
        if m.hidden.is_some() {
            continue;
        }
        let w = walk::for_each_expr(&m.body.stmts, &mut |e| {
            if let ExprKind::Binary {
                op: JBinOp::Eq | JBinOp::Ne,
                l,
                r,
            } = &e.kind
            {
                let is_null = |x: &Expr| matches!(x.kind, ExprKind::Lit(Literal::Null));
                if is_null(r) {
                    if let ExprKind::Field { field, .. } = l.kind {
                        by_field.entry(field).or_default().insert(m.id);
                    }
                } else if is_null(l) {
                    if let ExprKind::Field { field, .. } = r.kind {
                        by_field.entry(field).or_default().insert(m.id);
                    }
                }
            }
        });
        if w.truncated {
            truncated.insert(m.id);
        }
    }
    (by_field, truncated)
}

// ---------------------------------------------------------------------------
// Row 4: `const`
// ---------------------------------------------------------------------------

struct ConstPass;

impl Pass for ConstPass {
    fn name(&self) -> &'static str {
        "const"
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
        let s = program.symbols();
        let mut changed = false;
        let mut overrides_cache = OverrideCache::default();

        let class_ids: Vec<ClassId> = unit
            .classes
            .iter()
            .filter(|c| c.hidden.is_none())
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
            let comp_outer = kp.facts().companions().get(&cid).copied();

            for (i, km_prop) in km_props.iter().enumerate() {
                if !km_prop.flags.is_const() {
                    continue;
                }
                if fuel.consume(1).is_err() {
                    return changed;
                }
                let Some(group) = groups.get(i) else {
                    continue;
                };
                let Some(fid) = group.field else {
                    continue;
                };
                if unit
                    .class(cid)
                    .and_then(|c| c.kotlin.as_deref())
                    .is_some_and(|kd| {
                        find_property_slot(kd, &km_prop.name, group.field, group.getter).is_some()
                    })
                {
                    continue;
                }
                let init_lit = unit.field(fid).and_then(|(_, fa)| {
                    if !fa.access.is_static() || !fa.access.is_final() {
                        return None;
                    }
                    let init = fa.init.as_ref()?;
                    match &init.kind {
                        ExprKind::Lit(l) if !matches!(l, Literal::Null) => Some(init.clone()),
                        _ => None,
                    }
                });
                let Some(init_lit) = init_lit else {
                    continue;
                };

                let fb = fallback_jtype_of_group(unit, group);
                let ty = build_property_type(program, kp, cid, km_prop, fb.as_ref());
                let modifiers = build_property_modifiers(
                    program,
                    kp,
                    class_ty,
                    is_iface,
                    km_prop,
                    group,
                    &mut overrides_cache,
                    fuel,
                );

                let prop_ast = PropertyAst {
                    name: km_prop.name.as_str().into(),
                    ty,
                    mutable: false,
                    field: Some(fid),
                    getter: group.getter,
                    setter: None,
                    setter_access: None,
                    lateinit: false,
                    constant: true,
                    jvm_field: false,
                    init: Some(init_lit),
                    delegate: None,
                    get_body: None,
                    set_body: None,
                    annotations: Vec::new(),
                    modifiers,
                };

                let pos = {
                    let Some(c) = unit.class_mut(cid) else {
                        continue;
                    };
                    let kd = ensure_class_kotlin(program, kp, c, KClassKind::Class);
                    target_property_slot_indexed(kd, &prop_idx_map, i)
                };
                let idx = insert_property_at(unit, cid, pos, prop_ast, fuel);
                let pid = prop_id(cid, idx);
                hide_property_members(unit, cid, pid, Some(fid), group.getter, None);

                // For an interface companion (`Shape$Companion.MAX`), kotlinc also writes a
                // duplicate `public static final MAX` field on the outer interface (`Shape.MAX`);
                // hide that duplicate too.
                if let Some(outer_cid) = comp_outer {
                    let dup = unit.class(outer_cid).and_then(|oc| {
                        oc.fields()
                            .find(|f| {
                                f.id != fid
                                    && f.hidden.is_none()
                                    && f.access.is_static()
                                    && f.access.is_final()
                                    && s.get_string(s.field(f.id).name)
                                        == Some(km_prop.name.as_str())
                            })
                            .map(|f| f.id)
                    });
                    if let Some(dup_f) = dup {
                        hide::hide(
                            unit,
                            MemberKey::Field(dup_f),
                            hidden_by(
                                HideKind::Kotlin(KotlinHide::Accessor(pid)),
                                MemberKey::Class(cid),
                            ),
                        );
                    }
                }
                if let Some(c) = unit.class_mut(cid) {
                    c.kotlin_log.push(("const", KLog::Rewrite));
                }
                changed = true;
            }
        }
        changed
    }
}

// ---------------------------------------------------------------------------
// Row 5: `@JvmField`
// ---------------------------------------------------------------------------

struct JvmFieldPass;

impl Pass for JvmFieldPass {
    fn name(&self) -> &'static str {
        "@JvmField"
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
            .filter(|c| c.hidden.is_none())
            .map(|c| c.id)
            .collect();

        for &cid in &class_ids {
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

            for (i, km_prop) in km_props.iter().enumerate() {
                if fuel.consume(1).is_err() {
                    return changed;
                }
                if km_prop.flags.is_const()
                    || km_prop.flags.is_lateinit()
                    || km_prop.flags.is_delegated()
                    || km_prop.receiver_parameter_type.is_some()
                {
                    continue;
                }
                let Some(group) = groups.get(i) else {
                    continue;
                };
                if group.getter.is_some() || group.setter.is_some() {
                    continue;
                }
                let Some(fid) = group.field else {
                    continue;
                };
                let is_pub_or_prot = unit
                    .field(fid)
                    .is_some_and(|(_, fa)| fa.access.is_public() || fa.access.is_protected());
                if !is_pub_or_prot {
                    continue;
                }
                if unit
                    .class(cid)
                    .and_then(|c| c.kotlin.as_deref())
                    .is_some_and(|kd| {
                        find_property_slot(kd, &km_prop.name, Some(fid), None).is_some()
                    })
                {
                    continue;
                }

                let fb = fallback_jtype_of_group(unit, group);
                let ty = build_property_type(program, kp, cid, km_prop, fb.as_ref());
                let mut modifiers = build_property_modifiers(
                    program,
                    kp,
                    class_ty,
                    is_iface,
                    km_prop,
                    group,
                    &mut overrides_cache,
                    fuel,
                );
                if !modifiers.jvm.contains(&JvmAnnotation::Field) {
                    modifiers.jvm.push(JvmAnnotation::Field);
                }
                let init = unit.field(fid).and_then(|(_, fa)| fa.init.clone());

                let prop_ast = PropertyAst {
                    name: km_prop.name.as_str().into(),
                    ty,
                    mutable: km_prop.flags.is_var(),
                    field: Some(fid),
                    getter: None,
                    setter: None,
                    setter_access: None,
                    lateinit: false,
                    constant: false,
                    jvm_field: true,
                    init,
                    delegate: None,
                    get_body: None,
                    set_body: None,
                    annotations: Vec::new(),
                    modifiers,
                };

                let pos = {
                    let Some(c) = unit.class_mut(cid) else {
                        continue;
                    };
                    let kd = ensure_class_kotlin(program, kp, c, KClassKind::Class);
                    target_property_slot_indexed(kd, &prop_idx_map, i)
                };
                let idx = insert_property_at(unit, cid, pos, prop_ast, fuel);
                let pid = prop_id(cid, idx);
                hide_property_members(unit, cid, pid, Some(fid), None, None);
                if let Some(c) = unit.class_mut(cid) {
                    c.kotlin_log.push(("@JvmField", KLog::Rewrite));
                }
                changed = true;
            }
        }

        // Now that `property`, `custom accessor`, `lateinit`, `const`, and `@JvmField` have
        // all folded their properties, fold primary constructors and instance initialisers.
        for &cid in &class_ids {
            if fuel.consume(1).is_err() {
                return changed;
            }
            if let Some(KotlinMetadata::Class(kc)) = kp.metadata(cid).map(|m| &m.metadata) {
                changed |= fold_primary_constructor(unit, facts, kp, cid, kc);
            }
        }
        changed
    }
}

// ---------------------------------------------------------------------------
// Row 6: `top-level property`
// ---------------------------------------------------------------------------

struct TopLevelPropertyPass;

impl Pass for TopLevelPropertyPass {
    fn name(&self) -> &'static str {
        "top-level property"
    }

    fn targets(&self) -> &'static [IdiomTarget] {
        &[IdiomTarget::Kotlin]
    }

    fn run(&self, unit: &mut UnitAst, facts: &UnitFacts<'_>, fuel: &mut Fuel) -> bool {
        let Some(planned) = planned_of(facts) else {
            return false;
        };
        let Some(facade_cid) = unit
            .kotlin
            .as_ref()
            .and_then(|ku| ku.facade.as_ref())
            .map(|f| f.class)
        else {
            return false;
        };
        if fuel.consume(1).is_err() {
            return false;
        }
        let kp = &planned.program;
        let program = facts.program;
        let km_props = class_km_properties(kp, facade_cid);
        if km_props.is_empty() {
            return false;
        }
        let prop_idx_map = km_prop_index(km_props);
        let groups = kp.facts().property_groups(facade_cid);
        let class_ty = unit.class(facade_cid).map_or(TypeId(0), |c| c.ty);
        let mut changed = false;
        let mut overrides_cache = OverrideCache::default();

        for (i, km_prop) in km_props.iter().enumerate() {
            if fuel.consume(1).is_err() {
                return changed;
            }
            if km_prop.flags.is_delegated()
                || km_prop.flags.is_lateinit()
                || km_prop.flags.is_const()
                || km_prop.receiver_parameter_type.is_some()
                || !km_prop.context_parameters.is_empty()
            {
                continue;
            }
            let Some(group) = groups.get(i) else {
                continue;
            };
            if group.field.is_none() && group.getter.is_none() && group.setter.is_none() {
                continue;
            }
            if has_native_accessor(program, km_prop, group) {
                continue;
            }
            if unit
                .class(facade_cid)
                .and_then(|c| c.kotlin.as_deref())
                .is_some_and(|kd| {
                    find_property_slot(kd, &km_prop.name, group.field, group.getter).is_some()
                })
            {
                continue;
            }

            let custom_get = km_prop.getter.flags.is_not_default();
            let custom_set = km_prop
                .setter
                .as_ref()
                .is_some_and(|s| s.flags.is_not_default());

            let get_body = if custom_get {
                match group.getter.and_then(|gm| unit.method(gm).map(|(_, m)| m)) {
                    Some(m) if !m.has_no_body() && m.tier <= Tier::Statement => {
                        if group
                            .field
                            .is_some_and(|f| stmts_reference_field(&m.body.stmts, f))
                        {
                            continue;
                        }
                        Some(m.body.clone())
                    }
                    _ => continue,
                }
            } else {
                if let Some(gm) = group.getter {
                    if !unit
                        .method(gm)
                        .is_some_and(|(_, m)| is_default_getter(m, group.field, program))
                    {
                        continue;
                    }
                }
                None
            };

            let set_body = if custom_set {
                match group.setter.and_then(|sm| unit.method(sm).map(|(_, m)| m)) {
                    Some(m) if !m.has_no_body() && m.tier <= Tier::Statement => {
                        if group
                            .field
                            .is_some_and(|f| stmts_reference_field(&m.body.stmts, f))
                        {
                            continue;
                        }
                        Some(m.body.clone())
                    }
                    _ => continue,
                }
            } else {
                if let Some(sm) = group.setter {
                    if !unit
                        .method(sm)
                        .is_some_and(|(_, m)| is_default_setter(m, group.field, program, kp))
                    {
                        continue;
                    }
                }
                None
            };

            let fb = fallback_jtype_of_group(unit, group);
            let ty = build_property_type(program, kp, facade_cid, km_prop, fb.as_ref());
            let modifiers = build_property_modifiers(
                program,
                kp,
                class_ty,
                false,
                km_prop,
                group,
                &mut overrides_cache,
                fuel,
            );
            let setter_access = compute_setter_access(km_prop);

            // Initialiser from static field `f.init` (e.g. `private val prefix = "<"`).
            let field_init = group
                .field
                .and_then(|f| unit.field(f).and_then(|(_, fa)| fa.init.clone()));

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
                init: field_init,
                delegate: None,
                get_body,
                set_body,
                annotations: Vec::new(),
                modifiers,
            };

            let pos = {
                let Some(c) = unit.class_mut(facade_cid) else {
                    continue;
                };
                let kd = ensure_class_kotlin(program, kp, c, KClassKind::Class);
                target_property_slot_indexed(kd, &prop_idx_map, i)
            };
            let idx = insert_property_at(unit, facade_cid, pos, prop_ast, fuel);
            let pid = prop_id(facade_cid, idx);
            hide_property_members(
                unit,
                facade_cid,
                pid,
                group.field,
                group.getter,
                group.setter,
            );
            if let Some(c) = unit.class_mut(facade_cid) {
                c.kotlin_log.push(("top-level property", KLog::Rewrite));
            }
            changed = true;
        }

        // Extract `<clinit>` stores into top-level property initialisers.
        changed |= extract_facade_clinit_inits(unit, facade_cid);

        // Give JVM default initialisers to any top-level backing-field properties without `<clinit>`
        // stores (e.g. `var hits: Int = 0`).
        if let Some(c) = unit.class_mut(facade_cid) {
            if let Some(kd) = c.kotlin.as_deref_mut() {
                for p in &mut kd.properties {
                    if p.field.is_some()
                        && p.init.is_none()
                        && p.delegate.is_none()
                        && !p.lateinit
                        && !p.constant
                        && p.get_body.is_none()
                    {
                        if let Some(def) = default_expr_for_ktype(&p.ty) {
                            p.init = Some(def);
                            changed = true;
                        }
                    }
                }
            }
        }

        if changed {
            rewrite_kotlin_property_calls(unit, facts, planned, fuel);
        }
        changed
    }
}

fn extract_facade_clinit_inits(unit: &mut UnitAst, facade_cid: ClassId) -> bool {
    let Some(c) = unit.class_mut(facade_cid) else {
        return false;
    };
    let Some(kd) = c.kotlin.as_deref() else {
        return false;
    };
    let prop_by_field: BTreeMap<FieldId, usize> = kd
        .properties
        .iter()
        .enumerate()
        .filter(|(_, p)| p.init.is_none() && p.delegate.is_none() && !p.lateinit && !p.constant)
        .filter_map(|(i, p)| p.field.map(|f| (f, i)))
        .collect();
    if prop_by_field.is_empty() {
        return false;
    }

    let Some(clinit) = c.members.iter_mut().find_map(|m| match m {
        MemberAst::Method(x)
            if x.kind == MethodKind::StaticInit
                && x.hidden.is_none()
                && x.tier <= Tier::Statement =>
        {
            Some(x)
        }
        _ => None,
    }) else {
        return false;
    };

    let mut extracted: Vec<(usize, Expr)> = Vec::new();
    let clinit_locals = clinit.body.locals.clone();
    let empty_allowed = BTreeSet::new();
    let mut kept: Vec<Stmt> = Vec::new();
    let orig = std::mem::take(&mut clinit.body.stmts);
    let mut idx = 0usize;
    while idx < orig.len() {
        let Some(stmt) = orig.get(idx).cloned() else {
            break;
        };
        let mut matched = false;
        if let Stmt::Expr(e) = &stmt {
            if let ExprKind::Assign {
                target,
                op: None,
                value,
            } = &e.kind
            {
                if let ExprKind::Field { obj: None, field } = &target.kind {
                    if let Some(&pi) = prop_by_field.get(field) {
                        let mut rhs = (**value).clone();
                        let rest = orig.get(idx + 1..).unwrap_or(&[]);
                        if inline_preceding_temps_if_closed(
                            &mut kept,
                            &mut rhs,
                            rest,
                            &empty_allowed,
                        ) {
                            extracted.push((pi, rhs));
                            matched = true;
                        }
                    }
                }
            }
        }
        if !matched {
            kept.push(stmt);
        }
        idx += 1;
    }
    clinit.body.stmts = kept;

    if extracted.is_empty() {
        return false;
    }
    if let Some(kd) = c.kotlin.as_deref_mut() {
        let map = merge_locals(&mut kd.locals, &clinit_locals);
        for (pi, mut expr) in extracted {
            remap_expr_locals(&mut expr, &map);
            if let Some(p) = kd.properties.get_mut(pi) {
                p.init = Some(expr);
            }
            kd.init_order
                .push(KInit::Property(u32::try_from(pi).unwrap_or(u32::MAX)));
        }
    }
    true
}

fn default_expr_for_ktype(kty: &KType) -> Option<Expr> {
    if kty.nullable || kty.flexible {
        return Some(Expr {
            kind: ExprKind::Lit(Literal::Null),
            ty: JType::Null,
            prov: None,
        });
    }
    let JType::Prim(p) = kty.ty else {
        return None;
    };
    let lit = match p {
        Prim::Boolean => Literal::Bool(false),
        Prim::Byte => Literal::Byte(0),
        Prim::Short => Literal::Short(0),
        Prim::Char => Literal::Char(0),
        Prim::Int => Literal::Int(0),
        Prim::Long => Literal::Long(0),
        Prim::Float => Literal::Float(0),
        Prim::Double => Literal::Double(0),
        Prim::Void => return None,
    };
    Some(Expr {
        kind: ExprKind::Lit(lit),
        ty: JType::Prim(p),
        prov: None,
    })
}

// ---------------------------------------------------------------------------
// Row 7: `$annotations`
// ---------------------------------------------------------------------------

struct AnnotationsPass;

impl Pass for AnnotationsPass {
    fn name(&self) -> &'static str {
        "$annotations"
    }

    fn targets(&self) -> &'static [IdiomTarget] {
        &[IdiomTarget::Kotlin]
    }

    fn run(&self, unit: &mut UnitAst, facts: &UnitFacts<'_>, fuel: &mut Fuel) -> bool {
        let Some(planned) = planned_of(facts) else {
            return false;
        };
        let kp = &planned.program;
        let mut changed = false;

        let class_ids: Vec<ClassId> = unit
            .classes
            .iter()
            .filter(|c| c.hidden.is_none())
            .map(|c| c.id)
            .collect();

        for cid in class_ids {
            if fuel.consume(1).is_err() {
                return changed;
            }
            let km_props = class_km_properties(kp, cid);
            let groups = kp.facts().property_groups(cid);
            for (i, group) in groups.iter().enumerate() {
                if fuel.consume(1).is_err() {
                    return changed;
                }
                let Some(ann_m) = group.annotations else {
                    continue;
                };
                let info = unit.method(ann_m).and_then(|(_, m)| {
                    if m.hidden.is_some() || !m.access.is_static() || !m.access.is_synthetic() {
                        return None;
                    }
                    let empty = m
                        .body
                        .stmts
                        .iter()
                        .all(|s| matches!(s, Stmt::Comment(_) | Stmt::Return(None)));
                    empty.then(|| m.annotations.clone())
                });
                let Some(anns) = info else {
                    continue;
                };
                // Only hide `$annotations` once its property is folded (or if it has no
                // annotations to lose).
                let prop_slot = unit.class(cid).and_then(|c| {
                    let kd = c.kotlin.as_deref()?;
                    let name = km_props.get(i).map_or("", |p| p.name.as_str());
                    find_property_slot(kd, name, group.field, group.getter)
                });
                let Some(slot) = prop_slot else {
                    continue;
                };
                if let Some(c) = unit.class_mut(cid) {
                    if let Some(kd) = c.kotlin.as_deref_mut() {
                        if let Some(prop) = kd.properties.get_mut(slot as usize) {
                            for a in anns {
                                if !prop.annotations.contains(&a) {
                                    prop.annotations.push(a);
                                }
                            }
                        }
                    }
                    c.kotlin_log.push(("$annotations", KLog::Rewrite));
                }
                let pid = prop_id(cid, slot);
                changed |= hide::hide(
                    unit,
                    MemberKey::Method(ann_m),
                    hidden_by(
                        HideKind::Kotlin(KotlinHide::Annotations(pid)),
                        MemberKey::Class(cid),
                    ),
                );
            }
        }
        changed
    }
}

// ---------------------------------------------------------------------------
// Row 8: `Java property syntax`
// ---------------------------------------------------------------------------

/// Returns whether `desc` is a JDK type that Kotlin maps to a builtin (`dexrs-ast` `MAPPED`:
/// `Any`, `String`, `CharSequence`, `Throwable`, `Number`, `Comparable`, `Enum`, `Cloneable`,
/// `Annotation`, primitive boxes, and the collection/map interfaces).
///
/// Kotlin's synthetic Java property syntax does NOT apply to methods on these mapped builtins
/// (e.g. `list.isEmpty`, `s.bytes`, `e.declaringClass` all fail to compile in kotlinc 2.4.21).
fn is_kotlin_mapped_jdk_type(desc: &str) -> bool {
    matches!(
        desc,
        "Ljava/lang/Object;"
            | "Ljava/lang/String;"
            | "Ljava/lang/CharSequence;"
            | "Ljava/lang/Throwable;"
            | "Ljava/lang/Number;"
            | "Ljava/lang/Comparable;"
            | "Ljava/lang/Enum;"
            | "Ljava/lang/Cloneable;"
            | "Ljava/lang/annotation/Annotation;"
            | "Ljava/lang/Integer;"
            | "Ljava/lang/Long;"
            | "Ljava/lang/Short;"
            | "Ljava/lang/Byte;"
            | "Ljava/lang/Character;"
            | "Ljava/lang/Boolean;"
            | "Ljava/lang/Float;"
            | "Ljava/lang/Double;"
            | "Ljava/lang/Iterable;"
            | "Ljava/util/Iterator;"
            | "Ljava/util/ListIterator;"
            | "Ljava/util/Collection;"
            | "Ljava/util/Set;"
            | "Ljava/util/List;"
            | "Ljava/util/Map;"
            | "Ljava/util/Map$Entry;"
    )
}

struct JavaPropCx<'a, 'p> {
    program: &'a Program<'p>,
    planned: &'a KotlinPlanned,
    facts: &'a UnitFacts<'a>,
    aliases: &'a dexrs_ast::AliasTable,
    in_scope_kotlin_names: BTreeSet<String>,
}

impl JavaPropCx<'_, '_> {
    fn is_java_target_method(&self, m: MethodId) -> bool {
        let s = self.program.symbols();
        let owner_ty = s.method(m).class;
        if is_kotlin_mapped_jdk_type(s.type_desc(owner_ty)) {
            return false;
        }
        if let Some((cd, _)) = self.program.method_def(m) {
            if self
                .facts
                .plan
                .unit_of(cd.id)
                .is_some_and(|u| self.planned.units.is_kotlin_unit(u))
            {
                return false;
            }
        }
        // Exclude Kotlin-library metadata classes (those are Kotlin properties, not Java getters).
        if self.planned.program.library().metadata(owner_ty).is_some() {
            return false;
        }
        true
    }

    fn is_mapped_builtin_call(&self, m: MethodId) -> bool {
        let s = self.program.symbols();
        let env = self.facts.plan.env();
        dexrs_ast::mapped_builtin(s, env, m).is_some()
    }

    /// Checks KOTLIN §4.9 / §5.6 conditions for rewriting `recv.gname()` to `recv.pname`:
    /// - neither declaring class nor `recv_ty` is a Kotlin-mapped JDK builtin;
    /// - no supertype of `recv_ty` is a Kotlin-mapped JDK builtin declaring `(gname, gdesc)`
    ///   (e.g. `ArrayList.isEmpty()` inherits `Collection.isEmpty()`);
    /// - no accessible Java field named `pname` exists on `recv_ty` or its supertypes;
    /// - no Kotlin member/property on `recv_ty`/supertypes or in-scope extension named `pname`.
    fn can_use_java_property(
        &self,
        cur_ty: TypeId,
        recv_ty: TypeId,
        gname: &str,
        gdesc: &str,
        pname: &str,
    ) -> bool {
        let s = self.program.symbols();
        if is_kotlin_mapped_jdk_type(s.type_desc(recv_ty)) {
            return false;
        }
        if self.in_scope_kotlin_names.contains(pname) {
            return false;
        }
        if has_accessible_field(self.program, cur_ty, recv_ty, pname) {
            return false;
        }
        if supertype_blocks_java_property(
            self.program,
            &self.planned.program,
            recv_ty,
            gname,
            gdesc,
            pname,
        ) {
            return false;
        }
        true
    }

    fn find_matching_java_getter(
        &self,
        cur_ty: TypeId,
        recv: &Expr,
        setter: MethodId,
    ) -> Option<(MethodId, MethodId)> {
        let s = self.program.symbols();
        let md = self.program.method_decl(setter)?;
        if !md.access.is_public() || md.access.is_static() {
            return None;
        }
        let sym = s.method(setter);
        let proto = s.get_proto(sym.proto)?;
        if s.type_desc(proto.ret) != "V" || proto.params.len() != 1 {
            return None;
        }
        let param_ty = *proto.params.first()?;
        let sname = self.aliases.method_name(s, setter);
        let rest = sname.strip_prefix("set")?;
        if !rest.chars().next().is_some_and(|c| c.is_ascii_uppercase()) {
            return None;
        }
        let is_bool = s.type_desc(param_ty) == "Z";
        let gdesc = format!("(){}", s.type_desc(param_ty));
        let getter_proto = s.lookup_proto_desc(&gdesc)?;
        let owner = sym.class;
        let cand_names: Vec<String> = if is_bool {
            vec![format!("is{rest}"), format!("get{rest}")]
        } else {
            vec![format!("get{rest}")]
        };
        let recv_ty = recv.ty.class_id().unwrap_or(owner);
        for gname in &cand_names {
            if let Some(gm) = s.lookup_method(owner, gname, getter_proto) {
                if self.is_java_target_method(gm)
                    && !self.is_mapped_builtin_call(gm)
                    && self
                        .program
                        .method_decl(gm)
                        .is_some_and(|gmd| gmd.access.is_public() && !gmd.access.is_static())
                {
                    let Some(pname) = java_property_name(gname, is_bool) else {
                        continue;
                    };
                    if self.can_use_java_property(cur_ty, recv_ty, gname, &gdesc, &pname) {
                        return Some((gm, setter));
                    }
                }
            }
        }
        None
    }
}

/// Checks whether any supertype of `recv_ty` (including `recv_ty` itself) is:
/// - a Kotlin-mapped JDK builtin declaring `(gname, gdesc)` (e.g. `Collection.isEmpty()Z`), OR
/// - a Kotlin class (in `program` or `--kotlin-lib`) declaring a property named `pname` or a
///   method named `gname`.
fn supertype_blocks_java_property(
    program: &Program<'_>,
    kp: &KotlinProgram,
    recv_ty: TypeId,
    gname: &str,
    gdesc: &str,
    pname: &str,
) -> bool {
    let s = program.symbols();
    let mut visited: BTreeSet<TypeId> = BTreeSet::new();
    let mut stack = vec![recv_ty];
    let mut steps = 0usize;
    while let Some(ty) = stack.pop() {
        steps += 1;
        if steps > 64 || !visited.insert(ty) {
            continue;
        }
        let desc = s.type_desc(ty);
        if is_kotlin_mapped_jdk_type(desc) {
            // Check whether this mapped JDK builtin declares `(gname, gdesc)`.
            if let Some(fw) = program.framework().and_then(|set| set.find(desc)) {
                if fw
                    .methods()
                    .any(|m| m.name() == gname && m.descriptor() == gdesc)
                {
                    return true;
                }
            }
            // Also block known mapped-builtin methods even when framework jar is absent.
            if matches!(
                (desc, gname, gdesc),
                (
                    "Ljava/util/Collection;"
                        | "Ljava/util/List;"
                        | "Ljava/util/Set;"
                        | "Ljava/util/Map;"
                        | "Ljava/lang/CharSequence;"
                        | "Ljava/lang/String;",
                    "isEmpty",
                    "()Z"
                ) | ("Ljava/lang/String;", "getBytes", "()[B")
                    | (
                        "Ljava/lang/Enum;",
                        "getDeclaringClass",
                        "()Ljava/lang/Class;"
                    )
                    | (
                        "Ljava/lang/Throwable;",
                        "getMessage" | "getLocalizedMessage",
                        "()Ljava/lang/String;"
                    )
                    | (
                        "Ljava/lang/Throwable;",
                        "getCause",
                        "()Ljava/lang/Throwable;"
                    )
                    | (
                        "Ljava/lang/Throwable;",
                        "getStackTrace",
                        "()[Ljava/lang/StackTraceElement;"
                    )
                    | (
                        "Ljava/lang/Throwable;",
                        "getSuppressed",
                        "()[Ljava/lang/Throwable;"
                    )
                    | ("Ljava/lang/Object;", "getClass", "()Ljava/lang/Class;")
                    | (
                        "Ljava/util/Map$Entry;",
                        "getKey" | "getValue",
                        "()Ljava/lang/Object;"
                    )
                    | (
                        "Ljava/lang/Float;" | "Ljava/lang/Double;",
                        "isNaN" | "isInfinite",
                        "()Z"
                    )
            ) {
                return true;
            }
        }
        if let Some(cid) = program.class_id(ty) {
            for p in class_km_properties(kp, cid) {
                if p.name == pname {
                    return true;
                }
            }
            if let Some(KotlinMetadata::Class(kc)) = kp.metadata(cid).map(|m| &m.metadata) {
                if kc.functions.iter().any(|f| f.name == gname) {
                    return true;
                }
            }
        } else if let Some(KotlinMetadata::Class(kc)) =
            kp.library().metadata(ty).map(|m| &m.metadata)
        {
            if kc.properties.iter().any(|p| p.name == pname)
                || kc.functions.iter().any(|f| f.name == gname)
            {
                return true;
            }
        }
        if let Some(decl) = program.class_decl(ty) {
            if let Some(sc) = decl.superclass {
                stack.push(sc);
            }
            stack.extend(decl.interfaces.iter().copied());
        }
    }
    false
}

/// Collects names of Kotlin extension properties/functions declared in `unit` (or in Kotlin
/// facades of the same package) that could shadow a Java synthetic property in scope (§4.9).
fn collect_in_scope_kotlin_extension_names(
    unit: &UnitAst,
    program: &Program<'_>,
    kp: &KotlinProgram,
) -> BTreeSet<String> {
    let mut names = BTreeSet::new();
    let s = program.symbols();
    let unit_pkg = unit.classes.first().map_or("", |c| {
        let d = s.type_desc(c.ty);
        d.rsplit_once('/').map_or("", |(p, _)| p)
    });
    for c in &unit.classes {
        for p in class_km_properties(kp, c.id) {
            if p.receiver_parameter_type.is_some() {
                names.insert(p.name.clone());
            }
        }
    }
    // Check same-package Kotlin facades for extension properties via the precomputed index.
    for name in kp.index().facade_ext_props_in_package(unit_pkg) {
        names.insert(name.as_ref().to_owned());
    }
    names
}

struct JavaPropertySyntaxPass;

impl Pass for JavaPropertySyntaxPass {
    fn name(&self) -> &'static str {
        "Java property syntax"
    }

    fn targets(&self) -> &'static [IdiomTarget] {
        &[IdiomTarget::Kotlin]
    }

    fn run(&self, unit: &mut UnitAst, facts: &UnitFacts<'_>, fuel: &mut Fuel) -> bool {
        let Some(planned) = planned_of(facts) else {
            return false;
        };
        let program = facts.program;
        let s = program.symbols();
        let aliases = facts.plan.aliases();
        let in_scope_kotlin_names =
            collect_in_scope_kotlin_extension_names(unit, program, &planned.program);
        let cx = JavaPropCx {
            program,
            planned,
            facts,
            aliases,
            in_scope_kotlin_names,
        };
        let mut changed = false;

        for c in &mut unit.classes {
            if c.hidden.is_some() {
                continue;
            }
            let cur_ty = c.ty;
            for mem in &mut c.members {
                let MemberAst::Method(m) = mem else {
                    continue;
                };
                if m.hidden.is_some() || m.has_no_body() {
                    continue;
                }
                if fuel.consume(1).is_err() {
                    return changed;
                }
                let mut m_changed = false;

                // 1. Rewrite getter calls `o.getX()` / `o.isX()` in expressions.
                m_changed |= walk::rewrite_exprs(&mut m.body.stmts, |e| {
                    let ExprKind::Call {
                        recv: Some(recv),
                        target: InvokeTarget::Method(target),
                        kind,
                        args,
                        ..
                    } = &mut e.kind
                    else {
                        return false;
                    };
                    if !args.is_empty()
                        || !matches!(kind, InvokeKind::Virtual | InvokeKind::Interface)
                        || matches!(
                            recv.kind,
                            ExprKind::Super
                                | ExprKind::OuterSuper(_)
                                | ExprKind::Lit(Literal::Null)
                        )
                    {
                        return false;
                    }
                    let target_id = *target;
                    if !cx.is_java_target_method(target_id) || cx.is_mapped_builtin_call(target_id)
                    {
                        return false;
                    }
                    let Some(md) = program.method_decl(target_id) else {
                        return false;
                    };
                    if !md.access.is_public() || md.access.is_static() {
                        return false;
                    }
                    let sym = s.method(target_id);
                    let Some(proto) = s.get_proto(sym.proto) else {
                        return false;
                    };
                    if !proto.params.is_empty() {
                        return false;
                    }
                    let ret_desc = s.type_desc(proto.ret);
                    if ret_desc == "V" {
                        return false;
                    }
                    let is_bool = ret_desc == "Z";
                    let gname = aliases.method_name(s, target_id);
                    let Some(pname) = java_property_name(gname, is_bool) else {
                        return false;
                    };
                    let gdesc = s.proto_descriptor(sym.proto);
                    let recv_ty = recv.ty.class_id().unwrap_or(sym.class);
                    if !cx.can_use_java_property(cur_ty, recv_ty, gname, &gdesc, &pname) {
                        return false;
                    }
                    let taken_recv = recv.clone();
                    e.kind = ExprKind::PropertyRead {
                        recv: Some(taken_recv),
                        prop: PropRef::JavaGetter {
                            get: target_id,
                            set: None,
                        },
                    };
                    true
                })
                .changed;

                // 2. Rewrite setter calls `o.setX(v)` in statement position when a matching
                //    public instance getter `getX()T` / `isX()Z` exists and no field/Kotlin member
                //    shadows it.
                m_changed |= rewrite_java_setter_stmts(&mut m.body.stmts, &cx, cur_ty, 0);

                if m_changed {
                    m.kotlin_log.push(("Java property syntax", KLog::Rewrite));
                    changed = true;
                }
            }
        }
        changed
    }
}

fn rewrite_java_setter_stmts(
    stmts: &mut [Stmt],
    cx: &JavaPropCx<'_, '_>,
    cur_ty: TypeId,
    depth: usize,
) -> bool {
    if depth >= 128 {
        return false;
    }
    let mut changed = false;
    for stmt in stmts {
        if let Stmt::Expr(e) = stmt {
            let setter_match = if let ExprKind::Call {
                recv: Some(recv),
                target: InvokeTarget::Method(target),
                kind,
                args,
                ..
            } = &e.kind
            {
                if args.len() == 1
                    && matches!(kind, InvokeKind::Virtual | InvokeKind::Interface)
                    && !matches!(
                        recv.kind,
                        ExprKind::Super | ExprKind::OuterSuper(_) | ExprKind::Lit(Literal::Null)
                    )
                    && cx.is_java_target_method(*target)
                    && !cx.is_mapped_builtin_call(*target)
                {
                    cx.find_matching_java_getter(cur_ty, recv, *target)
                } else {
                    None
                }
            } else {
                None
            };
            if let Some((getter_id, setter_id)) = setter_match {
                if let ExprKind::Call { recv, args, .. } = &mut e.kind {
                    if let (Some(r), Some(val)) = (recv.take(), args.pop()) {
                        let lhs = Expr {
                            kind: ExprKind::PropertyRead {
                                recv: Some(r),
                                prop: PropRef::JavaGetter {
                                    get: getter_id,
                                    set: Some(setter_id),
                                },
                            },
                            ty: val.ty.clone(),
                            prov: e.prov,
                        };
                        e.kind = ExprKind::Assign {
                            target: Box::new(lhs),
                            op: None,
                            value: Box::new(val),
                        };
                        changed = true;
                        continue;
                    }
                }
            }
        }
        walk::stmt_parts_mut(stmt, &mut |part| {
            if let walk::PartMut::Stmts(ss) = part {
                changed |= rewrite_java_setter_stmts(ss, cx, cur_ty, depth + 1);
            }
        });
    }
    changed
}

fn log_once(log: &mut Vec<(&'static str, KLog)>, pass: &'static str, entry: KLog) {
    if !log.iter().any(|(p, e)| *p == pass && *e == entry) {
        log.push((pass, entry));
    }
}

/// Derives the Kotlin synthetic property name for a Java getter (`getURL` -> `url`,
/// `getName` -> `name`, `isActive` -> `isActive`; `docs/KOTLIN.md` §5.6).
fn java_property_name(getter: &str, is_bool: bool) -> Option<String> {
    if is_bool
        && getter.starts_with("is")
        && getter.as_bytes().get(2).is_some_and(u8::is_ascii_uppercase)
    {
        return Some(getter.to_owned());
    }
    let rest = getter.strip_prefix("get")?;
    let first = rest.chars().next()?;
    if !first.is_ascii_uppercase() {
        return None;
    }
    // Decapitalize leading uppercase run per Kotlin's `capitalizeDecapitalize`:
    // `getURL` -> `url`, `getURLConnection` -> `urlConnection`, `getX` -> `x`.
    let bytes = rest.as_bytes();
    let mut upper_end = 0usize;
    while bytes.get(upper_end).is_some_and(u8::is_ascii_uppercase) {
        upper_end += 1;
    }
    let decap_end = if upper_end == bytes.len() || upper_end == 1 {
        upper_end
    } else {
        upper_end - 1
    };
    let head = rest.get(..decap_end)?;
    let tail = rest.get(decap_end..)?;
    let mut out = String::with_capacity(rest.len());
    out.push_str(&head.to_ascii_lowercase());
    out.push_str(tail);
    Some(out)
}

/// Checks whether `recv_ty` or any of its supertypes declares a field named `name` accessible
/// from `from_ty` (`docs/KOTLIN.md` §5.6).
fn has_accessible_field(
    program: &Program<'_>,
    from_ty: TypeId,
    recv_ty: TypeId,
    name: &str,
) -> bool {
    let s = program.symbols();
    let mut visited: BTreeSet<TypeId> = BTreeSet::new();
    let mut stack = vec![recv_ty];
    let mut steps = 0usize;
    while let Some(ty) = stack.pop() {
        steps += 1;
        if steps > 128 || !visited.insert(ty) {
            continue;
        }
        if let Some(def) = program.class(ty) {
            for f in &def.fields {
                if s.get_string(s.field(f.id).name) == Some(name) {
                    let accessible = f.access.is_public()
                        || f.access.is_protected()
                        || (!f.access.is_private() && same_pkg(s, from_ty, ty))
                        || from_ty == ty;
                    if accessible {
                        return true;
                    }
                }
            }
            if let Some(sup) = def.superclass {
                stack.push(sup);
            }
            stack.extend(def.interfaces.iter().copied());
        } else if let Some(fw) = program
            .framework()
            .and_then(|set| set.find(s.type_desc(ty)))
        {
            for f in fw.fields() {
                if f.name() == name {
                    let acc = dexrs_model::AccessFlags(f.access());
                    if acc.is_public() || acc.is_protected() {
                        return true;
                    }
                }
            }
            if let Some(sup) = program.class_decl(ty) {
                if let Some(sc) = sup.superclass {
                    stack.push(sc);
                }
                stack.extend(sup.interfaces.iter().copied());
            }
        }
    }
    false
}

fn same_pkg(s: &dexrs_model::Symbols, a: TypeId, b: TypeId) -> bool {
    let pkg = |t: TypeId| {
        let d = s.type_desc(t);
        d.rsplit_once('/').map_or("", |(p, _)| p)
    };
    pkg(a) == pkg(b)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An `init` block ends where a property initialiser stands, so it must not end while a
    /// later statement still uses a variable it declares.
    #[test]
    fn an_init_block_keeps_the_uses_of_its_variables() {
        let read = |l: u32| Stmt::Expr(Expr::local(LocalId(l), JType::INT));
        let init = [Stmt::Declare {
            local: LocalId(1),
            init: Some(Expr::lit(Literal::Int(7), JType::INT)),
        }];
        assert!(declares_for(&init, &[read(0), read(1)]));
        assert!(!declares_for(&init, &[read(0)]));
    }
}
