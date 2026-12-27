//! Java AST re-lowering (`docs/VERIFY.md` §2.1).
//!
//! Lowers a Java [`UnitAst`] directly to [`LoweredMethod`] IRs via [`crate::ssa::SsaBuilder`],
//! independent of `dexrs-lift` and `dexrs-structure`, unfolding unit-level folds (`ClassAst::folds`,
//! `ExprKind::Lambda::origin`, field initialisers, enum constants, record members, inner/anonymous
//! dropped constructor parameters, and legalise helpers).

mod branch_call;
pub(crate) mod expr;
pub(crate) mod lower;

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::rc::Rc;

use dexrs_ast::{
    ClassAst, FieldAst, HideKind, JClassKind, JType, JavaFold, LambdaBody, LocalId, MemberAst,
    MethodAst, MethodKind, Stmt, SynthMethodAst, Tier, UnitAst,
};
use dexrs_ir::{
    CallSiteId, ConstValue, ElemKind, ExternMethod, Fuel, InvokeKind, InvokeTarget, MethodIr,
    TypeHint,
};
use dexrs_model::{ClassId, DexId, FieldId, MethodId, Prim, Program, Subtype, Symbols, TypeId};

use crate::Unverified;
use crate::canon::FxBuildHasher;
use crate::ssa::{DraftOp, DraftVal, LoweredMethod, SsaBuilder, SsaError};

/// Cached metadata about a hidden `HideKind::Lambda` class's SAM method(s) and constructor,
/// avoiding repeated `(cx.reference)` lifts during `lower_method_ref`.
pub(crate) struct LambdaClassCacheEntry {
    pub(crate) ty: TypeId,
    pub(crate) interfaces: Vec<TypeId>,
    pub(crate) ctor_id: MethodId,
    pub(crate) ctor_params: Vec<TypeId>,
    /// Lifted SAM method IRs for this hidden lambda class.
    pub(crate) sam_irs: Vec<MethodIr>,
}

/// Cached `LambdaMetafactory` call site entry for a DEX.
pub(crate) struct CallSiteCacheEntry {
    pub(crate) id: CallSiteId,
    pub(crate) ret_ty: Option<TypeId>,
    pub(crate) param_count: usize,
    pub(crate) impl_method: Option<MethodId>,
}

/// Cached `$SwitchMap` entry mapping enum constant fields to switch keys.
pub(crate) type SwitchMapEntry = (FieldId, BTreeMap<FieldId, i32>);

pub(crate) type ClassSigCache =
    HashMap<TypeId, Option<Rc<dexrs_types::ClassSignature>>, FxBuildHasher>;
pub(crate) type MethodSigCache =
    HashMap<(MethodId, u8), Option<(TypeId, Rc<dexrs_types::MethodSignature>)>, FxBuildHasher>;
pub(crate) type FieldSigCache =
    HashMap<FieldId, Option<(TypeId, Rc<dexrs_types::SigType>)>, FxBuildHasher>;

/// Indexed view of a Java [`UnitAst`] shared across all methods lowered in the unit.
pub(crate) struct JavaUnitCx<'a> {
    pub(crate) program: &'a Program<'a>,
    pub(crate) unit: &'a UnitAst,
    pub(crate) reference: &'a (dyn Fn(MethodId) -> Option<MethodIr> + Sync),
    pub(crate) class_by_id: HashMap<ClassId, &'a ClassAst, FxBuildHasher>,
    pub(crate) class_by_ty: HashMap<TypeId, &'a ClassAst, FxBuildHasher>,
    pub(crate) method_by_id: HashMap<MethodId, (&'a ClassAst, &'a MethodAst), FxBuildHasher>,
    pub(crate) field_by_id: HashMap<FieldId, (&'a ClassAst, &'a FieldAst), FxBuildHasher>,
    pub(crate) synth_by_key: BTreeMap<(TypeId, Box<str>), &'a SynthMethodAst>,
    /// Folded constructor parameters: `ctor_id -> (dropped_jvm_param_indices, fields_stored)`.
    pub(crate) ctor_folds: BTreeMap<MethodId, (Vec<u32>, Vec<FieldId>)>,
    /// Enum constructors whose name and ordinal are not their first two parameters, passed
    /// on: the parameter indices of both (`JavaFold::EnumCtor`).
    pub(crate) enum_ctors: BTreeMap<MethodId, (Option<u32>, Option<u32>)>,
    /// The printed field that keeps the array of an enum's constants, assigned `values()`
    /// (`JavaFold::EnumArray`).
    pub(crate) enum_arrays: BTreeMap<ClassId, FieldId>,
    /// The bodies of the constructors whose first call stands for one in each branch of
    /// the statements after it (`JavaFold::BranchedCall`), with the call back there.
    pub(crate) branched_calls: BTreeMap<MethodId, Vec<Stmt>>,
    /// Folded field initialisers per target method (`<clinit>` or `<init>`), in class declaration
    /// order.
    pub(crate) field_inits_for: BTreeMap<MethodId, Vec<FieldId>>,
    /// Folded enum constants per class: `class_id -> Vec<(field, ctor)>`.
    pub(crate) enum_folds: BTreeMap<ClassId, Vec<(FieldId, MethodId)>>,
    /// Outer-instance synthetic field (`this$N`) per inner class, found from `ctor_folds` or
    /// hidden `InnerClassField` fields.
    pub(crate) outer_field: BTreeMap<ClassId, (FieldId, TypeId)>,
    /// Lexically enclosing class per nested/local/anonymous class in the unit.
    pub(crate) enclosing_class: BTreeMap<ClassId, ClassId>,
    /// Local/anonymous classes declared inside a static method or static initializer.
    pub(crate) placed_in_static: BTreeSet<ClassId>,
    /// Class-wide set of hidden `InnerClassField`s matched to `LocalRole::Captured(_)` locals
    /// across all methods of each class.
    pub(crate) all_captured_fields: BTreeMap<ClassId, BTreeSet<FieldId>>,
    /// Cached `$SwitchMap` lookups per enum type.
    pub(crate) switch_map_cache: RefCell<BTreeMap<TypeId, Option<SwitchMapEntry>>>,
    /// Cached enum ordinal tables per enum type.
    pub(crate) enum_ordinals_cache: RefCell<BTreeMap<TypeId, BTreeMap<FieldId, i32>>>,
    /// Lazily populated cache of hidden `HideKind::Lambda` classes in the unit.
    pub(crate) lambda_classes_cache: RefCell<Option<Vec<LambdaClassCacheEntry>>>,
    /// Lazily populated cache of `LambdaMetafactory` call sites per DEX.
    pub(crate) call_site_cache: RefCell<BTreeMap<DexId, Vec<CallSiteCacheEntry>>>,
    /// Cached parsed generic class signatures (`Program::class_decl` -> `parse_class`).
    pub(crate) class_sig_cache: RefCell<ClassSigCache>,
    /// Cached parsed generic method signatures (`Program::resolve_method_decl` -> `parse_method`).
    pub(crate) method_sig_cache: RefCell<MethodSigCache>,
    /// Cached parsed generic field signatures (`Program::field_decl` -> `parse_field`).
    pub(crate) field_sig_cache: RefCell<FieldSigCache>,
    /// Optional printed-name alias table (`Plan::aliases`).
    pub(crate) aliases: Option<&'a dexrs_ast::AliasTable>,
    /// Optional Kotlin program plan when verifying a Kotlin unit (`docs/VERIFY.md` §2.2).
    pub(crate) kotlin: Option<&'a dexrs_kotlin::KotlinProgram>,
    /// Optional coroutine inversions when verifying a Kotlin unit (`docs/VERIFY.md` §6.1).
    pub(crate) inversions: Option<&'a BTreeMap<MethodId, dexrs_kotlin::Inversion>>,
}

impl<'a> JavaUnitCx<'a> {
    #[cfg(test)]
    pub(crate) fn new(
        program: &'a Program<'a>,
        unit: &'a UnitAst,
        reference: &'a (dyn Fn(MethodId) -> Option<MethodIr> + Sync),
        unit_fuel: &mut Fuel,
    ) -> Self {
        Self::new_with_kotlin(program, unit, reference, None, None, None, unit_fuel)
    }

