//! Kotlin legalise (`docs/KOTLIN.md` §3.3, §5.3, §5.6).
//!
//! Runs after each fixpoint on a Kotlin unit (through `dexrs_idioms::run_legalise_with`) and
//! adds only what kotlinc needs: local Kotlin facts (`LocalDecl::kotlin`), hoisting
//! assignments used as values, boxing/unboxing cleanup, primitive conversions, primitive `==`
//! non-null assertions, `!!` at dereferences of platform-valued `T?` locals and `as T?` casts,
//! Java property-syntax fallback when a field shadows the getter, SAM constructors for
//! ambiguous lambda arguments, and overload-disambiguating casts.

use std::collections::BTreeSet;

use dexrs_ast::{
    Body, ClassAst, ElvisDefault, Expr, ExprKind, JBinOp, JType, JUnOp, KArg, KBlock, KInit,
    KLocal, KNull, KType, LambdaBody, Literal, LocalDecl, LocalId, LocalRole, MemberAst, MethodAst,
    MethodKind, PropRef, Stmt, TemplatePart, UnitAst, WhenCond,
};
use dexrs_idioms::{IdiomTarget, LEGALISE, Pass, Scope, UnitFacts};
use dexrs_ir::{Fuel, InvokeTarget};
use dexrs_model::{InvokeKind, MethodId, Prim, Subtype};
use dexrs_types::Nullability;

use super::flow::{
    BodyStability, Child, Env, Fact, collect_assigned_in_expr, collect_assigned_in_stmts,
    collect_body_stability, expr_diverges, facts_of, stmt_contains_break_to,
    visit_expr_children_and_blocks,
};
use super::hoist::{hoist_assignments, hoist_standalone_expr};
use super::kty::{
    KTy, Known, Null, is_number, jtype_id, literal_fits, of_jtype, of_ktype, promoted,
};
use super::names::{has_accessible_field, java_property_name};
use super::overload::{CallArgs, CallResolution, check_call, check_ctor};
use super::typing::{Cx, cast_prints_non_null, parse_desc_jtype, parse_param_descs};

/// Maximum recursion depth for legalise rewrites (sized for a 2 MiB debug stack).
const LEG_DEPTH: usize = dexrs_ast::MAX_DEPTH;

/// The Kotlin legalise pass (`docs/KOTLIN.md` §3.3): [`Pass::name`] is
/// [`dexrs_idioms::LEGALISE`] and [`Pass::targets`] is `&[IdiomTarget::Kotlin]`.
#[must_use]
pub fn legalise() -> &'static dyn Pass {
    &KotlinLegalise
}

struct KotlinLegalise;

impl Pass for KotlinLegalise {
    fn name(&self) -> &'static str {
        LEGALISE
    }

    fn targets(&self) -> &'static [IdiomTarget] {
        &[IdiomTarget::Kotlin]
    }

    fn run(&self, unit: &mut UnitAst, facts: &UnitFacts<'_>, fuel: &mut Fuel) -> bool {
        let mut changed = false;
        for class in &mut unit.classes {
            if fuel.remaining() == 0 {
                break;
            }
            if legalise_class(class, facts, fuel) {
                changed = true;
            }
        }
        changed
    }
}

fn legalise_class(class: &mut ClassAst, facts: &UnitFacts<'_>, fuel: &mut Fuel) -> bool {
    // An anonymous class printed at its creation site (`object : T { .. }`) is hidden from
    // the class list but its members print, so they are legalised like any other class's.
    let printed_in_place = class
        .hidden
        .as_ref()
        .is_some_and(|h| h.why == dexrs_ast::HideKind::Anonymous);
    if (class.hidden.is_some() && !printed_in_place) || fuel.remaining() == 0 {
        return false;
    }
    let class_ty = class.ty;
    let known = Known::of(facts.program);
    let mut changed = false;

    for member in &mut class.members {
        if fuel.remaining() == 0 {
            break;
        }
        match member {
            MemberAst::Method(m) => {
                if m.hidden.is_some() {
                    continue;
                }
                if legalise_method(class_ty, m, &known, facts, fuel) {
                    changed = true;
                }
            }
            MemberAst::Synth(sm) => {
                let ret = sm.ret.clone();
                let scope = Scope::new(facts, class_ty).with_return(&ret);
                if legalise_body(&mut sm.body, None, &scope, fuel) {
                    changed = true;
                }
            }
            MemberAst::Field(f) => {
                if f.hidden.is_some() {
                    continue;
                }
                if let Some(init) = &mut f.init {
                    let target_ty = of_jtype(&known, &f.ty, Null::Platform);
                    let scope = Scope::new(facts, class_ty);
                    if legalise_expr_init(init, &mut f.locals, Some(&target_ty), &scope, fuel) {
                        changed = true;
                    }
                }
            }
            MemberAst::Class(_) => {}
        }
    }

    // Enum constant constructor arguments (`enum_constants` and `named_enum_constants`).
    if (!class.enum_constants.is_empty() || !class.named_enum_constants.is_empty())
        && fuel.remaining() > 0
    {
        let enum_param_tys = enum_ctor_param_types(class, &known);
        let scope = Scope::new(facts, class_ty);
        for ec in &mut class.enum_constants {
            if fuel.remaining() == 0 {
                break;
            }
            let targets = enum_param_tys
                .as_deref()
                .filter(|ps| ps.len() == ec.args.len());
            for (i, arg) in ec.args.iter_mut().enumerate() {
                if fuel.remaining() == 0 {
                    break;
                }
                let target = targets.and_then(|ps| ps.get(i));
                if legalise_expr_init(arg, &mut ec.locals, target, &scope, fuel) {
                    changed = true;
                }
            }
        }
        for (_, ec) in &mut class.named_enum_constants {
            if fuel.remaining() == 0 {
                break;
            }
            let targets = enum_param_tys
                .as_deref()
                .filter(|ps| ps.len() == ec.args.len());
            for (i, arg) in ec.args.iter_mut().enumerate() {
                if fuel.remaining() == 0 {
                    break;
                }
                let target = targets.and_then(|ps| ps.get(i));
                if legalise_expr_init(arg, &mut ec.locals, target, &scope, fuel) {
                    changed = true;
                }
            }
        }
    }

    if let Some(kcls) = class.kotlin.as_deref_mut() {
        let base_scope = Scope::new(facts, class_ty);
        let primary_ctor = kcls.primary.as_ref().map(|p| p.ctor);

        // Primary constructor parameter defaults and super/this delegation arguments.
        if let Some(primary) = &mut kcls.primary {
            let pscope = Scope::new(facts, class_ty).with_method(primary.ctor, false);
            for p in &mut primary.params {
                if fuel.remaining() == 0 {
                    break;
                }
                if let Some(def) = &mut p.default {
                    let target_ty = of_ktype(&known, &p.ty);
                    if legalise_expr_init(def, &mut kcls.locals, Some(&target_ty), &pscope, fuel) {
                        changed = true;
                    }
                }
            }
            if let Some(deleg) = &mut primary.delegation {
                for arg in deleg {
                    if fuel.remaining() == 0 {
                        break;
                    }
                    if legalise_expr_init(arg, &mut kcls.locals, None, &pscope, fuel) {
                        changed = true;
                    }
                }
            }
        }

        // Class `init { .. }` blocks (over `kcls.locals`).
        let init_scope = match primary_ctor {
            Some(c) => Scope::new(facts, class_ty).with_method(c, false),
            None => Scope::new(facts, class_ty),
        };
        for item in &mut kcls.init_order {
            if fuel.remaining() == 0 {
                break;
            }
            if let KInit::Block(stmts) = item {
                let mut tmp = Body {
                    stmts: std::mem::take(stmts),
                    locals: std::mem::take(&mut kcls.locals),
                };
                if legalise_body(&mut tmp, primary_ctor, &init_scope, fuel) {
                    changed = true;
                }
                *stmts = tmp.stmts;
                kcls.locals = tmp.locals;
            }
        }

        // Properties: initialisers, delegates, custom getter and setter bodies.
        for prop in &mut kcls.properties {
            if fuel.remaining() == 0 {
                break;
            }
            if let Some(init) = &mut prop.init {
                let target_ty = of_ktype(&known, &prop.ty);
                if legalise_expr_init(init, &mut kcls.locals, Some(&target_ty), &base_scope, fuel) {
                    changed = true;
                }
            }
            if let Some(del) = &mut prop.delegate {
                if legalise_expr_init(del, &mut kcls.locals, None, &base_scope, fuel) {
                    changed = true;
                }
            }
            if let Some(gb) = &mut prop.get_body {
                let ret = prop.ty.ty.clone();
                let mut gscope = Scope::new(facts, class_ty).with_return(&ret);
                if let Some(g) = prop.getter {
                    let is_static = method_is_static(facts, class_ty, g);
                    gscope = gscope.with_method(g, is_static);
                }
                if legalise_body(gb, prop.getter, &gscope, fuel) {
                    changed = true;
                }
            }
            if let Some(sb) = &mut prop.set_body {
                let mut sscope = Scope::new(facts, class_ty);
                if let Some(s) = prop.setter {
                    let is_static = method_is_static(facts, class_ty, s);
                    sscope = sscope.with_method(s, is_static);
                }
                if legalise_body(sb, prop.setter, &sscope, fuel) {
                    changed = true;
                }
            }
        }
    }

    changed
}

fn method_is_static(facts: &UnitFacts<'_>, class_ty: dexrs_model::TypeId, m: MethodId) -> bool {
    facts
        .program
        .class(class_ty)
        .and_then(|c| c.methods.iter().find(|md| md.id == m))
        .is_some_and(|md| md.access.is_static())
}

/// Returns the user-visible parameter types of an enum class's unique constructor (if known),
/// so enum constant arguments receive slot conversions.
fn enum_ctor_param_types(class: &ClassAst, known: &Known) -> Option<Vec<KTy>> {
    if let Some(primary) = class.kotlin.as_deref().and_then(|k| k.primary.as_ref()) {
        return Some(
            primary
                .params
                .iter()
                .map(|p| of_ktype(known, &p.ty))
                .collect(),
        );
    }
    let mut ctors = class.members.iter().filter_map(|m| match m {
        MemberAst::Method(x) if x.kind == MethodKind::Constructor => Some(x),
        _ => None,
    });
    let ctor = ctors.next()?;
    if ctors.next().is_some() || ctor.params.len() < 2 {
        return None;
    }
    Some(
        ctor.params
            .iter()
            .skip(2)
            .map(|p| {
                ctor.body.locals.get(p.local.index()).map_or_else(
                    || KTy::unknown(JType::Null),
                    |d| of_jtype(known, &d.ty, Null::Platform),
                )
            })
            .collect(),
    )
}

fn legalise_method(
    class_ty: dexrs_model::TypeId,
    m: &mut MethodAst,
    known: &Known,
    facts: &UnitFacts<'_>,
    fuel: &mut Fuel,
) -> bool {
    let mut changed = false;
    let ret = m.ret.clone();
    let scope = Scope::new(facts, class_ty)
        .with_method(m.id, m.kind.is_static())
        .with_return(&ret);
    if legalise_body(&mut m.body, Some(m.id), &scope, fuel) {
        changed = true;
    }
    if let Some(kf) = m.kotlin.as_deref_mut() {
        let pscope = Scope::new(facts, class_ty).with_method(m.id, m.kind.is_static());
        for p in &mut kf.params {
            if fuel.remaining() == 0 {
                break;
            }
            if let Some(def) = &mut p.default {
                let target_ty = of_ktype(known, &p.ty);
                if legalise_expr_init(def, &mut m.body.locals, Some(&target_ty), &pscope, fuel) {
                    changed = true;
                }
            }
        }
    }
    changed
}

fn legalise_body(
    body: &mut Body,
    method: Option<MethodId>,
    scope: &Scope<'_>,
    fuel: &mut Fuel,
) -> bool {
    if fuel.consume(1).is_err() {
        return false;
    }
    let mut changed = false;

    // 1. Locals (`LocalDecl::kotlin`).
    if fill_locals(body, method, scope, fuel) {
        changed = true;
    }

    // 2. Assignments as values (hoisting, loop conditions, conditional `run { }`) BEFORE
    //    boxing/conversions so hoisted assignments and temporaries receive full conversion
    //    and compound-assignment expansion.
    if hoist_assignments(body, fuel) {
        changed = true;
        // Fill Kotlin facts for any newly introduced `val` temporaries.
        let _ = fill_locals(body, method, scope, fuel);
    }

    if fuel.remaining() == 0 {
        return changed;
    }

    // Compute per-local stability facts ONCE for all 7 subsequent passes.
    let stability = collect_body_stability(&body.stmts, body.locals.len(), &mut || {
        fuel.consume(1).is_ok()
    });
    if fuel.remaining() == 0 {
        return changed;
    }

    // 2b. Strip redundant widening/identity reference casts (`String as CharSequence`,
    //     `ArrayList as List`, `T as T`) that would otherwise print as nullable `as T?` and break
    //     non-null Kotlin slots (`docs/VERIFY.md` §3.7).
    if run_pass_on_body(body, scope, &stability, fuel, strip_redundant_casts_stmts) {
        changed = true;
    }

    // 2c. Rewrite Kotlin facade extension calls (`StringsKt.trim(s)` -> `s.trim()`,
    //     `TuplesKt.to(a, b)` -> `a.to(b)`) and unwrap `vararg` `ArrayLit` calls
    //     (`listOf(arrayOf(a, b))` -> `listOf(a, b)`).
    if run_pass_on_body(body, scope, &stability, fuel, rewrite_kotlin_calls_stmts) {
        changed = true;
    }

    // 3. Boxing (`Integer.valueOf(x)`, `x.intValue()`).
    if run_pass_on_body(body, scope, &stability, fuel, rewrite_boxing_stmts) {
        changed = true;
    }

    // 4. Conversions (compound assignment expansion, operator & slot conversions).
    if run_pass_on_body(body, scope, &stability, fuel, rewrite_conversions_stmts) {
        changed = true;
    }

    // 5. Primitive equality `!!` on boxed operand.
    if run_pass_on_body(body, scope, &stability, fuel, rewrite_equality_stmts) {
        changed = true;
    }

    // 6. `!!` at dereferences of platform-valued `T?` locals and `as T?` casts.
    if run_pass_on_body(body, scope, &stability, fuel, rewrite_deref_not_null_stmts) {
        changed = true;
    }

    // 7. Java property syntax (§5.6): fall back to getter/setter call when a field shadows it.
    if run_pass_on_body(body, scope, &stability, fuel, rewrite_java_props_stmts) {
        changed = true;
    }

    // 8. SAM arguments (§5.6): set `sam_ctor` on ambiguous bare lambdas.
    if run_pass_on_body(body, scope, &stability, fuel, rewrite_sam_args_stmts) {
        changed = true;
    }

    // 9. Overload casts (§3.3, §5.6): cast arguments where another overload would win.
    if run_pass_on_body(body, scope, &stability, fuel, rewrite_overload_casts_stmts) {
        changed = true;
    }

    changed
}

