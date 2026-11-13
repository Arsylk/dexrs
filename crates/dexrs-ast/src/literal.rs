//! Literal values and their exact Java spelling.
//!
//! A [`Literal`] is typed: the variant is the Java type of the constant, chosen by the
//! structurer from the type of each use (`docs/TYPES.md` §3.1). Floating values are kept
//! as their bits so that `-0.0` and every NaN compare exactly; strings are UTF-16 code
//! units ([`JString`]) so that a lone surrogate of a DEX string survives.
//!
//! The spelling (`docs/DECOMPILE.md` §7, "Literals"):
//!
//! - `int` in decimal; `long` in decimal with `L`; `float` and `double` in the shortest
//!   decimal that reads back to the same bits, with `f` and `d`; `char` as a character
//!   literal; `byte` and `short` as a cast of the decimal value, `(byte) -5`, because the
//!   literal alone would be an `int`.
//! - Extremes and non-finite values by name: `Integer.MIN_VALUE`, `Integer.MAX_VALUE`,
//!   `Long.MIN_VALUE`, `Long.MAX_VALUE`, `Byte.MIN_VALUE`, `Byte.MAX_VALUE`,
//!   `Short.MIN_VALUE`, `Short.MAX_VALUE`, `Float.NaN`, `Float.POSITIVE_INFINITY`,
//!   `Float.NEGATIVE_INFINITY`, `Float.MAX_VALUE`, `Float.MIN_VALUE` (the smallest
//!   positive value) and the `Double` ones, negated with a leading `-` where needed.
//! - Strings and characters with Java escapes: `\b \t \n \f \r \" \' \\` by name, every
//!   other character that is not [printable](is_printable) as `\uXXXX` (lowercase hex),
//!   a surrogate pair as the character itself when printable, a lone surrogate as its
//!   `\uXXXX`. Printable non-ASCII characters are written as they are; the file is UTF-8.
//!   A Unicode escape is never used for `\n`, `\r`, `"`, `'` or `\`, which javac would
//!   translate before tokenizing.

use std::fmt;

use dexrs_model::Prim;

/// A string constant as UTF-16 code units, the unit of Java's `String`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct JString(Box<[u16]>);

impl JString {
    /// A string of the given UTF-16 code units, lone surrogates included.
    #[must_use]
    pub fn from_utf16(units: impl Into<Box<[u16]>>) -> Self {
        Self(units.into())
    }

    /// Decodes Modified UTF-8 (the DEX string encoding, `Symbols::string_mutf8`), also
    /// accepting the 4-byte UTF-8 form of a supplementary character that some tools write.
    /// `None` when the bytes are not well formed.
    #[must_use]
    pub fn from_mutf8(bytes: &[u8]) -> Option<Self> {
        let mut out = Vec::with_capacity(bytes.len());
        let mut i = 0;
        while let Some(&b0) = bytes.get(i) {
            let b0 = u32::from(b0);
            let cont = |k: usize| -> Option<u32> {
                let b = u32::from(*bytes.get(i + k)?);
                (b & 0xC0 == 0x80).then_some(b & 0x3F)
            };
            if b0 < 0x80 {
                if b0 == 0 {
                    return None;
                }
                out.push(b0 as u16);
                i += 1;
            } else if b0 & 0xE0 == 0xC0 {
                let c = ((b0 & 0x1F) << 6) | cont(1)?;
                out.push(c as u16);
                i += 2;
            } else if b0 & 0xF0 == 0xE0 {
                let c = ((b0 & 0x0F) << 12) | (cont(1)? << 6) | cont(2)?;
                out.push(c as u16);
                i += 3;
            } else if b0 & 0xF8 == 0xF0 {
                let c = ((b0 & 0x07) << 18) | (cont(1)? << 12) | (cont(2)? << 6) | cont(3)?;
                let c = char::from_u32(c)?;
                let mut buf = [0u16; 2];
                out.extend_from_slice(c.encode_utf16(&mut buf));
                i += 4;
            } else {
                return None;
            }
        }
        Some(Self(out.into_boxed_slice()))
    }

    /// The UTF-16 code units.
    #[must_use]
    pub fn units(&self) -> &[u16] {
        &self.0
    }

