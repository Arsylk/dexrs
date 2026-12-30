//! `Float.parseFloat` and `Double.parseDouble` by Java's grammar (`FloatingDecimal`'s:
//! leading and trailing whitespace, optional sign, `Infinity`, `NaN`, hex floats,
//! `f`/`F`/`d`/`D` suffixes, correct rounding; `docs/DEOBF.md` §3.2), and the bit
//! conversions of `Float` and `Double`. Rust's `str::parse::<f64>` is not that grammar (it
//! accepts `inf` and `nan` in any case and rejects `1d`): this module checks the grammar
//! itself and hands Rust's correctly rounded decimal conversion only a validated decimal.
//! Floating-point to decimal conversion is never folded (§3.6 P14); [`decimal_member`] and
//! [`decimal_text`] do it for the sandbox.

#![allow(
    clippy::float_cmp,
    clippy::cast_precision_loss,
    clippy::many_single_char_names,
    reason = "IEEE 754 arithmetic as the JLS defines it: exact comparisons and the JLS conversions are the point"
)]

use super::{Host, JdkMember, arg, boxed, int, long, ok_bool, ok_int, ok_long, string};
use crate::refusal::{EvalResult, Reason, Refusal, refuse};
use crate::value::{BoxKind, EvalValue, Obj};

type R = EvalResult<Option<EvalValue>>;

/// The result width of a parse.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Width {
    /// `float`.
    Single,
    /// `double`.
    Double,
}

/// Parses `s` by Java's floating-point grammar into the bits of a `float` (as the low 32
/// bits) or a `double`; `None` where Java throws `NumberFormatException`.
pub(crate) fn parse(s: &[u16], width: Width) -> Option<u64> {
    let start = s.iter().position(|&c| c > 0x20)?;
    let end = s.iter().rposition(|&c| c > 0x20)? + 1;
    let t = s.get(start..end)?;
    if t.iter().any(|&c| c >= 0x80) {
        return None;
    }
    let t: Vec<u8> = t.iter().map(|&c| c as u8).collect();
    let (neg, body) = match t.first()? {
        b'-' => (true, t.get(1..)?),
        b'+' => (false, t.get(1..)?),
        _ => (false, &t[..]),
    };
    let special = |v32: f32, v64: f64| -> u64 {
        match width {
            Width::Single => u64::from((if neg { -v32 } else { v32 }).to_bits()),
            Width::Double => (if neg { -v64 } else { v64 }).to_bits(),
        }
    };
    if body == b"NaN" {
        return Some(match width {
            Width::Single => u64::from(f32::NAN.to_bits()),
            Width::Double => f64::NAN.to_bits(),
        });
    }
    if body == b"Infinity" {
        return Some(special(f32::INFINITY, f64::INFINITY));
    }
    let body = match body.last()? {
        b'f' | b'F' | b'd' | b'D' => body.get(..body.len() - 1)?,
        _ => body,
    };
    if let [b'0', b'x' | b'X', rest @ ..] = body {
        return hex(rest, neg, width);
    }
    decimal(body, neg, width)
}

/// A decimal literal: digits with at most one `.`, at least one digit, an optional
/// exponent with at least one digit.
fn decimal(body: &[u8], neg: bool, width: Width) -> Option<u64> {
    let (mantissa, exp) = match body.iter().position(|&c| c == b'e' || c == b'E') {
        Some(p) => (body.get(..p)?, Some(body.get(p + 1..)?)),
        None => (body, None),
    };
    let dots = mantissa.split(|&c| c == b'.').count() - 1;
    let digits = mantissa.iter().filter(|c| c.is_ascii_digit()).count();
    if dots > 1 || digits == 0 || digits + dots != mantissa.len() {
        return None;
    }
    if let Some(e) = exp {
        let e = match e.first() {
            Some(b'+' | b'-') => e.get(1..)?,
            _ => e,
        };
        if e.is_empty() || !e.iter().all(u8::is_ascii_digit) {
            return None;
        }
    }
    let mut text = String::with_capacity(body.len() + 1);
    if neg {
        text.push('-');
    }
    text.push_str(std::str::from_utf8(body).ok()?);
    Some(match width {
        Width::Single => u64::from(text.parse::<f32>().ok()?.to_bits()),
        Width::Double => text.parse::<f64>().ok()?.to_bits(),
    })
}

