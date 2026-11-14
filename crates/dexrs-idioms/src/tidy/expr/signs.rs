//! The arithmetic signs pass (`docs/DECOMPILE.md` §8.1): `x + -k` is `x - k` and `x - -k`
//! is `x + k`, for a numeric literal `k` written with a minus sign (or a negation of a
//! literal); and, from plugin run P4c, `x + -k * y` is `x - k * y` and `x - -k * y` is
//! `x + k * y`, likewise when the product is a quotient or a remainder whose left operand is
//! the negative literal (`x + -k / y`, `x - -k % y`).
//!
//! Exact for `int` and `long` in two's complement (adding `-k` and subtracting `k` give the
//! same bits for every `k`, the minimum value included, which never prints with a sign) and
//! for `float` and `double`, where `a - b` is defined as `a + (-b)` (IEEE 754), NaN and
//! `-0.0` included; negation commutes with the widening of binary numeric promotion. The left
//! operand must be numeric: `s + -1` with a `String` `s` is a concatenation. Each rewrite
//! removes a sign, so the pass terminates.
//!
//! The product forms rest on (-k)·y = -(k·y), (-k)/y = -(k/y) and (-k)%y = -(k%y), which
//! hold in two's complement and IEEE arithmetic for `k` other than the type's minimum value
//! (excluded: a literal printed with a minus is never one, and a negated one is checked).
//! The negated product is a computed value, not a literal, so the widening of the outer
//! operation must commute with its negation too: an integral product must already have the
//! type of the `+` or `-` (`j + -2 * i` with a `long` `j` and an `int` `i` stays, since
//! `-(2 * i)` is `Integer.MIN_VALUE` when `2 * i` is, and widening it to `long` then differs
//! from negating the widened value); a floating product widens exactly.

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

/// The positive literal that replaces the negative left operand `kl` of a product, quotient
/// or remainder: a literal printed with a leading minus, or `-k` over a non-negative numeric
/// literal `k` other than the minimum value of its type (whose negation is itself).
fn unsigned_factor(kl: &Expr) -> Option<Expr> {
    match &kl.kind {
        ExprKind::Lit(_) => unsigned_operand(kl),
        ExprKind::Unary {
            op: JUnOp::Neg,
            e: k,
        } => match &k.kind {
            ExprKind::Lit(Literal::Int(v)) if *v >= 0 => Some((**k).clone()),
            ExprKind::Lit(Literal::Long(v)) if *v >= 0 => Some((**k).clone()),
            ExprKind::Lit(Literal::Float(_) | Literal::Double(_)) => Some((**k).clone()),
            _ => None,
        },
        _ => None,
    }
}

/// The negative literal `kl` of a right operand `kl * y`, `kl / y` or `kl % y`, mutably.
fn negative_factor(r: &mut Expr) -> Option<&mut Expr> {
    match &mut r.kind {
        ExprKind::Binary {
            op: JBinOp::Mul | JBinOp::Div | JBinOp::Rem,
            l: kl,
            ..
        } => unsigned_factor(kl).is_some().then_some(&mut **kl),
        _ => None,
    }
}

/// The type binary numeric promotion gives an operation over `a` and `b` (JLS §5.6).
const fn promoted(a: Prim, b: Prim) -> Prim {
    match (a, b) {
        (Prim::Double, _) | (_, Prim::Double) => Prim::Double,
        (Prim::Float, _) | (_, Prim::Float) => Prim::Float,
        (Prim::Long, _) | (_, Prim::Long) => Prim::Long,
        _ => Prim::Int,
    }
}

/// Whether `x + -k * y` (or `-`) over the left operand `l` and the product `r` may lose the
/// sign: both are numeric, and an integral product already has the operation's type.
fn product_fits(cx: &Cx<'_>, l: &Expr, r: &Expr) -> bool {
    let (Some(lp), Some(rp)) = (numeric_prim(cx, l), numeric_prim(cx, r)) else {
        return false;
    };
    if matches!(lp, Prim::Boolean | Prim::Void) || matches!(rp, Prim::Boolean | Prim::Void) {
        return false;
    }
    match rp {
        Prim::Float | Prim::Double => true,
        _ => promoted(lp, rp) == promoted(rp, rp),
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
    if let Some(k) = unsigned_operand(r) {
        // A numeric operation: the left operand is a number (or a box of one), never a
        // `String` (concatenation) nor a `boolean`.
        if matches!(numeric_prim(cx, l), None | Some(Prim::Boolean | Prim::Void)) {
            return false;
        }
        *op = flip;
        walk::replace_expr(r, k);
        return true;
    }
    // `x + -k * y`: the negative literal leads the product, quotient or remainder.
    if !shape(e) {
        return false;
    }
    let ExprKind::Binary { op, l, r } = &mut e.kind else {
        return false;
    };
    if !product_fits(cx, l, r) {
        return false;
    }
    let Some(kl) = negative_factor(r) else {
        return false;
    };
    let Some(k) = unsigned_factor(kl) else {
        return false;
    };
    *op = flip;
    walk::replace_expr(kl, k);
    true
}

/// Whether `e` has the shape the pass rewrites, without typing.
fn shape(e: &Expr) -> bool {
    match &e.kind {
        ExprKind::Binary {
            op: JBinOp::Add | JBinOp::Sub,
            r,
            ..
        } => {
            unsigned_operand(r).is_some()
                || matches!(&r.kind, ExprKind::Binary {
                    op: JBinOp::Mul | JBinOp::Div | JBinOp::Rem,
                    l: kl,
                    ..
                } if unsigned_factor(kl).is_some())
        }
        _ => false,
    }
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

    #[test]
    fn factors_and_promotion() {
        use super::{promoted, unsigned_factor};
        use dexrs_ast::{Expr, ExprKind, JType, JUnOp};
        use dexrs_model::Prim;
        let lit = |v: i32| Expr::lit(Literal::Int(v), JType::INT);
        let neg = |e: Expr| {
            Expr::synth(
                ExprKind::Unary {
                    op: JUnOp::Neg,
                    e: Box::new(e),
                },
                JType::INT,
            )
        };
        assert_eq!(unsigned_factor(&lit(-3)), Some(lit(3)));
        assert_eq!(unsigned_factor(&lit(3)), None);
        assert_eq!(unsigned_factor(&neg(lit(3))), Some(lit(3)));
        // `-(Integer.MIN_VALUE)` is itself: (-k)/y differs from -(k/y).
        assert_eq!(unsigned_factor(&neg(lit(i32::MIN))), None);
        assert_eq!(unsigned_factor(&lit(i32::MIN)), None);
        assert_eq!(promoted(Prim::Long, Prim::Int), Prim::Long);
        assert_eq!(promoted(Prim::Char, Prim::Short), Prim::Int);
        assert_eq!(promoted(Prim::Float, Prim::Long), Prim::Float);
        assert_eq!(promoted(Prim::Int, Prim::Double), Prim::Double);
    }
}
