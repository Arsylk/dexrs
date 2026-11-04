//! `dexrs info`: a summary of an artifact and every DEX file in it.
//!
//! The output names the artifact's kind, size and SHA-256, lists the DEX
//! files in load order, and for each one prints its version and size, the
//! size of every table, how many classes and methods have code, how many
//! instructions decode and how many code units they span, whether the
//! checksum matches, and whether [`Dex::verify`] accepts the file.
//!
//! The report is best effort. A DEX file that cannot be opened, class data
//! or a code item that cannot be read, a checksum that does not match and a
//! failed verification are reported where they are found and the report
//! goes on; each becomes a [`Fault`] of the summary (a checksum mismatch
//! only when [`InfoOptions::ignore_checksum`] is not set), and
//! [`InfoSummary::first_error`] is the error the command fails with.
//!
//! The counts come from one walk over the class data and code items that
//! reads every item once, however many class definitions or methods share
//! it, and never reads an item past the start of the next item of its
//! kind, so its cost is linear in the size of the file however the items
//! are shared or laid out. It allocates per file, not per instruction.

use std::io::Write;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use dexrs_container::{Artifact, ArtifactKind, DexEntry, ZipArchive};
use dexrs_format::{ClassData, Code, Dex, Offset, VerifyStats, Version};
use dexrs_insn::real_insns;

use crate::commands::render::{Count, Safe, SafeBytes};
use crate::{Error, Fault, FaultKind, Result};

/// Options of `dexrs info`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InfoOptions {
    /// The artifact: a DEX file, a DEX container or a ZIP archive.
    pub path: PathBuf,
    /// Also list every entry of an archive, not only its DEX files.
    pub list_entries: bool,
    /// Accept a DEX file whose header checksum does not match its bytes:
    /// the mismatch is still reported, but it is not a fault.
    pub ignore_checksum: bool,
}

impl InfoOptions {
    /// Options for `path` with everything else at its default.
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self {
            path: path.into(),
            list_entries: false,
            ignore_checksum: false,
        }
    }
}

/// The record count of every table of a DEX file.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TableCounts {
    /// Entries of the map list.
    pub map_items: u32,
    /// `string_ids`.
    pub strings: u32,
    /// `type_ids`.
    pub types: u32,
    /// `proto_ids`.
    pub protos: u32,
    /// `field_ids`.
    pub fields: u32,
    /// `method_ids`.
    pub methods: u32,
    /// `class_defs`.
    pub class_defs: u32,
    /// `call_site_ids`.
    pub call_site_ids: u32,
    /// `method_handles`.
    pub method_handles: u32,
}

impl TableCounts {
    /// The counts of `dex`'s tables.
    #[must_use]
    pub fn of(dex: &Dex<'_>) -> Self {
        Self {
            map_items: dex.map_list().map_or(0, |m| m.len()),
            strings: dex.string_ids().len(),
            types: dex.type_ids().len(),
            protos: dex.proto_ids().len(),
            fields: dex.field_ids().len(),
            methods: dex.method_ids().len(),
            class_defs: dex.class_defs().len(),
            call_site_ids: dex.call_site_ids().len(),
            method_handles: dex.method_handles().len(),
        }
    }
}