/// A hexadecimal literal after `0x`: hex digits with at most one `.` (at least one digit),
/// then `p` or `P` and a signed decimal exponent; rounded to nearest even.
fn hex(body: &[u8], neg: bool, width: Width) -> Option<u64> {
    let p = body.iter().position(|&c| c == b'p' || c == b'P')?;
    let (mantissa, exp) = (body.get(..p)?, body.get(p + 1..)?);
    let (exp_neg, exp_digits) = match exp.first()? {
        b'-' => (true, exp.get(1..)?),
        b'+' => (false, exp.get(1..)?),
        _ => (false, exp),
    };
    if exp_digits.is_empty() || !exp_digits.iter().all(u8::is_ascii_digit) {
        return None;
    }
    let dots = mantissa.split(|&c| c == b'.').count() - 1;
    let hexes = mantissa.iter().filter(|c| c.is_ascii_hexdigit()).count();
    if dots > 1 || hexes == 0 || hexes + dots != mantissa.len() {
        return None;
    }
    // The binary exponent, saturated: anything past +-100000 is far outside every format.
    let mut e: i64 = 0;
    for &d in exp_digits {
        e = (e * 10 + i64::from(d - b'0')).min(1_000_000);
    }
    if exp_neg {
        e = -e;
    }
    // The significand: the first 64 significant bits, the rest folded into a sticky bit.
    let mut sig: u64 = 0;
    let mut sticky = false;
    let mut shift: i64 = 0; // binary exponent adjustment for dropped and fraction digits
    let mut seen_dot = false;
    let mut nonzero = false;
    for &c in mantissa {
        if c == b'.' {
            seen_dot = true;
            continue;
        }
        let d = u64::from((c as char).to_digit(16)?);
        if seen_dot {
            shift -= 4;
        }
        if !nonzero && d == 0 {
            continue;
        }
        nonzero = true;
        if sig >> 60 == 0 {
            sig = (sig << 4) | d;
        } else {
            sticky |= d != 0;
            shift += 4;
        }
    }
    let zero = |n: bool| -> u64 {
        match width {
            Width::Single => u64::from((if n { -0.0f32 } else { 0.0f32 }).to_bits()),
            Width::Double => (if n { -0.0f64 } else { 0.0f64 }).to_bits(),
        }
    };
    if sig == 0 {
        return Some(zero(neg));
    }
    let (p, emin, emax) = match width {
        Width::Single => (24u32, -126i64, 127i64),
        Width::Double => (53u32, -1022i64, 1023i64),
    };
    let sign_bit: u64 = if neg {
        1 << (p + if p == 24 { 7 } else { 10 })
    } else {
        0
    };
    // value = sig * 2^(e + shift); normalise so the leading bit is bit 63, whose exponent
    // is `big`.
    let lz = sig.leading_zeros();
    let sig = sig << lz;
    let big = e + shift + 63 - i64::from(lz);
    let half = 1u64 << 63;
    // Rounds `m` up when the dropped bits `r` (aligned at the top) are above half, or half
    // with the sticky bit or an odd `m`.
    let rounds_up = |m: u64, r: u64| r > half || (r == half && (sticky || m & 1 == 1));
    if big >= emin {
        let mut m = sig >> (64 - p);
        let r = sig << p;
        let mut big = big;
        if rounds_up(m, r) {
            m += 1;
            if m == 1 << p {
                m >>= 1;
                big += 1;
            }
        }
        if big > emax {
            return Some(sign_bit | infinity_bits(width));
        }
        let biased = (big + emax) as u64;
        return Some(sign_bit | (biased << (p - 1)) | (m & ((1 << (p - 1)) - 1)));
    }
    // Subnormal: `k` bits of the significand fit above the smallest subnormal's unit.
    let k = i64::from(p) - (emin - big);
    if k >= 1 {
        let k = k as u32;
        let mut m = sig >> (64 - k);
        let r = sig << k;
        if rounds_up(m, r) {
            m += 1; // a carry to 1 << (p - 1) is the smallest normal's encoding
        }
        return Some(sign_bit | m);
    }
    if k == 0 && (sig > half || (sig == half && sticky)) {
        return Some(sign_bit | 1);
    }
    Some(sign_bit)
}

/// The bits of positive infinity of the width.
fn infinity_bits(width: Width) -> u64 {
    match width {
        Width::Single => u64::from(f32::INFINITY.to_bits()),
        Width::Double => f64::INFINITY.to_bits(),
    }
}

