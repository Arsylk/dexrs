//! Extended Level-1 RE queries: lazy numeric/byte constant search, name/pattern-based
//! call search, and bounded bidirectional BFS shortest call-path search.
//!
//! All queries operate directly on a finished [`Program`] (plus [`Level1Index`] for memoized
//! callees and override closures) without lifting methods to IR or decompiling classes.

use std::collections::hash_map::Entry;
use std::collections::{HashMap, HashSet};
use std::fmt;
use std::sync::atomic::{AtomicBool, Ordering};

use dexrs_format::EncodedValue;
use dexrs_insn::{Opcode, Payload};
use dexrs_model::{
    Anomaly, ClassDef, ClassId, CodeUnit, FieldId, InvokeKind, MethodId, Program, Site, Symbols,
    TypeId,
};
use rayon::prelude::*;

use crate::index::{Level1Index, glob_match};

/// Maximum number of sites retained per distinct scalar constant value in [`ConstantIndex`].
///
/// Keeps memory bounded on very large APKs (where common literals such as `0`, `1`, or `-1`
/// appear hundreds of thousands of times) while preserving every occurrence of rare, magic,
/// and cryptographic constants. Values that exceed this limit are recorded so
/// [`ConstantSearchResult::truncated`] accurately reports incomplete coverage.
pub const MAX_SITES_PER_CONST: usize = 4_096;

/// Maximum number of scalar elements indexed from a single `fill-array-data` payload.
const MAX_ARRAY_ELEMENTS_INDEXED: usize = 4_096;

/// Maximum number of byte-pattern matches recorded from a single array payload.
const MAX_BYTE_MATCHES_PER_PAYLOAD: usize = 256;

/// Default maximum call-path depth for [`CallPathOptions`].
pub const DEFAULT_CALL_PATH_DEPTH: usize = 8;

/// Hard upper bound on call-path depth accepted by [`find_call_path`].
pub const MAX_CALL_PATH_DEPTH: usize = 16;

/// Default maximum visited method count for [`CallPathOptions`].
pub const DEFAULT_CALL_PATH_VISITED: usize = 20_000;

/// Hard upper bound on visited methods accepted by [`find_call_path`].
pub const MAX_CALL_PATH_VISITED: usize = 200_000;

/// Default maximum number of paths returned by [`CallPathOptions`].
pub const DEFAULT_CALL_PATH_MAX_PATHS: usize = 1;

/// Hard upper bound on paths returned by [`find_call_path`].
pub const MAX_CALL_PATH_MAX_PATHS: usize = 10;

// ---------------------------------------------------------------------------
// 1. Lazy ConstantIndex & search_constants
// ---------------------------------------------------------------------------

/// Query specification for [`ConstantIndex::search`].
#[derive(Clone, Debug, PartialEq)]
pub enum ConstantQuery {
    /// Exact integer match.
    ///
    /// For 32-bit unsigned hex literals in `0x8000_0000..=0xFFFF_FFFF` (for example
    /// `0xCAFEBABE_u32 as i64`), matches both the exact 64-bit value and its sign-extended
    /// 32-bit representation (`0xCAFEBABE_u32 as i32 as i64`) used by Dalvik `const`
    /// instructions, 32-bit static fields, `sparse-switch` keys, and `int[]` payloads.
    Int {
        /// Target integer value.
        value: i64,
    },
    /// Inclusive integer range match (`min <= value <= max`).
    IntRange {
        /// Inclusive lower bound.
        min: i64,
        /// Inclusive upper bound.
        max: i64,
    },
    /// 32-bit IEEE-754 float match.
    ///
    /// When `epsilon == 0.0`, matches exact IEEE-754 bit patterns (`f32::to_bits`).
    /// When `epsilon > 0.0`, matches finite float candidates within `|candidate - value| <= epsilon`.
    Float32 {
        /// Target 32-bit float value.
        value: f32,
        /// Non-negative tolerance (`0.0` for exact bit match).
        epsilon: f32,
    },
    /// 64-bit IEEE-754 double match.
    ///
    /// When `epsilon == 0.0`, matches exact IEEE-754 bit patterns (`f64::to_bits`).
    /// When `epsilon > 0.0`, matches finite double candidates within `|candidate - value| <= epsilon`.
    Float64 {
        /// Target 64-bit float value.
        value: f64,
        /// Non-negative tolerance (`0.0` for exact bit match).
        epsilon: f64,
    },
    /// Exact byte-subsequence search across `fill-array-data` payloads and static byte arrays.
    Bytes(Vec<u8>),
}

/// Specific program location where a constant matched [`ConstantIndex::search`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ConstantMatchKind {
    /// Static field initializer (`static_values` encoded array).
    StaticField {
        /// Initialized static field identifier.
        field: FieldId,
        /// Full DEX field descriptor (`Lcom/a/B;->FIELD:I`).
        field_descriptor: Box<str>,
    },
    /// Bytecode `const*` / `const-wide*` immediate load instruction.
    InsnConst {
        /// Enclosing method identifier.
        method: MethodId,
        /// Full DEX method descriptor (`Lcom/a/B;->m()V`).
        method_descriptor: Box<str>,
        /// Instruction code-unit offset inside `method`.
        at: CodeUnit,
    },
    /// Bytecode integer ALU literal instruction (`add-int/lit8`, `xor-int/lit16`, etc.).
    AluLiteral {
        /// Enclosing method identifier.
        method: MethodId,
        /// Full DEX method descriptor (`Lcom/a/B;->m()V`).
        method_descriptor: Box<str>,
        /// Instruction code-unit offset inside `method`.
        at: CodeUnit,
    },
    /// Case key inside a `sparse-switch` payload.
    SwitchKey {
        /// Enclosing method identifier.
        method: MethodId,
        /// Full DEX method descriptor (`Lcom/a/B;->m()V`).
        method_descriptor: Box<str>,
        /// Code-unit offset of the `sparse-switch` instruction.
        at: CodeUnit,
    },
    /// Element or byte subsequence inside a `fill-array-data` payload or static byte array.
    ArrayData {
        /// Enclosing method for `fill-array-data`, or `None` for a static field array initializer.
        method: Option<MethodId>,
        /// Full DEX descriptor of the enclosing method or static field.
        member_descriptor: Box<str>,
        /// Code-unit offset of the `fill-array-data` instruction, or `None` for a static field.
        at: Option<CodeUnit>,
        /// Byte offset of the matched element or needle inside the array payload.
        byte_offset: usize,
    },
}

/// One constant match returned by [`ConstantIndex::search`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConstantMatch {
    /// Declaring class identifier.
    pub class_id: ClassId,
    /// DEX descriptor of the declaring class (`Lcom/example/Foo;`).
    pub class_descriptor: Box<str>,
    /// Location kind and member details.
    pub kind: ConstantMatchKind,
    /// Human-readable representation of the matched value (e.g. `0x67452301 (1732584193)`
    /// or `bytes[4] @ +0`).
    pub value_display: Box<str>,
}

/// Paginated result returned by [`ConstantIndex::search`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConstantSearchResult {
    /// Matched constants in this page.
    pub items: Vec<ConstantMatch>,
    /// Total matched constants across all pages (up to any per-value index cap).
    pub total: usize,
    /// Opaque pagination cursor for the next page, or `None` if this is the last page.
    pub next_cursor: Option<String>,
    /// `true` when at least one matched constant exceeded [`MAX_SITES_PER_CONST`] during
    /// indexing (or a byte payload exceeded the per-payload match cap).
    pub truncated: bool,
}

/// Compact internal discriminant for scalar constant sites.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
#[repr(u8)]
enum SiteKind {
    StaticFieldInt = 0,
    StaticFieldFloat32 = 1,
    StaticFieldFloat64 = 2,
    InsnConst32 = 3,
    InsnConst64 = 4,
    AluLiteral = 5,
    SwitchKey = 6,
    ArrayElem32 = 7,
    ArrayElem64 = 8,
}

impl SiteKind {
    #[inline]
    const fn matches_int(self) -> bool {
        matches!(
            self,
            Self::StaticFieldInt
                | Self::InsnConst32
                | Self::InsnConst64
                | Self::AluLiteral
                | Self::SwitchKey
                | Self::ArrayElem32
                | Self::ArrayElem64
        )
    }

    #[inline]
    const fn matches_float32(self) -> bool {
        matches!(
            self,
            Self::StaticFieldFloat32 | Self::InsnConst32 | Self::ArrayElem32
        )
    }

    #[inline]
    const fn matches_float64(self) -> bool {
        matches!(
            self,
            Self::StaticFieldFloat64 | Self::InsnConst64 | Self::ArrayElem64
        )
    }
}

/// Compact 16-byte record for a single scalar constant occurrence.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct ConstantSite {
    class_id: ClassId,
    member_id: u32,
    at: CodeUnit,
    byte_offset: u16,
    kind: SiteKind,
}

