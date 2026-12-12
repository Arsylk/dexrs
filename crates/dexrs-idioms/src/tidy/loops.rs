//! The loop conditions pass (`docs/DECOMPILE.md` §8.1): `while (true)` loops whose first
//! or last statement is the exit test.
//!
//! - `while (true) { if (c) { X break; } S }` becomes `while (!c) { S } X`;
//! - `while (true) { S; if (c) { X break; } }` becomes `do { S } while (!c); X`.
//!
//! The `if` has no `else`, and its `break` targets this loop (unlabeled, or naming one of
//! the loop's labels). `X` is usually empty; it is the structurer's exit copies
//! (`docs/STRUCTURE.md` §2 step 6), which move after the loop unchanged when they hold no
//! jump that targets the loop (outside it, the jump would leave something else) and their
//! top-level declarations may take the rest of the list as their scope. The arm may also
//! end with another jump out of the loop instead of its `break` (`return`, `throw`, a
//! labeled `break` or `continue` of an enclosing statement, as in `while (true) { if
//! (!it.hasNext()) { continue outer; } .. }`): the whole arm then moves after the loop.
//! Whenever code moves after the loop, no other `break` may leave the loop (it would reach
//! that code after the rewrite and skip it before). For the `do` form,
//! no `continue` targets the loop (a `continue` tests the condition in a `do`, not in a
//! `while (true)`) and `c` reads no local the body declares (out of scope in the `do`'s
//! condition). A `continue` in the `while` form re-tests the condition first, as the loop's
//! first statement did. Each rewrite removes a `while (true)`.
//!
//! The pass rebuilds each list front to back, the scope check counting the declarations of
//! the statements still to come as it goes ([`Upcoming`]), so a list of many loops costs
//! each of its statements a bounded number of walks and moves.
//!
//! [`Upcoming`]: crate::tidy::util::Upcoming

use dexrs_ast::{Expr, LabelId, Stmt, UnitAst};
use dexrs_ir::Fuel;

use crate::driver::Pass;
use crate::expr::cx::{Cx, rewrite_code};
use crate::facts::UnitFacts;
use crate::tidy::util::{
    ListAt, ListKind, LoopTarget, Upcoming, declared_deep, is_true, jumps_out, negate,
    rewrite_lists,
};
use crate::walk;

/// `while (true)` with a leading or trailing exit test, as `while (!c)` or `do .. while (!c)`.
pub(crate) struct LoopConditions;

