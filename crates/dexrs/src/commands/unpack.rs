//! `dexrs unpack`: one-command sandbox unpacker for packed Android APKs.
//!
//! Discovers the APK's `<application android:name>` (and optional `android:appComponentFactory`)
//! from `AndroidManifest.xml`, instantiates the discovered `Application` subclass directly in
//! `dexrs-vm`'s stateful [`dexrs_vm::SandboxSession`] using
//! [`dexrs_vm::SandboxSession::call_with_constructed_args`] (`save_new:app:<AppClass>`,
//! `Landroid/content/Context;`, and `reuse:app` — requiring zero `javac`/`d8` overlays), executes
//! `attachBaseContext(Landroid/content/Context;)V` (and optionally `onCreate()V` on the exact same
//! `Application` instance when `--run-on-create` is passed), atomically dumps all
//! recovered stage-2 DEX/JAR/VFS artifacts into `-o <dir>`, parses each recovered `.dex` with
//! [`dexrs_format::Dex::open`] for class/method counts and SHA-256 digests, and writes an atomic
//! `<dir>/unpack-report.json`.

use std::io::Write;
use std::path::PathBuf;

use dexrs_plugin::{
    EvalArtifact, EvalArtifactKind, EvalCapturedEvent, EvalHttpMock, EvalMissingEnv, EvalMock,
    EvalOverlay, EvalStatus, EvalWire,
};
#[cfg(feature = "vm")]
use dexrs_vm::JniBridgeHost as _;

use crate::commands::eval::MAX_DEPTH;
use crate::jdkhelper::JdkChoice;
use crate::{Error, Result};

/// Default fuel budget for `dexrs unpack` (`1_000_000_000`).
pub const DEFAULT_UNPACK_FUEL: u64 = 1_000_000_000;

/// Maximum fuel budget allowed for `dexrs unpack` (`2_000_000_000`, matching `dexrs-vm`).
pub const MAX_UNPACK_FUEL: u64 = 2_000_000_000;

/// Which lifecycle entry `dexrs unpack` drives in the sandbox.
///
/// The `Application` phases always run first. The remaining modes add component phases for
/// payloads that are loaded from a launcher `Activity`, a `ContentProvider` or a `Service`
/// instead of from the `Application`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum UnpackEntry {
    /// Only the discovered `Application` (the pre-`--entry` behaviour).
    Application,
    /// The `Application`, then — only when no DEX was recovered — the first launcher Activity,
    /// the first `ContentProvider` and the first `Service`, in that order.
    #[default]
    Auto,
    /// The `Application`, then the launcher Activity (or the first activity declared).
    Activity,
    /// The `Application`, then the first `ContentProvider`.
    Provider,
    /// The `Application`, then the first `Service`.
    Service,
    /// The `Application`, then every declared Activity, provider and service candidate
    /// (until a DEX is recovered or the candidates run out).
    All,
}

impl UnpackEntry {
    /// Parses a `--entry` / scenario `entry` value.
    #[must_use]
    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "application" | "app" => Some(Self::Application),
            "auto" => Some(Self::Auto),
            "activity" => Some(Self::Activity),
            "provider" => Some(Self::Provider),
            "service" => Some(Self::Service),
            "all" => Some(Self::All),
            _ => None,
        }
    }

    /// Canonical lowercase name of the mode (`application`, `auto`, `activity`, …).
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Application => "application",
            Self::Auto => "auto",
            Self::Activity => "activity",
            Self::Provider => "provider",
            Self::Service => "service",
            Self::All => "all",
        }
    }
}

/// Options of `dexrs unpack <apk> -o <dir>`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnpackArgs {
    /// Input APK (or DEX/container) path.
    pub path: PathBuf,
    /// Output directory where recovered artifacts and `unpack-report.json` are written.
    pub out_dir: PathBuf,
    /// Optional explicit `Application` class override (`Lpkg/App;` or `pkg.App`).
    pub app_class: Option<String>,
    /// Which lifecycle entry to drive beyond the `Application` (see [`UnpackEntry`]).
    pub entry: UnpackEntry,
    /// Also invoke `onCreate()V` in the same stateful session after `attachBaseContext`.
    pub run_on_create: bool,
    /// Fuel budget per lifecycle call (default [`DEFAULT_UNPACK_FUEL`]; no upper limit).
    pub fuel: u64,
    /// Call-stack depth limit (default and most: [`MAX_DEPTH`]).
    pub depth: usize,
    /// JVM helper selection (`--jdk <path>` or `--no-jdk-helper`).
    pub jdk: JdkChoice,
    /// Optional Android API minimum level (`--min-sdk <N>`).
    pub min_sdk: Option<u32>,
    /// Optional Android device profile preset (`--device`).
    pub device: Option<String>,
    /// Bridge `System.loadLibrary` and `ACC_NATIVE` calls to `runidbg-cli` (`--runidbg`).
    pub use_runidbg: bool,
    /// Optional explicit path to `runidbg-cli` (`--runidbg-path`, implies `--runidbg`).
    pub runidbg_path: Option<PathBuf>,
    /// Parsed `--mock` member stubs.
    pub mocks: Vec<EvalMock>,
    /// Declarative `--wire` method redirects (`target -> replacement`).
    pub wires: Vec<EvalWire>,
    /// Non-mutating `--overlay` `.dex` / `.java` files joined in memory.
    pub overlays: Vec<EvalOverlay>,
    /// Method descriptor/substring patterns tapped into `captured_events` (`--capture-call`).
    pub capture_calls: Vec<String>,
    /// Canned offline HTTP responses served by `HttpURLConnection` (`--mock-http`).
    pub http_mocks: Vec<EvalHttpMock>,
    /// Whether `android.util.Log` and `System.out`/`err` are silently stubbed (default `true`).
    pub silent_logging: bool,
    /// Accept a DEX file whose header checksum does not match its bytes (`--ignore-checksum`).
    pub ignore_checksum: bool,
    /// Emit the JSON unpack report to standard output (`--json`).
    pub json: bool,
    /// Wildcard class/package noop mocks (`--mock 'io.sentry.**=noop'`).
    pub wildcard_mocks: Vec<String>,
    /// Initial VFS seeds/deletions (`--vfs /path=@host|missing|text`).
    pub vfs_seeds: Vec<(String, Option<Vec<u8>>)>,
    /// Optional Android package name override (`--pkg <name>`).
    pub package_override: Option<String>,
    /// Optional unified single-file JS session script (`--script <file.js>`).
    pub script: Option<PathBuf>,
    /// Print native calls as they happen (`trace` in a scenario file). `None`: when standard error
    /// is a terminal.
    pub trace: Option<bool>,
    /// Trace filters of a scenario file; the ones that name a library select native calls.
    pub trace_include: Vec<String>,
    /// Like `trace_include`, and wins over it.
    pub trace_exclude: Vec<String>,
}

impl UnpackArgs {
    /// The log of the calls native code makes: always kept beside the payloads.
    pub(crate) fn native_log(&self) -> dexrs_plugin::NativeCallLog {
        use std::io::IsTerminal as _;
        dexrs_plugin::NativeCallLog {
            live: self
                .trace
                .unwrap_or_else(|| std::io::stderr().is_terminal()),
            file: Some(self.out_dir.join(crate::commands::native_log::FILE_NAME)),
        }
    }

    /// Creates default unpack options for `path` writing into `out_dir`.
    pub fn new(path: impl Into<PathBuf>, out_dir: impl Into<PathBuf>) -> Self {
        Self {
            path: path.into(),
            out_dir: out_dir.into(),
            app_class: None,
            entry: UnpackEntry::Auto,
            run_on_create: false,
            fuel: DEFAULT_UNPACK_FUEL,
            depth: MAX_DEPTH,
            jdk: JdkChoice::Auto,
            min_sdk: None,
            device: None,
            use_runidbg: false,
            runidbg_path: None,
            mocks: Vec::new(),
            wires: Vec::new(),
            overlays: Vec::new(),
            capture_calls: Vec::new(),
            http_mocks: Vec::new(),
            silent_logging: true,
            ignore_checksum: false,
            json: false,
            wildcard_mocks: Vec::new(),
            vfs_seeds: Vec::new(),
            package_override: None,
            script: None,
            trace: None,
            trace_include: Vec::new(),
            trace_exclude: Vec::new(),
        }
    }
}

