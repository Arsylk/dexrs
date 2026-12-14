//! `dexrs eval`: interactive fuel-bounded sandbox evaluation of a single DEX method
//! (`docs/VM.md` §2–§3).
//!
//! Opens the artifact's DEX files joined to the embedded Android framework class set, builds a
//! lightweight read-only [`dexrs_plugin::EvalApkContext`] (for `assets/`, plus `AndroidManifest.xml` and
//! `resources.arsc` when the `server` feature is enabled), lazily starts the Protocol v2 JVM
//! helper on first stateful JDK call unless `--no-jdk-helper` is set, and runs
//! `dexrs_vm::eval_sandbox`.

#[cfg(feature = "vm")]
use std::collections::HashSet;
use std::fmt::Write as _;
use std::io::Write;
use std::path::{Path, PathBuf};
#[cfg(any(feature = "vm", test))]
use std::sync::atomic::{AtomicU64, Ordering};

#[cfg(feature = "vm")]
use dexrs_plugin::EvalMissingEnv;
use dexrs_plugin::json::JsonValue;
use dexrs_plugin::{
    EvalArtifact, EvalCallerOverride, EvalMethodOverride, EvalMock, EvalOverlay, EvalReport,
    EvalResponse, EvalSetupCall, EvalStatus, EvalWire, MemberRef, WireArray, WireValue,
    is_reference_descriptor, is_type_descriptor,
};

#[cfg(feature = "vm")]
use crate::commands::render::Safe;
use crate::jdkhelper::JdkChoice;
use crate::{Error, Result};

/// Default fuel budget for `dexrs eval`.
pub const DEFAULT_FUEL: u64 = 500_000;

/// Maximum fuel budget allowed for `dexrs eval`.
pub const MAX_FUEL: u64 = 10_000_000;

/// Default call-stack depth limit for `dexrs eval`.
pub const DEFAULT_DEPTH: usize = 16;

/// Maximum call-stack depth limit allowed for `dexrs eval`.
pub const MAX_DEPTH: usize = 64;

/// Maximum decoded byte length accepted for CLI `bytes:hex:` / `bytes:b64:` literals (4 MiB).
pub const MAX_CLI_BYTES: usize = 4 * 1024 * 1024;

/// Maximum element count accepted for CLI `ints:` literals (1 Mi elements).
pub const MAX_CLI_INTS: usize = 1_048_576;

/// Maximum element count accepted for CLI typed array literals (`ints:`, `longs:`, `shorts:`,
/// `chars:`, `booleans:`, `floats:`, `doubles:`, `strings:`; 1 Mi elements).
pub const MAX_CLI_ARRAY_ELEMENTS: usize = MAX_CLI_INTS;

/// Default maximum call-trace entries recorded when `--trace` is enabled without `--trace-limit`.
pub const DEFAULT_TRACE_LIMIT: usize = dexrs_plugin::DEFAULT_EVAL_TRACE_LIMIT;

/// Default Android API level used by interactive sandbox evaluation when neither `--min-sdk`
/// nor an APK manifest `minSdkVersion` is present.
pub const DEFAULT_SANDBOX_MIN_SDK: u32 = 21;

/// Maximum number of overlays accepted in a single evaluation.
pub const MAX_OVERLAY_COUNT: usize = 8;

/// Maximum raw byte length of a single `.dex` overlay (32 MiB).
pub const MAX_OVERLAY_DEX_BYTES: usize = 32 * 1024 * 1024;

/// Maximum byte length of a single `.java` overlay source (256 KiB).
pub const MAX_OVERLAY_JAVA_BYTES: usize = 256 * 1024;

/// Options of `dexrs eval`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EvalArgs {
    /// Input artifact: a DEX file, DEX container, or ZIP/APK archive.
    pub path: PathBuf,
    /// Full DEX method reference (`La/b;->foo(I)Ljava/lang/String;`).
    pub method: Option<String>,
    /// Alternative target lookup: class descriptor (`La/b;`) or dotted name (`a.b`).
    pub class: Option<String>,
    /// Alternative target lookup: method name.
    pub name: Option<String>,
    /// Alternative target lookup: optional method prototype descriptor (`(I)Ljava/lang/String;`).
    pub sig: Option<String>,
    /// Raw `--arg` values in declaration order (receiver first for instance methods).
    pub args: Vec<String>,
    /// Parsed `--mock` member stubs.
    pub mocks: Vec<EvalMock>,
    /// Declarative `--wire` method redirects (`target -> replacement`).
    pub wires: Vec<EvalWire>,
    /// Non-mutating `--overlay` `.dex` / `.java` files joined in memory.
    pub overlays: Vec<EvalOverlay>,
    /// Whether `android.util.Log` and `System.out`/`err` are silently stubbed (default `true`).
    pub silent_logging: bool,
    /// Fuel budget (default [`DEFAULT_FUEL`], capped at [`MAX_FUEL`]).
    pub fuel: u64,
    /// Call-stack depth limit (default [`DEFAULT_DEPTH`], capped at [`MAX_DEPTH`]).
    pub depth: usize,
    /// Include call trace entries in the output (`--trace`).
    pub trace: bool,
    /// Maximum call-trace entries recorded (`None` = unlimited, bounded only by `--fuel`;
    /// defaults to `Some(DEFAULT_TRACE_LIMIT)` = `Some(8_192)`).
    pub trace_limit: Option<usize>,
    /// Record only calls targeting program/overlay DEX methods (`--trace-program-only`).
    pub trace_program_only: bool,
    /// Pre-buffer trace include substring filters (`--trace-include`, repeatable).
    pub trace_include: Vec<String>,
    /// Pre-buffer trace exclude substring filters (`--trace-exclude`, repeatable; wins over include).
    pub trace_exclude: Vec<String>,
    /// Emit JSON matching [`EvalResponse`] (`--json`).
    pub json: bool,
    /// JVM helper selection (`--jdk <path>` or `--no-jdk-helper`).
    pub jdk: JdkChoice,
    /// Optional Android API minimum level for the JVM helper and overlay compilation (`--min-sdk <N>`).
    pub min_sdk: Option<u32>,
    /// Optional synthetic caller frame (`--caller <cls:method[:line]>`).
    pub caller: Option<EvalCallerOverride>,
    /// Optional Android device profile preset (`--device <pixel8pro|pixel5|s24ultra|xiaomi14>`).
    pub device: Option<String>,
    /// Bridge `System.loadLibrary` and `ACC_NATIVE` calls to `runidbg-cli` (`--runidbg`).
    pub use_runidbg: bool,
    /// Optional explicit path to `runidbg-cli` (`--runidbg-path <path>`, implies `--runidbg`).
    pub runidbg_path: Option<PathBuf>,
    /// Ordered setup calls run in the same stateful `SandboxSession` before `--method` (`--setup-call`).
    pub setup_calls: Vec<EvalSetupCall>,
    /// Optional directory where captured VFS files and dynamic DEX/JAR artifacts are dumped
    /// using flat sanitized filenames (`--dump-artifacts <dir>`).
    pub dump_artifacts: Option<PathBuf>,
    /// Accept a DEX file whose header checksum does not match its bytes (`--ignore-checksum`).
    pub ignore_checksum: bool,
}

impl EvalArgs {
    /// Creates default evaluation options for `path` and a full DEX method reference.
    pub fn new(path: impl Into<PathBuf>, method: impl Into<String>) -> Self {
        Self {
            path: path.into(),
            method: Some(method.into()),
            class: None,
            name: None,
            sig: None,
            args: Vec::new(),
            mocks: Vec::new(),
            wires: Vec::new(),
            overlays: Vec::new(),
            silent_logging: true,
            fuel: DEFAULT_FUEL,
            depth: DEFAULT_DEPTH,
            trace: false,
            trace_limit: Some(DEFAULT_TRACE_LIMIT),
            trace_program_only: false,
            trace_include: Vec::new(),
            trace_exclude: Vec::new(),
            json: false,
            jdk: JdkChoice::Auto,
            min_sdk: None,
            caller: None,
            device: None,
            use_runidbg: false,
            runidbg_path: None,
            setup_calls: Vec::new(),
            dump_artifacts: None,
            ignore_checksum: false,
        }
    }
}

/// Runs `dexrs eval` and writes either a human-readable summary or JSON (`--json`) to `out`.
///
/// # Errors
///
/// Returns [`Error::Usage`] when the `vm` feature is not compiled in or when arguments fail
/// validation; returns [`Error::Open`], [`Error::ChecksumMismatch`], [`Error::ClassNotFound`],
/// [`Error::ClassSetInput`], or [`Error::Io`] on input/output errors.
#[cfg(feature = "vm")]
pub fn eval(args: &EvalArgs, out: &mut dyn Write) -> Result<EvalResponse> {
    eval_report(args, out).map(|report| report.response)
}

/// Runs `dexrs eval`, writes output to `out`, and returns the full [`EvalReport`] including
/// structured `missing_env` diagnostics.
///
/// # Errors
///
/// Same error conditions as [`eval`].
#[cfg(feature = "vm")]
pub fn eval_report(args: &EvalArgs, out: &mut dyn Write) -> Result<EvalReport> {
    use dexrs_container::Artifact;
    use dexrs_model::{Program, Role};
    use dexrs_plugin::{EvalApkContext, EvalOptions, EvalRequest, JdkSession};

    use crate::jdkhelper::{ApiRange, CLASS_SET_API};

    let set = cached_embedded_framework().map_err(|reason| Error::ClassSetInput {
        input: "the embedded framework class set".to_owned(),
        reason,
    })?;
    let artifact = Artifact::open(&args.path)?;
    let entries = artifact.dex_entries()?;
    let apk_ctx = ArtifactApkContext::new(&artifact);
    let effective_min_sdk = args
        .min_sdk
        .or_else(|| apk_ctx.min_sdk())
        .unwrap_or(DEFAULT_SANDBOX_MIN_SDK);

    let overlay_dexes = if args.overlays.is_empty() {
        Vec::new()
    } else {
        load_overlays(&args.overlays, effective_min_sdk, &args.jdk).map_err(|reason| {
            Error::ClassSetInput {
                input: args.path.display().to_string(),
                reason,
            }
        })?
    };

    let mut program = Program::new();
    let model_error = |label: String, source: dexrs_model::Error| Error::ClassSet {
        path: label,
        source,
    };
    program
        .set_framework(set)
        .map_err(|e| model_error(args.path.display().to_string(), e))?;
    let mut target_classes = HashSet::new();
    for entry in &entries {
        let label = entry.to_string();
        let dex = entry.open().map_err(Error::Open)?;
        if !args.ignore_checksum {
            let stored = dex.header().checksum;
            let computed = dex.compute_checksum();
            if stored != computed {
                return Err(Error::ChecksumMismatch {
                    entry: label,
                    stored,
                    computed,
                });
            }
        }
        if !overlay_dexes.is_empty() {
            collect_dex_class_descriptors(&dex, &mut target_classes);
        }
        program
            .add_dex_with(&label, dex, Role::Primary, entry.is_art_loadable())
            .map_err(|e| model_error(label.clone(), e))?;
    }
    if !overlay_dexes.is_empty() {
        check_overlay_collisions(&target_classes, &overlay_dexes).map_err(|reason| {
            Error::ClassSetInput {
                input: args.path.display().to_string(),
                reason,
            }
        })?;
        for (label, bytes) in &overlay_dexes {
            let dex = dexrs_format::Dex::open(bytes).map_err(|e| Error::ClassSetInput {
                input: label.clone(),
                reason: format!("invalid overlay DEX: {e}"),
            })?;
            program
                .add_dex_with(label, dex, Role::Primary, true)
                .map_err(|e| model_error(label.clone(), e))?;
        }
    }
    program
        .finish()
        .map_err(|e| model_error(args.path.display().to_string(), e))?;

    let method = resolve_target_method(&program, args)?;
    let param_types = expected_arg_types(&program, method);
    let mut parsed_args = Vec::with_capacity(args.args.len());
    for (idx, raw) in args.args.iter().enumerate() {
        let expected = param_types.get(idx).map(String::as_str);
        parsed_args.push(parse_arg_value(raw, expected)?);
    }

    let use_jdk = args.jdk != JdkChoice::Off;
    let api = ApiRange {
        min: effective_min_sdk,
        max: CLASS_SET_API.max(effective_min_sdk),
    };
    let lazy_session = LazyJdkSession::new(args.jdk.clone(), api, args.json);
    let session: Option<&dyn JdkSession> = use_jdk.then_some(&lazy_session as &dyn JdkSession);

    let req = EvalRequest {
        method,
        args: parsed_args,
        mocks: args.mocks.clone(),
        max_fuel: args.fuel.min(MAX_FUEL),
        max_depth: args.depth.clamp(1, MAX_DEPTH),
        use_jdk_helper: use_jdk,
        trace_calls: args.trace,
        caller: args.caller.clone(),
    };
    // Overlays were already joined read-only into `program` above so target resolution
    // works for both APK methods and overlay probe entrypoints without double-compiling.
    let opts = EvalOptions {
        min_sdk: Some(effective_min_sdk),
        silent_logging: args.silent_logging,
        wires: args.wires.clone(),
        overlays: Vec::new(),
        target_method_override: None,
        device: args.device.clone(),
        use_runidbg: args.use_runidbg,
        runidbg_path: args.runidbg_path.clone(),
        setup_calls: args.setup_calls.clone(),
        trace_limit: args.trace_limit,
        trace_program_only: args.trace_program_only,
        trace_include: args.trace_include.clone(),
        trace_exclude: args.trace_exclude.clone(),
    };

    let lift = |m: dexrs_model::MethodId, fuel: &mut dexrs_ir::Fuel| {
        dexrs_lift::lift_method(&program, m, fuel).ok()
    };
    let report = run_sandbox_with_options(
        &program,
        &lift,
        session,
        Some(&apk_ctx),
        &req,
        &opts,
        &args.jdk,
    )
    .map_err(Error::Usage)?;

    let dumped_paths = match (&args.dump_artifacts, report.artifacts.is_empty()) {
        (Some(dir), false) => dump_artifacts_to_dir(dir, &report.artifacts)?,
        _ => Vec::new(),
    };

    if args.json {
        writeln!(
            out,
            "{}",
            eval_report_to_json_with_dumps(&report, &dumped_paths).to_json()
        )?;
    } else {
        write_human(&report, &dumped_paths, out)?;
    }
    Ok(report)
}

/// Stub when compiled without the `vm` feature (`--no-default-features`).
#[cfg(not(feature = "vm"))]
pub fn eval(_args: &EvalArgs, _out: &mut dyn Write) -> Result<EvalResponse> {
    Err(Error::Usage(
        "the `eval` command requires the `vm` cargo feature".to_owned(),
    ))
}

/// Stub when compiled without the `vm` feature (`--no-default-features`).
#[cfg(not(feature = "vm"))]
pub fn eval_report(_args: &EvalArgs, _out: &mut dyn Write) -> Result<EvalReport> {
    Err(Error::Usage(
        "the `eval` command requires the `vm` cargo feature".to_owned(),
    ))
}

/// Lazily-initialized Protocol v2 [`dexrs_plugin::JdkSession`] backed by [`crate::jdkhelper::JdkHelper`].
///
/// Pure DEX evaluations never touch this session and pay zero JVM startup cost. On the first
/// `open_session()` call, the helper process is started and cached for subsequent sessions until
/// dropped; a transient startup failure returns an error for that request without poisoning
/// future requests.
#[cfg(feature = "vm")]
pub(crate) struct LazyJdkSession {
    choice: JdkChoice,
    api: crate::jdkhelper::ApiRange,
    quiet: bool,
    helper: std::sync::Mutex<Option<crate::jdkhelper::JdkHelper>>,
}

#[cfg(feature = "vm")]
impl std::fmt::Debug for LazyJdkSession {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let initialized = self
            .helper
            .try_lock()
            .ok()
            .is_some_and(|guard| guard.is_some());
        f.debug_struct("LazyJdkSession")
            .field("choice", &self.choice)
            .field("api", &self.api)
            .field("quiet", &self.quiet)
            .field("initialized", &initialized)
            .finish()
    }
}

#[cfg(feature = "vm")]
impl LazyJdkSession {
    /// Creates a new uninitialized lazy session for `choice` and `api`.
    #[must_use]
    pub(crate) const fn new(
        choice: JdkChoice,
        api: crate::jdkhelper::ApiRange,
        quiet: bool,
    ) -> Self {
        Self {
            choice,
            api,
            quiet,
            helper: std::sync::Mutex::new(None),
        }
    }

    fn with_helper<T>(
        &self,
        f: impl FnOnce(&crate::jdkhelper::JdkHelper) -> std::result::Result<T, dexrs_plugin::JdkFailure>,
    ) -> std::result::Result<T, dexrs_plugin::JdkFailure> {
        let mut guard = self
            .helper
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if guard.is_none() {
            let log = if self.quiet {
                crate::jdkhelper::quiet_log()
            } else {
                crate::jdkhelper::stderr_log()
            };
            match crate::jdkhelper::start_helper(&self.choice, self.api, &log) {
                Ok(helper) => {
                    *guard = Some(helper);
                }
                Err(e) => {
                    let msg = e.to_string();
                    log(&format!("no JVM helper ({msg})"));
                    return Err(dexrs_plugin::JdkFailure::new(msg));
                }
            }
        }
        let Some(helper) = guard.as_ref() else {
            return Err(dexrs_plugin::JdkFailure::new("JVM helper unavailable"));
        };
        f(helper)
    }
}

#[cfg(feature = "vm")]
impl dexrs_plugin::JdkSession for LazyJdkSession {
    fn open_session(&self) -> std::result::Result<u64, dexrs_plugin::JdkFailure> {
        self.with_helper(dexrs_plugin::JdkSession::open_session)
    }

    fn call(
        &self,
        session: u64,
        req: &dexrs_plugin::SessionCall,
    ) -> std::result::Result<dexrs_plugin::SessionReply, dexrs_plugin::JdkFailure> {
        self.with_helper(|helper| helper.call(session, req))
    }

    fn close_session(&self, session: u64) -> std::result::Result<(), dexrs_plugin::JdkFailure> {
        let guard = self
            .helper
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        match guard.as_ref() {
            Some(helper) => helper.close_session(session),
            None => Ok(()),
        }
    }
}

/// Maximum bytes read from a single APK `assets/` entry (4 MiB).
#[cfg(feature = "vm")]
const MAX_ASSET_BYTES: u64 = 4 * 1024 * 1024;

/// Maximum bytes read from an arbitrary APK ZIP entry via `read_apk_entry` / `raw_resource`
/// (16 MiB, matching `dexrs-vm`'s `HEAP_LIMIT`).
#[cfg(feature = "vm")]
const MAX_APK_ENTRY_BYTES: u64 = 16 * 1024 * 1024;

/// Maximum byte length of a validated relative APK ZIP entry path.
#[cfg(any(feature = "vm", test))]
const MAX_APK_ENTRY_PATH_BYTES: usize = 1024;

/// Maximum number of relative regular-file paths returned by `list_apk_entries`.
#[cfg(feature = "vm")]
const MAX_APK_ENTRIES_LIST: usize = 4_096;

/// Maximum bytes read from a single APK `lib/arm64-v8a/*.so` native library (64 MiB).
#[cfg(feature = "vm")]
const MAX_NATIVE_LIB_BYTES: u64 = 64 * 1024 * 1024;

/// Maximum raw APK container bytes exposed via `EvalApkContext::apk_bytes` for native VFS
/// mounting (256 MiB).
#[cfg(feature = "vm")]
const MAX_MOUNTED_APK_BYTES: usize = 256 * 1024 * 1024;

/// Maximum number of native library names listed from `lib/arm64-v8a/`.
#[cfg(feature = "vm")]
const MAX_NATIVE_LIBS_LIST: usize = 256;

/// Maximum bytes read from a single v1 signing block entry under `META-INF/` (1 MiB).
#[cfg(feature = "vm")]
const MAX_SIGNING_CERT_ENTRY_BYTES: u64 = 1024 * 1024;

/// Maximum number of `META-INF/*.RSA` / `*.DSA` / `*.EC` files scanned for v1 signing certs.
#[cfg(feature = "vm")]
const MAX_SIGNING_CERT_FILES: usize = 16;

/// Maximum number of distinct DER X.509 signing certificates retained.
#[cfg(feature = "vm")]
const MAX_SIGNING_CERTS: usize = 16;

/// Lightweight read-only [`dexrs_plugin::EvalApkContext`] backed directly by a
/// [`dexrs_container::Artifact`].
#[cfg(feature = "vm")]
struct ArtifactApkContext<'a> {
    artifact: &'a dexrs_container::Artifact,
    package_name: Option<String>,
    version_code: Option<i64>,
    version_name: Option<String>,
    min_sdk: Option<u32>,
    signing_certs: std::sync::OnceLock<Vec<Vec<u8>>>,
    #[cfg(feature = "server")]
    resources: Option<dexrs_server::ResourceTable>,
}

#[cfg(feature = "vm")]
impl<'a> ArtifactApkContext<'a> {
    fn new(artifact: &'a dexrs_container::Artifact) -> Self {
        #[cfg(feature = "server")]
        {
            let manifest = dexrs_server::parse_manifest_from_artifact(artifact)
                .and_then(std::result::Result::ok);
            let package_name = manifest
                .as_ref()
                .and_then(|m| (!m.package.is_empty()).then(|| m.package.to_string()));
            let version_code = manifest.as_ref().and_then(|m| m.version_code);
            let version_name = manifest
                .as_ref()
                .and_then(|m| m.version_name.as_deref())
                .map(str::to_owned);
            let min_sdk = manifest.as_ref().and_then(|m| m.min_sdk);
            let resources = dexrs_server::parse_resources_from_artifact(artifact)
                .and_then(std::result::Result::ok);
            Self {
                artifact,
                package_name,
                version_code,
                version_name,
                min_sdk,
                signing_certs: std::sync::OnceLock::new(),
                resources,
            }
        }
        #[cfg(not(feature = "server"))]
        {
            Self {
                artifact,
                package_name: None,
                version_code: None,
                version_name: None,
                min_sdk: None,
                signing_certs: std::sync::OnceLock::new(),
            }
        }
    }

    fn extract_signing_certs(&self) -> Vec<Vec<u8>> {
        let Some(zip) = self.artifact.zip() else {
            return Vec::new();
        };
        let cd_offset = zip.central_directory().start;
        let v2_v3 = dexrs_plugin::extract_apk_sig_block_certs(self.artifact.bytes(), cd_offset);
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
            if entry.uncompressed_size() > MAX_SIGNING_CERT_ENTRY_BYTES {
                continue;
            }
            let mut budget = MAX_SIGNING_CERT_ENTRY_BYTES;
            let Ok(data) = entry.read_within(&mut budget) else {
                continue;
            };
            for cert in dexrs_plugin::extract_pkcs7_certs(&data) {
                if v1_certs.len() >= MAX_SIGNING_CERTS {
                    return v1_certs;
                }
                if !v1_certs.contains(&cert) {
                    v1_certs.push(cert);
                }
            }
        }
        v1_certs
    }
}

