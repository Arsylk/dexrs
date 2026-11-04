//! Input artifacts: a DEX file, a ZIP archive (APK, AAB or AAB module, JAR)
//! or a version 041 DEX container.
//!
//! [`Artifact::open`] reads or memory-maps a file ([`Bytes`]), recognises it
//! by its magic, and for a ZIP archive validates the central directory.
//! [`Artifact::dex_entries`] then lists the logical DEX files in load order,
//! `classes.dex`, `classes2.dex`, ..., `classes10.dex`, with every version
//! 041 container split into its logical files. A [`DexEntry`] opens a
//! [`dexrs_format::Dex`] over its bytes. [`Artifact::sha256`] and
//! [`DexEntry::sha256`] hash the artifact and its DEX files for cache keys.
//! See `docs/ARCHITECTURE.md` §4.3.
//!
//! # Zero copy
//!
//! Files of [`Bytes::MAP_THRESHOLD`] bytes or more are memory-mapped. A DEX
//! file stored uncompressed in an archive is a borrowed range of those
//! bytes; only deflated entries are inflated into memory of their own. The
//! memory map is the only `unsafe` code in the workspace, in one function of
//! [`bytes`].
//!
//! # What is accepted
//!
//! By default an archive is read as Android reads it, so that an application
//! that installs and runs can be analysed even when it was packed to defeat
//! other tools: the [`zip`] module lists the rules, which are those of the
//! platform's `libziparchive`. What Android tolerates is reported instead of
//! refused: a CRC-32 mismatch ([`DexEntry::crc_ok`]), the encryption bit
//! ([`ZipEntry::is_encrypted`]), DEX entries whose data overlaps
//! ([`DexEntry::overlaps`]) and DEX files that the runtime would not load
//! ([`DexEntry::is_art_loadable`]). [`ZipLimits::strict`] refuses all of them
//! but the last.
//!
//! Inflating is bounded by [`ZipLimits`], so a hostile archive produces an
//! error, never an allocation it did not earn with real compressed data.
//!
//! # Example
//!
//! ```no_run
//! # fn main() -> Result<(), Box<dyn std::error::Error>> {
//! let artifact = dexrs_container::Artifact::open("app.apk")?;
//! for entry in artifact.dex_entries()? {
//!     let dex = entry.open()?;
//!     println!("{}: {} classes", entry.name(), dex.class_defs().len());
//! }
//! # Ok(()) }
//! ```

// `unsafe_code` is denied by the workspace lints. The single memory-map
// function in `bytes.rs` allows it for itself and documents its safety
// argument there.
// Tests assert on inputs they built themselves, so unwrap, indexing and panic are the intended
// failure mode there. The lints stay on for the library build, which --all-targets also runs.
#![cfg_attr(
    test,
    allow(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::indexing_slicing,
        clippy::panic
    )
)]

use std::fmt::{self, Write as _};
use std::path::PathBuf;

pub mod artifact;
pub mod bytes;
pub mod zip;

pub use artifact::{Artifact, ArtifactKind, DexEntry, classes_dex_number};
pub use bytes::Bytes;
pub use zip::{
    CompressionMethod, ZipArchive, ZipData, ZipEntries, ZipEntry, ZipErrorKind, ZipLimits, crc32,
};

/// Result alias used throughout the crate.
pub type Result<T> = std::result::Result<T, Error>;

/// Everything that can go wrong while opening an artifact or reading its
/// DEX files.
#[derive(Debug)]
#[non_exhaustive]
pub enum Error {
    /// A file could not be opened, inspected or read.
    Io {
        /// The file.
        path: PathBuf,
        /// What the operating system reported.
        source: std::io::Error,
    },
    /// A ZIP archive or one of its entries was rejected.
    Zip {
        /// The entry's name, or `None` when the archive as a whole is at fault.
        entry: Option<String>,
        /// Position of the entry's record in the central directory, from
        /// zero, when one entry is at fault.
        index: Option<usize>,
        /// Where that record starts in the archive.
        record_offset: Option<u64>,
        /// Why it was rejected.
        reason: ZipErrorKind,
    },
    /// The input starts with neither the DEX magic nor a ZIP signature.
    NotAnArtifact {
        /// The file, or the name the bytes were given.
        path: PathBuf,
        /// The first four bytes, zero-filled when the input is shorter.
        magic: [u8; 4],
        /// Length of the input in bytes.
        len: u64,
    },
    /// The logical DEX files of a version 041 container could not be listed.
    Format {
        /// The DEX file: an archive entry's name, or the artifact's file name.
        entry: String,
        /// What the format layer reported.
        source: dexrs_format::Error,
    },
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io { path, source } => write!(f, "{}: {source}", path.display()),
            Self::Zip {
                entry: Some(entry),
                index,
                record_offset,
                reason,
            } => {
                write!(f, "ZIP entry {entry:?}")?;
                match (index, record_offset) {
                    (Some(index), Some(at)) => write!(f, " (record {index} at {at:#x})")?,
                    (Some(index), None) => write!(f, " (record {index})")?,
                    (None, Some(at)) => write!(f, " (record at {at:#x})")?,
                    (None, None) => {}
                }
                write!(f, ": {reason}")
            }
            Self::Zip {
                entry: None,
                reason,
                ..
            } => write!(f, "ZIP archive: {reason}"),
            Self::NotAnArtifact { path, len: 0, .. } => {
                write!(
                    f,
                    "{}: empty file, not a DEX file, ZIP archive or DEX container",
                    path.display()
                )
            }
            Self::NotAnArtifact { path, magic, len } => {
                let shown = usize::try_from(*len).map_or(magic.len(), |l| l.min(magic.len()));
                write!(
                    f,
                    "{}: not a DEX file, ZIP archive or DEX container (starts with \"{}\")",
                    path.display(),
                    magic.get(..shown).unwrap_or(magic).escape_ascii()
                )
            }
            Self::Format { entry, source } => write!(f, "{}: {source}", Escaped(entry)),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io { source, .. } => Some(source),
            Self::Format { source, .. } => Some(source),
            Self::Zip { .. } | Self::NotAnArtifact { .. } => None,
        }
    }
}

