//! The boxed types' parsing, formatting and bit operations (`docs/DEOBF.md` §3.2 "Parsing
//! and formatting of the boxed types"; the plugin's `IntegerBoxHandler` and
//! `CharacterHandler`): `Integer`, `Long`, `Short`, `Byte`, `Boolean`, and the `Character`
//! methods that need no Unicode table.
//!
//! Parsing implements the JDK grammar exactly for ASCII input; input with a non-ASCII
//! character goes to the helper (`Character.digit` accepts other Unicode digits); an input
//! the grammar rejects refuses, never read as "the original throws".

use std::rc::Rc;

use super::{
    Host, JdkMember, arg, boxed, char_seq_arg, chars, int, long, new_array, new_string, ok_bool,
    ok_int, ok_long, string, utf16,
};
use crate::refusal::{EvalResult, Reason, Refusal, refuse};
use crate::value::{ArrData, BoxKind, EvalValue, Obj};

type R = EvalResult<Option<EvalValue>>;

/// `Integer.toString(v, radix)` / `Long.toString(v, radix)` for any signed value: a radix
/// outside 2..=36 means 10.
#[must_use]
pub fn int_to_string(v: i64, radix: i32) -> Rc<[u16]> {
    long_to_string(v, radix)
}

/// `Long.toString(v, radix)`.
#[must_use]
pub fn long_to_string(v: i64, radix: i32) -> Rc<[u16]> {
    let radix = if (2..=36).contains(&radix) {
        radix as u64
    } else {
        10
    };
    let neg = v < 0;
    let mut mag = v.unsigned_abs();
    let mut digits = Vec::new();
    loop {
        digits.push(digit_char((mag % radix) as u32));
        mag /= radix;
        if mag == 0 {
            break;
        }
    }
    if neg {
        digits.push(u16::from(b'-'));
    }
    digits.reverse();
    digits.into()
}

/// The unsigned value `v` in `radix` (2..=36).
fn unsigned_to_string(mut v: u64, radix: u64) -> Rc<[u16]> {
    let mut digits = Vec::new();
    loop {
        digits.push(digit_char((v % radix) as u32));
        v /= radix;
        if v == 0 {
            break;
        }
    }
    digits.reverse();
    digits.into()
}

fn digit_char(d: u32) -> u16 {
    if d < 10 {
        (u32::from(b'0') + d) as u16
    } else {
        (u32::from(b'a') + d - 10) as u16
    }
}

/// `Character.digit(c, radix)` for an ASCII `c`, `None` when `c` is no digit of `radix`.
fn ascii_digit(c: u16, radix: u32) -> Option<u32> {
    let d = match c {
        0x30..=0x39 => u32::from(c - 0x30),
        0x41..=0x5A => u32::from(c - 0x41) + 10,
        0x61..=0x7A => u32::from(c - 0x61) + 10,
        _ => return None,
    };
    (d < radix).then_some(d)
}

/// Parses `s` by the JDK grammar of `parseInt`/`parseLong`: an optional sign, then one or
/// more digits of `radix`, the value within `min..=max`.
///
/// # Errors
///
/// [`Reason::HelperAbsent`] for non-ASCII input, [`Reason::Platform`] for a `+` sign when
/// the releases from `min-sdk` on do not all accept it, [`Reason::Throws`] for input the
/// grammar rejects (`NumberFormatException`).
pub(crate) fn parse_signed(
    s: &[u16],
    radix: i32,
    min: i64,
    max: i64,
    min_sdk: u32,
) -> EvalResult<i64> {
    if s.iter().any(|&c| c >= 0x80) {
        return refuse(Reason::HelperAbsent, "non-ASCII number");
    }
    if !(2..=36).contains(&radix) {
        return refuse(Reason::Throws, "radix");
    }
    let (neg, digits) = match s.first() {
        Some(0x2D) => (true, s.get(1..).unwrap_or(&[])),
        Some(0x2B) => {
            if min_sdk < crate::platform::PARSE_PLUS_FROM {
                return refuse(Reason::Platform, "plus sign");
            }
            (false, s.get(1..).unwrap_or(&[]))
        }
        _ => (false, s),
    };
    if digits.is_empty() {
        return refuse(Reason::Throws, "no digits");
    }
    let mut acc: i128 = 0;
    for &c in digits {
        let d = ascii_digit(c, radix as u32).ok_or(Refusal::new(Reason::Throws, "digit"))?;
        acc = acc * i128::from(radix) + i128::from(d);
        if acc > i128::from(max) + 1 {
            return refuse(Reason::Throws, "overflow");
        }
    }
    let v = if neg { -acc } else { acc };
    if v < i128::from(min) || v > i128::from(max) {
        return refuse(Reason::Throws, "overflow");
    }
    Ok(v as i64)
}

