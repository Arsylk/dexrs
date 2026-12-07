//! Deterministic, streaming writer for `nav.jsonl` (`dexrs export --nav`,
//! `docs/DECOMPILE.md` §12).
//!
//! All data written here comes strictly from what the decompile pipeline already holds at
//! print and export time (`NavSpans`, `SourceMap`, `AliasTable`, `MethodReport` tiers,
//! `ClassReport` declarations, and `stage_records(plan)` `FoldRecord`s), and nothing in this
//! module runs unless [`DecompileOptions::nav`](crate::DecompileOptions::nav) is enabled.
//!
//! Per-file JSONL lines are formatted immediately as each exported file finishes and streamed to
//! a temporary spool file in `out_dir` while folding every referenced/defined ID into dense
//! [`IdBitSet`]s in memory. When export completes, [`NavSpool::finish`] writes the header and
//! sorted ID tables, stream-copies the spooled unit lines in deterministic `path` order into
//! `nav.jsonl`, and deletes the spool file (also cleaned up on drop).

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::fs::{File, OpenOptions};
use std::io::{self, BufWriter, Read as _, Seek as _, SeekFrom, Write as _};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use dexrs_ast::{MemberKey, NavSpans, NavTarget, SourceMap, SpanId, Tier};
use dexrs_idioms::{Plan, UnitId};
use dexrs_model::{ClassId, CodeUnit, FieldId, MethodId, Program, TypeId};
use dexrs_structure::OutputTarget;

use crate::report::{ClassReport, MethodReport};
use crate::stage::StageRun;

/// The name of the navigation data file written beside `report.json` when `--nav` is enabled.
pub const NAV_FILE: &str = "nav.jsonl";

/// Format identifier written to line 1 of `nav.jsonl`.
const NAV_FORMAT: &str = "dexrs-nav";

/// Format version written to line 1 of `nav.jsonl`.
const NAV_VERSION: u32 = 1;

/// Buffer size for streaming `nav.jsonl` and its spool file to disk.
const WRITE_BUF_CAP: usize = 64 * 1024;

/// Monotonic sequence number for unique temporary spool filenames within a process.
static SPOOL_SEQ: AtomicU64 = AtomicU64::new(0);

/// A resolved fold site belonging to one exported file: the method, instruction code unit,
/// UTF-16 span `[start, end)` in the exported file (if the expression survived printing), and
/// its index into [`MethodDeobf::folds`](dexrs_plugin::MethodDeobf::folds).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct NavFold {
    pub method: MethodId,
    pub at: CodeUnit,
    pub span: Option<(u32, u32)>,
    pub fold_idx: usize,
}

/// One renamed symbol recorded while formatting a unit's `renames` array so its IDs can be
/// folded into the global `IdBitSet`s without scanning `AliasTable` a second time.
#[derive(Clone, Copy)]
enum RenamedId {
    Class(TypeId, ClassId),
    Field(FieldId),
    Method(MethodId),
}

/// A pre-formatted unit JSONL line ready to be appended to [`NavSpool`].
///
/// Built outside any lock so JSON formatting runs in parallel across worker threads, then
/// dropped immediately after writing to the spool file.
pub(crate) struct PreparedNavUnit {
    path: String,
    line: String,
    folds: Vec<NavFold>,
    renamed_ids: Vec<RenamedId>,
}

