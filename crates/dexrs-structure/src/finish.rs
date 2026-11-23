//! The last steps over the formed statements: loop forms (`while`, `do-while`), branch
//! normalisation, labels only where needed, the `return`s Java forbids or does not need,
//! and declarations where definite assignment lets every use see the variable assigned.
//!
//! Every pass is linear in the size of the body, and its work is charged when it ends;
//! the definite-assignment analysis, whose sets grow with the number of variables it
//! tracks, stops at [`MAX_DA_WORK`] and then gives every variable it tracks an
//! initialiser (the answer that is always correct).

use std::collections::{BTreeMap, BTreeSet, HashMap};

use dexrs_ast::{
    Body, Expr, ExprKind, JType, LabelId, Literal, LocalId, LocalRole, MethodKind, Stmt,
    can_complete_normally,
};
use dexrs_ir::Fuel;
use dexrs_model::Prim;

use crate::error::{Error, Result};
use crate::form::negate;

/// The most work the definite-assignment analysis of one method does (statements and
/// expressions visited, bitset words copied); past it, every variable it tracks gets an
/// initialiser.
pub(crate) const MAX_DA_WORK: u64 = 1 << 22;

/// Charges `work` to `fuel` and starts the count again.
fn charge(fuel: &mut Fuel, work: &mut u64) -> Result<()> {
    let n = std::mem::take(work);
    fuel.consume(n).map_err(|_| Error::Budget)
}

/// Runs every pass over a method body, charging each pass's work as it ends.
pub(crate) fn finish(
    body: &mut Body,
    m: &MethodFacts,
    next_label: &mut u32,
    fuel: &mut Fuel,
) -> Result<Option<Expr>> {
    let kind = m.kind;
    let mut work = 0;
    branches(&mut body.stmts, &mut work);
    charge(fuel, &mut work)?;
    loops(&mut body.stmts, &mut work);
    charge(fuel, &mut work)?;
    branches(&mut body.stmts, &mut work);
    charge(fuel, &mut work)?;
    unlabel(&mut body.stmts, &mut work);
    charge(fuel, &mut work)?;
    let dropped = if m.declared_synchronized {
        unwrap_method_lock(body, m)
    } else {
        None
    };
    if matches!(kind, MethodKind::StaticInit | MethodKind::Constructor) || returns_void(body) {
        strip_tail_return(&mut body.stmts);
    }
    if kind == MethodKind::Constructor {
        hoist_ctor_call(&mut body.stmts);
    }
    if kind == MethodKind::StaticInit && contains_return(&body.stmts) {
        let label = LabelId(*next_label);
        *next_label += 1;
        let mut stmts = std::mem::take(&mut body.stmts);
        returns_to_breaks(&mut stmts, label);
        body.stmts = vec![Stmt::Labeled {
            label,
            stmt: Box::new(Stmt::Nested(stmts)),
        }];
    }
    // In a constructor nothing is declared before its `super(..)`/`this(..)` that the
    // call does not need (JLS §8.8.7).
    let ctor_at = (kind == MethodKind::Constructor)
        .then(|| {
            body.stmts
                .iter()
                .position(|s| matches!(s, Stmt::CtorCall { .. }))
        })
        .flatten();
    declare(body, ctor_at, fuel)?;
    Ok(dropped)
}

/// What the finishing passes need to know about the method.
pub(crate) struct MethodFacts {
    pub kind: MethodKind,
    pub declared_synchronized: bool,
    /// The method's class, which a static synchronized method locks.
    pub class: dexrs_model::TypeId,
}

/// A method declared `synchronized` whose whole body is a `synchronized` block on what
/// the modifier locks (`this`, or the class literal in a static method) prints the
/// modifier alone (`docs/STRUCTURE.md` §2 step 1).
fn unwrap_method_lock(body: &mut Body, m: &MethodFacts) -> Option<Expr> {
    // A `return` after the block whose value has no effect may as well run inside it.
    let tail_ok = |s: &Stmt| match s {
        Stmt::Return(None) => true,
        Stmt::Return(Some(e)) => !crate::form::has_effect(e),
        _ => false,
    };
    let (Some(Stmt::Synchronized { lock, .. }), rest) = body
        .stmts
        .split_first()
        .map_or((None, &[][..]), |(a, b)| (Some(a), b))
    else {
        return None;
    };
    if rest.len() > 1 || !rest.iter().all(tail_ok) {
        return None;
    }
    let same = match &lock.kind {
        ExprKind::This => !m.kind.is_static(),
        ExprKind::ClassLit(JType::Class { ty, .. }) => m.kind.is_static() && *ty == m.class,
        _ => false,
    };
    if !same {
        return None;
    }
    let tail: Vec<Stmt> = body.stmts.drain(1..).collect();
    if let Some(Stmt::Synchronized { body: inner, lock }) = body.stmts.pop() {
        body.stmts = inner;
        body.stmts.extend(tail);
        return Some(lock);
    }
    None
}

