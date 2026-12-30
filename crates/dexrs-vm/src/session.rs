//! Stateful interactive sandbox VM session (`SandboxSession`).
//!
//! Unlike a single-shot [`eval_sandbox_report`](crate::eval_sandbox_report) call,
//! [`SandboxSession`] persists live heap objects, initialized classes and mutated static
//! fields, in-memory `SharedPreferences`, loaded native libraries, an open Protocol v2
//! [`JdkSession`], and an attached [`JniBridgeHost`] across multiple `.call(...)` invocations.

use dexrs_plugin::limits::limits;
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;
use std::sync::OnceLock;

use dexrs_ir::{Fuel, MethodIr};
use dexrs_model::{MethodId, Program};
use dexrs_plugin::{
    EvalApkContext, EvalArtifact, EvalCapturedEvent, EvalRequest, EvalResponse, EvalStatus,
    JdkSession,
};

use crate::eval::{Effects, EvalCx, Evaluator};
use crate::facts::EvalFacts;
use crate::options::DeobfOptions;
use crate::policy::{JniBridgeHost, SandboxHookHost, SandboxPolicy, VmPolicy};
use crate::refusal::Reason;
use crate::sandbox::{
    MAX_MISSING_ENV, MAX_SANDBOX_DEPTH, MissingEnv, SandboxReport, SandboxRootResult, SandboxState,
    collect_mutated_statics, run_sandbox_root_with_constructed,
};
use crate::stack::StackFrame;

fn empty_facts() -> &'static EvalFacts {
    static EMPTY_FACTS: OnceLock<EvalFacts> = OnceLock::new();
    EMPTY_FACTS.get_or_init(EvalFacts::new)
}

fn opts_for_min_sdk(min_sdk: u32) -> &'static DeobfOptions {
    static TABLE: OnceLock<Vec<DeobfOptions>> = OnceLock::new();
    let table = TABLE.get_or_init(|| {
        (0u32..=64)
            .map(|sdk| DeobfOptions {
                min_sdk: sdk,
                ..DeobfOptions::default()
            })
            .collect()
    });
    let idx = usize::try_from(min_sdk.min(64)).unwrap_or(37);
    table.get(idx).unwrap_or_else(|| {
        static FALLBACK: OnceLock<DeobfOptions> = OnceLock::new();
        FALLBACK.get_or_init(|| DeobfOptions {
            min_sdk: 37,
            ..DeobfOptions::default()
        })
    })
}

/// Persistent interactive sandbox session retaining live heap objects, `<clinit>` & mutated
/// static fields, in-memory `SharedPreferences`, loaded native libraries, an optional
/// Protocol v2 [`JdkSession`], and an optional [`JniBridgeHost`] across multiple
/// [`call`](Self::call) invocations.
pub struct SandboxSession<'a, 'p> {
    ev: Evaluator<'a, 'p>,
    jdk_session: Option<&'a dyn JdkSession>,
}

impl<'a, 'p> SandboxSession<'a, 'p> {
    /// Creates a new stateful sandbox session configured in [`EvalMode::Sandbox`](crate::EvalMode::Sandbox).
    #[must_use]
    pub fn new(
        program: &'a Program<'p>,
        lift: &'a (dyn Fn(MethodId, &mut Fuel) -> Option<MethodIr> + Sync),
        session: Option<&'a dyn JdkSession>,
        apk_ctx: Option<&'a dyn EvalApkContext>,
        policy: SandboxPolicy,
    ) -> Self {
        let cx = EvalCx {
            program,
            facts: empty_facts(),
            opts: opts_for_min_sdk(policy.min_sdk),
            lift,
        };
        let sandbox_opts = DeobfOptions {
            min_sdk: policy.min_sdk,
            ..DeobfOptions::default()
        };
        let mut vm_policy = VmPolicy::sandbox();
        vm_policy.sandbox = policy;

        let mut ev = Evaluator::new(cx);
        ev.heap = crate::value::Heap::with_limit(limits().heap_elements);
        ev.heap.share_boxes();
        ev.policy = vm_policy;
        ev.sandbox_opts = Some(sandbox_opts);
        let mut sb = SandboxState::new(
            session,
            apk_ctx,
            Vec::new(),
            false,
            ev.policy.sandbox.package_override.as_deref(),
            ev.policy.sandbox.device.sdk_int(),
        );
        if let Some(root) = ev.policy.sandbox.vfs_rw_root.clone() {
            sb.vfs.attach_rw_root(root);
        }
        for (path, content) in &ev.policy.sandbox.vfs_seeds {
            match content {
                Some(bytes) => {
                    let _ = sb.vfs.write_bytes(path, bytes, false);
                }
                None => {
                    sb.vfs.hide(path);
                }
            }
        }
        ev.sandbox = Some(sb);
        Self {
            ev,
            jdk_session: session,
        }
    }