    pub(crate) fn new_with_kotlin(
        program: &'a Program<'a>,
        unit: &'a UnitAst,
        reference: &'a (dyn Fn(MethodId) -> Option<MethodIr> + Sync),
        aliases: Option<&'a dexrs_ast::AliasTable>,
        kotlin: Option<&'a dexrs_kotlin::KotlinProgram>,
        inversions: Option<&'a BTreeMap<MethodId, dexrs_kotlin::Inversion>>,
        unit_fuel: &mut Fuel,
    ) -> Self {
        let canon_ctx = |class: TypeId| crate::canon::CanonCtx {
            program,
            calling_class: Some(class),
            is_instance_method: false,
            is_clinit: false,
            reference,
            value_types: None,
            inst_provs: None,
            term_provs: None,
            kotlin: None,
            unit_cache: None,
        };
        let mut class_by_id = HashMap::with_capacity_and_hasher(unit.classes.len(), FxBuildHasher);
        let mut class_by_ty = HashMap::with_capacity_and_hasher(unit.classes.len(), FxBuildHasher);
        let mut method_by_id = HashMap::with_hasher(FxBuildHasher);
        let mut field_by_id = HashMap::with_hasher(FxBuildHasher);
        let mut synth_by_key = BTreeMap::new();
        let mut ctor_folds: BTreeMap<MethodId, (Vec<u32>, Vec<FieldId>)> = BTreeMap::new();
        let mut enum_arrays: BTreeMap<ClassId, FieldId> = BTreeMap::new();
        let mut branched_calls: BTreeMap<MethodId, Vec<Stmt>> = BTreeMap::new();
        let mut enum_ctors: BTreeMap<MethodId, (Option<u32>, Option<u32>)> = BTreeMap::new();
        let mut field_inits_for: BTreeMap<MethodId, Vec<FieldId>> = BTreeMap::new();
        let mut enum_folds: BTreeMap<ClassId, Vec<(FieldId, MethodId)>> = BTreeMap::new();
        let mut enclosing_class: BTreeMap<ClassId, ClassId> = BTreeMap::new();
        let mut outer_field: BTreeMap<ClassId, (FieldId, TypeId)> = BTreeMap::new();

        for c in &unit.classes {
            let _ = unit_fuel.consume(1);
            class_by_id.insert(c.id, c);
            let is_synth = program.get_class_by_id(c.id).is_none();
            let is_companion = c
                .kotlin
                .as_deref()
                .is_some_and(|kd| matches!(kd.kind, dexrs_ast::KClassKind::Companion(_)));
            if !(is_synth || (is_companion && class_by_ty.contains_key(&c.ty))) {
                class_by_ty.insert(c.ty, c);
            }
            for m in &c.members {
                match m {
                    MemberAst::Method(ma) => {
                        method_by_id.insert(ma.id, (c, ma));
                    }
                    MemberAst::Field(fa) => {
                        field_by_id.insert(fa.id, (c, fa));
                    }
                    MemberAst::Class(nested) => {
                        enclosing_class.insert(*nested, c.id);
                    }
                    MemberAst::Synth(sm) => {
                        synth_by_key.insert((c.ty, sm.name.clone()), sm);
                    }
                }
            }
            for ec in c.enum_constants_in_order() {
                if let Some(body_cls) = ec.body() {
                    enclosing_class.insert(body_cls, c.id);
                }
            }
            for fold in &c.folds {
                match fold {
                    JavaFold::CtorParams {
                        ctor,
                        dropped,
                        stores,
                    } => {
                        ctor_folds.insert(*ctor, (dropped.clone(), stores.clone()));
                    }
                    JavaFold::FieldInit { field, into } => {
                        for &target in into {
                            field_inits_for.entry(target).or_default().push(*field);
                        }
                    }
                    JavaFold::EnumConstant { field, ctor } => {
                        enum_folds.entry(c.id).or_default().push((*field, *ctor));
                    }
                    JavaFold::BranchedCall { ctor, stored } => {
                        let body = c.methods().find(|m| m.id == *ctor);
                        let called = body.and_then(|m| {
                            m.body.stmts.iter().find_map(|s| match s {
                                Stmt::CtorCall { ctor, .. } => *ctor,
                                _ => None,
                            })
                        });
                        // Only stores proved to cross the call move back before it.
                        let cross = stored.is_empty()
                            || called.is_some_and(|t| {
                                crate::canon::stores_cross_super_call(
                                    &canon_ctx(c.ty),
                                    t,
                                    stored,
                                    unit_fuel,
                                )
                            });
                        let stored = if cross { stored.as_slice() } else { &[] };
                        if let Some(stmts) =
                            body.and_then(|m| branch_call::branch_call(&m.body.stmts, stored))
                        {
                            branched_calls.insert(*ctor, stmts);
                        }
                    }
                    JavaFold::EnumArray { field } => {
                        // A copy stands for the array only when all code just reads it.
                        if crate::canon::kept_field_is_readonly(
                            *field,
                            &canon_ctx(c.ty),
                            unit_fuel,
                        ) == Some(true)
                        {
                            enum_arrays.insert(c.id, *field);
                        }
                    }
                    JavaFold::EnumCtor {
                        ctor,
                        name,
                        ordinal,
                    } => {
                        enum_ctors.insert(*ctor, (*name, *ordinal));
                    }
                }
            }
        }

        // Also discover enclosing classes from `ClassDecl::enclosing` / `New { body }` / `Stmt::LocalClass`,
        // tracking whether a local/anonymous class is declared in a static method (which has no
        // enclosing `this`, so any hidden `InnerClassField` of the enclosing type is a captured
        // local variable rather than `this$0`).
        let mut placed_in_static: BTreeSet<ClassId> = BTreeSet::new();
        let mut placed_in_instance: BTreeSet<ClassId> = BTreeSet::new();
        for c in &unit.classes {
            if let Some(decl) = program.class_decl(c.ty) {
                let encl_ty = match decl.enclosing {
                    dexrs_model::Enclosing::Class(t) => Some(t),
                    dexrs_model::Enclosing::Method(m) => {
                        if program
                            .method_def(m)
                            .and_then(|(cd, idx)| cd.methods.get(idx))
                            .is_some_and(|md| md.access.is_static())
                        {
                            placed_in_static.insert(c.id);
                        }
                        program.symbols().get_method(m).map(|ms| ms.class)
                    }
                    dexrs_model::Enclosing::None => None,
                };
                if let Some(et) = encl_ty {
                    if let Some(ec) = class_by_ty.get(&et) {
                        enclosing_class.entry(c.id).or_insert(ec.id);
                    }
                }
            }
            for m in c.methods() {
                let m_is_static = matches!(m.kind, MethodKind::Static | MethodKind::StaticInit);
                if collect_nested_enclosing_iter(
                    &m.body.stmts,
                    c.id,
                    m_is_static,
                    &mut enclosing_class,
                    &mut placed_in_static,
                    &mut placed_in_instance,
                    unit_fuel,
                )
                .is_none()
                {
                    break;
                }
            }
        }

        // Identify outer-instance synthetic fields (`this$N`) from hidden `InnerClassField`s.
        let symbols = program.symbols();
        for c in &unit.classes {
            // Local/anonymous classes declared in a static method have no enclosing `this`
            // instance; any hidden `InnerClassField` of the enclosing type is a captured local
            // (`LocalRole::Captured`), never `outer_field`. Note: kotlinc may set `ACC_STATIC`
            // on anonymous classes declared inside an instance method/constructor that still
            // capture `this$0` (`OuterThis`), so only treat `ACC_STATIC` as excluding `this$0`
            // when the class is NOT placed in an instance method.
            if (placed_in_static.contains(&c.id) && !placed_in_instance.contains(&c.id))
                || (c.access.is_static() && !placed_in_instance.contains(&c.id))
            {
                continue;
            }
            let encl_ty = enclosing_class
                .get(&c.id)
                .and_then(|eid| class_by_id.get(eid))
                .map(|ec| ec.ty);
            if let Some(et) = encl_ty {
                // Collect hidden `InnerClassField`s of type `et`.
                let et_fields: Vec<FieldId> = c
                    .fields()
                    .filter(|f| {
                        f.hidden
                            .as_ref()
                            .is_some_and(|h| matches!(h.why, HideKind::InnerClassField))
                            && symbols.get_field(f.id).map(|fs| fs.ty) == Some(et)
                    })
                    .map(|f| f.id)
                    .collect();
                // Count distinct captured outer locals (`LocalRole::Captured(outer_l)`) whose
                // erased type is `et`. Since `inner.rs` rewrites `Synthetic::Outer` reads to
                // `ExprKind::OuterThis` (never `LocalRole::Captured`) and `Synthetic::Capture`
                // reads to `LocalRole::Captured`, if every hidden `InnerClassField` of type `et`
                // is accounted for by a `LocalRole::Captured`, none of them is `outer_field`.
                let mut cap_et_locals: BTreeSet<LocalId> = BTreeSet::new();
                for m in c.methods() {
                    for decl in &m.body.locals {
                        if let dexrs_ast::LocalRole::Captured(outer_l) = decl.role {
                            if erase_jtype(symbols, &decl.ty) == Some(et) {
                                cap_et_locals.insert(outer_l);
                            }
                        }
                    }
                }
                if !et_fields.is_empty() && cap_et_locals.len() >= et_fields.len() {
                    continue;
                }
                // Check ctor_folds first (mandated first dropped param storing enclosing type),
                // preferring `this$*` (and avoiding `val$*`) when multiple fields have type `et`.
                let mut fold_et_fields: Vec<FieldId> = Vec::new();
                for fold in &c.folds {
                    if let JavaFold::CtorParams { stores, .. } = fold {
                        for &fid in stores {
                            if symbols.get_field(fid).map(|fs| fs.ty) == Some(et)
                                && !fold_et_fields.contains(&fid)
                            {
                                fold_et_fields.push(fid);
                            }
                        }
                    }
                }
                let pick_outer = |candidates: &[FieldId]| -> Option<FieldId> {
                    candidates
                        .iter()
                        .copied()
                        .find(|&fid| {
                            symbols
                                .get_field(fid)
                                .and_then(|fs| symbols.get_string(fs.name))
                                .is_some_and(|n| n.starts_with("this$"))
                        })
                        .or_else(|| {
                            candidates.iter().copied().find(|&fid| {
                                symbols
                                    .get_field(fid)
                                    .and_then(|fs| symbols.get_string(fs.name))
                                    .is_none_or(|n| !n.starts_with("val$"))
                            })
                        })
                        .or_else(|| candidates.first().copied())
                };
                let found = pick_outer(&fold_et_fields)
                    .or_else(|| pick_outer(&et_fields))
                    .map(|fid| (fid, et));
                if let Some(pair) = found {
                    outer_field.insert(c.id, pair);
                }
            }
        }

        // Class-wide set of hidden `InnerClassField`s referenced as `LocalRole::Captured(_)` by
        // any method of the class (so `lower_outer_this`'s `direct_encl` fallback never mistakes
        // a captured local field used in another method for a direct enclosing-instance field).
        let mut all_captured_fields: BTreeMap<ClassId, BTreeSet<FieldId>> = BTreeMap::new();
        for c in &unit.classes {
            let outer_fid = outer_field.get(&c.id).map(|&(f, _)| f);
            let cap_fields: Vec<FieldId> = c
                .fields()
                .filter(|f| {
                    Some(f.id) != outer_fid
                        && f.hidden
                            .as_ref()
                            .is_some_and(|h| matches!(h.why, HideKind::InnerClassField))
                })
                .map(|f| f.id)
                .collect();
            if cap_fields.is_empty() {
                continue;
            }
            let mut captured: BTreeSet<FieldId> = BTreeSet::new();
            let mut distinct_caps: BTreeSet<(LocalId, Option<TypeId>)> = BTreeSet::new();
            for m in c.methods() {
                let mut used = vec![false; cap_fields.len()];
                for decl in &m.body.locals {
                    let dexrs_ast::LocalRole::Captured(outer_l) = decl.role else {
                        continue;
                    };
                    let lty = erase_jtype(symbols, &decl.ty);
                    distinct_caps.insert((outer_l, lty));
                    if let Some((pos, &fid)) = cap_fields.iter().enumerate().find(|&(idx, &fid)| {
                        !used.get(idx).copied().unwrap_or(true)
                            && symbols.get_field(fid).map(|fs| fs.ty) == lty
                    }) {
                        if let Some(u) = used.get_mut(pos) {
                            *u = true;
                        }
                        captured.insert(fid);
                    }
                }
            }
            let mut used_all = vec![false; cap_fields.len()];
            for &(_, lty) in &distinct_caps {
                if let Some((pos, &fid)) = cap_fields.iter().enumerate().find(|&(idx, &fid)| {
                    !used_all.get(idx).copied().unwrap_or(true)
                        && symbols.get_field(fid).map(|fs| fs.ty) == lty
                }) {
                    if let Some(u) = used_all.get_mut(pos) {
                        *u = true;
                    }
                    captured.insert(fid);
                }
            }
            if !captured.is_empty() {
                all_captured_fields.insert(c.id, captured);
            }
        }

        Self {
            program,
            unit,
            reference,
            class_by_id,
            class_by_ty,
            method_by_id,
            field_by_id,
            synth_by_key,
            ctor_folds,
            enum_ctors,
            enum_arrays,
            branched_calls,
            field_inits_for,
            enum_folds,
            outer_field,
            enclosing_class,
            placed_in_static,
            all_captured_fields,
            switch_map_cache: RefCell::new(BTreeMap::new()),
            enum_ordinals_cache: RefCell::new(BTreeMap::new()),
            lambda_classes_cache: RefCell::new(None),
            call_site_cache: RefCell::new(BTreeMap::new()),
            class_sig_cache: RefCell::new(HashMap::with_hasher(FxBuildHasher)),
            method_sig_cache: RefCell::new(HashMap::with_hasher(FxBuildHasher)),
            field_sig_cache: RefCell::new(HashMap::with_hasher(FxBuildHasher)),
            aliases,
            kotlin,
            inversions,
        }
    }

    pub(crate) fn symbols(&self) -> &'a Symbols {
        self.program.symbols()
    }
}

/// Pushes all direct [`dexrs_ast::Expr`] children of `stmt` onto `out` in source order.
pub(crate) fn push_stmt_exprs<'a>(stmt: &'a Stmt, out: &mut Vec<&'a dexrs_ast::Expr>) {
    match stmt {
        Stmt::Expr(e) | Stmt::Throw(e) | Stmt::Monitor { obj: e, .. } => out.push(e),
        Stmt::Assert { cond, message } => {
            out.push(cond);
            if let Some(m) = message {
                out.push(m);
            }
        }
        Stmt::Declare { init, .. } | Stmt::Return(init) => {
            if let Some(e) = init {
                out.push(e);
            }
        }
        Stmt::If { cond, .. } | Stmt::While { cond, .. } | Stmt::DoWhile { cond, .. } => {
            out.push(cond);
        }
        Stmt::For { cond, update, .. } => {
            if let Some(c) = cond {
                out.push(c);
            }
            out.extend(update.iter());
        }
        Stmt::ForEach { iter, .. } | Stmt::ForIn { range: iter, .. } => out.push(iter),
        Stmt::ComposeKey { keys, .. } => out.extend(keys.iter()),
        Stmt::Switch { subject, .. } => out.push(subject),
        Stmt::Try { resources, .. } => {
            for r in resources {
                if let Some(e) = &r.init {
                    out.push(e);
                }
            }
        }
        Stmt::Synchronized { lock, .. } => out.push(lock),
        Stmt::CtorCall { outer, args, .. } => {
            if let Some(o) = outer {
                out.push(o);
            }
            out.extend(args.iter());
        }
        Stmt::LocalClass(_)
        | Stmt::Break(_)
        | Stmt::Continue(_)
        | Stmt::Labeled { .. }
        | Stmt::Nested(_)
        | Stmt::Comment(_) => {}
    }
}

/// Pushes all direct [`dexrs_ast::Expr`] children of `expr` onto `out` in evaluation order.
pub(crate) fn push_expr_children<'a>(
    expr: &'a dexrs_ast::Expr,
    out: &mut Vec<&'a dexrs_ast::Expr>,
) {
    use dexrs_ast::{ElvisDefault, ExprKind, JRefQualifier, TemplatePart, WhenCond};
    match &expr.kind {
        ExprKind::Lit(_)
        | ExprKind::Local(_)
        | ExprKind::This
        | ExprKind::Super
        | ExprKind::OuterThis(_)
        | ExprKind::OuterSuper(_)
        | ExprKind::ClassLit(_)
        | ExprKind::ExternField { .. }
        | ExprKind::MethodHandleConst(_)
        | ExprKind::MethodTypeConst(_)
        | ExprKind::TryExpr { .. }
        | ExprKind::Run(_)
        | ExprKind::KLambda(_)
        | ExprKind::ObjectRef(_)
        | ExprKind::CoroutineContext
        | ExprKind::BackingField => {}
        ExprKind::Field { obj, .. } => {
            if let Some(o) = obj {
                out.push(o);
            }
        }
        ExprKind::ArrayIndex { arr, idx } => {
            out.push(arr);
            out.push(idx);
        }
        ExprKind::ArrayLength(a) => out.push(a),
        ExprKind::Call { recv, args, .. }
        | ExprKind::SynthCall { recv, args, .. }
        | ExprKind::ExternCall { recv, args, .. } => {
            if let Some(r) = recv {
                out.push(r);
            }
            out.extend(args.iter());
        }
        ExprKind::New { outer, args, .. } => {
            if let Some(o) = outer {
                out.push(o);
            }
            out.extend(args.iter());
        }
        ExprKind::NewArray { dims, init, .. } => {
            out.extend(dims.iter());
            if let Some(init) = init {
                out.extend(init.iter());
            }
        }
        ExprKind::ArrayLit(elems) | ExprKind::CallSite { args: elems, .. } => {
            out.extend(elems.iter());
        }
        ExprKind::Unary { e, .. }
        | ExprKind::Cast { e, .. }
        | ExprKind::InstanceOf { e, .. }
        | ExprKind::NotNull(e)
        | ExprKind::SafeCast { e, .. }
        | ExprKind::NotNullCast { e, .. }
        | ExprKind::LocalDelegate(e)
        | ExprKind::Spread(e)
        | ExprKind::ComposeConsume { local: e, .. } => out.push(e),
        ExprKind::Binary { l, r, .. } | ExprKind::StructEq { l, r, .. } => {
            out.push(l);
            out.push(r);
        }
        ExprKind::Assign { target, value, .. } => {
            out.push(target);
            out.push(value);
        }
        ExprKind::Cond { c, t, e } => {
            out.push(c);
            out.push(t);
            out.push(e);
        }
        ExprKind::Lambda { body, .. } => {
            if let LambdaBody::Expr(e) = body {
                out.push(e);
            }
        }
        ExprKind::MethodRef { qualifier, .. } => {
            if let JRefQualifier::Expr(e) = qualifier {
                out.push(e);
            }
        }
        ExprKind::SafeCall { recv, call } => {
            out.push(recv);
            out.push(call);
        }
        ExprKind::Elvis { value, default } => {
            out.push(value);
            match &**default {
                ElvisDefault::Expr(e) | ElvisDefault::Throw(e) | ElvisDefault::Return(Some(e)) => {
                    out.push(e);
                }
                ElvisDefault::Return(None) | ElvisDefault::Break(_) | ElvisDefault::Continue(_) => {
                }
            }
        }
        ExprKind::StringTemplate(parts) => {
            for p in parts {
                if let TemplatePart::Expr(e) = p {
                    out.push(e);
                }
            }
        }
        ExprKind::When(w) => {
            if let Some(s) = &w.subject {
                out.push(&s.e);
            }
            for arm in &w.arms {
                for c in &arm.conds {
                    match c {
                        WhenCond::Value(e) | WhenCond::In { range: e, .. } => out.push(e),
                        WhenCond::Null | WhenCond::Is { .. } => {}
                    }
                }
            }
        }
        ExprKind::IfExpr { cond, .. } => out.push(cond),
        ExprKind::Range { from, to, step, .. } => {
            out.push(from);
            out.push(to);
            if let Some(s) = step {
                out.push(s);
            }
        }
        ExprKind::In { e, range, .. } => {
            out.push(e);
            out.push(range);
        }
        ExprKind::KCall(c) => {
            if let Some(r) = &c.recv {
                out.push(r);
            }
            for a in &c.args {
                out.push(&a.value);
            }
        }
        ExprKind::CallableRef { recv, .. } | ExprKind::PropertyRead { recv, .. } => {
            if let Some(r) = recv {
                out.push(r);
            }
        }
        ExprKind::Remember { keys, .. } => out.extend(keys.iter()),
        ExprKind::IsInitialized { recv, .. } => out.extend(recv.as_deref()),
        ExprKind::KNew(n) => {
            out.extend(n.outer.as_ref());
            out.extend(n.args.iter().map(|a| &a.value));
        }
    }
}