fn run_expr_step(
    expr: &mut Expr,
    locals: &[LocalDecl],
    scope: &Scope<'_>,
    fuel: &mut Fuel,
    ctx: ExprCtx<'_>,
    f: ExprFn,
) -> bool {
    if fuel.remaining() == 0 {
        return false;
    }
    let cx = Cx::new(scope, locals, &[], fuel.remaining());
    let mut env = Env::empty();
    let mut mutated = Vec::new();
    let c = f(&cx, expr, &mut env, ctx, &mut mutated, 0);
    let _ = cx.charge_to(fuel);
    c
}

fn legalise_expr_init(
    expr: &mut Expr,
    locals: &mut Vec<LocalDecl>,
    target: Option<&KTy>,
    scope: &Scope<'_>,
    fuel: &mut Fuel,
) -> bool {
    if fuel.consume(1).is_err() {
        return false;
    }
    let mut changed = false;
    if hoist_standalone_expr(expr, locals, fuel) {
        changed = true;
    }
    if run_expr_step(
        expr,
        locals,
        scope,
        fuel,
        ExprCtx::None,
        strip_redundant_casts_expr,
    ) {
        changed = true;
    }
    if run_expr_step(
        expr,
        locals,
        scope,
        fuel,
        ExprCtx::None,
        rewrite_kotlin_calls_expr,
    ) {
        changed = true;
    }
    let box_ctx = ExprCtx::Boxing(target.map_or(BoxingSlot::Preserve, boxing_slot_of));
    if run_expr_step(expr, locals, scope, fuel, box_ctx, rewrite_boxing_expr) {
        changed = true;
    }
    if run_expr_step(
        expr,
        locals,
        scope,
        fuel,
        ExprCtx::None,
        rewrite_conversions_expr,
    ) {
        changed = true;
    }
    if let Some(slot) = target {
        if fuel.remaining() > 0 {
            let cx = Cx::new(scope, locals, &[], fuel.remaining());
            let env = Env::empty();
            if convert_for_slot(&cx, expr, slot, &env, true) {
                changed = true;
            }
            let _ = cx.charge_to(fuel);
        }
    }
    if run_expr_step(
        expr,
        locals,
        scope,
        fuel,
        ExprCtx::None,
        rewrite_equality_expr,
    ) {
        changed = true;
    }
    if run_expr_step(
        expr,
        locals,
        scope,
        fuel,
        ExprCtx::None,
        rewrite_deref_not_null_expr,
    ) {
        changed = true;
    }
    if run_expr_step(
        expr,
        locals,
        scope,
        fuel,
        ExprCtx::None,
        rewrite_java_props_expr,
    ) {
        changed = true;
    }
    if run_expr_step(
        expr,
        locals,
        scope,
        fuel,
        ExprCtx::None,
        rewrite_sam_args_expr,
    ) {
        changed = true;
    }
    if run_expr_step(
        expr,
        locals,
        scope,
        fuel,
        ExprCtx::None,
        rewrite_overload_casts_expr,
    ) {
        changed = true;
    }
    changed
}

fn run_pass_on_body(
    body: &mut Body,
    scope: &Scope<'_>,
    stability: &BodyStability,
    fuel: &mut Fuel,
    f: StmtFn,
) -> bool {
    if fuel.remaining() == 0 {
        return false;
    }
    let scope = scope.with_locals(&body.locals);
    let cx = Cx::with_stability(&scope, &body.locals, stability, fuel.remaining());
    let mut env = Env::empty();
    let mut mutated = Vec::new();
    let (changed, _) = f(&cx, &mut body.stmts, &mut env, &mut mutated, 0);
    let _ = cx.charge_to(fuel);
    changed
}

// ============================================================================================
// Step 1: Locals (`LocalDecl::kotlin`)
// ============================================================================================

/// Whether a `Stmt::Declare` initialiser requires an explicit type annotation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum DeclInitKind {
    /// No initialiser or `null` literal, or an `Int` literal initialising `Byte`/`Short`/`Long`.
    NeedsExplicit,
    /// Non-null initialiser whose inferred Kotlin type matches the local's type.
    Inferred,
}

fn fill_locals(
    body: &mut Body,
    method: Option<MethodId>,
    scope: &Scope<'_>,
    fuel: &mut Fuel,
) -> bool {
    if fuel.remaining() == 0 {
        return false;
    }
    let types = method
        .and_then(|m| scope.facts().method(m))
        .and_then(|f| f.types.as_ref());
    let mut decl_inits: Vec<Option<DeclInitKind>> = vec![None; body.locals.len()];
    scan_local_decls(&body.stmts, &body.locals, &mut decl_inits, fuel, 0);

    let mut changed = false;
    for (i, d) in body.locals.iter_mut().enumerate() {
        if fuel.consume(1).is_err() {
            break;
        }
        if d.kotlin.is_some() || !matches!(d.role, LocalRole::Var) {
            continue;
        }
        let knull = if d.ty.is_primitive() {
            KNull::NotNull
        } else {
            match types {
                Some(t) if !d.values.is_empty() => {
                    if d.values
                        .iter()
                        .all(|v| t.nullability(*v) == Nullability::NotNull)
                    {
                        KNull::NotNull
                    } else if d
                        .values
                        .iter()
                        .any(|v| t.nullability(*v) == Nullability::Nullable)
                    {
                        KNull::Nullable
                    } else {
                        KNull::Platform
                    }
                }
                _ => KNull::Platform,
            }
        };
        let explicit_type = matches!(
            decl_inits.get(i).copied().flatten(),
            Some(DeclInitKind::NeedsExplicit)
        );
        let ty = match knull {
            KNull::NotNull => KType::not_null(d.ty.clone()),
            KNull::Nullable => KType::nullable(d.ty.clone()),
            KNull::Platform => {
                if explicit_type {
                    KType::nullable(d.ty.clone())
                } else {
                    KType::platform(d.ty.clone())
                }
            }
        };
        d.kotlin = Some(KLocal {
            ty,
            null: knull,
            explicit_type,
        });
        changed = true;
    }
    changed
}

fn scan_local_decls(
    stmts: &[Stmt],
    locals: &[LocalDecl],
    decl_inits: &mut [Option<DeclInitKind>],
    fuel: &mut Fuel,
    depth: usize,
) {
    if depth > LEG_DEPTH || fuel.consume(1).is_err() {
        return;
    }
    for s in stmts {
        if fuel.consume(1).is_err() {
            return;
        }
        if let Stmt::Declare { local, init } = s {
            if let Some(slot) = decl_inits.get_mut(local.index()) {
                let needs_explicit = match init {
                    None => true,
                    Some(e) if matches!(e.kind, ExprKind::Lit(Literal::Null)) => true,
                    Some(e) if matches!(e.kind, ExprKind::Lit(Literal::Int(_))) => {
                        locals.get(local.index()).is_some_and(|d| {
                            matches!(d.ty, JType::Prim(Prim::Byte | Prim::Short | Prim::Long))
                        })
                    }
                    Some(_) => false,
                };
                *slot = Some(if needs_explicit {
                    DeclInitKind::NeedsExplicit
                } else {
                    DeclInitKind::Inferred
                });
            }
        }
        s.for_each_expr(|e| scan_expr_blocks_for_decls(e, locals, decl_inits, fuel, depth + 1));
        for list in s.child_lists() {
            scan_local_decls(list, locals, decl_inits, fuel, depth + 1);
        }
    }
}

fn scan_expr_blocks_for_decls(
    e: &Expr,
    locals: &[LocalDecl],
    decl_inits: &mut [Option<DeclInitKind>],
    fuel: &mut Fuel,
    depth: usize,
) {
    if depth > LEG_DEPTH || fuel.consume(1).is_err() {
        return;
    }
    visit_expr_children_and_blocks(e, &mut |child| match child {
        Child::Expr(x) => scan_expr_blocks_for_decls(x, locals, decl_inits, fuel, depth + 1),
        Child::Block(b) => {
            scan_local_decls(&b.stmts, locals, decl_inits, fuel, depth + 1);
            if let Some(v) = &b.value {
                scan_expr_blocks_for_decls(v, locals, decl_inits, fuel, depth + 1);
            }
        }
        Child::Stmts(s) => scan_local_decls(s, locals, decl_inits, fuel, depth + 1),
    });
}

// ============================================================================================
// Step 3: Boxing (`Integer.valueOf(x)`, `x.intValue()`)
// ============================================================================================

/// Context carried down expression traversals.
#[derive(Clone, Copy)]
enum ExprCtx<'a> {
    None,
    Boxing(BoxingSlot),
    SafeRecv(&'a KTy),
}

impl<'a> ExprCtx<'a> {
    const fn safe_recv(self) -> Option<&'a KTy> {
        match self {
            Self::SafeRecv(r) => Some(r),
            _ => None,
        }
    }

    const fn boxing_slot(self) -> BoxingSlot {
        match self {
            Self::Boxing(s) => s,
            _ => BoxingSlot::Preserve,
        }
    }
}

/// What slot surrounds an expression during boxing/unboxing legalisation (`docs/KOTLIN.md` §3.3).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum BoxingSlot {
    /// Position where neither `Box.valueOf(x)` nor `x.primValue()` may be stripped
    /// (receiver of a member access such as `.getClass()`, `==`/`!=`, `is`, reference `as`,
    /// untyped `val`/`var` initialiser, `synchronized`).
    Preserve,
    /// Non-null primitive slot of kind `p` where Kotlin automatically unboxes a box.
    Prim(Prim),
    /// Reference/box/Any slot where `Box.valueOf(x)` may be stripped once `x` has exact
    /// primitive type `box_prim` (never changing runtime box class).
    Ref { expected_box: Option<Prim> },
}

fn strip_redundant_casts_stmts(
    cx: &Cx<'_, '_>,
    stmts: &mut [Stmt],
    env: &mut Env,
    mutated: &mut Vec<LocalId>,
    depth: usize,
) -> (bool, bool) {
    if depth > LEG_DEPTH || cx.exhausted() {
        return (false, true);
    }
    let mut changed = false;
    let mut can_complete = true;
    for s in stmts {
        if cx.exhausted() {
            break;
        }
        let (c, norm) = rewrite_stmt_exprs(
            cx,
            s,
            env,
            mutated,
            depth + 1,
            strip_redundant_casts_expr,
            strip_redundant_casts_stmts,
        );
        if c {
            changed = true;
        }
        if !norm {
            can_complete = false;
        }
    }
    (changed, can_complete)
}

fn strip_redundant_casts_expr(
    cx: &Cx<'_, '_>,
    e: &mut Expr,
    env: &mut Env,
    _ctx: ExprCtx<'_>,
    mutated: &mut Vec<LocalId>,
    depth: usize,
) -> bool {
    if depth > LEG_DEPTH || !cx.step() {
        return false;
    }
    let mut changed = visit_expr_mut(
        cx,
        e,
        env,
        mutated,
        depth + 1,
        strip_redundant_casts_expr,
        strip_redundant_casts_stmts,
    );
    let redundant = if let ExprKind::Cast { ty, e: inner } = &e.kind {
        if ty.is_primitive() || matches!(inner.kind, ExprKind::Lit(Literal::Null)) {
            false
        } else {
            let inner_ty = cx.ty(inner, env);
            if matches!(inner_ty.ty, JType::Null) || inner_ty.prim_kind().is_some() {
                false
            } else {
                match (&inner_ty.ty, ty) {
                    (JType::TypeVar { name: a, .. }, JType::TypeVar { name: b, .. }) => a == b,
                    (JType::Class { .. }, JType::Class { .. }) => {
                        match (
                            jtype_id(cx.program(), &cx.known, &inner_ty.ty, false),
                            jtype_id(cx.program(), &cx.known, ty, false),
                        ) {
                            (Some(src_id), Some(dst_id)) if dst_id != cx.known.object => {
                                src_id == dst_id
                                    || cx.program().is_subtype(src_id, dst_id) == Subtype::Yes
                                    || is_library_subtype(cx, src_id, dst_id)
                            }
                            _ => false,
                        }
                    }
                    _ => false,
                }
            }
        }
    } else {
        false
    };
    if redundant {
        if let ExprKind::Cast { e: inner, .. } =
            std::mem::replace(&mut e.kind, ExprKind::Lit(Literal::Null))
        {
            *e = *inner;
            changed = true;
        }
    }
    changed
}

/// Checks whether `src` is a subtype of `dst` through `--kotlin-lib` metadata supertypes
/// (e.g. `kotlin/properties/ObservableProperty` -> `kotlin/properties/ReadWriteProperty`).
fn is_library_subtype(cx: &Cx<'_, '_>, src: dexrs_model::TypeId, dst: dexrs_model::TypeId) -> bool {
    let Some(planned) = cx
        .scope
        .facts()
        .plan
        .kotlin()
        .and_then(|k| k.as_any().downcast_ref::<crate::plan::KotlinPlanned>())
    else {
        return false;
    };
    let s = cx.program().symbols();
    let dst_desc = s.type_desc(dst);
    // Class-file facts first: the jars' superclasses and superinterfaces, transitively, also
    // through library classes the program never names.
    if planned.program.library().class_file_subtype(src, dst_desc) {
        return true;
    }
    let mut visited = BTreeSet::from([src]);
    let mut stack = vec![src];
    let mut steps = 0usize;
    while let Some(cur) = stack.pop() {
        steps += 1;
        if steps > 32 {
            break;
        }
        if let Some(crate::metadata::KotlinMetadata::Class(kc)) =
            planned.program.library().metadata(cur).map(|m| &m.metadata)
        {
            for st in &kc.supertypes {
                if let crate::km::KmClassifier::Class(name) = &st.classifier {
                    let desc = crate::class_descriptor(name);
                    if desc == dst_desc {
                        return true;
                    }
                    if let Some(tid) = s.lookup_type(&desc) {
                        if visited.insert(tid) {
                            stack.push(tid);
                        }
                    }
                }
            }
        }
    }
    false
}

fn is_kotlin_default_import_pkg(pkg: &str) -> bool {
    matches!(
        pkg,
        "kotlin"
            | "kotlin.collections"
            | "kotlin.ranges"
            | "kotlin.sequences"
            | "kotlin.text"
            | "kotlin.io"
            | "kotlin.annotation"
            | "kotlin.comparisons"
            | "kotlin.jvm"
    )
}

fn type_package_dotted(symbols: &dexrs_model::Symbols, ty: dexrs_model::TypeId) -> String {
    let desc = symbols.type_desc(ty);
    let inner = desc
        .strip_prefix('L')
        .and_then(|s| s.strip_suffix(';'))
        .unwrap_or(desc);
    match inner.rsplit_once('/') {
        Some((pkg, _)) => pkg.replace('/', "."),
        None => String::new(),
    }
}

fn rewrite_kotlin_calls_stmts(
    cx: &Cx<'_, '_>,
    stmts: &mut [Stmt],
    env: &mut Env,
    mutated: &mut Vec<LocalId>,
    depth: usize,
) -> (bool, bool) {
    if depth > LEG_DEPTH || cx.exhausted() {
        return (false, true);
    }
    let mut changed = false;
    let mut can_complete = true;
    for s in stmts {
        if cx.exhausted() {
            break;
        }
        let (c, norm) = rewrite_stmt_exprs(
            cx,
            s,
            env,
            mutated,
            depth + 1,
            rewrite_kotlin_calls_expr,
            rewrite_kotlin_calls_stmts,
        );
        if c {
            changed = true;
        }
        if !norm {
            can_complete = false;
        }
    }
    (changed, can_complete)
}