/// A constructor's `super(..)` or `this(..)` inside leading labeled blocks (each the
/// first statement of the one around it) moves out of them, with the statements before
/// it: Java wants it first in the body, and nothing before it can jump to those labels.
fn hoist_ctor_call(stmts: &mut Vec<Stmt>) {
    for _ in 0..64 {
        // The chain of leading labeled blocks down to the one holding the call.
        let mut labels: Vec<LabelId> = Vec::new();
        let mut cur: &Vec<Stmt> = stmts;
        let mut found = None;
        for _ in 0..64 {
            let Some(Stmt::Labeled { label, stmt }) = cur.first() else {
                break;
            };
            let Stmt::Nested(inner) = &**stmt else {
                break;
            };
            labels.push(*label);
            if let Some(k) = inner
                .iter()
                .position(|s| matches!(s, Stmt::CtorCall { .. }))
            {
                let prefix = inner.get(..=k).unwrap_or(&[]);
                if !labels.iter().any(|&l| targets(prefix, l, false)) {
                    found = Some(k);
                }
                break;
            }
            cur = inner;
        }
        let Some(k) = found else { return };
        // Take the prefix out of the innermost block of the chain.
        let mut list: &mut Vec<Stmt> = stmts;
        for _ in 0..labels.len() {
            let Some(Stmt::Labeled { stmt, .. }) = list.first_mut() else {
                return;
            };
            let Stmt::Nested(inner) = &mut **stmt else {
                return;
            };
            list = inner;
        }
        let moved: Vec<Stmt> = list.drain(..=k).collect();
        stmts.splice(0..0, moved);
    }
}

fn returns_void(body: &Body) -> bool {
    !contains_value_return(&body.stmts)
}

fn for_each_list_mut(s: &mut Stmt, f: &mut impl FnMut(&mut Vec<Stmt>)) {
    match s {
        Stmt::If { then, else_, .. } => {
            f(then);
            f(else_);
        }
        Stmt::While { body, .. }
        | Stmt::DoWhile { body, .. }
        | Stmt::ForEach { body, .. }
        | Stmt::ForIn { body, .. }
        | Stmt::ComposeKey { body, .. }
        | Stmt::Synchronized { body, .. }
        | Stmt::Nested(body) => f(body),
        Stmt::For { init, body, .. } => {
            f(init);
            f(body);
        }
        Stmt::Switch { cases, .. } => {
            for c in cases {
                f(&mut c.body);
            }
        }
        Stmt::Try {
            body,
            catches,
            finally,
            ..
        } => {
            f(body);
            for c in catches {
                f(&mut c.body);
            }
            if let Some(fin) = finally {
                f(fin);
            }
        }
        Stmt::Labeled { stmt, .. } => for_each_list_mut(stmt, f),
        _ => {}
    }
}

fn contains_return(stmts: &[Stmt]) -> bool {
    stmts.iter().any(|s| match s {
        Stmt::Return(_) => true,
        Stmt::Labeled { stmt, .. } => contains_return(std::slice::from_ref(stmt)),
        s => s.child_lists().any(contains_return),
    })
}

fn contains_value_return(stmts: &[Stmt]) -> bool {
    stmts.iter().any(|s| match s {
        Stmt::Return(Some(_)) => true,
        Stmt::Labeled { stmt, .. } => contains_value_return(std::slice::from_ref(stmt)),
        s => s.child_lists().any(contains_value_return),
    })
}

fn returns_to_breaks(stmts: &mut [Stmt], label: LabelId) {
    for s in stmts.iter_mut() {
        if matches!(s, Stmt::Return(None)) {
            *s = Stmt::Break(Some(label));
            continue;
        }
        for_each_list_mut(s, &mut |l| returns_to_breaks(l, label));
    }
}

/// Removes a `return;` that ends the method anyway.
fn strip_tail_return(stmts: &mut Vec<Stmt>) {
    if matches!(stmts.last(), Some(Stmt::Return(None))) {
        stmts.pop();
        return;
    }
    match stmts.last_mut() {
        Some(Stmt::If { then, else_, .. }) => {
            strip_tail_return(then);
            strip_tail_return(else_);
        }
        Some(Stmt::Try {
            body,
            catches,
            finally: None,
            ..
        }) => {
            strip_tail_return(body);
            for c in catches {
                strip_tail_return(&mut c.body);
            }
        }
        Some(Stmt::Synchronized { body, .. }) => strip_tail_return(body),
        Some(Stmt::Labeled { stmt, .. }) => {
            if let Stmt::Nested(b) = &mut **stmt {
                strip_tail_return(b);
            }
        }
        _ => {}
    }
}

/// `while (true) { if (c) break; .. }` becomes `while (!c) { .. }`, and
/// `while (true) { ..; if (c) break; }` without a `continue` of the loop becomes
/// `do { .. } while (!c);`.
fn loops(stmts: &mut [Stmt], work: &mut u64) {
    for s in stmts.iter_mut() {
        *work += 1;
        for_each_list_mut(s, &mut |l| loops(l, work));
        let Stmt::While {
            cond,
            body,
            label: Some(label),
        } = s
        else {
            continue;
        };
        if !is_true(cond) {
            continue;
        }
        let label = *label;
        if let Some(c) = exit_test(body.first(), label) {
            body.remove(0);
            *cond = c;
            continue;
        }
        let last = body.len().saturating_sub(1);
        if body.len() >= 2 {
            if let Some(c) = exit_test(body.last(), label) {
                let continues = body.get(..last).is_some_and(|b| targets(b, label, true));
                if !continues {
                    body.pop();
                    let b = std::mem::take(body);
                    *s = Stmt::DoWhile {
                        body: b,
                        cond: c,
                        label: Some(label),
                    };
                }
            }
        }
    }
}

