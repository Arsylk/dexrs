//! Types a cast to `T?` stands for where `T` is needed (`docs/KOTLIN.md` §3.3).
//!
//! The class file holds an erased read and a `check-cast B`, which lets `null` through. Printed
//! as `r.value as B?` it does not fit a slot of type `B`, and `as B` would add a null check the
//! original does not have. The source had neither: the read's type came from a generic
//! declaration, for which kotlinc writes the cast itself, without a check. So where `B` is
//! required, the declaration is given its type:
//!
//! - **a member declared with a type parameter of its class** ([`type_read`]): when the
//!   receiver's own type fixes the parameter (`class LoadCards : UseCase<Id, Cards>`), the cast
//!   goes; else the receiver names it, `(r as Result.Ok<B>).value`. The same at the declaration
//!   of a `val` the slot reads ([`rewrite_stmts`]);
//! - **a lambda parameter** typed `Any?` and only read under a cast to `B` takes the type `B`,
//!   the variable of a `for` loop too, over `iterable as Iterable<B>` ([`retype_locals`]).
//!   Neither has a check of its own. One typed `B?` is typed `B` likewise.
//!
//! A local compared with `null` keeps its type. A `var` whose initialiser is non-null and which
//! is assigned a nullable value later is declared `T?`.

use std::collections::{BTreeMap, BTreeSet};

use dexrs_ast::{
    Body, ElvisDefault, Expr, ExprKind, JType, JTypeArg, KFlags, KLocal, KNull, KType, KTypeArg,
    Literal, LocalDecl, LocalId, LocalRole, MethodAst, PropRef, Stmt, WhenCond,
};
use dexrs_idioms::{Scope, UnitFacts, walk};
use dexrs_ir::{Fuel, InvokeTarget};
use dexrs_model::{MethodId, Program, TypeId};

use super::flow::{BodyStability, Env};
use super::kty::Null;
use super::legalise::{
    ExprCtx, LEG_DEPTH, class_captures_local, declare_nullable, is_pure_sibling_arg,
    rewrite_stmt_exprs, visit_expr_mut, wrap_not_null,
};
use super::typing::{Cx, Retypes};
use crate::km::{KmClass, KmClassifier, KmType, KmTypeProjection, KmVariance};
use crate::metadata::KotlinMetadata;
use crate::pass::metadata::km_ast::kotlin_class_to_jvm;
use crate::plan::{KotlinPlanned, KotlinProgram, MemberDecl, MemberDeclKind, RuntimeRole};

/// The supertypes the search for a type argument visits at most.
const MAX_SUPERS: usize = 64;

/// A member declared with a type parameter of its class.
struct Generic {
    /// The class.
    owner: TypeId,
    /// How many type parameters it has.
    arity: usize,
    /// Which one the member's type is.
    at: usize,
    /// Whether a parameter of the member mentions a type parameter: a receiver type that leaves
    /// one out (`*`) could not be passed anything there.
    takes: bool,
}

/// The member of `class` (`owner`) whose declared type is `ty`, if that is a type parameter of
/// `class`, without `?`.
fn generic(owner: TypeId, class: &KmClass, ty: &KmType) -> Option<Generic> {
    if ty.is_nullable() || ty.flexible_type_upper_bound.is_some() {
        return None;
    }
    let KmClassifier::TypeParameter(id) = ty.classifier else {
        return None;
    };
    let at = class.type_parameters.iter().position(|p| p.id == id)?;
    Some(Generic {
        owner,
        arity: class.type_parameters.len(),
        at,
        takes: false,
    })
}

fn mentions_type_param(t: &KmType, depth: usize) -> bool {
    depth > 16
        || matches!(t.classifier, KmClassifier::TypeParameter(_))
        || t.arguments.iter().any(|a| {
            matches!(a, KmTypeProjection::Type { type_, .. } if mentions_type_param(type_, depth + 1))
        })
}