    /// The number of UTF-16 code units (Java's `length()`).
    #[must_use]
    pub fn len(&self) -> usize {
        self.0.len()
    }

    /// Whether the string is empty.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// The string as Rust text, with U+FFFD for each lone surrogate.
    #[must_use]
    pub fn to_string_lossy(&self) -> String {
        String::from_utf16_lossy(&self.0)
    }
}

impl From<&str> for JString {
    fn from(s: &str) -> Self {
        Self(s.encode_utf16().collect())
    }
}

impl fmt::Display for JString {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.to_string_lossy())
    }
}

/// A typed constant.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Literal {
    /// `null`.
    Null,
    /// A `boolean`.
    Bool(bool),
    /// A `byte`, printed `(byte) n`.
    Byte(i8),
    /// A `short`, printed `(short) n`.
    Short(i16),
    /// A `char`, printed as a character literal.
    Char(u16),
    /// An `int`.
    Int(i32),
    /// A `long`.
    Long(i64),
    /// A `float`, by its bits (`f32::to_bits`).
    Float(u32),
    /// A `double`, by its bits (`f64::to_bits`).
    Double(u64),
    /// A `String`.
    Str(JString),
}

impl Literal {
    /// A `float` constant.
    #[must_use]
    pub fn float(v: f32) -> Self {
        Self::Float(v.to_bits())
    }

    /// A `double` constant.
    #[must_use]
    pub fn double(v: f64) -> Self {
        Self::Double(v.to_bits())
    }

    /// A `String` constant.
    #[must_use]
    pub fn string(s: &str) -> Self {
        Self::Str(JString::from(s))
    }

    /// The primitive type of the constant, `None` for `null` and strings.
    #[must_use]
    pub const fn prim(&self) -> Option<Prim> {
        Some(match self {
            Self::Bool(_) => Prim::Boolean,
            Self::Byte(_) => Prim::Byte,
            Self::Short(_) => Prim::Short,
            Self::Char(_) => Prim::Char,
            Self::Int(_) => Prim::Int,
            Self::Long(_) => Prim::Long,
            Self::Float(_) => Prim::Float,
            Self::Double(_) => Prim::Double,
            Self::Null | Self::Str(_) => return None,
        })
    }

    /// The Java spelling with the `java.lang` classes of named constants written by their
    /// simple names (`Integer.MIN_VALUE`). The printer qualifies them where a simple name
    /// is hidden.
    #[must_use]
    pub fn to_java(&self) -> String {
        let mut s = String::new();
        match self.form() {
            LitForm::Text(t) => s.push_str(&t),
            LitForm::Cast(p, t) => {
                s.push('(');
                s.push_str(p);
                s.push_str(") ");
                s.push_str(&t);
            }
            LitForm::Named { neg, class, field } => {
                if neg {
                    s.push('-');
                }
                s.push_str(class);
                s.push('.');
                s.push_str(field);
            }
        }
        s
    }

    /// How the literal prints, before the printer decides how to name a `java.lang` class.
    pub(crate) fn form(&self) -> LitForm {
        match self {
            Self::Null => LitForm::Text("null".into()),
            Self::Bool(b) => LitForm::Text(if *b { "true" } else { "false" }.into()),
            Self::Byte(v) => match *v {
                i8::MIN => LitForm::named(false, "Byte", "MIN_VALUE"),
                i8::MAX => LitForm::named(false, "Byte", "MAX_VALUE"),
                v => LitForm::Cast("byte", v.to_string()),
            },
            Self::Short(v) => match *v {
                i16::MIN => LitForm::named(false, "Short", "MIN_VALUE"),
                i16::MAX => LitForm::named(false, "Short", "MAX_VALUE"),
                v => LitForm::Cast("short", v.to_string()),
            },
            Self::Char(c) => {
                let mut t = String::with_capacity(4);
                t.push('\'');
                push_escaped_unit(&mut t, *c, Quote::Single);
                t.push('\'');
                LitForm::Text(t)
            }
            Self::Int(v) => match *v {
                i32::MIN => LitForm::named(false, "Integer", "MIN_VALUE"),
                i32::MAX => LitForm::named(false, "Integer", "MAX_VALUE"),
                v => LitForm::Text(v.to_string()),
            },
            Self::Long(v) => match *v {
                i64::MIN => LitForm::named(false, "Long", "MIN_VALUE"),
                i64::MAX => LitForm::named(false, "Long", "MAX_VALUE"),
                v => LitForm::Text(format!("{v}L")),
            },
            Self::Float(bits) => float_form(f32::from_bits(*bits)),
            Self::Double(bits) => double_form(f64::from_bits(*bits)),
            Self::Str(s) => LitForm::Text(quote_string(s.units())),
        }
    }
}

