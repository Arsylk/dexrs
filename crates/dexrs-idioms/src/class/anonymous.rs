//! Anonymous classes (`docs/DECOMPILE.md` §8): `new Outer$K(args)` where `Outer$K` has an
//! `InnerClass` annotation without a name (whatever its flags: kotlinc marks lambda classes
//! made in static code `static`) or an `EnclosingMethod` annotation without an `InnerClass`
//! one, and one creation site, becomes `new Super(args) { body }` at that site.
//!
//! **Conditions.** The class is not `ACC_ENUM` and its superclass is not an enum (an enum
//! constant's body is the enums pass's); it is created at exactly one site of the unit and
//! named by nothing else (an anonymous class has no name in Java), nor by its own code (no
//! creation of itself, as a Kotlin coroutine lambda's `create` makes, no cast, variable,
//! field or return of its type); it has one constructor, structured, whose body is its
//! superclass constructor call with the constructor's parameters as arguments in order,
//! among which constants may stand (kotlinc's lambda classes pass their arity themselves:
//! `super(1)`, so a Kotlin lambda class prints `new Super(1) { .. }`), followed by nothing
//! or by stores that become field initialisers of the body ([`initialisers`]); casts that
//! only repair a static type do not count; the inner-classes pass has already dropped the
//! outer instance and the captures, which then map to effectively final locals or
//! enclosing instances; and every reference to it lies in the unit.
//!
//! "Named by nothing else": no declaration names it (a field, a method's return type or
//! parameter, a supertype, of this unit or another; a dropped outer-instance field of a
//! class nested in it does not count), and every expression naming it outside its own code
//! is its creation, a variable that only holds it (javac and d8 type such a variable by the
//! class itself; it takes the type written after `new`), or a member access through one of
//! those that resolves to the same member from the written type ([`Seen`]). Kotlin coroutine
//! machinery ([`util::is_coroutine_machinery`]) keeps the conditions as they were before
//! (Phase 4 reconstructs those classes) and its note says what it is.
//!
//! **Rewrite.** The creation names the superclass (or the one interface, for a class
//! extending `Object`) with the superclass constructor and its arguments, and carries the
//! class as its body. The class and its constructor are hidden as an anonymous class
//! ([`HideKind::Anonymous`]) absorbed by the method holding the site: they print there. A
//! local class declaration the inner-classes pass made for it (an anonymous class with
//! captures) is removed with its comment. The variables that held it take the written
//! type, and the constructor's stores become the fields' initialisers.
//!
//! **Notes.** A class the pass leaves alone carries the note [`super::ANONYMOUS_NOTE`] with
//! the reason (the inner-classes pass's reason when the constructor still stores captures),
//! which finish turns into the comment of the place it gives the class.

#![allow(
    clippy::many_single_char_names,
    reason = "short names for the class, method, field and expression of a pattern"
)]