fn declared_by(cx: &Cx<'_, '_>, kp: &KotlinProgram, m: MethodId) -> Option<Generic> {
    let Some(decl) = kp.decl_of_method(m) else {
        return mapped_member(cx, m);
    };
    let MemberDecl { class: id, kind } = decl;
    let KotlinMetadata::Class(class) = &kp.metadata(id)?.metadata else {
        return None;
    };
    let owner = cx.program().get_class_by_id(id)?.ty;
    match kind {
        MemberDeclKind::Function(_) => {
            let f = kp.index().function(decl)?;
            let mut d = generic(owner, class, &f.return_type)?;
            let values = f.value_parameters.iter().map(|p| &p.type_);
            d.takes = f
                .receiver_parameter_type
                .iter()
                .chain(values)
                .any(|t| mentions_type_param(t, 0));
            Some(d)
        }
        MemberDeclKind::Getter(_) => generic(owner, class, &kp.index().property(decl)?.return_type),
        _ => None,
    }
}

/// The members of the mapped collection types (`docs/KOTLIN.md` §5.3) that return a type
/// parameter of theirs as it is.
fn mapped_member(cx: &Cx<'_, '_>, m: MethodId) -> Option<Generic> {
    let s = cx.program().symbols();
    let sym = s.get_method(m)?;
    let (arity, at) = match (s.type_desc(sym.class), s.get_string(sym.name)?) {
        ("Ljava/util/Iterator;", "next")
        | ("Ljava/util/ListIterator;", "next" | "previous")
        | ("Ljava/util/List;", "get") => (1, 0),
        ("Ljava/util/Map$Entry;", "getKey") => (2, 0),
        ("Ljava/util/Map$Entry;", "getValue") => (2, 1),
        _ => return None,
    };
    Some(Generic {
        owner: sym.class,
        arity,
        at,
        takes: false,
    })
}

/// The receiver and the declaration of member read `e`, and whether the receiver may take a
/// check: no argument is evaluated between it and the read.
fn member_read<'e>(
    cx: &Cx<'_, '_>,
    kp: &KotlinProgram,
    e: &'e mut Expr,
) -> Option<(&'e mut Expr, Generic, bool)> {
    match &mut e.kind {
        ExprKind::PropertyRead {
            recv: Some(r),
            prop: PropRef::Kotlin(pid),
        } => {
            let KotlinMetadata::Class(class) = &kp.metadata(pid.class)?.metadata else {
                return None;
            };
            let ty = &class.properties.get(pid.index as usize)?.return_type;
            let owner = cx.program().get_class_by_id(pid.class)?.ty;
            Some((r, generic(owner, class, ty)?, true))
        }
        ExprKind::PropertyRead {
            recv: Some(r),
            prop: PropRef::JavaGetter { get, .. },
        } => Some((r, declared_by(cx, kp, *get)?, true)),
        ExprKind::Call {
            recv: Some(r),
            target: InvokeTarget::Method(m),
            args,
            ..
        } => {
            let movable = args.iter().all(is_pure_sibling_arg);
            Some((r, declared_by(cx, kp, *m)?, movable))
        }
        ExprKind::KCall(kc) if !kc.composable && kc.default.is_none() => {
            let decl = declared_by(cx, kp, kc.target)?;
            let movable = !kc.suspend && kc.args.iter().all(|a| is_pure_sibling_arg(&a.value));
            Some((kc.recv.as_mut()?, decl, movable))
        }
        _ => None,
    }
}

/// The receiver type `C<*, B, *>` that gives the member `d` the type `target`.
fn receiver_type(d: &Generic, target: &JType) -> JType {
    let args = (0..d.arity)
        .map(|i| {
            if i == d.at {
                JTypeArg::Type(target.clone())
            } else {
                JTypeArg::Any
            }
        })
        .collect();
    JType::Class {
        ty: d.owner,
        args,
        outer: None,
    }
}