/// Summary statistics for one recovered DEX file parsed via [`dexrs_format::Dex::open`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecoveredDexSummary {
    /// 0-based index within the captured artifacts list.
    pub index: usize,
    /// Artifact category (`dynamic_dex`, `vfs_file`, etc.).
    pub kind: EvalArtifactKind,
    /// Virtual path or sandbox artifact label.
    pub path: Box<str>,
    /// On-disk path written inside `-o <dir>`.
    pub dumped_path: PathBuf,
    /// Raw byte length of the recovered DEX payload.
    pub size: usize,
    /// Lowercase hex SHA-256 digest of the raw DEX bytes.
    pub sha256: String,
    /// Parsed DEX version string (e.g. `"035"`).
    pub dex_version: String,
    /// Number of class definitions in the recovered DEX.
    pub class_count: u32,
    /// Number of method IDs in the recovered DEX.
    pub method_count: u32,
    /// Number of string IDs in the recovered DEX.
    pub string_count: u32,
    /// Number of methods whose bodies were hollowed by a packer (`docs/DECOMPILE.md` §11).
    pub hollowed_method_count: u64,
}

/// Summary returned by [`unpack`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnpackSummary {
    /// Manifest package name, if discovered.
    pub package_name: Option<String>,
    /// Resolved DEX descriptor of the executed `Application` / factory class.
    pub application_class: String,
    /// Resolved DEX descriptor of `<application android:appComponentFactory>`, if discovered.
    pub app_component_factory: Option<String>,
    /// DEX method descriptors executed during unpacking (e.g. `attachBaseContext`, `onCreate`).
    pub entry_methods: Vec<String>,
    /// Final execution status of the unpack run.
    pub status: EvalStatus,
    /// Exception class if the final executed lifecycle method threw.
    pub threw_class: Option<Box<str>>,
    /// Exception message if the final executed lifecycle method threw.
    pub threw_message: Option<Box<str>>,
    /// Refusal reason if the final executed lifecycle method refused.
    pub refusal: Option<Box<str>>,
    /// Per lifecycle method outcome (an early refusal is otherwise masked by a later phase).
    pub phases: Vec<UnpackPhase>,
    /// Cumulative fuel consumed across executed lifecycle methods.
    pub fuel_used: u64,
    /// Valid DEX files parsed from the recovered artifacts.
    pub recovered_dexes: Vec<RecoveredDexSummary>,
    /// All binary artifacts captured and dumped to disk.
    pub artifacts: Vec<EvalArtifact>,
    /// On-disk paths corresponding 1:1 with `artifacts`.
    pub dumped_paths: Vec<PathBuf>,
    /// All runtime events captured during unpacking (HTTP, DNS, socket, exec, call captures).
    pub events: Vec<EvalCapturedEvent>,
    /// Deduplicated missing-environment diagnostics encountered during unpacking.
    pub missing_env: Vec<EvalMissingEnv>,
    /// Captured stdout emitted by `--script <file.js>`, if any.
    pub script_stdout: Option<String>,
    /// Path to the atomically written `<dir>/unpack-report.json`.
    pub report_path: PathBuf,
}

impl UnpackSummary {
    /// Returns the error `dexrs unpack` should fail with when no DEX payload was recovered.
    #[must_use]
    pub fn first_error(&self) -> Option<Error> {
        if !self.recovered_dexes.is_empty() {
            return None;
        }
        let msg = match self.status {
            EvalStatus::Refused => format!(
                "unpack refused with no recovered DEX files: {}",
                self.refusal.as_deref().unwrap_or("refused")
            ),
            EvalStatus::Threw => {
                let cls = self.threw_class.as_deref().unwrap_or("<unknown>");
                match self.threw_message.as_deref() {
                    Some(m) => format!("unpack threw {cls}: {m} with no recovered DEX files"),
                    None => format!("unpack threw {cls} with no recovered DEX files"),
                }
            }
            EvalStatus::Void | EvalStatus::Returned => "unpack recovered no DEX files".to_owned(),
        };
        Some(Error::Unpack(msg))
    }
}

/// Severity rank of an [`EvalStatus`] for worst-phase aggregation (`Refused` > `Threw` > `Returned` > `Void`).
#[cfg(any(feature = "vm", test))]
const fn status_severity(status: EvalStatus) -> u8 {
    match status {
        EvalStatus::Void => 0,
        EvalStatus::Returned => 1,
        EvalStatus::Threw => 2,
        EvalStatus::Refused => 3,
    }
}

/// Aggregate outcome of one or more unpack phases, keeping the worst status
/// (`Refused` > `Threw` > `Returned` > `Void`, ties keeping the first phase).
#[cfg(any(feature = "vm", test))]
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct PhaseOutcome {
    pub(crate) status: EvalStatus,
    pub(crate) threw_class: Option<Box<str>>,
    pub(crate) threw_message: Option<Box<str>>,
    pub(crate) refusal: Option<Box<str>>,
}

#[cfg(any(feature = "vm", test))]
impl Default for PhaseOutcome {
    fn default() -> Self {
        Self {
            status: EvalStatus::Void,
            threw_class: None,
            threw_message: None,
            refusal: None,
        }
    }
}

#[cfg(any(feature = "vm", test))]
impl PhaseOutcome {
    /// Folds `other` into `self`, replacing `self` only when `other.status` is strictly worse.
    pub(crate) fn merge(&mut self, other: Self) {
        if status_severity(other.status) > status_severity(self.status) {
            *self = other;
        }
    }
}

