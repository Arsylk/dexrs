//! Inner and local classes (`docs/DECOMPILE.md` §8).
//!
//! **Pattern.** A constructor parameter that the constructor stores, before its
//! `super(..)`/`this(..)`, into a synthetic instance field of its class: the outer instance
//! (javac's `this$N`, typed as the class lexically enclosing it) or a captured value
//! (javac's `val$x`, kotlinc's `$x`, in a local or anonymous class); or a parameter it passes
//! unchanged as the matching argument of a `this(..)` call to a constructor that does.
//! Fields are recognised by the synthetic flag and that use, never by their names, which R8
//! renames: a synthetic field that no constructor stores from a parameter (Kotlin's
//! coroutine state, R8's merged fields), or that some constructor stores anything else into,
//! is no capture and stays. `MethodParameters` flags 0x8000/0x1000 confirm it when present.
//! In a local or anonymous class the type of a field does not make it the outer instance (a
//! captured variable may have the enclosing class's type): that is the field
//! `MethodParameters` marks mandated, or the first (in parameter order) whose argument is
//! the enclosing instance at every creation site; in a static method there is none, and
//! every other field is a capture. A class is anonymous when its `InnerClass` annotation
//! has no name, whatever its flags (kotlinc marks lambda classes made in static code
//! `static`), or it has an `EnclosingMethod` annotation without an `InnerClass` one.
//!
//! A store of such a parameter that stands right after the constructor call counts as well
//! when the lifted code makes it before the call (the constructor-prologue pass moved it,
//! having proved the move unobservable; the class then reads as javac compiled it). A
//! capture whose argument at every creation is the same enclosing instance `T.this` reads as
//! `T.this` ([`Synthetic::Enclosing`]: javac's `val$this$0`, Kotlin's captured outer `this`).
//!
//! **Rewrite.** Those parameters, fields and stores are dropped (with a null check of the
//! outer parameter before the call, `Objects.requireNonNull(o)` or `o.getClass()`: Java
//! checks the qualifier of `o.new In(..)` and `o.super(..)` at the creation, and
//! `Outer.this` is never null); reads of the fields become
//! `Outer.this` and the captured variable (a [`LocalRole::Captured`] entry of the reading
//! method's table naming the variable of the method that creates the class); creation sites
//! become `new In(..)`, or `expr.new In(..)` absorbing the `Objects.requireNonNull(expr)`
//! that d8 puts right before it; a `super(..)` of a subclass to such a constructor drops the
//! same arguments and prints `expr.super(..)` unless the outer argument is `Outer.this`; a
//! local class is declared in the innermost block enclosing every reference to it, before
//! the first and after the declarations of what it captures. An anonymous class with
//! captures is declared so too, as a local class with a comment, since it reads variables
//! of the method creating it: the anonymous-classes pass moves it to its creation site when
//! it can, and otherwise it stays there (finish would declare it at the start of the
//! method, before what it captures). Other statements before the constructor call stay for
//! the constructor-prologue pass.
//!
//! **Conditions** (the class is left alone otherwise):
//! - the class is a nested, non-static class (not an enum, record or interface), every
//!   constructor is structured, every constructor sets every such field, and what else
//!   precedes the constructor call does not use `this` (beyond a store into a field);
//! - every reference to its constructors and to the fields lies in the unit, except that a
//!   member class the plan's [`crate::InnerTable`] makes inner may be created and extended
//!   in other units, which apply the table's decision themselves (`o.new In(..)`,
//!   `o.super(..)`, absorbing d8's `Objects.requireNonNull(o)` before them; see
//!   `apply_table`), and is inner exactly as the table says (a class whose constructors
//!   only its own unit calls is decided by the unit alone, as without a table); the
//!   fields are
//!   written by those stores only and read through `this` in the class's own code (an outer
//!   instance also through `C.this` from classes nested in it, and through `this.g`, or a
//!   local that only holds `this.g`, where `g` is proved to hold a nested class's enclosing
//!   instance of this class, [`enclosing_field`]: `this.this$1.this$0` is `Outer.this` in
//!   that class wherever it prints, so it reads so whether that class's own fields drop or
//!   not);
//! - the outer argument of a local or anonymous class is `this` of the enclosing class or
//!   `Outer.this`; captured values come from one method, are effectively final locals (or,
//!   at a single creation site, a pure expression of effectively final locals, or a local
//!   assigned elsewhere, either of which gets a fresh variable declared right before the
//!   statement creating the class when that statement runs its expressions once and assigns
//!   the local nowhere, so that the copy holds the value the creation passes), and the same
//!   local at every site; a parameter of the creating constructor that it stores into a
//!   synthetic field waits for the next run (that class's own rewrite may replace it); a
//!   creation inside the class itself passes its own fields for them (a Kotlin coroutine
//!   lambda's `create`, which javac would compile from `new Local(..)` alike) and counts as
//!   no site; an anonymous class has one creation site besides those; a local class is not
//!   subclassed;
//! - a local class, or an anonymous one with captures, can be placed as stated above; a
//!   named local class only in the method its `EnclosingMethod` names (an anonymous one goes
//!   where it is created, which R8's inlining may have moved).

#![allow(
    clippy::many_single_char_names,
    reason = "short names for the class, method, field and expression of a pattern"
)]

use std::collections::{BTreeMap, BTreeSet};

use dexrs_ast::{
    Expr, ExprKind, HiddenReason, HideKind, JType, LocalDecl, LocalId, LocalRole, MemberKey,
    MethodAst, Provenance, Stmt, UnitAst,
};
use dexrs_ir::{Fuel, InvokeTarget};
use dexrs_model::{ClassId, Enclosing, FieldId, MethodId, Subtype, TypeId};

use super::util::{self, Owner, Where, strip_repairs};
use super::{ClassPass, Log};
use crate::facts::UnitFacts;
use crate::plan::RefKey;
use crate::walk;

/// The comment of an anonymous class this pass declares as a local class (the one finish
/// gives the anonymous classes it places, `docs/DECOMPILE.md` §9); the anonymous-classes pass
/// removes it with the declaration when it moves the class to its creation site.
pub(crate) const ANONYMOUS_AS_LOCAL: &str = "anonymous class placed as a local class by dex-rs";

/// The refusal of a class with captures that code outside the method creating it names.
const NAMED_ELSEWHERE: &str = "local class named outside its method";

/// The inner-classes pass.
pub(crate) struct Inner;

/// The registered value.
pub(crate) static INNER: Inner = Inner;

/// How a nested class is declared.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Nesting {
    /// A member class of the enclosing class.
    Member,
    /// A local class of a method.
    Local,
    /// An anonymous class.
    Anonymous,
}

/// A synthetic field the pass drops.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Synthetic {
    /// The outer instance, of the enclosing class.
    Outer(TypeId),
    /// A captured value.
    Capture,
    /// A captured enclosing instance: the creation passes `T.this` for it, as kotlinc and
    /// javac do for an enclosing instance other than the immediately enclosing one
    /// (`val$this$0`, Kotlin's `this$0` captures); its reads are `T.this`.
    Enclosing(TypeId),
}

/// Everything the rewrite of one class needs, proved before anything changes.
#[derive(Clone, Debug)]
struct Plan {
    class: usize,
    ty: TypeId,
    id: ClassId,
    nesting: Nesting,
    /// The fields dropped.
    fields: BTreeMap<FieldId, Synthetic>,
    /// Per constructor: the parameter position that provides each field.
    provides: BTreeMap<MethodId, BTreeMap<FieldId, usize>>,
    /// The method holding the creation sites of a class with captures, and per captured
    /// field the local of that method it captures.
    captures: Option<(MethodId, BTreeMap<FieldId, LocalId>)>,
    /// Creation sites whose captured argument gets a fresh variable: the site's provenance,
    /// the field, the type of the new variable, and the variable the argument reads when it
    /// is a copy of one that is not effectively final (assigned again elsewhere).
    extract: Vec<(Provenance, FieldId, JType, Option<LocalId>)>,
    /// The type of each dropped field.
    field_types: BTreeMap<FieldId, JType>,
    /// The method a local class is declared in.
    site_method: Option<MethodId>,
    /// Per constructor: how many statements right after its constructor call are stores of
    /// the dropped fields (the constructor-prologue pass moved them there; the lifted code
    /// stores them before the call).
    post: BTreeMap<MethodId, usize>,
    /// The fields of classes nested in this one through which their code reads this class's
    /// outer instance (`this.this$1.this$0`): the class position and the field holding this
    /// class's instance, proved to be the nested class's enclosing instance.
    chains: BTreeSet<(usize, FieldId)>,
    /// A member class the plan's table makes inner and that other units create or extend:
    /// they apply the table unconditionally, so this unit does too, outside the type-check
    /// guard (a body that then fails the check drops a tier at finish, with the arity every
    /// unit agrees on).
    forced: bool,
}

/// How a synthetic field is read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Recv {
    /// Through `this`.
    This,
    /// Through `C.this`.
    OuterThis(TypeId),
    /// Through `this.g`, a field `g` of the reading class.
    Chain(FieldId),
    /// Through anything else.
    Other,
}

/// What the analysis of a unit needs, collected in one walk: reads and writes of the
/// candidates' synthetic fields, creations and constructor calls of their constructors, the
/// local classes already declared, and where classes are named.
struct Index {
    placed: BTreeSet<ClassId>,
    reads: BTreeMap<FieldId, Vec<(usize, Recv)>>,
    writes: BTreeMap<FieldId, usize>,
    news: BTreeMap<MethodId, Vec<(usize, Owner, Expr)>>,
    ctor_calls: BTreeMap<MethodId, Vec<usize>>,
    uses: util::TypeUses,
    w: Where,
    complete: bool,
    /// Locals that only ever hold `this.g`, by method: declared once with that initialiser
    /// and assigned nowhere else (d8's copies of an enclosing instance field).
    copies: BTreeMap<(MethodId, LocalId), FieldId>,
}

impl Index {
    fn new(unit: &UnitAst, facts: &UnitFacts<'_>, candidates: &[(usize, Nesting)]) -> Self {
        let mut fields: BTreeSet<FieldId> = BTreeSet::new();
        let mut ctors: BTreeSet<MethodId> = BTreeSet::new();
        for (ci, _) in candidates {
            if let Some(c) = unit.classes.get(*ci) {
                fields.extend(
                    c.fields()
                        .filter(|f| !f.access.is_static() && f.access.is_synthetic())
                        .map(|f| f.id),
                );
                ctors.extend(util::ctors(c).map(|m| m.id));
            }
        }
        let copies = this_field_copies(unit);
        let mut reads: BTreeMap<FieldId, Vec<(usize, Recv)>> = BTreeMap::new();
        let mut writes: BTreeMap<FieldId, usize> = BTreeMap::new();
        let mut news: BTreeMap<MethodId, Vec<(usize, Owner, Expr)>> = BTreeMap::new();
        let complete = util::for_each_unit_expr(unit, &mut |oc, owner, e| {
            let written = match &e.kind {
                ExprKind::Assign { target, .. } => Some(target),
                ExprKind::Unary { op, e: target } if op.is_increment() => Some(target),
                _ => None,
            };
            if let Some((_, f)) = written.and_then(|t| walk::as_field(t)) {
                if fields.contains(&f) {
                    *writes.entry(f).or_default() += 1;
                }
            }
            match &e.kind {
                ExprKind::Field {
                    obj: Some(obj),
                    field,
                } if fields.contains(field) => {
                    let recv = match &obj.kind {
                        ExprKind::This => Recv::This,
                        ExprKind::OuterThis(t) => Recv::OuterThis(*t),
                        ExprKind::Field {
                            obj: Some(inner),
                            field: g,
                        } if matches!(inner.kind, ExprKind::This) => Recv::Chain(*g),
                        ExprKind::Local(l) => match owner {
                            Owner::Method(m) => copies
                                .get(&(m, *l))
                                .map_or(Recv::Other, |g| Recv::Chain(*g)),
                            _ => Recv::Other,
                        },
                        _ => Recv::Other,
                    };
                    reads.entry(*field).or_default().push((oc, recv));
                }
                ExprKind::New {
                    ctor: Some(x),
                    outer: None,
                    body: None,
                    ..
                } if ctors.contains(x) => {
                    news.entry(*x).or_default().push((oc, owner, e.clone()));
                }
                _ => {}
            }
        });
        let mut ctor_calls: BTreeMap<MethodId, Vec<usize>> = BTreeMap::new();
        let mut placed = BTreeSet::new();
        let stmts_complete = util::for_each_unit_stmt(unit, &mut |oc, _, s| match s {
            Stmt::CtorCall { ctor: Some(x), .. } if ctors.contains(x) => {
                ctor_calls.entry(*x).or_default().push(oc);
            }
            Stmt::LocalClass(c) => {
                placed.insert(*c);
            }
            _ => {}
        });
        let uses = util::TypeUses::new(unit, facts);
        Self {
            placed,
            reads,
            writes,
            news,
            ctor_calls,
            complete: complete && stmts_complete && uses.complete,
            uses,
            w: Where::new(unit),
            copies,
        }
    }
}

impl ClassPass for Inner {
    const NAME: &'static str = "inner and local classes";

