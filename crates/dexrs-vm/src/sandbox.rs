//! Interactive sandbox execution engine (`docs/VM.md` §2–§3).
//!
//! [`eval_sandbox`] runs a single DEX method in [`EvalMode::Sandbox`](crate::EvalMode::Sandbox):
//! - Lazy per-run mutable static field storage ([`StaticStore::LazyMutable`]) with JVMS §5.5
//!   `<clinit>` execution on first class access and exported [`EvalStaticChange`]s.
//! - Protocol v2 stateful JVM session delegation ([`JdkSession`]) with RAII `SessionGuard`
//!   cleanup and [`Obj::Remote`] handle tracking.
//! - User-supplied [`EvalMock`] stubs checked before call/field dispatch.
//! - Read-only [`EvalApkContext`] hooks (`Context.getPackageName`, `Resources.getString`,
//!   `Context.getString`, `AssetManager.open`).
//! - Bounded call tracing (`EvalTraceEntry`, capped at [`MAX_TRACE_ENTRIES`]).
//! - Strict fuel and call-depth caps.

use std::collections::BTreeMap;
use std::rc::Rc;

use dexrs_ir::{Fuel, MethodIr};
use dexrs_model::{FieldId, InvokeKind, MethodId, Program, ProgramValue, TypeId};
use dexrs_plugin::{
    BuildStep, EvalApkContext, EvalArtifact, EvalCapturedEvent, EvalEventKind, EvalHttpMock,
    EvalMock, EvalRequest, EvalResponse, EvalStaticChange, EvalTraceEntry, JdkSession, MemberRef,
    SessionCall, SessionReply, SessionValue, WireArray, WireValue,
};

use crate::android_sandbox::{AndroidObj, AndroidSandboxState};
use crate::eval::{Evaluator, MethodNames};
use crate::policy::{
    DEFAULT_TRACE_LIMIT, DeviceProfile, JniBridgeHost, MethodWire, SandboxHookHost, SandboxPolicy,
    TraceConfig,
};
use crate::refusal::{EvalResult, Reason, Refusal, refuse};
use crate::session::SandboxSession;
use crate::statics::{ClinitState, StaticStore};
use crate::value::{
    ArrData, EvalValue, Exported, Obj, ObjId, Origin, ScratchObj, is_reference, wire_units,
};
use crate::vfs::{MAX_ZIP_ENTRY_BYTES, SandboxVfs};

/// Upper bound on sandbox fuel budget (`req.max_fuel` is clamped to this).
pub const MAX_SANDBOX_FUEL: u64 = 250_000_000;

/// Upper bound on sandbox call-stack depth (`req.max_depth` is clamped to `1..=MAX_SANDBOX_DEPTH`).
pub const MAX_SANDBOX_DEPTH: usize = 64;

/// Default upper bound on recorded [`EvalTraceEntry`] records per sandbox evaluation
/// (`8_192`; configurable via [`TraceConfig::limit`], where `None` is unlimited).
pub const MAX_TRACE_ENTRIES: usize = DEFAULT_TRACE_LIMIT;

/// Upper bound on recorded [`MissingEnv`] diagnostics per sandbox evaluation.
pub const MAX_MISSING_ENV: usize = 64;

/// Upper bound on recorded [`EvalCapturedEvent`] entries per sandbox session.
pub const MAX_CAPTURED_EVENTS: usize = 256;

/// Upper bound on raw `body` bytes retained for any single [`EvalCapturedEvent`] (256 KiB).
pub const MAX_CAPTURED_EVENT_BODY_BYTES: usize = 256 * 1024;

/// Upper bound on cumulative raw `body` bytes retained across all [`EvalCapturedEvent`]s in one
/// sandbox session (4 MiB).
pub const MAX_TOTAL_EVENT_BODY_BYTES: usize = 4 * 1024 * 1024;

/// Upper bound on UTF-8 byte length retained for [`EvalCapturedEvent::target`] (4 KiB).
pub const MAX_EVENT_TARGET_BYTES: usize = 4 * 1024;

/// Upper bound on UTF-8 byte length retained for [`EvalCapturedEvent::detail`] (8 KiB).
pub const MAX_EVENT_DETAIL_BYTES: usize = 8 * 1024;

/// Truncates `s` to at most `max_bytes` UTF-8 bytes on a valid character boundary.
#[must_use]
pub(crate) fn truncate_utf8_bytes(s: &str, max_bytes: usize) -> &str {
    if s.len() <= max_bytes {
        return s;
    }
    let mut end = max_bytes;
    while end > 0 && !s.is_char_boundary(end) {
        end -= 1;
    }
    s.get(..end).unwrap_or("")
}

fn bound_box_str(s: Box<str>, max_bytes: usize) -> Box<str> {
    if s.len() <= max_bytes {
        s
    } else {
        Box::from(truncate_utf8_bytes(&s, max_bytes))
    }
}

/// Maximum superclass chain depth walked during lazy `<clinit>` initialization.
pub const MAX_SUPERCLASS_DEPTH: usize = 64;

/// Kind of missing environment symbol encountered during [`EvalMode::Sandbox`](crate::EvalMode::Sandbox)
/// execution.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum MissingEnvKind {
    /// Unmodelled or unavailable Java/Android method.
    Method,
    /// Native (`ACC_NATIVE`) method with no DEX implementation.
    NativeMethod,
    /// Unmodelled or unavailable static field.
    StaticField,
    /// Unmodelled or unavailable instance field.
    InstanceField,
}

/// Structured diagnostic for a missing environment method or field encountered during
/// [`EvalMode::Sandbox`](crate::EvalMode::Sandbox) execution.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MissingEnv {
    /// Whether the missing symbol is a regular method, native method, static field, or instance field.
    pub kind: MissingEnvKind,
    /// Declaring or target class descriptor (for example `"Landroid/provider/Settings$Secure;"`).
    pub class: String,
    /// Member name (for example `"getString"`).
    pub name: String,
    /// Method proto descriptor or field type descriptor.
    pub descriptor: String,
    /// Short explanation of why execution could not proceed.
    pub reason: String,
    /// Calling method signature (`Lclass;->name(desc)`) when available from the call stack.
    pub caller: Option<String>,
    /// Suggested CLI `--mock` flag to unblock execution.
    pub suggested_mock: String,
}

/// Extended interactive sandbox execution request supporting [`SandboxPolicy`]
/// (declarative [`MethodWire`] redirects, device profile, and silent logging toggle), an
/// optional [`SandboxHookHost`] callback, and an optional [`JniBridgeHost`] native bridge.
pub struct SandboxRequest<'h> {
    /// Base evaluation request (target method, arguments, mocks, limits, trace, caller).
    pub eval: EvalRequest,
    /// Sandbox-specific policy options (method wires, silent logging, `min_sdk`, device profile).
    pub policy: SandboxPolicy,
    /// Optional external method hook host consulted before dispatch in `EvalMode::Sandbox`.
    pub hook_host: Option<&'h mut dyn SandboxHookHost>,
    /// Optional external native-code bridge (for example `runidbg`) for `System.loadLibrary`
    /// and `ACC_NATIVE` invocations in `EvalMode::Sandbox`.
    pub jni_bridge: Option<&'h mut dyn JniBridgeHost>,
}

impl<'h> SandboxRequest<'h> {
    /// Wraps an [`EvalRequest`] with [`SandboxPolicy::default`] and no hook host or JNI bridge.
    #[must_use]
    pub fn new(eval: EvalRequest) -> Self {
        Self {
            eval,
            policy: SandboxPolicy::default(),
            hook_host: None,
            jni_bridge: None,
        }
    }

    /// Replaces the [`SandboxPolicy`] applied during this sandbox evaluation.
    #[must_use]
    pub fn with_policy(mut self, policy: SandboxPolicy) -> Self {
        self.policy = policy;
        self
    }

    /// Adds one declarative [`MethodWire`] redirect (`target -> replacement`).
    #[must_use]
    pub fn with_method_wire(mut self, wire: MethodWire) -> Self {
        self.policy.add_wire(wire);
        self
    }

    /// Enables or disables default silent logging stubs (`android.util.Log`, `System.out`/`err`).
    #[must_use]
    pub const fn with_silent_logging(mut self, enabled: bool) -> Self {
        self.policy.silent_logging = enabled;
        self
    }

    /// Sets the effective Android API level (`min_sdk`) for sandbox JDK emulation.
    #[must_use]
    pub const fn with_min_sdk(mut self, min_sdk: u32) -> Self {
        self.policy.min_sdk = min_sdk;
        self
    }

    /// Sets the emulated Android [`DeviceProfile`] for `android.os.Build` and `Settings.Secure`.
    #[must_use]
    pub const fn with_device(mut self, device: DeviceProfile) -> Self {
        self.policy.device = device;
        self
    }

    /// Sets the [`TraceConfig`] governing call-trace limits and pre-buffer filters.
    #[must_use]
    pub fn with_trace(mut self, trace: TraceConfig) -> Self {
        self.policy.trace = trace;
        self
    }

    /// Configures method descriptor/substring patterns tapped into [`SandboxReport::events`].
    #[must_use]
    pub fn with_capture_calls(mut self, capture_calls: Vec<String>) -> Self {
        self.policy.capture_calls = capture_calls;
        self
    }

    /// Configures canned offline HTTP responses served by `HttpURLConnection` in sandbox mode.
    #[must_use]
    pub fn with_http_mocks(mut self, http_mocks: Vec<EvalHttpMock>) -> Self {
        self.policy.http_mocks = http_mocks;
        self
    }

    /// Attaches an external [`SandboxHookHost`] callback for method interception.
    #[must_use]
    pub fn with_hook_host(mut self, host: &'h mut dyn SandboxHookHost) -> Self {
        self.hook_host = Some(host);
        self
    }

    /// Attaches an external [`JniBridgeHost`] for `System.loadLibrary` and `ACC_NATIVE` calls.
    #[must_use]
    pub fn with_jni_bridge(mut self, bridge: &'h mut dyn JniBridgeHost) -> Self {
        self.jni_bridge = Some(bridge);
        self
    }
}

/// Rich outcome of a sandbox evaluation, combining [`EvalResponse`] with structured
/// [`MissingEnv`] diagnostics, captured [`EvalArtifact`] payloads, and captured
/// [`EvalCapturedEvent`] records.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SandboxReport {
    /// Standard evaluation response (status, value, exception, trace, mutated statics, fuel).
    pub response: EvalResponse,
    /// Deduplicated, bounded (`<= MAX_MISSING_ENV`) missing-environment diagnostics.
    pub missing_env: Vec<MissingEnv>,
    /// Binary artifacts captured during sandbox execution (dropped VFS files and dynamically
    /// loaded stage-2 DEX/JAR payloads).
    pub artifacts: Vec<EvalArtifact>,
    /// Offline C2, DNS, socket, command-exec, and tapped-call events captured during this call.
    pub events: Vec<EvalCapturedEvent>,
}

