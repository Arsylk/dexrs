//! Modified UTF-8, the string encoding of the DEX format.
//!
//! MUTF-8 is UTF-16 written in UTF-8 style: one-, two- and three-byte forms
//! only, `U+0000` as `C0 80` so that a zero byte always terminates a string,
//! and supplementary characters as surrogate pairs of two three-byte forms.
//! The validation rules are those of the ART DEX verifier: no four-byte
//! forms, no overlong forms other than `C0 80`, no raw `NUL`. Lone
//! surrogates are valid data (a UTF-16 unit is a UTF-16 unit); only the
//! strict decoder rejects them, because a Rust `String` cannot hold them.
//!
//! Errors from the free functions here carry offsets relative to the given
//! slice; [`DexStr`](crate::DexStr) rebases them to file offsets.

use std::borrow::Cow;
use std::cmp::Ordering;
use std::fmt::{self, Write as _};

use crate::error::{Error, Mutf8Kind, Result};
use crate::ids::Offset;

type UnitResult = std::result::Result<(u16, usize), (usize, Mutf8Kind)>;

#[inline]
fn continuation(bytes: &[u8], at: usize) -> std::result::Result<u8, (usize, Mutf8Kind)> {
    match bytes.get(at) {
        None => Err((at, Mutf8Kind::Truncated)),
        Some(&b) if b & 0xC0 == 0x80 => Ok(b),
        Some(&b) => Err((at, Mutf8Kind::BadContinuation { byte: b })),
    }
}

/// The UTF-16 unit encoded at `i`, with the length of its encoding.
#[inline]
fn unit_at(bytes: &[u8], i: usize) -> UnitResult {
    let Some(&b0) = bytes.get(i) else {
        return Err((i, Mutf8Kind::Truncated));
    };
    match b0 >> 4 {
        0x0 if b0 == 0 => Err((i, Mutf8Kind::Nul)),
        0x0..=0x7 => Ok((u16::from(b0), 1)),
        0xC | 0xD => {
            let b1 = continuation(bytes, i + 1)?;
            let v = (u16::from(b0 & 0x1F) << 6) | u16::from(b1 & 0x3F);
            if v != 0 && v < 0x80 {
                Err((i, Mutf8Kind::Overlong))
            } else {
                Ok((v, 2))
            }
        }
        0xE => {
            let b1 = continuation(bytes, i + 1)?;
            let b2 = continuation(bytes, i + 2)?;
            let v =
                (u16::from(b0 & 0x0F) << 12) | (u16::from(b1 & 0x3F) << 6) | u16::from(b2 & 0x3F);
            if v < 0x800 {
                Err((i, Mutf8Kind::Overlong))
            } else {
                Ok((v, 3))
            }
        }
        _ => Err((i, Mutf8Kind::BadStart { byte: b0 })),
    }
}

#[inline]
fn bad(base: Offset, index: usize, kind: Mutf8Kind) -> Error {
    let at = u32::try_from(index)
        .ok()
        .and_then(|i| base.checked_add(i))
        .unwrap_or(Offset(u32::MAX));
    Error::BadMutf8 { at, kind }
}

const fn is_high_surrogate(u: u16) -> bool {
    matches!(u, 0xD800..=0xDBFF)
}

const fn is_low_surrogate(u: u16) -> bool {
    matches!(u, 0xDC00..=0xDFFF)
}

fn combine(hi: u16, lo: u16) -> char {
    let cp = 0x1_0000 + ((u32::from(hi) - 0xD800) << 10) + (u32::from(lo) - 0xDC00);
    char::from_u32(cp).unwrap_or(char::REPLACEMENT_CHARACTER)
}

/// Validates `bytes` and counts its UTF-16 code units, reporting errors at
/// `base + index`.
pub(crate) fn utf16_len_at(bytes: &[u8], base: Offset) -> Result<usize> {
    let mut i = 0;
    let mut n = 0;
    while i < bytes.len() {
        let (_, len) = unit_at(bytes, i).map_err(|(at, kind)| bad(base, at, kind))?;
        i += len;
        n += 1;
    }
    Ok(n)
}

/// Validates `bytes` as MUTF-8 and returns its length in UTF-16 code units.
/// Lone surrogates count as one unit and are not an error.
pub fn utf16_len(bytes: &[u8]) -> Result<usize> {
    utf16_len_at(bytes, Offset(0))
}

/// Whether `bytes` is well-formed MUTF-8 (lone surrogates allowed).
#[must_use]
pub fn is_valid(bytes: &[u8]) -> bool {
    utf16_len_at(bytes, Offset(0)).is_ok()
}