/// Whether the Kotlin type of receiver `recv` gives type parameter `d.at` of class `d.owner` a
/// non-null type of class `target`, so that kotlinc types the read without help.
fn receiver_gives(
    cx: &Cx<'_, '_>,
    kp: &KotlinProgram,
    recv: &Expr,
    d: &Generic,
    target: &JType,
) -> bool {
    let program = cx.program();
    // What the declaration of the receiver writes: the expression's own type can be the class
    // the call names.
    let mut class = recv.ty.class_id();
    let property = match &recv.kind {
        ExprKind::PropertyRead {
            prop: PropRef::Kotlin(pid),
            ..
        } => kp.metadata(pid.class).and_then(|m| match &m.metadata {
            KotlinMetadata::Class(c) => c.properties.get(pid.index as usize),
            _ => None,
        }),
        ExprKind::Field { field, .. } => {
            class = program
                .symbols()
                .get_field(*field)
                .filter(|f| program.symbols().type_desc(f.ty).starts_with('L'))
                .map(|f| f.ty);
            kp.decl_of_field(*field)
                .and_then(|d| kp.index().property(d))
        }
        _ => None,
    };
    if let Some(KmType {
        classifier: KmClassifier::Class(name),
        arguments,
        ..
    }) = property.map(|p| &p.return_type)
    {
        class = program.symbols().lookup_type(&kotlin_class_to_jvm(name).0);
        if class == Some(d.owner) {
            return matches!(
                arguments.get(d.at),
                Some(KmTypeProjection::Type { type_, .. })
                    if names_class(program, kp, type_, target)
            );
        }
    }
    if let ExprKind::Local(l) = recv.kind {
        let ty = cx.locals.get(l.index()).and_then(|x| x.kotlin.as_ref());
        if let Some(KType { ty, args, .. }) = ty.map(|k| &k.ty) {
            class = ty.class_id();
            if class == Some(d.owner) {
                return matches!(
                    args.get(d.at),
                    Some(KTypeArg::Type(t) | KTypeArg::Out(t))
                        if !t.nullable
                            && !t.flexible
                            && t.ty.class_id().is_some()
                            && t.ty.class_id() == target.class_id()
                );
            }
        }
    }
    class.is_some_and(|class| {
        class != d.owner
            && argument_of(program, kp, class, d.owner, d.at)
                .is_some_and(|t| names_class(program, kp, t, target))
    })
}

/// The type class `from` gives type parameter `at` of its supertype `to`, when it depends on
/// no type parameter of `from`.
fn argument_of<'k>(
    program: &Program<'_>,
    kp: &'k KotlinProgram,
    from: TypeId,
    to: TypeId,
    at: usize,
) -> Option<&'k KmType> {
    let class_of = |t: TypeId| {
        let m = program
            .class_id(t)
            .and_then(|c| kp.metadata(c))
            .or_else(|| kp.library().metadata(t))?;
        match &m.metadata {
            KotlinMetadata::Class(c) => Some(&**c),
            _ => None,
        }
    };
    // Each supertype with the path of supertype clauses that leads to it.
    let mut seen: BTreeSet<TypeId> = BTreeSet::from([from]);
    let mut open: Vec<(TypeId, Vec<&KmType>)> = vec![(from, Vec::new())];
    while let Some((t, path)) = open.pop() {
        for clause in class_of(t).map_or(&[][..], |c| &c.supertypes) {
            let KmClassifier::Class(name) = &clause.classifier else {
                continue;
            };
            let Some(sup) = program.symbols().lookup_type(&kotlin_class_to_jvm(name).0) else {
                continue;
            };
            let mut path = path.clone();
            path.push(clause);
            if sup != to {
                if seen.len() < MAX_SUPERS && seen.insert(sup) {
                    open.push((sup, path));
                }
                continue;
            }
            // Back down the path while the argument is a type parameter of the class that
            // writes the clause.
            let mut at = at;
            while let Some(clause) = path.pop() {
                let Some(KmTypeProjection::Type { type_, .. }) = clause.arguments.get(at) else {
                    return None;
                };
                let KmClassifier::TypeParameter(id) = type_.classifier else {
                    return Some(type_);
                };
                if type_.is_nullable() {
                    return None;
                }
                // The class the clause is in: the one the previous clause names.
                let writer = match path.last().map(|c| &c.classifier) {
                    Some(KmClassifier::Class(n)) => {
                        program.symbols().lookup_type(&kotlin_class_to_jvm(n).0)?
                    }
                    _ => return None,
                };
                at = class_of(writer)?
                    .type_parameters
                    .iter()
                    .position(|p| p.id == id)?;
            }
            return None;
        }
    }
    None
}