/// Decodes Java `\uXXXX` Unicode escape sequences anywhere in `input`, combining valid UTF-16
/// surrogate pairs (`\uD800`–`\uDBFF` immediately followed by `\uDC00`–`\uDFFF`) into single
/// Unicode scalar values.
///
/// All other characters and non-`\u` backslashes (such as `\n`, `\\`, or a trailing `\`) are
/// preserved verbatim. Returns `Err` on a malformed `\u` escape (fewer than 4 hex digits or
/// non-hex characters) or an unpaired high/low UTF-16 surrogate.
pub fn unescape_java_unicode(input: &str) -> Result<String, String> {
    if !input.contains("\\u") {
        return Ok(input.to_owned());
    }
    let bytes = input.as_bytes();
    let mut out = String::with_capacity(input.len());
    let mut i = 0;
    while let Some(&b) = bytes.get(i) {
        if b == b'\\' && bytes.get(i + 1) == Some(&b'u') {
            let code = parse_hex_u16(bytes, i + 2)?;
            let start = i;
            i += 6;
            if (0xD800..=0xDBFF).contains(&code) {
                if bytes.get(i) != Some(&b'\\') || bytes.get(i + 1) != Some(&b'u') {
                    return Err(format!(
                        "unpaired high surrogate \\u{code:04x} at byte offset {start}"
                    ));
                }
                let low = parse_hex_u16(bytes, i + 2)?;
                if !(0xDC00..=0xDFFF).contains(&low) {
                    return Err(format!(
                        "expected low surrogate after \\u{code:04x} at byte offset {start}, got \\u{low:04x}"
                    ));
                }
                i += 6;
                let cp = 0x1_0000 + ((u32::from(code) - 0xD800) << 10) + (u32::from(low) - 0xDC00);
                let ch = char::from_u32(cp).ok_or_else(|| {
                    format!(
                        "invalid surrogate pair \\u{code:04x}\\u{low:04x} at byte offset {start}"
                    )
                })?;
                out.push(ch);
            } else if (0xDC00..=0xDFFF).contains(&code) {
                return Err(format!(
                    "unpaired low surrogate \\u{code:04x} at byte offset {start}"
                ));
            } else {
                let ch = char::from_u32(u32::from(code)).ok_or_else(|| {
                    format!("invalid unicode scalar \\u{code:04x} at byte offset {start}")
                })?;
                out.push(ch);
            }
        } else {
            let Some(ch) = input.get(i..).and_then(|s| s.chars().next()) else {
                break;
            };
            out.push(ch);
            i += ch.len_utf8();
        }
    }
    Ok(out)
}

fn parse_hex_u16(bytes: &[u8], start: usize) -> Result<u16, String> {
    let Some(slice) = bytes.get(start..start.saturating_add(4)) else {
        return Err(format!(
            "malformed \\u escape at byte offset {}: expected 4 hex digits",
            start.saturating_sub(2)
        ));
    };
    let mut acc: u16 = 0;
    for &b in slice {
        let digit = match b {
            b'0'..=b'9' => u16::from(b - b'0'),
            b'a'..=b'f' => u16::from(b - b'a') + 10,
            b'A'..=b'F' => u16::from(b - b'A') + 10,
            _ => {
                return Err(format!(
                    "malformed \\u escape at byte offset {}: invalid hex digit",
                    start.saturating_sub(2)
                ));
            }
        };
        acc = (acc << 4) | digit;
    }
    Ok(acc)
}

/// Encodes every non-ASCII or control character in `input` using lowercase UTF-16 `\uXXXX`
/// escapes while preserving printable ASCII (`0x20..=0x7E`) verbatim.
#[must_use]
pub fn escape_non_ascii_unicode(input: &str) -> String {
    use std::fmt::Write as _;

    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        let code = ch as u32;
        if (0x20..=0x7E).contains(&code) {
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

/// Builds a ready-to-paste CLI `--mock` suggestion for a missing environment symbol.
#[must_use]
pub(crate) fn suggest_mock(
    kind: MissingEnvKind,
    class: &str,
    name: &str,
    descriptor: &str,
) -> String {
    match kind {
        MissingEnvKind::Method | MissingEnvKind::NativeMethod => {
            let ret = descriptor
                .rsplit_once(')')
                .map_or("Ljava/lang/Object;", |(_, r)| r);
            let val = default_mock_value_for_member(class, name, ret);
            format!("--mock '{class}->{name}{descriptor}={val}'")
        }
        MissingEnvKind::StaticField | MissingEnvKind::InstanceField => {
            let val = default_mock_value_for_type(descriptor);
            format!("--mock '{class}->{name}:{descriptor}={val}'")
        }
    }
}

fn default_mock_value_for_member(class: &str, name: &str, ret: &str) -> String {
    if class == "Landroid/provider/Settings$Secure;"
        && name == "getString"
        && ret == "Ljava/lang/String;"
    {
        return "str:0000000000000000".to_owned();
    }
    default_mock_value_for_type(ret)
}

fn default_mock_value_for_type(ty: &str) -> String {
    match ty {
        "V" => "void".to_owned(),
        "Z" => "false".to_owned(),
        "B" => "b:0".to_owned(),
        "S" => "s:0".to_owned(),
        "C" => "c:0".to_owned(),
        "I" => "0".to_owned(),
        "J" => "j:0".to_owned(),
        "F" => "f:0.0".to_owned(),
        "D" => "d:0.0".to_owned(),
        "Ljava/lang/String;" => "str:".to_owned(),
        "[B" => "bytes:hex:".to_owned(),
        "[I" => "ints:".to_owned(),
        "[J" => "longs:".to_owned(),
        "[S" => "shorts:".to_owned(),
        "[C" => "chars:".to_owned(),
        "[Z" => "booleans:".to_owned(),
        "[F" => "floats:".to_owned(),
        "[D" => "doubles:".to_owned(),
        "[Ljava/lang/String;" => "strings:".to_owned(),
        other if is_reference(other) => format!("null:{other}"),
        _ => "0".to_owned(),
    }
}

/// RAII guard for an open Protocol v2 JVM session: guarantees [`JdkSession::close_session`]
/// is called when the sandbox evaluation ends, even on fuel exhaustion or exception unwind.
pub(crate) struct SessionGuard<'a> {
    host: &'a dyn JdkSession,
    id: u64,
}

impl SessionGuard<'_> {
    /// The open session's identifier.
    #[must_use]
    pub const fn id(&self) -> u64 {
        self.id
    }
}

impl Drop for SessionGuard<'_> {
    fn drop(&mut self) {
        let _ = self.host.close_session(self.id);
    }
}

/// Initial deterministic virtual wall-clock timestamp in milliseconds (`2025-01-01T00:00:00Z`).
pub const INITIAL_VIRTUAL_CLOCK_MS: i64 = 1_735_689_600_000;

/// Initial deterministic virtual monotonic uptime in milliseconds.
pub const INITIAL_VIRTUAL_UPTIME_MS: i64 = 10_000;

/// Per-session state attached to an [`Evaluator`] while executing in [`EvalMode::Sandbox`].
pub(crate) struct SandboxState<'a> {
    /// Isolated per-session mutable static storage and lazy `<clinit>` table.
    pub statics: StaticStore<'static>,
    /// Optional Protocol v2 stateful JVM session host (only set when `use_jdk_helper` is true).
    pub session: Option<&'a dyn JdkSession>,
    /// Lazily opened session guard, closed on drop.
    pub active_session: Option<SessionGuard<'a>>,
    /// Optional read-only APK context.
    pub apk_ctx: Option<&'a dyn EvalApkContext>,
    /// User-supplied method and field mocks for the active call.
    pub mocks: Vec<EvalMock>,
    /// Whether call tracing is enabled for the active call.
    pub trace_calls: bool,
    /// Recorded call trace entries (bounded to [`MAX_TRACE_ENTRIES`]).
    pub trace: Vec<EvalTraceEntry>,
    /// Rich refusal message recorded by session/sandbox failures.
    pub refusal_detail: Option<Box<str>>,
    /// Sandbox-only Android framework objects, persistent `SharedPreferences`, and loaded libs.
    pub android: AndroidSandboxState,
    /// In-memory virtual filesystem and dynamic DEX/JAR artifact store.
    pub vfs: SandboxVfs,
    /// Deterministic monotonic virtual wall-clock timestamp in milliseconds.
    pub clock_ms: i64,
    /// Deterministic monotonic virtual uptime timestamp in milliseconds.
    pub uptime_ms: i64,
    /// Session-wide captured runtime events (bounded by [`MAX_CAPTURED_EVENTS`]).
    pub events: Vec<EvalCapturedEvent>,
    /// Cumulative raw `body` bytes retained across `events` (bounded by [`MAX_TOTAL_EVENT_BODY_BYTES`]).
    pub event_body_bytes: usize,
    /// Persistent named heap objects saved via `"save_new:<key>:<Lpkg/Cls;>"` and retrieved via
    /// `"reuse:<key>"` across [`SandboxSession::call`](crate::SandboxSession::call) invocations.
    pub saved_objects: BTreeMap<String, ObjId>,
}

impl<'a> SandboxState<'a> {
    pub(crate) fn new(
        session: Option<&'a dyn JdkSession>,
        apk_ctx: Option<&'a dyn EvalApkContext>,
        mocks: Vec<EvalMock>,
        trace_calls: bool,
    ) -> Self {
        let pkg = apk_ctx
            .and_then(|ctx| ctx.package_name())
            .unwrap_or("com.example.app");
        Self {
            statics: StaticStore::lazy_mutable(),
            session,
            active_session: None,
            apk_ctx,
            mocks,
            trace_calls,
            trace: Vec::new(),
            refusal_detail: None,
            android: AndroidSandboxState::default(),
            vfs: SandboxVfs::new(pkg),
            clock_ms: INITIAL_VIRTUAL_CLOCK_MS,
            uptime_ms: INITIAL_VIRTUAL_UPTIME_MS,
            events: Vec::new(),
            event_body_bytes: 0,
            saved_objects: BTreeMap::new(),
        }
    }

    /// Records a bounded runtime event into `self.events`, enforcing [`MAX_CAPTURED_EVENTS`],
    /// [`MAX_EVENT_TARGET_BYTES`], [`MAX_EVENT_DETAIL_BYTES`], [`MAX_CAPTURED_EVENT_BODY_BYTES`],
    /// and [`MAX_TOTAL_EVENT_BODY_BYTES`].
    ///
    /// Returns the index of the recorded event in `self.events`, or `None` when the event cap
    /// has already been reached.
    pub(crate) fn record_event(
        &mut self,
        kind: EvalEventKind,
        target: impl Into<Box<str>>,
        detail: impl Into<Box<str>>,
        body: Option<Vec<u8>>,
    ) -> Option<usize> {
        if self.events.len() >= MAX_CAPTURED_EVENTS {
            return None;
        }
        let bounded_body = body.and_then(|mut b| {
            if b.len() > MAX_CAPTURED_EVENT_BODY_BYTES {
                b.truncate(MAX_CAPTURED_EVENT_BODY_BYTES);
            }
            if b.is_empty() {
                return Some(b);
            }
            let rem = MAX_TOTAL_EVENT_BODY_BYTES.saturating_sub(self.event_body_bytes);
            if rem == 0 {
                return None;
            }
            if b.len() > rem {
                b.truncate(rem);
            }
            self.event_body_bytes = self.event_body_bytes.saturating_add(b.len());
            Some(b)
        });
        let idx = self.events.len();
        self.events.push(EvalCapturedEvent {
            kind,
            target: bound_box_str(target.into(), MAX_EVENT_TARGET_BYTES),
            detail: bound_box_str(detail.into(), MAX_EVENT_DETAIL_BYTES),
            body: bounded_body,
        });
        Some(idx)
    }