/// What one walk over the class data and code items of a DEX file counted.
///
/// A `class_data_item` is walked once however many class definitions point
/// at it, so the method counts are those of the distinct class data items;
/// only a malformed file shares one between classes, since its members
/// belong to one class. A `code_item` is decoded once however many methods
/// point at it, but [`insns`](Self::insns) and
/// [`code_units`](Self::code_units) count it for every method: compilers
/// do share the code of identical methods, and the totals then still match
/// a listing of every method's code.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CodeCounts {
    /// Class definitions that point at class data.
    pub classes_with_data: u32,
    /// Class definitions whose class data has at least one method with
    /// code.
    pub classes_with_code: u32,
    /// Distinct `class_data_item`s the class definitions point at.
    pub class_data_items: u32,
    /// Methods declared across the distinct class data items, abstract and
    /// native ones included.
    pub methods_declared: u64,
    /// Of those, the methods with a code item.
    pub methods_with_code: u64,
    /// Distinct `code_item`s the methods point at.
    pub code_items: u64,
    /// Instructions in the code of the methods with code, payloads not
    /// counted; a code item shared by several methods counts for each.
    pub insns: u64,
    /// Distinct code items whose instruction stream could not be decoded to
    /// the end; decoding stops at the first bad instruction of such an item.
    pub decode_errors: u64,
    /// Total `insns_size` of the code of the methods with code, in 16-bit
    /// code units, counted as [`insns`](Self::insns) is.
    pub code_units: u64,
    /// Distinct class data and code items that could not be read, or not to
    /// the end; what they hold past the point of failure is not counted.
    pub unreadable: u64,
}

impl CodeCounts {
    /// Walks the class data and code items of `dex` and counts them, best
    /// effort.
    ///
    /// Every item is read once, in file order, and no item is read past the
    /// start of the next item of its kind: items that overlap are
    /// malformed, and reading each of them to its end would let a small
    /// file make the walk read the same bytes over and over. An item that
    /// cannot be read is counted in [`unreadable`](Self::unreadable) and the
    /// walk goes on; the error of the first one is returned with the
    /// counts.
    #[must_use]
    pub fn of(dex: &Dex<'_>) -> (Self, Option<dexrs_format::Error>) {
        let bytes = dex.bytes();
        let defs = dex.class_defs();
        let mut walk = Walk::default();
        let mut data_offs: Vec<Offset> = defs.iter().filter_map(|def| def.class_data_off).collect();
        data_offs.sort_unstable();
        data_offs.dedup();
        walk.counts.class_data_items = u32::try_from(data_offs.len()).unwrap_or(u32::MAX);
        // Whether each distinct class data item has a method with code.
        let mut has_code = vec![false; data_offs.len()];
        // The code offset of every method with code, one per method.
        let mut code_refs: Vec<Offset> = Vec::new();
        for (i, &at) in data_offs.iter().enumerate() {
            let next = data_offs.get(i + 1).copied();
            let data = match ClassData::parse(before(bytes, next), at) {
                Ok(data) => data,
                Err(e) => {
                    walk.unreadable(bounded(e, at, bytes.len(), CLASS_DATA_OVERLAP));
                    continue;
                }
            };
            for method in data.methods() {
                let method = match method {
                    Ok(method) => method,
                    Err(e) => {
                        walk.unreadable(e);
                        break;
                    }
                };
                walk.counts.methods_declared += 1;
                if let Some(code) = method.code_off {
                    walk.counts.methods_with_code += 1;
                    code_refs.push(code);
                    if let Some(flag) = has_code.get_mut(i) {
                        *flag = true;
                    }
                }
            }
        }
        for def in &defs {
            let Some(at) = def.class_data_off else {
                continue;
            };
            walk.counts.classes_with_data += 1;
            let with_code = data_offs
                .binary_search(&at)
                .is_ok_and(|i| has_code.get(i).copied().unwrap_or(false));
            if with_code {
                walk.counts.classes_with_code += 1;
            }
        }
        // Each code item once, in file order, with the number of methods
        // that share it.
        code_refs.sort_unstable();
        let mut items = code_refs.chunk_by(|a, b| a == b).peekable();
        while let Some(refs) = items.next() {
            let Some(&at) = refs.first() else {
                continue;
            };
            let next = items.peek().and_then(|next| next.first()).copied();
            walk.counts.code_items += 1;
            let code = match Code::parse(before(bytes, next), at) {
                Ok(code) => code,
                Err(e) => {
                    walk.unreadable(bounded(e, at, bytes.len(), CODE_OVERLAP));
                    continue;
                }
            };
            let mut insns = 0u64;
            for insn in real_insns(code.insns) {
                match insn {
                    Ok(_) => insns += 1,
                    Err(_) => walk.counts.decode_errors += 1,
                }
            }
            // The totals cannot reach the u64 limit: a file of at most 4 GiB
            // declares fewer than 2^31 methods, each with fewer than 2^31
            // code units. Saturating keeps that an argument rather than a
            // requirement.
            let methods = u64::try_from(refs.len()).unwrap_or(u64::MAX);
            let units = u64::from(code.insns_size()).saturating_mul(methods);
            walk.counts.code_units = walk.counts.code_units.saturating_add(units);
            walk.counts.insns = walk
                .counts
                .insns
                .saturating_add(insns.saturating_mul(methods));
        }
        (walk.counts, walk.first_error)
    }
}

