//! The arithmetic signs pass (`docs/DECOMPILE.md` §8.1): `x + -k` is `x - k` and `x - -k`
//! is `x + k`, for a numeric literal `k` written with a minus sign (or a negation of a
//! literal).
//!
//! Exact for `int` and `long` in two's complement (adding `-k` and subtracting `k` give the
//! same bits for every `k`, the minimum value included, which never prints with a sign) and
//! for `float` and `double`, where `a - b` is defined as `a + (-b)` (IEEE 754), NaN and
//! `-0.0` included; negation commutes with the widening of binary numeric promotion. The left
//! operand must be numeric: `s + -1` with a `String` `s` is a concatenation. Each rewrite
//! removes a sign, so the pass terminates.

use dexrs_ast::{Expr, ExprKind, JBinOp, JUnOp, Literal, Stmt, UnitAst};
use dexrs_ir::Fuel;
use dexrs_model::Prim;

use crate::driver::Pass;
use crate::expr::cx::{Cx, rewrite_code, rewrite_inits};
use crate::facts::UnitFacts;
use crate::tidy::expr::negations::numeric_prim;
use crate::walk;

/// `x + -k` to `x - k`, `x - -k` to `x + k`.
pub(crate) struct ArithmeticSigns;

/// The literal `-v` for a literal `v` printed with a leading minus, `None` for any other.
fn positive_of(l: &Literal) -> Option<Literal> {
    match *l {
        Literal::Int(v) if v < 0 && v != i32::MIN => Some(Literal::Int(v.wrapping_neg())),
        Literal::Long(v) if v < 0 && v != i64::MIN => Some(Literal::Long(v.wrapping_neg())),
        Literal::Float(bits) => {
            let v = f32::from_bits(bits);
            (v.is_sign_negative() && v.is_finite()).then_some(Literal::Float(bits ^ 0x8000_0000))
        }
        Literal::Double(bits) => {
            let v = f64::from_bits(bits);
            (v.is_sign_negative() && v.is_finite())
                .then_some(Literal::Double(bits ^ 0x8000_0000_0000_0000))
        }
        _ => None,
    }
}

/// The positive operand that replaces the negative right operand `r`: a literal printed
/// with a leading minus, or `-k` over a numeric literal `k`.
fn unsigned_operand(r: &Expr) -> Option<Expr> {
    match &r.kind {
        ExprKind::Lit(l) => {
            positive_of(l).map(|p| Expr::new(ExprKind::Lit(p), r.ty.clone(), r.prov))
        }
        ExprKind::Unary {
            op: JUnOp::Neg,
            e: k,
        } => match &k.kind {
            ExprKind::Lit(
                Literal::Int(_) | Literal::Long(_) | Literal::Float(_) | Literal::Double(_),
            ) => Some((**k).clone()),
            _ => None,
        },
        _ => None,
    }
}

/// The rewrite of `e` itself (its operands were rewritten already).
fn rewrite(cx: &Cx<'_>, e: &mut Expr) -> bool {
    let ExprKind::Binary { op, l, r } = &mut e.kind else {
        return false;
    };
    let flip = match op {
        JBinOp::Add => JBinOp::Sub,
        JBinOp::Sub => JBinOp::Add,
        _ => return false,
    };
    let Some(k) = unsigned_operand(r) else {
        return false;
    };
    // A numeric operation: the left operand is a number (or a box of one), never a
    // `String` (concatenation) nor a `boolean`.
    if matches!(numeric_prim(cx, l), None | Some(Prim::Boolean | Prim::Void)) {
        return false;
    }
    *op = flip;
    walk::replace_expr(r, k);
    true
}

/// Whether `e` has the shape the pass rewrites, without typing.
fn shape(e: &Expr) -> bool {
    matches!(
        &e.kind,
        ExprKind::Binary { op: JBinOp::Add | JBinOp::Sub, r, .. } if unsigned_operand(r).is_some()
    )
}

/// Whether `stmts` holds an expression of a shape the pass rewrites.
fn has_candidate(stmts: &[Stmt]) -> bool {
    walk::any_expr(stmts, shape)
}

impl Pass for ArithmeticSigns {
    fn name(&self) -> &'static str {
        "arithmetic signs"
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
}

#[cfg(test)]
mod tests {
    use super::positive_of;
    use dexrs_ast::Literal;

    #[test]
    fn negative_literals_flip_and_others_do_not() {
        assert_eq!(positive_of(&Literal::Int(-5)), Some(Literal::Int(5)));
        assert_eq!(positive_of(&Literal::Int(5)), None);
        // The minimum value prints `Integer.MIN_VALUE`, without a sign: nothing to remove.
        assert_eq!(positive_of(&Literal::Int(i32::MIN)), None);
        assert_eq!(positive_of(&Literal::Long(-1)), Some(Literal::Long(1)));
        assert_eq!(
            positive_of(&Literal::double(-0.0)),
            Some(Literal::double(0.0))
        );
        assert_eq!(
            positive_of(&Literal::float(-1.5)),
            Some(Literal::float(1.5))
        );
        // Infinity prints `Double.NEGATIVE_INFINITY`, NaN `Double.NaN`.
        assert_eq!(positive_of(&Literal::double(f64::NEG_INFINITY)), None);
        assert_eq!(positive_of(&Literal::double(f64::NAN)), None);
    }
}
