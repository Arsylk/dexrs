//! Unified single-file JS session driver (`dexrs eval <apk> --script <solve.js>`).
//!
//! Runs the user script inside an isolated `runidbg-cli` `QuickJS` subprocess while sharing a
//! confined `0700` `tmpfs` rootfs with `dexrs-vm`'s live [`dexrs_vm::SandboxSession`]. The script
//! controls `vfs`, `dex` (mocks, wires, live `SandboxHookHost` hooks, calls, unpack), and
//! `native` (ARM64 `emu.hook.*`, `onLoad`, memory/register inspection) from one file.

#![cfg(all(feature = "vm", unix))]

use dexrs_plugin::limits::limits;
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::{Component, Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

use dexrs_model::{MethodId, Program};
use dexrs_plugin::json::JsonValue;
use dexrs_plugin::{
    EvalApkContext, EvalArtifact, EvalArtifactKind, EvalCallerOverride, EvalCapturedEvent,
    EvalMissingEnv, EvalMock, EvalReport, EvalRequest, EvalResponse, EvalStatus, JdkSession,
    WireArray, WireValue,
};
use dexrs_vm::{
    DeviceProfile, HookAction, HookCall, MemberKey, MethodWire, Reason, Refusal, SandboxHookHost,
    SandboxSession, VmClock,
};

use crate::commands::eval::{
    EvalArgs, LazyJdkSession, MAX_DEPTH, build_sandbox_policy, build_sandbox_program,
    convert_missing_env, merge_artifacts, merge_events, merge_missing_env,
    normalize_class_descriptor, parse_wire_spec,
};
use crate::commands::runidbg::{RunidbgBridge, RunidbgHost, device_profile_to_json};
use crate::commands::unpack::{
    UnpackArgs, UnpackPhase, find_method_in_hierarchy, resolve_unpack_app_class,
};
use crate::commands::vm_config::{ParsedMock, expand_presets, parse_mock_or_wildcard};
use crate::jdkhelper::{ApiRange, CLASS_SET_API, JdkChoice};
use crate::{Error, Result};

/// One registered `dex.hook(...)` matcher shared between the session loop and `ScriptHookHost`.
#[derive(Debug, Clone)]
struct RegisteredDexHook {
    hook_id: usize,
    class: String,
    name: String,
    /// `None` matches any overload of `(class, name)`.
    descriptor: Option<String>,
    has_enter: bool,
    has_leave: bool,
}

impl RegisteredDexHook {
    fn matches(&self, class: &str, name: &str, descriptor: &str) -> bool {
        self.class == class
            && self.name == name
            && self.descriptor.as_deref().is_none_or(|d| d == descriptor)
    }
}

/// Parses a `dex.hook(target, ...)` target string:
/// - `Lcom/foo/Bar;->baz(I)Z`
/// - `Lcom/foo/Bar;->baz` (any overload)
/// - `com.foo.Bar.baz(I)Z`
/// - `com.foo.Bar.baz` (any overload)
fn parse_hook_target(raw: &str) -> std::result::Result<(String, String, Option<String>), String> {
    let t = raw.trim();
    if let Some((cls_part, rest)) = t.split_once("->") {
        let cls = normalize_class_descriptor(cls_part, "dex.hook").map_err(|e| e.to_string())?;
        if let Some(paren) = rest.find('(') {
            let name = &rest[..paren];
            let desc = &rest[paren..];
            if name.is_empty() || !desc.contains(')') {
                return Err(format!("malformed dex.hook target `{raw}`"));
            }
            return Ok((cls, name.to_owned(), Some(desc.to_owned())));
        }
        if rest.is_empty() {
            return Err(format!(
                "malformed dex.hook target `{raw}`: missing method name"
            ));
        }
        return Ok((cls, rest.to_owned(), None));
    }

    // Dotted form: `com.foo.Bar.baz(I)Z` or `com.foo.Bar.baz`
    let (prefix, desc_opt) = if let Some(paren) = t.find('(') {
        let d = &t[paren..];
        if !d.contains(')') {
            return Err(format!("malformed dex.hook target `{raw}`"));
        }
        (&t[..paren], Some(d.to_owned()))
    } else {
        (t, None)
    };
    let Some((cls_dotted, name)) = prefix.rsplit_once('.') else {
        return Err(format!(
            "invalid dex.hook target `{raw}`: expected `Lcls;->name[(desc)]` or `pkg.Cls.name[(desc)]`"
        ));
    };
    if cls_dotted.is_empty() || name.is_empty() {
        return Err(format!("invalid dex.hook target `{raw}`"));
    }
    let cls = normalize_class_descriptor(cls_dotted, "dex.hook").map_err(|e| e.to_string())?;
    Ok((cls, name.to_owned(), desc_opt))
}

/// Stateless-FIFO `SandboxHookHost` that forwards matching Java calls to JS `dex.hook` callbacks
/// without borrowing `RunidbgBridge` (avoiding any `RefCell` overlap during nested `jni_callback`).
struct ScriptHookHost {
    req_fifo: PathBuf,
    resp_fifo: PathBuf,
    hooks: Rc<RefCell<Vec<RegisteredDexHook>>>,
    obj_handles: Rc<RefCell<BTreeMap<u32, WireValue>>>,
    cached_context: Rc<RefCell<Option<WireValue>>>,
    clock: VmClock,
}

impl ScriptHookHost {
    fn decode_hook_return(&self, val: &JsonValue, ret_ty: &str) -> Option<WireValue> {
        let tag = val.get("t").and_then(JsonValue::as_string)?;
        if tag == "context" {
            return self.cached_context.borrow().clone();
        }
        if tag == "object" {
            if let Some(bid) = val
                .get("bridge_id")
                .and_then(JsonValue::as_u64)
                .and_then(|n| u32::try_from(n).ok())
            {
                if let Some(existing) = self.obj_handles.borrow().get(&bid).cloned() {
                    return Some(existing);
                }
            }
        }
        stateless_json_to_wire(val, Some(ret_ty))
    }
    fn find_hook(&self, class: &str, name: &str, descriptor: &str, enter: bool) -> Option<usize> {
        let hooks = self.hooks.borrow();
        hooks
            .iter()
            .rev()
            .find(|h| {
                (if enter { h.has_enter } else { h.has_leave })
                    && h.matches(class, name, descriptor)
            })
            .map(|h| h.hook_id)
    }

    fn send_hook_event(
        &self,
        hook_id: usize,
        phase: &str,
        call: &HookCall,
        retval: Option<&WireValue>,
    ) -> std::result::Result<JsonValue, Refusal> {
        let args_json = JsonValue::Array(call.args.iter().map(stateless_wire_to_json).collect());
        let ret_json = match retval {
            Some(v) => stateless_wire_to_json(v),
            None => JsonValue::object([("t", JsonValue::str("void"))]),
        };
        let req = JsonValue::object([
            ("op", JsonValue::str("dex_hook")),
            ("hook_id", JsonValue::int(hook_id as i64)),
            ("phase", JsonValue::str(phase)),
            ("class", JsonValue::str(&call.class)),
            ("name", JsonValue::str(&call.name)),
            ("sig", JsonValue::str(&call.descriptor)),
            ("is_static", JsonValue::Bool(call.is_static)),
            ("args", args_json),
            ("retval", ret_json),
        ]);
        RunidbgBridge::raw_fifo_roundtrip(
            &self.req_fifo,
            &self.resp_fifo,
            &req,
            &self.clock,
            Duration::from_millis(limits().hook_timeout_ms),
        )
        .map_err(|e| Refusal::new(Reason::Unmodelled, "dex.hook RPC failed").with_message(e))
    }
}

impl SandboxHookHost for ScriptHookHost {
    fn wants_call(&self, class: &str, name: &str, descriptor: &str) -> bool {
        self.find_hook(class, name, descriptor, true).is_some()
    }

    fn wants_after_call(&self, class: &str, name: &str, descriptor: &str) -> bool {
        self.find_hook(class, name, descriptor, false).is_some()
    }

    fn on_call(&mut self, call: &HookCall) -> std::result::Result<HookAction, Refusal> {
        let Some(hook_id) = self.find_hook(&call.class, &call.name, &call.descriptor, true) else {
            return Ok(HookAction::Proceed);
        };
        let reply = self.send_hook_event(hook_id, "enter", call, None)?;
        let action = reply
            .get("action")
            .and_then(JsonValue::as_string)
            .unwrap_or_else(|| "proceed".to_owned());
        match action.as_str() {
            "throw" => {
                let raw_cls = reply
                    .get("class")
                    .and_then(JsonValue::as_string)
                    .unwrap_or_else(|| "Ljava/lang/RuntimeException;".to_owned());
                let cls = normalize_class_descriptor(&raw_cls, "dex.hook throw")
                    .unwrap_or_else(|_| "Ljava/lang/RuntimeException;".to_owned());
                let message = reply.get("message").and_then(JsonValue::as_string);
                Ok(HookAction::Throw {
                    class: cls,
                    message,
                })
            }
            "return" => {
                let ret_ty = call.descriptor.rsplit_once(')').map_or("V", |(_, r)| r);
                if ret_ty == "V" {
                    return Ok(HookAction::Return(None));
                }
                let val = reply
                    .get("value")
                    .and_then(|v| self.decode_hook_return(v, ret_ty));
                Ok(HookAction::Return(val))
            }
            _ => Ok(HookAction::Proceed),
        }
    }

    fn after_call(
        &mut self,
        call: &HookCall,
        result: Option<WireValue>,
    ) -> std::result::Result<Option<WireValue>, Refusal> {
        let Some(hook_id) = self.find_hook(&call.class, &call.name, &call.descriptor, false) else {
            return Ok(result);
        };
        let reply = self.send_hook_event(hook_id, "leave", call, result.as_ref())?;
        let action = reply
            .get("action")
            .and_then(JsonValue::as_string)
            .unwrap_or_else(|| "proceed".to_owned());
        if action == "return" {
            let ret_ty = call.descriptor.rsplit_once(')').map_or("V", |(_, r)| r);
            if ret_ty == "V" {
                return Ok(None);
            }
            if let Some(val) = reply
                .get("value")
                .and_then(|v| self.decode_hook_return(v, ret_ty))
            {
                return Ok(Some(val));
            }
        }
        Ok(result)
    }
}

/// Result of running `dexrs unpack <apk> -o <dir> --script <file.js>`.
pub(crate) struct UnpackScriptOutcome {
    /// Resolved DEX descriptor of the unpacked `Application` / factory class (if any).
    pub application_class: String,
    /// Executed entry method descriptors.
    pub entry_methods: Vec<String>,
    /// Per-phase lifecycle outcomes.
    pub phases: Vec<UnpackPhase>,
    /// Final execution status.
    pub status: EvalStatus,
    /// Exception class if the final executed phase threw.
    pub threw_class: Option<Box<str>>,
    /// Exception message if the final executed phase threw.
    pub threw_message: Option<Box<str>>,
    /// Refusal or script error message, if any.
    pub refusal: Option<Box<str>>,
    /// Cumulative fuel consumed across script calls & unpack phases.
    pub fuel_used: u64,
    /// Captured DEX/JAR/VFS artifacts (including `runidbg` guest-memory DEX scans).
    pub artifacts: Vec<EvalArtifact>,
    /// Captured runtime events.
    pub events: Vec<EvalCapturedEvent>,
    /// Deduplicated missing-environment diagnostics.
    pub missing_env: Vec<EvalMissingEnv>,
    /// Captured `console.log` stdout from the user script.
    pub script_stdout: String,
}

/// Inputs required to construct (and rebuild on `dex.reloadStage2()`) a [`Program`].
pub(crate) struct ProgramInputs<'a> {
    /// Human label for the primary APK/DEX input (used in error diagnostics).
    pub input_label: String,
    /// Embedded Android framework class set.
    pub set: &'a dexrs_model::classset::ClassSet,
    /// Target DEX entries from the primary artifact.
    pub entries: &'a [dexrs_container::DexEntry<'a>],
    /// Compiled user overlay DEXes (`--overlay` / `--java`).
    pub overlay_dexes: &'a [(String, Vec<u8>)],
    /// Skip DEX Adler-32 checksum validation when `true`.
    pub ignore_checksum: bool,
}