fn is_true(e: &Expr) -> bool {
    matches!(e.kind, ExprKind::Lit(Literal::Bool(true)))
}

/// For `if (c) break l;` (or `if (c) {} else break l;`), the condition under which the
/// loop goes on.
fn exit_test(s: Option<&Stmt>, l: LabelId) -> Option<Expr> {
    let Some(Stmt::If { cond, then, else_ }) = s else {
        return None;
    };
    let is_break = |b: &[Stmt]| matches!(b, [Stmt::Break(Some(x))] if *x == l);
    if is_break(then) && else_.is_empty() {
        return Some(negate(cond.clone()));
    }
    if then.is_empty() && is_break(else_) {
        return Some(cond.clone());
    }
    None
}

/// Whether a break (or a continue when `cont`) names `l` anywhere in `stmts`.
fn targets(stmts: &[Stmt], l: LabelId, cont: bool) -> bool {
    stmts.iter().any(|s| match s {
        Stmt::Break(Some(x)) => !cont && *x == l,
        Stmt::Continue(Some(x)) => cont && *x == l,
        Stmt::Labeled { stmt, .. } => targets(std::slice::from_ref(stmt), l, cont),
        s => s.child_lists().any(|c| targets(c, l, cont)),
    })
}

/// `if (c) {} else { b }` becomes `if (!c) { b }`; an `else` after a `then` that cannot
/// complete normally moves after the `if`.
fn branches(stmts: &mut Vec<Stmt>, work: &mut u64) {
    let mut out = Vec::with_capacity(stmts.len());
    for mut s in std::mem::take(stmts) {
        *work += 1;
        for_each_list_mut(&mut s, &mut |l| branches(l, work));
        if let Stmt::If { cond, then, else_ } = &mut s {
            if then.is_empty() && !else_.is_empty() {
                *cond = negate(cond.clone());
                std::mem::swap(then, else_);
            }
            if !else_.is_empty()
                && !then.is_empty()
                && ends_in_jump(then)
                && !can_complete_normally(then)
            {
                let tail = std::mem::take(else_);
                out.push(s);
                out.extend(tail);
                continue;
            }
            if !else_.is_empty()
                && !then.is_empty()
                && ends_in_jump(else_)
                && !can_complete_normally(else_)
            {
                // `if (c) { a } else { jump }` reads better as `if (!c) { jump } a`.
                *cond = negate(cond.clone());
                let tail = std::mem::take(then);
                std::mem::swap(then, else_);
                out.push(s);
                out.extend(tail);
                continue;
            }
        }
        out.push(s);
    }
    *stmts = out;
}

/// Whether a list may fail to complete normally, judged by its last statements only: a
/// cheap test before `can_complete_normally`, true whenever that one could be false (a
/// jump, an infinite loop, a statement whose parts all end so).
pub(crate) fn ends_in_jump(stmts: &[Stmt]) -> bool {
    stmts.last().is_some_and(stmt_may_not_complete)
}

/// [`ends_in_jump`] for one statement.
pub(crate) fn stmt_may_not_complete(s: &Stmt) -> bool {
    match s {
        Stmt::Return(_)
        | Stmt::Throw(_)
        | Stmt::Break(_)
        | Stmt::Continue(_)
        | Stmt::While { .. }
        | Stmt::DoWhile { .. }
        | Stmt::For { .. } => true,
        Stmt::If { then, else_, .. } => ends_in_jump(then) || ends_in_jump(else_),
        Stmt::Try {
            body,
            catches,
            finally,
            ..
        } => {
            ends_in_jump(body)
                || catches.iter().any(|c| ends_in_jump(&c.body))
                || finally.as_ref().is_some_and(|f| ends_in_jump(f))
        }
        Stmt::Switch { cases, .. } => cases.iter().any(|c| ends_in_jump(&c.body)),
        Stmt::Synchronized { body, .. } | Stmt::Nested(body) => ends_in_jump(body),
        Stmt::Labeled { stmt, .. } => stmt_may_not_complete(stmt),
        _ => false,
    }
}

/// Breaks and continues of the innermost enclosing statement lose their label, and labels
/// nothing names are removed.
fn unlabel(stmts: &mut Vec<Stmt>, work: &mut u64) {
    let mut stack: Vec<(LabelId, bool)> = Vec::new();
    strip_labels(stmts, &mut stack, work);
    let mut used = BTreeSet::new();
    collect_labels(stmts, &mut used);
    drop_labels(stmts, &used);
}

fn strip_labels(stmts: &mut [Stmt], stack: &mut Vec<(LabelId, bool)>, work: &mut u64) {
    for s in stmts.iter_mut() {
        *work += 1;
        strip_stmt(s, stack, work, None);
    }
}