/// The `Float` and `Double` members whose home is Rust.
pub(crate) fn float_member(host: &mut dyn Host, m: &JdkMember, args: &[EvalValue]) -> R {
    let single = m.class == "Ljava/lang/Float;";
    let width = if single { Width::Single } else { Width::Double };
    let d = m.descriptor;
    match m.name {
        "parseFloat" | "parseDouble" | "valueOf" if d.starts_with("(Ljava/lang/String;") => {
            if host.opts().min_sdk < crate::platform::PARSE_FLOAT_FROM {
                return refuse(Reason::Platform, "parse floating point");
            }
            let s = string(host, args, 0)?;
            let bits =
                parse(&s, width).ok_or(Refusal::new(Reason::Throws, "NumberFormatException"))?;
            if m.name == "valueOf" {
                let kind = if single {
                    BoxKind::Float
                } else {
                    BoxKind::Double
                };
                let bits = if single {
                    i64::from(bits as u32)
                } else {
                    bits as i64
                };
                return host
                    .heap_mut()
                    .alloc(Obj::Boxed(kind, bits))
                    .map(|id| Some(EvalValue::Ref(id)));
            }
            Ok(Some(if single {
                EvalValue::I32(bits as u32 as i32)
            } else {
                EvalValue::I64(bits as i64)
            }))
        }
        "valueOf" => {
            let (kind, bits) = if single {
                (BoxKind::Float, i64::from(int(args, 0)? as u32))
            } else {
                (BoxKind::Double, long(args, 0)?)
            };
            host.heap_mut()
                .alloc(Obj::Boxed(kind, bits))
                .map(|id| Some(EvalValue::Ref(id)))
        }
        "floatToIntBits" => {
            let b = int(args, 0)?;
            ok_int(if f32::from_bits(b as u32).is_nan() {
                0x7fc0_0000
            } else {
                b
            })
        }
        "doubleToLongBits" => {
            let b = long(args, 0)?;
            ok_long(if f64::from_bits(b as u64).is_nan() {
                0x7ff8_0000_0000_0000
            } else {
                b
            })
        }
        "floatToRawIntBits" => {
            let b = int(args, 0)?;
            if f32::from_bits(b as u32).is_nan() {
                return refuse(Reason::NanBits, "floatToRawIntBits");
            }
            ok_int(b)
        }
        "doubleToRawLongBits" => {
            let b = long(args, 0)?;
            if f64::from_bits(b as u64).is_nan() {
                return refuse(Reason::NanBits, "doubleToRawLongBits");
            }
            ok_long(b)
        }
        "intBitsToFloat" => {
            let b = int(args, 0)?;
            if f32::from_bits(b as u32).is_nan() {
                // ART canonicalises nothing here, but the value carries NaN bits a later
                // computation may expose: keep it, as a constant NaN of these bits.
                return ok_int(b);
            }
            ok_int(b)
        }
        "longBitsToDouble" => ok_long(long(args, 0)?),
        "isNaN" if d.starts_with("()") => {
            let (_, bits) = boxed(host, arg(args, 0)?)?;
            ok_bool(if single {
                f32::from_bits(bits as u32).is_nan()
            } else {
                f64::from_bits(bits as u64).is_nan()
            })
        }
        "isNaN" => ok_bool(if single {
            f32::from_bits(int(args, 0)? as u32).is_nan()
        } else {
            f64::from_bits(long(args, 0)? as u64).is_nan()
        }),
        "isInfinite" => ok_bool(if single {
            f32::from_bits(int(args, 0)? as u32).is_infinite()
        } else {
            f64::from_bits(long(args, 0)? as u64).is_infinite()
        }),
        "isFinite" => ok_bool(if single {
            f32::from_bits(int(args, 0)? as u32).is_finite()
        } else {
            f64::from_bits(long(args, 0)? as u64).is_finite()
        }),
        "compare" => {
            if single {
                let (a, b) = (
                    f32::from_bits(int(args, 0)? as u32),
                    f32::from_bits(int(args, 1)? as u32),
                );
                ok_int(java_compare(
                    f64::from(a),
                    f64::from(b),
                    a.to_bits() == b.to_bits(),
                ))
            } else {
                let (a, b) = (
                    f64::from_bits(long(args, 0)? as u64),
                    f64::from_bits(long(args, 1)? as u64),
                );
                ok_int(java_compare(a, b, a.to_bits() == b.to_bits()))
            }
        }
        "floatValue" | "doubleValue" | "intValue" | "longValue" => {
            let (kind, bits) = boxed(host, arg(args, 0)?)?;
            let v = match kind {
                BoxKind::Float => f64::from(f32::from_bits(bits as u32)),
                BoxKind::Double => f64::from_bits(bits as u64),
                _ => return refuse(Reason::Unmodelled, "not a floating box"),
            };
            Ok(Some(match m.name {
                "floatValue" => EvalValue::float(crate::eval::arith::canon_f32(v as f32)),
                "doubleValue" => EvalValue::double(crate::eval::arith::canon_f64(v)),
                "intValue" => EvalValue::I32(crate::eval::arith::d2i(v)),
                _ => EvalValue::I64(crate::eval::arith::d2l(v)),
            }))
        }
        "toString" | "toHexString" => refuse(Reason::Platform, "floating-point to decimal"),
        _ => refuse(Reason::Unmodelled, "Float/Double member"),
    }
}

