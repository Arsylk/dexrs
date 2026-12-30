//! Execution policy and mode selection (`docs/VM.md` §2).
//!
//! [`EvalMode::PureFold`] is the strict mode used by automatic decompilation passes
//! (`dexrs-deobf`); [`EvalMode::Sandbox`] enables interactive reverse-engineering features
//! (mutable lazy statics, full `try-catch` unwinding, synthetic stack frames, user mocks,
//! declarative [`MethodWire`] redirects, [`SandboxHookHost`] callbacks, default silent
//! logging stubs, APK context, and Protocol v2 stateful JVM sessions).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use dexrs_plugin::{EvalHttpMock, MemberRef, WireValue};

use crate::device::DeviceProfile;
use crate::procfs::{Errno, FileStat};
use crate::refusal::Refusal;

/// The execution mode enforced by the VM (`docs/VM.md` §2).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum EvalMode {
    /// Strict automatic decompilation folding: every result must agree with Android
    /// `[min-sdk, max-sdk]`; mutations outside the current root call are forbidden.
    #[default]
    PureFold,
    /// Interactive sandbox evaluation (`dexrs eval`, MCP `eval_method`, LSP `dexrs/eval`).
    Sandbox,
}

/// Textual key identifying a DEX method or field `(class, name, descriptor)`.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct MemberKey {
    /// Declaring or target class descriptor (for example `"Lcom/example/Foo;"`).
    pub class: String,
    /// Member name (for example `"decrypt"`).
    pub name: String,
    /// Method proto descriptor (for example `"(Ljava/lang/String;)Ljava/lang/String;"`)
    /// or field type descriptor (for example `"I"`).
    pub descriptor: String,
}

impl MemberKey {
    /// Constructs a [`MemberKey`] from class descriptor, member name, and descriptor.
    #[must_use]
    pub fn new(
        class: impl Into<String>,
        name: impl Into<String>,
        descriptor: impl Into<String>,
    ) -> Self {
        Self {
            class: class.into(),
            name: name.into(),
            descriptor: descriptor.into(),
        }
    }
}

impl From<&MemberRef> for MemberKey {
    fn from(m: &MemberRef) -> Self {
        Self {
            class: m.class.to_string(),
            name: m.name.to_string(),
            descriptor: m.descriptor.to_string(),
        }
    }
}

impl From<MemberRef> for MemberKey {
    fn from(m: MemberRef) -> Self {
        Self {
            class: m.class.into_string(),
            name: m.name.into_string(),
            descriptor: m.descriptor.into_string(),
        }
    }
}

/// Declarative method redirection (`target -> replacement`) evaluated in
/// [`EvalMode::Sandbox`] without mutating target DEX bytecode.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MethodWire {
    /// Intercepted target method key.
    pub target: MemberKey,
    /// Replacement program method key to invoke instead.
    pub replacement: MemberKey,
}

impl MethodWire {
    /// Creates a new [`MethodWire`] redirecting `target` to `replacement`.
    #[must_use]
    pub const fn new(target: MemberKey, replacement: MemberKey) -> Self {
        Self {
            target,
            replacement,
        }
    }
}

/// Default maximum number of call-trace entries recorded per sandbox evaluation (`8_192`).
///
/// Set [`TraceConfig::limit`] to `None` for unlimited call tracing (bounded only by `max_fuel`).
pub const DEFAULT_TRACE_LIMIT: usize = 8_192;

/// Call-trace recording limit and pre-buffer filtering configuration for [`EvalMode::Sandbox`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TraceConfig {
    /// Maximum trace entries recorded (`None` = unlimited, bounded only by `max_fuel`).
    /// Defaults to `Some(DEFAULT_TRACE_LIMIT)` (8,192).
    pub limit: Option<usize>,
    /// When `true`, only record calls targeting program/overlay DEX methods (skip JDK/framework).
    pub program_only: bool,
    /// Non-empty include patterns (OR-matched substring against DEX method descriptor or dotted class name).
    pub include: Vec<String>,
    /// Exclude patterns (substring against DEX method descriptor or dotted class name; wins over `include`).
    pub exclude: Vec<String>,
}

impl Default for TraceConfig {
    fn default() -> Self {
        Self::new()
    }
}

impl TraceConfig {
    /// Creates the default trace configuration (`limit: Some(DEFAULT_TRACE_LIMIT)`, no filters).
    #[must_use]
    pub const fn new() -> Self {
        Self {
            limit: Some(DEFAULT_TRACE_LIMIT),
            program_only: false,
            include: Vec::new(),
            exclude: Vec::new(),
        }
    }