/// Parses `s` by the grammar of `parseUnsignedInt`/`parseUnsignedLong`: an optional `+`,
/// then digits of `radix`, the value at most `max`.
fn parse_unsigned(s: &[u16], radix: i32, max: u64) -> EvalResult<u64> {
    if s.iter().any(|&c| c >= 0x80) {
        return refuse(Reason::HelperAbsent, "non-ASCII number");
    }
    if !(2..=36).contains(&radix) {
        return refuse(Reason::Throws, "radix");
    }
    let digits = match s.first() {
        Some(0x2D) => return refuse(Reason::Throws, "minus sign"),
        Some(0x2B) => s.get(1..).unwrap_or(&[]),
        _ => s,
    };
    if digits.is_empty() {
        return refuse(Reason::Throws, "no digits");
    }
    let mut acc: u128 = 0;
    for &c in digits {
        let d = ascii_digit(c, radix as u32).ok_or(Refusal::new(Reason::Throws, "digit"))?;
        acc = acc * radix as u128 + u128::from(d);
        if acc > u128::from(max) {
            return refuse(Reason::Throws, "overflow");
        }
    }
    Ok(acc as u64)
}

/// `Integer.decode`/`Long.decode` and friends: an optional sign, then `0x`, `0X` or `#` for
/// hexadecimal, a leading `0` for octal, else decimal.
fn decode(s: &[u16], min: i64, max: i64, min_sdk: u32) -> EvalResult<i64> {
    if min_sdk < crate::platform::DECODE_FROM {
        return refuse(Reason::Platform, "decode");
    }
    if s.iter().any(|&c| c >= 0x80) {
        return refuse(Reason::HelperAbsent, "non-ASCII number");
    }
    let Some(&first) = s.first() else {
        return refuse(Reason::Throws, "empty");
    };
    let mut i = 0;
    let neg = match first {
        0x2D => {
            i = 1;
            true
        }
        0x2B => {
            i = 1;
            false
        }
        _ => false,
    };
    let rest = s.get(i..).unwrap_or(&[]);
    let tail = |k: usize| rest.get(k..).unwrap_or(&[]);
    let (radix, body) = if rest.starts_with(&[0x30, 0x78]) || rest.starts_with(&[0x30, 0x58]) {
        (16, tail(2))
    } else if rest.starts_with(&[0x23]) {
        (16, tail(1))
    } else if rest.starts_with(&[0x30]) && rest.len() > 1 {
        (8, tail(1))
    } else {
        (10, rest)
    };
    if matches!(body.first(), Some(0x2D | 0x2B)) {
        return refuse(Reason::Throws, "sign in wrong position");
    }
    let mut text = Vec::with_capacity(body.len() + 1);
    if neg {
        text.push(0x2D);
    }
    text.extend_from_slice(body);
    parse_signed(&text, radix, min, max, min_sdk)
}

/// `Boxed.toString()` of a box (`Float` and `Double` refuse, §3.2).
pub(crate) fn box_to_string(kind: BoxKind, bits: i64) -> EvalResult<Rc<[u16]>> {
    Ok(match kind {
        BoxKind::Boolean => utf16(if bits != 0 { "true" } else { "false" }),
        BoxKind::Char => Rc::from(vec![bits as u16]),
        BoxKind::Byte | BoxKind::Short | BoxKind::Int | BoxKind::Long => long_to_string(bits, 10),
        BoxKind::Float | BoxKind::Double => {
            return refuse(Reason::Platform, "floating-point to decimal");
        }
    })
}

/// `Boxed.hashCode()` of a box.
pub(crate) fn box_hash(kind: BoxKind, bits: i64) -> i32 {
    match kind {
        BoxKind::Boolean => {
            if bits != 0 {
                1231
            } else {
                1237
            }
        }
        BoxKind::Long => (bits ^ ((bits as u64) >> 32) as i64) as i32,
        BoxKind::Float => float_to_int_bits(bits as i32),
        BoxKind::Double => {
            let b = double_to_long_bits(bits);
            (b ^ ((b as u64) >> 32) as i64) as i32
        }
        _ => bits as i32,
    }
}

