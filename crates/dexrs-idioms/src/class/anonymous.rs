//! Anonymous classes (`docs/DECOMPILE.md` §8): `new Outer$K(args)` where `Outer$K` has an
//! `InnerClass` annotation without a name (whatever its flags: kotlinc marks lambda classes
//! made in static code `static`) or an `EnclosingMethod` annotation without an `InnerClass`
//! one, and one creation site, becomes `new Super(args) { body }` at that site.
//!
//! **Conditions.** The class is not `ACC_ENUM` and its superclass is not an enum (an enum
//! constant's body is the enums pass's); it is created at exactly one site of the unit and
//! referred to by nothing else of the unit (no variable, cast or other expression names
//! it, since an anonymous class has no name in Java), nor by its own code (no creation of
//! itself, as a Kotlin coroutine lambda's `create` makes, no cast, variable, field or
//! return of its type); it has one constructor, structured, whose body is its superclass
//! constructor call alone with the constructor's parameters as arguments in order, among
//! which constants may stand (kotlinc's lambda classes pass their arity themselves:
//! `super(1)`, so a Kotlin lambda class prints `new Super(1) { .. }`); casts that only
//! repair a static type do not count; the inner-classes pass has already dropped the outer
//! instance and the captures, which then map to effectively final locals or `Outer.this`;
//! and every reference to it lies in the unit.
//!
//! **Rewrite.** The creation names the superclass (or the one interface, for a class
//! extending `Object`) with the superclass constructor and its arguments, and carries the
//! class as its body. The class and its constructor are hidden as an anonymous class
//! ([`HideKind::Anonymous`]) absorbed by the method holding the site: they print there. A
//! local class declaration the inner-classes pass made for it (an anonymous class with
//! captures) is removed with its comment.

#![allow(
    clippy::many_single_char_names,
    reason = "short names for the class, method, field and expression of a pattern"
)]

use dexrs_ast::{
    Expr, ExprKind, HiddenReason, HideKind, JClassKind, JType, MemberAst, MemberKey, Stmt, UnitAst,
};
use dexrs_ir::Fuel;
use std::collections::{BTreeMap, BTreeSet};

use dexrs_model::{ClassId, MethodId, TypeId};

use super::util::{self, Owner};
use super::{ClassPass, Log};
use crate::facts::UnitFacts;
use crate::plan::RefKey;
use crate::walk;

/// The anonymous-classes pass.
pub(crate) struct Anonymous;

/// The registered value.
pub(crate) static ANONYMOUS: Anonymous = Anonymous;

/// What the creation of one anonymous class becomes.
#[derive(Debug)]
struct Placement {
    id: ClassId,
    ctor: MethodId,
    /// The type written after `new`.
    written: JType,
    /// The superclass constructor.
    super_ctor: Option<MethodId>,
    /// For each argument of the superclass call: the creation argument it is, or a
    /// constant.
    args: Vec<SuperArg>,
    /// The enclosing instance of the superclass: a creation argument or `T.this`.
    outer: Option<OuterArg>,
    /// The code holding the site.
    owner: Owner,
}

/// One argument of the superclass call.
#[derive(Debug, Clone)]
enum SuperArg {
    /// The creation argument at this position.
    Param(usize),
    /// A constant the constructor passes itself (kotlinc's lambda arity).
    Const(Expr),
}

#[derive(Debug, Clone, Copy)]
enum OuterArg {
    /// The creation argument at this position.
    Arg(usize),
    /// `T.this`.
    This(TypeId),
}

impl ClassPass for Anonymous {
    const NAME: &'static str = "anonymous classes";

