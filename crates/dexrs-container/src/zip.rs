//! A reader for ZIP archives: APK, AAB module, JAR.
//!
//! The reader finds the end of central directory record (scanning back over
//! a comment of up to 65535 bytes), follows the zip64 locator and record when
//! the 32-bit fields overflow, and iterates the central directory lazily.
//! Stored and deflated entries are read, with or without a data descriptor;
//! entries of any other method are listed but cannot be read.
//!
//! # What is accepted
//!
//! By default the reader accepts what Android accepts. It makes the checks
//! of the platform's `libziparchive` (`system/libziparchive/zip_archive.cc`),
//! through which ART loads the DEX files of an APK, and no others, so that a
//! packed or deliberately malformed application that installs and runs can
//! still be read:
//!
//! - Opening reads the entry count, the size and the offset of the central
//!   directory from the end of central directory record, or from the zip64
//!   record when one of them holds the sentinel (`0xFFFF`, `0xFFFF_FFFF`), or
//!   when the comment has the largest length, 65535 bytes, and a zip64
//!   locator precedes the record. Disk numbers, the entry count of the
//!   current disk and the size field of the zip64 record play no part.
//! - Listing fails only on a structural fault, after which the walk stops:
//!   a record without its signature, a name, extra field or comment that runs
//!   past the directory, a zip64 local header offset that the extra field
//!   does not resolve, a local header offset at or past the directory.
//!   Everything else a record claims (its sizes, its disk number, where its
//!   data ends) is checked when that entry is read, so one damaged entry
//!   never hides the others.
//! - Reading an entry checks what `libziparchive`'s `FindEntry` checks: the
//!   local header's signature and name, its CRC-32 and sizes unless it
//!   announces a data descriptor, and that the data lies before the central
//!   directory. The compression method is the central directory's; the local
//!   header's is not compared. General purpose bit 0, which marks encryption,
//!   is information only ([`ZipEntry::is_encrypted`]): the data is read as it
//!   is, and a really encrypted entry then fails as a corrupt stream or as a
//!   file that is not a DEX file. A stored entry's data is its uncompressed
//!   size in bytes, the bytes `libziparchive` copies; both of its sizes must
//!   fit before the central directory.
//! - A CRC-32 mismatch never refuses data: `libziparchive` is built with its
//!   CRC checks disabled (`kCrcChecksEnabled = false`), and ART maps a stored
//!   DEX file without reading it. [`ZipEntry::read_checked`] computes the
//!   CRC-32 and reports the result instead.
//!
//! [`ZipLimits::strict`] turns each of these tolerances into an error: disk
//! numbers other than zero and differing entry counts
//! ([`ZipErrorKind::MultiDisk`]); a malformed zip64 record size; any fault
//! of a record, which then stops the walk where the record is listed, as a
//! structural fault does; the encryption bit ([`ZipErrorKind::Encrypted`]);
//! a local header whose method or encryption bit disagrees with the central
//! directory ([`ZipErrorKind::LocalHeaderMismatch`]); a stored entry whose
//! sizes differ ([`ZipErrorKind::StoredSizesDiffer`]); and a CRC-32 mismatch
//! ([`ZipErrorKind::BadCrc`]).
//!
//! # Checks and their cost
//!
//! Every size and offset read from the archive is checked against the file
//! length with checked arithmetic before it is used, so a hostile archive
//! produces an [`Error::Zip`], never an out-of-range read, an overflow or a
//! huge allocation. Inflating is bounded by [`ZipLimits`]: the declared
//! uncompressed size must be at most
//! [`max_entry_size`](ZipLimits::max_entry_size) and, past
//! [`ratio_floor`](ZipLimits::ratio_floor), at most
//! [`max_ratio`](ZipLimits::max_ratio) times the compressed size, and the
//! stream must produce exactly the declared number of bytes.
//!
//! The CRC-32 check is one linear pass with a slicing-by-8 table, measured at
//! 2 GB/s in memory; the first touch of a freshly mapped file's pages costs
//! more than the pass over them. Inflating produces a few hundred MB/s (the
//! ten deflated DEX files of a 151 MB application, 82 MB in all, take about
//! 240 ms with their checks; the 4 MB one of a 9 MB application 16 ms), so
//! for a deflated entry the check is a small fraction of the work.
//! [`read`](ZipEntry::read) makes the pass only under
//! [`strict`](ZipLimits::strict), where its result can refuse the data;
//! [`read_checked`](ZipEntry::read_checked) always makes it.
//! [`compressed_data`](ZipEntry::compressed_data) returns the raw bytes.
//!
//! Not checked, because it would cost a read of every local header of the
//! archive: that the data ranges of entries that are never read do not
//! overlap. [`Artifact::dex_entries`](crate::Artifact::dex_entries) checks
//! the entries it extracts and reports overlaps
//! ([`DexEntry::overlaps`](crate::DexEntry::overlaps)), which Android does
//! not look for; strict reading refuses them.

use std::borrow::Cow;
use std::fmt;
use std::ops::Range;

use miniz_oxide::inflate::TINFLStatus;
use miniz_oxide::inflate::core::{DecompressorOxide, decompress, inflate_flags};

use crate::{Error, Result};

const LOCAL_HEADER_SIG: u32 = 0x0403_4B50;
const CENTRAL_HEADER_SIG: u32 = 0x0201_4B50;
const EOCD_SIG: u32 = 0x0605_4B50;
const ZIP64_LOCATOR_SIG: u32 = 0x0706_4B50;
const ZIP64_EOCD_SIG: u32 = 0x0606_4B50;

const LOCAL_HEADER_LEN: usize = 30;
const CENTRAL_HEADER_LEN: usize = 46;
const EOCD_LEN: usize = 22;
const ZIP64_LOCATOR_LEN: usize = 20;
/// The fixed part of the zip64 end of central directory record.
const ZIP64_EOCD_LEN: usize = 56;
/// What `size of zip64 end of central directory record` counts: the fixed
/// part after the signature and the size field itself.
const ZIP64_EOCD_MIN_SIZE: u64 = (ZIP64_EOCD_LEN - 12) as u64;
const MAX_COMMENT_LEN: usize = 0xFFFF;
const ZIP64_EXTRA_ID: u16 = 0x0001;
/// The data size of a zip64 extended information block that holds all
/// three 64-bit fields, and of one that adds the 32-bit disk start number.
const ZIP64_COMPLETE_LEN: usize = 24;
const ZIP64_COMPLETE_WITH_DISK_LEN: usize = 28;
/// The values of 16-bit and 32-bit fields that defer to zip64 structures.
const SENTINEL16: u16 = 0xFFFF;
const SENTINEL32: u32 = 0xFFFF_FFFF;

const FLAG_ENCRYPTED: u16 = 1 << 0;
const FLAG_DATA_DESCRIPTOR: u16 = 1 << 3;
const FLAG_UTF8: u16 = 1 << 11;

/// How an entry's data is stored.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CompressionMethod {
    /// Method 0: the data as is.
    Stored,
    /// Method 8: a raw deflate stream.
    Deflate,
    /// Any other method; such entries are listed but cannot be read.
    Other(u16),
}

impl CompressionMethod {
    /// The method for its code in the archive.
    #[must_use]
    pub const fn from_code(code: u16) -> Self {
        match code {
            0 => Self::Stored,
            8 => Self::Deflate,
            other => Self::Other(other),
        }
    }

    /// The method's code in the archive.
    #[must_use]
    pub const fn code(self) -> u16 {
        match self {
            Self::Stored => 0,
            Self::Deflate => 8,
            Self::Other(code) => code,
        }
    }
}

impl fmt::Display for CompressionMethod {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Stored => f.write_str("stored"),
            Self::Deflate => f.write_str("deflate"),
            Self::Other(code) => write!(f, "method {code}"),
        }
    }
}

/// Bounds on what the reader is willing to produce from an archive, and how
/// strictly it reads one.
///
/// The defaults suit DEX files, which deflate about three to one and are at
/// most 4 GiB by their format: an entry may inflate to 512 MiB, to at most a
/// hundred times its compressed size once it is larger than 1 MiB, and one
/// [`Artifact::dex_entries`](crate::Artifact::dex_entries) call extracts at
/// most 4 GiB in all, its deflated entries together at most 1 MiB more than
/// a hundred times their compressed bytes. By default an archive is read as
/// Android reads it ([module documentation](self)); [`strict`](Self::strict)
/// refuses what Android only tolerates.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ZipLimits {
    /// The largest uncompressed size of one entry that [`ZipEntry::read`]
    /// accepts, in bytes.
    pub max_entry_size: u64,
    /// The most a deflated entry may expand: its uncompressed size divided
    /// by its compressed size.
    pub max_ratio: u64,
    /// Entries whose uncompressed size is at most this many bytes are not
    /// subject to [`max_ratio`](Self::max_ratio). An extraction pass over
    /// several entries is granted the floor once, for all of them together.
    pub ratio_floor: u64,
    /// The most bytes one extraction pass over an archive produces in all,
    /// summed over the entries it reads.
    pub max_total_size: u64,
    /// Whether to refuse what Android tolerates: disk numbers, a malformed
    /// zip64 record size, the encryption bit, a local header whose method or
    /// encryption bit disagrees with the central directory, a stored entry
    /// whose sizes differ, a CRC-32 mismatch, and DEX entries whose data
    /// overlaps. False by default, which reads an archive as
    /// `libziparchive` does.
    pub strict: bool,
}

