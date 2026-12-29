//! The one error type of the command line tool, and the faults a command
//! records for one DEX file while it goes on with the others.

use std::fmt;
use std::io;

use crate::commands::render::Safe;

/// Result alias used throughout the crate.
pub type Result<T> = std::result::Result<T, Error>;

/// Everything that can make a command fail.
///
/// [`exit_code`](Self::exit_code) maps an error to the process exit code
/// the binary uses: 2 for a command line that could not be understood, 1
/// for everything else. The message ([`Display`](fmt::Display)) quotes
/// labels, paths and the messages of the lower layers, which can come from
/// the input, with control and layout characters escaped, so it is safe to
/// print on a terminal.
#[derive(Debug)]
#[non_exhaustive]
pub enum Error {
    /// The command line could not be understood.
    Usage(String),
    /// Writing the output failed.
    Io(io::Error),
    /// The input could not be opened, is not an artifact, or its DEX files
    /// could not be listed or opened.
    Open(dexrs_container::Error),
    /// Something in a DEX file could not be read while a command walked it.
    Format {
        /// The DEX file, by its entry label.
        entry: String,
        /// What the format layer reported.
        source: dexrs_format::Error,
    },
    /// A DEX file violates a rule of the format (`Dex::verify` failed).
    Invalid {
        /// The DEX file, by its entry label.
        entry: String,
        /// The first violation.
        source: dexrs_format::Error,
    },
    /// The header checksum of a DEX file does not match its bytes, and the
    /// command was not told to accept that.
    ChecksumMismatch {
        /// The DEX file, by its entry label.
        entry: String,
        /// The checksum the header stores.
        stored: u32,
        /// The Adler-32 checksum of the bytes the stored one covers.
        computed: u32,
    },
    /// No class of the artifact matched the `--class` filter.
    ClassNotFound {
        /// The descriptor that was looked for.
        class: String,
    },
    /// No DEX file of the artifact matched the `--entry` filter.
    EntryNotFound {
        /// The name that was looked for.
        entry: String,
    },
    /// The dump was written, but some items could not be read; each one is
    /// marked in the output.
    Incomplete {
        /// How many items failed.
        errors: u64,
    },
    /// An entry of an input of `classset` is not a class file that can be
    /// read.
    ClassFile {
        /// The input, a JAR, `.jmod` or `ct.sym`.
        input: String,
        /// The archive entry.
        entry: String,
        /// What the class-file reader reported.
        source: dexrs_classfile::Error,
    },
    /// A class read by `classset` cannot go into a class set.
    ClassRecord {
        /// The input, a JAR, `.jmod` or `ct.sym`.
        input: String,
        /// The archive entry the class was read from.
        entry: String,
        /// Why the set cannot hold it.
        source: dexrs_model::Error,
    },
    /// An input of `classset`, or a class set file, cannot be read or used.
    ClassSetInput {
        /// The file.
        input: String,
        /// Why, with the archive entry first when one entry is at fault.
        reason: String,
    },
    /// A class set could not be built, or a class set file does not hold
    /// one.
    ClassSet {
        /// The class set file.
        path: String,
        /// What the model reported.
        source: dexrs_model::Error,
    },
    /// The decompiler refused the run before writing anything: the hooks
    /// differ from those the plan was computed with, or a JVM helper failure
    /// stopped it (`docs/PLUGINS.md` §3.2).
    Decompile(dexrs_decompile::DecompileError),
    /// An LSP, MCP, or shared daemon server operation failed (`docs/DAEMON.md`).
    Server(String),
    /// `dexrs unpack` failed to recover any DEX payload.
    Unpack(String),
}

impl Error {
    /// The process exit code for this error: 2 for a usage error, 1 for
    /// every other failure.
    #[must_use]
    pub const fn exit_code(&self) -> u8 {
        match self {
            Self::Usage(_) => 2,
            _ => 1,
        }
    }

    /// Whether this is the error of writing to a closed pipe, which a
    /// command line tool reports silently.
    #[must_use]
    pub fn is_broken_pipe(&self) -> bool {
        matches!(self, Self::Io(e) if e.kind() == io::ErrorKind::BrokenPipe)
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", Safe(Message(self)))
    }
}

/// The message of an error, before it is made safe to print.
struct Message<'a>(&'a Error);