/// `Float.floatToIntBits`: every NaN as `0x7fc00000`.
fn float_to_int_bits(bits: i32) -> i32 {
    if f32::from_bits(bits as u32).is_nan() {
        0x7fc0_0000
    } else {
        bits
    }
}

/// `Double.doubleToLongBits`: every NaN as `0x7ff8000000000000`.
fn double_to_long_bits(bits: i64) -> i64 {
    if f64::from_bits(bits as u64).is_nan() {
        0x7ff8_0000_0000_0000
    } else {
        bits
    }
}

/// `a.equals(b)` of two boxes.
pub(crate) fn box_equals(a: BoxKind, abits: i64, b: BoxKind, bbits: i64) -> bool {
    if a != b {
        return false;
    }
    match a {
        BoxKind::Float => float_to_int_bits(abits as i32) == float_to_int_bits(bbits as i32),
        BoxKind::Double => double_to_long_bits(abits) == double_to_long_bits(bbits),
        _ => abits == bbits,
    }
}

/// The box kind of a row's class.
fn kind_of(m: &JdkMember) -> EvalResult<BoxKind> {
    BoxKind::of_class(m.class).ok_or(Refusal::new(Reason::Unmodelled, "box class"))
}

/// A new box.
fn new_box(host: &mut dyn Host, kind: BoxKind, bits: i64) -> R {
    host.heap_mut()
        .alloc(Obj::Boxed(kind, bits))
        .map(|id| Some(EvalValue::Ref(id)))
}

/// The receiver's value as a box of the row's own kind.
fn this_value(host: &dyn Host, m: &JdkMember, args: &[EvalValue]) -> EvalResult<i64> {
    let kind = kind_of(m)?;
    match boxed(host, arg(args, 0)?)? {
        (k, bits) if k == kind => Ok(bits),
        _ => refuse(Reason::Unmodelled, "box of another class"),
    }
}

/// The range of a box kind's values.
fn bounds(kind: BoxKind) -> (i64, i64) {
    match kind {
        BoxKind::Byte => (i64::from(i8::MIN), i64::from(i8::MAX)),
        BoxKind::Short => (i64::from(i16::MIN), i64::from(i16::MAX)),
        BoxKind::Long => (i64::MIN, i64::MAX),
        _ => (i64::from(i32::MIN), i64::from(i32::MAX)),
    }
}

/// A primitive of the box kind as a result value.
fn prim(kind: BoxKind, v: i64) -> EvalValue {
    if kind.is_wide() {
        EvalValue::I64(v)
    } else {
        EvalValue::I32(v as i32)
    }
}

/// Argument `i` as the kind's primitive, sign-extended to 64 bits.
fn prim_arg(kind: BoxKind, args: &[EvalValue], i: usize) -> EvalResult<i64> {
    match kind {
        BoxKind::Long => long(args, i),
        BoxKind::Byte => int(args, i).map(|v| i64::from(v as i8)),
        BoxKind::Short => int(args, i).map(|v| i64::from(v as i16)),
        BoxKind::Char => int(args, i).map(|v| i64::from(v as u16)),
        BoxKind::Boolean => int(args, i).map(|v| i64::from(v != 0)),
        _ => int(args, i).map(i64::from),
    }
}