impl ZipLimits {
    /// The defaults described on the type.
    pub const DEFAULT: Self = Self {
        max_entry_size: 512 << 20,
        max_ratio: 100,
        ratio_floor: 1 << 20,
        max_total_size: 4 << 30,
        strict: false,
    };

    /// These limits with another largest entry size.
    #[must_use]
    pub const fn with_max_entry_size(self, bytes: u64) -> Self {
        Self {
            max_entry_size: bytes,
            ..self
        }
    }

    /// These limits with another expansion ratio and floor.
    #[must_use]
    pub const fn with_max_ratio(self, ratio: u64, floor: u64) -> Self {
        Self {
            max_ratio: ratio,
            ratio_floor: floor,
            ..self
        }
    }

    /// These limits with another total for one extraction pass.
    #[must_use]
    pub const fn with_max_total_size(self, bytes: u64) -> Self {
        Self {
            max_total_size: bytes,
            ..self
        }
    }

    /// These limits, reading strictly or as Android does.
    #[must_use]
    pub const fn with_strict(self, strict: bool) -> Self {
        Self { strict, ..self }
    }

    /// Whether an entry of `uncompressed` bytes stored in `compressed` bytes
    /// may be inflated under these limits.
    fn check(
        self,
        method: CompressionMethod,
        compressed: u64,
        uncompressed: u64,
    ) -> std::result::Result<(), ZipErrorKind> {
        if uncompressed > self.max_entry_size {
            return Err(ZipErrorKind::TooLarge {
                size: uncompressed,
                limit: self.max_entry_size,
            });
        }
        if method == CompressionMethod::Deflate
            && uncompressed > self.ratio_floor
            && uncompressed > compressed.saturating_mul(self.max_ratio)
        {
            return Err(ZipErrorKind::SuspiciousRatio {
                compressed,
                uncompressed,
                limit: self.max_ratio,
            });
        }
        Ok(())
    }

    /// Whether deflated entries that inflate to `uncompressed` bytes in all,
    /// read from `compressed` distinct bytes of the archive, may be inflated
    /// in one pass: the floor once, plus the ratio over the rest.
    pub(crate) fn check_total(
        self,
        compressed: u64,
        uncompressed: u64,
    ) -> std::result::Result<(), ZipErrorKind> {
        let allowed = self
            .ratio_floor
            .saturating_add(compressed.saturating_mul(self.max_ratio));
        if uncompressed > allowed {
            return Err(ZipErrorKind::SuspiciousTotalRatio {
                compressed,
                uncompressed,
                limit: self.max_ratio,
            });
        }
        Ok(())
    }
}

impl Default for ZipLimits {
    fn default() -> Self {
        Self::DEFAULT
    }
}

/// Why an archive or an entry was rejected. Carried by [`Error::Zip`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum ZipErrorKind {
    /// No end of central directory record ends the file: the last 65557
    /// bytes hold no record whose comment length reaches the end.
    NoEndOfCentralDirectory,
    /// The archive or an entry claims to span several disks. Only under
    /// [`ZipLimits::strict`]; otherwise disk numbers are ignored, as
    /// Android ignores them.
    MultiDisk,
    /// A field of the end of central directory record says the archive is
    /// zip64, but the zip64 locator or record is missing or malformed.
    BadZip64 {
        /// Where the structure was expected.
        at: u64,
    },
    /// The central directory does not lie between the start of the file and
    /// the end of central directory record.
    CentralDirectoryOutOfRange {
        /// Declared offset of the central directory.
        offset: u64,
        /// Declared size of the central directory.
        size: u64,
        /// Where the end of central directory record starts.
        limit: u64,
    },
    /// A central directory record does not fit the central directory.
    TruncatedCentralDirectory {
        /// Index of the record.
        index: usize,
        /// Where it starts.
        at: u64,
    },
    /// A structure does not start with its signature.
    BadSignature {
        /// Where the signature was expected.
        at: u64,
        /// The signature expected.
        expected: u32,
        /// The bytes found.
        found: u32,
    },
    /// An extra field is malformed, or the zip64 extended information it
    /// must hold is missing.
    BadExtraField {
        /// Where the extra field starts.
        at: u64,
    },
    /// An entry's local header or data would lie at or past the central
    /// directory, so outside the archive's data area.
    EntryOutOfRange {
        /// Declared offset of the local header.
        offset: u64,
        /// Declared compressed size.
        compressed_size: u64,
        /// Where the central directory starts.
        limit: u64,
    },
    /// A field of the local header disagrees with the central directory.
    /// The name, the CRC-32 and the sizes are always compared (the latter
    /// two unless a data descriptor carries them); the compression method
    /// and the encryption bit only under [`ZipLimits::strict`].
    LocalHeaderMismatch {
        /// Which field.
        field: &'static str,
    },
    /// A stored entry declares different compressed and uncompressed sizes.
    /// Only under [`ZipLimits::strict`]; otherwise the uncompressed size is
    /// read, as Android reads it.
    StoredSizesDiffer {
        /// Declared compressed size.
        compressed: u64,
        /// Declared uncompressed size.
        uncompressed: u64,
    },
    /// The entry is marked encrypted. Only under [`ZipLimits::strict`];
    /// otherwise the mark is information, as on Android.
    Encrypted,
    /// The entry uses a compression method other than stored or deflate.
    UnsupportedMethod {
        /// The method's code.
        method: u16,
    },
    /// The entry's uncompressed size exceeds
    /// [`ZipLimits::max_entry_size`].
    TooLarge {
        /// Declared uncompressed size.
        size: u64,
        /// The limit.
        limit: u64,
    },
    /// The entry would expand more than [`ZipLimits::max_ratio`] times.
    SuspiciousRatio {
        /// Declared compressed size.
        compressed: u64,
        /// Declared uncompressed size.
        uncompressed: u64,
        /// The limit on their ratio.
        limit: u64,
    },
    /// The deflated entries of one extraction pass would together expand
    /// more than [`ZipLimits::ratio_floor`] plus [`ZipLimits::max_ratio`]
    /// times their compressed bytes.
    SuspiciousTotalRatio {
        /// The distinct compressed bytes of the entries, overlaps counted
        /// once.
        compressed: u64,
        /// Their declared uncompressed sizes, summed.
        uncompressed: u64,
        /// The limit on the ratio.
        limit: u64,
    },
    /// Reading the entry would push an extraction pass over
    /// [`ZipLimits::max_total_size`].
    TotalTooLarge {
        /// The limit.
        limit: u64,
    },
    /// Memory for the inflated data could not be allocated.
    AllocationFailed {
        /// The bytes asked for.
        size: u64,
    },
    /// The deflate stream is corrupt.
    BadDeflateStream {
        /// How many compressed bytes were consumed before the error.
        consumed: usize,
    },
    /// The deflate stream ends before the declared uncompressed size.
    TruncatedDeflateStream {
        /// Declared uncompressed size.
        expected: u64,
        /// Bytes produced before the stream ended.
        produced: u64,
    },
    /// The deflate stream holds more than the declared uncompressed size.
    InflatedSizeExceeded {
        /// Declared uncompressed size.
        expected: u64,
    },
    /// The data's CRC-32 is not the one the archive declares. Only under
    /// [`ZipLimits::strict`]; otherwise the mismatch is reported by
    /// [`ZipEntry::read_checked`] and
    /// [`DexEntry::crc_ok`](crate::DexEntry::crc_ok).
    BadCrc {
        /// The CRC-32 the archive declares.
        expected: u32,
        /// The CRC-32 of the data.
        actual: u32,
    },
    /// Two DEX entries have the same name.
    DuplicateName {
        /// Index of the first record with the name in the central
        /// directory.
        first: usize,
    },
    /// The entry's local header and data overlap those of another entry.
    /// Only under [`ZipLimits::strict`]; otherwise reported by
    /// [`DexEntry::overlaps`](crate::DexEntry::overlaps).
    OverlappingEntries {
        /// Index of the other entry in the central directory.
        other: usize,
    },
}