/// Iterative, fuel-bounded walk collecting enclosing classes from `Stmt::LocalClass` and
/// `ExprKind::New { body: Some(..) }`.
fn collect_nested_enclosing_iter(
    root_stmts: &[Stmt],
    parent: ClassId,
    in_static_method: bool,
    map: &mut BTreeMap<ClassId, ClassId>,
    placed_in_static: &mut BTreeSet<ClassId>,
    placed_in_instance: &mut BTreeSet<ClassId>,
    fuel: &mut Fuel,
) -> Option<()> {
    enum Work<'a> {
        Stmts(&'a [Stmt]),
        Expr(&'a dexrs_ast::Expr),
    }
    let mut stack = vec![Work::Stmts(root_stmts)];
    let mut expr_buf = Vec::new();
    while let Some(item) = stack.pop() {
        fuel.consume(1).ok()?;
        match item {
            Work::Stmts(stmts) => {
                for s in stmts {
                    if let Stmt::LocalClass(cid) = s {
                        map.entry(*cid).or_insert(parent);
                        if in_static_method {
                            placed_in_static.insert(*cid);
                        } else {
                            placed_in_instance.insert(*cid);
                        }
                    }
                    expr_buf.clear();
                    push_stmt_exprs(s, &mut expr_buf);
                    for e in expr_buf.drain(..) {
                        stack.push(Work::Expr(e));
                    }
                    for child_list in s.child_lists() {
                        stack.push(Work::Stmts(child_list));
                    }
                }
            }
            Work::Expr(e) => {
                if let dexrs_ast::ExprKind::New {
                    body: Some(cid), ..
                } = &e.kind
                {
                    map.entry(*cid).or_insert(parent);
                    if in_static_method {
                        placed_in_static.insert(*cid);
                    } else {
                        placed_in_instance.insert(*cid);
                    }
                }
                expr_buf.clear();
                push_expr_children(e, &mut expr_buf);
                for ch in expr_buf.drain(..) {
                    stack.push(Work::Expr(ch));
                }
                if let dexrs_ast::ExprKind::Lambda {
                    body: LambdaBody::Block(stmts),
                    ..
                } = &e.kind
                {
                    stack.push(Work::Stmts(stmts));
                }
            }
        }
    }
    Some(())
}

/// Result of lowering a Java [`UnitAst`].
pub(crate) struct LoweredJavaUnit {
    /// Lowered IR per `MethodId` paired with the method's remaining [`Fuel`] (so a single
    /// `Budgets::verify` governs lowering + canonicalisation + simulation), or why lowering could
    /// not produce one.
    pub(crate) methods: BTreeMap<MethodId, (Result<LoweredMethod, Unverified>, Fuel)>,
    /// Hidden absorbed members that passed §5.2 checks (all calls in the unit's reference IRs lie
    /// in checked/absorbed methods, accessors match §3.9, and lambda bodies were lowered).
    pub(crate) absorbed_accepted: BTreeSet<MethodId>,
}

/// Lowers every checked method (tier 1/2 printed methods, lambda bodies, regenerated hidden
/// members) of a Java unit.
pub(crate) fn lower_java_unit(
    program: &Program<'_>,
    unit: &UnitAst,
    printed_classes: &BTreeSet<ClassId>,
    reference: &(dyn Fn(MethodId) -> Option<MethodIr> + Sync),
    aliases: Option<&dexrs_ast::AliasTable>,
    unit_cache: &crate::canon::UnitCanonCache,
    budget: u64,
) -> LoweredJavaUnit {
    let unit_budget = budget.saturating_mul((unit.classes.len() as u64).max(1));
    let mut unit_fuel = Fuel::new(unit_budget);
    let cx = JavaUnitCx::new_with_kotlin(
        program,
        unit,
        reference,
        aliases,
        None,
        None,
        &mut unit_fuel,
    );
    let mut methods: BTreeMap<MethodId, (Result<LoweredMethod, Unverified>, Fuel)> =
        BTreeMap::new();
    let mut lambda_tasks: Vec<PendingLambda<'_>> = Vec::new();
    let mut unchecked_callers: Vec<MethodId> = Vec::new();

    // 1. Lower every printed tier 1 / tier 2 method; record unchecked (tier 3/4) methods so §5.2
    //    can reject absorbed hidden members called from unchecked stubs.
    for class in &unit.classes {
        let is_printed = printed_classes.contains(&class.id);
        for member in &class.members {
            let MemberAst::Method(m) = member else {
                continue;
            };
            if !has_code(program, m.id) {
                continue;
            }
            if is_printed && m.hidden.is_none() {
                if m.tier <= Tier::Statement {
                    let mut fuel = Fuel::new(budget);
                    let res = lower::lower_method(&cx, class, m, &mut lambda_tasks, &mut fuel);
                    methods.insert(m.id, (res, fuel));
                } else {
                    unchecked_callers.push(m.id);
                }
            }
        }
    }

    // 2. Lower any lambda implementation methods collected from printed methods (and from field
    //    initialisers!).
    let mut idx = 0;
    while let Some(task) = lambda_tasks.get(idx).cloned() {
        idx += 1;
        if methods.contains_key(&task.impl_method) {
            continue;
        }
        let mut fuel = Fuel::new(budget);
        let res = lower::lower_lambda_impl(&cx, &task, &mut lambda_tasks, &mut fuel);
        methods.insert(task.impl_method, (res, fuel));
    }

    // Collect all methods invoked by unchecked (tier 3/4) methods in the unit (§5.2).
    let mut called_from_unchecked: BTreeSet<MethodId> = BTreeSet::new();
    for caller in unchecked_callers {
        if let Some(ref_ir) = reference(caller) {
            for inst in &ref_ir.insts {
                if let dexrs_ir::Op::Invoke {
                    kind,
                    target: InvokeTarget::Method(callee),
                    ..
                } = inst.op
                {
                    called_from_unchecked.insert(callee);
                    if let Some((cid, def_idx)) = program.resolve_method_def(callee, kind) {
                        if let Some(md) = program.class_by_id(cid).methods.get(def_idx) {
                            called_from_unchecked.insert(md.id);
                        }
                    }
                }
            }
        }
    }

    // 3. Verify absorbed and regenerated hidden members (§5.2).
    let mut absorbed_accepted = BTreeSet::new();
    for class in &unit.classes {
        let is_printed = printed_classes.contains(&class.id);
        for member in &class.members {
            let MemberAst::Method(m) = member else {
                continue;
            };
            if !has_code(program, m.id) || methods.contains_key(&m.id) {
                continue;
            }
            let (why, absorbed) = match (&m.hidden, is_printed) {
                (Some(h), _) => (&h.why, h.absorbed_by.is_some()),
                (None, false) => match &class.hidden {
                    Some(ch) => (&ch.why, ch.absorbed_by.is_some()),
                    None => continue,
                },
                (None, true) => continue,
            };
            if absorbed
                || matches!(
                    why,
                    HideKind::Accessor | HideKind::AccessConstructor | HideKind::Lambda
                )
            {
                let mut fuel = Fuel::new(budget);
                match verify_absorbed_hidden(
                    &cx,
                    class,
                    m,
                    why,
                    absorbed,
                    &called_from_unchecked,
                    unit_cache,
                    &mut fuel,
                ) {
                    AbsorbedOutcome::Accepted => {
                        absorbed_accepted.insert(m.id);
                    }
                    AbsorbedOutcome::Regenerate(res) => {
                        methods.insert(m.id, (*res, fuel));
                    }
                    AbsorbedOutcome::Unverified(u) => {
                        methods.insert(m.id, (Err(u), fuel));
                    }
                }
                continue;
            }
            let mut fuel = Fuel::new(budget);
            let res = lower_regenerated(&cx, class, m, why, &mut lambda_tasks, &mut fuel);
            methods.insert(m.id, (res, fuel));
        }
    }

    // Lower any lambdas discovered inside regenerated `<clinit>` / field initialisers!
    while let Some(task) = lambda_tasks.get(idx).cloned() {
        idx += 1;
        if methods.contains_key(&task.impl_method) {
            continue;
        }
        let mut fuel = Fuel::new(budget);
        let res = lower::lower_lambda_impl(&cx, &task, &mut lambda_tasks, &mut fuel);
        methods.insert(task.impl_method, (res, fuel));
    }

    LoweredJavaUnit {
        methods,
        absorbed_accepted,
    }
}

enum AbsorbedOutcome {
    Accepted,
    Regenerate(Box<Result<LoweredMethod, Unverified>>),
    Unverified(Unverified),
}

/// Validates a hidden `Checked::Absorbed` member per `docs/VERIFY.md` §5.2.
#[allow(clippy::too_many_arguments)]
fn verify_absorbed_hidden<'a>(
    cx: &'a JavaUnitCx<'a>,
    class: &'a ClassAst,
    m: &'a MethodAst,
    why: &HideKind,
    absorbed: bool,
    called_from_unchecked: &BTreeSet<MethodId>,
    unit_cache: &crate::canon::UnitCanonCache,
    fuel: &mut Fuel,
) -> AbsorbedOutcome {
    // §5.2: every call of an absorbed member in the unit's reference IRs must lie in a checked or
    // absorbed method (never in a tier-3/4 stub).
    if called_from_unchecked.contains(&m.id) {
        return AbsorbedOutcome::Unverified(Unverified::NoLowering(
            "hidden: absorbed member called from unchecked method".into(),
        ));
    }
    match why {
        HideKind::Accessor => {
            if absorbed {
                return AbsorbedOutcome::Accepted;
            }
            let canon_ctx = crate::canon::CanonCtx {
                program: cx.program,
                calling_class: Some(class.ty),
                is_instance_method: !m.access.is_static(),
                is_clinit: false,
                reference: cx.reference,
                value_types: None,
                inst_provs: None,
                term_provs: None,
                kotlin: None,
                unit_cache: Some(unit_cache),
            };
            match crate::canon::is_accessor_shape(m.id, &canon_ctx, fuel) {
                Ok(true) => AbsorbedOutcome::Accepted,
                Ok(false) => AbsorbedOutcome::Unverified(Unverified::NoLowering(
                    "hidden: accessor does not match §3.9 shape".into(),
                )),
                Err(()) => AbsorbedOutcome::Unverified(Unverified::Budget),
            }
        }
        HideKind::AccessConstructor => {
            if m.kind == MethodKind::Constructor {
                AbsorbedOutcome::Accepted
            } else {
                AbsorbedOutcome::Unverified(Unverified::NoLowering(
                    "hidden: non-constructor AccessConstructor".into(),
                ))
            }
        }
        HideKind::Lambda => {
            // Lambda class `<init>` / `<clinit>` (e.g. stateless R8 singleton INSTANCE) are
            // absorbed at their lambda/method-ref creation sites.
            if matches!(m.kind, MethodKind::Constructor | MethodKind::StaticInit) {
                return AbsorbedOutcome::Accepted;
            }
            // Bridge methods on a hidden lambda class can be regenerated against the SAM method.
            if m.access.is_bridge() {
                return AbsorbedOutcome::Regenerate(Box::new(lower_bridge(cx, class, m, fuel)));
            }
            // Forwarder SAM methods (d8 lambda SAM forwarding to `Outer.lambda$...`, method-ref
            // SAM forwarding to target method or `NewArray`, or R8 lambda-group dispatcher) are
            // absorbed; any real lambda implementation method that was NOT lowered into `methods`
            // via `lambda_tasks` must NOT be rubber-stamped!
            if let Some(ref_ir) = (cx.reference)(m.id) {
                if expr::is_absorbed_lambda_forwarder(&ref_ir, cx) {
                    return AbsorbedOutcome::Accepted;
                }
            }
            AbsorbedOutcome::Unverified(Unverified::NoLowering(
                "hidden: unlowered lambda implementation".into(),
            ))
        }
        _ if absorbed => AbsorbedOutcome::Accepted,
        other => {
            AbsorbedOutcome::Unverified(Unverified::NoLowering(format!("hidden: {other}").into()))
        }
    }
}

