//! The exactly specified `java.lang.Math` operations (`docs/DEOBF.md` §3.2 "`Math` and
//! `StrictMath`"; the plugin's `MathHandler` less its transcendental functions, which go to
//! the helper, §3.4). Every NaN an operation produces is canonical (§3.2).

#![allow(
    clippy::float_cmp,
    clippy::cast_precision_loss,
    clippy::many_single_char_names,
    reason = "IEEE 754 arithmetic as the JLS defines it: exact comparisons and the JLS conversions are the point"
)]

use super::{Host, JdkMember, double, float, int, long, ok_int, ok_long};
use crate::eval::arith::{canon_f32, canon_f64};
use crate::refusal::{EvalResult, Reason, refuse};
use crate::value::EvalValue;

type R = EvalResult<Option<EvalValue>>;

#[allow(
    clippy::unnecessary_wraps,
    reason = "the shape every emulation returns"
)]
fn f(v: f32) -> R {
    Ok(Some(EvalValue::float(canon_f32(v))))
}

#[allow(
    clippy::unnecessary_wraps,
    reason = "the shape every emulation returns"
)]
fn d(v: f64) -> R {
    Ok(Some(EvalValue::double(canon_f64(v))))
}

/// `Math.round(double)` as JDK 7's specification defines it: the closest `long`, ties
/// towards positive infinity, NaN to 0, saturating.
#[must_use]
pub fn round_double(x: f64) -> i64 {
    if x.is_nan() {
        return 0;
    }
    let fl = x.floor();
    // `x - floor(x)` is exact for every double.
    let r = if x - fl >= 0.5 { fl + 1.0 } else { fl };
    crate::eval::arith::d2l(r)
}

/// `Math.round(float)`: the closest `int`, ties towards positive infinity.
#[must_use]
pub fn round_float(x: f32) -> i32 {
    if x.is_nan() {
        return 0;
    }
    let fl = x.floor();
    let r = if x - fl >= 0.5 { fl + 1.0 } else { fl };
    crate::eval::arith::f2i(r)
}

/// Harmony's `Math.round(double)` below API 24: `(long) floor(x + 0.5)` (§3.6 P1).
#[must_use]
pub fn harmony_round_double(x: f64) -> i64 {
    crate::eval::arith::d2l((x + 0.5).floor())
}

/// Harmony's `Math.round(float)` below API 24: `(int) floor(x + 0.5f)` (§3.6 P1).
#[must_use]
pub fn harmony_round_float(x: f32) -> i32 {
    crate::eval::arith::f2i((x + 0.5).floor())
}

/// `x * 2^n` correctly rounded (`Math.scalb`, whose chunked multiplications round once).
#[must_use]
pub fn scalb_f64(x: f64, n: i32) -> f64 {
    if x == 0.0 || !x.is_finite() {
        return x;
    }
    let bits = x.to_bits();
    let neg = bits >> 63 != 0;
    let mut exp = ((bits >> 52) & 0x7FF) as i64;
    let mut mant = bits & ((1 << 52) - 1);
    if exp == 0 {
        // Normalise a subnormal.
        let shift = mant.leading_zeros() as i64 - 11;
        mant <<= shift;
        exp = 1 - shift;
    }
    mant |= 1 << 52;
    let e = exp + i64::from(n);
    let sign = if neg { 1u64 << 63 } else { 0 };
    if e >= 0x7FF {
        return f64::from_bits(sign | f64::INFINITY.to_bits());
    }
    if e >= 1 {
        return f64::from_bits(sign | ((e as u64) << 52) | (mant & ((1 << 52) - 1)));
    }
    // Subnormal result: shift right by 1 - e with round half even.
    let shift = 1 - e;
    if shift > 54 {
        return f64::from_bits(sign);
    }
    let shift = shift as u32;
    let kept = mant >> shift;
    let rest = mant & ((1u64 << shift) - 1);
    let half = 1u64 << (shift - 1);
    let up = rest > half || (rest == half && kept & 1 == 1);
    f64::from_bits(sign | (kept + u64::from(up)))
}

