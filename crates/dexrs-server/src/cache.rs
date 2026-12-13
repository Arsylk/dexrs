//! Persistent content-addressed disk cache, immutable blob snapshotting, owned binary DTOs
//! (`.dxu`/`.dxs`), active-process leases, safe materialization, and cross-process LRU eviction
//! (`docs/DAEMON.md` §3.4).

use std::collections::{HashMap, HashSet};
use std::fmt::{self, Write as _};
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read as _, Write as _};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use dexrs_ast::{
    LocalId, LocalNavSpan, MemberKey, NavKind, NavSpan, NavSpans, NavTarget, Provenance, SourceMap,
    SourceSpan, SpanId, Tier,
};
use dexrs_container::Bytes;
use dexrs_decompile::{ClassReport, KotlinUnitOutput, MethodReport};
use dexrs_json::JsonValue;
use dexrs_model::{ClassId, CodeUnit, FieldId, MethodId, TypeId};
use dexrs_plugin::{FoldKind, FoldRoot, WireValue};
use dexrs_verify::{Checked, MethodVerdict, Rejection, Unverified, Verdict};
use sha2::{Digest, Sha256};

/// Cache layout directory version under `<cache_root>/`.
pub const CACHE_LAYOUT_VERSION: &str = "v1";

/// Binary codec format version written into `.dxu` and `.dxs` headers.
pub const CACHE_FORMAT_VERSION: u32 = 2;

/// Magic header for serialized [`CachedUnit`] files (`.dxu`).
pub const DXU_MAGIC: [u8; 4] = *b"DXU1";

/// Magic header for serialized [`CachedSmali`] files (`.dxs`).
pub const DXS_MAGIC: [u8; 4] = *b"DXS1";

/// Default inline-read threshold before snapshotting an input artifact to `blobs/<sha256>.bin`
/// (64 MiB).
pub const DEFAULT_INLINE_LIMIT_BYTES: u64 = 64 * 1024 * 1024;

/// Default total cache size cap enforced by [`DiskCache::evict_lru`] (2 GiB).
pub const DEFAULT_MAX_CACHE_BYTES: u64 = 2 * 1024 * 1024 * 1024;

/// Maximum age of an `.active.<pid>` lease file considered live during cross-process eviction
/// (5 minutes).
pub const ACTIVE_LEASE_TTL: Duration = Duration::from_secs(5 * 60);

/// Maximum decompressed payload size accepted when reading a `.dxu` or `.dxs` file (128 MiB).
const MAX_DECOMPRESSED_BYTES: usize = 128 * 1024 * 1024;

/// Maximum compressed on-disk size accepted when reading a `.dxu` or `.dxs` file (128 MiB + 64 KiB).
const MAX_COMPRESSED_BYTES: usize = MAX_DECOMPRESSED_BYTES + 64 * 1024;

/// Maximum on-disk size accepted when reading `meta.json` (1 MiB).
const MAX_META_BYTES: usize = 1024 * 1024;

/// Initial capacity cap when pre-allocating decoded binary vectors to prevent OOM amplification.
const INITIAL_VEC_CAP: usize = 1024;

/// Minimum encoded byte sizes per element for binary vector bounds checks.
const MIN_STR_BYTES: usize = 4;
const MIN_SOURCE_SPAN_BYTES: usize = 13;
const MIN_ABSORBED_PAIR_BYTES: usize = 10;
const MIN_NAV_SPAN_BYTES: usize = 14;
const MIN_LOCAL_NAV_SPAN_BYTES: usize = 21;
const MIN_METHOD_REPORT_BYTES: usize = 53;
const MIN_CLASS_REPORT_BYTES: usize = 16;
const MIN_METHOD_VERDICT_BYTES: usize = 10;
const MIN_FOLD_BYTES: usize = 19;
const MIN_IMPORT_TARGET_BYTES: usize = 9;
const MIN_SMALI_METHOD_SPAN_BYTES: usize = 12;

/// Header byte length: 4B magic + 4B version + 32B SHA-256 checksum.
const HEADER_LEN: usize = 40;

/// Process-local monotonic counter for unique atomic temporary files.
static TMP_SEQ: AtomicU64 = AtomicU64::new(0);

/// Process-local reference counts for `.active.<pid>` lease files so multiple handles to the
/// same project in one process share a single lease cleanly.
static LEASE_REFCOUNTS: LazyLock<Mutex<HashMap<PathBuf, usize>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

/// Errors returned by [`DiskCache`] operations.
#[derive(Debug)]
#[non_exhaustive]
pub enum CacheError {
    /// Filesystem I/O failure.
    Io {
        /// Path involved in the failed operation.
        path: PathBuf,
        /// Underlying OS error.
        source: io::Error,
    },
    /// Invalid cache key, project identifier, or relative path.
    InvalidPath(String),
    /// A symlink or root-escape attempt was detected during materialization.
    UnsafePath {
        /// Offending path.
        path: PathBuf,
        /// Why it was rejected.
        reason: &'static str,
    },
    /// Failure encoding a cache record or metadata JSON.
    Encode(String),
}

impl fmt::Display for CacheError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io { path, source } => write!(f, "{}: {source}", path.display()),
            Self::InvalidPath(msg) => write!(f, "invalid cache path: {msg}"),
            Self::UnsafePath { path, reason } => {
                write!(f, "unsafe cache path {}: {reason}", path.display())
            }
            Self::Encode(msg) => write!(f, "cache encode error: {msg}"),
        }
    }
}

impl std::error::Error for CacheError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io { source, .. } => Some(source),
            _ => None,
        }
    }
}

/// Resolves the default cache root directory (`docs/DAEMON.md` §3.4):
/// `$DEXRS_CACHE_DIR`, else `$XDG_CACHE_HOME/dexrs`, else `~/.cache/dexrs` (Windows:
/// `%LOCALAPPDATA%\dexrs`).
#[must_use]
pub fn default_cache_root() -> PathBuf {
    if let Ok(dir) = std::env::var("DEXRS_CACHE_DIR") {
        if !dir.is_empty() {
            return PathBuf::from(dir);
        }
    }
    #[cfg(windows)]
    {
        if let Ok(local) = std::env::var("LOCALAPPDATA") {
            if !local.is_empty() {
                return PathBuf::from(local).join("dexrs");
            }
        }
    }
    if let Ok(xdg) = std::env::var("XDG_CACHE_HOME") {
        if !xdg.is_empty() {
            return PathBuf::from(xdg).join("dexrs");
        }
    }
    if let Ok(home) = std::env::var("HOME") {
        if !home.is_empty() {
            return PathBuf::from(home).join(".cache").join("dexrs");
        }
    }
    std::env::temp_dir().join("dexrs-cache")
}

/// Result of [`DiskCache::snapshot_input`]: immutable bytes safe for long-lived borrowing.
#[derive(Debug)]
pub struct SnapshottedInput {
    /// Owned RAM bytes (when `<= inline_limit_bytes`) or read-only mapping over the immutable
    /// content-addressed blob (never over the live user input path).
    pub bytes: Bytes,
    /// Raw SHA-256 digest of the snapshotted input.
    pub sha256: [u8; 32],
    /// Lowercase 64-character hexadecimal SHA-256 digest.
    pub sha256_hex: String,
    /// Exact byte length of the snapshotted input.
    pub len: u64,
    /// Path to `blobs/<sha256>.bin` when snapshotted to disk, or `None` when read inline.
    pub blob_path: Option<PathBuf>,
}

/// Persisted `meta.json` record for a cached project directory.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProjectMeta {
    /// Content-derived project identifier (`16`-hex prefix).
    pub project_id: String,
    /// Canonical input path recorded when the project was opened.
    pub input_path: String,
    /// Hex SHA-256 of the project's input.
    pub input_sha256: String,
    /// `dexrs` package version that wrote the metadata.
    pub tool_version: String,
    /// Target language (`"java"` or `"kotlin"`).
    pub target: String,
    /// Last-used UNIX timestamp in seconds.
    pub last_used_unix: u64,
}

/// Extended [`ProjectSpec`](crate::ProjectSpec) options persisted inside `meta.json` alongside
/// [`ProjectMeta`] with backwards-compatible defaults when reading legacy `meta.json` files.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ProjectSpecMeta {
    /// Disable readability tidy passes (`--no-tidy`).
    pub no_tidy: bool,
    /// Rename short/long obfuscated identifiers (`--rename-short`).
    pub rename_short: bool,
    /// Send composable units to Java (`--compose-plain`).
    pub compose_plain: bool,
    /// Optional explicit verifier mode (`"off"`, `"report"`, `"enforce"`).
    pub verify: Option<String>,
    /// Enabled plugin identifiers.
    pub plugins: Vec<String>,
    /// Plugin `-P` option pairs (`(key, value)`).
    pub plugin_options: Vec<(String, String)>,
    /// Additional Kotlin library classpath JAR paths.
    pub kotlin_libraries: Vec<String>,
    /// Optional original APK/DEX path paired with an existing export directory.
    pub export_input_path: Option<String>,
    /// Optional explicit `.dexrs-project.json` sidecar file path.
    pub project_file: Option<String>,
}

