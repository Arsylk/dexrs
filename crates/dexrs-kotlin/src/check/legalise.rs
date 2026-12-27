//! Kotlin legalise (`docs/KOTLIN.md` §3.3, §5.3, §5.6).
//!
//! Runs after each fixpoint on a Kotlin unit (through `dexrs_idioms::run_legalise_with`) and
//! adds only what kotlinc needs: local Kotlin facts (`LocalDecl::kotlin`), hoisting
//! assignments used as values, boxing/unboxing cleanup, primitive conversions, primitive `==`
//! non-null assertions, `!!` at dereferences of platform-valued `T?` locals and `as T?` casts,
//! Java property-syntax fallback when a field shadows the getter, SAM constructors for
//! ambiguous lambda arguments, and overload-disambiguating casts.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};

use dexrs_ast::{
    Body, ClassAst, ElvisDefault, Expr, ExprKind, JBinOp, JType, JTypeArg, JUnOp, KArg, KBlock,
    KInit, KLocal, KNull, KType, LambdaBody, Literal, LocalDecl, LocalId, LocalRole, MemberAst,
    MethodAst, MethodKind, PropRef, Stmt, TemplatePart, UnitAst, WhenCond,
};
use dexrs_idioms::{IdiomTarget, LEGALISE, Pass, Scope, UnitFacts};
use dexrs_ir::{BlockId, Fuel, InstId, InvokeTarget, Terminator};
use dexrs_model::{ClassId, FieldId, InvokeKind, MethodId, Prim, Subtype};
use dexrs_types::{Nullability, UseAt, UseSite};

use super::flow::{
    Child, Env, Fact, collect_assigned_in_expr, collect_assigned_in_stmts, collect_body_stability,
    expr_diverges, facts_of, stmt_contains_break_to, visit_expr_children_and_blocks,
};
use super::hoist::{hoist_assignments, hoist_standalone_expr};
use super::kty::{
    KTy, Known, Null, is_number, jtype_id, literal_fits, of_jtype, of_ktype, promoted,
};
use super::names::{has_accessible_field, java_property_name};
use super::overload::{CallArgs, CallResolution, OverloadCache, check_call, check_ctor};
use super::typing::{
    Cx, MethodView, Retypes, cast_prints_non_null, kotlin_prim_name, parse_desc_jtype,
    parse_param_descs,
};

/// Maximum recursion depth for legalise rewrites (sized for a 2 MiB debug stack).
pub(super) const LEG_DEPTH: usize = dexrs_ast::MAX_DEPTH;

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
        // The non-null parameters of static methods without metadata, which every body below
        // and its callers are typed by.
        let inferred = super::param_null::infer(unit, facts, fuel);
        let mut changed = inferred.changed;
        if dexrs_idioms::kotlin_prologue(unit, facts, fuel) {
            changed = true;
        }
        let lease = super::CacheLease::for_legalise(facts);
        let known = lease.known();
        let overload_cache = lease.overload();
        // Legalise holds the unit mutably, so the helpers whose results are surely non-null
        // and the visible static JVM-only methods are found first and read through this
        // thread's slots while the unit is legalised.
        let _helpers = NonNullHelpers::install(
            surely_non_null_helpers(unit, fuel),
            static_jvm_methods(unit),
            folded_or_kotlin_methods(unit),
            JvmTypes::of(unit, inferred.checked),
            class_captured_locals(unit, fuel),
            unit_ctor_param_jtypes(unit),
        );
        for class in &mut unit.classes {
            if fuel.remaining() == 0 {
                break;
            }
            if legalise_class(class, &known, overload_cache, facts, fuel) {
                changed = true;
            }
        }
        changed
    }
}

fn legalise_class(
    class: &mut ClassAst,
    known: &Known,
    overload_cache: &RefCell<OverloadCache>,
    facts: &UnitFacts<'_>,
    fuel: &mut Fuel,
) -> bool {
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
    let mut changed = false;

    if align_raw_super_override_params(class, facts, known, fuel) {
        changed = true;
    }
    if align_generic_super_overrides(class, facts, known, fuel) {
        changed = true;
    }
    if refine_private_r8_helpers(class, facts, known, fuel) {
        changed = true;
    }

    let prop_fun_tys: BTreeMap<dexrs_ast::PropertyId, KType> = class
        .kotlin
        .as_deref()
        .map(|kcls| {
            kcls.properties
                .iter()
                .enumerate()
                .filter_map(|(idx, p)| {
                    p.ty.fun_type.as_ref()?;
                    let pid = dexrs_ast::PropertyId {
                        class: class.id,
                        index: u32::try_from(idx).ok()?,
                    };
                    Some((pid, p.ty.clone()))
                })
                .collect()
        })
        .unwrap_or_default();

    let only_method = class
        .methods()
        .filter(|m| m.hidden.is_none() && m.kind == MethodKind::Instance)
        .count()
        == 1;
    for member in &mut class.members {
        if fuel.remaining() == 0 {
            break;
        }
        match member {
            MemberAst::Method(m) => {
                if m.hidden.is_some() {
                    continue;
                }
                let mut param_types = BTreeMap::new();
                for _ in 0..2 {
                    if legalise_method(
                        class_ty,
                        m,
                        known,
                        overload_cache,
                        &prop_fun_tys,
                        facts,
                        &mut param_types,
                        fuel,
                    ) {
                        changed = true;
                    }
                    if param_types.is_empty()
                        || class.kotlin.is_some()
                        || !super::generic_read::type_raw_override(
                            &mut class.interfaces,
                            only_method,
                            m,
                            &std::mem::take(&mut param_types),
                            facts,
                        )
                    {
                        break;
                    }
                    changed = true;
                }
            }
            MemberAst::Synth(sm) => {
                let ret = sm.ret.clone();
                let scope = Scope::new(facts, class_ty).with_return(&ret);
                if legalise_body(
                    &mut sm.body,
                    None,
                    None,
                    known,
                    overload_cache,
                    &scope,
                    &mut BTreeMap::new(),
                    fuel,
                ) {
                    changed = true;
                }
            }
            MemberAst::Field(f) => {
                if f.hidden.is_some() {
                    continue;
                }
                if let Some(init) = &mut f.init {
                    let target_ty = of_jtype(known, &f.ty, Null::Platform);
                    let scope = Scope::new(facts, class_ty);
                    if legalise_expr_init(
                        init,
                        &mut f.locals,
                        Some(&target_ty),
                        known,
                        overload_cache,
                        &scope,
                        fuel,
                    ) {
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
        let enum_param_tys = enum_ctor_param_types(class, known);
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
                if legalise_expr_init(
                    arg,
                    &mut ec.locals,
                    target,
                    known,
                    overload_cache,
                    &scope,
                    fuel,
                ) {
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
                if legalise_expr_init(
                    arg,
                    &mut ec.locals,
                    target,
                    known,
                    overload_cache,
                    &scope,
                    fuel,
                ) {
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
                    let target_ty = of_ktype(known, &p.ty);
                    if legalise_expr_init(
                        def,
                        &mut kcls.locals,
                        Some(&target_ty),
                        known,
                        overload_cache,
                        &pscope,
                        fuel,
                    ) {
                        changed = true;
                    }
                }
            }
            if let Some(deleg) = &mut primary.delegation {
                for arg in deleg {
                    if fuel.remaining() == 0 {
                        break;
                    }
                    if legalise_expr_init(
                        arg,
                        &mut kcls.locals,
                        None,
                        known,
                        overload_cache,
                        &pscope,
                        fuel,
                    ) {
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
                if legalise_body(
                    &mut tmp,
                    primary_ctor,
                    None,
                    known,
                    overload_cache,
                    &init_scope,
                    &mut BTreeMap::new(),
                    fuel,
                ) {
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
                crate::pass::metadata::km_ast::specialise_raw_collection_init(
                    facts.program,
                    init,
                    &prop.ty,
                );
                if maybe_cast_raw_synth_fun(init, &prop.ty, &base_scope, facts) {
                    changed = true;
                }
                if let (ExprKind::KLambda(kl), Some(ft)) =
                    (&mut init.kind, prop.ty.fun_type.as_deref())
                {
                    if coerce_klambda_return(kl, &ft.ret, &base_scope, facts) {
                        changed = true;
                    }
                }
                let target_ty = of_ktype(known, &prop.ty);
                if legalise_expr_init(
                    init,
                    &mut kcls.locals,
                    Some(&target_ty),
                    known,
                    overload_cache,
                    &base_scope,
                    fuel,
                ) {
                    changed = true;
                }
            }
            if let Some(del) = &mut prop.delegate {
                if unwrap_delegate_widening_cast(del, facts) {
                    changed = true;
                }
                if coerce_lazy_delegate(del, &prop.ty, &base_scope, facts) {
                    changed = true;
                }
                if legalise_expr_init(
                    del,
                    &mut kcls.locals,
                    None,
                    known,
                    overload_cache,
                    &base_scope,
                    fuel,
                ) {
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
                if legalise_body(
                    gb,
                    prop.getter,
                    None,
                    known,
                    overload_cache,
                    &gscope,
                    &mut BTreeMap::new(),
                    fuel,
                ) {
                    changed = true;
                }
            }
            if let Some(sb) = &mut prop.set_body {
                let mut sscope = Scope::new(facts, class_ty);
                if let Some(s) = prop.setter {
                    let is_static = method_is_static(facts, class_ty, s);
                    sscope = sscope.with_method(s, is_static);
                }
                if legalise_body(
                    sb,
                    prop.setter,
                    None,
                    known,
                    overload_cache,
                    &sscope,
                    &mut BTreeMap::new(),
                    fuel,
                ) {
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

#[allow(
    clippy::too_many_arguments,
    reason = "the state one legalise of a method reads"
)]
fn legalise_method(
    class_ty: dexrs_model::TypeId,
    m: &mut MethodAst,
    known: &Known,
    overload_cache: &RefCell<OverloadCache>,
    prop_fun_tys: &BTreeMap<dexrs_ast::PropertyId, KType>,
    facts: &UnitFacts<'_>,
    param_types: &mut BTreeMap<LocalId, JType>,
    fuel: &mut Fuel,
) -> bool {
    let mut changed = false;
    if m.kind == MethodKind::Constructor && reorder_pure_ctor_prologue(class_ty, m, facts) {
        changed = true;
    }
    let ret = m.ret.clone();
    let scope = Scope::new(facts, class_ty)
        .with_method(m.id, m.kind.is_static())
        .with_return(&ret);
    if !prop_fun_tys.is_empty()
        && coerce_prop_fun_assigns(&mut m.body.stmts, prop_fun_tys, &scope, facts, fuel)
    {
        changed = true;
    }
    let view = MethodView {
        id: m.id,
        kind: m.kind,
        is_private: m.access.is_private(),
        params: &m.params,
        kotlin: m.kotlin.as_deref(),
        hidden: m.hidden.is_some(),
        ret_non_null: m.kotlin_ret_non_null,
    };
    if legalise_body(
        &mut m.body,
        Some(m.id),
        Some(view),
        known,
        overload_cache,
        &scope,
        param_types,
        fuel,
    ) {
        changed = true;
    }
    if let Some(kf) = m.kotlin.as_deref() {
        if coerce_method_returns(&mut m.body.stmts, &kf.ret, &scope, facts, fuel, 0) {
            changed = true;
        }
    }
    if let Some(kf) = m.kotlin.as_deref_mut() {
        let pscope = Scope::new(facts, class_ty).with_method(m.id, m.kind.is_static());
        for p in &mut kf.params {
            if fuel.remaining() == 0 {
                break;
            }
            if let Some(def) = &mut p.default {
                let target_ty = of_ktype(known, &p.ty);
                if legalise_expr_init(
                    def,
                    &mut m.body.locals,
                    Some(&target_ty),
                    known,
                    overload_cache,
                    &pscope,
                    fuel,
                ) {
                    changed = true;
                }
            }
        }
    }
    changed
}

/// Moves pure `this.f = param_or_lit` field stores that sit before a pure `super(..)` call
/// (`java.lang.Object.<init>()V` or `kotlin.jvm.internal.Lambda.<init>(I)V`), or before a
/// framework constructor that keeps `this` to itself ([`dexrs_idioms::ThisKeepingCtors`], when no
/// class the object can be an instance of has a finalizer), to right after the `super(..)` call so un-inlined anonymous/lambda class constructors satisfy Kotlin's
/// `CtorCall`-first requirement (`docs/KOTLIN.md` §3.2) with exact semantics.
fn reorder_pure_ctor_prologue(
    class_ty: dexrs_model::TypeId,
    m: &mut MethodAst,
    facts: &UnitFacts<'_>,
) -> bool {
    let program = facts.program;
    let stmts = &mut m.body.stmts;
    let first_code = stmts.iter().position(|s| !matches!(s, Stmt::Comment(_)));
    let Some(start) = first_code else {
        return false;
    };
    if matches!(stmts.get(start), Some(Stmt::CtorCall { .. })) {
        return false;
    }
    let Some(ctor_pos) = stmts
        .iter()
        .enumerate()
        .skip(start)
        .find_map(|(i, s)| matches!(s, Stmt::CtorCall { .. }).then_some(i))
    else {
        return false;
    };
    let s = program.symbols();
    let Some(Stmt::CtorCall {
        kind: dexrs_ast::CtorKind::Super,
        outer: None,
        ctor: Some(sup_ctor),
        args,
        ..
    }) = stmts.get(ctor_pos)
    else {
        return false;
    };
    let sup_desc = s.method_descriptor(*sup_ctor);
    if sup_desc != "Ljava/lang/Object;-><init>()V"
        && sup_desc != "Lkotlin/jvm/internal/Lambda;-><init>(I)V"
        && !(is_listed_framework_ctor(facts, *sup_ctor) && has_no_finalizer(program, class_ty))
    {
        return false;
    }
    let is_param_or_lit = |e: &Expr| match &e.kind {
        ExprKind::Lit(_) => true,
        ExprKind::Local(l) => m.params.iter().any(|p| p.local == *l),
        _ => false,
    };
    if !args.iter().all(is_param_or_lit) {
        return false;
    }
    let ok = stmts.get(start..ctor_pos).is_some_and(|prefix| {
        prefix.iter().all(|st| match st {
            Stmt::Comment(_) => true,
            Stmt::Expr(e) => match &e.kind {
                ExprKind::Assign {
                    target,
                    op: None,
                    value,
                } => {
                    matches!(
                        &target.kind,
                        ExprKind::Field { obj: Some(o), field }
                            if matches!(o.kind, ExprKind::This) && s.field(*field).class == class_ty
                    ) && is_param_or_lit(value)
                }
                _ => false,
            },
            _ => false,
        })
    });
    if !ok {
        return false;
    }
    let call = stmts.remove(ctor_pos);
    stmts.insert(start, call);
    true
}

/// Whether `ctor` is a constructor of a framework class the plan's table lists as keeping `this` to
/// itself: nothing can see the object before it returns.
fn is_listed_framework_ctor(facts: &UnitFacts<'_>, ctor: MethodId) -> bool {
    let s = facts.program.symbols();
    s.get_method(ctor).is_some_and(|m| {
        s.get_string(m.name) == Some("<init>")
            && facts.program.is_framework(m.class)
            && facts
                .plan
                .this_keeping_ctors()
                .contains(s.type_desc(m.class), &s.proto_descriptor(m.proto))
    })
}

/// Whether neither program class `ty` nor a program subclass declares `finalize()`, which could run
/// on an object whose constructor threw. A listed framework superclass has none.
fn has_no_finalizer(program: &dexrs_model::Program<'_>, ty: dexrs_model::TypeId) -> bool {
    const BOUND: usize = 256;
    let s = program.symbols();
    let mut seen = BTreeSet::from([ty]);
    let mut todo = vec![ty];
    while let Some(t) = todo.pop() {
        let finalizes = program.class(t).is_some_and(|d| {
            d.methods.iter().any(|m| {
                s.get_method(m.id).is_some_and(|x| {
                    s.get_string(x.name) == Some("finalize") && s.proto_descriptor(x.proto) == "()V"
                })
            })
        });
        if finalizes || seen.len() > BOUND {
            return false;
        }
        for &c in program.subclasses(t) {
            let sub = program.class_by_id(c).ty;
            if seen.insert(sub) {
                todo.push(sub);
            }
        }
    }
    true
}

/// Bitmask of AST node kinds present in a method body, collected in one cheap read-only pass
/// so [`legalise_body`] can skip rewrite sub-passes whose target constructs do not appear.
#[derive(Clone, Copy, Default)]
struct BodyShape(u16);

impl BodyShape {
    const CAST: u16 = 1 << 0;
    const KLAMBDA: u16 = 1 << 1;
    const NEW: u16 = 1 << 2;
    const ARRAY: u16 = 1 << 3;
    const LOCAL_DELEGATE: u16 = 1 << 4;
    const FIELD_OR_PROP: u16 = 1 << 5;
    const PROP: u16 = 1 << 6;
    const CALL: u16 = 1 << 7;
    const ALL: u16 = 0xFFFF;

    #[inline]
    const fn has(self, bit: u16) -> bool {
        (self.0 & bit) != 0
    }

    fn of(stmts: &[Stmt]) -> Self {
        let mut stmt_bits = 0u16;
        let mut expr_bits = 0u16;
        let w = dexrs_idioms::walk::for_each_node(
            stmts,
            &mut |s| {
                if matches!(s, Stmt::CtorCall { .. }) {
                    stmt_bits |= Self::CALL;
                }
            },
            &mut |e| match &e.kind {
                ExprKind::Cast { .. }
                | ExprKind::SafeCast { .. }
                | ExprKind::NotNullCast { .. } => {
                    expr_bits |= Self::CAST;
                }
                ExprKind::KLambda(_) | ExprKind::Lambda { .. } => {
                    expr_bits |= Self::KLAMBDA;
                }
                ExprKind::New { .. } | ExprKind::KNew(_) => {
                    expr_bits |= Self::NEW | Self::CALL;
                }
                ExprKind::NewArray { .. } | ExprKind::ArrayLit(_) => {
                    expr_bits |= Self::ARRAY;
                }
                ExprKind::LocalDelegate(_) => {
                    expr_bits |= Self::LOCAL_DELEGATE;
                }
                ExprKind::Field { .. } | ExprKind::ExternField { .. } => {
                    expr_bits |= Self::FIELD_OR_PROP;
                }
                ExprKind::PropertyRead { .. } => {
                    expr_bits |= Self::FIELD_OR_PROP | Self::PROP;
                }
                ExprKind::Call { .. }
                | ExprKind::KCall(_)
                | ExprKind::SynthCall { .. }
                | ExprKind::ExternCall { .. } => {
                    expr_bits |= Self::CALL;
                }
                _ => {}
            },
        );
        if w.truncated {
            Self(Self::ALL)
        } else {
            Self(stmt_bits | expr_bits)
        }
    }
}

#[allow(
    clippy::too_many_arguments,
    reason = "the state one legalise of a body reads"
)]
fn legalise_body(
    body: &mut Body,
    method: Option<MethodId>,
    view: Option<MethodView<'_>>,
    known: &Known,
    overload_cache: &RefCell<OverloadCache>,
    scope: &Scope<'_>,
    param_types: &mut BTreeMap<LocalId, JType>,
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

    if body.stmts.is_empty() {
        return changed;
    }

    // 1b. Widen single-init erased-`Object` generic-call locals that had no `check-cast` in the
    //     original DEX and are only interpolated in string templates (`var x: Any? = call()`),
    //     avoiding spurious `kotlinc` erasure `checkcast` / unboxing instructions.
    if widen_uncasted_erased_locals(body, method, scope, fuel) {
        changed = true;
    }

    // 1c. `var x = T(..)` that is assigned `null` later is a `var x: T?`: declared before any step
    //     types a use of it by the initialiser.
    if declare_reset_vars(body, fuel) {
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

    // 2.5. Shadow reassigned parameters (`val` in Kotlin, mutated by `tailrec` or R8 reuse)
    //      with a mutable `var` local initialised from the parameter.
    if shadow_reassigned_params(body, fuel) {
        changed = true;
        let _ = fill_locals(body, method, scope, fuel);
    }

    let mut shape = BodyShape::of(&body.stmts);

    // 2a. Inline immutable local copies of captured `FunctionN` locals (e.g. R8's `var f2 = f`
    //     on a `crossinline` parameter inside an anonymous `FunctionN` object), and inline
    //     single-use immediately-preceding lambda declarations (`var f = { ... }; call(f)` ->
    //     `call { ... }`).
    if inline_captured_fun_copies(body, scope, fuel) {
        changed = true;
    }
    if shape.has(BodyShape::KLAMBDA) && inline_single_use_lambdas(body, scope, fuel) {
        changed = true;
    }

    // 2a2. Attach explicit `this` receiver on unqualified Kotlin `inner class` constructions
    //      inside an instance method of the enclosing class (`Outer.Inner(1)` -> `this.Inner(1)`),
    //      and fold single-use local arrays built right before a `vararg` call.
    if shape.has(BodyShape::NEW)
        && view.is_some_and(|v| !v.kind.is_static())
        && attach_inner_ctor_this_receiver(body, scope, fuel)
    {
        changed = true;
    }
    if shape.has(BodyShape::ARRAY) && fold_local_vararg_arrays(body, scope, fuel) {
        changed = true;
        let _ = fill_locals(body, method, scope, fuel);
    }
    if crate::pass::stdlib::run_stdlib_rewrites(body, method, scope, fuel) {
        changed = true;
        let _ = fill_locals(body, method, scope, fuel);
        shape = BodyShape::of(&body.stmts);
    }

    if fuel.remaining() == 0 {
        return changed;
    }

    // Compute per-local stability facts ONCE for all subsequent passes.
    let mut stability = collect_body_stability(&body.stmts, body.locals.len(), &mut || {
        fuel.consume(1).is_ok()
    });
    if fuel.remaining() == 0 {
        return changed;
    }

    // 2b + 2c. Strip redundant casts and rewrite Kotlin facade extension / vararg calls,
    //          sharing one `Cx` + warm `memo` across both steps.
    if shape.has(BodyShape::CAST | BodyShape::CALL) {
        let body_scope = scope.with_locals(&body.locals);
        let cx = Cx::with_stability_method_and_cache(
            &body_scope,
            &body.locals,
            &stability,
            view,
            *known,
            overload_cache,
            fuel.remaining(),
        );
        if shape.has(BodyShape::CAST)
            && run_step_on_cx(&cx, &mut body.stmts, strip_redundant_casts_stmts)
        {
            changed = true;
            cx.clear_memo();
        }
        if shape.has(BodyShape::CALL)
            && run_step_on_cx(&cx, &mut body.stmts, rewrite_kotlin_calls_stmts)
        {
            changed = true;
            shape = BodyShape::of(&body.stmts);
        }
        let _ = cx.charge_to(fuel);
    }
    if shape.has(BodyShape::CALL) && rewrite_check_radix_to_string(body, scope, fuel) {
        changed = true;
    }

    // 2d. Specialise raw generic local constructors (`ArrayList()`, `Channel()`) from their
    //     consistent uses in the body, and split straight-line overwrites of an unannotated local
    //     with an incompatible type (`var x = Channel(2); ...; x = squares.iterator()`).
    if shape.has(BodyShape::CALL | BodyShape::NEW)
        && specialise_local_generics(body, method, known, scope, fuel)
    {
        changed = true;
    }
    if shape.has(BodyShape::NEW) && specialise_ctor_generics(body, known, scope, fuel) {
        changed = true;
    }
    if shape.has(BodyShape::CALL | BodyShape::KLAMBDA)
        && fix_receiver_lambda_args(body, scope, fuel)
    {
        changed = true;
    }
    if shape.has(BodyShape::LOCAL_DELEGATE) && coerce_local_delegates(body, scope, fuel) {
        changed = true;
    }
    if split_incompatible_local_overwrites(body, known, scope, fuel) {
        changed = true;
        let _ = fill_locals(body, method, scope, fuel);
        stability = collect_body_stability(&body.stmts, body.locals.len(), &mut || {
            fuel.consume(1).is_ok()
        });
    }
    let nullable_params: BTreeSet<LocalId> = match view {
        Some(v) if v.kotlin.is_none() && !v.hidden => v
            .params
            .iter()
            .map(|p| p.local)
            .filter(|l| {
                body.locals
                    .get(l.index())
                    .is_some_and(|d| d.kotlin.is_none() && !d.ty.is_primitive())
            })
            .collect(),
        _ => BTreeSet::new(),
    };
    if (shape.has(BodyShape::FIELD_OR_PROP) || !nullable_params.is_empty())
        && hoist_nullable_field_derefs(body, &nullable_params, scope, fuel)
    {
        changed = true;
        let _ = fill_locals(body, method, scope, fuel);
        stability = collect_body_stability(&body.stmts, body.locals.len(), &mut || {
            fuel.consume(1).is_ok()
        });
    }

    if fuel.remaining() == 0 {
        return changed;
    }

    // Steps 3–9, again after a round that found a local whose own type has to change.
    for _ in 0..TYPED_ROUNDS {
        let (c, retypes) = run_typed_steps(
            body,
            &mut shape,
            &stability,
            view,
            known,
            overload_cache,
            scope,
            fuel,
        );
        changed |= c;
        let mut own = BTreeMap::new();
        if retypes.is_empty()
            || !super::generic_read::retype_locals(
                body, &retypes, &stability, scope, &mut own, fuel,
            )
        {
            param_types.extend(own);
            break;
        }
        param_types.extend(own);
        changed = true;
    }
    if shape.has(BodyShape::CALL)
        && crate::pass::stdlib::rewrite_deprecated_case_calls(body, scope, fuel)
    {
        changed = true;
    }
    if shape.has(BodyShape::CALL)
        && crate::pass::stdlib::rewrite_jvm_name_facade_calls(body, scope, fuel)
    {
        changed = true;
    }

    changed
}

/// Declares the locals whose initialiser is surely non-null and that are assigned `null`, or a
/// cast that lets it through, with a nullable type. Whether there was any.
fn declare_reset_vars(body: &mut Body, fuel: &mut Fuel) -> bool {
    if fuel.consume(body.stmts.len() as u64).is_err() {
        return false;
    }
    let mut reset: BTreeSet<LocalId> = BTreeSet::new();
    let exprs = dexrs_idioms::walk::for_each_expr(&body.stmts, &mut |e| {
        if let ExprKind::Assign {
            target,
            op: None,
            value,
        } = &e.kind
        {
            let nullable = match &value.kind {
                ExprKind::Lit(Literal::Null) => true,
                ExprKind::Cast { ty, e } => !ty.is_primitive() && !cast_prints_non_null(e),
                _ => false,
            };
            if let (true, ExprKind::Local(l)) = (nullable, &target.kind) {
                reset.insert(*l);
            }
        }
    });
    if reset.is_empty() || exprs.truncated {
        return false;
    }
    let mut non_null: BTreeSet<LocalId> = BTreeSet::new();
    dexrs_idioms::walk::for_each_stmt(&body.stmts, &mut |s| {
        if let Stmt::Declare {
            local,
            init: Some(init),
        } = s
        {
            if reset.contains(local) && surely_non_null_value(init, 0) {
                non_null.insert(*local);
            }
        }
    });
    let mut changed = false;
    for l in non_null {
        if let Some(k) = body.local_mut(l).and_then(|d| d.kotlin.as_mut()) {
            changed |= declare_nullable(k);
        }
    }
    changed
}

/// Makes a local printed without a type a `T?`. Whether it was one.
pub(super) fn declare_nullable(k: &mut KLocal) -> bool {
    if k.explicit_type || matches!(k.ty.ty, JType::Prim(_)) {
        return false;
    }
    k.ty.nullable = true;
    k.ty.flexible = false;
    k.null = KNull::Nullable;
    k.explicit_type = true;
    true
}

/// The rounds [`run_typed_steps`] runs in one legalise at most.
const TYPED_ROUNDS: usize = 3;

/// Steps 3 to 9 of [`legalise_body`]. Returns whether they changed the body, and the locals whose
/// own type has to change before their uses fit.
#[allow(
    clippy::too_many_arguments,
    reason = "the parts of `legalise_body`'s state the steps read"
)]
fn run_typed_steps(
    body: &mut Body,
    shape: &mut BodyShape,
    stability: &super::flow::BodyStability,
    view: Option<MethodView<'_>>,
    known: &Known,
    overload_cache: &RefCell<OverloadCache>,
    scope: &Scope<'_>,
    fuel: &mut Fuel,
) -> (bool, Retypes) {
    let mut changed = false;
    // Steps 3–9: share a single `Cx` (and warm expression-type `memo`) across all 7 passes,
    // clearing `memo` only when a pass actually mutates the body.
    let body_scope = scope.with_locals(&body.locals);
    let cx = Cx::with_stability_method_and_cache(
        &body_scope,
        &body.locals,
        stability,
        view,
        *known,
        overload_cache,
        fuel.remaining(),
    );
    let steps: [(u16, bool, StmtFn); 7] = [
        // 3. Boxing (`Integer.valueOf(x)`, `x.intValue()`).
        (BodyShape::CALL, false, rewrite_boxing_stmts),
        // 4. Conversions (compound assignment expansion, operator & slot conversions).
        (0, false, rewrite_conversions_stmts),
        // 5. Primitive equality `!!` on boxed operand.
        (0, false, rewrite_equality_stmts),
        // 6. `!!` at dereferences of platform-valued `T?` locals and `as T?` casts.
        (0, false, rewrite_deref_not_null_stmts),
        // 7. Java property syntax (§5.6): fall back to getter/setter call when a field shadows it.
        (BodyShape::PROP, true, rewrite_java_props_stmts),
        // 8. SAM arguments (§5.6): set `sam_ctor` on ambiguous bare lambdas.
        (BodyShape::KLAMBDA, false, rewrite_sam_args_stmts),
        // 9. Overload casts (§3.3, §5.6): cast arguments where another overload would win.
        (BodyShape::CALL, false, rewrite_overload_casts_stmts),
    ];
    for (required_shape, refresh_shape, step) in steps {
        if required_shape != 0 && !shape.has(required_shape) {
            continue;
        }
        if cx.exhausted() {
            break;
        }
        if run_step_on_cx(&cx, &mut body.stmts, step) {
            changed = true;
            cx.clear_memo();
            if refresh_shape {
                *shape = BodyShape::of(&body.stmts);
            }
        }
    }
    // 6b. The generic reads that initialise the `val`s step 6 found needed as `T`.
    if cx.retain_non_null_wanted(|l| !cx.is_mutated_anywhere(l)) {
        if let Some(tested) = super::generic_read::null_tested(&body.stmts) {
            if cx.retain_non_null_wanted(|l| !tested.contains(&l))
                && run_step_on_cx(&cx, &mut body.stmts, super::generic_read::rewrite_stmts)
            {
                changed = true;
                cx.clear_memo();
                run_step_on_cx(&cx, &mut body.stmts, rewrite_deref_not_null_stmts);
            }
        }
    }
    let retypes = cx.take_retypes();
    let _ = cx.charge_to(fuel);
    (changed, retypes)
}

fn run_step_on_cx(cx: &Cx<'_, '_>, stmts: &mut [Stmt], f: StmtFn) -> bool {
    if cx.exhausted() {
        return false;
    }
    cx.clear_declared();
    let mut env = Env::empty();
    let mut mutated = Vec::new();
    let (changed, _) = f(cx, stmts, &mut env, &mut mutated, 0);
    changed
}

fn run_expr_step_on_cx(cx: &Cx<'_, '_>, expr: &mut Expr, ctx: ExprCtx<'_>, f: ExprFn) -> bool {
    if cx.exhausted() {
        return false;
    }
    cx.clear_declared();
    let mut env = Env::empty();
    let mut mutated = Vec::new();
    f(cx, expr, &mut env, ctx, &mut mutated, 0)
}

fn legalise_expr_init(
    expr: &mut Expr,
    locals: &mut Vec<LocalDecl>,
    target: Option<&KTy>,
    known: &Known,
    overload_cache: &RefCell<OverloadCache>,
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
    if fuel.remaining() == 0 {
        return changed;
    }
    let cx = Cx::with_known_and_cache(scope, locals, *known, overload_cache, fuel.remaining());
    let box_ctx = ExprCtx::Boxing(target.map_or(BoxingSlot::Preserve, boxing_slot_of));
    let before_slot: [(ExprCtx<'_>, ExprFn); 4] = [
        (ExprCtx::None, strip_redundant_casts_expr),
        (ExprCtx::None, rewrite_kotlin_calls_expr),
        (box_ctx, rewrite_boxing_expr),
        (ExprCtx::None, rewrite_conversions_expr),
    ];
    for (ctx, step) in before_slot {
        if cx.exhausted() {
            break;
        }
        if run_expr_step_on_cx(&cx, expr, ctx, step) {
            changed = true;
            cx.clear_memo();
        }
    }
    if let Some(slot) = target {
        if !cx.exhausted() {
            cx.clear_declared();
            let env = Env::empty();
            if convert_for_slot(&cx, expr, slot, &env, true) {
                changed = true;
                cx.clear_memo();
            }
        }
    }
    let after_slot: [ExprFn; 5] = [
        rewrite_equality_expr,
        rewrite_deref_not_null_expr,
        rewrite_java_props_expr,
        rewrite_sam_args_expr,
        rewrite_overload_casts_expr,
    ];
    for step in after_slot {
        if cx.exhausted() {
            break;
        }
        if run_expr_step_on_cx(&cx, expr, ExprCtx::None, step) {
            changed = true;
            cx.clear_memo();
        }
    }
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
        let types = d
            .origin
            .or(method)
            .and_then(|m| scope.facts().method(m))
            .and_then(|f| f.types.as_ref());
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

/// Widens single-init `LocalRole::Var` locals whose initializer is a non-suspend generic call
/// with JVM return type `java.lang.Object`, whose IR values contain no `CheckCast`, and whose
/// sole uses are direct string-template interpolations (`"$x"`). Printing `var x: Any? = call()`
/// prevents `kotlinc` from emitting spurious erasure `checkcast` / primitive unboxing instructions
/// that were absent from the original DEX bytecode.
fn widen_uncasted_erased_locals(
    body: &mut Body,
    method: Option<MethodId>,
    scope: &Scope<'_>,
    fuel: &mut Fuel,
) -> bool {
    struct ScanState<'a> {
        body: &'a Body,
        method: Option<MethodId>,
        scope: &'a Scope<'a>,
        obj_ty: dexrs_model::TypeId,
        candidates: BTreeSet<LocalId>,
        seen_decl: BTreeSet<LocalId>,
        non_template_or_write: BTreeSet<LocalId>,
        local_classes: BTreeSet<ClassId>,
        truncated: bool,
        nodes_visited: usize,
    }

    fn scan_stmts(
        stmts: &[Stmt],
        in_capture_scope: bool,
        st: &mut ScanState<'_>,
        fuel: &mut Fuel,
        depth: usize,
    ) {
        if st.truncated || depth > LEG_DEPTH || fuel.consume(1).is_err() {
            st.truncated = true;
            return;
        }
        st.nodes_visited = st.nodes_visited.saturating_add(1);
        let s = st.scope.program().symbols();
        for stmt in stmts {
            if st.truncated || fuel.consume(1).is_err() {
                st.truncated = true;
                return;
            }
            st.nodes_visited = st.nodes_visited.saturating_add(1);
            if matches!(stmt, Stmt::Labeled { .. }) {
                // `rewrite_stmts` wraps a single labeled body stmt in `PartMut::Stmt`.
                st.nodes_visited = st.nodes_visited.saturating_add(2);
            }
            if let Stmt::Declare { local, init } = stmt {
                if !st.seen_decl.insert(*local) {
                    st.non_template_or_write.insert(*local);
                }
                if let Some(e) = init {
                    if !in_capture_scope {
                        let receiver_is_parameterized = |recv: Option<&Expr>| -> bool {
                            recv.is_some_and(|r| {
                                matches!(&r.ty, JType::Class { args, .. } if !args.is_empty())
                                    || matches!(&r.kind, ExprKind::Local(l) if st
                                        .body
                                        .local(*l)
                                        .and_then(|d| d.kotlin.as_ref())
                                        .is_some_and(|k| !k.ty.args.is_empty()))
                            })
                        };
                        let jvm_returns_obj = match &e.kind {
                            ExprKind::Call {
                                recv,
                                target: InvokeTarget::Method(mid),
                                args,
                                ..
                            } => {
                                (!args.is_empty() || receiver_is_parameterized(recv.as_deref()))
                                    && s.get_method(*mid)
                                        .and_then(|ms| s.get_proto(ms.proto))
                                        .is_some_and(|p| p.ret == st.obj_ty)
                            }
                            ExprKind::KCall(kc) if !kc.suspend => {
                                (!kc.args.is_empty() || receiver_is_parameterized(kc.recv.as_ref()))
                                    && s.get_method(kc.target)
                                        .and_then(|ms| s.get_proto(ms.proto))
                                        .is_some_and(|p| p.ret == st.obj_ty)
                            }
                            _ => false,
                        };
                        if jvm_returns_obj {
                            if let Some(d) = st.body.local(*local) {
                                let is_narrowed_ref = matches!(d.role, LocalRole::Var)
                                    && d.kotlin.as_ref().is_none_or(|k| !k.explicit_type)
                                    && d.ty.is_reference()
                                    && !matches!(d.ty, JType::Null)
                                    && d.ty.class_id() != Some(st.obj_ty)
                                    && !d.values.is_empty();
                                if is_narrowed_ref {
                                    let no_check_cast = d
                                        .origin
                                        .or(st.method)
                                        .and_then(|m| st.scope.facts().method(m))
                                        .and_then(|f| f.ir.as_ref())
                                        .is_some_and(|ir| {
                                            d.values.iter().all(|&v| {
                                                ir.value(v).is_some_and(|val| match val.def {
                                                    dexrs_ir::Def::Inst(ii) => {
                                                        ir.inst(ii).is_some_and(|ins| {
                                                            matches!(
                                                                ins.op,
                                                                dexrs_ir::Op::Invoke { .. }
                                                            )
                                                        })
                                                    }
                                                    _ => false,
                                                })
                                            })
                                        });
                                    if no_check_cast {
                                        st.candidates.insert(*local);
                                    }
                                }
                            }
                        }
                    }
                    scan_expr(e, false, in_capture_scope, st, fuel, depth + 1);
                }
                continue;
            }
            match stmt {
                Stmt::ForEach { var, .. } | Stmt::ForIn { var, .. } => {
                    st.non_template_or_write.insert(*var);
                }
                Stmt::Try {
                    resources, catches, ..
                } => {
                    for r in resources {
                        st.non_template_or_write.insert(r.local);
                    }
                    for c in catches {
                        st.non_template_or_write.insert(c.param);
                    }
                }
                Stmt::LocalClass(cid) => {
                    st.local_classes.insert(*cid);
                }
                _ => {}
            }
            stmt.for_each_expr(|e| {
                scan_expr(e, false, in_capture_scope, st, fuel, depth + 1);
            });
            for list in stmt.child_lists() {
                scan_stmts(list, in_capture_scope, st, fuel, depth + 1);
            }
        }
    }

    fn scan_expr(
        e: &Expr,
        in_template_slot: bool,
        in_capture_scope: bool,
        st: &mut ScanState<'_>,
        fuel: &mut Fuel,
        depth: usize,
    ) {
        if st.truncated || depth > LEG_DEPTH || fuel.consume(1).is_err() {
            st.truncated = true;
            return;
        }
        st.nodes_visited = st.nodes_visited.saturating_add(1);
        match &e.kind {
            ExprKind::Local(l) => {
                if !in_template_slot || in_capture_scope {
                    st.non_template_or_write.insert(*l);
                }
            }
            ExprKind::StringTemplate(parts) => {
                for p in parts {
                    if let TemplatePart::Expr(x) = p {
                        scan_expr(x, !in_capture_scope, in_capture_scope, st, fuel, depth + 1);
                    }
                }
            }
            _ => {
                let mut child_capture = in_capture_scope;
                match &e.kind {
                    ExprKind::When(w) => {
                        if let Some(sub) = &w.subject {
                            if let Some(b) = sub.binding {
                                st.non_template_or_write.insert(b);
                            }
                        }
                    }
                    ExprKind::TryExpr { catches, .. } => {
                        for c in catches {
                            st.non_template_or_write.insert(c.param);
                        }
                    }
                    ExprKind::KLambda(_) | ExprKind::Lambda { .. } => {
                        child_capture = true;
                    }
                    ExprKind::New {
                        body: Some(cid), ..
                    } => {
                        st.local_classes.insert(*cid);
                        child_capture = true;
                    }
                    _ => {}
                }
                visit_expr_children_and_blocks(e, &mut |child| match child {
                    Child::Expr(x) => scan_expr(x, false, child_capture, st, fuel, depth + 1),
                    Child::Block(b) => {
                        scan_stmts(&b.stmts, child_capture, st, fuel, depth + 1);
                        if let Some(v) = &b.value {
                            scan_expr(v, false, child_capture, st, fuel, depth + 1);
                        }
                    }
                    Child::Stmts(ss) => {
                        scan_stmts(ss, child_capture, st, fuel, depth + 1);
                    }
                });
            }
        }
    }

    fn rewrite_stmts(
        stmts: &mut [Stmt],
        widen: &BTreeSet<LocalId>,
        obj_jty: &JType,
        fuel: &mut Fuel,
        depth: usize,
    ) {
        if depth > LEG_DEPTH || fuel.consume(1).is_err() {
            return;
        }
        for stmt in stmts {
            if fuel.consume(1).is_err() {
                return;
            }
            if let Stmt::Declare {
                local,
                init: Some(e),
            } = stmt
            {
                if widen.contains(local) {
                    e.ty = obj_jty.clone();
                }
            }
            dexrs_idioms::walk::stmt_parts_mut(stmt, &mut |part| match part {
                dexrs_idioms::walk::PartMut::Expr(e) => {
                    rewrite_expr(e, widen, obj_jty, fuel, depth + 1);
                }
                dexrs_idioms::walk::PartMut::Stmt(s2) => {
                    rewrite_stmts(std::slice::from_mut(s2), widen, obj_jty, fuel, depth + 1);
                }
                dexrs_idioms::walk::PartMut::Stmts(ss) => {
                    rewrite_stmts(ss, widen, obj_jty, fuel, depth + 1);
                }
            });
        }
    }

    fn rewrite_expr(
        e: &mut Expr,
        widen: &BTreeSet<LocalId>,
        obj_jty: &JType,
        fuel: &mut Fuel,
        depth: usize,
    ) {
        if depth > LEG_DEPTH || fuel.consume(1).is_err() {
            return;
        }
        if let ExprKind::Local(l) = &e.kind {
            if widen.contains(l) {
                e.ty = obj_jty.clone();
            }
            return;
        }
        dexrs_idioms::walk::expr_parts_mut(e, &mut |part| match part {
            dexrs_idioms::walk::PartMut::Expr(x) => {
                rewrite_expr(x, widen, obj_jty, fuel, depth + 1);
            }
            dexrs_idioms::walk::PartMut::Stmt(s2) => {
                rewrite_stmts(std::slice::from_mut(s2), widen, obj_jty, fuel, depth + 1);
            }
            dexrs_idioms::walk::PartMut::Stmts(ss) => {
                rewrite_stmts(ss, widen, obj_jty, fuel, depth + 1);
            }
        });
    }

    if fuel.remaining() == 0 {
        return false;
    }
    let obj_ty = scope.program().object_type();
    let mut state = ScanState {
        body,
        method,
        scope,
        obj_ty,
        candidates: BTreeSet::new(),
        seen_decl: BTreeSet::new(),
        non_template_or_write: BTreeSet::new(),
        local_classes: BTreeSet::new(),
        truncated: false,
        nodes_visited: 0,
    };
    scan_stmts(&body.stmts, false, &mut state, fuel, 0);
    if state.truncated || fuel.remaining() == 0 || state.candidates.is_empty() {
        return false;
    }

    let ScanState {
        candidates,
        non_template_or_write,
        local_classes,
        nodes_visited,
        ..
    } = state;
    let mut widen: BTreeSet<LocalId> = candidates
        .into_iter()
        .filter(|l| !non_template_or_write.contains(l))
        .collect();
    if widen.is_empty() {
        return false;
    }
    if !local_classes.is_empty() {
        let ok = CLASS_CAPTURED_LOCALS.with(|m| {
            let borrow = m.borrow();
            let Some(map) = borrow.as_ref() else {
                return false;
            };
            for cid in &local_classes {
                let Some(caps) = map.get(cid) else {
                    return false;
                };
                for cap in caps {
                    widen.remove(cap);
                }
            }
            true
        });
        if !ok || widen.is_empty() {
            return false;
        }
    }
    if fuel.remaining() <= u64::try_from(nodes_visited.saturating_add(16)).unwrap_or(u64::MAX) {
        return false;
    }

    let obj_jty = JType::class(obj_ty);
    for &l in &widen {
        if let Some(d) = body.locals.get_mut(l.index()) {
            d.ty = obj_jty.clone();
            d.kotlin = Some(KLocal {
                ty: KType::nullable(obj_jty.clone()),
                null: KNull::Nullable,
                explicit_type: true,
            });
        }
    }
    rewrite_stmts(&mut body.stmts, &widen, &obj_jty, fuel, 0);
    true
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
                    Some(e)
                        if matches!(
                            e.kind,
                            ExprKind::Lit(Literal::Null) | ExprKind::LocalDelegate(_)
                        ) =>
                    {
                        true
                    }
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
pub(super) enum ExprCtx<'a> {
    None,
    Boxing(BoxingSlot),
    SafeRecv(&'a KTy),
    /// Inside an assignment target (`target = value`) where `value` is NOT pure, so a dereference
    /// on `target`'s receiver cannot eagerly throw `NPE` via `!!` before `value` is evaluated.
    ImpureAssignTarget,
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

    const fn impure_assign_target(self) -> bool {
        matches!(self, Self::ImpureAssignTarget)
    }
}

/// What slot surrounds an expression during boxing/unboxing legalisation (`docs/KOTLIN.md` §3.3).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum BoxingSlot {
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
    let redundant_typevar_cast = if let ExprKind::Cast { ty, e: inner } = &e.kind {
        if !ty.is_primitive() && !matches!(inner.kind, ExprKind::Lit(Literal::Null)) {
            let inner_ty = cx.ty(inner, env);
            if let (JType::TypeVar { name, .. }, JType::Class { .. }) = (&inner_ty.ty, ty) {
                inner_ty.null == Null::NotNull
                    && matches!(
                        inner.kind,
                        ExprKind::Call { .. }
                            | ExprKind::KCall(_)
                            | ExprKind::Field { .. }
                            | ExprKind::ArrayIndex { .. }
                    )
                    && jtype_id(cx.program(), &cx.known, ty, false).is_some_and(|dst_id| {
                        dst_id != cx.known.object && type_var_has_upper_bound(cx, name, dst_id)
                    })
            } else {
                false
            }
        } else {
            false
        }
    } else {
        false
    };
    let redundant = !redundant_typevar_cast
        && if let ExprKind::Cast { ty, e: inner } = &e.kind {
            if ty.is_primitive() || matches!(inner.kind, ExprKind::Lit(Literal::Null)) {
                false
            } else {
                let inner_ty = cx.ty(inner, env);
                if matches!(inner_ty.ty, JType::Null) {
                    false
                } else if inner_ty.prim_kind().is_some() {
                    // Boxed primitive widening upcast (`num as Comparable`): stripping it lets
                    // generic constructors (`Box<Int>(num)`) see `Int` instead of `Comparable<Any?>`.
                    // Only on locals (never on erased `Object`-returning calls like `it.next() as Number`).
                    matches!(inner.kind, ExprKind::Local(_))
                        && matches!(inner.ty, JType::Class { .. })
                        && jtype_id(cx.program(), &cx.known, ty, false).is_some_and(|dst_id| {
                            cx.program().symbols().type_desc(dst_id) == "Ljava/lang/Comparable;"
                        })
                } else {
                    match (&inner_ty.ty, ty) {
                        (JType::TypeVar { name: a, .. }, JType::TypeVar { name: b, .. }) => a == b,
                        (JType::Class { .. }, JType::Class { .. }) => {
                            match (
                                jtype_id(cx.program(), &cx.known, &inner_ty.ty, false),
                                jtype_id(cx.program(), &cx.known, ty, false),
                            ) {
                                (Some(src_id), Some(dst_id)) if dst_id != cx.known.object => {
                                    let is_sub = src_id == dst_id
                                        || cx.program().is_subtype(src_id, dst_id) == Subtype::Yes
                                        || is_library_subtype(cx, src_id, dst_id);
                                    is_sub && !extends_with_nothing_arg(cx, src_id, dst_id)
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
    if redundant_typevar_cast {
        if let ExprKind::Cast { ty, e: mut inner } =
            std::mem::replace(&mut e.kind, ExprKind::Lit(Literal::Null))
        {
            // Preserve the cast's erased upper-bound JVM type on `inner.ty` so V2's
            // `maybe_erasure_cast` emits the exact same `CheckCast(Bound)` while kotlinc sees the
            // uncast `TypeVar` (`f.invoke(this.value)` of type `R`).
            inner.ty = ty;
            *e = *inner;
            cx.clear_memo();
            changed = true;
        }
    } else if redundant {
        if let ExprKind::Cast { e: inner, .. } =
            std::mem::replace(&mut e.kind, ExprKind::Lit(Literal::Null))
        {
            *e = *inner;
            cx.clear_memo();
            changed = true;
        }
    } else if let ExprKind::Cast { ty, e: inner } = &e.kind {
        if !ty.is_primitive() && cx.ty(inner, env).null == Null::NotNull {
            if let ExprKind::Cast { ty, e: inner } =
                std::mem::replace(&mut e.kind, ExprKind::Lit(Literal::Null))
            {
                e.kind = ExprKind::NotNullCast { ty, e: inner };
                cx.clear_memo();
                changed = true;
            }
        }
    }
    if parameterize_raw_projected_cast(cx, e, env) {
        cx.clear_memo();
        changed = true;
    }
    changed
}

/// Returns `true` when `src_id` is a Kotlin class extending `dst_id` with a `kotlin/Nothing` type
/// argument (e.g. `object None : Maybe<Nothing>()`): stripping `None as Maybe` narrows `Maybe<*>`
/// to `Maybe<Nothing>` and breaks calls taking `@UnsafeVariance T` like `none.orElse(9)`.
fn extends_with_nothing_arg(
    cx: &Cx<'_, '_>,
    src_id: dexrs_model::TypeId,
    dst_id: dexrs_model::TypeId,
) -> bool {
    let Some(planned) = cx
        .scope
        .facts()
        .plan
        .kotlin()
        .and_then(|k| k.as_any().downcast_ref::<crate::plan::KotlinPlanned>())
    else {
        return false;
    };
    let program = cx.program();
    let s = program.symbols();
    let dst_desc = s.type_desc(dst_id);
    let kc = program
        .class(src_id)
        .and_then(|c| planned.program.metadata(c.id))
        .or_else(|| planned.program.library().metadata(src_id))
        .and_then(|m| match &m.metadata {
            crate::metadata::KotlinMetadata::Class(kc) => Some(kc),
            _ => None,
        });
    let Some(kc) = kc else {
        return false;
    };
    kc.supertypes.iter().any(|st| {
        if let crate::km::KmClassifier::Class(name) = &st.classifier {
            let (d, _) = crate::pass::metadata::km_ast::kotlin_class_to_jvm(name);
            d == dst_desc
                && st.arguments.iter().any(|arg| {
                    matches!(
                        arg,
                        crate::km::KmTypeProjection::Type { type_, .. }
                            if matches!(&type_.classifier, crate::km::KmClassifier::Class(n) if n == "kotlin/Nothing")
                    )
                })
        } else {
            false
        }
    })
}

/// Returns `true` when type variable `tv_name` in the enclosing Kotlin method or class declares a
/// non-null upper bound that is equal to or a subtype of `dst_id` (e.g. `R : Comparable<R>`
/// casting to `Comparable`).
fn type_var_has_upper_bound(cx: &Cx<'_, '_>, tv_name: &str, dst_id: dexrs_model::TypeId) -> bool {
    let program = cx.program();
    if let Some(kf) = cx.method.and_then(|m| m.kotlin) {
        if let Some(tp) = kf.type_params.iter().find(|tp| &*tp.name == tv_name) {
            return tp.bounds.iter().any(|b| {
                !b.nullable
                    && b.ty.class_id().is_some_and(|bid| {
                        bid == dst_id
                            || program.is_subtype(bid, dst_id) == Subtype::Yes
                            || is_library_subtype(cx, bid, dst_id)
                    })
            });
        }
    }
    let Some(planned) = cx
        .scope
        .facts()
        .plan
        .kotlin()
        .and_then(|k| k.as_any().downcast_ref::<crate::plan::KotlinPlanned>())
    else {
        return false;
    };
    let s = program.symbols();
    let check_km_tps = |tps: &[crate::km::KmTypeParameter]| -> Option<bool> {
        let tp = tps.iter().find(|tp| tp.name == tv_name)?;
        Some(tp.upper_bounds.iter().any(|ub| {
            !ub.is_nullable()
                && match &ub.classifier {
                    crate::km::KmClassifier::Class(cname) => {
                        let (desc, _) = crate::pass::metadata::km_ast::kotlin_class_to_jvm(cname);
                        s.lookup_type(&desc).is_some_and(|bid| {
                            bid == dst_id
                                || program.is_subtype(bid, dst_id) == Subtype::Yes
                                || is_library_subtype(cx, bid, dst_id)
                        })
                    }
                    _ => false,
                }
        }))
    };
    if let Some(mid) = cx.method.map(|m| m.id) {
        if let Some(kf) = planned
            .program
            .decl_of_method(mid)
            .and_then(|d| planned.program.index().function(d))
        {
            if let Some(found) = check_km_tps(&kf.type_parameters) {
                return found;
            }
        }
    }
    if let Some(cid) = program.class_id(cx.scope.class()) {
        if let Some(crate::metadata::KotlinMetadata::Class(kc)) =
            planned.program.metadata(cid).map(|m| &m.metadata)
        {
            if let Some(found) = check_km_tps(&kc.type_parameters) {
                return found;
            }
        }
    }
    false
}

/// Builds a `JTypeArg` printing as `Any?` in Kotlin (`kt_type_arg(Type(Wildcard(Any))) -> Any?`).
fn any_nullable_jtype_arg() -> JTypeArg {
    JTypeArg::Type(JType::Wildcard(Box::new(JTypeArg::Any)))
}

/// If `ty` is raw `Comparable` or raw `FunctionN` (`N >= 1`), returns the parameterized `JType`
/// (`Comparable<Any?>` or `FunctionN<Any?, ..., Any?>`, printing as `(Any?, ...) -> Any?`) so
/// invoking `.compareTo(...)` or `.invoke(...)` does not trigger Kotlin's `MEMBER_PROJECTED_OUT`.
fn parameterize_raw_projected_jtype(program: &dexrs_model::Program<'_>, ty: &mut JType) -> bool {
    let JType::Class {
        ty: tid,
        args,
        outer: None,
    } = ty
    else {
        return false;
    };
    if !args.is_empty() {
        return false;
    }
    let desc = program.symbols().type_desc(*tid);
    if desc == "Ljava/lang/Comparable;" {
        *args = vec![any_nullable_jtype_arg()];
        return true;
    }
    if let Some(arity) = desc
        .strip_prefix("Lkotlin/jvm/functions/Function")
        .and_then(|r| r.strip_suffix(';'))
        .and_then(|r| r.parse::<usize>().ok())
        .filter(|&n| n >= 1)
    {
        *args = vec![any_nullable_jtype_arg(); arity + 1];
        return true;
    }
    false
}

fn parameterize_raw_projected_cast(cx: &Cx<'_, '_>, e: &mut Expr, env: &Env) -> bool {
    let program = cx.program();
    let s = program.symbols();
    let updated = match &mut e.kind {
        ExprKind::Cast { ty, e: inner } | ExprKind::NotNullCast { ty, e: inner } => {
            if let JType::Class {
                ty: tid,
                args,
                outer: None,
            } = ty
            {
                if args.is_empty() {
                    if s.type_desc(*tid) == "Ljava/lang/Comparable;" {
                        *args = vec![any_nullable_jtype_arg()];
                        true
                    } else if let Some(src_id) =
                        jtype_id(program, &cx.known, &cx.ty(inner, env).ty, false)
                    {
                        if extends_with_nothing_arg(cx, src_id, *tid) {
                            let arity = program
                                .class(*tid)
                                .and_then(|c| {
                                    cx.scope
                                        .facts()
                                        .plan
                                        .kotlin()
                                        .and_then(|k| {
                                            k.as_any().downcast_ref::<crate::plan::KotlinPlanned>()
                                        })
                                        .and_then(|p| p.program.metadata(c.id))
                                })
                                .and_then(|m| match &m.metadata {
                                    crate::metadata::KotlinMetadata::Class(kc) => {
                                        Some(kc.type_parameters.len())
                                    }
                                    _ => None,
                                })
                                .unwrap_or(0);
                            if arity > 0 {
                                *args = vec![any_nullable_jtype_arg(); arity];
                                true
                            } else {
                                false
                            }
                        } else {
                            false
                        }
                    } else {
                        false
                    }
                } else {
                    false
                }
            } else {
                false
            }
        }
        _ => false,
    };
    if updated {
        if let ExprKind::Cast { ty, .. } | ExprKind::NotNullCast { ty, .. } = &e.kind {
            e.ty = ty.clone();
        }
    }
    updated
}

/// Returns `true` when `l` is declared in Kotlin with a typed function type (`(P...) -> R`) or
/// parameterized generic arguments so its printed Kotlin type is not star-projected.
fn local_is_typed_generic_or_fun(cx: &Cx<'_, '_>, l: LocalId) -> bool {
    if let Some(d) = cx.locals.get(l.index()) {
        if let Some(kl) = &d.kotlin {
            if kl.ty.fun_type.is_some()
                || !kl.ty.args.is_empty()
                || matches!(kl.ty.ty, JType::TypeVar { .. })
            {
                return true;
            }
        }
        if matches!(&d.ty, JType::Class { args, .. } if !args.is_empty())
            || matches!(d.ty, JType::TypeVar { .. })
        {
            return true;
        }
    }
    if let Some(kf) = cx.method.and_then(|m| m.kotlin) {
        if kf.receiver_local == Some(l) {
            if let Some(rec) = &kf.receiver {
                return rec.fun_type.is_some()
                    || !rec.args.is_empty()
                    || matches!(rec.ty, JType::TypeVar { .. });
            }
        }
        if let Some(kp) = kf.params.iter().find(|p| p.local == l) {
            return kp.ty.fun_type.is_some()
                || !kp.ty.args.is_empty()
                || matches!(kp.ty.ty, JType::TypeVar { .. });
        }
    }
    false
}

/// Wraps a dereferenceable receiver `r` whose Kotlin type prints as star-projected raw
/// `FunctionN<*, ...>` (`N >= 1`) or `Comparable<*>` in `as (Any?, ...) -> Any?` / `as Comparable<Any?>`
/// at an `.invoke(...)` / `.compareTo(...)` call so kotlinc does not reject it with
/// `MEMBER_PROJECTED_OUT`. Since `r`'s JVM type already matches `msym.class`, the cast is an
/// identity `check-cast` that V2 canonicalises away.
fn maybe_cast_raw_projected_recv(
    cx: &Cx<'_, '_>,
    r: &mut Expr,
    m: MethodId,
    env: &Env,
    expr_prov: Option<dexrs_ast::Provenance>,
    pure_args: bool,
) -> bool {
    let program = cx.program();
    let s = program.symbols();
    let Some(msym) = s.get_method(m) else {
        return false;
    };
    let Some(mname) = s.get_string(msym.name) else {
        return false;
    };
    let owner_desc = s.type_desc(msym.class);
    let is_projected_target = (mname == "invoke"
        && owner_desc
            .strip_prefix("Lkotlin/jvm/functions/Function")
            .and_then(|rest| rest.strip_suffix(';'))
            .and_then(|rest| rest.parse::<usize>().ok())
            .is_some_and(|n| n >= 1))
        || (mname == "compareTo" && owner_desc == "Ljava/lang/Comparable;");
    if !is_projected_target {
        return false;
    }
    let mut cast_ty = JType::class(msym.class);
    if !parameterize_raw_projected_jtype(program, &mut cast_ty) {
        return false;
    }
    let rty = cx.ty(r, env);
    if !rty.null.dereferenceable() {
        return false;
    }
    // Check that `r`'s printed Kotlin type is actually raw `msym.class` (empty `args`).
    let is_raw_owner = matches!(
        &rty.ty,
        JType::Class { ty, args, outer: None } if *ty == msym.class && args.is_empty()
    );
    if !is_raw_owner {
        return false;
    }
    // Peel `NotNull` wrappers to see if the inner expression is already typed, already cast, or
    // a raw `Cast`/`NotNullCast` to `msym.class` that we can parameterize in place!
    let mut cur_mut: &mut Expr = r;
    for _ in 0..4 {
        match cur_mut.kind {
            ExprKind::NotNull(_) => {
                let ExprKind::NotNull(inner) = &mut cur_mut.kind else {
                    unreachable!()
                };
                cur_mut = inner;
            }
            _ => break,
        }
    }
    match &mut cur_mut.kind {
        ExprKind::Cast {
            ty:
                JType::Class {
                    ty,
                    args,
                    outer: None,
                },
            ..
        }
        | ExprKind::NotNullCast {
            ty:
                JType::Class {
                    ty,
                    args,
                    outer: None,
                },
            ..
        } => {
            if !args.is_empty() {
                return false;
            }
            if *ty == msym.class {
                if let JType::Class { args: new_args, .. } = cast_ty {
                    *args = new_args;
                    if let ExprKind::Cast { ty: updated, .. }
                    | ExprKind::NotNullCast { ty: updated, .. } = &cur_mut.kind
                    {
                        cur_mut.ty = updated.clone();
                    }
                    cx.clear_memo();
                    return true;
                }
            }
            return false;
        }
        ExprKind::Local(l) if local_is_typed_generic_or_fun(cx, *l) => return false,
        ExprKind::PropertyRead {
            prop: PropRef::Kotlin(_),
            ..
        } => return false,
        _ => {}
    }
    if rty.null != Null::NotNull
        && !pure_args
        && !expr_proven_non_null(cx, r, expr_prov, Some(0), false)
    {
        return false;
    }
    let prov = r.prov;
    let inner = std::mem::replace(r, Expr::lit(Literal::Null, JType::Null));
    *r = Expr {
        kind: ExprKind::NotNullCast {
            ty: cast_ty.clone(),
            e: Box::new(inner),
        },
        ty: cast_ty,
        prov,
    };
    cx.clear_memo();
    true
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

    // 0a. Any `vararg` call or constructor (Java or Kotlin, static or instance) called with a
    //     fresh array literal (or kotlinc's spread copy of one, `Arrays.copyOf(arrayOf(a, b), 2)`)
    //     passes the elements directly: `f(x, arrayOf(a, b))` -> `f(x, a, b)`.
    match &mut e.kind {
        ExprKind::Call {
            target: InvokeTarget::Method(m),
            args,
            type_args,
            ..
        } => {
            let elem = type_args
                .is_empty()
                .then(|| vararg_type_arg(cx, *m, args.last(), env))
                .flatten();
            if splice_vararg_literal(cx, *m, args) {
                type_args.extend(elem);
                changed = true;
            }
        }
        ExprKind::New {
            ctor: Some(m),
            args,
            ..
        } => {
            if splice_vararg_literal(cx, *m, args) {
                changed = true;
            }
        }
        _ => {}
    }

    // 0a2. Rewrite a `Call` to a Kotlin function with a **non-trailing** `vararg` parameter
    //      (e.g. `fun sum(vararg xs: Int, scale: Int = 1)` called as `sum(arr, 2)`) into a
    //      `KCall` naming every parameter after `vararg` (`sum(arr, scale = 2)`), so Kotlin
    //      parses trailing arguments as named parameters rather than extra vararg elements and
    //      Step 6 spreads `arr` (`sum(*arr, scale = 2)`).
    if let ExprKind::Call {
        target: InvokeTarget::Method(m),
        args,
        ..
    } = &e.kind
    {
        let mid = *m;
        let kf = if let Some(d) = kp.decl_of_method(mid) {
            cx.scope
                .facts()
                .plan
                .unit_of(d.class)
                .is_some_and(|u| ku.is_kotlin_unit(u))
                .then(|| kp.index().function(d))
                .flatten()
        } else {
            kp.library()
                .method(mid)
                .and_then(|d| kp.library().function(d))
        };
        if let Some(kf) = kf {
            if kf.receiver_parameter_type.is_none()
                && kf.context_parameters.is_empty()
                && args.len() == kf.value_parameters.len()
            {
                if let Some(vi) = kf
                    .value_parameters
                    .iter()
                    .position(|vp| vp.vararg_element_type.is_some())
                {
                    if vi + 1 < kf.value_parameters.len()
                        && kf.value_parameters.get((vi + 1)..).is_some_and(|rest| {
                            let mut seen: BTreeSet<&str> = kf
                                .value_parameters
                                .get(..=vi)
                                .into_iter()
                                .flatten()
                                .map(|vp| vp.name.as_str())
                                .filter(|n| !n.is_empty())
                                .collect();
                            rest.iter().all(|vp| {
                                dexrs_ast::is_kotlin_identifier(&vp.name)
                                    && seen.insert(vp.name.as_str())
                            })
                        })
                    {
                        let old = std::mem::replace(&mut e.kind, ExprKind::Lit(Literal::Null));
                        if let ExprKind::Call {
                            recv,
                            kind,
                            args: call_args,
                            ..
                        } = old
                        {
                            let kargs: Vec<KArg> = call_args
                                .into_iter()
                                .enumerate()
                                .map(|(i, value)| {
                                    let name = (i > vi).then(|| {
                                        kf.value_parameters.get(i).map(|vp| vp.name.as_str().into())
                                    });
                                    KArg {
                                        name: name.flatten(),
                                        value,
                                        param: u32::try_from(i).unwrap_or(u32::MAX),
                                    }
                                })
                                .collect();
                            e.kind = ExprKind::KCall(Box::new(dexrs_ast::KCall {
                                recv: recv.map(|b| *b),
                                target: mid,
                                kind,
                                args: kargs,
                                suspend: false,
                                composable: false,
                                default: None,
                            }));
                            cx.clear_memo();
                            return true;
                        }
                    }
                }
            }
        }
    }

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
    //     valid Kotlin identifier in `kotlin.collections` / `kotlin.sequences` (e.g.
    //     `CollectionsKt.sumOfInt(xs)` / `SequencesKt.sumOfInt(seq)` -> `xs.sum()`).
    if args.len() == 1
        && matches!(
            mname,
            "sumOfInt" | "sumOfLong" | "sumOfFloat" | "sumOfDouble" | "sumOfByte" | "sumOfShort"
        )
        && matches!(
            s.type_desc(msym.class),
            "Lkotlin/collections/CollectionsKt;" | "Lkotlin/sequences/SequencesKt;"
        )
    {
        let recv = args.remove(0);
        e.kind = ExprKind::SynthCall {
            class: cx.scope.class(),
            recv: Some(Box::new(recv)),
            name: "sum".into(),
            type_args: Vec::new(),
            args: Vec::new(),
        };
        cx.clear_memo();
        return true;
    }

    // 0c. Rewrite `@PublishedApi internal` `CollectionsKt.collectionSizeOrDefault(it, default)`
    //     (inlined by kotlinc for `.map {}` / `.flatMap {}`) into its exact Kotlin body:
    //     `default` for known final non-`Collection` iterables (`IntRange`, `LongRange`, ...),
    //     `it.size` for `Collection` subtypes, or `if (it is Collection<*>) it.size else default`.
    if args.len() == 2
        && mname == "collectionSizeOrDefault"
        && s.type_desc(msym.class) == "Lkotlin/collections/CollectionsKt;"
        && matches!(args.first().map(|a| &a.kind), Some(ExprKind::Local(_)))
        // The default must be a constant (all kotlinc's lowering passes): the rewrite does not
        // evaluate it on every path. The receiver must be non-null in Kotlin's typing: the
        // original's `checkNotNullParameter(it, "<this>")` is dropped.
        && matches!(args.get(1).map(|a| &a.kind), Some(ExprKind::Lit(Literal::Int(_))))
        && args.first().is_some_and(|a| {
            cx.ty(a, env).null == Null::NotNull
                || expr_proven_non_null(cx, a, e.prov, Some(0), false)
        })
    {
        if let Some(coll_ty) = s.lookup_type("Ljava/util/Collection;") {
            let recv_kty = args
                .first()
                .map_or_else(|| KTy::unknown(JType::Null), |a| cx.ty(a, env));
            let def_arg = args.remove(1);
            let recv = args.remove(0);
            let prov = e.prov;
            let recv_desc = recv_kty.ty.class_id().map(|t| s.type_desc(t));
            let is_final_non_coll = matches!(
                recv_desc,
                Some(
                    "Lkotlin/ranges/IntRange;"
                        | "Lkotlin/ranges/LongRange;"
                        | "Lkotlin/ranges/CharRange;"
                        | "Lkotlin/ranges/IntProgression;"
                        | "Lkotlin/ranges/LongProgression;"
                        | "Lkotlin/ranges/CharProgression;"
                )
            );
            if is_final_non_coll {
                *e = def_arg;
                cx.clear_memo();
                return true;
            }
            let size_expr = if let Some(size_m) = s
                .lookup_proto_desc("()I")
                .and_then(|p| s.lookup_method(coll_ty, "size", p))
            {
                Expr::new(
                    ExprKind::Call {
                        recv: Some(Box::new(recv.clone())),
                        target: InvokeTarget::Method(size_m),
                        kind: InvokeKind::Interface,
                        type_args: Vec::new(),
                        args: Vec::new(),
                    },
                    JType::INT,
                    prov,
                )
            } else {
                Expr::new(
                    ExprKind::SynthCall {
                        class: coll_ty,
                        recv: Some(Box::new(recv.clone())),
                        name: "count".into(),
                        type_args: Vec::new(),
                        args: Vec::new(),
                    },
                    JType::INT,
                    prov,
                )
            };
            let is_coll = recv_kty.ty.class_id().is_some_and(|rt| {
                super::kty::fits(
                    program,
                    &cx.known,
                    &KTy::new(JType::class(rt), Null::NotNull),
                    &KTy::new(JType::class(coll_ty), Null::NotNull),
                ) == super::kty::Fit::Yes
            });
            if is_coll {
                *e = size_expr;
                cx.clear_memo();
                return true;
            }
            let cond = Expr::new(
                ExprKind::InstanceOf {
                    e: Box::new(recv),
                    ty: JType::class(coll_ty),
                },
                JType::BOOLEAN,
                prov,
            );
            e.kind = ExprKind::IfExpr {
                cond: Box::new(cond),
                then: Box::new(dexrs_ast::KBlock {
                    stmts: Vec::new(),
                    value: Some(Box::new(size_expr)),
                }),
                else_: Box::new(dexrs_ast::KBlock {
                    stmts: Vec::new(),
                    value: Some(Box::new(def_arg)),
                }),
            };
            cx.clear_memo();
            return true;
        }
    }

    // 0d. Rewrite `@JvmStatic` property getters on library Kotlin `object`s (e.g.
    //     `Dispatchers.getDefault()` -> `Dispatchers.Default`, `Dispatchers.getIO()` -> `Dispatchers.IO`).
    if args.is_empty() && !mname.is_empty() {
        if let Some(crate::metadata::KotlinMetadata::Class(kc)) =
            kp.library().metadata(msym.class).map(|m| &m.metadata)
        {
            if kc.flags.kind() == Some(crate::km::KmClassKind::Object) {
                let mdesc = s.proto_descriptor(msym.proto);
                if let Some(prop) = kc.properties.iter().find(|p| {
                    p.receiver_parameter_type.is_none()
                        && p.getter_signature
                            .as_ref()
                            .is_some_and(|sg| sg.name == mname && sg.descriptor == mdesc)
                }) {
                    let ret_desc = s
                        .get_proto(msym.proto)
                        .map_or("Ljava/lang/Object;", |pr| s.type_desc(pr.ret));
                    e.kind = ExprKind::ExternField {
                        class: msym.class,
                        name: prop.name.clone().into_boxed_str(),
                        descriptor: ret_desc.into(),
                    };
                    cx.clear_memo();
                    return true;
                }
            }
        }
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
            } => {
                elems.len() >= 2
                    || (elems.len() == 1
                        && is_known_stdlib_vararg
                        && elems.first().is_some_and(|only| {
                            !matches!(only.ty, JType::Array(_) | JType::Null)
                                && !matches!(only.kind, ExprKind::Lit(Literal::Null))
                        }))
            }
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
                        cx.clear_memo();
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
                        | crate::metadata::KotlinMetadata::MultiFileClassFacade(_)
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
            if (!pkg.is_empty() || pkg == cur_pkg) && kf.name == mname {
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
                cx.clear_memo();
                return true;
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

    // Special case: `Pair.copy$default(p, a, b, mask, null)` and
    // `Triple.copy$default(t, a, b, c, mask, null)` -> `p.copy(...)` / `t.copy(...)`,
    // substituting `p.first` / `p.second` / `t.third` for omitted components when `p` is a
    // local and every kept argument is pure (so evaluation order is 100% identical).
    if base_name == "copy"
        && matches!(
            (owner_desc, value_count),
            ("Lkotlin/Pair;", 2) | ("Lkotlin/Triple;", 3)
        )
        && args
            .first()
            .is_some_and(|r| matches!(r.kind, ExprKind::Local(_)))
    {
        let comp_getters: &[&str] = if value_count == 2 {
            &["getFirst", "getSecond"]
        } else {
            &["getFirst", "getSecond", "getThird"]
        };
        let all_ok = (0..value_count).all(|i| {
            let bit = 1i32 << i;
            if (mask & bit) != 0 {
                args.get(1 + i).is_some_and(|a| {
                    matches!(
                        a.kind,
                        ExprKind::Lit(Literal::Null | Literal::Int(0) | Literal::Bool(false))
                    )
                })
            } else {
                args.get(1 + i).is_some_and(is_pure_sibling_arg)
            }
        });
        if all_ok {
            let getter_mids: Option<Vec<MethodId>> =
                s.lookup_proto_desc("()Ljava/lang/Object;").and_then(|pr| {
                    comp_getters
                        .iter()
                        .map(|g| s.lookup_method(owner_ty, g, pr))
                        .collect()
                });
            if let Some(mids) = getter_mids {
                let mut taken = std::mem::take(args);
                taken.truncate(1 + value_count);
                let recv = taken.remove(0);
                let mut out_args = Vec::with_capacity(value_count);
                for (i, arg) in taken.into_iter().enumerate() {
                    if (mask & (1i32 << i)) != 0 {
                        let Some(&getter_m) = mids.get(i) else {
                            return false;
                        };
                        let prop_read = Expr::new(
                            ExprKind::PropertyRead {
                                recv: Some(Box::new(recv.clone())),
                                prop: PropRef::JavaGetter {
                                    get: getter_m,
                                    set: None,
                                },
                            },
                            JType::class(cx.known.object),
                            e.prov,
                        );
                        out_args.push(prop_read);
                    } else {
                        out_args.push(arg);
                    }
                }
                e.kind = ExprKind::SynthCall {
                    class: owner_ty,
                    recv: Some(Box::new(recv)),
                    name: "copy".into(),
                    type_args: Vec::new(),
                    args: out_args,
                };
                cx.clear_memo();
                return true;
            }
        }
    }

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
        cx.clear_memo();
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
            | "windowed"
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
    cx.clear_memo();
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
        } if !matches!(init.kind, ExprKind::LocalDelegate(_)) => {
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
            let params = cx.kcall_params_of(kc);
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
        } if !matches!(init.kind, ExprKind::LocalDelegate(_)) => {
            let allow_lit_adapt = cx
                .locals
                .get(local.index())
                .and_then(|d| d.kotlin.as_ref())
                .is_some_and(|kl| kl.explicit_type);
            // `var i = 0.toByte()` for an `int` variable would make it a `Byte`, and every later
            // `i = i + n` a truncation.
            let own = cx
                .locals
                .get(local.index())
                .filter(|_| cx.is_mutated_anywhere(*local))
                .and_then(|d| d.ty.prim());
            let slot = own.map_or_else(|| cx.local_type(*local), KTy::prim);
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
            if let Some(params) = cx.kcall_params_of(kc) {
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

pub(super) fn wrap_not_null(cx: &Cx<'_, '_>, e: &mut Expr) {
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
        ExprKind::Call {
            target: InvokeTarget::Method(mid),
            ..
        } => {
            STATIC_JVM_METHODS.with(|s| s.borrow().contains(mid))
                || super::typing::find_method(cx.scope, *mid).is_some_and(|ast_m| {
                    ast_m.hidden.is_none() && ast_m.kotlin.is_none() && ast_m.access.is_static()
                })
        }
        _ => false,
    }
}

std::thread_local! {
    static NON_NULL_HELPERS: std::cell::RefCell<BTreeSet<MethodId>> =
        const { std::cell::RefCell::new(BTreeSet::new()) };
    static STATIC_JVM_METHODS: std::cell::RefCell<BTreeSet<MethodId>> =
        const { std::cell::RefCell::new(BTreeSet::new()) };
    static JVM_TYPES: std::cell::RefCell<JvmTypes> = const { std::cell::RefCell::new(JvmTypes {
        fields: BTreeMap::new(),
        params: BTreeSet::new(),
        returns: BTreeSet::new(),
        checked: BTreeSet::new(),
    }) };
    static FOLDED_OR_KOTLIN_METHODS: std::cell::RefCell<BTreeSet<MethodId>> =
        const { std::cell::RefCell::new(BTreeSet::new()) };
    static CLASS_CAPTURED_LOCALS: std::cell::RefCell<Option<BTreeMap<ClassId, BTreeSet<LocalId>>>> =
        const { std::cell::RefCell::new(None) };
    static CTOR_PARAM_JTYPES: std::cell::RefCell<BTreeMap<MethodId, Vec<JType>>> =
        const { std::cell::RefCell::new(BTreeMap::new()) };
}

fn unit_ctor_param_jtypes(unit: &UnitAst) -> BTreeMap<MethodId, Vec<JType>> {
    let mut out = BTreeMap::new();
    for c in &unit.classes {
        for member in &c.members {
            let MemberAst::Method(m) = member else {
                continue;
            };
            if m.kind != MethodKind::Constructor || m.params.is_empty() {
                continue;
            }
            let tys: Vec<JType> = m
                .params
                .iter()
                .map(|p| m.body.local(p.local).map_or(JType::Null, |d| d.ty.clone()))
                .collect();
            if tys
                .iter()
                .any(|t| matches!(t, JType::Class { args, .. } if !args.is_empty()))
            {
                out.insert(m.id, tys);
            }
        }
    }
    out
}

pub(super) fn is_static_jvm_method(m: MethodId) -> bool {
    STATIC_JVM_METHODS.with(|s| s.borrow().contains(&m))
}

pub(super) fn is_folded_or_kotlin_method(m: MethodId) -> bool {
    FOLDED_OR_KOTLIN_METHODS.with(|s| s.borrow().contains(&m))
}

/// The nullability a field without a Kotlin declaration prints with, while its unit is
/// legalised.
pub(super) fn jvm_field_null(f: FieldId) -> Option<Null> {
    JVM_TYPES.with(|s| s.borrow().fields.get(&f).copied())
}

/// Whether `param_null` gave parameter `i` of `m`, which has no Kotlin declaration, a non-null
/// type, while the unit is legalised.
pub(super) fn is_jvm_non_null_param(m: MethodId, i: usize) -> bool {
    JVM_TYPES.with(|s| s.borrow().params.contains(&(m, i)))
}

/// Whether `param_null` found that `m`, which has no Kotlin declaration, never returns `null`,
/// while the unit is legalised.
pub(super) fn is_jvm_non_null_return(m: MethodId) -> bool {
    JVM_TYPES.with(|s| s.borrow().returns.contains(&m))
}

pub(super) fn is_jvm_nullable_field(f: FieldId) -> bool {
    jvm_field_null(f) == Some(Null::Nullable)
}

/// The current unit's surely-non-null helpers, static JVM-only methods, hidden/Kotlin-declared
/// methods, visible JVM-only nullable fields, and per-class captured outer locals, installed for
/// one legalise run and restored on drop.
struct NonNullHelpers {
    helpers: BTreeSet<MethodId>,
    static_jvm: BTreeSet<MethodId>,
    folded_or_kotlin: BTreeSet<MethodId>,
    jvm_types: JvmTypes,
    captured: Option<BTreeMap<ClassId, BTreeSet<LocalId>>>,
    ctor_params: BTreeMap<MethodId, Vec<JType>>,
}

impl NonNullHelpers {
    fn install(
        helpers: BTreeSet<MethodId>,
        static_jvm: BTreeSet<MethodId>,
        folded_or_kotlin: BTreeSet<MethodId>,
        jvm_types: JvmTypes,
        captured: Option<BTreeMap<ClassId, BTreeSet<LocalId>>>,
        ctor_params: BTreeMap<MethodId, Vec<JType>>,
    ) -> Self {
        let helpers = NON_NULL_HELPERS.with(|h| std::mem::replace(&mut *h.borrow_mut(), helpers));
        let static_jvm =
            STATIC_JVM_METHODS.with(|s| std::mem::replace(&mut *s.borrow_mut(), static_jvm));
        let folded_or_kotlin = FOLDED_OR_KOTLIN_METHODS
            .with(|m| std::mem::replace(&mut *m.borrow_mut(), folded_or_kotlin));
        let jvm_types = JVM_TYPES.with(|f| std::mem::replace(&mut *f.borrow_mut(), jvm_types));
        let captured =
            CLASS_CAPTURED_LOCALS.with(|c| std::mem::replace(&mut *c.borrow_mut(), captured));
        let ctor_params =
            CTOR_PARAM_JTYPES.with(|c| std::mem::replace(&mut *c.borrow_mut(), ctor_params));
        Self {
            helpers,
            static_jvm,
            folded_or_kotlin,
            jvm_types,
            captured,
            ctor_params,
        }
    }
}

impl Drop for NonNullHelpers {
    fn drop(&mut self) {
        let helpers = std::mem::take(&mut self.helpers);
        let static_jvm = std::mem::take(&mut self.static_jvm);
        let folded_or_kotlin = std::mem::take(&mut self.folded_or_kotlin);
        let jvm_types = std::mem::take(&mut self.jvm_types);
        let captured = self.captured.take();
        let ctor_params = std::mem::take(&mut self.ctor_params);
        NON_NULL_HELPERS.with(|h| *h.borrow_mut() = helpers);
        STATIC_JVM_METHODS.with(|s| *s.borrow_mut() = static_jvm);
        FOLDED_OR_KOTLIN_METHODS.with(|m| *m.borrow_mut() = folded_or_kotlin);
        JVM_TYPES.with(|f| *f.borrow_mut() = jvm_types);
        CLASS_CAPTURED_LOCALS.with(|c| *c.borrow_mut() = captured);
        CTOR_PARAM_JTYPES.with(|c| *c.borrow_mut() = ctor_params);
    }
}

/// Per-class set of outer `LocalId`s captured via [`LocalRole::Captured`] across `unit`,
/// conservatively propagating captures from nested local/anonymous classes. Returns `None` if
/// fuel is exhausted or AST recursion depth is exceeded so callers fail closed.
fn class_captured_locals(
    unit: &UnitAst,
    fuel: &mut Fuel,
) -> Option<BTreeMap<ClassId, BTreeSet<LocalId>>> {
    fn scan_locals(
        locals: &[LocalDecl],
        set: &mut BTreeSet<LocalId>,
        fuel: &mut Fuel,
    ) -> Option<()> {
        for d in locals {
            fuel.consume(1).ok()?;
            if let LocalRole::Captured(o) = d.role {
                set.insert(o);
            }
        }
        Some(())
    }

    fn scan_nested_stmts(
        stmts: &[Stmt],
        children: &mut BTreeSet<ClassId>,
        fuel: &mut Fuel,
        depth: usize,
    ) -> Option<()> {
        if depth > LEG_DEPTH {
            return None;
        }
        fuel.consume(1).ok()?;
        for stmt in stmts {
            fuel.consume(1).ok()?;
            if let Stmt::LocalClass(cid) = stmt {
                children.insert(*cid);
            }
            let mut ok = true;
            stmt.for_each_expr(|e| {
                if ok && scan_nested_expr(e, children, fuel, depth + 1).is_none() {
                    ok = false;
                }
            });
            if !ok {
                return None;
            }
            for list in stmt.child_lists() {
                scan_nested_stmts(list, children, fuel, depth + 1)?;
            }
        }
        Some(())
    }

    fn scan_nested_expr(
        e: &Expr,
        children: &mut BTreeSet<ClassId>,
        fuel: &mut Fuel,
        depth: usize,
    ) -> Option<()> {
        if depth > LEG_DEPTH {
            return None;
        }
        fuel.consume(1).ok()?;
        if let ExprKind::New {
            body: Some(cid), ..
        } = &e.kind
        {
            children.insert(*cid);
        }
        let mut ok = true;
        visit_expr_children_and_blocks(e, &mut |child| {
            if !ok {
                return;
            }
            let res = match child {
                Child::Expr(x) => scan_nested_expr(x, children, fuel, depth + 1),
                Child::Block(b) => {
                    scan_nested_stmts(&b.stmts, children, fuel, depth + 1).and_then(|()| {
                        b.value
                            .as_deref()
                            .map_or(Some(()), |v| scan_nested_expr(v, children, fuel, depth + 1))
                    })
                }
                Child::Stmts(ss) => scan_nested_stmts(ss, children, fuel, depth + 1),
            };
            if res.is_none() {
                ok = false;
            }
        });
        ok.then_some(())
    }

    let mut out: BTreeMap<ClassId, BTreeSet<LocalId>> = BTreeMap::new();
    let mut edges: BTreeMap<ClassId, BTreeSet<ClassId>> = BTreeMap::new();
    for c in &unit.classes {
        fuel.consume(1).ok()?;
        let mut set = BTreeSet::new();
        let mut children = BTreeSet::new();
        for member in &c.members {
            fuel.consume(1).ok()?;
            match member {
                MemberAst::Method(m) => {
                    scan_locals(&m.body.locals, &mut set, fuel)?;
                    scan_nested_stmts(&m.body.stmts, &mut children, fuel, 0)?;
                }
                MemberAst::Field(f) => {
                    scan_locals(&f.locals, &mut set, fuel)?;
                    if let Some(init) = &f.init {
                        scan_nested_expr(init, &mut children, fuel, 0)?;
                    }
                }
                MemberAst::Class(child) => {
                    children.insert(*child);
                }
                MemberAst::Synth(sm) => {
                    scan_locals(&sm.body.locals, &mut set, fuel)?;
                    scan_nested_stmts(&sm.body.stmts, &mut children, fuel, 0)?;
                }
            }
        }
        if let Some(kc) = c.kotlin.as_deref() {
            scan_locals(&kc.locals, &mut set, fuel)?;
            for prop in &kc.properties {
                fuel.consume(1).ok()?;
                if let Some(init) = &prop.init {
                    scan_nested_expr(init, &mut children, fuel, 0)?;
                }
                if let Some(del) = &prop.delegate {
                    scan_nested_expr(del, &mut children, fuel, 0)?;
                }
                if let Some(b) = &prop.get_body {
                    scan_locals(&b.locals, &mut set, fuel)?;
                    scan_nested_stmts(&b.stmts, &mut children, fuel, 0)?;
                }
                if let Some(b) = &prop.set_body {
                    scan_locals(&b.locals, &mut set, fuel)?;
                    scan_nested_stmts(&b.stmts, &mut children, fuel, 0)?;
                }
            }
            for ki in &kc.init_order {
                if let KInit::Block(stmts) = ki {
                    scan_nested_stmts(stmts, &mut children, fuel, 0)?;
                }
            }
            if let Some(pc) = &kc.primary {
                if let Some(args) = &pc.delegation {
                    for arg in args {
                        scan_nested_expr(arg, &mut children, fuel, 0)?;
                    }
                }
                for p in &pc.params {
                    if let Some(def) = &p.default {
                        scan_nested_expr(def, &mut children, fuel, 0)?;
                    }
                }
            }
            if let Some(comp) = kc.companion {
                children.insert(comp);
            }
        }
        out.insert(c.id, set);
        if !children.is_empty() {
            edges.insert(c.id, children);
        }
    }

    // Conservatively propagate captures from nested local/anonymous classes to enclosing classes.
    if !edges.is_empty() {
        let mut changed = true;
        while changed {
            changed = false;
            let parents: Vec<ClassId> = edges.keys().copied().collect();
            for parent in parents {
                fuel.consume(1).ok()?;
                if !out.contains_key(&parent) {
                    continue;
                }
                let mut missing_child = false;
                let mut to_add = Vec::new();
                if let Some(children) = edges.get(&parent) {
                    for child in children {
                        fuel.consume(1).ok()?;
                        let Some(child_caps) = out.get(child) else {
                            missing_child = true;
                            break;
                        };
                        for &loc in child_caps {
                            if !out.get(&parent).is_some_and(|s| s.contains(&loc)) {
                                to_add.push(loc);
                            }
                        }
                    }
                }
                if missing_child {
                    // Fail closed for this parent class if any nested class is absent from `out`.
                    out.remove(&parent);
                    changed = true;
                } else if !to_add.is_empty() {
                    if let Some(pset) = out.get_mut(&parent) {
                        for loc in to_add {
                            if pset.insert(loc) {
                                changed = true;
                            }
                        }
                    }
                }
            }
        }
    }

    Some(out)
}

/// The methods of `unit` that are hidden (e.g. folded into a Kotlin property) or have an explicit
/// `KotlinFunDecl` (so they do NOT print via `kt_fun_from_jvm` as `: T?`).
fn folded_or_kotlin_methods(unit: &UnitAst) -> BTreeSet<MethodId> {
    unit.classes
        .iter()
        .flat_map(ClassAst::methods)
        .filter(|m| m.hidden.is_some() || m.kotlin.is_some())
        .map(|m| m.id)
        .collect()
}

/// The visible static JVM-only methods of `unit` (printed with nullable return `T?`).
fn static_jvm_methods(unit: &UnitAst) -> BTreeSet<MethodId> {
    unit.classes
        .iter()
        .flat_map(ClassAst::methods)
        .filter(|m| m.hidden.is_none() && m.kotlin.is_none() && m.access.is_static())
        .map(|m| m.id)
        .collect()
}

/// The types members of a unit without a Kotlin declaration print with.
#[derive(Default)]
struct JvmTypes {
    /// The visible non-`const` reference fields, printed by `decl.rs:kt_field_decl` as `: T?`, or
    /// `: T` when `param_null` found them non-null, regardless of whether
    /// `UnitSignatures::kotlin_field` has metadata.
    fields: BTreeMap<FieldId, Null>,
    /// The parameters `param_null` gave a type `T`.
    params: BTreeSet<(MethodId, usize)>,
    /// The methods whose return type it gave one.
    returns: BTreeSet<MethodId>,
    /// Those of `params` their method dereferences before anything else.
    checked: BTreeSet<(MethodId, usize)>,
}

impl JvmTypes {
    fn of(unit: &UnitAst, checked: BTreeSet<(MethodId, usize)>) -> Self {
        let mut out = Self {
            checked,
            ..Self::default()
        };
        for mem in unit.classes.iter().flat_map(|c| &c.members) {
            match mem {
                MemberAst::Field(f)
                    if f.hidden.is_none()
                        && !f.ty.is_primitive()
                        && !(f.access.is_public()
                            && f.access.is_static()
                            && f.access.is_final()) =>
                {
                    let null = if f.kotlin_non_null {
                        Null::NotNull
                    } else {
                        Null::Nullable
                    };
                    out.fields.insert(f.id, null);
                }
                MemberAst::Method(m) => {
                    if m.kotlin.is_none() && m.kotlin_ret_non_null {
                        out.returns.insert(m.id);
                    }
                    for (i, p) in m.params.iter().enumerate() {
                        let kotlin = m.body.local(p.local).and_then(|d| d.kotlin.as_ref());
                        if kotlin.is_some_and(|k| k.null == KNull::NotNull) {
                            out.params.insert((m.id, i));
                        }
                    }
                }
                _ => {}
            }
        }
        out
    }
}

/// The JVM-only methods of `unit` every `return` of which yields a value that is never `null`
/// (a non-null literal, a fresh object or array, a lambda, a template, `this`).
fn surely_non_null_helpers(unit: &UnitAst, fuel: &mut Fuel) -> BTreeSet<MethodId> {
    let mut out = BTreeSet::new();
    for m in unit.classes.iter().flat_map(ClassAst::methods) {
        if m.kotlin.is_some() || m.ret.is_primitive() || m.ret.is_void() {
            continue;
        }
        let mut any = false;
        let mut ok = true;
        let w = dexrs_idioms::walk::for_each_stmt(&m.body.stmts, &mut |st| {
            if let Stmt::Return(v) = st {
                match v {
                    Some(v) if surely_non_null_value(v, 0) => any = true,
                    _ => ok = false,
                }
            }
        });
        if fuel
            .consume(u64::try_from(w.nodes).unwrap_or(u64::MAX))
            .is_err()
        {
            break;
        }
        if ok && any && !w.truncated {
            out.insert(m.id);
        }
    }
    out
}

/// Whether `e` calls a JVM-only helper of this unit whose every `return` yields a value that is
/// never `null`, or `Arrays.copyOf` / `copyOfRange` (kotlinc's copy of a spread array), which
/// return a new array or throw: `!!` on the result never throws, so it is exact in any slot.
fn call_surely_non_null(scope: &Scope<'_>, e: &Expr) -> bool {
    let ExprKind::Call {
        target: InvokeTarget::Method(m),
        ..
    } = &e.kind
    else {
        return false;
    };
    let s = scope.program().symbols();
    NON_NULL_HELPERS.with(|h| h.borrow().contains(m))
        || s.get_method(*m).is_some_and(|sym| {
            s.type_desc(sym.class) == "Ljava/util/Arrays;"
                && matches!(s.get_string(sym.name), Some("copyOf" | "copyOfRange"))
        })
}

fn surely_non_null_value(v: &Expr, depth: usize) -> bool {
    if depth > LEG_DEPTH {
        return false;
    }
    match &v.kind {
        ExprKind::Lit(l) => !matches!(l, Literal::Null),
        ExprKind::ClassLit(_)
        | ExprKind::New { .. }
        | ExprKind::KNew(_)
        | ExprKind::NewArray { .. }
        | ExprKind::ArrayLit(_)
        | ExprKind::KLambda(_)
        | ExprKind::Lambda { .. }
        | ExprKind::StringTemplate(_)
        | ExprKind::This
        | ExprKind::NotNull(_)
        | ExprKind::NotNullCast { .. } => true,
        // A `check-cast` passes the value through.
        ExprKind::Cast { ty, e } if !ty.is_primitive() => surely_non_null_value(e, depth + 1),
        _ => false,
    }
}

fn ir_method_is_static(program: &dexrs_model::Program<'_>, m: MethodId) -> bool {
    program
        .method_def(m)
        .and_then(|(c, i)| c.methods.get(i))
        .is_some_and(|d| d.access.is_static())
}

/// Returns the parameter index checked for null by a Kotlin runtime null-check helper:
/// `1` when R8 reordered `checkNotNull(Object, String)` to `(Ljava/lang/String;Ljava/lang/Object;)V`,
/// and `0` otherwise.
fn checked_null_check_arg_index(symbols: &dexrs_model::Symbols, method: MethodId) -> usize {
    let is_reversed = symbols
        .get_method(method)
        .and_then(|ms| symbols.get_proto(ms.proto))
        .is_some_and(|pr| {
            pr.params.len() == 2
                && symbols.type_desc(pr.ret) == "V"
                && pr
                    .params
                    .first()
                    .is_some_and(|&t| symbols.type_desc(t) == "Ljava/lang/String;")
                && pr
                    .params
                    .get(1)
                    .is_some_and(|&t| symbols.type_desc(t) == "Ljava/lang/Object;")
        });
    usize::from(is_reversed)
}

/// Whether IR instruction `op` proves `v != null` once it completes (a dereference of `v` or a
/// Kotlin runtime null-check call on `v`).
fn ir_inst_checks_non_null(
    program: &dexrs_model::Program<'_>,
    ir: &dexrs_ir::MethodIr,
    sigs: &dexrs_types::UnitSignatures,
    op: &dexrs_ir::Op,
    v: dexrs_ir::ValueId,
) -> bool {
    match *op {
        dexrs_ir::Op::Invoke {
            kind, target, args, ..
        } => {
            let op_args = ir.operands_of(args);
            if !matches!(kind, InvokeKind::Static | InvokeKind::Custom)
                && op_args.first() == Some(&v)
            {
                return true;
            }
            if let InvokeTarget::Method(m) = target {
                if sigs.is_null_check(m) {
                    let idx = checked_null_check_arg_index(program.symbols(), m);
                    if op_args.get(idx) == Some(&v) {
                        return true;
                    }
                }
            }
            false
        }
        dexrs_ir::Op::InstanceGet { obj, .. }
        | dexrs_ir::Op::InstancePut { obj, .. }
        | dexrs_ir::Op::MonitorEnter { obj }
        | dexrs_ir::Op::MonitorExit { obj } => obj == v,
        dexrs_ir::Op::ArrayGet { array, .. }
        | dexrs_ir::Op::ArrayPut { array, .. }
        | dexrs_ir::Op::ArrayLength { array, .. }
        | dexrs_ir::Op::FillArrayData { array, .. } => array == v,
        _ => false,
    }
}

/// Whether `v` is immediately checked for null (e.g. `Intrinsics.checkNotNullExpressionValue`) in
/// the same catch-free block right after its defining instruction `def_iid`, with only pure
/// constant loads in between.
fn ir_value_checked_immediately_after_def(
    program: &dexrs_model::Program<'_>,
    ir: &dexrs_ir::MethodIr,
    sigs: &dexrs_types::UnitSignatures,
    def_iid: InstId,
    v: dexrs_ir::ValueId,
) -> bool {
    let Some(def_inst) = ir.inst(def_iid) else {
        return false;
    };
    let Some(blk) = ir.block(def_inst.block) else {
        return false;
    };
    if !blk.catches.is_empty() {
        return false;
    }
    let Some(pos) = blk.insts.iter().position(|&id| id == def_iid) else {
        return false;
    };
    for &next_id in blk.insts.iter().skip(pos + 1) {
        let Some(inst) = ir.inst(next_id) else {
            return false;
        };
        if ir_inst_checks_non_null(program, ir, sigs, &inst.op, v) {
            return true;
        }
        if matches!(inst.op, dexrs_ir::Op::Const { .. }) {
            continue;
        }
        return false;
    }
    false
}

/// Whether `op` is a parameter null-check prologue instruction (`Intrinsics.checkNotNull*` /
/// `Objects.requireNonNull` / `Object.getClass()` on a method parameter).
fn ir_inst_is_param_null_check(
    program: &dexrs_model::Program<'_>,
    ir: &dexrs_ir::MethodIr,
    sigs: &dexrs_types::UnitSignatures,
    op: &dexrs_ir::Op,
) -> bool {
    let dexrs_ir::Op::Invoke {
        kind, target, args, ..
    } = *op
    else {
        return false;
    };
    let InvokeTarget::Method(m) = target else {
        return false;
    };
    let op_args = ir.operands_of(args);
    let checked_arg = if sigs.is_null_check(m) {
        let idx = checked_null_check_arg_index(program.symbols(), m);
        op_args.get(idx).copied()
    } else if !matches!(kind, InvokeKind::Static | InvokeKind::Custom) {
        let s = program.symbols();
        let is_object_get_class = s.get_method(m).is_some_and(|ms| {
            s.type_desc(ms.class) == "Ljava/lang/Object;"
                && s.get_string(ms.name) == Some("getClass")
                && s.get_proto(ms.proto).is_some_and(|p| p.params.is_empty())
        });
        is_object_get_class
            .then(|| op_args.first().copied())
            .flatten()
    } else {
        None
    };
    checked_arg
        .and_then(|arg| ir.value(arg))
        .is_some_and(|val| matches!(val.def, dexrs_ir::Def::Param(_)))
}

/// Whether a catch-free entry block checks parameter `v` for null before any non-check use of `v`
/// and before any throwing or side-effecting instruction (other than earlier parameter null checks).
fn ir_entry_checks_param_before_use(
    program: &dexrs_model::Program<'_>,
    ir: &dexrs_ir::MethodIr,
    sigs: &dexrs_types::UnitSignatures,
    v: dexrs_ir::ValueId,
) -> bool {
    let Some(entry) = ir.block(ir.entry) else {
        return false;
    };
    if !entry.catches.is_empty() {
        return false;
    }
    for &iid in &entry.insts {
        let Some(inst) = ir.inst(iid) else {
            return false;
        };
        if ir_inst_checks_non_null(program, ir, sigs, &inst.op, v) {
            return true;
        }
        if ir.uses_of(inst).any(|u| u == v) {
            return false;
        }
        let pure_non_throwing = match &inst.op {
            dexrs_ir::Op::Const { .. }
            | dexrs_ir::Op::Unary { .. }
            | dexrs_ir::Op::Compare { .. } => true,
            dexrs_ir::Op::Binary { op, .. } => {
                !matches!(op, dexrs_ir::BinOp::Div | dexrs_ir::BinOp::Rem)
            }
            _ => ir_inst_is_param_null_check(program, ir, sigs, &inst.op),
        };
        if !pure_non_throwing {
            return false;
        }
    }
    false
}

/// Whether taking `edge` out of `pred_bid` proves `v != null` (from `if (v != null)`,
/// `if (v == null)` fallthrough, or `if (v instanceof T)`).
fn ir_edge_proves_non_null(
    ir: &dexrs_ir::MethodIr,
    types: &dexrs_types::TypeTable,
    pred_bid: BlockId,
    edge: dexrs_ir::EdgeKind,
    v: dexrs_ir::ValueId,
) -> bool {
    let Some(pblk) = ir.block(pred_bid) else {
        return false;
    };
    let Terminator::If { cond, lhs, rhs, .. } = pblk.term else {
        return false;
    };
    let taken = match edge {
        dexrs_ir::EdgeKind::IfTrue => true,
        dexrs_ir::EdgeKind::IfFalse => false,
        _ => return false,
    };
    let is_null_const = |slot: u32, cand: dexrs_ir::ValueId| -> bool {
        let Some(def_i) = ir.value(cand).and_then(|val| val.def.inst()) else {
            return false;
        };
        if !matches!(
            ir.inst(def_i).map(|x| &x.op),
            Some(dexrs_ir::Op::Const {
                value: dexrs_ir::ConstValue::I32(0),
                ..
            })
        ) {
            return false;
        }
        let site = UseSite {
            at: UseAt::Term(pred_bid),
            slot,
        };
        match types.const_use(site) {
            Some(t) => t.is_reference(),
            None => {
                ir.value(cand)
                    .is_some_and(|val| val.hint == dexrs_ir::TypeHint::Null)
                    || types.value(cand).is_reference()
            }
        }
    };
    if matches!(cond, dexrs_ir::Cond::Eq | dexrs_ir::Cond::Ne) {
        let tested = match rhs {
            None => Some(lhs),
            Some(r) if is_null_const(1, r) => Some(lhs),
            Some(r) if is_null_const(0, lhs) => Some(r),
            Some(_) => None,
        };
        if tested == Some(v) {
            return (cond == dexrs_ir::Cond::Ne) == taken;
        }
        // `if (v instanceof T)` -> `IfTrue` (for `Ne 0`) or `IfFalse` (for `Eq 0`) proves `v != null`.
        let bool_val = match rhs {
            None => Some(lhs),
            Some(r)
                if ir
                    .value(r)
                    .and_then(|val| val.def.inst())
                    .and_then(|i| ir.inst(i))
                    .is_some_and(|inst| {
                        matches!(
                            inst.op,
                            dexrs_ir::Op::Const {
                                value: dexrs_ir::ConstValue::I32(0),
                                ..
                            }
                        )
                    }) =>
            {
                Some(lhs)
            }
            _ => None,
        };
        if let Some(bv) = bool_val {
            if let Some(def_i) = ir.value(bv).and_then(|val| val.def.inst()) {
                if let Some(dexrs_ir::Op::InstanceOf { obj, .. }) = ir.inst(def_i).map(|x| &x.op) {
                    if *obj == v {
                        return (cond == dexrs_ir::Cond::Ne) == taken;
                    }
                }
            }
        }
    }
    false
}

/// Maximum recursion stack depth for [`ir_value_def_proven_non_null`].
const IR_NON_NULL_MAX_DEPTH: usize = 64;

/// Maximum total uncached value visits for a single [`ir_value_def_proven_non_null`] query.
const IR_NON_NULL_VISIT_BUDGET: usize = 128;

/// Whether `v` is proven non-null by Dalvik bytecode at its definition (without trusting Kotlin
/// `@Metadata` declarations on fields, calls, or unchecked parameters).
#[allow(clippy::too_many_arguments, reason = "IR bytecode non-null verifier")]
fn ir_value_def_proven_non_null(
    program: &dexrs_model::Program<'_>,
    ir: &dexrs_ir::MethodIr,
    types: &dexrs_types::TypeTable,
    sigs: &dexrs_types::UnitSignatures,
    is_static: bool,
    v: dexrs_ir::ValueId,
    visited: &mut Vec<dexrs_ir::ValueId>,
    memo: &mut BTreeMap<dexrs_ir::ValueId, bool>,
    visits_left: &mut usize,
) -> bool {
    if let Some(&cached) = memo.get(&v) {
        return cached;
    }
    if *visits_left == 0 || visited.len() >= IR_NON_NULL_MAX_DEPTH || visited.contains(&v) {
        return false;
    }
    *visits_left -= 1;
    if matches!(types.value(v), dexrs_types::Type::Prim(p) if *p != Prim::Void) {
        memo.insert(v, true);
        return true;
    }
    let Some(val) = ir.value(v) else {
        memo.insert(v, false);
        return false;
    };
    visited.push(v);
    let res = match val.def {
        dexrs_ir::Def::Param(0) if !is_static => true,
        dexrs_ir::Def::Param(_) => ir_entry_checks_param_before_use(program, ir, sigs, v),
        dexrs_ir::Def::Exception(_) => true,
        dexrs_ir::Def::Inst(def_iid) | dexrs_ir::Def::Phi(def_iid) => match ir
            .inst(def_iid)
            .map(|x| &x.op)
        {
            Some(
                dexrs_ir::Op::Const {
                    value:
                        dexrs_ir::ConstValue::String(_)
                        | dexrs_ir::ConstValue::Text(_)
                        | dexrs_ir::ConstValue::Class(_)
                        | dexrs_ir::ConstValue::MethodHandle(_)
                        | dexrs_ir::ConstValue::MethodType(_),
                    ..
                }
                | dexrs_ir::Op::NewInstance { .. }
                | dexrs_ir::Op::NewArray { .. }
                | dexrs_ir::Op::FilledNewArray { .. }
                | dexrs_ir::Op::Exception { .. },
            ) => true,
            Some(dexrs_ir::Op::CheckCast { obj, .. }) => ir_value_proven_non_null_at_rec(
                program,
                ir,
                types,
                sigs,
                is_static,
                UseSite {
                    at: UseAt::Inst(def_iid),
                    slot: 0,
                },
                *obj,
                visited,
                memo,
                visits_left,
            ),
            Some(dexrs_ir::Op::Phi { args, .. }) => {
                let op_args = ir.operands_of(*args);
                let phi_blk = ir.inst(def_iid).and_then(|x| ir.block(x.block));
                !op_args.is_empty()
                    && op_args.iter().enumerate().all(|(pred_idx, &arg)| {
                        if arg == v {
                            return true;
                        }
                        if ir_value_def_proven_non_null(
                            program,
                            ir,
                            types,
                            sigs,
                            is_static,
                            arg,
                            visited,
                            memo,
                            visits_left,
                        ) {
                            return true;
                        }
                        let Some(pred) = phi_blk.and_then(|b| b.preds.get(pred_idx)) else {
                            return false;
                        };
                        if matches!(pred.edge, dexrs_ir::EdgeKind::Catch(_)) {
                            return false;
                        }
                        ir_edge_proves_non_null(ir, types, pred.block, pred.edge, arg)
                            || ir.block(pred.block).is_some_and(|pb| {
                                pb.insts.iter().any(|&ii| {
                                    ir.inst(ii).is_some_and(|inst| {
                                        ir_inst_checks_non_null(program, ir, sigs, &inst.op, arg)
                                    })
                                })
                            })
                    })
            }
            Some(dexrs_ir::Op::Invoke {
                target: InvokeTarget::Method(callee),
                ..
            }) if NON_NULL_HELPERS.with(|h| h.borrow().contains(callee)) => true,
            Some(_) => ir_value_checked_immediately_after_def(program, ir, sigs, def_iid, v),
            None => false,
        },
    };
    visited.pop();
    if res || *visits_left > 0 {
        memo.insert(v, res);
    }
    res
}

/// Whether `v` is proven non-null by Dalvik bytecode at `site` (either by bytecode definition,
/// by an explicit bytecode flow entry in `types.nullability_sites()`, or by an earlier bytecode
/// null-check / dereference / null-test branch in `ir`), never solely from Kotlin `@Metadata`.
#[allow(clippy::too_many_arguments, reason = "IR bytecode non-null verifier")]
fn ir_value_proven_non_null_at_rec(
    program: &dexrs_model::Program<'_>,
    ir: &dexrs_ir::MethodIr,
    types: &dexrs_types::TypeTable,
    sigs: &dexrs_types::UnitSignatures,
    is_static: bool,
    site: UseSite,
    v: dexrs_ir::ValueId,
    visited: &mut Vec<dexrs_ir::ValueId>,
    memo: &mut BTreeMap<dexrs_ir::ValueId, bool>,
    visits_left: &mut usize,
) -> bool {
    if ir_value_def_proven_non_null(
        program,
        ir,
        types,
        sigs,
        is_static,
        v,
        visited,
        memo,
        visits_left,
    ) {
        return true;
    }
    // Explicit `nullability_sites()` entries are ONLY populated by `dexrs-types`'s bytecode
    // nullness flow (dereferences, null-check calls, `!= null` / `instanceof` branches), never
    // from Kotlin metadata alone.
    if types
        .nullability_sites()
        .binary_search_by(|(s, _)| s.cmp(&site))
        .ok()
        .and_then(|i| types.nullability_sites().get(i))
        .is_some_and(|&(_, n)| n == Nullability::NotNull)
    {
        return true;
    }
    // For values whose base nullability in `dexrs-types` was `Fixed(NotNull)` from Kotlin
    // metadata, `dexrs-types` skipped tracking them in `nullability_sites()`. Check directly
    // for a dominating bytecode null-check / dereference / null-test branch in `ir`.
    let use_blk = match site.at {
        UseAt::Inst(iid) => match ir.inst(iid) {
            Some(inst) => inst.block,
            None => return false,
        },
        UseAt::Term(bid) => bid,
    };
    if let Some(blk) = ir.block(use_blk) {
        for &iid in &blk.insts {
            if site.at == UseAt::Inst(iid) {
                break;
            }
            if let Some(inst) = ir.inst(iid) {
                if ir_inst_checks_non_null(program, ir, sigs, &inst.op, v) {
                    return true;
                }
            }
        }
        if use_blk != ir.entry
            && ir.block(ir.entry).is_some_and(|eb| {
                eb.catches.is_empty()
                    && eb.insts.iter().any(|&ii| {
                        ir.inst(ii).is_some_and(|inst| {
                            ir_inst_checks_non_null(program, ir, sigs, &inst.op, v)
                        })
                    })
            })
        {
            return true;
        }
        if let [pred] = blk.preds.as_slice() {
            if !matches!(pred.edge, dexrs_ir::EdgeKind::Catch(_))
                && ir_edge_proves_non_null(ir, types, pred.block, pred.edge, v)
            {
                return true;
            }
        }
    }
    false
}

/// Whether `e` is proven non-null at `site_prov` (or at a return terminator when `is_return`),
/// so adding `!!` cannot introduce a `NullPointerException` that the bytecode could not throw.
fn expr_proven_non_null(
    cx: &Cx<'_, '_>,
    e: &Expr,
    site_prov: Option<dexrs_ast::Provenance>,
    slot: Option<u32>,
    is_return: bool,
) -> bool {
    expr_proven_non_null_at(cx, e, site_prov, slot, is_return, 0)
}

fn expr_proven_non_null_at(
    cx: &Cx<'_, '_>,
    e: &Expr,
    site_prov: Option<dexrs_ast::Provenance>,
    slot: Option<u32>,
    is_return: bool,
    depth: usize,
) -> bool {
    if depth > LEG_DEPTH {
        return false;
    }
    if call_surely_non_null(cx.scope, e) {
        return true;
    }
    if let ExprKind::Cast { ty, e: inner } = &e.kind {
        if !ty.is_primitive()
            && (surely_non_null_value(inner, 0)
                || expr_proven_non_null_at(cx, inner, e.prov, Some(0), false, depth + 1))
        {
            return true;
        }
    }
    let program = cx.program();
    let sigs = cx.scope.sigs();
    // 1. Direct IR value check when `e` is a `Local(l)`: resolve `d.origin` first so locals
    //    folded from another method (e.g. a suspend lambda's `invokeSuspend` or `$suspendImpl`)
    //    index their own origin method's `TypeTable` and `MethodIr`.
    if let ExprKind::Local(l) = &e.kind {
        if let Some(d) = cx.locals.get(l.index()) {
            let local_method = d.origin.or_else(|| cx.scope.method());
            if let (Some(lm), false) = (local_method, d.values.is_empty()) {
                if let Some(mfact) = cx.scope.facts().method(lm) {
                    if let (Some(types), Some(ir)) = (mfact.types.as_ref(), mfact.ir.as_ref()) {
                        let is_static = ir_method_is_static(program, lm);
                        let mut visited = Vec::new();
                        let mut memo = BTreeMap::new();
                        if d.values.iter().all(|v| {
                            visited.clear();
                            let mut visits_left = IR_NON_NULL_VISIT_BUDGET;
                            ir_value_def_proven_non_null(
                                program,
                                ir,
                                types,
                                sigs,
                                is_static,
                                *v,
                                &mut visited,
                                &mut memo,
                                &mut visits_left,
                            )
                        }) {
                            return true;
                        }
                        if is_return
                            && site_prov.map(|p| p.method).or_else(|| cx.scope.method()) == Some(lm)
                        {
                            let mut any = false;
                            let mut all_ok = true;
                            for (bi, blk) in ir.blocks.iter().enumerate() {
                                if let Terminator::Return(Some(v)) = blk.term {
                                    if d.values.contains(&v) {
                                        any = true;
                                        let Ok(b_idx) = u32::try_from(bi) else {
                                            all_ok = false;
                                            break;
                                        };
                                        let site = UseSite {
                                            at: UseAt::Term(BlockId(b_idx)),
                                            slot: 0,
                                        };
                                        visited.clear();
                                        let mut visits_left = IR_NON_NULL_VISIT_BUDGET;
                                        if !ir_value_proven_non_null_at_rec(
                                            program,
                                            ir,
                                            types,
                                            sigs,
                                            is_static,
                                            site,
                                            v,
                                            &mut visited,
                                            &mut memo,
                                            &mut visits_left,
                                        ) {
                                            all_ok = false;
                                            break;
                                        }
                                    }
                                }
                            }
                            if any && all_ok {
                                return true;
                            }
                        }
                        if let Some(prov) = site_prov.filter(|p| p.method == lm) {
                            let mut any = false;
                            let mut all_ok = true;
                            for (ii, inst) in ir.insts.iter().enumerate() {
                                if inst.at != prov.at || inst.op.is_phi() || inst.op.is_exception()
                                {
                                    continue;
                                }
                                let Ok(i_idx) = u32::try_from(ii) else {
                                    all_ok = false;
                                    break;
                                };
                                for (u_idx, v) in ir.uses_of(inst).enumerate() {
                                    let Ok(u_slot) = u32::try_from(u_idx) else {
                                        continue;
                                    };
                                    if slot.is_some_and(|want| want != u_slot) {
                                        continue;
                                    }
                                    if d.values.contains(&v) {
                                        any = true;
                                        let site = UseSite {
                                            at: UseAt::Inst(InstId(i_idx)),
                                            slot: u_slot,
                                        };
                                        visited.clear();
                                        let mut visits_left = IR_NON_NULL_VISIT_BUDGET;
                                        if !ir_value_proven_non_null_at_rec(
                                            program,
                                            ir,
                                            types,
                                            sigs,
                                            is_static,
                                            site,
                                            v,
                                            &mut visited,
                                            &mut memo,
                                            &mut visits_left,
                                        ) {
                                            all_ok = false;
                                            break;
                                        }
                                    }
                                }
                            }
                            if any && all_ok {
                                return true;
                            }
                        }
                    }
                }
            }
            if !d.values.is_empty()
                || (d.origin.is_some() && site_prov.is_some_and(|p| d.origin != Some(p.method)))
            {
                return false;
            }
        }
    }
    // 2. Non-local expression (`Cast`, `Call`, etc.): check its own definition's bytecode
    //    nullability at `e.prov` in `ep.method`'s `MethodIr` (including folded cross-method
    //    expressions from suspend lambdas or `$suspendImpl`). Skip `ExprKind::Field` for fields
    //    printed as JVM-nullable (`T?`): Dalvik `iget` carries no runtime null proof even if
    //    Kotlin metadata marked the property non-null, so V2 rejects `!!` before impure siblings.
    if !matches!(e.kind, ExprKind::Local(_))
        && !matches!(e.kind, ExprKind::Field { field, .. } if is_jvm_nullable_field(field))
    {
        if let Some(ep) = e.prov {
            if let Some(mfact) = cx.scope.facts().method(ep.method) {
                if let (Some(types), Some(ir)) = (mfact.types.as_ref(), mfact.ir.as_ref()) {
                    let is_static = ir_method_is_static(program, ep.method);
                    let mut visited = Vec::new();
                    let mut memo = BTreeMap::new();
                    let mut dsts = Vec::new();
                    let mut all_ok = true;
                    for inst in &ir.insts {
                        if inst.at != ep.at || inst.op.is_phi() || inst.op.is_exception() {
                            continue;
                        }
                        if let Some(dst) = inst.op.dst() {
                            dsts.push(dst);
                            visited.clear();
                            let mut visits_left = IR_NON_NULL_VISIT_BUDGET;
                            if !ir_value_def_proven_non_null(
                                program,
                                ir,
                                types,
                                sigs,
                                is_static,
                                dst,
                                &mut visited,
                                &mut memo,
                                &mut visits_left,
                            ) {
                                all_ok = false;
                            }
                        }
                    }
                    if !dsts.is_empty() && all_ok {
                        return true;
                    }
                    if is_return
                        && !dsts.is_empty()
                        && site_prov.map(|p| p.method).or_else(|| cx.scope.method())
                            == Some(ep.method)
                    {
                        let mut any_ret = false;
                        let mut ret_ok = true;
                        for (bi, blk) in ir.blocks.iter().enumerate() {
                            if let Terminator::Return(Some(v)) = blk.term {
                                if dsts.contains(&v) {
                                    any_ret = true;
                                    let Ok(b_idx) = u32::try_from(bi) else {
                                        ret_ok = false;
                                        break;
                                    };
                                    let site = UseSite {
                                        at: UseAt::Term(BlockId(b_idx)),
                                        slot: 0,
                                    };
                                    visited.clear();
                                    let mut visits_left = IR_NON_NULL_VISIT_BUDGET;
                                    if !ir_value_proven_non_null_at_rec(
                                        program,
                                        ir,
                                        types,
                                        sigs,
                                        is_static,
                                        site,
                                        v,
                                        &mut visited,
                                        &mut memo,
                                        &mut visits_left,
                                    ) {
                                        ret_ok = false;
                                        break;
                                    }
                                }
                            }
                        }
                        if any_ret && ret_ok {
                            return true;
                        }
                    }
                }
            }
        }
    }
    // 3. Operand nullability at the consuming instruction `site_prov` and exact `slot`
    //    (e.g. `Call`/`KCall`/`New`/`KNew` argument proven non-null by bytecode at that
    //    `UseSite` in `prov.method`'s `MethodIr`).
    if let (Some(prov), Some(want_slot)) = (site_prov, slot) {
        if matches!(e.kind, ExprKind::Field { field, .. } if is_jvm_nullable_field(field)) {
            return false;
        }
        if !matches!(e.kind, ExprKind::Local(_))
            && e.prov.is_some_and(|ep| ep.method != prov.method)
        {
            return false;
        }
        if let Some(mfact) = cx.scope.facts().method(prov.method) {
            if let (Some(types), Some(ir)) = (mfact.types.as_ref(), mfact.ir.as_ref()) {
                let is_static = ir_method_is_static(program, prov.method);
                let mut visited = Vec::new();
                let mut memo = BTreeMap::new();
                let mut any = false;
                let mut all_ok = true;
                for (ii, inst) in ir.insts.iter().enumerate() {
                    if inst.at != prov.at || inst.op.is_phi() || inst.op.is_exception() {
                        continue;
                    }
                    let Ok(i_idx) = u32::try_from(ii) else {
                        all_ok = false;
                        break;
                    };
                    if let Some(v) = ir.uses_of(inst).nth(want_slot as usize) {
                        any = true;
                        let site = UseSite {
                            at: UseAt::Inst(InstId(i_idx)),
                            slot: want_slot,
                        };
                        visited.clear();
                        let mut visits_left = IR_NON_NULL_VISIT_BUDGET;
                        if !ir_value_proven_non_null_at_rec(
                            program,
                            ir,
                            types,
                            sigs,
                            is_static,
                            site,
                            v,
                            &mut visited,
                            &mut memo,
                            &mut visits_left,
                        ) {
                            all_ok = false;
                            break;
                        }
                    }
                }
                if any && all_ok {
                    return true;
                }
            }
        }
    }
    false
}

/// `!!` in a slot that is not a dereference: only on an expression proven non-null (a helper
/// that surely returns non-null, a cast of a non-null value, or a local/expression proven
/// `Nullability::NotNull` at `site_prov` by `dexrs-types`'s nullness dataflow).
fn maybe_not_null_in_slot(
    cx: &Cx<'_, '_>,
    e: &mut Expr,
    env: &Env,
    site_prov: Option<dexrs_ast::Provenance>,
    slot: Option<u32>,
    is_return: bool,
) -> bool {
    if matches!(e.kind, ExprKind::Spread(_)) {
        return false;
    }
    let k = cx.ty(e, env);
    if k.null.dereferenceable() {
        return false;
    }
    if let ExprKind::Cast { ty, e: inner } = &e.kind {
        if !ty.is_primitive()
            && (cx.ty(inner, env).null == Null::NotNull || call_surely_non_null(cx.scope, inner))
        {
            if let ExprKind::Cast { ty, e: inner } =
                std::mem::replace(&mut e.kind, ExprKind::Lit(Literal::Null))
            {
                e.kind = ExprKind::NotNullCast { ty, e: inner };
                cx.clear_memo();
                return true;
            }
        }
    }
    if expr_proven_non_null(cx, e, site_prov, slot, is_return) {
        wrap_not_null(cx, e);
        return true;
    }
    if super::generic_read::type_read(cx, e, env) {
        return true;
    }
    match &e.kind {
        ExprKind::Local(l) => cx.want_non_null(*l),
        ExprKind::Cast { ty, e: x } => {
            if let ExprKind::Local(l) = x.kind {
                cx.want_type(l, ty);
            }
        }
        _ => {}
    }
    false
}

/// Whether JVM parameter `i` of `m` is a primitive: an argument of a box type is unboxed there.
fn is_jvm_prim_param(cx: &Cx<'_, '_>, m: MethodId, i: usize) -> bool {
    let s = cx.program().symbols();
    s.get_method(m)
        .and_then(|x| s.get_proto(x.proto))
        .and_then(|p| p.params.get(i))
        .is_some_and(|&t| s.prim(t).is_some())
}

/// Gives the box `e`, unboxed where it stands, the `!!` Kotlin needs for it: both throw a
/// `NullPointerException` there.
fn unbox(cx: &Cx<'_, '_>, e: &mut Expr, env: &Env) -> bool {
    let k = cx.ty(e, env);
    if k.null != Null::Nullable || k.prim_kind().is_none() || matches!(e.kind, ExprKind::Lit(_)) {
        return false;
    }
    wrap_not_null(cx, e);
    true
}

/// Whether static method `m` of this unit throws for `null` in parameter `i`, which it prints
/// with a non-null type, before anything else can be seen: it dereferences it first, and no
/// static initialiser runs before the call.
fn callee_checks_arg(cx: &Cx<'_, '_>, m: MethodId, i: usize) -> bool {
    let program = cx.program();
    let owner = program.symbols().method(m).class;
    JVM_TYPES.with(|s| s.borrow().checked.contains(&(m, i)))
        && cx.scope.sigs().kotlin_method(m).is_none()
        && (owner == cx.scope.class()
            || crate::pass::objects::class_and_supers_have_no_clinit(program, owner, false))
}

/// Gives argument `a`, which its callee checks, a check of its own: `x as T` for `x as T?`,
/// `x!!` for the rest.
fn check_arg(cx: &Cx<'_, '_>, a: &mut Expr, env: &Env) -> bool {
    if cx.ty(a, env).null != Null::Nullable
        || matches!(a.kind, ExprKind::Lit(_) | ExprKind::Spread(_))
    {
        return false;
    }
    if matches!(&a.kind, ExprKind::Cast { ty, .. } if !ty.is_primitive()) {
        if let ExprKind::Cast { ty, e } =
            std::mem::replace(&mut a.kind, ExprKind::Lit(Literal::Null))
        {
            a.kind = ExprKind::NotNullCast { ty, e };
        }
        cx.clear_memo();
    } else {
        wrap_not_null(cx, a);
    }
    true
}

/// Whether an array expression of type `arg_ty` can be spread (`*arr`) into a `vararg` parameter
/// of JVM array type `param_ty` (primitive arrays require matching primitive element types;
/// reference arrays spread covariantly as `Array<out T>`).
fn array_spread_compatible(arg_ty: &JType, param_ty: &JType) -> bool {
    let (JType::Array(ae), JType::Array(pe)) = (arg_ty, param_ty) else {
        return false;
    };
    match (&**ae, &**pe) {
        (JType::Prim(a), JType::Prim(b)) => a == b,
        (JType::Prim(_), _) | (_, JType::Prim(_)) => false,
        _ => true,
    }
}

/// Wraps an unspliced array argument passed to a `vararg` parameter in `ExprKind::Spread`
/// (`*arr`) when it is non-null (or proven non-null via `maybe_not_null_in_slot`, never emitting
/// unprovable `!!` and never spreading `null`).
fn maybe_spread_vararg_arg(
    cx: &Cx<'_, '_>,
    arg: &mut Expr,
    param_ty: &JType,
    env: &Env,
    site_prov: Option<dexrs_ast::Provenance>,
    use_slot: Option<u32>,
) -> bool {
    if matches!(arg.kind, ExprKind::Spread(_) | ExprKind::Lit(Literal::Null))
        || !array_spread_compatible(&arg.ty, param_ty)
    {
        return false;
    }
    if !cx.ty(arg, env).null.dereferenceable()
        && !maybe_not_null_in_slot(cx, arg, env, site_prov, use_slot, false)
    {
        return false;
    }
    let prov = arg.prov;
    let ty = arg.ty.clone();
    let inner = std::mem::replace(arg, Expr::lit(Literal::Null, JType::Null));
    *arg = Expr::new(ExprKind::Spread(Box::new(inner)), ty, prov);
    cx.clear_memo();
    true
}

fn maybe_not_null(cx: &Cx<'_, '_>, e: &mut Expr, env: &Env) -> bool {
    if needs_deref_not_null(cx, e, env) {
        wrap_not_null(cx, e);
        true
    } else {
        false
    }
}

/// Whether expression `e` is pure and cannot throw or mutate state (so throwing NPE on a
/// receiver `r!!` before evaluating `e` has identical observable behavior to Dalvik
/// evaluating `e` before throwing NPE on `r`).
pub(super) fn is_pure_sibling_arg(e: &Expr) -> bool {
    matches!(
        e.kind,
        ExprKind::Lit(_)
            | ExprKind::Local(_)
            | ExprKind::This
            | ExprKind::OuterThis(_)
            | ExprKind::ObjectRef(_)
            | ExprKind::ClassLit(_)
    )
}

/// Whether evaluating and converting `value` for assignment to `target` emits no call or side
/// effect (a value class like `kotlin.Result` assigned into an `Object` field lowers to
/// `Result.box-impl` before `iput`, so `target`'s receiver cannot eagerly throw `NPE` before it).
fn assign_value_is_pure(cx: &Cx<'_, '_>, target: &Expr, value: &Expr) -> bool {
    if !is_pure_sibling_arg(value) {
        return false;
    }
    if let ExprKind::Field { field, .. } = target.kind {
        let s = cx.program().symbols();
        if s.field(field).ty == cx.known.object
            && value
                .ty
                .class_id()
                .is_some_and(|tid| s.type_desc(tid) == "Lkotlin/Result;")
        {
            return false;
        }
    }
    true
}

/// Adds `!!` to a nullable non-`null`-literal expression at a dereference only when no sibling
/// arguments can have observable effects before the dereference's own NPE (exact evaluation
/// order and exceptions), or when Dalvik bytecode proves the receiver non-null at `site_prov`.
fn maybe_not_null_deref(
    cx: &Cx<'_, '_>,
    e: &mut Expr,
    env: &Env,
    site_prov: Option<dexrs_ast::Provenance>,
    no_sibling_effects: bool,
) -> bool {
    let k = cx.ty(e, env);
    if k.null.dereferenceable() || matches!(e.kind, ExprKind::Lit(Literal::Null)) {
        return false;
    }
    let ok = no_sibling_effects || expr_proven_non_null(cx, e, site_prov, Some(0), false);
    if ok {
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
            // `throw null` throws a `NullPointerException`; Kotlin takes no nullable value there.
            Stmt::Throw(e) if matches!(e.kind, ExprKind::Lit(Literal::Null)) => {
                wrap_not_null(cx, e);
                changed = true;
            }
            Stmt::Throw(e)
            | Stmt::Synchronized { lock: e, .. }
            | Stmt::ForEach { iter: e, .. }
            | Stmt::ForIn { range: e, .. } => {
                if maybe_not_null_deref(cx, e, env, e.prov, true) {
                    changed = true;
                }
            }
            // A return, a store or an initialiser is not a dereference: `!!` there would throw
            // where the original's `check-cast` lets `null` through (`docs/KOTLIN.md` §3.3,
            // §5.3); the checker drops the method a tier instead (`kotlin: platform value
            // needs a type`). Exceptions: a call that surely returns non-null, or a value
            // `dexrs-types` proves `Nullability::NotNull` at that use site.
            Stmt::Return(Some(e)) => {
                let ret = cx.return_type();
                // A `MemberAst::Method` with `m.kotlin.is_none()` prints via `kt_fun_from_jvm` as
                // nullable `: T?` (except `override fun toString(): String`), even when
                // `UnitSignatures::kotlin_method` holds a non-null metadata slot (e.g. an unfolded
                // Kotlin property getter). Never force `!!` into a printed nullable return slot.
                let printed_ret_non_null = match cx.method {
                    Some(m) if m.kotlin.is_none() && !m.hidden => {
                        let s = cx.program().symbols();
                        m.ret_non_null
                            || ret.as_ref().is_some_and(KTy::is_plain_prim)
                            || !m.kind.is_static()
                                && !m.is_private
                                && m.params.is_empty()
                                && s.get_string(s.method(m.id).name) == Some("toString")
                                && ret.as_ref().is_some_and(|r| {
                                    r.ty.class_id()
                                        .is_some_and(|tid| s.type_desc(tid) == "Ljava/lang/String;")
                                })
                    }
                    _ => ret.as_ref().is_some_and(|r| {
                        r.null == Null::NotNull && !matches!(r.ty, JType::TypeVar { .. })
                    }),
                };
                let unboxes = cx.scope.ret().is_some_and(JType::is_primitive);
                if printed_ret_non_null
                    && (maybe_not_null_in_slot(cx, e, env, e.prov, None, true)
                        || (unboxes && unbox(cx, e, env)))
                {
                    changed = true;
                } else if let Some(JType::TypeVar { .. }) = ret.as_ref().map(|r| &r.ty) {
                    // Into a type-parameter return, a nullable value takes the unchecked cast
                    // `x as T`: kotlinc emits no check for a cast to a type parameter, the
                    // original returns the value as is.
                    if !cx.ty(e, env).null.dereferenceable()
                        && !matches!(e.kind, ExprKind::NotNullCast { .. } | ExprKind::Lit(_))
                    {
                        if let Some(r) = ret {
                            let ty = r.ty.clone();
                            let inner = std::mem::replace(e, Expr::lit(Literal::Null, JType::Null));
                            *e = Expr::synth(
                                ExprKind::NotNullCast {
                                    ty: ty.clone(),
                                    e: Box::new(inner),
                                },
                                ty,
                            );
                            cx.clear_memo();
                            changed = true;
                        }
                    }
                }
            }
            Stmt::Declare {
                local,
                init: Some(init),
            } if !matches!(init.kind, ExprKind::LocalDelegate(_)) => {
                let explicit_non_null = cx
                    .locals
                    .get(local.index())
                    .and_then(|d| d.kotlin.as_ref())
                    .is_some_and(|kl| {
                        kl.explicit_type && cx.local_type(*local).null == Null::NotNull
                    });
                if explicit_non_null
                    && maybe_not_null_in_slot(cx, init, env, init.prov, None, false)
                {
                    changed = true;
                    declare_in_cx(cx, *local, init, env);
                }
            }
            Stmt::Expr(e) => {
                let expr_prov = e.prov;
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
                    if slot.null == Null::NotNull {
                        if maybe_not_null_in_slot(cx, value, env, expr_prov, None, false) {
                            changed = true;
                        } else if let ExprKind::Local(l) = target.kind {
                            if cx.ty(value, env).null == Null::Nullable {
                                cx.want_nullable(l);
                            }
                        }
                    }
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
        rewrite_deref_not_null_expr,
        rewrite_deref_not_null_stmts,
    );
    let expr_prov = e.prov;
    let target_no_sibling = !ctx.impure_assign_target();
    match &mut e.kind {
        ExprKind::Field { obj: Some(r), .. }
        | ExprKind::PropertyRead { recv: Some(r), .. }
        | ExprKind::CallableRef { recv: Some(r), .. } => {
            if !matches!(r.kind, ExprKind::Super | ExprKind::OuterSuper(_))
                && maybe_not_null_deref(cx, r, env, expr_prov, target_no_sibling)
            {
                changed = true;
            }
        }
        ExprKind::Call {
            recv,
            target,
            kind,
            args,
            ..
        } => {
            let has_recv = recv.is_some();
            let pure_args = args.iter().all(is_pure_sibling_arg);
            if let Some(r) = recv.as_deref_mut() {
                if !matches!(r.kind, ExprKind::Super | ExprKind::OuterSuper(_))
                    && maybe_not_null_deref(cx, r, env, expr_prov, pure_args)
                {
                    changed = true;
                }
            }
            if let InvokeTarget::Method(m) = target {
                if let Some(r) = recv.as_deref_mut() {
                    if maybe_cast_raw_projected_recv(cx, r, *m, env, expr_prov, pure_args) {
                        changed = true;
                    }
                }
                if let Some(params) = cx.params_of(*m, *kind) {
                    if params.len() == args.len() {
                        // The last argument that is more than a local or constant: one
                        // before it cannot take a check of its own.
                        let effect = args.iter().rposition(|a| !is_pure_sibling_arg(a));
                        for (idx, (a, slot)) in args.iter_mut().zip(&params).enumerate() {
                            let use_slot = u32::try_from(idx + usize::from(has_recv)).ok();
                            if slot.null == Null::NotNull
                                && (maybe_not_null_in_slot(cx, a, env, expr_prov, use_slot, false)
                                    || (is_jvm_prim_param(cx, *m, idx) && unbox(cx, a, env))
                                    || (effect.is_none_or(|e| e <= idx)
                                        && *kind == InvokeKind::Static
                                        && callee_checks_arg(cx, *m, idx)
                                        && check_arg(cx, a, env)))
                            {
                                changed = true;
                            }
                        }
                        if let Some(vi) = cx.call_vararg_param(*m) {
                            if vi + 1 == args.len() {
                                let use_slot = u32::try_from(vi + usize::from(has_recv)).ok();
                                if let (Some(arg), Some(slot)) = (args.get_mut(vi), params.get(vi))
                                {
                                    if maybe_spread_vararg_arg(
                                        cx, arg, &slot.ty, env, expr_prov, use_slot,
                                    ) {
                                        changed = true;
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
        ExprKind::ExternCall {
            recv: Some(r),
            args,
            ..
        } => {
            if !matches!(r.kind, ExprKind::Super | ExprKind::OuterSuper(_))
                && maybe_not_null_deref(cx, r, env, expr_prov, args.is_empty())
            {
                changed = true;
            }
        }
        ExprKind::SynthCall {
            recv: Some(r),
            name,
            args,
            ..
        } => {
            // `uppercase()` / `lowercase()` lower to `toUpperCase(Locale.ROOT)`, which reads
            // `Locale.ROOT` before dereferencing `recv`, so eager `!!` before `Locale.ROOT` is
            // only sound when `r` is already proven non-null.
            let pure_args = args.is_empty() && !matches!(&**name, "uppercase" | "lowercase");
            if !matches!(r.kind, ExprKind::Super | ExprKind::OuterSuper(_))
                && maybe_not_null_deref(cx, r, env, expr_prov, pure_args)
            {
                changed = true;
            }
        }
        ExprKind::New {
            outer, ctor, args, ..
        } => {
            if let Some(r) = outer.as_deref_mut() {
                if !matches!(r.kind, ExprKind::Super | ExprKind::OuterSuper(_))
                    && maybe_not_null_deref(cx, r, env, expr_prov, args.is_empty())
                {
                    changed = true;
                }
            }
            if let Some(m) = ctor {
                if let Some(params) = cx.params_of(*m, InvokeKind::Direct) {
                    if params.len() == args.len() {
                        for (idx, (a, slot)) in args.iter_mut().zip(&params).enumerate() {
                            let use_slot = u32::try_from(idx + 1).ok();
                            if slot.null == Null::NotNull
                                && (maybe_not_null_in_slot(cx, a, env, expr_prov, use_slot, false)
                                    || (is_jvm_prim_param(cx, *m, idx) && unbox(cx, a, env)))
                            {
                                changed = true;
                            }
                        }
                        if let Some(vi) = cx.call_vararg_param(*m) {
                            if vi + 1 == args.len() {
                                let use_slot = u32::try_from(vi + 1).ok();
                                if let (Some(arg), Some(slot)) = (args.get_mut(vi), params.get(vi))
                                {
                                    if maybe_spread_vararg_arg(
                                        cx, arg, &slot.ty, env, expr_prov, use_slot,
                                    ) {
                                        changed = true;
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
        ExprKind::KCall(kc) => {
            let is_instance = cx.is_instance_method(kc.target, kc.kind);
            let ext_dropped = cx.kcall_ext_recv_dropped(kc);
            let dispatch_recv_member_ext = is_instance
                && cx.has_extension_receiver(kc.target)
                && kc.args.iter().any(|a| a.param == 0);
            let nullable_ext_recv = !dispatch_recv_member_ext
                && cx
                    .scope
                    .sigs()
                    .kotlin_method(kc.target)
                    .and_then(|d| d.receiver.as_ref())
                    .is_some_and(|s| s.nullability == Nullability::Nullable);
            if let Some(r) = &mut kc.recv {
                let pure_args = kc.args.iter().all(|a| is_pure_sibling_arg(&a.value));
                if !nullable_ext_recv
                    && !matches!(r.kind, ExprKind::Super | ExprKind::OuterSuper(_))
                    && maybe_not_null_deref(cx, r, env, expr_prov, pure_args)
                {
                    changed = true;
                }
            }
            if let Some(params) = cx.kcall_params_of(kc) {
                let param_offset = usize::from(is_instance) + usize::from(ext_dropped);
                for a in &mut kc.args {
                    if let Some(slot) = params.get(a.param as usize) {
                        let use_slot = u32::try_from(param_offset + a.param as usize).ok();
                        let jvm = usize::from(ext_dropped) + a.param as usize;
                        if slot.null == Null::NotNull
                            && (maybe_not_null_in_slot(
                                cx,
                                &mut a.value,
                                env,
                                expr_prov,
                                use_slot,
                                false,
                            ) || (is_jvm_prim_param(cx, kc.target, jvm)
                                && unbox(cx, &mut a.value, env)))
                        {
                            changed = true;
                        }
                    }
                }
                if let Some(vi) = cx.kcall_vararg_param(kc) {
                    let mut at_vararg = kc.args.iter_mut().filter(|a| a.param as usize == vi);
                    if let (Some(only), None) = (at_vararg.next(), at_vararg.next()) {
                        if let Some(slot) = params.get(vi) {
                            let use_slot = u32::try_from(param_offset + vi).ok();
                            if maybe_spread_vararg_arg(
                                cx,
                                &mut only.value,
                                &slot.ty,
                                env,
                                expr_prov,
                                use_slot,
                            ) {
                                changed = true;
                            }
                        }
                    }
                }
            }
        }
        ExprKind::KNew(n) => {
            if let Some(r) = &mut n.outer {
                if !matches!(r.kind, ExprKind::Super | ExprKind::OuterSuper(_))
                    && maybe_not_null_deref(cx, r, env, expr_prov, n.args.is_empty())
                {
                    changed = true;
                }
            }
            if let Some(params) = cx.params_of(n.ctor, InvokeKind::Direct) {
                let outer_offset = usize::from(n.outer.is_some());
                for a in &mut n.args {
                    let p_idx = outer_offset + a.param as usize;
                    if let Some(slot) = params.get(p_idx) {
                        let use_slot = u32::try_from(1 + p_idx).ok();
                        if slot.null == Null::NotNull
                            && (maybe_not_null_in_slot(
                                cx,
                                &mut a.value,
                                env,
                                expr_prov,
                                use_slot,
                                false,
                            ) || (is_jvm_prim_param(cx, n.ctor, p_idx)
                                && unbox(cx, &mut a.value, env)))
                        {
                            changed = true;
                        }
                    }
                }
                if let Some(vi) = cx.kotlin_vararg_param(n.ctor) {
                    let mut at_vararg = n.args.iter_mut().filter(|a| a.param as usize == vi);
                    if let (Some(only), None) = (at_vararg.next(), at_vararg.next()) {
                        let p_idx = outer_offset + vi;
                        if let Some(slot) = params.get(p_idx) {
                            let use_slot = u32::try_from(1 + p_idx).ok();
                            if maybe_spread_vararg_arg(
                                cx,
                                &mut only.value,
                                &slot.ty,
                                env,
                                expr_prov,
                                use_slot,
                            ) {
                                changed = true;
                            }
                        }
                    }
                }
            }
        }
        ExprKind::ArrayIndex { arr, idx } => {
            if maybe_not_null_deref(cx, arr, env, expr_prov, is_pure_sibling_arg(idx)) {
                changed = true;
            }
        }
        ExprKind::ArrayLength(arr)
        | ExprKind::In { range: arr, .. }
        | ExprKind::MethodRef {
            qualifier: dexrs_ast::JRefQualifier::Expr(arr),
            ..
        } => {
            if maybe_not_null_deref(cx, arr, env, expr_prov, true) {
                changed = true;
            }
        }
        ExprKind::Unary { op, e: x } if !op.is_increment() => {
            if maybe_not_null_deref(cx, x, env, expr_prov, true) {
                changed = true;
            }
        }
        ExprKind::Elvis { default, .. } => {
            if let ElvisDefault::Throw(exc) = &mut **default {
                if maybe_not_null_deref(cx, exc, env, expr_prov, true) {
                    changed = true;
                }
            }
        }
        ExprKind::Cast { ty, e: x } if ty.is_primitive() => {
            if maybe_not_null_deref(cx, x, env, expr_prov, true) {
                changed = true;
            }
        }
        ExprKind::Cast { ty, e: x } if !ty.is_primitive() => {
            if cx.ty(x, env).null == Null::NotNull {
                if let ExprKind::Cast { ty, e: inner } =
                    std::mem::replace(&mut e.kind, ExprKind::Lit(Literal::Null))
                {
                    e.kind = ExprKind::NotNullCast { ty, e: inner };
                    cx.clear_memo();
                    changed = true;
                }
            }
        }
        ExprKind::Spread(x) => {
            if maybe_not_null_in_slot(cx, x, env, expr_prov, None, false) {
                changed = true;
            }
        }
        ExprKind::Assign {
            target,
            op: None,
            value,
        } => {
            if cx.ty(target, env).null == Null::NotNull
                && maybe_not_null_in_slot(cx, value, env, expr_prov, None, false)
            {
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
    if let ExprKind::Spread(inner) = &mut arg.kind {
        // Never wrap `Spread` in a `Cast` (`(*arr) as ...` is invalid Kotlin); cast inside `*`.
        let kp_non_null =
            kp_opt.map(|opt| opt.as_ref().map(|k| k.clone().with_null(Null::NotNull)));
        if insert_overload_cast(cx, inner, raw_opt, kp_non_null.as_ref(), env) {
            arg.ty = inner.ty.clone();
            return true;
        }
        return false;
    }
    let Some(Some(raw)) = raw_opt else {
        return false;
    };
    let kp = kp_opt.and_then(|x| x.as_ref());
    let at = cx.ty(arg, env);
    let is_null = matches!(arg.kind, ExprKind::Lit(Literal::Null));
    let already_cast = matches!(
        &arg.kind,
        ExprKind::Cast { ty, .. } | ExprKind::NotNullCast { ty, .. } if ty == raw
    );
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
    let non_null = !is_null
        && !raw.is_primitive()
        && (kp.is_some_and(|k| k.null == Null::NotNull) || matches!(raw, JType::TypeVar { .. }));
    *arg = Expr {
        kind: if non_null {
            ExprKind::NotNullCast {
                ty: raw.clone(),
                e: Box::new(inner),
            }
        } else {
            ExprKind::Cast {
                ty: raw.clone(),
                e: Box::new(inner),
            }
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

pub(super) type ExprFn =
    fn(&Cx<'_, '_>, &mut Expr, &mut Env, ExprCtx<'_>, &mut Vec<LocalId>, usize) -> bool;
pub(super) type StmtFn =
    fn(&Cx<'_, '_>, &mut [Stmt], &mut Env, &mut Vec<LocalId>, usize) -> (bool, bool);

fn declare_in_cx(cx: &Cx<'_, '_>, local: LocalId, init: &Expr, env: &Env) {
    if let Some(d) = cx.locals.get(local.index()) {
        if matches!(init.kind, ExprKind::LocalDelegate(_)) {
            cx.declare(local, cx.local_type(local));
        } else if let Some(kl) = &d.kotlin {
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
pub(super) fn rewrite_stmt_exprs(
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
            if let ExprKind::Assign { target, value, op } = &mut e.kind {
                let target_ctx = if assign_value_is_pure(cx, target, value) {
                    ExprCtx::None
                } else {
                    ExprCtx::ImpureAssignTarget
                };
                if fe(cx, target, env, target_ctx, mutated, depth) {
                    changed = true;
                }
                if fe(cx, value, env, ExprCtx::None, mutated, depth) {
                    changed = true;
                }
                if let ExprKind::Local(l) = target.kind {
                    let non_null = cx.assigns_non_null(l, *op, value, env);
                    mutated.push(l);
                    env.kill(l, cx);
                    if non_null {
                        env.add(l, Fact::NotNull, cx);
                    }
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
            if cx.declares_non_null(*local, init, env) {
                env.add(*local, Fact::NotNull, cx);
            }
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
                env.keep_non_null(&em, &[&else_env], cx);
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
                env.keep_non_null(&tm, &[&then_env], cx);
            } else {
                kill_logged(cx, mutated, before_then, env);
                let m = mutated.get(before_then..).unwrap_or(&[]).iter();
                env.keep_non_null(&m.copied().collect(), &[&then_env, &else_env], cx);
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

pub(super) fn visit_expr_mut(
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
        | ExprKind::NotNullCast { e: x, .. }
        | ExprKind::LocalDelegate(x)
        | ExprKind::Spread(x)
        | ExprKind::ComposeConsume { local: x, .. }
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
            let target_ctx = if assign_value_is_pure(cx, target, value) {
                ExprCtx::None
            } else {
                ExprCtx::ImpureAssignTarget
            };
            if fe(cx, target, env, target_ctx, mutated, depth) {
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
        ExprKind::StructEq { l, r, .. } => {
            if fe(cx, l, env, ExprCtx::None, mutated, depth) {
                changed = true;
            }
            if fe(cx, r, env, ExprCtx::None, mutated, depth) {
                changed = true;
            }
        }
        ExprKind::IsInitialized { recv: Some(r), .. } => {
            if fe(cx, r, env, ExprCtx::None, mutated, depth) {
                changed = true;
            }
        }
        ExprKind::KNew(n) => {
            if let Some(o) = &mut n.outer {
                if fe(cx, o, env, ExprCtx::None, mutated, depth) {
                    changed = true;
                }
            }
            for a in &mut n.args {
                if cx.exhausted() {
                    break;
                }
                if fe(cx, &mut a.value, env, ExprCtx::None, mutated, depth) {
                    changed = true;
                }
            }
        }
        _ => {}
    }
    changed
}

// ============================================================================================
// Raw-supertype override alignment, single-use lambda inlining, local generic specialisation,
// and straight-line incompatible-overwrite local splitting
// ============================================================================================

/// For a synthetic/anonymous/local JVM class (`class.kotlin.is_none()`) implementing a raw
/// generic supertype (`args.is_empty()`, printed by `kt_supertype_ty` as `I<Any?, ..>`), aligns
/// any `override` method's `KotlinFunDecl` parameters whose overridden `KmFunction` parameter is
/// an unbounded type parameter of `I` to `Any?`. Fixes `FlowCollector<Any?>.emit(value: Any?)`
/// on inlined `Flow` operators (`filter`/`map`/`fold`).
fn align_raw_super_override_params(
    class: &mut ClassAst,
    facts: &UnitFacts<'_>,
    known: &Known,
    fuel: &mut Fuel,
) -> bool {
    if class.kotlin.is_some() || fuel.consume(1).is_err() {
        return false;
    }
    let Some(planned) = facts
        .plan
        .kotlin()
        .and_then(|k| k.as_any().downcast_ref::<crate::plan::KotlinPlanned>())
    else {
        return false;
    };
    let s = facts.program.symbols();

    let mut raw_supers: Vec<&crate::km::KmClass> = Vec::new();
    for st in class.superclass.iter().chain(&class.interfaces) {
        if let JType::Class { ty, args, .. } = st {
            if !args.is_empty() {
                continue;
            }
            let kc = planned
                .program
                .library()
                .metadata(*ty)
                .or_else(|| {
                    facts
                        .program
                        .class(*ty)
                        .and_then(|d| planned.program.metadata(d.id))
                })
                .and_then(|m| match &m.metadata {
                    crate::metadata::KotlinMetadata::Class(kc)
                        if !kc.type_parameters.is_empty() =>
                    {
                        Some(kc)
                    }
                    _ => None,
                });
            if let Some(kc) = kc {
                raw_supers.push(kc);
            }
        }
    }
    if raw_supers.is_empty() {
        return false;
    }

    let mut changed = false;
    for member in &mut class.members {
        let MemberAst::Method(m) = member else {
            continue;
        };
        if m.hidden.is_some() {
            continue;
        }
        let Some(kf) = m.kotlin.as_deref_mut() else {
            continue;
        };
        if !kf.modifiers.flags.contains(dexrs_ast::KFlags::OVERRIDE) || fuel.consume(1).is_err() {
            continue;
        }
        let Some(msym) = s.get_method(m.id) else {
            continue;
        };
        let Some(mname) = s.get_string(msym.name) else {
            continue;
        };
        let mdesc = s.proto_descriptor(msym.proto);

        // Only the overridden function with this exact JVM descriptor: a name-and-arity match
        // could be another overload.
        let matched = raw_supers.iter().find_map(|kc| {
            let km_fn = kc.functions.iter().find(|f| {
                f.signature
                    .as_ref()
                    .is_some_and(|sig| sig.name == mname && sig.descriptor == mdesc)
            })?;
            Some((*kc, km_fn))
        });
        let Some((kc, km_fn)) = matched else {
            continue;
        };
        for (kp, km_p) in kf.params.iter_mut().zip(&km_fn.value_parameters) {
            // A parameter the original checks stays non-null (widening it would drop the
            // check).
            if body_checks_param(planned, &m.body, kp.local) {
                continue;
            }
            if let crate::km::KmClassifier::TypeParameter(tp_id) = &km_p.type_.classifier {
                let unbounded = kc
                    .type_parameters
                    .iter()
                    .any(|tp| tp.id == *tp_id && tp.upper_bounds.is_empty());
                if unbounded && !km_p.type_.flags.is_definitely_non_null() {
                    let want = KType::nullable(JType::class(known.object));
                    if kp.ty != want {
                        kp.ty = want.clone();
                        if let Some(d) = m.body.local_mut(kp.local) {
                            d.kotlin = Some(dexrs_ast::KLocal {
                                null: want.null(),
                                ty: want,
                                explicit_type: false,
                            });
                        }
                        changed = true;
                    }
                }
            }
        }
    }
    changed
}

/// Inlines a single-use immediately-preceding lambda local declaration (`var f = { .. }; call(f)`
/// -> `call { .. }`) when the next statement does not mutate any local captured by the lambda.
fn inline_single_use_lambdas(body: &mut Body, scope: &Scope<'_>, fuel: &mut Fuel) -> bool {
    // Kotlin function types: a cast of a lambda to one is a no-op (no SAM conversion, no
    // overload choice), so it may go when the lambda moves into its argument slot.
    let s = scope.program().symbols();
    let fn_types: BTreeSet<dexrs_model::TypeId> = (0..=22)
        .filter_map(|n| s.lookup_type(&format!("Lkotlin/jvm/functions/Function{n};")))
        .chain(s.lookup_type("Lkotlin/Function;"))
        .collect();
    if fuel.consume(1).is_err() {
        return false;
    }
    let mut use_counts = vec![0usize; body.locals.len()];
    let w = dexrs_idioms::walk::for_each_expr(&body.stmts, &mut |e| {
        if let ExprKind::Local(id) = e.kind {
            if let Some(slot) = use_counts.get_mut(id.index()) {
                *slot = slot.saturating_add(1);
            }
        }
    });
    if w.truncated {
        return false;
    }
    inline_single_use_lambdas_stmts(&mut body.stmts, &use_counts, &fn_types, fuel, 0)
}

fn inline_single_use_lambdas_stmts(
    stmts: &mut Vec<Stmt>,
    use_counts: &[usize],
    fn_types: &BTreeSet<dexrs_model::TypeId>,
    fuel: &mut Fuel,
    depth: usize,
) -> bool {
    if depth > LEG_DEPTH || fuel.consume(1).is_err() {
        return false;
    }
    let mut changed = false;
    // Recurse into nested blocks/lambdas first.
    for s in stmts.iter_mut() {
        if fuel.remaining() == 0 {
            break;
        }
        match s {
            Stmt::Nested(inner)
            | Stmt::While { body: inner, .. }
            | Stmt::DoWhile { body: inner, .. }
            | Stmt::For { body: inner, .. }
            | Stmt::ForEach { body: inner, .. }
            | Stmt::ForIn { body: inner, .. }
            | Stmt::Synchronized { body: inner, .. }
            | Stmt::ComposeKey { body: inner, .. } => {
                changed |=
                    inline_single_use_lambdas_stmts(inner, use_counts, fn_types, fuel, depth + 1);
            }
            Stmt::If { then, else_, .. } => {
                changed |=
                    inline_single_use_lambdas_stmts(then, use_counts, fn_types, fuel, depth + 1);
                changed |=
                    inline_single_use_lambdas_stmts(else_, use_counts, fn_types, fuel, depth + 1);
            }
            Stmt::Switch { cases, .. } => {
                for c in cases {
                    changed |= inline_single_use_lambdas_stmts(
                        &mut c.body,
                        use_counts,
                        fn_types,
                        fuel,
                        depth + 1,
                    );
                }
            }
            Stmt::Try {
                body: tb,
                catches,
                finally,
                ..
            } => {
                changed |=
                    inline_single_use_lambdas_stmts(tb, use_counts, fn_types, fuel, depth + 1);
                for c in catches {
                    changed |= inline_single_use_lambdas_stmts(
                        &mut c.body,
                        use_counts,
                        fn_types,
                        fuel,
                        depth + 1,
                    );
                }
                if let Some(f) = finally {
                    changed |=
                        inline_single_use_lambdas_stmts(f, use_counts, fn_types, fuel, depth + 1);
                }
            }
            Stmt::Expr(e) | Stmt::Return(Some(e)) | Stmt::Declare { init: Some(e), .. } => {
                changed |= inline_single_use_lambdas_expr(e, use_counts, fn_types, fuel, depth + 1);
            }
            _ => {}
        }
    }

    let mut i = 0usize;
    while i + 1 < stmts.len() {
        if fuel.consume(1).is_err() {
            break;
        }
        // A lambda, bare or under casts to Kotlin function types only (a cast to a SAM
        // interface may pick an overload; that declaration stays).
        let candidate = match stmts.get(i) {
            Some(Stmt::Declare {
                local,
                init: Some(init),
            }) if use_counts.get(local.index()).copied() == Some(1)
                && lambda_under_fn_casts(init, fn_types, 0) =>
            {
                Some(*local)
            }
            _ => None,
        };
        let Some(local) = candidate else {
            i += 1;
            continue;
        };
        let Some(next) = stmts.get(i + 1) else {
            break;
        };
        // The use must be an argument the next statement evaluates exactly once, on every path
        // (not inside a nested lambda, a conditional, a safe call or a `try`): the lambda is
        // then created once, at the same point relative to every other effect of `next`.
        if !stmt_uses_local_as_call_arg(next, local) {
            i += 1;
            continue;
        }
        // Ensure `next` does not assign to any local referenced in `init`.
        let mut init_reads = BTreeSet::new();
        let mut init_walk_ok = false;
        if let Some(Stmt::Declare {
            init: Some(init), ..
        }) = stmts.get(i)
        {
            let w = dexrs_idioms::walk::for_each_expr_in(init, &mut |e| {
                if let ExprKind::Local(id) = e.kind {
                    init_reads.insert(id);
                }
            });
            init_walk_ok = !w.truncated;
        }
        let mut next_writes = BTreeSet::new();
        let w =
            dexrs_idioms::walk::for_each_expr(std::slice::from_ref(next), &mut |e| match &e.kind {
                ExprKind::Assign { target, .. } => {
                    if let ExprKind::Local(id) = target.kind {
                        next_writes.insert(id);
                    }
                }
                ExprKind::Unary { op, e: inner } if op.is_increment() => {
                    if let ExprKind::Local(id) = inner.kind {
                        next_writes.insert(id);
                    }
                }
                _ => {}
            });
        if !init_walk_ok || w.truncated || init_reads.iter().any(|l| next_writes.contains(l)) {
            i += 1;
            continue;
        }
        let Some(Stmt::Declare {
            init: Some(init), ..
        }) = stmts.get(i)
        else {
            i += 1;
            continue;
        };
        let mut slot = Some(strip_fn_casts(init.clone()));
        let replaced = match stmts.get_mut(i + 1) {
            Some(Stmt::Expr(e) | Stmt::Return(Some(e)) | Stmt::Declare { init: Some(e), .. }) => {
                replace_direct_call_arg(e, local, &mut slot, 0)
            }
            _ => false,
        };
        if replaced {
            // The declaration goes only once its single use took the lambda.
            stmts.remove(i);
            changed = true;
        } else {
            i += 1;
        }
    }
    changed
}

fn lambda_under_fn_casts(e: &Expr, fn_types: &BTreeSet<dexrs_model::TypeId>, depth: usize) -> bool {
    if depth > LEG_DEPTH {
        return false;
    }
    match &e.kind {
        ExprKind::KLambda(_) => true,
        ExprKind::Cast { ty, e: x } | ExprKind::NotNullCast { ty, e: x } => {
            ty.class_id().is_some_and(|t| fn_types.contains(&t))
                && lambda_under_fn_casts(x, fn_types, depth + 1)
        }
        _ => false,
    }
}

fn strip_fn_casts(mut e: Expr) -> Expr {
    for _ in 0..=LEG_DEPTH {
        match e.kind {
            ExprKind::Cast { e: x, .. } | ExprKind::NotNullCast { e: x, .. } => e = *x,
            _ => break,
        }
    }
    e
}

/// Whether `e` is evaluated whenever its parent is, with no lambda, condition, safe call or
/// handler in between (the positions [`replace_direct_call_arg`] enters).
fn eager_children_mut(e: &mut Expr, f: &mut dyn FnMut(&mut Expr) -> bool) -> bool {
    match &mut e.kind {
        ExprKind::Call { recv, args, .. }
        | ExprKind::SynthCall { recv, args, .. }
        | ExprKind::ExternCall { recv, args, .. } => {
            if let Some(r) = recv {
                if f(r) {
                    return true;
                }
            }
            args.iter_mut().any(&mut *f)
        }
        ExprKind::New {
            outer,
            args,
            body: None,
            ..
        } => {
            if let Some(o) = outer {
                if f(o) {
                    return true;
                }
            }
            args.iter_mut().any(&mut *f)
        }
        ExprKind::KCall(kc) => {
            if let Some(r) = &mut kc.recv {
                if f(r) {
                    return true;
                }
            }
            kc.args.iter_mut().any(|a| f(&mut a.value))
        }
        ExprKind::KNew(n) => {
            if let Some(o) = &mut n.outer {
                if f(o) {
                    return true;
                }
            }
            n.args.iter_mut().any(|a| f(&mut a.value))
        }
        ExprKind::Cast { e: x, .. } | ExprKind::NotNullCast { e: x, .. } | ExprKind::NotNull(x) => {
            f(x)
        }
        ExprKind::Assign {
            value, op: None, ..
        } => f(value),
        _ => false,
    }
}

fn local_under_casts_mut(a: &mut Expr, target: LocalId, depth: usize) -> Option<&mut Expr> {
    if matches!(a.kind, ExprKind::Local(l) if l == target) {
        return Some(a);
    }
    if depth > LEG_DEPTH {
        return None;
    }
    match &mut a.kind {
        ExprKind::Cast { e, .. } | ExprKind::NotNullCast { e, .. } => {
            local_under_casts_mut(e, target, depth + 1)
        }
        _ => None,
    }
}

/// Replaces the one argument `Local(target)` (possibly under casts) of a call reached through
/// eagerly evaluated positions of `e` with `slot`'s expression.
fn replace_direct_call_arg(
    e: &mut Expr,
    target: LocalId,
    slot: &mut Option<Expr>,
    depth: usize,
) -> bool {
    if depth > LEG_DEPTH || slot.is_none() {
        return false;
    }
    let is_call = matches!(
        e.kind,
        ExprKind::Call { .. }
            | ExprKind::SynthCall { .. }
            | ExprKind::ExternCall { .. }
            | ExprKind::KCall(_)
            | ExprKind::New { body: None, .. }
            | ExprKind::KNew(_)
    );
    if is_call {
        let mut done = false;
        let mut put = |a: &mut Expr| -> bool {
            let Some(cur) = local_under_casts_mut(a, target, 0) else {
                return false;
            };
            if let Some(v) = slot.take() {
                let prov = cur.prov;
                *cur = v;
                if cur.prov.is_none() {
                    cur.prov = prov;
                }
                done = true;
            }
            true
        };
        let args_hit = match &mut e.kind {
            ExprKind::Call { args, .. }
            | ExprKind::SynthCall { args, .. }
            | ExprKind::ExternCall { args, .. }
            | ExprKind::New { args, .. } => args.iter_mut().any(&mut put),
            ExprKind::KCall(kc) => kc.args.iter_mut().any(|a| put(&mut a.value)),
            ExprKind::KNew(n) => n.args.iter_mut().any(|a| put(&mut a.value)),
            _ => false,
        };
        if args_hit {
            return done;
        }
    }
    eager_children_mut(e, &mut |c| {
        replace_direct_call_arg(c, target, slot, depth + 1)
    })
}

fn inline_single_use_lambdas_expr(
    e: &mut Expr,
    use_counts: &[usize],
    fn_types: &BTreeSet<dexrs_model::TypeId>,
    fuel: &mut Fuel,
    depth: usize,
) -> bool {
    if depth > LEG_DEPTH || fuel.consume(1).is_err() {
        return false;
    }
    let mut changed = false;
    match &mut e.kind {
        ExprKind::KLambda(kl) => {
            changed |= inline_single_use_lambdas_stmts(
                &mut kl.body.stmts,
                use_counts,
                fn_types,
                fuel,
                depth + 1,
            );
            if let Some(v) = &mut kl.body.value {
                changed |= inline_single_use_lambdas_expr(v, use_counts, fn_types, fuel, depth + 1);
            }
        }
        _ => {
            e.for_each_child_mut(|ch| {
                changed |=
                    inline_single_use_lambdas_expr(ch, use_counts, fn_types, fuel, depth + 1);
            });
        }
    }
    changed
}

fn stmt_uses_local_as_call_arg(stmt: &Stmt, target: LocalId) -> bool {
    let (Stmt::Expr(expr)
    | Stmt::Return(Some(expr))
    | Stmt::Declare {
        init: Some(expr), ..
    }) = stmt
    else {
        return false;
    };
    // Dry run of the replacement on a copy.
    let mut probe = expr.clone();
    let mut slot = Some(Expr::lit(Literal::Null, JType::Null));
    replace_direct_call_arg(&mut probe, target, &mut slot, 0)
}

/// The elements of a fresh array literal `e`, a zero-length `new T[0]`, or `Arrays.copyOf(literal, n)`
/// with `n` its length (kotlinc's spread of a literal).
fn fresh_array_elems(symbols: &dexrs_model::Symbols, e: &Expr) -> Option<usize> {
    match &e.kind {
        ExprKind::ArrayLit(elems)
        | ExprKind::NewArray {
            init: Some(elems), ..
        } => {
            if elems.len() == 1
                && elems.first().is_some_and(|only| {
                    matches!(only.ty, JType::Array(_) | JType::Null)
                        || matches!(only.kind, ExprKind::Lit(Literal::Null))
                })
            {
                return None;
            }
            Some(elems.len())
        }
        ExprKind::NewArray {
            dims, init: None, ..
        } if dims.len() == 1
            && matches!(
                dims.first().map(|d| &d.kind),
                Some(ExprKind::Lit(Literal::Int(0)))
            ) =>
        {
            Some(0)
        }
        ExprKind::Cast {
            ty: JType::Array(_),
            e: inner,
        } => fresh_array_elems(symbols, inner),
        ExprKind::Call {
            recv: None,
            target: InvokeTarget::Method(method),
            kind: InvokeKind::Static,
            args,
            ..
        } => {
            let sym = symbols.get_method(*method)?;
            if symbols.type_desc(sym.class) != "Ljava/util/Arrays;"
                || symbols.get_string(sym.name) != Some("copyOf")
            {
                return None;
            }
            let [arr, len] = args.as_slice() else {
                return None;
            };
            let n = fresh_array_elems(symbols, arr)?;
            match len.kind {
                ExprKind::Lit(Literal::Int(k)) if usize::try_from(k).ok() == Some(n) => Some(n),
                _ => None,
            }
        }
        _ => None,
    }
}

fn take_fresh_array_elems(e: Expr) -> Vec<Expr> {
    match e.kind {
        ExprKind::ArrayLit(elems)
        | ExprKind::NewArray {
            init: Some(elems), ..
        } => elems,
        ExprKind::Cast { e: inner, .. } => take_fresh_array_elems(*inner),
        ExprKind::Call { mut args, .. } => {
            let arr = args.swap_remove(0);
            take_fresh_array_elems(arr)
        }
        _ => Vec::new(),
    }
}

/// Whether the framework method `name` with descriptor `desc` of the class `class_desc` takes a
/// `null` vararg array to mean no arguments, as its documentation says: the call without the
/// vararg, which passes an empty array, does the same.
#[must_use]
pub fn null_vararg_is_empty(class_desc: &str, name: &str, desc: &str) -> bool {
    matches!(
        (class_desc, name, desc),
        (
            "Ljava/lang/Class;",
            "getMethod" | "getDeclaredMethod",
            "(Ljava/lang/String;[Ljava/lang/Class;)Ljava/lang/reflect/Method;"
        ) | (
            "Ljava/lang/Class;",
            "getConstructor" | "getDeclaredConstructor",
            "([Ljava/lang/Class;)Ljava/lang/reflect/Constructor;"
        ) | (
            "Ljava/lang/reflect/Method;",
            "invoke",
            "(Ljava/lang/Object;[Ljava/lang/Object;)Ljava/lang/Object;"
        ) | (
            "Ljava/lang/reflect/Constructor;",
            "newInstance",
            "([Ljava/lang/Object;)Ljava/lang/Object;"
        )
    )
}

/// Whether `arg`, passed to the vararg slot of `method`, is a literal `null` that means no
/// arguments ([`null_vararg_is_empty`]).
fn is_empty_null_vararg(symbols: &dexrs_model::Symbols, method: MethodId, arg: &Expr) -> bool {
    matches!(
        dexrs_idioms::walk::strip_casts(arg).kind,
        ExprKind::Lit(Literal::Null)
    ) && symbols.get_method(method).is_some_and(|m| {
        null_vararg_is_empty(
            symbols.type_desc(m.class),
            symbols.get_string(m.name).unwrap_or(""),
            &symbols.proto_descriptor(m.proto),
        )
    })
}

/// The type argument a call of `method`, a Kotlin function whose one type parameter is its
/// `vararg` element's, needs once the elements of the array literal `lit` are its arguments:
/// kotlinc allocates an array of the type it infers for `T`, which is not the literal's when
/// the elements' own types differ from it (`listOf<Any>(1, 0.5f)`, two subclasses of one
/// sealed class). `None` when every element has the literal's element type, or when the type
/// cannot be written so (a generic class, a nullable element).
fn vararg_type_arg(
    cx: &Cx<'_, '_>,
    method: MethodId,
    lit: Option<&Expr>,
    env: &mut Env,
) -> Option<JType> {
    let mut lit = lit?;
    while let ExprKind::Cast { e, .. } = &lit.kind {
        lit = e;
    }
    let (
        JType::Array(elem),
        ExprKind::ArrayLit(elems)
        | ExprKind::NewArray {
            init: Some(elems), ..
        },
    ) = (&lit.ty, &lit.kind)
    else {
        return None;
    };
    let class = elem.class_id()?;
    let program = cx.program();
    let f = cx.km_function(method)?;
    let own = matches!(f.type_parameters.as_slice(), [t] if f
        .value_parameters
        .last()
        .and_then(|p| p.vararg_element_type.as_ref())
        .is_some_and(|v| matches!(v.classifier, crate::km::KmClassifier::TypeParameter(i) if i == t.id)));
    let planned = crate::pass::metadata::km_ast::planned_of(cx.scope.facts())?;
    let km = program
        .class_id(class)
        .and_then(|c| planned.program.metadata(c));
    let generic = program
        .class_decl(class)
        .is_none_or(|d| d.signature.as_deref().is_some_and(|s| s.starts_with('<')))
        || matches!(km.map(|m| &m.metadata), Some(crate::metadata::KotlinMetadata::Class(c)) if !c.type_parameters.is_empty());
    if !own || generic {
        return None;
    }
    let mut same = true;
    for x in elems {
        let k = cx.ty(x, env);
        if k.null != Null::NotNull {
            return None;
        }
        let boxed = k.ty.prim().and_then(|p| cx.known.boxed(p));
        same &= boxed.or(k.ty.class_id()) == Some(class);
    }
    (!same).then(|| JType::class(class))
}

/// Splices a fresh array literal passed to the `vararg` slot of method `m` (Java or Kotlin,
/// static or instance), or a `null` there that means no arguments, into separate arguments when
/// no other method of that name in `m`'s class could take the spliced argument list (Kotlin
/// prefers a non-`vararg` overload, which the original did not call).
fn splice_vararg_literal(cx: &Cx<'_, '_>, method: MethodId, args: &mut Vec<Expr>) -> bool {
    let program = cx.program();
    let symbols = program.symbols();
    if !cx.last_param_is_vararg(method) {
        return false;
    }
    let Some(same) = super::typing::same_name_methods(program, method, &mut || cx.step()) else {
        return false;
    };
    let Some(proto) = symbols
        .get_method(method)
        .and_then(|sym| symbols.get_proto(sym.proto))
    else {
        return false;
    };
    if args.is_empty() || args.len() != proto.params.len() {
        return false;
    }
    let Some(n) = args.last().and_then(|l| {
        if is_empty_null_vararg(symbols, method, l) {
            Some(0)
        } else {
            fresh_array_elems(symbols, l)
        }
    }) else {
        return false;
    };
    let fixed = args.len() - 1;
    let spliced = fixed + n;
    // A rival that agrees on arity is a candidate unless one of the fixed arguments (the
    // spliced elements are not inspected) cannot be passed to it.
    for rival in same.iter().filter(|x| !x.is_self) {
        let Some(rparams) = parse_param_descs(&rival.descriptor) else {
            return false;
        };
        let k = rparams.len();
        let arity_fits = if rival.access.is_varargs() {
            k.saturating_sub(1) <= spliced
        } else {
            k == spliced
        };
        if !arity_fits {
            continue;
        }
        let excluded = rparams.iter().zip(args.iter().take(fixed)).any(|(pd, a)| {
            let Some(pj) = parse_desc_jtype(program, pd) else {
                return false;
            };
            match (&pj, &a.ty) {
                (JType::Prim(x), JType::Prim(y)) => x != y,
                (JType::Class { ty: pc, .. }, JType::Class { ty: ac, .. }) => {
                    program.is_subtype(*ac, *pc) == Subtype::No
                }
                _ => false,
            }
        });
        if !excluded {
            return false;
        }
    }
    let Some(last) = args.pop() else {
        return false;
    };
    args.extend(take_fresh_array_elems(last));
    cx.clear_memo();
    true
}

/// Rewrites kotlinc's `@InlineOnly` `Int.toString(radix)` / `Long.toString(radix)` lowering:
/// `java.lang.Integer.toString(x, kotlin.text.CharsKt.checkRadix(r))` -> `x.toString(r)`,
/// avoiding `INVISIBLE_REFERENCE` on stdlib's internal `CharsKt.checkRadix`.
fn rewrite_check_radix_to_string(body: &mut Body, scope: &Scope<'_>, fuel: &mut Fuel) -> bool {
    if fuel.consume(1).is_err() {
        return false;
    }
    let s = scope.program().symbols();
    let is_check_radix = |e: &Expr| -> bool {
        let ExprKind::Call {
            recv: None,
            target: InvokeTarget::Method(mid),
            kind: InvokeKind::Static,
            args,
            ..
        } = &e.kind
        else {
            return false;
        };
        if args.len() != 1 {
            return false;
        }
        let msym = s.method(*mid);
        let cdesc = s.type_desc(msym.class);
        s.get_string(msym.name) == Some("checkRadix")
            && (cdesc == "Lkotlin/text/CharsKt;" || cdesc == "Lkotlin/text/CharsKt__CharJVMKt;")
    };
    let mut changed = false;
    let _ = dexrs_idioms::walk::rewrite_exprs(&mut body.stmts, |e| {
        if fuel.consume(1).is_err() {
            return false;
        }
        let ExprKind::Call {
            recv: None,
            target: InvokeTarget::Method(mid),
            kind: InvokeKind::Static,
            args,
            ..
        } = &mut e.kind
        else {
            return false;
        };
        if args.len() != 2 {
            return false;
        }
        let msym = s.method(*mid);
        let cdesc = s.type_desc(msym.class);
        if s.get_string(msym.name) != Some("toString")
            || !matches!(cdesc, "Ljava/lang/Integer;" | "Ljava/lang/Long;")
        {
            return false;
        }
        if !args.get(1).is_some_and(is_check_radix) {
            return false;
        }
        // `x.toString(radix)` exists for `Int` and `Long` (and binds by `x`'s type): the value
        // must have exactly the parameter's primitive type, not a `Char`/`Byte` widened to it.
        let want = if cdesc == "Ljava/lang/Integer;" {
            Prim::Int
        } else {
            Prim::Long
        };
        if args.first().map(|a| &a.ty) != Some(&JType::Prim(want)) {
            return false;
        }
        let mut outer_args = std::mem::take(args);
        let val_arg = outer_args.remove(0);
        let check_call = outer_args.remove(0);
        let ExprKind::Call {
            args: mut inner_args,
            ..
        } = check_call.kind
        else {
            return false;
        };
        let radix_arg = inner_args.remove(0);
        e.kind = ExprKind::SynthCall {
            class: msym.class,
            name: "toString".into(),
            recv: Some(Box::new(val_arg)),
            type_args: Vec::new(),
            args: vec![radix_arg],
        };
        changed = true;
        true
    });
    changed
}

/// Specialises raw generic local constructors (`ArrayList()`, `HashSet()`, `Channel()`) from
/// consistent uses of the local in the body (callee parameter `KmType`s, `.add(x)`, `.send(x)`,
/// or assignment to an explicitly typed local).
fn specialise_local_generics(
    body: &mut Body,
    method: Option<MethodId>,
    known: &Known,
    scope: &Scope<'_>,
    fuel: &mut Fuel,
) -> bool {
    #[derive(Clone, Copy, PartialEq, Eq)]
    enum CandKind {
        Collection1(dexrs_model::TypeId),
        Map2(dexrs_model::TypeId),
        Channel,
        Empty1,
        Empty2,
    }
    #[derive(Clone, PartialEq, Eq)]
    enum ElemConstraint {
        Known(JType),
        Conflict,
    }
    fn strip_casts_nn(mut e: &Expr) -> &Expr {
        loop {
            match &e.kind {
                ExprKind::Cast { e: inner, .. }
                | ExprKind::NotNullCast { e: inner, .. }
                | ExprKind::NotNull(inner) => e = inner,
                _ => return e,
            }
        }
    }
    fn unwrap_casts_mut(mut e: &mut Expr) -> &mut Expr {
        loop {
            match e.kind {
                ExprKind::Cast { .. } | ExprKind::NotNullCast { .. } => {
                    e = match &mut e.kind {
                        ExprKind::Cast { e: inner, .. }
                        | ExprKind::NotNullCast { e: inner, .. } => inner,
                        _ => unreachable!(),
                    };
                }
                _ => return e,
            }
        }
    }
    if fuel.consume(1).is_err() {
        return false;
    }
    let Some(planned) = scope
        .facts()
        .plan
        .kotlin()
        .and_then(|k| k.as_any().downcast_ref::<crate::plan::KotlinPlanned>())
    else {
        return false;
    };
    let program = scope.program();
    let s = program.symbols();

    // 1. Collect candidate raw collection locals and unconstrained `Channel(...)` locals.
    let mut cands: BTreeMap<LocalId, CandKind> = BTreeMap::new();
    let w = dexrs_idioms::walk::for_each_stmt(&body.stmts, &mut |st| {
        if let Stmt::Declare {
            local,
            init: Some(init),
        } = st
        {
            match &dexrs_idioms::walk::strip_casts(init).kind {
                ExprKind::New {
                    ty: JType::Class { ty, args, .. },
                    ..
                } if args.is_empty()
                    && matches!(
                        s.type_desc(*ty),
                        "Ljava/util/ArrayList;"
                            | "Ljava/util/LinkedList;"
                            | "Ljava/util/HashSet;"
                            | "Ljava/util/LinkedHashSet;"
                            | "Ljava/util/TreeSet;"
                            | "Lkotlin/jvm/internal/Ref$ObjectRef;"
                    ) =>
                {
                    cands.insert(*local, CandKind::Collection1(*ty));
                }
                ExprKind::New {
                    ty: JType::Class { ty, args, .. },
                    ..
                } if args.is_empty()
                    && matches!(
                        s.type_desc(*ty),
                        "Ljava/util/LinkedHashMap;" | "Ljava/util/HashMap;"
                    ) =>
                {
                    cands.insert(*local, CandKind::Map2(*ty));
                }
                ExprKind::SynthCall {
                    name, type_args, ..
                } if type_args.is_empty()
                    && (name.as_ref() == "kotlinx.coroutines.channels.Channel"
                        || name.as_ref() == "Channel") =>
                {
                    cands.insert(*local, CandKind::Channel);
                }
                ExprKind::Call {
                    recv: None,
                    target: InvokeTarget::Method(mid),
                    kind: InvokeKind::Static,
                    type_args,
                    args,
                } if args.is_empty()
                    && type_args.is_empty()
                    && !body
                        .locals
                        .get(local.index())
                        .and_then(|d| d.kotlin.as_ref())
                        .is_some_and(|kl| kl.explicit_type) =>
                {
                    if let Some(msym) = s.get_method(*mid) {
                        let owner = s.type_desc(msym.class);
                        let mname = s.get_string(msym.name).unwrap_or("");
                        match (owner, mname) {
                            ("Lkotlin/collections/CollectionsKt;", "emptyList")
                            | ("Lkotlin/collections/SetsKt;", "emptySet") => {
                                cands.insert(*local, CandKind::Empty1);
                            }
                            ("Lkotlin/collections/MapsKt;", "emptyMap") => {
                                cands.insert(*local, CandKind::Empty2);
                            }
                            _ => {}
                        }
                    }
                }
                _ => {}
            }
        }
    });
    if w.truncated || cands.is_empty() {
        return false;
    }

    // 2. Gather inferred type argument per candidate from all uses in `body.stmts`.
    let same_elem = |a: &JType, b: &JType| -> bool {
        match (a, b) {
            (JType::TypeVar { name: na, .. }, JType::TypeVar { name: nb, .. }) => na == nb,
            _ => a == b,
        }
    };
    let mut constraints: BTreeMap<LocalId, ElemConstraint> = BTreeMap::new();
    let record = |constraints: &mut BTreeMap<LocalId, ElemConstraint>, l: LocalId, ty: JType| {
        match constraints.get_mut(&l) {
            None => {
                constraints.insert(l, ElemConstraint::Known(ty));
            }
            Some(ElemConstraint::Known(prev)) if same_elem(prev, &ty) => {}
            Some(slot) => *slot = ElemConstraint::Conflict,
        }
    };

    let km_arg_to_jtype = |km_arg: &crate::km::KmTypeProjection| -> Option<JType> {
        let crate::km::KmTypeProjection::Type { type_: kt, .. } = km_arg else {
            return None;
        };
        if kt.is_nullable() || kt.flexible_type_upper_bound.is_some() {
            return None;
        }
        let crate::km::KmClassifier::Class(name) = &kt.classifier else {
            return None;
        };
        let (desc, _) = crate::pass::metadata::km_ast::kotlin_class_to_jvm(name);
        if let Some(p) = prim_from_desc(&desc) {
            return Some(JType::Prim(p));
        }
        let tid = s.lookup_type(&desc)?;
        if tid == known.object {
            return None;
        }
        Some(JType::class(tid))
    };

    let infer_elem_expr = |e: &Expr| -> Option<JType> {
        // `async { ... }` returns `Deferred<T>` where `T` is the lambda block's value type.
        if let ExprKind::SynthCall { name, args, .. } = &e.kind {
            if (name.as_ref() == "async" || name.as_ref() == "kotlinx.coroutines.async")
                && e.ty
                    .class_id()
                    .is_some_and(|t| s.type_desc(t) == "Lkotlinx/coroutines/Deferred;")
            {
                if let Some(ExprKind::KLambda(kl)) = args.last().map(|a| &a.kind) {
                    if let Some(v) = &kl.body.value {
                        let vt = &v.ty;
                        if vt.is_primitive() && *vt != JType::VOID {
                            let def_ty = e.ty.class_id()?;
                            return Some(JType::Class {
                                ty: def_ty,
                                args: vec![JTypeArg::Type(vt.clone())],
                                outer: None,
                            });
                        }
                        if let Some(vtid) = vt.class_id() {
                            if vtid != known.object {
                                let def_ty = e.ty.class_id()?;
                                return Some(JType::Class {
                                    ty: def_ty,
                                    args: vec![JTypeArg::Type(JType::class(vtid))],
                                    outer: None,
                                });
                            }
                        }
                    }
                }
            }
        }
        match &e.ty {
            JType::Prim(p) if *p != Prim::Void => Some(JType::Prim(*p)),
            JType::Class { ty, args, .. } if *ty != known.object => Some(JType::Class {
                ty: *ty,
                args: args.clone(),
                outer: None,
            }),
            JType::TypeVar { name, owner, index } => Some(JType::TypeVar {
                name: name.clone(),
                owner: *owner,
                index: *index,
            }),
            _ => None,
        }
    };

    // Enclosing method's 1-arg collection return element type (e.g. `List<T>` -> `T`),
    // for specialising `var out = ArrayList(); ...; return out`.
    let ret_collection_elem: Option<JType> = method
        .and_then(|mid| {
            planned
                .program
                .decl_of_method(mid)
                .and_then(|d| planned.program.index().function(d))
        })
        .and_then(|km_fn| {
            let crate::km::KmClassifier::Class(cls_name) = &km_fn.return_type.classifier else {
                return None;
            };
            if !matches!(
                cls_name.as_str(),
                "kotlin/collections/List"
                    | "kotlin/collections/MutableList"
                    | "kotlin/collections/Collection"
                    | "kotlin/collections/MutableCollection"
                    | "kotlin/collections/Iterable"
                    | "kotlin/collections/MutableIterable"
                    | "kotlin/collections/Set"
                    | "kotlin/collections/MutableSet"
                    | "java/util/ArrayList"
                    | "java/util/LinkedList"
                    | "java/util/HashSet"
                    | "java/util/LinkedHashSet"
                    | "java/util/TreeSet"
            ) {
                return None;
            }
            let [arg0] = km_fn.return_type.arguments.as_slice() else {
                return None;
            };
            let crate::km::KmTypeProjection::Type { type_: kt, .. } = arg0 else {
                return None;
            };
            if kt.is_nullable() || kt.flexible_type_upper_bound.is_some() {
                return None;
            }
            match &kt.classifier {
                crate::km::KmClassifier::Class(_) => km_arg_to_jtype(arg0),
                crate::km::KmClassifier::TypeParameter(tp_id) => {
                    let tp_name = km_fn
                        .type_parameters
                        .iter()
                        .find(|tp| tp.id == *tp_id)
                        .or_else(|| {
                            let cid = program.class_id(scope.class())?;
                            let crate::metadata::KotlinMetadata::Class(km_cls) =
                                &planned.program.metadata(cid)?.metadata
                            else {
                                return None;
                            };
                            km_cls.type_parameters.iter().find(|tp| tp.id == *tp_id)
                        })?
                        .name
                        .as_str();
                    Some(JType::TypeVar {
                        owner: dexrs_ast::JTypeVarOwner::Synth,
                        index: u16::try_from(*tp_id).unwrap_or(0),
                        name: tp_name.into(),
                    })
                }
                crate::km::KmClassifier::TypeAlias(_) => None,
            }
        });
    if let Some(ref ret_elem) = ret_collection_elem {
        let w = dexrs_idioms::walk::for_each_stmt(&body.stmts, &mut |st| {
            if let Stmt::Return(Some(e)) = st {
                if let ExprKind::Local(l) = dexrs_idioms::walk::strip_casts(e).kind {
                    if matches!(cands.get(&l), Some(CandKind::Collection1(_))) {
                        record(&mut constraints, l, ret_elem.clone());
                    }
                }
            }
        });
        if w.truncated {
            return false;
        }
    }

    // Element-type evidence from every use; an element whose type is unknown, `null` or `Any`,
    // or any other mutator than one-argument `add`/`send`, is a conflict (the specialised
    // type could reject it).
    let conflict = |constraints: &mut BTreeMap<LocalId, ElemConstraint>, l: LocalId| {
        constraints.insert(l, ElemConstraint::Conflict);
    };
    // A `null` or Kotlin-nullable element (e.g. `Throwable.getMessage()` -> `String?`, `?.`,
    // `as?`, nullable cast without `!!`) conflicts with any non-null element type; an element of
    // unknown or `Any` type gives no evidence (a specialised type that rejects it fails to
    // compile; it never changes behaviour, type arguments being erased).
    let elem_might_be_null = |a: &Expr| -> bool {
        if matches!(a.ty, JType::Null)
            || matches!(
                a.kind,
                ExprKind::Lit(Literal::Null)
                    | ExprKind::SafeCall { .. }
                    | ExprKind::SafeCast { .. }
            )
        {
            return true;
        }
        if let ExprKind::Cast { e: inner, .. } = &a.kind {
            if !cast_prints_non_null(inner) {
                return true;
            }
        }
        if let ExprKind::Local(l) = a.kind {
            if body
                .locals
                .get(l.index())
                .and_then(|d| d.kotlin.as_ref())
                .is_some_and(|kl| kl.ty.nullable)
            {
                return true;
            }
        }
        if let ExprKind::Call {
            target: InvokeTarget::Method(mid),
            ..
        } = &a.kind
        {
            if let Some(ms) = s.get_method(*mid) {
                // `Throwable.getMessage` / `Throwable.getLocalizedMessage` map to nullable `String?` in Kotlin.
                if matches!(
                    s.get_string(ms.name),
                    Some("getMessage" | "getLocalizedMessage")
                ) && program.is_subtype(ms.class, program.throwable_type()) == Subtype::Yes
                {
                    return true;
                }
            }
            if scope
                .sigs()
                .kotlin_method(*mid)
                .is_some_and(|d| d.ret.nullability == Nullability::Nullable)
            {
                return true;
            }
        }
        if let ExprKind::KCall(kc) = &a.kind {
            if scope
                .sigs()
                .kotlin_method(kc.target)
                .is_some_and(|d| d.ret.nullability == Nullability::Nullable)
            {
                return true;
            }
        }
        false
    };
    let elem_evidence =
        |constraints: &mut BTreeMap<LocalId, ElemConstraint>, l: LocalId, a: &Expr| {
            if matches!(a.ty, JType::Null) || matches!(a.kind, ExprKind::Lit(Literal::Null)) {
                constraints.insert(l, ElemConstraint::Conflict);
            } else if let Some(t) = infer_elem_expr(a) {
                if matches!(t, JType::Class { .. }) && elem_might_be_null(a) {
                    constraints.insert(l, ElemConstraint::Conflict);
                } else {
                    record(constraints, l, t);
                }
            }
        };
    let is_mutator = |name: &str| {
        matches!(
            name,
            "add"
                | "addAll"
                | "set"
                | "send"
                | "trySend"
                | "offer"
                | "push"
                | "addFirst"
                | "addLast"
                | "put"
                | "putAll"
                | "listIterator"
                | "replaceAll"
        )
    };
    let mut out_of_fuel = false;
    let walked = dexrs_idioms::walk::for_each_expr(&body.stmts, &mut |e| {
        if out_of_fuel || fuel.consume(1).is_err() {
            out_of_fuel = true;
            return;
        }
        match &e.kind {
            // Assignment to an explicitly typed local (`channel2: Channel<Int>? = channel`).
            ExprKind::Assign {
                target,
                op: None,
                value,
            } => {
                if let (ExprKind::Local(dst), ExprKind::Local(src)) =
                    (&target.kind, &dexrs_idioms::walk::strip_casts(value).kind)
                {
                    if cands.contains_key(src) {
                        if let Some(JType::Class { args, .. }) =
                            body.locals.get(dst.index()).map(|d| &d.ty)
                        {
                            if let [JTypeArg::Type(t)] = args.as_slice() {
                                record(&mut constraints, *src, t.clone());
                            }
                        }
                    }
                }
            }
            // `collection.add(x)` or `ch.send(x)` or callee param with generic `KmType`.
            ExprKind::Call {
                recv,
                target: InvokeTarget::Method(mid),
                args,
                ..
            } => {
                if let Some(r) = recv {
                    if let ExprKind::Local(l) = dexrs_idioms::walk::strip_casts(r).kind {
                        if let Some(kind) = cands.get(&l) {
                            let mname = s
                                .get_method(*mid)
                                .and_then(|ms| s.get_string(ms.name))
                                .unwrap_or("");
                            let elem_arg = match (kind, mname, args.as_slice()) {
                                (CandKind::Collection1(_), "add", [a])
                                | (CandKind::Collection1(_), "add" | "set", [_, a])
                                | (CandKind::Channel, "send", [a]) => Some(a),
                                _ => None,
                            };
                            if let Some(a) = elem_arg {
                                elem_evidence(&mut constraints, l, a);
                            } else if is_mutator(mname) {
                                conflict(&mut constraints, l);
                            }
                        }
                    }
                }
                if let Some(km_fn) = planned
                    .program
                    .decl_of_method(*mid)
                    .and_then(|d| planned.program.index().function(d))
                    .or_else(|| {
                        planned
                            .program
                            .library()
                            .method(*mid)
                            .and_then(|d| planned.program.library().function(d))
                    })
                {
                    let ext_off =
                        usize::from(km_fn.receiver_parameter_type.is_some() && recv.is_none());
                    for (i, kp) in km_fn.value_parameters.iter().enumerate() {
                        if let Some(a) = args.get(ext_off + i) {
                            if let ExprKind::Local(l) = dexrs_idioms::walk::strip_casts(a).kind {
                                if cands.contains_key(&l) && kp.type_.arguments.len() == 1 {
                                    if let Some(arg0) = kp.type_.arguments.first() {
                                        if let Some(t) = km_arg_to_jtype(arg0) {
                                            record(&mut constraints, l, t);
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
            ExprKind::KCall(kc) => {
                if let Some(r) = &kc.recv {
                    if let ExprKind::Local(l) = dexrs_idioms::walk::strip_casts(r).kind {
                        if let Some(kind) = cands.get(&l) {
                            let mname = s
                                .get_method(kc.target)
                                .and_then(|ms| s.get_string(ms.name))
                                .unwrap_or("");
                            let elem_arg = match (kind, mname, kc.args.as_slice()) {
                                (CandKind::Collection1(_), "add", [a])
                                | (CandKind::Collection1(_), "add" | "set", [_, a])
                                | (CandKind::Channel, "send", [a]) => Some(&a.value),
                                _ => None,
                            };
                            if let Some(a) = elem_arg {
                                elem_evidence(&mut constraints, l, a);
                            } else if is_mutator(mname) {
                                conflict(&mut constraints, l);
                            }
                        }
                    }
                }
                if let Some(km_fn) = planned
                    .program
                    .decl_of_method(kc.target)
                    .and_then(|d| planned.program.index().function(d))
                    .or_else(|| {
                        planned
                            .program
                            .library()
                            .method(kc.target)
                            .and_then(|d| planned.program.library().function(d))
                    })
                {
                    for a in &kc.args {
                        if let ExprKind::Local(l) = dexrs_idioms::walk::strip_casts(&a.value).kind {
                            if cands.contains_key(&l) {
                                if let Some(kp) = km_fn.value_parameters.get(a.param as usize) {
                                    if kp.type_.arguments.len() == 1 {
                                        if let Some(arg0) = kp.type_.arguments.first() {
                                            if let Some(t) = km_arg_to_jtype(arg0) {
                                                record(&mut constraints, l, t);
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
            ExprKind::New {
                ctor: Some(cmid),
                args,
                ..
            } => {
                CTOR_PARAM_JTYPES.with(|map| {
                    if let Some(ptys) = map.borrow().get(cmid) {
                        for (a, pt) in args.iter().zip(ptys) {
                            if let ExprKind::Local(l) = dexrs_idioms::walk::strip_casts(a).kind {
                                if let Some(CandKind::Collection1(cand_ty)) = cands.get(&l) {
                                    if let JType::Class {
                                        ty: p_cls,
                                        args: p_args,
                                        ..
                                    } = pt
                                    {
                                        if p_cls == cand_ty {
                                            if let [JTypeArg::Type(inner)] = p_args.as_slice() {
                                                record(&mut constraints, l, inner.clone());
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                });
            }
            _ => {}
        }
    });

    // A partial scan proves nothing.
    if walked.truncated || out_of_fuel {
        return false;
    }

    // 3. Apply inferred type arguments to candidate initialisers.
    let mut changed = false;
    let _ = dexrs_idioms::walk::rewrite_stmt_lists(&mut body.stmts, |list| {
        let mut hit = false;
        for st in list.iter_mut() {
            if let Stmt::Declare {
                local,
                init: Some(init),
            } = st
            {
                let Some(kind) = cands.get(local) else {
                    continue;
                };
                let inferred = match constraints.get(local) {
                    Some(ElemConstraint::Known(t)) => Some(t.clone()),
                    _ => None,
                };
                let target_init = unwrap_casts_mut(init);
                match (kind, &mut target_init.kind) {
                    (
                        CandKind::Collection1(_),
                        ExprKind::New {
                            ty: JType::Class { ty, args, .. },
                            ..
                        },
                    ) if args.is_empty() => {
                        if let Some(elem) = inferred {
                            *args = vec![JTypeArg::Type(elem)];
                            target_init.ty = JType::Class {
                                ty: *ty,
                                args: args.clone(),
                                outer: None,
                            };
                            changed = true;
                            hit = true;
                        }
                    }
                    (CandKind::Channel, ExprKind::SynthCall { type_args, .. })
                        if type_args.is_empty()
                            && !matches!(
                                constraints.get(local),
                                Some(ElemConstraint::Conflict)
                            ) =>
                    {
                        // No evidence at all: nothing is sent, `Any` admits every receive.
                        let elem = inferred.unwrap_or_else(|| JType::class(known.object));
                        *type_args = vec![elem];
                        changed = true;
                        hit = true;
                    }
                    (CandKind::Empty1, ExprKind::Call { type_args, .. })
                        if type_args.is_empty() =>
                    {
                        let elem = inferred.unwrap_or_else(|| JType::class(known.object));
                        *type_args = vec![elem];
                        changed = true;
                        hit = true;
                    }
                    (CandKind::Empty2, ExprKind::Call { type_args, .. })
                        if type_args.is_empty() =>
                    {
                        let any = JType::class(known.object);
                        *type_args = vec![any.clone(), any];
                        changed = true;
                        hit = true;
                    }
                    _ => {}
                }
            }
        }
        hit
    });

    // 4. Specialise `groupBy`-style raw `LinkedHashMap()` / `HashMap()` whose every `put(_, v)`
    //    stores a `List`/`ArrayList` and whose retrieved values are cast to `List<*>` for `.add(...)`:
    //    type the map as `LinkedHashMap<Any?, MutableList<Any?>>()`, type derived value locals as
    //    `MutableList<Any?>`, and strip the read-only `as List<*>` cast at mutator receivers.
    let map2_cands: Vec<(LocalId, dexrs_model::TypeId)> = cands
        .iter()
        .filter_map(|(&l, &k)| match k {
            CandKind::Map2(ty) => Some((l, ty)),
            _ => None,
        })
        .collect();
    if !map2_cands.is_empty() {
        if let Some(list_ty) = s.lookup_type("Ljava/util/List;") {
            let is_list_expr = |e: &Expr| -> bool {
                e.ty.class_id().is_some_and(|tid| {
                    tid == list_ty || program.is_subtype(tid, list_ty) == Subtype::Yes
                })
            };
            let is_map_get_of = |e: &Expr, m: LocalId| -> bool {
                matches!(
                    &dexrs_idioms::walk::strip_casts(e).kind,
                    ExprKind::Call {
                        recv: Some(r),
                        target: InvokeTarget::Method(mid),
                        args,
                        ..
                    } if args.len() == 1
                        && matches!(dexrs_idioms::walk::strip_casts(r).kind, ExprKind::Local(rl) if rl == m)
                        && s.get_method(*mid).and_then(|ms| s.get_string(ms.name)) == Some("get")
                )
            };
            // Track locals that are actually read anywhere (excluding plain `op: None`
            // assignment targets) so dead debug-info alias locals (`var map3 = map2`,
            // `var byCity = map2`, `map4 = map2`) do not count as escaping aliases.
            let mut read_locals: BTreeSet<LocalId> = BTreeSet::new();
            let mut total_local_refs: BTreeMap<LocalId, usize> = BTreeMap::new();
            let mut plain_assign_targets: BTreeMap<LocalId, usize> = BTreeMap::new();
            let w_reads = dexrs_idioms::walk::for_each_expr(&body.stmts, &mut |e| match &e.kind {
                ExprKind::Local(l) => {
                    *total_local_refs.entry(*l).or_insert(0) += 1;
                }
                ExprKind::Assign {
                    target, op: None, ..
                } => {
                    if let ExprKind::Local(l) = target.kind {
                        *plain_assign_targets.entry(l).or_insert(0) += 1;
                    }
                }
                _ => {}
            });
            if !w_reads.truncated {
                for (l, total) in total_local_refs {
                    let writes = plain_assign_targets.get(&l).copied().unwrap_or(0);
                    if total > writes {
                        read_locals.insert(l);
                    }
                }
            }
            let mut specialised_maps: BTreeMap<LocalId, dexrs_model::TypeId> = BTreeMap::new();
            let mut mut_list_locals: BTreeSet<LocalId> = BTreeSet::new();
            let mut nullable_map_gets: BTreeSet<LocalId> = BTreeSet::new();

            for (m_local, m_ty) in map2_cands {
                if w_reads.truncated || fuel.consume(1).is_err() {
                    break;
                }
                // Reject if `m_local` is redeclared or escapes (used as call arg, field store,
                // return value, read local alias, or reassigned).
                let mut decl_count = 0usize;
                let mut dead_decl_aliases = 0usize;
                let w_decl = dexrs_idioms::walk::for_each_stmt(&body.stmts, &mut |st| {
                    if let Stmt::Declare { local, init } = st {
                        if *local == m_local {
                            decl_count += 1;
                        } else if !read_locals.contains(local)
                            && init.as_ref().is_some_and(|e| {
                                matches!(strip_casts_nn(e).kind, ExprKind::Local(l) if l == m_local)
                            })
                        {
                            dead_decl_aliases += 1;
                        }
                    }
                });
                if w_decl.truncated || decl_count != 1 {
                    continue;
                }
                let mut m_total = 0usize;
                let mut m_safe = dead_decl_aliases;
                let w_esc = dexrs_idioms::walk::for_each_expr(&body.stmts, &mut |e| {
                    match &e.kind {
                        ExprKind::Local(l) if *l == m_local => {
                            m_total += 1;
                        }
                        ExprKind::Assign {
                            target,
                            op: None,
                            value,
                        } if matches!(target.kind, ExprKind::Local(alias) if alias != m_local && !read_locals.contains(&alias))
                            && matches!(strip_casts_nn(value).kind, ExprKind::Local(l) if l == m_local) =>
                        {
                            m_safe += 1;
                        }
                        ExprKind::Call {
                            recv,
                            target: InvokeTarget::Method(mid),
                            args,
                            ..
                        } => {
                            if recv.as_deref().is_some_and(|r| {
                                matches!(strip_casts_nn(r).kind, ExprKind::Local(l) if l == m_local)
                            }) {
                                m_safe += 1;
                            }
                            // Pure read-only stringification (`StringBuilder.append(Object)`,
                            // `StringBuffer.append(Object)`, `String.valueOf(Object)`) does not
                            // escape or mutate the map.
                            let is_readonly_format = args.len() == 1
                                && s.get_method(*mid).is_some_and(|ms| {
                                    matches!(
                                        (s.type_desc(ms.class), s.get_string(ms.name)),
                                        (
                                            "Ljava/lang/StringBuilder;"
                                                | "Ljava/lang/StringBuffer;",
                                            Some("append")
                                        ) | ("Ljava/lang/String;", Some("valueOf"))
                                    )
                                });
                            if is_readonly_format
                                && args.first().is_some_and(|a| {
                                    matches!(strip_casts_nn(a).kind, ExprKind::Local(l) if l == m_local)
                                })
                            {
                                m_safe += 1;
                            }
                        }
                        ExprKind::SynthCall { recv: Some(r), .. }
                        | ExprKind::ExternCall { recv: Some(r), .. }
                        | ExprKind::PropertyRead { recv: Some(r), .. }
                            if matches!(strip_casts_nn(r).kind, ExprKind::Local(l) if l == m_local) =>
                        {
                            m_safe += 1;
                        }
                        ExprKind::KCall(kc)
                            if kc.recv.as_ref().is_some_and(|r| {
                                matches!(strip_casts_nn(r).kind, ExprKind::Local(l) if l == m_local)
                            }) =>
                        {
                            m_safe += 1;
                        }
                        ExprKind::StringTemplate(parts) => {
                            for p in parts {
                                if let dexrs_ast::TemplatePart::Expr(pe) = p {
                                    if matches!(
                                        strip_casts_nn(pe).kind,
                                        ExprKind::Local(l) if l == m_local
                                    ) {
                                        m_safe += 1;
                                    }
                                }
                            }
                        }
                        ExprKind::Binary {
                            op: dexrs_ast::JBinOp::Add,
                            l,
                            r,
                        } if e
                            .ty
                            .class_id()
                            .is_some_and(|t| s.type_desc(t) == "Ljava/lang/String;") =>
                        {
                            if matches!(strip_casts_nn(l).kind, ExprKind::Local(loc) if loc == m_local)
                            {
                                m_safe += 1;
                            }
                            if matches!(strip_casts_nn(r).kind, ExprKind::Local(loc) if loc == m_local)
                            {
                                m_safe += 1;
                            }
                        }
                        ExprKind::Binary {
                            op: dexrs_ast::JBinOp::Eq | dexrs_ast::JBinOp::Ne,
                            l,
                            r,
                        } if (matches!(r.kind, ExprKind::Lit(Literal::Null))
                            && matches!(strip_casts_nn(l).kind, ExprKind::Local(loc) if loc == m_local))
                            || (matches!(l.kind, ExprKind::Lit(Literal::Null))
                                && matches!(strip_casts_nn(r).kind, ExprKind::Local(loc) if loc == m_local)) =>
                        {
                            m_safe += 1;
                        }
                        _ => {}
                    }
                });
                if w_esc.truncated || m_total != m_safe {
                    continue;
                }

                let mut local_rhs_all_list_or_get: BTreeMap<LocalId, bool> = BTreeMap::new();
                let mut local_has_map_get: BTreeSet<LocalId> = BTreeSet::new();
                let mut map_get_locals: BTreeSet<LocalId> = BTreeSet::new();
                let w1 = dexrs_idioms::walk::for_each_stmt(&body.stmts, &mut |st| {
                    if let Stmt::Declare {
                        local,
                        init: Some(init),
                    } = st
                    {
                        if is_map_get_of(init, m_local) {
                            map_get_locals.insert(*local);
                            local_has_map_get.insert(*local);
                        }
                    }
                });
                let w2 = dexrs_idioms::walk::for_each_expr(&body.stmts, &mut |e| {
                    if let ExprKind::Assign {
                        target,
                        op: None,
                        value,
                    } = &e.kind
                    {
                        if let ExprKind::Local(l) = target.kind {
                            if is_map_get_of(value, m_local) {
                                map_get_locals.insert(l);
                                local_has_map_get.insert(l);
                            }
                        }
                    }
                });
                if w1.truncated || w2.truncated {
                    continue;
                }
                let rhs_ok = |rhs: &Expr| -> bool {
                    is_list_expr(rhs)
                        || is_map_get_of(rhs, m_local)
                        || matches!(
                            dexrs_idioms::walk::strip_casts(rhs).kind,
                            ExprKind::Local(l2) if map_get_locals.contains(&l2)
                        )
                };
                let w3 = dexrs_idioms::walk::for_each_stmt(&body.stmts, &mut |st| {
                    if let Stmt::Declare {
                        local,
                        init: Some(init),
                    } = st
                    {
                        let ok = rhs_ok(init);
                        let entry = local_rhs_all_list_or_get.entry(*local).or_insert(true);
                        if !ok {
                            *entry = false;
                        }
                        if matches!(
                            dexrs_idioms::walk::strip_casts(init).kind,
                            ExprKind::Local(l2) if map_get_locals.contains(&l2)
                        ) {
                            local_has_map_get.insert(*local);
                        }
                    }
                });
                let w4 = dexrs_idioms::walk::for_each_expr(&body.stmts, &mut |e| {
                    if let ExprKind::Assign {
                        target,
                        op: None,
                        value,
                    } = &e.kind
                    {
                        if let ExprKind::Local(l) = target.kind {
                            let ok = rhs_ok(value);
                            let entry = local_rhs_all_list_or_get.entry(l).or_insert(true);
                            if !ok {
                                *entry = false;
                            }
                            if matches!(
                                dexrs_idioms::walk::strip_casts(value).kind,
                                ExprKind::Local(l2) if map_get_locals.contains(&l2)
                            ) {
                                local_has_map_get.insert(l);
                            }
                        }
                    }
                });
                if w3.truncated || w4.truncated {
                    continue;
                }

                let mut put_ok = true;
                let mut put_count = 0usize;
                let mut need_list_mut_cast = false;
                let w_m = dexrs_idioms::walk::for_each_expr(&body.stmts, &mut |e| {
                    if let ExprKind::Call {
                        recv: Some(r),
                        target: InvokeTarget::Method(mid),
                        args,
                        ..
                    } = &e.kind
                    {
                        let mname = s
                            .get_method(*mid)
                            .and_then(|ms| s.get_string(ms.name))
                            .unwrap_or("");
                        if matches!(dexrs_idioms::walk::strip_casts(r).kind, ExprKind::Local(rl) if rl == m_local)
                        {
                            if mname == "put" && args.len() == 2 {
                                put_count += 1;
                                let Some(val) = args.get(1) else {
                                    put_ok = false;
                                    return;
                                };
                                let val_is_list = is_list_expr(val)
                                    || matches!(
                                        dexrs_idioms::walk::strip_casts(val).kind,
                                        ExprKind::Local(vl)
                                            if local_rhs_all_list_or_get.get(&vl) == Some(&true)
                                    );
                                if !val_is_list {
                                    put_ok = false;
                                }
                            } else if is_mutator(mname) {
                                put_ok = false;
                            }
                        }
                        if matches!(mname, "add" | "addAll" | "remove" | "set" | "clear") {
                            let inner_r = match &r.kind {
                                ExprKind::NotNull(x) => x.as_ref(),
                                _ => r.as_ref(),
                            };
                            if let ExprKind::Cast { ty, e: ce }
                            | ExprKind::NotNullCast { ty, e: ce } = &inner_r.kind
                            {
                                if ty.class_id() == Some(list_ty) {
                                    if let ExprKind::Local(vl) = ce.kind {
                                        if local_has_map_get.contains(&vl)
                                            && local_rhs_all_list_or_get.get(&vl) == Some(&true)
                                        {
                                            need_list_mut_cast = true;
                                        }
                                    }
                                }
                            }
                        }
                    }
                });
                if !w_m.truncated && put_ok && put_count > 0 && need_list_mut_cast {
                    specialised_maps.insert(m_local, m_ty);
                    for l in local_has_map_get {
                        if local_rhs_all_list_or_get.get(&l) == Some(&true) {
                            mut_list_locals.insert(l);
                            if map_get_locals.contains(&l) {
                                nullable_map_gets.insert(l);
                            }
                        }
                    }
                }
            }

            if !specialised_maps.is_empty() {
                let any_nullable = JType::Wildcard(Box::new(JTypeArg::Any));
                let mut_list_jty = JType::Class {
                    ty: list_ty,
                    args: vec![JTypeArg::Type(any_nullable.clone())],
                    outer: None,
                };
                let _ = dexrs_idioms::walk::rewrite_stmt_lists(&mut body.stmts, |list| {
                    let mut hit = false;
                    for st in list.iter_mut() {
                        if let Stmt::Declare {
                            local,
                            init: Some(init),
                        } = st
                        {
                            if let Some(&m_ty) = specialised_maps.get(local) {
                                let target_init = unwrap_casts_mut(init);
                                if let ExprKind::New {
                                    ty: JType::Class { ty, args, .. },
                                    ..
                                } = &mut target_init.kind
                                {
                                    if *ty == m_ty && args.is_empty() {
                                        *args = vec![
                                            JTypeArg::Type(any_nullable.clone()),
                                            JTypeArg::Type(mut_list_jty.clone()),
                                        ];
                                        target_init.ty = JType::Class {
                                            ty: *ty,
                                            args: args.clone(),
                                            outer: None,
                                        };
                                        changed = true;
                                        hit = true;
                                    }
                                }
                            }
                        }
                    }
                    hit
                });

                for &vl in &mut_list_locals {
                    if let Some(d) = body.locals.get_mut(vl.index()) {
                        let is_nullable = nullable_map_gets.contains(&vl)
                            || d.kotlin.as_ref().is_some_and(|kl| kl.ty.nullable);
                        let explicit = d.kotlin.as_ref().is_some_and(|kl| kl.explicit_type);
                        d.ty = mut_list_jty.clone();
                        d.kotlin = Some(KLocal {
                            ty: KType {
                                ty: mut_list_jty.clone(),
                                args: vec![dexrs_ast::KTypeArg::Type(KType::nullable(
                                    JType::class(known.object),
                                ))],
                                nullable: is_nullable,
                                flexible: false,
                                mutable: true,
                                fun_type: None,
                            },
                            null: if is_nullable {
                                KNull::Nullable
                            } else {
                                KNull::NotNull
                            },
                            explicit_type: explicit,
                        });
                    }
                }

                let _ = dexrs_idioms::walk::rewrite_exprs(&mut body.stmts, |e| {
                    if let ExprKind::Call {
                        recv: Some(r),
                        target: InvokeTarget::Method(mid),
                        args,
                        ..
                    } = &mut e.kind
                    {
                        let mname = s
                            .get_method(*mid)
                            .and_then(|ms| s.get_string(ms.name))
                            .unwrap_or("");
                        // Update `map.get(k)`'s `e.ty` to `MutableList<Any?>` so `dexrs-verify`
                        // emits `check-cast List` matching the `Map<Any?, MutableList<Any?>>` return.
                        if mname == "get"
                            && args.len() == 1
                            && matches!(
                                dexrs_idioms::walk::strip_casts(r).kind,
                                ExprKind::Local(ml) if specialised_maps.contains_key(&ml)
                            )
                            && e.ty != mut_list_jty
                        {
                            e.ty = mut_list_jty.clone();
                            changed = true;
                        }
                        if matches!(mname, "add" | "addAll" | "remove" | "set" | "clear") {
                            let target_slot: &mut Expr = match &mut r.kind {
                                ExprKind::NotNull(x) => x.as_mut(),
                                _ => r.as_mut(),
                            };
                            let unwrap_local = match &target_slot.kind {
                                ExprKind::Cast { ty, e: ce }
                                | ExprKind::NotNullCast { ty, e: ce }
                                    if ty.class_id() == Some(list_ty) =>
                                {
                                    match ce.kind {
                                        ExprKind::Local(vl) if mut_list_locals.contains(&vl) => {
                                            Some(vl)
                                        }
                                        _ => None,
                                    }
                                }
                                _ => None,
                            };
                            if let Some(vl) = unwrap_local {
                                let prov = target_slot.prov;
                                *target_slot =
                                    Expr::new(ExprKind::Local(vl), mut_list_jty.clone(), prov);
                                changed = true;
                                return true;
                            }
                        }
                    }
                    false
                });
            }
        }
    }

    changed
}

/// Splits straight-line overwrites `l = rhs` where `l` was declared earlier in the SAME block
/// without an explicit type and `rhs` has an incompatible Kotlin type (e.g. DEX register reuse
/// between `Channel<String>` and `ChannelIterator<Int>`, or `Flow<Int>` and a local `Flow<Any?>`).
fn split_incompatible_local_overwrites(
    body: &mut Body,
    known: &Known,
    scope: &Scope<'_>,
    fuel: &mut Fuel,
) -> bool {
    if fuel.consume(1).is_err() {
        return false;
    }
    let mut changed = false;
    split_overwrites_stmts(
        &mut body.stmts,
        &mut body.locals,
        scope,
        known,
        fuel,
        &mut changed,
        0,
    );
    changed
}

fn split_overwrites_stmts(
    stmts: &mut [Stmt],
    locals: &mut Vec<LocalDecl>,
    scope: &Scope<'_>,
    known: &Known,
    fuel: &mut Fuel,
    changed: &mut bool,
    depth: usize,
) {
    if depth > LEG_DEPTH || fuel.consume(1).is_err() {
        return;
    }
    // `Stmt::Nested` blocks print as `run { .. }` with their own scope: they are split on
    // their own (below), never merged into this slice.
    // Recurse into nested statement lists/lambdas first.
    for s in stmts.iter_mut() {
        if fuel.remaining() == 0 {
            break;
        }
        match s {
            Stmt::Nested(inner)
            | Stmt::While { body: inner, .. }
            | Stmt::DoWhile { body: inner, .. }
            | Stmt::For { body: inner, .. }
            | Stmt::ForEach { body: inner, .. }
            | Stmt::ForIn { body: inner, .. }
            | Stmt::Synchronized { body: inner, .. }
            | Stmt::ComposeKey { body: inner, .. } => {
                split_overwrites_stmts(inner, locals, scope, known, fuel, changed, depth + 1);
            }
            Stmt::Labeled { stmt, .. } => {
                if let Stmt::Nested(inner) = stmt.as_mut() {
                    split_overwrites_stmts(inner, locals, scope, known, fuel, changed, depth + 1);
                }
            }
            Stmt::If { then, else_, .. } => {
                split_overwrites_stmts(then, locals, scope, known, fuel, changed, depth + 1);
                split_overwrites_stmts(else_, locals, scope, known, fuel, changed, depth + 1);
            }
            Stmt::Switch { cases, .. } => {
                for c in cases {
                    split_overwrites_stmts(
                        &mut c.body,
                        locals,
                        scope,
                        known,
                        fuel,
                        changed,
                        depth + 1,
                    );
                }
            }
            Stmt::Try {
                body: tb,
                catches,
                finally,
                ..
            } => {
                split_overwrites_stmts(tb, locals, scope, known, fuel, changed, depth + 1);
                for c in catches {
                    split_overwrites_stmts(
                        &mut c.body,
                        locals,
                        scope,
                        known,
                        fuel,
                        changed,
                        depth + 1,
                    );
                }
                if let Some(f) = finally {
                    split_overwrites_stmts(f, locals, scope, known, fuel, changed, depth + 1);
                }
            }
            Stmt::Expr(e) | Stmt::Return(Some(e)) | Stmt::Declare { init: Some(e), .. } => {
                split_overwrites_expr(e, locals, scope, known, fuel, changed, depth + 1);
            }
            _ => {}
        }
    }

    // Track unannotated declarations born in THIS statement slice:
    // local -> (decl_idx, init_ty, init_has_generic_args).
    let mut decls: BTreeMap<LocalId, (usize, JType, bool)> = BTreeMap::new();
    // Each split walks the rest of the slice; a slice splits at most this often.
    let mut splits_left = MAX_SPLITS_PER_SLICE;
    let mut i = 0usize;
    while i < stmts.len() {
        if fuel.consume(1).is_err() {
            break;
        }
        match stmts.get(i) {
            Some(Stmt::Declare {
                local,
                init: Some(init),
            }) => {
                let explicit = locals
                    .get(local.index())
                    .and_then(|d| d.kotlin.as_ref())
                    .is_some_and(|kl| kl.explicit_type);
                if !explicit {
                    let (eff_ty, has_gen) = resolve_decl_init_type(init, &decls, scope);
                    decls.insert(*local, (i, eff_ty, has_gen));
                }
                i += 1;
            }
            Some(Stmt::Expr(e)) => {
                let split_target = if let ExprKind::Assign {
                    target,
                    op: None,
                    value,
                } = &e.kind
                {
                    if let ExprKind::Local(l) = target.kind {
                        decls.get(&l).and_then(|(decl_idx, init_ty, has_gen)| {
                            let (rhs_ty, rhs_gen) = resolve_decl_init_type(value, &decls, scope);
                            let mismatch = types_incompatible_for_inferred_var(
                                scope.program(),
                                known,
                                init_ty,
                                *has_gen,
                                &rhs_ty,
                            );
                            if mismatch
                                && splits_left > 0
                                && crate::pass::metadata::km_ast::count_local_in_expr(value, l)
                                    == Some(0)
                                && stmts
                                    .get(*decl_idx..i)
                                    .is_some_and(|slice| !local_captured_in_stmts(slice, l, fuel))
                                // The remap of the rest must reach every use.
                                && stmts.get(i + 1..).is_some_and(|tail| {
                                    dexrs_idioms::walk::nesting(tail, SPLIT_REMAP_DEPTH)
                                        < SPLIT_REMAP_DEPTH
                                })
                            {
                                Some((l, rhs_ty, rhs_gen))
                            } else {
                                None
                            }
                        })
                    } else {
                        None
                    }
                } else {
                    None
                };
                // The split remaps the rest of the slice: charge it first.
                let cost = stmts
                    .get(i + 1..)
                    .map_or(0, dexrs_idioms::walk::node_count)
                    .saturating_add(locals.len());
                if split_target.is_some()
                    && fuel
                        .consume(u64::try_from(cost).unwrap_or(u64::MAX))
                        .is_err()
                {
                    break;
                }
                if let Some((l, rhs_ty, rhs_gen)) = split_target {
                    let fresh = LocalId(u32::try_from(locals.len()).unwrap_or(u32::MAX));
                    let mut d = LocalDecl::var(rhs_ty.clone());
                    if let Some(old) = locals.get(l.index()) {
                        d.name_hint.clone_from(&old.name_hint);
                    }
                    locals.push(d);
                    if let Some(slot) = stmts.get_mut(i) {
                        let Stmt::Expr(owned) = std::mem::replace(slot, Stmt::Break(None)) else {
                            unreachable!()
                        };
                        let ExprKind::Assign { value, .. } = owned.kind else {
                            unreachable!()
                        };
                        *slot = Stmt::Declare {
                            local: fresh,
                            init: Some(*value),
                        };
                    }
                    let mut map: Vec<LocalId> = (0..locals.len())
                        .map(|idx| LocalId(u32::try_from(idx).unwrap_or(u32::MAX)))
                        .collect();
                    if let Some(slot) = map.get_mut(l.index()) {
                        *slot = fresh;
                    }
                    if let Some(tail) = stmts.get_mut(i + 1..) {
                        crate::pass::metadata::km_ast::remap_stmts_locals(tail, &map);
                    }
                    splits_left -= 1;
                    decls.remove(&l);
                    decls.insert(fresh, (i, rhs_ty, rhs_gen));
                    *changed = true;
                }
                i += 1;
            }
            _ => {
                i += 1;
            }
        }
    }
}

fn resolve_decl_init_type(
    init: &Expr,
    decls: &BTreeMap<LocalId, (usize, JType, bool)>,
    scope: &Scope<'_>,
) -> (JType, bool) {
    let inner = dexrs_idioms::walk::strip_casts(init);
    if let ExprKind::Local(src) = inner.kind {
        if let Some((_, ty, has_gen)) = decls.get(&src) {
            return (ty.clone(), *has_gen);
        }
    }
    let s = scope.program().symbols();
    let mut ty = init.ty.clone();
    let mut has_gen = matches!(&ty, JType::Class { args, .. } if !args.is_empty());
    match &inner.kind {
        ExprKind::SynthCall {
            name, type_args, ..
        } => {
            if !type_args.is_empty() {
                has_gen = true;
            }
            if matches!(
                name.as_ref(),
                "kotlinx.coroutines.channels.Channel" | "Channel"
            ) {
                if let Some(ch_ty) = s.lookup_type("Lkotlinx/coroutines/channels/Channel;") {
                    ty = JType::class(ch_ty);
                    has_gen = true;
                }
            }
        }
        ExprKind::Call {
            target: InvokeTarget::Method(m),
            ..
        } => {
            check_call_ret_type(*m, &mut ty, &mut has_gen, s, scope);
        }
        ExprKind::KCall(kc) => {
            check_call_ret_type(kc.target, &mut ty, &mut has_gen, s, scope);
        }
        _ => {}
    }
    (ty, has_gen)
}

fn check_call_ret_type(
    m: MethodId,
    ty: &mut JType,
    has_gen: &mut bool,
    s: &dexrs_model::Symbols,
    scope: &Scope<'_>,
) {
    if let Some(msym) = s.get_method(m) {
        if let Some(proto) = s.get_proto(msym.proto) {
            let ret_desc = s.type_desc(proto.ret);
            if ret_desc.starts_with('L') && ret_desc != "Ljava/lang/Object;" {
                let is_more_specific = ty.class_id().is_some_and(|t| {
                    t == proto.ret || scope.program().is_subtype(t, proto.ret) == Subtype::Yes
                });
                if !is_more_specific {
                    *ty = JType::class(proto.ret);
                }
            }
        }
    }
    if !*has_gen {
        if let Some(planned) = scope
            .facts()
            .plan
            .kotlin()
            .and_then(|k| k.as_any().downcast_ref::<crate::plan::KotlinPlanned>())
        {
            let km_fn = planned
                .program
                .decl_of_method(m)
                .and_then(|d| planned.program.index().function(d))
                .or_else(|| {
                    planned
                        .program
                        .library()
                        .method(m)
                        .and_then(|d| planned.program.library().function(d))
                });
            if km_fn.is_some_and(|f| !f.return_type.arguments.is_empty()) {
                *has_gen = true;
            }
        }
    }
}

fn split_overwrites_expr(
    e: &mut Expr,
    locals: &mut Vec<LocalDecl>,
    scope: &Scope<'_>,
    known: &Known,
    fuel: &mut Fuel,
    changed: &mut bool,
    depth: usize,
) {
    if depth > LEG_DEPTH || fuel.consume(1).is_err() {
        return;
    }
    e.for_each_block_mut(|kb| {
        split_overwrites_stmts(
            &mut kb.stmts,
            locals,
            scope,
            known,
            fuel,
            changed,
            depth + 1,
        );
        if let Some(v) = &mut kb.value {
            split_overwrites_expr(v, locals, scope, known, fuel, changed, depth + 1);
        }
    });
    e.for_each_child_mut(|ch| {
        split_overwrites_expr(ch, locals, scope, known, fuel, changed, depth + 1);
    });
}

fn types_incompatible_for_inferred_var(
    program: &dexrs_model::Program<'_>,
    known: &Known,
    init_ty: &JType,
    init_has_gen: bool,
    rhs_ty: &JType,
) -> bool {
    if matches!(init_ty, JType::Null) || matches!(rhs_ty, JType::Null) {
        return false;
    }
    if init_ty == rhs_ty && !init_has_gen {
        return false;
    }
    let (Some(a), Some(b)) = (
        jtype_id(program, known, init_ty, false),
        jtype_id(program, known, rhs_ty, false),
    ) else {
        return false;
    };
    if a == b {
        return false;
    }
    if a == known.object {
        return false;
    }
    // Incompatible if `b` is not a subtype of `a`, OR if `a` carries generic type arguments
    // (`Flow<Int>`) while `b` is a distinct concrete class (`C13 : Flow<Any?>`).
    init_has_gen || program.is_subtype(b, a) != Subtype::Yes
}

const MAX_SPLITS_PER_SLICE: usize = 8;
/// Well under `remap_stmts_locals`' own walk limit.
const SPLIT_REMAP_DEPTH: usize = 128;

/// Whether `cid` may capture `target` according to `CLASS_CAPTURED_LOCALS`.
/// Fails closed (`true`) when `CLASS_CAPTURED_LOCALS` is uninstalled/truncated (`None`) or
/// `cid` is absent from the map.
pub(super) fn class_captures_local(cid: ClassId, target: LocalId) -> bool {
    CLASS_CAPTURED_LOCALS.with(|m| {
        m.borrow()
            .as_ref()
            .and_then(|map| map.get(&cid))
            .is_none_or(|s| s.contains(&target))
    })
}

/// Checks whether `target` may be captured inside `stmts`: by a lambda or an anonymous class
/// body that reads it (a capture shares the variable), or by a local class declared there whose
/// methods carry `LocalRole::Captured(target)`. A plain constructor argument passes the current
/// value and is not a capture. Charges `fuel` per expression; running out answers `true`.
fn local_captured_in_stmts(stmts: &[Stmt], target: LocalId, fuel: &mut Fuel) -> bool {
    let mut captured = false;
    let w = dexrs_idioms::walk::for_each_expr(stmts, &mut |e| {
        if captured || fuel.consume(1).is_err() {
            captured = true;
            return;
        }
        match &e.kind {
            ExprKind::KLambda(_)
            | ExprKind::Lambda { .. }
            | ExprKind::New { body: Some(_), .. }
                if crate::pass::metadata::km_ast::count_local_in_expr(e, target) != Some(0) =>
            {
                captured = true;
            }
            ExprKind::New {
                body: Some(cid), ..
            } if class_captures_local(*cid, target) => {
                captured = true;
            }
            _ => {}
        }
    });
    if captured || w.truncated {
        return true;
    }
    let lc = dexrs_idioms::walk::find_stmts(stmts, |st| matches!(st, Stmt::LocalClass(_)));
    if lc.walked.truncated {
        return true;
    }
    lc.items
        .iter()
        .any(|st| matches!(st, Stmt::LocalClass(cid) if class_captures_local(*cid, target)))
}

fn prim_from_desc(desc: &str) -> Option<Prim> {
    match desc {
        "Z" => Some(Prim::Boolean),
        "B" => Some(Prim::Byte),
        "S" => Some(Prim::Short),
        "C" => Some(Prim::Char),
        "I" => Some(Prim::Int),
        "J" => Some(Prim::Long),
        "F" => Some(Prim::Float),
        "D" => Some(Prim::Double),
        _ => None,
    }
}

/// Shadows any `LocalRole::Param` that is assigned in `body.stmts` (e.g. `tailrec` loops or
/// R8 register-reused parameters) with a fresh mutable `var` local initialised from the
/// parameter, avoiding Kotlin `VAL_REASSIGNMENT` errors.
fn shadow_reassigned_params(body: &mut Body, fuel: &mut Fuel) -> bool {
    if fuel.consume(1).is_err() {
        return false;
    }
    let mut mutated: BTreeSet<LocalId> = BTreeSet::new();
    let w = dexrs_idioms::walk::for_each_expr(&body.stmts, &mut |e| match &e.kind {
        ExprKind::Assign { target, .. } => {
            if let ExprKind::Local(id) = target.kind {
                if body
                    .local(id)
                    .is_some_and(|d| d.role == dexrs_ast::LocalRole::Param)
                {
                    mutated.insert(id);
                }
            }
        }
        ExprKind::Unary { op, e: inner } if op.is_increment() => {
            if let ExprKind::Local(id) = inner.kind {
                if body
                    .local(id)
                    .is_some_and(|d| d.role == dexrs_ast::LocalRole::Param)
                {
                    mutated.insert(id);
                }
            }
        }
        _ => {}
    });
    if w.truncated || mutated.is_empty() {
        return false;
    }

    let insert_pos = body
        .stmts
        .iter()
        .position(|st| !matches!(st, Stmt::Comment(_) | Stmt::CtorCall { .. }))
        .unwrap_or(body.stmts.len());

    let mut remaps: BTreeMap<LocalId, LocalId> = BTreeMap::new();
    let mut decls: Vec<Stmt> = Vec::with_capacity(mutated.len());
    for orig_id in mutated {
        let Some(orig_decl) = body.local(orig_id).cloned() else {
            continue;
        };
        let Some(new_id) = LocalId::from_index(body.locals.len()) else {
            break;
        };
        let mut new_decl = orig_decl.clone();
        new_decl.role = dexrs_ast::LocalRole::Var;
        new_decl.is_final = false;
        new_decl.values.clear();
        body.locals.push(new_decl);
        remaps.insert(orig_id, new_id);
        decls.push(Stmt::Declare {
            local: new_id,
            init: Some(Expr::synth(ExprKind::Local(orig_id), orig_decl.ty)),
        });
    }
    if remaps.is_empty() {
        return false;
    }
    let mut tail: Vec<Stmt> = body.stmts.split_off(insert_pos);
    let original = tail.clone();
    let r = dexrs_idioms::walk::rewrite_exprs(&mut tail, |e| {
        if let ExprKind::Local(id) = &mut e.kind {
            if let Some(&new_id) = remaps.get(id) {
                *id = new_id;
                return true;
            }
        }
        false
    });
    if r.walked.truncated {
        // A partial remap would leave reads of the parameter after writes to the shadow: undo.
        body.stmts.extend(original);
        body.locals.truncate(body.locals.len() - remaps.len());
        return false;
    }
    body.stmts.extend(decls);
    body.stmts.extend(tail);
    true
}

/// Converts a Kotlin `KType` to a `JType` suitable for an unchecked cast to a function type
/// (recursively handling nested function types like `(Int) -> (Int) -> Int`).
fn ktype_to_cast_jtype(s: &dexrs_model::Symbols, kt: &dexrs_ast::KType) -> Option<JType> {
    ktype_to_cast_jtype_at(s, kt, 0)
}

fn ktype_to_cast_jtype_at(
    s: &dexrs_model::Symbols,
    kt: &dexrs_ast::KType,
    depth: usize,
) -> Option<JType> {
    if depth > dexrs_ast::MAX_TYPE_DEPTH {
        return None;
    }
    if let Some(ft) = &kt.fun_type {
        let arity = ft.params.len() + usize::from(ft.receiver.is_some());
        let fn_desc = format!("Lkotlin/jvm/functions/Function{arity};");
        let fn_ty = s.lookup_type(&fn_desc)?;
        let mut args = Vec::with_capacity(arity + 1);
        if let Some(r) = &ft.receiver {
            args.push(JTypeArg::Type(ktype_to_cast_jtype_at(s, r, depth + 1)?));
        }
        for p in &ft.params {
            args.push(JTypeArg::Type(ktype_to_cast_jtype_at(s, p, depth + 1)?));
        }
        args.push(JTypeArg::Type(ktype_to_cast_jtype_at(
            s,
            &ft.ret,
            depth + 1,
        )?));
        return Some(JType::Class {
            ty: fn_ty,
            args,
            outer: None,
        });
    }
    if kt.args.is_empty() {
        return Some(kt.ty.clone());
    }
    if let JType::Class { ty, outer, .. } = &kt.ty {
        let mut jargs = Vec::with_capacity(kt.args.len());
        for a in &kt.args {
            match a {
                dexrs_ast::KTypeArg::Type(t) => {
                    jargs.push(JTypeArg::Type(ktype_to_cast_jtype_at(s, t, depth + 1)?));
                }
                dexrs_ast::KTypeArg::Out(t) => {
                    jargs.push(JTypeArg::Extends(ktype_to_cast_jtype_at(s, t, depth + 1)?));
                }
                dexrs_ast::KTypeArg::In(t) => {
                    jargs.push(JTypeArg::Super(ktype_to_cast_jtype_at(s, t, depth + 1)?));
                }
                dexrs_ast::KTypeArg::Star => jargs.push(JTypeArg::Any),
            }
        }
        return Some(JType::Class {
            ty: *ty,
            args: jargs,
            outer: outer.clone(),
        });
    }
    Some(kt.ty.clone())
}

/// Inserts an unchecked cast `as (P...) -> R` when an expression has the type of a synthetic
/// JVM-only class implementing raw `FunctionN<Any?, Any?>` (e.g. an R8 merged lambda class
/// `LambdasKt$1` or `Holder$0`) and is placed in a typed Kotlin function slot.
fn maybe_cast_raw_synth_fun(
    expr: &mut Expr,
    target: &dexrs_ast::KType,
    scope: &Scope<'_>,
    facts: &UnitFacts<'_>,
) -> bool {
    let Some(ft) = &target.fun_type else {
        return false;
    };
    if matches!(
        expr.kind,
        ExprKind::Cast { .. } | ExprKind::NotNullCast { .. } | ExprKind::KLambda(_)
    ) {
        return false;
    }
    // A cast to a non-null function type checks for `null`; only a fresh instance is surely
    // non-null.
    if !target.nullable && !matches!(expr.kind, ExprKind::New { .. } | ExprKind::KNew(_)) {
        return false;
    }
    let JType::Class { ty: e_ty, args, .. } = &expr.ty else {
        return false;
    };
    if !args.is_empty() {
        return false;
    }
    let program = scope.program();
    let s = program.symbols();
    let e_desc = s.type_desc(*e_ty);
    if e_desc.starts_with("Lkotlin/jvm/functions/Function") {
        return false;
    }
    let Some(planned) = facts
        .plan
        .kotlin()
        .and_then(|k| k.as_any().downcast_ref::<crate::plan::KotlinPlanned>())
    else {
        return false;
    };
    let Some(cdef) = program.class(*e_ty) else {
        return false;
    };
    if planned.program.metadata(cdef.id).is_some() {
        return false;
    }
    let arity = ft.params.len() + usize::from(ft.receiver.is_some());
    let fn_desc = format!("Lkotlin/jvm/functions/Function{arity};");
    let Some(fn_ty) = s.lookup_type(&fn_desc) else {
        return false;
    };
    if program.is_subtype(*e_ty, fn_ty) != Subtype::Yes {
        return false;
    }
    let Some(cast_jty) = ktype_to_cast_jtype(s, target) else {
        return false;
    };
    let inner = std::mem::replace(expr, Expr::lit(Literal::Null, JType::Null));
    let kind = if target.nullable {
        ExprKind::Cast {
            ty: cast_jty.clone(),
            e: Box::new(inner),
        }
    } else {
        ExprKind::NotNullCast {
            ty: cast_jty.clone(),
            e: Box::new(inner),
        }
    };
    *expr = Expr::synth(kind, cast_jty);
    true
}

/// Applies `maybe_cast_raw_synth_fun` and return-type generic specialisation (`return Box<R>(...)`)
/// to direct `Stmt::Return` statements of a Kotlin method (not entering nested lambdas/classes).
fn coerce_method_returns(
    stmts: &mut [Stmt],
    ret: &dexrs_ast::KType,
    scope: &Scope<'_>,
    facts: &UnitFacts<'_>,
    fuel: &mut Fuel,
    depth: usize,
) -> bool {
    if depth > LEG_DEPTH {
        return false;
    }
    let mut changed = false;
    for st in stmts {
        if fuel.consume(1).is_err() {
            return changed;
        }
        match st {
            Stmt::Return(Some(e)) => {
                if maybe_cast_raw_synth_fun(e, ret, scope, facts) {
                    changed = true;
                } else if let ExprKind::KLambda(kl) = &mut e.kind {
                    if let Some(sam_ty) = kl.sam_ctor {
                        if ret.ty.class_id() == Some(sam_ty) && !ret.args.is_empty() {
                            if let Some(sam_ret) = sam_return_ktype(sam_ty, ret, scope, facts) {
                                changed |= coerce_klambda_return(kl, &sam_ret, scope, facts);
                            }
                        }
                    }
                } else if ret.fun_type.is_none() && !ret.args.is_empty() {
                    let target_cls_and_args = match (&ret.ty, &mut e.kind) {
                        (
                            JType::Class { ty: ret_cls, .. },
                            ExprKind::New {
                                ty:
                                    JType::Class {
                                        ty: cls,
                                        args,
                                        outer: None,
                                    },
                                body: None,
                                ..
                            },
                        )
                        | (
                            JType::Class { ty: ret_cls, .. },
                            ExprKind::Cast {
                                ty:
                                    JType::Class {
                                        ty: cls,
                                        args,
                                        outer: None,
                                    },
                                ..
                            },
                        )
                        | (
                            JType::Class { ty: ret_cls, .. },
                            ExprKind::NotNullCast {
                                ty:
                                    JType::Class {
                                        ty: cls,
                                        args,
                                        outer: None,
                                    },
                                ..
                            },
                        ) if args.is_empty() && *cls == *ret_cls => Some((*cls, args)),
                        _ => None,
                    };
                    if let Some((cls, args)) = target_cls_and_args {
                        let s = scope.program().symbols();
                        let jargs: Option<Vec<JTypeArg>> = ret
                            .args
                            .iter()
                            .map(|a| match a {
                                dexrs_ast::KTypeArg::Type(t) if !t.nullable && !t.flexible => {
                                    Some(JTypeArg::Type(ktype_to_cast_jtype(s, t)?))
                                }
                                _ => None,
                            })
                            .collect();
                        if let Some(jargs) = jargs {
                            *args = jargs;
                            e.ty = JType::Class {
                                ty: cls,
                                args: args.clone(),
                                outer: None,
                            };
                            changed = true;
                        }
                    }
                }
            }
            Stmt::If { then, else_, .. } => {
                changed |= coerce_method_returns(then, ret, scope, facts, fuel, depth + 1);
                changed |= coerce_method_returns(else_, ret, scope, facts, fuel, depth + 1);
            }
            Stmt::While { body, .. }
            | Stmt::DoWhile { body, .. }
            | Stmt::ForEach { body, .. }
            | Stmt::For { body, .. }
            | Stmt::ForIn { body, .. }
            | Stmt::ComposeKey { body, .. }
            | Stmt::Synchronized { body, .. }
            | Stmt::Nested(body) => {
                changed |= coerce_method_returns(body, ret, scope, facts, fuel, depth + 1);
            }
            Stmt::Labeled { stmt, .. } => {
                changed |= coerce_method_returns(
                    std::slice::from_mut(stmt.as_mut()),
                    ret,
                    scope,
                    facts,
                    fuel,
                    depth + 1,
                );
            }
            Stmt::Try {
                body,
                catches,
                finally,
                ..
            } => {
                changed |= coerce_method_returns(body, ret, scope, facts, fuel, depth + 1);
                for c in catches {
                    changed |=
                        coerce_method_returns(&mut c.body, ret, scope, facts, fuel, depth + 1);
                }
                if let Some(f) = finally {
                    changed |= coerce_method_returns(f, ret, scope, facts, fuel, depth + 1);
                }
            }
            Stmt::Switch { cases, .. } => {
                for c in cases {
                    changed |=
                        coerce_method_returns(&mut c.body, ret, scope, facts, fuel, depth + 1);
                }
            }
            _ => {}
        }
    }
    changed
}

/// Infers concrete type arguments on raw `ExprKind::New` calls to generic Kotlin classes
/// (e.g. `Box<Int>(3)`, `Box<String>("p")`, `ListSource<String>(listOf("a"))`,
/// `Collector<Any>()`, `Maybe.Some<Int>(1)`, `Pipeline<Int, String, Int>(a, b)`) so the
/// printer does not fall back to `<Any?>` and violate upper bounds or expected generic types.
fn specialise_ctor_generics(
    body: &mut Body,
    known: &Known,
    scope: &Scope<'_>,
    fuel: &mut Fuel,
) -> bool {
    if fuel.consume(1).is_err() {
        return false;
    }
    let Some(planned) = scope
        .facts()
        .plan
        .kotlin()
        .and_then(|k| k.as_any().downcast_ref::<crate::plan::KotlinPlanned>())
    else {
        return false;
    };
    let program = scope.program();
    let s = program.symbols();
    let locals = body.locals.clone();

    let lookup_kc = |ty: dexrs_model::TypeId| -> Option<&crate::km::KmClass> {
        if let Some(cdef) = program.class(ty) {
            if let Some(crate::metadata::KotlinMetadata::Class(kc)) =
                planned.program.metadata(cdef.id).map(|m| &m.metadata)
            {
                return Some(kc);
            }
        }
        if let Some(crate::metadata::KotlinMetadata::Class(kc)) =
            planned.program.library().metadata(ty).map(|m| &m.metadata)
        {
            return Some(kc);
        }
        None
    };

    let infer_expr_jtype = |e: &Expr| -> Option<JType> {
        // Peel casts to `Comparable` / `Object` (erased upper bounds) and `!!` to find concrete type.
        let mut cur = e;
        for _ in 0..4 {
            match &cur.kind {
                ExprKind::NotNull(inner) => cur = inner,
                ExprKind::Cast { ty, e: inner } | ExprKind::NotNullCast { ty, e: inner } => {
                    if let Some(ct) = ty.class_id() {
                        if matches!(
                            s.type_desc(ct),
                            "Ljava/lang/Object;" | "Ljava/lang/Comparable;"
                        ) {
                            cur = inner;
                            continue;
                        }
                    }
                    break;
                }
                _ => break,
            }
        }
        if let ExprKind::Local(id) = cur.kind {
            if let Some(ld) = locals.get(id.index()) {
                if let Some(kl) = &ld.kotlin {
                    if !kl.ty.nullable && kl.ty.fun_type.is_none() {
                        if let Some(jt) = ktype_to_cast_jtype(s, &kl.ty) {
                            if jt.class_id() != Some(known.object) {
                                return Some(jt);
                            }
                        }
                    }
                }
                if ld.ty != JType::Null
                    && ld.ty != JType::VOID
                    && ld.ty.class_id() != Some(known.object)
                {
                    return Some(ld.ty.clone());
                }
            }
        }
        if cur.ty != JType::Null
            && cur.ty != JType::VOID
            && cur.ty.class_id() != Some(known.object)
            && cur
                .ty
                .class_id()
                .is_none_or(|tid| s.type_desc(tid) != "Ljava/lang/Comparable;")
        {
            return Some(cur.ty.clone());
        }
        None
    };

    // Given an expression implementing generic interface `want_desc` (e.g. `Converter<A, B>` or
    // `List<T>`), extracts its concrete `JType` arguments for `want_desc`.
    let extract_super_args = |e: &Expr, want_desc: &str| -> Option<Vec<JType>> {
        // Direct generic expression type (e.g. `object : Converter<String, Int>`, `List<String>`).
        if let JType::Class { ty, args, .. } = &e.ty {
            if !args.is_empty() && s.type_desc(*ty) == want_desc {
                let mut out = Vec::with_capacity(args.len());
                for a in args {
                    match a {
                        JTypeArg::Type(t) | JTypeArg::Extends(t) | JTypeArg::Super(t) => {
                            out.push(t.clone());
                        }
                        JTypeArg::Any => return None,
                    }
                }
                return Some(out);
            }
        }
        // `listOf("a", "bb")` / `mutableListOf(...)`
        if want_desc == "Ljava/util/List;"
            || want_desc == "Ljava/util/Collection;"
            || want_desc == "Ljava/lang/Iterable;"
        {
            if let ExprKind::Call {
                target: dexrs_ir::InvokeTarget::Method(m),
                args,
                ..
            } = &e.kind
            {
                let mname = s.get_string(s.method(*m).name).unwrap_or("");
                if matches!(mname, "listOf" | "mutableListOf" | "arrayListOf") {
                    if let Some(first_ty) = args.first().and_then(infer_expr_jtype) {
                        return Some(vec![first_ty]);
                    }
                }
            }
        }
        // Concrete class implementing `want_desc` in its `KmClass.supertypes` (e.g. `IntToString : Converter<Int, String>`).
        let cls_ty = e.ty.class_id()?;
        let kc = lookup_kc(cls_ty)?;
        for sup in &kc.supertypes {
            if let crate::km::KmClassifier::Class(name) = &sup.classifier {
                let (d, _) = crate::pass::metadata::km_ast::kotlin_class_to_jvm(name);
                if d == want_desc && !sup.arguments.is_empty() {
                    let mut out = Vec::with_capacity(sup.arguments.len());
                    for arg in &sup.arguments {
                        let crate::km::KmTypeProjection::Type { type_: kt, .. } = arg else {
                            return None;
                        };
                        if kt.is_nullable() {
                            return None;
                        }
                        let crate::km::KmClassifier::Class(aname) = &kt.classifier else {
                            return None;
                        };
                        let (adesc, _) = crate::pass::metadata::km_ast::kotlin_class_to_jvm(aname);
                        if let Some(p) = prim_from_desc(&adesc) {
                            out.push(JType::Prim(p));
                        } else {
                            let tid = s.lookup_type(&adesc)?;
                            out.push(JType::class(tid));
                        }
                    }
                    return Some(out);
                }
            }
        }
        None
    };

    let mut changed = false;
    let _ = dexrs_idioms::walk::rewrite_exprs(&mut body.stmts, |e| {
        if fuel.consume(1).is_err() {
            return false;
        }
        let ExprKind::New {
            outer: None,
            ty:
                JType::Class {
                    ty: cls_ty,
                    args,
                    outer: None,
                },
            ctor: Some(_),
            args: call_args,
            body: None,
        } = &mut e.kind
        else {
            return false;
        };
        if !args.is_empty() {
            return false;
        }
        let Some(kc) = lookup_kc(*cls_ty) else {
            return false;
        };
        if kc.type_parameters.is_empty() {
            return false;
        }

        // Case 1: 0-arg constructor whose type parameters all have non-nullable `kotlin/Any`
        // upper bound (e.g. `Collector<in T : Any>()` -> `Collector<Any>()`).
        if call_args.is_empty() {
            let all_nonnull_any = kc.type_parameters.iter().all(|tp| {
                matches!(
                    tp.upper_bounds.as_slice(),
                    [ub] if !ub.is_nullable()
                        && matches!(
                            &ub.classifier,
                            crate::km::KmClassifier::Class(n) if n == "kotlin/Any"
                        )
                )
            });
            if all_nonnull_any {
                *args = vec![JTypeArg::Type(JType::class(known.object)); kc.type_parameters.len()];
                e.ty = JType::Class {
                    ty: *cls_ty,
                    args: args.clone(),
                    outer: None,
                };
                changed = true;
                return true;
            }
            return false;
        }

        // Case 2: Infer each class type parameter from matching `KmConstructor` arguments.
        let Some(kctor) = kc
            .constructors
            .iter()
            .find(|c| c.value_parameters.len() == call_args.len())
        else {
            return false;
        };
        let mut inferred: BTreeMap<i32, JType> = BTreeMap::new();
        let mut conflict = false;
        let mut bind = |tp_id: i32, jt: JType| {
            if let Some(prev) = inferred.get(&tp_id) {
                if *prev != jt {
                    conflict = true;
                }
            } else {
                inferred.insert(tp_id, jt);
            }
        };
        for (vp, arg_expr) in kctor.value_parameters.iter().zip(call_args.iter()) {
            match &vp.type_.classifier {
                crate::km::KmClassifier::TypeParameter(tp_id) => {
                    if let Some(jt) = infer_expr_jtype(arg_expr) {
                        bind(*tp_id, jt);
                    }
                }
                crate::km::KmClassifier::Class(name) if !vp.type_.arguments.is_empty() => {
                    let (want_desc, _) = crate::pass::metadata::km_ast::kotlin_class_to_jvm(name);
                    if let Some(actual_args) = extract_super_args(arg_expr, &want_desc) {
                        if actual_args.len() == vp.type_.arguments.len() {
                            for (p_arg, a_jt) in vp.type_.arguments.iter().zip(actual_args) {
                                if let crate::km::KmTypeProjection::Type { type_: kt, .. } = p_arg {
                                    if let crate::km::KmClassifier::TypeParameter(tp_id) =
                                        kt.classifier
                                    {
                                        bind(tp_id, a_jt);
                                    }
                                }
                            }
                        }
                    }
                }
                _ => {}
            }
        }
        if conflict || inferred.len() != kc.type_parameters.len() {
            return false;
        }
        let mut new_args = Vec::with_capacity(kc.type_parameters.len());
        for tp in &kc.type_parameters {
            let Some(jt) = inferred.get(&tp.id) else {
                return false;
            };
            new_args.push(JTypeArg::Type(jt.clone()));
        }
        *args = new_args;
        e.ty = JType::Class {
            ty: *cls_ty,
            args: args.clone(),
            outer: None,
        };
        changed = true;
        true
    });
    changed
}

/// Unwraps a raw widening cast `(object : ObservableProperty<Int>(0) { .. }) as ReadWriteProperty<*, *>`
/// on a property delegate so kotlinc sees the concrete generic delegate type rather than `<*, *>`.
fn unwrap_delegate_widening_cast(del: &mut Expr, facts: &UnitFacts<'_>) -> bool {
    let program = facts.program;
    let s = program.symbols();
    let planned = facts
        .plan
        .kotlin()
        .and_then(|k| k.as_any().downcast_ref::<crate::plan::KotlinPlanned>());
    let unwrapped = match &del.kind {
        ExprKind::Cast { ty, e } | ExprKind::NotNullCast { ty, e } => {
            let cast_is_raw_prop = matches!(
                ty,
                JType::Class { ty: cid, args, .. }
                    if args.is_empty()
                        && matches!(
                            s.type_desc(*cid),
                            "Lkotlin/properties/ReadWriteProperty;"
                                | "Lkotlin/properties/ReadOnlyProperty;"
                        )
            );
            let inner_is_typed_sub = match (&e.kind, ty.class_id()) {
                (
                    ExprKind::New {
                        ty:
                            JType::Class {
                                ty: inner_ty,
                                args: inner_args,
                                ..
                            },
                        body,
                        ..
                    },
                    Some(cast_ty),
                ) => {
                    let is_sub = program.is_subtype(*inner_ty, cast_ty) == Subtype::Yes
                        || planned.is_some_and(|p| {
                            let cast_desc = s.type_desc(cast_ty);
                            p.program.library().class_file_subtype(*inner_ty, cast_desc)
                                || program.class(*inner_ty).is_some_and(|c| {
                                    c.superclass.is_some_and(|sc| {
                                        p.program.library().class_file_subtype(sc, cast_desc)
                                    }) || c.interfaces.iter().any(|&it| {
                                        p.program.library().class_file_subtype(it, cast_desc)
                                    })
                                })
                        });
                    let has_concrete_type = !inner_args.is_empty()
                        || body.is_some()
                        || planned.is_some_and(|p| {
                            program
                                .class(*inner_ty)
                                .is_some_and(|c| p.program.metadata(c.id).is_none())
                        });
                    has_concrete_type && is_sub
                }
                _ => false,
            };
            (cast_is_raw_prop && inner_is_typed_sub).then(|| (**e).clone())
        }
        _ => None,
    };
    if let Some(inner) = unwrapped {
        *del = inner;
        return true;
    }
    false
}

/// Converts a `JTypeArg` from a parameterized supertype (e.g. `Function1<Int, Int>`,
/// `ObservableProperty<Int>`, `Converter<String, Int>`) to a Kotlin `KType`.
/// The Kotlin type of a Java type argument of a JVM-only class's supertype. Java carries no
/// nullability: callers check the override's JVM descriptor and parameter checks before
/// relying on the non-null form (`params_match_jvm`). `*` is `Any?`.
fn jtype_arg_to_ktype(s: &dexrs_model::Symbols, known: &Known, arg: &JTypeArg) -> KType {
    match arg {
        JTypeArg::Type(t) | JTypeArg::Extends(t) | JTypeArg::Super(t) => {
            if let JType::Class { ty, args, .. } = t {
                if args.is_empty() {
                    if let Some(prim) = boxed_prim_to_jtype(s.type_desc(*ty)) {
                        return KType::not_null(prim);
                    }
                }
            }
            KType::not_null(t.clone())
        }
        JTypeArg::Any => KType::nullable(JType::class(known.object)),
    }
}

/// Whether Kotlin type `k` erases to JVM type `jvm` (a primitive to itself, a class to its
/// class, a type variable to `Object`).
fn erases_to(k: &KType, jvm: &JType, known: &Known) -> bool {
    match (&k.ty, jvm) {
        (JType::Prim(a), JType::Prim(b)) => a == b && !k.nullable,
        (JType::Class { ty: a, .. }, JType::Class { ty: b, .. }) => a == b,
        (JType::Array(a), JType::Array(b)) => a == b,
        (JType::TypeVar { .. }, JType::Class { ty, .. }) => *ty == known.object,
        _ => false,
    }
}

fn unwrap_ref_cast_local(mut e: &Expr) -> Option<LocalId> {
    for _ in 0..LEG_DEPTH {
        match &e.kind {
            ExprKind::Local(l) => return Some(*l),
            ExprKind::Cast { ty, e: inner } if !ty.is_primitive() => e = inner,
            ExprKind::NotNull(inner) | ExprKind::NotNullCast { e: inner, .. } => e = inner,
            _ => return None,
        }
    }
    None
}

fn is_jdk_unbox_method(symbols: &dexrs_model::Symbols, mid: MethodId) -> bool {
    let Some(ms) = symbols.get_method(mid) else {
        return false;
    };
    let desc = symbols.type_desc(ms.class);
    let Some(name) = symbols.get_string(ms.name) else {
        return false;
    };
    matches!(
        (desc, name),
        (
            "Ljava/lang/Number;"
                | "Ljava/lang/Byte;"
                | "Ljava/lang/Short;"
                | "Ljava/lang/Integer;"
                | "Ljava/lang/Long;"
                | "Ljava/lang/Float;"
                | "Ljava/lang/Double;",
            "byteValue" | "shortValue" | "intValue" | "longValue" | "floatValue" | "doubleValue"
        ) | ("Ljava/lang/Boolean;", "booleanValue")
            | ("Ljava/lang/Character;", "charValue")
    )
}

fn pure_unbox_param(
    symbols: &dexrs_model::Symbols,
    e: &Expr,
    params: &[LocalId],
) -> Option<LocalId> {
    match &e.kind {
        ExprKind::Cast { ty, e: inner } if ty.is_primitive() => {
            unwrap_ref_cast_local(inner).filter(|l| params.contains(l))
        }
        ExprKind::Call {
            recv: Some(r),
            target: InvokeTarget::Method(mid),
            args,
            ..
        } if args.is_empty() && is_jdk_unbox_method(symbols, *mid) => {
            unwrap_ref_cast_local(r).filter(|l| params.contains(l))
        }
        ExprKind::KCall(kc) if kc.args.is_empty() && is_jdk_unbox_method(symbols, kc.target) => kc
            .recv
            .as_ref()
            .and_then(unwrap_ref_cast_local)
            .filter(|l| params.contains(l)),
        _ => None,
    }
}

fn is_param_check_stmt(
    planned: &crate::plan::KotlinPlanned,
    symbols: &dexrs_model::Symbols,
    st: &Stmt,
    params: &[LocalId],
) -> Option<LocalId> {
    let Stmt::Expr(Expr {
        kind:
            ExprKind::Call {
                recv,
                target: InvokeTarget::Method(cm),
                args,
                ..
            },
        ..
    }) = st
    else {
        return None;
    };
    if matches!(
        planned.program.runtime().role_of_method(*cm),
        Some(
            crate::plan::RuntimeRole::CheckNotNullParameter
                | crate::plan::RuntimeRole::CheckParameterIsNotNull
        )
    ) {
        return match args.first() {
            Some(Expr {
                kind: ExprKind::Local(l),
                ..
            }) if params.contains(l) => Some(*l),
            _ => None,
        };
    }
    // R8 lowers `Intrinsics.checkNotNullParameter(p, ...)` to `p.getClass()`.
    if args.is_empty()
        && symbols.get_method(*cm).is_some_and(|ms| {
            symbols.type_desc(ms.class) == "Ljava/lang/Object;"
                && symbols.get_string(ms.name) == Some("getClass")
        })
    {
        return recv
            .as_deref()
            .and_then(unwrap_ref_cast_local)
            .filter(|l| params.contains(l));
    }
    None
}

/// Whether `body` checks or dereferences parameter `p` on entry before any observable side
/// effect (skipping only comments, `checkNotNullParameter` / R8 `getClass()` checks, and pure
/// parameter unboxing derefs of other parameters such as `((Number) newValue).intValue()`
/// preceding `((Number) oldValue).intValue()` in `ObservableProperty<Int>` overrides).
fn body_entry_derefs_param(
    planned: &crate::plan::KotlinPlanned,
    symbols: &dexrs_model::Symbols,
    body: &Body,
    p: LocalId,
    params: &[LocalId],
) -> bool {
    for st in &body.stmts {
        if matches!(st, Stmt::Comment(_)) {
            continue;
        }
        if let Some(checked) = is_param_check_stmt(planned, symbols, st, params) {
            if checked == p {
                return true;
            }
            continue;
        }
        let (Stmt::Return(Some(e)) | Stmt::Expr(e) | Stmt::Declare { init: Some(e), .. }) = st
        else {
            return false;
        };
        if first_eval_derefs(e, p, 0) {
            return true;
        }
        if !matches!(st, Stmt::Return(_)) && pure_unbox_param(symbols, e, params).is_some() {
            continue;
        }
        return false;
    }
    false
}

fn first_eval_derefs(e: &Expr, p: LocalId, depth: usize) -> bool {
    if depth > LEG_DEPTH {
        return false;
    }
    let inert = |a: &Expr| matches!(a.kind, ExprKind::Local(_) | ExprKind::Lit(_));
    match &e.kind {
        ExprKind::Call {
            recv: Some(r),
            args,
            ..
        }
        | ExprKind::ExternCall {
            recv: Some(r),
            args,
            ..
        }
        | ExprKind::SynthCall {
            recv: Some(r),
            args,
            ..
        } => {
            if unwrap_ref_cast_local(r) == Some(p) {
                args.iter().all(inert)
            } else {
                first_eval_derefs(r, p, depth + 1)
            }
        }
        ExprKind::KCall(kc) if kc.recv.is_some() => {
            let Some(r) = kc.recv.as_ref() else {
                return false;
            };
            if unwrap_ref_cast_local(r) == Some(p) {
                kc.args.iter().all(|a| inert(&a.value))
            } else {
                first_eval_derefs(r, p, depth + 1)
            }
        }
        ExprKind::Call {
            recv: None, args, ..
        } => args
            .first()
            .is_some_and(|a| first_eval_derefs(a, p, depth + 1)),
        ExprKind::Field { obj: Some(r), .. } | ExprKind::ArrayLength(r) => {
            unwrap_ref_cast_local(r) == Some(p) || first_eval_derefs(r, p, depth + 1)
        }
        ExprKind::Cast { ty, e: x } if ty.is_primitive() => {
            unwrap_ref_cast_local(x) == Some(p) || first_eval_derefs(x, p, depth + 1)
        }
        ExprKind::Cast { e: x, .. }
        | ExprKind::NotNullCast { e: x, .. }
        | ExprKind::NotNull(x)
        | ExprKind::Unary { e: x, .. } => first_eval_derefs(x, p, depth + 1),
        ExprKind::Assign {
            target,
            value,
            op: None,
        } if matches!(target.kind, ExprKind::Local(_)) => first_eval_derefs(value, p, depth + 1),
        _ => false,
    }
}

/// Whether the top-level statements of `body` check parameter `p` with the runtime map's
/// `checkNotNullParameter` / `checkParameterIsNotNull` (kotlinc emits that check for a
/// non-null parameter, so declaring it non-null reproduces the original's behaviour).
fn body_checks_param(planned: &crate::plan::KotlinPlanned, body: &Body, p: LocalId) -> bool {
    body.stmts.iter().any(|st| {
        let Stmt::Expr(Expr {
            kind:
                ExprKind::Call {
                    target: InvokeTarget::Method(cm),
                    args,
                    ..
                },
            ..
        }) = st
        else {
            return false;
        };
        matches!(
            planned.program.runtime().role_of_method(*cm),
            Some(
                crate::plan::RuntimeRole::CheckNotNullParameter
                    | crate::plan::RuntimeRole::CheckParameterIsNotNull
            )
        ) && args
            .first()
            .is_some_and(|a| matches!(a.kind, ExprKind::Local(l) if l == p))
    })
}

fn boxed_prim_to_jtype(desc: &str) -> Option<JType> {
    match desc {
        "Ljava/lang/Boolean;" => Some(JType::Prim(Prim::Boolean)),
        "Ljava/lang/Byte;" => Some(JType::Prim(Prim::Byte)),
        "Ljava/lang/Short;" => Some(JType::Prim(Prim::Short)),
        "Ljava/lang/Character;" => Some(JType::Prim(Prim::Char)),
        "Ljava/lang/Integer;" => Some(JType::Prim(Prim::Int)),
        "Ljava/lang/Long;" => Some(JType::Prim(Prim::Long)),
        "Ljava/lang/Float;" => Some(JType::Prim(Prim::Float)),
        "Ljava/lang/Double;" => Some(JType::Prim(Prim::Double)),
        _ => None,
    }
}

/// For JVM-only anonymous/local classes (`class.kotlin.is_none()`) implementing a parameterized
/// generic supertype (`FunctionN<P1..PN, R>`, `ObservableProperty<V>`, `Converter<A, B>`,
/// `Comparator<T>`), synthesises a `KotlinFunDecl` on overriding methods with `m.kotlin.is_none()`
/// so parameter and return nullability/types match the instantiated supertype instead of
/// defaulting to JVM-nullable `T?` / `Any?`.
fn align_generic_super_overrides(
    class: &mut ClassAst,
    facts: &UnitFacts<'_>,
    known: &Known,
    fuel: &mut Fuel,
) -> bool {
    type MatchedParam = (KType, Option<dexrs_model::TypeId>);
    if class.kotlin.is_some() || fuel.consume(1).is_err() {
        return false;
    }
    let Some(planned) = facts
        .plan
        .kotlin()
        .and_then(|k| k.as_any().downcast_ref::<crate::plan::KotlinPlanned>())
    else {
        return false;
    };
    let program = facts.program;
    let s = program.symbols();

    // Collect parameterized supertypes on `class`.
    let param_supers: Vec<(dexrs_model::TypeId, Vec<JTypeArg>)> = class
        .superclass
        .iter()
        .chain(&class.interfaces)
        .filter_map(|st| match st {
            JType::Class { ty, args, .. } if !args.is_empty() => Some((*ty, args.clone())),
            _ => None,
        })
        .collect();
    if param_supers.is_empty() {
        return false;
    }

    let mut changed = false;

    // A JVM-only synthetic subclass of `FunctionReference` / `FunctionReferenceImpl` /
    // `AdaptedFunctionReference` / `PropertyReference*Impl` inherits raw `KFunction` ->
    // `Function<Any?>` in Kotlin. Implementing `FunctionN<P1..PN, R>` with `R != Any?` then fails
    // kotlinc with `INCONSISTENT_TYPE_PARAMETER_VALUES` on `Function<out R>`. Widening the
    // supertype's return type arg to `Any?` keeps `Function<Any?>` consistent while preserving
    // `invoke`'s covariant return type `R` (`R <: Any?`) computed from `param_supers` below.
    let inherits_raw_function = class
        .superclass
        .as_ref()
        .and_then(JType::class_id)
        .is_some_and(|st| {
            matches!(
                s.type_desc(st),
                "Lkotlin/jvm/internal/FunctionReference;"
                    | "Lkotlin/jvm/internal/FunctionReferenceImpl;"
                    | "Lkotlin/jvm/internal/AdaptedFunctionReference;"
                    | "Lkotlin/jvm/internal/PropertyReference0;"
                    | "Lkotlin/jvm/internal/PropertyReference0Impl;"
                    | "Lkotlin/jvm/internal/PropertyReference1;"
                    | "Lkotlin/jvm/internal/PropertyReference1Impl;"
                    | "Lkotlin/jvm/internal/PropertyReference2;"
                    | "Lkotlin/jvm/internal/PropertyReference2Impl;"
                    | "Lkotlin/jvm/internal/MutablePropertyReference0;"
                    | "Lkotlin/jvm/internal/MutablePropertyReference0Impl;"
                    | "Lkotlin/jvm/internal/MutablePropertyReference1;"
                    | "Lkotlin/jvm/internal/MutablePropertyReference1Impl;"
                    | "Lkotlin/jvm/internal/MutablePropertyReference2;"
                    | "Lkotlin/jvm/internal/MutablePropertyReference2Impl;"
            )
        });
    if inherits_raw_function {
        for iface in &mut class.interfaces {
            if let JType::Class { ty, args, .. } = iface {
                let desc = s.type_desc(*ty);
                if let Some(arity) = desc
                    .strip_prefix("Lkotlin/jvm/functions/Function")
                    .and_then(|r| r.strip_suffix(';'))
                    .and_then(|r| r.parse::<usize>().ok())
                {
                    if args.len() == arity + 1 {
                        if let Some(slot) = args.get_mut(arity) {
                            if !matches!(slot, JTypeArg::Any) {
                                *slot = JTypeArg::Any;
                                changed = true;
                            }
                        }
                    }
                }
            }
        }
    }

    let lookup_kc = |ty: dexrs_model::TypeId| -> Option<&crate::km::KmClass> {
        planned
            .program
            .library()
            .metadata(ty)
            .or_else(|| {
                program
                    .class(ty)
                    .and_then(|d| planned.program.metadata(d.id))
            })
            .and_then(|m| match &m.metadata {
                crate::metadata::KotlinMetadata::Class(kc) if !kc.type_parameters.is_empty() => {
                    Some(kc.as_ref())
                }
                _ => None,
            })
    };

    let instantiate_km = |kt: &crate::km::KmType, tp_map: &BTreeMap<i32, KType>| -> Option<KType> {
        match &kt.classifier {
            crate::km::KmClassifier::TypeParameter(id) => {
                let mut base = tp_map.get(id)?.clone();
                if kt.is_nullable() {
                    base.nullable = true;
                }
                Some(base)
            }
            crate::km::KmClassifier::Class(name) => {
                if let Some(p) = kotlin_prim_name(name) {
                    let mut res = KType::not_null(JType::Prim(p));
                    res.nullable = kt.is_nullable();
                    return Some(res);
                }
                let (desc, _) = crate::pass::metadata::km_ast::kotlin_class_to_jvm(name);
                if let Some(p) = prim_from_desc(&desc) {
                    let mut res = KType::not_null(JType::Prim(p));
                    res.nullable = kt.is_nullable();
                    return Some(res);
                }
                if desc == "Lkotlin/Unit;" {
                    return Some(KType::not_null(JType::VOID));
                }
                let tid = s.lookup_type(&desc)?;
                let mut kargs = Vec::with_capacity(kt.arguments.len());
                for a in &kt.arguments {
                    match a {
                        crate::km::KmTypeProjection::Star => kargs.push(dexrs_ast::KTypeArg::Star),
                        crate::km::KmTypeProjection::Type { variance, type_ } => {
                            let inner = match &type_.classifier {
                                crate::km::KmClassifier::TypeParameter(id) => {
                                    tp_map.get(id)?.clone()
                                }
                                _ => return None,
                            };
                            kargs.push(match variance {
                                crate::km::KmVariance::Invariant => {
                                    dexrs_ast::KTypeArg::Type(inner)
                                }
                                crate::km::KmVariance::In => dexrs_ast::KTypeArg::In(inner),
                                crate::km::KmVariance::Out => dexrs_ast::KTypeArg::Out(inner),
                            });
                        }
                    }
                }
                Some(KType {
                    ty: JType::class(tid),
                    args: kargs,
                    nullable: kt.is_nullable(),
                    flexible: false,
                    mutable: false,
                    fun_type: None,
                })
            }
            crate::km::KmClassifier::TypeAlias(_) => None,
        }
    };

    for member in &mut class.members {
        let MemberAst::Method(m) = member else {
            continue;
        };
        if m.hidden.is_some()
            || m.kotlin.is_some()
            || m.access.is_static()
            || m.access.is_bridge()
            || matches!(m.kind, MethodKind::Constructor | MethodKind::StaticInit)
        {
            continue;
        }
        let Some(msym) = s.get_method(m.id) else {
            continue;
        };
        let Some(mname) = s.get_string(msym.name) else {
            continue;
        };

        // Match against parameterized `FunctionN`, `Comparator`, or Kotlin `KmClass`.
        // Each matched parameter carries an optional JVM upper-bound erasure `Some(bound_ty)` when
        // the overridden supertype method declares that parameter as a generic type parameter
        // (e.g. `ObservableProperty<V>.afterChange(KProperty<*>, V, V)` where `V` erases to
        // `Object` even when instantiated as `Int`).
        let mut matched: Option<(Vec<MatchedParam>, KType)> = None;
        for (sup_ty, sup_args) in &param_supers {
            let sup_desc = s.type_desc(*sup_ty);
            // 1. `kotlin.jvm.functions.FunctionN<P1..PN, R>.invoke`
            if mname == "invoke" {
                if let Some(rest) = sup_desc
                    .strip_prefix("Lkotlin/jvm/functions/Function")
                    .and_then(|r| r.strip_suffix(';'))
                {
                    if let Ok(arity) = rest.parse::<usize>() {
                        if sup_args.len() == arity + 1 && m.params.len() == arity {
                            if let (Some(head), Some(ret_arg)) =
                                (sup_args.get(..arity), sup_args.get(arity))
                            {
                                let p_tys: Vec<MatchedParam> = head
                                    .iter()
                                    .map(|a| (jtype_arg_to_ktype(s, known, a), None))
                                    .collect();
                                let ret_ty = if m.ret.is_void() {
                                    KType::not_null(JType::VOID)
                                } else {
                                    jtype_arg_to_ktype(s, known, ret_arg)
                                };
                                matched = Some((p_tys, ret_ty));
                                break;
                            }
                        }
                    }
                }
            }
            // 2. `java.util.Comparator<T>.compare`
            if mname == "compare"
                && sup_desc == "Ljava/util/Comparator;"
                && sup_args.len() == 1
                && m.params.len() == 2
            {
                if let Some(arg0) = sup_args.first() {
                    let t = jtype_arg_to_ktype(s, known, arg0);
                    matched = Some((
                        vec![(t.clone(), None), (t, None)],
                        KType::not_null(JType::Prim(Prim::Int)),
                    ));
                    break;
                }
            }
            // 3. Parameterized Kotlin `KmClass` (e.g. `ObservableProperty<Int>`, `Converter<String, Int>`).
            if let Some(kc) = lookup_kc(*sup_ty) {
                if kc.type_parameters.len() == sup_args.len() {
                    if let Some(km_fn) = kc
                        .functions
                        .iter()
                        .find(|f| f.name == mname && f.value_parameters.len() == m.params.len())
                    {
                        let tp_map: BTreeMap<i32, KType> = kc
                            .type_parameters
                            .iter()
                            .zip(sup_args.iter())
                            .map(|(tp, a)| (tp.id, jtype_arg_to_ktype(s, known, a)))
                            .collect();
                        let tp_erasure = |tp_id: i32| -> Option<dexrs_model::TypeId> {
                            let tp = kc.type_parameters.iter().find(|tp| tp.id == tp_id)?;
                            let Some(ub) = tp.upper_bounds.first() else {
                                return Some(known.object);
                            };
                            match &ub.classifier {
                                crate::km::KmClassifier::Class(name) => {
                                    let (desc, _) =
                                        crate::pass::metadata::km_ast::kotlin_class_to_jvm(name);
                                    s.lookup_type(&desc)
                                }
                                _ => None,
                            }
                        };
                        let p_tys: Option<Vec<MatchedParam>> = km_fn
                            .value_parameters
                            .iter()
                            .map(|vp| {
                                let kty = instantiate_km(&vp.type_, &tp_map)?;
                                let tp_bound = match &vp.type_.classifier {
                                    crate::km::KmClassifier::TypeParameter(tp_id) => {
                                        tp_erasure(*tp_id)
                                    }
                                    _ => None,
                                };
                                Some((kty, tp_bound))
                            })
                            .collect();
                        let ret_ty = if m.ret.is_void() {
                            Some(KType::not_null(JType::VOID))
                        } else {
                            instantiate_km(&km_fn.return_type, &tp_map)
                        };
                        if let (Some(p_tys), Some(ret_ty)) = (p_tys, ret_ty) {
                            matched = Some((p_tys, ret_ty));
                            break;
                        }
                    }
                }
            }
        }
        let Some((p_tys, ret_ty)) = matched else {
            continue;
        };
        if p_tys.len() != m.params.len() {
            continue;
        }
        // The synthesised types must erase to this method's own JVM descriptor (or, for an
        // overridden generic type-parameter slot like `ObservableProperty<V>`, to that type
        // parameter's upper-bound JVM erasure such as `Object`), and a non-null reference
        // parameter needs the original's own parameter check (kotlinc adds one).
        let all_param_locals: Vec<LocalId> = m.params.iter().map(|jp| jp.local).collect();
        let params_ok = m.params.iter().zip(&p_tys).all(|(jp, (pty, tp_bound))| {
            let Some(jvm) = m.body.local(jp.local).map(|d| &d.ty) else {
                return false;
            };
            let erased_ok = erases_to(pty, jvm, known)
                || tp_bound
                    .is_some_and(|bound| matches!(jvm, JType::Class { ty, .. } if *ty == bound));
            erased_ok
                && (pty.nullable
                    || jvm.is_primitive()
                    || body_checks_param(planned, &m.body, jp.local)
                    || body_entry_derefs_param(planned, s, &m.body, jp.local, &all_param_locals))
        });
        // kotlinc boxes a primitive return that overrides a type-parameter return
        // (`(Int) -> Int` compiles `invoke(I)Ljava/lang/Integer;`); a primitive return also
        // keeps its own erasure.
        let ret_ok = if m.ret.is_void() {
            ret_ty.ty.is_void()
        } else {
            erases_to(&ret_ty, &m.ret, known)
                || match (&ret_ty.ty, &m.ret) {
                    (JType::Prim(p), JType::Class { ty, .. }) => {
                        !ret_ty.nullable
                            && boxed_prim_to_jtype(s.type_desc(*ty)) == Some(JType::Prim(*p))
                    }
                    _ => false,
                }
        };
        if !params_ok || !ret_ok {
            continue;
        }
        let mut kparams = Vec::with_capacity(m.params.len());
        for (idx, (jp, (pty, _))) in m.params.iter().zip(p_tys).enumerate() {
            let pname: Box<str> = m
                .body
                .local(jp.local)
                .and_then(|d| d.name_hint.as_ref().and_then(|h| h.text()))
                .filter(|n| !n.is_empty())
                .map_or_else(|| format!("p{}", idx + 1).into(), Into::into);
            if let Some(ld) = m.body.local_mut(jp.local) {
                ld.kotlin = Some(dexrs_ast::KLocal {
                    ty: pty.clone(),
                    null: pty.null(),
                    explicit_type: false,
                });
            }
            kparams.push(dexrs_ast::KParam {
                local: jp.local,
                name: pname,
                ty: pty,
                default: None,
                vararg: false,
            });
        }
        let visibility = if m.access.is_protected() {
            dexrs_ast::KVisibility::Protected
        } else if m.access.is_private() {
            dexrs_ast::KVisibility::Private
        } else {
            dexrs_ast::KVisibility::Public
        };
        m.kotlin = Some(Box::new(dexrs_ast::KotlinFunDecl {
            name: mname.into(),
            modifiers: dexrs_ast::KModifiers {
                visibility,
                modality: dexrs_ast::Modality::Open,
                flags: dexrs_ast::KFlags::OVERRIDE,
                jvm: Vec::new(),
            },
            type_params: Vec::new(),
            receiver: None,
            receiver_local: None,
            params: kparams,
            ret: ret_ty,
        }));
        changed = true;
    }
    changed
}

/// Rewrites a `KLambda` passed to an extension-function parameter `R.(P...) -> Ret` when the
/// lambda declares the receiver as an explicit first parameter (`buildText({ sb: StringBuilder ->
/// sb.append("x") })` -> `buildText({ this.append("x") })`).
fn fix_receiver_lambda_args(body: &mut Body, scope: &Scope<'_>, fuel: &mut Fuel) -> bool {
    if fuel.consume(1).is_err() {
        return false;
    }
    let Some(planned) = scope
        .facts()
        .plan
        .kotlin()
        .and_then(|k| k.as_any().downcast_ref::<crate::plan::KotlinPlanned>())
    else {
        return false;
    };
    let program = scope.program();
    let s = program.symbols();
    let locals = body.locals.clone();
    let mut changed = false;

    let w = dexrs_idioms::walk::rewrite_exprs(&mut body.stmts, |e| {
        if fuel.consume(1).is_err() {
            return false;
        }
        let ExprKind::Call {
            target: dexrs_ir::InvokeTarget::Method(m),
            args,
            ..
        } = &mut e.kind
        else {
            return false;
        };
        let msym = s.method(*m);
        let mname = s.get_string(msym.name).unwrap_or("");
        let mdesc = s.proto_descriptor(msym.proto);
        let km_fns: Option<&[crate::km::KmFunction]> = program
            .class(msym.class)
            .and_then(|c| planned.program.metadata(c.id))
            .or_else(|| planned.program.library().metadata(msym.class))
            .and_then(|meta| match &meta.metadata {
                crate::metadata::KotlinMetadata::Class(kc) => Some(kc.functions.as_slice()),
                crate::metadata::KotlinMetadata::FileFacade(kp)
                | crate::metadata::KotlinMetadata::MultiFileClassPart { package: kp, .. } => {
                    Some(kp.functions.as_slice())
                }
                _ => None,
            });
        let Some(km_fn) = km_fns.and_then(|fns| {
            fns.iter().find(|f| {
                f.signature
                    .as_ref()
                    .is_some_and(|sig| sig.name == mname && sig.descriptor == mdesc)
            })
        }) else {
            return false;
        };
        let ext_offset = usize::from(km_fn.receiver_parameter_type.is_some());
        let mut hit = false;
        for (vp_idx, vp) in km_fn.value_parameters.iter().enumerate() {
            let Some(arg_expr) = args.get_mut(ext_offset + vp_idx) else {
                continue;
            };
            // Coerce raw synthetic `FunctionN` args and `KLambda` return expressions against
            // concrete Kotlin function-type parameters (e.g. `keep({ useAll$lambda$0() })`).
            if !km_type_has_type_param(&vp.type_, 0) {
                let param_kty = crate::pass::metadata::km_ast::km_to_ktype(
                    s,
                    &crate::pass::metadata::km_ast::TpScope::default(),
                    &vp.type_,
                    false,
                    None,
                );
                if let Some(ft) = param_kty.fun_type.as_deref() {
                    if maybe_cast_raw_synth_fun(arg_expr, &param_kty, scope, scope.facts()) {
                        changed = true;
                        hit = true;
                    } else if let ExprKind::KLambda(kl) = &mut arg_expr.kind {
                        if coerce_klambda_return(kl, &ft.ret, scope, scope.facts()) {
                            changed = true;
                            hit = true;
                        }
                    }
                }
            }
            let is_ext_fn = vp
                .type_
                .annotations
                .iter()
                .any(|a| a.class_name == "kotlin/ExtensionFunctionType");
            if !is_ext_fn {
                continue;
            }
            let ExprKind::KLambda(kl) = &mut arg_expr.kind else {
                continue;
            };
            // `FunctionN<R, P1..P{N-1}, Ret>` has `N = arguments.len() - 1` JVM params.
            let expected_jvm_params = vp.type_.arguments.len().saturating_sub(1);
            if kl.params.len() != expected_jvm_params || kl.params.is_empty() {
                continue;
            }
            let Some(recv_local) = kl.params.first().map(|p| p.local) else {
                continue;
            };
            let recv_ty = locals
                .get(recv_local.index())
                .map_or(JType::Null, |d| d.ty.clone());
            if !receiver_lambda_rewritable(program, kl, recv_local, &recv_ty, fuel) {
                continue;
            }
            // Drop the leading `checkNotNullParameter($this$x, ..)` on the receiver parameter
            // (kotlinc emits it again for the extension lambda's receiver).
            if let Some(Stmt::Expr(Expr {
                kind:
                    ExprKind::Call {
                        target: dexrs_ir::InvokeTarget::Method(cm),
                        args: cargs,
                        ..
                    },
                ..
            })) = kl.body.stmts.first()
            {
                if matches!(
                    planned.program.runtime().role_of_method(*cm),
                    Some(
                        crate::plan::RuntimeRole::CheckNotNullParameter
                            | crate::plan::RuntimeRole::CheckParameterIsNotNull
                    )
                ) && cargs
                    .first()
                    .is_some_and(|a| matches!(a.kind, ExprKind::Local(l) if l == recv_local))
                {
                    kl.body.stmts.remove(0);
                }
            }
            kl.params.remove(0);
            let this_expr = Expr::synth(ExprKind::This, recv_ty);
            crate::pass::metadata::km_ast::substitute_local_in_stmts(
                &mut kl.body.stmts,
                recv_local,
                &this_expr,
            );
            if let Some(val_e) = &mut kl.body.value {
                crate::pass::metadata::km_ast::substitute_local_in_expr(
                    val_e, recv_local, &this_expr,
                );
            }
            changed = true;
            hit = true;
        }
        hit
    });
    let _ = w;
    changed
}

/// Whether the explicit receiver parameter `recv` of lambda `kl` can become the implicit
/// `this` of an extension lambda without changing what any name binds to: the body has no
/// `this`/`super` of its own (it would rebind to the receiver), `recv` is never assigned and
/// is not used inside a nested lambda or class body (where `this` means something else), and
/// no unqualified call in the body names a member of the receiver type (an implicit-receiver
/// member wins over the top-level function the original called).
fn receiver_lambda_rewritable(
    program: &dexrs_model::Program<'_>,
    kl: &dexrs_ast::KLambda,
    recv: LocalId,
    recv_ty: &JType,
    fuel: &mut Fuel,
) -> bool {
    let s = program.symbols();
    let mut ok = true;
    let mut bare_names: BTreeSet<String> = BTreeSet::new();
    let mut visit = |e: &Expr, ok: &mut bool| {
        if fuel.consume(1).is_err() {
            *ok = false;
            return;
        }
        match &e.kind {
            ExprKind::This | ExprKind::Super => *ok = false,
            ExprKind::Assign { target, .. } => {
                if matches!(target.kind, ExprKind::Local(l) if l == recv) {
                    *ok = false;
                }
            }
            ExprKind::Unary { op, e: x } if op.is_increment() => {
                if matches!(x.kind, ExprKind::Local(l) if l == recv) {
                    *ok = false;
                }
            }
            ExprKind::KLambda(_)
            | ExprKind::Lambda { .. }
            | ExprKind::New { body: Some(_), .. } => {
                if crate::pass::metadata::km_ast::count_local_in_expr(e, recv) != Some(0) {
                    *ok = false;
                }
            }
            ExprKind::Call {
                recv: None,
                target: dexrs_ir::InvokeTarget::Method(m),
                ..
            } => {
                if let Some(n) = s.get_method(*m).and_then(|ms| s.get_string(ms.name)) {
                    bare_names.insert(n.to_owned());
                }
            }
            ExprKind::KCall(kc) if kc.recv.is_none() => {
                if let Some(n) = s.get_method(kc.target).and_then(|ms| s.get_string(ms.name)) {
                    bare_names.insert(n.to_owned());
                }
            }
            ExprKind::SynthCall {
                recv: None, name, ..
            }
            | ExprKind::ExternCall {
                recv: None, name, ..
            } => {
                bare_names.insert(name.rsplit('.').next().unwrap_or(name).to_owned());
            }
            _ => {}
        }
    };
    let w1 = dexrs_idioms::walk::for_each_expr(&kl.body.stmts, &mut |e| visit(e, &mut ok));
    let w2 = kl
        .body
        .value
        .as_deref()
        .map(|v| dexrs_idioms::walk::for_each_expr_in(v, &mut |e| visit(e, &mut ok)));
    if !ok || w1.truncated || w2.is_some_and(|w| w.truncated) {
        return false;
    }
    if !dexrs_idioms::walk::find_stmts(&kl.body.stmts, |st| matches!(st, Stmt::LocalClass(_)))
        .surely_none()
    {
        return false;
    }
    if bare_names.is_empty() {
        return true;
    }
    // Member names of the receiver type and its supertypes.
    let Some(start) = recv_ty.class_id() else {
        return false;
    };
    let mut queue: Vec<String> = vec![s.type_desc(start).to_owned()];
    let mut seen: BTreeSet<String> = BTreeSet::new();
    while let Some(desc) = queue.pop() {
        if seen.len() >= 32 {
            return false;
        }
        if !seen.insert(desc.clone()) || fuel.consume(1).is_err() {
            continue;
        }
        if let Some(def) = s.lookup_type(&desc).and_then(|t| program.class(t)) {
            for md in &def.methods {
                if let Some(n) = s.get_method(md.id).and_then(|ms| s.get_string(ms.name)) {
                    if bare_names.contains(n) {
                        return false;
                    }
                }
            }
            if let Some(sup) = def.superclass {
                queue.push(s.type_desc(sup).to_owned());
            }
            for &i in def.interfaces.iter() {
                queue.push(s.type_desc(i).to_owned());
            }
        } else if let Some(c) = program.framework().and_then(|fw| fw.find(&desc)) {
            for fm in c.methods() {
                if bare_names.contains(fm.name()) {
                    return false;
                }
            }
            if let Some(sup) = c.superclass() {
                queue.push(sup.to_owned());
            }
            for i in c.interfaces() {
                queue.push(i.to_owned());
            }
        } else {
            // An unknown supertype may declare anything.
            return false;
        }
    }
    true
}

fn km_type_has_type_param(ty: &crate::km::KmType, depth: usize) -> bool {
    if depth >= 8 {
        return true;
    }
    if matches!(ty.classifier, crate::km::KmClassifier::TypeParameter(_)) {
        return true;
    }
    ty.arguments.iter().any(|arg| match arg {
        crate::km::KmTypeProjection::Star => false,
        crate::km::KmTypeProjection::Type { type_, .. } => km_type_has_type_param(type_, depth + 1),
    })
}

/// Coerces a `KLambda`'s return/tail expression to match an expected Kotlin return type `ret`:
/// an erased `Any?` value into a type-parameter slot prints `as T` (an unchecked cast, no
/// instruction), a raw `C` into a nullable `C<Args>?` slot prints `as C<Args>`.
fn coerce_klambda_return(
    kl: &mut dexrs_ast::KLambda,
    ret: &KType,
    scope: &Scope<'_>,
    facts: &UnitFacts<'_>,
) -> bool {
    if ret.ty.is_void() && ret.fun_type.is_none() {
        return false;
    }
    let _ = facts;
    let program = scope.program();
    let s = program.symbols();

    let coerce_expr = |e: &mut Expr| -> bool {
        if matches!(
            e.kind,
            ExprKind::NotNull(_)
                | ExprKind::NotNullCast { .. }
                | ExprKind::Cast { .. }
                | ExprKind::Lit(_)
                | ExprKind::New { .. }
                | ExprKind::This
                | ExprKind::KLambda(_)
        ) {
            return false;
        }
        if matches!(ret.ty, JType::TypeVar { .. }) && e.ty.class_id() == Some(program.object_type())
        {
            let cast_jty = ret.ty.clone();
            let inner = std::mem::replace(e, Expr::lit(Literal::Null, JType::Null));
            let kind = if ret.nullable {
                ExprKind::Cast {
                    ty: cast_jty.clone(),
                    e: Box::new(inner),
                }
            } else {
                ExprKind::NotNullCast {
                    ty: cast_jty.clone(),
                    e: Box::new(inner),
                }
            };
            *e = Expr::synth(kind, cast_jty);
            return true;
        }
        // A raw `C` narrowed to `C<Args>` only where the slot is nullable: a non-null cast adds
        // a null check the original does not have (`docs/KOTLIN.md` §3.3).
        if ret.nullable && !ret.args.is_empty() {
            if let JType::Class {
                ty: ety,
                args: eargs,
                ..
            } = &e.ty
            {
                if eargs.is_empty() && Some(*ety) == ret.ty.class_id() {
                    if let Some(cast_jty) = ktype_to_cast_jtype(s, ret) {
                        let inner = std::mem::replace(e, Expr::lit(Literal::Null, JType::Null));
                        let kind = if ret.nullable {
                            ExprKind::Cast {
                                ty: cast_jty.clone(),
                                e: Box::new(inner),
                            }
                        } else {
                            ExprKind::NotNullCast {
                                ty: cast_jty.clone(),
                                e: Box::new(inner),
                            }
                        };
                        *e = Expr::synth(kind, cast_jty);
                        return true;
                    }
                }
            }
        }
        // `!!` on a call result in a lambda's return slot only when the callee surely returns
        // non-null (it never throws then); otherwise the original may return `null` where `!!`
        // would throw (`docs/KOTLIN.md` §3.3, §5.3).
        if !ret.nullable
            && !e.ty.is_primitive()
            && !e.ty.is_void()
            && call_surely_non_null(scope, e)
        {
            let ty = e.ty.clone();
            let inner = std::mem::replace(e, Expr::lit(Literal::Null, JType::Null));
            *e = Expr::synth(ExprKind::NotNull(Box::new(inner)), ty);
            return true;
        }
        false
    };

    let mut changed = false;
    if let Some(val_e) = &mut kl.body.value {
        changed |= coerce_expr(val_e);
    } else if let Some(Stmt::Expr(last_e)) = kl.body.stmts.last_mut() {
        changed |= coerce_expr(last_e);
    }
    for st in &mut kl.body.stmts {
        if let Stmt::Return(Some(re)) = st {
            changed |= coerce_expr(re);
        }
    }
    changed
}

/// Coerces the initializer argument of `by lazy(...)` on a property of known type `prop_ty`
/// when R8 leaves a raw synthetic `Function0` class (`Config$0`) or nullable helper lambda.
fn coerce_lazy_delegate(
    del: &mut Expr,
    prop_ty: &KType,
    scope: &Scope<'_>,
    facts: &UnitFacts<'_>,
) -> bool {
    let ExprKind::Call {
        target: dexrs_ir::InvokeTarget::Method(m),
        args,
        ..
    } = &mut del.kind
    else {
        return false;
    };
    if args.is_empty() || args.len() > 2 {
        return false;
    }
    let s = scope.program().symbols();
    let msym = s.method(*m);
    if s.get_string(msym.name) != Some("lazy")
        || !s.type_desc(msym.class).starts_with("Lkotlin/LazyKt")
    {
        return false;
    }
    let Some(fn0_ty) = s.lookup_type("Lkotlin/jvm/functions/Function0;") else {
        return false;
    };
    let Some(init_arg) = args.last_mut() else {
        return false;
    };
    let fn_kty = KType {
        ty: JType::class(fn0_ty),
        args: Vec::new(),
        nullable: false,
        flexible: false,
        mutable: false,
        fun_type: Some(Box::new(dexrs_ast::KFunType {
            suspend: false,
            composable: false,
            receiver: None,
            params: Vec::new(),
            ret: prop_ty.clone(),
        })),
    };
    if maybe_cast_raw_synth_fun(init_arg, &fn_kty, scope, facts) {
        return true;
    }
    if let ExprKind::KLambda(kl) = &mut init_arg.kind {
        return coerce_klambda_return(kl, prop_ty, scope, facts);
    }
    false
}

/// Resolves the instantiated return `KType` of a functional/SAM interface `sam_ty` given its
/// parameterized `ret` type (e.g. `ReadOnlyProperty<Any?, T>` -> `T`).
fn sam_return_ktype(
    sam_ty: dexrs_model::TypeId,
    ret: &KType,
    scope: &Scope<'_>,
    facts: &UnitFacts<'_>,
) -> Option<KType> {
    let planned = facts
        .plan
        .kotlin()
        .and_then(|k| k.as_any().downcast_ref::<crate::plan::KotlinPlanned>())?;
    let kp = &planned.program;
    let kc = kp
        .library()
        .metadata(sam_ty)
        .and_then(|m| match &m.metadata {
            crate::metadata::KotlinMetadata::Class(c) => Some(c),
            _ => None,
        })
        .or_else(|| {
            let cid = scope.program().class_id(sam_ty)?;
            match &kp.metadata(cid)?.metadata {
                crate::metadata::KotlinMetadata::Class(c) => Some(c),
                _ => None,
            }
        })?;
    let mut abstract_fns = kc
        .functions
        .iter()
        .filter(|f| f.flags.modality() == crate::km::KmModality::Abstract);
    let sam_fn = abstract_fns.next()?;
    if abstract_fns.next().is_some() {
        return None;
    }
    let crate::km::KmClassifier::TypeParameter(tp_id) = sam_fn.return_type.classifier else {
        return None;
    };
    let idx = kc.type_parameters.iter().position(|tp| tp.id == tp_id)?;
    let dexrs_ast::KTypeArg::Type(arg_kty) = ret.args.get(idx)? else {
        return None;
    };
    let mut out = arg_kty.clone();
    if sam_fn.return_type.is_nullable() {
        out.nullable = true;
    }
    Some(out)
}

/// Applies `coerce_lazy_delegate` to local delegated properties (`val x: T by lazy(...)`).
fn coerce_local_delegates(body: &mut Body, scope: &Scope<'_>, fuel: &mut Fuel) -> bool {
    fn walk_stmts(
        stmts: &mut [Stmt],
        locals: &[dexrs_ast::LocalDecl],
        scope: &Scope<'_>,
        facts: &UnitFacts<'_>,
        fuel: &mut Fuel,
        depth: usize,
    ) -> bool {
        if depth > LEG_DEPTH || fuel.consume(1).is_err() {
            return false;
        }
        let mut changed = false;
        for st in stmts {
            match st {
                Stmt::Declare {
                    local,
                    init: Some(init),
                } => {
                    if let ExprKind::LocalDelegate(del) = &mut init.kind {
                        if let Some(kl) = locals.get(local.index()).and_then(|d| d.kotlin.as_ref())
                        {
                            changed |= coerce_lazy_delegate(del, &kl.ty, scope, facts);
                        }
                    }
                }
                Stmt::If { then, else_, .. } => {
                    changed |= walk_stmts(then, locals, scope, facts, fuel, depth + 1);
                    changed |= walk_stmts(else_, locals, scope, facts, fuel, depth + 1);
                }
                Stmt::While { body, .. }
                | Stmt::DoWhile { body, .. }
                | Stmt::ForEach { body, .. }
                | Stmt::ForIn { body, .. }
                | Stmt::For { body, .. }
                | Stmt::ComposeKey { body, .. }
                | Stmt::Synchronized { body, .. }
                | Stmt::Nested(body) => {
                    changed |= walk_stmts(body, locals, scope, facts, fuel, depth + 1);
                }
                Stmt::Labeled { stmt, .. } => {
                    changed |= walk_stmts(
                        std::slice::from_mut(stmt.as_mut()),
                        locals,
                        scope,
                        facts,
                        fuel,
                        depth + 1,
                    );
                }
                Stmt::Try {
                    body,
                    catches,
                    finally,
                    ..
                } => {
                    changed |= walk_stmts(body, locals, scope, facts, fuel, depth + 1);
                    for c in catches {
                        changed |= walk_stmts(&mut c.body, locals, scope, facts, fuel, depth + 1);
                    }
                    if let Some(f) = finally {
                        changed |= walk_stmts(f, locals, scope, facts, fuel, depth + 1);
                    }
                }
                Stmt::Switch { cases, .. } => {
                    for c in cases {
                        changed |= walk_stmts(&mut c.body, locals, scope, facts, fuel, depth + 1);
                    }
                }
                _ => {}
            }
        }
        changed
    }
    if fuel.consume(1).is_err() {
        return false;
    }
    let facts = scope.facts();
    let locals = &body.locals;
    walk_stmts(&mut body.stmts, locals, scope, facts, fuel, 0)
}

/// Hoists the receiver and impure sibling arguments of a direct statement-level dereference of a
/// JVM-nullable field (`this.label.toUpperCase(Locale.ROOT)` or `this.$out.element = box(...)`)
/// or of a call on one of `nullable_params`, the method's parameters printed `T?`,
/// into temporaries evaluated in original Dalvik order (`var r = this.label; var a0 = Locale.ROOT;
/// r!!.toUpperCase(a0)`) so Step 6 can attach `!!` right at the dereference with 100% exact V2
/// bytecode equivalence.
fn hoist_nullable_field_derefs(
    body: &mut Body,
    nullable_params: &BTreeSet<LocalId>,
    scope: &Scope<'_>,
    fuel: &mut Fuel,
) -> bool {
    if fuel.consume(1).is_err() {
        return false;
    }
    let has_any = JVM_TYPES.with(|f| f.borrow().fields.values().any(|n| *n == Null::Nullable));
    if !has_any && nullable_params.is_empty() {
        return false;
    }
    let is_nullable_recv = |r: &Expr| match r.kind {
        ExprKind::Field { field, .. } => is_jvm_nullable_field(field),
        ExprKind::Local(l) => nullable_params.contains(&l),
        _ => false,
    };
    let locals = &mut body.locals;
    let mut changed = false;
    let _ = dexrs_idioms::walk::rewrite_stmt_lists(&mut body.stmts, |list| {
        let mut list_changed = false;
        let mut i = 0usize;
        while i < list.len() {
            if fuel.consume(1).is_err() {
                break;
            }
            // Case 1: `this.f.field = impure_val` -> `var r = this.f; var v = impure_val; r.field = v`
            let assign_hit = matches!(
                list.get(i),
                Some(Stmt::Expr(Expr {
                    kind: ExprKind::Assign {
                        target,
                        op: None,
                        value,
                    },
                    ..
                })) if !is_pure_sibling_arg(value)
                    && matches!(
                        &target.kind,
                        ExprKind::Field { obj: Some(r), .. }
                            if matches!(r.kind, ExprKind::Field { field, .. } if is_jvm_nullable_field(field))
                    )
            );
            if assign_hit {
                if let (Some(r_id), Some(v_id)) = (
                    LocalId::from_index(locals.len()),
                    LocalId::from_index(locals.len() + 1),
                ) {
                    if let Some(Stmt::Expr(Expr {
                        kind: ExprKind::Assign { target, value, .. },
                        ..
                    })) = list.get_mut(i)
                    {
                        if let ExprKind::Field { obj: Some(r), .. } = &mut target.kind {
                            let r_ty = r.ty.clone();
                            let v_ty = value.ty.clone();
                            let r_orig = std::mem::replace(
                                &mut **r,
                                Expr::synth(ExprKind::Local(r_id), r_ty.clone()),
                            );
                            let v_orig = std::mem::replace(
                                &mut **value,
                                Expr::synth(ExprKind::Local(v_id), v_ty.clone()),
                            );
                            let mut r_decl = LocalDecl::var(r_ty);
                            r_decl.kotlin = Some(KLocal {
                                ty: KType::nullable(r_decl.ty.clone()),
                                null: KNull::Nullable,
                                explicit_type: false,
                            });
                            locals.push(r_decl);
                            locals.push(LocalDecl::var(v_ty));
                            list.insert(
                                i,
                                Stmt::Declare {
                                    local: v_id,
                                    init: Some(v_orig),
                                },
                            );
                            list.insert(
                                i,
                                Stmt::Declare {
                                    local: r_id,
                                    init: Some(r_orig),
                                },
                            );
                            list_changed = true;
                            changed = true;
                            i += 3;
                            continue;
                        }
                    }
                }
            }

            // Case 2: `var x = this.f.call(impure_args...)` / `return this.f.call(...)` / `this.f.call(...)`
            //         (both `Call` and `KCall`, e.g. `this.$this_unsafeFlow.emit(transform(v))` in
            //         inverted suspend `FlowCollector.emit` bodies).
            let is_const_arg = |a: &Expr| {
                matches!(
                    a.kind,
                    ExprKind::Lit(_)
                        | ExprKind::ClassLit(_)
                        | ExprKind::This
                        | ExprKind::OuterThis(_)
                )
            };
            let is_unhoistable_karg = |a: &Expr| {
                matches!(
                    a.kind,
                    ExprKind::KLambda(_)
                        | ExprKind::Lambda { .. }
                        | ExprKind::Spread(_)
                        | ExprKind::ArrayLit(_)
                )
            };
            let hoist_plan: Option<(usize, usize)> = match list.get(i) {
                Some(
                    Stmt::Declare { init: Some(e), .. } | Stmt::Expr(e) | Stmt::Return(Some(e)),
                ) => match &e.kind {
                    ExprKind::Call {
                        recv: Some(r),
                        args,
                        ..
                    } if is_nullable_recv(r) => args
                        .iter()
                        .rposition(|a| !is_pure_sibling_arg(a))
                        .filter(|&last_impure| {
                            args.get(..=last_impure)
                                .is_some_and(|prefix| !prefix.iter().any(is_unhoistable_karg))
                        })
                        .map(|last_impure| {
                            let arg_slots = args.get(..=last_impure).map_or(0, |prefix| {
                                prefix.iter().filter(|a| !is_const_arg(a)).count()
                            });
                            (last_impure, 1 + arg_slots)
                        }),
                    ExprKind::KCall(kc) if kc.recv.as_ref().is_some_and(is_nullable_recv) => {
                        let km_decl = scope.sigs().kotlin_method(kc.target);
                        let has_ext = km_decl.is_some_and(|d| d.receiver.is_some());
                        let is_instance = super::typing::is_instance_method_of(
                            scope, kc.target, kc.kind, has_ext,
                        );
                        let dispatch_recv_member_ext =
                            is_instance && has_ext && kc.args.iter().any(|a| a.param == 0);
                        let nullable_ext_recv = !dispatch_recv_member_ext
                            && km_decl
                                .and_then(|d| d.receiver.as_ref())
                                .is_some_and(|s| s.nullability == Nullability::Nullable);
                        if nullable_ext_recv {
                            None
                        } else {
                            kc.args
                                .iter()
                                .rposition(|a| !is_pure_sibling_arg(&a.value))
                                .filter(|&last_impure| {
                                    kc.args.get(..=last_impure).is_some_and(|prefix| {
                                        !prefix.iter().any(|a| is_unhoistable_karg(&a.value))
                                    })
                                })
                                .map(|last_impure| {
                                    let arg_slots =
                                        kc.args.get(..=last_impure).map_or(0, |prefix| {
                                            prefix
                                                .iter()
                                                .filter(|a| !is_const_arg(&a.value))
                                                .count()
                                        });
                                    (last_impure, 1 + arg_slots)
                                })
                        }
                    }
                    _ => None,
                },
                _ => None,
            };
            if let Some((last_impure, needed)) = hoist_plan {
                // Pre-check that every temp LocalId we will allocate fits before mutating anything.
                let can_alloc = locals
                    .len()
                    .checked_add(needed)
                    .and_then(LocalId::from_index)
                    .is_some();
                if can_alloc {
                    let mut hoisted: Vec<Stmt> = Vec::with_capacity(needed);
                    if let Some(
                        Stmt::Declare { init: Some(e), .. } | Stmt::Expr(e) | Stmt::Return(Some(e)),
                    ) = list.get_mut(i)
                    {
                        match &mut e.kind {
                            ExprKind::Call {
                                recv: Some(r),
                                args,
                                ..
                            } => {
                                {
                                    // A parameter is never assigned, so it can be read later.
                                    if !matches!(r.kind, ExprKind::Local(_)) {
                                        hoisted.extend(hoist_receiver(r, locals));
                                    }
                                    // Hoist ALL arguments in `0..=last_impure` (except compile-time
                                    // `Lit`/`ClassLit`/`This`/`OuterThis`) in exact left-to-right
                                    // order so earlier local reads never shift past later impure args.
                                    if let Some(prefix) = args.get_mut(..=last_impure) {
                                        for arg in prefix {
                                            if is_const_arg(arg) {
                                                continue;
                                            }
                                            if let Some(a_id) = LocalId::from_index(locals.len()) {
                                                let a_ty = arg.ty.clone();
                                                let a_orig = std::mem::replace(
                                                    arg,
                                                    Expr::synth(
                                                        ExprKind::Local(a_id),
                                                        a_ty.clone(),
                                                    ),
                                                );
                                                locals.push(LocalDecl::var(a_ty));
                                                hoisted.push(Stmt::Declare {
                                                    local: a_id,
                                                    init: Some(a_orig),
                                                });
                                            }
                                        }
                                    }
                                }
                            }
                            ExprKind::KCall(kc) => {
                                if let Some(r) = &mut kc.recv {
                                    if !matches!(r.kind, ExprKind::Local(_)) {
                                        hoisted.extend(hoist_receiver(r, locals));
                                    }
                                    if let Some(prefix) = kc.args.get_mut(..=last_impure) {
                                        for karg in prefix {
                                            if is_const_arg(&karg.value) {
                                                continue;
                                            }
                                            if let Some(a_id) = LocalId::from_index(locals.len()) {
                                                let a_ty = karg.value.ty.clone();
                                                let a_orig = std::mem::replace(
                                                    &mut karg.value,
                                                    Expr::synth(
                                                        ExprKind::Local(a_id),
                                                        a_ty.clone(),
                                                    ),
                                                );
                                                locals.push(LocalDecl::var(a_ty));
                                                hoisted.push(Stmt::Declare {
                                                    local: a_id,
                                                    init: Some(a_orig),
                                                });
                                            }
                                        }
                                    }
                                }
                            }
                            _ => {}
                        }
                    }
                    if !hoisted.is_empty() {
                        let n_ins = hoisted.len();
                        for (off, h) in hoisted.into_iter().enumerate() {
                            list.insert(i + off, h);
                        }
                        list_changed = true;
                        changed = true;
                        i += n_ins + 1;
                        continue;
                    }
                }
            }
            i += 1;
        }
        list_changed
    });
    changed
}

/// Reads receiver `r`, printed `T?`, into a `val` that takes its place.
fn hoist_receiver(r: &mut Expr, locals: &mut Vec<LocalDecl>) -> Option<Stmt> {
    let local = LocalId::from_index(locals.len())?;
    let ty = r.ty.clone();
    let init = std::mem::replace(r, Expr::synth(ExprKind::Local(local), ty.clone()));
    let mut decl = LocalDecl::var(ty);
    decl.kotlin = Some(KLocal {
        ty: KType::nullable(decl.ty.clone()),
        null: KNull::Nullable,
        explicit_type: false,
    });
    locals.push(decl);
    Some(Stmt::Declare {
        local,
        init: Some(init),
    })
}

/// Inserts unchecked casts (`as (P...) -> R`) on RHS of assignments to function-typed Kotlin
/// properties when R8 passes a raw synthetic `FunctionN` instance (`this.callback = Service$0(0)`).
fn coerce_prop_fun_assigns(
    stmts: &mut Vec<Stmt>,
    prop_fun_tys: &BTreeMap<dexrs_ast::PropertyId, KType>,
    scope: &Scope<'_>,
    facts: &UnitFacts<'_>,
    fuel: &mut Fuel,
) -> bool {
    if fuel.consume(1).is_err() {
        return false;
    }
    let mut changed = false;
    let _ = dexrs_idioms::walk::rewrite_exprs(stmts, |e| {
        if fuel.consume(1).is_err() {
            return false;
        }
        let ExprKind::Assign {
            target,
            op: None,
            value,
        } = &mut e.kind
        else {
            return false;
        };
        let ExprKind::PropertyRead {
            prop: PropRef::Kotlin(pid),
            ..
        } = &target.kind
        else {
            return false;
        };
        let Some(target_kty) = prop_fun_tys.get(pid) else {
            return false;
        };
        if maybe_cast_raw_synth_fun(value, target_kty, scope, facts) {
            changed = true;
            true
        } else {
            false
        }
    });
    changed
}

/// Inlines immutable local copies of captured `FunctionN` locals (`var f2 = f; ... f2.invoke(...)`
/// -> `... f.invoke(...)`), avoiding Kotlin `USAGE_IS_NOT_INLINABLE` when R8 copies a
/// `crossinline` parameter into a local inside an anonymous `FunctionN` object.
fn inline_captured_fun_copies(body: &mut Body, scope: &Scope<'_>, fuel: &mut Fuel) -> bool {
    if fuel.consume(1).is_err() {
        return false;
    }
    let s = scope.program().symbols();
    let is_captured_fun = |l: LocalId| -> bool {
        body.locals.get(l.index()).is_some_and(|d| {
            matches!(d.role, LocalRole::Captured(_))
                && d.ty.class_id().is_some_and(|tid| {
                    let desc = s.type_desc(tid);
                    desc.starts_with("Lkotlin/jvm/functions/Function") && desc.ends_with(';')
                })
        })
    };
    if !(0..body.locals.len()).any(|i| LocalId::from_index(i).is_some_and(is_captured_fun)) {
        return false;
    }

    // Track locals written via `Assign` / `++` / `--`, declared more than once, or read more
    // than once (inlining a multi-read copy of a captured field would duplicate `iget` instructions).
    let mut written: BTreeSet<LocalId> = BTreeSet::new();
    let mut decl_counts = vec![0usize; body.locals.len()];
    let mut read_counts = vec![0usize; body.locals.len()];
    let w1 = dexrs_idioms::walk::for_each_stmt(&body.stmts, &mut |st| {
        if let Stmt::Declare { local, .. } = st {
            if let Some(c) = decl_counts.get_mut(local.index()) {
                *c = c.saturating_add(1);
            }
        }
    });
    let w2 = dexrs_idioms::walk::for_each_expr(&body.stmts, &mut |e| match &e.kind {
        ExprKind::Local(l) => {
            if let Some(c) = read_counts.get_mut(l.index()) {
                *c = c.saturating_add(1);
            }
        }
        ExprKind::Assign { target, .. } => {
            if let ExprKind::Local(l) = target.kind {
                written.insert(l);
            }
        }
        ExprKind::Unary { op, e: x } if op.is_increment() => {
            if let ExprKind::Local(l) = x.kind {
                written.insert(l);
            }
        }
        _ => {}
    });
    if w1.truncated || w2.truncated {
        return false;
    }

    let mut changed = false;
    let _ = dexrs_idioms::walk::rewrite_stmt_lists(&mut body.stmts, |list| {
        let mut list_changed = false;
        let mut i = 0usize;
        while i < list.len() {
            if fuel.consume(1).is_err() {
                break;
            }
            let copy_pair = match list.get(i) {
                Some(Stmt::Declare {
                    local: dst,
                    init:
                        Some(Expr {
                            kind: ExprKind::Local(src),
                            ..
                        }),
                }) if *dst != *src
                    && is_captured_fun(*src)
                    && body
                        .locals
                        .get(dst.index())
                        .is_some_and(|d| matches!(d.role, LocalRole::Var))
                    && decl_counts.get(dst.index()).copied() == Some(1)
                    && read_counts.get(dst.index()).copied().unwrap_or(usize::MAX) <= 1
                    && !written.contains(dst)
                    && !written.contains(src) =>
                {
                    Some((*dst, *src))
                }
                _ => None,
            };
            let Some((dst, src)) = copy_pair else {
                i += 1;
                continue;
            };
            // Verify `dst` is not read before statement `i`.
            let read_before = list.get(..i).is_some_and(|prefix| {
                let mut seen = false;
                let w = dexrs_idioms::walk::for_each_expr(prefix, &mut |e| {
                    if matches!(e.kind, ExprKind::Local(l) if l == dst) {
                        seen = true;
                    }
                });
                seen || w.truncated
            });
            if read_before {
                i += 1;
                continue;
            }
            let mut tail = list.split_off(i + 1);
            let orig = tail.clone();
            let r = dexrs_idioms::walk::rewrite_exprs(&mut tail, |e| {
                if let ExprKind::Local(l) = &mut e.kind {
                    if *l == dst {
                        *l = src;
                        return true;
                    }
                }
                false
            });
            if r.walked.truncated {
                list.extend(orig);
                i += 1;
                continue;
            }
            list.pop();
            list.extend(tail);
            list_changed = true;
            changed = true;
        }
        list_changed
    });
    changed
}

/// Attaches `outer = Some(This)` (or `OuterThis(outer_ty)` inside a receiver-`KLambda`) on
/// unqualified `ExprKind::New` constructing a direct Kotlin `inner class` of `scope.class()`
/// inside an instance method (`Outer.Inner(1)` -> `this.Inner(1)`), avoiding Kotlin
/// `INNER_CLASS_CONSTRUCTOR_NO_RECEIVER`.
fn attach_inner_ctor_this_receiver(body: &mut Body, scope: &Scope<'_>, fuel: &mut Fuel) -> bool {
    fn walk_stmts(
        stmts: &mut [Stmt],
        in_receiver_lambda: bool,
        depth: usize,
        rewrite: &mut impl FnMut(&mut Expr, bool) -> bool,
        fuel: &mut Fuel,
        changed: &mut bool,
    ) {
        if depth > LEG_DEPTH {
            return;
        }
        for st in stmts {
            if fuel.consume(1).is_err() {
                return;
            }
            if matches!(st, Stmt::CtorCall { .. }) {
                continue;
            }
            dexrs_idioms::walk::stmt_parts_mut(st, &mut |part| match part {
                dexrs_idioms::walk::PartMut::Expr(e) => {
                    walk_expr(e, in_receiver_lambda, depth + 1, rewrite, fuel, changed);
                }
                dexrs_idioms::walk::PartMut::Stmts(sub) => {
                    walk_stmts(sub, in_receiver_lambda, depth + 1, rewrite, fuel, changed);
                }
                dexrs_idioms::walk::PartMut::Stmt(sub) => {
                    walk_stmts(
                        std::slice::from_mut(sub),
                        in_receiver_lambda,
                        depth + 1,
                        rewrite,
                        fuel,
                        changed,
                    );
                }
            });
        }
    }

    fn walk_expr(
        e: &mut Expr,
        in_receiver_lambda: bool,
        depth: usize,
        rewrite: &mut impl FnMut(&mut Expr, bool) -> bool,
        fuel: &mut Fuel,
        changed: &mut bool,
    ) {
        if depth > LEG_DEPTH || fuel.consume(1).is_err() {
            return;
        }
        let next_in_recv =
            in_receiver_lambda || matches!(&e.kind, ExprKind::KLambda(kl) if kl.receiver.is_some());
        dexrs_idioms::walk::expr_parts_mut(e, &mut |part| match part {
            dexrs_idioms::walk::PartMut::Expr(sub) => {
                walk_expr(sub, next_in_recv, depth + 1, rewrite, fuel, changed);
            }
            dexrs_idioms::walk::PartMut::Stmts(sub) => {
                walk_stmts(sub, next_in_recv, depth + 1, rewrite, fuel, changed);
            }
            dexrs_idioms::walk::PartMut::Stmt(sub) => {
                walk_stmts(
                    std::slice::from_mut(sub),
                    next_in_recv,
                    depth + 1,
                    rewrite,
                    fuel,
                    changed,
                );
            }
        });
        if rewrite(e, in_receiver_lambda) {
            *changed = true;
        }
    }

    if fuel.consume(1).is_err() {
        return false;
    }
    let Some(planned) = scope
        .facts()
        .plan
        .kotlin()
        .and_then(|k| k.as_any().downcast_ref::<crate::plan::KotlinPlanned>())
    else {
        return false;
    };
    let program = scope.program();
    let s = program.symbols();
    let outer_ty = scope.class();
    let Some(outer_stem) = s.type_desc(outer_ty).strip_suffix(';') else {
        return false;
    };
    let outer_prefix = format!("{outer_stem}$");

    let mut changed = false;
    let mut rewrite = |e: &mut Expr, in_receiver_lambda: bool| -> bool {
        let ExprKind::New {
            outer,
            ty: JType::Class { ty: cls_ty, .. },
            ctor: Some(ctor_m),
            args,
            body: None,
        } = &mut e.kind
        else {
            return false;
        };
        if outer.is_some() {
            return false;
        }
        let cls_desc = s.type_desc(*cls_ty);
        let Some(rest) = cls_desc.strip_prefix(&outer_prefix) else {
            return false;
        };
        if rest.contains('$') {
            return false;
        }
        let proto_ok = s
            .get_method(*ctor_m)
            .and_then(|msym| s.get_proto(msym.proto))
            .is_some_and(|p| {
                p.params.len() == args.len() + 1 && p.params.first() == Some(&outer_ty)
            });
        if !proto_ok {
            return false;
        }
        let is_inner = program
            .class(*cls_ty)
            .and_then(|c| planned.program.metadata(c.id))
            .is_some_and(|m| {
                matches!(
                    &m.metadata,
                    crate::metadata::KotlinMetadata::Class(kc) if kc.flags.is_inner()
                )
            });
        if !is_inner {
            return false;
        }
        let recv_kind = if in_receiver_lambda {
            ExprKind::OuterThis(outer_ty)
        } else {
            ExprKind::This
        };
        *outer = Some(Box::new(Expr::synth(recv_kind, JType::class(outer_ty))));
        true
    };
    walk_stmts(&mut body.stmts, false, 0, &mut rewrite, fuel, &mut changed);
    changed
}

/// Folds single-use local arrays initialized element-by-element right before a `vararg` call
/// (`var arr = arrayOfNulls<Number>(2); var n = 1; arr[0] = n; arr[1] = 2.0; mutableListOf(arr)`
/// -> `var n = 1; mutableListOf(arrayOf(n, 2.0))`), preserving exact evaluation order by hoisting
/// any non-pure element into a local at its original statement position.
fn fold_local_vararg_arrays(body: &mut Body, scope: &Scope<'_>, fuel: &mut Fuel) -> bool {
    const MAX_ARRAY_LEN: usize = 16;
    const MAX_WINDOW: usize = 16;

    if fuel.consume(1).is_err() {
        return false;
    }
    let Some(planned) = scope
        .facts()
        .plan
        .kotlin()
        .and_then(|k| k.as_any().downcast_ref::<crate::plan::KotlinPlanned>())
    else {
        return false;
    };
    let program = scope.program();
    let symbols = program.symbols();

    let is_vararg_call_method = |mid: MethodId| -> Option<bool> {
        let msym = symbols.get_method(mid)?;
        let mname = symbols.get_string(msym.name)?;
        let owner_desc = symbols.type_desc(msym.class);
        let is_known_stdlib_pkg = owner_desc.starts_with("Lkotlin/collections/")
            || owner_desc.starts_with("Lkotlin/sequences/");
        let is_known_stdlib = is_known_stdlib_pkg
            && matches!(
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
        let kp = &planned.program;
        let kf = kp
            .decl_of_method(mid)
            .and_then(|d| kp.index().function(d))
            .or_else(|| {
                kp.library()
                    .method(mid)
                    .and_then(|d| kp.library().function(d))
            });
        if let Some(f) = kf {
            if f.value_parameters
                .last()
                .is_some_and(|vp| vp.vararg_element_type.is_some())
            {
                return Some(is_known_stdlib);
            }
            return None;
        }
        if is_known_stdlib
            && symbols.get_proto(msym.proto).is_some_and(
                |p| matches!(&*p.params, [only] if symbols.type_desc(*only).starts_with('[')),
            )
        {
            return Some(true);
        }
        None
    };

    // Count total expression references to every local across the entire body (excluding the
    // declaration LHS itself).
    let mut use_counts = vec![0usize; body.locals.len()];
    let walked = dexrs_idioms::walk::for_each_expr(&body.stmts, &mut |e| {
        if let ExprKind::Local(loc) = e.kind {
            if let Some(c) = use_counts.get_mut(loc.index()) {
                *c = c.saturating_add(1);
            }
        }
    });
    if walked.truncated {
        return false;
    }

    let mut changed = false;
    let locals = &mut body.locals;
    let _ = dexrs_idioms::walk::rewrite_stmt_lists(&mut body.stmts, |list| {
        let mut list_changed = false;
        let mut idx = 0usize;
        while idx + 1 < list.len() {
            if fuel.consume(1).is_err() {
                break;
            }
            // Match `var arr = new T[N]` or `var arr = arrayOf(e0, ..., e_{N-1})`.
            let decl_info: Option<(LocalId, JType, Vec<Option<Expr>>)> = match list.get(idx) {
                Some(Stmt::Declare {
                    local: arr,
                    init: Some(init),
                }) if matches!(init.ty, JType::Array(_)) => match &init.kind {
                    ExprKind::NewArray {
                        dims,
                        init: None,
                        ty,
                    } if dims.len() == 1 => {
                        if let Some(ExprKind::Lit(Literal::Int(len_i32))) =
                            dims.first().map(|d| &d.kind)
                        {
                            usize::try_from(*len_i32)
                                .ok()
                                .filter(|&len| (1..=MAX_ARRAY_LEN).contains(&len))
                                .map(|len| (*arr, ty.clone(), vec![None; len]))
                        } else {
                            None
                        }
                    }
                    ExprKind::ArrayLit(elems)
                    | ExprKind::NewArray {
                        init: Some(elems), ..
                    } if (1..=MAX_ARRAY_LEN).contains(&elems.len()) => Some((
                        *arr,
                        init.ty.clone(),
                        elems.iter().cloned().map(Some).collect(),
                    )),
                    _ => None,
                },
                _ => None,
            };
            let Some((arr, arr_ty, mut slots)) = decl_info else {
                idx += 1;
                continue;
            };
            let slot_count = slots.len();
            let total_uses = use_counts.get(arr.index()).copied().unwrap_or(usize::MAX);
            if total_uses == 0 || total_uses == usize::MAX {
                idx += 1;
                continue;
            }

            // Track which statement index produced each slot (None = initial decl `idx`, Some(j) = store `j`).
            let mut slot_origin: Vec<Option<usize>> = vec![None; slot_count];
            let mut store_indices: Vec<(usize, usize)> = Vec::new(); // (stmt_idx, elem_idx)
            let mut use_idx: Option<(usize, bool, bool)> = None; // (stmt_idx, is_known_stdlib, impure_before)
            let mut aborted = false;

            let end = (idx + 1 + MAX_WINDOW).min(list.len());
            for j in (idx + 1)..end {
                let Some(st) = list.get(j) else {
                    aborted = true;
                    break;
                };
                // Check for `arr[k] = val`.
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
                    if let ExprKind::ArrayIndex {
                        arr: arr_e,
                        idx: idx_e,
                    } = &target.kind
                    {
                        if matches!(arr_e.kind, ExprKind::Local(loc) if loc == arr) {
                            if let ExprKind::Lit(Literal::Int(k)) = idx_e.kind {
                                if let Ok(ku) = usize::try_from(k) {
                                    if ku < slot_count
                                        && crate::pass::metadata::km_ast::count_local_in_expr(
                                            value, arr,
                                        ) == Some(0)
                                    {
                                        // Only allow overwriting an empty (`None`) or `null` literal slot.
                                        let can_fill = match slots.get(ku) {
                                            Some(None) => true,
                                            Some(Some(prev)) => {
                                                matches!(prev.kind, ExprKind::Lit(Literal::Null))
                                            }
                                            None => false,
                                        };
                                        if can_fill {
                                            if let Some(s_slot) = slots.get_mut(ku) {
                                                *s_slot = Some((**value).clone());
                                            }
                                            if let Some(o_slot) = slot_origin.get_mut(ku) {
                                                *o_slot = Some(j);
                                            }
                                            store_indices.push((j, ku));
                                            continue;
                                        }
                                    }
                                }
                            }
                            aborted = true;
                            break;
                        }
                    }
                }
                // Check if this statement is a straight-line statement containing a vararg call
                // consuming `arr` as its last argument.
                let arr_refs_in_j = {
                    let mut count = 0usize;
                    let wj =
                        dexrs_idioms::walk::for_each_expr(std::slice::from_ref(st), &mut |e| {
                            if matches!(e.kind, ExprKind::Local(loc) if loc == arr) {
                                count += 1;
                            }
                        });
                    if wj.truncated { usize::MAX } else { count }
                };
                if arr_refs_in_j == 1 && store_indices.len() + 1 == total_uses {
                    if let Some((is_stdlib, impure_before)) =
                        stmt_has_eager_vararg_call_using_local(st, arr, &is_vararg_call_method)
                    {
                        use_idx = Some((j, is_stdlib, impure_before));
                        break;
                    }
                    aborted = true;
                    break;
                }
                if arr_refs_in_j > 0 {
                    aborted = true;
                    break;
                }
                // Only allow straight-line non-control-flow statements between `idx` and `use_idx`.
                if !matches!(st, Stmt::Declare { .. } | Stmt::Expr(_) | Stmt::Comment(_)) {
                    aborted = true;
                    break;
                }
            }

            let Some((target_j, is_stdlib, target_has_impure_before)) =
                (!aborted).then_some(use_idx).flatten()
            else {
                idx += 1;
                continue;
            };
            if !(slot_count >= 2 || (slot_count == 1 && is_stdlib)) {
                idx += 1;
                continue;
            }
            if slots.iter().any(Option::is_none) {
                idx += 1;
                continue;
            }

            // Collect locals written per statement across `idx..=target_j` (INCLUDING `store_set`
            // and `target_j`!) so we never delay reading a local across a mutation of that local.
            let mut mutated_by_stmt: BTreeMap<usize, BTreeSet<LocalId>> = BTreeMap::new();
            let store_set: BTreeSet<usize> = store_indices.iter().map(|&(j, _)| j).collect();
            let mut scan_ok = true;
            for j in idx..=target_j {
                let Some(st) = list.get(j) else {
                    scan_ok = false;
                    break;
                };
                let entry = mutated_by_stmt.entry(j).or_default();
                if j > idx {
                    if let Stmt::Declare { local, .. } = st {
                        entry.insert(*local);
                    }
                }
                let wj =
                    dexrs_idioms::walk::for_each_expr(std::slice::from_ref(st), &mut |e| match &e
                        .kind
                    {
                        ExprKind::Assign { target, .. } => {
                            if let ExprKind::Local(loc) = target.kind {
                                entry.insert(loc);
                            }
                        }
                        ExprKind::Unary { op, e: inner } if op.is_increment() => {
                            if let ExprKind::Local(loc) = inner.kind {
                                entry.insert(loc);
                            }
                        }
                        _ => {}
                    });
                if wj.truncated {
                    scan_ok = false;
                    break;
                }
            }
            if !scan_ok {
                idx += 1;
                continue;
            }

            // Determine each element's origin statement, whether stores occurred in ascending
            // `0..N` order, and which elements must be hoisted to preserve exact evaluation order.
            let mut origins: Vec<usize> = Vec::with_capacity(slot_count);
            for elem_i in 0..slot_count {
                origins.push(slot_origin.get(elem_i).copied().flatten().unwrap_or(idx));
            }
            let stores_in_order = origins.is_sorted();

            let mut pure_unmutated: Vec<bool> = Vec::with_capacity(slot_count);
            let mut must_hoist: Vec<bool> = Vec::with_capacity(slot_count);
            for elem_i in 0..slot_count {
                let Some(elem) = slots.get(elem_i).and_then(|o| o.as_ref()) else {
                    scan_ok = false;
                    break;
                };
                let origin_stmt = origins.get(elem_i).copied().unwrap_or(idx);
                let has_intervening =
                    ((origin_stmt + 1)..target_j).any(|pos| !store_set.contains(&pos));
                let local_mutated_later = match elem.kind {
                    ExprKind::Local(loc) => {
                        let start = if origin_stmt == idx {
                            idx
                        } else {
                            origin_stmt + 1
                        };
                        (start..=target_j).any(|pos| {
                            mutated_by_stmt
                                .get(&pos)
                                .is_some_and(|set| set.contains(&loc))
                        })
                    }
                    _ => false,
                };
                let is_pure = is_pure_sibling_arg(elem) && !local_mutated_later;
                pure_unmutated.push(is_pure);
                let hoist = if is_pure {
                    false
                } else {
                    local_mutated_later
                        || has_intervening
                        || target_has_impure_before
                        || !stores_in_order
                };
                must_hoist.push(hoist);
            }
            if !scan_ok {
                idx += 1;
                continue;
            }

            // Monotonicity: if any element evaluated AFTER `elem_i` is hoisted before `target_j`,
            // then any non-pure `elem_i` evaluated earlier must also be hoisted at its origin so
            // it still executes before that later hoisted element.
            let max_hoisted_pos = (0..slot_count)
                .filter(|&i| must_hoist.get(i).copied().unwrap_or(false))
                .map(|i| (origins.get(i).copied().unwrap_or(idx), i))
                .max();
            if let Some(mh) = max_hoisted_pos {
                for i in 0..slot_count {
                    let is_pure = pure_unmutated.get(i).copied().unwrap_or(false);
                    let pos = (origins.get(i).copied().unwrap_or(idx), i);
                    if !is_pure && pos < mh {
                        if let Some(slot) = must_hoist.get_mut(i) {
                            *slot = true;
                        }
                    }
                }
            }

            // Pre-check that every temp LocalId fits before mutating `locals`.
            let hoist_count = must_hoist.iter().filter(|&&h| h).count();
            if locals
                .len()
                .checked_add(hoist_count)
                .and_then(LocalId::from_index)
                .is_none()
            {
                idx += 1;
                continue;
            }

            // Build hoisted temps for every element in `must_hoist`, keeping each temp at the
            // exact statement where the element was evaluated.
            let orig_locals_len = locals.len();
            let mut replacements_at: BTreeMap<usize, Vec<Stmt>> = BTreeMap::new();
            let mut final_elems: Vec<Expr> = Vec::with_capacity(slot_count);
            let mut hoist_ok = true;
            for elem_i in 0..slot_count {
                let Some(elem) = slots.get(elem_i).and_then(|o| o.as_ref()).cloned() else {
                    hoist_ok = false;
                    break;
                };
                if must_hoist.get(elem_i).copied().unwrap_or(false) {
                    let Some(tmp_id) = LocalId::from_index(locals.len()) else {
                        hoist_ok = false;
                        break;
                    };
                    let origin_stmt = origins.get(elem_i).copied().unwrap_or(idx);
                    let tmp_ty = elem.ty.clone();
                    locals.push(LocalDecl::var(tmp_ty.clone()));
                    replacements_at
                        .entry(origin_stmt)
                        .or_default()
                        .push(Stmt::Declare {
                            local: tmp_id,
                            init: Some(elem),
                        });
                    final_elems.push(Expr::synth(ExprKind::Local(tmp_id), tmp_ty));
                } else {
                    final_elems.push(elem);
                }
            }
            if !hoist_ok {
                locals.truncate(orig_locals_len);
                idx += 1;
                continue;
            }

            let arr_lit = Expr::synth(ExprKind::ArrayLit(final_elems), arr_ty);
            let mut arr_lit_slot = Some(arr_lit);
            let replaced = list.get_mut(target_j).is_some_and(|st| {
                replace_eager_vararg_local_arg(st, arr, &mut arr_lit_slot, &is_vararg_call_method)
            });
            if !replaced {
                locals.truncate(orig_locals_len);
                idx += 1;
                continue;
            }

            // Rebuild statements `idx..=target_j` in order: replace `idx` and each store statement
            // with its hoisted temps (if any), dropping the dead array decl and stores!
            let mut new_list = Vec::with_capacity(list.len());
            for (pos, st) in std::mem::take(list).into_iter().enumerate() {
                if pos == idx || store_set.contains(&pos) {
                    if let Some(hoisted) = replacements_at.remove(&pos) {
                        new_list.extend(hoisted);
                    }
                } else {
                    new_list.push(st);
                }
            }
            *list = new_list;
            list_changed = true;
            changed = true;
            // Re-check from `idx` since indices shifted.
        }
        list_changed
    });
    changed
}

fn stmt_has_eager_vararg_call_using_local(
    st: &Stmt,
    target: LocalId,
    is_vararg: &dyn Fn(MethodId) -> Option<bool>,
) -> Option<(bool, bool)> {
    let (Stmt::Expr(e) | Stmt::Return(Some(e)) | Stmt::Declare { init: Some(e), .. }) = st else {
        return None;
    };
    expr_has_eager_vararg_call_using_local(e, target, is_vararg, 0)
}

fn expr_has_eager_vararg_call_using_local(
    e: &Expr,
    target: LocalId,
    is_vararg: &dyn Fn(MethodId) -> Option<bool>,
    depth: usize,
) -> Option<(bool, bool)> {
    if depth > LEG_DEPTH {
        return None;
    }
    if let ExprKind::Call {
        recv: None,
        target: InvokeTarget::Method(m),
        kind: InvokeKind::Static,
        args,
        ..
    } = &e.kind
    {
        if args
            .last()
            .is_some_and(|last| matches!(last.kind, ExprKind::Local(l) if l == target))
        {
            if let Some(is_stdlib) = is_vararg(*m) {
                let impure_before = args
                    .get(..args.len().saturating_sub(1))
                    .is_some_and(|prefix| prefix.iter().any(|a| !is_pure_sibling_arg(a)));
                return Some((is_stdlib, impure_before));
            }
        }
    }
    match &e.kind {
        ExprKind::Call { recv, args, .. }
        | ExprKind::SynthCall { recv, args, .. }
        | ExprKind::ExternCall { recv, args, .. } => {
            if let Some(r) = recv {
                if let Some(res) =
                    expr_has_eager_vararg_call_using_local(r, target, is_vararg, depth + 1)
                {
                    return Some(res);
                }
            }
            let recv_impure = recv.as_deref().is_some_and(|r| !is_pure_sibling_arg(r));
            let mut prefix_impure = recv_impure;
            for a in args {
                if let Some((is_stdlib, inner_impure)) =
                    expr_has_eager_vararg_call_using_local(a, target, is_vararg, depth + 1)
                {
                    return Some((is_stdlib, prefix_impure || inner_impure));
                }
                if !is_pure_sibling_arg(a) {
                    prefix_impure = true;
                }
            }
            None
        }
        ExprKind::New {
            outer,
            args,
            body: None,
            ..
        } => {
            if let Some(o) = outer {
                if let Some(res) =
                    expr_has_eager_vararg_call_using_local(o, target, is_vararg, depth + 1)
                {
                    return Some(res);
                }
            }
            let mut prefix_impure = outer.as_deref().is_some_and(|o| !is_pure_sibling_arg(o));
            for a in args {
                if let Some((is_stdlib, inner_impure)) =
                    expr_has_eager_vararg_call_using_local(a, target, is_vararg, depth + 1)
                {
                    return Some((is_stdlib, prefix_impure || inner_impure));
                }
                if !is_pure_sibling_arg(a) {
                    prefix_impure = true;
                }
            }
            None
        }
        ExprKind::KCall(kc) => {
            if let Some(r) = &kc.recv {
                if let Some(res) =
                    expr_has_eager_vararg_call_using_local(r, target, is_vararg, depth + 1)
                {
                    return Some(res);
                }
            }
            let mut prefix_impure = kc.recv.as_ref().is_some_and(|r| !is_pure_sibling_arg(r));
            for a in &kc.args {
                if let Some((is_stdlib, inner_impure)) =
                    expr_has_eager_vararg_call_using_local(&a.value, target, is_vararg, depth + 1)
                {
                    return Some((is_stdlib, prefix_impure || inner_impure));
                }
                if !is_pure_sibling_arg(&a.value) {
                    prefix_impure = true;
                }
            }
            None
        }
        ExprKind::KNew(n) => {
            if let Some(o) = &n.outer {
                if let Some(res) =
                    expr_has_eager_vararg_call_using_local(o, target, is_vararg, depth + 1)
                {
                    return Some(res);
                }
            }
            let mut prefix_impure = n.outer.as_ref().is_some_and(|o| !is_pure_sibling_arg(o));
            for a in &n.args {
                if let Some((is_stdlib, inner_impure)) =
                    expr_has_eager_vararg_call_using_local(&a.value, target, is_vararg, depth + 1)
                {
                    return Some((is_stdlib, prefix_impure || inner_impure));
                }
                if !is_pure_sibling_arg(&a.value) {
                    prefix_impure = true;
                }
            }
            None
        }
        ExprKind::Cast { e: x, .. } | ExprKind::NotNullCast { e: x, .. } | ExprKind::NotNull(x) => {
            expr_has_eager_vararg_call_using_local(x, target, is_vararg, depth + 1)
        }
        ExprKind::Assign {
            target: lhs,
            value,
            op: None,
        } => {
            let lhs_impure = match &lhs.kind {
                ExprKind::Local(_) => false,
                ExprKind::Field { obj, .. } => {
                    obj.as_deref().is_some_and(|o| !is_pure_sibling_arg(o))
                }
                _ => true,
            };
            expr_has_eager_vararg_call_using_local(value, target, is_vararg, depth + 1)
                .map(|(is_stdlib, inner_impure)| (is_stdlib, lhs_impure || inner_impure))
        }
        _ => None,
    }
}

fn replace_eager_vararg_local_arg(
    st: &mut Stmt,
    target: LocalId,
    slot: &mut Option<Expr>,
    is_vararg: &dyn Fn(MethodId) -> Option<bool>,
) -> bool {
    let (Stmt::Expr(e) | Stmt::Return(Some(e)) | Stmt::Declare { init: Some(e), .. }) = st else {
        return false;
    };
    replace_eager_vararg_local_arg_expr(e, target, slot, is_vararg, 0)
}

fn replace_eager_vararg_local_arg_expr(
    e: &mut Expr,
    target: LocalId,
    slot: &mut Option<Expr>,
    is_vararg: &dyn Fn(MethodId) -> Option<bool>,
    depth: usize,
) -> bool {
    if depth > LEG_DEPTH || slot.is_none() {
        return false;
    }
    if let ExprKind::Call {
        recv: None,
        target: InvokeTarget::Method(m),
        kind: InvokeKind::Static,
        args,
        ..
    } = &mut e.kind
    {
        if args
            .last()
            .is_some_and(|last| matches!(last.kind, ExprKind::Local(l) if l == target))
            && is_vararg(*m).is_some()
        {
            if let (Some(last), Some(repl)) = (args.last_mut(), slot.take()) {
                let prov = last.prov;
                *last = repl;
                if last.prov.is_none() {
                    last.prov = prov;
                }
                return true;
            }
        }
    }
    eager_children_mut(e, &mut |c| {
        replace_eager_vararg_local_arg_expr(c, target, slot, is_vararg, depth + 1)
    })
}

/// Refines `private static` / synthetic JVM-only R8-outlined lambda helpers in `class` whose
/// JVM-defaulted Kotlin signatures (`MutableList<*>?`, `FunctionN<*, *>?`) conflict with their
/// Kotlin bodies or callers while keeping 100% identical JVM descriptors and null-check behavior:
/// 1. Helpers whose `m.ret` is raw `java.util.List`/`Set`/`Map` and whose returns are read-only
///    Kotlin collections (`listOf`/`setOf`/`mapOf`) get read-only `List<*>?`/`Set<*>?`/`Map<*, *>?`.
/// 2. Private helpers whose `m.ret` is raw `FunctionN` and whose returns are `KLambda`s of a
///    consistent concrete function type `(P...) -> R` get that non-null Kotlin function return type.
/// 3. Private helpers with raw `FunctionN` parameters called consistently with a concrete Kotlin
///    function type `(P...) -> R` in `class` get `((P...) -> R)?` parameter types.
fn refine_private_r8_helpers(
    class: &mut ClassAst,
    facts: &UnitFacts<'_>,
    known: &Known,
    fuel: &mut Fuel,
) -> bool {
    #[derive(Clone, PartialEq, Eq)]
    enum ParamArgEv {
        Concrete(JType),
        Conflict,
    }
    if fuel.consume(1).is_err() {
        return false;
    }
    let program = facts.program;
    let s = program.symbols();
    let aliases = facts.plan.aliases();
    let mut changed = false;

    // --- 1. Read-only collection returns (`topLazy_delegate$lmb$0`, synthetic forwarder `m38`) ---
    let mut refined_ro_coll: BTreeSet<MethodId> = BTreeSet::new();
    for _pass in 0..2 {
        for member in &mut class.members {
            let MemberAst::Method(m) = member else {
                continue;
            };
            if m.hidden.is_some()
                || m.kotlin.is_some()
                || !m.access.is_static()
                || !(m.access.is_private() || m.access.is_synthetic())
                || m.has_no_body()
                || fuel.consume(1).is_err()
            {
                continue;
            }
            let JType::Class {
                ty: ret_ty, args, ..
            } = &m.ret
            else {
                continue;
            };
            if !args.is_empty() {
                continue;
            }
            let ret_desc = s.type_desc(*ret_ty);
            let Some((star_count, ok_factories)) = (match ret_desc {
                "Ljava/util/List;" => Some((1usize, &["listOf", "emptyList"][..])),
                "Ljava/util/Set;" => Some((1usize, &["setOf", "emptySet"][..])),
                "Ljava/util/Map;" => Some((2usize, &["mapOf", "emptyMap"][..])),
                _ => None,
            }) else {
                continue;
            };
            let mut any_ret = false;
            let mut all_ro = true;
            let w = dexrs_idioms::walk::for_each_stmt(&m.body.stmts, &mut |st| {
                if let Stmt::Return(val) = st {
                    match val {
                        Some(e) => {
                            let ok = match &e.kind {
                                ExprKind::Call {
                                    recv: None,
                                    target: InvokeTarget::Method(cm),
                                    kind: InvokeKind::Static,
                                    ..
                                } => {
                                    refined_ro_coll.contains(cm)
                                        || s.get_method(*cm).is_some_and(|ms| {
                                            s.type_desc(ms.class)
                                                .starts_with("Lkotlin/collections/")
                                                && s.get_string(ms.name)
                                                    .is_some_and(|n| ok_factories.contains(&n))
                                        })
                                }
                                _ => false,
                            };
                            if ok {
                                any_ret = true;
                            } else {
                                all_ro = false;
                            }
                        }
                        None => all_ro = false,
                    }
                }
            });
            if !w.truncated && any_ret && all_ro {
                let ret_kty = KType {
                    ty: m.ret.clone(),
                    args: vec![dexrs_ast::KTypeArg::Star; star_count],
                    nullable: true,
                    flexible: false,
                    mutable: false,
                    fun_type: None,
                };
                m.kotlin = Some(Box::new(synth_static_helper_decl(m, aliases, s, ret_kty)));
                refined_ro_coll.insert(m.id);
                changed = true;
            }
        }
    }

    // --- 2. Private static helpers returning a `KLambda` (`curried$lmb$0`) ---
    for member in &mut class.members {
        let MemberAst::Method(m) = member else {
            continue;
        };
        if m.hidden.is_some()
            || m.kotlin.is_some()
            || !m.access.is_static()
            || !m.access.is_private()
            || m.has_no_body()
            || fuel.consume(1).is_err()
        {
            continue;
        }
        let JType::Class {
            ty: ret_ty, args, ..
        } = &m.ret
        else {
            continue;
        };
        if !args.is_empty() {
            continue;
        }
        let Some(arity) = s
            .type_desc(*ret_ty)
            .strip_prefix("Lkotlin/jvm/functions/Function")
            .and_then(|r| r.strip_suffix(';'))
            .and_then(|r| r.parse::<usize>().ok())
        else {
            continue;
        };
        let mut inferred_ft: Option<dexrs_ast::KFunType> = None;
        let mut ok = true;
        let w = dexrs_idioms::walk::for_each_stmt(&m.body.stmts, &mut |st| {
            if let Stmt::Return(val) = st {
                match val {
                    Some(Expr {
                        kind: ExprKind::KLambda(kl),
                        ..
                    }) if kl.params.len() == arity => {
                        let Some(ft) = infer_klambda_kfun_type(kl, &m.body.locals, known) else {
                            ok = false;
                            return;
                        };
                        match &inferred_ft {
                            None => inferred_ft = Some(ft),
                            Some(prev) if *prev == ft => {}
                            Some(_) => ok = false,
                        }
                    }
                    _ => ok = false,
                }
            }
        });
        if !w.truncated && ok {
            if let Some(ft) = inferred_ft {
                let ret_kty = KType {
                    ty: m.ret.clone(),
                    args: Vec::new(),
                    nullable: false,
                    flexible: false,
                    mutable: false,
                    fun_type: Some(Box::new(ft)),
                };
                m.kotlin = Some(Box::new(synth_static_helper_decl(m, aliases, s, ret_kty)));
                changed = true;
            }
        }
    }

    // --- 2b. Private static helpers returning a non-null `CharSequence` (e.g.
    //         R8 `joinToString` transform lambda `chains$lmb$11` returning a `StringTemplate`).
    //         Only refine when EVERY xref to `m.id` is inside `class` (including folded lambdas
    //         exclusively referenced from `class`), not an unfolded sibling class like `ConcatKt$0`
    //         whose calls wouldn't see the `$lmb$` rename. ---
    let has_complete_xrefs_2b = program.has_xrefs()
        && program
            .xref_stats()
            .is_some_and(|st| st.skipped_definitions == 0);
    let mut visible_callees_in_class: BTreeSet<MethodId> = BTreeSet::new();
    let mut allowed_callers_2b: BTreeSet<MethodId> = BTreeSet::new();
    let mut folded_origins_2b: Vec<(Option<dexrs_model::ClassId>, MethodId)> = Vec::new();
    let mut scan_2b_truncated = false;
    for member in &class.members {
        if let MemberAst::Method(m) = member {
            if m.hidden.is_none() {
                allowed_callers_2b.insert(m.id);
                let w = dexrs_idioms::walk::for_each_expr(&m.body.stmts, &mut |e| match &e.kind {
                    ExprKind::Call {
                        target: InvokeTarget::Method(cm),
                        ..
                    } => {
                        visible_callees_in_class.insert(*cm);
                    }
                    ExprKind::KLambda(kl) => match kl.origin {
                        dexrs_ast::LambdaOrigin::D8Class {
                            class: lcid,
                            forwarder: Some(fwd),
                        } => {
                            folded_origins_2b.push((Some(lcid), fwd));
                        }
                        dexrs_ast::LambdaOrigin::D8Class {
                            class: lcid,
                            forwarder: None,
                        }
                        | dexrs_ast::LambdaOrigin::KotlinClass(lcid)
                        | dexrs_ast::LambdaOrigin::SuspendClass(lcid) => {
                            if let Some(cdef) = program.get_class_by_id(lcid) {
                                for md in &cdef.methods {
                                    if s.get_string(s.method(md.id).name) == Some("invoke") {
                                        folded_origins_2b.push((Some(lcid), md.id));
                                    }
                                }
                            }
                        }
                        dexrs_ast::LambdaOrigin::R8Group {
                            class: lcid,
                            forwarder,
                            ..
                        } => {
                            folded_origins_2b.push((Some(lcid), forwarder));
                        }
                        dexrs_ast::LambdaOrigin::Impl(origin_m) => {
                            folded_origins_2b.push((None, origin_m));
                        }
                        _ => {}
                    },
                    _ => {}
                });
                if w.truncated {
                    scan_2b_truncated = true;
                }
            }
        }
    }
    if has_complete_xrefs_2b && !scan_2b_truncated {
        for (lcid_opt, origin_m) in folded_origins_2b {
            if let Some(lcid) = lcid_opt {
                if let Some(cdef) = program.get_class_by_id(lcid) {
                    let all_in_class = program.xrefs_to_type(cdef.ty).iter().all(|site| {
                        s.method(site.method).class == cdef.ty
                            || allowed_callers_2b.contains(&site.method)
                    });
                    if all_in_class {
                        allowed_callers_2b.insert(origin_m);
                        for md in &cdef.methods {
                            allowed_callers_2b.insert(md.id);
                        }
                    }
                }
            } else if program
                .xrefs_to_method(origin_m)
                .iter()
                .all(|site| allowed_callers_2b.contains(&site.method))
            {
                allowed_callers_2b.insert(origin_m);
            }
        }
    }
    if has_complete_xrefs_2b && !scan_2b_truncated {
        for member in &mut class.members {
            let MemberAst::Method(m) = member else {
                continue;
            };
            if m.hidden.is_some()
                || m.kotlin.is_some()
                || !m.access.is_static()
                || !m.access.is_private()
                || m.has_no_body()
                || !visible_callees_in_class.contains(&m.id)
                || !program.handle_refs_to_method(m.id).is_empty()
                || program.xrefs_to_method(m.id).iter().any(|site| {
                    s.method(site.method).class != class.ty
                        && !allowed_callers_2b.contains(&site.method)
                })
                || fuel.consume(1).is_err()
            {
                continue;
            }
            let JType::Class {
                ty: ret_ty, args, ..
            } = &m.ret
            else {
                continue;
            };
            if !args.is_empty() || s.type_desc(*ret_ty) != "Ljava/lang/CharSequence;" {
                continue;
            }
            let mut any_ret = false;
            let mut all_non_null = true;
            let w = dexrs_idioms::walk::for_each_stmt(&m.body.stmts, &mut |st| {
                if let Stmt::Return(val) = st {
                    match val {
                        Some(e) => {
                            let non_null = matches!(
                                e.kind,
                                ExprKind::StringTemplate(_)
                                    | ExprKind::Lit(Literal::Str(_))
                                    | ExprKind::New { .. }
                                    | ExprKind::KNew(_)
                            );
                            if non_null {
                                any_ret = true;
                            } else {
                                all_non_null = false;
                            }
                        }
                        None => all_non_null = false,
                    }
                }
            });
            if !w.truncated && any_ret && all_non_null {
                let ret_kty = KType::not_null(m.ret.clone());
                m.kotlin = Some(Box::new(synth_static_helper_decl(m, aliases, s, ret_kty)));
                changed = true;
            }
        }
    }

    // Rewrite calls inside `class` to any private static helper whose synthesised `m.kotlin.name`
    // replaced `$lambda$` with `$lmb$` (`env.rs` only records `kotlin_method_rename` when
    // `m.kotlin.is_none()`, so setting `m.kotlin` otherwise leaves call sites printing `$lambda$`).
    let mut lmb_renames: BTreeMap<MethodId, Box<str>> = BTreeMap::new();
    for member in &class.members {
        if let MemberAst::Method(m) = member {
            if m.hidden.is_none() && m.access.is_static() && m.access.is_private() {
                if let Some(kf) = m.kotlin.as_deref() {
                    let raw = aliases.method_name(s, m.id);
                    if raw.contains("$lambda$") && kf.name.as_ref() != raw {
                        lmb_renames.insert(m.id, kf.name.clone());
                    }
                }
            }
        }
    }
    if !lmb_renames.is_empty() {
        let cls_ty = class.ty;
        let mut rewrite_lmb_expr = |e: &mut Expr| {
            let hit = match &e.kind {
                ExprKind::Call {
                    recv: None,
                    target: InvokeTarget::Method(mid),
                    kind: InvokeKind::Static,
                    ..
                } => lmb_renames.get(mid).cloned(),
                _ => None,
            };
            if let Some(new_name) = hit {
                if let ExprKind::Call { args, .. } = &mut e.kind {
                    let taken = std::mem::take(args);
                    e.kind = ExprKind::SynthCall {
                        class: cls_ty,
                        recv: None,
                        name: new_name,
                        type_args: Vec::new(),
                        args: taken,
                    };
                    changed = true;
                }
            }
        };
        for member in &mut class.members {
            match member {
                MemberAst::Method(m) if m.hidden.is_none() => {
                    let _ = dexrs_idioms::walk::rewrite_exprs(&mut m.body.stmts, |e| {
                        rewrite_lmb_expr(e);
                        false
                    });
                }
                MemberAst::Field(f) if f.hidden.is_none() => {
                    if let Some(init) = &mut f.init {
                        let _ = dexrs_idioms::walk::rewrite_expr_tree(init, |e| {
                            rewrite_lmb_expr(e);
                            false
                        });
                    }
                }
                _ => {}
            }
        }
        if let Some(kcls) = class.kotlin.as_deref_mut() {
            for prop in &mut kcls.properties {
                if let Some(init) = &mut prop.init {
                    let _ = dexrs_idioms::walk::rewrite_expr_tree(init, |e| {
                        rewrite_lmb_expr(e);
                        false
                    });
                }
                if let Some(del) = &mut prop.delegate {
                    let _ = dexrs_idioms::walk::rewrite_expr_tree(del, |e| {
                        rewrite_lmb_expr(e);
                        false
                    });
                }
                if let Some(gb) = &mut prop.get_body {
                    let _ = dexrs_idioms::walk::rewrite_exprs(&mut gb.stmts, |e| {
                        rewrite_lmb_expr(e);
                        false
                    });
                }
                if let Some(sb) = &mut prop.set_body {
                    let _ = dexrs_idioms::walk::rewrite_exprs(&mut sb.stmts, |e| {
                        rewrite_lmb_expr(e);
                        false
                    });
                }
            }
            for item in &mut kcls.init_order {
                if let dexrs_ast::KInit::Block(stmts) = item {
                    let _ = dexrs_idioms::walk::rewrite_exprs(stmts, |e| {
                        rewrite_lmb_expr(e);
                        false
                    });
                }
            }
        }
    }

    // --- 3. Private static helpers with raw `FunctionN` params (`compose$lmb$0`) ---
    // Require complete xrefs so we can verify every call site is within the scanned bodies.
    if !program.has_xrefs()
        || program
            .xref_stats()
            .is_none_or(|st| st.skipped_definitions > 0)
    {
        return changed;
    }

    // Collect candidate `(method_id -> param_indices_with_raw_FunctionN)` whose param local is
    // never reassigned inside the helper body.
    let mut raw_fn_helpers: BTreeMap<MethodId, Vec<(usize, dexrs_model::TypeId)>> = BTreeMap::new();
    for member in &class.members {
        let MemberAst::Method(m) = member else {
            continue;
        };
        if m.hidden.is_some()
            || m.kotlin.is_some()
            || !m.access.is_static()
            || !m.access.is_private()
        {
            continue;
        }
        let mut raw_ps = Vec::new();
        for (pi, jp) in m.params.iter().enumerate() {
            if let Some(d) = m.body.local(jp.local) {
                if let JType::Class { ty, args, .. } = &d.ty {
                    if args.is_empty()
                        && s.type_desc(*ty)
                            .strip_prefix("Lkotlin/jvm/functions/Function")
                            .and_then(|r| r.strip_suffix(';'))
                            .and_then(|r| r.parse::<usize>().ok())
                            .is_some_and(|n| n >= 1)
                    {
                        raw_ps.push((pi, *ty, jp.local));
                    }
                }
            }
        }
        if raw_ps.is_empty() {
            continue;
        }
        let mut reassigned: BTreeSet<LocalId> = BTreeSet::new();
        let w_st = dexrs_idioms::walk::for_each_stmt(&m.body.stmts, &mut |st| {
            if let Stmt::Declare { local, .. } = st {
                reassigned.insert(*local);
            }
        });
        let w_ex = dexrs_idioms::walk::for_each_expr(&m.body.stmts, &mut |e| match &e.kind {
            ExprKind::Assign { target, .. } => {
                if let ExprKind::Local(l) = target.kind {
                    reassigned.insert(l);
                }
            }
            ExprKind::Unary { op, e: inner } if op.is_increment() => {
                if let ExprKind::Local(l) = inner.kind {
                    reassigned.insert(l);
                }
            }
            _ => {}
        });
        if w_st.truncated || w_ex.truncated {
            continue;
        }
        let stable_ps: Vec<(usize, dexrs_model::TypeId)> = raw_ps
            .into_iter()
            .filter(|&(_, _, local)| !reassigned.contains(&local))
            .map(|(pi, ty, _)| (pi, ty))
            .collect();
        if !stable_ps.is_empty() {
            raw_fn_helpers.insert(m.id, stable_ps);
        }
    }
    if raw_fn_helpers.is_empty() {
        return changed;
    }

    // Scan every visible body in `class` (including `class.kotlin` property initializers/bodies,
    // `init_order` blocks, and primary constructor delegation) to infer consistent concrete
    // `JType` for each raw `FunctionN` param.
    let mut evidence: BTreeMap<(MethodId, usize), ParamArgEv> = BTreeMap::new();
    let mut ref_escaped: BTreeSet<MethodId> = BTreeSet::new();
    let mut scanned_methods: BTreeSet<MethodId> = BTreeSet::new();
    let mut folded_lambda_origins: Vec<(Option<dexrs_model::ClassId>, MethodId)> = Vec::new();
    let mut record_expr = |e: &Expr, caller_params: Option<&[dexrs_ast::KParam]>| match &e.kind {
        ExprKind::KLambda(kl) => match kl.origin {
            dexrs_ast::LambdaOrigin::D8Class {
                class: lcid,
                forwarder: Some(fwd),
            } => {
                folded_lambda_origins.push((Some(lcid), fwd));
            }
            dexrs_ast::LambdaOrigin::D8Class {
                class: lcid,
                forwarder: None,
            }
            | dexrs_ast::LambdaOrigin::KotlinClass(lcid)
            | dexrs_ast::LambdaOrigin::SuspendClass(lcid) => {
                if let Some(cdef) = program.get_class_by_id(lcid) {
                    for md in &cdef.methods {
                        if s.get_string(s.method(md.id).name) == Some("invoke") {
                            folded_lambda_origins.push((Some(lcid), md.id));
                        }
                    }
                }
            }
            dexrs_ast::LambdaOrigin::R8Group {
                class: lcid,
                forwarder,
                ..
            } => {
                folded_lambda_origins.push((Some(lcid), forwarder));
            }
            dexrs_ast::LambdaOrigin::Impl(impl_m) => {
                folded_lambda_origins.push((None, impl_m));
            }
            _ => {}
        },
        ExprKind::Call {
            target: InvokeTarget::Method(mid),
            args,
            ..
        } => {
            if let Some(raw_ps) = raw_fn_helpers.get(mid) {
                for &(pi, expected_fn_ty) in raw_ps {
                    let inferred = args.get(pi).and_then(|a| {
                        let ExprKind::Local(l) = dexrs_idioms::walk::strip_casts(a).kind else {
                            return None;
                        };
                        let kty = caller_params
                            .and_then(|ps| ps.iter().find(|kp| kp.local == l).map(|kp| &kp.ty))?;
                        kty.fun_type.as_ref()?;
                        let jt = ktype_to_cast_jtype(s, kty)?;
                        (jt.class_id() == Some(expected_fn_ty)).then_some(jt)
                    });
                    match inferred {
                        Some(jt) => match evidence.get_mut(&(*mid, pi)) {
                            None => {
                                evidence.insert((*mid, pi), ParamArgEv::Concrete(jt));
                            }
                            Some(ParamArgEv::Concrete(prev)) if *prev == jt => {}
                            Some(slot) => *slot = ParamArgEv::Conflict,
                        },
                        None => {
                            evidence.insert((*mid, pi), ParamArgEv::Conflict);
                        }
                    }
                }
            }
        }
        ExprKind::KCall(kc) => {
            if let Some(raw_ps) = raw_fn_helpers.get(&kc.target) {
                for &(pi, _) in raw_ps {
                    evidence.insert((kc.target, pi), ParamArgEv::Conflict);
                }
            }
        }
        ExprKind::MethodRef {
            method: Some(mid), ..
        }
        | ExprKind::CallableRef {
            target: dexrs_ast::RefTarget::Method(mid),
            ..
        } if raw_fn_helpers.contains_key(mid) => {
            ref_escaped.insert(*mid);
        }
        _ => {}
    };

    for member in &class.members {
        match member {
            MemberAst::Method(caller) => {
                if caller.hidden.is_some() {
                    continue;
                }
                scanned_methods.insert(caller.id);
                let caller_params = caller.kotlin.as_deref().map(|kf| kf.params.as_slice());
                let w = dexrs_idioms::walk::for_each_expr(&caller.body.stmts, &mut |e| {
                    record_expr(e, caller_params);
                });
                if w.truncated {
                    return changed;
                }
            }
            MemberAst::Field(f) => {
                if f.hidden.is_some() {
                    continue;
                }
                if let Some(init) = &f.init {
                    let w = dexrs_idioms::walk::for_each_expr_in(init, &mut |e| {
                        record_expr(e, None);
                    });
                    if w.truncated {
                        return changed;
                    }
                }
            }
            _ => {}
        }
    }
    if let Some(kcls) = class.kotlin.as_deref() {
        let primary_params = kcls.primary.as_ref().map(|p| p.params.as_slice());
        if let Some(primary) = &kcls.primary {
            scanned_methods.insert(primary.ctor);
            if let Some(deleg) = &primary.delegation {
                for arg in deleg {
                    let w = dexrs_idioms::walk::for_each_expr_in(arg, &mut |e| {
                        record_expr(e, primary_params);
                    });
                    if w.truncated {
                        return changed;
                    }
                }
            }
        }
        for prop in &kcls.properties {
            if let Some(init) = &prop.init {
                let w = dexrs_idioms::walk::for_each_expr_in(init, &mut |e| {
                    record_expr(e, primary_params);
                });
                if w.truncated {
                    return changed;
                }
            }
            if let Some(del) = &prop.delegate {
                let w = dexrs_idioms::walk::for_each_expr_in(del, &mut |e| {
                    record_expr(e, primary_params);
                });
                if w.truncated {
                    return changed;
                }
            }
            if let Some(gb) = &prop.get_body {
                if let Some(gm) = prop.getter {
                    scanned_methods.insert(gm);
                }
                let w = dexrs_idioms::walk::for_each_expr(&gb.stmts, &mut |e| {
                    record_expr(e, None);
                });
                if w.truncated {
                    return changed;
                }
            }
            if let Some(sb) = &prop.set_body {
                if let Some(sm) = prop.setter {
                    scanned_methods.insert(sm);
                }
                let w = dexrs_idioms::walk::for_each_expr(&sb.stmts, &mut |e| {
                    record_expr(e, None);
                });
                if w.truncated {
                    return changed;
                }
            }
        }
        for item in &kcls.init_order {
            if let dexrs_ast::KInit::Block(stmts) = item {
                let w = dexrs_idioms::walk::for_each_expr(stmts, &mut |e| {
                    record_expr(e, primary_params);
                });
                if w.truncated {
                    return changed;
                }
            }
        }
    }

    // A single-purpose lambda class (`D8Class` / `KotlinClass` / `SuspendClass`) or `Impl` whose
    // body was folded into a scanned `KLambda` is itself accounted for by the scanned bodies iff
    // every external instantiation / call site of that lambda class / `Impl` is also in
    // `scanned_methods`.
    for (lcid_opt, origin_m) in folded_lambda_origins {
        if let Some(lcid) = lcid_opt {
            if let Some(cdef) = program.get_class_by_id(lcid) {
                let all_in_scanned = program.xrefs_to_type(cdef.ty).iter().all(|site| {
                    s.method(site.method).class == cdef.ty || scanned_methods.contains(&site.method)
                });
                if all_in_scanned {
                    scanned_methods.insert(origin_m);
                    for md in &cdef.methods {
                        scanned_methods.insert(md.id);
                    }
                }
            }
        } else {
            let all_in_scanned = program
                .xrefs_to_method(origin_m)
                .iter()
                .all(|site| scanned_methods.contains(&site.method));
            if all_in_scanned {
                scanned_methods.insert(origin_m);
            }
        }
    }

    for member in &mut class.members {
        let MemberAst::Method(m) = member else {
            continue;
        };
        if ref_escaped.contains(&m.id) {
            continue;
        }
        let Some(raw_ps) = raw_fn_helpers.get(&m.id) else {
            continue;
        };
        if !program.handle_refs_to_method(m.id).is_empty()
            || program
                .xrefs_to_method(m.id)
                .iter()
                .any(|site| !scanned_methods.contains(&site.method))
        {
            continue;
        }
        for &(pi, _) in raw_ps {
            if let Some(ParamArgEv::Concrete(jt)) = evidence.get(&(m.id, pi)) {
                if let Some(jp) = m.params.get(pi) {
                    if let Some(d) = m.body.local_mut(jp.local) {
                        if d.ty != *jt {
                            d.ty = jt.clone();
                            changed = true;
                        }
                    }
                }
            }
        }
    }

    changed
}

fn synth_static_helper_decl(
    m: &MethodAst,
    aliases: &dexrs_ast::AliasTable,
    s: &dexrs_model::Symbols,
    ret: KType,
) -> dexrs_ast::KotlinFunDecl {
    let visibility = if m.access.is_private() {
        dexrs_ast::KVisibility::Private
    } else if m.access.is_protected() {
        dexrs_ast::KVisibility::Protected
    } else {
        dexrs_ast::KVisibility::Public
    };
    let mut kparams = Vec::with_capacity(m.params.len());
    for (idx, jp) in m.params.iter().enumerate() {
        let decl = m.body.local(jp.local);
        let jty = decl.map_or(JType::Null, |d| d.ty.clone());
        let pname: Box<str> = decl
            .and_then(|d| d.name_hint.as_ref().and_then(|h| h.text()))
            .filter(|n| !n.is_empty())
            .map_or_else(|| format!("p{}", idx + 1).into(), Into::into);
        // `param_null::infer` may have found the parameter non-null.
        let non_null = decl
            .and_then(|d| d.kotlin.as_ref())
            .is_some_and(|k| k.null == KNull::NotNull);
        let pty = if jty.is_primitive() || non_null {
            KType::not_null(jty)
        } else {
            KType::nullable(jty)
        };
        kparams.push(dexrs_ast::KParam {
            local: jp.local,
            name: pname,
            ty: pty,
            default: None,
            vararg: false,
        });
    }
    let raw_name = aliases.method_name(s, m.id);
    let renamed_lmb = m.access.is_private() && raw_name.contains("$lambda$");
    let name: Box<str> = if renamed_lmb {
        raw_name.replace("$lambda$", "$lmb$").into_boxed_str()
    } else {
        raw_name.into()
    };
    let jvm = if renamed_lmb {
        vec![dexrs_ast::JvmAnnotation::Name(name.clone())]
    } else {
        Vec::new()
    };
    dexrs_ast::KotlinFunDecl {
        name,
        modifiers: dexrs_ast::KModifiers {
            visibility,
            modality: dexrs_ast::Modality::Final,
            flags: dexrs_ast::KFlags::NONE,
            jvm,
        },
        type_params: Vec::new(),
        receiver: None,
        receiver_local: None,
        params: kparams,
        ret,
    }
}

fn infer_klambda_kfun_type(
    kl: &dexrs_ast::KLambda,
    locals: &[LocalDecl],
    known: &Known,
) -> Option<dexrs_ast::KFunType> {
    let mut params = Vec::with_capacity(kl.params.len());
    for p in &kl.params {
        let d = locals.get(p.local.index())?;
        if let Some(kl_decl) = &d.kotlin {
            params.push(kl_decl.ty.clone());
        } else if d.ty.is_primitive() {
            params.push(KType::not_null(d.ty.clone()));
        } else if d.ty.class_id() == Some(known.object) {
            params.push(KType::nullable(d.ty.clone()));
        } else {
            return None;
        }
    }
    let ret = if let Some(v) = &kl.body.value {
        if v.ty.is_primitive() && v.ty != JType::VOID {
            KType::not_null(v.ty.clone())
        } else if v.ty == JType::VOID {
            KType::not_null(JType::VOID)
        } else {
            return None;
        }
    } else {
        let mut has_value_return = false;
        let w = dexrs_idioms::walk::for_each_stmt(&kl.body.stmts, &mut |st| {
            if matches!(st, Stmt::Return(Some(_))) {
                has_value_return = true;
            }
        });
        if w.truncated || has_value_return {
            return None;
        }
        KType::not_null(JType::VOID)
    };
    Some(dexrs_ast::KFunType {
        suspend: false,
        composable: false,
        receiver: None,
        params,
        ret,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_captured_in_stmts_fails_closed_when_uninstalled_or_truncated() {
        let cid = ClassId(0);
        let target = LocalId(0);
        let stmts = vec![Stmt::LocalClass(cid)];

        // Uninstalled (`CLASS_CAPTURED_LOCALS == None`): must fail closed (`true`).
        let mut fuel = Fuel::new(1000);
        assert!(
            local_captured_in_stmts(&stmts, target, &mut fuel),
            "uninstalled CLASS_CAPTURED_LOCALS must fail closed"
        );

        // Installed with `None` (fuel-truncated): must fail closed (`true`).
        {
            let _guard = NonNullHelpers::install(
                BTreeSet::new(),
                BTreeSet::new(),
                BTreeSet::new(),
                JvmTypes::default(),
                None,
                BTreeMap::new(),
            );
            let mut fuel = Fuel::new(1000);
            assert!(
                local_captured_in_stmts(&stmts, target, &mut fuel),
                "truncated CLASS_CAPTURED_LOCALS (None) must fail closed"
            );
        }

        // Installed with empty map (`cid` absent): must fail closed (`true`).
        {
            let _guard = NonNullHelpers::install(
                BTreeSet::new(),
                BTreeSet::new(),
                BTreeSet::new(),
                JvmTypes::default(),
                Some(BTreeMap::new()),
                BTreeMap::new(),
            );
            let mut fuel = Fuel::new(1000);
            assert!(
                local_captured_in_stmts(&stmts, target, &mut fuel),
                "missing ClassId in CLASS_CAPTURED_LOCALS must fail closed"
            );

            // Nested install with `cid` present (empty set) -> false, then outer state restored!
            {
                let mut map = BTreeMap::new();
                map.insert(cid, BTreeSet::new());
                let _inner = NonNullHelpers::install(
                    BTreeSet::new(),
                    BTreeSet::new(),
                    BTreeSet::new(),
                    JvmTypes::default(),
                    Some(map),
                    BTreeMap::new(),
                );
                let mut fuel = Fuel::new(1000);
                assert!(
                    !local_captured_in_stmts(&stmts, target, &mut fuel),
                    "known ClassId with empty capture set must report not captured"
                );
            }

            // Outer guard's map (missing `cid`) must have been restored on inner drop!
            let mut fuel = Fuel::new(1000);
            assert!(
                local_captured_in_stmts(&stmts, target, &mut fuel),
                "outer NonNullHelpers state must be restored after inner guard drops"
            );
        }

        // After all guards drop, `CLASS_CAPTURED_LOCALS` is `None` again -> fails closed.
        let mut fuel = Fuel::new(1000);
        assert!(
            local_captured_in_stmts(&stmts, target, &mut fuel),
            "CLASS_CAPTURED_LOCALS must restore to None after outer guard drops"
        );
    }

    #[test]
    fn bytecode_non_null_rejects_metadata_only_invoke_and_field_get() {
        let mut program = dexrs_model::Program::new();
        program.finish().expect("finish empty program");

        let obj_ty = program.object_type();
        let meta = dexrs_ir::MethodMeta {
            registers: 4,
            ins: 2,
            outs: 2,
            units: 10,
            tries: Vec::new(),
            lines: Vec::new(),
            locals: Vec::new(),
        };
        let mut b = dexrs_ir::IrBuilder::new(MethodId(0), meta);
        let entry = b.new_block(dexrs_model::CodeUnit(0));
        b.set_entry(entry);

        let v_this = b.new_param(dexrs_ir::TypeHint::Exact(obj_ty));
        let v_param = b.new_param(dexrs_ir::TypeHint::Exact(obj_ty));

        let v_iget = b.new_value(dexrs_ir::TypeHint::Exact(obj_ty));
        b.push_inst(
            entry,
            dexrs_ir::Op::InstanceGet {
                dst: v_iget,
                obj: v_this,
                field: FieldId(0),
                kind: dexrs_ir::ElemKind::Object,
            },
            dexrs_model::CodeUnit(0),
        );
        let invoke_args = b.operands(&[v_this]);
        let v_call = b.new_value(dexrs_ir::TypeHint::Exact(obj_ty));
        b.push_inst(
            entry,
            dexrs_ir::Op::Invoke {
                dst: Some(v_call),
                kind: InvokeKind::Super,
                target: InvokeTarget::Method(MethodId(1)),
                args: invoke_args,
            },
            dexrs_model::CodeUnit(2),
        );
        let v_cast = b.new_value(dexrs_ir::TypeHint::Exact(obj_ty));
        b.push_inst(
            entry,
            dexrs_ir::Op::CheckCast {
                dst: v_cast,
                obj: v_call,
                ty: obj_ty,
            },
            dexrs_model::CodeUnit(4),
        );
        let v_new = b.new_value(dexrs_ir::TypeHint::Exact(obj_ty));
        b.push_inst(
            entry,
            dexrs_ir::Op::NewInstance {
                dst: v_new,
                ty: obj_ty,
            },
            dexrs_model::CodeUnit(6),
        );
        let v_cast_new = b.new_value(dexrs_ir::TypeHint::Exact(obj_ty));
        b.push_inst(
            entry,
            dexrs_ir::Op::CheckCast {
                dst: v_cast_new,
                obj: v_new,
                ty: obj_ty,
            },
            dexrs_model::CodeUnit(8),
        );
        b.set_term(
            entry,
            Terminator::Return(Some(v_call)),
            Some(dexrs_model::CodeUnit(9)),
        );
        let ir = b.finish().expect("finish ir");

        let sigs = dexrs_types::UnitSignatures::default();
        let decl = dexrs_types::DeclaredTypes::of_method(&ir, &program, &sigs);
        let mut fuel = Fuel::new(100_000);
        let types = dexrs_types::infer(&ir, &program, &decl, &sigs, &mut fuel);

        let mut visited = Vec::new();
        let mut memo = BTreeMap::new();
        let mut visits_left = IR_NON_NULL_VISIT_BUDGET;
        let ret_site = UseSite {
            at: UseAt::Term(entry),
            slot: 0,
        };

        // `this`, `NewInstance`, and `CheckCast(NewInstance)` are genuinely bytecode-proven non-null.
        assert!(ir_value_def_proven_non_null(
            &program,
            &ir,
            &types,
            &sigs,
            false,
            v_this,
            &mut visited,
            &mut memo,
            &mut visits_left,
        ));
        visited.clear();
        visits_left = IR_NON_NULL_VISIT_BUDGET;
        assert!(ir_value_def_proven_non_null(
            &program,
            &ir,
            &types,
            &sigs,
            false,
            v_new,
            &mut visited,
            &mut memo,
            &mut visits_left,
        ));
        visited.clear();
        visits_left = IR_NON_NULL_VISIT_BUDGET;
        assert!(ir_value_def_proven_non_null(
            &program,
            &ir,
            &types,
            &sigs,
            false,
            v_cast_new,
            &mut visited,
            &mut memo,
            &mut visits_left,
        ));

        // Unchecked parameter, `iget`, `invoke-super`, and `CheckCast(invoke-super)` are NOT proven.
        visited.clear();
        visits_left = IR_NON_NULL_VISIT_BUDGET;
        assert!(!ir_value_proven_non_null_at_rec(
            &program,
            &ir,
            &types,
            &sigs,
            false,
            ret_site,
            v_param,
            &mut visited,
            &mut memo,
            &mut visits_left,
        ));
        visited.clear();
        visits_left = IR_NON_NULL_VISIT_BUDGET;
        assert!(!ir_value_proven_non_null_at_rec(
            &program,
            &ir,
            &types,
            &sigs,
            false,
            ret_site,
            v_iget,
            &mut visited,
            &mut memo,
            &mut visits_left,
        ));
        visited.clear();
        visits_left = IR_NON_NULL_VISIT_BUDGET;
        assert!(!ir_value_proven_non_null_at_rec(
            &program,
            &ir,
            &types,
            &sigs,
            false,
            ret_site,
            v_call,
            &mut visited,
            &mut memo,
            &mut visits_left,
        ));
        visited.clear();
        visits_left = IR_NON_NULL_VISIT_BUDGET;
        assert!(!ir_value_proven_non_null_at_rec(
            &program,
            &ir,
            &types,
            &sigs,
            false,
            ret_site,
            v_cast,
            &mut visited,
            &mut memo,
            &mut visits_left,
        ));
    }

    #[test]
    fn ir_value_checked_immediately_after_def_rejects_try_block_with_catches() {
        let mut program = dexrs_model::Program::new();
        program.finish().expect("finish empty program");

        let obj_ty = program.object_type();
        let meta = dexrs_ir::MethodMeta {
            registers: 3,
            ins: 1,
            outs: 1,
            units: 10,
            tries: Vec::new(),
            lines: Vec::new(),
            locals: Vec::new(),
        };
        let mut b = dexrs_ir::IrBuilder::new(MethodId(0), meta);
        let try_blk = b.new_block(dexrs_model::CodeUnit(0));
        let catch_blk = b.new_block(dexrs_model::CodeUnit(6));
        b.set_entry(try_blk);

        let v_this = b.new_param(dexrs_ir::TypeHint::Exact(obj_ty));
        let v_iget = b.new_value(dexrs_ir::TypeHint::Exact(obj_ty));
        let def_iid = b.push_inst(
            try_blk,
            dexrs_ir::Op::InstanceGet {
                dst: v_iget,
                obj: v_this,
                field: FieldId(0),
                kind: dexrs_ir::ElemKind::Object,
            },
            dexrs_model::CodeUnit(0),
        );
        // Dereference `v_iget` right after its definition, inside a `try` block with a catch handler.
        let deref_args = b.operands(&[v_iget]);
        b.push_inst(
            try_blk,
            dexrs_ir::Op::Invoke {
                dst: None,
                kind: InvokeKind::Virtual,
                target: InvokeTarget::Method(MethodId(1)),
                args: deref_args,
            },
            dexrs_model::CodeUnit(2),
        );
        b.add_catch(try_blk, None, catch_blk);
        b.set_term(
            try_blk,
            Terminator::Return(Some(v_iget)),
            Some(dexrs_model::CodeUnit(4)),
        );
        let v_exc = b.new_value(dexrs_ir::TypeHint::Exact(obj_ty));
        b.push_inst(
            catch_blk,
            dexrs_ir::Op::Exception { dst: v_exc },
            dexrs_model::CodeUnit(6),
        );
        b.set_term(
            catch_blk,
            Terminator::Return(Some(v_iget)),
            Some(dexrs_model::CodeUnit(8)),
        );
        let ir = b.finish().expect("finish ir");
        let sigs = dexrs_types::UnitSignatures::default();

        assert!(
            !ir_value_checked_immediately_after_def(&program, &ir, &sigs, def_iid, v_iget),
            "check inside a try block with catches must NOT prove value globally non-null"
        );
    }

    #[test]
    fn ir_entry_checks_param_before_use_stops_at_side_effects_and_throwing_ops() {
        let mut program = dexrs_model::Program::new();
        program.finish().expect("finish empty program");

        let obj_ty = program.object_type();
        let build_ir = |with_side_effect: bool| {
            let meta = dexrs_ir::MethodMeta {
                registers: 4,
                ins: 3,
                outs: 2,
                units: 12,
                tries: Vec::new(),
                lines: Vec::new(),
                locals: Vec::new(),
            };
            let mut b = dexrs_ir::IrBuilder::new(MethodId(0), meta);
            let entry = b.new_block(dexrs_model::CodeUnit(0));
            b.set_entry(entry);

            let v_this = b.new_param(dexrs_ir::TypeHint::Exact(obj_ty));
            let v_param = b.new_param(dexrs_ir::TypeHint::Exact(obj_ty));
            let v_int = b.new_param(dexrs_ir::TypeHint::Prim(Prim::Int));

            let v_c = b.new_value(dexrs_ir::TypeHint::Prim(Prim::Int));
            b.push_inst(
                entry,
                dexrs_ir::Op::Const {
                    dst: v_c,
                    value: dexrs_ir::ConstValue::I32(1),
                },
                dexrs_model::CodeUnit(0),
            );
            let v_add = b.new_value(dexrs_ir::TypeHint::Prim(Prim::Int));
            b.push_inst(
                entry,
                dexrs_ir::Op::Binary {
                    dst: v_add,
                    op: dexrs_ir::BinOp::Add,
                    kind: dexrs_ir::NumKind::Int,
                    lhs: v_int,
                    rhs: v_c,
                },
                dexrs_model::CodeUnit(2),
            );
            if with_side_effect {
                let side_args = b.operands(&[v_this]);
                b.push_inst(
                    entry,
                    dexrs_ir::Op::Invoke {
                        dst: None,
                        kind: InvokeKind::Virtual,
                        target: InvokeTarget::Method(MethodId(2)),
                        args: side_args,
                    },
                    dexrs_model::CodeUnit(4),
                );
            }
            let deref_args = b.operands(&[v_param]);
            b.push_inst(
                entry,
                dexrs_ir::Op::Invoke {
                    dst: None,
                    kind: InvokeKind::Virtual,
                    target: InvokeTarget::Method(MethodId(3)),
                    args: deref_args,
                },
                dexrs_model::CodeUnit(6),
            );
            b.set_term(
                entry,
                Terminator::Return(None),
                Some(dexrs_model::CodeUnit(8)),
            );
            (b.finish().expect("finish ir"), v_param)
        };

        let sigs = dexrs_types::UnitSignatures::default();
        let (ir_pure, p_pure) = build_ir(false);
        assert!(
            ir_entry_checks_param_before_use(&program, &ir_pure, &sigs, p_pure),
            "pure non-throwing Const/Binary(Add) before dereference must allow entry check"
        );
        let (ir_impure, p_impure) = build_ir(true);
        assert!(
            !ir_entry_checks_param_before_use(&program, &ir_impure, &sigs, p_impure),
            "side-effecting invoke before dereference must stop scan so !! is never hoisted"
        );
    }

    #[test]
    fn ir_value_def_proven_non_null_phi_diamond_32_levels_is_linear() {
        let mut program = dexrs_model::Program::new();
        program.finish().expect("finish empty program");

        let obj_ty = program.object_type();
        let levels = 32usize;
        let meta = dexrs_ir::MethodMeta {
            registers: 6,
            ins: 3,
            outs: 1,
            units: 1000,
            tries: Vec::new(),
            lines: Vec::new(),
            locals: Vec::new(),
        };
        let mut b = dexrs_ir::IrBuilder::new(MethodId(0), meta);
        let entry = b.new_block(dexrs_model::CodeUnit(0));
        b.set_entry(entry);

        let _v_this = b.new_param(dexrs_ir::TypeHint::Exact(obj_ty));
        let v_nullable_leaf = b.new_param(dexrs_ir::TypeHint::Exact(obj_ty));
        let v_cond = b.new_param(dexrs_ir::TypeHint::Prim(Prim::Int));
        let v_nonnull_leaf = b.new_value(dexrs_ir::TypeHint::Exact(obj_ty));
        b.push_inst(
            entry,
            dexrs_ir::Op::NewInstance {
                dst: v_nonnull_leaf,
                ty: obj_ty,
            },
            dexrs_model::CodeUnit(0),
        );

        let mut cur_blk = entry;
        let mut cur_nonnull = v_nonnull_leaf;
        let mut cur_nullable = v_nullable_leaf;
        for lvl in 0..levels {
            let base_cu = u32::try_from((lvl + 1) * 10).expect("cu fits u32");
            let left = b.new_block(dexrs_model::CodeUnit(base_cu));
            let right = b.new_block(dexrs_model::CodeUnit(base_cu + 2));
            let merge = b.new_block(dexrs_model::CodeUnit(base_cu + 4));
            b.set_term(
                cur_blk,
                Terminator::If {
                    cond: dexrs_ir::Cond::Eq,
                    lhs: v_cond,
                    rhs: None,
                    then_: left,
                    else_: right,
                },
                Some(dexrs_model::CodeUnit(base_cu - 2)),
            );
            b.set_term(
                left,
                Terminator::Goto(merge),
                Some(dexrs_model::CodeUnit(base_cu + 1)),
            );
            b.set_term(
                right,
                Terminator::Goto(merge),
                Some(dexrs_model::CodeUnit(base_cu + 3)),
            );

            let next_nonnull = b.new_value(dexrs_ir::TypeHint::Exact(obj_ty));
            let nn_args = b.operands(&[cur_nonnull, cur_nonnull]);
            b.push_inst(
                merge,
                dexrs_ir::Op::Phi {
                    dst: next_nonnull,
                    args: nn_args,
                },
                dexrs_model::CodeUnit(base_cu + 4),
            );

            let next_nullable = b.new_value(dexrs_ir::TypeHint::Exact(obj_ty));
            let nl_args = b.operands(&[cur_nullable, cur_nullable]);
            b.push_inst(
                merge,
                dexrs_ir::Op::Phi {
                    dst: next_nullable,
                    args: nl_args,
                },
                dexrs_model::CodeUnit(base_cu + 4),
            );

            cur_blk = merge;
            cur_nonnull = next_nonnull;
            cur_nullable = next_nullable;
        }
        b.set_term(
            cur_blk,
            Terminator::Return(Some(cur_nonnull)),
            Some(dexrs_model::CodeUnit(900)),
        );
        let ir = b.finish().expect("finish 32-level phi diamond ir");

        let sigs = dexrs_types::UnitSignatures::default();
        let decl = dexrs_types::DeclaredTypes::of_method(&ir, &program, &sigs);
        let mut fuel = Fuel::new(100_000);
        let types = dexrs_types::infer(&ir, &program, &decl, &sigs, &mut fuel);

        let mut visited = Vec::new();
        let mut memo = BTreeMap::new();
        let mut visits_left = IR_NON_NULL_VISIT_BUDGET;
        assert!(
            ir_value_def_proven_non_null(
                &program,
                &ir,
                &types,
                &sigs,
                false,
                cur_nonnull,
                &mut visited,
                &mut memo,
                &mut visits_left,
            ),
            "32-level phi diamond over NewInstance must be proven non-null in O(V)"
        );
        let spent = IR_NON_NULL_VISIT_BUDGET - visits_left;
        assert_eq!(
            spent,
            levels + 1,
            "memoization must visit each of the 33 diamond nodes exactly once"
        );

        visited.clear();
        memo.clear();
        visits_left = IR_NON_NULL_VISIT_BUDGET;
        assert!(
            !ir_value_def_proven_non_null(
                &program,
                &ir,
                &types,
                &sigs,
                false,
                cur_nullable,
                &mut visited,
                &mut memo,
                &mut visits_left,
            ),
            "32-level phi diamond over unchecked param must NOT be proven non-null"
        );
        assert!(
            IR_NON_NULL_VISIT_BUDGET - visits_left <= levels + 1,
            "nullable 32-level phi diamond must also run in O(V)"
        );
    }
}