/// `x * 2^n` correctly rounded for a `float`.
#[must_use]
pub fn scalb_f32(x: f32, n: i32) -> f32 {
    if x == 0.0 || !x.is_finite() {
        return x;
    }
    let bits = x.to_bits();
    let neg = bits >> 31 != 0;
    let mut exp = ((bits >> 23) & 0xFF) as i64;
    let mut mant = bits & ((1 << 23) - 1);
    if exp == 0 {
        let shift = mant.leading_zeros() as i64 - 8;
        mant <<= shift;
        exp = 1 - shift;
    }
    mant |= 1 << 23;
    let e = exp + i64::from(n);
    let sign = if neg { 1u32 << 31 } else { 0 };
    if e >= 0xFF {
        return f32::from_bits(sign | f32::INFINITY.to_bits());
    }
    if e >= 1 {
        return f32::from_bits(sign | ((e as u32) << 23) | (mant & ((1 << 23) - 1)));
    }
    let shift = 1 - e;
    if shift > 25 {
        return f32::from_bits(sign);
    }
    let shift = shift as u32;
    let kept = mant >> shift;
    let rest = mant & ((1u32 << shift) - 1);
    let half = 1u32 << (shift - 1);
    let up = rest > half || (rest == half && kept & 1 == 1);
    f32::from_bits(sign | (kept + u32::from(up)))
}

/// `Math.getExponent(double)`.
#[must_use]
pub fn exponent_f64(x: f64) -> i32 {
    (((x.to_bits() >> 52) & 0x7FF) as i32) - 1023
}

/// `Math.getExponent(float)`.
#[must_use]
pub fn exponent_f32(x: f32) -> i32 {
    (((x.to_bits() >> 23) & 0xFF) as i32) - 127
}

/// `Math.ulp(double)`.
#[must_use]
pub fn ulp_f64(x: f64) -> f64 {
    let e = exponent_f64(x);
    match e {
        1024 => x.abs(),
        -1023 => f64::from_bits(1),
        _ => {
            let e = e - 52;
            if e >= -1022 {
                f64::from_bits(((e + 1023) as u64) << 52)
            } else {
                f64::from_bits(1u64 << (e + 1074))
            }
        }
    }
}

/// `Math.ulp(float)`.
#[must_use]
pub fn ulp_f32(x: f32) -> f32 {
    let e = exponent_f32(x);
    match e {
        128 => x.abs(),
        -127 => f32::from_bits(1),
        _ => {
            let e = e - 23;
            if e >= -126 {
                f32::from_bits(((e + 127) as u32) << 23)
            } else {
                f32::from_bits(1u32 << (e + 149))
            }
        }
    }
}

/// `Math.nextAfter(start, direction)` for doubles.
#[must_use]
pub fn next_after_f64(start: f64, direction: f64) -> f64 {
    if start.is_nan() || direction.is_nan() {
        return f64::NAN;
    }
    if start == direction {
        return direction;
    }
    if start == 0.0 {
        let tiny = f64::from_bits(1);
        return if direction > 0.0 { tiny } else { -tiny };
    }
    let bits = start.to_bits();
    let up = (direction > start) == (start > 0.0);
    f64::from_bits(if up { bits + 1 } else { bits - 1 })
}

/// `Math.nextAfter(start, direction)` for a `float` start.
#[must_use]
pub fn next_after_f32(start: f32, direction: f64) -> f32 {
    if start.is_nan() || direction.is_nan() {
        return f32::NAN;
    }
    if f64::from(start) == direction {
        return direction as f32;
    }
    if start == 0.0 {
        let tiny = f32::from_bits(1);
        return if direction > 0.0 { tiny } else { -tiny };
    }
    let bits = start.to_bits();
    let up = (direction > f64::from(start)) == (start > 0.0);
    f32::from_bits(if up { bits + 1 } else { bits - 1 })
}