    /// Evaluates pre-buffer trace filters for a call targeting `(class_desc, method_sig)`.
    ///
    /// Called **before** checking [`Self::limit`], so filtered-out calls never consume trace
    /// buffer slots.
    #[must_use]
    pub fn matches(&self, class_desc: &str, method_sig: &str, is_program: bool) -> bool {
        if self.program_only && !is_program {
            return false;
        }
        let has_exclude = self.exclude.iter().any(|p| !p.is_empty());
        let has_include = self.include.iter().any(|p| !p.is_empty());
        if !has_exclude && !has_include {
            return true;
        }
        let dotted_class = class_desc
            .strip_prefix('L')
            .and_then(|s| s.strip_suffix(';'))
            .map(|s| s.replace('/', "."));
        let dotted_method = dotted_class.as_deref().map(|dc| {
            let member = method_sig
                .strip_prefix(class_desc)
                .and_then(|s| s.strip_prefix("->"))
                .unwrap_or(method_sig);
            format!("{dc}.{member}")
        });
        let pattern_matches = |pat: &str| -> bool {
            if pat.is_empty() {
                return false;
            }
            method_sig.contains(pat)
                || dotted_class.as_deref().is_some_and(|dc| dc.contains(pat))
                || dotted_method.as_deref().is_some_and(|dm| dm.contains(pat))
        };
        if has_exclude && self.exclude.iter().any(|p| pattern_matches(p)) {
            return false;
        }
        if has_include && !self.include.iter().any(|p| pattern_matches(p)) {
            return false;
        }
        true
    }
}

/// Sandbox-only runtime options applied when executing in [`EvalMode::Sandbox`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SandboxPolicy {
    /// Declarative method redirects (`target -> replacement`) applied in
    /// [`EvalMode::Sandbox`] with a re-entry guard so replacements may call the original.
    pub method_wires: BTreeMap<MemberKey, MemberKey>,
    /// Whether `android.util.Log`, `System.out`/`System.err` (`PrintStream`), and
    /// `Throwable.printStackTrace()` calls are silently stubbed in [`EvalMode::Sandbox`]
    /// when not overridden by an explicit user mock, wire, or hook host.
    ///
    /// Defaults to `true` in [`SandboxPolicy::default`].
    pub silent_logging: bool,
    /// Effective Android API level enforced by pure-Rust JDK models during sandbox execution.
    ///
    /// Defaults to `37` in [`SandboxPolicy::default`] when no manifest/CLI override is given.
    pub min_sdk: u32,
    /// Emulated Android device profile exposed via `android.os.Build` and `Settings.Secure`.
    ///
    /// Defaults to [`DeviceProfile::Pixel8Pro`].
    pub device: DeviceProfile,
    /// System properties that replace or extend [`DeviceProfile::system_properties`].
    pub properties: BTreeMap<String, String>,
    /// Call-trace recording limit and pre-buffer filters applied when `trace_calls` is enabled.
    pub trace: TraceConfig,
    /// Method descriptor/substring patterns whose arguments and return values are tapped into
    /// [`SandboxReport::events`](crate::SandboxReport::events) as
    /// [`EvalEventKind::CallCapture`](dexrs_plugin::EvalEventKind::CallCapture) records.
    pub capture_calls: Vec<String>,
    /// Optional canned offline HTTP responses matched by URL prefix/substring when sandboxed
    /// code reads from `HttpURLConnection` / `URLConnection` (never touches a real network).
    pub http_mocks: Vec<EvalHttpMock>,
    /// Class/package wildcard patterns whose methods short-circuit with a default zero/null/void
    /// value (for example `"io.sentry.**"`, `"com.foo.Bar.*"`, or `"Lcom/foo/Bar;"`).
    pub wildcard_mocks: Vec<String>,
    /// Initial virtual filesystem overrides applied when the sandbox starts: `Some(bytes)` seeds
    /// a file at the given VFS path, while `None` removes/hides the path.
    pub vfs_seeds: BTreeMap<String, Option<Vec<u8>>>,
    /// Optional Android package name override used instead of `apk_ctx.package_name()` when
    /// initializing the sandbox VFS and answering `Context.getPackageName()`.
    pub package_override: Option<String>,
    /// Optional shared confined host root directory (typically a `0700` `tmpfs` rootfs shared
    /// with `runidbg`) attached to `SandboxVfs` at session start.
    pub vfs_rw_root: Option<PathBuf>,
}

impl Default for SandboxPolicy {
    fn default() -> Self {
        Self::new()
    }
}

impl SandboxPolicy {
    /// Creates the default sandbox policy (`silent_logging: true`, `min_sdk: 37`,
    /// `device: DeviceProfile::Pixel8Pro`, default [`TraceConfig`], no wires).
    #[must_use]
    pub const fn new() -> Self {
        Self {
            method_wires: BTreeMap::new(),
            silent_logging: true,
            min_sdk: 37,
            device: DeviceProfile::Pixel8Pro,
            properties: BTreeMap::new(),
            trace: TraceConfig::new(),
            capture_calls: Vec::new(),
            http_mocks: Vec::new(),
            wildcard_mocks: Vec::new(),
            vfs_seeds: BTreeMap::new(),
            package_override: None,
            vfs_rw_root: None,
        }
    }

    /// Empty sandbox policy used for [`VmPolicy::pure_fold`].
    #[must_use]
    pub(crate) const fn disabled() -> Self {
        Self {
            method_wires: BTreeMap::new(),
            silent_logging: false,
            min_sdk: 37,
            device: DeviceProfile::Pixel8Pro,
            properties: BTreeMap::new(),
            trace: TraceConfig::new(),
            capture_calls: Vec::new(),
            http_mocks: Vec::new(),
            wildcard_mocks: Vec::new(),
            vfs_seeds: BTreeMap::new(),
            package_override: None,
            vfs_rw_root: None,
        }
    }

