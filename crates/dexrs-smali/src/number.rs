//! Floating-point text as Java writes it, and the heuristics baksmali uses
//! to decide whether a literal deserves a float or double comment.
//!
//! [`write_java_double`] and [`write_java_float`] produce
//! `Double.toString` and `Float.toString` of Java 19 and later: the
//! shortest decimal that rounds back to the value (with a second digit
//! when one digit is not the closest such decimal of at most two digits),
//! in plain notation for `10^-3 <= |v| < 10^7` and as `d.dddE±n`
//! otherwise, `NaN`, `Infinity` and `-Infinity`. The digits come from
//! Rust's shortest round-trip formatting, which picks the same decimal.
//!
//! [`is_likely_float`] and [`is_likely_double`] are dexlib2's
//! `NumberUtils`: a bit pattern is likely a floating-point constant when its
//! value in `DecimalFormat("0.####################E0")` notation, with a run
//! of `000` or `999` in the fraction cut off, is shorter than the integer
//! in the same notation.

use std::fmt::{self, Write as _};

/// A fixed-size text buffer, for formatting a number without allocating.
struct Buf<const N: usize> {
    bytes: [u8; N],
    len: usize,
}

impl<const N: usize> Buf<N> {
    const fn new() -> Self {
        Self {
            bytes: [0; N],
            len: 0,
        }
    }

    fn as_str(&self) -> &str {
        std::str::from_utf8(self.bytes.get(..self.len).unwrap_or_default()).unwrap_or_default()
    }
}

impl<const N: usize> fmt::Write for Buf<N> {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        let end = self.len.checked_add(s.len()).ok_or(fmt::Error)?;
        let dst = self.bytes.get_mut(self.len..end).ok_or(fmt::Error)?;
        dst.copy_from_slice(s.as_bytes());
        self.len = end;
        Ok(())
    }
}

/// The decimal Java picks for a finite, non-zero magnitude: its significant
/// digits (no leading or trailing zeros) and the exponent of the first one.
struct Decimal {
    digits: Buf<24>,
    exp: i32,
}

/// Splits Rust's `{:e}` text, `d.ddde-n`, into digits and exponent.
fn split_sci(text: &str) -> Option<Decimal> {
    let (mantissa, exp) = text.split_once('e')?;
    let exp: i32 = exp.parse().ok()?;
    let mut digits = Buf::new();
    for c in mantissa.chars().filter(char::is_ascii_digit) {
        digits.write_char(c).ok()?;
    }
    Some(Decimal { digits, exp })
}

/// The value types the formatting is generic over.
trait JavaFloat: Copy + fmt::LowerExp + std::str::FromStr + PartialEq {}
impl JavaFloat for f32 {}
impl JavaFloat for f64 {}

/// The decimal of `v` (finite, positive) by Java's rule: the shortest that
/// rounds to `v`, the closest to `v` among those and the one with the even
/// last digit when two are equally close, except that among decimals of
/// one or two digits the closest is taken.
fn java_decimal<T: JavaFloat>(v: T) -> Option<Decimal> {
    let mut text: Buf<40> = Buf::new();
    write!(text, "{v:e}").ok()?;
    let shortest = split_sci(text.as_str())?;
    if shortest.digits.len != 1 {
        return Some(break_tie(v, shortest));
    }
    let mut two: Buf<40> = Buf::new();
    write!(two, "{v:.1e}").ok()?;
    let candidate = split_sci(two.as_str())?;
    let second_is_zero = candidate.digits.as_str().as_bytes().get(1) == Some(&b'0');
    if second_is_zero || two.as_str().parse::<T>().ok() != Some(v) {
        return Some(shortest);
    }
    Some(candidate)
}

/// Writes `digits` with the last one replaced by `last`, as `d.ddde<exp>`.
fn with_last<const N: usize>(out: &mut Buf<N>, digits: &[u8], last: u8, exp: i32) -> fmt::Result {
    for (i, &d) in digits.iter().enumerate() {
        if i == 1 {
            out.write_char('.')?;
        }
        out.write_char(char::from(if i + 1 == digits.len() { last } else { d }))?;
    }
    write!(out, "e{exp}")
}

