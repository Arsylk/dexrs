//! Zero-dependency lightweight Android `resources.arsc` (`RES_TABLE_TYPE`) ID → name/value resolver.
//!
//! Decodes Android's compiled resource table (`ResTable_header` / `ResTable_package` /
//! `ResTable_type`) without external crates or `unsafe` code. Supports UTF-16LE and
//! UTF-8/MUTF-8 string pools with offset-aliasing `Arc<str>` deduplication, standard 32-bit,
//! `FLAG_OFFSET16`, and `FLAG_SPARSE` entry offset tables, standard, complex/bag, and Android 13+
//! `FLAG_COMPACT` entries, and configuration-priority selection favoring default and English
//! configurations over arbitrary localized/density-specific variants.

use std::collections::{BTreeMap, HashMap};
use std::fmt;
use std::sync::{Arc, OnceLock};

use dexrs_container::{Artifact, ZipArchive};
use dexrs_json::JsonValue;

/// Maximum input size accepted by [`parse_arsc`] (128 MiB).
pub const MAX_ARSC_BYTES: usize = 128 * 1024 * 1024;

/// Maximum cumulative decoded string bytes allowed across string pools and entry values (128 MiB).
pub const MAX_DECODED_POOL_BYTES: usize = 128 * 1024 * 1024;

/// Maximum number of strings accepted in a single `RES_STRING_POOL_TYPE` chunk.
pub const MAX_STRINGS: usize = 1_500_000;

/// Maximum number of `RES_TABLE_PACKAGE_TYPE` chunks accepted in a resource table.
pub const MAX_PACKAGES: usize = 64;

/// Maximum number of unique resource entries accepted in a [`ResourceTable`].
pub const MAX_ENTRIES: usize = 2_000_000;

/// Maximum number of entries in a single `RES_TABLE_TYPE_TYPE` chunk (16-bit entry ID space).
const MAX_ENTRIES_PER_TYPE: usize = 65_536;

/// Maximum number of `RES_TABLE_TYPE_TYPE` chunks processed per package.
const MAX_TYPE_CHUNKS_PER_PKG: usize = 65_536;

// `ResChunk_header` chunk types (`androidfw/ResourceTypes.h`).
const RES_STRING_POOL_TYPE: u16 = 0x0001;
const RES_TABLE_TYPE: u16 = 0x0002;
const RES_TABLE_PACKAGE_TYPE: u16 = 0x0200;
const RES_TABLE_TYPE_TYPE: u16 = 0x0201;

// `ResStringPool_header` flags.
const STRING_POOL_UTF8_FLAG: u32 = 0x0100;

// `ResTable_type` flags.
const TYPE_FLAG_SPARSE: u8 = 0x01;
const TYPE_FLAG_OFFSET16: u8 = 0x02;

// `ResTable_type` missing-entry sentinels.
const NO_ENTRY_32: u32 = 0xFFFF_FFFF;
const NO_ENTRY_16: u16 = 0xFFFF;

// `ResTable_entry` flags.
const ENTRY_FLAG_COMPLEX: u16 = 0x0001;
const ENTRY_FLAG_COMPACT: u16 = 0x0008;

// `Res_value` data types.
const TYPE_REFERENCE: u8 = 0x01;
const TYPE_ATTRIBUTE: u8 = 0x02;
const TYPE_STRING: u8 = 0x03;
const TYPE_FLOAT: u8 = 0x04;
const TYPE_INT_DEC: u8 = 0x10;
const TYPE_INT_HEX: u8 = 0x11;
const TYPE_INT_BOOLEAN: u8 = 0x12;
const TYPE_INT_COLOR_ARGB8: u8 = 0x1c;
const TYPE_INT_COLOR_RGB8: u8 = 0x1d;
const TYPE_INT_COLOR_ARGB4: u8 = 0x1e;
const TYPE_INT_COLOR_RGB4: u8 = 0x1f;

/// Minimum `ResTable_package` header size (pre-Android 5 used 284 bytes; Android 5+ uses 288).
const MIN_PACKAGE_HEADER_SIZE: usize = 284;

/// Standard `ResTable_package` header size including `typeIdOffset`.
const EXT_PACKAGE_HEADER_SIZE: usize = 288;

/// Errors produced while decoding a binary `resources.arsc` (`RES_TABLE_TYPE`) stream
/// or extracting it from an archive.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum ArscError {
    /// Input exceeds [`MAX_ARSC_BYTES`].
    InputTooLarge {
        /// Actual byte length of the input.
        len: usize,
        /// Configured byte limit.
        limit: usize,
    },
    /// Root chunk does not have the `RES_TABLE_TYPE` (`0x0002`) magic.
    InvalidMagic {
        /// Chunk type found at offset 0.
        found: u16,
    },
    /// Input ended before a declared chunk or structure could be read.
    Truncated {
        /// Byte offset where the read began.
        offset: usize,
        /// Number of bytes required.
        needed: usize,
        /// Number of bytes remaining in the enclosing buffer.
        available: usize,
    },
    /// A `ResChunk_header` had invalid `header_size` or `size` fields.
    InvalidChunkHeader {
        /// Byte offset of the chunk.
        offset: usize,
        /// Raw chunk type.
        chunk_type: u16,
        /// Declared header size.
        header_size: u16,
        /// Declared total chunk size.
        chunk_size: u32,
    },
    /// A `RES_STRING_POOL_TYPE` chunk is structurally malformed.
    InvalidStringPool {
        /// Short description of the structural fault.
        reason: &'static str,
    },
    /// A `RES_TABLE_PACKAGE_TYPE` chunk is structurally malformed.
    InvalidPackage {
        /// Byte offset of the offending package chunk.
        offset: usize,
        /// Short description of the structural fault.
        reason: &'static str,
    },
    /// A `RES_TABLE_TYPE_TYPE` chunk is structurally malformed.
    InvalidTypeChunk {
        /// Byte offset of the offending type chunk.
        offset: usize,
        /// Short description of the structural fault.
        reason: &'static str,
    },
    /// A safety cap ([`MAX_STRINGS`], [`MAX_PACKAGES`], [`MAX_ENTRIES`], [`MAX_DECODED_POOL_BYTES`])
    /// was exceeded.
    LimitExceeded {
        /// Which bounded resource exceeded its limit.
        kind: &'static str,
        /// Declared or observed count.
        count: usize,
        /// Configured maximum count.
        limit: usize,
    },
    /// Extracting `resources.arsc` from a container archive failed.
    Container(Box<str>),
}

impl fmt::Display for ArscError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InputTooLarge { len, limit } => {
                write!(f, "ARSC input size {len} exceeds limit of {limit} bytes")
            }
            Self::InvalidMagic { found } => {
                write!(
                    f,
                    "invalid ARSC root chunk type 0x{found:04x} (expected 0x{RES_TABLE_TYPE:04x})"
                )
            }
            Self::Truncated {
                offset,
                needed,
                available,
            } => write!(
                f,
                "truncated ARSC at offset 0x{offset:x}: needed {needed} bytes, only {available} available"
            ),
            Self::InvalidChunkHeader {
                offset,
                chunk_type,
                header_size,
                chunk_size,
            } => write!(
                f,
                "invalid ARSC chunk header at offset 0x{offset:x} (type=0x{chunk_type:04x}, header_size={header_size}, size={chunk_size})"
            ),
            Self::InvalidStringPool { reason } => {
                write!(f, "invalid ARSC string pool: {reason}")
            }
            Self::InvalidPackage { offset, reason } => {
                write!(
                    f,
                    "invalid ARSC package chunk at offset 0x{offset:x}: {reason}"
                )
            }
            Self::InvalidTypeChunk { offset, reason } => {
                write!(
                    f,
                    "invalid ARSC type chunk at offset 0x{offset:x}: {reason}"
                )
            }
            Self::LimitExceeded { kind, count, limit } => {
                write!(f, "ARSC {kind} count {count} exceeds limit of {limit}")
            }
            Self::Container(msg) => write!(f, "failed to read resources.arsc: {msg}"),
        }
    }
}

impl std::error::Error for ArscError {}

/// A single resolved Android resource entry from `resources.arsc`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResourceEntry {
    /// Full 32-bit Android resource identifier (`0xPPTTEEEE`).
    pub id: u32,
    /// Resource package name (e.g. `"com.example.app"`).
    pub package: Arc<str>,
    /// Resource type name (e.g. `"string"`, `"xml"`, `"id"`, `"drawable"`).
    pub type_name: Arc<str>,
    /// Resource entry name (e.g. `"app_name"`, `"network_security_config"`).
    pub name: Arc<str>,
    /// Decoded scalar or string display value from the highest-priority configuration,
    /// or `None` for complex/bag entries (`@style/...`, `@array/...`, `@plurals/...`) and nulls.
    pub value: Option<Arc<str>>,
}

impl ResourceEntry {
    /// Returns the Android-style qualified resource name (`@{type}/{name}`).
    pub fn qualified_name(&self) -> String {
        format!("@{}/{}", self.type_name, self.name)
    }