impl ProjectSpecMeta {
    /// Decodes extended options from a `meta.json` object, falling back to defaults for any
    /// missing field so legacy `meta.json` files remain readable.
    #[must_use]
    pub fn from_json(value: &JsonValue) -> Self {
        let plugins = value
            .get("plugins")
            .map(|v| {
                v.items()
                    .iter()
                    .filter_map(JsonValue::as_string)
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        let plugin_options = value
            .get("plugin_options")
            .map(|v| {
                v.items()
                    .iter()
                    .filter_map(|pair| {
                        let items = pair.items();
                        let k = items.first()?.as_string()?;
                        let val = items.get(1)?.as_string()?;
                        Some((k, val))
                    })
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        let kotlin_libraries = value
            .get("kotlin_libraries")
            .map(|v| {
                v.items()
                    .iter()
                    .filter_map(JsonValue::as_string)
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        Self {
            no_tidy: value
                .get("no_tidy")
                .and_then(JsonValue::as_bool)
                .unwrap_or(false),
            rename_short: value
                .get("rename_short")
                .and_then(JsonValue::as_bool)
                .unwrap_or(false),
            compose_plain: value
                .get("compose_plain")
                .and_then(JsonValue::as_bool)
                .unwrap_or(false),
            verify: value.get("verify").and_then(JsonValue::as_string),
            plugins,
            plugin_options,
            kotlin_libraries,
            export_input_path: value
                .get("export_input_path")
                .and_then(JsonValue::as_string),
            project_file: value.get("project_file").and_then(JsonValue::as_string),
        }
    }
}

impl ProjectMeta {
    /// Encodes metadata to JSON.
    #[must_use]
    pub fn to_json(&self) -> JsonValue {
        JsonValue::object([
            ("project_id", JsonValue::str(&self.project_id)),
            ("input_path", JsonValue::str(&self.input_path)),
            ("input_sha256", JsonValue::str(&self.input_sha256)),
            ("tool_version", JsonValue::str(&self.tool_version)),
            ("target", JsonValue::str(&self.target)),
            (
                "last_used_unix",
                JsonValue::Number(self.last_used_unix.to_string()),
            ),
        ])
    }

    /// Encodes metadata together with extended [`ProjectSpecMeta`] options into a single flat
    /// `meta.json` object.
    #[must_use]
    pub fn to_json_with_spec(&self, spec: &ProjectSpecMeta) -> JsonValue {
        let mut fields: Vec<(&str, JsonValue)> = vec![
            ("project_id", JsonValue::str(&self.project_id)),
            ("input_path", JsonValue::str(&self.input_path)),
            ("input_sha256", JsonValue::str(&self.input_sha256)),
            ("tool_version", JsonValue::str(&self.tool_version)),
            ("target", JsonValue::str(&self.target)),
            (
                "last_used_unix",
                JsonValue::Number(self.last_used_unix.to_string()),
            ),
            ("no_tidy", JsonValue::Bool(spec.no_tidy)),
            ("rename_short", JsonValue::Bool(spec.rename_short)),
            ("compose_plain", JsonValue::Bool(spec.compose_plain)),
            (
                "verify",
                spec.verify
                    .as_deref()
                    .map_or(JsonValue::Null, JsonValue::str),
            ),
            ("plugins", JsonValue::strs(&spec.plugins)),
            (
                "plugin_options",
                JsonValue::Array(
                    spec.plugin_options
                        .iter()
                        .map(|(k, v)| JsonValue::Array(vec![JsonValue::str(k), JsonValue::str(v)]))
                        .collect(),
                ),
            ),
            ("kotlin_libraries", JsonValue::strs(&spec.kotlin_libraries)),
            (
                "export_input_path",
                spec.export_input_path
                    .as_deref()
                    .map_or(JsonValue::Null, JsonValue::str),
            ),
            (
                "project_file",
                spec.project_file
                    .as_deref()
                    .map_or(JsonValue::Null, JsonValue::str),
            ),
        ];
        // Keep field ordering deterministic.
        let _ = &mut fields;
        JsonValue::object(fields)
    }

    /// Decodes metadata from JSON; returns `None` if malformed.
    #[must_use]
    pub fn from_json(value: &JsonValue) -> Option<Self> {
        Some(Self {
            project_id: value.get("project_id")?.as_string()?,
            input_path: value.get("input_path")?.as_string()?,
            input_sha256: value.get("input_sha256")?.as_string()?,
            tool_version: value.get("tool_version")?.as_string()?,
            target: value
                .get("target")
                .and_then(JsonValue::as_string)
                .unwrap_or_else(|| "java".to_owned()),
            last_used_unix: value.get("last_used_unix")?.as_u64()?,
        })
    }
}

/// Owned DTO counterpart to [`dexrs_decompile::MethodReport`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CachedMethodReport {
    /// The method identifier.
    pub method: MethodId,
    /// Its declaring class.
    pub class: ClassId,
    /// Method descriptor (`Lcom/x/Y;->m(I)V`).
    pub name: Box<str>,
    /// Printed decompilation tier.
    pub tier: Tier,
    /// Fallback reasons in first-occurrence order.
    pub reasons: Vec<Box<str>>,
    /// Failure details corresponding to `reasons`.
    pub details: Vec<Box<str>>,
    /// Names of idiom passes that modified the method.
    pub passes: Vec<Box<str>>,
    /// Whether the method has a code item.
    pub has_code: bool,
    /// Whether `ACC_SYNTHETIC` is set.
    pub synthetic: bool,
    /// Whether `ACC_BRIDGE` is set.
    pub bridge: bool,
    /// Hide reason if a pass hid the method.
    pub hidden: Option<Box<str>>,
    /// Whether type inference left any `Bottom`.
    pub bottom: bool,
    /// Whether `force_fallback` targeted this method.
    pub forced: bool,
    /// Whether this constructor was hollowed by a packer.
    pub hollowed: bool,
    /// IR stage deobfuscation outcome (`cleaned`, `unchanged`, refusal reason, or `None`).
    pub deobf: Option<Box<str>>,
    /// Ignored generic signatures and reasons.
    pub ignored_signatures: Vec<Box<str>>,
    /// Per-method time in microseconds.
    pub time_us: u64,
    /// Unit-shared time share in microseconds.
    pub shared_us: u64,
}

impl From<&MethodReport> for CachedMethodReport {
    fn from(m: &MethodReport) -> Self {
        Self {
            method: m.method,
            class: m.class,
            name: m.name.as_str().into(),
            tier: m.tier,
            reasons: m.reasons.iter().map(|s| s.as_str().into()).collect(),
            details: m.details.iter().map(|s| s.as_str().into()).collect(),
            passes: m.passes.iter().map(|&s| s.into()).collect(),
            has_code: m.has_code,
            synthetic: m.synthetic,
            bridge: m.bridge,
            hidden: m.hidden.as_deref().map(Into::into),
            bottom: m.bottom,
            forced: m.forced,
            hollowed: m.hollowed,
            deobf: m.deobf.clone(),
            ignored_signatures: m
                .ignored_signatures
                .iter()
                .map(|s| s.as_str().into())
                .collect(),
            time_us: u64::try_from(m.time.as_micros()).unwrap_or(u64::MAX),
            shared_us: u64::try_from(m.shared.as_micros()).unwrap_or(u64::MAX),
        }
    }
}

/// Owned DTO counterpart to [`dexrs_decompile::ClassReport`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CachedClassReport {
    /// The class identifier.
    pub class: ClassId,
    /// Binary dotted class name.
    pub name: Box<str>,
    /// Class-level fallback kind (`enum`, `record`), if any.
    pub fallback: Option<Box<str>>,
    /// Fallback member ordering source, if any.
    pub fallback_order: Option<Box<str>>,
    /// Hide reason if a pass hid the class.
    pub hidden: Option<Box<str>>,
    /// Whether dex-rs synthesised a constructor for this class.
    pub synthesised_constructor: bool,
    /// Ignored generic signatures and reasons.
    pub ignored_signatures: Vec<Box<str>>,
}

impl From<&ClassReport> for CachedClassReport {
    fn from(c: &ClassReport) -> Self {
        Self {
            class: c.class,
            name: c.name.as_str().into(),
            fallback: c.fallback.map(Into::into),
            fallback_order: c.fallback_order.map(Into::into),
            hidden: c.hidden.as_deref().map(Into::into),
            synthesised_constructor: c.synthesised_constructor,
            ignored_signatures: c
                .ignored_signatures
                .iter()
                .map(|s| s.as_str().into())
                .collect(),
        }
    }
}

/// Owned DTO counterpart to [`dexrs_verify::MethodVerdict`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CachedMethodVerdict {
    /// Checked method identifier.
    pub method: MethodId,
    /// Whether the method was printed, absorbed, or regenerated.
    pub checked: Checked,
    /// Verifier outcome.
    pub verdict: Verdict,
    /// Names of passes that changed the method.
    pub passes: Vec<Box<str>>,
}

impl From<&MethodVerdict> for CachedMethodVerdict {
    fn from(v: &MethodVerdict) -> Self {
        Self {
            method: v.method,
            checked: v.checked,
            verdict: v.verdict.clone(),
            passes: v.passes.iter().map(|&s| s.into()).collect(),
        }
    }
}

/// Owned DTO for one deobfuscation fold record and its resolved UTF-16 span in the printed file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CachedFold {
    /// Method holding the folded instruction.
    pub method: MethodId,
    /// Instruction code-unit offset.
    pub at: CodeUnit,
    /// Fold category.
    pub kind: FoldKind,
    /// Folded constant value, if any.
    pub value: Option<WireValue>,
    /// Root computation that produced the fold.
    pub root: FoldRoot,
    /// Optional assumption or pipeline provenance string.
    pub assumption: Option<Box<str>>,
    /// Resolved half-open UTF-16 span `[start, end)` in the printed text, if present.
    pub span: Option<(u32, u32)>,
}

/// Owned DTO for a local-variable or parameter navigation span (`docs/DAEMON.md` §2).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct CachedLocalNavSpan {
    /// Start UTF-16 code unit in the printed file.
    pub start: u32,
    /// Exclusive end UTF-16 code unit in the printed file.
    pub end: u32,
    /// Enclosing method identifier.
    pub method: MethodId,
    /// Local slot identifier inside the method body.
    pub local: LocalId,
    /// Whether this span is the variable's declaration site.
    pub is_decl: bool,
    /// Whether this local is a method parameter.
    pub is_param: bool,
    /// Zero-based parameter index when `is_param` is true.
    pub param_index: Option<u16>,
    /// Defining instruction code unit when known.
    pub def_at: Option<CodeUnit>,
    /// Inferred or declared JVM type when known.
    pub ty: Option<TypeId>,
}

impl From<&LocalNavSpan> for CachedLocalNavSpan {
    fn from(s: &LocalNavSpan) -> Self {
        Self {
            start: s.start,
            end: s.end,
            method: s.method,
            local: s.local,
            is_decl: s.is_decl,
            is_param: s.is_param,
            param_index: s.param_index,
            def_at: s.def_at,
            ty: s.ty,
        }
    }
}

impl From<CachedLocalNavSpan> for LocalNavSpan {
    fn from(s: CachedLocalNavSpan) -> Self {
        Self {
            start: s.start,
            end: s.end,
            method: s.method,
            local: s.local,
            is_decl: s.is_decl,
            is_param: s.is_param,
            param_index: s.param_index,
            def_at: s.def_at,
            ty: s.ty,
        }
    }
}

/// Owned DTO carrying Kotlin file-group assembly parts (`KotlinUnitOutput` + `facade_simple`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CachedKotlinParts {
    /// File annotations (`@file:JvmName`, `@file:JvmMultifileClass`).
    pub file_annotations: Vec<Box<str>>,
    /// Dotted unescaped package, empty for the root package.
    pub package: Box<str>,
    /// Printed import paths without `import `.
    pub imports: Vec<Box<str>>,
    /// Declarations body text.
    pub body: Box<str>,
    /// Source map relative to `body`.
    pub body_source_map: SourceMap,
    /// Simple names printed qualified.
    pub qualified: Vec<Box<str>>,
    /// Identifier navigation spans relative to `body`.
    pub body_nav: Option<NavSpans>,
    /// Resolved navigation targets for `imports`.
    pub import_targets: Vec<(Box<str>, NavTarget)>,
    /// Local variable and parameter navigation spans relative to `body`.
    pub body_local_nav: Option<Vec<CachedLocalNavSpan>>,
    /// Optional file-facade simple name (for merged Kotlin file groups).
    pub facade_simple: Option<Box<str>>,
}

impl CachedKotlinParts {
    /// Converts a [`KotlinUnitOutput`] and optional facade simple name into owned cache form.
    #[must_use]
    pub fn from_output(out: &KotlinUnitOutput, facade_simple: Option<&str>) -> Self {
        Self {
            file_annotations: out
                .file_annotations
                .iter()
                .map(|s| s.as_str().into())
                .collect(),
            package: out.package.as_str().into(),
            imports: out.imports.iter().map(|s| s.as_str().into()).collect(),
            body: out.body.as_str().into(),
            body_source_map: out.body_source_map.clone(),
            qualified: out.qualified.iter().map(|s| s.as_str().into()).collect(),
            body_nav: out.body_nav.clone(),
            import_targets: out
                .import_targets
                .iter()
                .map(|(s, t)| (s.as_str().into(), *t))
                .collect(),
            body_local_nav: out
                .body_local_nav
                .as_ref()
                .map(|v| v.iter().map(CachedLocalNavSpan::from).collect()),
            facade_simple: facade_simple.map(Into::into),
        }
    }

    /// Reconstructs a [`KotlinUnitOutput`] from these cached parts.
    #[must_use]
    pub fn to_output(&self) -> KotlinUnitOutput {
        KotlinUnitOutput {
            file_annotations: self
                .file_annotations
                .iter()
                .map(ToString::to_string)
                .collect(),
            package: self.package.to_string(),
            imports: self.imports.iter().map(ToString::to_string).collect(),
            body: self.body.to_string(),
            body_source_map: self.body_source_map.clone(),
            qualified: self.qualified.iter().map(ToString::to_string).collect(),
            body_nav: self.body_nav.clone(),
            import_targets: self
                .import_targets
                .iter()
                .map(|(s, t)| (s.to_string(), *t))
                .collect(),
            body_local_nav: self
                .body_local_nav
                .as_ref()
                .map(|v| v.iter().copied().map(LocalNavSpan::from).collect()),
        }
    }
}

/// Owned, disk-cacheable decompilation result for one unit (`.dxu` payload).
///
/// Intentionally excludes `UnitAst` and uses only owned strings/collections.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CachedUnit {
    /// Unit identifier index.
    pub unit_id: u32,
    /// Top-level class of the unit.
    pub top_class: ClassId,
    /// Printed Java or Kotlin source text.
    pub text: Box<str>,
    /// UTF-16 source map.
    pub source_map: SourceMap,
    /// Identifier navigation spans.
    pub nav: NavSpans,
    /// Local-variable and parameter navigation spans.
    pub local_nav: Vec<CachedLocalNavSpan>,
    /// Per-method decompilation reports.
    pub methods: Vec<CachedMethodReport>,
    /// Per-class decompilation reports.
    pub classes: Vec<CachedClassReport>,
    /// Re-lowering verifier verdicts, if verification ran.
    pub verdicts: Vec<CachedMethodVerdict>,
    /// Deobfuscation fold records resolved to spans in `text`.
    pub folds: Vec<CachedFold>,
    /// Optional Kotlin file-group assembly parts.
    pub kotlin: Option<CachedKotlinParts>,
}

/// Owned, disk-cacheable smali disassembly of one class (`.dxs` payload).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CachedSmali {
    /// Disassembled class identifier.
    pub class_id: ClassId,
    /// Full smali listing with `# @0x<hex>` offsets.
    pub text: Box<str>,
    /// Per-method byte-range index `(method_id, start_byte, end_byte)` within `text`.
    pub method_spans: Vec<(MethodId, u32, u32)>,
}

/// Active-process lease guard holding `<project_dir>/.active.<pid>` until dropped.
#[derive(Debug)]
pub struct ProjectLease {
    lease_path: PathBuf,
}

impl ProjectLease {
    /// Path of the `.active.<pid>` lease file.
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.lease_path
    }

    /// Refreshes the lease file's modification timestamp so concurrent LRU eviction keeps this
    /// project protected.
    pub fn refresh(&self) -> Result<(), CacheError> {
        let now = SystemTime::now();
        let file = OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(false)
            .open(&self.lease_path)
            .map_err(|source| CacheError::Io {
                path: self.lease_path.clone(),
                source,
            })?;
        file.set_modified(now).map_err(|source| CacheError::Io {
            path: self.lease_path.clone(),
            source,
        })
    }
}

impl Drop for ProjectLease {
    fn drop(&mut self) {
        let mut map = LEASE_REFCOUNTS
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let remove = match map.get_mut(&self.lease_path) {
            Some(count) if *count > 1 => {
                *count -= 1;
                false
            }
            Some(_) => {
                map.remove(&self.lease_path);
                true
            }
            None => true,
        };
        if remove {
            let _ = fs::remove_file(&self.lease_path);
        }
    }
}