use dexrs_ast::{
    Expr, ExprKind, HiddenReason, HideKind, JClassKind, JType, LocalId, MemberAst, MemberKey, Stmt,
    UnitAst,
};
use dexrs_ir::Fuel;
use std::collections::{BTreeMap, BTreeSet, HashMap};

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
    /// The variables typed as the class, which take the written type.
    retype: Vec<(MethodId, LocalId)>,
    /// The constructor's stores after its superclass call, in order, which become field
    /// initialisers.
    inits: Vec<(dexrs_model::FieldId, Expr)>,
    /// The constructor parameters nothing reads: the creation's arguments there go, when
    /// they are pure.
    ignored: Vec<usize>,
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
        let mine: BTreeSet<ClassId> = unit.classes.iter().map(|c| c.id).collect();
        // Each candidate is proved on its own, then the uses of all those that need them
        // read in one walk over the code naming them ([`retypes`]).
        let mut proved: Vec<(usize, Result<Planned, &'static str>)> = Vec::new();
        for ci in candidates {
            let r = if complete && uses.complete && uses.decls_complete {
                plan(unit, facts, ci, &uses, &news, &mine)
            } else {
                Err("code too deep to search")
            };
            proved.push((ci, r));
        }
        let seen: Vec<&Uses> = proved
            .iter()
            .filter_map(|(_, r)| r.as_ref().ok().and_then(|p| p.uses.as_ref()))
            .collect();
        let mut held = retypes(unit, facts, &seen);
        let mut plans: BTreeMap<MethodId, Placement> = BTreeMap::new();
        // The reasons of the refusals, noted on their classes after the walk.
        let mut refused: Vec<(usize, &'static str)> = Vec::new();
        for (ci, r) in proved {
            let Some(c) = unit.classes.get(ci) else {
                continue;
            };
            let key = MemberKey::Class(c.id);
            let r = r.and_then(|mut p| {
                if p.uses.is_some() {
                    p.placement.retype = held.remove(&c.ty).unwrap_or(Err("no uses read"))?;
                }
                Ok(p.placement)
            });
            match r {
                Ok(p) => {
                    plans.insert(p.ctor, p);
                }
                Err(why) => {
                    log.skipped(Self::NAME, key, why);
                    refused.push((ci, why));
                }
            }
        }
        let mut placed: BTreeSet<MethodId> = BTreeSet::new();
        let mut impure: BTreeSet<MethodId> = BTreeSet::new();
        // The anonymous classes placed in a constructor store's value, and the field whose
        // initialiser the value became.
        let mut moved: HashMap<ClassId, dexrs_model::FieldId> = HashMap::new();
        // Skip `util::guarded` (and its full-unit `UnitAst::clone`) when there is nothing to place.
        let guard = if plans.is_empty() {
            let _ = fuel.consume(util::unit_size(unit));
            util::Guarded::default()
        } else {
            util::guarded(unit, facts, fuel, |unit, exclude, _| {
                let kept: BTreeMap<MethodId, &Placement> = plans
                    .iter()
                    .filter(|(_, p)| !exclude.contains(&p.owner.key()))
                    .map(|(k, p)| (*k, p))
                    .collect();
                placed = place_all(unit, &kept, facts.plan.known(), &mut impure);
                moved.clear();
                let mut by_id: HashMap<ClassId, usize> = HashMap::with_capacity(unit.classes.len());
                for (ci, c) in unit.classes.iter().enumerate() {
                    by_id.entry(c.id).or_insert(ci);
                }
                retype_all(unit, &placed, &kept, &by_id);
                for x in &placed {
                    if let Some(p) = kept.get(x) {
                        for (b, f) in initialise(unit, p, &by_id) {
                            moved.entry(b).or_insert(f);
                        }
                    }
                }
                let gone: Vec<(Owner, ClassId)> = placed
                    .iter()
                    .filter_map(|x| kept.get(x).map(|p| (p.owner, p.id)))
                    .collect();
                undeclare(unit, &gone);
                !placed.is_empty()
            })
        };
        // A run the guard undid placed nothing.
        if guard.gave_up {
            placed.clear();
        }
        let failed = |p: &Placement| guard.gave_up || guard.left.contains(&p.owner.key());
        let w = util::Where::new(unit);
        let mut by_id: HashMap<ClassId, usize> = HashMap::with_capacity(unit.classes.len());
        for (ci, c) in unit.classes.iter().enumerate() {
            by_id.entry(c.id).or_insert(ci);
        }
        for p in plans.values() {
            if placed.contains(&p.ctor) {
                // A creation in a constructor store's value moved into the field's
                // initialiser with it.
                let into = moved.get(&p.id).copied();
                let by = match (into, p.owner) {
                    (Some(f), _) | (None, Owner::Field(f) | Owner::Constant(f)) => {
                        Some(MemberKey::Field(f))
                    }
                    (None, Owner::Method(m)) => Some(MemberKey::Method(m)),
                    (None, Owner::NamedConstants(_) | Owner::Synth(..)) => None,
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
                if let Some(c) = by_id.get(&p.id).and_then(|&ci| unit.classes.get_mut(ci)) {
                    super::clear_note(c, super::ANONYMOUS_NOTE);
                    super::clear_note(c, super::CAPTURES_NOTE);
                }
            } else {
                let why = if failed(p) {
                    "placed class fails the type check"
                } else if impure.contains(&p.ctor) {
                    "an argument its constructor ignores has an effect"
                } else {
                    "creation site not found"
                };
                log.skipped(Self::NAME, MemberKey::Class(p.id), why);
                if let Some(&ci) = by_id.get(&p.id) {
                    refused.push((ci, why));
                }
            }
        }
        // A run that ran out of fuel changes nothing, its notes included.
        if !fuel.is_exhausted() {
            for (ci, why) in refused {
                let coroutine = unit
                    .classes
                    .get(ci)
                    .is_some_and(|c| util::is_coroutine_machinery(facts, c.ty));
                if let Some(c) = unit.classes.get_mut(ci) {
                    note_refusal(c, why, coroutine);
                }
            }
        }
        guard.changed
    }
}

/// Notes on class `c` why the pass left it alone ([`super::ANONYMOUS_NOTE`]), for the
/// comment of the place finish gives it: a constructor that still stores its outer instance
/// or captures gives the inner-classes pass's reason for keeping them, and Kotlin coroutine
/// machinery (`coroutine`) says so, being Phase 4's. An enum constant's body is the enums
/// pass's, and gets none.
fn note_refusal(c: &mut dexrs_ast::ClassAst, why: &'static str, coroutine: bool) {
    if why == ENUM_BODY {
        return;
    }
    let text = match super::note(c, super::CAPTURES_NOTE) {
        _ if coroutine => COROUTINE.to_owned(),
        Some(inner) if CAPTURE_SHAPES.contains(&why) => format!("captures kept, {inner}"),
        _ => why.to_owned(),
    };
    super::set_note(c, super::ANONYMOUS_NOTE, &text);
}

/// The note of a Kotlin coroutine class the pass leaves alone.
const COROUTINE: &str = "Kotlin coroutine machinery, left for the Kotlin printer";

/// The refusal of an enum constant's body.
const ENUM_BODY: &str = "enum constant body";

/// The refusals a constructor that still stores its outer instance or captures causes.
const CAPTURE_SHAPES: &[&str] = &[
    "constructor does more than call its superclass",
    "constructor parameter not passed to the superclass",
    "constructor stores a value reading a variable",
];

/// Proves the conditions for the anonymous class at `ci`.
fn plan(
    unit: &UnitAst,
    facts: &UnitFacts<'_>,
    ci: usize,
    uses: &util::TypeUses,
    news: &util::News,
    mine: &BTreeSet<ClassId>,
) -> Result<Planned, &'static str> {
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
        return Err(ENUM_BODY);
    }
    if !facts.all_refs_in_unit(RefKey::Class(c.ty)) {
        return Err("named by another unit");
    }
    if uses.named_through(c.ty) {
        return Err("a class nested in it is named elsewhere");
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
    let coroutine = util::is_coroutine_machinery(facts, c.ty);
    let [
        Stmt::CtorCall {
            kind: dexrs_ast::CtorKind::Super,
            outer,
            ctor,
            args,
            ..
        },
        rest @ ..,
    ] = stmts.as_slice()
    else {
        return Err("constructor does more than call its superclass");
    };
    // Stores after the superclass call become field initialisers of the body.
    let inits = if rest.is_empty() {
        Vec::new()
    } else if coroutine {
        return Err("constructor does more than call its superclass");
    } else {
        initialisers(c, rest)?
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
    // The parameters the constructor neither passes to its superclass nor reads (R8 drops
    // an unread `this$0` field and keeps the parameter): the creation's arguments for them
    // go, each pure (`this`, a variable, a literal), so that nothing they did is lost.
    let mut ignored: Vec<usize> = Vec::new();
    for (i, p) in x.params.iter().enumerate() {
        let passed = positions.contains(&i) || matches!(outer, Some(OuterArg::Arg(o)) if o == i);
        if passed {
            continue;
        }
        if coroutine || reads_local(&x.body.stmts, p.local) {
            return Err("constructor parameter not passed to the superclass");
        }
        ignored.push(i);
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
    // Kotlin coroutine machinery is Phase 4's: decided as before, and noted as such.
    let reads = if coroutine {
        let named = uses.exprs(c.ty).iter().filter(|(oc, _)| *oc != ci).count();
        if named > 1 {
            return Err("named by an expression other than its creation");
        }
        if uses.named_by_declarations(unit, facts, ci, c.ty) {
            return Err("a declaration has its type");
        }
        None
    } else {
        // No declaration names it, and every expression naming it is its creation, a
        // variable that only holds it (retyped to the written type), or a member it inherits
        // reached through one of those ([`retypes`], for every candidate at once).
        // Only the classes and the code that name it are read: what the walk of the unit
        // collected (`uses`) says where they are.
        named_by_declarations(unit, facts, ci, c.ty, uses, mine)?;
        let named: BTreeSet<Owner> = uses.exprs(c.ty).iter().map(|(_, o)| *o).collect();
        let mut classes: BTreeSet<usize> = uses.exprs(c.ty).iter().map(|(k, _)| *k).collect();
        classes.extend(uses.decl_classes(c.ty).iter().copied());
        classes.remove(&ci);
        Some(Uses {
            seen: Seen {
                ty: c.ty,
                ctor: x.id,
                declared: c.methods().map(|m| m.id).collect(),
                fields: c.fields().map(|f| f.id).collect(),
                written: written.class_id(),
            },
            classes,
            named,
        })
    };
    Ok(Planned {
        placement: Placement {
            id: c.id,
            ctor: x.id,
            written,
            super_ctor: *ctor,
            args: super_args,
            outer,
            owner: *owner,
            retype: Vec::new(),
            inits,
            ignored,
        },
        uses: reads,
    })
}

/// A candidate [`plan`] proved: its placement, and when it is no Kotlin coroutine machinery
/// the uses [`retypes`] must still accept, which give the placement its variables.
struct Planned {
    placement: Placement,
    uses: Option<Uses>,
}

/// What [`retypes`] reads for one candidate: what its uses may be, the classes holding code
/// or declarations that name it (its own left out), and the code naming it.
struct Uses {
    seen: Seen,
    classes: BTreeSet<usize>,
    named: BTreeSet<Owner>,
}

/// Whether `stmts` read local `l` (or hold a walk too deep to tell).
fn reads_local(stmts: &[Stmt], l: LocalId) -> bool {
    let mut hit = false;
    let w = walk::for_each_expr(stmts, &mut |e| {
        hit |= walk::as_local(e) == Some(l);
    });
    hit || w.truncated
}

/// The field initialisers of an anonymous class `c` whose constructor, after its superclass
/// call, runs `rest` (L6 of the readability run R1): each statement a store `this.f = e;`
/// into an instance field `f` the class declares, a different one each time, with no
/// initialiser, whose value `e` reads no variable (the constructor's parameters and locals
/// have no name in the body; `this`, `Outer.this`, fields, constants and calls stay),
/// declares none (no lambda, no anonymous class) and assigns nothing. JLS §12.5 runs a
/// class's instance variable initialisers right after the superclass constructor, in
/// textual order, and the fields print in the order of their stores (`docs/DECOMPILE.md`
/// §9), so each value is computed at the same point, in the same order, with the same
/// exceptions (an anonymous class's initialisers may throw anything, the creation then
/// throwing it, JLS §11.2.3, §15.9.5.1). A `final` field stored a value that may be a
/// constant expression ([`may_be_constant`]) is refused: as an initialiser it would make a
/// constant variable (JLS §4.12.4), which a read during the superclass constructor would see
/// instead of its default.
fn initialisers(
    c: &dexrs_ast::ClassAst,
    rest: &[&Stmt],
) -> Result<Vec<(dexrs_model::FieldId, Expr)>, &'static str> {
    const WHY: &str = "constructor does more than call its superclass";
    if c.fields()
        .any(|f| !f.access.is_static() && f.init.is_some())
    {
        return Err("a field has an initialiser already");
    }
    let mut out: Vec<(dexrs_model::FieldId, Expr)> = Vec::new();
    for s in rest {
        let (target, value) = walk::as_assignment(s).ok_or(WHY)?;
        let f = util::this_field(target).ok_or(WHY)?;
        let decl = c
            .fields()
            .find(|x| x.id == f && !x.access.is_static() && x.hidden.is_none())
            .ok_or(WHY)?;
        if out.iter().any(|(g, _)| *g == f) {
            return Err("constructor stores a field twice");
        }
        let mut plain = true;
        let w = walk::for_each_expr_in(value, &mut |e| {
            plain &= !matches!(
                e.kind,
                ExprKind::Local(_)
                    | ExprKind::Lambda { .. }
                    | ExprKind::Assign { .. }
                    | ExprKind::New { body: Some(_), .. }
            ) && !matches!(&e.kind, ExprKind::Unary { op, .. } if op.is_increment());
        });
        if w.truncated || !plain {
            return Err("constructor stores a value reading a variable");
        }
        if decl.access.is_final() && may_be_constant(value) {
            return Err("constructor stores a constant into a final field");
        }
        out.push((f, value.clone()));
    }
    Ok(out)
}

/// Whether `e` may be a constant expression (JLS §15.29) once printed: it holds nothing but
/// literals, operators, casts, conditionals and static field reads (a static final field may
/// print as a constant variable). A walk too deep to complete answers `true`.
fn may_be_constant(e: &Expr) -> bool {
    let mut only = true;
    let w = walk::for_each_expr_in(e, &mut |x| {
        only &= matches!(
            x.kind,
            ExprKind::Lit(_)
                | ExprKind::Unary { .. }
                | ExprKind::Binary { .. }
                | ExprKind::Cond { .. }
                | ExprKind::Cast { .. }
                | ExprKind::Field { obj: None, .. }
                | ExprKind::ExternField { .. }
        );
    });
    only || w.truncated
}

/// Whether a declaration other than the class's own names class `ty` (at `ci`): a
/// declaration of another unit (the plan's declaration references, `mine` being the unit's
/// classes), or in this unit a supertype, a field that prints, a method's return type or a
/// parameter. A declaration of this unit that a pass dropped (the hidden outer-instance
/// field of a class nested in it, whose constructor parameter went with it) does not count.
/// Only the declarations the walk of the unit found naming `ty` (`uses`) are read.
fn named_by_declarations(
    unit: &UnitAst,
    facts: &UnitFacts<'_>,
    ci: usize,
    ty: TypeId,
    uses: &util::TypeUses,
    mine: &BTreeSet<ClassId>,
) -> Result<(), &'static str> {
    const WHY: &str = "a declaration has its type";
    let own = unit.classes.get(ci).map(|c| c.id);
    let refs = facts.plan.decl_refs().of(RefKey::Class(ty));
    if refs.iter().any(|r| Some(*r) != own && !mine.contains(r)) {
        return Err(WHY);
    }
    let named = |t: &JType| util::type_mentions(t, ty);
    for (k, at) in uses.decl_at(ty) {
        if *k == ci {
            continue;
        }
        let Some(c) = unit.classes.get(*k) else {
            continue;
        };
        let hit = match at {
            util::DeclAt::Supertypes => c.superclass.iter().chain(&c.interfaces).any(named),
            util::DeclAt::Member(mi) => match c.members.get(*mi) {
                Some(MemberAst::Field(f)) => f.hidden.is_none() && named(&f.ty),
                Some(MemberAst::Method(m)) => {
                    named(&m.ret)
                        || m.params
                            .iter()
                            .any(|p| m.body.local(p.local).is_some_and(|d| named(&d.ty)))
                }
                Some(MemberAst::Synth(_) | MemberAst::Class(_)) | None => false,
            },
        };
        if hit {
            return Err(WHY);
        }
    }
    Ok(())
}