/// Formats one exported file's `unit` JSONL line (lock-free, suitable for parallel worker
/// threads) without re-normalizing `refs` (callers supply already-normalized `NavSpans`).
#[allow(clippy::too_many_arguments)]
pub(crate) fn prepare_nav_unit(
    program: &Program<'_>,
    plan: &Plan,
    path: String,
    target: &'static str,
    units: &[UnitId],
    methods: &[&MethodReport],
    source_map: &SourceMap,
    refs: &NavSpans,
) -> PreparedNavUnit {
    #[cfg(debug_assertions)]
    debug_assert!(
        is_normalized_nav(refs),
        "prepare_nav_unit expects already-normalized NavSpans for {path}"
    );
    let folds = collect_folds(plan, methods, source_map);
    let aliases = plan.aliases();
    let stage = StageRun::of(plan).filter(|r| r.ran());

    let mut line = String::with_capacity(256 + refs.spans.len().saturating_mul(48));
    line.push_str("{\"kind\":\"unit\",\"path\":");
    quote_json_str(&mut line, &path);
    line.push_str(",\"target\":");
    quote_json_str(&mut line, target);

    // tiers: sorted by method id ascending.
    let mut tier_buf: Vec<&MethodReport> = methods.to_vec();
    tier_buf.sort_by_key(|m| m.method.0);
    tier_buf.dedup_by_key(|m| m.method.0);
    line.push_str(",\"tiers\":[");
    for (i, m) in tier_buf.iter().enumerate() {
        if i > 0 {
            line.push(',');
        }
        let _ = write!(line, "{{\"method\":{},\"tier\":", m.method.0);
        // A constructor a packer hollowed is in none of the tiers (`docs/DECOMPILE.md` §11).
        quote_json_str(
            &mut line,
            if m.hollowed {
                "hollowed"
            } else {
                tier_str(m.tier)
            },
        );
        let _ = write!(line, ",\"has_code\":{},\"hidden\":", m.has_code);
        match &m.hidden {
            Some(h) => quote_json_str(&mut line, h),
            None => line.push_str("null"),
        }
        let _ = write!(line, ",\"bottom\":{},\"reasons\":[", m.bottom);
        for (ri, r) in m.reasons.iter().enumerate() {
            if ri > 0 {
                line.push(',');
            }
            quote_json_str(&mut line, r);
        }
        line.push_str("]}");
    }
    line.push(']');

    // renames: sorted by (kind, id).
    let mut renamed_ids = Vec::new();
    let mut rename_buf: Vec<RenameEntry<'_>> = Vec::new();
    if !aliases.is_empty() {
        for &uid in units {
            if let Some(up) = plan.unit(uid) {
                for &cid in up.classes() {
                    if let Some(def) = program.get_class_by_id(cid) {
                        if let Some((printed, original)) = aliases.class_rename(def.ty) {
                            renamed_ids.push(RenamedId::Class(def.ty, cid));
                            rename_buf.push(RenameEntry {
                                kind: RenameKind::Class,
                                id: def.ty.0,
                                printed,
                                original,
                            });
                        }
                        for f in &def.fields {
                            if let Some((printed, original)) = aliases.field_rename(f.id) {
                                renamed_ids.push(RenamedId::Field(f.id));
                                rename_buf.push(RenameEntry {
                                    kind: RenameKind::Field,
                                    id: f.id.0,
                                    printed,
                                    original,
                                });
                            }
                        }
                        for m in &def.methods {
                            if let Some((printed, original)) = aliases.method_rename(m.id) {
                                renamed_ids.push(RenamedId::Method(m.id));
                                rename_buf.push(RenameEntry {
                                    kind: RenameKind::Method,
                                    id: m.id.0,
                                    printed,
                                    original,
                                });
                            }
                        }
                    }
                }
            }
        }
        rename_buf.sort_by_key(|r| (r.kind, r.id));
        rename_buf.dedup_by_key(|r| (r.kind, r.id));
    }
    line.push_str(",\"renames\":[");
    for (i, r) in rename_buf.iter().enumerate() {
        if i > 0 {
            line.push(',');
        }
        line.push_str("{\"kind\":");
        quote_json_str(&mut line, r.kind.as_str());
        let _ = write!(line, ",\"id\":{},\"printed\":", r.id);
        quote_json_str(&mut line, r.printed);
        line.push_str(",\"original\":");
        quote_json_str(&mut line, r.original);
        line.push('}');
    }
    line.push(']');

    // folds: sorted by (method, at, start).
    line.push_str(",\"folds\":[");
    if let Some(run) = stage {
        let mut first = true;
        for f in &folds {
            let Some(record) = run.record(f.method).and_then(|r| r.folds.get(f.fold_idx)) else {
                continue;
            };
            if !first {
                line.push(',');
            }
            first = false;
            let _ = write!(
                line,
                "{{\"method\":{},\"at\":{},\"start\":",
                f.method.0, f.at.0
            );
            match f.span {
                Some((s, e)) => {
                    let _ = write!(line, "{s},\"end\":{e}");
                }
                None => line.push_str("null,\"end\":null"),
            }
            line.push_str(",\"fold\":");
            line.push_str(&record.to_json().to_json());
            line.push('}');
        }
    }
    line.push(']');

    // refs: already-normalized NavSpans sorted by (s, e, k, t, id).
    line.push_str(",\"refs\":[");
    for (i, r) in refs.spans.iter().enumerate() {
        if i > 0 {
            line.push(',');
        }
        let _ = write!(line, "{{\"s\":{},\"e\":{},\"k\":", r.start, r.end);
        quote_json_str(&mut line, r.kind.as_str());
        line.push_str(",\"t\":");
        quote_json_str(&mut line, r.target.tag());
        let _ = write!(line, ",\"id\":{}}}", r.target.raw_id());
    }
    line.push_str("]}\n");

    PreparedNavUnit {
        path,
        line,
        folds,
        renamed_ids,
    }
}

