//! Protocol v2 stateful JVM session types and the server-neutral interactive evaluation
//! bridge (`docs/VM.md` §3–§4).
//!
//! All types in this module are additive: the Protocol v1 [`JdkOracle`](crate::JdkOracle) API
//! and every existing plugin hook remain unchanged.

use std::path::PathBuf;
use std::sync::Arc;

use dexrs_json::{Element, JsonValue};

use crate::error::{Error, Result};
use crate::jdk::{JdkFailure, lossy_field};
use crate::value::{
    MemberRef, WireValue, collect, field, is_reference_descriptor, list_field, text_field,
};

/// A value crossing the Protocol v2 stateful JVM session boundary (`docs/VM.md` §3–§4).
///
/// Either a plain [`WireValue`] or a live handle to an object allocated inside the open JVM
/// helper session.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum SessionValue {
    /// A plain wire value (primitive, string, array, class, null, unknown, or object recipe).
    Wire(WireValue),
    /// A session-scoped handle to an object held inside the JVM helper.
    Handle {
        /// Handle identifier scoped to the open session.
        id: u64,
        /// The object's runtime class descriptor (for example `Ljava/util/ArrayList;`).
        class: Box<str>,
    },
}

impl SessionValue {
    /// Encodes the session value as JSON.
    ///
    /// [`SessionValue::Wire`] uses [`WireValue::to_json`]; [`SessionValue::Handle`] encodes as
    /// `{"t": "handle", "id": <u64>, "class": <descriptor>}`.
    #[must_use]
    pub fn to_json(&self) -> JsonValue {
        match self {
            Self::Wire(v) => v.to_json(),
            Self::Handle { id, class } => JsonValue::object([
                ("t", JsonValue::str("handle")),
                ("id", JsonValue::Number(id.to_string())),
                ("class", JsonValue::str(class)),
            ]),
        }
    }

    /// Checks the value against the decoder's rules.
    ///
    /// # Errors
    ///
    /// [`Error::Decode`] when a wire value fails [`WireValue::check`] or a handle carries a
    /// malformed class descriptor.
    pub fn check(&self) -> Result<()> {
        match self {
            Self::Wire(v) => v.check(),
            Self::Handle { class, .. } => {
                if !is_reference_descriptor(class) {
                    return Err(Error::decode(
                        "session value",
                        format!("bad handle class `{class}`"),
                    ));
                }
                Ok(())
            }
        }
    }

    /// Decodes a session value from JSON.
    ///
    /// # Errors
    ///
    /// [`Error::Decode`] when `v` is not a valid handle or wire value.
    pub fn from_json(v: &JsonValue) -> Result<Self> {
        const WHAT: &str = "session value";
        if !matches!(v, JsonValue::Object(_)) {
            return Err(Error::decode(WHAT, "not an object"));
        }
        let t = text_field(v, "t", WHAT)?;
        if &*t == "handle" {
            let id = field(v, "id", WHAT)?
                .as_u64()
                .ok_or_else(|| Error::decode(WHAT, "a handle's `id` is not a u64"))?;
            let class = text_field(v, "class", WHAT)?;
            if !is_reference_descriptor(&class) {
                return Err(Error::decode(WHAT, format!("bad handle class `{class}`")));
            }
            return Ok(Self::Handle { id, class });
        }
        WireValue::from_json(v).map(Self::Wire)
    }

    /// Parses and decodes a session value from JSON text.
    ///
    /// # Errors
    ///
    /// [`Error::Json`] for text that does not parse, else as [`from_json`](Self::from_json).
    pub fn parse(text: &str) -> Result<Self> {
        Self::from_json(&JsonValue::parse_compact(text)?)
    }
}

/// One method or constructor invocation inside an open Protocol v2 JVM session
/// (`docs/VM.md` §3–§4).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct SessionCall {
    /// The member: its class descriptor, name, and method descriptor.
    pub member: MemberRef,
    /// The receiver of an instance member, or `None` for a static member or constructor.
    pub receiver: Option<SessionValue>,
    /// The arguments, in declaration order.
    pub args: Vec<SessionValue>,
}

impl SessionCall {
    /// Encodes the session call as JSON:
    /// `{"class": .., "name": .., "descriptor": .., "receiver": <value|null>, "args": [..]}`.
    #[must_use]
    pub fn to_json(&self) -> JsonValue {
        let mut v = self.member.to_json();
        if let JsonValue::Object(members) = &mut v {
            members.push((
                "receiver".to_owned(),
                self.receiver
                    .as_ref()
                    .map_or(JsonValue::Null, SessionValue::to_json),
            ));
            members.push((
                "args".to_owned(),
                JsonValue::Array(self.args.iter().map(SessionValue::to_json).collect()),
            ));
        }
        v
    }

    /// Checks the call against the decoder's rules.
    ///
    /// # Errors
    ///
    /// [`Error::Decode`] when the member is not a valid method or any value fails
    /// [`SessionValue::check`].
    pub fn check(&self) -> Result<()> {
        self.member.check()?;
        if !self.member.is_method() {
            return Err(Error::decode("session call", "the member is not a method"));
        }
        self.receiver
            .iter()
            .chain(&self.args)
            .try_for_each(SessionValue::check)
    }

    /// Decodes a session call from JSON.
    ///
    /// # Errors
    ///
    /// [`Error::Decode`] when a key is missing, the member is not a method, or a value does
    /// not decode.
    pub fn from_json(v: &JsonValue) -> Result<Self> {
        const WHAT: &str = "session call";
        let member = MemberRef::read(v, WHAT)?;
        if !member.is_method() {
            return Err(Error::decode(WHAT, "the member is not a method"));
        }
        let receiver = match field(v, "receiver", WHAT)? {
            JsonValue::Null => None,
            x => Some(SessionValue::from_json(x)?),
        };
        let args = collect(list_field(v, "args", WHAT)?, |e| match e {
            Element::Compound(item) => SessionValue::from_json(item),
            Element::Scalar(_) => Err(Error::decode(WHAT, "an argument is not an object")),
        })?;
        Ok(Self {
            member,
            receiver,
            args,
        })
    }

    /// Parses and decodes a session call from JSON text.
    ///
    /// # Errors
    ///
    /// [`Error::Json`] for text that does not parse, else as [`from_json`](Self::from_json).
    pub fn parse(text: &str) -> Result<Self> {
        Self::from_json(&JsonValue::parse_compact(text)?)
    }
}

/// The JVM helper's answer to a [`SessionCall`] (`docs/VM.md` §3–§4).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum SessionReply {
    /// The member returned a wire value or a session handle.
    Value(SessionValue),
    /// The member returned normally and is `void`.
    Void,
    /// The member threw an exception.
    Threw {
        /// The exception's class descriptor.
        class: Box<str>,
        /// The exception's message (`Throwable.getMessage()`), if any.
        message: Option<Box<str>>,
    },
    /// The helper refused the call (outside the whitelist, handle cap, or budget).
    Refused(Box<str>),
}