/// Whether `t` is non-null and erases to `target`.
fn names_class(program: &Program<'_>, kp: &KotlinProgram, t: &KmType, target: &JType) -> bool {
    let Some(target) = target.class_id() else {
        return false;
    };
    if t.is_nullable() || t.flexible_type_upper_bound.is_some() {
        return false;
    }
    let KmClassifier::Class(name) = &t.classifier else {
        return false;
    };
    if name.starts_with("kotlin/Function") {
        return kp.runtime().role_of_type(target) == Some(RuntimeRole::FunctionFamily);
    }
    let s = program.symbols();
    let desc = match name.as_str() {
        "kotlin/Boolean" => "Ljava/lang/Boolean;".to_owned(),
        "kotlin/Byte" => "Ljava/lang/Byte;".to_owned(),
        "kotlin/Short" => "Ljava/lang/Short;".to_owned(),
        "kotlin/Char" => "Ljava/lang/Character;".to_owned(),
        "kotlin/Int" => "Ljava/lang/Integer;".to_owned(),
        "kotlin/Long" => "Ljava/lang/Long;".to_owned(),
        "kotlin/Float" => "Ljava/lang/Float;".to_owned(),
        "kotlin/Double" => "Ljava/lang/Double;".to_owned(),
        _ => kotlin_class_to_jvm(name).0,
    };
    s.lookup_type(&desc) == Some(target)
}

/// Gives receiver `r` the type `want`: a raw cast to that class takes its type arguments,
/// anything else is cast.
fn cast_receiver(cx: &Cx<'_, '_>, r: &mut Expr, want: JType, env: &Env) {
    let mut at: &mut Expr = r;
    while let ExprKind::NotNull(_) = at.kind {
        let ExprKind::NotNull(inner) = &mut at.kind else {
            return;
        };
        at = inner;
    }
    if let ExprKind::Cast { ty, .. } | ExprKind::NotNullCast { ty, .. } = &mut at.kind {
        let raw = matches!(&*ty, JType::Class { args, .. }
            if args.iter().all(|a| matches!(a, JTypeArg::Any)));
        if raw && ty.class_id() == want.class_id() {
            *ty = want.clone();
            at.ty = want;
            return;
        }
    }
    // The read dereferences the receiver right after the cast, so the check of `!!`, or of
    // `as C<B>` on a platform value, throws where the read would.
    if cx.ty(r, env).null == Null::Nullable {
        wrap_not_null(cx, r);
    }
    let prov = r.prov;
    let inner = Box::new(std::mem::replace(r, Expr::lit(Literal::Null, JType::Null)));
    *r = Expr::new(
        ExprKind::NotNullCast {
            ty: want.clone(),
            e: inner,
        },
        want,
        prov,
    );
}

/// Gives the read in `r.member as B?`, whose member is declared with a type parameter of its
/// class, the type `B`, and drops the cast. Whether it did.
pub(super) fn type_read(cx: &Cx<'_, '_>, e: &mut Expr, env: &Env) -> bool {
    let ExprKind::Cast {
        ty: target,
        e: read,
    } = &mut e.kind
    else {
        return false;
    };
    // A box is unboxed where a primitive is needed: `!!` does there (`legalise`, `unbox`).
    let boxed = target
        .class_id()
        .is_some_and(|t| cx.known.unboxed(t).is_some());
    if boxed || !matches!(target, JType::Class { .. } | JType::Array(_)) {
        return false;
    }
    let Some(kp) = cx.kotlin_program() else {
        return false;
    };
    let Some((recv, decl, movable)) = member_read(cx, kp, read) else {
        return false;
    };
    if !receiver_gives(cx, kp, recv, &decl, target) {
        let own = matches!(
            recv.kind,
            ExprKind::This
                | ExprKind::OuterThis(_)
                | ExprKind::Super
                | ExprKind::OuterSuper(_)
                | ExprKind::ObjectRef(_)
        );
        let consumes = kp_variance(cx, kp, &decl) == Some(KmVariance::In);
        if own || !movable || consumes || decl.takes {
            return false;
        }
        cast_receiver(cx, recv, receiver_type(&decl, target), env);
    }
    read.ty = target.clone();
    let read = std::mem::replace(&mut **read, Expr::lit(Literal::Null, JType::Null));
    *e = read;
    cx.clear_memo();
    true
}

