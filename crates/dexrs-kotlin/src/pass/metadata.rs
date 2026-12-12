//! `docs/KOTLIN.md` §4.1, Metadata and generated members: all 10 rows, plus metadata-driven
//! `ClassAst::kotlin` and `MethodAst::kotlin` declaration population.

pub(crate) mod km_ast;

use std::collections::{BTreeMap, BTreeSet};

use dexrs_ast::{
    ClassAst, Expr, ExprKind, HideKind, JBinOp, JType, JTypeVarOwner, JvmDefaultMode, KClassKind,
    KFlags, KLog, KNull, KType, KVisibility, KotlinHide, Literal, LocalDecl, LocalId, MemberAst,
    MemberKey, MethodAst, MethodKind, Modality, Stmt, SynthMethodAst, Tier, UnitAst,
};
use dexrs_idioms::{IdiomTarget, Pass, RefKey, UnitFacts, hide, walk};
use dexrs_ir::{Fuel, InvokeKind, InvokeTarget};
use dexrs_model::{AccessFlags, ClassId, FieldId, MethodId, Program, TypeId};

use self::km_ast::{
    OverrideCache, build_class_decl, build_fun_decl, collect_used_locals_in_stmts,
    generic_bridge_target, hidden_by, merge_locals, planned_of, remap_stmts_locals,
    substitute_local_in_stmts,
};
use super::{KotlinRow, RowScope};
use crate::km::KmClassKind;
use crate::metadata::KotlinMetadata;
use crate::plan::index::MemberDeclKind;
use crate::plan::languages::{
    default_impls_interface_type, is_default_impls_of_interface, is_default_impls_type,
};
use crate::plan::runtime::RuntimeRole;
use crate::plan::{KotlinProgram, shape};

static METADATA_ANNOTATIONS: MetadataAnnotationsPass = MetadataAnnotationsPass;
static IMPLICIT_UNIT: ImplicitUnitPass = ImplicitUnitPass;
static STATIC_BLOCK: StaticBlockPass = StaticBlockPass;
static INLINE_MARKERS: InlineMarkersPass = InlineMarkersPass;
static REIFIED_MARKER: ReifiedMarkerPass = ReifiedMarkerPass;
static INTERFACE_DEFAULTS_ENABLE: InterfaceDefaultsEnablePass = InterfaceDefaultsEnablePass;
static INTERFACE_DEFAULTS_DISABLE: InterfaceDefaultsDisablePass = InterfaceDefaultsDisablePass;
static NO_JVM_DEFAULT_INTERFACES: NoJvmDefaultInterfacesPass = NoJvmDefaultInterfacesPass;
static ENUM_ENTRIES: EnumEntriesPass = EnumEntriesPass;
static FOR_INLINE_COPIES: ForInlineCopiesPass = ForInlineCopiesPass;

/// This section's rows, in the order of `docs/KOTLIN.md` §4.1's table.
pub(crate) static ROWS: &[KotlinRow] = &[
    KotlinRow::late(&METADATA_ANNOTATIONS, RowScope::Class, "4.1"),
    KotlinRow::late(&IMPLICIT_UNIT, RowScope::Body, "4.1"),
    KotlinRow::late(&STATIC_BLOCK, RowScope::Class, "4.1"),
    KotlinRow::late(&INLINE_MARKERS, RowScope::Body, "4.1"),
    KotlinRow::late(&REIFIED_MARKER, RowScope::Body, "4.1"),
    KotlinRow::late(&INTERFACE_DEFAULTS_ENABLE, RowScope::Class, "4.1"),
    KotlinRow::late(&INTERFACE_DEFAULTS_DISABLE, RowScope::Class, "4.1"),
    KotlinRow::late(&NO_JVM_DEFAULT_INTERFACES, RowScope::Class, "4.1"),
    KotlinRow::late(&ENUM_ENTRIES, RowScope::Class, "4.1"),
    KotlinRow::late(&FOR_INLINE_COPIES, RowScope::Class, "4.1"),
];

/// Metadata / compiler-internal class annotations stripped from Kotlin classes (§4.1).
const METADATA_ANNOTATION_DESCS: &[&str] = &[
    "Lkotlin/Metadata;",
    "Lkotlin/coroutines/jvm/internal/DebugMetadata;",
    "Ldalvik/annotation/SourceDebugExtension;",
    "Lkotlin/jvm/internal/SourceDebugExtension;",
];

// ---------------------------------------------------------------------------
// Row 1: `metadata annotations` (also populates metadata-driven declarations)
// ---------------------------------------------------------------------------

struct MetadataAnnotationsPass;

impl Pass for MetadataAnnotationsPass {
    fn name(&self) -> &'static str {
        "metadata annotations"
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
        let debug_meta_tys: BTreeSet<TypeId> = kp
            .runtime()
            .types(RuntimeRole::DebugMetadata)
            .into_iter()
            .collect();
        let mut changed = false;
        let mut overrides_cache = OverrideCache::default();

        let mut hide_k4_facades: Vec<ClassId> = Vec::new();

        for class in &mut unit.classes {
            if fuel.consume(1).is_err() {
                return changed;
            }
            if class.hidden.is_some() {
                continue;
            }

            // 0. If `class` is an enum whose constants already absorbed a nested `EnumEntry`
            //    subclass into `enum_constants[i].body`, drop the duplicate `MemberAst::Class`
            //    so the Kotlin printer does not emit the enum entry both as a constant body and
            //    as a nested `internal class`.
            if !class.enum_constants.is_empty() {
                let absorbed: BTreeSet<ClassId> =
                    class.enum_constants.iter().filter_map(|k| k.body).collect();
                if !absorbed.is_empty() {
                    let before_m = class.members.len();
                    class
                        .members
                        .retain(|m| !matches!(m, MemberAst::Class(sub) if absorbed.contains(sub)));
                    if class.members.len() != before_m {
                        changed = true;
                    }
                }
            }

            // 1. Strip metadata / debug-metadata / SMAP annotations.
            let before = class.annotations.len();
            class.annotations.retain(|a| {
                !debug_meta_tys.contains(&a.ty)
                    && !METADATA_ANNOTATION_DESCS.contains(&s.type_desc(a.ty))
            });
            if class.annotations.len() != before {
                class
                    .kotlin_log
                    .push(("metadata annotations", KLog::Rewrite));
                changed = true;
            }

            let Some(meta) = kp.metadata(class.id) else {
                continue;
            };

            // 2. Multi-file class facade (k = 4): `languages` only keeps it Kotlin when every
            //    method is a pure forwarder to its k = 5 parts; hide it per KOTLIN §1.3.
            if matches!(meta.metadata, KotlinMetadata::MultiFileClassFacade(_)) {
                hide_k4_facades.push(class.id);
                continue;
            }

            // 3. Populate `class.kotlin` from metadata when not yet set.
            //    Skip `AnnotationClass` (printed cleanly by `kt_jvm_class_header` +
            //    `kt_annotation_params`) and `EnumEntry` (absorbed into enum constant body).
            if class.kotlin.is_none() {
                match &meta.metadata {
                    KotlinMetadata::Class(kc)
                        if !matches!(
                            kc.flags.kind(),
                            Some(KmClassKind::AnnotationClass | KmClassKind::EnumEntry)
                        ) =>
                    {
                        let decl = build_class_decl(program, kp, class, kc);
                        class.kotlin = Some(Box::new(decl));
                        changed = true;
                    }
                    KotlinMetadata::FileFacade(_) | KotlinMetadata::MultiFileClassPart { .. } => {
                        class.kotlin =
                            Some(Box::new(dexrs_ast::KotlinClassDecl::new(KClassKind::Class)));
                        changed = true;
                    }
                    KotlinMetadata::Class(_)
                    | KotlinMetadata::SyntheticClass(_)
                    | KotlinMetadata::MultiFileClassFacade(_)
                    | KotlinMetadata::Unknown => {}
                }
            }

            // 4. Populate `method.kotlin` from `KmFunction` metadata for non-hidden methods.
            let is_value_class = matches!(
                &meta.metadata,
                KotlinMetadata::Class(kc) if kc.flags.is_value()
            );
            let class_snapshot = ClassHeaderSnapshot {
                id: class.id,
                ty: class.ty,
                kind: class.kind,
                is_iface: class.kind.is_interface()
                    || class.kotlin.as_deref().is_some_and(|k| {
                        matches!(k.kind, KClassKind::Interface | KClassKind::FunInterface)
                    }),
            };
            for mem in &mut class.members {
                let MemberAst::Method(m) = mem else {
                    continue;
                };
                if m.hidden.is_some()
                    || m.kotlin.is_some()
                    || matches!(m.kind, MethodKind::Constructor | MethodKind::StaticInit)
                {
                    continue;
                }
                if fuel.consume(1).is_err() {
                    return changed;
                }
                let Some(decl) = kp.decl_of_method(m.id) else {
                    continue;
                };
                if decl.class != class_snapshot.id {
                    continue;
                }
                let MemberDeclKind::Function(_) = decl.kind else {
                    continue;
                };
                // Value-class static `-impl` members are handled by `data::VALUE_CLASS`.
                if is_value_class && m.access.is_static() {
                    continue;
                }
                let Some(kf) = kp.index().function(decl) else {
                    continue;
                };
                // Use a lightweight view to build `KotlinFunDecl` without re-borrowing `class`.
                if let Some(fun_decl) = build_fun_decl_from_snapshot(
                    program,
                    kp,
                    &class_snapshot,
                    m,
                    kf,
                    &mut overrides_cache,
                    fuel,
                ) {
                    m.kotlin = Some(Box::new(fun_decl));
                    changed = true;
                }
            }
        }

        for cid in hide_k4_facades {
            changed |= hide::hide(
                unit,
                MemberKey::Class(cid),
                hidden_by(
                    HideKind::Pass("metadata annotations"),
                    MemberKey::Class(cid),
                ),
            );
        }

        // Hide d8's synthetic `com.android.tools.r8.annotations.LambdaMethod` annotation class
        // once all lambda classes referencing it in this unit have been folded (K3's
        // `ClassLambdaPass` runs after `COMMON`'s `Lambdas` pass).
        let lambda_method_cids: Vec<(ClassId, TypeId)> = unit
            .classes
            .iter()
            .filter(|c| {
                c.hidden.is_none()
                    && c.access.is_synthetic()
                    && s.type_desc(c.ty) == "Lcom/android/tools/r8/annotations/LambdaMethod;"
            })
            .map(|c| (c.id, c.ty))
            .collect();
        for (lm_cid, lm_ty) in lambda_method_cids {
            let still_used = unit.classes.iter().any(|c| {
                c.hidden.is_none() && c.id != lm_cid && c.annotations.iter().any(|a| a.ty == lm_ty)
            });
            if !still_used {
                changed |= hide::hide(
                    unit,
                    MemberKey::Class(lm_cid),
                    hidden_by(
                        HideKind::Pass("metadata annotations"),
                        MemberKey::Class(lm_cid),
                    ),
                );
            }
        }

        changed
    }
}

struct ClassHeaderSnapshot {
    id: ClassId,
    ty: TypeId,
    kind: dexrs_ast::JClassKind,
    is_iface: bool,
}

fn build_fun_decl_from_snapshot(
    program: &Program<'_>,
    kp: &KotlinProgram,
    snap: &ClassHeaderSnapshot,
    m: &mut MethodAst,
    kf: &crate::km::KmFunction,
    overrides_cache: &mut OverrideCache,
    fuel: &mut Fuel,
) -> Option<dexrs_ast::KotlinFunDecl> {
    let mut dummy = ClassAst::new(snap.id, snap.ty, AccessFlags::PUBLIC);
    dummy.kind = snap.kind;
    if snap.is_iface {
        dummy.kind = dexrs_ast::JClassKind::Interface;
    }
    build_fun_decl(program, kp, &dummy, m, kf, overrides_cache, fuel)
}

// ---------------------------------------------------------------------------
// Row 2: `implicit Unit`
// ---------------------------------------------------------------------------

struct ImplicitUnitPass;

