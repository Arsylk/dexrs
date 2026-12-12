//! The redundant copies pass (`docs/DECOMPILE.md` §8.1): an assignment `x = y;` between two
//! locals that stores the value `x` already holds.
//!
//! The structurer emits a variable's copy before every statement that can throw inside a
//! `try` whose handler reads it (`docs/STRUCTURE.md` §2 step 6: the copies of an exception
//! edge go before the block), so the same `fileOutputStream = fileOutputStream2;` repeats
//! before each call. The pass tracks, through each statement list in order, the pairs of
//! locals known to hold the same value: `x = y;` or `T x = y;` (both locals of one declared
//! type, so that no conversion makes a new value) establishes `x ≡ y`, and any write of
//! `x` or `y` (an assignment, an increment, a declaration, a for-each variable, a catch
//! parameter or resource) ends every pair it is in. A nested list starts from the pairs
//! that hold at every way into it: an `if` arm or a block from those before it (less what
//! the condition writes), a loop body, a `switch` case, a catch clause or `finally` from
//! those before the statement less everything the statement writes (the back edge, the
//! fall-through, the throwing points), a lambda body from none. After a compound statement
//! only the pairs it writes nothing of are kept. A store of a literal of the local's own
//! type (`x = 0;`, `T x = null;`) is tracked the same way, as the local holding that literal
//! (bit for bit: a `float` NaN is the same constant). An `x = y;` (or `x = k;`) that the
//! facts show already holds is removed:
//! `x` already holds `y`'s value at that point on every path, exceptional ones included,
//! so neither a later read nor a handler or `finally` can tell. Each rewrite removes a
//! statement.
//!
//! # Cost
//!
//! At most [`MAX_FACTS`] pairs and as many literal facts are kept (past it the oldest goes,
//! which only keeps a copy), literals are shared between the copies of the facts rather
//! than copied, and each list is rebuilt in one pass: a statement costs a bounded number of
//! fact operations, charged with the walks that find what each statement writes (one per
//! statement, again only when a copy inside it went).

use std::rc::Rc;

use dexrs_ast::{Expr, ExprKind, Literal, LocalId, Stmt, UnitAst};
use dexrs_ir::Fuel;

use crate::driver::Pass;
use crate::expr::cx::{Cx, rewrite_code};
use crate::facts::UnitFacts;
use crate::walk::{self, Part, PartMut, WALK_DEPTH};

/// `x = y;` storing what `x` already holds, removed.
pub(crate) struct RedundantCopies;