/// The members of `Integer`, `Long`, `Short`, `Byte` and `Boolean` whose home is Rust.
pub(crate) fn box_member(host: &mut dyn Host, m: &JdkMember, args: &[EvalValue]) -> R {
    let kind = kind_of(m)?;
    let (min, max) = bounds(kind);
    let wide = kind == BoxKind::Long;
    let width: u32 = match kind {
        BoxKind::Long => 64,
        BoxKind::Short => 16,
        BoxKind::Byte => 8,
        _ => 32,
    };
    let min_sdk = host.opts().min_sdk;
    let d = m.descriptor;
    let radix_arg = |args: &[EvalValue], i: usize| -> EvalResult<i32> {
        if args.len() > i { int(args, i) } else { Ok(10) }
    };
    match m.name {
        "parseInt" | "parseLong" | "parseShort" | "parseByte" => {
            let s = string(host, args, 0)?;
            let v = parse_signed(&s, radix_arg(args, 1)?, min, max, min_sdk)?;
            Ok(Some(prim(kind, v)))
        }
        "parseUnsignedInt" | "parseUnsignedLong" => {
            let s = string(host, args, 0)?;
            let v = parse_unsigned(
                &s,
                radix_arg(args, 1)?,
                if wide { u64::MAX } else { u64::from(u32::MAX) },
            )?;
            Ok(Some(prim(kind, v as i64)))
        }
        "parseBoolean" => {
            let s = super::string_or_null(host, args, 0)?;
            match s {
                None => ok_bool(false),
                Some(s) if s.iter().any(|&c| c >= 0x80) => {
                    refuse(Reason::HelperAbsent, "non-ASCII parseBoolean")
                }
                Some(s) => ok_bool(String::from_utf16_lossy(&s).eq_ignore_ascii_case("true")),
            }
        }
        "valueOf" => {
            let v = if d.starts_with("(Ljava/lang/String;") {
                let s = super::string_or_null(host, args, 0)?;
                if kind == BoxKind::Boolean {
                    match s {
                        None => 0,
                        Some(s) if s.iter().any(|&c| c >= 0x80) => {
                            return refuse(Reason::HelperAbsent, "non-ASCII valueOf");
                        }
                        Some(s) => {
                            i64::from(String::from_utf16_lossy(&s).eq_ignore_ascii_case("true"))
                        }
                    }
                } else {
                    let s = s.ok_or(Refusal::new(Reason::Throws, "valueOf(null)"))?;
                    parse_signed(&s, radix_arg(args, 1)?, min, max, min_sdk)?
                }
            } else {
                prim_arg(kind, args, 0)?
            };
            new_box(host, kind, v)
        }
        "decode" => {
            let s = string(host, args, 0)?;
            let v = decode(&s, min, max, min_sdk)?;
            new_box(host, kind, v)
        }
        "toString" if d.starts_with("()") => {
            let v = this_value(host, m, args)?;
            new_string(host, box_to_string(kind, v)?)
        }
        "toString" => {
            let v = prim_arg(kind, args, 0)?;
            if kind == BoxKind::Boolean {
                return new_string(host, utf16(if v != 0 { "true" } else { "false" }));
            }
            new_string(host, long_to_string(v, radix_arg(args, 1)?))
        }
        "toUnsignedString" => {
            let v = prim_arg(kind, args, 0)?;
            let u = if wide { v as u64 } else { u64::from(v as u32) };
            let radix = radix_arg(args, 1)?;
            let radix = if (2..=36).contains(&radix) {
                radix as u64
            } else {
                10
            };
            new_string(host, unsigned_to_string(u, radix))
        }
        "toHexString" | "toOctalString" | "toBinaryString" => {
            let v = prim_arg(kind, args, 0)?;
            let u = if wide { v as u64 } else { u64::from(v as u32) };
            let radix = match m.name {
                "toHexString" => 16,
                "toOctalString" => 8,
                _ => 2,
            };
            new_string(host, unsigned_to_string(u, radix))
        }
        "intValue" | "longValue" | "shortValue" | "byteValue" | "floatValue" | "doubleValue" => {
            let v = this_value(host, m, args)?;
            Ok(Some(match m.name {
                "intValue" => EvalValue::I32(v as i32),
                "longValue" => EvalValue::I64(v),
                "shortValue" => EvalValue::I32(i32::from(v as i16)),
                "byteValue" => EvalValue::I32(i32::from(v as i8)),
                #[allow(
                    clippy::cast_precision_loss,
                    reason = "the JLS widening conversion, which rounds"
                )]
                "floatValue" => EvalValue::float(v as f32),
                #[allow(
                    clippy::cast_precision_loss,
                    reason = "the JLS widening conversion, which rounds"
                )]
                _ => EvalValue::double(v as f64),
            }))
        }
        "booleanValue" => {
            let v = this_value(host, m, args)?;
            ok_bool(v != 0)
        }
        "equals" => {
            let v = this_value(host, m, args)?;
            match arg(args, 1)? {
                EvalValue::Ref(id) => match host.heap().get(*id) {
                    Some(Obj::Boxed(k, b)) => ok_bool(box_equals(kind, v, *k, *b)),
                    _ => ok_bool(false),
                },
                EvalValue::Opaque(_) => refuse(Reason::Opaque, "equals with opaque"),
                _ => ok_bool(false),
            }
        }
        "hashCode" if d.starts_with("()") => {
            let v = this_value(host, m, args)?;
            ok_int(box_hash(kind, v))
        }
        "hashCode" => ok_int(box_hash(kind, prim_arg(kind, args, 0)?)),
        "compareTo" => {
            let a = this_value(host, m, args)?;
            let (k, b) = boxed(host, arg(args, 1)?)?;
            if k != kind {
                return refuse(Reason::Throws, "compareTo of another class");
            }
            compare_kind(kind, a, b, host.opts().min_sdk).map_or_else(Err, ok_int)
        }
        "compare" => {
            let (a, b) = (prim_arg(kind, args, 0)?, prim_arg(kind, args, 1)?);
            compare_kind(kind, a, b, host.opts().min_sdk).map_or_else(Err, ok_int)
        }
        "compareUnsigned" => {
            let (a, b) = (prim_arg(kind, args, 0)?, prim_arg(kind, args, 1)?);
            let (a, b) = if wide {
                (a as u64, b as u64)
            } else {
                (u64::from(a as u32), u64::from(b as u32))
            };
            ok_int(a.cmp(&b) as i32)
        }
        "min" | "max" | "sum" => {
            let (a, b) = (prim_arg(kind, args, 0)?, prim_arg(kind, args, 1)?);
            let v = match m.name {
                "min" => a.min(b),
                "max" => a.max(b),
                _ if wide => a.wrapping_add(b),
                _ => i64::from((a as i32).wrapping_add(b as i32)),
            };
            Ok(Some(prim(kind, v)))
        }
        "logicalAnd" | "logicalOr" | "logicalXor" => {
            let (a, b) = (int(args, 0)? != 0, int(args, 1)? != 0);
            ok_bool(match m.name {
                "logicalAnd" => a && b,
                "logicalOr" => a || b,
                _ => a ^ b,
            })
        }
        "signum" => {
            let v = prim_arg(kind, args, 0)?;
            ok_int(v.signum() as i32)
        }
        "toUnsignedLong" => {
            let v = prim_arg(kind, args, 0)?;
            ok_long(match kind {
                BoxKind::Byte => i64::from(v as u8),
                BoxKind::Short => i64::from(v as u16),
                _ => i64::from(v as u32),
            })
        }
        "toUnsignedInt" => {
            let v = prim_arg(kind, args, 0)?;
            ok_int(if kind == BoxKind::Byte {
                i32::from(v as u8)
            } else {
                i32::from(v as u16)
            })
        }
        "divideUnsigned" | "remainderUnsigned" => {
            let (a, b) = (prim_arg(kind, args, 0)?, prim_arg(kind, args, 1)?);
            let (a, b) = if wide {
                (a as u64, b as u64)
            } else {
                (u64::from(a as u32), u64::from(b as u32))
            };
            if b == 0 {
                return refuse(Reason::Throws, "division by zero");
            }
            let v = if m.name == "divideUnsigned" {
                a / b
            } else {
                a % b
            };
            Ok(Some(prim(kind, v as i64)))
        }
        _ => bit_member(kind, width, m, args),
    }
}