impl SessionReply {
    /// Encodes the session reply as JSON.
    #[must_use]
    pub fn to_json(&self) -> JsonValue {
        let reply = |k: &str| ("reply", JsonValue::str(k));
        match self {
            Self::Value(v) => JsonValue::object([reply("value"), ("value", v.to_json())]),
            Self::Void => JsonValue::object([reply("void")]),
            Self::Threw { class, message } => {
                let mut members = vec![
                    ("reply".to_owned(), JsonValue::str("threw")),
                    ("class".to_owned(), JsonValue::str(class)),
                ];
                if let Some(msg) = message {
                    members.push(("message".to_owned(), JsonValue::str(msg)));
                }
                JsonValue::Object(members)
            }
            Self::Refused(reason) => {
                JsonValue::object([reply("refused"), ("reason", JsonValue::str(reason))])
            }
        }
    }

    /// Decodes a session reply from JSON.
    ///
    /// # Errors
    ///
    /// [`Error::Decode`] when `v` is not a reply of a known kind or a part of it does not
    /// decode.
    pub fn from_json(v: &JsonValue) -> Result<Self> {
        const WHAT: &str = "session reply";
        Ok(match &*text_field(v, "reply", WHAT)? {
            "value" => Self::Value(SessionValue::from_json(field(v, "value", WHAT)?)?),
            "void" => Self::Void,
            "refused" => Self::Refused(lossy_field(v, "reason", WHAT)?),
            "threw" => {
                let class = text_field(v, "class", WHAT)?;
                if !is_reference_descriptor(&class) {
                    return Err(Error::decode(
                        WHAT,
                        format!("bad exception class `{class}`"),
                    ));
                }
                let message = match v.get("message") {
                    None | Some(JsonValue::Null) => None,
                    Some(m) => Some(
                        m.as_string()
                            .map(String::into_boxed_str)
                            .ok_or_else(|| Error::decode(WHAT, "`message` is not a string"))?,
                    ),
                };
                Self::Threw { class, message }
            }
            other => return Err(Error::decode(WHAT, format!("unknown reply `{other}`"))),
        })
    }

    /// Parses and decodes a session reply from JSON text.
    ///
    /// # Errors
    ///
    /// [`Error::Json`] for text that does not parse, else as [`from_json`](Self::from_json).
    pub fn parse(text: &str) -> Result<Self> {
        Self::from_json(&JsonValue::parse_compact(text)?)
    }
}

/// Stateful Protocol v2 JVM helper session delegate (`docs/VM.md` §3–§4).
///
/// Implemented by the `dexrs` binary over the `tools/jdkhelper` child process; library crates
/// never spawn or hold a process.
pub trait JdkSession: Send + Sync {
    /// Opens a new isolated helper session and returns its session identifier.
    ///
    /// # Errors
    ///
    /// [`JdkFailure`] on an unrecoverable helper infrastructure failure.
    fn open_session(&self) -> std::result::Result<u64, JdkFailure>;

    /// Invokes one allowlisted member within `session`.
    ///
    /// # Errors
    ///
    /// [`JdkFailure`] on an unrecoverable helper infrastructure failure.
    fn call(
        &self,
        session: u64,
        req: &SessionCall,
    ) -> std::result::Result<SessionReply, JdkFailure>;

    /// Closes `session` and drops all handles allocated inside it.
    ///
    /// # Errors
    ///
    /// [`JdkFailure`] on an unrecoverable helper infrastructure failure.
    fn close_session(&self, session: u64) -> std::result::Result<(), JdkFailure>;
}

/// A user-supplied return-value mock for interactive sandbox evaluation (`docs/VM.md` §2–§3).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct EvalMock {
    /// The mocked method or field member reference.
    pub member: MemberRef,
    /// The value returned when `member` is invoked or read.
    pub return_value: WireValue,
}

/// Optional synthetic caller frame for stack-trace inspection during interactive evaluation
/// (`docs/VM.md` §2–§3).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct EvalCallerOverride {
    /// Binary class name (for example `com.example.Main`).
    pub class_name: Box<str>,
    /// Calling method name (for example `onCreate`).
    pub method_name: Box<str>,
    /// Optional source file name (for example `Main.java`).
    pub file_name: Option<Box<str>>,
    /// 1-based line number, or `-1` when unknown.
    pub line_number: i32,
}

/// A declarative method redirect (`target -> replacement`) applied during interactive sandbox
/// evaluation without mutating target DEX bytecode.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct EvalWire {
    /// Target class descriptor (for example `Lcom/example/Target;`).
    pub target_class: String,
    /// Target method name.
    pub target_name: String,
    /// Target method prototype descriptor (for example `(I)I`).
    pub target_descriptor: String,
    /// Replacement class descriptor (for example `Lprobe/Hook;`).
    pub replacement_class: String,
    /// Replacement method name.
    pub replacement_name: String,
    /// Replacement method prototype descriptor (for example `(I)I`).
    pub replacement_descriptor: String,
}

impl EvalWire {
    /// Validates that both target and replacement are well-formed method member references.
    ///
    /// # Errors
    ///
    /// [`Error::Decode`] when either side is not a valid method descriptor.
    pub fn check(&self) -> Result<()> {
        let target = MemberRef::new(
            &self.target_class,
            &self.target_name,
            &self.target_descriptor,
        );
        target.check()?;
        if !target.is_method() {
            return Err(Error::decode(
                "eval wire",
                "wire target must be a method descriptor",
            ));
        }
        let replacement = MemberRef::new(
            &self.replacement_class,
            &self.replacement_name,
            &self.replacement_descriptor,
        );
        replacement.check()?;
        if !replacement.is_method() {
            return Err(Error::decode(
                "eval wire",
                "wire replacement must be a method descriptor",
            ));
        }
        Ok(())
    }
}

/// Structured diagnostic for a missing environment method or field encountered during interactive
/// sandbox evaluation.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct EvalMissingEnv {
    /// Missing member kind (`"method"`, `"native_method"`, `"static_field"`, or `"instance_field"`).
    pub kind: String,
    /// Declaring or target class descriptor (for example `Landroid/provider/Settings$Secure;`).
    pub class: String,
    /// Member name.
    pub name: String,
    /// Method prototype descriptor or field type descriptor.
    pub descriptor: String,
    /// Short explanation of why execution could not proceed.
    pub reason: String,
    /// Calling method signature (`Lclass;->name(desc)`) when available from the call stack.
    pub caller: Option<String>,
    /// Suggested CLI `--mock` flag to unblock execution.
    pub suggested_mock: String,
}

/// Non-mutating read-only overlay code joined in memory alongside the target APK/DEX for one
/// interactive evaluation.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum EvalOverlay {
    /// Pre-compiled `.dex` file on disk.
    DexFile(PathBuf),
    /// `.java` source file on disk compiled on the fly into an in-memory overlay `.dex`.
    JavaFile(PathBuf),
    /// Inline `.java` source text compiled on the fly into an in-memory overlay `.dex`.
    JavaSource {
        /// Basename ending in `.java` (no path separators or traversal).
        filename: String,
        /// Java source code.
        source: String,
    },
}

