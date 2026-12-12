//! The `if`/`else` form of the negations pass (`docs/DECOMPILE.md` §8.1): `if (!c) { A }
//! else { B }` becomes `if (c) { B } else { A }`.
//!
//! The condition is evaluated once either way and selects the same arm, so the rewrite is
//! always exact; it removes a negation. `if (c) { } else { B }`, an empty arm the labeled
//! blocks pass leaves where a `break` was, becomes `if (!c) { B }` the same way (it removes
//! an `else`). It is left alone when `B` is a single `if` (an
//! `else if` chain, which the swap would nest one level deeper), and when `B` is empty
//! (nothing to swap). The comparisons inside conditions are the expression form's
//! (`tidy::expr`).

use dexrs_ast::{ExprKind, JUnOp, Stmt, UnitAst};
use dexrs_ir::Fuel;

use crate::driver::Pass;
use crate::expr::cx::rewrite_code;
use crate::facts::UnitFacts;
use crate::tidy::util::{ListKind, negate_cond, rewrite_lists};

/// `if (!c) { A } else { B }` as `if (c) { B } else { A }`.
pub(crate) struct NegatedIfElse;

impl Pass for NegatedIfElse {
    fn name(&self) -> &'static str {
        "negations (if-else)"
    }

    fn run(&self, unit: &mut UnitAst, facts: &UnitFacts<'_>, fuel: &mut Fuel) -> bool {
        rewrite_code(
            unit,
            facts,
            fuel,
            |m| {
                crate::tidy::util::any_stmt(
                    &m.body.stmts,
                    |s| matches!(s, Stmt::If { else_, .. } if !else_.is_empty()),
                )
            },
            |m| {
                crate::tidy::util::any_stmt(
                    &m.body.stmts,
                    |s| matches!(s, Stmt::If { else_, .. } if !else_.is_empty()),
                )
            },
            |_, stmts| rewrite_lists(stmts, ListKind::Body, &mut |list, _| invert_list(list)).0,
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

/// Whether `s` is an `if` the pass swaps:
/// - `if (c) { } else { B }` (empty `then` -> `if (!c) { B }`),
/// - `if (!c) { A } else { B }` when `B` is not a single `if` (removes a negation), or
/// - `if (c) { if (d) { X } [else { Y }] } else { Z }` when `Z` is not a single `if`
///   (forms an `else if` chain, `if (¬c) { Z } else if (d) { X } [else { Y }]`).
fn swappable(s: &Stmt) -> bool {
    let Stmt::If { cond, then, else_ } = s else {
        return false;
    };
    if else_.is_empty() {
        return false;
    }
    if then.is_empty() {
        return true;
    }
    if matches!(else_.as_slice(), [Stmt::If { .. }]) {
        return false;
    }
    matches!(cond.kind, ExprKind::Unary { op: JUnOp::Not, .. })
        || matches!(then.as_slice(), [Stmt::If { .. }])
}

/// The swaps of one list.
pub(crate) fn invert_list(list: &mut [Stmt]) -> bool {
    let mut changed = false;
    for s in list.iter_mut() {
        if !swappable(s) {
            continue;
        }
        let Stmt::If { cond, then, else_ } = s else {
            continue;
        };
        let c = std::mem::replace(cond, crate::walk::null_of(dexrs_ast::JType::BOOLEAN));
        *cond = negate_cond(c);
        std::mem::swap(then, else_);
        changed = true;
    }
    changed
}

#[cfg(test)]
mod tests {
    use super::*;
    use dexrs_ast::{Expr, JType, Literal, LocalId};

    fn call(i: i32) -> Stmt {
        Stmt::Expr(Expr::lit(Literal::Int(i), JType::INT))
    }

    #[test]
    fn swaps_a_negated_condition() {
        let x = Expr::local(LocalId(0), JType::BOOLEAN);
        let mut list = vec![Stmt::If {
            cond: crate::tidy::util::negate(x.clone()),
            then: vec![call(1)],
            else_: vec![call(2)],
        }];
        assert!(invert_list(&mut list));
        assert_eq!(
            list,
            vec![Stmt::If {
                cond: x.clone(),
                then: vec![call(2)],
                else_: vec![call(1)],
            }]
        );
        // An else-if chain stays.
        let mut chain = vec![Stmt::If {
            cond: crate::tidy::util::negate(x.clone()),
            then: vec![call(1)],
            else_: vec![Stmt::If {
                cond: x.clone(),
                then: vec![call(2)],
                else_: vec![],
            }],
        }];
        assert!(!invert_list(&mut chain));

        // Positive (else-if formation): `if (x) { if (y) { 1; } } else { 2; }` ->
        // `if (!x) { 2; } else if (y) { 1; }`, and does not swap back.
        let y = Expr::local(LocalId(1), JType::BOOLEAN);
        let mut nested = vec![Stmt::If {
            cond: x,
            then: vec![Stmt::If {
                cond: y,
                then: vec![call(1)],
                else_: vec![],
            }],
            else_: vec![call(2)],
        }];
        assert!(invert_list(&mut nested));
        assert!(matches!(
            nested.as_slice(),
            [Stmt::If { then, else_, .. }]
                if then.as_slice() == [call(2)] && matches!(else_.as_slice(), [Stmt::If { .. }])
        ));
        assert!(!invert_list(&mut nested));
    }
}
