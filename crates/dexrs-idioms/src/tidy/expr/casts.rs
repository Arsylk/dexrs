//! The literal casts pass (`docs/DECOMPILE.md` §8.1): a cast to a primitive numeric type of
//! a numeric literal is the literal of that type with the converted value, `(float) 255`
//! being `255.0f`, `(long) 4194304` being `4194304L` and `(byte) -21267` being
//! `(byte) 0xED`.
//!
//! Exact: a cast of a constant to a primitive type is a constant expression (JLS §15.29)
//! whose value the conversions of JLS §5.1.2 and §5.1.3 define, and javac computes it the
//! same way at compile time, so the literal of that value and type means the same thing
//! everywhere the cast stood: the same type for overload resolution, boxing, string
//! conversion and the typing of a conditional expression, and no evaluation, exception or
//! side effect either way. The conversion is computed here as Java does it: integral
//! narrowing keeps the low bits (two's complement), a floating value narrows to `byte`,
//! `short` and `char` through `int` (JLS §5.1.3's two steps), a floating value converts to
//! `int` or `long` rounding toward zero with saturation and NaN to zero, and an integral
//! value converts to `float` or `double` rounding to nearest, ties to even (IEEE 754).
//! A NaN operand is left alone: the printed literal of a converted NaN need not keep its
//! bits. Each rewrite removes a cast, so the pass terminates.
//!
//! The constant locals pass then sees the literal: `float f3 = (float) 255;` read twice
//! becomes two `255.0f` operands.

use dexrs_ast::{Expr, ExprKind, JType, Literal, Stmt, UnitAst};
use dexrs_ir::Fuel;
use dexrs_model::Prim;

use crate::driver::Pass;
use crate::expr::cx::{rewrite_code, rewrite_inits};
use crate::facts::UnitFacts;
use crate::walk;

/// `(T) k` to the literal of type `T` for a numeric literal `k` and a primitive numeric `T`.
pub(crate) struct LiteralCasts;

/// A numeric literal's value, wide enough for every conversion: the integral value, or the
/// floating one.
#[derive(Clone, Copy, Debug)]
enum Num {
    /// A `byte`, `short`, `char`, `int` or `long` value.
    Integral(i64),
    /// A `float` value, widened exactly.
    Float(f32),
    /// A `double` value.
    Double(f64),
}

/// The value of numeric literal `l`, `None` for any other literal and for NaN.
fn num(l: &Literal) -> Option<Num> {
    match *l {
        Literal::Byte(v) => Some(Num::Integral(i64::from(v))),
        Literal::Short(v) => Some(Num::Integral(i64::from(v))),
        Literal::Char(v) => Some(Num::Integral(i64::from(v))),
        Literal::Int(v) => Some(Num::Integral(i64::from(v))),
        Literal::Long(v) => Some(Num::Integral(v)),
        Literal::Float(bits) => {
            let v = f32::from_bits(bits);
            (!v.is_nan()).then_some(Num::Float(v))
        }
        Literal::Double(bits) => {
            let v = f64::from_bits(bits);
            (!v.is_nan()).then_some(Num::Double(v))
        }
        Literal::Null | Literal::Bool(_) | Literal::Str(_) => None,
    }
}

/// `n` as a Java `int` (JLS §5.1.3 for `long` and the floating types: low 32 bits, or
/// toward zero with saturation; Rust's `as` from a float saturates the same way).
#[allow(
    clippy::cast_possible_truncation,
    reason = "Java's narrowing conversions keep the low bits"
)]
const fn to_int(n: Num) -> i32 {
    match n {
        Num::Integral(v) => v as i32,
        Num::Float(v) => v as i32,
        Num::Double(v) => v as i32,
    }
}

/// `n` converted to primitive `to` as Java converts a constant (JLS §5.1.2, §5.1.3).
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss,
    reason = "these are Java's conversions: low bits, saturation and IEEE 754 rounding"
)]
fn convert(n: Num, to: Prim) -> Option<Literal> {
    Some(match to {
        Prim::Byte => Literal::Byte(to_int(n) as i8),
        Prim::Short => Literal::Short(to_int(n) as i16),
        Prim::Char => Literal::Char(to_int(n) as u16),
        Prim::Int => Literal::Int(to_int(n)),
        Prim::Long => Literal::Long(match n {
            Num::Integral(v) => v,
            Num::Float(v) => v as i64,
            Num::Double(v) => v as i64,
        }),
        Prim::Float => Literal::float(match n {
            Num::Integral(v) => v as f32,
            Num::Float(v) => v,
            Num::Double(v) => v as f32,
        }),
        Prim::Double => Literal::double(match n {
            Num::Integral(v) => v as f64,
            Num::Float(v) => f64::from(v),
            Num::Double(v) => v,
        }),
        Prim::Boolean | Prim::Void => return None,
    })
}