/// Runs `dexrs unpack`, dumping recovered stage-2 artifacts and `<dir>/unpack-report.json`, and
/// writes either a crisp terminal summary or JSON (`--json`) to `out`.
///
/// # Errors
///
/// Returns [`Error::Usage`] when the `vm` feature is disabled or when no unpackable `Application`
/// entry class/method can be discovered; returns [`Error::Open`], [`Error::ChecksumMismatch`],
/// [`Error::ClassNotFound`], [`Error::ClassSetInput`], or [`Error::Io`] on input/output failures.
#[cfg(feature = "vm")]
pub fn unpack(args: &UnpackArgs, out: &mut dyn Write) -> Result<UnpackSummary> {
    use dexrs_container::Artifact;
    use dexrs_plugin::{EvalApkContext, EvalOptions, EvalRequest, JdkSession, WireValue};

    use crate::commands::eval::{
        ArtifactApkContext, DEFAULT_SANDBOX_MIN_SDK, LazyJdkSession, atomic_write_in_dir,
        build_sandbox_policy, build_sandbox_program, cached_embedded_framework,
        convert_missing_env, dump_artifacts_to_dir, ensure_symlink_safe_dump_dir, load_overlays,
        merge_artifacts, merge_events, merge_missing_env, normalize_class_descriptor,
    };
    use crate::jdkhelper::{ApiRange, CLASS_SET_API};

    let set = cached_embedded_framework().map_err(|reason| Error::ClassSetInput {
        input: "the embedded framework class set".to_owned(),
        reason,
    })?;
    let artifact = Artifact::open(&args.path)?;
    let entries = artifact.dex_entries()?;
    let apk_ctx = ArtifactApkContext::new(&artifact);
    let manifest_info = extract_manifest_app_info(&artifact);

    let effective_min_sdk = args
        .min_sdk
        .or(manifest_info.min_sdk)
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

    let app_component_factory_desc = manifest_info
        .app_component_factory
        .as_deref()
        .and_then(|name| normalize_class_descriptor(name, "appComponentFactory").ok());

    if args.use_runidbg || args.runidbg_path.is_some() || args.script.is_some() {
        // The native call log is written there while the app runs.
        ensure_symlink_safe_dump_dir(&args.out_dir)?;
    }

    let (
        app_class_desc,
        entry_methods,
        phases,
        last_status,
        last_threw_class,
        last_threw_message,
        last_refusal,
        total_fuel,
        acc_artifacts,
        acc_events,
        missing_env,
        script_stdout,
    ) = if let Some(script_path) = args.script.as_deref() {
        #[cfg(unix)]
        {
            let inputs = crate::commands::script_session::ProgramInputs {
                input_label: args.path.display().to_string(),
                set,
                entries: &entries,
                overlay_dexes: &overlay_dexes,
                ignore_checksum: args.ignore_checksum,
            };
            let outcome = crate::commands::script_session::run_unpack_script_session(
                args,
                script_path,
                &inputs,
                &apk_ctx,
                effective_min_sdk,
                manifest_info.application_name.as_deref(),
                app_component_factory_desc.as_deref(),
            )?;
            let stdout_opt = if outcome.script_stdout.is_empty() {
                None
            } else {
                Some(outcome.script_stdout)
            };
            (
                outcome.application_class,
                outcome.entry_methods,
                outcome.phases,
                outcome.status,
                outcome.threw_class,
                outcome.threw_message,
                outcome.refusal,
                outcome.fuel_used,
                outcome.artifacts,
                outcome.events,
                outcome.missing_env,
                stdout_opt,
            )
        }
        #[cfg(not(unix))]
        {
            let _ = script_path;
            return Err(Error::Usage(
                "`dexrs unpack --script` requires a Unix platform (POSIX FIFOs)".to_owned(),
            ));
        }
    } else {
        let program = build_sandbox_program(
            &args.path.display().to_string(),
            set,
            &entries,
            &overlay_dexes,
            "",
            &[],
            false,
            args.ignore_checksum,
        )?;

        let app_class_desc = resolve_unpack_app_class(
            &program,
            args.app_class.as_deref(),
            manifest_info.application_name.as_deref(),
            app_component_factory_desc.as_deref(),
        )?;

        let attach_mid = find_method_in_hierarchy(
            &program,
            &app_class_desc,
            "attachBaseContext",
            "(Landroid/content/Context;)V",
        );
        let on_create_mid = find_method_in_hierarchy(&program, &app_class_desc, "onCreate", "()V");
        let instantiate_cl_mid = find_method_in_hierarchy(
            &program,
            &app_class_desc,
            "instantiateClassLoader",
            "(Ljava/lang/ClassLoader;Landroid/content/pm/ApplicationInfo;)Ljava/lang/ClassLoader;",
        );

        if attach_mid.is_none() && on_create_mid.is_none() && instantiate_cl_mid.is_none() {
            return Err(Error::Usage(format!(
                "class `{app_class_desc}` defines neither `attachBaseContext(Landroid/content/Context;)V` \
                 nor `onCreate()V`; pass `--app-class <Lpkg/App;>` to select another class"
            )));
        }

        let eval_opts = EvalOptions {
            min_sdk: Some(effective_min_sdk),
            silent_logging: args.silent_logging,
            wires: args.wires.clone(),
            overlays: Vec::new(),
            target_method_override: None,
            device: args.device.clone(),
            use_runidbg: args.use_runidbg,
            runidbg_path: args.runidbg_path.clone(),
            setup_calls: Vec::new(),
            trace_limit: Some(crate::commands::eval::DEFAULT_TRACE_LIMIT),
            trace_program_only: false,
            trace_include: args.trace_include.clone(),
            trace_exclude: args.trace_exclude.clone(),
            native_log: args.native_log(),
            capture_calls: args.capture_calls.clone(),
            http_mocks: args.http_mocks.clone(),
            wildcard_mocks: args.wildcard_mocks.clone(),
            vfs_seeds: args.vfs_seeds.clone(),
            package_override: args.package_override.clone(),
            session_mocks: Vec::new(),
        };
        let (policy, device) =
            build_sandbox_policy(&eval_opts, effective_min_sdk).map_err(Error::Usage)?;

        let use_jdk = args.jdk != JdkChoice::Off;
        let api = ApiRange {
            min: effective_min_sdk,
            max: CLASS_SET_API.max(effective_min_sdk),
        };
        let lazy_session = LazyJdkSession::new(args.jdk.clone(), api, args.json);
        let session: Option<&dyn JdkSession> = use_jdk.then_some(&lazy_session as &dyn JdkSession);

        let initial_whiteouts: Vec<String> = args
            .vfs_seeds
            .iter()
            .filter(|(_, content)| content.is_none())
            .map(|(p, _)| p.clone())
            .collect();
        let runidbg_host = if args.use_runidbg || args.runidbg_path.is_some() {
            Some(crate::commands::runidbg::RunidbgHost::new(
                crate::commands::runidbg::RunidbgBridge::spawn_with_pkg_and_whiteouts(
                    args.runidbg_path.as_deref(),
                    Some(&apk_ctx),
                    device,
                    args.package_override.as_deref(),
                    &initial_whiteouts,
                    &crate::commands::native_log::NativeLog::from_options(&eval_opts),
                )
                .map_err(Error::Usage)?,
            ))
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

        let lift = |m: dexrs_model::MethodId, fuel: &mut dexrs_ir::Fuel| {
            dexrs_lift::lift_method(&program, m, fuel).ok()
        };
        let mut sb_session =
            dexrs_vm::SandboxSession::new(&program, &lift, session, Some(&apk_ctx), policy);
        if let Some(host) = &runidbg_host {
            sb_session = host.attach(sb_session);
        }

        let fuel_budget = args.fuel;
        let max_depth = args.depth.clamp(1, MAX_DEPTH);

        let mut entry_methods: Vec<String> = Vec::new();
        let mut acc_missing_env: Vec<dexrs_vm::MissingEnv> = Vec::new();
        let mut acc_artifacts: Vec<EvalArtifact> = Vec::new();
        let mut acc_events: Vec<EvalCapturedEvent> = Vec::new();
        let mut total_fuel: u64 = 0;
        let mut worst = PhaseOutcome::default();
        let mut phases: Vec<UnpackPhase> = Vec::new();

        {
            let mut run_phase = |mid: dexrs_model::MethodId,
                                 call_args: Vec<WireValue>,
                                 construct: &[(usize, String)]|
             -> bool {
                let desc = program.symbols().method_descriptor(mid);
                entry_methods.push(desc.clone());
                let req = EvalRequest {
                    method: mid,
                    args: call_args,
                    mocks: args.mocks.clone(),
                    max_fuel: fuel_budget,
                    max_depth,
                    use_jdk_helper: use_jdk,
                    trace_calls: false,
                    caller: None,
                };
                let report = sb_session.call_with_constructed_args(&req, construct);
                total_fuel = total_fuel.saturating_add(report.response.fuel_used);
                phases.push(UnpackPhase {
                    method: desc,
                    status: report.response.status,
                    threw_class: report.response.threw_class.clone(),
                    threw_message: report.response.threw_message.clone(),
                    refusal: report.response.refusal.clone(),
                    stack_trace: report.response.stack_trace.clone(),
                    fuel_used: report.response.fuel_used,
                });
                worst.merge(PhaseOutcome {
                    status: report.response.status,
                    threw_class: report.response.threw_class,
                    threw_message: report.response.threw_message,
                    refusal: report.response.refusal,
                });
                merge_missing_env(&mut acc_missing_env, report.missing_env);
                let phase_has_dex = report.artifacts.iter().any(artifact_is_dex);
                merge_artifacts(&mut acc_artifacts, report.artifacts);
                merge_events(&mut acc_events, report.events);
                phase_has_dex
            };

            let mut recovered_dex = false;
            if let Some(mid) = attach_mid {
                recovered_dex |= run_phase(
                    mid,
                    vec![
                        WireValue::Null(app_class_desc.as_str().into()),
                        WireValue::Null("Landroid/content/Context;".into()),
                    ],
                    &[
                        (0, format!("save_new:app:{app_class_desc}")),
                        (1, "Landroid/content/Context;".to_owned()),
                    ],
                );
                // Android installs content providers after `attachBaseContext` and before
                // `Application.onCreate`.
                recovered_dex |=
                    run_declared_providers(&program, &manifest_info, |mid, args_vec, construct| {
                        run_phase(mid, args_vec, construct)
                    });
                if args.run_on_create {
                    if let Some(oc_mid) = on_create_mid {
                        recovered_dex |= run_phase(
                            oc_mid,
                            vec![WireValue::Null(app_class_desc.as_str().into())],
                            &[(0, "reuse:app".to_owned())],
                        );
                    }
                }
            } else if let Some(oc_mid) = on_create_mid {
                recovered_dex |=
                    run_declared_providers(&program, &manifest_info, |mid, args_vec, construct| {
                        run_phase(mid, args_vec, construct)
                    });
                recovered_dex |= run_phase(
                    oc_mid,
                    vec![WireValue::Null(app_class_desc.as_str().into())],
                    &[(0, app_class_desc.clone())],
                );
            } else if let Some(cl_mid) = instantiate_cl_mid {
                recovered_dex |= run_phase(
                    cl_mid,
                    vec![
                        WireValue::Null(app_class_desc.as_str().into()),
                        WireValue::Null("Ljava/lang/ClassLoader;".into()),
                        WireValue::Null("Landroid/content/pm/ApplicationInfo;".into()),
                    ],
                    &[(0, app_class_desc.clone())],
                );
            }

            // `--entry`: payloads loaded from a launcher Activity, a ContentProvider or a Service
            // instead of from the Application. Only attempted while nothing has been recovered.
            if args.entry != UnpackEntry::Application && !recovered_dex {
                for (kind, component_desc) in entry_component_candidates(args.entry, &manifest_info)
                {
                    if recovered_dex {
                        break;
                    }
                    if crate::commands::decompile::find_class(&program, &component_desc).is_none() {
                        continue;
                    }
                    let mut constructed = false;
                    if matches!(kind, "activity" | "service") {
                        if let Some(mid) = find_method_in_hierarchy(
                            &program,
                            &component_desc,
                            "attachBaseContext",
                            "(Landroid/content/Context;)V",
                        ) {
                            recovered_dex |= run_phase(
                                mid,
                                vec![
                                    WireValue::Null(component_desc.as_str().into()),
                                    WireValue::Null("Landroid/content/Context;".into()),
                                ],
                                &[
                                    (0, format!("save_new:comp:{component_desc}")),
                                    (1, "Landroid/content/Context;".to_owned()),
                                ],
                            );
                            constructed = true;
                        }
                    }
                    // The component lifecycle entry point, when the class defines one.
                    let lifecycle = match kind {
                        "activity" => ("onCreate", "(Landroid/os/Bundle;)V"),
                        "provider" => ("onCreate", "()Z"),
                        _ => ("onCreate", "()V"),
                    };
                    let receiver_slot = if constructed {
                        (0, "reuse:comp".to_owned())
                    } else {
                        (0, format!("save_new:comp:{component_desc}"))
                    };
                    if let Some(mid) = find_method_in_hierarchy(
                        &program,
                        &component_desc,
                        lifecycle.0,
                        lifecycle.1,
                    ) {
                        let call_args = match kind {
                            "activity" => vec![
                                WireValue::Null(component_desc.as_str().into()),
                                WireValue::Null("Landroid/os/Bundle;".into()),
                            ],
                            _ => vec![WireValue::Null(component_desc.as_str().into())],
                        };
                        recovered_dex |= run_phase(mid, call_args, &[receiver_slot]);
                    } else if let Some(mid) =
                        find_method_in_hierarchy(&program, &component_desc, "<init>", "()V")
                    {
                        // No declared lifecycle entry point: constructing the class still runs
                        // its constructor and static initialiser where such payloads load.
                        recovered_dex |= run_phase(
                            mid,
                            vec![WireValue::Null(component_desc.as_str().into())],
                            &[(0, format!("save_new:comp:{component_desc}"))],
                        );
                    }
                }
            }
        }

        drop(sb_session);
        if let Some(bridge) = &runidbg_host {
            merge_missing_env(&mut acc_missing_env, bridge.take_diagnostics());
            merge_artifacts(&mut acc_artifacts, bridge.take_artifacts());
            merge_events(&mut acc_events, bridge.take_events());
        }

        (
            app_class_desc,
            entry_methods,
            phases,
            worst.status,
            worst.threw_class,
            worst.threw_message,
            worst.refusal,
            total_fuel,
            acc_artifacts,
            acc_events,
            convert_missing_env(acc_missing_env),
            None,
        )
    };

    ensure_symlink_safe_dump_dir(&args.out_dir)?;
    let dumped_paths = if acc_artifacts.is_empty() {
        Vec::new()
    } else {
        dump_artifacts_to_dir(&args.out_dir, &acc_artifacts)?
    };

    let mut recovered_dexes = Vec::new();
    for (idx, artifact_item) in acc_artifacts.iter().enumerate() {
        let is_dex_candidate = artifact_item.kind == EvalArtifactKind::DynamicDex
            || artifact_item.bytes.starts_with(b"dex\n")
            || artifact_item.path.ends_with(".dex");
        if !is_dex_candidate {
            continue;
        }
        if let Ok(dex) = dexrs_format::Dex::open(&artifact_item.bytes) {
            let dumped_path = dumped_paths
                .get(idx)
                .cloned()
                .unwrap_or_else(|| args.out_dir.join(artifact_item.path.as_ref()));
            let hollowed_method_count =
                dexrs_decompile::count_hollowed_dex_methods(&artifact_item.bytes).unwrap_or(0);
            recovered_dexes.push(RecoveredDexSummary {
                index: idx,
                kind: artifact_item.kind,
                path: artifact_item.path.clone(),
                dumped_path,
                size: artifact_item.bytes.len(),
                sha256: sha256_hex(&artifact_item.bytes),
                dex_version: dex.header().version.to_string(),
                class_count: dex.class_defs().len(),
                method_count: dex.method_ids().len(),
                string_count: dex.string_ids().len(),
                hollowed_method_count,
            });
        }
    }

    let report_path = args.out_dir.join("unpack-report.json");
    let summary = UnpackSummary {
        package_name: args
            .package_override
            .clone()
            .or(manifest_info.package_name)
            .or_else(|| apk_ctx.package_name().map(str::to_owned)),
        application_class: app_class_desc,
        app_component_factory: app_component_factory_desc,
        entry_methods,
        status: last_status,
        threw_class: last_threw_class,
        threw_message: last_threw_message,
        refusal: last_refusal,
        phases,
        fuel_used: total_fuel,
        recovered_dexes,
        artifacts: acc_artifacts,
        dumped_paths,
        events: acc_events,
        missing_env,
        script_stdout,
        report_path,
    };

    let report_json = unpack_summary_to_json(args, &summary);
    let report_bytes = format!("{}\n", report_json.to_pretty());
    let _ = atomic_write_in_dir(&args.out_dir, "unpack-report.json", report_bytes.as_bytes())?;

    if args.json {
        writeln!(out, "{}", report_json.to_json())?;
    } else {
        write_unpack_human(args, &summary, out)?;
    }

    Ok(summary)
}

/// Stub when compiled without the `vm` feature (`--no-default-features`).
#[cfg(not(feature = "vm"))]
pub fn unpack(_args: &UnpackArgs, _out: &mut dyn Write) -> Result<UnpackSummary> {
    Err(Error::Usage(
        "the `unpack` command requires the `vm` cargo feature".to_owned(),
    ))
}

#[cfg(feature = "vm")]
#[derive(Debug, Default)]
struct ManifestAppInfo {
    package_name: Option<String>,
    application_name: Option<String>,
    app_component_factory: Option<String>,
    min_sdk: Option<u32>,
    /// Descriptor of the manifest's launcher activity (MAIN/LAUNCHER intent filter), if any.
    launcher_activity: Option<String>,
    /// Descriptors of every declared `<activity>` / `<activity-alias>`, in manifest order.
    activity_candidates: Vec<String>,
    /// Descriptors of every declared `<provider>`, in manifest order.
    provider_candidates: Vec<String>,
    /// `android:initOrder` of each declared `<provider>` (aligned with
    /// `provider_candidates`; a provider without the attribute or with a resource
    /// reference is `0`).
    provider_init_orders: Vec<i32>,
    /// Descriptors of every declared `<service>`, in manifest order.
    service_candidates: Vec<String>,
}

#[cfg(feature = "vm")]
impl ManifestAppInfo {
    /// Declared providers in the order Android installs them: highest
    /// `android:initOrder` first, manifest order breaking ties.
    fn ordered_providers(&self) -> Vec<String> {
        let mut providers: Vec<(usize, i32, &str)> = self
            .provider_candidates
            .iter()
            .enumerate()
            .map(|(idx, desc)| {
                (
                    idx,
                    self.provider_init_orders.get(idx).copied().unwrap_or(0),
                    desc.as_str(),
                )
            })
            .collect();
        providers.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
        providers
            .into_iter()
            .map(|(_, _, desc)| desc.to_owned())
            .collect()
    }
}

#[cfg(feature = "vm")]
fn extract_manifest_app_info(artifact: &dexrs_container::Artifact) -> ManifestAppInfo {
    #[cfg(feature = "server")]
    {
        let mut info = ManifestAppInfo::default();
        if let Some(Ok(manifest)) = dexrs_server::parse_manifest_from_artifact(artifact) {
            if !manifest.package.is_empty() {
                info.package_name = Some(manifest.package.to_string());
            }
            info.application_name = manifest.application_name.as_deref().map(str::to_owned);
            info.min_sdk = manifest.min_sdk;
            info.launcher_activity = manifest
                .launcher_activities()
                .first()
                .map(|c| c.descriptor.to_string());
            for component in &manifest.components {
                let desc = component.descriptor.to_string();
                match component.kind {
                    dexrs_server::ManifestComponentKind::Activity
                    | dexrs_server::ManifestComponentKind::ActivityAlias => {
                        info.activity_candidates.push(desc);
                    }
                    dexrs_server::ManifestComponentKind::Provider => {
                        info.provider_candidates.push(desc);
                    }
                    dexrs_server::ManifestComponentKind::Service => {
                        info.service_candidates.push(desc);
                    }
                    dexrs_server::ManifestComponentKind::Receiver => {}
                }
            }
        }
        if let Some(Ok(raw)) = dexrs_server::read_manifest(artifact) {
            if let Ok(xml) = dexrs_server::decode_axml_to_xml(&raw) {
                info.app_component_factory =
                    extract_app_component_factory_from_xml(&xml, info.package_name.as_deref());
                let init_orders =
                    extract_provider_init_orders_from_xml(&xml, info.package_name.as_deref());
                info.provider_init_orders = info
                    .provider_candidates
                    .iter()
                    .map(|desc| init_orders.get(desc).copied().unwrap_or(0))
                    .collect();
            }
        }
        info
    }
    #[cfg(not(feature = "server"))]
    {
        let _ = artifact;
        ManifestAppInfo::default()
    }
}

/// Extracts `android:initOrder` of every `<provider>` declared in decoded
/// `AndroidManifest.xml` text, keyed by the component's type descriptor.
///
/// Only literal integer values are recorded; a resource reference
/// (`@integer/...`) is skipped and treated as `0` by the caller.
#[cfg(any(all(feature = "vm", feature = "server"), test))]
fn extract_provider_init_orders_from_xml(
    xml: &str,
    package: Option<&str>,
) -> std::collections::HashMap<String, i32> {
    let mut out = std::collections::HashMap::new();
    let mut rest = xml;
    while let Some(pos) = rest.find("<provider") {
        let after = match rest.get(pos + "<provider".len()..) {
            Some(after) => after,
            None => break,
        };
        let next = after.as_bytes().first().copied();
        if !matches!(next, Some(b' ' | b'\t' | b'\n' | b'\r' | b'>' | b'/')) {
            rest = after;
            continue;
        }
        let Some(end) = after.find('>') else {
            break;
        };
        let Some(tag_body) = after.get(..end) else {
            break;
        };
        if let (Some(name), Some(order)) = (
            find_xml_attr_value(tag_body, "name"),
            find_xml_attr_value(tag_body, "initOrder"),
        ) {
            let raw_name = name.trim();
            let raw_order = order.trim();
            if !raw_name.is_empty() {
                if let Ok(value) = raw_order.parse::<i32>() {
                    let java = resolve_manifest_class_name(raw_name, package);
                    out.insert(format!("L{};", java.replace('.', "/")), value);
                }
            }
        }
        rest = after.get(end..).unwrap_or_default();
    }
    out
}

/// Extracts `appComponentFactory` from decoded `AndroidManifest.xml` text on `<application ...>`,
/// resolving relative class names (`.Factory` or `Factory`) against `package`.
#[cfg(any(all(feature = "vm", feature = "server"), test))]
fn extract_app_component_factory_from_xml(xml: &str, package: Option<&str>) -> Option<String> {
    let mut rest = xml;
    while let Some(pos) = rest.find("<application") {
        let after = rest.get(pos + "<application".len()..)?;
        let next = after.as_bytes().first().copied();
        if !matches!(next, Some(b' ' | b'\t' | b'\n' | b'\r' | b'>' | b'/')) {
            rest = after;
            continue;
        }
        let end = after.find('>')?;
        let tag_body = after.get(..end)?;
        let raw_val = find_xml_attr_value(tag_body, "appComponentFactory")?;
        let trimmed = raw_val.trim();
        if trimmed.is_empty() {
            return None;
        }
        return Some(resolve_manifest_class_name(trimmed, package));
    }
    None
}

#[cfg(any(all(feature = "vm", feature = "server"), test))]
fn find_xml_attr_value<'a>(tag_body: &'a str, attr_local_name: &str) -> Option<&'a str> {
    let needle = format!("{attr_local_name}=\"");
    let mut search = tag_body;
    while let Some(idx) = search.find(&needle) {
        let prev = idx
            .checked_sub(1)
            .and_then(|p| search.as_bytes().get(p))
            .copied();
        let boundary_ok = matches!(prev, None | Some(b':' | b' ' | b'\t' | b'\n' | b'\r'));
        let val_start = idx + needle.len();
        if boundary_ok {
            let tail = search.get(val_start..)?;
            let close = tail.find('"')?;
            return tail.get(..close);
        }
        search = search.get(val_start..)?;
    }
    None
}

