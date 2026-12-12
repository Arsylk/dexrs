//! The jump to return pass (`docs/DECOMPILE.md` §8.1): a `break` whose continuation is
//! one `return` or `throw` (or the end of a `void` body) becomes that statement.
//!
//! The *continuation* of a labeled block or a loop is what runs right after it: the one
//! statement that follows it in its list when that is the list's last statement and a
//! `return` or `throw`; or, when it ends its list, the continuation of the enclosing
//! `if`, block, labeled statement, last `switch` group, `try` body, catch clause or
//! `synchronized` body; or, at the end of the top-level list of a `void` method or
//! constructor, `return;`. A loop body and every other place have none.
//!
//! Every jump that leaves a target with a continuation `C` (a `break L` naming it, an
//! unlabeled `break` whose innermost loop or switch is the loop) is replaced by a copy of
//! `C`, when for all of them:
//!
//! - no `finally`, no `try` with resources and no Compose `key` lies between the jump and
//!   `C` (the `finally` or the `close()` would run after `C` instead of before it);
//! - when a `try` body or a `synchronized` body lies between them, `C` is *quiet* (the
//!   quiet continuation of *labeled blocks*: `return;`, or a `return` of a value that can
//!   neither throw nor needs a boxing or unboxing conversion): no handler can tell it ran
//!   inside, and holding the monitor while it runs changes nothing; a `return` leaves both
//!   as the `break` did, and a `throw` (never quiet) crosses neither;
//! - `C` may be copied ([`copyable`]: at most [`MAX_TAIL_NODES`] nodes, no lambda, anonymous
//!   class or switch expression), to at most [`MAX_COPIES`] places;
//! - no jump of the target lies in an expression (a Kotlin `?: break`).
//!
//! `C` runs immediately after the jump in the original, so the copy runs the same
//! statements in the same order; a definitely assigned local at the place of `C` is
//! definitely assigned before every jump that reaches it. A target is rewritten whole or
//! not at all. A statement left unreachable (the original `C`, after a target that can no
//! longer complete normally) goes. The static initialiser, where Java has no `return`, is
//! left alone.
//!
//! # Termination
//!
//! Every rewrite removes at least one `break` and adds none (`C` holds no jump but its
//! own `return` or `throw`).

use std::rc::Rc;

use dexrs_ast::{ElvisDefault, ExprKind, JType, LabelId, MethodKind, Stmt, UnitAst};
use dexrs_ir::Fuel;

use crate::driver::Pass;
use crate::expr::cx::{Cx, rewrite_code};
use crate::facts::UnitFacts;
#[cfg(doc)]
use crate::tidy::labels::MAX_TAIL_NODES;
use crate::tidy::labels::{MAX_COPIES, copyable, quiet_stmts};
use crate::tidy::util::{is_loop, own_label};
use crate::walk::{self, Part, WALK_DEPTH};

/// A `break` whose continuation is one `return` or `throw`, as that statement.
pub(crate) struct JumpToReturn;

impl Pass for JumpToReturn {
    fn name(&self) -> &'static str {
        "jump to return"
    }

    fn run(&self, unit: &mut UnitAst, facts: &UnitFacts<'_>, fuel: &mut Fuel) -> bool {
        rewrite_code(
            unit,
            facts,
            fuel,
            |m| m.kind != MethodKind::StaticInit && has_break(&m.body.stmts),
            |m| has_break(&m.body.stmts),
            rewrite_body,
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

/// Whether `stmts` hold a `break` (a walk cut short answers yes).
fn has_break(stmts: &[Stmt]) -> bool {
    crate::tidy::util::any_stmt(stmts, |s| matches!(s, Stmt::Break(_)))
}

/// A continuation: the statement, whether it is quiet, and whether it is a loop-end `continue;`.
#[derive(Clone)]
struct Cont {
    stmt: Rc<Stmt>,
    quiet: bool,
    is_continue: bool,
}

/// What a jump may leave.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Loop,
    Switch,
    Block,
}

/// A statement the walk is inside of that a `break` may leave.
struct Active {
    labels: Vec<LabelId>,
    kind: Kind,
    /// The candidate it is, when it has a continuation.
    cand: Option<usize>,
    /// The crossing counters when it was entered.
    quiet_at: u32,
    blocked_at: u32,
    loop_depth_at: u32,
}

/// A target with a continuation.
struct Cand {
    cont: Cont,
    sites: u32,
    ok: bool,
}

/// The read-only walk: the targets, their continuations and jumps, in walk order.
struct Scan<'a> {
    ret: Option<&'a JType>,
    locals: &'a [dexrs_ast::LocalDecl],
    active: Vec<Active>,
    cands: Vec<Cand>,
    /// For every `break` statement in walk order, the candidate it leaves.
    sites: Vec<Option<usize>>,
    /// How many `try` and `synchronized` bodies enclose the place.
    quiet: u32,
    /// How many `finally` blocks, `try` statements with a `finally` or resources and
    /// Compose `key` bodies enclose the place.
    blocked: u32,
    /// How many loops enclose the place (for loop-end `continue;` targeting).
    loop_depth: u32,
    work: u64,
    truncated: bool,
}

