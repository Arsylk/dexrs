//! The adjacent try statements pass (`docs/DECOMPILE.md` §8.1):
//! `try { A } catch (E e) { H } try { B } catch (E e) { H }` becomes
//! `try { A B } catch (E e) { H }`.
//!
//! Obfuscators (the `InvocationTargetException` handlers of `AliCrackme_1`, OLLVM-style code) cover
//! each instruction with its own handler, and the structurer prints one try statement per
//! covered statement. A run of try statements of one list merges when:
//!
//! - they have the same catch clauses in the same order (the same types, each handler equal
//!   to the first statement's up to the name of its catch variable), no resources and no
//!   `finally`;
//! - every handler cannot complete normally (it ends in `throw`, `return`, or a `break` or
//!   `continue` whose target lies outside the list: the try statements are items of the
//!   list, not labeled, so no jump of a handler targets one of them or a statement between
//!   them);
//! - no handler assigns a `final` local (definite unassignment would change);
//! - the statements between them are absorbed into the merged body: when every caught class
//!   is a checked exception class ([`checked_class`]), statements that cannot throw an
//!   instance of one ([`Throws`]) and can complete normally; otherwise only inert ones
//!   (declarations without initialiser or with a literal one, comments);
//! - every try body but the last can complete normally, and the declarations whose scope
//!   the merge widens collide with no other declaration ([`Tracker`]).
//!
//! # Exactness
//!
//! An exception from `A` runs `H`, which leaves the list in both forms, so what follows is
//! skipped in both; an exception from a statement between them is not an instance of a
//! caught class and propagates past the merged statement as it did; an exception from `B`
//! runs the first statement's handler, which is the same code; an exception `H` throws is
//! caught by neither form (a handler's exceptions are not caught by its siblings). Without
//! exceptions the same statements run in the same order.
//!
//! # Declarations
//!
//! A declaration between the try statements moves into the merged body, which narrows its
//! scope. When its local is used outside the merged body (counted over the whole method
//! body, [`Refs`]) it stays before the merged statement instead: unchanged when it has no
//! initialiser or a literal one (whose evaluation has no effect), else split into `T x;`
//! before and `x = init;` in place (the assignment is at the top level of the body and every
//! handler cannot complete normally, so the local stays definitely assigned after the
//! statement). Then the declarations the structurer put before a try statement only to share
//! their local with the next one move back to their first assignment: a `T x;` or
//! `T x = <literal>;` directly before the merged statement whose local is used only in the
//! merged body, and such a declaration at the top level of the merged body, become
//! `T x = e;` at the local's first (top-level, plain) assignment, when no statement before
//! it names the local. A body with a local or anonymous class (whose methods read captured
//! locals through their own tables) moves no declaration into a narrower scope.
//!
//! Each merge removes a try statement, so the pass terminates.
//!
//! [`checked_class`]: crate::tidy::catches::checked_class

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use dexrs_ast::{
    CatchClause, Expr, ExprKind, JType, LocalDecl, LocalId, Stmt, UnitAst, can_complete_normally,
};
use dexrs_ir::Fuel;
use dexrs_model::{Symbols, TypeId};

use crate::driver::Pass;
use crate::expr::cx::{Cx, rewrite_code};
use crate::facts::UnitFacts;
use crate::tidy::catches::{
    Throws, all_checked, assignment_of, is_literal, joinable_declaration, names_in, opaque_locals,
};
use crate::tidy::util::{
    ListAt, ListKind, declared_deep, hint_of, remove_sorted, rewrite_lists, writes_where,
};
use crate::walk;

/// Adjacent try statements with the same handlers, merged.
pub(crate) struct AdjacentTries;

impl Pass for AdjacentTries {
    fn name(&self) -> &'static str {
        "adjacent try statements"
    }

    fn run(&self, unit: &mut UnitAst, facts: &UnitFacts<'_>, fuel: &mut Fuel) -> bool {
        rewrite_code(
            unit,
            facts,
            fuel,
            |m| two_tries(&m.body.stmts),
            |s| two_tries(&s.body.stmts),
            |cx, stmts| {
                let opaque = opaque_locals(stmts);
                let Some(mut refs) = Refs::count(cx, stmts) else {
                    return false;
                };
                rewrite_lists(stmts, ListKind::Body, &mut |list, at| {
                    merge_list(cx, list, at, opaque, &mut refs)
                })
                .0
            },
        )
    }

    fn run_tracking(
        &self,
        unit: &mut UnitAst,
        facts: &UnitFacts<'_>,
        fuel: &mut Fuel,
    ) -> Option<(bool, Vec<dexrs_model::MethodId>)> {
        Some(crate::expr::cx::track_pass(|| self.run(unit, facts, fuel)))
    }
}