#[cfg(any(all(feature = "vm", feature = "server"), test))]
fn resolve_manifest_class_name(raw: &str, package: Option<&str>) -> String {
    if let Some(pkg) = package.filter(|p| !p.is_empty()) {
        if raw.starts_with('.') {
            return format!("{pkg}{raw}");
        }
        if !raw.contains('.') {
            return format!("{pkg}.{raw}");
        }
    }
    raw.to_owned()
}

#[cfg(feature = "vm")]
pub(crate) fn resolve_unpack_app_class(
    program: &dexrs_model::Program<'_>,
    explicit_override: Option<&str>,
    manifest_application: Option<&str>,
    manifest_factory_desc: Option<&str>,
) -> Result<String> {
    use crate::commands::decompile::find_class;
    use crate::commands::eval::normalize_class_descriptor;

    if let Some(raw) = explicit_override {
        let desc = normalize_class_descriptor(raw, "--app-class")?;
        if find_class(program, &desc).is_none() {
            return Err(Error::ClassNotFound { class: desc });
        }
        return Ok(desc);
    }

    if let Some(app_name) = manifest_application {
        if let Ok(desc) = normalize_class_descriptor(app_name, "manifest application android:name")
        {
            if find_class(program, &desc).is_some() {
                return Ok(desc);
            }
        }
    }

    if let Some(factory_desc) = manifest_factory_desc {
        if find_class(program, factory_desc).is_some() {
            return Ok(factory_desc.to_owned());
        }
    }

    // Fallback: scan program classes for a concrete subclass of `android.app.Application`
    // (useful for DEX-only inputs or builds without the `server` AXML parser).
    let mut app_subclasses: Vec<String> = Vec::new();
    for cd in program.classes() {
        let desc = program.symbols().type_desc(cd.ty);
        if inherits_from_framework_class(program, desc, "Landroid/app/Application;") {
            app_subclasses.push(desc.to_owned());
        }
    }
    if app_subclasses.len() == 1 {
        if let Some(only) = app_subclasses.pop() {
            return Ok(only);
        }
    }
    if !app_subclasses.is_empty() {
        return Err(Error::Usage(format!(
            "multiple Application subclasses found in DEX ({}); specify `--app-class <Lpkg/App;>`",
            app_subclasses.join(", ")
        )));
    }

    Err(Error::Usage(
        "could not discover a custom `Application` subclass from `AndroidManifest.xml` or DEX; \
         specify `--app-class <Lpkg/App;>`"
            .to_owned(),
    ))
}

