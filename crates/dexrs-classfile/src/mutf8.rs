//! Modified UTF-8 strings of the constant pool (JVMS §4.4.7).
//!
//! A [`CpUtf8`] borrows the raw bytes of a `CONSTANT_Utf8` entry. Nothing is
//! decoded until asked: [`CpUtf8::utf16`] yields the UTF-16 code units the
//! JVM sees, lone surrogates included; [`CpUtf8::to_str`] gives a Rust
//! string and fails on malformed bytes or a lone surrogate;
//! [`CpUtf8::to_string_lossy`] never fails. Comparisons use the raw bytes.

use std::borrow::Cow;
use std::fmt;
use std::hash::{Hash, Hasher};

use crate::error::{ClassOffset, Error, Mutf8Defect, Result};
use crate::pool::CpIndex;

/// The bytes of a `CONSTANT_Utf8` entry, with where they are.
///
/// Equality and hashing compare the bytes only, not the pool index or the
/// position, like every type of this crate that refers to the constant
/// pool: two references are equal when they denote the same string.
#[derive(Clone, Copy)]
pub struct CpUtf8<'a> {
    bytes: &'a [u8],
    at: ClassOffset,
    index: CpIndex,
}

impl<'a> CpUtf8<'a> {
    /// The string of entry `index` whose bytes are `bytes`, starting at
    /// file position `at`.
    pub(crate) const fn new(bytes: &'a [u8], at: ClassOffset, index: CpIndex) -> Self {
        Self { bytes, at, index }
    }

    /// The raw modified UTF-8 bytes.
    #[inline]
    pub const fn as_bytes(&self) -> &'a [u8] {
        self.bytes
    }

    /// The length of the raw bytes.
    #[inline]
    pub const fn len(&self) -> usize {
        self.bytes.len()
    }

    /// Whether the string is empty.
    #[inline]
    pub const fn is_empty(&self) -> bool {
        self.bytes.is_empty()
    }

    /// The index of the `CONSTANT_Utf8` entry.
    #[inline]
    pub const fn index(&self) -> CpIndex {
        self.index
    }

    /// Where the bytes start in the class file (after the entry's tag and
    /// length).
    #[inline]
    pub const fn offset(&self) -> ClassOffset {
        self.at
    }

    /// The UTF-16 code units the bytes encode, each checked as it is
    /// decoded. A lone surrogate is a code unit like any other here.
    pub fn utf16(&self) -> Mutf8Units<'a> {
        Mutf8Units {
            bytes: self.bytes,
            pos: 0,
            at: self.at,
            failed: false,
        }
    }

    /// The string, borrowed when the bytes are plain UTF-8 (no `NUL`, no
    /// supplementary character). Fails on malformed bytes and on a lone
    /// surrogate, which a Rust string cannot hold, with the position of the
    /// offending byte.
    pub fn to_str(&self) -> Result<Cow<'a, str>> {
        // Valid UTF-8 without NUL and without four-byte forms is valid
        // modified UTF-8 with the same meaning: from_utf8 already rejects
        // overlong forms (C0 80 included) and encoded surrogates.
        if let Ok(s) = std::str::from_utf8(self.bytes) {
            if !self.bytes.iter().any(|&b| b == 0 || b >= 0xF0) {
                return Ok(Cow::Borrowed(s));
            }
        }
        let mut out = String::with_capacity(self.bytes.len());
        let mut pos = 0;
        while pos < self.bytes.len() {
            let (unit, len) =
                unit_at(self.bytes, pos).map_err(|(p, defect)| self.error(p, defect))?;
            let ch = if is_high(unit) {
                let low = unit_at(self.bytes, pos + len)
                    .ok()
                    .filter(|&(u, _)| is_low(u));
                match low {
                    Some((low, low_len)) => {
                        pos += low_len;
                        combine(unit, low)
                    }
                    None => return Err(self.error(pos, Mutf8Defect::LoneSurrogate)),
                }
            } else {
                char::from_u32(u32::from(unit))
                    .ok_or_else(|| self.error(pos, Mutf8Defect::LoneSurrogate))?
            };
            out.push(ch);
            pos += len;
        }
        Ok(Cow::Owned(out))
    }

    /// The string with every malformed sequence and lone surrogate replaced
    /// by `U+FFFD`. Decoding resumes at the byte after the one that failed.
    pub fn to_string_lossy(&self) -> Cow<'a, str> {
        if let Ok(s) = self.to_str() {
            return s;
        }
        let mut out = String::with_capacity(self.bytes.len());
        let mut pos = 0;
        while pos < self.bytes.len() {
            let Ok((unit, len)) = unit_at(self.bytes, pos) else {
                out.push(char::REPLACEMENT_CHARACTER);
                pos += 1;
                continue;
            };
            if is_high(unit) {
                if let Ok((low, low_len)) = unit_at(self.bytes, pos + len) {
                    if is_low(low) {
                        out.push(combine(unit, low));
                        pos += len + low_len;
                        continue;
                    }
                }
            }
            out.push(char::from_u32(u32::from(unit)).unwrap_or(char::REPLACEMENT_CHARACTER));
            pos += len;
        }
        Cow::Owned(out)
    }

    /// Checks that the bytes are well-formed modified UTF-8, as the format
    /// checker of `HotSpot` does: lone surrogates pass.
    pub fn validate(&self) -> Result<()> {
        self.utf16().try_for_each(|u| u.map(|_| ()))
    }

    fn error(&self, pos: usize, defect: Mutf8Defect) -> Error {
        let at = self
            .at
            .get()
            .checked_add(pos)
            .map_or(ClassOffset(u32::MAX), ClassOffset::saturating_from);
        Error::BadMutf8 { at, defect }
    }
}