/// Java takes the decimal whose last digit is even when two shortest
/// decimals are exactly equally close to `v`; Rust's shortest formatting
/// may take the other one. A tie needs `v` to be exactly the midpoint of
/// the two, so the exact expansion of `v` is only computed when the last
/// digit is odd, a neighbour also rounds to `v` and `v` rounded to one more
/// digit is that midpoint.
fn break_tie<T: JavaFloat>(v: T, d: Decimal) -> Decimal {
    let digits = d.digits.as_str().as_bytes();
    let n = digits.len();
    let Some(&last) = digits.last() else {
        return d;
    };
    if (last - b'0') % 2 == 0 || n < 2 {
        return d;
    }
    for neighbour in [last - 1, last + 1] {
        // A neighbour ending in 0 or carrying would be a shorter decimal.
        if !(b'1'..=b'9').contains(&neighbour) {
            continue;
        }
        let mut cand: Buf<40> = Buf::new();
        if with_last(&mut cand, digits, neighbour, d.exp).is_err()
            || cand.as_str().parse::<T>().ok() != Some(v)
        {
            continue;
        }
        // The midpoint: the lower of the two followed by a 5.
        let lower = last.min(neighbour);
        let mut rounded: Buf<48> = Buf::new();
        if write!(rounded, "{v:.n$e}").is_err() {
            continue;
        }
        let Some(r) = split_sci(rounded.as_str()) else {
            continue;
        };
        let r = r.digits.as_str().as_bytes();
        let is_midpoint = r.len() == n + 1
            && r.get(..n - 1) == digits.get(..n - 1)
            && r.get(n - 1) == Some(&lower)
            && r.get(n) == Some(&b'5');
        if !is_midpoint {
            continue;
        }
        // The exact expansion of a float or double has fewer than 800
        // significant digits; nothing but zeros may follow the 5.
        let exact = format!("{v:.prec$e}", prec = n + 800);
        let tail = exact.split_once('e').map_or("", |(m, _)| m);
        let exact_digits: Vec<u8> = tail.bytes().filter(u8::is_ascii_digit).collect();
        if exact_digits
            .get(n + 1..)
            .is_some_and(|rest| rest.iter().all(|&b| b == b'0'))
        {
            let mut out = Buf::new();
            for &b in digits.get(..n - 1).unwrap_or_default() {
                let _ = out.write_char(char::from(b));
            }
            let _ = out.write_char(char::from(neighbour));
            return Decimal {
                digits: out,
                exp: d.exp,
            };
        }
    }
    d
}

/// Writes `digits` × 10^`exp` (`exp` of the first digit) the way
/// `Double.toString` does.
fn write_decimal(out: &mut dyn fmt::Write, d: &Decimal) -> fmt::Result {
    let digits = d.digits.as_str();
    let (first, rest) = digits.split_at(1.min(digits.len()));
    if (-3..7).contains(&d.exp) {
        if d.exp >= 0 {
            let int_len = d.exp as usize + 1;
            if digits.len() <= int_len {
                out.write_str(digits)?;
                for _ in digits.len()..int_len {
                    out.write_char('0')?;
                }
                out.write_str(".0")
            } else {
                let (int_part, frac) = digits.split_at(int_len);
                write!(out, "{int_part}.{frac}")
            }
        } else {
            out.write_str("0.")?;
            for _ in 0..(-d.exp - 1) {
                out.write_char('0')?;
            }
            out.write_str(digits)
        }
    } else {
        let rest = if rest.is_empty() { "0" } else { rest };
        write!(out, "{first}.{rest}E{}", d.exp)
    }
}

/// Writes `Double.toString(v)`.
pub(crate) fn write_java_double(out: &mut dyn fmt::Write, v: f64) -> fmt::Result {
    if v.is_nan() {
        return out.write_str("NaN");
    }
    if v.is_sign_negative() {
        out.write_char('-')?;
    }
    let a = v.abs();
    if a.is_infinite() {
        return out.write_str("Infinity");
    }
    if a == 0.0 {
        return out.write_str("0.0");
    }
    match java_decimal(a) {
        Some(d) => write_decimal(out, &d),
        None => Err(fmt::Error),
    }
}