/// Strict decode, reporting errors at `base + index`.
pub(crate) fn decode_at(bytes: &[u8], base: Offset) -> Result<String> {
    let mut out = String::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let start = i;
        let (u, len) = unit_at(bytes, i).map_err(|(at, kind)| bad(base, at, kind))?;
        i += len;
        let c = if is_high_surrogate(u) {
            if i >= bytes.len() {
                return Err(bad(base, start, Mutf8Kind::LoneSurrogate));
            }
            let (lo, len) = unit_at(bytes, i).map_err(|(at, kind)| bad(base, at, kind))?;
            if !is_low_surrogate(lo) {
                return Err(bad(base, start, Mutf8Kind::LoneSurrogate));
            }
            i += len;
            combine(u, lo)
        } else if is_low_surrogate(u) {
            return Err(bad(base, start, Mutf8Kind::LoneSurrogate));
        } else {
            char::from_u32(u32::from(u)).unwrap_or(char::REPLACEMENT_CHARACTER)
        };
        out.push(c);
    }
    Ok(out)
}

/// Decodes `bytes` strictly: every sequence must be well formed and every
/// surrogate paired.
pub fn decode(bytes: &[u8]) -> Result<String> {
    decode_at(bytes, Offset(0))
}

/// `bytes` as `&str` when its MUTF-8 and UTF-8 readings coincide: valid
/// UTF-8 with no `NUL` and no four-byte form.
fn plain_utf8(bytes: &[u8]) -> Option<&str> {
    if bytes.iter().any(|&b| b == 0 || b >= 0xF0) {
        return None;
    }
    std::str::from_utf8(bytes).ok()
}

/// Decodes `bytes`, replacing each invalid byte and each lone surrogate with
/// `U+FFFD`. Borrows when the bytes are plain UTF-8 with no `NUL` and no
/// four-byte form, which is the common case.
#[must_use]
pub fn decode_lossy(bytes: &[u8]) -> Cow<'_, str> {
    if let Some(s) = plain_utf8(bytes) {
        return Cow::Borrowed(s);
    }
    let mut out = String::with_capacity(bytes.len());
    out.extend(
        char::decode_utf16(Utf16Units::new(bytes))
            .map(|r| r.unwrap_or(char::REPLACEMENT_CHARACTER)),
    );
    Cow::Owned(out)
}

/// Writes `bytes` to `f` decoded lossily, without allocating.
pub fn fmt_lossy(bytes: &[u8], f: &mut fmt::Formatter<'_>) -> fmt::Result {
    if let Some(s) = plain_utf8(bytes) {
        return f.write_str(s);
    }
    for c in char::decode_utf16(Utf16Units::new(bytes)) {
        f.write_char(c.unwrap_or(char::REPLACEMENT_CHARACTER))?;
    }
    Ok(())
}

/// Lossy iterator over the UTF-16 code units of a MUTF-8 byte sequence.
///
/// An invalid start or continuation byte yields `U+FFFD` and skips one byte;
/// a sequence cut off by the end of the input yields one `U+FFFD`.
#[derive(Clone, Debug)]
pub struct Utf16Units<'a> {
    bytes: &'a [u8],
    i: usize,
}

impl<'a> Utf16Units<'a> {
    /// Iterates over the units of `bytes`.
    #[must_use]
    pub const fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, i: 0 }
    }
}

impl Iterator for Utf16Units<'_> {
    type Item = u16;

    fn next(&mut self) -> Option<u16> {
        if self.i >= self.bytes.len() {
            return None;
        }
        match unit_at(self.bytes, self.i) {
            Ok((u, len)) => {
                self.i += len;
                Some(u)
            }
            Err((_, Mutf8Kind::Truncated)) => {
                self.i = self.bytes.len();
                Some(0xFFFD)
            }
            Err(_) => {
                self.i += 1;
                Some(0xFFFD)
            }
        }
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        let rem = self.bytes.len().saturating_sub(self.i);
        (rem.div_ceil(3), Some(rem))
    }
}

impl std::iter::FusedIterator for Utf16Units<'_> {}

fn three_byte(v: u32) -> [u8; 3] {
    [
        0xE0 | (v >> 12) as u8,
        0x80 | ((v >> 6) & 0x3F) as u8,
        0x80 | (v & 0x3F) as u8,
    ]
}