    fn apply(
        &self,
        unit: &mut UnitAst,
        facts: &UnitFacts<'_>,
        fuel: &mut Fuel,
        log: &mut Log,
    ) -> bool {
        let candidates: Vec<usize> = unit
            .classes
            .iter()
            .enumerate()
            .filter(|(_, c)| c.hidden.is_none() && util::is_anonymous(facts, c.ty))
            .map(|(i, _)| i)
            .collect();
        if candidates.is_empty() {
            return false;
        }
        // The candidates, and the walks that remove the local class declarations of the
        // placed ones: one per method holding sites, linear in the unit together.
        let work = u64::try_from(candidates.len())
            .unwrap_or(u64::MAX)
            .saturating_add(util::unit_size(unit));
        if fuel.consume(work).is_err() {
            return false;
        }
        let uses = util::TypeUses::new(unit, facts);
        let (news, complete) = util::news_by_type(unit);
        let mut plans: BTreeMap<MethodId, Placement> = BTreeMap::new();
        for ci in candidates {
            let Some(c) = unit.classes.get(ci) else {
                continue;
            };
            let key = MemberKey::Class(c.id);
            let r = if complete && uses.complete {
                plan(unit, facts, ci, &uses, &news)
            } else {
                Err("code too deep to search")
            };
            match r {
                Ok(p) => {
                    plans.insert(p.ctor, p);
                }
                Err(why) => log.skipped(Self::NAME, key, why),
            }
        }
        let mut placed: BTreeSet<MethodId> = BTreeSet::new();
        let guard = util::guarded(unit, facts, fuel, |unit, exclude, _| {
            let kept: BTreeMap<MethodId, &Placement> = plans
                .iter()
                .filter(|(_, p)| !exclude.contains(&p.owner.key()))
                .map(|(k, p)| (*k, p))
                .collect();
            placed = place_all(unit, &kept);
            let gone: Vec<(Owner, ClassId)> = placed
                .iter()
                .filter_map(|x| kept.get(x).map(|p| (p.owner, p.id)))
                .collect();
            undeclare(unit, &gone);
            !placed.is_empty()
        });
        // A run the guard undid placed nothing.
        if guard.gave_up {
            placed.clear();
        }
        let failed = |p: &Placement| guard.gave_up || guard.left.contains(&p.owner.key());
        let w = util::Where::new(unit);
        for p in plans.values() {
            if placed.contains(&p.ctor) {
                let by = match p.owner {
                    Owner::Method(m) => Some(MemberKey::Method(m)),
                    Owner::Field(f) | Owner::Constant(f) => Some(MemberKey::Field(f)),
                    Owner::Synth(..) => None,
                };
                let reason = |by: Option<MemberKey>| match by {
                    Some(k) => HiddenReason::absorbed(HideKind::Anonymous, k),
                    None => HiddenReason::new(HideKind::Anonymous),
                };
                w.hide(unit, MemberKey::Class(p.id), reason(by));
                w.hide(
                    unit,
                    MemberKey::Method(p.ctor),
                    reason(Some(MemberKey::Class(p.id))),
                );
                log.fired(Self::NAME, MemberKey::Class(p.id), "anonymous class placed");
            } else if failed(p) {
                log.skipped(
                    Self::NAME,
                    MemberKey::Class(p.id),
                    "placed class fails the type check",
                );
            } else {
                log.skipped(
                    Self::NAME,
                    MemberKey::Class(p.id),
                    "creation site not found",
                );
            }
        }
        guard.changed
    }
}