/// Checks that `refs` is strictly sorted and deduplicated in canonical `nav.jsonl` order.
#[cfg(debug_assertions)]
fn is_normalized_nav(refs: &NavSpans) -> bool {
    refs.spans.windows(2).all(|w| {
        let (Some(a), Some(b)) = (w.first(), w.get(1)) else {
            return true;
        };
        (
            a.start,
            a.end,
            a.kind.as_str(),
            a.target.tag(),
            a.target.raw_id(),
        ) < (
            b.start,
            b.end,
            b.kind.as_str(),
            b.target.tag(),
            b.target.raw_id(),
        )
    })
}

/// Byte slice of one unit JSONL line inside the temporary spool file.
struct SpoolEntry {
    path: String,
    offset: u64,
    len: u64,
}

/// Streaming spooler for `nav.jsonl`: holds only the four dense [`IdBitSet`]s and a compact
/// `(path, offset, len)` index in memory while streaming formatted unit JSONL lines to a
/// temporary spool file inside `out_dir`.
///
/// The temporary spool file is unconditionally removed on [`Drop`].
pub(crate) struct NavSpool {
    spool_path: PathBuf,
    writer: Option<BufWriter<File>>,
    spool_pos: u64,
    entries: Vec<SpoolEntry>,
    class_ids: IdBitSet,
    type_ids: IdBitSet,
    field_ids: IdBitSet,
    method_ids: IdBitSet,
    io_err: Option<io::Error>,
}

impl Drop for NavSpool {
    fn drop(&mut self) {
        self.writer.take();
        let _ = std::fs::remove_file(&self.spool_path);
    }
}

impl NavSpool {
    /// Creates a new temporary spool file inside `out_dir` with ID bitsets sized to `program`.
    pub(crate) fn create(program: &Program<'_>, out_dir: &Path) -> io::Result<Self> {
        let seq = SPOOL_SEQ.fetch_add(1, Ordering::Relaxed);
        let spool_path = out_dir.join(format!(".dexrs-nav-spool-{}-{seq}.tmp", std::process::id()));
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(true)
            .open(&spool_path)?;
        let symbols = program.symbols();
        Ok(Self {
            spool_path,
            writer: Some(BufWriter::with_capacity(WRITE_BUF_CAP, file)),
            spool_pos: 0,
            entries: Vec::new(),
            class_ids: IdBitSet::new(program.class_count()),
            type_ids: IdBitSet::new(symbols.type_count()),
            field_ids: IdBitSet::new(symbols.field_count()),
            method_ids: IdBitSet::new(symbols.method_count()),
            io_err: None,
        })
    }