/// What a class data item that runs into the next one is.
const CLASS_DATA_OVERLAP: &str = "class data runs into the next class data item";
/// What a code item that runs into the next one is.
const CODE_OVERLAP: &str = "code item runs into the next code item";

/// The state of [`CodeCounts::of`].
#[derive(Default)]
struct Walk {
    counts: CodeCounts,
    first_error: Option<dexrs_format::Error>,
}

impl Walk {
    /// Counts an item that could not be read, keeping the first error.
    fn unreadable(&mut self, error: dexrs_format::Error) {
        self.counts.unreadable += 1;
        if self.first_error.is_none() {
            self.first_error = Some(error);
        }
    }
}

/// The bytes before the next item of the same kind, which an item must not
/// reach into; all of them for the last item.
fn before(bytes: &[u8], next: Option<Offset>) -> &[u8] {
    next.and_then(|next| bytes.get(..next.as_usize()))
        .unwrap_or(bytes)
}

/// Turns a truncation that [`before`] caused into what it means: a read
/// that needed bytes the file has, past the start of the next item, ran
/// into that item. A read past the end of the file stays a truncation.
fn bounded(
    error: dexrs_format::Error,
    item: Offset,
    file_len: usize,
    what: &'static str,
) -> dexrs_format::Error {
    match error {
        dexrs_format::Error::Truncated { at, need }
            if at
                .as_usize()
                .checked_add(need)
                .is_some_and(|end| end <= file_len) =>
        {
            dexrs_format::Error::Malformed { at: item, what }
        }
        other => other,
    }
}

/// What `info` found about one DEX file it could open.
#[derive(Debug, Clone)]
pub struct EntrySummary {
    /// The entry's label: its name, with `#<section>` for a container
    /// section.
    pub label: String,
    /// Position in load order, from zero.
    pub index: usize,
    /// Size of the logical file in bytes.
    pub size: usize,
    /// The format version.
    pub version: Version,
    /// Whether the bytes are borrowed from the artifact rather than
    /// inflated.
    pub borrowed: bool,
    /// Table sizes.
    pub tables: TableCounts,
    /// Code statistics.
    pub code: CodeCounts,
    /// Whether the header's Adler-32 matches the file.
    pub checksum_ok: bool,
    /// What [`Dex::verify`] reported.
    pub verify: std::result::Result<VerifyStats, dexrs_format::Error>,
    /// How long verification took.
    pub verify_time: Duration,
}

/// What `info` found.
#[derive(Debug, Clone)]
pub struct InfoSummary {
    /// The artifact's path.
    pub path: PathBuf,
    /// What the artifact is.
    pub kind: ArtifactKind,
    /// Size of the artifact in bytes.
    pub size: usize,
    /// Whether the artifact was memory-mapped rather than read.
    pub mapped: bool,
    /// SHA-256 of the artifact, as 64 hex digits.
    pub sha256: String,
    /// Number of entries of the archive, for a ZIP artifact.
    pub archive_entries: Option<u64>,
    /// The DEX files that could be opened, in load order. One that could
    /// not be opened is a [`FaultKind::Unopened`] fault instead.
    pub entries: Vec<EntrySummary>,
    /// Everything wrong with the DEX files, in load order: for each file,
    /// that it could not be opened, or else a failed verification, then an
    /// unreadable item, then a checksum mismatch (unless
    /// [`InfoOptions::ignore_checksum`] is set).
    pub faults: Vec<Fault>,
    /// How long the command took.
    pub elapsed: Duration,
}