    /// Attaches an external [`SandboxHookHost`] consulted before method dispatch on every call.
    #[must_use]
    pub fn with_hook_host(mut self, host: &'a mut dyn SandboxHookHost) -> Self {
        self.ev = self.ev.with_hook_host(host);
        self
    }

    /// Attaches an external [`JniBridgeHost`] (for example `runidbg`) for `System.loadLibrary`,
    /// `System.load`, and `ACC_NATIVE` invocations across this session.
    #[must_use]
    pub fn with_jni_bridge(mut self, bridge: &'a dyn JniBridgeHost) -> Self {
        self.ev = self.ev.with_jni_bridge(bridge);
        self
    }

    /// Runs this session on `clock`, moved forward to the session's own time if it is behind, so
    /// that a native bridge and every session attached to it share one time.
    #[must_use]
    pub fn with_clock(mut self, clock: crate::VmClock) -> Self {
        if let Some(sb) = self.ev.sandbox.as_mut() {
            clock.catch_up(sb.clock.wall_ms(), sb.clock.uptime_ms());
            sb.clock = clock;
        }
        self
    }

    /// Returns the [`SandboxPolicy`] active on this session.
    #[must_use]
    pub fn policy(&self) -> &SandboxPolicy {
        &self.ev.policy.sandbox
    }

    /// Returns the set of native library names/paths loaded via `System.loadLibrary` /
    /// `System.load` in this session so far.
    #[must_use]
    pub fn loaded_libraries(&self) -> Option<&BTreeSet<String>> {
        self.ev.sandbox.as_ref().map(|sb| &sb.android.loaded_libs)
    }

    /// Returns all files currently stored in the session's in-memory virtual filesystem
    /// (`normalized_path -> shared bytes`).
    #[must_use]
    pub fn vfs_files(&self) -> Option<&BTreeMap<String, Rc<[u8]>>> {
        self.ev.sandbox.as_ref().map(|sb| sb.vfs.files())
    }

    /// Returns all binary artifacts captured during this session so far (dynamic stage-2
    /// DEX/JAR payloads plus written VFS files).
    #[must_use]
    pub fn artifacts(&self) -> Vec<EvalArtifact> {
        self.ev
            .sandbox
            .as_ref()
            .map_or_else(Vec::new, |sb| sb.vfs.all_artifacts())
    }

    /// Returns all runtime events captured across this session so far (HTTP, DNS, socket,
    /// command execution, and tapped `capture_calls` events).
    #[must_use]
    pub fn events(&self) -> &[EvalCapturedEvent] {
        self.ev.sandbox.as_ref().map_or(&[], |sb| &sb.events)
    }

    /// Updates per-call trace, call-capture, and HTTP mock policy on this persistent session.
    pub fn update_call_policy(
        &mut self,
        trace: crate::TraceConfig,
        capture_calls: Vec<String>,
        http_mocks: Vec<dexrs_plugin::EvalHttpMock>,
    ) {
        self.ev.policy.sandbox.trace = trace;
        self.ev.policy.sandbox.capture_calls = capture_calls;
        self.ev.policy.sandbox.http_mocks = http_mocks;
    }

    /// Package name of the emulated app: the override, the manifest's, or a default.
    #[must_use]
    pub fn package_name(&self) -> String {
        self.ev.effective_package_name()
    }

    /// Updates the emulated package name on this live session and its VFS.
    pub fn set_package_name(&mut self, pkg: impl Into<String>) {
        let pkg = pkg.into();
        self.ev.policy.sandbox.package_override = Some(pkg.clone());
        if let Some(sb) = self.ev.sandbox.as_mut() {
            sb.vfs.set_package_name(&pkg);
        }
    }

    /// What precedes the file name in the device path of the APK's native libraries.
    #[must_use]
    pub fn library_prefix(&self) -> String {
        self.ev.library_prefix()
    }

    /// Updates the emulated [`crate::DeviceProfile`] on this live session.
    pub fn set_device(&mut self, device: crate::DeviceProfile) {
        self.ev.policy.sandbox.device = device;
        if let Some(sb) = self.ev.sandbox.as_mut() {
            sb.vfs.set_sdk_int(device.sdk_int());
        }
    }

    /// Sets a system property of the emulated phone; an empty value hides it.
    pub fn set_system_property(&mut self, key: String, value: String) {
        self.ev.policy.sandbox.properties.insert(key, value);
    }