/// `compare` (and `compareTo`) of two values of `kind` (booleans: `false < true`).
///
/// `Integer`, `Long`, `Boolean` and `Character`'s ordering are -1, 0 or 1 on every release
/// (`Character.compare` is handled with the character members). `Short` and `Byte` return
/// `x - y` from API 24 (libcore `ojluni` `Short.java`/`Byte.java` at android-7.0.0_r1) and
/// -1, 0 or 1 below it (Harmony `luni` at android-4.4.4_r1: `lhs > rhs ? 1 : (lhs < rhs ? -1
/// : 0)`), so below API 24 only a difference of -1, 0 or 1 folds.
fn compare_kind(kind: BoxKind, a: i64, b: i64, min_sdk: u32) -> EvalResult<i32> {
    if !matches!(kind, BoxKind::Short | BoxKind::Byte) {
        return Ok(a.cmp(&b) as i32);
    }
    // Narrowed to the kind's width, the difference fits an `int`.
    let diff = if kind == BoxKind::Short {
        i32::from(a as i16) - i32::from(b as i16)
    } else {
        i32::from(a as i8) - i32::from(b as i8)
    };
    if min_sdk < crate::platform::SHORT_BYTE_COMPARE_FROM && !(-1..=1).contains(&diff) {
        return refuse(Reason::Platform, "Short or Byte compare below API 24");
    }
    Ok(diff)
}