/// Summary reported by [`DiskCache::evict_lru`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct EvictionStats {
    /// Total cache size in bytes observed before eviction.
    pub total_bytes_before: u64,
    /// Total cache size in bytes remaining after eviction.
    pub total_bytes_after: u64,
    /// Number of cache files deleted.
    pub files_removed: u64,
    /// Total bytes reclaimed.
    pub bytes_reclaimed: u64,
    /// Number of projects skipped because they held a live `.active.*` lease.
    pub active_projects_skipped: u64,
}

/// Persistent content-addressed disk cache rooted at `<cache_root>/v1/`.
#[derive(Clone, Debug)]
pub struct DiskCache {
    root: PathBuf,
    v1_root: PathBuf,
    lease_ttl: Duration,
}

impl DiskCache {
    /// Creates a [`DiskCache`] rooted at `cache_root` (storing data under `<cache_root>/v1/`).
    #[must_use]
    pub fn new(cache_root: impl Into<PathBuf>) -> Self {
        let root = cache_root.into();
        let v1_root = root.join(CACHE_LAYOUT_VERSION);
        Self {
            root,
            v1_root,
            lease_ttl: ACTIVE_LEASE_TTL,
        }
    }

    /// Configures the `.active.<pid>` lease TTL (useful for deterministic eviction tests).
    #[must_use]
    pub const fn with_lease_ttl(mut self, lease_ttl: Duration) -> Self {
        self.lease_ttl = lease_ttl;
        self
    }

    /// Returns the base cache root directory.
    #[must_use]
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Returns the `<cache_root>/v1` versioned root directory.
    #[must_use]
    pub fn v1_root(&self) -> &Path {
        &self.v1_root
    }

    /// Returns `<cache_root>/v1/blobs`.
    #[must_use]
    pub fn blobs_dir(&self) -> PathBuf {
        self.v1_root.join("blobs")
    }

    /// Returns `<cache_root>/v1/projects`.
    #[must_use]
    pub fn projects_dir(&self) -> PathBuf {
        self.v1_root.join("projects")
    }

    /// Returns `<cache_root>/v1/projects/<project_id>` after validating `project_id`.
    pub fn project_dir(&self, project_id: &str) -> Result<PathBuf, CacheError> {
        validate_key_segment(project_id, "project_id")?;
        Ok(self.projects_dir().join(project_id))
    }

    /// Returns `<cache_root>/v1/projects/<project_id>/src`.
    pub fn project_src_dir(&self, project_id: &str) -> Result<PathBuf, CacheError> {
        Ok(self.project_dir(project_id)?.join("src"))
    }

    /// Returns `<cache_root>/v1/projects/<project_id>/edits.json` (read-only input-dir fallback).
    pub fn project_edits_fallback_path(&self, project_id: &str) -> Result<PathBuf, CacheError> {
        Ok(self.project_dir(project_id)?.join("edits.json"))
    }

    /// Snapshots an input artifact safely without ever memory-mapping a live user-writable path
    /// (`docs/DAEMON.md` §1 rule 4, §3.1).
    ///
    /// - Files with size `<= inline_limit_bytes` are read directly into an owned `Vec<u8>`.
    /// - Larger files are stream-copied and hashed once into `<cache_root>/v1/blobs/<sha256>.bin`
    ///   via atomic write-rename and opened via [`Bytes::open`] over that immutable blob.
    pub fn snapshot_input(
        &self,
        path: &Path,
        inline_limit_bytes: u64,
    ) -> Result<SnapshottedInput, CacheError> {
        let io_err = |source: io::Error| CacheError::Io {
            path: path.to_path_buf(),
            source,
        };
        let not_regular = || {
            io_err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "not a regular file",
            ))
        };
        if !fs::metadata(path).map_err(io_err)?.is_file() {
            return Err(not_regular());
        }
        let mut file = File::open(path).map_err(io_err)?;
        let meta = file.metadata().map_err(io_err)?;
        if !meta.is_file() {
            return Err(not_regular());
        }

        if meta.len() <= inline_limit_bytes {
            let mut buf = Vec::new();
            let cap = usize::try_from(meta.len()).unwrap_or(usize::MAX);
            buf.try_reserve_exact(cap).map_err(|_| {
                io_err(io::Error::new(
                    io::ErrorKind::OutOfMemory,
                    "input file does not fit in memory",
                ))
            })?;
            file.read_to_end(&mut buf).map_err(io_err)?;
            let sha256: [u8; 32] = Sha256::digest(&buf).into();
            let sha256_hex = hex_digest(&sha256);
            let len = buf.len() as u64;
            return Ok(SnapshottedInput {
                bytes: Bytes::from_vec(buf),
                sha256,
                sha256_hex,
                len,
                blob_path: None,
            });
        }

        // Stream-copy into an immutable content-addressed blob under v1/blobs/.
        let blobs_dir = self.blobs_dir();
        reject_symlink(&self.v1_root)?;
        reject_symlink(&blobs_dir)?;
        fs::create_dir_all(&blobs_dir).map_err(|source| CacheError::Io {
            path: blobs_dir.clone(),
            source,
        })?;
        reject_symlink(&blobs_dir)?;
        let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let tmp_path = blobs_dir.join(format!(".blob.tmp.{}.{seq}", std::process::id()));
        let mut tmp = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&tmp_path)
            .map_err(|source| CacheError::Io {
                path: tmp_path.clone(),
                source,
            })?;

        let mut hasher = Sha256::new();
        let mut chunk = vec![0u8; 256 * 1024];
        let mut total_len = 0u64;
        let copy_res = (|| -> io::Result<()> {
            loop {
                let n = file.read(&mut chunk)?;
                if n == 0 {
                    break;
                }
                let slice = chunk.get(..n).unwrap_or(&[]);
                hasher.update(slice);
                tmp.write_all(slice)?;
                total_len = total_len.saturating_add(n as u64);
            }
            tmp.sync_all()?;
            Ok(())
        })();

        drop(tmp);
        if let Err(source) = copy_res {
            let _ = fs::remove_file(&tmp_path);
            return Err(CacheError::Io {
                path: tmp_path,
                source,
            });
        }

        let sha256: [u8; 32] = hasher.finalize().into();
        let sha256_hex = hex_digest(&sha256);
        let blob_path = blobs_dir.join(format!("{sha256_hex}.bin"));

        if let Err(e) = reject_symlink(&blob_path) {
            let _ = fs::remove_file(&tmp_path);
            return Err(e);
        }
        let existing_valid = match fs::symlink_metadata(&blob_path) {
            Ok(m) if !m.file_type().is_symlink() && m.is_file() && m.len() == total_len => true,
            Ok(_) => false,
            Err(e) if e.kind() == io::ErrorKind::NotFound => false,
            Err(source) => {
                let _ = fs::remove_file(&tmp_path);
                return Err(CacheError::Io {
                    path: blob_path,
                    source,
                });
            }
        };

        if existing_valid {
            let _ = fs::remove_file(&tmp_path);
        } else if let Err(source) = fs::rename(&tmp_path, &blob_path) {
            let _ = fs::remove_file(&tmp_path);
            let ok_after_race = fs::symlink_metadata(&blob_path)
                .is_ok_and(|m| !m.file_type().is_symlink() && m.is_file() && m.len() == total_len);
            if !ok_after_race {
                return Err(CacheError::Io {
                    path: blob_path,
                    source,
                });
            }
        }

        let bytes = Bytes::open(&blob_path).map_err(|e| CacheError::Io {
            path: blob_path.clone(),
            source: io::Error::other(e.to_string()),
        })?;

        Ok(SnapshottedInput {
            bytes,
            sha256,
            sha256_hex,
            len: total_len,
            blob_path: Some(blob_path),
        })
    }

    /// Acquires (or increments the process-local refcount for) `<project_dir>/.active.<pid>`.
    pub fn acquire_lease(&self, project_id: &str) -> Result<ProjectLease, CacheError> {
        let proj_dir = self.project_dir(project_id)?;
        fs::create_dir_all(&proj_dir).map_err(|source| CacheError::Io {
            path: proj_dir.clone(),
            source,
        })?;
        let canonical_proj = fs::canonicalize(&proj_dir).unwrap_or(proj_dir);
        let lease_path = canonical_proj.join(format!(".active.{}", std::process::id()));
        let mut map = LEASE_REFCOUNTS
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut file = OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .open(&lease_path)
            .map_err(|source| CacheError::Io {
                path: lease_path.clone(),
                source,
            })?;
        let _ = writeln!(file, "pid={}\nunix={}", std::process::id(), now_unix_secs());
        let _ = file.flush();
        let entry = map.entry(lease_path.clone()).or_insert(0);
        *entry = entry.saturating_add(1);
        Ok(ProjectLease { lease_path })
    }

    /// Atomically writes `meta.json` for `project_id`.
    pub fn write_project_meta(
        &self,
        project_id: &str,
        meta: &ProjectMeta,
    ) -> Result<(), CacheError> {
        let proj_dir = self.project_dir(project_id)?;
        let path = proj_dir.join("meta.json");
        let text = meta.to_json().to_pretty();
        write_atomic(&path, text.as_bytes(), false)
    }

    /// Atomically writes `meta.json` for `project_id` including full [`ProjectSpecMeta`] options.
    pub fn write_project_meta_with_spec(
        &self,
        project_id: &str,
        meta: &ProjectMeta,
        spec: &ProjectSpecMeta,
    ) -> Result<(), CacheError> {
        let proj_dir = self.project_dir(project_id)?;
        let path = proj_dir.join("meta.json");
        let text = meta.to_json_with_spec(spec).to_pretty();
        write_atomic(&path, text.as_bytes(), false)
    }

    /// Reads `meta.json` for `project_id`, returning `Ok(None)` if missing or corrupted.
    pub fn read_project_meta(&self, project_id: &str) -> Result<Option<ProjectMeta>, CacheError> {
        Ok(self
            .read_project_meta_with_spec(project_id)?
            .map(|(meta, _)| meta))
    }

    /// Reads `meta.json` for `project_id` together with [`ProjectSpecMeta`] (using
    /// backwards-compatible defaults when reading legacy `meta.json` files), returning
    /// `Ok(None)` if missing or corrupted.
    pub fn read_project_meta_with_spec(
        &self,
        project_id: &str,
    ) -> Result<Option<(ProjectMeta, ProjectSpecMeta)>, CacheError> {
        let proj_dir = self.project_dir(project_id)?;
        let path = proj_dir.join("meta.json");
        let Some(bytes) = read_bounded_regular_file(&path, MAX_META_BYTES)? else {
            return Ok(None);
        };
        let Ok(text) = std::str::from_utf8(&bytes) else {
            return Ok(None);
        };
        let Ok(val) = JsonValue::parse(text) else {
            return Ok(None);
        };
        let Some(meta) = ProjectMeta::from_json(&val) else {
            return Ok(None);
        };
        let spec = ProjectSpecMeta::from_json(&val);
        Ok(Some((meta, spec)))
    }

    /// Atomically writes a compressed [`CachedUnit`] to `projects/<project_id>/units/<unit_key>.dxu`.
    pub fn write_unit(
        &self,
        project_id: &str,
        unit_key: &str,
        unit: &CachedUnit,
    ) -> Result<PathBuf, CacheError> {
        validate_key_segment(unit_key, "unit_key")?;
        let path = self
            .project_dir(project_id)?
            .join("units")
            .join(format!("{unit_key}.dxu"));
        let mut raw = BinWriter::new();
        encode_cached_unit(&mut raw, unit)?;
        let framed = wrap_compressed_frame(DXU_MAGIC, &raw.buf);
        write_atomic(&path, &framed, false)?;
        Ok(path)
    }

    /// Reads and validates a [`CachedUnit`] from `projects/<project_id>/units/<unit_key>.dxu`.
    ///
    /// Returns `Ok(None)` on cache miss, truncation, checksum mismatch, decompression error,
    /// unsupported format version, or corrupted binary payload (never panics or errors).
    pub fn read_unit(
        &self,
        project_id: &str,
        unit_key: &str,
    ) -> Result<Option<CachedUnit>, CacheError> {
        validate_key_segment(unit_key, "unit_key")?;
        let path = self
            .project_dir(project_id)?
            .join("units")
            .join(format!("{unit_key}.dxu"));
        let Ok(Some(bytes)) = read_bounded_regular_file(&path, MAX_COMPRESSED_BYTES) else {
            return Ok(None);
        };
        let Some(raw) = unwrap_compressed_frame(DXU_MAGIC, &bytes) else {
            return Ok(None);
        };
        let mut reader = BinReader::new(&raw);
        let Some(unit) = decode_cached_unit(&mut reader) else {
            return Ok(None);
        };
        if !reader.is_eof() {
            return Ok(None);
        }
        Ok(Some(unit))
    }

    /// Atomically writes a compressed [`CachedSmali`] to `projects/<project_id>/smali/<class_key>.dxs`.
    pub fn write_smali(
        &self,
        project_id: &str,
        class_key: &str,
        smali: &CachedSmali,
    ) -> Result<PathBuf, CacheError> {
        validate_key_segment(class_key, "class_key")?;
        let path = self
            .project_dir(project_id)?
            .join("smali")
            .join(format!("{class_key}.dxs"));
        let mut raw = BinWriter::new();
        encode_cached_smali(&mut raw, smali)?;
        let framed = wrap_compressed_frame(DXS_MAGIC, &raw.buf);
        write_atomic(&path, &framed, false)?;
        Ok(path)
    }

    /// Reads and validates a [`CachedSmali`] from `projects/<project_id>/smali/<class_key>.dxs`.
    ///
    /// Returns `Ok(None)` on cache miss or any corruption/truncation.
    pub fn read_smali(
        &self,
        project_id: &str,
        class_key: &str,
    ) -> Result<Option<CachedSmali>, CacheError> {
        validate_key_segment(class_key, "class_key")?;
        let path = self
            .project_dir(project_id)?
            .join("smali")
            .join(format!("{class_key}.dxs"));
        let Ok(Some(bytes)) = read_bounded_regular_file(&path, MAX_COMPRESSED_BYTES) else {
            return Ok(None);
        };
        let Some(raw) = unwrap_compressed_frame(DXS_MAGIC, &bytes) else {
            return Ok(None);
        };
        let mut reader = BinReader::new(&raw);
        let Some(smali) = decode_cached_smali(&mut reader) else {
            return Ok(None);
        };
        if !reader.is_eof() {
            return Ok(None);
        }
        Ok(Some(smali))
    }

    /// Atomically materializes `content` at `<cache_root>/v1/projects/<project_id>/src/<rel_path>`
    /// (`0600` on Unix, normal writable on Windows).
    ///
    /// Refuses traversal segments, symlinks along any path component or at the target file,
    /// and verifies canonical containment inside `<project_dir>/src`.
    pub fn materialize_file(
        &self,
        project_id: &str,
        rel_path: &str,
        content: &[u8],
    ) -> Result<PathBuf, CacheError> {
        let projects_dir = self.projects_dir();
        let proj_dir = self.project_dir(project_id)?;
        let src_root = self.project_src_dir(project_id)?;

        fs::create_dir_all(&self.root).map_err(|source| CacheError::Io {
            path: self.root.clone(),
            source,
        })?;
        let canonical_root = fs::canonicalize(&self.root).map_err(|source| CacheError::Io {
            path: self.root.clone(),
            source,
        })?;

        for ancestor in [&self.v1_root, &projects_dir, &proj_dir, &src_root] {
            reject_symlink(ancestor)?;
            ensure_real_dir(ancestor)?;
        }

        let canonical_src = fs::canonicalize(&src_root).map_err(|source| CacheError::Io {
            path: src_root.clone(),
            source,
        })?;
        if !canonical_src.starts_with(&canonical_root) {
            return Err(CacheError::UnsafePath {
                path: src_root,
                reason: "canonical src root escapes cache root",
            });
        }

        let segments = validate_materialize_rel_path(rel_path)?;
        let mut current = src_root;
        let last_idx = segments.len().saturating_sub(1);

        for (i, seg) in segments.iter().enumerate() {
            current.push(seg);
            if i < last_idx {
                ensure_real_dir(&current)?;
            }
        }

        // Verify canonical containment of parent directory inside canonical_src.
        let parent = current.parent().ok_or_else(|| {
            CacheError::InvalidPath("materialized path has no parent directory".to_owned())
        })?;
        let canonical_parent = fs::canonicalize(parent).map_err(|source| CacheError::Io {
            path: parent.to_path_buf(),
            source,
        })?;
        if !canonical_parent.starts_with(&canonical_src) {
            return Err(CacheError::UnsafePath {
                path: current,
                reason: "canonical parent escapes cache src root",
            });
        }

        // Refuse overwriting a symlink at destination.
        reject_symlink(&current)?;

        write_atomic(&current, content, true)?;
        Ok(current)
    }

    /// Runs cross-process-safe LRU eviction across `<cache_root>/v1/` until total size is at or
    /// below `max_cache_bytes` (`docs/DAEMON.md` §3.4).
    ///
    /// - Skips any project holding a live `.active.<pid>` lease (`mtime < lease_ttl`).
    /// - Evicts `units/` and `smali/` files (oldest first) before `src/` files, and `src/`
    ///   before unreferenced `blobs/` / `meta.json`.
    /// - Tolerates concurrent `NotFound` / `PermissionDenied` from peer processes.
    pub fn evict_lru(&self, max_cache_bytes: u64) -> Result<EvictionStats, CacheError> {
        let mut stats = EvictionStats::default();
        if !is_real_dir(&self.v1_root) {
            return Ok(stats);
        }

        let now = SystemTime::now();
        let mut active_blob_shas: HashSet<String> = HashSet::new();
        let mut candidates: Vec<EvictCandidate> = Vec::new();
        let mut total_bytes: u64 = 0;

        // 1. Walk projects/.
        let projects_dir = self.projects_dir();
        if is_real_dir(&projects_dir) {
            if let Ok(entries) = fs::read_dir(&projects_dir) {
                for entry in entries.flatten() {
                    let proj_path = entry.path();
                    if !is_real_dir(&proj_path) {
                        continue;
                    }
                    let is_active = has_live_lease(&proj_path, now, self.lease_ttl);
                    if is_active {
                        stats.active_projects_skipped += 1;
                        if let Some(proj_name) = proj_path.file_name().and_then(|n| n.to_str()) {
                            if let Ok(Some(meta)) = self.read_project_meta(proj_name) {
                                active_blob_shas.insert(meta.input_sha256);
                            }
                        }
                        total_bytes = total_bytes.saturating_add(dir_size_bytes(&proj_path));
                        continue;
                    }
                    collect_project_candidates(&proj_path, &mut candidates, &mut total_bytes);
                }
            }
        }

        // 2. Walk blobs/.
        let blobs_dir = self.blobs_dir();
        if is_real_dir(&blobs_dir) {
            if let Ok(entries) = fs::read_dir(&blobs_dir) {
                for entry in entries.flatten() {
                    let path = entry.path();
                    if is_tmp_file_name(&path) {
                        continue;
                    }
                    let Ok(meta) = fs::symlink_metadata(&path) else {
                        continue;
                    };
                    if meta.file_type().is_symlink() || !meta.is_file() {
                        continue;
                    }
                    let len = meta.len();
                    total_bytes = total_bytes.saturating_add(len);
                    let mtime = meta.modified().unwrap_or(UNIX_EPOCH);
                    let is_recent = now
                        .duration_since(mtime)
                        .map_or(true, |age| age < self.lease_ttl);
                    let is_referenced = path
                        .file_stem()
                        .and_then(|s| s.to_str())
                        .is_some_and(|sha| active_blob_shas.contains(sha));
                    if !is_referenced && !is_recent {
                        candidates.push(EvictCandidate {
                            path,
                            len,
                            mtime,
                            tier: EvictTier::Blob,
                        });
                    }
                }
            }
        }

        stats.total_bytes_before = total_bytes;
        if total_bytes <= max_cache_bytes {
            stats.total_bytes_after = total_bytes;
            return Ok(stats);
        }

        // Evict tier 0 (units/smali) oldest-first before tier 1 (src) before tier 2 (meta/blobs).
        candidates.sort_by(|a, b| {
            a.tier
                .cmp(&b.tier)
                .then_with(|| a.mtime.cmp(&b.mtime))
                .then_with(|| a.path.cmp(&b.path))
        });

        let mut remaining = total_bytes;
        for cand in candidates {
            if remaining <= max_cache_bytes {
                break;
            }
            let Ok(meta) = fs::symlink_metadata(&cand.path) else {
                continue;
            };
            if meta.file_type().is_symlink() || !meta.is_file() {
                continue;
            }
            match fs::remove_file(&cand.path) {
                Ok(()) => {
                    remaining = remaining.saturating_sub(cand.len);
                    stats.files_removed += 1;
                    stats.bytes_reclaimed = stats.bytes_reclaimed.saturating_add(cand.len);
                }
                Err(e)
                    if matches!(
                        e.kind(),
                        io::ErrorKind::NotFound | io::ErrorKind::PermissionDenied
                    ) => {}
                Err(_) => {}
            }
        }

        stats.total_bytes_after = remaining;
        Ok(stats)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum EvictTier {
    /// `units/*.dxu` and `smali/*.dxs`: evicted first.
    UnitOrSmali = 0,
    /// Materialized `src/...` files: evicted after units/smali.
    MaterializedSrc = 1,
    /// `meta.json` and unreferenced `blobs/*.bin`: evicted last.
    Blob = 2,
}

#[derive(Debug)]
struct EvictCandidate {
    path: PathBuf,
    len: u64,
    mtime: SystemTime,
    tier: EvictTier,
}

fn is_real_dir(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|m| !m.file_type().is_symlink() && m.is_dir())
}