/// `own`: the label a `Labeled` wrapper gives the loop or switch it holds.
fn strip_stmt(
    s: &mut Stmt,
    stack: &mut Vec<(LabelId, bool)>,
    work: &mut u64,
    own: Option<LabelId>,
) {
    match s {
        Stmt::Break(x @ Some(_)) => {
            if let Some(&(l, _)) = stack.last() {
                if Some(l) == *x {
                    *x = None;
                }
            }
        }
        Stmt::Continue(x @ Some(_)) => {
            if let Some(&(l, _)) = stack.iter().rev().find(|(_, is_loop)| *is_loop) {
                if Some(l) == *x && stack.last().is_some_and(|t| t.1) {
                    *x = None;
                }
            }
        }
        Stmt::While { body, label, .. } | Stmt::DoWhile { body, label, .. } => {
            let l = label.or(own).unwrap_or(LabelId(u32::MAX));
            stack.push((l, true));
            strip_labels(body, stack, work);
            stack.pop();
        }
        Stmt::Switch { cases, .. } => {
            let l = own.unwrap_or(LabelId(u32::MAX));
            stack.push((l, false));
            for c in cases {
                strip_labels(&mut c.body, stack, work);
            }
            stack.pop();
        }
        Stmt::Labeled { label, stmt } => {
            let l = *label;
            match &mut **stmt {
                Stmt::Switch { .. } | Stmt::While { .. } | Stmt::DoWhile { .. } => {
                    strip_stmt(stmt, stack, work, Some(l));
                }
                other => strip_stmt(other, stack, work, None),
            }
        }
        other => for_each_list_mut(other, &mut |l| strip_labels(l, stack, work)),
    }
}

fn collect_labels(stmts: &[Stmt], used: &mut BTreeSet<LabelId>) {
    for s in stmts {
        match s {
            Stmt::Break(Some(l)) | Stmt::Continue(Some(l)) => {
                used.insert(*l);
            }
            Stmt::Labeled { stmt, .. } => collect_labels(std::slice::from_ref(stmt), used),
            s => {
                for c in s.child_lists() {
                    collect_labels(c, used);
                }
            }
        }
    }
}

fn drop_labels(stmts: &mut Vec<Stmt>, used: &BTreeSet<LabelId>) {
    let mut out = Vec::with_capacity(stmts.len());
    for mut s in std::mem::take(stmts) {
        for_each_list_mut(&mut s, &mut |l| drop_labels(l, used));
        match s {
            Stmt::Labeled { label, stmt } if !used.contains(&label) => match *stmt {
                Stmt::Nested(body) => out.extend(body),
                other => out.push(other),
            },
            Stmt::While {
                cond,
                body,
                label: Some(l),
            } if !used.contains(&l) => {
                out.push(Stmt::While {
                    cond,
                    body,
                    label: None,
                });
            }
            Stmt::DoWhile {
                cond,
                body,
                label: Some(l),
            } if !used.contains(&l) => {
                out.push(Stmt::DoWhile {
                    cond,
                    body,
                    label: None,
                });
            }
            other => out.push(other),
        }
    }
    *stmts = out;
}

// ---- declarations ----

/// One occurrence of a variable: the statement holding it (list, index), and whether that
/// statement is a plain assignment to it.
#[derive(Clone, Copy)]
struct Occ {
    list: usize,
    idx: usize,
    assign: bool,
}

struct Scan {
    /// Per list: the statement that holds it in its parent list (none for the body), and
    /// its depth.
    parent: Vec<(Option<(usize, usize)>, usize)>,
    occ: BTreeMap<LocalId, Vec<Occ>>,
    catch_params: BTreeSet<LocalId>,
}

impl Scan {
    fn depth(&self, l: usize) -> usize {
        self.parent.get(l).map_or(0, |p| p.1)
    }

    /// The statement at depth `d` that holds statement `(l, i)`; each level climbed
    /// counts in `work`.
    fn up_to(&self, (mut l, mut i): (usize, usize), d: usize, work: &mut u64) -> (usize, usize) {
        while self.depth(l) > d {
            *work += 1;
            match self.parent.get(l).and_then(|p| p.0) {
                Some(p) => (l, i) = p,
                None => break,
            }
        }
        (l, i)
    }

    /// The innermost list holding both statements, with the earlier of the two
    /// statements there that hold them.
    fn meet(
        &self,
        first: (usize, usize),
        second: (usize, usize),
        work: &mut u64,
    ) -> (usize, usize) {
        let depth = self.depth(first.0).min(self.depth(second.0));
        let mut left = self.up_to(first, depth, work);
        let mut right = self.up_to(second, depth, work);
        while left.0 != right.0 {
            *work += 1;
            let up_left = self.parent.get(left.0).and_then(|p| p.0);
            let up_right = self.parent.get(right.0).and_then(|p| p.0);
            match (up_left, up_right) {
                (Some(l), Some(r)) => {
                    left = l;
                    right = r;
                }
                _ => break,
            }
        }
        (left.0, left.1.min(right.1))
    }
}

