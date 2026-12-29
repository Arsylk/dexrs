//! Multi-project on-demand decompiler engine and stack-scoped project supervisor actor
//! (`docs/DAEMON.md` §3).
//!
//! [`ProjectManager`] inflates the embedded Android framework [`ClassSet`] once per process,
//! tracks registered projects in a [`RwLock`]-guarded registry (persisting [`ProjectSpec`]
//! metadata across idle actor eviction so subsequent requests re-activate transparently),
//! and hosts each active project inside a safe stack-scoped supervisor thread
//! (`std::thread::scope`, `#![forbid(unsafe_code)]`) with dedicated **fast** (Level-1 &
//! warm cache) and **compute** (Level-2 `plan`, `replan_aliases`, cold `decompile_unit`)
//! worker lanes.

use dexrs_plugin::limits::limits;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};
use std::fmt::{self, Write as _};
use std::fs::{self, File};
use std::io::{self, Read as _};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, LazyLock, Mutex, OnceLock, RwLock, mpsc};
use std::thread::{self, JoinHandle};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use rayon::prelude::*;

use dexrs_ast::{
    AliasTable, ClassAlias, ClassNesting, MemberKey, NameEnv, NavSpan, NavSpans, NavTarget,
    Provenance, ResourceAnnotations, SourceMap, SourceSpan, SpanId, Tier, UserComments,
};
use dexrs_container::{Artifact, ArtifactKind, Bytes, DexEntry, classes_dex_number};
use dexrs_decompile::{
    DecompileOptions, FileKey, Hooks, KotlinGroupMember, OutputTarget, StageRun, UnitOutput,
    UserRenames, VerifyMode, assemble_kotlin_group, can_merge_kotlin_group, decompile_unit,
    is_valid_user_identifier, kotlin_facade_simple, kotlin_file_stem, plan_cancellable,
    plan_file_paths, replan_aliases, stage_records,
};
use dexrs_idioms::{Plan, RefKey, UnitId, referring_classes};
use dexrs_ir::Fuel;
use dexrs_json::JsonValue;
use dexrs_model::classset::ClassSet;
use dexrs_model::{
    ChainEnd, ClassDef, ClassId, CodeUnit, FieldId, InvokeKind, MethodId, Overridden, Program,
    Resolution, Role, Site, TypeId,
};
use dexrs_plugin::{
    EvalApkContext, EvalCallerOverride, EvalDexSource, EvalHttpMock, EvalMethodOverride, EvalMock,
    EvalOptions, EvalOverlay, EvalReport, EvalRequest, EvalResponse, EvalSessionCallRequest,
    EvalSessionCloseResult, EvalSessionOpenResult, EvalSetupCall, EvalWire, PluginOptions,
    WireValue, extract_apk_sig_block_certs, extract_pkcs7_certs,
};
use dexrs_verify::Verdict;
use sha2::{Digest, Sha256};

use crate::arsc::{
    MAX_ARSC_BYTES, ResourceEntry, ResourceTable, parse_arsc, parse_resources_from_artifact,
};
use crate::axml::{
    AndroidManifest, decode_axml_to_xml, is_axml_bytes, parse_axml, parse_manifest_from_artifact,
};
use crate::cache::{
    CACHE_FORMAT_VERSION, CACHE_LAYOUT_VERSION, CacheError, CachedClassReport, CachedFold,
    CachedKotlinParts, CachedLocalNavSpan, CachedMethodReport, CachedMethodVerdict, CachedSmali,
    CachedUnit, DEFAULT_INLINE_LIMIT_BYTES, DiskCache, ProjectLease, ProjectMeta, ProjectSpecMeta,
    SnapshottedInput,
};
use crate::edits::{
    CommentKind, EditDelta, EditsDiff, EditsError, ProjectEdits, RenameKind, SidecarStore,
    sanitize_comment, validate_identifier,
};
use crate::filter::{
    AllowedClassBitSet, CompiledFilter, FilterConfig, FilterMode, PackageFilterStats, PackageRegex,
};
use crate::hooks::{HookFactory, HookSession, NoopHookFactory};
use crate::index::{
    AndroidComponent, ArchiveEntry, CallGraph, CallGraphDirection, ClassFilter, ClassOutline,
    ClassSummary, DexEntrySummary, HierarchyNode, Level1Index, PackageSummary, PackageTreeEntry,
    PagedResult, StringMatchMode, StringSearchResult, SymbolKindFilter, SymbolMatch, XrefEntry,
    XrefResult, XrefSource, XrefTarget, glob_match,
};
use crate::index_ext::{
    CallPathOptions, CallPathResult, CallQuery, ConstantIndex, ConstantQuery, ConstantSearchResult,
    FindCallsResult, find_call_path as run_find_call_path, find_calls as run_find_calls,
};
use crate::line_index::{LineIndex, Position, Range};
use crate::mappings::{
    MappingFormat, MappingImportOptions, MappingImportReport, export_mappings as render_mappings,
    import_mappings as run_import_mappings,
};
use crate::uri::{PathDisambiguator, path_to_uri, uri_to_path};

/// Default maximum number of resident in-memory project actors before LRU eviction.
pub const DEFAULT_MAX_RESIDENT_PROJECTS: usize = 4;

/// Default maximum number of decompiled files/units cached in RAM per project.
pub const DEFAULT_MAX_CACHED_UNITS: usize = 512;

/// Default `DecompileOptions::keep_stage_irs` bound inside the server engine.
pub const DEFAULT_KEEP_STAGE_IRS: usize = 512;

/// Default number of fast-lane worker threads per project actor.
pub const DEFAULT_FAST_LANE_THREADS: usize = 2;

/// Default number of compute-lane worker threads per project actor.
pub const DEFAULT_COMPUTE_LANE_THREADS: usize = 2;

type FrameworkEntry = Result<(Arc<ClassSet>, [u8; 32]), String>;

/// Process-wide embedded framework class set + its SHA-256 digest, inflated at most once.
static EMBEDDED_FRAMEWORK: LazyLock<FrameworkEntry> = LazyLock::new(|| {
    let set = dexrs_decompile::embedded_framework().map_err(|e| e.to_string())?;
    let digest: [u8; 32] = Sha256::digest(set.as_bytes()).into();
    Ok((Arc::new(set), digest))
});

/// Immutable 16-hex content-derived identifier for a loaded project (`docs/DAEMON.md` §1, §3.1).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ProjectId(Box<str>);

impl ProjectId {
    /// Validates and wraps a project identifier string (16 lowercase hex digits).
    pub fn parse(raw: impl AsRef<str>) -> Result<Self, ProjectError> {
        let s = raw.as_ref();
        if s.len() != 16 || !s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) {
            return Err(ProjectError::InvalidInput(format!(
                "invalid project_id `{s}`: expected 16 lowercase hex characters"
            )));
        }
        Ok(Self(s.into()))
    }

    /// Returns the identifier string slice.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl AsRef<str> for ProjectId {
    fn as_ref(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for ProjectId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Configuration for opening a project (`docs/DAEMON.md` §3.3).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProjectSpec {
    /// Input path: single `.apk`/`.dex`/`.jar`/`.zip`, unpacked APK directory containing
    /// `classes*.dex`/`base.apk`, or existing `dexrs export` directory containing `report.json`.
    pub path: PathBuf,
    /// Optional original APK/DEX paired with an existing `dexrs export` directory.
    pub input_path: Option<PathBuf>,
    /// Output language target (`Java` or `Kotlin`).
    pub target: OutputTarget,
    /// Optional explicit verifier mode (`None` uses the target default).
    pub verify: Option<VerifyMode>,
    /// Disable readability tidy passes (`--no-tidy`).
    pub no_tidy: bool,
    /// Rename short/long obfuscated identifiers (`--rename-short`).
    pub rename_short: bool,
    /// Send composable units to Java (`--compose-plain`).
    pub compose_plain: bool,
    /// Enabled plugin identifiers.
    pub plugins: Vec<String>,
    /// Plugin `-P` option pairs (`<plugin>.<option>`, `value`).
    pub plugin_options: Vec<(String, String)>,
    /// Additional Kotlin library classpath JARs (`--kotlin-lib`).
    pub kotlin_libraries: Vec<PathBuf>,
    /// Optional explicit sidecar `.dexrs-project.json` file path.
    pub project_file: Option<PathBuf>,
}

impl ProjectSpec {
    /// Creates a [`ProjectSpec`] with default Java decompilation options for `path`.
    #[must_use]
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self {
            path: path.into(),
            input_path: None,
            target: OutputTarget::Java,
            verify: None,
            no_tidy: false,
            rename_short: false,
            compose_plain: false,
            plugins: Vec::new(),
            plugin_options: Vec::new(),
            kotlin_libraries: Vec::new(),
            project_file: None,
        }
    }
}

/// Errors returned by [`ProjectManager`] operations.
#[derive(Debug)]
#[non_exhaustive]
pub enum ProjectError {
    /// No project with the requested [`ProjectId`] is registered.
    NotFound(ProjectId),
    /// No projects are currently open (when `project_id` was omitted).
    NoActiveProjects,
    /// Multiple projects are open and `project_id` was omitted.
    AmbiguousProject(Vec<ProjectSummary>),
    /// Invalid user input path, descriptor, or parameter.
    InvalidInput(String),
    /// Filesystem I/O failure.
    Io {
        /// Affected path.
        path: PathBuf,
        /// Underlying OS error.
        source: io::Error,
    },
    /// Container/APK/DEX loading error.
    Container(String),
    /// DEX/Program model error.
    Model(String),
    /// Decompilation or framework error.
    Decompile(String),
    /// Disk cache error.
    Cache(CacheError),
    /// Sidecar edits error.
    Edits(EditsError),
    /// Plugin resolution or runtime error.
    Plugin(String),
    /// Requested class, method, field, or URI was not found in the project.
    SymbolNotFound(String),
    /// Invalid or disallowed rename (such as framework/external override group or keyword).
    InvalidRename(String),
    /// Request was cancelled cooperatively via its [`AtomicBool`] token.
    Cancelled,
    /// Underlying project state changed mid-flight (such as an edit revision bump).
    ContentModified,
    /// The project's supervisor actor was closed before replying.
    ActorClosed,
}

impl fmt::Display for ProjectError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotFound(id) => write!(f, "unknown project `{id}`"),
            Self::NoActiveProjects => f.write_str("no project is open; call open_project first"),
            Self::AmbiguousProject(list) => write!(
                f,
                "multiple projects are open ({}); specify `project_id`",
                list.len()
            ),
            Self::InvalidInput(msg) => write!(f, "invalid input: {msg}"),
            Self::Io { path, source } => write!(f, "{}: {source}", path.display()),
            Self::Container(msg) => write!(f, "container error: {msg}"),
            Self::Model(msg) => write!(f, "model error: {msg}"),
            Self::Decompile(msg) => write!(f, "decompile error: {msg}"),
            Self::Cache(err) => write!(f, "cache error: {err}"),
            Self::Edits(err) => write!(f, "edits error: {err}"),
            Self::Plugin(msg) => write!(f, "plugin error: {msg}"),
            Self::SymbolNotFound(msg) => write!(f, "symbol not found: {msg}"),
            Self::InvalidRename(msg) => write!(f, "invalid rename: {msg}"),
            Self::Cancelled => f.write_str("request cancelled"),
            Self::ContentModified => f.write_str("project content modified during request"),
            Self::ActorClosed => f.write_str("project actor closed"),
        }
    }
}

impl std::error::Error for ProjectError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io { source, .. } => Some(source),
            Self::Cache(err) => Some(err),
            Self::Edits(err) => Some(err),
            _ => None,
        }
    }
}

impl From<CacheError> for ProjectError {
    fn from(value: CacheError) -> Self {
        Self::Cache(value)
    }
}

impl From<EditsError> for ProjectError {
    fn from(value: EditsError) -> Self {
        Self::Edits(value)
    }
}

/// How the project's input was supplied (`docs/DAEMON.md` §3.3).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProjectInputKind {
    /// A single `.apk`, `.dex`, `.jar`, or `.zip` artifact.
    SingleFile,
    /// An unpacked directory containing `classes*.dex` or `base.apk`.
    UnpackedDir,
    /// An existing `dexrs export` directory containing `report.json`.
    ExportDir {
        /// Whether a backing APK/DEX binary was also attached.
        has_input: bool,
    },
}

/// Readiness state of a project's analysis pipeline (`docs/DAEMON.md` §1).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Readiness {
    /// Level-1 index is ready (symbols, strings, xrefs, hierarchy, outlines, smali).
    Indexed,
    /// Level-2 whole-program planning is currently running on the compute lane.
    Planning,
    /// Level-2 plan is ready; units decompile and cache on demand.
    Planned,
    /// Level-2 planning failed with an error message.
    PlanFailed(String),
}

impl Readiness {
    /// Wire tag string for status/summary JSON output.
    #[must_use]
    pub const fn as_str(&self) -> &'static str {
        match self {
            Self::Indexed => "indexed",
            Self::Planning => "planning",
            Self::Planned => "planned",
            Self::PlanFailed(_) => "plan_failed",
        }
    }
}

/// High-level summary of a registered project returned by `open_project` and `list_projects`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProjectSummary {
    /// Content-derived 16-hex identifier.
    pub id: ProjectId,
    /// Short display name (for example `app.apk` or `classes.dex`).
    pub name: String,
    /// Canonical input path.
    pub input_path: PathBuf,
    /// Input classification.
    pub input_kind: ProjectInputKind,
    /// Full 64-hex SHA-256 of the project's input.
    pub input_sha256: String,
    /// Configured decompilation target language.
    pub target: OutputTarget,
    /// Enabled plugin identifiers.
    pub plugins: Vec<String>,
    /// Configured plugin options (`key -> value`).
    pub plugin_options: BTreeMap<String, String>,
    /// Number of loaded DEX entries.
    pub dex_count: usize,
    /// Number of defined classes.
    pub class_count: usize,
    /// Number of defined methods.
    pub method_count: usize,
    /// Number of classes carrying `@kotlin.Metadata`.
    pub kotlin_class_count: usize,
    /// Current readiness level.
    pub readiness: Readiness,
    /// Whether the project's actor is currently resident in memory.
    pub resident: bool,
    /// Active `.dexrs-project.json` sidecar path.
    pub project_file: PathBuf,
    /// Directory where decompiled `.java`/`.kt` files are materialized on disk.
    pub src_root: PathBuf,
    /// Current edits revision counter.
    pub edits_revision: u64,
    /// Number of decompiled files currently cached in RAM.
    pub cached_units: usize,
    /// Total planned units once Level 2 finishes (`None` before planning).
    pub total_units: Option<usize>,
}

/// Progress snapshot of eager background full-project export (`dexrs/exportAll` / `--export-all`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BackgroundExportStatus {
    /// Whether the background export worker is currently running.
    pub running: bool,
    /// Whether all planned files have been exported to `src_root`.
    pub done: bool,
    /// Number of files materialized so far in the current/completed export pass.
    pub exported_files: usize,
    /// Total planned files to materialize (`0` while Level-2 planning has not completed yet).
    pub total_files: usize,
}

/// Detailed status for one project (`dexrs/status`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProjectStatus {
    /// Summary metadata.
    pub summary: ProjectSummary,
    /// DEX/model anomalies recorded during loading.
    pub anomalies: Vec<String>,
    /// Plan error message, if Level-2 planning failed.
    pub plan_error: Option<String>,
    /// Maximum cached files/units allowed in memory for this project.
    pub max_cached_units: usize,
    /// Number of Kotlin units once Level 2 finishes (0 under Java target).
    pub kotlin_units: usize,
    /// Monotonic revision counter bumped only on plan-level symbol renames (classes, fields,
    /// methods), not on comment or local-variable edits.
    pub alias_plan_revision: u64,
    /// Background full-project export status.
    pub background_export: BackgroundExportStatus,
}

/// One `ACC_NATIVE` JNI method entry returned in [`ApkInfo`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NativeMethodInfo {
    /// Method identifier.
    pub method_id: MethodId,
    /// Declaring class identifier.
    pub class_id: ClassId,
    /// Full DEX method descriptor.
    pub descriptor: Box<str>,
}

/// Structural APK/DEX overview returned by [`ProjectManager::apk_info`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ApkInfo {
    /// Loaded DEX entries in load order.
    pub dex_entries: Vec<DexEntrySummary>,
    /// Program/DEX anomalies.
    pub anomalies: Vec<String>,
    /// Paginated APK/ZIP archive entries (empty when `include_archive_entries` is false).
    pub archive_entries: PagedResult<ArchiveEntry>,
    /// Discovered Android components (`Activity`, `Service`, etc.).
    pub android_components: Vec<AndroidComponent>,
    /// All `ACC_NATIVE` JNI methods.
    pub native_methods: Vec<NativeMethodInfo>,
    /// Decoded binary `AndroidManifest.xml`, when present in an APK/ZIP or unpacked directory.
    pub manifest: Option<AndroidManifest>,
    /// Resolved `resources.arsc` entry for `manifest.network_security_config`, when present.
    pub network_security_config_resource: Option<ResourceEntry>,
    /// Total number of decoded `resources.arsc` entries (`0` if absent).
    pub resource_count: usize,
}

/// Active package filter configuration, manifest package, and visibility statistics.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FilterState {
    /// Persisted filter configuration (presets, regexes, saved presets, MRU history).
    pub config: FilterConfig,
    /// Manifest `package` name used by the `app_only` built-in preset, if known.
    pub app_package: Option<String>,
    /// Effective filter evaluation mode.
    pub mode: FilterMode,
    /// Class/package visibility statistics under the compiled filter.
    pub stats: PackageFilterStats,
    /// Current persisted sidecar revision number.
    pub revision: u64,
}

/// Paginated package tree result returned by [`ProjectManager::list_packages_tree`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PackageTreeResult {
    /// Paginated package entries carrying visibility and exclusion metadata.
    pub page: PagedResult<PackageTreeEntry>,
    /// Overall class/package visibility statistics under the active filter.
    pub stats: PackageFilterStats,
    /// Active filter mode.
    pub mode: FilterMode,
}

/// Outcome of [`ProjectManager::import_mappings`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MappingImportOutcome {
    /// Detailed import statistics (counts applied, skipped, not found, warnings).
    pub report: MappingImportReport,
    /// Persisted sidecar edit transition (new revision and affected/invalidated files).
    pub edit: EditResult,
}

/// Per-buffer temporary decompilation overrides for [`ProjectManager::decompile_with_overrides`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BufferDecompileOverrides {
    /// Optional target language override (`Java` or `Kotlin`).
    pub target: Option<OutputTarget>,
    /// Optional readability tidy override (`Some(true)` disables tidy passes).
    pub no_tidy: Option<bool>,
    /// Optional short-name renaming override (`--rename-short`).
    pub rename_short: Option<bool>,
    /// Optional composable plain-Java override (`--compose-plain`).
    pub compose_plain: Option<bool>,
}

impl BufferDecompileOverrides {
    /// Whether no override field is set.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.target.is_none()
            && self.no_tidy.is_none()
            && self.rename_short.is_none()
            && self.compose_plain.is_none()
    }
}

/// Result of [`ProjectManager::decompile_with_overrides`], carrying both the decompiled file
/// and the effective options that produced it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReconfiguredFile {
    /// Decompiled source file with navigation metadata.
    pub file: Arc<MaterializedFile>,
    /// Effective output target (`Java` or `Kotlin`).
    pub target: OutputTarget,
    /// Effective `no_tidy` setting (`true` when readability tidy passes were disabled).
    pub no_tidy: bool,
    /// Effective `rename_short` setting.
    pub rename_short: bool,
    /// Effective `compose_plain` setting.
    pub compose_plain: bool,
}

/// Maximum resource IDs accepted in a single [`ProjectManager::resolve_resources_batch`] call.
pub const MAX_RESOURCE_BATCH_IDS: usize = 512;

/// Default maximum bytes read by [`ProjectManager::read_archive_entry`] (256 KiB).
pub const DEFAULT_ARCHIVE_READ_BYTES: usize = 256 * 1024;

/// Hard upper bound on bytes read by [`ProjectManager::read_archive_entry`] (2 MiB).
pub const MAX_ARCHIVE_READ_BYTES: usize = 2 * 1024 * 1024;

/// Default fuel budget for interactive method evaluation (`eval_method` / `dexrs/eval`).
pub const DEFAULT_EVAL_MAX_FUEL: u64 = 100_000;

/// Hard upper bound on fuel budget accepted by server interactive evaluation.
pub const MAX_EVAL_FUEL: u64 = 2_000_000_000;

/// Default call-stack depth for interactive method evaluation.
pub const DEFAULT_EVAL_MAX_DEPTH: usize = 32;

/// Hard upper bound on call-stack depth accepted by server interactive evaluation.
pub const MAX_EVAL_DEPTH: usize = 64;

/// Hard upper bound on a single APK asset read through [`EvalApkContext::read_asset`] (4 MiB).
pub const MAX_EVAL_ASSET_BYTES: usize = 4 * 1024 * 1024;

/// Hard upper bound on `trace_limit` enforced on remote/restricted sessions
/// (`allow_host_overlay_paths == false`).
pub use crate::eval_json::MAX_REMOTE_TRACE_LIMIT;

/// Hard upper bound on a single `META-INF/*.RSA`/`*.DSA`/`*.EC` read for signing certificate
/// extraction (1 MiB).
const MAX_SIGNING_CERT_ENTRY_BYTES: usize = 1024 * 1024;

/// Maximum number of signing certificates retained per APK.
const MAX_SIGNING_CERTS: usize = 16;

/// Maximum number of `META-INF` signature block files scanned per APK.
const MAX_SIGNING_CERT_FILES: usize = 16;

/// Maximum number of ARM64 native library basenames returned by [`EvalApkContext::list_native_libs`].
const MAX_NATIVE_LIBS_LIST: usize = 256;

/// Hard upper bound on a single APK entry read through [`EvalApkContext::read_apk_entry`] or
/// [`EvalApkContext::raw_resource`] (16 MiB, matching `dexrs-vm`'s `HEAP_LIMIT`).
const MAX_APK_ENTRY_BYTES: usize = 16 * 1024 * 1024;

/// Maximum number of APK entry paths returned by [`EvalApkContext::list_apk_entries`].
const MAX_APK_ENTRIES_LIST: usize = 4_096;

/// Maximum relative byte length accepted for an APK entry path by [`validate_apk_entry_path`].
const MAX_APK_ENTRY_PATH_BYTES: usize = 1024;

/// Maximum directory recursion depth when listing entries in an unpacked APK directory.
const MAX_APK_WALK_DEPTH: usize = 32;

/// Target selector for [`ProjectManager::eval_method`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EvalMethodTarget {
    /// Full DEX method descriptor (for example `La/b/Foo;->decrypt(Ljava/lang/String;)Ljava/lang/String;`).
    FullDescriptor(String),
    /// Class name/descriptor + method name + optional prototype descriptor (`(I)I`).
    ByClassAndName {
        /// Class DEX descriptor (`La/b/Foo;`) or dotted Java name (`a.b.Foo`).
        class: String,
        /// Method name (for example `decrypt`).
        name: String,
        /// Optional method prototype descriptor (for example `(Ljava/lang/String;)Ljava/lang/String;`).
        descriptor: Option<String>,
    },
}

/// High-level interactive evaluation parameters passed to [`ProjectManager::eval_method`]
/// and [`ProjectManager::eval_method_report`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EvalMethodParams {
    /// Target method selector.
    pub target: EvalMethodTarget,
    /// Arguments in declaration order (receiver first for instance methods).
    pub args: Vec<WireValue>,
    /// User-supplied member mocks applied during this evaluation.
    pub mocks: Vec<EvalMock>,
    /// Maximum fuel budget (`0` defaults to [`DEFAULT_EVAL_MAX_FUEL`], clamped to [`MAX_EVAL_FUEL`]).
    pub max_fuel: u64,
    /// Maximum call-stack depth (`0` defaults to [`DEFAULT_EVAL_MAX_DEPTH`], clamped to [`MAX_EVAL_DEPTH`]).
    pub max_depth: usize,
    /// Whether the JVM helper may be consulted for allowlisted JDK members.
    pub use_jdk_helper: bool,
    /// Whether to record a call trace in [`EvalResponse::trace`].
    pub trace_calls: bool,
    /// Optional synthetic caller frame prepended to the call stack.
    pub caller: Option<EvalCallerOverride>,
    /// Optional Android API minimum level (`None` inherits manifest `minSdkVersion` or `21`).
    pub min_sdk: Option<u32>,
    /// Whether `android.util.Log` and `System.out`/`err` are silently stubbed (default `true`).
    pub silent_logging: bool,
    /// Declarative method redirects (`target -> replacement`).
    pub wires: Vec<EvalWire>,
    /// Non-mutating read-only overlays joined in memory alongside the target DEX files.
    pub overlays: Vec<EvalOverlay>,
    /// Optional Android device profile preset (`pixel8pro`, `pixel5`, `s24ultra`, `xiaomi14`).
    pub device: Option<String>,
    /// Whether to bridge `System.loadLibrary` and `ACC_NATIVE` calls to an external `runidbg-cli`
    /// ARM64 emulator subprocess (disabled when `allow_host_overlay_paths` is `false`).
    pub use_runidbg: bool,
    /// Optional explicit path to the `runidbg-cli` binary (auto-discovered when `None`;
    /// disabled when `allow_host_overlay_paths` is `false`).
    pub runidbg_path: Option<PathBuf>,
    /// Ordered setup calls run in the same stateful `SandboxSession` before the main target call.
    pub setup_calls: Vec<EvalSetupCall>,
    /// Maximum call-trace entries recorded (`None` = unlimited, bounded only by `max_fuel`;
    /// defaults to `Some(dexrs_plugin::DEFAULT_EVAL_TRACE_LIMIT)` = `Some(8_192)`).
    pub trace_limit: Option<usize>,
    /// When `true`, only record calls targeting program/overlay DEX methods (skip JDK/framework).
    pub trace_program_only: bool,
    /// Substring include filters applied before buffering trace entries (OR-matched).
    pub trace_include: Vec<String>,
    /// Substring exclude filters applied before buffering trace entries (wins over `trace_include`).
    pub trace_exclude: Vec<String>,
    /// Method descriptor/substring patterns whose arguments and return values are tapped into
    /// [`EvalReport::events`] as `call_capture` records.
    pub capture_calls: Vec<String>,
    /// Optional canned offline HTTP responses matched by URL prefix/substring when sandboxed
    /// code reads from `HttpURLConnection.getInputStream()`.
    pub http_mocks: Vec<EvalHttpMock>,
    /// Class/package wildcard noop mock patterns (e.g. `"io.sentry.**"`, `"com.foo.Bar.*"`).
    pub wildcard_mocks: Vec<String>,
    /// Initial VFS overrides: `Some(bytes)` seeds a file at the path, `None` hides/deletes it.
    pub vfs_seeds: Vec<(String, Option<Vec<u8>>)>,
    /// Optional Android package name override.
    pub package_override: Option<String>,
}

impl Default for EvalMethodParams {
    fn default() -> Self {
        Self {
            target: EvalMethodTarget::FullDescriptor(String::new()),
            args: Vec::new(),
            mocks: Vec::new(),
            max_fuel: DEFAULT_EVAL_MAX_FUEL,
            max_depth: DEFAULT_EVAL_MAX_DEPTH,
            use_jdk_helper: crate::eval_json::DEFAULT_USE_JDK_HELPER,
            trace_calls: false,
            caller: None,
            min_sdk: None,
            silent_logging: crate::eval_json::DEFAULT_SILENT_LOGGING,
            wires: Vec::new(),
            overlays: Vec::new(),
            device: None,
            use_runidbg: false,
            runidbg_path: None,
            setup_calls: Vec::new(),
            trace_limit: Some(dexrs_plugin::DEFAULT_EVAL_TRACE_LIMIT),
            trace_program_only: false,
            trace_include: Vec::new(),
            trace_exclude: Vec::new(),
            capture_calls: Vec::new(),
            http_mocks: Vec::new(),
            wildcard_mocks: Vec::new(),
            vfs_seeds: Vec::new(),
            package_override: None,
        }
    }
}

/// Parameters for opening a persistent stateful evaluation session via
/// [`ProjectManager::eval_session_open`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EvalSessionOpenParams {
    /// Optional Android API minimum level (`None` inherits manifest `minSdkVersion` or `21`).
    pub min_sdk: Option<u32>,
    /// Whether `android.util.Log` and `System.out`/`err` are silently stubbed (default `true`).
    pub silent_logging: bool,
    /// Declarative method redirects (`target -> replacement`).
    pub wires: Vec<EvalWire>,
    /// Non-mutating read-only overlays joined in memory alongside the target DEX files.
    pub overlays: Vec<EvalOverlay>,
    /// Optional Android device profile preset (`pixel8pro`, `pixel5`, `s24ultra`, `xiaomi14`).
    pub device: Option<String>,
    /// Whether to bridge `System.loadLibrary` and `ACC_NATIVE` calls to an external `runidbg-cli`
    /// ARM64 emulator subprocess (disabled when `allow_host_overlay_paths` is `false`).
    pub use_runidbg: bool,
    /// Optional explicit path to the `runidbg-cli` binary (auto-discovered when `None`;
    /// disabled when `allow_host_overlay_paths` is `false`).
    pub runidbg_path: Option<PathBuf>,
    /// Ordered setup calls run inside the new stateful session before returning.
    pub setup_calls: Vec<EvalSetupCall>,
    /// Session-wide method descriptor/substring patterns tapped into `captured_events`.
    pub capture_calls: Vec<String>,
    /// Session-wide canned offline HTTP responses matched by URL prefix/substring.
    pub http_mocks: Vec<EvalHttpMock>,
    /// Session-wide default member mocks applied to `setup_calls` and subsequent calls.
    pub mocks: Vec<EvalMock>,
    /// Class/package wildcard noop mock patterns (e.g. `"io.sentry.**"`, `"com.foo.Bar.*"`).
    pub wildcard_mocks: Vec<String>,
    /// Initial VFS overrides: `Some(bytes)` seeds a file at the path, `None` hides/deletes it.
    pub vfs_seeds: Vec<(String, Option<Vec<u8>>)>,
    /// Optional Android package name override.
    pub package_override: Option<String>,
}

impl Default for EvalSessionOpenParams {
    fn default() -> Self {
        Self {
            min_sdk: None,
            silent_logging: crate::eval_json::DEFAULT_SILENT_LOGGING,
            wires: Vec::new(),
            overlays: Vec::new(),
            device: None,
            use_runidbg: false,
            runidbg_path: None,
            setup_calls: Vec::new(),
            capture_calls: Vec::new(),
            http_mocks: Vec::new(),
            mocks: Vec::new(),
            wildcard_mocks: Vec::new(),
            vfs_seeds: Vec::new(),
            package_override: None,
        }
    }
}

/// Parameters for executing one method call inside an open persistent evaluation session via
/// [`ProjectManager::eval_session_call`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EvalSessionCallParams {
    /// Target method selector.
    pub target: EvalMethodTarget,
    /// Arguments in declaration order (receiver first for instance methods).
    pub args: Vec<WireValue>,
    /// User-supplied member mocks applied during this call.
    pub mocks: Vec<EvalMock>,
    /// Maximum fuel budget (`0` defaults to [`DEFAULT_EVAL_MAX_FUEL`], clamped to [`MAX_EVAL_FUEL`]).
    pub max_fuel: u64,
    /// Maximum call-stack depth (`0` defaults to [`DEFAULT_EVAL_MAX_DEPTH`], clamped to [`MAX_EVAL_DEPTH`]).
    pub max_depth: usize,
    /// Whether the JVM helper may be consulted for allowlisted JDK members.
    pub use_jdk_helper: bool,
    /// Whether to record a call trace in [`EvalResponse::trace`].
    pub trace_calls: bool,
    /// Optional synthetic caller frame prepended to the call stack.
    pub caller: Option<EvalCallerOverride>,
    /// Maximum call-trace entries recorded (`None` = unlimited on local sessions; defaults to
    /// `Some(dexrs_plugin::DEFAULT_EVAL_TRACE_LIMIT)` = `Some(8_192)`).
    pub trace_limit: Option<usize>,
    /// When `true`, only record calls targeting program/overlay DEX methods (skip JDK/framework).
    pub trace_program_only: bool,
    /// Substring include filters applied before buffering trace entries (OR-matched).
    pub trace_include: Vec<String>,
    /// Substring exclude filters applied before buffering trace entries (wins over `trace_include`).
    pub trace_exclude: Vec<String>,
    /// Per-call method descriptor/substring patterns tapped into `captured_events`.
    pub capture_calls: Vec<String>,
    /// Per-call canned offline HTTP responses matched by URL prefix/substring.
    pub http_mocks: Vec<EvalHttpMock>,
}

impl Default for EvalSessionCallParams {
    fn default() -> Self {
        Self {
            target: EvalMethodTarget::FullDescriptor(String::new()),
            args: Vec::new(),
            mocks: Vec::new(),
            max_fuel: DEFAULT_EVAL_MAX_FUEL,
            max_depth: DEFAULT_EVAL_MAX_DEPTH,
            use_jdk_helper: crate::eval_json::DEFAULT_USE_JDK_HELPER,
            trace_calls: false,
            caller: None,
            trace_limit: Some(dexrs_plugin::DEFAULT_EVAL_TRACE_LIMIT),
            trace_program_only: false,
            trace_include: Vec::new(),
            trace_exclude: Vec::new(),
            capture_calls: Vec::new(),
            http_mocks: Vec::new(),
        }
    }
}

/// Output encoding requested from [`ProjectManager::read_archive_entry`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ArchiveEntryEncoding {
    /// Automatically decode Android binary XML (`res/xml/*.xml`, `AndroidManifest.xml`), valid
    /// UTF-8 text as `utf8`, and binary blobs as `base64`.
    #[default]
    Auto,
    /// Lossless UTF-8 text (errors if the entry is not valid UTF-8).
    Utf8,
    /// Lowercase hexadecimal byte string.
    Hex,
    /// Standard RFC 4648 Base64 encoding.
    Base64,
    /// Decode Android binary XML (AXML) into indented UTF-8 XML text.
    Axml,
}

impl ArchiveEntryEncoding {
    /// Wire label for this encoding.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Utf8 => "utf8",
            Self::Hex => "hex",
            Self::Base64 => "base64",
            Self::Axml => "axml",
        }
    }
}

/// Decoded payload returned by [`ProjectManager::read_archive_entry`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ArchiveEntryContent {
    /// Archive-relative entry path.
    pub entry: Box<str>,
    /// Effective encoding of `content` (`"utf8"`, `"axml"`, `"hex"`, or `"base64"`).
    pub encoding: &'static str,
    /// Full uncompressed byte length of the entry.
    pub total_bytes: u64,
    /// Number of raw bytes read into `content` (before encoding/XML expansion).
    pub read_bytes: usize,
    /// `true` when the raw entry exceeded `max_bytes` and was truncated.
    pub truncated: bool,
    /// Encoded or decoded textual payload.
    pub content: String,
}

/// External sidecar modification detected by [`ProjectManager::poll_external_sidecar_changes`]
/// or [`ProjectManager::poll_sidecar_updates_since`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExternalSidecarUpdate {
    /// Project whose `.dexrs-project.json` changed on disk.
    pub project_id: ProjectId,
    /// Resulting edit diff and affected file list.
    pub edit: EditResult,
}

/// Class outline combined with active user comments (`get_class_outline`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClassOutlineResult {
    /// Structural Level-1 outline.
    pub outline: ClassOutline,
    /// Optional analyst comment on the class itself.
    pub class_comment: Option<String>,
    /// Analyst comments on fields of this class.
    pub field_comments: BTreeMap<FieldId, String>,
    /// Analyst comments on methods of this class.
    pub method_comments: BTreeMap<MethodId, String>,
}

/// Canonical pre-assigned file entry in the project's deterministic file-path table.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlannedFileEntry {
    /// Identity of the file (`Unit` or Kotlin `Group`).
    pub key: FileKey,
    /// Sanitized, disambiguated path relative to `<cache_root>/v1/projects/<id>/src/`.
    pub rel_path: String,
    /// Absolute filesystem path where this file materializes.
    pub abs_path: PathBuf,
    /// Canonical RFC 8089 `file://` URI for `abs_path`.
    pub uri: String,
    /// Compilation units belonging to this file in `UnitId` order.
    pub units: Vec<UnitId>,
    /// Whether this file prints as Kotlin (`true`) or Java (`false`).
    pub is_kotlin: bool,
}

/// Fully decompiled (and optionally materialized) source file with navigation metadata.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MaterializedFile {
    /// Owning project identifier.
    pub project_id: ProjectId,
    /// File identity (`Unit` or `Group`).
    pub file_key: FileKey,
    /// Canonical relative path under `src/`.
    pub rel_path: String,
    /// Absolute path under `<cache_root>/v1/projects/<id>/src/`.
    pub abs_path: PathBuf,
    /// Canonical RFC 8089 `file://` URI for `abs_path`.
    pub uri: String,
    /// Whether this file is Kotlin (`true`) or Java (`false`).
    pub is_kotlin: bool,
    /// Compilation units contained in this file.
    pub units: Vec<UnitId>,
    /// Primary top-level class of the file.
    pub top_class: ClassId,
    /// Printed Java or Kotlin source text.
    pub text: Box<str>,
    /// Precomputed UTF-16 <-> LSP `(line, character)` index over `text`.
    pub line_index: LineIndex,
    /// UTF-16 source map covering classes, fields, methods, and expressions.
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
    /// Deobfuscation fold records with resolved UTF-16 spans.
    pub folds: Vec<CachedFold>,
    /// Edits revision active when this file was produced.
    pub edits_revision: u64,
    /// Whether the unit payload was served from the `.dxu` disk cache without running
    /// `decompile_unit`.
    pub from_disk_cache: bool,
}

/// Result of [`ProjectManager::decompile_method`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MethodDecompileResult {
    /// Enclosing decompiled file.
    pub file: Arc<MaterializedFile>,
    /// Target method identifier.
    pub method_id: MethodId,
    /// Full DEX method descriptor.
    pub descriptor: Box<str>,
    /// Extracted source code slice for the method.
    pub code: String,
    /// LSP range of the method inside `file.text`, if present in the source map.
    pub range: Option<Range>,
    /// Method decompilation report, if present.
    pub report: Option<CachedMethodReport>,
    /// Verifier verdict for the method, if verification ran.
    pub verdict: Option<CachedMethodVerdict>,
    /// Deobfuscation fold records belonging to this method.
    pub folds: Vec<CachedFold>,
    /// Analyst comment attached to this method, if any.
    pub comment: Option<String>,
    /// Analyst comments attached to bytecode offsets inside this method.
    pub offset_comments: Vec<(CodeUnit, String)>,
}

/// Disassembly output format for [`ProjectManager::disassemble_method`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum DisasmFormat {
    /// Exact `baksmali`-compatible smali with `# @0x<hex>` instruction offsets.
    #[default]
    Smali,
    /// Lifted SSA IR listing (`dexrs_lift::lift_method` + `dexrs_ir::print`).
    Ir,
}

/// Disassembly listing returned by [`ProjectManager::disassemble_class`] or
/// [`ProjectManager::disassemble_method`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DisasmResult {
    /// Format of `text`.
    pub format: DisasmFormat,
    /// Disassembled listing text.
    pub text: String,
    /// Declaring class identifier.
    pub class_id: ClassId,
    /// Method identifier when disassembling a single method.
    pub method_id: Option<MethodId>,
    /// Full DEX class or method descriptor.
    pub descriptor: Box<str>,
}

/// Direction selector for [`ProjectManager::get_xrefs`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum XrefDirection {
    /// Incoming references to the target.
    #[default]
    To,
    /// Outgoing references from the target.
    From,
    /// Both incoming and outgoing references.
    Both,
}

/// Direction selector for [`ProjectManager::get_type_hierarchy`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum HierarchyDirection {
    /// Ancestor superclasses and superinterfaces only.
    Supertypes,
    /// Descendant subclasses and implementers only.
    Subtypes,
    /// Both supertypes and subtypes.
    #[default]
    Both,
}

/// Result of [`ProjectManager::get_type_hierarchy`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TypeHierarchyResult {
    /// Queried type identifier.
    pub root_type: TypeId,
    /// Defined class identifier if the queried type is defined in the DEX program.
    pub root_class: Option<ClassId>,
    /// DEX descriptor of the queried type.
    pub root_descriptor: Box<str>,
    /// Discovered supertypes (empty if `direction == Subtypes`).
    pub supertypes: Vec<HierarchyNode>,
    /// Discovered subtypes (empty if `direction == Supertypes`).
    pub subtypes: Vec<HierarchyNode>,
}

/// One decrypted string constant produced by a Level-2 deobfuscation `StageRun`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DecryptedStringMatch {
    /// Decrypted string text.
    pub value: String,
    /// Method where the constant was folded.
    pub method: MethodId,
    /// Method DEX descriptor.
    pub method_descriptor: Box<str>,
    /// Bytecode code-unit offset.
    pub at: CodeUnit,
    /// Optional assumption or pipeline provenance note.
    pub assumption: Option<Box<str>>,
}

/// Combined result of [`ProjectManager::search_strings`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CombinedStringSearchResult {
    /// Matching strings from the Level-1 DEX string pool.
    pub dex_strings: StringSearchResult,
    /// Matching decrypted strings from the Level-2 `StageRun` (populated when
    /// `include_decrypted` is `true`).
    pub decrypted_strings: Vec<DecryptedStringMatch>,
}

/// Scope for [`ProjectManager::find_fallbacks`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum FallbackScope {
    /// Scan only units currently cached in memory (default, instant, zero cold decompiles).
    #[default]
    Cached,
    /// Decompile and scan every unit in the given dotted package (or subpackages).
    Package(String),
    /// Decompile and scan every unit in the project (cancellable).
    All,
}

/// One degraded, hollowed, or verifier-rejected method reported by
/// [`ProjectManager::find_fallbacks`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FallbackEntry {
    /// Owning compilation unit.
    pub unit_id: UnitId,
    /// Owning file key.
    pub file_key: FileKey,
    /// Canonical relative path of the file.
    pub rel_path: String,
    /// Method identifier.
    pub method_id: MethodId,
    /// Declaring class identifier.
    pub class_id: ClassId,
    /// Full DEX method descriptor.
    pub descriptor: Box<str>,
    /// Printed decompilation tier.
    pub tier: Tier,
    /// Whether this constructor/method was hollowed by a packer.
    pub hollowed: bool,
    /// Fallback reasons in first-occurrence order.
    pub reasons: Vec<Box<str>>,
    /// Diagnostic details corresponding to `reasons`.
    pub details: Vec<Box<str>>,
    /// Verifier rejection summary, if verification rejected this method.
    pub verifier_rejected: Option<Box<str>>,
}

/// Paginated result of [`ProjectManager::find_fallbacks`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FallbackSearchResult {
    /// Matching fallback methods on this page.
    pub items: Vec<FallbackEntry>,
    /// Total matched fallback methods across all pages.
    pub total: usize,
    /// Pagination cursor for the next page, if any.
    pub next_cursor: Option<String>,
    /// Number of units scanned.
    pub scanned_units: usize,
    /// Total number of units in the project (or matching package).
    pub total_units: usize,
    /// Whether the scan stopped early due to cooperative cancellation.
    pub cancelled: bool,
}

/// Affected file metadata returned by [`EditResult`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AffectedFile {
    /// Identity of the invalidated file.
    pub file_key: FileKey,
    /// Relative path under `src/`.
    pub rel_path: String,
    /// Absolute path under `<cache_root>/v1/projects/<id>/src/`.
    pub abs_path: PathBuf,
    /// Canonical RFC 8089 `file://` URI.
    pub uri: String,
}

/// Outcome of [`ProjectManager::apply_rename`], [`ProjectManager::apply_comment`], or
/// [`ProjectManager::sync_sidecar_if_changed`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EditResult {
    /// New persisted sidecar revision number.
    pub revision: u64,
    /// Whether the edit modified the sidecar document.
    pub changed: bool,
    /// Whether the persisted package filter configuration changed.
    pub filters_changed: bool,
    /// Files whose printed output is affected by this edit (evicted from memory cache).
    pub affected_files: Vec<AffectedFile>,
    /// Subset of `affected_files` whose materialized `src/` paths already exist on disk and
    /// need refresh or LSP `WorkspaceEdit` / buffer reload.
    pub open_refresh_paths: Vec<PathBuf>,
}

/// Symbol metadata returned by [`ProjectManager::describe_symbol`] (for LSP hover/def/rename).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SymbolInfo {
    /// Resolved navigation target.
    pub target: NavTarget,
    /// Full DEX descriptor.
    pub descriptor: Box<str>,
    /// Original simple name in DEX.
    pub original_name: Box<str>,
    /// Effective printed name (reflecting aliases and user renames).
    pub printed_name: Box<str>,
    /// Declaring class identifier, if defined in the DEX program.
    pub declaring_class: Option<ClassId>,
    /// Whether the symbol is defined in the DEX program (versus external/framework).
    pub is_defined: bool,
    /// Whether the symbol can be safely renamed by the user.
    pub can_rename: bool,
    /// Active user comment attached to this symbol, if any.
    pub comment: Option<String>,
}

/// Symbol or local resolved under a cursor position in a decompiled file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CursorTarget {
    /// An identifier navigation span (class, type, field, or method).
    Nav {
        /// Exact UTF-16 navigation span.
        span: NavSpan,
        /// Full DEX descriptor of the target symbol.
        descriptor: Box<str>,
        /// Effective printed name of the target symbol.
        printed_name: Box<str>,
    },
    /// A local variable or method parameter span.
    Local {
        /// Exact UTF-16 local navigation span.
        span: CachedLocalNavSpan,
        /// Enclosing method DEX descriptor.
        method_descriptor: Box<str>,
        /// Canonical sidecar key (`<method>#param:<k>`, `<method>#def:@0x<hex>`, or
        /// `<method>#local:<idx>`).
        local_key: Box<str>,
    },
    /// Enclosing declaration from the `SourceMap` when not directly on a narrower identifier.
    Member {
        /// Member key (`Class`, `Field`, or `Method`).
        member: MemberKey,
        /// Enclosing source span.
        span: SourceSpan,
        /// Full DEX descriptor.
        descriptor: Box<str>,
    },
}

/// Full cursor resolution returned by [`ProjectManager::resolve_cursor`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResolvedCursor {
    /// Materialized file at the requested path/URI.
    pub file: Arc<MaterializedFile>,
    /// Flat UTF-16 offset queried.
    pub utf16_offset: u32,
    /// Corresponding 0-based LSP `(line, character)` position.
    pub position: Position,
    /// Resolved symbol, local, or declaration under the cursor, if any.
    pub target: Option<CursorTarget>,
    /// Enclosing class declaration containing the cursor, if any.
    pub enclosing_class: Option<ClassId>,
    /// Enclosing method declaration containing the cursor, if any.
    pub enclosing_method: Option<MethodId>,
    /// Exact bytecode instruction provenance `(MethodId, CodeUnit)` under the cursor, if any.
    pub bytecode_offset: Option<(MethodId, CodeUnit)>,
}

/// Multi-project engine owning the shared embedded Android framework [`ClassSet`],
/// persistent [`DiskCache`], [`HookFactory`], and LRU-bounded pool of stack-scoped project
/// supervisor actors (`docs/DAEMON.md` §3.1).
pub struct ProjectManager {
    framework: Arc<ClassSet>,
    framework_sha256: [u8; 32],
    cache: DiskCache,
    hook_factory: Arc<dyn HookFactory>,
    max_resident_projects: usize,
    max_cached_units: usize,
    keep_stage_irs: usize,
    fast_lane_threads: usize,
    compute_lane_threads: usize,
    allow_host_overlay_paths: bool,
    access_seq: AtomicU64,
    registry: RwLock<ProjectRegistry>,
    session_project: Mutex<BTreeMap<String, ProjectId>>,
}

impl fmt::Debug for ProjectManager {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let count = self.registry.read().map_or(0, |r| r.slots.len());
        f.debug_struct("ProjectManager")
            .field("cache_root", &self.cache.root())
            .field("max_resident_projects", &self.max_resident_projects)
            .field("max_cached_units", &self.max_cached_units)
            .field("registered_projects", &count)
            .finish_non_exhaustive()
    }
}

/// Registry tracking all open projects (both resident actors and evicted metadata slots).
struct ProjectRegistry {
    slots: HashMap<ProjectId, ProjectSlot>,
}

/// Snapshot metadata retained on a [`ProjectSlot`] so LRU reactivation can prefer immutable
/// `blobs/<sha256>.bin` files and verify input SHA-256 identity.
#[derive(Clone, Debug)]
struct SnapshotSource {
    original_path: PathBuf,
    blob_path: Option<PathBuf>,
    sha256: [u8; 32],
    sha256_hex: String,
    len: u64,
}

struct ProjectSlot {
    id: ProjectId,
    spec: ProjectSpec,
    canonical_input: PathBuf,
    canonical_paired_input: Option<PathBuf>,
    input_kind: ProjectInputKind,
    expected_input_sha256: String,
    snapshot_sources: Vec<SnapshotSource>,
    options_fingerprint: [u8; 32],
    input_stamps: Vec<InputFileStamp>,
    summary: ProjectSummary,
    actor: Option<Arc<ProjectActor>>,
    last_used: AtomicU64,
}

impl ProjectSlot {
    fn stamps_match_disk(&self) -> bool {
        if self.input_stamps.is_empty()
            || !self.input_stamps.iter().all(InputFileStamp::matches_disk)
        {
            return false;
        }
        if self.input_kind == ProjectInputKind::UnpackedDir {
            let Ok(current) = discover_dir_inputs(&self.canonical_input) else {
                return false;
            };
            if current.len() != self.input_stamps.len() {
                return false;
            }
            return current
                .iter()
                .zip(self.input_stamps.iter())
                .all(|(cur, stamp)| cur == &stamp.path);
        }
        true
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct InputFileStamp {
    path: PathBuf,
    len: u64,
    modified: Option<SystemTime>,
}

impl InputFileStamp {
    fn of(path: &Path) -> io::Result<Self> {
        let meta = fs::metadata(path)?;
        Ok(Self {
            path: path.to_path_buf(),
            len: meta.len(),
            modified: meta.modified().ok(),
        })
    }

    fn matches_disk(&self) -> bool {
        Self::of(&self.path).is_ok_and(|cur| cur == *self)
    }
}

impl ProjectManager {
    /// Creates a [`ProjectManager`] backed by `cache` and `hook_factory`, inflating the
    /// embedded Android framework [`ClassSet`] once per process.
    pub fn new(cache: DiskCache, hook_factory: Arc<dyn HookFactory>) -> Result<Self, ProjectError> {
        let (framework, framework_sha256) = match &*EMBEDDED_FRAMEWORK {
            Ok((set, sha)) => (Arc::clone(set), *sha),
            Err(msg) => return Err(ProjectError::Decompile(msg.clone())),
        };
        Ok(Self {
            framework,
            framework_sha256,
            cache,
            hook_factory,
            max_resident_projects: DEFAULT_MAX_RESIDENT_PROJECTS,
            max_cached_units: DEFAULT_MAX_CACHED_UNITS,
            keep_stage_irs: DEFAULT_KEEP_STAGE_IRS,
            fast_lane_threads: DEFAULT_FAST_LANE_THREADS,
            compute_lane_threads: DEFAULT_COMPUTE_LANE_THREADS,
            allow_host_overlay_paths: true,
            access_seq: AtomicU64::new(0),
            registry: RwLock::new(ProjectRegistry {
                slots: HashMap::new(),
            }),
            session_project: Mutex::new(BTreeMap::new()),
        })
    }

    /// Creates a [`ProjectManager`] rooted at `cache_root` with [`NoopHookFactory`].
    pub fn with_defaults(cache_root: impl Into<PathBuf>) -> Result<Self, ProjectError> {
        Self::new(DiskCache::new(cache_root), Arc::new(NoopHookFactory))
    }

    /// Configures the maximum number of resident project actors kept in memory before LRU
    /// eviction (clamped to at least 1).
    #[must_use]
    pub fn with_max_resident_projects(mut self, max: usize) -> Self {
        self.max_resident_projects = max.max(1);
        self
    }

    /// Configures the maximum number of decompiled files/units cached in memory per project
    /// (clamped to at least 1).
    #[must_use]
    pub fn with_max_cached_units(mut self, max: usize) -> Self {
        self.max_cached_units = max.max(1);
        self
    }

    /// Configures `DecompileOptions::keep_stage_irs` for opened projects.
    #[must_use]
    pub const fn with_keep_stage_irs(mut self, keep: usize) -> Self {
        self.keep_stage_irs = keep;
        self
    }

    /// Configures the number of fast-lane and compute-lane worker threads per project actor
    /// (each clamped to `1..=8`).
    #[must_use]
    pub fn with_lane_threads(mut self, fast: usize, compute: usize) -> Self {
        self.fast_lane_threads = fast.clamp(1, 8);
        self.compute_lane_threads = compute.clamp(1, 8);
        self
    }

    /// Configures whether host filesystem overlay paths (`dex_path` / `java_path`) and local
    /// `runidbg-cli` native ARM64 co-emulation (`use_runidbg` / `runidbg_path`) are permitted
    /// during interactive sandbox evaluation (defaults to `true` for local sessions; disable for
    /// untrusted or remote HTTP sessions to restrict overlays to inline `java_source` and disable
    /// external native emulator subprocesses).
    #[must_use]
    pub const fn with_allow_host_overlay_paths(mut self, allow: bool) -> Self {
        self.allow_host_overlay_paths = allow;
        self
    }

    /// Returns whether host filesystem overlay paths (`dex_path` / `java_path`) are permitted.
    #[must_use]
    pub const fn allow_host_overlay_paths(&self) -> bool {
        self.allow_host_overlay_paths
    }

    /// Returns the underlying persistent [`DiskCache`].
    #[must_use]
    pub const fn cache(&self) -> &DiskCache {
        &self.cache
    }

    /// Returns the shared embedded Android framework [`ClassSet`].
    #[must_use]
    pub const fn framework(&self) -> &Arc<ClassSet> {
        &self.framework
    }

    /// Returns the SHA-256 digest of the shared embedded framework [`ClassSet`].
    #[must_use]
    pub const fn framework_sha256(&self) -> &[u8; 32] {
        &self.framework_sha256
    }

    /// Opens (or reuses) a project from `spec` (`docs/DAEMON.md` §3.3).
    ///
    /// Re-stats the input if a project with the same path and options is already registered;
    /// if `(len, mtime)` changed and the content SHA-256 differs, opens a fresh [`ProjectId`]
    /// cleanly without mutating the previous snapshot.
    pub fn open_project(&self, mut spec: ProjectSpec) -> Result<ProjectSummary, ProjectError> {
        let canonical_input = canonicalize_existing(&spec.path)?;
        let canonical_paired_input = spec
            .input_path
            .as_deref()
            .map(canonicalize_existing)
            .transpose()?;
        // Auto-default `string-decrypt.min-sdk` from binary `AndroidManifest.xml` when the
        // `string-decrypt` plugin is enabled and the user did not supply an explicit min-sdk.
        if spec.plugins.iter().any(|p| p == "string-decrypt")
            && !spec
                .plugin_options
                .iter()
                .any(|(k, _)| k == "string-decrypt.min-sdk")
        {
            if let Some(sdk) = probe_manifest_min_sdk(
                &self.cache,
                &canonical_input,
                canonical_paired_input.as_deref(),
            ) {
                if (1..=1000).contains(&sdk) {
                    spec.plugin_options
                        .push(("string-decrypt.min-sdk".to_owned(), sdk.to_string()));
                }
            }
        }
        let (plugin_opts, hook_session) = self
            .hook_factory
            .create(&spec.plugins, &spec.plugin_options)
            .map_err(ProjectError::Plugin)?;
        let hook_identity = hook_session.identity_bytes();
        let kotlin_lib_hashes = hash_kotlin_libs(&spec.kotlin_libraries)?;
        let options_fp = compute_options_fingerprint(
            &spec,
            canonical_paired_input.as_deref(),
            &self.framework_sha256,
            &kotlin_lib_hashes,
            &hook_identity,
        );

        // Fast reuse check: if a slot with the same canonical path, paired input, and options
        // exists and every tracked input file (plus UnpackedDir file set) still matches disk,
        // reuse it without re-hashing.
        let existing_match: Option<ProjectId> = {
            let reg = self
                .registry
                .read()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            reg.slots.values().find_map(|slot| {
                if slot.canonical_input == canonical_input
                    && slot.canonical_paired_input == canonical_paired_input
                    && slot.options_fingerprint == options_fp
                    && slot.stamps_match_disk()
                {
                    Some(slot.id.clone())
                } else {
                    None
                }
            })
        };
        if let Some(existing_id) = existing_match {
            let actor = self.get_or_activate_actor(&existing_id)?;
            let summary = actor.summary()?;
            self.update_slot_summary(&existing_id, summary.clone());
            return Ok(summary);
        }

        // Snapshot input safely (never live-path mmap) and derive domain-separated ProjectId.
        let loaded = load_and_snapshot_input(&self.cache, &spec, &canonical_input)?;
        let project_id = compute_project_id(
            loaded.input_kind,
            &loaded.canonical_input,
            &loaded.input_sha256,
            &options_fp,
        );

        // If another path/copy with the exact same domain, content & options is already open
        // under this ProjectId, reuse/activate it cleanly.
        let already_registered = {
            let reg = self
                .registry
                .read()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            reg.slots.contains_key(&project_id)
        };
        if already_registered {
            let actor = self.get_or_activate_actor(&project_id)?;
            let summary = actor.summary()?;
            self.update_slot_summary(&project_id, summary.clone());
            return Ok(summary);
        }

        let input_kind = loaded.input_kind;
        let expected_input_sha256 = loaded.input_sha256.clone();
        let snapshot_sources: Vec<SnapshotSource> = loaded
            .snapshots
            .iter()
            .map(|(path, snap)| SnapshotSource {
                original_path: path.clone(),
                blob_path: snap.blob_path.clone(),
                sha256: snap.sha256,
                sha256_hex: snap.sha256_hex.clone(),
                len: snap.len,
            })
            .collect();

        let (actor, summary) =
            self.spawn_actor(&project_id, spec.clone(), loaded, plugin_opts, hook_session)?;

        let evicted = self.install_slot(ProjectSlot {
            id: project_id,
            spec,
            canonical_input,
            canonical_paired_input,
            input_kind,
            expected_input_sha256,
            snapshot_sources,
            options_fingerprint: options_fp,
            input_stamps: actor.input_stamps.clone(),
            summary: summary.clone(),
            actor: Some(actor),
            last_used: AtomicU64::new(0),
        });
        drop(evicted);

        Ok(summary)
    }

    /// Re-stats and reloads an existing project by [`ProjectId`].
    ///
    /// If the underlying input bytes changed on disk, opens and registers a fresh
    /// [`ProjectId`] cleanly; otherwise syncs any external `.dexrs-project.json` changes and
    /// returns the current [`ProjectSummary`].
    pub fn reload_project(&self, id: &ProjectId) -> Result<ProjectSummary, ProjectError> {
        let (spec, stamps_unchanged) = {
            let reg = self
                .registry
                .read()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let slot = reg
                .slots
                .get(id)
                .ok_or_else(|| ProjectError::NotFound(id.clone()))?;
            (slot.spec.clone(), slot.stamps_match_disk())
        };

        if stamps_unchanged {
            let actor = self.get_or_activate_actor(id)?;
            let _ = actor.sync_sidecar_if_changed()?;
            let summary = actor.summary()?;
            self.update_slot_summary(id, summary.clone());
            return Ok(summary);
        }

        // Source file(s) changed on disk: re-open via open_project (which creates a fresh
        // ProjectId if content SHA-256 differs, or reuses if bytes are identical).
        self.open_project(spec)
    }

    /// Explicitly closes a project, shutting down its actor and removing it from the registry.
    ///
    /// The persistent disk cache and `.dexrs-project.json` sidecar remain intact on disk.
    /// Returns `Ok(true)` if the project was registered (whether resident or LRU-evicted), or
    /// `Ok(false)` if it was not registered.
    pub fn close_project(&self, id: &ProjectId) -> Result<bool, ProjectError> {
        let removed = {
            let mut reg = self
                .registry
                .write()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            reg.slots.remove(id)
        };
        let existed = removed.is_some();
        let bound_sessions: Vec<String> = {
            let mut sessions = self
                .session_project
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let sids: Vec<String> = sessions
                .iter()
                .filter(|(_, pid)| *pid == id)
                .map(|(sid, _)| sid.clone())
                .collect();
            for sid in &sids {
                sessions.remove(sid);
            }
            sids
        };
        if !bound_sessions.is_empty() {
            if let Some(eval_service) = self.hook_factory.eval_service() {
                for sid in &bound_sessions {
                    let _ = eval_service.close_eval_session(sid);
                }
            }
        }
        drop(removed);
        Ok(existed)
    }

    /// Lists summaries for all currently registered projects, sorted by [`ProjectId`].
    #[must_use]
    pub fn list_projects(&self) -> Vec<ProjectSummary> {
        let snapshot: Vec<(ProjectId, Option<Arc<ProjectActor>>, ProjectSummary)> = {
            let reg = self
                .registry
                .read()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            reg.slots
                .values()
                .map(|slot| (slot.id.clone(), slot.actor.clone(), slot.summary.clone()))
                .collect()
        };

        let mut out = Vec::with_capacity(snapshot.len());
        for (_, actor, mut summary) in snapshot {
            if let Some(a) = actor {
                if let Ok(fresh) = a.summary() {
                    summary = fresh;
                }
            } else {
                summary.resident = false;
                summary.cached_units = 0;
            }
            out.push(summary);
        }
        out.sort_by(|a, b| a.id.cmp(&b.id));
        out
    }

    /// Resolves an optional `project_id` following the MCP ergonomics rule (`docs/DAEMON.md`
    /// §5.1): explicit ID -> use it; omitted with 0 projects -> [`ProjectError::NoActiveProjects`];
    /// 1 project -> auto-select; 2+ projects -> [`ProjectError::AmbiguousProject`].
    pub fn resolve_default_project(
        &self,
        project_id: Option<&ProjectId>,
    ) -> Result<ProjectId, ProjectError> {
        if let Some(id) = project_id {
            let exists = self
                .registry
                .read()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .slots
                .contains_key(id);
            if exists {
                return Ok(id.clone());
            }
            return Err(ProjectError::NotFound(id.clone()));
        }
        let projects = self.list_projects();
        match projects.as_slice() {
            [] => Err(ProjectError::NoActiveProjects),
            [only] => Ok(only.id.clone()),
            _ => Err(ProjectError::AmbiguousProject(projects)),
        }
    }

    /// Auto-discovers and attaches a project for `path` (`docs/DAEMON.md` §3.3):
    ///
    /// 1. Inside `<cache_root>/v1/projects/<project_id>/src/...`: reads `meta.json` to reuse
    ///    or reopen `<project_id>` even across fresh editor restarts.
    /// 2. Inside a `dexrs export` directory (walking up for `report.json`): attaches it.
    /// 3. Direct `.apk`/`.dex`/`.jar`/`.zip`/`.aab` file or unpacked APK directory: opens it.
    pub fn discover_for_path(&self, path: &Path) -> Result<Option<ProjectSummary>, ProjectError> {
        let normalized = canonicalize_best_effort(path);

        // 1. Check `<cache_root>/v1/projects/<project_id>/...` in O(1).
        if let Some((pid, _rel)) = self.extract_cache_project_and_rel(&normalized) {
            let registered = self
                .registry
                .read()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .slots
                .contains_key(&pid);
            if registered {
                let actor = self.get_or_activate_actor(&pid)?;
                let summary = actor.summary()?;
                self.update_slot_summary(&pid, summary.clone());
                return Ok(Some(summary));
            }
            if let Some((meta, spec_meta)) = self.cache.read_project_meta_with_spec(pid.as_str())? {
                let input = PathBuf::from(&meta.input_path);
                if input.exists() {
                    let mut spec = ProjectSpec::new(input);
                    if meta.target.eq_ignore_ascii_case("kotlin") {
                        spec.target = OutputTarget::Kotlin;
                    }
                    spec.no_tidy = spec_meta.no_tidy;
                    spec.rename_short = spec_meta.rename_short;
                    spec.compose_plain = spec_meta.compose_plain;
                    spec.verify = match spec_meta.verify.as_deref() {
                        Some("off") => Some(VerifyMode::Off),
                        Some("report") => Some(VerifyMode::Report),
                        Some("enforce") => Some(VerifyMode::Enforce),
                        _ => None,
                    };
                    spec.plugins = spec_meta.plugins;
                    spec.plugin_options = spec_meta.plugin_options;
                    spec.kotlin_libraries = spec_meta
                        .kotlin_libraries
                        .into_iter()
                        .map(PathBuf::from)
                        .collect();
                    spec.input_path = spec_meta.export_input_path.map(PathBuf::from);
                    spec.project_file = spec_meta.project_file.map(PathBuf::from);
                    return self.open_project(spec).map(Some);
                }
            }
            return Ok(None);
        }

        // 2. Walk up ancestors for `report.json` (existing `dexrs export` directory).
        let start_dir = if normalized.is_dir() {
            normalized.as_path()
        } else {
            normalized.parent().unwrap_or(normalized.as_path())
        };
        for ancestor in start_dir.ancestors() {
            if ancestor.join(dexrs_decompile::REPORT_FILE).is_file() {
                return self.open_project(ProjectSpec::new(ancestor)).map(Some);
            }
        }

        // 3. Direct APK/DEX/JAR/ZIP file or unpacked directory.
        if normalized.is_file() && is_artifact_extension(&normalized) {
            return self.open_project(ProjectSpec::new(normalized)).map(Some);
        }
        if normalized.is_dir() && dir_has_dex_or_base_apk(&normalized) {
            return self.open_project(ProjectSpec::new(normalized)).map(Some);
        }

        Ok(None)
    }

    /// Maps an RFC 8089 `file://` URI or local filesystem path to `(ProjectId, relative_path)`
    /// in O(1) without opening new projects (`docs/DAEMON.md` §1 rule 3, §4.2).
    ///
    /// For cached `src/` files or export-directory files, the returned [`PathBuf`] is the
    /// relative path inside `src/` or the export root; for a direct match against a registered
    /// project's input artifact path, the returned [`PathBuf`] is empty.
    #[must_use]
    pub fn resolve_uri_to_project(&self, uri_or_path: &str) -> Option<(ProjectId, PathBuf)> {
        let local = parse_uri_or_path(uri_or_path)?;
        let normalized = canonicalize_best_effort(&local);

        // 1. O(1) resolution under `<cache_root>/v1/projects/<id>/src/<rel>`.
        if let Some((pid, rel)) = self.extract_cache_project_and_rel(&normalized) {
            return Some((pid, rel));
        }

        // 2. Match against registered export directories or direct input paths.
        let reg = self
            .registry
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        for slot in reg.slots.values() {
            if normalized == slot.canonical_input {
                return Some((slot.id.clone(), PathBuf::new()));
            }
            if matches!(slot.summary.input_kind, ProjectInputKind::ExportDir { .. }) {
                if let Ok(rel) = normalized.strip_prefix(&slot.canonical_input) {
                    return Some((slot.id.clone(), rel.to_path_buf()));
                }
            }
        }
        None
    }

    /// Schedules non-blocking background Level-2 planning on the project's compute lane.
    pub fn schedule_plan(&self, id: &ProjectId) -> Result<(), ProjectError> {
        let actor = self.get_or_activate_actor(id)?;
        actor.schedule_plan()
    }

    /// Schedules non-blocking background export of every planned class/file into the project's
    /// materialized source directory (`src_root`).
    ///
    /// Runs on a dedicated background worker thread so neither Level-1 fast-lane queries nor
    /// interactive on-demand decompiles are blocked; aborts promptly on project close or shutdown.
    pub fn schedule_export_all(
        &self,
        id: &ProjectId,
    ) -> Result<BackgroundExportStatus, ProjectError> {
        let actor = self.get_or_activate_actor(id)?;
        actor.schedule_export_all()
    }

    /// Waits for Level-2 planning to finish on `id`, checking `cancel` cooperatively.
    pub fn ensure_planned(&self, id: &ProjectId, cancel: &AtomicBool) -> Result<(), ProjectError> {
        if cancel.load(Ordering::Relaxed) {
            return Err(ProjectError::Cancelled);
        }
        let actor = self.get_or_activate_actor(id)?;
        actor.ensure_planned(cancel)
    }

    /// Returns detailed readiness and cache status for `id` (fast lane).
    pub fn status(&self, id: &ProjectId) -> Result<ProjectStatus, ProjectError> {
        let actor = self.get_or_activate_actor(id)?;
        actor.status()
    }

    /// Returns DEX entries, anomalies, archive inventory, Android components, and JNI methods
    /// (fast lane).
    pub fn apk_info(
        &self,
        id: &ProjectId,
        include_archive_entries: bool,
        limit: usize,
        cursor: Option<&str>,
    ) -> Result<ApkInfo, ProjectError> {
        let actor = self.get_or_activate_actor(id)?;
        actor.apk_info(
            include_archive_entries,
            limit,
            cursor.map(ToOwned::to_owned),
        )
    }

    /// Lists aggregated packages matching optional `prefix` and `depth` roll-up (fast lane).
    /// Lists packages matching optional `prefix`, rolled up to optional `depth`, respecting
    /// active project package filters (fast lane).
    pub fn list_packages(
        &self,
        id: &ProjectId,
        prefix: Option<&str>,
        depth: Option<usize>,
        limit: usize,
        cursor: Option<&str>,
    ) -> Result<PagedResult<PackageSummary>, ProjectError> {
        self.list_packages_with_options(id, prefix, depth, false, limit, cursor)
    }

    /// Like [`Self::list_packages`], with explicit `ignore_filters` control (fast lane).
    pub fn list_packages_with_options(
        &self,
        id: &ProjectId,
        prefix: Option<&str>,
        depth: Option<usize>,
        ignore_filters: bool,
        limit: usize,
        cursor: Option<&str>,
    ) -> Result<PagedResult<PackageSummary>, ProjectError> {
        let actor = self.get_or_activate_actor(id)?;
        actor.list_packages(
            prefix.map(ToOwned::to_owned),
            depth,
            ignore_filters,
            limit,
            cursor.map(ToOwned::to_owned),
        )
    }

    /// Lists packages with tree-picker metadata (total & visible class counts, exclusion flags,
    /// and overall filter statistics) (fast lane).
    #[allow(clippy::too_many_arguments)]
    pub fn list_packages_tree(
        &self,
        id: &ProjectId,
        prefix: Option<&str>,
        depth: Option<usize>,
        include_excluded: bool,
        limit: usize,
        cursor: Option<&str>,
    ) -> Result<PackageTreeResult, ProjectError> {
        let actor = self.get_or_activate_actor(id)?;
        actor.list_packages_tree(
            prefix.map(ToOwned::to_owned),
            depth,
            include_excluded,
            limit,
            cursor.map(ToOwned::to_owned),
        )
    }

    /// Lists defined classes matching `filter`, respecting active project package filters, with
    /// pagination (fast lane).
    pub fn list_classes(
        &self,
        id: &ProjectId,
        filter: &ClassFilter,
        limit: usize,
        cursor: Option<&str>,
    ) -> Result<PagedResult<ClassSummary>, ProjectError> {
        self.list_classes_with_options(id, filter, false, limit, cursor)
    }

    /// Like [`Self::list_classes`], with explicit `ignore_filters` control (fast lane).
    pub fn list_classes_with_options(
        &self,
        id: &ProjectId,
        filter: &ClassFilter,
        ignore_filters: bool,
        limit: usize,
        cursor: Option<&str>,
    ) -> Result<PagedResult<ClassSummary>, ProjectError> {
        let actor = self.get_or_activate_actor(id)?;
        actor.list_classes(
            filter.clone(),
            ignore_filters,
            limit,
            cursor.map(ToOwned::to_owned),
        )
    }

    /// Returns a structural Level-1 class outline plus active analyst comments (fast lane).
    pub fn class_outline(
        &self,
        id: &ProjectId,
        class_ref: &str,
    ) -> Result<ClassOutlineResult, ProjectError> {
        let actor = self.get_or_activate_actor(id)?;
        actor.class_outline(class_ref.to_owned())
    }

    /// Searches classes, methods, and fields across descriptors, printed names, and active
    /// aliases, respecting active project package filters (fast lane).
    pub fn search_symbols(
        &self,
        id: &ProjectId,
        query: &str,
        kind: SymbolKindFilter,
        limit: usize,
        cursor: Option<&str>,
    ) -> Result<PagedResult<SymbolMatch>, ProjectError> {
        self.search_symbols_with_options(id, query, kind, false, limit, cursor)
    }

    /// Like [`Self::search_symbols`], with explicit `ignore_filters` control (fast lane).
    pub fn search_symbols_with_options(
        &self,
        id: &ProjectId,
        query: &str,
        kind: SymbolKindFilter,
        ignore_filters: bool,
        limit: usize,
        cursor: Option<&str>,
    ) -> Result<PagedResult<SymbolMatch>, ProjectError> {
        let actor = self.get_or_activate_actor(id)?;
        actor.search_symbols(
            query.to_owned(),
            kind,
            ignore_filters,
            limit,
            cursor.map(ToOwned::to_owned),
        )
    }

    /// Searches DEX pool strings (fast lane) and optionally Level-2 decrypted `StageRun` fold
    /// strings when `include_decrypted` is `true` (compute lane, cancellable), respecting active
    /// project package filters.
    #[allow(clippy::too_many_arguments)]
    pub fn search_strings(
        &self,
        id: &ProjectId,
        query: &str,
        match_mode: StringMatchMode,
        case_sensitive: bool,
        include_decrypted: bool,
        limit: usize,
        cursor: Option<&str>,
        cancel: &AtomicBool,
    ) -> Result<CombinedStringSearchResult, ProjectError> {
        self.search_strings_with_options(
            id,
            query,
            match_mode,
            case_sensitive,
            include_decrypted,
            false,
            limit,
            cursor,
            cancel,
        )
    }

    /// Like [`Self::search_strings`], with explicit `ignore_filters` control.
    #[allow(clippy::too_many_arguments)]
    pub fn search_strings_with_options(
        &self,
        id: &ProjectId,
        query: &str,
        match_mode: StringMatchMode,
        case_sensitive: bool,
        include_decrypted: bool,
        ignore_filters: bool,
        limit: usize,
        cursor: Option<&str>,
        cancel: &AtomicBool,
    ) -> Result<CombinedStringSearchResult, ProjectError> {
        if cancel.load(Ordering::Relaxed) {
            return Err(ProjectError::Cancelled);
        }
        if match_mode == StringMatchMode::Regex {
            PackageRegex::compile_with_case(query, !case_sensitive)
                .map_err(|e| ProjectError::InvalidInput(format!("invalid regex `{query}`: {e}")))?;
        }
        let actor = self.get_or_activate_actor(id)?;
        actor.search_strings(
            query.to_owned(),
            match_mode,
            case_sensitive,
            include_decrypted,
            ignore_filters,
            limit,
            cursor.map(ToOwned::to_owned),
            cancel,
        )
    }

    /// Returns incoming and/or outgoing cross-references for a class, field, or method
    /// descriptor/name (fast lane).
    pub fn get_xrefs(
        &self,
        id: &ProjectId,
        target: &str,
        direction: XrefDirection,
        include_overrides: bool,
        limit: usize,
        cursor: Option<&str>,
    ) -> Result<XrefResult, ProjectError> {
        let actor = self.get_or_activate_actor(id)?;
        actor.get_xrefs(
            target.to_owned(),
            direction,
            include_overrides,
            limit,
            cursor.map(ToOwned::to_owned),
        )
    }

    /// Returns incoming cross-references for a pre-resolved [`XrefTarget`] (fast lane).
    pub fn get_xrefs_by_id(
        &self,
        id: &ProjectId,
        target: XrefTarget,
        include_overrides: bool,
        limit: usize,
        cursor: Option<&str>,
    ) -> Result<XrefResult, ProjectError> {
        let actor = self.get_or_activate_actor(id)?;
        actor.get_xrefs_by_id(
            target,
            include_overrides,
            limit,
            cursor.map(ToOwned::to_owned),
        )
    }

    /// Builds a bounded cycle-safe call graph from `method_desc` (fast lane, cancellable).
    pub fn get_call_graph(
        &self,
        id: &ProjectId,
        method_desc: &str,
        direction: CallGraphDirection,
        depth: usize,
        max_nodes: usize,
        cancel: &AtomicBool,
    ) -> Result<CallGraph, ProjectError> {
        if cancel.load(Ordering::Relaxed) {
            return Err(ProjectError::Cancelled);
        }
        let actor = self.get_or_activate_actor(id)?;
        actor.get_call_graph(method_desc.to_owned(), direction, depth, max_nodes, cancel)
    }

    /// Walks supertypes and/or subtypes of `class_ref` (fast lane).
    pub fn get_type_hierarchy(
        &self,
        id: &ProjectId,
        class_ref: &str,
        direction: HierarchyDirection,
        depth: usize,
    ) -> Result<TypeHierarchyResult, ProjectError> {
        let actor = self.get_or_activate_actor(id)?;
        actor.get_type_hierarchy(class_ref.to_owned(), direction, depth)
    }

    /// Disassembles an entire class into `baksmali` smali with `# @0x<hex>` offsets, backed by
    /// the `.dxs` disk cache (fast lane).
    pub fn disassemble_class(
        &self,
        id: &ProjectId,
        class_ref: &str,
    ) -> Result<DisasmResult, ProjectError> {
        let actor = self.get_or_activate_actor(id)?;
        actor.disassemble_class(class_ref.to_owned())
    }

    /// Disassembles one method into smali (with `# @0x<hex>` offsets) or lifted SSA IR
    /// (fast lane).
    pub fn disassemble_method(
        &self,
        id: &ProjectId,
        method_desc: &str,
        format: DisasmFormat,
    ) -> Result<DisasmResult, ProjectError> {
        let actor = self.get_or_activate_actor(id)?;
        actor.disassemble_method(method_desc.to_owned(), format)
    }

    /// Returns the latest persisted [`ProjectEdits`] after checking for external sidecar updates.
    pub fn get_edits(&self, id: &ProjectId) -> Result<ProjectEdits, ProjectError> {
        let actor = self.get_or_activate_actor(id)?;
        actor.get_edits()
    }

    /// Resolves a class descriptor (`Lcom/a/B;`) or dotted name (`com.a.B`) to its [`ClassId`].
    pub fn resolve_class(&self, id: &ProjectId, class_ref: &str) -> Result<ClassId, ProjectError> {
        let actor = self.get_or_activate_actor(id)?;
        actor.resolve_class(class_ref.to_owned())
    }

    /// Resolves a full DEX method descriptor (`Lcom/a/B;->m(I)V`) to its [`MethodId`].
    pub fn resolve_method(
        &self,
        id: &ProjectId,
        method_desc: &str,
    ) -> Result<MethodId, ProjectError> {
        let actor = self.get_or_activate_actor(id)?;
        actor.resolve_method(method_desc.to_owned())
    }

    /// Resolves a full DEX field descriptor (`Lcom/a/B;->f:I`) to its [`FieldId`].
    pub fn resolve_field(&self, id: &ProjectId, field_desc: &str) -> Result<FieldId, ProjectError> {
        let actor = self.get_or_activate_actor(id)?;
        actor.resolve_field(field_desc.to_owned())
    }

    /// Describes a [`NavTarget`] with its descriptor, effective printed name, rename
    /// eligibility, and active analyst comment (fast lane).
    pub fn describe_symbol(
        &self,
        id: &ProjectId,
        target: NavTarget,
    ) -> Result<SymbolInfo, ProjectError> {
        let actor = self.get_or_activate_actor(id)?;
        actor.describe_symbol(target)
    }

    /// Returns the full override closure of `method_id` (fast lane).
    pub fn get_overrides(
        &self,
        id: &ProjectId,
        method_id: MethodId,
    ) -> Result<Vec<MethodId>, ProjectError> {
        let actor = self.get_or_activate_actor(id)?;
        actor.get_overrides(method_id)
    }

    /// Returns all defined classes that directly or transitively extend or implement `ty`
    /// (fast lane).
    pub fn get_implementations(
        &self,
        id: &ProjectId,
        ty: TypeId,
    ) -> Result<Vec<ClassId>, ProjectError> {
        let actor = self.get_or_activate_actor(id)?;
        actor.get_implementations(ty)
    }

    /// Returns the pre-assigned canonical file entry for `class_id` (ensures Level 2 is ready).
    pub fn planned_file_for_class(
        &self,
        id: &ProjectId,
        class_id: ClassId,
        cancel: &AtomicBool,
    ) -> Result<PlannedFileEntry, ProjectError> {
        if cancel.load(Ordering::Relaxed) {
            return Err(ProjectError::Cancelled);
        }
        let actor = self.get_or_activate_actor(id)?;
        actor.planned_file_for_class(class_id, cancel)
    }

    /// Lists all canonical planned files for `id` (ensures Level 2 is ready).
    pub fn list_planned_files(
        &self,
        id: &ProjectId,
        cancel: &AtomicBool,
    ) -> Result<Vec<PlannedFileEntry>, ProjectError> {
        if cancel.load(Ordering::Relaxed) {
            return Err(ProjectError::Cancelled);
        }
        let actor = self.get_or_activate_actor(id)?;
        actor.list_planned_files(cancel)
    }

    /// Peeks the in-memory unit cache on the fast lane without triggering planning or cold
    /// decompilation (used by LSP bounded references to prioritize warm units).
    pub fn cached_file_if_warm(
        &self,
        id: &ProjectId,
        file_key: FileKey,
    ) -> Result<Option<Arc<MaterializedFile>>, ProjectError> {
        let actor = self.get_or_activate_actor(id)?;
        actor.cached_file_if_warm(file_key)
    }

    /// Decompiles (and optionally materializes to `src/<rel_path>`) `file_key` on demand,
    /// checking memory LRU -> `.dxu` disk cache -> single-flight cold `decompile_unit`
    /// (and Kotlin group assembly for [`FileKey::Group`]).
    pub fn decompile_file(
        &self,
        id: &ProjectId,
        file_key: FileKey,
        materialize: bool,
        cancel: &AtomicBool,
    ) -> Result<Arc<MaterializedFile>, ProjectError> {
        if cancel.load(Ordering::Relaxed) {
            return Err(ProjectError::Cancelled);
        }
        let actor = self.get_or_activate_actor(id)?;
        actor.decompile_file(file_key, materialize, cancel)
    }

    /// Decompiles (and optionally materializes) the file containing `class_ref` (DEX
    /// descriptor or dotted name).
    pub fn decompile_class(
        &self,
        id: &ProjectId,
        class_ref: &str,
        materialize: bool,
        cancel: &AtomicBool,
    ) -> Result<Arc<MaterializedFile>, ProjectError> {
        self.decompile_class_with_options(id, class_ref, None, materialize, cancel)
    }

    /// Decompiles `class_ref` with optional per-request `no_tidy` override.
    pub fn decompile_class_with_options(
        &self,
        id: &ProjectId,
        class_ref: &str,
        no_tidy: Option<bool>,
        materialize: bool,
        cancel: &AtomicBool,
    ) -> Result<Arc<MaterializedFile>, ProjectError> {
        if cancel.load(Ordering::Relaxed) {
            return Err(ProjectError::Cancelled);
        }
        let actor = self.get_or_activate_actor(id)?;
        actor.decompile_class(class_ref.to_owned(), no_tidy, materialize, cancel)
    }

    /// Decompiles (and optionally materializes) the file containing `class_id`.
    pub fn decompile_unit_by_class(
        &self,
        id: &ProjectId,
        class_id: ClassId,
        materialize: bool,
        cancel: &AtomicBool,
    ) -> Result<Arc<MaterializedFile>, ProjectError> {
        if cancel.load(Ordering::Relaxed) {
            return Err(ProjectError::Cancelled);
        }
        let actor = self.get_or_activate_actor(id)?;
        actor.decompile_unit_by_class(class_id, materialize, cancel)
    }

    /// Decompiles a single method by DEX descriptor and extracts its code slice, report,
    /// verifier verdict, fold records, and analyst comments.
    pub fn decompile_method(
        &self,
        id: &ProjectId,
        method_desc: &str,
        materialize: bool,
        cancel: &AtomicBool,
    ) -> Result<MethodDecompileResult, ProjectError> {
        if cancel.load(Ordering::Relaxed) {
            return Err(ProjectError::Cancelled);
        }
        let actor = self.get_or_activate_actor(id)?;
        actor.decompile_method(method_desc.to_owned(), None, materialize, cancel)
    }

    /// Decompiles a single method with an optional per-request `no_tidy` override.
    pub fn decompile_method_with_options(
        &self,
        id: &ProjectId,
        method_desc: &str,
        no_tidy: Option<bool>,
        materialize: bool,
        cancel: &AtomicBool,
    ) -> Result<MethodDecompileResult, ProjectError> {
        if cancel.load(Ordering::Relaxed) {
            return Err(ProjectError::Cancelled);
        }
        let actor = self.get_or_activate_actor(id)?;
        actor.decompile_method(method_desc.to_owned(), no_tidy, materialize, cancel)
    }

    /// Materializes (or returns cached) source for a `file://` URI or local path under
    /// `<cache_root>/v1/projects/<id>/src/...` or a registered export directory, automatically
    /// discovering and reopening the project via `meta.json` if needed (`docs/DAEMON.md` §4.2).
    pub fn materialize_for_uri(
        &self,
        uri_or_path: &str,
        cancel: &AtomicBool,
    ) -> Result<Arc<MaterializedFile>, ProjectError> {
        self.read_file_for_uri(uri_or_path, true, cancel)
    }

    /// Reads (and optionally materializes to disk) source for a `file://` URI or local path under
    /// `<cache_root>/v1/projects/<id>/src/...` or a registered export directory, automatically
    /// discovering and reopening the project via `meta.json` if needed.
    ///
    /// Pass `materialize = false` for open buffers in generic LSP mode (`dexrsReload: false`) so
    /// post-rename reads never overwrite an open buffer on disk.
    pub fn read_file_for_uri(
        &self,
        uri_or_path: &str,
        materialize: bool,
        cancel: &AtomicBool,
    ) -> Result<Arc<MaterializedFile>, ProjectError> {
        if cancel.load(Ordering::Relaxed) {
            return Err(ProjectError::Cancelled);
        }
        let local = parse_uri_or_path(uri_or_path).ok_or_else(|| {
            ProjectError::InvalidInput(format!("invalid URI/path `{uri_or_path}`"))
        })?;
        let (pid, rel_path) = if let Some(pair) = self.resolve_uri_to_project(uri_or_path) {
            pair
        } else {
            let _ = self.discover_for_path(&local)?;
            self.resolve_uri_to_project(uri_or_path).ok_or_else(|| {
                ProjectError::SymbolNotFound(format!(
                    "URI `{uri_or_path}` does not belong to any project"
                ))
            })?
        };
        // Ensure project is opened (handles lazy didOpen recovery via meta.json).
        let is_open = self
            .registry
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .slots
            .contains_key(&pid);
        if !is_open {
            let _ = self.discover_for_path(&local)?;
        }
        let rel_str = path_to_slash_string(&rel_path);
        let actor = self.get_or_activate_actor(&pid)?;
        actor.decompile_by_rel_path(rel_str, materialize, cancel)
    }

    /// Resolves the symbol, local variable, declaration, and bytecode provenance under
    /// `utf16_offset` inside the decompiled file identified by `file_path_or_uri`.
    pub fn resolve_cursor(
        &self,
        file_path_or_uri: &str,
        utf16_offset: u32,
        cancel: &AtomicBool,
    ) -> Result<ResolvedCursor, ProjectError> {
        self.resolve_cursor_with_materialize(file_path_or_uri, utf16_offset, true, cancel)
    }

    /// Resolves the symbol, local variable, declaration, and bytecode provenance under
    /// `utf16_offset` inside the decompiled file identified by `file_path_or_uri`, optionally
    /// suppressing disk materialization (`materialize = false`) for open buffers in generic mode.
    pub fn resolve_cursor_with_materialize(
        &self,
        file_path_or_uri: &str,
        utf16_offset: u32,
        materialize: bool,
        cancel: &AtomicBool,
    ) -> Result<ResolvedCursor, ProjectError> {
        if cancel.load(Ordering::Relaxed) {
            return Err(ProjectError::Cancelled);
        }
        let local = parse_uri_or_path(file_path_or_uri).ok_or_else(|| {
            ProjectError::InvalidInput(format!("invalid URI/path `{file_path_or_uri}`"))
        })?;
        let (pid, rel_path) = if let Some(pair) = self.resolve_uri_to_project(file_path_or_uri) {
            pair
        } else {
            let _ = self.discover_for_path(&local)?;
            self.resolve_uri_to_project(file_path_or_uri)
                .ok_or_else(|| {
                    ProjectError::SymbolNotFound(format!(
                        "path `{file_path_or_uri}` does not belong to any project"
                    ))
                })?
        };
        let is_open = self
            .registry
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .slots
            .contains_key(&pid);
        if !is_open {
            let _ = self.discover_for_path(&local)?;
        }
        let rel_str = path_to_slash_string(&rel_path);
        let actor = self.get_or_activate_actor(&pid)?;
        actor.resolve_cursor(rel_str, utf16_offset, materialize, cancel)
    }

    /// Searches degraded, hollowed, or verifier-rejected methods across `scope`
    /// (`Cached` by default, or cancellable `Package` / `All`).
    #[allow(clippy::too_many_arguments)]
    pub fn find_fallbacks(
        &self,
        id: &ProjectId,
        scope: FallbackScope,
        reason: Option<&str>,
        tier: Option<Tier>,
        limit: usize,
        cursor: Option<&str>,
        cancel: &AtomicBool,
    ) -> Result<FallbackSearchResult, ProjectError> {
        if cancel.load(Ordering::Relaxed) {
            return Err(ProjectError::Cancelled);
        }
        let actor = self.get_or_activate_actor(id)?;
        actor.find_fallbacks(
            scope,
            reason.map(ToOwned::to_owned),
            tier,
            limit,
            cursor.map(ToOwned::to_owned),
            cancel,
        )
    }

    /// Validates, persists via lockfile merge, runs `replan_aliases`, and invalidates only
    /// affected files for a user symbol or local rename (`new_name == ""` reverts).
    pub fn apply_rename(
        &self,
        id: &ProjectId,
        kind: RenameKind,
        target: &str,
        new_name: &str,
    ) -> Result<EditResult, ProjectError> {
        let actor = self.get_or_activate_actor(id)?;
        actor.apply_rename(kind, target.to_owned(), new_name.to_owned())
    }

    /// Validates, sanitizes, persists via lockfile merge, and invalidates the declaring file
    /// for a user comment (`text == ""` deletes).
    pub fn apply_comment(
        &self,
        id: &ProjectId,
        kind: CommentKind,
        target: &str,
        text: &str,
    ) -> Result<EditResult, ProjectError> {
        let actor = self.get_or_activate_actor(id)?;
        actor.apply_comment(kind, target.to_owned(), text.to_owned())
    }

    /// Checks `<project_file>` via cheap `stat()` and reloads / replans / evicts affected
    /// units if another process modified `.dexrs-project.json`.
    pub fn sync_sidecar_if_changed(
        &self,
        id: &ProjectId,
    ) -> Result<Option<EditResult>, ProjectError> {
        let actor = self.get_or_activate_actor(id)?;
        actor.sync_sidecar_if_changed()
    }

    /// Polls every currently resident project for external `.dexrs-project.json` modifications
    /// using cheap `stat()` checks, returning only projects whose sidecar actually changed.
    ///
    /// Evicted (non-resident) projects are skipped so background watchers never trigger
    /// unwanted re-activation.
    #[must_use]
    pub fn poll_external_sidecar_changes(&self) -> Vec<ExternalSidecarUpdate> {
        let never = AtomicBool::new(false);
        let mut seen = HashMap::new();
        self.poll_sidecar_updates_since(&mut seen, &never)
    }

    /// Revision-tracked, cancellable sidecar poll for long-lived watchers (such as LSP
    /// sessions).
    ///
    /// Unlike an edge-triggered stat poll, each caller tracks its own `seen_revisions` map so
    /// updates consumed by fast-lane background syncs or by other concurrent LSP sessions on
    /// the same daemon are never lost.
    #[must_use]
    pub fn poll_sidecar_updates_since(
        &self,
        seen_revisions: &mut HashMap<ProjectId, u64>,
        cancel: &AtomicBool,
    ) -> Vec<ExternalSidecarUpdate> {
        if cancel.load(Ordering::Relaxed) {
            return Vec::new();
        }
        let resident: Vec<(ProjectId, Arc<ProjectActor>)> = {
            let reg = self
                .registry
                .read()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            reg.slots
                .values()
                .filter_map(|slot| {
                    slot.actor
                        .as_ref()
                        .map(|a| (slot.id.clone(), Arc::clone(a)))
                })
                .collect()
        };
        let mut updates = Vec::new();
        for (pid, actor) in resident {
            if cancel.load(Ordering::Relaxed) {
                break;
            }
            let prev = seen_revisions.get(&pid).copied();
            if let Ok((current_rev, edits)) = actor.poll_edits_since(prev, cancel) {
                seen_revisions.insert(pid.clone(), current_rev);
                for edit in edits {
                    if edit.changed {
                        updates.push(ExternalSidecarUpdate {
                            project_id: pid.clone(),
                            edit,
                        });
                    }
                }
            }
        }
        updates
    }

    /// Returns the active package filter configuration, manifest package, and visibility stats.
    pub fn get_filters(&self, id: &ProjectId) -> Result<FilterState, ProjectError> {
        let actor = self.get_or_activate_actor(id)?;
        actor.get_filters()
    }

    /// Validates, persists to `.dexrs-project.json`, compiles, and activates a new
    /// [`FilterConfig`].
    pub fn set_filters(
        &self,
        id: &ProjectId,
        config: FilterConfig,
    ) -> Result<FilterState, ProjectError> {
        let actor = self.get_or_activate_actor(id)?;
        actor.set_filters(config)
    }

    /// Toggles a built-in or saved package filter preset on/off, persists to `.dexrs-project.json`,
    /// and returns the updated [`FilterState`] plus the preset's new active state.
    pub fn toggle_filter_preset(
        &self,
        id: &ProjectId,
        preset_id: &str,
    ) -> Result<(FilterState, bool), ProjectError> {
        let actor = self.get_or_activate_actor(id)?;
        actor.toggle_filter_preset(preset_id.to_owned())
    }

    /// Adds a package exclusion rule (`^<pkg>(\.|$)` or `^<pkg>$` when `exact_only`), persists
    /// to `.dexrs-project.json`, and returns the updated [`FilterState`].
    pub fn add_exclude_package(
        &self,
        id: &ProjectId,
        package: &str,
        exact_only: bool,
    ) -> Result<FilterState, ProjectError> {
        let actor = self.get_or_activate_actor(id)?;
        actor.add_exclude_package(package.to_owned(), exact_only)
    }

    /// Searches numeric and byte-array constants across bytecode immediates, ALU literals,
    /// sparse switches, `fill-array-data` payloads, and static field initializers (lazily
    /// builds `ConstantIndex` on first use; fast lane, cancellable).
    #[allow(clippy::too_many_arguments)]
    pub fn search_constants(
        &self,
        id: &ProjectId,
        query: ConstantQuery,
        ignore_filters: bool,
        limit: usize,
        cursor: Option<&str>,
        cancel: &AtomicBool,
    ) -> Result<ConstantSearchResult, ProjectError> {
        if cancel.load(Ordering::Relaxed) {
            return Err(ProjectError::Cancelled);
        }
        let actor = self.get_or_activate_actor(id)?;
        actor.search_constants(
            query,
            ignore_filters,
            limit,
            cursor.map(ToOwned::to_owned),
            cancel,
        )
    }

    /// Finds every call site invoking methods matching `query` (supporting both defined app
    /// methods and external Android/JDK framework methods; fast lane, cancellable).
    #[allow(clippy::too_many_arguments)]
    pub fn find_calls(
        &self,
        id: &ProjectId,
        query: CallQuery,
        ignore_filters: bool,
        limit: usize,
        cursor: Option<&str>,
        cancel: &AtomicBool,
    ) -> Result<FindCallsResult, ProjectError> {
        if cancel.load(Ordering::Relaxed) {
            return Err(ProjectError::Cancelled);
        }
        let actor = self.get_or_activate_actor(id)?;
        actor.find_calls(
            query,
            ignore_filters,
            limit,
            cursor.map(ToOwned::to_owned),
            cancel,
        )
    }

    /// Finds shortest directed call path(s) between `from` and `to` method or class descriptors
    /// via bounded bidirectional BFS (fast lane, cancellable).
    #[allow(clippy::too_many_arguments)]
    pub fn find_call_path(
        &self,
        id: &ProjectId,
        from: &[String],
        to: &[String],
        opts: CallPathOptions,
        ignore_filters: bool,
        cancel: &AtomicBool,
    ) -> Result<CallPathResult, ProjectError> {
        if cancel.load(Ordering::Relaxed) {
            return Err(ProjectError::Cancelled);
        }
        let actor = self.get_or_activate_actor(id)?;
        actor.find_call_path(from.to_vec(), to.to_vec(), opts, ignore_filters, cancel)
    }

    /// Imports symbol renames from a `ProGuard`, Tiny v2, or JOBF mapping text, persists them
    /// atomically to `.dexrs-project.json`, replans aliases, and invalidates affected files.
    pub fn import_mappings(
        &self,
        id: &ProjectId,
        text: &str,
        opts: MappingImportOptions,
    ) -> Result<MappingImportOutcome, ProjectError> {
        let actor = self.get_or_activate_actor(id)?;
        actor.import_mappings(text.to_owned(), opts)
    }

    /// Exports active user renames from `.dexrs-project.json` in `ProGuard`, Tiny v2, or JOBF
    /// format.
    pub fn export_mappings(
        &self,
        id: &ProjectId,
        format: MappingFormat,
    ) -> Result<String, ProjectError> {
        let actor = self.get_or_activate_actor(id)?;
        actor.export_mappings(format)
    }

    /// Decompiles the unit owning `class_id` with temporary per-buffer overrides (target
    /// language, tidy, `rename_short`, `compose_plain`) without mutating the project-wide cache
    /// or `src/` files on disk (compute lane, cancellable).
    pub fn decompile_with_overrides(
        &self,
        id: &ProjectId,
        class_id: ClassId,
        overrides: BufferDecompileOverrides,
        cancel: &AtomicBool,
    ) -> Result<ReconfiguredFile, ProjectError> {
        if cancel.load(Ordering::Relaxed) {
            return Err(ProjectError::Cancelled);
        }
        let actor = self.get_or_activate_actor(id)?;
        actor.decompile_with_overrides(class_id, overrides, cancel)
    }

    /// Decompiles one method with temporary per-buffer overrides (for example switching
    /// Java↔Kotlin on the fly without opening a second project; compute lane, cancellable).
    pub fn decompile_method_with_overrides(
        &self,
        id: &ProjectId,
        method_desc: &str,
        overrides: BufferDecompileOverrides,
        cancel: &AtomicBool,
    ) -> Result<MethodDecompileResult, ProjectError> {
        if cancel.load(Ordering::Relaxed) {
            return Err(ProjectError::Cancelled);
        }
        let actor = self.get_or_activate_actor(id)?;
        actor.decompile_method_with_overrides(method_desc.to_owned(), overrides, cancel)
    }

    /// Reads an entry (such as `assets/config.json`, `res/xml/network_security_config.xml`, or
    /// `META-INF/MANIFEST.MF`) from the snapshotted APK/ZIP archive or unpacked directory,
    /// enforcing strict path validation and `max_bytes` bounds (fast lane).
    pub fn read_archive_entry(
        &self,
        id: &ProjectId,
        entry: &str,
        encoding: ArchiveEntryEncoding,
        max_bytes: usize,
    ) -> Result<ArchiveEntryContent, ProjectError> {
        let actor = self.get_or_activate_actor(id)?;
        actor.read_archive_entry(entry.to_owned(), encoding, max_bytes)
    }

    /// Resolves a single Android resource ID (e.g. `0x7f1304a2`) from `resources.arsc` (lazily
    /// parsed once per project; fast lane).
    pub fn resolve_resource(
        &self,
        id: &ProjectId,
        res_id: u32,
    ) -> Result<Option<ResourceEntry>, ProjectError> {
        let actor = self.get_or_activate_actor(id)?;
        actor.resolve_resource(res_id)
    }

    /// Batch-resolves multiple Android resource IDs from `resources.arsc` in a single round-trip
    /// (used by LSP inlay hints; fast lane).
    pub fn resolve_resources_batch(
        &self,
        id: &ProjectId,
        res_ids: &[u32],
    ) -> Result<Vec<ResourceEntry>, ProjectError> {
        let actor = self.get_or_activate_actor(id)?;
        actor.resolve_resources_batch(res_ids.to_vec())
    }

    /// Searches decoded `resources.arsc` entries by optional type (`"string"`, `"xml"`, `"id"`,
    /// etc.) and case-insensitive name/value substring with pagination (fast lane).
    pub fn search_resources(
        &self,
        id: &ProjectId,
        type_filter: Option<&str>,
        query: &str,
        limit: usize,
        cursor: Option<&str>,
    ) -> Result<PagedResult<ResourceEntry>, ProjectError> {
        let actor = self.get_or_activate_actor(id)?;
        actor.search_resources(
            type_filter.map(ToOwned::to_owned),
            query.to_owned(),
            limit,
            cursor.map(ToOwned::to_owned),
        )
    }

    /// Evaluates a DEX method interactively through the wired [`dexrs_plugin::EvalService`] on
    /// the project actor's **compute lane** so fast-lane LSP/MCP queries are never blocked
    /// (`docs/VM.md` §2–§3).
    pub fn eval_method(
        &self,
        id: &ProjectId,
        params: EvalMethodParams,
        cancel: &AtomicBool,
    ) -> Result<EvalResponse, ProjectError> {
        self.eval_method_report(id, params, cancel)
            .map(|report| report.response)
    }

    /// Evaluates a DEX method interactively and returns the full [`EvalReport`] including
    /// structured `missing_env` diagnostics.
    pub fn eval_method_report(
        &self,
        id: &ProjectId,
        params: EvalMethodParams,
        cancel: &AtomicBool,
    ) -> Result<EvalReport, ProjectError> {
        if cancel.load(Ordering::Relaxed) {
            return Err(ProjectError::Cancelled);
        }
        if !self.allow_host_overlay_paths
            && params
                .overlays
                .iter()
                .any(|ov| matches!(ov, EvalOverlay::DexFile(_) | EvalOverlay::JavaFile(_)))
        {
            return Err(ProjectError::InvalidInput(
                "host filesystem overlays (`dex_path` / `java_path`) are disabled; pass inline `java_source` instead".to_owned(),
            ));
        }
        if !self.allow_host_overlay_paths && (params.use_runidbg || params.runidbg_path.is_some()) {
            return Err(ProjectError::InvalidInput(
                "native ARM64 co-emulation (`use_runidbg` / `runidbg_path`) is disabled on remote or restricted sessions".to_owned(),
            ));
        }
        if !self.allow_host_overlay_paths
            && params
                .trace_limit
                .is_none_or(|n| n > MAX_REMOTE_TRACE_LIMIT)
        {
            return Err(ProjectError::InvalidInput(format!(
                "unlimited or oversized trace_limit (> {MAX_REMOTE_TRACE_LIMIT}) is disabled on remote servers"
            )));
        }
        let actor = self.get_or_activate_actor(id)?;
        actor.eval_method(params, cancel)
    }

    /// Opens a persistent stateful sandbox evaluation session bound to project `id` on the
    /// compute lane, returning an opaque `session_id` and any `setup_reports`.
    pub fn eval_session_open(
        &self,
        id: &ProjectId,
        params: EvalSessionOpenParams,
        cancel: &AtomicBool,
    ) -> Result<EvalSessionOpenResult, ProjectError> {
        if cancel.load(Ordering::Relaxed) {
            return Err(ProjectError::Cancelled);
        }
        if !self.allow_host_overlay_paths {
            return Err(ProjectError::InvalidInput(
                "persistent eval sessions are disabled on remote servers; use single-shot eval_method with setup_calls".to_owned(),
            ));
        }
        let actor = self.get_or_activate_actor(id)?;
        let result = actor.eval_session_open(params, cancel)?;
        let registered = {
            let reg = self
                .registry
                .read()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if reg.slots.contains_key(id) {
                let mut sessions = self
                    .session_project
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                sessions.insert(result.session_id.to_string(), id.clone());
                true
            } else {
                false
            }
        };
        if !registered {
            if let Some(eval_service) = self.hook_factory.eval_service() {
                let _ = eval_service.close_eval_session(&result.session_id);
            }
            return Err(ProjectError::NotFound(id.clone()));
        }
        Ok(result)
    }

    /// Executes one method call inside an open persistent evaluation session, resolving analyst
    /// renames from the owning project and enforcing remote `trace_limit` caps.
    pub fn eval_session_call(
        &self,
        session_id: &str,
        params: EvalSessionCallParams,
        cancel: &AtomicBool,
    ) -> Result<EvalReport, ProjectError> {
        if cancel.load(Ordering::Relaxed) {
            return Err(ProjectError::Cancelled);
        }
        if session_id.trim().is_empty() {
            return Err(ProjectError::InvalidInput(
                "`session_id` must not be empty".to_owned(),
            ));
        }
        if !self.allow_host_overlay_paths
            && params
                .trace_limit
                .is_none_or(|n| n > MAX_REMOTE_TRACE_LIMIT)
        {
            return Err(ProjectError::InvalidInput(format!(
                "unlimited or oversized trace_limit (> {MAX_REMOTE_TRACE_LIMIT}) is disabled on remote servers"
            )));
        }
        let Some(eval_service) = self.hook_factory.eval_service() else {
            return Err(ProjectError::Plugin(
                "evaluation service is not available in this server build".to_owned(),
            ));
        };
        let project_id = {
            let sessions = self
                .session_project
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            sessions.get(session_id).cloned()
        };
        let res = if let Some(pid) = project_id {
            if let Ok(actor) = self.get_or_activate_actor(&pid) {
                actor.eval_session_call(session_id.to_owned(), params, cancel)
            } else {
                let normalized_target = unescape_eval_target(&params.target)?;
                let target_override = eval_target_to_override(&normalized_target)?;
                let req = build_eval_session_call_request(target_override, &params);
                eval_service
                    .call_eval_session(session_id, &req)
                    .map_err(ProjectError::InvalidInput)
            }
        } else {
            let normalized_target = unescape_eval_target(&params.target)?;
            let target_override = eval_target_to_override(&normalized_target)?;
            let req = build_eval_session_call_request(target_override, &params);
            eval_service
                .call_eval_session(session_id, &req)
                .map_err(ProjectError::InvalidInput)
        };
        if let Err(ProjectError::InvalidInput(ref msg)) = res {
            if is_dead_eval_session_error(msg) {
                let mut sessions = self
                    .session_project
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                sessions.remove(session_id);
            }
        }
        res
    }

    /// Closes an open persistent evaluation session, returning final session statistics and
    /// captured artifacts/events and removing its project mapping.
    pub fn eval_session_close(
        &self,
        session_id: &str,
    ) -> Result<EvalSessionCloseResult, ProjectError> {
        if session_id.trim().is_empty() {
            return Err(ProjectError::InvalidInput(
                "`session_id` must not be empty".to_owned(),
            ));
        }
        let Some(eval_service) = self.hook_factory.eval_service() else {
            return Err(ProjectError::Plugin(
                "evaluation service is not available in this server build".to_owned(),
            ));
        };
        let res = eval_service
            .close_eval_session(session_id)
            .map_err(ProjectError::InvalidInput);
        let mut sessions = self
            .session_project
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        sessions.remove(session_id);
        res
    }

    // -----------------------------------------------------------------------
    // Internal registry & actor management
    // -----------------------------------------------------------------------

    fn get_or_activate_actor(&self, id: &ProjectId) -> Result<Arc<ProjectActor>, ProjectError> {
        // Fast path: already resident.
        let (
            spec_to_activate,
            expected_canonical,
            expected_input_kind,
            expected_sha256,
            snapshot_sources,
            existing_stamps,
        ) = {
            let reg = self
                .registry
                .read()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let slot = reg
                .slots
                .get(id)
                .ok_or_else(|| ProjectError::NotFound(id.clone()))?;
            if let Some(actor) = &slot.actor {
                let tick = self.access_seq.fetch_add(1, Ordering::Relaxed) + 1;
                slot.last_used.store(tick, Ordering::Relaxed);
                return Ok(Arc::clone(actor));
            }
            (
                slot.spec.clone(),
                slot.canonical_input.clone(),
                slot.input_kind,
                slot.expected_input_sha256.clone(),
                slot.snapshot_sources.clone(),
                slot.input_stamps.clone(),
            )
        };

        // Re-activate evicted project transparently without holding registry lock.
        let (plugin_opts, hook_session) = self
            .hook_factory
            .create(&spec_to_activate.plugins, &spec_to_activate.plugin_options)
            .map_err(ProjectError::Plugin)?;

        // Prefer immutable `blobs/<sha256>.bin` snapshots when all input files were snapshotted
        // to disk; otherwise re-load from the original path and verify SHA-256 identity.
        let loaded = if let Some(blob_loaded) = try_load_from_blobs(
            &expected_canonical,
            expected_input_kind,
            &expected_sha256,
            &snapshot_sources,
            &existing_stamps,
        ) {
            blob_loaded
        } else {
            let canonical_input = canonicalize_existing(&spec_to_activate.path)?;
            let fresh = load_and_snapshot_input(&self.cache, &spec_to_activate, &canonical_input)?;
            if fresh.input_sha256 != expected_sha256 || fresh.input_kind != expected_input_kind {
                return Err(ProjectError::InvalidInput(format!(
                    "project `{id}` input `{}` changed on disk (expected sha256 `{expected_sha256}`, found `{}`); call reload_project or open_project",
                    canonical_input.display(),
                    fresh.input_sha256
                )));
            }
            fresh
        };
        let (new_actor, summary) =
            self.spawn_actor(id, spec_to_activate, loaded, plugin_opts, hook_session)?;

        let (active_actor, evicted) = {
            let mut reg = self
                .registry
                .write()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let tick = self.access_seq.fetch_add(1, Ordering::Relaxed) + 1;
            let Some(slot) = reg.slots.get_mut(id) else {
                // Explicitly closed while we were reactivating.
                drop(reg);
                drop(new_actor);
                return Err(ProjectError::NotFound(id.clone()));
            };
            if let Some(existing) = &slot.actor {
                slot.last_used.store(tick, Ordering::Relaxed);
                (Arc::clone(existing), vec![new_actor])
            } else {
                slot.actor = Some(Arc::clone(&new_actor));
                slot.summary = summary;
                slot.last_used.store(tick, Ordering::Relaxed);
                let evicted = evict_lru_actors(&mut reg, id, self.max_resident_projects);
                (new_actor, evicted)
            }
        };
        // Drop evicted actors outside the registry lock so supervisor threads join cleanly.
        drop(evicted);
        Ok(active_actor)
    }

    fn install_slot(&self, slot: ProjectSlot) -> Vec<Arc<ProjectActor>> {
        let mut reg = self
            .registry
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let tick = self.access_seq.fetch_add(1, Ordering::Relaxed) + 1;
        slot.last_used.store(tick, Ordering::Relaxed);
        let keep_id = slot.id.clone();
        let prev = reg.slots.insert(keep_id.clone(), slot);
        let mut evicted = evict_lru_actors(&mut reg, &keep_id, self.max_resident_projects);
        if let Some(old) = prev.and_then(|s| s.actor) {
            evicted.push(old);
        }
        evicted
    }

    fn update_slot_summary(&self, id: &ProjectId, summary: ProjectSummary) {
        if let Ok(mut reg) = self.registry.write() {
            if let Some(slot) = reg.slots.get_mut(id) {
                slot.summary = summary;
            }
        }
    }

    fn extract_cache_project_and_rel(&self, path: &Path) -> Option<(ProjectId, PathBuf)> {
        let raw_projects = self.cache.projects_dir();
        let canon_projects = canonicalize_best_effort(&raw_projects);
        let rest = path
            .strip_prefix(&canon_projects)
            .or_else(|_| path.strip_prefix(&raw_projects))
            .ok()?;
        let mut comps = rest.components();
        let pid_seg = match comps.next()? {
            Component::Normal(os) => os.to_str()?,
            _ => return None,
        };
        let pid = ProjectId::parse(pid_seg).ok()?;
        match comps.next() {
            Some(Component::Normal(os)) if os == "src" => {
                let rel: PathBuf = comps.collect();
                Some((pid, rel))
            }
            _ => None,
        }
    }

    fn spawn_actor(
        &self,
        project_id: &ProjectId,
        spec: ProjectSpec,
        loaded: LoadedInput,
        plugin_opts: PluginOptions,
        hook_session: Box<dyn HookSession>,
    ) -> Result<(Arc<ProjectActor>, ProjectSummary), ProjectError> {
        let lease = self.cache.acquire_lease(project_id.as_str())?;
        let meta = ProjectMeta {
            project_id: project_id.as_str().to_owned(),
            input_path: loaded.canonical_input.display().to_string(),
            input_sha256: loaded.input_sha256.clone(),
            tool_version: env!("CARGO_PKG_VERSION").to_owned(),
            target: match spec.target {
                OutputTarget::Java => "java".to_owned(),
                OutputTarget::Kotlin => "kotlin".to_owned(),
            },
            last_used_unix: now_unix_secs(),
        };
        let spec_meta = ProjectSpecMeta {
            no_tidy: spec.no_tidy,
            rename_short: spec.rename_short,
            compose_plain: spec.compose_plain,
            verify: spec.verify.map(|v| match v {
                VerifyMode::Off => "off".to_owned(),
                VerifyMode::Report => "report".to_owned(),
                VerifyMode::Enforce => "enforce".to_owned(),
            }),
            plugins: spec.plugins.clone(),
            plugin_options: spec.plugin_options.clone(),
            kotlin_libraries: spec
                .kotlin_libraries
                .iter()
                .map(|p| p.display().to_string())
                .collect(),
            export_input_path: spec
                .input_path
                .as_ref()
                .map(|p| canonicalize_best_effort(p).display().to_string()),
            project_file: spec
                .project_file
                .as_ref()
                .map(|p| canonicalize_best_effort(p).display().to_string()),
        };
        let _ = self
            .cache
            .write_project_meta_with_spec(project_id.as_str(), &meta, &spec_meta);

        let fallback_edits = self
            .cache
            .project_edits_fallback_path(project_id.as_str())?;
        let primary_edits = spec
            .project_file
            .clone()
            .unwrap_or_else(|| default_sidecar_path(&loaded.canonical_input));
        let sidecar =
            SidecarStore::open(primary_edits, Some(fallback_edits), &loaded.input_sha256)?;

        let fast_queue = Arc::new(WorkQueue::new());
        let compute_queue = Arc::new(WorkQueue::new());
        let export_queue = Arc::new(WorkQueue::new());
        let export_progress = Arc::new(ExportProgress::default());
        let shutdown = Arc::new(AtomicBool::new(false));
        let constant_index_ready = Arc::new(AtomicBool::new(false));
        let resources_ready = Arc::new(AtomicBool::new(false));
        let input_stamps = loaded.stamps.clone();

        let (ready_tx, ready_rx) = mpsc::sync_channel::<Result<ProjectSummary, ProjectError>>(1);

        let params = SupervisorInit {
            project_id: project_id.clone(),
            spec,
            loaded,
            plugin_opts,
            hook_factory: Arc::clone(&self.hook_factory),
            hook_session,
            framework: Arc::clone(&self.framework),
            cache: self.cache.clone(),
            lease,
            sidecar,
            max_cached_units: self.max_cached_units,
            keep_stage_irs: self.keep_stage_irs,
            fast_lane_threads: self.fast_lane_threads,
            compute_lane_threads: self.compute_lane_threads,
            fast_queue: Arc::clone(&fast_queue),
            compute_queue: Arc::clone(&compute_queue),
            export_queue: Arc::clone(&export_queue),
            export_progress: Arc::clone(&export_progress),
            shutdown: Arc::clone(&shutdown),
            constant_index_ready: Arc::clone(&constant_index_ready),
            resources_ready: Arc::clone(&resources_ready),
            ready_tx,
        };

        let thread_name = format!("dexrs-proj-{}", project_id.as_str());
        let handle = thread::Builder::new()
            .name(thread_name)
            .spawn(move || run_project_supervisor(params))
            .map_err(|source| ProjectError::Io {
                path: PathBuf::from("<supervisor-thread>"),
                source,
            })?;

        match ready_rx.recv() {
            Ok(Ok(summary)) => Ok((
                Arc::new(ProjectActor {
                    fast_queue,
                    compute_queue,
                    export_queue,
                    export_progress,
                    shutdown,
                    constant_index_ready,
                    resources_ready,
                    input_stamps,
                    join_handle: Mutex::new(Some(handle)),
                }),
                summary,
            )),
            Ok(Err(err)) => {
                let _ = handle.join();
                Err(err)
            }
            Err(_) => {
                let _ = handle.join();
                Err(ProjectError::ActorClosed)
            }
        }
    }
}

fn evict_lru_actors(
    reg: &mut ProjectRegistry,
    keep_id: &ProjectId,
    max_resident: usize,
) -> Vec<Arc<ProjectActor>> {
    let mut evicted = Vec::new();
    loop {
        let resident_count = reg.slots.values().filter(|s| s.actor.is_some()).count();
        if resident_count <= max_resident {
            break;
        }
        let victim_id = reg
            .slots
            .values()
            .filter(|s| s.actor.is_some() && &s.id != keep_id)
            .min_by_key(|s| (s.last_used.load(Ordering::Relaxed), s.id.clone()))
            .map(|s| s.id.clone());
        let Some(vid) = victim_id else {
            break;
        };
        if let Some(slot) = reg.slots.get_mut(&vid) {
            if let Some(actor) = slot.actor.take() {
                slot.summary.resident = false;
                slot.summary.cached_units = 0;
                evicted.push(actor);
            }
        }
    }
    evicted
}

// ---------------------------------------------------------------------------
// Work queue & actor handle
// ---------------------------------------------------------------------------

struct WorkQueue<T> {
    state: Mutex<QueueState<T>>,
    cv: Condvar,
}

struct QueueState<T> {
    items: VecDeque<T>,
    closed: bool,
}

impl<T> WorkQueue<T> {
    fn new() -> Self {
        Self {
            state: Mutex::new(QueueState {
                items: VecDeque::new(),
                closed: false,
            }),
            cv: Condvar::new(),
        }
    }

    fn push(&self, item: T) -> Result<(), T> {
        let mut guard = self
            .state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if guard.closed {
            return Err(item);
        }
        guard.items.push_back(item);
        drop(guard);
        self.cv.notify_one();
        Ok(())
    }

    fn pop(&self) -> Option<T> {
        let mut guard = self
            .state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        loop {
            if let Some(item) = guard.items.pop_front() {
                return Some(item);
            }
            if guard.closed {
                return None;
            }
            guard = self
                .cv
                .wait(guard)
                .unwrap_or_else(std::sync::PoisonError::into_inner);
        }
    }

    fn close(&self) {
        let mut guard = self
            .state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        guard.closed = true;
        guard.items.clear();
        drop(guard);
        self.cv.notify_all();
    }
}

#[derive(Clone, Copy, Default)]
struct ExportState {
    running: bool,
    done: bool,
    exported_files: usize,
    total_files: usize,
    generation: u64,
}

#[derive(Default)]
struct ExportProgress {
    state: Mutex<ExportState>,
}

impl ExportProgress {
    fn snapshot(&self) -> BackgroundExportStatus {
        let s = self
            .state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        BackgroundExportStatus {
            running: s.running,
            done: s.done,
            exported_files: s.exported_files,
            total_files: s.total_files,
        }
    }

    fn invalidate(&self) {
        let mut s = self
            .state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        s.done = false;
        s.generation = s.generation.wrapping_add(1);
    }

    fn begin_run(&self) -> u64 {
        let mut s = self
            .state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        s.running = true;
        s.generation
    }

    fn set_total(&self, total: usize) {
        let mut s = self
            .state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        s.total_files = total;
        s.exported_files = 0;
    }

    fn add_exported(&self, delta: usize) {
        let mut s = self
            .state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        s.exported_files = s.exported_files.saturating_add(delta);
    }

    fn finish(&self, completed_ok: bool, expected_gen: u64) {
        let mut s = self
            .state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        s.running = false;
        if completed_ok && s.generation == expected_gen {
            s.done = true;
        }
    }
}

struct ExportRunningGuard<'a> {
    progress: &'a ExportProgress,
    expected_gen: u64,
    completed_ok: bool,
}

impl Drop for ExportRunningGuard<'_> {
    fn drop(&mut self) {
        self.progress.finish(self.completed_ok, self.expected_gen);
    }
}

struct ProjectActor {
    fast_queue: Arc<WorkQueue<ActorJob>>,
    compute_queue: Arc<WorkQueue<ActorJob>>,
    export_queue: Arc<WorkQueue<()>>,
    export_progress: Arc<ExportProgress>,
    shutdown: Arc<AtomicBool>,
    constant_index_ready: Arc<AtomicBool>,
    resources_ready: Arc<AtomicBool>,
    input_stamps: Vec<InputFileStamp>,
    join_handle: Mutex<Option<JoinHandle<()>>>,
}

impl Drop for ProjectActor {
    fn drop(&mut self) {
        self.shutdown.store(true, Ordering::SeqCst);
        self.fast_queue.close();
        self.compute_queue.close();
        self.export_queue.close();
        if let Ok(mut guard) = self.join_handle.lock() {
            if let Some(handle) = guard.take() {
                let _ = handle.join();
            }
        }
    }
}

type Reply<T> = mpsc::SyncSender<Result<T, ProjectError>>;

enum WarmTarget {
    File(FileKey),
    ClassRef(String),
    ClassId(ClassId),
    RelPath(String),
}

enum ActorJob {
    // Fast lane jobs (Level 1 + warm cache hits)
    Summary {
        reply: Reply<ProjectSummary>,
    },
    Status {
        reply: Reply<ProjectStatus>,
    },
    ApkInfo {
        include_archive_entries: bool,
        limit: usize,
        cursor: Option<String>,
        reply: Reply<ApkInfo>,
    },
    ListPackages {
        prefix: Option<String>,
        depth: Option<usize>,
        ignore_filters: bool,
        limit: usize,
        cursor: Option<String>,
        reply: Reply<PagedResult<PackageSummary>>,
    },
    ListPackagesTree {
        prefix: Option<String>,
        depth: Option<usize>,
        include_excluded: bool,
        limit: usize,
        cursor: Option<String>,
        reply: Reply<PackageTreeResult>,
    },
    ListClasses {
        filter: ClassFilter,
        ignore_filters: bool,
        limit: usize,
        cursor: Option<String>,
        reply: Reply<PagedResult<ClassSummary>>,
    },
    ClassOutline {
        class_ref: String,
        reply: Reply<ClassOutlineResult>,
    },
    SearchSymbols {
        query: String,
        kind: SymbolKindFilter,
        ignore_filters: bool,
        limit: usize,
        cursor: Option<String>,
        reply: Reply<PagedResult<SymbolMatch>>,
    },
    SearchStringsDex {
        query: String,
        match_mode: StringMatchMode,
        case_sensitive: bool,
        ignore_filters: bool,
        limit: usize,
        cursor: Option<String>,
        reply: Reply<CombinedStringSearchResult>,
    },
    GetXrefs {
        target: String,
        direction: XrefDirection,
        include_overrides: bool,
        limit: usize,
        cursor: Option<String>,
        reply: Reply<XrefResult>,
    },
    GetXrefsById {
        target: XrefTarget,
        include_overrides: bool,
        limit: usize,
        cursor: Option<String>,
        reply: Reply<XrefResult>,
    },
    GetCallGraph {
        method_desc: String,
        direction: CallGraphDirection,
        depth: usize,
        max_nodes: usize,
        cancel: Arc<AtomicBool>,
        reply: Reply<CallGraph>,
    },
    GetTypeHierarchy {
        class_ref: String,
        direction: HierarchyDirection,
        depth: usize,
        reply: Reply<TypeHierarchyResult>,
    },
    DisassembleClass {
        class_ref: String,
        reply: Reply<DisasmResult>,
    },
    DisassembleMethod {
        method_desc: String,
        format: DisasmFormat,
        reply: Reply<DisasmResult>,
    },
    GetEdits {
        reply: Reply<ProjectEdits>,
    },
    ResolveClass {
        class_ref: String,
        reply: Reply<ClassId>,
    },
    ResolveMethod {
        method_desc: String,
        reply: Reply<MethodId>,
    },
    ResolveField {
        field_desc: String,
        reply: Reply<FieldId>,
    },
    DescribeSymbol {
        target: NavTarget,
        reply: Reply<SymbolInfo>,
    },
    GetOverrides {
        method_id: MethodId,
        reply: Reply<Vec<MethodId>>,
    },
    GetImplementations {
        ty: TypeId,
        reply: Reply<Vec<ClassId>>,
    },
    CachedFileIfWarm {
        file_key: FileKey,
        reply: Reply<Option<Arc<MaterializedFile>>>,
    },
    FindFallbacksCached {
        reason: Option<String>,
        tier: Option<Tier>,
        limit: usize,
        cursor: Option<String>,
        cancel: Arc<AtomicBool>,
        reply: Reply<FallbackSearchResult>,
    },
    TryWarmFile {
        target: WarmTarget,
        no_tidy: Option<bool>,
        materialize: bool,
        reply: Reply<Option<Arc<MaterializedFile>>>,
    },
    TryWarmMethod {
        method_desc: String,
        no_tidy: Option<bool>,
        materialize: bool,
        reply: Reply<Option<MethodDecompileResult>>,
    },
    TryWarmResolveCursor {
        rel_path: String,
        utf16_offset: u32,
        materialize: bool,
        reply: Reply<Option<ResolvedCursor>>,
    },

    // Compute lane jobs (Level 2 planning, replan_aliases, cold decompiles, edits)
    SchedulePlan,
    SyncSidecarBackground,
    EnsurePlanned {
        cancel: Arc<AtomicBool>,
        reply: Reply<()>,
    },
    SearchStringsWithDecrypted {
        query: String,
        match_mode: StringMatchMode,
        case_sensitive: bool,
        ignore_filters: bool,
        limit: usize,
        cursor: Option<String>,
        cancel: Arc<AtomicBool>,
        reply: Reply<CombinedStringSearchResult>,
    },
    PlannedFileForClass {
        class_id: ClassId,
        cancel: Arc<AtomicBool>,
        reply: Reply<PlannedFileEntry>,
    },
    ListPlannedFiles {
        cancel: Arc<AtomicBool>,
        reply: Reply<Vec<PlannedFileEntry>>,
    },
    DecompileFile {
        file_key: FileKey,
        materialize: bool,
        cancel: Arc<AtomicBool>,
        reply: Reply<Arc<MaterializedFile>>,
    },
    DecompileClass {
        class_ref: String,
        no_tidy: Option<bool>,
        materialize: bool,
        cancel: Arc<AtomicBool>,
        reply: Reply<Arc<MaterializedFile>>,
    },
    DecompileUnitByClass {
        class_id: ClassId,
        materialize: bool,
        cancel: Arc<AtomicBool>,
        reply: Reply<Arc<MaterializedFile>>,
    },
    DecompileMethod {
        method_desc: String,
        no_tidy: Option<bool>,
        materialize: bool,
        cancel: Arc<AtomicBool>,
        reply: Reply<MethodDecompileResult>,
    },
    DecompileByRelPath {
        rel_path: String,
        materialize: bool,
        cancel: Arc<AtomicBool>,
        reply: Reply<Arc<MaterializedFile>>,
    },
    ResolveCursor {
        rel_path: String,
        utf16_offset: u32,
        materialize: bool,
        cancel: Arc<AtomicBool>,
        reply: Reply<ResolvedCursor>,
    },
    FindFallbacksCompute {
        scope: FallbackScope,
        reason: Option<String>,
        tier: Option<Tier>,
        limit: usize,
        cursor: Option<String>,
        cancel: Arc<AtomicBool>,
        reply: Reply<FallbackSearchResult>,
    },
    ApplyRename {
        kind: RenameKind,
        target: String,
        new_name: String,
        reply: Reply<EditResult>,
    },
    ApplyComment {
        kind: CommentKind,
        target: String,
        text: String,
        reply: Reply<EditResult>,
    },
    SyncSidecar {
        reply: Reply<Option<EditResult>>,
    },
    PollEditsSince {
        last_seen_revision: Option<u64>,
        cancel: Arc<AtomicBool>,
        reply: Reply<(u64, Vec<EditResult>)>,
    },
    GetFilters {
        reply: Reply<FilterState>,
    },
    SetFilters {
        config: FilterConfig,
        reply: Reply<FilterState>,
    },
    ToggleFilterPreset {
        preset_id: String,
        reply: Reply<(FilterState, bool)>,
    },
    AddExcludePackage {
        package: String,
        exact_only: bool,
        reply: Reply<FilterState>,
    },
    SearchConstants {
        query: ConstantQuery,
        ignore_filters: bool,
        limit: usize,
        cursor: Option<String>,
        cancel: Arc<AtomicBool>,
        reply: Reply<ConstantSearchResult>,
    },
    FindCalls {
        query: CallQuery,
        ignore_filters: bool,
        limit: usize,
        cursor: Option<String>,
        cancel: Arc<AtomicBool>,
        reply: Reply<FindCallsResult>,
    },
    FindCallPath {
        from: Vec<String>,
        to: Vec<String>,
        opts: CallPathOptions,
        ignore_filters: bool,
        cancel: Arc<AtomicBool>,
        reply: Reply<CallPathResult>,
    },
    ImportMappings {
        text: String,
        opts: MappingImportOptions,
        reply: Reply<MappingImportOutcome>,
    },
    ExportMappings {
        format: MappingFormat,
        reply: Reply<String>,
    },
    DecompileWithOverrides {
        class_id: ClassId,
        overrides: BufferDecompileOverrides,
        cancel: Arc<AtomicBool>,
        reply: Reply<ReconfiguredFile>,
    },
    DecompileMethodWithOverrides {
        method_desc: String,
        overrides: BufferDecompileOverrides,
        cancel: Arc<AtomicBool>,
        reply: Reply<MethodDecompileResult>,
    },
    ReadArchiveEntry {
        entry: String,
        encoding: ArchiveEntryEncoding,
        max_bytes: usize,
        reply: Reply<ArchiveEntryContent>,
    },
    ResolveResource {
        res_id: u32,
        reply: Reply<Option<ResourceEntry>>,
    },
    ResolveResourcesBatch {
        res_ids: Vec<u32>,
        reply: Reply<Vec<ResourceEntry>>,
    },
    SearchResources {
        type_filter: Option<String>,
        query: String,
        limit: usize,
        cursor: Option<String>,
        reply: Reply<PagedResult<ResourceEntry>>,
    },
    EvalMethod {
        params: Box<EvalMethodParams>,
        cancel: Arc<AtomicBool>,
        reply: Reply<EvalReport>,
    },
    EvalSessionOpen {
        params: Box<EvalSessionOpenParams>,
        cancel: Arc<AtomicBool>,
        reply: Reply<EvalSessionOpenResult>,
    },
    EvalSessionCall {
        session_id: String,
        params: Box<EvalSessionCallParams>,
        cancel: Arc<AtomicBool>,
        reply: Reply<EvalReport>,
    },
}

/// Bridges a borrowed `&AtomicBool` cancellation flag into a request-scoped `Arc<AtomicBool>`
/// while waiting on a `mpsc::Receiver` so callers never have to pass an `Arc` and cancellation
/// wakes immediately.
fn recv_cancellable<T>(
    rx: &mpsc::Receiver<Result<T, ProjectError>>,
    caller_cancel: &AtomicBool,
    job_cancel: &AtomicBool,
) -> Result<T, ProjectError> {
    loop {
        if caller_cancel.load(Ordering::Relaxed) {
            job_cancel.store(true, Ordering::SeqCst);
            return Err(ProjectError::Cancelled);
        }
        match rx.recv_timeout(Duration::from_millis(15)) {
            Ok(res) => return res,
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => return Err(ProjectError::ActorClosed),
        }
    }
}

impl ProjectActor {
    fn call_fast<T>(&self, build: impl FnOnce(Reply<T>) -> ActorJob) -> Result<T, ProjectError> {
        let (tx, rx) = mpsc::sync_channel(1);
        self.fast_queue
            .push(build(tx))
            .map_err(|_| ProjectError::ActorClosed)?;
        rx.recv().map_err(|_| ProjectError::ActorClosed)?
    }

    fn call_fast_cancellable<T>(
        &self,
        cancel: &AtomicBool,
        build: impl FnOnce(Arc<AtomicBool>, Reply<T>) -> ActorJob,
    ) -> Result<T, ProjectError> {
        if cancel.load(Ordering::Relaxed) {
            return Err(ProjectError::Cancelled);
        }
        let job_cancel = Arc::new(AtomicBool::new(false));
        let (tx, rx) = mpsc::sync_channel(1);
        self.fast_queue
            .push(build(Arc::clone(&job_cancel), tx))
            .map_err(|_| ProjectError::ActorClosed)?;
        recv_cancellable(&rx, cancel, &job_cancel)
    }

    fn call_compute<T>(&self, build: impl FnOnce(Reply<T>) -> ActorJob) -> Result<T, ProjectError> {
        let (tx, rx) = mpsc::sync_channel(1);
        self.compute_queue
            .push(build(tx))
            .map_err(|_| ProjectError::ActorClosed)?;
        rx.recv().map_err(|_| ProjectError::ActorClosed)?
    }

    fn call_compute_cancellable<T>(
        &self,
        cancel: &AtomicBool,
        build: impl FnOnce(Arc<AtomicBool>, Reply<T>) -> ActorJob,
    ) -> Result<T, ProjectError> {
        if cancel.load(Ordering::Relaxed) {
            return Err(ProjectError::Cancelled);
        }
        let job_cancel = Arc::new(AtomicBool::new(false));
        let (tx, rx) = mpsc::sync_channel(1);
        self.compute_queue
            .push(build(Arc::clone(&job_cancel), tx))
            .map_err(|_| ProjectError::ActorClosed)?;
        recv_cancellable(&rx, cancel, &job_cancel)
    }

    fn schedule_plan(&self) -> Result<(), ProjectError> {
        self.compute_queue
            .push(ActorJob::SchedulePlan)
            .map_err(|_| ProjectError::ActorClosed)
    }

    fn schedule_export_all(&self) -> Result<BackgroundExportStatus, ProjectError> {
        if self.shutdown.load(Ordering::Relaxed) {
            return Err(ProjectError::ActorClosed);
        }
        let mut should_push = false;
        let status = {
            let mut s = self
                .export_progress
                .state
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if !s.done && !s.running {
                s.running = true;
                should_push = true;
            }
            BackgroundExportStatus {
                running: s.running,
                done: s.done,
                exported_files: s.exported_files,
                total_files: s.total_files,
            }
        };
        if should_push && self.export_queue.push(()).is_err() {
            let mut s = self
                .export_progress
                .state
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            s.running = false;
            return Err(ProjectError::ActorClosed);
        }
        Ok(status)
    }

    fn ensure_planned(&self, cancel: &AtomicBool) -> Result<(), ProjectError> {
        self.call_compute_cancellable(cancel, |cancel, reply| ActorJob::EnsurePlanned {
            cancel,
            reply,
        })
    }

    fn summary(&self) -> Result<ProjectSummary, ProjectError> {
        self.call_fast(|reply| ActorJob::Summary { reply })
    }

    fn status(&self) -> Result<ProjectStatus, ProjectError> {
        self.call_fast(|reply| ActorJob::Status { reply })
    }

    fn apk_info(
        &self,
        include_archive_entries: bool,
        limit: usize,
        cursor: Option<String>,
    ) -> Result<ApkInfo, ProjectError> {
        let build = |reply| ActorJob::ApkInfo {
            include_archive_entries,
            limit,
            cursor,
            reply,
        };
        if self.resources_ready.load(Ordering::Acquire) {
            self.call_fast(build)
        } else {
            self.call_compute(build)
        }
    }

    fn list_packages(
        &self,
        prefix: Option<String>,
        depth: Option<usize>,
        ignore_filters: bool,
        limit: usize,
        cursor: Option<String>,
    ) -> Result<PagedResult<PackageSummary>, ProjectError> {
        self.call_fast(|reply| ActorJob::ListPackages {
            prefix,
            depth,
            ignore_filters,
            limit,
            cursor,
            reply,
        })
    }

    fn list_packages_tree(
        &self,
        prefix: Option<String>,
        depth: Option<usize>,
        include_excluded: bool,
        limit: usize,
        cursor: Option<String>,
    ) -> Result<PackageTreeResult, ProjectError> {
        self.call_fast(|reply| ActorJob::ListPackagesTree {
            prefix,
            depth,
            include_excluded,
            limit,
            cursor,
            reply,
        })
    }

    fn list_classes(
        &self,
        filter: ClassFilter,
        ignore_filters: bool,
        limit: usize,
        cursor: Option<String>,
    ) -> Result<PagedResult<ClassSummary>, ProjectError> {
        self.call_fast(|reply| ActorJob::ListClasses {
            filter,
            ignore_filters,
            limit,
            cursor,
            reply,
        })
    }

    fn class_outline(&self, class_ref: String) -> Result<ClassOutlineResult, ProjectError> {
        self.call_fast(|reply| ActorJob::ClassOutline { class_ref, reply })
    }

    fn search_symbols(
        &self,
        query: String,
        kind: SymbolKindFilter,
        ignore_filters: bool,
        limit: usize,
        cursor: Option<String>,
    ) -> Result<PagedResult<SymbolMatch>, ProjectError> {
        self.call_fast(|reply| ActorJob::SearchSymbols {
            query,
            kind,
            ignore_filters,
            limit,
            cursor,
            reply,
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn search_strings(
        &self,
        query: String,
        match_mode: StringMatchMode,
        case_sensitive: bool,
        include_decrypted: bool,
        ignore_filters: bool,
        limit: usize,
        cursor: Option<String>,
        cancel: &AtomicBool,
    ) -> Result<CombinedStringSearchResult, ProjectError> {
        if include_decrypted {
            self.call_compute_cancellable(cancel, |cancel, reply| {
                ActorJob::SearchStringsWithDecrypted {
                    query,
                    match_mode,
                    case_sensitive,
                    ignore_filters,
                    limit,
                    cursor,
                    cancel,
                    reply,
                }
            })
        } else {
            self.call_fast(|reply| ActorJob::SearchStringsDex {
                query,
                match_mode,
                case_sensitive,
                ignore_filters,
                limit,
                cursor,
                reply,
            })
        }
    }

    fn get_xrefs(
        &self,
        target: String,
        direction: XrefDirection,
        include_overrides: bool,
        limit: usize,
        cursor: Option<String>,
    ) -> Result<XrefResult, ProjectError> {
        self.call_fast(|reply| ActorJob::GetXrefs {
            target,
            direction,
            include_overrides,
            limit,
            cursor,
            reply,
        })
    }

    fn get_xrefs_by_id(
        &self,
        target: XrefTarget,
        include_overrides: bool,
        limit: usize,
        cursor: Option<String>,
    ) -> Result<XrefResult, ProjectError> {
        self.call_fast(|reply| ActorJob::GetXrefsById {
            target,
            include_overrides,
            limit,
            cursor,
            reply,
        })
    }

    fn get_call_graph(
        &self,
        method_desc: String,
        direction: CallGraphDirection,
        depth: usize,
        max_nodes: usize,
        cancel: &AtomicBool,
    ) -> Result<CallGraph, ProjectError> {
        self.call_fast_cancellable(cancel, |cancel, reply| ActorJob::GetCallGraph {
            method_desc,
            direction,
            depth,
            max_nodes,
            cancel,
            reply,
        })
    }

    fn get_type_hierarchy(
        &self,
        class_ref: String,
        direction: HierarchyDirection,
        depth: usize,
    ) -> Result<TypeHierarchyResult, ProjectError> {
        self.call_fast(|reply| ActorJob::GetTypeHierarchy {
            class_ref,
            direction,
            depth,
            reply,
        })
    }

    fn disassemble_class(&self, class_ref: String) -> Result<DisasmResult, ProjectError> {
        self.call_fast(|reply| ActorJob::DisassembleClass { class_ref, reply })
    }

    fn disassemble_method(
        &self,
        method_desc: String,
        format: DisasmFormat,
    ) -> Result<DisasmResult, ProjectError> {
        self.call_fast(|reply| ActorJob::DisassembleMethod {
            method_desc,
            format,
            reply,
        })
    }

    fn get_edits(&self) -> Result<ProjectEdits, ProjectError> {
        self.call_fast(|reply| ActorJob::GetEdits { reply })
    }

    fn resolve_class(&self, class_ref: String) -> Result<ClassId, ProjectError> {
        self.call_fast(|reply| ActorJob::ResolveClass { class_ref, reply })
    }

    fn resolve_method(&self, method_desc: String) -> Result<MethodId, ProjectError> {
        self.call_fast(|reply| ActorJob::ResolveMethod { method_desc, reply })
    }

    fn resolve_field(&self, field_desc: String) -> Result<FieldId, ProjectError> {
        self.call_fast(|reply| ActorJob::ResolveField { field_desc, reply })
    }

    fn describe_symbol(&self, target: NavTarget) -> Result<SymbolInfo, ProjectError> {
        self.call_fast(|reply| ActorJob::DescribeSymbol { target, reply })
    }

    fn get_overrides(&self, method_id: MethodId) -> Result<Vec<MethodId>, ProjectError> {
        self.call_fast(|reply| ActorJob::GetOverrides { method_id, reply })
    }

    fn get_implementations(&self, ty: TypeId) -> Result<Vec<ClassId>, ProjectError> {
        self.call_fast(|reply| ActorJob::GetImplementations { ty, reply })
    }

    fn planned_file_for_class(
        &self,
        class_id: ClassId,
        cancel: &AtomicBool,
    ) -> Result<PlannedFileEntry, ProjectError> {
        self.call_compute_cancellable(cancel, |cancel, reply| ActorJob::PlannedFileForClass {
            class_id,
            cancel,
            reply,
        })
    }

    fn list_planned_files(
        &self,
        cancel: &AtomicBool,
    ) -> Result<Vec<PlannedFileEntry>, ProjectError> {
        self.call_compute_cancellable(cancel, |cancel, reply| ActorJob::ListPlannedFiles {
            cancel,
            reply,
        })
    }

    fn cached_file_if_warm(
        &self,
        file_key: FileKey,
    ) -> Result<Option<Arc<MaterializedFile>>, ProjectError> {
        self.call_fast(|reply| ActorJob::CachedFileIfWarm { file_key, reply })
    }

    fn decompile_file(
        &self,
        file_key: FileKey,
        materialize: bool,
        cancel: &AtomicBool,
    ) -> Result<Arc<MaterializedFile>, ProjectError> {
        if cancel.load(Ordering::Relaxed) {
            return Err(ProjectError::Cancelled);
        }
        if let Some(hit) = self.call_fast(|reply| ActorJob::TryWarmFile {
            target: WarmTarget::File(file_key),
            no_tidy: None,
            materialize,
            reply,
        })? {
            return Ok(hit);
        }
        self.call_compute_cancellable(cancel, |cancel, reply| ActorJob::DecompileFile {
            file_key,
            materialize,
            cancel,
            reply,
        })
    }

    fn decompile_class(
        &self,
        class_ref: String,
        no_tidy: Option<bool>,
        materialize: bool,
        cancel: &AtomicBool,
    ) -> Result<Arc<MaterializedFile>, ProjectError> {
        if cancel.load(Ordering::Relaxed) {
            return Err(ProjectError::Cancelled);
        }
        if let Some(hit) = self.call_fast(|reply| ActorJob::TryWarmFile {
            target: WarmTarget::ClassRef(class_ref.clone()),
            no_tidy,
            materialize,
            reply,
        })? {
            return Ok(hit);
        }
        self.call_compute_cancellable(cancel, |cancel, reply| ActorJob::DecompileClass {
            class_ref,
            no_tidy,
            materialize,
            cancel,
            reply,
        })
    }

    fn decompile_unit_by_class(
        &self,
        class_id: ClassId,
        materialize: bool,
        cancel: &AtomicBool,
    ) -> Result<Arc<MaterializedFile>, ProjectError> {
        if cancel.load(Ordering::Relaxed) {
            return Err(ProjectError::Cancelled);
        }
        if let Some(hit) = self.call_fast(|reply| ActorJob::TryWarmFile {
            target: WarmTarget::ClassId(class_id),
            no_tidy: None,
            materialize,
            reply,
        })? {
            return Ok(hit);
        }
        self.call_compute_cancellable(cancel, |cancel, reply| ActorJob::DecompileUnitByClass {
            class_id,
            materialize,
            cancel,
            reply,
        })
    }

    fn decompile_method(
        &self,
        method_desc: String,
        no_tidy: Option<bool>,
        materialize: bool,
        cancel: &AtomicBool,
    ) -> Result<MethodDecompileResult, ProjectError> {
        if cancel.load(Ordering::Relaxed) {
            return Err(ProjectError::Cancelled);
        }
        if let Some(hit) = self.call_fast(|reply| ActorJob::TryWarmMethod {
            method_desc: method_desc.clone(),
            no_tidy,
            materialize,
            reply,
        })? {
            return Ok(hit);
        }
        self.call_compute_cancellable(cancel, |cancel, reply| ActorJob::DecompileMethod {
            method_desc,
            no_tidy,
            materialize,
            cancel,
            reply,
        })
    }

    fn decompile_by_rel_path(
        &self,
        rel_path: String,
        materialize: bool,
        cancel: &AtomicBool,
    ) -> Result<Arc<MaterializedFile>, ProjectError> {
        if cancel.load(Ordering::Relaxed) {
            return Err(ProjectError::Cancelled);
        }
        if let Some(hit) = self.call_fast(|reply| ActorJob::TryWarmFile {
            target: WarmTarget::RelPath(rel_path.clone()),
            no_tidy: None,
            materialize,
            reply,
        })? {
            return Ok(hit);
        }
        self.call_compute_cancellable(cancel, |cancel, reply| ActorJob::DecompileByRelPath {
            rel_path,
            materialize,
            cancel,
            reply,
        })
    }

    fn resolve_cursor(
        &self,
        rel_path: String,
        utf16_offset: u32,
        materialize: bool,
        cancel: &AtomicBool,
    ) -> Result<ResolvedCursor, ProjectError> {
        if cancel.load(Ordering::Relaxed) {
            return Err(ProjectError::Cancelled);
        }
        if let Some(hit) = self.call_fast(|reply| ActorJob::TryWarmResolveCursor {
            rel_path: rel_path.clone(),
            utf16_offset,
            materialize,
            reply,
        })? {
            return Ok(hit);
        }
        self.call_compute_cancellable(cancel, |cancel, reply| ActorJob::ResolveCursor {
            rel_path,
            utf16_offset,
            materialize,
            cancel,
            reply,
        })
    }

    fn find_fallbacks(
        &self,
        scope: FallbackScope,
        reason: Option<String>,
        tier: Option<Tier>,
        limit: usize,
        cursor: Option<String>,
        cancel: &AtomicBool,
    ) -> Result<FallbackSearchResult, ProjectError> {
        match scope {
            FallbackScope::Cached => {
                self.call_fast_cancellable(cancel, |cancel, reply| ActorJob::FindFallbacksCached {
                    reason,
                    tier,
                    limit,
                    cursor,
                    cancel,
                    reply,
                })
            }
            other => self.call_compute_cancellable(cancel, |cancel, reply| {
                ActorJob::FindFallbacksCompute {
                    scope: other,
                    reason,
                    tier,
                    limit,
                    cursor,
                    cancel,
                    reply,
                }
            }),
        }
    }

    fn apply_rename(
        &self,
        kind: RenameKind,
        target: String,
        new_name: String,
    ) -> Result<EditResult, ProjectError> {
        self.call_compute(|reply| ActorJob::ApplyRename {
            kind,
            target,
            new_name,
            reply,
        })
    }

    fn apply_comment(
        &self,
        kind: CommentKind,
        target: String,
        text: String,
    ) -> Result<EditResult, ProjectError> {
        self.call_compute(|reply| ActorJob::ApplyComment {
            kind,
            target,
            text,
            reply,
        })
    }

    fn sync_sidecar_if_changed(&self) -> Result<Option<EditResult>, ProjectError> {
        self.call_compute(|reply| ActorJob::SyncSidecar { reply })
    }

    fn poll_edits_since(
        &self,
        last_seen_revision: Option<u64>,
        cancel: &AtomicBool,
    ) -> Result<(u64, Vec<EditResult>), ProjectError> {
        self.call_compute_cancellable(cancel, |cancel, reply| ActorJob::PollEditsSince {
            last_seen_revision,
            cancel,
            reply,
        })
    }

    fn get_filters(&self) -> Result<FilterState, ProjectError> {
        self.call_fast(|reply| ActorJob::GetFilters { reply })
    }

    fn set_filters(&self, config: FilterConfig) -> Result<FilterState, ProjectError> {
        self.call_compute(|reply| ActorJob::SetFilters { config, reply })
    }

    fn toggle_filter_preset(&self, preset_id: String) -> Result<(FilterState, bool), ProjectError> {
        self.call_compute(|reply| ActorJob::ToggleFilterPreset { preset_id, reply })
    }

    fn add_exclude_package(
        &self,
        package: String,
        exact_only: bool,
    ) -> Result<FilterState, ProjectError> {
        self.call_compute(|reply| ActorJob::AddExcludePackage {
            package,
            exact_only,
            reply,
        })
    }

    fn search_constants(
        &self,
        query: ConstantQuery,
        ignore_filters: bool,
        limit: usize,
        cursor: Option<String>,
        cancel: &AtomicBool,
    ) -> Result<ConstantSearchResult, ProjectError> {
        // Route cold `ConstantIndex::build` to the compute lane so the 2-thread fast lane is
        // never starved; once built, serve queries directly on the fast lane.
        let build_job = |cancel, reply| ActorJob::SearchConstants {
            query,
            ignore_filters,
            limit,
            cursor,
            cancel,
            reply,
        };
        if self.constant_index_ready.load(Ordering::Acquire) {
            self.call_fast_cancellable(cancel, build_job)
        } else {
            self.call_compute_cancellable(cancel, build_job)
        }
    }

    fn find_calls(
        &self,
        query: CallQuery,
        ignore_filters: bool,
        limit: usize,
        cursor: Option<String>,
        cancel: &AtomicBool,
    ) -> Result<FindCallsResult, ProjectError> {
        self.call_fast_cancellable(cancel, |cancel, reply| ActorJob::FindCalls {
            query,
            ignore_filters,
            limit,
            cursor,
            cancel,
            reply,
        })
    }

    fn find_call_path(
        &self,
        from: Vec<String>,
        to: Vec<String>,
        opts: CallPathOptions,
        ignore_filters: bool,
        cancel: &AtomicBool,
    ) -> Result<CallPathResult, ProjectError> {
        self.call_fast_cancellable(cancel, |cancel, reply| ActorJob::FindCallPath {
            from,
            to,
            opts,
            ignore_filters,
            cancel,
            reply,
        })
    }

    fn import_mappings(
        &self,
        text: String,
        opts: MappingImportOptions,
    ) -> Result<MappingImportOutcome, ProjectError> {
        self.call_compute(|reply| ActorJob::ImportMappings { text, opts, reply })
    }

    fn export_mappings(&self, format: MappingFormat) -> Result<String, ProjectError> {
        self.call_fast(|reply| ActorJob::ExportMappings { format, reply })
    }

    fn decompile_with_overrides(
        &self,
        class_id: ClassId,
        overrides: BufferDecompileOverrides,
        cancel: &AtomicBool,
    ) -> Result<ReconfiguredFile, ProjectError> {
        self.call_compute_cancellable(cancel, |cancel, reply| ActorJob::DecompileWithOverrides {
            class_id,
            overrides,
            cancel,
            reply,
        })
    }

    fn decompile_method_with_overrides(
        &self,
        method_desc: String,
        overrides: BufferDecompileOverrides,
        cancel: &AtomicBool,
    ) -> Result<MethodDecompileResult, ProjectError> {
        self.call_compute_cancellable(cancel, |cancel, reply| {
            ActorJob::DecompileMethodWithOverrides {
                method_desc,
                overrides,
                cancel,
                reply,
            }
        })
    }

    fn read_archive_entry(
        &self,
        entry: String,
        encoding: ArchiveEntryEncoding,
        max_bytes: usize,
    ) -> Result<ArchiveEntryContent, ProjectError> {
        self.call_fast(|reply| ActorJob::ReadArchiveEntry {
            entry,
            encoding,
            max_bytes,
            reply,
        })
    }

    fn resolve_resource(&self, res_id: u32) -> Result<Option<ResourceEntry>, ProjectError> {
        let build = |reply| ActorJob::ResolveResource { res_id, reply };
        if self.resources_ready.load(Ordering::Acquire) {
            self.call_fast(build)
        } else {
            self.call_compute(build)
        }
    }

    fn resolve_resources_batch(
        &self,
        mut res_ids: Vec<u32>,
    ) -> Result<Vec<ResourceEntry>, ProjectError> {
        res_ids.sort_unstable();
        res_ids.dedup();
        res_ids.truncate(MAX_RESOURCE_BATCH_IDS);
        let build = |reply| ActorJob::ResolveResourcesBatch { res_ids, reply };
        if self.resources_ready.load(Ordering::Acquire) {
            self.call_fast(build)
        } else {
            self.call_compute(build)
        }
    }

    fn search_resources(
        &self,
        type_filter: Option<String>,
        query: String,
        limit: usize,
        cursor: Option<String>,
    ) -> Result<PagedResult<ResourceEntry>, ProjectError> {
        let build = |reply| ActorJob::SearchResources {
            type_filter,
            query,
            limit,
            cursor,
            reply,
        };
        if self.resources_ready.load(Ordering::Acquire) {
            self.call_fast(build)
        } else {
            self.call_compute(build)
        }
    }

    fn eval_method(
        &self,
        params: EvalMethodParams,
        cancel: &AtomicBool,
    ) -> Result<EvalReport, ProjectError> {
        self.call_compute_cancellable(cancel, |cancel, reply| ActorJob::EvalMethod {
            params: Box::new(params),
            cancel,
            reply,
        })
    }

    fn eval_session_open(
        &self,
        params: EvalSessionOpenParams,
        cancel: &AtomicBool,
    ) -> Result<EvalSessionOpenResult, ProjectError> {
        self.call_compute_cancellable(cancel, |cancel, reply| ActorJob::EvalSessionOpen {
            params: Box::new(params),
            cancel,
            reply,
        })
    }

    fn eval_session_call(
        &self,
        session_id: String,
        params: EvalSessionCallParams,
        cancel: &AtomicBool,
    ) -> Result<EvalReport, ProjectError> {
        self.call_compute_cancellable(cancel, |cancel, reply| ActorJob::EvalSessionCall {
            session_id,
            params: Box::new(params),
            cancel,
            reply,
        })
    }
}

// ---------------------------------------------------------------------------
// Stack-scoped project supervisor actor (`std::thread::scope`, zero `unsafe`)
// ---------------------------------------------------------------------------

struct LoadedInput {
    canonical_input: PathBuf,
    display_name: String,
    input_kind: ProjectInputKind,
    input_sha256: String,
    stamps: Vec<InputFileStamp>,
    snapshots: Vec<(PathBuf, SnapshottedInput)>,
}

struct SupervisorInit {
    project_id: ProjectId,
    spec: ProjectSpec,
    loaded: LoadedInput,
    plugin_opts: PluginOptions,
    hook_factory: Arc<dyn HookFactory>,
    hook_session: Box<dyn HookSession>,
    framework: Arc<ClassSet>,
    cache: DiskCache,
    lease: ProjectLease,
    sidecar: SidecarStore,
    max_cached_units: usize,
    keep_stage_irs: usize,
    fast_lane_threads: usize,
    compute_lane_threads: usize,
    fast_queue: Arc<WorkQueue<ActorJob>>,
    compute_queue: Arc<WorkQueue<ActorJob>>,
    export_queue: Arc<WorkQueue<()>>,
    export_progress: Arc<ExportProgress>,
    shutdown: Arc<AtomicBool>,
    constant_index_ready: Arc<AtomicBool>,
    resources_ready: Arc<AtomicBool>,
    ready_tx: mpsc::SyncSender<Result<ProjectSummary, ProjectError>>,
}

/// Immutable per-project canonical path table computed once from `base_plan` (pre-user-rename
/// aliases) so materialized `file://` paths stay stable across user renames.
///
/// Also pre-computes deterministic disambiguated split paths (`<stem>$unit<N>.kt`) for every
/// member unit of multi-unit Kotlin [`FileKey::Group`] entries in case runtime import/qualified
/// conflicts prevent merging the group.
struct FilePathTable {
    files: Vec<PlannedFileEntry>,
    by_key: HashMap<FileKey, usize>,
    by_unit: HashMap<UnitId, usize>,
    by_rel_exact: HashMap<String, usize>,
    by_rel_lower: HashMap<String, usize>,
    split_by_unit: HashMap<UnitId, PlannedFileEntry>,
    split_by_rel_exact: HashMap<String, UnitId>,
    split_by_rel_lower: HashMap<String, UnitId>,
}

impl FilePathTable {
    fn build(
        program: &Program<'_>,
        base_plan: &Plan,
        base_opts: &DecompileOptions,
        src_root: &Path,
    ) -> Self {
        let planned = plan_file_paths(program, base_plan, base_opts, true);
        let mut disambig = PathDisambiguator::new();
        let mut files = Vec::with_capacity(planned.len());
        let mut by_key = HashMap::with_capacity(planned.len());
        let mut by_unit = HashMap::new();
        let mut by_rel_exact = HashMap::with_capacity(planned.len());
        let mut by_rel_lower = HashMap::with_capacity(planned.len());

        for pf in planned {
            let rel_path = disambig.register(&pf.path);
            let abs_path = src_root.join(&rel_path);
            let uri = path_to_uri(&abs_path);
            let idx = files.len();
            by_key.insert(pf.key, idx);
            for &uid in &pf.units {
                by_unit.insert(uid, idx);
            }
            by_rel_exact.insert(rel_path.clone(), idx);
            by_rel_lower.insert(rel_path.to_lowercase(), idx);
            files.push(PlannedFileEntry {
                key: pf.key,
                rel_path,
                abs_path,
                uri,
                units: pf.units,
                is_kotlin: pf.is_kotlin,
            });
        }

        // Pre-assign deterministic disambiguated fallback paths for multi-unit Kotlin groups
        // using a clone of `disambig` so primary planned paths stay untouched.
        let mut split_disambig = disambig;
        let mut split_by_unit = HashMap::new();
        let mut split_by_rel_exact = HashMap::new();
        let mut split_by_rel_lower = HashMap::new();
        for entry in &files {
            if entry.is_kotlin && entry.units.len() > 1 {
                let stem = entry
                    .rel_path
                    .strip_suffix(".kt")
                    .unwrap_or(&entry.rel_path);
                for &uid in &entry.units {
                    let raw_split = format!("{stem}$unit{}.kt", uid.0);
                    let split_rel = split_disambig.register(&raw_split);
                    let split_abs = src_root.join(&split_rel);
                    let split_uri = path_to_uri(&split_abs);
                    split_by_rel_exact.insert(split_rel.clone(), uid);
                    split_by_rel_lower.insert(split_rel.to_lowercase(), uid);
                    split_by_unit.insert(
                        uid,
                        PlannedFileEntry {
                            key: FileKey::Unit(uid),
                            rel_path: split_rel,
                            abs_path: split_abs,
                            uri: split_uri,
                            units: vec![uid],
                            is_kotlin: true,
                        },
                    );
                }
            }
        }

        Self {
            files,
            by_key,
            by_unit,
            by_rel_exact,
            by_rel_lower,
            split_by_unit,
            split_by_rel_exact,
            split_by_rel_lower,
        }
    }

    fn get_by_key(&self, key: FileKey) -> Option<&PlannedFileEntry> {
        if let Some(&idx) = self.by_key.get(&key) {
            return self.files.get(idx);
        }
        if let FileKey::Unit(uid) = key {
            return self.split_by_unit.get(&uid);
        }
        None
    }

    fn get_by_unit(&self, unit: UnitId) -> Option<&PlannedFileEntry> {
        let &idx = self.by_unit.get(&unit)?;
        self.files.get(idx)
    }

    fn get_split_entry(&self, unit: UnitId) -> Option<&PlannedFileEntry> {
        self.split_by_unit.get(&unit)
    }

    fn get_by_rel_path(&self, rel: &str) -> Option<&PlannedFileEntry> {
        let norm = rel.trim_start_matches('/');
        if let Some(&idx) = self.by_rel_exact.get(norm) {
            return self.files.get(idx);
        }
        if let Some(&uid) = self.split_by_rel_exact.get(norm) {
            return self.split_by_unit.get(&uid);
        }
        let lower = norm.to_lowercase();
        if let Some(&idx) = self.by_rel_lower.get(&lower) {
            return self.files.get(idx);
        }
        let &uid = self.split_by_rel_lower.get(&lower)?;
        self.split_by_unit.get(&uid)
    }
}

/// Exact symbol IDs whose alias in `effective_plan` differs from `base_plan`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct ChangedAliasSymbols {
    classes: BTreeSet<TypeId>,
    fields: BTreeSet<FieldId>,
    methods: BTreeSet<MethodId>,
}

impl ChangedAliasSymbols {
    fn is_empty(&self) -> bool {
        self.classes.is_empty() && self.fields.is_empty() && self.methods.is_empty()
    }
}

/// Per-unit post-resolution alias diff table used to compute deterministic
/// `effective_edits_hash(unit_id)` in `O(|changed_aliases|)` time.
#[derive(Default)]
struct EffectiveAliasHashes {
    /// Changed symbol alias entries affecting each unit, sorted canonically.
    per_unit_aliases: HashMap<UnitId, Vec<(u8, u32, Box<str>)>>,
    /// Per-package hash covering all renamed classes in that package.
    package_hashes: HashMap<Box<str>, [u8; 32]>,
}

struct ProjectPlans {
    base_plan: Arc<Plan>,
    /// Lightweight shell copy of `base_plan` with empty `AliasTable` and `NameEnv` so
    /// constructing new effective plans never clones and discards `base_plan`'s large tables.
    plan_shell: Plan,
    effective_plan: Arc<Plan>,
    file_paths: Arc<FilePathTable>,
    decrypted_strings: Arc<Vec<DecryptedStringMatch>>,
    alias_hashes: Arc<EffectiveAliasHashes>,
    diff_from_base: Arc<ChangedAliasSymbols>,
    plan_revision: u64,
    alias_plan_revision: u64,
}

enum PlanState {
    Unplanned,
    Planning,
    Ready(Arc<ProjectPlans>),
    Failed(String),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum PlanFlight {
    Idle,
    Running,
    Done,
}

/// RAII guard ensuring Level-2 planning transitions to [`PlanState::Failed`] and wakes all
/// waiters if the leader thread unwinds before completion.
struct PlanFlightGuard<'g> {
    plan_state: &'g RwLock<PlanState>,
    plan_flight: &'g (Mutex<PlanFlight>, Condvar),
    finished: bool,
}

impl Drop for PlanFlightGuard<'_> {
    fn drop(&mut self) {
        if !self.finished {
            if let Ok(mut state) = self.plan_state.write() {
                *state = PlanState::Failed("level-2 planning aborted".to_owned());
            }
            let (lock, cv) = self.plan_flight;
            if let Ok(mut flight) = lock.lock() {
                *flight = PlanFlight::Done;
            }
            cv.notify_all();
        }
    }
}

/// Cheap `stat()` metadata of the active sidecar file used for lock-free fast-lane checks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct SidecarStatStamp {
    modified: Option<SystemTime>,
    len: u64,
}

impl SidecarStatStamp {
    fn of(path: &Path) -> Option<Self> {
        let meta = fs::metadata(path).ok()?;
        Some(Self {
            modified: meta.modified().ok(),
            len: meta.len(),
        })
    }
}

struct ActiveEdits {
    edits: ProjectEdits,
    alias_plan_revision: u64,
    user_renames: Arc<UserRenames>,
    user_comments: Arc<UserComments>,
    compiled_filter: Arc<CompiledFilter>,
    allowed_classes: Arc<AllowedClassBitSet>,
    project_file: PathBuf,
    sidecar_stamp: Option<SidecarStatStamp>,
}

struct CachedFileEntry {
    file: Arc<MaterializedFile>,
    effective_hash: String,
    last_used: u64,
}

struct CachedUnitPartsEntry {
    unit: Arc<CachedUnit>,
    effective_hash: String,
    last_used: u64,
}

enum FlightState {
    InProgress,
    Cancelled,
    Done(Result<Arc<CachedUnit>, String>),
}

type FlightSlot = Arc<(Mutex<FlightState>, Condvar)>;

/// RAII guard ensuring waiters on a single-flight slot are always woken if the leader exits
/// early or panics.
struct FlightGuard<'g> {
    unit_cache: &'g Mutex<UnitCache>,
    flight_key: (UnitId, String),
    slot: FlightSlot,
    finished: bool,
}

impl Drop for FlightGuard<'_> {
    fn drop(&mut self) {
        if !self.finished {
            if let Ok(mut cache) = self.unit_cache.lock() {
                cache.in_flight.remove(&self.flight_key);
            }
            let (lock, cv) = &*self.slot;
            if let Ok(mut st) = lock.lock() {
                *st = FlightState::Done(Err("decompilation aborted".to_owned()));
            }
            cv.notify_all();
        }
    }
}

struct UnitCache {
    files: HashMap<FileKey, CachedFileEntry>,
    units: HashMap<UnitId, CachedUnitPartsEntry>,
    in_flight: HashMap<(UnitId, String), FlightSlot>,
    materialized_hashes: HashMap<FileKey, String>,
    max_units: usize,
    tick: u64,
}

impl UnitCache {
    fn new(max_units: usize) -> Self {
        Self {
            files: HashMap::new(),
            units: HashMap::new(),
            in_flight: HashMap::new(),
            materialized_hashes: HashMap::new(),
            max_units: max_units.max(1),
            tick: 0,
        }
    }

    fn get_file(&mut self, key: FileKey, expected_hash: &str) -> Option<Arc<MaterializedFile>> {
        self.tick = self.tick.saturating_add(1);
        let tick = self.tick;
        let entry = self.files.get_mut(&key)?;
        if entry.effective_hash == expected_hash {
            entry.last_used = tick;
            Some(Arc::clone(&entry.file))
        } else {
            None
        }
    }

    fn is_materialized_current(&self, key: FileKey, expected_hash: &str) -> bool {
        self.materialized_hashes
            .get(&key)
            .is_some_and(|h| h == expected_hash)
    }

    fn record_materialized(&mut self, key: FileKey, file_hash: String) {
        self.materialized_hashes.insert(key, file_hash);
    }

    fn peek_file_any(&self, key: FileKey) -> Option<Arc<MaterializedFile>> {
        self.files.get(&key).map(|e| Arc::clone(&e.file))
    }

    fn insert_file(&mut self, key: FileKey, effective_hash: String, file: Arc<MaterializedFile>) {
        self.tick = self.tick.saturating_add(1);
        let tick = self.tick;
        self.files.insert(
            key,
            CachedFileEntry {
                file,
                effective_hash,
                last_used: tick,
            },
        );
        self.evict_files_if_needed();
    }

    fn get_unit(&mut self, unit: UnitId, expected_hash: &str) -> Option<Arc<CachedUnit>> {
        self.tick = self.tick.saturating_add(1);
        let tick = self.tick;
        let entry = self.units.get_mut(&unit)?;
        if entry.effective_hash == expected_hash {
            entry.last_used = tick;
            Some(Arc::clone(&entry.unit))
        } else {
            None
        }
    }

    fn insert_unit(&mut self, unit: UnitId, effective_hash: String, cached: Arc<CachedUnit>) {
        self.tick = self.tick.saturating_add(1);
        let tick = self.tick;
        self.units.insert(
            unit,
            CachedUnitPartsEntry {
                unit: cached,
                effective_hash,
                last_used: tick,
            },
        );
        self.evict_units_if_needed();
    }

    fn evict_affected(&mut self, file_keys: &[FileKey], unit_ids: &[UnitId]) {
        for fk in file_keys {
            self.files.remove(fk);
            self.materialized_hashes.remove(fk);
        }
        for uid in unit_ids {
            self.units.remove(uid);
            self.files.remove(&FileKey::Unit(*uid));
            self.materialized_hashes.remove(&FileKey::Unit(*uid));
        }
    }

    fn evict_files_if_needed(&mut self) {
        while self.files.len() > self.max_units {
            let victim = self
                .files
                .iter()
                .min_by_key(|(k, v)| (v.last_used, *k))
                .map(|(k, _)| *k);
            let Some(key) = victim else { break };
            self.files.remove(&key);
        }
    }

    fn evict_units_if_needed(&mut self) {
        let cap = self.max_units.saturating_mul(2).max(64);
        while self.units.len() > cap {
            let victim = self
                .units
                .iter()
                .min_by_key(|(k, v)| (v.last_used, *k))
                .map(|(k, _)| *k);
            let Some(uid) = victim else { break };
            self.units.remove(&uid);
        }
    }
}

struct SmaliCache {
    entries: HashMap<ClassId, (Arc<CachedSmali>, u64)>,
    max_entries: usize,
    tick: u64,
}

impl SmaliCache {
    fn new(max_entries: usize) -> Self {
        Self {
            entries: HashMap::new(),
            max_entries: max_entries.max(32),
            tick: 0,
        }
    }

    fn get(&mut self, cid: ClassId) -> Option<Arc<CachedSmali>> {
        self.tick = self.tick.saturating_add(1);
        let tick = self.tick;
        let entry = self.entries.get_mut(&cid)?;
        entry.1 = tick;
        Some(Arc::clone(&entry.0))
    }

    fn insert(&mut self, cid: ClassId, smali: Arc<CachedSmali>) {
        self.tick = self.tick.saturating_add(1);
        let tick = self.tick;
        self.entries.insert(cid, (smali, tick));
        while self.entries.len() > self.max_entries {
            let victim = self
                .entries
                .iter()
                .min_by_key(|(k, (_, t))| (*t, *k))
                .map(|(k, _)| *k);
            let Some(k) = victim else { break };
            self.entries.remove(&k);
        }
    }
}

/// Shared immutable & synchronized state borrowed by fast-lane and compute-lane threads
/// inside `std::thread::scope`.
struct ProjectContext<'a> {
    project_id: ProjectId,
    spec: ProjectSpec,
    canonical_input: PathBuf,
    display_name: String,
    input_kind: ProjectInputKind,
    input_sha256: String,
    src_root: PathBuf,
    base_opts: DecompileOptions,
    program: &'a Program<'a>,
    level1: &'a Level1Index,
    apk_ctx: Arc<ServerApkContext>,
    resource_annotations: OnceLock<Option<Arc<ResourceAnnotations>>>,
    constant_index: OnceLock<ConstantIndex>,
    constant_index_ready: &'a AtomicBool,
    alt_plans: Mutex<HashMap<(OutputTarget, bool, bool), Arc<Plan>>>,
    recent_edits: Mutex<VecDeque<EditResult>>,
    hook_factory: Arc<dyn HookFactory>,
    hook_session: &'a dyn HookSession,
    cache: &'a DiskCache,
    lease: &'a ProjectLease,
    edit_commit_lock: Mutex<()>,
    sidecar: Mutex<SidecarStore>,
    active_edits: RwLock<ActiveEdits>,
    plan_state: RwLock<PlanState>,
    plan_flight: (Mutex<PlanFlight>, Condvar),
    unit_cache: Mutex<UnitCache>,
    smali_cache: Mutex<SmaliCache>,
    compute_queue: Arc<WorkQueue<ActorJob>>,
    export_progress: &'a ExportProgress,
    sync_queued: AtomicBool,
    shutdown: &'a AtomicBool,
    max_cached_units: usize,
    total_methods: usize,
    kotlin_class_count: usize,
}

fn run_project_supervisor(init: SupervisorInit) {
    // 1. Build immutable Artifact storage on the supervisor stack (never live-path mmap).
    let mut artifacts_vec: Vec<Artifact> = Vec::with_capacity(init.loaded.snapshots.len());
    for (path, snap) in init.loaded.snapshots {
        match Artifact::from_bytes(&path, snap.bytes) {
            Ok(art) => artifacts_vec.push(art),
            Err(err) => {
                let _ = init
                    .ready_tx
                    .send(Err(ProjectError::Container(err.to_string())));
                return;
            }
        }
    }
    let artifacts: Arc<[Artifact]> = artifacts_vec.into();

    // 2. Collect DexEntries borrowing `&artifacts`, ZIP archive inventory, and binary
    // `AndroidManifest.xml` (from APK/ZIP or unpacked APK directory).
    let mut entries: Vec<DexEntry<'_>> = Vec::new();
    let mut archive_entries: Vec<ArchiveEntry> = Vec::new();
    let mut manifest: Option<AndroidManifest> = None;
    for art in &*artifacts {
        if art.kind() == ArtifactKind::Zip {
            if manifest.is_none() {
                if let Some(Ok(parsed)) = parse_manifest_from_artifact(art) {
                    manifest = Some(parsed);
                }
            }
            if let Some(zip) = art.zip() {
                for entry in zip.entries().flatten() {
                    archive_entries.push(ArchiveEntry {
                        name: entry.name().into_owned().into_boxed_str(),
                        compressed_size: entry.compressed_size(),
                        uncompressed_size: entry.uncompressed_size(),
                        is_dir: entry.is_dir(),
                    });
                }
            }
        }
        match art.dex_entries() {
            Ok(list) => entries.extend(list),
            Err(err) => {
                let _ = init
                    .ready_tx
                    .send(Err(ProjectError::Container(err.to_string())));
                return;
            }
        }
    }
    if manifest.is_none() && init.loaded.canonical_input.is_dir() {
        let dir_manifest = init.loaded.canonical_input.join("AndroidManifest.xml");
        if let Ok(raw) = read_bounded_regular_file(&dir_manifest, crate::axml::MAX_INPUT_BYTES) {
            if let Ok(parsed) = parse_axml(&raw) {
                manifest = Some(parsed);
            }
        }
    }

    // 3. Build `Program<'_>` borrowing `&entries` and `&*init.framework`.
    let mut program = Program::new();
    if let Err(err) = program.set_framework(&init.framework) {
        let _ = init
            .ready_tx
            .send(Err(ProjectError::Model(err.to_string())));
        return;
    }
    for (i, entry) in entries.iter().enumerate() {
        let dex = match entry.open() {
            Ok(d) => d,
            Err(err) => {
                let _ = init
                    .ready_tx
                    .send(Err(ProjectError::Model(format!("{}: {err}", entry.name()))));
                return;
            }
        };
        let label = if entries.len() == 1 {
            entry.to_string()
        } else {
            format!("{i}:{entry}")
        };
        if let Err(err) = program.add_dex_with(&label, dex, Role::Primary, entry.is_art_loadable())
        {
            let _ = init
                .ready_tx
                .send(Err(ProjectError::Model(err.to_string())));
            return;
        }
    }
    if let Err(err) = program.finish() {
        let _ = init
            .ready_tx
            .send(Err(ProjectError::Model(err.to_string())));
        return;
    }
    program.build_xrefs();

    // 4. Build fast Level-1 index in parallel.
    let level1 = Level1Index::build(&program, &entries, archive_entries);

    let src_root = match init.cache.project_src_dir(init.project_id.as_str()) {
        Ok(dir) => dir,
        Err(err) => {
            let _ = init.ready_tx.send(Err(ProjectError::Cache(err)));
            return;
        }
    };

    let base_opts = DecompileOptions {
        plugins: init.plugin_opts,
        rename_short: init.spec.rename_short,
        keep_stage_irs: init.keep_stage_irs,
        tidy: !init.spec.no_tidy,
        target: init.spec.target,
        kotlin_libraries: init.spec.kotlin_libraries.clone(),
        compose_plain: init.spec.compose_plain,
        verify: init.spec.verify,
        nav: true,
        local_nav: true,
        input_sha256: Some(init.loaded.input_sha256.clone()),
        ..DecompileOptions::default()
    };

    let initial_edits = init.sidecar.edits().clone();
    let initial_project_file = init.sidecar.active_path().to_path_buf();
    let initial_sidecar_stamp = SidecarStatStamp::of(&initial_project_file);
    let user_renames = Arc::new(build_user_renames(&program, &initial_edits));
    let user_comments = Arc::new(build_user_comments(&program, &initial_edits));
    let app_pkg = manifest
        .as_ref()
        .map(|m| m.package.as_ref())
        .filter(|p| !p.is_empty());
    let compiled_filter =
        Arc::new(CompiledFilter::compile(&initial_edits.filters, app_pkg).unwrap_or_default());
    let allowed_classes = Arc::new(level1.build_allowed_bitset(&compiled_filter));
    let active_edits = ActiveEdits {
        edits: initial_edits,
        alias_plan_revision: 0,
        user_renames,
        user_comments,
        compiled_filter,
        allowed_classes,
        project_file: initial_project_file,
        sidecar_stamp: initial_sidecar_stamp,
    };

    let total_methods: usize = program.classes().map(|c| c.methods.len()).sum();
    let kotlin_class_count = level1
        .list_packages(None, None, usize::MAX, None)
        .items
        .iter()
        .map(|p| p.kotlin_count as usize)
        .sum();

    let fast_q = init.fast_queue;
    let compute_q = init.compute_queue;
    let export_q = init.export_queue;

    let apk_ctx = Arc::new(ServerApkContext {
        artifacts: Arc::clone(&artifacts),
        canonical_input: init.loaded.canonical_input.clone(),
        manifest,
        signing_certs: OnceLock::new(),
        resources: OnceLock::new(),
        resources_ready: Arc::clone(&init.resources_ready),
    });

    let ctx = ProjectContext {
        project_id: init.project_id,
        spec: init.spec,
        canonical_input: init.loaded.canonical_input,
        display_name: init.loaded.display_name,
        input_kind: init.loaded.input_kind,
        input_sha256: init.loaded.input_sha256,
        src_root,
        base_opts,
        program: &program,
        level1: &level1,
        apk_ctx,
        resource_annotations: OnceLock::new(),
        constant_index: OnceLock::new(),
        constant_index_ready: &init.constant_index_ready,
        alt_plans: Mutex::new(HashMap::new()),
        recent_edits: Mutex::new(VecDeque::new()),
        hook_factory: init.hook_factory,
        hook_session: &*init.hook_session,
        cache: &init.cache,
        lease: &init.lease,
        edit_commit_lock: Mutex::new(()),
        sidecar: Mutex::new(init.sidecar),
        active_edits: RwLock::new(active_edits),
        plan_state: RwLock::new(PlanState::Unplanned),
        plan_flight: (Mutex::new(PlanFlight::Idle), Condvar::new()),
        unit_cache: Mutex::new(UnitCache::new(init.max_cached_units)),
        smali_cache: Mutex::new(SmaliCache::new(init.max_cached_units)),
        compute_queue: Arc::clone(&compute_q),
        export_progress: &init.export_progress,
        sync_queued: AtomicBool::new(false),
        shutdown: &init.shutdown,
        max_cached_units: init.max_cached_units,
        total_methods,
        kotlin_class_count,
    };

    let ctx_ref = &ctx;

    thread::scope(|s| {
        let mut fast_spawned = 0usize;
        let mut compute_spawned = 0usize;
        let mut last_err: Option<io::Error> = None;

        for idx in 0..init.fast_lane_threads {
            let q = Arc::clone(&fast_q);
            match thread::Builder::new()
                .name(format!("dexrs-fast-{}-{idx}", ctx_ref.project_id))
                .spawn_scoped(s, move || {
                    while let Some(job) = q.pop() {
                        ctx_ref.handle_job(job);
                    }
                }) {
                Ok(_) => fast_spawned += 1,
                Err(err) => last_err = Some(err),
            }
        }
        for idx in 0..init.compute_lane_threads {
            let q = Arc::clone(&compute_q);
            match thread::Builder::new()
                .name(format!("dexrs-comp-{}-{idx}", ctx_ref.project_id))
                .spawn_scoped(s, move || {
                    while let Some(job) = q.pop() {
                        ctx_ref.handle_job(job);
                    }
                }) {
                Ok(_) => compute_spawned += 1,
                Err(err) => last_err = Some(err),
            }
        }
        let exp_q = Arc::clone(&export_q);
        let export_spawned = match thread::Builder::new()
            .name(format!("dexrs-exp-{}", ctx_ref.project_id))
            .spawn_scoped(s, move || {
                while exp_q.pop().is_some() {
                    ctx_ref.run_background_export_all();
                }
            }) {
            Ok(_) => true,
            Err(err) => {
                last_err = Some(err);
                false
            }
        };

        if fast_spawned == 0 || compute_spawned == 0 || !export_spawned {
            fast_q.close();
            compute_q.close();
            export_q.close();
            let source = last_err.unwrap_or_else(|| {
                io::Error::other("failed to spawn project actor worker threads")
            });
            let _ = init.ready_tx.send(Err(ProjectError::Io {
                path: PathBuf::from("<worker-thread>"),
                source,
            }));
            return;
        }

        // Signal Level-1 readiness only once both fast and compute workers are alive.
        let initial_summary = ctx_ref.build_summary();
        if init.ready_tx.send(Ok(initial_summary)).is_err() {
            fast_q.close();
            compute_q.close();
            export_q.close();
        }
    });
}

impl ProjectContext<'_> {
    fn handle_job(&self, job: ActorJob) {
        match job {
            ActorJob::Summary { reply } => {
                let _ = reply.send(Ok(self.build_summary()));
            }
            ActorJob::Status { reply } => {
                let _ = reply.send(Ok(self.build_status()));
            }
            ActorJob::ApkInfo {
                include_archive_entries,
                limit,
                cursor,
                reply,
            } => {
                let _ = reply.send(Ok(self.handle_apk_info(
                    include_archive_entries,
                    limit,
                    cursor.as_deref(),
                )));
            }
            ActorJob::ListPackages {
                prefix,
                depth,
                ignore_filters,
                limit,
                cursor,
                reply,
            } => {
                self.trigger_sidecar_sync_if_stat_changed();
                let filter = (!ignore_filters).then(|| self.current_compiled_filter());
                let _ = reply.send(Ok(self.level1.list_packages_filtered(
                    prefix.as_deref(),
                    depth,
                    filter.as_deref(),
                    limit,
                    cursor.as_deref(),
                )));
            }
            ActorJob::ListPackagesTree {
                prefix,
                depth,
                include_excluded,
                limit,
                cursor,
                reply,
            } => {
                self.trigger_sidecar_sync_if_stat_changed();
                let (filter, allowed) = self.current_filter_and_bitset();
                let page = self.level1.list_packages_tree(
                    prefix.as_deref(),
                    depth,
                    Some(&filter),
                    include_excluded,
                    limit,
                    cursor.as_deref(),
                );
                let _ = reply.send(Ok(PackageTreeResult {
                    page,
                    stats: allowed.stats(),
                    mode: filter.mode(),
                }));
            }
            ActorJob::ListClasses {
                filter,
                ignore_filters,
                limit,
                cursor,
                reply,
            } => {
                self.trigger_sidecar_sync_if_stat_changed();
                let plans = self.current_plans();
                let aliases = plans.as_ref().map(|p| p.effective_plan.aliases());
                let allowed = (!ignore_filters).then(|| self.current_allowed_bitset());
                let _ = reply.send(Ok(self.level1.list_classes_filtered(
                    self.program,
                    &filter,
                    aliases,
                    allowed.as_deref(),
                    limit,
                    cursor.as_deref(),
                )));
            }
            ActorJob::ClassOutline { class_ref, reply } => {
                self.trigger_sidecar_sync_if_stat_changed();
                let _ = reply.send(self.handle_class_outline(&class_ref));
            }
            ActorJob::SearchSymbols {
                query,
                kind,
                ignore_filters,
                limit,
                cursor,
                reply,
            } => {
                self.trigger_sidecar_sync_if_stat_changed();
                let plans = self.current_plans();
                let (fallback_renames, allowed) = {
                    let active = self
                        .active_edits
                        .read()
                        .unwrap_or_else(std::sync::PoisonError::into_inner);
                    let need_fallback = plans
                        .as_ref()
                        .is_none_or(|p| p.alias_plan_revision != active.alias_plan_revision);
                    let ur = if need_fallback && active.user_renames.has_plan_renames() {
                        Some(Arc::clone(&active.user_renames))
                    } else {
                        None
                    };
                    let allow = (!ignore_filters).then(|| Arc::clone(&active.allowed_classes));
                    (ur, allow)
                };
                let aliases = plans.as_ref().map(|p| p.effective_plan.aliases());
                let _ = reply.send(Ok(self.level1.search_symbols_with_renames_filtered(
                    &query,
                    kind,
                    aliases,
                    fallback_renames.as_deref(),
                    allowed.as_deref(),
                    limit,
                    cursor.as_deref(),
                )));
            }
            ActorJob::SearchStringsDex {
                query,
                match_mode,
                case_sensitive,
                ignore_filters,
                limit,
                cursor,
                reply,
            } => {
                self.trigger_sidecar_sync_if_stat_changed();
                let allowed = (!ignore_filters).then(|| self.current_allowed_bitset());
                let dex_strings = self.level1.search_strings_filtered(
                    self.program,
                    &query,
                    match_mode,
                    case_sensitive,
                    allowed.as_deref(),
                    limit,
                    cursor.as_deref(),
                );
                let _ = reply.send(Ok(CombinedStringSearchResult {
                    dex_strings,
                    decrypted_strings: Vec::new(),
                }));
            }
            ActorJob::SearchStringsWithDecrypted {
                query,
                match_mode,
                case_sensitive,
                ignore_filters,
                limit,
                cursor,
                cancel,
                reply,
            } => {
                let res = self.handle_search_strings_with_decrypted(
                    &query,
                    match_mode,
                    case_sensitive,
                    ignore_filters,
                    limit,
                    cursor.as_deref(),
                    &cancel,
                );
                let _ = reply.send(res);
            }
            ActorJob::GetXrefs {
                target,
                direction,
                include_overrides,
                limit,
                cursor,
                reply,
            } => {
                let _ = reply.send(self.handle_get_xrefs(
                    &target,
                    direction,
                    include_overrides,
                    limit,
                    cursor.as_deref(),
                ));
            }
            ActorJob::GetXrefsById {
                target,
                include_overrides,
                limit,
                cursor,
                reply,
            } => {
                let _ = reply.send(Ok(self.level1.xrefs_to(
                    self.program,
                    target,
                    include_overrides,
                    limit,
                    cursor.as_deref(),
                )));
            }
            ActorJob::GetCallGraph {
                method_desc,
                direction,
                depth,
                max_nodes,
                cancel,
                reply,
            } => {
                let _ = reply.send(self.handle_call_graph(
                    &method_desc,
                    direction,
                    depth,
                    max_nodes,
                    &cancel,
                ));
            }
            ActorJob::GetTypeHierarchy {
                class_ref,
                direction,
                depth,
                reply,
            } => {
                let _ = reply.send(self.handle_type_hierarchy(&class_ref, direction, depth));
            }
            ActorJob::DisassembleClass { class_ref, reply } => {
                let _ = reply.send(self.handle_disassemble_class(&class_ref));
            }
            ActorJob::DisassembleMethod {
                method_desc,
                format,
                reply,
            } => {
                let _ = reply.send(self.handle_disassemble_method(&method_desc, format));
            }
            ActorJob::GetEdits { reply } => {
                self.trigger_sidecar_sync_if_stat_changed();
                let edits = self
                    .active_edits
                    .read()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .edits
                    .clone();
                let _ = reply.send(Ok(edits));
            }
            ActorJob::ResolveClass { class_ref, reply } => {
                let res = self
                    .level1
                    .resolve_class(self.program, &class_ref)
                    .ok_or_else(|| {
                        ProjectError::SymbolNotFound(format!("class `{class_ref}` not found"))
                    });
                let _ = reply.send(res);
            }
            ActorJob::ResolveMethod { method_desc, reply } => {
                let res = self
                    .program
                    .symbols()
                    .lookup_method_desc(&method_desc)
                    .ok_or_else(|| {
                        ProjectError::SymbolNotFound(format!("method `{method_desc}` not found"))
                    });
                let _ = reply.send(res);
            }
            ActorJob::ResolveField { field_desc, reply } => {
                let res = resolve_field_descriptor(self.program, &field_desc).ok_or_else(|| {
                    ProjectError::SymbolNotFound(format!("field `{field_desc}` not found"))
                });
                let _ = reply.send(res);
            }
            ActorJob::DescribeSymbol { target, reply } => {
                self.trigger_sidecar_sync_if_stat_changed();
                let _ = reply.send(self.handle_describe_symbol(target));
            }
            ActorJob::GetOverrides { method_id, reply } => {
                let _ = reply.send(Ok(self.level1.override_closure(self.program, method_id)));
            }
            ActorJob::GetImplementations { ty, reply } => {
                let _ = reply.send(Ok(self.level1.implementations(self.program, ty)));
            }
            ActorJob::CachedFileIfWarm { file_key, reply } => {
                let cached = self
                    .unit_cache
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .peek_file_any(file_key);
                let _ = reply.send(Ok(cached));
            }
            ActorJob::FindFallbacksCached {
                reason,
                tier,
                limit,
                cursor,
                cancel,
                reply,
            } => {
                let _ = reply.send(self.handle_find_fallbacks(
                    &FallbackScope::Cached,
                    reason.as_deref(),
                    tier,
                    limit,
                    cursor.as_deref(),
                    &cancel,
                ));
            }
            ActorJob::TryWarmFile {
                target,
                no_tidy,
                materialize,
                reply,
            } => {
                let _ = reply.send(Ok(self.try_warm_file(&target, no_tidy, materialize)));
            }
            ActorJob::TryWarmMethod {
                method_desc,
                no_tidy,
                materialize,
                reply,
            } => {
                let _ = reply.send(Ok(self.try_warm_method(&method_desc, no_tidy, materialize)));
            }
            ActorJob::TryWarmResolveCursor {
                rel_path,
                utf16_offset,
                materialize,
                reply,
            } => {
                let _ = reply.send(Ok(self.try_warm_resolve_cursor(
                    &rel_path,
                    utf16_offset,
                    materialize,
                )));
            }
            ActorJob::SchedulePlan => {
                let _ = self.ensure_planned_inner(self.shutdown);
            }
            ActorJob::SyncSidecarBackground => {
                self.sync_queued.store(false, Ordering::Release);
                let _ = self.sync_sidecar_if_changed_inner();
            }
            ActorJob::EnsurePlanned { cancel, reply } => {
                let _ = reply.send(self.ensure_planned_inner(&cancel).map(|_| ()));
            }
            ActorJob::PlannedFileForClass {
                class_id,
                cancel,
                reply,
            } => {
                let res = self.ensure_planned_inner(&cancel).and_then(|plans| {
                    let uid = plans.effective_plan.unit_of(class_id).ok_or_else(|| {
                        ProjectError::SymbolNotFound(format!(
                            "class {class_id:?} has no compilation unit"
                        ))
                    })?;
                    plans.file_paths.get_by_unit(uid).cloned().ok_or_else(|| {
                        ProjectError::SymbolNotFound(format!("unit {uid:?} has no planned file"))
                    })
                });
                let _ = reply.send(res);
            }
            ActorJob::ListPlannedFiles { cancel, reply } => {
                let res = self
                    .ensure_planned_inner(&cancel)
                    .map(|plans| plans.file_paths.files.clone());
                let _ = reply.send(res);
            }
            ActorJob::DecompileFile {
                file_key,
                materialize,
                cancel,
                reply,
            } => {
                let _ =
                    reply.send(self.handle_decompile_file(file_key, None, materialize, &cancel));
            }
            ActorJob::DecompileClass {
                class_ref,
                no_tidy,
                materialize,
                cancel,
                reply,
            } => {
                let _ = reply.send(self.handle_decompile_class(
                    &class_ref,
                    no_tidy,
                    materialize,
                    &cancel,
                ));
            }
            ActorJob::DecompileUnitByClass {
                class_id,
                materialize,
                cancel,
                reply,
            } => {
                let _ = reply.send(self.handle_decompile_unit_by_class(
                    class_id,
                    None,
                    materialize,
                    &cancel,
                ));
            }
            ActorJob::DecompileMethod {
                method_desc,
                no_tidy,
                materialize,
                cancel,
                reply,
            } => {
                let _ = reply.send(self.handle_decompile_method(
                    &method_desc,
                    no_tidy,
                    materialize,
                    &cancel,
                ));
            }
            ActorJob::DecompileByRelPath {
                rel_path,
                materialize,
                cancel,
                reply,
            } => {
                let _ =
                    reply.send(self.handle_decompile_by_rel_path(&rel_path, materialize, &cancel));
            }
            ActorJob::ResolveCursor {
                rel_path,
                utf16_offset,
                materialize,
                cancel,
                reply,
            } => {
                let _ = reply.send(self.handle_resolve_cursor(
                    &rel_path,
                    utf16_offset,
                    materialize,
                    &cancel,
                ));
            }
            ActorJob::FindFallbacksCompute {
                scope,
                reason,
                tier,
                limit,
                cursor,
                cancel,
                reply,
            } => {
                let _ = reply.send(self.handle_find_fallbacks(
                    &scope,
                    reason.as_deref(),
                    tier,
                    limit,
                    cursor.as_deref(),
                    &cancel,
                ));
            }
            ActorJob::ApplyRename {
                kind,
                target,
                new_name,
                reply,
            } => {
                let _ = reply.send(self.handle_apply_rename(kind, &target, &new_name));
            }
            ActorJob::ApplyComment {
                kind,
                target,
                text,
                reply,
            } => {
                let _ = reply.send(self.handle_apply_comment(kind, &target, &text));
            }
            ActorJob::SyncSidecar { reply } => {
                let _ = reply.send(self.sync_sidecar_if_changed_inner());
            }
            ActorJob::PollEditsSince {
                last_seen_revision,
                cancel,
                reply,
            } => {
                let _ = reply.send(self.handle_poll_edits_since(last_seen_revision, &cancel));
            }
            ActorJob::GetFilters { reply } => {
                self.trigger_sidecar_sync_if_stat_changed();
                let _ = reply.send(Ok(self.build_filter_state()));
            }
            ActorJob::SetFilters { config, reply } => {
                let _ = reply.send(self.handle_set_filters(config));
            }
            ActorJob::ToggleFilterPreset { preset_id, reply } => {
                let _ = reply.send(self.handle_toggle_filter_preset(&preset_id));
            }
            ActorJob::AddExcludePackage {
                package,
                exact_only,
                reply,
            } => {
                let _ = reply.send(self.handle_add_exclude_package(&package, exact_only));
            }
            ActorJob::SearchConstants {
                query,
                ignore_filters,
                limit,
                cursor,
                cancel,
                reply,
            } => {
                self.trigger_sidecar_sync_if_stat_changed();
                let _ = reply.send(self.handle_search_constants(
                    &query,
                    ignore_filters,
                    limit,
                    cursor.as_deref(),
                    &cancel,
                ));
            }
            ActorJob::FindCalls {
                query,
                ignore_filters,
                limit,
                cursor,
                cancel,
                reply,
            } => {
                self.trigger_sidecar_sync_if_stat_changed();
                let _ = reply.send(self.handle_find_calls(
                    &query,
                    ignore_filters,
                    limit,
                    cursor.as_deref(),
                    &cancel,
                ));
            }
            ActorJob::FindCallPath {
                from,
                to,
                opts,
                ignore_filters,
                cancel,
                reply,
            } => {
                self.trigger_sidecar_sync_if_stat_changed();
                let _ = reply.send(self.handle_find_call_path(
                    &from,
                    &to,
                    &opts,
                    ignore_filters,
                    &cancel,
                ));
            }
            ActorJob::ImportMappings { text, opts, reply } => {
                let _ = reply.send(self.handle_import_mappings(&text, &opts));
            }
            ActorJob::ExportMappings { format, reply } => {
                self.trigger_sidecar_sync_if_stat_changed();
                let _ = reply.send(self.handle_export_mappings(format));
            }
            ActorJob::DecompileWithOverrides {
                class_id,
                overrides,
                cancel,
                reply,
            } => {
                let _ =
                    reply.send(self.handle_decompile_with_overrides(class_id, overrides, &cancel));
            }
            ActorJob::DecompileMethodWithOverrides {
                method_desc,
                overrides,
                cancel,
                reply,
            } => {
                let _ = reply.send(self.handle_decompile_method_with_overrides(
                    &method_desc,
                    overrides,
                    &cancel,
                ));
            }
            ActorJob::ReadArchiveEntry {
                entry,
                encoding,
                max_bytes,
                reply,
            } => {
                let _ = reply.send(self.handle_read_archive_entry(&entry, encoding, max_bytes));
            }
            ActorJob::ResolveResource { res_id, reply } => {
                let _ = reply.send(Ok(self
                    .resource_table()
                    .and_then(|t| t.get(res_id))
                    .cloned()));
            }
            ActorJob::ResolveResourcesBatch { res_ids, reply } => {
                let resolved = match self.resource_table() {
                    Some(table) => res_ids
                        .iter()
                        .filter_map(|&id| table.get(id).cloned())
                        .collect(),
                    None => Vec::new(),
                };
                let _ = reply.send(Ok(resolved));
            }
            ActorJob::SearchResources {
                type_filter,
                query,
                limit,
                cursor,
                reply,
            } => {
                let _ = reply.send(Ok(self.handle_search_resources(
                    type_filter.as_deref(),
                    &query,
                    limit,
                    cursor.as_deref(),
                )));
            }
            ActorJob::EvalMethod {
                params,
                cancel,
                reply,
            } => {
                let _ = reply.send(self.handle_eval_method(&params, &cancel));
            }
            ActorJob::EvalSessionOpen {
                params,
                cancel,
                reply,
            } => {
                let _ = reply.send(self.handle_eval_session_open(&params, &cancel));
            }
            ActorJob::EvalSessionCall {
                session_id,
                params,
                cancel,
                reply,
            } => {
                let _ = reply.send(self.handle_eval_session_call(&session_id, &params, &cancel));
            }
        }
    }

    fn current_plans(&self) -> Option<Arc<ProjectPlans>> {
        let guard = self
            .plan_state
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        match &*guard {
            PlanState::Ready(p) => Some(Arc::clone(p)),
            _ => None,
        }
    }

    /// Cheap lock-free `stat()` check for external `.dexrs-project.json` edits; queues a
    /// non-blocking compute-lane sync when a change is observed without ever locking `sidecar`
    /// or running `replan_aliases` on a fast-lane thread.
    fn trigger_sidecar_sync_if_stat_changed(&self) {
        let dirty = {
            let active = self
                .active_edits
                .read()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            SidecarStatStamp::of(&active.project_file) != active.sidecar_stamp
        };
        if dirty
            && self
                .sync_queued
                .compare_exchange(false, true, Ordering::AcqRel, Ordering::Relaxed)
                .is_ok()
            && self
                .compute_queue
                .push(ActorJob::SyncSidecarBackground)
                .is_err()
        {
            self.sync_queued.store(false, Ordering::Release);
        }
    }

    fn snapshot_active_edits(&self) -> ActiveEdits {
        let guard = self
            .active_edits
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        ActiveEdits {
            edits: guard.edits.clone(),
            alias_plan_revision: guard.alias_plan_revision,
            user_renames: Arc::clone(&guard.user_renames),
            user_comments: Arc::clone(&guard.user_comments),
            compiled_filter: Arc::clone(&guard.compiled_filter),
            allowed_classes: Arc::clone(&guard.allowed_classes),
            project_file: guard.project_file.clone(),
            sidecar_stamp: guard.sidecar_stamp,
        }
    }

    /// Fast-lane warm cache probe: serves a RAM-cached file without touching the compute lane
    /// when Level 2 is ready, the sidecar `stat()` is clean, `no_tidy_override` matches the
    /// project default, the effective file hash matches, and (when `materialize == true`) the
    /// canonical `src/` file is already up to date on disk.
    fn try_warm_file(
        &self,
        target: &WarmTarget,
        no_tidy_override: Option<bool>,
        materialize: bool,
    ) -> Option<Arc<MaterializedFile>> {
        if no_tidy_override.is_some_and(|nt| nt != self.spec.no_tidy) {
            return None;
        }
        let plans = self.current_plans()?;
        let active = self.snapshot_active_edits();
        if plans.alias_plan_revision != active.alias_plan_revision {
            return None;
        }
        if SidecarStatStamp::of(&active.project_file) != active.sidecar_stamp {
            self.trigger_sidecar_sync_if_stat_changed();
            return None;
        }

        let (entry, preferred_unit): (&PlannedFileEntry, Option<UnitId>) = match target {
            WarmTarget::File(fk) => (plans.file_paths.get_by_key(*fk)?, None),
            WarmTarget::ClassRef(class_ref) => {
                let cid = self.level1.resolve_class(self.program, class_ref)?;
                let uid = plans.effective_plan.unit_of(cid)?;
                (plans.file_paths.get_by_unit(uid)?, Some(uid))
            }
            WarmTarget::ClassId(cid) => {
                let uid = plans.effective_plan.unit_of(*cid)?;
                (plans.file_paths.get_by_unit(uid)?, Some(uid))
            }
            WarmTarget::RelPath(rel) => {
                (self.resolve_planned_entry_by_rel_path(&plans, rel)?, None)
            }
        };

        let file_hash = self.effective_file_hash(&plans, &active, entry);
        let mut cache = self
            .unit_cache
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(file) = cache.get_file(entry.key, &file_hash) {
            if !materialize
                || (cache.is_materialized_current(file.file_key, &file_hash)
                    && file.abs_path.exists())
            {
                return Some(file);
            }
            return None;
        }
        // If a multi-unit Kotlin group was split earlier, check the individual split unit entry.
        if let Some(pu) = preferred_unit {
            if let Some(split_entry) = plans.file_paths.get_split_entry(pu) {
                let split_hash = self.effective_file_hash(&plans, &active, split_entry);
                if let Some(file) = cache.get_file(split_entry.key, &split_hash) {
                    if !materialize
                        || (cache.is_materialized_current(file.file_key, &split_hash)
                            && file.abs_path.exists())
                    {
                        return Some(file);
                    }
                }
            }
        }
        None
    }

    fn try_warm_method(
        &self,
        method_desc: &str,
        no_tidy_override: Option<bool>,
        materialize: bool,
    ) -> Option<MethodDecompileResult> {
        let symbols = self.program.symbols();
        let mid = symbols.lookup_method_desc(method_desc)?;
        let (cd, _) = self.program.method_def(mid)?;
        let file =
            self.try_warm_file(&WarmTarget::ClassId(cd.id), no_tidy_override, materialize)?;
        Some(self.build_method_decompile_result(file, mid))
    }

    fn try_warm_resolve_cursor(
        &self,
        rel_path: &str,
        utf16_offset: u32,
        materialize: bool,
    ) -> Option<ResolvedCursor> {
        let file =
            self.try_warm_file(&WarmTarget::RelPath(rel_path.to_owned()), None, materialize)?;
        Some(self.resolve_cursor_from_file(file, utf16_offset))
    }

    fn build_summary(&self) -> ProjectSummary {
        let (readiness, total_units) = {
            let guard = self
                .plan_state
                .read()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            match &*guard {
                PlanState::Unplanned => (Readiness::Indexed, None),
                PlanState::Planning => (Readiness::Planning, None),
                PlanState::Ready(p) => (Readiness::Planned, Some(p.effective_plan.units().len())),
                PlanState::Failed(msg) => (Readiness::PlanFailed(msg.clone()), None),
            }
        };
        let (edits_revision, project_file) = {
            let active = self
                .active_edits
                .read()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            (active.edits.revision, active.project_file.clone())
        };
        let cached_units = self
            .unit_cache
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .files
            .len();

        ProjectSummary {
            id: self.project_id.clone(),
            name: self.display_name.clone(),
            input_path: self.canonical_input.clone(),
            input_kind: self.input_kind,
            input_sha256: self.input_sha256.clone(),
            target: self.spec.target,
            plugins: self.spec.plugins.clone(),
            plugin_options: self.spec.plugin_options.iter().cloned().collect(),
            dex_count: self.program.dex_count(),
            class_count: self.program.class_count(),
            method_count: self.total_methods,
            kotlin_class_count: self.kotlin_class_count,
            readiness,
            resident: true,
            project_file,
            src_root: self.src_root.clone(),
            edits_revision,
            cached_units,
            total_units,
        }
    }

    fn run_background_export_all(&self) {
        const MAX_EDIT_RETRIES: usize = 3;
        let mut guard = ExportRunningGuard {
            progress: self.export_progress,
            expected_gen: self.export_progress.begin_run(),
            completed_ok: false,
        };
        if self.shutdown.load(Ordering::Relaxed) {
            return;
        }
        if matches!(self.input_kind, ProjectInputKind::ExportDir { .. }) {
            guard.completed_ok = true;
            return;
        }

        for _attempt in 0..MAX_EDIT_RETRIES {
            let start_gen = self.export_progress.begin_run();
            guard.expected_gen = start_gen;
            let Ok(plans) = self.ensure_planned_inner(self.shutdown) else {
                return;
            };
            if self.shutdown.load(Ordering::Relaxed) {
                return;
            }
            let files = &plans.file_paths.files;
            self.export_progress.set_total(files.len());

            let any_stale = AtomicBool::new(false);
            let any_error = AtomicBool::new(false);
            for chunk in files.chunks(64) {
                if self.shutdown.load(Ordering::Relaxed) {
                    return;
                }
                let current_plans = self.current_plans().unwrap_or_else(|| Arc::clone(&plans));
                if current_plans.alias_plan_revision != plans.alias_plan_revision {
                    any_stale.store(true, Ordering::Relaxed);
                    break;
                }
                let _ = self.lease.refresh();
                let chunk_ok = AtomicUsize::new(0);
                chunk.par_iter().for_each(|entry| {
                    if self.shutdown.load(Ordering::Relaxed) || any_stale.load(Ordering::Relaxed) {
                        return;
                    }
                    match self.decompile_planned_entry_inner(
                        &plans,
                        entry,
                        None,
                        None,
                        true,
                        false,
                        self.shutdown,
                    ) {
                        Ok(_) => {
                            chunk_ok.fetch_add(1, Ordering::Relaxed);
                        }
                        Err(ProjectError::ContentModified) => {
                            any_stale.store(true, Ordering::Relaxed);
                        }
                        Err(_) => {
                            any_error.store(true, Ordering::Relaxed);
                        }
                    }
                });
                self.export_progress
                    .add_exported(chunk_ok.load(Ordering::Relaxed));
                if any_stale.load(Ordering::Relaxed) {
                    break;
                }
            }

            if self.shutdown.load(Ordering::Relaxed) {
                return;
            }
            if any_stale.load(Ordering::Relaxed) {
                continue;
            }
            if !any_error.load(Ordering::Relaxed) {
                guard.completed_ok = true;
            }
            return;
        }
    }

    fn build_status(&self) -> ProjectStatus {
        let summary = self.build_summary();
        let plan_error = match &summary.readiness {
            Readiness::PlanFailed(msg) => Some(msg.clone()),
            _ => None,
        };
        let kotlin_units = self
            .current_plans()
            .and_then(|p| {
                p.effective_plan.kotlin().map(|kp| {
                    p.effective_plan
                        .unit_ids()
                        .filter(|&u| kp.is_kotlin_unit(u))
                        .count()
                })
            })
            .unwrap_or(0);
        let alias_plan_revision = self
            .active_edits
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .alias_plan_revision;
        let anomalies: Vec<String> = self
            .program
            .anomalies()
            .iter()
            .map(|a| format!("{a:?}"))
            .collect();
        ProjectStatus {
            summary,
            anomalies,
            plan_error,
            max_cached_units: self.max_cached_units,
            kotlin_units,
            alias_plan_revision,
            background_export: self.export_progress.snapshot(),
        }
    }

    fn handle_apk_info(
        &self,
        include_archive_entries: bool,
        limit: usize,
        cursor: Option<&str>,
    ) -> ApkInfo {
        let symbols = self.program.symbols();
        let archive_entries = if include_archive_entries {
            paginate_vec(self.level1.archive_entries().to_vec(), limit, cursor)
        } else {
            PagedResult {
                items: Vec::new(),
                total: self.level1.archive_entries().len(),
                next_cursor: None,
            }
        };
        let native_methods: Vec<NativeMethodInfo> = self
            .level1
            .native_methods()
            .iter()
            .filter_map(|&mid| {
                let (cd, _) = self.program.method_def(mid)?;
                Some(NativeMethodInfo {
                    method_id: mid,
                    class_id: cd.id,
                    descriptor: symbols.method_descriptor(mid).into(),
                })
            })
            .collect();
        let mut anomalies: Vec<String> = self
            .program
            .anomalies()
            .iter()
            .map(|a| format!("{a:?}"))
            .collect();

        let (network_security_config_resource, resource_count) = match self.resource_table_result()
        {
            Ok(Some(table)) => {
                let nsc = self
                    .apk_ctx
                    .manifest
                    .as_ref()
                    .and_then(|m| m.network_security_config)
                    .and_then(|id| table.get(id))
                    .cloned();
                (nsc, table.len())
            }
            Ok(None) => (None, 0),
            Err(err) => {
                anomalies.push(format!("resources.arsc: {err}"));
                (None, 0)
            }
        };

        ApkInfo {
            dex_entries: self.level1.dex_entries().to_vec(),
            anomalies,
            archive_entries,
            android_components: self.level1.android_components().to_vec(),
            native_methods,
            manifest: self.apk_ctx.manifest.clone(),
            network_security_config_resource,
            resource_count,
        }
    }

    fn handle_class_outline(&self, class_ref: &str) -> Result<ClassOutlineResult, ProjectError> {
        let cid = self
            .level1
            .resolve_class(self.program, class_ref)
            .ok_or_else(|| {
                ProjectError::SymbolNotFound(format!("class `{class_ref}` not found"))
            })?;
        let outline = self
            .level1
            .class_outline(self.program, cid)
            .ok_or_else(|| {
                ProjectError::SymbolNotFound(format!("class `{class_ref}` has no definition"))
            })?;
        let active = self
            .active_edits
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let uc = &active.user_comments;
        let class_comment = uc.class(cid).map(ToOwned::to_owned);
        let mut field_comments = BTreeMap::new();
        for f in &outline.fields {
            if let Some(text) = uc.field(f.id) {
                field_comments.insert(f.id, text.to_owned());
            }
        }
        let mut method_comments = BTreeMap::new();
        for m in &outline.methods {
            if let Some(text) = uc.method(m.id) {
                method_comments.insert(m.id, text.to_owned());
            }
        }
        Ok(ClassOutlineResult {
            outline,
            class_comment,
            field_comments,
            method_comments,
        })
    }

    fn handle_get_xrefs(
        &self,
        target: &str,
        direction: XrefDirection,
        include_overrides: bool,
        limit: usize,
        cursor: Option<&str>,
    ) -> Result<XrefResult, ProjectError> {
        let (xref_target, xref_source) = self.resolve_xref_endpoint(target)?;
        match direction {
            XrefDirection::To => Ok(self.level1.xrefs_to(
                self.program,
                xref_target,
                include_overrides,
                limit,
                cursor,
            )),
            XrefDirection::From => match xref_source {
                Some(src) => Ok(self.level1.xrefs_from(self.program, src, limit, cursor)),
                None => Ok(XrefResult {
                    items: Vec::new(),
                    total: 0,
                    next_cursor: None,
                    truncated: false,
                }),
            },
            XrefDirection::Both => {
                let incoming = self.level1.xrefs_to(
                    self.program,
                    xref_target,
                    include_overrides,
                    usize::MAX,
                    None,
                );
                let mut combined: Vec<XrefEntry> = incoming.items;
                let mut truncated = incoming.truncated;
                if let Some(src) = xref_source {
                    let outgoing = self.level1.xrefs_from(self.program, src, usize::MAX, None);
                    truncated |= outgoing.truncated;
                    combined.extend(outgoing.items);
                }
                let paged = paginate_vec(combined, limit, cursor);
                Ok(XrefResult {
                    items: paged.items,
                    total: paged.total,
                    next_cursor: paged.next_cursor,
                    truncated,
                })
            }
        }
    }

    fn resolve_xref_endpoint(
        &self,
        target: &str,
    ) -> Result<(XrefTarget, Option<XrefSource>), ProjectError> {
        let symbols = self.program.symbols();
        if target.contains("->") {
            if let Some(mid) = symbols.lookup_method_desc(target) {
                return Ok((XrefTarget::Method(mid), Some(XrefSource::Method(mid))));
            }
            if let Some(fid) = resolve_field_descriptor(self.program, target) {
                return Ok((XrefTarget::Field(fid), None));
            }
            return Err(ProjectError::SymbolNotFound(format!(
                "member `{target}` not found"
            )));
        }
        if let Some(ty) = self.level1.resolve_type(self.program, target) {
            if let Some(cid) = self.program.class_id(ty) {
                return Ok((XrefTarget::Class(cid), Some(XrefSource::Class(cid))));
            }
            return Ok((XrefTarget::Type(ty), None));
        }
        Err(ProjectError::SymbolNotFound(format!(
            "target `{target}` not found"
        )))
    }

    fn handle_call_graph(
        &self,
        method_desc: &str,
        direction: CallGraphDirection,
        depth: usize,
        max_nodes: usize,
        cancel: &AtomicBool,
    ) -> Result<CallGraph, ProjectError> {
        if cancel.load(Ordering::Relaxed) {
            return Err(ProjectError::Cancelled);
        }
        let mid = self
            .program
            .symbols()
            .lookup_method_desc(method_desc)
            .ok_or_else(|| {
                ProjectError::SymbolNotFound(format!("method `{method_desc}` not found"))
            })?;
        let graph = self
            .level1
            .call_graph(self.program, mid, direction, depth, max_nodes, cancel);
        if graph.cancelled {
            return Err(ProjectError::Cancelled);
        }
        Ok(graph)
    }

    fn handle_type_hierarchy(
        &self,
        class_ref: &str,
        direction: HierarchyDirection,
        depth: usize,
    ) -> Result<TypeHierarchyResult, ProjectError> {
        let ty = self
            .level1
            .resolve_type(self.program, class_ref)
            .ok_or_else(|| ProjectError::SymbolNotFound(format!("type `{class_ref}` not found")))?;
        let root_class = self.program.class_id(ty);
        let root_descriptor: Box<str> = self.program.symbols().type_desc(ty).into();
        let supertypes = match direction {
            HierarchyDirection::Supertypes | HierarchyDirection::Both => {
                self.level1.supertypes(self.program, ty, depth)
            }
            HierarchyDirection::Subtypes => Vec::new(),
        };
        let subtypes = match direction {
            HierarchyDirection::Subtypes | HierarchyDirection::Both => {
                self.level1.subtypes(self.program, ty, depth)
            }
            HierarchyDirection::Supertypes => Vec::new(),
        };
        Ok(TypeHierarchyResult {
            root_type: ty,
            root_class,
            root_descriptor,
            supertypes,
            subtypes,
        })
    }

    fn handle_describe_symbol(&self, target: NavTarget) -> Result<SymbolInfo, ProjectError> {
        let symbols = self.program.symbols();
        let plans = self.current_plans();
        let active = self
            .active_edits
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let need_fallback = plans
            .as_ref()
            .is_none_or(|p| p.alias_plan_revision != active.alias_plan_revision);
        let fallback_ur = if need_fallback && active.user_renames.has_plan_renames() {
            Some(active.user_renames.as_ref())
        } else {
            None
        };
        let aliases = plans.as_ref().map(|p| p.effective_plan.aliases());
        let uc = &active.user_comments;

        match target {
            NavTarget::Class(cid) => {
                let def = self.program.get_class_by_id(cid).ok_or_else(|| {
                    ProjectError::SymbolNotFound(format!("class {cid:?} not found"))
                })?;
                let ty = def.ty;
                let descriptor: Box<str> = symbols.type_desc(ty).into();
                let original = descriptor_simple_name(symbols.type_desc(ty));
                let printed = fallback_ur.and_then(|u| u.classes.get(&cid)).map_or_else(
                    || {
                        aliases.map_or_else(
                            || original.to_owned(),
                            |a| a.class_name(symbols, ty).simple.into_owned(),
                        )
                    },
                    ToString::to_string,
                );
                Ok(SymbolInfo {
                    target,
                    descriptor,
                    original_name: original.into(),
                    printed_name: printed.into(),
                    declaring_class: Some(cid),
                    is_defined: true,
                    can_rename: true,
                    comment: uc.class(cid).map(ToOwned::to_owned),
                })
            }
            NavTarget::Type(ty) => {
                if symbols.get_type_string(ty).is_none() {
                    return Err(ProjectError::SymbolNotFound(format!(
                        "type {ty:?} not found"
                    )));
                }
                let cid = self.program.class_id(ty);
                let desc = symbols.type_desc(ty);
                let original = descriptor_simple_name(desc);
                let printed = cid
                    .and_then(|c| fallback_ur.and_then(|u| u.classes.get(&c)))
                    .map_or_else(
                        || {
                            aliases.map_or_else(
                                || original.to_owned(),
                                |a| a.class_name(symbols, ty).simple.into_owned(),
                            )
                        },
                        ToString::to_string,
                    );
                Ok(SymbolInfo {
                    target,
                    descriptor: desc.into(),
                    original_name: original.into(),
                    printed_name: printed.into(),
                    declaring_class: cid,
                    is_defined: cid.is_some(),
                    can_rename: cid.is_some(),
                    comment: cid.and_then(|c| uc.class(c)).map(ToOwned::to_owned),
                })
            }
            NavTarget::Field(fid) => {
                let field_sym = symbols.get_field(fid).ok_or_else(|| {
                    ProjectError::SymbolNotFound(format!("field {fid:?} not found"))
                })?;
                let defined_cid = self.program.field_def(fid).map(|(cd, _)| cd.id);
                let descriptor: Box<str> = symbols.field_descriptor(fid).into();
                let original = symbols.get_string(field_sym.name).unwrap_or("");
                let printed = fallback_ur.and_then(|u| u.fields.get(&fid)).map_or_else(
                    || {
                        aliases
                            .and_then(|a| a.field(fid))
                            .map_or(original, |fa| fa.name.as_ref())
                    },
                    AsRef::as_ref,
                );
                Ok(SymbolInfo {
                    target,
                    descriptor,
                    original_name: original.into(),
                    printed_name: printed.into(),
                    declaring_class: defined_cid,
                    is_defined: defined_cid.is_some(),
                    can_rename: defined_cid.is_some(),
                    comment: uc.field(fid).map(ToOwned::to_owned),
                })
            }
            NavTarget::Method(mid) => {
                let method_sym = symbols.get_method(mid).ok_or_else(|| {
                    ProjectError::SymbolNotFound(format!("method {mid:?} not found"))
                })?;
                let defined_cid = self.program.method_def(mid).map(|(cd, _)| cd.id);
                let descriptor: Box<str> = symbols.method_descriptor(mid).into();
                let original = symbols.get_string(method_sym.name).unwrap_or("");
                let printed = fallback_ur.and_then(|u| u.methods.get(&mid)).map_or_else(
                    || {
                        aliases
                            .and_then(|a| a.method(mid))
                            .map_or(original, |ma| ma.name.as_ref())
                    },
                    AsRef::as_ref,
                );
                let can_rename = defined_cid.is_some()
                    && original != "<init>"
                    && original != "<clinit>"
                    && !self.override_group_touches_external(mid);
                Ok(SymbolInfo {
                    target,
                    descriptor,
                    original_name: original.into(),
                    printed_name: printed.into(),
                    declaring_class: defined_cid,
                    is_defined: defined_cid.is_some(),
                    can_rename,
                    comment: uc.method(mid).map(ToOwned::to_owned),
                })
            }
        }
    }

    // -----------------------------------------------------------------------
    // Level-2 planning (single-flight, cooperative cancellation)
    // -----------------------------------------------------------------------

    fn ensure_planned_inner(&self, cancel: &AtomicBool) -> Result<Arc<ProjectPlans>, ProjectError> {
        if cancel.load(Ordering::Relaxed) || self.shutdown.load(Ordering::Relaxed) {
            return Err(ProjectError::Cancelled);
        }

        // Fast path: already ready or permanently failed.
        {
            let guard = self
                .plan_state
                .read()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            match &*guard {
                PlanState::Ready(p) => return Ok(Arc::clone(p)),
                PlanState::Failed(msg) => return Err(ProjectError::Decompile(msg.clone())),
                PlanState::Unplanned | PlanState::Planning => {}
            }
        }

        // Coordinate single-flight planning without holding `plan_state` during `plan()`.
        let (lock, cv) = &self.plan_flight;
        let is_leader = {
            let mut flight = lock
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            loop {
                if cancel.load(Ordering::Relaxed) || self.shutdown.load(Ordering::Relaxed) {
                    return Err(ProjectError::Cancelled);
                }
                match *flight {
                    PlanFlight::Idle => {
                        *flight = PlanFlight::Running;
                        break true;
                    }
                    PlanFlight::Done => break false,
                    PlanFlight::Running => {
                        let (g, _) = cv
                            .wait_timeout(flight, Duration::from_millis(20))
                            .unwrap_or_else(std::sync::PoisonError::into_inner);
                        flight = g;
                    }
                }
            }
        };

        if is_leader {
            let mut plan_guard = PlanFlightGuard {
                plan_state: &self.plan_state,
                plan_flight: &self.plan_flight,
                finished: false,
            };

            {
                let mut state = self
                    .plan_state
                    .write()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                if matches!(*state, PlanState::Unplanned) {
                    *state = PlanState::Planning;
                }
            }

            let hooks = self.hook_session.hooks();
            let Some(base_plan) =
                plan_cancellable(self.program, &self.base_opts, &hooks, self.shutdown)
            else {
                {
                    let mut state = self
                        .plan_state
                        .write()
                        .unwrap_or_else(std::sync::PoisonError::into_inner);
                    if matches!(*state, PlanState::Planning) {
                        *state = PlanState::Unplanned;
                    }
                }
                let mut flight = lock
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                *flight = PlanFlight::Idle;
                drop(flight);
                cv.notify_all();
                plan_guard.finished = true;
                return Err(ProjectError::Cancelled);
            };
            let fatal_err = base_plan
                .stage()
                .and_then(dexrs_idioms::StagePlan::fatal)
                .map(ToOwned::to_owned);

            if let Some(err_msg) = fatal_err {
                {
                    let mut state = self
                        .plan_state
                        .write()
                        .unwrap_or_else(std::sync::PoisonError::into_inner);
                    *state = PlanState::Failed(err_msg.clone());
                }
                let mut flight = lock
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                *flight = PlanFlight::Done;
                drop(flight);
                cv.notify_all();
                plan_guard.finished = true;
                return Err(ProjectError::Decompile(err_msg));
            }

            let file_paths = Arc::new(FilePathTable::build(
                self.program,
                &base_plan,
                &self.base_opts,
                &self.src_root,
            ));
            let decrypted_strings = Arc::new(index_decrypted_strings(self.program, &base_plan));
            let plan_shell = base_plan
                .clone()
                .with_aliases_and_env(AliasTable::new(), NameEnv::new());
            let base_plan = Arc::new(base_plan);

            // Loop running alias replanning until caught up with any edits that committed while
            // `plan()` or alias replanning was running, then publish `PlanState::Ready` under
            // `edit_commit_lock` so no concurrent edit can be lost or overwritten.
            let plans = loop {
                let (user_renames, plan_revision, alias_plan_revision) = {
                    let active = self
                        .active_edits
                        .read()
                        .unwrap_or_else(std::sync::PoisonError::into_inner);
                    (
                        Arc::clone(&active.user_renames),
                        active.edits.revision,
                        active.alias_plan_revision,
                    )
                };

                let (effective_plan, diff_from_base) = if user_renames.has_plan_renames() {
                    replan_effective_plan(
                        self.program,
                        self.level1,
                        &base_plan,
                        &plan_shell,
                        &self.base_opts,
                        &user_renames,
                        &hooks,
                    )
                } else {
                    (
                        Arc::clone(&base_plan),
                        Arc::new(ChangedAliasSymbols::default()),
                    )
                };

                let alias_hashes = Arc::new(compute_effective_alias_hashes(
                    self.program,
                    self.level1,
                    &base_plan,
                    &effective_plan,
                    &diff_from_base,
                ));

                let commit_guard = self
                    .edit_commit_lock
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                let (cur_rev, cur_alias_rev) = {
                    let active = self
                        .active_edits
                        .read()
                        .unwrap_or_else(std::sync::PoisonError::into_inner);
                    (active.edits.revision, active.alias_plan_revision)
                };
                if cur_alias_rev != alias_plan_revision {
                    drop(commit_guard);
                    continue;
                }
                let final_plan_rev = cur_rev.max(plan_revision);
                let plans = Arc::new(ProjectPlans {
                    base_plan,
                    plan_shell,
                    effective_plan,
                    file_paths,
                    decrypted_strings,
                    alias_hashes,
                    diff_from_base,
                    plan_revision: final_plan_rev,
                    alias_plan_revision: cur_alias_rev,
                });
                {
                    let mut state = self
                        .plan_state
                        .write()
                        .unwrap_or_else(std::sync::PoisonError::into_inner);
                    *state = PlanState::Ready(Arc::clone(&plans));
                }
                drop(commit_guard);
                break plans;
            };

            let mut flight = lock
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            *flight = PlanFlight::Done;
            drop(flight);
            cv.notify_all();
            plan_guard.finished = true;

            if cancel.load(Ordering::Relaxed) || self.shutdown.load(Ordering::Relaxed) {
                return Err(ProjectError::Cancelled);
            }
            return Ok(plans);
        }

        // Waiter finished; read resulting state.
        let guard = self
            .plan_state
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        match &*guard {
            PlanState::Ready(p) => Ok(Arc::clone(p)),
            PlanState::Failed(msg) => Err(ProjectError::Decompile(msg.clone())),
            PlanState::Unplanned | PlanState::Planning => Err(ProjectError::Cancelled),
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn handle_search_strings_with_decrypted(
        &self,
        query: &str,
        match_mode: StringMatchMode,
        case_sensitive: bool,
        ignore_filters: bool,
        limit: usize,
        cursor: Option<&str>,
        cancel: &AtomicBool,
    ) -> Result<CombinedStringSearchResult, ProjectError> {
        if cancel.load(Ordering::Relaxed) {
            return Err(ProjectError::Cancelled);
        }
        let allowed = (!ignore_filters).then(|| self.current_allowed_bitset());
        let dex_strings = self.level1.search_strings_filtered(
            self.program,
            query,
            match_mode,
            case_sensitive,
            allowed.as_deref(),
            limit,
            cursor,
        );
        let plans = self.ensure_planned_inner(cancel)?;
        let q_lower = if case_sensitive {
            String::new()
        } else {
            query.to_lowercase()
        };
        let compiled_regex = if match_mode == StringMatchMode::Regex {
            Some(
                PackageRegex::compile_with_case(query, !case_sensitive).map_err(|e| {
                    ProjectError::InvalidInput(format!("invalid regex `{query}`: {e}"))
                })?,
            )
        } else {
            None
        };
        let active_allow = allowed.as_deref().filter(|b| !b.is_unfiltered());
        let mut decrypted_strings = Vec::new();
        for item in plans.decrypted_strings.iter() {
            if cancel.load(Ordering::Relaxed) {
                return Err(ProjectError::Cancelled);
            }
            if let Some(allow) = active_allow {
                if !self
                    .program
                    .method_def(item.method)
                    .is_some_and(|(cd, _)| allow.allows(cd.id.index()))
                {
                    continue;
                }
            }
            if string_matches(
                &item.value,
                query,
                &q_lower,
                match_mode,
                case_sensitive,
                compiled_regex.as_ref(),
            ) {
                decrypted_strings.push(item.clone());
                if limit > 0 && decrypted_strings.len() >= limit {
                    break;
                }
            }
        }
        Ok(CombinedStringSearchResult {
            dex_strings,
            decrypted_strings,
        })
    }

    // -----------------------------------------------------------------------
    // On-demand decompilation, single-flight caching, Kotlin group assembly
    // -----------------------------------------------------------------------

    fn effective_unit_hash(
        &self,
        plans: &ProjectPlans,
        active: &ActiveEdits,
        unit_id: UnitId,
    ) -> String {
        let mut hasher = Sha256::new();
        hasher.update(b"dxu-v2\0");
        hasher.update(CACHE_FORMAT_VERSION.to_le_bytes());
        hasher.update(self.project_id.as_str().as_bytes());
        hasher.update(b"\0");
        hasher.update(unit_id.0.to_le_bytes());
        hasher.update([u8::from(self.resource_annotations_ref().is_some())]);

        // 1. Post-resolution alias changes affecting any symbol defined or referenced by this unit.
        if let Some(changed) = plans.alias_hashes.per_unit_aliases.get(&unit_id) {
            hasher.update(b"\0aliases\0");
            for (tag, raw_id, printed) in changed {
                hasher.update([*tag]);
                hasher.update(raw_id.to_le_bytes());
                hasher.update(printed.as_bytes());
                hasher.update(b"\0");
            }
        }

        // 2. Package-level renames hash for the unit's top-level package.
        if let Some(up) = plans.effective_plan.unit(unit_id) {
            if let Some(def) = self.program.get_class_by_id(up.top()) {
                let pkg = dotted_package(self.program.symbols(), def.ty);
                if let Some(pkg_hash) = plans.alias_hashes.package_hashes.get(pkg.as_str()) {
                    hasher.update(b"\0pkg\0");
                    hasher.update(pkg_hash);
                }
            }

            // 3. Local renames and comments belonging to classes/fields/methods of this unit.
            let ur = &active.user_renames;
            let uc = &active.user_comments;
            for &cid in up.classes() {
                if let Some(comment) = uc.class(cid) {
                    hasher.update(b"\0cc\0");
                    hasher.update(cid.0.to_le_bytes());
                    hasher.update(comment.as_bytes());
                }
                if let Some(def) = self.program.get_class_by_id(cid) {
                    for f in &def.fields {
                        if let Some(comment) = uc.field(f.id) {
                            hasher.update(b"\0fc\0");
                            hasher.update(f.id.0.to_le_bytes());
                            hasher.update(comment.as_bytes());
                        }
                    }
                    for m in &def.methods {
                        if let Some(comment) = uc.method(m.id) {
                            hasher.update(b"\0mc\0");
                            hasher.update(m.id.0.to_le_bytes());
                            hasher.update(comment.as_bytes());
                        }
                        for (cu, comment) in uc.offsets_for_method(m.id) {
                            hasher.update(b"\0oc\0");
                            hasher.update(m.id.0.to_le_bytes());
                            hasher.update(cu.0.to_le_bytes());
                            hasher.update(comment.as_bytes());
                        }
                        for (&(_, idx), name) in ur.params.range((m.id, 0u16)..=(m.id, u16::MAX)) {
                            hasher.update(b"\0pr\0");
                            hasher.update(m.id.0.to_le_bytes());
                            hasher.update(idx.to_le_bytes());
                            hasher.update(name.as_bytes());
                        }
                        for (&(_, cu), name) in ur
                            .locals_by_def
                            .range((m.id, CodeUnit(0))..=(m.id, CodeUnit(u32::MAX)))
                        {
                            hasher.update(b"\0dr\0");
                            hasher.update(m.id.0.to_le_bytes());
                            hasher.update(cu.0.to_le_bytes());
                            hasher.update(name.as_bytes());
                        }
                        for (&(_, idx), name) in
                            ur.locals_by_index.range((m.id, 0u32)..=(m.id, u32::MAX))
                        {
                            hasher.update(b"\0lr\0");
                            hasher.update(m.id.0.to_le_bytes());
                            hasher.update(idx.to_le_bytes());
                            hasher.update(name.as_bytes());
                        }
                    }
                }
            }
        }

        let digest: [u8; 32] = hasher.finalize().into();
        hex_prefix_16(&digest)
    }

    fn effective_file_hash(
        &self,
        plans: &ProjectPlans,
        active: &ActiveEdits,
        entry: &PlannedFileEntry,
    ) -> String {
        if entry.units.len() == 1 {
            if let Some(&uid) = entry.units.first() {
                return format!(
                    "u{}_{}",
                    uid.0,
                    self.effective_unit_hash(plans, active, uid)
                );
            }
        }
        let mut hasher = Sha256::new();
        hasher.update(b"group\0");
        for &uid in &entry.units {
            hasher.update(uid.0.to_le_bytes());
            hasher.update(self.effective_unit_hash(plans, active, uid).as_bytes());
            hasher.update(b"\0");
        }
        let digest: [u8; 32] = hasher.finalize().into();
        format!("g_{}", hex_prefix_16(&digest))
    }

    /// Verifies that neither `active_edits` nor `plan_state` has moved past the snapshot
    /// captured when this decompilation started.
    fn check_revision_current(
        &self,
        plans: &ProjectPlans,
        active_snapshot: &ActiveEdits,
    ) -> Result<(), ProjectError> {
        let cur_plan_rev = self
            .current_plans()
            .map(|p| (p.plan_revision, p.alias_plan_revision));
        let (cur_edits_rev, cur_alias_rev) = {
            let guard = self
                .active_edits
                .read()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            (guard.edits.revision, guard.alias_plan_revision)
        };
        if cur_edits_rev != active_snapshot.edits.revision
            || cur_alias_rev != active_snapshot.alias_plan_revision
        {
            return Err(ProjectError::ContentModified);
        }
        if let Some((plan_rev, plan_alias_rev)) = cur_plan_rev {
            if plan_rev != plans.plan_revision || plan_alias_rev != plans.alias_plan_revision {
                return Err(ProjectError::ContentModified);
            }
        }
        Ok(())
    }

    /// Acquires one [`CachedUnit`] via memory LRU -> disk `.dxu` -> single-flight
    /// `decompile_unit` (never holding `unit_cache` lock across decompilation or disk I/O).
    fn get_or_decompile_unit(
        &self,
        plans: &ProjectPlans,
        active: &ActiveEdits,
        unit_id: UnitId,
        no_tidy_override: Option<bool>,
        cancel: &AtomicBool,
    ) -> Result<(Arc<CachedUnit>, bool), ProjectError> {
        if cancel.load(Ordering::Relaxed) || self.shutdown.load(Ordering::Relaxed) {
            return Err(ProjectError::Cancelled);
        }
        let use_cache = no_tidy_override.is_none_or(|nt| nt == self.spec.no_tidy);
        let unit_hash = self.effective_unit_hash(plans, active, unit_id);
        let disk_key = format!("u{}_{}", unit_id.0, unit_hash);

        if !use_cache {
            let mut opts = self.build_active_decompile_opts(active);
            if let Some(nt) = no_tidy_override {
                opts.tidy = !nt;
            }
            let hooks = self.hook_session.hooks();
            let out = decompile_unit(self.program, &plans.effective_plan, unit_id, &opts, &hooks)
                .map_err(|e| ProjectError::Decompile(e.to_string()))?;
            let cached = Arc::new(unit_output_to_cached(
                self.program,
                &plans.effective_plan,
                out,
            ));
            return Ok((cached, false));
        }

        let flight_key = (unit_id, unit_hash.clone());

        // Single-flight lookup + slot acquisition loop: if a leader is cancelled, uncancelled
        // waiters wake up on `FlightState::Cancelled`, retry the loop, and elect a new leader.
        let slot = loop {
            if cancel.load(Ordering::Relaxed) || self.shutdown.load(Ordering::Relaxed) {
                return Err(ProjectError::Cancelled);
            }
            let (slot, is_leader) = {
                let mut cache = self
                    .unit_cache
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                if let Some(hit) = cache.get_unit(unit_id, &unit_hash) {
                    return Ok((hit, false));
                }
                if let Some(existing) = cache.in_flight.get(&flight_key) {
                    (Arc::clone(existing), false)
                } else {
                    let fresh = Arc::new((Mutex::new(FlightState::InProgress), Condvar::new()));
                    cache
                        .in_flight
                        .insert(flight_key.clone(), Arc::clone(&fresh));
                    (fresh, true)
                }
            };

            if is_leader {
                break slot;
            }

            let (lock, cv) = &*slot;
            let mut guard = lock
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            loop {
                if cancel.load(Ordering::Relaxed) || self.shutdown.load(Ordering::Relaxed) {
                    return Err(ProjectError::Cancelled);
                }
                match &*guard {
                    FlightState::Done(Ok(unit)) => return Ok((Arc::clone(unit), false)),
                    FlightState::Done(Err(msg)) => {
                        return Err(ProjectError::Decompile(msg.clone()));
                    }
                    FlightState::Cancelled => break,
                    FlightState::InProgress => {
                        let (g, _) = cv
                            .wait_timeout(guard, Duration::from_millis(20))
                            .unwrap_or_else(std::sync::PoisonError::into_inner);
                        guard = g;
                    }
                }
            }
        };

        // Leader guard guarantees waiters are always woken even on panic/unwind.
        let mut guard = FlightGuard {
            unit_cache: &self.unit_cache,
            flight_key: flight_key.clone(),
            slot: Arc::clone(&slot),
            finished: false,
        };

        // 1. Check persistent `.dxu` disk cache (outside locks).
        let mut from_disk = false;
        let mut leader_cancelled = false;
        let result: Option<Result<Arc<CachedUnit>, String>> = match self
            .cache
            .read_unit(self.project_id.as_str(), &disk_key)
        {
            Ok(Some(disk_unit)) => {
                from_disk = true;
                Some(Ok(Arc::new(disk_unit)))
            }
            _ => {
                if cancel.load(Ordering::Relaxed) || self.shutdown.load(Ordering::Relaxed) {
                    leader_cancelled = true;
                    None
                } else {
                    let opts = self.build_active_decompile_opts(active);
                    let hooks = self.hook_session.hooks();
                    match decompile_unit(
                        self.program,
                        &plans.effective_plan,
                        unit_id,
                        &opts,
                        &hooks,
                    ) {
                        Ok(out) => {
                            let cached =
                                unit_output_to_cached(self.program, &plans.effective_plan, out);
                            let _ =
                                self.cache
                                    .write_unit(self.project_id.as_str(), &disk_key, &cached);
                            Some(Ok(Arc::new(cached)))
                        }
                        Err(e) => Some(Err(e.to_string())),
                    }
                }
            }
        };

        // Publish result (or `Cancelled`) to cache and wake any waiting threads.
        let rev_still_current = self.check_revision_current(plans, active).is_ok();
        {
            let mut cache = self
                .unit_cache
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            cache.in_flight.remove(&flight_key);
            if rev_still_current {
                if let Some(Ok(ref unit)) = result {
                    cache.insert_unit(unit_id, unit_hash, Arc::clone(unit));
                }
            }
        }
        {
            let (lock, cv) = &*slot;
            let mut st = lock
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            *st = match &result {
                Some(res) => FlightState::Done(res.clone()),
                None => FlightState::Cancelled,
            };
            drop(st);
            cv.notify_all();
        }
        guard.finished = true;

        if leader_cancelled || cancel.load(Ordering::Relaxed) {
            return Err(ProjectError::Cancelled);
        }
        match result {
            Some(Ok(unit)) => Ok((unit, from_disk)),
            Some(Err(msg)) => Err(ProjectError::Decompile(msg)),
            None => Err(ProjectError::Cancelled),
        }
    }

    fn build_active_decompile_opts(&self, active: &ActiveEdits) -> DecompileOptions {
        let mut opts = self.base_opts.clone();
        if !active.user_renames.is_empty() {
            opts.user_renames = Some(Arc::clone(&active.user_renames));
        }
        if !active.user_comments.is_empty() {
            opts.user_comments = Some(Arc::clone(&active.user_comments));
        }
        if let Some(res) = self.resource_annotations() {
            opts.resources = Some(res);
        }
        opts
    }

    fn handle_decompile_file(
        &self,
        file_key: FileKey,
        no_tidy_override: Option<bool>,
        materialize: bool,
        cancel: &AtomicBool,
    ) -> Result<Arc<MaterializedFile>, ProjectError> {
        if cancel.load(Ordering::Relaxed) {
            return Err(ProjectError::Cancelled);
        }
        let _ = self.sync_sidecar_if_changed_inner();
        let _ = self.lease.refresh();
        let plans = self.ensure_planned_inner(cancel)?;
        let entry = plans
            .file_paths
            .get_by_key(file_key)
            .cloned()
            .ok_or_else(|| {
                ProjectError::SymbolNotFound(format!("file key {file_key:?} not found"))
            })?;
        self.decompile_planned_entry(&plans, &entry, None, no_tidy_override, materialize, cancel)
    }

    fn handle_decompile_unit_by_class(
        &self,
        class_id: ClassId,
        no_tidy_override: Option<bool>,
        materialize: bool,
        cancel: &AtomicBool,
    ) -> Result<Arc<MaterializedFile>, ProjectError> {
        if cancel.load(Ordering::Relaxed) {
            return Err(ProjectError::Cancelled);
        }
        let _ = self.sync_sidecar_if_changed_inner();
        let _ = self.lease.refresh();
        let plans = self.ensure_planned_inner(cancel)?;
        let unit_id = plans.effective_plan.unit_of(class_id).ok_or_else(|| {
            ProjectError::SymbolNotFound(format!("class {class_id:?} has no compilation unit"))
        })?;
        let entry = plans
            .file_paths
            .get_by_unit(unit_id)
            .cloned()
            .ok_or_else(|| {
                ProjectError::SymbolNotFound(format!("unit {unit_id:?} has no planned file"))
            })?;
        self.decompile_planned_entry(
            &plans,
            &entry,
            Some(unit_id),
            no_tidy_override,
            materialize,
            cancel,
        )
    }

    fn handle_decompile_class(
        &self,
        class_ref: &str,
        no_tidy_override: Option<bool>,
        materialize: bool,
        cancel: &AtomicBool,
    ) -> Result<Arc<MaterializedFile>, ProjectError> {
        if cancel.load(Ordering::Relaxed) {
            return Err(ProjectError::Cancelled);
        }
        let cid = self
            .level1
            .resolve_class(self.program, class_ref)
            .ok_or_else(|| {
                ProjectError::SymbolNotFound(format!("class `{class_ref}` not found"))
            })?;
        self.handle_decompile_unit_by_class(cid, no_tidy_override, materialize, cancel)
    }

    fn resolve_planned_entry_by_rel_path<'a>(
        &self,
        plans: &'a ProjectPlans,
        rel_path: &str,
    ) -> Option<&'a PlannedFileEntry> {
        if let Some(entry) = plans.file_paths.get_by_rel_path(rel_path) {
            return Some(entry);
        }
        // Fallback for Level-1 descriptor-derived paths (`pkg/TopClass.java|kt`):
        // strip extension and resolve the owning class/unit cleanly.
        let norm = rel_path.trim_start_matches('/');
        let stem = norm
            .strip_suffix(".java")
            .or_else(|| norm.strip_suffix(".kt"))?;
        if stem.is_empty() {
            return None;
        }
        let desc = format!("L{stem};");
        let cid = self.level1.resolve_class(self.program, &desc)?;
        let uid = plans.effective_plan.unit_of(cid)?;
        plans.file_paths.get_by_unit(uid)
    }

    fn handle_decompile_by_rel_path(
        &self,
        rel_path: &str,
        materialize: bool,
        cancel: &AtomicBool,
    ) -> Result<Arc<MaterializedFile>, ProjectError> {
        if cancel.load(Ordering::Relaxed) {
            return Err(ProjectError::Cancelled);
        }
        let _ = self.sync_sidecar_if_changed_inner();
        let _ = self.lease.refresh();
        let plans = self.ensure_planned_inner(cancel)?;
        let entry = self
            .resolve_planned_entry_by_rel_path(&plans, rel_path)
            .cloned()
            .ok_or_else(|| {
                ProjectError::SymbolNotFound(format!(
                    "relative path `{rel_path}` not found in project {}",
                    self.project_id
                ))
            })?;
        self.decompile_planned_entry(&plans, &entry, None, None, materialize, cancel)
    }

    /// Materializes `file` to `src/<rel_path>` if needed (checking both existence and whether the
    /// last recorded on-disk hash matches `file_hash`) and re-checks for mid-flight edits.
    fn maybe_materialize_checked(
        &self,
        plans: &ProjectPlans,
        active_snapshot: &ActiveEdits,
        file: &MaterializedFile,
        file_hash: &str,
    ) -> Result<(), ProjectError> {
        if file.rel_path.is_empty() {
            return Ok(());
        }
        let needs_write = {
            let cache = self
                .unit_cache
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            !cache.is_materialized_current(file.file_key, file_hash) || !file.abs_path.exists()
        };
        if !needs_write {
            return Ok(());
        }
        // Hold a shared read guard on `active_edits` while writing to `src/` so a concurrent
        // edit commit (`active_edits.write()`) cannot race with a stale background materialization.
        let edit_read_guard = self
            .active_edits
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if edit_read_guard.edits.revision != active_snapshot.edits.revision
            || edit_read_guard.alias_plan_revision != plans.alias_plan_revision
        {
            return Err(ProjectError::ContentModified);
        }
        let _ = self.cache.materialize_file(
            self.project_id.as_str(),
            &file.rel_path,
            file.text.as_bytes(),
        )?;
        self.unit_cache
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .record_materialized(file.file_key, file_hash.to_owned());
        Ok(())
    }

    fn decompile_planned_entry(
        &self,
        plans: &ProjectPlans,
        entry: &PlannedFileEntry,
        preferred_unit: Option<UnitId>,
        no_tidy_override: Option<bool>,
        materialize: bool,
        cancel: &AtomicBool,
    ) -> Result<Arc<MaterializedFile>, ProjectError> {
        self.decompile_planned_entry_inner(
            plans,
            entry,
            preferred_unit,
            no_tidy_override,
            materialize,
            true,
            cancel,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn decompile_planned_entry_inner(
        &self,
        plans: &ProjectPlans,
        entry: &PlannedFileEntry,
        preferred_unit: Option<UnitId>,
        no_tidy_override: Option<bool>,
        materialize: bool,
        populate_ram_cache: bool,
        cancel: &AtomicBool,
    ) -> Result<Arc<MaterializedFile>, ProjectError> {
        if cancel.load(Ordering::Relaxed) {
            return Err(ProjectError::Cancelled);
        }
        let active_snapshot = self.snapshot_active_edits();
        if plans.alias_plan_revision != active_snapshot.alias_plan_revision {
            return Err(ProjectError::ContentModified);
        }

        let use_cache = no_tidy_override.is_none_or(|nt| nt == self.spec.no_tidy);
        let file_hash = self.effective_file_hash(plans, &active_snapshot, entry);

        // Check in-memory file cache first (refreshing stale `src/` on disk if `materialize`).
        if use_cache {
            let hit = {
                let mut cache = self
                    .unit_cache
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                if let Some(file) = cache.get_file(entry.key, &file_hash) {
                    Some((file, file_hash.clone()))
                } else if let Some(pu) = preferred_unit {
                    plans
                        .file_paths
                        .get_split_entry(pu)
                        .and_then(|split_entry| {
                            let sh = self.effective_file_hash(plans, &active_snapshot, split_entry);
                            cache.get_file(split_entry.key, &sh).map(|f| (f, sh))
                        })
                } else {
                    None
                }
            };
            if let Some((file, hit_hash)) = hit {
                if materialize {
                    self.maybe_materialize_checked(plans, &active_snapshot, &file, &hit_hash)?;
                }
                return Ok(file);
            }
        }

        // Decompile / load every member unit of this file.
        let mut member_units: Vec<Arc<CachedUnit>> = Vec::with_capacity(entry.units.len());
        let mut member_from_disk: Vec<bool> = Vec::with_capacity(entry.units.len());
        let mut all_from_disk = !entry.units.is_empty();
        for &uid in &entry.units {
            let (cu, from_disk) =
                self.get_or_decompile_unit(plans, &active_snapshot, uid, no_tidy_override, cancel)?;
            all_from_disk &= from_disk;
            member_from_disk.push(from_disk);
            member_units.push(cu);
        }

        // Re-check for mid-flight edit invalidation before writing `src/` or updating RAM cache.
        self.check_revision_current(plans, &active_snapshot)?;

        if entry.is_kotlin && member_units.len() > 1 {
            if let Some(merged) = self.try_assemble_kotlin_group_materialized(
                entry,
                &member_units,
                active_snapshot.edits.revision,
                all_from_disk,
            ) {
                if materialize && use_cache {
                    self.maybe_materialize_checked(plans, &active_snapshot, &merged, &file_hash)?;
                }
                if use_cache && populate_ram_cache {
                    self.check_revision_current(plans, &active_snapshot)?;
                    self.unit_cache
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner)
                        .insert_file(entry.key, file_hash, Arc::clone(&merged));
                }
                return Ok(merged);
            }

            // Multi-unit Kotlin group could not merge: never write or cache under
            // `FileKey::Group` or `entry.rel_path`. Materialize and cache each split member
            // independently under its deterministic `FileKey::Unit(uid)` entry.
            let mut split_files: Vec<(UnitId, Arc<MaterializedFile>)> =
                Vec::with_capacity(member_units.len());
            for (cu, &from_disk) in member_units.iter().zip(member_from_disk.iter()) {
                let uid = UnitId(cu.unit_id);
                let fallback_entry;
                let split_entry = if let Some(se) = plans.file_paths.get_split_entry(uid) {
                    se
                } else {
                    let stem = entry
                        .rel_path
                        .strip_suffix(".kt")
                        .unwrap_or(&entry.rel_path);
                    let rel = crate::uri::sanitize_rel_path(&format!("{stem}$unit{}.kt", uid.0));
                    let abs = self.src_root.join(&rel);
                    let uri = path_to_uri(&abs);
                    fallback_entry = PlannedFileEntry {
                        key: FileKey::Unit(uid),
                        rel_path: rel,
                        abs_path: abs,
                        uri,
                        units: vec![uid],
                        is_kotlin: true,
                    };
                    &fallback_entry
                };
                let split_file = self.assemble_single_kotlin_materialized(
                    split_entry,
                    cu,
                    active_snapshot.edits.revision,
                    from_disk,
                );
                let split_hash = self.effective_file_hash(plans, &active_snapshot, split_entry);
                if materialize && use_cache {
                    self.maybe_materialize_checked(
                        plans,
                        &active_snapshot,
                        &split_file,
                        &split_hash,
                    )?;
                }
                if use_cache && populate_ram_cache {
                    self.check_revision_current(plans, &active_snapshot)?;
                    self.unit_cache
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner)
                        .insert_file(split_entry.key, split_hash, Arc::clone(&split_file));
                }
                split_files.push((uid, split_file));
            }

            let chosen = preferred_unit
                .and_then(|pu| {
                    split_files
                        .iter()
                        .find(|(uid, _)| *uid == pu)
                        .map(|(_, f)| Arc::clone(f))
                })
                .or_else(|| {
                    split_files
                        .iter()
                        .find(|(_, f)| !f.text.trim().is_empty())
                        .map(|(_, f)| Arc::clone(f))
                })
                .or_else(|| split_files.first().map(|(_, f)| Arc::clone(f)))
                .ok_or_else(|| ProjectError::Decompile("empty file unit list".to_owned()))?;
            return Ok(chosen);
        }

        let materialized = if entry.is_kotlin && member_units.len() == 1 {
            let Some(cu) = member_units.first() else {
                return Err(ProjectError::Decompile("empty file unit list".to_owned()));
            };
            self.assemble_single_kotlin_materialized(
                entry,
                cu,
                active_snapshot.edits.revision,
                all_from_disk,
            )
        } else {
            let Some(cu) = member_units.first() else {
                return Err(ProjectError::Decompile("empty file unit list".to_owned()));
            };
            let line_index = LineIndex::new(&cu.text);
            Arc::new(MaterializedFile {
                project_id: self.project_id.clone(),
                file_key: entry.key,
                rel_path: entry.rel_path.clone(),
                abs_path: entry.abs_path.clone(),
                uri: entry.uri.clone(),
                is_kotlin: entry.is_kotlin,
                units: entry.units.clone(),
                top_class: cu.top_class,
                text: cu.text.clone(),
                line_index,
                source_map: cu.source_map.clone(),
                nav: cu.nav.clone(),
                local_nav: cu.local_nav.clone(),
                methods: cu.methods.clone(),
                classes: cu.classes.clone(),
                verdicts: cu.verdicts.clone(),
                folds: cu.folds.clone(),
                edits_revision: active_snapshot.edits.revision,
                from_disk_cache: all_from_disk,
            })
        };

        // Never overwrite canonical `src/<rel_path>` when per-request `no_tidy_override` differs
        // from `spec.no_tidy` (`!use_cache`).
        if materialize && use_cache {
            self.maybe_materialize_checked(plans, &active_snapshot, &materialized, &file_hash)?;
        }

        if use_cache && populate_ram_cache {
            self.check_revision_current(plans, &active_snapshot)?;
            self.unit_cache
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .insert_file(entry.key, file_hash, Arc::clone(&materialized));
        }

        Ok(materialized)
    }

    fn assemble_single_kotlin_materialized(
        &self,
        entry: &PlannedFileEntry,
        cu: &CachedUnit,
        edits_revision: u64,
        from_disk_cache: bool,
    ) -> Arc<MaterializedFile> {
        if let Some(ref kparts) = cu.kotlin {
            let ko = kparts.to_output();
            let member = KotlinGroupMember {
                unit: UnitId(cu.unit_id),
                output: &ko,
                facade_simple: kparts.facade_simple.as_deref(),
            };
            let stem = kotlin_file_stem(&entry.rel_path);
            let assembled = assemble_kotlin_group(&[member], stem, true);
            let line_index = LineIndex::new(&assembled.text);
            let local_nav: Vec<CachedLocalNavSpan> = assembled
                .local_nav
                .unwrap_or_default()
                .iter()
                .map(CachedLocalNavSpan::from)
                .collect();
            let folds = resolve_fold_spans(&cu.folds, &assembled.source_map);
            return Arc::new(MaterializedFile {
                project_id: self.project_id.clone(),
                file_key: entry.key,
                rel_path: entry.rel_path.clone(),
                abs_path: entry.abs_path.clone(),
                uri: entry.uri.clone(),
                is_kotlin: true,
                units: entry.units.clone(),
                top_class: cu.top_class,
                text: assembled.text.into_boxed_str(),
                line_index,
                source_map: assembled.source_map,
                nav: assembled.nav.unwrap_or_default(),
                local_nav,
                methods: cu.methods.clone(),
                classes: cu.classes.clone(),
                verdicts: cu.verdicts.clone(),
                folds,
                edits_revision,
                from_disk_cache,
            });
        }
        let line_index = LineIndex::new(&cu.text);
        Arc::new(MaterializedFile {
            project_id: self.project_id.clone(),
            file_key: entry.key,
            rel_path: entry.rel_path.clone(),
            abs_path: entry.abs_path.clone(),
            uri: entry.uri.clone(),
            is_kotlin: true,
            units: entry.units.clone(),
            top_class: cu.top_class,
            text: cu.text.clone(),
            line_index,
            source_map: cu.source_map.clone(),
            nav: cu.nav.clone(),
            local_nav: cu.local_nav.clone(),
            methods: cu.methods.clone(),
            classes: cu.classes.clone(),
            verdicts: cu.verdicts.clone(),
            folds: cu.folds.clone(),
            edits_revision,
            from_disk_cache,
        })
    }

    fn try_assemble_kotlin_group_materialized(
        &self,
        entry: &PlannedFileEntry,
        member_units: &[Arc<CachedUnit>],
        edits_revision: u64,
        from_disk_cache: bool,
    ) -> Option<Arc<MaterializedFile>> {
        let mut owned_outputs = Vec::with_capacity(member_units.len());
        for cu in member_units {
            let kp = cu.kotlin.as_ref()?;
            owned_outputs.push((
                UnitId(cu.unit_id),
                kp.to_output(),
                kp.facade_simple.as_deref(),
            ));
        }

        let members: Vec<KotlinGroupMember<'_>> = owned_outputs
            .iter()
            .map(|(uid, ko, facade)| KotlinGroupMember {
                unit: *uid,
                output: ko,
                facade_simple: *facade,
            })
            .collect();

        if !can_merge_kotlin_group(&members) {
            return None;
        }

        let stem = kotlin_file_stem(&entry.rel_path);
        let assembled = assemble_kotlin_group(&members, stem, true);
        let line_index = LineIndex::new(&assembled.text);
        let local_nav: Vec<CachedLocalNavSpan> = assembled
            .local_nav
            .unwrap_or_default()
            .iter()
            .map(CachedLocalNavSpan::from)
            .collect();

        let mut methods = Vec::new();
        let mut classes = Vec::new();
        let mut verdicts = Vec::new();
        let mut raw_folds = Vec::new();
        for cu in member_units {
            methods.extend(cu.methods.iter().cloned());
            classes.extend(cu.classes.iter().cloned());
            verdicts.extend(cu.verdicts.iter().cloned());
            raw_folds.extend(cu.folds.iter().cloned());
        }
        let folds = resolve_fold_spans(&raw_folds, &assembled.source_map);
        let top_class = member_units.first().map_or(ClassId(0), |u| u.top_class);

        Some(Arc::new(MaterializedFile {
            project_id: self.project_id.clone(),
            file_key: entry.key,
            rel_path: entry.rel_path.clone(),
            abs_path: entry.abs_path.clone(),
            uri: entry.uri.clone(),
            is_kotlin: true,
            units: entry.units.clone(),
            top_class,
            text: assembled.text.into_boxed_str(),
            line_index,
            source_map: assembled.source_map,
            nav: assembled.nav.unwrap_or_default(),
            local_nav,
            methods,
            classes,
            verdicts,
            folds,
            edits_revision,
            from_disk_cache,
        }))
    }

    fn handle_decompile_method(
        &self,
        method_desc: &str,
        no_tidy_override: Option<bool>,
        materialize: bool,
        cancel: &AtomicBool,
    ) -> Result<MethodDecompileResult, ProjectError> {
        if cancel.load(Ordering::Relaxed) {
            return Err(ProjectError::Cancelled);
        }
        let symbols = self.program.symbols();
        let mid = symbols.lookup_method_desc(method_desc).ok_or_else(|| {
            ProjectError::SymbolNotFound(format!("method `{method_desc}` not found"))
        })?;
        let (cd, _) = self.program.method_def(mid).ok_or_else(|| {
            ProjectError::SymbolNotFound(format!("method `{method_desc}` is not defined in DEX"))
        })?;
        let file =
            self.handle_decompile_unit_by_class(cd.id, no_tidy_override, materialize, cancel)?;
        Ok(self.build_method_decompile_result(file, mid))
    }

    fn build_method_decompile_result(
        &self,
        file: Arc<MaterializedFile>,
        mid: MethodId,
    ) -> MethodDecompileResult {
        let symbols = self.program.symbols();
        let span = file
            .source_map
            .spans_of(SpanId::Method(mid))
            .max_by_key(|s| s.end.saturating_sub(s.start))
            .copied()
            .or_else(|| {
                let absorbed = file.source_map.absorber(MemberKey::Method(mid));
                let target_span_id = match absorbed {
                    MemberKey::Class(c) => SpanId::Class(c),
                    MemberKey::Field(f) => SpanId::Field(f),
                    MemberKey::Method(m) => SpanId::Method(m),
                };
                file.source_map
                    .spans_of(target_span_id)
                    .max_by_key(|s| s.end.saturating_sub(s.start))
                    .copied()
            });

        let report = file.methods.iter().find(|r| r.method == mid).cloned();
        let verdict = file.verdicts.iter().find(|v| v.method == mid).cloned();
        let folds: Vec<CachedFold> = file
            .folds
            .iter()
            .filter(|f| f.method == mid)
            .cloned()
            .collect();

        let (code, range) = if let Some(sp) = span {
            let slice =
                extract_span_with_leading_line(&file.text, &file.line_index, sp.start, sp.end);
            (slice, Some(file.line_index.range_to_lsp(sp.start, sp.end)))
        } else if let Some(ref rep) = report {
            if let Some(ref why) = rep.hidden {
                (format!("// method hidden by pass: {why}"), None)
            } else {
                (file.text.to_string(), None)
            }
        } else {
            (file.text.to_string(), None)
        };

        let (comment, offset_comments) = {
            let active = self
                .active_edits
                .read()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let uc = &active.user_comments;
            let comment = uc.method(mid).map(ToOwned::to_owned);
            let offset_comments = uc
                .offsets_for_method(mid)
                .map(|(cu, s)| (cu, s.to_owned()))
                .collect();
            (comment, offset_comments)
        };

        MethodDecompileResult {
            file,
            method_id: mid,
            descriptor: symbols.method_descriptor(mid).into(),
            code,
            range,
            report,
            verdict,
            folds,
            comment,
            offset_comments,
        }
    }

    // -----------------------------------------------------------------------
    // Disassembly (smali cached in `.dxs` & lifted SSA IR)
    // -----------------------------------------------------------------------

    fn get_or_disassemble_class_smali(
        &self,
        cid: ClassId,
    ) -> Result<Arc<CachedSmali>, ProjectError> {
        if let Some(hit) = self
            .smali_cache
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .get(cid)
        {
            return Ok(hit);
        }

        let disk_key = format!("c{}", cid.0);
        if let Ok(Some(from_disk)) = self.cache.read_smali(self.project_id.as_str(), &disk_key) {
            let arc = Arc::new(from_disk);
            self.smali_cache
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .insert(cid, Arc::clone(&arc));
            return Ok(arc);
        }

        let def = self
            .program
            .get_class_by_id(cid)
            .ok_or_else(|| ProjectError::SymbolNotFound(format!("class {cid:?} not defined")))?;
        let dex = self
            .program
            .get_dex(def.dex)
            .ok_or_else(|| ProjectError::Model("class DEX file not loaded".to_owned()))?;

        let mut printer =
            dexrs_smali::Printer::new(dex, dexrs_smali::Options::new().with_offsets(true));
        let mut text = String::new();
        printer
            .write_class(def.def_idx, &mut text)
            .map_err(|e| ProjectError::Decompile(format!("smali: {e}")))?;

        let method_spans = index_smali_method_spans(self.program, def, &text);
        let cached = CachedSmali {
            class_id: cid,
            text: text.into_boxed_str(),
            method_spans,
        };
        let _ = self
            .cache
            .write_smali(self.project_id.as_str(), &disk_key, &cached);

        let arc = Arc::new(cached);
        self.smali_cache
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .insert(cid, Arc::clone(&arc));
        Ok(arc)
    }

    fn handle_disassemble_class(&self, class_ref: &str) -> Result<DisasmResult, ProjectError> {
        let cid = self
            .level1
            .resolve_class(self.program, class_ref)
            .ok_or_else(|| {
                ProjectError::SymbolNotFound(format!("class `{class_ref}` not found"))
            })?;
        let def = self.program.get_class_by_id(cid).ok_or_else(|| {
            ProjectError::SymbolNotFound(format!("class `{class_ref}` has no definition"))
        })?;
        let smali = self.get_or_disassemble_class_smali(cid)?;
        Ok(DisasmResult {
            format: DisasmFormat::Smali,
            text: smali.text.to_string(),
            class_id: cid,
            method_id: None,
            descriptor: self.program.symbols().type_desc(def.ty).into(),
        })
    }

    fn handle_disassemble_method(
        &self,
        method_desc: &str,
        format: DisasmFormat,
    ) -> Result<DisasmResult, ProjectError> {
        let symbols = self.program.symbols();
        let mid = symbols.lookup_method_desc(method_desc).ok_or_else(|| {
            ProjectError::SymbolNotFound(format!("method `{method_desc}` not found"))
        })?;
        let (cd, m_idx) = self.program.method_def(mid).ok_or_else(|| {
            ProjectError::SymbolNotFound(format!("method `{method_desc}` is not defined in DEX"))
        })?;

        match format {
            DisasmFormat::Smali => {
                if let Ok(smali) = self.get_or_disassemble_class_smali(cd.id) {
                    if let Some(&(_, start, end)) =
                        smali.method_spans.iter().find(|&&(m, _, _)| m == mid)
                    {
                        if let Some(slice) = smali.text.get(start as usize..end as usize) {
                            return Ok(DisasmResult {
                                format: DisasmFormat::Smali,
                                text: slice.to_owned(),
                                class_id: cd.id,
                                method_id: Some(mid),
                                descriptor: symbols.method_descriptor(mid).into(),
                            });
                        }
                    }
                }
                let dex = self
                    .program
                    .get_dex(cd.dex)
                    .ok_or_else(|| ProjectError::Model("method DEX file not loaded".to_owned()))?;
                let mdef = cd
                    .methods
                    .get(m_idx)
                    .ok_or_else(|| ProjectError::Model("method index out of bounds".to_owned()))?;
                let mut printer =
                    dexrs_smali::Printer::new(dex, dexrs_smali::Options::new().with_offsets(true));
                let mut out = String::new();
                printer
                    .write_method(cd.def_idx, mdef.idx, &mut out)
                    .map_err(|e| ProjectError::Decompile(format!("smali: {e}")))?;
                Ok(DisasmResult {
                    format: DisasmFormat::Smali,
                    text: out,
                    class_id: cd.id,
                    method_id: Some(mid),
                    descriptor: symbols.method_descriptor(mid).into(),
                })
            }
            DisasmFormat::Ir => {
                let mut fuel = Fuel::new(self.base_opts.budgets.lift);
                let ir = dexrs_lift::lift_method(self.program, mid, &mut fuel)
                    .map_err(|e| ProjectError::Decompile(format!("lift failed: {e}")))?;
                let text = dexrs_ir::print(&ir, symbols);
                Ok(DisasmResult {
                    format: DisasmFormat::Ir,
                    text,
                    class_id: cd.id,
                    method_id: Some(mid),
                    descriptor: symbols.method_descriptor(mid).into(),
                })
            }
        }
    }

    // -----------------------------------------------------------------------
    // User edits (rename / comment) & cross-process sidecar sync
    // -----------------------------------------------------------------------

    fn override_group_touches_external(&self, mid: MethodId) -> bool {
        let closure = self.level1.override_closure(self.program, mid);
        for m in closure {
            let Some((c_def, idx)) = self.program.method_def(m) else {
                return true;
            };
            for ov in self.program.overridden_by(m) {
                match ov {
                    Overridden::Framework { .. } => return true,
                    Overridden::Method(parent) => {
                        if self.program.method_def(parent).is_none() {
                            return true;
                        }
                    }
                }
            }
            if c_def
                .methods
                .get(idx)
                .is_some_and(|d| is_overridable_method(d.access))
                && has_unknown_ancestor(self.program, c_def.ty)
            {
                return true;
            }
        }
        false
    }

    fn handle_apply_rename(
        &self,
        kind: RenameKind,
        target: &str,
        new_name: &str,
    ) -> Result<EditResult, ProjectError> {
        let is_kotlin = self.spec.target == OutputTarget::Kotlin;
        let is_type = kind == RenameKind::Class;
        if !new_name.is_empty() {
            validate_identifier(new_name)?;
            if !is_valid_user_identifier(new_name, is_type, is_kotlin) {
                return Err(ProjectError::InvalidRename(format!(
                    "`{new_name}` is not a valid identifier for target {:?}",
                    self.spec.target
                )));
            }
        }

        let canonical_target = self.validate_and_normalize_rename_target(kind, target)?;
        let delta = EditDelta::Rename {
            kind,
            target: canonical_target,
            new_name: new_name.to_owned(),
        };
        self.apply_sidecar_delta(&delta)
    }

    fn validate_and_normalize_rename_target(
        &self,
        kind: RenameKind,
        target: &str,
    ) -> Result<String, ProjectError> {
        let target_unescaped =
            crate::eval_json::unescape_java_unicode(target).map_err(ProjectError::InvalidInput)?;
        let target = target_unescaped.as_str();
        let symbols = self.program.symbols();
        match kind {
            RenameKind::Class => {
                let cid = self
                    .level1
                    .resolve_class(self.program, target)
                    .ok_or_else(|| {
                        ProjectError::SymbolNotFound(format!("defined class `{target}` not found"))
                    })?;
                let ty = self
                    .program
                    .get_class_by_id(cid)
                    .map(|d| d.ty)
                    .ok_or_else(|| ProjectError::SymbolNotFound(target.to_owned()))?;
                Ok(symbols.type_desc(ty).to_owned())
            }
            RenameKind::Field => {
                let fid = resolve_field_descriptor(self.program, target).ok_or_else(|| {
                    ProjectError::SymbolNotFound(format!("field `{target}` not found"))
                })?;
                if self.program.field_def(fid).is_none() {
                    return Err(ProjectError::InvalidRename(format!(
                        "cannot rename external/framework field `{target}`"
                    )));
                }
                Ok(symbols.field_descriptor(fid))
            }
            RenameKind::Method => {
                let mid = symbols.lookup_method_desc(target).ok_or_else(|| {
                    ProjectError::SymbolNotFound(format!("method `{target}` not found"))
                })?;
                if self.program.method_def(mid).is_none() {
                    return Err(ProjectError::InvalidRename(format!(
                        "cannot rename external/framework method `{target}`"
                    )));
                }
                let orig = symbols
                    .get_method(mid)
                    .and_then(|m| symbols.get_string(m.name))
                    .unwrap_or("");
                if orig == "<init>" || orig == "<clinit>" {
                    return Err(ProjectError::InvalidRename(
                        "constructors and class initializers cannot be renamed".to_owned(),
                    ));
                }
                if self.override_group_touches_external(mid) {
                    return Err(ProjectError::InvalidRename(format!(
                        "cannot rename `{target}`: override group contains a framework or external method"
                    )));
                }
                Ok(symbols.method_descriptor(mid))
            }
            RenameKind::Local => {
                let (method_desc, suffix) = target.rsplit_once('#').ok_or_else(|| {
                    ProjectError::InvalidInput(format!(
                        "local target `{target}` must be `<method>#param:<k>`, `<method>#def:@0x<hex>`, or `<method>#local:<idx>`"
                    ))
                })?;
                let mid = symbols.lookup_method_desc(method_desc).ok_or_else(|| {
                    ProjectError::SymbolNotFound(format!("method `{method_desc}` not found"))
                })?;
                if self.program.method_def(mid).is_none() {
                    return Err(ProjectError::InvalidRename(format!(
                        "cannot rename local in external method `{method_desc}`"
                    )));
                }
                let canonical_suffix = if let Some(rest) = suffix.strip_prefix("param:") {
                    let idx = rest.parse::<u16>().map_err(|_| {
                        ProjectError::InvalidInput(format!("invalid local key suffix `#{suffix}`"))
                    })?;
                    format!("param:{idx}")
                } else if let Some(rest) = suffix.strip_prefix("def:") {
                    let cu = parse_code_unit_str(rest).ok_or_else(|| {
                        ProjectError::InvalidInput(format!("invalid local key suffix `#{suffix}`"))
                    })?;
                    format!("def:@0x{:04x}", cu.0)
                } else if let Some(rest) = suffix.strip_prefix("local:") {
                    let idx = rest.parse::<u32>().map_err(|_| {
                        ProjectError::InvalidInput(format!("invalid local key suffix `#{suffix}`"))
                    })?;
                    format!("local:{idx}")
                } else {
                    return Err(ProjectError::InvalidInput(format!(
                        "invalid local key suffix `#{suffix}`"
                    )));
                };
                Ok(format!(
                    "{}#{canonical_suffix}",
                    symbols.method_descriptor(mid)
                ))
            }
        }
    }

    fn handle_apply_comment(
        &self,
        kind: CommentKind,
        target: &str,
        text: &str,
    ) -> Result<EditResult, ProjectError> {
        if !text.is_empty() {
            let _ = sanitize_comment(text)?;
        }
        let canonical_target = self.validate_and_normalize_comment_target(kind, target)?;
        let delta = EditDelta::SetComment {
            kind,
            target: canonical_target,
            text: text.to_owned(),
        };
        self.apply_sidecar_delta(&delta)
    }

    fn validate_and_normalize_comment_target(
        &self,
        kind: CommentKind,
        target: &str,
    ) -> Result<String, ProjectError> {
        let symbols = self.program.symbols();
        match kind {
            CommentKind::Class => {
                let cid = self
                    .level1
                    .resolve_class(self.program, target)
                    .ok_or_else(|| {
                        ProjectError::SymbolNotFound(format!("class `{target}` not found"))
                    })?;
                let ty = self
                    .program
                    .get_class_by_id(cid)
                    .map(|d| d.ty)
                    .ok_or_else(|| ProjectError::SymbolNotFound(target.to_owned()))?;
                Ok(symbols.type_desc(ty).to_owned())
            }
            CommentKind::Field => {
                let fid = resolve_field_descriptor(self.program, target).ok_or_else(|| {
                    ProjectError::SymbolNotFound(format!("field `{target}` not found"))
                })?;
                if self.program.field_def(fid).is_none() {
                    return Err(ProjectError::SymbolNotFound(format!(
                        "field `{target}` is not defined in DEX"
                    )));
                }
                Ok(symbols.field_descriptor(fid))
            }
            CommentKind::Method => {
                let mid = symbols.lookup_method_desc(target).ok_or_else(|| {
                    ProjectError::SymbolNotFound(format!("method `{target}` not found"))
                })?;
                if self.program.method_def(mid).is_none() {
                    return Err(ProjectError::SymbolNotFound(format!(
                        "method `{target}` is not defined in DEX"
                    )));
                }
                Ok(symbols.method_descriptor(mid))
            }
            CommentKind::Offset => {
                let (method_desc, off_str) = target.rsplit_once('@').ok_or_else(|| {
                    ProjectError::InvalidInput(format!(
                        "offset comment target `{target}` must be `<method>@0x<hex>`"
                    ))
                })?;
                let mid = symbols.lookup_method_desc(method_desc).ok_or_else(|| {
                    ProjectError::SymbolNotFound(format!("method `{method_desc}` not found"))
                })?;
                if self.program.method_def(mid).is_none() {
                    return Err(ProjectError::SymbolNotFound(format!(
                        "method `{method_desc}` is not defined in DEX"
                    )));
                }
                let cu = parse_code_unit_str(off_str).ok_or_else(|| {
                    ProjectError::InvalidInput(format!("invalid code-unit offset `{off_str}`"))
                })?;
                Ok(format!("{}@0x{:04x}", symbols.method_descriptor(mid), cu.0))
            }
        }
    }

    fn apply_sidecar_delta(&self, delta: &EditDelta) -> Result<EditResult, ProjectError> {
        // Serialize sidecar mutations and active_edits/plan_state transitions under
        // `edit_commit_lock` so an older revision can never overwrite a newer one.
        let _commit_guard = self
            .edit_commit_lock
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let (old_edits, new_edits, active_path) = {
            let mut store = self
                .sidecar
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let old = store.edits().clone();
            let updated = store.mutate(delta)?.clone();
            let path = store.active_path().to_path_buf();
            (old, updated, path)
        };
        let diff = old_edits.diff(&new_edits);
        let changed = !diff.is_empty() || old_edits.revision != new_edits.revision;
        Ok(self.commit_edits_transition_locked(&old_edits, new_edits, active_path, &diff, changed))
    }

    fn sync_sidecar_if_changed_inner(&self) -> Result<Option<EditResult>, ProjectError> {
        let _commit_guard = self
            .edit_commit_lock
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let (maybe_reload, active_path) = {
            let mut store = self
                .sidecar
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let old = store.edits().clone();
            let reload = store
                .reload_if_changed()?
                .map(|diff| (old, store.edits().clone(), diff));
            let path = store.active_path().to_path_buf();
            (reload, path)
        };
        let Some((old_edits, new_edits, diff)) = maybe_reload else {
            // Refresh the cached fast-lane stat stamp even on a no-op reload so future fast-lane
            // queries do not keep scheduling background syncs on mtime-only touches.
            let stamp = SidecarStatStamp::of(&active_path);
            let mut active = self
                .active_edits
                .write()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            active.project_file = active_path;
            active.sidecar_stamp = stamp;
            return Ok(None);
        };
        let changed = !diff.is_empty() || old_edits.revision != new_edits.revision;
        Ok(Some(self.commit_edits_transition_locked(
            &old_edits,
            new_edits,
            active_path,
            &diff,
            changed,
        )))
    }

    fn commit_edits_transition_locked(
        &self,
        _old_edits: &ProjectEdits,
        new_edits: ProjectEdits,
        active_path: PathBuf,
        diff: &EditsDiff,
        changed: bool,
    ) -> EditResult {
        let revision = new_edits.revision;
        let filters_changed = diff.filters_changed;
        let has_alias_changes = !diff.renamed_classes.is_empty()
            || !diff.renamed_fields.is_empty()
            || !diff.renamed_methods.is_empty();
        let new_renames = Arc::new(build_user_renames(self.program, &new_edits));
        let new_comments = Arc::new(build_user_comments(self.program, &new_edits));
        let new_stamp = SidecarStatStamp::of(&active_path);
        let recompiled_filter = filters_changed.then(|| {
            let app_pkg = self
                .apk_ctx
                .manifest
                .as_ref()
                .map(|m| m.package.as_ref())
                .filter(|p| !p.is_empty());
            let compiled =
                Arc::new(CompiledFilter::compile(&new_edits.filters, app_pkg).unwrap_or_default());
            let allowed = Arc::new(self.level1.build_allowed_bitset(&compiled));
            (compiled, allowed)
        });

        let alias_plan_revision = {
            let mut active = self
                .active_edits
                .write()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            active.edits = new_edits;
            if has_alias_changes {
                active.alias_plan_revision = active.alias_plan_revision.saturating_add(1);
            }
            active.user_renames = Arc::clone(&new_renames);
            active.user_comments = Arc::clone(&new_comments);
            if let Some((compiled, allowed)) = recompiled_filter {
                active.compiled_filter = compiled;
                active.allowed_classes = allowed;
            }
            active.project_file = active_path;
            active.sidecar_stamp = new_stamp;
            active.alias_plan_revision
        };
        if changed {
            self.export_progress.invalidate();
        }

        let Some(old_plans) = self.current_plans() else {
            let result = EditResult {
                revision,
                changed,
                filters_changed,
                affected_files: Vec::new(),
                open_refresh_paths: Vec::new(),
            };
            self.record_recent_edit(&result);
            return result;
        };

        // Only trigger `replan_aliases` when plan-level symbol renames changed (or when the plan
        // lags `alias_plan_revision`); comments and local variable renames skip replanning.
        let need_replan = has_alias_changes || old_plans.alias_plan_revision != alias_plan_revision;

        let (new_effective, new_diff_from_base) = if need_replan && new_renames.has_plan_renames() {
            let hooks = self.hook_session.hooks();
            replan_effective_plan(
                self.program,
                self.level1,
                &old_plans.base_plan,
                &old_plans.plan_shell,
                &self.base_opts,
                &new_renames,
                &hooks,
            )
        } else if need_replan {
            (
                Arc::clone(&old_plans.base_plan),
                Arc::new(ChangedAliasSymbols::default()),
            )
        } else {
            (
                Arc::clone(&old_plans.effective_plan),
                Arc::clone(&old_plans.diff_from_base),
            )
        };

        let affected_units = collect_affected_units(
            self.program,
            self.level1,
            &old_plans.effective_plan,
            &new_effective,
            &old_plans.diff_from_base,
            &new_diff_from_base,
            diff,
        );

        let new_alias_hashes = if need_replan {
            Arc::new(compute_effective_alias_hashes(
                self.program,
                self.level1,
                &old_plans.base_plan,
                &new_effective,
                &new_diff_from_base,
            ))
        } else {
            Arc::clone(&old_plans.alias_hashes)
        };

        let new_plans = Arc::new(ProjectPlans {
            base_plan: Arc::clone(&old_plans.base_plan),
            plan_shell: old_plans.plan_shell.clone(),
            effective_plan: new_effective,
            file_paths: Arc::clone(&old_plans.file_paths),
            decrypted_strings: Arc::clone(&old_plans.decrypted_strings),
            alias_hashes: new_alias_hashes,
            diff_from_base: new_diff_from_base,
            plan_revision: revision,
            alias_plan_revision,
        });

        {
            let mut state = self
                .plan_state
                .write()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if matches!(*state, PlanState::Ready(_)) {
                *state = PlanState::Ready(Arc::clone(&new_plans));
            }
        }

        // Map affected UnitIds -> FileKeys (including any split Kotlin unit files) and evict ONLY
        // affected files, materialized-hash markers, and units from RAM cache.
        let mut affected_file_keys: BTreeSet<FileKey> = BTreeSet::new();
        let mut affected_files: Vec<AffectedFile> = Vec::new();
        let mut open_refresh_paths: Vec<PathBuf> = Vec::new();
        for &uid in &affected_units {
            if let Some(entry) = new_plans.file_paths.get_by_unit(uid) {
                if affected_file_keys.insert(entry.key) {
                    if entry.abs_path.exists() {
                        open_refresh_paths.push(entry.abs_path.clone());
                    }
                    affected_files.push(AffectedFile {
                        file_key: entry.key,
                        rel_path: entry.rel_path.clone(),
                        abs_path: entry.abs_path.clone(),
                        uri: entry.uri.clone(),
                    });
                }
            }
            if let Some(split_entry) = new_plans.file_paths.get_split_entry(uid) {
                if split_entry.abs_path.exists() {
                    open_refresh_paths.push(split_entry.abs_path.clone());
                }
            }
        }
        let keys_vec: Vec<FileKey> = affected_file_keys.into_iter().collect();
        self.unit_cache
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .evict_affected(&keys_vec, &affected_units);

        let result = EditResult {
            revision,
            changed,
            filters_changed,
            affected_files,
            open_refresh_paths,
        };
        self.record_recent_edit(&result);
        result
    }

    fn record_recent_edit(&self, edit: &EditResult) {
        const MAX_RECENT_EDITS: usize = 32;
        if !edit.changed {
            return;
        }
        let mut ring = self
            .recent_edits
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        ring.push_back(edit.clone());
        while ring.len() > MAX_RECENT_EDITS {
            let _ = ring.pop_front();
        }
    }

    fn handle_poll_edits_since(
        &self,
        last_seen_revision: Option<u64>,
        cancel: &AtomicBool,
    ) -> Result<(u64, Vec<EditResult>), ProjectError> {
        if cancel.load(Ordering::Relaxed) || self.shutdown.load(Ordering::Relaxed) {
            return Err(ProjectError::Cancelled);
        }
        // Check disk for external sidecar changes first; any discovered change is recorded into
        // `recent_edits` by `commit_edits_transition_locked`.
        let synced = self.sync_sidecar_if_changed_inner()?;
        let current_rev = self
            .active_edits
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .edits
            .revision;

        let edits = match last_seen_revision {
            Some(prev) => {
                let ring = self
                    .recent_edits
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                let mut newer: Vec<EditResult> = ring
                    .iter()
                    .filter(|e| e.revision > prev && e.changed)
                    .cloned()
                    .collect();
                if newer.is_empty() {
                    if let Some(s) = synced {
                        if s.changed && s.revision > prev {
                            newer.push(s);
                        }
                    }
                }
                newer
            }
            None => synced.into_iter().filter(|s| s.changed).collect(),
        };
        Ok((current_rev, edits))
    }

    // -----------------------------------------------------------------------
    // D6: Package filters, constants, call search, call paths, mappings, buffer overrides
    // -----------------------------------------------------------------------

    fn app_package(&self) -> Option<&str> {
        self.apk_ctx
            .manifest
            .as_ref()
            .map(|m| m.package.as_ref())
            .filter(|p| !p.is_empty())
    }

    fn current_compiled_filter(&self) -> Arc<CompiledFilter> {
        let active = self
            .active_edits
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        Arc::clone(&active.compiled_filter)
    }

    fn current_allowed_bitset(&self) -> Arc<AllowedClassBitSet> {
        let active = self
            .active_edits
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        Arc::clone(&active.allowed_classes)
    }

    fn current_filter_and_bitset(&self) -> (Arc<CompiledFilter>, Arc<AllowedClassBitSet>) {
        let active = self
            .active_edits
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        (
            Arc::clone(&active.compiled_filter),
            Arc::clone(&active.allowed_classes),
        )
    }

    fn build_filter_state(&self) -> FilterState {
        let active = self
            .active_edits
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        FilterState {
            config: active.edits.filters.clone(),
            app_package: self.app_package().map(ToOwned::to_owned),
            mode: active.compiled_filter.mode(),
            stats: active.allowed_classes.stats(),
            revision: active.edits.revision,
        }
    }

    fn handle_set_filters(&self, mut config: FilterConfig) -> Result<FilterState, ProjectError> {
        config.normalize();
        config
            .validate()
            .map_err(|e| ProjectError::InvalidInput(e.to_string()))?;
        let _ = self.apply_sidecar_delta(&EditDelta::SetFilters(config))?;
        Ok(self.build_filter_state())
    }

    fn handle_toggle_filter_preset(
        &self,
        preset_id: &str,
    ) -> Result<(FilterState, bool), ProjectError> {
        let _ = self
            .apply_sidecar_delta(&EditDelta::ToggleFilterPreset(preset_id.to_owned()))
            .map_err(|e| match e {
                ProjectError::Edits(EditsError::InvalidFilter(msg)) => {
                    ProjectError::InvalidInput(msg)
                }
                other => other,
            })?;
        let state = self.build_filter_state();
        let active_now = state.config.active_presets.iter().any(|p| p == preset_id);
        Ok((state, active_now))
    }

    fn handle_add_exclude_package(
        &self,
        package: &str,
        exact_only: bool,
    ) -> Result<FilterState, ProjectError> {
        let trimmed = package.trim().trim_matches('.');
        if trimmed.is_empty() {
            return Err(ProjectError::InvalidInput(
                "package name to exclude cannot be empty".to_owned(),
            ));
        }
        let _ = self
            .apply_sidecar_delta(&EditDelta::AddExcludePackage {
                package: trimmed.to_owned(),
                exact_only,
            })
            .map_err(|e| match e {
                ProjectError::Edits(EditsError::InvalidFilter(msg)) => {
                    ProjectError::InvalidInput(msg)
                }
                other => other,
            })?;
        Ok(self.build_filter_state())
    }

    fn handle_search_constants(
        &self,
        query: &ConstantQuery,
        ignore_filters: bool,
        limit: usize,
        cursor: Option<&str>,
        cancel: &AtomicBool,
    ) -> Result<ConstantSearchResult, ProjectError> {
        if cancel.load(Ordering::Relaxed) || self.shutdown.load(Ordering::Relaxed) {
            return Err(ProjectError::Cancelled);
        }
        let idx = self.constant_index.get_or_init(|| {
            let built = ConstantIndex::build(self.program);
            self.constant_index_ready.store(true, Ordering::Release);
            built
        });
        if cancel.load(Ordering::Relaxed) || self.shutdown.load(Ordering::Relaxed) {
            return Err(ProjectError::Cancelled);
        }
        let allowed_arc = (!ignore_filters).then(|| self.current_allowed_bitset());
        let active_allow = allowed_arc.as_deref().filter(|b| !b.is_unfiltered());
        let pred_fn = |cid: ClassId| active_allow.is_none_or(|b| b.allows(cid.index()));
        let pred_opt: Option<&dyn Fn(ClassId) -> bool> = active_allow.map(|_| &pred_fn as _);
        Ok(idx.search(self.program, query, pred_opt, limit, cursor))
    }

    fn handle_find_calls(
        &self,
        query: &CallQuery,
        ignore_filters: bool,
        limit: usize,
        cursor: Option<&str>,
        cancel: &AtomicBool,
    ) -> Result<FindCallsResult, ProjectError> {
        if cancel.load(Ordering::Relaxed) {
            return Err(ProjectError::Cancelled);
        }
        let allowed_arc = (!ignore_filters).then(|| self.current_allowed_bitset());
        let active_allow = allowed_arc.as_deref().filter(|b| !b.is_unfiltered());
        let pred_fn = |cid: ClassId| active_allow.is_none_or(|b| b.allows(cid.index()));
        let pred_opt: Option<&dyn Fn(ClassId) -> bool> = active_allow.map(|_| &pred_fn as _);
        let res = run_find_calls(self.program, query, pred_opt, limit, cursor, cancel);
        if res.cancelled {
            return Err(ProjectError::Cancelled);
        }
        Ok(res)
    }

    fn resolve_call_path_endpoints(
        &self,
        specs: &[String],
        cancel: &AtomicBool,
    ) -> Result<Vec<MethodId>, ProjectError> {
        const MAX_CALL_PATH_ENDPOINTS: usize = 256;
        if specs.len() > MAX_CALL_PATH_ENDPOINTS {
            return Err(ProjectError::InvalidInput(format!(
                "too many call-path endpoints ({} > max {MAX_CALL_PATH_ENDPOINTS})",
                specs.len()
            )));
        }
        let symbols = self.program.symbols();
        let mut out = Vec::new();
        for raw in specs {
            if cancel.load(Ordering::Relaxed) || self.shutdown.load(Ordering::Relaxed) {
                return Err(ProjectError::Cancelled);
            }
            let s = raw.trim();
            if s.is_empty() {
                continue;
            }
            if let Some(mid) = symbols.lookup_method_desc(s) {
                out.push(mid);
                continue;
            }
            // Accept defined class descriptor / dotted class name -> all defined methods.
            if let Some(cid) = self.level1.resolve_class(self.program, s) {
                if let Some(def) = self.program.get_class_by_id(cid) {
                    out.extend(def.methods.iter().map(|m| m.id));
                    continue;
                }
            }
            // Accept external/framework class descriptor or dotted name -> all interned methods.
            if !s.contains("->") {
                if let Some(ty) = self.level1.resolve_type(self.program, s) {
                    let mut matched = false;
                    for (idx, mid) in symbols.method_ids().enumerate() {
                        if idx.trailing_zeros() >= 10 && cancel.load(Ordering::Relaxed) {
                            return Err(ProjectError::Cancelled);
                        }
                        if symbols.method(mid).class == ty {
                            out.push(mid);
                            matched = true;
                        }
                    }
                    if matched {
                        continue;
                    }
                }
            }
            // Accept `ClassRef->methodName` (without prototype) -> all overloads on that class.
            if let Some((cls_part, meth_name)) = s.split_once("->") {
                if let Some(ty) = self.level1.resolve_type(self.program, cls_part) {
                    let mut matched = false;
                    for (idx, mid) in symbols.method_ids().enumerate() {
                        if idx.trailing_zeros() >= 10 && cancel.load(Ordering::Relaxed) {
                            return Err(ProjectError::Cancelled);
                        }
                        let msym = symbols.method(mid);
                        if msym.class == ty && symbols.string(msym.name) == meth_name {
                            out.push(mid);
                            matched = true;
                        }
                    }
                    if matched {
                        continue;
                    }
                }
            }
            return Err(ProjectError::SymbolNotFound(format!(
                "call-path endpoint `{s}` not found (expected method descriptor `Lpkg/Cls;->m(I)V`, `Lpkg/Cls;->m`, or class name)"
            )));
        }
        out.sort_unstable();
        out.dedup();
        if out.is_empty() {
            return Err(ProjectError::InvalidInput(
                "at least one valid source and target endpoint is required".to_owned(),
            ));
        }
        Ok(out)
    }

    fn handle_find_call_path(
        &self,
        from: &[String],
        to: &[String],
        opts: &CallPathOptions,
        ignore_filters: bool,
        cancel: &AtomicBool,
    ) -> Result<CallPathResult, ProjectError> {
        if cancel.load(Ordering::Relaxed) {
            return Err(ProjectError::Cancelled);
        }
        let sources = self.resolve_call_path_endpoints(from, cancel)?;
        let targets = self.resolve_call_path_endpoints(to, cancel)?;
        let allowed_arc = (!ignore_filters).then(|| self.current_allowed_bitset());
        let active_allow = allowed_arc.as_deref().filter(|b| !b.is_unfiltered());
        let pred_fn = |cid: ClassId| active_allow.is_none_or(|b| b.allows(cid.index()));
        let pred_opt: Option<&dyn Fn(ClassId) -> bool> = active_allow.map(|_| &pred_fn as _);
        let res = run_find_call_path(
            self.level1,
            self.program,
            &sources,
            &targets,
            pred_opt,
            opts,
            cancel,
        );
        if res.cancelled {
            return Err(ProjectError::Cancelled);
        }
        Ok(res)
    }

    fn handle_import_mappings(
        &self,
        text: &str,
        opts: &MappingImportOptions,
    ) -> Result<MappingImportOutcome, ProjectError> {
        if text.len() > opts.max_bytes {
            return Err(ProjectError::InvalidInput(format!(
                "mapping input is {} bytes (limit is {} bytes)",
                text.len(),
                opts.max_bytes
            )));
        }
        let is_kotlin = self.spec.target == OutputTarget::Kotlin;
        let _commit_guard = self
            .edit_commit_lock
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);

        let (old_edits, new_edits, active_path, report) = {
            let mut store = self
                .sidecar
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let _ = store.reload_if_changed()?;
            let old = store.edits().clone();
            let mut probe_renames = old.renames.clone();
            let before = probe_renames.clone();

            let mut report =
                run_import_mappings(text, &mut probe_renames, Some(self.program), opts)
                    .map_err(|e| ProjectError::InvalidInput(e.to_string()))?;

            // Enforce target-specific identifier validity and forbid renaming methods whose
            // override group touches an external/framework declaration.
            let mut delta_classes = BTreeMap::new();
            for (k, v) in &probe_renames.classes {
                if before.classes.get(k) != Some(v) {
                    if !is_valid_user_identifier(v, true, is_kotlin) {
                        if !opts.skip_invalid {
                            return Err(ProjectError::InvalidInput(format!(
                                "invalid class rename identifier `{v}` for `{k}`"
                            )));
                        }
                        report.classes_applied = report.classes_applied.saturating_sub(1);
                        report.skipped_invalid = report.skipped_invalid.saturating_add(1);
                        continue;
                    }
                    delta_classes.insert(k.clone(), v.clone());
                }
            }
            let mut delta_fields = BTreeMap::new();
            for (k, v) in &probe_renames.fields {
                if before.fields.get(k) != Some(v) {
                    if !is_valid_user_identifier(v, false, is_kotlin) {
                        if !opts.skip_invalid {
                            return Err(ProjectError::InvalidInput(format!(
                                "invalid field rename identifier `{v}` for `{k}`"
                            )));
                        }
                        report.fields_applied = report.fields_applied.saturating_sub(1);
                        report.skipped_invalid = report.skipped_invalid.saturating_add(1);
                        continue;
                    }
                    delta_fields.insert(k.clone(), v.clone());
                }
            }
            let symbols = self.program.symbols();
            let mut delta_methods = BTreeMap::new();
            for (k, v) in &probe_renames.methods {
                if before.methods.get(k) != Some(v) {
                    let external_override = symbols
                        .lookup_method_desc(k)
                        .is_some_and(|mid| self.override_group_touches_external(mid));
                    if external_override || !is_valid_user_identifier(v, false, is_kotlin) {
                        if !opts.skip_invalid {
                            return Err(ProjectError::InvalidInput(if external_override {
                                format!(
                                    "cannot rename `{k}` because its override hierarchy includes an external framework method"
                                )
                            } else {
                                format!("invalid method rename identifier `{v}` for `{k}`")
                            }));
                        }
                        report.methods_applied = report.methods_applied.saturating_sub(1);
                        report.skipped_invalid = report.skipped_invalid.saturating_add(1);
                        continue;
                    }
                    delta_methods.insert(k.clone(), v.clone());
                }
            }

            let delta = EditDelta::ImportRenames {
                classes: delta_classes,
                fields: delta_fields,
                methods: delta_methods,
                overwrite: opts.overwrite,
            };
            let updated = store.mutate(&delta)?.clone();
            let path = store.active_path().to_path_buf();
            (old, updated, path, report)
        };

        let diff = old_edits.diff(&new_edits);
        let changed = !diff.is_empty() || old_edits.revision != new_edits.revision;
        let edit =
            self.commit_edits_transition_locked(&old_edits, new_edits, active_path, &diff, changed);
        Ok(MappingImportOutcome { report, edit })
    }

    fn handle_export_mappings(&self, format: MappingFormat) -> Result<String, ProjectError> {
        let renames = {
            let active = self
                .active_edits
                .read()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            active.edits.renames.clone()
        };
        render_mappings(&renames, format).map_err(|e| ProjectError::InvalidInput(e.to_string()))
    }

    fn handle_decompile_with_overrides(
        &self,
        class_id: ClassId,
        overrides: BufferDecompileOverrides,
        cancel: &AtomicBool,
    ) -> Result<ReconfiguredFile, ProjectError> {
        if cancel.load(Ordering::Relaxed) || self.shutdown.load(Ordering::Relaxed) {
            return Err(ProjectError::Cancelled);
        }
        let want_target = overrides.target.unwrap_or(self.base_opts.target);
        let want_no_tidy = overrides.no_tidy.unwrap_or(!self.base_opts.tidy);
        let want_rename_short = overrides
            .rename_short
            .unwrap_or(self.base_opts.rename_short);
        let want_compose_plain = overrides
            .compose_plain
            .unwrap_or(self.base_opts.compose_plain);

        // Fast path: if plan-affecting options match project defaults, delegate straight to the
        // normal cached decompilation path (respecting optional `no_tidy` override).
        if want_target == self.base_opts.target
            && want_rename_short == self.base_opts.rename_short
            && want_compose_plain == self.base_opts.compose_plain
        {
            let file =
                self.handle_decompile_unit_by_class(class_id, overrides.no_tidy, false, cancel)?;
            return Ok(ReconfiguredFile {
                file,
                target: want_target,
                no_tidy: want_no_tidy,
                rename_short: want_rename_short,
                compose_plain: want_compose_plain,
            });
        }

        let _ = self.sync_sidecar_if_changed_inner();
        let plans = self.ensure_planned_inner(cancel)?;
        let active = self.snapshot_active_edits();
        let mut opts = self.build_active_decompile_opts(&active);
        opts.target = want_target;
        opts.tidy = !want_no_tidy;
        opts.rename_short = want_rename_short;
        opts.compose_plain = want_compose_plain;

        let hooks = self.hook_session.hooks();
        let plan_key = (want_target, want_rename_short, want_compose_plain);
        let cached_base_plan = {
            let guard = self
                .alt_plans
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            guard.get(&plan_key).cloned()
        };
        let base_alt = if let Some(p) = cached_base_plan {
            p
        } else {
            if cancel.load(Ordering::Relaxed) || self.shutdown.load(Ordering::Relaxed) {
                return Err(ProjectError::Cancelled);
            }
            let mut alt_opts = self.base_opts.clone();
            alt_opts.target = want_target;
            alt_opts.rename_short = want_rename_short;
            alt_opts.compose_plain = want_compose_plain;
            let Some(built) = plan_cancellable(self.program, &alt_opts, &hooks, cancel) else {
                return Err(ProjectError::Cancelled);
            };
            if let Some(fatal) = built.stage().and_then(dexrs_idioms::StagePlan::fatal) {
                return Err(ProjectError::Decompile(fatal.to_owned()));
            }
            let arc = Arc::new(built);
            let mut guard = self
                .alt_plans
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if guard.len() >= 4 && !guard.contains_key(&plan_key) {
                if let Some(evict_key) = guard.keys().next().copied() {
                    guard.remove(&evict_key);
                }
            }
            guard.insert(plan_key, Arc::clone(&arc));
            arc
        };

        let effective_plan: Arc<Plan> = if active.user_renames.has_plan_renames() {
            let shell = (*base_alt)
                .clone()
                .with_aliases_and_env(AliasTable::new(), NameEnv::new());
            let (re, _) = replan_effective_plan(
                self.program,
                self.level1,
                &base_alt,
                &shell,
                &opts,
                &active.user_renames,
                &hooks,
            );
            re
        } else {
            base_alt
        };

        if cancel.load(Ordering::Relaxed) || self.shutdown.load(Ordering::Relaxed) {
            return Err(ProjectError::Cancelled);
        }

        let unit_id = effective_plan.unit_of(class_id).ok_or_else(|| {
            ProjectError::SymbolNotFound(format!("class {class_id:?} has no compilation unit"))
        })?;
        let out = decompile_unit(self.program, &effective_plan, unit_id, &opts, &hooks)
            .map_err(|e| ProjectError::Decompile(e.to_string()))?;
        let cu = unit_output_to_cached(self.program, &effective_plan, out);
        let is_kotlin = effective_plan
            .kotlin()
            .is_some_and(|k| k.is_kotlin_unit(unit_id));

        // Look up the canonical file path in the primary `plans.file_paths` using the primary
        // plan's `UnitId` for `class_id` (never cross-indexing with `effective_plan`'s `UnitId`).
        let entry = plans
            .effective_plan
            .unit_of(class_id)
            .and_then(|primary_uid| plans.file_paths.get_by_unit(primary_uid))
            .cloned()
            .unwrap_or_else(|| PlannedFileEntry {
                key: FileKey::Unit(unit_id),
                rel_path: String::new(),
                abs_path: PathBuf::new(),
                uri: String::new(),
                units: vec![unit_id],
                is_kotlin,
            });
        let line_index = LineIndex::new(&cu.text);
        let file = Arc::new(MaterializedFile {
            project_id: self.project_id.clone(),
            file_key: entry.key,
            rel_path: entry.rel_path,
            abs_path: entry.abs_path,
            uri: entry.uri,
            is_kotlin,
            units: vec![unit_id],
            top_class: cu.top_class,
            text: cu.text,
            line_index,
            source_map: cu.source_map,
            nav: cu.nav,
            local_nav: cu.local_nav,
            methods: cu.methods,
            classes: cu.classes,
            verdicts: cu.verdicts,
            folds: cu.folds,
            edits_revision: active.edits.revision,
            from_disk_cache: false,
        });
        Ok(ReconfiguredFile {
            file,
            target: want_target,
            no_tidy: want_no_tidy,
            rename_short: want_rename_short,
            compose_plain: want_compose_plain,
        })
    }

    fn handle_decompile_method_with_overrides(
        &self,
        method_desc: &str,
        overrides: BufferDecompileOverrides,
        cancel: &AtomicBool,
    ) -> Result<MethodDecompileResult, ProjectError> {
        if cancel.load(Ordering::Relaxed) {
            return Err(ProjectError::Cancelled);
        }
        let symbols = self.program.symbols();
        let mid = symbols.lookup_method_desc(method_desc).ok_or_else(|| {
            ProjectError::SymbolNotFound(format!("method `{method_desc}` not found"))
        })?;
        let (cd, _) = self.program.method_def(mid).ok_or_else(|| {
            ProjectError::SymbolNotFound(format!("method `{method_desc}` is not defined in DEX"))
        })?;
        let reconf = self.handle_decompile_with_overrides(cd.id, overrides, cancel)?;
        Ok(self.build_method_decompile_result(reconf.file, mid))
    }

    fn handle_read_archive_entry(
        &self,
        entry_path: &str,
        encoding: ArchiveEntryEncoding,
        max_bytes: usize,
    ) -> Result<ArchiveEntryContent, ProjectError> {
        let normalized = entry_path.trim().trim_start_matches('/');
        if normalized.is_empty() || normalized.contains('\0') {
            return Err(ProjectError::InvalidInput(
                "archive entry path must be non-empty and free of NUL bytes".to_owned(),
            ));
        }
        let cap = max_bytes.clamp(1, MAX_ARCHIVE_READ_BYTES);

        // 1. Search snapshotted ZIP/APK artifacts in load order.
        let mut found_raw: Option<(Vec<u8>, u64, bool)> = None;
        for art in &*self.apk_ctx.artifacts {
            if art.kind() != ArtifactKind::Zip {
                continue;
            }
            let Some(zip) = art.zip() else {
                continue;
            };
            let entry = zip
                .find(normalized.as_bytes())
                .map_err(|e| ProjectError::Container(e.to_string()))?;
            let Some(entry) = entry else {
                continue;
            };
            if entry.is_dir() {
                return Err(ProjectError::InvalidInput(format!(
                    "archive entry `{normalized}` is a directory"
                )));
            }
            let total_bytes = entry.uncompressed_size();
            let read_budget = if matches!(encoding, ArchiveEntryEncoding::Axml)
                || (matches!(encoding, ArchiveEntryEncoding::Auto)
                    && normalized.to_ascii_lowercase().ends_with(".xml"))
            {
                cap.max(crate::axml::MAX_INPUT_BYTES.min(4 * 1024 * 1024))
            } else {
                cap
            };
            let mut budget = read_budget as u64;
            let data = match entry.read_within(&mut budget) {
                Ok(d) => d,
                Err(_) if total_bytes > cap as u64 => {
                    return Err(ProjectError::InvalidInput(format!(
                        "archive entry `{normalized}` is {total_bytes} bytes (exceeds limit of {cap} bytes; pass a larger `max_bytes` up to {MAX_ARCHIVE_READ_BYTES})"
                    )));
                }
                Err(e) => return Err(ProjectError::Container(e.to_string())),
            };
            let truncated = data.len() > cap
                && !(matches!(encoding, ArchiveEntryEncoding::Axml)
                    || (matches!(encoding, ArchiveEntryEncoding::Auto) && is_axml_bytes(&data)));
            let raw = if truncated {
                data.get(..cap).unwrap_or(&data).to_vec()
            } else {
                data.to_vec()
            };
            found_raw = Some((raw, total_bytes, truncated));
            break;
        }

        // 2. Fallback for unpacked APK directories: validate relative path components strictly
        //    (no `..`, no root/prefix, no symlinks) and read bounded regular file.
        if found_raw.is_none() && self.canonical_input.is_dir() {
            let mut rel = PathBuf::new();
            for comp in Path::new(normalized).components() {
                match comp {
                    Component::Normal(seg) => rel.push(seg),
                    Component::CurDir => {}
                    Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                        return Err(ProjectError::InvalidInput(format!(
                            "invalid archive entry path `{normalized}`: path traversal is forbidden"
                        )));
                    }
                }
            }
            let full = self.canonical_input.join(&rel);
            if let Ok(meta) = fs::symlink_metadata(&full) {
                if meta.file_type().is_symlink() || !meta.file_type().is_file() {
                    return Err(ProjectError::InvalidInput(format!(
                        "entry `{normalized}` is a symlink or non-regular file"
                    )));
                }
                let total_bytes = meta.len();
                let mut file = File::open(&full).map_err(|source| ProjectError::Io {
                    path: full.clone(),
                    source,
                })?;
                let mut buf = Vec::with_capacity((total_bytes as usize).min(cap));
                file.by_ref()
                    .take((cap as u64).saturating_add(1))
                    .read_to_end(&mut buf)
                    .map_err(|source| ProjectError::Io {
                        path: full.clone(),
                        source,
                    })?;
                let truncated = buf.len() > cap;
                if truncated {
                    buf.truncate(cap);
                }
                found_raw = Some((buf, total_bytes, truncated));
            }
        }

        let Some((raw, total_bytes, truncated)) = found_raw else {
            return Err(ProjectError::SymbolNotFound(format!(
                "archive entry `{normalized}` not found"
            )));
        };

        let read_bytes = raw.len();
        let (effective_enc, content) = match encoding {
            ArchiveEntryEncoding::Axml => {
                let xml = decode_axml_to_xml(&raw)
                    .map_err(|e| ProjectError::InvalidInput(format!("AXML decode failed: {e}")))?;
                ("axml", xml)
            }
            ArchiveEntryEncoding::Utf8 => {
                let text = String::from_utf8(raw).map_err(|e| {
                    ProjectError::InvalidInput(format!(
                        "archive entry `{normalized}` is not valid UTF-8: {e}"
                    ))
                })?;
                ("utf8", text)
            }
            ArchiveEntryEncoding::Hex => ("hex", encode_hex_lower(&raw)),
            ArchiveEntryEncoding::Base64 => ("base64", encode_base64(&raw)),
            ArchiveEntryEncoding::Auto => {
                if is_axml_bytes(&raw) {
                    if let Ok(xml) = decode_axml_to_xml(&raw) {
                        ("axml", xml)
                    } else {
                        ("base64", encode_base64(&raw))
                    }
                } else if let Ok(text) = String::from_utf8(raw.clone()) {
                    let binary_controls = text
                        .chars()
                        .take(512)
                        .filter(|&c| c.is_control() && !matches!(c, '\t' | '\n' | '\r'))
                        .count();
                    if binary_controls == 0 {
                        ("utf8", text)
                    } else {
                        ("base64", encode_base64(&raw))
                    }
                } else {
                    ("base64", encode_base64(&raw))
                }
            }
        };

        Ok(ArchiveEntryContent {
            entry: normalized.into(),
            encoding: effective_enc,
            total_bytes,
            read_bytes,
            truncated,
            content,
        })
    }

    /// Lazily parses `resources.arsc` once per project from snapshotted APK/ZIP artifacts or an
    /// unpacked directory (zero startup overhead on Level-1 open).
    fn resource_table_result(&self) -> Result<Option<&ResourceTable>, &str> {
        self.apk_ctx.resource_table_result()
    }

    fn resource_table(&self) -> Option<&ResourceTable> {
        self.apk_ctx.resource_table()
    }

    /// Lazily builds sanitized [`ResourceAnnotations`] once per project from [`resource_table`].
    fn resource_annotations_ref(&self) -> Option<&Arc<ResourceAnnotations>> {
        self.resource_annotations
            .get_or_init(|| {
                let table = self.resource_table()?;
                let ann = build_resource_annotations(table);
                (!ann.is_empty()).then(|| Arc::new(ann))
            })
            .as_ref()
    }

    fn resource_annotations(&self) -> Option<Arc<ResourceAnnotations>> {
        self.resource_annotations_ref().cloned()
    }

    fn handle_search_resources(
        &self,
        type_filter: Option<&str>,
        query: &str,
        limit: usize,
        cursor: Option<&str>,
    ) -> PagedResult<ResourceEntry> {
        let Some(table) = self.resource_table() else {
            return PagedResult {
                items: Vec::new(),
                total: 0,
                next_cursor: None,
            };
        };
        let offset = cursor.and_then(|c| c.parse::<usize>().ok()).unwrap_or(0);
        let page_limit = if limit == 0 { 50 } else { limit.min(500) };
        let (refs, total) = table.search(type_filter, query, page_limit, offset);
        let items: Vec<ResourceEntry> = refs.into_iter().cloned().collect();
        let next_offset = offset.saturating_add(items.len());
        let next_cursor = (next_offset < total).then(|| next_offset.to_string());
        PagedResult {
            items,
            total,
            next_cursor,
        }
    }

    // -----------------------------------------------------------------------
    // Interactive sandbox evaluation (`docs/VM.md` §2–§3, compute lane)
    // -----------------------------------------------------------------------

    fn handle_eval_method(
        &self,
        params: &EvalMethodParams,
        cancel: &AtomicBool,
    ) -> Result<EvalReport, ProjectError> {
        if cancel.load(Ordering::Relaxed) {
            return Err(ProjectError::Cancelled);
        }
        let Some(eval_service) = self.hook_factory.eval_service() else {
            return Err(ProjectError::Plugin(
                "evaluation service is not available in this server build".to_owned(),
            ));
        };
        let normalized_target = unescape_eval_target(&params.target)?;

        let (method, target_method_override) =
            match self.resolve_eval_method_target(&normalized_target) {
                Ok(mid) => (mid, None),
                Err(err @ ProjectError::SymbolNotFound(_)) if !params.overlays.is_empty() => {
                    match &normalized_target {
                        EvalMethodTarget::FullDescriptor(raw) if !raw.trim().is_empty() => (
                            MethodId(0),
                            Some(EvalMethodOverride::FullDescriptor(raw.trim().to_owned())),
                        ),
                        EvalMethodTarget::ByClassAndName {
                            class,
                            name,
                            descriptor,
                        } if !class.trim().is_empty() && !name.trim().is_empty() => (
                            MethodId(0),
                            Some(EvalMethodOverride::ByClassAndName {
                                class: class.trim().to_owned(),
                                name: name.trim().to_owned(),
                                descriptor: descriptor
                                    .as_deref()
                                    .map(str::trim)
                                    .filter(|s| !s.is_empty())
                                    .map(str::to_owned),
                            }),
                        ),
                        _ => return Err(err),
                    }
                }
                Err(err) => return Err(err),
            };
        let max_fuel = if params.max_fuel == 0 {
            DEFAULT_EVAL_MAX_FUEL
        } else {
            params.max_fuel
        };
        let max_depth = if params.max_depth == 0 {
            DEFAULT_EVAL_MAX_DEPTH
        } else {
            params.max_depth.min(MAX_EVAL_DEPTH)
        };
        let req = EvalRequest {
            method,
            args: params.args.clone(),
            mocks: params.mocks.clone(),
            max_fuel,
            max_depth,
            use_jdk_helper: params.use_jdk_helper,
            trace_calls: params.trace_calls,
            caller: params.caller.clone(),
        };
        let setup_calls: Vec<EvalSetupCall> = params
            .setup_calls
            .iter()
            .map(|sc| EvalSetupCall {
                target: self.resolve_setup_call_target(&sc.target),
                args: sc.args.clone(),
            })
            .collect();
        let opts = EvalOptions {
            min_sdk: params.min_sdk,
            silent_logging: params.silent_logging,
            wires: params.wires.clone(),
            overlays: params.overlays.clone(),
            target_method_override,
            device: params.device.clone(),
            use_runidbg: params.use_runidbg,
            runidbg_path: params.runidbg_path.clone(),
            setup_calls,
            trace_limit: params.trace_limit,
            trace_program_only: params.trace_program_only,
            trace_include: params.trace_include.clone(),
            trace_exclude: params.trace_exclude.clone(),
            native_log: dexrs_plugin::NativeCallLog::default(),
            capture_calls: params.capture_calls.clone(),
            http_mocks: params.http_mocks.clone(),
            wildcard_mocks: params.wildcard_mocks.clone(),
            vfs_seeds: params.vfs_seeds.clone(),
            package_override: params.package_override.clone(),
            session_mocks: Vec::new(),
        };
        let lift = |mid: MethodId, fuel: &mut Fuel| -> Option<dexrs_ir::MethodIr> {
            dexrs_lift::lift_method(self.program, mid, fuel).ok()
        };
        eval_service
            .eval_method_with_options(
                self.program,
                &lift,
                Some(self.apk_ctx.as_ref() as &dyn EvalApkContext),
                &req,
                &opts,
            )
            .map_err(ProjectError::InvalidInput)
    }

    fn handle_eval_session_open(
        &self,
        params: &EvalSessionOpenParams,
        cancel: &AtomicBool,
    ) -> Result<EvalSessionOpenResult, ProjectError> {
        if cancel.load(Ordering::Relaxed) {
            return Err(ProjectError::Cancelled);
        }
        let Some(eval_service) = self.hook_factory.eval_service() else {
            return Err(ProjectError::Plugin(
                "evaluation service is not available in this server build".to_owned(),
            ));
        };
        let setup_calls: Vec<EvalSetupCall> = params
            .setup_calls
            .iter()
            .map(|sc| EvalSetupCall {
                target: self.resolve_setup_call_target(&sc.target),
                args: sc.args.clone(),
            })
            .collect();
        let opts = EvalOptions {
            min_sdk: params.min_sdk,
            silent_logging: params.silent_logging,
            wires: params.wires.clone(),
            overlays: params.overlays.clone(),
            target_method_override: None,
            device: params.device.clone(),
            use_runidbg: params.use_runidbg,
            runidbg_path: params.runidbg_path.clone(),
            setup_calls,
            trace_limit: Some(dexrs_plugin::DEFAULT_EVAL_TRACE_LIMIT),
            trace_program_only: false,
            trace_include: Vec::new(),
            trace_exclude: Vec::new(),
            native_log: dexrs_plugin::NativeCallLog::default(),
            capture_calls: params.capture_calls.clone(),
            http_mocks: params.http_mocks.clone(),
            wildcard_mocks: params.wildcard_mocks.clone(),
            vfs_seeds: params.vfs_seeds.clone(),
            package_override: params.package_override.clone(),
            session_mocks: params.mocks.clone(),
        };
        eval_service
            .open_eval_session(Arc::clone(&self.apk_ctx) as Arc<dyn EvalApkContext>, &opts)
            .map_err(ProjectError::InvalidInput)
    }

    fn handle_eval_session_call(
        &self,
        session_id: &str,
        params: &EvalSessionCallParams,
        cancel: &AtomicBool,
    ) -> Result<EvalReport, ProjectError> {
        if cancel.load(Ordering::Relaxed) {
            return Err(ProjectError::Cancelled);
        }
        let Some(eval_service) = self.hook_factory.eval_service() else {
            return Err(ProjectError::Plugin(
                "evaluation service is not available in this server build".to_owned(),
            ));
        };
        let normalized_target = unescape_eval_target(&params.target)?;
        let raw_override = eval_target_to_override(&normalized_target)?;
        let resolved_target = match self.resolve_eval_method_target(&normalized_target) {
            Ok(mid) => {
                EvalMethodOverride::FullDescriptor(self.program.symbols().method_descriptor(mid))
            }
            Err(err @ ProjectError::InvalidInput(_)) => return Err(err),
            Err(_) => raw_override,
        };
        let req = build_eval_session_call_request(resolved_target, params);
        eval_service
            .call_eval_session(session_id, &req)
            .map_err(ProjectError::InvalidInput)
    }

    fn resolve_setup_call_target(&self, target: &EvalMethodOverride) -> EvalMethodOverride {
        let has_renames = {
            let active = self
                .active_edits
                .read()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            !active.user_renames.classes.is_empty() || !active.user_renames.methods.is_empty()
        };
        if !has_renames {
            return target.clone();
        }
        let as_target = match target {
            EvalMethodOverride::FullDescriptor(desc) => {
                EvalMethodTarget::FullDescriptor(desc.clone())
            }
            EvalMethodOverride::ByClassAndName {
                class,
                name,
                descriptor,
            } => EvalMethodTarget::ByClassAndName {
                class: class.clone(),
                name: name.clone(),
                descriptor: descriptor.clone(),
            },
        };
        match self.resolve_eval_method_target(&as_target) {
            Ok(mid) => {
                EvalMethodOverride::FullDescriptor(self.program.symbols().method_descriptor(mid))
            }
            Err(_) => target.clone(),
        }
    }

    fn resolve_renamed_class(
        &self,
        class_query: &str,
        user_renames: &UserRenames,
    ) -> Result<Option<ClassId>, ProjectError> {
        if user_renames.classes.is_empty() {
            return Ok(None);
        }
        let symbols = self.program.symbols();
        let trimmed = class_query.trim();
        let stripped = trimmed
            .strip_prefix('L')
            .and_then(|s| s.strip_suffix(';'))
            .unwrap_or(trimmed);
        let norm_query = stripped.replace('.', "/");
        let query_is_simple = !norm_query.contains('/');

        let mut exact_matches: Vec<ClassId> = Vec::new();
        let mut simple_matches: Vec<ClassId> = Vec::new();

        for (&cid, renamed_simple) in &user_renames.classes {
            let Some(cd) = self.program.get_class_by_id(cid) else {
                continue;
            };
            let orig_desc = symbols.type_desc(cd.ty);
            let orig_internal = orig_desc
                .strip_prefix('L')
                .and_then(|s| s.strip_suffix(';'))
                .unwrap_or(orig_desc);
            let pkg_prefix = orig_internal
                .rfind('/')
                .map_or("", |pos| orig_internal.get(..=pos).unwrap_or(""));
            let pkg_renamed = format!("{pkg_prefix}{renamed_simple}");
            let mut matched_exact = norm_query == pkg_renamed;

            if !matched_exact {
                let tail = orig_internal.rfind('/').map_or(orig_internal, |pos| {
                    orig_internal.get(pos + 1..).unwrap_or("")
                });
                if let Some(dollar_rel) = tail.rfind('$') {
                    let outer_prefix_len = pkg_prefix.len() + dollar_rel + 1;
                    let outer_prefix = orig_internal.get(..outer_prefix_len).unwrap_or("");
                    let nested_dollar = format!("{outer_prefix}{renamed_simple}");
                    let nested_slash =
                        format!("{}{renamed_simple}", outer_prefix.replace('$', "/"));
                    if norm_query == nested_dollar || norm_query == nested_slash {
                        matched_exact = true;
                    }
                }
            }

            if matched_exact {
                exact_matches.push(cid);
            } else if query_is_simple && renamed_simple.as_ref() == norm_query {
                simple_matches.push(cid);
            }
        }

        let candidates = if exact_matches.is_empty() {
            simple_matches
        } else {
            exact_matches
        };
        match candidates.as_slice() {
            [] => Ok(None),
            [cid] => Ok(Some(*cid)),
            many => {
                let descs: Vec<&str> = many
                    .iter()
                    .filter_map(|&cid| self.program.get_class_by_id(cid))
                    .map(|cd| symbols.type_desc(cd.ty))
                    .collect();
                Err(ProjectError::InvalidInput(format!(
                    "ambiguous renamed class `{class_query}` matches multiple classes: {}",
                    descs.join(", ")
                )))
            }
        }
    }

    fn resolve_eval_method_target(
        &self,
        target: &EvalMethodTarget,
    ) -> Result<MethodId, ProjectError> {
        let symbols = self.program.symbols();
        let user_renames = {
            let active = self
                .active_edits
                .read()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            Arc::clone(&active.user_renames)
        };
        match target {
            EvalMethodTarget::FullDescriptor(raw) => {
                let desc = raw.trim();
                if desc.is_empty() {
                    return Err(ProjectError::InvalidInput(
                        "method descriptor must not be empty".to_owned(),
                    ));
                }
                if let Some(mid) = symbols.lookup_method_desc(desc) {
                    if self.program.method_def(mid).is_none() {
                        return Err(ProjectError::SymbolNotFound(format!(
                            "method `{desc}` is not defined in DEX"
                        )));
                    }
                    return Ok(mid);
                }

                // Fallback: resolve via analyst-assigned class/method renames (preferring raw
                // name matches over renamed matches and rejecting ambiguous collisions) and emit
                // helpful Unicode/homoglyph suggestions when the class exists.
                if let Some((class_part, rest)) = desc.split_once("->") {
                    if let Some(paren) = rest.find('(') {
                        if let Some((name_part, proto_part)) = rest.split_at_checked(paren) {
                            let cid = self
                                .level1
                                .resolve_class(self.program, class_part)
                                .map_or_else(
                                    || self.resolve_renamed_class(class_part, &user_renames),
                                    |c| Ok(Some(c)),
                                )?;
                            if let Some(cid) = cid {
                                if let Some(cd) = self.program.get_class_by_id(cid) {
                                    let mut raw_exact: Vec<MethodId> = Vec::new();
                                    let mut renamed_exact: Vec<MethodId> = Vec::new();
                                    for m in &cd.methods {
                                        let Some(sym) = symbols.get_method(m.id) else {
                                            continue;
                                        };
                                        if symbols.proto_descriptor(sym.proto) != proto_part {
                                            continue;
                                        }
                                        if symbols.get_string(sym.name) == Some(name_part) {
                                            raw_exact.push(m.id);
                                        } else if user_renames.methods.get(&m.id).map(Box::as_ref)
                                            == Some(name_part)
                                        {
                                            renamed_exact.push(m.id);
                                        }
                                    }
                                    let exact = if raw_exact.is_empty() {
                                        renamed_exact
                                    } else {
                                        raw_exact
                                    };
                                    match exact.as_slice() {
                                        [mid] => return Ok(*mid),
                                        [] => {}
                                        many => {
                                            let cands: Vec<String> = many
                                                .iter()
                                                .map(|mid| symbols.method_descriptor(*mid))
                                                .collect();
                                            return Err(ProjectError::InvalidInput(format!(
                                                "ambiguous renamed method `{desc}`; matches: {}",
                                                cands.join(", ")
                                            )));
                                        }
                                    }
                                    let hint =
                                        format_eval_method_suggestions(self.program, cd, name_part)
                                            .unwrap_or_default();
                                    return Err(ProjectError::SymbolNotFound(format!(
                                        "method `{desc}` not found{hint}"
                                    )));
                                }
                            }
                        }
                    }
                }

                Err(ProjectError::SymbolNotFound(format!(
                    "method `{desc}` not found"
                )))
            }
            EvalMethodTarget::ByClassAndName {
                class,
                name,
                descriptor,
            } => {
                let class_trimmed = class.trim();
                let name_trimmed = name.trim();
                let want_desc = descriptor
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty());

                if class_trimmed.is_empty() || name_trimmed.is_empty() {
                    return Err(ProjectError::InvalidInput(
                        "`class` and `name` must be non-empty".to_owned(),
                    ));
                }
                let cid = match self.level1.resolve_class(self.program, class_trimmed) {
                    Some(cid) => cid,
                    None => self
                        .resolve_renamed_class(class_trimmed, &user_renames)?
                        .ok_or_else(|| {
                            ProjectError::SymbolNotFound(format!(
                                "class `{class_trimmed}` not found"
                            ))
                        })?,
                };
                let cd = self.program.get_class_by_id(cid).ok_or_else(|| {
                    ProjectError::SymbolNotFound(format!(
                        "class `{class_trimmed}` has no definition"
                    ))
                })?;
                let class_desc = symbols.type_desc(cd.ty);

                let mut raw_exact: Vec<MethodId> = Vec::new();
                let mut renamed_exact: Vec<MethodId> = Vec::new();
                let mut raw_matches: Vec<(MethodId, String)> = Vec::new();
                let mut renamed_matches: Vec<(MethodId, String)> = Vec::new();
                for m in &cd.methods {
                    let Some(sym) = symbols.get_method(m.id) else {
                        continue;
                    };
                    let is_raw = symbols.get_string(sym.name) == Some(name_trimmed);
                    let is_renamed = !is_raw
                        && user_renames.methods.get(&m.id).map(Box::as_ref) == Some(name_trimmed);
                    if !is_raw && !is_renamed {
                        continue;
                    }
                    let proto = symbols.proto_descriptor(sym.proto);
                    if want_desc == Some(proto.as_str()) {
                        if is_raw {
                            raw_exact.push(m.id);
                        } else {
                            renamed_exact.push(m.id);
                        }
                    }
                    if is_raw {
                        raw_matches.push((m.id, proto));
                    } else {
                        renamed_matches.push((m.id, proto));
                    }
                }
                if let Some(want) = want_desc {
                    let exact = if raw_exact.is_empty() {
                        renamed_exact
                    } else {
                        raw_exact
                    };
                    match exact.as_slice() {
                        [mid] => return Ok(*mid),
                        [] => {}
                        many => {
                            let cands: Vec<String> = many
                                .iter()
                                .map(|mid| symbols.method_descriptor(*mid))
                                .collect();
                            return Err(ProjectError::InvalidInput(format!(
                                "ambiguous renamed method `{class_desc}->{name_trimmed}{want}`; matches: {}",
                                cands.join(", ")
                            )));
                        }
                    }
                }
                let matches = if raw_matches.is_empty() {
                    renamed_matches
                } else {
                    raw_matches
                };

                if let Some(want) = want_desc {
                    if matches.is_empty() {
                        let hint = format_eval_method_suggestions(self.program, cd, name_trimmed)
                            .unwrap_or_default();
                        return Err(ProjectError::SymbolNotFound(format!(
                            "method `{class_desc}->{name_trimmed}{want}` not found{hint}"
                        )));
                    }
                    let overloads: Vec<String> = matches
                        .iter()
                        .map(|(mid, _)| symbols.method_descriptor(*mid))
                        .collect();
                    return Err(ProjectError::SymbolNotFound(format!(
                        "method `{class_desc}->{name_trimmed}{want}` not found; available overloads: {}",
                        overloads.join(", ")
                    )));
                }

                match matches.as_slice() {
                    [] => {
                        let hint = format_eval_method_suggestions(self.program, cd, name_trimmed)
                            .unwrap_or_default();
                        Err(ProjectError::SymbolNotFound(format!(
                            "method `{name_trimmed}` not found on class `{class_desc}`{hint}"
                        )))
                    }
                    [(mid, _)] => Ok(*mid),
                    many => {
                        let overloads: Vec<String> = many
                            .iter()
                            .map(|(mid, _)| symbols.method_descriptor(*mid))
                            .collect();
                        Err(ProjectError::InvalidInput(format!(
                            "ambiguous method `{name_trimmed}` on `{class_desc}` ({} overloads); specify `descriptor` or full `method`: {}",
                            overloads.len(),
                            overloads.join(", ")
                        )))
                    }
                }
            }
        }
    }

    // -----------------------------------------------------------------------
    // Cursor resolution & fallback discovery
    // -----------------------------------------------------------------------

    fn handle_resolve_cursor(
        &self,
        rel_path: &str,
        utf16_offset: u32,
        materialize: bool,
        cancel: &AtomicBool,
    ) -> Result<ResolvedCursor, ProjectError> {
        let file = self.handle_decompile_by_rel_path(rel_path, materialize, cancel)?;
        Ok(self.resolve_cursor_from_file(file, utf16_offset))
    }

    fn resolve_cursor_from_file(
        &self,
        file: Arc<MaterializedFile>,
        utf16_offset: u32,
    ) -> ResolvedCursor {
        let position = file.line_index.offset_to_position(utf16_offset);
        let symbols = self.program.symbols();
        let plans = self.current_plans();
        let aliases = plans.as_ref().map(|p| p.effective_plan.aliases());

        // 1. Check narrowest identifier NavSpan at cursor.
        let nav_hit = file
            .nav
            .at(utf16_offset)
            .min_by_key(|s| s.end.saturating_sub(s.start))
            .copied();

        let target = if let Some(span) = nav_hit {
            let (descriptor, printed_name) =
                describe_nav_target(self.program, aliases, span.target);
            Some(CursorTarget::Nav {
                span,
                descriptor,
                printed_name,
            })
        } else if let Some(local_span) = file
            .local_nav
            .iter()
            .filter(|s| s.start <= utf16_offset && utf16_offset < s.end)
            .min_by_key(|s| s.end.saturating_sub(s.start))
            .copied()
        {
            let method_desc = symbols.method_descriptor(local_span.method);
            let local_key = format_local_key(&method_desc, &local_span);
            Some(CursorTarget::Local {
                span: local_span,
                method_descriptor: method_desc.into(),
                local_key: local_key.into(),
            })
        } else if let Some(member) = file.source_map.attribute(utf16_offset) {
            let target_id = match member {
                MemberKey::Class(c) => SpanId::Class(c),
                MemberKey::Field(f) => SpanId::Field(f),
                MemberKey::Method(m) => SpanId::Method(m),
            };
            let span = file
                .source_map
                .spans_of(target_id)
                .next()
                .copied()
                .unwrap_or(SourceSpan {
                    start: utf16_offset,
                    end: utf16_offset,
                    id: target_id,
                });
            let descriptor: Box<str> = match member {
                MemberKey::Class(c) => self
                    .program
                    .get_class_by_id(c)
                    .map_or("", |d| symbols.type_desc(d.ty))
                    .into(),
                MemberKey::Field(f) => symbols.field_descriptor(f).into(),
                MemberKey::Method(m) => symbols.method_descriptor(m).into(),
            };
            Some(CursorTarget::Member {
                member,
                span,
                descriptor,
            })
        } else {
            None
        };

        let enclosing_method = file
            .source_map
            .innermost(utf16_offset, |id| id.method().is_some())
            .and_then(|s| s.id.method());

        let enclosing_class = file
            .source_map
            .innermost(utf16_offset, |id| matches!(id, SpanId::Class(_)))
            .and_then(|s| match s.id {
                SpanId::Class(c) => Some(c),
                _ => None,
            })
            .or_else(|| {
                enclosing_method
                    .and_then(|m| self.program.method_def(m))
                    .map(|(cd, _)| cd.id)
            });

        let bytecode_offset = file
            .source_map
            .innermost(utf16_offset, |id| matches!(id, SpanId::Expr(_)))
            .and_then(|s| match s.id {
                SpanId::Expr(Provenance { method, at }) => Some((method, at)),
                _ => None,
            });

        ResolvedCursor {
            file,
            utf16_offset,
            position,
            target,
            enclosing_class,
            enclosing_method,
            bytecode_offset,
        }
    }

    fn handle_find_fallbacks(
        &self,
        scope: &FallbackScope,
        reason_filter: Option<&str>,
        tier_filter: Option<Tier>,
        limit: usize,
        cursor: Option<&str>,
        cancel: &AtomicBool,
    ) -> Result<FallbackSearchResult, ProjectError> {
        if cancel.load(Ordering::Relaxed) {
            return Err(ProjectError::Cancelled);
        }

        let mut items: Vec<FallbackEntry> = Vec::new();
        let mut scanned_units = 0usize;
        let total_units;
        let mut cancelled = false;

        match scope {
            FallbackScope::Cached => {
                let cached_files: Vec<Arc<MaterializedFile>> = self
                    .unit_cache
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .files
                    .values()
                    .map(|e| Arc::clone(&e.file))
                    .collect();
                let plans = self.current_plans();
                let plan_ref = plans.as_ref().map(|p| p.effective_plan.as_ref());
                total_units = plan_ref.map_or(self.program.class_count(), |p| p.units().len());
                for file in &cached_files {
                    if cancel.load(Ordering::Relaxed) {
                        cancelled = true;
                        break;
                    }
                    scanned_units = scanned_units.saturating_add(file.units.len());
                    collect_file_fallbacks(file, plan_ref, reason_filter, tier_filter, &mut items);
                }
            }
            FallbackScope::Package(pkg) => {
                let plans = self.ensure_planned_inner(cancel)?;
                let matching_entries: Vec<PlannedFileEntry> = plans
                    .file_paths
                    .files
                    .iter()
                    .filter(|entry| {
                        entry.units.iter().any(|&uid| {
                            plans
                                .effective_plan
                                .unit(uid)
                                .and_then(|u| self.program.get_class_by_id(u.top()))
                                .is_some_and(|cd| {
                                    let unit_pkg = dotted_package(self.program.symbols(), cd.ty);
                                    package_matches_prefix(&unit_pkg, pkg)
                                })
                        })
                    })
                    .cloned()
                    .collect();
                total_units = matching_entries.iter().map(|e| e.units.len()).sum();
                for entry in &matching_entries {
                    if cancel.load(Ordering::Relaxed) {
                        cancelled = true;
                        break;
                    }
                    self.scan_planned_entry_fallbacks(
                        &plans,
                        entry,
                        reason_filter,
                        tier_filter,
                        cancel,
                        &mut scanned_units,
                        &mut items,
                        &mut cancelled,
                    );
                    if cancelled {
                        break;
                    }
                }
            }
            FallbackScope::All => {
                let plans = self.ensure_planned_inner(cancel)?;
                let all_entries = plans.file_paths.files.clone();
                total_units = plans.effective_plan.units().len();
                for entry in &all_entries {
                    if cancel.load(Ordering::Relaxed) {
                        cancelled = true;
                        break;
                    }
                    self.scan_planned_entry_fallbacks(
                        &plans,
                        entry,
                        reason_filter,
                        tier_filter,
                        cancel,
                        &mut scanned_units,
                        &mut items,
                        &mut cancelled,
                    );
                    if cancelled {
                        break;
                    }
                }
            }
        }

        if cancelled && items.is_empty() && cancel.load(Ordering::Relaxed) {
            return Err(ProjectError::Cancelled);
        }

        items.sort_by(|a, b| {
            a.unit_id
                .cmp(&b.unit_id)
                .then_with(|| a.method_id.cmp(&b.method_id))
        });
        let paged = paginate_vec(items, limit, cursor);
        Ok(FallbackSearchResult {
            items: paged.items,
            total: paged.total,
            next_cursor: paged.next_cursor,
            scanned_units,
            total_units,
            cancelled,
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn scan_planned_entry_fallbacks(
        &self,
        plans: &ProjectPlans,
        entry: &PlannedFileEntry,
        reason_filter: Option<&str>,
        tier_filter: Option<Tier>,
        cancel: &AtomicBool,
        scanned_units: &mut usize,
        items: &mut Vec<FallbackEntry>,
        cancelled: &mut bool,
    ) {
        match self.decompile_planned_entry(plans, entry, None, None, false, cancel) {
            Ok(file) => {
                if file.file_key == entry.key || entry.units.len() <= 1 {
                    *scanned_units = scanned_units.saturating_add(file.units.len());
                    collect_file_fallbacks(
                        &file,
                        Some(&plans.effective_plan),
                        reason_filter,
                        tier_filter,
                        items,
                    );
                } else {
                    // Multi-unit Kotlin group fell back to per-unit split files; scan every split
                    // member so no sibling unit's fallbacks are skipped.
                    for &uid in &entry.units {
                        if cancel.load(Ordering::Relaxed) {
                            *cancelled = true;
                            return;
                        }
                        let split_file = if file.file_key == FileKey::Unit(uid) {
                            Some(Arc::clone(&file))
                        } else if let Some(split_entry) = plans.file_paths.get_split_entry(uid) {
                            self.decompile_planned_entry(
                                plans,
                                split_entry,
                                Some(uid),
                                None,
                                false,
                                cancel,
                            )
                            .ok()
                        } else {
                            None
                        };
                        if let Some(sf) = split_file {
                            *scanned_units = scanned_units.saturating_add(sf.units.len());
                            collect_file_fallbacks(
                                &sf,
                                Some(&plans.effective_plan),
                                reason_filter,
                                tier_filter,
                                items,
                            );
                        }
                    }
                }
            }
            Err(ProjectError::Cancelled) => {
                *cancelled = true;
            }
            Err(_) => {}
        }
    }
}

// ---------------------------------------------------------------------------
// Input snapshotting, ProjectId derivation, alias hashing, and helper routines
// ---------------------------------------------------------------------------

/// Safely reads a regular file up to `max_bytes` without following FIFOs/devices or risking OOM.
fn read_bounded_regular_file(path: &Path, max_bytes: usize) -> io::Result<Vec<u8>> {
    let pre = fs::metadata(path)?;
    if !pre.is_file() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "path is not a regular file",
        ));
    }
    if pre.len() > max_bytes as u64 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "file exceeds maximum permitted size",
        ));
    }
    let file = File::open(path)?;
    let post = file.metadata()?;
    if !post.is_file() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "opened handle is not a regular file",
        ));
    }
    let mut buf = Vec::with_capacity((post.len() as usize).min(max_bytes));
    file.take((max_bytes as u64).saturating_add(1))
        .read_to_end(&mut buf)?;
    if buf.len() > max_bytes {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "file exceeds maximum permitted size",
        ));
    }
    Ok(buf)
}

/// Safely probes an APK, ZIP, or unpacked directory's binary `AndroidManifest.xml` for
/// `minSdkVersion` so `string-decrypt.min-sdk` can auto-default accurately before plugin
/// session initialization.
///
/// Uses immutable `DiskCache::snapshot_input` blobs (never live-path `mmap`) and bounded
/// regular-file reads (never unbounded `fs::read`).
fn probe_manifest_min_sdk(
    cache: &DiskCache,
    canonical_input: &Path,
    paired_input: Option<&Path>,
) -> Option<u32> {
    let probe_path = |path: &Path| -> Option<u32> {
        if path.is_file() {
            let snap = cache
                .snapshot_input(path, DEFAULT_INLINE_LIMIT_BYTES)
                .ok()?;
            let art = Artifact::from_bytes(path, snap.bytes).ok()?;
            let manifest = parse_manifest_from_artifact(&art)?.ok()?;
            return manifest.min_sdk;
        }
        if path.is_dir() {
            let xml = path.join("AndroidManifest.xml");
            if let Ok(bytes) = read_bounded_regular_file(&xml, crate::axml::MAX_INPUT_BYTES) {
                if let Ok(manifest) = parse_axml(&bytes) {
                    if let Some(sdk) = manifest.min_sdk {
                        return Some(sdk);
                    }
                }
            }
            let base_apk = path.join("base.apk");
            if base_apk.is_file() {
                if let Ok(snap) = cache.snapshot_input(&base_apk, DEFAULT_INLINE_LIMIT_BYTES) {
                    if let Ok(art) = Artifact::from_bytes(&base_apk, snap.bytes) {
                        if let Some(Ok(manifest)) = parse_manifest_from_artifact(&art) {
                            return manifest.min_sdk;
                        }
                    }
                }
            }
        }
        None
    };

    probe_path(canonical_input).or_else(|| paired_input.and_then(probe_path))
}

fn load_and_snapshot_input(
    cache: &DiskCache,
    spec: &ProjectSpec,
    canonical_input: &Path,
) -> Result<LoadedInput, ProjectError> {
    let display_name = canonical_input.file_name().map_or_else(
        || canonical_input.display().to_string(),
        |n| n.to_string_lossy().into_owned(),
    );

    if canonical_input.is_file() {
        let stamp = InputFileStamp::of(canonical_input).map_err(|source| ProjectError::Io {
            path: canonical_input.to_path_buf(),
            source,
        })?;
        let snap = cache.snapshot_input(canonical_input, DEFAULT_INLINE_LIMIT_BYTES)?;
        let input_sha256 = snap.sha256_hex.clone();
        return Ok(LoadedInput {
            canonical_input: canonical_input.to_path_buf(),
            display_name,
            input_kind: ProjectInputKind::SingleFile,
            input_sha256,
            stamps: vec![stamp],
            snapshots: vec![(canonical_input.to_path_buf(), snap)],
        });
    }

    if !canonical_input.is_dir() {
        return Err(ProjectError::InvalidInput(format!(
            "`{}` is neither a regular file nor a directory",
            canonical_input.display()
        )));
    }

    // Check whether this is an existing `dexrs export` directory (`report.json`).
    let report_path = canonical_input.join(dexrs_decompile::REPORT_FILE);
    if report_path.is_file() {
        let mut stamps =
            vec![
                InputFileStamp::of(&report_path).map_err(|source| ProjectError::Io {
                    path: report_path.clone(),
                    source,
                })?,
            ];

        if let Some(ref paired) = spec.input_path {
            let canon_paired = canonicalize_existing(paired)?;
            let paired_loaded =
                load_and_snapshot_input(cache, &ProjectSpec::new(&canon_paired), &canon_paired)?;
            stamps.extend(paired_loaded.stamps);
            return Ok(LoadedInput {
                canonical_input: canonical_input.to_path_buf(),
                display_name,
                input_kind: ProjectInputKind::ExportDir { has_input: true },
                input_sha256: paired_loaded.input_sha256,
                stamps,
                snapshots: paired_loaded.snapshots,
            });
        }

        // Export-only directory: derive key from `nav.jsonl` header's `input_sha256` when
        // present, else `SHA-256(canonical_export_root || report.json_bytes)` (`docs/DAEMON.md` §3.3).
        let nav_sha = read_nav_header_input_sha(&canonical_input.join(dexrs_decompile::NAV_FILE));
        let input_sha256 = if let Some(sha) = nav_sha {
            sha
        } else {
            let report_bytes = fs::read(&report_path).map_err(|source| ProjectError::Io {
                path: report_path,
                source,
            })?;
            let mut hasher = Sha256::new();
            hasher.update(canonical_input.to_string_lossy().as_bytes());
            hasher.update(b"\0");
            hasher.update(&report_bytes);
            let digest: [u8; 32] = hasher.finalize().into();
            hex_full_64(&digest)
        };

        return Ok(LoadedInput {
            canonical_input: canonical_input.to_path_buf(),
            display_name,
            input_kind: ProjectInputKind::ExportDir { has_input: false },
            input_sha256,
            stamps,
            snapshots: Vec::new(),
        });
    }

    // Unpacked APK directory containing `classes*.dex` or `base.apk`.
    let discovered = discover_dir_inputs(canonical_input)?;
    if discovered.is_empty() {
        return Err(ProjectError::InvalidInput(format!(
            "directory `{}` contains no `classes*.dex`, `base.apk`, or `report.json`",
            canonical_input.display()
        )));
    }

    let mut stamps = Vec::with_capacity(discovered.len());
    let mut snapshots = Vec::with_capacity(discovered.len());
    let mut hash_entries: Vec<(String, [u8; 32])> = Vec::with_capacity(discovered.len());

    for file_path in discovered {
        let stamp = InputFileStamp::of(&file_path).map_err(|source| ProjectError::Io {
            path: file_path.clone(),
            source,
        })?;
        let snap = cache.snapshot_input(&file_path, DEFAULT_INLINE_LIMIT_BYTES)?;
        let rel = file_path
            .strip_prefix(canonical_input)
            .unwrap_or(&file_path);
        hash_entries.push((path_to_slash_string(rel), snap.sha256));
        stamps.push(stamp);
        snapshots.push((file_path, snap));
    }

    hash_entries.sort_by(|a, b| a.0.cmp(&b.0));
    let mut hasher = Sha256::new();
    hasher.update(b"unpacked-dir-v1\0");
    for (rel, sha) in &hash_entries {
        hasher.update(rel.as_bytes());
        hasher.update(b"\0");
        hasher.update(sha);
    }
    let digest: [u8; 32] = hasher.finalize().into();

    Ok(LoadedInput {
        canonical_input: canonical_input.to_path_buf(),
        display_name,
        input_kind: ProjectInputKind::UnpackedDir,
        input_sha256: hex_full_64(&digest),
        stamps,
        snapshots,
    })
}

/// Attempts to reload an LRU-evicted project directly from its immutable `blobs/<sha256>.bin`
/// snapshots (never touching the live user path), verifying each blob's non-symlink status,
/// length, and SHA-256 digest before accepting it.
fn try_load_from_blobs(
    canonical_input: &Path,
    input_kind: ProjectInputKind,
    expected_input_sha256: &str,
    snapshot_sources: &[SnapshotSource],
    existing_stamps: &[InputFileStamp],
) -> Option<LoadedInput> {
    if snapshot_sources.is_empty() {
        return None;
    }
    if snapshot_sources.iter().any(|s| s.blob_path.is_none()) {
        return None;
    }

    let mut snapshots = Vec::with_capacity(snapshot_sources.len());
    for src in snapshot_sources {
        let blob_path = src.blob_path.as_ref()?;
        let meta = fs::symlink_metadata(blob_path).ok()?;
        if meta.file_type().is_symlink() || !meta.is_file() || meta.len() != src.len {
            return None;
        }
        let bytes = Bytes::open(blob_path).ok()?;
        if bytes.len() as u64 != src.len {
            return None;
        }
        let actual_sha: [u8; 32] = Sha256::digest(&bytes).into();
        if actual_sha != src.sha256 {
            return None;
        }
        snapshots.push((
            src.original_path.clone(),
            SnapshottedInput {
                bytes,
                sha256: src.sha256,
                sha256_hex: src.sha256_hex.clone(),
                len: src.len,
                blob_path: Some(blob_path.clone()),
            },
        ));
    }

    let display_name = canonical_input.file_name().map_or_else(
        || canonical_input.display().to_string(),
        |n| n.to_string_lossy().into_owned(),
    );

    Some(LoadedInput {
        canonical_input: canonical_input.to_path_buf(),
        display_name,
        input_kind,
        input_sha256: expected_input_sha256.to_owned(),
        stamps: existing_stamps.to_vec(),
        snapshots,
    })
}

fn discover_dir_inputs(dir: &Path) -> Result<Vec<PathBuf>, ProjectError> {
    let entries = fs::read_dir(dir).map_err(|source| ProjectError::Io {
        path: dir.to_path_buf(),
        source,
    })?;
    let mut classes_dex: Vec<(u32, String, PathBuf)> = Vec::new();
    let mut other_dex: Vec<(String, PathBuf)> = Vec::new();
    let mut base_apk: Option<PathBuf> = None;

    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if let Some(num) = classes_dex_number(name.as_bytes()) {
            classes_dex.push((num, name.to_owned(), path));
        } else if name.eq_ignore_ascii_case("base.apk") {
            base_apk = Some(path);
        } else if Path::new(name)
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("dex"))
        {
            other_dex.push((name.to_owned(), path));
        }
    }

    if !classes_dex.is_empty() {
        classes_dex.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
        return Ok(classes_dex.into_iter().map(|(_, _, p)| p).collect());
    }
    if let Some(apk) = base_apk {
        return Ok(vec![apk]);
    }
    other_dex.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(other_dex.into_iter().map(|(_, p)| p).collect())
}

fn read_nav_header_input_sha(nav_path: &Path) -> Option<String> {
    use std::io::BufRead as _;
    let file = fs::File::open(nav_path).ok()?;
    let mut reader = io::BufReader::new(file);
    let mut line = String::new();
    let _ = reader.read_line(&mut line).ok()?;
    let val = JsonValue::parse(line.trim()).ok()?;
    let sha = val.get("input_sha256")?.as_string()?;
    if sha.is_empty() { None } else { Some(sha) }
}

fn hash_kotlin_libs(libs: &[PathBuf]) -> Result<Vec<(String, [u8; 32])>, ProjectError> {
    let mut out = Vec::with_capacity(libs.len());
    for lib in libs {
        let bytes = fs::read(lib).map_err(|source| ProjectError::Io {
            path: lib.clone(),
            source,
        })?;
        let digest: [u8; 32] = Sha256::digest(&bytes).into();
        let name = lib.file_name().map_or_else(
            || lib.display().to_string(),
            |n| n.to_string_lossy().into_owned(),
        );
        out.push((name, digest));
    }
    out.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
    Ok(out)
}

fn compute_options_fingerprint(
    spec: &ProjectSpec,
    canonical_paired_input: Option<&Path>,
    framework_sha256: &[u8; 32],
    kotlin_libs: &[(String, [u8; 32])],
    hook_identity: &[u8],
) -> [u8; 32] {
    let mut hasher = Sha256::new();
    hasher.update(b"dexrs-project-opts-v1\0");
    hasher.update(CACHE_LAYOUT_VERSION.as_bytes());
    hasher.update(CACHE_FORMAT_VERSION.to_le_bytes());
    hasher.update(framework_sha256);

    match canonical_paired_input {
        Some(paired) => {
            hasher.update(b"paired_input:some\0");
            hasher.update(paired.to_string_lossy().as_bytes());
            hasher.update(b"\0");
        }
        None => {
            hasher.update(b"paired_input:none\0");
        }
    }

    hasher.update(match spec.target {
        OutputTarget::Java => b"java\0".as_slice(),
        OutputTarget::Kotlin => b"kotlin\0".as_slice(),
    });
    hasher.update(match spec.verify {
        None => b"verify:default\0".as_slice(),
        Some(VerifyMode::Off) => b"verify:off\0".as_slice(),
        Some(VerifyMode::Report) => b"verify:report\0".as_slice(),
        Some(VerifyMode::Enforce) => b"verify:enforce\0".as_slice(),
    });
    hasher.update([
        u8::from(spec.no_tidy),
        u8::from(spec.rename_short),
        u8::from(spec.compose_plain),
    ]);

    let mut plugins = spec.plugins.clone();
    plugins.sort();
    hasher.update((plugins.len() as u64).to_le_bytes());
    for p in &plugins {
        hasher.update(p.as_bytes());
        hasher.update(b"\0");
    }

    let mut popts = spec.plugin_options.clone();
    popts.sort();
    hasher.update((popts.len() as u64).to_le_bytes());
    for (k, v) in &popts {
        hasher.update(k.as_bytes());
        hasher.update(b"=");
        hasher.update(v.as_bytes());
        hasher.update(b"\0");
    }

    hasher.update((hook_identity.len() as u64).to_le_bytes());
    hasher.update(hook_identity);

    hasher.update((kotlin_libs.len() as u64).to_le_bytes());
    for (name, sha) in kotlin_libs {
        hasher.update(name.as_bytes());
        hasher.update(b"\0");
        hasher.update(sha);
    }

    // Hash default canonical budgets & overrides so changes also isolate cache keys.
    let defaults = DecompileOptions::default();
    hasher.update(b"kotlin_stripped:");
    hasher.update(defaults.kotlin_stripped.as_str().as_bytes());
    hasher.update(b"\0");
    let b = defaults.budgets;
    for val in [
        b.lift,
        b.signatures,
        b.infer,
        b.structure,
        b.idioms,
        b.idioms_per_node,
        b.check,
        b.throws,
        b.deobf,
        b.deobf_plan,
        b.kotlin_plan,
        b.kotlin,
        b.verify,
    ] {
        hasher.update(val.to_le_bytes());
    }
    hasher.update((defaults.print.qualify_all.len() as u64).to_le_bytes());
    for cid in &defaults.print.qualify_all {
        hasher.update(cid.0.to_le_bytes());
    }
    hasher.update((defaults.erase_class.len() as u64).to_le_bytes());
    for cid in &defaults.erase_class {
        hasher.update(cid.0.to_le_bytes());
    }
    hasher.update((defaults.force_fallback.len() as u64).to_le_bytes());
    for mid in &defaults.force_fallback {
        hasher.update(mid.0.to_le_bytes());
    }

    hasher.finalize().into()
}

fn compute_project_id(
    input_kind: ProjectInputKind,
    canonical_input: &Path,
    input_sha256: &str,
    options_fp: &[u8; 32],
) -> ProjectId {
    let mut hasher = Sha256::new();
    hasher.update(b"dexrs-project-id-v1\0");
    // Domain-separate export directories (with or without a paired input binary) from
    // binary-backed APK/DEX/unpacked-dir projects so opening `out/` (carrying `nav.jsonl`
    // with `app.apk`'s `input_sha256`) and then opening `app.apk` never collide.
    match input_kind {
        ProjectInputKind::SingleFile | ProjectInputKind::UnpackedDir => {
            hasher.update(b"domain:binary\0");
        }
        ProjectInputKind::ExportDir { has_input: true } => {
            hasher.update(b"domain:export-dir-with-input\0");
            hasher.update(canonical_input.to_string_lossy().as_bytes());
            hasher.update(b"\0");
        }
        ProjectInputKind::ExportDir { has_input: false } => {
            hasher.update(b"domain:export-dir-only\0");
            hasher.update(canonical_input.to_string_lossy().as_bytes());
            hasher.update(b"\0");
        }
    }
    hasher.update(input_sha256.as_bytes());
    hasher.update(b"\0");
    hasher.update(options_fp);
    let digest: [u8; 32] = hasher.finalize().into();
    ProjectId(hex_prefix_16(&digest).into_boxed_str())
}

fn unescape_eval_target(target: &EvalMethodTarget) -> Result<EvalMethodTarget, ProjectError> {
    use crate::eval_json::unescape_java_unicode;
    match target {
        EvalMethodTarget::FullDescriptor(raw) => Ok(EvalMethodTarget::FullDescriptor(
            unescape_java_unicode(raw).map_err(ProjectError::InvalidInput)?,
        )),
        EvalMethodTarget::ByClassAndName {
            class,
            name,
            descriptor,
        } => Ok(EvalMethodTarget::ByClassAndName {
            class: unescape_java_unicode(class).map_err(ProjectError::InvalidInput)?,
            name: unescape_java_unicode(name).map_err(ProjectError::InvalidInput)?,
            descriptor: descriptor
                .as_deref()
                .map(unescape_java_unicode)
                .transpose()
                .map_err(ProjectError::InvalidInput)?,
        }),
    }
}

fn format_eval_method_suggestions(
    program: &Program<'_>,
    cd: &ClassDef,
    queried_name: &str,
) -> Option<String> {
    use crate::eval_json::{confusable_skeleton, escape_non_ascii_unicode};

    const MAX_SUGGESTIONS: usize = 5;
    let symbols = program.symbols();
    let want_skel = confusable_skeleton(queried_name);
    let allow_special = queried_name.starts_with('<');

    let mut skel_non_ascii: Vec<(MethodId, &str)> = Vec::new();
    let mut skel_ascii: Vec<(MethodId, &str)> = Vec::new();
    let mut other_non_ascii: Vec<(MethodId, &str)> = Vec::new();

    for m in &cd.methods {
        let Some(sym) = symbols.get_method(m.id) else {
            continue;
        };
        let Some(m_name) = symbols.get_string(sym.name) else {
            continue;
        };
        if !allow_special && (m_name == "<init>" || m_name == "<clinit>") {
            continue;
        }
        let is_non_ascii = !m_name.is_ascii();
        if confusable_skeleton(m_name) == want_skel {
            if is_non_ascii {
                skel_non_ascii.push((m.id, m_name));
            } else {
                skel_ascii.push((m.id, m_name));
            }
        } else if is_non_ascii && other_non_ascii.len() < MAX_SUGGESTIONS {
            other_non_ascii.push((m.id, m_name));
        }
    }

    let mut chosen: Vec<(MethodId, &str)> = Vec::new();
    for item in skel_non_ascii.into_iter().chain(skel_ascii) {
        if chosen.len() >= MAX_SUGGESTIONS {
            break;
        }
        chosen.push(item);
    }
    if chosen.is_empty() {
        chosen = other_non_ascii;
    }
    if chosen.is_empty() {
        return None;
    }

    let formatted: Vec<String> = chosen
        .into_iter()
        .map(|(mid, m_name)| {
            let full_desc = symbols.method_descriptor(mid);
            let escaped = escape_non_ascii_unicode(&full_desc);
            if m_name.is_ascii() {
                escaped
            } else {
                let mut safe_preview = String::with_capacity(m_name.len());
                for ch in m_name.chars() {
                    if ch.is_control() {
                        let _ = write!(safe_preview, "\\u{:04x}", u32::from(ch));
                    } else {
                        safe_preview.push(ch);
                    }
                }
                format!("{escaped} (\"{safe_preview}\")")
            }
        })
        .collect();
    Some(format!("; did you mean: {}", formatted.join(", ")))
}

fn build_user_renames(program: &Program<'_>, edits: &ProjectEdits) -> UserRenames {
    UserRenames::from_descriptors(
        program,
        edits
            .renames
            .classes
            .iter()
            .map(|(k, v)| (k.as_str(), v.as_str())),
        edits
            .renames
            .fields
            .iter()
            .map(|(k, v)| (k.as_str(), v.as_str())),
        edits
            .renames
            .methods
            .iter()
            .map(|(k, v)| (k.as_str(), v.as_str())),
        edits
            .renames
            .locals
            .iter()
            .map(|(k, v)| (k.as_str(), v.as_str())),
    )
}

/// Builds sanitized inline [`ResourceAnnotations`] from a decoded `resources.arsc` [`ResourceTable`].
#[must_use]
pub fn build_resource_annotations(table: &ResourceTable) -> ResourceAnnotations {
    let entries = table.entries();
    let mut ann = ResourceAnnotations::with_capacity(entries.len());
    for entry in entries {
        ann.insert(
            entry.id,
            &entry.type_name,
            &entry.name,
            entry.value.as_deref(),
        );
        if ann.is_capped() {
            break;
        }
    }
    ann.shrink_to_fit();
    ann
}

/// Extracts and parses `resources.arsc` from `artifact` (when present and valid) and builds
/// sanitized [`ResourceAnnotations`] for inline decompilation comments.
///
/// Returns `None` when `artifact` is not a ZIP archive, has no `resources.arsc`, fails to
/// parse, or yields no valid resource annotations.
#[must_use]
pub fn resource_annotations_from_artifact(artifact: &Artifact) -> Option<Arc<ResourceAnnotations>> {
    let table = parse_resources_from_artifact(artifact)?.ok()?;
    let ann = build_resource_annotations(&table);
    (!ann.is_empty()).then(|| Arc::new(ann))
}

fn build_user_comments(program: &Program<'_>, edits: &ProjectEdits) -> UserComments {
    let mut uc = UserComments::new();
    let symbols = program.symbols();

    for (desc, text) in &edits.comments.classes {
        if let Some(cid) = resolve_class_desc(program, desc) {
            uc.set_class(cid, text);
        }
    }
    for (desc, text) in &edits.comments.fields {
        if let Some(fid) = resolve_field_descriptor(program, desc) {
            uc.set_field(fid, text);
        }
    }
    for (desc, text) in &edits.comments.methods {
        if let Some(mid) = symbols.lookup_method_desc(desc) {
            uc.set_method(mid, text);
        }
    }
    for (key, text) in &edits.comments.offsets {
        if let Some((method_desc, off_str)) = key.rsplit_once('@') {
            if let (Some(mid), Some(cu)) = (
                symbols.lookup_method_desc(method_desc),
                parse_code_unit_str(off_str),
            ) {
                uc.set_offset(mid, cu, text);
            }
        }
    }
    uc
}

/// Whether an access flag set lets a method participate in overriding (mirrors `aliases::compute`).
fn is_overridable_method(access: dexrs_format::AccessFlags) -> bool {
    !access.is_static() && !access.is_private() && !access.is_constructor()
}

/// Whether `ty` has any unresolved/external ancestor in its superclass chain or superinterface
/// closure (or a cyclic/truncated hierarchy), mirroring `dexrs_decompile::plan::aliases::compute`.
fn has_unknown_ancestor(program: &Program<'_>, ty: TypeId) -> bool {
    const MAX_SUPERTYPE_WALK: usize = 100_000;

    let mut chain = program.superclass_chain(ty);
    if chain.by_ref().any(|t| program.class_decl(t).is_none()) {
        return true;
    }
    if !matches!(chain.end(), Some(ChainEnd::Root)) {
        return true;
    }

    let mut seen: BTreeSet<TypeId> = BTreeSet::new();
    let mut queue: VecDeque<TypeId> = VecDeque::new();
    let mut classes = vec![ty];
    classes.extend(program.superclass_chain(ty));
    for c in classes {
        if let Some(d) = program.class_decl(c) {
            queue.extend(d.interfaces.iter().copied());
        }
    }
    let mut budget = MAX_SUPERTYPE_WALK;
    while let Some(iface) = queue.pop_front() {
        if budget == 0 {
            return true;
        }
        budget -= 1;
        if !seen.insert(iface) {
            continue;
        }
        let Some(decl) = program.class_decl(iface) else {
            return true;
        };
        queue.extend(decl.interfaces.iter().copied());
    }
    false
}

/// Collects every [`UnitId`] that defines or references class type `ty`, including:
/// - the class's own unit,
/// - `dexrs_idioms::referring_classes` (bytecode xrefs + plan decl refs),
/// - `Level1Index::decl_refs_to_type` (extends, implements, field/param/return types, catch
///   handlers, annotations, and `dalvik.annotation.Signature` class descriptors),
/// - array-typed bytecode xrefs (`[LBar;`, `[[LBar;` whose element type is `ty`),
/// - bytecode and declaration xrefs to inherited `MethodId`/`FieldId`s whose owner class is `ty`.
fn record_site_units(
    program: &Program<'_>,
    plan: &Plan,
    sites: &[Site],
    record: &mut impl FnMut(UnitId),
) {
    for site in sites {
        if let Some((cd, _)) = program.method_def(site.method) {
            if let Some(uid) = plan.unit_of(cd.id) {
                record(uid);
            }
        }
    }
}

fn collect_class_referring_units(
    program: &Program<'_>,
    level1: &Level1Index,
    plan: &Plan,
    ty: TypeId,
    mut record: impl FnMut(UnitId),
) {
    let decl_refs = plan.decl_refs();

    if let Some(uid) = plan.unit_of_type(program, ty) {
        record(uid);
    }
    for cid in referring_classes(program, decl_refs, RefKey::Class(ty)) {
        if let Some(uid) = plan.unit_of(cid) {
            record(uid);
        }
    }
    for dref in level1.decl_refs_to_type(ty) {
        if let Some(uid) = plan.unit_of(dref.from_class) {
            record(uid);
        }
    }
    for &arr_ty in level1.array_types_of(ty) {
        record_site_units(program, plan, program.xrefs_to_type(arr_ty), &mut record);
    }
    for &mid in level1.inherited_methods_on_type(ty) {
        record_site_units(program, plan, program.xrefs_to_method(mid), &mut record);
        record_site_units(
            program,
            plan,
            program.handle_refs_to_method(mid),
            &mut record,
        );
        for dref in level1.decl_refs_to_method(mid) {
            if let Some(uid) = plan.unit_of(dref.from_class) {
                record(uid);
            }
        }
    }
    for &fid in level1.inherited_fields_on_type(ty) {
        record_site_units(program, plan, program.xrefs_to_field(fid), &mut record);
        record_site_units(
            program,
            plan,
            program.handle_refs_to_field(fid),
            &mut record,
        );
        for dref in level1.decl_refs_to_field(fid) {
            if let Some(uid) = plan.unit_of(dref.from_class) {
                record(uid);
            }
        }
    }
}

const MAX_FAST_USER_RENAMES: usize = 256;
const MAX_FAST_RELATED_TYPES: usize = 512;
const MAX_FAST_OVERRIDE_GROUP: usize = 64;

const RESOLVE_INVOKE_KINDS: [InvokeKind; 4] = [
    InvokeKind::Virtual,
    InvokeKind::Interface,
    InvokeKind::Direct,
    InvokeKind::Static,
];

/// Recomputes the effective `Plan` (and exact changed-alias diff vs `base_plan`) for
/// `user_renames`, using the O(|renamed|) incremental fast path for field/method renames
/// and falling back to full `dexrs_decompile::replan_aliases` whenever class renames,
/// plugin `NameProvider` hooks, bridge methods, inherited interface links, root-package
/// collisions, or large hierarchies are involved.
fn replan_effective_plan(
    program: &Program<'_>,
    level1: &Level1Index,
    base_plan: &Arc<Plan>,
    plan_shell: &Plan,
    base_opts: &DecompileOptions,
    user_renames: &Arc<UserRenames>,
    hooks: &Hooks<'_>,
) -> (Arc<Plan>, Arc<ChangedAliasSymbols>) {
    if let Some(fast) = try_fast_replan_aliases(
        program,
        level1,
        base_plan,
        plan_shell,
        base_opts,
        user_renames,
        hooks,
    ) {
        return fast;
    }

    let mut replan_opts = base_opts.clone();
    replan_opts.user_renames = Some(Arc::clone(user_renames));
    let effective = replan_aliases(program, plan_shell, &replan_opts, hooks);
    let diff = diff_alias_tables(base_plan.aliases(), effective.aliases());
    (Arc::new(effective), Arc::new(diff))
}

struct FastClassPlan<'a> {
    ty: TypeId,
    pkg: Box<str>,
    orig_simple: Box<str>,
    renamed_from: Box<str>,
    wanted: &'a str,
}

struct FastFieldPlan<'a> {
    decl_fid: FieldId,
    class_ty: TypeId,
    wanted: &'a str,
    related: Vec<TypeId>,
    subtypes: Vec<TypeId>,
}

struct FastMethodMember {
    id: MethodId,
    class_ty: TypeId,
    orig_name: Box<str>,
    proto: dexrs_model::ProtoId,
    arity: usize,
    varargs: bool,
    related: Vec<TypeId>,
    subtypes: Vec<TypeId>,
}

struct FastMethodPlan<'a> {
    rep: MethodId,
    wanted: &'a str,
    group_set: BTreeSet<MethodId>,
    members: Vec<FastMethodMember>,
}

#[derive(Default)]
struct FastFieldIndex {
    program: HashMap<TypeId, HashMap<Box<str>, Vec<FieldId>>>,
    framework: HashMap<TypeId, Option<BTreeSet<Box<str>>>>,
}

impl FastFieldIndex {
    fn holds_other(
        &mut self,
        program: &Program<'_>,
        t: &AliasTable,
        ty: TypeId,
        self_fid: FieldId,
        name: &str,
    ) -> bool {
        let s = program.symbols();
        if let Some(def) = program.class(ty) {
            let names = self.program.entry(ty).or_insert_with(|| {
                let mut map: HashMap<Box<str>, Vec<FieldId>> =
                    HashMap::with_capacity(def.fields.len());
                for d in &def.fields {
                    let printed = t.field_name(s, d.id);
                    map.entry(printed.into()).or_default().push(d.id);
                }
                map
            });
            return names
                .get(name)
                .is_some_and(|list| list.iter().any(|&id| id != self_fid));
        }
        let names = self.framework.entry(ty).or_insert_with(|| {
            program
                .framework()
                .and_then(|fw| fw.find(s.type_desc(ty)))
                .map(|c| c.fields().map(|f| f.name().into()).collect::<BTreeSet<_>>())
        });
        names.as_ref().is_none_or(|set| set.contains(name))
    }

    fn rename(&mut self, ty: TypeId, fid: FieldId, old_name: &str, new_name: &str) {
        if let Some(names) = self.program.get_mut(&ty) {
            if let Some(list) = names.get_mut(old_name) {
                list.retain(|&id| id != fid);
                if list.is_empty() {
                    names.remove(old_name);
                }
            }
            names.entry(new_name.into()).or_default().push(fid);
        }
    }
}

type FastIndexedMethod = (MethodId, usize, bool);

#[derive(Default)]
struct FastMethodIndex {
    by_type: HashMap<TypeId, HashMap<Box<str>, Vec<FastIndexedMethod>>>,
}

impl FastMethodIndex {
    #[allow(clippy::too_many_arguments)]
    fn clashes_group(
        &mut self,
        program: &Program<'_>,
        t: &AliasTable,
        ty: TypeId,
        group_set: &BTreeSet<MethodId>,
        name: &str,
        count: usize,
        is_varargs: bool,
    ) -> bool {
        let clash = |params: usize, varargs: bool| {
            params == count
                || (varargs && params.saturating_sub(1) <= count)
                || (is_varargs && count.saturating_sub(1) <= params)
        };
        let Some(def) = program.class(ty) else {
            return program.framework_methods(ty, name).iter().any(|fm| {
                let params =
                    dexrs_ir::split_method_descriptor(&fm.descriptor).map_or(0, |(p, _)| p.len());
                clash(params, fm.decl.access.is_varargs())
            });
        };
        let names = self.by_type.entry(ty).or_insert_with(|| {
            let s = program.symbols();
            let mut map: HashMap<Box<str>, Vec<FastIndexedMethod>> =
                HashMap::with_capacity(def.methods.len());
            for d in &def.methods {
                let printed = t.method_name(s, d.id);
                if printed == "<init>" || printed == "<clinit>" {
                    continue;
                }
                let arity = s
                    .get_method(d.id)
                    .and_then(|x| s.get_proto(x.proto))
                    .map_or(0, |p| p.params.len());
                map.entry(printed.into())
                    .or_default()
                    .push((d.id, arity, d.access.is_varargs()));
            }
            map
        });
        names.get(name).is_some_and(|list| {
            list.iter()
                .any(|&(id, params, varargs)| !group_set.contains(&id) && clash(params, varargs))
        })
    }

    fn rename(&mut self, ty: TypeId, old_name: &str, new_name: &str, entry: FastIndexedMethod) {
        if let Some(names) = self.by_type.get_mut(&ty) {
            if let Some(list) = names.get_mut(old_name) {
                list.retain(|&(id, _, _)| id != entry.0);
                if list.is_empty() {
                    names.remove(old_name);
                }
            }
            names.entry(new_name.into()).or_default().push(entry);
        }
    }
}

fn fast_subtypes(program: &Program<'_>, ty: TypeId, max_types: usize) -> Option<Vec<TypeId>> {
    let mut subtypes: Vec<TypeId> = vec![ty];
    let mut seen: BTreeSet<TypeId> = BTreeSet::from([ty]);
    let mut at = 0usize;
    while let Some(&t) = subtypes.get(at) {
        at += 1;
        for &c in program.subclasses(t).iter().chain(program.implementers(t)) {
            let Some(d) = program.get_class_by_id(c) else {
                continue;
            };
            if seen.insert(d.ty) {
                if seen.len() > max_types {
                    return None;
                }
                subtypes.push(d.ty);
            }
        }
    }
    Some(subtypes)
}

fn fast_related_types(program: &Program<'_>, ty: TypeId, max_types: usize) -> Option<Vec<TypeId>> {
    let subtypes = fast_subtypes(program, ty, max_types)?;
    let mut out: BTreeSet<TypeId> = BTreeSet::new();
    let mut stack: Vec<TypeId> = subtypes;
    let mut had_unknown = false;
    while let Some(t) = stack.pop() {
        if !out.insert(t) {
            continue;
        }
        if out.len() > max_types {
            return None;
        }
        let Some(decl) = program.class_decl(t) else {
            out.remove(&t);
            had_unknown = true;
            continue;
        };
        stack.extend(
            decl.superclass
                .into_iter()
                .chain(decl.interfaces.iter().copied())
                .filter(|x| !out.contains(x)),
        );
    }
    if had_unknown {
        let object_ty = program.object_type();
        if program.class_decl(object_ty).is_some() {
            out.insert(object_ty);
        }
        out.insert(ty);
    }
    Some(out.into_iter().collect())
}

fn resolve_declaring_field<'p>(
    program: &'p Program<'_>,
    fid: FieldId,
) -> Option<(&'p ClassDef, FieldId)> {
    if let Some((c, _)) = program.field_def(fid) {
        return Some((c, fid));
    }
    match program.resolve_field(fid) {
        Resolution::Defined { class, def }
        | Resolution::DefinedInSuper {
            found: class, def, ..
        } => {
            let c = program.get_class_by_id(class)?;
            let decl_id = c.fields.get(def)?.id;
            Some((c, decl_id))
        }
        _ => None,
    }
}

fn disambiguate_fast_user_name(
    wanted: &str,
    id: u32,
    mut is_free: impl FnMut(&str) -> Option<bool>,
) -> Option<String> {
    if is_free(wanted)? {
        return Some(wanted.to_owned());
    }
    let numbered = format!("{wanted}_{id}");
    if is_free(&numbered)? {
        return Some(numbered);
    }
    let mut k = 1u32;
    loop {
        let cand = format!("{wanted}_{id}_{k}");
        if is_free(&cand)? || k == u32::MAX {
            return Some(cand);
        }
        k = k.saturating_add(1);
    }
}

/// Recomputes `NameEnv` identically to `dexrs_decompile::plan::env::compute` after a fast
/// class rename.
fn compute_name_env(program: &Program<'_>, aliases: &AliasTable) -> NameEnv {
    const JAVA_LANG: &str = "java.lang";

    let s = program.symbols();
    let mut env = NameEnv::new();
    let mut packages: HashSet<Box<str>> = HashSet::new();
    for c in program.classes() {
        let name = aliases.class_name(s, c.ty);
        if name.nesting == ClassNesting::TopLevel {
            env.add_package_type(&name.package, &name.simple);
            packages.insert(name.package.into_owned().into_boxed_str());
        }
    }
    if let Some(set) = program.framework() {
        for c in set.classes() {
            let Some(ty) = s.lookup_type(c.descriptor()) else {
                continue;
            };
            if program.is_defined(ty) {
                continue;
            }
            let name = aliases.class_name(s, ty);
            if name.nesting == ClassNesting::TopLevel
                && (packages.contains(name.package.as_ref()) || name.package == JAVA_LANG)
            {
                env.add_package_type(&name.package, &name.simple);
            }
        }
    }
    for (_, a) in aliases.classes() {
        if a.nesting == ClassNesting::Member {
            if let Some(outer) = a.outer {
                env.add_member_type(outer, &a.simple);
            }
        }
    }
    env
}

/// Fast `O(|user_renames|)` alias replanning for standalone top-level class, field, and
/// method renames when no plugin `NameProvider` hooks are active, producing an `AliasTable`
/// and `NameEnv` bit-for-bit identical to `dexrs_decompile::replan_aliases`.
///
/// Returns `None` to fall back to full `replan_aliases` whenever an edge case cannot be
/// proven locally (`NameProvider`, nested/obscured/colliding class renames, root-package
/// collisions, bridge methods, inherited interface links, or hierarchies exceeding
/// `MAX_FAST_RELATED_TYPES`).
fn try_fast_replan_aliases(
    program: &Program<'_>,
    level1: &Level1Index,
    base_plan: &Arc<Plan>,
    plan_shell: &Plan,
    base_opts: &DecompileOptions,
    user_renames: &UserRenames,
    hooks: &Hooks<'_>,
) -> Option<(Arc<Plan>, Arc<ChangedAliasSymbols>)> {
    if base_plan
        .stage()
        .and_then(dexrs_idioms::StagePlan::fatal)
        .is_some()
    {
        return Some((
            Arc::clone(base_plan),
            Arc::new(ChangedAliasSymbols::default()),
        ));
    }
    if hooks.names.is_some() {
        return None;
    }
    if user_renames
        .classes
        .len()
        .saturating_add(user_renames.fields.len())
        .saturating_add(user_renames.methods.len())
        > MAX_FAST_USER_RENAMES
    {
        return None;
    }

    let s = program.symbols();
    let kotlin = base_opts.target == OutputTarget::Kotlin;
    let roots = base_plan.root_packages(program);
    let base_a = base_plan.aliases();

    // Phase 1a: Validate eligibility of standalone top-level class renames.
    let mut class_plans: Vec<FastClassPlan<'_>> = Vec::with_capacity(user_renames.classes.len());
    if !user_renames.classes.is_empty() {
        let mut wanted_set: BTreeSet<&str> = BTreeSet::new();
        let mut old_simples: BTreeSet<String> = BTreeSet::new();
        for (&cid, wanted) in &user_renames.classes {
            if !is_valid_user_identifier(wanted, true, kotlin) {
                continue;
            }
            let Some(def) = program.get_class_by_id(cid) else {
                continue;
            };
            // Only fast-path top-level unit root classes (nested classes reference outer by TypeId).
            let uid = base_plan.unit_of(cid)?;
            let up = base_plan.unit(uid)?;
            if up.top() != cid {
                return None;
            }
            if base_a
                .class(def.ty)
                .is_some_and(|a| a.renamed_from.is_some())
            {
                return None;
            }
            let cn = base_a.class_name(s, def.ty);
            if cn.nesting != ClassNesting::TopLevel || cn.outer.is_some() {
                return None;
            }
            let pkg = cn.package.as_ref();
            let old_simple = cn.simple.as_ref();
            if roots.contains(old_simple) || roots.contains(wanted.as_ref()) {
                return None;
            }
            if !wanted_set.insert(wanted.as_ref()) {
                return None;
            }
            let qualified = if pkg.is_empty() {
                wanted.to_string()
            } else {
                format!("{pkg}.{wanted}")
            };
            if level1.has_package_prefix(&qualified)
                || base_plan.env().package_has(pkg, wanted)
                || level1.has_class_simple_name(wanted)
            {
                return None;
            }
            if let Some(fw) = program.framework() {
                if fw
                    .classes()
                    .any(|c| descriptor_simple_name(c.descriptor()) == wanted.as_ref())
                {
                    return None;
                }
            }
            old_simples.insert(old_simple.to_owned());
            let desc = s.type_desc(def.ty);
            let bin = desc
                .strip_prefix('L')
                .and_then(|d| d.strip_suffix(';'))
                .unwrap_or(desc);
            let orig_simple = bin.rsplit('/').next().unwrap_or(bin);
            class_plans.push(FastClassPlan {
                ty: def.ty,
                pkg: pkg.into(),
                orig_simple: orig_simple.into(),
                renamed_from: bin.replace('/', ".").into_boxed_str(),
                wanted: wanted.as_ref(),
            });
        }
        if !class_plans.is_empty() {
            // Ensure no existing class alias prints as `wanted` and no existing obscured/renamed
            // class had original simple name equal to any `old_simple`.
            for (_, ca) in base_a.classes() {
                if wanted_set.contains(ca.simple.as_ref()) {
                    return None;
                }
                if let Some(ref rf) = ca.renamed_from {
                    let rf_simple = rf.rsplit('.').next().unwrap_or(rf);
                    if old_simples.contains(rf_simple) {
                        return None;
                    }
                }
            }
        }
    }

    // Phase 1b: Validate eligibility and precompute local hierarchies BEFORE cloning large tables.
    let mut field_plans: Vec<FastFieldPlan<'_>> = Vec::with_capacity(user_renames.fields.len());
    let mut done_fields: BTreeSet<FieldId> = BTreeSet::new();
    for (&fid, wanted) in &user_renames.fields {
        if !is_valid_user_identifier(wanted, false, kotlin) {
            continue;
        }
        let Some((c_def, decl_fid)) = resolve_declaring_field(program, fid) else {
            continue;
        };
        if !done_fields.insert(decl_fid) {
            continue;
        }
        if roots.contains(wanted.as_ref()) {
            return None;
        }
        let related = fast_related_types(program, c_def.ty, MAX_FAST_RELATED_TYPES)?;
        let subtypes = fast_subtypes(program, c_def.ty, MAX_FAST_RELATED_TYPES)?;
        field_plans.push(FastFieldPlan {
            decl_fid,
            class_ty: c_def.ty,
            wanted: wanted.as_ref(),
            related,
            subtypes,
        });
    }

    let mut method_plans: Vec<FastMethodPlan<'_>> = Vec::with_capacity(user_renames.methods.len());
    let mut done_groups: BTreeSet<MethodId> = BTreeSet::new();
    for (&m_key, wanted) in &user_renames.methods {
        if !is_valid_user_identifier(wanted, false, kotlin) {
            continue;
        }
        let decl_m = if program.method_def(m_key).is_some() {
            Some(m_key)
        } else {
            RESOLVE_INVOKE_KINDS.iter().find_map(|&k| {
                program
                    .resolve_method_def(m_key, k)
                    .and_then(|(c, i)| program.get_class_by_id(c)?.methods.get(i).map(|d| d.id))
            })
        };
        let Some(decl_m) = decl_m else {
            continue;
        };
        let orig = s
            .get_method(decl_m)
            .and_then(|m| s.get_string(m.name))
            .unwrap_or("");
        if orig == "<init>" || orig == "<clinit>" {
            continue;
        }
        let Some((c_def, m_idx)) = program.method_def(decl_m) else {
            continue;
        };
        let Some(m_def) = c_def.methods.get(m_idx) else {
            continue;
        };
        if m_def.access.is_bridge() {
            return None;
        }

        let is_overridable = is_overridable_method(m_def.access);
        let group: Vec<MethodId> = if is_overridable {
            let closure = level1.override_closure(program, decl_m);
            if closure.len() > MAX_FAST_OVERRIDE_GROUP {
                return None;
            }
            let mut skip = false;
            for &gm in &closure {
                let gn = s
                    .get_method(gm)
                    .and_then(|m| s.get_string(m.name))
                    .unwrap_or("");
                if gn == "<init>" || gn == "<clinit>" {
                    skip = true;
                    break;
                }
                let Some((gm_cls, gm_idx)) = program.method_def(gm) else {
                    skip = true;
                    break;
                };
                if program.overridden_by(gm).into_iter().any(|ov| match ov {
                    Overridden::Framework { .. } => true,
                    Overridden::Method(parent) => program.method_def(parent).is_none(),
                }) {
                    skip = true;
                    break;
                }
                if gm_cls
                    .methods
                    .get(gm_idx)
                    .is_some_and(|d| is_overridable_method(d.access))
                    && has_unknown_ancestor(program, gm_cls.ty)
                {
                    skip = true;
                    break;
                }
            }
            if skip {
                continue;
            }
            closure
        } else {
            if !program.overridden_by(decl_m).is_empty() {
                return None;
            }
            vec![decl_m]
        };

        let Some(&rep) = group.first() else {
            continue;
        };
        if !done_groups.insert(rep) {
            continue;
        }
        let group_set: BTreeSet<MethodId> = group.iter().copied().collect();
        let mut members = Vec::with_capacity(group.len());

        for &gm in &group {
            let (gm_cls, gm_idx) = program.method_def(gm)?;
            let gm_def = gm_cls.methods.get(gm_idx)?;
            if gm_def.access.is_bridge() {
                return None;
            }
            let gm_sym = s.get_method(gm)?;
            let gm_orig = s.get_string(gm_sym.name).unwrap_or("");
            let gm_proto = gm_sym.proto;
            let gm_proto_desc = if is_overridable {
                Some(s.proto_descriptor(gm_proto))
            } else {
                None
            };
            let gm_arity = s.get_proto(gm_proto).map_or(0, |p| p.params.len());
            let gm_varargs = gm_def.access.is_varargs();
            let related = fast_related_types(program, gm_cls.ty, MAX_FAST_RELATED_TYPES)?;
            let subtypes = fast_subtypes(program, gm_cls.ty, MAX_FAST_RELATED_TYPES)?;

            // Verify zero bridge methods and zero inherited interface links touching this group.
            for &r_ty in &related {
                if let Some(r_def) = program.class(r_ty) {
                    for rm in &r_def.methods {
                        let Some(rm_sym) = s.get_method(rm.id) else {
                            continue;
                        };
                        let rm_name = s.get_string(rm_sym.name).unwrap_or("");
                        if rm_name != gm_orig {
                            continue;
                        }
                        if rm.access.is_bridge() {
                            return None;
                        }
                        if is_overridable && rm_sym.proto == gm_proto && !group_set.contains(&rm.id)
                        {
                            return None;
                        }
                    }
                } else if let Some(ref proto_desc) = gm_proto_desc {
                    if program
                        .framework_methods(r_ty, gm_orig)
                        .iter()
                        .any(|fm| fm.descriptor.as_ref() == proto_desc.as_str())
                    {
                        return None;
                    }
                }
            }

            members.push(FastMethodMember {
                id: gm,
                class_ty: gm_cls.ty,
                orig_name: gm_orig.into(),
                proto: gm_proto,
                arity: gm_arity,
                varargs: gm_varargs,
                related,
                subtypes,
            });
        }

        method_plans.push(FastMethodPlan {
            rep,
            wanted: wanted.as_ref(),
            group_set,
            members,
        });
    }

    if class_plans.is_empty() && field_plans.is_empty() && method_plans.is_empty() {
        return Some((
            Arc::clone(base_plan),
            Arc::new(ChangedAliasSymbols::default()),
        ));
    }

    // Phase 2: Clone `AliasTable` (and `NameEnv` in parallel when no class aliases change).
    let (mut aliases, mut maybe_env) = if class_plans.is_empty() {
        let (a, e) = rayon::join(|| base_plan.aliases().clone(), || base_plan.env().clone());
        (a, Some(e))
    } else {
        (base_plan.aliases().clone(), None)
    };

    let mut touched_classes: BTreeSet<TypeId> = BTreeSet::new();
    let mut touched_fields: BTreeSet<FieldId> = BTreeSet::new();
    let mut touched_methods: BTreeSet<MethodId> = BTreeSet::new();

    // Phase 3a: Apply validated standalone top-level class renames.
    for cp in class_plans {
        let mut alias = aliases
            .class(cp.ty)
            .cloned()
            .unwrap_or_else(|| ClassAlias::top_level(&cp.pkg, cp.wanted));
        alias.simple = cp.wanted.into();
        if alias.renamed_from.is_none() && cp.orig_simple.as_ref() != cp.wanted {
            alias.renamed_from = Some(cp.renamed_from);
        }
        aliases.set_class(cp.ty, alias);
        touched_classes.insert(cp.ty);
    }

    // Phase 3b: Apply field renames + propagate to non-defined subclass field refs in O(|subtypes|).
    if !field_plans.is_empty() {
        let mut field_index = FastFieldIndex::default();
        for fp in field_plans {
            let old_printed = aliases.field_name(s, fp.decl_fid).to_owned();
            let chosen =
                disambiguate_fast_user_name(fp.wanted, fp.decl_fid.0, |cand| {
                    if !is_valid_user_identifier(cand, false, kotlin) {
                        return Some(false);
                    }
                    if roots.contains(cand) {
                        return None;
                    }
                    Some(!fp.related.iter().any(|&ty| {
                        field_index.holds_other(program, &aliases, ty, fp.decl_fid, cand)
                    }))
                })?;

            field_index.rename(fp.class_ty, fp.decl_fid, &old_printed, &chosen);
            let Some(f_sym) = s.get_field(fp.decl_fid) else {
                continue;
            };
            let orig_name = s.get_string(f_sym.name).unwrap_or("");
            let f_ty = f_sym.ty;

            if chosen == orig_name {
                aliases.clear_field(fp.decl_fid);
            } else {
                aliases.rename_field(fp.decl_fid, &chosen, orig_name);
                aliases.mark_user_field(fp.decl_fid);
            }
            touched_fields.insert(fp.decl_fid);

            for &sub_ty in &fp.subtypes {
                let Some(ref_fid) = s.lookup_field(sub_ty, orig_name, f_ty) else {
                    continue;
                };
                if ref_fid == fp.decl_fid || program.field_def(ref_fid).is_some() {
                    continue;
                }
                if resolve_declaring_field(program, ref_fid)
                    .is_some_and(|(_, decl)| decl == fp.decl_fid)
                {
                    if chosen == orig_name {
                        aliases.clear_field(ref_fid);
                    } else {
                        aliases.rename_field(ref_fid, &chosen, orig_name);
                        aliases.mark_user_field(ref_fid);
                    }
                    touched_fields.insert(ref_fid);
                }
            }
        }
    }

    // Phase 3b: Apply method renames + propagate to non-defined subtype method refs in O(|subtypes|).
    if !method_plans.is_empty() {
        let object_ty = program.object_type();
        let object_known = program.class_decl(object_ty).is_some();
        let mut method_index = FastMethodIndex::default();

        for mp in method_plans {
            let old_printed_list: Vec<String> = mp
                .members
                .iter()
                .map(|m| aliases.method_name(s, m.id).to_owned())
                .collect();

            let chosen = disambiguate_fast_user_name(mp.wanted, mp.rep.0, |cand| {
                if !is_valid_user_identifier(cand, false, kotlin) {
                    return Some(false);
                }
                for info in &mp.members {
                    let mut hit = info.related.iter().any(|&ty| {
                        method_index.clashes_group(
                            program,
                            &aliases,
                            ty,
                            &mp.group_set,
                            cand,
                            info.arity,
                            info.varargs,
                        )
                    });
                    if !hit && object_known && !info.related.contains(&object_ty) {
                        hit = method_index.clashes_group(
                            program,
                            &aliases,
                            object_ty,
                            &mp.group_set,
                            cand,
                            info.arity,
                            info.varargs,
                        );
                    }
                    if hit {
                        return Some(false);
                    }
                }
                Some(true)
            })?;

            for (info, old_printed) in mp.members.iter().zip(old_printed_list.iter()) {
                method_index.rename(
                    info.class_ty,
                    old_printed,
                    &chosen,
                    (info.id, info.arity, info.varargs),
                );
                if chosen == info.orig_name.as_ref() {
                    aliases.clear_method(info.id);
                } else {
                    aliases.rename_method(info.id, &chosen, &info.orig_name);
                    aliases.mark_user_method(info.id);
                }
                touched_methods.insert(info.id);

                for &sub_ty in &info.subtypes {
                    let Some(ref_mid) = s.lookup_method(sub_ty, &info.orig_name, info.proto) else {
                        continue;
                    };
                    if ref_mid == info.id || program.method_def(ref_mid).is_some() {
                        continue;
                    }
                    let resolved = RESOLVE_INVOKE_KINDS.iter().find_map(|&k| {
                        program.resolve_method_def(ref_mid, k).and_then(|(c, i)| {
                            program.get_class_by_id(c)?.methods.get(i).map(|d| d.id)
                        })
                    });
                    if resolved == Some(info.id) {
                        if chosen == info.orig_name.as_ref() {
                            aliases.clear_method(ref_mid);
                        } else {
                            aliases.rename_method(ref_mid, &chosen, &info.orig_name);
                            aliases.mark_user_method(ref_mid);
                        }
                        touched_methods.insert(ref_mid);
                    }
                }
            }
        }
    }

    // Phase 4: Build exact diff vs `base_plan.aliases()` and finalize `NameEnv`.
    let env = maybe_env
        .take()
        .unwrap_or_else(|| compute_name_env(program, &aliases));
    let mut diff = ChangedAliasSymbols::default();
    for ty in touched_classes {
        if aliases.class(ty) != base_a.class(ty) {
            diff.classes.insert(ty);
        }
    }
    for fid in touched_fields {
        if aliases.field(fid) != base_a.field(fid) {
            diff.fields.insert(fid);
        }
    }
    for mid in touched_methods {
        if aliases.method(mid) != base_a.method(mid) {
            diff.methods.insert(mid);
        }
    }

    let effective = plan_shell.clone().with_aliases_and_env(aliases, env);
    Some((Arc::new(effective), Arc::new(diff)))
}

/// Zero-allocation sorted merge-join diff between two `AliasTable` maps.
fn diff_sorted_alias_iter<K: Ord + Copy, V: PartialEq>(
    base: impl Iterator<Item = (K, V)>,
    eff: impl Iterator<Item = (K, V)>,
    out: &mut BTreeSet<K>,
) {
    let mut a = base.peekable();
    let mut b = eff.peekable();
    loop {
        match (a.peek(), b.peek()) {
            (Some(&(ka, _)), Some(&(kb, _))) => match ka.cmp(&kb) {
                std::cmp::Ordering::Less => {
                    out.insert(ka);
                    a.next();
                }
                std::cmp::Ordering::Greater => {
                    out.insert(kb);
                    b.next();
                }
                std::cmp::Ordering::Equal => {
                    let Some((_, va)) = a.next() else { break };
                    let Some((_, vb)) = b.next() else { break };
                    if va != vb {
                        out.insert(ka);
                    }
                }
            },
            (Some(&(ka, _)), None) => {
                out.insert(ka);
                a.next();
            }
            (None, Some(&(kb, _))) => {
                out.insert(kb);
                b.next();
            }
            (None, None) => break,
        }
    }
}

fn diff_alias_tables(base: &AliasTable, eff: &AliasTable) -> ChangedAliasSymbols {
    let mut out = ChangedAliasSymbols::default();
    diff_sorted_alias_iter(base.classes(), eff.classes(), &mut out.classes);
    diff_sorted_alias_iter(base.fields(), eff.fields(), &mut out.fields);
    diff_sorted_alias_iter(base.methods(), eff.methods(), &mut out.methods);
    out
}

/// Computes per-unit changed-alias summaries and per-package rename hashes for only the
/// symbols in `changed` (`base_plan.aliases()` vs `effective_plan.aliases()`).
fn compute_effective_alias_hashes(
    program: &Program<'_>,
    level1: &Level1Index,
    base_plan: &Plan,
    effective_plan: &Plan,
    changed: &ChangedAliasSymbols,
) -> EffectiveAliasHashes {
    if changed.is_empty() {
        return EffectiveAliasHashes::default();
    }
    let base = base_plan.aliases();
    let eff = effective_plan.aliases();

    let symbols = program.symbols();
    let decl_refs = effective_plan.decl_refs();
    let mut per_unit: HashMap<UnitId, Vec<(u8, u32, Box<str>)>> = HashMap::new();
    let mut per_pkg: BTreeMap<Box<str>, Vec<(u32, Box<str>)>> = BTreeMap::new();

    let mut record_unit = |uid: UnitId, tag: u8, id: u32, val: &str| {
        per_unit.entry(uid).or_default().push((tag, id, val.into()));
    };

    // 1. Changed class aliases.
    for &ty in &changed.classes {
        if base.class(ty) == eff.class(ty) {
            continue;
        }
        let cn = eff.class_name(symbols, ty);
        let printed = format!("{}.{}", cn.package, cn.simple);
        collect_class_referring_units(program, level1, effective_plan, ty, |uid| {
            record_unit(uid, b'C', ty.0, &printed);
        });
        let orig_pkg_str = dotted_package(symbols, ty);
        let orig_pkg: Box<str> = orig_pkg_str.clone().into_boxed_str();
        per_pkg
            .entry(orig_pkg)
            .or_default()
            .push((ty.0, printed.clone().into_boxed_str()));
        if !cn.package.is_empty() && cn.package.as_ref() != orig_pkg_str.as_str() {
            per_pkg
                .entry(cn.package.into_owned().into_boxed_str())
                .or_default()
                .push((ty.0, printed.into_boxed_str()));
        }
    }

    // 2. Changed field aliases.
    for &fid in &changed.fields {
        let a_eff = eff.field(fid);
        if base.field(fid) == a_eff {
            continue;
        }
        let printed = a_eff
            .map(|a| a.name.as_ref())
            .or_else(|| {
                symbols
                    .get_field(fid)
                    .and_then(|f| symbols.get_string(f.name))
            })
            .unwrap_or("");
        if let Some((cd, _)) = program.field_def(fid) {
            if let Some(uid) = effective_plan.unit_of(cd.id) {
                record_unit(uid, b'F', fid.0, printed);
            }
        }
        for cid in referring_classes(program, decl_refs, RefKey::Field(fid)) {
            if let Some(uid) = effective_plan.unit_of(cid) {
                record_unit(uid, b'F', fid.0, printed);
            }
        }
    }

    // 3. Changed method aliases.
    for &mid in &changed.methods {
        let a_eff = eff.method(mid);
        if base.method(mid) == a_eff {
            continue;
        }
        let printed = a_eff
            .map(|a| a.name.as_ref())
            .or_else(|| {
                symbols
                    .get_method(mid)
                    .and_then(|m| symbols.get_string(m.name))
            })
            .unwrap_or("");
        if let Some((cd, _)) = program.method_def(mid) {
            if let Some(uid) = effective_plan.unit_of(cd.id) {
                record_unit(uid, b'M', mid.0, printed);
            }
        }
        for cid in referring_classes(program, decl_refs, RefKey::Method(mid)) {
            if let Some(uid) = effective_plan.unit_of(cid) {
                record_unit(uid, b'M', mid.0, printed);
            }
        }
    }

    for list in per_unit.values_mut() {
        list.sort();
        list.dedup();
    }

    let mut package_hashes = HashMap::with_capacity(per_pkg.len());
    for (pkg, mut entries) in per_pkg {
        entries.sort();
        entries.dedup();
        let mut hasher = Sha256::new();
        hasher.update(pkg.as_bytes());
        hasher.update(b"\0");
        for (id, name) in entries {
            hasher.update(id.to_le_bytes());
            hasher.update(name.as_bytes());
            hasher.update(b"\0");
        }
        let digest: [u8; 32] = hasher.finalize().into();
        package_hashes.insert(pkg, digest);
    }

    EffectiveAliasHashes {
        per_unit_aliases: per_unit,
        package_hashes,
    }
}

/// Computes the exact set of [`UnitId`]s affected by an edit transition (`xrefs` ∪ `decl_refs`
/// ∪ `added_refs` ∪ `catch_handlers` ∪ `override_closure` ∪ same-package units) in
/// `O(|changed_symbols|)` time using the precomputed diffs against `base_plan`.
fn collect_affected_units(
    program: &Program<'_>,
    level1: &Level1Index,
    old_plan: &Plan,
    new_plan: &Plan,
    old_diff: &ChangedAliasSymbols,
    new_diff: &ChangedAliasSymbols,
    diff: &EditsDiff,
) -> Vec<UnitId> {
    let symbols = program.symbols();
    let decl_refs = new_plan.decl_refs();
    let mut affected: BTreeSet<UnitId> = BTreeSet::new();
    let mut affected_raw_packages: BTreeSet<&str> = BTreeSet::new();

    // 1. Diff aliases between old_plan and new_plan using `old_diff ∪ new_diff`.
    let old_a = old_plan.aliases();
    let new_a = new_plan.aliases();

    let mut changed_tys: BTreeSet<TypeId> = BTreeSet::new();
    for &ty in old_diff.classes.iter().chain(&new_diff.classes) {
        if new_a.class(ty) != old_a.class(ty) {
            changed_tys.insert(ty);
        }
    }
    for desc in &diff.renamed_classes {
        if let Some(cid) = resolve_class_desc(program, desc) {
            if let Some(def) = program.get_class_by_id(cid) {
                changed_tys.insert(def.ty);
            }
        }
    }
    for ty in changed_tys {
        collect_class_referring_units(program, level1, new_plan, ty, |uid| {
            affected.insert(uid);
        });
        affected_raw_packages.insert(symbols.package(ty).unwrap_or(""));
    }

    if !affected_raw_packages.is_empty() {
        for uid in new_plan.unit_ids() {
            if let Some(up) = new_plan.unit(uid) {
                if let Some(def) = program.get_class_by_id(up.top()) {
                    if affected_raw_packages.contains(symbols.package(def.ty).unwrap_or("")) {
                        affected.insert(uid);
                    }
                }
            }
        }
    }

    let mut changed_fields: BTreeSet<FieldId> = BTreeSet::new();
    for &fid in old_diff.fields.iter().chain(&new_diff.fields) {
        if new_a.field(fid) != old_a.field(fid) {
            changed_fields.insert(fid);
        }
    }
    for desc in &diff.renamed_fields {
        if let Some(fid) = resolve_field_descriptor(program, desc) {
            changed_fields.insert(fid);
        }
    }
    for fid in changed_fields {
        if let Some((cd, _)) = program.field_def(fid) {
            if let Some(uid) = new_plan.unit_of(cd.id) {
                affected.insert(uid);
            }
        }
        for cid in referring_classes(program, decl_refs, RefKey::Field(fid)) {
            if let Some(uid) = new_plan.unit_of(cid) {
                affected.insert(uid);
            }
        }
    }

    let mut changed_methods: BTreeSet<MethodId> = BTreeSet::new();
    for &mid in old_diff.methods.iter().chain(&new_diff.methods) {
        if new_a.method(mid) != old_a.method(mid) {
            changed_methods.insert(mid);
        }
    }
    for desc in &diff.renamed_methods {
        if let Some(mid) = symbols.lookup_method_desc(desc) {
            changed_methods.insert(mid);
        }
    }
    let mut expanded_methods: BTreeSet<MethodId> = BTreeSet::new();
    for mid in changed_methods {
        expanded_methods.insert(mid);
        for ov in level1.override_closure(program, mid) {
            expanded_methods.insert(ov);
        }
    }
    for mid in expanded_methods {
        if let Some((cd, _)) = program.method_def(mid) {
            if let Some(uid) = new_plan.unit_of(cd.id) {
                affected.insert(uid);
            }
        }
        for cid in referring_classes(program, decl_refs, RefKey::Method(mid)) {
            if let Some(uid) = new_plan.unit_of(cid) {
                affected.insert(uid);
            }
        }
    }

    // 2. Local renames & comments affect only their declaring unit.
    for key in &diff.renamed_locals {
        if let Some((method_desc, _)) = key.rsplit_once('#') {
            if let Some(mid) = symbols.lookup_method_desc(method_desc) {
                if let Some((cd, _)) = program.method_def(mid) {
                    if let Some(uid) = new_plan.unit_of(cd.id) {
                        affected.insert(uid);
                    }
                }
            }
        }
    }
    for desc in &diff.commented_classes {
        if let Some(cid) = resolve_class_desc(program, desc) {
            if let Some(uid) = new_plan.unit_of(cid) {
                affected.insert(uid);
            }
        }
    }
    for desc in &diff.commented_fields {
        if let Some(fid) = resolve_field_descriptor(program, desc) {
            if let Some((cd, _)) = program.field_def(fid) {
                if let Some(uid) = new_plan.unit_of(cd.id) {
                    affected.insert(uid);
                }
            }
        }
    }
    for desc in &diff.commented_methods {
        if let Some(mid) = symbols.lookup_method_desc(desc) {
            if let Some((cd, _)) = program.method_def(mid) {
                if let Some(uid) = new_plan.unit_of(cd.id) {
                    affected.insert(uid);
                }
            }
        }
    }
    for key in &diff.commented_offsets {
        if let Some((method_desc, _)) = key.rsplit_once('@') {
            if let Some(mid) = symbols.lookup_method_desc(method_desc) {
                if let Some((cd, _)) = program.method_def(mid) {
                    if let Some(uid) = new_plan.unit_of(cd.id) {
                        affected.insert(uid);
                    }
                }
            }
        }
    }

    affected.into_iter().collect()
}

fn unit_output_to_cached(program: &Program<'_>, plan: &Plan, out: UnitOutput) -> CachedUnit {
    let facade_simple = kotlin_facade_simple(program, plan, &out);
    let kotlin = out
        .kotlin_output
        .as_ref()
        .map(|ko| CachedKotlinParts::from_output(ko, facade_simple.as_deref()));
    let verdicts = out
        .verify
        .as_ref()
        .map(|uv| uv.methods.iter().map(CachedMethodVerdict::from).collect())
        .unwrap_or_default();

    let mut folds = Vec::new();
    if let Some(run) = StageRun::of(plan) {
        for m in &out.methods {
            if let Some(rec) = run.record(m.method) {
                for fold in &rec.folds {
                    let span = out
                        .source_map
                        .spans_of(SpanId::Expr(Provenance {
                            method: m.method,
                            at: fold.at,
                        }))
                        .next()
                        .map(|s| (s.start, s.end));
                    folds.push(CachedFold {
                        method: m.method,
                        at: fold.at,
                        kind: fold.kind,
                        value: fold.value.clone(),
                        root: fold.root.clone(),
                        assumption: fold.assumption.clone(),
                        span,
                    });
                }
            }
        }
    }

    CachedUnit {
        unit_id: out.unit.0,
        top_class: out.top,
        text: out.text.into_boxed_str(),
        source_map: out.source_map,
        nav: out.nav.unwrap_or_default(),
        local_nav: out
            .local_nav
            .as_deref()
            .unwrap_or(&[])
            .iter()
            .map(CachedLocalNavSpan::from)
            .collect(),
        methods: out.methods.iter().map(CachedMethodReport::from).collect(),
        classes: out.classes.iter().map(CachedClassReport::from).collect(),
        verdicts,
        folds,
        kotlin,
    }
}

fn resolve_fold_spans(folds: &[CachedFold], source_map: &SourceMap) -> Vec<CachedFold> {
    folds
        .iter()
        .map(|f| {
            let mut copy = f.clone();
            copy.span = source_map
                .spans_of(SpanId::Expr(Provenance {
                    method: f.method,
                    at: f.at,
                }))
                .next()
                .map(|s| (s.start, s.end));
            copy
        })
        .collect()
}

fn index_decrypted_strings(program: &Program<'_>, base_plan: &Plan) -> Vec<DecryptedStringMatch> {
    let symbols = program.symbols();
    let mut out = Vec::new();
    for (mid, rec) in stage_records(base_plan) {
        let method_desc: Box<str> = symbols.method_descriptor(mid).into();
        for fold in &rec.folds {
            if let Some(WireValue::String(ref units)) = fold.value {
                out.push(DecryptedStringMatch {
                    value: String::from_utf16_lossy(units),
                    method: mid,
                    method_descriptor: method_desc.clone(),
                    at: fold.at,
                    assumption: fold.assumption.clone(),
                });
            }
        }
    }
    out
}

fn index_smali_method_spans(
    program: &Program<'_>,
    def: &dexrs_model::ClassDef,
    text: &str,
) -> Vec<(MethodId, u32, u32)> {
    let symbols = program.symbols();
    let mut by_sig: HashMap<String, Vec<MethodId>> = HashMap::new();
    for m in &def.methods {
        if let Some(sym) = symbols.get_method(m.id) {
            let name = symbols.get_string(sym.name).unwrap_or("");
            let proto = symbols.proto_descriptor(sym.proto);
            by_sig
                .entry(format!("{name}{proto}"))
                .or_default()
                .push(m.id);
        }
    }

    let mut spans = Vec::new();
    let mut cursor = 0usize;
    let mut active: Option<(MethodId, usize)> = None;

    for line in text.split_inclusive('\n') {
        let line_start = cursor;
        cursor = cursor.saturating_add(line.len());
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix(".method ") {
            if let Some(sig) = rest.split_whitespace().last() {
                let unquoted = sig.replace('`', "");
                if let Some(list) = by_sig.get_mut(&unquoted) {
                    if !list.is_empty() {
                        let mid = list.remove(0);
                        active = Some((mid, line_start));
                    }
                }
            }
        } else if trimmed == ".end method" {
            if let Some((mid, start)) = active.take() {
                spans.push((
                    mid,
                    u32::try_from(start).unwrap_or(u32::MAX),
                    u32::try_from(cursor).unwrap_or(u32::MAX),
                ));
            }
        }
    }
    spans
}

fn collect_file_fallbacks(
    file: &MaterializedFile,
    plan: Option<&Plan>,
    reason_filter: Option<&str>,
    tier_filter: Option<Tier>,
    out: &mut Vec<FallbackEntry>,
) {
    let fallback_uid = file.units.first().copied().unwrap_or(UnitId(0));
    for m in &file.methods {
        if !m.has_code || m.hidden.is_some() {
            continue;
        }
        let unit_id = plan
            .and_then(|p| p.unit_of(m.class))
            .unwrap_or(fallback_uid);
        let verifier_rejected = file.verdicts.iter().find_map(|v| {
            if v.method == m.method {
                match &v.verdict {
                    Verdict::Rejected(rej) => Some(format!("{rej:?}").into_boxed_str()),
                    _ => None,
                }
            } else {
                None
            }
        });
        let is_fallback = m.tier > Tier::Statement || m.hollowed || verifier_rejected.is_some();
        if !is_fallback {
            continue;
        }
        if let Some(want_tier) = tier_filter {
            if m.tier != want_tier {
                continue;
            }
        }
        if let Some(want_reason) = reason_filter {
            let reason_match = m.reasons.iter().any(|r| r.contains(want_reason))
                || (want_reason == "hollowed" && m.hollowed)
                || verifier_rejected
                    .as_deref()
                    .is_some_and(|v| v.contains(want_reason));
            if !reason_match {
                continue;
            }
        }
        out.push(FallbackEntry {
            unit_id,
            file_key: file.file_key,
            rel_path: file.rel_path.clone(),
            method_id: m.method,
            class_id: m.class,
            descriptor: m.name.clone(),
            tier: m.tier,
            hollowed: m.hollowed,
            reasons: m.reasons.clone(),
            details: m.details.clone(),
            verifier_rejected,
        });
    }
}

fn extract_span_with_leading_line(
    text: &str,
    line_index: &LineIndex,
    start: u32,
    end: u32,
) -> String {
    let pos = line_index.offset_to_position(start);
    let line_start_u16 = line_index
        .line_utf16_starts()
        .get(pos.line as usize)
        .copied()
        .unwrap_or(start);
    let b_start = line_index.utf16_offset_to_byte(text, line_start_u16);
    let b_end = line_index.utf16_offset_to_byte(text, end);
    text.get(b_start..b_end).unwrap_or("").to_owned()
}

fn describe_nav_target(
    program: &Program<'_>,
    aliases: Option<&AliasTable>,
    target: NavTarget,
) -> (Box<str>, Box<str>) {
    let symbols = program.symbols();
    match target {
        NavTarget::Class(cid) => {
            if let Some(def) = program.get_class_by_id(cid) {
                let desc = symbols.type_desc(def.ty);
                let printed = aliases.map_or_else(
                    || descriptor_simple_name(desc).to_owned(),
                    |a| a.class_name(symbols, def.ty).simple.into_owned(),
                );
                (desc.into(), printed.into())
            } else {
                ("".into(), "".into())
            }
        }
        NavTarget::Type(ty) => {
            let desc = symbols.type_desc(ty);
            let printed = aliases.map_or_else(
                || descriptor_simple_name(desc).to_owned(),
                |a| a.class_name(symbols, ty).simple.into_owned(),
            );
            (desc.into(), printed.into())
        }
        NavTarget::Field(fid) => {
            let desc = symbols.field_descriptor(fid);
            let orig = symbols
                .get_field(fid)
                .and_then(|f| symbols.get_string(f.name))
                .unwrap_or("");
            let printed = aliases
                .and_then(|a| a.field(fid))
                .map_or(orig, |fa| fa.name.as_ref());
            (desc.into(), printed.into())
        }
        NavTarget::Method(mid) => {
            let desc = symbols.method_descriptor(mid);
            let orig = symbols
                .get_method(mid)
                .and_then(|m| symbols.get_string(m.name))
                .unwrap_or("");
            let printed = aliases
                .and_then(|a| a.method(mid))
                .map_or(orig, |ma| ma.name.as_ref());
            (desc.into(), printed.into())
        }
    }
}

fn format_local_key(method_desc: &str, span: &CachedLocalNavSpan) -> String {
    if span.is_param {
        if let Some(k) = span.param_index {
            return format!("{method_desc}#param:{k}");
        }
    }
    if let Some(cu) = span.def_at {
        return format!("{method_desc}#def:@0x{:04x}", cu.0);
    }
    format!("{method_desc}#local:{}", span.local.0)
}

fn is_dead_eval_session_error(msg: &str) -> bool {
    let lower = msg.to_ascii_lowercase();
    (lower.contains("eval session")
        && (lower.contains("unknown")
            || lower.contains("expired")
            || lower.contains("closed")
            || lower.contains("terminated")))
        || lower.contains("session expired")
        || lower.contains("session closed")
        || lower.contains("unknown session")
}

fn eval_target_to_override(target: &EvalMethodTarget) -> Result<EvalMethodOverride, ProjectError> {
    match target {
        EvalMethodTarget::FullDescriptor(raw) => {
            let trimmed = raw.trim();
            if trimmed.is_empty() {
                return Err(ProjectError::InvalidInput(
                    "method descriptor must not be empty".to_owned(),
                ));
            }
            Ok(EvalMethodOverride::FullDescriptor(trimmed.to_owned()))
        }
        EvalMethodTarget::ByClassAndName {
            class,
            name,
            descriptor,
        } => {
            let cls = class.trim();
            let nm = name.trim();
            if cls.is_empty() || nm.is_empty() {
                return Err(ProjectError::InvalidInput(
                    "method target `class` and `name` must not be empty".to_owned(),
                ));
            }
            let desc = descriptor
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned);
            Ok(EvalMethodOverride::ByClassAndName {
                class: cls.to_owned(),
                name: nm.to_owned(),
                descriptor: desc,
            })
        }
    }
}

fn build_eval_session_call_request(
    target: EvalMethodOverride,
    params: &EvalSessionCallParams,
) -> EvalSessionCallRequest {
    let max_fuel = if params.max_fuel == 0 {
        DEFAULT_EVAL_MAX_FUEL
    } else {
        params.max_fuel
    };
    let max_depth = if params.max_depth == 0 {
        DEFAULT_EVAL_MAX_DEPTH
    } else {
        params.max_depth.min(MAX_EVAL_DEPTH)
    };
    EvalSessionCallRequest {
        target,
        args: params.args.clone(),
        mocks: params.mocks.clone(),
        max_fuel,
        max_depth,
        use_jdk_helper: params.use_jdk_helper,
        trace_calls: params.trace_calls,
        caller: params.caller.clone(),
        options: EvalOptions {
            trace_limit: params.trace_limit,
            trace_program_only: params.trace_program_only,
            trace_include: params.trace_include.clone(),
            trace_exclude: params.trace_exclude.clone(),
            capture_calls: params.capture_calls.clone(),
            http_mocks: params.http_mocks.clone(),
            ..EvalOptions::default()
        },
    }
}

/// Owned, read-only APK metadata, `resources.arsc`, and `assets/` view exposed to
/// [`dexrs_plugin::EvalService`] during interactive sandbox evaluation and persistent sessions
/// (`docs/VM.md` §2–§3).
struct ServerApkContext {
    artifacts: Arc<[Artifact]>,
    canonical_input: PathBuf,
    manifest: Option<AndroidManifest>,
    signing_certs: OnceLock<Vec<Vec<u8>>>,
    resources: OnceLock<Result<Option<ResourceTable>, Box<str>>>,
    resources_ready: Arc<AtomicBool>,
}

impl ServerApkContext {
    /// Lazily parses `resources.arsc` once per project from snapshotted APK/ZIP artifacts or an
    /// unpacked directory (zero startup overhead on Level-1 open).
    fn resource_table_result(&self) -> Result<Option<&ResourceTable>, &str> {
        let cell = self.resources.get_or_init(|| {
            let res = (|| {
                for art in &*self.artifacts {
                    if art.kind() == ArtifactKind::Zip {
                        if let Some(parsed) = parse_resources_from_artifact(art) {
                            return parsed.map(Some).map_err(|e| e.to_string().into_boxed_str());
                        }
                    }
                }
                if self.canonical_input.is_dir() {
                    let arsc_path = self.canonical_input.join("resources.arsc");
                    if arsc_path.exists() {
                        return match read_bounded_regular_file(&arsc_path, MAX_ARSC_BYTES) {
                            Ok(raw) => parse_arsc(&raw)
                                .map(Some)
                                .map_err(|e| e.to_string().into_boxed_str()),
                            Err(e) => Err(e.to_string().into_boxed_str()),
                        };
                    }
                }
                Ok(None)
            })();
            self.resources_ready.store(true, Ordering::Release);
            res
        });
        match cell {
            Ok(opt) => Ok(opt.as_ref()),
            Err(e) => Err(e.as_ref()),
        }
    }

    fn resource_table(&self) -> Option<&ResourceTable> {
        self.resource_table_result().ok().flatten()
    }

    /// Lazily extracts and caches DER-encoded X.509 signing certificates once per project.
    fn signing_certs_cached(&self) -> &[Vec<u8>] {
        self.signing_certs
            .get_or_init(|| self.extract_signing_certs())
    }

    fn extract_signing_certs(&self) -> Vec<Vec<u8>> {
        // 1. Inspect open immutable APK/ZIP Artifact snapshots: prefer APK Signature Scheme
        //    v2/v3, falling back to v1 JAR signing (`META-INF/*.RSA` / `*.DSA` / `*.EC`).
        for art in &*self.artifacts {
            if art.kind() != ArtifactKind::Zip {
                continue;
            }
            let Some(zip) = art.zip() else {
                continue;
            };
            let cd_offset = zip.central_directory().start;
            let v2_v3 = extract_apk_sig_block_certs(art.bytes(), cd_offset);
            if !v2_v3.is_empty() {
                return v2_v3;
            }

            let mut v1_certs: Vec<Vec<u8>> = Vec::new();
            let mut scanned = 0usize;
            for entry in zip.entries().flatten() {
                if entry.is_dir() {
                    continue;
                }
                let name = entry.name();
                if !is_v1_sig_archive_entry(&name) {
                    continue;
                }
                scanned += 1;
                if scanned > MAX_SIGNING_CERT_FILES {
                    break;
                }
                if entry.uncompressed_size() > MAX_SIGNING_CERT_ENTRY_BYTES as u64 {
                    continue;
                }
                let mut budget = MAX_SIGNING_CERT_ENTRY_BYTES as u64;
                let Ok(data) = entry.read_within(&mut budget) else {
                    continue;
                };
                if data.len() > MAX_SIGNING_CERT_ENTRY_BYTES {
                    continue;
                }
                for cert in extract_pkcs7_certs(&data) {
                    if v1_certs.len() >= MAX_SIGNING_CERTS {
                        return v1_certs;
                    }
                    if !v1_certs.contains(&cert) {
                        v1_certs.push(cert);
                    }
                }
            }
            if !v1_certs.is_empty() {
                return v1_certs;
            }
        }

        // 2. Fallback for unpacked APK directories (`META-INF/*.RSA` / `*.DSA` / `*.EC`),
        //    rejecting symlinks and bounding each read to 1 MiB.
        if self.canonical_input.is_dir() {
            let meta_inf = self.canonical_input.join("META-INF");
            let Ok(root_meta) = fs::symlink_metadata(&meta_inf) else {
                return Vec::new();
            };
            if root_meta.file_type().is_symlink() || !root_meta.file_type().is_dir() {
                return Vec::new();
            }
            let Ok(canonical_meta_inf) = fs::canonicalize(&meta_inf) else {
                return Vec::new();
            };
            let Ok(rd) = fs::read_dir(&canonical_meta_inf) else {
                return Vec::new();
            };
            let mut candidates: BTreeSet<String> = BTreeSet::new();
            for entry in rd.flatten() {
                let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
                    continue;
                };
                if is_pkcs7_sig_filename(&name) {
                    push_capped_sorted(&mut candidates, &name, MAX_SIGNING_CERT_FILES);
                }
            }
            let mut certs: Vec<Vec<u8>> = Vec::new();
            for name in candidates {
                let full = meta_inf.join(&name);
                let Ok(meta) = fs::symlink_metadata(&full) else {
                    continue;
                };
                if meta.file_type().is_symlink()
                    || !meta.file_type().is_file()
                    || meta.len() > MAX_SIGNING_CERT_ENTRY_BYTES as u64
                {
                    continue;
                }
                let Ok(canonical_full) = fs::canonicalize(&full) else {
                    continue;
                };
                if !canonical_full.starts_with(&canonical_meta_inf) {
                    continue;
                }
                let Ok(raw) =
                    read_bounded_regular_file(&canonical_full, MAX_SIGNING_CERT_ENTRY_BYTES)
                else {
                    continue;
                };
                for cert in extract_pkcs7_certs(&raw) {
                    if certs.len() >= MAX_SIGNING_CERTS {
                        return certs;
                    }
                    if !certs.contains(&cert) {
                        certs.push(cert);
                    }
                }
            }
            return certs;
        }

        Vec::new()
    }
}

impl EvalApkContext for ServerApkContext {
    fn package_name(&self) -> Option<&str> {
        self.manifest
            .as_ref()
            .map(|m| m.package.as_ref())
            .filter(|p| !p.is_empty())
    }

    fn version_code(&self) -> Option<i64> {
        self.manifest.as_ref().and_then(|m| m.version_code)
    }

    fn min_sdk(&self) -> Option<u32> {
        self.manifest.as_ref().and_then(|m| m.min_sdk)
    }

    fn requested_permissions(&self) -> Option<Vec<String>> {
        self.manifest
            .as_ref()
            .map(AndroidManifest::eval_permissions)
    }

    fn manifest_components(&self) -> Vec<dexrs_plugin::EvalManifestComponent> {
        self.manifest
            .as_ref()
            .map_or_else(Vec::new, AndroidManifest::eval_components)
    }

    fn application_meta_data(&self) -> Vec<(String, dexrs_plugin::EvalMetaValue)> {
        self.manifest
            .as_ref()
            .map_or_else(Vec::new, |m| m.meta_data.clone())
    }

    fn application_icon(&self) -> Option<u32> {
        self.manifest.as_ref().and_then(|m| m.icon)
    }

    fn extract_native_libs(&self) -> Option<bool> {
        self.manifest.as_ref().and_then(|m| m.extract_native_libs)
    }

    fn version_name(&self) -> Option<&str> {
        self.manifest
            .as_ref()
            .and_then(|m| m.version_name.as_deref())
    }

    fn signing_certs(&self) -> Vec<Vec<u8>> {
        self.signing_certs_cached().to_vec()
    }

    fn native_lib(&self, filename: &str) -> Option<Vec<u8>> {
        if !is_valid_native_lib_filename(filename) {
            return None;
        }
        let archive_entry = format!("lib/arm64-v8a/{filename}");

        // 1. Read from open immutable APK/ZIP Artifact snapshots.
        for art in &*self.artifacts {
            if art.kind() != ArtifactKind::Zip {
                continue;
            }
            let Some(zip) = art.zip() else {
                continue;
            };
            let Ok(Some(entry)) = zip.find(archive_entry.as_bytes()) else {
                continue;
            };
            if entry.is_dir() || entry.uncompressed_size() > limits().native_lib_bytes as u64 {
                return None;
            }
            let mut budget = limits().native_lib_bytes as u64;
            let data = entry.read_within(&mut budget).ok()?;
            if data.len() > limits().native_lib_bytes {
                return None;
            }
            return Some(data.to_vec());
        }

        // 2. Fallback for unpacked APK directories (`lib/arm64-v8a/<filename>`), rejecting
        //    symlinks at every directory/file level.
        if self.canonical_input.is_dir() {
            let lib_dir = self.canonical_input.join("lib");
            let lib_meta = fs::symlink_metadata(&lib_dir).ok()?;
            if lib_meta.file_type().is_symlink() || !lib_meta.file_type().is_dir() {
                return None;
            }
            let abi_dir = lib_dir.join("arm64-v8a");
            let abi_meta = fs::symlink_metadata(&abi_dir).ok()?;
            if abi_meta.file_type().is_symlink() || !abi_meta.file_type().is_dir() {
                return None;
            }
            let canonical_abi_dir = fs::canonicalize(&abi_dir).ok()?;
            let full = abi_dir.join(filename);
            let file_meta = fs::symlink_metadata(&full).ok()?;
            if file_meta.file_type().is_symlink()
                || !file_meta.file_type().is_file()
                || file_meta.len() > limits().native_lib_bytes as u64
            {
                return None;
            }
            let canonical_full = fs::canonicalize(&full).ok()?;
            if !canonical_full.starts_with(&canonical_abi_dir) {
                return None;
            }
            return read_bounded_regular_file(&canonical_full, limits().native_lib_bytes).ok();
        }

        None
    }

    fn list_native_libs(&self) -> Vec<String> {
        let mut libs: BTreeSet<String> = BTreeSet::new();

        // 1. Scan open immutable APK/ZIP Artifact snapshots.
        for art in &*self.artifacts {
            if art.kind() != ArtifactKind::Zip {
                continue;
            }
            let Some(zip) = art.zip() else {
                continue;
            };
            for entry in zip.entries().flatten() {
                if entry.is_dir() {
                    continue;
                }
                let name = entry.name();
                if let Some(base) = name.strip_prefix("lib/arm64-v8a/") {
                    if is_valid_native_lib_filename(base) {
                        push_capped_sorted(&mut libs, base, MAX_NATIVE_LIBS_LIST);
                    }
                }
            }
        }
        if !libs.is_empty() {
            return libs.into_iter().collect();
        }

        // 2. Fallback for unpacked APK directories (`lib/arm64-v8a/`).
        if self.canonical_input.is_dir() {
            let lib_dir = self.canonical_input.join("lib");
            let Ok(lib_meta) = fs::symlink_metadata(&lib_dir) else {
                return Vec::new();
            };
            if lib_meta.file_type().is_symlink() || !lib_meta.file_type().is_dir() {
                return Vec::new();
            }
            let abi_dir = lib_dir.join("arm64-v8a");
            let Ok(abi_meta) = fs::symlink_metadata(&abi_dir) else {
                return Vec::new();
            };
            if abi_meta.file_type().is_symlink() || !abi_meta.file_type().is_dir() {
                return Vec::new();
            }
            let Ok(canonical_abi_dir) = fs::canonicalize(&abi_dir) else {
                return Vec::new();
            };
            let Ok(rd) = fs::read_dir(&canonical_abi_dir) else {
                return Vec::new();
            };
            for entry in rd.flatten() {
                let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
                    continue;
                };
                if !is_valid_native_lib_filename(&name) {
                    continue;
                }
                let full = abi_dir.join(&name);
                let Ok(meta) = fs::symlink_metadata(&full) else {
                    continue;
                };
                if meta.file_type().is_symlink() || !meta.file_type().is_file() {
                    continue;
                }
                push_capped_sorted(&mut libs, &name, MAX_NATIVE_LIBS_LIST);
            }
        }

        libs.into_iter().collect()
    }

    fn raw_resource(&self, res_id: u32) -> Option<Vec<u8>> {
        let table = self.resource_table()?;
        let mut cur_id = res_id;
        for _ in 0..8 {
            let val = table.get(cur_id)?.value.as_deref()?;
            if let Some(hex) = val.strip_prefix("@0x") {
                if hex.len() == 8 {
                    if let Ok(target_id) = u32::from_str_radix(hex, 16) {
                        if target_id == cur_id {
                            return None;
                        }
                        cur_id = target_id;
                        continue;
                    }
                }
            }
            return self.read_apk_entry(val);
        }
        None
    }

    fn read_apk_entry(&self, entry_path: &str) -> Option<Vec<u8>> {
        let normalized = validate_apk_entry_path(entry_path)?;

        // 1. Read from open immutable APK/ZIP Artifact snapshots.
        for art in &*self.artifacts {
            if art.kind() != ArtifactKind::Zip {
                continue;
            }
            let Some(zip) = art.zip() else {
                continue;
            };
            let Ok(Some(entry)) = zip.find(normalized.as_bytes()) else {
                continue;
            };
            if entry.is_dir() || entry.uncompressed_size() > MAX_APK_ENTRY_BYTES as u64 {
                return None;
            }
            let mut budget = MAX_APK_ENTRY_BYTES as u64;
            let data = entry.read_within(&mut budget).ok()?;
            if data.len() > MAX_APK_ENTRY_BYTES {
                return None;
            }
            return Some(data.to_vec());
        }

        // 2. Fallback for unpacked APK directories, rejecting symlinks at every level.
        if self.canonical_input.is_dir() {
            let canonical_root = fs::canonicalize(&self.canonical_input).ok()?;
            let segments: Vec<&str> = normalized.split('/').collect();
            let last_idx = segments.len().checked_sub(1)?;
            let mut full = self.canonical_input.clone();
            for (idx, seg) in segments.iter().enumerate() {
                full.push(seg);
                let meta = fs::symlink_metadata(&full).ok()?;
                if meta.file_type().is_symlink() {
                    return None;
                }
                if idx < last_idx {
                    if !meta.file_type().is_dir() {
                        return None;
                    }
                } else if !meta.file_type().is_file() || meta.len() > MAX_APK_ENTRY_BYTES as u64 {
                    return None;
                }
            }
            let canonical_full = fs::canonicalize(&full).ok()?;
            if !canonical_full.starts_with(&canonical_root) {
                return None;
            }
            return read_bounded_regular_file(&canonical_full, MAX_APK_ENTRY_BYTES).ok();
        }

        None
    }

    fn apk_entry_size(&self, entry_path: &str) -> Option<u64> {
        let normalized = validate_apk_entry_path(entry_path)?;

        // 1. Read uncompressed size directly from ZIP central directory metadata (zero decompression).
        for art in &*self.artifacts {
            if art.kind() != ArtifactKind::Zip {
                continue;
            }
            let Some(zip) = art.zip() else {
                continue;
            };
            let Ok(Some(entry)) = zip.find(normalized.as_bytes()) else {
                continue;
            };
            if entry.is_dir() {
                return None;
            }
            return Some(entry.uncompressed_size());
        }

        // 2. Fallback for unpacked APK directories: walk segments rejecting symlinks, canonicalize
        //    and prefix-check, then return filesystem metadata length (zero file reading).
        if self.canonical_input.is_dir() {
            let canonical_root = fs::canonicalize(&self.canonical_input).ok()?;
            let segments: Vec<&str> = normalized.split('/').collect();
            let last_idx = segments.len().checked_sub(1)?;
            let mut full = self.canonical_input.clone();
            let mut leaf_len = 0u64;
            for (idx, seg) in segments.iter().enumerate() {
                full.push(seg);
                let meta = fs::symlink_metadata(&full).ok()?;
                if meta.file_type().is_symlink() {
                    return None;
                }
                if idx < last_idx {
                    if !meta.file_type().is_dir() {
                        return None;
                    }
                } else if !meta.file_type().is_file() {
                    return None;
                } else {
                    leaf_len = meta.len();
                }
            }
            let canonical_full = fs::canonicalize(&full).ok()?;
            if !canonical_full.starts_with(&canonical_root) {
                return None;
            }
            return Some(leaf_len);
        }

        None
    }

    fn list_apk_entries(&self) -> Vec<String> {
        let mut entries: BTreeSet<String> = BTreeSet::new();

        // 1. Scan open immutable APK/ZIP Artifact snapshots.
        for art in &*self.artifacts {
            if art.kind() != ArtifactKind::Zip {
                continue;
            }
            let Some(zip) = art.zip() else {
                continue;
            };
            for entry in zip.entries().flatten() {
                if entry.is_dir() {
                    continue;
                }
                if let Some(normalized) = validate_apk_entry_path(&entry.name()) {
                    push_capped_sorted(&mut entries, &normalized, MAX_APK_ENTRIES_LIST);
                }
            }
        }
        if !entries.is_empty() {
            return entries.into_iter().collect();
        }

        // 2. Fallback for unpacked APK directories (symlink-safe recursive walk, depth <= 32).
        if self.canonical_input.is_dir() {
            if let Ok(canonical_root) = fs::canonicalize(&self.canonical_input) {
                walk_unpacked_apk_entries(&canonical_root, &canonical_root, "", 0, &mut entries);
            }
        }

        entries.into_iter().collect()
    }

    fn apk_bytes(&self) -> Option<&[u8]> {
        for art in &*self.artifacts {
            if art.kind() == ArtifactKind::Zip && art.zip().is_some() {
                let bytes = art.bytes();
                if bytes.len() <= limits().native_apk_bytes {
                    return Some(bytes);
                }
            }
        }
        None
    }

    fn dex_sources(&self) -> Option<Vec<EvalDexSource>> {
        let mut out = Vec::new();
        for art in &*self.artifacts {
            let entries = art.dex_entries().ok()?;
            for entry in entries {
                out.push(EvalDexSource {
                    label: entry.to_string(),
                    bytes: entry.bytes().to_vec(),
                    header_offset: entry.header_offset(),
                    art_loadable: entry.is_art_loadable(),
                });
            }
        }
        Some(out)
    }

    fn string_resource(&self, res_id: u32) -> Option<String> {
        let entry = self.resource_table()?.get(res_id)?;
        entry.value.as_deref().map(ToOwned::to_owned)
    }

    fn resource_entry(&self, res_id: u32) -> Option<dexrs_plugin::EvalResourceEntry> {
        self.resource_table()?
            .get(res_id)
            .map(ResourceEntry::to_eval)
    }

    fn resource_id(&self, name: &str, def_type: &str, def_pkg: &str) -> Option<u32> {
        self.resource_table()?
            .lookup_identifier(name, def_type, def_pkg)
    }

    fn read_asset(&self, path: &str) -> Option<Vec<u8>> {
        let (archive_entry, rel_parts) = normalize_eval_asset_path(path)?;

        // 1. Read from the open immutable APK/ZIP Artifact snapshot(s).
        for art in &*self.artifacts {
            if art.kind() != ArtifactKind::Zip {
                continue;
            }
            let Some(zip) = art.zip() else {
                continue;
            };
            let Ok(Some(entry)) = zip.find(archive_entry.as_bytes()) else {
                continue;
            };
            if entry.is_dir() || entry.uncompressed_size() > MAX_EVAL_ASSET_BYTES as u64 {
                return None;
            }
            let mut budget = MAX_EVAL_ASSET_BYTES as u64;
            let data = entry.read_within(&mut budget).ok()?;
            if data.len() > MAX_EVAL_ASSET_BYTES {
                return None;
            }
            return Some(data.to_vec());
        }

        // 2. Fallback for unpacked APK directories (strictly regular files under `assets/`).
        if self.canonical_input.is_dir() {
            let assets_root = self.canonical_input.join("assets");
            let root_meta = fs::symlink_metadata(&assets_root).ok()?;
            if root_meta.file_type().is_symlink() || !root_meta.file_type().is_dir() {
                return None;
            }
            let canonical_assets_root = fs::canonicalize(&assets_root).ok()?;
            let mut full = assets_root;
            let last_idx = rel_parts.len().checked_sub(1)?;
            for (idx, seg) in rel_parts.iter().enumerate() {
                full.push(seg);
                let meta = fs::symlink_metadata(&full).ok()?;
                if meta.file_type().is_symlink() {
                    return None;
                }
                if idx < last_idx {
                    if !meta.file_type().is_dir() {
                        return None;
                    }
                } else if !meta.file_type().is_file() || meta.len() > MAX_EVAL_ASSET_BYTES as u64 {
                    return None;
                }
            }
            let canonical_full = fs::canonicalize(&full).ok()?;
            if !canonical_full.starts_with(&canonical_assets_root) {
                return None;
            }
            return read_bounded_regular_file(&canonical_full, MAX_EVAL_ASSET_BYTES).ok();
        }

        None
    }
}

/// Validates a relative APK archive entry path (stripping an optional single leading `'/'`).
///
/// Rejects empty paths, lengths exceeding [`MAX_APK_ENTRY_PATH_BYTES`] (1024 bytes), NUL bytes,
/// backslashes, ASCII/Unicode control characters, Windows drive prefixes, empty segments, `.`,
/// `..`, and any non-[`Component::Normal`] path component.
fn validate_apk_entry_path(raw: &str) -> Option<String> {
    let stripped = raw.strip_prefix('/').unwrap_or(raw);
    if stripped.is_empty()
        || stripped.len() > MAX_APK_ENTRY_PATH_BYTES
        || stripped.contains('\0')
        || stripped.contains('\\')
        || stripped.chars().any(char::is_control)
        || (stripped
            .as_bytes()
            .first()
            .is_some_and(u8::is_ascii_alphabetic)
            && stripped.as_bytes().get(1) == Some(&b':'))
    {
        return None;
    }
    let mut seg_count = 0usize;
    for seg in stripped.split('/') {
        if seg.is_empty() || seg == "." || seg == ".." {
            return None;
        }
        seg_count += 1;
    }
    if seg_count == 0 {
        return None;
    }
    let mut normal_count = 0usize;
    for comp in Path::new(stripped).components() {
        match comp {
            Component::Normal(_) => normal_count += 1,
            _ => return None,
        }
    }
    if normal_count != seg_count {
        return None;
    }
    Some(stripped.to_owned())
}

/// Recursively lists regular files inside an unpacked APK directory without ever following
/// symlinks, bounded to `depth <= MAX_APK_WALK_DEPTH` and `MAX_APK_ENTRIES_LIST` sorted paths.
fn walk_unpacked_apk_entries(
    canonical_root: &Path,
    dir: &Path,
    rel_prefix: &str,
    depth: usize,
    entries: &mut BTreeSet<String>,
) {
    if depth > MAX_APK_WALK_DEPTH {
        return;
    }
    let Ok(rd) = fs::read_dir(dir) else {
        return;
    };
    for entry in rd.flatten() {
        let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
            continue;
        };
        let full = dir.join(&name);
        let Ok(meta) = fs::symlink_metadata(&full) else {
            continue;
        };
        if meta.file_type().is_symlink() {
            continue;
        }
        let rel = if rel_prefix.is_empty() {
            name
        } else {
            format!("{rel_prefix}/{name}")
        };
        let Some(normalized) = validate_apk_entry_path(&rel) else {
            continue;
        };
        if meta.file_type().is_dir() {
            if depth < MAX_APK_WALK_DEPTH {
                if let Ok(canonical_sub) = fs::canonicalize(&full) {
                    if canonical_sub.starts_with(canonical_root) {
                        walk_unpacked_apk_entries(
                            canonical_root,
                            &canonical_sub,
                            &normalized,
                            depth + 1,
                            entries,
                        );
                    }
                }
            }
        } else if meta.file_type().is_file() {
            push_capped_sorted(entries, &normalized, MAX_APK_ENTRIES_LIST);
        }
    }
}

/// Validates a relative asset path under `assets/`, rejecting drive prefixes (e.g. `C:secret`),
/// root `/`, `..`, `.`, empty segments, backslashes, NUL bytes, and any non-[`Component::Normal`]
/// path component. Returns `(archive_path, relative_segments)`.
fn normalize_eval_asset_path(raw: &str) -> Option<(String, Vec<&str>)> {
    if raw.is_empty()
        || raw.starts_with('/')
        || raw.contains('\\')
        || raw.contains('\0')
        || (raw.as_bytes().first().is_some_and(u8::is_ascii_alphabetic)
            && raw.as_bytes().get(1) == Some(&b':'))
    {
        return None;
    }
    let mut parts: Vec<&str> = Vec::new();
    for seg in raw.split('/') {
        if seg.is_empty() || seg == "." || seg == ".." {
            return None;
        }
        parts.push(seg);
    }
    if parts.is_empty() {
        return None;
    }
    let mut normal_count = 0usize;
    for comp in Path::new(raw).components() {
        match comp {
            Component::Normal(_) => normal_count += 1,
            _ => return None,
        }
    }
    if normal_count != parts.len() {
        return None;
    }
    let mut archive_path = String::from("assets/");
    archive_path.push_str(&parts.join("/"));
    Some((archive_path, parts))
}

/// Returns `true` if `filename` is a direct JAR v1 signature block filename (`*.RSA`, `*.DSA`,
/// or `*.EC`, ASCII case-insensitive) with a non-empty stem and no path separators.
fn is_pkcs7_sig_filename(filename: &str) -> bool {
    if filename.is_empty()
        || filename.contains('/')
        || filename.contains('\\')
        || filename.contains('\0')
    {
        return false;
    }
    let Some((stem, ext)) = filename.rsplit_once('.') else {
        return false;
    };
    !stem.is_empty()
        && (ext.eq_ignore_ascii_case("rsa")
            || ext.eq_ignore_ascii_case("dsa")
            || ext.eq_ignore_ascii_case("ec"))
}

/// Returns `true` if a ZIP entry name is a direct child `META-INF/*.RSA|*.DSA|*.EC`
/// (case-insensitive).
fn is_v1_sig_archive_entry(entry_name: &str) -> bool {
    let Some((dir, file)) = entry_name.split_once('/') else {
        return false;
    };
    dir.eq_ignore_ascii_case("META-INF") && is_pkcs7_sig_filename(file)
}

/// Validates a native library basename under `lib/arm64-v8a/`: rejects path separators,
/// `..`, NUL bytes, drive prefixes, lengths above 255, and names not ending in `.so`.
fn is_valid_native_lib_filename(filename: &str) -> bool {
    if filename.is_empty()
        || filename.len() > 255
        || filename.contains('/')
        || filename.contains('\\')
        || filename.contains("..")
        || filename.contains('\0')
        || (filename
            .as_bytes()
            .first()
            .is_some_and(u8::is_ascii_alphabetic)
            && filename.as_bytes().get(1) == Some(&b':'))
        || Path::new(filename)
            .extension()
            .is_none_or(|ext| ext != "so")
    {
        return false;
    }
    let mut comps = Path::new(filename).components();
    matches!(comps.next(), Some(Component::Normal(_))) && comps.next().is_none()
}

/// Inserts `item` into `set` while keeping at most `cap` lexicographically smallest items.
fn push_capped_sorted(set: &mut BTreeSet<String>, item: &str, cap: usize) {
    if cap == 0 || set.contains(item) {
        return;
    }
    if set.len() < cap {
        set.insert(item.to_owned());
    } else if let Some(last) = set.last() {
        if item < last.as_str() {
            set.pop_last();
            set.insert(item.to_owned());
        }
    }
}

fn resolve_class_desc(program: &Program<'_>, desc: &str) -> Option<ClassId> {
    let s = program.symbols();
    let ty = if desc.starts_with('L') && desc.ends_with(';') {
        s.lookup_type(desc)?
    } else {
        let formatted = format!("L{};", desc.replace('.', "/"));
        s.lookup_type(&formatted)?
    };
    program.class_id(ty)
}

fn resolve_field_descriptor(program: &Program<'_>, desc: &str) -> Option<FieldId> {
    let s = program.symbols();
    let fid = s.lookup_field_desc(desc).or_else(|| {
        let (cls, rest) = desc.split_once("->")?;
        let (name, fty) = rest.split_once(':')?;
        let cls_ty = s.lookup_type(cls)?;
        let field_ty = s.lookup_type(fty)?;
        s.lookup_field(cls_ty, name, field_ty)
    })?;
    if program.field_def(fid).is_some() {
        return Some(fid);
    }
    match program.resolve_field(fid) {
        Resolution::Defined { class, def }
        | Resolution::DefinedInSuper {
            found: class, def, ..
        } => program
            .get_class_by_id(class)
            .and_then(|c| c.fields.get(def))
            .map(|d| d.id),
        _ => Some(fid),
    }
}

fn parse_code_unit_str(raw: &str) -> Option<CodeUnit> {
    let s = raw.strip_prefix('@').unwrap_or(raw);
    if let Some(hex) = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) {
        u32::from_str_radix(hex, 16).ok().map(CodeUnit)
    } else {
        s.parse::<u32>().ok().map(CodeUnit)
    }
}

fn dotted_package(symbols: &dexrs_model::Symbols, ty: TypeId) -> String {
    symbols.package(ty).unwrap_or("").replace('/', ".")
}

fn descriptor_simple_name(desc: &str) -> &str {
    let trimmed = desc
        .strip_prefix('L')
        .and_then(|s| s.strip_suffix(';'))
        .unwrap_or(desc);
    trimmed.rsplit('/').next().unwrap_or(trimmed)
}

fn string_matches(
    text: &str,
    query: &str,
    q_lower: &str,
    mode: StringMatchMode,
    case_sensitive: bool,
    compiled_regex: Option<&PackageRegex>,
) -> bool {
    match mode {
        StringMatchMode::Contains => {
            if case_sensitive {
                text.contains(query)
            } else {
                text.to_lowercase().contains(q_lower)
            }
        }
        StringMatchMode::Prefix => {
            if case_sensitive {
                text.starts_with(query)
            } else {
                text.to_lowercase().starts_with(q_lower)
            }
        }
        StringMatchMode::Exact => {
            if case_sensitive {
                text == query
            } else {
                text.to_lowercase() == q_lower
            }
        }
        StringMatchMode::Glob => glob_match(query, text, case_sensitive),
        StringMatchMode::Regex => compiled_regex.is_some_and(|re| re.is_match(text)),
    }
}

fn encode_hex_lower(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len().saturating_mul(2));
    for &b in bytes {
        out.push(char::from(
            HEX.get(usize::from(b >> 4)).copied().unwrap_or(b'0'),
        ));
        out.push(char::from(
            HEX.get(usize::from(b & 0x0f)).copied().unwrap_or(b'0'),
        ));
    }
    out
}

fn encode_base64(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let lut = |idx: usize| char::from(TABLE.get(idx).copied().unwrap_or(b'A'));
    let mut out = String::with_capacity(bytes.len().div_ceil(3).saturating_mul(4));
    for chunk in bytes.chunks(3) {
        let b0 = usize::from(chunk.first().copied().unwrap_or(0));
        let b1 = usize::from(chunk.get(1).copied().unwrap_or(0));
        let b2 = usize::from(chunk.get(2).copied().unwrap_or(0));
        out.push(lut(b0 >> 2));
        out.push(lut(((b0 & 0x03) << 4) | (b1 >> 4)));
        if chunk.len() > 1 {
            out.push(lut(((b1 & 0x0f) << 2) | (b2 >> 6)));
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(lut(b2 & 0x3f));
        } else {
            out.push('=');
        }
    }
    out
}

fn package_matches_prefix(pkg: &str, filter: &str) -> bool {
    let norm = filter.trim_matches('.');
    if norm.is_empty() {
        return true;
    }
    pkg == norm
        || pkg
            .strip_prefix(norm)
            .is_some_and(|rest| rest.starts_with('.'))
}

fn paginate_vec<T>(mut all: Vec<T>, limit: usize, cursor: Option<&str>) -> PagedResult<T> {
    let total = all.len();
    let offset = cursor
        .and_then(|c| c.parse::<usize>().ok())
        .unwrap_or(0)
        .min(total);
    let take = if limit == 0 { total } else { limit };
    let end = offset.saturating_add(take).min(total);
    let items: Vec<T> = all.drain(offset..end).collect();
    let next_cursor = (end < total).then(|| end.to_string());
    PagedResult {
        items,
        total,
        next_cursor,
    }
}

fn default_sidecar_path(canonical_input: &Path) -> PathBuf {
    let mut os = canonical_input.as_os_str().to_os_string();
    os.push(".dexrs-project.json");
    PathBuf::from(os)
}

fn canonicalize_existing(path: &Path) -> Result<PathBuf, ProjectError> {
    fs::canonicalize(path).map_err(|source| ProjectError::Io {
        path: path.to_path_buf(),
        source,
    })
}

/// Canonicalizes `path` if it exists; otherwise canonicalizes its longest existing ancestor
/// and re-appends the remaining lexical components (essential for unmaterialized `src/...`
/// URIs during lazy `didOpen` recovery).
fn canonicalize_best_effort(path: &Path) -> PathBuf {
    if let Ok(canon) = fs::canonicalize(path) {
        return canon;
    }
    let mut suffix: Vec<std::ffi::OsString> = Vec::new();
    let mut cur = path;
    while !cur.exists() {
        let Some(name) = cur.file_name() else {
            return path.to_path_buf();
        };
        suffix.push(name.to_os_string());
        let Some(parent) = cur.parent() else {
            return path.to_path_buf();
        };
        if parent.as_os_str().is_empty() {
            return path.to_path_buf();
        }
        cur = parent;
    }
    let mut base = fs::canonicalize(cur).unwrap_or_else(|_| cur.to_path_buf());
    for seg in suffix.into_iter().rev() {
        base.push(seg);
    }
    base
}

fn parse_uri_or_path(uri_or_path: &str) -> Option<PathBuf> {
    if uri_or_path.len() >= 5
        && uri_or_path
            .get(..5)
            .is_some_and(|p| p.eq_ignore_ascii_case("file:"))
    {
        uri_to_path(uri_or_path).ok()
    } else if !uri_or_path.is_empty() {
        Some(PathBuf::from(uri_or_path))
    } else {
        None
    }
}

fn path_to_slash_string(path: &Path) -> String {
    let mut parts: Vec<String> = Vec::new();
    for comp in path.components() {
        if let Component::Normal(os) = comp {
            parts.push(os.to_string_lossy().into_owned());
        }
    }
    parts.join("/")
}

fn is_artifact_extension(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|ext| {
            ext.eq_ignore_ascii_case("apk")
                || ext.eq_ignore_ascii_case("dex")
                || ext.eq_ignore_ascii_case("jar")
                || ext.eq_ignore_ascii_case("zip")
                || ext.eq_ignore_ascii_case("aab")
        })
}

fn dir_has_dex_or_base_apk(dir: &Path) -> bool {
    let Ok(entries) = fs::read_dir(dir) else {
        return false;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
            if classes_dex_number(name.as_bytes()).is_some()
                || name.eq_ignore_ascii_case("base.apk")
            {
                return true;
            }
        }
    }
    false
}

fn hex_prefix_16(bytes: &[u8; 32]) -> String {
    let mut out = String::with_capacity(16);
    for &b in bytes.iter().take(8) {
        let _ = write!(out, "{b:02x}");
    }
    out
}

fn hex_full_64(bytes: &[u8; 32]) -> String {
    let mut out = String::with_capacity(64);
    for &b in bytes {
        let _ = write!(out, "{b:02x}");
    }
    out
}

fn now_unix_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn load_fixture_program(
        name: &str,
        target: OutputTarget,
    ) -> (Artifact, Arc<ClassSet>, DecompileOptions) {
        let path = dexrs_testkit::fixtures_dir().join(name);
        let bytes = fs::read(&path).unwrap();
        let artifact = Artifact::from_bytes(path, Bytes::from_vec(bytes)).unwrap();
        let (fw, _) = EMBEDDED_FRAMEWORK.as_ref().unwrap();
        let opts = DecompileOptions {
            target,
            nav: true,
            local_nav: true,
            ..DecompileOptions::default()
        };
        (artifact, Arc::clone(fw), opts)
    }

    fn assert_fast_matches_full(
        program: &Program<'_>,
        level1: &Level1Index,
        base_plan: &Arc<Plan>,
        plan_shell: &Plan,
        opts: &DecompileOptions,
        ur: &UserRenames,
        expect_fast: bool,
    ) {
        let hooks = Hooks::default();
        let fast =
            try_fast_replan_aliases(program, level1, base_plan, plan_shell, opts, ur, &hooks);
        if expect_fast {
            assert!(fast.is_some(), "expected fast path to succeed for {ur:?}");
        }
        let mut full_opts = opts.clone();
        full_opts.user_renames = Some(Arc::new(ur.clone()));
        let full = replan_aliases(program, plan_shell, &full_opts, &hooks);
        let full_diff = diff_alias_tables(base_plan.aliases(), full.aliases());

        if let Some((fast_plan, fast_diff)) = fast {
            assert_eq!(
                fast_plan.aliases(),
                full.aliases(),
                "fast AliasTable must match replan_aliases bit-for-bit for {ur:?}"
            );
            assert_eq!(
                fast_plan.env(),
                full.env(),
                "fast NameEnv must match replan_aliases bit-for-bit for {ur:?}"
            );
            assert_eq!(
                *fast_diff, full_diff,
                "fast ChangedAliasSymbols must match full diff for {ur:?}"
            );
        }
    }

    #[test]
    fn fast_replan_aliases_matches_full_replan_bit_for_bit_on_java_and_kotlin_fixtures() {
        let cases = [
            ("java-interfaces.dex", OutputTarget::Java),
            ("java-trycatch.dex", OutputTarget::Java),
            ("kotlin-basics.dex", OutputTarget::Kotlin),
        ];

        for (fixture_name, target) in cases {
            let (artifact, fw, opts) = load_fixture_program(fixture_name, target);
            let entries = artifact.dex_entries().unwrap();
            let mut program = Program::new();
            program.set_framework(&fw).unwrap();
            for entry in &entries {
                program
                    .add_dex(entry.name(), entry.open().unwrap(), Role::Primary)
                    .unwrap();
            }
            program.finish().unwrap();
            program.build_xrefs();

            let level1 = Level1Index::build(&program, &entries, Vec::new());
            let hooks = Hooks::default();
            let base = dexrs_decompile::plan(&program, &opts, &hooks);
            let shell = base
                .clone()
                .with_aliases_and_env(AliasTable::new(), NameEnv::new());
            let base_arc = Arc::new(base);
            let symbols = program.symbols();

            // 1. Test standalone top-level class rename.
            if let Some(cls) = program.classes().find(|c| {
                base_arc
                    .unit_of(c.id)
                    .and_then(|u| base_arc.unit(u))
                    .is_some_and(|up| up.top() == c.id)
                    && base_arc
                        .aliases()
                        .class(c.ty)
                        .is_none_or(|a| a.renamed_from.is_none())
            }) {
                let mut ur = UserRenames::new();
                ur.classes.insert(cls.id, "FastDiffRenamedClass".into());
                assert_fast_matches_full(&program, &level1, &base_arc, &shell, &opts, &ur, true);
            }

            // 2. Test field rename (and collision with another field on the same class if present).
            if let Some(cls) = program.classes().find(|c| !c.fields.is_empty()) {
                let f0 = cls.fields[0].id;
                let mut ur = UserRenames::new();
                ur.fields.insert(f0, "fastDiffField".into());
                assert_fast_matches_full(&program, &level1, &base_arc, &shell, &opts, &ur, true);

                // Colliding rename against a second field in the same class (disambiguation).
                if let Some(f1) = cls.fields.get(1) {
                    if let Some(f1_name) = symbols
                        .get_field(f1.id)
                        .and_then(|fs| symbols.get_string(fs.name))
                    {
                        let mut ur_col = UserRenames::new();
                        ur_col.fields.insert(f0, f1_name.into());
                        assert_fast_matches_full(
                            &program, &level1, &base_arc, &shell, &opts, &ur_col, false,
                        );
                    }
                }
            }

            // 3. Test method rename (including non-overridable and override-group methods).
            let mut tested_method = None;
            for cls in program.classes() {
                for m in &cls.methods {
                    let orig = symbols
                        .get_method(m.id)
                        .and_then(|ms| symbols.get_string(ms.name))
                        .unwrap_or("");
                    if orig == "<init>" || orig == "<clinit>" {
                        continue;
                    }
                    let mut ur = UserRenames::new();
                    ur.methods.insert(m.id, "fastDiffMethod".into());
                    assert_fast_matches_full(
                        &program, &level1, &base_arc, &shell, &opts, &ur, false,
                    );
                    if tested_method.is_none() {
                        tested_method = Some(m.id);
                    }
                }
            }

            // 4. Test combined class + field + method rename in one transaction.
            let mut combined = UserRenames::new();
            if let Some(cls) = program.classes().find(|c| {
                base_arc
                    .unit_of(c.id)
                    .and_then(|u| base_arc.unit(u))
                    .is_some_and(|up| up.top() == c.id)
            }) {
                combined.classes.insert(cls.id, "CombinedFastClass".into());
            }
            if let Some(f0) = program
                .classes()
                .find_map(|c| c.fields.first().map(|f| f.id))
            {
                combined.fields.insert(f0, "combinedFastField".into());
            }
            if let Some(mid) = tested_method {
                combined.methods.insert(mid, "combinedFastMethod".into());
            }
            if combined.has_plan_renames() {
                assert_fast_matches_full(
                    &program, &level1, &base_arc, &shell, &opts, &combined, false,
                );
            }
        }
    }
}