    /// This entry as the sandbox VM reads it.
    #[must_use]
    pub fn to_eval(&self) -> dexrs_plugin::EvalResourceEntry {
        dexrs_plugin::EvalResourceEntry {
            package: self.package.to_string(),
            type_name: self.type_name.to_string(),
            name: self.name.to_string(),
            value: self.value.as_deref().map(str::to_owned),
        }
    }

    /// Serializes this resource entry to a [`JsonValue`].
    pub fn to_json(&self) -> JsonValue {
        JsonValue::object([
            ("id", JsonValue::str(&format!("0x{:08x}", self.id))),
            ("id_dec", JsonValue::int(i64::from(self.id))),
            ("package", JsonValue::str(&self.package)),
            ("type", JsonValue::str(&self.type_name)),
            ("name", JsonValue::str(&self.name)),
            ("qualified", JsonValue::str(&self.qualified_name())),
            (
                "value",
                self.value
                    .as_deref()
                    .map_or(JsonValue::Null, JsonValue::str),
            ),
        ])
    }
}

/// Lazy deterministic `(type_name -> entry_name -> [(package_name, res_id)])` lookup index
/// storing candidates in ascending `res_id` order.
type IdentifierIndex = BTreeMap<Arc<str>, BTreeMap<Arc<str>, Vec<(Arc<str>, u32)>>>;

/// Decoded Android `resources.arsc` table mapping 32-bit resource IDs to names and values.
#[derive(Debug, Default)]
pub struct ResourceTable {
    entries: Vec<ResourceEntry>,
    packages: Vec<Arc<str>>,
    identifier_index: OnceLock<IdentifierIndex>,
}

impl Clone for ResourceTable {
    fn clone(&self) -> Self {
        Self {
            entries: self.entries.clone(),
            packages: self.packages.clone(),
            identifier_index: OnceLock::new(),
        }
    }
}

impl PartialEq for ResourceTable {
    fn eq(&self, other: &Self) -> bool {
        self.entries == other.entries && self.packages == other.packages
    }
}

impl Eq for ResourceTable {}

impl ResourceTable {
    /// Looks up a resource entry by its 32-bit Android resource ID in `O(log n)` time.
    pub fn get(&self, id: u32) -> Option<&ResourceEntry> {
        let idx = self.entries.binary_search_by_key(&id, |e| e.id).ok()?;
        self.entries.get(idx)
    }

    /// Resolves a 32-bit Android resource ID by `(name, def_type, def_pkg)`, following Android's
    /// `Resources.getIdentifier(name, defType, defPackage)` conventions in `O(log n)` time via a
    /// lazily initialized `(type_name, entry_name)` index.
    ///
    /// Supports plain `(name, def_type, def_pkg)`, `"type/name"`, `"pkg:name"`, and
    /// `"pkg:type/name"` forms inside `name`, rejecting empty entry names, empty types, and empty
    /// package prefixes before `:` (such as `":string/app_name"`).
    ///
    /// Package matching rules:
    /// - When `name` contains an explicit inline `pkg:` prefix (e.g. `"com.other:string/app_name"`),
    ///   an exact `entry_pkg == inline_pkg` match is required; non-matching prefixes return `None`.
    /// - Otherwise, when `def_pkg` is non-empty, an exact `entry_pkg == def_pkg` match is
    ///   preferred. If no entry matches `def_pkg`, the lookup falls back to the lowest-ID
    ///   matching entry **only** when this table contains at most one resource package (handling
    ///   repackaged APKs whose manifest `package` differs from the single `resources.arsc`
    ///   package); multi-package tables return `None` instead of guessing across packages.
    /// - Otherwise (`def_pkg` is empty and no inline prefix was given), the matching entry with
    ///   the lowest 32-bit resource ID is returned.
    pub fn lookup_identifier(&self, name: &str, def_type: &str, def_pkg: &str) -> Option<u32> {
        if name.is_empty() || self.entries.is_empty() {
            return None;
        }
        let (inline_pkg, after_pkg) = match name.split_once(':') {
            Some((pkg, rest)) if !pkg.contains('/') => {
                if pkg.is_empty() {
                    return None;
                }
                (Some(pkg), rest)
            }
            _ => (None, name),
        };
        let (effective_type, effective_name) = match after_pkg.split_once('/') {
            Some((ty, entry)) => (ty, entry),
            None => (def_type, after_pkg),
        };
        if effective_type.is_empty() || effective_name.is_empty() {
            return None;
        }

        let candidates = self
            .identifier_index()
            .get(effective_type)?
            .get(effective_name)?;

        if let Some(pkg) = inline_pkg {
            return candidates
                .iter()
                .find(|(entry_pkg, _)| entry_pkg.as_ref() == pkg)
                .map(|&(_, id)| id);
        }

        if !def_pkg.is_empty() {
            if let Some(&(_, id)) = candidates
                .iter()
                .find(|(entry_pkg, _)| entry_pkg.as_ref() == def_pkg)
            {
                return Some(id);
            }
            return (self.packages.len() <= 1)
                .then(|| candidates.first().map(|&(_, id)| id))
                .flatten();
        }

        candidates.first().map(|&(_, id)| id)
    }

    fn identifier_index(&self) -> &IdentifierIndex {
        self.identifier_index.get_or_init(|| {
            let mut index: IdentifierIndex = BTreeMap::new();
            // `self.entries` is sorted by ascending `id`, so each bucket preserves ascending
            // `res_id` order without an extra sort pass.
            for entry in &self.entries {
                index
                    .entry(Arc::clone(&entry.type_name))
                    .or_default()
                    .entry(Arc::clone(&entry.name))
                    .or_default()
                    .push((Arc::clone(&entry.package), entry.id));
            }
            index
        })
    }

    /// Returns the number of unique resolved resource entries in this table.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Returns `true` if this table contains no resource entries.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Returns the list of resource package names discovered in this table.
    pub fn packages(&self) -> &[Arc<str>] {
        &self.packages
    }

    /// Returns all resolved resource entries sorted by ascending resource ID.
    pub fn entries(&self) -> &[ResourceEntry] {
        &self.entries
    }

    /// Searches resource entries using an optional case-insensitive `type_filter` and a
    /// case-insensitive substring `query` matched against `name`, `qualified_name`, or `value`.
    ///
    /// Returns `(page, total_matches)` paginated by `offset` and `limit`.
    pub fn search(
        &self,
        type_filter: Option<&str>,
        query: &str,
        limit: usize,
        offset: usize,
    ) -> (Vec<&ResourceEntry>, usize) {
        let type_filter = type_filter.filter(|s| !s.is_empty());
        let needle_lower = query.to_lowercase();
        let is_ascii_needle = needle_lower.is_ascii();
        let needs_qualified = needle_lower.contains('@') || needle_lower.contains('/');

        let mut page = Vec::with_capacity(limit.min(256));
        let mut total = 0usize;

        for entry in &self.entries {
            if let Some(tf) = type_filter {
                if !entry.type_name.eq_ignore_ascii_case(tf) {
                    continue;
                }
            }

            if !needle_lower.is_empty()
                && !entry_matches_query(entry, &needle_lower, is_ascii_needle, needs_qualified)
            {
                continue;
            }

            if total >= offset && page.len() < limit {
                page.push(entry);
            }
            total += 1;
        }

        (page, total)
    }
}

/// Extracts and parses `resources.arsc` from a [`dexrs_container::Artifact`].
///
/// Returns `None` if `artifact` is not a ZIP archive or does not contain a
/// top-level `resources.arsc` entry.
pub fn parse_resources_from_artifact(
    artifact: &Artifact,
) -> Option<Result<ResourceTable, ArscError>> {
    let zip = artifact.zip()?;
    extract_resources_from_zip(&zip)
}

/// Extracts and parses a top-level `resources.arsc` entry from a [`ZipArchive`].
///
/// Returns `None` if the archive has no `resources.arsc` entry.
pub fn extract_resources_from_zip(
    archive: &ZipArchive<'_>,
) -> Option<Result<ResourceTable, ArscError>> {
    let entry = match archive.find(b"resources.arsc") {
        Ok(Some(entry)) => entry,
        Ok(None) => return None,
        Err(err) => return Some(Err(ArscError::Container(err.to_string().into_boxed_str()))),
    };
    let mut budget = MAX_ARSC_BYTES as u64;
    let data = match entry.read_within(&mut budget) {
        Ok(data) => data,
        Err(err) => return Some(Err(ArscError::Container(err.to_string().into_boxed_str()))),
    };
    Some(parse_arsc(&data))
}

