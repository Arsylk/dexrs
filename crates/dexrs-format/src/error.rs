//! The one error type of this crate.
//!
//! Every variant carries enough context to locate the problem in the input:
//! an absolute byte offset, or a table and an index. Libraries never panic on
//! input; everything that reads bytes returns [`Result`].

use std::fmt;

use crate::ids::{NO_INDEX, Offset, TableKind};
use crate::map::MapItemType;

/// Result alias used throughout the crate.
pub type Result<T> = std::result::Result<T, Error>;

/// Why a byte sequence is not valid MUTF-8.
///
/// Carried by [`Error::BadMutf8`]. The rules are those of the ART DEX
/// verifier: one-, two- and three-byte forms only, no overlong forms except
/// `C0 80` for `U+0000`, no raw `NUL`. [`LoneSurrogate`](Self::LoneSurrogate)
/// is reported only by the strict decoder, because a lone surrogate is a
/// legal UTF-16 unit that merely cannot be represented in a Rust `String`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Mutf8Kind {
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
    /// The input ends in the middle of a multi-byte sequence.
    Truncated,
    /// A raw `0x00` byte; `U+0000` must be written as `C0 80`.
    Nul,
    /// A high surrogate not followed by a low one, or a low surrogate on
    /// its own (strict decoding only).
    LoneSurrogate,
}

impl fmt::Display for Mutf8Kind {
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

/// Everything that can go wrong while reading a DEX file.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Error {
    /// Fewer than `need` bytes are available at `at`.
    Truncated {
        /// Where the read started.
        at: Offset,
        /// How many bytes the read needed from `at`.
        need: usize,
    },
    /// The input exceeds the 4 GiB that 32-bit offsets can address.
    InputTooLarge {
        /// Length of the input.
        len: usize,
    },
    /// The first eight bytes are not `dex\n` followed by three digits and `NUL`.
    BadMagic {
        /// The eight bytes found.
        found: [u8; 8],
    },
    /// The magic is well formed but names a version this crate does not read.
    UnsupportedVersion {
        /// The three version digits found.
        found: [u8; 3],
    },
    /// `header_size` does not match the version.
    BadHeaderSize {
        /// The value found.
        found: u32,
        /// The value the version requires.
        expected: u32,
    },
    /// `endian_tag` is not `ENDIAN_CONSTANT`. Big-endian files
    /// (`REVERSE_ENDIAN_CONSTANT`) are not supported.
    BadEndianTag {
        /// The value found.
        found: u32,
    },
    /// `file_size` is smaller than the header or larger than the input.
    BadFileSize {
        /// The value found.
        file_size: u32,
        /// How many bytes were available for the logical file.
        available: usize,
    },
    /// `container_size` of a version 041 file does not fit the input or
    /// does not cover the logical file.
    BadContainerSize {
        /// The value found.
        container_size: u32,
        /// How many bytes were available.
        available: usize,
    },
    /// A header at `at` claims a different `header_offset` (version 041), or
    /// a pre-041 header was asked to open at a non-zero offset.
    HeaderOffsetMismatch {
        /// Where the header actually is.
        at: Offset,
        /// The `header_offset` the header claims.
        header_offset: u32,
    },
    /// A table of `count` records starting at `at` does not lie inside the file.
    TableOutOfRange {
        /// Which table.
        table: TableKind,
        /// Start of the table.
        at: Offset,
        /// Number of records the header or map claims.
        count: u32,
    },
    /// A malformed ULEB128 or SLEB128 value. The LEB128 readers of this
    /// crate follow ART, which ends a value after its fifth byte, so they
    /// report only [`Truncated`](Self::Truncated); the variant stays for
    /// API stability.
    BadLeb128 {
        /// Start of the value.
        at: Offset,
    },
    /// An index does not address a record of its table.
    IndexOutOfRange {
        /// Which table.
        table: TableKind,
        /// The index (`0xFFFF_FFFF` is `NO_INDEX`).
        idx: u32,
        /// Number of records in the table.
        len: u32,
    },
    /// Invalid MUTF-8. For the free functions of [`crate::mutf8`], `at` counts
    /// from the start of the given slice; for everything read through a
    /// [`Dex`](crate::Dex) it is an absolute file offset.
    BadMutf8 {
        /// Where the offending byte is.
        at: Offset,
        /// What is wrong with it.
        kind: Mutf8Kind,
    },
    /// A string's declared `utf16_size` does not match its data.
    Utf16LengthMismatch {
        /// Start of the string data item.
        at: Offset,
        /// The declared length.
        declared: u32,
        /// The length of the data.
        actual: u32,
    },
    /// A string is not a type descriptor. For
    /// [`TypeDescriptor::parse`](crate::TypeDescriptor::parse) `at` is zero;
    /// for everything read through a [`Dex`](crate::Dex) it is the string's
    /// data offset.
    BadTypeDescriptor {
        /// Start of the descriptor.
        at: Offset,
    },
    /// An item that the format requires to be aligned is not.
    Misaligned {
        /// The item's offset.
        at: Offset,
        /// The required alignment in bytes.
        align: u32,
    },
    /// An offset that must name an item of a map section does not: no item
    /// listed in the map starts at `at`, or the one that does is of another
    /// type. Reported by [`Dex::verify`](crate::Dex::verify), which requires
    /// every reference to land on an item of the section its type names.
    ItemMismatch {
        /// The offset.
        at: Offset,
        /// The type of item the reference requires.
        expected: MapItemType,
        /// The type of the item listed at `at`, or `None` when no listed
        /// item starts there.
        found: Option<MapItemType>,
    },
    /// An item is readable but violates a rule of the format. `what` names
    /// the rule.
    Malformed {
        /// The item's offset.
        at: Offset,
        /// The rule that is violated.
        what: &'static str,
    },
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Truncated { at, need } => {
                write!(f, "truncated input: need {need} bytes at {at}")
            }
            Self::InputTooLarge { len } => {
                write!(
                    f,
                    "input of {len} bytes exceeds the 4 GiB a DEX offset can address"
                )
            }
            Self::BadMagic { found } => {
                write!(f, "bad magic {}", found.escape_ascii())
            }
            Self::UnsupportedVersion { found } => {
                write!(f, "unsupported DEX version {}", found.escape_ascii())
            }
            Self::BadHeaderSize { found, expected } => {
                write!(f, "bad header_size {found:#x}, expected {expected:#x}")
            }
            Self::BadEndianTag { found } => {
                if *found == crate::header::REVERSE_ENDIAN_CONSTANT {
                    write!(
                        f,
                        "big-endian DEX files are not supported (endian_tag {found:#010x})"
                    )
                } else {
                    write!(f, "bad endian_tag {found:#010x}")
                }
            }
            Self::BadFileSize {
                file_size,
                available,
            } => {
                write!(
                    f,
                    "file_size {file_size} is not sane for {available} available bytes"
                )
            }
            Self::BadContainerSize {
                container_size,
                available,
            } => {
                write!(
                    f,
                    "container_size {container_size} is not sane for {available} available bytes"
                )
            }
            Self::HeaderOffsetMismatch { at, header_offset } => {
                write!(f, "header at {at} claims header_offset {header_offset:#x}")
            }
            Self::TableOutOfRange { table, at, count } => {
                write!(
                    f,
                    "{table} table of {count} records at {at} lies outside the file"
                )
            }
            Self::BadLeb128 { at } => write!(f, "bad LEB128 value at {at}"),
            Self::IndexOutOfRange { table, idx, len } => {
                if *idx == NO_INDEX {
                    write!(f, "{table} index NO_INDEX used where an index is required")
                } else {
                    write!(f, "{table} index {idx} out of range for {len} records")
                }
            }
            Self::BadMutf8 { at, kind } => write!(f, "bad MUTF-8 at {at}: {kind}"),
            Self::Utf16LengthMismatch {
                at,
                declared,
                actual,
            } => {
                write!(
                    f,
                    "string at {at} declares {declared} UTF-16 units but holds {actual}"
                )
            }
            Self::BadTypeDescriptor { at } => write!(f, "bad type descriptor at {at}"),
            Self::Misaligned { at, align } => {
                write!(f, "item at {at} is not {align}-byte aligned")
            }
            Self::ItemMismatch {
                at,
                expected,
                found: None,
            } => write!(f, "no {expected} listed in the map at {at}"),
            Self::ItemMismatch {
                at,
                expected,
                found: Some(found),
            } => write!(f, "{found} at {at} where a {expected} is required"),
            Self::Malformed { at, what } => write!(f, "malformed item at {at}: {what}"),
        }
    }
}