/// Writes `Float.toString(v)`.
pub(crate) fn write_java_float(out: &mut dyn fmt::Write, v: f32) -> fmt::Result {
    if v.is_nan() {
        return out.write_str("NaN");
    }
    if v.is_sign_negative() {
        out.write_char('-')?;
    }
    let a = v.abs();
    if a.is_infinite() {
        return out.write_str("Infinity");
    }
    if a == 0.0 {
        return out.write_str("0.0");
    }
    match java_decimal(a) {
        Some(d) => write_decimal(out, &d),
        None => Err(fmt::Error),
    }
}

/// How many characters `DecimalFormat("0.####################E0")` writes
/// for a mantissa of `digits` (no leading or trailing zeros) with exponent
/// `exp`, after `NumberUtils` cut a `000` or `999` run off the fraction
/// when `truncate` is set.
fn sci_len(negative: bool, digits: &str, exp: i32, truncate: bool) -> usize {
    let frac = digits.get(1..).unwrap_or_default();
    let frac_len = if truncate {
        frac.find("000")
            .or_else(|| frac.find("999"))
            .unwrap_or(frac.len())
    } else {
        frac.len()
    };
    // The decimal point stays when a run is cut off right after it.
    let point = !frac.is_empty();
    let mut exp_text: Buf<8> = Buf::new();
    let _ = write!(exp_text, "{exp}");
    usize::from(negative) + 1 + usize::from(point) + frac_len + 1 + exp_text.len
}

/// The length of the integer `v` in the notation, uncut.
fn long_len(v: i64) -> usize {
    if v == 0 {
        return 3; // "0E0"
    }
    let mut text: Buf<24> = Buf::new();
    let _ = write!(text, "{}", v.unsigned_abs());
    let all = text.as_str();
    let digits = all.trim_end_matches('0');
    let exp = i32::try_from(all.len()).unwrap_or(0) - 1;
    sci_len(v < 0, digits, exp, false)
}

/// 2^63, the end of `long`.
const TWO_POW_63: f64 = 9.223_372_036_854_776e18;

/// The digits `DecimalFormat` gets from the JDK's `FloatingDecimal` for an
/// integer-valued double of magnitude 1 to 2^63, which it does not write
/// as the shortest decimal: the integer itself, with the low digits beyond
/// a double's precision rounded off (half up) from 2^56 on.
fn long_digits(a: f64) -> Option<Decimal> {
    if !(1.0..TWO_POW_63).contains(&a) || a.fract() != 0.0 {
        return None;
    }
    let bin_exp = ((a.to_bits() >> 52) & 0x7ff) as i32 - 1023;
    // FloatingDecimal's insignificantDigitsForPow2(binExp - 53 - 1): the
    // number of decimal digits of 2^p, less one, for 1 < p < 64.
    let p = bin_exp - 54;
    let insignificant = if bin_exp > 53 && p > 1 {
        let mut digits = 0u32;
        let mut x = 1u64 << p;
        while x >= 10 {
            x /= 10;
            digits += 1;
        }
        digits
    } else {
        0
    };
    let mut value = a as u64;
    if insignificant > 0 {
        let pow10 = 10u64.pow(insignificant);
        let residue = value % pow10;
        value /= pow10;
        if residue >= pow10 / 2 {
            value += 1;
        }
    }
    let mut all: Buf<24> = Buf::new();
    write!(all, "{value}").ok()?;
    let text = all.as_str();
    let mut digits = Buf::new();
    digits.write_str(text.trim_end_matches('0')).ok()?;
    let exp = i32::try_from(text.len()).ok()? - 1 + i32::try_from(insignificant).ok()?;
    Some(Decimal { digits, exp })
}