fn is_tmp_file_name(path: &Path) -> bool {
    path.file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|name| name.contains(".tmp."))
}

fn has_live_lease(project_dir: &Path, now: SystemTime, ttl: Duration) -> bool {
    if !is_real_dir(project_dir) {
        return false;
    }
    let Ok(entries) = fs::read_dir(project_dir) else {
        return false;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(name_str) = name.to_str() else {
            continue;
        };
        if !name_str.starts_with(".active.") {
            continue;
        }
        let Ok(meta) = fs::symlink_metadata(entry.path()) else {
            continue;
        };
        if meta.file_type().is_symlink() || !meta.is_file() {
            continue;
        }
        let Ok(modified) = meta.modified() else {
            continue;
        };
        match now.duration_since(modified) {
            Ok(age) if age < ttl => return true,
            Err(_) => return true, // Clock skew into the future counts as live.
            Ok(_) => {}
        }
    }
    false
}

fn dir_size_bytes(dir: &Path) -> u64 {
    if !is_real_dir(dir) {
        return 0;
    }
    let mut sum = 0u64;
    let Ok(entries) = fs::read_dir(dir) else {
        return 0;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(meta) = fs::symlink_metadata(&path) else {
            continue;
        };
        if meta.file_type().is_symlink() {
            continue;
        }
        if meta.is_file() {
            sum = sum.saturating_add(meta.len());
        } else if meta.is_dir() {
            sum = sum.saturating_add(dir_size_bytes(&path));
        }
    }
    sum
}

fn collect_project_candidates(
    project_dir: &Path,
    out: &mut Vec<EvictCandidate>,
    total_bytes: &mut u64,
) {
    collect_files_in_tier(
        &project_dir.join("units"),
        EvictTier::UnitOrSmali,
        out,
        total_bytes,
    );
    collect_files_in_tier(
        &project_dir.join("smali"),
        EvictTier::UnitOrSmali,
        out,
        total_bytes,
    );
    collect_files_in_tier(
        &project_dir.join("src"),
        EvictTier::MaterializedSrc,
        out,
        total_bytes,
    );
    let meta_path = project_dir.join("meta.json");
    if let Ok(meta) = fs::symlink_metadata(&meta_path) {
        if !meta.file_type().is_symlink() && meta.is_file() {
            *total_bytes = total_bytes.saturating_add(meta.len());
        }
    }
}

fn collect_files_in_tier(
    dir: &Path,
    tier: EvictTier,
    out: &mut Vec<EvictCandidate>,
    total_bytes: &mut u64,
) {
    if !is_real_dir(dir) {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(meta) = fs::symlink_metadata(&path) else {
            continue;
        };
        if meta.file_type().is_symlink() {
            continue;
        }
        if meta.is_file() {
            if is_tmp_file_name(&path) {
                continue;
            }
            let len = meta.len();
            *total_bytes = total_bytes.saturating_add(len);
            out.push(EvictCandidate {
                path,
                len,
                mtime: meta.modified().unwrap_or(UNIX_EPOCH),
                tier,
            });
        } else if meta.is_dir() {
            collect_files_in_tier(&path, tier, out, total_bytes);
        }
    }
}

fn validate_key_segment(key: &str, label: &str) -> Result<(), CacheError> {
    if key.is_empty()
        || key == "."
        || key == ".."
        || key.contains('/')
        || key.contains('\\')
        || key.contains('\0')
    {
        return Err(CacheError::InvalidPath(format!(
            "{label} `{key}` is not a safe single path segment"
        )));
    }
    Ok(())
}

fn validate_materialize_rel_path(rel_path: &str) -> Result<Vec<&str>, CacheError> {
    if rel_path.is_empty() || rel_path.contains('\0') || rel_path.contains('\\') {
        return Err(CacheError::InvalidPath(format!(
            "invalid relative path `{rel_path}`"
        )));
    }
    let path = Path::new(rel_path);
    let mut segments = Vec::new();
    for comp in path.components() {
        match comp {
            Component::Normal(os) => {
                let Some(s) = os.to_str() else {
                    return Err(CacheError::InvalidPath(
                        "non-UTF-8 segment in relative path".to_owned(),
                    ));
                };
                if s.is_empty() || s == "." || s == ".." {
                    return Err(CacheError::InvalidPath(format!(
                        "unsafe segment `{s}` in relative path"
                    )));
                }
                segments.push(s);
            }
            _ => {
                return Err(CacheError::InvalidPath(format!(
                    "path `{rel_path}` must be strictly relative with no `..` or root prefix"
                )));
            }
        }
    }
    if segments.is_empty() {
        return Err(CacheError::InvalidPath(
            "relative path has no components".to_owned(),
        ));
    }
    Ok(segments)
}