/// A lambda body queued to be lowered into its implementation method (`docs/VERIFY.md` §2.1).
#[derive(Clone)]
pub(crate) struct PendingLambda<'a> {
    pub(crate) impl_method: MethodId,
    pub(crate) enclosing_class: &'a ClassAst,
    pub(crate) enclosing_locals: &'a [dexrs_ast::LocalDecl],
    pub(crate) params: &'a [LocalId],
    pub(crate) body: &'a LambdaBody,
    /// Captured variables from the enclosing method, in the order of the implementation method's
    /// leading captured parameters.
    pub(crate) captured_locals: Vec<LocalId>,
}

/// Public crate wrapper around [`lower_regenerated`] for Kotlin fallback hidden members.
pub(crate) fn lower_regenerated_public<'a>(
    cx: &'a JavaUnitCx<'a>,
    class: &'a ClassAst,
    m: &'a MethodAst,
    why: &HideKind,
    lambda_tasks: &mut Vec<PendingLambda<'a>>,
    fuel: &mut Fuel,
) -> Result<LoweredMethod, Unverified> {
    lower_regenerated(cx, class, m, why, lambda_tasks, fuel)
}

/// Lowers a regenerated hidden member strictly from printed class/member declarations (§5.2),
/// without ever reading hidden unprinted `m.body.stmts`.
fn lower_regenerated<'a>(
    cx: &'a JavaUnitCx<'a>,
    class: &'a ClassAst,
    m: &'a MethodAst,
    why: &HideKind,
    lambda_tasks: &mut Vec<PendingLambda<'a>>,
    fuel: &mut Fuel,
) -> Result<LoweredMethod, Unverified> {
    match why {
        HideKind::DefaultConstructor => {
            lower::lower_default_ctor_from_decl(cx, class, m, lambda_tasks, fuel)
        }
        HideKind::Bridge => lower_bridge(cx, class, m, fuel),
        HideKind::Pass("field initialisers") | HideKind::AssertionsDisabled => {
            if m.kind == MethodKind::StaticInit {
                lower::lower_clinit_from_class(cx, class, m, false, lambda_tasks, fuel)
            } else {
                Err(Unverified::NoLowering(format!("hidden: {why}").into()))
            }
        }
        HideKind::EnumSupport => {
            if m.kind == MethodKind::StaticInit {
                lower::lower_clinit_from_class(cx, class, m, false, lambda_tasks, fuel)
            } else if class.kind == JClassKind::Enum {
                lower_enum_support(cx, class, m, fuel)
            } else {
                Err(Unverified::NoLowering("hidden: enum support".into()))
            }
        }
        HideKind::RecordSupport => {
            if m.kind == MethodKind::StaticInit {
                lower::lower_clinit_from_class(cx, class, m, false, lambda_tasks, fuel)
            } else if m.kind == MethodKind::Constructor
                && class.kind == JClassKind::Record
                && class.is_canonical_constructor(m)
            {
                lower_record_canonical_ctor(cx, class, m, fuel)
            } else if class.kind == JClassKind::Record {
                lower_record_support(cx, class, m, fuel)
            } else {
                Err(Unverified::NoLowering("hidden: record support".into()))
            }
        }
        HideKind::DeserializeLambda => {
            Err(Unverified::NoLowering("hidden: $deserializeLambda$".into()))
        }
        other => Err(Unverified::NoLowering(format!("hidden: {other}").into())),
    }
}

/// Regenerates a JVM bridge method strictly from the printed override declaration on `class`
/// (or its superclass for a visibility bridge): casts narrowed reference parameters, delegates to
/// the target method, and returns its result.
fn lower_bridge(
    cx: &JavaUnitCx<'_>,
    class: &ClassAst,
    m: &MethodAst,
    fuel: &mut Fuel,
) -> Result<LoweredMethod, Unverified> {
    let symbols = cx.symbols();
    let Some(msym) = symbols.get_method(m.id) else {
        return Err(Unverified::NoLowering("hidden: bridge symbol".into()));
    };
    let Some(bridge_name) = symbols.get_string(msym.name) else {
        return Err(Unverified::NoLowering("hidden: bridge name".into()));
    };
    let Some(bridge_proto) = symbols.get_proto(msym.proto) else {
        return Err(Unverified::NoLowering("hidden: bridge proto".into()));
    };
    let bridge_params: Vec<TypeId> = bridge_proto.params.to_vec();
    let bridge_ret = bridge_proto.ret;
    let is_static = m.access.is_static();

    let is_compat_type = |sub: TypeId, sup: TypeId| -> bool {
        sub == sup
            || (symbols.prim(sub).is_none()
                && symbols.prim(sup).is_none()
                && cx.program.is_subtype(sub, sup) == Subtype::Yes)
    };

    // 1. Search printed non-bridge methods declared on `class` (or non-bridge methods on a hidden
    //    lambda class).
    let mut target: Option<(MethodId, InvokeKind, Vec<TypeId>, TypeId)> = None;
    let mut ambiguous = false;
    for cand in class.methods() {
        if cand.id == m.id || cand.access.is_bridge() || cand.access.is_static() != is_static {
            continue;
        }
        if class.hidden.is_none() && cand.hidden.is_some() {
            continue;
        }
        let Some(csym) = symbols.get_method(cand.id) else {
            continue;
        };
        if symbols.get_string(csym.name) != Some(bridge_name) {
            continue;
        }
        let Some(cproto) = symbols.get_proto(csym.proto) else {
            continue;
        };
        if cproto.params.len() != bridge_params.len() {
            continue;
        }
        if !cproto
            .params
            .iter()
            .zip(&bridge_params)
            .all(|(&cp, &bp)| is_compat_type(cp, bp))
        {
            continue;
        }
        if !is_compat_type(cproto.ret, bridge_ret) {
            continue;
        }
        let kind = if is_static {
            InvokeKind::Static
        } else if cand.access.is_private() {
            InvokeKind::Direct
        } else {
            InvokeKind::Virtual
        };
        if target.is_some() {
            ambiguous = true;
            break;
        }
        target = Some((cand.id, kind, cproto.params.to_vec(), cproto.ret));
    }

    // 2. If not found on `class`, search superclasses for a visibility bridge (`invoke-super`).
    if target.is_none() && !ambiguous && !is_static {
        let mut cur = cx.program.superclass(class.ty);
        let mut hops = 0u8;
        while let Some(sty) = cur {
            if hops >= 32 {
                break;
            }
            hops += 1;
            if let Some(scd) = cx.program.class(sty) {
                for smd in &scd.methods {
                    if smd.access.is_bridge() || smd.access.is_static() || smd.access.is_private() {
                        continue;
                    }
                    let Some(csym) = symbols.get_method(smd.id) else {
                        continue;
                    };
                    if symbols.get_string(csym.name) != Some(bridge_name) {
                        continue;
                    }
                    let Some(cproto) = symbols.get_proto(csym.proto) else {
                        continue;
                    };
                    if cproto.params.len() != bridge_params.len() {
                        continue;
                    }
                    if cproto
                        .params
                        .iter()
                        .zip(&bridge_params)
                        .all(|(&cp, &bp)| is_compat_type(cp, bp))
                        && is_compat_type(cproto.ret, bridge_ret)
                    {
                        target = Some((
                            smd.id,
                            InvokeKind::Super,
                            cproto.params.to_vec(),
                            cproto.ret,
                        ));
                        break;
                    }
                }
                if target.is_some() {
                    break;
                }
            }
            cur = cx.program.superclass(sty);
        }
    }

    let Some((target_id, invoke_kind, target_params, target_ret)) = target.filter(|_| !ambiguous)
    else {
        return Err(Unverified::NoLowering("hidden: bridge target".into()));
    };

    let mut ssa = SsaBuilder::new(m.id, 0);
    let mut call_args = Vec::with_capacity(bridge_params.len() + usize::from(!is_static));
    if !is_static {
        call_args.push(ssa.add_param(TypeHint::Exact(class.ty), Some(class.ty)));
    }
    for (&bp, &tp) in bridge_params.iter().zip(&target_params) {
        let pv = ssa.add_param(type_hint_of_type_id(symbols, bp), Some(bp));
        let arg = if tp != bp && symbols.prim(tp).is_none() {
            ssa.emit_val(TypeHint::Exact(tp), Some(tp), None, fuel, |dst| {
                DraftOp::CheckCast {
                    dst,
                    obj: pv,
                    ty: tp,
                }
            })
            .map_err(ssa_to_unverified)?
        } else {
            pv
        };
        call_args.push(arg);
    }
    let is_void = symbols.prim(bridge_ret) == Some(Prim::Void);
    let ret_val = if is_void {
        ssa.emit(
            DraftOp::Invoke {
                dst: None,
                kind: invoke_kind,
                target: InvokeTarget::Method(target_id),
                args: call_args,
            },
            None,
            fuel,
        )
        .map_err(ssa_to_unverified)?;
        None
    } else {
        let r_hint = type_hint_of_type_id(symbols, target_ret);
        let rv = ssa
            .emit_val(r_hint, Some(target_ret), None, fuel, |dst| {
                DraftOp::Invoke {
                    dst: Some(dst),
                    kind: invoke_kind,
                    target: InvokeTarget::Method(target_id),
                    args: call_args,
                }
            })
            .map_err(ssa_to_unverified)?;
        Some(rv)
    };
    ssa.terminate_return(ret_val, None)
        .map_err(ssa_to_unverified)?;
    ssa.finish(fuel).map_err(ssa_to_unverified)
}

fn lower_record_canonical_ctor(
    cx: &JavaUnitCx<'_>,
    class: &ClassAst,
    m: &MethodAst,
    fuel: &mut Fuel,
) -> Result<LoweredMethod, Unverified> {
    let mut ssa = SsaBuilder::new(m.id, 0);
    let this_v = ssa.add_param(TypeHint::Exact(class.ty), Some(class.ty));
    let symbols = cx.symbols();
    let mut param_vals = Vec::with_capacity(class.record_components.len());
    for comp in &class.record_components {
        let fty = symbols.get_field(comp.field).map(|f| f.ty);
        let hint = fty.map_or(TypeHint::Unknown, |t| type_hint_of_type_id(symbols, t));
        param_vals.push(ssa.add_param(hint, fty));
    }
    // Call `super()` (`Record.<init>()`, `RecordTag.<init>()`, or `Object.<init>()` — R8 emits
    // `Object.<init>()` directly when `RecordTag` has no constructor in the DEX).
    let super_ty = cx
        .program
        .superclass(class.ty)
        .unwrap_or_else(|| cx.program.object_type());
    let super_ctor = lookup_ctor(symbols, super_ty, &[])
        .or_else(|| lookup_ctor(symbols, cx.program.object_type(), &[]))
        .map(InvokeTarget::Method)
        .or_else(|| jdk_invoke_target(cx, &mut ssa, "Ljava/lang/Object;", "<init>", "()V"));
    if let Some(target) = super_ctor {
        ssa.emit(
            DraftOp::Invoke {
                dst: None,
                kind: InvokeKind::Direct,
                target,
                args: vec![this_v],
            },
            None,
            fuel,
        )
        .map_err(ssa_to_unverified)?;
    }
    for (comp, pv) in class.record_components.iter().zip(param_vals) {
        let kind = field_elem_kind(symbols, comp.field);
        ssa.emit(
            DraftOp::InstancePut {
                kind,
                obj: this_v,
                field: comp.field,
                value: pv,
            },
            None,
            fuel,
        )
        .map_err(ssa_to_unverified)?;
    }
    ssa.terminate_return(None, None)
        .map_err(ssa_to_unverified)?;
    ssa.finish(fuel).map_err(ssa_to_unverified)
}

