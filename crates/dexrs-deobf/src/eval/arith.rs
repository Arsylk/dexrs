//! Integer and floating arithmetic as Dalvik executes it (`docs/DEOBF.md` §3.2 "Integer
//! arithmetic" and "Floating arithmetic"): `int` arithmetic wraps at 32 bits and `long` at
//! 64, shift counts mask to 5 and 6 bits, `/` and `%` by zero refuse; `float` and `double`
//! are IEEE 754 binary32 and binary64 with round-to-nearest, each operation rounded to its own
//! width (§3.6 P5), conversions follow JLS §5.1.3 (NaN to 0, saturation), and every NaN an
//! operation produces is canonical (`0x7fc00000`, `0x7ff8000000000000`).

#![allow(
    clippy::float_cmp,
    clippy::cast_precision_loss,
    clippy::many_single_char_names,
    reason = "IEEE 754 arithmetic as the JLS defines it: exact comparisons and the JLS conversions are the point"
)]

use dexrs_ir::{BinOp, CmpOp, NumKind, UnOp};

use crate::refusal::{EvalResult, Reason, refuse};
use crate::value::EvalValue;

/// `v`, or the canonical NaN when it is a NaN.
///
/// The choice is made on the bits: an optimised build folds a select between a NaN and a
/// constant NaN on the `f32` itself into the operand (the optimiser treats NaN payloads as
/// interchangeable), so `canon_f32(x.sqrt())` of a negative `x` kept the hardware's
/// `0xffc00000` in release builds. A select on the integer bits is not folded that way.
#[must_use]
pub fn canon_f32(v: f32) -> f32 {
    f32::from_bits(if v.is_nan() { 0x7fc0_0000 } else { v.to_bits() })
}

/// `v`, or the canonical NaN when it is a NaN.
///
/// The choice is made on the bits, for the reason [`canon_f32`] gives: on the `f64` itself an
/// optimised build kept `0xfff8000000000000` for `Math.sqrt(-1.0)`.
#[must_use]
pub fn canon_f64(v: f64) -> f64 {
    f64::from_bits(if v.is_nan() {
        0x7ff8_0000_0000_0000
    } else {
        v.to_bits()
    })
}

/// `(int) x` for a `double` (JLS §5.1.3): NaN to 0, saturating.
#[must_use]
pub fn d2i(x: f64) -> i32 {
    if x.is_nan() {
        0
    } else if x >= f64::from(i32::MAX) {
        i32::MAX
    } else if x <= f64::from(i32::MIN) {
        i32::MIN
    } else {
        x as i32
    }
}

/// `(long) x` for a `double`: NaN to 0, saturating.
#[must_use]
pub fn d2l(x: f64) -> i64 {
    if x.is_nan() {
        0
    } else if x >= 9_223_372_036_854_775_807.0 {
        i64::MAX
    } else if x <= -9_223_372_036_854_775_808.0 {
        i64::MIN
    } else {
        x as i64
    }
}

/// `(int) x` for a `float`.
#[must_use]
pub fn f2i(x: f32) -> i32 {
    d2i(f64::from(x))
}

/// `(long) x` for a `float`.
#[must_use]
pub fn f2l(x: f32) -> i64 {
    d2l(f64::from(x))
}

fn i32_of(v: &EvalValue) -> EvalResult<i32> {
    match v {
        EvalValue::I32(x) => Ok(*x),
        EvalValue::Opaque(_) => refuse(Reason::Opaque, "arithmetic on opaque"),
        EvalValue::Par(_) => refuse(Reason::Opaque, "arithmetic on parity value"),
        _ => refuse(Reason::Unmodelled, "not a 32-bit value"),
    }
}

fn i64_of(v: &EvalValue) -> EvalResult<i64> {
    match v {
        EvalValue::I64(x) => Ok(*x),
        EvalValue::Opaque(_) => refuse(Reason::Opaque, "arithmetic on opaque"),
        EvalValue::Par(_) => refuse(Reason::Opaque, "arithmetic on parity value"),
        _ => refuse(Reason::Unmodelled, "not a 64-bit value"),
    }
}