#[cfg(feature = "vm")]
fn inherits_from_framework_class(
    program: &dexrs_model::Program<'_>,
    class_desc: &str,
    target_super: &str,
) -> bool {
    let syms = program.symbols();
    let mut cur = class_desc.to_owned();
    for _ in 0..32 {
        let Some(cid) = crate::commands::decompile::find_class(program, &cur) else {
            return false;
        };
        let cd = program.class_by_id(cid);
        let Some(sup_ty) = cd.superclass else {
            return false;
        };
        let sup_desc = syms.type_desc(sup_ty);
        if sup_desc == target_super {
            return true;
        }
        sup_desc.clone_into(&mut cur);
    }
    false
}

#[cfg(feature = "vm")]
fn artifact_is_dex(artifact: &EvalArtifact) -> bool {
    artifact.kind == EvalArtifactKind::DynamicDex
        || artifact.kind == EvalArtifactKind::DynamicJar
        || artifact.bytes.starts_with(b"dex\n")
        || artifact.path.ends_with(".dex")
}

/// Ordered component candidates for an [`UnpackEntry`] mode, as `(kind, descriptor)` pairs.
///
/// The launcher activity comes first, then the remaining declared activities, providers and
/// services. `Auto` keeps one candidate per kind; the explicit modes keep up to eight of the one
/// kind (`All`: up to sixty-four across all kinds).
#[cfg(feature = "vm")]
fn entry_component_candidates(
    entry: UnpackEntry,
    info: &ManifestAppInfo,
) -> Vec<(&'static str, String)> {
    let mut out: Vec<(&'static str, String)> = Vec::new();
    let mut activities: Vec<&str> = Vec::new();
    if let Some(launcher) = info.launcher_activity.as_deref() {
        activities.push(launcher);
    }
    for candidate in &info.activity_candidates {
        if !activities.contains(&candidate.as_str()) {
            activities.push(candidate.as_str());
        }
    }
    match entry {
        UnpackEntry::Application => {}
        UnpackEntry::Auto => {
            if let Some(first) = activities.first() {
                out.push(("activity", (*first).to_owned()));
            }
            if let Some(first) = info.ordered_providers().first() {
                out.push(("provider", first.clone()));
            }
            if let Some(first) = info.service_candidates.first() {
                out.push(("service", first.clone()));
            }
        }
        UnpackEntry::Activity => {
            for candidate in activities.into_iter().take(8) {
                out.push(("activity", candidate.to_owned()));
            }
        }
        UnpackEntry::Provider => {
            for candidate in info.ordered_providers().into_iter().take(8) {
                out.push(("provider", candidate));
            }
        }
        UnpackEntry::Service => {
            for candidate in info.service_candidates.iter().take(8) {
                out.push(("service", candidate.clone()));
            }
        }
        UnpackEntry::All => {
            for candidate in activities.into_iter().take(64) {
                out.push(("activity", candidate.to_owned()));
            }
            for candidate in info.ordered_providers().into_iter().take(64) {
                if out.len() >= 64 {
                    break;
                }
                out.push(("provider", candidate));
            }
            for candidate in info.service_candidates.iter().take(64) {
                if out.len() >= 64 {
                    break;
                }
                out.push(("service", candidate.clone()));
            }
        }
    }
    out
}

#[cfg(feature = "vm")]
/// Runs every declared content provider's `onCreate()Z`, highest `android:initOrder`
/// first, as Android's `ActivityThread.installContentProviders` does at startup.
/// Returns whether any phase recovered a DEX artifact.
fn run_declared_providers<F>(
    program: &dexrs_model::Program<'_>,
    info: &ManifestAppInfo,
    mut run_phase: F,
) -> bool
where
    F: FnMut(dexrs_model::MethodId, Vec<dexrs_plugin::WireValue>, &[(usize, String)]) -> bool,
{
    let mut recovered = false;
    for provider_desc in info.ordered_providers() {
        if crate::commands::decompile::find_class(program, &provider_desc).is_none() {
            continue;
        }
        let Some(mid) = find_method_in_hierarchy(program, &provider_desc, "onCreate", "()Z") else {
            continue;
        };
        recovered |= run_phase(
            mid,
            vec![dexrs_plugin::WireValue::Null(provider_desc.as_str().into())],
            &[(0, format!("save_new:prov:{provider_desc}"))],
        );
    }
    recovered
}

#[cfg(feature = "vm")]
pub(crate) fn find_method_in_hierarchy(
    program: &dexrs_model::Program<'_>,
    class_desc: &str,
    method_name: &str,
    proto_desc: &str,
) -> Option<dexrs_model::MethodId> {
    let syms = program.symbols();
    let mut cur = class_desc.to_owned();
    for _ in 0..32 {
        let cid = crate::commands::decompile::find_class(program, &cur)?;
        let cd = program.class_by_id(cid);
        for md in &cd.methods {
            let Some(ms) = syms.get_method(md.id) else {
                continue;
            };
            if syms.get_string(ms.name) == Some(method_name)
                && syms.proto_descriptor(ms.proto) == proto_desc
            {
                return Some(md.id);
            }
        }
        let sup_ty = cd.superclass?;
        syms.type_desc(sup_ty).clone_into(&mut cur);
    }
    None
}

#[cfg(feature = "vm")]
fn sha256_hex(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};

    let digest = Sha256::digest(bytes);
    crate::commands::eval::encode_hex(&digest)
}

