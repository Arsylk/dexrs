//! The nested conditions pass (`docs/DECOMPILE.md` §8.1): `if (A) { if (B) { X } }` with no
//! `else` on either becomes `if (A && B) { X }`.
//!
//! `&&` evaluates `B` only when `A` is true and runs `X` under `A && B`, matching the nesting
//! exactly (evaluation order, short-circuiting, exceptions and Kotlin smart casts). Merged
//! conditions are capped at [`MAX_OPERANDS`] leaves so large nested guards stay readable.
//!
//! # Termination
//!
//! Each rewrite strictly reduces the number of `Stmt::If` nodes.

use dexrs_ast::{Expr, ExprKind, JBinOp, JType, Stmt, UnitAst};
use dexrs_ir::Fuel;

use crate::driver::Pass;
use crate::expr::cx::rewrite_code;
use crate::facts::UnitFacts;
use crate::tidy::util::{ListKind, rewrite_lists};
use crate::walk::WALK_DEPTH;

/// Maximum number of `&&`/`||` operand leaves in a merged condition.
const MAX_OPERANDS: usize = 8;

/// `if (A) { if (B) { X } }` as `if (A && B) { X }`.
pub(crate) struct NestedConditions;

impl Pass for NestedConditions {
    fn name(&self) -> &'static str {
        "nested conditions"
    }

    fn run(&self, unit: &mut UnitAst, facts: &UnitFacts<'_>, fuel: &mut Fuel) -> bool {
        rewrite_code(
            unit,
            facts,
            fuel,
            |m| {
                crate::tidy::util::any_stmt(
                    &m.body.stmts,
                    |s| matches!(s, Stmt::If { then, else_, .. } if else_.is_empty() && matches!(then.as_slice(), [Stmt::If { else_: ie, .. }] if ie.is_empty())),
                )
            },
            |m| {
                crate::tidy::util::any_stmt(
                    &m.body.stmts,
                    |s| matches!(s, Stmt::If { then, else_, .. } if else_.is_empty() && matches!(then.as_slice(), [Stmt::If { else_: ie, .. }] if ie.is_empty())),
                )
            },
            |_, stmts| rewrite_lists(stmts, ListKind::Body, &mut |list, _| merge_list(list)).0,
        )
    }
}

/// Counts `&&`/`||` operand leaves in `e` (capped above [`MAX_OPERANDS`]).
fn cond_operands(e: &Expr, depth: usize) -> usize {
    if depth > WALK_DEPTH {
        return MAX_OPERANDS + 1;
    }
    match &e.kind {
        ExprKind::Binary {
            op: JBinOp::CondAnd | JBinOp::CondOr,
            l,
            r,
        } => cond_operands(l, depth + 1).saturating_add(cond_operands(r, depth + 1)),
        _ => 1,
    }
}

/// Builds a left-associated `a && b` so `A && (B && C)` prints as `A && B && C` without
/// redundant parentheses.
fn combine_and(a: Expr, b: Expr, depth: usize) -> Expr {
    if depth <= WALK_DEPTH {
        if let ExprKind::Binary {
            op: JBinOp::CondAnd,
            l,
            r,
        } = b.kind
        {
            let left = combine_and(a, *l, depth + 1);
            return combine_and(left, *r, depth + 1);
        }
    }
    Expr::synth(
        ExprKind::Binary {
            op: JBinOp::CondAnd,
            l: Box::new(a),
            r: Box::new(b),
        },
        JType::BOOLEAN,
    )
}

/// Merges nested `if (A) { if (B) { X } }` in `list`.
pub(crate) fn merge_list(list: &mut [Stmt]) -> bool {
    let mut changed = false;
    for s in list.iter_mut() {
        let mergeable = matches!(
            s,
            Stmt::If { cond, then, else_ }
                if else_.is_empty()
                    && matches!(
                        then.as_slice(),
                        [Stmt::If { cond: inner_c, else_: inner_e, .. }]
                            if inner_e.is_empty()
                                && cond_operands(cond, 0).saturating_add(cond_operands(inner_c, 0))
                                    <= MAX_OPERANDS
                    )
        );
        if !mergeable {
            continue;
        }
        let Stmt::If { cond, then, .. } = s else {
            continue;
        };
        let Some(Stmt::If {
            cond: inner_c,
            then: inner_t,
            ..
        }) = then.pop()
        else {
            continue;
        };
        let outer_c = std::mem::replace(cond, crate::walk::null_of(JType::BOOLEAN));
        *cond = combine_and(outer_c, inner_c, 0);
        *then = inner_t;
        changed = true;
    }
    changed
}

#[cfg(test)]
mod tests {
    use super::*;
    use dexrs_ast::{Literal, LocalId};

    fn var(i: u32) -> Expr {
        Expr::local(LocalId(i), JType::BOOLEAN)
    }

    fn body_stmt(i: i32) -> Stmt {
        Stmt::Expr(Expr::lit(Literal::Int(i), JType::INT))
    }

    #[test]
    fn merges_nested_ifs_without_else_and_leaves_others() {
        // Positive: `if (a) { if (b) { 1; } }` -> `if (a && b) { 1; }`.
        let mut list = vec![Stmt::If {
            cond: var(0),
            then: vec![Stmt::If {
                cond: var(1),
                then: vec![body_stmt(1)],
                else_: Vec::new(),
            }],
            else_: Vec::new(),
        }];
        assert!(merge_list(&mut list));
        assert!(matches!(
            list.as_slice(),
            [Stmt::If {
                cond: Expr {
                    kind: ExprKind::Binary {
                        op: JBinOp::CondAnd,
                        ..
                    },
                    ..
                },
                then,
                else_,
            }] if then.len() == 1 && else_.is_empty()
        ));

        // Negative: inner `if` has an `else` -> unchanged.
        let mut with_else = vec![Stmt::If {
            cond: var(0),
            then: vec![Stmt::If {
                cond: var(1),
                then: vec![body_stmt(1)],
                else_: vec![body_stmt(2)],
            }],
            else_: Vec::new(),
        }];
        assert!(!merge_list(&mut with_else));
    }
}