fn reject_symlink(path: &Path) -> Result<(), CacheError> {
    match fs::symlink_metadata(path) {
        Ok(meta) if meta.file_type().is_symlink() => Err(CacheError::UnsafePath {
            path: path.to_path_buf(),
            reason: "refusing symlink target inside cache",
        }),
        Ok(_) => Ok(()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(source) => Err(CacheError::Io {
            path: path.to_path_buf(),
            source,
        }),
    }
}

fn ensure_real_dir(path: &Path) -> Result<(), CacheError> {
    match fs::symlink_metadata(path) {
        Ok(meta) => {
            if meta.file_type().is_symlink() {
                return Err(CacheError::UnsafePath {
                    path: path.to_path_buf(),
                    reason: "refusing symlink directory inside cache",
                });
            }
            if !meta.is_dir() {
                return Err(CacheError::UnsafePath {
                    path: path.to_path_buf(),
                    reason: "non-directory component along materialized path",
                });
            }
            Ok(())
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => match fs::create_dir(path) {
            Ok(()) => Ok(()),
            Err(e2) if e2.kind() == io::ErrorKind::AlreadyExists => {
                let meta = fs::symlink_metadata(path).map_err(|source| CacheError::Io {
                    path: path.to_path_buf(),
                    source,
                })?;
                if meta.file_type().is_symlink() {
                    return Err(CacheError::UnsafePath {
                        path: path.to_path_buf(),
                        reason: "refusing symlink directory inside cache",
                    });
                }
                if !meta.is_dir() {
                    return Err(CacheError::UnsafePath {
                        path: path.to_path_buf(),
                        reason: "non-directory component along materialized path",
                    });
                }
                Ok(())
            }
            Err(source) => Err(CacheError::Io {
                path: path.to_path_buf(),
                source,
            }),
        },
        Err(source) => Err(CacheError::Io {
            path: path.to_path_buf(),
            source,
        }),
    }
}

/// Reads a regular non-symlink file up to `max_bytes`, returning `Ok(None)` if missing,
/// a symlink, non-regular, or larger than `max_bytes`.
fn read_bounded_regular_file(path: &Path, max_bytes: usize) -> Result<Option<Vec<u8>>, CacheError> {
    let sym_meta = match fs::symlink_metadata(path) {
        Ok(meta) => meta,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(source) => {
            return Err(CacheError::Io {
                path: path.to_path_buf(),
                source,
            });
        }
    };
    if sym_meta.file_type().is_symlink() || !sym_meta.is_file() || sym_meta.len() > max_bytes as u64
    {
        return Ok(None);
    }

    let file = match File::open(path) {
        Ok(f) => f,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(source) => {
            return Err(CacheError::Io {
                path: path.to_path_buf(),
                source,
            });
        }
    };
    let meta = file.metadata().map_err(|source| CacheError::Io {
        path: path.to_path_buf(),
        source,
    })?;
    if !meta.is_file() || meta.len() > max_bytes as u64 {
        return Ok(None);
    }

    let mut buf = Vec::new();
    let limit = (max_bytes as u64).saturating_add(1);
    file.take(limit)
        .read_to_end(&mut buf)
        .map_err(|source| CacheError::Io {
            path: path.to_path_buf(),
            source,
        })?;
    if buf.len() > max_bytes {
        return Ok(None);
    }
    Ok(Some(buf))
}

fn write_atomic(dest: &Path, content: &[u8], mode_0600: bool) -> Result<(), CacheError> {
    if let Some(parent) = dest.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent).map_err(|source| CacheError::Io {
                path: parent.to_path_buf(),
                source,
            })?;
        }
    }
    let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let mut tmp_os = dest.as_os_str().to_os_string();
    tmp_os.push(format!(".tmp.{}.{seq}", std::process::id()));
    let tmp_path = PathBuf::from(tmp_os);

    let write_res = (|| -> io::Result<()> {
        let mut opts = OpenOptions::new();
        opts.write(true).create_new(true);
        #[cfg(unix)]
        if mode_0600 {
            use std::os::unix::fs::OpenOptionsExt as _;
            opts.mode(0o600);
        }
        #[cfg(not(unix))]
        let _ = mode_0600;

        let mut file = opts.open(&tmp_path)?;
        file.write_all(content)?;
        file.flush()?;
        drop(file);
        fs::rename(&tmp_path, dest)?;
        Ok(())
    })();

    if let Err(source) = write_res {
        let _ = fs::remove_file(&tmp_path);
        return Err(CacheError::Io {
            path: dest.to_path_buf(),
            source,
        });
    }
    Ok(())
}

fn hex_digest(bytes: &[u8; 32]) -> String {
    let mut out = String::with_capacity(64);
    for b in bytes {
        let _ = write!(out, "{b:02x}");
    }
    out
}

fn now_unix_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

// ---------------------------------------------------------------------------
// Compressed frame container (magic + version + SHA-256 + zlib payload)
// ---------------------------------------------------------------------------

fn wrap_compressed_frame(magic: [u8; 4], raw: &[u8]) -> Vec<u8> {
    let compressed = miniz_oxide::deflate::compress_to_vec_zlib(raw, 6);
    let digest: [u8; 32] = Sha256::digest(&compressed).into();
    let mut out = Vec::with_capacity(HEADER_LEN + compressed.len());
    out.extend_from_slice(&magic);
    out.extend_from_slice(&CACHE_FORMAT_VERSION.to_le_bytes());
    out.extend_from_slice(&digest);
    out.extend_from_slice(&compressed);
    out
}

fn unwrap_compressed_frame(expected_magic: [u8; 4], bytes: &[u8]) -> Option<Vec<u8>> {
    if bytes.len() < HEADER_LEN {
        return None;
    }
    let magic = bytes.get(0..4)?;
    if magic != expected_magic {
        return None;
    }
    let ver_bytes: [u8; 4] = bytes.get(4..8)?.try_into().ok()?;
    let version = u32::from_le_bytes(ver_bytes);
    if version != CACHE_FORMAT_VERSION {
        return None;
    }
    let expected_sha = bytes.get(8..40)?;
    let compressed = bytes.get(40..)?;
    let actual_sha: [u8; 32] = Sha256::digest(compressed).into();
    if actual_sha.as_slice() != expected_sha {
        return None;
    }
    miniz_oxide::inflate::decompress_to_vec_zlib_with_limit(compressed, MAX_DECOMPRESSED_BYTES).ok()
}

// ---------------------------------------------------------------------------
// Compact little-endian binary codec (bounds-checked, panic-free)
// ---------------------------------------------------------------------------

struct BinWriter {
    buf: Vec<u8>,
}

impl BinWriter {
    fn new() -> Self {
        Self { buf: Vec::new() }
    }

    fn write_u8(&mut self, v: u8) {
        self.buf.push(v);
    }

    fn write_bool(&mut self, v: bool) {
        self.write_u8(u8::from(v));
    }

    fn write_u16(&mut self, v: u16) {
        self.buf.extend_from_slice(&v.to_le_bytes());
    }

    fn write_u32(&mut self, v: u32) {
        self.buf.extend_from_slice(&v.to_le_bytes());
    }

    fn write_u64(&mut self, v: u64) {
        self.buf.extend_from_slice(&v.to_le_bytes());
    }

    fn write_len(&mut self, len: usize, label: &str) -> Result<(), CacheError> {
        let count = u32::try_from(len)
            .map_err(|_| CacheError::Encode(format!("{label} length {len} exceeds u32::MAX")))?;
        self.write_u32(count);
        Ok(())
    }

    fn write_str(&mut self, s: &str) -> Result<(), CacheError> {
        self.write_len(s.len(), "string")?;
        self.buf.extend_from_slice(s.as_bytes());
        Ok(())
    }

    fn write_opt_str(&mut self, s: Option<&str>) -> Result<(), CacheError> {
        match s {
            Some(text) => {
                self.write_u8(1);
                self.write_str(text)?;
            }
            None => self.write_u8(0),
        }
        Ok(())
    }

    fn write_str_vec(&mut self, items: &[Box<str>]) -> Result<(), CacheError> {
        self.write_len(items.len(), "string_vec")?;
        for item in items {
            self.write_str(item)?;
        }
        Ok(())
    }
}

struct BinReader<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> BinReader<'a> {
    const fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, pos: 0 }
    }

    const fn is_eof(&self) -> bool {
        self.pos == self.bytes.len()
    }

    const fn remaining(&self) -> usize {
        self.bytes.len().saturating_sub(self.pos)
    }

    fn read_vec_len(&mut self, min_item_bytes: usize) -> Option<(usize, usize)> {
        let count = self.read_u32()? as usize;
        let remaining = self.remaining();
        let max_items = remaining.checked_div(min_item_bytes).unwrap_or(remaining);
        if count > max_items {
            return None;
        }
        Some((count, count.min(INITIAL_VEC_CAP)))
    }

    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let end = self.pos.checked_add(n)?;
        let slice = self.bytes.get(self.pos..end)?;
        self.pos = end;
        Some(slice)
    }

    fn read_u8(&mut self) -> Option<u8> {
        self.take(1)?.first().copied()
    }

    fn read_bool(&mut self) -> Option<bool> {
        match self.read_u8()? {
            0 => Some(false),
            1 => Some(true),
            _ => None,
        }
    }

    fn read_u16(&mut self) -> Option<u16> {
        let b: [u8; 2] = self.take(2)?.try_into().ok()?;
        Some(u16::from_le_bytes(b))
    }

    fn read_u32(&mut self) -> Option<u32> {
        let b: [u8; 4] = self.take(4)?.try_into().ok()?;
        Some(u32::from_le_bytes(b))
    }

    fn read_u64(&mut self) -> Option<u64> {
        let b: [u8; 8] = self.take(8)?.try_into().ok()?;
        Some(u64::from_le_bytes(b))
    }

    fn read_str(&mut self) -> Option<Box<str>> {
        let len = self.read_u32()? as usize;
        let slice = self.take(len)?;
        let text = std::str::from_utf8(slice).ok()?;
        Some(text.into())
    }

    fn read_opt_str(&mut self) -> Result<Option<Box<str>>, ()> {
        match self.read_u8().ok_or(())? {
            0 => Ok(None),
            1 => Ok(Some(self.read_str().ok_or(())?)),
            _ => Err(()),
        }
    }

    fn read_str_vec(&mut self) -> Option<Vec<Box<str>>> {
        let (count, cap) = self.read_vec_len(MIN_STR_BYTES)?;
        let mut out = Vec::with_capacity(cap);
        for _ in 0..count {
            out.push(self.read_str()?);
        }
        Some(out)
    }
}

fn encode_tier(w: &mut BinWriter, tier: Tier) {
    let tag = match tier {
        Tier::Expression => 0u8,
        Tier::Statement => 1,
        Tier::Listing => 2,
        Tier::Bytecode => 3,
    };
    w.write_u8(tag);
}

fn decode_tier(r: &mut BinReader<'_>) -> Option<Tier> {
    match r.read_u8()? {
        0 => Some(Tier::Expression),
        1 => Some(Tier::Statement),
        2 => Some(Tier::Listing),
        3 => Some(Tier::Bytecode),
        _ => None,
    }
}

fn encode_span_id(w: &mut BinWriter, id: SpanId) {
    match id {
        SpanId::Class(c) => {
            w.write_u8(0);
            w.write_u32(c.0);
        }
        SpanId::Field(f) => {
            w.write_u8(1);
            w.write_u32(f.0);
        }
        SpanId::Method(m) => {
            w.write_u8(2);
            w.write_u32(m.0);
        }
        SpanId::Expr(p) => {
            w.write_u8(3);
            w.write_u32(p.method.0);
            w.write_u32(p.at.0);
        }
    }
}

fn decode_span_id(r: &mut BinReader<'_>) -> Option<SpanId> {
    match r.read_u8()? {
        0 => Some(SpanId::Class(ClassId(r.read_u32()?))),
        1 => Some(SpanId::Field(FieldId(r.read_u32()?))),
        2 => Some(SpanId::Method(MethodId(r.read_u32()?))),
        3 => Some(SpanId::Expr(Provenance {
            method: MethodId(r.read_u32()?),
            at: CodeUnit(r.read_u32()?),
        })),
        _ => None,
    }
}

fn encode_member_key(w: &mut BinWriter, key: MemberKey) {
    match key {
        MemberKey::Class(c) => {
            w.write_u8(0);
            w.write_u32(c.0);
        }
        MemberKey::Field(f) => {
            w.write_u8(1);
            w.write_u32(f.0);
        }
        MemberKey::Method(m) => {
            w.write_u8(2);
            w.write_u32(m.0);
        }
    }
}

