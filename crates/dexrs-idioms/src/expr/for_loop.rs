//! The for loops pass: an initialiser, a condition at the head and an update at the end of
//! the body make a `for` loop (`docs/DECOMPILE.md` §8).
//!
//! `init; while (c) { body; update; }` is `for (init; c; update) { body }` when the update
//! is the last statement on every path to the back edge: it ends the body and no
//! `continue` of the loop skips it (a `continue` would run the update in the `for`). The
//! updates are the trailing expression statements of the body that assign a variable the
//! condition reads and name no variable the body declares; the initialiser is the run of
//! statements right before the loop that declare or assign those variables. The printer
//! declares a `for` variable before the loop when it is read after it.

use dexrs_ast::{Expr, ExprKind, LabelId, LocalId, Stmt, UnitAst};
use dexrs_ir::Fuel;

use crate::driver::Pass;
use crate::expr::cx::rewrite_methods;
use crate::expr::util::{mentions, mentions_in};
use crate::facts::UnitFacts;
use crate::walk;

/// `init; while (c) { ..; update; }` to `for (init; c; update) { .. }`.
pub(crate) struct ForLoops;

/// The local an update statement assigns: an increment or decrement of a local, or an
/// assignment (plain or compound) to one.
fn updated_local(s: &Stmt) -> Option<LocalId> {
    let Stmt::Expr(e) = s else {
        return None;
    };
    match &e.kind {
        ExprKind::Unary { op, e: x } if op.is_increment() => walk::as_local(x),
        ExprKind::Assign { target, .. } => walk::as_local(target),
        _ => None,
    }
}

/// The local an initialiser statement declares or assigns.
fn initialised_local(s: &Stmt) -> Option<LocalId> {
    match s {
        Stmt::Declare {
            local,
            init: Some(_),
        } => Some(*local),
        Stmt::Expr(Expr {
            kind: ExprKind::Assign {
                target, op: None, ..
            },
            ..
        }) => walk::as_local(target),
        _ => None,
    }
}

/// The locals `stmts` declares anywhere (declarations, `for` and for-each variables, catch
/// parameters, resources, lambda parameters); `None` when the walk was cut short.
pub(crate) fn declared_locals(stmts: &[Stmt]) -> Option<Vec<LocalId>> {
    let out = std::cell::RefCell::new(Vec::new());
    let w = walk::for_each_node(
        stmts,
        &mut |s| match s {
            Stmt::Declare { local, .. } => out.borrow_mut().push(*local),
            Stmt::ForEach { var, .. } => out.borrow_mut().push(*var),
            Stmt::Try {
                resources, catches, ..
            } => {
                let mut o = out.borrow_mut();
                o.extend(resources.iter().map(|r| r.local));
                o.extend(catches.iter().map(|c| c.param));
            }
            _ => {}
        },
        &mut |e| {
            if let ExprKind::Lambda { params, .. } = &e.kind {
                out.borrow_mut().extend(params.iter().copied());
            }
        },
    );
    (!w.truncated).then(|| out.into_inner())
}

/// Whether `stmts` holds a `continue` of the loop labeled `label` (or unlabeled, outside
/// any loop nested in `stmts`); a walk cut short answers yes.
pub(crate) fn continues_loop(stmts: &[Stmt], label: Option<LabelId>) -> bool {
    continues_at(stmts, label, false, 0)
}

fn continues_at(stmts: &[Stmt], label: Option<LabelId>, nested: bool, depth: usize) -> bool {
    if depth > walk::WALK_DEPTH {
        return true;
    }
    for s in stmts {
        match s {
            Stmt::Continue(None) if !nested => return true,
            Stmt::Continue(Some(l)) if Some(*l) == label => return true,
            _ => {}
        }
        let inner = nested
            || matches!(
                s,
                Stmt::While { .. } | Stmt::DoWhile { .. } | Stmt::For { .. } | Stmt::ForEach { .. }
            );
        // Only nested statement lists are searched: a lambda's block body is an expression
        // part, and its continues target its own loops.
        let mut hit = false;
        walk::stmt_parts(s, &mut |p| {
            if let walk::Part::Stmts(list) = p {
                hit |= continues_at(list, label, inner, depth + 1);
            }
        });
        if hit {
            return true;
        }
    }
    false
}

/// Tries to turn `stmts[k]`, a `while` loop, into a `for` loop; returns the new index of
/// the loop when it did.
fn convert(stmts: &mut Vec<Stmt>, k: usize) -> Option<usize> {
    let Some(Stmt::While { cond, body, label }) = stmts.get(k) else {
        return None;
    };
    if matches!(cond.kind, ExprKind::Lit(_)) {
        return None;
    }
    // The trailing updates: assignments of variables the condition reads.
    let mut n_updates = 0;
    let mut updated: Vec<LocalId> = Vec::new();
    for s in body.iter().rev() {
        match updated_local(s) {
            Some(l) if mentions(cond, l) && !updated.contains(&l) => {
                updated.push(l);
                n_updates += 1;
            }
            _ => break,
        }
    }
    if n_updates == 0 {
        return None;
    }
    let split = body.len() - n_updates;
    let (rest, updates) = body.split_at(split);
    if continues_loop(rest, *label) {
        return None;
    }
    // The updates may not name a variable the body declares.
    let declared = declared_locals(body)?;
    if declared
        .iter()
        .any(|d| mentions_in(updates, *d) || mentions(cond, *d))
    {
        return None;
    }
    // The initialiser: the run of statements right before the loop that declare or assign
    // the updated variables, each once.
    let mut n_init = 0;
    let mut inited: Vec<LocalId> = Vec::new();
    for s in stmts.get(..k).unwrap_or_default().iter().rev() {
        match initialised_local(s) {
            Some(l) if updated.contains(&l) && !inited.contains(&l) => {
                // A later initialiser may not read a variable an earlier one of the run
                // assigns after it (they keep their order, so this only guards the scan).
                inited.push(l);
                n_init += 1;
            }
            _ => break,
        }
    }
    if n_init == 0 {
        return None;
    }
    let start = k - n_init;
    let init: Vec<Stmt> = stmts.drain(start..k).collect();
    let Some(Stmt::While {
        cond,
        mut body,
        label,
    }) = stmts
        .get_mut(start)
        .map(|s| std::mem::replace(s, Stmt::Break(None)))
    else {
        return None;
    };
    let update: Vec<Expr> = body
        .drain(split..)
        .filter_map(|s| match s {
            Stmt::Expr(e) => Some(e),
            _ => None,
        })
        .collect();
    if let Some(slot) = stmts.get_mut(start) {
        *slot = Stmt::For {
            init,
            cond: Some(cond),
            update,
            body,
            label,
        };
    }
    Some(start)
}

impl Pass for ForLoops {
    fn name(&self) -> &'static str {
        "for loops"
    }

    fn run(&self, unit: &mut UnitAst, facts: &UnitFacts<'_>, fuel: &mut Fuel) -> bool {
        rewrite_methods(
            unit,
            facts,
            fuel,
            |m| walk::any_stmt(&m.body.stmts, |s| matches!(s, Stmt::While { .. })),
            |_, stmts| {
                walk::rewrite_stmt_lists(stmts, |list| {
                    let mut changed = false;
                    let mut k = 0;
                    while k < list.len() {
                        // The loop moves to where its initialiser started.
                        k = match convert(list, k) {
                            Some(at) => {
                                changed = true;
                                at + 1
                            }
                            None => k + 1,
                        };
                    }
                    changed
                })
                .changed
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