#[cfg(any(feature = "vm", test))]
fn is_v1_sig_archive_entry(name: &str) -> bool {
    let Some((dir, rest)) = name.split_once('/') else {
        return false;
    };
    if !dir.eq_ignore_ascii_case("META-INF")
        || rest.is_empty()
        || rest.contains('/')
        || rest.contains('\\')
        || rest.contains('\0')
    {
        return false;
    }
    let Some((stem, ext)) = rest.rsplit_once('.') else {
        return false;
    };
    !stem.is_empty()
        && (ext.eq_ignore_ascii_case("RSA")
            || ext.eq_ignore_ascii_case("DSA")
            || ext.eq_ignore_ascii_case("EC"))
}

#[cfg(feature = "vm")]
impl dexrs_plugin::EvalApkContext for ArtifactApkContext<'_> {
    fn package_name(&self) -> Option<&str> {
        self.package_name.as_deref()
    }

    fn version_code(&self) -> Option<i64> {
        self.version_code
    }

    fn version_name(&self) -> Option<&str> {
        self.version_name.as_deref()
    }

    fn min_sdk(&self) -> Option<u32> {
        self.min_sdk
    }

    fn signing_certs(&self) -> Vec<Vec<u8>> {
        self.signing_certs
            .get_or_init(|| self.extract_signing_certs())
            .clone()
    }

    fn native_lib(&self, filename: &str) -> Option<Vec<u8>> {
        if !crate::commands::runidbg::is_valid_native_lib_filename(filename) {
            return None;
        }
        let full = format!("lib/arm64-v8a/{filename}");
        let zip = self.artifact.zip()?;
        let entry = zip.find(full.as_bytes()).ok()??;
        if entry.is_dir() || entry.uncompressed_size() > MAX_NATIVE_LIB_BYTES {
            return None;
        }
        let mut budget = MAX_NATIVE_LIB_BYTES;
        let data = entry.read_within(&mut budget).ok()?;
        Some(data.into_owned())
    }

    fn list_native_libs(&self) -> Vec<String> {
        let Some(zip) = self.artifact.zip() else {
            return Vec::new();
        };
        let mut libs = std::collections::BTreeSet::new();
        for entry in zip.entries().flatten() {
            if entry.is_dir() {
                continue;
            }
            let name = entry.name();
            if let Some(base) = name.strip_prefix("lib/arm64-v8a/") {
                if crate::commands::runidbg::is_valid_native_lib_filename(base) {
                    libs.insert(base.to_owned());
                    if libs.len() >= MAX_NATIVE_LIBS_LIST {
                        break;
                    }
                }
            }
        }
        libs.into_iter().collect()
    }

    fn dex_sources(&self) -> Option<Vec<dexrs_plugin::EvalDexSource>> {
        let entries = self.artifact.dex_entries().ok()?;
        let mut out = Vec::with_capacity(entries.len());
        for entry in entries {
            out.push(dexrs_plugin::EvalDexSource {
                label: entry.to_string(),
                bytes: entry.bytes().to_vec(),
                header_offset: entry.header_offset(),
                art_loadable: entry.is_art_loadable(),
            });
        }
        Some(out)
    }

    fn string_resource(&self, res_id: u32) -> Option<String> {
        #[cfg(feature = "server")]
        {
            self.resources
                .as_ref()?
                .get(res_id)
                .and_then(|entry| entry.value.as_deref())
                .map(str::to_owned)
        }
        #[cfg(not(feature = "server"))]
        {
            let _ = res_id;
            None
        }
    }

    fn read_asset(&self, path: &str) -> Option<Vec<u8>> {
        let rel = sanitize_asset_rel_path(path)?;
        let full = format!("assets/{rel}");
        let zip = self.artifact.zip()?;
        let entry = zip.find(full.as_bytes()).ok()??;
        if entry.is_dir() || entry.uncompressed_size() > MAX_ASSET_BYTES {
            return None;
        }
        let mut budget = MAX_ASSET_BYTES;
        let data = entry.read_within(&mut budget).ok()?;
        Some(data.into_owned())
    }

    fn raw_resource(&self, res_id: u32) -> Option<Vec<u8>> {
        let mut cur_id = res_id;
        for _ in 0..8 {
            let val = self.string_resource(cur_id)?;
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
            return self.read_apk_entry(&val);
        }
        None
    }

    fn read_apk_entry(&self, entry_path: &str) -> Option<Vec<u8>> {
        let normalized = validate_apk_entry_path(entry_path)?;
        let zip = self.artifact.zip()?;
        let entry = zip.find(normalized.as_bytes()).ok()??;
        if entry.is_dir() || entry.uncompressed_size() > MAX_APK_ENTRY_BYTES {
            return None;
        }
        let mut budget = MAX_APK_ENTRY_BYTES;
        let data = entry.read_within(&mut budget).ok()?;
        if data.len() as u64 > MAX_APK_ENTRY_BYTES {
            return None;
        }
        Some(data.into_owned())
    }

    fn apk_entry_size(&self, entry_path: &str) -> Option<u64> {
        let normalized = validate_apk_entry_path(entry_path)?;
        let zip = self.artifact.zip()?;
        let entry = zip.find(normalized.as_bytes()).ok()??;
        if entry.is_dir() {
            return None;
        }
        Some(entry.uncompressed_size())
    }

    fn list_apk_entries(&self) -> Vec<String> {
        let Some(zip) = self.artifact.zip() else {
            return Vec::new();
        };
        let mut entries = std::collections::BTreeSet::new();
        for entry in zip.entries().flatten() {
            if entry.is_dir() {
                continue;
            }
            let name = entry.name();
            let Some(normalized) = validate_apk_entry_path(&name) else {
                continue;
            };
            if entries.len() < MAX_APK_ENTRIES_LIST {
                entries.insert(normalized.to_owned());
            } else if entries.last().is_some_and(|max| normalized < max.as_str()) {
                entries.insert(normalized.to_owned());
                if entries.len() > MAX_APK_ENTRIES_LIST {
                    let _ = entries.pop_last();
                }
            }
        }
        entries.into_iter().collect()
    }

    fn apk_bytes(&self) -> Option<&[u8]> {
        if self.artifact.zip().is_some() && self.artifact.bytes().len() <= MAX_MOUNTED_APK_BYTES {
            Some(self.artifact.bytes())
        } else {
            None
        }
    }
}

/// Validates a relative APK ZIP entry path (stripping an optional single leading `'/'`),
/// rejecting empty paths, paths exceeding [`MAX_APK_ENTRY_PATH_BYTES`] (1024 bytes), NUL bytes,
/// backslashes, control characters, Windows drive prefixes, empty segments, `.`, `..`, and any
/// non-`Normal` path component.
#[cfg(any(feature = "vm", test))]
fn validate_apk_entry_path(raw: &str) -> Option<&str> {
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
            std::path::Component::Normal(_) => normal_count += 1,
            _ => return None,
        }
    }
    (normal_count == seg_count).then_some(stripped)
}

/// Validates an APK `assets/` relative path, rejecting drive prefixes (`C:secret`), traversal
/// (`..`), `.`, empty segments, leading slashes, backslashes, NUL bytes, and any non-`Normal`
/// path component.
#[cfg(any(feature = "vm", test))]
fn sanitize_asset_rel_path(path: &str) -> Option<&str> {
    if path.is_empty()
        || path.starts_with('/')
        || path.contains('\\')
        || path.contains('\0')
        || (path.as_bytes().first().is_some_and(u8::is_ascii_alphabetic)
            && path.as_bytes().get(1) == Some(&b':'))
        || path
            .split('/')
            .any(|seg| seg.is_empty() || seg == "." || seg == "..")
    {
        return None;
    }
    let mut has_any = false;
    for comp in std::path::Path::new(path).components() {
        match comp {
            std::path::Component::Normal(_) => has_any = true,
            _ => return None,
        }
    }
    has_any.then_some(path)
}

/// Decodes Java-style `\uXXXX` Unicode escapes (including UTF-16 surrogate pairs) inside `s`.
///
/// Strings without `\u` pass through unchanged. Returns an error on truncated or non-hex `\u`
/// escapes and unpaired UTF-16 surrogates.
pub fn unescape_java_unicode(s: &str) -> std::result::Result<String, String> {
    if !s.contains("\\u") {
        return Ok(s.to_owned());
    }
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(idx) = rest.find("\\u") {
        let (prefix, after_prefix) = rest.split_at(idx);
        out.push_str(prefix);
        let hex_start = after_prefix.strip_prefix("\\u").unwrap_or("");
        let (code, tail) = parse_unicode_hex4(hex_start, s)?;
        if (0xD800..=0xDBFF).contains(&code) {
            let Some(low_hex) = tail.strip_prefix("\\u") else {
                return Err(format!(
                    "malformed Unicode escape in `{s}`: unpaired high surrogate \\u{code:04x}"
                ));
            };
            let (low, tail2) = parse_unicode_hex4(low_hex, s)?;
            if !(0xDC00..=0xDFFF).contains(&low) {
                return Err(format!(
                    "malformed Unicode escape in `{s}`: expected low surrogate after \\u{code:04x}, got \\u{low:04x}"
                ));
            }
            let cp = 0x10000 + (((u32::from(code) - 0xD800) << 10) | (u32::from(low) - 0xDC00));
            let ch = char::from_u32(cp)
                .ok_or_else(|| format!("invalid Unicode scalar value U+{cp:04X} in `{s}`"))?;
            out.push(ch);
            rest = tail2;
        } else if (0xDC00..=0xDFFF).contains(&code) {
            return Err(format!(
                "malformed Unicode escape in `{s}`: unpaired low surrogate \\u{code:04x}"
            ));
        } else {
            let ch = char::from_u32(u32::from(code))
                .ok_or_else(|| format!("invalid Unicode code point \\u{code:04x} in `{s}`"))?;
            out.push(ch);
            rest = tail;
        }
    }
    out.push_str(rest);
    Ok(out)
}

fn parse_unicode_hex4<'a>(
    input: &'a str,
    orig: &str,
) -> std::result::Result<(u16, &'a str), String> {
    let Some(hex) = input.get(..4) else {
        return Err(format!(
            "malformed `\\u` Unicode escape in `{orig}`: expected 4 hex digits"
        ));
    };
    if !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(format!(
            "malformed `\\u{hex}` Unicode escape in `{orig}`: expected 4 hex digits"
        ));
    }
    let code = u16::from_str_radix(hex, 16)
        .map_err(|_| format!("malformed `\\u{hex}` Unicode escape in `{orig}`"))?;
    Ok((code, input.get(4..).unwrap_or("")))
}

/// Formats non-ASCII and ASCII control characters in `s` as `\uXXXX` (using UTF-16 surrogate pairs
/// for supplementary-plane scalar values).
#[must_use]
pub fn escape_non_ascii_unicode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        if ch.is_ascii() && !ch.is_ascii_control() {
            out.push(ch);
        } else {
            let mut buf = [0u16; 2];
            for unit in ch.encode_utf16(&mut buf) {
                let _ = write!(out, "\\u{unit:04x}");
            }
        }
    }
    out
}

/// Maps common Cyrillic and Greek homoglyph lookalikes used by obfuscators (as well as ASCII
/// letters) to a lowercase ASCII confusable skeleton for method-name suggestions.
#[must_use]
pub fn confusable_skeleton(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        let mapped = match ch {
            // Cyrillic & Greek homoglyph lookalikes grouped by lowercase ASCII target
            '\u{0430}' | '\u{0410}' | '\u{0391}' | '\u{03B1}' => Some('a'), // а, А, Α, α
            '\u{0412}' | '\u{0432}' | '\u{042C}' | '\u{044C}' | '\u{0411}' | '\u{0392}' => {
                Some('b')
            } // В, в, Ь, ь, Б, Β
            '\u{0441}' | '\u{0421}' => Some('c'),                           // с, С
            '\u{0414}' => Some('d'),                                        // Д
            '\u{0435}' | '\u{0415}' | '\u{0395}' | '\u{03B5}' => Some('e'), // е, Е, Ε, ε
            '\u{041D}' | '\u{043D}' | '\u{0397}' => Some('h'),              // Н, н, Η
            '\u{0456}' | '\u{0406}' | '\u{0399}' | '\u{03B9}' => Some('i'), // і, І, Ι, ι
            '\u{0458}' | '\u{0408}' => Some('j'),                           // ј, Ј
            '\u{041A}' | '\u{043A}' | '\u{039A}' | '\u{03BA}' => Some('k'), // К, к, Κ, κ
            '\u{041C}' | '\u{043C}' | '\u{039C}' => Some('m'),              // М, м, Μ
            '\u{039D}' => Some('n'),                                        // Ν
            '\u{043E}' | '\u{041E}' | '\u{039F}' | '\u{03BF}' => Some('o'), // о, О, Ο, ο
            '\u{0440}' | '\u{0420}' | '\u{03A1}' | '\u{03C1}' => Some('p'), // р, Р, Ρ, ρ
            '\u{0433}' => Some('r'),                                        // г
            '\u{0455}' | '\u{0405}' => Some('s'),                           // ѕ, Ѕ
            '\u{0422}' | '\u{0442}' | '\u{03A4}' | '\u{03C4}' => Some('t'), // Т, т, Τ, τ
            '\u{03C5}' => Some('u'),                                        // υ
            '\u{03BD}' => Some('v'),                                        // ν
            '\u{03C9}' => Some('w'),                                        // ω
            '\u{0445}' | '\u{0425}' | '\u{03A7}' | '\u{03C7}' => Some('x'), // х, Х, Χ, χ
            '\u{0443}' | '\u{0423}' | '\u{03A5}' => Some('y'),              // у, У, Υ
            '\u{0396}' => Some('z'),                                        // Ζ
            '\u{0417}' | '\u{0437}' => Some('3'),                           // З, з
            _ => None,
        };
        if let Some(ascii) = mapped {
            out.push(ascii);
        } else if ch.is_ascii() {
            out.push(ch.to_ascii_lowercase());
        } else {
            for lc in ch.to_lowercase() {
                out.push(lc);
            }
        }
    }
    out
}

