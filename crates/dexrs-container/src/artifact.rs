//! Artifacts and the DEX files inside them.

use std::borrow::Cow;
use std::fmt;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

use dexrs_format::header::MAGIC_PREFIX;
use dexrs_format::{Dex, Version, container_sections};
use sha2::{Digest, Sha256};

use crate::bytes::Bytes;
use crate::zip::{
    CompressionMethod, Directory, ZipArchive, ZipEntry, ZipErrorKind, ZipLimits, archive_error,
};
use crate::{Error, Escaped, Result};

/// What an [`Artifact`] is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ArtifactKind {
    /// One DEX file of a version before 041.
    Dex,
    /// A version 041 container of one or more logical DEX files.
    Container,
    /// A ZIP archive: an APK, an AAB or one of its modules, a JAR.
    Zip,
}

impl fmt::Display for ArtifactKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Dex => "DEX file",
            Self::Container => "DEX container",
            Self::Zip => "ZIP archive",
        })
    }
}

/// An input file: a DEX file, a version 041 container or a ZIP archive,
/// with its bytes and, on request, its SHA-256.
pub struct Artifact {
    path: PathBuf,
    name: String,
    bytes: Bytes,
    kind: ArtifactKind,
    directory: Option<Directory>,
    limits: ZipLimits,
    sha256: OnceLock<[u8; 32]>,
}

impl fmt::Debug for Artifact {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Artifact")
            .field("path", &self.path)
            .field("kind", &self.kind)
            .field("len", &self.bytes.len())
            .field("mapped", &self.bytes.is_mapped())
            .finish_non_exhaustive()
    }
}