/// Stored raw byte payload for `fill-array-data` and static byte-array initializers.
#[derive(Clone, Debug, PartialEq, Eq)]
struct ArrayPayloadEntry {
    class_id: ClassId,
    method: Option<MethodId>,
    field: Option<FieldId>,
    at: Option<CodeUnit>,
    data: Box<[u8]>,
}

/// Lazy, compact, parallel-built index of numeric constants and array byte payloads across
/// all winning classes of a [`Program`].
///
/// Built once on first use via [`ConstantIndex::build`] (scanning raw bytecode with
/// `dexrs_insn::real_insns` and DEX `static_values`, without IR lifting). Scalar entries are
/// stored in a sorted `Vec<(i64, ConstantSite)>` queried in `O(log N + K)` via
/// `partition_point`.
pub struct ConstantIndex {
    entries: Vec<(i64, ConstantSite)>,
    capped_values: HashSet<i64>,
    array_payloads: Vec<ArrayPayloadEntry>,
}

impl fmt::Debug for ConstantIndex {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ConstantIndex")
            .field("entries", &self.entries.len())
            .field("capped_values", &self.capped_values.len())
            .field("array_payloads", &self.array_payloads.len())
            .finish()
    }
}

/// Per-class extraction batch returned by Rayon workers during [`ConstantIndex::build`].
struct ClassConstExtract {
    scalars: Vec<(i64, ConstantSite)>,
    arrays: Vec<ArrayPayloadEntry>,
}

impl ConstantIndex {
    /// Builds the constant index in parallel across every winning class in `program`.
    #[must_use]
    pub fn build(program: &Program<'_>) -> Self {
        let all_classes: Vec<&ClassDef> = program.classes().collect();
        let extracted: Vec<ClassConstExtract> = all_classes
            .par_iter()
            .map(|def| extract_class_constants(program, def))
            .collect();

        let total_scalars: usize = extracted.iter().map(|e| e.scalars.len()).sum();
        let total_arrays: usize = extracted.iter().map(|e| e.arrays.len()).sum();

        let mut entries = Vec::with_capacity(total_scalars);
        let mut array_payloads = Vec::with_capacity(total_arrays);
        for batch in extracted {
            entries.extend(batch.scalars);
            array_payloads.extend(batch.arrays);
        }

        entries.par_sort_unstable();

        // Compact in place: deduplicate identical sites and cap each distinct value at
        // `MAX_SITES_PER_CONST` so noisy literals (-1..=16) cannot blow memory.
        let mut capped_values: HashSet<i64> = HashSet::new();
        let mut write = 0usize;
        let mut read = 0usize;
        while read < entries.len() {
            let Some(&(val, _)) = entries.get(read) else {
                break;
            };
            let run_start = read;
            let mut kept_for_val = 0usize;
            let mut prev_site: Option<ConstantSite> = None;
            let mut overflowed = false;

            while let Some(&(cur_val, cur_site)) = entries.get(read) {
                if cur_val != val {
                    break;
                }
                read += 1;
                if prev_site == Some(cur_site) {
                    continue;
                }
                prev_site = Some(cur_site);
                if kept_for_val < MAX_SITES_PER_CONST {
                    if write != read - 1 {
                        if let Some(dst) = entries.get_mut(write) {
                            *dst = (cur_val, cur_site);
                        }
                    }
                    write += 1;
                    kept_for_val += 1;
                } else {
                    overflowed = true;
                }
            }
            let _ = run_start;
            if overflowed {
                capped_values.insert(val);
            }
        }
        entries.truncate(write);
        entries.shrink_to_fit();

        array_payloads.sort_unstable_by_key(|a| (a.class_id, a.method, a.field, a.at));
        array_payloads.shrink_to_fit();

        Self {
            entries,
            capped_values,
            array_payloads,
        }
    }

    /// Number of indexed scalar constant entries.
    #[must_use]
    pub fn entry_count(&self) -> usize {
        self.entries.len()
    }

    /// Number of indexed raw byte-array payloads (`fill-array-data` and static byte arrays).
    #[must_use]
    pub fn array_payload_count(&self) -> usize {
        self.array_payloads.len()
    }

