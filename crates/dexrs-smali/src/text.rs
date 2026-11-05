//! Text in smali syntax, as baksmali writes it: quoted strings and
//! characters, simple names, type descriptors, member references and
//! integer literals.
//!
//! Names and descriptors are written as the characters they hold, in
//! UTF-8, with a lone surrogate written as `?` (what Java's UTF-8 encoder
//! puts in baksmali's files). A simple name, or one segment of a class
//! descriptor, that holds a space separator (Unicode category Zs, allowed
//! in names from DEX 040 on) is put between backticks. Strings and
//! characters are quoted and escaped: `'`, `"` and `\` get a backslash,
//! tab, newline and carriage return are written `\t`, `\n` and `\r`, and
//! every other code unit outside printable ASCII is `\uXXXX` with lower-case
//! hex digits, so quoted text is always ASCII.
//!
//! MUTF-8 that is not well formed is an error, as it is for dexlib2; lone
//! surrogates are data, not an error.

use std::fmt;

use dexrs_format::mutf8::{self, Utf16Units};
use dexrs_format::{Dex, DexStr, FieldIdx, MethodIdx, Offset, ProtoIdx, TypeIdx};

use crate::error::{Error, Result};

/// Whether a UTF-16 code unit is a space separator, Java's
/// `Character.getType(c) == SPACE_SEPARATOR` (category Zs).
pub(crate) const fn is_space_separator(u: u16) -> bool {
    matches!(
        u,
        0x0020 | 0x00A0 | 0x1680 | 0x2000..=0x200A | 0x202F | 0x205F | 0x3000
    )
}

/// Whether the bytes are ASCII without NUL, so that they are well-formed
/// MUTF-8 and UTF-8 alike and can be written as they are.
fn is_plain_ascii(bytes: &[u8]) -> bool {
    bytes.iter().all(|&b| (1..0x80).contains(&b))
}

/// Checks that `bytes`, which start at `base` in the file, are well-formed
/// MUTF-8 (lone surrogates allowed).
fn validate(bytes: &[u8], base: Offset) -> Result<()> {
    if is_plain_ascii(bytes) {
        return Ok(());
    }
    mutf8::utf16_len(bytes).map(|_| ()).map_err(|e| match e {
        dexrs_format::Error::BadMutf8 { at, kind } => {
            Error::Format(dexrs_format::Error::BadMutf8 {
                at: base.checked_add(at.0).unwrap_or(base),
                kind,
            })
        }
        other => Error::Format(other),
    })
}

/// Writes the code units of `bytes` (MUTF-8) as UTF-8, a lone surrogate as
/// `?`.
fn write_units(out: &mut dyn fmt::Write, bytes: &[u8]) -> fmt::Result {
    if is_plain_ascii(bytes) {
        // Plain ASCII is UTF-8 as it is.
        return out.write_str(ascii(Some(bytes)));
    }
    let mut high: Option<u16> = None;
    for u in Utf16Units::new(bytes) {
        if let Some(h) = high.take() {
            if (0xDC00..=0xDFFF).contains(&u) {
                let cp = 0x1_0000 + ((u32::from(h) - 0xD800) << 10) + (u32::from(u) - 0xDC00);
                out.write_char(char::from_u32(cp).unwrap_or('?'))?;
                continue;
            }
            out.write_char('?')?;
        }
        match u {
            0xD800..=0xDBFF => high = Some(u),
            0xDC00..=0xDFFF => out.write_char('?')?,
            _ => out.write_char(char::from_u32(u32::from(u)).unwrap_or('?'))?,
        }
    }
    if high.is_some() {
        out.write_char('?')?;
    }
    Ok(())
}

/// Writes one code unit of a quoted string, escaped.
fn write_escaped_unit(out: &mut dyn fmt::Write, u: u16) -> fmt::Result {
    match u {
        0x27 | 0x22 | 0x5C => {
            out.write_char('\\')?;
            out.write_char(char::from(u as u8))
        }
        0x20..=0x7E => out.write_char(char::from(u as u8)),
        0x09 => out.write_str("\\t"),
        0x0A => out.write_str("\\n"),
        0x0D => out.write_str("\\r"),
        _ => write!(out, "\\u{u:04x}"),
    }
}

