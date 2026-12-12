//! The guard clauses pass (`docs/DECOMPILE.md` §8.1): an `if` whose one arm cannot
//! complete normally loses its `else`.
//!
//! - `if (c) { A } else { B }` where `B` cannot complete normally (it ends in `return`,
//!   `throw`, `break` or `continue`, by JLS §14.22) and `A` can and is longer (more
//!   statements and expressions) becomes `if (!c) { B } A`.
//! - `if (c) { ..; return x; } else { B }`, the then-arm unable to complete normally,
//!   becomes `if (c) { ..; return x; } B` (else-after-return).
//!
//! The arm that cannot complete normally is then the only way past the `if` that does not
//! run the moved statements, so they run under the same condition as before. The moved
//! statements' top-level declarations take the rest of the list as their scope:
//! [`DeclaredAfter::may_widen`] checks that nothing declared there is declared again or
//! shares a program-given name, from counts of the rest of the list kept up to date as the
//! pass rebuilds the list front to back ([`Upcoming`]): a list of many guards costs each of
//! its statements a bounded number of walks and moves. Nothing moves out of a `switch` case
//! group (whose declarations' scope runs on into the next groups). Each rewrite removes an
//! `else`.
//!
//! [`DeclaredAfter::may_widen`]: crate::tidy::util::DeclaredAfter::may_widen
//! [`Upcoming`]: crate::tidy::util::Upcoming

use dexrs_ast::{Stmt, UnitAst, can_complete_normally};
use dexrs_ir::Fuel;

use crate::driver::Pass;
use crate::expr::cx::{Cx, rewrite_code};
use crate::facts::UnitFacts;
use crate::tidy::labels::copyable;
use crate::tidy::util::{ListAt, ListKind, Upcoming, negate_cond, rewrite_lists};
use crate::walk;

/// `if (c) { A } else { B }` with an arm that cannot complete normally, without its `else`.
pub(crate) struct GuardClauses;

impl Pass for GuardClauses {
    fn name(&self) -> &'static str {
        "guard clauses"
    }

    fn run(&self, unit: &mut UnitAst, facts: &UnitFacts<'_>, fuel: &mut Fuel) -> bool {
        rewrite_code(
            unit,
            facts,
            fuel,
            |m| crate::tidy::util::any_stmt(&m.body.stmts, |s| matches!(s, Stmt::If { .. })),
            |m| crate::tidy::util::any_stmt(&m.body.stmts, |s| matches!(s, Stmt::If { .. })),
            |cx, stmts| {
                rewrite_lists(stmts, ListKind::Body, &mut |list, at| {
                    guard_list(cx, list, at)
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

/// The two forms, applied to every `if` of one list. The list is rebuilt front to back:
/// statements are taken off a stack of those to come, and the statements a rewrite moves out
/// of an arm go back onto it, to be looked at next (a moved `if` may be a guard itself).
fn guard_list(cx: &Cx<'_>, list: &mut Vec<Stmt>, at: ListAt) -> bool {
    if matches!(at.kind, ListKind::Case | ListKind::ForInit) || cx.out_of_fuel() {
        return false;
    }
    let mut changed = false;
    let mut upcoming = Upcoming::new(&cx.locals, cx.symbols());
    // The statements to come, the next one last.
    let mut stack = std::mem::take(list);
    stack.reverse();
    let mut out = Vec::with_capacity(stack.len());
    while let Some(s) = stack.pop() {
        upcoming.taken(&s, |n| cx.charge(n));
        let Stmt::If { then, else_, .. } = &s else {
            out.push(s);
            continue;
        };
        if else_.is_empty() {
            // Implicit-else inverted guard (`docs/DECOMPILE.md` §8.1): `if (c) { A } S` at the
            // end of a list where `A` cannot complete normally, `S` is 1–2 short statements
            // that cannot complete normally, and `A` is longer than `S` -> `if (¬c) { S } A`.
            if !stack.is_empty() && stack.len() <= 2 && then.len() >= 2 {
                let tail: Vec<Stmt> = stack.iter().rev().cloned().collect();
                let (then_size, tail_size) = (walk::node_count(then), walk::node_count(&tail));
                if !cx.charge(then_size.saturating_add(tail_size) as u64 + 1) {
                    out.push(s);
                    break;
                }
                if then_size > tail_size
                    && tail_size <= 32
                    && !can_complete_normally(then)
                    && !can_complete_normally(&tail)
                    && copyable(&tail)
                {
                    let Stmt::If { cond, then, .. } = s else {
                        out.push(s);
                        break;
                    };
                    stack.clear();
                    upcoming = Upcoming::new(&cx.locals, cx.symbols());
                    out.push(Stmt::If {
                        cond: negate_cond(cond),
                        then: tail,
                        else_: Vec::new(),
                    });
                    upcoming.pushed(&then, |n| cx.charge(n));
                    stack.extend(then.into_iter().rev());
                    changed = true;
                    continue;
                }
            }
            out.push(s);
            continue;
        }
        let (then_size, else_size) = (walk::node_count(then), walk::node_count(else_));
        if !cx.charge(then_size.saturating_add(else_size) as u64 + 1) {
            out.push(s);
            break;
        }
        let then_ends = !can_complete_normally(then);
        let else_ends = !can_complete_normally(else_);
        let form = if then_ends {
            // Else-after-return: the else arm's statements follow the `if`.
            upcoming
                .may_widen(else_, &stack, |n| cx.charge(n))
                .then_some(false)
        } else if else_ends && then_size > else_size {
            upcoming
                .may_widen(then, &stack, |n| cx.charge(n))
                .then_some(true)
        } else {
            None
        };
        let Some(invert) = form else {
            out.push(s);
            continue;
        };
        let (cond, then, else_) = match s {
            Stmt::If { cond, then, else_ } => (cond, then, else_),
            other => {
                out.push(other);
                break;
            }
        };
        let (guard, moved) = if invert {
            (
                Stmt::If {
                    cond: negate_cond(cond),
                    then: else_,
                    else_: Vec::new(),
                },
                then,
            )
        } else {
            (
                Stmt::If {
                    cond,
                    then,
                    else_: Vec::new(),
                },
                else_,
            )
        };
        out.push(guard);
        // The moved statements follow the guard, and are looked at next.
        upcoming.pushed(&moved, |n| cx.charge(n));
        stack.extend(moved.into_iter().rev());
        changed = true;
    }
    out.extend(stack.into_iter().rev());
    *list = out;
    changed
}

#[cfg(test)]
mod tests {
    use dexrs_ast::{Expr, ExprKind, JType, JUnOp, Literal, LocalId};

    fn b(i: u32) -> Expr {
        Expr::local(LocalId(i), JType::BOOLEAN)
    }

    fn call(i: i32) -> Stmt {
        Stmt::Expr(Expr::lit(Literal::Int(i), JType::INT))
    }

    use super::*;

    #[test]
    fn negation_of_the_guard_condition() {
        let c = negate_cond(b(0));
        assert!(matches!(c.kind, ExprKind::Unary { op: JUnOp::Not, .. }));
        assert!(!can_complete_normally(&[call(1), Stmt::Return(None)]));
    }
}