/// Read-only raw DEX entry exposed by [`EvalApkContext::dex_sources`] so an [`EvalService`] can
/// build an ephemeral combined program with overlays without ever mutating the original APK/DEX.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EvalDexSource {
    /// Display label (for example `classes.dex`).
    pub label: String,
    /// Raw bytes every offset of the DEX entry is relative to.
    pub bytes: Vec<u8>,
    /// Header offset within `bytes` (`0` for standalone DEX, section offset for v041 container).
    pub header_offset: usize,
    /// Whether ART would load this entry.
    pub art_loadable: bool,
}

/// Target method override used when the entry method lives in an overlay class not present in
/// the base target program.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EvalMethodOverride {
    /// Full DEX method descriptor (`Lcls;->name(desc)ret`).
    FullDescriptor(String),
    /// Class descriptor or dotted Java name + method name + optional prototype descriptor (`(I)I`).
    ByClassAndName {
        /// Class DEX descriptor (`Lprobe/Harness;`) or dotted Java name (`probe.Harness`).
        class: String,
        /// Method name.
        name: String,
        /// Optional method prototype descriptor (`(I)I`).
        descriptor: Option<String>,
    },
}

/// Extended sandbox options for [`EvalService::eval_method_with_options`].
/// One setup call executed in order inside the same stateful sandbox session before the main target
/// method (persisting initialized statics, `SharedPreferences`, heap objects, and loaded `.so`s).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EvalSetupCall {
    /// Target setup method selector (descriptor or `class` + `name`).
    pub target: EvalMethodOverride,
    /// Arguments passed to the setup call in declaration order.
    pub args: Vec<WireValue>,
}

/// Default maximum number of call-trace entries recorded during interactive sandbox evaluation
/// (`8_192`; set [`EvalOptions::trace_limit`] to `None` for unlimited tracing bounded only by
/// `max_fuel`).
pub const DEFAULT_EVAL_TRACE_LIMIT: usize = 8_192;

/// Where to write the log of the libc, JNI and system calls native code makes under `use_runidbg`.
/// Off by default. [`EvalOptions::trace_include`] and `trace_exclude` entries that name a library
/// (`libfoo.so`, `[anon]` for unpacked code) choose whose calls are logged.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NativeCallLog {
    /// Print each call to standard error as it happens. For terminal front ends only.
    pub live: bool,
    /// Also keep the log in this file, replacing it.
    pub file: Option<PathBuf>,
}

/// Extended options for interactive sandbox evaluation beyond the base [`EvalRequest`]
/// (minimum API level, silent logging, method wires, non-mutating overlays, device profile,
/// setup calls, call-trace limits/filters, and optional `runidbg` ARM64 co-emulation).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EvalOptions {
    /// Minimum Android API level (`None` inherits manifest `minSdkVersion` or defaults to `21`).
    pub min_sdk: Option<u32>,
    /// Whether `android.util.Log`, `System.out`/`err`, and `Throwable.printStackTrace` are
    /// silently stubbed (defaults to `true`).
    pub silent_logging: bool,
    /// Declarative method redirects (`target -> replacement`).
    pub wires: Vec<EvalWire>,
    /// Non-mutating overlays joined in memory alongside the target DEX files.
    pub overlays: Vec<EvalOverlay>,
    /// Optional target method selector when the entry method itself lives in an overlay class not
    /// present in the base target program.
    pub target_method_override: Option<EvalMethodOverride>,
    /// Optional Android device profile preset (`pixel8pro`, `pixel5`, `s24ultra`, `xiaomi14`).
    pub device: Option<String>,
    /// Whether to bridge `System.loadLibrary` and `ACC_NATIVE` calls to an external `runidbg-cli`
    /// ARM64 emulator subprocess with bidirectional JNI callbacks.
    pub use_runidbg: bool,
    /// Explicit path to the `runidbg-cli` binary (auto-discovered when `None`).
    pub runidbg_path: Option<PathBuf>,
    /// Ordered setup calls run in the same stateful `SandboxSession` before the main target call.
    pub setup_calls: Vec<EvalSetupCall>,
    /// Maximum call-trace entries recorded when `trace_calls` is enabled (`None` = unlimited,
    /// bounded only by `max_fuel`; defaults to `Some(DEFAULT_EVAL_TRACE_LIMIT)` = `Some(8_192)`).
    pub trace_limit: Option<usize>,
    /// When `true`, only record calls targeting program/overlay DEX methods (skip JDK/framework).
    pub trace_program_only: bool,
    /// Non-empty include patterns (OR-matched substring against DEX method descriptor or dotted
    /// class name) applied before consuming `trace_limit`.
    pub trace_include: Vec<String>,
    /// Exclude patterns (substring against DEX method descriptor or dotted class name; wins over
    /// `trace_include`) applied before consuming `trace_limit`.
    pub trace_exclude: Vec<String>,
    /// Log of the calls native code makes.
    pub native_log: NativeCallLog,
    /// Method descriptor/substring patterns whose arguments and return values are tapped into
    /// [`EvalReport::events`] as [`EvalEventKind::CallCapture`] records.
    pub capture_calls: Vec<String>,
    /// Optional canned offline HTTP responses matched by URL prefix/substring when sandboxed
    /// code reads from `HttpURLConnection.getInputStream()`.
    pub http_mocks: Vec<EvalHttpMock>,
    /// Class/package wildcard noop mock patterns (e.g. `"io.sentry.**"`, `"com.foo.Bar.*"`).
    pub wildcard_mocks: Vec<String>,
    /// Initial VFS overrides: `Some(bytes)` seeds a file at the path, `None` hides/deletes it.
    pub vfs_seeds: VfsSeedList,
    /// Optional Android package name override.
    pub package_override: Option<String>,
    /// Optional session-wide default member mocks applied to `setup_calls` and every
    /// `eval_session_call` (per-call mocks take precedence).
    pub session_mocks: Vec<EvalMock>,
}

impl Default for EvalOptions {
    fn default() -> Self {
        Self {
            min_sdk: None,
            silent_logging: true,
            wires: Vec::new(),
            overlays: Vec::new(),
            target_method_override: None,
            device: None,
            use_runidbg: false,
            runidbg_path: None,
            setup_calls: Vec::new(),
            trace_limit: Some(DEFAULT_EVAL_TRACE_LIMIT),
            trace_program_only: false,
            trace_include: Vec::new(),
            trace_exclude: Vec::new(),
            native_log: NativeCallLog::default(),
            capture_calls: Vec::new(),
            http_mocks: Vec::new(),
            wildcard_mocks: Vec::new(),
            vfs_seeds: Vec::new(),
            package_override: None,
            session_mocks: Vec::new(),
        }
    }
}

/// Initial VFS seed/whiteout list: `Some(bytes)` seeds a file, `None` hides/whiteouts the path.
pub type VfsSeedList = Vec<(String, Option<Vec<u8>>)>;

