//! The dexrs plugin API (`docs/PLUGINS.md`): what a plugin is, the hooks it offers, its
//! options, the records its results reach the output through, and the JSON encodings of the
//! values that cross a process boundary.
//!
//! A plugin is a library crate compiled into the `dexrs` binary behind a cargo feature; there
//! is no dynamic loading. The binary resolves the run's [`PluginOptions`] from `--plugins` and
//! `-P <plugin>.<option>=<value>`, collects the enabled plugins' offers in a [`HookSet`], and
//! passes the finished [`Hooks`] to the pipeline's entry points ([`Hooks::none`] is the Phase 3
//! pipeline). Every hook keeps the pipeline's rules: a pure function of its inputs,
//! deterministic whatever the thread count, bounded by `dexrs_ir::Fuel`, never failing a
//! unit, except that a JVM helper infrastructure failure ([`JdkFailure`]) stops the run.
//!
//! - **Plugins and hooks**: [`Plugin`], [`HookSet`] with its refusals ([`HookError`],
//!   [`HookKind`]), [`Hooks`], and [`PassScope`] for plugin idiom passes (`dexrs_idioms::Pass`).
//! - **Options**: [`OptionSpec`], [`OptionKind`], [`PluginValue`], [`PluginOptions`].
//! - **The IR stage** between lift and infer (`docs/DEOBF.md` §1): [`IrStage`],
//!   [`StageOutcome`], [`StageMethod`], [`MethodOutcome`], [`ClassScan`], [`StageFacts`],
//!   [`StageCx`]. The plan's data-only view of a stage's results is
//!   `dexrs_idioms::StagePlan`, which `dexrs-decompile` implements.
//! - **Records**: [`MethodDeobf`] with its [`FoldRecord`]s ([`FoldKind`], [`FoldRoot`]),
//!   [`AssumptionSite`]s and [`PipelineNote`]s, and the stage's [`StageReport`].
//! - **Naming**: [`NameProvider`], [`LocalNameProvider`], [`NameView`], [`Accessor`].
//! - **The JVM helper**: [`JdkOracle`], [`JdkIdentity`], [`JdkRequest`], [`JdkReply`],
//!   [`JdkFailure`].
//! - **Stateful JVM sessions & interactive evaluation** (`docs/VM.md` §3): [`JdkSession`],
//!   [`SessionValue`], [`SessionCall`], [`SessionReply`], [`EvalService`], [`EvalRequest`],
//!   [`EvalOptions`], [`EvalMethodOverride`], [`EvalResponse`], [`EvalReport`], [`EvalStatus`],
//!   [`EvalMock`], [`EvalWire`], [`EvalOverlay`], [`EvalMissingEnv`], [`EvalCallerOverride`],
//!   [`EvalApkContext`], [`EvalDexSource`], [`EvalTraceEntry`], [`EvalStaticChange`].
//! - **Replacement pipelines**: [`PipelineHost`], [`PipelineSpec`], [`PipelineMatcher`],
//!   [`PipelineRequest`], [`PipelineResponse`], [`hello_frame`], [`parse_hello`].
//! - **JSON**: the codec of `dexrs-json`, re-exported as [`json`], and the value form of
//!   `docs/PLUGINS.md` §4.4 ([`WireValue`], [`WireArray`], [`MemberRef`], [`BuildStep`]) that
//!   pipeline frames, helper frames and fold roots share.
//!
//! The crate depends on `dexrs-model`, `dexrs-ir`, `dexrs-ast`, `dexrs-idioms` and
//! `dexrs-json`; `dexrs-idioms` and `dexrs-decompile` never name a plugin type, and plugin
//! crates never depend on `dexrs-decompile` or on each other.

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

mod apk_cert;
mod error;
mod eval;
mod jdk;
pub mod limits;
mod naming;
mod options;
mod pipeline;
mod plugin;
mod records;
mod stage;
mod unicode;
mod value;

/// The JSON reader and writer (`dexrs-json`), strings as UTF-16 code units.
pub use dexrs_json as json;

pub use apk_cert::{extract_apk_sig_block_certs, extract_pkcs7_certs};
pub use error::{Error, Result};
pub use eval::{
    DEFAULT_EVAL_TRACE_LIMIT, EvalApkContext, EvalArtifact, EvalArtifactKind, EvalCallerOverride,
    EvalCapturedEvent, EvalDexSource, EvalEventKind, EvalHttpMock, EvalManifestComponent,
    EvalMetaValue, EvalMethodOverride, EvalMissingEnv, EvalMock, EvalOptions, EvalOverlay,
    EvalPresetBundle, EvalReport, EvalRequest, EvalResourceEntry, EvalResponse, EvalService,
    EvalSessionCallRequest, EvalSessionCloseResult, EvalSessionOpenResult, EvalSetupCall,
    EvalStaticChange, EvalStatus, EvalTraceEntry, EvalWire, JdkSession, KNOWN_EVAL_PRESETS,
    NativeCallLog, SessionCall, SessionReply, SessionValue, VfsSeedList, expand_eval_presets,
};
pub use jdk::{JdkFailure, JdkIdentity, JdkOracle, JdkReply, JdkRequest};
pub use naming::{Accessor, LocalNameProvider, NameProvider, NameView};
pub use options::{OptionKind, OptionSpec, PluginOptions, PluginValue};
pub use pipeline::{
    MAX_MATCHER_DEPTH, PipelineHost, PipelineMatcher, PipelineRequest, PipelineResponse,
    PipelineSpec, hello_frame, parse_hello,
};
pub use plugin::{HookError, HookKind, HookSet, Hooks, PassScope, Plugin};
pub use records::{
    AssumptionSite, FoldKind, FoldRecord, FoldRoot, MethodDeobf, PipelineNote, StageReport,
};
pub use stage::{
    ClassScan, IrStage, MethodOutcome, StageCx, StageFacts, StageMethod, StageOutcome,
};
pub use unicode::{confusable_skeleton, escape_non_ascii_unicode, unescape_java_unicode};
pub use value::{
    BuildStep, MAX_VALUE_DEPTH, MemberRef, WireArray, WireValue, is_method_descriptor,
    is_reference_descriptor, is_type_descriptor,
};
