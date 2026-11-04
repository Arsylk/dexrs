//! `string_data_item` and [`DexStr`], a borrowed MUTF-8 string.

use std::borrow::Cow;
use std::cmp::Ordering;
use std::fmt;
use std::hash::{Hash, Hasher};

use crate::bytes::{find_nul, off, uleb128};
use crate::error::{Error, Result};
use crate::ids::Offset;
use crate::mutf8::{self, Utf16Units};

/// A string of the file: its raw MUTF-8 bytes (without the terminator) and
/// its declared UTF-16 length.
///
/// Decoding is explicit and fallible; comparisons use the raw bytes, which
/// is exact because MUTF-8 is a canonical encoding of UTF-16. Comparing with
/// a `str` re-encodes the `str` on the fly, so `U+0000` and supplementary
/// characters compare correctly without allocating.
#[derive(Clone, Copy)]
pub struct DexStr<'a> {
    bytes: &'a [u8],
    utf16_len: u32,
    at: Offset,
    data_at: Offset,
}

impl<'a> DexStr<'a> {
    /// Parses the `string_data_item` at `at` in `file`: a ULEB128 UTF-16
    /// length, the MUTF-8 bytes, and a `NUL` terminator.
    pub fn parse(file: &'a [u8], at: Offset) -> Result<Self> {
        let (utf16_len, n) = uleb128(file, at.as_usize())?;
        let data_start = at.as_usize() + n;
        let rest = file.get(data_start..).unwrap_or(&[]);
        let len = find_nul(rest).ok_or(Error::Truncated {
            at: off(data_start),
            need: rest.len() + 1,
        })?;
        Ok(Self {
            bytes: rest.get(..len).unwrap_or(&[]),
            utf16_len,
            at,
            data_at: off(data_start),
        })
    }

    /// Wraps raw MUTF-8 bytes that are not part of a file. The UTF-16 length
    /// is computed (lossily) and the offsets are zero.
    #[must_use]
    pub fn from_mutf8(bytes: &'a [u8]) -> Self {
        let utf16_len = u32::try_from(Utf16Units::new(bytes).count()).unwrap_or(u32::MAX);
        Self {
            bytes,
            utf16_len,
            at: Offset(0),
            data_at: Offset(0),
        }
    }

    /// The raw MUTF-8 bytes, without the terminator.
    #[must_use]
    pub const fn as_bytes(&self) -> &'a [u8] {
        self.bytes
    }

    /// The declared length in UTF-16 code units.
    #[must_use]
    pub const fn utf16_len(&self) -> u32 {
        self.utf16_len
    }

    /// Offset of the `string_data_item` (its length field).
    #[must_use]
    pub const fn offset(&self) -> Offset {
        self.at
    }

    /// Offset of the first byte of string data.
    #[must_use]
    pub const fn data_offset(&self) -> Offset {
        self.data_at
    }

    /// Length of the raw bytes.
    #[must_use]
    pub const fn len(&self) -> usize {
        self.bytes.len()
    }

    /// Whether the string is empty.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.bytes.is_empty()
    }

    /// Decodes strictly: well-formed MUTF-8 with paired surrogates.
    pub fn decode(&self) -> Result<String> {
        mutf8::decode_at(self.bytes, self.data_at)
    }

    /// Decodes with `U+FFFD` for anything invalid. Borrows when the bytes
    /// are plain UTF-8.
    #[must_use]
    pub fn to_string_lossy(&self) -> Cow<'a, str> {
        mutf8::decode_lossy(self.bytes)
    }

    /// The UTF-16 code units, lossily.
    #[must_use]
    pub fn utf16_units(&self) -> Utf16Units<'a> {
        Utf16Units::new(self.bytes)
    }

    /// Checks that the bytes are well-formed MUTF-8 (lone surrogates
    /// allowed) and that the declared UTF-16 length matches.
    pub fn validate(&self) -> Result<()> {
        let actual = mutf8::utf16_len_at(self.bytes, self.data_at)?;
        let actual = u32::try_from(actual).unwrap_or(u32::MAX);
        if actual != self.utf16_len {
            return Err(Error::Utf16LengthMismatch {
                at: self.at,
                declared: self.utf16_len,
                actual,
            });
        }
        Ok(())
    }

    /// Orders by UTF-16 code units, the order `string_ids` must follow.
    #[must_use]
    pub fn cmp_utf16(&self, other: &DexStr<'_>) -> Ordering {
        mutf8::cmp_utf16(self.bytes, other.bytes)
    }
}

impl PartialEq for DexStr<'_> {
    fn eq(&self, other: &Self) -> bool {
        self.bytes == other.bytes
    }
}

impl Eq for DexStr<'_> {}

impl Hash for DexStr<'_> {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.bytes.hash(state);
    }
}

impl PartialEq<str> for DexStr<'_> {
    fn eq(&self, other: &str) -> bool {
        mutf8::eq_str(self.bytes, other)
    }
}

impl PartialEq<&str> for DexStr<'_> {
    fn eq(&self, other: &&str) -> bool {
        mutf8::eq_str(self.bytes, other)
    }
}

impl PartialEq<[u8]> for DexStr<'_> {
    fn eq(&self, other: &[u8]) -> bool {
        self.bytes == other
    }
}

impl PartialEq<&[u8]> for DexStr<'_> {
    fn eq(&self, other: &&[u8]) -> bool {
        self.bytes == *other
    }
}

impl<const N: usize> PartialEq<[u8; N]> for DexStr<'_> {
    fn eq(&self, other: &[u8; N]) -> bool {
        self.bytes == other
    }
}

impl<const N: usize> PartialEq<&[u8; N]> for DexStr<'_> {
    fn eq(&self, other: &&[u8; N]) -> bool {
        self.bytes == *other
    }
}