/// Known composable sandbox preset bundle names supported across CLI, scripts, MCP, and LSP.
pub const KNOWN_EVAL_PRESETS: &[&str] = &[
    "clean-device",
    "root-clean",
    "telemetry-noop",
    "net-offline",
    "all-permissions",
    "dexguard",
];

/// Accumulated sandbox defaults produced by expanding one or more [`KNOWN_EVAL_PRESETS`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EvalPresetBundle {
    /// Concrete member mocks contributed by presets.
    pub mocks: Vec<EvalMock>,
    /// Class/package wildcard noop patterns contributed by presets.
    pub wildcard_mocks: Vec<String>,
    /// Initial VFS seeds or whiteouts (`None`) contributed by presets.
    pub vfs_seeds: VfsSeedList,
    /// Canned offline HTTP responses contributed by presets.
    pub http_mocks: Vec<EvalHttpMock>,
    /// Default device profile applied when the caller did not specify one explicitly.
    pub default_device: Option<String>,
    /// Minimum fuel floor applied when the caller kept the default fuel budget.
    pub min_fuel: Option<u64>,
}

/// Expands one or more composable preset bundle names (`clean-device`, `root-clean`,
/// `telemetry-noop`, `net-offline`, `all-permissions`, `dexguard`) into an [`EvalPresetBundle`].
///
/// # Errors
///
/// Returns an error message when an unknown preset name is supplied.
pub fn expand_eval_presets(names: &[String]) -> std::result::Result<EvalPresetBundle, String> {
    let mut out = EvalPresetBundle::default();
    for raw in names {
        apply_one_eval_preset(raw.trim(), &mut out)?;
    }
    Ok(out)
}

fn preset_str_value(s: &str) -> WireValue {
    WireValue::String(s.encode_utf16().collect::<Vec<u16>>().into_boxed_slice())
}

fn apply_one_eval_preset(
    name: &str,
    out: &mut EvalPresetBundle,
) -> std::result::Result<(), String> {
    match name.to_ascii_lowercase().as_str() {
        "clean-device" => {
            if out.default_device.is_none() {
                out.default_device = Some("pixel8pro".to_owned());
            }
            out.mocks.push(EvalMock {
                member: MemberRef::new("Landroid/os/Debug;", "isDebuggerConnected", "()Z"),
                return_value: WireValue::Boolean(false),
            });
            out.mocks.push(EvalMock {
                member: MemberRef::new("Landroid/os/Debug;", "waitingForDebugger", "()Z"),
                return_value: WireValue::Boolean(false),
            });
            out.mocks.push(EvalMock {
                member: MemberRef::new("Landroid/os/Build;", "TAGS", "Ljava/lang/String;"),
                return_value: preset_str_value("release-keys"),
            });
            out.mocks.push(EvalMock {
                member: MemberRef::new("Landroid/os/Build;", "TYPE", "Ljava/lang/String;"),
                return_value: preset_str_value("user"),
            });
        }
        "root-clean" => {
            for su_path in [
                "/system/bin/su",
                "/system/xbin/su",
                "/sbin/su",
                "/su/bin/su",
                "/data/local/su",
                "/data/local/bin/su",
                "/data/local/xbin/su",
                "/system/app/Superuser.apk",
                "/sbin/.magisk",
                "/data/adb/magisk",
            ] {
                out.vfs_seeds.push((su_path.to_owned(), None));
            }
            out.wildcard_mocks
                .push("com.scottyab.rootbeer.**".to_owned());
        }
        "telemetry-noop" => {
            for pat in [
                "io.sentry.**",
                "com.google.firebase.analytics.**",
                "com.google.firebase.crashlytics.**",
                "com.appsflyer.**",
                "com.adjust.sdk.**",
                "com.facebook.appevents.**",
                "com.datadog.android.**",
                "com.bugsnag.android.**",
                "com.mixpanel.android.**",
                "com.amplitude.**",
                "com.segment.analytics.**",
            ] {
                out.wildcard_mocks.push(pat.to_owned());
            }
        }
        "net-offline" => {
            out.http_mocks.push(EvalHttpMock {
                url_prefix: Box::from(""),
                status: 200,
                body: b"{}".to_vec(),
            });
        }
        "all-permissions" => {
            out.mocks.push(EvalMock {
                member: MemberRef::new(
                    "Landroid/content/Context;",
                    "checkSelfPermission",
                    "(Ljava/lang/String;)I",
                ),
                return_value: WireValue::Int(0),
            });
            out.mocks.push(EvalMock {
                member: MemberRef::new(
                    "Landroid/content/Context;",
                    "checkCallingOrSelfPermission",
                    "(Ljava/lang/String;)I",
                ),
                return_value: WireValue::Int(0),
            });
            out.mocks.push(EvalMock {
                member: MemberRef::new(
                    "Landroid/content/pm/PackageManager;",
                    "checkPermission",
                    "(Ljava/lang/String;Ljava/lang/String;)I",
                ),
                return_value: WireValue::Int(0),
            });
        }
        "dexguard" => {
            apply_one_eval_preset("clean-device", out)?;
            apply_one_eval_preset("root-clean", out)?;
            apply_one_eval_preset("telemetry-noop", out)?;
            out.min_fuel = Some(out.min_fuel.unwrap_or(0).max(50_000_000));
        }
        _ => {
            return Err(format!(
                "unknown preset `{name}`: expected one of {}",
                KNOWN_EVAL_PRESETS.join(", ")
            ));
        }
    }
    Ok(())
}

/// One canned offline HTTP response for sandboxed `HttpURLConnection` calls (never opens a real
/// network socket).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EvalHttpMock {
    /// URL prefix or substring to match (empty string matches any URL).
    pub url_prefix: Box<str>,
    /// HTTP status code returned by `getResponseCode()` (defaults to `200`).
    pub status: u16,
    /// Raw response body bytes served by `getInputStream()`.
    pub body: Vec<u8>,
}

/// One resource of the APK's `resources.arsc`, for [`EvalApkContext::resource_entry`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EvalResourceEntry {
    /// Resource package name.
    pub package: String,
    /// Resource type name (`"string"`, `"bool"`, ...).
    pub type_name: String,
    /// Resource entry name.
    pub name: String,
    /// Display form of the default value: a string, `true`/`false`, a decimal or `0x` hex number,
    /// or `@0x........` for a reference; `None` for a bag.
    pub value: Option<String>,
}

/// The value of a manifest `<meta-data>`, for [`EvalManifestComponent::meta_data`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EvalMetaValue {
    /// A string.
    Text(String),
    /// An integer or a colour, or the id an `android:resource` names.
    Int(i32),
    /// The bits of a `float`.
    Float(u32),
    /// A boolean.
    Bool(bool),
    /// An `android:value` that refers to a resource, whose value counts.
    Resource(u32),
}