/// The declared variance of the type parameter `d` names, for a class with metadata.
fn kp_variance(cx: &Cx<'_, '_>, kp: &KotlinProgram, d: &Generic) -> Option<KmVariance> {
    let class = cx.program().class_id(d.owner)?;
    match &kp.metadata(class)?.metadata {
        KotlinMetadata::Class(c) => c.type_parameters.get(d.at).map(|p| p.variance),
        _ => None,
    }
}

/// The locals `stmts` tests against `null` (`==`, `?.`, `?:`, `when`).
pub(super) fn null_tested(stmts: &[Stmt]) -> Option<BTreeSet<LocalId>> {
    let mut out = BTreeSet::new();
    let local = |e: &Expr| match e.kind {
        ExprKind::Local(l) => Some(l),
        _ => None,
    };
    let walked = walk::for_each_expr(stmts, &mut |e| match &e.kind {
        ExprKind::Binary { l, r, .. } => {
            if matches!(r.kind, ExprKind::Lit(Literal::Null)) {
                out.extend(local(l));
            }
            if matches!(l.kind, ExprKind::Lit(Literal::Null)) {
                out.extend(local(r));
            }
        }
        ExprKind::SafeCall { recv, .. } => out.extend(local(recv)),
        ExprKind::Elvis { value, default } => {
            out.extend(local(value));
            if let ElvisDefault::Expr(d) = &**default {
                out.extend(local(d));
            }
        }
        ExprKind::When(w) => {
            let null = w
                .arms
                .iter()
                .flat_map(|a| &a.conds)
                .any(|c| matches!(c, WhenCond::Null));
            if let (true, Some(s)) = (null, &w.subject) {
                out.extend(local(&s.e));
                out.extend(s.binding);
            }
        }
        _ => {}
    });
    (!walked.truncated).then_some(out)
}

/// Types the reads that initialise the locals [`Cx::want_non_null`] named.
pub(super) fn rewrite_stmts(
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
        if let Stmt::Declare {
            local,
            init: Some(init),
        } = s
        {
            if cx.is_non_null_wanted(*local) {
                if type_read(cx, init, env) {
                    changed = true;
                } else if let ExprKind::Cast { ty, e } = &init.kind {
                    if let ExprKind::Local(l) = e.kind {
                        cx.want_type(l, ty);
                    }
                }
            }
        }
        let (c, norm) =
            rewrite_stmt_exprs(cx, s, env, mutated, depth + 1, rewrite_expr, rewrite_stmts);
        changed |= c;
        can_complete &= norm;
    }
    (changed, can_complete)
}

fn rewrite_expr(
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
    let mut changed = visit_expr_mut(cx, e, env, mutated, depth + 1, rewrite_expr, rewrite_stmts);
    // The dereference row's `!!` of a `val` whose initialiser is now typed.
    if let ExprKind::NotNull(x) = &mut e.kind {
        if matches!(x.kind, ExprKind::Local(l) if cx.is_non_null_wanted(l))
            && cx.ty(x, env).null != Null::Nullable
        {
            *e = std::mem::replace(&mut **x, Expr::lit(Literal::Null, JType::Null));
            cx.clear_memo();
            changed = true;
        }
    }
    changed
}

/// What declares a local without an initialiser of its own.
enum Binder {
    /// A lambda, whose parameter prints with its type.
    Lambda,
    /// A `for` loop over an `Iterable`.
    Loop,
}