    /// Inserts a declarative [`MethodWire`] redirect (`wire.target -> wire.replacement`).
    pub fn add_wire(&mut self, wire: MethodWire) {
        self.method_wires.insert(wire.target, wire.replacement);
    }

    /// Builder helper adding one declarative [`MethodWire`] redirect.
    #[must_use]
    pub fn with_wire(mut self, wire: MethodWire) -> Self {
        self.add_wire(wire);
        self
    }

    /// Builder helper toggling default silent logging stubs.
    #[must_use]
    pub const fn with_silent_logging(mut self, enabled: bool) -> Self {
        self.silent_logging = enabled;
        self
    }

    /// Builder helper selecting the emulated [`DeviceProfile`].
    #[must_use]
    pub const fn with_device(mut self, device: DeviceProfile) -> Self {
        self.device = device;
        self
    }

    /// Builder helper setting the [`TraceConfig`] applied during call tracing.
    #[must_use]
    pub fn with_trace(mut self, trace: TraceConfig) -> Self {
        self.trace = trace;
        self
    }

    /// Builder helper configuring method patterns whose calls are tapped into `SandboxReport::events`.
    #[must_use]
    pub fn with_capture_calls(mut self, capture_calls: Vec<String>) -> Self {
        self.capture_calls = capture_calls;
        self
    }

    /// Builder helper configuring canned offline HTTP responses for `HttpURLConnection`.
    #[must_use]
    pub fn with_http_mocks(mut self, http_mocks: Vec<EvalHttpMock>) -> Self {
        self.http_mocks = http_mocks;
        self
    }

    /// Builder helper configuring wildcard class/package noop mock patterns.
    #[must_use]
    pub fn with_wildcard_mocks(mut self, wildcard_mocks: Vec<String>) -> Self {
        self.wildcard_mocks = wildcard_mocks;
        self
    }

    /// Builder helper configuring initial VFS file seeds and deletions.
    #[must_use]
    pub fn with_vfs_seeds(mut self, vfs_seeds: BTreeMap<String, Option<Vec<u8>>>) -> Self {
        self.vfs_seeds = vfs_seeds;
        self
    }

    /// Builder helper overriding the emulated Android package name.
    #[must_use]
    pub fn with_package_override(mut self, package_override: Option<String>) -> Self {
        self.package_override = package_override;
        self
    }

    /// Builder helper attaching a shared confined `tmpfs` rootfs directory to `SandboxVfs`.
    #[must_use]
    pub fn with_vfs_rw_root(mut self, root: Option<PathBuf>) -> Self {
        self.vfs_rw_root = root;
        self
    }

    /// Returns `true` if `class_desc` (DEX descriptor like `"Lio/sentry/Sentry;"` or dotted name)
    /// matches any configured [`Self::wildcard_mocks`] pattern.
    #[must_use]
    pub fn matches_wildcard_mock(&self, class_desc: &str) -> bool {
        if self.wildcard_mocks.is_empty() {
            return false;
        }
        let dotted = desc_to_dotted(class_desc);
        self.wildcard_mocks
            .iter()
            .any(|pat| wildcard_pattern_matches(pat, &dotted))
    }
}

fn desc_to_dotted(desc: &str) -> String {
    let trimmed = desc.strip_prefix('L').unwrap_or(desc);
    let trimmed = trimmed.strip_suffix(';').unwrap_or(trimmed);
    trimmed.replace('/', ".")
}

fn wildcard_pattern_matches(raw_pat: &str, dotted_class: &str) -> bool {
    let pat = desc_to_dotted(raw_pat.trim());
    if pat.is_empty() {
        return false;
    }
    if let Some(prefix) = pat.strip_suffix(".**") {
        dotted_class == prefix
            || dotted_class
                .strip_prefix(prefix)
                .is_some_and(|rest| rest.starts_with('.') || rest.starts_with('$'))
    } else if let Some(prefix) = pat.strip_suffix(".*") {
        dotted_class == prefix
            || dotted_class.strip_prefix(prefix).is_some_and(|rest| {
                rest.starts_with('$')
                    || rest
                        .strip_prefix('.')
                        .is_some_and(|tail| !tail.contains('.'))
            })
    } else if let Some(prefix) = pat.strip_suffix('*') {
        dotted_class.starts_with(prefix)
    } else {
        dotted_class == pat
    }
}

/// Details of a method invocation intercepted in [`EvalMode::Sandbox`].
#[derive(Clone, Debug)]
pub struct HookCall {
    /// Target class descriptor (for example `"Lcom/example/Decryptor;"`).
    pub class: String,
    /// Target method name.
    pub name: String,
    /// Target method proto descriptor.
    pub descriptor: String,
    /// Whether the invocation is `invoke-static`.
    pub is_static: bool,
    /// Best-effort exported arguments (receiver first for instance calls); unexportable
    /// objects fall back to [`WireValue::Unknown`].
    pub args: Vec<WireValue>,
}