impl InfoSummary {
    /// The error the command fails with: that of the first fault, or `None`
    /// when every DEX file passed.
    #[must_use]
    pub fn first_error(&self) -> Option<Error> {
        self.faults.first().map(Fault::to_error)
    }
}

/// Runs `info`, writing the report to `out`.
///
/// Fails when the artifact cannot be opened, its DEX files cannot be
/// listed or the report cannot be written. A problem with one DEX file does
/// not stop the report: it is reported in place and recorded as a
/// [`Fault`], so a summary comes back for every artifact that could be
/// read, and [`InfoSummary::first_error`] says whether the command
/// succeeded.
pub fn info(options: &InfoOptions, out: &mut dyn Write) -> Result<InfoSummary> {
    let start = Instant::now();
    let artifact = Artifact::open(&options.path)?;
    writeln!(out, "file       : {}", Safe(artifact.path().display()))?;
    writeln!(out, "kind       : {}", artifact.kind())?;
    writeln!(
        out,
        "size       : {} bytes ({})",
        artifact.bytes().len(),
        if artifact.is_mapped() {
            "memory-mapped"
        } else {
            "read into memory"
        }
    )?;
    let sha256 = artifact.sha256_hex();
    writeln!(out, "sha256     : {sha256}")?;
    let mut archive_entries = None;
    if let Some(zip) = artifact.zip() {
        archive_entries = Some(zip.entry_count());
        writeln!(
            out,
            "archive    : {} entries{}",
            zip.entry_count(),
            if zip.is_zip64() { " (zip64)" } else { "" }
        )?;
        if options.list_entries {
            list_archive(&zip, out)?;
        }
    }
    let entries = artifact.dex_entries()?;
    writeln!(out, "dex files  : {}", entries.len())?;
    let mut summaries = Vec::with_capacity(entries.len());
    let mut faults = Vec::new();
    for entry in &entries {
        if let Some(summary) = entry_info(entry, options, out, &mut faults)? {
            summaries.push(summary);
        }
    }
    let elapsed = start.elapsed();
    writeln!(out, "elapsed    : {:.2} ms", elapsed.as_secs_f64() * 1e3)?;
    Ok(InfoSummary {
        path: artifact.path().to_path_buf(),
        kind: artifact.kind(),
        size: artifact.bytes().len(),
        mapped: artifact.is_mapped(),
        sha256,
        archive_entries,
        entries: summaries,
        faults,
        elapsed,
    })
}

/// Lists every entry of an archive.
fn list_archive(zip: &ZipArchive<'_>, out: &mut dyn Write) -> Result<()> {
    writeln!(
        out,
        "  {:>10} {:>10}  {:<8} {:<8}  name",
        "compressed", "size", "method", "crc32"
    )?;
    for entry in zip.entries() {
        match entry {
            Ok(e) => writeln!(
                out,
                "  {:>10} {:>10}  {:<8} {:08x}  {}{}",
                e.compressed_size(),
                e.uncompressed_size(),
                e.method().to_string(),
                e.crc32(),
                SafeBytes(e.name_bytes()),
                if e.is_encrypted() { " (encrypted)" } else { "" }
            )?,
            Err(e) => {
                writeln!(out, "  !! {}", Safe(&e))?;
                break;
            }
        }
    }
    Ok(())
}