impl Scan<'_> {
    /// `s` as a continuation, when it is one. Only quiet `return` statements (no calls,
    /// casts, allocations, boxing or unboxing) and plain `throw local;` are accepted so that
    /// replacing a `break` never duplicates calls or expressions across CFG blocks.
    fn exit(&mut self, s: &Stmt) -> Option<Cont> {
        let one = std::slice::from_ref(s);
        match s {
            Stmt::Return(_) => {
                if !copyable(one) || !quiet_stmts(one, self.ret, self.locals) {
                    return None;
                }
                Some(Cont {
                    stmt: Rc::new(s.clone()),
                    quiet: true,
                    is_continue: false,
                })
            }
            Stmt::Throw(e) if matches!(e.kind, ExprKind::Local(_)) => Some(Cont {
                stmt: Rc::new(s.clone()),
                quiet: false,
                is_continue: false,
            }),
            _ => None,
        }
    }

    fn list(&mut self, stmts: &[Stmt], after: Option<&Cont>, depth: usize) {
        if depth > WALK_DEPTH {
            self.truncated = true;
            return;
        }
        let n = stmts.len();
        for (i, s) in stmts.iter().enumerate() {
            let owned;
            let cont = if i + 1 == n {
                after
            } else if i + 2 == n {
                owned = stmts.get(i + 1).and_then(|c| self.exit(c));
                owned.as_ref()
            } else {
                None
            };
            self.stmt(s, cont, depth + 1);
        }
    }

    fn stmt(&mut self, s: &Stmt, cont: Option<&Cont>, depth: usize) {
        self.work = self.work.saturating_add(1);
        let mut labels = Vec::new();
        let mut cur = s;
        for _ in 0..8 {
            match cur {
                Stmt::Labeled { label, stmt } => {
                    labels.push(*label);
                    cur = stmt;
                }
                _ => break,
            }
        }
        if matches!(cur, Stmt::Labeled { .. }) {
            self.truncated = true;
            return;
        }
        labels.extend(own_label(cur));
        let kind = if is_loop(cur) {
            Some(Kind::Loop)
        } else if matches!(cur, Stmt::Switch { .. }) {
            Some(Kind::Switch)
        } else if !labels.is_empty() {
            Some(Kind::Block)
        } else {
            None
        };
        if let Some(kind) = kind {
            let cand = match (kind, cont) {
                (Kind::Block, Some(c)) => {
                    self.cands.push(Cand {
                        cont: c.clone(),
                        sites: 0,
                        ok: true,
                    });
                    Some(self.cands.len() - 1)
                }
                (Kind::Loop, Some(c)) if !c.is_continue => {
                    self.cands.push(Cand {
                        cont: c.clone(),
                        sites: 0,
                        ok: true,
                    });
                    Some(self.cands.len() - 1)
                }
                _ => None,
            };
            self.active.push(Active {
                labels,
                kind,
                cand,
                quiet_at: self.quiet,
                blocked_at: self.blocked,
                loop_depth_at: self.loop_depth,
            });
            if kind == Kind::Loop {
                self.loop_depth += 1;
            }
        }
        self.check_exprs(cur);
        self.inner(cur, cont, depth);
        if let Some(kind) = kind {
            if kind == Kind::Loop {
                self.loop_depth -= 1;
            }
            self.active.pop();
        }
    }

    /// Refuses every target being walked when a direct expression of `s` holds a jump (a
    /// Kotlin `?: break`, a statement of an expression).
    fn check_exprs(&mut self, s: &Stmt) {
        if !self.active.iter().any(|a| a.cand.is_some()) {
            return;
        }
        let hit = std::cell::Cell::new(false);
        let mut nodes = 0usize;
        let mut cut = false;
        walk::stmt_parts(s, &mut |p| {
            if let Part::Expr(e) = p {
                let w = walk::for_each_node_in(
                    e,
                    &mut |x| {
                        if matches!(x, Stmt::Break(_) | Stmt::Continue(_)) {
                            hit.set(true);
                        }
                    },
                    &mut |x| {
                        if let ExprKind::Elvis { default, .. } = &x.kind {
                            if matches!(
                                **default,
                                ElvisDefault::Break(_) | ElvisDefault::Continue(_)
                            ) {
                                hit.set(true);
                            }
                        }
                    },
                );
                nodes = nodes.saturating_add(w.nodes);
                cut |= w.truncated;
            }
        });
        self.work = self.work.saturating_add(nodes as u64);
        if hit.get() || cut {
            for a in &self.active {
                if let Some(c) = a.cand.and_then(|c| self.cands.get_mut(c)) {
                    c.ok = false;
                }
            }
        }
    }

    fn inner(&mut self, s: &Stmt, cont: Option<&Cont>, depth: usize) {
        let quiet_cont = cont.filter(|c| c.quiet);
        match s {
            Stmt::If { then, else_, .. } => {
                self.list(then, cont, depth);
                self.list(else_, cont, depth);
            }
            Stmt::While { body, .. }
            | Stmt::DoWhile { body, .. }
            | Stmt::ForEach { body, .. }
            | Stmt::ForIn { body, .. } => {
                let loop_cont = Cont {
                    stmt: Rc::new(Stmt::Continue(None)),
                    quiet: true,
                    is_continue: true,
                };
                self.list(body, Some(&loop_cont), depth);
            }
            Stmt::For { init, body, .. } => {
                self.list(init, None, depth);
                let loop_cont = Cont {
                    stmt: Rc::new(Stmt::Continue(None)),
                    quiet: true,
                    is_continue: true,
                };
                self.list(body, Some(&loop_cont), depth);
            }
            Stmt::Switch { cases, .. } => {
                let n = cases.len();
                for (j, c) in cases.iter().enumerate() {
                    let after = if j + 1 == n { cont } else { None };
                    self.list(&c.body, after, depth);
                }
            }
            Stmt::Try {
                resources,
                body,
                catches,
                finally,
            } => {
                if finally.is_some() || !resources.is_empty() {
                    self.blocked += 1;
                    self.list(body, None, depth);
                    for c in catches {
                        self.list(&c.body, None, depth);
                    }
                    if let Some(f) = finally {
                        self.list(f, None, depth);
                    }
                    self.blocked -= 1;
                } else {
                    self.quiet += 1;
                    self.list(body, quiet_cont, depth);
                    self.quiet -= 1;
                    for c in catches {
                        self.list(&c.body, cont, depth);
                    }
                }
            }
            Stmt::Synchronized { body, .. } => {
                self.quiet += 1;
                self.list(body, quiet_cont, depth);
                self.quiet -= 1;
            }
            Stmt::ComposeKey { body, .. } => {
                self.blocked += 1;
                self.list(body, None, depth);
                self.blocked -= 1;
            }
            Stmt::Nested(body) => self.list(body, cont, depth),
            Stmt::Break(l) => self.jump(*l),
            _ => {}
        }
    }

    fn jump(&mut self, l: Option<LabelId>) {
        let target = match l {
            Some(l) => self.active.iter().rposition(|a| a.labels.contains(&l)),
            None => self
                .active
                .iter()
                .rposition(|a| matches!(a.kind, Kind::Loop | Kind::Switch)),
        };
        let site = target.and_then(|t| self.active.get(t)).and_then(|a| {
            a.cand
                .map(|c| (c, a.quiet_at, a.blocked_at, a.loop_depth_at))
        });
        if let Some((c, q, b, ld)) = site {
            let (quiet, blocked, loop_depth) = (self.quiet, self.blocked, self.loop_depth);
            if let Some(cand) = self.cands.get_mut(c) {
                cand.sites = cand.sites.saturating_add(1);
                if cand.cont.is_continue {
                    // An unlabeled `continue;` targets the enclosing loop only when no inner
                    // loop lies between the jump and the block; it evaluates no expression, so
                    // `try`, `synchronized` and `finally` run identically to `break L;`.
                    if loop_depth != ld {
                        cand.ok = false;
                    }
                } else if blocked > b || (quiet > q && !cand.cont.quiet) {
                    cand.ok = false;
                }
            }
        }
        self.sites.push(site.map(|s| s.0));
    }
}