    /// Returns `true` if no scalar constants or array payloads were indexed.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty() && self.array_payloads.is_empty()
    }

    /// Searches indexed constants and array payloads matching `query`, optionally restricted
    /// to classes accepted by `allowed_classes`, with cursor-based pagination.
    #[must_use]
    pub fn search(
        &self,
        program: &Program<'_>,
        query: &ConstantQuery,
        allowed_classes: Option<&dyn Fn(ClassId) -> bool>,
        limit: usize,
        cursor: Option<&str>,
    ) -> ConstantSearchResult {
        match query {
            ConstantQuery::Int { value } => {
                self.search_int(program, *value, allowed_classes, limit, cursor)
            }
            ConstantQuery::IntRange { min, max } => {
                self.search_int_range(program, *min, *max, allowed_classes, limit, cursor)
            }
            ConstantQuery::Float32 { value, epsilon } => {
                self.search_float32(program, *value, *epsilon, allowed_classes, limit, cursor)
            }
            ConstantQuery::Float64 { value, epsilon } => {
                self.search_float64(program, *value, *epsilon, allowed_classes, limit, cursor)
            }
            ConstantQuery::Bytes(needle) => {
                self.search_bytes(program, needle, allowed_classes, limit, cursor)
            }
        }
    }

    fn search_int(
        &self,
        program: &Program<'_>,
        value: i64,
        allowed_classes: Option<&dyn Fn(ClassId) -> bool>,
        limit: usize,
        cursor: Option<&str>,
    ) -> ConstantSearchResult {
        // Unsigned 32-bit hex literals (e.g. `0xCAFEBABE_u32 as i64`) also match their
        // sign-extended 32-bit form (`0xCAFEBABE_u32 as i32 as i64`).
        let signed_alt = (0x8000_0000_i64..=0xFFFF_FFFF_i64)
            .contains(&value)
            .then_some(i64::from(value as u32 as i32));

        let mut truncated = self.capped_values.contains(&value);
        let mut raw: Vec<(i64, ConstantSite)> = Vec::new();

        if let Some(alt) = signed_alt {
            if self.capped_values.contains(&alt) {
                truncated = true;
            }
            self.collect_exact_scalar(alt, SiteKind::matches_int, allowed_classes, &mut raw);
        }
        self.collect_exact_scalar(value, SiteKind::matches_int, allowed_classes, &mut raw);

        raw.sort_unstable_by_key(|&(_, site)| site);
        self.materialize_scalar_page(program, &raw, ScalarFormat::Int, truncated, limit, cursor)
    }

    fn search_int_range(
        &self,
        program: &Program<'_>,
        min: i64,
        max: i64,
        allowed_classes: Option<&dyn Fn(ClassId) -> bool>,
        limit: usize,
        cursor: Option<&str>,
    ) -> ConstantSearchResult {
        if min > max {
            return ConstantSearchResult {
                items: Vec::new(),
                total: 0,
                next_cursor: None,
                truncated: false,
            };
        }
        let mut truncated = self.capped_values.iter().any(|&v| v >= min && v <= max);
        let mut raw: Vec<(i64, ConstantSite)> = Vec::new();
        self.collect_range_scalar(min, max, SiteKind::matches_int, allowed_classes, &mut raw);

        // Also match sign-extended 32-bit storage when `[min, max]` overlaps unsigned 32-bit
        // values `0x8000_0000..=0xFFFF_FFFF` (for example `0xCAFE0000..=0xCAFFFFFF`).
        let u32_hi_start = 0x8000_0000_i64;
        let u32_hi_end = 0xFFFF_FFFF_i64;
        let ov_min = min.max(u32_hi_start);
        let ov_max = max.min(u32_hi_end);
        if ov_min <= ov_max {
            let signed_min = i64::from(ov_min as u32 as i32);
            let signed_max = i64::from(ov_max as u32 as i32);
            if self
                .capped_values
                .iter()
                .any(|&v| v >= signed_min && v <= signed_max)
            {
                truncated = true;
            }
            let prev_len = raw.len();
            self.collect_range_scalar(
                signed_min,
                signed_max,
                SiteKind::matches_int,
                allowed_classes,
                &mut raw,
            );
            if prev_len > 0 && raw.len() > prev_len {
                raw.sort_unstable();
                raw.dedup();
            }
        }

        self.materialize_scalar_page(program, &raw, ScalarFormat::Int, truncated, limit, cursor)
    }

    fn search_float32(
        &self,
        program: &Program<'_>,
        value: f32,
        epsilon: f32,
        allowed_classes: Option<&dyn Fn(ClassId) -> bool>,
        limit: usize,
        cursor: Option<&str>,
    ) -> ConstantSearchResult {
        if !epsilon.is_finite() || epsilon < 0.0 || value.is_nan() {
            return ConstantSearchResult {
                items: Vec::new(),
                total: 0,
                next_cursor: None,
                truncated: false,
            };
        }

        if epsilon == 0.0 || value.is_infinite() {
            let key = i64::from(value.to_bits() as i32);
            let truncated = self.capped_values.contains(&key);
            let mut raw = Vec::new();
            self.collect_exact_scalar(key, SiteKind::matches_float32, allowed_classes, &mut raw);
            return self.materialize_scalar_page(
                program,
                &raw,
                ScalarFormat::Float32,
                truncated,
                limit,
                cursor,
            );
        }

        let lo = value - epsilon;
        let hi = value + epsilon;
        let mut ranges: Vec<(i64, i64)> = Vec::with_capacity(2);
        push_f32_bit_ranges(lo, hi, &mut ranges);

        let mut truncated = false;
        let mut raw = Vec::new();
        for (r_min, r_max) in ranges {
            if self.capped_values.iter().any(|&v| v >= r_min && v <= r_max) {
                truncated = true;
            }
            let start = self.entries.partition_point(|&(v, _)| v < r_min);
            if let Some(slice) = self.entries.get(start..) {
                for &(val, site) in slice {
                    if val > r_max {
                        break;
                    }
                    if !site.kind.matches_float32() {
                        continue;
                    }
                    if allowed_classes.is_some_and(|pred| !pred(site.class_id)) {
                        continue;
                    }
                    let cand = f32::from_bits(val as i32 as u32);
                    if cand.is_finite() && (cand - value).abs() <= epsilon {
                        raw.push((val, site));
                    }
                }
            }
        }

        raw.sort_unstable_by_key(|&(_, site)| site);
        self.materialize_scalar_page(
            program,
            &raw,
            ScalarFormat::Float32,
            truncated,
            limit,
            cursor,
        )
    }

    fn search_float64(
        &self,
        program: &Program<'_>,
        value: f64,
        epsilon: f64,
        allowed_classes: Option<&dyn Fn(ClassId) -> bool>,
        limit: usize,
        cursor: Option<&str>,
    ) -> ConstantSearchResult {
        if !epsilon.is_finite() || epsilon < 0.0 || value.is_nan() {
            return ConstantSearchResult {
                items: Vec::new(),
                total: 0,
                next_cursor: None,
                truncated: false,
            };
        }

        if epsilon == 0.0 || value.is_infinite() {
            let key = value.to_bits() as i64;
            let truncated = self.capped_values.contains(&key);
            let mut raw = Vec::new();
            self.collect_exact_scalar(key, SiteKind::matches_float64, allowed_classes, &mut raw);
            return self.materialize_scalar_page(
                program,
                &raw,
                ScalarFormat::Float64,
                truncated,
                limit,
                cursor,
            );
        }

        let lo = value - epsilon;
        let hi = value + epsilon;
        let mut ranges: Vec<(i64, i64)> = Vec::with_capacity(2);
        push_f64_bit_ranges(lo, hi, &mut ranges);

        let mut truncated = false;
        let mut raw = Vec::new();
        for (r_min, r_max) in ranges {
            if self.capped_values.iter().any(|&v| v >= r_min && v <= r_max) {
                truncated = true;
            }
            let start = self.entries.partition_point(|&(v, _)| v < r_min);
            if let Some(slice) = self.entries.get(start..) {
                for &(val, site) in slice {
                    if val > r_max {
                        break;
                    }
                    if !site.kind.matches_float64() {
                        continue;
                    }
                    if allowed_classes.is_some_and(|pred| !pred(site.class_id)) {
                        continue;
                    }
                    let cand = f64::from_bits(val as u64);
                    if cand.is_finite() && (cand - value).abs() <= epsilon {
                        raw.push((val, site));
                    }
                }
            }
        }

        raw.sort_unstable_by_key(|&(_, site)| site);
        self.materialize_scalar_page(
            program,
            &raw,
            ScalarFormat::Float64,
            truncated,
            limit,
            cursor,
        )
    }

    fn search_bytes(
        &self,
        program: &Program<'_>,
        needle: &[u8],
        allowed_classes: Option<&dyn Fn(ClassId) -> bool>,
        limit: usize,
        cursor: Option<&str>,
    ) -> ConstantSearchResult {
        if needle.is_empty() {
            return ConstantSearchResult {
                items: Vec::new(),
                total: 0,
                next_cursor: None,
                truncated: false,
            };
        }
        let Some(&first) = needle.first() else {
            return ConstantSearchResult {
                items: Vec::new(),
                total: 0,
                next_cursor: None,
                truncated: false,
            };
        };

        let mut raw: Vec<(usize, usize)> = Vec::new();
        let mut truncated = false;

        for (payload_idx, entry) in self.array_payloads.iter().enumerate() {
            if entry.data.len() < needle.len() {
                continue;
            }
            if allowed_classes.is_some_and(|pred| !pred(entry.class_id)) {
                continue;
            }
            let mut pos = 0usize;
            let mut count_in_payload = 0usize;
            let last_start = entry.data.len() - needle.len();
            while pos <= last_start {
                let Some(hay) = entry.data.get(pos..=last_start) else {
                    break;
                };
                let Some(rel) = hay.iter().position(|&b| b == first) else {
                    break;
                };
                let cand = pos + rel;
                if entry
                    .data
                    .get(cand..cand + needle.len())
                    .is_some_and(|slice| slice == needle)
                {
                    if count_in_payload >= MAX_BYTE_MATCHES_PER_PAYLOAD {
                        truncated = true;
                        break;
                    }
                    raw.push((payload_idx, cand));
                    count_in_payload += 1;
                    pos = cand + needle.len();
                } else {
                    pos = cand + 1;
                }
            }
        }

        let total = raw.len();
        let (offset, end) = page_bounds(total, limit, cursor);
        let symbols = program.symbols();
        let mut items = Vec::with_capacity(end.saturating_sub(offset));

        if let Some(page) = raw.get(offset..end) {
            for &(payload_idx, byte_offset) in page {
                let Some(entry) = self.array_payloads.get(payload_idx) else {
                    continue;
                };
                let class_descriptor = class_descriptor_of(program, entry.class_id);
                let member_descriptor: Box<str> = if let Some(mid) = entry.method {
                    symbols.method_descriptor(mid).into()
                } else if let Some(fid) = entry.field {
                    symbols.field_descriptor(fid).into()
                } else {
                    class_descriptor.clone()
                };
                items.push(ConstantMatch {
                    class_id: entry.class_id,
                    class_descriptor,
                    kind: ConstantMatchKind::ArrayData {
                        method: entry.method,
                        member_descriptor,
                        at: entry.at,
                        byte_offset,
                    },
                    value_display: format!("bytes[{}] @ +{byte_offset}", needle.len())
                        .into_boxed_str(),
                });
            }
        }

        let next_cursor = (end < total).then(|| end.to_string());
        ConstantSearchResult {
            items,
            total,
            next_cursor,
            truncated,
        }
    }

    fn collect_exact_scalar(
        &self,
        target: i64,
        kind_ok: fn(SiteKind) -> bool,
        allowed_classes: Option<&dyn Fn(ClassId) -> bool>,
        out: &mut Vec<(i64, ConstantSite)>,
    ) {
        let start = self.entries.partition_point(|&(v, _)| v < target);
        if let Some(slice) = self.entries.get(start..) {
            for &(val, site) in slice {
                if val != target {
                    break;
                }
                if !kind_ok(site.kind) {
                    continue;
                }
                if allowed_classes.is_some_and(|pred| !pred(site.class_id)) {
                    continue;
                }
                out.push((val, site));
            }
        }
    }

    fn collect_range_scalar(
        &self,
        min: i64,
        max: i64,
        kind_ok: fn(SiteKind) -> bool,
        allowed_classes: Option<&dyn Fn(ClassId) -> bool>,
        out: &mut Vec<(i64, ConstantSite)>,
    ) {
        let start = self.entries.partition_point(|&(v, _)| v < min);
        if let Some(slice) = self.entries.get(start..) {
            for &(val, site) in slice {
                if val > max {
                    break;
                }
                if !kind_ok(site.kind) {
                    continue;
                }
                if allowed_classes.is_some_and(|pred| !pred(site.class_id)) {
                    continue;
                }
                out.push((val, site));
            }
        }
    }

    #[allow(clippy::unused_self)]
    fn materialize_scalar_page(
        &self,
        program: &Program<'_>,
        raw: &[(i64, ConstantSite)],
        fmt: ScalarFormat,
        truncated: bool,
        limit: usize,
        cursor: Option<&str>,
    ) -> ConstantSearchResult {
        let total = raw.len();
        let (offset, end) = page_bounds(total, limit, cursor);
        let symbols = program.symbols();
        let mut items = Vec::with_capacity(end.saturating_sub(offset));

        if let Some(page) = raw.get(offset..end) {
            for &(val, site) in page {
                let class_descriptor = class_descriptor_of(program, site.class_id);
                let kind = match site.kind {
                    SiteKind::StaticFieldInt
                    | SiteKind::StaticFieldFloat32
                    | SiteKind::StaticFieldFloat64 => {
                        let field = FieldId(site.member_id);
                        ConstantMatchKind::StaticField {
                            field,
                            field_descriptor: symbols.field_descriptor(field).into(),
                        }
                    }
                    SiteKind::InsnConst32 | SiteKind::InsnConst64 => {
                        let method = MethodId(site.member_id);
                        ConstantMatchKind::InsnConst {
                            method,
                            method_descriptor: symbols.method_descriptor(method).into(),
                            at: site.at,
                        }
                    }
                    SiteKind::AluLiteral => {
                        let method = MethodId(site.member_id);
                        ConstantMatchKind::AluLiteral {
                            method,
                            method_descriptor: symbols.method_descriptor(method).into(),
                            at: site.at,
                        }
                    }
                    SiteKind::SwitchKey => {
                        let method = MethodId(site.member_id);
                        ConstantMatchKind::SwitchKey {
                            method,
                            method_descriptor: symbols.method_descriptor(method).into(),
                            at: site.at,
                        }
                    }
                    SiteKind::ArrayElem32 | SiteKind::ArrayElem64 => {
                        let method = MethodId(site.member_id);
                        ConstantMatchKind::ArrayData {
                            method: Some(method),
                            member_descriptor: symbols.method_descriptor(method).into(),
                            at: Some(site.at),
                            byte_offset: usize::from(site.byte_offset),
                        }
                    }
                };
                items.push(ConstantMatch {
                    class_id: site.class_id,
                    class_descriptor,
                    kind,
                    value_display: format_scalar_value(val, fmt).into_boxed_str(),
                });
            }
        }

        let next_cursor = (end < total).then(|| end.to_string());
        ConstantSearchResult {
            items,
            total,
            next_cursor,
            truncated,
        }
    }
}