/// Where a literal prints, for the hex forms of the tidy switch (`docs/DECOMPILE.md` §8.1,
/// hex literals; [`PrintOptions::tidy`](crate::PrintOptions::tidy)).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum LitCtx {
    /// Anywhere else: only a `byte` value changes, to `(byte) 0xF4`.
    Plain,
    /// An operand of `&`, `|`, `^` or `~`, the left operand of a shift, or the right operand
    /// of `&=`, `|=` or `^=`: an `int` or `long` outside `-9 .. 9` prints in hex.
    Bits,
    /// An element of a `byte[]` initialiser: an assignment context, where an `int` constant
    /// representable in `byte` needs no cast (JLS §5.2), so a non-negative value prints
    /// `0x7F` and a negative one `(byte) 0xF4`.
    ByteElem,
    /// The operand of a cast to `byte` (`(byte) 1`, legalise's narrowing of an `int`): an
    /// `int` whose value fits `byte` prints as that byte's two hex digits, which the cast
    /// narrows to the same value (`(byte) 0xF4` is -12).
    ByteCast,
}

/// The values an operand keeps in decimal (`docs/DECOMPILE.md` §8.1: `x & 1`, `x | -1`).
const DECIMAL_OPERANDS: std::ops::RangeInclusive<i64> = -9..=9;

impl Literal {
    /// How the literal prints under the tidy switch in context `ctx`: a `byte` in hex with
    /// two digits, cast unless it is a non-negative element of a `byte[]` initialiser
    /// (`(byte) 0x80` for `Byte.MIN_VALUE`, `0x7F` there for `Byte.MAX_VALUE`); an `int`
    /// element of a `byte[]` initialiser whose value fits `byte` as that `byte` would print;
    /// an `int` or `long` operand of a bitwise context outside `-9 .. 9` in hex, a negative
    /// value in its type's two's complement (`0xFFFFFF00`, `0x80000000` for
    /// `Integer.MIN_VALUE`, `0x8000000000000000L` for `Long.MIN_VALUE`); an `int` operand of a
    /// cast to `byte` whose value fits `byte` as that byte's hex digits. Everything else as
    /// [`form`](Self::form) prints it. The value and the type are those of the literal.
    pub(crate) fn tidy_form(&self, ctx: LitCtx) -> LitForm {
        match (self, ctx) {
            (Self::Byte(v), LitCtx::ByteElem) if *v >= 0 => LitForm::Text(byte_hex(*v)),
            (Self::Byte(v), _) => LitForm::Cast("byte", byte_hex(*v)),
            (Self::Int(v), LitCtx::ByteElem) => match i8::try_from(*v) {
                Ok(b) => Self::Byte(b).tidy_form(ctx),
                Err(_) => self.form(),
            },
            (Self::Int(v), LitCtx::ByteCast) => match i8::try_from(*v) {
                Ok(b) => LitForm::Text(byte_hex(b)),
                Err(_) => self.form(),
            },
            (Self::Int(v), LitCtx::Bits) if !DECIMAL_OPERANDS.contains(&i64::from(*v)) => {
                LitForm::Text(format!("0x{:X}", *v as u32))
            }
            (Self::Long(v), LitCtx::Bits) if !DECIMAL_OPERANDS.contains(v) => {
                LitForm::Text(format!("0x{:X}L", *v as u64))
            }
            _ => self.form(),
        }
    }
}

/// A `byte` as two hex digits of its two's complement, `0xF4` for -12.
fn byte_hex(v: i8) -> String {
    format!("0x{:02X}", v as u8)
}