/// The bit operations of `Integer` and `Long` (and `Short.reverseBytes`).
fn bit_member(kind: BoxKind, width: u32, m: &JdkMember, args: &[EvalValue]) -> R {
    if width == 64 {
        let v = long(args, 0)?;
        let u = v as u64;
        return match m.name {
            "bitCount" => ok_int(u.count_ones() as i32),
            "reverse" => ok_long(u.reverse_bits() as i64),
            "reverseBytes" => ok_long(v.swap_bytes()),
            "numberOfLeadingZeros" => ok_int(u.leading_zeros() as i32),
            "numberOfTrailingZeros" => ok_int(u.trailing_zeros() as i32),
            "highestOneBit" => ok_long(if u == 0 {
                0
            } else {
                (1u64 << u.ilog2()) as i64
            }),
            "lowestOneBit" => ok_long(v & v.wrapping_neg()),
            "rotateLeft" => ok_long(u.rotate_left((int(args, 1)? & 63) as u32) as i64),
            "rotateRight" => ok_long(u.rotate_right((int(args, 1)? & 63) as u32) as i64),
            _ => refuse(Reason::Unmodelled, "Long member"),
        };
    }
    let v = int(args, 0)?;
    match (kind, m.name) {
        (BoxKind::Short, "reverseBytes") => ok_int(i32::from((v as i16).swap_bytes())),
        (BoxKind::Int, name) => {
            let u = v as u32;
            match name {
                "bitCount" => ok_int(u.count_ones() as i32),
                "reverse" => ok_int(u.reverse_bits() as i32),
                "reverseBytes" => ok_int(v.swap_bytes()),
                "numberOfLeadingZeros" => ok_int(u.leading_zeros() as i32),
                "numberOfTrailingZeros" => ok_int(u.trailing_zeros() as i32),
                "highestOneBit" => ok_int(if u == 0 {
                    0
                } else {
                    (1u32 << u.ilog2()) as i32
                }),
                "lowestOneBit" => ok_int(v & v.wrapping_neg()),
                "rotateLeft" => ok_int(u.rotate_left((int(args, 1)? & 31) as u32) as i32),
                "rotateRight" => ok_int(u.rotate_right((int(args, 1)? & 31) as u32) as i32),
                _ => refuse(Reason::Unmodelled, "Integer member"),
            }
        }
        _ => refuse(Reason::Unmodelled, "box member"),
    }
}