/// Changes the types of locals `r` asks for, where the module's rules allow it. Whether it
/// changed any. The method's own parameters it leaves alone and adds to `params`, for
/// [`type_raw_override`].
pub(super) fn retype_locals(
    body: &mut Body,
    r: &Retypes,
    stability: &BodyStability,
    scope: &Scope<'_>,
    params: &mut BTreeMap<LocalId, JType>,
    fuel: &mut Fuel,
) -> bool {
    let assigned = |l: LocalId| {
        stability
            .any_assigned
            .get(l.index())
            .copied()
            .unwrap_or(true)
    };
    let mut changed = false;
    if !r.nullable.is_empty() {
        // `l as T` that relied on the initialiser's type would now check for `null`.
        let mut relied: BTreeSet<LocalId> = BTreeSet::new();
        let walked = walk::for_each_expr(&body.stmts, &mut |e| {
            if let ExprKind::NotNullCast { e: x, .. } = &e.kind {
                if let ExprKind::Local(l) = x.kind {
                    relied.insert(l);
                }
            }
        });
        for &l in r.nullable.iter().filter(|l| !relied.contains(l)) {
            if walked.truncated {
                break;
            }
            if let Some(k) = body.local_mut(l).and_then(|d| d.kotlin.as_mut()) {
                changed |= declare_nullable(k);
            }
        }
    }

    let binders = binders(&body.stmts, &body.locals, scope);
    let mut wanted: BTreeMap<LocalId, JType> = BTreeMap::new();
    let is_param = |l: LocalId| {
        body.locals
            .get(l.index())
            .is_some_and(|d| d.role == LocalRole::Param)
    };
    for (&l, ty) in &r.casts {
        if let (true, Some(ty)) = (binders.contains_key(&l) || is_param(l), ty) {
            wanted.insert(l, ty.clone());
        }
    }
    for &l in &r.non_null {
        if let (true, Some(d)) = (binders.contains_key(&l), body.locals.get(l.index())) {
            wanted.entry(l).or_insert_with(|| d.ty.clone());
        }
    }
    if wanted.is_empty() {
        return changed;
    }
    let Some(tested) = null_tested(&body.stmts) else {
        return changed;
    };
    wanted.retain(|&l, ty| {
        let boxed = ty
            .class_id()
            .is_some_and(|t| super::kty::Known::of(scope.program()).unboxed(t).is_some());
        matches!(ty, JType::Class { .. } | JType::Array(_))
            && !boxed
            && !assigned(l)
            && !tested.contains(&l)
            && fuel.consume(body.locals.len() as u64).is_ok()
            && reads_as(
                &body.stmts,
                l,
                ty,
                body.locals.get(l.index()).map(|d| &d.ty),
            )
    });
    wanted.retain(|l, ty| {
        let bound = binders.contains_key(l);
        if !bound {
            params.insert(*l, ty.clone());
        }
        bound
    });
    if wanted.is_empty() {
        return changed;
    }
    type_reads(body, &wanted);
    type_loops(body, &wanted, scope);
    true
}

/// Declares each local of `wanted`, read under casts to the type it has there, with that type,
/// and drops the casts.
fn type_reads(body: &mut Body, wanted: &BTreeMap<LocalId, JType>) {
    for (&l, ty) in wanted {
        if let Some(d) = body.locals.get_mut(l.index()) {
            d.ty = ty.clone();
            d.kotlin = Some(KLocal {
                ty: KType::not_null(ty.clone()),
                null: KNull::NotNull,
                explicit_type: d.kotlin.as_ref().is_some_and(|k| k.explicit_type),
            });
        }
    }
    let _ = walk::rewrite_exprs(&mut body.stmts, |e| {
        let of = |x: &Expr| match x.kind {
            ExprKind::Local(l) => wanted.get(&l),
            _ => None,
        };
        match &mut e.kind {
            ExprKind::Cast { e: x, .. } | ExprKind::NotNull(x) if of(x).is_some() => {
                *e = std::mem::replace(&mut **x, Expr::lit(Literal::Null, JType::Null));
                true
            }
            ExprKind::Local(l) => match wanted.get(l) {
                Some(ty) if e.ty != *ty => {
                    e.ty = ty.clone();
                    true
                }
                _ => false,
            },
            _ => false,
        }
    });
}

/// Reads the iterables of the loops over a local of `wanted` as `Iterable`s of its type.
fn type_loops(body: &mut Body, wanted: &BTreeMap<LocalId, JType>, scope: &Scope<'_>) {
    let iterable = scope
        .program()
        .symbols()
        .lookup_type("Ljava/lang/Iterable;");
    let _ = walk::rewrite_stmt_lists(&mut body.stmts, |list| {
        let mut hit = false;
        for s in list {
            let Some((var, iter)) = loop_of(s, 0) else {
                continue;
            };
            let (Some(elem), Some(iterable)) = (wanted.get(&var), iterable) else {
                continue;
            };
            let ty = JType::Class {
                ty: iterable,
                args: vec![JTypeArg::Type(elem.clone())],
                outer: None,
            };
            let inner = std::mem::replace(iter, Expr::lit(Literal::Null, JType::Null));
            let prov = inner.prov;
            *iter = Expr::new(
                ExprKind::NotNullCast {
                    ty: ty.clone(),
                    e: Box::new(inner),
                },
                ty,
                prov,
            );
            hit = true;
        }
        hit
    });
}