/// The spelling of a literal, before naming the `java.lang` class of a named constant.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum LitForm {
    /// Complete literal text, possibly starting with `-` (then it is a unary expression).
    Text(String),
    /// A cast of a decimal `int` literal to `byte` or `short`.
    Cast(&'static str, String),
    /// A `java.lang` constant such as `Integer.MIN_VALUE`, possibly negated.
    Named {
        /// Whether a unary minus precedes it.
        neg: bool,
        /// The simple name of the `java.lang` class.
        class: &'static str,
        /// The field.
        field: &'static str,
    },
}

impl LitForm {
    const fn named(neg: bool, class: &'static str, field: &'static str) -> Self {
        Self::Named { neg, class, field }
    }

    /// Whether the spelling is a unary expression (a cast or a leading minus) rather than
    /// a primary.
    pub(crate) fn is_unary(&self) -> bool {
        match self {
            Self::Text(t) => t.starts_with('-'),
            Self::Cast(..) => true,
            Self::Named { neg, .. } => *neg,
        }
    }

    /// Whether the spelling starts with a `-` sign.
    pub(crate) fn starts_with_minus(&self) -> bool {
        match self {
            Self::Text(t) => t.starts_with('-'),
            Self::Cast(..) => false,
            Self::Named { neg, .. } => *neg,
        }
    }
}

fn float_form(v: f32) -> LitForm {
    if v.is_nan() {
        return LitForm::named(false, "Float", "NaN");
    }
    if v.is_infinite() {
        let field = if v > 0.0 {
            "POSITIVE_INFINITY"
        } else {
            "NEGATIVE_INFINITY"
        };
        return LitForm::named(false, "Float", field);
    }
    let a = v.abs();
    if a.to_bits() == f32::MAX.to_bits() {
        return LitForm::named(v < 0.0, "Float", "MAX_VALUE");
    }
    if a.to_bits() == 1 {
        return LitForm::named(v < 0.0, "Float", "MIN_VALUE");
    }
    LitForm::Text(format!("{v:?}f"))
}

