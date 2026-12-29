//! `dexrs eval`: interactive fuel-bounded sandbox evaluation of a single DEX method
//! (`docs/VM.md` §2–§3).
//!
//! Opens the artifact's DEX files joined to the embedded Android framework class set, builds a
//! lightweight read-only [`dexrs_plugin::EvalApkContext`] (for `assets/`, plus `AndroidManifest.xml` and
//! `resources.arsc` when the `server` feature is enabled), lazily starts the Protocol v2 JVM
//! helper on first stateful JDK call unless `--no-jdk-helper` is set, and runs
//! `dexrs_vm::eval_sandbox`.

#[cfg(all(feature = "vm", feature = "server"))]
use dexrs_plugin::limits::limits;
use std::collections::HashMap;
#[cfg(feature = "vm")]
use std::collections::HashSet;
use std::fmt::Write as _;
use std::io::Write;
use std::path::{Path, PathBuf};
#[cfg(all(feature = "vm", feature = "server"))]
use std::sync::Arc;
#[cfg(any(feature = "vm", test))]
use std::sync::atomic::{AtomicU64, Ordering};

#[cfg(feature = "vm")]
use dexrs_plugin::EvalMissingEnv;
use dexrs_plugin::json::JsonValue;
use dexrs_plugin::{
    EvalArtifact, EvalCallerOverride, EvalCapturedEvent, EvalHttpMock, EvalMethodOverride,
    EvalMock, EvalOverlay, EvalReport, EvalResponse, EvalSetupCall, EvalStatus, EvalWire,
    MemberRef, WireArray, WireValue, is_reference_descriptor, is_type_descriptor,
};
#[cfg(feature = "vm")]
use dexrs_vm::JniBridgeHost as _;

#[cfg(feature = "vm")]
use crate::commands::native_log::{NativeLog, java_filters};
use crate::commands::render::Safe;
use crate::jdkhelper::JdkChoice;
use crate::{Error, Result};

/// Default fuel budget for `dexrs eval`.
pub const DEFAULT_FUEL: u64 = 500_000;

/// Maximum fuel budget allowed for `dexrs eval`.
pub const MAX_FUEL: u64 = 2_000_000_000;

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

/// Maximum byte length of a single `.java` overlay source (256 KiB).
pub const MAX_OVERLAY_JAVA_BYTES: usize = 256 * 1024;

/// Maximum number of `--capture-call` method descriptor/substring patterns accepted per run.
pub const MAX_CAPTURE_CALL_PATTERNS: usize = 32;

/// Maximum byte length of a single `--capture-call` pattern.
const MAX_CAPTURE_CALL_PATTERN_BYTES: usize = 512;

/// Maximum number of `--mock-http` canned responses accepted per run.
pub const MAX_HTTP_MOCKS: usize = 32;

/// Maximum byte length of a single `--mock-http` response body (256 KiB).
pub const MAX_HTTP_MOCK_BODY_BYTES: usize = 256 * 1024;

/// Maximum byte length of a single `--mock-http` URL prefix.
const MAX_HTTP_MOCK_URL_PREFIX_BYTES: usize = 4096;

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
    /// Fuel budget (default [`DEFAULT_FUEL`]; no upper limit).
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
    /// Method descriptor/substring patterns tapped into `captured_events` (`--capture-call`, repeatable).
    pub capture_calls: Vec<String>,
    /// Canned offline HTTP responses served by `HttpURLConnection` (`--mock-http`, repeatable).
    pub http_mocks: Vec<EvalHttpMock>,
    /// Optional directory where captured VFS files and dynamic DEX/JAR artifacts are dumped
    /// using flat sanitized filenames (`--dump-artifacts <dir>`).
    pub dump_artifacts: Option<PathBuf>,
    /// Accept a DEX file whose header checksum does not match its bytes (`--ignore-checksum`).
    pub ignore_checksum: bool,
    /// Re-run with captured stage-2 DEX payloads joined to the program when the run stops on a
    /// class only they define (default `true`; `--no-stage2` turns it off).
    pub load_stage2: bool,
    /// Wildcard class/package noop mocks (`--mock 'io.sentry.**=noop'`).
    pub wildcard_mocks: Vec<String>,
    /// Initial VFS seeds/deletions (`--vfs /path=@host|missing|text`).
    pub vfs_seeds: Vec<(String, Option<Vec<u8>>)>,
    /// Optional Android package name override (`--pkg <name>`).
    pub package_override: Option<String>,
    /// Optional unified JS session script controlling VFS, DEX, and native (`--script <file.js>`).
    pub script: Option<PathBuf>,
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
            capture_calls: Vec::new(),
            http_mocks: Vec::new(),
            dump_artifacts: None,
            ignore_checksum: false,
            load_stage2: true,
            wildcard_mocks: Vec::new(),
            vfs_seeds: Vec::new(),
            package_override: None,
            script: None,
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
    use dexrs_plugin::EvalApkContext;

    let set = cached_embedded_framework().map_err(|reason| Error::ClassSetInput {
        input: "the embedded framework class set".to_owned(),
        reason,
    })?;
    let (artifacts, dir_root): (Vec<Artifact>, Option<PathBuf>) = if args.path.is_dir() {
        let arts = open_dir_eval_artifacts(&args.path)?;
        (arts, Some(args.path.clone()))
    } else {
        (vec![Artifact::open(&args.path)?], None)
    };
    let mut entries = Vec::new();
    for art in &artifacts {
        entries.extend(art.dex_entries()?);
    }
    let apk_ctx = match (&dir_root, artifacts.first()) {
        (Some(dir), _) => CliApkContext::Dir(DirApkContext::new(dir, &artifacts)),
        (None, Some(art)) => CliApkContext::File(ArtifactApkContext::new(art)),
        (None, None) => {
            return Err(Error::ClassSetInput {
                input: args.path.display().to_string(),
                reason: "no DEX or APK inputs found".to_owned(),
            });
        }
    };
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

    // Stage-2 re-load loop: when a run stops on a class defined only by a captured dynamic
    // DEX payload, the payload joins the program (labelled `stage2:<path>`, visible only
    // through its dynamic ClassLoader) and the target re-runs from scratch.
    let mut stage2: Vec<(String, Vec<u8>)> = Vec::new();
    let mut round = 0usize;
    let (report, script_stdout) = loop {
        let (report, out_chunk) = eval_round(
            args,
            set,
            &entries,
            &overlay_dexes,
            &stage2,
            &apk_ctx,
            effective_min_sdk,
        )?;
        round += 1;
        if !args.load_stage2 || args.script.is_some() || round > limits().stage2_rounds {
            break (report, out_chunk);
        }
        let fresh = new_stage2_payloads(&report, &stage2);
        if fresh.is_empty() {
            break (report, out_chunk);
        }
        stage2.extend(fresh);
    };

    let dumped_paths = match (&args.dump_artifacts, report.artifacts.is_empty()) {
        (Some(dir), false) => dump_artifacts_to_dir(dir, &report.artifacts)?,
        _ => Vec::new(),
    };

    if args.json {
        let mut val = eval_report_to_json_with_dumps(&report, &dumped_paths);
        if !script_stdout.is_empty() {
            if let JsonValue::Object(ref mut fields) = val {
                fields.push(("script_stdout".to_owned(), JsonValue::str(&script_stdout)));
            }
        }
        writeln!(out, "{}", val.to_json())?;
    } else {
        if !script_stdout.is_empty() {
            write!(out, "{script_stdout}")?;
            if !script_stdout.ends_with('\n') {
                writeln!(out)?;
            }
        }
        write_human(&report, &dumped_paths, out)?;
    }
    Ok(report)
}

/// The captured dynamic DEX payloads of `report` that are not loaded yet and that a refusal
/// asked for (`stage-2 dynamic DEX class ...`), deduplicated by content.
#[cfg(feature = "vm")]
fn new_stage2_payloads(
    report: &EvalReport,
    loaded: &[(String, Vec<u8>)],
) -> Vec<(String, Vec<u8>)> {
    let wanted = report
        .missing_env
        .iter()
        .any(|m| m.reason.contains("stage-2 dynamic DEX class"));
    if !wanted {
        return Vec::new();
    }
    let mut out: Vec<(String, Vec<u8>)> = Vec::new();
    for art in &report.artifacts {
        if art.kind != dexrs_plugin::EvalArtifactKind::DynamicDex
            || dexrs_format::Dex::open(&art.bytes).is_err()
        {
            continue;
        }
        let dup = loaded
            .iter()
            .chain(out.iter())
            .any(|(_, b)| *b == art.bytes);
        if !dup {
            out.push((art.path.to_string(), art.bytes.clone()));
        }
    }
    out
}

/// Builds a finished [`dexrs_model::Program`] over `set`, target `entries`, user `overlay_dexes`,
/// and optional `stage2` DEX buffers.
///
/// When `stage2_first` is `true` (used by `dex.reloadStage2()`), stage-2 DEXes are added before
/// primary APK entries so unpacked real classes take precedence over stage-1 stubs.
#[cfg(feature = "vm")]
#[allow(clippy::too_many_arguments)]
pub(crate) fn build_sandbox_program<'a>(
    input_label: &str,
    set: &'a dexrs_model::classset::ClassSet,
    entries: &'a [dexrs_container::DexEntry<'a>],
    overlay_dexes: &'a [(String, Vec<u8>)],
    stage2_prefix: &str,
    stage2: &'a [(String, Vec<u8>)],
    stage2_first: bool,
    ignore_checksum: bool,
) -> Result<dexrs_model::Program<'a>> {
    use dexrs_model::{Program, Role};

    let mut program = Program::new();
    let model_error = |label: String, source: dexrs_model::Error| Error::ClassSet {
        path: label,
        source,
    };
    program
        .set_framework(set)
        .map_err(|e| model_error(input_label.to_owned(), e))?;

    let add_stage2 = |program: &mut Program<'a>| -> Result<()> {
        for (path, bytes) in stage2 {
            let label = format!("{stage2_prefix}{path}");
            let dex = dexrs_format::Dex::open(bytes).map_err(|e| Error::ClassSetInput {
                input: label.clone(),
                reason: format!("invalid stage-2 DEX: {e}"),
            })?;
            program
                .add_dex_with(&label, dex, Role::Primary, true)
                .map_err(|e| model_error(label, e))?;
        }
        Ok(())
    };

    if stage2_first {
        add_stage2(&mut program)?;
    }

    let check_overlays = (stage2.is_empty() || !stage2_first) && !overlay_dexes.is_empty();
    let mut target_classes = HashSet::new();
    for entry in entries {
        let label = entry.to_string();
        let dex = entry.open().map_err(Error::Open)?;
        if !ignore_checksum {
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
        if check_overlays {
            collect_dex_class_descriptors(&dex, &mut target_classes);
        }
        program
            .add_dex_with(&label, dex, Role::Primary, entry.is_art_loadable())
            .map_err(|e| model_error(label, e))?;
    }

    if !overlay_dexes.is_empty() {
        if check_overlays {
            check_overlay_collisions(&target_classes, overlay_dexes).map_err(|reason| {
                Error::ClassSetInput {
                    input: input_label.to_owned(),
                    reason,
                }
            })?;
        }
        for (label, bytes) in overlay_dexes {
            let dex = dexrs_format::Dex::open(bytes).map_err(|e| Error::ClassSetInput {
                input: label.clone(),
                reason: format!("invalid overlay DEX: {e}"),
            })?;
            program
                .add_dex_with(label, dex, Role::Primary, true)
                .map_err(|e| model_error(label.clone(), e))?;
        }
    }

    if !stage2_first {
        add_stage2(&mut program)?;
    }

    program
        .finish()
        .map_err(|e| model_error(input_label.to_owned(), e))?;
    Ok(program)
}