/// Parses a binary Android `resources.arsc` (`RES_TABLE_TYPE`) byte slice into a [`ResourceTable`].
pub fn parse_arsc(bytes: &[u8]) -> Result<ResourceTable, ArscError> {
    if bytes.len() > MAX_ARSC_BYTES {
        return Err(ArscError::InputTooLarge {
            len: bytes.len(),
            limit: MAX_ARSC_BYTES,
        });
    }

    let root = read_chunk_header(bytes, 0)?;
    if root.chunk_type != RES_TABLE_TYPE {
        return Err(ArscError::InvalidMagic {
            found: root.chunk_type,
        });
    }

    let root_header_size = usize::from(root.header_size);
    let root_size = root.chunk_size as usize;
    if root_header_size < 12 || root_size < root_header_size {
        return Err(ArscError::InvalidChunkHeader {
            offset: 0,
            chunk_type: root.chunk_type,
            header_size: root.header_size,
            chunk_size: root.chunk_size,
        });
    }
    if root_size > bytes.len() {
        return Err(ArscError::Truncated {
            offset: 0,
            needed: root_size,
            available: bytes.len(),
        });
    }

    let declared_packages = read_u32_le(bytes, 8).ok_or(ArscError::Truncated {
        offset: 8,
        needed: 4,
        available: bytes.len().saturating_sub(8),
    })? as usize;
    if declared_packages > MAX_PACKAGES {
        return Err(ArscError::LimitExceeded {
            kind: "packages",
            count: declared_packages,
            limit: MAX_PACKAGES,
        });
    }

    // First pass over top-level child chunks: validate framing, locate the global string pool,
    // and collect package chunk spans.
    let mut global_pool_span: Option<(usize, usize, usize)> = None;
    let mut package_spans: Vec<(usize, usize, usize)> = Vec::new();

    let mut pos = root_header_size;
    while pos < root_size {
        let remaining = root_size - pos;
        if remaining < 8 {
            break;
        }
        let hdr = read_chunk_header(bytes, pos)?;
        let header_size = usize::from(hdr.header_size);
        let chunk_size = hdr.chunk_size as usize;
        if header_size < 8 || chunk_size < header_size {
            return Err(ArscError::InvalidChunkHeader {
                offset: pos,
                chunk_type: hdr.chunk_type,
                header_size: hdr.header_size,
                chunk_size: hdr.chunk_size,
            });
        }
        let Some(chunk_end) = pos.checked_add(chunk_size) else {
            return Err(ArscError::Truncated {
                offset: pos,
                needed: chunk_size,
                available: remaining,
            });
        };
        if chunk_end > root_size {
            return Err(ArscError::Truncated {
                offset: pos,
                needed: chunk_size,
                available: remaining,
            });
        }

        match hdr.chunk_type {
            RES_STRING_POOL_TYPE => {
                if global_pool_span.is_none() {
                    global_pool_span = Some((pos, chunk_end, header_size));
                }
            }
            RES_TABLE_PACKAGE_TYPE => {
                if package_spans.len() >= MAX_PACKAGES {
                    return Err(ArscError::LimitExceeded {
                        kind: "packages",
                        count: package_spans.len() + 1,
                        limit: MAX_PACKAGES,
                    });
                }
                package_spans.push((pos, chunk_end, header_size));
            }
            _ => {}
        }

        pos = chunk_end;
    }

    let mut pool_bytes_used: usize = 0;
    let global_strings: Vec<Arc<str>> = if let Some((start, end, hdr_size)) = global_pool_span {
        let Some(chunk) = bytes.get(start..end) else {
            return Err(ArscError::Truncated {
                offset: start,
                needed: end.saturating_sub(start),
                available: bytes.len().saturating_sub(start),
            });
        };
        parse_string_pool(chunk, hdr_size, &mut pool_bytes_used)?
    } else {
        Vec::new()
    };

    let mut builder = TableBuilder {
        global_strings: &global_strings,
        pool_bytes_used: &mut pool_bytes_used,
        value_bytes_used: 0,
        entries: HashMap::new(),
        packages: Vec::new(),
    };

    for (start, end, hdr_size) in package_spans {
        let Some(pkg_chunk) = bytes.get(start..end) else {
            return Err(ArscError::Truncated {
                offset: start,
                needed: end.saturating_sub(start),
                available: bytes.len().saturating_sub(start),
            });
        };
        parse_package_chunk(pkg_chunk, start, hdr_size, &mut builder)?;
    }

    let mut entries: Vec<ResourceEntry> = builder
        .entries
        .into_values()
        .map(|(_, entry)| entry)
        .collect();
    entries.sort_unstable_by_key(|e| e.id);

    Ok(ResourceTable {
        entries,
        packages: builder.packages,
        identifier_index: OnceLock::new(),
    })
}

// ---------------------------------------------------------------------------
// Internal parser state & chunk decoders
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug)]
struct ChunkHeader {
    chunk_type: u16,
    header_size: u16,
    chunk_size: u32,
}

struct TableBuilder<'a> {
    global_strings: &'a [Arc<str>],
    pool_bytes_used: &'a mut usize,
    value_bytes_used: usize,
    entries: HashMap<u32, (u32, ResourceEntry)>,
    packages: Vec<Arc<str>>,
}

impl TableBuilder<'_> {
    fn register_package(&mut self, name: &Arc<str>) {
        if !name.is_empty() && !self.packages.iter().any(|p| p.as_ref() == name.as_ref()) {
            self.packages.push(Arc::clone(name));
        }
    }

    fn should_decode(&self, id: u32, priority: u32) -> bool {
        match self.entries.get(&id) {
            None => true,
            Some(&(existing_prio, ref existing)) => {
                priority > existing_prio || (priority == existing_prio && existing.value.is_none())
            }
        }
    }

    fn insert_entry(&mut self, priority: u32, mut entry: ResourceEntry) -> Result<(), ArscError> {
        let new_val_len = entry.value.as_deref().map_or(0, str::len);
        if let Some((existing_prio, existing)) = self.entries.get_mut(&entry.id) {
            if priority > *existing_prio {
                // Preserve a valid decoded value from a lower-priority config if the higher-priority
                // config carries `None` (for example `TYPE_NULL` or an undecoded dimension).
                if entry.value.is_none() && existing.value.is_some() {
                    entry.value.clone_from(&existing.value);
                }
                let final_val_len = entry.value.as_deref().map_or(0, str::len);
                let old_val_len = existing.value.as_deref().map_or(0, str::len);
                let next_bytes = self
                    .value_bytes_used
                    .saturating_sub(old_val_len)
                    .saturating_add(final_val_len);
                if next_bytes > MAX_DECODED_POOL_BYTES {
                    return Err(ArscError::LimitExceeded {
                        kind: "decoded resource value bytes",
                        count: next_bytes,
                        limit: MAX_DECODED_POOL_BYTES,
                    });
                }
                self.value_bytes_used = next_bytes;
                *existing_prio = priority;
                *existing = entry;
            } else if priority == *existing_prio
                && existing.value.is_none()
                && entry.value.is_some()
            {
                let next_bytes = self.value_bytes_used.saturating_add(new_val_len);
                if next_bytes > MAX_DECODED_POOL_BYTES {
                    return Err(ArscError::LimitExceeded {
                        kind: "decoded resource value bytes",
                        count: next_bytes,
                        limit: MAX_DECODED_POOL_BYTES,
                    });
                }
                self.value_bytes_used = next_bytes;
                *existing = entry;
            }
            return Ok(());
        }

        if self.entries.len() >= MAX_ENTRIES {
            return Err(ArscError::LimitExceeded {
                kind: "resource entries",
                count: self.entries.len() + 1,
                limit: MAX_ENTRIES,
            });
        }
        let next_bytes = self.value_bytes_used.saturating_add(new_val_len);
        if next_bytes > MAX_DECODED_POOL_BYTES {
            return Err(ArscError::LimitExceeded {
                kind: "decoded resource value bytes",
                count: next_bytes,
                limit: MAX_DECODED_POOL_BYTES,
            });
        }
        self.value_bytes_used = next_bytes;
        self.entries.insert(entry.id, (priority, entry));
        Ok(())
    }
}