/// Decision returned by a [`SandboxHookHost`] before a method runs.
#[derive(Clone, Debug)]
pub enum HookAction {
    /// Proceed with normal dispatch (built-in / program / jdkhelper).
    Proceed,
    /// Short-circuit the call and return this value (`None` for `void`).
    Return(Option<WireValue>),
    /// Throw an exception of class `class` (DEX descriptor, e.g. `"Ljava/lang/RuntimeException;"`)
    /// with optional `message`.
    Throw {
        /// Exception class descriptor.
        class: String,
        /// Optional exception detail message.
        message: Option<String>,
    },
}

/// Callback interface for external script/host method hooks in [`EvalMode::Sandbox`].
pub trait SandboxHookHost {
    /// Fast O(1) pre-filter consulted before exporting arguments into a [`HookCall`].
    /// Returning `false` skips `on_call` with zero allocation overhead.
    fn wants_call(&self, _class: &str, _name: &str, _descriptor: &str) -> bool {
        true
    }

    /// Fast O(1) pre-filter deciding whether [`Self::after_call`] should run after normal dispatch.
    fn wants_after_call(&self, _class: &str, _name: &str, _descriptor: &str) -> bool {
        false
    }

    /// Called prior to dispatching a method in [`EvalMode::Sandbox`].
    fn on_call(&mut self, call: &HookCall) -> Result<HookAction, Refusal>;

    /// Called after normal method dispatch completes when [`Self::wants_after_call`] is `true`.
    /// Returning `Ok(val)` passes through or replaces the method's return value.
    fn after_call(
        &mut self,
        _call: &HookCall,
        result: Option<WireValue>,
    ) -> Result<Option<WireValue>, Refusal> {
        Ok(result)
    }
}

impl<T: SandboxHookHost + ?Sized> SandboxHookHost for &mut T {
    fn wants_call(&self, class: &str, name: &str, descriptor: &str) -> bool {
        (**self).wants_call(class, name, descriptor)
    }

    fn wants_after_call(&self, class: &str, name: &str, descriptor: &str) -> bool {
        (**self).wants_after_call(class, name, descriptor)
    }

    fn on_call(&mut self, call: &HookCall) -> Result<HookAction, Refusal> {
        (**self).on_call(call)
    }

    fn after_call(
        &mut self,
        call: &HookCall,
        result: Option<WireValue>,
    ) -> Result<Option<WireValue>, Refusal> {
        (**self).after_call(call, result)
    }
}

/// Arguments and metadata of an `ACC_NATIVE` method call routed to a [`JniBridgeHost`].
#[derive(Clone, Debug)]
pub struct NativeCall {
    /// Declaring class descriptor (for example `"Lcom/example/NativeLib;"`).
    pub class: String,
    /// Native method name.
    pub name: String,
    /// Native method prototype descriptor.
    pub descriptor: String,
    /// Whether the native method is `static`.
    pub is_static: bool,
    /// Best-effort exported arguments (receiver first for instance calls).
    pub args: Vec<WireValue>,
}

/// Live callback view of the running `dexrs-vm` sandbox passed into [`JniBridgeHost`]
/// so an ARM64 emulator (e.g. `runidbg`) can invoke Java methods and read/write fields
/// directly on the live DEX heap and statics during native execution.
pub trait JniVmView {
    /// Preserve a native scheduler deadlock together with the calling Java stacks.
    fn report_native_deadlock(&mut self, _dump: &str) {}

    /// Synchronously invokes a Java method on the live VM heap and statics.
    fn call_method(
        &mut self,
        class: &str,
        name: &str,
        descriptor: &str,
        is_static: bool,
        args: &[WireValue],
    ) -> Result<Option<WireValue>, Refusal>;

    /// Reads a static or instance field from the live VM heap/statics.
    fn get_field(
        &mut self,
        class: &str,
        name: &str,
        descriptor: &str,
        is_static: bool,
        receiver: Option<&WireValue>,
    ) -> Result<WireValue, Refusal>;

    /// Writes a static or instance field on the live VM heap/statics.
    fn set_field(
        &mut self,
        class: &str,
        name: &str,
        descriptor: &str,
        is_static: bool,
        receiver: Option<&WireValue>,
        value: &WireValue,
    ) -> Result<(), Refusal>;

    /// Allocates and initializes a new Java object on the live VM heap.
    fn new_object(
        &mut self,
        class: &str,
        ctor_descriptor: &str,
        args: &[WireValue],
    ) -> Result<WireValue, Refusal>;

    /// Returns whether `class` exists in the loaded program or sandbox environment.
    fn has_class(&self, class: &str) -> bool;

    /// Returns a snapshot of files currently written to the sandbox's in-memory VFS
    /// (`(normalized_path, bytes)`), allowing a native bridge such as `runidbg` to mirror
    /// Java-dropped files into its own virtual filesystem before native calls.
    fn vfs_files(&self) -> Vec<(String, Vec<u8>)> {
        Vec::new()
    }

    /// Reads one file of the sandbox VFS.
    fn vfs_read(&self, _path: &str) -> Option<Vec<u8>> {
        None
    }

    /// Monotonic counter incremented whenever the sandbox VFS changes (writes or deletes),
    /// allowing native bridges to skip `vfs_files()` cloning in O(1) when clean.
    fn vfs_generation(&self) -> u64 {
        0
    }