fn decode_member_key(r: &mut BinReader<'_>) -> Option<MemberKey> {
    match r.read_u8()? {
        0 => Some(MemberKey::Class(ClassId(r.read_u32()?))),
        1 => Some(MemberKey::Field(FieldId(r.read_u32()?))),
        2 => Some(MemberKey::Method(MethodId(r.read_u32()?))),
        _ => None,
    }
}

fn encode_source_map(w: &mut BinWriter, map: &SourceMap) -> Result<(), CacheError> {
    w.write_len(map.spans.len(), "source_map.spans")?;
    for s in &map.spans {
        w.write_u32(s.start);
        w.write_u32(s.end);
        encode_span_id(w, s.id);
    }
    w.write_len(map.synthesised.len(), "source_map.synthesised")?;
    for s in &map.synthesised {
        w.write_u32(s.start);
        w.write_u32(s.end);
        encode_span_id(w, s.id);
    }
    w.write_len(map.absorbed.len(), "source_map.absorbed")?;
    for &(hidden, by) in &map.absorbed {
        encode_member_key(w, hidden);
        encode_member_key(w, by);
    }
    Ok(())
}

fn decode_source_map(r: &mut BinReader<'_>) -> Option<SourceMap> {
    let (spans_len, spans_cap) = r.read_vec_len(MIN_SOURCE_SPAN_BYTES)?;
    let mut spans = Vec::with_capacity(spans_cap);
    for _ in 0..spans_len {
        spans.push(SourceSpan {
            start: r.read_u32()?,
            end: r.read_u32()?,
            id: decode_span_id(r)?,
        });
    }
    let (synth_len, synth_cap) = r.read_vec_len(MIN_SOURCE_SPAN_BYTES)?;
    let mut synthesised = Vec::with_capacity(synth_cap);
    for _ in 0..synth_len {
        synthesised.push(SourceSpan {
            start: r.read_u32()?,
            end: r.read_u32()?,
            id: decode_span_id(r)?,
        });
    }
    let (abs_len, abs_cap) = r.read_vec_len(MIN_ABSORBED_PAIR_BYTES)?;
    let mut absorbed = Vec::with_capacity(abs_cap);
    for _ in 0..abs_len {
        absorbed.push((decode_member_key(r)?, decode_member_key(r)?));
    }
    Some(SourceMap {
        spans,
        absorbed,
        synthesised,
    })
}

fn encode_nav_kind(w: &mut BinWriter, kind: NavKind) {
    let tag = match kind {
        NavKind::Call => 0u8,
        NavKind::FieldRead => 1,
        NavKind::FieldWrite => 2,
        NavKind::New => 3,
        NavKind::Cast => 4,
        NavKind::InstanceOf => 5,
        NavKind::ClassLit => 6,
        NavKind::Catch => 7,
        NavKind::Type => 8,
        NavKind::Import => 9,
        NavKind::TypeArg => 10,
        NavKind::DeclClass => 11,
        NavKind::DeclField => 12,
        NavKind::DeclMethod => 13,
    };
    w.write_u8(tag);
}

fn decode_nav_kind(r: &mut BinReader<'_>) -> Option<NavKind> {
    match r.read_u8()? {
        0 => Some(NavKind::Call),
        1 => Some(NavKind::FieldRead),
        2 => Some(NavKind::FieldWrite),
        3 => Some(NavKind::New),
        4 => Some(NavKind::Cast),
        5 => Some(NavKind::InstanceOf),
        6 => Some(NavKind::ClassLit),
        7 => Some(NavKind::Catch),
        8 => Some(NavKind::Type),
        9 => Some(NavKind::Import),
        10 => Some(NavKind::TypeArg),
        11 => Some(NavKind::DeclClass),
        12 => Some(NavKind::DeclField),
        13 => Some(NavKind::DeclMethod),
        _ => None,
    }
}

fn encode_nav_target(w: &mut BinWriter, target: NavTarget) {
    match target {
        NavTarget::Type(id) => {
            w.write_u8(0);
            w.write_u32(id.0);
        }
        NavTarget::Class(id) => {
            w.write_u8(1);
            w.write_u32(id.0);
        }
        NavTarget::Field(id) => {
            w.write_u8(2);
            w.write_u32(id.0);
        }
        NavTarget::Method(id) => {
            w.write_u8(3);
            w.write_u32(id.0);
        }
    }
}

fn decode_nav_target(r: &mut BinReader<'_>) -> Option<NavTarget> {
    match r.read_u8()? {
        0 => Some(NavTarget::Type(TypeId(r.read_u32()?))),
        1 => Some(NavTarget::Class(ClassId(r.read_u32()?))),
        2 => Some(NavTarget::Field(FieldId(r.read_u32()?))),
        3 => Some(NavTarget::Method(MethodId(r.read_u32()?))),
        _ => None,
    }
}

fn encode_nav_spans(w: &mut BinWriter, nav: &NavSpans) -> Result<(), CacheError> {
    w.write_len(nav.spans.len(), "nav.spans")?;
    for s in &nav.spans {
        w.write_u32(s.start);
        w.write_u32(s.end);
        encode_nav_kind(w, s.kind);
        encode_nav_target(w, s.target);
    }
    Ok(())
}

fn decode_nav_spans(r: &mut BinReader<'_>) -> Option<NavSpans> {
    let (len, cap) = r.read_vec_len(MIN_NAV_SPAN_BYTES)?;
    let mut spans = Vec::with_capacity(cap);
    for _ in 0..len {
        spans.push(NavSpan {
            start: r.read_u32()?,
            end: r.read_u32()?,
            kind: decode_nav_kind(r)?,
            target: decode_nav_target(r)?,
        });
    }
    Some(NavSpans { spans })
}

fn encode_local_nav_spans(
    w: &mut BinWriter,
    spans: &[CachedLocalNavSpan],
) -> Result<(), CacheError> {
    w.write_len(spans.len(), "local_nav")?;
    for ln in spans {
        w.write_u32(ln.start);
        w.write_u32(ln.end);
        w.write_u32(ln.method.0);
        w.write_u32(ln.local.0);
        w.write_bool(ln.is_decl);
        w.write_bool(ln.is_param);
        match ln.param_index {
            Some(idx) => {
                w.write_u8(1);
                w.write_u16(idx);
            }
            None => w.write_u8(0),
        }
        match ln.def_at {
            Some(cu) => {
                w.write_u8(1);
                w.write_u32(cu.0);
            }
            None => w.write_u8(0),
        }
        match ln.ty {
            Some(ty) => {
                w.write_u8(1);
                w.write_u32(ty.0);
            }
            None => w.write_u8(0),
        }
    }
    Ok(())
}

fn decode_local_nav_spans(r: &mut BinReader<'_>) -> Option<Vec<CachedLocalNavSpan>> {
    let (ln_len, ln_cap) = r.read_vec_len(MIN_LOCAL_NAV_SPAN_BYTES)?;
    let mut local_nav = Vec::with_capacity(ln_cap);
    for _ in 0..ln_len {
        let start = r.read_u32()?;
        let end = r.read_u32()?;
        let method = MethodId(r.read_u32()?);
        let local = LocalId(r.read_u32()?);
        let is_decl = r.read_bool()?;
        let is_param = r.read_bool()?;
        let param_index = match r.read_u8()? {
            0 => None,
            1 => Some(r.read_u16()?),
            _ => return None,
        };
        let def_at = match r.read_u8()? {
            0 => None,
            1 => Some(CodeUnit(r.read_u32()?)),
            _ => return None,
        };
        let ty = match r.read_u8()? {
            0 => None,
            1 => Some(TypeId(r.read_u32()?)),
            _ => return None,
        };
        local_nav.push(CachedLocalNavSpan {
            start,
            end,
            method,
            local,
            is_decl,
            is_param,
            param_index,
            def_at,
            ty,
        });
    }
    Some(local_nav)
}

fn encode_cached_unit(w: &mut BinWriter, u: &CachedUnit) -> Result<(), CacheError> {
    w.write_u32(u.unit_id);
    w.write_u32(u.top_class.0);
    w.write_str(&u.text)?;
    encode_source_map(w, &u.source_map)?;
    encode_nav_spans(w, &u.nav)?;
    encode_local_nav_spans(w, &u.local_nav)?;

    w.write_len(u.methods.len(), "methods")?;
    for m in &u.methods {
        w.write_u32(m.method.0);
        w.write_u32(m.class.0);
        w.write_str(&m.name)?;
        encode_tier(w, m.tier);
        w.write_str_vec(&m.reasons)?;
        w.write_str_vec(&m.details)?;
        w.write_str_vec(&m.passes)?;
        w.write_bool(m.has_code);
        w.write_bool(m.synthetic);
        w.write_bool(m.bridge);
        w.write_opt_str(m.hidden.as_deref())?;
        w.write_bool(m.bottom);
        w.write_bool(m.forced);
        w.write_bool(m.hollowed);
        w.write_opt_str(m.deobf.as_deref())?;
        w.write_str_vec(&m.ignored_signatures)?;
        w.write_u64(m.time_us);
        w.write_u64(m.shared_us);
    }

    w.write_len(u.classes.len(), "classes")?;
    for c in &u.classes {
        w.write_u32(c.class.0);
        w.write_str(&c.name)?;
        w.write_opt_str(c.fallback.as_deref())?;
        w.write_opt_str(c.fallback_order.as_deref())?;
        w.write_opt_str(c.hidden.as_deref())?;
        w.write_bool(c.synthesised_constructor);
        w.write_str_vec(&c.ignored_signatures)?;
    }

    w.write_len(u.verdicts.len(), "verdicts")?;
    for v in &u.verdicts {
        w.write_u32(v.method.0);
        match v.checked {
            Checked::Printed(t) => {
                w.write_u8(0);
                encode_tier(w, t);
            }
            Checked::Absorbed => w.write_u8(1),
            Checked::Regenerated => w.write_u8(2),
        }
        match &v.verdict {
            Verdict::Accepted => w.write_u8(0),
            Verdict::AcceptedCanonical => w.write_u8(1),
            Verdict::Rejected(rej) => {
                w.write_u8(2);
                w.write_str(&rej.kind)?;
                w.write_str(&rej.original)?;
                w.write_str(&rej.printed)?;
                match rej.coroutine_check {
                    Some(c) => {
                        w.write_u8(1);
                        w.write_u8(c);
                    }
                    None => w.write_u8(0),
                }
            }
            Verdict::Unverified(Unverified::Budget) => w.write_u8(3),
            Verdict::Unverified(Unverified::NoLowering(node)) => {
                w.write_u8(4);
                w.write_str(node)?;
            }
        }
        w.write_str_vec(&v.passes)?;
    }

    w.write_len(u.folds.len(), "folds")?;
    for f in &u.folds {
        w.write_u32(f.method.0);
        w.write_u32(f.at.0);
        w.write_str(f.kind.name())?;
        match &f.value {
            Some(val) => {
                w.write_u8(1);
                let json = val.to_json().to_json();
                w.write_str(&json)?;
            }
            None => w.write_u8(0),
        }
        let root_json = f.root.to_json().to_json();
        w.write_str(&root_json)?;
        w.write_opt_str(f.assumption.as_deref())?;
        match f.span {
            Some((s, e)) => {
                w.write_u8(1);
                w.write_u32(s);
                w.write_u32(e);
            }
            None => w.write_u8(0),
        }
    }

    match &u.kotlin {
        Some(kp) => {
            w.write_u8(1);
            w.write_str_vec(&kp.file_annotations)?;
            w.write_str(&kp.package)?;
            w.write_str_vec(&kp.imports)?;
            w.write_str(&kp.body)?;
            encode_source_map(w, &kp.body_source_map)?;
            w.write_str_vec(&kp.qualified)?;
            match &kp.body_nav {
                Some(nav) => {
                    w.write_u8(1);
                    encode_nav_spans(w, nav)?;
                }
                None => w.write_u8(0),
            }
            w.write_len(kp.import_targets.len(), "kotlin.import_targets")?;
            for (imp, tgt) in &kp.import_targets {
                w.write_str(imp)?;
                encode_nav_target(w, *tgt);
            }
            match &kp.body_local_nav {
                Some(ln) => {
                    w.write_u8(1);
                    encode_local_nav_spans(w, ln)?;
                }
                None => w.write_u8(0),
            }
            w.write_opt_str(kp.facade_simple.as_deref())?;
        }
        None => w.write_u8(0),
    }
    Ok(())
}