/// Types the parameter `types` names of `m`, an override in a class without metadata, by naming
/// the type argument of the raw interface that declares it:
/// `object : FlowCollector<Any?> { override suspend fun emit(value: Any?) }`, whose body only
/// reads `value as B`, is a `FlowCollector<B>` whose `emit` takes a `B` (the inliner erased it).
/// kotlinc's bridge makes the cast. `only_method` says that `m` is the class's one method.
/// Whether it did.
pub(super) fn type_raw_override(
    interfaces: &mut [JType],
    only_method: bool,
    m: &mut MethodAst,
    types: &BTreeMap<LocalId, JType>,
    facts: &UnitFacts<'_>,
) -> bool {
    let s = facts.program.symbols();
    let Some(kp) = facts
        .plan
        .kotlin()
        .and_then(|k| k.as_any().downcast_ref::<KotlinPlanned>())
        .map(|p| &p.program)
    else {
        return false;
    };
    let Some(k) = m.kotlin.as_deref_mut() else {
        return false;
    };
    if !only_method || !k.modifiers.flags.contains(KFlags::OVERRIDE) || k.receiver.is_some() {
        return false;
    }
    let (Some((&local, ty)), 1) = (types.iter().next(), types.len()) else {
        return false;
    };
    let Some(at) = k.params.iter().position(|p| p.local == local) else {
        return false;
    };
    let sym = s.method(m.id);
    let (name, descriptor) = (s.get_string(sym.name), s.proto_descriptor(sym.proto));
    for i in interfaces {
        let JType::Class {
            ty: id,
            args,
            outer: None,
        } = i
        else {
            continue;
        };
        if !args.is_empty() {
            continue;
        }
        let class = facts
            .program
            .class_id(*id)
            .and_then(|c| kp.metadata(c))
            .or_else(|| kp.library().metadata(*id));
        let Some(KotlinMetadata::Class(class)) = class.map(|c| &c.metadata) else {
            continue;
        };
        // One type parameter, which only this parameter of the function uses.
        let [param] = class.type_parameters.as_slice() else {
            continue;
        };
        let Some(f) = class.functions.iter().find(|f| {
            f.signature
                .as_ref()
                .is_some_and(|x| Some(x.name.as_str()) == name && x.descriptor == descriptor)
        }) else {
            continue;
        };
        let is_bare = |t: &KmType| {
            matches!(t.classifier, KmClassifier::TypeParameter(id) if id == param.id)
                && !t.is_nullable()
        };
        let mut others = f
            .value_parameters
            .iter()
            .enumerate()
            .filter(|&(i, _)| i != at)
            .map(|(_, p)| &p.type_)
            .chain([&f.return_type]);
        if !f
            .value_parameters
            .get(at)
            .is_some_and(|p| is_bare(&p.type_))
            || others.any(|t| mentions_type_param(t, 0))
        {
            continue;
        }
        *args = vec![JTypeArg::Type(ty.clone())];
        if let Some(p) = k.params.get_mut(at) {
            p.ty = KType::not_null(ty.clone());
        }
        type_reads(&mut m.body, types);
        return true;
    }
    false
}

/// The variable and iterable of `for` loop `s`, labels aside.
fn loop_of(s: &mut Stmt, depth: usize) -> Option<(LocalId, &mut Expr)> {
    match s {
        Stmt::Labeled { stmt, .. } if depth < LEG_DEPTH => loop_of(stmt, depth + 1),
        Stmt::ForEach { var, iter, .. } => Some((*var, iter)),
        _ => None,
    }
}