impl Artifact {
    /// Opens the file at `path` with the default [`ZipLimits`].
    ///
    /// The file is memory-mapped or read by [`Bytes::open`], then recognised
    /// by its first bytes: the DEX magic (a version 041 magic makes it a
    /// container), or else an end of central directory record, in which
    /// case the central directory is validated here. Anything else is
    /// [`Error::NotAnArtifact`]; a file that starts with `PK` but is not a
    /// readable archive reports why.
    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        Self::open_with(path, ZipLimits::DEFAULT)
    }

    /// Like [`open`](Self::open), with the given limits for reading archive
    /// entries.
    pub fn open_with(path: impl AsRef<Path>, limits: ZipLimits) -> Result<Self> {
        let path = path.as_ref();
        let bytes = Bytes::open(path)?;
        Self::from_bytes_with(path, bytes, limits)
    }

    /// An artifact over bytes already in hand, named `name` for messages
    /// and for the entry name of a bare DEX file.
    pub fn from_bytes(name: impl Into<PathBuf>, bytes: Bytes) -> Result<Self> {
        Self::from_bytes_with(name, bytes, ZipLimits::DEFAULT)
    }

    /// Like [`from_bytes`](Self::from_bytes), with the given limits.
    pub fn from_bytes_with(
        name: impl Into<PathBuf>,
        bytes: Bytes,
        limits: ZipLimits,
    ) -> Result<Self> {
        let path = name.into();
        let name = path
            .file_name()
            .map_or_else(|| path.to_string_lossy(), |n| n.to_string_lossy())
            .into_owned();
        let (kind, directory) = detect(&path, &bytes, limits)?;
        Ok(Self {
            path,
            name,
            bytes,
            kind,
            directory,
            limits,
            sha256: OnceLock::new(),
        })
    }

    /// The path the artifact was opened from, or the name it was given.
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// The file name part of [`path`](Self::path).
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// What the artifact is.
    #[must_use]
    pub const fn kind(&self) -> ArtifactKind {
        self.kind
    }

    /// The whole file.
    #[must_use]
    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }

    /// Whether the bytes are a memory map of the file.
    #[must_use]
    pub const fn is_mapped(&self) -> bool {
        self.bytes.is_mapped()
    }

    /// The limits archive entries are read under.
    #[must_use]
    pub const fn limits(&self) -> ZipLimits {
        self.limits
    }

    /// The SHA-256 of the whole file, computed on first use and kept.
    pub fn sha256(&self) -> &[u8; 32] {
        self.sha256
            .get_or_init(|| Sha256::digest(self.bytes.as_slice()).into())
    }

    /// [`sha256`](Self::sha256) as 64 lowercase hex digits.
    #[must_use]
    pub fn sha256_hex(&self) -> String {
        use std::fmt::Write as _;
        self.sha256()
            .iter()
            .fold(String::with_capacity(64), |mut hex, b| {
                // Writing to a String cannot fail.
                let _ = write!(hex, "{b:02x}");
                hex
            })
    }

    /// The archive, for a [`ArtifactKind::Zip`] artifact.
    #[must_use]
    pub fn zip(&self) -> Option<ZipArchive<'_>> {
        self.directory
            .map(|dir| ZipArchive::with_directory(&self.bytes, dir, self.limits))
    }

    /// The logical DEX files, in load order.
    ///
    /// A DEX file is one entry. A version 041 container is one entry per
    /// logical file, all sharing the container's bytes. An archive
    /// contributes every top-level `classes.dex`, `classes2.dex`, ... in
    /// numeric order (`classes10.dex` after `classes9.dex`; see
    /// [`classes_dex_number`]), even past a gap in the numbers, where the
    /// runtime stops: [`DexEntry::is_art_loadable`] tells the files it loads
    /// from the others. When an archive has none at the top level, the same
    /// names in subdirectories are used, ordered by directory and then
    /// number, as an AAB module keeps them under `base/dex/`. Each archive
    /// entry that is itself a container is split. Stored entries are
    /// borrowed from the artifact; deflated ones are inflated.
    ///
    /// Before anything is read, the chosen entries are checked for
    /// duplicate names, which Android refuses too, and the deflated ones
    /// together may inflate to at most [`ZipLimits::ratio_floor`] plus
    /// [`ZipLimits::max_ratio`] times their compressed bytes, shared bytes
    /// counted once; as they are read, their total size is held to
    /// [`ZipLimits::max_total_size`]. Two things Android does not check are
    /// reported, and refused under [`ZipLimits::strict`]:
    /// entries whose local headers or data overlap ([`DexEntry::overlaps`])
    /// and a CRC-32 mismatch ([`DexEntry::crc_ok`]). A chosen entry that
    /// cannot be read fails the call, as it fails the runtime when the
    /// runtime loads it; one it would not load (past a gap, or in a
    /// subdirectory) fails the call too. A DEX file is not validated here
    /// beyond what splitting a container needs: [`DexEntry::open`] does
    /// that.
    pub fn dex_entries(&self) -> Result<Vec<DexEntry<'_>>> {
        let mut next_index = 0;
        match self.kind {
            ArtifactKind::Dex | ArtifactKind::Container => {
                let buffer = Buffer {
                    bytes: EntryBytes::Borrowed(&self.bytes),
                    sha256: HashCell::Artifact(&self.sha256),
                };
                split(&self.name, &buffer, Origin::FILE, &mut next_index)
            }
            ArtifactKind::Zip => {
                let Some(zip) = self.zip() else {
                    return Ok(Vec::new());
                };
                let chosen = choose_dex_entries(&zip)?;
                let mut budget = self.limits.max_total_size;
                let mut out = Vec::new();
                for c in chosen {
                    let read = c.entry.read_checked(&mut budget)?;
                    let bytes = match read.data {
                        Cow::Borrowed(b) => EntryBytes::Borrowed(b),
                        Cow::Owned(v) => EntryBytes::Owned(Arc::new(v)),
                    };
                    let buffer = Buffer {
                        bytes,
                        sha256: HashCell::Shared(Arc::new(OnceLock::new())),
                    };
                    let origin = Origin {
                        crc_ok: Some(read.crc_ok),
                        overlaps: c.overlaps,
                        art_loadable: c.art_loadable,
                    };
                    out.extend(split(&c.entry.name(), &buffer, origin, &mut next_index)?);
                }
                Ok(out)
            }
        }
    }
}