/// Writes the escaped code units of `s`, without the quotes.
pub(crate) fn write_escaped(out: &mut dyn fmt::Write, s: &DexStr<'_>) -> Result<()> {
    let bytes = s.as_bytes();
    validate(bytes, s.data_offset())?;
    if is_plain_ascii(bytes) {
        let mut run = 0;
        for (i, &b) in bytes.iter().enumerate() {
            if (0x20..=0x7E).contains(&b) && !matches!(b, b'\'' | b'"' | b'\\') {
                continue;
            }
            out.write_str(ascii(bytes.get(run..i)))?;
            write_escaped_unit(out, u16::from(b))?;
            run = i + 1;
        }
        out.write_str(ascii(bytes.get(run..)))?;
    } else {
        for u in s.utf16_units() {
            write_escaped_unit(out, u)?;
        }
    }
    Ok(())
}

/// Text from bytes already known to be plain ASCII.
fn ascii(bytes: Option<&[u8]>) -> &str {
    std::str::from_utf8(bytes.unwrap_or_default()).unwrap_or_default()
}

/// Writes `s` as a quoted string literal.
pub(crate) fn write_quoted(out: &mut dyn fmt::Write, s: &DexStr<'_>) -> Result<()> {
    out.write_char('"')?;
    write_escaped(out, s)?;
    out.write_char('"')?;
    Ok(())
}

/// Writes a `char` literal, as baksmali's `writeCharEncodedValue` does.
pub(crate) fn write_char_literal(out: &mut dyn fmt::Write, u: u16) -> fmt::Result {
    out.write_char('\'')?;
    write_escaped_unit(out, u)?;
    out.write_char('\'')
}

/// Writes a simple name held in `bytes`, in backticks when it holds a
/// space separator.
fn write_name_bytes(out: &mut dyn fmt::Write, bytes: &[u8]) -> fmt::Result {
    let quoted = if is_plain_ascii(bytes) {
        bytes.contains(&b' ')
    } else {
        Utf16Units::new(bytes).any(is_space_separator)
    };
    if quoted {
        out.write_char('`')?;
    }
    write_units(out, bytes)?;
    if quoted {
        out.write_char('`')?;
    }
    Ok(())
}

/// Writes a simple name (a member or element name), as baksmali's
/// `writeSimpleName` does.
pub(crate) fn write_simple_name(out: &mut dyn fmt::Write, s: &DexStr<'_>) -> Result<()> {
    validate(s.as_bytes(), s.data_offset())?;
    write_name_bytes(out, s.as_bytes())?;
    Ok(())
}

fn bad_type(s: &DexStr<'_>) -> Error {
    Error::Malformed {
        at: s.offset(),
        what: "not a type descriptor",
    }
}

/// Whether `bytes` have the shape dexlib2's `writeType` accepts: array
/// dimensions, then a primitive, or `L`, one or more non-empty segments
/// separated by `/`, and `;`.
fn is_type_descriptor(bytes: &[u8]) -> bool {
    let dims = bytes.iter().take_while(|&&b| b == b'[').count();
    match bytes.get(dims..).unwrap_or_default() {
        [b'Z' | b'B' | b'S' | b'C' | b'I' | b'J' | b'F' | b'D' | b'V'] => true,
        [b'L', rest @ ..] => match rest.split_last() {
            Some((b';', inner)) => inner
                .split(|&b| b == b'/')
                .all(|segment| !segment.is_empty() && !segment.contains(&b';')),
            _ => false,
        },
        _ => false,
    }
}