/// The length of the double `v` (not NaN) in the notation, cut. The digits
/// are those of `FloatingDecimal`, which `DecimalFormat` uses: exact for an
/// integer value (see [`long_digits`]), and otherwise the shortest decimal,
/// which `FloatingDecimal` also produces in all but rare cases.
fn double_len(v: f64) -> usize {
    if v.is_infinite() {
        return 1 + usize::from(v < 0.0); // "∞", "-∞"
    }
    if v == 0.0 {
        return 3 + usize::from(v.is_sign_negative());
    }
    match long_digits(v.abs()).or_else(|| java_decimal(v.abs())) {
        Some(d) => sci_len(v < 0.0, d.digits.as_str(), d.exp, true),
        None => usize::MAX,
    }
}

/// `Float.floatToRawIntBits` of `NaN`, `Float.MAX_VALUE`, `(float)Math.PI`
/// and `(float)Math.E`.
const FLOAT_NAN: i32 = 0x7fc0_0000;
const FLOAT_MAX: i32 = 0x7f7f_ffff;
const FLOAT_PI: i32 = 0x4049_0fdb;
const FLOAT_E: i32 = 0x402d_f854;
/// `Double.doubleToRawLongBits` of `NaN`, `Double.MAX_VALUE`, `Math.PI` and
/// `Math.E`.
const DOUBLE_NAN: i64 = 0x7ff8_0000_0000_0000;
const DOUBLE_MAX: i64 = 0x7fef_ffff_ffff_ffff;
const DOUBLE_PI: i64 = 0x4009_21fb_5444_2d18;
const DOUBLE_E: i64 = 0x4005_bf0a_8b14_5769;

/// dexlib2's `NumberUtils.isLikelyFloat`.
pub(crate) fn is_likely_float(value: i32) -> bool {
    if matches!(value, FLOAT_NAN | FLOAT_MAX | FLOAT_PI | FLOAT_E) {
        return true;
    }
    if value == i32::MAX || value == i32::MIN {
        return false;
    }
    // Leave values that look like resource ids alone.
    let package = value >> 24;
    let kind = (value >> 16) & 0xff;
    let id = value & 0xffff;
    if (package == 0x7f || package == 1) && kind < 0x1f && id < 0xfff {
        return false;
    }
    let f = f32::from_bits(value as u32);
    if f.is_nan() {
        return false;
    }
    double_len(f64::from(f)) < long_len(i64::from(value))
}

/// dexlib2's `NumberUtils.isLikelyDouble`.
pub(crate) fn is_likely_double(value: i64) -> bool {
    if matches!(value, DOUBLE_NAN | DOUBLE_MAX | DOUBLE_PI | DOUBLE_E) {
        return true;
    }
    if value == i64::MAX || value == i64::MIN {
        return false;
    }
    let d = f64::from_bits(value as u64);
    if d.is_nan() {
        return false;
    }
    double_len(d) < long_len(value)
}

/// Writes baksmali's `    # ...` comment for a 32-bit literal that is
/// likely a float, or nothing.
pub(crate) fn write_float_comment(out: &mut dyn fmt::Write, value: i32) -> fmt::Result {
    write_float_comment_with_offset(out, value, None)
}

/// Like [`write_float_comment`], optionally prepending `@0x<hex>` (or emitting
/// `    # @0x<hex>` alone when `value` is not likely a float).
pub(crate) fn write_float_comment_with_offset(
    out: &mut dyn fmt::Write,
    value: i32,
    offset: Option<u32>,
) -> fmt::Result {
    if !is_likely_float(value) {
        if let Some(at) = offset {
            write!(out, "    # @0x{at:x}")?;
        }
        return Ok(());
    }
    match offset {
        Some(at) => write!(out, "    # @0x{at:x}; ")?,
        None => out.write_str("    # ")?,
    }
    let f = f32::from_bits(value as u32);
    if f == f32::INFINITY {
        out.write_str("Float.POSITIVE_INFINITY")
    } else if f == f32::NEG_INFINITY {
        out.write_str("Float.NEGATIVE_INFINITY")
    } else if f.is_nan() {
        out.write_str("Float.NaN")
    } else if f.to_bits() == f32::MAX.to_bits() {
        out.write_str("Float.MAX_VALUE")
    } else if f.to_bits() == FLOAT_PI as u32 {
        out.write_str("(float)Math.PI")
    } else if f.to_bits() == FLOAT_E as u32 {
        out.write_str("(float)Math.E")
    } else {
        write_java_float(out, f)?;
        out.write_char('f')
    }
}