impl std::error::Error for Error {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn display_carries_offsets_and_tables() {
        let e = Error::Truncated {
            at: Offset(0x70),
            need: 4,
        };
        assert_eq!(e.to_string(), "truncated input: need 4 bytes at 0x70");
        let e = Error::IndexOutOfRange {
            table: TableKind::StringIds,
            idx: 7,
            len: 3,
        };
        assert_eq!(
            e.to_string(),
            "string_ids index 7 out of range for 3 records"
        );
        let e = Error::IndexOutOfRange {
            table: TableKind::TypeIds,
            idx: NO_INDEX,
            len: 3,
        };
        assert_eq!(
            e.to_string(),
            "type_ids index NO_INDEX used where an index is required"
        );
        let e = Error::BadMutf8 {
            at: Offset(5),
            kind: Mutf8Kind::BadStart { byte: 0xF0 },
        };
        assert_eq!(e.to_string(), "bad MUTF-8 at 0x5: invalid start byte 0xf0");
    }

    #[test]
    fn display_names_the_item_types_of_a_mismatch() {
        let e = Error::ItemMismatch {
            at: Offset(0x2C),
            expected: MapItemType::EncodedArrayItem,
            found: None,
        };
        assert_eq!(
            e.to_string(),
            "no encoded_array_item listed in the map at 0x2c"
        );
        let e = Error::ItemMismatch {
            at: Offset(0x95E),
            expected: MapItemType::TypeList,
            found: Some(MapItemType::StringDataItem),
        };
        assert_eq!(
            e.to_string(),
            "string_data_item at 0x95e where a type_list is required"
        );
    }

    #[test]
    fn display_distinguishes_reverse_endian() {
        let e = Error::BadEndianTag { found: 0x7856_3412 };
        assert!(e.to_string().contains("big-endian"));
        let e = Error::BadEndianTag { found: 1 };
        assert_eq!(e.to_string(), "bad endian_tag 0x00000001");
    }

    #[test]
    fn display_escapes_magic() {
        let e = Error::BadMagic {
            found: *b"xex\n035\0",
        };
        assert_eq!(e.to_string(), "bad magic xex\\n035\\x00");
        let e = Error::UnsupportedVersion { found: *b"042" };
        assert_eq!(e.to_string(), "unsupported DEX version 042");
    }

    #[test]
    fn error_is_std_error() {
        fn takes(_: &dyn std::error::Error) {}
        takes(&Error::BadLeb128 { at: Offset(1) });
    }
}