    /// Adds a wildcard class/package noop mock pattern to this live session.
    pub fn add_wildcard_mock(&mut self, pattern: impl Into<String>) {
        self.ev.policy.sandbox.wildcard_mocks.push(pattern.into());
    }

    /// Adds a declarative [`crate::MethodWire`] redirect to this live session.
    pub fn add_wire(&mut self, wire: crate::MethodWire) {
        self.ev.policy.sandbox.add_wire(wire);
    }

    /// Appends a canned offline HTTP response to this live session.
    pub fn add_http_mock(&mut self, mock: dexrs_plugin::EvalHttpMock) {
        self.ev.policy.sandbox.http_mocks.push(mock);
    }

    /// Marks `path` as pre-mounted read-only so [`Self::artifacts`] skips re-dumping it.
    pub fn mark_vfs_mounted(&mut self, path: &str) {
        if let Some(sb) = self.ev.sandbox.as_mut() {
            sb.vfs.mark_mounted(path);
        }
    }

    /// Hides `path` via a whiteout in the session's VFS.
    pub fn hide_vfs_path(&mut self, path: &str) {
        if let Some(sb) = self.ev.sandbox.as_mut() {
            sb.vfs.hide(path);
        }
    }

    /// Writes `data` to `path` in the session's VFS.
    pub fn vfs_write_bytes(&mut self, path: &str, data: &[u8]) -> bool {
        self.ev
            .sandbox
            .as_mut()
            .is_some_and(|sb| sb.vfs.write_bytes(path, data, false).is_ok())
    }

    /// Reads `path` from the session's VFS.
    #[must_use]
    pub fn vfs_read_bytes(&self, path: &str) -> Option<Vec<u8>> {
        self.ev
            .sandbox
            .as_ref()
            .and_then(|sb| sb.vfs.read_rc(path))
            .map(|b| b.to_vec())
    }

    /// Deletes `path` from the session's VFS.
    pub fn vfs_delete(&mut self, path: &str) -> bool {
        self.ev
            .sandbox
            .as_mut()
            .is_some_and(|sb| sb.vfs.delete(path))
    }

    /// Creates directory `path` (and parents) in the session's VFS.
    pub fn vfs_mkdirs(&mut self, path: &str) -> bool {
        self.ev
            .sandbox
            .as_mut()
            .is_some_and(|sb| sb.vfs.mkdirs(path))
    }

    /// Returns whether `path` exists in the session's VFS.
    #[must_use]
    pub fn vfs_exists(&self, path: &str) -> bool {
        self.ev
            .sandbox
            .as_ref()
            .is_some_and(|sb| sb.vfs.exists(path))
    }

    /// Lists direct children of directory `path` in the session's VFS.
    #[must_use]
    pub fn vfs_list_dir(&self, path: &str) -> Option<Vec<String>> {
        self.ev
            .sandbox
            .as_ref()
            .and_then(|sb| sb.vfs.list_dir(path))
    }

    /// Invokes `req.method` with `req.args` inside this live sandbox session, preserving heap
    /// objects, initialized classes, mutated statics, `SharedPreferences`, loaded native
    /// libraries, and any active Protocol v2 [`JdkSession`].
    #[must_use]
    pub fn call(&mut self, req: &EvalRequest) -> SandboxReport {
        self.call_with_constructed_args(req, &[])
    }

    /// Allocates a live sandbox `android.content.Context` object (`AndroidObj::Context`) on this
    /// session's heap and exports it as a JNI-referenced [`dexrs_plugin::WireValue`] usable across
    /// `dex.hook`, `dex.call`, and `runidbg` JNI callbacks.
    pub fn alloc_context_wire(&mut self) -> Option<dexrs_plugin::WireValue> {
        // Enough to build the runtime graph the context belongs to.
        const FUEL: u64 = 4096;
        let saved_fuel = self.ev.fuel.remaining();
        if saved_fuel < FUEL {
            self.ev.fuel = Fuel::new(FUEL);
        }
        let val = self.ev.alloc_sandbox_context().ok()?;
        let wire = self.ev.export_for_jni(&val, "Landroid/content/Context;");
        if saved_fuel < FUEL {
            self.ev.fuel = Fuel::new(saved_fuel);
        }
        Some(wire)
    }