fn lower_record_support<'a>(
    cx: &'a JavaUnitCx<'a>,
    class: &'a ClassAst,
    m: &'a MethodAst,
    fuel: &mut Fuel,
) -> Result<LoweredMethod, Unverified> {
    let symbols = cx.symbols();
    let msym = symbols.get_method(m.id);
    let name = msym.and_then(|s| symbols.get_string(s.name)).unwrap_or("");
    let proto_desc = msym
        .map(|s| symbols.proto_descriptor(s.proto))
        .unwrap_or_default();

    // 1. Component accessor: 0 params, returns field of the same name.
    if m.params.is_empty() && !m.access.is_static() {
        for comp in &class.record_components {
            if let Some(fsym) = symbols.get_field(comp.field) {
                if symbols.get_string(fsym.name) == Some(name) {
                    let mut ssa = SsaBuilder::new(m.id, 0);
                    let this_v = ssa.add_param(TypeHint::Exact(class.ty), Some(class.ty));
                    let kind = field_elem_kind(symbols, comp.field);
                    let hint = type_hint_of_type_id(symbols, fsym.ty);
                    let val = ssa
                        .emit_val(hint, Some(fsym.ty), None, fuel, |dst| {
                            DraftOp::InstanceGet {
                                dst,
                                kind,
                                obj: this_v,
                                field: comp.field,
                            }
                        })
                        .map_err(ssa_to_unverified)?;
                    ssa.terminate_return(Some(val), None)
                        .map_err(ssa_to_unverified)?;
                    return ssa.finish(fuel).map_err(ssa_to_unverified);
                }
            }
        }
    }

    // 2. d8 synthetic `$record$getFieldsAsObjects() -> Object[]` helper synthesized strictly from
    //    `class.record_components`.
    if !m.access.is_static()
        && m.access.is_synthetic()
        && m.params.is_empty()
        && proto_desc == "()[Ljava/lang/Object;"
    {
        if let Some(obj_arr_ty) = symbols.lookup_type("[Ljava/lang/Object;") {
            let mut ssa = SsaBuilder::new(m.id, 0);
            let this_v = ssa.add_param(TypeHint::Exact(class.ty), Some(class.ty));
            let len_v = ssa
                .emit_const(
                    ConstValue::I32(class.record_components.len() as i32),
                    TypeHint::Prim(Prim::Int),
                    None,
                    None,
                    fuel,
                )
                .map_err(ssa_to_unverified)?;
            let arr = ssa
                .emit_val(
                    TypeHint::Exact(obj_arr_ty),
                    Some(obj_arr_ty),
                    None,
                    fuel,
                    |dst| DraftOp::NewArray {
                        dst,
                        ty: obj_arr_ty,
                        len: len_v,
                    },
                )
                .map_err(ssa_to_unverified)?;
            for (idx, comp) in class.record_components.iter().enumerate() {
                let Some(fsym) = symbols.get_field(comp.field) else {
                    return Err(Unverified::NoLowering("hidden: record field".into()));
                };
                let kind = field_elem_kind(symbols, comp.field);
                let hint = type_hint_of_type_id(symbols, fsym.ty);
                let raw = ssa
                    .emit_val(hint, Some(fsym.ty), None, fuel, |dst| {
                        DraftOp::InstanceGet {
                            dst,
                            kind,
                            obj: this_v,
                            field: comp.field,
                        }
                    })
                    .map_err(ssa_to_unverified)?;
                let boxed = if let Some(prim) = symbols.prim(fsym.ty) {
                    emit_box_prim(cx, &mut ssa, raw, prim, fuel)?
                } else {
                    raw
                };
                let idx_v = ssa
                    .emit_const(
                        ConstValue::I32(idx as i32),
                        TypeHint::Prim(Prim::Int),
                        None,
                        None,
                        fuel,
                    )
                    .map_err(ssa_to_unverified)?;
                ssa.emit(
                    DraftOp::ArrayPut {
                        kind: ElemKind::Object,
                        array: arr,
                        index: idx_v,
                        value: boxed,
                    },
                    None,
                    fuel,
                )
                .map_err(ssa_to_unverified)?;
            }
            ssa.terminate_return(Some(arr), None)
                .map_err(ssa_to_unverified)?;
            return ssa.finish(fuel).map_err(ssa_to_unverified);
        }
    }

    // 3. `ObjectMethods.bootstrap` `invoke-custom` `equals`/`hashCode`/`toString` (min-api >= 35
    //    or `emitRecordAnnotationsInDex`) synthesized strictly from `class.record_components`.
    if matches!(name, "equals" | "hashCode" | "toString") && !m.access.is_static() {
        if let Some(cs_id) = find_record_object_methods_callsite(cx, class, name, fuel)? {
            let mut ssa = SsaBuilder::new(m.id, 0);
            let this_v = ssa.add_param(TypeHint::Exact(class.ty), Some(class.ty));
            let mut args = vec![this_v];
            let ret_ty = msym.and_then(|s| symbols.get_proto(s.proto)).map(|pr| {
                for &pt in &pr.params {
                    args.push(ssa.add_param(type_hint_of_type_id(symbols, pt), Some(pt)));
                }
                pr.ret
            });
            let r_hint = ret_ty.map_or(TypeHint::Unknown, |t| type_hint_of_type_id(symbols, t));
            let rv = ssa
                .emit_val(r_hint, ret_ty, None, fuel, |dst| DraftOp::Invoke {
                    dst: Some(dst),
                    kind: InvokeKind::Custom,
                    target: InvokeTarget::CallSite(cs_id),
                    args,
                })
                .map_err(ssa_to_unverified)?;
            ssa.terminate_return(Some(rv), None)
                .map_err(ssa_to_unverified)?;
            return ssa.finish(fuel).map_err(ssa_to_unverified);
        }
    }

    Err(Unverified::NoLowering(
        format!("hidden: record support {name}").into(),
    ))
}

fn emit_box_prim(
    cx: &JavaUnitCx<'_>,
    ssa: &mut SsaBuilder,
    val: DraftVal,
    prim: Prim,
    fuel: &mut Fuel,
) -> Result<DraftVal, Unverified> {
    let (cls, desc) = match prim {
        Prim::Boolean => ("Ljava/lang/Boolean;", "(Z)Ljava/lang/Boolean;"),
        Prim::Byte => ("Ljava/lang/Byte;", "(B)Ljava/lang/Byte;"),
        Prim::Short => ("Ljava/lang/Short;", "(S)Ljava/lang/Short;"),
        Prim::Char => ("Ljava/lang/Character;", "(C)Ljava/lang/Character;"),
        Prim::Int => ("Ljava/lang/Integer;", "(I)Ljava/lang/Integer;"),
        Prim::Long => ("Ljava/lang/Long;", "(J)Ljava/lang/Long;"),
        Prim::Float => ("Ljava/lang/Float;", "(F)Ljava/lang/Float;"),
        Prim::Double => ("Ljava/lang/Double;", "(D)Ljava/lang/Double;"),
        Prim::Void => return Ok(val),
    };
    let box_ty = cx.symbols().lookup_type(cls);
    let target = jdk_invoke_target(cx, ssa, cls, "valueOf", desc)
        .ok_or_else(|| Unverified::NoLowering("box valueOf".into()))?;
    ssa.emit_val(
        box_ty.map_or(TypeHint::Ref, TypeHint::Exact),
        box_ty,
        None,
        fuel,
        |dst| DraftOp::Invoke {
            dst: Some(dst),
            kind: InvokeKind::Static,
            target,
            args: vec![val],
        },
    )
    .map_err(ssa_to_unverified)
}

fn find_record_object_methods_callsite(
    cx: &JavaUnitCx<'_>,
    class: &ClassAst,
    method_name: &str,
    fuel: &mut Fuel,
) -> Result<Option<CallSiteId>, Unverified> {
    let Some(cd) = cx.program.get_class_by_id(class.id) else {
        return Ok(None);
    };
    let Some(dex) = cx.program.get_dex(cd.dex) else {
        return Ok(None);
    };
    let symbols = cx.symbols();
    let expected_names: String = class
        .record_components
        .iter()
        .filter_map(|c| {
            symbols
                .get_field(c.field)
                .and_then(|fs| symbols.get_string(fs.name))
        })
        .collect::<Vec<_>>()
        .join(";");
    for i in 0..dex.call_site_ids().len() {
        fuel.consume(1).map_err(|_| Unverified::Budget)?;
        let cs_id = CallSiteId {
            dex: cd.dex,
            index: dexrs_model::CallSiteIdx(i),
        };
        let Ok(cs) = cx.program.call_site(cs_id) else {
            continue;
        };
        let is_obj_methods = cx
            .program
            .method_handle(cs.bootstrap)
            .ok()
            .is_some_and(|mh| {
                matches!(mh.target, dexrs_model::HandleTarget::Method(bm) if symbols
                .get_method(bm)
                .is_some_and(|ms| {
                    symbols.type_desc(ms.class) == "Ljava/lang/runtime/ObjectMethods;"
                        && symbols.get_string(ms.name) == Some("bootstrap")
                }))
            });
        if !is_obj_methods || symbols.get_string(cs.name) != Some(method_name) {
            continue;
        }
        if !matches!(cs.args.first(), Some(dexrs_model::ProgramValue::Type(t)) if *t == class.ty) {
            continue;
        }
        if let Some(dexrs_model::ProgramValue::String(sid)) = cs.args.get(1) {
            if symbols.get_string(*sid) != Some(expected_names.as_str()) {
                continue;
            }
        }
        return Ok(Some(cs_id));
    }
    Ok(None)
}

/// Regenerates compiler-generated enum support methods (`$values`, `values`, `valueOf`) strictly
/// from the printed enum constants and fields of `class`, never reading hidden `m.body.stmts`.
fn lower_enum_support<'a>(
    cx: &'a JavaUnitCx<'a>,
    class: &'a ClassAst,
    m: &'a MethodAst,
    fuel: &mut Fuel,
) -> Result<LoweredMethod, Unverified> {
    let symbols = cx.symbols();
    let Some(msym) = symbols.get_method(m.id) else {
        return Err(Unverified::NoLowering("hidden: enum support symbol".into()));
    };
    let name = symbols.get_string(msym.name).unwrap_or("");
    let arr_ty = symbols.array_of(class.ty);
    if !m.access.is_static() {
        return Err(Unverified::NoLowering(
            "hidden: non-static enum support".into(),
        ));
    }

    // 1. `$values() -> E[]`: allocates `new E[N]` and populates from each enum constant's static field.
    if name == "$values" && m.params.is_empty() {
        let Some(at) = arr_ty else {
            return Err(Unverified::NoLowering("hidden: enum array type".into()));
        };
        let mut ssa = SsaBuilder::new(m.id, 0);
        let n = class.enum_constant_count();
        let len_v = ssa
            .emit_const(
                ConstValue::I32(n as i32),
                TypeHint::Prim(Prim::Int),
                None,
                None,
                fuel,
            )
            .map_err(ssa_to_unverified)?;
        let arr = ssa
            .emit_val(TypeHint::Exact(at), Some(at), None, fuel, |dst| {
                DraftOp::NewArray {
                    dst,
                    ty: at,
                    len: len_v,
                }
            })
            .map_err(ssa_to_unverified)?;
        for (idx, ec) in class.enum_constants_in_order().enumerate() {
            let Some(fid) = ec.field() else {
                return Err(Unverified::NoLowering("hidden: enum constant field".into()));
            };
            let ev = ssa
                .emit_val(
                    TypeHint::Exact(class.ty),
                    Some(class.ty),
                    None,
                    fuel,
                    |dst| DraftOp::StaticGet {
                        dst,
                        kind: ElemKind::Object,
                        field: dexrs_ir::FieldTarget::Field(fid),
                    },
                )
                .map_err(ssa_to_unverified)?;
            let idx_v = ssa
                .emit_const(
                    ConstValue::I32(idx as i32),
                    TypeHint::Prim(Prim::Int),
                    None,
                    None,
                    fuel,
                )
                .map_err(ssa_to_unverified)?;
            ssa.emit(
                DraftOp::ArrayPut {
                    kind: ElemKind::Object,
                    array: arr,
                    index: idx_v,
                    value: ev,
                },
                None,
                fuel,
            )
            .map_err(ssa_to_unverified)?;
        }
        ssa.terminate_return(Some(arr), None)
            .map_err(ssa_to_unverified)?;
        return ssa.finish(fuel).map_err(ssa_to_unverified);
    }

    // 2. `values() -> E[]`: returns `(E[]) $VALUES.clone()`.
    if name == "values" && m.params.is_empty() {
        let Some(at) = arr_ty else {
            return Err(Unverified::NoLowering("hidden: enum array type".into()));
        };
        let kept = cx.enum_arrays.get(&class.id);
        let Some(vf) = class.fields().find(|f| {
            (kept == Some(&f.id)
                || f.hidden
                    .as_ref()
                    .is_some_and(|h| matches!(h.why, HideKind::EnumSupport)))
                && symbols
                    .get_field(f.id)
                    .is_some_and(|fs| Some(fs.ty) == arr_ty)
        }) else {
            return Err(Unverified::NoLowering("hidden: enum $VALUES field".into()));
        };
        let mut ssa = SsaBuilder::new(m.id, 0);
        let vals = ssa
            .emit_val(TypeHint::Exact(at), Some(at), None, fuel, |dst| {
                DraftOp::StaticGet {
                    dst,
                    kind: ElemKind::Object,
                    field: dexrs_ir::FieldTarget::Field(vf.id),
                }
            })
            .map_err(ssa_to_unverified)?;
        let clone_target = symbols
            .lookup_proto_desc("()Ljava/lang/Object;")
            .and_then(|p| symbols.lookup_method(at, "clone", p))
            .map(InvokeTarget::Method)
            .or_else(|| {
                jdk_invoke_target(
                    cx,
                    &mut ssa,
                    "Ljava/lang/Object;",
                    "clone",
                    "()Ljava/lang/Object;",
                )
            })
            .ok_or_else(|| Unverified::NoLowering("hidden: array clone".into()))?;
        let obj_ty = cx.program.object_type();
        let cloned = ssa
            .emit_val(TypeHint::Exact(obj_ty), Some(obj_ty), None, fuel, |dst| {
                DraftOp::Invoke {
                    dst: Some(dst),
                    kind: InvokeKind::Virtual,
                    target: clone_target,
                    args: vec![vals],
                }
            })
            .map_err(ssa_to_unverified)?;
        let cast = ssa
            .emit_val(TypeHint::Exact(at), Some(at), None, fuel, |dst| {
                DraftOp::CheckCast {
                    dst,
                    obj: cloned,
                    ty: at,
                }
            })
            .map_err(ssa_to_unverified)?;
        ssa.terminate_return(Some(cast), None)
            .map_err(ssa_to_unverified)?;
        return ssa.finish(fuel).map_err(ssa_to_unverified);
    }

    // 3. `valueOf(String) -> E`: returns `(E) Enum.valueOf(E.class, name)`.
    if name == "valueOf" && m.params.len() == 1 {
        let str_ty = symbols.lookup_type("Ljava/lang/String;");
        let cls_ty = symbols.lookup_type("Ljava/lang/Class;");
        let enum_ty = symbols.lookup_type("Ljava/lang/Enum;");
        let mut ssa = SsaBuilder::new(m.id, 0);
        let name_p = ssa.add_param(str_ty.map_or(TypeHint::Ref, TypeHint::Exact), str_ty);
        let cls_const = ssa
            .emit_const(
                ConstValue::Class(class.ty),
                cls_ty.map_or(TypeHint::Ref, TypeHint::Exact),
                cls_ty,
                None,
                fuel,
            )
            .map_err(ssa_to_unverified)?;
        let target = jdk_invoke_target(
            cx,
            &mut ssa,
            "Ljava/lang/Enum;",
            "valueOf",
            "(Ljava/lang/Class;Ljava/lang/String;)Ljava/lang/Enum;",
        )
        .ok_or_else(|| Unverified::NoLowering("hidden: Enum.valueOf".into()))?;
        let raw = ssa
            .emit_val(
                enum_ty.map_or(TypeHint::Ref, TypeHint::Exact),
                enum_ty,
                None,
                fuel,
                |dst| DraftOp::Invoke {
                    dst: Some(dst),
                    kind: InvokeKind::Static,
                    target,
                    args: vec![cls_const, name_p],
                },
            )
            .map_err(ssa_to_unverified)?;
        let cast = ssa
            .emit_val(
                TypeHint::Exact(class.ty),
                Some(class.ty),
                None,
                fuel,
                |dst| DraftOp::CheckCast {
                    dst,
                    obj: raw,
                    ty: class.ty,
                },
            )
            .map_err(ssa_to_unverified)?;
        ssa.terminate_return(Some(cast), None)
            .map_err(ssa_to_unverified)?;
        return ssa.finish(fuel).map_err(ssa_to_unverified);
    }

    Err(Unverified::NoLowering(
        format!("hidden: enum support {name}").into(),
    ))
}