/// `lhs op rhs` over `kind`.
///
/// # Errors
///
/// [`Reason::Throws`] for an integer division or remainder by zero, [`Reason::Opaque`] for
/// an opaque operand, [`Reason::Unmodelled`] for an operand of the wrong width.
pub fn binary(op: BinOp, kind: NumKind, lhs: &EvalValue, rhs: &EvalValue) -> EvalResult<EvalValue> {
    if let (EvalValue::Par(p), BinOp::And, NumKind::Int) = (lhs, op, kind) {
        if let (Some(odd), EvalValue::I32(1)) = (p, rhs) {
            return Ok(EvalValue::I32(i32::from(*odd)));
        }
    }
    Ok(match kind {
        NumKind::Int => {
            let (a, b) = (i32_of(lhs)?, i32_of(rhs)?);
            EvalValue::I32(match op {
                BinOp::Add => a.wrapping_add(b),
                BinOp::Sub => a.wrapping_sub(b),
                BinOp::Mul => a.wrapping_mul(b),
                BinOp::Div | BinOp::Rem if b == 0 => {
                    return refuse(Reason::Throws, "division by zero");
                }
                BinOp::Div => a.wrapping_div(b),
                BinOp::Rem => a.wrapping_rem(b),
                BinOp::And => a & b,
                BinOp::Or => a | b,
                BinOp::Xor => a ^ b,
                BinOp::Shl => a.wrapping_shl((b & 31) as u32),
                BinOp::Shr => a.wrapping_shr((b & 31) as u32),
                BinOp::Ushr => ((a as u32) >> ((b & 31) as u32)) as i32,
            })
        }
        NumKind::Long => {
            let a = i64_of(lhs)?;
            if op.is_shift() {
                let s = (i32_of(rhs)? & 63) as u32;
                return Ok(EvalValue::I64(match op {
                    BinOp::Shl => a.wrapping_shl(s),
                    BinOp::Shr => a.wrapping_shr(s),
                    _ => ((a as u64) >> s) as i64,
                }));
            }
            let b = i64_of(rhs)?;
            EvalValue::I64(match op {
                BinOp::Add => a.wrapping_add(b),
                BinOp::Sub => a.wrapping_sub(b),
                BinOp::Mul => a.wrapping_mul(b),
                BinOp::Div | BinOp::Rem if b == 0 => {
                    return refuse(Reason::Throws, "division by zero");
                }
                BinOp::Div => a.wrapping_div(b),
                BinOp::Rem => a.wrapping_rem(b),
                BinOp::And => a & b,
                BinOp::Or => a | b,
                BinOp::Xor => a ^ b,
                _ => return refuse(Reason::Unmodelled, "long operation"),
            })
        }
        NumKind::Float => {
            let (a, b) = (
                f32::from_bits(i32_of(lhs)? as u32),
                f32::from_bits(i32_of(rhs)? as u32),
            );
            EvalValue::float(canon_f32(match op {
                BinOp::Add => a + b,
                BinOp::Sub => a - b,
                BinOp::Mul => a * b,
                BinOp::Div => a / b,
                // Rust's `%` on floats is C's fmod, which Java's `%` (JLS §15.17.3) is.
                BinOp::Rem => a % b,
                _ => return refuse(Reason::Unmodelled, "float operation"),
            }))
        }
        NumKind::Double => {
            let (a, b) = (
                f64::from_bits(i64_of(lhs)? as u64),
                f64::from_bits(i64_of(rhs)? as u64),
            );
            EvalValue::double(canon_f64(match op {
                BinOp::Add => a + b,
                BinOp::Sub => a - b,
                BinOp::Mul => a * b,
                BinOp::Div => a / b,
                BinOp::Rem => a % b,
                _ => return refuse(Reason::Unmodelled, "double operation"),
            }))
        }
    })
}