/// Whether `stmts` hold at least two try statements (a walk cut short answers yes).
fn two_tries(stmts: &[Stmt]) -> bool {
    let mut n = 0u32;
    let w = walk::for_each_stmt(stmts, &mut |s| {
        if matches!(s, Stmt::Try { .. }) {
            n = n.saturating_add(1);
        }
    });
    n >= 2 || w.truncated
}

// ---------------------------------------------------------------------------------------
// Uses

/// How many times each local is named in the whole body (reads, writes and declarations,
/// lambda bodies included), kept up to date as the pass rewrites lists.
struct Refs {
    total: Vec<u32>,
}

impl Refs {
    /// The counts over `stmts`; `None` when the walk was cut short or the fuel ran out.
    fn count(cx: &Cx<'_>, stmts: &[Stmt]) -> Option<Self> {
        let mut total = vec![0u32; cx.locals.len()];
        let w = names_in(stmts, |l| {
            if let Some(n) = total.get_mut(l.index()) {
                *n = n.saturating_add(1);
            }
        });
        (!w.truncated && cx.charge(w.nodes as u64 + 1)).then_some(Self { total })
    }

    fn get(&self, l: LocalId) -> u32 {
        self.total.get(l.index()).copied().unwrap_or(u32::MAX)
    }

    fn add(&mut self, l: LocalId, n: u32) {
        if let Some(t) = self.total.get_mut(l.index()) {
            *t = t.saturating_add(n);
        }
    }

    fn sub(&mut self, l: LocalId, n: u32) {
        if let Some(t) = self.total.get_mut(l.index()) {
            *t = t.saturating_sub(n);
        }
    }
}

/// Where each local is named in a statement list: how many times, and the positions of the
/// first two top-level statements that name it.
#[derive(Default)]
struct Named {
    count: BTreeMap<LocalId, u32>,
    first: BTreeMap<LocalId, (usize, Option<usize>)>,
    truncated: bool,
    nodes: u64,
}

impl Named {
    fn of(stmts: &[Stmt]) -> Self {
        let mut n = Self::default();
        for (i, s) in stmts.iter().enumerate() {
            let mut here: BTreeSet<LocalId> = BTreeSet::new();
            let w = names_in(std::slice::from_ref(s), |l| {
                *n.count.entry(l).or_insert(0) += 1;
                here.insert(l);
            });
            n.truncated |= w.truncated;
            n.nodes = n.nodes.saturating_add(w.nodes as u64);
            for l in here {
                n.first
                    .entry(l)
                    .and_modify(|e| {
                        if e.1.is_none() {
                            e.1 = Some(i);
                        }
                    })
                    .or_insert((i, None));
            }
        }
        n
    }

    fn count(&self, l: LocalId) -> u32 {
        self.count.get(&l).copied().unwrap_or(0)
    }
}

// ---------------------------------------------------------------------------------------
// Scopes

/// The declarations of the parts of a run so far, for the scope checks of the merge: a
/// try body's top-level declarations take the rest of the merged body as their scope, and a
/// declaration between the statements may move before the merged statement (its scope then
/// covers the parts before it).
struct Tracker<'a> {
    locals: &'a [LocalDecl],
    symbols: &'a Symbols,
    /// Every local the parts declare, anywhere.
    deep: BTreeSet<LocalId>,
    deep_names: BTreeSet<&'a str>,
    /// The locals the try bodies declare at their top level.
    widened: BTreeSet<LocalId>,
    widened_names: BTreeSet<&'a str>,
}

impl<'a> Tracker<'a> {
    fn new(locals: &'a [LocalDecl], symbols: &'a Symbols) -> Self {
        Self {
            locals,
            symbols,
            deep: BTreeSet::new(),
            deep_names: BTreeSet::new(),
            widened: BTreeSet::new(),
            widened_names: BTreeSet::new(),
        }
    }