    fn apply(
        &self,
        unit: &mut UnitAst,
        facts: &UnitFacts<'_>,
        fuel: &mut Fuel,
        log: &mut Log,
    ) -> bool {
        // The plan's decisions about member classes of other units, applied to this unit's
        // creations and subclass constructor calls first, whatever this unit's own classes.
        let applied = apply_table(unit, facts, fuel, log);
        let candidates: Vec<(usize, Nesting)> = unit
            .classes
            .iter()
            .enumerate()
            .filter_map(|(i, c)| candidate(facts, c).map(|n| (i, n)))
            .collect();
        if candidates.is_empty() || fuel.consume(util::unit_size(unit)).is_err() {
            return applied;
        }
        // One walk collects what every candidate's conditions read; each class is then
        // proved on the code as it is, and the accepted ones rewritten together.
        let index = Index::new(unit, facts, &candidates);
        // The creating methods are scanned once each, for every candidate at once.
        let mut scans = Scans {
            tys: candidates
                .iter()
                .filter_map(|(ci, _)| unit.classes.get(*ci).map(|c| c.ty))
                .collect(),
            done: BTreeMap::new(),
            uses: BTreeMap::new(),
        };
        let mut plans: Vec<Plan> = Vec::new();
        // The anonymous classes refused, noted after the walk for the anonymous-classes pass.
        let mut refused: Vec<(usize, &'static str)> = Vec::new();
        for (ci, nesting) in candidates {
            let Some(c) = unit.classes.get(ci) else {
                continue;
            };
            let key = MemberKey::Class(c.id);
            match plan(unit, facts, ci, nesting, &index, &mut scans, fuel) {
                Ok(Some(p)) => plans.push(p),
                Ok(None) => {}
                Err(why) => {
                    log.skipped(Self::NAME, key, why);
                    if nesting == Nesting::Anonymous {
                        refused.push((ci, why));
                    }
                }
            }
            if fuel.is_exhausted() {
                return applied;
            }
        }
        drop(scans);
        let w = &index.w;
        // The table's classes other units create or extend: applied whatever the type check
        // says, as those units apply it.
        let (forced, plans): (Vec<Plan>, Vec<Plan>) = plans.into_iter().partition(|p| p.forced);
        let forced_applied = apply_forced(unit, facts, &forced, w, log);
        if plans.is_empty() {
            note_captures(unit, &refused, &[], fuel.is_exhausted());
            return applied || forced_applied;
        }
        // The plans a member's failing check implicates: the class it belongs to, or the
        // classes it creates or declares.
        let implicated = |p: &Plan, k: &MemberKey| -> bool {
            let in_class = w.class_of(*k) == Some(p.class);
            let creates = p.provides.keys().any(|x| {
                index
                    .news
                    .get(x)
                    .is_some_and(|v| v.iter().any(|(_, o, _)| o.key() == *k))
            });
            let reads = p.chains.iter().any(|(oc, _)| w.class_of(*k) == Some(*oc));
            in_class || creates || reads || p.site_method.map(MemberKey::Method) == Some(*k)
        };
        let mut outcome: Vec<(usize, &'static str, bool)> = Vec::new();
        let guard = util::guarded(unit, facts, fuel, |unit, exclude, fuel| {
            outcome.clear();
            let all = exclude
                .iter()
                .any(|k| !plans.iter().any(|p| implicated(p, k)));
            let kept: Vec<usize> = (0..plans.len())
                .filter(|i| {
                    !all && plans
                        .get(*i)
                        .is_some_and(|p| !exclude.iter().any(|k| implicated(p, k)))
                })
                .collect();
            let mut done: Vec<Plan> = Vec::new();
            let mut caps: Vec<(usize, BTreeMap<FieldId, LocalId>)> = Vec::new();
            for i in &kept {
                let Some(p) = plans.get(*i) else {
                    continue;
                };
                match rewrite_class(unit, facts, p, w) {
                    Some(c) => {
                        done.push(p.clone());
                        caps.push((*i, c));
                    }
                    None => outcome.push((*i, "captured value could not be extracted", false)),
                }
            }
            // The null checks before qualified creations, one walk per method.
            let mut checked: BTreeMap<MethodId, BTreeSet<LocalId>> = BTreeMap::new();
            for (l, owner) in rewrite_sites(unit, facts, &done, &index.copies) {
                if let Owner::Method(m) = owner {
                    checked.entry(m).or_default().insert(l);
                }
            }
            for (m, ls) in &checked {
                if let Some(m) = w.method(*m).and_then(|pos| util::method_at_mut(unit, pos)) {
                    absorb_null_checks(&mut m.body.stmts, ls, facts);
                }
            }
            // The local classes, placed from one scan per creating method.
            let mut by_method: BTreeMap<MethodId, Vec<(usize, Vec<LocalId>)>> = BTreeMap::new();
            for (i, c) in &caps {
                if let Some(sm) = plans.get(*i).and_then(|p| p.site_method) {
                    by_method
                        .entry(sm)
                        .or_default()
                        .push((*i, c.values().copied().collect()));
                }
            }
            let mut placed: BTreeSet<usize> = BTreeSet::new();
            for (sm, group) in &by_method {
                placed.extend(place_locals(unit, facts, *sm, group, &plans, w, fuel));
            }
            for (i, _) in &caps {
                let Some(p) = plans.get(*i) else {
                    continue;
                };
                if p.site_method.is_some() && !placed.contains(i) {
                    // Rewritten all the same; finish places it (`docs/DECOMPILE.md` §10).
                    outcome.push((*i, "local class, left for finish to place", true));
                    continue;
                }
                outcome.push((
                    *i,
                    match p.nesting {
                        Nesting::Member => "inner class",
                        Nesting::Local => "local class",
                        Nesting::Anonymous => "anonymous class captures",
                    },
                    true,
                ));
            }
            !caps.is_empty()
        });
        // A run the guard undid did not happen: every plan then failed the check.
        if guard.gave_up {
            outcome.clear();
        }
        // The anonymous classes' notes: why their captures stay, or nothing once dropped.
        let mut notes: Vec<(usize, Option<&'static str>)> = Vec::new();
        for (i, what, fired) in &outcome {
            let Some(p) = plans.get(*i) else {
                continue;
            };
            let key = MemberKey::Class(p.id);
            if *fired {
                log.fired(Self::NAME, key, what);
            } else {
                log.skipped(Self::NAME, key, what);
            }
            if p.nesting == Nesting::Anonymous {
                notes.push((p.class, (!*fired).then_some(*what)));
            }
        }
        let reported: BTreeSet<ClassId> = outcome
            .iter()
            .filter_map(|(i, _, _)| plans.get(*i).map(|x| x.id))
            .collect();
        for p in &plans {
            if !reported.contains(&p.id) {
                let why = "rewritten code fails the type check";
                log.skipped(Self::NAME, MemberKey::Class(p.id), why);
                if p.nesting == Nesting::Anonymous {
                    notes.push((p.class, Some(why)));
                }
            }
        }
        note_captures(unit, &refused, &notes, fuel.is_exhausted());
        guard.changed || applied || forced_applied
    }
}

/// Leaves on each anonymous class of `refused` (class position and reason) and `outcome`
/// (class position and reason, `None` when its captures were dropped) the note of why its
/// outer instance and captures stay ([`super::CAPTURES_NOTE`]), for the anonymous-classes
/// pass's own note. A run that ran out of fuel (`exhausted`) leaves no note: it changes
/// nothing.
fn note_captures(
    unit: &mut UnitAst,
    refused: &[(usize, &'static str)],
    outcome: &[(usize, Option<&'static str>)],
    exhausted: bool,
) {
    if exhausted {
        return;
    }
    let all = refused.iter().map(|(ci, why)| (*ci, Some(*why)));
    for (ci, why) in all.chain(outcome.iter().copied()) {
        if let Some(c) = unit.classes.get_mut(ci) {
            match why {
                Some(why) => super::set_note(c, super::CAPTURES_NOTE, why),
                None => super::clear_note(c, super::CAPTURES_NOTE),
            }
        }
    }
}

/// Rewrites the classes of `forced` (member classes the plan's table makes inner, created or
/// extended in other units) and their sites in this unit, outside the type-check guard;
/// returns whether it rewrote one.
fn apply_forced(
    unit: &mut UnitAst,
    facts: &UnitFacts<'_>,
    forced: &[Plan],
    w: &Where,
    log: &mut Log,
) -> bool {
    let mut done: Vec<Plan> = Vec::new();
    for p in forced {
        let key = MemberKey::Class(p.id);
        if rewrite_class(unit, facts, p, w).is_some() {
            done.push(p.clone());
            log.fired(Inner::NAME, key, "inner class (the plan's table)");
        } else {
            log.skipped(Inner::NAME, key, "captured value could not be extracted");
        }
    }
    if done.is_empty() {
        return false;
    }
    let mut checked: BTreeMap<MethodId, BTreeSet<LocalId>> = BTreeMap::new();
    for (l, owner) in rewrite_sites(unit, facts, &done, &BTreeMap::new()) {
        if let Owner::Method(m) = owner {
            checked.entry(m).or_default().insert(l);
        }
    }
    for (m, ls) in &checked {
        if let Some(m) = w.method(*m).and_then(|pos| util::method_at_mut(unit, pos)) {
            absorb_null_checks(&mut m.body.stmts, ls, facts);
        }
    }
    true
}

/// Applies the plan's inner-class decisions ([`crate::InnerTable`]) to this unit's code that
/// creates or extends a member class printed in another unit: `new C(o, args)` becomes
/// `o.new C(args)` (or `new C(args)` when `o` is the instance Java passes implicitly), and a
/// subclass's `super(o, args)` becomes `o.super(args)` (or `super(args)` for `Outer.this`),
/// each dropping the arguments the decision lists for that constructor, and absorbing the
/// `Objects.requireNonNull(o)` d8 puts right before them. Unconditional, so that every unit
/// agrees with the class's own unit, which drops the parameters as the table says. A
/// creation whose arguments before the outer one have effects (they would run after it) is
/// left alone, as is a decision with captures (no member class has one).
fn apply_table(unit: &mut UnitAst, facts: &UnitFacts<'_>, fuel: &mut Fuel, log: &mut Log) -> bool {
    let Some(table) = facts.plan.inner_table() else {
        return false;
    };
    if table.is_empty() || fuel.consume(util::unit_size(unit)).is_err() {
        return false;
    }
    // Constructor -> (enclosing class of its class, dropped positions, outer position).
    let decision = |x: MethodId| -> Option<(Option<TypeId>, Vec<usize>, usize)> {
        let cty = util::method_class(facts, x)?;
        let cid = facts.program.class_id(cty)?;
        if facts.in_unit(cid) {
            return None;
        }
        let d = table.get(cid)?;
        if !d.captures.is_empty() {
            return None;
        }
        let drops = d.dropped.get(&x)?;
        let f = d.outer_field?;
        let at = drops.iter().find(|(_, g)| *g == f).map(|(p, _)| *p)?;
        Some((
            util::outer_class(facts, cty),
            drops.iter().map(|(p, _)| *p).collect(),
            at,
        ))
    };
    let mut qualified: BTreeMap<MethodId, BTreeSet<LocalId>> = BTreeMap::new();
    let mut sites: Vec<MethodId> = Vec::new();
    let (mut changed, _) = util::rewrite_unit_exprs(unit, &mut |class, owner, e| {
        let ExprKind::New {
            ctor: Some(x),
            args,
            ty,
            outer,
            body: None,
            ..
        } = &mut e.kind
        else {
            return false;
        };
        let Some((enclosing, drop, at)) = decision(*x) else {
            return false;
        };
        if outer.is_some()
            || args.len() != util::param_types(facts, *x).len()
            || !args.iter().take(at).all(walk::is_pure)
        {
            return false;
        }
        let Some(o) = args.get(at).cloned() else {
            return false;
        };
        util::drop_args(args, &drop);
        if !implicit_outer(facts, &o, class, enclosing) {
            if let (Some(l), Owner::Method(m)) = (walk::as_local(&o), owner) {
                qualified.entry(m).or_default().insert(l);
            }
            let o = lookup_qualifier(facts, o, enclosing, ty);
            *outer = Some(Box::new(qualifier(o, enclosing)));
        }
        if let Owner::Method(m) = owner {
            sites.push(m);
        }
        true
    });
    util::for_each_code_mut(unit, &mut |_, class, owner, code| {
        let util::CodeMut::Body(body) = code else {
            return;
        };
        for s in &mut body.stmts {
            let Stmt::CtorCall {
                ctor: Some(x),
                args,
                outer,
                kind: dexrs_ast::CtorKind::Super,
                ..
            } = s
            else {
                continue;
            };
            let Some((enclosing, drop, at)) = decision(*x) else {
                continue;
            };
            if outer.is_some()
                || args.len() != util::param_types(facts, *x).len()
                || !args.iter().take(at).all(walk::is_pure)
            {
                continue;
            }
            let Some(o) = args.get(at).cloned() else {
                continue;
            };
            util::drop_args(args, &drop);
            if !implicit_super_outer(facts, &o, class, enclosing) {
                if let (Some(l), Owner::Method(m)) = (walk::as_local(&o), owner) {
                    qualified.entry(m).or_default().insert(l);
                }
                *outer = Some(qualifier(o, enclosing));
            }
            if let Owner::Method(m) = owner {
                sites.push(m);
            }
            changed = true;
        }
    });
    let w = Where::new(unit);
    for (m, ls) in &qualified {
        if let Some(m) = w.method(*m).and_then(|pos| util::method_at_mut(unit, pos)) {
            absorb_null_checks(&mut m.body.stmts, ls, facts);
        }
    }
    sites.sort_unstable();
    sites.dedup();
    for m in sites {
        log.fired(
            Inner::NAME,
            MemberKey::Method(m),
            "creates or extends an inner class of another unit",
        );
    }
    changed
}

/// The qualifier `o` of a qualified creation or superclass constructor call: a `null`
/// literal is cast to the enclosing class (javac rejects `null.new In()`).
fn qualifier(o: Expr, enclosing: Option<TypeId>) -> Expr {
    match (&o.kind, enclosing) {
        (ExprKind::Lit(dexrs_ast::Literal::Null), Some(t)) => {
            let ty = JType::class(t);
            Expr::synth(
                ExprKind::Cast {
                    ty: ty.clone(),
                    e: Box::new(o),
                },
                ty,
            )
        }
        _ => o,
    }
}

/// The qualifier `o` of a creation of `created`, a member class of `enclosing`, whose simple
/// name is looked up in the static type of `o` (JLS §15.9.1): cast to `enclosing` when a
/// subclass between the two declares a member class of that name, or when `created` is
/// private, which no subclass inherits.
fn lookup_qualifier(
    facts: &UnitFacts<'_>,
    o: Expr,
    enclosing: Option<TypeId>,
    created: &JType,
) -> Expr {
    let (Some(t), Some(c), Some(from)) = (enclosing, created.class_id(), o.ty.class_id()) else {
        return o;
    };
    if from == t || facts.program.is_subtype(from, t) != Subtype::Yes {
        return o;
    }
    let aliases = facts.plan.aliases();
    let simple = aliases.class_name(facts.symbols(), c).simple;
    let private = facts
        .program
        .class_decl(c)
        .is_some_and(|d| d.access.is_private());
    let hides = std::iter::once(from)
        .chain(facts.program.superclass_chain(from))
        .take(64)
        .take_while(|k| *k != t)
        .any(|k| facts.plan.env().own_member_types(k).any(|n| n == simple));
    if !private && !hides {
        return o;
    }
    let ty = JType::class(t);
    Expr::synth(
        ExprKind::Cast {
            ty: ty.clone(),
            e: Box::new(o),
        },
        ty,
    )
}

/// How class `c` is nested, when it is a candidate: nested, not static, a plain class with
/// synthetic instance fields.
fn candidate(facts: &UnitFacts<'_>, c: &dexrs_ast::ClassAst) -> Option<Nesting> {
    if c.kind != dexrs_ast::JClassKind::Class || c.hidden.is_some() {
        return None;
    }
    // A class created through a superclass's constructor passes no outer instance there, and
    // one whose constructor another class prints keeps its parameters (`docs/DECOMPILE.md`
    // §9, "Constructors R8 removed").
    if !facts.plan.passed_ctors(c.id).is_empty() || facts.plan.passes_ctors_of(c.ty) {
        return None;
    }
    // Finish found no place where the class's captures are in scope.
    if super::note(c, super::KEEP_CAPTURES).is_some() {
        return None;
    }
    let decl = facts.program.class_decl(c.ty)?;
    if !decl.nested && !util::is_anonymous(facts, c.ty) {
        return None;
    }
    let nesting = match (&decl.simple_name, decl.enclosing) {
        _ if util::is_anonymous(facts, c.ty) => Nesting::Anonymous,
        (Some(_), Enclosing::Method(_)) => Nesting::Local,
        (Some(_), Enclosing::Class(_)) if !decl.access.is_static() => Nesting::Member,
        _ => return None,
    };
    let has = match nesting {
        Nesting::Member => {
            let outer = util::outer_class(facts, c.ty);
            outer.is_some()
                && c.fields().any(|f| {
                    f.hidden.is_none()
                        && !f.access.is_static()
                        && f.access.is_synthetic()
                        && util::field_type(facts, f.id) == outer
                })
        }
        Nesting::Local => true,
        Nesting::Anonymous => c
            .fields()
            .any(|f| f.hidden.is_none() && !f.access.is_static() && f.access.is_synthetic()),
    };
    has.then_some(nesting)
}

/// Proves the conditions for class `ci` and plans its rewrite; `Ok(None)` when it has
/// nothing to drop.
fn plan(
    unit: &UnitAst,
    facts: &UnitFacts<'_>,
    ci: usize,
    nesting: Nesting,
    index: &Index,
    scans: &mut Scans,
    fuel: &mut Fuel,
) -> Result<Option<Plan>, &'static str> {
    let c = unit.classes.get(ci).ok_or("no class")?;
    let outer = util::outer_class(facts, c.ty);
    let coroutine = util::is_coroutine_machinery(facts, c.ty);
    // A local or anonymous class of a static method has no enclosing instance (javac never
    // makes an outer field there), so a field of the enclosing class's type is a capture.
    let static_context = nesting != Nesting::Member
        && matches!(util::enclosing(facts, c.ty), Enclosing::Method(m)
            if util::method_access(facts, m).is_some_and(dexrs_model::AccessFlags::is_static));
    // The synthetic fields and what they are. A field typed as the enclosing class is only
    // a candidate for the outer instance: a captured variable can have that type too
    // (`val$other` of type `Outer`); `resolve_outer` decides from the constructors and the
    // creation sites once they are known.
    let mut fields: BTreeMap<FieldId, Synthetic> = BTreeMap::new();
    let mut field_types: BTreeMap<FieldId, JType> = BTreeMap::new();
    for f in c.fields() {
        if f.hidden.is_some() || f.access.is_static() || !f.access.is_synthetic() {
            continue;
        }
        let ty = util::field_type(facts, f.id);
        let kind = if ty.is_some() && ty == outer && !static_context {
            Synthetic::Outer(ty.unwrap_or(c.ty))
        } else if nesting == Nesting::Member {
            continue;
        } else {
            Synthetic::Capture
        };
        fields.insert(f.id, kind);
        field_types.insert(f.id, f.ty.clone());
    }
    if fields.is_empty() && (nesting != Nesting::Local || index.placed.contains(&c.id)) {
        return Ok(None);
    }
    // Every constructor structured; stores before the constructor call only.
    let ctors: Vec<&MethodAst> = util::ctors(c).collect();
    if ctors.is_empty() {
        return Err("no constructor");
    }
    if ctors.iter().any(|m| !util::has_code(m)) {
        return Err("a constructor is not structured");
    }
    let mut stores: BTreeMap<MethodId, BTreeMap<FieldId, usize>> = BTreeMap::new();
    let mut post: BTreeMap<MethodId, usize> = BTreeMap::new();
    let mut delegates: BTreeMap<MethodId, (MethodId, Vec<Option<usize>>)> = BTreeMap::new();
    // Candidate fields some constructor stores from something other than a parameter: they
    // hold no capture (the field is recognised by its use, not its name or flag alone).
    let mut not_captured: BTreeSet<FieldId> = BTreeSet::new();
    for m in &ctors {
        let at =
            util::ctor_call_at(&m.body.stmts).ok_or("constructor without a constructor call")?;
        let mut mine = BTreeMap::new();
        for s in m.body.stmts.iter().take(at) {
            if matches!(s, Stmt::Comment(_)) {
                continue;
            }
            let store = walk::as_assignment(s)
                .and_then(|(t, v)| util::this_field(t).map(|f| (f, v)))
                .filter(|(f, _)| fields.contains_key(f));
            let Some((f, value)) = store else {
                // Anything else stays where it is for the constructor-prologue pass, as
                // long as it does not use `this` beyond a store into its field.
                if !prologue_statement(s) {
                    return Err("statements before the constructor call");
                }
                continue;
            };
            match stored_param(m, value) {
                Some(p) => {
                    if mine.insert(f, p).is_some() {
                        return Err("stores a field twice");
                    }
                }
                None => {
                    not_captured.insert(f);
                }
            }
        }
        // Stores of parameters right after the call that the lifted code makes before it
        // (the constructor-prologue pass moved them, having proved the move unobservable):
        // they are the class's captures as javac stores them, before the call.
        let mut moved = 0usize;
        // Kotlin coroutine machinery stays as it was for Phase 4.
        let skip = if coroutine {
            m.body.stmts.len()
        } else {
            at + 1
        };
        for s in m.body.stmts.iter().skip(skip) {
            let store = walk::as_assignment(s)
                .and_then(|(t, v)| util::this_field(t).map(|f| (f, v)))
                .filter(|(f, _)| fields.contains_key(f) && !mine.contains_key(f))
                .and_then(|(f, v)| stored_param(m, v).map(|p| (f, p)))
                .filter(|(f, _)| stored_before_call(facts, m.id, *f));
            let Some((f, p)) = store else {
                break;
            };
            mine.insert(f, p);
            moved += 1;
        }
        if moved > 0 {
            post.insert(m.id, moved);
        }
        stores.insert(m.id, mine);
        if let Some(Stmt::CtorCall {
            kind: dexrs_ast::CtorKind::This,
            ctor: Some(y),
            args,
            outer: None,
            ..
        }) = m.body.stmts.get(at)
        {
            let passed = args
                .iter()
                .map(|a| walk::as_local(a).and_then(|l| util::param_index(m, l)))
                .collect();
            delegates.insert(m.id, (*y, passed));
        }
    }
    // What each constructor provides, through its delegations (bounded by their count).
    let mut provides = stores.clone();
    for _ in 0..=ctors.len() {
        let mut grew = false;
        for (x, (y, passed)) in &delegates {
            let Some(theirs) = provides.get(y).cloned() else {
                continue;
            };
            let mine = provides.entry(*x).or_default();
            for (f, q) in theirs {
                if mine.contains_key(&f) {
                    continue;
                }
                if let Some(Some(p)) = passed.get(q) {
                    mine.insert(f, *p);
                    grew = true;
                }
            }
        }
        if !grew {
            break;
        }
    }
    // A synthetic field no constructor stores from a parameter before its constructor call
    // (Kotlin's coroutine state, R8's merged fields), or one some constructor stores from
    // anything else, holds no outer instance or capture: it stays an ordinary field.
    fields.retain(|f, _| {
        !not_captured.contains(f) && provides.values().any(|mine| mine.contains_key(f))
    });
    for mine in stores.values_mut().chain(provides.values_mut()) {
        mine.retain(|f, _| fields.contains_key(f));
    }
    if fields.is_empty() && (nesting != Nesting::Local || index.placed.contains(&c.id)) {
        return Ok(None);
    }
    for m in &ctors {
        let mine = provides.get(&m.id).ok_or("no constructor facts")?;
        if fields.keys().any(|f| !mine.contains_key(f)) {
            return Err("a constructor does not set every synthetic field");
        }
        // Two fields from one parameter cannot both be dropped cleanly.
        let mut ps: Vec<usize> = mine.values().copied().collect();
        ps.sort_unstable();
        ps.dedup();
        if ps.len() != mine.len() {
            return Err("one parameter sets two fields");
        }
        // MethodParameters, when present, must mark them synthetic or mandated.
        if let Some(params) = facts.program.method_decl(m.id).and_then(|d| d.parameters) {
            if params.len() == util::param_types(facts, m.id).len() {
                for p in mine.values() {
                    let flags = params.get(*p).map_or(0, |d| d.access.bits());
                    if flags & 0x9000 == 0 {
                        return Err("MethodParameters does not mark the parameter synthetic");
                    }
                }
            }
        }
    }
    // When the plan holds the program's inner-class decisions, a member class is inner
    // exactly as it decides, so that the units creating or extending the class (which apply
    // the plan's decision) and this one agree. Without them the unit decides alone.
    if nesting == Nesting::Member {
        if let Some(table) = facts.plan.inner_table() {
            let agrees = table.get(c.id).is_some_and(|d| {
                let mine: BTreeSet<FieldId> = fields.keys().copied().collect();
                let theirs: BTreeSet<FieldId> = d.fields().collect();
                mine == theirs
                    && d.outer_field
                        .is_some_and(|f| matches!(fields.get(&f), Some(Synthetic::Outer(_))))
                    && ctors.iter().all(|m| {
                        let mut mine: Vec<(usize, FieldId)> = provides
                            .get(&m.id)
                            .map(|x| x.iter().map(|(f, p)| (*p, *f)).collect())
                            .unwrap_or_default();
                        mine.sort_unstable();
                        d.dropped.get(&m.id) == Some(&mine)
                    })
            });
            // A class whose constructors only this unit calls is created and extended
            // nowhere else: the unit decides alone, as without a table.
            let only_here = ctors
                .iter()
                .all(|m| facts.all_refs_in_unit(RefKey::Method(m.id)));
            if !agrees && !only_here {
                return Err("the plan decides otherwise whether the class is inner");
            }
        }
    }
    // A member class the plan's table makes inner is created and extended in other units
    // as the table says (`apply_table`), so their references need not lie in this unit.
    let table_decides = nesting == Nesting::Member
        && facts.plan.inner_table().is_some_and(|t| {
            t.get(c.id).is_some_and(|d| {
                d.fields().collect::<BTreeSet<FieldId>>() == fields.keys().copied().collect()
            })
        });
    let ctor_ids: Vec<MethodId> = ctors.iter().map(|m| m.id).collect();
    let sites: Vec<&(usize, Owner, Expr)> = ctor_ids
        .iter()
        .flat_map(|x| index.news.get(x).map(Vec::as_slice).unwrap_or_default())
        .collect();
    if nesting != Nesting::Member {
        resolve_outer(
            unit,
            facts,
            ci,
            &ctors,
            &provides,
            &sites,
            outer,
            &mut fields,
        );
    }
    // References: all in the unit.
    for m in &ctors {
        if !table_decides && !facts.all_refs_in_unit(RefKey::Method(m.id)) {
            return Err("constructor called from another unit");
        }
    }
    for f in fields.keys() {
        if !facts.all_refs_in_unit(RefKey::Field(*f)) {
            return Err("synthetic field used by another unit");
        }
    }
    // Reads and writes of the fields across the unit.
    if !index.complete {
        return Err("code too deep to search");
    }
    let mut chains: BTreeSet<(usize, FieldId)> = BTreeSet::new();
    // What each chain field answers, proved once per reading class and field however many
    // reads go through it, the proof charged to the fuel when made.
    let mut proved: BTreeMap<(usize, FieldId), bool> = BTreeMap::new();
    for (f, kind) in &fields {
        for (oc, recv) in index.reads.get(f).map(Vec::as_slice).unwrap_or_default() {
            let ok = match (kind, recv) {
                (_, Recv::This) => *oc == ci,
                (Synthetic::Outer(_) | Synthetic::Enclosing(_), Recv::OuterThis(t)) => *t == c.ty,
                // A class nested in this one reading its outer instance through its own
                // enclosing instance's field: `this.this$1.this$0` is `Outer.this` there.
                (Synthetic::Outer(_), Recv::Chain(g)) => {
                    *oc != ci
                        && !coroutine
                        && if let Some(ok) = proved.get(&(*oc, *g)) {
                            *ok
                        } else {
                            let mut work: u64 = 1;
                            let ok = unit
                                .classes
                                .get(*oc)
                                .is_some_and(|k| !util::is_coroutine_machinery(facts, k.ty))
                                && enclosing_field(unit, facts, index, *oc, *g, c.ty, &mut work);
                            fuel.consume(work).map_err(|_| "budget")?;
                            proved.insert((*oc, *g), ok);
                            ok
                        }
                }
                _ => false,
            };
            if !ok {
                return Err("synthetic field read through another object");
            }
            if let Recv::Chain(g) = recv {
                chains.insert((*oc, *g));
            }
        }
    }
    let writes: usize = fields
        .keys()
        .map(|f| index.writes.get(f).copied().unwrap_or(0))
        .sum();
    let stored: usize = stores.values().map(BTreeMap::len).sum();
    if writes != stored {
        return Err("synthetic field written elsewhere");
    }
    // Super calls of subclasses.
    let subclass_calls = ctor_ids
        .iter()
        .flat_map(|x| {
            index
                .ctor_calls
                .get(x)
                .map(Vec::as_slice)
                .unwrap_or_default()
        })
        .filter(|oc| **oc != ci)
        .count();
    enclosing_captures(unit, facts, ci, outer, &provides, &sites, &mut fields);
    let has_captures = fields.values().any(|k| *k == Synthetic::Capture);
    if has_captures && subclass_calls > 0 {
        return Err("local class with captures is subclassed");
    }
    // A class creating itself (a Kotlin coroutine lambda's `create`) passes its own fields
    // for what it drops, as javac compiles `new Local(..)` inside a local class: such a site
    // needs no captured variable and does not count as a creation site of the code around.
    let own_site = |oc: usize, e: &Expr| -> Result<bool, &'static str> {
        // A member class creating itself is an ordinary (possibly qualified) creation.
        if oc != ci || nesting == Nesting::Member {
            return Ok(false);
        }
        let ExprKind::New {
            ctor: Some(x),
            args,
            ..
        } = &e.kind
        else {
            return Ok(false);
        };
        let mine = provides.get(x).ok_or("no constructor facts")?;
        let passes_own = mine.iter().all(|(f, p)| {
            args.get(*p)
                .is_some_and(|a| util::this_field(strip_repairs(a)) == Some(*f))
        });
        if passes_own {
            Ok(true)
        } else {
            Err("created by itself with other values")
        }
    };
    let mut outside = 0usize;
    for (oc, _, e) in sites.iter().copied() {
        if !own_site(*oc, e)? {
            outside += 1;
        }
    }
    if nesting == Nesting::Anonymous && outside != 1 {
        return Err("anonymous class not created at one site");
    }
    let outer_field = fields
        .iter()
        .find_map(|(f, k)| matches!(k, Synthetic::Outer(_)).then_some(*f));
    let mut captures: Option<(MethodId, BTreeMap<FieldId, LocalId>)> = None;
    let mut extract = Vec::new();
    let w = &index.w;
    for (oc, owner, e) in sites.iter().copied() {
        let ExprKind::New {
            ctor: Some(x),
            args,
            ..
        } = &e.kind
        else {
            continue;
        };
        let mine = provides.get(x).ok_or("no constructor facts")?;
        if args.len() != util::param_types(facts, *x).len() {
            return Err("creation site with another argument count");
        }
        if own_site(*oc, e)? {
            continue;
        }
        // The outer argument of a local or anonymous class is the implicit one.
        if let Some(f) = outer_field {
            if nesting != Nesting::Member {
                let o = mine
                    .get(&f)
                    .and_then(|p| args.get(*p))
                    .ok_or("no outer argument")?;
                let site_class = unit.classes.get(*oc).map(|k| k.ty);
                if !is_enclosing_instance(o, site_class, outer) {
                    return Err("outer argument is not the enclosing instance");
                }
            }
        }
        if !has_captures {
            continue;
        }
        let Owner::Method(sm) = owner else {
            return Err("created outside a method");
        };
        let site_method = w
            .method(*sm)
            .and_then(|pos| util::method_at(unit, pos))
            .ok_or("creating method not in the unit")?;
        if !util::has_code(site_method) {
            return Err("creating method not structured");
        }
        let (cm, locals) = captures.get_or_insert_with(|| (*sm, BTreeMap::new()));
        if *cm != *sm {
            return Err("created in two methods");
        }
        for (f, kind) in &fields {
            if *kind != Synthetic::Capture {
                continue;
            }
            let p = mine.get(f).ok_or("no captured argument")?;
            let a = args.get(*p).ok_or("no captured argument")?;
            if let Some(l) = walk::as_local(strip_repairs(a)) {
                // A parameter the creating constructor stores into a synthetic field of its
                // own class may be dropped with that field in this very run; the next run
                // sees what replaced it.
                if site_method.kind == dexrs_ast::MethodKind::Constructor
                    && stores_param(unit, site_method, l)
                {
                    return Err("captures a parameter its creator stores");
                }
                if !scans.effectively_final(*sm, site_method, l, fuel) {
                    // At its one site, a copy of the variable taken right before the
                    // statement creating the class holds the value the creation passes
                    // (`extract_before` checks that nothing in that statement assigns the
                    // variable before it, and that the statement runs once).
                    let copy = sites.len() == 1
                        && e.prov.is_some()
                        && site_method.kind != dexrs_ast::MethodKind::Constructor
                        && !coroutine;
                    if !copy {
                        return Err("captured variable is not effectively final");
                    }
                    let ty = field_types.get(f).cloned().unwrap_or_else(|| a.ty.clone());
                    extract.push((
                        e.prov.unwrap_or(Provenance {
                            method: *sm,
                            at: dexrs_model::CodeUnit(0),
                        }),
                        *f,
                        ty,
                        Some(l),
                    ));
                    continue;
                }
                if let Some(prev) = locals.insert(*f, l) {
                    if prev != l {
                        return Err("sites capture different variables");
                    }
                }
            } else if sites.len() == 1
                && util::is_pure_value(facts.plan.known(), a)
                && e.prov.is_some()
                && site_method.kind != dexrs_ast::MethodKind::Constructor
            {
                let locals_final = {
                    let mut ok = true;
                    walk::for_each_expr_in(a, &mut |x| {
                        if let Some(l) = walk::as_local(x) {
                            ok &= scans.effectively_final(*sm, site_method, l, fuel);
                        }
                    });
                    ok
                };
                if !locals_final {
                    return Err("captured value reads a variable assigned twice");
                }
                let ty = field_types.get(f).cloned().unwrap_or_else(|| a.ty.clone());
                extract.push((
                    e.prov.unwrap_or(Provenance {
                        method: *sm,
                        at: dexrs_model::CodeUnit(0),
                    }),
                    *f,
                    ty,
                    None,
                ));
            } else {
                return Err("captured value is not a variable");
            }
        }
    }
    if has_captures && captures.is_none() {
        return Err("class with captures never created");
    }
    let mut p = Plan {
        class: ci,
        ty: c.ty,
        id: c.id,
        nesting,
        fields,
        provides,
        captures,
        extract,
        field_types,
        site_method: None,
        post,
        chains,
        forced: table_decides
            && ctors
                .iter()
                .any(|m| !facts.all_refs_in_unit(RefKey::Method(m.id))),
    };
    // A local class must be placeable; check it on the code as it is. So must an anonymous
    // class with captures: it reads variables of the method creating it, so it goes where
    // they are in scope, as a local class, until the anonymous-classes pass (or nothing,
    // when it creates itself) puts it at its creation site.
    if nesting == Nesting::Local || (nesting == Nesting::Anonymous && has_captures) {
        // The plan's aliases name a local or anonymous class that code outside its
        // enclosing class refers to as a member class (`docs/DECOMPILE.md` §2, §10 step 3):
        // that is the binding decision, so the class keeps its captures and outer instance
        // as constructor parameters and finish places it as a member, as the
        // anonymous-classes pass refuses one another unit names.
        if facts
            .plan
            .aliases()
            .class_name(facts.symbols(), c.ty)
            .nesting
            == dexrs_ast::ClassNesting::Member
        {
            return Err("named outside its enclosing class");
        }
        let placed = (|| -> Result<MethodId, &'static str> {
            let (sm, _) = p
                .captures
                .clone()
                .or_else(|| {
                    sites.iter().find_map(|(_, o, _)| match o {
                        Owner::Method(m) => Some((*m, BTreeMap::new())),
                        Owner::Field(_)
                        | Owner::Constant(_)
                        | Owner::NamedConstants(_)
                        | Owner::Synth(..) => None,
                    })
                })
                .ok_or("local class never created in a method")?;
            let m = w
                .method(sm)
                .and_then(|pos| util::method_at(unit, pos))
                .ok_or("creating method not in the unit")?;
            // A named local class keeps the method its `EnclosingMethod` names (the
            // declarations oracle compares it); an anonymous one goes where it is created,
            // which R8's inlining may have moved to another method.
            if nesting == Nesting::Local
                && facts.program.class_decl(c.ty).is_some_and(|d| {
                    matches!(d.enclosing, Enclosing::Method(e) if e != sm)
                        && !is_lambda_of(facts, sm, d.enclosing)
                })
            {
                return Err("local class created outside its method");
            }
            let captured: Vec<LocalId> = p
                .captures
                .as_ref()
                .map(|(_, l)| l.values().copied().collect())
                .unwrap_or_default();
            let scan = scans.of(facts, sm, m, fuel).ok_or("budget")?;
            placement(m, scan, c.ty, &captured, &p.extract)
                .ok_or("local class cannot be placed")?;
            // Any reference outside that method (other than in its own code) keeps it
            // unplaced.
            // The code of a class nested in this one moves with it.
            let elsewhere = index.uses.named_through(c.ty)
                || index.uses.exprs(c.ty).iter().any(|(oc, owner)| {
                    *oc != ci && *owner != Owner::Method(sm) && !nested_in(unit, facts, *oc, c.ty)
                });
            if elsewhere {
                return Err(NAMED_ELSEWHERE);
            }
            Ok(sm)
        })();
        // Kotlin's later passes fold the lambda classes that name a class from elsewhere.
        let java = unit.kotlin.is_none();
        match placed {
            Ok(sm) => p.site_method = Some(sm),
            // An anonymous class created at its one site may still go there (the
            // anonymous-classes pass, or finish asks for the captures back); one that
            // creates itself, or that something else names, never can.
            Err(why)
                if nesting == Nesting::Local
                    || sites.len() > outside
                    || (why == NAMED_ELSEWHERE && java) =>
            {
                return Err(why);
            }
            Err(_) => {}
        }
    }
    Ok(Some(p))
}

/// The locals of the unit's methods that only ever hold `this.g` for a field `g`: declared
/// once with that initialiser, never declared without one or assigned or incremented
/// elsewhere. A walk too deep to complete gives that method none.
fn this_field_copies(unit: &UnitAst) -> BTreeMap<(MethodId, LocalId), FieldId> {
    let mut out = BTreeMap::new();
    for c in &unit.classes {
        for m in c.methods() {
            let mut init: BTreeMap<LocalId, Option<FieldId>> = BTreeMap::new();
            let mut spoilt: BTreeSet<LocalId> = BTreeSet::new();
            let ws = walk::for_each_stmt(&m.body.stmts, &mut |s| {
                if let Stmt::Declare { local, init: i } = s {
                    let g = i.as_ref().and_then(|e| util::this_field(strip_repairs(e)));
                    if init.insert(*local, g).is_some() || g.is_none() {
                        spoilt.insert(*local);
                    }
                }
            });
            let we = walk::for_each_expr(&m.body.stmts, &mut |e| {
                let target = match &e.kind {
                    ExprKind::Assign { target, .. } => Some(target),
                    ExprKind::Unary { op, e: target } if op.is_increment() => Some(target),
                    _ => None,
                };
                if let Some(l) = target.and_then(|t| walk::as_local(t)) {
                    spoilt.insert(l);
                }
            });
            if ws.truncated || we.truncated {
                continue;
            }
            for (l, g) in init {
                if let (Some(g), false) = (g, spoilt.contains(&l)) {
                    out.insert((m.id, l), g);
                }
            }
        }
    }
    out
}

/// Whether the class at `oc` is nested, at any depth, in class `ty` (by the `EnclosingClass`
/// and `EnclosingMethod` relation, at most 64 levels).
fn nested_in(unit: &UnitAst, facts: &UnitFacts<'_>, oc: usize, ty: TypeId) -> bool {
    let mut cur = unit.classes.get(oc).map(|c| c.ty);
    for _ in 0..64 {
        let Some(t) = cur.and_then(|t| util::outer_class(facts, t)) else {
            return false;
        };
        if t == ty {
            return true;
        }
        cur = Some(t);
    }
    false
}

/// The number of instructions in the entry block of method `m`'s lifted code, what
/// [`stored_before_call`] reads at most (0 when it has none).
fn entry_size(facts: &UnitFacts<'_>, m: MethodId) -> u64 {
    facts.ir(m).map_or(0, |ir| {
        ir.block(ir.entry).map_or(0, |b| b.insts.len() as u64)
    })
}

/// Whether constructor `ctor`'s lifted code stores field `f` of `this` before its
/// constructor call: both in its entry block, the store first. Anything else answers `false`.
fn stored_before_call(facts: &UnitFacts<'_>, ctor: MethodId, f: FieldId) -> bool {
    let Some(ir) = facts.ir(ctor) else {
        return false;
    };
    let Some(this) = ir.params.first().copied() else {
        return false;
    };
    let Some(entry) = ir.block(ir.entry) else {
        return false;
    };
    for id in &entry.insts {
        let Some(inst) = ir.inst(*id) else {
            return false;
        };
        match &inst.op {
            dexrs_ir::Op::InstancePut { obj, field, .. } if *obj == this && *field == f => {
                return true;
            }
            dexrs_ir::Op::Invoke {
                kind: dexrs_model::InvokeKind::Direct,
                target: InvokeTarget::Method(t),
                args,
                ..
            } if util::is_ctor(facts, *t) && ir.operands_of(*args).first() == Some(&this) => {
                return false;
            }
            _ => {}
        }
    }
    false
}

/// The parameter position of the value a constructor stores, `None` when it is not a
/// parameter (a cast that only repairs the static type, such as one between generic
/// instantiations of one class, does not count).
fn stored_param(m: &MethodAst, value: &Expr) -> Option<usize> {
    walk::as_local(strip_repairs(value)).and_then(|l| util::param_index(m, l))
}

/// Whether statement `s`, before a constructor call, may stay there when the pass drops
/// the stores of its synthetic fields (for the constructor-prologue pass to move or leave):
/// it does not use `this`, or stores a value that does not into a field of `this`.
fn prologue_statement(s: &Stmt) -> bool {
    if let Some((t, v)) = walk::as_assignment(s) {
        if util::this_field(t).is_some() {
            return !util::expr_uses_this(v);
        }
    }
    !util::stmts_use_this(std::slice::from_ref(s))
}

/// Whether `o`, an argument at a creation site in class `site_class`, is the enclosing
/// instance `outer` of a local or anonymous class: `this` of the enclosing class, or
/// `Outer.this`.
fn is_enclosing_instance(o: &Expr, site_class: Option<TypeId>, outer: Option<TypeId>) -> bool {
    match &o.kind {
        ExprKind::This => outer.is_some() && site_class == outer,
        ExprKind::OuterThis(t) => Some(*t) == outer,
        _ => false,
    }
}

/// Decides which field of a local or anonymous class that `plan` took for the outer
/// instance by its type really holds the enclosing instance; the others become captures.
///
/// The type does not decide it: a captured variable may have the enclosing class's type
/// (`val$other` of type `Outer`), and reading it as `Outer.this` would read another object.
/// A field holds the enclosing instance when `MethodParameters` (where every constructor has
/// it complete) marks the parameter it is stored from mandated (0x8000, javac's mark for the
/// enclosing instance; captures are synthetic only), or when the argument at every creation
/// site, of which there is at least one, is the enclosing instance itself (`this` of the
/// enclosing class or `Outer.this`): such a field holds the same object as `Outer.this`,
/// whatever its parameter position (Kotlin and R8 do not always put it first). At most one
/// field is the outer instance, the first in parameter order; another one holding the same
/// object is a capture of it.
#[allow(
    clippy::too_many_arguments,
    reason = "the facts of one class's plan, gathered by its caller"
)]
fn resolve_outer(
    unit: &UnitAst,
    facts: &UnitFacts<'_>,
    ci: usize,
    ctors: &[&MethodAst],
    provides: &BTreeMap<MethodId, BTreeMap<FieldId, usize>>,
    sites: &[&(usize, Owner, Expr)],
    outer: Option<TypeId>,
    fields: &mut BTreeMap<FieldId, Synthetic>,
) {
    // In parameter order (javac and d8 put the enclosing instance first), so that of two
    // fields holding it the first is the outer instance and the other a capture of it.
    let first = ctors.first().map(|m| m.id);
    let position_in = |m: Option<MethodId>, f: FieldId| {
        m.and_then(|m| provides.get(&m))
            .and_then(|mine| mine.get(&f))
            .copied()
    };
    let mut tentative: Vec<FieldId> = fields
        .iter()
        .filter(|(_, k)| matches!(k, Synthetic::Outer(_)))
        .map(|(f, _)| *f)
        .collect();
    tentative.sort_by_key(|f| (position_in(first, *f), *f));
    // The `MethodParameters` flags of each constructor, where complete.
    let flags: Vec<(MethodId, Vec<u32>)> = ctors
        .iter()
        .filter_map(|m| {
            let params = facts.program.method_decl(m.id).and_then(|d| d.parameters)?;
            (params.len() == util::param_types(facts, m.id).len())
                .then(|| (m.id, params.iter().map(|d| d.access.bits()).collect()))
        })
        .collect();
    let complete_flags = !flags.is_empty() && flags.len() == ctors.len();
    let mut chosen: Option<FieldId> = None;
    for f in tentative {
        let mandated = complete_flags
            && flags.iter().all(|(m, fl)| {
                position_in(Some(*m), f)
                    .and_then(|p| fl.get(p))
                    .is_some_and(|b| b & 0x8000 != 0)
            });
        // A site in the class itself passes its own field (a Kotlin coroutine lambda's
        // `create`), the same object; at least one site must be outside it.
        let own = |oc: usize, o: &Expr| oc == ci && util::this_field(strip_repairs(o)) == Some(f);
        let structural = sites.iter().any(|(oc, _, _)| *oc != ci)
            && sites.iter().all(|(oc, _, e)| {
                let ExprKind::New {
                    ctor: Some(x),
                    args,
                    ..
                } = &e.kind
                else {
                    return false;
                };
                let site_class = unit.classes.get(*oc).map(|k| k.ty);
                provides
                    .get(x)
                    .and_then(|mine| mine.get(&f))
                    .and_then(|p| args.get(*p))
                    .is_some_and(|o| is_enclosing_instance(o, site_class, outer) || own(*oc, o))
            });
        if (mandated || structural) && chosen.is_none() {
            chosen = Some(f);
        } else {
            fields.insert(f, Synthetic::Capture);
        }
    }
}

/// Whether `m` is a synthetic method of the class that declares the method `enclosing`
/// names (a lambda body javac moved out of it).
fn is_lambda_of(facts: &UnitFacts<'_>, m: MethodId, enclosing: Enclosing) -> bool {
    let Enclosing::Method(e) = enclosing else {
        return false;
    };
    util::method_class(facts, m) == util::method_class(facts, e)
        && util::method_access(facts, m).is_some_and(dexrs_model::AccessFlags::is_synthetic)
}

/// What one walk over a method's body records for a set of classes: the path of every
/// statement naming each (see [`scan_paths`]) and where each variable is declared. One scan
/// serves every class placed in the method, so placing many classes costs one walk.
#[derive(Debug, Default)]
struct Scan {
    refs: BTreeMap<TypeId, Vec<Vec<(usize, usize)>>>,
    decls: BTreeMap<LocalId, Scoped>,
    complete: bool,
}

impl Scan {
    /// Scans the body of `m` for the classes `tys`.
    fn new(facts: &UnitFacts<'_>, m: &MethodAst, tys: &BTreeSet<TypeId>) -> Self {
        let mut s = Self::default();
        let mut path = Vec::new();
        s.complete = scan_paths(
            facts,
            &m.body,
            &m.body.stmts,
            tys,
            &mut path,
            &mut s.refs,
            &mut s.decls,
            0,
        );
        s
    }

    /// The fuel a scan of `m` costs: one unit per node of its body.
    fn cost(m: &MethodAst) -> u64 {
        walk::node_count(&m.body.stmts) as u64 + 1
    }
}

/// The scans of the creating methods, and the counts of their locals' uses, one per
/// method, made when first needed and charged to the fuel then.
struct Scans {
    /// The classes every scan records: the candidates of the pass.
    tys: BTreeSet<TypeId>,
    done: BTreeMap<MethodId, Scan>,
    /// The uses of each method's locals, `None` when the count did not see everything or
    /// the fuel ran out.
    uses: BTreeMap<MethodId, Option<Vec<walk::LocalUses>>>,
}

impl Scans {
    /// Whether local `l` of method `m` (method `id`) is effectively final, from one count of
    /// the method's locals' uses.
    fn effectively_final(
        &mut self,
        id: MethodId,
        m: &MethodAst,
        l: LocalId,
        fuel: &mut Fuel,
    ) -> bool {
        let uses = self.uses.entry(id).or_insert_with(|| {
            fuel.consume(Scan::cost(m)).ok()?;
            let (u, w) = walk::local_uses(&m.body);
            (!w.truncated).then_some(u)
        });
        util::effectively_final_in(uses.as_deref(), &m.body, l)
    }

    /// The scan of method `m` (method `id`); `None` when the fuel ran out.
    fn of(
        &mut self,
        facts: &UnitFacts<'_>,
        id: MethodId,
        m: &MethodAst,
        fuel: &mut Fuel,
    ) -> Option<&Scan> {
        if !self.done.contains_key(&id) {
            fuel.consume(Scan::cost(m)).ok()?;
            self.done.insert(id, Scan::new(facts, m, &self.tys));
        }
        self.done.get(&id)
    }
}

/// Where a local class goes in the body of `m`, from a [`Scan`] of it: the path to the
/// innermost statement list enclosing every reference to class `ty`, and the index of the
/// first reference in it. `None` when a captured local is not declared before that point in
/// an enclosing list, or a value to extract is not created by the first reference.
fn placement(
    m: &MethodAst,
    scan: &Scan,
    ty: TypeId,
    captured: &[LocalId],
    extract: &[(Provenance, FieldId, JType, Option<LocalId>)],
) -> Option<(Vec<(usize, usize)>, usize)> {
    let refs = scan.refs.get(&ty).map(Vec::as_slice).unwrap_or_default();
    if !scan.complete || refs.is_empty() {
        return None;
    }
    let decls = &scan.decls;
    // The common list: the longest common prefix of the reference paths without their last
    // step, whose last element gives the index in that list.
    let mut common: Vec<(usize, usize)> = refs.first()?.clone();
    common.pop();
    for r in refs {
        let list = r.get(..r.len().saturating_sub(1)).unwrap_or(&[]);
        let n = common.iter().zip(list).take_while(|(a, b)| a == b).count();
        common.truncate(n);
    }
    let depth = common.len();
    let index = refs
        .iter()
        .filter_map(|r| r.get(depth).map(|s| s.0))
        .min()?;
    // Captured locals: parameters, or declared before the point in an enclosing list.
    for l in captured {
        if matches!(m.body.local(*l).map(|d| d.role), Some(LocalRole::Param)) {
            continue;
        }
        let (list, at) = decls.get(l)?;
        if common.get(..list.len()) != Some(list.as_slice()) {
            return None;
        }
        // A variable declared by a statement must come before the point; one a catch
        // clause, a for-each loop or a resource declares is in scope in its whole list.
        if let Some(at) = at {
            let limit = if list.len() == common.len() {
                index
            } else {
                common.get(list.len())?.0
            };
            if *at >= limit {
                return None;
            }
        }
    }
    // A value to extract must be created by the statement the class goes before.
    if !extract.is_empty() {
        let first: Vec<_> = refs
            .iter()
            .filter(|r| r.len() == depth + 1 && r.get(depth).map(|s| s.0) == Some(index))
            .collect();
        if first.is_empty() {
            return None;
        }
        let list = list_at(&m.body.stmts, &common)?;
        let s = list.get(index)?;
        for (prov, _, _, _) in extract {
            if !holds_site(s, *prov) {
                return None;
            }
        }
    }
    Some((common, index))
}

/// The path of a statement list in a body: a sequence of statement index and child-list
/// number, as [`child_lists`] numbers them.
type Path = Vec<(usize, usize)>;

/// Where a variable is declared: the path of the statement list holding the declaration
/// (a sequence of statement index and child-list number) and the declaring statement's
/// index in it, `None` when the variable is in scope in the whole list (a catch parameter,
/// a for-each variable, a resource).
type Scoped = (Vec<(usize, usize)>, Option<usize>);

/// The statement list at `path` (a sequence of statement index and child-list number).
fn list_at<'a>(stmts: &'a [Stmt], path: &[(usize, usize)]) -> Option<&'a [Stmt]> {
    let mut cur = stmts;
    for (i, k) in path {
        cur = child_lists(cur.get(*i)?).into_iter().nth(*k)?;
    }
    Some(cur)
}