/// One `<activity>`, `<service>`, `<receiver>` or `<provider>` of the manifest, for
/// [`EvalApkContext::manifest_components`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EvalManifestComponent {
    /// The tag: `"activity"`, `"activity-alias"`, `"service"`, `"receiver"` or `"provider"`.
    pub kind: &'static str,
    /// The full class name, with dots.
    pub name: String,
    /// Whether other apps may reach it.
    pub exported: bool,
    /// `android:enabled`: a boolean, or the resource that holds it.
    pub enabled: EvalMetaValue,
    /// `android:permission`.
    pub permission: Option<String>,
    /// `android:process`, as written.
    pub process: Option<String>,
    /// `android:authorities`.
    pub authorities: Option<String>,
    /// Its `<meta-data>`, by name.
    pub meta_data: Vec<(String, EvalMetaValue)>,
}

/// Read-only APK metadata and resources exposed to interactive sandbox evaluation
/// (`docs/VM.md` §2–§3).
pub trait EvalApkContext: Send + Sync {
    /// The APK's manifest package name, if available.
    fn package_name(&self) -> Option<&str>;

    /// The APK's manifest version code, if available.
    fn version_code(&self) -> Option<i64>;

    /// Resolves an Android string resource by its 32-bit resource ID.
    fn string_resource(&self, res_id: u32) -> Option<String>;

    /// Resolves an Android resource by its 32-bit resource ID, if `resources.arsc` is available.
    fn resource_entry(&self, _res_id: u32) -> Option<EvalResourceEntry> {
        None
    }

    /// Resolves a 32-bit Android resource ID by `(name, def_type, def_package)` (for
    /// `Resources.getIdentifier(String, String, String)`), if `resources.arsc` is available.
    fn resource_id(&self, _name: &str, _def_type: &str, _def_pkg: &str) -> Option<u32> {
        None
    }

    /// Reads a file from the APK's `assets/` directory by relative path.
    fn read_asset(&self, path: &str) -> Option<Vec<u8>>;

    /// The APK's manifest `minSdkVersion`, if available.
    fn min_sdk(&self) -> Option<u32> {
        None
    }

    /// The APK's manifest `versionName`, if available.
    fn version_name(&self) -> Option<&str> {
        None
    }

    /// DER-encoded X.509 signing certificates extracted from the APK (`META-INF/*.RSA` /
    /// `*.DSA` / `*.EC` PKCS#7 `SignedData` or APK Signature Scheme v2/v3), if available.
    fn signing_certs(&self) -> Vec<Vec<u8>> {
        Vec::new()
    }

    /// Reads an ARM64 native library from the APK's `lib/arm64-v8a/` directory by filename
    /// (e.g. `"libfoo.so"`), bounded to a safe maximum size.
    fn native_lib(&self, _filename: &str) -> Option<Vec<u8>> {
        None
    }

    /// Lists ARM64 native library filenames present under `lib/arm64-v8a/` in the APK.
    fn list_native_libs(&self) -> Vec<String> {
        Vec::new()
    }

    /// The manifest's `<application android:extractNativeLibs>`. Android takes a missing one as
    /// `true`: the installer copies the libraries out of the APK.
    fn extract_native_libs(&self) -> Option<bool> {
        None
    }

    /// The names of the manifest's `<uses-permission>`, `None` without a manifest.
    fn requested_permissions(&self) -> Option<Vec<String>> {
        None
    }

    /// The components the manifest declares.
    fn manifest_components(&self) -> Vec<EvalManifestComponent> {
        Vec::new()
    }

    /// The `<meta-data>` of the manifest's `<application>` itself.
    fn application_meta_data(&self) -> Vec<(String, EvalMetaValue)> {
        Vec::new()
    }

    /// The resource of the manifest's `<application android:icon>`, if it names one.
    fn application_icon(&self) -> Option<u32> {
        None
    }

    /// Reads a raw resource (e.g. `res/raw/*`) by its 32-bit Android resource ID, bounded to a
    /// safe maximum size.
    fn raw_resource(&self, _res_id: u32) -> Option<Vec<u8>> {
        None
    }

    /// Reads an arbitrary entry from the APK ZIP archive by relative entry path (e.g.
    /// `"AndroidManifest.xml"`, `"classes.dex"`, `"assets/cfg.bin"`), bounded to a safe maximum
    /// size.
    fn read_apk_entry(&self, _entry_path: &str) -> Option<Vec<u8>> {
        None
    }

    /// Returns the uncompressed byte size of an APK entry from archive/filesystem metadata
    /// without decompressing its payload, if available.
    fn apk_entry_size(&self, _entry_path: &str) -> Option<u64> {
        None
    }

    /// Lists entry names present in the APK ZIP archive (sorted, bounded).
    fn list_apk_entries(&self) -> Vec<String> {
        Vec::new()
    }

    /// Raw APK/ZIP container bytes when opened from a memory-mapped archive, allowing native
    /// bridges such as `runidbg` to mount `/data/app/<pkg>/base.apk` into `emu.vfs`.
    fn apk_bytes(&self) -> Option<&[u8]> {
        None
    }

    /// Read-only target DEX buffers for combining with in-memory overlays without mutating the
    /// original APK/DEX.
    fn dex_sources(&self) -> Option<Vec<EvalDexSource>> {
        None
    }
}

/// Inputs and limits for one interactive method evaluation (`docs/VM.md` §3).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EvalRequest {
    /// Target method to invoke.
    pub method: dexrs_model::MethodId,
    /// Arguments in declaration order (receiver first for instance methods).
    pub args: Vec<WireValue>,
    /// User-supplied member mocks applied during this evaluation.
    pub mocks: Vec<EvalMock>,
    /// Maximum fuel budget for the evaluation.
    pub max_fuel: u64,
    /// Maximum call-stack depth.
    pub max_depth: usize,
    /// Whether the JVM helper may be consulted for allowlisted JDK members.
    pub use_jdk_helper: bool,
    /// Whether to record a call trace in [`EvalResponse::trace`].
    pub trace_calls: bool,
    /// Optional synthetic caller frame prepended to the call stack.
    pub caller: Option<EvalCallerOverride>,
}

/// One entry in an interactive evaluation's call trace (`docs/VM.md` §3).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct EvalTraceEntry {
    /// 0-based call depth of the invocation.
    pub depth: u16,
    /// Target method signature.
    pub method: Box<str>,
    /// Compact summary of the arguments passed to the call.
    pub args_summary: Box<str>,
    /// Compact summary of the call outcome.
    pub outcome: Box<str>,
}

/// A static field mutated during a sandboxed evaluation (`docs/VM.md` §3).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct EvalStaticChange {
    /// Field signature (for example `Lpkg/Cls;->FIELD:I`).
    pub field: Box<str>,
    /// Final value stored in the static field.
    pub value: WireValue,
}

/// Terminal outcome of an interactive evaluation (`docs/VM.md` §3).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum EvalStatus {
    /// The method returned a value.
    Returned,
    /// The method completed normally with a `void` return type.
    Void,
    /// The method terminated with an uncaught exception.
    Threw,
    /// Evaluation refused to proceed (budget, unmodelled operation, etc.).
    Refused,
}

