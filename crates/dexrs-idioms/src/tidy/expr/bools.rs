//! The boolean values pass, expression forms (`docs/DECOMPILE.md` §8.1): `c ? true : false`
//! is `c`, `c ? false : true` is `!c`, `x == true` and `x != false` are `x`, `x == false`
//! and `x != true` are `!x` (the literal on either side), and `!!x` is `x`.
//!
//! Exact when `c` and `x` have the primitive type `boolean`: a `Boolean` operand unboxes,
//! which may throw, and `!!b` of a `Boolean` is a `boolean` where `b` is an object, so both
//! are left alone. Each rewrite removes nodes (a conditional and two literals, a comparison
//! and a literal, or two negations), so the pass terminates.

use dexrs_ast::{Expr, ExprKind, JBinOp, JType, JUnOp, Literal, Stmt, UnitAst};
use dexrs_ir::Fuel;

use crate::driver::Pass;
use crate::expr::cx::{Cx, rewrite_code, rewrite_inits};
use crate::facts::UnitFacts;
use crate::walk;

/// `c ? true : false` to `c`, `x == true` to `x`, `!!x` to `x` and the like.
pub(crate) struct BooleanValues;

/// The value of a `boolean` literal.
pub(super) const fn bool_lit(e: &Expr) -> Option<bool> {
    match e.kind {
        ExprKind::Lit(Literal::Bool(b)) => Some(b),
        _ => None,
    }
}

/// Whether `e` surely has the primitive type `boolean` (JLS typing of the printed form).
pub(super) fn is_boolean(cx: &Cx<'_>, e: &Expr) -> bool {
    if bool_lit(e).is_some() {
        return true;
    }
    let t = cx.typed(e);
    t.sure && t.ty == JType::BOOLEAN
}

/// `!e`, without a double negation: the operand of `e` when `e` is itself `!x`.
pub(super) fn negate(e: Expr) -> Expr {
    match e.kind {
        ExprKind::Unary {
            op: JUnOp::Not,
            e: inner,
        } => *inner,
        kind => {
            let operand = Expr::new(kind, e.ty, e.prov);
            Expr::new(
                ExprKind::Unary {
                    op: JUnOp::Not,
                    e: Box::new(operand),
                },
                JType::BOOLEAN,
                e.prov,
            )
        }
    }
}

/// The rewrite of `e` itself (its operands were rewritten already).
fn rewrite(cx: &Cx<'_>, e: &mut Expr) -> bool {
    let new = match &e.kind {
        ExprKind::Cond { c, t, e: f } => match (bool_lit(t), bool_lit(f)) {
            (Some(true), Some(false)) if is_boolean(cx, c) => (**c).clone(),
            (Some(false), Some(true)) if is_boolean(cx, c) => negate((**c).clone()),
            _ => return false,
        },
        ExprKind::Binary {
            op: op @ (JBinOp::Eq | JBinOp::Ne),
            l,
            r,
        } => {
            let (lit, x) = match (bool_lit(l), bool_lit(r)) {
                (_, Some(b)) => (b, &**l),
                (Some(b), None) => (b, &**r),
                (None, None) => return false,
            };
            if !is_boolean(cx, x) {
                return false;
            }
            // `x == true` and `x != false` are `x`; the other two are `!x`.
            if (*op == JBinOp::Eq) == lit {
                x.clone()
            } else {
                negate(x.clone())
            }
        }
        ExprKind::Unary {
            op: JUnOp::Not,
            e: inner,
        } => match &inner.kind {
            ExprKind::Unary {
                op: JUnOp::Not,
                e: x,
            } if is_boolean(cx, x) => (**x).clone(),
            _ => return false,
        },
        _ => return false,
    };
    walk::replace_expr(e, new);
    true
}

/// Whether `e` could be rewritten, without typing: the cheap test that picks bodies.
fn shape(e: &Expr) -> bool {
    match &e.kind {
        ExprKind::Cond { t, e: f, .. } => bool_lit(t).is_some() && bool_lit(f).is_some(),
        ExprKind::Binary {
            op: JBinOp::Eq | JBinOp::Ne,
            l,
            r,
        } => bool_lit(l).is_some() || bool_lit(r).is_some(),
        ExprKind::Unary {
            op: JUnOp::Not,
            e: inner,
        } => matches!(inner.kind, ExprKind::Unary { op: JUnOp::Not, .. }),
        _ => false,
    }
}

/// Whether `stmts` holds an expression of a shape the pass rewrites.
fn has_candidate(stmts: &[Stmt]) -> bool {
    walk::any_expr(stmts, shape)
}

impl Pass for BooleanValues {
    fn name(&self) -> &'static str {
        "boolean values"
    }

    fn run(&self, unit: &mut UnitAst, facts: &UnitFacts<'_>, fuel: &mut Fuel) -> bool {
        let a = rewrite_code(
            unit,
            facts,
            fuel,
            |m| has_candidate(&m.body.stmts),
            |s| crate::expr::rewrites_synth(s) && has_candidate(&s.body.stmts),
            |cx, stmts| {
                let cx: &Cx<'_> = cx;
                walk::rewrite_exprs(stmts, |e| rewrite(cx, e)).changed
            },
        );
        let b = rewrite_inits(unit, facts, fuel, |cx, e, _| {
            let cx: &Cx<'_> = cx;
            let mut found = false;
            let _ = walk::for_each_expr_in(e, &mut |x| found |= shape(x));
            found && walk::rewrite_expr_tree(e, |x| rewrite(cx, x)).changed
        });
        a | b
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