impl PartialEq for CpUtf8<'_> {
    fn eq(&self, other: &Self) -> bool {
        self.bytes == other.bytes
    }
}

impl Eq for CpUtf8<'_> {}

impl Hash for CpUtf8<'_> {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.bytes.hash(state);
    }
}

impl fmt::Display for CpUtf8<'_> {
    /// The string, lossily decoded.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.to_string_lossy())
    }
}

impl fmt::Debug for CpUtf8<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}{:?}", self.index, self.to_string_lossy())
    }
}

/// The UTF-16 code units of a [`CpUtf8`]; see [`CpUtf8::utf16`]. Yields one
/// error at the first malformed byte and then ends.
#[derive(Debug, Clone)]
pub struct Mutf8Units<'a> {
    bytes: &'a [u8],
    pos: usize,
    at: ClassOffset,
    failed: bool,
}

impl Iterator for Mutf8Units<'_> {
    type Item = Result<u16>;

    fn next(&mut self) -> Option<Self::Item> {
        if self.failed || self.pos >= self.bytes.len() {
            return None;
        }
        match unit_at(self.bytes, self.pos) {
            Ok((unit, len)) => {
                self.pos += len;
                Some(Ok(unit))
            }
            Err((pos, defect)) => {
                self.failed = true;
                let at = self
                    .at
                    .get()
                    .checked_add(pos)
                    .map_or(ClassOffset(u32::MAX), ClassOffset::saturating_from);
                Some(Err(Error::BadMutf8 { at, defect }))
            }
        }
    }
}

impl std::iter::FusedIterator for Mutf8Units<'_> {}

#[inline]
const fn is_high(unit: u16) -> bool {
    matches!(unit, 0xD800..=0xDBFF)
}

#[inline]
const fn is_low(unit: u16) -> bool {
    matches!(unit, 0xDC00..=0xDFFF)
}

/// The supplementary character of a surrogate pair.
fn combine(high: u16, low: u16) -> char {
    let c = 0x1_0000 + ((u32::from(high) - 0xD800) << 10) + (u32::from(low) - 0xDC00);
    char::from_u32(c).unwrap_or(char::REPLACEMENT_CHARACTER)
}