/// Declares every variable in the innermost list holding all its occurrences, before the
/// first statement there that holds one: the first assignment itself becomes the
/// declaration when it lies directly in that list and reads nothing of the variable;
/// otherwise the variable gets a declaration of its own, with the type's default value
/// when Java's rules (JLS 16) do not see it definitely assigned at every read. Each step
/// is charged to `fuel` as it ends, and each list receives its declarations in one pass.
fn declare(body: &mut Body, ctor_at: Option<usize>, fuel: &mut Fuel) -> Result<()> {
    let mut scan = Scan {
        parent: Vec::new(),
        occ: BTreeMap::new(),
        catch_params: BTreeSet::new(),
    };
    let mut work = 0;
    let work = &mut work;
    scan_list(&body.stmts, None, &mut scan, work);
    charge(fuel, work)?;
    // Per list: index -> declarations to insert before it, and conversions in place.
    let mut inserts: HashMap<usize, BTreeMap<usize, Vec<LocalId>>> = HashMap::new();
    let mut converts: HashMap<usize, BTreeSet<usize>> = HashMap::new();
    for (&l, occs) in &scan.occ {
        let Some(decl) = body.local(l) else { continue };
        if decl.role != LocalRole::Var || scan.catch_params.contains(&l) {
            continue;
        }
        let Some(first) = occs.first() else { continue };
        let mut at = (first.list, first.idx);
        for o in occs.iter().skip(1) {
            *work += 1;
            at = scan.meet(at, (o.list, o.idx), work);
        }
        let (list, idx) = at;
        let d = scan.depth(list);
        // The first statement there is a plain assignment to the variable that holds no
        // other occurrence of it.
        let mut direct_assign = false;
        let mut other_inside = false;
        for o in occs {
            *work += 1;
            if scan.up_to((o.list, o.idx), d, work) != (list, idx) {
                continue;
            }
            if o.list == list && o.assign {
                direct_assign = true;
            } else {
                other_inside = true;
            }
        }
        if direct_assign && !other_inside {
            converts.entry(list).or_default().insert(idx);
        } else {
            let mut idx = idx;
            if let Some(k) = ctor_at.filter(|&k| list == 0 && idx <= k) {
                // After the constructor call, when nothing up to it mentions the variable.
                let before = occs
                    .iter()
                    .any(|o| scan.up_to((o.list, o.idx), 0, work).1 <= k);
                if !before {
                    idx = k + 1;
                }
            }
            inserts
                .entry(list)
                .or_default()
                .entry(idx)
                .or_default()
                .push(l);
        }
    }
    charge(fuel, work)?;
    let mut next = 0;
    // A variable every read of which sees it definitely assigned needs no initialiser.
    // Only the variables declared on their own are asked about.
    let tracked: BTreeSet<LocalId> = inserts
        .values()
        .flat_map(|m| m.values().flatten().copied())
        .collect();
    let bad = if tracked.is_empty() {
        BTreeSet::new()
    } else {
        let (bad, w) = not_definitely_assigned(body, &tracked);
        *work += w;
        bad
    };
    charge(fuel, work)?;
    let defaults: HashMap<LocalId, Option<JType>> = tracked
        .iter()
        .filter_map(|&l| {
            let d = body.local(l)?;
            Some((l, bad.contains(&l).then(|| d.ty.clone())))
        })
        .collect();
    apply(
        &mut body.stmts,
        &mut next,
        &inserts,
        &converts,
        &defaults,
        work,
    );
    charge(fuel, work)
}

fn scan_list(stmts: &[Stmt], parent: Option<(usize, usize)>, scan: &mut Scan, work: &mut u64) {
    let id = scan.parent.len();
    let depth = parent.map_or(0, |(l, _)| scan.depth(l) + 1);
    scan.parent.push((parent, depth));
    for (i, s) in stmts.iter().enumerate() {
        *work += 1;
        // Occurrences in the statement's own expressions.
        let mut locals = Vec::new();
        s.for_each_expr(|e| collect_locals(e, &mut locals));
        let assign_target = match s {
            Stmt::Expr(Expr {
                kind:
                    ExprKind::Assign {
                        target,
                        op: None,
                        value,
                    },
                ..
            }) => match target.kind {
                ExprKind::Local(t) => {
                    let mut r = Vec::new();
                    collect_locals(value, &mut r);
                    (!r.contains(&t)).then_some(t)
                }
                _ => None,
            },
            _ => None,
        };
        let mut seen = BTreeSet::new();
        for l in locals {
            if seen.insert(l) {
                scan.occ.entry(l).or_default().push(Occ {
                    list: id,
                    idx: i,
                    assign: assign_target == Some(l),
                });
            }
        }
        if let Stmt::Try { catches, .. } = s {
            for c in catches {
                scan.catch_params.insert(c.param);
            }
        }
        scan_children(s, (id, i), scan, work);
    }
}

fn scan_children(s: &Stmt, at: (usize, usize), scan: &mut Scan, work: &mut u64) {
    match s {
        Stmt::Labeled { stmt, .. } => match &**stmt {
            Stmt::Nested(b) => scan_list(b, Some(at), scan, work),
            other => {
                // A labeled loop or switch: its own expressions belong to this statement.
                let mut locals = Vec::new();
                other.for_each_expr(|e| collect_locals(e, &mut locals));
                for l in locals {
                    scan.occ.entry(l).or_default().push(Occ {
                        list: at.0,
                        idx: at.1,
                        assign: false,
                    });
                }
                scan_children(other, at, scan, work);
            }
        },
        s => {
            for c in s.child_lists() {
                scan_list(c, Some(at), scan, work);
            }
        }
    }
}

fn collect_locals(e: &Expr, out: &mut Vec<LocalId>) {
    if let ExprKind::Local(l) = e.kind {
        out.push(l);
    }
    e.for_each_child(|c| collect_locals(c, out));
}