/// Recognises the artifact and, for an archive, validates its directory.
fn detect(
    path: &Path,
    bytes: &[u8],
    limits: ZipLimits,
) -> Result<(ArtifactKind, Option<Directory>)> {
    if bytes.starts_with(&MAGIC_PREFIX) {
        let kind = if is_container(bytes) {
            ArtifactKind::Container
        } else {
            ArtifactKind::Dex
        };
        return Ok((kind, None));
    }
    match ZipArchive::parse_with(bytes, limits) {
        Ok(zip) => Ok((ArtifactKind::Zip, Some(zip.directory()))),
        Err(e) if bytes.starts_with(b"PK") => Err(e),
        Err(_) => {
            let mut magic = [0u8; 4];
            for (dst, src) in magic.iter_mut().zip(bytes) {
                *dst = *src;
            }
            Err(Error::NotAnArtifact {
                path: path.to_path_buf(),
                magic,
                len: bytes.len() as u64,
            })
        }
    }
}

/// Whether `bytes` carry the magic of a version 041 container.
fn is_container(bytes: &[u8]) -> bool {
    let Some(&[d0, d1, d2, nul]) = bytes.get(4..8).and_then(|s| s.first_chunk::<4>()) else {
        return false;
    };
    nul == 0 && Version::from_digits([d0, d1, d2]).is_some_and(Version::is_container)
}

/// The position of a multidex entry name in load order: `classes.dex` is
/// 1 and `classesN.dex` is `N` for `N` of 2 or more written without a
/// leading zero, the names the Android runtime loads. Any other name,
/// `classes1.dex` and `classes02.dex` included, is `None`.
#[must_use]
pub fn classes_dex_number(name: &[u8]) -> Option<u32> {
    let digits = name.strip_prefix(b"classes")?.strip_suffix(b".dex")?;
    if digits.is_empty() {
        return Some(1);
    }
    if digits.first() == Some(&b'0') {
        return None;
    }
    let mut n: u32 = 0;
    for &d in digits {
        if !d.is_ascii_digit() {
            return None;
        }
        n = n.checked_mul(10)?.checked_add(u32::from(d - b'0'))?;
    }
    (n >= 2).then_some(n)
}

/// A multidex entry of an archive and where it sorts.
struct Candidate<'a> {
    dir: &'a [u8],
    number: u32,
    entry: ZipEntry<'a>,
}

/// An archive entry chosen for extraction, with what is known about it
/// before its data is read.
struct Chosen<'a> {
    entry: ZipEntry<'a>,
    art_loadable: bool,
    overlaps: Option<usize>,
}

