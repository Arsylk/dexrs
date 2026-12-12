//! Execution policy and mode selection (`docs/VM.md` §2).
//!
//! [`EvalMode::PureFold`] is the strict mode used by automatic decompilation passes
//! (`dexrs-deobf`); [`EvalMode::Sandbox`] enables interactive reverse-engineering features
//! (mutable lazy statics, full `try-catch` unwinding, synthetic stack frames, user mocks,
//! APK context, and Protocol v2 stateful JVM sessions).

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
        }
    }

    /// Interactive [`EvalMode::Sandbox`] policy enabling full unwinding, synthetic stack
    /// traces, and lazy mutable statics.
    #[must_use]
    pub const fn sandbox() -> Self {
        Self {
            mode: EvalMode::Sandbox,
            max_depth: crate::eval::MAX_DEPTH,
            allow_catch_unwinding: true,
            allow_synthetic_stack_trace: true,
            allow_lazy_clinit: true,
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

        let s = VmPolicy::sandbox();
        assert_eq!(s.mode, EvalMode::Sandbox);
        assert!(s.is_sandbox());
        assert!(s.allow_catch_unwinding);
        assert!(s.allow_synthetic_stack_trace);
        assert!(s.allow_lazy_clinit);
    }
}