    /// Folds every ID referenced or defined by one exported file directly into the global bitsets
    /// and appends its pre-formatted JSONL line to the temporary spool file.
    pub(crate) fn record_unit(
        &mut self,
        program: &Program<'_>,
        prepared: PreparedNavUnit,
        classes: &[&ClassReport],
        methods: &[&MethodReport],
        source_map: &SourceMap,
        refs: &NavSpans,
    ) {
        if self.io_err.is_some() {
            return;
        }
        // Fold SourceMap IDs directly into the global bitsets (no per-file Vec allocations).
        for s in source_map.spans.iter().chain(&source_map.synthesised) {
            match s.id {
                SpanId::Class(c) => self.class_ids.insert(c.0),
                SpanId::Field(f) => self.field_ids.insert(f.0),
                SpanId::Method(m) => self.method_ids.insert(m.0),
                SpanId::Expr(p) => self.method_ids.insert(p.method.0),
            }
        }
        for &(hidden, owner) in &source_map.absorbed {
            for k in [hidden, owner] {
                match k {
                    MemberKey::Class(c) => self.class_ids.insert(c.0),
                    MemberKey::Field(f) => self.field_ids.insert(f.0),
                    MemberKey::Method(m) => self.method_ids.insert(m.0),
                }
            }
        }
        // Fold NavSpans target IDs.
        for r in &refs.spans {
            match r.target {
                NavTarget::Type(t) => {
                    self.type_ids.insert(t.0);
                    if let Some(c) = program.class_id(t) {
                        self.class_ids.insert(c.0);
                    }
                }
                NavTarget::Class(c) => self.class_ids.insert(c.0),
                NavTarget::Field(f) => self.field_ids.insert(f.0),
                NavTarget::Method(m) => self.method_ids.insert(m.0),
            }
        }
        // Fold folds, declared classes/methods, and renames.
        for f in &prepared.folds {
            self.method_ids.insert(f.method.0);
        }
        for c in classes {
            self.class_ids.insert(c.class.0);
        }
        for m in methods {
            self.method_ids.insert(m.method.0);
            self.class_ids.insert(m.class.0);
        }
        for r in &prepared.renamed_ids {
            match *r {
                RenamedId::Class(ty, cid) => {
                    self.type_ids.insert(ty.0);
                    self.class_ids.insert(cid.0);
                }
                RenamedId::Field(fid) => self.field_ids.insert(fid.0),
                RenamedId::Method(mid) => self.method_ids.insert(mid.0),
            }
        }

        // Append the formatted JSONL line to the spool file.
        let bytes = prepared.line.as_bytes();
        let len = bytes.len() as u64;
        if let Some(w) = self.writer.as_mut() {
            if let Err(e) = w.write_all(bytes) {
                self.io_err = Some(e);
                return;
            }
            let offset = self.spool_pos;
            self.spool_pos = self.spool_pos.saturating_add(len);
            self.entries.push(SpoolEntry {
                path: prepared.path,
                offset,
                len,
            });
        }
    }