    /// Updates the `target` (when `Some`) and `detail` (when `Some`) of an already-recorded
    /// event at `idx`, enforcing [`MAX_EVENT_TARGET_BYTES`] and [`MAX_EVENT_DETAIL_BYTES`]
    /// without panicking.
    pub(crate) fn update_event(&mut self, idx: usize, target: Option<&str>, detail: Option<&str>) {
        let Some(ev) = self.events.get_mut(idx) else {
            return;
        };
        if let Some(t) = target {
            ev.target = Box::from(truncate_utf8_bytes(t, MAX_EVENT_TARGET_BYTES));
        }
        if let Some(d) = detail {
            ev.detail = Box::from(truncate_utf8_bytes(d, MAX_EVENT_DETAIL_BYTES));
        }
    }

    /// Appends `slice` incrementally to the `body` of an already-recorded event at `idx` in
    /// `O(slice.len())` time, enforcing [`MAX_CAPTURED_EVENT_BODY_BYTES`] and
    /// [`MAX_TOTAL_EVENT_BODY_BYTES`].
    pub(crate) fn append_event_body(&mut self, idx: usize, slice: &[u8]) {
        if slice.is_empty() {
            return;
        }
        let Some(ev) = self.events.get_mut(idx) else {
            return;
        };
        let cur_len = ev.body.as_ref().map_or(0, Vec::len);
        let rem_event = MAX_CAPTURED_EVENT_BODY_BYTES.saturating_sub(cur_len);
        let rem_total = MAX_TOTAL_EVENT_BODY_BYTES.saturating_sub(self.event_body_bytes);
        let take = slice.len().min(rem_event).min(rem_total);
        if take == 0 {
            return;
        }
        let Some(accepted) = slice.get(..take) else {
            return;
        };
        ev.body
            .get_or_insert_with(Vec::new)
            .extend_from_slice(accepted);
        self.event_body_bytes = self.event_body_bytes.saturating_add(accepted.len());
    }

    /// Reads the current virtual wall-clock milliseconds and advances both clocks by 1 ms.
    pub(crate) fn next_wall_ms(&mut self) -> i64 {
        let now = self.clock_ms;
        self.clock_ms = self.clock_ms.saturating_add(1);
        self.uptime_ms = self.uptime_ms.saturating_add(1);
        now
    }

    /// Reads the current virtual nanosecond timestamp and advances both clocks by 1 ms (`1_000_000` ns).
    pub(crate) fn next_nano_time(&mut self) -> i64 {
        let now = self.clock_ms.saturating_mul(1_000_000);
        self.clock_ms = self.clock_ms.saturating_add(1);
        self.uptime_ms = self.uptime_ms.saturating_add(1);
        now
    }

    /// Reads the current virtual uptime milliseconds and advances both clocks by 1 ms.
    pub(crate) fn next_uptime_ms(&mut self) -> i64 {
        let now = self.uptime_ms;
        self.clock_ms = self.clock_ms.saturating_add(1);
        self.uptime_ms = self.uptime_ms.saturating_add(1);
        now
    }

    /// Advances the virtual clocks by `delta_ms` (clamped to `>= 0`).
    pub(crate) fn advance_clock_ms(&mut self, delta_ms: i64) {
        if delta_ms > 0 {
            self.clock_ms = self.clock_ms.saturating_add(delta_ms);
            self.uptime_ms = self.uptime_ms.saturating_add(delta_ms);
        }
    }

    /// Lazily opens the Protocol v2 session if not already open, returning `(host, session_id)`.
    fn ensure_session(&mut self) -> Result<(&'a dyn JdkSession, u64), dexrs_plugin::JdkFailure> {
        let Some(host) = self.session else {
            return Err(dexrs_plugin::JdkFailure::new("no JdkSession configured"));
        };
        if let Some(guard) = &self.active_session {
            return Ok((host, guard.id()));
        }
        let id = host.open_session()?;
        self.active_session = Some(SessionGuard { host, id });
        Ok((host, id))
    }
}

/// Evaluates `req.method` interactively in [`EvalMode::Sandbox`](crate::EvalMode::Sandbox)
/// (`docs/VM.md` §2–§3).
///
/// Any Protocol v2 [`JdkSession`] opened during execution is guaranteed to be closed via RAII
/// before this function returns, regardless of normal return, uncaught exception, or budget
/// exhaustion.
#[must_use]
pub fn eval_sandbox(
    program: &Program<'_>,
    lift: &(dyn Fn(MethodId, &mut Fuel) -> Option<MethodIr> + Sync),
    session: Option<&dyn JdkSession>,
    apk_ctx: Option<&dyn EvalApkContext>,
    req: &EvalRequest,
) -> EvalResponse {
    eval_sandbox_report(
        program,
        lift,
        session,
        apk_ctx,
        SandboxRequest::new(req.clone()),
    )
    .response
}

/// Evaluates `req.eval.method` interactively in [`EvalMode::Sandbox`](crate::EvalMode::Sandbox)
/// with custom [`SandboxPolicy`], optional [`SandboxHookHost`], and structured [`MissingEnv`]
/// diagnostics returned in [`SandboxReport`].
///
/// Any Protocol v2 [`JdkSession`] opened during execution is guaranteed to be closed via RAII
/// before this function returns, regardless of normal return, uncaught exception, or budget
/// exhaustion.
#[must_use]
pub fn eval_sandbox_report(
    program: &Program<'_>,
    lift: &(dyn Fn(MethodId, &mut Fuel) -> Option<MethodIr> + Sync),
    session: Option<&dyn JdkSession>,
    apk_ctx: Option<&dyn EvalApkContext>,
    req: SandboxRequest<'_>,
) -> SandboxReport {
    let SandboxRequest {
        eval: eval_req,
        policy: sandbox_policy,
        mut hook_host,
        mut jni_bridge,
    } = req;
    let mut sess = SandboxSession::new(program, lift, session, apk_ctx, sandbox_policy);
    if let Some(host) = hook_host.as_mut() {
        sess = sess.with_hook_host(host);
    }
    if let Some(bridge) = jni_bridge.as_mut() {
        sess = sess.with_jni_bridge(bridge);
    }
    sess.call(&eval_req)
}

pub(crate) enum SandboxRootResult {
    Void,
    Value(WireValue),
}

pub(crate) fn run_sandbox_root_with_constructed(
    ev: &mut Evaluator<'_, '_>,
    program: &Program<'_>,
    req: &EvalRequest,
    construct_args: &[(usize, String)],
) -> EvalResult<SandboxRootResult> {
    let names = ev.names(req.method)?;
    let kind = if let Some((cd, idx)) = program.method_def(req.method) {
        if let Some(md) = cd.methods.get(idx) {
            if md.access.is_static() {
                InvokeKind::Static
            } else if md.is_direct {
                InvokeKind::Direct
            } else {
                InvokeKind::Virtual
            }
        } else {
            InvokeKind::Static
        }
    } else if req.args.len() == names.params.len() {
        InvokeKind::Static
    } else if &*names.name == "<init>" {
        InvokeKind::Direct
    } else {
        InvokeKind::Virtual
    };

    let mut args = Vec::with_capacity(req.args.len());
    for (i, w) in req.args.iter().enumerate() {
        if let Some((_, cls_desc)) = construct_args.iter().find(|(idx, _)| *idx == i) {
            let val = if cls_desc == "Landroid/content/Context;" {
                ev.alloc_sandbox_context()?
            } else if let Some(existing_idx) = cls_desc
                .strip_prefix("same_arg:")
                .and_then(|s| s.parse::<usize>().ok())
            {
                args.get(existing_idx)
                    .cloned()
                    .ok_or(Refusal::new(Reason::Unmodelled, "same_arg index"))?
            } else if let Some(rest) = cls_desc.strip_prefix("save_new:") {
                let Some((key, target_cls)) = rest.split_once(':') else {
                    return refuse(Reason::Unmodelled, "save_new syntax");
                };
                if key.is_empty() || target_cls.is_empty() {
                    return refuse(Reason::Unmodelled, "save_new empty key or class");
                }
                let constructed = if target_cls == "Landroid/content/Context;" {
                    ev.alloc_sandbox_context()?
                } else {
                    ev.construct_zero_arg_instance(target_cls)?
                };
                let EvalValue::Ref(id) = constructed else {
                    return refuse(Reason::Unmodelled, "save_new non-object");
                };
                if let Some(sb) = ev.sandbox.as_mut() {
                    sb.saved_objects.insert(key.to_owned(), id);
                }
                constructed
            } else if let Some(key) = cls_desc.strip_prefix("reuse:") {
                let Some(id) = ev
                    .sandbox
                    .as_ref()
                    .and_then(|sb| sb.saved_objects.get(key).copied())
                else {
                    return refuse(Reason::Unmodelled, "reuse key not found");
                };
                if ev.heap.get(id).is_none() {
                    return refuse(Reason::Unmodelled, "reuse dangling object");
                }
                EvalValue::Ref(id)
            } else {
                ev.construct_zero_arg_instance(cls_desc)?
            };
            args.push(val);
            continue;
        }
        let slot = u16::try_from(i).map_err(|_| Refusal::new(Reason::Unmodelled, "arity"))?;
        ev.charge(wire_units(w) as u64)?;
        let origin = Origin::Arg {
            slot,
            writable: true,
        };
        args.push(ev.import(w, origin)?);
    }

    // Ensure the target program class is initialized before running an instance method too.
    if let Some((cd, _)) = program.method_def(req.method) {
        ev.ensure_clinit(cd.ty)?;
    }

    let out = ev.invoke_inner(kind, req.method, &args)?;
    let Some(v) = out else {
        return Ok(SandboxRootResult::Void);
    };
    let ret = names.ret.clone();
    let limit = usize::try_from(ev.fuel.remaining()).unwrap_or(usize::MAX);
    match ev.heap.export_bounded(&v, &ret, limit) {
        Exported::Value(w, units) => {
            ev.charge(units as u64)?;
            Ok(SandboxRootResult::Value(w))
        }
        Exported::OverLimit if limit < crate::value::EXPORT_LIMIT => Err(Refusal::budget()),
        Exported::Unrepresentable | Exported::OverLimit => {
            refuse(Reason::Unrepresentable, "unrepresentable return value")
        }
    }
}

/// Exports all static fields mutated during a sandbox evaluation.
pub(crate) fn collect_mutated_statics(
    ev: &Evaluator<'_, '_>,
    program: &Program<'_>,
) -> Vec<EvalStaticChange> {
    let Some(sb) = &ev.sandbox else {
        return Vec::new();
    };
    let s = program.symbols();
    let mut out = Vec::new();
    for (field_id, eval_val) in sb.statics.mutated_fields() {
        let Some(fs) = s.get_field(field_id) else {
            continue;
        };
        let class_desc = s.type_desc(fs.class);
        let name = s.get_string(fs.name).unwrap_or("?");
        let ty_desc = s.type_desc(fs.ty);
        let field = format!("{class_desc}->{name}:{ty_desc}").into_boxed_str();
        let value = ev
            .heap
            .export(eval_val, ty_desc)
            .unwrap_or_else(|| WireValue::Unknown {
                ty: ty_desc.into(),
                receiver: false,
            });
        out.push(EvalStaticChange { field, value });
    }
    out
}

/// Decodes Modified UTF-8 (DEX string encoding) to UTF-16 code units, preserving lone
/// surrogates and embedded NUL (`0xC0 0x80`).
fn decode_mutf8(bytes: &[u8]) -> Vec<u16> {
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while let Some(&b0) = bytes.get(i) {
        if b0 < 0x80 {
            out.push(u16::from(b0));
            i += 1;
        } else if b0 & 0xE0 == 0xC0 {
            let b1 = bytes.get(i + 1).copied().unwrap_or(0x80);
            let unit = (u16::from(b0 & 0x1F) << 6) | u16::from(b1 & 0x3F);
            out.push(unit);
            i += 2;
        } else if b0 & 0xF0 == 0xE0 {
            let b1 = bytes.get(i + 1).copied().unwrap_or(0x80);
            let b2 = bytes.get(i + 2).copied().unwrap_or(0x80);
            let unit =
                (u16::from(b0 & 0x0F) << 12) | (u16::from(b1 & 0x3F) << 6) | u16::from(b2 & 0x3F);
            out.push(unit);
            i += 3;
        } else {
            // Unexpected 4-byte sequence: decode defensively via UTF-8 replacement.
            out.push(0xFFFD);
            i += 1;
        }
    }
    out
}