/// Reports one DEX file and records its faults; `None` for a file that
/// cannot be opened.
fn entry_info(
    entry: &DexEntry<'_>,
    options: &InfoOptions,
    out: &mut dyn Write,
    faults: &mut Vec<Fault>,
) -> Result<Option<EntrySummary>> {
    let label = entry.to_string();
    let dex = match entry.open() {
        Ok(dex) => dex,
        Err(dexrs_container::Error::Format { source, .. }) => {
            writeln!(
                out,
                "entry #{} {}: cannot be opened: {}",
                entry.index(),
                Safe(&label),
                Safe(&source)
            )?;
            faults.push(Fault {
                entry: label,
                kind: FaultKind::Unopened(source),
            });
            return Ok(None);
        }
        Err(other) => return Err(other.into()),
    };
    writeln!(
        out,
        "entry #{} {}: version {}, {} bytes ({})",
        entry.index(),
        Safe(&label),
        dex.version(),
        entry.range().len(),
        if entry.is_borrowed() {
            "borrowed"
        } else {
            "inflated"
        }
    )?;
    let tables = TableCounts::of(&dex);
    writeln!(
        out,
        "  string_ids {}, type_ids {}, proto_ids {}, field_ids {}, method_ids {}, class_defs {}",
        tables.strings,
        tables.types,
        tables.protos,
        tables.fields,
        tables.methods,
        tables.class_defs
    )?;
    writeln!(
        out,
        "  call_site_ids {}, method_handles {}, map items {}",
        tables.call_site_ids, tables.method_handles, tables.map_items
    )?;
    let (code, code_error) = CodeCounts::of(&dex);
    write!(
        out,
        "  classes with code: {} of {} ({} with class data",
        code.classes_with_code, tables.class_defs, code.classes_with_data
    )?;
    // Shared items are rare and worth seeing.
    if code.class_data_items != code.classes_with_data {
        let items = Count(u64::from(code.class_data_items), "class data item");
        write!(out, ", {items}")?;
    }
    writeln!(out, ")")?;
    write!(
        out,
        "  methods with code: {} of {} declared",
        code.methods_with_code, code.methods_declared
    )?;
    if code.code_items != code.methods_with_code {
        write!(out, ", {}", Count(code.code_items, "code item"))?;
    }
    writeln!(out)?;
    write!(
        out,
        "  instructions: {} decoded in {} code units",
        code.insns, code.code_units
    )?;
    if code.decode_errors > 0 {
        write!(
            out,
            ", {} {} at an undecodable instruction",
            Count(code.decode_errors, "code item"),
            if code.decode_errors == 1 {
                "stops"
            } else {
                "stop"
            }
        )?;
    }
    writeln!(out)?;
    if let Some(e) = &code_error {
        writeln!(
            out,
            "  !! {} could not be read, the first: {}",
            Count(code.unreadable, "class data or code item"),
            Safe(e)
        )?;
    }
    let stored = dex.header().checksum;
    let computed = dex.compute_checksum();
    let checksum_ok = stored == computed;
    if checksum_ok {
        writeln!(out, "  checksum: ok")?;
    } else {
        writeln!(
            out,
            "  checksum: MISMATCH: header {stored:#010x}, computed {computed:#010x}{}",
            if options.ignore_checksum {
                " (ignored)"
            } else {
                ""
            }
        )?;
    }
    let started = Instant::now();
    let verify = dex.verify();
    let verify_time = started.elapsed();
    match &verify {
        Ok(_) => writeln!(
            out,
            "  verify: ok ({:.2} ms)",
            verify_time.as_secs_f64() * 1e3
        )?,
        Err(e) => writeln!(out, "  verify: FAILED: {}", Safe(e))?,
    }
    if let Err(e) = &verify {
        faults.push(Fault {
            entry: label.clone(),
            kind: FaultKind::Invalid(e.clone()),
        });
    }
    if let Some(e) = code_error {
        faults.push(Fault {
            entry: label.clone(),
            kind: FaultKind::Unreadable(e),
        });
    }
    if !checksum_ok && !options.ignore_checksum {
        faults.push(Fault {
            entry: label.clone(),
            kind: FaultKind::Checksum { stored, computed },
        });
    }
    Ok(Some(EntrySummary {
        label,
        index: entry.index(),
        size: entry.range().len(),
        version: dex.version(),
        borrowed: entry.is_borrowed(),
        tables,
        code,
        checksum_ok,
        verify,
        verify_time,
    }))
}
