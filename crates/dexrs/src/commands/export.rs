//! `dexrs export`: every unit of an artifact as Java source under a directory.
//!
//! One `.java` file per unit under its package path, its source map beside it as
//! `.java.map`, and `report.json` at the root with the tier distribution, the fallback
//! reasons, the budgets hit, the framework set and the timings (`docs/DECOMPILE.md` §12).
//! Everything runs on `--threads` threads (the program's reference index, the plan and the
//! units); the files do not depend on the number.
//!
//! The oracle options take list files: one entry per line, blank lines and lines
//! starting with `#` ignored. `--force-fallback` lists methods by descriptor
//! (`Lcom/foo/Bar;->name(I)V`), printed at the bytecode tier with the reason `forced`;
//! `--erase-class` lists classes (descriptor or dotted binary name) printed without
//! generic signatures and annotations; `--qualify-all` lists units by their top-level
//! class, whose types print fully qualified.
//!
//! The command prints one summary line, the report's path and the files that could not be
//! written; the first of those is the error it fails with.

use std::io::Write;
use std::path::PathBuf;

use dexrs_decompile::{DecompileOptions, ExportReport, OutputTarget, REPORT_FILE, VerifyMode};
use dexrs_plugin::PluginOptions;

use crate::commands::decompile::{
    FrameworkChoice, read_class_list, read_method_list, start_helper, with_helper, with_program,
};
use crate::jdkhelper::JdkChoice;
use crate::{Error, Result};

/// Options of `dexrs export`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExportArgs {
    /// The artifact: a DEX file, a DEX container or a ZIP archive.
    pub path: PathBuf,
    /// The directory to write to (created when missing).
    pub out_dir: PathBuf,
    /// The framework class set.
    pub framework: FrameworkChoice,
    /// Threads; 0 for one per core.
    pub threads: usize,
    /// Methods forced to the bytecode tier.
    pub force_fallback: Option<PathBuf>,
    /// Classes printed without generic signatures and annotations.
    pub erase_class: Option<PathBuf>,
    /// Units whose types print fully qualified.
    pub qualify_all: Option<PathBuf>,
    /// The enabled plugins and their options (`--plugins`, `-P`), resolved against the
    /// plugins of this build ([`crate::plugins::resolve`]).
    pub plugins: PluginOptions,
    /// `--rename-short`: also rename short and long names (`docs/PLUGINS.md` §6.2).
    pub rename_short: bool,
    /// `--keep-stage-irs`: how many cleaned IRs the plan keeps, 0 for all
    /// (`docs/DEOBF.md` §1.3).
    pub keep_stage_irs: usize,
    /// `--jdk` and `--no-jdk-helper`: the JDK of the JVM helper a run with `string-decrypt`
    /// starts (`docs/DEOBF.md` §3.4).
    pub jdk: JdkChoice,
    /// The readability (tidy) passes of `docs/DECOMPILE.md` §8.1: on by default, off with
    /// `--no-tidy` ([`DecompileOptions::tidy`]).
    pub tidy: bool,
    /// `--target java|kotlin` ([`DecompileOptions::target`], `docs/KOTLIN.md` §1.1).
    pub target: OutputTarget,
    /// `--kotlin-lib <jar>`, repeatable ([`DecompileOptions::kotlin_libraries`]).
    pub kotlin_libraries: Vec<PathBuf>,
    /// `--compose-plain` ([`DecompileOptions::compose_plain`]).
    pub compose_plain: bool,
    /// `--verify off|report|enforce`, `None` for the target's default
    /// ([`DecompileOptions::verify`]).
    pub verify: Option<VerifyMode>,
}

impl ExportArgs {
    /// Options to export `path` into `out_dir` with the embedded framework class set and no
    /// plugin.
    pub fn new(path: impl Into<PathBuf>, out_dir: impl Into<PathBuf>) -> Self {
        Self {
            path: path.into(),
            out_dir: out_dir.into(),
            framework: FrameworkChoice::Embedded,
            threads: 0,
            force_fallback: None,
            erase_class: None,
            qualify_all: None,
            plugins: PluginOptions::new(),
            rename_short: false,
            keep_stage_irs: 0,
            jdk: JdkChoice::Auto,
            tidy: true,
            target: OutputTarget::Java,
            kotlin_libraries: Vec::new(),
            compose_plain: false,
            verify: None,
        }
    }
}

/// Runs `dexrs export`.
///
/// # Errors
///
/// The artifact, the class set or a list file cannot be read, a DEX file cannot be
/// opened or joined, the output directory cannot be created, or the summary cannot be
/// written. Files that could not be written are in the report's errors.
pub fn export(args: &ExportArgs, out: &mut dyn Write) -> Result<ExportReport> {
    let report = dexrs_decompile::with_threads(args.threads, || {
        with_program(&args.path, &args.framework, |program| run(args, program))
    })?;
    let t = &report.tiers;
    writeln!(
        out,
        "exported {} units to {}: {} methods at tier 1, {} at tier 2, {} at tier 3, {} at \
         tier 4, {} hidden",
        report.units.len(),
        args.out_dir.display(),
        t.expression,
        t.statement,
        t.listing,
        t.bytecode,
        report.hidden
    )?;
    writeln!(out, "report: {}", args.out_dir.join(REPORT_FILE).display())?;
    for (path, e) in &report.errors {
        writeln!(out, "!! {}: {e}", path.display())?;
    }
    Ok(report)
}

/// Plans and exports `program` with the options of `args`, on the current thread pool,
/// which already has `--threads` threads.
fn run(args: &ExportArgs, program: &dexrs_model::Program<'_>) -> Result<ExportReport> {
    let mut opts = DecompileOptions {
        plugins: args.plugins.clone(),
        rename_short: args.rename_short,
        keep_stage_irs: args.keep_stage_irs,
        tidy: args.tidy,
        target: args.target,
        kotlin_libraries: args.kotlin_libraries.clone(),
        compose_plain: args.compose_plain,
        verify: args.verify,
        ..DecompileOptions::default()
    };
    // The JVM helper, before the plan, when string-decrypt is enabled (docs/DEOBF.md §3.4).
    let helper = start_helper(&opts.plugins, &args.jdk);
    // The hooks of the enabled plugins under their options (already checked when the
    // command line was read; a refusal is still a usage error), with the helper.
    let hooks = with_helper(crate::plugins::hooks(&opts.plugins)?, helper.as_ref());
    if let Some(p) = &args.force_fallback {
        opts.force_fallback = read_method_list(program, p)?;
    }
    if let Some(p) = &args.erase_class {
        opts.erase_class = read_class_list(program, p)?;
    }
    if let Some(p) = &args.qualify_all {
        opts.print.qualify_all = read_class_list(program, p)?;
    }
    std::fs::create_dir_all(&args.out_dir).map_err(|e| Error::ClassSetInput {
        input: args.out_dir.display().to_string(),
        reason: e.to_string(),
    })?;
    let plan = dexrs_decompile::plan(program, &opts, &hooks);
    Ok(dexrs_decompile::export(
        program,
        &plan,
        &args.out_dir,
        &opts,
        &hooks,
    ))
}