#[derive(Clone, Copy)]
enum ScalarFormat {
    Int,
    Float32,
    Float64,
}

fn format_scalar_value(val: i64, fmt: ScalarFormat) -> String {
    match fmt {
        ScalarFormat::Int => {
            if val >= 0 {
                format!("{val:#x} ({val})")
            } else if let Ok(v32) = i32::try_from(val) {
                format!("{:#x} ({val})", v32 as u32)
            } else {
                format!("{:#x} ({val})", val as u64)
            }
        }
        ScalarFormat::Float32 => {
            let f = f32::from_bits(val as i32 as u32);
            format!("{f}f ({:#010x})", f.to_bits())
        }
        ScalarFormat::Float64 => {
            let f = f64::from_bits(val as u64);
            format!("{f} ({:#018x})", f.to_bits())
        }
    }
}

/// Computes the 1 or 2 contiguous `i64` ranges covering all finite `f32` values in `[lo, hi]`.
fn push_f32_bit_ranges(lo: f32, hi: f32, out: &mut Vec<(i64, i64)>) {
    let neg_zero_key = i64::from((-0.0_f32).to_bits() as i32);
    let pos_zero_key = i64::from(0.0_f32.to_bits() as i32);
    if lo < 0.0 {
        let neg_lo = lo.max(-f32::MAX);
        let neg_hi = if hi < 0.0 { hi.max(-f32::MAX) } else { -0.0 };
        let k_start = i64::from(neg_hi.to_bits() as i32);
        let k_end = i64::from(neg_lo.to_bits() as i32);
        out.push((k_start.min(k_end), k_start.max(k_end)));
    } else if lo == 0.0 {
        out.push((neg_zero_key, neg_zero_key));
    }
    if hi >= 0.0 {
        let pos_lo = lo.max(0.0);
        let pos_hi = hi.min(f32::MAX);
        let k_start = i64::from(pos_lo.to_bits() as i32).max(pos_zero_key);
        let k_end = i64::from(pos_hi.to_bits() as i32);
        out.push((k_start.min(k_end), k_start.max(k_end)));
    }
}

/// Computes the 1 or 2 contiguous `i64` ranges covering all finite `f64` values in `[lo, hi]`.
fn push_f64_bit_ranges(lo: f64, hi: f64, out: &mut Vec<(i64, i64)>) {
    let neg_zero_key = (-0.0_f64).to_bits() as i64;
    let pos_zero_key = 0.0_f64.to_bits() as i64;
    if lo < 0.0 {
        let neg_lo = lo.max(-f64::MAX);
        let neg_hi = if hi < 0.0 { hi.max(-f64::MAX) } else { -0.0 };
        let k_start = neg_hi.to_bits() as i64;
        let k_end = neg_lo.to_bits() as i64;
        out.push((k_start.min(k_end), k_start.max(k_end)));
    } else if lo == 0.0 {
        out.push((neg_zero_key, neg_zero_key));
    }
    if hi >= 0.0 {
        let pos_lo = lo.max(0.0);
        let pos_hi = hi.min(f64::MAX);
        let k_start = (pos_lo.to_bits() as i64).max(pos_zero_key);
        let k_end = pos_hi.to_bits() as i64;
        out.push((k_start.min(k_end), k_start.max(k_end)));
    }
}