/// The rewrite of the accepted targets: every `break` site of one replaced by its
/// continuation, in the walk order of [`Scan`].
struct Apply<'a> {
    sites: &'a [Option<usize>],
    accepted: &'a [Option<Rc<Stmt>>],
    next: usize,
    work: u64,
}

impl Apply<'_> {
    /// Returns whether it changed `list`. A changed statement that can no longer complete
    /// normally makes the statements after it unreachable: they go.
    fn list(&mut self, list: &mut Vec<Stmt>, depth: usize) -> bool {
        if depth > WALK_DEPTH {
            return false;
        }
        let mut changed = false;
        let mut cut = None;
        let n = list.len();
        for (i, s) in list.iter_mut().enumerate() {
            if self.stmt(s, depth + 1) {
                changed = true;
                if cut.is_none() && i + 1 < n {
                    self.work = self
                        .work
                        .saturating_add(walk::node_count(std::slice::from_ref(s)) as u64);
                    if !dexrs_ast::can_complete_normally(std::slice::from_ref(s)) {
                        cut = Some(i + 1);
                    }
                }
            }
        }
        if let Some(c) = cut {
            list.truncate(c);
        }
        changed
    }

    fn stmt(&mut self, s: &mut Stmt, depth: usize) -> bool {
        match s {
            Stmt::Break(_) => {
                let at = self.next;
                self.next += 1;
                let new = self
                    .sites
                    .get(at)
                    .copied()
                    .flatten()
                    .and_then(|c| self.accepted.get(c).cloned().flatten());
                if let Some(c) = new {
                    *s = (*c).clone();
                    return true;
                }
                false
            }
            Stmt::Labeled { stmt, .. } => self.stmt(stmt, depth),
            Stmt::If { then, else_, .. } => {
                let a = self.list(then, depth);
                self.list(else_, depth) | a
            }
            Stmt::While { body, .. }
            | Stmt::DoWhile { body, .. }
            | Stmt::ForEach { body, .. }
            | Stmt::ForIn { body, .. }
            | Stmt::Synchronized { body, .. }
            | Stmt::ComposeKey { body, .. }
            | Stmt::Nested(body) => self.list(body, depth),
            Stmt::For { init, body, .. } => {
                let a = self.list(init, depth);
                self.list(body, depth) | a
            }
            Stmt::Switch { cases, .. } => {
                let mut ch = false;
                for c in cases {
                    ch |= self.list(&mut c.body, depth);
                }
                ch
            }
            Stmt::Try {
                body,
                catches,
                finally,
                ..
            } => {
                let mut ch = self.list(body, depth);
                for c in catches {
                    ch |= self.list(&mut c.body, depth);
                }
                if let Some(f) = finally {
                    ch |= self.list(f, depth);
                }
                ch
            }
            _ => false,
        }
    }
}