/// What the uses of an anonymous class may be outside its own code (L4 and L5 of the
/// readability run R1): the class, its constructor, and the members it declares.
struct Seen {
    ty: TypeId,
    ctor: MethodId,
    declared: BTreeSet<MethodId>,
    fields: BTreeSet<dexrs_model::FieldId>,
    /// The class of the type written after `new`.
    written: Option<TypeId>,
}

/// What [`retypes`] answers for one candidate: the variables to retype, or why it refuses.
type Retyped = Result<Vec<(MethodId, LocalId)>, &'static str>;

/// For each candidate `cands` lists, the variables of the unit's methods typed as its class,
/// to be retyped as the written type, when every expression outside the class's own code
/// that names the class is: its creation; a read of such a variable or an assignment to one;
/// a call of a method or a read of a field through one of those as receiver, of a member the
/// class does not declare (it inherits it, and lookup from the written type finds the same
/// member) or, through the creation itself, of any member (`new Thread() { .. }.start()`
/// searches the anonymous class, JLS §15.12.1). A variable of the class type can only hold
/// the one creation, the class having no other; Java's typing of an expression of the
/// written type differs from the class's only in member lookup (checked here) and in the
/// supertypes it has, which are the class's but the class itself, and no declaration names
/// the class, so overload resolution, conditionals and inference choose as before. Anything
/// else refuses (a class nested in it reading `C.this` with its own reason: no Java
/// expression in an anonymous body names that instance).
///
/// One walk serves every candidate: each class some candidate's `classes` lists is read
/// once, member by member, and each expression and variable checked for the candidates it
/// names, so the work is linear in the code read whatever the number of candidates. A
/// candidate's answer is the first refusal in unit order (class, then member, then enum
/// constant), as reading its own classes alone would give.
fn retypes(unit: &UnitAst, facts: &UnitFacts<'_>, cands: &[&Uses]) -> BTreeMap<TypeId, Retyped> {
    const WHY: &str = "named by an expression other than its creation";
    let by_ty: HashMap<TypeId, &Uses> = cands.iter().map(|u| (u.seen.ty, *u)).collect();
    let mut out: BTreeMap<TypeId, Retyped> = by_ty.keys().map(|t| (*t, Ok(Vec::new()))).collect();
    let all: BTreeSet<usize> = cands
        .iter()
        .flat_map(|u| u.classes.iter().copied())
        .collect();
    // The candidates class `k` concerns that no refusal decided yet.
    let open = |out: &BTreeMap<TypeId, Result<_, _>>, k: usize, t: TypeId| {
        by_ty.get(&t).is_some_and(|u| u.classes.contains(&k))
            && out.get(&t).is_some_and(Result::is_ok)
    };
    let refuse = |out: &mut BTreeMap<TypeId, Result<_, _>>, t: TypeId, why: &'static str| {
        if let Some(r) = out.get_mut(&t) {
            if r.is_ok() {
                *r = Err(why);
            }
        }
    };
    let mut buf = Vec::new();
    let mut classes = Vec::new();
    for k in all {
        let Some(c) = unit.classes.get(k) else {
            continue;
        };
        for (mi, member) in c.members.iter().enumerate() {
            let (stmts, exprs, locals, m, owner): (
                &[Stmt],
                Vec<&Expr>,
                &[dexrs_ast::LocalDecl],
                _,
                _,
            ) = match member {
                MemberAst::Method(m) => (
                    &m.body.stmts,
                    Vec::new(),
                    &m.body.locals,
                    Some(m),
                    Owner::Method(m.id),
                ),
                MemberAst::Field(f) => {
                    (&[], f.init.iter().collect(), &[], None, Owner::Field(f.id))
                }
                MemberAst::Synth(s) => (
                    &s.body.stmts,
                    Vec::new(),
                    &s.body.locals,
                    None,
                    Owner::Synth(k, mi, s.cause),
                ),
                MemberAst::Class(_) => continue,
            };
            // The parameters a pass dropped keep their entries, which nothing reads.
            let params: BTreeSet<LocalId> = if locals.is_empty() {
                BTreeSet::new()
            } else {
                m.map(|m| m.params.iter().map(|p| p.local).collect())
                    .unwrap_or_default()
            };
            // The variables typed as each class: only plain ones of a method. A candidate
            // with any other refuses before its code is read.
            let mut vars: BTreeMap<TypeId, BTreeSet<LocalId>> = BTreeMap::new();
            let mut first: BTreeMap<TypeId, &'static str> = BTreeMap::new();
            for (i, d) in locals.iter().enumerate() {
                buf.clear();
                util::type_classes(&d.ty, &mut buf);
                buf.sort_unstable();
                buf.dedup();
                for t in &buf {
                    if !open(&out, k, *t) || first.contains_key(t) {
                        continue;
                    }
                    let Some(u) = by_ty.get(t) else {
                        continue;
                    };
                    let dropped = d.role == dexrs_ast::LocalRole::Param
                        && LocalId::from_index(i).is_some_and(|l| !params.contains(&l));
                    if dropped {
                        continue;
                    }
                    let (Some(m), true, Some(l)) = (
                        m.map(|m| m.id),
                        u.seen.is_own(&d.ty) && d.role != dexrs_ast::LocalRole::Param,
                        LocalId::from_index(i),
                    ) else {
                        first.insert(*t, WHY);
                        continue;
                    };
                    vars.entry(*t).or_default().insert(l);
                    if let Some(Ok(v)) = out.get_mut(t) {
                        v.push((m, l));
                    }
                }
            }
            // The candidates whose code here is something else, and those read as `C.this`
            // (or `C.super`) by a class nested in them, which no Java expression inside an
            // anonymous body can name.
            let mut bad: BTreeSet<TypeId> = BTreeSet::new();
            let mut enclosing: BTreeSet<TypeId> = BTreeSet::new();
            let none = BTreeSet::new();
            let mut look = |e: &Expr| {
                if let ExprKind::OuterThis(t) | ExprKind::OuterSuper(t) = e.kind {
                    if by_ty.contains_key(&t) {
                        enclosing.insert(t);
                    }
                }
                classes.clear();
                util::expr_classes(facts, e, &mut classes);
                classes.sort_unstable();
                classes.dedup();
                for t in &classes {
                    if bad.contains(t) || !open(&out, k, *t) || first.contains_key(t) {
                        continue;
                    }
                    let Some(u) = by_ty.get(t) else {
                        continue;
                    };
                    if !u.seen.allowed(facts, e, vars.get(t).unwrap_or(&none)) {
                        bad.insert(*t);
                    }
                }
            };
            let mut truncated = walk::for_each_expr(stmts, &mut look).truncated;
            for e in &exprs {
                truncated |= walk::for_each_expr_in(e, &mut look).truncated;
            }
            for (t, why) in first {
                refuse(&mut out, t, why);
            }
            // A walk cut short may have missed what names a candidate here.
            if truncated {
                for (t, u) in &by_ty {
                    if u.named.contains(&owner) && open(&out, k, *t) {
                        refuse(&mut out, *t, "code too deep to search");
                    }
                }
            }
            for t in enclosing {
                if open(&out, k, t) && by_ty.get(&t).is_some_and(|u| u.named.contains(&owner)) {
                    refuse(&mut out, t, "read as C.this by a class nested in it");
                }
            }
            for t in bad {
                refuse(&mut out, t, WHY);
            }
        }
        // An enum constant's arguments naming it: its creation alone is allowed there.
        for e in c.enum_constants_in_order() {
            let owner = e
                .field()
                .map_or(Owner::NamedConstants(c.id), Owner::Constant);
            let mut bad: BTreeSet<TypeId> = BTreeSet::new();
            let none = BTreeSet::new();
            let mut truncated = false;
            for a in e.args() {
                let w = walk::for_each_expr_in(a, &mut |x| {
                    buf.clear();
                    util::expr_classes(facts, x, &mut buf);
                    for t in &buf {
                        if !open(&out, k, *t) {
                            continue;
                        }
                        if by_ty
                            .get(t)
                            .is_some_and(|u| !u.seen.allowed(facts, x, &none))
                        {
                            bad.insert(*t);
                        }
                    }
                });
                truncated |= w.truncated;
            }
            if truncated {
                for (t, u) in &by_ty {
                    if u.named.contains(&owner) && open(&out, k, *t) {
                        bad.insert(*t);
                    }
                }
            }
            for t in bad {
                refuse(&mut out, t, WHY);
            }
        }
    }
    for v in out.values_mut().flatten() {
        v.sort_unstable();
        v.dedup();
    }
    out
}