    /// Imports a file written by native code inside the bridge's own VFS (for example a
    /// decrypted DEX/JAR dropped via libc `open`/`write`) into the sandbox VFS, so later Java
    /// code such as `new DexClassLoader(path, ...)` can see it. Returns `true` on success.
    fn vfs_import(&mut self, _path: &str, _bytes: &[u8]) -> bool {
        false
    }

    /// Returns the shared confined `tmpfs` rootfs directory attached to `SandboxVfs`, if any.
    fn vfs_rw_root(&self) -> Option<&Path> {
        None
    }

    /// Returns all active whiteout (hidden) guest paths in `SandboxVfs`.
    fn vfs_whiteouts(&self) -> Vec<String> {
        Vec::new()
    }

    /// Returns snapshots of open/unlinked FDs `(fd, orig_path, bytes)` for `/proc/self/fd/<N>` parity.
    fn vfs_open_fds(&self) -> Vec<(i32, String, Vec<u8>)> {
        Vec::new()
    }

    /// Where the APK's library `file_name` lies on the device: extracted in the app's
    /// `nativeLibraryDir`, or inside `base.apk`. `None` when the APK has no such library.
    fn native_library_path(&self, _file_name: &str) -> Option<String> {
        None
    }

    /// Takes the `(class_descriptor, message)` of the Java exception thrown by the most recent
    /// failing `call_method` / `new_object` / `get_field` / `set_field` JNI callback, if any.
    fn take_last_exception(&mut self) -> Option<(String, String)> {
        None
    }

    /// Takes the arrays Java changed during the most recent `call_method` / `new_object`, as
    /// `(index in its args, new contents)`. An array crosses the bridge by value, so the native
    /// side must copy these back into its own array object.
    fn take_mutated_args(&mut self) -> Vec<(usize, WireValue)> {
        Vec::new()
    }

    /// Temporarily binds the current `Thread.currentThread()` identity to the emulated native
    /// worker `tid` while servicing a `jni_callback` (or `None` to restore the active Java
    /// thread).
    fn set_native_caller_tid(&mut self, _tid: Option<u32>) {}

    /// Answers `JNIEnv->GetSuperclass` from the VM's class hierarchy.
    /// `None` = unknown (caller falls back); `Some(None)` = no superclass; `Some(Some(desc))`.
    fn superclass_of(&self, _class: &str) -> Option<Option<String>> {
        None
    }

    /// Answers `JNIEnv->IsAssignableFrom(sub, sup)` from the VM's class hierarchy.
    fn is_assignable_from(&self, _sub: &str, _sup: &str) -> Option<bool> {
        None
    }

    /// Answers `JNIEnv->IsInstanceOf(obj, target_class)` from the VM's class hierarchy.
    fn is_instance_of(&self, _obj: &WireValue, _target_class: &str) -> Option<bool> {
        None
    }

    /// Drains watched primitive arrays mutated by Java since the last native crossing.
    fn take_dirty_bridged_arrays(&mut self) -> Vec<(u32, WireValue)> {
        Vec::new()
    }

    /// Applies an updated primitive array payload sent from native code to VM `ObjId`.
    fn apply_bridged_array_update(&mut self, _obj_id: u32, _updated: &WireValue) {}

    /// Drains dirty or newly bound shared direct-buffer regions in deterministic `id` order.
    fn take_dirty_regions(&mut self) -> Vec<crate::region::DirtyRegionSpan> {
        Vec::new()
    }

    /// Applies native direct-buffer page deltas (or detach flags) directly into VM backing arrays.
    fn apply_region_deltas(&mut self, _deltas: &[crate::region::NativeRegionDelta]) {}

    /// Registers a newly discovered native `NewDirectByteBuffer` region with its initial snapshot.
    fn register_native_region(&mut self, _region_id: u32, _bytes: &[u8]) -> Result<(), Refusal> {
        Ok(())
    }

    /// Clears all bridged direct-buffer regions and bumps `session_epoch`.
    fn reset_regions(&mut self) {}

    /// Flushes dirty `FileChannel.map(READ_WRITE)` regions back into `SandboxVfs`.
    fn flush_mapped_files(&mut self) {}

    /// Reloads live `FileChannel.map(READ_WRITE)` regions from `SandboxVfs` after native execution.
    fn reload_mapped_files(&mut self) {}
}

/// Outcome of stepping background native worker threads across [`JniBridgeHost::step_native_quantum`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum NativeStepOutcome {
    /// Bridge has no cooperative native worker scheduler (or no live native workers).
    #[default]
    None,
    /// Native workers executed a bounded quantum and more native work remains runnable.
    Yielded {
        /// Number of native threads still runnable.
        runnable_count: usize,
        /// Number of non-exited native worker threads.
        live_workers: usize,
        /// Earliest native timer/timeout wakeup (monotonic/wall ms), if any.
        earliest_deadline_ms: Option<i64>,
    },
    /// Zero native threads are currently runnable (sleeping, blocked, or finished).
    Idle {
        /// Number of non-exited native worker threads.
        live_workers: usize,
        /// Number of native threads currently parked on sync primitives or timers.
        blocked_count: usize,
        /// Earliest native timer/timeout wakeup (ms), if any.
        earliest_deadline_ms: Option<i64>,
        /// Optional diagnostic dump of blocked native threads when deadlocked.
        deadlock_report: Option<String>,
    },
}

