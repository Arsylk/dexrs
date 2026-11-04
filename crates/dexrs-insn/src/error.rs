//! The error type of this crate.

use core::fmt;

use crate::insn::CodeUnit;

/// Everything that can go wrong while decoding an instruction or a payload.
///
/// Every variant except [`CodeTooLarge`](Error::CodeTooLarge) carries the code unit `at`
/// where the problem was detected: where the instruction or payload starts, the position
/// that was asked for, or, for [`OddLength`](Error::OddLength), the incomplete code unit
/// at the end of the code. [`Error::at`] reads it from any variant. `CodeTooLarge` is
/// about the length of the whole slice and has no position. Counts are in 16-bit code
/// units unless a field says otherwise.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Error {
    /// `at` is not inside the code, which holds `len` code units.
    OffsetOutOfBounds {
        /// The requested position.
        at: CodeUnit,
        /// The length of the code in code units.
        len: u32,
    },
    /// The instruction or payload at `at` needs `need` code units but only `have` remain.
    Truncated {
        /// Where the instruction starts.
        at: CodeUnit,
        /// Code units the instruction occupies according to its format or header.
        need: u32,
        /// Code units left in the code from `at` onwards.
        have: u32,
    },
    /// A `fill-array-data` payload declares more data than any code item can hold.
    PayloadTooLarge {
        /// Where the payload starts.
        at: CodeUnit,
        /// The declared element width in bytes.
        element_width: u16,
        /// The declared number of elements.
        element_count: u32,
    },
    /// A `fill-array-data` payload declares elements of zero bytes, so the element count
    /// of its header, up to 2^32 - 1, stands for no data at all. The decoder still sizes
    /// such a payload from its header, so a linear sweep steps over it; only parsing its
    /// contents fails.
    BadElementWidth {
        /// Where the payload starts.
        at: CodeUnit,
        /// The declared element width in bytes.
        element_width: u16,
    },
    /// A register-list instruction (formats 35c and 45cc) declares more than five registers.
    RegisterCount {
        /// Where the instruction starts.
        at: CodeUnit,
        /// The declared register count.
        count: u8,
    },
    /// A register range (formats 3rc and 4rcc) extends past register `v65535`.
    RegisterRange {
        /// Where the instruction starts.
        at: CodeUnit,
        /// The first register of the range.
        first: u16,
        /// The number of registers in the range.
        count: u8,
    },
    /// The code unit at `at` is none of the three payload identifiers.
    NotAPayload {
        /// Where a payload was expected.
        at: CodeUnit,
        /// The code unit actually found.
        found: u16,
    },
    /// The payload at `at` is not of the kind that was expected there.
    WrongPayload {
        /// Where the payload starts.
        at: CodeUnit,
        /// The identifier of the expected payload kind.
        expected: u16,
        /// The code unit actually found.
        found: u16,
    },
    /// A payload starts at an odd code unit; the format requires 4-byte alignment.
    UnalignedPayload {
        /// Where the payload starts.
        at: CodeUnit,
    },
    /// The code slice has an odd number of bytes, so its last byte is not a code unit.
    OddLength {
        /// The code unit the trailing byte would begin, `bytes / 2`: where a linear sweep
        /// stops.
        at: CodeUnit,
        /// The length of the slice in bytes.
        bytes: usize,
    },
    /// The code slice holds more code units than a code item can (`u32::MAX`).
    CodeTooLarge {
        /// The length of the slice in bytes.
        bytes: usize,
    },
}

/// The result type of this crate.
pub type Result<T> = core::result::Result<T, Error>;