    fn name(&self, l: LocalId) -> Option<&'a str> {
        hint_of(self.locals, self.symbols, l)
    }

    /// Counts local `l` as declared by an earlier part.
    fn declare(&mut self, l: LocalId) -> bool {
        self.deep.insert(l);
        if let Some(n) = self.name(l) {
            self.deep_names.insert(n);
        }
        true
    }

    /// Counts every local `stmts` declare as declared by an earlier part; `false` when the
    /// walk was cut short.
    fn declare_all(&mut self, stmts: &[Stmt]) -> bool {
        let Some(declared) = declared_deep(stmts) else {
            return false;
        };
        for l in declared {
            self.declare(l);
        }
        true
    }

    /// Adds the part `part` (a try body when `is_try`, else one statement between try
    /// statements), when its declarations collide with none of the parts before it.
    fn append(&mut self, part: &[Stmt], is_try: bool) -> bool {
        let Some(declared) = declared_deep(part) else {
            return false;
        };
        // Within the scope of an earlier try body's top-level declarations.
        if declared.iter().any(|l| {
            self.widened.contains(l)
                || self
                    .name(*l)
                    .is_some_and(|n| self.widened_names.contains(n))
        }) {
            return false;
        }
        let mut top = Vec::new();
        for s in part {
            match s {
                Stmt::Declare { local, .. } => top.push(*local),
                Stmt::LocalClass(_) => return false,
                _ => {}
            }
        }
        // A declaration between the statements may move before the merged statement.
        if !is_try
            && top.iter().any(|l| {
                self.deep.contains(l) || self.name(*l).is_some_and(|n| self.deep_names.contains(n))
            })
        {
            return false;
        }
        for l in &declared {
            self.declare(*l);
        }
        if is_try {
            for l in top {
                self.widened.insert(l);
                if let Some(n) = self.name(l) {
                    self.widened_names.insert(n);
                }
            }
        }
        true
    }
}

// ---------------------------------------------------------------------------------------
// The handlers

/// The catch variable of a canonical handler.
const PARAM: LocalId = LocalId(u32::MAX);

/// A catch clause as the comparison sees it: its types, its variable's type, and its
/// handler with the variable renamed to [`PARAM`] and provenance stripped.
#[derive(PartialEq, Eq)]
struct Canonical {
    types: Vec<JType>,
    param: Option<JType>,
    body: Vec<Stmt>,
}

/// The canonical form of `c`, `None` when the walk was cut short.
fn canonical(cx: &Cx<'_>, c: &CatchClause) -> Option<Canonical> {
    let mut body = c.body.clone();
    let r = walk::rewrite_exprs(&mut body, |e| {
        e.prov = None;
        if let ExprKind::Local(l) = &mut e.kind {
            if *l == c.param {
                *l = PARAM;
            }
        }
        false
    });
    if r.walked.truncated || !cx.charge(r.walked.nodes as u64 + 1) {
        return None;
    }
    Some(Canonical {
        types: c.types.clone(),
        param: cx.local_type(c.param).cloned(),
        body,
    })
}

/// The canonical clauses of try statement `s`, when it may take part in a merge: no
/// resources, no `finally`, at least one clause, and every handler unable to complete
/// normally and assigning no `final` local.
fn mergeable(cx: &Cx<'_>, s: &Stmt) -> Option<Vec<Canonical>> {
    let Stmt::Try {
        resources,
        catches,
        finally,
        ..
    } = s
    else {
        return None;
    };
    if !resources.is_empty() || finally.is_some() || catches.is_empty() {
        return None;
    }
    // Asked per store of a handler: no pass over the local table per try statement.
    let is_final = |l: LocalId| cx.locals.get(l.index()).is_some_and(|d| d.is_final);
    let mut out = Vec::with_capacity(catches.len());
    for c in catches {
        if can_complete_normally(&c.body) || writes_where(&c.body, is_final) {
            return None;
        }
        out.push(canonical(cx, c)?);
    }
    Some(out)
}

/// Whether statement `s` between two try statements may move into the merged body: it can
/// complete normally, declares no local class at its top level, and cannot throw an instance
/// of a caught class (`caught`, when every caught class is a checked exception class) or
/// cannot throw at all (otherwise: a declaration without initialiser or with a literal one,
/// a comment).
fn absorbable(cx: &Cx<'_>, s: &Stmt, caught: Option<&[TypeId]>) -> bool {
    let one = std::slice::from_ref(s);
    if matches!(s, Stmt::LocalClass(_)) || !can_complete_normally(one) {
        return false;
    }
    match caught {
        Some(types) => {
            let mut t = Throws::new(cx, types);
            let may = t.may_throw(one);
            cx.charge(t.work.saturating_add(1)) && !may
        }
        None => match s {
            Stmt::Declare { init, .. } => init.as_ref().is_none_or(is_literal),
            Stmt::Comment(_) => true,
            _ => false,
        },
    }
}