impl Pass for ImplicitUnitPass {
    fn name(&self) -> &'static str {
        "implicit Unit"
    }

    fn targets(&self) -> &'static [IdiomTarget] {
        &[IdiomTarget::Kotlin]
    }

    fn run(&self, unit: &mut UnitAst, facts: &UnitFacts<'_>, fuel: &mut Fuel) -> bool {
        let Some(planned) = planned_of(facts) else {
            return false;
        };
        let kp = &planned.program;
        let s = facts.symbols();
        let unit_fields: BTreeSet<FieldId> =
            kp.runtime().fields(RuntimeRole::Unit).into_iter().collect();
        let unit_types: BTreeSet<TypeId> = kp
            .runtime()
            .types(RuntimeRole::Unit)
            .into_iter()
            .chain(s.lookup_type("Lkotlin/Unit;"))
            .collect();

        let is_unit_expr = |e: &Expr| -> bool {
            match &e.kind {
                ExprKind::Field { obj: None, field } => {
                    unit_fields.contains(field)
                        || (s.get_string(s.field(*field).name) == Some("INSTANCE")
                            && s.type_desc(s.field(*field).class) == "Lkotlin/Unit;")
                }
                ExprKind::ObjectRef(ty) => unit_types.contains(ty),
                _ => false,
            }
        };

        let mut changed = false;
        for class in &mut unit.classes {
            if class.hidden.is_some() {
                continue;
            }
            for mem in &mut class.members {
                let MemberAst::Method(m) = mem else {
                    continue;
                };
                if m.hidden.is_some() || m.has_no_body() {
                    continue;
                }
                if fuel.consume(1).is_err() {
                    return changed;
                }
                let returns_unit = match m.kotlin.as_deref() {
                    Some(kf) => kf.ret.ty.is_void() && kf.ret.fun_type.is_none(),
                    None => m.ret.is_void(),
                };
                let mut m_changed =
                    drop_unit_stmts(&mut m.body.stmts, returns_unit, &is_unit_expr, 0);
                if returns_unit && matches!(m.body.stmts.last(), Some(Stmt::Return(None))) {
                    m.body.stmts.pop();
                    m_changed = true;
                }
                if m_changed {
                    m.kotlin_log.push(("implicit Unit", KLog::Rewrite));
                    changed = true;
                }
            }
        }
        changed
    }
}

fn drop_unit_stmts(
    stmts: &mut Vec<Stmt>,
    returns_unit: bool,
    is_unit_expr: &dyn Fn(&Expr) -> bool,
    depth: usize,
) -> bool {
    if depth >= 128 {
        return false;
    }
    let mut changed = false;
    stmts.retain_mut(|stmt| {
        if matches!(stmt, Stmt::Expr(e) if is_unit_expr(e)) {
            changed = true;
            return false;
        }
        if returns_unit {
            if let Stmt::Return(Some(e)) = stmt {
                if is_unit_expr(e) {
                    *stmt = Stmt::Return(None);
                    changed = true;
                }
            }
        }
        walk::stmt_parts_mut(stmt, &mut |part| match part {
            walk::PartMut::Stmts(ss) => {
                changed |= drop_unit_stmts(ss, returns_unit, is_unit_expr, depth + 1);
            }
            walk::PartMut::Stmt(s) => {
                if returns_unit {
                    if let Stmt::Return(Some(e)) = s {
                        if is_unit_expr(e) {
                            *s = Stmt::Return(None);
                            changed = true;
                        }
                    }
                }
            }
            walk::PartMut::Expr(_) => {}
        });
        true
    });
    changed
}

// ---------------------------------------------------------------------------
// Row 3: `static block`
// ---------------------------------------------------------------------------

struct StaticBlockPass;

impl Pass for StaticBlockPass {
    fn name(&self) -> &'static str {
        "static block"
    }

    fn targets(&self) -> &'static [IdiomTarget] {
        &[IdiomTarget::Kotlin]
    }

    fn run(&self, unit: &mut UnitAst, _facts: &UnitFacts<'_>, fuel: &mut Fuel) -> bool {
        let mut to_hide: Vec<(ClassId, MethodId)> = Vec::new();
        for c in &unit.classes {
            if fuel.consume(1).is_err() {
                break;
            }
            if c.hidden.is_some() {
                continue;
            }
            for m in c.methods() {
                if m.kind != MethodKind::StaticInit || m.hidden.is_some() {
                    continue;
                }
                let empty = m
                    .body
                    .stmts
                    .iter()
                    .all(|s| matches!(s, Stmt::Comment(_) | Stmt::Return(None)));
                if empty {
                    to_hide.push((c.id, m.id));
                }
            }
        }
        let mut changed = false;
        for (cid, mid) in to_hide {
            if hide::hide(
                unit,
                MemberKey::Method(mid),
                hidden_by(HideKind::Pass("static block"), MemberKey::Class(cid)),
            ) {
                if let Some(c) = unit.class_mut(cid) {
                    c.kotlin_log.push(("static block", KLog::Rewrite));
                }
                changed = true;
            }
        }
        changed
    }
}

// ---------------------------------------------------------------------------
// Row 4: `inline markers`
// ---------------------------------------------------------------------------

struct InlineMarkersPass;

impl Pass for InlineMarkersPass {
    fn name(&self) -> &'static str {
        "inline markers"
    }

    fn targets(&self) -> &'static [IdiomTarget] {
        &[IdiomTarget::Kotlin]
    }

    fn run(&self, unit: &mut UnitAst, facts: &UnitFacts<'_>, fuel: &mut Fuel) -> bool {
        let s = facts.symbols();
        let mut changed = false;
        for class in &mut unit.classes {
            if class.hidden.is_some() {
                continue;
            }
            for mem in &mut class.members {
                let MemberAst::Method(m) = mem else {
                    continue;
                };
                if m.hidden.is_some() || m.has_no_body() {
                    continue;
                }
                if fuel.consume(1).is_err() {
                    return changed;
                }
                let markers: BTreeSet<LocalId> = m
                    .body
                    .locals
                    .iter()
                    .enumerate()
                    .filter_map(|(i, d)| {
                        let name = match d.name_hint.as_ref()? {
                            dexrs_ast::NameHint::Dex(sid) => s.get_string(*sid)?,
                            other => other.text()?,
                        };
                        if name.starts_with("$i$f$") || name.starts_with("$i$a$") {
                            LocalId::from_index(i)
                        } else {
                            None
                        }
                    })
                    .collect();
                if markers.is_empty() {
                    continue;
                }
                // Keep only markers whose occurrences are zero (only `Declare { local, init: Some(0) }`).
                let Some(used_locals) = collect_used_locals_in_stmts(&m.body.stmts) else {
                    continue;
                };
                let unused: BTreeSet<LocalId> = markers
                    .into_iter()
                    .filter(|l| !used_locals.contains(l))
                    .collect();
                if unused.is_empty() {
                    continue;
                }
                if remove_inline_marker_decls(&mut m.body.stmts, &unused, 0) {
                    m.kotlin_log.push(("inline markers", KLog::Rewrite));
                    changed = true;
                }
            }
        }
        changed
    }
}

fn remove_inline_marker_decls(
    stmts: &mut Vec<Stmt>,
    unused: &BTreeSet<LocalId>,
    depth: usize,
) -> bool {
    if depth >= 128 {
        return false;
    }
    let mut changed = false;
    stmts.retain_mut(|s| {
        if matches!(
            s,
            Stmt::Declare {
                local,
                init: Some(Expr {
                    kind: ExprKind::Lit(Literal::Int(0)),
                    ..
                }) | None,
            } if unused.contains(local)
        ) {
            changed = true;
            return false;
        }
        walk::stmt_parts_mut(s, &mut |part| {
            if let walk::PartMut::Stmts(ss) = part {
                changed |= remove_inline_marker_decls(ss, unused, depth + 1);
            }
        });
        true
    });
    changed
}

// ---------------------------------------------------------------------------
// Row 5: `reified marker`
// ---------------------------------------------------------------------------

struct ReifiedMarkerPass;

impl Pass for ReifiedMarkerPass {
    fn name(&self) -> &'static str {
        "reified marker"
    }

    fn targets(&self) -> &'static [IdiomTarget] {
        &[IdiomTarget::Kotlin]
    }

    fn run(&self, unit: &mut UnitAst, facts: &UnitFacts<'_>, fuel: &mut Fuel) -> bool {
        let Some(planned) = planned_of(facts) else {
            return false;
        };
        let kp = &planned.program;
        let s = facts.symbols();
        let marker_methods: BTreeSet<MethodId> = kp
            .runtime()
            .methods(RuntimeRole::ReifiedOperationMarker)
            .into_iter()
            .collect();
        let object_ty = facts.program.object_type();
        let mut changed = false;

        for class in &mut unit.classes {
            if class.hidden.is_some() {
                continue;
            }
            for mem in &mut class.members {
                let MemberAst::Method(m) = mem else {
                    continue;
                };
                if m.hidden.is_some() || m.has_no_body() || !m.access.is_synthetic() {
                    continue;
                }
                if fuel.consume(1).is_err() {
                    return changed;
                }
                let Some(decl) = kp.decl_of_method(m.id) else {
                    continue;
                };
                let Some(kf) = kp.index().function(decl) else {
                    continue;
                };
                if !kf.flags.is_inline() {
                    continue;
                }
                let reified_names: BTreeSet<&str> = kf
                    .type_parameters
                    .iter()
                    .filter(|tp| tp.flags.is_reified())
                    .map(|tp| tp.name.as_str())
                    .collect();
                if reified_names.is_empty() {
                    continue;
                }
                // Pre-check before cloning `m.body.stmts` to avoid quadratic work across rounds.
                if !stmts_have_reified_marker(&m.body.stmts, &marker_methods, s, 0) {
                    continue;
                }
                let reified_non_null: BTreeSet<&str> = kf
                    .type_parameters
                    .iter()
                    .filter(|tp| {
                        tp.flags.is_reified() && tp.upper_bounds.iter().any(|b| !b.is_nullable())
                    })
                    .map(|tp| tp.name.as_str())
                    .collect();

                let ctx = ReifiedCtx {
                    marker_methods: &marker_methods,
                    symbols: s,
                    object_ty,
                    reified_names: &reified_names,
                    reified_non_null: &reified_non_null,
                    locals: &m.body.locals,
                };

                // Scan for markers in a clone first so partial rewrites never happen if any
                // marker is refused (e.g. kind 6 `typeOf` or kind 7 `catch`).
                let mut probe = m.body.stmts.clone();
                match rewrite_reified_stmts(&mut probe, &ctx, 0) {
                    Ok(true) => {
                        m.body.stmts = probe;
                        m.kotlin_log.push(("reified marker", KLog::Rewrite));
                        changed = true;
                    }
                    Ok(false) => {}
                    Err(why) => {
                        log_once(
                            &mut m.kotlin_log,
                            "reified marker",
                            KLog::Refused(why.into()),
                        );
                    }
                }
            }
        }
        changed
    }
}

struct ReifiedCtx<'a> {
    marker_methods: &'a BTreeSet<MethodId>,
    symbols: &'a dexrs_model::Symbols,
    object_ty: TypeId,
    reified_names: &'a BTreeSet<&'a str>,
    reified_non_null: &'a BTreeSet<&'a str>,
    locals: &'a [LocalDecl],
}

fn stmts_have_reified_marker(
    stmts: &[Stmt],
    marker_methods: &BTreeSet<MethodId>,
    symbols: &dexrs_model::Symbols,
    depth: usize,
) -> bool {
    if depth >= 128 {
        return false;
    }
    for st in stmts {
        if match_reified_marker(st, marker_methods, symbols).is_some() {
            return true;
        }
        let mut found = false;
        walk::stmt_parts(st, &mut |part| {
            if !found {
                if let walk::Part::Stmts(ss) = part {
                    found = stmts_have_reified_marker(ss, marker_methods, symbols, depth + 1);
                }
            }
        });
        if found {
            return true;
        }
    }
    false
}

fn match_reified_marker(
    stmt: &Stmt,
    marker_methods: &BTreeSet<MethodId>,
    symbols: &dexrs_model::Symbols,
) -> Option<(i32, String)> {
    let Stmt::Expr(e) = stmt else {
        return None;
    };
    let ExprKind::Call {
        target: InvokeTarget::Method(m),
        args,
        ..
    } = &e.kind
    else {
        return None;
    };
    let is_marker = marker_methods.contains(m)
        || (symbols.get_string(symbols.method(*m).name) == Some("reifiedOperationMarker")
            && symbols.type_desc(symbols.method(*m).class) == "Lkotlin/jvm/internal/Intrinsics;");
    if !is_marker {
        return None;
    }
    let [a0, a1] = args.as_slice() else {
        return None;
    };
    let ExprKind::Lit(Literal::Int(k)) = a0.kind else {
        return None;
    };
    let ExprKind::Lit(Literal::Str(ref js)) = a1.kind else {
        return None;
    };
    let name = String::from_utf16(js.units()).ok()?;
    Some((k, name))
}

fn rewrite_reified_stmts(
    stmts: &mut Vec<Stmt>,
    ctx: &ReifiedCtx<'_>,
    depth: usize,
) -> Result<bool, &'static str> {
    if depth >= 128 {
        return Ok(false);
    }
    let mut changed = false;
    let orig = std::mem::take(stmts);
    let mut out = Vec::with_capacity(orig.len());
    let mut iter = orig.into_iter().peekable();

    while let Some(mut st) = iter.next() {
        if let Some((k, t_name)) = match_reified_marker(&st, ctx.marker_methods, ctx.symbols) {
            if k == 6 || k == 7 {
                return Err("unsupported reified marker kind (typeOf/catch)");
            }
            let (base, nullable) = t_name
                .strip_suffix('?')
                .map_or((t_name.as_str(), false), |b| (b, true));
            if !(0..=4).contains(&k) || !ctx.reified_names.contains(base) {
                return Err("unrecognised reified marker");
            }
            let Some(mut next) = iter.next() else {
                return Err("reified marker without following placeholder");
            };
            apply_reified_placeholder(&mut next, k, base, nullable, ctx)?;
            changed = true;
            // Recurse into any nested blocks of `next` before pushing.
            rewrite_reified_stmt_children(&mut next, ctx, depth, &mut changed)?;
            out.push(next);
            continue;
        }
        rewrite_reified_stmt_children(&mut st, ctx, depth, &mut changed)?;
        out.push(st);
    }

    *stmts = out;
    Ok(changed)
}