fn rewrite_kotlin_calls_expr(
    cx: &Cx<'_, '_>,
    e: &mut Expr,
    env: &mut Env,
    _ctx: ExprCtx<'_>,
    mutated: &mut Vec<LocalId>,
    depth: usize,
) -> bool {
    if depth > LEG_DEPTH || !cx.step() {
        return false;
    }
    let mut changed = visit_expr_mut(
        cx,
        e,
        env,
        mutated,
        depth + 1,
        rewrite_kotlin_calls_expr,
        rewrite_kotlin_calls_stmts,
    );
    let Some(planned) = cx
        .scope
        .facts()
        .plan
        .kotlin()
        .and_then(|k| k.as_any().downcast_ref::<crate::plan::KotlinPlanned>())
    else {
        return changed;
    };
    let kp = &planned.program;
    let ku = &planned.units;
    let program = cx.program();
    let s = program.symbols();

    let ExprKind::Call {
        recv: None,
        target: InvokeTarget::Method(m),
        kind: InvokeKind::Static,
        args,
        ..
    } = &mut e.kind
    else {
        return changed;
    };
    let mid = *m;
    let Some(msym) = s.get_method(mid) else {
        return changed;
    };
    let Some(mname) = s.get_string(msym.name) else {
        return changed;
    };

    // 0. Rewrite Kotlin stdlib facade `$default` stub calls (`joinToString$default`,
    //    `startsWith$default`, `contains$default`, `endsWith$default`, `trimMargin$default`,
    //    `split$default`, `indexOf$default`) into receiver `SynthCall`s so no unresolvable
    //    `import kotlin.collections.`joinToString$default`` is emitted.
    if let Some(base_name) = mname.strip_suffix("$default") {
        if rewrite_stdlib_default_call(cx, e, msym.class, base_name) {
            return true;
        }
        return changed;
    }
    if mname.contains('$') {
        return changed;
    }

    // 0b. Rewrite `@JvmName`-mangled Kotlin stdlib facade extensions whose JVM name is not a
    //     valid Kotlin identifier in `kotlin.collections` (e.g. `CollectionsKt.sumOfInt(xs)` ->
    //     `xs.sum()`, `sumOfLong`, `sumOfFloat`, `sumOfDouble`).
    if args.len() == 1
        && matches!(
            mname,
            "sumOfInt" | "sumOfLong" | "sumOfFloat" | "sumOfDouble" | "sumOfByte" | "sumOfShort"
        )
        && s.type_desc(msym.class) == "Lkotlin/collections/CollectionsKt;"
    {
        let recv = args.remove(0);
        e.kind = ExprKind::SynthCall {
            class: cx.scope.class(),
            recv: Some(Box::new(recv)),
            name: "sum".into(),
            type_args: Vec::new(),
            args: Vec::new(),
        };
        return true;
    }

    let kf = kp
        .decl_of_method(mid)
        .and_then(|d| kp.index().function(d))
        .or_else(|| {
            kp.library()
                .method(mid)
                .and_then(|d| kp.library().function(d))
        });

    // 1. Unwrap `vararg` trailing `ArrayLit` (e.g. `listOf(arrayOf("x", "y"))` -> `listOf("x", "y")`),
    //    covering both metadata-indexed vararg functions and stdlib MultiFileClassFacade factories
    //    like `CollectionsKt.listOf` / `MapsKt.mapOf` where `library().method` may be `None`.
    let is_known_stdlib_vararg = matches!(
        mname,
        "listOf"
            | "mutableListOf"
            | "arrayListOf"
            | "setOf"
            | "mutableSetOf"
            | "mapOf"
            | "mutableMapOf"
            | "hashMapOf"
            | "linkedMapOf"
            | "linkedSetOf"
            | "hashSetOf"
            | "sequenceOf"
    );
    let last_is_vararg = kf.is_some_and(|f| {
        f.value_parameters
            .last()
            .is_some_and(|vp| vp.vararg_element_type.is_some())
    });
    let unwrap_vararg = if let Some(f) = kf {
        let expected_total =
            usize::from(f.receiver_parameter_type.is_some()) + f.value_parameters.len();
        last_is_vararg && args.len() == expected_total
    } else {
        is_known_stdlib_vararg
            && args.len() == 1
            && s.get_proto(msym.proto).is_some_and(
                |p| matches!(&*p.params, [only] if s.type_desc(*only).starts_with('[')),
            )
    };
    if unwrap_vararg {
        let should_unwrap = args.last().is_some_and(|last| match &last.kind {
            ExprKind::ArrayLit(elems)
            | ExprKind::NewArray {
                init: Some(elems), ..
            } => elems.len() >= 2 || (elems.len() == 1 && is_known_stdlib_vararg),
            _ => false,
        });
        if should_unwrap {
            if let Some(last) = args.pop() {
                match last.kind {
                    ExprKind::ArrayLit(elems)
                    | ExprKind::NewArray {
                        init: Some(elems), ..
                    } => {
                        args.extend(elems);
                        changed = true;
                    }
                    _ => {}
                }
            }
        }
    }

    let Some(kf) = kf else {
        return changed;
    };
    if !kf.context_parameters.is_empty() {
        return changed;
    }

    // 2. Rewrite static calls to Kotlin facade extension functions into receiver syntax
    //    (`StringsKt.trim(s)` -> `s.trim()`, `TuplesKt.to(a, b)` -> `a.to(b)`).
    if kf.receiver_parameter_type.is_some() && !args.is_empty() && !last_is_vararg {
        let owner_ty = msym.class;
        let is_facade = if let Some(cid) = program.class_id(owner_ty) {
            kp.metadata(cid).is_some_and(|meta| {
                matches!(
                    meta.metadata,
                    crate::metadata::KotlinMetadata::FileFacade(_)
                        | crate::metadata::KotlinMetadata::MultiFileClassPart { .. }
                )
            }) && cx
                .scope
                .facts()
                .plan
                .unit_of(cid)
                .is_some_and(|u| ku.is_kotlin_unit(u))
        } else {
            kp.library().metadata(owner_ty).is_some_and(|meta| {
                matches!(
                    meta.metadata,
                    crate::metadata::KotlinMetadata::FileFacade(_)
                        | crate::metadata::KotlinMetadata::MultiFileClassFacade(_)
                        | crate::metadata::KotlinMetadata::MultiFileClassPart { .. }
                )
            })
        };
        if is_facade {
            let pkg = type_package_dotted(s, owner_ty);
            let cur_pkg = type_package_dotted(s, cx.scope.class());
            if (is_kotlin_default_import_pkg(&pkg) || pkg == cur_pkg) && kf.name == mname {
                // Ensure the receiver is not `null` literal (unless nullable receiver) and
                // arguments fit `KCall`'s `param` indices.
                let mut taken = std::mem::take(args);
                let recv_expr = taken.remove(0);
                let kargs: Vec<KArg> = taken
                    .into_iter()
                    .enumerate()
                    .map(|(i, value)| KArg {
                        name: None,
                        value,
                        param: u32::try_from(i).unwrap_or(u32::MAX),
                    })
                    .collect();
                e.kind = ExprKind::KCall(Box::new(dexrs_ast::KCall {
                    recv: Some(recv_expr),
                    target: mid,
                    kind: InvokeKind::Virtual,
                    args: kargs,
                    suspend: false,
                    composable: false,
                    default: None,
                }));
                changed = true;
            }
        }
    }

    changed
}

/// Rewrites calls to well-known Kotlin stdlib facade `$default` stubs (e.g.
/// `CollectionsKt.joinToString$default`, `StringsKt.startsWith$default`) into receiver
/// `ExprKind::SynthCall`s so kotlinc resolves them cleanly without importing unresolvable
/// `$default` synthetic functions.
fn rewrite_stdlib_default_call(
    cx: &Cx<'_, '_>,
    e: &mut Expr,
    owner_ty: dexrs_model::TypeId,
    base_name: &str,
) -> bool {
    let s = cx.program().symbols();
    let owner_desc = s.type_desc(owner_ty);
    if !owner_desc.starts_with("Lkotlin/") {
        return false;
    }
    let ExprKind::Call { args, .. } = &mut e.kind else {
        return false;
    };
    if args.len() < 3 {
        return false;
    }
    // Last two args must be `(mask: Int, handler: null)`.
    let (Some(ExprKind::Lit(Literal::Int(mask))), Some(ExprKind::Lit(Literal::Null))) = (
        args.get(args.len() - 2).map(|x| &x.kind),
        args.last().map(|x| &x.kind),
    ) else {
        return false;
    };
    let mask = *mask;
    let value_count = args.len() - 3; // excluding receiver, mask, handler

    // Special case: `Iterable.joinToString(separator=", ", prefix="", postfix="", limit=-1, truncated="...", transform=null)`
    if base_name == "joinToString" && value_count == 6 {
        let mut taken = std::mem::take(args);
        taken.truncate(taken.len() - 2);
        let recv = taken.remove(0);
        // Find highest non-omitted parameter index.
        let last_kept = (0..6).rev().find(|&i| (mask & (1 << i)) == 0);
        let mut out_args = Vec::new();
        if let Some(last) = last_kept {
            for (i, arg) in taken.into_iter().enumerate() {
                if i > last {
                    break;
                }
                if (mask & (1 << i)) == 0 {
                    out_args.push(arg);
                } else {
                    let def = match i {
                        0 => Expr::synth(
                            ExprKind::Lit(Literal::Str(dexrs_ast::JString::from(", "))),
                            cx.known.string.map_or(JType::Null, JType::class),
                        ),
                        1 | 2 => Expr::synth(
                            ExprKind::Lit(Literal::Str(dexrs_ast::JString::from(""))),
                            cx.known.string.map_or(JType::Null, JType::class),
                        ),
                        3 => Expr::synth(ExprKind::Lit(Literal::Int(-1)), JType::Prim(Prim::Int)),
                        4 => Expr::synth(
                            ExprKind::Lit(Literal::Str(dexrs_ast::JString::from("..."))),
                            cx.known.string.map_or(JType::Null, JType::class),
                        ),
                        _ => Expr::synth(ExprKind::Lit(Literal::Null), JType::Null),
                    };
                    out_args.push(def);
                }
            }
        }
        e.kind = ExprKind::SynthCall {
            class: cx.scope.class(),
            recv: Some(Box::new(recv)),
            name: base_name.into(),
            type_args: Vec::new(),
            args: out_args,
        };
        return true;
    }

    // General stdlib extension `$default` where the mask omits only a trailing suffix of arguments
    // (`startsWith`, `endsWith`, `contains`, `trimMargin`, `indexOf`, `lastIndexOf`, `split`, etc.).
    let known_ext = matches!(
        base_name,
        "startsWith"
            | "endsWith"
            | "contains"
            | "trimMargin"
            | "indexOf"
            | "lastIndexOf"
            | "split"
            | "replace"
            | "substringBefore"
            | "substringAfter"
    );
    if !known_ext || value_count > 10 {
        return false;
    }
    // Check every bit set in `mask` is in a contiguous suffix `prefix_len..value_count`.
    let mut prefix_len = value_count;
    while prefix_len > 0 && (mask & (1 << (prefix_len - 1))) != 0 {
        prefix_len -= 1;
    }
    let lower_bits = (1i32 << prefix_len) - 1;
    if (mask & lower_bits) != 0 {
        return false;
    }
    // Verify omitted arguments are side-effect-free placeholder literals.
    let Some(omitted) = args.get((1 + prefix_len)..=value_count) else {
        return false;
    };
    for arg in omitted {
        if !matches!(
            arg.kind,
            ExprKind::Lit(Literal::Int(0) | Literal::Bool(false) | Literal::Null)
        ) {
            return false;
        }
    }
    let mut taken = std::mem::take(args);
    taken.truncate(1 + prefix_len);
    let recv = taken.remove(0);
    // For `split(vararg delimiters: String)`, unwrap `ArrayLit` / `NewArray` in arg 0.
    if base_name == "split"
        && taken.len() == 1
        && taken.first().is_some_and(|first| {
            matches!(
                first.kind,
                ExprKind::ArrayLit(_) | ExprKind::NewArray { init: Some(_), .. }
            )
        })
    {
        match taken.remove(0).kind {
            ExprKind::ArrayLit(elems)
            | ExprKind::NewArray {
                init: Some(elems), ..
            } => {
                taken = elems;
            }
            _ => {}
        }
    }
    e.kind = ExprKind::SynthCall {
        class: cx.scope.class(),
        recv: Some(Box::new(recv)),
        name: base_name.into(),
        type_args: Vec::new(),
        args: taken,
    };
    true
}

fn boxing_slot_of(kty: &KTy) -> BoxingSlot {
    if let Some(p) = kty.prim_kind() {
        if kty.is_plain_prim() {
            BoxingSlot::Prim(p)
        } else {
            BoxingSlot::Ref {
                expected_box: Some(p),
            }
        }
    } else {
        BoxingSlot::Ref { expected_box: None }
    }
}

fn rewrite_boxing_stmts(
    cx: &Cx<'_, '_>,
    stmts: &mut [Stmt],
    env: &mut Env,
    mutated: &mut Vec<LocalId>,
    depth: usize,
) -> (bool, bool) {
    if depth > LEG_DEPTH || cx.exhausted() {
        return (false, true);
    }
    let mut changed = false;
    let mut can_complete = true;
    for s in stmts {
        if cx.exhausted() {
            break;
        }
        let (c, norm) = rewrite_boxing_stmt(cx, s, env, mutated, depth + 1);
        if c {
            changed = true;
        }
        if !norm {
            can_complete = false;
        }
    }
    (changed, can_complete)
}