/// The statement list at `path`, mutably.
fn list_at_mut<'a>(stmts: &'a mut Vec<Stmt>, path: &[(usize, usize)]) -> Option<&'a mut Vec<Stmt>> {
    let mut cur = stmts;
    for (i, k) in path {
        cur = child_list_mut(cur.get_mut(*i)?, *k)?;
    }
    Some(cur)
}

/// The statement lists a declaration may be inserted into, nested directly in `s`: `if`
/// arms, loop bodies (not a `for` initialiser), case groups, `try` parts, `synchronized`
/// and blocks. A labeled statement has those of the statement it labels.
fn child_lists(s: &Stmt) -> Vec<&[Stmt]> {
    match unlabeled(s) {
        Stmt::If { then, else_, .. } => vec![then, else_],
        Stmt::While { body, .. }
        | Stmt::DoWhile { body, .. }
        | Stmt::For { body, .. }
        | Stmt::ForEach { body, .. }
        | Stmt::Synchronized { body, .. }
        | Stmt::Nested(body) => vec![body],
        Stmt::Switch { cases, .. } => cases.iter().map(|c| c.body.as_slice()).collect(),
        Stmt::Try {
            body,
            catches,
            finally,
            ..
        } => {
            let mut v: Vec<&[Stmt]> = vec![body];
            v.extend(catches.iter().map(|c| c.body.as_slice()));
            if let Some(f) = finally {
                v.push(f);
            }
            v
        }
        _ => Vec::new(),
    }
}

