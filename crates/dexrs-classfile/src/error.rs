//! The one error type of this crate.
//!
//! Every variant carries the byte position in the class file where the
//! problem is, as a [`ClassOffset`]. Nothing in this crate panics on input;
//! everything that reads bytes returns [`Result`].

use std::fmt;

use crate::pool::{CpIndex, CpTag};

/// Result alias used throughout the crate.
pub type Result<T> = std::result::Result<T, Error>;

/// A byte position in a class file, counted from its first byte.
///
/// Displayed in hexadecimal (`0x1a`). Class files are at most 4 GiB here:
/// [`ClassFile::parse`](crate::ClassFile::parse) refuses larger inputs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct ClassOffset(pub u32);

impl ClassOffset {
    /// The offset of slice position `at`, saturating at `u32::MAX` (inputs
    /// that large are refused before any position is reported).
    #[inline]
    pub fn saturating_from(at: usize) -> Self {
        Self(u32::try_from(at).unwrap_or(u32::MAX))
    }

    /// The offset as a slice position.
    #[inline]
    pub const fn get(self) -> usize {
        self.0 as usize
    }
}

impl fmt::Display for ClassOffset {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:#x}", self.0)
    }
}

/// Why a byte sequence is not valid modified UTF-8 (JVMS §4.4.7).
///
/// Carried by [`Error::BadMutf8`]. The rules are those of the `HotSpot`
/// format checker: one-, two- and three-byte forms only, no overlong forms
/// except `C0 80` for `U+0000`, no raw `NUL`. A lone surrogate is a legal
/// UTF-16 unit and passes [`CpUtf8::utf16`](crate::CpUtf8::utf16); only
/// [`CpUtf8::to_str`](crate::CpUtf8::to_str), whose result is a Rust
/// string, reports [`LoneSurrogate`](Self::LoneSurrogate).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Mutf8Defect {
    /// A byte that cannot start a sequence (`10xxxxxx` or `1111xxxx`).
    BadStart {
        /// The offending byte.
        byte: u8,
    },
    /// A byte inside a multi-byte sequence that is not `10xxxxxx`.
    BadContinuation {
        /// The offending byte.
        byte: u8,
    },
    /// A two- or three-byte form that encodes a value representable in
    /// fewer bytes (other than `C0 80`).
    Overlong,
    /// The bytes end in the middle of a multi-byte sequence.
    Truncated,
    /// A raw `0x00` byte; `U+0000` must be written as `C0 80`.
    Nul,
    /// A high surrogate not followed by a low one, or a low surrogate on its
    /// own, where a Rust string was asked for.
    LoneSurrogate,
}

impl fmt::Display for Mutf8Defect {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::BadStart { byte } => write!(f, "invalid start byte {byte:#04x}"),
            Self::BadContinuation { byte } => write!(f, "invalid continuation byte {byte:#04x}"),
            Self::Overlong => f.write_str("overlong encoding"),
            Self::Truncated => f.write_str("truncated multi-byte sequence"),
            Self::Nul => f.write_str("raw NUL byte"),
            Self::LoneSurrogate => f.write_str("lone surrogate"),
        }
    }
}