/// Selects and orders the DEX entries of an archive as
/// [`Artifact::dex_entries`] describes, and checks them before they are
/// read: duplicate names, overlapping local headers and data, and the
/// expansion of the deflated ones together.
fn choose_dex_entries<'a>(zip: &ZipArchive<'a>) -> Result<Vec<Chosen<'a>>> {
    let limits = zip.limits();
    let mut top = Vec::new();
    let mut nested = Vec::new();
    for entry in zip.entries() {
        let entry = entry?;
        if entry.is_dir() {
            continue;
        }
        let name = entry.name_bytes();
        let (dir, base) = match name.iter().rposition(|&b| b == b'/') {
            Some(slash) => name.split_at(slash + 1),
            None => (b"".as_slice(), name),
        };
        let Some(number) = classes_dex_number(base) else {
            continue;
        };
        let candidate = Candidate { dir, number, entry };
        if dir.is_empty() {
            top.push(candidate);
        } else {
            nested.push(candidate);
        }
    }
    let nested_only = top.is_empty();
    let mut candidates = if nested_only { nested } else { top };
    // A stable sort, so that of two records with one name the first in the directory comes first.
    candidates.sort_by(|a, b| a.dir.cmp(b.dir).then(a.number.cmp(&b.number)));
    for (prev, next) in candidates.iter().zip(candidates.iter().skip(1)) {
        if prev.dir == next.dir && prev.number == next.number {
            return Err(next.entry.error(ZipErrorKind::DuplicateName {
                first: prev.entry.index(),
            }));
        }
    }
    // ART opens classes.dex, classes2.dex, ... at the top level and stops at the first name
    // that is missing; it never looks into subdirectories.
    let mut expected = 1u32;
    let mut chosen = Vec::with_capacity(candidates.len());
    for c in candidates {
        let art_loadable = !nested_only && c.number == expected;
        if art_loadable {
            expected = expected.saturating_add(1);
        }
        chosen.push(Chosen {
            entry: c.entry,
            art_loadable,
            overlaps: None,
        });
    }
    // Where each entry lies, from its local header, and the compressed data of the deflated ones.
    let mut extents = Vec::with_capacity(chosen.len());
    let mut deflated = Vec::new();
    let mut inflated_total = 0u64;
    for (position, c) in chosen.iter().enumerate() {
        let data_at = c.entry.data_offset()?;
        let end = data_at.saturating_add(c.entry.read_len());
        extents.push((c.entry.local_header_offset()..end, position));
        if c.entry.method() == CompressionMethod::Deflate {
            deflated.push(data_at..data_at.saturating_add(c.entry.compressed_size()));
            inflated_total = inflated_total.saturating_add(c.entry.uncompressed_size());
        }
    }
    // Each entry's local header and data should be its own. Android does not check this, so
    // it is a report unless strict. A sweep in order of start offsets finds every entry that
    // overlaps one before it: the one reaching furthest so far is the one it overlaps.
    extents.sort_by_key(|(range, _)| range.start);
    let mut furthest: Option<(u64, usize)> = None;
    for (range, position) in &extents {
        if let Some((end, holder)) = furthest {
            if range.start < end {
                if limits.strict {
                    if let (Some(next), Some(other)) = (chosen.get(*position), chosen.get(holder)) {
                        return Err(next.entry.error(ZipErrorKind::OverlappingEntries {
                            other: other.entry.index(),
                        }));
                    }
                }
                mark_overlap(&mut chosen, *position, holder);
            }
        }
        if furthest.is_none_or(|(end, _)| range.end > end) {
            furthest = Some((range.end, *position));
        }
    }
    limits
        .check_total(union_len(&mut deflated), inflated_total)
        .map_err(archive_error)?;
    Ok(chosen)
}

/// Records that the chosen entries at positions `a` and `b` overlap.
fn mark_overlap(chosen: &mut [Chosen<'_>], a: usize, b: usize) {
    let index_of = |chosen: &[Chosen<'_>], p: usize| chosen.get(p).map(|c| c.entry.index());
    let (Some(index_a), Some(index_b)) = (index_of(chosen, a), index_of(chosen, b)) else {
        return;
    };
    if let Some(c) = chosen.get_mut(a) {
        c.overlaps.get_or_insert(index_b);
    }
    if let Some(c) = chosen.get_mut(b) {
        c.overlaps.get_or_insert(index_a);
    }
}

/// How many bytes the ranges cover, shared bytes counted once.
fn union_len(ranges: &mut [Range<u64>]) -> u64 {
    ranges.sort_by_key(|r| r.start);
    let mut total = 0u64;
    let mut covered_to = 0u64;
    for r in ranges.iter() {
        let start = r.start.max(covered_to);
        if r.end > start {
            total = total.saturating_add(r.end - start);
            covered_to = r.end;
        }
    }
    total
}

/// The bytes a [`DexEntry`] opens its DEX over.
#[derive(Clone)]
enum EntryBytes<'a> {
    /// A range of the artifact's own bytes.
    Borrowed(&'a [u8]),
    /// Inflated memory, shared by the sections of one container.
    Owned(Arc<Vec<u8>>),
}

impl EntryBytes<'_> {
    fn as_slice(&self) -> &[u8] {
        match self {
            Self::Borrowed(b) => b,
            Self::Owned(v) => v,
        }
    }
}

/// Where the SHA-256 of a buffer is kept once computed.
#[derive(Clone)]
enum HashCell<'a> {
    /// The artifact's own, for a buffer that is the whole artifact.
    Artifact(&'a OnceLock<[u8; 32]>),
    /// One shared by the sections of an archive entry.
    Shared(Arc<OnceLock<[u8; 32]>>),
}

impl HashCell<'_> {
    fn cell(&self) -> &OnceLock<[u8; 32]> {
        match self {
            Self::Artifact(cell) => cell,
            Self::Shared(cell) => cell,
        }
    }
}