/// `op src`: a negation, a bitwise not or a conversion.
///
/// # Errors
///
/// As [`binary`].
pub fn unary(op: UnOp, src: &EvalValue) -> EvalResult<EvalValue> {
    let f = |b: i32| f32::from_bits(b as u32);
    let d = |b: i64| f64::from_bits(b as u64);
    Ok(match op {
        UnOp::NegInt => EvalValue::I32(i32_of(src)?.wrapping_neg()),
        UnOp::NotInt => EvalValue::I32(!i32_of(src)?),
        UnOp::NegLong => EvalValue::I64(i64_of(src)?.wrapping_neg()),
        UnOp::NotLong => EvalValue::I64(!i64_of(src)?),
        UnOp::NegFloat => EvalValue::float(canon_f32(-f(i32_of(src)?))),
        UnOp::NegDouble => EvalValue::double(canon_f64(-d(i64_of(src)?))),
        UnOp::IntToLong => EvalValue::I64(i64::from(i32_of(src)?)),
        UnOp::IntToFloat => EvalValue::float(i32_of(src)? as f32),
        UnOp::IntToDouble => EvalValue::double(f64::from(i32_of(src)?)),
        UnOp::LongToInt => EvalValue::I32(i64_of(src)? as i32),
        UnOp::LongToFloat => EvalValue::float(i64_of(src)? as f32),
        UnOp::LongToDouble => EvalValue::double(i64_of(src)? as f64),
        UnOp::FloatToInt => EvalValue::I32(f2i(f(i32_of(src)?))),
        UnOp::FloatToLong => EvalValue::I64(f2l(f(i32_of(src)?))),
        UnOp::FloatToDouble => EvalValue::double(canon_f64(f64::from(f(i32_of(src)?)))),
        UnOp::DoubleToInt => EvalValue::I32(d2i(d(i64_of(src)?))),
        UnOp::DoubleToLong => EvalValue::I64(d2l(d(i64_of(src)?))),
        UnOp::DoubleToFloat => EvalValue::float(canon_f32(d(i64_of(src)?) as f32)),
        UnOp::IntToByte => EvalValue::I32(i32::from(i32_of(src)? as i8)),
        UnOp::IntToChar => EvalValue::I32(i32::from(i32_of(src)? as u16)),
        UnOp::IntToShort => EvalValue::I32(i32::from(i32_of(src)? as i16)),
    })
}