fn rewrite_boxing_stmt(
    cx: &Cx<'_, '_>,
    s: &mut Stmt,
    env: &mut Env,
    mutated: &mut Vec<LocalId>,
    depth: usize,
) -> (bool, bool) {
    if depth > LEG_DEPTH || !cx.step() {
        return (false, true);
    }
    match s {
        Stmt::Return(Some(e)) => {
            let slot = cx
                .return_type()
                .map_or(BoxingSlot::Preserve, |r| boxing_slot_of(&r));
            let c = rewrite_boxing_expr(cx, e, env, ExprCtx::Boxing(slot), mutated, depth + 1);
            (c, false)
        }
        Stmt::Declare {
            local,
            init: Some(init),
        } => {
            let slot = match cx.locals.get(local.index()) {
                Some(d) if d.ty.is_primitive() => boxing_slot_of(&cx.local_type(*local)),
                Some(d) if d.kotlin.as_ref().is_some_and(|kl| kl.explicit_type) => {
                    boxing_slot_of(&cx.local_type(*local))
                }
                _ => BoxingSlot::Preserve,
            };
            let c = rewrite_boxing_expr(cx, init, env, ExprCtx::Boxing(slot), mutated, depth + 1);
            declare_in_cx(cx, *local, init, env);
            (c, true)
        }
        Stmt::Expr(e) => {
            if let ExprKind::Assign { target, op, value } = &mut e.kind {
                let mut c = rewrite_boxing_expr(
                    cx,
                    target,
                    env,
                    ExprCtx::Boxing(BoxingSlot::Preserve),
                    mutated,
                    depth + 1,
                );
                let val_slot = if op.is_none() {
                    let slot_ty = match target.kind {
                        ExprKind::Local(l) => cx.local_type(l),
                        _ => cx.ty(target, env),
                    };
                    boxing_slot_of(&slot_ty)
                } else {
                    BoxingSlot::Preserve
                };
                if rewrite_boxing_expr(
                    cx,
                    value,
                    env,
                    ExprCtx::Boxing(val_slot),
                    mutated,
                    depth + 1,
                ) {
                    c = true;
                }
                if let ExprKind::Local(l) = target.kind {
                    mutated.push(l);
                    env.kill(l, cx);
                }
                (c, true)
            } else {
                let c = rewrite_boxing_expr(
                    cx,
                    e,
                    env,
                    ExprCtx::Boxing(BoxingSlot::Preserve),
                    mutated,
                    depth + 1,
                );
                (c, !expr_diverges(e, cx))
            }
        }
        Stmt::CtorCall {
            outer, ctor, args, ..
        } => {
            let mut c = false;
            if let Some(o) = outer {
                if rewrite_boxing_expr(
                    cx,
                    o,
                    env,
                    ExprCtx::Boxing(BoxingSlot::Preserve),
                    mutated,
                    depth + 1,
                ) {
                    c = true;
                }
            }
            let params = ctor.and_then(|m| cx.params_of(m, InvokeKind::Direct));
            let n = args.len();
            for (i, a) in args.iter_mut().enumerate() {
                let slot = params
                    .as_ref()
                    .filter(|ps| ps.len() == n)
                    .and_then(|ps| ps.get(i))
                    .map_or(BoxingSlot::Preserve, boxing_slot_of);
                if rewrite_boxing_expr(cx, a, env, ExprCtx::Boxing(slot), mutated, depth + 1) {
                    c = true;
                }
            }
            (c, true)
        }
        Stmt::Labeled { label, stmt } => {
            let (c, norm) = rewrite_boxing_stmt(cx, stmt, env, mutated, depth + 1);
            (c, norm || stmt_contains_break_to(stmt, *label, cx))
        }
        _ => rewrite_stmt_exprs(
            cx,
            s,
            env,
            mutated,
            depth,
            rewrite_boxing_expr,
            rewrite_boxing_stmts,
        ),
    }
}

fn rewrite_boxing_expr(
    cx: &Cx<'_, '_>,
    e: &mut Expr,
    env: &mut Env,
    ctx: ExprCtx<'_>,
    mutated: &mut Vec<LocalId>,
    depth: usize,
) -> bool {
    if depth > LEG_DEPTH || !cx.step() {
        return false;
    }
    let slot = ctx.boxing_slot();
    let mut changed = false;

    // Visit children with exact slot information where known.
    match &mut e.kind {
        ExprKind::Call {
            recv,
            target: InvokeTarget::Method(m),
            kind,
            args,
            ..
        } => {
            if let Some(r) = recv {
                if rewrite_boxing_expr(
                    cx,
                    r,
                    env,
                    ExprCtx::Boxing(BoxingSlot::Preserve),
                    mutated,
                    depth + 1,
                ) {
                    changed = true;
                }
            }
            let params = cx.params_of(*m, *kind);
            let n = args.len();
            for (i, a) in args.iter_mut().enumerate() {
                let a_slot = params
                    .as_ref()
                    .filter(|ps| ps.len() == n)
                    .and_then(|ps| ps.get(i))
                    .map_or(BoxingSlot::Preserve, boxing_slot_of);
                if rewrite_boxing_expr(cx, a, env, ExprCtx::Boxing(a_slot), mutated, depth + 1) {
                    changed = true;
                }
            }
        }
        ExprKind::KCall(kc) => {
            if let Some(r) = &mut kc.recv {
                if rewrite_boxing_expr(
                    cx,
                    r,
                    env,
                    ExprCtx::Boxing(BoxingSlot::Preserve),
                    mutated,
                    depth + 1,
                ) {
                    changed = true;
                }
            }
            let params = cx.kcall_params_of(kc.target, kc.kind);
            for a in &mut kc.args {
                let a_slot = params
                    .as_ref()
                    .and_then(|ps| ps.get(a.param as usize))
                    .map_or(BoxingSlot::Preserve, boxing_slot_of);
                if rewrite_boxing_expr(
                    cx,
                    &mut a.value,
                    env,
                    ExprCtx::Boxing(a_slot),
                    mutated,
                    depth + 1,
                ) {
                    changed = true;
                }
            }
        }
        ExprKind::New {
            outer, ctor, args, ..
        } => {
            if let Some(o) = outer {
                if rewrite_boxing_expr(
                    cx,
                    o,
                    env,
                    ExprCtx::Boxing(BoxingSlot::Preserve),
                    mutated,
                    depth + 1,
                ) {
                    changed = true;
                }
            }
            let params = ctor.and_then(|m| cx.params_of(m, InvokeKind::Direct));
            let n = args.len();
            for (i, a) in args.iter_mut().enumerate() {
                let a_slot = params
                    .as_ref()
                    .filter(|ps| ps.len() == n)
                    .and_then(|ps| ps.get(i))
                    .map_or(BoxingSlot::Preserve, boxing_slot_of);
                if rewrite_boxing_expr(cx, a, env, ExprCtx::Boxing(a_slot), mutated, depth + 1) {
                    changed = true;
                }
            }
        }
        ExprKind::ExternCall {
            recv,
            descriptor,
            args,
            ..
        } => {
            if let Some(r) = recv {
                if rewrite_boxing_expr(
                    cx,
                    r,
                    env,
                    ExprCtx::Boxing(BoxingSlot::Preserve),
                    mutated,
                    depth + 1,
                ) {
                    changed = true;
                }
            }
            let descs = parse_param_descs(descriptor);
            let n = args.len();
            for (i, a) in args.iter_mut().enumerate() {
                let a_slot = descs
                    .as_ref()
                    .filter(|ds| ds.len() == n)
                    .and_then(|ds| ds.get(i))
                    .and_then(|d| parse_desc_jtype(cx.program(), d))
                    .map_or(BoxingSlot::Preserve, |j| {
                        boxing_slot_of(&of_jtype(&cx.known, &j, Null::Platform))
                    });
                if rewrite_boxing_expr(cx, a, env, ExprCtx::Boxing(a_slot), mutated, depth + 1) {
                    changed = true;
                }
            }
        }
        ExprKind::ArrayIndex { arr, idx } => {
            if rewrite_boxing_expr(
                cx,
                arr,
                env,
                ExprCtx::Boxing(BoxingSlot::Preserve),
                mutated,
                depth + 1,
            ) {
                changed = true;
            }
            if rewrite_boxing_expr(
                cx,
                idx,
                env,
                ExprCtx::Boxing(BoxingSlot::Prim(Prim::Int)),
                mutated,
                depth + 1,
            ) {
                changed = true;
            }
        }
        ExprKind::NewArray { ty, dims, init } => {
            for d in dims {
                if rewrite_boxing_expr(
                    cx,
                    d,
                    env,
                    ExprCtx::Boxing(BoxingSlot::Prim(Prim::Int)),
                    mutated,
                    depth + 1,
                ) {
                    changed = true;
                }
            }
            if let Some(elems) = init {
                let el_slot = match ty {
                    JType::Array(c) => boxing_slot_of(&of_jtype(&cx.known, c, Null::Platform)),
                    _ => BoxingSlot::Preserve,
                };
                for x in elems {
                    if rewrite_boxing_expr(cx, x, env, ExprCtx::Boxing(el_slot), mutated, depth + 1)
                    {
                        changed = true;
                    }
                }
            }
        }
        ExprKind::ArrayLit(elems) => {
            let el_slot = match &e.ty {
                JType::Array(c) => boxing_slot_of(&of_jtype(&cx.known, c, Null::Platform)),
                _ => BoxingSlot::Preserve,
            };
            for x in elems {
                if rewrite_boxing_expr(cx, x, env, ExprCtx::Boxing(el_slot), mutated, depth + 1) {
                    changed = true;
                }
            }
        }
        ExprKind::Cond { c, t, e: f } => {
            if rewrite_boxing_expr(
                cx,
                c,
                env,
                ExprCtx::Boxing(BoxingSlot::Prim(Prim::Boolean)),
                mutated,
                depth + 1,
            ) {
                changed = true;
            }
            let (yes, no) = facts_of(c, cx);
            let mut te = env.with(&yes, cx);
            if rewrite_boxing_expr(cx, t, &mut te, ExprCtx::Boxing(slot), mutated, depth + 1) {
                changed = true;
            }
            let mut fe_env = env.with(&no, cx);
            if rewrite_boxing_expr(
                cx,
                f,
                &mut fe_env,
                ExprCtx::Boxing(slot),
                mutated,
                depth + 1,
            ) {
                changed = true;
            }
        }
        ExprKind::IfExpr { cond, then, else_ } => {
            if rewrite_boxing_expr(
                cx,
                cond,
                env,
                ExprCtx::Boxing(BoxingSlot::Prim(Prim::Boolean)),
                mutated,
                depth + 1,
            ) {
                changed = true;
            }
            let (yes, no) = facts_of(cond, cx);
            let mut te = env.with(&yes, cx);
            if rewrite_boxing_kblock(cx, then, &mut te, slot, mutated, depth + 1) {
                changed = true;
            }
            let mut ee = env.with(&no, cx);
            if rewrite_boxing_kblock(cx, else_, &mut ee, slot, mutated, depth + 1) {
                changed = true;
            }
        }
        ExprKind::Run(b) => {
            if rewrite_boxing_kblock(cx, b, env, slot, mutated, depth + 1) {
                changed = true;
            }
        }
        _ => {
            if visit_expr_mut(
                cx,
                e,
                env,
                mutated,
                depth + 1,
                rewrite_boxing_expr,
                rewrite_boxing_stmts,
            ) {
                changed = true;
            }
        }
    }

    let ExprKind::Call {
        recv,
        target: InvokeTarget::Method(m),
        kind,
        args,
        ..
    } = &mut e.kind
    else {
        return changed;
    };
    let program = cx.program();
    let s = program.symbols();
    let Some(sym) = s.get_method(*m) else {
        return changed;
    };
    let Some(box_prim) = cx.known.unboxed(sym.class) else {
        return changed;
    };
    let Some(mname) = s.get_string(sym.name) else {
        return changed;
    };

    // `Box.valueOf(x)`: only strip when not in a `Preserve` position (never as receiver of
    // `.getClass()`, never in `==`/`!=`, never in untyped `val`), and preserve the exact box
    // class by converting `x` to `box_prim` when its Kotlin type differs (e.g. `byte` in
    // `Integer.valueOf(b)` -> `b.toInt()`).
    if slot != BoxingSlot::Preserve
        && *kind == InvokeKind::Static
        && mname == "valueOf"
        && args.len() == 1
    {
        let proto = s.get_proto(sym.proto);
        let arg_is_same_prim = proto.is_some_and(|p| {
            p.params.len() == 1 && p.params.first().and_then(|t| s.prim(*t)) == Some(box_prim)
        });
        if arg_is_same_prim {
            let arg_ty = args.first().map(|a| cx.ty(a, env));
            if let Some(at) = arg_ty {
                if at.null.dereferenceable() {
                    if let Some(ap) = at.prim_kind() {
                        let same_kind = ap == box_prim;
                        let lit_mismatch = at.lit.is_some()
                            && box_prim != Prim::Int
                            && slot != BoxingSlot::Prim(box_prim)
                            && slot
                                != (BoxingSlot::Ref {
                                    expected_box: Some(box_prim),
                                });
                        if same_kind && !lit_mismatch {
                            if let Some(arg) = args.pop() {
                                *e = arg;
                                cx.clear_memo();
                                return true;
                            }
                        } else if ap != Prim::Boolean && box_prim != Prim::Boolean {
                            if let Some(arg) = args.pop() {
                                *e = prim_cast(arg, box_prim);
                                cx.clear_memo();
                                return true;
                            }
                        }
                    }
                }
            }
        }
    }

    // `x.primValue()` on the matching box:
    // - Only strip in a non-null `BoxingSlot::Prim(box_prim)` slot where Kotlin performs
    //   unboxing (preserving unboxing NPE semantics), and NEVER mutate `inner.ty` from a
    //   reference class to `JType::Prim`.
    // - Outside a non-null primitive slot (e.g. `Object` return or `==`), keep the call so
    //   unboxing NPEs are preserved; if the receiver is `Null::Nullable`, add `!!` on `recv`.
    if *kind != InvokeKind::Static && args.is_empty() && mname == unbox_method_name(box_prim) {
        if let Some(r) = recv.as_deref() {
            let rt = cx.ty(r, env);
            if rt.prim_kind() == Some(box_prim) {
                if slot == BoxingSlot::Prim(box_prim) {
                    if let Some(inner) = recv.take() {
                        if rt.null == Null::Nullable {
                            *e = Expr {
                                kind: ExprKind::NotNull(inner),
                                ty: JType::Prim(box_prim),
                                prov: e.prov,
                            };
                        } else {
                            *e = *inner;
                        }
                        cx.clear_memo();
                        return true;
                    }
                } else if rt.null == Null::Nullable {
                    if let Some(r_mut) = recv.as_deref_mut() {
                        wrap_not_null(cx, r_mut);
                        return true;
                    }
                }
            }
        }
    }

    changed
}

fn rewrite_boxing_kblock(
    cx: &Cx<'_, '_>,
    b: &mut KBlock,
    env: &mut Env,
    slot: BoxingSlot,
    mutated: &mut Vec<LocalId>,
    depth: usize,
) -> bool {
    let (mut changed, _) = rewrite_boxing_stmts(cx, &mut b.stmts, env, mutated, depth);
    if let Some(v) = &mut b.value {
        if rewrite_boxing_expr(cx, v, env, ExprCtx::Boxing(slot), mutated, depth) {
            changed = true;
        }
    }
    changed
}

const fn unbox_method_name(p: Prim) -> &'static str {
    match p {
        Prim::Boolean => "booleanValue",
        Prim::Byte => "byteValue",
        Prim::Char => "charValue",
        Prim::Short => "shortValue",
        Prim::Int => "intValue",
        Prim::Long => "longValue",
        Prim::Float => "floatValue",
        Prim::Double => "doubleValue",
        Prim::Void => "",
    }
}

// ============================================================================================
// Step 4: Conversions (compound assign expansion, operators, slots)
// ============================================================================================

fn prim_cast(e: Expr, p: Prim) -> Expr {
    let prov = e.prov;
    Expr {
        kind: ExprKind::Cast {
            ty: JType::Prim(p),
            e: Box::new(e),
        },
        ty: JType::Prim(p),
        prov,
    }
}