impl Error {
    /// The code unit the error was detected at, so that a caller can locate any error
    /// without matching every variant; `None` only for [`Error::CodeTooLarge`], which
    /// concerns the whole slice.
    pub const fn at(self) -> Option<CodeUnit> {
        match self {
            Error::OffsetOutOfBounds { at, .. }
            | Error::Truncated { at, .. }
            | Error::PayloadTooLarge { at, .. }
            | Error::BadElementWidth { at, .. }
            | Error::RegisterCount { at, .. }
            | Error::RegisterRange { at, .. }
            | Error::NotAPayload { at, .. }
            | Error::WrongPayload { at, .. }
            | Error::UnalignedPayload { at }
            | Error::OddLength { at, .. } => Some(at),
            Error::CodeTooLarge { .. } => None,
        }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Error::OffsetOutOfBounds { at, len } => {
                write!(f, "code unit {at} is outside the code ({len} code units)")
            }
            Error::Truncated { at, need, have } => write!(
                f,
                "instruction at {at} needs {need} code units but only {have} remain"
            ),
            Error::PayloadTooLarge {
                at,
                element_width,
                element_count,
            } => write!(
                f,
                "fill-array-data payload at {at} declares {element_count} elements of \
                 {element_width} bytes, more than a code item can hold"
            ),
            Error::BadElementWidth { at, element_width } => write!(
                f,
                "fill-array-data payload at {at} declares elements of {element_width} bytes; \
                 an element has at least one byte"
            ),
            Error::RegisterCount { at, count } => {
                write!(
                    f,
                    "instruction at {at} declares {count} registers, the limit is 5"
                )
            }
            Error::RegisterRange { at, first, count } => write!(
                f,
                "instruction at {at} uses the register range v{first}..+{count}, which leaves \
                 the 16-bit register space"
            ),
            Error::NotAPayload { at, found } => {
                write!(
                    f,
                    "code unit {found:#06x} at {at} is not a payload identifier"
                )
            }
            Error::WrongPayload {
                at,
                expected,
                found,
            } => write!(
                f,
                "payload at {at} has identifier {found:#06x}, expected {expected:#06x}"
            ),
            Error::UnalignedPayload { at } => {
                write!(f, "payload at {at} is not 4-byte aligned")
            }
            Error::OddLength { at, bytes } => {
                write!(
                    f,
                    "code of {bytes} bytes has a trailing byte at {at} that is not a whole \
                     code unit"
                )
            }
            Error::CodeTooLarge { bytes } => {
                write!(
                    f,
                    "code of {bytes} bytes has more than 4294967295 code units"
                )
            }
        }
    }
}

impl core::error::Error for Error {}

#[cfg(test)]
mod tests {
    use super::*;
    use std::string::ToString;

    #[test]
    fn messages_name_the_position() {
        let e = Error::Truncated {
            at: CodeUnit(0x12),
            need: 3,
            have: 1,
        };
        assert_eq!(
            e.to_string(),
            "instruction at 0012 needs 3 code units but only 1 remain"
        );
        let e = Error::WrongPayload {
            at: CodeUnit(4),
            expected: 0x0100,
            found: 0x0200,
        };
        assert_eq!(
            e.to_string(),
            "payload at 0004 has identifier 0x0200, expected 0x0100"
        );
        let e = Error::NotAPayload {
            at: CodeUnit(4),
            found: 0x0e00,
        };
        assert_eq!(
            e.to_string(),
            "code unit 0x0e00 at 0004 is not a payload identifier"
        );
        let e = Error::BadElementWidth {
            at: CodeUnit(6),
            element_width: 0,
        };
        assert_eq!(
            e.to_string(),
            "fill-array-data payload at 0006 declares elements of 0 bytes; an element has at \
             least one byte"
        );
        let e = Error::OddLength {
            at: CodeUnit(1),
            bytes: 3,
        };
        assert_eq!(
            e.to_string(),
            "code of 3 bytes has a trailing byte at 0001 that is not a whole code unit"
        );
    }

    #[test]
    fn every_variant_but_code_too_large_has_a_position() {
        let at = CodeUnit(7);
        let positioned = [
            Error::OffsetOutOfBounds { at, len: 7 },
            Error::Truncated {
                at,
                need: 3,
                have: 1,
            },
            Error::PayloadTooLarge {
                at,
                element_width: 0xffff,
                element_count: u32::MAX,
            },
            Error::BadElementWidth {
                at,
                element_width: 0,
            },
            Error::RegisterCount { at, count: 6 },
            Error::RegisterRange {
                at,
                first: 0xffff,
                count: 2,
            },
            Error::NotAPayload { at, found: 0x000e },
            Error::WrongPayload {
                at,
                expected: 0x0100,
                found: 0x0200,
            },
            Error::UnalignedPayload { at },
            Error::OddLength { at, bytes: 15 },
        ];
        for e in positioned {
            assert_eq!(e.at(), Some(at), "{e:?}");
            assert!(e.to_string().contains("0007"), "{e}");
        }
        assert_eq!(Error::CodeTooLarge { bytes: usize::MAX }.at(), None);
    }

    #[test]
    fn error_is_a_std_error() {
        fn takes(_: &dyn core::error::Error) {}
        takes(&Error::OddLength {
            at: CodeUnit(1),
            bytes: 3,
        });
    }
}
