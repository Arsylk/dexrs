//! The last steps over the formed statements: loop forms (`while`, `do-while`), branch
//! normalisation, labels only where needed, the `return`s Java forbids or does not need,
//! and declarations where definite assignment lets every use see the variable assigned.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use dexrs_ast::{
    Body, Expr, ExprKind, JType, LabelId, Literal, LocalId, LocalRole, MethodKind, Stmt,
    can_complete_normally,
};
use dexrs_model::Prim;

use crate::form::negate;

/// Runs every pass over a method body.
pub(crate) fn finish(
    body: &mut Body,
    m: &MethodFacts,
    next_label: &mut u32,
) -> (u64, Option<Expr>) {
    let kind = m.kind;
    let mut work = 0;
    branches(&mut body.stmts, &mut work);
    loops(&mut body.stmts, &mut work);
    branches(&mut body.stmts, &mut work);
    unlabel(&mut body.stmts, &mut work);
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
    declare(body, &mut work);
    (work, dropped)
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
    let [Stmt::Synchronized { lock, .. }] = body.stmts.as_slice() else {
        return None;
    };
    let same = match &lock.kind {
        ExprKind::This => !m.kind.is_static(),
        ExprKind::ClassLit(JType::Class { ty, .. }) => m.kind.is_static() && *ty == m.class,
        _ => false,
    };
    if !same {
        return None;
    }
    if let Some(Stmt::Synchronized { body: inner, lock }) = body.stmts.pop() {
        body.stmts = inner;
        return Some(lock);
    }
    None
}

/// A constructor's `super(..)` or `this(..)` inside a leading labeled block moves out of
/// it, with the statements before it: Java wants it first in the body, and nothing before
/// it can jump to the label.
fn hoist_ctor_call(stmts: &mut Vec<Stmt>) {
    for _ in 0..64 {
        let Some(Stmt::Labeled { label, stmt }) = stmts.first_mut() else {
            return;
        };
        let label = *label;
        let Stmt::Nested(inner) = &mut **stmt else {
            return;
        };
        let Some(k) = inner
            .iter()
            .position(|s| matches!(s, Stmt::CtorCall { .. }))
        else {
            return;
        };
        let prefix = inner.get(..=k).unwrap_or(&[]);
        if targets(prefix, label, false) {
            return;
        }
        let moved: Vec<Stmt> = inner.drain(..=k).collect();
        let n = moved.len();
        stmts.splice(0..0, moved);
        let _ = n;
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

    /// The statement at depth `d` that holds statement `(l, i)`.
    fn up_to(&self, (mut l, mut i): (usize, usize), d: usize) -> (usize, usize) {
        while self.depth(l) > d {
            match self.parent.get(l).and_then(|p| p.0) {
                Some(p) => (l, i) = p,
                None => break,
            }
        }
        (l, i)
    }

    /// The innermost list holding both statements, with the earlier of the two
    /// statements there that hold them.
    fn meet(&self, first: (usize, usize), second: (usize, usize)) -> (usize, usize) {
        let depth = self.depth(first.0).min(self.depth(second.0));
        let mut left = self.up_to(first, depth);
        let mut right = self.up_to(second, depth);
        while left.0 != right.0 {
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
/// otherwise the declaration takes the type's default value, so that every use is
/// definitely assigned whatever Java's rules (JLS 16) conclude about loops, labeled
/// blocks and `try`.
fn declare(body: &mut Body, work: &mut u64) {
    let mut scan = Scan {
        parent: Vec::new(),
        occ: BTreeMap::new(),
        catch_params: BTreeSet::new(),
    };
    scan_list(&body.stmts, None, &mut scan, work);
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
            at = scan.meet(at, (o.list, o.idx));
        }
        let (list, idx) = at;
        let d = scan.depth(list);
        // The first statement there is a plain assignment to the variable that holds no
        // other occurrence of it.
        let mut direct_assign = false;
        let mut other_inside = false;
        for o in occs {
            *work += 1;
            if scan.up_to((o.list, o.idx), d) != (list, idx) {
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
            inserts
                .entry(list)
                .or_default()
                .entry(idx)
                .or_default()
                .push(l);
        }
    }
    let mut next = 0;
    let defaults: HashMap<LocalId, JType> = body
        .locals
        .iter()
        .enumerate()
        .filter_map(|(i, d)| LocalId::from_index(i).map(|l| (l, d.ty.clone())))
        .collect();
    apply(&mut body.stmts, &mut next, &inserts, &converts, &defaults);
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

fn apply(
    stmts: &mut Vec<Stmt>,
    next: &mut usize,
    inserts: &HashMap<usize, BTreeMap<usize, Vec<LocalId>>>,
    converts: &HashMap<usize, BTreeSet<usize>>,
    defaults: &HashMap<LocalId, JType>,
) {
    let id = *next;
    *next += 1;
    for s in stmts.iter_mut() {
        apply_children(s, next, inserts, converts, defaults);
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
        for (&i, ls) in ins.iter().rev() {
            for &l in ls.iter().rev() {
                let ty = defaults.get(&l).cloned().unwrap_or(JType::INT);
                let at = i.min(stmts.len());
                stmts.insert(
                    at,
                    Stmt::Declare {
                        local: l,
                        init: Some(default_value(&ty)),
                    },
                );
            }
        }
    }
}

fn apply_children(
    s: &mut Stmt,
    next: &mut usize,
    inserts: &HashMap<usize, BTreeMap<usize, Vec<LocalId>>>,
    converts: &HashMap<usize, BTreeSet<usize>>,
    defaults: &HashMap<LocalId, JType>,
) {
    match s {
        Stmt::Labeled { stmt, .. } => match &mut **stmt {
            Stmt::Nested(b) => apply(b, next, inserts, converts, defaults),
            other => apply_children(other, next, inserts, converts, defaults),
        },
        s => for_each_list_mut(s, &mut |l| apply(l, next, inserts, converts, defaults)),
    }
}