/// Decodes the code unit at `pos`, returning it with its encoded length, or
/// the position of the offending byte and what is wrong with it.
fn unit_at(bytes: &[u8], pos: usize) -> std::result::Result<(u16, usize), (usize, Mutf8Defect)> {
    let Some(&b0) = bytes.get(pos) else {
        return Err((pos, Mutf8Defect::Truncated));
    };
    let cont = |i: usize| -> std::result::Result<u16, (usize, Mutf8Defect)> {
        match bytes.get(pos + i) {
            None => Err((pos, Mutf8Defect::Truncated)),
            Some(&b) if b & 0xC0 == 0x80 => Ok(u16::from(b & 0x3F)),
            Some(&b) => Err((pos + i, Mutf8Defect::BadContinuation { byte: b })),
        }
    };
    match b0 {
        0 => Err((pos, Mutf8Defect::Nul)),
        0x01..=0x7F => Ok((u16::from(b0), 1)),
        0xC0..=0xDF => {
            let v = (u16::from(b0 & 0x1F) << 6) | cont(1)?;
            if v != 0 && v < 0x80 {
                return Err((pos, Mutf8Defect::Overlong));
            }
            Ok((v, 2))
        }
        0xE0..=0xEF => {
            let v = (u16::from(b0 & 0x0F) << 12) | (cont(1)? << 6) | cont(2)?;
            if v < 0x800 {
                return Err((pos, Mutf8Defect::Overlong));
            }
            Ok((v, 3))
        }
        _ => Err((pos, Mutf8Defect::BadStart { byte: b0 })),
    }
}

/// Encodes `s` as modified UTF-8: `U+0000` as `C0 80`, supplementary
/// characters as two three-byte surrogates.
pub fn encode_mutf8(s: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(s.len());
    for unit in s.encode_utf16() {
        push_unit(unit, &mut out);
    }
    out
}

/// Appends the modified UTF-8 encoding of one UTF-16 code unit, which may be
/// a lone surrogate.
pub fn push_mutf8_unit(unit: u16, out: &mut Vec<u8>) {
    push_unit(unit, out);
}