impl Seen {
    /// Whether `t` is the class type itself, without arguments.
    fn is_own(&self, t: &JType) -> bool {
        matches!(t, JType::Class { ty, args, outer: None } if *ty == self.ty && args.is_empty())
    }

    /// Whether a call of method `m` (whose reference names the class) through an expression
    /// of the written type calls the same code: the class does not declare it (it inherits
    /// it, and lookup from the written type finds the same method), or it overrides a public
    /// instance method of the written type or its supertypes (lookup finds that method and
    /// dispatch reaches the class's).
    fn inherited(&self, facts: &UnitFacts<'_>, m: MethodId) -> bool {
        if !self.declared.contains(&m) {
            return true;
        }
        let symbols = facts.symbols();
        let Some(s) = symbols.get_method(m) else {
            return false;
        };
        let (Some(name), Some(w)) = (symbols.get_string(s.name), self.written) else {
            return false;
        };
        name != "<init>"
            && util::inherits_public_method(facts, w, name, &symbols.proto_descriptor(s.proto))
    }

    /// Whether expression `e`, which names the class, is one of the uses [`Seen::retypes`]
    /// allows, `vars` being the variables of its code typed as the class.
    fn allowed(&self, facts: &UnitFacts<'_>, e: &Expr, vars: &BTreeSet<LocalId>) -> bool {
        let held = |x: &Expr| match &x.kind {
            ExprKind::Local(l) => vars.contains(l) && self.is_own(&x.ty),
            ExprKind::Assign {
                target, op: None, ..
            } => {
                matches!(target.kind, ExprKind::Local(l) if vars.contains(&l)) && self.is_own(&x.ty)
            }
            _ => false,
        };
        let creation = |x: &Expr| {
            matches!(&x.kind, ExprKind::New { ctor: Some(k), body: None, outer: None, .. }
                if *k == self.ctor)
        };
        if creation(e) || held(e) {
            return true;
        }
        // The member's class is the only class the expression names besides those of its
        // own type, which must not be this one.
        if util::type_mentions(&e.ty, self.ty) {
            return false;
        }
        match &e.kind {
            ExprKind::Call {
                recv: Some(r),
                target,
                ..
            } => {
                let Some(m) = target.method() else {
                    return false;
                };
                util::method_class(facts, m) == Some(self.ty)
                    && (creation(r) || (held(r) && self.inherited(facts, m)))
            }
            ExprKind::Field {
                obj: Some(r),
                field,
            } => {
                util::field_class(facts, *field) == Some(self.ty)
                    && (creation(r) || (held(r) && !self.fields.contains(field)))
            }
            _ => false,
        }
    }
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
                .retain(|t| !t.starts_with(super::inner::ANONYMOUS_AS_LOCAL));
        }
    }
}