fn wrap_prim_cast(cx: &Cx<'_, '_>, e: &mut Expr, p: Prim) {
    let inner = std::mem::replace(
        e,
        Expr {
            kind: ExprKind::Lit(Literal::Null),
            ty: JType::Null,
            prov: None,
        },
    );
    *e = prim_cast(inner, p);
    cx.clear_memo();
}

fn convert_for_slot(
    cx: &Cx<'_, '_>,
    e: &mut Expr,
    slot: &KTy,
    env: &Env,
    allow_lit_adapt: bool,
) -> bool {
    let Some(target_p) = slot.prim_kind() else {
        return false;
    };
    let found = cx.ty(e, env);
    let Some(found_p) = found.prim_kind() else {
        return false;
    };
    if found_p == target_p {
        return false;
    }
    if allow_lit_adapt {
        if let Some(v) = found.lit {
            if found_p == Prim::Int && literal_fits(v, target_p) {
                return false;
            }
        }
    }
    if found_p == Prim::Boolean || target_p == Prim::Boolean {
        return false;
    }
    if e.ty == JType::Prim(target_p) {
        e.ty = JType::Prim(found_p);
    }
    wrap_prim_cast(cx, e, target_p);
    true
}

fn rewrite_conversions_stmts(
    cx: &Cx<'_, '_>,
    stmts: &mut [Stmt],
    env: &mut Env,
    mutated: &mut Vec<LocalId>,
    depth: usize,
) -> (bool, bool) {
    if depth > LEG_DEPTH || cx.exhausted() {
        return (false, true);
    }
    let mut changed = false;
    let mut can_complete = true;
    for s in stmts {
        if cx.exhausted() {
            break;
        }
        let (c, norm) = rewrite_conversions_stmt(cx, s, env, mutated, depth + 1);
        if c {
            changed = true;
        }
        if !norm {
            can_complete = false;
        }
    }
    (changed, can_complete)
}

fn rewrite_conversions_stmt(
    cx: &Cx<'_, '_>,
    s: &mut Stmt,
    env: &mut Env,
    mutated: &mut Vec<LocalId>,
    depth: usize,
) -> (bool, bool) {
    if depth > LEG_DEPTH || !cx.step() {
        return (false, true);
    }
    let mut changed = false;
    // Unwrap labels so labeled assignments / returns / `for` loops get statement-level
    // compound-assignment expansion and slot conversion too.
    if let Stmt::Labeled { label, stmt } = s {
        let (c, norm) = rewrite_conversions_stmt(cx, stmt, env, mutated, depth + 1);
        return (c, norm || stmt_contains_break_to(stmt, *label, cx));
    }
    // First expand compound assignments Kotlin cannot write on locals (`b += 1`, `i += 1L`,
    // `x &= 1`, etc.), both in top-level statements and in `Stmt::For::update`.
    match s {
        Stmt::Expr(e) => {
            if expand_compound_assign(cx, e, env) {
                changed = true;
            }
        }
        Stmt::For { update, .. } => {
            for u in update.iter_mut() {
                if expand_compound_assign(cx, u, env) {
                    changed = true;
                }
            }
        }
        _ => {}
    }
    // Recurse into sub-expressions and child statements.
    let (sub_changed, norm) = rewrite_stmt_exprs(
        cx,
        s,
        env,
        mutated,
        depth,
        rewrite_conversions_expr,
        rewrite_conversions_stmts,
    );
    if sub_changed {
        changed = true;
    }
    // Apply slot conversions at statement boundaries (Declare, Assign, Return, For::update).
    match s {
        Stmt::Declare {
            local,
            init: Some(init),
        } => {
            let allow_lit_adapt = cx
                .locals
                .get(local.index())
                .and_then(|d| d.kotlin.as_ref())
                .is_some_and(|kl| kl.explicit_type);
            let slot = cx.local_type(*local);
            if convert_for_slot(cx, init, &slot, env, allow_lit_adapt) {
                changed = true;
                // Refresh declared type for inferred locals after conversion.
                declare_in_cx(cx, *local, init, env);
            }
        }
        Stmt::Return(Some(val)) => {
            if let Some(ret) = cx.return_type() {
                if convert_for_slot(cx, val, &ret, env, true) {
                    changed = true;
                }
            }
        }
        Stmt::Expr(e) => {
            if let ExprKind::Assign {
                target,
                op: None,
                value,
            } = &mut e.kind
            {
                let slot = match target.kind {
                    ExprKind::Local(l) => cx.local_type(l),
                    _ => cx.ty(target, env),
                };
                if convert_for_slot(cx, value, &slot, env, true) {
                    changed = true;
                }
            }
        }
        Stmt::For { update, .. } => {
            for u in update.iter_mut() {
                if let ExprKind::Assign {
                    target,
                    op: None,
                    value,
                } = &mut u.kind
                {
                    let slot = match target.kind {
                        ExprKind::Local(l) => cx.local_type(l),
                        _ => cx.ty(target, env),
                    };
                    if convert_for_slot(cx, value, &slot, env, true) {
                        changed = true;
                    }
                }
            }
        }
        _ => {}
    }
    (changed, norm)
}

fn expand_compound_assign(cx: &Cx<'_, '_>, e: &mut Expr, env: &Env) -> bool {
    let ExprKind::Assign {
        target,
        op: Some(bin_op),
        value,
    } = &e.kind
    else {
        return false;
    };
    let ExprKind::Local(l) = target.kind else {
        return false;
    };
    let slot = cx.local_type(l);
    let Some(sp) = slot.prim_kind() else {
        return false;
    };
    let vt = cx.ty(value, env);
    let is_arith = matches!(
        bin_op,
        JBinOp::Add | JBinOp::Sub | JBinOp::Mul | JBinOp::Div | JBinOp::Rem
    );
    let res_prim = if !is_arith {
        if bin_op.is_shift() {
            promoted(sp, Prim::Int)
        } else if sp == Prim::Boolean {
            Prim::Boolean
        } else if sp == Prim::Long || vt.prim_kind() == Some(Prim::Long) {
            Prim::Long
        } else {
            Prim::Int
        }
    } else if let Some(vp) = vt.prim_kind() {
        let res = match (bin_op, sp, vp) {
            (JBinOp::Add | JBinOp::Sub, Prim::Char, Prim::Int) => Prim::Char,
            (_, a, b) if is_number(a) && is_number(b) => promoted(a, b),
            _ => Prim::Int,
        };
        if res == sp {
            return false;
        }
        res
    } else {
        return false;
    };
    let prov = e.prov;
    let op = *bin_op;
    let lhs_clone = (**target).clone();
    let ExprKind::Assign {
        op: ref mut op_slot,
        value: ref mut val_slot,
        ..
    } = e.kind
    else {
        return false;
    };
    *op_slot = None;
    let old_val = std::mem::replace(
        val_slot,
        Box::new(Expr {
            kind: ExprKind::Lit(Literal::Null),
            ty: JType::Null,
            prov: None,
        }),
    );
    let bin = Expr {
        kind: ExprKind::Binary {
            op,
            l: Box::new(lhs_clone),
            r: old_val,
        },
        ty: JType::Prim(res_prim),
        prov,
    };
    **val_slot = if res_prim == sp {
        bin
    } else {
        prim_cast(bin, sp)
    };
    cx.clear_memo();
    true
}

fn rewrite_conversions_expr(
    cx: &Cx<'_, '_>,
    e: &mut Expr,
    env: &mut Env,
    _ctx: ExprCtx<'_>,
    mutated: &mut Vec<LocalId>,
    depth: usize,
) -> bool {
    if depth > LEG_DEPTH || !cx.step() {
        return false;
    }
    let mut changed = visit_expr_mut(
        cx,
        e,
        env,
        mutated,
        depth + 1,
        rewrite_conversions_expr,
        rewrite_conversions_stmts,
    );

    let e_ty_is_char = e.ty == JType::Prim(Prim::Char);
    match &mut e.kind {
        ExprKind::Unary { op, e: x } => {
            let xt = cx.ty(x, env);
            match (op, xt.prim_kind()) {
                (JUnOp::Neg | JUnOp::Plus, Some(Prim::Char))
                | (JUnOp::BitNot, Some(Prim::Byte | Prim::Short | Prim::Char)) => {
                    wrap_prim_cast(cx, x, Prim::Int);
                    changed = true;
                }
                _ => {}
            }
        }
        ExprKind::Binary { op, l, r } => {
            let lt = cx.ty(l, env);
            let rt = cx.ty(r, env);
            match op {
                JBinOp::Add if !cx.known.is_string(&lt.ty) && cx.known.is_string(&rt.ty) => {
                    // `1 + "a"` -> `"$1$a"`
                    let prov = e.prov;
                    let ty = e.ty.clone();
                    let dummy = Expr {
                        kind: ExprKind::Lit(Literal::Null),
                        ty: JType::Null,
                        prov: None,
                    };
                    let l_owned = std::mem::replace(&mut **l, dummy.clone());
                    let r_owned = std::mem::replace(&mut **r, dummy);
                    *e = Expr {
                        kind: ExprKind::StringTemplate(vec![
                            TemplatePart::Expr(l_owned),
                            TemplatePart::Expr(r_owned),
                        ]),
                        ty,
                        prov,
                    };
                    cx.clear_memo();
                    return true;
                }
                JBinOp::Add | JBinOp::Sub | JBinOp::Mul | JBinOp::Div | JBinOp::Rem => {
                    if let (Some(p), Some(q)) = (lt.prim_kind(), rt.prim_kind()) {
                        // Only treat `Char + Int` / `Char - Int` as native Kotlin `Char`
                        // arithmetic when the expression's own type is `Char`; in Java/DEX,
                        // `c + 1` has `Int` type (32-bit) and needs `c.code + 1`.
                        let native_char = (matches!(
                            (*op, p, q),
                            (JBinOp::Add | JBinOp::Sub, Prim::Char, Prim::Int)
                        ) && e_ty_is_char)
                            || matches!((*op, p, q), (JBinOp::Sub, Prim::Char, Prim::Char));
                        if !native_char {
                            if p == Prim::Char {
                                wrap_prim_cast(cx, l, Prim::Int);
                                changed = true;
                            }
                            if q == Prim::Char {
                                wrap_prim_cast(cx, r, Prim::Int);
                                changed = true;
                            }
                        }
                    }
                }
                JBinOp::Lt | JBinOp::Le | JBinOp::Gt | JBinOp::Ge => {
                    if let (Some(p), Some(q)) = (lt.prim_kind(), rt.prim_kind()) {
                        if p != q {
                            if p == Prim::Char {
                                wrap_prim_cast(cx, l, Prim::Int);
                                changed = true;
                            }
                            if q == Prim::Char {
                                wrap_prim_cast(cx, r, Prim::Int);
                                changed = true;
                            }
                        }
                    }
                }
                JBinOp::And | JBinOp::Or | JBinOp::Xor => {
                    if let (Some(p), Some(q)) = (lt.prim_kind(), rt.prim_kind()) {
                        if !(p == Prim::Boolean && q == Prim::Boolean) {
                            let target = if p == Prim::Long || q == Prim::Long {
                                Prim::Long
                            } else {
                                Prim::Int
                            };
                            if p != target && p != Prim::Boolean {
                                wrap_prim_cast(cx, l, target);
                                changed = true;
                            }
                            if q != target && q != Prim::Boolean {
                                wrap_prim_cast(cx, r, target);
                                changed = true;
                            }
                        }
                    }
                }
                JBinOp::Shl | JBinOp::Shr | JBinOp::Ushr => {
                    if let Some(p) = lt.prim_kind() {
                        if matches!(p, Prim::Byte | Prim::Short | Prim::Char) {
                            wrap_prim_cast(cx, l, Prim::Int);
                            changed = true;
                        }
                    }
                    if let Some(q) = rt.prim_kind() {
                        if q != Prim::Int && q != Prim::Boolean {
                            wrap_prim_cast(cx, r, Prim::Int);
                            changed = true;
                        }
                    }
                }
                JBinOp::Eq | JBinOp::Ne if l.ty.is_primitive() || r.ty.is_primitive() => {
                    if let (Some(p), Some(q)) = (lt.prim_kind(), rt.prim_kind()) {
                        if p != q && p != Prim::Boolean && q != Prim::Boolean {
                            let target = promoted(p, q);
                            if p != target {
                                if !lt.is_plain_prim() {
                                    wrap_not_null_prim(cx, l, p);
                                }
                                wrap_prim_cast(cx, l, target);
                                changed = true;
                            }
                            if q != target {
                                if !rt.is_plain_prim() {
                                    wrap_not_null_prim(cx, r, q);
                                }
                                wrap_prim_cast(cx, r, target);
                                changed = true;
                            }
                        }
                    }
                }
                _ => {}
            }
        }
        ExprKind::ArrayIndex { idx, .. } => {
            if convert_for_slot(cx, idx, &KTy::prim(Prim::Int), env, true) {
                changed = true;
            }
        }
        ExprKind::NewArray { ty, dims, init } => {
            for d in dims {
                if convert_for_slot(cx, d, &KTy::prim(Prim::Int), env, true) {
                    changed = true;
                }
            }
            if let (JType::Array(c), Some(elems)) = (ty, init) {
                let slot = of_jtype(&cx.known, c, Null::Platform);
                for el in elems {
                    if convert_for_slot(cx, el, &slot, env, true) {
                        changed = true;
                    }
                }
            }
        }
        ExprKind::ArrayLit(elems) => {
            if let JType::Array(c) = &e.ty {
                let slot = of_jtype(&cx.known, c, Null::Platform);
                for el in elems {
                    if convert_for_slot(cx, el, &slot, env, true) {
                        changed = true;
                    }
                }
            }
        }
        ExprKind::Call {
            target: InvokeTarget::Method(m),
            kind,
            args,
            ..
        } => {
            if let Some(params) = cx.params_of(*m, *kind) {
                if params.len() == args.len() {
                    for (a, slot) in args.iter_mut().zip(&params) {
                        if convert_for_slot(cx, a, slot, env, true) {
                            changed = true;
                        }
                    }
                }
            }
        }
        ExprKind::KCall(kc) => {
            if let Some(params) = cx.kcall_params_of(kc.target, kc.kind) {
                for a in &mut kc.args {
                    if let Some(slot) = params.get(a.param as usize) {
                        if convert_for_slot(cx, &mut a.value, slot, env, true) {
                            changed = true;
                        }
                    }
                }
            }
        }
        ExprKind::ExternCall {
            descriptor, args, ..
        } => {
            if let Some(descs) = parse_param_descs(descriptor) {
                if descs.len() == args.len() {
                    for (a, d) in args.iter_mut().zip(descs) {
                        if let Some(jty) = parse_desc_jtype(cx.program(), d) {
                            let slot = of_jtype(&cx.known, &jty, Null::Platform);
                            if convert_for_slot(cx, a, &slot, env, true) {
                                changed = true;
                            }
                        }
                    }
                }
            }
        }
        ExprKind::New {
            ctor: Some(m),
            args,
            ..
        } => {
            if let Some(params) = cx.params_of(*m, InvokeKind::Direct) {
                if params.len() == args.len() {
                    for (a, slot) in args.iter_mut().zip(&params) {
                        if convert_for_slot(cx, a, slot, env, true) {
                            changed = true;
                        }
                    }
                }
            }
        }
        ExprKind::Range {
            from,
            to,
            step: Some(st),
            ..
        } => {
            let ft = cx.ty(from, env);
            let tt = cx.ty(to, env);
            if (ft.prim_kind() == Some(Prim::Long) || tt.prim_kind() == Some(Prim::Long))
                && convert_for_slot(cx, st, &KTy::prim(Prim::Long), env, true)
            {
                changed = true;
            }
        }
        _ => {}
    }

    changed
}