/// Converts a DEX [`ProgramValue`] static initializer to an [`EvalValue`].
fn program_value_to_eval(
    ev: &mut Evaluator<'_, '_>,
    desc: &str,
    v: &ProgramValue,
) -> EvalResult<EvalValue> {
    let s = ev.cx.program.symbols();
    Ok(match (desc, v) {
        ("Z", ProgramValue::Boolean(b)) => EvalValue::I32(i32::from(*b)),
        ("B", ProgramValue::Byte(b)) => EvalValue::I32(i32::from(*b)),
        ("S", ProgramValue::Short(x)) => EvalValue::I32(i32::from(*x)),
        ("C", ProgramValue::Char(c)) => EvalValue::I32(i32::from(*c)),
        ("I", ProgramValue::Int(x)) => EvalValue::I32(*x),
        ("J", ProgramValue::Long(x)) => EvalValue::I64(*x),
        ("F", ProgramValue::Float(x)) => EvalValue::float(*x),
        ("D", ProgramValue::Double(x)) => EvalValue::double(*x),
        ("Ljava/lang/String;", ProgramValue::String(id)) => {
            if let Some(raw) = s.get_string_mutf8(*id) {
                ev.charge(raw.len() as u64)?;
                let units = decode_mutf8(raw);
                ev.heap.string(units)?
            } else {
                EvalValue::Null
            }
        }
        ("Ljava/lang/Class;", ProgramValue::Type(t)) => EvalValue::Class(Rc::from(s.type_desc(*t))),
        (_, ProgramValue::Null) => EvalValue::Null,
        _ => default_eval_of(desc),
    })
}

/// Default zero/null [`EvalValue`] for field descriptor `desc`.
pub(crate) fn default_eval_of(desc: &str) -> EvalValue {
    match desc.as_bytes().first() {
        Some(b'J' | b'D') => EvalValue::I64(0),
        Some(b'L' | b'[') => EvalValue::Null,
        _ => EvalValue::I32(0),
    }
}

/// Compact summary of one [`EvalValue`] for call tracing.
fn summarize_val(heap: &crate::value::Heap, v: &EvalValue) -> String {
    match v {
        EvalValue::I32(n) => n.to_string(),
        EvalValue::I64(n) => format!("{n}L"),
        EvalValue::Null => "null".to_owned(),
        EvalValue::Class(c) => format!("{c}.class"),
        EvalValue::Opaque(_) => "<opaque>".to_owned(),
        EvalValue::Par(_) => "<par>".to_owned(),
        EvalValue::Ref(id) => match heap.get(*id) {
            Some(Obj::Str(u)) => {
                let prefix_units = u.get(..u.len().min(50)).unwrap_or(&[]);
                let text = String::from_utf16_lossy(prefix_units);
                if u.len() > 50 || text.chars().count() > 24 {
                    let prefix: String = text.chars().take(24).collect();
                    format!("\"{prefix}...\"")
                } else {
                    format!("\"{text}\"")
                }
            }
            Some(Obj::Array(a)) => format!("{}[{}]", a.ty, a.data.len()),
            Some(Obj::Remote { handle, class }) => format!("remote#{handle}({class})"),
            Some(Obj::Exception { class, .. }) => format!("exc({class})"),
            Some(other) => format!("obj({})", other.class()),
            None => "dangling".to_owned(),
        },
    }
}

/// Compact summary of call arguments for call tracing.
fn summarize_args(heap: &crate::value::Heap, args: &[EvalValue]) -> Box<str> {
    let mut out = String::new();
    for (i, a) in args.iter().enumerate() {
        if i > 0 {
            out.push_str(", ");
        }
        if out.len() > 112 {
            out.push_str("...");
            break;
        }
        out.push_str(&summarize_val(heap, a));
    }
    out.into_boxed_str()
}

/// Extracts bounded raw bytes (`byte[]` or UTF-8 `String`) for `EvalEventKind::CallCapture`.
fn extract_capture_body(heap: &crate::value::Heap, v: &EvalValue) -> Option<Vec<u8>> {
    let EvalValue::Ref(id) = v else {
        return None;
    };
    match heap.get(*id)? {
        Obj::Array(a) => {
            let ArrData::B(bytes) = &a.data else {
                return None;
            };
            Some(
                bytes
                    .iter()
                    .take(MAX_CAPTURED_EVENT_BODY_BYTES)
                    .map(|&b| b as u8)
                    .collect(),
            )
        }
        Obj::Str(units) => {
            let prefix = units
                .get(..units.len().min(MAX_CAPTURED_EVENT_BODY_BYTES))
                .unwrap_or(&[]);
            let text = String::from_utf16_lossy(prefix);
            let keep_len = truncate_utf8_bytes(&text, MAX_CAPTURED_EVENT_BODY_BYTES).len();
            let mut bytes = text.into_bytes();
            bytes.truncate(keep_len);
            Some(bytes)
        }
        _ => None,
    }
}

impl Evaluator<'_, '_> {
    /// Whether this evaluator is running in [`EvalMode::Sandbox`](crate::EvalMode::Sandbox).
    #[must_use]
    pub(crate) fn is_sandbox(&self) -> bool {
        self.policy.is_sandbox() && self.sandbox.is_some()
    }

    /// Whether sandbox mode has a Protocol v2 [`JdkSession`] enabled.
    #[must_use]
    pub(crate) fn has_sandbox_session(&self) -> bool {
        self.sandbox.as_ref().is_some_and(|s| s.session.is_some())
    }

    /// Records the start of a traced call in sandbox mode, returning its entry index.
    ///
    /// Evaluates [`TraceConfig::matches`] **before** checking [`TraceConfig::limit`] so filtered
    /// calls never consume trace buffer slots; when `limit` is `None`, tracing is unlimited
    /// (bounded only by `max_fuel`).
    pub(crate) fn trace_begin(
        &mut self,
        kind: InvokeKind,
        m: MethodId,
        names: &MethodNames,
        args: &[EvalValue],
    ) -> Option<usize> {
        let trace_enabled = self.sandbox.as_ref().is_some_and(|s| s.trace_calls);
        if !trace_enabled {
            return None;
        }
        let method = format!("{}->{}{}", names.class, names.name, names.desc);
        let is_program = if self.policy.sandbox.trace.program_only {
            self.is_program_call(kind, m, names, args)
        } else {
            false
        };
        if !self
            .policy
            .sandbox
            .trace
            .matches(&names.class, &method, is_program)
        {
            return None;
        }
        if let Some(limit) = self.policy.sandbox.trace.limit {
            let current_len = self.sandbox.as_ref()?.trace.len();
            if current_len >= limit {
                return None;
            }
        }
        if self.fuel.consume(1).is_err() {
            return None;
        }
        let depth = u16::try_from(self.depth()).unwrap_or(u16::MAX);
        let args_summary = summarize_args(&self.heap, args);
        let sb = self.sandbox.as_mut()?;
        let idx = sb.trace.len();
        sb.trace.push(EvalTraceEntry {
            depth,
            method: method.into_boxed_str(),
            args_summary,
            outcome: Box::from("..."),
        });
        Some(idx)
    }

    /// Completes a previously begun trace entry with its outcome summary.
    pub(crate) fn trace_end(&mut self, idx: Option<usize>, result: &EvalResult<Option<EvalValue>>) {
        let Some(idx) = idx else { return };
        let outcome: Box<str> = match result {
            Ok(None) => Box::from("void"),
            Ok(Some(v)) => format!("= {}", summarize_val(&self.heap, v)).into_boxed_str(),
            Err(r) if r.reason == Reason::Throws => {
                if let Some(exc_id) = self.pending_exception {
                    if let Some(info) = self.heap.exception_info(exc_id) {
                        format!("threw {}", info.class).into_boxed_str()
                    } else {
                        format!("refused: {r}").into_boxed_str()
                    }
                } else {
                    format!("refused: {r}").into_boxed_str()
                }
            }
            Err(r) => {
                if let Some(detail) = self
                    .sandbox
                    .as_ref()
                    .and_then(|s| s.refusal_detail.as_deref())
                {
                    if matches!(r.reason, Reason::HelperRefused | Reason::HelperFailure) {
                        format!("refused: {detail}").into_boxed_str()
                    } else {
                        format!("refused: {r}").into_boxed_str()
                    }
                } else {
                    format!("refused: {r}").into_boxed_str()
                }
            }
        };
        if let Some(entry) = self.sandbox.as_mut().and_then(|s| s.trace.get_mut(idx)) {
            entry.outcome = outcome;
        }
    }

    /// Taps a completed method call into `SandboxState::events` as [`EvalEventKind::CallCapture`]
    /// when `self.is_sandbox()` and `self.policy.sandbox.capture_calls` matches the call signature.
    pub(crate) fn maybe_capture_call(
        &mut self,
        names: &MethodNames,
        args: &[EvalValue],
        ret_opt: Option<&EvalValue>,
    ) {
        if !self.is_sandbox() || self.policy.sandbox.capture_calls.is_empty() {
            return;
        }
        if self
            .sandbox
            .as_ref()
            .is_some_and(|sb| sb.events.len() >= MAX_CAPTURED_EVENTS)
        {
            return;
        }
        let full_sig = format!("{}->{}{}", names.class, names.name, names.desc);
        let dotted_class = names
            .class
            .strip_prefix('L')
            .and_then(|s| s.strip_suffix(';'))
            .map(|s| s.replace('/', "."));
        let dotted_name = dotted_class
            .as_deref()
            .map(|dc| format!("{dc}.{}", names.name));
        let matched = self.policy.sandbox.capture_calls.iter().any(|pat| {
            !pat.is_empty()
                && (full_sig.contains(pat.as_str())
                    || dotted_name
                        .as_deref()
                        .is_some_and(|dn| dn.contains(pat.as_str())))
        });
        if !matched {
            return;
        }
        if self.fuel.consume(1).is_err() {
            return;
        }
        let body = ret_opt
            .and_then(|v| extract_capture_body(&self.heap, v))
            .or_else(|| {
                args.iter()
                    .find_map(|a| extract_capture_body(&self.heap, a))
            });
        let args_summary = summarize_args(&self.heap, args);
        let ret_summary = match ret_opt {
            Some(v) => summarize_val(&self.heap, v),
            None => "void".to_owned(),
        };
        let detail = format!("args=({args_summary}) -> {ret_summary}");
        if let Some(sb) = self.sandbox.as_mut() {
            sb.record_event(EvalEventKind::CallCapture, full_sig, detail, body);
        }
    }