/// The statement `s` is without its labels.
fn unlabeled(mut s: &Stmt) -> &Stmt {
    while let Stmt::Labeled { stmt, .. } = s {
        s = stmt;
    }
    s
}

/// [`child_lists`]' list number `k` of `s`, mutably.
fn child_list_mut(mut s: &mut Stmt, k: usize) -> Option<&mut Vec<Stmt>> {
    while let Stmt::Labeled { stmt, .. } = s {
        s = stmt;
    }
    match s {
        Stmt::If { then, else_, .. } => match k {
            0 => Some(then),
            1 => Some(else_),
            _ => None,
        },
        Stmt::While { body, .. }
        | Stmt::DoWhile { body, .. }
        | Stmt::For { body, .. }
        | Stmt::ForEach { body, .. }
        | Stmt::Synchronized { body, .. }
        | Stmt::Nested(body) => (k == 0).then_some(body),
        Stmt::Switch { cases, .. } => cases.get_mut(k).map(|c| &mut c.body),
        Stmt::Try {
            body,
            catches,
            finally,
            ..
        } => {
            if k == 0 {
                return Some(body);
            }
            let n = catches.len();
            if k <= n {
                return catches.get_mut(k - 1).map(|c| &mut c.body);
            }
            if k == n + 1 {
                return finally.as_mut();
            }
            None
        }
        _ => None,
    }
}