/// One `dexrs eval` run over the target entries, overlays, and the stage-2 payloads loaded so far.
#[cfg(feature = "vm")]
#[allow(clippy::too_many_arguments, reason = "one evaluation round")]
fn eval_round(
    args: &EvalArgs,
    set: &dexrs_model::classset::ClassSet,
    entries: &[dexrs_container::DexEntry<'_>],
    overlay_dexes: &[(String, Vec<u8>)],
    stage2: &[(String, Vec<u8>)],
    apk_ctx: &CliApkContext<'_>,
    effective_min_sdk: u32,
) -> Result<(EvalReport, String)> {
    use dexrs_plugin::{EvalOptions, EvalRequest, JdkSession};

    use crate::jdkhelper::{ApiRange, CLASS_SET_API};

    if let Some(script_path) = args.script.as_deref() {
        #[cfg(unix)]
        {
            let inputs = crate::commands::script_session::ProgramInputs {
                input_label: args.path.display().to_string(),
                set,
                entries,
                overlay_dexes,
                ignore_checksum: args.ignore_checksum,
            };
            return crate::commands::script_session::run_script_session(
                args,
                script_path,
                &inputs,
                apk_ctx,
                effective_min_sdk,
            );
        }
        #[cfg(not(unix))]
        {
            let _ = script_path;
            return Err(Error::Usage(
                "`--script` unified session requires a Unix platform".into(),
            ));
        }
    }

    let program = build_sandbox_program(
        &args.path.display().to_string(),
        set,
        entries,
        overlay_dexes,
        dexrs_vm::STAGE2_DEX_LABEL_PREFIX,
        stage2,
        false,
        args.ignore_checksum,
    )?;

    let method = resolve_target_method(&program, args)?;
    let param_types = expected_arg_types(&program, method);
    let mut parsed_args = Vec::with_capacity(args.args.len());
    let mut construct_args: Vec<(usize, String)> = Vec::new();
    for (idx, raw) in args.args.iter().enumerate() {
        if let Some(cls_desc) = parse_constructed_arg(raw)? {
            parsed_args.push(WireValue::Null(cls_desc.as_str().into()));
            construct_args.push((idx, cls_desc));
        } else {
            let expected = param_types.get(idx).map(String::as_str);
            parsed_args.push(parse_arg_value(raw, expected)?);
        }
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
        max_fuel: args.fuel,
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
        native_log: dexrs_plugin::NativeCallLog {
            live: args.trace,
            file: None,
        },
        capture_calls: args.capture_calls.clone(),
        http_mocks: args.http_mocks.clone(),
        wildcard_mocks: args.wildcard_mocks.clone(),
        vfs_seeds: args.vfs_seeds.clone(),
        package_override: args.package_override.clone(),
        session_mocks: Vec::new(),
    };

    let lift = |m: dexrs_model::MethodId, fuel: &mut dexrs_ir::Fuel| {
        dexrs_lift::lift_method(&program, m, fuel).ok()
    };
    let report = run_sandbox_with_options_and_constructed(
        &program,
        &lift,
        session,
        Some(apk_ctx),
        &req,
        &opts,
        &args.jdk,
        &construct_args,
    )
    .map_err(Error::Usage)?;

    Ok((report, String::new()))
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
        let initialized = self.helper.try_lock().is_ok_and(|guard| guard.is_some());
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

/// Maximum byte length of a validated relative APK ZIP entry path.
#[cfg(any(feature = "vm", test))]
const MAX_APK_ENTRY_PATH_BYTES: usize = 1024;

/// Maximum number of relative regular-file paths returned by `list_apk_entries`.
#[cfg(feature = "vm")]
const MAX_APK_ENTRIES_LIST: usize = 4_096;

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

/// Opens all DEX files (or fallback `base.apk`) inside an unpacked APK directory for `dexrs eval`.
#[cfg(feature = "vm")]
fn open_dir_eval_artifacts(dir: &Path) -> Result<Vec<dexrs_container::Artifact>> {
    use dexrs_container::Artifact;

    let read_dir = std::fs::read_dir(dir).map_err(|e| Error::ClassSetInput {
        input: dir.display().to_string(),
        reason: format!("cannot read unpacked APK directory: {e}"),
    })?;
    let mut dex_paths: Vec<PathBuf> = Vec::new();
    let mut base_apk: Option<PathBuf> = None;
    for entry in read_dir.flatten() {
        let p = entry.path();
        if !std::fs::symlink_metadata(&p).is_ok_and(|m| m.file_type().is_file()) {
            continue;
        }
        let Some(name) = p.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if name.eq_ignore_ascii_case("base.apk") {
            base_apk = Some(p);
        } else if Path::new(name)
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("dex"))
        {
            dex_paths.push(p);
        }
    }
    if dex_paths.is_empty() {
        if let Some(apk) = base_apk {
            return Ok(vec![Artifact::open(&apk)?]);
        }
        return Err(Error::ClassSetInput {
            input: dir.display().to_string(),
            reason: "directory contains no *.dex files or base.apk".to_owned(),
        });
    }
    // Sort `classes.dex`, `classes2.dex`, ..., `classes10.dex` numerically first, then others.
    dex_paths.sort_by(|a, b| {
        let key = |p: &Path| -> (u8, u32, String) {
            let name = p
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("")
                .to_owned();
            if name == "classes.dex" {
                return (0, 1, name);
            }
            if let Some(rest) = name
                .strip_prefix("classes")
                .and_then(|s| s.strip_suffix(".dex"))
            {
                if let Ok(n) = rest.parse::<u32>() {
                    return (0, n, name);
                }
            }
            (1, 0, name)
        };
        key(a).cmp(&key(b))
    });
    let mut out = Vec::with_capacity(dex_paths.len());
    for p in dex_paths {
        out.push(Artifact::open(&p)?);
    }
    Ok(out)
}

/// Read-only [`dexrs_plugin::EvalApkContext`] backed by an unpacked APK directory on disk.
#[cfg(feature = "vm")]
struct DirApkContext<'a> {
    dir: PathBuf,
    artifacts: &'a [dexrs_container::Artifact],
    package_name: Option<String>,
    version_code: Option<i64>,
    version_name: Option<String>,
    min_sdk: Option<u32>,
    icon: Option<u32>,
    extract_native_libs: Option<bool>,
    permissions: Option<Vec<String>>,
    components: Vec<dexrs_plugin::EvalManifestComponent>,
    meta_data: Vec<(String, dexrs_plugin::EvalMetaValue)>,
    #[cfg(feature = "server")]
    resources: Option<dexrs_server::ResourceTable>,
}

#[cfg(feature = "vm")]
impl<'a> DirApkContext<'a> {
    fn new(dir: &Path, artifacts: &'a [dexrs_container::Artifact]) -> Self {
        #[cfg(feature = "server")]
        {
            let limit = dexrs_server::axml::MAX_INPUT_BYTES as u64;
            let manifest = read_dir_bounded_file(dir, "AndroidManifest.xml", limit)
                .and_then(|b| dexrs_server::parse_axml(&b).ok())
                .or_else(|| {
                    artifacts
                        .iter()
                        .find_map(|a| dexrs_server::parse_manifest_from_artifact(a)?.ok())
                });
            let package_name = manifest
                .as_ref()
                .and_then(|m| (!m.package.is_empty()).then(|| m.package.to_string()));
            let version_code = manifest.as_ref().and_then(|m| m.version_code);
            let version_name = manifest
                .as_ref()
                .and_then(|m| m.version_name.as_deref())
                .map(str::to_owned);
            let min_sdk = manifest.as_ref().and_then(|m| m.min_sdk);
            let icon = manifest.as_ref().and_then(|m| m.icon);
            let extract_native_libs = manifest.as_ref().and_then(|m| m.extract_native_libs);
            let resources =
                read_dir_bounded_file(dir, "resources.arsc", dexrs_server::MAX_ARSC_BYTES as u64)
                    .and_then(|b| dexrs_server::parse_arsc(&b).ok())
                    .or_else(|| {
                        artifacts
                            .iter()
                            .find_map(|a| dexrs_server::parse_resources_from_artifact(a)?.ok())
                    });
            Self {
                dir: dir.to_path_buf(),
                artifacts,
                package_name,
                version_code,
                version_name,
                min_sdk,
                icon,
                extract_native_libs,
                permissions: manifest
                    .as_ref()
                    .map(dexrs_server::AndroidManifest::eval_permissions),
                components: manifest
                    .as_ref()
                    .map_or_else(Vec::new, dexrs_server::AndroidManifest::eval_components),
                meta_data: manifest.map_or_else(Vec::new, |m| m.meta_data),
                resources,
            }
        }
        #[cfg(not(feature = "server"))]
        {
            Self {
                dir: dir.to_path_buf(),
                artifacts,
                package_name: None,
                version_code: None,
                version_name: None,
                min_sdk: None,
                icon: None,
                extract_native_libs: None,
                permissions: None,
                components: Vec::new(),
                meta_data: Vec::new(),
            }
        }
    }
}

/// Resolves `rel` under `dir`, rejecting any intermediate or leaf symlink, and returns the
/// final regular file's path + metadata when safe.
#[cfg(feature = "vm")]
fn resolve_dir_regular_file(dir: &Path, rel: &str) -> Option<(PathBuf, std::fs::Metadata)> {
    let normalized = validate_apk_entry_path(rel)?;
    let mut cur = dir.to_path_buf();
    let parts: Vec<&str> = normalized.split('/').collect();
    for (idx, part) in parts.iter().enumerate() {
        if part.is_empty() || *part == "." || *part == ".." {
            return None;
        }
        cur.push(part);
        let meta = std::fs::symlink_metadata(&cur).ok()?;
        let ft = meta.file_type();
        if ft.is_symlink() {
            return None;
        }
        let is_last = idx + 1 == parts.len();
        if is_last {
            if !ft.is_file() {
                return None;
            }
            return Some((cur, meta));
        } else if !ft.is_dir() {
            return None;
        }
    }
    None
}

/// Safely reads a validated relative regular file inside `dir` (no intermediate or leaf symlinks,
/// bounded size).
#[cfg(feature = "vm")]
fn read_dir_bounded_file(dir: &Path, rel: &str, max_bytes: u64) -> Option<Vec<u8>> {
    let (full, meta) = resolve_dir_regular_file(dir, rel)?;
    if meta.len() > max_bytes {
        return None;
    }
    let bytes = std::fs::read(&full).ok()?;
    if bytes.len() as u64 > max_bytes {
        return None;
    }
    Some(bytes)
}