fn decode_cached_unit(r: &mut BinReader<'_>) -> Option<CachedUnit> {
    let unit_id = r.read_u32()?;
    let top_class = ClassId(r.read_u32()?);
    let text = r.read_str()?;
    let source_map = decode_source_map(r)?;
    let nav = decode_nav_spans(r)?;
    let local_nav = decode_local_nav_spans(r)?;

    let (m_len, m_cap) = r.read_vec_len(MIN_METHOD_REPORT_BYTES)?;
    let mut methods = Vec::with_capacity(m_cap);
    for _ in 0..m_len {
        methods.push(CachedMethodReport {
            method: MethodId(r.read_u32()?),
            class: ClassId(r.read_u32()?),
            name: r.read_str()?,
            tier: decode_tier(r)?,
            reasons: r.read_str_vec()?,
            details: r.read_str_vec()?,
            passes: r.read_str_vec()?,
            has_code: r.read_bool()?,
            synthetic: r.read_bool()?,
            bridge: r.read_bool()?,
            hidden: r.read_opt_str().ok()?,
            bottom: r.read_bool()?,
            forced: r.read_bool()?,
            hollowed: r.read_bool()?,
            deobf: r.read_opt_str().ok()?,
            ignored_signatures: r.read_str_vec()?,
            time_us: r.read_u64()?,
            shared_us: r.read_u64()?,
        });
    }

    let (c_len, c_cap) = r.read_vec_len(MIN_CLASS_REPORT_BYTES)?;
    let mut classes = Vec::with_capacity(c_cap);
    for _ in 0..c_len {
        classes.push(CachedClassReport {
            class: ClassId(r.read_u32()?),
            name: r.read_str()?,
            fallback: r.read_opt_str().ok()?,
            fallback_order: r.read_opt_str().ok()?,
            hidden: r.read_opt_str().ok()?,
            synthesised_constructor: r.read_bool()?,
            ignored_signatures: r.read_str_vec()?,
        });
    }

    let (v_len, v_cap) = r.read_vec_len(MIN_METHOD_VERDICT_BYTES)?;
    let mut verdicts = Vec::with_capacity(v_cap);
    for _ in 0..v_len {
        let method = MethodId(r.read_u32()?);
        let checked = match r.read_u8()? {
            0 => Checked::Printed(decode_tier(r)?),
            1 => Checked::Absorbed,
            2 => Checked::Regenerated,
            _ => return None,
        };
        let verdict = match r.read_u8()? {
            0 => Verdict::Accepted,
            1 => Verdict::AcceptedCanonical,
            2 => {
                let kind = r.read_str()?;
                let original = r.read_str()?;
                let printed = r.read_str()?;
                let coroutine_check = match r.read_u8()? {
                    0 => None,
                    1 => Some(r.read_u8()?),
                    _ => return None,
                };
                Verdict::Rejected(Rejection {
                    kind,
                    original,
                    printed,
                    coroutine_check,
                })
            }
            3 => Verdict::Unverified(Unverified::Budget),
            4 => Verdict::Unverified(Unverified::NoLowering(r.read_str()?)),
            _ => return None,
        };
        let passes = r.read_str_vec()?;
        verdicts.push(CachedMethodVerdict {
            method,
            checked,
            verdict,
            passes,
        });
    }

    let (f_len, f_cap) = r.read_vec_len(MIN_FOLD_BYTES)?;
    let mut folds = Vec::with_capacity(f_cap);
    for _ in 0..f_len {
        let method = MethodId(r.read_u32()?);
        let at = CodeUnit(r.read_u32()?);
        let kind_name = r.read_str()?;
        let kind = FoldKind::from_name(&kind_name)?;
        let value = match r.read_u8()? {
            0 => None,
            1 => {
                let val_text = r.read_str()?;
                let val_json = JsonValue::parse_compact(&val_text).ok()?;
                Some(WireValue::from_json(&val_json).ok()?)
            }
            _ => return None,
        };
        let root_text = r.read_str()?;
        let root_json = JsonValue::parse_compact(&root_text).ok()?;
        let root = FoldRoot::from_json(&root_json).ok()?;
        let assumption = r.read_opt_str().ok()?;
        let span = match r.read_u8()? {
            0 => None,
            1 => Some((r.read_u32()?, r.read_u32()?)),
            _ => return None,
        };
        folds.push(CachedFold {
            method,
            at,
            kind,
            value,
            root,
            assumption,
            span,
        });
    }

    let kotlin = match r.read_u8()? {
        0 => None,
        1 => {
            let file_annotations = r.read_str_vec()?;
            let package = r.read_str()?;
            let imports = r.read_str_vec()?;
            let body = r.read_str()?;
            let body_source_map = decode_source_map(r)?;
            let qualified = r.read_str_vec()?;
            let body_nav = match r.read_u8()? {
                0 => None,
                1 => Some(decode_nav_spans(r)?),
                _ => return None,
            };
            let (imp_len, imp_cap) = r.read_vec_len(MIN_IMPORT_TARGET_BYTES)?;
            let mut import_targets = Vec::with_capacity(imp_cap);
            for _ in 0..imp_len {
                import_targets.push((r.read_str()?, decode_nav_target(r)?));
            }
            let body_local_nav = match r.read_u8()? {
                0 => None,
                1 => Some(decode_local_nav_spans(r)?),
                _ => return None,
            };
            let facade_simple = r.read_opt_str().ok()?;
            Some(CachedKotlinParts {
                file_annotations,
                package,
                imports,
                body,
                body_source_map,
                qualified,
                body_nav,
                import_targets,
                body_local_nav,
                facade_simple,
            })
        }
        _ => return None,
    };

    Some(CachedUnit {
        unit_id,
        top_class,
        text,
        source_map,
        nav,
        local_nav,
        methods,
        classes,
        verdicts,
        folds,
        kotlin,
    })
}

fn encode_cached_smali(w: &mut BinWriter, s: &CachedSmali) -> Result<(), CacheError> {
    w.write_u32(s.class_id.0);
    w.write_str(&s.text)?;
    w.write_len(s.method_spans.len(), "smali.method_spans")?;
    for &(mid, start, end) in &s.method_spans {
        w.write_u32(mid.0);
        w.write_u32(start);
        w.write_u32(end);
    }
    Ok(())
}