// ---------------------------------------------------------------------------------------
// The rewrite

/// Merges the runs of try statements of one list.
fn merge_list(
    cx: &Cx<'_>,
    list: &mut Vec<Stmt>,
    at: ListAt,
    opaque: bool,
    refs: &mut Refs,
) -> bool {
    if at.kind == ListKind::ForInit || cx.out_of_fuel() {
        return false;
    }
    if list
        .iter()
        .filter(|s| matches!(s, Stmt::Try { .. }))
        .count()
        < 2
    {
        return false;
    }
    let mut rest: VecDeque<Stmt> = std::mem::take(list).into();
    let mut out: Vec<Stmt> = Vec::with_capacity(rest.len());
    let mut changed = false;
    while let Some(front) = rest.front() {
        let run = if cx.out_of_fuel() {
            None
        } else {
            scan_run(cx, front, &rest)
        };
        match run {
            Some(parts) => {
                let last = parts.len();
                let stmts: Vec<Stmt> = rest.drain(..last).collect();
                merge_run(cx, &mut out, stmts, &parts, opaque, refs);
                changed = true;
            }
            None => {
                if let Some(s) = rest.pop_front() {
                    out.push(s);
                }
            }
        }
    }
    *list = out;
    changed
}

/// The run of try statements that starts at `rest[0]`: for each statement up to the last
/// try statement of the run, whether it is one of the merged try statements (`true`) or a
/// statement between them; `None` when no second try statement joins the first.
fn scan_run(cx: &Cx<'_>, front: &Stmt, rest: &VecDeque<Stmt>) -> Option<Vec<bool>> {
    if !matches!(front, Stmt::Try { .. }) {
        return None;
    }
    let sig = mergeable(cx, front)?;
    let Stmt::Try { body, catches, .. } = front else {
        return None;
    };
    if !can_complete_normally(body) {
        return None;
    }
    let caught = all_checked(cx, catches);
    let mut tracker = Tracker::new(&cx.locals, cx.symbols());
    if !tracker.append(body, true) {
        return None;
    }
    // A declaration between the statements that moves before the merged statement has the
    // first statement's catch clauses in its scope too.
    for c in catches {
        if !tracker.declare(c.param) || !tracker.declare_all(&c.body) {
            return None;
        }
    }
    let mut parts = vec![true];
    let mut last = 0usize;
    for (j, s) in rest.iter().enumerate().skip(1) {
        if cx.out_of_fuel() {
            break;
        }
        if let Stmt::Try { body, .. } = s {
            if mergeable(cx, s).is_some_and(|c| c == sig) {
                if !tracker.append(body, true) {
                    break;
                }
                parts.push(true);
                last = j;
                if !can_complete_normally(body) {
                    break;
                }
                continue;
            }
        }
        if !absorbable(cx, s, caught.as_deref()) || !tracker.append(std::slice::from_ref(s), false)
        {
            break;
        }
        parts.push(false);
    }
    if last == 0 {
        return None;
    }
    parts.truncate(last + 1);
    Some(parts)
}