    /// Lazily initializes program class `class` in sandbox mode (`StaticStore::LazyMutable`),
    /// iteratively walking the program superclass chain up to [`MAX_SUPERCLASS_DEPTH`], seeding
    /// DEX encoded static values, and running `<clinit>()V` once per class per run (JVMS §5.5).
    pub(crate) fn ensure_clinit(&mut self, class: TypeId) -> EvalResult<()> {
        if !self.is_sandbox() || !self.is_program_class(class) {
            return Ok(());
        }
        match self
            .sandbox
            .as_ref()
            .and_then(|s| s.statics.clinit_state(class))
        {
            Some(ClinitState::Initialized | ClinitState::Initializing) => return Ok(()),
            Some(ClinitState::Failed) => {
                return self.throw_runtime(
                    "Ljava/lang/NoClassDefFoundError;",
                    Some("Could not initialize class"),
                    "class initialization previously failed",
                );
            }
            None => {}
        }

        // Iteratively collect uninitialized program classes from `class` up the superclass
        // chain, bounded by `MAX_SUPERCLASS_DEPTH` and charging 1 fuel per class visited.
        let mut chain: Vec<TypeId> = Vec::new();
        let mut cur = class;
        loop {
            if chain.len() >= MAX_SUPERCLASS_DEPTH {
                return refuse(Reason::Depth, "clinit superclass depth");
            }
            self.charge(1)?;
            match self
                .sandbox
                .as_ref()
                .and_then(|s| s.statics.clinit_state(cur))
            {
                Some(ClinitState::Initialized | ClinitState::Initializing) => break,
                Some(ClinitState::Failed) => {
                    if let Some(sb) = &mut self.sandbox {
                        for &c in &chain {
                            sb.statics.set_clinit_state(c, ClinitState::Failed);
                        }
                    }
                    return self.throw_runtime(
                        "Ljava/lang/NoClassDefFoundError;",
                        Some("Could not initialize class"),
                        "class initialization previously failed",
                    );
                }
                None => {}
            }
            if chain.contains(&cur) {
                // Cyclic DEX class hierarchy: stop walking so initialization terminates.
                break;
            }
            chain.push(cur);
            match self.cx.program.superclass(cur) {
                Some(super_ty) if self.is_program_class(super_ty) => cur = super_ty,
                _ => break,
            }
        }

        // Mark all collected classes Initializing upfront (JVMS §5.5 step 6) so re-entrant
        // accesses from a superclass `<clinit>` observe Initializing. Every failure path below
        // marks the failing class and all remaining subclasses as Failed.
        if let Some(sb) = &mut self.sandbox {
            for &c in &chain {
                sb.statics.set_clinit_state(c, ClinitState::Initializing);
            }
        }

        // Initialize superclasses before subclasses (popping from the end of `chain`).
        while let Some(c) = chain.pop() {
            let res: EvalResult<()> = (|| {
                self.seed_class_statics(c)?;
                if let Some((clinit_id, access)) = self.find_clinit(c)? {
                    self.interpret(clinit_id, access, true, &[])
                        .map_err(|e| self.wrap_clinit_error(e))?;
                }
                Ok(())
            })();
            match res {
                Ok(()) => {
                    if let Some(sb) = &mut self.sandbox {
                        sb.statics.set_clinit_state(c, ClinitState::Initialized);
                    }
                }
                Err(e) => {
                    if let Some(sb) = &mut self.sandbox {
                        sb.statics.set_clinit_state(c, ClinitState::Failed);
                        for rem in chain {
                            sb.statics.set_clinit_state(rem, ClinitState::Failed);
                        }
                    }
                    return Err(e);
                }
            }
        }
        Ok(())
    }

    /// Wraps a non-`java.lang.Error` exception thrown by `<clinit>` in
    /// `java.lang.ExceptionInInitializerError` (JVMS §5.5 step 11).
    fn wrap_clinit_error(&mut self, r: Refusal) -> Refusal {
        if r.reason != Reason::Throws {
            return r;
        }
        let Some(exc_id) = self.pending_exception else {
            return r;
        };
        let Some(info) = self.heap.exception_info(exc_id) else {
            return r;
        };
        let is_error = match self.exception_matches_desc(&info.class, "Ljava/lang/Error;") {
            Ok(b) => b,
            Err(err) => {
                self.pending_exception = None;
                return err;
            }
        };
        if is_error {
            return r;
        }
        let stack = self.capture_stack();
        match self.heap.alloc(Obj::Exception {
            class: Box::from("Ljava/lang/ExceptionInInitializerError;"),
            message: None,
            message_known: false,
            cause: Some(exc_id),
            stack,
        }) {
            Ok(eiie_id) => {
                self.pending_exception = Some(eiie_id);
                Refusal::new(Reason::Throws, "ExceptionInInitializerError")
            }
            Err(size_err) => {
                self.pending_exception = None;
                size_err
            }
        }
    }

    fn seed_class_statics(&mut self, class: TypeId) -> EvalResult<()> {
        let p = self.cx.program;
        let Some(cd) = p.class(class) else {
            return Ok(());
        };
        let decls = p.field_decls(class);
        let s = p.symbols();
        // Collect field metadata first so we can borrow `self` mutably while importing values,
        // charging 1 fuel per field scanned.
        let mut seeds: Vec<(FieldId, Rc<str>, Option<ProgramValue>)> = Vec::new();
        for (k, fd) in cd.fields.iter().enumerate() {
            self.charge(1)?;
            if !fd.is_static {
                continue;
            }
            let Some(fs) = s.get_field(fd.id) else {
                continue;
            };
            let desc: Rc<str> = Rc::from(s.type_desc(fs.ty));
            let constant = decls
                .as_ref()
                .and_then(|d| d.get(k))
                .and_then(|d| d.constant.clone());
            seeds.push((fd.id, desc, constant));
        }
        for (fid, desc, constant) in seeds {
            let val = match constant {
                Some(pv) => program_value_to_eval(self, &desc, &pv)?,
                None => default_eval_of(&desc),
            };
            if let Some(sb) = &mut self.sandbox {
                sb.statics.seed_mutable(fid, val);
            }
        }
        Ok(())
    }

    fn find_clinit(
        &mut self,
        class: TypeId,
    ) -> EvalResult<Option<(MethodId, dexrs_model::AccessFlags)>> {
        let p = self.cx.program;
        let Some(cd) = p.class(class) else {
            return Ok(None);
        };
        let s = p.symbols();
        for md in &cd.methods {
            self.charge(1)?;
            if md.code.is_none() || !md.access.is_static() {
                continue;
            }
            let Some(sym) = s.get_method(md.id) else {
                continue;
            };
            if s.get_string(sym.name) == Some("<clinit>") && s.proto_descriptor(sym.proto) == "()V"
            {
                return Ok(Some((md.id, md.access)));
            }
        }
        Ok(None)
    }

    /// Checks user-supplied [`EvalMock`] entries for a matching `(class, name, desc)`:
    /// checks exact `names.class` and (on instance calls) receiver `runtime_class` first, then
    /// falls back to declared superclasses and interfaces (program hierarchy, embedded framework
    /// `ClassSet`, JDK supertypes, and Android sandbox supertypes).
    pub(crate) fn try_mock_call(
        &mut self,
        kind: InvokeKind,
        names: &MethodNames,
        args: &[EvalValue],
    ) -> Option<EvalResult<Option<EvalValue>>> {
        let mocks = &self.sandbox.as_ref()?.mocks;
        if mocks.is_empty() {
            return None;
        }
        let is_static = kind == InvokeKind::Static;
        let runtime_class = if is_static {
            None
        } else {
            args.first().and_then(|a| self.heap.runtime_desc(a))
        };
        // 1. Exact class or (for instance calls) receiver runtime class match (highest priority).
        if let Some(val) = mocks
            .iter()
            .find(|m| {
                *m.member.name == *names.name
                    && *m.member.descriptor == *names.desc
                    && (*m.member.class == *names.class
                        || runtime_class
                            .as_deref()
                            .is_some_and(|rc| &*m.member.class == rc))
            })
            .map(|m| m.return_value.clone())
        {
            return Some(self.apply_mock_return(&names.ret, &val));
        }

        // 2. Superclass / interface match (skip constructors — `<init>` is never inherited).
        if &*names.name == "<init>" {
            return None;
        }
        let matching_mocks: Vec<(Box<str>, WireValue)> = mocks
            .iter()
            .filter(|m| *m.member.name == *names.name && *m.member.descriptor == *names.desc)
            .map(|m| (m.member.class.clone(), m.return_value.clone()))
            .collect();
        if matching_mocks.is_empty() {
            return None;
        }

        let mut starts: Vec<&str> = Vec::with_capacity(2);
        if let Some(rc) = runtime_class.as_deref() {
            starts.push(rc);
        }
        if !starts.contains(&&*names.class) {
            starts.push(&names.class);
        }
        for (mock_cls, val) in matching_mocks {
            // Static methods are never inherited from `java.lang.Object`.
            if is_static && &*mock_cls == "Ljava/lang/Object;" {
                continue;
            }
            if starts
                .iter()
                .any(|start| self.is_mock_subtype(start, &mock_cls))
            {
                return Some(self.apply_mock_return(&names.ret, &val));
            }
        }
        None
    }

    /// Bounded, cycle-safe subtype check used by [`Self::try_mock_call`] across program classes,
    /// embedded framework `ClassSet`, JDK supertypes, and Android sandbox models.
    fn is_mock_subtype(&self, sub: &str, sup: &str) -> bool {
        if sub == sup || sup == "Ljava/lang/Object;" {
            return true;
        }
        if crate::android_sandbox::is_android_sandbox_subtype(sub, sup)
            || crate::jdk::jdk_supertypes(sub).contains(&sup)
        {
            return true;
        }
        let p = self.cx.program;
        let s = p.symbols();
        if let (Some(sub_ty), Some(sup_ty)) = (s.lookup_type(sub), s.lookup_type(sup)) {
            if p.is_subtype(sub_ty, sup_ty) == dexrs_model::Subtype::Yes {
                return true;
            }
        }
        // Walk supertypes via `Program` + `jdk_supertypes` up to 32 visited classes.
        let mut queue: std::collections::VecDeque<String> = std::collections::VecDeque::new();
        let mut seen: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
        queue.push_back(sub.to_owned());
        seen.insert(sub.to_owned());
        while let Some(cur) = queue.pop_front() {
            if seen.len() >= 32 {
                break;
            }
            for &jdk_sup in crate::jdk::jdk_supertypes(&cur) {
                if jdk_sup == sup {
                    return true;
                }
                if seen.insert(jdk_sup.to_owned()) {
                    queue.push_back(jdk_sup.to_owned());
                }
            }
            if let Some(cur_ty) = s.lookup_type(&cur) {
                if let Some(super_ty) = p.superclass(cur_ty) {
                    let sd = s.type_desc(super_ty);
                    if sd == sup {
                        return true;
                    }
                    if seen.insert(sd.to_owned()) {
                        queue.push_back(sd.to_owned());
                    }
                }
                if let Some(decl) = p.class_decl(cur_ty) {
                    for &iface_ty in &decl.interfaces {
                        let idesc = s.type_desc(iface_ty);
                        if idesc == sup {
                            return true;
                        }
                        if seen.insert(idesc.to_owned()) {
                            queue.push_back(idesc.to_owned());
                        }
                    }
                }
            }
        }
        false
    }

    fn apply_mock_return(
        &mut self,
        ret_desc: &str,
        return_value: &WireValue,
    ) -> EvalResult<Option<EvalValue>> {
        self.charge(1u64.saturating_add(wire_units(return_value) as u64))?;
        if ret_desc == "V" {
            return Ok(None);
        }
        let v = self.import(return_value, Origin::Fresh)?;
        Ok(Some(v))
    }

