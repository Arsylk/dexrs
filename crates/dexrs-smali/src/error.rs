//! The error type of the disassembler.

use std::fmt;
use std::io;
use std::path::PathBuf;

use dexrs_format::Offset;

/// Result alias used throughout the crate.
pub type Result<T> = std::result::Result<T, Error>;

/// Everything that can stop the disassembly of a class.
///
/// A class is either printed whole or not at all: the first problem ends it
/// with one of these, and what the sink received up to then is a fragment.
/// The variants that come from the input carry the file offset of the item
/// at fault.
#[derive(Debug)]
#[non_exhaustive]
pub enum Error {
    /// An item of the DEX file could not be read.
    Format(dexrs_format::Error),
    /// An instruction of the code item at `code` could not be decoded.
    Insn {
        /// The `code_item`.
        code: Offset,
        /// What the decoder reported, with the position in code units.
        source: dexrs_insn::Error,
    },
    /// The input has a shape that has no smali spelling, which baksmali
    /// refuses as well: a type descriptor that is not one, a try block or
    /// handler outside the code, a call site whose linker is not an
    /// `invoke-static` handle, and the like.
    Malformed {
        /// The item at fault.
        at: Offset,
        /// What is wrong with it.
        what: &'static str,
    },
    /// The text sink refused a write ([`std::fmt::Write`] gives no reason).
    Write,
    /// Writing to an I/O sink or a file failed.
    Io {
        /// The file, when the error is about one.
        path: Option<PathBuf>,
        /// The error.
        source: io::Error,
    },
}

impl Error {
    /// The problem as a [`dexrs_format::Error`], for callers that report
    /// input problems with that one type: [`Format`](Self::Format) as it
    /// is, [`Insn`](Self::Insn) and [`Malformed`](Self::Malformed) as
    /// [`dexrs_format::Error::Malformed`] at the offending offset. `None`
    /// for the output errors [`Write`](Self::Write) and [`Io`](Self::Io).
    #[must_use]
    pub fn to_format_error(&self) -> Option<dexrs_format::Error> {
        match self {
            Self::Format(e) => Some(e.clone()),
            Self::Insn { code, source } => Some(dexrs_format::Error::Malformed {
                at: insn_offset(*code, source),
                what: "instruction cannot be decoded",
            }),
            &Self::Malformed { at, what } => Some(dexrs_format::Error::Malformed { at, what }),
            Self::Write | Self::Io { .. } => None,
        }
    }

    /// Whether the error is about the output rather than the input.
    #[must_use]
    pub const fn is_output(&self) -> bool {
        matches!(self, Self::Write | Self::Io { .. })
    }

    /// Whether the error says that no more output can be written at all,
    /// rather than concerning the one class or file it happened with: the
    /// text sink refused a write, or the file system is full, over its
    /// quota or read-only. A caller that writes a tree of files, as
    /// [`write_dex`](crate::write_dex) does, stops at such an error and goes
    /// on past any other, such as a file name the file system refuses.
    #[must_use]
    pub fn is_fatal(&self) -> bool {
        match self {
            Self::Write => true,
            Self::Io { source, .. } => matches!(
                source.kind(),
                io::ErrorKind::StorageFull
                    | io::ErrorKind::QuotaExceeded
                    | io::ErrorKind::ReadOnlyFilesystem
            ),
            Self::Format(_) | Self::Insn { .. } | Self::Malformed { .. } => false,
        }
    }
}