impl fmt::Display for ZipErrorKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoEndOfCentralDirectory => {
                f.write_str("no end of central directory record ends the file")
            }
            Self::MultiDisk => f.write_str("multi-disk archives are not supported"),
            Self::BadZip64 { at } => write!(f, "missing or malformed zip64 structure at {at:#x}"),
            Self::CentralDirectoryOutOfRange {
                offset,
                size,
                limit,
            } => write!(
                f,
                "central directory of {size} bytes at {offset:#x} does not lie before {limit:#x}"
            ),
            Self::TruncatedCentralDirectory { index, at } => {
                write!(
                    f,
                    "central directory record {index} at {at:#x} is truncated"
                )
            }
            Self::BadSignature {
                at,
                expected,
                found,
            } => write!(
                f,
                "expected signature {expected:#010x} at {at:#x}, found {found:#010x}"
            ),
            Self::BadExtraField { at } => write!(f, "malformed extra field at {at:#x}"),
            Self::EntryOutOfRange {
                offset,
                compressed_size,
                limit,
            } => write!(
                f,
                "entry of {compressed_size} bytes at {offset:#x} does not lie before the central \
                 directory at {limit:#x}"
            ),
            Self::LocalHeaderMismatch { field } => {
                write!(
                    f,
                    "local header {field} disagrees with the central directory"
                )
            }
            Self::StoredSizesDiffer {
                compressed,
                uncompressed,
            } => write!(
                f,
                "stored entry declares {compressed} compressed but {uncompressed} uncompressed bytes"
            ),
            Self::Encrypted => f.write_str("encrypted entries are not supported"),
            Self::UnsupportedMethod { method } => {
                write!(f, "compression method {method} is not supported")
            }
            Self::TooLarge { size, limit } => {
                write!(
                    f,
                    "uncompressed size {size} exceeds the limit of {limit} bytes"
                )
            }
            Self::SuspiciousRatio {
                compressed,
                uncompressed,
                limit,
            } => write!(
                f,
                "{compressed} compressed bytes claim to inflate to {uncompressed}, more than \
                 {limit} times"
            ),
            Self::SuspiciousTotalRatio {
                compressed,
                uncompressed,
                limit,
            } => write!(
                f,
                "the entries read together claim to inflate {compressed} compressed bytes to \
                 {uncompressed}, more than {limit} times past the floor"
            ),
            Self::TotalTooLarge { limit } => {
                write!(
                    f,
                    "reading it would exceed the {limit} byte total of one extraction"
                )
            }
            Self::AllocationFailed { size } => {
                write!(f, "{size} bytes could not be allocated for the data")
            }
            Self::BadDeflateStream { consumed } => {
                write!(f, "corrupt deflate stream after {consumed} bytes")
            }
            Self::TruncatedDeflateStream { expected, produced } => write!(
                f,
                "deflate stream ends after {produced} of {expected} declared bytes"
            ),
            Self::InflatedSizeExceeded { expected } => {
                write!(
                    f,
                    "deflate stream holds more than the {expected} declared bytes"
                )
            }
            Self::BadCrc { expected, actual } => write!(
                f,
                "CRC-32 mismatch: the archive declares {expected:#010x}, the data has {actual:#010x}"
            ),
            Self::DuplicateName { first } => {
                write!(
                    f,
                    "the name occurs more than once in the archive, first in record {first}"
                )
            }
            Self::OverlappingEntries { other } => {
                write!(f, "its data overlaps that of entry {other}")
            }
        }
    }
}

/// An [`Error::Zip`] about the archive as a whole.
pub(crate) fn archive_error(reason: ZipErrorKind) -> Error {
    Error::Zip {
        entry: None,
        index: None,
        record_offset: None,
        reason,
    }
}

/// An [`Error::Zip`] about the entry called `name`, whose central directory
/// record is number `index` and starts at `record_offset`.
fn record_error(name: &[u8], index: usize, record_offset: u64, reason: ZipErrorKind) -> Error {
    Error::Zip {
        entry: Some(String::from_utf8_lossy(name).into_owned()),
        index: Some(index),
        record_offset: Some(record_offset),
        reason,
    }
}

// ---------------------------------------------------------------------------
// Little-endian reads, all bounds checked
// ---------------------------------------------------------------------------

#[inline]
fn u16_at(bytes: &[u8], at: usize) -> Option<u16> {
    bytes
        .get(at..)?
        .first_chunk::<2>()
        .map(|c| u16::from_le_bytes(*c))
}

#[inline]
fn u32_at(bytes: &[u8], at: usize) -> Option<u32> {
    bytes
        .get(at..)?
        .first_chunk::<4>()
        .map(|c| u32::from_le_bytes(*c))
}

#[inline]
fn u64_at(bytes: &[u8], at: usize) -> Option<u64> {
    bytes
        .get(at..)?
        .first_chunk::<8>()
        .map(|c| u64::from_le_bytes(*c))
}

/// `start + len` as a `usize`, or `None` on overflow.
#[inline]
fn end_of(start: usize, len: u64) -> Option<usize> {
    start.checked_add(usize::try_from(len).ok()?)
}

/// The slice `start..start + len` of `bytes`, or `None` when it does not fit.
#[inline]
fn slice_of(bytes: &[u8], start: usize, len: u64) -> Option<&[u8]> {
    bytes.get(start..end_of(start, len)?)
}

/// Fails unless the signature at `at` is `expected`.
fn expect_signature(
    bytes: &[u8],
    at: usize,
    expected: u32,
) -> std::result::Result<(), ZipErrorKind> {
    let found = u32_at(bytes, at).unwrap_or(0);
    if found == expected {
        Ok(())
    } else {
        Err(ZipErrorKind::BadSignature {
            at: at as u64,
            expected,
            found,
        })
    }
}

// ---------------------------------------------------------------------------
// CRC-32
// ---------------------------------------------------------------------------

const CRC_POLY: u32 = 0xEDB8_8320;

/// Slicing-by-8 tables for the CRC-32 of ZIP (IEEE 802.3, reflected).
static CRC_TABLES: [[u32; 256]; 8] = crc_tables();

#[allow(clippy::indexing_slicing)] // Every index is a loop counter below the array's length.
const fn crc_tables() -> [[u32; 256]; 8] {
    let mut t = [[0u32; 256]; 8];
    let mut i = 0;
    while i < 256 {
        let mut c = i as u32;
        let mut k = 0;
        while k < 8 {
            c = if c & 1 != 0 {
                CRC_POLY ^ (c >> 1)
            } else {
                c >> 1
            };
            k += 1;
        }
        t[0][i] = c;
        i += 1;
    }
    let mut i = 0;
    while i < 256 {
        let mut k = 1;
        while k < 8 {
            t[k][i] = (t[k - 1][i] >> 8) ^ t[0][(t[k - 1][i] & 0xFF) as usize];
            k += 1;
        }
        i += 1;
    }
    t
}

/// Table `k` at the low byte of `i`.
#[inline]
#[allow(clippy::indexing_slicing)] // k is a literal below 8 and the index is masked to 0..256.
fn crc_tab(k: usize, i: u32) -> u32 {
    CRC_TABLES[k][(i & 0xFF) as usize]
}

/// The CRC-32 of `data`, as ZIP entries declare it.
#[must_use]
pub fn crc32(data: &[u8]) -> u32 {
    crc32_update(0, data)
}

/// Continues a CRC-32: `crc32_update(crc32(a), b)` is `crc32` of `a`
/// followed by `b`.
#[must_use]
pub fn crc32_update(crc: u32, data: &[u8]) -> u32 {
    let mut c = !crc;
    let mut words = data.chunks_exact(8);
    for w in &mut words {
        // Every chunk is exactly eight bytes; the fallback is never taken.
        let v = u64::from_le_bytes(w.try_into().unwrap_or([0; 8]));
        let lo = (v as u32) ^ c;
        let hi = (v >> 32) as u32;
        c = crc_tab(7, lo)
            ^ crc_tab(6, lo >> 8)
            ^ crc_tab(5, lo >> 16)
            ^ crc_tab(4, lo >> 24)
            ^ crc_tab(3, hi)
            ^ crc_tab(2, hi >> 8)
            ^ crc_tab(1, hi >> 16)
            ^ crc_tab(0, hi >> 24);
    }
    for &b in words.remainder() {
        c = crc_tab(0, c ^ u32::from(b)) ^ (c >> 8);
    }
    !c
}

// ---------------------------------------------------------------------------
// End of central directory
// ---------------------------------------------------------------------------

/// Where the central directory is, from the end of central directory
/// record and, for a zip64 archive, the zip64 record.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Directory {
    /// Offset of the first central directory record.
    pub(crate) offset: u64,
    /// Size of the central directory in bytes.
    pub(crate) size: u64,
    /// Number of records.
    pub(crate) entries: u64,
    /// Whether the zip64 structures were used.
    pub(crate) zip64: bool,
}

/// Finds the end of central directory record: the last signature in the
/// final 65557 bytes whose comment length reaches exactly the end of the
/// file.
fn find_eocd(bytes: &[u8]) -> Result<usize> {
    let len = bytes.len();
    let Some(last) = len.checked_sub(EOCD_LEN) else {
        return Err(archive_error(ZipErrorKind::NoEndOfCentralDirectory));
    };
    let first = last.saturating_sub(MAX_COMMENT_LEN);
    for at in (first..=last).rev() {
        if u32_at(bytes, at) == Some(EOCD_SIG) {
            let comment = usize::from(u16_at(bytes, at + 20).unwrap_or(0));
            if at + EOCD_LEN + comment == len {
                return Ok(at);
            }
        }
    }
    Err(archive_error(ZipErrorKind::NoEndOfCentralDirectory))
}