fn parse_package_chunk(
    chunk: &[u8],
    abs_offset: usize,
    header_size: usize,
    builder: &mut TableBuilder<'_>,
) -> Result<(), ArscError> {
    if header_size < MIN_PACKAGE_HEADER_SIZE || chunk.len() < header_size {
        return Err(ArscError::InvalidPackage {
            offset: abs_offset,
            reason: "package header_size is smaller than 284 bytes",
        });
    }

    let raw_pkg_id = read_u32_le(chunk, 8).ok_or(ArscError::InvalidPackage {
        offset: abs_offset,
        reason: "truncated package id",
    })?;
    let pkg_id = (raw_pkg_id & 0xFF) as u8;

    let name_bytes = chunk.get(12..268).ok_or(ArscError::InvalidPackage {
        offset: abs_offset,
        reason: "truncated package name",
    })?;
    let pkg_name: Arc<str> = Arc::from(decode_fixed_utf16_nul(name_bytes));
    builder.register_package(&pkg_name);

    let type_strings_off = read_u32_le(chunk, 268).ok_or(ArscError::InvalidPackage {
        offset: abs_offset,
        reason: "truncated type_strings_off",
    })? as usize;
    let key_strings_off = read_u32_le(chunk, 276).ok_or(ArscError::InvalidPackage {
        offset: abs_offset,
        reason: "truncated key_strings_off",
    })? as usize;
    let type_id_offset = if header_size >= EXT_PACKAGE_HEADER_SIZE {
        let raw = read_u32_le(chunk, 284).unwrap_or(0) as usize;
        if raw > 255 {
            return Err(ArscError::InvalidPackage {
                offset: abs_offset,
                reason: "typeIdOffset exceeds 255",
            });
        }
        raw
    } else {
        0
    };

    let mut type_strings: Option<Vec<Arc<str>>> = None;
    let mut key_strings: Option<Vec<Arc<str>>> = None;
    let mut type_chunks_seen: usize = 0;

    if type_strings_off != 0 {
        type_strings = Some(parse_pool_at_offset(
            chunk,
            abs_offset,
            type_strings_off,
            header_size,
            builder.pool_bytes_used,
        )?);
    }
    if key_strings_off != 0 {
        key_strings = Some(parse_pool_at_offset(
            chunk,
            abs_offset,
            key_strings_off,
            header_size,
            builder.pool_bytes_used,
        )?);
    }

    let mut pos = header_size;
    while pos < chunk.len() {
        let remaining = chunk.len() - pos;
        if remaining < 8 {
            break;
        }
        let child_abs = abs_offset.saturating_add(pos);
        let hdr = read_chunk_header(chunk, pos)?;
        let child_hdr_size = usize::from(hdr.header_size);
        let child_size = hdr.chunk_size as usize;
        if child_hdr_size < 8 || child_size < child_hdr_size {
            return Err(ArscError::InvalidChunkHeader {
                offset: child_abs,
                chunk_type: hdr.chunk_type,
                header_size: hdr.header_size,
                chunk_size: hdr.chunk_size,
            });
        }
        let Some(child_end) = pos.checked_add(child_size) else {
            return Err(ArscError::Truncated {
                offset: child_abs,
                needed: child_size,
                available: remaining,
            });
        };
        if child_end > chunk.len() {
            return Err(ArscError::Truncated {
                offset: child_abs,
                needed: child_size,
                available: remaining,
            });
        }
        let Some(child_bytes) = chunk.get(pos..child_end) else {
            return Err(ArscError::Truncated {
                offset: child_abs,
                needed: child_size,
                available: remaining,
            });
        };

        match hdr.chunk_type {
            RES_STRING_POOL_TYPE => {
                if pos != type_strings_off && pos != key_strings_off {
                    if type_strings.is_none() {
                        type_strings = Some(parse_string_pool(
                            child_bytes,
                            child_hdr_size,
                            builder.pool_bytes_used,
                        )?);
                    } else if key_strings.is_none() {
                        key_strings = Some(parse_string_pool(
                            child_bytes,
                            child_hdr_size,
                            builder.pool_bytes_used,
                        )?);
                    }
                }
            }
            RES_TABLE_TYPE_TYPE => {
                type_chunks_seen = type_chunks_seen.saturating_add(1);
                if type_chunks_seen > MAX_TYPE_CHUNKS_PER_PKG {
                    return Err(ArscError::LimitExceeded {
                        kind: "type chunks",
                        count: type_chunks_seen,
                        limit: MAX_TYPE_CHUNKS_PER_PKG,
                    });
                }
                let ts = type_strings.as_deref().unwrap_or(&[]);
                let ks = key_strings.as_deref().unwrap_or(&[]);
                parse_type_chunk(
                    child_bytes,
                    child_abs,
                    child_hdr_size,
                    pkg_id,
                    &pkg_name,
                    type_id_offset,
                    ts,
                    ks,
                    builder,
                )?;
            }
            // Skip `RES_TABLE_TYPE_SPEC_TYPE` (`0x0202`) and unknown package child chunks cleanly.
            _ => {}
        }

        pos = child_end;
    }

    Ok(())
}

fn parse_pool_at_offset(
    pkg_chunk: &[u8],
    pkg_abs_offset: usize,
    rel_off: usize,
    pkg_header_size: usize,
    pool_bytes_used: &mut usize,
) -> Result<Vec<Arc<str>>, ArscError> {
    if rel_off < pkg_header_size || rel_off >= pkg_chunk.len() {
        return Err(ArscError::InvalidPackage {
            offset: pkg_abs_offset,
            reason: "string pool offset out of package bounds",
        });
    }
    let abs = pkg_abs_offset.saturating_add(rel_off);
    let hdr = read_chunk_header(pkg_chunk, rel_off)?;
    if hdr.chunk_type != RES_STRING_POOL_TYPE {
        return Err(ArscError::InvalidPackage {
            offset: abs,
            reason: "package string pool offset does not point to RES_STRING_POOL_TYPE",
        });
    }
    let hdr_size = usize::from(hdr.header_size);
    let size = hdr.chunk_size as usize;
    if hdr_size < 28 || size < hdr_size {
        return Err(ArscError::InvalidChunkHeader {
            offset: abs,
            chunk_type: hdr.chunk_type,
            header_size: hdr.header_size,
            chunk_size: hdr.chunk_size,
        });
    }
    let Some(end) = rel_off.checked_add(size) else {
        return Err(ArscError::Truncated {
            offset: abs,
            needed: size,
            available: pkg_chunk.len().saturating_sub(rel_off),
        });
    };
    let Some(pool_bytes) = pkg_chunk.get(rel_off..end) else {
        return Err(ArscError::Truncated {
            offset: abs,
            needed: size,
            available: pkg_chunk.len().saturating_sub(rel_off),
        });
    };
    parse_string_pool(pool_bytes, hdr_size, pool_bytes_used)
}

#[allow(clippy::too_many_arguments)]
fn parse_type_chunk(
    chunk: &[u8],
    abs_offset: usize,
    header_size: usize,
    pkg_id: u8,
    pkg_name: &Arc<str>,
    type_id_offset: usize,
    type_strings: &[Arc<str>],
    key_strings: &[Arc<str>],
    builder: &mut TableBuilder<'_>,
) -> Result<(), ArscError> {
    if header_size < 20 || chunk.len() < header_size {
        return Err(ArscError::InvalidTypeChunk {
            offset: abs_offset,
            reason: "type chunk header_size is smaller than 20 bytes",
        });
    }

    let type_id = *chunk.get(8).ok_or(ArscError::InvalidTypeChunk {
        offset: abs_offset,
        reason: "truncated type_id",
    })?;
    if type_id == 0 {
        return Ok(());
    }
    let flags = *chunk.get(9).ok_or(ArscError::InvalidTypeChunk {
        offset: abs_offset,
        reason: "truncated flags",
    })?;
    let entry_count = read_u32_le(chunk, 12).ok_or(ArscError::InvalidTypeChunk {
        offset: abs_offset,
        reason: "truncated entry_count",
    })? as usize;
    let entries_start = read_u32_le(chunk, 16).ok_or(ArscError::InvalidTypeChunk {
        offset: abs_offset,
        reason: "truncated entries_start",
    })? as usize;

    if entry_count > MAX_ENTRIES_PER_TYPE {
        return Err(ArscError::LimitExceeded {
            kind: "type entries",
            count: entry_count,
            limit: MAX_ENTRIES_PER_TYPE,
        });
    }
    if entry_count == 0 {
        return Ok(());
    }

    let Some(effective_type_id) = usize::from(type_id)
        .checked_add(type_id_offset)
        .and_then(|v| u8::try_from(v).ok())
    else {
        return Err(ArscError::InvalidTypeChunk {
            offset: abs_offset,
            reason: "type_id + type_id_offset exceeds 255",
        });
    };

    let is_sparse = (flags & TYPE_FLAG_SPARSE) != 0;
    let is_offset16 = !is_sparse && (flags & TYPE_FLAG_OFFSET16) != 0;

    let slot_width: usize = if is_offset16 { 2 } else { 4 };
    let Some(table_bytes) = entry_count.checked_mul(slot_width) else {
        return Err(ArscError::InvalidTypeChunk {
            offset: abs_offset,
            reason: "entry offset table size overflow",
        });
    };
    let Some(table_end) = header_size.checked_add(table_bytes) else {
        return Err(ArscError::InvalidTypeChunk {
            offset: abs_offset,
            reason: "entry offset table end overflow",
        });
    };
    if table_end > chunk.len() {
        return Err(ArscError::Truncated {
            offset: abs_offset.saturating_add(header_size),
            needed: table_bytes,
            available: chunk.len().saturating_sub(header_size),
        });
    }

    let type_name = resolve_type_name(type_id, effective_type_id, type_strings);
    let priority = config_priority(chunk, header_size);
    let id_prefix = (u32::from(pkg_id) << 24) | (u32::from(effective_type_id) << 16);

    for i in 0..entry_count {
        let (entry_id, rel_offset) = if is_sparse {
            let slot_pos = header_size + i * 4;
            let Some(idx) = read_u16_le(chunk, slot_pos) else {
                break;
            };
            let Some(off_div4) = read_u16_le(chunk, slot_pos + 2) else {
                break;
            };
            (idx, usize::from(off_div4) * 4)
        } else if is_offset16 {
            let Ok(idx) = u16::try_from(i) else {
                break;
            };
            let slot_pos = header_size + i * 2;
            let Some(off_div4) = read_u16_le(chunk, slot_pos) else {
                break;
            };
            if off_div4 == NO_ENTRY_16 {
                continue;
            }
            (idx, usize::from(off_div4) * 4)
        } else {
            let Ok(idx) = u16::try_from(i) else {
                break;
            };
            let slot_pos = header_size + i * 4;
            let Some(off) = read_u32_le(chunk, slot_pos) else {
                break;
            };
            if off == NO_ENTRY_32 {
                continue;
            }
            (idx, off as usize)
        };

        let res_id = id_prefix | u32::from(entry_id);
        if !builder.should_decode(res_id, priority) {
            continue;
        }

        let Some(entry_pos) = entries_start.checked_add(rel_offset) else {
            return Err(ArscError::InvalidTypeChunk {
                offset: abs_offset,
                reason: "entry offset overflow",
            });
        };
        if entry_pos.checked_add(8).is_none_or(|end| end > chunk.len()) {
            return Err(ArscError::Truncated {
                offset: abs_offset.saturating_add(entry_pos),
                needed: 8,
                available: chunk.len().saturating_sub(entry_pos),
            });
        }

        let word0 = read_u16_le(chunk, entry_pos).ok_or(ArscError::InvalidTypeChunk {
            offset: abs_offset,
            reason: "truncated entry word0",
        })?;
        let entry_flags = read_u16_le(chunk, entry_pos + 2).ok_or(ArscError::InvalidTypeChunk {
            offset: abs_offset,
            reason: "truncated entry flags",
        })?;
        let word2 = read_u32_le(chunk, entry_pos + 4).ok_or(ArscError::InvalidTypeChunk {
            offset: abs_offset,
            reason: "truncated entry word2",
        })?;

        // Resolve `key_strings` BEFORE decoding `Res_value` so invalid/out-of-bounds keys
        // cannot force wasted decoding work on crafted sparse tables.
        let is_compact = (entry_flags & ENTRY_FLAG_COMPACT) != 0;
        let key_idx = if is_compact { u32::from(word0) } else { word2 };
        let Some(name) = key_strings.get(key_idx as usize) else {
            continue;
        };

        let value = if is_compact {
            let data_type = (entry_flags >> 8) as u8;
            decode_res_value(data_type, word2, builder.global_strings)
        } else {
            let entry_size = usize::from(word0);
            if entry_size < 8 {
                continue;
            }
            if (entry_flags & ENTRY_FLAG_COMPLEX) != 0 {
                None
            } else {
                let Some(val_pos) = entry_pos.checked_add(entry_size) else {
                    return Err(ArscError::InvalidTypeChunk {
                        offset: abs_offset,
                        reason: "Res_value offset overflow",
                    });
                };
                if val_pos.checked_add(8).is_none_or(|end| end > chunk.len()) {
                    return Err(ArscError::Truncated {
                        offset: abs_offset.saturating_add(val_pos),
                        needed: 8,
                        available: chunk.len().saturating_sub(val_pos),
                    });
                }
                let data_type = chunk.get(val_pos + 3).copied().unwrap_or(0);
                let data = read_u32_le(chunk, val_pos + 4).unwrap_or(0);
                decode_res_value(data_type, data, builder.global_strings)
            }
        };

        let entry = ResourceEntry {
            id: res_id,
            package: Arc::clone(pkg_name),
            type_name: Arc::clone(&type_name),
            name: Arc::clone(name),
            value,
        };
        builder.insert_entry(priority, entry)?;
    }

    Ok(())
}