/// Result of one interactive method evaluation (`docs/VM.md` §3).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EvalResponse {
    /// Overall outcome status.
    pub status: EvalStatus,
    /// Returned value when `status` is [`EvalStatus::Returned`].
    pub value: Option<WireValue>,
    /// Exception class descriptor when `status` is [`EvalStatus::Threw`].
    pub threw_class: Option<Box<str>>,
    /// Exception message when `status` is [`EvalStatus::Threw`].
    pub threw_message: Option<Box<str>>,
    /// Formatted stack frames when `status` is [`EvalStatus::Threw`].
    pub stack_trace: Vec<Box<str>>,
    /// Refusal reason when `status` is [`EvalStatus::Refused`].
    pub refusal: Option<Box<str>>,
    /// Recorded call trace when [`EvalRequest::trace_calls`] was enabled.
    pub trace: Vec<EvalTraceEntry>,
    /// Static fields mutated during the sandboxed evaluation.
    pub mutated_statics: Vec<EvalStaticChange>,
    /// Total fuel consumed by the evaluation.
    pub fuel_used: u64,
}

/// Category of a binary artifact captured during sandbox evaluation.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum EvalArtifactKind {
    /// A file written to the sandbox's in-memory virtual filesystem (`FileOutputStream`, etc.).
    VfsFile,
    /// A DEX payload passed to `InMemoryDexClassLoader`, `DexClassLoader`, or `DexFile`.
    DynamicDex,
    /// A JAR/ZIP payload passed to `DexClassLoader`, `PathClassLoader`, or `DexFile`.
    DynamicJar,
}

impl EvalArtifactKind {
    /// Stable lowercase wire label used in CLI JSON and MCP/LSP responses.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::VfsFile => "vfs_file",
            Self::DynamicDex => "dynamic_dex",
            Self::DynamicJar => "dynamic_jar",
        }
    }
}

/// One binary artifact captured during sandbox execution (a dropped VFS file or dynamically
/// loaded stage-2 DEX/JAR payload).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EvalArtifact {
    /// Artifact category.
    pub kind: EvalArtifactKind,
    /// Virtual path or descriptive label (e.g. `"/data/data/com.app/files/stage2.dex"` or
    /// `"in-memory-dex-0.dex"`).
    pub path: Box<str>,
    /// Raw artifact bytes (bounded by the sandbox's VFS/artifact byte cap).
    pub bytes: Vec<u8>,
}

/// Category of a runtime event captured by an offline sandbox sink or call tap.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum EvalEventKind {
    /// An offline `HttpURLConnection` / `URLConnection` request (method, URL, headers, body).
    HttpRequest,
    /// An offline `InetAddress.getByName` / `getAllByName` DNS lookup.
    DnsLookup,
    /// An offline `Socket` connection attempt (`host:port`).
    SocketConnect,
    /// An offline `Runtime.exec` or `ProcessBuilder.start` command invocation.
    ProcessExec,
    /// A tapped method call matching `EvalOptions::capture_calls` (arguments + return value).
    CallCapture,
    /// A Java exception raised inside the sandbox (framework- or guest-thrown), with where it
    /// was thrown and which frame caught it: shows the real failure behind a guest that
    /// swallows or re-wraps errors.
    Exception,
}

impl EvalEventKind {
    /// Stable lowercase wire label used in CLI JSON and MCP/LSP responses.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::HttpRequest => "http_request",
            Self::DnsLookup => "dns_lookup",
            Self::SocketConnect => "socket_connect",
            Self::ProcessExec => "process_exec",
            Self::CallCapture => "call_capture",
            Self::Exception => "exception",
        }
    }
}

/// One structured runtime event captured during offline sandbox execution (C2 URL/beacon, DNS
/// query, socket connect, shell command, or tapped call buffer).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EvalCapturedEvent {
    /// Event category.
    pub kind: EvalEventKind,
    /// Target identifier (URL, hostname, `host:port`, executable, or method descriptor).
    pub target: Box<str>,
    /// Human-readable summary (HTTP method + headers, command args, or call args/return).
    pub detail: Box<str>,
    /// Optional raw payload bytes (for example HTTP POST body or tapped `byte[]` return/arg).
    pub body: Option<Vec<u8>>,
}

/// Result returned when opening a persistent stateful evaluation session via
/// [`EvalService::open_eval_session`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EvalSessionOpenResult {
    /// Opaque session identifier passed to subsequent `call_eval_session` / `close_eval_session`.
    pub session_id: Box<str>,
    /// Reports for any `setup_calls` executed while initializing the session.
    pub setup_reports: Vec<EvalReport>,
}

/// Per-call parameters for invoking a method inside an open persistent evaluation session.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EvalSessionCallRequest {
    /// Target method selector (`FullDescriptor` or `ByClassAndName`).
    pub target: EvalMethodOverride,
    /// Arguments in declaration order.
    pub args: Vec<WireValue>,
    /// User-supplied member mocks applied for this call.
    pub mocks: Vec<EvalMock>,
    /// Maximum fuel budget for this call.
    pub max_fuel: u64,
    /// Maximum call-stack depth for this call.
    pub max_depth: usize,
    /// Whether the JVM helper may be consulted.
    pub use_jdk_helper: bool,
    /// Whether to record a call trace.
    pub trace_calls: bool,
    /// Optional synthetic caller frame override.
    pub caller: Option<EvalCallerOverride>,
    /// Per-call trace / capture / HTTP mock overrides.
    pub options: EvalOptions,
}

/// Summary returned when closing a persistent evaluation session via
/// [`EvalService::close_eval_session`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EvalSessionCloseResult {
    /// Whether the session existed and was closed.
    pub closed: bool,
    /// Total method calls executed during the session.
    pub total_calls: u64,
    /// Total fuel consumed across all calls in the session.
    pub total_fuel: u64,
    /// All binary artifacts captured across the session.
    pub artifacts: Vec<EvalArtifact>,
    /// All runtime events captured across the session.
    pub events: Vec<EvalCapturedEvent>,
}

/// Rich result of one interactive method evaluation, pairing [`EvalResponse`] with structured
/// [`EvalMissingEnv`] diagnostics, captured [`EvalArtifact`] payloads, and captured
/// [`EvalCapturedEvent`] records.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EvalReport {
    /// Standard evaluation response.
    pub response: EvalResponse,
    /// Deduplicated missing-environment diagnostics collected during sandbox execution.
    pub missing_env: Vec<EvalMissingEnv>,
    /// Binary artifacts captured during sandbox execution (dropped VFS files and dynamically
    /// loaded stage-2 DEX/JAR payloads).
    pub artifacts: Vec<EvalArtifact>,
    /// Offline C2, DNS, socket, command-exec, and tapped-call events captured during execution.
    pub events: Vec<EvalCapturedEvent>,
}

impl From<EvalResponse> for EvalReport {
    fn from(response: EvalResponse) -> Self {
        Self {
            response,
            missing_env: Vec::new(),
            artifacts: Vec::new(),
            events: Vec::new(),
        }
    }
}