fn build_script_program<'a>(
    inputs: &'a ProgramInputs<'a>,
    stage2: &'a [(String, Vec<u8>)],
) -> Result<Program<'a>> {
    build_sandbox_program(
        &inputs.input_label,
        inputs.set,
        inputs.entries,
        inputs.overlay_dexes,
        "reloaded:",
        stage2,
        true,
        inputs.ignore_checksum,
    )
}

fn extract_dexes_from_bytes(label: &str, bytes: &[u8], out: &mut Vec<(String, Vec<u8>)>) {
    if dexrs_format::Dex::open(bytes).is_ok() {
        out.push((label.to_owned(), bytes.to_vec()));
        return;
    }
    if bytes.starts_with(b"PK") {
        if let Ok(art) = dexrs_container::Artifact::from_bytes(
            label,
            dexrs_container::Bytes::from(bytes.to_vec()),
        ) {
            if let Ok(entries) = art.dex_entries() {
                for entry in entries {
                    let raw = entry.bytes();
                    if dexrs_format::Dex::open(raw).is_ok() {
                        out.push((format!("{label}!{entry}"), raw.to_vec()));
                    }
                }
            }
        }
    }
}

fn safe_read_rootfs_file(rootfs: &Path, guest_path: &str) -> Option<Vec<u8>> {
    let trimmed = guest_path.trim();
    if trimmed.is_empty() || !trimmed.starts_with('/') {
        return None;
    }
    let canonical = trimmed
        .strip_prefix("/data/data/")
        .map_or_else(|| trimmed.to_owned(), |rest| format!("/data/user/0/{rest}"));
    let mut host = rootfs.to_path_buf();
    let mut pushed = false;
    for comp in Path::new(&canonical).components() {
        match comp {
            Component::RootDir | Component::CurDir => {}
            Component::Normal(part) => {
                host.push(part);
                pushed = true;
            }
            Component::ParentDir | Component::Prefix(_) => return None,
        }
    }
    if !pushed {
        return None;
    }
    let meta = std::fs::symlink_metadata(&host).ok()?;
    if !meta.file_type().is_file() || meta.len() > limits().overlay_bytes as u64 {
        return None;
    }
    std::fs::read(&host).ok()
}

struct ScriptRunConfig<'a> {
    eval_opts: dexrs_plugin::EvalOptions,
    mocks: &'a [EvalMock],
    fuel: u64,
    depth: usize,
    jdk: &'a JdkChoice,
    trace: bool,
    caller: Option<&'a EvalCallerOverride>,
    json: bool,
    runidbg_path: Option<&'a Path>,
    package_override: Option<&'a str>,
    explicit_app_class: Option<&'a str>,
    manifest_application: Option<&'a str>,
    manifest_factory_desc: Option<&'a str>,
    auto_unpack: Option<(Option<&'a str>, bool)>,
}

struct ScriptCoreOutput {
    script_ok: bool,
    script_status: EvalStatus,
    script_value: Option<WireValue>,
    script_refusal: Option<Box<str>>,
    default_app_class: Option<String>,
    unpack_app_class: Option<String>,
    entry_methods: Vec<String>,
    phases: Vec<UnpackPhase>,
    last_phase_status: Option<EvalStatus>,
    last_threw_class: Option<Box<str>>,
    last_threw_message: Option<Box<str>>,
    last_phase_refusal: Option<Box<str>>,
    total_fuel: u64,
    missing_env: Vec<EvalMissingEnv>,
    artifacts: Vec<EvalArtifact>,
    events: Vec<EvalCapturedEvent>,
    script_stdout: String,
}