    /// Writes `out_dir/nav.jsonl` (header, sorted ID tables, and spooled unit lines in sorted
    /// relative `path` order), then closes and removes the temporary spool file.
    pub(crate) fn finish(
        mut self,
        program: &Program<'_>,
        out_dir: &Path,
        target: OutputTarget,
        input_sha256: Option<&str>,
    ) -> io::Result<()> {
        if let Some(e) = self.io_err.take() {
            return Err(e);
        }
        let writer = self
            .writer
            .take()
            .ok_or_else(|| io::Error::other("nav spool already closed"))?;
        let mut spool_file = writer
            .into_inner()
            .map_err(io::IntoInnerError::into_error)?;

        // Ensure every emitted ClassId also has its TypeId in the type_id table.
        let mut class_type_closure = Vec::new();
        for raw in self.class_ids.iter() {
            if let Some(def) = program.get_class_by_id(ClassId(raw)) {
                class_type_closure.push(def.ty);
            }
        }
        for ty in class_type_closure {
            self.type_ids.insert(ty.0);
        }

        let symbols = program.symbols();
        let path = out_dir.join(NAV_FILE);
        let file = File::create(path)?;
        let mut w = BufWriter::with_capacity(WRITE_BUF_CAP, file);
        let mut line = String::with_capacity(4096);

        // 1. Header line.
        line.clear();
        let target_str = match target {
            OutputTarget::Java => "java",
            OutputTarget::Kotlin => "kotlin",
        };
        line.push_str("{\"kind\":\"header\",\"format\":");
        quote_json_str(&mut line, NAV_FORMAT);
        let _ = write!(line, ",\"version\":{NAV_VERSION},\"input_sha256\":");
        quote_json_str(&mut line, input_sha256.unwrap_or(""));
        line.push_str(",\"target\":");
        quote_json_str(&mut line, target_str);
        line.push_str("}\n");
        w.write_all(line.as_bytes())?;

        // 2. ID-to-descriptor table lines.
        for raw in self.class_ids.iter() {
            let Some(def) = program.get_class_by_id(ClassId(raw)) else {
                continue;
            };
            let Some(desc) = symbols
                .get_type_string(def.ty)
                .and_then(|s| symbols.get_string(s))
            else {
                continue;
            };
            line.clear();
            let _ = write!(line, "{{\"kind\":\"class_id\",\"id\":{raw},\"desc\":");
            quote_json_str(&mut line, desc);
            line.push_str("}\n");
            w.write_all(line.as_bytes())?;
        }
        for raw in self.type_ids.iter() {
            let Some(desc) = symbols
                .get_type_string(TypeId(raw))
                .and_then(|s| symbols.get_string(s))
            else {
                continue;
            };
            line.clear();
            let _ = write!(line, "{{\"kind\":\"type_id\",\"id\":{raw},\"desc\":");
            quote_json_str(&mut line, desc);
            line.push_str("}\n");
            w.write_all(line.as_bytes())?;
        }
        for raw in self.field_ids.iter() {
            let Some(f) = symbols.get_field(FieldId(raw)) else {
                continue;
            };
            let Some(owner) = symbols
                .get_type_string(f.class)
                .and_then(|s| symbols.get_string(s))
            else {
                continue;
            };
            let Some(name) = symbols.get_string(f.name) else {
                continue;
            };
            let Some(desc) = symbols
                .get_type_string(f.ty)
                .and_then(|s| symbols.get_string(s))
            else {
                continue;
            };
            line.clear();
            let _ = write!(line, "{{\"kind\":\"field_id\",\"id\":{raw},\"owner\":");
            quote_json_str(&mut line, owner);
            line.push_str(",\"name\":");
            quote_json_str(&mut line, name);
            line.push_str(",\"desc\":");
            quote_json_str(&mut line, desc);
            line.push_str("}\n");
            w.write_all(line.as_bytes())?;
        }
        for raw in self.method_ids.iter() {
            let Some(m) = symbols.get_method(MethodId(raw)) else {
                continue;
            };
            let Some(owner) = symbols
                .get_type_string(m.class)
                .and_then(|s| symbols.get_string(s))
            else {
                continue;
            };
            let Some(name) = symbols.get_string(m.name) else {
                continue;
            };
            let desc = symbols.proto_descriptor(m.proto);
            line.clear();
            let _ = write!(line, "{{\"kind\":\"method_id\",\"id\":{raw},\"owner\":");
            quote_json_str(&mut line, owner);
            line.push_str(",\"name\":");
            quote_json_str(&mut line, name);
            line.push_str(",\"desc\":");
            quote_json_str(&mut line, &desc);
            line.push_str("}\n");
            w.write_all(line.as_bytes())?;
        }

        // 3. Per-file unit records, stream-copied from the spool file in sorted `path` order.
        self.entries.sort_by(|a, b| a.path.cmp(&b.path));
        let mut copy_buf: Vec<u8> = Vec::new();
        for entry in &self.entries {
            let len = usize::try_from(entry.len)
                .map_err(|_| io::Error::other("nav unit line length overflow"))?;
            copy_buf.resize(len, 0);
            spool_file.seek(SeekFrom::Start(entry.offset))?;
            spool_file.read_exact(&mut copy_buf)?;
            w.write_all(&copy_buf)?;
        }

        w.flush()?;
        drop(spool_file);
        Ok(())
    }
}