/// Everything that can go wrong while reading a class file.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Error {
    /// Fewer than `need` bytes are left in the file at `at`.
    Truncated {
        /// Where the read started.
        at: ClassOffset,
        /// How many bytes the read needed from `at`.
        need: usize,
    },
    /// The input exceeds the 4 GiB that a [`ClassOffset`] can address.
    InputTooLarge {
        /// Length of the input.
        len: usize,
    },
    /// The first four bytes are not `CA FE BA BE`.
    BadMagic {
        /// The four bytes found, big-endian.
        found: u32,
    },
    /// Bytes follow the last attribute of the class.
    TrailingBytes {
        /// Where the extra bytes start.
        at: ClassOffset,
        /// How many there are.
        count: usize,
    },
    /// A constant pool entry has a tag that JVMS §4.4 does not define.
    BadCpTag {
        /// Where the entry starts.
        at: ClassOffset,
        /// The entry's index.
        index: CpIndex,
        /// The tag byte found.
        tag: u8,
    },
    /// A constant pool index read at `at` is zero where an entry is
    /// required, or not below `constant_pool_count`.
    CpIndexOutOfRange {
        /// Where the index was read.
        at: ClassOffset,
        /// The index.
        index: CpIndex,
        /// `constant_pool_count`.
        count: u16,
    },
    /// A constant pool index read at `at` names an entry of the wrong kind,
    /// or the unusable slot that follows a `Long` or `Double` entry.
    CpWrongKind {
        /// Where the index was read.
        at: ClassOffset,
        /// The index.
        index: CpIndex,
        /// What the reference requires, such as `"Utf8"` or `"Class"`.
        expected: &'static str,
        /// The entry's tag, or `None` for the slot after a `Long` or
        /// `Double`.
        found: Option<CpTag>,
    },
    /// A `MethodHandle` entry has a `reference_kind` outside `1..=9`.
    BadMethodHandleKind {
        /// Where the kind byte is.
        at: ClassOffset,
        /// The kind found.
        kind: u8,
    },
    /// Invalid modified UTF-8. `at` is the position of the offending byte.
    BadMutf8 {
        /// Where the offending byte is.
        at: ClassOffset,
        /// What is wrong with it.
        defect: Mutf8Defect,
    },
    /// Decoding the content of the `name` attribute needs `need` bytes at
    /// `at`, past the end `end` that its `attribute_length` declares.
    AttributeOverrun {
        /// The attribute.
        name: &'static str,
        /// Where the read started.
        at: ClassOffset,
        /// How many bytes it needed.
        need: usize,
        /// Where the attribute ends.
        end: ClassOffset,
    },
    /// The content of the `name` attribute ends at `at`, before the end
    /// `end` that its `attribute_length` declares.
    AttributeUnderrun {
        /// The attribute.
        name: &'static str,
        /// Where the content ends.
        at: ClassOffset,
        /// Where the attribute ends.
        end: ClassOffset,
    },
    /// A second `name` attribute where JVMS §4.7 allows at most one.
    DuplicateAttribute {
        /// The attribute.
        name: &'static str,
        /// Where the second one starts.
        at: ClassOffset,
    },
    /// An `element_value` with a tag that JVMS §4.7.16.1 does not define.
    BadElementTag {
        /// Where the tag is.
        at: ClassOffset,
        /// The tag found.
        tag: u8,
    },
    /// Annotations or arrays in element values nest deeper than `limit`.
    TooDeep {
        /// Where the element value that crosses the limit starts.
        at: ClassOffset,
        /// The limit, [`MAX_ELEMENT_DEPTH`](crate::MAX_ELEMENT_DEPTH).
        limit: usize,
    },
    /// A structure is readable but violates a rule of the format. `what`
    /// names the rule.
    Malformed {
        /// Where the structure starts.
        at: ClassOffset,
        /// The rule that is violated.
        what: &'static str,
    },
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Truncated { at, need } => {
                write!(f, "truncated class file: need {need} bytes at {at}")
            }
            Self::InputTooLarge { len } => write!(
                f,
                "input of {len} bytes exceeds the 4 GiB a class file offset can address"
            ),
            Self::BadMagic { found } => write!(f, "bad magic {found:#010x}"),
            Self::TrailingBytes { at, count } => {
                write!(f, "{count} bytes follow the class file's end at {at}")
            }
            Self::BadCpTag { at, index, tag } => {
                write!(
                    f,
                    "constant pool entry {index} at {at} has unknown tag {tag}"
                )
            }
            Self::CpIndexOutOfRange { at, index, count } => write!(
                f,
                "constant pool index {index} read at {at} is out of range for count {count}"
            ),
            Self::CpWrongKind {
                at,
                index,
                expected,
                found: Some(found),
            } => write!(
                f,
                "constant pool index {index} read at {at} names a {found} entry where a {expected} is required"
            ),
            Self::CpWrongKind {
                at,
                index,
                expected,
                found: None,
            } => write!(
                f,
                "constant pool index {index} read at {at} names the unusable slot after a Long or Double where a {expected} is required"
            ),
            Self::BadMethodHandleKind { at, kind } => {
                write!(f, "bad method handle reference kind {kind} at {at}")
            }
            Self::BadMutf8 { at, defect } => write!(f, "bad modified UTF-8 at {at}: {defect}"),
            Self::AttributeOverrun {
                name,
                at,
                need,
                end,
            } => write!(
                f,
                "{name} attribute: reading {need} bytes at {at} passes its end at {end}"
            ),
            Self::AttributeUnderrun { name, at, end } => write!(
                f,
                "{name} attribute: content ends at {at} but the attribute ends at {end}"
            ),
            Self::DuplicateAttribute { name, at } => {
                write!(f, "second {name} attribute at {at}")
            }
            Self::BadElementTag { at, tag } => {
                write!(f, "bad element_value tag {} at {at}", tag.escape_ascii())
            }
            Self::TooDeep { at, limit } => write!(
                f,
                "element value at {at} nests annotations or arrays deeper than {limit}"
            ),
            Self::Malformed { at, what } => write!(f, "malformed class file at {at}: {what}"),
        }
    }
}

impl std::error::Error for Error {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn display_carries_positions() {
        let e = Error::Truncated {
            at: ClassOffset(0x1a),
            need: 2,
        };
        assert_eq!(e.to_string(), "truncated class file: need 2 bytes at 0x1a");
        let e = Error::CpWrongKind {
            at: ClassOffset(8),
            index: CpIndex(3),
            expected: "Utf8",
            found: Some(CpTag::Integer),
        };
        assert_eq!(
            e.to_string(),
            "constant pool index #3 read at 0x8 names a Integer entry where a Utf8 is required"
        );
        let e = Error::CpWrongKind {
            at: ClassOffset(8),
            index: CpIndex(4),
            expected: "Class",
            found: None,
        };
        assert!(e.to_string().contains("unusable slot"));
        let e = Error::BadMutf8 {
            at: ClassOffset(5),
            defect: Mutf8Defect::BadStart { byte: 0xF0 },
        };
        assert_eq!(
            e.to_string(),
            "bad modified UTF-8 at 0x5: invalid start byte 0xf0"
        );
        let e = Error::BadElementTag {
            at: ClassOffset(9),
            tag: b'x',
        };
        assert_eq!(e.to_string(), "bad element_value tag x at 0x9");
        let e = Error::BadMagic { found: 0xCAFE_D00D };
        assert_eq!(e.to_string(), "bad magic 0xcafed00d");
    }

    #[test]
    fn offsets_saturate_and_display_in_hex() {
        assert_eq!(
            ClassOffset::saturating_from(usize::MAX),
            ClassOffset(u32::MAX)
        );
        assert_eq!(ClassOffset(255).to_string(), "0xff");
        assert_eq!(ClassOffset(7).get(), 7);
    }

    #[test]
    fn error_is_std_error() {
        fn takes(_: &dyn std::error::Error) {}
        takes(&Error::InputTooLarge { len: 1 });
    }
}