/// Maximum nested Java ↔ Native re-entry depth permitted across [`JniBridgeHost`].
pub const MAX_JNI_REENTRY_DEPTH: usize = 16;

/// Rich return payload from [`JniBridgeHost::call_native_ex`], supporting return values,
/// in-place primitive-array out-parameter writeback, and native `JNIEnv->ThrowNew` propagation.
#[derive(Clone, Debug, Default)]
pub struct NativeCallResult {
    /// Return value of the native method (`None` for `void`).
    pub value: Option<WireValue>,
    /// Mutated array arguments to write back into the caller's live heap arrays:
    /// `(arg_index_in_native_call_args, updated_array_wire_value)`.
    pub mutated_args: Vec<(usize, WireValue)>,
    /// Pending Java exception thrown by native code (`(class_descriptor, message)`).
    pub thrown_exception: Option<(String, String)>,
}

/// External native-code bridge (e.g. `runidbg` ARM64 emulator) attached to `EvalMode::Sandbox`.
///
/// Methods take `&self` (using interior mutability where needed) so nested
/// `Java → Native A → JNI → Java → Native B` and nested `System.loadLibrary` re-entry work
/// cleanly up to [`MAX_JNI_REENTRY_DEPTH`].
pub trait JniBridgeHost {
    /// Handles `System.loadLibrary(name)` (`is_path = false`) or `System.load(path)`
    /// (`is_path = true`), allowing `JNI_OnLoad` to call back into `vm`.
    fn load_library(
        &self,
        name_or_path: &str,
        is_path: bool,
        vm: &mut dyn JniVmView,
    ) -> Result<(), Refusal>;

    /// Dispatches an `ACC_NATIVE` method call with bidirectional callbacks into `vm`.
    fn call_native(
        &self,
        call: &NativeCall,
        vm: &mut dyn JniVmView,
    ) -> Result<Option<WireValue>, Refusal>;

    /// Whether this bridge understands identity-tagged primitive arrays (`JniRef.array`) and
    /// shared direct-buffer regions (`JniRef.regionRef`) in exported `WireValue`s.
    fn supports_bridged_memory(&self) -> bool {
        false
    }

    /// Extended native call returning out-parameter array mutations and pending JNI exceptions.
    fn call_native_ex(
        &self,
        call: &NativeCall,
        vm: &mut dyn JniVmView,
    ) -> Result<NativeCallResult, Refusal> {
        Ok(NativeCallResult {
            value: self.call_native(call, vm)?,
            mutated_args: Vec::new(),
            thrown_exception: None,
        })
    }

    /// Optional diagnostics (missing `.so`, syscalls, files, properties) collected by the bridge.
    fn take_diagnostics(&self) -> Vec<crate::MissingEnv> {
        Vec::new()
    }

    /// Optional binary artifacts (for example valid `dex\n035`–`041` payloads recovered by
    /// scanning guest memory after native execution) collected by the bridge.
    fn take_artifacts(&self) -> Vec<dexrs_plugin::EvalArtifact> {
        Vec::new()
    }

    /// Optional runtime events (for example `JNIEnv->RegisterNatives` registrations) collected
    /// by the bridge.
    fn take_events(&self) -> Vec<dexrs_plugin::EvalCapturedEvent> {
        Vec::new()
    }

    /// The content of `path` as the emulated process reads it, for the paths of
    /// [`is_env_path`](crate::is_env_path). `None` when this bridge does not answer for the file
    /// system; the sandbox then makes the common files itself.
    fn env_read(&self, _path: &str) -> Option<Result<Vec<u8>, Errno>> {
        None
    }

    /// The entries of directory `path`, like [`env_read`](Self::env_read).
    fn env_list(&self, _path: &str) -> Option<Result<Vec<String>, Errno>> {
        None
    }

    /// `stat(2)` of `path`, or `lstat(2)` without `follow`, like [`env_read`](Self::env_read).
    fn env_stat(&self, _path: &str, _follow: bool) -> Option<Result<FileStat, Errno>> {
        None
    }

    /// Opens the existing file `path` in the emulated process, for a descriptor number native
    /// code can use as well. `None` when this bridge has no such process.
    fn native_open(&self, _path: &str, _flags: i32) -> Option<Result<i32, Errno>> {
        None
    }

    /// Closes a descriptor [`native_open`](Self::native_open) returned.
    fn native_close(&self, _fd: i32) {}

    /// Snapshot native threads without advancing a worker or dispatching a callback.
    /// Used when a Java callback is blocked and the bridge is waiting for its reply.
    fn native_thread_dump(&self) -> Option<String> {
        None
    }

    /// Steps runnable background native worker threads for up to `quantum_insns` instructions,
    /// servicing any `jni_callback`s raised against `vm`.
    fn step_native_quantum(
        &self,
        _quantum_insns: usize,
        _vm: &mut dyn JniVmView,
    ) -> Result<NativeStepOutcome, Refusal> {
        Ok(NativeStepOutcome::None)
    }
}

impl<T: JniBridgeHost + ?Sized> JniBridgeHost for &T {
    fn load_library(
        &self,
        name_or_path: &str,
        is_path: bool,
        vm: &mut dyn JniVmView,
    ) -> Result<(), Refusal> {
        (**self).load_library(name_or_path, is_path, vm)
    }