/// The typed parameters of lambdas whose function type is not known to take `null`, and the
/// variables of loops over an `Iterable`.
fn binders(stmts: &[Stmt], locals: &[LocalDecl], scope: &Scope<'_>) -> BTreeMap<LocalId, Binder> {
    let mut out: BTreeMap<LocalId, Binder> = BTreeMap::new();
    let mut refused: BTreeSet<LocalId> = BTreeSet::new();
    let walked = walk::for_each_expr(stmts, &mut |e| match &e.kind {
        ExprKind::KLambda(l) => {
            for p in l.params.iter().filter(|p| p.typed && !p.it) {
                out.insert(p.local, Binder::Lambda);
            }
        }
        ExprKind::Call {
            target: InvokeTarget::Method(m),
            args,
            ..
        }
        | ExprKind::New {
            ctor: Some(m),
            args,
            ..
        } => {
            for (i, a) in args.iter().enumerate() {
                refuse_nullable(scope, *m, i, a, &mut refused);
            }
        }
        ExprKind::KCall(kc) => {
            for a in &kc.args {
                refuse_nullable(scope, kc.target, a.param as usize, &a.value, &mut refused);
            }
        }
        ExprKind::KNew(n) => {
            for a in &n.args {
                refuse_nullable(scope, n.ctor, a.param as usize, &a.value, &mut refused);
            }
        }
        _ => {}
    });
    let loops = walk::for_each_stmt(stmts, &mut |s| {
        if let Stmt::ForEach { var, iter, .. } = s {
            let array = matches!(iter.ty, JType::Array(_))
                || matches!(iter.kind, ExprKind::Local(l)
                    if locals.get(l.index()).is_some_and(|d| matches!(d.ty, JType::Array(_))));
            if !array {
                out.insert(*var, Binder::Loop);
            }
        }
    });
    if walked.truncated || loops.truncated {
        return BTreeMap::new();
    }
    out.retain(|l, b| !(matches!(b, Binder::Lambda) && refused.contains(l)));
    out
}

/// Notes the parameters of lambda `arg` that parameter `at` of `callee` declares with a nullable type: a
/// lambda with a non-null one is no value of that function type.
fn refuse_nullable(
    scope: &Scope<'_>,
    callee: MethodId,
    at: usize,
    arg: &Expr,
    refused: &mut BTreeSet<LocalId>,
) {
    let ExprKind::KLambda(lambda) = &arg.kind else {
        return;
    };
    let Some(kp) = scope
        .facts()
        .plan
        .kotlin()
        .and_then(|k| k.as_any().downcast_ref::<KotlinPlanned>())
        .map(|p| &p.program)
    else {
        return;
    };
    let Some(decl) = kp.decl_of_method(callee) else {
        return;
    };
    let params = match decl.kind {
        MemberDeclKind::Function(_) => kp.index().function(decl).map(|f| &f.value_parameters),
        MemberDeclKind::Constructor(i) => kp.metadata(decl.class).and_then(|x| match &x.metadata {
            KotlinMetadata::Class(k) => k.constructors.get(i as usize).map(|k| &k.value_parameters),
            _ => None,
        }),
        _ => None,
    };
    let Some(ty) = params.and_then(|p| p.get(at)).map(|p| &p.type_) else {
        return;
    };
    for (param, arg) in lambda.params.iter().zip(&ty.arguments) {
        if matches!(arg, KmTypeProjection::Type { type_, .. } if type_.is_nullable()) {
            refused.insert(param.local);
        }
    }
}

/// Whether every read of `l`, declared with type `own`, is as a `ty`: under a cast to it, or
/// bare when that is its own type; and no class body reads it.
fn reads_as(stmts: &[Stmt], l: LocalId, ty: &JType, own: Option<&JType>) -> bool {
    let is_l = |x: &Expr| matches!(x.kind, ExprKind::Local(x) if x == l);
    let mut reads = 0usize;
    let mut cast = 0usize;
    let mut captured = false;
    let exprs = walk::for_each_expr(stmts, &mut |e| match &e.kind {
        ExprKind::Local(x) if *x == l => reads += 1,
        ExprKind::Cast { ty: t, e: x } if is_l(x) && t == ty => cast += 1,
        ExprKind::New {
            body: Some(class), ..
        } if class_captures_local(*class, l) => captured = true,
        _ => {}
    });
    let classes = walk::for_each_stmt(stmts, &mut |s| {
        if matches!(s, Stmt::LocalClass(c) if class_captures_local(*c, l)) {
            captured = true;
        }
    });
    !captured
        && !exprs.truncated
        && !classes.truncated
        && (cast == reads || own.is_some_and(|t| t.class_id() == ty.class_id()))
}