/// Server-neutral evaluation bridge (`docs/VM.md` §3).
///
/// Implemented by the `dexrs` binary over `dexrs-vm` so `dexrs-server` can serve interactive
/// evaluation requests without depending on `dexrs-vm` or `dexrs-deobf`.
pub trait EvalService: Send + Sync {
    /// Evaluates `req.method` over `program`, using `lift` to lift method IR on demand.
    fn eval_method(
        &self,
        program: &dexrs_model::Program<'_>,
        lift: &(
             dyn Fn(dexrs_model::MethodId, &mut dexrs_ir::Fuel) -> Option<dexrs_ir::MethodIr> + Sync
         ),
        apk_ctx: Option<&dyn EvalApkContext>,
        req: &EvalRequest,
    ) -> EvalResponse;

    /// Evaluates `req.method` with extended sandbox options (`min_sdk`, `silent_logging`, `wires`,
    /// `overlays`, `setup_calls`, `runidbg`) and returns structured [`EvalMissingEnv`] diagnostics.
    ///
    /// The default implementation fails closed whenever `opts` requests overlays, wires, a target
    /// method override, setup calls, or `runidbg` co-emulation so backends that do not implement
    /// extended evaluation never silently execute a placeholder method ID or ignore redirects,
    /// setup calls, or native bridging.
    ///
    /// # Errors
    ///
    /// Returns a human-readable error message when extended options are unsupported by the
    /// backend, overlay loading/compilation fails, or an overlay class collides with a target APK
    /// class.
    fn eval_method_with_options(
        &self,
        program: &dexrs_model::Program<'_>,
        lift: &(
             dyn Fn(dexrs_model::MethodId, &mut dexrs_ir::Fuel) -> Option<dexrs_ir::MethodIr> + Sync
         ),
        apk_ctx: Option<&dyn EvalApkContext>,
        req: &EvalRequest,
        opts: &EvalOptions,
    ) -> std::result::Result<EvalReport, String> {
        if !opts.overlays.is_empty()
            || !opts.wires.is_empty()
            || opts.target_method_override.is_some()
            || !opts.setup_calls.is_empty()
            || opts.use_runidbg
            || opts.runidbg_path.is_some()
            || !opts.capture_calls.is_empty()
            || !opts.http_mocks.is_empty()
        {
            return Err(
                "this eval backend does not support overlays, wires, target overrides, setup calls, runidbg, capture_calls, or http_mocks"
                    .to_owned(),
            );
        }
        Ok(EvalReport::from(
            self.eval_method(program, lift, apk_ctx, req),
        ))
    }

    /// Opens a persistent stateful sandbox session bound to `apk_ctx` and `opts` (retaining live
    /// heap, initialized statics, `SharedPreferences`, VFS, `JdkSession`, and optional `runidbg`
    /// ARM64 process across subsequent [`Self::call_eval_session`] calls).
    ///
    /// # Errors
    ///
    /// Returns an error if stateful sessions are unsupported, the session limit is reached,
    /// overlays fail to compile, or a setup call fails.
    fn open_eval_session(
        &self,
        _apk_ctx: Arc<dyn EvalApkContext>,
        _opts: &EvalOptions,
    ) -> std::result::Result<EvalSessionOpenResult, String> {
        Err("stateful eval sessions are not supported by this EvalService backend".to_owned())
    }

    /// Executes one method call inside an open persistent evaluation session.
    ///
    /// # Errors
    ///
    /// Returns an error if `session_id` is unknown/expired or method resolution fails.
    fn call_eval_session(
        &self,
        _session_id: &str,
        _req: &EvalSessionCallRequest,
    ) -> std::result::Result<EvalReport, String> {
        Err("stateful eval sessions are not supported by this EvalService backend".to_owned())
    }