/// Turns the constructor stores of placement `p` into field initialisers: the values move
/// to their fields, which take the order of the stores among the class's members (at the
/// place of the first), and the stores leave the constructor, which keeps its superclass
/// call alone. The values are taken from the constructor as it is now, after [`place_all`]
/// rewrote the creations in it (an anonymous class created in a value is placed there), not
/// from the plan's copies. Returns the anonymous classes whose bodies moved with a value,
/// with the field whose initialiser now holds each.
fn initialise(
    unit: &mut UnitAst,
    p: &Placement,
    by_id: &HashMap<ClassId, usize>,
) -> Vec<(ClassId, dexrs_model::FieldId)> {
    let mut moved_bodies = Vec::new();
    if p.inits.is_empty() {
        return moved_bodies;
    }
    let Some(c) = by_id.get(&p.id).and_then(|&ci| unit.classes.get_mut(ci)) else {
        return moved_bodies;
    };
    let order: Vec<dexrs_model::FieldId> = p.inits.iter().map(|(f, _)| *f).collect();
    // The stores leave the constructor with their values.
    let mut values: BTreeMap<dexrs_model::FieldId, Expr> = BTreeMap::new();
    if let Some(m) = c.method_mut(p.ctor) {
        let stmts = std::mem::take(&mut m.body.stmts);
        for s in stmts {
            let f = walk::as_assignment(&s)
                .and_then(|(t, _)| util::this_field(t))
                .filter(|f| order.contains(f) && !values.contains_key(f));
            match (f, s) {
                (
                    Some(f),
                    Stmt::Expr(Expr {
                        kind: ExprKind::Assign { value, .. },
                        ..
                    }),
                ) => {
                    values.insert(f, *value);
                }
                (_, s) => m.body.stmts.push(s),
            }
        }
    }
    let first = c
        .members
        .iter()
        .position(|m| matches!(m, MemberAst::Field(f) if order.contains(&f.id)));
    let mut moved: Vec<MemberAst> = Vec::new();
    for f in &order {
        if let Some(i) = c
            .members
            .iter()
            .position(|m| matches!(m, MemberAst::Field(x) if x.id == *f))
        {
            moved.push(c.members.remove(i));
        }
    }
    for m in &mut moved {
        if let MemberAst::Field(x) = m {
            x.init = values.remove(&x.id);
            if let Some(e) = &x.init {
                walk::for_each_expr_in(e, &mut |y| {
                    if let ExprKind::New { body: Some(b), .. } = &y.kind {
                        moved_bodies.push((*b, x.id));
                    }
                });
            }
        }
    }
    let at = first.unwrap_or(0).min(c.members.len());
    c.members.splice(at..at, moved);
    moved_bodies
}