// ============================================================================================
// Step 5: Equality (`!!` on boxed operand of primitive `==`)
// ============================================================================================

fn rewrite_equality_stmts(
    cx: &Cx<'_, '_>,
    stmts: &mut [Stmt],
    env: &mut Env,
    mutated: &mut Vec<LocalId>,
    depth: usize,
) -> (bool, bool) {
    if depth > LEG_DEPTH || cx.exhausted() {
        return (false, true);
    }
    let mut changed = false;
    let mut can_complete = true;
    for s in stmts {
        if cx.exhausted() {
            break;
        }
        let (c, norm) = rewrite_stmt_exprs(
            cx,
            s,
            env,
            mutated,
            depth + 1,
            rewrite_equality_expr,
            rewrite_equality_stmts,
        );
        if c {
            changed = true;
        }
        if !norm {
            can_complete = false;
        }
    }
    (changed, can_complete)
}

fn rewrite_equality_expr(
    cx: &Cx<'_, '_>,
    e: &mut Expr,
    env: &mut Env,
    _ctx: ExprCtx<'_>,
    mutated: &mut Vec<LocalId>,
    depth: usize,
) -> bool {
    if depth > LEG_DEPTH || !cx.step() {
        return false;
    }
    let mut changed = visit_expr_mut(
        cx,
        e,
        env,
        mutated,
        depth + 1,
        rewrite_equality_expr,
        rewrite_equality_stmts,
    );
    if let ExprKind::Binary {
        op: JBinOp::Eq | JBinOp::Ne,
        l,
        r,
    } = &mut e.kind
    {
        if l.ty.is_primitive() || r.ty.is_primitive() {
            let lt = cx.ty(l, env);
            let rt = cx.ty(r, env);
            if let (Some(p), Some(q)) = (lt.prim_kind(), rt.prim_kind()) {
                if p == q && (lt.is_plain_prim() != rt.is_plain_prim()) {
                    if !lt.is_plain_prim() {
                        wrap_not_null_prim(cx, l, p);
                        changed = true;
                    }
                    if !rt.is_plain_prim() {
                        wrap_not_null_prim(cx, r, q);
                        changed = true;
                    }
                }
            }
        }
    }
    changed
}

fn wrap_not_null(cx: &Cx<'_, '_>, e: &mut Expr) {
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
    cx.clear_memo();
}

/// Wraps `e` in `NotNull` with wrapper type `JType::Prim(p)` (leaving `inner.ty` untouched)
/// so the Kotlin printer emits `==`/`!=` rather than `===`/`!==` for primitive equality.
fn wrap_not_null_prim(cx: &Cx<'_, '_>, e: &mut Expr, p: Prim) {
    if matches!(e.kind, ExprKind::NotNull(_)) {
        if e.ty != JType::Prim(p) {
            e.ty = JType::Prim(p);
            cx.clear_memo();
        }
        return;
    }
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
        ty: JType::Prim(p),
        prov,
    };
    cx.clear_memo();
}

// ============================================================================================
// Step 6: `!!` at dereferences of platform-valued `T?` locals and `as T?` casts
// ============================================================================================

fn needs_deref_not_null(cx: &Cx<'_, '_>, e: &Expr, env: &Env) -> bool {
    let k = cx.ty(e, env);
    if k.null.dereferenceable() {
        return false;
    }
    match &e.kind {
        ExprKind::Local(l) => cx.is_platform_printed_nullable(*l),
        ExprKind::Cast { ty, e: inner } => !ty.is_primitive() && !cast_prints_non_null(inner),
        _ => false,
    }
}

fn maybe_not_null(cx: &Cx<'_, '_>, e: &mut Expr, env: &Env) -> bool {
    if needs_deref_not_null(cx, e, env) {
        wrap_not_null(cx, e);
        true
    } else {
        false
    }
}

fn rewrite_deref_not_null_stmts(
    cx: &Cx<'_, '_>,
    stmts: &mut [Stmt],
    env: &mut Env,
    mutated: &mut Vec<LocalId>,
    depth: usize,
) -> (bool, bool) {
    if depth > LEG_DEPTH || cx.exhausted() {
        return (false, true);
    }
    let mut changed = false;
    let mut can_complete = true;
    for s in stmts {
        if cx.exhausted() {
            break;
        }
        let (c, norm) = rewrite_stmt_exprs(
            cx,
            s,
            env,
            mutated,
            depth + 1,
            rewrite_deref_not_null_expr,
            rewrite_deref_not_null_stmts,
        );
        if c {
            changed = true;
        }
        if !norm {
            can_complete = false;
        }
        match s {
            Stmt::Throw(e)
            | Stmt::Synchronized { lock: e, .. }
            | Stmt::ForEach { iter: e, .. }
            | Stmt::ForIn { range: e, .. } => {
                if maybe_not_null(cx, e, env) {
                    changed = true;
                }
            }
            Stmt::CtorCall { outer: Some(o), .. } => {
                if maybe_not_null(cx, o, env) {
                    changed = true;
                }
            }
            _ => {}
        }
    }
    (changed, can_complete)
}

fn rewrite_deref_not_null_expr(
    cx: &Cx<'_, '_>,
    e: &mut Expr,
    env: &mut Env,
    _ctx: ExprCtx<'_>,
    mutated: &mut Vec<LocalId>,
    depth: usize,
) -> bool {
    if depth > LEG_DEPTH || !cx.step() {
        return false;
    }
    let mut changed = visit_expr_mut(
        cx,
        e,
        env,
        mutated,
        depth + 1,
        rewrite_deref_not_null_expr,
        rewrite_deref_not_null_stmts,
    );
    match &mut e.kind {
        ExprKind::Field { obj: Some(r), .. }
        | ExprKind::PropertyRead { recv: Some(r), .. }
        | ExprKind::Call { recv: Some(r), .. }
        | ExprKind::ExternCall { recv: Some(r), .. }
        | ExprKind::SynthCall { recv: Some(r), .. }
        | ExprKind::New { outer: Some(r), .. }
        | ExprKind::CallableRef { recv: Some(r), .. } => {
            if !matches!(r.kind, ExprKind::Super | ExprKind::OuterSuper(_))
                && maybe_not_null(cx, r, env)
            {
                changed = true;
            }
        }
        ExprKind::KCall(kc) => {
            if let Some(r) = &mut kc.recv {
                if !matches!(r.kind, ExprKind::Super | ExprKind::OuterSuper(_))
                    && maybe_not_null(cx, r, env)
                {
                    changed = true;
                }
            }
        }
        ExprKind::ArrayIndex { arr, .. }
        | ExprKind::ArrayLength(arr)
        | ExprKind::In { range: arr, .. }
        | ExprKind::MethodRef {
            qualifier: dexrs_ast::JRefQualifier::Expr(arr),
            ..
        } => {
            if maybe_not_null(cx, arr, env) {
                changed = true;
            }
        }
        ExprKind::Unary { op, e: x } if !op.is_increment() => {
            if maybe_not_null(cx, x, env) {
                changed = true;
            }
        }
        ExprKind::Elvis { default, .. } => {
            if let ElvisDefault::Throw(exc) = &mut **default {
                if maybe_not_null(cx, exc, env) {
                    changed = true;
                }
            }
        }
        ExprKind::Cast { ty, e: x } if ty.is_primitive() => {
            if maybe_not_null(cx, x, env) {
                changed = true;
            }
        }
        _ => {}
    }
    changed
}

// ============================================================================================
// Step 7: Java property syntax (§5.6)
// ============================================================================================

fn java_prop_blocked(
    cx: &Cx<'_, '_>,
    recv: Option<&Expr>,
    safe_recv: Option<&KTy>,
    getter: MethodId,
    env: &Env,
) -> bool {
    let program = cx.program();
    let s = program.symbols();
    let Some(sym) = s.get_method(getter) else {
        return false;
    };
    let Some(gname) = s.get_string(sym.name) else {
        return false;
    };
    let is_bool = s.get_proto(sym.proto).and_then(|pr| s.prim(pr.ret)) == Some(Prim::Boolean);
    let Some(prop_name) = java_property_name(gname, is_bool) else {
        return true;
    };
    let recv_class = match (recv, safe_recv) {
        (Some(r), _) => match cx.ty(r, env).ty {
            JType::Class { ty, .. } => ty,
            _ => sym.class,
        },
        (None, Some(rty)) => match &rty.ty {
            JType::Class { ty, .. } => *ty,
            _ => sym.class,
        },
        (None, None) => cx.scope.class(),
    };
    has_accessible_field(
        program,
        cx.scope.class(),
        recv_class,
        &prop_name,
        &mut || cx.step(),
    )
}

fn rewrite_java_props_stmts(
    cx: &Cx<'_, '_>,
    stmts: &mut [Stmt],
    env: &mut Env,
    mutated: &mut Vec<LocalId>,
    depth: usize,
) -> (bool, bool) {
    if depth > LEG_DEPTH || cx.exhausted() {
        return (false, true);
    }
    let mut changed = false;
    let mut can_complete = true;
    for s in stmts {
        if cx.exhausted() {
            break;
        }
        if let Stmt::Expr(e) = s {
            if rewrite_java_prop_assign(cx, e, env) {
                changed = true;
            }
        }
        let (c, norm) = rewrite_stmt_exprs(
            cx,
            s,
            env,
            mutated,
            depth + 1,
            rewrite_java_props_expr,
            rewrite_java_props_stmts,
        );
        if c {
            changed = true;
        }
        if !norm {
            can_complete = false;
        }
    }
    (changed, can_complete)
}

fn rewrite_java_prop_assign(cx: &Cx<'_, '_>, e: &mut Expr, env: &Env) -> bool {
    let blocked_setter = match &e.kind {
        ExprKind::Assign {
            target, op: None, ..
        } => match &target.kind {
            ExprKind::PropertyRead {
                recv,
                prop: PropRef::JavaGetter { get, set: Some(s) },
            } if java_prop_blocked(cx, recv.as_deref(), None, *get, env) => Some(*s),
            _ => None,
        },
        _ => None,
    };
    let Some(setter) = blocked_setter else {
        return false;
    };
    let prov = e.prov;
    let ExprKind::Assign { target, value, .. } = std::mem::replace(
        e,
        Expr {
            kind: ExprKind::Lit(Literal::Null),
            ty: JType::Null,
            prov: None,
        },
    )
    .kind
    else {
        return false;
    };
    let ExprKind::PropertyRead { recv, .. } = target.kind else {
        return false;
    };
    *e = Expr {
        kind: ExprKind::Call {
            recv,
            target: InvokeTarget::Method(setter),
            kind: InvokeKind::Virtual,
            type_args: Vec::new(),
            args: vec![*value],
        },
        ty: JType::Prim(Prim::Void),
        prov,
    };
    cx.clear_memo();
    true
}

fn rewrite_java_props_expr(
    cx: &Cx<'_, '_>,
    e: &mut Expr,
    env: &mut Env,
    ctx: ExprCtx<'_>,
    mutated: &mut Vec<LocalId>,
    depth: usize,
) -> bool {
    if depth > LEG_DEPTH || !cx.step() {
        return false;
    }
    let mut changed = visit_expr_mut(
        cx,
        e,
        env,
        mutated,
        depth + 1,
        rewrite_java_props_expr,
        rewrite_java_props_stmts,
    );
    let blocked_getter = match &e.kind {
        ExprKind::PropertyRead {
            recv,
            prop: PropRef::JavaGetter { get, .. },
        } if java_prop_blocked(cx, recv.as_deref(), ctx.safe_recv(), *get, env) => Some(*get),
        _ => None,
    };
    if let Some(getter) = blocked_getter {
        let ty = e.ty.clone();
        let prov = e.prov;
        let ExprKind::PropertyRead { recv, .. } = std::mem::replace(
            e,
            Expr {
                kind: ExprKind::Lit(Literal::Null),
                ty: JType::Null,
                prov: None,
            },
        )
        .kind
        else {
            return changed;
        };
        *e = Expr {
            kind: ExprKind::Call {
                recv,
                target: InvokeTarget::Method(getter),
                kind: InvokeKind::Virtual,
                type_args: Vec::new(),
                args: Vec::new(),
            },
            ty,
            prov,
        };
        cx.clear_memo();
        changed = true;
    }
    changed
}

// ============================================================================================
// Step 8: SAM arguments (§5.6)
// ============================================================================================

fn rewrite_sam_args_stmts(
    cx: &Cx<'_, '_>,
    stmts: &mut [Stmt],
    env: &mut Env,
    mutated: &mut Vec<LocalId>,
    depth: usize,
) -> (bool, bool) {
    if depth > LEG_DEPTH || cx.exhausted() {
        return (false, true);
    }
    let mut changed = false;
    let mut can_complete = true;
    for s in stmts {
        if cx.exhausted() {
            break;
        }
        let (c, norm) = rewrite_stmt_exprs(
            cx,
            s,
            env,
            mutated,
            depth + 1,
            rewrite_sam_args_expr,
            rewrite_sam_args_stmts,
        );
        if c {
            changed = true;
        }
        if !norm {
            can_complete = false;
        }
        if let Stmt::CtorCall {
            ctor: Some(m),
            args,
            ..
        } = s
        {
            if fix_sam_args(cx, *m, InvokeKind::Direct, None, args, env) {
                changed = true;
            }
        }
    }
    (changed, can_complete)
}

fn rewrite_sam_args_expr(
    cx: &Cx<'_, '_>,
    e: &mut Expr,
    env: &mut Env,
    ctx: ExprCtx<'_>,
    mutated: &mut Vec<LocalId>,
    depth: usize,
) -> bool {
    if depth > LEG_DEPTH || !cx.step() {
        return false;
    }
    let mut changed = visit_expr_mut(
        cx,
        e,
        env,
        mutated,
        depth + 1,
        rewrite_sam_args_expr,
        rewrite_sam_args_stmts,
    );
    match &mut e.kind {
        ExprKind::Call {
            recv,
            target: InvokeTarget::Method(m),
            kind,
            args,
            ..
        } => {
            if args.iter().any(is_unmarked_klambda) {
                let rty_owned = recv.as_deref().map(|r| cx.ty(r, env));
                let rty = rty_owned.as_ref().or_else(|| ctx.safe_recv());
                if fix_sam_args(cx, *m, *kind, rty, args, env) {
                    changed = true;
                }
            }
        }
        ExprKind::New {
            ctor: Some(m),
            args,
            ..
        } => {
            if fix_sam_args(cx, *m, InvokeKind::Direct, None, args, env) {
                changed = true;
            }
        }
        ExprKind::KCall(kc)
            if kc.default.is_none()
                && !kc.suspend
                && !kc.composable
                && kc.args.iter().any(|a| is_unmarked_klambda(&a.value))
                && kc
                    .args
                    .iter()
                    .enumerate()
                    .all(|(i, a)| a.param as usize == i && a.name.is_none()) =>
        {
            let rty_owned = kc.recv.as_ref().map(|r| cx.ty(r, env));
            let rty = rty_owned.as_ref().or_else(|| ctx.safe_recv());
            if let CallResolution::SamAmbiguous(conflicts) =
                check_call(cx, kc.target, kc.kind, rty, CallArgs::KArgs(&kc.args), env)
            {
                for (idx, iface) in conflicts {
                    if let Some(arg) = kc.args.get_mut(idx) {
                        if let ExprKind::KLambda(kl) = &mut arg.value.kind {
                            if kl.sam_ctor.is_none() {
                                kl.sam_ctor = Some(iface);
                                changed = true;
                            }
                        }
                    }
                }
            }
        }
        _ => {}
    }
    changed
}