    /// Runs a host-driven JNI callback closure against this live session's [`crate::JniVmView`]
    /// (for example when a unified `--script` invokes `emu.jniOnLoad` / `emu.call` directly at
    /// top level and native code calls back into Java). Preserves heap objects, initialized
    /// classes, mutated statics, VFS files, artifacts, hooks, and loaded libraries.
    pub fn with_jni_view<F, R>(
        &mut self,
        fuel_budget: u64,
        max_depth: usize,
        mocks: &[dexrs_plugin::EvalMock],
        use_jdk_helper: bool,
        f: F,
    ) -> R
    where
        F: FnOnce(&mut dyn crate::JniVmView) -> R,
    {
        self.ev.fuel = Fuel::new(fuel_budget);
        self.ev.policy.max_depth = max_depth.clamp(1, MAX_SANDBOX_DEPTH);
        self.ev.stack.clear();
        self.ev.call_stack.clear();
        self.ev.guards.clear();
        self.ev.pending_exception = None;
        self.ev.reflect_depth = 0;
        self.ev.wired_active.clear();
        self.ev.jni_bridge_depth += 1;
        if let Some(sb) = &mut self.ev.sandbox {
            sb.mocks.clone_from(&mocks.to_vec());
            sb.session = if use_jdk_helper {
                self.jdk_session
            } else {
                None
            };
        }
        let out = f(&mut self.ev);
        self.ev.jni_bridge_depth = self.ev.jni_bridge_depth.saturating_sub(1);
        if let Some(sb) = &mut self.ev.sandbox {
            sb.sched.bridge_stall = None;
        }
        out
    }