/// Runs a unified `--script <file.js>` session over `inputs`, returning `(EvalReport, script_stdout)`.
pub(crate) fn run_script_session(
    args: &EvalArgs,
    script_path: &Path,
    inputs: &ProgramInputs<'_>,
    apk_ctx: &dyn EvalApkContext,
    effective_min_sdk: u32,
) -> Result<(EvalReport, String)> {
    let eval_opts = dexrs_plugin::EvalOptions {
        min_sdk: Some(effective_min_sdk),
        silent_logging: args.silent_logging,
        wires: args.wires.clone(),
        overlays: Vec::new(),
        target_method_override: None,
        device: args.device.clone(),
        use_runidbg: true,
        runidbg_path: args.runidbg_path.clone(),
        setup_calls: Vec::new(),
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
    let cfg = ScriptRunConfig {
        eval_opts,
        mocks: &args.mocks,
        fuel: args.fuel,
        depth: args.depth,
        jdk: &args.jdk,
        trace: args.trace,
        caller: args.caller.as_ref(),
        json: args.json,
        runidbg_path: args.runidbg_path.as_deref(),
        package_override: args.package_override.as_deref(),
        explicit_app_class: None,
        manifest_application: None,
        manifest_factory_desc: None,
        auto_unpack: None,
    };
    let out = run_script_core(&cfg, script_path, inputs, apk_ctx, effective_min_sdk)?;
    let report = EvalReport {
        response: EvalResponse {
            status: out.script_status,
            value: out.script_value,
            threw_class: None,
            threw_message: None,
            refusal: out.script_refusal,
            mutated_statics: Vec::new(),
            stack_trace: Vec::new(),
            trace: Vec::new(),
            fuel_used: out.total_fuel,
        },
        missing_env: out.missing_env,
        artifacts: out.artifacts,
        events: out.events,
    };
    Ok((report, out.script_stdout))
}

/// Runs a unified `--script <file.js>` session for `dexrs unpack`.
///
/// If the user script only installs VFS/Java/native hooks without calling `dex.unpack()`, the
/// unpack lifecycle (`attachBaseContext` / `onCreate` / `instantiateClassLoader`) is automatically
/// executed while all hooks and the `runidbg` process are still live.
#[allow(clippy::too_many_arguments)]
pub(crate) fn run_unpack_script_session(
    args: &UnpackArgs,
    script_path: &Path,
    inputs: &ProgramInputs<'_>,
    apk_ctx: &dyn EvalApkContext,
    effective_min_sdk: u32,
    manifest_application: Option<&str>,
    manifest_factory_desc: Option<&str>,
) -> Result<UnpackScriptOutcome> {
    let eval_opts = dexrs_plugin::EvalOptions {
        min_sdk: Some(effective_min_sdk),
        silent_logging: args.silent_logging,
        wires: args.wires.clone(),
        overlays: Vec::new(),
        target_method_override: None,
        device: args.device.clone(),
        use_runidbg: true,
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
    let cfg = ScriptRunConfig {
        eval_opts,
        mocks: &args.mocks,
        fuel: args.fuel,
        depth: args.depth,
        jdk: &args.jdk,
        trace: false,
        caller: None,
        json: args.json,
        runidbg_path: args.runidbg_path.as_deref(),
        package_override: args.package_override.as_deref(),
        explicit_app_class: args.app_class.as_deref(),
        manifest_application,
        manifest_factory_desc,
        auto_unpack: Some((args.app_class.as_deref(), args.run_on_create)),
    };
    let out = run_script_core(&cfg, script_path, inputs, apk_ctx, effective_min_sdk)?;
    let (status, threw_class, threw_message, refusal) = if !out.script_ok {
        (EvalStatus::Refused, None, None, out.script_refusal)
    } else if let Some(phase_status) = out.last_phase_status {
        (
            phase_status,
            out.last_threw_class,
            out.last_threw_message,
            out.last_phase_refusal,
        )
    } else {
        (out.script_status, None, None, out.script_refusal)
    };
    let application_class = out
        .unpack_app_class
        .or(out.default_app_class)
        .unwrap_or_else(|| "<script>".to_owned());
    Ok(UnpackScriptOutcome {
        application_class,
        entry_methods: out.entry_methods,
        phases: out.phases,
        status,
        threw_class,
        threw_message,
        refusal,
        fuel_used: out.total_fuel,
        artifacts: out.artifacts,
        events: out.events,
        missing_env: out.missing_env,
        script_stdout: out.script_stdout,
    })
}

#[allow(clippy::too_many_lines)]
fn run_script_core(
    cfg: &ScriptRunConfig<'_>,
    script_path: &Path,
    inputs: &ProgramInputs<'_>,
    apk_ctx: &dyn EvalApkContext,
    effective_min_sdk: u32,
) -> Result<ScriptCoreOutput> {
    let user_script = std::fs::read_to_string(script_path).map_err(Error::Io)?;
    let script_dir = script_path.parent().filter(|p| !p.as_os_str().is_empty());

    let (mut policy, device) =
        build_sandbox_policy(&cfg.eval_opts, effective_min_sdk).map_err(Error::Usage)?;
    let initial_whiteouts: Vec<String> = cfg
        .eval_opts
        .vfs_seeds
        .iter()
        .filter(|(_, content)| content.is_none())
        .map(|(p, _)| p.clone())
        .collect();

    let bridge = RunidbgBridge::spawn_script(
        cfg.runidbg_path,
        Some(apk_ctx),
        device,
        cfg.package_override,
        &initial_whiteouts,
        &crate::commands::native_log::NativeLog::from_options(&cfg.eval_opts),
        &user_script,
        script_dir,
        cfg.auto_unpack,
    )
    .map_err(Error::Usage)?;

    let rootfs_dir = bridge.rootfs_dir().map(Path::to_path_buf);
    if let Some(ref root) = rootfs_dir {
        policy.vfs_rw_root = Some(root.clone());
    }
    let req_fifo = bridge.req_fifo_path().to_path_buf();
    let resp_fifo = bridge.resp_fifo_path().to_path_buf();

    let obj_handles_ref = bridge.obj_handles_ref();
    let clock = bridge.clock();
    let cached_context_rc: Rc<RefCell<Option<WireValue>>> = Rc::new(RefCell::new(None));
    let host = RunidbgHost::new(bridge);
    let hooks_rc: Rc<RefCell<Vec<RegisteredDexHook>>> = Rc::new(RefCell::new(Vec::new()));
    let mut hook_host = ScriptHookHost {
        req_fifo,
        resp_fifo,
        hooks: Rc::clone(&hooks_rc),
        obj_handles: obj_handles_ref,
        cached_context: Rc::clone(&cached_context_rc),
        clock,
    };

    let use_jdk = *cfg.jdk != JdkChoice::Off;
    let api = ApiRange {
        min: effective_min_sdk,
        max: CLASS_SET_API.max(effective_min_sdk),
    };
    let lazy_jdk = LazyJdkSession::new(cfg.jdk.clone(), api, cfg.json);
    let jdk_session: Option<&dyn JdkSession> = use_jdk.then_some(&lazy_jdk as &dyn JdkSession);

    let mut active_mocks: Vec<EvalMock> = cfg.mocks.to_vec();
    let mut total_fuel: u64 = 0;
    let mut acc_missing_env: Vec<dexrs_vm::MissingEnv> = Vec::new();
    let mut acc_artifacts: Vec<EvalArtifact> = Vec::new();
    let mut acc_events: Vec<EvalCapturedEvent> = Vec::new();
    let mut default_app_class: Option<String> = None;
    let mut unpack_app_class: Option<String> = None;
    let mut entry_methods: Vec<String> = Vec::new();
    let mut phases: Vec<UnpackPhase> = Vec::new();
    let mut last_phase_status: Option<EvalStatus> = None;
    let mut last_threw_class: Option<Box<str>> = None;
    let mut last_threw_message: Option<Box<str>> = None;
    let mut last_phase_refusal: Option<Box<str>> = None;
    let mut script_ok = false;
    let mut final_status = EvalStatus::Void;
    let mut final_value: Option<WireValue> = None;
    let mut final_refusal: Option<Box<str>> = None;

    let mut stage2_dexes: Vec<(String, Vec<u8>)> = Vec::new();
    let mut first_session = true;
    let mut pending_reload: Option<(usize, usize, Vec<String>, usize)> = None;

    'session: loop {
        let program = match build_script_program(inputs, &stage2_dexes) {
            Ok(p) => p,
            Err(err) => {
                if let Some((_, prev_len, _, _)) = pending_reload.take() {
                    stage2_dexes.truncate(prev_len);
                    let reply = JsonValue::object([
                        ("op", JsonValue::str("dex_reply")),
                        ("ok", JsonValue::Bool(false)),
                        ("error", JsonValue::str(&err.to_string())),
                    ]);
                    host.bridge()
                        .send_script_reply(&reply)
                        .map_err(Error::Usage)?;
                    continue 'session;
                }
                return Err(err);
            }
        };

        if first_session {
            default_app_class = resolve_unpack_app_class(
                &program,
                cfg.explicit_app_class,
                cfg.manifest_application,
                cfg.manifest_factory_desc,
            )
            .ok();
        }

        let session_policy = if first_session {
            first_session = false;
            let p = policy.clone();
            // Initial file seeds are materialized into `rootfs/` on the first session; retain
            // only whiteouts (`None`) so later `dex.reloadStage2()` rebuilds never overwrite files
            // modified in `rootfs/` by the script, Java, or native code.
            policy.vfs_seeds.retain(|_, v| v.is_none());
            p
        } else {
            policy.clone()
        };

        let lift = |m: MethodId, fuel: &mut dexrs_ir::Fuel| {
            dexrs_lift::lift_method(&program, m, fuel).ok()
        };
        let mut sb_session =
            SandboxSession::new(&program, &lift, jdk_session, Some(apk_ctx), session_policy);
        *cached_context_rc.borrow_mut() = sb_session.alloc_context_wire();
        sb_session = host.attach(sb_session).with_hook_host(&mut hook_host);

        if let Some((added, _prev_len, new_classes, new_class_count)) = pending_reload.take() {
            let reply = JsonValue::object([
                ("op", JsonValue::str("dex_reply")),
                ("ok", JsonValue::Bool(true)),
                (
                    "added",
                    JsonValue::int(i64::try_from(added).unwrap_or(i64::MAX)),
                ),
                (
                    "stage2_count",
                    JsonValue::int(i64::try_from(stage2_dexes.len()).unwrap_or(i64::MAX)),
                ),
                (
                    "dex_count",
                    JsonValue::int(i64::try_from(program.dex_count()).unwrap_or(i64::MAX)),
                ),
                (
                    "class_count",
                    JsonValue::int(i64::try_from(program.class_count()).unwrap_or(i64::MAX)),
                ),
                (
                    "new_class_count",
                    JsonValue::int(i64::try_from(new_class_count).unwrap_or(i64::MAX)),
                ),
                (
                    "new_classes",
                    JsonValue::Array(new_classes.iter().map(|c| JsonValue::str(c)).collect()),
                ),
            ]);
            host.bridge()
                .send_script_reply(&reply)
                .map_err(Error::Usage)?;
        }

        let mut reload_request: Option<(Vec<String>, Vec<String>, Option<JsonValue>)> = None;

        loop {
            let msg = host.bridge().read_script_msg().map_err(Error::Usage)?;
            let op = msg
                .get("op")
                .and_then(JsonValue::as_string)
                .unwrap_or_default();

            match op.as_str() {
                "script_done" => {
                    if let Some(dexes) = msg.get("guest_dexes") {
                        host.bridge().ingest_scanned_dexes(dexes);
                    }
                    let ok = msg.get("ok").and_then(JsonValue::as_bool).unwrap_or(false);
                    script_ok = ok;
                    if ok {
                        let val = msg
                            .get("value")
                            .and_then(|v| host.bridge().decode_wire_json(v, None));
                        match val {
                            Some(w) => {
                                final_status = EvalStatus::Returned;
                                final_value = Some(w);
                            }
                            None => {
                                final_status = EvalStatus::Void;
                            }
                        }
                    } else {
                        let err = msg
                            .get("error")
                            .and_then(JsonValue::as_string)
                            .unwrap_or_else(|| "script failed".to_owned());
                        let stack = msg
                            .get("stack")
                            .and_then(JsonValue::as_string)
                            .unwrap_or_default();
                        let detail = if stack.is_empty() {
                            err
                        } else {
                            format!("{err}\n{stack}")
                        };
                        final_status = EvalStatus::Refused;
                        final_refusal = Some(detail.into_boxed_str());
                    }
                    break;
                }
                "dex_set_pkg" => {
                    if let Some(pkg) = msg.get("pkg").and_then(JsonValue::as_string) {
                        policy.package_override = Some(pkg.clone());
                        sb_session.set_package_name(pkg);
                    }
                    let reply = JsonValue::object([
                        ("op", JsonValue::str("dex_reply")),
                        ("ok", JsonValue::Bool(true)),
                        (
                            "device_profile",
                            device_profile_to_json(policy.device, &sb_session.package_name()),
                        ),
                        (
                            "library_prefix",
                            JsonValue::str(&sb_session.library_prefix()),
                        ),
                    ]);
                    host.bridge()
                        .send_script_reply(&reply)
                        .map_err(Error::Usage)?;
                }
                "dex_set_device" => {
                    let res = msg
                        .get("device")
                        .and_then(JsonValue::as_string)
                        .and_then(|d| DeviceProfile::from_name(&d));
                    let reply = if let Some(dev) = res {
                        policy.device = dev;
                        sb_session.set_device(dev);
                        JsonValue::object([
                            ("op", JsonValue::str("dex_reply")),
                            ("ok", JsonValue::Bool(true)),
                            (
                                "device_profile",
                                device_profile_to_json(dev, &sb_session.package_name()),
                            ),
                        ])
                    } else {
                        JsonValue::object([
                            ("op", JsonValue::str("dex_reply")),
                            ("ok", JsonValue::Bool(false)),
                            ("error", JsonValue::str("unknown device preset")),
                        ])
                    };
                    host.bridge()
                        .send_script_reply(&reply)
                        .map_err(Error::Usage)?;
                }
                "dex_set_property" => {
                    let text = |key: &str| msg.get(key).and_then(JsonValue::as_string);
                    if let (Some(key), Some(value)) = (text("key"), text("value")) {
                        policy.properties.insert(key.clone(), value.clone());
                        sb_session.set_system_property(key, value);
                    }
                    let reply = JsonValue::object([
                        ("op", JsonValue::str("dex_reply")),
                        ("ok", JsonValue::Bool(true)),
                    ]);
                    host.bridge()
                        .send_script_reply(&reply)
                        .map_err(Error::Usage)?;
                }
                "dex_vfs_hide" => {
                    if let Some(p) = msg.get("path").and_then(JsonValue::as_string) {
                        policy.vfs_seeds.insert(p.clone(), None);
                        sb_session.hide_vfs_path(&p);
                    }
                    let reply = JsonValue::object([
                        ("op", JsonValue::str("dex_reply")),
                        ("ok", JsonValue::Bool(true)),
                    ]);
                    host.bridge()
                        .send_script_reply(&reply)
                        .map_err(Error::Usage)?;
                }
                "dex_preset" => {
                    let name = msg
                        .get("name")
                        .and_then(JsonValue::as_string)
                        .unwrap_or_default();
                    let reply = match expand_presets(&[name]) {
                        Ok(bundle) => {
                            active_mocks.extend(bundle.mocks);
                            for pat in bundle.wildcard_mocks {
                                policy.wildcard_mocks.push(pat.clone());
                                sb_session.add_wildcard_mock(pat);
                            }
                            for hm in bundle.http_mocks {
                                policy.http_mocks.push(hm.clone());
                                sb_session.add_http_mock(hm);
                            }
                            let mut whiteouts = Vec::new();
                            for (p, content) in bundle.vfs_seeds {
                                if let Some(bytes) = content {
                                    let _ = sb_session.vfs_write_bytes(&p, &bytes);
                                } else {
                                    policy.vfs_seeds.insert(p.clone(), None);
                                    sb_session.hide_vfs_path(&p);
                                    whiteouts.push(JsonValue::str(&p));
                                }
                            }
                            let (dev_json, dev_profile_json) = match bundle.default_device {
                                Some(ref d) => {
                                    let profile_json = if let Some(dp) = DeviceProfile::from_name(d)
                                    {
                                        policy.device = dp;
                                        sb_session.set_device(dp);
                                        device_profile_to_json(dp, &sb_session.package_name())
                                    } else {
                                        JsonValue::Null
                                    };
                                    (JsonValue::str(d), profile_json)
                                }
                                None => (JsonValue::Null, JsonValue::Null),
                            };
                            JsonValue::object([
                                ("op", JsonValue::str("dex_reply")),
                                ("ok", JsonValue::Bool(true)),
                                ("whiteouts", JsonValue::Array(whiteouts)),
                                ("device", dev_json),
                                ("device_profile", dev_profile_json),
                            ])
                        }
                        Err(e) => JsonValue::object([
                            ("op", JsonValue::str("dex_reply")),
                            ("ok", JsonValue::Bool(false)),
                            ("error", JsonValue::str(&e.to_string())),
                        ]),
                    };
                    host.bridge()
                        .send_script_reply(&reply)
                        .map_err(Error::Usage)?;
                }
                "dex_mock" => {
                    let spec = msg
                        .get("spec")
                        .and_then(JsonValue::as_string)
                        .unwrap_or_default();
                    let reply = match parse_mock_or_wildcard(&spec) {
                        Ok(ParsedMock::Member(m)) => {
                            active_mocks.push(m);
                            JsonValue::object([
                                ("op", JsonValue::str("dex_reply")),
                                ("ok", JsonValue::Bool(true)),
                            ])
                        }
                        Ok(ParsedMock::Wildcard(pat)) => {
                            policy.wildcard_mocks.push(pat.clone());
                            sb_session.add_wildcard_mock(pat);
                            JsonValue::object([
                                ("op", JsonValue::str("dex_reply")),
                                ("ok", JsonValue::Bool(true)),
                            ])
                        }
                        Err(e) => JsonValue::object([
                            ("op", JsonValue::str("dex_reply")),
                            ("ok", JsonValue::Bool(false)),
                            ("error", JsonValue::str(&e.to_string())),
                        ]),
                    };
                    host.bridge()
                        .send_script_reply(&reply)
                        .map_err(Error::Usage)?;
                }
                "dex_wire" => {
                    let spec = msg
                        .get("spec")
                        .and_then(JsonValue::as_string)
                        .unwrap_or_default();
                    let reply = match parse_wire_spec(&spec) {
                        Ok(w) => {
                            let target_key = MemberKey::new(
                                &w.target_class,
                                &w.target_name,
                                &w.target_descriptor,
                            );
                            let repl_key = MemberKey::new(
                                &w.replacement_class,
                                &w.replacement_name,
                                &w.replacement_descriptor,
                            );
                            policy
                                .method_wires
                                .insert(target_key.clone(), repl_key.clone());
                            sb_session.add_wire(MethodWire::new(target_key, repl_key));
                            JsonValue::object([
                                ("op", JsonValue::str("dex_reply")),
                                ("ok", JsonValue::Bool(true)),
                            ])
                        }
                        Err(e) => JsonValue::object([
                            ("op", JsonValue::str("dex_reply")),
                            ("ok", JsonValue::Bool(false)),
                            ("error", JsonValue::str(&e.to_string())),
                        ]),
                    };
                    host.bridge()
                        .send_script_reply(&reply)
                        .map_err(Error::Usage)?;
                }
                "dex_register_hook" => {
                    let hook_id =
                        msg.get("hook_id").and_then(JsonValue::as_u64).unwrap_or(0) as usize;
                    let target = msg
                        .get("target")
                        .and_then(JsonValue::as_string)
                        .unwrap_or_default();
                    let has_enter = msg
                        .get("has_enter")
                        .and_then(JsonValue::as_bool)
                        .unwrap_or(false);
                    let has_leave = msg
                        .get("has_leave")
                        .and_then(JsonValue::as_bool)
                        .unwrap_or(false);
                    let reply = match parse_hook_target(&target) {
                        Ok((class, name, descriptor)) => {
                            hooks_rc.borrow_mut().push(RegisteredDexHook {
                                hook_id,
                                class,
                                name,
                                descriptor,
                                has_enter,
                                has_leave,
                            });
                            JsonValue::object([
                                ("op", JsonValue::str("dex_reply")),
                                ("ok", JsonValue::Bool(true)),
                            ])
                        }
                        Err(err) => JsonValue::object([
                            ("op", JsonValue::str("dex_reply")),
                            ("ok", JsonValue::Bool(false)),
                            ("error", JsonValue::str(&err)),
                        ]),
                    };
                    host.bridge()
                        .send_script_reply(&reply)
                        .map_err(Error::Usage)?;
                }
                "dex_call" => {
                    let method_str = msg
                        .get("method")
                        .and_then(JsonValue::as_string)
                        .unwrap_or_default();
                    let reply = match resolve_script_method(&program, &method_str) {
                        Ok(mid) => {
                            let (wire_args, construct_args) = {
                                let bridge_ref = host.bridge();
                                decode_script_call_args(&msg, &program, mid, &bridge_ref)
                            };
                            let req = EvalRequest {
                                method: mid,
                                args: wire_args,
                                mocks: active_mocks.clone(),
                                use_jdk_helper: use_jdk,
                                max_fuel: cfg.fuel,
                                max_depth: cfg.depth.clamp(1, MAX_DEPTH),
                                trace_calls: cfg.trace,
                                caller: cfg.caller.cloned(),
                            };
                            let rep = sb_session.call_with_constructed_args(&req, &construct_args);
                            total_fuel = total_fuel.saturating_add(rep.response.fuel_used);
                            merge_missing_env(&mut acc_missing_env, rep.missing_env);
                            merge_artifacts(&mut acc_artifacts, rep.artifacts);
                            merge_events(&mut acc_events, rep.events);
                            let resp = &rep.response;
                            let ok = matches!(resp.status, EvalStatus::Returned | EvalStatus::Void);
                            let status_str = match resp.status {
                                EvalStatus::Returned => "returned",
                                EvalStatus::Void => "void",
                                EvalStatus::Threw => "threw",
                                EvalStatus::Refused => "refused",
                            };
                            let val_json = match &resp.value {
                                Some(v) => host.bridge().encode_wire_json(v),
                                None => JsonValue::object([("t", JsonValue::str("void"))]),
                            };
                            JsonValue::object([
                                ("op", JsonValue::str("dex_reply")),
                                ("ok", JsonValue::Bool(ok)),
                                ("status", JsonValue::str(status_str)),
                                ("value", val_json),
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
                                (
                                    "refusal",
                                    resp.refusal
                                        .as_deref()
                                        .map_or(JsonValue::Null, JsonValue::str),
                                ),
                                ("fuel_used", JsonValue::int(resp.fuel_used as i64)),
                            ])
                        }
                        Err(err) => JsonValue::object([
                            ("op", JsonValue::str("dex_reply")),
                            ("ok", JsonValue::Bool(false)),
                            ("status", JsonValue::str("error")),
                            ("error", JsonValue::str(&err)),
                        ]),
                    };
                    host.bridge()
                        .send_script_reply(&reply)
                        .map_err(Error::Usage)?;
                }
                "dex_unpack" => {
                    let explicit_app = msg.get("app_class").and_then(JsonValue::as_string);
                    let run_on_create = msg
                        .get("run_on_create")
                        .and_then(JsonValue::as_bool)
                        .unwrap_or(false);
                    let reply = run_script_unpack(
                        &program,
                        &mut sb_session,
                        &active_mocks,
                        cfg,
                        default_app_class.as_deref(),
                        use_jdk,
                        explicit_app.as_deref(),
                        run_on_create,
                        &mut total_fuel,
                        &mut unpack_app_class,
                        &mut entry_methods,
                        &mut phases,
                        &mut last_phase_status,
                        &mut last_threw_class,
                        &mut last_threw_message,
                        &mut last_phase_refusal,
                        &mut acc_missing_env,
                        &mut acc_artifacts,
                        &mut acc_events,
                    );
                    host.bridge()
                        .send_script_reply(&reply)
                        .map_err(Error::Usage)?;
                }
                "dex_artifacts" => {
                    let mut combined = acc_artifacts.clone();
                    merge_artifacts(&mut combined, sb_session.artifacts());
                    let arts: Vec<JsonValue> = combined
                        .into_iter()
                        .map(|a| {
                            JsonValue::object([
                                ("kind", JsonValue::str(a.kind.as_str())),
                                ("path", JsonValue::str(&a.path)),
                                ("size", JsonValue::int(a.bytes.len() as i64)),
                            ])
                        })
                        .collect();
                    let reply = JsonValue::object([
                        ("op", JsonValue::str("dex_reply")),
                        ("ok", JsonValue::Bool(true)),
                        ("artifacts", JsonValue::Array(arts)),
                    ]);
                    host.bridge()
                        .send_script_reply(&reply)
                        .map_err(Error::Usage)?;
                }
                "dex_reload_stage2" => {
                    let paths: Vec<String> = msg
                        .get("paths")
                        .map(|a| a.items().iter().filter_map(JsonValue::as_string).collect())
                        .unwrap_or_default();
                    let host_paths: Vec<String> = msg
                        .get("host_paths")
                        .map(|a| a.items().iter().filter_map(JsonValue::as_string).collect())
                        .unwrap_or_default();
                    let guest_dexes = msg.get("guest_dexes").cloned();
                    reload_request = Some((paths, host_paths, guest_dexes));
                    break;
                }
                "dex_sync_natives" => {
                    {
                        let mut b = host.bridge();
                        if let Some(lib) = msg.get("loaded_lib").and_then(JsonValue::as_string) {
                            b.mark_script_loaded_lib(&lib);
                        }
                        if let Some(regs) = msg.get("registeredNatives") {
                            b.ingest_registered_natives(regs);
                        }
                    }
                    let reply = JsonValue::object([
                        ("op", JsonValue::str("dex_reply")),
                        ("ok", JsonValue::Bool(true)),
                    ]);
                    host.bridge()
                        .send_script_reply(&reply)
                        .map_err(Error::Usage)?;
                }
                "jni_callback" => {
                    let reply = sb_session.with_jni_view(
                        cfg.fuel,
                        cfg.depth.clamp(1, MAX_DEPTH),
                        &active_mocks,
                        use_jdk,
                        |vm| host.service_jni_callback(&msg, vm),
                    );
                    host.bridge()
                        .send_script_reply(&reply)
                        .map_err(Error::Usage)?;
                }
                other => {
                    let reply = JsonValue::object([
                        ("op", JsonValue::str("dex_reply")),
                        ("ok", JsonValue::Bool(false)),
                        (
                            "error",
                            JsonValue::str(&format!("unknown script RPC op `{other}`")),
                        ),
                    ]);
                    host.bridge()
                        .send_script_reply(&reply)
                        .map_err(Error::Usage)?;
                }
            }
        }

        merge_artifacts(&mut acc_artifacts, sb_session.artifacts());
        merge_events(&mut acc_events, sb_session.events().to_vec());
        drop(sb_session);
        drop(program);

        if let Some((paths, host_paths, guest_dexes)) = reload_request {
            if let Some(ref dexes) = guest_dexes {
                host.bridge().ingest_scanned_dexes(dexes);
            }
            host.bridge().clear_obj_handles();
            let (bridge_arts, bridge_events, bridge_diags) = host.bridge().drain_captured();
            merge_artifacts(&mut acc_artifacts, bridge_arts);
            merge_events(&mut acc_events, bridge_events);
            merge_missing_env(&mut acc_missing_env, bridge_diags);

            let mut candidates: Vec<(String, Vec<u8>)> = Vec::new();
            if let Some(ref root) = rootfs_dir {
                for guest_path in &paths {
                    if let Some(raw) = safe_read_rootfs_file(root, guest_path) {
                        extract_dexes_from_bytes(guest_path, &raw, &mut candidates);
                    }
                }
            }
            for hp in &host_paths {
                let p = Path::new(hp);
                if let Ok(meta) = std::fs::metadata(p) {
                    if meta.is_file() && meta.len() <= limits().overlay_bytes as u64 {
                        if let Ok(raw) = std::fs::read(p) {
                            extract_dexes_from_bytes(hp, &raw, &mut candidates);
                        }
                    }
                }
            }
            for art in &acc_artifacts {
                match art.kind {
                    EvalArtifactKind::DynamicDex | EvalArtifactKind::DynamicJar => {
                        extract_dexes_from_bytes(&art.path, &art.bytes, &mut candidates);
                    }
                    EvalArtifactKind::VfsFile => {
                        if art.bytes.starts_with(b"dex\n") || art.bytes.starts_with(b"PK") {
                            extract_dexes_from_bytes(&art.path, &art.bytes, &mut candidates);
                        }
                    }
                }
            }

            let prev_len = stage2_dexes.len();
            let mut new_classes: Vec<String> = Vec::new();
            let mut new_class_count: usize = 0;
            for (label, bytes) in candidates {
                if stage2_dexes.iter().any(|(_, existing)| *existing == bytes) {
                    continue;
                }
                if let Ok(dex) = dexrs_format::Dex::open(&bytes) {
                    for cd in &dex.class_defs() {
                        if let Ok(desc) = dex.type_desc(cd.class) {
                            new_class_count = new_class_count.saturating_add(1);
                            if new_classes.len() < 1024 {
                                new_classes.push(desc.to_string_lossy().into_owned());
                            }
                        }
                    }
                    stage2_dexes.push((label, bytes));
                }
            }
            let added = stage2_dexes.len().saturating_sub(prev_len);
            pending_reload = Some((added, prev_len, new_classes, new_class_count));
            continue 'session;
        }

        break 'session;
    }

    let (bridge_arts, bridge_events, bridge_diags) = host.bridge().drain_captured();
    merge_artifacts(&mut acc_artifacts, bridge_arts);
    merge_events(&mut acc_events, bridge_events);
    merge_missing_env(&mut acc_missing_env, bridge_diags);
    let script_stdout = host.bridge().finish_and_take_stdout();

    Ok(ScriptCoreOutput {
        script_ok,
        script_status: final_status,
        script_value: final_value,
        script_refusal: final_refusal,
        default_app_class,
        unpack_app_class,
        entry_methods,
        phases,
        last_phase_status,
        last_threw_class,
        last_threw_message,
        last_phase_refusal,
        total_fuel,
        missing_env: convert_missing_env(acc_missing_env),
        artifacts: acc_artifacts,
        events: acc_events,
        script_stdout,
    })
}

#[allow(clippy::too_many_arguments)]
fn run_script_unpack(
    program: &Program<'_>,
    sb_session: &mut SandboxSession<'_, '_>,
    active_mocks: &[EvalMock],
    cfg: &ScriptRunConfig<'_>,
    default_app_class: Option<&str>,
    use_jdk: bool,
    explicit_app: Option<&str>,
    run_on_create: bool,
    total_fuel: &mut u64,
    unpack_app_class: &mut Option<String>,
    entry_methods: &mut Vec<String>,
    phases: &mut Vec<UnpackPhase>,
    last_phase_status: &mut Option<EvalStatus>,
    last_threw_class: &mut Option<Box<str>>,
    last_threw_message: &mut Option<Box<str>>,
    last_phase_refusal: &mut Option<Box<str>>,
    acc_missing_env: &mut Vec<dexrs_vm::MissingEnv>,
    acc_artifacts: &mut Vec<EvalArtifact>,
    acc_events: &mut Vec<EvalCapturedEvent>,
) -> JsonValue {
    let app_desc = match resolve_unpack_app_class(
        program,
        explicit_app.or(default_app_class),
        cfg.manifest_application,
        cfg.manifest_factory_desc,
    ) {
        Ok(desc) => desc,
        Err(err) => {
            return JsonValue::object([
                ("op", JsonValue::str("dex_reply")),
                ("ok", JsonValue::Bool(false)),
                ("error", JsonValue::str(&err.to_string())),
            ]);
        }
    };

    let attach_mid = find_method_in_hierarchy(
        program,
        &app_desc,
        "attachBaseContext",
        "(Landroid/content/Context;)V",
    );
    let on_create_mid = find_method_in_hierarchy(program, &app_desc, "onCreate", "()V");
    let instantiate_cl_mid = find_method_in_hierarchy(
        program,
        &app_desc,
        "instantiateClassLoader",
        "(Ljava/lang/ClassLoader;Landroid/content/pm/ApplicationInfo;)Ljava/lang/ClassLoader;",
    );

    if attach_mid.is_none() && on_create_mid.is_none() && instantiate_cl_mid.is_none() {
        return JsonValue::object([
            ("op", JsonValue::str("dex_reply")),
            ("ok", JsonValue::Bool(false)),
            (
                "error",
                JsonValue::str(&format!(
                    "class `{app_desc}` defines neither `attachBaseContext(Landroid/content/Context;)V` \
                     nor `onCreate()V`; pass `dex.unpack({{ appClass: '...' }})` or `--app-class`"
                )),
            ),
        ]);
    }

    *unpack_app_class = Some(app_desc.clone());
    let fuel_budget = cfg.fuel.max(crate::commands::unpack::DEFAULT_UNPACK_FUEL);
    let max_depth = cfg.depth.clamp(1, MAX_DEPTH);

    let mut phase_fuel: u64 = 0;
    let mut local_phases: Vec<JsonValue> = Vec::new();
    let mut local_worst = crate::commands::unpack::PhaseOutcome::default();

    let mut run_phase =
        |mid: MethodId, call_args: Vec<WireValue>, construct: &[(usize, String)]| {
            let desc = program.symbols().method_descriptor(mid);
            entry_methods.push(desc.clone());
            let req = EvalRequest {
                method: mid,
                args: call_args,
                mocks: active_mocks.to_vec(),
                use_jdk_helper: use_jdk,
                max_fuel: fuel_budget,
                max_depth,
                trace_calls: cfg.trace,
                caller: cfg.caller.cloned(),
            };
            let rep = sb_session.call_with_constructed_args(&req, construct);
            phase_fuel = phase_fuel.saturating_add(rep.response.fuel_used);
            *total_fuel = total_fuel.saturating_add(rep.response.fuel_used);
            let status_label = match rep.response.status {
                EvalStatus::Returned => "returned",
                EvalStatus::Void => "void",
                EvalStatus::Threw => "threw",
                EvalStatus::Refused => "refused",
            };
            local_phases.push(JsonValue::object([
                ("method", JsonValue::str(&desc)),
                ("status", JsonValue::str(status_label)),
                (
                    "threw_class",
                    rep.response
                        .threw_class
                        .as_deref()
                        .map_or(JsonValue::Null, JsonValue::str),
                ),
                (
                    "threw_message",
                    rep.response
                        .threw_message
                        .as_deref()
                        .map_or(JsonValue::Null, JsonValue::str),
                ),
                (
                    "refusal",
                    rep.response
                        .refusal
                        .as_deref()
                        .map_or(JsonValue::Null, JsonValue::str),
                ),
                ("fuel_used", JsonValue::int(rep.response.fuel_used as i64)),
            ]));
            phases.push(UnpackPhase {
                method: desc,
                status: rep.response.status,
                threw_class: rep.response.threw_class.clone(),
                threw_message: rep.response.threw_message.clone(),
                refusal: rep.response.refusal.clone(),
                stack_trace: rep.response.stack_trace.clone(),
                fuel_used: rep.response.fuel_used,
            });
            local_worst.merge(crate::commands::unpack::PhaseOutcome {
                status: rep.response.status,
                threw_class: rep.response.threw_class,
                threw_message: rep.response.threw_message,
                refusal: rep.response.refusal,
            });
            merge_missing_env(acc_missing_env, rep.missing_env);
            merge_artifacts(acc_artifacts, rep.artifacts);
            merge_events(acc_events, rep.events);
        };

    if let Some(mid) = attach_mid {
        run_phase(
            mid,
            vec![
                WireValue::Null(app_desc.as_str().into()),
                WireValue::Null("Landroid/content/Context;".into()),
            ],
            &[
                (0, format!("save_new:app:{app_desc}")),
                (1, "Landroid/content/Context;".to_owned()),
            ],
        );
        if run_on_create {
            if let Some(oc_mid) = on_create_mid {
                run_phase(
                    oc_mid,
                    vec![WireValue::Null(app_desc.as_str().into())],
                    &[(0, "reuse:app".to_owned())],
                );
            }
        }
    } else if let Some(oc_mid) = on_create_mid {
        run_phase(
            oc_mid,
            vec![WireValue::Null(app_desc.as_str().into())],
            &[(0, app_desc.clone())],
        );
    } else if let Some(cl_mid) = instantiate_cl_mid {
        run_phase(
            cl_mid,
            vec![
                WireValue::Null(app_desc.as_str().into()),
                WireValue::Null("Ljava/lang/ClassLoader;".into()),
                WireValue::Null("Landroid/content/pm/ApplicationInfo;".into()),
            ],
            &[(0, app_desc.clone())],
        );
    }

    if let Some(prev_status) = *last_phase_status {
        let mut agg = crate::commands::unpack::PhaseOutcome {
            status: prev_status,
            threw_class: last_threw_class.take(),
            threw_message: last_threw_message.take(),
            refusal: last_phase_refusal.take(),
        };
        agg.merge(local_worst.clone());
        *last_phase_status = Some(agg.status);
        *last_threw_class = agg.threw_class;
        *last_threw_message = agg.threw_message;
        *last_phase_refusal = agg.refusal;
    } else {
        *last_phase_status = Some(local_worst.status);
        last_threw_class.clone_from(&local_worst.threw_class);
        last_threw_message.clone_from(&local_worst.threw_message);
        last_phase_refusal.clone_from(&local_worst.refusal);
    }

    let status_label = match local_worst.status {
        EvalStatus::Returned => "returned",
        EvalStatus::Void => "void",
        EvalStatus::Threw => "threw",
        EvalStatus::Refused => "refused",
    };
    let arts: Vec<JsonValue> = sb_session
        .artifacts()
        .into_iter()
        .map(|a| {
            JsonValue::object([
                ("kind", JsonValue::str(a.kind.as_str())),
                ("path", JsonValue::str(&a.path)),
                ("size", JsonValue::int(a.bytes.len() as i64)),
            ])
        })
        .collect();

    JsonValue::object([
        ("op", JsonValue::str("dex_reply")),
        (
            "ok",
            JsonValue::Bool(matches!(
                local_worst.status,
                EvalStatus::Returned | EvalStatus::Void
            )),
        ),
        ("app_class", JsonValue::str(&app_desc)),
        ("status", JsonValue::str(status_label)),
        ("fuel_used", JsonValue::int(phase_fuel as i64)),
        (
            "threw_class",
            local_worst
                .threw_class
                .as_deref()
                .map_or(JsonValue::Null, JsonValue::str),
        ),
        (
            "threw_message",
            local_worst
                .threw_message
                .as_deref()
                .map_or(JsonValue::Null, JsonValue::str),
        ),
        (
            "refusal",
            local_worst
                .refusal
                .as_deref()
                .map_or(JsonValue::Null, JsonValue::str),
        ),
        ("phases", JsonValue::Array(local_phases)),
        ("artifacts", JsonValue::Array(arts)),
    ])
}

/// Resolves a method reference from JS (`Lcls;->name(desc)`, `pkg.Cls.name(desc)`, or
/// overload-unique `pkg.Cls.name`) into a [`MethodId`].
fn resolve_script_method(
    program: &Program<'_>,
    raw: &str,
) -> std::result::Result<MethodId, String> {
    let (cls_desc, name, desc_opt) = parse_hook_target(raw)?;
    let syms = program.symbols();
    let Some(ty) = syms.lookup_type(&cls_desc) else {
        return Err(format!("class `{cls_desc}` not found in program"));
    };
    let mut matches: Vec<MethodId> = Vec::new();
    if let Some(cd) = program.class(ty) {
        for md in &cd.methods {
            let m = syms.method(md.id);
            if syms.string(m.name) != name {
                continue;
            }
            if let Some(ref want_desc) = desc_opt {
                if syms.proto_descriptor(m.proto) != *want_desc {
                    continue;
                }
            }
            matches.push(md.id);
        }
    }
    if matches.is_empty() {
        if let Some(ref want_desc) = desc_opt {
            for mid in syms.method_ids() {
                let m = syms.method(mid);
                if m.class == ty
                    && syms.string(m.name) == name
                    && syms.proto_descriptor(m.proto) == *want_desc
                {
                    return Ok(mid);
                }
            }
        }
        return Err(format!("method `{raw}` not found in `{cls_desc}`"));
    }
    if matches.len() > 1 {
        return Err(format!(
            "method `{raw}` is ambiguous ({} overloads); include full `(params)ret` descriptor",
            matches.len()
        ));
    }
    matches
        .first()
        .copied()
        .ok_or_else(|| format!("method `{raw}` not found in `{cls_desc}`"))
}

fn decode_script_call_args(
    msg: &JsonValue,
    program: &Program<'_>,
    mid: MethodId,
    bridge: &RunidbgBridge,
) -> (Vec<WireValue>, Vec<(usize, String)>) {
    let syms = program.symbols();
    let m = syms.method(mid);
    let is_static = program
        .method_def(mid)
        .and_then(|(cd, idx)| cd.methods.get(idx))
        .is_some_and(|md| md.access.is_static());
    let proto = syms.proto(m.proto);
    let mut expected_tys: Vec<String> = Vec::new();
    if !is_static {
        expected_tys.push(syms.type_desc(m.class).to_owned());
    }
    for &p in &proto.params {
        expected_tys.push(syms.type_desc(p).to_owned());
    }

    let mut wire_args = Vec::new();
    let mut construct_args = Vec::new();
    if let Some(arr) = msg.get("args") {
        for (idx, item) in arr.items().iter().enumerate() {
            let expected = expected_tys.get(idx).map(String::as_str);
            let tag = item
                .get("t")
                .and_then(JsonValue::as_string)
                .unwrap_or_default();
            if tag == "context" {
                wire_args.push(WireValue::Null("Landroid/content/Context;".into()));
                construct_args.push((idx, "Landroid/content/Context;".to_owned()));
            } else if tag == "new" {
                let raw_cls = item
                    .get("cls")
                    .and_then(JsonValue::as_string)
                    .unwrap_or_else(|| "Ljava/lang/Object;".to_owned());
                let desc = normalize_class_descriptor(&raw_cls, "dex.newInstance")
                    .unwrap_or_else(|_| "Ljava/lang/Object;".to_owned());
                wire_args.push(WireValue::Null(desc.clone().into_boxed_str()));
                construct_args.push((idx, desc));
            } else if matches!(
                tag.as_str(),
                "object" | "class" | "object_array" | "bytes_host"
            ) {
                if let Some(w) = bridge.decode_wire_json(item, expected) {
                    wire_args.push(w);
                } else {
                    let ty = expected.unwrap_or("Ljava/lang/Object;");
                    wire_args.push(WireValue::Null(Box::from(ty)));
                }
            } else if let Some(w) = stateless_json_to_wire(item, expected) {
                wire_args.push(w);
            } else {
                let ty = expected.unwrap_or("Ljava/lang/Object;");
                wire_args.push(WireValue::Null(Box::from(ty)));
            }
        }
    }
    (wire_args, construct_args)
}

fn stateless_wire_to_json(v: &WireValue) -> JsonValue {
    match v {
        WireValue::Null(ty) => JsonValue::object([
            ("t", JsonValue::str("null")),
            ("ty", JsonValue::str(ty.as_ref())),
        ]),
        WireValue::Boolean(b) => {
            JsonValue::object([("t", JsonValue::str("bool")), ("v", JsonValue::Bool(*b))])
        }
        WireValue::Byte(b) => JsonValue::object([
            ("t", JsonValue::str("byte")),
            ("v", JsonValue::int(i64::from(*b))),
        ]),
        WireValue::Short(s) => JsonValue::object([
            ("t", JsonValue::str("short")),
            ("v", JsonValue::int(i64::from(*s))),
        ]),
        WireValue::Char(c) => JsonValue::object([
            ("t", JsonValue::str("char")),
            ("v", JsonValue::int(i64::from(*c))),
        ]),
        WireValue::Int(i) => JsonValue::object([
            ("t", JsonValue::str("int")),
            ("v", JsonValue::int(i64::from(*i))),
        ]),
        WireValue::Long(l) => JsonValue::object([
            ("t", JsonValue::str("long")),
            ("v", JsonValue::str(&l.to_string())),
        ]),
        WireValue::Float(bits) => JsonValue::object([
            ("t", JsonValue::str("float")),
            ("bits", JsonValue::int(i64::from(*bits))),
        ]),
        WireValue::Double(bits) => JsonValue::object([
            ("t", JsonValue::str("double")),
            ("bits", JsonValue::str(&bits.to_string())),
        ]),
        WireValue::String(units) => JsonValue::object([
            ("t", JsonValue::str("string")),
            ("v", JsonValue::String(units.to_vec())),
        ]),
        WireValue::Class(desc) => JsonValue::object([
            ("t", JsonValue::str("class")),
            ("ty", JsonValue::str(desc.as_ref())),
        ]),
        WireValue::Array(arr) => match arr {
            WireArray::Byte(xs) => {
                let mut hex = String::with_capacity(xs.len().saturating_mul(2));
                for &b in xs {
                    let _ = write!(hex, "{:02x}", b as u8);
                }
                JsonValue::object([
                    ("t", JsonValue::str("bytes")),
                    ("hex", JsonValue::str(&hex)),
                ])
            }
            WireArray::Int(xs) => JsonValue::object([
                ("t", JsonValue::str("ints")),
                (
                    "v",
                    JsonValue::Array(xs.iter().map(|&n| JsonValue::int(i64::from(n))).collect()),
                ),
            ]),
            WireArray::Short(xs) => JsonValue::object([
                ("t", JsonValue::str("shorts")),
                (
                    "v",
                    JsonValue::Array(xs.iter().map(|&n| JsonValue::int(i64::from(n))).collect()),
                ),
            ]),
            WireArray::Char(xs) => JsonValue::object([
                ("t", JsonValue::str("chars")),
                (
                    "v",
                    JsonValue::Array(xs.iter().map(|&u| JsonValue::int(i64::from(u))).collect()),
                ),
            ]),
            WireArray::Long(xs) => JsonValue::object([
                ("t", JsonValue::str("longs")),
                (
                    "v",
                    JsonValue::Array(xs.iter().map(|n| JsonValue::str(&n.to_string())).collect()),
                ),
            ]),
            WireArray::Boolean(xs) => JsonValue::object([
                ("t", JsonValue::str("booleans")),
                (
                    "v",
                    JsonValue::Array(xs.iter().map(|&b| JsonValue::Bool(b)).collect()),
                ),
            ]),
            WireArray::Ref { ty, items }
                if ty.as_ref() == "[Ljava/lang/String;"
                    && items.iter().all(|it| matches!(it, WireValue::String(_))) =>
            {
                let vals = items
                    .iter()
                    .map(|it| match it {
                        WireValue::String(units) => JsonValue::String(units.to_vec()),
                        _ => JsonValue::Null,
                    })
                    .collect();
                JsonValue::object([
                    ("t", JsonValue::str("strings")),
                    ("ty", JsonValue::str("[Ljava/lang/String;")),
                    ("v", JsonValue::Array(vals)),
                ])
            }
            _ => JsonValue::object([
                ("t", JsonValue::str("object")),
                ("ty", JsonValue::str(&v.type_descriptor())),
            ]),
        },
        WireValue::Object { ty, .. } | WireValue::Unknown { ty, .. } => JsonValue::object([
            ("t", JsonValue::str("object")),
            ("ty", JsonValue::str(ty.as_ref())),
        ]),
    }
}

fn stateless_json_to_wire(val: &JsonValue, expected_ty: Option<&str>) -> Option<WireValue> {
    let tag = val.get("t")?.as_string()?;
    match tag.as_str() {
        "null" => {
            let ty = val
                .get("ty")
                .and_then(JsonValue::as_string)
                .or_else(|| expected_ty.map(str::to_owned))
                .unwrap_or_else(|| "Ljava/lang/Object;".to_owned());
            Some(WireValue::Null(ty.into_boxed_str()))
        }
        "bool" => Some(WireValue::Boolean(
            val.get("v").and_then(JsonValue::as_bool).unwrap_or(false),
        )),
        "byte" => Some(WireValue::Byte(
            val.get("v").and_then(JsonValue::as_i64).unwrap_or(0) as i8,
        )),
        "short" => Some(WireValue::Short(
            val.get("v").and_then(JsonValue::as_i64).unwrap_or(0) as i16,
        )),
        "char" => Some(WireValue::Char(
            val.get("v").and_then(JsonValue::as_i64).unwrap_or(0) as u16,
        )),
        "int" => {
            let n = val.get("v").and_then(JsonValue::as_i64).unwrap_or(0);
            match expected_ty {
                Some("B") => Some(WireValue::Byte(n as i8)),
                Some("S") => Some(WireValue::Short(n as i16)),
                Some("C") => Some(WireValue::Char(n as u16)),
                Some("J") => Some(WireValue::Long(n)),
                _ => Some(WireValue::Int(n as i32)),
            }
        }
        "long" => {
            let n = if let Some(s) = val.get("v").and_then(JsonValue::as_string) {
                s.parse::<i64>().unwrap_or(0)
            } else {
                val.get("v").and_then(JsonValue::as_i64).unwrap_or(0)
            };
            Some(WireValue::Long(n))
        }
        "float" => {
            let bits = val.get("bits").and_then(JsonValue::as_u64).unwrap_or(0) as u32;
            Some(WireValue::Float(bits))
        }
        "double" => {
            let bits = val
                .get("bits")
                .and_then(JsonValue::as_string)
                .and_then(|s| s.parse::<u64>().ok())
                .unwrap_or(0);
            Some(WireValue::Double(bits))
        }
        "string" => {
            let units = match val.get("v") {
                Some(JsonValue::String(u)) => u.clone().into_boxed_slice(),
                _ => Box::new([]),
            };
            Some(WireValue::String(units))
        }
        "bytes" => {
            let hex_str = val
                .get("hex")
                .and_then(JsonValue::as_string)
                .unwrap_or_default();
            let mut bytes = Vec::with_capacity(hex_str.len() / 2);
            for pair in hex_str.as_bytes().chunks_exact(2) {
                if let &[b0, b1] = pair {
                    let hi = (b0 as char).to_digit(16).unwrap_or(0);
                    let lo = (b1 as char).to_digit(16).unwrap_or(0);
                    bytes.push(((hi << 4) | lo) as u8 as i8);
                }
            }
            Some(WireValue::Array(WireArray::Byte(bytes)))
        }
        "ints" => {
            let xs: Vec<i32> = val
                .get("v")
                .map(|a| {
                    a.items()
                        .iter()
                        .map(|x| x.as_i64().unwrap_or(0) as i32)
                        .collect()
                })
                .unwrap_or_default();
            Some(WireValue::Array(WireArray::Int(xs)))
        }
        "booleans" => {
            let xs: Vec<bool> = val
                .get("v")
                .map(|a| {
                    a.items()
                        .iter()
                        .map(|x| x.as_bool().unwrap_or(false))
                        .collect()
                })
                .unwrap_or_default();
            Some(WireValue::Array(WireArray::Boolean(xs)))
        }
        "longs" => {
            let xs: Vec<i64> = val
                .get("v")
                .map(|a| {
                    a.items()
                        .iter()
                        .map(|x| {
                            x.as_string()
                                .and_then(|s| s.parse::<i64>().ok())
                                .or_else(|| x.as_i64())
                                .unwrap_or(0)
                        })
                        .collect()
                })
                .unwrap_or_default();
            Some(WireValue::Array(WireArray::Long(xs)))
        }
        "class" => {
            let ty = val
                .get("ty")
                .and_then(JsonValue::as_string)
                .or_else(|| expected_ty.map(str::to_owned))
                .unwrap_or_else(|| "Ljava/lang/Object;".to_owned());
            let desc = if ty.starts_with('[') || (ty.starts_with('L') && ty.ends_with(';')) {
                ty
            } else {
                format!("L{};", ty.replace('.', "/"))
            };
            Some(WireValue::Class(desc.into_boxed_str()))
        }
        "strings" => {
            let items: Vec<WireValue> = val
                .get("v")
                .map(|a| {
                    a.items()
                        .iter()
                        .map(|x| match x {
                            JsonValue::String(u) => WireValue::String(u.clone().into_boxed_slice()),
                            _ => WireValue::Null("Ljava/lang/String;".into()),
                        })
                        .collect()
                })
                .unwrap_or_default();
            Some(WireValue::Array(WireArray::Ref {
                ty: "[Ljava/lang/String;".into(),
                items,
            }))
        }
        _ => None,
    }
}