fn rewrite_reified_stmt_children(
    st: &mut Stmt,
    ctx: &ReifiedCtx<'_>,
    depth: usize,
    changed: &mut bool,
) -> Result<(), &'static str> {
    let mut err = None;
    walk::stmt_parts_mut(st, &mut |part| {
        if err.is_some() {
            return;
        }
        if let walk::PartMut::Stmts(ss) = part {
            match rewrite_reified_stmts(ss, ctx, depth + 1) {
                Ok(c) => *changed |= c,
                Err(e) => err = Some(e),
            }
        }
    });
    if let Some(e) = err {
        return Err(e);
    }
    Ok(())
}

fn is_object_jtype(ty: &JType, object_ty: TypeId) -> bool {
    matches!(ty, JType::Class { ty: t, .. } if *t == object_ty)
}

fn expr_known_non_null(e: &Expr, locals: &[LocalDecl]) -> bool {
    if dexrs_ast::kotlin_cast_prints_non_null(e) {
        return true;
    }
    if let ExprKind::Local(id) = e.kind {
        return locals
            .get(id.index())
            .and_then(|d| d.kotlin.as_ref())
            .is_some_and(|kl| kl.null == KNull::NotNull);
    }
    false
}

fn matches_placeholder_expr(e: &Expr, k: i32, object_ty: TypeId) -> bool {
    match (k, &e.kind) {
        (0, ExprKind::NewArray { ty, init: None, .. }) => {
            matches!(ty, JType::Array(elem) if is_object_jtype(elem, object_ty))
        }
        (1 | 2, ExprKind::Cast { ty, .. }) => is_object_jtype(ty, object_ty),
        (2, ExprKind::Cond { c, e: else_, .. }) => {
            matches!(c.kind, ExprKind::InstanceOf { ref ty, .. } if is_object_jtype(ty, object_ty))
                && matches!(else_.kind, ExprKind::Lit(Literal::Null))
        }
        (3, ExprKind::InstanceOf { ty, .. }) | (4, ExprKind::ClassLit(ty)) => {
            is_object_jtype(ty, object_ty)
        }
        _ => false,
    }
}

/// Counts matching placeholder expressions in `stmt`'s direct expression trees (without crossing
/// into nested statement blocks, lambdas, or inner branches).
fn count_direct_placeholders(stmt: &Stmt, k: i32, object_ty: TypeId) -> usize {
    let mut count = 0usize;
    let mut visit = |e: &Expr| {
        let _ = walk::for_each_expr_in(e, &mut |sub| {
            if matches_placeholder_expr(sub, k, object_ty) {
                count = count.saturating_add(1);
            }
        });
    };
    match stmt {
        Stmt::Return(Some(e))
        | Stmt::Throw(e)
        | Stmt::Declare { init: Some(e), .. }
        | Stmt::Expr(e) => visit(e),
        Stmt::If { cond, .. } | Stmt::While { cond, .. } => visit(cond),
        _ => {}
    }
    count
}

fn apply_reified_placeholder(
    stmt: &mut Stmt,
    k: i32,
    base_name: &str,
    nullable: bool,
    ctx: &ReifiedCtx<'_>,
) -> Result<(), &'static str> {
    if k == 4 && nullable {
        return Err("nullable reified ::class.java is invalid");
    }
    let tv = JType::TypeVar {
        owner: JTypeVarOwner::Synth,
        index: 0,
        name: base_name.into(),
    };

    let count = count_direct_placeholders(stmt, k, ctx.object_ty);
    if count > 1 {
        return Err("ambiguous reified placeholder in following statement");
    }
    if count == 0 {
        // For `k = 2` (`SAFE_AS`), d8/structurer may have elided the redundant `(Object)` cast on
        // `return x;` (`cast<reified T>(x: Any?): T? = x as? T`).
        if k == 2 {
            if let Stmt::Return(Some(e)) = stmt {
                let inner = e.clone();
                e.kind = ExprKind::SafeCast {
                    e: Box::new(inner),
                    ty: Box::new(KType {
                        ty: tv.clone(),
                        nullable,
                        flexible: false,
                        mutable: false,
                        args: Vec::new(),
                        fun_type: None,
                    }),
                };
                e.ty = tv;
                return Ok(());
            }
        }
        return Err("reified marker placeholder mismatch");
    }

    let mut replaced = false;
    let mut err: Option<&'static str> = None;
    let mut rewrite_one = |e: &mut Expr| -> bool {
        if replaced || err.is_some() {
            return false;
        }
        match (k, &mut e.kind) {
            // 0 = NEW_ARRAY: `new Object[n]` -> `arrayOfNulls<T>(n)`
            (0, ExprKind::NewArray { ty, init: None, .. }) => {
                if let JType::Array(elem) = ty {
                    if is_object_jtype(elem, ctx.object_ty) {
                        **elem = tv.clone();
                        e.ty = ty.clone();
                        replaced = true;
                        return true;
                    }
                }
                false
            }
            // 1 = AS: `(Object) x` -> `x as T` (non-null) or `x as T?` (nullable)
            (1, ExprKind::Cast { ty, e: inner }) if is_object_jtype(ty, ctx.object_ty) => {
                if !nullable && !dexrs_ast::kotlin_cast_prints_non_null(inner) {
                    if expr_known_non_null(inner, ctx.locals)
                        || ctx.reified_non_null.contains(base_name)
                    {
                        // The non-null cast `x as T` (`ExprKind::NotNullCast`), not `x!! as T`.
                        let inner_owned = (**inner).clone();
                        e.kind = ExprKind::NotNullCast {
                            ty: tv.clone(),
                            e: Box::new(inner_owned),
                        };
                        e.ty = tv.clone();
                        replaced = true;
                        return true;
                    }
                    err = Some("reified non-null cast on nullable operand");
                    return false;
                }
                *ty = tv.clone();
                e.ty = tv.clone();
                replaced = true;
                true
            }
            // 2 = SAFE_AS: `(Object) x` or `x instanceof Object ? x : null` -> `x as? T`
            (2, ExprKind::Cast { ty, e: inner }) if is_object_jtype(ty, ctx.object_ty) => {
                let inner_owned = (**inner).clone();
                e.kind = ExprKind::SafeCast {
                    e: Box::new(inner_owned),
                    ty: Box::new(KType {
                        ty: tv.clone(),
                        nullable,
                        flexible: false,
                        mutable: false,
                        args: Vec::new(),
                        fun_type: None,
                    }),
                };
                e.ty = tv.clone();
                replaced = true;
                true
            }
            (2, ExprKind::Cond { c, e: else_, .. })
                if matches!(c.kind, ExprKind::InstanceOf { ref ty, .. } if is_object_jtype(ty, ctx.object_ty))
                    && matches!(else_.kind, ExprKind::Lit(Literal::Null)) =>
            {
                if let ExprKind::InstanceOf { e: inner, .. } = &c.kind {
                    let inner_owned = (**inner).clone();
                    e.kind = ExprKind::SafeCast {
                        e: Box::new(inner_owned),
                        ty: Box::new(KType {
                            ty: tv.clone(),
                            nullable,
                            flexible: false,
                            mutable: false,
                            args: Vec::new(),
                            fun_type: None,
                        }),
                    };
                    e.ty = tv.clone();
                    replaced = true;
                    return true;
                }
                false
            }
            // 3 = IS (`x instanceof Object` -> `x is T` or `x == null || x is T` for `T?`)
            (3, ExprKind::InstanceOf { e: inner, ty }) if is_object_jtype(ty, ctx.object_ty) => {
                if nullable {
                    if !matches!(inner.kind, ExprKind::Local(_)) {
                        err = Some("nullable reified is check on non-local operand");
                        return false;
                    }
                    let inner_owned = (**inner).clone();
                    let prov = e.prov;
                    let null_check = Expr::new(
                        ExprKind::Binary {
                            op: JBinOp::Eq,
                            l: Box::new(inner_owned.clone()),
                            r: Box::new(Expr::lit(Literal::Null, JType::Null)),
                        },
                        JType::Prim(dexrs_model::Prim::Boolean),
                        prov,
                    );
                    let is_check = Expr::new(
                        ExprKind::InstanceOf {
                            e: Box::new(inner_owned),
                            ty: tv.clone(),
                        },
                        JType::Prim(dexrs_model::Prim::Boolean),
                        prov,
                    );
                    e.kind = ExprKind::Binary {
                        op: JBinOp::CondOr,
                        l: Box::new(null_check),
                        r: Box::new(is_check),
                    };
                    replaced = true;
                    return true;
                }
                *ty = tv.clone();
                replaced = true;
                true
            }
            // 4 = JAVA_CLASS (`Object::class.java` -> `T::class.java`)
            (4, ExprKind::ClassLit(ty)) if is_object_jtype(ty, ctx.object_ty) => {
                *ty = tv.clone();
                replaced = true;
                true
            }
            _ => false,
        }
    };
    match stmt {
        Stmt::Return(Some(e))
        | Stmt::Throw(e)
        | Stmt::Declare { init: Some(e), .. }
        | Stmt::Expr(e) => {
            let _ = walk::rewrite_expr_tree(e, &mut rewrite_one);
        }
        Stmt::If { cond, .. } | Stmt::While { cond, .. } => {
            let _ = walk::rewrite_expr_tree(cond, &mut rewrite_one);
        }
        _ => {}
    }
    if let Some(why) = err {
        return Err(why);
    }
    if replaced {
        Ok(())
    } else {
        Err("reified marker placeholder mismatch")
    }
}

// ---------------------------------------------------------------------------
// Rows 6, 7, 8: Interface defaults (`enable`, `disable`, `no-compatibility`)
// ---------------------------------------------------------------------------

struct InterfaceDefaultsEnablePass;