/// Indexes the innermost non-empty expression span (`start < end`) for each
/// `(MethodId, CodeUnit)` in `source_map`. Empty or inverted spans (`start >= end`) are ignored.
fn index_expr_spans(source_map: &SourceMap) -> BTreeMap<(MethodId, CodeUnit), (u32, u32)> {
    let mut expr_spans: BTreeMap<(MethodId, CodeUnit), (u32, u32)> = BTreeMap::new();
    for s in &source_map.spans {
        if let SpanId::Expr(p) = s.id {
            if s.start >= s.end {
                continue;
            }
            let len = s.end - s.start;
            expr_spans
                .entry((p.method, p.at))
                .and_modify(|cur| {
                    let cur_len = cur.1.saturating_sub(cur.0);
                    if (len, s.start, s.end) < (cur_len, cur.0, cur.1) {
                        *cur = (s.start, s.end);
                    }
                })
                .or_insert((s.start, s.end));
        }
    }
    expr_spans
}

/// Resolves every `FoldRecord` from `stage_records(plan)` belonging to a method in `methods`
/// against `source_map`'s expression spans (`SpanId::Expr(Provenance { method, at })`),
/// picking the innermost non-empty span (smallest UTF-16 length, tie-broken by `(start, end)`).
fn collect_folds(plan: &Plan, methods: &[&MethodReport], source_map: &SourceMap) -> Vec<NavFold> {
    let Some(run) = StageRun::of(plan).filter(|r| r.ran()) else {
        return Vec::new();
    };
    let mut has_any = false;
    for m in methods {
        if run.record(m.method).is_some_and(|r| !r.folds.is_empty()) {
            has_any = true;
            break;
        }
    }
    if !has_any {
        return Vec::new();
    }
    let expr_spans = index_expr_spans(source_map);
    let mut folds = Vec::new();
    let mut seen_methods: Vec<MethodId> = Vec::with_capacity(methods.len());
    for m in methods {
        seen_methods.push(m.method);
    }
    seen_methods.sort_unstable();
    seen_methods.dedup();
    for method in seen_methods {
        let Some(rec) = run.record(method) else {
            continue;
        };
        for (fold_idx, fold) in rec.folds.iter().enumerate() {
            let span = expr_spans.get(&(method, fold.at)).copied();
            folds.push(NavFold {
                method,
                at: fold.at,
                span,
                fold_idx,
            });
        }
    }
    folds.sort_by_key(|f| {
        (
            f.method.0,
            f.at.0,
            f.span.map(|(s, _)| s),
            f.span.map(|(_, e)| e),
            f.fold_idx,
        )
    });
    folds
}

/// Dense bitset over dense u32 ids (`ClassId`, `TypeId`, `FieldId`, `MethodId`) for O(1)
/// insertion and ascending iteration with minimal memory footprint on large APKs.
struct IdBitSet {
    words: Vec<u64>,
    len: usize,
}

impl IdBitSet {
    fn new(len: usize) -> Self {
        Self {
            words: vec![0u64; len.div_ceil(64)],
            len,
        }
    }

    #[inline]
    fn insert(&mut self, id: u32) {
        let idx = id as usize;
        if idx >= self.len {
            return;
        }
        if let Some(word) = self.words.get_mut(idx / 64) {
            *word |= 1u64 << (idx % 64);
        }
    }

    fn iter(&self) -> impl Iterator<Item = u32> + '_ {
        self.words.iter().enumerate().flat_map(|(wi, &w)| {
            let base = (wi as u32).saturating_mul(64);
            BitIter { word: w, base }
        })
    }
}

struct BitIter {
    word: u64,
    base: u32,
}

impl Iterator for BitIter {
    type Item = u32;

    fn next(&mut self) -> Option<u32> {
        if self.word == 0 {
            return None;
        }
        let tz = self.word.trailing_zeros();
        self.word &= self.word - 1;
        Some(self.base.saturating_add(tz))
    }
}

/// A rename provenance entry for one declared class, field or method of a file.
#[derive(Clone, Copy)]
struct RenameEntry<'a> {
    kind: RenameKind,
    id: u32,
    printed: &'a str,
    original: &'a str,
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum RenameKind {
    Class,
    Field,
    Method,
}