/// The bytes of one DEX file or container and the cache of their hash,
/// shared by its sections.
#[derive(Clone)]
struct Buffer<'a> {
    bytes: EntryBytes<'a>,
    sha256: HashCell<'a>,
}

/// What the archive says about the entry a DEX file came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Origin {
    crc_ok: Option<bool>,
    overlaps: Option<usize>,
    art_loadable: bool,
}

impl Origin {
    /// A DEX file or container that is not in an archive.
    const FILE: Self = Self {
        crc_ok: None,
        overlaps: None,
        art_loadable: true,
    };
}

/// Splits one DEX file into its logical files: one entry, or one per
/// section of a version 041 container, numbered from `next_index`.
fn split<'a>(
    name: &str,
    buffer: &Buffer<'a>,
    origin: Origin,
    next_index: &mut usize,
) -> Result<Vec<DexEntry<'a>>> {
    let bytes = buffer.bytes.as_slice();
    let sections = if is_container(bytes) {
        container_sections(bytes).map_err(|source| Error::Format {
            entry: name.to_owned(),
            source,
        })?
    } else {
        std::iter::once(0..bytes.len()).collect()
    };
    let count = sections.len();
    let mut out = Vec::with_capacity(count);
    for (section, range) in sections.into_iter().enumerate() {
        out.push(DexEntry {
            name: name.to_owned(),
            index: *next_index,
            section,
            sections: count,
            header_offset: range.start,
            range,
            buffer: buffer.clone(),
            origin,
        });
        *next_index += 1;
    }
    Ok(out)
}

/// One logical DEX file of an artifact: its name, its bytes and where its
/// header is, with what the archive said about the entry it came from.
///
/// For a section of a version 041 container the bytes are the whole
/// container, because the logical files share data and their offsets are
/// container-relative, and [`header_offset`](Self::header_offset) says
/// where the section's header lies. [`open`](Self::open) is the one way to
/// a [`Dex`], so that no caller opens a section over a sub-slice.
#[derive(Clone)]
pub struct DexEntry<'a> {
    name: String,
    index: usize,
    section: usize,
    sections: usize,
    header_offset: usize,
    range: Range<usize>,
    buffer: Buffer<'a>,
    origin: Origin,
}

impl fmt::Debug for DexEntry<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DexEntry")
            .field("name", &self.name)
            .field("index", &self.index)
            .field("section", &self.section)
            .field("sections", &self.sections)
            .field("header_offset", &self.header_offset)
            .field("range", &self.range)
            .field("len", &self.bytes().len())
            .field("borrowed", &self.is_borrowed())
            .field("crc_ok", &self.origin.crc_ok)
            .field("overlaps", &self.origin.overlaps)
            .field("art_loadable", &self.origin.art_loadable)
            .finish_non_exhaustive()
    }
}

impl fmt::Display for DexEntry<'_> {
    /// The name, with control characters escaped, followed by `#` and the
    /// section number for a section of a container with several.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let name = Escaped(&self.name);
        if self.sections > 1 {
            write!(f, "{name}#{}", self.section)
        } else {
            write!(f, "{name}")
        }
    }
}