/// The file offset of the instruction an [`Error::Insn`] is about: the code
/// item's instructions start 16 bytes into it.
fn insn_offset(code: Offset, source: &dexrs_insn::Error) -> Offset {
    let unit = source.at().map_or(0, |at| at.0);
    unit.checked_mul(2)
        .and_then(|bytes| bytes.checked_add(16))
        .and_then(|rel| code.checked_add(rel))
        .unwrap_or(code)
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Format(e) => write!(f, "{e}"),
            Self::Insn { code, source } => {
                write!(
                    f,
                    "code item at {code}: instruction cannot be decoded: {source}"
                )
            }
            Self::Malformed { at, what } => write!(f, "malformed item at {at}: {what}"),
            Self::Write => f.write_str("the output sink refused a write"),
            Self::Io {
                path: Some(path),
                source,
            } => write!(f, "{}: {source}", path.display()),
            Self::Io { path: None, source } => write!(f, "writing output: {source}"),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Format(e) => Some(e),
            Self::Insn { source, .. } => Some(source),
            Self::Io { source, .. } => Some(source),
            Self::Malformed { .. } | Self::Write => None,
        }
    }
}

impl From<dexrs_format::Error> for Error {
    fn from(e: dexrs_format::Error) -> Self {
        Self::Format(e)
    }
}

impl From<fmt::Error> for Error {
    fn from(_: fmt::Error) -> Self {
        Self::Write
    }
}

impl From<io::Error> for Error {
    fn from(source: io::Error) -> Self {
        Self::Io { path: None, source }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::error::Error as _;

    #[test]
    fn insn_errors_locate_the_instruction() {
        let e = Error::Insn {
            code: Offset(0x100),
            source: dexrs_insn::Error::Truncated {
                at: dexrs_insn::CodeUnit(3),
                need: 2,
                have: 1,
            },
        };
        assert!(e.to_string().starts_with("code item at "), "{e}");
        assert!(e.source().is_some());
        match e.to_format_error() {
            Some(dexrs_format::Error::Malformed { at, .. }) => assert_eq!(at, Offset(0x116)),
            other => panic!("{other:?}"),
        }
        assert!(!e.is_output());
    }

    #[test]
    fn output_errors_have_no_format_error() {
        assert!(Error::Write.to_format_error().is_none());
        assert!(Error::Write.is_output());
        let e = Error::Io {
            path: Some(PathBuf::from("a/b.smali")),
            source: io::Error::from(io::ErrorKind::PermissionDenied),
        };
        assert!(e.to_string().starts_with("a/b.smali: "), "{e}");
        assert!(e.to_format_error().is_none());
        let e: Error = fmt::Error.into();
        assert!(matches!(e, Error::Write));
    }

    #[test]
    fn only_a_full_or_read_only_output_is_fatal() {
        let io = |kind| Error::Io {
            path: Some(PathBuf::from("a/b.smali")),
            source: io::Error::from(kind),
        };
        for kind in [
            io::ErrorKind::StorageFull,
            io::ErrorKind::QuotaExceeded,
            io::ErrorKind::ReadOnlyFilesystem,
        ] {
            assert!(io(kind).is_fatal(), "{kind:?}");
        }
        for kind in [
            io::ErrorKind::IsADirectory,
            io::ErrorKind::PermissionDenied,
            io::ErrorKind::NotFound,
            io::ErrorKind::Other,
        ] {
            assert!(!io(kind).is_fatal(), "{kind:?}");
        }
        // A file name the file system refuses (ENAMETOOLONG on Linux).
        let too_long = Error::Io {
            path: None,
            source: io::Error::from_raw_os_error(36),
        };
        assert!(!too_long.is_fatal());
        assert!(Error::Write.is_fatal());
        let input = Error::Malformed {
            at: Offset(1),
            what: "bad",
        };
        assert!(!input.is_fatal());
    }

    #[test]
    fn malformed_and_format_errors_convert() {
        let e = Error::Malformed {
            at: Offset(7),
            what: "bad",
        };
        assert_eq!(e.to_string(), "malformed item at 0x7: bad");
        assert!(matches!(
            e.to_format_error(),
            Some(dexrs_format::Error::Malformed {
                at: Offset(7),
                what: "bad"
            })
        ));
        let e: Error = dexrs_format::Error::InputTooLarge { len: 1 }.into();
        assert!(e.source().is_some());
        assert!(matches!(
            e.to_format_error(),
            Some(dexrs_format::Error::InputTooLarge { len: 1 })
        ));
    }
}