fn default_value(ty: &JType) -> Expr {
    let lit = match ty {
        JType::Prim(Prim::Boolean) => Literal::Bool(false),
        JType::Prim(Prim::Byte) => Literal::Byte(0),
        JType::Prim(Prim::Short) => Literal::Short(0),
        JType::Prim(Prim::Char) => Literal::Char(0),
        JType::Prim(Prim::Long) => Literal::Long(0),
        JType::Prim(Prim::Float) => Literal::Float(0),
        JType::Prim(Prim::Double) => Literal::Double(0),
        JType::Prim(_) => Literal::Int(0),
        _ => Literal::Null,
    };
    Expr::lit(lit, ty.clone())
}

/// Turns the plain assignments `converts` names into declarations and puts the
/// declarations `inserts` names before their statements, list by list: each list with
/// declarations to insert is rebuilt once.
fn apply(
    stmts: &mut Vec<Stmt>,
    next: &mut usize,
    inserts: &HashMap<usize, BTreeMap<usize, Vec<LocalId>>>,
    converts: &HashMap<usize, BTreeSet<usize>>,
    defaults: &HashMap<LocalId, Option<JType>>,
    work: &mut u64,
) {
    let id = *next;
    *next += 1;
    for s in stmts.iter_mut() {
        *work += 1;
        apply_children(s, next, inserts, converts, defaults, work);
    }
    if let Some(c) = converts.get(&id) {
        for &i in c {
            if let Some(s) = stmts.get_mut(i) {
                if let Stmt::Expr(Expr {
                    kind: ExprKind::Assign { target, value, .. },
                    ..
                }) = s
                {
                    if let ExprKind::Local(l) = target.kind {
                        let init =
                            std::mem::replace(&mut **value, Expr::lit(Literal::Null, JType::Null));
                        *s = Stmt::Declare {
                            local: l,
                            init: Some(init),
                        };
                    }
                }
            }
        }
    }
    if let Some(ins) = inserts.get(&id) {
        let decl = |l: LocalId| {
            let init = defaults
                .get(&l)
                .cloned()
                .unwrap_or(Some(JType::INT))
                .map(|ty| default_value(&ty));
            Stmt::Declare { local: l, init }
        };
        let old = std::mem::take(stmts);
        let added: usize = ins.values().map(Vec::len).sum();
        *work += (old.len() + added) as u64;
        let mut out = Vec::with_capacity(old.len() + added);
        let mut due = ins.iter().peekable();
        for (i, s) in old.into_iter().enumerate() {
            while let Some((_, ls)) = due.next_if(|(at, _)| **at <= i) {
                out.extend(ls.iter().map(|&l| decl(l)));
            }
            out.push(s);
        }
        // Declarations after the last statement.
        for (_, ls) in due {
            out.extend(ls.iter().map(|&l| decl(l)));
        }
        *stmts = out;
    }
}

fn apply_children(
    s: &mut Stmt,
    next: &mut usize,
    inserts: &HashMap<usize, BTreeMap<usize, Vec<LocalId>>>,
    converts: &HashMap<usize, BTreeSet<usize>>,
    defaults: &HashMap<LocalId, Option<JType>>,
    work: &mut u64,
) {
    match s {
        Stmt::Labeled { stmt, .. } => match &mut **stmt {
            Stmt::Nested(b) => apply(b, next, inserts, converts, defaults, work),
            other => apply_children(other, next, inserts, converts, defaults, work),
        },
        s => for_each_list_mut(s, &mut |l| {
            apply(l, next, inserts, converts, defaults, work);
        }),
    }
}

// ---- definite assignment (JLS chapter 16) ----

/// A set of tracked locals, one bit each.
type Bits = Vec<u64>;

/// Which of the tracked locals some read sees not definitely assigned (JLS chapter 16),
/// over a body whose tracked variables are all declared without an initialiser before
/// their first occurrence: the analysis runs from the method's start, which no occurrence
/// precedes. Every other local counts as assigned.
struct Da {
    words: usize,
    /// Per local: its bit, [`u32::MAX`] when it is not tracked.
    slot: Vec<u32>,
    /// Tracked locals read where they are not definitely assigned.
    bad: Bits,
    /// The state before each `break` of a labeled statement, intersected.
    breaks: HashMap<LabelId, Bits>,
    /// The innermost breakable statement (loop or switch): its label (or a fresh key)
    /// and whether it is a loop; `continue`s of loops collect in `continues`.
    targets: Vec<(LabelId, bool)>,
    continues: HashMap<LabelId, Bits>,
    next_key: u32,
    /// Statements and expressions visited and bitset words copied or combined.
    work: u64,
    /// Whether the work passed [`MAX_DA_WORK`]: the answer is then every tracked local.
    gave_up: bool,
}

impl Da {
    fn slot(&self, l: LocalId) -> Option<usize> {
        self.slot
            .get(l.index())
            .copied()
            .filter(|&s| s != u32::MAX)
            .map(|s| s as usize)
    }

    fn bit(&self, s: &Bits, l: LocalId) -> bool {
        self.slot(l)
            .is_none_or(|k| s.get(k >> 6).is_some_and(|w| w >> (k & 63) & 1 == 1))
    }

    fn set_bit(&self, s: &mut Bits, l: LocalId) {
        if let Some(k) = self.slot(l) {
            if let Some(w) = s.get_mut(k >> 6) {
                *w |= 1 << (k & 63);
            }
        }
    }