    fn call_native(
        &self,
        call: &NativeCall,
        vm: &mut dyn JniVmView,
    ) -> Result<Option<WireValue>, Refusal> {
        (**self).call_native(call, vm)
    }

    fn call_native_ex(
        &self,
        call: &NativeCall,
        vm: &mut dyn JniVmView,
    ) -> Result<NativeCallResult, Refusal> {
        (**self).call_native_ex(call, vm)
    }

    fn take_diagnostics(&self) -> Vec<crate::MissingEnv> {
        (**self).take_diagnostics()
    }

    fn take_artifacts(&self) -> Vec<dexrs_plugin::EvalArtifact> {
        (**self).take_artifacts()
    }

    fn take_events(&self) -> Vec<dexrs_plugin::EvalCapturedEvent> {
        (**self).take_events()
    }

    fn env_read(&self, path: &str) -> Option<Result<Vec<u8>, Errno>> {
        (**self).env_read(path)
    }

    fn env_list(&self, path: &str) -> Option<Result<Vec<String>, Errno>> {
        (**self).env_list(path)
    }

    fn env_stat(&self, path: &str, follow: bool) -> Option<Result<FileStat, Errno>> {
        (**self).env_stat(path, follow)
    }

    fn native_open(&self, path: &str, flags: i32) -> Option<Result<i32, Errno>> {
        (**self).native_open(path, flags)
    }

    fn native_close(&self, fd: i32) {
        (**self).native_close(fd);
    }

    fn native_thread_dump(&self) -> Option<String> {
        (**self).native_thread_dump()
    }

    fn step_native_quantum(
        &self,
        quantum_insns: usize,
        vm: &mut dyn JniVmView,
    ) -> Result<NativeStepOutcome, Refusal> {
        (**self).step_native_quantum(quantum_insns, vm)
    }
}

impl<T: JniBridgeHost + ?Sized> JniBridgeHost for &mut T {
    fn load_library(
        &self,
        name_or_path: &str,
        is_path: bool,
        vm: &mut dyn JniVmView,
    ) -> Result<(), Refusal> {
        (**self).load_library(name_or_path, is_path, vm)
    }

    fn call_native(
        &self,
        call: &NativeCall,
        vm: &mut dyn JniVmView,
    ) -> Result<Option<WireValue>, Refusal> {
        (**self).call_native(call, vm)
    }

    fn call_native_ex(
        &self,
        call: &NativeCall,
        vm: &mut dyn JniVmView,
    ) -> Result<NativeCallResult, Refusal> {
        (**self).call_native_ex(call, vm)
    }

    fn take_diagnostics(&self) -> Vec<crate::MissingEnv> {
        (**self).take_diagnostics()
    }

    fn take_artifacts(&self) -> Vec<dexrs_plugin::EvalArtifact> {
        (**self).take_artifacts()
    }

    fn take_events(&self) -> Vec<dexrs_plugin::EvalCapturedEvent> {
        (**self).take_events()
    }

    fn env_read(&self, path: &str) -> Option<Result<Vec<u8>, Errno>> {
        (**self).env_read(path)
    }

    fn env_list(&self, path: &str) -> Option<Result<Vec<String>, Errno>> {
        (**self).env_list(path)
    }

    fn env_stat(&self, path: &str, follow: bool) -> Option<Result<FileStat, Errno>> {
        (**self).env_stat(path, follow)
    }

    fn native_open(&self, path: &str, flags: i32) -> Option<Result<i32, Errno>> {
        (**self).native_open(path, flags)
    }

    fn native_close(&self, fd: i32) {
        (**self).native_close(fd);
    }

    fn native_thread_dump(&self) -> Option<String> {
        (**self).native_thread_dump()
    }

    fn step_native_quantum(
        &self,
        quantum_insns: usize,
        vm: &mut dyn JniVmView,
    ) -> Result<NativeStepOutcome, Refusal> {
        (**self).step_native_quantum(quantum_insns, vm)
    }
}

/// Policy knobs governing one VM execution session (`docs/VM.md` §2).
///
/// [`Default`] selects [`EvalMode::PureFold`] with strict soundness defaults matching the
/// existing `dexrs-deobf` evaluator.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VmPolicy {
    /// Whether the VM runs in strict pure-fold mode or interactive sandbox mode.
    pub mode: EvalMode,
    /// Maximum call-stack depth allowed during execution.
    pub max_depth: usize,
    /// Whether `try-catch` unwinding into DEX handlers is enabled.
    pub allow_catch_unwinding: bool,
    /// Whether synthetic `getStackTrace()` frames are synthesized from the active call stack.
    pub allow_synthetic_stack_trace: bool,
    /// Whether lazy mutable static field storage ([`StaticStore::LazyMutable`](crate::StaticStore::LazyMutable)) is permitted.
    pub allow_lazy_clinit: bool,
    /// Sandbox-only runtime options (ignored in [`EvalMode::PureFold`]).
    pub sandbox: SandboxPolicy,
}

impl Default for VmPolicy {
    fn default() -> Self {
        Self::pure_fold()
    }
}