#[cfg(feature = "vm")]
fn status_str(status: EvalStatus) -> &'static str {
    match status {
        EvalStatus::Returned => "returned",
        EvalStatus::Void => "void",
        EvalStatus::Threw => "threw",
        EvalStatus::Refused => "refused",
    }
}

#[cfg(feature = "vm")]
fn unpack_summary_to_json(
    args: &UnpackArgs,
    summary: &UnpackSummary,
) -> dexrs_plugin::json::JsonValue {
    use dexrs_plugin::json::JsonValue;

    use crate::commands::eval::{
        MAX_INLINE_ARTIFACTS, MAX_TOTAL_INLINE_ARTIFACT_B64_BYTES, artifact_to_json,
        events_to_json, missing_env_item_to_json,
    };

    let dex_items: Vec<JsonValue> = summary
        .recovered_dexes
        .iter()
        .map(|d| {
            JsonValue::object([
                ("index", JsonValue::Number(d.index.to_string())),
                ("kind", JsonValue::str(d.kind.as_str())),
                ("path", JsonValue::str(&d.path)),
                (
                    "dumped_path",
                    JsonValue::str(&d.dumped_path.to_string_lossy()),
                ),
                ("size", JsonValue::Number(d.size.to_string())),
                ("sha256", JsonValue::str(&d.sha256)),
                ("dex_version", JsonValue::str(&d.dex_version)),
                ("class_count", JsonValue::Number(d.class_count.to_string())),
                (
                    "method_count",
                    JsonValue::Number(d.method_count.to_string()),
                ),
                (
                    "string_count",
                    JsonValue::Number(d.string_count.to_string()),
                ),
                (
                    "hollowed_method_count",
                    JsonValue::Number(d.hollowed_method_count.to_string()),
                ),
            ])
        })
        .collect();

    let mut remaining_inline_bytes = MAX_TOTAL_INLINE_ARTIFACT_B64_BYTES;
    let artifact_items: Vec<JsonValue> = summary
        .artifacts
        .iter()
        .take(MAX_INLINE_ARTIFACTS)
        .enumerate()
        .map(|(idx, art)| {
            let mut obj = artifact_to_json(
                art,
                summary.dumped_paths.get(idx).map(PathBuf::as_path),
                &mut remaining_inline_bytes,
            );
            if let JsonValue::Object(ref mut m) = obj {
                m.push(("sha256".to_owned(), JsonValue::str(&sha256_hex(&art.bytes))));
            }
            obj
        })
        .collect();

    let (event_items, events_truncated) = events_to_json(&summary.events);
    let missing_env_items: Vec<JsonValue> = summary
        .missing_env
        .iter()
        .map(missing_env_item_to_json)
        .collect();

    let mut members = vec![
        (
            "input".to_owned(),
            JsonValue::str(&args.path.to_string_lossy()),
        ),
        (
            "output_dir".to_owned(),
            JsonValue::str(&args.out_dir.to_string_lossy()),
        ),
        (
            "report_path".to_owned(),
            JsonValue::str(&summary.report_path.to_string_lossy()),
        ),
        (
            "package_name".to_owned(),
            summary
                .package_name
                .as_deref()
                .map_or(JsonValue::Null, JsonValue::str),
        ),
        (
            "application_class".to_owned(),
            JsonValue::str(&summary.application_class),
        ),
        (
            "app_component_factory".to_owned(),
            summary
                .app_component_factory
                .as_deref()
                .map_or(JsonValue::Null, JsonValue::str),
        ),
        (
            "entry_methods".to_owned(),
            JsonValue::strs(&summary.entry_methods),
        ),
        ("entry".to_owned(), JsonValue::str(args.entry.as_str())),
        (
            "status".to_owned(),
            JsonValue::str(status_str(summary.status)),
        ),
        (
            "threw_class".to_owned(),
            summary
                .threw_class
                .as_deref()
                .map_or(JsonValue::Null, JsonValue::str),
        ),
        (
            "threw_message".to_owned(),
            summary
                .threw_message
                .as_deref()
                .map_or(JsonValue::Null, JsonValue::str),
        ),
        (
            "refusal".to_owned(),
            summary
                .refusal
                .as_deref()
                .map_or(JsonValue::Null, JsonValue::str),
        ),
        (
            "phases".to_owned(),
            JsonValue::Array(
                summary
                    .phases
                    .iter()
                    .map(|p| {
                        let opt = |v: &Option<Box<str>>| {
                            v.as_deref().map_or(JsonValue::Null, JsonValue::str)
                        };
                        JsonValue::object([
                            ("method", JsonValue::str(&p.method)),
                            ("status", JsonValue::str(status_str(p.status))),
                            ("threw_class", opt(&p.threw_class)),
                            ("threw_message", opt(&p.threw_message)),
                            ("refusal", opt(&p.refusal)),
                            ("stack_trace", JsonValue::strs(&p.stack_trace)),
                            ("fuel_used", JsonValue::Number(p.fuel_used.to_string())),
                        ])
                    })
                    .collect(),
            ),
        ),
        (
            "fuel_used".to_owned(),
            JsonValue::Number(summary.fuel_used.to_string()),
        ),
        (
            "recovered_dex_count".to_owned(),
            JsonValue::Number(summary.recovered_dexes.len().to_string()),
        ),
        ("recovered_dexes".to_owned(), JsonValue::Array(dex_items)),
        (
            "captured_artifacts".to_owned(),
            JsonValue::Array(artifact_items),
        ),
        ("captured_events".to_owned(), JsonValue::Array(event_items)),
        (
            "missing_env".to_owned(),
            JsonValue::Array(missing_env_items),
        ),
    ];
    if summary.artifacts.len() > MAX_INLINE_ARTIFACTS {
        members.push((
            "captured_artifacts_truncated".to_owned(),
            JsonValue::Bool(true),
        ));
    }
    if events_truncated {
        members.push((
            "captured_events_truncated".to_owned(),
            JsonValue::Bool(true),
        ));
    }
    if let Some(ref stdout) = summary.script_stdout {
        members.push(("script_stdout".to_owned(), JsonValue::str(stdout)));
    }
    JsonValue::Object(members)
}