/// The `Character` members that need no Unicode table.
pub(crate) fn character_member(host: &mut dyn Host, m: &JdkMember, args: &[EvalValue]) -> R {
    let d = m.descriptor;
    match m.name {
        "valueOf" => new_box(host, BoxKind::Char, i64::from(int(args, 0)? as u16)),
        "charValue" => {
            let (k, v) = boxed(host, arg(args, 0)?)?;
            if k != BoxKind::Char {
                return refuse(Reason::Unmodelled, "not a Character");
            }
            ok_int(i32::from(v as u16))
        }
        "toString" if d.starts_with("()") => {
            let (k, v) = boxed(host, arg(args, 0)?)?;
            if k != BoxKind::Char {
                return refuse(Reason::Unmodelled, "not a Character");
            }
            new_string(host, vec![v as u16])
        }
        "toString" if d.starts_with("(C)") => new_string(host, vec![int(args, 0)? as u16]),
        "toString" => match super::strings::code_point_units(int(args, 0)?) {
            Some(u) => new_string(host, u),
            None => refuse(Reason::Throws, "invalid code point"),
        },
        "equals" => {
            let (k, v) = boxed(host, arg(args, 0)?)?;
            match arg(args, 1)? {
                EvalValue::Ref(id) => match host.heap().get(*id) {
                    Some(Obj::Boxed(k2, v2)) => ok_bool(box_equals(k, v, *k2, *v2)),
                    _ => ok_bool(false),
                },
                EvalValue::Opaque(_) => refuse(Reason::Opaque, "equals with opaque"),
                _ => ok_bool(false),
            }
        }
        "hashCode" if d.starts_with("()") => {
            let (_, v) = boxed(host, arg(args, 0)?)?;
            ok_int(v as i32)
        }
        "hashCode" => ok_int(i32::from(int(args, 0)? as u16)),
        "compareTo" => {
            let (_, a) = boxed(host, arg(args, 0)?)?;
            let (k, b) = boxed(host, arg(args, 1)?)?;
            if k != BoxKind::Char {
                return refuse(Reason::Throws, "compareTo of another class");
            }
            ok_int((a as u16) as i32 - (b as u16) as i32)
        }
        "compare" => ok_int(i32::from(int(args, 0)? as u16) - i32::from(int(args, 1)? as u16)),
        "isHighSurrogate" => ok_bool((0xD800..=0xDBFF).contains(&(int(args, 0)? as u16))),
        "isLowSurrogate" => ok_bool((0xDC00..=0xDFFF).contains(&(int(args, 0)? as u16))),
        "isSurrogate" => ok_bool((0xD800..=0xDFFF).contains(&(int(args, 0)? as u16))),
        "isSurrogatePair" => {
            let (h, l) = (int(args, 0)? as u16, int(args, 1)? as u16);
            ok_bool((0xD800..=0xDBFF).contains(&h) && (0xDC00..=0xDFFF).contains(&l))
        }
        "isValidCodePoint" => ok_bool((0..=0x10_FFFF).contains(&int(args, 0)?)),
        "isSupplementaryCodePoint" => ok_bool((0x1_0000..=0x10_FFFF).contains(&int(args, 0)?)),
        "isBmpCodePoint" => ok_bool((int(args, 0)? as u32) >> 16 == 0),
        "isISOControl" => {
            let c = if d.starts_with("(C)") {
                i32::from(int(args, 0)? as u16)
            } else {
                int(args, 0)?
            };
            ok_bool((0..=0x1F).contains(&c) || (0x7F..=0x9F).contains(&c))
        }
        "charCount" => ok_int(if int(args, 0)? >= 0x1_0000 { 2 } else { 1 }),
        "toCodePoint" => {
            let (h, l) = (int(args, 0)? as u16, int(args, 1)? as u16);
            // Harmony masks both halves; OpenJDK adds offsets: they agree on surrogate pairs.
            let pair = (0xD800..=0xDBFF).contains(&h) && (0xDC00..=0xDFFF).contains(&l);
            if !pair && host.opts().min_sdk < 24 {
                return refuse(Reason::Platform, "toCodePoint of a non-pair below API 24");
            }
            ok_int(
                ((i32::from(h) << 10) + i32::from(l))
                    .wrapping_add(0x1_0000 - (0xD800 << 10) - 0xDC00),
            )
        }
        "highSurrogate" => {
            let cp = int(args, 0)?;
            ok_int(i32::from(
                ((cp as u32 >> 10) + (0xD800 - (0x1_0000 >> 10))) as u16,
            ))
        }
        "lowSurrogate" => {
            let cp = int(args, 0)?;
            ok_int(i32::from(((cp & 0x3FF) + 0xDC00) as u16))
        }
        "reverseBytes" => ok_int(i32::from((int(args, 0)? as u16).swap_bytes())),
        "forDigit" => {
            let (digit, radix) = (int(args, 0)?, int(args, 1)?);
            if digit < 0 || digit >= radix || !(2..=36).contains(&radix) {
                return ok_int(0);
            }
            ok_int(i32::from(digit_char(digit as u32)))
        }
        "toChars" if d == "(I)[C" => match super::strings::code_point_units(int(args, 0)?) {
            Some(u) => new_array(host, "[C", ArrData::C(u)),
            None => refuse(Reason::Throws, "invalid code point"),
        },
        "codePointAt" | "codePointBefore" | "codePointCount" | "offsetByCodePoints" => {
            char_seq_code_points(host, m, args)
        }
        _ => refuse(Reason::Unmodelled, "Character member"),
    }
}