    /// Like [`Self::call`], but constructs live 0-arg instances (or sandbox `Context` objects,
    /// `"same_arg:<idx>"` aliases, `"save_new:<key>:<Lpkg/Cls;>"` saved handles, or
    /// `"reuse:<key>"` persisted handles) for the specified argument indices before invoking
    /// `req.method`.
    #[must_use]
    pub fn call_with_constructed_args(
        &mut self,
        req: &EvalRequest,
        construct_args: &[(usize, String)],
    ) -> SandboxReport {
        let budget = req.max_fuel;
        let max_depth = req.max_depth.clamp(1, MAX_SANDBOX_DEPTH);

        // Reset ONLY per-call transient state; preserve Heap, StaticStore, SharedPreferences,
        // Android objects, loaded_libs, active_session, hook_host, and jni_bridge.
        self.ev.fuel = Fuel::new(budget);
        self.ev.policy.max_depth = max_depth;
        self.ev.stack.clear();
        self.ev.call_stack.clear();
        self.ev.guards.clear();
        self.ev.pending_exception = None;
        self.ev.reflect_depth = 0;
        self.ev.wired_active.clear();
        self.ev.missing_env.clear();
        self.ev.effects = Effects::default();
        self.ev.init_log.clear();
        self.ev.receiver_log.clear();
        self.ev.jni_bridge_depth = 0;
        self.ev.last_jni_exception = None;
        self.ev.last_jni_mutations.clear();
        self.ev.caller_frame = req.caller.as_ref().map(StackFrame::from_override);

        let call_event_start = self.ev.sandbox.as_ref().map_or(0, |sb| sb.events.len());
        if let Some(sb) = &mut self.ev.sandbox {
            sb.mocks.clone_from(&req.mocks);
            sb.trace_calls = req.trace_calls;
            sb.trace.clear();
            sb.thrown_log.clear();
            sb.refusal_detail = None;
            sb.session = if req.use_jdk_helper {
                self.jdk_session
            } else {
                None
            };
        }

        let program = self.ev.cx.program;
        let outcome = run_sandbox_root_with_constructed(&mut self.ev, program, req, construct_args);
        // `attachBaseContext` just returned, or the entry point never attaches.
        let _ = self.ev.activate_initial_application();
        let fuel_used = budget.saturating_sub(self.ev.fuel.remaining());
        let mutated_statics = collect_mutated_statics(&self.ev, program);
        let trace = self
            .ev
            .sandbox
            .as_mut()
            .map_or_else(Vec::new, |s| std::mem::take(&mut s.trace));
        let refusal_detail = self
            .ev
            .sandbox
            .as_mut()
            .and_then(|s| s.refusal_detail.take());
        let mut missing_env = std::mem::take(&mut self.ev.missing_env);
        let (bridge_artifacts, bridge_events) = if let Some(bridge) = self.ev.jni_bridge {
            merge_missing_env(&mut missing_env, bridge.take_diagnostics());
            let artifacts = bridge.take_artifacts();
            // The search for DEX files may have failed.
            merge_missing_env(&mut missing_env, bridge.take_diagnostics());
            (artifacts, bridge.take_events())
        } else {
            (Vec::new(), Vec::new())
        };
        if let Some(sb) = self.ev.sandbox.as_mut() {
            for art in &bridge_artifacts {
                sb.vfs
                    .record_artifact(art.kind, art.path.clone(), art.bytes.clone());
            }
        }
        self.ev.flush_mapped_files_for_path(None);
        let mut artifacts = self
            .ev
            .sandbox
            .as_ref()
            .map_or_else(Vec::new, |s| s.vfs.all_artifacts());
        merge_artifacts(&mut artifacts, bridge_artifacts);
        let mut events = self
            .ev
            .sandbox
            .as_ref()
            .and_then(|sb| sb.events.get(call_event_start..))
            .map_or_else(Vec::new, <[EvalCapturedEvent]>::to_vec);
        for ev in bridge_events {
            if events.len() >= limits().events {
                break;
            }
            events.push(ev);
        }
        // Exceptions raised during this call (own bounded ring, never crowds out C2 events).
        if let Some(sb) = self.ev.sandbox.as_mut() {
            events.extend(sb.thrown_log.drain(..).map(|(_, ev)| ev));
        }

        let response = match outcome {
            Ok(SandboxRootResult::Void) => EvalResponse {
                status: EvalStatus::Void,
                value: None,
                threw_class: None,
                threw_message: None,
                stack_trace: Vec::new(),
                refusal: None,
                trace,
                mutated_statics,
                fuel_used,
            },
            Ok(SandboxRootResult::Value(w)) => EvalResponse {
                status: EvalStatus::Returned,
                value: Some(w),
                threw_class: None,
                threw_message: None,
                stack_trace: Vec::new(),
                refusal: None,
                trace,
                mutated_statics,
                fuel_used,
            },
            Err(refusal) => {
                if refusal.reason == Reason::Throws {
                    if let Some(exc_id) = self.ev.pending_exception.take() {
                        if let Some(info) = self.ev.heap.exception_info(exc_id) {
                            let frames = info
                                .stack
                                .iter()
                                .map(|f| f.to_string().into_boxed_str())
                                .collect();
                            return SandboxReport {
                                response: EvalResponse {
                                    status: EvalStatus::Threw,
                                    value: None,
                                    threw_class: Some(info.class),
                                    threw_message: info.message,
                                    stack_trace: frames,
                                    refusal: None,
                                    trace,
                                    mutated_statics,
                                    fuel_used,
                                },
                                missing_env,
                                artifacts,
                                events,
                            };
                        }
                    }
                }
                // `reason (detail): what exactly; at innermost VM frame`, plus any session /
                // helper detail; the full VM frame list goes to `stack_trace`.
                let mut msg = refusal.describe();
                if refusal.reason == Reason::Budget && self.ev.fuel.is_exhausted() {
                    let suggested = budget.saturating_mul(4).max(200_000_000);
                    let hint =
                        format!("fuel exhausted at {budget} (retry with --fuel {suggested})");
                    if msg.contains("fuel exhausted (raise --fuel)") {
                        msg = msg.replace("fuel exhausted (raise --fuel)", &hint);
                    } else if !msg.contains("retry with --fuel") {
                        msg.push_str(" (");
                        msg.push_str(&hint);
                        msg.push(')');
                    }
                }
                if let Some(extra) = refusal_detail {
                    if !msg.contains(&*extra) {
                        msg.push_str(" | ");
                        msg.push_str(&extra);
                    }
                }
                let frames = refusal
                    .note()
                    .map(|n| n.frames.into_iter().map(String::into_boxed_str).collect())
                    .unwrap_or_default();
                let msg = msg.into_boxed_str();
                EvalResponse {
                    status: EvalStatus::Refused,
                    value: None,
                    threw_class: None,
                    threw_message: None,
                    stack_trace: frames,
                    refusal: Some(msg),
                    trace,
                    mutated_statics,
                    fuel_used,
                }
            }
        };

        SandboxReport {
            response,
            missing_env,
            artifacts,
            events,
        }
    }
}

fn merge_missing_env(dst: &mut Vec<MissingEnv>, extra: Vec<MissingEnv>) {
    for entry in extra {
        if dst.len() >= MAX_MISSING_ENV {
            break;
        }
        if !dst.iter().any(|existing| {
            existing.kind == entry.kind
                && existing.class == entry.class
                && existing.name == entry.name
                && existing.descriptor == entry.descriptor
        }) {
            dst.push(entry);
        }
    }
}

fn merge_artifacts(dst: &mut Vec<EvalArtifact>, extra: Vec<EvalArtifact>) {
    for entry in extra {
        if dst.len() >= limits().artifacts {
            break;
        }
        if !dst
            .iter()
            .any(|existing| existing.kind == entry.kind && existing.path == entry.path)
        {
            dst.push(entry);
        }
    }
}