fn push_unit(unit: u16, out: &mut Vec<u8>) {
    match unit {
        0x01..=0x7F => out.push(unit as u8),
        0x00 | 0x80..=0x7FF => {
            out.push(0xC0 | (unit >> 6) as u8);
            out.push(0x80 | (unit & 0x3F) as u8);
        }
        _ => {
            out.push(0xE0 | (unit >> 12) as u8);
            out.push(0x80 | ((unit >> 6) & 0x3F) as u8);
            out.push(0x80 | (unit & 0x3F) as u8);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(bytes: &[u8]) -> CpUtf8<'_> {
        CpUtf8::new(bytes, ClassOffset(100), CpIndex(7))
    }

    #[test]
    fn plain_utf8_is_borrowed() {
        let bytes = "java/lang/Object é".as_bytes();
        let v = s(bytes);
        assert!(matches!(
            v.to_str().unwrap(),
            Cow::Borrowed("java/lang/Object é")
        ));
        assert_eq!(v.len(), bytes.len());
        assert!(!v.is_empty());
        assert_eq!(v.index(), CpIndex(7));
        assert_eq!(v.offset(), ClassOffset(100));
        assert_eq!(v.to_string(), "java/lang/Object é");
    }

    #[test]
    fn nul_and_supplementary_characters_decode() {
        let text = "a\u{0}b\u{1F600}c";
        let bytes = encode_mutf8(text);
        assert_eq!(
            bytes,
            [
                b'a', 0xC0, 0x80, b'b', 0xED, 0xA0, 0xBD, 0xED, 0xB8, 0x80, b'c'
            ]
        );
        let v = s(&bytes);
        assert_eq!(v.to_str().unwrap(), text);
        assert_eq!(
            v.utf16().collect::<Result<Vec<_>>>().unwrap(),
            text.encode_utf16().collect::<Vec<_>>()
        );
        v.validate().unwrap();
    }

    #[test]
    fn lone_surrogates_are_units_but_not_strings() {
        let mut bytes = b"x".to_vec();
        push_mutf8_unit(0xD800, &mut bytes);
        bytes.push(b'y');
        let v = s(&bytes);
        assert_eq!(
            v.utf16().collect::<Result<Vec<_>>>().unwrap(),
            [u16::from(b'x'), 0xD800, u16::from(b'y')]
        );
        v.validate().unwrap();
        assert_eq!(
            v.to_str(),
            Err(Error::BadMutf8 {
                at: ClassOffset(101),
                defect: Mutf8Defect::LoneSurrogate
            })
        );
        assert_eq!(v.to_string_lossy(), "x\u{FFFD}y");
        // A low surrogate on its own.
        let mut bytes = Vec::new();
        push_mutf8_unit(0xDC00, &mut bytes);
        assert!(s(&bytes).to_str().is_err());
        assert_eq!(s(&bytes).to_string_lossy(), "\u{FFFD}");
    }

    #[test]
    fn malformed_bytes_report_the_offending_position() {
        let cases: &[(&[u8], usize, Mutf8Defect)] = &[
            (b"a\0", 1, Mutf8Defect::Nul),
            (&[b'a', 0x80], 1, Mutf8Defect::BadStart { byte: 0x80 }),
            (
                &[0xF0, 0x9F, 0x98, 0x80],
                0,
                Mutf8Defect::BadStart { byte: 0xF0 },
            ),
            (&[0xC1, 0x81], 0, Mutf8Defect::Overlong),
            (&[0xE0, 0x81, 0x81], 0, Mutf8Defect::Overlong),
            (&[0xC3], 0, Mutf8Defect::Truncated),
            (&[0xE2, 0x82], 0, Mutf8Defect::Truncated),
            (
                &[0xC3, 0x41],
                1,
                Mutf8Defect::BadContinuation { byte: 0x41 },
            ),
            (
                &[0xE2, 0x82, 0x41],
                2,
                Mutf8Defect::BadContinuation { byte: 0x41 },
            ),
        ];
        for &(bytes, pos, defect) in cases {
            let want = Error::BadMutf8 {
                at: ClassOffset(100 + pos as u32),
                defect,
            };
            let v = s(bytes);
            assert_eq!(v.to_str(), Err(want.clone()), "{bytes:x?}");
            assert_eq!(v.validate(), Err(want), "{bytes:x?}");
            let lossy = v.to_string_lossy();
            assert!(lossy.contains('\u{FFFD}'), "{bytes:x?}: {lossy}");
        }
    }

    #[test]
    fn units_stop_after_the_first_error() {
        let v = s(&[b'a', 0xFF, b'b']);
        let units: Vec<_> = v.utf16().collect();
        assert_eq!(units.len(), 2);
        assert!(units[0].is_ok());
        assert!(units[1].is_err());
    }

    #[test]
    fn equality_compares_bytes_only() {
        let a = CpUtf8::new(b"abc", ClassOffset(1), CpIndex(1));
        let b = CpUtf8::new(b"abc", ClassOffset(9), CpIndex(4));
        assert_eq!(a, b);
        let mut set = std::collections::HashSet::new();
        set.insert(a);
        assert!(set.contains(&b));
        assert_ne!(a, CpUtf8::new(b"abd", ClassOffset(1), CpIndex(1)));
        assert_eq!(format!("{a:?}"), "#1\"abc\"");
    }

    #[test]
    fn every_unit_round_trips() {
        let mut bytes = Vec::new();
        for unit in 0..=u16::MAX {
            bytes.clear();
            push_mutf8_unit(unit, &mut bytes);
            let v = s(&bytes);
            let units = v.utf16().collect::<Result<Vec<_>>>().unwrap();
            assert_eq!(units, [unit]);
        }
    }
}