/// Gives the variables of all placed anonymous classes that held each class's instance the
/// type written after `new`: their declarations, their reads and the assignments to them,
/// in a single pass over the unit's methods.
fn retype_all(
    unit: &mut UnitAst,
    placed: &BTreeSet<MethodId>,
    kept: &BTreeMap<MethodId, &Placement>,
    by_id: &HashMap<ClassId, usize>,
) {
    let mut by_method: HashMap<MethodId, HashMap<LocalId, (TypeId, &JType)>> = HashMap::new();
    for x in placed {
        let Some(p) = kept.get(x) else {
            continue;
        };
        if p.retype.is_empty() {
            continue;
        }
        let Some(own) = by_id
            .get(&p.id)
            .and_then(|&ci| unit.classes.get(ci))
            .map(|c| c.ty)
        else {
            continue;
        };
        for &(m, l) in &p.retype {
            by_method.entry(m).or_default().insert(l, (own, &p.written));
        }
    }
    if by_method.is_empty() {
        return;
    }
    for c in &mut unit.classes {
        for member in &mut c.members {
            let MemberAst::Method(method) = member else {
                continue;
            };
            let Some(ls) = by_method.get(&method.id) else {
                continue;
            };
            for (&l, &(_, written)) in ls {
                if let Some(d) = method.body.locals.get_mut(l.index()) {
                    d.ty = written.clone();
                }
            }
            walk::rewrite_exprs(&mut method.body.stmts, |e| {
                let target_local = match &e.kind {
                    ExprKind::Local(l) => Some(*l),
                    ExprKind::Assign { target, .. } => match target.kind {
                        ExprKind::Local(l) => Some(l),
                        _ => None,
                    },
                    _ => None,
                };
                if let Some(l) = target_local {
                    if let Some(&(own, written)) = ls.get(&l) {
                        if e.ty.class_id() == Some(own) {
                            e.ty = written.clone();
                            return true;
                        }
                    }
                }
                false
            });
        }
    }
}