/// Writes baksmali's `    # ...` comment for a 64-bit literal that is
/// likely a double, or nothing.
pub(crate) fn write_double_comment(out: &mut dyn fmt::Write, value: i64) -> fmt::Result {
    write_double_comment_with_offset(out, value, None)
}

/// Like [`write_double_comment`], optionally prepending `@0x<hex>` (or emitting
/// `    # @0x<hex>` alone when `value` is not likely a double).
pub(crate) fn write_double_comment_with_offset(
    out: &mut dyn fmt::Write,
    value: i64,
    offset: Option<u32>,
) -> fmt::Result {
    if !is_likely_double(value) {
        if let Some(at) = offset {
            write!(out, "    # @0x{at:x}")?;
        }
        return Ok(());
    }
    match offset {
        Some(at) => write!(out, "    # @0x{at:x}; ")?,
        None => out.write_str("    # ")?,
    }
    let d = f64::from_bits(value as u64);
    if d == f64::INFINITY {
        out.write_str("Double.POSITIVE_INFINITY")
    } else if d == f64::NEG_INFINITY {
        out.write_str("Double.NEGATIVE_INFINITY")
    } else if d.is_nan() {
        out.write_str("Double.NaN")
    } else if d.to_bits() == f64::MAX.to_bits() {
        out.write_str("Double.MAX_VALUE")
    } else if d.to_bits() == DOUBLE_PI as u64 {
        out.write_str("Math.PI")
    } else if d.to_bits() == DOUBLE_E as u64 {
        out.write_str("Math.E")
    } else {
        write_java_double(out, d)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn double(v: f64) -> String {
        let mut s = String::new();
        write_java_double(&mut s, v).unwrap();
        s
    }

    fn float(v: f32) -> String {
        let mut s = String::new();
        write_java_float(&mut s, v).unwrap();
        s
    }

    #[test]
    fn doubles_print_like_java() {
        assert_eq!(double(0.0), "0.0");
        assert_eq!(double(-0.0), "-0.0");
        assert_eq!(double(1.0), "1.0");
        assert_eq!(double(-2.25), "-2.25");
        assert_eq!(double(273.15), "273.15");
        assert_eq!(double(9_999_999.0), "9999999.0");
        assert_eq!(double(1e7), "1.0E7");
        assert_eq!(double(-2.5e10), "-2.5E10");
        assert_eq!(double(0.001), "0.001");
        assert_eq!(double(1e-4), "1.0E-4");
        assert_eq!(double(123_456.789), "123456.789");
        assert_eq!(double(f64::NAN), "NaN");
        assert_eq!(double(f64::INFINITY), "Infinity");
        assert_eq!(double(f64::NEG_INFINITY), "-Infinity");
        assert_eq!(double(f64::MAX), "1.7976931348623157E308");
        // Java's two-digit rule: 4.9E-324, not 5.0E-324.
        assert_eq!(double(f64::from_bits(1)), "4.9E-324");
        assert_eq!(double(1e23), "1.0E23");
        assert_eq!(double(2e-3), "0.002");
        assert_eq!(double(100.0), "100.0");
        assert_eq!(double(0.1), "0.1");
    }

    #[test]
    fn floats_print_like_java() {
        assert_eq!(float(1.25), "1.25");
        assert_eq!(float(-1.5), "-1.5");
        assert_eq!(float(0.1), "0.1");
        assert_eq!(float(1e10), "1.0E10");
        assert_eq!(float(f32::INFINITY), "Infinity");
        assert_eq!(float(f32::MAX), "3.4028235E38");
        assert_eq!(float(f32::from_bits(1)), "1.4E-45");
        assert_eq!(float(3.0e-5), "3.0E-5");
        // 471540.125 lies exactly between 471540.12 and 471540.13; Java
        // takes the even one.
        assert_eq!(float(f32::from_bits(0x48e6_3e84)), "471540.12");
    }

    /// Compares with lines `F <bits> <Float.toString> <isLikelyFloat>` and
    /// `D <bits> <Double.toString> <isLikelyDouble>` written by the JDK and
    /// dexlib2 (`tests/data/NumberCheck.java`), returning the mismatches.
    fn compare_with_java(text: &str) -> (usize, Vec<String>) {
        let mut checked = 0;
        let mut bad = Vec::new();
        for line in text.lines() {
            let parts: Vec<&str> = line.split(' ').collect();
            let [kind, bits, expected, likely] = parts[..] else {
                panic!("bad line {line:?}");
            };
            let likely: bool = likely.parse().unwrap();
            let (text, got_likely) = if kind == "F" {
                let bits = u32::from_str_radix(bits, 16).unwrap();
                (float(f32::from_bits(bits)), is_likely_float(bits as i32))
            } else {
                let bits = u64::from_str_radix(bits, 16).unwrap();
                (double(f64::from_bits(bits)), is_likely_double(bits as i64))
            };
            checked += 1;
            if text != expected || got_likely != likely {
                bad.push(format!("{line}: got {text} {got_likely}"));
            }
        }
        (checked, bad)
    }

    #[test]
    fn numbers_match_the_jdk_and_dexlib2() {
        let (checked, bad) = compare_with_java(include_str!("../tests/data/java-numbers.txt"));
        assert!(checked > 4_000, "{checked}");
        assert!(
            bad.is_empty(),
            "{} mismatches:\n{}",
            bad.len(),
            bad.join("\n")
        );
    }

    /// The same over a larger file, when `DEXRS_SMALI_NUMBERS` names one.
    #[test]
    fn numbers_match_the_jdk_on_a_larger_sample() {
        let Ok(path) = std::env::var("DEXRS_SMALI_NUMBERS") else {
            return;
        };
        let text = std::fs::read_to_string(path).unwrap();
        let (checked, bad) = compare_with_java(&text);
        assert!(
            bad.is_empty(),
            "{} of {checked} mismatches:\n{}",
            bad.len(),
            bad.iter().take(50).cloned().collect::<Vec<_>>().join("\n")
        );
    }

    #[test]
    fn likely_floats_follow_number_utils() {
        assert!(is_likely_float(0x3f80_0000)); // 1.0f
        assert!(is_likely_float(0x3fc0_0000)); // 1.5f
        assert!(is_likely_float(0x3dcc_cccd)); // 0.1f
        assert!(is_likely_float(FLOAT_NAN));
        assert!(is_likely_float(0x7f80_0000)); // Infinity
        assert!(!is_likely_float(0));
        assert!(!is_likely_float(1));
        assert!(!is_likely_float(0x7f01_0001)); // a resource id
        assert!(!is_likely_float(i32::MIN));
        assert!(!is_likely_float(0x7fc0_0001)); // another NaN
        assert!(is_likely_double(0x3ff0_0000_0000_0000)); // 1.0
        assert!(!is_likely_double(1));
        assert!(!is_likely_double(0));
        assert!(!is_likely_double(i64::MIN));
        assert!(is_likely_double(DOUBLE_PI));
    }

    #[test]
    fn comments_name_the_special_values() {
        let fc = |v| {
            let mut s = String::new();
            write_float_comment(&mut s, v).unwrap();
            s
        };
        let dc = |v| {
            let mut s = String::new();
            write_double_comment(&mut s, v).unwrap();
            s
        };
        assert_eq!(fc(0x3fc0_0000), "    # 1.5f");
        assert_eq!(fc(FLOAT_NAN), "    # Float.NaN");
        assert_eq!(fc(FLOAT_PI), "    # (float)Math.PI");
        assert_eq!(fc(0x7f80_0000), "    # Float.POSITIVE_INFINITY");
        assert_eq!(fc(1), "");
        assert_eq!(dc(0x3ff8_0000_0000_0000), "    # 1.5");
        assert_eq!(dc(DOUBLE_NAN), "    # Double.NaN");
        assert_eq!(dc(DOUBLE_PI), "    # Math.PI");
        assert_eq!(dc(DOUBLE_MAX), "    # Double.MAX_VALUE");
        assert_eq!(dc(5), "");
    }
}
