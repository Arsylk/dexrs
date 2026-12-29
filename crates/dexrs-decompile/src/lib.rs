//! Program plan, per-unit decompilation driver, class assembly, fallback tiers and export.
//!
//! The contract is `docs/DECOMPILE.md`: this crate implements §1 (the pipeline), §2 (the
//! plan), §9 (class assembly), §10 (finish), §11 (fallback) and §12 (the driver and
//! export). The idiom passes live in `dexrs-idioms`; the driver runs whatever its
//! registries list, so a new pass plugs in without a change here.
//!
//! ```text
//! plan(program, opts, hooks)     once per program: the IR stage (when a plugin offers one),
//!                                units, aliases, name environment, throws
//! decompile_unit(.., unit, ..)   per unit: lift (or the stage's cleaned IR), signatures,
//!                                infer, structure, skeleton, idioms, legalise, finish, print
//! export(program, plan, dir, ..) every unit in parallel: .java, .java.map, report.json
//! ```
//!
//! Plugins attach only through the hooks of `docs/PLUGINS.md` ([`Hooks`]; [`Hooks::none`]
//! is the Phase 3 pipeline): an IR stage between lift and infer whose results the plan
//! holds ([`StageRun`], [`ir_of`], [`stage_records`]), idiom passes, and the numbering of
//! local names. This crate never names a plugin crate.
//!
//! Whoever builds the [`Program`](dexrs_model::Program) owns the framework class set
//! ([`embedded_framework`] inflates the one this crate carries), calls
//! `program.set_framework(&set)` before `finish()` and `build_xrefs()` after it.
//!
//! # Determinism and bounds
//!
//! Every step is a pure function of the finished program, the plan and the options. Work
//! runs in parallel only over units and over the methods of a unit, and results are
//! collected in id order, so the output does not depend on the thread count. Every stage of
//! a method runs under a deterministic fuel budget ([`Budgets`]); a stage that runs out
//! drops the method to a fallback tier with the reason `budget`.

#![forbid(unsafe_code)]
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

mod annotations;
mod classlevel;
mod definite;
mod driver;
mod enum_order;
mod error;
mod export;
mod finish;
mod init_helper;
mod java_forms;
mod json;
mod kotlin_passes;
mod kotlin_plan;
mod kotlin_report;
mod names;
mod nav;
mod options;
mod plan;
mod record_order;
mod renames;
mod report;
mod skeleton;
mod stage;
mod stubs;
mod supertypes;
mod values;
mod verifier;

pub use driver::{KotlinUnitOutput, UnitOutput, decompile_unit};
pub use error::{DecompileError, Error, Result};
pub use export::{
    AssembledKotlinGroup, ExportProgress, ExportReport, ExportTimings, FileKey, KotlinGroupMember,
    PlannedFile, REPORT_FILE, UnitSummary, assemble_kotlin_group, can_merge_kotlin_group,
    decompile_units, export, export_with_progress, kotlin_facade_simple, kotlin_file_stem,
    plan_file_paths, with_threads,
};
pub use finish::FinishRounds;
pub use kotlin_report::{CensusRowReport, KotlinReport, KotlinUnitSummary, PassLogSummary};
pub use nav::NAV_FILE;
pub use options::{Budgets, DecompileOptions};
pub use plan::{plan, plan_cancellable, plan_units, replan_aliases};
pub use renames::{UserRenames, is_valid_user_identifier};
pub use report::{ClassReport, MethodReport, TierCounts};
pub use stage::{HooksRecord, LiftFailure, StageRun, ir_of, stage_records};
pub use stubs::count_hollowed_dex_methods;

/// The hooks of a run's enabled plugins (`dexrs_plugin::Hooks`), which [`plan()`],
/// [`decompile_unit`], [`decompile_units`] and [`export()`] take; [`Hooks::none`] gives the
/// Phase 3 pipeline. Re-exported so that a caller without plugins needs no dependency on
/// `dexrs-plugin`.
pub use dexrs_plugin::Hooks;

/// The output target of [`DecompileOptions::target`] (`docs/KOTLIN.md` §1.1), re-exported so
/// that a caller needs no dependency on `dexrs-structure`.
pub use dexrs_structure::OutputTarget;

/// How `--target kotlin` handles classes with stripped `@kotlin.Metadata`
/// ([`DecompileOptions::kotlin_stripped`]), re-exported so that a caller needs no dependency on
/// `dexrs-kotlin`.
pub use dexrs_kotlin::StrippedKotlinMode;

/// The verifier's mode of [`DecompileOptions::verify`] (`docs/VERIFY.md` §7), re-exported so
/// that a caller needs no dependency on `dexrs-verify`.
pub use dexrs_verify::VerifyMode;

use dexrs_model::classset::ClassSet;

/// The compressed framework class set this crate carries: the declarations of the local
/// SDK's `android-37.0/android.jar` as one zlib stream (`docs/DECOMPILE.md` §3).
const EMBEDDED_FRAMEWORK: &[u8] = include_bytes!("../../../assets/framework/android-37.dxcs");

/// The most bytes the embedded set may inflate to.
const EMBEDDED_LIMIT: usize = 256 << 20;

/// The framework class set embedded in the crate (`assets/framework/android-37.dxcs`),
/// inflated and parsed. The caller joins it to a program with `Program::set_framework`
/// before `finish()`.
///
/// # Errors
///
/// [`Error::Framework`] when the asset does not inflate or is not a class set; both are
/// build defects, never input-dependent.
pub fn embedded_framework() -> Result<ClassSet> {
    let raw =
        miniz_oxide::inflate::decompress_to_vec_zlib_with_limit(EMBEDDED_FRAMEWORK, EMBEDDED_LIMIT)
            .map_err(|e| {
                Error::Framework(format!("the embedded class set does not inflate: {e:?}"))
            })?;
    ClassSet::from_bytes(raw)
        .map_err(|e| Error::Framework(format!("the embedded class set is not a class set: {e}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_embedded_framework_loads() {
        let set = embedded_framework().unwrap();
        assert!(set.len() > 1000, "{} classes", set.len());
        assert!(
            set.find("Ljava/lang/UnsupportedOperationException;")
                .is_some()
        );
        assert!(set.find("Landroid/app/Activity;").is_some());
    }
}