#[cfg(feature = "vm")]
fn format_method_suggestions(
    program: &dexrs_model::Program<'_>,
    cd: &dexrs_model::ClassDef,
    queried_name: &str,
) -> Option<String> {
    const MAX_SUGGESTIONS: usize = 5;
    let syms = program.symbols();
    let want_skel = confusable_skeleton(queried_name);
    let allow_special = queried_name.starts_with('<');

    let mut skel_non_ascii: Vec<(dexrs_model::MethodId, &str)> = Vec::new();
    let mut skel_ascii: Vec<(dexrs_model::MethodId, &str)> = Vec::new();
    let mut other_non_ascii: Vec<(dexrs_model::MethodId, &str)> = Vec::new();

    for md in &cd.methods {
        let Some(ms) = syms.get_method(md.id) else {
            continue;
        };
        let Some(m_name) = syms.get_string(ms.name) else {
            continue;
        };
        if !allow_special && (m_name == "<init>" || m_name == "<clinit>") {
            continue;
        }
        let is_non_ascii = !m_name.is_ascii();
        if confusable_skeleton(m_name) == want_skel {
            if is_non_ascii {
                skel_non_ascii.push((md.id, m_name));
            } else {
                skel_ascii.push((md.id, m_name));
            }
        } else if is_non_ascii && other_non_ascii.len() < MAX_SUGGESTIONS {
            other_non_ascii.push((md.id, m_name));
        }
    }

    let mut chosen: Vec<(dexrs_model::MethodId, &str)> = Vec::new();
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
            let full_desc = syms.method_descriptor(mid);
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

#[cfg(feature = "vm")]
fn full_descriptor_suggestions(program: &dexrs_model::Program<'_>, desc: &str) -> String {
    let Some((class_part, rest)) = desc.split_once("->") else {
        return String::new();
    };
    let name_part = rest.split_once('(').map_or(rest, |(name, _)| name);
    let Some(cid) = crate::commands::decompile::find_class(program, class_part) else {
        return String::new();
    };
    let cd = program.class_by_id(cid);
    format_method_suggestions(program, cd, name_part).unwrap_or_default()
}

#[cfg(feature = "vm")]
fn resolve_target_method(
    program: &dexrs_model::Program<'_>,
    args: &EvalArgs,
) -> Result<dexrs_model::MethodId> {
    if let Some(method_ref) = &args.method {
        let desc = method_ref.trim();
        if desc.is_empty() {
            return Err(Error::Usage(
                "--method needs a non-empty DEX method reference".to_owned(),
            ));
        }
        let mid = program.symbols().lookup_method_desc(desc).ok_or_else(|| {
            let hint = full_descriptor_suggestions(program, desc);
            Error::ClassSetInput {
                input: args.path.display().to_string(),
                reason: format!("method {desc} not found{hint}"),
            }
        })?;
        if program.method_def(mid).is_none() {
            return Err(Error::ClassSetInput {
                input: args.path.display().to_string(),
                reason: format!("method {desc} is not defined in DEX"),
            });
        }
        return Ok(mid);
    }
    let Some(class_name) = args.class.as_deref().map(str::trim) else {
        return Err(Error::Usage(
            "eval needs --method <ref> or --class <name> --name <method>".to_owned(),
        ));
    };
    let Some(method_name) = args.name.as_deref().map(str::trim) else {
        return Err(Error::Usage(
            "eval with --class also needs --name <method>".to_owned(),
        ));
    };
    let cid = crate::commands::decompile::find_class(program, class_name).ok_or_else(|| {
        Error::ClassNotFound {
            class: class_name.to_owned(),
        }
    })?;
    let cd = program.class_by_id(cid);
    let syms = program.symbols();
    let want_sig = args.sig.as_deref().map(str::trim);
    let mut matches: Vec<(dexrs_model::MethodId, String)> = Vec::new();
    for md in &cd.methods {
        let Some(ms) = syms.get_method(md.id) else {
            continue;
        };
        if syms.get_string(ms.name) != Some(method_name) {
            continue;
        }
        let proto = syms.proto_descriptor(ms.proto);
        if let Some(sig) = want_sig {
            if proto != sig {
                continue;
            }
        }
        matches.push((md.id, proto));
    }
    match matches.as_slice() {
        [] => {
            let hint = format_method_suggestions(program, cd, method_name).unwrap_or_default();
            Err(Error::ClassSetInput {
                input: args.path.display().to_string(),
                reason: format!(
                    "method {class_name}->{method_name}{} not found{hint}",
                    want_sig.unwrap_or("")
                ),
            })
        }
        [(id, _)] => Ok(*id),
        many => {
            let sigs: Vec<&str> = many.iter().map(|(_, p)| p.as_str()).collect();
            Err(Error::Usage(format!(
                "method `{method_name}` on `{class_name}` is overloaded; specify --sig <proto> \
                 (candidates: {})",
                sigs.join(", ")
            )))
        }
    }
}

#[cfg(feature = "vm")]
fn expected_arg_types(
    program: &dexrs_model::Program<'_>,
    method: dexrs_model::MethodId,
) -> Vec<String> {
    let syms = program.symbols();
    let Some(ms) = syms.get_method(method) else {
        return Vec::new();
    };
    let proto = syms.proto_descriptor(ms.proto);
    let Some((params, _)) = dexrs_ir::split_method_descriptor(&proto) else {
        return Vec::new();
    };
    let is_instance = program
        .method_def(method)
        .and_then(|(cd, idx)| cd.methods.get(idx))
        .is_some_and(|md| !md.access.is_static());
    let mut out = Vec::with_capacity(params.len() + usize::from(is_instance));
    if is_instance {
        out.push(syms.type_desc(ms.class).to_owned());
    }
    out.extend(params.into_iter().map(str::to_owned));
    out
}

/// Pre-validates a CLI `--arg` literal before the target method's parameter descriptors are
/// resolved.
///
/// Explicit typed prefixes (`z:`, `b:`, `s:`, `c:`, `i:`, `j:`, `f:`, `d:`, `str:`, `bytes:hex:`,
/// `bytes:b64:`, `ints:`, `null:`, `unknown:`) and quoted strings are validated strictly right
/// away; bare literals that depend on the resolved parameter type (such as bare floats `1.5`,
/// bare longs `3000000000`, or bare/single-quoted chars `'A'`) are accepted here if they are valid
/// for at least one primitive type and then strictly checked against `expected_ty` in [`eval`].
///
/// # Errors
///
/// Returns [`Error::Usage`] when `raw` has an invalid explicit prefix or cannot be parsed under
/// any supported bare literal type.
pub fn validate_cli_arg(raw: &str) -> Result<()> {
    if raw == "null" || raw.starts_with('"') || has_explicit_arg_prefix(raw) {
        let _ = parse_arg_value(raw, None)?;
        return Ok(());
    }
    for expected in [None, Some("J"), Some("D"), Some("F"), Some("C")] {
        if parse_arg_value(raw, expected).is_ok() {
            return Ok(());
        }
    }
    let _ = parse_arg_value(raw, None)?;
    Ok(())
}

fn has_explicit_arg_prefix(raw: &str) -> bool {
    const PREFIXES: &[&str] = &[
        "null:",
        "unknown:",
        "z:",
        "b:",
        "s:",
        "c:",
        "i:",
        "j:",
        "f:",
        "d:",
        "str:",
        "bytes:hex:",
        "bytes:b64:",
        "ints:",
        "longs:",
        "shorts:",
        "chars:",
        "booleans:",
        "floats:",
        "doubles:",
        "strings:",
    ];
    PREFIXES.iter().any(|p| raw.starts_with(p))
}

/// Parses `--trace-limit <N|0|none|unlimited>` into `Option<usize>` (`None` = unlimited).
///
/// # Errors
///
/// Returns [`Error::Usage`] when `raw` is not a non-negative integer, `none`, or `unlimited`.
pub fn parse_trace_limit(raw: &str) -> Result<Option<usize>> {
    let trimmed = raw.trim();
    if trimmed.eq_ignore_ascii_case("none") || trimmed.eq_ignore_ascii_case("unlimited") {
        return Ok(None);
    }
    let n: usize = trimmed.parse().map_err(|_| {
        Error::Usage(format!(
            "--trace-limit needs a non-negative integer, `0`, `none`, or `unlimited`, not `{raw}`"
        ))
    })?;
    if n == 0 { Ok(None) } else { Ok(Some(n)) }
}

/// Parses one CLI `--arg` or `--mock` value literal into a [`WireValue`].
///
/// Supported forms:
/// - `null` or `null:<Ldesc;>`
/// - `unknown:<desc>`
/// - `z:true|false`, `b:<i8>`, `s:<i16>`, `c:<char|u16>`, `i:<i32>`, `j:<i64>`, `f:<f32>`, `d:<f64>`
/// - `str:<text>`
/// - `bytes:hex:<hex>`, `bytes:b64:<b64>`
/// - `ints:<1,2,3>`, `longs:<1,-2,0xdeadbeef>`, `shorts:<1,-2,0x10>`
/// - `chars:<text>` (UTF-16 with `\uXXXX` unescaping), `chars:codes:<65,66,0x43>`
/// - `booleans:<true,false,1,0>`, `floats:<1.5,-2.0>`, `doubles:<1.5,-2.0>`
/// - `strings:<a,b,c>` (with `\uXXXX` unescaping)
/// - Bare literals: `true`, `false`, `null`, `"..."`, `<int>` (or `<long>L`)
///
/// # Errors
///
/// Returns [`Error::Usage`] when `raw` does not match any supported literal form.
pub fn parse_arg_value(raw: &str, expected_ty: Option<&str>) -> Result<WireValue> {
    if raw == "null" {
        let ty = expected_ty
            .filter(|t| is_reference_descriptor(t))
            .unwrap_or("Ljava/lang/Object;");
        return Ok(WireValue::Null(ty.into()));
    }
    if let Some(desc) = raw.strip_prefix("null:") {
        if !is_reference_descriptor(desc) {
            return Err(Error::Usage(format!(
                "invalid null type descriptor `{desc}`: expected a reference descriptor (e.g. Ljava/lang/String;)"
            )));
        }
        return Ok(WireValue::Null(desc.into()));
    }
    if let Some(desc) = raw.strip_prefix("unknown:") {
        if !is_type_descriptor(desc, false) {
            return Err(Error::Usage(format!(
                "invalid unknown type descriptor `{desc}`"
            )));
        }
        return Ok(WireValue::Unknown {
            ty: desc.into(),
            receiver: false,
        });
    }
    if let Some(rest) = raw.strip_prefix("z:") {
        return match rest {
            "true" => Ok(WireValue::Boolean(true)),
            "false" => Ok(WireValue::Boolean(false)),
            _ => Err(Error::Usage(format!(
                "invalid boolean `{raw}`: expected `z:true` or `z:false`"
            ))),
        };
    }
    if let Some(rest) = raw.strip_prefix("b:") {
        let v = parse_i8_radix(rest).ok_or_else(|| {
            Error::Usage(format!(
                "invalid byte `{raw}`: expected signed 8-bit integer"
            ))
        })?;
        return Ok(WireValue::Byte(v));
    }
    if let Some(rest) = raw.strip_prefix("s:") {
        let v = parse_i16_radix(rest).ok_or_else(|| {
            Error::Usage(format!(
                "invalid short `{raw}`: expected signed 16-bit integer"
            ))
        })?;
        return Ok(WireValue::Short(v));
    }
    if let Some(rest) = raw.strip_prefix("c:") {
        let v = parse_char_literal(rest).ok_or_else(|| {
            Error::Usage(format!(
                "invalid char `{raw}`: expected a single character or unsigned 16-bit code unit"
            ))
        })?;
        return Ok(WireValue::Char(v));
    }
    if let Some(rest) = raw.strip_prefix("i:") {
        let v = parse_i32_radix(rest).ok_or_else(|| {
            Error::Usage(format!(
                "invalid int `{raw}`: expected signed 32-bit integer"
            ))
        })?;
        return Ok(WireValue::Int(v));
    }
    if let Some(rest) = raw.strip_prefix("j:") {
        let v = parse_i64_radix(rest).ok_or_else(|| {
            Error::Usage(format!(
                "invalid long `{raw}`: expected signed 64-bit integer"
            ))
        })?;
        return Ok(WireValue::Long(v));
    }
    if let Some(rest) = raw.strip_prefix("f:") {
        let v: f32 = rest
            .parse()
            .map_err(|_| Error::Usage(format!("invalid float `{raw}`")))?;
        return Ok(WireValue::Float(v.to_bits()));
    }
    if let Some(rest) = raw.strip_prefix("d:") {
        let v: f64 = rest
            .parse()
            .map_err(|_| Error::Usage(format!("invalid double `{raw}`")))?;
        return Ok(WireValue::Double(v.to_bits()));
    }
    if let Some(rest) = raw.strip_prefix("str:") {
        return Ok(WireValue::string(rest));
    }
    if let Some(rest) = raw.strip_prefix("bytes:hex:") {
        let stripped = rest
            .strip_prefix("0x")
            .or_else(|| rest.strip_prefix("0X"))
            .unwrap_or(rest);
        if stripped.len() / 2 > MAX_CLI_BYTES {
            return Err(Error::Usage(format!(
                "hex byte array exceeds limit of {MAX_CLI_BYTES} bytes"
            )));
        }
        let bytes = decode_hex(stripped).ok_or_else(|| {
            Error::Usage(format!(
                "invalid hex byte array `{raw}`: expected an even number of hex digits"
            ))
        })?;
        return Ok(WireValue::Array(WireArray::Byte(
            bytes.into_iter().map(|b| b as i8).collect(),
        )));
    }
    if let Some(rest) = raw.strip_prefix("bytes:b64:") {
        let bytes = decode_base64(rest, MAX_CLI_BYTES).map_err(|reason| {
            Error::Usage(format!("invalid base64 byte array `{raw}`: {reason}"))
        })?;
        return Ok(WireValue::Array(WireArray::Byte(
            bytes.into_iter().map(|b| b as i8).collect(),
        )));
    }
    if let Some(rest) = raw.strip_prefix("ints:") {
        let out = parse_cli_array(rest, "int", raw, |trimmed| {
            parse_i32_radix(trimmed).ok_or_else(|| {
                Error::Usage(format!("invalid int array element `{trimmed}` in `{raw}`"))
            })
        })?;
        return Ok(WireValue::Array(WireArray::Int(out)));
    }
    if let Some(rest) = raw.strip_prefix("longs:") {
        let out = parse_cli_array(rest, "long", raw, |trimmed| {
            let num = trimmed.strip_suffix(['L', 'l']).unwrap_or(trimmed);
            parse_i64_radix(num).ok_or_else(|| {
                Error::Usage(format!("invalid long array element `{trimmed}` in `{raw}`"))
            })
        })?;
        return Ok(WireValue::Array(WireArray::Long(out)));
    }
    if let Some(rest) = raw.strip_prefix("shorts:") {
        let out = parse_cli_array(rest, "short", raw, |trimmed| {
            parse_i16_radix(trimmed).ok_or_else(|| {
                Error::Usage(format!(
                    "invalid short array element `{trimmed}` in `{raw}`"
                ))
            })
        })?;
        return Ok(WireValue::Array(WireArray::Short(out)));
    }
    if let Some(rest) = raw.strip_prefix("chars:codes:") {
        let out = parse_cli_array(rest, "char", raw, |trimmed| {
            parse_u16_radix(trimmed).ok_or_else(|| {
                Error::Usage(format!("invalid char code element `{trimmed}` in `{raw}`"))
            })
        })?;
        return Ok(WireValue::Array(WireArray::Char(out)));
    }
    if let Some(rest) = raw.strip_prefix("chars:") {
        if rest.is_empty() {
            return Ok(WireValue::Array(WireArray::Char(Vec::new())));
        }
        let unescaped = unescape_java_unicode(rest)
            .map_err(|e| Error::Usage(format!("invalid char array `{raw}`: {e}")))?;
        let units: Vec<u16> = unescaped.encode_utf16().collect();
        if units.len() > MAX_CLI_ARRAY_ELEMENTS {
            return Err(Error::Usage(format!(
                "char array exceeds limit of {MAX_CLI_ARRAY_ELEMENTS} elements"
            )));
        }
        return Ok(WireValue::Array(WireArray::Char(units)));
    }
    if let Some(rest) = raw.strip_prefix("booleans:") {
        let out = parse_cli_array(rest, "boolean", raw, |trimmed| match trimmed {
            "true" | "1" => Ok(true),
            "false" | "0" => Ok(false),
            _ => Err(Error::Usage(format!(
                "invalid boolean array element `{trimmed}` in `{raw}`: expected `true`, `false`, `1`, or `0`"
            ))),
        })?;
        return Ok(WireValue::Array(WireArray::Boolean(out)));
    }
    if let Some(rest) = raw.strip_prefix("floats:") {
        let out = parse_cli_array(rest, "float", raw, |trimmed| {
            trimmed.parse::<f32>().map(f32::to_bits).map_err(|_| {
                Error::Usage(format!(
                    "invalid float array element `{trimmed}` in `{raw}`"
                ))
            })
        })?;
        return Ok(WireValue::Array(WireArray::Float(out)));
    }
    if let Some(rest) = raw.strip_prefix("doubles:") {
        let out = parse_cli_array(rest, "double", raw, |trimmed| {
            trimmed.parse::<f64>().map(f64::to_bits).map_err(|_| {
                Error::Usage(format!(
                    "invalid double array element `{trimmed}` in `{raw}`"
                ))
            })
        })?;
        return Ok(WireValue::Array(WireArray::Double(out)));
    }
    if let Some(rest) = raw.strip_prefix("strings:") {
        let mut items = Vec::new();
        if !rest.is_empty() {
            if rest.bytes().filter(|&b| b == b',').count() >= MAX_CLI_ARRAY_ELEMENTS {
                return Err(Error::Usage(format!(
                    "string array exceeds limit of {MAX_CLI_ARRAY_ELEMENTS} elements"
                )));
            }
            for item in rest.split(',') {
                if items.len() >= MAX_CLI_ARRAY_ELEMENTS {
                    return Err(Error::Usage(format!(
                        "string array exceeds limit of {MAX_CLI_ARRAY_ELEMENTS} elements"
                    )));
                }
                let decoded = unescape_java_unicode(item)
                    .map_err(|e| Error::Usage(format!("invalid string array `{raw}`: {e}")))?;
                items.push(WireValue::string(&decoded));
            }
        }
        return Ok(WireValue::Array(WireArray::Ref {
            ty: "[Ljava/lang/String;".into(),
            items,
        }));
    }

    // Bare literals.
    if raw == "true" {
        return Ok(WireValue::Boolean(true));
    }
    if raw == "false" {
        return Ok(WireValue::Boolean(false));
    }
    if raw.len() >= 2 && raw.starts_with('"') && raw.ends_with('"') {
        match JsonValue::parse_compact(raw) {
            Ok(JsonValue::String(units)) => {
                return Ok(WireValue::String(units.into_boxed_slice()));
            }
            _ => {
                return Err(Error::Usage(format!(
                    "invalid quoted string literal `{raw}`"
                )));
            }
        }
    }
    if let Some(num) = raw.strip_suffix(['L', 'l']) {
        if let Some(v) = parse_i64_radix(num) {
            return Ok(WireValue::Long(v));
        }
    }
    match expected_ty {
        Some("J") => {
            if let Some(v) = parse_i64_radix(raw) {
                return Ok(WireValue::Long(v));
            }
        }
        Some("B") => {
            if let Some(v) = parse_i8_radix(raw) {
                return Ok(WireValue::Byte(v));
            }
        }
        Some("S") => {
            if let Some(v) = parse_i16_radix(raw) {
                return Ok(WireValue::Short(v));
            }
        }
        Some("C") => {
            if let Some(v) = parse_char_literal(raw) {
                return Ok(WireValue::Char(v));
            }
        }
        Some("F") => {
            if let Ok(v) = raw.parse::<f32>() {
                return Ok(WireValue::Float(v.to_bits()));
            }
        }
        Some("D") => {
            if let Ok(v) = raw.parse::<f64>() {
                return Ok(WireValue::Double(v.to_bits()));
            }
        }
        _ => {}
    }
    if let Some(v) = parse_i32_radix(raw) {
        return Ok(WireValue::Int(v));
    }

    Err(Error::Usage(format!(
        "cannot parse value `{raw}`: use a bare literal (`true`, `false`, `null`, `\"...\"`, \
         `<int>`) or typed prefix (`z:`, `b:`, `s:`, `c:`, `i:`, `j:`, `f:`, `d:`, `str:`, \
         `bytes:hex:`, `bytes:b64:`, `ints:`, `longs:`, `shorts:`, `chars:`, `chars:codes:`, \
         `booleans:`, `floats:`, `doubles:`, `strings:`)"
    )))
}

fn parse_cli_array<T>(
    rest: &str,
    label: &str,
    _full: &str,
    mut parse_elem: impl FnMut(&str) -> Result<T>,
) -> Result<Vec<T>> {
    let mut out = Vec::new();
    if !rest.is_empty() {
        if rest.bytes().filter(|&b| b == b',').count() >= MAX_CLI_ARRAY_ELEMENTS {
            return Err(Error::Usage(format!(
                "{label} array exceeds limit of {MAX_CLI_ARRAY_ELEMENTS} elements"
            )));
        }
        for item in rest.split(',') {
            if out.len() >= MAX_CLI_ARRAY_ELEMENTS {
                return Err(Error::Usage(format!(
                    "{label} array exceeds limit of {MAX_CLI_ARRAY_ELEMENTS} elements"
                )));
            }
            out.push(parse_elem(item.trim())?);
        }
    }
    Ok(out)
}

/// Parses `--mock <Lcls;->name(desc)ret=<val>>` (or a field mock `<Lcls;->name:type=<val>>`).
///
/// # Errors
///
/// Returns [`Error::Usage`] on malformed member descriptors or values.
pub fn parse_mock_spec(raw: &str) -> Result<EvalMock> {
    let Some((member_str, val_str)) = raw.split_once('=') else {
        return Err(Error::Usage(format!(
            "invalid --mock `{raw}`: expected `<Lcls;->name(desc)ret=<val>>`"
        )));
    };
    let Some((class_raw, rest)) = member_str.split_once("->") else {
        return Err(Error::Usage(format!(
            "invalid --mock `{raw}`: member must be written `<Lcls;->name(desc)ret>`"
        )));
    };
    let class = unescape_java_unicode(class_raw)
        .map_err(|e| Error::Usage(format!("invalid --mock `{raw}`: {e}")))?;
    let (member, expected_ty) = if let Some(paren) = rest.find('(') {
        let Some((name_raw, desc_raw)) = rest.split_at_checked(paren) else {
            return Err(Error::Usage(format!("invalid --mock `{raw}`")));
        };
        let name = unescape_java_unicode(name_raw)
            .map_err(|e| Error::Usage(format!("invalid --mock `{raw}`: {e}")))?;
        let desc = unescape_java_unicode(desc_raw)
            .map_err(|e| Error::Usage(format!("invalid --mock `{raw}`: {e}")))?;
        let Some((_, ret)) = desc.rsplit_once(')') else {
            return Err(Error::Usage(format!(
                "invalid --mock `{raw}`: malformed method descriptor `{desc}`"
            )));
        };
        let ret_owned = ret.to_owned();
        (MemberRef::new(&class, &name, &desc), ret_owned)
    } else if let Some((name_raw, field_ty_raw)) = rest.split_once(':') {
        let name = unescape_java_unicode(name_raw)
            .map_err(|e| Error::Usage(format!("invalid --mock `{raw}`: {e}")))?;
        let field_ty = unescape_java_unicode(field_ty_raw)
            .map_err(|e| Error::Usage(format!("invalid --mock `{raw}`: {e}")))?;
        (MemberRef::new(&class, &name, &field_ty), field_ty)
    } else {
        return Err(Error::Usage(format!(
            "invalid --mock `{raw}`: expected method descriptor `(..)ret` or field `:type`"
        )));
    };
    member
        .check()
        .map_err(|e| Error::Usage(format!("invalid --mock `{raw}`: {e}")))?;

    let return_value = if expected_ty == "V" && val_str == "void" {
        WireValue::Null("Ljava/lang/Object;".into())
    } else {
        parse_arg_value(val_str, Some(&expected_ty))?
    };
    Ok(EvalMock {
        member,
        return_value,
    })
}

/// Parses `--caller <cls:method[:line]>` into an [`EvalCallerOverride`].
///
/// # Errors
///
/// Returns [`Error::Usage`] when the format or optional line number is invalid.
pub fn parse_caller_spec(raw: &str) -> Result<EvalCallerOverride> {
    let parts: Vec<&str> = raw.split(':').collect();
    let (cls, method, line_number) = match parts.as_slice() {
        [cls, method] => (*cls, *method, -1),
        [cls, method, line] => {
            let n: i32 = line.parse().map_err(|_| {
                Error::Usage(format!(
                    "invalid --caller `{raw}`: line number `{line}` must be an integer"
                ))
            })?;
            if n < -1 {
                return Err(Error::Usage(format!(
                    "invalid --caller `{raw}`: line number `{n}` must be >= -1"
                )));
            }
            (*cls, *method, n)
        }
        _ => {
            return Err(Error::Usage(format!(
                "invalid --caller `{raw}`: expected `<class>:<method>[:<line>]`"
            )));
        }
    };
    if cls.is_empty() || method.is_empty() {
        return Err(Error::Usage(format!(
            "invalid --caller `{raw}`: class and method must be non-empty"
        )));
    }
    let cls_unescaped = unescape_java_unicode(cls)
        .map_err(|e| Error::Usage(format!("invalid --caller `{raw}`: {e}")))?;
    let method_unescaped = unescape_java_unicode(method)
        .map_err(|e| Error::Usage(format!("invalid --caller `{raw}`: {e}")))?;
    let class_name: Box<str> = if let Some(inner) = cls_unescaped
        .strip_prefix('L')
        .and_then(|s| s.strip_suffix(';'))
    {
        inner.replace('/', ".").into_boxed_str()
    } else {
        cls_unescaped.into_boxed_str()
    };
    Ok(EvalCallerOverride {
        class_name,
        method_name: method_unescaped.into_boxed_str(),
        file_name: None,
        line_number,
    })
}

/// Parses `--overlay <path>` (accepting `.dex` or `.java` files) into an [`EvalOverlay`].
///
/// # Errors
///
/// Returns [`Error::Usage`] when `raw` is empty, contains NUL, or does not end with `.dex` or
/// `.java`.
pub fn parse_overlay_path(raw: &str) -> Result<EvalOverlay> {
    if raw.trim().is_empty() || raw.contains('\0') {
        return Err(Error::Usage(
            "--overlay needs a non-empty `.dex` or `.java` file path".to_owned(),
        ));
    }
    let path = PathBuf::from(raw);
    match path.extension().and_then(std::ffi::OsStr::to_str) {
        Some(ext) if ext.eq_ignore_ascii_case("dex") => Ok(EvalOverlay::DexFile(path)),
        Some("java") => {
            let fname = path
                .file_name()
                .and_then(std::ffi::OsStr::to_str)
                .ok_or_else(|| {
                    Error::Usage(format!(
                        "invalid --overlay `{raw}`: missing valid UTF-8 filename"
                    ))
                })?;
            validate_overlay_java_filename(fname).map_err(Error::Usage)?;
            Ok(EvalOverlay::JavaFile(path))
        }
        _ => Err(Error::Usage(format!(
            "invalid --overlay `{raw}`: expected a `.dex` or `.java` file"
        ))),
    }
}

/// Parses and validates a `--device <preset>` value, returning its canonical preset identifier.
///
/// Supported presets: `pixel8pro`, `pixel5`, `s24ultra`, `xiaomi14`.
///
/// # Errors
///
/// Returns [`Error::Usage`] when `raw` does not match a known device profile preset.
pub fn parse_device_preset(raw: &str) -> Result<String> {
    let normalized: String = raw
        .chars()
        .filter(|c| !matches!(c, '_' | '-' | ' '))
        .map(|c| c.to_ascii_lowercase())
        .collect();
    let canonical = match normalized.as_str() {
        "pixel8pro" => "pixel8pro",
        "pixel5" => "pixel5",
        "s24ultra" | "galaxys24ultra" => "s24ultra",
        "xiaomi14" => "xiaomi14",
        _ => {
            return Err(Error::Usage(format!(
                "unknown --device preset `{raw}`: expected one of pixel8pro, pixel5, s24ultra, xiaomi14"
            )));
        }
    };
    Ok(canonical.to_owned())
}

/// Parses `--setup-call <Lcls;->name(desc)ret>` into an [`EvalSetupCall`].
///
/// # Errors
///
/// Returns [`Error::Usage`] when `raw` is not a valid DEX method reference.
pub fn parse_setup_call_spec(raw: &str) -> Result<EvalSetupCall> {
    let trimmed = raw.trim();
    let Some((class_raw, rest)) = trimmed.split_once("->") else {
        return Err(Error::Usage(format!(
            "invalid --setup-call `{raw}`: expected `<Lcls;->name(desc)ret>`"
        )));
    };
    let Some(paren) = rest.find('(') else {
        return Err(Error::Usage(format!(
            "invalid --setup-call `{raw}`: missing method descriptor `(...)ret`"
        )));
    };
    let Some((name_raw, desc_raw)) = rest.split_at_checked(paren) else {
        return Err(Error::Usage(format!("invalid --setup-call `{raw}`")));
    };
    let class = unescape_java_unicode(class_raw)
        .map_err(|e| Error::Usage(format!("invalid --setup-call `{raw}`: {e}")))?;
    let name = unescape_java_unicode(name_raw)
        .map_err(|e| Error::Usage(format!("invalid --setup-call `{raw}`: {e}")))?;
    let desc = unescape_java_unicode(desc_raw)
        .map_err(|e| Error::Usage(format!("invalid --setup-call `{raw}`: {e}")))?;
    let member = MemberRef::new(&class, &name, &desc);
    member
        .check()
        .map_err(|e| Error::Usage(format!("invalid --setup-call `{raw}`: {e}")))?;
    Ok(EvalSetupCall {
        target: EvalMethodOverride::FullDescriptor(format!("{class}->{name}{desc}")),
        args: Vec::new(),
    })
}

/// Parses `--wire <Ltarget/Cls;->m(D)R=Lprobe/K;->impl(D)R>` into an [`EvalWire`].
///
/// # Errors
///
/// Returns [`Error::Usage`] when either side is not a valid method descriptor.
pub fn parse_wire_spec(raw: &str) -> Result<EvalWire> {
    let Some((lhs, rhs)) = raw.split_once('=') else {
        return Err(Error::Usage(format!(
            "invalid --wire `{raw}`: expected `<Ltarget;->m(D)R=Lreplacement;->impl(D)R>`"
        )));
    };
    let (target_class, target_name, target_descriptor) = parse_wire_method_side(lhs, raw)?;
    let (replacement_class, replacement_name, replacement_descriptor) =
        parse_wire_method_side(rhs, raw)?;
    let wire = EvalWire {
        target_class,
        target_name,
        target_descriptor,
        replacement_class,
        replacement_name,
        replacement_descriptor,
    };
    wire.check()
        .map_err(|e| Error::Usage(format!("invalid --wire `{raw}`: {e}")))?;
    Ok(wire)
}

fn parse_wire_method_side(side: &str, full: &str) -> Result<(String, String, String)> {
    let trimmed = side.trim();
    let Some((class_raw, rest)) = trimmed.split_once("->") else {
        return Err(Error::Usage(format!(
            "invalid --wire `{full}`: side `{side}` must be written `<Lcls;->name(desc)ret>`"
        )));
    };
    let Some(paren) = rest.find('(') else {
        return Err(Error::Usage(format!(
            "invalid --wire `{full}`: side `{side}` is missing method descriptor `(...)ret`"
        )));
    };
    let Some((name_raw, desc_raw)) = rest.split_at_checked(paren) else {
        return Err(Error::Usage(format!("invalid --wire `{full}`")));
    };
    let class = unescape_java_unicode(class_raw)
        .map_err(|e| Error::Usage(format!("invalid --wire `{full}`: {e}")))?;
    let name = unescape_java_unicode(name_raw)
        .map_err(|e| Error::Usage(format!("invalid --wire `{full}`: {e}")))?;
    let desc = unescape_java_unicode(desc_raw)
        .map_err(|e| Error::Usage(format!("invalid --wire `{full}`: {e}")))?;
    if name.is_empty() {
        return Err(Error::Usage(format!(
            "invalid --wire `{full}`: empty method name in `{side}`"
        )));
    }
    Ok((class, name, desc))
}

// ---------------------------------------------------------------------------
// Shared non-mutating overlay loader, `.java` auto-compiler, and sandbox runner
// ---------------------------------------------------------------------------

#[cfg(feature = "vm")]
static OVERLAY_TMP_SEQ: AtomicU64 = AtomicU64::new(0);

/// Wall-clock timeout for `javac` and `d8` subprocesses compiling `.java` overlays.
#[cfg(feature = "vm")]
const OVERLAY_TOOL_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(30);

/// Maximum bytes captured per stream (`stdout` / `stderr`) from `javac` or `d8` (64 KiB).
#[cfg(feature = "vm")]
const OVERLAY_TOOL_MAX_STREAM_BYTES: usize = 64 * 1024;

/// Environment variables stripped from `javac` and `d8` so ambient JVM options or classpaths
/// cannot alter compilation or inject code.
#[cfg(feature = "vm")]
const STRIPPED_JAVA_ENV_VARS: &[&str] = &[
    "JAVA_TOOL_OPTIONS",
    "_JAVA_OPTIONS",
    "JDK_JAVA_OPTIONS",
    "CLASSPATH",
];

/// Returns the process-wide cached embedded Android framework [`dexrs_model::classset::ClassSet`].
#[cfg(feature = "vm")]
fn cached_embedded_framework()
-> std::result::Result<&'static dexrs_model::classset::ClassSet, String> {
    static EMBEDDED_FRAMEWORK: std::sync::OnceLock<
        std::result::Result<dexrs_model::classset::ClassSet, String>,
    > = std::sync::OnceLock::new();
    EMBEDDED_FRAMEWORK
        .get_or_init(|| dexrs_decompile::embedded_framework().map_err(|e| e.to_string()))
        .as_ref()
        .map_err(Clone::clone)
}