/// The pass over one body.
fn rewrite_body(cx: &mut Cx<'_>, stmts: &mut Vec<Stmt>) -> bool {
    let ret = cx.ret_type();
    let mut scan = Scan {
        ret,
        locals: &cx.locals,
        active: Vec::new(),
        cands: Vec::new(),
        sites: Vec::new(),
        quiet: 0,
        blocked: 0,
        loop_depth: 0,
        work: 0,
        truncated: false,
    };
    let end = match ret {
        Some(t) if *t == JType::VOID => Some(Cont {
            stmt: Rc::new(Stmt::Return(None)),
            quiet: true,
            is_continue: false,
        }),
        _ => None,
    };
    scan.list(stmts, end.as_ref(), 0);
    if !cx.charge(scan.work.saturating_add(1)) || scan.truncated {
        return false;
    }
    let accepted: Vec<Option<Rc<Stmt>>> = scan
        .cands
        .iter()
        .map(|c| {
            let within = c.cont.is_continue || (1..=MAX_COPIES).contains(&c.sites);
            (c.ok && c.sites >= 1 && within).then(|| Rc::clone(&c.cont.stmt))
        })
        .collect();
    if accepted.iter().all(Option::is_none) {
        return false;
    }
    let mut apply = Apply {
        sites: &scan.sites,
        accepted: &accepted,
        next: 0,
        work: 0,
    };
    let changed = apply.list(stmts, 0);
    cx.charge(apply.work.saturating_add(1));
    changed
}