impl Pass for LoopConditions {
    fn name(&self) -> &'static str {
        "loop conditions"
    }

    fn run(&self, unit: &mut UnitAst, facts: &UnitFacts<'_>, fuel: &mut Fuel) -> bool {
        rewrite_code(
            unit,
            facts,
            fuel,
            |m| {
                crate::tidy::util::any_stmt(
                    &m.body.stmts,
                    |s| matches!(s, Stmt::While { cond, .. } if crate::tidy::util::is_true(cond)),
                )
            },
            |m| {
                crate::tidy::util::any_stmt(
                    &m.body.stmts,
                    |s| matches!(s, Stmt::While { cond, .. } if crate::tidy::util::is_true(cond)),
                )
            },
            |cx, stmts| {
                rewrite_lists(stmts, ListKind::Body, &mut |list, at| {
                    loop_list(cx, list, at)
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

/// The exit test of a loop with labels `labels`: `if (c) { X break; }` (`break` leaving
/// this loop), or `if (c) { X J }` with `J` another jump out of it (`return`, `throw`, a
/// labeled `break` or `continue` of an enclosing statement). Returns `c`, the statements
/// that move after the loop (`X`, or `X J`), and whether the arm ends with this loop's
/// `break` (which is dropped).
fn exit_test<'a>(s: &'a Stmt, labels: &[LabelId]) -> Option<(&'a Expr, &'a [Stmt], bool)> {
    let Stmt::If { cond, then, else_ } = s else {
        return None;
    };
    if !else_.is_empty() {
        return None;
    }
    let (last, x) = then.split_last()?;
    match last {
        Stmt::Break(None) => Some((cond, x, true)),
        Stmt::Break(Some(l)) if labels.contains(l) => Some((cond, x, true)),
        Stmt::Return(_) | Stmt::Throw(_) => Some((cond, then, false)),
        Stmt::Break(Some(l)) | Stmt::Continue(Some(l)) if !labels.contains(l) => {
            Some((cond, then, false))
        }
        _ => None,
    }
}

/// Whether `stmts`, directly in the loop `target`, hold a `break` that leaves it (a walk
/// cut short answers yes).
fn breaks_out(stmts: &[Stmt], target: LoopTarget<'_>) -> bool {
    crate::tidy::util::breaks_only(stmts, target)
}

/// The loop at `list[k]` (bare or under labels), and its labels.
fn the_loop(s: &Stmt) -> Option<(&Stmt, Vec<LabelId>)> {
    let mut labels = Vec::new();
    let mut cur = s;
    for _ in 0..8 {
        match cur {
            Stmt::Labeled { label, stmt } => {
                labels.push(*label);
                cur = stmt;
            }
            Stmt::While { label, .. } => {
                labels.extend(*label);
                return Some((cur, labels));
            }
            _ => return None,
        }
    }
    None
}

/// The `while` inside `s` (under its labels), mutably.
fn loop_mut(s: &mut Stmt) -> Option<&mut Stmt> {
    let mut cur = s;
    for _ in 0..8 {
        match cur {
            Stmt::Labeled { stmt, .. } => cur = stmt,
            Stmt::While { .. } => return Some(cur),
            _ => return None,
        }
    }
    None
}

/// Which form applies to the loop `s` (bare or under labels), with the statements of
/// `stack` following it (in any order: [`Upcoming`] counts them): whether the test leads
/// (else it trails), and whether its arm ends with the loop's own `break`.
fn form(
    cx: &Cx<'_>,
    s: &Stmt,
    stack: &[Stmt],
    upcoming: &mut Upcoming<'_>,
) -> Option<(bool, bool)> {
    let (lp, labels) = the_loop(s)?;
    let Stmt::While { cond, body, .. } = lp else {
        return None;
    };
    if !is_true(cond) {
        return None;
    }
    let target = LoopTarget {
        labels: &labels,
        is_loop: true,
    };
    let mut movable =
        |x: &[Stmt]| !jumps_out(x, target, false) && upcoming.may_widen(x, stack, |n| cx.charge(n));
    // With code to move after the loop, no other `break` may leave the loop: it would run
    // that code after the rewrite and skip it before.
    let breaks_elsewhere = |rest: &[Stmt]| breaks_out(rest, target);
    if let Some((_, x, own)) = body.first().and_then(|s| exit_test(s, &labels)) {
        let rest = body.get(1..).unwrap_or(&[]);
        if movable(x) && (x.is_empty() || !breaks_elsewhere(rest)) {
            return Some((true, own));
        }
    }
    let (last, rest) = body.split_last()?;
    let (c, x, own) = exit_test(last, &labels)?;
    if !movable(x) || jumps_out(rest, target, true) || (!x.is_empty() && breaks_elsewhere(rest)) {
        return None;
    }
    // The `do` condition and the statements after the loop are outside the body's scope.
    let declared = declared_deep(rest)?;
    let reads = |stmts: &[Stmt]| {
        walk::any_expr(stmts, |e| {
            walk::as_local(e).is_some_and(|l| declared.contains(&l))
        })
    };
    (!reads(std::slice::from_ref(&Stmt::Expr(c.clone()))) && !reads(x)).then_some((false, own))
}

/// The loops of one list. The list is rebuilt front to back: statements are taken off a
/// stack of those to come, and the statements a rewrite moves after a loop go back onto it,
/// to be looked at next.
fn loop_list(cx: &Cx<'_>, list: &mut Vec<Stmt>, at: ListAt) -> bool {
    if matches!(at.kind, ListKind::Case | ListKind::ForInit) || cx.out_of_fuel() {
        return false;
    }
    let mut changed = false;
    let mut upcoming = Upcoming::new(&cx.locals, cx.symbols());
    // The statements to come, the next one last.
    let mut stack = std::mem::take(list);
    stack.reverse();
    let mut out = Vec::with_capacity(stack.len());
    while let Some(mut s) = stack.pop() {
        upcoming.taken(&s, |n| cx.charge(n));
        let Some((leading, own)) = form(cx, &s, &stack, &mut upcoming) else {
            out.push(s);
            continue;
        };
        let size = walk::node_count(std::slice::from_ref(&s));
        if !cx.charge(size as u64 + 1) {
            out.push(s);
            break;
        }
        let moved = rewrite_loop(&mut s, leading, own);
        out.push(s);
        if let Some(moved) = moved {
            // The arm's statements follow the loop, and are looked at next.
            upcoming.pushed(&moved, |n| cx.charge(n));
            stack.extend(moved.into_iter().rev());
            changed = true;
        }
    }
    out.extend(stack.into_iter().rev());
    *list = out;
    changed
}

/// Rewrites the `while (true)` in `s` (under its labels) to the form [`form`] chose: the
/// exit test leading or trailing, its arm ending with the loop's own `break` or not. Returns
/// the statements that move after the loop; `None`, with `s` unchanged, when the test is not
/// where the form says.
fn rewrite_loop(s: &mut Stmt, leading: bool, own: bool) -> Option<Vec<Stmt>> {
    let lp = loop_mut(s)?;
    let Stmt::While {
        cond: _,
        body,
        label,
    } = lp
    else {
        return None;
    };
    let at = if leading {
        0
    } else {
        body.len().checked_sub(1)?
    };
    if !matches!(body.get(at), Some(Stmt::If { .. })) {
        return None;
    }
    let (c, mut then) = match body.remove(at) {
        Stmt::If { cond, then, .. } => (cond, then),
        other => {
            body.insert(at, other);
            return None;
        }
    };
    // Drop the loop's own break; the rest of the arm runs after the loop.
    if own {
        then.pop();
    }
    let label = *label;
    let body = std::mem::take(body);
    let cond = negate(c);
    let new = if leading {
        Stmt::While { cond, body, label }
    } else {
        Stmt::DoWhile { body, cond, label }
    };
    *lp = new;
    Some(then)
}