/// Reads the end of central directory record at `eocd` and the zip64
/// structures it points to, and validates the directory they describe.
/// Disk numbers and the entry count of the current disk are checked only
/// when `strict`.
fn read_directory(bytes: &[u8], eocd: usize, strict: bool) -> Result<Directory> {
    // The record is in bounds: find_eocd checked that EOCD_LEN bytes follow `eocd`.
    let field16 = |off| u16_at(bytes, eocd + off).unwrap_or(0);
    let field32 = |off| u32_at(bytes, eocd + off).unwrap_or(0);
    let disk = field16(4);
    let cd_disk = field16(6);
    let entries_here = field16(8);
    let entries = field16(10);
    let size = field32(12);
    let offset = field32(16);
    let comment_len = field16(20);
    let has_locator = eocd
        .checked_sub(ZIP64_LOCATOR_LEN)
        .is_some_and(|at| u32_at(bytes, at) == Some(ZIP64_LOCATOR_SIG));
    // The zip64 record is used when libziparchive's FindCentralDirectoryInfo
    // uses it: for a sentinel in an entry count, the size or the offset, or
    // for a comment of the largest length (which it requires a locator for).
    // The disk numbers play no part in the decision.
    let zip64 = entries_here == SENTINEL16
        || entries == SENTINEL16
        || size == SENTINEL32
        || offset == SENTINEL32
        || (comment_len == SENTINEL16 && has_locator);
    let (dir, limit) = if zip64 {
        read_zip64_directory(bytes, eocd, strict)?
    } else {
        if strict && (disk != 0 || cd_disk != 0 || entries_here != entries) {
            return Err(archive_error(ZipErrorKind::MultiDisk));
        }
        (
            Directory {
                offset: u64::from(offset),
                size: u64::from(size),
                entries: u64::from(entries),
                zip64: false,
            },
            eocd as u64,
        )
    };
    // The directory must lie before the record that describes it, and must
    // have room for the records it claims.
    let fits = dir
        .offset
        .checked_add(dir.size)
        .is_some_and(|end| end <= limit);
    if !fits {
        return Err(archive_error(ZipErrorKind::CentralDirectoryOutOfRange {
            offset: dir.offset,
            size: dir.size,
            limit,
        }));
    }
    let records_fit = dir
        .entries
        .checked_mul(CENTRAL_HEADER_LEN as u64)
        .is_some_and(|need| need <= dir.size);
    if !records_fit {
        return Err(archive_error(ZipErrorKind::TruncatedCentralDirectory {
            index: 0,
            at: dir.offset,
        }));
    }
    Ok(dir)
}

/// Reads the zip64 locator that precedes the end of central directory
/// record at `eocd` and the zip64 record it points to. Returns the
/// directory and where the record starts, which the directory must end
/// before. The disk fields and the record's own size field are checked
/// only when `strict`; `libziparchive` reads neither.
fn read_zip64_directory(bytes: &[u8], eocd: usize, strict: bool) -> Result<(Directory, u64)> {
    let locator = eocd
        .checked_sub(ZIP64_LOCATOR_LEN)
        .ok_or_else(|| archive_error(ZipErrorKind::BadZip64 { at: eocd as u64 }))?;
    let bad = || archive_error(ZipErrorKind::BadZip64 { at: locator as u64 });
    if u32_at(bytes, locator) != Some(ZIP64_LOCATOR_SIG) {
        return Err(bad());
    }
    let record_disk = u32_at(bytes, locator + 4).ok_or_else(bad)?;
    let record_at = u64_at(bytes, locator + 8).ok_or_else(bad)?;
    let disks = u32_at(bytes, locator + 16).ok_or_else(bad)?;
    if strict && (record_disk != 0 || disks != 1) {
        return Err(archive_error(ZipErrorKind::MultiDisk));
    }
    let record = usize::try_from(record_at)
        .ok()
        .filter(|&r| {
            r.checked_add(ZIP64_EOCD_LEN)
                .is_some_and(|end| end <= locator)
        })
        .ok_or_else(bad)?;
    let bad = || archive_error(ZipErrorKind::BadZip64 { at: record_at });
    if u32_at(bytes, record) != Some(ZIP64_EOCD_SIG) {
        return Err(bad());
    }
    if strict {
        // The record's own size must cover its fixed fields and stay before the locator.
        let record_size = u64_at(bytes, record + 4).ok_or_else(bad)?;
        if record_size < ZIP64_EOCD_MIN_SIZE
            || end_of(record + 12, record_size).is_none_or(|end| end > locator)
        {
            return Err(bad());
        }
    }
    let disk = u32_at(bytes, record + 16).ok_or_else(bad)?;
    let cd_disk = u32_at(bytes, record + 20).ok_or_else(bad)?;
    let entries_here = u64_at(bytes, record + 24).ok_or_else(bad)?;
    let entries = u64_at(bytes, record + 32).ok_or_else(bad)?;
    let size = u64_at(bytes, record + 40).ok_or_else(bad)?;
    let offset = u64_at(bytes, record + 48).ok_or_else(bad)?;
    if strict && (disk != 0 || cd_disk != 0 || entries_here != entries) {
        return Err(archive_error(ZipErrorKind::MultiDisk));
    }
    Ok((
        Directory {
            offset,
            size,
            entries,
            zip64: true,
        },
        record as u64,
    ))
}

// ---------------------------------------------------------------------------
// Extra fields
// ---------------------------------------------------------------------------

/// The zip64 extended information of one header: the 64-bit values of the
/// 32-bit fields that hold the sentinel `0xFFFF_FFFF`, or of all of them
/// when the block is complete.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct Zip64Info {
    uncompressed: Option<u64>,
    compressed: Option<u64>,
    local_header_offset: Option<u64>,
}

/// Walks the extra field at `at` (`extra`) and reads the zip64 extended
/// information block when one of the 32-bit fields is the sentinel.
/// `offset32` is `None` for a local header, which has no offset field.
///
/// As `libziparchive` reads it, a block whose data is 24 bytes (28 with the
/// disk start number) holds all three 64-bit fields, and all three are
/// taken whichever 32-bit fields are sentinels: some writers (Go's among
/// them) always write the complete block. Any other block holds, in order,
/// only the fields whose 32-bit value is the sentinel.
fn parse_zip64_extra(
    extra: &[u8],
    at: u64,
    uncompressed32: u32,
    compressed32: u32,
    offset32: Option<u32>,
) -> std::result::Result<Zip64Info, ZipErrorKind> {
    let need_uncompressed = uncompressed32 == SENTINEL32;
    let need_compressed = compressed32 == SENTINEL32;
    let need_offset = offset32 == Some(SENTINEL32);
    let mut info = Zip64Info::default();
    if !(need_uncompressed || need_compressed || need_offset) {
        return Ok(info);
    }
    let bad = ZipErrorKind::BadExtraField { at };
    let mut pos = 0usize;
    while pos < extra.len() {
        let id = u16_at(extra, pos).ok_or(bad)?;
        let size = usize::from(u16_at(extra, pos + 2).ok_or(bad)?);
        let data = extra.get(pos + 4..pos + 4 + size).ok_or(bad)?;
        if id == ZIP64_EXTRA_ID {
            let complete = size == ZIP64_COMPLETE_LEN || size == ZIP64_COMPLETE_WITH_DISK_LEN;
            let mut p = 0usize;
            let mut take = || -> std::result::Result<u64, ZipErrorKind> {
                let v = u64_at(data, p).ok_or(bad)?;
                p += 8;
                Ok(v)
            };
            if need_uncompressed || complete {
                info.uncompressed = Some(take()?);
            }
            if need_compressed || complete {
                info.compressed = Some(take()?);
            }
            if need_offset || (complete && offset32.is_some()) {
                info.local_header_offset = Some(take()?);
            }
            return Ok(info);
        }
        pos += 4 + size;
    }
    // A sentinel without the block that resolves it.
    Err(bad)
}

// ---------------------------------------------------------------------------
// Archive and entries
// ---------------------------------------------------------------------------

/// A ZIP archive over borrowed bytes, validated up to its central directory.
///
/// [`parse`](Self::parse) locates and checks the end of central directory
/// record and the zip64 structures; [`entries`](Self::entries) then walks
/// the central directory lazily, and each [`ZipEntry`] reads its data on
/// request.
#[derive(Clone, Copy)]
pub struct ZipArchive<'a> {
    bytes: &'a [u8],
    dir: Directory,
    limits: ZipLimits,
}

impl fmt::Debug for ZipArchive<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ZipArchive")
            .field("len", &self.bytes.len())
            .field("entries", &self.dir.entries)
            .field(
                "central_directory",
                &(self.dir.offset..self.dir.offset + self.dir.size),
            )
            .field("zip64", &self.dir.zip64)
            .finish_non_exhaustive()
    }
}

impl<'a> ZipArchive<'a> {
    /// Opens the archive in `bytes` with the default [`ZipLimits`].
    pub fn parse(bytes: &'a [u8]) -> Result<Self> {
        Self::parse_with(bytes, ZipLimits::DEFAULT)
    }

    /// Opens the archive in `bytes` with the given limits.
    pub fn parse_with(bytes: &'a [u8], limits: ZipLimits) -> Result<Self> {
        let eocd = find_eocd(bytes)?;
        let dir = read_directory(bytes, eocd, limits.strict)?;
        Ok(Self { bytes, dir, limits })
    }