/// Writes a descriptor that [`is_type_descriptor`]: each segment of a
/// class name as a simple name.
fn write_descriptor(out: &mut dyn fmt::Write, bytes: &[u8]) -> fmt::Result {
    let dims = bytes.iter().take_while(|&&b| b == b'[').count();
    for _ in 0..dims {
        out.write_char('[')?;
    }
    let rest = bytes.get(dims..).unwrap_or_default();
    match rest.strip_prefix(b"L").and_then(|r| r.strip_suffix(b";")) {
        Some(inner) => {
            out.write_char('L')?;
            for (i, segment) in inner.split(|&b| b == b'/').enumerate() {
                if i > 0 {
                    out.write_char('/')?;
                }
                write_name_bytes(out, segment)?;
            }
            out.write_char(';')
        }
        None => out.write_str(ascii(Some(rest))),
    }
}

/// Writes a type descriptor, as dexlib2's `writeType` does: array
/// dimensions, then a primitive or a class whose package and class name
/// segments are each written as a simple name. Anything else is an error,
/// because baksmali refuses it too, and nothing is written then.
pub(crate) fn write_type_str(out: &mut dyn fmt::Write, s: &DexStr<'_>) -> Result<()> {
    let bytes = s.as_bytes();
    validate(bytes, s.data_offset())?;
    if !is_type_descriptor(bytes) {
        return Err(bad_type(s));
    }
    write_descriptor(out, bytes)?;
    Ok(())
}

/// Writes a type descriptor in a place where baksmali writes the string as
/// it is instead of through `writeType`: the exception type of `.catch`,
/// the type of `.annotation` and the return type of a method without code.
/// A descriptor is written as [`write_type_str`] writes it, so a segment
/// with a space gets its backticks; anything else is written as the
/// characters it holds, as baksmali writes it, instead of failing the
/// class. The MUTF-8 must be well formed, as dexlib2 needs it to be to
/// read the string.
pub(crate) fn write_type_str_lenient(out: &mut dyn fmt::Write, s: &DexStr<'_>) -> Result<()> {
    let bytes = s.as_bytes();
    validate(bytes, s.data_offset())?;
    if is_type_descriptor(bytes) {
        write_descriptor(out, bytes)?;
    } else {
        write_units(out, bytes)?;
    }
    Ok(())
}

/// Writes the descriptor of type `t`.
pub(crate) fn write_type(out: &mut dyn fmt::Write, dex: &Dex<'_>, t: TypeIdx) -> Result<()> {
    write_type_str(out, &dex.type_desc(t)?)
}

/// Writes the descriptor of type `t` where baksmali writes it as it is,
/// see [`write_type_str_lenient`].
pub(crate) fn write_type_lenient(
    out: &mut dyn fmt::Write,
    dex: &Dex<'_>,
    t: TypeIdx,
) -> Result<()> {
    write_type_str_lenient(out, &dex.type_desc(t)?)
}

/// Writes `(params)return` of prototype `p`.
pub(crate) fn write_proto(out: &mut dyn fmt::Write, dex: &Dex<'_>, p: ProtoIdx) -> Result<()> {
    let proto = dex.proto(p)?;
    out.write_char('(')?;
    for t in &proto.params {
        write_type(out, dex, t)?;
    }
    out.write_char(')')?;
    write_type(out, dex, proto.return_type)
}

/// Writes `Lclass;->name:type` of field `f`.
pub(crate) fn write_field_ref(out: &mut dyn fmt::Write, dex: &Dex<'_>, f: FieldIdx) -> Result<()> {
    let id = dex.field(f)?;
    write_type(out, dex, id.class)?;
    out.write_str("->")?;
    write_simple_name(out, &dex.string(id.name)?)?;
    out.write_char(':')?;
    write_type(out, dex, id.type_)
}

/// Writes `Lclass;->name(params)return` of method `m`.
pub(crate) fn write_method_ref(
    out: &mut dyn fmt::Write,
    dex: &Dex<'_>,
    m: MethodIdx,
) -> Result<()> {
    let id = dex.method(m)?;
    write_type(out, dex, id.class)?;
    out.write_str("->")?;
    write_simple_name(out, &dex.string(id.name)?)?;
    write_proto(out, dex, id.proto)
}

/// Writes an integral value as dexlib2's `writeIntegralValue` does: `0x`
/// and lower-case hex digits, `-0x` for a negative value, then `suffix`.
pub(crate) fn write_hex(out: &mut dyn fmt::Write, v: i64, suffix: &str) -> fmt::Result {
    if v < 0 {
        write!(out, "-0x{:x}{suffix}", v.unsigned_abs())
    } else {
        write!(out, "0x{v:x}{suffix}")
    }
}