/// Proves the conditions for the anonymous class at `ci`.
fn plan(
    unit: &UnitAst,
    facts: &UnitFacts<'_>,
    ci: usize,
    uses: &util::TypeUses,
    news: &util::News,
) -> Result<Placement, &'static str> {
    let c = unit.classes.get(ci).ok_or("no class")?;
    if c.kind != JClassKind::Class {
        return Err("not a plain class");
    }
    let def = facts.program.class(c.ty).ok_or("not defined")?;
    if def.access.is_enum()
        || def
            .superclass
            .and_then(|s| facts.program.class_decl(s))
            .is_some_and(|d| d.class_access.is_enum())
    {
        return Err("enum constant body");
    }
    if !facts.all_refs_in_unit(RefKey::Class(c.ty)) {
        return Err("named by another unit");
    }
    let ctors: Vec<_> = util::ctors(c).collect();
    let [x] = ctors.as_slice() else {
        return Err("not one constructor");
    };
    if !util::has_code(x) {
        return Err("constructor not structured");
    }
    let stmts: Vec<&Stmt> = x
        .body
        .stmts
        .iter()
        .filter(|s| !matches!(s, Stmt::Comment(_) | Stmt::Return(None)))
        .collect();
    let [
        Stmt::CtorCall {
            kind: dexrs_ast::CtorKind::Super,
            outer,
            ctor,
            args,
            ..
        },
    ] = stmts.as_slice()
    else {
        return Err("constructor does more than call its superclass");
    };
    // The superclass call passes the parameters through, in order, and may add constants
    // (kotlinc's lambda classes pass their arity themselves: `super(1)`), which have no
    // effect, so evaluating them at the creation site among the arguments changes nothing.
    let mut positions = Vec::new();
    let mut super_args = Vec::new();
    for a in args {
        if matches!(util::strip_repairs(a).kind, ExprKind::Lit(_)) {
            super_args.push(SuperArg::Const(a.clone()));
            continue;
        }
        let l =
            walk::as_local(util::strip_repairs(a)).ok_or("superclass argument is no parameter")?;
        let p = util::param_index(x, l).ok_or("superclass argument is no parameter")?;
        positions.push(p);
        super_args.push(SuperArg::Param(p));
    }
    if !positions.is_sorted() || positions.windows(2).any(|w| w.first() == w.get(1)) {
        return Err("superclass arguments out of order");
    }
    let outer = match outer.as_ref().map(|o| &util::strip_repairs(o).kind) {
        None => None,
        Some(ExprKind::OuterThis(t)) => Some(OuterArg::This(*t)),
        Some(ExprKind::Local(l)) => Some(OuterArg::Arg(
            util::param_index(x, *l).ok_or("enclosing instance is no parameter")?,
        )),
        Some(_) => return Err("enclosing instance of the superclass"),
    };
    if let Some(OuterArg::Arg(p)) = outer {
        if positions.contains(&p) {
            return Err("enclosing instance also an argument");
        }
    }
    let used = positions.len() + usize::from(matches!(outer, Some(OuterArg::Arg(_))));
    if used != x.params.len() {
        return Err("constructor parameter not passed to the superclass");
    }
    // The type written after `new`.
    let object = facts.program.object_type();
    let written = match (&c.superclass, c.interfaces.as_slice()) {
        (Some(s), [i]) if s.class_id() == Some(object) => i.clone(),
        (Some(s), []) => s.clone(),
        (None, [i]) => i.clone(),
        _ => return Err("superclass and interfaces"),
    };
    // One creation site, and nothing else names the class.
    let sites: Vec<Owner> = news
        .get(&c.ty)
        .map(Vec::as_slice)
        .unwrap_or_default()
        .iter()
        .filter(|(oc, _, k)| *oc != ci && *k == Some(x.id))
        .map(|(_, o, _)| *o)
        .collect();
    let [owner] = sites.as_slice() else {
        return Err("not created at one site");
    };
    // An anonymous class has no name its own code could use: it must not create itself (a
    // Kotlin coroutine lambda's `create`), cast to its own type or declare anything of it.
    if names_itself(c, x.id) {
        return Err("its own code names it");
    }
    let named = uses.exprs(c.ty).iter().filter(|(oc, _)| *oc != ci).count();
    if named > 1 {
        return Err("named by an expression other than its creation");
    }
    // No declaration names it either.
    if uses.named_by_declarations(unit, facts, ci, c.ty) {
        return Err("a declaration has its type");
    }
    Ok(Placement {
        id: c.id,
        ctor: x.id,
        written,
        super_ctor: *ctor,
        args: super_args,
        outer,
        owner: *owner,
    })
}