    /// Whether `bytes` ends with an end of central directory record, so is
    /// worth parsing as an archive.
    #[must_use]
    pub fn looks_like_zip(bytes: &[u8]) -> bool {
        find_eocd(bytes).is_ok()
    }

    pub(crate) const fn directory(&self) -> Directory {
        self.dir
    }

    pub(crate) const fn with_directory(bytes: &'a [u8], dir: Directory, limits: ZipLimits) -> Self {
        Self { bytes, dir, limits }
    }

    /// The whole archive.
    #[must_use]
    pub const fn bytes(&self) -> &'a [u8] {
        self.bytes
    }

    /// The limits entries are read under.
    #[must_use]
    pub const fn limits(&self) -> ZipLimits {
        self.limits
    }

    /// How many records the central directory declares.
    #[must_use]
    pub const fn entry_count(&self) -> u64 {
        self.dir.entries
    }

    /// Where the central directory lies in [`bytes`](Self::bytes). Entry
    /// data lies before it.
    #[must_use]
    pub const fn central_directory(&self) -> Range<u64> {
        self.dir.offset..self.dir.offset + self.dir.size
    }

    /// Whether the archive uses the zip64 end of central directory record.
    #[must_use]
    pub const fn is_zip64(&self) -> bool {
        self.dir.zip64
    }

    /// The entries in central directory order, read lazily. The iterator
    /// yields an error for a record with a structural fault (see the
    /// [module documentation](self)) and then stops; any other fault of a
    /// record is reported when that entry is read or, under
    /// [`ZipLimits::strict`], when it is listed.
    #[must_use]
    pub fn entries(&self) -> ZipEntries<'a> {
        // read_directory checked that offset + size fits before the EOCD, which is in the file.
        let start = usize::try_from(self.dir.offset).unwrap_or(usize::MAX);
        let end = end_of(start, self.dir.size).unwrap_or(usize::MAX);
        ZipEntries {
            bytes: self.bytes,
            at: start,
            end,
            remaining: self.dir.entries,
            index: 0,
            cd_offset: self.dir.offset,
            limits: self.limits,
            done: false,
        }
    }

    /// The first entry called `name`, if any. A record with a structural
    /// fault before it, or under [`ZipLimits::strict`] with any fault, is an
    /// error.
    pub fn find(&self, name: &[u8]) -> Result<Option<ZipEntry<'a>>> {
        for entry in self.entries() {
            let entry = entry?;
            if entry.name_bytes() == name {
                return Ok(Some(entry));
            }
        }
        Ok(None)
    }
}

/// A lazy walk over the central directory. See [`ZipArchive::entries`].
#[derive(Debug, Clone)]
pub struct ZipEntries<'a> {
    bytes: &'a [u8],
    at: usize,
    end: usize,
    remaining: u64,
    index: usize,
    cd_offset: u64,
    limits: ZipLimits,
    done: bool,
}

impl<'a> ZipEntries<'a> {
    /// Parses the record at `self.at`, failing only on what
    /// `libziparchive`'s `ParseZipArchive` rejects a whole archive for.
    fn parse_record(&self) -> Result<ZipEntry<'a>> {
        let at = self.at;
        let truncated = || {
            archive_error(ZipErrorKind::TruncatedCentralDirectory {
                index: self.index,
                at: at as u64,
            })
        };
        // The fixed part must lie inside the central directory.
        if at
            .checked_add(CENTRAL_HEADER_LEN)
            .is_none_or(|e| e > self.end)
        {
            return Err(truncated());
        }
        expect_signature(self.bytes, at, CENTRAL_HEADER_SIG).map_err(archive_error)?;
        let f16 = |off| u16_at(self.bytes, at + off).unwrap_or(0);
        let f32 = |off| u32_at(self.bytes, at + off).unwrap_or(0);
        let flags = f16(8);
        let method = CompressionMethod::from_code(f16(10));
        let crc = f32(16);
        let compressed32 = f32(20);
        let uncompressed32 = f32(24);
        let name_len = usize::from(f16(28));
        let extra_len = usize::from(f16(30));
        let comment_len = usize::from(f16(32));
        let disk = f16(34);
        let offset32 = f32(42);
        let name_at = at + CENTRAL_HEADER_LEN;
        let extra_at = name_at + name_len;
        let comment_at = extra_at + extra_len;
        let next = comment_at + comment_len;
        if next > self.end {
            return Err(truncated());
        }
        // Everything up to `next` is inside the directory, which is inside the file.
        let name = self.bytes.get(name_at..extra_at).ok_or_else(truncated)?;
        let extra = self.bytes.get(extra_at..comment_at).ok_or_else(truncated)?;
        let fault = |reason| record_error(name, self.index, at as u64, reason);
        let (z64, defect) = match parse_zip64_extra(
            extra,
            extra_at as u64,
            uncompressed32,
            compressed32,
            Some(offset32),
        ) {
            Ok(info) => (info, None),
            // Without its local header offset the entry cannot be found at all.
            Err(reason) if offset32 == SENTINEL32 => return Err(fault(reason)),
            // Sizes that cannot be resolved matter only when the entry is read.
            Err(reason) => (Zip64Info::default(), Some(reason)),
        };
        let compressed = z64.compressed.unwrap_or(u64::from(compressed32));
        let uncompressed = z64.uncompressed.unwrap_or(u64::from(uncompressed32));
        let local_header_offset = z64.local_header_offset.unwrap_or(u64::from(offset32));
        // The local header must lie before the central directory; where its data ends is a
        // question for the entry alone.
        if local_header_offset >= self.cd_offset {
            return Err(fault(ZipErrorKind::EntryOutOfRange {
                offset: local_header_offset,
                compressed_size: compressed,
                limit: self.cd_offset,
            }));
        }
        let entry = ZipEntry {
            bytes: self.bytes,
            cd_offset: self.cd_offset,
            limits: self.limits,
            index: self.index,
            record_offset: at as u64,
            record_len: next - at,
            name,
            flags,
            method,
            crc,
            compressed,
            uncompressed,
            local_header_offset,
            disk,
            zip64: z64 != Zip64Info::default(),
            defect,
        };
        if self.limits.strict {
            // Strict reading refuses a damaged record as soon as it is listed: its own faults,
            // and data that runs past the directory by the record's own sizes.
            entry.check_record()?;
            let data_end = local_header_offset
                .checked_add(LOCAL_HEADER_LEN as u64)
                .and_then(|e| e.checked_add(name_len as u64))
                .and_then(|e| e.checked_add(compressed));
            if data_end.is_none_or(|e| e > self.cd_offset) {
                return Err(fault(ZipErrorKind::EntryOutOfRange {
                    offset: local_header_offset,
                    compressed_size: compressed,
                    limit: self.cd_offset,
                }));
            }
        }
        Ok(entry)
    }
}

impl<'a> Iterator for ZipEntries<'a> {
    type Item = Result<ZipEntry<'a>>;

    fn next(&mut self) -> Option<Self::Item> {
        if self.done || self.remaining == 0 {
            return None;
        }
        match self.parse_record() {
            Ok(entry) => {
                self.at += entry.record_len;
                self.remaining -= 1;
                self.index += 1;
                Some(Ok(entry))
            }
            Err(e) => {
                self.done = true;
                Some(Err(e))
            }
        }
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        if self.done {
            (0, Some(0))
        } else {
            (0, usize::try_from(self.remaining).ok())
        }
    }
}

/// One entry of the central directory.
///
/// The record's fields are read when the entry is listed; the local header
/// and the data are read only by [`extent`](Self::extent),
/// [`compressed_data`](Self::compressed_data) and the `read` methods, which
/// also report the record's own faults.
#[derive(Clone, Copy)]
pub struct ZipEntry<'a> {
    bytes: &'a [u8],
    cd_offset: u64,
    limits: ZipLimits,
    index: usize,
    record_offset: u64,
    record_len: usize,
    name: &'a [u8],
    flags: u16,
    method: CompressionMethod,
    crc: u32,
    compressed: u64,
    uncompressed: u64,
    local_header_offset: u64,
    /// The disk the entry starts on, which is ignored unless strict.
    disk: u16,
    zip64: bool,
    /// A fault of the record that only matters when the entry is read.
    defect: Option<ZipErrorKind>,
}

impl fmt::Debug for ZipEntry<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ZipEntry")
            .field("index", &self.index)
            .field("name", &self.name())
            .field("method", &self.method)
            .field("compressed", &self.compressed)
            .field("uncompressed", &self.uncompressed)
            .field("crc32", &format_args!("{:#010x}", self.crc))
            .field("local_header_offset", &self.local_header_offset)
            .field("flags", &format_args!("{:#06x}", self.flags))
            .finish_non_exhaustive()
    }
}

impl<'a> ZipEntry<'a> {
    /// Position of the record in the central directory, from zero.
    #[must_use]
    pub const fn index(&self) -> usize {
        self.index
    }

    /// Where the record is in the archive.
    #[must_use]
    pub const fn record_offset(&self) -> u64 {
        self.record_offset
    }