fn decode_cached_smali(r: &mut BinReader<'_>) -> Option<CachedSmali> {
    let class_id = ClassId(r.read_u32()?);
    let text = r.read_str()?;
    let (len, cap) = r.read_vec_len(MIN_SMALI_METHOD_SPAN_BYTES)?;
    let mut method_spans = Vec::with_capacity(cap);
    for _ in 0..len {
        method_spans.push((MethodId(r.read_u32()?), r.read_u32()?, r.read_u32()?));
    }
    Some(CachedSmali {
        class_id,
        text,
        method_spans,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use dexrs_plugin::MemberRef;

    struct TempDir(PathBuf);

    impl TempDir {
        fn new(tag: &str) -> Self {
            let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
            let dir = std::env::temp_dir().join(format!(
                "dexrs-server-cache-{}-{tag}-{seq}",
                std::process::id()
            ));
            fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn sample_unit() -> CachedUnit {
        CachedUnit {
            unit_id: 42,
            top_class: ClassId(7),
            text: "package a;\nclass B {\n    void m() {}\n}\n".into(),
            source_map: SourceMap {
                spans: vec![
                    SourceSpan {
                        start: 11,
                        end: 38,
                        id: SpanId::Class(ClassId(7)),
                    },
                    SourceSpan {
                        start: 25,
                        end: 36,
                        id: SpanId::Expr(Provenance {
                            method: MethodId(9),
                            at: CodeUnit(4),
                        }),
                    },
                ],
                absorbed: vec![(
                    MemberKey::Method(MethodId(10)),
                    MemberKey::Class(ClassId(7)),
                )],
                synthesised: vec![SourceSpan {
                    start: 11,
                    end: 38,
                    id: SpanId::Class(ClassId(7)),
                }],
            },
            nav: NavSpans {
                spans: vec![NavSpan {
                    start: 17,
                    end: 18,
                    kind: NavKind::DeclClass,
                    target: NavTarget::Class(ClassId(7)),
                }],
            },
            local_nav: vec![CachedLocalNavSpan {
                start: 25,
                end: 29,
                method: MethodId(9),
                local: LocalId(1),
                is_decl: true,
                is_param: true,
                param_index: Some(0),
                def_at: Some(CodeUnit(0)),
                ty: Some(TypeId(3)),
            }],
            methods: vec![CachedMethodReport {
                method: MethodId(9),
                class: ClassId(7),
                name: "La/B;->m()V".into(),
                tier: Tier::Expression,
                reasons: vec!["budget".into()],
                details: vec!["detail".into()],
                passes: vec!["for-loop".into()],
                has_code: true,
                synthetic: false,
                bridge: false,
                hidden: None,
                bottom: false,
                forced: false,
                hollowed: false,
                deobf: Some("cleaned".into()),
                ignored_signatures: vec![],
                time_us: 1200,
                shared_us: 300,
            }],
            classes: vec![CachedClassReport {
                class: ClassId(7),
                name: "a.B".into(),
                fallback: Some("enum".into()),
                fallback_order: Some("ordinal".into()),
                hidden: None,
                synthesised_constructor: true,
                ignored_signatures: vec![],
            }],
            verdicts: vec![
                CachedMethodVerdict {
                    method: MethodId(9),
                    checked: Checked::Printed(Tier::Expression),
                    verdict: Verdict::Accepted,
                    passes: vec!["for-loop".into()],
                },
                CachedMethodVerdict {
                    method: MethodId(10),
                    checked: Checked::Absorbed,
                    verdict: Verdict::Rejected(Rejection {
                        kind: "return".into(),
                        original: "@0x4".into(),
                        printed: "stmt 1".into(),
                        coroutine_check: Some(2),
                    }),
                    passes: vec![],
                },
            ],
            folds: vec![CachedFold {
                method: MethodId(9),
                at: CodeUnit(4),
                kind: FoldKind::HelperCall,
                value: Some(WireValue::string("secret")),
                root: FoldRoot::StaticElement {
                    field: MemberRef::new("La/B;", "T", "[I"),
                    indices: vec![0, 2],
                },
                assumption: Some("pipeline p 1".into()),
                span: Some((25, 33)),
            }],
            kotlin: Some(CachedKotlinParts {
                file_annotations: vec!["@file:JvmName(\"BKt\")".into()],
                package: "a".into(),
                imports: vec!["kotlin.Unit".into()],
                body: "class B\n".into(),
                body_source_map: SourceMap::default(),
                qualified: vec!["String".into()],
                body_nav: Some(NavSpans::new()),
                import_targets: vec![("kotlin.Unit".into(), NavTarget::Type(TypeId(1)))],
                body_local_nav: Some(vec![CachedLocalNavSpan {
                    start: 0,
                    end: 1,
                    method: MethodId(9),
                    local: LocalId(0),
                    is_decl: true,
                    is_param: false,
                    param_index: None,
                    def_at: None,
                    ty: None,
                }]),
                facade_simple: Some("BKt".into()),
            }),
        }
    }

    #[test]
    fn dxu_and_dxs_round_trip_and_corruption_returns_miss() {
        let dir = TempDir::new("codec");
        let cache = DiskCache::new(&dir.0);

        let unit = sample_unit();
        let dxu_path = cache.write_unit("proj1234", "unit_0001", &unit).unwrap();
        let loaded = cache.read_unit("proj1234", "unit_0001").unwrap().unwrap();
        assert_eq!(loaded, unit);

        // Corrupt a single payload byte -> cache miss (Ok(None)), never error or panic.
        let mut corrupted = fs::read(&dxu_path).unwrap();
        let last = corrupted.len() - 1;
        corrupted[last] ^= 0xFF;
        fs::write(&dxu_path, &corrupted).unwrap();
        assert!(cache.read_unit("proj1234", "unit_0001").unwrap().is_none());

        // Truncated header -> cache miss.
        fs::write(&dxu_path, b"DXU1\x01").unwrap();
        assert!(cache.read_unit("proj1234", "unit_0001").unwrap().is_none());

        // Smali round-trip & corruption.
        let smali = CachedSmali {
            class_id: ClassId(7),
            text: ".class public La/B;\n# @0x0000\nreturn-void\n".into(),
            method_spans: vec![(MethodId(9), 20, 42)],
        };
        let dxs_path = cache.write_smali("proj1234", "class_7", &smali).unwrap();
        assert_eq!(
            cache.read_smali("proj1234", "class_7").unwrap().unwrap(),
            smali
        );
        fs::write(&dxs_path, b"DXS1bad").unwrap();
        assert!(cache.read_smali("proj1234", "class_7").unwrap().is_none());
    }

    #[test]
    fn snapshot_input_inline_and_immutable_blob_isolation() {
        let dir = TempDir::new("snapshot");
        let cache = DiskCache::new(dir.0.join("cache"));

        // Small file -> inline Vec<u8> (not mapped, no blob file created).
        let small = dir.0.join("small.dex");
        fs::write(&small, b"dex\n035\0small-payload").unwrap();
        let snap_small = cache.snapshot_input(&small, 1024).unwrap();
        assert!(snap_small.blob_path.is_none());
        assert!(!snap_small.bytes.is_mapped());
        assert_eq!(&*snap_small.bytes, b"dex\n035\0small-payload");

        // File larger than inline limit and >= MAP_THRESHOLD -> snapshotted to immutable blob and mapped.
        let big = dir.0.join("big.dex");
        let payload: Vec<u8> = (0..(Bytes::MAP_THRESHOLD as usize + 128))
            .map(|i| (i % 251) as u8)
            .collect();
        fs::write(&big, &payload).unwrap();

        let snap_big = cache.snapshot_input(&big, 1024).unwrap();
        assert!(snap_big.blob_path.as_ref().is_some_and(|p| p.exists()));
        assert!(snap_big.bytes.is_mapped());
        assert_eq!(snap_big.bytes.len(), payload.len());

        // Overwriting or deleting the live user file NEVER mutates or invalidates the snapshot!
        fs::write(&big, b"overwritten!").unwrap();
        fs::remove_file(&big).unwrap();
        assert_eq!(&*snap_big.bytes, payload.as_slice());
    }

    #[test]
    fn lru_eviction_respects_active_leases_and_evicts_units_before_src() {
        let dir = TempDir::new("evict");
        let cache = DiskCache::new(&dir.0);

        // Project A holds an active lease -> must never be evicted.
        let lease_a = cache.acquire_lease("proj_active").unwrap();
        let mut unit = sample_unit();
        unit.text = "A".repeat(4096).into();
        let active_unit = cache.write_unit("proj_active", "u1", &unit).unwrap();

        // Project B has no lease, with both units/ and src/.
        let inactive_unit = cache.write_unit("proj_idle", "u1", &unit).unwrap();
        let inactive_src = cache
            .materialize_file(
                "proj_idle",
                "com/a/Foo.java",
                &"B".repeat(2048).into_bytes(),
            )
            .unwrap();

        // Set cap so active project + src/ fit, forcing idle units/ to be evicted first.
        let active_size = fs::metadata(&active_unit).unwrap().len();
        let lease_size = fs::metadata(lease_a.path()).unwrap().len();
        let src_size = fs::metadata(&inactive_src).unwrap().len();
        let cap = active_size + lease_size + src_size;

        let stats = cache.evict_lru(cap).unwrap();
        assert_eq!(stats.active_projects_skipped, 1);
        assert!(active_unit.exists(), "active project must be protected");
        assert!(!inactive_unit.exists(), "idle unit should be evicted first");
        assert!(
            inactive_src.exists(),
            "src/ should survive when evicting units/ suffices"
        );

        // Drop lease -> active lease file cleaned up.
        let lease_path = lease_a.path().to_path_buf();
        drop(lease_a);
        assert!(!lease_path.exists());
    }

    #[test]
    fn materialize_file_checks_permissions_and_refuses_symlinks() {
        let dir = TempDir::new("mat");
        let cache = DiskCache::new(&dir.0);

        let mat = cache
            .materialize_file("proj1", "com/example/Foo.java", b"class Foo {}")
            .unwrap();
        assert_eq!(fs::read(&mat).unwrap(), b"class Foo {}");

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            let mode = fs::metadata(&mat).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600);

            // Symlink inside src/ must be refused.
            let outside = dir.0.join("outside.txt");
            fs::write(&outside, b"secret").unwrap();
            let link_path = cache
                .project_src_dir("proj1")
                .unwrap()
                .join("com/example/Link.java");
            std::os::unix::fs::symlink(&outside, &link_path).unwrap();
            assert!(matches!(
                cache.materialize_file("proj1", "com/example/Link.java", b"evil"),
                Err(CacheError::UnsafePath { .. })
            ));
            assert_eq!(fs::read(&outside).unwrap(), b"secret");
        }

        // Traversal rejected.
        assert!(
            cache
                .materialize_file("proj1", "../escape.java", b"bad")
                .is_err()
        );
    }

    #[test]
    fn hostile_dxu_length_prefix_bomb_and_oversized_meta_return_miss() {
        let dir = TempDir::new("hostile-dxu");
        let cache = DiskCache::new(&dir.0);

        // Craft a valid compressed DXU frame whose decompressed binary payload claims
        // u32::MAX entries in SourceMap.spans inside a tiny 24-byte buffer.
        let mut crafted = BinWriter::new();
        crafted.write_u32(1); // unit_id
        crafted.write_u32(0); // top_class
        crafted.write_str("class A {}").unwrap(); // text
        crafted.write_u32(u32::MAX); // bogus SourceMap.spans count (OOM bomb!)
        let framed = wrap_compressed_frame(DXU_MAGIC, &crafted.buf);

        let dxu_path = cache
            .project_dir("proj_bomb")
            .unwrap()
            .join("units")
            .join("bomb.dxu");
        fs::create_dir_all(dxu_path.parent().unwrap()).unwrap();
        fs::write(&dxu_path, &framed).unwrap();

        // Must cleanly return Ok(None) without panicking or attempting a huge allocation.
        assert!(cache.read_unit("proj_bomb", "bomb").unwrap().is_none());

        // Craft a second bomb claiming count = remaining (e.g. 5000 items of 13-byte SourceSpan
        // inside a 5000-byte payload) — must fail MIN_SOURCE_SPAN_BYTES check immediately.
        let mut crafted2 = BinWriter::new();
        crafted2.write_u32(1);
        crafted2.write_u32(0);
        crafted2.write_str("").unwrap();
        crafted2.write_u32(5000);
        crafted2.buf.extend(std::iter::repeat_n(0u8, 5000));
        let framed2 = wrap_compressed_frame(DXU_MAGIC, &crafted2.buf);
        fs::write(&dxu_path, &framed2).unwrap();
        assert!(cache.read_unit("proj_bomb", "bomb").unwrap().is_none());

        // Oversized meta.json (> MAX_META_BYTES) returns Ok(None) cleanly.
        let meta_path = cache.project_dir("proj_bomb").unwrap().join("meta.json");
        fs::write(&meta_path, vec![b' '; MAX_META_BYTES + 16]).unwrap();
        assert!(cache.read_project_meta("proj_bomb").unwrap().is_none());

        #[cfg(unix)]
        {
            // Symlinked .dxu must be rejected as Ok(None).
            let outside = dir.0.join("outside.dxu");
            let unit = sample_unit();
            let valid = cache.write_unit("proj_bomb", "valid", &unit).unwrap();
            fs::copy(&valid, &outside).unwrap();
            let link_dxu = cache
                .project_dir("proj_bomb")
                .unwrap()
                .join("units")
                .join("linked.dxu");
            std::os::unix::fs::symlink(&outside, &link_dxu).unwrap();
            assert!(cache.read_unit("proj_bomb", "linked").unwrap().is_none());
        }
    }

    #[cfg(unix)]
    #[test]
    fn evict_lru_never_follows_symlinks_to_delete_external_files() {
        let dir = TempDir::new("evict-symlink");
        let cache = DiskCache::new(dir.0.join("cache"));
        let outside_dir = dir.0.join("outside_victim");
        fs::create_dir_all(&outside_dir).unwrap();
        let victim_file = outside_dir.join("important.txt");
        fs::write(&victim_file, vec![b'X'; 4096]).unwrap();

        // 1. Symlinked project directory under v1/projects/.
        let projects_dir = cache.projects_dir();
        fs::create_dir_all(&projects_dir).unwrap();
        std::os::unix::fs::symlink(&outside_dir, projects_dir.join("evil_proj")).unwrap();

        // 2. Real project with symlinked units/ pointing to outside_dir.
        let real_proj = cache.project_dir("real_proj").unwrap();
        fs::create_dir_all(&real_proj).unwrap();
        std::os::unix::fs::symlink(&outside_dir, real_proj.join("units")).unwrap();

        // 3. Symlinked file inside real_proj/src/ pointing to victim_file.
        let src_dir = real_proj.join("src");
        fs::create_dir_all(&src_dir).unwrap();
        std::os::unix::fs::symlink(&victim_file, src_dir.join("victim.java")).unwrap();

        let _stats = cache.evict_lru(0).unwrap();
        assert!(
            victim_file.exists(),
            "evict_lru must never follow symlinks to delete external files"
        );
        assert_eq!(fs::read(&victim_file).unwrap().len(), 4096);
    }

    #[test]
    fn evict_lru_skips_tmp_files_and_fresh_blobs_and_snapshot_validates_blob_len() {
        let dir = TempDir::new("evict-blobs");
        let cache = DiskCache::new(dir.0.join("cache"));

        // Create a real blob via snapshot_input.
        let src = dir.0.join("input.dex");
        let payload = vec![0xABu8; 4096];
        fs::write(&src, &payload).unwrap();
        let snap = cache.snapshot_input(&src, 0).unwrap();
        let blob_path = snap.blob_path.unwrap();
        assert!(blob_path.exists());

        // Create an in-flight .blob.tmp file alongside it.
        let tmp_blob = cache.blobs_dir().join(".blob.tmp.9999.0");
        fs::write(&tmp_blob, vec![0xCDu8; 4096]).unwrap();

        // Evicting with cap=0 must skip both the in-flight .tmp. file and the fresh blob.
        let _ = cache.evict_lru(0).unwrap();
        assert!(
            tmp_blob.exists(),
            "in-flight .tmp. blob must not be evicted"
        );
        assert!(
            blob_path.exists(),
            "fresh blob (< ACTIVE_LEASE_TTL) must not be evicted"
        );

        // Corrupt the pre-existing blob to a mismatched length -> next snapshot_input replaces it.
        fs::write(&blob_path, b"truncated").unwrap();
        let snap2 = cache.snapshot_input(&src, 0).unwrap();
        assert_eq!(snap2.len, payload.len() as u64);
        assert_eq!(&*snap2.bytes, payload.as_slice());
        assert_eq!(
            fs::metadata(&blob_path).unwrap().len(),
            payload.len() as u64
        );
    }

    #[test]
    fn concurrent_materialize_file_in_same_new_package_succeeds() {
        let dir = TempDir::new("concurrent-mat");
        let cache = DiskCache::new(dir.0.join("cache"));
        let threads = 8usize;
        let mut handles = Vec::new();
        for i in 0..threads {
            let c = cache.clone();
            handles.push(std::thread::spawn(move || {
                let rel = format!("com/example/fresh/nested/pkg/Class{i}.java");
                let body = format!("class Class{i} {{}}");
                let p = c
                    .materialize_file("proj_conc", &rel, body.as_bytes())
                    .unwrap();
                assert_eq!(fs::read(&p).unwrap(), body.as_bytes());
            }));
        }
        for h in handles {
            h.join().unwrap();
        }
    }

    #[test]
    fn project_meta_with_spec_round_trip_and_legacy_defaults() {
        let dir = TempDir::new("meta-spec");
        let cache = DiskCache::new(dir.0.join("cache"));

        let meta = ProjectMeta {
            project_id: "0123456789abcdef".to_owned(),
            input_path: "/tmp/app.apk".to_owned(),
            input_sha256: "a".repeat(64),
            tool_version: "0.1.0".to_owned(),
            target: "kotlin".to_owned(),
            last_used_unix: 1_700_000_000,
        };

        // 1. Legacy 6-field meta.json reads cleanly with default ProjectSpecMeta.
        cache.write_project_meta(&meta.project_id, &meta).unwrap();
        let (legacy_meta, legacy_spec) = cache
            .read_project_meta_with_spec(&meta.project_id)
            .unwrap()
            .unwrap();
        assert_eq!(legacy_meta, meta);
        assert_eq!(legacy_spec, ProjectSpecMeta::default());

        // 2. Full ProjectSpecMeta round-trip preserves all fields.
        let spec = ProjectSpecMeta {
            no_tidy: true,
            rename_short: true,
            compose_plain: true,
            verify: Some("enforce".to_owned()),
            plugins: vec!["strdec".to_owned()],
            plugin_options: vec![("strdec.key".to_owned(), "42".to_owned())],
            kotlin_libraries: vec!["/libs/stdlib.jar".to_owned()],
            export_input_path: Some("/tmp/orig.apk".to_owned()),
            project_file: Some("/tmp/app.dexrs-project.json".to_owned()),
        };
        cache
            .write_project_meta_with_spec(&meta.project_id, &meta, &spec)
            .unwrap();
        let (loaded_meta, loaded_spec) = cache
            .read_project_meta_with_spec(&meta.project_id)
            .unwrap()
            .unwrap();
        assert_eq!(loaded_meta, meta);
        assert_eq!(loaded_spec, spec);
        assert_eq!(
            cache.read_project_meta(&meta.project_id).unwrap().unwrap(),
            meta
        );
    }

    #[test]
    fn stale_v1_dxu_frame_returns_cache_miss() {
        let dir = TempDir::new("stale-v1");
        let cache = DiskCache::new(&dir.0);

        let unit = sample_unit();
        let dxu_path = cache.write_unit("proj_v1", "unit_0001", &unit).unwrap();
        assert_eq!(
            cache.read_unit("proj_v1", "unit_0001").unwrap().as_ref(),
            Some(&unit)
        );

        // Rewrite header version field (bytes 4..8) from CACHE_FORMAT_VERSION (2) back to 1.
        let mut raw = fs::read(&dxu_path).unwrap();
        assert_eq!(
            u32::from_le_bytes(raw[4..8].try_into().unwrap()),
            CACHE_FORMAT_VERSION
        );
        raw[4..8].copy_from_slice(&1u32.to_le_bytes());
        fs::write(&dxu_path, &raw).unwrap();

        assert!(cache.read_unit("proj_v1", "unit_0001").unwrap().is_none());
    }
}