/// Generates 128 bits of random entropy formatted as 32 lowercase hex characters.
#[cfg(feature = "vm")]
fn generate_overlay_entropy_hex() -> String {
    let mut bytes = [0u8; 16];
    let mut filled = false;
    #[cfg(unix)]
    {
        use std::io::Read as _;
        if let Ok(mut f) = std::fs::File::open("/dev/urandom") {
            if f.read_exact(&mut bytes).is_ok() {
                filled = true;
            }
        }
    }
    if !filled {
        use sha2::{Digest, Sha256};
        let mut hasher = Sha256::new();
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0u128, |d| d.as_nanos());
        hasher.update(nanos.to_le_bytes());
        hasher.update(std::process::id().to_le_bytes());
        hasher.update(
            OVERLAY_TMP_SEQ
                .fetch_add(1, Ordering::Relaxed)
                .to_le_bytes(),
        );
        hasher.update(format!("{:?}", std::thread::current().id()).as_bytes());
        let digest = hasher.finalize();
        if let Some(prefix) = digest.get(..16) {
            bytes.copy_from_slice(prefix);
        }
    }
    let mut hex = String::with_capacity(32);
    for b in bytes {
        let _ = write!(hex, "{b:02x}");
    }
    hex
}

/// RAII temporary workspace used while compiling `.java` overlays into in-memory `.dex` bytes.
#[cfg(feature = "vm")]
struct OverlayTempDir(PathBuf);

#[cfg(feature = "vm")]
impl OverlayTempDir {
    fn create() -> std::result::Result<Self, String> {
        let base = std::env::temp_dir();
        for _ in 0..16 {
            let dir = base.join(format!("dexrs-overlay-{}", generate_overlay_entropy_hex()));
            let mut builder = std::fs::DirBuilder::new();
            #[cfg(unix)]
            {
                use std::os::unix::fs::DirBuilderExt as _;
                builder.mode(0o700);
            }
            match builder.create(&dir) {
                Ok(()) => return Ok(Self(dir)),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(e) => {
                    return Err(format!(
                        "cannot create overlay temp dir `{}`: {e}",
                        dir.display()
                    ));
                }
            }
        }
        Err("cannot create unique overlay temp dir after 16 attempts".to_owned())
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

#[cfg(feature = "vm")]
impl Drop for OverlayTempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[cfg(feature = "vm")]
struct BoundedOutput {
    status: std::process::ExitStatus,
    stdout: Vec<u8>,
    stderr: Vec<u8>,
}

#[cfg(feature = "vm")]
fn read_stream_bounded<R: std::io::Read>(mut reader: R, max_bytes: usize) -> Vec<u8> {
    let mut out = Vec::new();
    let mut buf = [0u8; 4096];
    loop {
        match reader.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => {
                if out.len() < max_bytes {
                    let take = n.min(max_bytes - out.len());
                    if let Some(chunk) = buf.get(..take) {
                        out.extend_from_slice(chunk);
                    }
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            Err(_) => break,
        }
    }
    out
}

#[cfg(feature = "vm")]
fn run_bounded_command(
    cmd: &mut std::process::Command,
    tool_label: &str,
    timeout: std::time::Duration,
    max_stream_bytes: usize,
) -> std::result::Result<BoundedOutput, String> {
    use std::process::Stdio;
    use std::time::{Duration, Instant};

    let mut child = cmd
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("failed to run {tool_label}: {e}"))?;

    let stdout_pipe = child.stdout.take();
    let stderr_pipe = child.stderr.take();

    let stdout_thread = std::thread::spawn(move || {
        stdout_pipe.map_or_else(Vec::new, |pipe| read_stream_bounded(pipe, max_stream_bytes))
    });
    let stderr_thread = std::thread::spawn(move || {
        stderr_pipe.map_or_else(Vec::new, |pipe| read_stream_bounded(pipe, max_stream_bytes))
    });

    let deadline = Instant::now() + timeout;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Ok(status),
            Ok(None) => {
                if Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    break Err(format!(
                        "{tool_label} timed out after {}s",
                        timeout.as_secs()
                    ));
                }
                let remaining = deadline.saturating_duration_since(Instant::now());
                std::thread::sleep(remaining.min(Duration::from_millis(10)));
            }
            Err(e) => {
                let _ = child.kill();
                let _ = child.wait();
                break Err(format!("failed waiting on {tool_label}: {e}"));
            }
        }
    };

    let stdout = stdout_thread.join().unwrap_or_default();
    let stderr = stderr_thread.join().unwrap_or_default();
    let status = status?;
    Ok(BoundedOutput {
        status,
        stdout,
        stderr,
    })
}

#[cfg(feature = "vm")]
fn resolve_method_override(
    program: &dexrs_model::Program<'_>,
    ov: &EvalMethodOverride,
) -> std::result::Result<dexrs_model::MethodId, String> {
    let syms = program.symbols();
    match ov {
        EvalMethodOverride::FullDescriptor(raw) => {
            let desc = raw.trim();
            syms.lookup_method_desc(desc)
                .filter(|&mid| program.method_def(mid).is_some())
                .ok_or_else(|| {
                    let hint = full_descriptor_suggestions(program, desc);
                    format!("method `{desc}` not found in target or overlays{hint}")
                })
        }
        EvalMethodOverride::ByClassAndName {
            class,
            name,
            descriptor,
        } => {
            let class_trimmed = class.trim();
            let name_trimmed = name.trim();
            let cid = crate::commands::decompile::find_class(program, class_trimmed).ok_or_else(
                || format!("class `{class_trimmed}` not found in target or overlays"),
            )?;
            let cd = program.class_by_id(cid);
            let class_desc = syms.type_desc(cd.ty);
            let want_desc = descriptor
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty());

            let mut matches: Vec<(dexrs_model::MethodId, String)> = Vec::new();
            for md in &cd.methods {
                let Some(ms) = syms.get_method(md.id) else {
                    continue;
                };
                if syms.get_string(ms.name) != Some(name_trimmed) {
                    continue;
                }
                let proto = syms.proto_descriptor(ms.proto);
                if let Some(want) = want_desc {
                    if proto == want {
                        return Ok(md.id);
                    }
                }
                matches.push((md.id, proto));
            }

            if let Some(want) = want_desc {
                if matches.is_empty() {
                    let hint =
                        format_method_suggestions(program, cd, name_trimmed).unwrap_or_default();
                    return Err(format!(
                        "method `{class_desc}->{name_trimmed}{want}` not found in target or overlays{hint}"
                    ));
                }
                let overloads: Vec<String> = matches
                    .iter()
                    .map(|(mid, _)| syms.method_descriptor(*mid))
                    .collect();
                return Err(format!(
                    "method `{class_desc}->{name_trimmed}{want}` not found in target or overlays; available overloads: {}",
                    overloads.join(", ")
                ));
            }

            match matches.as_slice() {
                [] => {
                    let hint =
                        format_method_suggestions(program, cd, name_trimmed).unwrap_or_default();
                    Err(format!(
                        "method `{name_trimmed}` not found on class `{class_desc}`{hint}"
                    ))
                }
                [(mid, _)] => Ok(*mid),
                many => {
                    let overloads: Vec<String> = many
                        .iter()
                        .map(|(mid, _)| syms.method_descriptor(*mid))
                        .collect();
                    Err(format!(
                        "ambiguous method `{name_trimmed}` on `{class_desc}` ({} overloads); specify `descriptor` or full `method`: {}",
                        overloads.len(),
                        overloads.join(", ")
                    ))
                }
            }
        }
    }
}

#[cfg(feature = "vm")]
fn merge_missing_env(acc: &mut Vec<dexrs_vm::MissingEnv>, incoming: Vec<dexrs_vm::MissingEnv>) {
    for entry in incoming {
        if acc.len() >= dexrs_vm::MAX_MISSING_ENV {
            break;
        }
        let duplicate = acc.iter().any(|existing| {
            existing.kind == entry.kind
                && existing.class == entry.class
                && existing.name == entry.name
                && existing.descriptor == entry.descriptor
        });
        if !duplicate {
            acc.push(entry);
        }
    }
}

#[cfg(feature = "vm")]
fn merge_artifacts(acc: &mut Vec<EvalArtifact>, incoming: Vec<EvalArtifact>) {
    for artifact in incoming {
        if let Some(existing) = acc
            .iter_mut()
            .find(|e| e.kind == artifact.kind && e.path == artifact.path)
        {
            existing.bytes = artifact.bytes;
        } else if acc.len() < dexrs_vm::MAX_CAPTURED_ARTIFACTS {
            acc.push(artifact);
        }
    }
}

#[cfg(feature = "vm")]
#[allow(clippy::too_many_arguments)]
fn execute_in_sandbox_session(
    program: &dexrs_model::Program<'_>,
    lift: &(
         dyn Fn(dexrs_model::MethodId, &mut dexrs_ir::Fuel) -> Option<dexrs_ir::MethodIr> + Sync
     ),
    session: Option<&dyn dexrs_plugin::JdkSession>,
    apk_ctx: Option<&dyn dexrs_plugin::EvalApkContext>,
    policy: dexrs_vm::SandboxPolicy,
    mut runidbg_bridge: Option<crate::commands::runidbg::RunidbgBridge>,
    main_req: &dexrs_plugin::EvalRequest,
    setup_calls: &[EvalSetupCall],
) -> std::result::Result<dexrs_vm::SandboxReport, String> {
    let trace_limit = policy.trace.limit;
    let mut sb_session = dexrs_vm::SandboxSession::new(program, lift, session, apk_ctx, policy);
    if let Some(bridge) = runidbg_bridge.as_mut() {
        sb_session = sb_session.with_jni_bridge(bridge);
    }

    let mut acc_missing_env: Vec<dexrs_vm::MissingEnv> = Vec::new();
    let mut acc_trace: Vec<dexrs_plugin::EvalTraceEntry> = Vec::new();
    let mut acc_artifacts: Vec<EvalArtifact> = Vec::new();

    for (idx, setup) in setup_calls.iter().enumerate() {
        let setup_mid = resolve_method_override(program, &setup.target)?;
        let setup_desc = program.symbols().method_descriptor(setup_mid);
        let setup_req = dexrs_plugin::EvalRequest {
            method: setup_mid,
            args: setup.args.clone(),
            mocks: main_req.mocks.clone(),
            max_fuel: main_req.max_fuel,
            max_depth: main_req.max_depth,
            use_jdk_helper: main_req.use_jdk_helper,
            trace_calls: main_req.trace_calls,
            caller: main_req.caller.clone(),
        };
        let setup_report = sb_session.call(&setup_req);
        merge_missing_env(&mut acc_missing_env, setup_report.missing_env);
        merge_artifacts(&mut acc_artifacts, setup_report.artifacts);
        if main_req.trace_calls && !setup_report.response.trace.is_empty() {
            acc_trace.extend(setup_report.response.trace);
            if let Some(limit) = trace_limit {
                acc_trace.truncate(limit);
            }
        }
        match setup_report.response.status {
            EvalStatus::Returned | EvalStatus::Void => {}
            EvalStatus::Threw => {
                let cls = setup_report
                    .response
                    .threw_class
                    .as_deref()
                    .unwrap_or("<unknown>");
                let msg = setup_report.response.threw_message.as_deref().unwrap_or("");
                let suffix = if msg.is_empty() {
                    String::new()
                } else {
                    format!(": {msg}")
                };
                return Err(format!(
                    "setup call #{} ({setup_desc}) threw {cls}{suffix}",
                    idx + 1
                ));
            }
            EvalStatus::Refused => {
                let reason = setup_report
                    .response
                    .refusal
                    .as_deref()
                    .unwrap_or("refused");
                return Err(format!(
                    "setup call #{} ({setup_desc}) refused: {reason}",
                    idx + 1
                ));
            }
        }
    }

    let mut main_report = sb_session.call(main_req);
    merge_missing_env(&mut acc_missing_env, main_report.missing_env);
    main_report.missing_env = acc_missing_env;
    merge_artifacts(&mut acc_artifacts, main_report.artifacts);
    drop(sb_session);
    if let Some(bridge) = runidbg_bridge.as_mut() {
        merge_artifacts(
            &mut acc_artifacts,
            dexrs_vm::JniBridgeHost::take_artifacts(bridge),
        );
    }
    main_report.artifacts = acc_artifacts;
    if main_req.trace_calls && !acc_trace.is_empty() {
        acc_trace.extend(main_report.response.trace);
        if let Some(limit) = trace_limit {
            acc_trace.truncate(limit);
        }
        main_report.response.trace = acc_trace;
    }
    Ok(main_report)
}

#[cfg(feature = "vm")]
pub(crate) fn run_sandbox_with_options(
    program: &dexrs_model::Program<'_>,
    lift: &(
         dyn Fn(dexrs_model::MethodId, &mut dexrs_ir::Fuel) -> Option<dexrs_ir::MethodIr> + Sync
     ),
    session: Option<&dyn dexrs_plugin::JdkSession>,
    apk_ctx: Option<&dyn dexrs_plugin::EvalApkContext>,
    req: &dexrs_plugin::EvalRequest,
    opts: &dexrs_plugin::EvalOptions,
    jdk: &JdkChoice,
) -> std::result::Result<EvalReport, String> {
    use dexrs_vm::{DeviceProfile, MemberKey, MethodWire, MissingEnvKind, SandboxPolicy};

    let effective_min_sdk = opts
        .min_sdk
        .or_else(|| apk_ctx.and_then(dexrs_plugin::EvalApkContext::min_sdk))
        .unwrap_or(DEFAULT_SANDBOX_MIN_SDK);

    let device = match opts.device.as_deref() {
        Some(name) => DeviceProfile::from_name(name).ok_or_else(|| {
            format!(
                "unknown device profile `{name}`: expected one of pixel8pro, pixel5, s24ultra, xiaomi14"
            )
        })?,
        None => DeviceProfile::default(),
    };

    let mut policy = SandboxPolicy::new()
        .with_silent_logging(opts.silent_logging)
        .with_device(device)
        .with_trace(dexrs_vm::TraceConfig {
            limit: opts.trace_limit,
            program_only: opts.trace_program_only,
            include: opts.trace_include.clone(),
            exclude: opts.trace_exclude.clone(),
        });
    policy.min_sdk = effective_min_sdk;
    for wire in &opts.wires {
        wire.check().map_err(|e| format!("invalid wire: {e}"))?;
        policy.add_wire(MethodWire::new(
            MemberKey::new(
                &wire.target_class,
                &wire.target_name,
                &wire.target_descriptor,
            ),
            MemberKey::new(
                &wire.replacement_class,
                &wire.replacement_name,
                &wire.replacement_descriptor,
            ),
        ));
    }

    let runidbg_bridge = if opts.use_runidbg {
        Some(crate::commands::runidbg::RunidbgBridge::spawn(
            opts.runidbg_path.as_deref(),
            apk_ctx,
            device,
        )?)
    } else {
        None
    };

    let vm_report = if opts.overlays.is_empty() {
        let mut run_req = req.clone();
        if let Some(ov) = &opts.target_method_override {
            run_req.method = resolve_method_override(program, ov)?;
        }
        execute_in_sandbox_session(
            program,
            lift,
            session,
            apk_ctx,
            policy,
            runidbg_bridge,
            &run_req,
            &opts.setup_calls,
        )?
    } else {
        let overlay_dexes = load_overlays(&opts.overlays, effective_min_sdk, jdk)?;
        let target_sources = apk_ctx
            .and_then(dexrs_plugin::EvalApkContext::dex_sources)
            .ok_or_else(|| {
                "cannot load overlays: read-only target DEX sources are unavailable".to_owned()
            })?;

        let mut target_classes = HashSet::new();
        for cd in program.classes() {
            target_classes.insert(program.symbols().type_desc(cd.ty).to_owned());
        }
        check_overlay_collisions(&target_classes, &overlay_dexes)?;

        let fw = cached_embedded_framework()
            .map_err(|e| format!("cannot load embedded framework class set: {e}"))?;
        let mut combined = dexrs_model::Program::new();
        combined
            .set_framework(fw)
            .map_err(|e| format!("cannot attach framework class set: {e}"))?;
        for src in &target_sources {
            let dex = dexrs_format::Dex::open_at(&src.bytes, src.header_offset)
                .map_err(|e| format!("cannot reopen target DEX `{}`: {e}", src.label))?;
            combined
                .add_dex_with(
                    &src.label,
                    dex,
                    dexrs_model::Role::Primary,
                    src.art_loadable,
                )
                .map_err(|e| format!("cannot add target DEX `{}`: {e}", src.label))?;
        }
        for (label, bytes) in &overlay_dexes {
            let dex = dexrs_format::Dex::open(bytes)
                .map_err(|e| format!("invalid overlay DEX `{label}`: {e}"))?;
            combined
                .add_dex_with(label, dex, dexrs_model::Role::Primary, true)
                .map_err(|e| format!("cannot add overlay DEX `{label}`: {e}"))?;
        }
        combined
            .finish()
            .map_err(|e| format!("cannot finish combined overlay program: {e}"))?;

        let combined_method = if let Some(ov) = &opts.target_method_override {
            resolve_method_override(&combined, ov)?
        } else {
            let target_method_desc = program.symbols().method_descriptor(req.method);
            combined
                .symbols()
                .lookup_method_desc(&target_method_desc)
                .filter(|&mid| combined.method_def(mid).is_some())
                .ok_or_else(|| {
                    format!("method `{target_method_desc}` not found in target or overlays")
                })?
        };
        let mut combined_req = req.clone();
        combined_req.method = combined_method;
        let combined_lift = |m: dexrs_model::MethodId, fuel: &mut dexrs_ir::Fuel| {
            dexrs_lift::lift_method(&combined, m, fuel).ok()
        };
        execute_in_sandbox_session(
            &combined,
            &combined_lift,
            session,
            apk_ctx,
            policy,
            runidbg_bridge,
            &combined_req,
            &opts.setup_calls,
        )?
    };

    let missing_env = vm_report
        .missing_env
        .into_iter()
        .map(|m| {
            let kind = match m.kind {
                MissingEnvKind::Method => "method",
                MissingEnvKind::NativeMethod => "native_method",
                MissingEnvKind::StaticField => "static_field",
                MissingEnvKind::InstanceField => "instance_field",
            };
            EvalMissingEnv {
                kind: kind.to_owned(),
                class: m.class,
                name: m.name,
                descriptor: m.descriptor,
                reason: m.reason,
                caller: m.caller,
                suggested_mock: m.suggested_mock,
            }
        })
        .collect();

    Ok(EvalReport {
        response: vm_report.response,
        missing_env,
        artifacts: vm_report.artifacts,
    })
}

#[cfg(feature = "vm")]
fn collect_dex_class_descriptors(dex: &dexrs_format::Dex<'_>, out: &mut HashSet<String>) {
    for cd in &dex.class_defs() {
        if let Ok(desc) = dex.type_desc(cd.class) {
            out.insert(desc.to_string_lossy().into_owned());
        }
    }
}

/// Reserved sandbox intrinsic bridge descriptor that user overlays must never declare.
#[cfg(feature = "vm")]
const RESERVED_VM_BRIDGE_CLASS: &str = "Ldexrs/Vm;";

/// Compile-only Java stub for `dexrs.Vm` placed on `javac`'s classpath when compiling `.java`
/// overlays and intentionally excluded from `d8` so `Ldexrs/Vm;` is resolved purely as a
/// sandbox intrinsic by `dexrs-vm` without ever colliding across overlays.
#[cfg(feature = "vm")]
const DEXRS_VM_STUB_JAVA: &str = "package dexrs;