impl Pass for InterfaceDefaultsEnablePass {
    fn name(&self) -> &'static str {
        "interface defaults (enable)"
    }

    fn targets(&self) -> &'static [IdiomTarget] {
        &[IdiomTarget::Kotlin]
    }

    fn run(&self, unit: &mut UnitAst, facts: &UnitFacts<'_>, fuel: &mut Fuel) -> bool {
        let program = facts.program;
        let s = program.symbols();
        let mut changed = false;

        // 0a. Hide synthetic/bridge forwarders to external-library `I$DefaultImpls` methods
        //     (e.g. `CoroutineContext.Element.DefaultImpls.fold/get/minusKey/plus` on a class
        //     implementing `CoroutineContext.Element` compiled under any `-Xjvm-default` mode).
        // 0b. Hide JVM synthetic generic bridge methods delegating to a same-class specialized
        //     override (e.g. `NoNodes.insertBottomUp(I, Object) -> insertBottomUp(I, Unit)`,
        //     `IntToString.convert(Object) -> convert(I)`), and mark the specialized target
        //     method `override`.
        if let Some(planned) = planned_of(facts) {
            let mut overrides = OverrideCache::default();
            let all_class_ids: Vec<ClassId> = unit
                .classes
                .iter()
                .filter(|c| {
                    c.hidden
                        .as_ref()
                        .is_none_or(|h| h.why == HideKind::Anonymous)
                        && !c.kind.is_interface()
                })
                .map(|c| c.id)
                .collect();
            for cid in all_class_ids {
                if fuel.consume(1).is_err() {
                    return changed;
                }
                let Some(c) = unit.class(cid) else { continue };
                let c_ty = c.ty;
                let mut ext_di_fwds: Vec<MethodId> = Vec::new();
                let mut gen_bridges: Vec<(MethodId, MethodId, bool)> = Vec::new();
                for m in c.methods() {
                    if m.access.is_static()
                        || matches!(m.kind, MethodKind::Constructor | MethodKind::StaticInit)
                    {
                        continue;
                    }
                    if m.hidden.is_none()
                        && is_external_default_impls_forwarder(program, m)
                        && (m.access.is_bridge()
                            || planned.program.metadata(cid).is_none_or(|meta| {
                                !matches!(&meta.metadata, KotlinMetadata::Class(kc) if kc.functions.iter().any(|f| {
                                    f.signature.as_ref().is_some_and(|sig| {
                                        let msym = s.method(m.id);
                                        s.get_string(msym.name) == Some(sig.name.as_str())
                                            && s.proto_descriptor(msym.proto) == sig.descriptor
                                    })
                                }))
                            }))
                    {
                        ext_di_fwds.push(m.id);
                        continue;
                    }
                    if m.access.is_bridge() {
                        if let Some(target_id) = generic_bridge_target(program, facts, c_ty, m.id) {
                            let target_visible = c
                                .methods()
                                .any(|tm| tm.id == target_id && tm.hidden.is_none());
                            if target_visible {
                                let is_ovr = overrides.is_override_method(
                                    program,
                                    &planned.program,
                                    c_ty,
                                    m.id,
                                    fuel,
                                );
                                gen_bridges.push((m.id, target_id, is_ovr));
                            }
                        }
                    }
                }
                for f in ext_di_fwds {
                    changed |= hide::hide(
                        unit,
                        MemberKey::Method(f),
                        hidden_by(
                            HideKind::Kotlin(KotlinHide::InterfaceDefault),
                            MemberKey::Class(cid),
                        ),
                    );
                }
                for (bridge_id, target_id, is_ovr) in gen_bridges {
                    if let Some(bm) = unit.method_mut(bridge_id) {
                        if bm.hidden.is_none() {
                            changed |= hide::hide(
                                unit,
                                MemberKey::Method(bridge_id),
                                hidden_by(
                                    HideKind::Kotlin(KotlinHide::InterfaceDefault),
                                    MemberKey::Method(target_id),
                                ),
                            );
                        } else if let Some(h) = bm.hidden.as_mut() {
                            if h.absorbed_by.is_none() {
                                h.absorbed_by = Some(MemberKey::Method(target_id));
                                changed = true;
                            }
                        }
                    }
                    if is_ovr {
                        if let Some(tm) = unit.method_mut(target_id) {
                            if let Some(kf) = tm.kotlin.as_deref_mut() {
                                if !kf.modifiers.flags.contains(KFlags::OVERRIDE) {
                                    kf.modifiers.flags = kf.modifiers.flags.with(KFlags::OVERRIDE);
                                    changed = true;
                                }
                            }
                        }
                    }
                }
            }
        }

        if unit
            .kotlin
            .as_ref()
            .is_none_or(|k| k.jvm_default != JvmDefaultMode::Enable)
        {
            return changed;
        }

        // 1. On each interface `I`, hide `access$<m>$jd` synthetic static accessors and
        //    `I$DefaultImpls` classes when exactness holds.
        let kp_enable = planned_of(facts).map(|p| &p.program);
        let iface_ids: Vec<ClassId> = unit
            .classes
            .iter()
            .filter(|c| c.hidden.is_none() && c.kind.is_interface())
            .map(|c| c.id)
            .collect();

        for iface_id in iface_ids {
            if fuel.consume(1).is_err() {
                return changed;
            }
            let Some(iface) = unit.class(iface_id) else {
                continue;
            };
            let iface_ty = iface.ty;
            let default_impls_id = find_default_impls(unit, program, kp_enable, iface_id, iface_ty);

            // Collect `access$<m>$jd` static synthetic accessors on `I` with their target method.
            let mut jd_accessors: BTreeMap<MethodId, MethodId> = BTreeMap::new();
            for m in iface.methods() {
                if m.hidden.is_some() || !m.access.is_static() || !m.access.is_synthetic() {
                    continue;
                }
                let name = shape::name(program, m.id);
                if name.starts_with("access$") && name.ends_with("$jd") {
                    if let Some(target) = jd_super_accessor_target(m, iface_ty, s) {
                        jd_accessors.insert(m.id, target);
                    }
                }
            }

            // Verify `DefaultImpls` (if present): every method is a static forwarder to a `$jd`
            // accessor of `I` or to a superinterface's `DefaultImpls`, and nothing outside
            // `DefaultImpls` classes calls it.
            let mut hide_di = false;
            if let Some(di_id) = default_impls_id {
                if let Some(di) = unit.class(di_id) {
                    if di.hidden.is_none() {
                        let all_forwarders = di.methods().all(|m| {
                            m.kind == MethodKind::Constructor
                                || (m.access.is_static()
                                    && is_enable_default_impls_forwarder(
                                        program,
                                        kp_enable,
                                        m,
                                        &jd_accessors,
                                    ))
                        });
                        let callers_ok = di.methods().all(|m| {
                            m.kind == MethodKind::Constructor
                                || all_callers_are_default_impls(facts, kp_enable, m.id)
                        });
                        if all_forwarders && callers_ok {
                            hide_di = true;
                        }
                    }
                }
            }

            // Check every `$jd` accessor is called only from `I`, `I$DefaultImpls`, or
            // implementing-class bridges (including `decl_refs`).
            let mut hidden_any = false;
            for &acc in jd_accessors.keys() {
                let xrefs_ok = program.xrefs_to_method(acc).iter().all(|site| {
                    program.method_def(site.method).is_some_and(|(cd, idx)| {
                        cd.id == iface_id
                            || Some(cd.id) == default_impls_id
                            || cd.methods.get(idx).is_some_and(|md| md.access.is_bridge())
                    })
                });
                let decl_refs_ok = facts
                    .plan
                    .decl_refs()
                    .of(RefKey::Method(acc))
                    .iter()
                    .all(|&cid_ref| cid_ref == iface_id || Some(cid_ref) == default_impls_id);
                if xrefs_ok && decl_refs_ok {
                    hidden_any |= hide::hide(
                        unit,
                        MemberKey::Method(acc),
                        hidden_by(
                            HideKind::Kotlin(KotlinHide::InterfaceDefault),
                            MemberKey::Class(iface_id),
                        ),
                    );
                }
            }
            if hide_di {
                if let Some(di_id) = default_impls_id {
                    hidden_any |= hide::hide(
                        unit,
                        MemberKey::Class(di_id),
                        hidden_by(
                            HideKind::Kotlin(KotlinHide::InterfaceDefault),
                            MemberKey::Class(iface_id),
                        ),
                    );
                }
            }
            if hidden_any {
                if let Some(c) = unit.class_mut(iface_id) {
                    c.kotlin_log
                        .push(("interface defaults (enable)", KLog::Rewrite));
                }
                changed = true;
            }
        }

        // 2. Hide implementing-class bridge forwarders (`invoke-super I.m(this, params)`).
        let class_ids: Vec<ClassId> = unit
            .classes
            .iter()
            .filter(|c| c.hidden.is_none() && !c.kind.is_interface())
            .map(|c| c.id)
            .collect();
        for cid in class_ids {
            if fuel.consume(1).is_err() {
                return changed;
            }
            let bridges: Vec<MethodId> = unit
                .class(cid)
                .map(|c| {
                    let ifaces: BTreeSet<TypeId> =
                        c.interfaces.iter().filter_map(JType::class_id).collect();
                    c.methods()
                        .filter(|m| {
                            m.hidden.is_none()
                                && m.access.is_bridge()
                                && !m.access.is_static()
                                && is_super_iface_bridge(m, &ifaces, s)
                        })
                        .map(|m| m.id)
                        .collect()
                })
                .unwrap_or_default();
            for b in bridges {
                if hide::hide(
                    unit,
                    MemberKey::Method(b),
                    hidden_by(
                        HideKind::Kotlin(KotlinHide::InterfaceDefault),
                        MemberKey::Class(cid),
                    ),
                ) {
                    changed = true;
                }
            }
        }

        changed
    }
}

struct InterfaceDefaultsDisablePass;