/// Whether the code or declarations of class `c` (whose constructor is `ctor`) name its own
/// type other than through `this`: a creation, a cast, an `instanceof`, a class literal, an
/// array, a method reference, or a field, return, parameter or variable of that type. A walk
/// too deep to finish counts as naming it.
fn names_itself(c: &dexrs_ast::ClassAst, ctor: MethodId) -> bool {
    let own = |t: &JType| util::type_mentions(t, c.ty);
    let mut hit = false;
    let mut look = |e: &Expr| {
        hit |= match &e.kind {
            ExprKind::New { ctor: k, ty, .. } => *k == Some(ctor) || own(ty),
            ExprKind::Cast { ty, .. }
            | ExprKind::InstanceOf { ty, .. }
            | ExprKind::ClassLit(ty)
            | ExprKind::NewArray { ty, .. } => own(ty),
            ExprKind::MethodRef { qualifier, .. } => {
                matches!(qualifier, dexrs_ast::JRefQualifier::Type(t) if own(t))
            }
            _ => false,
        };
    };
    for m in &c.members {
        match m {
            MemberAst::Method(x) => {
                if own(&x.ret) || x.body.locals.iter().any(|d| own(&d.ty)) {
                    return true;
                }
                if walk::for_each_expr(&x.body.stmts, &mut look).truncated {
                    return true;
                }
            }
            MemberAst::Field(f) => {
                if own(&f.ty) {
                    return true;
                }
                if let Some(init) = &f.init {
                    if walk::for_each_expr_in(init, &mut look).truncated {
                        return true;
                    }
                }
            }
            MemberAst::Synth(_) | MemberAst::Class(_) => {}
        }
    }
    hit
}

/// Removes the local class declarations of the classes `gone` lists, each with the code
/// holding its site (the inner-classes pass declares an anonymous class with captures where
/// they are in scope), and the comments that came with them: one walk per method and one
/// over the classes, whatever their number.
fn undeclare(unit: &mut UnitAst, gone: &[(Owner, ClassId)]) {
    let mut by_method: BTreeMap<MethodId, BTreeSet<ClassId>> = BTreeMap::new();
    let mut ids: BTreeSet<ClassId> = BTreeSet::new();
    for (owner, id) in gone {
        ids.insert(*id);
        if let Owner::Method(m) = owner {
            by_method.entry(*m).or_default().insert(*id);
        }
    }
    if ids.is_empty() {
        return;
    }
    for c in &mut unit.classes {
        for member in &mut c.members {
            let MemberAst::Method(x) = member else {
                continue;
            };
            let Some(set) = by_method.get(&x.id) else {
                continue;
            };
            walk::rewrite_stmt_lists(&mut x.body.stmts, |list| {
                let n = list.len();
                list.retain(|s| !matches!(s, Stmt::LocalClass(k) if set.contains(k)));
                n != list.len()
            });
        }
        if ids.contains(&c.id) {
            c.comments
                .retain(|t| &**t != super::inner::ANONYMOUS_AS_LOCAL);
        }
    }
}

/// Rewrites the creation site of every placement in one walk; returns the constructors whose
/// site it found.
fn place_all(unit: &mut UnitAst, plans: &BTreeMap<MethodId, &Placement>) -> BTreeSet<MethodId> {
    let mut done: BTreeSet<MethodId> = BTreeSet::new();
    if plans.is_empty() {
        return done;
    }
    util::rewrite_unit_exprs(unit, &mut |_, owner, e| {
        let ExprKind::New {
            ctor,
            args,
            outer,
            body,
            ty,
        } = &mut e.kind
        else {
            return false;
        };
        let Some(p) = ctor.and_then(|k| plans.get(&k)) else {
            return false;
        };
        if owner != p.owner || body.is_some() || outer.is_some() || done.contains(&p.ctor) {
            return false;
        }
        let all = std::mem::take(args);
        let new_outer = match p.outer {
            None => None,
            Some(OuterArg::This(t)) => Some(Box::new(util::outer_this(t))),
            Some(OuterArg::Arg(i)) => all.get(i).cloned().map(Box::new),
        };
        *args = p
            .args
            .iter()
            .filter_map(|a| match a {
                SuperArg::Param(i) => all.get(*i).cloned(),
                SuperArg::Const(e) => Some(e.clone()),
            })
            .collect();
        *outer = new_outer;
        *ctor = p.super_ctor;
        *body = Some(p.id);
        *ty = p.written.clone();
        done.insert(p.ctor);
        true
    });
    done
}