fn resolve_type_name(
    local_type_id: u8,
    effective_type_id: u8,
    type_strings: &[Arc<str>],
) -> Arc<str> {
    let idx_from_1 = usize::from(local_type_id).saturating_sub(1);
    if let Some(name) = type_strings.get(idx_from_1) {
        return Arc::clone(name);
    }
    Arc::from(format!("type_{effective_type_id:02x}"))
}

/// Scores a `ResTable_config` embedded at offset `20..header_size` of a `ResTable_type` chunk.
///
/// Higher scores win when deduplicating multiple configurations of the same resource ID:
/// - Default (unqualified) configurations score highest.
/// - English (`en`, then `en-US`, then `en-*`) scores above other locales when no default exists.
/// - Default density (`0`) scores above density-specific variants.
/// - Configurations with fewer extra qualifiers (SDK version, night mode, orientation, etc.)
///   score above more specialized ones.
fn config_priority(chunk: &[u8], header_size: usize) -> u32 {
    if header_size < 24 {
        return 1300;
    }
    let declared_cfg_size = read_u32_le(chunk, 20).unwrap_or(0) as usize;
    let cfg_len = declared_cfg_size.min(header_size.saturating_sub(20));
    let Some(cfg) = chunk.get(20..20 + cfg_len) else {
        return 1300;
    };

    let lang = [
        cfg.get(8).copied().unwrap_or(0),
        cfg.get(9).copied().unwrap_or(0),
    ];
    let country = [
        cfg.get(10).copied().unwrap_or(0),
        cfg.get(11).copied().unwrap_or(0),
    ];
    let density = read_u16_le(cfg, 14).unwrap_or(0);

    let locale_score: u32 = if lang == [0, 0] && country == [0, 0] {
        1000
    } else if lang == *b"en" && country == [0, 0] {
        600
    } else if lang == *b"en" && country == *b"US" {
        500
    } else if lang == *b"en" {
        400
    } else {
        0
    };

    let density_score: u32 = match density {
        0 => 200,
        160 | 320 | 480 => 50,
        _ => 0,
    };

    // Count non-zero qualifier bytes outside `size` (0..4), `language` (8..10),
    // `country` (10..12), and `density` (14..16).
    let mut extra_non_zero: u32 = 0;
    for (idx, &b) in cfg.iter().enumerate() {
        if b != 0 && idx >= 4 && !matches!(idx, 8..=11 | 14..=15) {
            extra_non_zero = extra_non_zero.saturating_add(1);
        }
    }
    let extra_score = 100u32.saturating_sub(extra_non_zero.min(100));

    locale_score + density_score + extra_score
}

fn decode_res_value(data_type: u8, data: u32, global_strings: &[Arc<str>]) -> Option<Arc<str>> {
    match data_type {
        TYPE_STRING => global_strings.get(data as usize).map(Arc::clone),
        TYPE_INT_DEC => Some(Arc::from((data as i32).to_string())),
        TYPE_INT_HEX => Some(Arc::from(format!("0x{data:x}"))),
        TYPE_INT_BOOLEAN => Some(Arc::from(if data != 0 { "true" } else { "false" })),
        TYPE_INT_COLOR_ARGB8 | TYPE_INT_COLOR_ARGB4 => Some(Arc::from(format!("#{data:08x}"))),
        TYPE_INT_COLOR_RGB8 | TYPE_INT_COLOR_RGB4 => {
            Some(Arc::from(format!("#{:06x}", data & 0x00FF_FFFF)))
        }
        TYPE_REFERENCE => Some(Arc::from(format!("@0x{data:08x}"))),
        TYPE_ATTRIBUTE => Some(Arc::from(format!("?0x{data:08x}"))),
        TYPE_FLOAT => Some(Arc::from(format!("{}", f32::from_bits(data)))),
        _ => None,
    }
}

fn decode_fixed_utf16_nul(raw: &[u8]) -> String {
    let units = raw
        .chunks_exact(2)
        .filter_map(|pair| {
            let arr: [u8; 2] = pair.try_into().ok()?;
            Some(u16::from_le_bytes(arr))
        })
        .take_while(|&u| u != 0);
    let mut out = String::new();
    for decoded in char::decode_utf16(units) {
        out.push(decoded.unwrap_or(char::REPLACEMENT_CHARACTER));
    }
    out
}

// ---------------------------------------------------------------------------
// String pool decoder (UTF-16LE + UTF-8/MUTF-8 with offset-aliasing Arc dedup)
// ---------------------------------------------------------------------------