#[cfg(feature = "vm")]
fn write_unpack_human(
    args: &UnpackArgs,
    summary: &UnpackSummary,
    out: &mut dyn Write,
) -> Result<()> {
    use crate::commands::eval::{encode_hex, write_captured_events_human, write_missing_env_human};
    use crate::commands::render::Safe;

    writeln!(out, "apk: {}", Safe(args.path.display()))?;
    if let Some(pkg) = &summary.package_name {
        writeln!(out, "package: {}", Safe(pkg.as_str()))?;
    }
    writeln!(
        out,
        "application: {}",
        Safe(summary.application_class.as_str())
    )?;
    writeln!(out, "entry: {}", args.entry.as_str())?;
    if let Some(factory) = &summary.app_component_factory {
        writeln!(out, "app_component_factory: {}", Safe(factory.as_str()))?;
    }
    writeln!(out, "status: {}", status_str(summary.status))?;
    match summary.status {
        EvalStatus::Threw => {
            let cls = summary.threw_class.as_deref().unwrap_or("<unknown>");
            if let Some(msg) = &summary.threw_message {
                writeln!(out, "threw: {}: {}", Safe(cls), Safe(msg.as_ref()))?;
            } else {
                writeln!(out, "threw: {}", Safe(cls))?;
            }
        }
        EvalStatus::Refused => {
            let reason = summary.refusal.as_deref().unwrap_or("refused");
            writeln!(out, "refusal: {}", Safe(reason))?;
        }
        EvalStatus::Returned | EvalStatus::Void => {}
    }
    for p in &summary.phases {
        let outcome = match p.status {
            EvalStatus::Refused => format!("refused: {}", p.refusal.as_deref().unwrap_or("?")),
            EvalStatus::Threw => format!(
                "threw {}{}",
                p.threw_class.as_deref().unwrap_or("<unknown>"),
                p.threw_message
                    .as_deref()
                    .map(|m| format!(": {m}"))
                    .unwrap_or_default()
            ),
            other => status_str(other).to_owned(),
        };
        writeln!(
            out,
            "phase {} [fuel {}]: {}",
            Safe(p.method.as_str()),
            p.fuel_used,
            Safe(outcome.as_str())
        )?;
        for f in &p.stack_trace {
            writeln!(out, "    at {}", Safe(f.as_ref()))?;
        }
    }

    if summary.recovered_dexes.is_empty() {
        writeln!(out, "recovered_dexes (0): none")?;
    } else {
        writeln!(out, "recovered_dexes ({}):", summary.recovered_dexes.len())?;
        for dex in &summary.recovered_dexes {
            let sha_short = dex.sha256.get(..16).unwrap_or(&dex.sha256);
            if dex.hollowed_method_count > 0 {
                writeln!(
                    out,
                    "  [{:02}] {} ({} bytes, dex v{}, {} classes, {} methods, {} hollowed, sha256={sha_short}..)",
                    dex.index,
                    Safe(dex.dumped_path.display()),
                    dex.size,
                    Safe(dex.dex_version.as_str()),
                    dex.class_count,
                    dex.method_count,
                    dex.hollowed_method_count,
                )?;
            } else {
                writeln!(
                    out,
                    "  [{:02}] {} ({} bytes, dex v{}, {} classes, {} methods, sha256={sha_short}..)",
                    dex.index,
                    Safe(dex.dumped_path.display()),
                    dex.size,
                    Safe(dex.dex_version.as_str()),
                    dex.class_count,
                    dex.method_count,
                )?;
            }
        }
    }

    let non_dex_indices: Vec<usize> = (0..summary.artifacts.len())
        .filter(|i| !summary.recovered_dexes.iter().any(|d| d.index == *i))
        .collect();
    if !non_dex_indices.is_empty() {
        writeln!(out, "captured_artifacts:")?;
        for idx in non_dex_indices {
            if let Some(art) = summary.artifacts.get(idx) {
                let head = art.bytes.get(..16).unwrap_or(&art.bytes);
                let head_hex = encode_hex(head);
                if let Some(dumped) = summary.dumped_paths.get(idx) {
                    writeln!(
                        out,
                        "  [{idx:02}] {} {} ({} bytes, head={head_hex}) -> {}",
                        Safe(art.kind.as_str()),
                        Safe(art.path.as_ref()),
                        art.bytes.len(),
                        Safe(dumped.display()),
                    )?;
                }
            }
        }
    }

    if !summary.events.is_empty() {
        write_captured_events_human(&summary.events, out)?;
    }

    if !summary.missing_env.is_empty() {
        write_missing_env_human(&summary.missing_env, out)?;
    }

    if let Some(ref stdout) = summary.script_stdout {
        if !stdout.is_empty() {
            writeln!(out, "script_stdout:")?;
            for line in stdout.lines() {
                writeln!(out, "  {}", Safe(line))?;
            }
        }
    }

    writeln!(out, "report: {}", Safe(summary.report_path.display()))?;
    let log = args.out_dir.join(crate::commands::native_log::FILE_NAME);
    if std::fs::metadata(&log).is_ok_and(|m| m.len() > 0) {
        writeln!(out, "native calls: {}", Safe(log.display()))?;
    }
    writeln!(out, "fuel_used: {}", summary.fuel_used)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_app_component_factory_from_decoded_manifest_xml() {
        let xml = r#"<?xml version="1.0" encoding="utf-8"?>
<manifest xmlns:android="http://schemas.android.com/apk/res/android" package="com.example.pack">
    <application android:name=".StubApp" android:appComponentFactory=".StubFactory">
        <activity android:name=".MainActivity"/>
    </application>
</manifest>
"#;
        assert_eq!(
            extract_app_component_factory_from_xml(xml, Some("com.example.pack")).as_deref(),
            Some("com.example.pack.StubFactory")
        );

        let xml_fq = r#"<manifest package="com.example.pack"><application android:appComponentFactory="org.packer.Factory"/></manifest>"#;
        assert_eq!(
            extract_app_component_factory_from_xml(xml_fq, Some("com.example.pack")).as_deref(),
            Some("org.packer.Factory")
        );

        let xml_none =
            r#"<manifest package="com.example.pack"><application android:name=".App"/></manifest>"#;
        assert_eq!(
            extract_app_component_factory_from_xml(xml_none, Some("com.example.pack")),
            None
        );
    }

    #[test]
    fn extracts_and_orders_providers_by_init_order() {
        let xml = r#"<manifest package="com.example.pack">
    <application>
        <provider android:name=".PlainProvider" android:authorities="com.example.plain"/>
        <provider android:name="com.google.mlkit.common.internal.MlKitInitProvider" android:initOrder="99"/>
        <provider android:initOrder="-5" android:name="com.example.Early"/>
        <provider android:name="com.google.firebase.provider.FirebaseInitProvider" android:initOrder="100"/>
    </application>
</manifest>"#;
        let orders = extract_provider_init_orders_from_xml(xml, Some("com.example.pack"));
        assert_eq!(orders.get("Lcom/example/pack/PlainProvider;"), None);
        assert_eq!(
            orders.get("Lcom/google/mlkit/common/internal/MlKitInitProvider;"),
            Some(&99)
        );
        assert_eq!(orders.get("Lcom/example/Early;"), Some(&-5));
        assert_eq!(
            orders.get("Lcom/google/firebase/provider/FirebaseInitProvider;"),
            Some(&100)
        );

        #[cfg(feature = "vm")]
        {
            let info = ManifestAppInfo {
                provider_candidates: vec![
                    "Lcom/example/pack/PlainProvider;".to_owned(),
                    "Lcom/google/mlkit/common/internal/MlKitInitProvider;".to_owned(),
                    "Lcom/example/Early;".to_owned(),
                    "Lcom/google/firebase/provider/FirebaseInitProvider;".to_owned(),
                ],
                provider_init_orders: vec![0, 99, -5, 100],
                ..ManifestAppInfo::default()
            };
            assert_eq!(
                info.ordered_providers(),
                vec![
                    "Lcom/google/firebase/provider/FirebaseInitProvider;".to_owned(),
                    "Lcom/google/mlkit/common/internal/MlKitInitProvider;".to_owned(),
                    // Equal initOrder (0): manifest order is kept.
                    "Lcom/example/pack/PlainProvider;".to_owned(),
                    "Lcom/example/Early;".to_owned(),
                ]
            );
            assert_eq!(
                entry_component_candidates(UnpackEntry::Provider, &info)[0].1,
                "Lcom/google/firebase/provider/FirebaseInitProvider;"
            );
        }
    }

    #[test]
    fn unpack_entry_parses_modes_and_orders_component_candidates() {
        assert_eq!(UnpackEntry::parse("auto"), Some(UnpackEntry::Auto));
        assert_eq!(
            UnpackEntry::parse("application"),
            Some(UnpackEntry::Application)
        );
        assert_eq!(UnpackEntry::parse("activity"), Some(UnpackEntry::Activity));
        assert_eq!(UnpackEntry::parse("provider"), Some(UnpackEntry::Provider));
        assert_eq!(UnpackEntry::parse("service"), Some(UnpackEntry::Service));
        assert_eq!(UnpackEntry::parse("all"), Some(UnpackEntry::All));
        assert_eq!(UnpackEntry::parse("bogus"), None);
        assert_eq!(UnpackEntry::Auto.as_str(), "auto");

        #[cfg(feature = "vm")]
        {
            let info = ManifestAppInfo {
                launcher_activity: Some("Lpkg/Launch;".to_owned()),
                activity_candidates: vec!["Lpkg/Other;".to_owned()],
                provider_candidates: vec!["Lpkg/Prov;".to_owned()],
                service_candidates: vec!["Lpkg/Svc;".to_owned()],
                ..ManifestAppInfo::default()
            };
            assert_eq!(
                entry_component_candidates(UnpackEntry::Auto, &info),
                vec![
                    ("activity", "Lpkg/Launch;".to_owned()),
                    ("provider", "Lpkg/Prov;".to_owned()),
                    ("service", "Lpkg/Svc;".to_owned()),
                ]
            );
            let activity = entry_component_candidates(UnpackEntry::Activity, &info);
            assert_eq!(activity.len(), 2);
            assert_eq!(activity[0].0, "activity");
            assert_eq!(activity[0].1, "Lpkg/Launch;");
            assert_eq!(activity[1].1, "Lpkg/Other;");
            assert_eq!(entry_component_candidates(UnpackEntry::All, &info).len(), 4);
            assert!(entry_component_candidates(UnpackEntry::Application, &info).is_empty());
        }
    }

    #[test]
    fn merge_worst_phase_preserves_failure_and_ranks_refused_above_threw() {
        let mut worst = PhaseOutcome::default();
        worst.merge(PhaseOutcome {
            status: EvalStatus::Threw,
            threw_class: Some("Ljava/lang/RuntimeException;".into()),
            threw_message: Some("boom".into()),
            refusal: None,
        });
        // Later void phase must not mask an earlier throw.
        worst.merge(PhaseOutcome::default());
        assert_eq!(worst.status, EvalStatus::Threw);
        assert_eq!(
            worst.threw_class.as_deref(),
            Some("Ljava/lang/RuntimeException;")
        );

        // Refused outranks Threw.
        worst.merge(PhaseOutcome {
            status: EvalStatus::Refused,
            threw_class: None,
            threw_message: None,
            refusal: Some("fuel exhausted".into()),
        });
        assert_eq!(worst.status, EvalStatus::Refused);
        assert_eq!(worst.refusal.as_deref(), Some("fuel exhausted"));
        assert!(worst.threw_class.is_none());

        // Second refusal keeps the first refusal's detail.
        worst.merge(PhaseOutcome {
            status: EvalStatus::Refused,
            threw_class: None,
            threw_message: None,
            refusal: Some("second refusal".into()),
        });
        assert_eq!(worst.refusal.as_deref(), Some("fuel exhausted"));
    }

    #[test]
    fn unpack_summary_first_error_fails_when_nothing_recovered() {
        let base = UnpackSummary {
            package_name: None,
            application_class: "Lpkg/App;".to_owned(),
            app_component_factory: None,
            entry_methods: vec![],
            status: EvalStatus::Void,
            threw_class: None,
            threw_message: None,
            refusal: None,
            phases: vec![],
            fuel_used: 100,
            recovered_dexes: vec![],
            artifacts: vec![],
            dumped_paths: vec![],
            events: vec![],
            missing_env: vec![],
            script_stdout: None,
            report_path: PathBuf::from("unpack-report.json"),
        };
        let err = base.first_error().expect("0 recovered DEXes must fail");
        assert_eq!(err.exit_code(), 1);
        assert!(err.to_string().contains("no DEX files"), "{err}");

        let refused = UnpackSummary {
            status: EvalStatus::Refused,
            refusal: Some("budget: fuel exhausted".into()),
            ..base.clone()
        };
        let err = refused
            .first_error()
            .expect("refused with 0 DEXes must fail");
        assert_eq!(err.exit_code(), 1);
        assert!(err.to_string().contains("fuel exhausted"), "{err}");

        let recovered = UnpackSummary {
            recovered_dexes: vec![RecoveredDexSummary {
                index: 0,
                kind: EvalArtifactKind::DynamicDex,
                path: "in-memory-dex-0.dex".into(),
                dumped_path: PathBuf::from("00_dynamic_dex.dex"),
                size: 112,
                sha256: "00".repeat(32),
                dex_version: "035".to_owned(),
                class_count: 1,
                method_count: 1,
                string_count: 1,
                hollowed_method_count: 0,
            }],
            ..refused
        };
        assert!(recovered.first_error().is_none());
    }
}

/// Outcome of one executed lifecycle method in `dexrs unpack`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnpackPhase {
    /// Method descriptor.
    pub method: String,
    /// Status of this phase.
    pub status: EvalStatus,
    /// Exception class if this phase threw.
    pub threw_class: Option<Box<str>>,
    /// Exception message if this phase threw.
    pub threw_message: Option<Box<str>>,
    /// Refusal (`reason (detail): what; at frame`) if this phase refused.
    pub refusal: Option<Box<str>>,
    /// Java stack (threw) or VM frames the refusal unwound through (refused).
    pub stack_trace: Vec<Box<str>>,
    /// Fuel consumed by this phase.
    pub fuel_used: u64,
}