impl Pass for InterfaceDefaultsDisablePass {
    fn name(&self) -> &'static str {
        "interface defaults (disable)"
    }

    fn targets(&self) -> &'static [IdiomTarget] {
        &[IdiomTarget::Kotlin]
    }

    fn run(&self, unit: &mut UnitAst, facts: &UnitFacts<'_>, fuel: &mut Fuel) -> bool {
        if unit
            .kotlin
            .as_ref()
            .is_none_or(|k| k.jvm_default != JvmDefaultMode::Disable)
        {
            return false;
        }
        let Some(planned) = planned_of(facts) else {
            return false;
        };
        let program = facts.program;
        let s = program.symbols();
        let mut changed = false;

        let iface_ids: Vec<ClassId> = unit
            .classes
            .iter()
            .filter(|c| c.hidden.is_none() && c.kind.is_interface())
            .map(|c| c.id)
            .collect();

        // Track every `DefaultImpls` type folded in this unit (including ones already hidden in an
        // earlier fixpoint round).
        let kp = &planned.program;
        let mut hidden_dis: BTreeSet<TypeId> = unit
            .classes
            .iter()
            .filter(|c| {
                c.hidden
                    .as_ref()
                    .is_some_and(|h| h.why == HideKind::Kotlin(KotlinHide::InterfaceDefault))
                    && is_default_impls_type(kp, program, c.ty)
            })
            .map(|c| c.ty)
            .collect();

        for iface_id in iface_ids {
            if fuel.consume(1).is_err() {
                return changed;
            }
            let Some(iface_ty) = unit.class(iface_id).map(|c| c.ty) else {
                continue;
            };
            let Some(di_id) = find_default_impls(unit, program, Some(kp), iface_id, iface_ty)
            else {
                continue;
            };
            let Some(di) = unit.class(di_id) else {
                continue;
            };
            if di.hidden.is_some() {
                continue;
            }
            let di_ty = di.ty;

            // Check that every static method of `I$DefaultImpls` either matches an abstract
            // method on `I` or forwards to a superinterface's `DefaultImpls`, and is called only
            // by implementing-class forwarders, rewritable `super<I>.m(...)` overrides, or other
            // `DefaultImpls` methods.
            let iface_abstracts: BTreeMap<(String, String), MethodId> = unit
                .class(iface_id)
                .map(|iface| {
                    iface
                        .methods()
                        .filter(|m| m.hidden.is_none() && m.has_no_body() && !m.access.is_static())
                        .map(|m| {
                            let sym = s.method(m.id);
                            let name = s.get_string(sym.name).unwrap_or("").to_owned();
                            let desc = s.proto_descriptor(sym.proto);
                            ((name, desc), m.id)
                        })
                        .collect()
                })
                .unwrap_or_default();

            let mut moves: Vec<(MethodId, MethodId)> = Vec::new(); // (di_method, iface_method)
            let mut priv_moves: Vec<(MethodId, Box<str>)> = Vec::new(); // private static helpers in DefaultImpls
            let mut default_stubs: Vec<(MethodId, usize, BTreeMap<usize, Expr>)> = Vec::new();
            let mut super_callers: BTreeSet<MethodId> = BTreeSet::new();
            let mut all_ok = true;
            for dm in di.methods() {
                if dm.kind == MethodKind::Constructor {
                    continue;
                }
                if !dm.access.is_static() || dm.has_no_body() || dm.tier >= Tier::Listing {
                    all_ok = false;
                    break;
                }
                let sym = s.method(dm.id);
                let name = s.get_string(sym.name).unwrap_or("");
                let Some(proto) = s.get_proto(sym.proto) else {
                    all_ok = false;
                    break;
                };
                if proto.params.first() != Some(&iface_ty) {
                    all_ok = false;
                    break;
                }
                // Private interface helper (`private fun render(...)` compiled as `private static`
                // on `I$DefaultImpls`): fold into `I` as a private member when only `di` calls it.
                if dm.access.is_private() {
                    let only_di_refs = facts
                        .plan
                        .decl_refs()
                        .of(RefKey::Method(dm.id))
                        .iter()
                        .all(|&cid_ref| cid_ref == di_id)
                        && program.xrefs_to_method(dm.id).iter().all(|site| {
                            program
                                .method_def(site.method)
                                .is_some_and(|(cd, _)| cd.id == di_id)
                        });
                    if only_di_refs && !name.is_empty() {
                        priv_moves.push((dm.id, name.into()));
                        continue;
                    }
                    all_ok = false;
                    break;
                }
                // `$default` stub on `I$DefaultImpls` targeting an interface method of `I`:
                // attach default parameter expressions to `I`'s method so `kotlinc -jvm-default=disable`
                // regenerates the stub. Only allowed when no method in this unit still calls `dm`.
                if dm.access.is_synthetic() && name.ends_with("$default") {
                    let no_in_unit_callers = facts
                        .plan
                        .decl_refs()
                        .of(RefKey::Method(dm.id))
                        .iter()
                        .all(|&cid_ref| cid_ref == di_id)
                        && program.xrefs_to_method(dm.id).iter().all(|site| {
                            program.method_def(site.method).is_some_and(|(cd, _)| {
                                cd.id == di_id
                                    || (!facts.in_unit(cd.id)
                                        && facts
                                            .plan
                                            .unit_of(cd.id)
                                            .is_some_and(|u| !planned.units.is_kotlin_unit(u)))
                            })
                        });
                    let matched = if no_in_unit_callers {
                        unit.class(iface_id).and_then(|iface| {
                            iface.methods().find_map(|im| {
                                if im.hidden.is_some() || im.access.is_static() {
                                    return None;
                                }
                                let (ext_off, defs) =
                                    crate::pass::defaults::extract_interface_default_stub(
                                        program, planned, dm, im,
                                    )?;
                                Some((im.id, ext_off, defs))
                            })
                        })
                    } else {
                        None
                    };
                    if let Some((im_id, ext_off, defs)) = matched {
                        default_stubs.push((im_id, ext_off, defs));
                        continue;
                    }
                    all_ok = false;
                    break;
                }
                if !check_disable_di_callers(
                    unit,
                    facts,
                    planned,
                    dm.id,
                    di_id,
                    iface_ty,
                    &mut super_callers,
                ) {
                    all_ok = false;
                    break;
                }
                let rest_params: String = proto
                    .params
                    .get(1..)
                    .unwrap_or(&[])
                    .iter()
                    .map(|&t| s.type_desc(t))
                    .collect();
                let target_desc = format!("({rest_params}){}", s.type_desc(proto.ret));
                if let Some(&im_id) = iface_abstracts.get(&(name.to_owned(), target_desc)) {
                    moves.push((dm.id, im_id));
                } else if is_super_default_impls_forwarder(program, kp, dm) {
                    // Inherited default forwarder (e.g. `Loud$DefaultImpls.shout -> Named$DefaultImpls.shout`).
                } else {
                    all_ok = false;
                    break;
                }
            }
            if !all_ok || moves.is_empty() {
                continue;
            }

            let priv_map: BTreeMap<MethodId, Box<str>> = priv_moves.iter().cloned().collect();

            // Move bodies from `I$DefaultImpls` into `I`'s abstract methods.
            for (dm_id, im_id) in moves {
                let dm_clone = unit
                    .class(di_id)
                    .and_then(|c| c.methods().find(|m| m.id == dm_id))
                    .cloned();
                let Some(dm) = dm_clone else { continue };
                let Some(this_param) = dm.params.first().map(|p| p.local) else {
                    continue;
                };
                if let Some(im) = unit.method_mut(im_id) {
                    let mut stmts = dm.body.stmts;
                    // Demote merged `DefaultImpls` locals to `Var` with `kotlin = None` so
                    // substituted `$this` / params do not create phantom `Param`s and legalise
                    // recomputes local Kotlin types in `im`'s context.
                    let mut clean_locals = dm.body.locals;
                    for d in &mut clean_locals {
                        d.role = dexrs_ast::LocalRole::Var;
                        d.kotlin = None;
                    }
                    let map = merge_locals(&mut im.body.locals, &clean_locals);
                    remap_stmts_locals(&mut stmts, &map);
                    // Replace `$this` with `ExprKind::This`.
                    if let Some(&remapped_this) = map.get(this_param.index()) {
                        let this_expr = Expr {
                            kind: ExprKind::This,
                            ty: JType::class(iface_ty),
                            prov: None,
                        };
                        substitute_local_in_stmts(&mut stmts, remapped_this, &this_expr);
                    }
                    // Replace `dm.params[1 + j]` with `im.params[j]`.
                    for (j, jp) in dm.params.iter().skip(1).enumerate() {
                        if let (Some(&remapped_p), Some(target_p)) =
                            (map.get(jp.local.index()), im.params.get(j))
                        {
                            let param_expr = Expr {
                                kind: ExprKind::Local(target_p.local),
                                ty: im
                                    .body
                                    .local(target_p.local)
                                    .map_or(JType::Null, |d| d.ty.clone()),
                                prov: None,
                            };
                            substitute_local_in_stmts(&mut stmts, remapped_p, &param_expr);
                        }
                    }
                    // Rewrite calls to folded private `DefaultImpls` helpers into `this.helper(args)`.
                    if !priv_map.is_empty() {
                        rewrite_priv_default_impls_calls(&mut stmts, iface_ty, &priv_map);
                    }
                    // Rewrite `SuperIface$DefaultImpls.foo(this, args)` -> `super<SuperIface>.foo(args)`.
                    rewrite_super_default_impls_calls(program, kp, &mut stmts, None);
                    im.body.stmts = stmts;
                    im.access = im.access.without(AccessFlags::ABSTRACT);
                    if let Some(kf) = im.kotlin.as_deref_mut() {
                        if kf.modifiers.visibility != KVisibility::Private {
                            kf.modifiers.modality = Modality::Open;
                        }
                    }
                }
            }

            // Attach default argument expressions extracted from `I$DefaultImpls.<m>$default`.
            for (im_id, ext_off, defs) in default_stubs {
                if let Some(im) = unit.method_mut(im_id) {
                    if let Some(kf) = im.kotlin.as_deref_mut() {
                        if kf.params.len() + ext_off == im.params.len() {
                            for (jvm_idx, def_expr) in defs {
                                if jvm_idx < ext_off {
                                    continue;
                                }
                                if let Some(kp) = kf.params.get_mut(jvm_idx - ext_off) {
                                    if kp.default.is_none() {
                                        kp.default = Some(def_expr);
                                    }
                                }
                            }
                        }
                    }
                }
            }

            // Move private static helpers from `I$DefaultImpls` into `I` as private `SynthMethodAst`s.
            for (pm_id, pm_name) in priv_moves {
                let dm_clone = unit
                    .class(di_id)
                    .and_then(|c| c.methods().find(|m| m.id == pm_id))
                    .cloned();
                let Some(dm) = dm_clone else { continue };
                let Some(this_param) = dm.params.first().map(|p| p.local) else {
                    continue;
                };
                let mut body = dm.body;
                if let Some(d) = body.locals.get_mut(this_param.index()) {
                    d.role = dexrs_ast::LocalRole::Var;
                    d.kotlin = None;
                }
                let this_expr = Expr {
                    kind: ExprKind::This,
                    ty: JType::class(iface_ty),
                    prov: None,
                };
                substitute_local_in_stmts(&mut body.stmts, this_param, &this_expr);
                rewrite_priv_default_impls_calls(&mut body.stmts, iface_ty, &priv_map);
                rewrite_super_default_impls_calls(program, kp, &mut body.stmts, None);
                let mut sm = SynthMethodAst::new(
                    pm_name,
                    MemberKey::Method(pm_id),
                    AccessFlags::PRIVATE,
                    dm.ret,
                );
                sm.type_params = dm.type_params;
                sm.params = dm.params.into_iter().skip(1).collect();
                sm.throws = dm.throws;
                sm.body = body;
                if let Some(iface) = unit.class_mut(iface_id) {
                    iface.members.push(MemberAst::Synth(sm));
                }
            }

            // Rewrite `I$DefaultImpls.m(this, args)` -> `super<I>.m(args)` in all non-forwarder
            // overrides in this unit before hiding `I$DefaultImpls`.
            for caller_mid in super_callers {
                if let Some(cm) = unit.method_mut(caller_mid) {
                    rewrite_super_default_impls_calls(program, kp, &mut cm.body.stmts, Some(di_ty));
                }
            }

            if hide::hide(
                unit,
                MemberKey::Class(di_id),
                hidden_by(
                    HideKind::Kotlin(KotlinHide::InterfaceDefault),
                    MemberKey::Class(iface_id),
                ),
            ) {
                hidden_dis.insert(di_ty);
                if let Some(c) = unit.class_mut(iface_id) {
                    c.kotlin_log
                        .push(("interface defaults (disable)", KLog::Rewrite));
                }
                changed = true;
            }
        }

        let di_is_folded = |di_ty: TypeId| -> bool {
            if hidden_dis.contains(&di_ty) {
                return true;
            }
            let Some(di_cid) = program.class_id(di_ty) else {
                return false;
            };
            if facts.in_unit(di_cid) {
                // In this unit and NOT in `hidden_dis` -> not folded!
                return false;
            }
            facts.plan.unit_of(di_cid).is_some_and(|u| {
                planned.units.is_kotlin_unit(u)
                    && planned.units.jvm_default_mode(u) == JvmDefaultMode::Disable
            })
        };

        // Hide implementing-class non-bridge forwarders calling a folded `I$DefaultImpls.m(this, params)`,
        // and rewrite `I$DefaultImpls.m(this, args)` -> `super<I>.m(args)` in non-forwarder overrides.
        let class_ids: Vec<ClassId> = unit
            .classes
            .iter()
            .filter(|c| c.hidden.is_none() && !c.kind.is_interface())
            .map(|c| c.id)
            .collect();
        for cid in class_ids {
            if fuel.consume(1).is_err() {
                return changed;
            }
            let fwds: Vec<MethodId> = unit
                .class(cid)
                .map(|c| {
                    c.methods()
                        .filter(|m| {
                            m.hidden.is_none()
                                && !m.access.is_static()
                                && !m.has_no_body()
                                && is_disable_impl_forwarder(program, kp, m)
                                    .is_some_and(&di_is_folded)
                        })
                        .map(|m| m.id)
                        .collect()
                })
                .unwrap_or_default();
            for f in fwds {
                changed |= hide::hide(
                    unit,
                    MemberKey::Method(f),
                    hidden_by(
                        HideKind::Kotlin(KotlinHide::InterfaceDefault),
                        MemberKey::Class(cid),
                    ),
                );
            }
            // Rewrite cross-unit `super<I>.m(...)` calls in non-forwarder instance methods.
            if let Some(c) = unit.class_mut(cid) {
                let c_ty = c.ty;
                for mem in &mut c.members {
                    if let MemberAst::Method(m) = mem {
                        if m.hidden.is_none()
                            && !m.access.is_static()
                            && !m.has_no_body()
                            && m.tier <= Tier::Statement
                        {
                            changed |= rewrite_super_default_impls_calls_filtered(
                                program,
                                kp,
                                c_ty,
                                &mut m.body.stmts,
                                &di_is_folded,
                            );
                        }
                    }
                }
            }
        }

        changed
    }
}

struct NoJvmDefaultInterfacesPass;

impl Pass for NoJvmDefaultInterfacesPass {
    fn name(&self) -> &'static str {
        "no-JVM-default interfaces"
    }

    fn targets(&self) -> &'static [IdiomTarget] {
        &[IdiomTarget::Kotlin]
    }

    fn run(&self, unit: &mut UnitAst, _facts: &UnitFacts<'_>, fuel: &mut Fuel) -> bool {
        if unit
            .kotlin
            .as_ref()
            .is_none_or(|k| k.jvm_default != JvmDefaultMode::NoCompatibility)
        {
            return false;
        }
        let mut changed = false;
        for c in &mut unit.classes {
            if fuel.consume(1).is_err() {
                return changed;
            }
            if c.hidden.is_some() || !c.kind.is_interface() {
                continue;
            }
            let mut hit = false;
            for mem in &mut c.members {
                if let MemberAst::Method(m) = mem {
                    if m.hidden.is_none()
                        && !m.access.is_static()
                        && !m.access.is_private()
                        && !m.has_no_body()
                    {
                        if let Some(kf) = m.kotlin.as_deref_mut() {
                            if kf.modifiers.visibility != KVisibility::Private
                                && kf.modifiers.modality != Modality::Open
                            {
                                kf.modifiers.modality = Modality::Open;
                                hit = true;
                            }
                        }
                    }
                }
            }
            if hit {
                c.kotlin_log
                    .push(("no-JVM-default interfaces", KLog::Rewrite));
                changed = true;
            }
        }
        changed
    }
}

fn find_default_impls(
    unit: &UnitAst,
    program: &Program<'_>,
    kp: Option<&KotlinProgram>,
    iface_id: ClassId,
    iface_ty: TypeId,
) -> Option<ClassId> {
    let s = program.symbols();
    let desc = s.type_desc(iface_ty);
    if let Some(stem) = desc.strip_suffix(';') {
        let di_desc = format!("{stem}$DefaultImpls;");
        if let Some(di_ty) = s.lookup_type(&di_desc) {
            if let Some(c) = unit
                .classes
                .iter()
                .find(|c| c.ty == di_ty && c.fields().next().is_none())
            {
                return Some(c.id);
            }
        }
    }
    let kp = kp?;
    unit.classes
        .iter()
        .find(|c| {
            c.fields().next().is_none()
                && is_default_impls_of_interface(program, kp, c.id, iface_id)
        })
        .map(|c| c.id)
}

fn jd_super_accessor_target(
    m: &MethodAst,
    iface_ty: TypeId,
    symbols: &dexrs_model::Symbols,
) -> Option<MethodId> {
    let stmts: Vec<&Stmt> = m
        .body
        .stmts
        .iter()
        .filter(|st| !matches!(st, Stmt::Comment(_) | Stmt::Return(None)))
        .collect();
    let call_expr = match stmts.as_slice() {
        [Stmt::Return(Some(e))] if !m.ret.is_void() => e,
        [Stmt::Expr(e)] if m.ret.is_void() => e,
        _ => return None,
    };
    let ExprKind::Call {
        recv: Some(recv),
        target: InvokeTarget::Method(target),
        kind: InvokeKind::Super,
        args,
        ..
    } = &call_expr.kind
    else {
        return None;
    };
    if symbols.method(*target).class != iface_ty || m.params.is_empty() {
        return None;
    }
    let p0 = m.params.first().map(|p| p.local);
    let recv_ok = matches!(recv.kind, ExprKind::Local(l) if Some(l) == p0)
        || matches!(recv.kind, ExprKind::Super | ExprKind::OuterSuper(_));
    if !recv_ok || args.len() + 1 != m.params.len() {
        return None;
    }
    let args_ok = args
        .iter()
        .zip(m.params.iter().skip(1))
        .all(|(a, p)| matches!(a.kind, ExprKind::Local(l) if l == p.local));
    args_ok.then_some(*target)
}