impl fmt::Display for DexStr<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        mutf8::fmt_lossy(self.bytes, f)
    }
}

impl fmt::Debug for DexStr<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "DexStr({:?})", self.to_string_lossy())
    }
}

/// Builds a `string_data_item` for tests: ULEB128 length, bytes, `NUL`.
#[cfg(test)]
pub(crate) fn string_data(utf16_len: u32, bytes: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    crate::bytes::encode_uleb128(utf16_len, &mut out);
    out.extend_from_slice(bytes);
    out.push(0);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::Mutf8Kind;

    #[test]
    fn parses_string_data_items() {
        let mut file = vec![0xAA; 3];
        file.extend(string_data(5, b"hello"));
        file.extend(string_data(2, b"\xED\xA0\xBD\xED\xB8\x80"));
        file.extend(string_data(0, b""));
        let s = DexStr::parse(&file, Offset(3)).unwrap();
        assert_eq!(s.as_bytes(), b"hello");
        assert_eq!(s.utf16_len(), 5);
        assert_eq!(s.offset(), Offset(3));
        assert_eq!(s.data_offset(), Offset(4));
        assert_eq!(s.len(), 5);
        assert!(!s.is_empty());
        assert_eq!(s.decode().as_deref(), Ok("hello"));
        assert_eq!(s.to_string_lossy(), "hello");
        assert_eq!(s.to_string(), "hello");
        assert_eq!(format!("{s:?}"), "DexStr(\"hello\")");
        assert_eq!(s.validate(), Ok(()));
        let e = DexStr::parse(&file, Offset(10)).unwrap();
        assert_eq!(e.utf16_len(), 2);
        assert_eq!(e.decode().as_deref(), Ok("\u{1f600}"));
        assert_eq!(e.utf16_units().collect::<Vec<_>>(), [0xD83D, 0xDE00]);
        assert_eq!(e.validate(), Ok(()));
        let z = DexStr::parse(&file, Offset(18)).unwrap();
        assert!(z.is_empty());
        assert_eq!(z.decode().as_deref(), Ok(""));
        assert_eq!(z.validate(), Ok(()));
    }

    #[test]
    fn missing_terminator_and_bad_length_are_errors() {
        let file = [0x02, b'a', b'b'];
        assert_eq!(
            DexStr::parse(&file, Offset(0)),
            Err(Error::Truncated {
                at: Offset(1),
                need: 3
            })
        );
        assert_eq!(
            DexStr::parse(&file, Offset(3)),
            Err(Error::Truncated {
                at: Offset(3),
                need: 1
            })
        );
        assert_eq!(
            DexStr::parse(&file, Offset(9)),
            Err(Error::Truncated {
                at: Offset(9),
                need: 1
            })
        );
        // A five-byte length ends after its fifth byte, as in ART.
        let file = [0x80, 0x80, 0x80, 0x80, 0x80, 0x00];
        let s = DexStr::parse(&file, Offset(0)).unwrap();
        assert_eq!((s.utf16_len(), s.len(), s.data_offset()), (0, 0, Offset(5)));
        let file = string_data(3, b"ab");
        let s = DexStr::parse(&file, Offset(0)).unwrap();
        assert_eq!(
            s.validate(),
            Err(Error::Utf16LengthMismatch {
                at: Offset(0),
                declared: 3,
                actual: 2
            })
        );
        let mut file = vec![0u8; 4];
        file.extend(string_data(2, b"a\xC3"));
        let s = DexStr::parse(&file, Offset(4)).unwrap();
        assert_eq!(s.as_bytes(), b"a\xC3");
        assert_eq!(
            s.validate(),
            Err(Error::BadMutf8 {
                at: Offset(7),
                kind: Mutf8Kind::Truncated
            })
        );
        assert_eq!(
            s.decode(),
            Err(Error::BadMutf8 {
                at: Offset(7),
                kind: Mutf8Kind::Truncated
            })
        );
        assert_eq!(s.to_string_lossy(), "a\u{fffd}");
    }

    #[test]
    fn comparisons_use_content() {
        let a = DexStr::from_mutf8(b"a\xC0\x80b");
        assert_eq!(a.utf16_len(), 3);
        assert_eq!(a, "a\0b");
        assert_eq!(a, *"a\0b");
        assert!(a != "a");
        assert_eq!(a, b"a\xC0\x80b");
        let slice: &[u8] = b"a\xC0\x80b";
        assert_eq!(a, slice);
        assert_eq!(a, *slice);
        let item = string_data(3, b"a\xC0\x80b");
        let b = DexStr::parse(&item, Offset(0)).unwrap();
        assert_eq!(a, b, "offsets do not take part in equality");
        let emoji = DexStr::from_mutf8(b"\xED\xA0\xBD\xED\xB8\x80");
        assert_eq!(emoji, "\u{1f600}");
        assert_eq!(
            emoji.cmp_utf16(&DexStr::from_mutf8(b"\xEF\xBF\xBF")),
            Ordering::Less
        );
        let mut h1 = std::collections::hash_map::DefaultHasher::new();
        let mut h2 = std::collections::hash_map::DefaultHasher::new();
        a.hash(&mut h1);
        b.hash(&mut h2);
        assert_eq!(h1.finish(), h2.finish());
    }

    #[test]
    fn display_is_lossy_and_allocation_free_for_ascii() {
        let s = DexStr::from_mutf8(b"caf\xC3\xA9 \xFF");
        assert_eq!(s.to_string(), "caf\u{e9} \u{fffd}");
        assert_eq!(format!("{s:?}"), "DexStr(\"caf\u{e9} \u{fffd}\")");
    }
}