/// Records the path of every statement of `stmts` that names a class of `tys` (in its own
/// expressions, lambda bodies included, or the type of a variable it declares), by class,
/// and of every variable declaration. Returns whether the walk was complete.
#[allow(
    clippy::too_many_arguments,
    reason = "a recursive walk with its accumulators"
)]
fn scan_paths(
    facts: &UnitFacts<'_>,
    body: &dexrs_ast::Body,
    stmts: &[Stmt],
    tys: &BTreeSet<TypeId>,
    path: &mut Vec<(usize, usize)>,
    refs: &mut BTreeMap<TypeId, Vec<Vec<(usize, usize)>>>,
    decls: &mut BTreeMap<LocalId, Scoped>,
    depth: usize,
) -> bool {
    if depth > walk::WALK_DEPTH {
        return false;
    }
    let mut complete = true;
    let mut named: Vec<TypeId> = Vec::new();
    let mut buf: Vec<TypeId> = Vec::new();
    for (i, s) in stmts.iter().enumerate() {
        // A label adds nothing: the statement it labels stands at this position.
        let s = unlabeled(s);
        named.clear();
        // The statement's own expressions and declared variables.
        let local_type = |l: LocalId, named: &mut Vec<TypeId>, buf: &mut Vec<TypeId>| {
            if let Some(d) = body.local(l) {
                note_type(&d.ty, tys, named, buf);
            }
        };
        s.for_each_expr(|e| {
            let w = walk::for_each_expr_in(e, &mut |x| {
                note_expr(facts, x, tys, &mut named, &mut buf);
                if let ExprKind::Lambda { params, .. } = &x.kind {
                    for p in params {
                        local_type(*p, &mut named, &mut buf);
                    }
                }
            });
            complete &= !w.truncated;
        });
        match s {
            Stmt::Declare { local, .. } => {
                local_type(*local, &mut named, &mut buf);
                decls.insert(*local, (path.clone(), Some(i)));
            }
            Stmt::ForEach { var, .. } => {
                local_type(*var, &mut named, &mut buf);
                let mut list = path.clone();
                list.push((i, 0));
                decls.insert(*var, (list, None));
            }
            Stmt::Try {
                resources, catches, ..
            } => {
                for r in resources {
                    local_type(r.local, &mut named, &mut buf);
                }
                for c in catches {
                    local_type(c.param, &mut named, &mut buf);
                }
                // Resources are in scope in the body (list 0), a catch parameter in its
                // clause's body (list 1 + k), as `child_lists` numbers them.
                let mut body_list = path.clone();
                body_list.push((i, 0));
                for r in resources {
                    decls.insert(r.local, (body_list.clone(), None));
                }
                for (k, c) in catches.iter().enumerate() {
                    let mut list = path.clone();
                    list.push((i, k + 1));
                    decls.insert(c.param, (list, None));
                }
            }
            Stmt::For { init, .. } => {
                // A `for` initialiser is one position, that of the loop; what it declares
                // is in scope in the body.
                let w = walk::for_each_expr(init, &mut |x| {
                    note_expr(facts, x, tys, &mut named, &mut buf);
                });
                complete &= !w.truncated;
                let mut list = path.clone();
                list.push((i, 0));
                for x in init {
                    if let Stmt::Declare { local, .. } = x {
                        local_type(*local, &mut named, &mut buf);
                        decls.insert(*local, (list.clone(), None));
                    }
                }
            }
            _ => {}
        }
        if !named.is_empty() {
            named.sort_unstable();
            named.dedup();
            let mut here = path.clone();
            here.push((i, 0));
            for t in &named {
                refs.entry(*t).or_default().push(here.clone());
            }
        }
        for (k, list) in child_lists(s).into_iter().enumerate() {
            path.push((i, k));
            complete &= scan_paths(facts, body, list, tys, path, refs, decls, depth + 1);
            path.pop();
        }
    }
    complete
}