const fn is_unmarked_klambda(e: &Expr) -> bool {
    matches!(&e.kind, ExprKind::KLambda(kl) if kl.sam_ctor.is_none())
}

fn fix_sam_args(
    cx: &Cx<'_, '_>,
    m: MethodId,
    kind: InvokeKind,
    recv_ty: Option<&KTy>,
    args: &mut [Expr],
    env: &Env,
) -> bool {
    if !args.iter().any(is_unmarked_klambda) {
        return false;
    }
    let CallResolution::SamAmbiguous(conflicts) =
        check_call(cx, m, kind, recv_ty, CallArgs::Exprs(args), env)
    else {
        return false;
    };
    let mut changed = false;
    for (idx, iface) in conflicts {
        if let Some(arg) = args.get_mut(idx) {
            if let ExprKind::KLambda(kl) = &mut arg.kind {
                if kl.sam_ctor.is_none() {
                    kl.sam_ctor = Some(iface);
                    changed = true;
                }
            }
        }
    }
    changed
}

// ============================================================================================
// Step 9: Overload casts (§3.3, §5.6)
// ============================================================================================

fn rewrite_overload_casts_stmts(
    cx: &Cx<'_, '_>,
    stmts: &mut [Stmt],
    env: &mut Env,
    mutated: &mut Vec<LocalId>,
    depth: usize,
) -> (bool, bool) {
    if depth > LEG_DEPTH || cx.exhausted() {
        return (false, true);
    }
    let mut changed = false;
    let mut can_complete = true;
    for s in stmts {
        if cx.exhausted() {
            break;
        }
        let (c, norm) = rewrite_stmt_exprs(
            cx,
            s,
            env,
            mutated,
            depth + 1,
            rewrite_overload_casts_expr,
            rewrite_overload_casts_stmts,
        );
        if c {
            changed = true;
        }
        if !norm {
            can_complete = false;
        }
        if let Stmt::CtorCall {
            ctor: Some(m),
            args,
            ..
        } = s
        {
            if fix_overload_casts(cx, *m, InvokeKind::Direct, None, args, env, true) {
                changed = true;
            }
        }
    }
    (changed, can_complete)
}

fn rewrite_overload_casts_expr(
    cx: &Cx<'_, '_>,
    e: &mut Expr,
    env: &mut Env,
    ctx: ExprCtx<'_>,
    mutated: &mut Vec<LocalId>,
    depth: usize,
) -> bool {
    if depth > LEG_DEPTH || !cx.step() {
        return false;
    }
    let mut changed = visit_expr_mut(
        cx,
        e,
        env,
        mutated,
        depth + 1,
        rewrite_overload_casts_expr,
        rewrite_overload_casts_stmts,
    );
    match &mut e.kind {
        ExprKind::Call {
            recv,
            target: InvokeTarget::Method(m),
            kind,
            args,
            ..
        } => {
            let rty_owned = recv.as_deref().map(|r| cx.ty(r, env));
            let rty = rty_owned.as_ref().or_else(|| ctx.safe_recv());
            if fix_overload_casts(cx, *m, *kind, rty, args, env, false) {
                changed = true;
            }
        }
        ExprKind::KCall(kc)
            if kc.default.is_none()
                && !kc.suspend
                && !kc.composable
                && kc
                    .args
                    .iter()
                    .enumerate()
                    .all(|(i, a)| a.param as usize == i && a.name.is_none()) =>
        {
            let rty_owned = kc.recv.as_ref().map(|r| cx.ty(r, env));
            let rty = rty_owned.as_ref().or_else(|| ctx.safe_recv());
            if fix_overload_casts_kargs(cx, kc.target, kc.kind, rty, &mut kc.args, env) {
                changed = true;
            }
        }
        ExprKind::New {
            ctor: Some(m),
            args,
            ..
        } => {
            if fix_overload_casts(cx, *m, InvokeKind::Direct, None, args, env, true) {
                changed = true;
            }
        }
        _ => {}
    }
    changed
}

fn fix_overload_casts(
    cx: &Cx<'_, '_>,
    m: MethodId,
    kind: InvokeKind,
    recv_ty: Option<&KTy>,
    args: &mut [Expr],
    env: &Env,
    is_ctor: bool,
) -> bool {
    let res = if is_ctor {
        check_ctor(cx, m, CallArgs::Exprs(args), env)
    } else {
        check_call(cx, m, kind, recv_ty, CallArgs::Exprs(args), env)
    };
    let CallResolution::Ambiguous {
        raw_params,
        k_params,
    } = res
    else {
        return false;
    };
    let mut changed = false;
    for (i, arg) in args.iter_mut().enumerate() {
        if insert_overload_cast(cx, arg, raw_params.get(i), k_params.get(i), env) {
            changed = true;
        }
    }
    changed
}

fn fix_overload_casts_kargs(
    cx: &Cx<'_, '_>,
    m: MethodId,
    kind: InvokeKind,
    recv_ty: Option<&KTy>,
    args: &mut [KArg],
    env: &Env,
) -> bool {
    let CallResolution::Ambiguous {
        raw_params,
        k_params,
    } = check_call(cx, m, kind, recv_ty, CallArgs::KArgs(args), env)
    else {
        return false;
    };
    let mut changed = false;
    for (i, arg) in args.iter_mut().enumerate() {
        if insert_overload_cast(cx, &mut arg.value, raw_params.get(i), k_params.get(i), env) {
            changed = true;
        }
    }
    changed
}

fn insert_overload_cast(
    cx: &Cx<'_, '_>,
    arg: &mut Expr,
    raw_opt: Option<&Option<JType>>,
    kp_opt: Option<&Option<KTy>>,
    env: &Env,
) -> bool {
    let Some(Some(raw)) = raw_opt else {
        return false;
    };
    let kp = kp_opt.and_then(|x| x.as_ref());
    let at = cx.ty(arg, env);
    let is_null = matches!(arg.kind, ExprKind::Lit(Literal::Null));
    let already_cast = matches!(&arg.kind, ExprKind::Cast { ty, .. } if ty == raw);
    if already_cast {
        return false;
    }
    let needs_cast = if is_null {
        !raw.is_primitive()
    } else if let JType::Class { ty: box_ty, .. } = raw {
        if let Some(p) = cx.known.unboxed(*box_ty) {
            // Parameter is a box (`Integer`) competing with `int`: cast to `Integer`
            // (prints `as Int?`) whenever arg is not already nullable `Int?`.
            at.prim_kind() == Some(p) && at.null != Null::Nullable
        } else {
            kp.is_some_and(|k| at.ty != k.ty)
        }
    } else {
        kp.is_some_and(|k| at.ty != k.ty || at.lit.is_some())
    };
    if !needs_cast {
        return false;
    }
    let prov = arg.prov;
    let inner = std::mem::replace(
        arg,
        Expr {
            kind: ExprKind::Lit(Literal::Null),
            ty: JType::Null,
            prov: None,
        },
    );
    *arg = Expr {
        kind: ExprKind::Cast {
            ty: raw.clone(),
            e: Box::new(inner),
        },
        ty: raw.clone(),
        prov,
    };
    cx.clear_memo();
    true
}

// ============================================================================================
// Shared mutable AST traversal with smart-cast flow tracking
// ============================================================================================