public final class Vm {
    private Vm() {}
    public static native Object callStatic(String classDesc, String methodName, String protoDesc, Object... args);
    public static native Object callVirtual(Object receiver, String classDesc, String methodName, String protoDesc, Object... args);
    public static native Object callDirect(Object receiver, String classDesc, String methodName, String protoDesc, Object... args);
    public static native Object newInstance(String classDesc, String ctorProtoDesc, Object... args);
    public static native Object getStatic(String classDesc, String fieldName, String fieldDesc);
    public static native void setStatic(String classDesc, String fieldName, String fieldDesc, Object value);
    public static native Object getField(Object receiver, String classDesc, String fieldName, String fieldDesc);
    public static native void setField(Object receiver, String classDesc, String fieldName, String fieldDesc, Object value);
}
";

#[cfg(feature = "vm")]
fn check_overlay_collisions(
    target_classes: &HashSet<String>,
    overlay_dexes: &[(String, Vec<u8>)],
) -> std::result::Result<(), String> {
    let mut seen_overlay = HashSet::new();
    for (label, bytes) in overlay_dexes {
        let dex = dexrs_format::Dex::open(bytes)
            .map_err(|e| format!("invalid overlay DEX `{label}`: {e}"))?;
        for cd in &dex.class_defs() {
            let desc = dex
                .type_desc(cd.class)
                .map_err(|e| format!("invalid class descriptor in overlay `{label}`: {e}"))?
                .to_string_lossy()
                .into_owned();
            if desc == RESERVED_VM_BRIDGE_CLASS {
                return Err(format!(
                    "overlay `{label}` cannot declare reserved sandbox intrinsic class {RESERVED_VM_BRIDGE_CLASS}"
                ));
            }
            if target_classes.contains(&desc) {
                return Err(format!(
                    "overlay class {desc} already exists in target APK; use --wire to redirect methods without modifying target classes"
                ));
            }
            if !seen_overlay.insert(desc.clone()) {
                return Err(format!("duplicate overlay class {desc} across overlays"));
            }
        }
    }
    Ok(())
}

#[cfg(feature = "vm")]
fn load_overlays(
    overlays: &[EvalOverlay],
    min_sdk: u32,
    jdk: &JdkChoice,
) -> std::result::Result<Vec<(String, Vec<u8>)>, String> {
    if overlays.len() > MAX_OVERLAY_COUNT {
        return Err(format!(
            "too many overlays ({}): maximum is {MAX_OVERLAY_COUNT}",
            overlays.len()
        ));
    }
    let mut out = Vec::with_capacity(overlays.len());
    for overlay in overlays {
        match overlay {
            EvalOverlay::DexFile(path) => {
                let label = path.display().to_string();
                let bytes = read_bounded_file(path, MAX_OVERLAY_DEX_BYTES, "overlay DEX")?;
                validate_dex_magic(&bytes, &label)?;
                dexrs_format::Dex::open(&bytes)
                    .map_err(|e| format!("invalid overlay DEX `{label}`: {e}"))?;
                out.push((label, bytes));
            }
            EvalOverlay::JavaFile(path) => {
                let label = path.display().to_string();
                let fname = path
                    .file_name()
                    .and_then(std::ffi::OsStr::to_str)
                    .ok_or_else(|| format!("overlay path `{label}` has no valid UTF-8 filename"))?;
                validate_overlay_java_filename(fname)?;
                let raw = read_bounded_file(path, MAX_OVERLAY_JAVA_BYTES, "overlay Java source")?;
                let source = String::from_utf8(raw).map_err(|e| {
                    format!("overlay Java source `{label}` is not valid UTF-8: {e}")
                })?;
                let dex_bytes = compile_java_overlay(fname, &source, min_sdk, jdk, true)?;
                out.push((label, dex_bytes));
            }
            EvalOverlay::JavaSource { filename, source } => {
                validate_overlay_java_filename(filename)?;
                if source.len() > MAX_OVERLAY_JAVA_BYTES {
                    return Err(format!(
                        "inline Java overlay `{filename}` exceeds limit of {MAX_OVERLAY_JAVA_BYTES} bytes"
                    ));
                }
                let dex_bytes = compile_java_overlay(filename, source, min_sdk, jdk, false)?;
                out.push((format!("inline:{filename}"), dex_bytes));
            }
        }
    }
    Ok(out)
}

#[cfg(feature = "vm")]
fn read_bounded_file(
    path: &Path,
    max_bytes: usize,
    what: &str,
) -> std::result::Result<Vec<u8>, String> {
    use std::io::Read as _;

    let meta = std::fs::metadata(path)
        .map_err(|e| format!("cannot open {what} `{}`: {e}", path.display()))?;
    if !meta.is_file() {
        return Err(format!("{what} `{}` is not a regular file", path.display()));
    }
    if meta.len() > max_bytes as u64 {
        return Err(format!(
            "{what} `{}` ({} bytes) exceeds limit of {max_bytes} bytes",
            path.display(),
            meta.len()
        ));
    }
    let file = std::fs::File::open(path)
        .map_err(|e| format!("cannot read {what} `{}`: {e}", path.display()))?;
    let post = file
        .metadata()
        .map_err(|e| format!("cannot stat {what} `{}`: {e}", path.display()))?;
    if !post.is_file() {
        return Err(format!("{what} `{}` is not a regular file", path.display()));
    }
    let mut buf = Vec::with_capacity(usize::try_from(post.len()).unwrap_or(0).min(max_bytes));
    file.take((max_bytes as u64).saturating_add(1))
        .read_to_end(&mut buf)
        .map_err(|e| format!("cannot read {what} `{}`: {e}", path.display()))?;
    if buf.len() > max_bytes {
        return Err(format!(
            "{what} `{}` exceeds limit of {max_bytes} bytes",
            path.display()
        ));
    }
    Ok(buf)
}

#[cfg(feature = "vm")]
fn validate_dex_magic(bytes: &[u8], label: &str) -> std::result::Result<(), String> {
    if bytes.len() < 0x70 || !bytes.starts_with(b"dex\n") || bytes.get(7) != Some(&0) {
        return Err(format!(
            "overlay `{label}` is not a valid DEX file (expected `dex\\nNNN\\0` magic header)"
        ));
    }
    Ok(())
}

fn validate_overlay_java_filename(name: &str) -> std::result::Result<(), String> {
    if name.is_empty() || name.len() > 128 {
        return Err("overlay Java filename must be 1..=128 bytes".to_owned());
    }
    let Some(stem) = name.strip_suffix(".java") else {
        return Err(format!(
            "overlay Java filename must match `[A-Za-z_][A-Za-z0-9_]*\\.java`, got `{name}`"
        ));
    };
    let bytes = stem.as_bytes();
    let valid = bytes
        .first()
        .is_some_and(|&b| b.is_ascii_alphabetic() || b == b'_')
        && bytes
            .iter()
            .skip(1)
            .all(|&b| b.is_ascii_alphanumeric() || b == b'_');
    if !valid {
        return Err(format!(
            "overlay Java filename must match `[A-Za-z_][A-Za-z0-9_]*\\.java`, got `{name}`"
        ));
    }
    Ok(())
}

/// Sanitizes `javac` stderr diagnostics by normalizing temporary file paths to `filename` and,
/// when `redact_source_lines` is set (for host-path `JavaFile` overlays), stripping raw source
/// line excerpts, caret lines, and indented detail lines so arbitrary `.java` source lines cannot
/// be disclosed through compiler errors.
#[cfg(feature = "vm")]
fn sanitize_javac_diagnostics(
    raw_stderr: &str,
    filename: &str,
    java_file: &Path,
    redact_source_lines: bool,
) -> String {
    let full_path = java_file.to_string_lossy();
    let parent_prefix = java_file
        .parent()
        .map(|p| format!("{}{}", p.to_string_lossy(), std::path::MAIN_SEPARATOR));
    let root_prefix = java_file
        .parent()
        .and_then(Path::parent)
        .map(|p| format!("{}{}", p.to_string_lossy(), std::path::MAIN_SEPARATOR));

    let normalize = |line: &str| -> String {
        let mut s = line.replace(full_path.as_ref(), filename);
        if let Some(ref prefix) = parent_prefix {
            s = s.replace(prefix, "");
        }
        if let Some(ref root) = root_prefix {
            s = s.replace(root, "");
        }
        s
    };

    if !redact_source_lines {
        return raw_stderr
            .lines()
            .map(normalize)
            .collect::<Vec<_>>()
            .join("\n")
            .trim()
            .to_owned();
    }

    let file_prefix = format!("{filename}:");
    let mut kept = Vec::new();
    for raw_line in raw_stderr.lines() {
        let line = normalize(raw_line);
        let is_indented = line.starts_with([' ', '\t']);
        if is_indented {
            continue;
        }
        let trimmed = line.trim();
        let is_summary = trimmed.split_once(' ').is_some_and(|(num, rest)| {
            !num.is_empty()
                && num.bytes().all(|b| b.is_ascii_digit())
                && matches!(rest, "error" | "errors" | "warning" | "warnings")
        });
        if trimmed.starts_with(&file_prefix)
            || trimmed.starts_with("error:")
            || trimmed.starts_with("warning:")
            || trimmed.starts_with("Note:")
            || is_summary
        {
            kept.push(trimmed.to_owned());
        }
    }
    if kept.is_empty() {
        "compilation failed (source lines redacted)".to_owned()
    } else {
        kept.join("\n")
    }
}

#[cfg(feature = "vm")]
fn compile_java_overlay(
    filename: &str,
    source: &str,
    min_sdk: u32,
    jdk: &JdkChoice,
    redact_source_lines: bool,
) -> std::result::Result<Vec<u8>, String> {
    let javac = locate_javac(jdk)?;
    let d8 = locate_d8()?;
    let tmp = OverlayTempDir::create()?;
    let stubs_src_dir = tmp.path().join("stubs_src");
    let stubs_pkg_dir = stubs_src_dir.join("dexrs");
    let stubs_classes_dir = tmp.path().join("stubs_classes");
    let src_dir = tmp.path().join("src");
    let classes_dir = tmp.path().join("classes");
    let dex_dir = tmp.path().join("dex");
    std::fs::create_dir(&stubs_src_dir)
        .and_then(|()| std::fs::create_dir(&stubs_pkg_dir))
        .and_then(|()| std::fs::create_dir(&stubs_classes_dir))
        .and_then(|()| std::fs::create_dir(&src_dir))
        .and_then(|()| std::fs::create_dir(&classes_dir))
        .and_then(|()| std::fs::create_dir(&dex_dir))
        .map_err(|e| format!("cannot prepare overlay build workspace: {e}"))?;

    // 1. Compile the compile-only `dexrs.Vm` bridge stub into an isolated `stubs_classes/`
    // directory (never passed to `d8` so `Ldexrs/Vm;` stays a pure VM intrinsic).
    let vm_stub_file = stubs_pkg_dir.join("Vm.java");
    std::fs::write(&vm_stub_file, DEXRS_VM_STUB_JAVA)
        .map_err(|e| format!("cannot write compile-only `dexrs/Vm.java` stub: {e}"))?;
    let mut stub_javac = std::process::Command::new(&javac);
    for var in STRIPPED_JAVA_ENV_VARS {
        stub_javac.env_remove(var);
    }
    stub_javac
        .args([
            "--release",
            "11",
            "-proc:none",
            "-implicit:none",
            "-sourcepath",
            "",
            "-cp",
            "",
            "-J-Xmx256m",
        ])
        .arg("-d")
        .arg(&stubs_classes_dir)
        .arg(&vm_stub_file);
    let stub_label = format!(
        "`{}` for compile-only `dexrs/Vm.java` stub",
        javac.display()
    );
    let stub_out = run_bounded_command(
        &mut stub_javac,
        &stub_label,
        OVERLAY_TOOL_TIMEOUT,
        OVERLAY_TOOL_MAX_STREAM_BYTES,
    )?;
    if !stub_out.status.success() {
        let stderr = String::from_utf8_lossy(&stub_out.stderr);
        return Err(format!(
            "javac failed compiling internal `dexrs/Vm.java` stub:\n{}",
            stderr.trim()
        ));
    }

    // 2. Compile the user's overlay `.java` into `classes/` with `-cp <stubs_classes>[:<android_jar>]`.
    let java_file = src_dir.join(filename);
    std::fs::write(&java_file, source)
        .map_err(|e| format!("cannot write temporary Java overlay `{filename}`: {e}"))?;

    let mut cp_entries: Vec<&Path> = vec![stubs_classes_dir.as_path()];
    let android_jar = locate_android_jar();
    if let Some(ref jar) = android_jar {
        cp_entries.push(jar.as_path());
    }
    let classpath = std::env::join_paths(cp_entries)
        .map_err(|e| format!("cannot build overlay javac classpath: {e}"))?;

    let mut javac_cmd = std::process::Command::new(&javac);
    for var in STRIPPED_JAVA_ENV_VARS {
        javac_cmd.env_remove(var);
    }
    javac_cmd
        .args([
            "-proc:none",
            "-implicit:none",
            "-sourcepath",
            "",
            "-J-Xmx256m",
            "--release",
            "11",
        ])
        .arg("-cp")
        .arg(&classpath)
        .arg("-d")
        .arg(&classes_dir)
        .arg(&java_file);
    let javac_label = format!("`{}` for overlay `{filename}`", javac.display());
    let javac_out = run_bounded_command(
        &mut javac_cmd,
        &javac_label,
        OVERLAY_TOOL_TIMEOUT,
        OVERLAY_TOOL_MAX_STREAM_BYTES,
    )?;
    if !javac_out.status.success() {
        let stderr_raw = String::from_utf8_lossy(&javac_out.stderr);
        let stderr_clean =
            sanitize_javac_diagnostics(&stderr_raw, filename, &java_file, redact_source_lines);
        let hint = if stderr_clean.contains("cannot find symbol") {
            "\nhint: `.java` overlays compile standalone against JDK 11, `dexrs.Vm`, and android.jar (if present); \
             use `import dexrs.Vm;` to invoke target APK methods/fields dynamically or redirect target methods via `--wire`"
        } else {
            ""
        };
        return Err(format!(
            "javac failed compiling overlay `{filename}`:\n{stderr_clean}{hint}"
        ));
    }

    // 3. Collect ONLY user `.class` files under `classes/` (NEVER `stubs_classes/dexrs/Vm.class`!)
    // and reject any user overlay that declares `Ldexrs/Vm;`.
    let mut class_files = Vec::new();
    collect_class_files(&classes_dir, &mut class_files)
        .map_err(|e| format!("cannot enumerate compiled `.class` files for `{filename}`: {e}"))?;
    class_files.sort();
    if class_files.is_empty() {
        return Err(format!(
            "javac produced no `.class` files for overlay `{filename}`"
        ));
    }
    let reserved_vm_class = classes_dir.join("dexrs").join("Vm.class");
    if class_files.iter().any(|p| p == &reserved_vm_class) {
        return Err(format!(
            "overlay `{filename}` cannot declare reserved sandbox intrinsic class {RESERVED_VM_BRIDGE_CLASS}"
        ));
    }

    let d8_min_api = min_sdk.clamp(1, 36);
    let mut d8_cmd = std::process::Command::new(&d8);
    for var in STRIPPED_JAVA_ENV_VARS {
        d8_cmd.env_remove(var);
    }
    d8_cmd
        .arg("--min-api")
        .arg(d8_min_api.to_string())
        .arg("--output")
        .arg(&dex_dir)
        .args(&class_files);
    let d8_label = format!("`{}` for overlay `{filename}`", d8.display());
    let d8_out = run_bounded_command(
        &mut d8_cmd,
        &d8_label,
        OVERLAY_TOOL_TIMEOUT,
        OVERLAY_TOOL_MAX_STREAM_BYTES,
    )?;
    if !d8_out.status.success() {
        let stderr = String::from_utf8_lossy(&d8_out.stderr);
        let stdout = String::from_utf8_lossy(&d8_out.stdout);
        let detail = if stderr.trim().is_empty() {
            stdout.trim()
        } else {
            stderr.trim()
        };
        return Err(format!(
            "d8 failed converting overlay `{filename}` to DEX:\n{detail}"
        ));
    }

    let out_dex = dex_dir.join("classes.dex");
    let dex_bytes = read_bounded_file(&out_dex, MAX_OVERLAY_DEX_BYTES, "compiled overlay DEX")?;
    validate_dex_magic(&dex_bytes, filename)?;
    Ok(dex_bytes)
}

#[cfg(feature = "vm")]
fn collect_class_files(dir: &Path, out: &mut Vec<PathBuf>) -> std::io::Result<()> {
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        let ftype = entry.file_type()?;
        if ftype.is_dir() {
            collect_class_files(&path, out)?;
        } else if ftype.is_file()
            && path.extension().and_then(std::ffi::OsStr::to_str) == Some("class")
        {
            out.push(path);
        }
    }
    Ok(())
}

#[cfg(feature = "vm")]
fn locate_javac(jdk: &JdkChoice) -> std::result::Result<PathBuf, String> {
    let exe = if cfg!(windows) { "javac.exe" } else { "javac" };
    if let JdkChoice::Jdk(p) = jdk {
        for cand in [
            p.join("bin").join(exe),
            p.join(exe),
            p.parent().map(|d| d.join(exe)).unwrap_or_default(),
        ] {
            if cand.is_file() {
                return Ok(cand);
            }
        }
    }
    if let Some(home) = std::env::var_os("JAVA_HOME") {
        let cand = PathBuf::from(home).join("bin").join(exe);
        if cand.is_file() {
            return Ok(cand);
        }
    }
    if let Some(found) = find_on_path(exe) {
        return Ok(found);
    }
    if let Ok(helper_jdk) = crate::jdkhelper::locate_jdk(&JdkChoice::Auto) {
        if helper_jdk.javac.is_file() {
            return Ok(helper_jdk.javac);
        }
    }
    Err("overlay `.java` compilation requires `javac` (JDK 11+); install a JDK, set JAVA_HOME, or pass a pre-compiled `.dex` overlay".to_owned())
}

#[cfg(feature = "vm")]
fn locate_d8() -> std::result::Result<PathBuf, String> {
    let exe = if cfg!(windows) { "d8.bat" } else { "d8" };
    // 1. PATH
    if let Some(found) = find_on_path(exe) {
        return Ok(found);
    }
    // 2. ~/.local/bin/d8
    if let Some(home) = std::env::var_os("HOME") {
        let cand = PathBuf::from(home).join(".local").join("bin").join(exe);
        if cand.is_file() {
            return Ok(cand);
        }
    }
    // 3. $ANDROID_SDK_ROOT/build-tools/*/d8, then $ANDROID_HOME/build-tools/*/d8 (highest version first)
    for var in ["ANDROID_SDK_ROOT", "ANDROID_HOME"] {
        if let Some(root) = std::env::var_os(var) {
            if let Some(found) =
                find_highest_version_tool(&PathBuf::from(root).join("build-tools"), exe)
            {
                return Ok(found);
            }
        }
    }
    Err(
        "overlay `.java` compilation requires Android `d8` (searched PATH, ~/.local/bin/d8, \
         $ANDROID_SDK_ROOT/build-tools/*/d8, $ANDROID_HOME/build-tools/*/d8); install Android \
         build-tools or pass a pre-compiled `.dex` overlay"
            .to_owned(),
    )
}

#[cfg(feature = "vm")]
fn locate_android_jar() -> Option<PathBuf> {
    for var in ["ANDROID_SDK_ROOT", "ANDROID_HOME"] {
        if let Some(root) = std::env::var_os(var) {
            if let Some(found) =
                find_highest_version_tool(&PathBuf::from(root).join("platforms"), "android.jar")
            {
                return Some(found);
            }
        }
    }
    None
}

#[cfg(feature = "vm")]
fn find_on_path(exe: &str) -> Option<PathBuf> {
    let paths = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&paths) {
        let cand = dir.join(exe);
        if cand.is_file() {
            return Some(cand);
        }
    }
    None
}

#[cfg(feature = "vm")]
fn find_highest_version_tool(parent: &Path, tool_rel: &str) -> Option<PathBuf> {
    let entries = std::fs::read_dir(parent).ok()?;
    let mut candidates: Vec<(Vec<u32>, String, PathBuf)> = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        let tool = path.join(tool_rel);
        if !tool.is_file() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        candidates.push((parse_version_key(&name), name, tool));
    }
    candidates.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| b.1.cmp(&a.1)));
    candidates.into_iter().next().map(|(_, _, p)| p)
}

#[cfg(feature = "vm")]
fn parse_version_key(name: &str) -> Vec<u32> {
    let mut parts = Vec::new();
    let mut cur: Option<u32> = None;
    for b in name.bytes() {
        if b.is_ascii_digit() {
            let digit = u32::from(b - b'0');
            cur = Some(cur.unwrap_or(0).saturating_mul(10).saturating_add(digit));
        } else if let Some(v) = cur.take() {
            parts.push(v);
        }
    }
    if let Some(v) = cur {
        parts.push(v);
    }
    parts
}

/// Serializes an [`EvalResponse`] to a [`JsonValue`] matching its field schema.
#[must_use]
pub fn eval_response_to_json(resp: &EvalResponse) -> JsonValue {
    let status = match resp.status {
        EvalStatus::Returned => "returned",
        EvalStatus::Void => "void",
        EvalStatus::Threw => "threw",
        EvalStatus::Refused => "refused",
    };
    let trace = JsonValue::Array(
        resp.trace
            .iter()
            .map(|entry| {
                JsonValue::object([
                    ("depth", JsonValue::int(i64::from(entry.depth))),
                    ("method", JsonValue::str(&entry.method)),
                    ("args", JsonValue::str(&entry.args_summary)),
                    ("args_summary", JsonValue::str(&entry.args_summary)),
                    ("outcome", JsonValue::str(&entry.outcome)),
                ])
            })
            .collect(),
    );
    let mutated_statics = JsonValue::Array(
        resp.mutated_statics
            .iter()
            .map(|s| {
                JsonValue::object([
                    ("field", JsonValue::str(&s.field)),
                    ("value", s.value.to_json()),
                ])
            })
            .collect(),
    );
    JsonValue::object([
        ("status", JsonValue::str(status)),
        (
            "value",
            resp.value
                .as_ref()
                .map_or(JsonValue::Null, WireValue::to_json),
        ),
        (
            "threw_class",
            resp.threw_class
                .as_deref()
                .map_or(JsonValue::Null, JsonValue::str),
        ),
        (
            "threw_message",
            resp.threw_message
                .as_deref()
                .map_or(JsonValue::Null, JsonValue::str),
        ),
        ("stack_trace", JsonValue::strs(&resp.stack_trace)),
        (
            "refusal",
            resp.refusal
                .as_deref()
                .map_or(JsonValue::Null, JsonValue::str),
        ),
        ("trace", trace),
        ("mutated_statics", mutated_statics),
        ("fuel_used", JsonValue::Number(resp.fuel_used.to_string())),
    ])
}