/// fdlibm's `__ieee754_remainder`, which `Math.IEEEremainder` and `StrictMath.IEEEremainder`
/// are: `x - y * n` with `n` the integer nearest `x / y`, ties to even, computed exactly.
#[must_use]
pub fn ieee_remainder(x: f64, p: f64) -> f64 {
    if x.is_nan() || p.is_nan() || x.is_infinite() || p == 0.0 {
        return f64::NAN;
    }
    if p.is_infinite() {
        return x;
    }
    let sx = x.is_sign_negative();
    let p = p.abs();
    // fmod is exact; reduce modulo 2p first.
    let mut x = if p < f64::MAX / 2.0 { x % (p + p) } else { x };
    if x == 0.0 {
        return if sx { -0.0 } else { 0.0 };
    }
    x = x.abs();
    if p < f64::from_bits(0x0020_0000_0000_0000) {
        if x + x > p {
            x -= p;
            if x + x >= p {
                x -= p;
            }
        }
    } else {
        let p_half = 0.5 * p;
        if x > p_half {
            x -= p;
            if x >= p_half {
                x -= p;
            }
        }
    }
    if sx { -x } else { x }
}

/// `Math.pow` for integral arguments whose exact result is representable (§3.2); `None`
/// otherwise (the helper's case).
#[must_use]
pub fn exact_pow(x: f64, y: f64) -> Option<f64> {
    if !x.is_finite() || !y.is_finite() || x.fract() != 0.0 || y.fract() != 0.0 {
        return None;
    }
    if y == 0.0 {
        return Some(1.0);
    }
    if x == 0.0 {
        return None;
    }
    if y.abs() > 2048.0 {
        return None;
    }
    let n = y.abs() as u32;
    let neg_result = x < 0.0 && n % 2 == 1;
    // x = odd * 2^k exactly.
    let mut a = x.abs();
    let mut k: i64 = 0;
    while a % 2.0 == 0.0 {
        a /= 2.0;
        k += 1;
    }
    if a >= 9_007_199_254_740_992.0 {
        return None;
    }
    let odd = a as u64;
    let mut acc: u64 = 1;
    for _ in 0..n {
        acc = acc.checked_mul(odd)?;
        if acc >= 1 << 53 {
            return None;
        }
    }
    let e = k * i64::from(n);
    let e = if y < 0.0 {
        if acc != 1 {
            return None;
        }
        -e
    } else {
        e
    };
    let e = i32::try_from(e).ok()?;
    let r = scalb_f64(acc as f64, e);
    // Representable exactly: the scaled value must not have rounded or overflowed.
    if !r.is_finite() || r == 0.0 || scalb_f64(r, -e) != acc as f64 {
        return None;
    }
    Some(if neg_result { -r } else { r })
}