fn parse_string_pool(
    chunk: &[u8],
    header_size: usize,
    pool_bytes_used: &mut usize,
) -> Result<Vec<Arc<str>>, ArscError> {
    if header_size < 28 || chunk.len() < header_size {
        return Err(ArscError::InvalidStringPool {
            reason: "header_size is smaller than 28 bytes",
        });
    }

    let string_count = read_u32_le(chunk, 8).ok_or(ArscError::InvalidStringPool {
        reason: "truncated string_count",
    })? as usize;
    let _style_count = read_u32_le(chunk, 12).ok_or(ArscError::InvalidStringPool {
        reason: "truncated style_count",
    })?;
    let flags = read_u32_le(chunk, 16).ok_or(ArscError::InvalidStringPool {
        reason: "truncated flags",
    })?;
    let strings_start = read_u32_le(chunk, 20).ok_or(ArscError::InvalidStringPool {
        reason: "truncated strings_start",
    })? as usize;

    if string_count > MAX_STRINGS {
        return Err(ArscError::LimitExceeded {
            kind: "string pool",
            count: string_count,
            limit: MAX_STRINGS,
        });
    }

    let Some(offsets_bytes) = string_count.checked_mul(4) else {
        return Err(ArscError::InvalidStringPool {
            reason: "string offset table size overflow",
        });
    };
    let Some(offsets_end) = header_size.checked_add(offsets_bytes) else {
        return Err(ArscError::InvalidStringPool {
            reason: "string offset table end overflow",
        });
    };
    if offsets_end > chunk.len() {
        return Err(ArscError::InvalidStringPool {
            reason: "string offset table extends past chunk",
        });
    }

    if string_count == 0 {
        return Ok(Vec::new());
    }
    if strings_start >= chunk.len() {
        return Err(ArscError::InvalidStringPool {
            reason: "strings_start out of bounds",
        });
    }

    let is_utf8 = (flags & STRING_POOL_UTF8_FLAG) != 0;
    let mut strings: Vec<Arc<str>> = Vec::with_capacity(string_count.min(4096));
    let mut decoded_cache: HashMap<usize, Arc<str>> = HashMap::new();

    for i in 0..string_count {
        let entry_off_pos = header_size + i * 4;
        let rel_offset = read_u32_le(chunk, entry_off_pos).ok_or(ArscError::InvalidStringPool {
            reason: "truncated string offset entry",
        })? as usize;
        let Some(str_pos) = strings_start.checked_add(rel_offset) else {
            return Err(ArscError::InvalidStringPool {
                reason: "string data offset overflow",
            });
        };
        if str_pos >= chunk.len() {
            return Err(ArscError::InvalidStringPool {
                reason: "string data offset out of bounds",
            });
        }

        if let Some(cached) = decoded_cache.get(&str_pos) {
            strings.push(Arc::clone(cached));
            continue;
        }

        let remaining_budget = MAX_DECODED_POOL_BYTES.saturating_sub(*pool_bytes_used);
        let decoded = if is_utf8 {
            decode_pool_utf8(chunk, str_pos, remaining_budget)?
        } else {
            decode_pool_utf16(chunk, str_pos, remaining_budget)?
        };

        let next_total = pool_bytes_used.saturating_add(decoded.len());
        if next_total > MAX_DECODED_POOL_BYTES {
            return Err(ArscError::LimitExceeded {
                kind: "decoded string pool bytes",
                count: next_total,
                limit: MAX_DECODED_POOL_BYTES,
            });
        }
        *pool_bytes_used = next_total;

        let shared: Arc<str> = Arc::from(decoded);
        decoded_cache.insert(str_pos, Arc::clone(&shared));
        strings.push(shared);
    }

    Ok(strings)
}

fn decode_pool_utf16(
    chunk: &[u8],
    start: usize,
    remaining_budget: usize,
) -> Result<String, ArscError> {
    let mut pos = start;
    let first = read_u16_le(chunk, pos).ok_or(ArscError::InvalidStringPool {
        reason: "truncated UTF-16 string length",
    })?;
    pos += 2;
    let char_len = if (first & 0x8000) != 0 {
        let second = read_u16_le(chunk, pos).ok_or(ArscError::InvalidStringPool {
            reason: "truncated extended UTF-16 string length",
        })?;
        pos += 2;
        (usize::from(first & 0x7FFF) << 16) | usize::from(second)
    } else {
        usize::from(first)
    };

    let Some(byte_len) = char_len.checked_mul(2) else {
        return Err(ArscError::InvalidStringPool {
            reason: "UTF-16 string byte length overflow",
        });
    };
    let Some(end) = pos.checked_add(byte_len) else {
        return Err(ArscError::InvalidStringPool {
            reason: "UTF-16 string end overflow",
        });
    };
    let Some(raw) = chunk.get(pos..end) else {
        return Err(ArscError::InvalidStringPool {
            reason: "UTF-16 string extends past string pool chunk",
        });
    };
    // Each UTF-16 code unit produces at least 1 UTF-8 byte.
    if char_len > remaining_budget {
        return Err(ArscError::LimitExceeded {
            kind: "decoded string pool bytes",
            count: MAX_DECODED_POOL_BYTES
                .saturating_sub(remaining_budget)
                .saturating_add(char_len),
            limit: MAX_DECODED_POOL_BYTES,
        });
    }

    let mut out = String::with_capacity(char_len.min(remaining_budget));
    let units = raw.chunks_exact(2).filter_map(|pair| {
        let arr: [u8; 2] = pair.try_into().ok()?;
        Some(u16::from_le_bytes(arr))
    });
    for decoded in char::decode_utf16(units) {
        let ch = decoded.unwrap_or(char::REPLACEMENT_CHARACTER);
        if out.len().saturating_add(ch.len_utf8()) > remaining_budget {
            return Err(ArscError::LimitExceeded {
                kind: "decoded string pool bytes",
                count: MAX_DECODED_POOL_BYTES
                    .saturating_sub(remaining_budget)
                    .saturating_add(out.len().saturating_add(ch.len_utf8())),
                limit: MAX_DECODED_POOL_BYTES,
            });
        }
        out.push(ch);
    }
    Ok(out)
}

fn read_utf8_len(chunk: &[u8], pos: &mut usize) -> Result<usize, ArscError> {
    let first = *chunk.get(*pos).ok_or(ArscError::InvalidStringPool {
        reason: "truncated UTF-8 string length",
    })?;
    *pos += 1;
    if (first & 0x80) != 0 {
        let second = *chunk.get(*pos).ok_or(ArscError::InvalidStringPool {
            reason: "truncated extended UTF-8 string length",
        })?;
        *pos += 1;
        Ok((usize::from(first & 0x7F) << 8) | usize::from(second))
    } else {
        Ok(usize::from(first))
    }
}

fn decode_pool_utf8(
    chunk: &[u8],
    start: usize,
    remaining_budget: usize,
) -> Result<String, ArscError> {
    let mut pos = start;
    let _utf16_len = read_utf8_len(chunk, &mut pos)?;
    let byte_len = read_utf8_len(chunk, &mut pos)?;

    let Some(end) = pos.checked_add(byte_len) else {
        return Err(ArscError::InvalidStringPool {
            reason: "UTF-8 string end overflow",
        });
    };
    let Some(raw) = chunk.get(pos..end) else {
        return Err(ArscError::InvalidStringPool {
            reason: "UTF-8 string extends past string pool chunk",
        });
    };

    if let Ok(valid) = std::str::from_utf8(raw) {
        if valid.len() > remaining_budget {
            return Err(ArscError::LimitExceeded {
                kind: "decoded string pool bytes",
                count: MAX_DECODED_POOL_BYTES
                    .saturating_sub(remaining_budget)
                    .saturating_add(valid.len()),
                limit: MAX_DECODED_POOL_BYTES,
            });
        }
        return Ok(valid.to_owned());
    }

    // MUTF-8 6-byte CESU-8 pairs shrink to 4 bytes, so worst-case lower bound is `byte_len / 2`.
    if byte_len / 2 > remaining_budget {
        return Err(ArscError::LimitExceeded {
            kind: "decoded string pool bytes",
            count: MAX_DECODED_POOL_BYTES
                .saturating_sub(remaining_budget)
                .saturating_add(byte_len / 2),
            limit: MAX_DECODED_POOL_BYTES,
        });
    }

    Ok(decode_mutf8_lossy(raw))
}

fn decode_mutf8_lossy(raw: &[u8]) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut i = 0;

    while let Some(&b0) = raw.get(i) {
        if b0 < 0x80 {
            out.push(char::from(b0));
            i += 1;
            continue;
        }

        if b0 == 0xC0 && raw.get(i + 1) == Some(&0x80) {
            out.push('\0');
            i += 2;
            continue;
        }

        if (0xC2..=0xDF).contains(&b0) {
            if let Some(&b1) = raw.get(i + 1) {
                if (b1 & 0xC0) == 0x80 {
                    let cp = (u32::from(b0 & 0x1F) << 6) | u32::from(b1 & 0x3F);
                    if let Some(ch) = char::from_u32(cp) {
                        out.push(ch);
                        i += 2;
                        continue;
                    }
                }
            }
            out.push(char::REPLACEMENT_CHARACTER);
            i += 1;
            continue;
        }

        if (0xE0..=0xEF).contains(&b0) {
            if let Some((cp, consumed)) = decode_utf8_3byte(raw, i) {
                if (0xD800..=0xDBFF).contains(&cp) {
                    if let Some((lo, lo_consumed)) = decode_utf8_3byte(raw, i + consumed) {
                        if (0xDC00..=0xDFFF).contains(&lo) {
                            let scalar = 0x0001_0000 + ((cp - 0xD800) << 10) + (lo - 0xDC00);
                            if let Some(ch) = char::from_u32(scalar) {
                                out.push(ch);
                                i += consumed + lo_consumed;
                                continue;
                            }
                        }
                    }
                    out.push(char::REPLACEMENT_CHARACTER);
                    i += consumed;
                    continue;
                }
                if (0xDC00..=0xDFFF).contains(&cp) {
                    out.push(char::REPLACEMENT_CHARACTER);
                    i += consumed;
                    continue;
                }
                if cp >= 0x0800 {
                    if let Some(ch) = char::from_u32(cp) {
                        out.push(ch);
                        i += consumed;
                        continue;
                    }
                }
            }
            out.push(char::REPLACEMENT_CHARACTER);
            i += 1;
            continue;
        }

        if (0xF0..=0xF4).contains(&b0) {
            if let (Some(&b1), Some(&b2), Some(&b3)) =
                (raw.get(i + 1), raw.get(i + 2), raw.get(i + 3))
            {
                if (b1 & 0xC0) == 0x80 && (b2 & 0xC0) == 0x80 && (b3 & 0xC0) == 0x80 {
                    let cp = (u32::from(b0 & 0x07) << 18)
                        | (u32::from(b1 & 0x3F) << 12)
                        | (u32::from(b2 & 0x3F) << 6)
                        | u32::from(b3 & 0x3F);
                    if (0x0001_0000..=0x0010_FFFF).contains(&cp) {
                        if let Some(ch) = char::from_u32(cp) {
                            out.push(ch);
                            i += 4;
                            continue;
                        }
                    }
                }
            }
            out.push(char::REPLACEMENT_CHARACTER);
            i += 1;
            continue;
        }

        out.push(char::REPLACEMENT_CHARACTER);
        i += 1;
    }

    out
}