/// Maximum captured binary artifacts serialized inline in CLI `--json` output (matches
/// `dexrs-server`'s `MAX_INLINE_ARTIFACTS`).
const MAX_INLINE_ARTIFACTS: usize = 64;

/// Maximum raw byte length of a single captured artifact inlined as `"base64"` in CLI `--json`
/// output (256 KiB; matches `dexrs-server`'s `MAX_INLINE_ARTIFACT_B64_BYTES`).
const MAX_INLINE_ARTIFACT_B64_BYTES: usize = 256 * 1024;

/// Maximum cumulative raw byte length across all captured artifacts inlined as `"base64"` in one
/// CLI `--json` response (2 MiB; matches `dexrs-server`'s `MAX_TOTAL_INLINE_ARTIFACT_B64_BYTES`).
pub const MAX_TOTAL_INLINE_ARTIFACT_B64_BYTES: usize = 2 * 1024 * 1024;

/// Maximum ASCII character length of the sanitized basename portion of a dumped artifact filename.
#[cfg(any(feature = "vm", test))]
const MAX_ARTIFACT_BASENAME_LEN: usize = 80;

/// Defense-in-depth maximum number of artifacts written to disk by `--dump-artifacts`.
#[cfg(any(feature = "vm", test))]
const MAX_DUMP_ARTIFACTS: usize = 128;

/// Defense-in-depth maximum cumulative bytes written to disk by `--dump-artifacts` (32 MiB).
#[cfg(any(feature = "vm", test))]
const MAX_DUMP_TOTAL_BYTES: usize = 32 * 1024 * 1024;

#[cfg(any(feature = "vm", test))]
static DUMP_TMP_SEQ: AtomicU64 = AtomicU64::new(0);

/// Derives a strictly flat, sanitized ASCII basename from a virtual artifact path.
#[cfg(any(feature = "vm", test))]
fn sanitize_artifact_basename(path: &str) -> String {
    let seg = path.rsplit(['/', '\\']).next().unwrap_or("");
    let sanitized: String = seg
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_') {
                c
            } else {
                '_'
            }
        })
        .collect();
    let mut clean = sanitized.trim_matches('.').to_owned();
    while clean.contains("..") {
        clean = clean.replace("..", "_");
    }
    let trimmed = clean.trim_matches('.');
    if trimmed.is_empty() {
        return "artifact.bin".to_owned();
    }
    let clamped = trimmed
        .get(..trimmed.len().min(MAX_ARTIFACT_BASENAME_LEN))
        .unwrap_or("")
        .trim_matches('.');
    if clamped.is_empty() || clamped == "." || clamped == ".." {
        "artifact.bin".to_owned()
    } else {
        clamped.to_owned()
    }
}

/// Builds a strictly flat, validated dump filename `{idx:02}_{kind}_{sanitized_basename}`.
#[cfg(any(feature = "vm", test))]
fn artifact_dump_filename(idx: usize, artifact: &EvalArtifact) -> std::io::Result<String> {
    let base = sanitize_artifact_basename(&artifact.path);
    let filename = format!("{idx:02}_{}_{base}", artifact.kind.as_str());
    if filename.is_empty()
        || filename.contains('/')
        || filename.contains('\\')
        || filename.contains("..")
        || filename.contains('\0')
    {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            format!("refusing unsafe artifact filename `{filename}`"),
        ));
    }
    Ok(filename)
}

/// Walks every component of `dir`, rejecting any existing symlink component and creating missing
/// directories with mode `0700` on Unix.
#[cfg(any(feature = "vm", test))]
fn ensure_symlink_safe_dump_dir(dir: &Path) -> Result<()> {
    use std::path::Component;

    if dir.as_os_str().is_empty() {
        return Err(Error::Io(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "--dump-artifacts directory path must be non-empty",
        )));
    }

    let mut cur = PathBuf::new();
    for comp in dir.components() {
        match comp {
            Component::Prefix(p) => cur.push(p.as_os_str()),
            Component::RootDir => cur.push(comp.as_os_str()),
            Component::CurDir => {
                if cur.as_os_str().is_empty() {
                    cur.push(comp.as_os_str());
                }
            }
            Component::ParentDir => {
                cur.push(comp.as_os_str());
                let meta = std::fs::symlink_metadata(&cur)?;
                if meta.file_type().is_symlink() || !meta.file_type().is_dir() {
                    return Err(Error::Io(std::io::Error::new(
                        std::io::ErrorKind::InvalidInput,
                        format!(
                            "refusing to dump artifacts through symlink or non-directory `{}`",
                            cur.display()
                        ),
                    )));
                }
            }
            Component::Normal(seg) => {
                cur.push(seg);
                match std::fs::symlink_metadata(&cur) {
                    Ok(meta) => {
                        if meta.file_type().is_symlink() {
                            return Err(Error::Io(std::io::Error::new(
                                std::io::ErrorKind::InvalidInput,
                                format!(
                                    "refusing to dump artifacts through symlink component `{}`",
                                    cur.display()
                                ),
                            )));
                        }
                        if !meta.file_type().is_dir() {
                            return Err(Error::Io(std::io::Error::new(
                                std::io::ErrorKind::InvalidInput,
                                format!(
                                    "--dump-artifacts path component `{}` is not a directory",
                                    cur.display()
                                ),
                            )));
                        }
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                        let mut builder = std::fs::DirBuilder::new();
                        #[cfg(unix)]
                        {
                            use std::os::unix::fs::DirBuilderExt as _;
                            builder.mode(0o700);
                        }
                        match builder.create(&cur) {
                            Ok(()) => {}
                            Err(ce) if ce.kind() == std::io::ErrorKind::AlreadyExists => {
                                let meta = std::fs::symlink_metadata(&cur)?;
                                if meta.file_type().is_symlink() || !meta.file_type().is_dir() {
                                    return Err(Error::Io(std::io::Error::new(
                                        std::io::ErrorKind::InvalidInput,
                                        format!(
                                            "refusing to dump artifacts through symlink or non-directory `{}`",
                                            cur.display()
                                        ),
                                    )));
                                }
                            }
                            Err(ce) => return Err(Error::Io(ce)),
                        }
                    }
                    Err(e) => return Err(Error::Io(e)),
                }
            }
        }
    }

    let dir_meta = std::fs::symlink_metadata(dir)?;
    if dir_meta.file_type().is_symlink() || !dir_meta.file_type().is_dir() {
        return Err(Error::Io(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            format!(
                "refusing to dump artifacts into non-directory or symlink `{}`",
                dir.display()
            ),
        )));
    }
    Ok(())
}

/// Writes captured sandbox artifacts into `dir` using flat sanitized filenames and atomic
/// `create_new` + `rename`, rejecting symlinks along `dir` and enforcing defense-in-depth count
/// and cumulative byte caps.
#[cfg(any(feature = "vm", test))]
fn dump_artifacts_to_dir(dir: &Path, artifacts: &[EvalArtifact]) -> Result<Vec<PathBuf>> {
    if artifacts.len() > MAX_DUMP_ARTIFACTS {
        return Err(Error::Io(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            format!(
                "refusing to dump {} artifacts: exceeds limit of {MAX_DUMP_ARTIFACTS}",
                artifacts.len()
            ),
        )));
    }
    let total_bytes = artifacts
        .iter()
        .try_fold(0usize, |acc, art| acc.checked_add(art.bytes.len()))
        .ok_or_else(|| {
            Error::Io(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "cumulative artifact size overflow",
            ))
        })?;
    if total_bytes > MAX_DUMP_TOTAL_BYTES {
        return Err(Error::Io(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            format!(
                "refusing to dump {total_bytes} artifact bytes: exceeds limit of {MAX_DUMP_TOTAL_BYTES} bytes"
            ),
        )));
    }

    ensure_symlink_safe_dump_dir(dir)?;

    let pid = std::process::id();
    let mut written_bytes: usize = 0;
    let mut dumped = Vec::with_capacity(artifacts.len());
    for (idx, artifact) in artifacts.iter().enumerate() {
        written_bytes = written_bytes
            .checked_add(artifact.bytes.len())
            .filter(|&n| n <= MAX_DUMP_TOTAL_BYTES)
            .ok_or_else(|| {
                Error::Io(std::io::Error::new(
                    std::io::ErrorKind::InvalidInput,
                    format!(
                        "cumulative dumped artifact bytes exceed limit of {MAX_DUMP_TOTAL_BYTES}"
                    ),
                ))
            })?;

        let filename = artifact_dump_filename(idx, artifact)?;
        let out_path = dir.join(&filename);

        let mut allocated: Option<(PathBuf, std::fs::File)> = None;
        for _ in 0..16 {
            let seq = DUMP_TMP_SEQ.fetch_add(1, Ordering::Relaxed);
            let cand = dir.join(format!(".dexrs-tmp-{pid}-{idx}-{seq}"));
            let mut opts = std::fs::OpenOptions::new();
            opts.write(true).create_new(true);
            #[cfg(unix)]
            {
                use std::os::unix::fs::OpenOptionsExt as _;
                opts.mode(0o600);
            }
            match opts.open(&cand) {
                Ok(file) => {
                    allocated = Some((cand, file));
                    break;
                }
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(e) => return Err(Error::Io(e)),
            }
        }
        let Some((tmp_path, mut file)) = allocated else {
            return Err(Error::Io(std::io::Error::new(
                std::io::ErrorKind::AlreadyExists,
                "failed to allocate unique temporary file while dumping artifacts",
            )));
        };

        let commit = (|| -> std::io::Result<()> {
            file.write_all(&artifact.bytes)?;
            file.flush()?;
            drop(file);
            match std::fs::symlink_metadata(&out_path) {
                Ok(meta) => {
                    if meta.file_type().is_symlink() || !meta.file_type().is_file() {
                        return Err(std::io::Error::new(
                            std::io::ErrorKind::InvalidInput,
                            format!(
                                "refusing to overwrite symlink or non-regular file `{}`",
                                out_path.display()
                            ),
                        ));
                    }
                }
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => return Err(e),
            }
            std::fs::rename(&tmp_path, &out_path)
        })();
        if let Err(e) = commit {
            let _ = std::fs::remove_file(&tmp_path);
            return Err(Error::Io(e));
        }

        dumped.push(out_path);
    }
    Ok(dumped)
}

fn encode_hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len().saturating_mul(2));
    for &b in bytes {
        let _ = write!(out, "{b:02x}");
    }
    out
}

const fn b64_char(v: u32) -> char {
    match v & 0x3f {
        0..=25 => (b'A' + (v & 0x3f) as u8) as char,
        26..=51 => (b'a' + ((v & 0x3f) as u8 - 26)) as char,
        52..=61 => (b'0' + ((v & 0x3f) as u8 - 52)) as char,
        62 => '+',
        _ => '/',
    }
}

fn encode_base64(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len().div_ceil(3).saturating_mul(4));
    let mut i = 0usize;
    while i + 3 <= bytes.len() {
        let b0 = bytes.get(i).copied().unwrap_or(0);
        let b1 = bytes.get(i + 1).copied().unwrap_or(0);
        let b2 = bytes.get(i + 2).copied().unwrap_or(0);
        let triple = (u32::from(b0) << 16) | (u32::from(b1) << 8) | u32::from(b2);
        out.push(b64_char(triple >> 18));
        out.push(b64_char(triple >> 12));
        out.push(b64_char(triple >> 6));
        out.push(b64_char(triple));
        i += 3;
    }
    let rem = bytes.len() - i;
    if rem == 1 {
        let b0 = bytes.get(i).copied().unwrap_or(0);
        let triple = u32::from(b0) << 16;
        out.push(b64_char(triple >> 18));
        out.push(b64_char(triple >> 12));
        out.push('=');
        out.push('=');
    } else if rem == 2 {
        let b0 = bytes.get(i).copied().unwrap_or(0);
        let b1 = bytes.get(i + 1).copied().unwrap_or(0);
        let triple = (u32::from(b0) << 16) | (u32::from(b1) << 8);
        out.push(b64_char(triple >> 18));
        out.push(b64_char(triple >> 12));
        out.push(b64_char(triple >> 6));
        out.push('=');
    }
    out
}

fn artifact_to_json(
    artifact: &EvalArtifact,
    dumped_path: Option<&Path>,
    remaining_inline_bytes: &mut usize,
) -> JsonValue {
    let head = artifact.bytes.get(..16).unwrap_or(&artifact.bytes);
    let mut members = vec![
        ("kind".to_owned(), JsonValue::str(artifact.kind.as_str())),
        ("path".to_owned(), JsonValue::str(&artifact.path)),
        (
            "size".to_owned(),
            JsonValue::Number(artifact.bytes.len().to_string()),
        ),
        ("head_hex".to_owned(), JsonValue::str(&encode_hex(head))),
    ];
    if artifact.bytes.len() <= MAX_INLINE_ARTIFACT_B64_BYTES
        && artifact.bytes.len() <= *remaining_inline_bytes
    {
        *remaining_inline_bytes -= artifact.bytes.len();
        members.push((
            "base64".to_owned(),
            JsonValue::str(&encode_base64(&artifact.bytes)),
        ));
    } else {
        members.push(("base64_truncated".to_owned(), JsonValue::Bool(true)));
    }
    if let Some(p) = dumped_path {
        members.push((
            "dumped_path".to_owned(),
            JsonValue::str(&p.to_string_lossy()),
        ));
    }
    JsonValue::Object(members)
}

/// Serializes an [`EvalReport`] to a [`JsonValue`], appending `missing_env` and
/// `captured_artifacts` whenever non-empty.
#[must_use]
pub fn eval_report_to_json(report: &EvalReport) -> JsonValue {
    eval_report_to_json_with_dumps(report, &[])
}

fn eval_report_to_json_with_dumps(report: &EvalReport, dumped_paths: &[PathBuf]) -> JsonValue {
    let mut obj = eval_response_to_json(&report.response);
    if let JsonValue::Object(ref mut members) = obj {
        if !report.missing_env.is_empty() {
            let items: Vec<JsonValue> = report
                .missing_env
                .iter()
                .map(|m| {
                    JsonValue::object([
                        ("kind", JsonValue::str(&m.kind)),
                        ("class", JsonValue::str(&m.class)),
                        ("name", JsonValue::str(&m.name)),
                        ("descriptor", JsonValue::str(&m.descriptor)),
                        ("reason", JsonValue::str(&m.reason)),
                        (
                            "caller",
                            m.caller.as_deref().map_or(JsonValue::Null, JsonValue::str),
                        ),
                        ("suggested_mock", JsonValue::str(&m.suggested_mock)),
                    ])
                })
                .collect();
            members.push(("missing_env".to_owned(), JsonValue::Array(items)));
        }
        if !report.artifacts.is_empty() {
            let mut remaining_inline_bytes = MAX_TOTAL_INLINE_ARTIFACT_B64_BYTES;
            let items: Vec<JsonValue> = report
                .artifacts
                .iter()
                .take(MAX_INLINE_ARTIFACTS)
                .enumerate()
                .map(|(idx, art)| {
                    artifact_to_json(
                        art,
                        dumped_paths.get(idx).map(PathBuf::as_path),
                        &mut remaining_inline_bytes,
                    )
                })
                .collect();
            members.push(("captured_artifacts".to_owned(), JsonValue::Array(items)));
            if report.artifacts.len() > MAX_INLINE_ARTIFACTS {
                members.push((
                    "captured_artifacts_truncated".to_owned(),
                    JsonValue::Bool(true),
                ));
            }
        }
    }
    obj
}

#[cfg(feature = "vm")]
fn write_human(report: &EvalReport, dumped_paths: &[PathBuf], out: &mut dyn Write) -> Result<()> {
    let resp = &report.response;
    let status = match resp.status {
        EvalStatus::Returned => "returned",
        EvalStatus::Void => "void",
        EvalStatus::Threw => "threw",
        EvalStatus::Refused => "refused",
    };
    writeln!(out, "status: {status}")?;
    match resp.status {
        EvalStatus::Returned => {
            if let Some(val) = &resp.value {
                writeln!(out, "value: {}", format_wire_value(val))?;
            }
        }
        EvalStatus::Void => {}
        EvalStatus::Threw => {
            let cls = resp.threw_class.as_deref().unwrap_or("<unknown>");
            if let Some(msg) = &resp.threw_message {
                writeln!(out, "threw: {}: {}", Safe(cls), Safe(msg.as_ref()))?;
            } else {
                writeln!(out, "threw: {}", Safe(cls))?;
            }
            if !resp.stack_trace.is_empty() {
                writeln!(out, "stack_trace:")?;
                for frame in &resp.stack_trace {
                    writeln!(out, "  at {}", Safe(frame.as_ref()))?;
                }
            }
        }
        EvalStatus::Refused => {
            let reason = resp.refusal.as_deref().unwrap_or("refused");
            writeln!(out, "refusal: {}", Safe(reason))?;
        }
    }
    if resp.status != EvalStatus::Returned && !report.missing_env.is_empty() {
        writeln!(out, "missing_env:")?;
        for m in &report.missing_env {
            let sep = if m.descriptor.starts_with('(') {
                ""
            } else {
                ":"
            };
            if let Some(caller) = &m.caller {
                writeln!(
                    out,
                    "  [{}] {}->{}{}{} (from {}): {}",
                    Safe(m.kind.as_str()),
                    Safe(m.class.as_str()),
                    Safe(m.name.as_str()),
                    sep,
                    Safe(m.descriptor.as_str()),
                    Safe(caller.as_str()),
                    Safe(m.reason.as_str()),
                )?;
            } else {
                writeln!(
                    out,
                    "  [{}] {}->{}{}{}: {}",
                    Safe(m.kind.as_str()),
                    Safe(m.class.as_str()),
                    Safe(m.name.as_str()),
                    sep,
                    Safe(m.descriptor.as_str()),
                    Safe(m.reason.as_str()),
                )?;
            }
            writeln!(out, "    suggest: {}", Safe(m.suggested_mock.as_str()))?;
        }
    }
    if !resp.mutated_statics.is_empty() {
        writeln!(out, "mutated_statics:")?;
        for s in &resp.mutated_statics {
            writeln!(
                out,
                "  {} = {}",
                Safe(s.field.as_ref()),
                format_wire_value(&s.value)
            )?;
        }
    }
    if !report.artifacts.is_empty() {
        writeln!(out, "captured_artifacts:")?;
        for (idx, artifact) in report.artifacts.iter().enumerate() {
            let head = artifact.bytes.get(..16).unwrap_or(&artifact.bytes);
            let head_hex = encode_hex(head);
            if let Some(dumped) = dumped_paths.get(idx) {
                writeln!(
                    out,
                    "  [{idx:02}] {} {} ({} bytes, head={head_hex}) -> {}",
                    Safe(artifact.kind.as_str()),
                    Safe(artifact.path.as_ref()),
                    artifact.bytes.len(),
                    Safe(dumped.display()),
                )?;
            } else {
                writeln!(
                    out,
                    "  [{idx:02}] {} {} ({} bytes, head={head_hex})",
                    Safe(artifact.kind.as_str()),
                    Safe(artifact.path.as_ref()),
                    artifact.bytes.len(),
                )?;
            }
        }
    }
    if !resp.trace.is_empty() {
        writeln!(out, "trace:")?;
        for entry in &resp.trace {
            writeln!(
                out,
                "  [{}] {} ({}) {}",
                entry.depth,
                Safe(entry.method.as_ref()),
                Safe(entry.args_summary.as_ref()),
                Safe(entry.outcome.as_ref()),
            )?;
        }
    }
    writeln!(out, "fuel_used: {}", resp.fuel_used)?;
    Ok(())
}

/// Formats a [`WireValue`] for safe human-readable terminal output.
#[cfg(feature = "vm")]
fn format_wire_value(v: &WireValue) -> String {
    match v {
        WireValue::Int(n) => n.to_string(),
        WireValue::Long(n) => format!("{n}L"),
        WireValue::Float(bits) => format!("{}f", f32::from_bits(*bits)),
        WireValue::Double(bits) => format!("{}", f64::from_bits(*bits)),
        WireValue::Boolean(b) => b.to_string(),
        WireValue::Char(u) => match char::from_u32(u32::from(*u)) {
            Some(c) if !c.is_control() => format!("'{c}' (0x{u:04x})"),
            _ => format!("'\\u{u:04x}'"),
        },
        WireValue::Byte(b) => format!("{b} (byte)"),
        WireValue::Short(s) => format!("{s} (short)"),
        WireValue::String(units) => format_utf16_quoted(units),
        WireValue::Class(c) => format!("{}.class", Safe(c.as_ref())),
        WireValue::Null(ty) => format!("null ({})", Safe(ty.as_ref())),
        WireValue::Unknown { ty, .. } => format!("<unknown {}>", Safe(ty.as_ref())),
        WireValue::Array(arr) => format_wire_array(arr),
        WireValue::Object { ty, .. } => format!("<object {}>", Safe(ty.as_ref())),
    }
}

#[cfg(feature = "vm")]
fn format_wire_array(arr: &WireArray) -> String {
    match arr {
        WireArray::Byte(xs) => {
            let mut hex = String::with_capacity(xs.len().saturating_mul(2));
            for &b in xs {
                let _ = write!(hex, "{:02x}", b as u8);
            }
            format!("byte[{}] hex:{hex}", xs.len())
        }
        WireArray::Boolean(xs) => format!("boolean[{}] {xs:?}", xs.len()),
        WireArray::Char(xs) => format!("char[{}] {}", xs.len(), format_utf16_quoted(xs)),
        WireArray::Short(xs) => format!("short[{}] {xs:?}", xs.len()),
        WireArray::Int(xs) => format!("int[{}] {xs:?}", xs.len()),
        WireArray::Long(xs) => format!("long[{}] {xs:?}", xs.len()),
        WireArray::Float(xs) => {
            let vals: Vec<f32> = xs.iter().map(|b| f32::from_bits(*b)).collect();
            format!("float[{}] {vals:?}", xs.len())
        }
        WireArray::Double(xs) => {
            let vals: Vec<f64> = xs.iter().map(|b| f64::from_bits(*b)).collect();
            format!("double[{}] {vals:?}", xs.len())
        }
        WireArray::Ref { ty, items } => {
            let rendered: Vec<String> = items.iter().map(format_wire_value).collect();
            format!(
                "{}[{}] [{}]",
                Safe(ty.as_ref()),
                items.len(),
                rendered.join(", ")
            )
        }
    }
}