    /// The name as stored: UTF-8 when the archive says so (flag bit 11),
    /// and in practice always, but not guaranteed to be.
    #[must_use]
    pub const fn name_bytes(&self) -> &'a [u8] {
        self.name
    }

    /// The name, with invalid UTF-8 replaced.
    #[must_use]
    pub fn name(&self) -> Cow<'a, str> {
        String::from_utf8_lossy(self.name)
    }

    /// Whether the archive marks the name as UTF-8.
    #[must_use]
    pub const fn name_is_utf8(&self) -> bool {
        self.flags & FLAG_UTF8 != 0
    }

    /// Whether the entry is a directory (its name ends with `/`).
    #[must_use]
    pub const fn is_dir(&self) -> bool {
        matches!(self.name.last(), Some(b'/'))
    }

    /// The general purpose bit flags of the central directory record.
    #[must_use]
    pub const fn flags(&self) -> u16 {
        self.flags
    }

    /// Whether the central directory marks the entry as encrypted (general
    /// purpose bit 0).
    ///
    /// Android never looks at the mark, so packers set it on entries that
    /// are not encrypted at all. It is information only: the data is read as
    /// it is, and a really encrypted entry then fails as a corrupt deflate
    /// stream or as a file that is not a DEX file. Under
    /// [`ZipLimits::strict`] such an entry cannot be read.
    #[must_use]
    pub const fn is_encrypted(&self) -> bool {
        self.flags & FLAG_ENCRYPTED != 0
    }

    /// Whether a data descriptor follows the data (flag bit 3), in which
    /// case the local header carries no sizes or CRC-32.
    #[must_use]
    pub const fn has_data_descriptor(&self) -> bool {
        self.flags & FLAG_DATA_DESCRIPTOR != 0
    }

    /// How the data is stored, as the central directory says; the local
    /// header's method is not used.
    #[must_use]
    pub const fn method(&self) -> CompressionMethod {
        self.method
    }

    /// The CRC-32 the central directory declares for the uncompressed data.
    #[must_use]
    pub const fn crc32(&self) -> u32 {
        self.crc
    }

    /// Size of the data as stored in the archive. When the record holds
    /// the zip64 sentinel and its extra field does not resolve it, this is
    /// `0xFFFF_FFFF` and reading the entry fails.
    #[must_use]
    pub const fn compressed_size(&self) -> u64 {
        self.compressed
    }

    /// Size of the data once read. When the record holds the zip64
    /// sentinel and its extra field does not resolve it, this is
    /// `0xFFFF_FFFF` and reading the entry fails.
    #[must_use]
    pub const fn uncompressed_size(&self) -> u64 {
        self.uncompressed
    }

    /// Where the local header is in the archive.
    #[must_use]
    pub const fn local_header_offset(&self) -> u64 {
        self.local_header_offset
    }

    /// Whether the record needed the zip64 extended information.
    #[must_use]
    pub const fn is_zip64(&self) -> bool {
        self.zip64
    }

    /// Whether `data` has the CRC-32 the central directory declares.
    #[must_use]
    pub fn crc_matches(&self, data: &[u8]) -> bool {
        crc32(data) == self.crc
    }

    /// An [`Error::Zip`] about this entry.
    pub(crate) fn error(&self, reason: ZipErrorKind) -> Error {
        record_error(self.name, self.index, self.record_offset, reason)
    }

    fn out_of_range(&self) -> Error {
        self.error(ZipErrorKind::EntryOutOfRange {
            offset: self.local_header_offset,
            compressed_size: self.compressed,
            limit: self.cd_offset,
        })
    }

    /// How many bytes from the start of the data reading the entry takes:
    /// the compressed size, or for a stored entry the uncompressed size,
    /// which is what `libziparchive` copies. The two agree in a well-formed
    /// archive.
    pub(crate) fn read_len(&self) -> u64 {
        if self.method == CompressionMethod::Stored {
            self.uncompressed
        } else {
            self.compressed
        }
    }

    /// The faults of the record itself that keep the entry from being read:
    /// sizes that the zip64 extra field does not resolve and, under
    /// [`ZipLimits::strict`], a disk number and differing sizes of a stored
    /// entry.
    fn check_record(&self) -> Result<()> {
        if let Some(reason) = self.defect {
            return Err(self.error(reason));
        }
        if self.limits.strict {
            if self.disk != 0 {
                return Err(self.error(ZipErrorKind::MultiDisk));
            }
            if self.method == CompressionMethod::Stored && self.compressed != self.uncompressed {
                return Err(self.error(ZipErrorKind::StoredSizesDiffer {
                    compressed: self.compressed,
                    uncompressed: self.uncompressed,
                }));
            }
        }
        Ok(())
    }

    /// Reads the local header and returns where the data starts, after the
    /// record's own checks and those of `libziparchive`'s `FindEntry` and,
    /// under [`ZipLimits::strict`], a comparison of the local header's
    /// method and encryption bit.
    fn locate(&self) -> Result<usize> {
        self.check_record()?;
        let strict = self.limits.strict;
        let stored = self.method == CompressionMethod::Stored;
        let at = usize::try_from(self.local_header_offset)
            .ok()
            .ok_or_else(|| self.out_of_range())?;
        // The central directory lies inside the file, so a header before it does too.
        if at
            .checked_add(LOCAL_HEADER_LEN)
            .is_none_or(|e| e as u64 > self.cd_offset)
        {
            return Err(self.out_of_range());
        }
        expect_signature(self.bytes, at, LOCAL_HEADER_SIG).map_err(|r| self.error(r))?;
        let f16 = |off| u16_at(self.bytes, at + off).unwrap_or(0);
        let f32 = |off| u32_at(self.bytes, at + off).unwrap_or(0);
        let flags = f16(6);
        let method = f16(8);
        let crc = f32(14);
        let compressed32 = f32(18);
        let uncompressed32 = f32(22);
        let name_len = usize::from(f16(26));
        let extra_len = usize::from(f16(28));
        let name_at = at + LOCAL_HEADER_LEN;
        let extra_at = name_at + name_len;
        let data_at = extra_at + extra_len;
        // The data must lie before the central directory at its compressed size and, for a
        // stored entry, at the uncompressed size that is read.
        let span = if stored {
            self.compressed.max(self.uncompressed)
        } else {
            self.compressed
        };
        if end_of(data_at, span).is_none_or(|end| end as u64 > self.cd_offset) {
            return Err(self.out_of_range());
        }
        let mismatch = |field| self.error(ZipErrorKind::LocalHeaderMismatch { field });
        let name = self
            .bytes
            .get(name_at..extra_at)
            .ok_or_else(|| self.out_of_range())?;
        if name != self.name {
            return Err(mismatch("name"));
        }
        if strict {
            if CompressionMethod::from_code(method) != self.method {
                return Err(mismatch("compression method"));
            }
            if (flags ^ self.flags) & FLAG_ENCRYPTED != 0 {
                return Err(mismatch("encryption flag"));
            }
        }
        // The local header's own flags decide whether it carries the CRC-32 and the sizes, as
        // in libziparchive.
        if flags & FLAG_DATA_DESCRIPTOR == 0 {
            let extra = self
                .bytes
                .get(extra_at..data_at)
                .ok_or_else(|| self.out_of_range())?;
            let z64 = parse_zip64_extra(extra, extra_at as u64, uncompressed32, compressed32, None)
                .map_err(|r| self.error(r))?;
            if crc != self.crc {
                return Err(mismatch("CRC-32"));
            }
            if z64.compressed.unwrap_or(u64::from(compressed32)) != self.compressed {
                return Err(mismatch("compressed size"));
            }
            if z64.uncompressed.unwrap_or(u64::from(uncompressed32)) != self.uncompressed {
                return Err(mismatch("uncompressed size"));
            }
        }
        Ok(data_at)
    }

    /// Where the data starts in the archive, from the local header.
    pub(crate) fn data_offset(&self) -> Result<u64> {
        Ok(self.locate()? as u64)
    }

    /// The bytes the entry occupies: its local header through the end of
    /// the data that reading it takes (see [`read`](Self::read)). The data
    /// descriptor, if any, is not included.
    pub fn extent(&self) -> Result<Range<u64>> {
        let data_at = self.data_offset()?;
        // locate checked that the data ends before the central directory.
        Ok(self.local_header_offset..data_at + self.read_len())
    }

    /// The data as stored in the archive, [`compressed_size`] bytes,
    /// located through the local header and checked against it, but not
    /// against the CRC-32.
    ///
    /// [`compressed_size`]: Self::compressed_size
    pub fn compressed_data(&self) -> Result<&'a [u8]> {
        let data_at = self.locate()?;
        // locate checked that the data lies inside the file.
        slice_of(self.bytes, data_at, self.compressed).ok_or_else(|| self.out_of_range())
    }

    /// This entry, read under other limits than its archive's: a caller that
    /// knows what the entry holds may know better how far it expands.
    #[must_use]
    pub const fn with_limits(self, limits: ZipLimits) -> Self {
        Self { limits, ..self }
    }

    /// The uncompressed data: a borrowed slice of the archive for a stored
    /// entry, inflated memory for a deflated one.
    ///
    /// A stored entry's data is [`uncompressed_size`](Self::uncompressed_size)
    /// bytes from the start of its data, as `libziparchive` copies it. Fails
    /// for another method, an entry beyond the archive's [`ZipLimits`], a
    /// record or local header that `libziparchive` would reject, and a
    /// corrupt stream. The CRC-32 is checked only under
    /// [`ZipLimits::strict`], which also refuses what the
    /// [module documentation](self) lists; [`read_checked`](Self::read_checked)
    /// reports it instead.
    pub fn read(&self) -> Result<Cow<'a, [u8]>> {
        let mut unlimited = u64::MAX;
        self.read_within(&mut unlimited)
    }

    /// Like [`read`](Self::read), but also charges the uncompressed size
    /// against `budget`, the bytes an extraction pass may still produce, and
    /// fails with [`ZipErrorKind::TotalTooLarge`] when it does not fit.
    pub fn read_within(&self, budget: &mut u64) -> Result<Cow<'a, [u8]>> {
        self.read_data(budget, false).map(|(data, _)| data)
    }

    /// Like [`read_within`](Self::read_within), and also computes the
    /// data's CRC-32 and says whether it is the one the central directory
    /// declares. A mismatch is an error only under [`ZipLimits::strict`].
    pub fn read_checked(&self, budget: &mut u64) -> Result<ZipData<'a>> {
        let (data, crc) = self.read_data(budget, true)?;
        Ok(ZipData {
            crc_ok: crc == Some(self.crc),
            data,
        })
    }

    /// Reads the data, computing its CRC-32 when `compute_crc` or strict,
    /// and returns it with the CRC-32 if computed.
    fn read_data(
        &self,
        budget: &mut u64,
        compute_crc: bool,
    ) -> Result<(Cow<'a, [u8]>, Option<u32>)> {
        // Unresolved sizes come first: every check below relies on them.
        self.check_record()?;
        let strict = self.limits.strict;
        if strict && self.is_encrypted() {
            return Err(self.error(ZipErrorKind::Encrypted));
        }
        let deflated = match self.method {
            CompressionMethod::Stored => false,
            CompressionMethod::Deflate => true,
            CompressionMethod::Other(method) => {
                return Err(self.error(ZipErrorKind::UnsupportedMethod { method }));
            }
        };
        self.limits
            .check(self.method, self.compressed, self.uncompressed)
            .map_err(|reason| self.error(reason))?;
        let Some(left) = budget.checked_sub(self.uncompressed) else {
            return Err(self.error(ZipErrorKind::TotalTooLarge {
                limit: self.limits.max_total_size,
            }));
        };
        let data_at = self.locate()?;
        let out = if deflated {
            let data = slice_of(self.bytes, data_at, self.compressed)
                .ok_or_else(|| self.out_of_range())?;
            // The limits check bounded this allocation.
            let expected = usize::try_from(self.uncompressed).map_err(|_| {
                self.error(ZipErrorKind::TooLarge {
                    size: self.uncompressed,
                    limit: self.limits.max_entry_size,
                })
            })?;
            Cow::Owned(inflate(data, expected).map_err(|reason| self.error(reason))?)
        } else {
            // locate checked that the uncompressed size fits before the central directory.
            Cow::Borrowed(
                slice_of(self.bytes, data_at, self.uncompressed)
                    .ok_or_else(|| self.out_of_range())?,
            )
        };
        let crc = (compute_crc || strict).then(|| crc32(&out));
        if let Some(actual) = crc {
            if strict && actual != self.crc {
                return Err(self.error(ZipErrorKind::BadCrc {
                    expected: self.crc,
                    actual,
                }));
            }
        }
        *budget = left;
        Ok((out, crc))
    }

    /// The uncompressed data as a fresh `Vec<u8>`; see [`read`](Self::read).
    pub fn extract(&self) -> Result<Vec<u8>> {
        Ok(self.read()?.into_owned())
    }
}