/// Writes a literal as baksmali's `writeSignedIntOrLongTo` does: hex, with
/// an `L` suffix only when the value does not fit an `int`.
pub(crate) fn write_int_or_long(out: &mut dyn fmt::Write, v: i64) -> fmt::Result {
    let suffix = if i32::try_from(v).is_ok() { "" } else { "L" };
    write_hex(out, v, suffix)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(bytes: &'static [u8]) -> DexStr<'static> {
        DexStr::from_mutf8(bytes)
    }

    fn quoted(bytes: &'static [u8]) -> String {
        let mut out = String::new();
        write_quoted(&mut out, &s(bytes)).unwrap();
        out
    }

    fn type_text(bytes: &'static [u8]) -> Result<String> {
        let mut out = String::new();
        write_type_str(&mut out, &s(bytes)).map(|()| out)
    }

    #[test]
    fn strings_escape_like_baksmali() {
        assert_eq!(quoted(b"plain"), "\"plain\"");
        assert_eq!(quoted(b"a'b\"c\\d"), "\"a\\'b\\\"c\\\\d\"");
        assert_eq!(quoted(b"\t\n\r"), "\"\\t\\n\\r\"");
        assert_eq!(quoted(b"\x01\x1f\x7f"), "\"\\u0001\\u001f\\u007f\"");
        // U+0000 as C0 80, U+00E9, U+4E2D.
        assert_eq!(
            quoted(b"\xc0\x80\xc3\xa9\xe4\xb8\xad"),
            "\"\\u0000\\u00e9\\u4e2d\""
        );
        // A surrogate pair and a lone surrogate, unit by unit.
        assert_eq!(
            quoted(b"\xed\xa0\xbd\xed\xb8\x80\xed\xa0\x80"),
            "\"\\ud83d\\ude00\\ud800\""
        );
        assert_eq!(quoted(b""), "\"\"");
    }

    #[test]
    fn malformed_strings_are_errors() {
        let mut out = String::new();
        let err = write_quoted(&mut out, &s(b"a\xff")).unwrap_err();
        assert!(
            matches!(err, Error::Format(dexrs_format::Error::BadMutf8 { .. })),
            "{err:?}"
        );
        let err = write_simple_name(&mut out, &s(b"\xf0\x9f\x98\x80")).unwrap_err();
        assert!(
            matches!(err, Error::Format(dexrs_format::Error::BadMutf8 { .. })),
            "{err:?}"
        );
    }

    #[test]
    fn chars_escape_like_baksmali() {
        let text = |u| {
            let mut out = String::new();
            write_char_literal(&mut out, u).unwrap();
            out
        };
        assert_eq!(text(u16::from(b'a')), "'a'");
        assert_eq!(text(u16::from(b'\'')), "'\\''");
        assert_eq!(text(u16::from(b'"')), "'\\\"'");
        assert_eq!(text(u16::from(b'\\')), "'\\\\'");
        assert_eq!(text(9), "'\\t'");
        assert_eq!(text(0), "'\\u0000'");
        assert_eq!(text(0x7f), "'\\u007f'");
        assert_eq!(text(0xffff), "'\\uffff'");
    }

    #[test]
    fn names_with_spaces_are_backticked() {
        let name = |bytes| {
            let mut out = String::new();
            write_simple_name(&mut out, &s(bytes)).unwrap();
            out
        };
        assert_eq!(name(b"plain"), "plain");
        assert_eq!(name(b"<init>"), "<init>");
        assert_eq!(name(b"a b"), "`a b`");
        assert_eq!(name(b" "), "` `");
        // U+2009 thin space, U+00A0, U+202F are Zs; U+200B is not.
        assert_eq!(name(b"m\xe2\x80\x89n"), "`m\u{2009}n`");
        assert_eq!(name(b"a\xc2\xa0b"), "`a\u{a0}b`");
        assert_eq!(name(b"a\xe2\x80\xafb"), "`a\u{202f}b`");
        assert_eq!(name(b"a\xe2\x80\x8bb"), "a\u{200b}b");
        // Non-ASCII without a space is written as it is; a lone surrogate as `?`.
        assert_eq!(name(b"\xc3\xbcber"), "\u{fc}ber");
        assert_eq!(name(b"x\xed\xa0\x80y"), "x?y");
        assert_eq!(name(b"\xed\xa0\xbd\xed\xb8\x80"), "\u{1f600}");
        assert_eq!(name(b"\xed\xb8\x80\xed\xa0\xbd"), "??");
    }

    #[test]
    fn type_descriptors_follow_dexlib2() {
        assert_eq!(type_text(b"I").unwrap(), "I");
        assert_eq!(type_text(b"V").unwrap(), "V");
        assert_eq!(type_text(b"[[J").unwrap(), "[[J");
        assert_eq!(
            type_text(b"Ljava/lang/String;").unwrap(),
            "Ljava/lang/String;"
        );
        assert_eq!(type_text(b"[La/b c/D;").unwrap(), "[La/`b c`/D;");
        assert_eq!(type_text(b"La b;").unwrap(), "L`a b`;");
        for bad in [
            &b""[..],
            b"[",
            b"II",
            b"X",
            b"L;",
            b"La//b;",
            b"La/;",
            b"La",
            b"La;x",
            b"[La;;",
        ] {
            let bad: &'static [u8] = bad;
            assert!(
                matches!(type_text(bad), Err(Error::Malformed { .. })),
                "{bad:?} should be refused"
            );
            // Nothing of a refused descriptor is written.
            let mut out = String::new();
            assert!(write_type_str(&mut out, &s(bad)).is_err());
            assert_eq!(out, "", "{bad:?}");
        }
    }

    #[test]
    fn lenient_types_are_written_as_they_are_unless_well_formed() {
        let text = |bytes: &'static [u8]| {
            let mut out = String::new();
            write_type_str_lenient(&mut out, &s(bytes)).map(|()| out)
        };
        // Descriptors as write_type_str writes them, backticks included.
        assert_eq!(text(b"I").unwrap(), "I");
        assert_eq!(text(b"[Ljava/lang/String;").unwrap(), "[Ljava/lang/String;");
        assert_eq!(text(b"La b;").unwrap(), "L`a b`;");
        // Anything else as its characters, as baksmali writes it.
        for (bad, written) in [
            (&b"LQQ"[..], "LQQ"),
            (b"", ""),
            (b"II", "II"),
            (b"L;", "L;"),
            (b"La//b;", "La//b;"),
            (b"La b", "La b"),
            (b"[", "["),
            (b"Lx\xed\xa0\x80", "Lx?"),
        ] {
            let bad: &'static [u8] = bad;
            assert_eq!(text(bad).unwrap(), written, "{bad:?}");
        }
        // MUTF-8 must still be well formed.
        assert!(matches!(
            text(b"La\xff;"),
            Err(Error::Format(dexrs_format::Error::BadMutf8 { .. }))
        ));
    }

    #[test]
    fn literals_are_hex_with_baksmali_suffixes() {
        let hex = |v, suffix| {
            let mut out = String::new();
            write_hex(&mut out, v, suffix).unwrap();
            out
        };
        assert_eq!(hex(0, ""), "0x0");
        assert_eq!(hex(-1, "t"), "-0x1t");
        assert_eq!(hex(255, "s"), "0xffs");
        assert_eq!(hex(i64::MIN, "L"), "-0x8000000000000000L");
        let lit = |v| {
            let mut out = String::new();
            write_int_or_long(&mut out, v).unwrap();
            out
        };
        assert_eq!(lit(1), "0x1");
        assert_eq!(lit(-0x8000_0000), "-0x80000000");
        assert_eq!(lit(-0x8000_0001), "-0x80000001L");
        assert_eq!(lit(0x7fff_ffff), "0x7fffffff");
        assert_eq!(lit(0x8000_0000), "0x80000000L");
    }
}