/// Text read from an input, displayed with its control characters and
/// Unicode direction controls escaped as `{:?}` escapes them (`\u{1b}`,
/// `\n`), so that it cannot drive a terminal, and every other character as
/// it is, without quotes. Archive entry names may hold any bytes.
pub(crate) struct Escaped<'a>(pub(crate) &'a str);

impl fmt::Display for Escaped<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for c in self.0.chars() {
            if c.is_control() {
                write!(f, "{}", c.escape_debug())?;
            } else if is_direction_control(c) {
                write!(f, "\\u{{{:x}}}", u32::from(c))?;
            } else {
                f.write_char(c)?;
            }
        }
        Ok(())
    }
}

/// The Unicode bidirectional formatting characters, which reorder how the
/// text around them is shown.
const fn is_direction_control(c: char) -> bool {
    matches!(
        c,
        '\u{061C}' | '\u{200E}' | '\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}'
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::error::Error as _;

    #[test]
    fn display_names_the_entry_and_the_reason() {
        let e = Error::Zip {
            entry: Some("classes2.dex".to_owned()),
            index: Some(3),
            record_offset: Some(0x1234),
            reason: ZipErrorKind::BadCrc {
                expected: 0x87F3_DBE9,
                actual: 1,
            },
        };
        assert_eq!(
            e.to_string(),
            "ZIP entry \"classes2.dex\" (record 3 at 0x1234): CRC-32 mismatch: the archive \
             declares 0x87f3dbe9, the data has 0x00000001"
        );
        let e = Error::Zip {
            entry: Some("x".to_owned()),
            index: None,
            record_offset: None,
            reason: ZipErrorKind::Encrypted,
        };
        assert_eq!(
            e.to_string(),
            "ZIP entry \"x\": encrypted entries are not supported"
        );
        let e = Error::Zip {
            entry: None,
            index: None,
            record_offset: None,
            reason: ZipErrorKind::NoEndOfCentralDirectory,
        };
        assert_eq!(
            e.to_string(),
            "ZIP archive: no end of central directory record ends the file"
        );
        assert!(e.source().is_none());
    }

    #[test]
    fn display_of_not_an_artifact_shows_the_magic() {
        let e = Error::NotAnArtifact {
            path: PathBuf::from("x.bin"),
            magic: *b"dey\n",
            len: 100,
        };
        assert_eq!(
            e.to_string(),
            "x.bin: not a DEX file, ZIP archive or DEX container (starts with \"dey\\n\")"
        );
        let e = Error::NotAnArtifact {
            path: PathBuf::from("y"),
            magic: [b'a', b'b', 0, 0],
            len: 2,
        };
        assert!(e.to_string().ends_with("(starts with \"ab\")"), "{e}");
        let e = Error::NotAnArtifact {
            path: PathBuf::from("z"),
            magic: [0; 4],
            len: 0,
        };
        assert!(e.to_string().starts_with("z: empty file"), "{e}");
    }

    #[test]
    fn io_and_format_errors_expose_their_source() {
        let e = Error::Io {
            path: PathBuf::from("/nope"),
            source: std::io::Error::new(std::io::ErrorKind::NotFound, "gone"),
        };
        assert_eq!(e.to_string(), "/nope: gone");
        assert!(e.source().is_some());
        let e = Error::Format {
            entry: "classes.dex".to_owned(),
            source: dexrs_format::Error::BadMagic {
                found: *b"xex\n041\0",
            },
        };
        assert_eq!(e.to_string(), "classes.dex: bad magic xex\\n041\\x00");
        assert!(e.source().is_some());
    }

    #[test]
    fn names_cannot_drive_a_terminal() {
        let hostile = "\u{1b}]0;owned\u{7}\u{1b}[2J/x\u{9b}\u{202e}gpj.dex\tok\n";
        let shown = Escaped(hostile).to_string();
        assert_eq!(
            shown,
            "\\u{1b}]0;owned\\u{7}\\u{1b}[2J/x\\u{9b}\\u{202e}gpj.dex\\tok\\n"
        );
        assert!(
            !shown
                .chars()
                .any(|c| c.is_control() || is_direction_control(c))
        );
        // Ordinary names, Unicode and quotes included, are shown as they are.
        for plain in [
            "classes.dex",
            "base/dex/classes2.dex",
            "caf\u{e9}/\"q\"\\'.dex",
            "",
        ] {
            assert_eq!(Escaped(plain).to_string(), plain);
        }
        let e = Error::Format {
            entry: "\u{1b}[31mred\u{1b}[0m/classes2.dex".to_owned(),
            source: dexrs_format::Error::BadMagic { found: [0; 8] },
        };
        assert!(
            e.to_string()
                .starts_with("\\u{1b}[31mred\\u{1b}[0m/classes2.dex: "),
            "{e}"
        );
    }

    #[test]
    fn public_types_are_send_and_sync() {
        fn check<T: Send + Sync>() {}
        check::<Error>();
        check::<Bytes>();
        check::<Artifact>();
        check::<DexEntry<'static>>();
        check::<ZipArchive<'static>>();
        check::<ZipEntry<'static>>();
        check::<ZipData<'static>>();
    }
}