fn decode_utf8_3byte(raw: &[u8], i: usize) -> Option<(u32, usize)> {
    let b0 = *raw.get(i)?;
    if !(0xE0..=0xEF).contains(&b0) {
        return None;
    }
    let b1 = *raw.get(i + 1)?;
    let b2 = *raw.get(i + 2)?;
    if (b1 & 0xC0) != 0x80 || (b2 & 0xC0) != 0x80 {
        return None;
    }
    let cp = (u32::from(b0 & 0x0F) << 12) | (u32::from(b1 & 0x3F) << 6) | u32::from(b2 & 0x3F);
    Some((cp, 3))
}

// ---------------------------------------------------------------------------
// Search & byte-reading helpers
// ---------------------------------------------------------------------------

fn entry_matches_query(
    entry: &ResourceEntry,
    needle_lower: &str,
    is_ascii_needle: bool,
    needs_qualified: bool,
) -> bool {
    if contains_case_insensitive(&entry.name, needle_lower, is_ascii_needle) {
        return true;
    }
    if let Some(ref val) = entry.value {
        if contains_case_insensitive(val, needle_lower, is_ascii_needle) {
            return true;
        }
    }
    if contains_case_insensitive(&entry.type_name, needle_lower, is_ascii_needle) {
        return true;
    }
    if needs_qualified {
        // Match `@type/name` without allocating a temporary String per entry.
        let stripped = needle_lower.strip_prefix('@').unwrap_or(needle_lower);
        if let Some((t_part, n_part)) = stripped.split_once('/') {
            let type_ok = if needle_lower.starts_with('@') {
                entry.type_name.eq_ignore_ascii_case(t_part)
            } else {
                ends_with_case_insensitive(&entry.type_name, t_part)
            };
            if type_ok && starts_with_case_insensitive(&entry.name, n_part) {
                return true;
            }
        }
    }
    false
}

fn ends_with_case_insensitive(haystack: &str, suffix_lower: &str) -> bool {
    if suffix_lower.is_ascii() {
        let h = haystack.as_bytes();
        let s = suffix_lower.as_bytes();
        h.len() >= s.len()
            && h.get(h.len() - s.len()..).is_some_and(|tail| {
                tail.iter()
                    .zip(s.iter())
                    .all(|(&a, &b)| a.to_ascii_lowercase() == b)
            })
    } else {
        haystack.to_lowercase().ends_with(suffix_lower)
    }
}

fn starts_with_case_insensitive(haystack: &str, prefix_lower: &str) -> bool {
    if prefix_lower.is_ascii() {
        let h = haystack.as_bytes();
        let p = prefix_lower.as_bytes();
        h.len() >= p.len()
            && h.get(..p.len()).is_some_and(|head| {
                head.iter()
                    .zip(p.iter())
                    .all(|(&a, &b)| a.to_ascii_lowercase() == b)
            })
    } else {
        haystack.to_lowercase().starts_with(prefix_lower)
    }
}

fn contains_case_insensitive(haystack: &str, needle_lower: &str, is_ascii_needle: bool) -> bool {
    if is_ascii_needle {
        let h = haystack.as_bytes();
        let n = needle_lower.as_bytes();
        if n.is_empty() {
            return true;
        }
        if n.len() > h.len() {
            return false;
        }
        h.windows(n.len()).any(|w| {
            w.iter()
                .zip(n.iter())
                .all(|(&hb, &nb)| hb.to_ascii_lowercase() == nb)
        })
    } else {
        haystack.to_lowercase().contains(needle_lower)
    }
}

fn read_chunk_header(bytes: &[u8], offset: usize) -> Result<ChunkHeader, ArscError> {
    let available = bytes.len().saturating_sub(offset);
    if available < 8 {
        return Err(ArscError::Truncated {
            offset,
            needed: 8,
            available,
        });
    }
    let chunk_type = read_u16_le(bytes, offset).ok_or(ArscError::Truncated {
        offset,
        needed: 8,
        available,
    })?;
    let header_size = read_u16_le(bytes, offset + 2).ok_or(ArscError::Truncated {
        offset,
        needed: 8,
        available,
    })?;
    let chunk_size = read_u32_le(bytes, offset + 4).ok_or(ArscError::Truncated {
        offset,
        needed: 8,
        available,
    })?;
    Ok(ChunkHeader {
        chunk_type,
        header_size,
        chunk_size,
    })
}

fn read_u16_le(bytes: &[u8], offset: usize) -> Option<u16> {
    let end = offset.checked_add(2)?;
    let slice = bytes.get(offset..end)?;
    let arr: [u8; 2] = slice.try_into().ok()?;
    Some(u16::from_le_bytes(arr))
}

