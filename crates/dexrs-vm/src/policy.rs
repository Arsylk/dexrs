//! Execution policy and mode selection (`docs/VM.md` §2).
//!
//! [`EvalMode::PureFold`] is the strict mode used by automatic decompilation passes
//! (`dexrs-deobf`); [`EvalMode::Sandbox`] enables interactive reverse-engineering features
//! (mutable lazy statics, full `try-catch` unwinding, synthetic stack frames, user mocks,
//! declarative [`MethodWire`] redirects, [`SandboxHookHost`] callbacks, default silent
//! logging stubs, APK context, and Protocol v2 stateful JVM sessions).

use std::collections::BTreeMap;

use dexrs_plugin::{MemberRef, WireValue};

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
}

impl Default for SandboxPolicy {
    fn default() -> Self {
        Self::new()
    }
}

impl SandboxPolicy {
    /// Creates the default sandbox policy (`silent_logging: true`, `min_sdk: 37`, no wires).
    #[must_use]
    pub const fn new() -> Self {
        Self {
            method_wires: BTreeMap::new(),
            silent_logging: true,
            min_sdk: 37,
        }
    }

    /// Empty sandbox policy used for [`VmPolicy::pure_fold`].
    #[must_use]
    pub(crate) const fn disabled() -> Self {
        Self {
            method_wires: BTreeMap::new(),
            silent_logging: false,
            min_sdk: 37,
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
    /// Called prior to dispatching a method in [`EvalMode::Sandbox`].
    fn on_call(&mut self, call: &HookCall) -> Result<HookAction, Refusal>;
}

impl<T: SandboxHookHost + ?Sized> SandboxHookHost for &mut T {
    fn on_call(&mut self, call: &HookCall) -> Result<HookAction, Refusal> {
        (**self).on_call(call)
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
            .with_silent_logging(false);
        assert!(!sp.silent_logging);
        assert_eq!(sp.method_wires.get(&target), Some(&replacement));
    }
}