    /// Checks user-supplied [`EvalMock`] entries for a static field read, falling back to
    /// sandbox silent-logging `System.out`/`System.err` streams when enabled.
    pub(crate) fn try_mock_field(
        &mut self,
        class: &str,
        name: &str,
        ty: &str,
    ) -> Option<EvalResult<EvalValue>> {
        let matched = self.sandbox.as_ref().and_then(|sb| {
            sb.mocks
                .iter()
                .find(|m| {
                    !m.member.is_method()
                        && &*m.member.class == class
                        && &*m.member.name == name
                        && &*m.member.descriptor == ty
                })
                .map(|m| m.return_value.clone())
        });
        if let Some(matched) = matched {
            return Some((|| {
                self.charge(1u64.saturating_add(wire_units(&matched) as u64))?;
                self.import(&matched, Origin::Fresh)
            })());
        }
        if self.policy.is_sandbox()
            && self.policy.sandbox.silent_logging
            && class == "Ljava/lang/System;"
            && matches!(name, "out" | "err")
            && ty == "Ljava/io/PrintStream;"
        {
            return Some((|| {
                self.charge(1)?;
                let id = self.heap.alloc(Obj::Scratch(ScratchObj {
                    class: Rc::from("Ljava/io/PrintStream;"),
                    fields: BTreeMap::new(),
                }))?;
                Ok(EvalValue::Ref(id))
            })());
        }
        if let Some(android_field) = self.try_android_static_field(class, name, ty) {
            return Some(android_field);
        }
        None
    }

    /// Handles read-only [`EvalApkContext`] hooks in sandbox mode (`Context.getPackageName`,
    /// `Resources.getString`, `Context.getString`, `AssetManager.open`, plus convenience
    /// accessors `Context.getResources`, `Context.getAssets`, `Context.getApplicationContext`).
    pub(crate) fn try_apk_context_call(
        &mut self,
        names: &MethodNames,
        args: &[EvalValue],
    ) -> Option<EvalResult<Option<EvalValue>>> {
        let ctx = self.sandbox.as_ref()?.apk_ctx?;
        let class = &*names.class;
        let name = &*names.name;
        let desc = &*names.desc;

        let is_context = matches!(
            class,
            "Landroid/content/Context;"
                | "Landroid/content/ContextWrapper;"
                | "Landroid/app/Activity;"
                | "Landroid/app/Application;"
                | "Landroid/app/Service;"
        );

        // Check receiver nullness before servicing an instance hook.
        let recv = args.first()?;
        if recv.is_null() {
            // Let standard null-receiver NPE handling run.
            return None;
        }
        if is_context && self.has_program_method_override(recv, name, desc) {
            return None;
        }

        if is_context && name == "getPackageName" && desc == "()Ljava/lang/String;" {
            let pkg = ctx.package_name().map(str::to_owned);
            return Some((|| {
                self.charge(1)?;
                if let Some(p) = pkg {
                    let units: Vec<u16> = p.encode_utf16().collect();
                    self.charge(units.len() as u64)?;
                    self.heap.string(units).map(Some)
                } else {
                    self.record_missing_env(
                        MissingEnvKind::Method,
                        class,
                        name,
                        desc,
                        "APK context has no package_name",
                    );
                    refuse(Reason::Unmodelled, "APK context has no package_name")
                }
            })());
        }

        if is_context && name == "getApplicationContext" && desc == "()Landroid/content/Context;" {
            let recv_clone = recv.clone();
            return Some((|| {
                self.charge(1)?;
                Ok(Some(recv_clone))
            })());
        }

        if is_context && name == "getResources" && desc == "()Landroid/content/res/Resources;" {
            return Some((|| {
                self.charge(1)?;
                Ok(Some(self.opaque("Landroid/content/res/Resources;", None)))
            })());
        }

        if (is_context || class == "Landroid/content/res/Resources;")
            && name == "getAssets"
            && desc == "()Landroid/content/res/AssetManager;"
        {
            return Some((|| {
                self.charge(1)?;
                Ok(Some(
                    self.opaque("Landroid/content/res/AssetManager;", None),
                ))
            })());
        }

        if (is_context || class == "Landroid/content/res/Resources;")
            && name == "getString"
            && desc == "(I)Ljava/lang/String;"
        {
            let res_arg = args.get(1).cloned();
            return Some((|| {
                self.charge(1)?;
                let res_id = match res_arg {
                    Some(EvalValue::I32(id)) => id as u32,
                    Some(EvalValue::Opaque(_)) => {
                        return refuse(Reason::Opaque, "opaque resource id");
                    }
                    _ => return refuse(Reason::Unmodelled, "getString argument"),
                };
                match ctx.string_resource(res_id) {
                    Some(s) => {
                        let units: Vec<u16> = s.encode_utf16().collect();
                        self.charge(units.len() as u64)?;
                        self.heap.string(units).map(Some)
                    }
                    None => self.throw_runtime(
                        "Landroid/content/res/Resources$NotFoundException;",
                        Some(&format!("String resource ID #0x{res_id:08x}")),
                        "Resources.getString not found",
                    ),
                }
            })());
        }

        if class == "Landroid/content/res/Resources;"
            && name == "openRawResource"
            && matches!(
                desc,
                "(I)Ljava/io/InputStream;" | "(ILandroid/util/TypedValue;)Ljava/io/InputStream;"
            )
        {
            let res_arg = args.get(1).cloned();
            return Some((|| {
                self.charge(1)?;
                let res_id = match res_arg {
                    Some(EvalValue::I32(id)) => id as u32,
                    Some(EvalValue::Opaque(_)) => {
                        return refuse(Reason::Opaque, "opaque raw resource id");
                    }
                    _ => return refuse(Reason::Unmodelled, "openRawResource argument"),
                };
                match self.read_raw_resource_bounded(res_id)? {
                    Some(bytes) => self.wrap_sandbox_input_stream(bytes).map(Some),
                    None => self.throw_runtime(
                        "Landroid/content/res/Resources$NotFoundException;",
                        Some(&format!("Raw resource ID #0x{res_id:08x}")),
                        "Resources.openRawResource not found",
                    ),
                }
            })());
        }

        if class == "Landroid/content/res/AssetManager;"
            && name == "open"
            && matches!(
                desc,
                "(Ljava/lang/String;)Ljava/io/InputStream;"
                    | "(Ljava/lang/String;I)Ljava/io/InputStream;"
            )
        {
            let path_arg = args.get(1).cloned();
            return Some((|| {
                self.charge(1)?;
                let Some(path_val) = path_arg else {
                    return refuse(Reason::Unmodelled, "AssetManager.open argument");
                };
                if path_val.is_null() {
                    return self.throw_runtime(
                        "Ljava/lang/NullPointerException;",
                        None,
                        "AssetManager.open(null)",
                    );
                }
                let Some(units) = self.heap.str_of(&path_val)? else {
                    return self.throw_runtime(
                        "Ljava/lang/NullPointerException;",
                        None,
                        "AssetManager.open(null)",
                    );
                };
                let path = String::from_utf16_lossy(&units);
                let asset_entry = format!("assets/{path}");
                self.check_apk_entry_budget(&asset_entry)?;
                let Some(bytes) = ctx.read_asset(&path) else {
                    return self.throw_runtime(
                        "Ljava/io/FileNotFoundException;",
                        Some(&path),
                        "AssetManager.open not found",
                    );
                };
                if bytes.len() > MAX_ZIP_ENTRY_BYTES {
                    let charge_amt = (bytes.len() as u64).min(self.fuel.remaining());
                    let _ = self.fuel.consume(charge_amt);
                    return Err(Refusal::new(Reason::Budget, "APK asset exceeds budget"));
                }
                self.charge(bytes.len() as u64)?;
                self.wrap_sandbox_input_stream(bytes).map(Some)
            })());
        }

        None
    }

    /// Checks `EvalApkContext::apk_entry_size` BEFORE decompressing an APK entry, charging fuel
    /// and refusing with [`Reason::Budget`] if the entry exceeds [`MAX_ZIP_ENTRY_BYTES`] or the
    /// remaining VM fuel budget.
    pub(crate) fn check_apk_entry_budget(&mut self, entry_path: &str) -> EvalResult<()> {
        let size = self
            .sandbox
            .as_ref()
            .and_then(|sb| sb.apk_ctx)
            .and_then(|ctx| ctx.apk_entry_size(entry_path));
        if let Some(sz) = size {
            if sz > MAX_ZIP_ENTRY_BYTES as u64 || sz > self.fuel.remaining() {
                let charge_amt = sz.max(1).min(self.fuel.remaining());
                let _ = self.fuel.consume(charge_amt);
                return Err(Refusal::new(Reason::Budget, "APK entry exceeds budget"));
            }
        }
        Ok(())
    }

    /// Reads an APK archive entry while checking `apk_entry_size` before decompression and
    /// enforcing [`MAX_ZIP_ENTRY_BYTES`] and VM fuel afterward.
    pub(crate) fn read_apk_entry_bounded(
        &mut self,
        entry_path: &str,
    ) -> EvalResult<Option<Vec<u8>>> {
        self.check_apk_entry_budget(entry_path)?;
        let bytes = self
            .sandbox
            .as_ref()
            .and_then(|sb| sb.apk_ctx)
            .and_then(|ctx| ctx.read_apk_entry(entry_path));
        if let Some(ref b) = bytes {
            if b.len() > MAX_ZIP_ENTRY_BYTES {
                let charge_amt = (b.len() as u64).min(self.fuel.remaining());
                let _ = self.fuel.consume(charge_amt);
                return Err(Refusal::new(Reason::Budget, "APK entry exceeds budget"));
            }
            self.charge(b.len() as u64)?;
        }
        Ok(bytes)
    }

    /// Reads a raw APK resource by `res_id`, enforcing [`MAX_ZIP_ENTRY_BYTES`] and charging
    /// `bytes.len() as u64` fuel.
    pub(crate) fn read_raw_resource_bounded(&mut self, res_id: u32) -> EvalResult<Option<Vec<u8>>> {
        let bytes = self
            .sandbox
            .as_ref()
            .and_then(|sb| sb.apk_ctx)
            .and_then(|ctx| ctx.raw_resource(res_id));
        if let Some(ref b) = bytes {
            if b.len() > MAX_ZIP_ENTRY_BYTES {
                let charge_amt = (b.len() as u64).min(self.fuel.remaining());
                let _ = self.fuel.consume(charge_amt);
                return Err(Refusal::new(Reason::Budget, "raw resource exceeds budget"));
            }
            self.charge(b.len() as u64)?;
        }
        Ok(bytes)
    }

    /// Allocates a live sandbox `android.content.Context` object (`AndroidObj::Context`).
    pub(crate) fn alloc_sandbox_context(&mut self) -> EvalResult<EvalValue> {
        self.charge(1)?;
        let id = self.heap.alloc(Obj::Scratch(ScratchObj {
            class: Rc::from("Landroid/content/Context;"),
            fields: BTreeMap::new(),
        }))?;
        if let Some(sb) = &mut self.sandbox {
            sb.android
                .objects
                .insert(id, crate::android_sandbox::AndroidObj::Context);
        }
        Ok(EvalValue::Ref(id))
    }