impl DexEntry<'_> {
    /// The archive entry's name, or the file name of a bare DEX file or
    /// container, as it is: it may hold any character. Sections of one
    /// container share it; [`Display`](fmt::Display) tells them apart and
    /// escapes control characters.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Position in the artifact's load order, from zero, unique across
    /// sections.
    #[must_use]
    pub const fn index(&self) -> usize {
        self.index
    }

    /// Which logical file of its container this is, from zero. Zero for a
    /// DEX file that is not a container.
    #[must_use]
    pub const fn section(&self) -> usize {
        self.section
    }

    /// How many logical files the container holds; 1 for a plain DEX file.
    #[must_use]
    pub const fn section_count(&self) -> usize {
        self.sections
    }

    /// Where this logical file's header lies in [`bytes`](Self::bytes).
    /// Zero unless this is a section after the first of a container.
    #[must_use]
    pub const fn header_offset(&self) -> usize {
        self.header_offset
    }

    /// The extent of this logical file's own bytes within
    /// [`bytes`](Self::bytes): the whole slice for a plain DEX file, the
    /// section's range for a container. Its tables may point outside it
    /// into the rest of the container.
    #[must_use]
    pub const fn range(&self) -> Range<usize> {
        self.range.start..self.range.end
    }

    /// The bytes every offset of the DEX file is relative to: the file, or
    /// the whole container.
    #[must_use]
    pub fn bytes(&self) -> &[u8] {
        self.buffer.bytes.as_slice()
    }

    /// Whether [`bytes`](Self::bytes) borrows the artifact (a bare file or
    /// a stored archive entry) rather than inflated memory of its own.
    #[must_use]
    pub const fn is_borrowed(&self) -> bool {
        matches!(self.buffer.bytes, EntryBytes::Borrowed(_))
    }

    /// Whether the archive entry's data has the CRC-32 its central
    /// directory declares; `None` for a DEX file or container that is not in
    /// an archive. Sections of one container share the answer.
    ///
    /// Android never checks the CRC-32, so `Some(false)` does not keep a
    /// DEX file from loading on a device; under [`ZipLimits::strict`] such
    /// an entry is an error instead.
    #[must_use]
    pub const fn crc_ok(&self) -> Option<bool> {
        self.origin.crc_ok
    }

    /// The central directory index of another DEX entry of the archive
    /// whose local header or data overlaps this entry's, if any.
    ///
    /// Each entry reads correctly on its own, and Android does not look for
    /// overlaps, but they are how overlapping-entry zip bombs and some
    /// packers are built. Under [`ZipLimits::strict`] such entries are an
    /// error instead.
    #[must_use]
    pub const fn overlaps(&self) -> Option<usize> {
        self.origin.overlaps
    }

    /// Whether Android's runtime loads this DEX file when it opens the
    /// artifact.
    ///
    /// ART opens `classes.dex`, `classes2.dex`, ... at the top level of an
    /// archive and stops at the first missing number;
    /// [`Artifact::dex_entries`] also lists the entries after such a gap,
    /// and for them this is false. It is false too for DEX files in
    /// subdirectories, which ART never opens from the archive itself (an AAB
    /// module keeps them under `base/dex/`, and the APKs built from it hold
    /// them at the top level). Every section of a bare DEX file or
    /// container is loaded. Only the names count: a file the runtime opens
    /// may still fail to verify.
    #[must_use]
    pub const fn is_art_loadable(&self) -> bool {
        self.origin.art_loadable
    }

    /// Opens the DEX file: `Dex::open_at(bytes, header_offset)`.
    pub fn open(&self) -> Result<Dex<'_>> {
        Dex::open_at(self.bytes(), self.header_offset).map_err(|source| Error::Format {
            entry: self.to_string(),
            source,
        })
    }

    /// The SHA-256 of [`bytes`](Self::bytes), computed on first use and
    /// kept. The sections of one container share their bytes, so they share
    /// the value too, computed once for all of them; for a bare file it is
    /// [`Artifact::sha256`]. A key for one section pairs it with
    /// [`header_offset`](Self::header_offset).
    pub fn sha256(&self) -> &[u8; 32] {
        let bytes = self.buffer.bytes.as_slice();
        self.buffer
            .sha256
            .cell()
            .get_or_init(|| Sha256::digest(bytes).into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn multidex_names_follow_the_runtime() {
        assert_eq!(classes_dex_number(b"classes.dex"), Some(1));
        assert_eq!(classes_dex_number(b"classes2.dex"), Some(2));
        assert_eq!(classes_dex_number(b"classes10.dex"), Some(10));
        assert_eq!(classes_dex_number(b"classes4294967295.dex"), Some(u32::MAX));
        assert_eq!(classes_dex_number(b"classes4294967296.dex"), None);
        assert_eq!(classes_dex_number(b"classes1.dex"), None);
        assert_eq!(classes_dex_number(b"classes0.dex"), None);
        assert_eq!(classes_dex_number(b"classes02.dex"), None);
        assert_eq!(classes_dex_number(b"classes2a.dex"), None);
        assert_eq!(classes_dex_number(b"classes-2.dex"), None);
        assert_eq!(classes_dex_number(b"classes.dex/"), None);
        assert_eq!(classes_dex_number(b"Classes.dex"), None);
        assert_eq!(classes_dex_number(b"classes.odex"), None);
        assert_eq!(classes_dex_number(b"base/dex/classes.dex"), None);
        assert_eq!(classes_dex_number(b""), None);
    }

    #[test]
    fn container_magic_needs_version_041() {
        assert!(is_container(b"dex\n041\0rest"));
        assert!(!is_container(b"dex\n040\0"));
        assert!(!is_container(b"dex\n041"));
        assert!(!is_container(b"dex\n041x"));
        assert!(!is_container(b"dex\n042\0"));
        assert!(!is_container(b""));
    }

    #[test]
    fn detection_reports_what_the_bytes_are() {
        let limits = ZipLimits::DEFAULT;
        let p = Path::new("x");
        assert_eq!(
            detect(p, b"dex\n035\0", limits).unwrap().0,
            ArtifactKind::Dex
        );
        assert_eq!(
            detect(p, b"dex\n041\0", limits).unwrap().0,
            ArtifactKind::Container
        );
        // An unsupported version is still a DEX file; opening it reports the version.
        assert_eq!(
            detect(p, b"dex\n042\0", limits).unwrap().0,
            ArtifactKind::Dex
        );
        match detect(p, b"dey\n036\0", limits) {
            Err(Error::NotAnArtifact { path, magic, len }) => {
                assert_eq!(path, p);
                assert_eq!(&magic, b"dey\n");
                assert_eq!(len, 8);
            }
            other => panic!("{other:?}"),
        }
        match detect(p, b"PK\x03\x04junk", limits) {
            Err(Error::Zip {
                entry: None,
                reason: ZipErrorKind::NoEndOfCentralDirectory,
                ..
            }) => {}
            other => panic!("{other:?}"),
        }
        match detect(p, b"", limits) {
            Err(Error::NotAnArtifact { magic, len: 0, .. }) => assert_eq!(magic, [0; 4]),
            other => panic!("{other:?}"),
        }
        match detect(p, b"ab", limits) {
            Err(Error::NotAnArtifact { magic, len: 2, .. }) => assert_eq!(&magic, b"ab\0\0"),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn kind_display() {
        assert_eq!(ArtifactKind::Dex.to_string(), "DEX file");
        assert_eq!(ArtifactKind::Container.to_string(), "DEX container");
        assert_eq!(ArtifactKind::Zip.to_string(), "ZIP archive");
    }

    #[test]
    fn union_counts_shared_bytes_once() {
        assert_eq!(union_len(&mut []), 0);
        assert_eq!(union_len(std::slice::from_mut(&mut (5..9))), 4);
        // Disjoint, touching, nested, overlapping, empty and out of order.
        assert_eq!(union_len(&mut [20..30, 0..10, 10..12]), 22);
        assert_eq!(union_len(&mut [0..100, 10..20, 30..40]), 100);
        assert_eq!(union_len(&mut [0..10, 5..15, 14..20, 7..7]), 20);
        assert_eq!(union_len(&mut [3..3, 9..9]), 0);
        // Many entries over one shared span count it once.
        let mut shared: Vec<Range<u64>> = (0..1000).map(|i| i..10_000).collect();
        assert_eq!(union_len(&mut shared), 10_000);
    }
}