#[cfg(feature = "vm")]
impl dexrs_plugin::EvalApkContext for DirApkContext<'_> {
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

    fn requested_permissions(&self) -> Option<Vec<String>> {
        self.permissions.clone()
    }

    fn manifest_components(&self) -> Vec<dexrs_plugin::EvalManifestComponent> {
        self.components.clone()
    }

    fn application_meta_data(&self) -> Vec<(String, dexrs_plugin::EvalMetaValue)> {
        self.meta_data.clone()
    }

    fn application_icon(&self) -> Option<u32> {
        self.icon
    }

    fn extract_native_libs(&self) -> Option<bool> {
        self.extract_native_libs
    }

    fn native_lib(&self, filename: &str) -> Option<Vec<u8>> {
        if !crate::commands::runidbg::is_valid_native_lib_filename(filename) {
            return None;
        }
        let rel = format!("lib/arm64-v8a/{filename}");
        read_dir_bounded_file(&self.dir, &rel, limits().native_lib_bytes as u64).or_else(|| {
            self.artifacts.iter().find_map(|a| {
                let zip = a.zip()?;
                let entry = zip.find(rel.as_bytes()).ok()??;
                if entry.is_dir() || entry.uncompressed_size() > (limits().native_lib_bytes as u64)
                {
                    return None;
                }
                let mut budget = limits().native_lib_bytes as u64;
                entry
                    .read_within(&mut budget)
                    .ok()
                    .map(std::borrow::Cow::into_owned)
            })
        })
    }

    fn list_native_libs(&self) -> Vec<String> {
        let mut libs = std::collections::BTreeSet::new();
        let lib_dir = self.dir.join("lib").join("arm64-v8a");
        if let Ok(rd) = std::fs::read_dir(&lib_dir) {
            for entry in rd.flatten() {
                if !entry.file_type().is_ok_and(|t| t.is_file()) {
                    continue;
                }
                if let Some(name) = entry.file_name().to_str() {
                    if crate::commands::runidbg::is_valid_native_lib_filename(name) {
                        libs.insert(name.to_owned());
                        if libs.len() >= MAX_NATIVE_LIBS_LIST {
                            break;
                        }
                    }
                }
            }
        }
        libs.into_iter().collect()
    }

    fn dex_sources(&self) -> Option<Vec<dexrs_plugin::EvalDexSource>> {
        let mut out = Vec::new();
        for art in self.artifacts {
            let Ok(entries) = art.dex_entries() else {
                continue;
            };
            for entry in entries {
                out.push(dexrs_plugin::EvalDexSource {
                    label: entry.to_string(),
                    bytes: entry.bytes().to_vec(),
                    header_offset: entry.header_offset(),
                    art_loadable: entry.is_art_loadable(),
                });
            }
        }
        (!out.is_empty()).then_some(out)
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

    fn resource_entry(&self, res_id: u32) -> Option<dexrs_plugin::EvalResourceEntry> {
        #[cfg(feature = "server")]
        {
            self.resources
                .as_ref()?
                .get(res_id)
                .map(dexrs_server::ResourceEntry::to_eval)
        }
        #[cfg(not(feature = "server"))]
        {
            let _ = res_id;
            None
        }
    }

    fn resource_id(&self, name: &str, def_type: &str, def_pkg: &str) -> Option<u32> {
        #[cfg(feature = "server")]
        {
            self.resources
                .as_ref()?
                .lookup_identifier(name, def_type, def_pkg)
        }
        #[cfg(not(feature = "server"))]
        {
            let _ = (name, def_type, def_pkg);
            None
        }
    }

    fn read_asset(&self, path: &str) -> Option<Vec<u8>> {
        let rel = sanitize_asset_rel_path(path)?;
        read_dir_bounded_file(
            &self.dir,
            &format!("assets/{rel}"),
            limits().zip_entry_bytes as u64,
        )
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
        read_dir_bounded_file(&self.dir, entry_path, limits().zip_entry_bytes as u64)
    }

    fn apk_entry_size(&self, entry_path: &str) -> Option<u64> {
        let (_, meta) = resolve_dir_regular_file(&self.dir, entry_path)?;
        Some(meta.len())
    }

    fn list_apk_entries(&self) -> Vec<String> {
        let mut entries = std::collections::BTreeSet::new();
        let mut stack: Vec<(PathBuf, String)> = vec![(self.dir.clone(), String::new())];
        while let Some((cur, prefix)) = stack.pop() {
            let Ok(rd) = std::fs::read_dir(&cur) else {
                continue;
            };
            for entry in rd.flatten() {
                let Ok(ft) = entry.file_type() else {
                    continue;
                };
                if ft.is_symlink() {
                    continue;
                }
                let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
                    continue;
                };
                let rel = if prefix.is_empty() {
                    name
                } else {
                    format!("{prefix}/{name}")
                };
                if ft.is_dir() {
                    if entries.len() < MAX_APK_ENTRIES_LIST {
                        stack.push((entry.path(), rel));
                    }
                } else if ft.is_file() {
                    let Some(normalized) = validate_apk_entry_path(&rel) else {
                        continue;
                    };
                    if entries.len() < MAX_APK_ENTRIES_LIST {
                        entries.insert(normalized.to_owned());
                    }
                }
            }
        }
        entries.into_iter().collect()
    }

    fn apk_bytes(&self) -> Option<&[u8]> {
        self.artifacts.iter().find_map(|a| {
            (a.zip().is_some() && a.bytes().len() <= limits().native_apk_bytes).then_some(a.bytes())
        })
    }
}

/// Dispatch wrapper over single-file [`ArtifactApkContext`] and unpacked-directory [`DirApkContext`].
#[cfg(feature = "vm")]
enum CliApkContext<'a> {
    File(ArtifactApkContext<'a>),
    Dir(DirApkContext<'a>),
}

#[cfg(feature = "vm")]
impl dexrs_plugin::EvalApkContext for CliApkContext<'_> {
    fn package_name(&self) -> Option<&str> {
        match self {
            Self::File(c) => c.package_name(),
            Self::Dir(c) => c.package_name(),
        }
    }
    fn version_code(&self) -> Option<i64> {
        match self {
            Self::File(c) => c.version_code(),
            Self::Dir(c) => c.version_code(),
        }
    }
    fn version_name(&self) -> Option<&str> {
        match self {
            Self::File(c) => c.version_name(),
            Self::Dir(c) => c.version_name(),
        }
    }
    fn min_sdk(&self) -> Option<u32> {
        match self {
            Self::File(c) => c.min_sdk(),
            Self::Dir(c) => c.min_sdk(),
        }
    }
    fn requested_permissions(&self) -> Option<Vec<String>> {
        match self {
            Self::File(c) => c.requested_permissions(),
            Self::Dir(c) => c.requested_permissions(),
        }
    }
    fn manifest_components(&self) -> Vec<dexrs_plugin::EvalManifestComponent> {
        match self {
            Self::File(c) => c.manifest_components(),
            Self::Dir(c) => c.manifest_components(),
        }
    }

    fn application_meta_data(&self) -> Vec<(String, dexrs_plugin::EvalMetaValue)> {
        match self {
            Self::File(c) => c.application_meta_data(),
            Self::Dir(c) => c.application_meta_data(),
        }
    }

    fn application_icon(&self) -> Option<u32> {
        match self {
            Self::File(c) => c.application_icon(),
            Self::Dir(c) => c.application_icon(),
        }
    }

    fn extract_native_libs(&self) -> Option<bool> {
        match self {
            Self::File(c) => c.extract_native_libs(),
            Self::Dir(c) => c.extract_native_libs(),
        }
    }
    fn signing_certs(&self) -> Vec<Vec<u8>> {
        match self {
            Self::File(c) => c.signing_certs(),
            Self::Dir(c) => c.signing_certs(),
        }
    }
    fn native_lib(&self, filename: &str) -> Option<Vec<u8>> {
        match self {
            Self::File(c) => c.native_lib(filename),
            Self::Dir(c) => c.native_lib(filename),
        }
    }
    fn list_native_libs(&self) -> Vec<String> {
        match self {
            Self::File(c) => c.list_native_libs(),
            Self::Dir(c) => c.list_native_libs(),
        }
    }
    fn dex_sources(&self) -> Option<Vec<dexrs_plugin::EvalDexSource>> {
        match self {
            Self::File(c) => c.dex_sources(),
            Self::Dir(c) => c.dex_sources(),
        }
    }
    fn string_resource(&self, res_id: u32) -> Option<String> {
        match self {
            Self::File(c) => c.string_resource(res_id),
            Self::Dir(c) => c.string_resource(res_id),
        }
    }
    fn resource_entry(&self, res_id: u32) -> Option<dexrs_plugin::EvalResourceEntry> {
        match self {
            Self::File(c) => c.resource_entry(res_id),
            Self::Dir(c) => c.resource_entry(res_id),
        }
    }
    fn resource_id(&self, name: &str, def_type: &str, def_pkg: &str) -> Option<u32> {
        match self {
            Self::File(c) => c.resource_id(name, def_type, def_pkg),
            Self::Dir(c) => c.resource_id(name, def_type, def_pkg),
        }
    }
    fn read_asset(&self, path: &str) -> Option<Vec<u8>> {
        match self {
            Self::File(c) => c.read_asset(path),
            Self::Dir(c) => c.read_asset(path),
        }
    }
    fn raw_resource(&self, res_id: u32) -> Option<Vec<u8>> {
        match self {
            Self::File(c) => c.raw_resource(res_id),
            Self::Dir(c) => c.raw_resource(res_id),
        }
    }
    fn read_apk_entry(&self, entry_path: &str) -> Option<Vec<u8>> {
        match self {
            Self::File(c) => c.read_apk_entry(entry_path),
            Self::Dir(c) => c.read_apk_entry(entry_path),
        }
    }
    fn apk_entry_size(&self, entry_path: &str) -> Option<u64> {
        match self {
            Self::File(c) => c.apk_entry_size(entry_path),
            Self::Dir(c) => c.apk_entry_size(entry_path),
        }
    }
    fn list_apk_entries(&self) -> Vec<String> {
        match self {
            Self::File(c) => c.list_apk_entries(),
            Self::Dir(c) => c.list_apk_entries(),
        }
    }
    fn apk_bytes(&self) -> Option<&[u8]> {
        match self {
            Self::File(c) => c.apk_bytes(),
            Self::Dir(c) => c.apk_bytes(),
        }
    }
}

/// Lightweight read-only [`dexrs_plugin::EvalApkContext`] backed directly by a
/// [`dexrs_container::Artifact`].
#[cfg(feature = "vm")]
pub struct ArtifactApkContext<'a> {
    artifact: &'a dexrs_container::Artifact,
    package_name: Option<String>,
    version_code: Option<i64>,
    version_name: Option<String>,
    min_sdk: Option<u32>,
    icon: Option<u32>,
    extract_native_libs: Option<bool>,
    permissions: Option<Vec<String>>,
    components: Vec<dexrs_plugin::EvalManifestComponent>,
    meta_data: Vec<(String, dexrs_plugin::EvalMetaValue)>,
    signing_certs: std::sync::OnceLock<Vec<Vec<u8>>>,
    #[cfg(feature = "server")]
    resources: Option<dexrs_server::ResourceTable>,
}