    /// Instantiates a 0-arg program class `class_desc` (`new-instance` + `<init>()V`) inside the
    /// live sandbox heap (without needing `javac`/`d8` overlays).
    pub(crate) fn construct_zero_arg_instance(
        &mut self,
        class_desc: &str,
    ) -> EvalResult<EvalValue> {
        let p = self.cx.program;
        let syms = p.symbols();
        let Some(ty) = syms.lookup_type(class_desc) else {
            return refuse(Reason::Unmodelled, "new: class not found in program");
        };
        if !self.is_program_class(ty) {
            return refuse(Reason::Unmodelled, "new: class is not a program class");
        }
        self.ensure_clinit(ty)?;
        let Some(init_name) = syms.lookup_string("<init>") else {
            return refuse(Reason::Unmodelled, "new: <init>()V not found");
        };
        let Some(void_proto) = syms.lookup_proto_desc("()V") else {
            return refuse(Reason::Unmodelled, "new: <init>()V not found");
        };
        let Some(ctor_id) = syms.find_method(ty, init_name, void_proto) else {
            return refuse(Reason::Unmodelled, "new: 0-arg <init>()V not found");
        };
        self.charge(1)?;
        let id = self.heap.alloc(Obj::Scratch(ScratchObj {
            class: Rc::from(class_desc),
            fields: BTreeMap::new(),
        }))?;
        let recv = EvalValue::Ref(id);
        self.invoke_inner(InvokeKind::Direct, ctor_id, std::slice::from_ref(&recv))?;
        Ok(recv)
    }

    /// Wraps `bytes` in a sandbox `InputStream` (`Obj::ByteArrayStream`).
    ///
    /// Local `Obj::ByteArrayStream` mutates caller `byte[]` buffers directly in place and charges
    /// only the actual bytes read (even for multi-MiB scratch buffers). Whenever this stream is
    /// later passed into a remote `JdkSession` wrapper (such as `GZIPInputStream` or
    /// `DataInputStream`), `object_to_session_value` transparently uploads its remaining slice to
    /// a remote `ByteArrayInputStream`.
    pub(crate) fn wrap_sandbox_input_stream(&mut self, bytes: Vec<u8>) -> EvalResult<EvalValue> {
        let id = self.heap.alloc(Obj::ByteArrayStream {
            bytes: Rc::from(bytes),
            pos: 0,
        })?;
        Ok(EvalValue::Ref(id))
    }

    fn upload_bytes_to_session_stream(&mut self, bytes: Vec<u8>) -> EvalResult<SessionValue> {
        let signed: Vec<i8> = bytes.into_iter().map(|b| b as i8).collect();
        let call = SessionCall {
            member: MemberRef::new("Ljava/io/ByteArrayInputStream;", "<init>", "([B)V"),
            receiver: None,
            args: vec![SessionValue::Wire(WireValue::Array(WireArray::Byte(
                signed,
            )))],
        };
        let reply = self.dispatch_session_call(&call)?;
        match reply {
            SessionReply::Value(sv) => Ok(sv),
            SessionReply::Void => refuse(
                Reason::Unmodelled,
                "ByteArrayInputStream.<init> returned void",
            ),
            SessionReply::Threw { class, message } => {
                self.throw_runtime(&class, message.as_deref(), "session threw")
            }
            SessionReply::Refused(reason) => {
                if let Some(sb) = &mut self.sandbox {
                    sb.refusal_detail = Some(reason);
                }
                refuse(Reason::HelperRefused, "session refused")
            }
        }
    }

    /// Dispatches one external JDK member (constructor, static method, or instance method) to
    /// the active Protocol v2 [`JdkSession`].
    pub(crate) fn session_member(
        &mut self,
        class: &str,
        name: &str,
        desc: &str,
        args: &[EvalValue],
    ) -> EvalResult<Option<EvalValue>> {
        if !self.has_sandbox_session() {
            self.record_missing_env(
                MissingEnvKind::Method,
                class,
                name,
                desc,
                "JVM helper session absent",
            );
            return refuse(Reason::HelperAbsent, "no JdkSession");
        }
        let (params, ret) = dexrs_ir::split_method_descriptor(desc)
            .ok_or(Refusal::new(Reason::Unmodelled, "member descriptor"))?;
        if args.iter().any(|a| matches!(a, EvalValue::Par(_))) {
            return refuse(Reason::Opaque, "parity value as a JDK argument");
        }
        let ctor = name == "<init>";
        let instance = args.len() == params.len() + 1;
        if !instance && args.len() != params.len() {
            return refuse(Reason::Unmodelled, "argument count");
        }
        let (receiver, rest) = if instance {
            let (r, rest) = args
                .split_first()
                .ok_or(Refusal::new(Reason::Unmodelled, "receiver"))?;
            (Some(r), rest)
        } else {
            (None, args)
        };
        if let Some(r) = receiver {
            if r.is_null() {
                return self.throw_runtime(
                    "Ljava/lang/NullPointerException;",
                    None,
                    "null receiver",
                );
            }
        }

        let member_class: Rc<str> = match receiver {
            Some(EvalValue::Ref(id)) if !ctor => match self.heap.get(*id) {
                Some(Obj::Remote { class: rc, .. }) => Rc::from(&**rc),
                _ => Rc::from(class),
            },
            _ => Rc::from(class),
        };

        if !ctor {
            if let Some(r) = receiver {
                if let Some(out) =
                    self.try_session_input_stream_read(r, &member_class, name, desc, rest)
                {
                    return out;
                }
            }
        }

        let session_receiver = match receiver {
            Some(r) if !ctor => Some(self.eval_to_session_value(r, &member_class)?),
            _ => None,
        };
        let mut session_args = Vec::with_capacity(rest.len());
        for (a, p) in rest.iter().zip(&params) {
            session_args.push(self.eval_to_session_value(a, p)?);
        }

        let req = SessionCall {
            member: MemberRef::new(&member_class, name, desc),
            receiver: session_receiver,
            args: session_args,
        };
        if req.check().is_err() {
            return refuse(Reason::Unrepresentable, "invalid session call");
        }

        let ask_fuel = session_call_fuel(&req);
        self.charge(ask_fuel)?;

        let reply = self.dispatch_session_call(&req)?;
        let reply_fuel = session_reply_fuel(&reply);
        self.charge(reply_fuel)?;

        match reply {
            SessionReply::Refused(reason) => {
                self.record_missing_env(
                    MissingEnvKind::Method,
                    &member_class,
                    name,
                    desc,
                    reason.as_ref(),
                );
                if let Some(sb) = &mut self.sandbox {
                    sb.refusal_detail = Some(reason);
                }
                refuse(Reason::HelperRefused, "session refused")
            }
            SessionReply::Threw {
                class: exc_class,
                message,
            } => self.throw_runtime(&exc_class, message.as_deref(), "session threw"),
            SessionReply::Void => {
                if ctor {
                    return refuse(Reason::Unmodelled, "session constructor returned void");
                }
                if ret != "V" {
                    return refuse(Reason::Unmodelled, "void reply of value member");
                }
                Ok(None)
            }
            SessionReply::Value(sv) => {
                if ctor {
                    return self.session_constructed(receiver, sv);
                }
                if ret == "V" {
                    return refuse(Reason::Unmodelled, "value reply of void member");
                }
                self.import_session_value(sv).map(Some)
            }
        }
    }

    /// Bridges buffer-mutating `InputStream.read([B)` / `read([BII)` / `readNBytes([BII)` /
    /// `DataInputStream.readFully` calls on remote `JdkSession` streams by calling `readNBytes(I)[B`
    /// and copying the returned bytes back into the caller's local `byte[]` array.
    fn try_session_input_stream_read(
        &mut self,
        receiver: &EvalValue,
        member_class: &str,
        name: &str,
        desc: &str,
        rest: &[EvalValue],
    ) -> Option<EvalResult<Option<EvalValue>>> {
        if !matches!(
            member_class,
            "Ljava/io/InputStream;"
                | "Ljava/io/ByteArrayInputStream;"
                | "Ljava/io/BufferedInputStream;"
                | "Ljava/io/DataInputStream;"
                | "Ljava/io/FilterInputStream;"
                | "Ljava/io/PushbackInputStream;"
                | "Ljava/io/SequenceInputStream;"
                | "Ljava/util/zip/GZIPInputStream;"
                | "Ljava/util/zip/InflaterInputStream;"
                | "Ljava/util/zip/ZipInputStream;"
                | "Ljava/util/zip/CheckedInputStream;"
                | "Ljava/security/DigestInputStream;"
                | "Ljavax/crypto/CipherInputStream;"
        ) {
            return None;
        }
        let (is_fully, has_off_len, is_read_n_bytes) = match (name, desc) {
            ("read", "([B)I") => (false, false, false),
            ("read", "([BII)I") => (false, true, false),
            ("readNBytes", "([BII)I") => (false, true, true),
            ("readFully", "([B)V") => (true, false, false),
            ("readFully", "([BII)V") => (true, true, false),
            _ => return None,
        };
        let EvalValue::Ref(recv_id) = receiver else {
            return None;
        };
        if !matches!(self.heap.get(*recv_id), Some(Obj::Remote { .. })) {
            return None;
        }
        Some(self.exec_session_input_stream_read(
            receiver,
            member_class,
            name,
            desc,
            rest,
            is_fully,
            has_off_len,
            is_read_n_bytes,
        ))
    }

    #[allow(clippy::too_many_arguments)]
    fn exec_session_input_stream_read(
        &mut self,
        receiver: &EvalValue,
        member_class: &str,
        orig_name: &str,
        orig_desc: &str,
        rest: &[EvalValue],
        is_fully: bool,
        has_off_len: bool,
        is_read_n_bytes: bool,
    ) -> EvalResult<Option<EvalValue>> {
        const CHUNK_CAP: usize = 256 * 1024;
        let Some(buf_arg) = rest.first().cloned() else {
            return refuse(Reason::Unmodelled, "InputStream.read buffer argument");
        };
        if buf_arg.is_null() {
            return self.throw_runtime(
                "Ljava/lang/NullPointerException;",
                Some("null byte[] buffer"),
                "null buffer",
            );
        }
        let buf_len = {
            let arr = self.heap.array_mut(&buf_arg)?;
            let ArrData::B(bytes) = &arr.data else {
                return refuse(Reason::Unmodelled, "InputStream.read non-byte array");
            };
            bytes.len()
        };
        let (off, len) = if has_off_len {
            let Some(EvalValue::I32(o)) = rest.get(1) else {
                return refuse(Reason::Unmodelled, "InputStream.read offset");
            };
            let Some(EvalValue::I32(l)) = rest.get(2) else {
                return refuse(Reason::Unmodelled, "InputStream.read length");
            };
            let (o, l) = (*o, *l);
            if o < 0 || l < 0 || (o as usize) > buf_len || (l as usize) > buf_len - (o as usize) {
                return self.throw_runtime(
                    "Ljava/lang/IndexOutOfBoundsException;",
                    Some("offset/length out of bounds"),
                    "InputStream.read bounds",
                );
            }
            (o as usize, l as usize)
        } else {
            (0, buf_len)
        };
        if len == 0 {
            return Ok(if is_fully {
                None
            } else {
                Some(EvalValue::I32(0))
            });
        }

        let session_receiver = self.eval_to_session_value(receiver, member_class)?;
        let mut total = 0usize;
        let loop_until_full = is_fully || is_read_n_bytes;

        while total < len {
            let want = (len - total).min(CHUNK_CAP);
            let req = SessionCall {
                member: MemberRef::new(member_class, "readNBytes", "(I)[B"),
                receiver: Some(session_receiver.clone()),
                args: vec![SessionValue::Wire(WireValue::Int(want as i32))],
            };
            self.charge(1)?;
            let reply = self.dispatch_session_call(&req)?;
            match reply {
                SessionReply::Value(SessionValue::Wire(WireValue::Array(WireArray::Byte(
                    chunk,
                )))) => {
                    if chunk.is_empty() {
                        break;
                    }
                    let n = chunk.len().min(len - total);
                    self.charge(n as u64)?;
                    let arr = self.heap.array_mut(&buf_arg)?;
                    if let ArrData::B(dst) = &mut arr.data {
                        if let (Some(slice), Some(src)) =
                            (dst.get_mut(off + total..off + total + n), chunk.get(..n))
                        {
                            slice.copy_from_slice(src);
                        }
                    }
                    total += n;
                    if !loop_until_full {
                        break;
                    }
                }
                SessionReply::Threw {
                    class: exc_class,
                    message,
                } => {
                    return self.throw_runtime(&exc_class, message.as_deref(), "session threw");
                }
                SessionReply::Refused(reason) => {
                    self.record_missing_env(
                        MissingEnvKind::Method,
                        member_class,
                        orig_name,
                        orig_desc,
                        reason.as_ref(),
                    );
                    if let Some(sb) = &mut self.sandbox {
                        sb.refusal_detail = Some(reason);
                    }
                    return refuse(Reason::HelperRefused, "session refused");
                }
                _ => {
                    return refuse(Reason::Unmodelled, "unexpected readNBytes reply");
                }
            }
        }

        if is_fully {
            if total < len {
                return self.throw_runtime(
                    "Ljava/io/EOFException;",
                    Some("unexpected EOF in readFully"),
                    "EOFException",
                );
            }
            Ok(None)
        } else if is_read_n_bytes {
            Ok(Some(EvalValue::I32(total as i32)))
        } else if total == 0 {
            Ok(Some(EvalValue::I32(-1)))
        } else {
            Ok(Some(EvalValue::I32(total as i32)))
        }
    }