fn read_u32_le(bytes: &[u8], offset: usize) -> Option<u32> {
    let end = offset.checked_add(4)?;
    let slice = bytes.get(offset..end)?;
    let arr: [u8; 4] = slice.try_into().ok()?;
    Some(u32::from_le_bytes(arr))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn push_hdr(buf: &mut Vec<u8>, ty: u16, hdr: u16, size: u32) {
        buf.extend_from_slice(&ty.to_le_bytes());
        buf.extend_from_slice(&hdr.to_le_bytes());
        buf.extend_from_slice(&size.to_le_bytes());
    }

    fn utf16_pool(items: &[&str]) -> Vec<u8> {
        let mut offsets = Vec::with_capacity(items.len());
        let mut data = Vec::new();
        for s in items {
            offsets.push(data.len() as u32);
            let units: Vec<u16> = s.encode_utf16().collect();
            data.extend_from_slice(&(units.len() as u16).to_le_bytes());
            for u in units {
                data.extend_from_slice(&u.to_le_bytes());
            }
            data.extend_from_slice(&0u16.to_le_bytes());
        }
        while data.len() % 4 != 0 {
            data.push(0);
        }
        let hdr: u16 = 28;
        let strings_start = u32::from(hdr) + (items.len() as u32) * 4;
        let total = strings_start + data.len() as u32;
        let mut out = Vec::with_capacity(total as usize);
        push_hdr(&mut out, RES_STRING_POOL_TYPE, hdr, total);
        out.extend_from_slice(&(items.len() as u32).to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(&strings_start.to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        for off in offsets {
            out.extend_from_slice(&off.to_le_bytes());
        }
        out.extend_from_slice(&data);
        out
    }

    fn build_type_chunk(type_id: u8, entries: &[(u32, u32)]) -> Vec<u8> {
        let mut config_bytes = vec![0u8; 48];
        config_bytes[0..4].copy_from_slice(&48u32.to_le_bytes());
        let type_hdr = (20 + config_bytes.len()) as u16;
        let entries_start = u32::from(type_hdr) + (entries.len() as u32) * 4;
        let type_total = entries_start + (entries.len() as u32) * 16;
        let mut chunk = Vec::with_capacity(type_total as usize);
        push_hdr(&mut chunk, RES_TABLE_TYPE_TYPE, type_hdr, type_total);
        chunk.push(type_id);
        chunk.push(0);
        chunk.extend_from_slice(&0u16.to_le_bytes());
        chunk.extend_from_slice(&(entries.len() as u32).to_le_bytes());
        chunk.extend_from_slice(&entries_start.to_le_bytes());
        chunk.extend_from_slice(&config_bytes);
        for i in 0..entries.len() {
            chunk.extend_from_slice(&((i as u32) * 16).to_le_bytes());
        }
        for &(key_idx, global_str_idx) in entries {
            chunk.extend_from_slice(&8u16.to_le_bytes());
            chunk.extend_from_slice(&0u16.to_le_bytes());
            chunk.extend_from_slice(&key_idx.to_le_bytes());
            chunk.extend_from_slice(&8u16.to_le_bytes());
            chunk.push(0);
            chunk.push(TYPE_STRING);
            chunk.extend_from_slice(&global_str_idx.to_le_bytes());
        }
        chunk
    }

    fn build_pkg_chunk(
        pkg_id: u32,
        pkg_name: &str,
        types: &[&str],
        keys: &[&str],
        chunks: &[Vec<u8>],
    ) -> Vec<u8> {
        let type_pool = utf16_pool(types);
        let key_pool = utf16_pool(keys);
        let pkg_hdr: u16 = 288;
        let type_strings_off = u32::from(pkg_hdr);
        let key_strings_off = type_strings_off + type_pool.len() as u32;
        let chunks_len: u32 = chunks.iter().map(|c| c.len() as u32).sum();
        let pkg_total = key_strings_off + key_pool.len() as u32 + chunks_len;
        let mut pkg = Vec::with_capacity(pkg_total as usize);
        push_hdr(&mut pkg, RES_TABLE_PACKAGE_TYPE, pkg_hdr, pkg_total);
        pkg.extend_from_slice(&pkg_id.to_le_bytes());
        let mut name_units = [0u16; 128];
        for (dst, u) in name_units.iter_mut().zip(pkg_name.encode_utf16()) {
            *dst = u;
        }
        for u in name_units {
            pkg.extend_from_slice(&u.to_le_bytes());
        }
        pkg.extend_from_slice(&type_strings_off.to_le_bytes());
        pkg.extend_from_slice(&(types.len() as u32).to_le_bytes());
        pkg.extend_from_slice(&key_strings_off.to_le_bytes());
        pkg.extend_from_slice(&(keys.len() as u32).to_le_bytes());
        pkg.extend_from_slice(&0u32.to_le_bytes());
        pkg.extend_from_slice(&type_pool);
        pkg.extend_from_slice(&key_pool);
        for c in chunks {
            pkg.extend_from_slice(c);
        }
        pkg
    }

    fn build_table(global_strings: &[&str], pkgs: &[Vec<u8>]) -> Vec<u8> {
        let global_pool = utf16_pool(global_strings);
        let pkgs_len: usize = pkgs.iter().map(Vec::len).sum();
        let table_total = (12 + global_pool.len() + pkgs_len) as u32;
        let mut table = Vec::with_capacity(table_total as usize);
        push_hdr(&mut table, RES_TABLE_TYPE, 12, table_total);
        table.extend_from_slice(&(pkgs.len() as u32).to_le_bytes());
        table.extend_from_slice(&global_pool);
        for pkg in pkgs {
            table.extend_from_slice(pkg);
        }
        table
    }

    #[test]
    fn lookup_identifier_uses_lazy_cached_index_and_enforces_package_matching() {
        let pkg1 = build_pkg_chunk(
            0x7f,
            "com.example.app",
            &["string", "raw"],
            &["app_name", "payload", "colon:key"],
            &[
                build_type_chunk(1, &[(0, 0), (2, 0)]),
                build_type_chunk(2, &[(1, 1)]),
            ],
        );
        let pkg2 = build_pkg_chunk(
            0x80,
            "com.example.lib",
            &["string"],
            &["app_name"],
            &[build_type_chunk(1, &[(0, 2)])],
        );
        let raw = build_table(&["DemoApp", "res/raw/payload.bin", "LibApp"], &[pkg1, pkg2]);
        let table = parse_arsc(&raw).unwrap();
        let unqueried = parse_arsc(&raw).unwrap();

        // Lazy index must not be constructed until first `lookup_identifier` call.
        assert!(table.identifier_index.get().is_none());

        assert_eq!(
            table.lookup_identifier("app_name", "string", "com.example.app"),
            Some(0x7f01_0000)
        );
        let first_idx_ptr = std::ptr::from_ref(
            table
                .identifier_index
                .get()
                .expect("index initialized on first lookup"),
        );

        // Equality and cloning must be unaffected by lazy cache initialization.
        assert_eq!(table, unqueried);
        assert_eq!(table.clone(), table);

        // Exact package, empty `def_pkg`, type/name, pkg:type/name, pkg:name forms.
        assert_eq!(
            table.lookup_identifier("app_name", "string", "com.example.lib"),
            Some(0x8001_0000)
        );
        assert_eq!(
            table.lookup_identifier("app_name", "string", ""),
            Some(0x7f01_0000)
        );
        assert_eq!(
            table.lookup_identifier("raw/payload", "string", "com.example.app"),
            Some(0x7f02_0000)
        );
        assert_eq!(
            table.lookup_identifier("com.example.lib:string/app_name", "raw", "com.example.app"),
            Some(0x8001_0000)
        );
        assert_eq!(
            table.lookup_identifier("com.example.lib:app_name", "string", "com.example.app"),
            Some(0x8001_0000)
        );
        // Colon after `/` is part of the entry name rather than a package prefix.
        assert_eq!(
            table.lookup_identifier("string/colon:key", "", "com.example.app"),
            Some(0x7f01_0001)
        );

        // Explicit inline non-matching package prefix MUST return `None`.
        assert_eq!(
            table.lookup_identifier("other.pkg:string/app_name", "", ""),
            None
        );
        assert_eq!(
            table.lookup_identifier("other.pkg:string/app_name", "", "com.example.app"),
            None
        );
        assert_eq!(
            table.lookup_identifier("other.pkg:app_name", "string", "com.example.app"),
            None
        );

        // Multi-package table with non-matching `def_pkg` returns `None` (no cross-package guess).
        assert_eq!(
            table.lookup_identifier("app_name", "string", "com.repackaged.other"),
            None
        );

        // Malformed / empty forms return `None`.
        assert_eq!(
            table.lookup_identifier("", "string", "com.example.app"),
            None
        );
        assert_eq!(
            table.lookup_identifier("app_name", "", "com.example.app"),
            None
        );
        assert_eq!(table.lookup_identifier(":string/app_name", "", ""), None);
        assert_eq!(table.lookup_identifier(":app_name", "string", ""), None);
        assert_eq!(
            table.lookup_identifier("com.example.app:string/", "", ""),
            None
        );
        assert_eq!(
            table.lookup_identifier("com.example.app:/app_name", "", ""),
            None
        );
        assert_eq!(table.lookup_identifier("/app_name", "string", ""), None);
        assert_eq!(
            table.lookup_identifier("com.example.app:", "string", ""),
            None
        );

        // Repeated lookups must reuse the exact same cached index allocation.
        let second_idx_ptr =
            std::ptr::from_ref(table.identifier_index.get().expect("index remains cached"));
        assert!(std::ptr::eq(first_idx_ptr, second_idx_ptr));
    }

    #[test]
    fn lookup_identifier_single_package_repackaged_fallback_and_strict_inline_prefix() {
        let pkg = build_pkg_chunk(
            0x7f,
            "com.example.orig",
            &["string"],
            &["app_name"],
            &[build_type_chunk(1, &[(0, 0)])],
        );
        let raw = build_table(&["OrigApp"], &[pkg]);
        let table = parse_arsc(&raw).unwrap();

        // Single-package table: non-matching `def_pkg` falls back for repackaged APKs.
        assert_eq!(
            table.lookup_identifier("app_name", "string", "com.example.orig"),
            Some(0x7f01_0000)
        );
        assert_eq!(
            table.lookup_identifier("app_name", "string", "com.repackaged.other"),
            Some(0x7f01_0000)
        );
        assert_eq!(
            table.lookup_identifier("app_name", "string", ""),
            Some(0x7f01_0000)
        );

        // Even on a single-package table, an explicit inline `pkg:` prefix requires exact match.
        assert_eq!(
            table.lookup_identifier("other.pkg:string/app_name", "", ""),
            None
        );
        assert_eq!(
            table.lookup_identifier("other.pkg:app_name", "string", "com.example.orig"),
            None
        );
    }

    #[test]
    fn lookup_identifier_scales_across_many_entries_with_single_index_build() {
        const COUNT: usize = 1024;
        let key_names: Vec<String> = (0..COUNT).map(|i| format!("entry_{i:04}")).collect();
        let key_refs: Vec<&str> = key_names.iter().map(String::as_str).collect();
        let type_entries: Vec<(u32, u32)> = (0..COUNT).map(|i| (i as u32, 0)).collect();
        let pkg = build_pkg_chunk(
            0x7f,
            "com.example.large",
            &["string"],
            &key_refs,
            &[build_type_chunk(1, &type_entries)],
        );
        let raw = build_table(&["val"], &[pkg]);
        let table = parse_arsc(&raw).unwrap();

        assert!(table.identifier_index.get().is_none());
        let first = table.lookup_identifier("entry_0000", "string", "com.example.large");
        assert_eq!(first, Some(0x7f01_0000));
        let idx_ptr = std::ptr::from_ref(table.identifier_index.get().unwrap());

        for (i, name) in key_names.iter().enumerate() {
            assert_eq!(
                table.lookup_identifier(name, "string", "com.example.large"),
                Some(0x7f01_0000 | (i as u32))
            );
            assert_eq!(
                table.lookup_identifier(&format!("other.pkg:string/{name}"), "", ""),
                None
            );
        }
        assert!(std::ptr::eq(
            idx_ptr,
            std::ptr::from_ref(table.identifier_index.get().unwrap())
        ));
    }
}