fn is_enable_default_impls_forwarder(
    program: &Program<'_>,
    kp: Option<&KotlinProgram>,
    m: &MethodAst,
    jd_accessors: &BTreeMap<MethodId, MethodId>,
) -> bool {
    let s = program.symbols();
    let stmts: Vec<&Stmt> = m
        .body
        .stmts
        .iter()
        .filter(|st| !matches!(st, Stmt::Comment(_) | Stmt::Return(None)))
        .collect();
    let call_expr = match stmts.as_slice() {
        [Stmt::Return(Some(e))] if !m.ret.is_void() => e,
        [Stmt::Expr(e)] if m.ret.is_void() => e,
        _ => return false,
    };
    let ExprKind::Call {
        target: InvokeTarget::Method(target),
        kind: InvokeKind::Static,
        args,
        ..
    } = &call_expr.kind
    else {
        return false;
    };
    if args.len() != m.params.len() {
        return false;
    }
    // Verify arguments pass every parameter in exact identity and order (allowing widening cast
    // on param 0 when forwarding to a superinterface's `DefaultImpls`).
    let args_ok = args.iter().zip(&m.params).enumerate().all(|(idx, (a, p))| {
        let inner = if idx == 0 { walk::strip_casts(a) } else { a };
        matches!(inner.kind, ExprKind::Local(l) if l == p.local)
    });
    if !args_ok {
        return false;
    }
    let m_name = shape::name(program, m.id);
    if let Some(&iface_target) = jd_accessors.get(target) {
        return shape::name(program, iface_target) == m_name
            && s.method(*target).proto == s.method(m.id).proto;
    }
    let tsym = s.method(*target);
    let target_is_di = kp.map_or_else(
        || s.type_desc(tsym.class).ends_with("$DefaultImpls;"),
        |kp| is_default_impls_type(kp, program, tsym.class),
    );
    if !target_is_di {
        return false;
    }
    if shape::name(program, *target) != m_name {
        return false;
    }
    let (Some(m_proto), Some(t_proto)) =
        (s.get_proto(s.method(m.id).proto), s.get_proto(tsym.proto))
    else {
        return false;
    };
    m_proto.ret == t_proto.ret
        && m_proto.params.len() == t_proto.params.len()
        && m_proto.params.get(1..) == t_proto.params.get(1..)
}

fn is_super_default_impls_forwarder(
    program: &Program<'_>,
    kp: &KotlinProgram,
    m: &MethodAst,
) -> bool {
    let empty = BTreeMap::new();
    is_enable_default_impls_forwarder(program, Some(kp), m, &empty)
}

/// Whether instance method `m` is a pure single-statement forwarder to an external-library
/// `I$DefaultImpls.<same_name>(this, p0, p1, ...)` method (e.g. `CoroutineContext.Element`).
fn is_external_default_impls_forwarder(program: &Program<'_>, m: &MethodAst) -> bool {
    if m.access.is_static() || m.has_no_body() || m.tier >= Tier::Listing {
        return false;
    }
    let stmts: Vec<&Stmt> = m
        .body
        .stmts
        .iter()
        .filter(|st| !matches!(st, Stmt::Comment(_)))
        .collect();
    let call_expr = match stmts.as_slice() {
        [Stmt::Return(Some(e)) | Stmt::Expr(e)] => walk::strip_casts(e),
        _ => return false,
    };
    let ExprKind::Call {
        target: InvokeTarget::Method(target),
        recv: None,
        args,
        ..
    } = &call_expr.kind
    else {
        return false;
    };
    if args.len() != m.params.len() + 1 {
        return false;
    }
    if !args
        .first()
        .is_some_and(|a| matches!(walk::strip_casts(a).kind, ExprKind::This))
    {
        return false;
    }
    let params_ok = args
        .iter()
        .skip(1)
        .zip(&m.params)
        .all(|(a, p)| matches!(walk::strip_casts(a).kind, ExprKind::Local(l) if l == p.local));
    if !params_ok {
        return false;
    }
    let s = program.symbols();
    let tsym = s.method(*target);
    let tcls_desc = s.type_desc(tsym.class);
    let Some(iface_stem) = tcls_desc.strip_suffix("$DefaultImpls;") else {
        return false;
    };
    let iface_desc = format!("{iface_stem};");
    // Only external-library `$DefaultImpls` (not defined in this DEX program).
    if s.lookup_type(&iface_desc)
        .is_some_and(|t| program.class(t).is_some())
    {
        return false;
    }
    shape::name(program, *target) == shape::name(program, m.id)
}

fn all_callers_are_default_impls(
    facts: &UnitFacts<'_>,
    kp: Option<&KotlinProgram>,
    m: MethodId,
) -> bool {
    let program = facts.program;
    let s = program.symbols();
    let is_di = |ty: TypeId| {
        kp.map_or_else(
            || s.type_desc(ty).ends_with("$DefaultImpls;"),
            |kp| is_default_impls_type(kp, program, ty),
        )
    };
    let xrefs_ok = program.xrefs_to_method(m).iter().all(|site| {
        program
            .method_def(site.method)
            .is_some_and(|(cd, _)| is_di(cd.ty))
    });
    let decl_refs_ok = facts
        .plan
        .decl_refs()
        .of(RefKey::Method(m))
        .iter()
        .all(|&cid_ref| {
            program
                .get_class_by_id(cid_ref)
                .is_some_and(|cd| is_di(cd.ty))
        });
    xrefs_ok && decl_refs_ok
}

fn check_disable_di_callers(
    unit: &UnitAst,
    facts: &UnitFacts<'_>,
    planned: &crate::plan::KotlinPlanned,
    dm: MethodId,
    di_id: ClassId,
    iface_ty: TypeId,
    super_callers: &mut BTreeSet<MethodId>,
) -> bool {
    let program = facts.program;
    let kp = &planned.program;
    let dm_name = shape::name(program, dm);
    if !facts
        .plan
        .decl_refs()
        .of(RefKey::Method(dm))
        .iter()
        .all(|&cid_ref| cid_ref == di_id)
    {
        return false;
    }
    for site in program.xrefs_to_method(dm) {
        let Some((cd, idx)) = program.method_def(site.method) else {
            return false;
        };
        if is_default_impls_type(kp, program, cd.ty) {
            if !facts.in_unit(cd.id) {
                let ok = facts.plan.unit_of(cd.id).is_some_and(|u| {
                    planned.units.is_kotlin_unit(u)
                        && planned.units.jvm_default_mode(u) == JvmDefaultMode::Disable
                });
                if !ok {
                    return false;
                }
            }
            continue;
        }
        let is_instance_sub = cd.methods.get(idx).is_some_and(|d| !d.access.is_static())
            && program.is_subtype(cd.ty, iface_ty) == dexrs_model::Subtype::Yes;
        if !is_instance_sub {
            return false;
        }
        if facts.in_unit(cd.id) {
            let Some((_, cm)) = unit.method(site.method) else {
                return false;
            };
            if is_disable_impl_forwarder(program, kp, cm).is_some() {
                continue;
            }
            // Non-forwarder override calling `I$DefaultImpls.m(this, args)` (`super.m()`):
            // valid if Tier 1-2 and every call to `dm` passes `this` as arg 0 so we can rewrite
            // it to `super<I>.m(args)`.
            if cm.tier <= Tier::Statement && all_calls_to_method_have_this_first(&cm.body.stmts, dm)
            {
                super_callers.insert(cm.id);
                continue;
            }
            return false;
        }
        // Out-of-unit caller: implementing subtype instance method of the same name.
        // Because `kotlinc -jvm-default=disable` regenerates `I$DefaultImpls`, both Kotlin
        // Disable units (which hide their own forwarders) and Java units (which keep calling
        // `I.DefaultImpls.m(this, args)`) remain valid.
        let out_ok = facts.plan.unit_of(cd.id).is_some_and(|u| {
            !planned.units.is_kotlin_unit(u)
                || planned.units.jvm_default_mode(u) == JvmDefaultMode::Disable
        }) && shape::name(program, site.method) == dm_name;
        if !out_ok {
            return false;
        }
    }
    true
}

fn all_calls_to_method_have_this_first(stmts: &[Stmt], target_m: MethodId) -> bool {
    let mut ok = true;
    let w = walk::for_each_expr(stmts, &mut |e| {
        if let ExprKind::Call {
            recv: None,
            target: InvokeTarget::Method(m),
            kind: InvokeKind::Static,
            args,
            ..
        } = &e.kind
        {
            if *m == target_m {
                let first_is_this = args
                    .first()
                    .is_some_and(|a| matches!(walk::strip_casts(a).kind, ExprKind::This));
                if !first_is_this {
                    ok = false;
                }
            }
        }
    });
    ok && !w.truncated
}

fn is_super_iface_bridge(
    m: &MethodAst,
    ifaces: &BTreeSet<TypeId>,
    symbols: &dexrs_model::Symbols,
) -> bool {
    let stmts: Vec<&Stmt> = m
        .body
        .stmts
        .iter()
        .filter(|st| !matches!(st, Stmt::Comment(_) | Stmt::Return(None)))
        .collect();
    let call_expr = match stmts.as_slice() {
        [Stmt::Return(Some(e))] if !m.ret.is_void() => e,
        [Stmt::Expr(e)] if m.ret.is_void() => e,
        _ => return false,
    };
    let ExprKind::Call {
        target: InvokeTarget::Method(target),
        kind: InvokeKind::Super,
        args,
        ..
    } = &call_expr.kind
    else {
        return false;
    };
    let msym = symbols.method(m.id);
    let tsym = symbols.method(*target);
    if !ifaces.contains(&tsym.class)
        || tsym.name != msym.name
        || tsym.proto != msym.proto
        || args.len() != m.params.len()
    {
        return false;
    }
    args.iter()
        .zip(&m.params)
        .all(|(a, p)| matches!(a.kind, ExprKind::Local(l) if l == p.local))
}

/// Returns `Some(default_impls_ty)` if `m` is a pure `-jvm-default=disable` forwarder
/// calling `I$DefaultImpls.m(this, params in order)` (including R8-renamed `$DefaultImpls`).
fn is_disable_impl_forwarder(
    program: &Program<'_>,
    kp: &KotlinProgram,
    m: &MethodAst,
) -> Option<TypeId> {
    let s = program.symbols();
    let stmts: Vec<&Stmt> = m
        .body
        .stmts
        .iter()
        .filter(|st| !matches!(st, Stmt::Comment(_) | Stmt::Return(None)))
        .collect();
    let call_expr = match stmts.as_slice() {
        [Stmt::Return(Some(e))] if !m.ret.is_void() => e,
        [Stmt::Expr(e)] if m.ret.is_void() => e,
        _ => return None,
    };
    let ExprKind::Call {
        recv: None,
        target: InvokeTarget::Method(target),
        kind: InvokeKind::Static,
        args,
        ..
    } = &call_expr.kind
    else {
        return None;
    };
    let tsym = s.method(*target);
    if !is_default_impls_type(kp, program, tsym.class) {
        return None;
    }
    if shape::name(program, *target) != shape::name(program, m.id) {
        return None;
    }
    if args.len() != m.params.len() + 1 {
        return None;
    }
    let first_is_this = args
        .first()
        .is_some_and(|a| matches!(walk::strip_casts(a).kind, ExprKind::This));
    if !first_is_this {
        return None;
    }
    let args_ok = args
        .iter()
        .skip(1)
        .zip(&m.params)
        .all(|(a, p)| matches!(a.kind, ExprKind::Local(l) if l == p.local));
    args_ok.then_some(tsym.class)
}

fn rewrite_priv_default_impls_calls(
    stmts: &mut Vec<Stmt>,
    iface_ty: TypeId,
    priv_map: &BTreeMap<MethodId, Box<str>>,
) {
    let _ = walk::rewrite_exprs(stmts, |e| {
        let ExprKind::Call {
            recv: None,
            target: InvokeTarget::Method(m),
            kind: InvokeKind::Static,
            type_args,
            args,
        } = &mut e.kind
        else {
            return false;
        };
        let Some(name) = priv_map.get(m) else {
            return false;
        };
        if args.is_empty() {
            return false;
        }
        let mut all_args = std::mem::take(args);
        let first = all_args.remove(0);
        let targs = std::mem::take(type_args);
        e.kind = ExprKind::SynthCall {
            class: iface_ty,
            recv: Some(Box::new(first)),
            name: name.clone(),
            type_args: targs,
            args: all_args,
        };
        true
    });
}