impl fmt::Display for Message<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.0 {
            Error::Usage(msg) | Error::Server(msg) | Error::Unpack(msg) => f.write_str(msg),
            Error::Io(e) => write!(f, "writing output: {e}"),
            Error::Open(e) => write!(f, "{e}"),
            Error::Format { entry, source } => write!(f, "{entry}: {source}"),
            Error::Invalid { entry, source } => write!(f, "{entry}: invalid DEX file: {source}"),
            Error::ChecksumMismatch {
                entry,
                stored,
                computed,
            } => write!(
                f,
                "{entry}: checksum mismatch: the header says {stored:#010x}, the file sums to \
                 {computed:#010x}"
            ),
            Error::ClassNotFound { class } => write!(f, "class {class} not found"),
            Error::EntryNotFound { entry } => write!(f, "no DEX entry named {entry}"),
            Error::Incomplete { errors } => write!(
                f,
                "dump incomplete: {errors} item{} could not be read (marked `!!` in the output)",
                if *errors == 1 { "" } else { "s" }
            ),
            Error::ClassFile {
                input,
                entry,
                source,
            } => write!(f, "{input}: {entry}: not a readable class file: {source}"),
            Error::ClassRecord {
                input,
                entry,
                source,
            } => write!(f, "{input}: {entry}: {source}"),
            Error::ClassSetInput { input, reason } => write!(f, "{input}: {reason}"),
            Error::ClassSet { path, source } => write!(f, "{path}: {source}"),
            Error::Decompile(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(e) => Some(e),
            Self::Open(e) => Some(e),
            Self::Format { source, .. } | Self::Invalid { source, .. } => Some(source),
            Self::ClassFile { source, .. } => Some(source),
            Self::ClassRecord { source, .. } | Self::ClassSet { source, .. } => Some(source),
            Self::Decompile(e) => Some(e),
            Self::Usage(_)
            | Self::ChecksumMismatch { .. }
            | Self::ClassNotFound { .. }
            | Self::EntryNotFound { .. }
            | Self::Incomplete { .. }
            | Self::ClassSetInput { .. }
            | Self::Server(_)
            | Self::Unpack(_) => None,
        }
    }
}

/// Something wrong with one DEX file of an artifact.
///
/// A command that finds a fault reports it in place and goes on with the
/// rest of its output; its summary keeps every fault, in load order, and
/// the first one, as [`to_error`](Self::to_error) turns it into an
/// [`Error`], is what the command fails with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fault {
    /// The DEX file, by its entry label.
    pub entry: String,
    /// What is wrong with it.
    pub kind: FaultKind,
}

/// What is wrong with a DEX file, see [`Fault`].
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum FaultKind {
    /// The file could not be opened: its header, its tables or its map
    /// list cannot be read.
    Unopened(dexrs_format::Error),
    /// `Dex::verify` rejected the file, with this first violation.
    Invalid(dexrs_format::Error),
    /// A class data or code item could not be read while the file was
    /// walked; this is the first one.
    Unreadable(dexrs_format::Error),
    /// The header checksum does not match the bytes it covers.
    Checksum {
        /// The checksum the header stores.
        stored: u32,
        /// The Adler-32 checksum of the bytes.
        computed: u32,
    },
}

impl Fault {
    /// The error a command that found this fault ends with:
    /// [`Error::Open`], [`Error::Invalid`], [`Error::Format`] or
    /// [`Error::ChecksumMismatch`].
    #[must_use]
    pub fn to_error(&self) -> Error {
        let entry = self.entry.clone();
        match &self.kind {
            FaultKind::Unopened(source) => Error::Open(dexrs_container::Error::Format {
                entry,
                source: source.clone(),
            }),
            FaultKind::Invalid(source) => Error::Invalid {
                entry,
                source: source.clone(),
            },
            FaultKind::Unreadable(source) => Error::Format {
                entry,
                source: source.clone(),
            },
            &FaultKind::Checksum { stored, computed } => Error::ChecksumMismatch {
                entry,
                stored,
                computed,
            },
        }
    }
}

impl From<dexrs_decompile::DecompileError> for Error {
    fn from(e: dexrs_decompile::DecompileError) -> Self {
        Self::Decompile(e)
    }
}

impl From<io::Error> for Error {
    fn from(e: io::Error) -> Self {
        Self::Io(e)
    }
}