/// The depth beyond which a type counts as naming every class (as `util::type_mentions`
/// answers for a type too deep to search).
const TYPE_DEPTH: usize = 64;

/// Adds to `named` the classes of `tys` that type `t` names; a type too deep to search
/// names them all.
fn note_type(t: &JType, tys: &BTreeSet<TypeId>, named: &mut Vec<TypeId>, buf: &mut Vec<TypeId>) {
    if !t.fits_depth(TYPE_DEPTH) {
        named.extend(tys.iter().copied());
        return;
    }
    buf.clear();
    util::type_classes(t, buf);
    named.extend(buf.iter().copied().filter(|x| tys.contains(x)));
}

/// Adds to `named` the classes of `tys` that expression `x` itself (not its operands)
/// names, as `util::expr_names_class` asks for each; a type too deep to search names them
/// all.
fn note_expr(
    facts: &UnitFacts<'_>,
    x: &Expr,
    tys: &BTreeSet<TypeId>,
    named: &mut Vec<TypeId>,
    buf: &mut Vec<TypeId>,
) {
    let deep = |t: &JType| !t.fits_depth(TYPE_DEPTH);
    let too_deep = deep(&x.ty)
        || match &x.kind {
            ExprKind::New { ty, .. }
            | ExprKind::Cast { ty, .. }
            | ExprKind::InstanceOf { ty, .. }
            | ExprKind::ClassLit(ty)
            | ExprKind::NewArray { ty, .. } => deep(ty),
            ExprKind::MethodRef {
                qualifier: dexrs_ast::JRefQualifier::Type(t),
                ..
            } => deep(t),
            _ => false,
        };
    if too_deep {
        named.extend(tys.iter().copied());
        return;
    }
    buf.clear();
    util::expr_classes(facts, x, buf);
    named.extend(buf.iter().copied().filter(|t| tys.contains(t)));
}

/// Whether statement `s` holds (in its own expressions, not inside a lambda) the creation
/// site with provenance `prov`.
fn holds_site(s: &Stmt, prov: Provenance) -> bool {
    let mut found = false;
    s.for_each_expr(|e| found |= site_outside_lambdas(e, prov, 0));
    found
}

fn site_outside_lambdas(e: &Expr, prov: Provenance, depth: usize) -> bool {
    if depth > walk::WALK_DEPTH {
        return false;
    }
    if matches!(e.kind, ExprKind::New { .. }) && e.prov == Some(prov) {
        return true;
    }
    if matches!(e.kind, ExprKind::Lambda { .. }) {
        return false;
    }
    let mut found = false;
    e.for_each_child(|x| found |= site_outside_lambdas(x, prov, depth + 1));
    found
}

/// Applies the part of plan `p` that touches the class and the method creating it: the
/// extraction of captured values, the fields, and the class's own code. Returns the local of
/// the creating method each captured field reads, or `None` (nothing changed) when an
/// extraction fails.
fn rewrite_class(
    unit: &mut UnitAst,
    facts: &UnitFacts<'_>,
    p: &Plan,
    w: &Where,
) -> Option<BTreeMap<FieldId, LocalId>> {
    // Extract captured values that are no variable, before anything else changes. The
    // fresh variable of each such field replaces the captured local.
    let mut captured: BTreeMap<FieldId, LocalId> = p
        .captures
        .as_ref()
        .map(|(_, l)| l.clone())
        .unwrap_or_default();
    if let Some((sm, _)) = &p.captures {
        if !p.extract.is_empty() {
            let m = w
                .method(*sm)
                .and_then(|pos| util::method_at_mut(unit, pos))?;
            // All or nothing: a failed extraction restores the method.
            let saved = m.body.clone();
            for (prov, f, ty, copy) in &p.extract {
                let hint = util::field_name(facts, *f)
                    .and_then(|n| n.strip_prefix("val$"))
                    .and_then(|n| facts.symbols().lookup_string(n));
                let extracted = util::new_var(&mut m.body, ty.clone(), hint)
                    .filter(|l| extract_before(&mut m.body.stmts, *prov, *f, *l, *copy, p, facts));
                let Some(l) = extracted else {
                    m.body = saved;
                    return None;
                };
                captured.insert(*f, l);
            }
        }
    }
    // Hide the fields, found by their positions (a scan of the unit per class would make
    // the pass quadratic in the classes).
    for f in p.fields.keys() {
        w.hide(
            unit,
            MemberKey::Field(*f),
            HiddenReason::absorbed(HideKind::InnerClassField, MemberKey::Class(p.id)),
        );
    }
    // The class's own code: constructors lose stores and parameters; `this.f` reads become
    // `Outer.this` and captured locals.
    let outer_of = |f: &FieldId| match p.fields.get(f) {
        Some(Synthetic::Outer(t) | Synthetic::Enclosing(t)) => Some(*t),
        _ => None,
    };
    if let Some(c) = unit.classes.get_mut(p.class) {
        let mut ctor_folds: Vec<dexrs_ast::JavaFold> = Vec::new();
        for member in &mut c.members {
            let dexrs_ast::MemberAst::Method(m) = member else {
                continue;
            };
            // Captured locals of this method's table, added on first use.
            let mut cap_locals: BTreeMap<FieldId, LocalId> = BTreeMap::new();
            // The class creating itself passes its own fields for what the constructors no
            // longer take (`plan` proved it): those arguments go before their reads change.
            if p.nesting != Nesting::Member {
                walk::rewrite_exprs(&mut m.body.stmts, |e| {
                    let ExprKind::New {
                        ctor: Some(x),
                        args,
                        outer: None,
                        body: None,
                        ..
                    } = &mut e.kind
                    else {
                        return false;
                    };
                    let Some(mine) = p.provides.get(x) else {
                        return false;
                    };
                    if args.len() != util::param_types(facts, *x).len() {
                        return false;
                    }
                    let drop: Vec<usize> = mine.values().copied().collect();
                    util::drop_args(args, &drop);
                    true
                });
            }
            if m.kind == dexrs_ast::MethodKind::Constructor {
                if let Some(mine) = p.provides.get(&m.id) {
                    let dropped: Vec<usize> = mine.values().copied().collect();
                    // Other uses of a dropped parameter read the field's value.
                    let mut subst: BTreeMap<LocalId, Expr> = BTreeMap::new();
                    for (f, pos) in mine {
                        let Some(l) = m.params.get(*pos).map(|x| x.local) else {
                            continue;
                        };
                        let value = if let Some(Synthetic::Outer(t) | Synthetic::Enclosing(t)) =
                            p.fields.get(f)
                        {
                            util::outer_this(*t)
                        } else {
                            let Some(cl) = captured_local(m, &mut cap_locals, *f, &captured, p)
                            else {
                                continue;
                            };
                            Expr::local(cl, p.field_types.get(f).cloned().unwrap_or(JType::Null))
                        };
                        subst.insert(l, value);
                    }
                    // The outer instance's parameters: a null check of one before the call
                    // (`Objects.requireNonNull(p)`, `p.getClass()`) is what Java does at the
                    // creation (`o.new In(..)`, `o.super(..)` check `o`; `Outer.this` is
                    // never null), so it goes with the store.
                    let outer_params: Vec<LocalId> = mine
                        .iter()
                        .filter(|(f, _)| matches!(p.fields.get(f), Some(Synthetic::Outer(_))))
                        .filter_map(|(_, pos)| m.params.get(*pos).map(|x| x.local))
                        .collect();
                    // Drop the stores (other statements before the call stay, for the
                    // constructor-prologue pass), and the arguments of a this(..) call.
                    if let Some(at) = util::ctor_call_at(&m.body.stmts) {
                        let post = p.post.get(&m.id).copied().unwrap_or(0);
                        let mut kept = Vec::new();
                        for (i, s) in std::mem::take(&mut m.body.stmts).into_iter().enumerate() {
                            let store = walk::as_assignment(&s)
                                .and_then(|(t, _)| util::this_field(t))
                                .is_some_and(|f| p.fields.contains_key(&f));
                            let dropped = (i < at
                                && (store
                                    || outer_params.iter().any(|l| is_null_check(&s, *l, facts))))
                                || (i > at && i <= at + post && store);
                            if !dropped {
                                kept.push(s);
                            }
                        }
                        m.body.stmts = kept;
                    }
                    if let Some(Stmt::CtorCall {
                        kind: dexrs_ast::CtorKind::This,
                        ctor: Some(y),
                        args,
                        ..
                    }) = m
                        .body
                        .stmts
                        .iter_mut()
                        .find(|s| matches!(s, Stmt::CtorCall { .. }))
                    {
                        if let Some(theirs) = p.provides.get(y) {
                            let drop: Vec<usize> = theirs.values().copied().collect();
                            util::drop_args(args, &drop);
                        }
                    }
                    util::subst_locals(&mut m.body.stmts, &subst);
                    util::drop_params(m, &dropped);
                    // Record the dropped parameters and their field stores for the verifier
                    // (`docs/KOTLIN.md` §8, `docs/VERIFY.md` §2.1); Java output ignores it.
                    let mut pairs: Vec<(u32, FieldId)> = mine
                        .iter()
                        .filter_map(|(&f, &pos)| u32::try_from(pos).ok().map(|p| (p, f)))
                        .collect();
                    pairs.sort_unstable();
                    if !pairs.is_empty() {
                        ctor_folds.push(dexrs_ast::JavaFold::CtorParams {
                            ctor: m.id,
                            dropped: pairs.iter().map(|&(pos, _)| pos).collect(),
                            stores: pairs.iter().map(|&(_, f)| f).collect(),
                        });
                    }
                }
            }
            // Reads of the fields.
            let body_locals_len = m.body.locals.len();
            let mut pending: Vec<(FieldId, LocalId)> = Vec::new();
            walk::rewrite_exprs(&mut m.body.stmts, |e| {
                let Some(f) = util::this_field(e) else {
                    return false;
                };
                if let Some(t) = outer_of(&f) {
                    walk::replace_expr(e, util::outer_this(t));
                    return true;
                }
                if p.fields.get(&f) != Some(&Synthetic::Capture) {
                    return false;
                }
                let l = if let Some(l) = cap_locals.get(&f) {
                    *l
                } else if let Some((_, l)) = pending.iter().find(|(x, _)| *x == f) {
                    *l
                } else {
                    let Ok(i) = u32::try_from(body_locals_len + pending.len()) else {
                        return false;
                    };
                    let l = LocalId(i);
                    pending.push((f, l));
                    l
                };
                let ty = p.field_types.get(&f).cloned().unwrap_or(JType::Null);
                walk::replace_expr(e, Expr::local(l, ty));
                true
            });
            for (f, l) in pending {
                let Some(outer_local) = captured.get(&f) else {
                    continue;
                };
                let ty = p.field_types.get(&f).cloned().unwrap_or(JType::Null);
                let mut d = LocalDecl::var(ty);
                d.role = LocalRole::Captured(*outer_local);
                debug_assert_eq!(m.body.locals.len(), l.index());
                m.body.locals.push(d);
            }
        }
        c.folds.extend(ctor_folds);
    }
    Some(captured)
}