#[cfg(feature = "vm")]
fn format_utf16_quoted(units: &[u16]) -> String {
    let mut out = String::with_capacity(units.len() + 2);
    out.push('"');
    for decoded in std::char::decode_utf16(units.iter().copied()) {
        match decoded {
            Ok('"') => out.push_str("\\\""),
            Ok('\\') => out.push_str("\\\\"),
            Ok('\n') => out.push_str("\\n"),
            Ok('\r') => out.push_str("\\r"),
            Ok('\t') => out.push_str("\\t"),
            Ok(c) if c.is_control() => {
                let _ = write!(out, "\\u{:04x}", u32::from(c));
            }
            Ok(c) => {
                let _ = write!(out, "{}", Safe(c));
            }
            Err(unpaired) => {
                let _ = write!(out, "\\u{:04x}", unpaired.unpaired_surrogate());
            }
        }
    }
    out.push('"');
    out
}

fn is_valid_hex_digits(hex: &str) -> bool {
    !hex.is_empty() && hex.bytes().all(|b| b.is_ascii_hexdigit())
}

fn parse_i8_radix(s: &str) -> Option<i8> {
    if let Some(hex) = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) {
        if !is_valid_hex_digits(hex) {
            return None;
        }
        u8::from_str_radix(hex, 16).ok().map(|u| u as i8)
    } else if let Some(hex) = s.strip_prefix("-0x").or_else(|| s.strip_prefix("-0X")) {
        if !is_valid_hex_digits(hex) {
            return None;
        }
        i16::from_str_radix(hex, 16)
            .ok()
            .and_then(|v| i8::try_from(-v).ok())
    } else {
        s.parse::<i8>().ok()
    }
}

fn parse_i16_radix(s: &str) -> Option<i16> {
    if let Some(hex) = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) {
        if !is_valid_hex_digits(hex) {
            return None;
        }
        u16::from_str_radix(hex, 16).ok().map(|u| u as i16)
    } else if let Some(hex) = s.strip_prefix("-0x").or_else(|| s.strip_prefix("-0X")) {
        if !is_valid_hex_digits(hex) {
            return None;
        }
        i32::from_str_radix(hex, 16)
            .ok()
            .and_then(|v| i16::try_from(-v).ok())
    } else {
        s.parse::<i16>().ok()
    }
}

fn parse_u16_radix(s: &str) -> Option<u16> {
    if let Some(hex) = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) {
        if !is_valid_hex_digits(hex) {
            return None;
        }
        u16::from_str_radix(hex, 16).ok()
    } else {
        s.parse::<u16>().ok()
    }
}

fn parse_i32_radix(s: &str) -> Option<i32> {
    if let Some(hex) = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) {
        if !is_valid_hex_digits(hex) {
            return None;
        }
        u32::from_str_radix(hex, 16).ok().map(|u| u as i32)
    } else if let Some(hex) = s.strip_prefix("-0x").or_else(|| s.strip_prefix("-0X")) {
        if !is_valid_hex_digits(hex) {
            return None;
        }
        i64::from_str_radix(hex, 16)
            .ok()
            .and_then(|v| i32::try_from(-v).ok())
    } else {
        s.parse::<i32>().ok()
    }
}

fn parse_i64_radix(s: &str) -> Option<i64> {
    if let Some(hex) = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) {
        if !is_valid_hex_digits(hex) {
            return None;
        }
        u64::from_str_radix(hex, 16).ok().map(|u| u as i64)
    } else if let Some(hex) = s.strip_prefix("-0x").or_else(|| s.strip_prefix("-0X")) {
        if !is_valid_hex_digits(hex) {
            return None;
        }
        i128::from_str_radix(hex, 16)
            .ok()
            .and_then(|v| i64::try_from(-v).ok())
    } else {
        s.parse::<i64>().ok()
    }
}

fn parse_char_literal(s: &str) -> Option<u16> {
    if let Some(inner) = s.strip_prefix('\'').and_then(|x| x.strip_suffix('\'')) {
        let mut chars = inner.chars();
        let ch = chars.next()?;
        if chars.next().is_some() {
            return None;
        }
        return u16::try_from(u32::from(ch)).ok();
    }
    if let Some(hex) = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) {
        if !is_valid_hex_digits(hex) {
            return None;
        }
        return u16::from_str_radix(hex, 16).ok();
    }
    if let Ok(code) = s.parse::<u16>() {
        return Some(code);
    }
    let mut chars = s.chars();
    let ch = chars.next()?;
    if chars.next().is_some() {
        return None;
    }
    u16::try_from(u32::from(ch)).ok()
}

fn decode_hex(s: &str) -> Option<Vec<u8>> {
    let s = s
        .strip_prefix("0x")
        .or_else(|| s.strip_prefix("0X"))
        .unwrap_or(s);
    if s.len() % 2 != 0 {
        return None;
    }
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len() / 2);
    let mut i = 0;
    while i < bytes.len() {
        let hi = hex_nibble(*bytes.get(i)?)?;
        let lo = hex_nibble(*bytes.get(i + 1)?)?;
        out.push((hi << 4) | lo);
        i += 2;
    }
    Some(out)
}

const fn hex_nibble(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

/// Pure-Rust Base64 decoder accepting standard (`+`/`/`) and URL-safe (`-`/`_`) alphabets,
/// with or without `=` padding, checking the decoded length against `max_bytes` before allocating.
fn decode_base64(input: &str, max_bytes: usize) -> std::result::Result<Vec<u8>, &'static str> {
    if input.is_empty() {
        return Ok(Vec::new());
    }
    let bytes = input.as_bytes();
    let mut trimmed = bytes;
    let mut pad = 0usize;
    while let Some(&b'=') = trimmed.last() {
        pad += 1;
        trimmed = trimmed
            .get(..trimmed.len() - 1)
            .ok_or("invalid base64 length")?;
        if pad > 2 {
            return Err("invalid base64 padding");
        }
    }
    if pad > 0 && bytes.len() % 4 != 0 {
        return Err("invalid base64 length");
    }
    let rem = trimmed.len() % 4;
    if rem == 1 {
        return Err("invalid base64 length");
    }
    let exact_len = (trimmed.len() / 4)
        .saturating_mul(3)
        .saturating_add(match rem {
            2 => 1,
            3 => 2,
            _ => 0,
        });
    if exact_len > max_bytes {
        return Err("exceeds maximum permitted byte array size");
    }
    let mut out = Vec::with_capacity(exact_len);
    let mut idx = 0;
    while idx + 4 <= trimmed.len() {
        let v0 =
            b64_val(*trimmed.get(idx).ok_or("invalid base64")?).ok_or("invalid base64 byte")?;
        let v1 =
            b64_val(*trimmed.get(idx + 1).ok_or("invalid base64")?).ok_or("invalid base64 byte")?;
        let v2 =
            b64_val(*trimmed.get(idx + 2).ok_or("invalid base64")?).ok_or("invalid base64 byte")?;
        let v3 =
            b64_val(*trimmed.get(idx + 3).ok_or("invalid base64")?).ok_or("invalid base64 byte")?;
        out.push((v0 << 2) | (v1 >> 4));
        out.push((v1 << 4) | (v2 >> 2));
        out.push((v2 << 6) | v3);
        idx += 4;
    }
    let tail = trimmed.len() - idx;
    if tail == 2 {
        let v0 =
            b64_val(*trimmed.get(idx).ok_or("invalid base64")?).ok_or("invalid base64 byte")?;
        let v1 =
            b64_val(*trimmed.get(idx + 1).ok_or("invalid base64")?).ok_or("invalid base64 byte")?;
        out.push((v0 << 2) | (v1 >> 4));
    } else if tail == 3 {
        let v0 =
            b64_val(*trimmed.get(idx).ok_or("invalid base64")?).ok_or("invalid base64 byte")?;
        let v1 =
            b64_val(*trimmed.get(idx + 1).ok_or("invalid base64")?).ok_or("invalid base64 byte")?;
        let v2 =
            b64_val(*trimmed.get(idx + 2).ok_or("invalid base64")?).ok_or("invalid base64 byte")?;
        out.push((v0 << 2) | (v1 >> 4));
        out.push((v1 << 4) | (v2 >> 2));
    }
    Ok(out)
}