/// The data of an entry and whether it has the CRC-32 the central directory
/// declares, from [`ZipEntry::read_checked`].
#[derive(Clone, PartialEq, Eq)]
pub struct ZipData<'a> {
    /// The uncompressed data: a borrowed slice of the archive for a stored
    /// entry, inflated memory for a deflated one.
    pub data: Cow<'a, [u8]>,
    /// Whether the data has the CRC-32 the central directory declares.
    pub crc_ok: bool,
}

impl fmt::Debug for ZipData<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // The length and the storage, never the content.
        f.debug_struct("ZipData")
            .field("len", &self.data.len())
            .field("borrowed", &matches!(self.data, Cow::Borrowed(_)))
            .field("crc_ok", &self.crc_ok)
            .finish_non_exhaustive()
    }
}

/// Inflates a raw deflate stream that must produce exactly `expected` bytes.
fn inflate(data: &[u8], expected: usize) -> std::result::Result<Vec<u8>, ZipErrorKind> {
    let mut out = Vec::new();
    out.try_reserve_exact(expected)
        .map_err(|_| ZipErrorKind::AllocationFailed {
            size: expected as u64,
        })?;
    out.resize(expected, 0);
    let mut state = Box::new(DecompressorOxide::new());
    let (status, consumed, produced) = decompress(
        &mut state,
        data,
        &mut out,
        0,
        inflate_flags::TINFL_FLAG_USING_NON_WRAPPING_OUTPUT_BUF,
    );
    match status {
        TINFLStatus::Done if produced == expected => Ok(out),
        TINFLStatus::Done => Err(ZipErrorKind::TruncatedDeflateStream {
            expected: expected as u64,
            produced: produced as u64,
        }),
        TINFLStatus::HasMoreOutput => Err(ZipErrorKind::InflatedSizeExceeded {
            expected: expected as u64,
        }),
        TINFLStatus::NeedsMoreInput | TINFLStatus::FailedCannotMakeProgress => {
            Err(ZipErrorKind::TruncatedDeflateStream {
                expected: expected as u64,
                produced: produced as u64,
            })
        }
        _ => Err(ZipErrorKind::BadDeflateStream { consumed }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A reference bit-at-a-time CRC-32.
    fn crc32_bitwise(data: &[u8]) -> u32 {
        let mut c = !0u32;
        for &b in data {
            c ^= u32::from(b);
            for _ in 0..8 {
                c = if c & 1 != 0 {
                    CRC_POLY ^ (c >> 1)
                } else {
                    c >> 1
                };
            }
        }
        !c
    }

    #[test]
    fn crc32_matches_reference_values() {
        assert_eq!(crc32(b""), 0);
        assert_eq!(crc32(b"a"), 0xE8B7_BE43);
        assert_eq!(crc32(b"abc"), 0x3524_41C2);
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
        assert_eq!(
            crc32(b"The quick brown fox jumps over the lazy dog"),
            0x414F_A339
        );
    }

    #[test]
    fn crc32_slicing_agrees_with_bitwise_at_every_remainder() {
        let mut rng = dexrs_testkit::XorShift64::new(0xC7C3);
        for len in (0..40).chain([63, 64, 65, 1000, 4097]) {
            let data: Vec<u8> = (0..len).map(|_| rng.next_u32() as u8).collect();
            assert_eq!(crc32(&data), crc32_bitwise(&data), "len {len}");
            // Splitting anywhere continues correctly.
            let split = len / 3;
            let (a, b) = data.split_at(split);
            assert_eq!(crc32_update(crc32(a), b), crc32(&data), "split {len}");
        }
    }

    #[test]
    fn eocd_is_found_behind_a_comment_and_nowhere_else() {
        let mut file = vec![0u8; 10];
        file.extend(EOCD_SIG.to_le_bytes());
        file.extend([0u8; 16]);
        file.extend(3u16.to_le_bytes());
        file.extend(b"abc");
        assert_eq!(find_eocd(&file).unwrap(), 10);
        // A wrong comment length does not count.
        let mut wrong = file.clone();
        wrong[10 + 20] = 2;
        assert!(matches!(
            find_eocd(&wrong),
            Err(Error::Zip {
                entry: None,
                reason: ZipErrorKind::NoEndOfCentralDirectory,
                ..
            })
        ));
        assert!(find_eocd(&[]).is_err());
        assert!(find_eocd(&file[..21]).is_err());
        // A fake signature inside the comment does not fool the scan: the real record comes first from the end.
        let mut tricky = vec![0u8; 4];
        tricky.extend(EOCD_SIG.to_le_bytes());
        tricky.extend([0u8; 16]);
        let comment: Vec<u8> = EOCD_SIG
            .to_le_bytes()
            .into_iter()
            .chain([0u8; 16])
            .chain(0u16.to_le_bytes())
            .collect();
        tricky.extend((comment.len() as u16).to_le_bytes());
        tricky.extend(&comment);
        // The record inside the comment has comment length 0 and ends the file, so it is found;
        // scanning from the end, the innermost consistent record wins. That is the documented rule.
        assert_eq!(find_eocd(&tricky).unwrap(), tricky.len() - EOCD_LEN);
    }

    #[test]
    fn eocd_at_the_window_edge_is_found_and_one_byte_further_is_not() {
        // A record with the largest comment sits exactly at the start of the scan window.
        let mut file = EOCD_SIG.to_le_bytes().to_vec();
        file.extend([0u8; 16]);
        file.extend(0xFFFFu16.to_le_bytes());
        file.extend(vec![b'x'; 0xFFFF]);
        assert_eq!(find_eocd(&file).unwrap(), 0);
        let mut shifted = vec![0u8; 1];
        shifted.extend(&file);
        assert_eq!(find_eocd(&shifted).unwrap(), 1);
        // One byte after its comment puts the record one byte before the window: its comment no
        // longer reaches the end, and no other record is there to be found.
        let mut beyond = file.clone();
        beyond.push(b'x');
        assert!(matches!(
            find_eocd(&beyond),
            Err(Error::Zip {
                reason: ZipErrorKind::NoEndOfCentralDirectory,
                ..
            })
        ));
    }

    #[test]
    fn zip64_extra_takes_only_sentinel_fields() {
        let mut extra = Vec::new();
        extra.extend(0x1234u16.to_le_bytes());
        extra.extend(2u16.to_le_bytes());
        extra.extend([9, 9]);
        extra.extend(ZIP64_EXTRA_ID.to_le_bytes());
        extra.extend(16u16.to_le_bytes());
        extra.extend(7u64.to_le_bytes());
        extra.extend(8u64.to_le_bytes());
        let info = parse_zip64_extra(&extra, 0, SENTINEL32, SENTINEL32, Some(1)).unwrap();
        assert_eq!(info.uncompressed, Some(7));
        assert_eq!(info.compressed, Some(8));
        assert_eq!(info.local_header_offset, None);
        // Only the compressed size is a sentinel: the first u64 is it.
        let info = parse_zip64_extra(&extra, 0, 1, SENTINEL32, Some(1)).unwrap();
        assert_eq!(
            info,
            Zip64Info {
                compressed: Some(7),
                ..Zip64Info::default()
            }
        );
        // No sentinel: the extra field is not even parsed.
        assert_eq!(
            parse_zip64_extra(&[1, 2, 3], 0, 1, 1, Some(1)).unwrap(),
            Zip64Info::default()
        );
        // A sentinel without a block, a block too short, and a block that runs past the field.
        assert_eq!(
            parse_zip64_extra(&[], 5, SENTINEL32, 1, None),
            Err(ZipErrorKind::BadExtraField { at: 5 })
        );
        assert!(parse_zip64_extra(&extra, 0, SENTINEL32, SENTINEL32, Some(SENTINEL32)).is_err());
        let mut bad = Vec::new();
        bad.extend(ZIP64_EXTRA_ID.to_le_bytes());
        bad.extend(40u16.to_le_bytes());
        bad.extend([0u8; 8]);
        assert_eq!(
            parse_zip64_extra(&bad, 0x10, SENTINEL32, 1, None),
            Err(ZipErrorKind::BadExtraField { at: 0x10 })
        );
    }

    #[test]
    fn complete_zip64_block_supplies_all_three_fields() {
        // Go's writer emits uncompressed, compressed and offset whichever is needed.
        let mut complete = Vec::new();
        complete.extend(ZIP64_EXTRA_ID.to_le_bytes());
        complete.extend(24u16.to_le_bytes());
        complete.extend(1072u64.to_le_bytes());
        complete.extend(1000u64.to_le_bytes());
        complete.extend(0x1_2345_6789u64.to_le_bytes());
        let full = Zip64Info {
            uncompressed: Some(1072),
            compressed: Some(1000),
            local_header_offset: Some(0x1_2345_6789),
        };
        // Only the offset is a sentinel, and it is the third field, not the first.
        assert_eq!(
            parse_zip64_extra(&complete, 0, 1072, 1000, Some(SENTINEL32)),
            Ok(full)
        );
        assert_eq!(
            parse_zip64_extra(&complete, 0, SENTINEL32, 1000, Some(7)),
            Ok(full)
        );
        // With the disk start number appended, the same.
        let mut with_disk = complete.clone();
        with_disk[2..4].copy_from_slice(&28u16.to_le_bytes());
        with_disk.extend(0u32.to_le_bytes());
        assert_eq!(
            parse_zip64_extra(&with_disk, 0, 1, 1, Some(SENTINEL32)),
            Ok(full)
        );
        // A local header has no offset field; the third value is not used.
        assert_eq!(
            parse_zip64_extra(&complete, 0, SENTINEL32, SENTINEL32, None),
            Ok(Zip64Info {
                local_header_offset: None,
                ..full
            })
        );
        // A 16-byte block is not complete: the sentinels pick its fields in order.
        let mut partial = complete.clone();
        partial[2..4].copy_from_slice(&16u16.to_le_bytes());
        partial.truncate(4 + 16);
        assert_eq!(
            parse_zip64_extra(&partial, 0, 1, 1, Some(SENTINEL32)),
            Ok(Zip64Info {
                local_header_offset: Some(1072),
                ..Zip64Info::default()
            })
        );
    }

    #[test]
    fn inflate_checks_the_declared_size() {
        let data = b"hello hello hello hello hello hello";
        let deflated = miniz_oxide::deflate::compress_to_vec(data, 6);
        assert_eq!(inflate(&deflated, data.len()).unwrap(), data);
        assert_eq!(
            inflate(&deflated, data.len() + 1),
            Err(ZipErrorKind::TruncatedDeflateStream {
                expected: data.len() as u64 + 1,
                produced: data.len() as u64
            })
        );
        assert_eq!(
            inflate(&deflated, data.len() - 1),
            Err(ZipErrorKind::InflatedSizeExceeded {
                expected: data.len() as u64 - 1
            })
        );
        assert!(matches!(
            inflate(&deflated[..deflated.len() / 2], data.len()),
            Err(ZipErrorKind::TruncatedDeflateStream { .. })
        ));
        assert!(matches!(
            inflate(&[0xFF; 8], 4),
            Err(ZipErrorKind::BadDeflateStream { .. })
        ));
        // An empty stream for an empty entry.
        let empty = miniz_oxide::deflate::compress_to_vec(b"", 6);
        assert_eq!(inflate(&empty, 0).unwrap(), Vec::<u8>::new());
    }

    #[test]
    fn inflate_reports_an_allocation_it_cannot_make() {
        // No allocator can provide this, so the reservation fails instead of aborting.
        assert_eq!(
            inflate(&[], usize::MAX),
            Err(ZipErrorKind::AllocationFailed {
                size: usize::MAX as u64
            })
        );
        assert_eq!(
            ZipErrorKind::AllocationFailed { size: 7 }.to_string(),
            "7 bytes could not be allocated for the data"
        );
    }

    #[test]
    fn method_codes_round_trip_and_display() {
        for code in [0u16, 8, 12, 99] {
            assert_eq!(CompressionMethod::from_code(code).code(), code);
        }
        assert_eq!(CompressionMethod::Stored.to_string(), "stored");
        assert_eq!(CompressionMethod::Deflate.to_string(), "deflate");
        assert_eq!(CompressionMethod::Other(12).to_string(), "method 12");
    }

    #[test]
    fn limits_apply_the_ratio_only_past_the_floor() {
        let limits = ZipLimits::DEFAULT
            .with_max_entry_size(1000)
            .with_max_ratio(10, 100)
            .with_max_total_size(5000);
        assert_eq!(limits.max_total_size, 5000);
        assert!(!limits.strict);
        assert!(limits.with_strict(true).strict);
        let check = |method, c, u| limits.check(method, c, u).map_err(|e| e.to_string());
        // At the floor the ratio is not applied; just past it, it is.
        assert!(check(CompressionMethod::Deflate, 1, 100).is_ok());
        assert!(check(CompressionMethod::Deflate, 11, 101).is_ok());
        assert!(check(CompressionMethod::Deflate, 10, 100).is_ok());
        assert_eq!(
            check(CompressionMethod::Deflate, 10, 101).unwrap_err(),
            "10 compressed bytes claim to inflate to 101, more than 10 times"
        );
        assert_eq!(
            check(CompressionMethod::Deflate, 1, 1001).unwrap_err(),
            "uncompressed size 1001 exceeds the limit of 1000 bytes"
        );
        assert!(check(CompressionMethod::Stored, 1000, 1000).is_ok());
        assert_eq!(ZipLimits::default(), ZipLimits::DEFAULT);
    }

    #[test]
    fn a_pass_is_granted_the_floor_once() {
        let limits = ZipLimits::DEFAULT.with_max_ratio(10, 100);
        // The floor plus ten times the compressed bytes, and not a byte more.
        assert_eq!(limits.check_total(5, 150), Ok(()));
        assert_eq!(
            limits.check_total(5, 151),
            Err(ZipErrorKind::SuspiciousTotalRatio {
                compressed: 5,
                uncompressed: 151,
                limit: 10
            })
        );
        // Ten entries at the floor each pass one by one, but not together.
        assert_eq!(limits.check(CompressionMethod::Deflate, 1, 100), Ok(()));
        assert!(limits.check_total(10, 1000).is_err());
        // Nothing overflows.
        assert_eq!(
            ZipLimits::DEFAULT
                .with_max_ratio(u64::MAX, u64::MAX)
                .check_total(u64::MAX, u64::MAX),
            Ok(())
        );
        assert!(
            ZipErrorKind::SuspiciousTotalRatio {
                compressed: 1,
                uncompressed: 2,
                limit: 3
            }
            .to_string()
            .contains("more than 3 times past the floor")
        );
    }
}