    /// Whether to stop: the work passed the bound.
    fn stop(&mut self) -> bool {
        if self.work > MAX_DA_WORK {
            self.gave_up = true;
        }
        self.gave_up
    }

    fn full(&mut self) -> Bits {
        self.work += self.words as u64;
        vec![u64::MAX; self.words]
    }

    fn copy(&mut self, b: &Bits) -> Bits {
        self.work += self.words as u64;
        b.clone()
    }

    fn meet(&mut self, a: &mut Bits, b: &Bits) {
        self.work += self.words as u64;
        for (x, y) in a.iter_mut().zip(b) {
            *x &= y;
        }
    }

    fn reads(&mut self, e: &Expr, cur: &Bits) {
        self.work += 1;
        if self.gave_up {
            return;
        }
        match &e.kind {
            ExprKind::Local(l) => {
                if !self.bit(cur, *l) {
                    let mut bad = std::mem::take(&mut self.bad);
                    self.set_bit(&mut bad, *l);
                    self.bad = bad;
                }
            }
            ExprKind::Assign {
                target, op, value, ..
            } if matches!(target.kind, ExprKind::Local(_)) => {
                if op.is_some() {
                    self.reads(target, cur);
                }
                self.reads(value, cur);
            }
            _ => e.for_each_child(|c| self.reads(c, cur)),
        }
    }

    /// The local an expression statement assigns, when it is `x = e` or `x op= e`.
    fn assigned(e: &Expr) -> Option<LocalId> {
        match &e.kind {
            ExprKind::Assign { target, .. } => match target.kind {
                ExprKind::Local(l) => Some(l),
                _ => None,
            },
            _ => None,
        }
    }

    fn list(&mut self, stmts: &[Stmt], mut cur: Bits) -> Bits {
        for s in stmts {
            cur = self.stmt(s, None, cur);
        }
        cur
    }

    fn enter(&mut self, own: Option<LabelId>, is_loop: bool) -> LabelId {
        let key = own.unwrap_or_else(|| {
            self.next_key += 1;
            LabelId(u32::MAX - self.next_key)
        });
        let full = self.full();
        if is_loop {
            let c = self.copy(&full);
            self.continues.insert(key, c);
        }
        self.breaks.insert(key, full);
        self.targets.push((key, is_loop));
        key
    }

    fn leave(&mut self, key: LabelId) -> (Bits, Bits) {
        self.targets.pop();
        let b = match self.breaks.remove(&key) {
            Some(b) => b,
            None => self.full(),
        };
        let c = match self.continues.remove(&key) {
            Some(c) => c,
            None => self.full(),
        };
        (b, c)
    }