type ExprFn = fn(&Cx<'_, '_>, &mut Expr, &mut Env, ExprCtx<'_>, &mut Vec<LocalId>, usize) -> bool;
type StmtFn = fn(&Cx<'_, '_>, &mut [Stmt], &mut Env, &mut Vec<LocalId>, usize) -> (bool, bool);

fn declare_in_cx(cx: &Cx<'_, '_>, local: LocalId, init: &Expr, env: &Env) {
    if let Some(d) = cx.locals.get(local.index()) {
        if let Some(kl) = &d.kotlin {
            if kl.explicit_type {
                cx.declare(local, super::typing::klocal_declared_type(&cx.known, kl));
            } else {
                cx.declare(local, cx.ty(init, env));
            }
        } else {
            cx.declare(local, cx.ty(init, env));
        }
    }
}

fn kill_logged(cx: &Cx<'_, '_>, mutated: &[LocalId], from: usize, env: &mut Env) {
    if let Some(slice) = mutated.get(from..) {
        for &l in slice {
            env.kill(l, cx);
        }
    }
}

fn rewrite_kblock(
    cx: &Cx<'_, '_>,
    b: &mut KBlock,
    env: &mut Env,
    mutated: &mut Vec<LocalId>,
    depth: usize,
    fe: ExprFn,
    fs: StmtFn,
) -> bool {
    let (mut changed, _) = fs(cx, &mut b.stmts, env, mutated, depth);
    if let Some(v) = &mut b.value {
        if fe(cx, v, env, ExprCtx::None, mutated, depth) {
            changed = true;
        }
    }
    changed
}

/// Visits `s` with `fe`/`fs`, returning `(changed, can_complete_normally)` and appending any
/// mutated locals to `mutated` (avoiding O(D * N) re-walks on `If`, `Switch`, and `Try`).
fn rewrite_stmt_exprs(
    cx: &Cx<'_, '_>,
    s: &mut Stmt,
    env: &mut Env,
    mutated: &mut Vec<LocalId>,
    depth: usize,
    fe: ExprFn,
    fs: StmtFn,
) -> (bool, bool) {
    if depth > LEG_DEPTH || !cx.step() {
        return (false, true);
    }
    let mut changed = false;
    match s {
        Stmt::Expr(e) => {
            if let ExprKind::Assign { target, value, .. } = &mut e.kind {
                if fe(cx, target, env, ExprCtx::None, mutated, depth) {
                    changed = true;
                }
                if fe(cx, value, env, ExprCtx::None, mutated, depth) {
                    changed = true;
                }
                if let ExprKind::Local(l) = target.kind {
                    mutated.push(l);
                    env.kill(l, cx);
                }
                (changed, true)
            } else {
                if fe(cx, e, env, ExprCtx::None, mutated, depth) {
                    changed = true;
                }
                (changed, !expr_diverges(e, cx))
            }
        }
        Stmt::Declare {
            local,
            init: Some(init),
        } => {
            if fe(cx, init, env, ExprCtx::None, mutated, depth) {
                changed = true;
            }
            declare_in_cx(cx, *local, init, env);
            (changed, true)
        }
        Stmt::Declare { local, init: None } => {
            cx.declare(*local, cx.local_type(*local));
            (false, true)
        }
        Stmt::Return(Some(e)) | Stmt::Throw(e) => {
            if fe(cx, e, env, ExprCtx::None, mutated, depth) {
                changed = true;
            }
            (changed, false)
        }
        Stmt::Assert { cond, message } => {
            if fe(cx, cond, env, ExprCtx::None, mutated, depth) {
                changed = true;
            }
            if let Some(m) = message {
                if fe(cx, m, env, ExprCtx::None, mutated, depth) {
                    changed = true;
                }
            }
            (changed, true)
        }
        Stmt::If { cond, then, else_ } => {
            if fe(cx, cond, env, ExprCtx::None, mutated, depth) {
                changed = true;
            }
            let (yes, no) = facts_of(cond, cx);
            let mut then_env = env.with(&yes, cx);
            let before_then = mutated.len();
            let (tc, then_norm) = fs(cx, then, &mut then_env, mutated, depth);
            if tc {
                changed = true;
            }
            let before_else = mutated.len();
            let mut else_env = env.with(&no, cx);
            let (ec, else_norm) = if else_.is_empty() {
                (false, true)
            } else {
                fs(cx, else_, &mut else_env, mutated, depth)
            };
            if ec {
                changed = true;
            }
            if !then_norm && else_norm {
                let em: BTreeSet<LocalId> = mutated
                    .get(before_else..)
                    .unwrap_or(&[])
                    .iter()
                    .copied()
                    .collect();
                env.kill_all(&em, cx);
                for (l, f) in no {
                    if !em.contains(&l) {
                        env.add(l, f, cx);
                    }
                }
            } else if !else_.is_empty() && !else_norm && then_norm {
                let tm: BTreeSet<LocalId> = mutated
                    .get(before_then..before_else)
                    .unwrap_or(&[])
                    .iter()
                    .copied()
                    .collect();
                env.kill_all(&tm, cx);
                for (l, f) in yes {
                    if !tm.contains(&l) {
                        env.add(l, f, cx);
                    }
                }
            } else {
                kill_logged(cx, mutated, before_then, env);
            }
            (changed, then_norm || else_norm)
        }
        Stmt::While { cond, body, .. } => {
            let mut loop_mut = BTreeSet::new();
            collect_assigned_in_expr(cond, &mut loop_mut, cx);
            collect_assigned_in_stmts(body, &mut loop_mut, cx);
            env.kill_all(&loop_mut, cx);
            if fe(cx, cond, env, ExprCtx::None, mutated, depth) {
                changed = true;
            }
            let (yes, _) = facts_of(cond, cx);
            let mut body_env = env.with(&yes, cx);
            if fs(cx, body, &mut body_env, mutated, depth).0 {
                changed = true;
            }
            env.kill_all(&loop_mut, cx);
            (changed, true)
        }
        Stmt::DoWhile { body, cond, .. } => {
            let mut loop_mut = BTreeSet::new();
            collect_assigned_in_stmts(body, &mut loop_mut, cx);
            collect_assigned_in_expr(cond, &mut loop_mut, cx);
            env.kill_all(&loop_mut, cx);
            let mut body_env = env.clone();
            if fs(cx, body, &mut body_env, mutated, depth).0 {
                changed = true;
            }
            if fe(cx, cond, &mut body_env, ExprCtx::None, mutated, depth) {
                changed = true;
            }
            env.kill_all(&loop_mut, cx);
            (changed, true)
        }
        Stmt::For {
            init,
            cond,
            update,
            body,
            ..
        } => {
            if fs(cx, init, env, mutated, depth).0 {
                changed = true;
            }
            let mut loop_mut = BTreeSet::new();
            if let Some(c) = cond {
                collect_assigned_in_expr(c, &mut loop_mut, cx);
            }
            for u in update.iter() {
                collect_assigned_in_expr(u, &mut loop_mut, cx);
            }
            collect_assigned_in_stmts(body, &mut loop_mut, cx);
            env.kill_all(&loop_mut, cx);
            let mut body_env = env.clone();
            if let Some(c) = cond {
                if fe(cx, c, env, ExprCtx::None, mutated, depth) {
                    changed = true;
                }
                let (yes, _) = facts_of(c, cx);
                body_env = env.with(&yes, cx);
            }
            if fs(cx, body, &mut body_env, mutated, depth).0 {
                changed = true;
            }
            for u in update {
                if cx.exhausted() {
                    break;
                }
                if fe(cx, u, &mut body_env, ExprCtx::None, mutated, depth) {
                    changed = true;
                }
            }
            env.kill_all(&loop_mut, cx);
            (changed, true)
        }
        Stmt::ForEach { iter: e, body, .. }
        | Stmt::ForIn { range: e, body, .. }
        | Stmt::Synchronized { lock: e, body } => {
            if fe(cx, e, env, ExprCtx::None, mutated, depth) {
                changed = true;
            }
            let mut loop_mut = BTreeSet::new();
            collect_assigned_in_stmts(body, &mut loop_mut, cx);
            env.kill_all(&loop_mut, cx);
            let mut body_env = env.clone();
            if fs(cx, body, &mut body_env, mutated, depth).0 {
                changed = true;
            }
            env.kill_all(&loop_mut, cx);
            (changed, true)
        }
        Stmt::Switch { subject, cases } => {
            if fe(cx, subject, env, ExprCtx::None, mutated, depth) {
                changed = true;
            }
            let before = mutated.len();
            for c in cases {
                if cx.exhausted() {
                    break;
                }
                let mut ce = env.clone();
                if fs(cx, &mut c.body, &mut ce, mutated, depth).0 {
                    changed = true;
                }
            }
            kill_logged(cx, mutated, before, env);
            (changed, true)
        }
        Stmt::Try {
            resources,
            body,
            catches,
            finally,
        } => {
            for r in resources {
                if cx.exhausted() {
                    break;
                }
                if let Some(init) = &mut r.init {
                    if fe(cx, init, env, ExprCtx::None, mutated, depth) {
                        changed = true;
                    }
                }
            }
            let before_body = mutated.len();
            let mut be = env.clone();
            if fs(cx, body, &mut be, mutated, depth).0 {
                changed = true;
            }
            kill_logged(cx, mutated, before_body, env);
            let before_catches = mutated.len();
            for c in catches {
                if cx.exhausted() {
                    break;
                }
                let mut ce = env.clone();
                if fs(cx, &mut c.body, &mut ce, mutated, depth).0 {
                    changed = true;
                }
            }
            kill_logged(cx, mutated, before_catches, env);
            if let Some(f) = finally {
                if fs(cx, f, env, mutated, depth).0 {
                    changed = true;
                }
            }
            (changed, true)
        }
        Stmt::CtorCall { outer, args, .. } => {
            if let Some(o) = outer {
                if fe(cx, o, env, ExprCtx::None, mutated, depth) {
                    changed = true;
                }
            }
            for a in args {
                if cx.exhausted() {
                    break;
                }
                if fe(cx, a, env, ExprCtx::None, mutated, depth) {
                    changed = true;
                }
            }
            (changed, true)
        }
        Stmt::Labeled { label, stmt } => {
            let (c, norm) = rewrite_stmt_exprs(cx, stmt, env, mutated, depth + 1, fe, fs);
            (c, norm || stmt_contains_break_to(stmt, *label, cx))
        }
        Stmt::Nested(inner) => fs(cx, inner, env, mutated, depth),
        Stmt::ComposeKey { keys, body } => {
            for k in keys {
                if cx.exhausted() {
                    break;
                }
                if fe(cx, k, env, ExprCtx::None, mutated, depth) {
                    changed = true;
                }
            }
            if fs(cx, body, env, mutated, depth).0 {
                changed = true;
            }
            (changed, true)
        }
        Stmt::Return(None) | Stmt::Break(_) | Stmt::Continue(_) => (false, false),
        Stmt::LocalClass(_) | Stmt::Comment(_) | Stmt::Monitor { .. } => (false, true),
    }
}

fn visit_expr_mut(
    cx: &Cx<'_, '_>,
    e: &mut Expr,
    env: &mut Env,
    mutated: &mut Vec<LocalId>,
    depth: usize,
    fe: ExprFn,
    fs: StmtFn,
) -> bool {
    if depth > LEG_DEPTH || !cx.step() {
        return false;
    }
    let mut changed = false;
    match &mut e.kind {
        ExprKind::Field { obj, .. }
        | ExprKind::PropertyRead { recv: obj, .. }
        | ExprKind::CallableRef { recv: obj, .. } => {
            if let Some(o) = obj {
                if fe(cx, o, env, ExprCtx::None, mutated, depth) {
                    changed = true;
                }
            }
        }
        ExprKind::ArrayIndex { arr, idx } => {
            if fe(cx, arr, env, ExprCtx::None, mutated, depth) {
                changed = true;
            }
            if fe(cx, idx, env, ExprCtx::None, mutated, depth) {
                changed = true;
            }
        }
        ExprKind::Unary { op, e: x } => {
            if fe(cx, x, env, ExprCtx::None, mutated, depth) {
                changed = true;
            }
            if op.is_increment() {
                if let ExprKind::Local(l) = x.kind {
                    mutated.push(l);
                    env.kill(l, cx);
                }
            }
        }
        ExprKind::ArrayLength(x)
        | ExprKind::Cast { e: x, .. }
        | ExprKind::InstanceOf { e: x, .. }
        | ExprKind::SafeCast { e: x, .. }
        | ExprKind::MethodRef {
            qualifier: dexrs_ast::JRefQualifier::Expr(x),
            ..
        } => {
            if fe(cx, x, env, ExprCtx::None, mutated, depth) {
                changed = true;
            }
        }
        ExprKind::NotNull(x) => {
            if fe(cx, x, env, ExprCtx::None, mutated, depth) {
                changed = true;
            }
            if let ExprKind::Local(l) = x.kind {
                if cx.is_stable(l) {
                    env.add(l, Fact::NotNull, cx);
                }
            }
        }
        ExprKind::Call { recv, args, .. }
        | ExprKind::SynthCall { recv, args, .. }
        | ExprKind::ExternCall { recv, args, .. } => {
            if let Some(r) = recv {
                if fe(cx, r, env, ExprCtx::None, mutated, depth) {
                    changed = true;
                }
            }
            for a in args {
                if cx.exhausted() {
                    break;
                }
                if fe(cx, a, env, ExprCtx::None, mutated, depth) {
                    changed = true;
                }
            }
        }
        ExprKind::KCall(kc) => {
            if let Some(r) = &mut kc.recv {
                if fe(cx, r, env, ExprCtx::None, mutated, depth) {
                    changed = true;
                }
            }
            for a in &mut kc.args {
                if cx.exhausted() {
                    break;
                }
                if fe(cx, &mut a.value, env, ExprCtx::None, mutated, depth) {
                    changed = true;
                }
            }
        }
        ExprKind::New { outer, args, .. } => {
            if let Some(o) = outer {
                if fe(cx, o, env, ExprCtx::None, mutated, depth) {
                    changed = true;
                }
            }
            for a in args {
                if cx.exhausted() {
                    break;
                }
                if fe(cx, a, env, ExprCtx::None, mutated, depth) {
                    changed = true;
                }
            }
        }
        ExprKind::NewArray { dims, init, .. } => {
            for d in dims {
                if cx.exhausted() {
                    break;
                }
                if fe(cx, d, env, ExprCtx::None, mutated, depth) {
                    changed = true;
                }
            }
            if let Some(elems) = init {
                for x in elems {
                    if cx.exhausted() {
                        break;
                    }
                    if fe(cx, x, env, ExprCtx::None, mutated, depth) {
                        changed = true;
                    }
                }
            }
        }
        ExprKind::ArrayLit(elems) | ExprKind::CallSite { args: elems, .. } => {
            for x in elems {
                if cx.exhausted() {
                    break;
                }
                if fe(cx, x, env, ExprCtx::None, mutated, depth) {
                    changed = true;
                }
            }
        }
        ExprKind::Binary { op, l, r } => match op {
            JBinOp::CondAnd => {
                if fe(cx, l, env, ExprCtx::None, mutated, depth) {
                    changed = true;
                }
                let (yes, _) = facts_of(l, cx);
                let mut re = env.with(&yes, cx);
                if fe(cx, r, &mut re, ExprCtx::None, mutated, depth) {
                    changed = true;
                }
            }
            JBinOp::CondOr => {
                if fe(cx, l, env, ExprCtx::None, mutated, depth) {
                    changed = true;
                }
                let (_, no) = facts_of(l, cx);
                let mut re = env.with(&no, cx);
                if fe(cx, r, &mut re, ExprCtx::None, mutated, depth) {
                    changed = true;
                }
            }
            _ => {
                if fe(cx, l, env, ExprCtx::None, mutated, depth) {
                    changed = true;
                }
                if fe(cx, r, env, ExprCtx::None, mutated, depth) {
                    changed = true;
                }
            }
        },
        ExprKind::Assign { target, value, .. } => {
            if fe(cx, target, env, ExprCtx::None, mutated, depth) {
                changed = true;
            }
            if fe(cx, value, env, ExprCtx::None, mutated, depth) {
                changed = true;
            }
            if let ExprKind::Local(l) = target.kind {
                mutated.push(l);
                env.kill(l, cx);
            }
        }
        ExprKind::Cond { c, t, e: f } => {
            if fe(cx, c, env, ExprCtx::None, mutated, depth) {
                changed = true;
            }
            let (yes, no) = facts_of(c, cx);
            let mut te = env.with(&yes, cx);
            if fe(cx, t, &mut te, ExprCtx::None, mutated, depth) {
                changed = true;
            }
            let mut fe_env = env.with(&no, cx);
            if fe(cx, f, &mut fe_env, ExprCtx::None, mutated, depth) {
                changed = true;
            }
        }
        ExprKind::IfExpr { cond, then, else_ } => {
            if fe(cx, cond, env, ExprCtx::None, mutated, depth) {
                changed = true;
            }
            let (yes, no) = facts_of(cond, cx);
            let mut te = env.with(&yes, cx);
            if rewrite_kblock(cx, then, &mut te, mutated, depth, fe, fs) {
                changed = true;
            }
            let mut ee = env.with(&no, cx);
            if rewrite_kblock(cx, else_, &mut ee, mutated, depth, fe, fs) {
                changed = true;
            }
        }
        ExprKind::SafeCall { recv, call } => {
            if fe(cx, recv, env, ExprCtx::None, mutated, depth) {
                changed = true;
            }
            let r_ty = cx.ty(recv, env).with_null(Null::NotNull);
            if fe(cx, call, env, ExprCtx::SafeRecv(&r_ty), mutated, depth) {
                changed = true;
            }
        }
        ExprKind::Elvis { value, default } => {
            if fe(cx, value, env, ExprCtx::None, mutated, depth) {
                changed = true;
            }
            match &mut **default {
                ElvisDefault::Expr(x) | ElvisDefault::Throw(x) | ElvisDefault::Return(Some(x)) => {
                    if fe(cx, x, env, ExprCtx::None, mutated, depth) {
                        changed = true;
                    }
                }
                ElvisDefault::Return(None) | ElvisDefault::Break(_) | ElvisDefault::Continue(_) => {
                }
            }
        }
        ExprKind::StringTemplate(parts) => {
            for p in parts {
                if cx.exhausted() {
                    break;
                }
                if let TemplatePart::Expr(x) = p {
                    if fe(cx, x, env, ExprCtx::None, mutated, depth) {
                        changed = true;
                    }
                }
            }
        }
        ExprKind::When(w) => {
            if let Some(sub) = &mut w.subject {
                if fe(cx, &mut sub.e, env, ExprCtx::None, mutated, depth) {
                    changed = true;
                }
            }
            for arm in &mut w.arms {
                if cx.exhausted() {
                    break;
                }
                for c in &mut arm.conds {
                    match c {
                        WhenCond::Value(x) | WhenCond::In { range: x, .. } => {
                            if fe(cx, x, env, ExprCtx::None, mutated, depth) {
                                changed = true;
                            }
                        }
                        WhenCond::Null | WhenCond::Is { .. } => {}
                    }
                }
                let mut ae = env.clone();
                if rewrite_kblock(cx, &mut arm.body, &mut ae, mutated, depth, fe, fs) {
                    changed = true;
                }
            }
            if let Some(el) = &mut w.else_ {
                let mut ee = env.clone();
                if rewrite_kblock(cx, el, &mut ee, mutated, depth, fe, fs) {
                    changed = true;
                }
            }
        }
        ExprKind::TryExpr {
            body,
            catches,
            finally,
        } => {
            let mut be = env.clone();
            if rewrite_kblock(cx, body, &mut be, mutated, depth, fe, fs) {
                changed = true;
            }
            for c in catches {
                if cx.exhausted() {
                    break;
                }
                let mut ce = env.clone();
                if rewrite_kblock(cx, &mut c.body, &mut ce, mutated, depth, fe, fs) {
                    changed = true;
                }
            }
            if let Some(f) = finally {
                if fs(cx, f, env, mutated, depth).0 {
                    changed = true;
                }
            }
        }
        ExprKind::Run(b) => {
            if rewrite_kblock(cx, b, env, mutated, depth, fe, fs) {
                changed = true;
            }
        }
        ExprKind::Range { from, to, step, .. } => {
            if fe(cx, from, env, ExprCtx::None, mutated, depth) {
                changed = true;
            }
            if fe(cx, to, env, ExprCtx::None, mutated, depth) {
                changed = true;
            }
            if let Some(s) = step {
                if fe(cx, s, env, ExprCtx::None, mutated, depth) {
                    changed = true;
                }
            }
        }
        ExprKind::In { e: x, range, .. } => {
            if fe(cx, x, env, ExprCtx::None, mutated, depth) {
                changed = true;
            }
            if fe(cx, range, env, ExprCtx::None, mutated, depth) {
                changed = true;
            }
        }
        ExprKind::Lambda { body, .. } => {
            let mut le = env.without_mutated(cx);
            match body {
                LambdaBody::Expr(x) => {
                    if fe(cx, x, &mut le, ExprCtx::None, mutated, depth) {
                        changed = true;
                    }
                }
                LambdaBody::Block(s) => {
                    if fs(cx, s, &mut le, mutated, depth).0 {
                        changed = true;
                    }
                }
            }
        }
        ExprKind::KLambda(kl) => {
            let mut le = env.without_mutated(cx);
            if rewrite_kblock(cx, &mut kl.body, &mut le, mutated, depth, fe, fs) {
                changed = true;
            }
        }
        ExprKind::Remember { keys, calc } => {
            for k in keys {
                if cx.exhausted() {
                    break;
                }
                if fe(cx, k, env, ExprCtx::None, mutated, depth) {
                    changed = true;
                }
            }
            let mut ce = env.clone();
            if rewrite_kblock(cx, calc, &mut ce, mutated, depth, fe, fs) {
                changed = true;
            }
        }
        _ => {}
    }
    changed
}