/// The text of a `float` or `double` in the sandbox: the shortest decimal that reads back as the
/// same value, laid out as `Double.toString` says. Android's own digits may differ (§3.6 P14).
pub(crate) fn decimal_text(single: bool, bits: i64) -> String {
    let (short, two) = if single {
        let v = f32::from_bits(bits as u32);
        (format!("{v:e}"), format!("{v:.1e}"))
    } else {
        let v = f64::from_bits(bits as u64);
        (format!("{v:e}"), format!("{v:.1e}"))
    };
    let reads_back = |text: &str| {
        if single {
            text.parse::<f32>()
                .is_ok_and(|v| v.to_bits() == bits as u32)
        } else {
            text.parse::<f64>()
                .is_ok_and(|v| v.to_bits() == bits as u64)
        }
    };
    // Java prints two digits at least, and then the closest two: `4.9E-324`, not `5.0E-324`.
    let text = if !short.contains('.') && reads_back(&two) {
        two
    } else {
        short
    };
    let (sign, text) = match text.strip_prefix('-') {
        Some(rest) => ("-", rest),
        None => ("", &*text),
    };
    let parts = text
        .split_once('e')
        .and_then(|(m, e)| Some((m, e.parse::<i32>().ok()?)));
    let Some((mantissa, exp)) = parts else {
        // Rust writes `inf` and `NaN`.
        return match text {
            "inf" => format!("{sign}Infinity"),
            _ => "NaN".to_owned(),
        };
    };
    let (first, rest) = mantissa.split_once('.').unwrap_or((mantissa, ""));
    let rest = rest.trim_end_matches('0');
    let or_zero = |s: &str| if s.is_empty() { "0" } else { s }.to_owned();
    match usize::try_from(exp) {
        Ok(0..=6) => {
            let at = exp as usize;
            let digits = format!("{rest:0<at$}");
            let (whole, fraction) = digits.split_at(at);
            format!("{sign}{first}{whole}.{}", or_zero(fraction))
        }
        Err(_) if exp >= -3 => {
            let zeros = "0".repeat(exp.unsigned_abs() as usize - 1);
            format!("{sign}0.{zeros}{first}{rest}")
        }
        _ => format!("{sign}{first}.{}E{exp}", or_zero(rest)),
    }
}

/// The members that write a `float` or `double` as decimal text, in the sandbox only: their
/// rows have no home, so that no exact fold reaches them (§3.6 P14). `None` for any other row.
pub(crate) fn decimal_member(host: &mut dyn Host, m: &JdkMember, args: &[EvalValue]) -> Option<R> {
    let single = match (m.class, m.name, m.descriptor) {
        ("Ljava/lang/Float;" | "Ljava/lang/Double;", "toString", "()Ljava/lang/String;") => {
            return Some((|| {
                let text = super::to_string(host, arg(args, 0)?)?;
                super::new_string(host, text)
            })());
        }
        ("Ljava/lang/Float;", "toString", _)
        | ("Ljava/lang/String;", "valueOf", "(F)Ljava/lang/String;") => true,
        ("Ljava/lang/Double;", "toString", _)
        | ("Ljava/lang/String;", "valueOf", "(D)Ljava/lang/String;") => false,
        ("Ljava/lang/StringBuilder;" | "Ljava/lang/StringBuffer;", "append" | "insert", _) => {
            return Some(super::strings::builder_member(host, m, args));
        }
        _ => return None,
    };
    Some((|| {
        let bits = if single {
            i64::from(int(args, 0)?)
        } else {
            long(args, 0)?
        };
        super::new_string(host, super::utf16(&decimal_text(single, bits)))
    })())
}