impl VmPolicy {
    /// Strict [`EvalMode::PureFold`] policy matching `dexrs-deobf`'s soundness contract.
    ///
    /// Deterministic caught exceptions unwind within `PureFold`; uncaught exceptions still
    /// refuse at the root call, VM/JDK-synthesized exception messages refuse if observed via
    /// `getMessage()`/`toString()`, and synthetic `Throwable.getStackTrace()` frames are only
    /// served when both `allow_synthetic_stack_trace` and a caller frame are provided.
    #[must_use]
    pub const fn pure_fold() -> Self {
        Self {
            mode: EvalMode::PureFold,
            max_depth: crate::eval::MAX_DEPTH,
            allow_catch_unwinding: true,
            allow_synthetic_stack_trace: false,
            allow_lazy_clinit: false,
            sandbox: SandboxPolicy::disabled(),
        }
    }

    /// Interactive [`EvalMode::Sandbox`] policy enabling full unwinding, synthetic stack
    /// traces, lazy mutable statics, and default silent logging stubs.
    #[must_use]
    pub const fn sandbox() -> Self {
        Self {
            mode: EvalMode::Sandbox,
            max_depth: crate::eval::MAX_DEPTH,
            allow_catch_unwinding: true,
            allow_synthetic_stack_trace: true,
            allow_lazy_clinit: true,
            sandbox: SandboxPolicy::new(),
        }
    }

    /// Whether the policy is running in [`EvalMode::Sandbox`].
    #[must_use]
    pub const fn is_sandbox(&self) -> bool {
        matches!(self.mode, EvalMode::Sandbox)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_policy_is_pure_fold() {
        let p = VmPolicy::default();
        assert_eq!(p.mode, EvalMode::PureFold);
        assert!(!p.is_sandbox());
        assert!(p.allow_catch_unwinding);
        assert!(!p.allow_synthetic_stack_trace);
        assert!(!p.allow_lazy_clinit);
        assert!(!p.sandbox.silent_logging);
        assert!(p.sandbox.method_wires.is_empty());

        let s = VmPolicy::sandbox();
        assert_eq!(s.mode, EvalMode::Sandbox);
        assert!(s.is_sandbox());
        assert!(s.allow_catch_unwinding);
        assert!(s.allow_synthetic_stack_trace);
        assert!(s.allow_lazy_clinit);
        assert!(s.sandbox.silent_logging);
        assert!(s.sandbox.method_wires.is_empty());

        let sp = SandboxPolicy::default();
        assert!(sp.silent_logging);
        assert!(sp.method_wires.is_empty());
    }

    #[test]
    fn sandbox_policy_wire_builder() {
        let target = MemberKey::new("La/Target;", "foo", "(I)I");
        let replacement = MemberKey::new("La/Hook;", "fooHook", "(I)I");
        let sp = SandboxPolicy::default()
            .with_wire(MethodWire::new(target.clone(), replacement.clone()))
            .with_silent_logging(false)
            .with_device(DeviceProfile::S24Ultra)
            .with_capture_calls(vec!["Base64.decode".to_owned()])
            .with_http_mocks(vec![EvalHttpMock {
                url_prefix: "https://c2.test".into(),
                status: 200,
                body: b"ok".to_vec(),
            }]);
        assert!(!sp.silent_logging);
        assert_eq!(sp.device, DeviceProfile::S24Ultra);
        assert_eq!(sp.method_wires.get(&target), Some(&replacement));
        assert_eq!(sp.capture_calls, vec!["Base64.decode".to_owned()]);
        assert_eq!(sp.http_mocks.len(), 1);
    }

    #[test]
    fn trace_config_matches_program_only_include_and_exclude() {
        let default_cfg = TraceConfig::default();
        assert_eq!(default_cfg.limit, Some(DEFAULT_TRACE_LIMIT));
        assert_eq!(DEFAULT_TRACE_LIMIT, 8_192);
        assert!(default_cfg.matches(
            "Ljava/lang/StringBuilder;",
            "Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;",
            false
        ));

        let prog_only = TraceConfig {
            program_only: true,
            ..TraceConfig::default()
        };
        assert!(!prog_only.matches(
            "Ljava/lang/StringBuilder;",
            "Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;",
            false
        ));
        assert!(prog_only.matches(
            "Lcom/example/Crypto;",
            "Lcom/example/Crypto;->decrypt([B)Ljava/lang/String;",
            true
        ));

        // Include matches DEX descriptor or dotted class / dotted class+method; exclude wins.
        let filtered = TraceConfig {
            limit: None,
            program_only: false,
            include: vec!["com.example.Crypto".to_owned(), "Lother/Pkg;".to_owned()],
            exclude: vec!["com.example.Crypto.noise".to_owned()],
        };
        assert!(filtered.matches(
            "Lcom/example/Crypto;",
            "Lcom/example/Crypto;->decrypt([B)Ljava/lang/String;",
            true
        ));
        assert!(!filtered.matches(
            "Lcom/example/Crypto;",
            "Lcom/example/Crypto;->noise()V",
            true
        ));
        assert!(filtered.matches("Lother/Pkg;", "Lother/Pkg;->go()V", true));
        assert!(!filtered.matches("Ljava/lang/Math;", "Ljava/lang/Math;->abs(I)I", false));
    }
}