fn rewrite_super_default_impls_calls(
    program: &Program<'_>,
    kp: &KotlinProgram,
    stmts: &mut Vec<Stmt>,
    only_di: Option<TypeId>,
) {
    let _ = rewrite_super_default_impls_calls_inner(program, kp, stmts, |di_ty, _iface_ty| {
        only_di.is_none_or(|d| d == di_ty)
    });
}

fn rewrite_super_default_impls_calls_filtered(
    program: &Program<'_>,
    kp: &KotlinProgram,
    class_ty: TypeId,
    stmts: &mut Vec<Stmt>,
    di_is_folded: &dyn Fn(TypeId) -> bool,
) -> bool {
    rewrite_super_default_impls_calls_inner(program, kp, stmts, |di_ty, iface_ty| {
        di_is_folded(di_ty) && program.is_subtype(class_ty, iface_ty) == dexrs_model::Subtype::Yes
    })
}

fn rewrite_super_default_impls_calls_inner(
    program: &Program<'_>,
    kp: &KotlinProgram,
    stmts: &mut Vec<Stmt>,
    allow: impl Fn(TypeId, TypeId) -> bool,
) -> bool {
    let s = program.symbols();
    walk::rewrite_exprs(stmts, |e| {
        let ExprKind::Call {
            recv: None,
            target: InvokeTarget::Method(target),
            kind: InvokeKind::Static,
            args,
            ..
        } = &mut e.kind
        else {
            return false;
        };
        let tsym = s.method(*target);
        let Some(iface_ty) = default_impls_interface_type(kp, program, tsym.class) else {
            return false;
        };
        if !allow(tsym.class, iface_ty) {
            return false;
        }
        let first_is_this = args
            .first()
            .is_some_and(|a| matches!(walk::strip_casts(a).kind, ExprKind::This));
        if !first_is_this {
            return false;
        }
        let Some(mname) = s.get_string(tsym.name) else {
            return false;
        };
        let Some(proto) = s.get_proto(tsym.proto) else {
            return false;
        };
        let rest_params: String = proto
            .params
            .get(1..)
            .unwrap_or(&[])
            .iter()
            .map(|&t| s.type_desc(t))
            .collect();
        let target_desc = format!("({rest_params}){}", s.type_desc(proto.ret));
        let Some(target_proto) = s.lookup_proto_desc(&target_desc) else {
            return false;
        };
        let Some(iface_method) = s.lookup_method(iface_ty, mname, target_proto) else {
            return false;
        };
        let rest_args: Vec<Expr> = args.drain(1..).collect();
        e.kind = ExprKind::Call {
            recv: Some(Box::new(Expr {
                kind: ExprKind::OuterSuper(iface_ty),
                ty: JType::class(iface_ty),
                prov: e.prov,
            })),
            target: InvokeTarget::Method(iface_method),
            kind: InvokeKind::Super,
            type_args: Vec::new(),
            args: rest_args,
        };
        true
    })
    .changed
}

// ---------------------------------------------------------------------------
// Row 9: `enum entries` (`$ENTRIES` + `getEntries`)
// ---------------------------------------------------------------------------

struct EnumEntriesPass;

impl Pass for EnumEntriesPass {
    fn name(&self) -> &'static str {
        "enum entries"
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

        let enum_entries_ty = kp.runtime().enum_entries_type();
        let enum_entries_fn = kp.runtime().enum_entries_fn();

        let enum_ids: Vec<ClassId> = unit
            .classes
            .iter()
            .filter(|c| {
                c.hidden.is_none()
                    && c.kind == dexrs_ast::JClassKind::Enum
                    && (kp.index().class_kind(c.id) == Some(KmClassKind::EnumClass)
                        || kp.metadata(c.id).is_none())
            })
            .map(|c| c.id)
            .collect();

        for cid in enum_ids {
            if fuel.consume(1).is_err() {
                return changed;
            }
            let Some(c) = unit.class(cid) else { continue };
            let c_ty = c.ty;
            let self_array_desc = format!("[{}", s.type_desc(c_ty));
            let self_array_ty = s.lookup_type(&self_array_desc);

            let values_field = c
                .fields()
                .find(|f| {
                    f.access.is_static()
                        && f.access.is_synthetic()
                        && Some(s.field(f.id).ty) == self_array_ty
                })
                .map(|f| f.id);

            let entries_field = c
                .fields()
                .find(|f| {
                    let fty = s.field(f.id).ty;
                    let is_entries_ty = s.type_desc(fty) == "Lkotlin/enums/EnumEntries;"
                        || enum_entries_ty == Some(fty);
                    f.hidden.is_none()
                        && f.access.is_static()
                        && f.access.is_final()
                        && (f.access.is_synthetic()
                            || (is_entries_ty
                                && f.access.is_private()
                                && kp.decl_of_field(f.id).is_none()))
                        && (s.get_string(s.field(f.id).name) == Some("$ENTRIES") || is_entries_ty)
                })
                .map(|f| f.id);

            let Some(ef) = entries_field else {
                continue;
            };
            if values_field.is_none()
                && c.enum_constants.is_empty()
                && c.named_enum_constants.is_empty()
            {
                if let Some(cm) = unit.class_mut(cid) {
                    log_once(
                        &mut cm.kotlin_log,
                        "enum entries",
                        KLog::Refused("missing $VALUES field".into()),
                    );
                }
                continue;
            }
            let ef_ty = s.field(ef).ty;
            let ef_is_entries_ty = s.type_desc(ef_ty) == "Lkotlin/enums/EnumEntries;"
                || enum_entries_ty == Some(ef_ty);
            let ge = c
                .methods()
                .find(|m| {
                    m.hidden.is_none()
                        && m.access.is_static()
                        && m.params.is_empty()
                        && m.tier <= Tier::Statement
                        && (shape::name(program, m.id) == "getEntries"
                            || (ef_is_entries_ty
                                && s.get_proto(s.method(m.id).proto)
                                    .is_some_and(|p| p.ret == ef_ty)))
                        && method_returns_static_field(m, ef)
                })
                .map(|m| m.id);
            if ge.is_none() && program.field_reads(ef).next().is_some() {
                if let Some(cm) = unit.class_mut(cid) {
                    log_once(
                        &mut cm.kotlin_log,
                        "enum entries",
                        KLog::Refused("missing matching getEntries()".into()),
                    );
                }
                continue;
            }
            // When R8 renamed `getEntries()`, kotlinc's synthesized `entries`/`getEntries()` will
            // not satisfy callers of the renamed method. Refuse the fold if any live caller or
            // external declaration reference still targets it so we never leave dangling calls.
            let renamed_ge_has_live_callers = ge.is_some_and(|ge_id| {
                shape::name(program, ge_id) != "getEntries"
                    && (program
                        .xrefs_to_method(ge_id)
                        .iter()
                        .any(|site| !is_dead_or_hidden_caller(unit, program, site.method))
                        || facts.plan.decl_refs().of(RefKey::Method(ge_id)).iter().any(
                            |&cid_ref| {
                                cid_ref != cid
                                    && unit.class(cid_ref).is_none_or(|uc| uc.hidden.is_none())
                            },
                        ))
            });
            if renamed_ge_has_live_callers {
                if let Some(cm) = unit.class_mut(cid) {
                    log_once(
                        &mut cm.kotlin_log,
                        "enum entries",
                        KLog::Refused("renamed getEntries() has live callers".into()),
                    );
                }
                continue;
            }
            let Some(clinit) = c
                .methods()
                .find(|m| m.kind == MethodKind::StaticInit && m.hidden.is_none())
            else {
                if let Some(cm) = unit.class_mut(cid) {
                    log_once(
                        &mut cm.kotlin_log,
                        "enum entries",
                        KLog::Refused("missing <clinit>".into()),
                    );
                }
                continue;
            };
            let clinit_id = clinit.id;

            // Exactness: `$ENTRIES` read only by `getEntries` (or unread when R8 removed
            // `getEntries`), written only in `<clinit>`, and not referenced from outside `cid` in
            // `decl_refs`.
            let reads_ok = program.field_reads(ef).all(|site| Some(site.method) == ge);
            let writes_ok = program
                .field_writes(ef)
                .all(|site| site.method == clinit_id);
            let decl_refs_ok = facts
                .plan
                .decl_refs()
                .of(RefKey::Field(ef))
                .iter()
                .all(|&cid_ref| cid_ref == cid);
            if !reads_ok || !writes_ok || !decl_refs_ok {
                if let Some(cm) = unit.class_mut(cid) {
                    log_once(
                        &mut cm.kotlin_log,
                        "enum entries",
                        KLog::Refused("$ENTRIES used outside getEntries/<clinit>".into()),
                    );
                }
                continue;
            }

            // Verify `<clinit>` has a tier 1-2 body containing an exact `$ENTRIES = enumEntries($VALUES)`
            // store and no remaining writes to `ef` after removing it.
            if clinit.has_no_body() || clinit.tier >= Tier::Listing {
                if let Some(cm) = unit.class_mut(cid) {
                    log_once(
                        &mut cm.kotlin_log,
                        "enum entries",
                        KLog::Refused("<clinit> not tier 1-2".into()),
                    );
                }
                continue;
            }
            let Some(to_remove) = find_entries_init_indices(
                program,
                c_ty,
                self_array_ty,
                enum_entries_ty,
                enum_entries_fn,
                &clinit.body.stmts,
                ef,
                values_field,
            ) else {
                if let Some(cm) = unit.class_mut(cid) {
                    log_once(
                        &mut cm.kotlin_log,
                        "enum entries",
                        KLog::Refused(
                            "<clinit> does not match $ENTRIES = enumEntries($VALUES)".into(),
                        ),
                    );
                }
                continue;
            };

            // Remove `$ENTRIES = enumEntries($VALUES)` from `<clinit>`.
            if let Some(cm) = unit.class_mut(cid) {
                for mem in &mut cm.members {
                    if let MemberAst::Method(x) = mem {
                        if x.kind == MethodKind::StaticInit && x.hidden.is_none() {
                            let mut idx = 0usize;
                            x.body.stmts.retain(|_| {
                                let keep = !to_remove.contains(&idx);
                                idx += 1;
                                keep
                            });
                        }
                    }
                }
                cm.kotlin_log.push(("enum entries", KLog::Rewrite));
            }
            changed |= hide::hide(
                unit,
                MemberKey::Field(ef),
                hidden_by(HideKind::Kotlin(KotlinHide::Entries), MemberKey::Class(cid)),
            );
            if let Some(ge_id) = ge {
                changed |= hide::hide(
                    unit,
                    MemberKey::Method(ge_id),
                    hidden_by(HideKind::Kotlin(KotlinHide::Entries), MemberKey::Class(cid)),
                );
            }
        }
        changed
    }
}

fn is_dead_or_hidden_caller(unit: &UnitAst, program: &Program<'_>, caller: MethodId) -> bool {
    let Some((cd, _)) = program.method_def(caller) else {
        return false;
    };
    let Some(uc) = unit.class(cd.id) else {
        return false;
    };
    uc.hidden.is_some()
        || uc
            .methods()
            .find(|m| m.id == caller)
            .is_some_and(|m| m.hidden.is_some())
}

fn invalidate_assigned_locals_in_expr(expr: &Expr, locals: &mut BTreeSet<LocalId>) {
    let mut invalidated = BTreeSet::new();
    let w = walk::for_each_expr_in(expr, &mut |e| {
        if let ExprKind::Assign { target, .. } = &e.kind {
            if let ExprKind::Local(l) = target.kind {
                invalidated.insert(l);
            }
        }
    });
    if w.truncated {
        locals.clear();
    } else {
        for l in invalidated {
            locals.remove(&l);
        }
    }
}

fn collect_values_locals(
    program: &Program<'_>,
    c_ty: TypeId,
    self_array_ty: Option<TypeId>,
    stmts: &[Stmt],
    values_field: Option<FieldId>,
) -> BTreeSet<LocalId> {
    let mut locals = BTreeSet::new();
    for st in stmts {
        match st {
            // `arr = $VALUES;` or `arr = values();` or `arr = $values();`
            Stmt::Declare { local, init } => {
                if let Some(e) = init {
                    invalidate_assigned_locals_in_expr(e, &mut locals);
                    if is_values_array_expr(program, c_ty, self_array_ty, e, values_field, &locals)
                    {
                        locals.insert(*local);
                    } else {
                        locals.remove(local);
                    }
                } else {
                    locals.remove(local);
                }
            }
            // `$VALUES = arr;` (kotlinc writes `val arr = $values(); $VALUES = arr; $ENTRIES = enumEntries(arr);`)
            Stmt::Expr(Expr {
                kind:
                    ExprKind::Assign {
                        target,
                        op: None,
                        value,
                    },
                ..
            }) if values_field.is_some_and(
                |vf| matches!(target.kind, ExprKind::Field { obj: None, field } if field == vf),
            ) =>
            {
                invalidate_assigned_locals_in_expr(value, &mut locals);
                if let ExprKind::Local(l) = walk::strip_casts(value).kind {
                    locals.insert(l);
                }
            }
            // `arr = rhs;` — keep/insert if `rhs` is `$VALUES`, otherwise invalidate `arr`.
            Stmt::Expr(Expr {
                kind: ExprKind::Assign { target, op, value },
                ..
            }) if matches!(target.kind, ExprKind::Local(_)) => {
                let ExprKind::Local(l) = target.kind else {
                    continue;
                };
                invalidate_assigned_locals_in_expr(value, &mut locals);
                if op.is_none()
                    && is_values_array_expr(
                        program,
                        c_ty,
                        self_array_ty,
                        value,
                        values_field,
                        &locals,
                    )
                {
                    locals.insert(l);
                } else {
                    locals.remove(&l);
                }
            }
            other => {
                let mut invalidated = BTreeSet::new();
                let w = walk::for_each_expr(std::slice::from_ref(other), &mut |e| {
                    if let ExprKind::Assign { target, .. } = &e.kind {
                        if let ExprKind::Local(l) = target.kind {
                            invalidated.insert(l);
                        }
                    }
                });
                if w.truncated {
                    locals.clear();
                } else {
                    for l in invalidated {
                        locals.remove(&l);
                    }
                }
            }
        }
    }
    locals
}