/// `Float.compare`/`Double.compare`: `-0.0 < 0.0`, NaN above everything and equal to
/// itself.
fn java_compare(a: f64, b: f64, same_bits: bool) -> i32 {
    if a < b {
        return -1;
    }
    if a > b {
        return 1;
    }
    if same_bits {
        return 0;
    }
    match (a.is_nan(), b.is_nan()) {
        (true, true) => 0,
        (true, false) => 1,
        (false, true) => -1,
        _ => {
            // -0.0 vs 0.0
            if a.is_sign_negative() && !b.is_sign_negative() {
                -1
            } else {
                i32::from(!a.is_sign_negative() && b.is_sign_negative())
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(s: &str) -> Option<f64> {
        parse(&s.encode_utf16().collect::<Vec<_>>(), Width::Double).map(f64::from_bits)
    }

    fn f(s: &str) -> Option<f32> {
        parse(&s.encode_utf16().collect::<Vec<_>>(), Width::Single)
            .map(|b| f32::from_bits(b as u32))
    }

    #[test]
    fn the_java_grammar_is_followed() {
        assert_eq!(d("1.5"), Some(1.5));
        assert_eq!(d("  -1.5e3d\t"), Some(-1500.0));
        assert_eq!(d("1."), Some(1.0));
        assert_eq!(d(".5F"), Some(0.5));
        assert_eq!(d("+Infinity"), Some(f64::INFINITY));
        assert!(d("NaN").unwrap().is_nan());
        assert_eq!(d("0x1p4"), Some(16.0));
        assert_eq!(d("0X1.8P-1"), Some(0.75));
        assert_eq!(d("-0x.8p1d"), Some(-1.0));
        assert_eq!(d("1e99999999999"), Some(f64::INFINITY));
        assert_eq!(d("1e-99999999999"), Some(0.0));
        assert_eq!(f("3.4028236e38"), Some(f32::INFINITY));
        assert_eq!(f("1.1"), Some(1.1f32));
        assert_eq!(f("0x1.fffffep127"), Some(f32::MAX));
        assert_eq!(d("0x1p-1074"), Some(f64::from_bits(1)));
        assert_eq!(
            d("0x1p-1075"),
            Some(0.0),
            "half the smallest subnormal rounds to even 0"
        );
        assert_eq!(d("0x1.1p-1075"), Some(f64::from_bits(1)));
        assert_eq!(d("0x1.fffffffffffff8p0"), Some(2.0));
        for bad in [
            "",
            "inf",
            "nan",
            "Infinityd",
            "1e",
            "e5",
            ".",
            "1.2.3",
            "0x1",
            "0xp1",
            "1 2",
            "--1",
            "0x1.8",
        ] {
            assert_eq!(d(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn decimal_text_has_javas_layout() {
        let f = |v: f32| decimal_text(true, i64::from(v.to_bits()));
        let d = |v: f64| decimal_text(false, v.to_bits() as i64);
        for (v, text) in [
            (0.0, "0.0"),
            (-0.0, "-0.0"),
            (1.0, "1.0"),
            (-20.5, "-20.5"),
            (0.1, "0.1"),
            (0.001, "0.001"),
            (0.000_999, "9.99E-4"),
            (9_999_999.0, "9999999.0"),
            (1.0e7, "1.0E7"),
            (16_777_216.0, "1.6777216E7"),
            (f32::MAX, "3.4028235E38"),
            (f32::from_bits(1), "1.4E-45"),
            (f32::NEG_INFINITY, "-Infinity"),
            (f32::NAN, "NaN"),
        ] {
            assert_eq!(f(v), text);
        }
        assert_eq!(d(f64::from(0.1f32)), "0.10000000149011612");
        assert_eq!(d(300.0), "300.0");
        assert_eq!(d(1.0e23), "1.0E23");
        assert_eq!(d(f64::from_bits(1)), "4.9E-324");
        assert_eq!(d(f64::MIN_POSITIVE), "2.2250738585072014E-308");
    }

    #[test]
    fn compare_orders_zeros_and_nans() {
        assert_eq!(java_compare(-0.0, 0.0, false), -1);
        assert_eq!(java_compare(f64::NAN, 1.0, false), 1);
        assert_eq!(java_compare(f64::NAN, f64::NAN, false), 0);
        assert_eq!(java_compare(1.0, 2.0, false), -1);
    }
}