/// The `java.lang.Math` members whose home is Rust.
pub(crate) fn math_member(host: &mut dyn Host, m: &JdkMember, args: &[EvalValue]) -> R {
    let desc = m.descriptor;
    let min_sdk = host.opts().min_sdk;
    match (m.name, desc) {
        ("abs", "(I)I") => ok_int(int(args, 0)?.wrapping_abs()),
        ("abs", "(J)J") => ok_long(long(args, 0)?.wrapping_abs()),
        ("abs", "(F)F") => f(float(args, 0)?.abs()),
        ("abs", "(D)D") => d(double(args, 0)?.abs()),
        ("min" | "max", "(II)I") => {
            let (a, b) = (int(args, 0)?, int(args, 1)?);
            ok_int(if m.name == "min" { a.min(b) } else { a.max(b) })
        }
        ("min" | "max", "(JJ)J") => {
            let (a, b) = (long(args, 0)?, long(args, 1)?);
            ok_long(if m.name == "min" { a.min(b) } else { a.max(b) })
        }
        ("min" | "max", "(FF)F") => {
            let (a, b) = (f64::from(float(args, 0)?), f64::from(float(args, 1)?));
            f(java_min_max(a, b, m.name == "min") as f32)
        }
        ("min" | "max", "(DD)D") => d(java_min_max(
            double(args, 0)?,
            double(args, 1)?,
            m.name == "min",
        )),
        ("floor", _) => d(double(args, 0)?.floor()),
        ("ceil", _) => d(double(args, 0)?.ceil()),
        ("rint", _) => d(double(args, 0)?.round_ties_even()),
        ("round", "(D)J") => {
            let x = double(args, 0)?;
            let v = round_double(x);
            if min_sdk < crate::platform::ROUND_FROM
                && (!crate::platform::P1_CONFIRMED || harmony_round_double(x) != v)
            {
                return refuse(Reason::Platform, "Math.round below API 24");
            }
            ok_long(v)
        }
        ("round", "(F)I") => {
            let x = float(args, 0)?;
            let v = round_float(x);
            if min_sdk < crate::platform::ROUND_FROM
                && (!crate::platform::P1_CONFIRMED || harmony_round_float(x) != v)
            {
                return refuse(Reason::Platform, "Math.round below API 24");
            }
            ok_int(v)
        }
        ("sqrt", _) => d(double(args, 0)?.sqrt()),
        ("signum", "(F)F") => {
            let x = float(args, 0)?;
            f(if x == 0.0 || x.is_nan() {
                x
            } else {
                1f32.copysign(x)
            })
        }
        ("signum", "(D)D") => {
            let x = double(args, 0)?;
            d(if x == 0.0 || x.is_nan() {
                x
            } else {
                1f64.copysign(x)
            })
        }
        // The sign of a NaN sign argument is the sign bit of a NaN, which a computed NaN
        // leaves open (§3.2: the evaluator canonicalises it, x86 devices compute a negative
        // one): refused.
        ("copySign", "(FF)F") => {
            let sign = float(args, 1)?;
            if sign.is_nan() {
                return refuse(Reason::NanBits, "copySign of a NaN sign");
            }
            f(float(args, 0)?.copysign(sign))
        }
        ("copySign", "(DD)D") => {
            let sign = double(args, 1)?;
            if sign.is_nan() {
                return refuse(Reason::NanBits, "copySign of a NaN sign");
            }
            d(double(args, 0)?.copysign(sign))
        }
        ("floorDiv" | "floorMod", "(II)I") => {
            let (a, b) = (int(args, 0)?, int(args, 1)?);
            if b == 0 {
                return refuse(Reason::Throws, "division by zero");
            }
            // `wrapping_*`: (MIN_VALUE, -1) overflows the quotient and the remainder alike;
            // the JDK gives floorDiv = MIN_VALUE and floorMod = 0 there.
            let q = a.wrapping_div(b);
            let q = if (a.wrapping_rem(b) != 0) && ((a ^ b) < 0) {
                q.wrapping_sub(1)
            } else {
                q
            };
            ok_int(if m.name == "floorDiv" {
                q
            } else {
                a.wrapping_sub(q.wrapping_mul(b))
            })
        }
        ("floorDiv" | "floorMod", "(JJ)J" | "(JI)J" | "(JI)I") => {
            let a = long(args, 0)?;
            let b = if desc.starts_with("(JJ") {
                long(args, 1)?
            } else {
                i64::from(int(args, 1)?)
            };
            if b == 0 {
                return refuse(Reason::Throws, "division by zero");
            }
            let q = a.wrapping_div(b);
            let q = if (a.wrapping_rem(b) != 0) && ((a ^ b) < 0) {
                q.wrapping_sub(1)
            } else {
                q
            };
            let r = a.wrapping_sub(q.wrapping_mul(b));
            match (m.name, desc) {
                ("floorDiv", _) => ok_long(q),
                (_, "(JI)I") => ok_int(r as i32),
                _ => ok_long(r),
            }
        }
        ("addExact" | "subtractExact" | "multiplyExact", "(II)I") => {
            let (a, b) = (int(args, 0)?, int(args, 1)?);
            let r = match m.name {
                "addExact" => a.checked_add(b),
                "subtractExact" => a.checked_sub(b),
                _ => a.checked_mul(b),
            };
            r.map_or_else(|| refuse(Reason::Throws, "overflow"), ok_int)
        }
        ("addExact" | "subtractExact" | "multiplyExact", "(JJ)J" | "(JI)J") => {
            let a = long(args, 0)?;
            let b = if desc == "(JJ)J" {
                long(args, 1)?
            } else {
                i64::from(int(args, 1)?)
            };
            let r = match m.name {
                "addExact" => a.checked_add(b),
                "subtractExact" => a.checked_sub(b),
                _ => a.checked_mul(b),
            };
            r.map_or_else(|| refuse(Reason::Throws, "overflow"), ok_long)
        }
        ("negateExact" | "incrementExact" | "decrementExact", "(I)I") => {
            let a = int(args, 0)?;
            let r = match m.name {
                "negateExact" => a.checked_neg(),
                "incrementExact" => a.checked_add(1),
                _ => a.checked_sub(1),
            };
            r.map_or_else(|| refuse(Reason::Throws, "overflow"), ok_int)
        }
        ("negateExact" | "incrementExact" | "decrementExact", "(J)J") => {
            let a = long(args, 0)?;
            let r = match m.name {
                "negateExact" => a.checked_neg(),
                "incrementExact" => a.checked_add(1),
                _ => a.checked_sub(1),
            };
            r.map_or_else(|| refuse(Reason::Throws, "overflow"), ok_long)
        }
        ("toIntExact", _) => {
            let a = long(args, 0)?;
            i32::try_from(a).map_or_else(|_| refuse(Reason::Throws, "overflow"), ok_int)
        }
        ("multiplyHigh", _) => {
            let p = i128::from(long(args, 0)?) * i128::from(long(args, 1)?);
            ok_long((p >> 64) as i64)
        }
        ("multiplyFull", _) => ok_long(i64::from(int(args, 0)?) * i64::from(int(args, 1)?)),
        ("scalb", "(DI)D") => d(scalb_f64(double(args, 0)?, int(args, 1)?)),
        ("scalb", "(FI)F") => f(scalb_f32(float(args, 0)?, int(args, 1)?)),
        ("getExponent", "(D)I") => ok_int(exponent_f64(double(args, 0)?)),
        ("getExponent", "(F)I") => ok_int(exponent_f32(float(args, 0)?)),
        ("ulp", "(D)D") => d(ulp_f64(double(args, 0)?)),
        ("ulp", "(F)F") => f(ulp_f32(float(args, 0)?)),
        ("nextUp", "(D)D") => d(next_after_f64(double(args, 0)?, f64::INFINITY)),
        ("nextUp", "(F)F") => f(next_after_f32(float(args, 0)?, f64::INFINITY)),
        ("nextDown", "(D)D") => d(next_after_f64(double(args, 0)?, f64::NEG_INFINITY)),
        ("nextDown", "(F)F") => f(next_after_f32(float(args, 0)?, f64::NEG_INFINITY)),
        ("nextAfter", "(DD)D") => d(next_after_f64(double(args, 0)?, double(args, 1)?)),
        ("nextAfter", "(FD)F") => f(next_after_f32(float(args, 0)?, double(args, 1)?)),
        ("fma", "(DDD)D") => d(double(args, 0)?.mul_add(double(args, 1)?, double(args, 2)?)),
        ("fma", "(FFF)F") => f(float(args, 0)?.mul_add(float(args, 1)?, float(args, 2)?)),
        ("IEEEremainder", _) => d(ieee_remainder(double(args, 0)?, double(args, 1)?)),
        ("pow", _) => match exact_pow(double(args, 0)?, double(args, 1)?) {
            Some(r) => d(r),
            None => refuse(Reason::HelperAbsent, "Math.pow"),
        },
        _ => refuse(Reason::Unmodelled, "Math member"),
    }
}