#[cfg(feature = "vm")]
impl<'a> ArtifactApkContext<'a> {
    /// Builds an [`ArtifactApkContext`] from an opened APK or DEX artifact, parsing
    /// `AndroidManifest.xml` and `resources.arsc` when the `server` feature is enabled.
    pub fn new(artifact: &'a dexrs_container::Artifact) -> Self {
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
            let icon = manifest.as_ref().and_then(|m| m.icon);
            let extract_native_libs = manifest.as_ref().and_then(|m| m.extract_native_libs);
            let resources = dexrs_server::parse_resources_from_artifact(artifact)
                .and_then(std::result::Result::ok);
            Self {
                artifact,
                package_name,
                version_code,
                version_name,
                min_sdk,
                icon,
                extract_native_libs,
                permissions: manifest
                    .as_ref()
                    .map(dexrs_server::AndroidManifest::eval_permissions),
                components: manifest
                    .as_ref()
                    .map_or_else(Vec::new, dexrs_server::AndroidManifest::eval_components),
                meta_data: manifest.map_or_else(Vec::new, |m| m.meta_data),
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
                icon: None,
                extract_native_libs: None,
                permissions: None,
                components: Vec::new(),
                meta_data: Vec::new(),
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

    fn requested_permissions(&self) -> Option<Vec<String>> {
        self.permissions.clone()
    }

    fn manifest_components(&self) -> Vec<dexrs_plugin::EvalManifestComponent> {
        self.components.clone()
    }

    fn application_meta_data(&self) -> Vec<(String, dexrs_plugin::EvalMetaValue)> {
        self.meta_data.clone()
    }

    fn application_icon(&self) -> Option<u32> {
        self.icon
    }

    fn extract_native_libs(&self) -> Option<bool> {
        self.extract_native_libs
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
        if entry.is_dir() || entry.uncompressed_size() > (limits().native_lib_bytes as u64) {
            return None;
        }
        let mut budget = limits().native_lib_bytes as u64;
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

    fn resource_entry(&self, res_id: u32) -> Option<dexrs_plugin::EvalResourceEntry> {
        #[cfg(feature = "server")]
        {
            self.resources
                .as_ref()?
                .get(res_id)
                .map(dexrs_server::ResourceEntry::to_eval)
        }
        #[cfg(not(feature = "server"))]
        {
            let _ = res_id;
            None
        }
    }

    fn resource_id(&self, name: &str, def_type: &str, def_pkg: &str) -> Option<u32> {
        #[cfg(feature = "server")]
        {
            self.resources
                .as_ref()?
                .lookup_identifier(name, def_type, def_pkg)
        }
        #[cfg(not(feature = "server"))]
        {
            let _ = (name, def_type, def_pkg);
            None
        }
    }

    fn read_asset(&self, path: &str) -> Option<Vec<u8>> {
        let rel = sanitize_asset_rel_path(path)?;
        let full = format!("assets/{rel}");
        let zip = self.artifact.zip()?;
        let entry = zip.find(full.as_bytes()).ok()??;
        if entry.is_dir() || entry.uncompressed_size() > (limits().zip_entry_bytes as u64) {
            return None;
        }
        let mut budget = limits().zip_entry_bytes as u64;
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
        if entry.is_dir() || entry.uncompressed_size() > (limits().zip_entry_bytes as u64) {
            return None;
        }
        let mut budget = limits().zip_entry_bytes as u64;
        let data = entry.read_within(&mut budget).ok()?;
        if data.len() as u64 > (limits().zip_entry_bytes as u64) {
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
        if self.artifact.zip().is_some() && self.artifact.bytes().len() <= limits().native_apk_bytes
        {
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

pub use dexrs_plugin::{confusable_skeleton, escape_non_ascii_unicode, unescape_java_unicode};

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

/// Normalizes a class descriptor (`Lpkg/Cls;`) or dotted class name (`pkg.Cls`) into a validated
/// DEX object descriptor `Lpkg/Cls;` (decoding Java `\uXXXX` Unicode escapes).
///
/// # Errors
///
/// Returns [`Error::Usage`] when `raw` is empty, malformed, an array/primitive descriptor, or
/// contains invalid Unicode escapes or whitespace/NUL bytes.
pub fn normalize_class_descriptor(raw: &str, flag_context: &str) -> Result<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(Error::Usage(format!(
            "invalid {flag_context}: expected a class descriptor (`Lpkg/Cls;`) or dotted class name (`pkg.Cls`)"
        )));
    }
    let decoded = unescape_java_unicode(trimmed)
        .map_err(|e| Error::Usage(format!("invalid {flag_context}: {e}")))?;
    if decoded.contains('\0') || decoded.chars().any(char::is_whitespace) {
        return Err(Error::Usage(format!(
            "invalid {flag_context} `{raw}`: class name must not contain whitespace or NUL"
        )));
    }
    let desc = if decoded.starts_with('L') && decoded.ends_with(';') {
        decoded
    } else if decoded.starts_with('[') || decoded.starts_with('L') && decoded.contains('/') {
        return Err(Error::Usage(format!(
            "invalid {flag_context} `{raw}`: expected a class descriptor (`Lpkg/Cls;`) or dotted class name (`pkg.Cls`)"
        )));
    } else {
        format!("L{};", decoded.replace('.', "/"))
    };
    if !desc.starts_with('L')
        || !desc.ends_with(';')
        || !is_reference_descriptor(&desc)
        || desc.len() <= 2
        || desc.contains("//")
        || desc.starts_with("L/")
        || desc.ends_with("/;")
    {
        return Err(Error::Usage(format!(
            "invalid {flag_context} `{raw}`: expected a class descriptor (`Lpkg/Cls;`) or dotted class name (`pkg.Cls`)"
        )));
    }
    Ok(desc)
}

/// Parses a live-constructed CLI `--arg` specification (`context:`, `ctx:`, or
/// `new:<Lpkg/Cls;>` / `new:<pkg.Cls>`), returning `Ok(Some(class_desc))` when `raw` requests
/// in-sandbox construction or `Ok(None)` for ordinary literal arguments.
///
/// # Errors
///
/// Returns [`Error::Usage`] when `raw` starts with `context:`, `ctx:`, or `new:` with an invalid
/// suffix or malformed class descriptor.
pub fn parse_constructed_arg(raw: &str) -> Result<Option<String>> {
    if raw == "context:" || raw == "ctx:" {
        return Ok(Some("Landroid/content/Context;".to_owned()));
    }
    if raw.starts_with("context:") || raw.starts_with("ctx:") {
        return Err(Error::Usage(format!(
            "invalid context argument `{raw}`: expected `context:` or `ctx:` with no suffix"
        )));
    }
    if let Some(rest) = raw.strip_prefix("new:") {
        let desc = normalize_class_descriptor(rest, "--arg new:")?;
        return Ok(Some(desc));
    }
    Ok(None)
}

/// Parses `--capture-call <pattern>` into a validated, `\uXXXX`-unescaped method capture pattern.
///
/// # Errors
///
/// Returns [`Error::Usage`] when `raw` is empty, exceeds 512 bytes, or has malformed `\uXXXX`
/// escapes.
pub fn parse_capture_call_spec(raw: &str) -> Result<String> {
    if raw.len() > MAX_CAPTURE_CALL_PATTERN_BYTES {
        return Err(Error::Usage(format!(
            "--capture-call pattern length {} exceeds limit of {MAX_CAPTURE_CALL_PATTERN_BYTES} bytes",
            raw.len()
        )));
    }
    let decoded = unescape_java_unicode(raw)
        .map_err(|e| Error::Usage(format!("invalid --capture-call `{raw}`: {e}")))?;
    if decoded.trim().is_empty() {
        return Err(Error::Usage(
            "--capture-call needs a non-empty method descriptor or substring pattern".to_owned(),
        ));
    }
    Ok(decoded)
}

fn has_http_status_prefix(s: &str) -> bool {
    let bytes = s.as_bytes();
    bytes.len() >= 4
        && bytes
            .get(..3)
            .is_some_and(|d| d.iter().all(u8::is_ascii_digit))
        && bytes.get(3) == Some(&b':')
}

/// Parses `--mock-http <[url_prefix=]body | [url_prefix=]b64:... | [url_prefix=]status:body>`
/// into an offline [`EvalHttpMock`].
///
/// # Errors
///
/// Returns [`Error::Usage`] when the URL prefix contains NUL / exceeds 4 KiB, status is outside
/// `100..=599`, Base64 is malformed, or the body exceeds 256 KiB.
pub fn parse_http_mock_spec(raw: &str) -> Result<EvalHttpMock> {
    let (url_prefix, rhs) = if raw.starts_with("b64:") || has_http_status_prefix(raw) {
        ("", raw)
    } else if let Some((prefix, rest)) = raw.split_once('=') {
        (prefix, rest)
    } else {
        ("", raw)
    };
    if url_prefix.len() > MAX_HTTP_MOCK_URL_PREFIX_BYTES {
        return Err(Error::Usage(format!(
            "--mock-http URL prefix length {} exceeds limit of {MAX_HTTP_MOCK_URL_PREFIX_BYTES} bytes",
            url_prefix.len()
        )));
    }
    if url_prefix.contains('\0') {
        return Err(Error::Usage(
            "--mock-http URL prefix must not contain NUL bytes".to_owned(),
        ));
    }

    let (status, body_spec) = if has_http_status_prefix(rhs) {
        let code_str = rhs.get(..3).unwrap_or("");
        let rest = rhs.get(4..).unwrap_or("");
        let code: u16 = code_str.parse().map_err(|_| {
            Error::Usage(format!(
                "invalid --mock-http status `{code_str}`: expected 100..=599"
            ))
        })?;
        if !(100..=599).contains(&code) {
            return Err(Error::Usage(format!(
                "invalid --mock-http status `{code}`: expected 100..=599"
            )));
        }
        (code, rest)
    } else {
        (200u16, rhs)
    };

    let body = if let Some(b64) = body_spec.strip_prefix("b64:") {
        decode_base64(b64, MAX_HTTP_MOCK_BODY_BYTES)
            .map_err(|reason| Error::Usage(format!("invalid --mock-http base64 body: {reason}")))?
    } else {
        if body_spec.len() > MAX_HTTP_MOCK_BODY_BYTES {
            return Err(Error::Usage(format!(
                "--mock-http body length {} exceeds limit of {MAX_HTTP_MOCK_BODY_BYTES} bytes",
                body_spec.len()
            )));
        }
        body_spec.as_bytes().to_vec()
    };

    Ok(EvalHttpMock {
        url_prefix: url_prefix.into(),
        status,
        body,
    })
}

/// Pre-validates a CLI `--arg` literal before the target method's parameter descriptors are
/// resolved.
///
/// Explicit typed prefixes (`z:`, `b:`, `s:`, `c:`, `i:`, `j:`, `f:`, `d:`, `str:`, `bytes:hex:`,
/// `bytes:b64:`, `ints:`, `null:`, `unknown:`, `context:`, `ctx:`, `new:`) and quoted strings are
/// validated strictly right away; bare literals that depend on the resolved parameter type (such as
/// bare floats `1.5`, bare longs `3000000000`, or bare/single-quoted chars `'A'`) are accepted here
/// if they are valid for at least one primitive type and then strictly checked against
/// `expected_ty` in [`eval`].
///
/// # Errors
///
/// Returns [`Error::Usage`] when `raw` has an invalid explicit prefix or cannot be parsed under
/// any supported bare literal type.
pub fn validate_cli_arg(raw: &str) -> Result<()> {
    if parse_constructed_arg(raw)?.is_some() {
        return Ok(());
    }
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
        "file:",
        "text:",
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
    if let Some(path_str) = raw.strip_prefix("file:") {
        let p = PathBuf::from(path_str);
        let bytes = std::fs::read(&p).map_err(Error::Io)?;
        if bytes.len() > MAX_CLI_BYTES {
            return Err(Error::Usage(format!(
                "file argument `{}` is {} bytes (max {MAX_CLI_BYTES})",
                p.display(),
                bytes.len()
            )));
        }
        return Ok(WireValue::Array(WireArray::Byte(
            bytes.into_iter().map(|b| b as i8).collect(),
        )));
    }
    if let Some(path_str) = raw.strip_prefix("text:") {
        let p = PathBuf::from(path_str);
        let text = std::fs::read_to_string(&p).map_err(Error::Io)?;
        if text.len() > MAX_CLI_BYTES {
            return Err(Error::Usage(format!(
                "text argument `{}` is {} bytes (max {MAX_CLI_BYTES})",
                p.display(),
                text.len()
            )));
        }
        return Ok(WireValue::String(text.encode_utf16().collect()));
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
        "default" | "pixel8pro" | "husky" => "pixel8pro",
        "pixel5" | "redfin" => "pixel5",
        "s24ultra" | "galaxys24ultra" | "samsungs24ultra" | "samsunggalaxys24ultra" | "e3q" => {
            "s24ultra"
        }
        "xiaomi14" | "houji" => "xiaomi14",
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
pub(crate) fn cached_embedded_framework()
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
pub(crate) fn merge_missing_env(
    acc: &mut Vec<dexrs_vm::MissingEnv>,
    incoming: Vec<dexrs_vm::MissingEnv>,
) {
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
pub(crate) fn merge_artifacts(acc: &mut Vec<EvalArtifact>, incoming: Vec<EvalArtifact>) {
    for artifact in incoming {
        if let Some(existing) = acc
            .iter_mut()
            .find(|e| e.kind == artifact.kind && e.path == artifact.path)
        {
            existing.bytes = artifact.bytes;
        } else if acc.len() < limits().artifacts {
            acc.push(artifact);
        }
    }
}

#[cfg(feature = "vm")]
pub(crate) fn merge_events(acc: &mut Vec<EvalCapturedEvent>, incoming: Vec<EvalCapturedEvent>) {
    for ev in incoming {
        if acc.len() >= limits().events {
            break;
        }
        acc.push(ev);
    }
}

#[cfg(feature = "vm")]
pub(crate) fn convert_missing_env(items: Vec<dexrs_vm::MissingEnv>) -> Vec<EvalMissingEnv> {
    items
        .into_iter()
        .map(|m| {
            let kind = match m.kind {
                dexrs_vm::MissingEnvKind::Method => "method",
                dexrs_vm::MissingEnvKind::NativeMethod => "native_method",
                dexrs_vm::MissingEnvKind::StaticField => "static_field",
                dexrs_vm::MissingEnvKind::InstanceField => "instance_field",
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
        .collect()
}

#[cfg(feature = "vm")]
pub(crate) fn convert_sandbox_report(vm_report: dexrs_vm::SandboxReport) -> EvalReport {
    EvalReport {
        response: vm_report.response,
        missing_env: convert_missing_env(vm_report.missing_env),
        artifacts: vm_report.artifacts,
        events: vm_report.events,
    }
}

#[cfg(feature = "vm")]
pub(crate) fn build_sandbox_policy(
    opts: &dexrs_plugin::EvalOptions,
    effective_min_sdk: u32,
) -> std::result::Result<(dexrs_vm::SandboxPolicy, dexrs_vm::DeviceProfile), String> {
    use dexrs_vm::{DeviceProfile, MemberKey, MethodWire, SandboxPolicy};

    let device = match opts.device.as_deref() {
        Some(name) => DeviceProfile::from_name(name).ok_or_else(|| {
            format!(
                "unknown device profile `{name}`: expected one of pixel8pro, pixel5, s24ultra, xiaomi14"
            )
        })?,
        None => DeviceProfile::default(),
    };

    let vfs_seeds: std::collections::BTreeMap<String, Option<Vec<u8>>> =
        opts.vfs_seeds.iter().cloned().collect();
    let mut policy = SandboxPolicy::new()
        .with_silent_logging(opts.silent_logging)
        .with_device(device)
        .with_trace(dexrs_vm::TraceConfig {
            limit: opts.trace_limit,
            program_only: opts.trace_program_only,
            include: java_filters(&opts.trace_include),
            exclude: java_filters(&opts.trace_exclude),
        })
        .with_capture_calls(opts.capture_calls.clone())
        .with_http_mocks(opts.http_mocks.clone())
        .with_wildcard_mocks(opts.wildcard_mocks.clone())
        .with_vfs_seeds(vfs_seeds)
        .with_package_override(opts.package_override.clone());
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
    Ok((policy, device))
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
    runidbg_host: Option<&crate::commands::runidbg::RunidbgHost>,
    main_req: &dexrs_plugin::EvalRequest,
    setup_calls: &[EvalSetupCall],
    construct_args: &[(usize, String)],
) -> std::result::Result<dexrs_vm::SandboxReport, String> {
    let mut policy = policy;
    if let Some(root) = runidbg_host.and_then(crate::commands::runidbg::RunidbgHost::rootfs_dir) {
        policy.vfs_rw_root = Some(root);
    }
    let trace_limit = policy.trace.limit;
    let mut sb_session = dexrs_vm::SandboxSession::new(program, lift, session, apk_ctx, policy);
    if let Some(host) = runidbg_host {
        sb_session = host.attach(sb_session);
    }

    let mut acc_missing_env: Vec<dexrs_vm::MissingEnv> = Vec::new();
    let mut acc_trace: Vec<dexrs_plugin::EvalTraceEntry> = Vec::new();
    let mut acc_artifacts: Vec<EvalArtifact> = Vec::new();
    let mut acc_events: Vec<EvalCapturedEvent> = Vec::new();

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
        merge_events(&mut acc_events, setup_report.events);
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

    let mut main_report = sb_session.call_with_constructed_args(main_req, construct_args);
    merge_missing_env(&mut acc_missing_env, main_report.missing_env);
    main_report.missing_env = acc_missing_env;
    merge_artifacts(&mut acc_artifacts, main_report.artifacts);
    merge_events(&mut acc_events, main_report.events);
    drop(sb_session);
    if let Some(bridge) = &runidbg_host {
        merge_artifacts(&mut acc_artifacts, bridge.take_artifacts());
    }
    main_report.artifacts = acc_artifacts;
    main_report.events = acc_events;
    if main_req.trace_calls && !acc_trace.is_empty() {
        acc_trace.extend(main_report.response.trace);
        if let Some(limit) = trace_limit {
            acc_trace.truncate(limit);
        }
        main_report.response.trace = acc_trace;
    }
    Ok(main_report)
}

#[cfg(all(feature = "vm", feature = "server"))]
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
    run_sandbox_with_options_and_constructed(program, lift, session, apk_ctx, req, opts, jdk, &[])
}

#[cfg(feature = "vm")]
#[allow(clippy::too_many_arguments)]
pub(crate) fn run_sandbox_with_options_and_constructed(
    program: &dexrs_model::Program<'_>,
    lift: &(
         dyn Fn(dexrs_model::MethodId, &mut dexrs_ir::Fuel) -> Option<dexrs_ir::MethodIr> + Sync
     ),
    session: Option<&dyn dexrs_plugin::JdkSession>,
    apk_ctx: Option<&dyn dexrs_plugin::EvalApkContext>,
    req: &dexrs_plugin::EvalRequest,
    opts: &dexrs_plugin::EvalOptions,
    jdk: &JdkChoice,
    construct_args: &[(usize, String)],
) -> std::result::Result<EvalReport, String> {
    let effective_min_sdk = opts
        .min_sdk
        .or_else(|| apk_ctx.and_then(dexrs_plugin::EvalApkContext::min_sdk))
        .unwrap_or(DEFAULT_SANDBOX_MIN_SDK);

    let (policy, device) = build_sandbox_policy(opts, effective_min_sdk)?;

    let initial_whiteouts: Vec<String> = opts
        .vfs_seeds
        .iter()
        .filter(|(_, content)| content.is_none())
        .map(|(p, _)| p.clone())
        .collect();
    let runidbg_host = if opts.use_runidbg || opts.runidbg_path.is_some() {
        Some(crate::commands::runidbg::RunidbgHost::new(
            crate::commands::runidbg::RunidbgBridge::spawn_with_pkg_and_whiteouts(
                opts.runidbg_path.as_deref(),
                apk_ctx,
                device,
                opts.package_override.as_deref(),
                &initial_whiteouts,
                &NativeLog::from_options(opts),
            )?,
        ))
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
            runidbg_host.as_ref(),
            &run_req,
            &opts.setup_calls,
            construct_args,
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
            runidbg_host.as_ref(),
            &combined_req,
            &opts.setup_calls,
            construct_args,
        )?
    };

    Ok(convert_sandbox_report(vm_report))
}

// ---------------------------------------------------------------------------
// Persistent multi-turn eval session worker pool (zero-unsafe stack ownership)
// ---------------------------------------------------------------------------

#[cfg(all(feature = "vm", feature = "server"))]
static EVAL_SESSION_THREAD_SEQ: AtomicU64 = AtomicU64::new(0);

/// Commands sent from [`EvalSessionPool`] callers to a live background session worker thread.
#[cfg(all(feature = "vm", feature = "server"))]
enum EvalSessionCmd {
    Call {
        req: Box<dexrs_plugin::EvalSessionCallRequest>,
        reply: std::sync::mpsc::SyncSender<std::result::Result<EvalReport, String>>,
    },
    Close {
        reply: std::sync::mpsc::SyncSender<dexrs_plugin::EvalSessionCloseResult>,
    },
}

/// Handle to one live background eval session worker thread.
#[cfg(all(feature = "vm", feature = "server"))]
struct LiveEvalSessionHandle {
    tx: std::sync::mpsc::Sender<EvalSessionCmd>,
    alive: Arc<std::sync::atomic::AtomicBool>,
    join: Option<std::thread::JoinHandle<()>>,
}

/// Drop guard marking a session worker as exited even on early error return.
#[cfg(all(feature = "vm", feature = "server"))]
struct SessionAliveGuard(Arc<std::sync::atomic::AtomicBool>);

#[cfg(all(feature = "vm", feature = "server"))]
impl Drop for SessionAliveGuard {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

/// Zero-`unsafe` bounded pool of background persistent [`dexrs_vm::SandboxSession`] worker threads.
///
/// Each worker thread owns its `Arc<dyn EvalApkContext>`, target & overlay DEX buffers,
/// [`dexrs_model::Program`], [`dexrs_vm::SandboxSession`], [`LazyJdkSession`], and optional
/// [`crate::commands::runidbg::RunidbgBridge`] directly on its stack, persisting live heap,
/// statics, `SharedPreferences`, VFS, `JdkSession`, and warm ARM64 `runidbg` memory across
/// multi-turn calls.
#[cfg(all(feature = "vm", feature = "server"))]
pub(crate) struct EvalSessionPool {
    jdk: JdkChoice,
    sessions: std::sync::Mutex<HashMap<String, LiveEvalSessionHandle>>,
}

#[cfg(all(feature = "vm", feature = "server"))]
impl std::fmt::Debug for EvalSessionPool {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let count = self.sessions.try_lock().ok().map_or(0, |map| map.len());
        f.debug_struct("EvalSessionPool")
            .field("jdk", &self.jdk)
            .field("live_sessions", &count)
            .finish()
    }
}

#[cfg(all(feature = "vm", feature = "server"))]
impl EvalSessionPool {
    /// Creates a new empty bounded eval session pool.
    #[must_use]
    pub(crate) fn new(jdk: JdkChoice) -> Self {
        Self {
            jdk,
            sessions: std::sync::Mutex::new(HashMap::new()),
        }
    }

    /// Reaps any exited session handles from `map` and returns their join handles so the caller
    /// can join them after releasing the pool mutex.
    fn reap_dead_handles(
        map: &mut HashMap<String, LiveEvalSessionHandle>,
    ) -> Vec<std::thread::JoinHandle<()>> {
        let dead_ids: Vec<String> = map
            .iter()
            .filter(|(_, handle)| !handle.alive.load(Ordering::Acquire))
            .map(|(id, _)| id.clone())
            .collect();
        let mut joins = Vec::with_capacity(dead_ids.len());
        for id in dead_ids {
            if let Some(mut handle) = map.remove(&id) {
                drop(handle.tx);
                if let Some(join) = handle.join.take() {
                    joins.push(join);
                }
            }
        }
        joins
    }

    /// Spawns a persistent sandbox worker thread for `apk_ctx` and `opts`, running any
    /// `opts.setup_calls` before returning the opaque `session_id` and `setup_reports`.
    pub(crate) fn open(
        &self,
        apk_ctx: Arc<dyn dexrs_plugin::EvalApkContext>,
        opts: &dexrs_plugin::EvalOptions,
    ) -> std::result::Result<dexrs_plugin::EvalSessionOpenResult, String> {
        let (cmd_tx, cmd_rx) = std::sync::mpsc::channel::<EvalSessionCmd>();
        let (init_tx, init_rx) =
            std::sync::mpsc::sync_channel::<std::result::Result<Vec<EvalReport>, String>>(1);
        let alive = Arc::new(std::sync::atomic::AtomicBool::new(true));
        let session_id = format!("eval-sess-{}", generate_overlay_entropy_hex());

        let (reaped_joins, at_capacity) = {
            let mut map = self
                .sessions
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let reaped = Self::reap_dead_handles(&mut map);
            if map.len() >= limits().sessions {
                (reaped, true)
            } else {
                map.insert(
                    session_id.clone(),
                    LiveEvalSessionHandle {
                        tx: cmd_tx,
                        alive: Arc::clone(&alive),
                        join: None,
                    },
                );
                (reaped, false)
            }
        };
        for join in reaped_joins {
            let _ = join.join();
        }
        if at_capacity {
            return Err(format!(
                "maximum live eval sessions ({limit}) reached; close an existing session first",
                limit = limits().sessions
            ));
        }

        let worker_opts = opts.clone();
        let worker_jdk = self.jdk.clone();
        let thread_seq = EVAL_SESSION_THREAD_SEQ.fetch_add(1, Ordering::Relaxed);
        let spawn_res = std::thread::Builder::new()
            .name(format!("dexrs-eval-sess-{thread_seq}"))
            .stack_size(8 * 1024 * 1024)
            .spawn(move || {
                run_eval_session_worker(
                    &apk_ctx,
                    &worker_opts,
                    &worker_jdk,
                    &cmd_rx,
                    &init_tx,
                    alive,
                );
            });

        let join_handle = match spawn_res {
            Ok(join) => join,
            Err(err) => {
                let mut map = self
                    .sessions
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                map.remove(&session_id);
                return Err(format!("failed to spawn eval session worker thread: {err}"));
            }
        };

        match init_rx.recv() {
            Ok(Ok(setup_reports)) => {
                let leftover_join = {
                    let mut map = self
                        .sessions
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner);
                    if let Some(handle) = map.get_mut(&session_id) {
                        handle.join = Some(join_handle);
                        None
                    } else {
                        Some(join_handle)
                    }
                };
                if let Some(join) = leftover_join {
                    let _ = join.join();
                }
                Ok(dexrs_plugin::EvalSessionOpenResult {
                    session_id: session_id.into_boxed_str(),
                    setup_reports,
                })
            }
            Ok(Err(err)) => {
                let removed = {
                    let mut map = self
                        .sessions
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner);
                    map.remove(&session_id)
                };
                drop(removed);
                let _ = join_handle.join();
                Err(err)
            }
            Err(_) => {
                let removed = {
                    let mut map = self
                        .sessions
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner);
                    map.remove(&session_id)
                };
                drop(removed);
                let _ = join_handle.join();
                Err("eval session worker exited unexpectedly during initialization".to_owned())
            }
        }
    }

    /// Executes one method call inside the live persistent session `session_id`.
    pub(crate) fn call(
        &self,
        session_id: &str,
        req: &dexrs_plugin::EvalSessionCallRequest,
    ) -> std::result::Result<EvalReport, String> {
        let (tx_opt, reaped_joins) = {
            let mut map = self
                .sessions
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let reaped = Self::reap_dead_handles(&mut map);
            let tx = map.get(session_id).map(|handle| handle.tx.clone());
            (tx, reaped)
        };
        for join in reaped_joins {
            let _ = join.join();
        }
        let tx = tx_opt.ok_or_else(|| format!("unknown or expired eval session `{session_id}`"))?;

        let (reply_tx, reply_rx) = std::sync::mpsc::sync_channel(1);
        if tx
            .send(EvalSessionCmd::Call {
                req: Box::new(req.clone()),
                reply: reply_tx,
            })
            .is_err()
        {
            drop(tx);
            let removed = {
                let mut map = self
                    .sessions
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                map.remove(session_id)
            };
            if let Some(mut handle) = removed {
                drop(handle.tx);
                if let Some(join) = handle.join.take() {
                    let _ = join.join();
                }
            }
            return Err(format!("eval session `{session_id}` has already closed"));
        }

        if let Ok(res) = reply_rx.recv() {
            res
        } else {
            drop(tx);
            let removed = {
                let mut map = self
                    .sessions
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                map.remove(session_id)
            };
            if let Some(mut handle) = removed {
                drop(handle.tx);
                if let Some(join) = handle.join.take() {
                    let _ = join.join();
                }
            }
            Err(format!(
                "eval session `{session_id}` terminated unexpectedly during call"
            ))
        }
    }

    /// Closes the live persistent session `session_id`, shutting down its worker thread and
    /// returning accumulated call/fuel statistics and all captured artifacts & events.
    pub(crate) fn close(
        &self,
        session_id: &str,
    ) -> std::result::Result<dexrs_plugin::EvalSessionCloseResult, String> {
        let (handle_opt, reaped_joins) = {
            let mut map = self
                .sessions
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let handle = map.remove(session_id);
            let reaped = Self::reap_dead_handles(&mut map);
            (handle, reaped)
        };
        for join in reaped_joins {
            let _ = join.join();
        }
        let Some(mut handle) = handle_opt else {
            return Err(format!(
                "unknown or already closed eval session `{session_id}`"
            ));
        };

        let (reply_tx, reply_rx) = std::sync::mpsc::sync_channel(1);
        let send_ok = handle
            .tx
            .send(EvalSessionCmd::Close { reply: reply_tx })
            .is_ok();
        drop(handle.tx);

        let res = if send_ok {
            reply_rx
                .recv()
                .map_err(|_| format!("eval session `{session_id}` expired before close completed"))
        } else {
            Err(format!("eval session `{session_id}` has already expired"))
        };
        if let Some(join) = handle.join.take() {
            let _ = join.join();
        }
        res
    }
}

#[cfg(all(feature = "vm", feature = "server"))]
impl Drop for EvalSessionPool {
    fn drop(&mut self) {
        let handles: Vec<LiveEvalSessionHandle> = {
            let mut map = self
                .sessions
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            map.drain().map(|(_, handle)| handle).collect()
        };
        let mut joins = Vec::with_capacity(handles.len());
        for mut handle in handles {
            drop(handle.tx);
            if let Some(join) = handle.join.take() {
                joins.push(join);
            }
        }
        for join in joins {
            let _ = join.join();
        }
    }
}

#[cfg(all(feature = "vm", feature = "server"))]
fn run_eval_session_worker(
    apk_ctx: &Arc<dyn dexrs_plugin::EvalApkContext>,
    opts: &dexrs_plugin::EvalOptions,
    jdk: &JdkChoice,
    cmd_rx: &std::sync::mpsc::Receiver<EvalSessionCmd>,
    init_tx: &std::sync::mpsc::SyncSender<std::result::Result<Vec<EvalReport>, String>>,
    alive: Arc<std::sync::atomic::AtomicBool>,
) {
    let _alive_guard = SessionAliveGuard(alive);

    let effective_min_sdk = opts
        .min_sdk
        .or_else(|| apk_ctx.min_sdk())
        .unwrap_or(DEFAULT_SANDBOX_MIN_SDK);

    let (policy, device) = match build_sandbox_policy(opts, effective_min_sdk) {
        Ok(pair) => pair,
        Err(err) => {
            let _ = init_tx.send(Err(err));
            return;
        }
    };

    let Some(target_sources) = apk_ctx.dex_sources() else {
        let _ = init_tx.send(Err(
            "cannot open eval session: read-only target DEX sources are unavailable".to_owned(),
        ));
        return;
    };

    let overlay_dexes = if opts.overlays.is_empty() {
        Vec::new()
    } else {
        match load_overlays(&opts.overlays, effective_min_sdk, jdk) {
            Ok(dexes) => dexes,
            Err(err) => {
                let _ = init_tx.send(Err(err));
                return;
            }
        }
    };

    let fw = match cached_embedded_framework() {
        Ok(fw) => fw,
        Err(err) => {
            let _ = init_tx.send(Err(format!(
                "cannot load embedded framework class set: {err}"
            )));
            return;
        }
    };

    let mut program = dexrs_model::Program::new();
    if let Err(err) = program.set_framework(fw) {
        let _ = init_tx.send(Err(format!("cannot attach framework class set: {err}")));
        return;
    }

    let mut target_classes = HashSet::new();
    for src in &target_sources {
        let dex = match dexrs_format::Dex::open_at(&src.bytes, src.header_offset) {
            Ok(d) => d,
            Err(err) => {
                let _ = init_tx.send(Err(format!(
                    "cannot reopen target DEX `{}`: {err}",
                    src.label
                )));
                return;
            }
        };
        if !overlay_dexes.is_empty() {
            collect_dex_class_descriptors(&dex, &mut target_classes);
        }
        if let Err(err) = program.add_dex_with(
            &src.label,
            dex,
            dexrs_model::Role::Primary,
            src.art_loadable,
        ) {
            let _ = init_tx.send(Err(format!("cannot add target DEX `{}`: {err}", src.label)));
            return;
        }
    }

    if !overlay_dexes.is_empty() {
        if let Err(err) = check_overlay_collisions(&target_classes, &overlay_dexes) {
            let _ = init_tx.send(Err(err));
            return;
        }
        for (label, bytes) in &overlay_dexes {
            let dex = match dexrs_format::Dex::open(bytes) {
                Ok(d) => d,
                Err(err) => {
                    let _ = init_tx.send(Err(format!("invalid overlay DEX `{label}`: {err}")));
                    return;
                }
            };
            if let Err(err) = program.add_dex_with(label, dex, dexrs_model::Role::Primary, true) {
                let _ = init_tx.send(Err(format!("cannot add overlay DEX `{label}`: {err}")));
                return;
            }
        }
    }

    if let Err(err) = program.finish() {
        let _ = init_tx.send(Err(format!("cannot finish eval session program: {err}")));
        return;
    }

    let use_jdk = *jdk != JdkChoice::Off;
    let api = crate::jdkhelper::ApiRange {
        min: effective_min_sdk,
        max: crate::jdkhelper::CLASS_SET_API.max(effective_min_sdk),
    };
    let lazy_jdk = use_jdk.then(|| LazyJdkSession::new(jdk.clone(), api, true));
    let jdk_ref: Option<&dyn dexrs_plugin::JdkSession> = lazy_jdk
        .as_ref()
        .map(|s| s as &dyn dexrs_plugin::JdkSession);
    let apk_ref: Option<&dyn dexrs_plugin::EvalApkContext> = Some(apk_ctx.as_ref());

    let initial_whiteouts: Vec<String> = opts
        .vfs_seeds
        .iter()
        .filter(|(_, content)| content.is_none())
        .map(|(p, _)| p.clone())
        .collect();
    let runidbg_host = if opts.use_runidbg || opts.runidbg_path.is_some() {
        match crate::commands::runidbg::RunidbgBridge::spawn_with_pkg_and_whiteouts(
            opts.runidbg_path.as_deref(),
            apk_ref,
            device,
            opts.package_override.as_deref(),
            &initial_whiteouts,
            &NativeLog::from_options(opts),
        ) {
            Ok(bridge) => Some(crate::commands::runidbg::RunidbgHost::new(bridge)),
            Err(err) => {
                let _ = init_tx.send(Err(err));
                return;
            }
        }
    } else {
        None
    };

    let mut policy = policy;
    if let Some(root) = runidbg_host
        .as_ref()
        .and_then(crate::commands::runidbg::RunidbgHost::rootfs_dir)
    {
        policy.vfs_rw_root = Some(root);
    }

    let base_capture_calls = opts.capture_calls.clone();
    let base_http_mocks = opts.http_mocks.clone();
    let base_mocks = opts.session_mocks.clone();

    let lift = |m: dexrs_model::MethodId, fuel: &mut dexrs_ir::Fuel| {
        dexrs_lift::lift_method(&program, m, fuel).ok()
    };
    let mut sb_session = dexrs_vm::SandboxSession::new(&program, &lift, jdk_ref, apk_ref, policy);
    if let Some(host) = &runidbg_host {
        sb_session = host.attach(sb_session);
    }

    let mut total_calls: u64 = 0;
    let mut total_fuel: u64 = 0;
    let mut setup_reports = Vec::with_capacity(opts.setup_calls.len());

    for (idx, setup) in opts.setup_calls.iter().enumerate() {
        let setup_mid = match resolve_method_override(&program, &setup.target) {
            Ok(mid) => mid,
            Err(err) => {
                let _ = init_tx.send(Err(err));
                return;
            }
        };
        let setup_desc = program.symbols().method_descriptor(setup_mid);
        let setup_req = dexrs_plugin::EvalRequest {
            method: setup_mid,
            args: setup.args.clone(),
            mocks: base_mocks.clone(),
            max_fuel: DEFAULT_FUEL,
            max_depth: DEFAULT_DEPTH,
            use_jdk_helper: use_jdk,
            trace_calls: false,
            caller: None,
        };
        let setup_report = sb_session.call(&setup_req);
        total_calls = total_calls.saturating_add(1);
        total_fuel = total_fuel.saturating_add(setup_report.response.fuel_used);
        match setup_report.response.status {
            EvalStatus::Returned | EvalStatus::Void => {
                setup_reports.push(convert_sandbox_report(setup_report));
            }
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
                let _ = init_tx.send(Err(format!(
                    "setup call #{} ({setup_desc}) threw {cls}{suffix}",
                    idx + 1
                )));
                return;
            }
            EvalStatus::Refused => {
                let reason = setup_report
                    .response
                    .refusal
                    .as_deref()
                    .unwrap_or("refused");
                let _ = init_tx.send(Err(format!(
                    "setup call #{} ({setup_desc}) refused: {reason}",
                    idx + 1
                )));
                return;
            }
        }
    }

    if init_tx.send(Ok(setup_reports)).is_err() {
        return;
    }

    let close_reply = loop {
        match cmd_rx.recv_timeout(std::time::Duration::from_secs(limits().session_idle_s)) {
            Ok(EvalSessionCmd::Call { req, reply }) => {
                let res = (|| -> std::result::Result<EvalReport, String> {
                    let mid = resolve_method_override(&program, &req.target)?;
                    let trace_cfg = dexrs_vm::TraceConfig {
                        limit: req.options.trace_limit,
                        program_only: req.options.trace_program_only,
                        include: java_filters(&req.options.trace_include),
                        exclude: java_filters(&req.options.trace_exclude),
                    };
                    let effective_captures = if req.options.capture_calls.is_empty() {
                        base_capture_calls.clone()
                    } else {
                        let mut merged = base_capture_calls.clone();
                        for pat in &req.options.capture_calls {
                            if !merged.contains(pat) {
                                merged.push(pat.clone());
                            }
                        }
                        merged
                    };
                    let effective_http_mocks = if req.options.http_mocks.is_empty() {
                        base_http_mocks.clone()
                    } else {
                        let mut merged = req.options.http_mocks.clone();
                        merged.extend(base_http_mocks.iter().cloned());
                        merged
                    };
                    sb_session.update_call_policy(
                        trace_cfg,
                        effective_captures,
                        effective_http_mocks,
                    );

                    let effective_mocks = if base_mocks.is_empty() {
                        req.mocks
                    } else if req.mocks.is_empty() {
                        base_mocks.clone()
                    } else {
                        let mut merged = base_mocks.clone();
                        merged.extend(req.mocks);
                        merged
                    };
                    let eval_req = dexrs_plugin::EvalRequest {
                        method: mid,
                        args: req.args,
                        mocks: effective_mocks,
                        max_fuel: req.max_fuel,
                        max_depth: req.max_depth.clamp(1, MAX_DEPTH),
                        use_jdk_helper: req.use_jdk_helper && use_jdk,
                        trace_calls: req.trace_calls,
                        caller: req.caller,
                    };
                    let sb_report = sb_session.call(&eval_req);
                    total_calls = total_calls.saturating_add(1);
                    total_fuel = total_fuel.saturating_add(sb_report.response.fuel_used);
                    Ok(convert_sandbox_report(sb_report))
                })();
                let _ = reply.send(res);
            }
            Ok(EvalSessionCmd::Close { reply }) => break Some(reply),
            Err(
                std::sync::mpsc::RecvTimeoutError::Timeout
                | std::sync::mpsc::RecvTimeoutError::Disconnected,
            ) => break None,
        }
    };

    if let Some(reply) = close_reply {
        let mut artifacts = sb_session.artifacts();
        let events = sb_session.events().to_vec();
        drop(sb_session);
        if let Some(bridge) = &runidbg_host {
            merge_artifacts(&mut artifacts, bridge.take_artifacts());
        }
        let _ = reply.send(dexrs_plugin::EvalSessionCloseResult {
            closed: true,
            total_calls,
            total_fuel,
            artifacts,
            events,
        });
    }
}

#[cfg(feature = "vm")]
pub(crate) fn collect_dex_class_descriptors(
    dex: &dexrs_format::Dex<'_>,
    out: &mut HashSet<String>,
) {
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
pub(crate) fn check_overlay_collisions(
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
pub(crate) fn load_overlays(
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
                let bytes = read_bounded_file(path, limits().overlay_bytes, "overlay DEX")?;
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
    let dex_bytes = read_bounded_file(&out_dex, limits().overlay_bytes, "compiled overlay DEX")?;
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
pub(crate) const MAX_INLINE_ARTIFACTS: usize = 64;

/// Maximum raw byte length of a single captured artifact inlined as `"base64"` in CLI `--json`
/// output (256 KiB; matches `dexrs-server`'s `MAX_INLINE_ARTIFACT_B64_BYTES`).
const MAX_INLINE_ARTIFACT_B64_BYTES: usize = 256 * 1024;

/// Maximum cumulative raw byte length across all captured artifacts inlined as `"base64"` in one
/// CLI `--json` response (2 MiB; matches `dexrs-server`'s `MAX_TOTAL_INLINE_ARTIFACT_B64_BYTES`).
pub const MAX_TOTAL_INLINE_ARTIFACT_B64_BYTES: usize = 2 * 1024 * 1024;

/// Maximum captured runtime events serialized inline in CLI `--json` output (matches
/// `dexrs-server`'s `MAX_INLINE_EVENTS`).
pub const MAX_INLINE_EVENTS: usize = 128;

/// Maximum raw byte length of a single captured event body inlined as `"body_base64"` in CLI
/// `--json` output (64 KiB; matches `dexrs-server`'s `MAX_INLINE_EVENT_BODY_BYTES`).
pub const MAX_INLINE_EVENT_BODY_BYTES: usize = 64 * 1024;

/// Maximum cumulative raw byte length across all captured event bodies inlined as `"body_base64"`
/// in one CLI `--json` response (1 MiB; matches `dexrs-server`'s `MAX_TOTAL_INLINE_EVENT_BODY_BYTES`).
pub const MAX_TOTAL_INLINE_EVENT_BODY_BYTES: usize = 1024 * 1024;

/// Maximum ASCII character length of the sanitized basename portion of a dumped artifact filename.
#[cfg(any(feature = "vm", test))]
const MAX_ARTIFACT_BASENAME_LEN: usize = 80;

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
pub(crate) fn ensure_symlink_safe_dump_dir(dir: &Path) -> Result<()> {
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

/// Atomically writes `bytes` to `dir/filename` via `create_new` + `rename` (mode `0600` on Unix),
/// validating `dir` via [`ensure_symlink_safe_dump_dir`] and refusing to overwrite symlinks or
/// non-regular files.
#[cfg(any(feature = "vm", test))]
pub(crate) fn atomic_write_in_dir(dir: &Path, filename: &str, bytes: &[u8]) -> Result<PathBuf> {
    ensure_symlink_safe_dump_dir(dir)?;
    if filename.is_empty()
        || filename.contains('/')
        || filename.contains('\\')
        || filename.contains("..")
        || filename.contains('\0')
    {
        return Err(Error::Io(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            format!("refusing unsafe filename `{filename}`"),
        )));
    }
    let pid = std::process::id();
    let out_path = dir.join(filename);
    let mut allocated: Option<(PathBuf, std::fs::File)> = None;
    for _ in 0..16 {
        let seq = DUMP_TMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let cand = dir.join(format!(".dexrs-tmp-{pid}-{seq}"));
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
            "failed to allocate unique temporary file while writing output",
        )));
    };

    let commit = (|| -> std::io::Result<()> {
        file.write_all(bytes)?;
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
    Ok(out_path)
}

/// Writes captured sandbox artifacts into `dir` using flat sanitized filenames and atomic
/// `create_new` + `rename`, rejecting symlinks along `dir` and enforcing defense-in-depth count
/// and cumulative byte caps.
#[cfg(any(feature = "vm", test))]
pub(crate) fn dump_artifacts_to_dir(
    dir: &Path,
    artifacts: &[EvalArtifact],
) -> Result<Vec<PathBuf>> {
    if artifacts.len() > limits().dump_files {
        return Err(Error::Io(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            format!(
                "refusing to dump {} artifacts: exceeds limit of {limit}",
                artifacts.len(),
                limit = limits().dump_files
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
    if total_bytes > limits().dump_bytes {
        return Err(Error::Io(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            format!(
                "refusing to dump {total_bytes} artifact bytes: exceeds limit of {limit} bytes",
                limit = limits().dump_bytes
            ),
        )));
    }

    ensure_symlink_safe_dump_dir(dir)?;

    let mut written_bytes: usize = 0;
    let mut dumped = Vec::with_capacity(artifacts.len());
    for (idx, artifact) in artifacts.iter().enumerate() {
        written_bytes = written_bytes
            .checked_add(artifact.bytes.len())
            .filter(|&n| n <= limits().dump_bytes)
            .ok_or_else(|| {
                Error::Io(std::io::Error::new(
                    std::io::ErrorKind::InvalidInput,
                    format!(
                        "cumulative dumped artifact bytes exceed limit of {limit}",
                        limit = limits().dump_bytes
                    ),
                ))
            })?;

        let filename = artifact_dump_filename(idx, artifact)?;
        let out_path = atomic_write_in_dir(dir, &filename, &artifact.bytes)?;
        dumped.push(out_path);
    }
    Ok(dumped)
}

pub(crate) fn encode_hex(bytes: &[u8]) -> String {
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

pub(crate) fn artifact_to_json(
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

pub(crate) fn events_to_json(events: &[EvalCapturedEvent]) -> (Vec<JsonValue>, bool) {
    let mut remaining_inline_bytes = MAX_TOTAL_INLINE_EVENT_BODY_BYTES;
    let items: Vec<JsonValue> = events
        .iter()
        .take(MAX_INLINE_EVENTS)
        .map(|ev| event_to_json(ev, &mut remaining_inline_bytes))
        .collect();
    (items, events.len() > MAX_INLINE_EVENTS)
}

fn event_to_json(event: &EvalCapturedEvent, remaining_inline_bytes: &mut usize) -> JsonValue {
    let mut members = vec![
        ("kind".to_owned(), JsonValue::str(event.kind.as_str())),
        ("target".to_owned(), JsonValue::str(&event.target)),
        ("detail".to_owned(), JsonValue::str(&event.detail)),
    ];
    if let Some(body) = &event.body {
        let head = body.get(..16).unwrap_or(body);
        members.push((
            "body_size".to_owned(),
            JsonValue::Number(body.len().to_string()),
        ));
        members.push((
            "body_head_hex".to_owned(),
            JsonValue::str(&encode_hex(head)),
        ));
        if body.len() <= MAX_INLINE_EVENT_BODY_BYTES && body.len() <= *remaining_inline_bytes {
            *remaining_inline_bytes -= body.len();
            members.push((
                "body_base64".to_owned(),
                JsonValue::str(&encode_base64(body)),
            ));
        } else {
            members.push(("body_base64_truncated".to_owned(), JsonValue::Bool(true)));
        }
    }
    JsonValue::Object(members)
}

pub(crate) fn missing_env_item_to_json(m: &dexrs_plugin::EvalMissingEnv) -> JsonValue {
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
}

/// Serializes an [`EvalReport`] to a [`JsonValue`], appending `missing_env`,
/// `captured_artifacts`, and `captured_events` whenever non-empty.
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
                .map(missing_env_item_to_json)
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
        if !report.events.is_empty() {
            let (items, truncated) = events_to_json(&report.events);
            members.push(("captured_events".to_owned(), JsonValue::Array(items)));
            if truncated {
                members.push((
                    "captured_events_truncated".to_owned(),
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
            for frame in &resp.stack_trace {
                writeln!(out, "  at {}", Safe(frame.as_ref()))?;
            }
            if let Some(first) = report.missing_env.first() {
                if first.descriptor.starts_with('(') {
                    let default_ret = match first.descriptor.rsplit_once(')').map(|(_, r)| r) {
                        Some("V") => "void",
                        Some("Z") => "false",
                        Some("B" | "S" | "C" | "I" | "F") => "0",
                        Some("J" | "D") => "0L",
                        _ => "null",
                    };
                    writeln!(
                        out,
                        "hint: mock it with --mock '{}->{}{}={default_ret}' or silence the class with --mock '{}=noop'",
                        Safe(first.class.as_str()),
                        Safe(first.name.as_str()),
                        Safe(first.descriptor.as_str()),
                        Safe(first.class.as_str()),
                    )?;
                } else {
                    writeln!(
                        out,
                        "hint: mock this field with --mock '{}->{}:{}=null'",
                        Safe(first.class.as_str()),
                        Safe(first.name.as_str()),
                        Safe(first.descriptor.as_str()),
                    )?;
                }
            }
        }
    }
    if resp.status != EvalStatus::Returned && !report.missing_env.is_empty() {
        write_missing_env_human(&report.missing_env, out)?;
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
    if !report.events.is_empty() {
        write_captured_events_human(&report.events, out)?;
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

#[cfg(feature = "vm")]
pub(crate) fn write_missing_env_human(
    missing_env: &[EvalMissingEnv],
    out: &mut dyn Write,
) -> Result<()> {
    writeln!(out, "missing_env:")?;
    for m in missing_env {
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
    Ok(())
}

#[cfg(feature = "vm")]
pub(crate) fn write_captured_events_human(
    events: &[EvalCapturedEvent],
    out: &mut dyn Write,
) -> Result<()> {
    writeln!(out, "captured_events:")?;
    for (idx, ev) in events.iter().enumerate() {
        if let Some(body) = &ev.body {
            let head = body.get(..16).unwrap_or(body);
            let head_hex = encode_hex(head);
            writeln!(
                out,
                "  [{idx:02}] {} {} ({}; body={} bytes, head={head_hex})",
                Safe(ev.kind.as_str()),
                Safe(ev.target.as_ref()),
                Safe(ev.detail.as_ref()),
                body.len(),
            )?;
        } else {
            writeln!(
                out,
                "  [{idx:02}] {} {} ({})",
                Safe(ev.kind.as_str()),
                Safe(ev.target.as_ref()),
                Safe(ev.detail.as_ref()),
            )?;
        }
    }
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
            events: Vec::new(),
        });
        assert!(empty_json.get("captured_artifacts").is_none());
        assert!(empty_json.get("captured_events").is_none());

        let report = EvalReport {
            response: resp,
            missing_env: Vec::new(),
            artifacts: vec![art_small.clone(), art_large],
            events: Vec::new(),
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

        // Defense-in-depth caps: > MAX_DUMP_ARTIFACTS and > MAX_DUMP_TOTAL_BYTES.
        let cap_dir = base.join("cap_check");
        let too_many: Vec<EvalArtifact> = (0..=limits().dump_files)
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
                bytes: vec![0u8; limits().dump_bytes / 2],
            },
            EvalArtifact {
                kind: EvalArtifactKind::VfsFile,
                path: "/data/big2.bin".into(),
                bytes: vec![0u8; limits().dump_bytes / 2 + 1],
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
            events: Vec::new(),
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

    #[test]
    fn parses_constructed_args_capture_calls_and_http_mocks() {
        assert_eq!(
            parse_constructed_arg("context:").unwrap(),
            Some("Landroid/content/Context;".to_owned())
        );
        assert_eq!(
            parse_constructed_arg("ctx:").unwrap(),
            Some("Landroid/content/Context;".to_owned())
        );
        assert!(parse_constructed_arg("context:extra").is_err());
        assert!(parse_constructed_arg("ctx:1").is_err());
        assert_eq!(
            parse_constructed_arg("new:Lpkg/Bot;").unwrap(),
            Some("Lpkg/Bot;".to_owned())
        );
        assert_eq!(
            parse_constructed_arg("new:pkg.Bot").unwrap(),
            Some("Lpkg/Bot;".to_owned())
        );
        assert_eq!(
            parse_constructed_arg(r"new:pkg.\u0042ot").unwrap(),
            Some("Lpkg/Bot;".to_owned())
        );
        assert!(parse_constructed_arg("new:").is_err());
        assert!(parse_constructed_arg("new:[B").is_err());
        assert_eq!(parse_constructed_arg("42").unwrap(), None);

        assert!(validate_cli_arg("context:").is_ok());
        assert!(validate_cli_arg("ctx:").is_ok());
        assert!(validate_cli_arg("new:Lpkg/Bot;").is_ok());
        assert!(validate_cli_arg("new:pkg.Bot").is_ok());

        assert_eq!(
            parse_capture_call_spec("Base64.decode").unwrap(),
            "Base64.decode"
        );
        assert_eq!(
            parse_capture_call_spec(r"Lpkg/\u0041;->f").unwrap(),
            "Lpkg/A;->f"
        );
        assert!(parse_capture_call_spec("   ").is_err());

        let m1 = parse_http_mock_spec(r#"https://c2.test/cmd={"ok":true}"#).unwrap();
        assert_eq!(m1.url_prefix.as_ref(), "https://c2.test/cmd");
        assert_eq!(m1.status, 200);
        assert_eq!(m1.body, br#"{"ok":true}"#);

        let m2 = parse_http_mock_spec("https://c2.test/bin=b64:SGVsbG8=").unwrap();
        assert_eq!(m2.url_prefix.as_ref(), "https://c2.test/bin");
        assert_eq!(m2.status, 200);
        assert_eq!(m2.body, b"Hello");

        let m3 = parse_http_mock_spec("https://c2.test/err=404:not found").unwrap();
        assert_eq!(m3.url_prefix.as_ref(), "https://c2.test/err");
        assert_eq!(m3.status, 404);
        assert_eq!(m3.body, b"not found");

        let m4 = parse_http_mock_spec("b64:SGVsbG8=").unwrap();
        assert_eq!(m4.url_prefix.as_ref(), "");
        assert_eq!(m4.status, 200);
        assert_eq!(m4.body, b"Hello");

        let m5 = parse_http_mock_spec("201:b64:SGVsbG8=").unwrap();
        assert_eq!(m5.url_prefix.as_ref(), "");
        assert_eq!(m5.status, 201);
        assert_eq!(m5.body, b"Hello");

        let m6 = parse_http_mock_spec("plain-body").unwrap();
        assert_eq!(m6.url_prefix.as_ref(), "");
        assert_eq!(m6.status, 200);
        assert_eq!(m6.body, b"plain-body");

        assert!(parse_http_mock_spec("999:bad").is_err());
        assert!(parse_http_mock_spec("b64:%%%invalid%%%").is_err());
    }

    #[test]
    fn eval_report_json_bounds_captured_events_and_bodies() {
        use dexrs_plugin::EvalEventKind;

        let base_resp = EvalResponse {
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

        // 17 events of 64 KiB each = 1088 KiB: first 16 fit 1 MiB cap, 17th truncates body_base64.
        let chunk = vec![0xABu8; MAX_INLINE_EVENT_BODY_BYTES];
        let events: Vec<EvalCapturedEvent> = (0..17)
            .map(|i| EvalCapturedEvent {
                kind: EvalEventKind::HttpRequest,
                target: format!("https://c2.test/{i}").into(),
                detail: "POST".into(),
                body: Some(chunk.clone()),
            })
            .collect();
        let json = eval_report_to_json(&EvalReport {
            response: base_resp.clone(),
            missing_env: Vec::new(),
            artifacts: Vec::new(),
            events,
        });
        assert!(json.get("captured_events_truncated").is_none());
        let evs = json.get("captured_events").unwrap().items();
        assert_eq!(evs.len(), 17);
        for ev in &evs[..16] {
            assert!(ev.get("body_base64").is_some());
            assert!(ev.get("body_base64_truncated").is_none());
        }
        assert!(evs[16].get("body_base64").is_none());
        assert_eq!(
            evs[16]
                .get("body_base64_truncated")
                .and_then(JsonValue::as_bool),
            Some(true)
        );

        // > 128 events truncates the list and sets captured_events_truncated: true.
        let many: Vec<EvalCapturedEvent> = (0..130)
            .map(|i| EvalCapturedEvent {
                kind: EvalEventKind::DnsLookup,
                target: format!("h{i}.test").into(),
                detail: "getByName".into(),
                body: None,
            })
            .collect();
        let capped = eval_report_to_json(&EvalReport {
            response: base_resp,
            missing_env: Vec::new(),
            artifacts: Vec::new(),
            events: many,
        });
        assert_eq!(
            capped.get("captured_events").unwrap().items().len(),
            MAX_INLINE_EVENTS
        );
        assert_eq!(
            capped
                .get("captured_events_truncated")
                .and_then(JsonValue::as_bool),
            Some(true)
        );
    }

    #[cfg(unix)]
    #[test]
    fn atomic_write_in_dir_validates_symlink_safe_dir_directly() {
        use std::os::unix::fs::symlink;

        let base = std::env::temp_dir().join(format!(
            "dexrs-atomic-write-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_nanos())
        ));
        let real_dir = base.join("real");
        std::fs::create_dir_all(&real_dir).unwrap();
        let sym_dir = base.join("sym");
        symlink(&real_dir, &sym_dir).unwrap();

        assert!(atomic_write_in_dir(&sym_dir, "report.json", b"{}").is_err());
        assert!(!real_dir.join("report.json").exists());

        let through_sym = sym_dir.join("nested");
        assert!(atomic_write_in_dir(&through_sym, "report.json", b"{}").is_err());
        assert!(!real_dir.join("nested").exists());

        let written = atomic_write_in_dir(&real_dir, "report.json", b"{\"ok\":true}").unwrap();
        assert_eq!(std::fs::read(&written).unwrap(), b"{\"ok\":true}");

        let _ = std::fs::remove_dir_all(&base);
    }

    #[cfg(feature = "vm")]
    #[test]
    fn eval_session_pool_close_and_drop_join_worker_threads() {
        use std::sync::atomic::AtomicBool;

        struct DropTrackingApkContext {
            dropped: Arc<AtomicBool>,
        }

        impl Drop for DropTrackingApkContext {
            fn drop(&mut self) {
                self.dropped.store(true, Ordering::Release);
            }
        }

        impl dexrs_plugin::EvalApkContext for DropTrackingApkContext {
            fn package_name(&self) -> Option<&str> {
                Some("com.test.drop")
            }
            fn version_code(&self) -> Option<i64> {
                Some(1)
            }
            fn string_resource(&self, _res_id: u32) -> Option<String> {
                None
            }
            fn read_asset(&self, _path: &str) -> Option<Vec<u8>> {
                None
            }
            fn dex_sources(&self) -> Option<Vec<dexrs_plugin::EvalDexSource>> {
                Some(Vec::new())
            }
        }

        let opts = dexrs_plugin::EvalOptions::default();

        // 1. Explicit `close()` joins the worker thread before returning.
        let pool = EvalSessionPool::new(JdkChoice::Off);
        let dropped_on_close = Arc::new(AtomicBool::new(false));
        let ctx_close: Arc<dyn dexrs_plugin::EvalApkContext> = Arc::new(DropTrackingApkContext {
            dropped: Arc::clone(&dropped_on_close),
        });
        let opened = pool.open(ctx_close, &opts).unwrap();
        assert!(!dropped_on_close.load(Ordering::Acquire));
        let closed = pool.close(&opened.session_id).unwrap();
        assert!(closed.closed);
        assert!(
            dropped_on_close.load(Ordering::Acquire),
            "close() must join the worker thread and release its Arc<dyn EvalApkContext>"
        );

        // 2. Dropping the pool with active sessions wakes and joins every worker synchronously.
        let dropped_on_pool_drop = Arc::new(AtomicBool::new(false));
        let ctx_drop: Arc<dyn dexrs_plugin::EvalApkContext> = Arc::new(DropTrackingApkContext {
            dropped: Arc::clone(&dropped_on_pool_drop),
        });
        let _leaked_session = pool.open(ctx_drop, &opts).unwrap();
        assert!(!dropped_on_pool_drop.load(Ordering::Acquire));
        drop(pool);
        assert!(
            dropped_on_pool_drop.load(Ordering::Acquire),
            "Drop for EvalSessionPool must wake and join all live worker threads"
        );
    }
}