    /// The state after `s` completes normally (everything when it cannot); `own` is the
    /// label a `Labeled` wrapper gives the loop or switch `s`.
    fn stmt(&mut self, s: &Stmt, own: Option<LabelId>, cur: Bits) -> Bits {
        self.work += 1;
        if self.stop() {
            return cur;
        }
        match s {
            Stmt::Expr(e) => {
                self.reads(e, &cur);
                let mut out = cur;
                if let Some(l) = Self::assigned(e) {
                    self.set_bit(&mut out, l);
                }
                out
            }
            Stmt::Declare { local, init } => {
                let mut out = cur;
                if let Some(e) = init {
                    self.reads(e, &out);
                    self.set_bit(&mut out, *local);
                }
                out
            }
            // JLS §16.2.1: assertions may be disabled, so nothing they assign counts after them.
            Stmt::Assert { cond, message } => {
                self.reads(cond, &cur);
                if let Some(m) = message {
                    self.reads(m, &cur);
                }
                cur
            }
            Stmt::If { cond, then, else_ } => {
                self.reads(cond, &cur);
                let start = self.copy(&cur);
                let mut a = self.list(then, start);
                let b = self.list(else_, cur);
                self.meet(&mut a, &b);
                a
            }
            Stmt::While { cond, body, label } => {
                self.reads(cond, &cur);
                let key = self.enter(label.or(own), true);
                let start = self.copy(&cur);
                let _ = self.list(body, start);
                let (breaks, _) = self.leave(key);
                let mut out = if is_true(cond) { self.full() } else { cur };
                self.meet(&mut out, &breaks);
                out
            }
            Stmt::DoWhile { body, cond, label } => {
                let key = self.enter(label.or(own), true);
                let mut end = self.list(body, cur);
                let (breaks, continues) = self.leave(key);
                self.meet(&mut end, &continues);
                self.reads(cond, &end);
                let mut out = if is_true(cond) { self.full() } else { end };
                self.meet(&mut out, &breaks);
                out
            }
            Stmt::For {
                init,
                cond,
                update,
                body,
                label,
            } => {
                let start = self.list(init, cur);
                if let Some(c) = cond {
                    self.reads(c, &start);
                }
                let key = self.enter(label.or(own), true);
                let inner = self.copy(&start);
                let mut end = self.list(body, inner);
                let (breaks, continues) = self.leave(key);
                self.meet(&mut end, &continues);
                for u in update {
                    self.reads(u, &end);
                }
                let mut out = if cond.as_ref().is_none_or(is_true) {
                    self.full()
                } else {
                    start
                };
                self.meet(&mut out, &breaks);
                out
            }
            Stmt::ForEach {
                var,
                iter,
                body,
                label,
            }
            | Stmt::ForIn {
                var,
                range: iter,
                body,
                label,
            } => {
                self.reads(iter, &cur);
                let key = self.enter(label.or(own), true);
                let mut inner = self.copy(&cur);
                self.set_bit(&mut inner, *var);
                let _ = self.list(body, inner);
                let (breaks, _) = self.leave(key);
                let mut out = cur;
                self.meet(&mut out, &breaks);
                out
            }
            Stmt::Switch { subject, cases } => {
                self.reads(subject, &cur);
                let key = self.enter(own, false);
                let mut last = None;
                for c in cases {
                    let start = self.copy(&cur);
                    last = Some(self.list(&c.body, start));
                }
                let (breaks, _) = self.leave(key);
                let has_default = cases.iter().any(|c| c.is_default);
                let mut out = if has_default { self.full() } else { cur };
                self.meet(&mut out, &breaks);
                if let Some(last) = last {
                    self.meet(&mut out, &last);
                }
                out
            }
            Stmt::Try {
                resources,
                body,
                catches,
                finally,
            } => {
                let mut start = self.copy(&cur);
                for r in resources {
                    if let Some(e) = &r.init {
                        self.reads(e, &start);
                    }
                    self.set_bit(&mut start, r.local);
                }
                let mut out = self.list(body, start);
                for c in catches {
                    let mut inner = self.copy(&cur);
                    self.set_bit(&mut inner, c.param);
                    let after = self.list(&c.body, inner);
                    self.meet(&mut out, &after);
                }
                if let Some(f) = finally {
                    let after = self.list(f, cur);
                    self.work += self.words as u64;
                    for (o, a) in out.iter_mut().zip(&after) {
                        *o |= a;
                    }
                }
                out
            }
            Stmt::Synchronized { lock, body } => {
                self.reads(lock, &cur);
                self.list(body, cur)
            }
            // Kotlin's `key(..) { }` runs its body once, like a block.
            Stmt::ComposeKey { keys, body } => {
                for k in keys {
                    self.reads(k, &cur);
                }
                self.list(body, cur)
            }
            Stmt::CtorCall { outer, args, .. } => {
                if let Some(o) = outer {
                    self.reads(o, &cur);
                }
                for a in args {
                    self.reads(a, &cur);
                }
                cur
            }
            Stmt::Return(e) => {
                if let Some(e) = e {
                    self.reads(e, &cur);
                }
                self.full()
            }
            Stmt::Throw(e) => {
                self.reads(e, &cur);
                self.full()
            }
            Stmt::Break(l) => {
                let key = l.or_else(|| self.targets.last().map(|t| t.0));
                if let Some(k) = key {
                    if let Some(mut b) = self.breaks.remove(&k) {
                        self.meet(&mut b, &cur);
                        self.breaks.insert(k, b);
                    }
                }
                self.full()
            }
            Stmt::Continue(l) => {
                let key = l.or_else(|| self.targets.iter().rev().find(|t| t.1).map(|t| t.0));
                if let Some(k) = key {
                    if let Some(mut c) = self.continues.remove(&k) {
                        self.meet(&mut c, &cur);
                        self.continues.insert(k, c);
                    }
                }
                self.full()
            }
            Stmt::Labeled { label, stmt } => match &**stmt {
                inner @ (Stmt::While { .. }
                | Stmt::DoWhile { .. }
                | Stmt::For { .. }
                | Stmt::ForEach { .. }
                | Stmt::ForIn { .. }
                | Stmt::Switch { .. }) => self.stmt(inner, Some(*label), cur),
                other => {
                    let full = self.full();
                    self.breaks.insert(*label, full);
                    let mut out = self.stmt(other, None, cur);
                    if let Some(b) = self.breaks.remove(label) {
                        self.meet(&mut out, &b);
                    }
                    out
                }
            },
            Stmt::Nested(b) => self.list(b, cur),
            Stmt::Monitor { obj, .. } => {
                self.reads(obj, &cur);
                cur
            }
            Stmt::LocalClass(_) | Stmt::Comment(_) => cur,
        }
    }
}

/// The locals of `tracked` some read of `body` sees not definitely assigned, when each is
/// declared without an initialiser before its first occurrence; with the work done. Past
/// [`MAX_DA_WORK`] the answer is all of them.
fn not_definitely_assigned(body: &Body, tracked: &BTreeSet<LocalId>) -> (BTreeSet<LocalId>, u64) {
    let words = tracked.len().div_ceil(64).max(1);
    let mut slot = vec![u32::MAX; body.locals.len()];
    for (k, l) in tracked.iter().enumerate() {
        if let Some(s) = slot.get_mut(l.index()) {
            *s = k as u32;
        }
    }
    let mut da = Da {
        words,
        slot,
        bad: vec![0; words],
        breaks: HashMap::new(),
        targets: Vec::new(),
        continues: HashMap::new(),
        next_key: 0,
        work: (body.locals.len() + words) as u64,
        gave_up: false,
    };
    let _ = da.list(&body.stmts, vec![0u64; words]);
    let bad = if da.gave_up {
        tracked.clone()
    } else {
        tracked
            .iter()
            .copied()
            .filter(|&l| da.bit(&da.bad, l))
            .collect()
    };
    (bad, da.work)
}