/// `Character.codePointAt`, `codePointBefore`, `codePointCount` and `offsetByCodePoints`
/// over a `CharSequence` or a `char[]`.
fn char_seq_code_points(host: &mut dyn Host, m: &JdkMember, args: &[EvalValue]) -> R {
    use super::strings::{
        code_point_at, code_point_before, code_point_count, offset_by_code_points,
    };
    let array = m.descriptor.starts_with("([C");
    let seq: Vec<u16> = if array {
        chars(host, args, 0)?
    } else {
        char_seq_arg(host, args, 0)?.to_vec()
    };
    let index = || -> EvalResult<usize> {
        usize::try_from(int(args, 1)?).map_err(|_| Refusal::new(Reason::Throws, "index"))
    };
    match (m.name, args.len()) {
        ("codePointAt", 2) => match index()? {
            i if i < seq.len() => ok_int(code_point_at(&seq, i)),
            _ => refuse(Reason::Throws, "codePointAt index"),
        },
        ("codePointBefore", 2) => match index()? {
            i if i >= 1 && i <= seq.len() => ok_int(code_point_before(&seq, i)),
            _ => refuse(Reason::Throws, "codePointBefore index"),
        },
        ("codePointCount", 3) => {
            let (b, e) = if array {
                super::range_of(int(args, 1)?, int(args, 2)?, seq.len())?
            } else {
                super::begin_end(int(args, 1)?, int(args, 2)?, seq.len())?
            };
            ok_int(code_point_count(&seq, b, e) as i32)
        }
        ("offsetByCodePoints", 3) => {
            match offset_by_code_points(&seq, int(args, 1)?, int(args, 2)?) {
                Some(x) => ok_int(x),
                None => refuse(Reason::Throws, "offsetByCodePoints"),
            }
        }
        _ => refuse(Reason::Unmodelled, "Character code point form"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn u(s: &str) -> Vec<u16> {
        s.encode_utf16().collect()
    }

    fn p(s: &str, radix: i32) -> EvalResult<i64> {
        parse_signed(&u(s), radix, i64::from(i32::MIN), i64::from(i32::MAX), 24)
    }

    #[test]
    fn parsing_follows_the_jdk_grammar() {
        assert_eq!(p("123", 10), Ok(123));
        assert_eq!(p("-2147483648", 10), Ok(-2_147_483_648));
        assert_eq!(p("+7", 10), Ok(7));
        assert_eq!(p("ff", 16), Ok(255));
        assert_eq!(p("Zz", 36), Ok(36 * 35 + 35));
        for bad in ["", "-", "+", "2147483648", "1 ", " 1", "0x10", "12a"] {
            assert_eq!(p(bad, 10).unwrap_err().reason, Reason::Throws, "{bad:?}");
        }
        assert_eq!(p("1", 37).unwrap_err().reason, Reason::Throws);
        assert_eq!(p("\u{0661}", 10).unwrap_err().reason, Reason::HelperAbsent);
        assert_eq!(
            parse_signed(&u("+7"), 10, i64::MIN, i64::MAX, 1)
                .unwrap_err()
                .reason,
            Reason::Platform
        );
        assert_eq!(
            parse_unsigned(&u("4294967295"), 10, u64::from(u32::MAX)),
            Ok(0xFFFF_FFFF)
        );
        assert!(parse_unsigned(&u("-1"), 10, u64::MAX).is_err());
        assert_eq!(
            parse_signed(&u("-9223372036854775808"), 10, i64::MIN, i64::MAX, 24),
            Ok(i64::MIN)
        );
        assert_eq!(decode(&u("0x1F"), i64::MIN, i64::MAX, 24), Ok(31));
        assert_eq!(decode(&u("-#10"), i64::MIN, i64::MAX, 24), Ok(-16));
        assert_eq!(decode(&u("010"), i64::MIN, i64::MAX, 24), Ok(8));
        assert_eq!(decode(&u("0"), i64::MIN, i64::MAX, 24), Ok(0));
        assert_eq!(
            decode(
                &u("-0x80000000"),
                i64::from(i32::MIN),
                i64::from(i32::MAX),
                24
            ),
            Ok(i64::from(i32::MIN))
        );
        assert!(decode(&u("0x-1"), i64::MIN, i64::MAX, 24).is_err());
    }

    #[test]
    fn formatting_follows_the_jdk() {
        let s = |v: Rc<[u16]>| String::from_utf16(&v).unwrap();
        assert_eq!(s(long_to_string(-255, 16)), "-ff");
        assert_eq!(s(long_to_string(i64::MIN, 10)), "-9223372036854775808");
        assert_eq!(s(long_to_string(5, 99)), "5");
        assert_eq!(
            s(unsigned_to_string(u64::from(-1i32 as u32), 16)),
            "ffffffff"
        );
        assert_eq!(s(unsigned_to_string(0, 2)), "0");
        assert_eq!(box_hash(BoxKind::Long, -1), 0);
        assert_eq!(box_hash(BoxKind::Boolean, 1), 1231);
        assert_eq!(
            box_hash(BoxKind::Double, 1.0f64.to_bits() as i64),
            1_072_693_248
        );
        assert!(box_equals(
            BoxKind::Float,
            0x7fc0_0001,
            BoxKind::Float,
            0x7fc0_0000
        ));
        assert!(!box_equals(BoxKind::Int, 1, BoxKind::Long, 1));
        assert!(box_to_string(BoxKind::Double, 0).is_err());
    }
}