/// Rewrites, in one walk over the unit, what the plans change outside their classes: reads
/// of an outer instance through `C.this`, creation sites and subclasses' `super(..)` calls.
/// Returns the locals that qualify a creation, with the code holding it.
fn rewrite_sites(
    unit: &mut UnitAst,
    facts: &UnitFacts<'_>,
    plans: &[Plan],
    copies: &BTreeMap<(MethodId, LocalId), FieldId>,
) -> Vec<(LocalId, Owner)> {
    // Outer fields: field -> (its class, the enclosing class).
    let mut outer_fields: BTreeMap<FieldId, (TypeId, TypeId)> = BTreeMap::new();
    // Constructors -> the plan holding them.
    let mut ctor_plan: BTreeMap<MethodId, usize> = BTreeMap::new();
    // Fields of nested classes through which their code reads an outer instance:
    // (class, field).
    let mut chains: BTreeSet<(TypeId, FieldId)> = BTreeSet::new();
    for (i, p) in plans.iter().enumerate() {
        for (f, k) in &p.fields {
            if let Synthetic::Outer(t) | Synthetic::Enclosing(t) = k {
                outer_fields.insert(*f, (p.ty, *t));
            }
        }
        chains.extend(
            p.chains
                .iter()
                .filter_map(|(oc, g)| unit.classes.get(*oc).map(|c| (c.ty, *g))),
        );
        for x in p.provides.keys() {
            ctor_plan.insert(*x, i);
        }
    }
    let outer_of = |p: &Plan| {
        p.fields.iter().find_map(|(f, k)| match k {
            Synthetic::Outer(t) => Some((*f, *t)),
            Synthetic::Capture | Synthetic::Enclosing(_) => None,
        })
    };
    let mut qualified: Vec<(LocalId, Owner)> = Vec::new();
    util::rewrite_unit_exprs(unit, &mut |class, owner, e| match &mut e.kind {
        ExprKind::Field {
            obj: Some(obj),
            field,
        } => {
            let Some((holder, t)) = outer_fields.get(field).copied() else {
                return false;
            };
            let through = match &obj.kind {
                ExprKind::OuterThis(x) => *x == holder,
                // `this.g.f` in a nested class whose field `g` holds its enclosing instance.
                ExprKind::Field {
                    obj: Some(inner),
                    field: g,
                } => matches!(inner.kind, ExprKind::This) && chains.contains(&(class, *g)),
                // A local that only holds `this.g`.
                ExprKind::Local(l) => match owner {
                    Owner::Method(m) => copies
                        .get(&(m, *l))
                        .is_some_and(|g| chains.contains(&(class, *g))),
                    _ => false,
                },
                _ => false,
            };
            if !through {
                return false;
            }
            walk::replace_expr(e, util::outer_this(t));
            true
        }
        ExprKind::New {
            ctor: Some(x),
            args,
            ty,
            outer,
            body: None,
            ..
        } => {
            let Some(p) = ctor_plan.get(x).and_then(|i| plans.get(*i)) else {
                return false;
            };
            let Some(mine) = p.provides.get(x) else {
                return false;
            };
            if outer.is_some() || args.len() != util::param_types(facts, *x).len() {
                return false;
            }
            let found = outer_of(p);
            let o = found
                .and_then(|(f, _)| mine.get(&f))
                .and_then(|pos| args.get(*pos))
                .cloned();
            let drop: Vec<usize> = mine.values().copied().collect();
            util::drop_args(args, &drop);
            if let Some(o) = o {
                if p.nesting == Nesting::Member
                    && !implicit_outer(facts, &o, class, found.map(|x| x.1))
                {
                    if let Some(l) = walk::as_local(&o) {
                        qualified.push((l, owner));
                    }
                    let enclosing = found.map(|x| x.1);
                    let o = lookup_qualifier(facts, o, enclosing, ty);
                    *outer = Some(Box::new(qualifier(o, enclosing)));
                }
            }
            true
        }
        _ => false,
    });
    // super(..) of subclasses.
    util::for_each_code_mut(unit, &mut |_, class, _, code| {
        let util::CodeMut::Body(body) = code else {
            return;
        };
        for s in &mut body.stmts {
            let Stmt::CtorCall {
                ctor: Some(x),
                args,
                outer,
                kind: dexrs_ast::CtorKind::Super,
                ..
            } = s
            else {
                continue;
            };
            let Some(p) = ctor_plan.get(x).and_then(|i| plans.get(*i)) else {
                continue;
            };
            let Some(mine) = p.provides.get(x) else {
                continue;
            };
            if outer.is_some() {
                continue;
            }
            let found = outer_of(p);
            let o = found
                .and_then(|(f, _)| mine.get(&f))
                .and_then(|pos| args.get(*pos))
                .cloned();
            let drop: Vec<usize> = mine.values().copied().collect();
            util::drop_args(args, &drop);
            if let Some(o) = o {
                if !implicit_super_outer(facts, &o, class, found.map(|x| x.1)) {
                    // A stub's or a synthesised constructor's `super(null, ..)`.
                    *outer = Some(qualifier(o, found.map(|x| x.1)));
                }
            }
        }
    });
    qualified
}

/// Declares the local classes of `group` (plan index and captured locals of each) in
/// method `sm`, which creates them, each before the first reference to it, from one scan of
/// the method charged to `fuel`; each list holding declarations is rebuilt once. Returns
/// the plans placed.
fn place_locals(
    unit: &mut UnitAst,
    facts: &UnitFacts<'_>,
    sm: MethodId,
    group: &[(usize, Vec<LocalId>)],
    plans: &[Plan],
    w: &Where,
    fuel: &mut Fuel,
) -> BTreeSet<usize> {
    let mut placed: BTreeSet<usize> = BTreeSet::new();
    let Some(m) = w.method(sm).and_then(|pos| util::method_at_mut(unit, pos)) else {
        return placed;
    };
    if fuel.consume(Scan::cost(m)).is_err() {
        return placed;
    }
    let tys: BTreeSet<TypeId> = group
        .iter()
        .filter_map(|(i, _)| plans.get(*i).map(|p| p.ty))
        .collect();
    // A fresh variable precedes the statement that creates the class, and with it in place
    // the first reference comes after it.
    let scan = Scan::new(facts, m, &tys);
    // Per list: the index each declaration goes before, in plan order.
    let mut by_list: BTreeMap<Path, Vec<(usize, usize, usize)>> = BTreeMap::new();
    for (order, (i, caps)) in group.iter().enumerate() {
        let Some(p) = plans.get(*i) else {
            continue;
        };
        if let Some((path, index)) = placement(m, &scan, p.ty, caps, &[]) {
            by_list.entry(path).or_default().push((index, order, *i));
        }
    }
    // A list nested in a statement of another comes after it in path order: rebuilding the
    // lists from the last moves no statement a list still to rebuild is reached through.
    for (path, mut items) in by_list.into_iter().rev() {
        items.sort_unstable();
        let Some(list) = list_at_mut(&mut m.body.stmts, &path) else {
            continue;
        };
        let old = std::mem::take(list);
        let mut out = Vec::with_capacity(old.len() + items.len());
        let mut pending = items.into_iter().peekable();
        for (j, s) in old.into_iter().enumerate() {
            while let Some((_, _, i)) = pending.next_if(|(index, _, _)| *index <= j) {
                if let Some(p) = plans.get(i) {
                    out.push(Stmt::LocalClass(p.id));
                    placed.insert(i);
                }
            }
            out.push(s);
        }
        for (_, _, i) in pending {
            if let Some(p) = plans.get(i) {
                out.push(Stmt::LocalClass(p.id));
                placed.insert(i);
            }
        }
        *list = out;
    }
    for i in &placed {
        let Some(p) = plans.get(*i) else {
            continue;
        };
        if p.nesting == Nesting::Anonymous {
            if let Some(c) = unit.classes.get_mut(p.class) {
                c.comments.push(ANONYMOUS_AS_LOCAL.into());
            }
        }
    }
    placed
}

/// The captured local of field `f` in method `m`'s table, added on first use, typed by the
/// field (legalise retypes it as the variable it names, `docs/DECOMPILE.md` §8).
fn captured_local(
    m: &mut MethodAst,
    mine: &mut BTreeMap<FieldId, LocalId>,
    f: FieldId,
    captured: &BTreeMap<FieldId, LocalId>,
    p: &Plan,
) -> Option<LocalId> {
    if let Some(l) = mine.get(&f) {
        return Some(*l);
    }
    let outer = captured.get(&f)?;
    let ty = p.field_types.get(&f).cloned().unwrap_or(JType::Null);
    let mut d = LocalDecl::var(ty);
    d.role = LocalRole::Captured(*outer);
    let l = m.body.add_local(d)?;
    mine.insert(f, l);
    Some(l)
}

/// Whether `o`, the outer argument of a creation in code of class `site`, is the instance
/// Java passes implicitly to an unqualified `new In(..)` of an inner member class of
/// `outer` (JLS §15.9.2: the instance of the innermost lexically enclosing class, the site
/// class included, of which `In` is a member, inheritance counted): `this` in `outer`
/// itself, or `Outer.this` when no class from `site` out to `outer` may have `In` as a
/// member ([`unshadowed`]). Otherwise the creation stays qualified, `Outer.this.new In(..)`.
fn implicit_outer(facts: &UnitFacts<'_>, o: &Expr, site: TypeId, outer: Option<TypeId>) -> bool {
    match o.kind {
        ExprKind::This => Some(site) == outer,
        ExprKind::OuterThis(t) => Some(t) == outer && unshadowed(facts, site, t),
        _ => false,
    }
}

/// Whether `o`, the outer argument of a `super(..)` call in a constructor of class `class`
/// to a constructor of an inner member class of `outer`, is the instance an unqualified
/// call passes (JLS §8.8.7.1, the same rule as a creation's): `Outer.this` when no class
/// from `class` out to `outer` may have the superclass as a member ([`unshadowed`]).
fn implicit_super_outer(
    facts: &UnitFacts<'_>,
    o: &Expr,
    class: TypeId,
    outer: Option<TypeId>,
) -> bool {
    matches!(o.kind, ExprKind::OuterThis(t) if Some(t) == outer && unshadowed(facts, class, t))
}

/// The most lexically enclosing classes [`unshadowed`] walks.
const NESTING_BOUND: usize = 64;

/// Whether no class on the lexical path from `from` (included) out to `t` (excluded) is,
/// or may be, a subclass of `t`: such a class inherits `t`'s member classes, so that an
/// unqualified creation of one binds that class's instance. `false` when the path does not
/// reach `t` within [`NESTING_BOUND`] classes.
fn unshadowed(facts: &UnitFacts<'_>, from: TypeId, t: TypeId) -> bool {
    let mut k = from;
    for _ in 0..NESTING_BOUND {
        if k == t {
            return true;
        }
        if facts.program.is_subtype(k, t) != Subtype::No {
            return false;
        }
        let Some(next) = util::outer_class(facts, k) else {
            return false;
        };
        k = next;
    }
    false
}