/// Encodes one character into `buf`, returning the number of bytes written
/// (one to six).
pub fn encode_char(c: char, buf: &mut [u8; 6]) -> usize {
    let v = u32::from(c);
    if v == 0 {
        buf[0] = 0xC0;
        buf[1] = 0x80;
        2
    } else if v < 0x80 {
        buf[0] = v as u8;
        1
    } else if v < 0x800 {
        buf[0] = 0xC0 | (v >> 6) as u8;
        buf[1] = 0x80 | (v & 0x3F) as u8;
        2
    } else if v < 0x1_0000 {
        buf[0..3].copy_from_slice(&three_byte(v));
        3
    } else {
        let v = v - 0x1_0000;
        buf[0..3].copy_from_slice(&three_byte(0xD800 | (v >> 10)));
        buf[3..6].copy_from_slice(&three_byte(0xDC00 | (v & 0x3FF)));
        6
    }
}

/// Appends the MUTF-8 encoding of `s` to `out`.
pub fn encode_into(s: &str, out: &mut Vec<u8>) {
    if !s.bytes().any(|b| b == 0 || b >= 0xF0) {
        out.extend_from_slice(s.as_bytes());
        return;
    }
    let mut buf = [0u8; 6];
    for c in s.chars() {
        let n = encode_char(c, &mut buf);
        out.extend_from_slice(buf.get(..n).unwrap_or(&[]));
    }
}

/// The MUTF-8 encoding of `s`.
#[must_use]
pub fn encode(s: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(s.len());
    encode_into(s, &mut out);
    out
}

/// Whether the MUTF-8 `bytes` spell exactly `s`, without allocating.
#[must_use]
pub fn eq_str(bytes: &[u8], s: &str) -> bool {
    // Only NUL and supplementary characters are encoded differently from UTF-8,
    // so for every other string the encodings are byte-identical.
    if !s.bytes().any(|b| b == 0 || b >= 0xF0) {
        return bytes == s.as_bytes();
    }
    let mut i: usize = 0;
    let mut buf = [0u8; 6];
    for c in s.chars() {
        let n = encode_char(c, &mut buf);
        let enc = buf.get(..n).unwrap_or(&[]);
        match i.checked_add(n).and_then(|end| bytes.get(i..end)) {
            Some(seg) if seg == enc => i += n,
            _ => return false,
        }
    }
    i == bytes.len()
}