    /// Closes an open persistent evaluation session, releasing its heap, JVM helper, and native
    /// emulator resources and returning final session statistics and captured artifacts/events.
    ///
    /// # Errors
    ///
    /// Returns an error if `session_id` is unknown or already closed.
    fn close_eval_session(
        &self,
        _session_id: &str,
    ) -> std::result::Result<EvalSessionCloseResult, String> {
        Err("stateful eval sessions are not supported by this EvalService backend".to_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::value::WireArray;

    #[test]
    fn session_values_round_trip() {
        let cases = [
            SessionValue::Wire(WireValue::Int(42)),
            SessionValue::Wire(WireValue::Long(i64::MIN)),
            SessionValue::Wire(WireValue::string("hello")),
            SessionValue::Wire(WireValue::Array(WireArray::Byte(vec![1, -2, 127]))),
            SessionValue::Wire(WireValue::Null("Ljava/lang/String;".into())),
            SessionValue::Handle {
                id: 0,
                class: "Ljava/util/ArrayList;".into(),
            },
            SessionValue::Handle {
                id: u64::MAX,
                class: "Ljavax/crypto/Cipher;".into(),
            },
        ];
        for v in cases {
            assert!(v.check().is_ok(), "{v:?}");
            let text = v.to_json().to_json();
            assert_eq!(SessionValue::parse(&text).unwrap(), v, "{text}");
        }
        let handle = SessionValue::Handle {
            id: 7,
            class: "Ljava/io/ByteArrayOutputStream;".into(),
        };
        assert_eq!(
            handle.to_json().to_json(),
            r#"{"t":"handle","id":7,"class":"Ljava/io/ByteArrayOutputStream;"}"#
        );
    }

    #[test]
    fn session_calls_and_replies_round_trip() {
        let call = SessionCall {
            member: MemberRef::new("Ljavax/crypto/Cipher;", "update", "([B)[B"),
            receiver: Some(SessionValue::Handle {
                id: 3,
                class: "Ljavax/crypto/Cipher;".into(),
            }),
            args: vec![SessionValue::Wire(WireValue::Array(WireArray::Byte(vec![
                10, 20, 30,
            ])))],
        };
        assert!(call.check().is_ok());
        let text = call.to_json().to_json();
        assert_eq!(SessionCall::parse(&text).unwrap(), call, "{text}");

        let static_call = SessionCall {
            member: MemberRef::new(
                "Ljavax/crypto/Cipher;",
                "getInstance",
                "(Ljava/lang/String;)Ljavax/crypto/Cipher;",
            ),
            receiver: None,
            args: vec![SessionValue::Wire(WireValue::string("AES/GCM/NoPadding"))],
        };
        assert!(static_call.check().is_ok());
        let text = static_call.to_json().to_json();
        assert!(text.contains(r#""receiver":null"#));
        assert_eq!(SessionCall::parse(&text).unwrap(), static_call, "{text}");

        let replies = [
            SessionReply::Value(SessionValue::Wire(WireValue::string("ok"))),
            SessionReply::Value(SessionValue::Handle {
                id: 19,
                class: "Ljava/util/zip/GZIPInputStream;".into(),
            }),
            SessionReply::Void,
            SessionReply::Threw {
                class: "Ljavax/crypto/BadPaddingException;".into(),
                message: Some("bad padding".into()),
            },
            SessionReply::Threw {
                class: "Ljava/lang/NullPointerException;".into(),
                message: None,
            },
            SessionReply::Refused("handle cap exceeded".into()),
        ];
        for reply in replies {
            let text = reply.to_json().to_json();
            assert_eq!(SessionReply::parse(&text).unwrap(), reply, "{text}");
        }
        // Explicit `"message": null` also decodes to `None`.
        assert_eq!(
            SessionReply::parse(
                r#"{"reply":"threw","class":"Ljava/lang/RuntimeException;","message":null}"#
            )
            .unwrap(),
            SessionReply::Threw {
                class: "Ljava/lang/RuntimeException;".into(),
                message: None,
            }
        );
    }

    #[test]
    fn malformed_session_frames_are_refused() {
        for bad in [
            r#"{"t":"handle","id":-1,"class":"Ljava/lang/Object;"}"#,
            r#"{"t":"handle","id":"1","class":"Ljava/lang/Object;"}"#,
            r#"{"t":"handle","id":1,"class":"I"}"#,
            r#"{"t":"handle","id":1}"#,
            r"42",
        ] {
            assert!(SessionValue::parse(bad).is_err(), "{bad}");
        }
        for bad in [
            r#"{"class":"Ljava/lang/Math;","name":"PI","descriptor":"D","receiver":null,"args":[]}"#,
            r#"{"class":"Ljava/lang/Math;","name":"abs","descriptor":"(I)I","args":[]}"#,
            r#"{"class":"Ljava/lang/Math;","name":"abs","descriptor":"(I)I","receiver":null,"args":[1]}"#,
        ] {
            assert!(SessionCall::parse(bad).is_err(), "{bad}");
        }
        for bad in [
            r#"{"reply":"value"}"#,
            r#"{"reply":"threw","class":"I"}"#,
            r#"{"reply":"threw","class":"Ljava/lang/Error;","message":123}"#,
            r#"{"reply":"refused"}"#,
            r#"{"reply":"other"}"#,
        ] {
            assert!(SessionReply::parse(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn eval_wire_and_options_defaults_validate() {
        let good = EvalWire {
            target_class: "Lcom/example/Target;".to_owned(),
            target_name: "bad".to_owned(),
            target_descriptor: "()I".to_owned(),
            replacement_class: "Lprobe/Hook;".to_owned(),
            replacement_name: "good".to_owned(),
            replacement_descriptor: "()I".to_owned(),
        };
        assert!(good.check().is_ok());

        let field_wire = EvalWire {
            target_descriptor: "I".to_owned(),
            ..good.clone()
        };
        assert!(field_wire.check().is_err());

        let bad_repl = EvalWire {
            replacement_class: "not_a_desc".to_owned(),
            ..good
        };
        assert!(bad_repl.check().is_err());

        let opts = EvalOptions::default();
        assert!(opts.silent_logging);
        assert!(opts.min_sdk.is_none());
        assert!(opts.wires.is_empty());
        assert!(opts.overlays.is_empty());
        assert!(opts.target_method_override.is_none());
        assert_eq!(opts.trace_limit, Some(DEFAULT_EVAL_TRACE_LIMIT));
        assert_eq!(DEFAULT_EVAL_TRACE_LIMIT, 8_192);
        assert!(!opts.trace_program_only);
        assert!(opts.trace_include.is_empty());
        assert!(opts.trace_exclude.is_empty());
    }

    #[test]
    fn default_eval_method_with_options_fails_closed_on_extended_options() {
        struct LegacyService;

        impl EvalService for LegacyService {
            fn eval_method(
                &self,
                _program: &dexrs_model::Program<'_>,
                _lift: &(
                     dyn Fn(
                    dexrs_model::MethodId,
                    &mut dexrs_ir::Fuel,
                ) -> Option<dexrs_ir::MethodIr>
                         + Sync
                 ),
                _apk_ctx: Option<&dyn EvalApkContext>,
                _req: &EvalRequest,
            ) -> EvalResponse {
                EvalResponse {
                    status: EvalStatus::Void,
                    value: None,
                    threw_class: None,
                    threw_message: None,
                    stack_trace: Vec::new(),
                    refusal: None,
                    trace: Vec::new(),
                    mutated_statics: Vec::new(),
                    fuel_used: 1,
                }
            }
        }

        let program = dexrs_model::Program::new();
        let lift = |_m: dexrs_model::MethodId, _f: &mut dexrs_ir::Fuel| None;
        let req = EvalRequest {
            method: dexrs_model::MethodId(0),
            args: Vec::new(),
            mocks: Vec::new(),
            max_fuel: 100,
            max_depth: 8,
            use_jdk_helper: false,
            trace_calls: false,
            caller: None,
        };
        let svc = LegacyService;

        assert!(
            svc.eval_method_with_options(&program, &lift, None, &req, &EvalOptions::default())
                .is_ok()
        );

        let with_overlay = EvalOptions {
            overlays: vec![EvalOverlay::JavaSource {
                filename: "K.java".to_owned(),
                source: "class K {}".to_owned(),
            }],
            ..EvalOptions::default()
        };
        assert!(
            svc.eval_method_with_options(&program, &lift, None, &req, &with_overlay)
                .is_err()
        );

        let with_wire = EvalOptions {
            wires: vec![EvalWire {
                target_class: "La/A;".to_owned(),
                target_name: "m".to_owned(),
                target_descriptor: "()V".to_owned(),
                replacement_class: "Lb/B;".to_owned(),
                replacement_name: "n".to_owned(),
                replacement_descriptor: "()V".to_owned(),
            }],
            ..EvalOptions::default()
        };
        assert!(
            svc.eval_method_with_options(&program, &lift, None, &req, &with_wire)
                .is_err()
        );

        let with_override = EvalOptions {
            target_method_override: Some(EvalMethodOverride::ByClassAndName {
                class: "probe.K".to_owned(),
                name: "run".to_owned(),
                descriptor: None,
            }),
            ..EvalOptions::default()
        };
        assert!(
            svc.eval_method_with_options(&program, &lift, None, &req, &with_override)
                .is_err()
        );

        let with_setup = EvalOptions {
            setup_calls: vec![EvalSetupCall {
                target: EvalMethodOverride::FullDescriptor("La/A;->init()V".to_owned()),
                args: Vec::new(),
            }],
            ..EvalOptions::default()
        };
        assert!(
            svc.eval_method_with_options(&program, &lift, None, &req, &with_setup)
                .is_err()
        );

        let with_runidbg = EvalOptions {
            use_runidbg: true,
            ..EvalOptions::default()
        };
        assert!(
            svc.eval_method_with_options(&program, &lift, None, &req, &with_runidbg)
                .is_err()
        );

        let with_runidbg_path = EvalOptions {
            runidbg_path: Some(PathBuf::from("/usr/local/bin/runidbg-cli")),
            ..EvalOptions::default()
        };
        assert!(
            svc.eval_method_with_options(&program, &lift, None, &req, &with_runidbg_path)
                .is_err()
        );
    }
}
