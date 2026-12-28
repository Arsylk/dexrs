//! `dexrs-vm` — fuel-bounded pure-Rust SSA DEX execution kernel and JDK ports (`docs/VM.md`).
//!
//! This crate houses the SSA interpreter, value/heap model, whole-program fact queries,
//! reflection resolver, platform confirmation table, pure-Rust JDK emulations, and straight-line
//! prefix simulation extracted from `dexrs-deobf`, together with the policy, static-storage,
//! and synthetic call-stack foundations for interactive sandbox evaluation.
//!
//! Hard crate invariants (`docs/VM.md` §1, `docs/ARCHITECTURE.md` §2):
//! - `#![forbid(unsafe_code)]` and `#![deny(clippy::print_stdout)]`.
//! - Depends only on `dexrs-plugin`, `dexrs-model`, `dexrs-ir`, workspace-internal `dexrs-json`,
//!   `miniz_oxide`, and `sha2`.
//! - Never spawns processes, opens sockets, or depends on `dexrs-decompile`, `dexrs-lift`, or
//!   `dexrs-server`; `PureFold` performs zero host filesystem I/O, and `Sandbox` only accesses an
//!   explicitly attached confined `vfs_rw_root` directory.

#![forbid(unsafe_code)]
#![deny(clippy::print_stdout)]
// Tests assert on inputs they built themselves, so unwrap, indexing and panic are the intended
// failure mode there. The lints stay on for the library build, which --all-targets also runs.
#![cfg_attr(
    test,
    allow(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::indexing_slicing,
        clippy::panic
    )
)]

pub(crate) mod android_packer_sdk;
pub mod android_sandbox;
pub mod app_install;
pub mod device;
pub(crate) mod env;
pub mod eval;
pub mod facts;
pub mod jdk;
pub mod options;
pub mod platform;
pub mod policy;
pub mod prefix;
pub mod procfs;
pub mod reflect;
pub mod refusal;
pub mod registry;
pub mod sandbox;
pub(crate) mod sched;
pub mod session;
pub mod stack;
pub mod statics;
pub mod value;
pub mod vfs;

/// DEX entry label prefix marking a stage-2 payload (captured from an `InMemoryDexClassLoader`,
/// `DexClassLoader`, or `DexFile`) re-loaded into the program for a follow-up sandbox run.
/// Classes of such entries resolve only through the dynamic `ClassLoader` that loaded them.
pub const STAGE2_DEX_LABEL_PREFIX: &str = "stage2:";

pub use android_sandbox::{MAX_ANDROID_JSON_NODES, PrefValue};
pub use app_install::AppInstallPaths;
pub use device::{DeviceProfile, VmClock};
pub use dexrs_plugin::{
    EvalArtifact, EvalArtifactKind, EvalCapturedEvent, EvalEventKind, EvalHttpMock, StageFacts,
    WireArray, WireValue,
};
pub use eval::{
    CallArg, CallOutcome, Effects, EvalCx, Evaluator, Frame, MAX_DEPTH, MEMO_LIMIT,
    OutParamOutcome, Provenance, Returned, RootCall, arith,
};
pub use facts::{
    ClassFacts, ClinitOrderRefusal, DuringEnlargement, EnlargeCause, EvalFacts, StaticFact,
    StaticIntRange, StaticKind, TrustCounts, TrustRule, UnresolvedWrite, UnscannedReason,
    WriteKind,
};
pub use options::DeobfOptions;
pub use policy::{
    DEFAULT_TRACE_LIMIT, EvalMode, HookAction, HookCall, JniBridgeHost, JniVmView,
    MAX_JNI_REENTRY_DEPTH, MemberKey, MethodWire, NativeCall, NativeCallResult, NativeStepOutcome,
    SandboxHookHost, SandboxPolicy, TraceConfig, VmPolicy,
};
pub use prefix::{PrefixRun, PrefixStop, can_throw, handler_always_throws};
pub use procfs::{Errno, FileStat, ProcessIdentity, is_env_path};
pub use refusal::{EvalResult, Reason, Refusal, RefusalNote, refuse};
pub use sandbox::{
    MAX_CAPTURED_EVENT_BODY_BYTES, MAX_CAPTURED_EVENTS, MAX_EVENT_DETAIL_BYTES,
    MAX_EVENT_TARGET_BYTES, MAX_MISSING_ENV, MAX_SANDBOX_DEPTH, MAX_SANDBOX_FUEL,
    MAX_TOTAL_EVENT_BODY_BYTES, MAX_TRACE_ENTRIES, MissingEnv, MissingEnvKind, SandboxReport,
    SandboxRequest, escape_non_ascii_unicode, eval_sandbox, eval_sandbox_report,
    unescape_java_unicode,
};
pub use session::SandboxSession;
pub use stack::StackFrame;
pub use statics::{ClinitState, StaticStore};
pub use value::{
    ArrData, ArrayObj, B64Variant, BoxKind, CharsetKind, DigestAlg, EXPORT_LIMIT, EvalValue,
    Exported, HEAP_LIMIT, Heap, MemberHandle, Obj, ObjId, OpaqueId, Origin, ScratchObj, array_fits,
    box_value, is_reference, wire_units,
};
pub use vfs::{
    MAX_CAPTURED_ARTIFACTS, MAX_VFS_FILES, MAX_VFS_TOTAL_BYTES, MAX_ZIP_ENTRIES,
    MAX_ZIP_ENTRY_BYTES, SandboxVfs, ZipEntryInfo, ZipReadError, is_system_partition,
};