impl From<dexrs_container::Error> for Error {
    fn from(e: dexrs_container::Error) -> Self {
        Self::Open(e)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::error::Error as _;

    #[test]
    fn exit_codes_follow_the_kind() {
        assert_eq!(Error::Usage("x".into()).exit_code(), 2);
        assert_eq!(Error::Incomplete { errors: 1 }.exit_code(), 1);
        assert_eq!(
            Error::ClassNotFound {
                class: "La;".into()
            }
            .exit_code(),
            1
        );
        let pipe = Error::Io(io::Error::from(io::ErrorKind::BrokenPipe));
        assert!(pipe.is_broken_pipe());
        assert_eq!(pipe.exit_code(), 1);
        assert!(!Error::Io(io::Error::from(io::ErrorKind::NotFound)).is_broken_pipe());
    }

    #[test]
    fn display_and_source() {
        let e = Error::Format {
            entry: "classes.dex".into(),
            source: dexrs_format::Error::InputTooLarge { len: 5 },
        };
        assert!(e.to_string().starts_with("classes.dex: "));
        assert!(e.source().is_some());
        let e = Error::Invalid {
            entry: "a.dex#1".into(),
            source: dexrs_format::Error::InputTooLarge { len: 5 },
        };
        assert!(e.to_string().starts_with("a.dex#1: invalid DEX file: "));
        assert_eq!(
            Error::Incomplete { errors: 1 }.to_string(),
            "dump incomplete: 1 item could not be read (marked `!!` in the output)"
        );
        assert!(
            Error::Incomplete { errors: 3 }
                .to_string()
                .starts_with("dump incomplete: 3 items")
        );
        assert_eq!(
            Error::EntryNotFound {
                entry: "classes9.dex".into()
            }
            .to_string(),
            "no DEX entry named classes9.dex"
        );
        assert!(Error::Usage("bad".into()).source().is_none());
        let e: Error = io::Error::from(io::ErrorKind::NotFound).into();
        assert!(e.to_string().starts_with("writing output: "));
        assert!(e.source().is_some());
    }

    #[test]
    fn messages_are_safe_to_print() {
        let e = Error::Invalid {
            entry: "a\u{1b}[2J\n.dex".into(),
            source: dexrs_format::Error::InputTooLarge { len: 5 },
        };
        assert!(
            e.to_string()
                .starts_with("a\\u001b[2J\\n.dex: invalid DEX file: "),
            "{e}"
        );
        // A message that echoes the command line, too; backslashes stay.
        let e = Error::Usage("unknown option `--\u{202e}x\\`".into());
        assert_eq!(e.to_string(), "unknown option `--\\u202ex\\`");
    }

    #[test]
    fn class_set_errors_name_input_and_entry_safely() {
        let e = Error::ClassFile {
            input: "a.jar".into(),
            entry: "x\u{1b}.class".into(),
            source: dexrs_classfile::Error::InputTooLarge { len: 5 },
        };
        assert!(
            e.to_string()
                .starts_with("a.jar: x\\u001b.class: not a readable class file: "),
            "{e}"
        );
        assert!(e.source().is_some());
        assert_eq!(e.exit_code(), 1);
        let e = Error::ClassRecord {
            input: "a.jar".into(),
            entry: "A.class".into(),
            source: dexrs_model::Error::FrameworkAfterFinish,
        };
        assert!(e.to_string().starts_with("a.jar: A.class: "), "{e}");
        assert!(e.source().is_some());
        let e = Error::ClassSetInput {
            input: "ct.sym".into(),
            reason: "has no class for release 3".into(),
        };
        assert_eq!(e.to_string(), "ct.sym: has no class for release 3");
        assert!(e.source().is_none());
        let e = Error::ClassSet {
            path: "out.dxcs".into(),
            source: dexrs_model::Error::FrameworkAfterFinish,
        };
        assert!(e.to_string().starts_with("out.dxcs: "), "{e}");
        assert!(e.source().is_some());
    }

    #[test]
    fn faults_become_the_errors_of_their_kind() {
        let source = dexrs_format::Error::InputTooLarge { len: 5 };
        let fault = |kind| Fault {
            entry: "classes2.dex".into(),
            kind,
        };
        let e = fault(FaultKind::Unopened(source.clone())).to_error();
        assert!(
            matches!(&e, Error::Open(dexrs_container::Error::Format { entry, .. })
                if entry == "classes2.dex"),
            "{e:?}"
        );
        let e = fault(FaultKind::Invalid(source.clone())).to_error();
        assert!(matches!(e, Error::Invalid { .. }), "{e:?}");
        let e = fault(FaultKind::Unreadable(source)).to_error();
        assert!(matches!(e, Error::Format { .. }), "{e:?}");
        let e = fault(FaultKind::Checksum {
            stored: 1,
            computed: 0xabcd,
        })
        .to_error();
        assert_eq!(
            e.to_string(),
            "classes2.dex: checksum mismatch: the header says 0x00000001, the file sums to \
             0x0000abcd"
        );
        assert_eq!(e.exit_code(), 1);
        assert!(e.source().is_none());
    }
}