pub(crate) fn has_code(program: &Program<'_>, m: MethodId) -> bool {
    program
        .method_def(m)
        .and_then(|(class, i)| class.methods.get(i))
        .is_some_and(|d| d.code.is_some())
}

pub(crate) fn ssa_to_unverified(e: SsaError) -> Unverified {
    match e {
        SsaError::Budget => Unverified::Budget,
        SsaError::Build(msg) => Unverified::NoLowering(msg.into()),
    }
}

const MAX_JTYPE_DEPTH: u8 = 64;

/// Computes the JVM descriptor string of a [`JType`], bounded by [`MAX_JTYPE_DEPTH`].
pub(crate) fn jtype_desc(symbols: &Symbols, ty: &JType) -> Option<String> {
    jtype_desc_depth(symbols, ty, 0)
}

fn jtype_desc_depth(symbols: &Symbols, ty: &JType, depth: u8) -> Option<String> {
    if depth >= MAX_JTYPE_DEPTH {
        return None;
    }
    match ty {
        JType::Prim(p) => Some(prim_desc(*p).to_owned()),
        JType::Class { ty, .. } => Some(symbols.type_desc(*ty).to_owned()),
        JType::Array(elem) => Some(format!("[{}", jtype_desc_depth(symbols, elem, depth + 1)?)),
        JType::Intersection(parts) => parts
            .first()
            .and_then(|p| jtype_desc_depth(symbols, p, depth + 1)),
        JType::TypeVar { .. } | JType::Wildcard(_) | JType::Null => {
            Some("Ljava/lang/Object;".to_owned())
        }
    }
}

/// Erases a [`JType`] to a `TypeId` interned in `program.symbols()`, when available.
pub(crate) fn erase_jtype(symbols: &Symbols, ty: &JType) -> Option<TypeId> {
    match ty {
        JType::Class { ty, .. } => Some(*ty),
        JType::Prim(p) => symbols.lookup_type(prim_desc(*p)),
        _ => {
            let desc = jtype_desc(symbols, ty)?;
            symbols.lookup_type(&desc)
        }
    }
}

pub(crate) const fn prim_desc(p: Prim) -> &'static str {
    match p {
        Prim::Void => "V",
        Prim::Boolean => "Z",
        Prim::Byte => "B",
        Prim::Short => "S",
        Prim::Char => "C",
        Prim::Int => "I",
        Prim::Long => "J",
        Prim::Float => "F",
        Prim::Double => "D",
    }
}

pub(crate) fn type_hint_of_jtype(symbols: &Symbols, ty: &JType) -> TypeHint {
    match ty {
        JType::Prim(p) => match p {
            Prim::Long | Prim::Double => TypeHint::Wide,
            Prim::Void => TypeHint::Unknown,
            other => TypeHint::Prim(*other),
        },
        JType::Class { ty, .. } => TypeHint::Exact(*ty),
        JType::Array(_) => erase_jtype(symbols, ty).map_or(TypeHint::Ref, TypeHint::Exact),
        JType::Null => TypeHint::Null,
        JType::TypeVar { .. } | JType::Wildcard(_) | JType::Intersection(_) => TypeHint::Ref,
    }
}

pub(crate) fn type_hint_of_type_id(symbols: &Symbols, ty: TypeId) -> TypeHint {
    match symbols.prim(ty) {
        Some(Prim::Long | Prim::Double) => TypeHint::Wide,
        Some(Prim::Void) => TypeHint::Unknown,
        Some(p) => TypeHint::Prim(p),
        None => TypeHint::Exact(ty),
    }
}

pub(crate) fn elem_kind_of_jtype(ty: &JType) -> ElemKind {
    match ty {
        JType::Prim(Prim::Boolean) => ElemKind::Boolean,
        JType::Prim(Prim::Byte) => ElemKind::Byte,
        JType::Prim(Prim::Char) => ElemKind::Char,
        JType::Prim(Prim::Short) => ElemKind::Short,
        JType::Prim(Prim::Int | Prim::Float) => ElemKind::Int,
        JType::Prim(Prim::Long | Prim::Double) => ElemKind::Wide,
        _ => ElemKind::Object,
    }
}

pub(crate) fn field_elem_kind(symbols: &Symbols, f: FieldId) -> ElemKind {
    let Some(fsym) = symbols.get_field(f) else {
        return ElemKind::Object;
    };
    elem_kind_of_type_id(symbols, fsym.ty)
}

pub(crate) fn elem_kind_of_type_id(symbols: &Symbols, ty: TypeId) -> ElemKind {
    match symbols.prim(ty) {
        Some(Prim::Boolean) => ElemKind::Boolean,
        Some(Prim::Byte) => ElemKind::Byte,
        Some(Prim::Char) => ElemKind::Char,
        Some(Prim::Short) => ElemKind::Short,
        Some(Prim::Int | Prim::Float) => ElemKind::Int,
        Some(Prim::Long | Prim::Double) => ElemKind::Wide,
        _ => ElemKind::Object,
    }
}

pub(crate) fn lookup_ctor(
    symbols: &Symbols,
    class: TypeId,
    param_descs: &[&str],
) -> Option<MethodId> {
    let mut desc = String::from("(");
    for p in param_descs {
        desc.push_str(p);
    }
    desc.push_str(")V");
    let proto = symbols.lookup_proto_desc(&desc)?;
    symbols.lookup_method(class, "<init>", proto)
}

/// Resolves or synthesizes an `InvokeTarget` for a JDK/framework method `(class_desc, name, desc)`.
pub(crate) fn jdk_invoke_target(
    cx: &JavaUnitCx<'_>,
    ssa: &mut SsaBuilder,
    class_desc: &str,
    name: &str,
    desc: &str,
) -> Option<InvokeTarget> {
    let symbols = cx.symbols();
    let cls_ty = symbols.lookup_type(class_desc)?;
    if let Some(proto) = symbols.lookup_proto_desc(desc) {
        if let Some(mid) = symbols.lookup_method(cls_ty, name, proto) {
            return Some(InvokeTarget::Method(mid));
        }
    }
    let eid = ssa.add_extern(ExternMethod {
        class: cls_ty,
        name: name.into(),
        descriptor: desc.into(),
    });
    Some(InvokeTarget::Extern(eid))
}

#[cfg(test)]
mod tests {
    use super::*;
    use dexrs_ast::{
        CatchClause, Expr, ExprKind, JBinOp, JParam, JTypeParam, JTypeVarOwner, Literal, LocalDecl,
        TryResource,
    };
    use dexrs_ir::{IrBuilder, MethodMeta, Op, Terminator};
    use dexrs_model::{AccessFlags, CodeUnit};