/// Orders two MUTF-8 byte sequences by their UTF-16 code units, which is the
/// order the format requires of `string_ids`. This differs from both byte
/// order and code point order for `NUL` and supplementary characters.
#[must_use]
pub fn cmp_utf16(a: &[u8], b: &[u8]) -> Ordering {
    Utf16Units::new(a).cmp(Utf16Units::new(b))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn err(at: u32, kind: Mutf8Kind) -> Error {
        Error::BadMutf8 {
            at: Offset(at),
            kind,
        }
    }

    #[test]
    fn decodes_ascii_and_multibyte_forms() {
        assert_eq!(decode(b"").as_deref(), Ok(""));
        assert_eq!(decode(b"hello").as_deref(), Ok("hello"));
        assert_eq!(decode(b"\xC3\xA9").as_deref(), Ok("\u{e9}"));
        assert_eq!(decode(b"\xE2\x82\xAC").as_deref(), Ok("\u{20ac}"));
        assert_eq!(decode(b"a\xC0\x80b").as_deref(), Ok("a\0b"));
        assert_eq!(
            decode(b"\xED\xA0\xBD\xED\xB8\x80").as_deref(),
            Ok("\u{1f600}")
        );
        assert_eq!(utf16_len(b"\xED\xA0\xBD\xED\xB8\x80"), Ok(2));
        assert_eq!(utf16_len(b"a\xC0\x80\xC3\xA9\xE2\x82\xAC"), Ok(4));
    }

    #[test]
    fn rejects_every_malformed_sequence_with_its_index() {
        assert_eq!(
            decode(b"ab\x80"),
            Err(err(2, Mutf8Kind::BadStart { byte: 0x80 }))
        );
        assert_eq!(
            decode(b"\xF0\x9F\x98\x80"),
            Err(err(0, Mutf8Kind::BadStart { byte: 0xF0 }))
        );
        assert_eq!(
            decode(b"\xC3A"),
            Err(err(1, Mutf8Kind::BadContinuation { byte: 0x41 }))
        );
        assert_eq!(
            decode(b"\xE2\x82A"),
            Err(err(2, Mutf8Kind::BadContinuation { byte: 0x41 }))
        );
        assert_eq!(decode(b"a\xC3"), Err(err(2, Mutf8Kind::Truncated)));
        assert_eq!(decode(b"\xE2\x82"), Err(err(2, Mutf8Kind::Truncated)));
        assert_eq!(decode(b"\xE2"), Err(err(1, Mutf8Kind::Truncated)));
        assert_eq!(decode(b"\xC0\x81"), Err(err(0, Mutf8Kind::Overlong)));
        assert_eq!(decode(b"\xC1\xBF"), Err(err(0, Mutf8Kind::Overlong)));
        assert_eq!(decode(b"\xE0\x80\x80"), Err(err(0, Mutf8Kind::Overlong)));
        assert_eq!(decode(b"\xE0\x9F\xBF"), Err(err(0, Mutf8Kind::Overlong)));
        assert_eq!(decode(b"\xE0\xA0\x80").as_deref(), Ok("\u{800}"));
        assert_eq!(decode(b"x\0"), Err(err(1, Mutf8Kind::Nul)));
        assert_eq!(utf16_len(b"x\0"), Err(err(1, Mutf8Kind::Nul)));
        assert!(!is_valid(b"\xFF"));
        assert!(is_valid(b"\xED\xA0\xBD"));
    }

    #[test]
    fn strict_decode_rejects_lone_surrogates_but_length_accepts_them() {
        let high = b"a\xED\xA0\xBD";
        assert_eq!(decode(high), Err(err(1, Mutf8Kind::LoneSurrogate)));
        assert_eq!(utf16_len(high), Ok(2));
        let high_then_ascii = b"\xED\xA0\xBDb";
        assert_eq!(
            decode(high_then_ascii),
            Err(err(0, Mutf8Kind::LoneSurrogate))
        );
        let low = b"\xED\xB8\x80";
        assert_eq!(decode(low), Err(err(0, Mutf8Kind::LoneSurrogate)));
        // A malformed byte after a high surrogate is reported as the encoding error.
        assert_eq!(
            decode(b"\xED\xA0\xBD\xFF"),
            Err(err(3, Mutf8Kind::BadStart { byte: 0xFF }))
        );
    }

    #[test]
    fn lossy_decode_borrows_plain_utf8_and_replaces_the_rest() {
        assert!(matches!(decode_lossy(b"abc"), Cow::Borrowed("abc")));
        assert!(matches!(
            decode_lossy(b"caf\xC3\xA9"),
            Cow::Borrowed("caf\u{e9}")
        ));
        assert!(matches!(decode_lossy(b"a\xC0\x80"), Cow::Owned(_)));
        assert_eq!(decode_lossy(b"a\xC0\x80"), "a\0");
        assert_eq!(decode_lossy(b"\xED\xA0\xBD\xED\xB8\x80"), "\u{1f600}");
        assert_eq!(decode_lossy(b"a\xED\xA0\xBDb"), "a\u{fffd}b");
        assert_eq!(decode_lossy(b"a\x80b"), "a\u{fffd}b");
        assert_eq!(decode_lossy(b"a\xC3"), "a\u{fffd}");
        assert_eq!(
            decode_lossy(b"\xF0\x9F\x98\x80"),
            "\u{fffd}\u{fffd}\u{fffd}\u{fffd}"
        );
        assert_eq!(decode_lossy(b"a\0b"), "a\u{fffd}b");
        assert_eq!(decode_lossy(b"\xE2\x82A"), "\u{fffd}\u{fffd}A");
    }

    #[test]
    fn utf16_units_are_lossy_and_sized() {
        let units: Vec<u16> = Utf16Units::new(b"a\xC0\x80\xED\xA0\xBD\xED\xB8\x80\xFF").collect();
        assert_eq!(units, [0x61, 0, 0xD83D, 0xDE00, 0xFFFD]);
        let it = Utf16Units::new(b"abcdef");
        assert_eq!(it.size_hint(), (2, Some(6)));
        assert_eq!(Utf16Units::new(b"").next(), None);
    }

    #[test]
    fn encodes_nul_and_surrogate_pairs() {
        assert_eq!(encode(""), b"");
        assert_eq!(encode("abc"), b"abc");
        assert_eq!(encode("a\0b"), b"a\xC0\x80b");
        assert_eq!(encode("\u{e9}\u{20ac}"), b"\xC3\xA9\xE2\x82\xAC");
        assert_eq!(encode("\u{1f600}"), b"\xED\xA0\xBD\xED\xB8\x80");
        assert_eq!(encode("\u{10ffff}"), b"\xED\xAF\xBF\xED\xBF\xBF");
        let mut buf = [0u8; 6];
        assert_eq!(encode_char('\u{7f}', &mut buf), 1);
        assert_eq!(encode_char('\u{80}', &mut buf), 2);
        assert_eq!(&buf[..2], b"\xC2\x80");
        assert_eq!(encode_char('\u{7ff}', &mut buf), 2);
        assert_eq!(encode_char('\u{800}', &mut buf), 3);
        assert_eq!(&buf[..3], b"\xE0\xA0\x80");
        assert_eq!(encode_char('\u{ffff}', &mut buf), 3);
        assert_eq!(&buf[..3], b"\xEF\xBF\xBF");
        assert_eq!(encode_char('\u{10000}', &mut buf), 6);
        assert_eq!(&buf, b"\xED\xA0\x80\xED\xB0\x80");
    }

    #[test]
    fn eq_str_compares_by_content() {
        assert!(eq_str(b"abc", "abc"));
        assert!(!eq_str(b"abc", "abd"));
        assert!(!eq_str(b"abc", "ab"));
        assert!(!eq_str(b"ab", "abc"));
        assert!(eq_str(b"a\xC0\x80b", "a\0b"));
        assert!(!eq_str(b"a\0b", "a\0b"), "a raw NUL is not the MUTF-8 NUL");
        assert!(eq_str(b"\xED\xA0\xBD\xED\xB8\x80", "\u{1f600}"));
        assert!(
            !eq_str(b"\xF0\x9F\x98\x80", "\u{1f600}"),
            "four-byte forms are not MUTF-8"
        );
        assert!(!eq_str(b"\xED\xA0\xBD\xED\xB8\x80x", "\u{1f600}"));
        assert!(!eq_str(b"\xED\xA0\xBD", "\u{1f600}"));
        assert!(eq_str(b"", ""));
    }

    #[test]
    fn cmp_utf16_orders_by_code_units_not_code_points() {
        let bmp_max = encode("\u{ffff}");
        let supplementary = encode("\u{10000}");
        assert_eq!(cmp_utf16(&supplementary, &bmp_max), Ordering::Less);
        assert_eq!(cmp_utf16(&bmp_max, &supplementary), Ordering::Greater);
        assert_eq!(cmp_utf16(b"a", b"a"), Ordering::Equal);
        assert_eq!(cmp_utf16(b"a", b"ab"), Ordering::Less);
        assert_eq!(cmp_utf16(b"b", b"ab"), Ordering::Greater);
        assert_eq!(cmp_utf16(&encode("\0"), b"a"), Ordering::Less);
        assert_eq!(cmp_utf16(b"", b"a"), Ordering::Less);
        // Byte order would put C0 80 (NUL) after an ASCII letter; unit order does not.
        assert_eq!(cmp_utf16(b"\xC0\x80", b"\x01"), Ordering::Less);
        assert!(b"\xC0\x80"[..] > b"\x01"[..]);
    }

    #[test]
    fn every_scalar_value_round_trips() {
        let mut s = String::new();
        for block in (0..=0x10_FFFFu32).step_by(256) {
            s.clear();
            s.extend((block..block + 256).filter_map(char::from_u32));
            let enc = encode(&s);
            assert_eq!(decode(&enc).as_deref(), Ok(s.as_str()), "block {block:#x}");
            assert_eq!(
                utf16_len(&enc),
                Ok(s.encode_utf16().count()),
                "block {block:#x}"
            );
            assert_eq!(decode_lossy(&enc), s, "block {block:#x}");
            assert!(eq_str(&enc, &s), "block {block:#x}");
            let units: Vec<u16> = Utf16Units::new(&enc).collect();
            let expect: Vec<u16> = s.encode_utf16().collect();
            assert_eq!(units, expect, "block {block:#x}");
            assert_eq!(cmp_utf16(&enc, &enc), Ordering::Equal);
        }
    }

    #[test]
    fn random_byte_soup_never_panics_and_lossy_agrees_with_strict() {
        let mut rng = dexrs_testkit::XorShift64::new(0xC0DE);
        for _ in 0..5_000 {
            let len = (rng.next_u32() % 12) as usize;
            let bytes: Vec<u8> = (0..len).map(|_| rng.next_u32() as u8).collect();
            let lossy = decode_lossy(&bytes);
            if let Ok(strict) = decode(&bytes) {
                assert_eq!(strict, lossy);
                assert_eq!(encode(&strict), bytes);
                assert_eq!(utf16_len(&bytes), Ok(strict.encode_utf16().count()));
            }
            let _ = utf16_len(&bytes);
            let _ = Utf16Units::new(&bytes).count();
        }
    }
}