/// Rewrites the creation site of every placement in one walk; returns the constructors whose
/// site it found.
fn place_all(
    unit: &mut UnitAst,
    plans: &BTreeMap<MethodId, &Placement>,
    known: &crate::plan::KnownTypes,
    impure: &mut BTreeSet<MethodId>,
) -> BTreeSet<MethodId> {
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
        // An argument the constructor ignores goes only when evaluating it does nothing.
        if p.ignored
            .iter()
            .any(|i| args.get(*i).is_none_or(|a| !util::is_pure_value(known, a)))
        {
            impure.insert(p.ctor);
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

#[cfg(test)]
mod tests {
    use super::may_be_constant;
    use dexrs_ast::{Expr, ExprKind, JBinOp, JType, Literal, LocalId};
    use dexrs_model::Prim;

    fn int() -> JType {
        JType::Prim(Prim::Int)
    }

    fn add(l: Expr, r: Expr) -> Expr {
        Expr::synth(
            ExprKind::Binary {
                op: JBinOp::Add,
                l: Box::new(l),
                r: Box::new(r),
            },
            int(),
        )
    }

    #[test]
    fn literals_and_operators_over_them_may_be_constant() {
        let one = Expr::lit(Literal::Int(1), int());
        assert!(may_be_constant(&one));
        assert!(may_be_constant(&add(one.clone(), one.clone())));
    }

    #[test]
    fn a_variable_or_this_makes_a_value_no_constant() {
        let one = Expr::lit(Literal::Int(1), int());
        let Some(l) = LocalId::from_index(0) else {
            panic!("local 0");
        };
        assert!(!may_be_constant(&add(one.clone(), Expr::local(l, int()))));
        let this = Expr::synth(ExprKind::This, int());
        assert!(!may_be_constant(&this));
    }
}