const fn b64_val(b: u8) -> Option<u8> {
    match b {
        b'A'..=b'Z' => Some(b - b'A'),
        b'a'..=b'z' => Some(b - b'a' + 26),
        b'0'..=b'9' => Some(b - b'0' + 52),
        b'+' | b'-' => Some(62),
        b'/' | b'_' => Some(63),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_all_typed_arg_prefixes_and_bare_literals() {
        assert_eq!(
            parse_arg_value("null", None).unwrap(),
            WireValue::Null("Ljava/lang/Object;".into())
        );
        assert_eq!(
            parse_arg_value("null", Some("Ljava/lang/String;")).unwrap(),
            WireValue::Null("Ljava/lang/String;".into())
        );
        assert_eq!(
            parse_arg_value("null:Landroid/content/Context;", None).unwrap(),
            WireValue::Null("Landroid/content/Context;".into())
        );
        assert_eq!(
            parse_arg_value("z:true", None).unwrap(),
            WireValue::Boolean(true)
        );
        assert_eq!(
            parse_arg_value("z:false", None).unwrap(),
            WireValue::Boolean(false)
        );
        assert_eq!(parse_arg_value("b:-1", None).unwrap(), WireValue::Byte(-1));
        assert_eq!(
            parse_arg_value("b:0xff", None).unwrap(),
            WireValue::Byte(-1)
        );
        assert_eq!(
            parse_arg_value("s:-32000", None).unwrap(),
            WireValue::Short(-32000)
        );
        assert_eq!(
            parse_arg_value("c:A", None).unwrap(),
            WireValue::Char(u16::from(b'A'))
        );
        assert_eq!(parse_arg_value("c:65", None).unwrap(), WireValue::Char(65));
        assert_eq!(
            parse_arg_value("c:'0'", None).unwrap(),
            WireValue::Char(u16::from(b'0'))
        );
        assert_eq!(parse_arg_value("i:42", None).unwrap(), WireValue::Int(42));
        assert_eq!(
            parse_arg_value("i:-0x10", None).unwrap(),
            WireValue::Int(-16)
        );
        assert_eq!(
            parse_arg_value("j:9000000000", None).unwrap(),
            WireValue::Long(9_000_000_000)
        );
        assert_eq!(
            parse_arg_value("f:1.5", None).unwrap(),
            WireValue::Float(1.5f32.to_bits())
        );
        assert_eq!(
            parse_arg_value("d:2.25", None).unwrap(),
            WireValue::Double(2.25f64.to_bits())
        );
        assert_eq!(
            parse_arg_value("str:hello world", None).unwrap(),
            WireValue::string("hello world")
        );
        assert_eq!(
            parse_arg_value("str:", None).unwrap(),
            WireValue::string("")
        );
        assert_eq!(
            parse_arg_value("bytes:hex:0102ff", None).unwrap(),
            WireValue::Array(WireArray::Byte(vec![1, 2, -1]))
        );
        assert_eq!(
            parse_arg_value("bytes:hex:", None).unwrap(),
            WireValue::Array(WireArray::Byte(vec![]))
        );
        assert_eq!(
            parse_arg_value("bytes:b64:SGVsbG8=", None).unwrap(),
            WireValue::Array(WireArray::Byte(b"Hello".iter().map(|&b| b as i8).collect()))
        );
        assert_eq!(
            parse_arg_value("bytes:b64:SGk", None).unwrap(),
            WireValue::Array(WireArray::Byte(b"Hi".iter().map(|&b| b as i8).collect()))
        );
        assert_eq!(
            parse_arg_value("ints:1, -2, 0x10", None).unwrap(),
            WireValue::Array(WireArray::Int(vec![1, -2, 16]))
        );
        assert_eq!(
            parse_arg_value("ints:", None).unwrap(),
            WireValue::Array(WireArray::Int(vec![]))
        );
        assert_eq!(
            parse_arg_value("longs:1, -2, 0xdeadbeef, 9000000000L", None).unwrap(),
            WireValue::Array(WireArray::Long(vec![1, -2, 0xdead_beef, 9_000_000_000]))
        );
        assert_eq!(
            parse_arg_value("longs:", None).unwrap(),
            WireValue::Array(WireArray::Long(vec![]))
        );
        assert_eq!(
            parse_arg_value("shorts:1, -32000, 0x10, -0x10", None).unwrap(),
            WireValue::Array(WireArray::Short(vec![1, -32000, 16, -16]))
        );
        assert_eq!(
            parse_arg_value("shorts:", None).unwrap(),
            WireValue::Array(WireArray::Short(vec![]))
        );
        assert_eq!(
            parse_arg_value(r"chars:Hi\u0021", None).unwrap(),
            WireValue::Array(WireArray::Char(vec![b'H' as u16, b'i' as u16, b'!' as u16]))
        );
        assert_eq!(
            parse_arg_value("chars:", None).unwrap(),
            WireValue::Array(WireArray::Char(vec![]))
        );
        assert_eq!(
            parse_arg_value("chars:codes:65, 66, 0x43", None).unwrap(),
            WireValue::Array(WireArray::Char(vec![65, 66, 67]))
        );
        assert_eq!(
            parse_arg_value("chars:codes:", None).unwrap(),
            WireValue::Array(WireArray::Char(vec![]))
        );
        assert_eq!(
            parse_arg_value("booleans:true, false, 1, 0", None).unwrap(),
            WireValue::Array(WireArray::Boolean(vec![true, false, true, false]))
        );
        assert_eq!(
            parse_arg_value("booleans:", None).unwrap(),
            WireValue::Array(WireArray::Boolean(vec![]))
        );
        assert_eq!(
            parse_arg_value("floats:1.5, -2.0", None).unwrap(),
            WireValue::Array(WireArray::Float(vec![
                1.5_f32.to_bits(),
                (-2.0_f32).to_bits()
            ]))
        );
        assert_eq!(
            parse_arg_value("floats:", None).unwrap(),
            WireValue::Array(WireArray::Float(vec![]))
        );
        assert_eq!(
            parse_arg_value("doubles:1.25, -3.5", None).unwrap(),
            WireValue::Array(WireArray::Double(vec![
                1.25_f64.to_bits(),
                (-3.5_f64).to_bits()
            ]))
        );
        assert_eq!(
            parse_arg_value("doubles:", None).unwrap(),
            WireValue::Array(WireArray::Double(vec![]))
        );
        assert_eq!(
            parse_arg_value(r"strings:alpha,\u0042eta,gamma", None).unwrap(),
            WireValue::Array(WireArray::Ref {
                ty: "[Ljava/lang/String;".into(),
                items: vec![
                    WireValue::string("alpha"),
                    WireValue::string("Beta"),
                    WireValue::string("gamma"),
                ],
            })
        );
        assert_eq!(
            parse_arg_value("strings:", None).unwrap(),
            WireValue::Array(WireArray::Ref {
                ty: "[Ljava/lang/String;".into(),
                items: vec![],
            })
        );

        // Bare literals
        assert_eq!(
            parse_arg_value("true", None).unwrap(),
            WireValue::Boolean(true)
        );
        assert_eq!(
            parse_arg_value("false", None).unwrap(),
            WireValue::Boolean(false)
        );
        assert_eq!(
            parse_arg_value("\"hello\\n\"", None).unwrap(),
            WireValue::string("hello\n")
        );
        assert_eq!(parse_arg_value("-7", None).unwrap(), WireValue::Int(-7));
        assert_eq!(
            parse_arg_value("1234567890123L", None).unwrap(),
            WireValue::Long(1_234_567_890_123)
        );
        assert_eq!(parse_arg_value("7", Some("J")).unwrap(), WireValue::Long(7));

        // Error cases
        for bad in [
            "z:maybe",
            "b:999",
            "s:99999",
            "c:ab",
            "i:nope",
            "j:nope",
            "f:nope",
            "d:nope",
            "bytes:hex:abc",
            "bytes:hex:zz",
            "bytes:b64:!!!",
            "ints:1,nope",
            "longs:1,nope",
            "shorts:99999",
            "chars:codes:70000",
            "chars:codes:nope",
            r"chars:\u12",
            "booleans:maybe",
            "floats:nope",
            "doubles:nope",
            r"strings:ok,\uGGGG",
            "null:I",
            "bare_ident",
        ] {
            assert!(
                parse_arg_value(bad, None).is_err(),
                "expected err for {bad}"
            );
        }
    }

    #[test]
    fn parses_mock_and_caller_specs() {
        let m = parse_mock_spec("Lcom/example/Key;->get()Ljava/lang/String;=str:secret=1").unwrap();
        assert_eq!(&*m.member.class, "Lcom/example/Key;");
        assert_eq!(&*m.member.name, "get");
        assert_eq!(&*m.member.descriptor, "()Ljava/lang/String;");
        assert_eq!(m.return_value, WireValue::string("secret=1"));

        let b64_mock = parse_mock_spec("Lcom/example/Key;->raw()[B=bytes:b64:SGVsbG8=").unwrap();
        assert_eq!(
            b64_mock.return_value,
            WireValue::Array(WireArray::Byte(b"Hello".iter().map(|&b| b as i8).collect()))
        );

        let field_mock = parse_mock_spec("Lcom/example/Cfg;->FLAG:Z=true").unwrap();
        assert_eq!(&*field_mock.member.name, "FLAG");
        assert_eq!(&*field_mock.member.descriptor, "Z");
        assert_eq!(field_mock.return_value, WireValue::Boolean(true));

        let long_arr_mock = parse_mock_spec(
            "Lcom/example/Cfg;->\u{03be}\u{03c9}\u{0439}\u{03c7}w:[J=longs:1,2,0x10",
        )
        .unwrap();
        assert_eq!(
            &*long_arr_mock.member.name,
            "\u{03be}\u{03c9}\u{0439}\u{03c7}w"
        );
        assert_eq!(&*long_arr_mock.member.descriptor, "[J");
        assert_eq!(
            long_arr_mock.return_value,
            WireValue::Array(WireArray::Long(vec![1, 2, 16]))
        );

        assert_eq!(parse_trace_limit("0").unwrap(), None);
        assert_eq!(parse_trace_limit("none").unwrap(), None);
        assert_eq!(parse_trace_limit("UNLIMITED").unwrap(), None);
        assert_eq!(parse_trace_limit("1234").unwrap(), Some(1234));
        assert!(parse_trace_limit("-1").is_err());
        assert!(parse_trace_limit("abc").is_err());

        assert!(parse_mock_spec("no_equals").is_err());
        assert!(parse_mock_spec("bad->foo()I=1").is_err());

        let c1 = parse_caller_spec("com.example.Main:onCreate").unwrap();
        assert_eq!(&*c1.class_name, "com.example.Main");
        assert_eq!(&*c1.method_name, "onCreate");
        assert_eq!(c1.line_number, -1);

        let c2 = parse_caller_spec("Lcom/example/Main;:onCreate:42").unwrap();
        assert_eq!(&*c2.class_name, "com.example.Main");
        assert_eq!(&*c2.method_name, "onCreate");
        assert_eq!(c2.line_number, 42);

        assert!(parse_caller_spec("onlyclass").is_err());
        assert!(parse_caller_spec("cls:method:abc").is_err());
        assert!(parse_caller_spec("cls:method:-2").is_err());
        assert!(parse_caller_spec(":method").is_err());
    }

    #[test]
    fn validate_cli_arg_allows_bare_floats_longs_and_chars() {
        for ok in [
            "1.5",
            "-0.25",
            "3000000000",
            "-3000000000",
            "'A'",
            "A",
            "true",
            "null",
            "\"hi\"",
            "i:42",
            "bytes:hex:0102",
        ] {
            assert!(validate_cli_arg(ok).is_ok(), "expected ok for {ok}");
        }
        for bad in ["bad_literal", "i:nope", "bytes:hex:zz", "'ab'"] {
            assert!(validate_cli_arg(bad).is_err(), "expected err for {bad}");
        }
        assert!(decode_base64("AQID", 2).is_err());
        assert_eq!(decode_base64("AQID", 3).unwrap(), vec![1, 2, 3]);
    }

    #[cfg(feature = "vm")]
    #[test]
    fn lazy_jdk_session_does_not_poison_after_startup_failure() {
        use dexrs_plugin::JdkSession;

        let api = crate::jdkhelper::ApiRange {
            min: crate::jdkhelper::CLASS_SET_API,
            max: crate::jdkhelper::CLASS_SET_API,
        };
        let session = LazyJdkSession::new(
            JdkChoice::Jdk(PathBuf::from("/nonexistent/dexrs-jdk-helper-missing")),
            api,
            true,
        );
        assert!(session.open_session().is_err());
        // Helper slot stays None (unpoisoned) so subsequent requests can retry.
        assert!(session.helper.lock().unwrap().is_none());
        assert!(session.open_session().is_err());
        assert!(session.close_session(1).is_ok());
    }

    #[test]
    fn asset_path_sanitization_rejects_traversal() {
        assert_eq!(sanitize_asset_rel_path("config.bin"), Some("config.bin"));
        assert_eq!(
            sanitize_asset_rel_path("sub/dir/data.txt"),
            Some("sub/dir/data.txt")
        );
        for bad in [
            "",
            "/etc/passwd",
            "C:secret",
            "c:/secret",
            "../secret",
            "a/../b",
            "a/./b",
            "a//b",
            "a\\b",
            "a\0b",
        ] {
            assert_eq!(sanitize_asset_rel_path(bad), None, "{bad}");
        }
    }

    #[test]
    fn eval_response_json_matches_schema() {
        let resp = EvalResponse {
            status: EvalStatus::Returned,
            value: Some(WireValue::string("ok")),
            threw_class: None,
            threw_message: None,
            stack_trace: Vec::new(),
            refusal: None,
            trace: vec![dexrs_plugin::EvalTraceEntry {
                depth: 0,
                method: "La/B;->f(I)Ljava/lang/String;".into(),
                args_summary: "42".into(),
                outcome: "= \"ok\"".into(),
            }],
            mutated_statics: vec![dexrs_plugin::EvalStaticChange {
                field: "La/B;->X:I".into(),
                value: WireValue::Int(7),
            }],
            fuel_used: 99,
        };
        let text = eval_response_to_json(&resp).to_json();
        let parsed = JsonValue::parse_compact(&text).unwrap();
        assert_eq!(
            parsed
                .get("status")
                .and_then(JsonValue::as_string)
                .as_deref(),
            Some("returned")
        );
        assert_eq!(
            parsed.get("fuel_used").and_then(JsonValue::as_u64),
            Some(99)
        );
        assert_eq!(
            parsed
                .get("value")
                .and_then(|v| WireValue::from_json(v).ok()),
            Some(WireValue::string("ok"))
        );
        assert!(
            parsed
                .get("threw_class")
                .is_some_and(|v| matches!(v, JsonValue::Null))
        );
        assert!(
            parsed
                .get("refusal")
                .is_some_and(|v| matches!(v, JsonValue::Null))
        );
        let trace_entry = &parsed.get("trace").unwrap().items()[0];
        assert_eq!(
            trace_entry
                .get("args")
                .and_then(JsonValue::as_string)
                .as_deref(),
            Some("42")
        );
        assert_eq!(
            trace_entry
                .get("args_summary")
                .and_then(JsonValue::as_string)
                .as_deref(),
            Some("42")
        );
    }

    #[test]
    fn overlay_java_filename_validation_enforces_identifier_stem() {
        for ok in ["Hook.java", "_Probe1.java", "a.java", "A_B_2.java"] {
            assert!(
                validate_overlay_java_filename(ok).is_ok(),
                "expected ok for {ok}"
            );
        }
        for bad in [
            "",
            ".java",
            "@arg.java",
            "-bad.java",
            "1Bad.java",
            "Bad Name.java",
            "Upper.JAVA",
            "../Escape.java",
            "dir/Hook.java",
            "Hook.txt",
        ] {
            assert!(
                validate_overlay_java_filename(bad).is_err(),
                "expected err for {bad}"
            );
        }
        assert!(parse_overlay_path("/tmp/@arg.java").is_err());
        assert!(parse_overlay_path("/tmp/-bad.java").is_err());
        assert!(parse_overlay_path("/tmp/Upper.JAVA").is_err());
        assert!(parse_overlay_path("/tmp/Hook.java").is_ok());
    }

    #[cfg(feature = "vm")]
    #[test]
    fn sanitize_javac_diagnostics_redacts_source_lines_for_java_file() {
        let java_file = Path::new("/tmp/dexrs-overlay-deadbeef/src/Secret.java");
        let raw = "\
/tmp/dexrs-overlay-deadbeef/src/Secret.java:3: error: ';' expected
    private static final String TOKEN = \"TOP_SECRET_VALUE\"
                                                          ^
/tmp/dexrs-overlay-deadbeef/src/Secret.java:5: error: cannot find symbol
    return missingSecretHelper();
           ^
  symbol:   method missingSecretHelper()
  location: class Secret
2 errors
";
        let redacted = sanitize_javac_diagnostics(raw, "Secret.java", java_file, true);
        assert!(
            redacted.contains("Secret.java:3: error: ';' expected"),
            "{redacted}"
        );
        assert!(
            redacted.contains("Secret.java:5: error: cannot find symbol"),
            "{redacted}"
        );
        assert!(redacted.contains("2 errors"), "{redacted}");
        assert!(!redacted.contains("TOP_SECRET_VALUE"), "{redacted}");
        assert!(!redacted.contains("missingSecretHelper"), "{redacted}");
        assert!(!redacted.contains("dexrs-overlay-deadbeef"), "{redacted}");
    }

    #[cfg(all(feature = "vm", unix))]
    #[test]
    fn overlay_temp_dir_is_exclusive_mode_700_and_cleaned_on_drop() {
        use std::os::unix::fs::PermissionsExt as _;

        let dir_path = {
            let tmp = OverlayTempDir::create().unwrap();
            let p = tmp.path().to_path_buf();
            let mode = std::fs::metadata(&p).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o700, "expected 0700 mode, got {mode:o}");
            let name = p.file_name().unwrap().to_str().unwrap();
            assert!(
                name.starts_with("dexrs-overlay-") && name.len() == "dexrs-overlay-".len() + 32,
                "expected 128-bit hex suffix, got {name}"
            );
            p
        };
        assert!(!dir_path.exists());
    }

    #[cfg(all(feature = "vm", unix))]
    #[test]
    fn run_bounded_command_caps_output_and_enforces_timeout() {
        use std::time::Duration;

        // Output capping: emit 16 KiB, cap at 256 bytes without deadlock or OOM.
        let mut big = std::process::Command::new("sh");
        big.args(["-c", "dd if=/dev/zero bs=1024 count=16 2>/dev/null"]);
        let out = run_bounded_command(&mut big, "dd", Duration::from_secs(5), 256).unwrap();
        assert!(out.status.success());
        assert_eq!(out.stdout.len(), 256);

        // Wall-clock timeout: kill a sleeping child promptly.
        let mut slow = std::process::Command::new("sh");
        slow.args(["-c", "sleep 10"]);
        let err = run_bounded_command(&mut slow, "sleep", Duration::from_millis(100), 1024)
            .err()
            .unwrap();
        assert!(err.contains("timed out"), "{err}");
    }

    #[test]
    fn unicode_escape_helpers_and_escaped_cli_mock_wire_specs() {
        assert_eq!(unescape_java_unicode("plain").unwrap(), "plain");
        assert_eq!(
            unescape_java_unicode(r"Lpkg/Target;->\u0435ay()I").unwrap(),
            "Lpkg/Target;->\u{0435}ay()I"
        );
        assert_eq!(unescape_java_unicode(r"\uD83D\uDE00").unwrap(), "\u{1F600}");
        assert_eq!(
            escape_non_ascii_unicode("Lpkg/Target;->\u{0435}ay()I"),
            r"Lpkg/Target;->\u0435ay()I"
        );
        assert_eq!(confusable_skeleton("\u{0435}ay"), "eay");
        assert_eq!(confusable_skeleton("\u{03B1}\u{03C1}\u{03C4}"), "apt");

        for bad in [r"\u12", r"\uGGGG", r"\uD800", r"\uDC00", r"\uD800\u0041"] {
            assert!(unescape_java_unicode(bad).is_err(), "{bad}");
        }

        let m = parse_mock_spec(r"Lpkg/\u0412o;->\u0435ay()I=42").unwrap();
        assert_eq!(m.member.class.as_ref(), "Lpkg/\u{0412}o;");
        assert_eq!(m.member.name.as_ref(), "\u{0435}ay");
        assert_eq!(m.return_value, WireValue::Int(42));

        let w = parse_wire_spec(r"Lpkg/\u0412o;->\u0435ay()I=Lprobe/K;->\u0430bc()I").unwrap();
        assert_eq!(w.target_class, "Lpkg/\u{0412}o;");
        assert_eq!(w.target_name, "\u{0435}ay");
        assert_eq!(w.replacement_name, "\u{0430}bc");

        assert!(parse_mock_spec(r"Lpkg/A;->\u12()I=1").is_err());
        assert!(parse_wire_spec(r"Lpkg/A;->\u12()I=Lprobe/K;->g()I").is_err());
    }

    #[test]
    fn hex_radix_parsers_reject_double_signs_and_empty_digits() {
        for bad in [
            "b:-0x-1",
            "b:0x+1",
            "b:-0x+1",
            "b:0x",
            "s:-0x-10",
            "s:0x+10",
            "s:-0x+10",
            "s:0x",
            "i:-0x-10",
            "i:0x+10",
            "i:-0x+10",
            "i:0x",
            "j:-0x-10",
            "j:0x+10",
            "j:-0x+10",
            "j:0x",
            "c:0x+41",
            "chars:codes:0x+41",
            "ints:-0x-10",
            "longs:0x+10",
            "shorts:-0x+10",
        ] {
            assert!(
                parse_arg_value(bad, None).is_err(),
                "expected double-sign/empty hex rejection for `{bad}`"
            );
        }
        assert_eq!(
            parse_arg_value("i:-0x10", None).unwrap(),
            WireValue::Int(-16)
        );
        assert_eq!(
            parse_arg_value("j:-0x10", None).unwrap(),
            WireValue::Long(-16)
        );
        assert_eq!(
            parse_arg_value("b:-0x10", None).unwrap(),
            WireValue::Byte(-16)
        );
        assert_eq!(
            parse_arg_value("s:-0x10", None).unwrap(),
            WireValue::Short(-16)
        );
    }

    #[test]
    fn v1_sig_archive_entry_matches_meta_inf_case_insensitively_with_nonempty_stem() {
        assert!(is_v1_sig_archive_entry("META-INF/CERT.RSA"));
        assert!(is_v1_sig_archive_entry("meta-inf/cert.rsa"));
        assert!(is_v1_sig_archive_entry("Meta-Inf/ANDROID.DSA"));
        assert!(is_v1_sig_archive_entry("META-INF/SIGN.ec"));
        assert!(!is_v1_sig_archive_entry("META-INF/.RSA"));
        assert!(!is_v1_sig_archive_entry("meta-inf/.ec"));
        assert!(!is_v1_sig_archive_entry("META-INF/sub/CERT.RSA"));
        assert!(!is_v1_sig_archive_entry("META-INF/CERT.TXT"));
        assert!(!is_v1_sig_archive_entry("OTHER/CERT.RSA"));
    }

    #[cfg(feature = "vm")]
    #[test]
    fn merge_missing_env_preserves_and_deduplicates_entries() {
        let e1 = dexrs_vm::MissingEnv {
            kind: dexrs_vm::MissingEnvKind::NativeMethod,
            class: "runidbg:vfs".to_owned(),
            name: "/proc/self/maps".to_owned(),
            descriptor: "()V".to_owned(),
            reason: "missing guest file".to_owned(),
            caller: None,
            suggested_mock: "provide guest file".to_owned(),
        };
        let e2 = dexrs_vm::MissingEnv {
            kind: dexrs_vm::MissingEnvKind::Method,
            class: "Landroid/os/Debug;".to_owned(),
            name: "isDebuggerConnected".to_owned(),
            descriptor: "()Z".to_owned(),
            reason: "unmodelled".to_owned(),
            caller: None,
            suggested_mock: "--mock ...".to_owned(),
        };
        let mut acc = Vec::new();
        merge_missing_env(&mut acc, vec![e1.clone()]);
        merge_missing_env(&mut acc, vec![e1.clone(), e2.clone()]);
        assert_eq!(acc.len(), 2);
        assert_eq!(acc[0], e1);
        assert_eq!(acc[1], e2);
    }

    #[test]
    fn apk_entry_path_validation_enforces_bounds_and_rejects_traversal() {
        assert_eq!(
            validate_apk_entry_path("assets/stage2.dat"),
            Some("assets/stage2.dat")
        );
        assert_eq!(
            validate_apk_entry_path("/res/raw/payload.bin"),
            Some("res/raw/payload.bin")
        );
        assert_eq!(validate_apk_entry_path("classes.dex"), Some("classes.dex"));
        let max_ok = "a".repeat(MAX_APK_ENTRY_PATH_BYTES);
        assert_eq!(validate_apk_entry_path(&max_ok), Some(max_ok.as_str()));
        let too_long = "a".repeat(MAX_APK_ENTRY_PATH_BYTES + 1);
        assert_eq!(validate_apk_entry_path(&too_long), None);

        for bad in [
            "",
            "/",
            "//a",
            "a//b",
            ".",
            "..",
            "a/./b",
            "a/../b",
            "../etc/passwd",
            "a\\b",
            "a\0b",
            "a\nb",
            "a\x1fb",
            "C:secret",
            "C:/secret",
        ] {
            assert_eq!(validate_apk_entry_path(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn artifact_filename_sanitization_and_json_schema() {
        use dexrs_plugin::EvalArtifactKind;

        assert_eq!(
            sanitize_artifact_basename("/data/user/0/com.app/files/stage2.dex"),
            "stage2.dex"
        );
        assert_eq!(sanitize_artifact_basename("../../../etc/passwd"), "passwd");
        assert_eq!(
            sanitize_artifact_basename("..hidden..name with spaces!.dex"),
            "hidden_name_with_spaces_.dex"
        );
        assert_eq!(sanitize_artifact_basename("..."), "artifact.bin");
        assert_eq!(sanitize_artifact_basename(""), "artifact.bin");
        assert_eq!(sanitize_artifact_basename("foo.dex..."), "foo.dex");
        assert_eq!(sanitize_artifact_basename("...foo.dex..."), "foo.dex");
        assert_eq!(
            sanitize_artifact_basename(&format!(
                "{}.dex",
                "a".repeat(MAX_ARTIFACT_BASENAME_LEN - 1)
            )),
            "a".repeat(MAX_ARTIFACT_BASENAME_LEN - 1)
        );
        let long_name = format!("{}.dex", "x".repeat(120));
        assert_eq!(
            sanitize_artifact_basename(&long_name).len(),
            MAX_ARTIFACT_BASENAME_LEN
        );

        let art_small = EvalArtifact {
            kind: EvalArtifactKind::DynamicDex,
            path: "in-memory-dex-0.dex".into(),
            bytes: b"dex\n035\x000123456789abcdef".to_vec(),
        };
        let art_large = EvalArtifact {
            kind: EvalArtifactKind::VfsFile,
            path: "/data/user/0/pkg/files/big.bin".into(),
            bytes: vec![0xAB; MAX_INLINE_ARTIFACT_B64_BYTES + 1],
        };
        assert_eq!(
            artifact_dump_filename(0, &art_small).unwrap(),
            "00_dynamic_dex_in-memory-dex-0.dex"
        );
        assert_eq!(
            artifact_dump_filename(1, &art_large).unwrap(),
            "01_vfs_file_big.bin"
        );

        let resp = EvalResponse {
            status: EvalStatus::Void,
            value: None,
            threw_class: None,
            threw_message: None,
            stack_trace: Vec::new(),
            refusal: None,
            trace: Vec::new(),
            mutated_statics: Vec::new(),
            fuel_used: 1,
        };
        let empty_json = eval_report_to_json(&EvalReport {
            response: resp.clone(),
            missing_env: Vec::new(),
            artifacts: Vec::new(),
        });
        assert!(empty_json.get("captured_artifacts").is_none());

        let report = EvalReport {
            response: resp,
            missing_env: Vec::new(),
            artifacts: vec![art_small.clone(), art_large],
        };
        let dumps = vec![
            PathBuf::from("/tmp/out/00_dynamic_dex_in-memory-dex-0.dex"),
            PathBuf::from("/tmp/out/01_vfs_file_big.bin"),
        ];
        let json = eval_report_to_json_with_dumps(&report, &dumps);
        assert!(json.get("captured_artifacts_truncated").is_none());
        let items = json.get("captured_artifacts").unwrap().items();
        assert_eq!(items.len(), 2);
        assert_eq!(
            items[0]
                .get("kind")
                .and_then(JsonValue::as_string)
                .as_deref(),
            Some("dynamic_dex")
        );
        assert_eq!(
            items[0].get("size").and_then(JsonValue::as_u64),
            Some(art_small.bytes.len() as u64)
        );
        assert_eq!(
            items[0]
                .get("head_hex")
                .and_then(JsonValue::as_string)
                .as_deref(),
            Some("6465780a303335003031323334353637")
        );
        let decoded = decode_base64(
            &items[0]
                .get("base64")
                .and_then(JsonValue::as_string)
                .unwrap(),
            1024,
        )
        .unwrap();
        assert_eq!(decoded, art_small.bytes);
        assert!(items[0].get("base64_truncated").is_none());
        assert_eq!(
            items[0]
                .get("dumped_path")
                .and_then(JsonValue::as_string)
                .as_deref(),
            Some("/tmp/out/00_dynamic_dex_in-memory-dex-0.dex")
        );

        assert!(items[1].get("base64").is_none());
        assert_eq!(
            items[1]
                .get("base64_truncated")
                .and_then(JsonValue::as_bool),
            Some(true)
        );
    }

    #[cfg(unix)]
    #[test]
    fn dump_artifacts_to_dir_creates_0700_and_rejects_symlinks() {
        use dexrs_plugin::EvalArtifactKind;
        use std::os::unix::fs::{PermissionsExt as _, symlink};

        let base = std::env::temp_dir().join(format!(
            "dexrs-dump-art-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_nanos())
        ));
        let out_dir = base.join("nested").join("artifacts");
        let arts = vec![EvalArtifact {
            kind: EvalArtifactKind::DynamicDex,
            path: "/data/user/0/app/files/stage2.dex...".into(),
            bytes: b"dex\n035\0PAYLOAD".to_vec(),
        }];

        let dumped = dump_artifacts_to_dir(&out_dir, &arts).unwrap();
        assert_eq!(dumped.len(), 1);
        assert!(
            dumped[0]
                .file_name()
                .and_then(std::ffi::OsStr::to_str)
                .is_some_and(|n| n == "00_dynamic_dex_stage2.dex"),
            "trailing dots must be stripped: {}",
            dumped[0].display()
        );
        assert_eq!(
            std::fs::metadata(&out_dir).unwrap().permissions().mode() & 0o777,
            0o700
        );
        assert_eq!(
            std::fs::metadata(base.join("nested"))
                .unwrap()
                .permissions()
                .mode()
                & 0o777,
            0o700
        );
        assert_eq!(
            std::fs::metadata(&dumped[0]).unwrap().permissions().mode() & 0o777,
            0o600
        );
        assert_eq!(std::fs::read(&dumped[0]).unwrap(), b"dex\n035\0PAYLOAD");

        // Atomic overwrite of an existing regular file succeeds cleanly with zero leftover temps.
        let updated_arts = vec![EvalArtifact {
            kind: EvalArtifactKind::DynamicDex,
            path: "/data/user/0/app/files/stage2.dex...".into(),
            bytes: b"dex\n035\0UPDATED".to_vec(),
        }];
        let overwritten = dump_artifacts_to_dir(&out_dir, &updated_arts).unwrap();
        assert_eq!(overwritten, dumped);
        assert_eq!(std::fs::read(&dumped[0]).unwrap(), b"dex\n035\0UPDATED");
        assert!(
            std::fs::read_dir(&out_dir)
                .unwrap()
                .flatten()
                .all(|e| !e.file_name().to_string_lossy().starts_with(".dexrs-tmp-")),
            "no temp files may remain after atomic rename"
        );

        // Reject dumping into a symlink directory.
        let sym_dir = base.join("sym_dir");
        symlink(&out_dir, &sym_dir).unwrap();
        assert!(dump_artifacts_to_dir(&sym_dir, &arts).is_err());

        // Reject dumping into a nested path whose parent component is a symlink.
        let outside_dir = base.join("outside_target");
        std::fs::create_dir_all(&outside_dir).unwrap();
        let sym_parent = base.join("sym_parent");
        symlink(&outside_dir, &sym_parent).unwrap();
        let through_sym = sym_parent.join("child_should_not_exist");
        assert!(dump_artifacts_to_dir(&through_sym, &arts).is_err());
        assert!(
            !outside_dir.join("child_should_not_exist").exists(),
            "symlink parent component must be rejected before creating subdirectories"
        );

        // Reject overwriting a pre-existing symlink file inside the destination directory,
        // without following it and leaving zero temporary files behind.
        let target_file = base.join("victim.bin");
        std::fs::write(&target_file, b"original").unwrap();
        std::fs::remove_file(&dumped[0]).unwrap();
        symlink(&target_file, &dumped[0]).unwrap();
        assert!(dump_artifacts_to_dir(&out_dir, &arts).is_err());
        assert_eq!(std::fs::read(&target_file).unwrap(), b"original");
        assert!(
            std::fs::read_dir(&out_dir)
                .unwrap()
                .flatten()
                .all(|e| !e.file_name().to_string_lossy().starts_with(".dexrs-tmp-")),
            "failed dump must clean up temp file"
        );

        // Defense-in-depth caps: > MAX_DUMP_ARTIFACTS (128) and > MAX_DUMP_TOTAL_BYTES (32 MiB).
        let cap_dir = base.join("cap_check");
        let too_many: Vec<EvalArtifact> = (0..=MAX_DUMP_ARTIFACTS)
            .map(|i| EvalArtifact {
                kind: EvalArtifactKind::VfsFile,
                path: format!("/data/f{i}.bin").into(),
                bytes: vec![1u8],
            })
            .collect();
        assert!(dump_artifacts_to_dir(&cap_dir, &too_many).is_err());
        assert!(!cap_dir.exists());

        let too_big = vec![
            EvalArtifact {
                kind: EvalArtifactKind::VfsFile,
                path: "/data/big1.bin".into(),
                bytes: vec![0u8; 20 * 1024 * 1024],
            },
            EvalArtifact {
                kind: EvalArtifactKind::VfsFile,
                path: "/data/big2.bin".into(),
                bytes: vec![0u8; 13 * 1024 * 1024],
            },
        ];
        assert!(dump_artifacts_to_dir(&cap_dir, &too_big).is_err());
        assert!(!cap_dir.exists());

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn cli_captured_artifacts_enforces_cumulative_2mib_inline_base64_budget() {
        use dexrs_plugin::EvalArtifactKind;

        let chunk = vec![0x5Au8; 200 * 1024]; // 200 KiB each
        let artifacts: Vec<EvalArtifact> = (0..11)
            .map(|i| EvalArtifact {
                kind: EvalArtifactKind::VfsFile,
                path: format!("/data/part_{i:02}.bin").into(),
                bytes: chunk.clone(),
            })
            .collect();
        let report = EvalReport {
            response: EvalResponse {
                status: EvalStatus::Void,
                value: None,
                threw_class: None,
                threw_message: None,
                stack_trace: Vec::new(),
                refusal: None,
                trace: Vec::new(),
                mutated_statics: Vec::new(),
                fuel_used: 1,
            },
            missing_env: Vec::new(),
            artifacts,
        };
        let json = eval_report_to_json(&report);
        let items = json.get("captured_artifacts").unwrap().items();
        assert_eq!(items.len(), 11);
        for (idx, item) in items.iter().take(10).enumerate() {
            assert!(
                item.get("base64").is_some(),
                "artifact #{idx} (within 2 MiB cumulative budget) must inline base64"
            );
            assert!(
                item.get("base64_truncated").is_none(),
                "artifact #{idx} must not be truncated"
            );
        }
        assert!(
            items[10].get("base64").is_none(),
            "11th 200 KiB artifact exceeds 2 MiB cumulative budget and must omit base64"
        );
        assert_eq!(
            items[10]
                .get("base64_truncated")
                .and_then(JsonValue::as_bool),
            Some(true)
        );
    }

    #[cfg(feature = "vm")]
    #[test]
    fn merge_artifacts_deduplicates_with_latest_bytes_winning() {
        use dexrs_plugin::EvalArtifactKind;

        let mut acc = Vec::new();
        merge_artifacts(
            &mut acc,
            vec![
                EvalArtifact {
                    kind: EvalArtifactKind::VfsFile,
                    path: "/data/user/0/p/files/a.bin".into(),
                    bytes: b"v1".to_vec(),
                },
                EvalArtifact {
                    kind: EvalArtifactKind::DynamicDex,
                    path: "/data/user/0/p/files/a.bin".into(),
                    bytes: b"dex1".to_vec(),
                },
            ],
        );
        merge_artifacts(
            &mut acc,
            vec![EvalArtifact {
                kind: EvalArtifactKind::VfsFile,
                path: "/data/user/0/p/files/a.bin".into(),
                bytes: b"v2".to_vec(),
            }],
        );
        assert_eq!(acc.len(), 2);
        assert_eq!(acc[0].kind, EvalArtifactKind::VfsFile);
        assert_eq!(acc[0].bytes, b"v2");
        assert_eq!(acc[1].kind, EvalArtifactKind::DynamicDex);
        assert_eq!(acc[1].bytes, b"dex1");
    }
}