fn extract_class_constants(program: &Program<'_>, def: &ClassDef) -> ClassConstExtract {
    let mut scalars = Vec::new();
    let mut arrays = Vec::new();

    let Some(dex) = program.get_dex(def.dex) else {
        return ClassConstExtract { scalars, arrays };
    };

    // 1. Static field initializers (`static_values`).
    if let Ok(item) = dex.class_def(def.def_idx) {
        if let Ok(Some(values)) = dex.static_values(&item) {
            let static_fields = def.fields.iter().filter(|f| f.is_static);
            for (fdef, raw_val) in static_fields.zip(values.iter()) {
                let Ok(val) = raw_val else {
                    break;
                };
                match val {
                    EncodedValue::Byte(v) => scalars.push((
                        i64::from(v),
                        ConstantSite {
                            class_id: def.id,
                            member_id: fdef.id.0,
                            at: CodeUnit(0),
                            byte_offset: 0,
                            kind: SiteKind::StaticFieldInt,
                        },
                    )),
                    EncodedValue::Short(v) => scalars.push((
                        i64::from(v),
                        ConstantSite {
                            class_id: def.id,
                            member_id: fdef.id.0,
                            at: CodeUnit(0),
                            byte_offset: 0,
                            kind: SiteKind::StaticFieldInt,
                        },
                    )),
                    EncodedValue::Char(v) => scalars.push((
                        i64::from(v),
                        ConstantSite {
                            class_id: def.id,
                            member_id: fdef.id.0,
                            at: CodeUnit(0),
                            byte_offset: 0,
                            kind: SiteKind::StaticFieldInt,
                        },
                    )),
                    EncodedValue::Int(v) => scalars.push((
                        i64::from(v),
                        ConstantSite {
                            class_id: def.id,
                            member_id: fdef.id.0,
                            at: CodeUnit(0),
                            byte_offset: 0,
                            kind: SiteKind::StaticFieldInt,
                        },
                    )),
                    EncodedValue::Long(v) => scalars.push((
                        v,
                        ConstantSite {
                            class_id: def.id,
                            member_id: fdef.id.0,
                            at: CodeUnit(0),
                            byte_offset: 0,
                            kind: SiteKind::StaticFieldInt,
                        },
                    )),
                    EncodedValue::Float(v) => scalars.push((
                        i64::from(v.to_bits() as i32),
                        ConstantSite {
                            class_id: def.id,
                            member_id: fdef.id.0,
                            at: CodeUnit(0),
                            byte_offset: 0,
                            kind: SiteKind::StaticFieldFloat32,
                        },
                    )),
                    EncodedValue::Double(v) => scalars.push((
                        v.to_bits() as i64,
                        ConstantSite {
                            class_id: def.id,
                            member_id: fdef.id.0,
                            at: CodeUnit(0),
                            byte_offset: 0,
                            kind: SiteKind::StaticFieldFloat64,
                        },
                    )),
                    EncodedValue::Array(arr) => {
                        let mut bytes = Vec::new();
                        let mut all_bytes = true;
                        for elem in &arr {
                            if let Ok(EncodedValue::Byte(b)) = elem {
                                bytes.push(b as u8);
                            } else {
                                all_bytes = false;
                                break;
                            }
                        }
                        if all_bytes && !bytes.is_empty() {
                            arrays.push(ArrayPayloadEntry {
                                class_id: def.id,
                                method: None,
                                field: Some(fdef.id),
                                at: None,
                                data: bytes.into_boxed_slice(),
                            });
                        }
                    }
                    _ => {}
                }
            }
        }
    }

    // 2. Method bytecode immediate constants, ALU literals, sparse-switch keys, and
    //    fill-array-data payloads via zero-allocation `dexrs_insn::real_insns`.
    for m in &def.methods {
        let Some(code_off) = m.code else {
            continue;
        };
        let Ok(code) = dex.code(code_off) else {
            continue;
        };
        let bytes = code.insns;
        // Guard against payload-aliasing amplification bombs where many `sparse-switch` or
        // `fill-array-data` instructions point to the same payload offset inside one method.
        let mut seen_switch_payloads: HashSet<CodeUnit> = HashSet::new();
        let mut seen_array_payloads: HashSet<CodeUnit> = HashSet::new();
        for item in dexrs_insn::real_insns(bytes) {
            let Ok(insn) = item else {
                break;
            };
            match insn.opcode() {
                Opcode::Const4 | Opcode::Const16 | Opcode::Const | Opcode::ConstHigh16 => {
                    scalars.push((
                        insn.literal(),
                        ConstantSite {
                            class_id: def.id,
                            member_id: m.id.0,
                            at: insn.at(),
                            byte_offset: 0,
                            kind: SiteKind::InsnConst32,
                        },
                    ));
                }
                Opcode::ConstWide16
                | Opcode::ConstWide32
                | Opcode::ConstWide
                | Opcode::ConstWideHigh16 => {
                    scalars.push((
                        insn.literal(),
                        ConstantSite {
                            class_id: def.id,
                            member_id: m.id.0,
                            at: insn.at(),
                            byte_offset: 0,
                            kind: SiteKind::InsnConst64,
                        },
                    ));
                }
                Opcode::AddIntLit8
                | Opcode::AddIntLit16
                | Opcode::RsubInt
                | Opcode::RsubIntLit8
                | Opcode::MulIntLit8
                | Opcode::MulIntLit16
                | Opcode::DivIntLit8
                | Opcode::DivIntLit16
                | Opcode::RemIntLit8
                | Opcode::RemIntLit16
                | Opcode::AndIntLit8
                | Opcode::AndIntLit16
                | Opcode::OrIntLit8
                | Opcode::OrIntLit16
                | Opcode::XorIntLit8
                | Opcode::XorIntLit16
                | Opcode::ShlIntLit8
                | Opcode::ShrIntLit8
                | Opcode::UshrIntLit8 => {
                    scalars.push((
                        insn.literal(),
                        ConstantSite {
                            class_id: def.id,
                            member_id: m.id.0,
                            at: insn.at(),
                            byte_offset: 0,
                            kind: SiteKind::AluLiteral,
                        },
                    ));
                }
                Opcode::SparseSwitch => {
                    if let Some(target) = insn.payload_target() {
                        if seen_switch_payloads.insert(target) {
                            if let Ok(Payload::SparseSwitch(sw)) = Payload::parse(bytes, target) {
                                for key in sw.keys() {
                                    scalars.push((
                                        i64::from(key),
                                        ConstantSite {
                                            class_id: def.id,
                                            member_id: m.id.0,
                                            at: insn.at(),
                                            byte_offset: 0,
                                            kind: SiteKind::SwitchKey,
                                        },
                                    ));
                                }
                            }
                        }
                    }
                }
                Opcode::FillArrayData => {
                    if let Some(target) = insn.payload_target() {
                        if seen_array_payloads.insert(target) {
                            if let Ok(Payload::FillArrayData(arr)) = Payload::parse(bytes, target) {
                                let width = arr.element_width();
                                if matches!(width, 1 | 2 | 4 | 8) && !arr.data().is_empty() {
                                    arrays.push(ArrayPayloadEntry {
                                        class_id: def.id,
                                        method: Some(m.id),
                                        field: None,
                                        at: Some(insn.at()),
                                        data: arr.data().into(),
                                    });
                                }
                                if width == 4 {
                                    for (idx, chunk) in
                                        arr.elements().take(MAX_ARRAY_ELEMENTS_INDEXED).enumerate()
                                    {
                                        if let Ok(raw4) = <[u8; 4]>::try_from(chunk) {
                                            let val = i64::from(i32::from_le_bytes(raw4));
                                            scalars.push((
                                                val,
                                                ConstantSite {
                                                    class_id: def.id,
                                                    member_id: m.id.0,
                                                    at: insn.at(),
                                                    byte_offset: (idx * 4) as u16,
                                                    kind: SiteKind::ArrayElem32,
                                                },
                                            ));
                                        }
                                    }
                                } else if width == 8 {
                                    for (idx, chunk) in
                                        arr.elements().take(MAX_ARRAY_ELEMENTS_INDEXED).enumerate()
                                    {
                                        if let Ok(raw8) = <[u8; 8]>::try_from(chunk) {
                                            let val = i64::from_le_bytes(raw8);
                                            scalars.push((
                                                val,
                                                ConstantSite {
                                                    class_id: def.id,
                                                    member_id: m.id.0,
                                                    at: insn.at(),
                                                    byte_offset: (idx * 8) as u16,
                                                    kind: SiteKind::ArrayElem64,
                                                },
                                            ));
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
                _ => {}
            }
        }
    }

    ClassConstExtract { scalars, arrays }
}

/// Parses a hexadecimal byte sequence into raw bytes.
///
/// Accepts compact hex strings (`"637c777b"` or `"0x637c777b"`), space-separated bytes
/// (`"63 7c 77 7b"`), and comma/colon/hyphen-separated `0x`-prefixed byte lists
/// (`"0x63, 0x7c, 0x77, 0x7b"`).
pub fn parse_hex_bytes(s: &str) -> Result<Vec<u8>, String> {
    parse_hex_bytes_bounded(s, usize::MAX / 2)
}

/// Parses a hex byte pattern into raw bytes, verifying the hex nibble count (`<= max_bytes * 2`)
/// and decoded byte count (`<= max_bytes`) **before** allocating the output buffer.
pub fn parse_hex_bytes_bounded(s: &str, max_bytes: usize) -> Result<Vec<u8>, String> {
    let trimmed = s.trim();
    if trimmed.is_empty() {
        return Err("hex byte pattern is empty".to_owned());
    }

    let max_nibbles = max_bytes.saturating_mul(2);
    let mut total_nibbles = 0usize;
    let mut total_bytes = 0usize;
    for raw_tok in
        trimmed.split(|c: char| c.is_ascii_whitespace() || matches!(c, ',' | ';' | ':' | '-'))
    {
        if raw_tok.is_empty() {
            continue;
        }
        let had_prefix = raw_tok.starts_with("0x") || raw_tok.starts_with("0X");
        let hex = raw_tok
            .strip_prefix("0x")
            .or_else(|| raw_tok.strip_prefix("0X"))
            .unwrap_or(raw_tok);
        if hex.is_empty() {
            return Err(format!("empty hex token `{raw_tok}`"));
        }
        if !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(format!("invalid hex digits in token `{raw_tok}`"));
        }
        let tok_bytes = if hex.len() == 1 && had_prefix {
            1
        } else {
            if hex.len() % 2 != 0 {
                return Err(format!(
                    "odd number of hex digits ({}) in token `{raw_tok}`",
                    hex.len()
                ));
            }
            hex.len() / 2
        };
        total_nibbles = total_nibbles.saturating_add(hex.len());
        total_bytes = total_bytes.saturating_add(tok_bytes);
        if total_nibbles > max_nibbles || total_bytes > max_bytes {
            return Err(format!(
                "hex byte payload exceeds limit of {max_bytes} bytes"
            ));
        }
    }

    if total_bytes == 0 {
        return Err("hex byte pattern is empty".to_owned());
    }

    let mut out = Vec::with_capacity(total_bytes);
    for raw_tok in
        trimmed.split(|c: char| c.is_ascii_whitespace() || matches!(c, ',' | ';' | ':' | '-'))
    {
        if raw_tok.is_empty() {
            continue;
        }
        let had_prefix = raw_tok.starts_with("0x") || raw_tok.starts_with("0X");
        let hex = raw_tok
            .strip_prefix("0x")
            .or_else(|| raw_tok.strip_prefix("0X"))
            .unwrap_or(raw_tok);
        if hex.len() == 1 && had_prefix {
            let b =
                u8::from_str_radix(hex, 16).map_err(|_| format!("invalid hex byte `{raw_tok}`"))?;
            out.push(b);
            continue;
        }
        let mut idx = 0usize;
        while idx < hex.len() {
            let Some(pair) = hex.get(idx..idx + 2) else {
                break;
            };
            let b =
                u8::from_str_radix(pair, 16).map_err(|_| format!("invalid hex byte `{pair}`"))?;
            out.push(b);
            idx += 2;
        }
    }

    Ok(out)
}

// ---------------------------------------------------------------------------
// 2. Name/pattern-based find_calls
// ---------------------------------------------------------------------------

/// Pattern filter for [`find_calls`].
///
/// Each field is optional; empty/whitespace-only patterns are ignored. When a pattern
/// contains `*` or `?` it is matched case-insensitively with linear-time [`glob_match`];
/// otherwise it is matched as a case-insensitive substring.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CallQuery {
    /// Class pattern matched against DEX descriptor (`Ljavax/crypto/Cipher;`), Java dotted
    /// name (`javax.crypto.Cipher`), and simple class name (`Cipher`).
    pub class_pattern: Option<String>,
    /// Method name pattern (or full descriptor pattern when containing `->`).
    pub method_pattern: Option<String>,
    /// Prototype descriptor pattern (`(Ljava/lang/String;)V`, `*String*`, etc.).
    pub proto_pattern: Option<String>,
}

/// One matched call site returned by [`find_calls`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CallSiteMatch {
    /// Calling method identifier.
    pub caller: MethodId,
    /// Defining class identifier of `caller`.
    pub caller_class: ClassId,
    /// Full DEX descriptor of `caller`.
    pub caller_descriptor: Box<str>,
    /// Invoked target method identifier (defined or external).
    pub callee: MethodId,
    /// Full DEX descriptor of `callee`.
    pub callee_descriptor: Box<str>,
    /// Instruction code-unit offset inside `caller`.
    pub at: CodeUnit,
    /// Dalvik invoke kind.
    pub kind: InvokeKind,
}

/// Paginated result returned by [`find_calls`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FindCallsResult {
    /// Matched call sites in this page.
    pub items: Vec<CallSiteMatch>,
    /// Number of distinct interned target [`MethodId`]s matching the [`CallQuery`].
    pub matched_targets: usize,
    /// Total matched call sites across all pages.
    pub total: usize,
    /// Opaque pagination cursor for the next page, or `None` if this is the last page.
    pub next_cursor: Option<String>,
    /// `true` when `Program::xrefs()` was truncated.
    pub truncated: bool,
    /// `true` when stopped early due to the cancellation token.
    pub cancelled: bool,
}

/// Prepared pattern matcher avoiding repeated lowercasing inside inner loops.
struct PreparedPattern<'a> {
    raw: &'a str,
    lower: String,
    is_glob: bool,
}

impl<'a> PreparedPattern<'a> {
    fn from_opt(opt: Option<&'a str>) -> Option<Self> {
        let raw = opt?.trim();
        if raw.is_empty() {
            return None;
        }
        let is_glob = raw.contains('*') || raw.contains('?');
        let lower = if is_glob {
            String::new()
        } else {
            raw.to_lowercase()
        };
        Some(Self {
            raw,
            lower,
            is_glob,
        })
    }

    fn matches(&self, candidate: &str) -> bool {
        if self.is_glob {
            glob_match(self.raw, candidate, false)
        } else if self.lower.is_ascii() && candidate.is_ascii() {
            contains_ascii_icase(candidate.as_bytes(), self.lower.as_bytes())
        } else {
            candidate.to_lowercase().contains(&self.lower)
        }
    }
}

/// Zero-allocation ASCII case-insensitive substring check (`needle_lower` must be lowercase).
#[inline]
fn contains_ascii_icase(haystack: &[u8], needle_lower: &[u8]) -> bool {
    if needle_lower.is_empty() {
        return true;
    }
    if haystack.len() < needle_lower.len() {
        return false;
    }
    let Some(&first) = needle_lower.first() else {
        return true;
    };
    let last_start = haystack.len() - needle_lower.len();
    for start in 0..=last_start {
        let Some(&b0) = haystack.get(start) else {
            break;
        };
        if b0.to_ascii_lowercase() != first {
            continue;
        }
        let Some(window) = haystack.get(start..start + needle_lower.len()) else {
            break;
        };
        if window
            .iter()
            .zip(needle_lower.iter())
            .all(|(&h, &n)| h.to_ascii_lowercase() == n)
        {
            return true;
        }
    }
    false
}

fn class_pattern_matches_type(pat: &PreparedPattern<'_>, symbols: &Symbols, ty: TypeId) -> bool {
    let desc = symbols.type_desc(ty);
    if pat.matches(desc) {
        return true;
    }
    let java_name = symbols.java_name(ty);
    if pat.matches(&java_name) {
        return true;
    }
    if pat.is_glob && !pat.raw.contains('.') && !pat.raw.contains('/') {
        let simple = simple_name_of_desc(desc);
        if pat.matches(simple) {
            return true;
        }
    }
    false
}

fn simple_name_of_desc(desc: &str) -> &str {
    let inner = desc
        .strip_prefix('L')
        .and_then(|d| d.strip_suffix(';'))
        .unwrap_or(desc);
    match inner.rfind('/') {
        Some(idx) => inner.get(idx + 1..).unwrap_or(inner),
        None => inner,
    }
}

/// Finds every winning call site in `program` invoking any defined or external method
/// matching `query`, optionally filtered by `allowed_caller_class`, with pagination and
/// cooperative cancellation.
#[must_use]
pub fn find_calls(
    program: &Program<'_>,
    query: &CallQuery,
    allowed_caller_class: Option<&dyn Fn(ClassId) -> bool>,
    limit: usize,
    cursor: Option<&str>,
    cancel: &AtomicBool,
) -> FindCallsResult {
    let truncated = is_xrefs_truncated(program);
    if cancel.load(Ordering::Relaxed) {
        return FindCallsResult {
            items: Vec::new(),
            matched_targets: 0,
            total: 0,
            next_cursor: None,
            truncated,
            cancelled: true,
        };
    }

    let symbols = program.symbols();
    let class_pat = PreparedPattern::from_opt(query.class_pattern.as_deref());
    let method_pat = PreparedPattern::from_opt(query.method_pattern.as_deref());
    let proto_pat = PreparedPattern::from_opt(query.proto_pattern.as_deref());
    if class_pat.is_none() && method_pat.is_none() && proto_pat.is_none() {
        return FindCallsResult {
            items: Vec::new(),
            matched_targets: 0,
            total: 0,
            next_cursor: None,
            truncated,
            cancelled: false,
        };
    }
    let method_matches_full_desc = method_pat.as_ref().is_some_and(|p| p.raw.contains("->"));

    // Precompute matching TypeIds once when a class pattern is supplied so scanning all
    // MethodIds only performs an O(1) lookup per method.
    let type_mask: Option<Vec<bool>> = class_pat.as_ref().map(|pat| {
        let mut mask = vec![false; symbols.type_count()];
        for ty in symbols.type_ids() {
            if let Some(slot) = mask.get_mut(ty.index()) {
                *slot = class_pattern_matches_type(pat, symbols, ty);
            }
        }
        mask
    });

    let proto_mask: Option<Vec<bool>> = proto_pat.as_ref().map(|pat| {
        let mut mask = vec![false; symbols.proto_count()];
        for pid in symbols.proto_ids() {
            let pdesc = symbols.proto_descriptor(pid);
            if let Some(slot) = mask.get_mut(pid.index()) {
                *slot = pat.matches(&pdesc);
            }
        }
        mask
    });

    let mut matched_targets = 0usize;
    let mut raw_sites: Vec<(ClassId, MethodId, CodeUnit, MethodId, InvokeKind)> = Vec::new();
    let mut cancelled = false;

    for (idx, mid) in symbols.method_ids().enumerate() {
        if idx.trailing_zeros() >= 8 && cancel.load(Ordering::Relaxed) {
            cancelled = true;
            break;
        }
        let Some(sym) = symbols.get_method(mid) else {
            continue;
        };
        if let Some(mask) = &type_mask {
            if !mask.get(sym.class.index()).copied().unwrap_or(false) {
                continue;
            }
        }
        if let Some(mask) = &proto_mask {
            if !mask.get(sym.proto.index()).copied().unwrap_or(false) {
                continue;
            }
        }
        if let Some(pat) = &method_pat {
            let matched = if method_matches_full_desc {
                let full = symbols.method_descriptor(mid);
                pat.matches(&full)
            } else {
                let mname = symbols.get_string(sym.name).unwrap_or("");
                pat.matches(mname)
            };
            if !matched {
                continue;
            }
        }

        matched_targets += 1;

        for site in program
            .xrefs_to_method(mid)
            .iter()
            .filter(|s| is_winning_site(program, s))
        {
            if cancel.load(Ordering::Relaxed) {
                cancelled = true;
                break;
            }
            let Some(kind) = site.invoke_kind() else {
                continue;
            };
            let Some((caller_def, _)) = program.method_def(site.method) else {
                continue;
            };
            let caller_class = caller_def.id;
            if allowed_caller_class.is_some_and(|pred| !pred(caller_class)) {
                continue;
            }
            raw_sites.push((caller_class, site.method, site.at, mid, kind));
        }

        if cancelled {
            break;
        }
    }

    raw_sites.sort_unstable_by_key(|&(ccls, caller, at, callee, _)| (ccls, caller, at, callee));

    let total = raw_sites.len();
    let (offset, end) = page_bounds(total, limit, cursor);
    let mut items = Vec::with_capacity(end.saturating_sub(offset));

    if let Some(page) = raw_sites.get(offset..end) {
        for &(caller_class, caller, at, callee, kind) in page {
            items.push(CallSiteMatch {
                caller,
                caller_class,
                caller_descriptor: symbols.method_descriptor(caller).into(),
                callee,
                callee_descriptor: symbols.method_descriptor(callee).into(),
                at,
                kind,
            });
        }
    }

    let next_cursor = (end < total).then(|| end.to_string());
    FindCallsResult {
        items,
        matched_targets,
        total,
        next_cursor,
        truncated,
        cancelled,
    }
}

// ---------------------------------------------------------------------------
// 3. Bounded bidirectional BFS find_call_path
// ---------------------------------------------------------------------------

/// Search bounds and dispatch options for [`find_call_path`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CallPathOptions {
    /// Maximum path length in call hops (clamped to [`MAX_CALL_PATH_DEPTH`]).
    pub max_depth: usize,
    /// Maximum unique methods visited before truncating (clamped to [`MAX_CALL_PATH_VISITED`]).
    pub max_visited: usize,
    /// Maximum number of shortest paths to collect (clamped to [`MAX_CALL_PATH_MAX_PATHS`]).
    pub max_paths: usize,
    /// Whether to expand virtual/interface dispatch through [`Level1Index::override_closure`].
    pub include_overrides: bool,
}

impl Default for CallPathOptions {
    fn default() -> Self {
        Self {
            max_depth: DEFAULT_CALL_PATH_DEPTH,
            max_visited: DEFAULT_CALL_PATH_VISITED,
            max_paths: DEFAULT_CALL_PATH_MAX_PATHS,
            include_overrides: false,
        }
    }
}

/// One directed call edge along a [`CallPath`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CallPathStep {
    /// Calling method identifier.
    pub caller: MethodId,
    /// Full DEX descriptor of `caller`.
    pub caller_descriptor: Box<str>,
    /// Invoked method identifier.
    pub callee: MethodId,
    /// Full DEX descriptor of `callee`.
    pub callee_descriptor: Box<str>,
    /// Instruction code-unit offset inside `caller`.
    pub at: CodeUnit,
    /// Invoke instruction kind.
    pub kind: InvokeKind,
}