impl Pass for RedundantCopies {
    fn name(&self) -> &'static str {
        "redundant copies"
    }

    fn run(&self, unit: &mut UnitAst, facts: &UnitFacts<'_>, fuel: &mut Fuel) -> bool {
        rewrite_code(
            unit,
            facts,
            fuel,
            |m| {
                crate::tidy::util::any_stmt(&m.body.stmts, |s| {
                    matches!(s, Stmt::Try { .. })
                        || walk::as_assignment(s).is_some_and(|(t, v)| {
                            walk::as_local(t).is_some()
                                && matches!(v.kind, ExprKind::Local(_) | ExprKind::Lit(_))
                        })
                })
            },
            |m| {
                crate::tidy::util::any_stmt(&m.body.stmts, |s| {
                    matches!(s, Stmt::Try { .. })
                        || walk::as_assignment(s).is_some_and(|(t, v)| {
                            walk::as_local(t).is_some()
                                && matches!(v.kind, ExprKind::Local(_) | ExprKind::Lit(_))
                        })
                })
            },
            |cx, stmts| {
                let mut changed = false;
                let mut pairs = Pairs::default();
                list(cx, stmts, &mut pairs, &mut changed, None, 0);
                changed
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

/// The most pairs, and the most literal facts, the pass keeps at a time: past it the
/// oldest goes (forgetting a fact only keeps a copy). Every statement looks the facts up
/// and every compound statement copies them, so the bound keeps the pass linear in the
/// statements however many locals a method stores into.
const MAX_FACTS: usize = 64;

/// Pairs of locals known to hold the same value, each ordered, and locals known to hold a
/// literal, oldest first. A literal is shared, not copied, by the copies of the facts.
#[derive(Clone, Debug, Default)]
struct Pairs(Vec<(LocalId, LocalId)>, Vec<(LocalId, Rc<Literal>)>);

impl Pairs {
    const fn key(a: LocalId, b: LocalId) -> (LocalId, LocalId) {
        if a.0 <= b.0 { (a, b) } else { (b, a) }
    }

    fn is_empty(&self) -> bool {
        self.0.is_empty() && self.1.is_empty()
    }

    /// The work units of one scan or copy of the facts: one per eight facts.
    fn cost(&self) -> u64 {
        (self.0.len().saturating_add(self.1.len()) / 8) as u64
    }

    fn holds(&self, a: LocalId, b: LocalId) -> bool {
        self.0.contains(&Self::key(a, b))
    }

    fn add(&mut self, a: LocalId, b: LocalId) {
        let k = Self::key(a, b);
        if !self.0.contains(&k) {
            if self.0.len() >= MAX_FACTS {
                self.0.remove(0);
            }
            self.0.push(k);
        }
    }

    fn holds_lit(&self, l: LocalId, v: &Literal) -> bool {
        self.1.iter().any(|(x, w)| *x == l && **w == *v)
    }

    fn add_lit(&mut self, l: LocalId, v: Rc<Literal>) {
        if self.1.len() >= MAX_FACTS {
            self.1.remove(0);
        }
        self.1.push((l, v));
    }

    fn kill(&mut self, l: LocalId) {
        self.0.retain(|&(a, b)| a != l && b != l);
        self.1.retain(|(x, _)| *x != l);
    }

    /// Ends every fact about a local of `ls`, sorted and without repeats.
    fn kill_all(&mut self, ls: &[LocalId]) {
        if ls.is_empty() {
            return;
        }
        let hit = |l: &LocalId| ls.binary_search(l).is_ok();
        self.0.retain(|(a, b)| !hit(a) && !hit(b));
        self.1.retain(|(x, _)| !hit(x));
    }

    /// Everything ends: a write the walk could not see may have hit any pair.
    fn clear(&mut self) {
        self.0.clear();
        self.1.clear();
    }
}

/// The local and literal of a store `x = k` (or `T x = k`) of a literal of the local's own
/// declared type.
fn lit_store<'a>(cx: &Cx<'_>, s: &'a Stmt) -> Option<(LocalId, &'a Literal, bool)> {
    let (x, v, declares) = if let Stmt::Declare {
        local,
        init: Some(v),
    } = s
    {
        (*local, v, true)
    } else {
        let (t, v) = walk::as_assignment(s)?;
        (walk::as_local(t)?, v, false)
    };
    let ExprKind::Lit(k) = &v.kind else {
        return None;
    };
    (cx.locals.get(x.index())?.ty == v.ty).then_some((x, k, declares))
}

/// The locals `x` and `y` of a copy `x = y` (or `T x = y`) between two locals of one
/// declared type.
fn copy_of(cx: &Cx<'_>, s: &Stmt) -> Option<(LocalId, LocalId, bool)> {
    let (x, y, declares) = if let Stmt::Declare {
        local,
        init: Some(v),
    } = s
    {
        (*local, walk::as_local(v)?, true)
    } else {
        let (t, v) = walk::as_assignment(s)?;
        (walk::as_local(t)?, walk::as_local(v)?, false)
    };
    if x == y {
        return None;
    }
    let tx = cx.locals.get(x.index())?;
    let ty = cx.locals.get(y.index())?;
    (tx.ty == ty.ty).then_some((x, y, declares))
}

/// What a walk for the locals written saw.
#[derive(Default)]
struct Written {
    locals: Vec<LocalId>,
    nodes: u64,
    truncated: bool,
}

impl Written {
    /// The statements `stmts`, `depth` levels down, as [`walk::for_each_node`] walks them.
    fn stmts(&mut self, stmts: &[Stmt], depth: usize) {
        if depth > WALK_DEPTH {
            self.truncated = true;
            return;
        }
        for s in stmts {
            self.nodes = self.nodes.saturating_add(1);
            match s {
                Stmt::Declare { local, .. } => self.locals.push(*local),
                Stmt::ForEach { var, .. } | Stmt::ForIn { var, .. } => self.locals.push(*var),
                Stmt::Try {
                    resources, catches, ..
                } => {
                    self.locals.extend(resources.iter().map(|r| r.local));
                    self.locals.extend(catches.iter().map(|c| c.param));
                }
                _ => {}
            }
            walk::stmt_parts(s, &mut |p| match p {
                Part::Stmts(l) => self.stmts(l, depth + 1),
                Part::Expr(e) => self.expr(e, depth + 1),
            });
        }
    }

    /// The expression `e`, `depth` levels down.
    fn expr(&mut self, e: &Expr, depth: usize) {
        if depth > WALK_DEPTH {
            self.truncated = true;
            return;
        }
        self.nodes = self.nodes.saturating_add(1);
        match &e.kind {
            ExprKind::Assign { target, .. } => self.locals.extend(walk::as_local(target)),
            ExprKind::Unary { op, e: x } if op.is_increment() => {
                self.locals.extend(walk::as_local(x));
            }
            ExprKind::Lambda { params, .. } => self.locals.extend(params.iter().copied()),
            ExprKind::KLambda(kl) => self.locals.extend(kl.params.iter().map(|p| p.local)),
            ExprKind::When(wx) => {
                if let Some(b) = wx.subject.as_ref().and_then(|s| s.binding) {
                    self.locals.push(b);
                }
            }
            ExprKind::TryExpr { catches, .. } => {
                self.locals.extend(catches.iter().map(|c| c.param));
            }
            _ => {}
        }
        walk::expr_parts(e, &mut |p| match p {
            Part::Expr(x) => self.expr(x, depth + 1),
            Part::Stmts(l) => self.stmts(l, depth + 1),
        });
    }

    /// The locals written, sorted and without repeats, with the walk's work charged; `None`
    /// when the walk was cut short.
    fn finish(mut self, cx: &Cx<'_>) -> Option<Vec<LocalId>> {
        // A failed charge stops the pass at its next statement.
        let _ = cx.charge(self.nodes);
        if self.truncated {
            return None;
        }
        self.locals.sort_unstable();
        self.locals.dedup();
        Some(self.locals)
    }
}

/// The locals `stmts` write, anywhere (declarations, assignments, increments, for-each
/// variables, catch parameters, resources, lambda parameters), sorted; `None` when the
/// walk was cut short.
fn writes(cx: &Cx<'_>, stmts: &[Stmt]) -> Option<Vec<LocalId>> {
    let mut w = Written::default();
    w.stmts(stmts, 0);
    w.finish(cx)
}

/// The locals the expressions `es` write, as [`writes`] of statements holding them.
fn writes_in(cx: &Cx<'_>, es: &[&Expr]) -> Option<Vec<LocalId>> {
    let mut w = Written::default();
    for e in es {
        w.expr(e, 1);
    }
    w.finish(cx)
}

/// `pairs` less what `w` writes (everything when `w` is unknown).
fn without(cx: &Cx<'_>, pairs: &Pairs, w: Option<&[LocalId]>) -> Pairs {
    if pairs.is_empty() {
        return Pairs::default();
    }
    let _ = cx.charge(pairs.cost());
    match w {
        Some(w) => {
            let mut p = pairs.clone();
            p.kill_all(w);
            p
        }
        None => Pairs::default(),
    }
}

/// Extends `dst` with `src` (for bottom-up written-local collection).
fn merge_written(dst: &mut Written, src: &Written) {
    dst.truncated |= src.truncated;
    dst.locals.extend_from_slice(&src.locals);
}

/// One statement list, entered with `pairs`; leaves in `pairs` what holds after it. The
/// list is rebuilt in one pass, without the copies found redundant. When `out` is `Some`,
/// records every local written by the kept statements of `stmts` (avoiding top-down
/// re-walks on nested `If`/`Nested`/`Synchronized`/`Labeled`).
fn list(
    cx: &Cx<'_>,
    stmts: &mut Vec<Stmt>,
    pairs: &mut Pairs,
    changed: &mut bool,
    mut out: Option<&mut Written>,
    depth: usize,
) {
    if depth > WALK_DEPTH || cx.out_of_fuel() {
        pairs.clear();
        if let Some(ow) = out.as_mut() {
            ow.truncated = true;
        }
        return;
    }
    let old = std::mem::take(stmts);
    stmts.reserve(old.len());
    let mut rest = old.into_iter();
    let mut stopped = false;
    for mut s in rest.by_ref() {
        // Each statement looks the facts up and ends some.
        if !cx.charge(1 + pairs.cost()) {
            stmts.push(s);
            stopped = true;
            break;
        }
        if let Some((x, lit, declares)) = lit_store(cx, &s) {
            if !declares && pairs.holds_lit(x, lit) {
                *changed = true;
                continue;
            }
            let lit = Rc::new(lit.clone());
            pairs.kill(x);
            pairs.add_lit(x, lit);
            if let Some(ow) = out.as_mut() {
                ow.locals.push(x);
            }
            stmts.push(s);
            continue;
        }
        if let Some((x, y, declares)) = copy_of(cx, &s) {
            if !declares && pairs.holds(x, y) {
                *changed = true;
                continue;
            }
            pairs.kill(x);
            pairs.add(x, y);
            if let Some(ow) = out.as_mut() {
                ow.locals.push(x);
            }
            // A declaration's initialiser may hold a lambda; a copy holds none.
            stmts.push(s);
            continue;
        }
        let mut inner = false;
        let need_writes = !pairs.is_empty() || out.is_some();
        let w = stmt(cx, &mut s, pairs, &mut inner, need_writes, depth + 1);
        *changed |= inner;
        if let Some(w) = w {
            if !pairs.is_empty() {
                if w.truncated {
                    pairs.clear();
                } else {
                    pairs.kill_all(&w.locals);
                }
            }
            if let Some(ow) = out.as_mut() {
                merge_written(ow, &w);
            }
        }
        stmts.push(s);
    }
    if stopped {
        if let Some(ow) = out.as_mut() {
            ow.truncated = true;
        }
        pairs.clear();
    }
    stmts.extend(rest);
}

/// The nested lists of `s`, each entered with the pairs that hold at every way into it.
/// When `need_writes` is true, returns the locals written by `s` (after any inner copy
/// removals, with `locals` sorted and deduped when `!truncated`).
fn stmt(
    cx: &Cx<'_>,
    s: &mut Stmt,
    before: &Pairs,
    changed: &mut bool,
    need_writes: bool,
    depth: usize,
) -> Option<Written> {
    if depth > WALK_DEPTH {
        return need_writes.then(|| {
            let mut w = Written::default();
            w.stmts(std::slice::from_ref(s), 0);
            let _ = cx.charge(w.nodes);
            if !w.truncated {
                w.locals.sort_unstable();
                w.locals.dedup();
            }
            w
        });
    }
    let pre_all = if !before.is_empty()
        && matches!(
            s,
            Stmt::Try { .. }
                | Stmt::While { .. }
                | Stmt::DoWhile { .. }
                | Stmt::For { .. }
                | Stmt::ForEach { .. }
                | Stmt::ForIn { .. }
                | Stmt::Switch { .. }
        ) {
        writes(cx, std::slice::from_ref(s))
    } else {
        None
    };
    match s {
        Stmt::If { cond, then, else_ } => {
            let cond_w = if !before.is_empty() || need_writes {
                let mut w = Written::default();
                w.expr(cond, 1);
                let _ = cx.charge(w.nodes);
                if !w.truncated {
                    w.locals.sort_unstable();
                    w.locals.dedup();
                }
                Some(w)
            } else {
                None
            };
            let entry = if before.is_empty() {
                Pairs::default()
            } else {
                without(
                    cx,
                    before,
                    cond_w
                        .as_ref()
                        .filter(|w| !w.truncated)
                        .map(|w| w.locals.as_slice()),
                )
            };
            lambdas(cx, cond, changed, depth);
            let mut acc = need_writes.then(Written::default);
            if let (Some(a), Some(cw)) = (acc.as_mut(), cond_w.as_ref()) {
                merge_written(a, cw);
            }
            if !entry.is_empty() {
                let _ = cx.charge(entry.cost());
            }
            list(cx, then, &mut entry.clone(), changed, acc.as_mut(), depth);
            list(cx, else_, &mut { entry }, changed, acc.as_mut(), depth);
            if let Some(a) = acc.as_mut() {
                if !a.truncated {
                    a.locals.sort_unstable();
                    a.locals.dedup();
                }
            }
            acc
        }
        Stmt::Nested(body) => {
            if !before.is_empty() {
                let _ = cx.charge(before.cost());
            }
            let mut acc = need_writes.then(Written::default);
            list(cx, body, &mut before.clone(), changed, acc.as_mut(), depth);
            if let Some(a) = acc.as_mut() {
                if !a.truncated {
                    a.locals.sort_unstable();
                    a.locals.dedup();
                }
            }
            acc
        }
        Stmt::Synchronized { lock, body } => {
            let lock_w = if !before.is_empty() || need_writes {
                let mut w = Written::default();
                w.expr(lock, 1);
                let _ = cx.charge(w.nodes);
                if !w.truncated {
                    w.locals.sort_unstable();
                    w.locals.dedup();
                }
                Some(w)
            } else {
                None
            };
            let mut entry = if before.is_empty() {
                Pairs::default()
            } else {
                without(
                    cx,
                    before,
                    lock_w
                        .as_ref()
                        .filter(|w| !w.truncated)
                        .map(|w| w.locals.as_slice()),
                )
            };
            lambdas(cx, lock, changed, depth);
            let mut acc = need_writes.then(Written::default);
            if let (Some(a), Some(lw)) = (acc.as_mut(), lock_w.as_ref()) {
                merge_written(a, lw);
            }
            list(cx, body, &mut entry, changed, acc.as_mut(), depth);
            if let Some(a) = acc.as_mut() {
                if !a.truncated {
                    a.locals.sort_unstable();
                    a.locals.dedup();
                }
            }
            acc
        }
        Stmt::Labeled { stmt: inner, .. } => {
            if let Stmt::Nested(body) = &mut **inner {
                if !before.is_empty() {
                    let _ = cx.charge(before.cost());
                }
                let mut acc = need_writes.then(Written::default);
                list(
                    cx,
                    body,
                    &mut before.clone(),
                    changed,
                    acc.as_mut(),
                    depth + 1,
                );
                if let Some(a) = acc.as_mut() {
                    if !a.truncated {
                        a.locals.sort_unstable();
                        a.locals.dedup();
                    }
                }
                acc
            } else {
                stmt(cx, inner, before, changed, need_writes, depth + 1)
            }
        }
        Stmt::Try {
            resources,
            body,
            catches,
            finally,
        } => {
            let whole = if before.is_empty() {
                Pairs::default()
            } else {
                without(cx, before, pre_all.as_deref())
            };
            let mut entry = if before.is_empty() {
                Pairs::default()
            } else {
                let inits: Vec<&Expr> = resources.iter().filter_map(|r| r.init.as_ref()).collect();
                let mut e = without(cx, before, writes_in(cx, &inits).as_deref());
                let mut declared: Vec<LocalId> = resources.iter().map(|r| r.local).collect();
                declared.sort_unstable();
                declared.dedup();
                e.kill_all(&declared);
                e
            };
            let mut acc = need_writes.then(Written::default);
            if let Some(a) = acc.as_mut() {
                for r in resources.iter() {
                    a.locals.push(r.local);
                    if let Some(e) = &r.init {
                        a.expr(e, 1);
                    }
                }
                let _ = cx.charge(a.nodes);
                a.nodes = 0;
                for c in catches.iter() {
                    a.locals.push(c.param);
                }
            }
            for r in resources.iter_mut() {
                if let Some(e) = &mut r.init {
                    lambdas(cx, e, changed, depth);
                }
            }
            list(cx, body, &mut entry, changed, acc.as_mut(), depth);
            for c in catches.iter_mut() {
                if !whole.is_empty() {
                    let _ = cx.charge(whole.cost());
                }
                list(
                    cx,
                    &mut c.body,
                    &mut whole.clone(),
                    changed,
                    acc.as_mut(),
                    depth,
                );
            }
            if let Some(f) = finally {
                if !whole.is_empty() {
                    let _ = cx.charge(whole.cost());
                }
                list(cx, f, &mut whole.clone(), changed, acc.as_mut(), depth);
            }
            if let Some(a) = acc.as_mut() {
                if !a.truncated {
                    a.locals.sort_unstable();
                    a.locals.dedup();
                }
            }
            acc
        }
        Stmt::Expr(_)
        | Stmt::Declare { .. }
        | Stmt::Return(_)
        | Stmt::Throw(_)
        | Stmt::Break(_)
        | Stmt::Continue(_) => {
            // No list of its own: its expressions may hold lambdas.
            walk::stmt_parts_mut(s, &mut |p| {
                if let PartMut::Expr(e) = p {
                    lambdas(cx, e, changed, depth);
                }
            });
            need_writes.then(|| {
                let mut w = Written::default();
                w.stmts(std::slice::from_ref(s), 0);
                let _ = cx.charge(w.nodes);
                if !w.truncated {
                    w.locals.sort_unstable();
                    w.locals.dedup();
                }
                w
            })
        }
        _ => {
            // Loops and switches: every list is entered from several places. Their own
            // expressions may hold lambdas.
            let mut acc = need_writes.then(Written::default);
            if let Some(a) = acc.as_mut() {
                match s {
                    Stmt::ForEach { var, .. } | Stmt::ForIn { var, .. } => a.locals.push(*var),
                    _ => {}
                }
            }
            let mut whole: Option<Pairs> = None;
            walk::stmt_parts_mut(s, &mut |p| match p {
                PartMut::Stmts(l) => {
                    let w = whole.get_or_insert_with(|| {
                        if before.is_empty() {
                            Pairs::default()
                        } else {
                            without(cx, before, pre_all.as_deref())
                        }
                    });
                    if !w.is_empty() {
                        let _ = cx.charge(w.cost());
                    }
                    list(cx, l, &mut w.clone(), changed, acc.as_mut(), depth);
                }
                PartMut::Stmt(inner) => {
                    let w = whole.get_or_insert_with(|| {
                        if before.is_empty() {
                            Pairs::default()
                        } else {
                            without(cx, before, pre_all.as_deref())
                        }
                    });
                    if let Some(sub) = stmt(cx, inner, w, changed, need_writes, depth + 1) {
                        if let Some(a) = acc.as_mut() {
                            merge_written(a, &sub);
                        }
                    }
                }
                PartMut::Expr(e) => {
                    lambdas(cx, e, changed, depth);
                    if let Some(a) = acc.as_mut() {
                        a.expr(e, 1);
                        let _ = cx.charge(a.nodes);
                        a.nodes = 0;
                    }
                }
            });
            if let Some(a) = acc.as_mut() {
                if !a.truncated {
                    a.locals.sort_unstable();
                    a.locals.dedup();
                }
            }
            acc
        }
    }
}

/// The block lambdas inside `e`, each entered with no pairs.
fn lambdas(cx: &Cx<'_>, e: &mut Expr, changed: &mut bool, depth: usize) {
    if depth > WALK_DEPTH {
        return;
    }
    walk::expr_parts_mut(e, &mut |p| match p {
        PartMut::Expr(x) => lambdas(cx, x, changed, depth + 1),
        PartMut::Stmts(l) => list(cx, l, &mut Pairs::default(), changed, None, depth),
        PartMut::Stmt(s) => {
            let _ = stmt(cx, s, &Pairs::default(), changed, false, depth + 1);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pairs_end_with_a_write() {
        let (a, b, c) = (LocalId(0), LocalId(1), LocalId(2));
        let mut p = Pairs::default();
        p.add(a, b);
        assert!(p.holds(b, a));
        p.add(b, c);
        p.kill(a);
        assert!(!p.holds(a, b));
        assert!(p.holds(c, b));
        p.kill_all(&[c]);
        assert!(p.0.is_empty());
    }

    #[test]
    fn facts_stay_bounded_and_keep_the_latest() {
        let mut p = Pairs::default();
        for i in 0..5_000u32 {
            p.add(LocalId(i), LocalId(i + 1));
            p.add_lit(LocalId(i), Rc::new(Literal::Int(i as i32)));
        }
        assert_eq!(p.0.len(), MAX_FACTS);
        assert_eq!(p.1.len(), MAX_FACTS);
        assert_eq!(p.cost(), (2 * MAX_FACTS / 8) as u64);
        // The oldest went, the latest hold.
        assert!(!p.holds(LocalId(0), LocalId(1)));
        assert!(p.holds(LocalId(4_999), LocalId(5_000)));
        assert!(p.holds_lit(LocalId(4_999), &Literal::Int(4_999)));
        assert!(!p.holds_lit(LocalId(0), &Literal::Int(0)));
        // A copy of the facts shares the literals.
        let q = p.clone();
        assert!(Rc::ptr_eq(&p.1[0].1, &q.1[0].1));
    }
}