/// The literal that replaces `e` when it is a cast to a primitive numeric type of a numeric
/// literal.
fn folded(e: &Expr) -> Option<Expr> {
    let ExprKind::Cast { ty, e: inner } = &e.kind else {
        return None;
    };
    let JType::Prim(to) = *ty else {
        return None;
    };
    let ExprKind::Lit(l) = &inner.kind else {
        return None;
    };
    let lit = convert(num(l)?, to)?;
    Some(Expr::new(ExprKind::Lit(lit), JType::Prim(to), e.prov))
}

/// The rewrite of `e` itself.
fn rewrite(e: &mut Expr) -> bool {
    match folded(e) {
        Some(lit) => {
            walk::replace_expr(e, lit);
            true
        }
        None => false,
    }
}

/// Whether `e` has the shape the pass rewrites.
fn shape(e: &Expr) -> bool {
    folded(e).is_some()
}

/// Whether `stmts` holds an expression of a shape the pass rewrites.
fn has_candidate(stmts: &[Stmt]) -> bool {
    walk::any_expr(stmts, shape)
}

impl Pass for LiteralCasts {
    fn name(&self) -> &'static str {
        "literal casts"
    }

    fn run(&self, unit: &mut UnitAst, facts: &UnitFacts<'_>, fuel: &mut Fuel) -> bool {
        let a = rewrite_code(
            unit,
            facts,
            fuel,
            |m| has_candidate(&m.body.stmts),
            |s| crate::expr::rewrites_synth(s) && has_candidate(&s.body.stmts),
            |_, stmts| walk::rewrite_exprs(stmts, rewrite).changed,
        );
        let b = rewrite_inits(unit, facts, fuel, |_, e, _| {
            let mut found = false;
            let _ = walk::for_each_expr_in(e, &mut |x| found |= shape(x));
            found && walk::rewrite_expr_tree(e, rewrite).changed
        });
        a | b
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn conv(l: &Literal, to: Prim) -> Option<Literal> {
        convert(num(l)?, to)
    }

    #[test]
    fn conversions_follow_jls_5_1_2_and_5_1_3() {
        assert_eq!(
            conv(&Literal::Int(255), Prim::Float),
            Some(Literal::float(255.0))
        );
        assert_eq!(
            conv(&Literal::Int(4_194_304), Prim::Long),
            Some(Literal::Long(4_194_304))
        );
        assert_eq!(
            conv(&Literal::Int(-21_267), Prim::Byte),
            Some(Literal::Byte(-19))
        );
        assert_eq!(
            conv(&Literal::Long(2_147_483_648), Prim::Int),
            Some(Literal::Int(i32::MIN))
        );
        // Round to nearest, ties to even: 2^24 + 1 is not a float.
        assert_eq!(
            conv(&Literal::Int(16_777_217), Prim::Float),
            Some(Literal::float(16_777_216.0))
        );
        assert_eq!(
            conv(&Literal::Long(i64::MAX), Prim::Double),
            Some(Literal::double(9.223_372_036_854_776e18))
        );
        // A floating value narrows to byte, short and char through int.
        assert_eq!(
            conv(&Literal::float(300.5), Prim::Byte),
            Some(Literal::Byte(44))
        );
        assert_eq!(
            conv(&Literal::double(-1.0), Prim::Char),
            Some(Literal::Char(0xFFFF))
        );
        assert_eq!(
            conv(&Literal::double(1e20), Prim::Short),
            Some(Literal::Short(-1))
        );
        // Saturation toward the int and long ranges, the infinities included.
        assert_eq!(
            conv(&Literal::double(1e20), Prim::Int),
            Some(Literal::Int(i32::MAX))
        );
        assert_eq!(
            conv(&Literal::float(f32::NEG_INFINITY), Prim::Long),
            Some(Literal::Long(i64::MIN))
        );
        assert_eq!(
            conv(&Literal::double(-2.9), Prim::Int),
            Some(Literal::Int(-2))
        );
        // A char widens without sign, a byte with it.
        assert_eq!(
            conv(&Literal::Char(0xFFFF), Prim::Int),
            Some(Literal::Int(65_535))
        );
        assert_eq!(
            conv(&Literal::Byte(-1), Prim::Char),
            Some(Literal::Char(0xFFFF))
        );
        // -0.0 keeps its sign; NaN and non-numeric literals are left alone.
        assert_eq!(
            conv(&Literal::double(-0.0), Prim::Float),
            Some(Literal::float(-0.0))
        );
        assert_eq!(conv(&Literal::float(f32::NAN), Prim::Double), None);
        assert_eq!(conv(&Literal::Bool(true), Prim::Int), None);
        assert_eq!(conv(&Literal::Int(1), Prim::Boolean), None);
    }
}