/// One directed call path from a source method to a target method.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CallPath {
    /// Ordered call edges from source to target (empty for a 0-hop `source == target` path).
    pub steps: Vec<CallPathStep>,
    /// Number of hops (`steps.len()`).
    pub depth: usize,
}

/// Result returned by [`find_call_path`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CallPathResult {
    /// Shortest call path(s) discovered, ordered by ascending depth.
    pub paths: Vec<CallPath>,
    /// Number of unique methods visited during bidirectional BFS.
    pub visited_nodes: usize,
    /// `true` when traversal stopped due to `max_depth` or `max_visited` with unexplored
    /// frontiers remaining before collecting `max_paths` paths.
    pub truncated: bool,
    /// `true` when stopped early due to the cancellation token.
    pub cancelled: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct RawStep {
    caller: MethodId,
    callee: MethodId,
    at: CodeUnit,
    kind: InvokeKind,
}

impl RawStep {
    const fn sort_key(self) -> (MethodId, MethodId, CodeUnit, u8) {
        let kind_rank = match self.kind {
            InvokeKind::Virtual => 0,
            InvokeKind::Super => 1,
            InvokeKind::Direct => 2,
            InvokeKind::Static => 3,
            InvokeKind::Interface => 4,
            InvokeKind::Polymorphic => 5,
            InvokeKind::Custom => 6,
        };
        (self.caller, self.callee, self.at, kind_rank)
    }
}