impl RenameKind {
    const fn as_str(self) -> &'static str {
        match self {
            Self::Class => "class",
            Self::Field => "field",
            Self::Method => "method",
        }
    }
}

/// Wire tier name in `nav.jsonl` (`decisions-N1.md` H3).
const fn tier_str(tier: Tier) -> &'static str {
    match tier {
        Tier::Expression => "expr",
        Tier::Statement => "stmt",
        Tier::Listing => "listing",
        Tier::Bytecode => "bytecode",
    }
}

/// Appends `s` as a compact JSON string literal using the exact escaping of `dexrs-json`
/// (ASCII printable `0x20..=0x7e` as-is except `"` and `\`, `\n`/`\r`/`\t` escaped, every other
/// UTF-16 code unit as `\uXXXX`).
fn quote_json_str(out: &mut String, s: &str) {
    out.push('"');
    if s.bytes()
        .all(|b| (0x20..=0x7e).contains(&b) && b != b'"' && b != b'\\')
    {
        out.push_str(s);
    } else {
        for u in s.encode_utf16() {
            match u {
                0x22 => out.push_str("\\\""),
                0x5c => out.push_str("\\\\"),
                0x0a => out.push_str("\\n"),
                0x0d => out.push_str("\\r"),
                0x09 => out.push_str("\\t"),
                0x20..=0x7e => out.push(char::from(u as u8)),
                _ => {
                    let _ = write!(out, "\\u{u:04x}");
                }
            }
        }
    }
    out.push('"');
}

#[cfg(test)]
mod tests {
    use dexrs_ast::{Provenance, SourceSpan};

    use super::*;

    #[test]
    fn quote_json_str_matches_dexrs_json() {
        for sample in [
            "",
            "Lcom/example/Foo;",
            "a\"b\\c\nd\re\tf\u{0001}é😀",
            "hello world",
        ] {
            let mut got = String::new();
            quote_json_str(&mut got, sample);
            assert_eq!(got, dexrs_json::JsonValue::str(sample).to_json());
        }
    }

    #[test]
    fn id_bitset_iterates_in_ascending_order() {
        let mut bs = IdBitSet::new(200);
        bs.insert(130);
        bs.insert(0);
        bs.insert(63);
        bs.insert(64);
        bs.insert(63);
        bs.insert(199);
        bs.insert(200); // out of bounds, ignored
        assert_eq!(bs.iter().collect::<Vec<_>>(), vec![0, 63, 64, 130, 199]);
    }

    #[test]
    fn index_expr_spans_ignores_zero_length_and_inverted_spans() {
        let m = MethodId(7);
        let at_valid = CodeUnit(12);
        let at_empty_only = CodeUnit(24);
        let map = SourceMap {
            spans: vec![
                // Outer valid span
                SourceSpan {
                    start: 10,
                    end: 40,
                    id: SpanId::Expr(Provenance {
                        method: m,
                        at: at_valid,
                    }),
                },
                // Zero-length span for the same site (must NOT beat valid spans)
                SourceSpan {
                    start: 15,
                    end: 15,
                    id: SpanId::Expr(Provenance {
                        method: m,
                        at: at_valid,
                    }),
                },
                // Inverted span for the same site (must NOT beat valid spans)
                SourceSpan {
                    start: 22,
                    end: 18,
                    id: SpanId::Expr(Provenance {
                        method: m,
                        at: at_valid,
                    }),
                },
                // Innermost valid span
                SourceSpan {
                    start: 12,
                    end: 20,
                    id: SpanId::Expr(Provenance {
                        method: m,
                        at: at_valid,
                    }),
                },
                // Lone zero-length span (must produce no entry -> fold span becomes None)
                SourceSpan {
                    start: 50,
                    end: 50,
                    id: SpanId::Expr(Provenance {
                        method: m,
                        at: at_empty_only,
                    }),
                },
            ],
            synthesised: Vec::new(),
            absorbed: Vec::new(),
        };
        let indexed = index_expr_spans(&map);
        assert_eq!(indexed.get(&(m, at_valid)), Some(&(12, 20)));
        assert_eq!(indexed.get(&(m, at_empty_only)), None);
    }
}