    pub(crate) fn dispatch_session_call(&mut self, call: &SessionCall) -> EvalResult<SessionReply> {
        let Some(sb) = &mut self.sandbox else {
            return refuse(Reason::HelperAbsent, "no sandbox");
        };
        let (host, sid) = match sb.ensure_session() {
            Ok(pair) => pair,
            Err(failure) => {
                sb.refusal_detail = Some(failure.message().into());
                if self.helper.failure.is_none() {
                    self.helper.failure = Some(failure);
                }
                return refuse(Reason::HelperFailure, "session open failure");
            }
        };
        match host.call(sid, call) {
            Ok(reply) => Ok(reply),
            Err(failure) => {
                sb.refusal_detail = Some(failure.message().into());
                if self.helper.failure.is_none() {
                    self.helper.failure = Some(failure);
                }
                refuse(Reason::HelperFailure, "session call failure")
            }
        }
    }

    fn session_constructed(
        &mut self,
        receiver: Option<&EvalValue>,
        sv: SessionValue,
    ) -> EvalResult<Option<EvalValue>> {
        let Some(EvalValue::Ref(id)) = receiver else {
            return refuse(Reason::Unmodelled, "constructor receiver");
        };
        match sv {
            SessionValue::Handle { id: handle, class } => {
                if let Some(slot) = self.heap.get_mut(*id) {
                    *slot = Obj::Remote { handle, class };
                    Ok(None)
                } else {
                    refuse(Reason::Unmodelled, "dangling constructor receiver")
                }
            }
            SessionValue::Wire(w) => {
                let imported = self.heap.import(&w)?;
                if let EvalValue::Ref(new_id) = imported {
                    if let Some(new_obj) = self.heap.get(new_id).cloned() {
                        if let Some(slot) = self.heap.get_mut(*id) {
                            *slot = new_obj;
                            return Ok(None);
                        }
                    }
                }
                refuse(Reason::Unrepresentable, "session constructor reply")
            }
        }
    }

    fn eval_to_session_value(&mut self, v: &EvalValue, desc: &str) -> EvalResult<SessionValue> {
        let prim32 = |x: i32| -> EvalResult<WireValue> {
            Ok(match desc {
                "I" => WireValue::Int(x),
                "Z" => WireValue::Boolean(x != 0),
                "B" => WireValue::Byte(x as i8),
                "C" => WireValue::Char(x as u16),
                "S" => WireValue::Short(x as i16),
                "F" => WireValue::Float(x as u32),
                _ => return refuse(Reason::Unmodelled, "session argument kind"),
            })
        };
        match v {
            EvalValue::Opaque(_) => refuse(Reason::Opaque, "opaque session argument"),
            EvalValue::Par(_) => refuse(Reason::Opaque, "parity session argument"),
            v if v.is_null() && is_reference(desc) => {
                Ok(SessionValue::Wire(WireValue::Null(desc.into())))
            }
            EvalValue::I32(x) => Ok(SessionValue::Wire(prim32(*x)?)),
            EvalValue::I64(x) => match desc {
                "J" => Ok(SessionValue::Wire(WireValue::Long(*x))),
                "D" => Ok(SessionValue::Wire(WireValue::Double(*x as u64))),
                _ => refuse(Reason::Unmodelled, "session argument kind"),
            },
            EvalValue::Class(c) => Ok(SessionValue::Wire(WireValue::Class(Box::from(&**c)))),
            EvalValue::Ref(id) => self.object_to_session_value(*id),
            EvalValue::Null => refuse(
                Reason::Unrepresentable,
                "null for primitive session argument",
            ),
        }
    }

    fn object_to_session_value(&mut self, id: ObjId) -> EvalResult<SessionValue> {
        let obj_kind = match self.heap.get(id) {
            Some(Obj::Remote { handle, class }) => {
                return Ok(SessionValue::Handle {
                    id: *handle,
                    class: class.clone(),
                });
            }
            Some(Obj::Str(s)) => {
                return Ok(SessionValue::Wire(WireValue::String(Box::from(&s[..]))));
            }
            Some(Obj::Array(a)) => {
                let ty = Rc::clone(&a.ty);
                let w = self
                    .heap
                    .export(&EvalValue::Ref(id), &ty)
                    .ok_or(Refusal::new(Reason::Unrepresentable, "array for session"))?;
                return Ok(SessionValue::Wire(w));
            }
            Some(Obj::Boxed(k, bits)) => {
                return Ok(SessionValue::Wire(crate::value::box_value(*k, *bits)));
            }
            Some(Obj::Recipe { ty, build }) => {
                return Ok(SessionValue::Wire(WireValue::Object {
                    ty: Box::from(&**ty),
                    build: build.clone(),
                }));
            }
            Some(Obj::Locale(tag)) => {
                let field = match &**tag {
                    "" => "ROOT",
                    "en" => "ENGLISH",
                    "en_US" => "US",
                    "en_GB" => "UK",
                    "en_CA" => "CANADA",
                    _ => return refuse(Reason::Unmodelled, "Locale for session"),
                };
                return Ok(SessionValue::Wire(WireValue::Object {
                    ty: "Ljava/util/Locale;".into(),
                    build: vec![BuildStep {
                        member: MemberRef::new("Ljava/util/Locale;", field, "Ljava/util/Locale;"),
                        args: Vec::new(),
                    }],
                }));
            }
            Some(
                Obj::ByteArrayStream { bytes, pos }
                | Obj::DataInputStream {
                    bytes,
                    pos,
                    closed: false,
                }
                | Obj::BufferedInputStream {
                    bytes,
                    pos,
                    closed: false,
                },
            ) => {
                let rem = bytes.get(*pos..).unwrap_or(&[]).to_vec();
                Some(rem)
            }
            Some(
                Obj::DataInputStream { closed: true, .. }
                | Obj::BufferedInputStream { closed: true, .. },
            ) => {
                return self.throw_runtime(
                    "Ljava/io/IOException;",
                    Some("Stream closed"),
                    "InputStream closed",
                );
            }
            Some(Obj::Scratch(_)) => None,
            _ => return refuse(Reason::Unrepresentable, "object for session"),
        };

        if let Some(rem) = obj_kind {
            self.charge(1u64.saturating_add(rem.len() as u64))?;
            return self.upload_bytes_to_session_stream(rem);
        }

        if let Some(aobj) = self.android_obj(&EvalValue::Ref(id)).cloned() {
            match aobj {
                AndroidObj::FileInputStream { data, pos, closed } => {
                    if closed {
                        return self.throw_runtime(
                            "Ljava/io/IOException;",
                            Some("Stream closed"),
                            "FileInputStream closed",
                        );
                    }
                    let rem = data.get(pos..).unwrap_or(&[]).to_vec();
                    self.charge(1u64.saturating_add(rem.len() as u64))?;
                    return self.upload_bytes_to_session_stream(rem);
                }
                AndroidObj::ZipEntry { name, .. } => {
                    let units: Vec<u16> = name.encode_utf16().collect();
                    self.charge(1u64.saturating_add(units.len() as u64))?;
                    let call = SessionCall {
                        member: MemberRef::new(
                            "Ljava/util/zip/ZipEntry;",
                            "<init>",
                            "(Ljava/lang/String;)V",
                        ),
                        receiver: None,
                        args: vec![SessionValue::Wire(WireValue::String(
                            units.into_boxed_slice(),
                        ))],
                    };
                    let reply = self.dispatch_session_call(&call)?;
                    return match reply {
                        SessionReply::Value(sv) => Ok(sv),
                        SessionReply::Void => {
                            refuse(Reason::Unmodelled, "ZipEntry.<init> returned void")
                        }
                        SessionReply::Threw { class, message } => {
                            self.throw_runtime(&class, message.as_deref(), "session threw")
                        }
                        SessionReply::Refused(reason) => {
                            if let Some(sb) = &mut self.sandbox {
                                sb.refusal_detail = Some(reason);
                            }
                            refuse(Reason::HelperRefused, "session refused")
                        }
                    };
                }
                // `java.security.SecureRandom` and `java.util.UUID` are intentionally NOT on
                // `tools/jdkhelper/src/jdkhelper/Whitelist.java` (`SecureRandom` is explicitly
                // listed in `Whitelist.REFUSED` as non-deterministic, and `UUID` is not in
                // `Whitelist.TABLE`), so they cannot be bridged into `JdkSession` handles and
                // stay pure-Rust deterministic in `android_packer_sdk`.
                AndroidObj::Packer(
                    crate::android_packer_sdk::PackerObj::SecureRandom { .. }
                    | crate::android_packer_sdk::PackerObj::Uuid { .. },
                ) => {
                    return refuse(
                        Reason::Unrepresentable,
                        "SecureRandom/UUID are not whitelisted for JdkSession",
                    );
                }
                _ => {}
            }
        }

        refuse(Reason::Unrepresentable, "object for session")
    }

    fn import_session_value(&mut self, sv: SessionValue) -> EvalResult<EvalValue> {
        match sv {
            SessionValue::Wire(w) => self.heap.import(&w),
            SessionValue::Handle { id, class } => {
                let obj_id = self.heap.alloc(Obj::Remote { handle: id, class })?;
                Ok(EvalValue::Ref(obj_id))
            }
        }
    }
}

fn session_value_units(sv: &SessionValue) -> u64 {
    match sv {
        SessionValue::Wire(w) => wire_units(w) as u64,
        SessionValue::Handle { .. } => 1,
    }
}

fn session_call_fuel(call: &SessionCall) -> u64 {
    let mut n = 1u64;
    if let Some(r) = &call.receiver {
        n = n.saturating_add(session_value_units(r));
    }
    for a in &call.args {
        n = n.saturating_add(session_value_units(a));
    }
    n
}

fn session_reply_fuel(reply: &SessionReply) -> u64 {
    match reply {
        SessionReply::Value(sv) => session_value_units(sv),
        SessionReply::Void | SessionReply::Threw { .. } | SessionReply::Refused(_) => 0,
    }
}