fn stmt_writes_field(stmt: &Stmt, fid: FieldId) -> bool {
    let mut writes = false;
    let w = walk::for_each_expr(std::slice::from_ref(stmt), &mut |e| {
        if let ExprKind::Assign { target, .. } = &e.kind {
            if matches!(target.kind, ExprKind::Field { field, .. } if field == fid) {
                writes = true;
            }
        }
    });
    writes || w.truncated
}

fn method_returns_static_field(m: &MethodAst, field: FieldId) -> bool {
    let stmts: Vec<&Stmt> = m
        .body
        .stmts
        .iter()
        .filter(|s| !matches!(s, Stmt::Comment(_)))
        .collect();
    match stmts.as_slice() {
        [
            Stmt::Return(Some(Expr {
                kind:
                    ExprKind::Field {
                        obj: None,
                        field: f,
                    },
                ..
            })),
        ] => *f == field,
        [
            Stmt::Declare {
                local,
                init:
                    Some(Expr {
                        kind:
                            ExprKind::Field {
                                obj: None,
                                field: f,
                            },
                        ..
                    }),
            },
            Stmt::Return(Some(Expr {
                kind: ExprKind::Local(ret_l),
                ..
            })),
        ] => *f == field && *ret_l == *local,
        _ => false,
    }
}

fn is_values_array_expr(
    program: &Program<'_>,
    c_ty: TypeId,
    self_array_ty: Option<TypeId>,
    expr: &Expr,
    values_field: Option<FieldId>,
    values_locals: &BTreeSet<LocalId>,
) -> bool {
    let inner = walk::strip_casts(expr);
    match &inner.kind {
        ExprKind::Field { obj: None, field } => values_field == Some(*field),
        ExprKind::Local(l) => values_locals.contains(l),
        ExprKind::SynthCall {
            recv: None,
            name,
            args,
            ..
        } => &**name == "values" && args.is_empty(),
        ExprKind::Call {
            recv: None,
            kind: InvokeKind::Static,
            target: InvokeTarget::Method(m),
            args,
            ..
        } if args.is_empty() => {
            let s = program.symbols();
            let ms = s.method(*m);
            ms.class == c_ty
                && s.get_proto(ms.proto)
                    .is_some_and(|p| p.params.is_empty() && Some(p.ret) == self_array_ty)
        }
        _ => false,
    }
}

#[allow(clippy::too_many_arguments, reason = "entries init matcher")]
fn is_entries_init_value(
    program: &Program<'_>,
    c_ty: TypeId,
    self_array_ty: Option<TypeId>,
    enum_entries_ty: Option<TypeId>,
    enum_entries_fn: Option<MethodId>,
    value: &Expr,
    entries_field: FieldId,
    values_field: Option<FieldId>,
    values_locals: &BTreeSet<LocalId>,
) -> bool {
    let s = program.symbols();
    let ef_ty = s.field(entries_field).ty;
    match &walk::strip_casts(value).kind {
        ExprKind::Call {
            kind: InvokeKind::Static,
            target: InvokeTarget::Method(callee),
            args,
            ..
        } => {
            let [arg] = args.as_slice() else {
                return false;
            };
            let csym = s.method(*callee);
            let cname = s.get_string(csym.name).unwrap_or("");
            let ret_ty = s.get_proto(csym.proto).map(|p| p.ret);
            let ret_desc = ret_ty.map_or("", |t| s.type_desc(t));
            let callee_ok = cname == "enumEntries"
                || enum_entries_fn == Some(*callee)
                || ret_desc == "Lkotlin/enums/EnumEntries;"
                || (enum_entries_ty.is_some() && ret_ty == enum_entries_ty)
                || ret_ty == Some(ef_ty);
            callee_ok
                && is_values_array_expr(
                    program,
                    c_ty,
                    self_array_ty,
                    arg,
                    values_field,
                    values_locals,
                )
        }
        ExprKind::New { ty, args, .. } => {
            let [arg] = args.as_slice() else {
                return false;
            };
            let implements_entries = ty.class_id().is_some_and(|nt| {
                program
                    .class(nt)
                    .is_some_and(|cd| cd.interfaces.contains(&ef_ty))
            });
            implements_entries
                && is_values_array_expr(
                    program,
                    c_ty,
                    self_array_ty,
                    arg,
                    values_field,
                    values_locals,
                )
        }
        _ => false,
    }
}

fn stmt_mentions_local(stmt: &Stmt, target: LocalId) -> bool {
    let mut used = false;
    let w = walk::for_each_expr(std::slice::from_ref(stmt), &mut |e| {
        if matches!(e.kind, ExprKind::Local(l) if l == target) {
            used = true;
        }
    });
    used || w.truncated
}

/// Finds the statement indices in `<clinit>` that initialise `entries_field` from
/// `enumEntries($VALUES)` (Tier 1 single statement or Tier 2 `var tmp = enumEntries(..); ef = tmp;`),
/// returning `None` if no match is found or any other statement writes `entries_field`.
#[allow(clippy::too_many_arguments, reason = "entries clinit matcher")]
fn find_entries_init_indices(
    program: &Program<'_>,
    c_ty: TypeId,
    self_array_ty: Option<TypeId>,
    enum_entries_ty: Option<TypeId>,
    enum_entries_fn: Option<MethodId>,
    stmts: &[Stmt],
    entries_field: FieldId,
    values_field: Option<FieldId>,
) -> Option<BTreeSet<usize>> {
    let values_locals = collect_values_locals(program, c_ty, self_array_ty, stmts, values_field);
    let mut to_remove = BTreeSet::new();
    let mut i = 0usize;
    while i < stmts.len() {
        let Some(st) = stmts.get(i) else { break };
        // Tier 1: `ef = enumEntries(values);`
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
            if matches!(target.kind, ExprKind::Field { obj: None, field } if field == entries_field)
                && is_entries_init_value(
                    program,
                    c_ty,
                    self_array_ty,
                    enum_entries_ty,
                    enum_entries_fn,
                    value,
                    entries_field,
                    values_field,
                    &values_locals,
                )
            {
                to_remove.insert(i);
                i += 1;
                continue;
            }
        }
        // Tier 2: `var tmp = enumEntries(values); ef = tmp;`
        if let Stmt::Declare {
            local: tmp,
            init: Some(init_e),
        } = st
        {
            if is_entries_init_value(
                program,
                c_ty,
                self_array_ty,
                enum_entries_ty,
                enum_entries_fn,
                init_e,
                entries_field,
                values_field,
                &values_locals,
            ) {
                if let Some(Stmt::Expr(Expr {
                    kind:
                        ExprKind::Assign {
                            target,
                            op: None,
                            value,
                        },
                    ..
                })) = stmts.get(i + 1)
                {
                    if matches!(target.kind, ExprKind::Field { obj: None, field } if field == entries_field)
                        && matches!(walk::strip_casts(value).kind, ExprKind::Local(l) if l == *tmp)
                    {
                        let used_elsewhere = stmts.iter().enumerate().any(|(j, other)| {
                            j != i && j != i + 1 && stmt_mentions_local(other, *tmp)
                        });
                        if !used_elsewhere {
                            to_remove.insert(i);
                            to_remove.insert(i + 1);
                            i += 2;
                            continue;
                        }
                    }
                }
            }
        }
        if stmt_writes_field(st, entries_field) {
            return None;
        }
        i += 1;
    }
    (!to_remove.is_empty()).then_some(to_remove)
}

fn log_once(log: &mut Vec<(&'static str, KLog)>, pass: &'static str, entry: KLog) {
    if !log.iter().any(|(p, e)| *p == pass && *e == entry) {
        log.push((pass, entry));
    }
}

// ---------------------------------------------------------------------------
// Row 10: `$$forInline copies`
// ---------------------------------------------------------------------------

struct ForInlineCopiesPass;

impl Pass for ForInlineCopiesPass {
    fn name(&self) -> &'static str {
        "$$forInline copies"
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
        let mut to_hide: Vec<(ClassId, MethodId)> = Vec::new();

        for c in &unit.classes {
            if fuel.consume(1).is_err() {
                break;
            }
            if c.hidden.is_some() {
                continue;
            }
            let Some(meta) = kp.metadata(c.id) else {
                continue;
            };
            let inline_suspend: BTreeSet<&str> = match &meta.metadata {
                KotlinMetadata::Class(k) => k
                    .functions
                    .iter()
                    .filter(|f| f.flags.is_inline() && f.flags.is_suspend())
                    .map(|f| f.name.as_str())
                    .collect(),
                KotlinMetadata::FileFacade(p)
                | KotlinMetadata::MultiFileClassPart { package: p, .. } => p
                    .functions
                    .iter()
                    .filter(|f| f.flags.is_inline() && f.flags.is_suspend())
                    .map(|f| f.name.as_str())
                    .collect(),
                _ => BTreeSet::new(),
            };
            if inline_suspend.is_empty() {
                continue;
            }
            for m in c.methods() {
                if m.hidden.is_some() || !m.access.is_private() || !m.access.is_static() {
                    continue;
                }
                let name = shape::name(program, m.id);
                let Some(stem) = name.strip_suffix("$$forInline") else {
                    continue;
                };
                if !inline_suspend.contains(stem) {
                    continue;
                }
                if program.xrefs_to_method(m.id).is_empty()
                    && facts.plan.decl_refs().of(RefKey::Method(m.id)).is_empty()
                {
                    to_hide.push((c.id, m.id));
                }
            }
        }

        let mut changed = false;
        for (cid, mid) in to_hide {
            if hide::hide(
                unit,
                MemberKey::Method(mid),
                hidden_by(
                    HideKind::Kotlin(KotlinHide::ForInline),
                    MemberKey::Class(cid),
                ),
            ) {
                if let Some(c) = unit.class_mut(cid) {
                    c.kotlin_log.push(("$$forInline copies", KLog::Rewrite));
                }
                changed = true;
            }
        }
        changed
    }
}

#[cfg(test)]
#[allow(
    clippy::expect_used,
    reason = "unit tests assert directly on collect_values_locals"
)]
mod tests {
    use dexrs_ast::{Expr, ExprKind, JType, Literal, LocalId, Stmt};
    use dexrs_model::{FieldId, Program, TypeId};

    use super::collect_values_locals;

    #[test]
    fn collect_values_locals_invalidates_reassigned_local() {
        let mut program = Program::new();
        program.finish().expect("finish empty program");

        let obj_ty = program.object_type();
        let arr_ty = JType::Array(Box::new(JType::class(obj_ty)));
        let values_field = FieldId(0);
        let l0 = LocalId(0);
        let l1 = LocalId(1);

        let stmts = vec![
            // `var l0 = $VALUES;`
            Stmt::Declare {
                local: l0,
                init: Some(Expr::synth(
                    ExprKind::Field {
                        obj: None,
                        field: values_field,
                    },
                    arr_ty.clone(),
                )),
            },
            // `var l1 = l0;`
            Stmt::Declare {
                local: l1,
                init: Some(Expr::local(l0, arr_ty.clone())),
            },
            // `l0 = null;` -> must invalidate `l0`, while `l1` still holds `$VALUES`.
            Stmt::Expr(Expr::synth(
                ExprKind::Assign {
                    target: Box::new(Expr::local(l0, arr_ty.clone())),
                    op: None,
                    value: Box::new(Expr::lit(Literal::Null, JType::Null)),
                },
                arr_ty,
            )),
        ];

        let locals = collect_values_locals(&program, TypeId(0), None, &stmts, Some(values_field));
        assert!(
            !locals.contains(&l0),
            "reassigned local must be invalidated from values locals"
        );
        assert!(
            locals.contains(&l1),
            "non-reassigned local initialized from $VALUES must remain tracked"
        );
    }
}