fn double_form(v: f64) -> LitForm {
    if v.is_nan() {
        return LitForm::named(false, "Double", "NaN");
    }
    if v.is_infinite() {
        let field = if v > 0.0 {
            "POSITIVE_INFINITY"
        } else {
            "NEGATIVE_INFINITY"
        };
        return LitForm::named(false, "Double", field);
    }
    let a = v.abs();
    if a.to_bits() == f64::MAX.to_bits() {
        return LitForm::named(v < 0.0, "Double", "MAX_VALUE");
    }
    if a.to_bits() == 1 {
        return LitForm::named(v < 0.0, "Double", "MIN_VALUE");
    }
    LitForm::Text(format!("{v:?}d"))
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Quote {
    Single,
    Double,
}

/// `units` as a Java string literal, quotes included.
fn quote_string(units: &[u16]) -> String {
    let mut s = String::with_capacity(units.len() + 2);
    s.push('"');
    let mut i = 0;
    while let Some(&u) = units.get(i) {
        if (0xD800..0xDC00).contains(&u) {
            if let Some(&lo) = units.get(i + 1) {
                if (0xDC00..0xE000).contains(&lo) {
                    let c = 0x10000 + ((u32::from(u) - 0xD800) << 10) + (u32::from(lo) - 0xDC00);
                    match char::from_u32(c) {
                        Some(ch) if is_printable(ch) => s.push(ch),
                        _ => {
                            push_unicode_escape(&mut s, u);
                            push_unicode_escape(&mut s, lo);
                        }
                    }
                    i += 2;
                    continue;
                }
            }
        }
        push_escaped_unit(&mut s, u, Quote::Double);
        i += 1;
    }
    s.push('"');
    s
}

/// Appends one UTF-16 unit inside a literal quoted with `quote`.
fn push_escaped_unit(s: &mut String, u: u16, quote: Quote) {
    match u {
        0x08 => s.push_str("\\b"),
        0x09 => s.push_str("\\t"),
        0x0A => s.push_str("\\n"),
        0x0C => s.push_str("\\f"),
        0x0D => s.push_str("\\r"),
        0x22 if quote == Quote::Double => s.push_str("\\\""),
        0x27 if quote == Quote::Single => s.push_str("\\'"),
        0x5C => s.push_str("\\\\"),
        _ => match char::from_u32(u32::from(u)) {
            Some(c) if is_printable(c) => s.push(c),
            _ => push_unicode_escape(s, u),
        },
    }
}

fn push_unicode_escape(s: &mut String, u: u16) {
    use std::fmt::Write as _;
    // Writing to a String cannot fail.
    let _ = write!(s, "\\u{u:04x}");
}

/// Whether the printer writes `c` as itself inside a literal or a comment.
///
/// Not printable: the C0 and C1 controls and DEL; the invisible and format characters
/// (U+00A0, U+00AD, U+034F, U+061C, U+115F, U+1160, U+17B4, U+17B5, U+180B to U+180F,
/// U+2000 to U+200F, U+2028 to U+202F, U+205F to U+206F, U+3000, U+3164, U+FE00 to
/// U+FE0F, U+FEFF, U+FFA0, U+FFF0 to U+FFFF, U+1D173 to U+1D17A, U+E0000 to U+E0FFF);
/// the private-use areas (U+E000 to U+F8FF, planes 15 and 16); and the noncharacters
/// (U+FDD0 to U+FDEF and the last two code points of every plane). Everything else,
/// space included, is printable. Surrogates never reach this function as `char`s.
#[must_use]
pub fn is_printable(c: char) -> bool {
    let u = u32::from(c);
    if u < 0x20 || (0x7F..=0x9F).contains(&u) {
        return false;
    }
    if u < 0xA0 {
        return true;
    }
    if u & 0xFFFE == 0xFFFE || (0xFDD0..=0xFDEF).contains(&u) {
        return false;
    }
    !matches!(
        u,
        0xA0 | 0xAD
            | 0x34F
            | 0x61C
            | 0x115F
            | 0x1160
            | 0x17B4
            | 0x17B5
            | 0x180B..=0x180F
            | 0x2000..=0x200F
            | 0x2028..=0x202F
            | 0x205F..=0x206F
            | 0x3000
            | 0x3164
            | 0xE000..=0xF8FF
            | 0xFE00..=0xFE0F
            | 0xFEFF
            | 0xFFA0
            | 0xFFF0..=0xFFFF
            | 0x1_D173..=0x1_D17A
            | 0xE_0000..=0xE_0FFF
            | 0xF_0000..=0x0010_FFFF
    )
}

/// `text` made safe inside a `/* ... */` comment on one line: every backslash doubled (so
/// that no `\u` is eligible as a Unicode escape, JLS §3.3), every `*/` written as `* /`,
/// and every character that is not [printable](is_printable), line terminators included,
/// written as the inert text `\\uXXXX`.
#[must_use]
pub fn escape_comment(text: &str) -> String {
    let mut s = String::with_capacity(text.len());
    let mut prev_star = false;
    for c in text.chars() {
        match c {
            '\\' => s.push_str("\\\\"),
            '/' if prev_star => s.push_str(" /"),
            c if is_printable(c) => s.push(c),
            c => {
                let mut buf = [0u16; 2];
                for u in c.encode_utf16(&mut buf) {
                    use std::fmt::Write as _;
                    // Writing to a String cannot fail.
                    let _ = write!(s, "\\\\u{u:04x}");
                }
            }
        }
        prev_star = c == '*';
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    fn java(l: &Literal) -> String {
        l.to_java()
    }

    #[test]
    fn integers_and_extremes() {
        assert_eq!(java(&Literal::Int(0)), "0");
        assert_eq!(java(&Literal::Int(-7)), "-7");
        assert_eq!(java(&Literal::Int(i32::MIN)), "Integer.MIN_VALUE");
        assert_eq!(java(&Literal::Int(i32::MAX)), "Integer.MAX_VALUE");
        assert_eq!(java(&Literal::Long(5)), "5L");
        assert_eq!(java(&Literal::Long(-5)), "-5L");
        assert_eq!(java(&Literal::Long(i64::MIN)), "Long.MIN_VALUE");
        assert_eq!(java(&Literal::Long(i64::MAX)), "Long.MAX_VALUE");
        assert_eq!(java(&Literal::Byte(5)), "(byte) 5");
        assert_eq!(java(&Literal::Byte(-1)), "(byte) -1");
        assert_eq!(java(&Literal::Byte(-128)), "Byte.MIN_VALUE");
        assert_eq!(java(&Literal::Short(300)), "(short) 300");
        assert_eq!(java(&Literal::Short(i16::MAX)), "Short.MAX_VALUE");
    }

    #[test]
    fn tidy_forms_are_hex_in_their_contexts_only() {
        let tidy = |l: &Literal, ctx: LitCtx| match l.tidy_form(ctx) {
            LitForm::Text(t) => t,
            LitForm::Cast(p, t) => format!("({p}) {t}"),
            LitForm::Named { neg, class, field } => {
                format!("{}{class}.{field}", if neg { "-" } else { "" })
            }
        };
        assert_eq!(tidy(&Literal::Byte(-12), LitCtx::Plain), "(byte) 0xF4");
        assert_eq!(tidy(&Literal::Byte(i8::MIN), LitCtx::Bits), "(byte) 0x80");
        assert_eq!(tidy(&Literal::Byte(i8::MAX), LitCtx::ByteElem), "0x7F");
        assert_eq!(tidy(&Literal::Byte(-1), LitCtx::ByteElem), "(byte) 0xFF");
        assert_eq!(tidy(&Literal::Int(5), LitCtx::ByteElem), "0x05");
        assert_eq!(tidy(&Literal::Int(-128), LitCtx::ByteElem), "(byte) 0x80");
        assert_eq!(tidy(&Literal::Int(200), LitCtx::ByteElem), "200");
        assert_eq!(tidy(&Literal::Int(-12), LitCtx::ByteCast), "0xF4");
        assert_eq!(tidy(&Literal::Int(255), LitCtx::Bits), "0xFF");
        assert_eq!(tidy(&Literal::Int(255), LitCtx::Plain), "255");
        assert_eq!(tidy(&Literal::Int(-9), LitCtx::Bits), "-9");
        assert_eq!(tidy(&Literal::Int(-10), LitCtx::Bits), "0xFFFFFFF6");
        assert_eq!(tidy(&Literal::Int(i32::MIN), LitCtx::Bits), "0x80000000");
        assert_eq!(
            tidy(&Literal::Int(i32::MIN), LitCtx::Plain),
            "Integer.MIN_VALUE"
        );
        assert_eq!(
            tidy(&Literal::Long(i64::MIN), LitCtx::Bits),
            "0x8000000000000000L"
        );
        assert_eq!(tidy(&Literal::Long(9), LitCtx::Bits), "9L");
        assert_eq!(tidy(&Literal::Short(-1), LitCtx::Bits), "(short) -1");
        assert_eq!(tidy(&Literal::Char(65), LitCtx::Bits), "'A'");
    }

    #[test]
    fn floating_values() {
        assert_eq!(java(&Literal::float(1.5)), "1.5f");
        assert_eq!(java(&Literal::float(-0.0)), "-0.0f");
        assert_eq!(java(&Literal::float(1e20)), "1e20f");
        assert_eq!(java(&Literal::float(f32::NAN)), "Float.NaN");
        assert_eq!(
            java(&Literal::float(f32::INFINITY)),
            "Float.POSITIVE_INFINITY"
        );
        assert_eq!(
            java(&Literal::float(f32::NEG_INFINITY)),
            "Float.NEGATIVE_INFINITY"
        );
        assert_eq!(java(&Literal::float(f32::MAX)), "Float.MAX_VALUE");
        assert_eq!(java(&Literal::float(-f32::MAX)), "-Float.MAX_VALUE");
        assert_eq!(java(&Literal::float(f32::from_bits(1))), "Float.MIN_VALUE");
        assert_eq!(java(&Literal::double(0.1)), "0.1d");
        assert_eq!(java(&Literal::double(1.0)), "1.0d");
        assert_eq!(java(&Literal::double(-2.5e-300)), "-2.5e-300d");
        assert_eq!(java(&Literal::double(f64::MAX)), "Double.MAX_VALUE");
        assert_eq!(
            java(&Literal::double(-f64::from_bits(1))),
            "-Double.MIN_VALUE"
        );
        assert_eq!(java(&Literal::double(f64::NAN)), "Double.NaN");
    }

    #[test]
    fn chars_use_named_escapes_and_never_unicode_for_terminators() {
        assert_eq!(java(&Literal::Char(u16::from(b'a'))), "'a'");
        assert_eq!(java(&Literal::Char(u16::from(b'\''))), "'\\''");
        assert_eq!(java(&Literal::Char(u16::from(b'"'))), "'\"'");
        assert_eq!(java(&Literal::Char(u16::from(b'\\'))), "'\\\\'");
        assert_eq!(java(&Literal::Char(10)), "'\\n'");
        assert_eq!(java(&Literal::Char(13)), "'\\r'");
        assert_eq!(java(&Literal::Char(0)), "'\\u0000'");
        assert_eq!(java(&Literal::Char(0x7F)), "'\\u007f'");
        assert_eq!(java(&Literal::Char(0xD800)), "'\\ud800'");
        assert_eq!(java(&Literal::Char(0xE9)), "'\u{e9}'");
        assert_eq!(java(&Literal::Char(0xFFFF)), "'\\uffff'");
    }

    #[test]
    fn strings_escape_what_is_not_printable() {
        assert_eq!(java(&Literal::string("a\"b'c\\")), "\"a\\\"b'c\\\\\"");
        assert_eq!(
            java(&Literal::string("\t\n\r\u{8}\u{c}")),
            "\"\\t\\n\\r\\b\\f\""
        );
        assert_eq!(java(&Literal::string("日本😀")), "\"日本😀\"");
        assert_eq!(
            java(&Literal::string("\u{202e}x\u{feff}")),
            "\"\\u202ex\\ufeff\""
        );
        // Lone surrogates and a private-use supplementary character.
        let s = JString::from_utf16(vec![0xD83D, u16::from(b'x'), 0xDE00]);
        assert_eq!(java(&Literal::Str(s)), "\"\\ud83dx\\ude00\"");
        assert_eq!(java(&Literal::string("\u{F0000}")), "\"\\udb80\\udc00\"");
        // A backslash before `u` cannot start an escape after doubling.
        assert_eq!(java(&Literal::string("\\u0041")), "\"\\\\u0041\"");
    }

    #[test]
    fn mutf8_decoding() {
        assert_eq!(JString::from_mutf8(b"abc"), Some(JString::from("abc")));
        assert_eq!(
            JString::from_mutf8(&[0xC0, 0x80]),
            Some(JString::from_utf16(vec![0]))
        );
        // A lone high surrogate written as three bytes.
        assert_eq!(
            JString::from_mutf8(&[0xED, 0xA0, 0xBD]),
            Some(JString::from_utf16(vec![0xD83D]))
        );
        // The 4-byte form of U+1F600.
        assert_eq!(
            JString::from_mutf8("😀".as_bytes()),
            Some(JString::from("😀"))
        );
        assert_eq!(JString::from_mutf8(&[0]), None);
        assert_eq!(JString::from_mutf8(&[0xC0]), None);
        assert_eq!(JString::from_mutf8(&[0xFF]), None);
        assert_eq!(JString::from_mutf8(&[0xE0, 0x80]), None);
    }

    #[test]
    fn comments_are_inert() {
        assert_eq!(escape_comment("a */ b"), "a * / b");
        assert_eq!(escape_comment("**/"), "** /");
        assert_eq!(escape_comment("\\u000a"), "\\\\u000a");
        assert_eq!(escape_comment("x\ny"), "x\\\\u000ay");
        assert_eq!(escape_comment("\u{202e}"), "\\\\u202e");
        assert_eq!(escape_comment("é /* ok"), "é /* ok");
    }

    #[test]
    fn printable_set() {
        assert!(is_printable(' '));
        assert!(is_printable('~'));
        assert!(is_printable('é'));
        assert!(is_printable('😀'));
        assert!(!is_printable('\u{7f}'));
        assert!(!is_printable('\u{85}'));
        assert!(!is_printable('\u{2028}'));
        assert!(!is_printable('\u{fffe}'));
        assert!(!is_printable('\u{1fffe}'));
        assert!(!is_printable('\u{e000}'));
    }
}