#[cfg(test)]
mod tests {
    use super::*;
    use dexrs_ast::{Expr, Literal};

    fn run_raw(stmts: &mut Vec<Stmt>, ret: Option<&JType>) -> bool {
        let mut scan = Scan {
            ret,
            locals: &[],
            active: Vec::new(),
            cands: Vec::new(),
            sites: Vec::new(),
            quiet: 0,
            blocked: 0,
            loop_depth: 0,
            work: 0,
            truncated: false,
        };
        let end = match ret {
            Some(t) if *t == JType::VOID => Some(Cont {
                stmt: Rc::new(Stmt::Return(None)),
                quiet: true,
                is_continue: false,
            }),
            _ => None,
        };
        scan.list(stmts, end.as_ref(), 0);
        if scan.truncated {
            return false;
        }
        let accepted: Vec<Option<Rc<Stmt>>> = scan
            .cands
            .iter()
            .map(|c| {
                let within = c.cont.is_continue || (1..=MAX_COPIES).contains(&c.sites);
                (c.ok && c.sites >= 1 && within).then(|| Rc::clone(&c.cont.stmt))
            })
            .collect();
        if accepted.iter().all(Option::is_none) {
            return false;
        }
        let mut apply = Apply {
            sites: &scan.sites,
            accepted: &accepted,
            next: 0,
            work: 0,
        };
        apply.list(stmts, 0)
    }

    #[test]
    fn replaces_break_to_return_and_refuses_across_finally() {
        let lbl = LabelId(0);
        let cond = Expr::lit(Literal::Bool(true), JType::BOOLEAN);
        let ret_false = Stmt::Return(Some(Expr::lit(Literal::Bool(false), JType::BOOLEAN)));

        // Positive: `L: { if (true) { break L; } } return false;` -> `break L;` becomes `return false;`.
        let mut ok = vec![
            Stmt::Labeled {
                label: lbl,
                stmt: Box::new(Stmt::Nested(vec![Stmt::If {
                    cond: cond.clone(),
                    then: vec![Stmt::Break(Some(lbl))],
                    else_: Vec::new(),
                }])),
            },
            ret_false.clone(),
        ];
        assert!(run_raw(&mut ok, Some(&JType::BOOLEAN)));
        assert!(matches!(
            &ok[0],
            Stmt::Labeled { stmt, .. }
                if matches!(
                    &**stmt,
                    Stmt::Nested(b) if matches!(
                        b.as_slice(),
                        [Stmt::If { then, .. }] if then.as_slice() == [ret_false.clone()]
                    )
                )
        ));

        // Negative: `break L;` inside `try { ... } finally { ... }` must stay untouched.
        let mut blocked = vec![
            Stmt::Labeled {
                label: lbl,
                stmt: Box::new(Stmt::Nested(vec![Stmt::Try {
                    resources: Vec::new(),
                    body: vec![Stmt::Break(Some(lbl))],
                    catches: Vec::new(),
                    finally: Some(vec![Stmt::Expr(Expr::lit(Literal::Int(1), JType::INT))]),
                }])),
            },
            ret_false,
        ];
        assert!(!run_raw(&mut blocked, Some(&JType::BOOLEAN)));
    }
}