/// Declares a fresh variable `l` with the captured argument of the creation site `prov`
/// (field `f`) as initialiser, right before the statement holding the site, and makes the
/// site read it. Returns whether it found the site.
#[allow(
    clippy::too_many_arguments,
    reason = "the site, the field, the variables and the plan of one extraction"
)]
fn extract_before(
    stmts: &mut Vec<Stmt>,
    prov: Provenance,
    f: FieldId,
    l: LocalId,
    copy: Option<LocalId>,
    p: &Plan,
    facts: &UnitFacts<'_>,
) -> bool {
    let mut done = false;
    let mut refused = false;
    walk::rewrite_stmt_lists(stmts, |list| {
        if done || refused {
            return false;
        }
        let Some(i) = list.iter().position(|s| holds_site(s, prov)) else {
            return false;
        };
        let Some(s) = list.get_mut(i) else {
            return false;
        };
        // A copy of a variable assigned elsewhere must read the value the creation reads:
        // the statement runs its expressions once (no loop condition or update re-evaluates
        // the creation) and assigns the variable nowhere (so not before the creation).
        if let Some(x) = copy {
            if !runs_once(s) || assigns(s, x) {
                refused = true;
                return false;
            }
        }
        let mut value: Option<Expr> = None;
        walk::stmt_parts_mut(s, &mut |part| {
            if let walk::PartMut::Expr(e) = part {
                walk::rewrite_expr_tree(e, |x| {
                    if value.is_some() || x.prov != Some(prov) {
                        return false;
                    }
                    let ExprKind::New {
                        ctor: Some(c),
                        args,
                        ..
                    } = &mut x.kind
                    else {
                        return false;
                    };
                    let Some(pos) = p.provides.get(c).and_then(|m| m.get(&f)) else {
                        return false;
                    };
                    let Some(a) = args.get_mut(*pos) else {
                        return false;
                    };
                    let ty = a.ty.clone();
                    value = Some(std::mem::replace(a, Expr::local(l, ty)));
                    true
                });
            }
        });
        let Some(v) = value else {
            return false;
        };
        list.insert(
            i,
            Stmt::Declare {
                local: l,
                init: Some(v),
            },
        );
        done = true;
        let _ = facts;
        true
    });
    done
}

/// Whether statement `s` evaluates each of its own expressions (not those of nested
/// statements) at most once each time it runs: an expression statement, a declaration, a
/// `return`, a `throw`, the condition of an `if` or the selector of a `switch`; not a loop.
fn runs_once(s: &Stmt) -> bool {
    matches!(
        s,
        Stmt::Expr(_)
            | Stmt::Declare { .. }
            | Stmt::Return(_)
            | Stmt::Throw(_)
            | Stmt::If { .. }
            | Stmt::Switch { .. }
    )
}

/// Whether statement `s` (with what it nests) assigns or increments local `x`, or holds a
/// walk too deep to tell.
fn assigns(s: &Stmt, x: LocalId) -> bool {
    let mut hit = false;
    let w = walk::for_each_expr(std::slice::from_ref(s), &mut |e| {
        let target = match &e.kind {
            ExprKind::Assign { target, .. } => Some(target),
            ExprKind::Unary { op, e: target } if op.is_increment() => Some(target),
            _ => None,
        };
        hit |= target.is_some_and(|t| walk::as_local(t) == Some(x));
    });
    hit || w.truncated
}

/// Whether constructor `m` stores its parameter `l` into a synthetic instance field of
/// `this` (an outer instance or capture its class's own plan may drop with the parameter).
fn stores_param(unit: &UnitAst, m: &MethodAst, l: LocalId) -> bool {
    if util::param_index(m, l).is_none() {
        return false;
    }
    m.body.stmts.iter().any(|s| {
        walk::as_assignment(s).is_some_and(|(t, v)| {
            util::this_field(t).is_some_and(|f| {
                unit.field(f)
                    .is_some_and(|(_, x)| x.access.is_synthetic() && !x.access.is_static())
            }) && walk::as_local(strip_repairs(v)) == Some(l)
        })
    })
}

/// Whether field `g` of the class at `oc` holds that class's enclosing instance, an instance
/// of `outer` (the class it is nested in), so that `this.g.f` in its code reads what
/// `outer.this.f` does (for a field `f` of `outer`): the class is nested in `outer` outside
/// static code; `g` is a synthetic instance field of type `outer`; every constructor is
/// structured and stores `g` once from a parameter before its constructor call (or right
/// after it where the lifted code stores it before), and nothing else writes it; every
/// creation passes the enclosing instance there (`this` of `outer`, or `outer.this`), or,
/// inside the class itself, `this.g`; no subclass calls its constructors; and every
/// reference to the constructors and to `g` lies in the unit. The class prints inside
/// `outer` wherever it goes (in a method of `outer`, or as an inner member class whose
/// creations pass `this` implicitly), and its enclosing instance is then the instance `g`
/// holds.
fn enclosing_field(
    unit: &UnitAst,
    facts: &UnitFacts<'_>,
    index: &Index,
    oc: usize,
    g: FieldId,
    outer: TypeId,
    work: &mut u64,
) -> bool {
    let Some(k) = unit.classes.get(oc) else {
        return false;
    };
    if util::outer_class(facts, k.ty) != Some(outer) {
        return false;
    }
    let static_context = match util::enclosing(facts, k.ty) {
        Enclosing::Method(m) => {
            util::method_access(facts, m).is_none_or(dexrs_model::AccessFlags::is_static)
        }
        Enclosing::Class(_) => facts
            .program
            .class_decl(k.ty)
            .is_none_or(|d| d.access.is_static()),
        Enclosing::None => true,
    };
    if static_context {
        return false;
    }
    let field_ok = k.fields().any(|f| {
        f.id == g
            && f.hidden.is_none()
            && !f.access.is_static()
            && f.access.is_synthetic()
            && util::field_type(facts, g) == Some(outer)
    });
    if !field_ok || !facts.all_refs_in_unit(RefKey::Field(g)) {
        return false;
    }
    let ctors: Vec<&MethodAst> = util::ctors(k).collect();
    if ctors.is_empty() || ctors.iter().any(|m| !util::has_code(m)) {
        return false;
    }
    let mut positions: BTreeMap<MethodId, usize> = BTreeMap::new();
    for m in &ctors {
        *work = work.saturating_add(m.body.stmts.len() as u64);
        let Some(at) = util::ctor_call_at(&m.body.stmts) else {
            return false;
        };
        let mut found: Vec<usize> = Vec::new();
        for (i, s) in m.body.stmts.iter().enumerate() {
            let Some((t, v)) = walk::as_assignment(s) else {
                continue;
            };
            if util::this_field(t) != Some(g) {
                continue;
            }
            let before = i < at || {
                *work = work.saturating_add(entry_size(facts, m.id));
                stored_before_call(facts, m.id, g)
            };
            match stored_param(m, v) {
                Some(p) if before => found.push(p),
                _ => return false,
            }
        }
        let [p] = found.as_slice() else {
            return false;
        };
        positions.insert(m.id, *p);
        if !facts.all_refs_in_unit(RefKey::Method(m.id)) {
            return false;
        }
    }
    if index.writes.get(&g).copied().unwrap_or(0) != ctors.len() {
        return false;
    }
    for (x, p) in &positions {
        if index
            .ctor_calls
            .get(x)
            .is_some_and(|v| v.iter().any(|c| *c != oc))
        {
            return false;
        }
        let news = index.news.get(x).map(Vec::as_slice).unwrap_or_default();
        *work = work.saturating_add(news.len() as u64);
        for (site, _, e) in news {
            let ExprKind::New { args, .. } = &e.kind else {
                return false;
            };
            if args.len() != util::param_types(facts, *x).len() {
                return false;
            }
            let Some(a) = args.get(*p) else {
                return false;
            };
            let site_class = unit.classes.get(*site).map(|c| c.ty);
            let own = *site == oc && util::this_field(strip_repairs(a)) == Some(g);
            if !own && !is_enclosing_instance(a, site_class, Some(outer)) {
                return false;
            }
        }
    }
    true
}

/// Turns the captures of a local or anonymous class (at `ci`, nested in `outer`) whose
/// argument at every creation outside the class is the same enclosing instance `T.this`
/// into [`Synthetic::Enclosing`] fields, every creation lying in `outer`'s code (the class is
/// declared in it), and `T` being `outer` or a class enclosing it. (A capture of `this`
/// itself stays a captured variable: `this` is no `T.this` the class could name when it is
/// a `T` itself.) Inside the class `T.this` denotes that same instance:
/// the class prints inside `outer`, whose code it is created in, and an enclosing instance
/// never changes. A creation inside the class itself passes the field (checked by `plan`).
fn enclosing_captures(
    unit: &UnitAst,
    facts: &UnitFacts<'_>,
    ci: usize,
    outer: Option<TypeId>,
    provides: &BTreeMap<MethodId, BTreeMap<FieldId, usize>>,
    sites: &[&(usize, Owner, Expr)],
    fields: &mut BTreeMap<FieldId, Synthetic>,
) {
    let Some(outer) = outer else {
        return;
    };
    let Some(ty) = unit.classes.get(ci).map(|c| c.ty) else {
        return;
    };
    if util::is_coroutine_machinery(facts, ty) {
        return;
    }
    // The classes `outer` is nested in, from `outer` outwards.
    let mut enclosing: Vec<TypeId> = vec![outer];
    while let Some(next) = enclosing.last().and_then(|t| util::outer_class(facts, *t)) {
        if enclosing.contains(&next) || enclosing.len() > 64 {
            break;
        }
        enclosing.push(next);
    }
    let captures: Vec<FieldId> = fields
        .iter()
        .filter(|(_, k)| **k == Synthetic::Capture)
        .map(|(f, _)| *f)
        .collect();
    for f in captures {
        let mut seen: Option<TypeId> = None;
        let mut ok = true;
        let mut outside = 0usize;
        for (oc, _, e) in sites {
            if *oc == ci {
                continue;
            }
            outside += 1;
            let ExprKind::New {
                ctor: Some(x),
                args,
                ..
            } = &e.kind
            else {
                ok = false;
                break;
            };
            let site_class = unit.classes.get(*oc).map(|c| c.ty);
            let t = provides
                .get(x)
                .and_then(|mine| mine.get(&f))
                .and_then(|p| args.get(*p))
                .and_then(|a| match strip_repairs(a).kind {
                    ExprKind::OuterThis(t) => Some(t),
                    _ => None,
                });
            let fits = site_class == Some(outer)
                && t.is_some_and(|t| enclosing.contains(&t))
                && (seen.is_none() || seen == t);
            if !fits {
                ok = false;
                break;
            }
            seen = t;
        }
        if let (true, Some(t), 1..) = (ok, seen, outside) {
            fields.insert(f, Synthetic::Enclosing(t));
        }
    }
}

/// Removes `Objects.requireNonNull(x);`, for each `x` of `xs`, where it stands right before
/// a statement whose first evaluation is the qualified creation `x.new In(..)`, in one walk.
fn absorb_null_checks(stmts: &mut Vec<Stmt>, xs: &BTreeSet<LocalId>, facts: &UnitFacts<'_>) {
    walk::rewrite_stmt_lists(stmts, |list| {
        let drop: Vec<bool> = (0..list.len())
            .map(|i| {
                let x = list
                    .get(i)
                    .and_then(|s| null_check_of(s, facts))
                    .filter(|x| xs.contains(x));
                x.is_some_and(|x| {
                    list.get(i + 1)
                        .is_some_and(|s| starts_with_qualified_new(s, x))
                })
            })
            .collect();
        if !drop.contains(&true) {
            return false;
        }
        let mut k = 0;
        list.retain(|_| {
            let keep = !drop.get(k).copied().unwrap_or(false);
            k += 1;
            keep
        });
        true
    });
}

/// Whether `s` is `Objects.requireNonNull(x);` (or `x.getClass();`) as a statement.
pub(crate) fn is_null_check(s: &Stmt, x: LocalId, facts: &UnitFacts<'_>) -> bool {
    null_check_of(s, facts) == Some(x)
}

/// The variable `x` when `s` is `Objects.requireNonNull(x);` (or `x.getClass();`) as a
/// statement.
pub(crate) fn null_check_of(s: &Stmt, facts: &UnitFacts<'_>) -> Option<LocalId> {
    let Stmt::Expr(e) = s else {
        return None;
    };
    let ExprKind::Call {
        target: InvokeTarget::Method(m),
        recv,
        args,
        ..
    } = &e.kind
    else {
        return None;
    };
    let require = util::is_method(
        facts,
        *m,
        "Ljava/util/Objects;",
        "requireNonNull",
        "(Ljava/lang/Object;)Ljava/lang/Object;",
    ) && recv.is_none();
    if require {
        return match args.as_slice() {
            [a] => walk::as_local(walk::strip_casts(a)),
            _ => None,
        };
    }
    let get_class = util::method_name(facts, *m) == Some("getClass") && args.is_empty();
    if get_class {
        return recv.as_deref().and_then(walk::as_local);
    }
    None
}

/// Whether the first thing `s` evaluates is `x.new In(..)`, or `s` is `x.super(..)`.
fn starts_with_qualified_new(s: &Stmt, x: LocalId) -> bool {
    if let Stmt::CtorCall { outer: Some(o), .. } = s {
        return walk::as_local(o) == Some(x);
    }
    let (Stmt::Return(Some(e))
    | Stmt::Expr(e)
    | Stmt::Throw(e)
    | Stmt::Declare { init: Some(e), .. }) = s
    else {
        return false;
    };
    let e = match &e.kind {
        ExprKind::Assign {
            target,
            value,
            op: None,
        } if walk::as_local(target).is_some() => value,
        _ => e,
    };
    matches!(
        &walk::strip_casts(e).kind,
        ExprKind::New { outer: Some(o), .. } if walk::as_local(o) == Some(x)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn child_lists_and_their_mutable_twins_agree() {
        let mut s = Stmt::If {
            cond: Expr::lit(dexrs_ast::Literal::Bool(true), JType::BOOLEAN),
            then: vec![Stmt::Return(None)],
            else_: vec![],
        };
        assert_eq!(child_lists(&s).len(), 2);
        assert_eq!(child_list_mut(&mut s, 0).map(|l| l.len()), Some(1));
        assert_eq!(child_list_mut(&mut s, 1).map(|l| l.len()), Some(0));
        assert!(child_list_mut(&mut s, 2).is_none());
        let mut stmts = vec![s];
        let l = list_at_mut(&mut stmts, &[(0, 0)]).unwrap();
        l.insert(0, Stmt::Comment("x".into()));
        assert_eq!(list_at(&stmts, &[(0, 0)]).map(<[Stmt]>::len), Some(2));
    }
}