/// `Math.min`/`Math.max` of doubles: NaN if either is NaN, `-0.0 < 0.0`.
fn java_min_max(a: f64, b: f64, min: bool) -> f64 {
    if a.is_nan() || b.is_nan() {
        return f64::NAN;
    }
    if a == 0.0 && b == 0.0 {
        let neg = if min {
            a.is_sign_negative() || b.is_sign_negative()
        } else {
            a.is_sign_negative() && b.is_sign_negative()
        };
        return if neg { -0.0 } else { 0.0 };
    }
    if min { a.min(b) } else { a.max(b) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_follows_jdk7_and_the_harmony_difference_is_known() {
        assert_eq!(round_double(0.499_999_999_999_999_94), 0);
        assert_eq!(harmony_round_double(0.499_999_999_999_999_94), 1);
        assert_eq!(round_double(-2.5), -2);
        assert_eq!(round_double(2.5), 3);
        assert_eq!(round_double(f64::NAN), 0);
        assert_eq!(round_double(1e300), i64::MAX);
        let odd = 4_503_599_627_370_497.0; // 2^52 + 1
        assert_eq!(round_double(odd), 4_503_599_627_370_497);
        assert_eq!(harmony_round_double(odd), 4_503_599_627_370_498);
        assert_eq!(round_float(0.5), 1);
        assert_eq!(round_float(-0.5), 0);
        assert_eq!(round_float(f32::MAX), i32::MAX);
    }

    #[test]
    fn exact_operations_follow_their_specification() {
        assert_eq!(scalb_f64(1.0, 3), 8.0);
        assert_eq!(scalb_f64(1.0, -1074), f64::from_bits(1));
        assert_eq!(scalb_f64(1.0, -1075), 0.0, "ties to even");
        assert_eq!(
            scalb_f64(3.0, -1075),
            f64::from_bits(2),
            "1.5 ulp rounds to 2"
        );
        assert_eq!(scalb_f64(f64::from_bits(1), 1074), 1.0);
        assert_eq!(scalb_f64(1.0, 1024), f64::INFINITY);
        assert_eq!(scalb_f32(1.0, -149), f32::from_bits(1));
        assert_eq!(exponent_f64(0.0), -1023);
        assert_eq!(exponent_f64(f64::INFINITY), 1024);
        assert_eq!(ulp_f64(1.0), f64::EPSILON);
        assert_eq!(ulp_f64(0.0), f64::from_bits(1));
        assert_eq!(ulp_f64(f64::MAX), 2f64.powi(971));
        assert_eq!(ulp_f32(1.0), f32::EPSILON);
        assert_eq!(next_after_f64(1.0, 2.0), 1.0 + f64::EPSILON);
        assert_eq!(next_after_f64(0.0, -1.0), -f64::from_bits(1));
        assert_eq!(next_after_f64(-0.0, 0.0), 0.0);
        assert_eq!(ieee_remainder(5.0, 2.0), 1.0);
        assert_eq!(ieee_remainder(7.0, 2.0), -1.0);
        assert_eq!(ieee_remainder(-7.0, 2.0), 1.0);
        assert!(ieee_remainder(1.0, 0.0).is_nan());
        assert_eq!(ieee_remainder(3.0, f64::INFINITY), 3.0);
        assert_eq!(exact_pow(2.0, 10.0), Some(1024.0));
        assert_eq!(exact_pow(-3.0, 3.0), Some(-27.0));
        assert_eq!(exact_pow(2.0, -2.0), Some(0.25));
        assert_eq!(exact_pow(3.0, -1.0), None);
        assert_eq!(exact_pow(10.0, 30.0), None, "not representable");
        assert_eq!(exact_pow(2.0, 0.5), None);
        assert_eq!(exact_pow(5.0, 0.0), Some(1.0));
        assert_eq!(java_min_max(0.0, -0.0, true).to_bits(), (-0.0f64).to_bits());
        assert_eq!(java_min_max(0.0, -0.0, false).to_bits(), 0.0f64.to_bits());
    }
}