impl Ord for RawStep {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.sort_key().cmp(&other.sort_key())
    }
}

impl PartialOrd for RawStep {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

/// Finds shortest directed call path(s) from any method in `sources` to any method in
/// `targets` using bounded bidirectional BFS.
///
/// Intermediate methods are optionally filtered by `allowed_class` (source and target
/// endpoints are always permitted). The search always expands the smaller frontier next,
/// handles cycles safely, and checks `cancel` cooperatively.
#[must_use]
pub fn find_call_path(
    index: &Level1Index,
    program: &Program<'_>,
    sources: &[MethodId],
    targets: &[MethodId],
    allowed_class: Option<&dyn Fn(ClassId) -> bool>,
    opts: &CallPathOptions,
    cancel: &AtomicBool,
) -> CallPathResult {
    if cancel.load(Ordering::Relaxed) {
        return CallPathResult {
            paths: Vec::new(),
            visited_nodes: 0,
            truncated: false,
            cancelled: true,
        };
    }

    let max_depth = opts.max_depth.min(MAX_CALL_PATH_DEPTH);
    let max_visited = opts.max_visited.min(MAX_CALL_PATH_VISITED);
    let max_paths = opts.max_paths.min(MAX_CALL_PATH_MAX_PATHS);

    if sources.is_empty() || targets.is_empty() || max_paths == 0 {
        return CallPathResult {
            paths: Vec::new(),
            visited_nodes: 0,
            truncated: false,
            cancelled: false,
        };
    }

    let mut source_set: HashSet<MethodId> = HashSet::with_capacity(sources.len());
    let mut fwd_frontier: Vec<MethodId> = Vec::with_capacity(sources.len());
    for &s in sources {
        if source_set.insert(s) {
            fwd_frontier.push(s);
        }
    }

    let mut target_set: HashSet<MethodId> = HashSet::with_capacity(targets.len());
    let mut bwd_frontier: Vec<MethodId> = Vec::with_capacity(targets.len());
    for &t in targets {
        if target_set.insert(t) {
            bwd_frontier.push(t);
        }
    }

    let mut committed_paths: Vec<Vec<RawStep>> = Vec::new();
    let mut committed_set: HashSet<Vec<RawStep>> = HashSet::new();

    // Handle trivial 0-hop overlap (`source == target`).
    if fwd_frontier.iter().any(|s| target_set.contains(s)) {
        committed_set.insert(Vec::new());
        committed_paths.push(Vec::new());
        if committed_paths.len() >= max_paths || max_depth == 0 {
            return CallPathResult {
                paths: materialize_paths(program, &committed_paths),
                visited_nodes: source_set.union(&target_set).count(),
                truncated: false,
                cancelled: false,
            };
        }
    }

    if max_depth == 0 {
        return CallPathResult {
            paths: Vec::new(),
            visited_nodes: source_set.union(&target_set).count(),
            truncated: true,
            cancelled: false,
        };
    }

    let mut fwd_depth: HashMap<MethodId, usize> = HashMap::with_capacity(fwd_frontier.len());
    let mut fwd_parent: HashMap<MethodId, Option<RawStep>> =
        HashMap::with_capacity(fwd_frontier.len());
    let mut bwd_depth: HashMap<MethodId, usize> = HashMap::with_capacity(bwd_frontier.len());
    let mut bwd_child: HashMap<MethodId, Option<RawStep>> =
        HashMap::with_capacity(bwd_frontier.len());

    let mut visited_nodes = 0usize;
    let mut truncated = false;
    let mut cancelled = false;

    for &s in &fwd_frontier {
        if visited_nodes >= max_visited {
            truncated = true;
            break;
        }
        fwd_depth.insert(s, 0);
        fwd_parent.insert(s, None);
        visited_nodes += 1;
    }
    if !truncated {
        for &t in &bwd_frontier {
            let is_new = !fwd_depth.contains_key(&t);
            if is_new && visited_nodes >= max_visited {
                truncated = true;
                break;
            }
            bwd_depth.insert(t, 0);
            bwd_child.insert(t, None);
            if is_new {
                visited_nodes += 1;
            }
        }
    }

    let is_allowed_node = |m: MethodId| -> bool {
        if source_set.contains(&m) || target_set.contains(&m) {
            return true;
        }
        let Some(pred) = allowed_class else {
            return true;
        };
        program.method_def(m).is_some_and(|(def, _)| pred(def.id))
    };

    let mut fwd_level = 0usize;
    let mut bwd_level = 0usize;
    let mut pending_paths: Vec<Vec<RawStep>> = Vec::new();

    while !truncated
        && !cancelled
        && !fwd_frontier.is_empty()
        && !bwd_frontier.is_empty()
        && fwd_level + bwd_level < max_depth
        && committed_paths.len() < max_paths
    {
        if cancel.load(Ordering::Relaxed) {
            cancelled = true;
            break;
        }

        if fwd_frontier.len() <= bwd_frontier.len() {
            // Expand forward frontier by 1 hop.
            let mut next_frontier: Vec<MethodId> = Vec::new();
            for &u in &fwd_frontier {
                if cancel.load(Ordering::Relaxed) {
                    cancelled = true;
                    break;
                }
                let callees = index.callees_of(program, u);
                for &(at, callee, kind) in callees.iter() {
                    if cancel.load(Ordering::Relaxed) {
                        cancelled = true;
                        break;
                    }
                    let dispatch_targets: Vec<MethodId> = if opts.include_overrides
                        && matches!(kind, InvokeKind::Virtual | InvokeKind::Interface)
                    {
                        index.override_closure(program, callee)
                    } else {
                        vec![callee]
                    };

                    for v in dispatch_targets {
                        if !is_allowed_node(v) {
                            continue;
                        }
                        let step = RawStep {
                            caller: u,
                            callee: v,
                            at,
                            kind,
                        };
                        if bwd_depth.contains_key(&v)
                            && pending_paths.len() < max_paths.saturating_mul(16).max(64)
                        {
                            if let Some(path) =
                                reconstruct_path(&fwd_parent, &bwd_child, step, max_depth)
                            {
                                pending_paths.push(path);
                            }
                        }
                        if let Entry::Vacant(e) = fwd_depth.entry(v) {
                            let is_new = !bwd_depth.contains_key(&v);
                            if is_new && visited_nodes >= max_visited {
                                truncated = true;
                                break;
                            }
                            e.insert(fwd_level + 1);
                            fwd_parent.insert(v, Some(step));
                            if is_new {
                                visited_nodes += 1;
                            }
                            if !target_set.contains(&v) {
                                next_frontier.push(v);
                            }
                        }
                    }
                    if truncated || cancelled {
                        break;
                    }
                }
                if truncated || cancelled {
                    break;
                }
            }
            fwd_level += 1;
            fwd_frontier = next_frontier;
        } else {
            // Expand backward frontier by 1 hop.
            let mut next_frontier: Vec<MethodId> = Vec::new();
            for &v in &bwd_frontier {
                if cancel.load(Ordering::Relaxed) {
                    cancelled = true;
                    break;
                }
                let lookup_targets: Vec<MethodId> = if opts.include_overrides {
                    index.override_closure(program, v)
                } else {
                    vec![v]
                };

                for target_m in lookup_targets {
                    for site in program
                        .xrefs_to_method(target_m)
                        .iter()
                        .filter(|s| is_winning_site(program, s))
                    {
                        if cancel.load(Ordering::Relaxed) {
                            cancelled = true;
                            break;
                        }
                        let Some(kind) = site.invoke_kind() else {
                            continue;
                        };
                        if target_m != v
                            && !matches!(kind, InvokeKind::Virtual | InvokeKind::Interface)
                        {
                            continue;
                        }
                        let u = site.method;
                        if !is_allowed_node(u) {
                            continue;
                        }
                        let step = RawStep {
                            caller: u,
                            callee: v,
                            at: site.at,
                            kind,
                        };
                        if fwd_depth.contains_key(&u)
                            && pending_paths.len() < max_paths.saturating_mul(16).max(64)
                        {
                            if let Some(path) =
                                reconstruct_path(&fwd_parent, &bwd_child, step, max_depth)
                            {
                                pending_paths.push(path);
                            }
                        }
                        if let Entry::Vacant(e) = bwd_depth.entry(u) {
                            let is_new = !fwd_depth.contains_key(&u);
                            if is_new && visited_nodes >= max_visited {
                                truncated = true;
                                break;
                            }
                            e.insert(bwd_level + 1);
                            bwd_child.insert(u, Some(step));
                            if is_new {
                                visited_nodes += 1;
                            }
                            if !source_set.contains(&u) {
                                next_frontier.push(u);
                            }
                        }
                    }
                    if truncated || cancelled {
                        break;
                    }
                }
                if truncated || cancelled {
                    break;
                }
            }
            bwd_level += 1;
            bwd_frontier = next_frontier;
        }

        // Every path of length <= `fwd_level + bwd_level` has now been discovered, so commit
        // them in deterministic shortest-first order.
        let safe_depth = fwd_level + bwd_level;
        commit_ready_paths(
            &mut pending_paths,
            &mut committed_paths,
            &mut committed_set,
            safe_depth,
            max_paths,
        );
    }

    // Flush any remaining discovered paths (for example if truncated or cancelled mid-level).
    if committed_paths.len() < max_paths && !pending_paths.is_empty() {
        commit_ready_paths(
            &mut pending_paths,
            &mut committed_paths,
            &mut committed_set,
            max_depth,
            max_paths,
        );
    }

    if committed_paths.len() < max_paths
        && !cancelled
        && !truncated
        && !fwd_frontier.is_empty()
        && !bwd_frontier.is_empty()
        && fwd_level + bwd_level >= max_depth
    {
        truncated = true;
    }

    CallPathResult {
        paths: materialize_paths(program, &committed_paths),
        visited_nodes,
        truncated,
        cancelled,
    }
}

fn commit_ready_paths(
    pending: &mut Vec<Vec<RawStep>>,
    committed: &mut Vec<Vec<RawStep>>,
    committed_set: &mut HashSet<Vec<RawStep>>,
    max_ready_depth: usize,
    max_paths: usize,
) {
    if pending.is_empty() || committed.len() >= max_paths {
        return;
    }
    let mut ready: Vec<Vec<RawStep>> = Vec::new();
    let mut remaining: Vec<Vec<RawStep>> = Vec::new();
    for path in pending.drain(..) {
        if path.len() <= max_ready_depth {
            ready.push(path);
        } else {
            remaining.push(path);
        }
    }
    *pending = remaining;

    ready.sort_unstable_by(|a, b| a.len().cmp(&b.len()).then_with(|| a.cmp(b)));
    for path in ready {
        if committed.len() >= max_paths {
            break;
        }
        if committed_set.insert(path.clone()) {
            committed.push(path);
        }
    }
}

fn reconstruct_path(
    fwd_parent: &HashMap<MethodId, Option<RawStep>>,
    bwd_child: &HashMap<MethodId, Option<RawStep>>,
    bridge: RawStep,
    max_depth: usize,
) -> Option<Vec<RawStep>> {
    // Walk backward from `bridge.caller` to a source root.
    let mut prefix: Vec<RawStep> = Vec::new();
    let mut cur = bridge.caller;
    let mut seen: HashSet<MethodId> = HashSet::new();
    seen.insert(cur);
    while let Some(Some(step)) = fwd_parent.get(&cur).copied() {
        if prefix.len() >= max_depth {
            return None;
        }
        if !seen.insert(step.caller) {
            return None;
        }
        prefix.push(step);
        cur = step.caller;
    }
    prefix.reverse();

    // Append the bridge edge.
    if !seen.insert(bridge.callee) {
        return None;
    }
    prefix.push(bridge);
    if prefix.len() > max_depth {
        return None;
    }

    // Walk forward from `bridge.callee` to a target root.
    let mut cur = bridge.callee;
    while let Some(Some(step)) = bwd_child.get(&cur).copied() {
        if prefix.len() >= max_depth {
            return None;
        }
        if !seen.insert(step.callee) {
            return None;
        }
        prefix.push(step);
        cur = step.callee;
    }

    Some(prefix)
}

fn materialize_paths(program: &Program<'_>, raw_paths: &[Vec<RawStep>]) -> Vec<CallPath> {
    let symbols = program.symbols();
    raw_paths
        .iter()
        .map(|raw_steps| {
            let steps: Vec<CallPathStep> = raw_steps
                .iter()
                .map(|s| CallPathStep {
                    caller: s.caller,
                    caller_descriptor: symbols.method_descriptor(s.caller).into(),
                    callee: s.callee,
                    callee_descriptor: symbols.method_descriptor(s.callee).into(),
                    at: s.at,
                    kind: s.kind,
                })
                .collect();
            let depth = steps.len();
            CallPath { steps, depth }
        })
        .collect()
}

// ---------------------------------------------------------------------------
// Shared internal helpers
// ---------------------------------------------------------------------------

fn is_winning_site(program: &Program<'_>, site: &Site) -> bool {
    program
        .method_def(site.method)
        .is_some_and(|(def, _)| def.dex == site.dex)
}

fn is_xrefs_truncated(program: &Program<'_>) -> bool {
    program.xref_stats().is_some_and(|s| s.truncated)
        || program
            .anomalies()
            .iter()
            .any(|a| matches!(a, Anomaly::XrefsTruncated { .. }))
}

fn class_descriptor_of(program: &Program<'_>, class_id: ClassId) -> Box<str> {
    program.get_class_by_id(class_id).map_or_else(
        || "".into(),
        |def| program.symbols().type_desc(def.ty).into(),
    )
}

fn page_bounds(total: usize, limit: usize, cursor: Option<&str>) -> (usize, usize) {
    let offset = cursor
        .and_then(|c| c.parse::<usize>().ok())
        .unwrap_or(0)
        .min(total);
    let page_size = if limit == 0 { total } else { limit };
    let end = offset.saturating_add(page_size).min(total);
    (offset, end)
}