    fn empty_program() -> Program<'static> {
        let mut p = Program::new();
        p.finish().unwrap();
        p
    }

    #[test]
    fn cyclic_type_var_bounds_do_not_overflow_stack() {
        let prog = empty_program();
        let obj_ty = prog.object_type();
        let mut cls = ClassAst::new(ClassId(0), obj_ty, AccessFlags::PUBLIC);
        // Hostile cyclic generic signature: `class C<T extends T>`
        let tv = JType::TypeVar {
            owner: JTypeVarOwner::Class(obj_ty),
            index: 0,
            name: "T".into(),
        };
        cls.type_params.push(JTypeParam {
            name: "T".into(),
            bounds: vec![tv.clone()],
        });
        let mut m = MethodAst::new(
            MethodId(0),
            MethodKind::Instance,
            AccessFlags::PUBLIC,
            tv.clone(),
        );
        m.body.stmts.push(Stmt::Return(Some(Expr::new(
            ExprKind::Cast {
                ty: tv,
                e: Box::new(Expr::new(ExprKind::Lit(Literal::Null), JType::Null, None)),
            },
            JType::class(obj_ty),
            None,
        ))));
        cls.members.push(MemberAst::Method(m));
        let unit = UnitAst::new(ClassId(0), vec![cls]);
        let no_ref = |_: MethodId| None;
        let mut unit_fuel = Fuel::new(100_000);
        let cx = JavaUnitCx::new(&prog, &unit, &no_ref, &mut unit_fuel);
        let Some(cls_ref) = unit.class(ClassId(0)) else {
            panic!("class missing");
        };
        let Some(m_ref) = cls_ref.method(MethodId(0)) else {
            panic!("method missing");
        };
        let mut tasks = Vec::new();
        let mut fuel = Fuel::new(100_000);
        let res = lower::lower_method(&cx, cls_ref, m_ref, &mut tasks, &mut fuel);
        assert!(
            res.is_ok(),
            "cyclic TypeVar must not stack-overflow: {res:?}"
        );
    }

    #[test]
    fn synchronized_while_try_return_finally_break_does_not_panic() {
        // Valid Java: `synchronized (this) { while (true) { try { return; } finally { break; } } }`
        let prog = empty_program();
        let obj_ty = prog.object_type();
        let mut cls = ClassAst::new(ClassId(0), obj_ty, AccessFlags::PUBLIC);
        let mut m = MethodAst::new(
            MethodId(0),
            MethodKind::Instance,
            AccessFlags::PUBLIC,
            JType::VOID,
        );
        m.body.stmts.push(Stmt::Synchronized {
            lock: Expr::new(ExprKind::This, JType::class(obj_ty), None),
            body: vec![Stmt::While {
                label: None,
                cond: Expr::new(ExprKind::Lit(Literal::Bool(true)), JType::BOOLEAN, None),
                body: vec![Stmt::Try {
                    resources: Vec::new(),
                    body: vec![Stmt::Return(None)],
                    catches: Vec::new(),
                    finally: Some(vec![Stmt::Break(None)]),
                }],
            }],
        });
        cls.members.push(MemberAst::Method(m));
        let unit = UnitAst::new(ClassId(0), vec![cls]);
        let no_ref = |_: MethodId| None;
        let mut unit_fuel = Fuel::new(100_000);
        let cx = JavaUnitCx::new(&prog, &unit, &no_ref, &mut unit_fuel);
        let cls_ref = unit.class(ClassId(0)).unwrap();
        let m_ref = cls_ref.method(MethodId(0)).unwrap();
        let mut tasks = Vec::new();
        let mut fuel = Fuel::new(100_000);
        let res = lower::lower_method(&cx, cls_ref, m_ref, &mut tasks, &mut fuel);
        assert!(
            res.is_ok(),
            "run_cleanups must not panic on break inside finally under outer synchronized: {res:?}"
        );
    }

    #[test]
    fn deep_string_concat_returns_budget_without_stack_overflow() {
        let prog = empty_program();
        let str_ty = prog
            .symbols()
            .lookup_type("Ljava/lang/String;")
            .unwrap_or_else(|| prog.object_type());
        let str_jty = JType::class(str_ty);
        let mut cls = ClassAst::new(ClassId(0), prog.object_type(), AccessFlags::PUBLIC);
        let mut m = MethodAst::new(
            MethodId(0),
            MethodKind::Static,
            AccessFlags::PUBLIC | AccessFlags::STATIC,
            str_jty.clone(),
        );
        let mut expr = Expr::new(
            ExprKind::Lit(Literal::Str(dexrs_ast::JString::from_utf16(vec![
                b'a' as u16,
            ]))),
            str_jty.clone(),
            None,
        );
        // 5,000-deep left-nested `+` chain (previously overflowed stack even on small budget).
        for _ in 0..5_000 {
            expr = Expr::new(
                ExprKind::Binary {
                    op: JBinOp::Add,
                    l: Box::new(expr),
                    r: Box::new(Expr::new(
                        ExprKind::Lit(Literal::Str(dexrs_ast::JString::from_utf16(vec![
                            b'b' as u16,
                        ]))),
                        str_jty.clone(),
                        None,
                    )),
                },
                str_jty.clone(),
                None,
            );
        }
        m.body.stmts.push(Stmt::Return(Some(expr)));
        cls.members.push(MemberAst::Method(m));
        let unit = UnitAst::new(ClassId(0), vec![cls]);
        let no_ref = |_: MethodId| None;
        let mut unit_fuel = Fuel::new(100_000);
        let cx = JavaUnitCx::new(&prog, &unit, &no_ref, &mut unit_fuel);
        let cls_ref = unit.class(ClassId(0)).unwrap();
        let m_ref = cls_ref.method(MethodId(0)).unwrap();
        let mut tasks = Vec::new();
        let mut tight_fuel = Fuel::new(1_000);
        let res = lower::lower_method(&cx, cls_ref, m_ref, &mut tasks, &mut tight_fuel);
        assert!(matches!(res, Err(Unverified::Budget)));
    }

    #[test]
    fn empty_catch_clause_types_does_not_pop_enclosing_try() {
        let prog = empty_program();
        let obj_ty = prog.object_type();
        let mut cls = ClassAst::new(ClassId(0), obj_ty, AccessFlags::PUBLIC);
        let mut m = MethodAst::new(
            MethodId(0),
            MethodKind::Instance,
            AccessFlags::PUBLIC,
            JType::VOID,
        );
        let l0 = m
            .body
            .add_local(LocalDecl::var(JType::class(obj_ty)))
            .unwrap();
        // Outer `synchronized (this)` pushes a try scope; inner `try` with an empty-types
        // CatchClause pushes nothing and must NOT pop the enclosing synchronized try scope!
        m.body.stmts.push(Stmt::Synchronized {
            lock: Expr::new(ExprKind::This, JType::class(obj_ty), None),
            body: vec![
                Stmt::Try {
                    resources: Vec::new(),
                    body: Vec::new(),
                    catches: vec![CatchClause {
                        types: Vec::new(),
                        param: l0,
                        body: Vec::new(),
                    }],
                    finally: None,
                },
                Stmt::Throw(Expr::new(ExprKind::Lit(Literal::Null), JType::Null, None)),
            ],
        });
        cls.members.push(MemberAst::Method(m));
        let unit = UnitAst::new(ClassId(0), vec![cls]);
        let no_ref = |_: MethodId| None;
        let mut unit_fuel = Fuel::new(100_000);
        let cx = JavaUnitCx::new(&prog, &unit, &no_ref, &mut unit_fuel);
        let cls_ref = unit.class(ClassId(0)).unwrap();
        let m_ref = cls_ref.method(MethodId(0)).unwrap();
        let mut tasks = Vec::new();
        let mut fuel = Fuel::new(100_000);
        let lowered = lower::lower_method(&cx, cls_ref, m_ref, &mut tasks, &mut fuel).unwrap();
        // The `Throw` after the inner try must still be covered by the enclosing synchronized
        // monitor handler catch edge!
        let throw_blk = lowered
            .ir
            .blocks
            .iter()
            .find(|b| {
                matches!(b.term, Terminator::Throw(_)) && b.preds.iter().all(|p| !p.edge.is_catch())
            })
            .expect("throw block");
        assert!(
            !throw_blk.catches.is_empty(),
            "enclosing synchronized try scope must still cover Throw after empty-types CatchClause"
        );
    }

    #[test]
    fn try_with_resources_early_return_emits_close_call() {
        let fw = dexrs_decompile::embedded_framework().expect("embedded framework");
        let mut prog = Program::new();
        prog.set_framework(&fw).unwrap();
        prog.finish().unwrap();
        let obj_ty = prog.object_type();
        let ac_ty = prog
            .symbols()
            .lookup_type("Ljava/lang/AutoCloseable;")
            .unwrap();
        let mut cls = ClassAst::new(ClassId(0), obj_ty, AccessFlags::PUBLIC);
        let mut m = MethodAst::new(
            MethodId(0),
            MethodKind::Static,
            AccessFlags::PUBLIC | AccessFlags::STATIC,
            JType::INT,
        );
        let p_in = m
            .body
            .add_local(LocalDecl::param(JType::class(ac_ty)))
            .unwrap();
        let r_loc = m
            .body
            .add_local(LocalDecl::var(JType::class(ac_ty)))
            .unwrap();
        m.params.push(JParam {
            local: p_in,
            annotations: Vec::new(),
        });
        m.body.stmts.push(Stmt::Try {
            resources: vec![TryResource {
                local: r_loc,
                init: Some(Expr::new(ExprKind::Local(p_in), JType::class(ac_ty), None)),
            }],
            body: vec![Stmt::Return(Some(Expr::new(
                ExprKind::Lit(Literal::Int(7)),
                JType::INT,
                None,
            )))],
            catches: Vec::new(),
            finally: None,
        });
        cls.members.push(MemberAst::Method(m));
        let unit = UnitAst::new(ClassId(0), vec![cls]);
        let no_ref = |_: MethodId| None;
        let mut unit_fuel = Fuel::new(100_000);
        let cx = JavaUnitCx::new(&prog, &unit, &no_ref, &mut unit_fuel);
        let cls_ref = unit.class(ClassId(0)).unwrap();
        let m_ref = cls_ref.method(MethodId(0)).unwrap();
        let mut tasks = Vec::new();
        let mut fuel = Fuel::new(100_000);
        let lowered = lower::lower_method(&cx, cls_ref, m_ref, &mut tasks, &mut fuel).unwrap();
        // Verify a normal-path `close()` invoke exists before returning `7` (in addition to any
        // exception-path close).
        let close_calls = lowered
            .ir
            .insts
            .iter()
            .filter(|i| matches!(i.op, Op::Invoke { .. }))
            .count();
        assert!(
            close_calls >= 1,
            "early return inside try-with-resources must emit normal-exit close()"
        );
    }

    #[test]
    fn declared_synchronized_with_inner_sync_does_not_add_outer_monitor() {
        let prog = empty_program();
        let obj_ty = prog.object_type();
        // Build reference IR for `synchronized void f(Object other) { synchronized (other) {} }`:
        // entry has MonitorEnter(p1 = other), NOT MonitorEnter(p0 = this)!
        let mut irb = IrBuilder::new(MethodId(0), MethodMeta::default());
        let b0 = irb.new_block(CodeUnit(0));
        irb.set_entry(b0);
        let _p_this = irb.new_param(TypeHint::Exact(obj_ty));
        let p_other = irb.new_param(TypeHint::Exact(obj_ty));
        irb.push_inst(b0, Op::MonitorEnter { obj: p_other }, CodeUnit(0));
        irb.push_inst(b0, Op::MonitorExit { obj: p_other }, CodeUnit(1));
        irb.set_term(b0, Terminator::Return(None), Some(CodeUnit(2)));
        let ref_ir = irb.finish().unwrap();

        let mut cls = ClassAst::new(ClassId(0), obj_ty, AccessFlags::PUBLIC);
        let mut m = MethodAst::new(
            MethodId(0),
            MethodKind::Instance,
            AccessFlags::PUBLIC | AccessFlags::DECLARED_SYNCHRONIZED,
            JType::VOID,
        );
        let p_loc = m
            .body
            .add_local(LocalDecl::param(JType::class(obj_ty)))
            .unwrap();
        m.params.push(JParam {
            local: p_loc,
            annotations: Vec::new(),
        });
        m.body.stmts.push(Stmt::Synchronized {
            lock: Expr::new(ExprKind::Local(p_loc), JType::class(obj_ty), None),
            body: Vec::new(),
        });
        cls.members.push(MemberAst::Method(m));
        let unit = UnitAst::new(ClassId(0), vec![cls]);
        let get_ref = |mid: MethodId| (mid == MethodId(0)).then(|| ref_ir.clone());
        let mut unit_fuel = Fuel::new(100_000);
        let cx = JavaUnitCx::new(&prog, &unit, &get_ref, &mut unit_fuel);
        let cls_ref = unit.class(ClassId(0)).unwrap();
        let m_ref = cls_ref.method(MethodId(0)).unwrap();
        let mut tasks = Vec::new();
        let mut fuel = Fuel::new(100_000);
        let lowered = lower::lower_method(&cx, cls_ref, m_ref, &mut tasks, &mut fuel).unwrap();
        let mon_enters = lowered
            .ir
            .insts
            .iter()
            .filter(|i| matches!(i.op, Op::MonitorEnter { .. }))
            .count();
        assert_eq!(
            mon_enters, 1,
            "ACC_DECLARED_SYNCHRONIZED with inner synchronized(other) must emit only 1 MonitorEnter(other), not a spurious outer MonitorEnter(this)"
        );
    }

    #[test]
    fn hidden_default_ctor_synthesizes_from_decl_and_ignores_hidden_body_stmts() {
        let prog = empty_program();
        let obj_ty = prog.object_type();
        let mut cls = ClassAst::new(ClassId(0), obj_ty, AccessFlags::PUBLIC);
        let mut m = MethodAst::new(
            MethodId(0),
            MethodKind::Constructor,
            AccessFlags::PUBLIC | AccessFlags::CONSTRUCTOR,
            JType::VOID,
        );
        // Put a hidden `throw null;` inside `m.body.stmts`: `lower_default_ctor_from_decl` must
        // IGNORE hidden unprinted `m.body.stmts` and only emit `super(); return;`!
        m.body.stmts.push(Stmt::Throw(Expr::new(
            ExprKind::Lit(Literal::Null),
            JType::Null,
            None,
        )));
        cls.members.push(MemberAst::Method(m));
        let unit = UnitAst::new(ClassId(0), vec![cls]);
        let no_ref = |_: MethodId| None;
        let mut unit_fuel = Fuel::new(100_000);
        let cx = JavaUnitCx::new(&prog, &unit, &no_ref, &mut unit_fuel);
        let cls_ref = unit.class(ClassId(0)).unwrap();
        let m_ref = cls_ref.method(MethodId(0)).unwrap();
        let mut tasks = Vec::new();
        let mut fuel = Fuel::new(100_000);
        let lowered =
            lower::lower_default_ctor_from_decl(&cx, cls_ref, m_ref, &mut tasks, &mut fuel)
                .unwrap();
        assert!(
            !lowered
                .ir
                .blocks
                .iter()
                .any(|b| matches!(b.term, Terminator::Throw(_))),
            "regenerated default constructor must NOT read hidden unprinted m.body.stmts"
        );
    }

    #[test]
    fn sneaky_try_catch_wrapper_unwraps_without_catch_handler() {
        let prog = empty_program();
        let obj_ty = prog.object_type();
        let thr_ty = prog.throwable_type();
        let mut cls = ClassAst::new(ClassId(0), obj_ty, AccessFlags::PUBLIC);
        let mut m = MethodAst::new(
            MethodId(0),
            MethodKind::Static,
            AccessFlags::PUBLIC | AccessFlags::STATIC,
            JType::INT,
        );
        let exc_loc = m
            .body
            .add_local(LocalDecl::var(JType::class(thr_ty)))
            .unwrap();
        m.body.stmts.push(Stmt::Try {
            resources: Vec::new(),
            body: vec![Stmt::Return(Some(Expr::new(
                ExprKind::Lit(Literal::Int(42)),
                JType::INT,
                None,
            )))],
            catches: vec![CatchClause {
                types: vec![JType::class(thr_ty)],
                param: exc_loc,
                body: vec![Stmt::Throw(Expr::new(
                    ExprKind::SynthCall {
                        class: obj_ty,
                        name: "dexrs$sneaky".into(),
                        recv: None,
                        type_args: Vec::new(),
                        args: vec![Expr::new(
                            ExprKind::Local(exc_loc),
                            JType::class(thr_ty),
                            None,
                        )],
                    },
                    JType::class(thr_ty),
                    None,
                ))],
            }],
            finally: None,
        });
        cls.members.push(MemberAst::Method(m));
        let unit = UnitAst::new(ClassId(0), vec![cls]);
        let no_ref = |_: MethodId| None;
        let mut unit_fuel = Fuel::new(100_000);
        let cx = JavaUnitCx::new(&prog, &unit, &no_ref, &mut unit_fuel);
        let cls_ref = unit.class(ClassId(0)).unwrap();
        let m_ref = cls_ref.method(MethodId(0)).unwrap();
        let mut tasks = Vec::new();
        let mut fuel = Fuel::new(100_000);
        let lowered = lower::lower_method(&cx, cls_ref, m_ref, &mut tasks, &mut fuel).unwrap();
        assert!(
            lowered.ir.blocks.iter().all(|b| b.catches.is_empty()),
            "dexrs$sneaky try-catch wrapper must lower with zero catch handlers"
        );
    }

    #[test]
    fn framework_generic_call_return_in_ternary_emits_erasure_cast() {
        let fw = dexrs_decompile::embedded_framework().expect("embedded framework");
        let mut prog = Program::new();
        prog.set_framework(&fw).unwrap();
        prog.finish().unwrap();
        let syms = prog.symbols();
        let obj_ty = prog.object_type();
        let bundle_ty = syms.lookup_type("Landroid/os/Bundle;").unwrap();
        let parcel_ty = syms.lookup_type("Landroid/os/Parcel;").unwrap();
        let creator_ty = syms.lookup_type("Landroid/os/Parcelable$Creator;").unwrap();

        let mut cls = ClassAst::new(ClassId(0), obj_ty, AccessFlags::PUBLIC);
        let mut m = MethodAst::new(
            MethodId(0),
            MethodKind::Static,
            AccessFlags::PUBLIC | AccessFlags::STATIC,
            JType::class(bundle_ty),
        );
        let p_flag = m.body.add_local(LocalDecl::param(JType::BOOLEAN)).unwrap();
        let p_creator = m
            .body
            .add_local(LocalDecl::param(JType::generic(
                creator_ty,
                vec![dexrs_ast::JTypeArg::Type(JType::class(bundle_ty))],
            )))
            .unwrap();
        let p_parcel = m
            .body
            .add_local(LocalDecl::param(JType::class(parcel_ty)))
            .unwrap();
        for local in [p_flag, p_creator, p_parcel] {
            m.params.push(JParam {
                local,
                annotations: Vec::new(),
            });
        }
        // `return flag ? null : creator.createFromParcel(parcel);` where AST call node has erased
        // `Object` type (simulating `generic casts` stripping `(Bundle)`).
        let call_expr = Expr::new(
            ExprKind::ExternCall {
                class: creator_ty,
                name: "createFromParcel".into(),
                descriptor: "(Landroid/os/Parcel;)Ljava/lang/Object;".into(),
                kind: InvokeKind::Interface,
                recv: Some(Box::new(Expr::new(
                    ExprKind::Local(p_creator),
                    JType::class(creator_ty),
                    None,
                ))),
                type_args: Vec::new(),
                args: vec![Expr::new(
                    ExprKind::Local(p_parcel),
                    JType::class(parcel_ty),
                    None,
                )],
            },
            JType::class(obj_ty),
            None,
        );
        let cond_expr = Expr::new(
            ExprKind::Cond {
                c: Box::new(Expr::new(ExprKind::Local(p_flag), JType::BOOLEAN, None)),
                t: Box::new(Expr::new(ExprKind::Lit(Literal::Null), JType::Null, None)),
                e: Box::new(call_expr),
            },
            JType::class(bundle_ty),
            None,
        );
        m.body.stmts.push(Stmt::Return(Some(cond_expr)));
        cls.members.push(MemberAst::Method(m));
        let unit = UnitAst::new(ClassId(0), vec![cls]);
        let no_ref = |_: MethodId| None;
        let mut unit_fuel = Fuel::new(100_000);
        let cx = JavaUnitCx::new(&prog, &unit, &no_ref, &mut unit_fuel);
        let cls_ref = unit.class(ClassId(0)).unwrap();
        let m_ref = cls_ref.method(MethodId(0)).unwrap();
        let mut tasks = Vec::new();
        let mut fuel = Fuel::new(100_000);
        let lowered = lower::lower_method(&cx, cls_ref, m_ref, &mut tasks, &mut fuel).unwrap();
        assert!(
            lowered
                .ir
                .insts
                .iter()
                .any(|i| matches!(i.op, Op::CheckCast { ty, .. } if ty == bundle_ty)),
            "Parcelable.Creator<Bundle>.createFromParcel must emit implicit CheckCast(Bundle)"
        );
    }

    #[test]
    fn narrowed_bridge_param_emits_entry_check_cast() {
        let fw = dexrs_decompile::embedded_framework().expect("embedded framework");
        let path = dexrs_testkit::fixtures_dir().join("kotlin-coroutines.dex");
        let artifact = dexrs_container::Artifact::open(&path).unwrap();
        let entries = artifact.dex_entries().unwrap();
        let mut prog = Program::new();
        prog.set_framework(&fw).unwrap();
        for entry in &entries {
            let dex = entry.open().unwrap();
            prog.add_dex(&entry.to_string(), dex, dexrs_model::Role::Primary)
                .unwrap();
        }
        prog.finish().unwrap();
        let syms = prog.symbols();
        let obj_ty = prog.object_type();
        let str_ty = syms.lookup_type("Ljava/lang/String;").unwrap();
        // Pick any method in `syms` whose proto has a single `Ljava/lang/Object;` parameter.
        let mid = syms
            .method_ids()
            .find(|&id| {
                syms.get_method(id)
                    .and_then(|ms| syms.get_proto(ms.proto))
                    .is_some_and(|pr| pr.params.as_ref() == [obj_ty])
            })
            .expect("fixture should have a 1-arg Object method");

        let mut cls = ClassAst::new(ClassId(0), obj_ty, AccessFlags::PUBLIC);
        let mut m = MethodAst::new(
            mid,
            MethodKind::Instance,
            AccessFlags::PUBLIC | AccessFlags::BRIDGE,
            JType::VOID,
        );
        let p0 = m
            .body
            .add_local(LocalDecl::param(JType::class(str_ty)))
            .unwrap();
        m.params.push(JParam {
            local: p0,
            annotations: Vec::new(),
        });
        m.body.stmts.push(Stmt::Return(None));
        cls.members.push(MemberAst::Method(m));
        let unit = UnitAst::new(ClassId(0), vec![cls]);
        let no_ref = |_: MethodId| None;
        let mut unit_fuel = Fuel::new(100_000);
        let cx = JavaUnitCx::new(&prog, &unit, &no_ref, &mut unit_fuel);
        let cls_ref = unit.class(ClassId(0)).unwrap();
        let m_ref = cls_ref.method(mid).unwrap();
        let mut tasks = Vec::new();
        let mut fuel = Fuel::new(100_000);
        let lowered = lower::lower_method(&cx, cls_ref, m_ref, &mut tasks, &mut fuel).unwrap();
        assert!(
            lowered
                .ir
                .insts
                .iter()
                .any(|i| matches!(i.op, Op::CheckCast { ty, .. } if ty == str_ty)),
            "bridge method with narrowed String parameter for JVM Object param must emit entry CheckCast(String)"
        );
    }

    #[test]
    fn local_class_in_static_method_captures_outer_type_without_outer_field_collision() {
        let fw = dexrs_decompile::embedded_framework().expect("embedded framework");
        let path = dexrs_testkit::fixtures_dir().join("java-inner.dex");
        let artifact = dexrs_container::Artifact::open(&path).unwrap();
        let entries = artifact.dex_entries().unwrap();
        let mut prog = Program::new();
        prog.set_framework(&fw).unwrap();
        for entry in &entries {
            let dex = entry.open().unwrap();
            prog.add_dex(&entry.to_string(), dex, dexrs_model::Role::Primary)
                .unwrap();
        }
        prog.finish().unwrap();
        let syms = prog.symbols();
        // Find any inner class with an instance field of its outer class type.
        let (outer_ty, inner_ty, cap_fid) = syms
            .field_ids()
            .find_map(|fid| {
                let fs = syms.get_field(fid)?;
                let (cd, idx) = prog.field_def(fid)?;
                let fd = cd.fields.get(idx)?;
                if fd.is_static || fs.class == fs.ty {
                    return None;
                }
                prog.class(fs.ty)?;
                Some((fs.ty, fs.class, fid))
            })
            .expect("java-inner should have an instance field pointing to another program class");

        // Outer class has a STATIC method that declares local class `inner_cls` via `Stmt::LocalClass`.
        let outer_cid = ClassId(100);
        let inner_cid = ClassId(101);
        let mut outer_cls = ClassAst::new(outer_cid, outer_ty, AccessFlags::PUBLIC);
        let mut static_m = MethodAst::new(
            MethodId(0),
            MethodKind::Static,
            AccessFlags::PUBLIC | AccessFlags::STATIC,
            JType::VOID,
        );
        let p_outer = static_m
            .body
            .add_local(LocalDecl::param(JType::class(outer_ty)))
            .unwrap();
        static_m.params.push(JParam {
            local: p_outer,
            annotations: Vec::new(),
        });
        static_m.body.stmts.push(Stmt::LocalClass(inner_cid));
        outer_cls.members.push(MemberAst::Method(static_m));

        // Inner local class has a hidden `InnerClassField` of type `outer_ty` and a method reading
        // it via `LocalRole::Captured(p_outer)`.
        let mut inner_cls = ClassAst::new(inner_cid, inner_ty, AccessFlags::FINAL);
        let mut cap_field = FieldAst::new(
            cap_fid,
            AccessFlags::FINAL | AccessFlags::SYNTHETIC,
            JType::class(outer_ty),
        );
        cap_field.hidden = Some(dexrs_ast::HiddenReason::new(HideKind::InnerClassField));
        inner_cls.members.push(MemberAst::Field(cap_field));

        let mut run_m = MethodAst::new(
            MethodId(1),
            MethodKind::Instance,
            AccessFlags::PUBLIC,
            JType::class(outer_ty),
        );
        let mut cap_decl = LocalDecl::var(JType::class(outer_ty));
        cap_decl.role = dexrs_ast::LocalRole::Captured(p_outer);
        let cap_local = run_m.body.add_local(cap_decl).unwrap();
        run_m.body.stmts.push(Stmt::Return(Some(Expr::new(
            ExprKind::Local(cap_local),
            JType::class(outer_ty),
            None,
        ))));
        inner_cls.members.push(MemberAst::Method(run_m));

        let unit = UnitAst::new(outer_cid, vec![outer_cls, inner_cls]);
        let no_ref = |_: MethodId| None;
        let mut unit_fuel = Fuel::new(100_000);
        let cx = JavaUnitCx::new(&prog, &unit, &no_ref, &mut unit_fuel);
        assert!(
            !cx.outer_field.contains_key(&inner_cid),
            "local class declared in a static method must NOT classify captured outer-type field as outer_field"
        );
        let inner_ref = unit.class(inner_cid).unwrap();
        let run_ref = inner_ref.method(MethodId(1)).unwrap();
        let mut tasks = Vec::new();
        let mut fuel = Fuel::new(100_000);
        let lowered = lower::lower_method(&cx, inner_ref, run_ref, &mut tasks, &mut fuel).unwrap();
        assert!(
            lowered
                .ir
                .insts
                .iter()
                .any(|i| matches!(i.op, Op::InstanceGet { field, .. } if field == cap_fid)),
            "captured outer-type local in static-method local class must lower to InstanceGet of capture field"
        );
    }

    #[test]
    fn direct_ancestor_outer_this_falls_back_to_hidden_inner_field() {
        let fw = dexrs_decompile::embedded_framework().expect("embedded framework");
        let path = dexrs_testkit::fixtures_dir().join("java-inner.dex");
        let artifact = dexrs_container::Artifact::open(&path).unwrap();
        let entries = artifact.dex_entries().unwrap();
        let mut prog = Program::new();
        prog.set_framework(&fw).unwrap();
        for entry in &entries {
            let dex = entry.open().unwrap();
            prog.add_dex(&entry.to_string(), dex, dexrs_model::Role::Primary)
                .unwrap();
        }
        prog.finish().unwrap();
        let syms = prog.symbols();
        let (grand_ty, leaf_ty, encl_fid) = syms
            .field_ids()
            .find_map(|fid| {
                let fs = syms.get_field(fid)?;
                let (cd, idx) = prog.field_def(fid)?;
                let fd = cd.fields.get(idx)?;
                if fd.is_static || fs.class == fs.ty {
                    return None;
                }
                prog.class(fs.ty)?;
                Some((fs.ty, fs.class, fid))
            })
            .expect("java-inner should have an instance field");

        let leaf_cid = ClassId(200);
        let mut leaf_cls = ClassAst::new(leaf_cid, leaf_ty, AccessFlags::FINAL);
        let mut encl_field = FieldAst::new(
            encl_fid,
            AccessFlags::FINAL | AccessFlags::SYNTHETIC,
            JType::class(grand_ty),
        );
        encl_field.hidden = Some(dexrs_ast::HiddenReason::new(HideKind::InnerClassField));
        leaf_cls.members.push(MemberAst::Field(encl_field));

        let mut get_outer = MethodAst::new(
            MethodId(2),
            MethodKind::Instance,
            AccessFlags::PUBLIC,
            JType::class(grand_ty),
        );
        get_outer.body.stmts.push(Stmt::Return(Some(Expr::new(
            ExprKind::OuterThis(grand_ty),
            JType::class(grand_ty),
            None,
        ))));
        leaf_cls.members.push(MemberAst::Method(get_outer));

        let unit = UnitAst::new(leaf_cid, vec![leaf_cls]);
        let no_ref = |_: MethodId| None;
        let mut unit_fuel = Fuel::new(100_000);
        let cx = JavaUnitCx::new(&prog, &unit, &no_ref, &mut unit_fuel);
        let leaf_ref = unit.class(leaf_cid).unwrap();
        let m_ref = leaf_ref.method(MethodId(2)).unwrap();
        let mut tasks = Vec::new();
        let mut fuel = Fuel::new(100_000);
        let lowered = lower::lower_method(&cx, leaf_ref, m_ref, &mut tasks, &mut fuel).unwrap();
        assert!(
            lowered
                .ir
                .insts
                .iter()
                .any(|i| matches!(i.op, Op::InstanceGet { field, .. } if field == encl_fid)),
            "OuterThis(grand_ty) without outer_field chain must fall back to direct hidden InnerClassField"
        );
    }
}