/// Merges the statements `stmts` of one run (`parts[i]` says whether `stmts[i]` is one of
/// its try statements) and appends the result to `out`.
fn merge_run(
    cx: &Cx<'_>,
    out: &mut Vec<Stmt>,
    stmts: Vec<Stmt>,
    parts: &[bool],
    opaque: bool,
    refs: &mut Refs,
) {
    let mut catches: Vec<CatchClause> = Vec::new();
    let mut body: Vec<Stmt> = Vec::new();
    // Whether each statement of `body` lies between two try statements.
    let mut between: Vec<bool> = Vec::new();
    for (s, is_try) in stmts.into_iter().zip(parts.iter().copied()) {
        match s {
            Stmt::Try {
                body: b,
                catches: c,
                ..
            } if is_try => {
                between.extend(std::iter::repeat_n(false, b.len()));
                body.extend(b);
                if catches.is_empty() {
                    catches = c;
                } else {
                    // The dropped handlers no longer name what they named.
                    for clause in &c {
                        refs.sub(clause.param, 1);
                        let _ = names_in(&clause.body, |l| refs.sub(l, 1));
                    }
                }
            }
            other => {
                between.push(true);
                body.push(other);
            }
        }
    }
    // Declarations between the statements whose local is used outside the merged body stay
    // before it.
    let named = Named::of(&body);
    let _ = cx.charge(named.nodes.saturating_add(1));
    let mut kept = Vec::with_capacity(body.len());
    let mut hoisted = Vec::new();
    for (s, between) in body.into_iter().zip(between) {
        let outside = match &s {
            Stmt::Declare { local, .. } if between => {
                opaque || named.truncated || refs.get(*local) > named.count(*local)
            }
            _ => false,
        };
        if !outside {
            kept.push(s);
            continue;
        }
        let Stmt::Declare { local, init } = s else {
            kept.push(s);
            continue;
        };
        match init {
            Some(e) if !is_literal(&e) => {
                let ty = cx.local_type(local).cloned().unwrap_or(JType::Null);
                hoisted.push(Stmt::Declare { local, init: None });
                kept.push(assign_local(local, ty, e));
                refs.add(local, 1);
            }
            init => hoisted.push(Stmt::Declare { local, init }),
        }
    }
    out.extend(hoisted);
    let mut body = kept;
    if !opaque {
        join_into(cx, out, &mut body, refs);
    }
    out.push(Stmt::Try {
        resources: Vec::new(),
        body,
        catches,
        finally: None,
    });
}

/// `x = value;` for local `x` of type `ty`.
fn assign_local(x: LocalId, ty: JType, value: Expr) -> Stmt {
    let prov = value.prov;
    Stmt::Expr(Expr::new(
        ExprKind::Assign {
            target: Box::new(Expr::local(x, ty.clone())),
            op: None,
            value: Box::new(value),
        },
        ty,
        prov,
    ))
}

/// The declarations that move to their local's first assignment in the merged `body`: those
/// directly before it in `out` whose local only `body` names, and those at the top level of
/// `body` (see the module documentation).
fn join_into(cx: &Cx<'_>, out: &mut Vec<Stmt>, body: &mut Vec<Stmt>, refs: &mut Refs) {
    let named = Named::of(body);
    if named.truncated || !cx.charge(named.nodes.saturating_add(1)) {
        return;
    }
    // Statement positions in `body` that become declarations, and the declarations that
    // go (positions in `out`, and in `body`).
    let mut joins: Vec<(usize, LocalId)> = Vec::new();
    let mut gone_out: Vec<usize> = Vec::new();
    let mut gone_in: Vec<usize> = Vec::new();
    let mut taken: BTreeSet<usize> = BTreeSet::new();
    // Directly before the merged statement.
    let mut d = out.len();
    while d > 0 {
        let Some(x) = out
            .get(d - 1)
            .and_then(|s| joinable_declaration(s, &cx.locals))
        else {
            break;
        };
        d -= 1;
        // The declarations looked at are work beyond the walks charged above.
        if !cx.charge(1) {
            return;
        }
        // Only the declaration itself names the local outside `body`.
        if refs.get(x) != named.count(x).saturating_add(1) {
            continue;
        }
        let Some(&(a, _)) = named.first.get(&x) else {
            continue;
        };
        if taken.contains(&a) || body.get(a).and_then(|s| assignment_of(s, x)).is_none() {
            continue;
        }
        taken.insert(a);
        joins.push((a, x));
        gone_out.push(d);
    }
    // At the top level of the body.
    for (i, s) in body.iter().enumerate() {
        let Some(x) = joinable_declaration(s, &cx.locals) else {
            continue;
        };
        // The declaration is the first statement naming the local; the next is its first
        // assignment.
        let Some(&(first, Some(a))) = named.first.get(&x) else {
            continue;
        };
        if first != i
            || taken.contains(&a)
            || body.get(a).and_then(|t| assignment_of(t, x)).is_none()
        {
            continue;
        }
        taken.insert(a);
        joins.push((a, x));
        gone_in.push(i);
    }
    for (a, x) in joins {
        if let Some(slot) = body.get_mut(a) {
            if let Some(value) = assignment_of(slot, x).cloned() {
                *slot = Stmt::Declare {
                    local: x,
                    init: Some(value),
                };
                refs.sub(x, 1);
            }
        }
    }
    // The declarations that moved, removed in one pass over each list (each statement from
    // the first removed one on moves once, however many go).
    gone_out.sort_unstable();
    gone_in.sort_unstable();
    let moved = remove_sorted(out, &gone_out).saturating_add(remove_sorted(body, &gone_in));
    let _ = cx.charge(moved as u64);
}