/// `cmpl`, `cmpg` and `cmp-long`: -1, 0 or 1; a NaN operand gives -1 for `cmpl` and 1 for
/// `cmpg`.
///
/// # Errors
///
/// As [`binary`].
pub fn compare(op: CmpOp, lhs: &EvalValue, rhs: &EvalValue) -> EvalResult<i32> {
    let ord = |a: f64, b: f64, nan: i32| -> i32 {
        if a.is_nan() || b.is_nan() {
            nan
        } else if a < b {
            -1
        } else {
            i32::from(a > b)
        }
    };
    Ok(match op {
        CmpOp::CmpLong => i64_of(lhs)?.cmp(&i64_of(rhs)?) as i32,
        CmpOp::CmplFloat | CmpOp::CmpgFloat => {
            let a = f64::from(f32::from_bits(i32_of(lhs)? as u32));
            let b = f64::from(f32::from_bits(i32_of(rhs)? as u32));
            ord(a, b, if op == CmpOp::CmplFloat { -1 } else { 1 })
        }
        CmpOp::CmplDouble | CmpOp::CmpgDouble => {
            let a = f64::from_bits(i64_of(lhs)? as u64);
            let b = f64::from_bits(i64_of(rhs)? as u64);
            ord(a, b, if op == CmpOp::CmplDouble { -1 } else { 1 })
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn i(v: i32) -> EvalValue {
        EvalValue::I32(v)
    }

    #[test]
    fn int_arithmetic_wraps_and_masks() {
        assert_eq!(
            binary(BinOp::Add, NumKind::Int, &i(i32::MAX), &i(1)),
            Ok(i(i32::MIN))
        );
        assert_eq!(
            binary(BinOp::Div, NumKind::Int, &i(i32::MIN), &i(-1)),
            Ok(i(i32::MIN))
        );
        assert_eq!(
            binary(BinOp::Rem, NumKind::Int, &i(i32::MIN), &i(-1)),
            Ok(i(0))
        );
        assert_eq!(binary(BinOp::Rem, NumKind::Int, &i(-7), &i(2)), Ok(i(-1)));
        assert_eq!(binary(BinOp::Shl, NumKind::Int, &i(1), &i(33)), Ok(i(2)));
        assert_eq!(binary(BinOp::Ushr, NumKind::Int, &i(-1), &i(28)), Ok(i(15)));
        assert_eq!(binary(BinOp::Shr, NumKind::Int, &i(-16), &i(2)), Ok(i(-4)));
        assert_eq!(
            binary(BinOp::Div, NumKind::Int, &i(1), &i(0))
                .unwrap_err()
                .reason,
            Reason::Throws
        );
        assert_eq!(unary(UnOp::NegInt, &i(i32::MIN)), Ok(i(i32::MIN)));
        let l = |v: i64| EvalValue::I64(v);
        assert_eq!(binary(BinOp::Shl, NumKind::Long, &l(1), &i(65)), Ok(l(2)));
        assert_eq!(
            binary(BinOp::Ushr, NumKind::Long, &l(-1), &i(60)),
            Ok(l(15))
        );
        assert_eq!(unary(UnOp::IntToByte, &i(0x1ff)), Ok(i(-1)));
        assert_eq!(unary(UnOp::IntToChar, &i(-1)), Ok(i(0xffff)));
    }

    #[test]
    fn floating_arithmetic_rounds_per_width_and_canonicalises_nan() {
        let f = |v: f32| EvalValue::float(v);
        let d = |v: f64| EvalValue::double(v);
        assert_eq!(
            binary(BinOp::Add, NumKind::Float, &f(0.1), &f(0.2)),
            Ok(f(0.1f32 + 0.2f32))
        );
        let nan = binary(BinOp::Div, NumKind::Double, &d(0.0), &d(0.0)).unwrap();
        assert_eq!(nan, EvalValue::I64(0x7ff8_0000_0000_0000));
        let fnan = binary(BinOp::Rem, NumKind::Float, &f(1.0), &f(0.0)).unwrap();
        assert_eq!(fnan, EvalValue::I32(0x7fc0_0000));
        assert_eq!(
            binary(BinOp::Rem, NumKind::Double, &d(-5.5), &d(2.0)),
            Ok(d(-1.5))
        );
        assert_eq!(
            unary(UnOp::DoubleToInt, &d(f64::NAN)),
            Ok(EvalValue::I32(0))
        );
        assert_eq!(
            unary(UnOp::DoubleToInt, &d(1e20)),
            Ok(EvalValue::I32(i32::MAX))
        );
        assert_eq!(
            unary(UnOp::FloatToLong, &f(-1e30)),
            Ok(EvalValue::I64(i64::MIN))
        );
        assert_eq!(unary(UnOp::DoubleToLong, &d(-0.9)), Ok(EvalValue::I64(0)));
        assert_eq!(compare(CmpOp::CmplDouble, &d(f64::NAN), &d(1.0)), Ok(-1));
        assert_eq!(compare(CmpOp::CmpgDouble, &d(f64::NAN), &d(1.0)), Ok(1));
        assert_eq!(compare(CmpOp::CmplFloat, &f(-0.0), &f(0.0)), Ok(0));
        assert_eq!(
            compare(CmpOp::CmpLong, &EvalValue::I64(-1), &EvalValue::I64(1)),
            Ok(-1)
        );
        assert_eq!(d2l(9.3e18), i64::MAX);
        assert_eq!(d2l(-9.3e18), i64::MIN);
    }
}
