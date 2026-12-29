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

use std::io::{self, IsTerminal, Write};
use std::path::PathBuf;

use dexrs_decompile::{
    DecompileOptions, ExportProgress, ExportReport, OutputTarget, REPORT_FILE, StrippedKotlinMode,
    VerifyMode,
};
use dexrs_plugin::PluginOptions;

use crate::commands::decompile::{
    FrameworkChoice, apply_manifest_min_sdk, apply_resource_annotations, read_class_list,
    read_method_list, start_helper, with_helper, with_program_sha256,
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
    /// `--kotlin-stripped[=off|auto|all]` ([`DecompileOptions::kotlin_stripped`]).
    pub kotlin_stripped: StrippedKotlinMode,
    /// `--verify off|report|enforce`, `None` for the target's default
    /// ([`DecompileOptions::verify`]).
    pub verify: Option<VerifyMode>,
    /// `--nav`: collect navigation spans and write `nav.jsonl` beside `report.json`
    /// ([`DecompileOptions::nav`]).
    pub nav: bool,
    /// `--resolve-resources`: parse `resources.arsc` from an APK/ZIP artifact and annotate
    /// matching 32-bit resource IDs as inline `/* R.<type>.<name> */` comments.
    pub resolve_resources: bool,
    /// `--progress=json`: emit newline-delimited JSON progress lines to standard error.
    pub progress_json: bool,
    /// `--no-progress`: suppress the interactive terminal progress line on standard error.
    pub no_progress: bool,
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
            kotlin_stripped: StrippedKotlinMode::Off,
            verify: None,
            nav: false,
            resolve_resources: false,
            progress_json: false,
            no_progress: false,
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
        with_program_sha256(
            &args.path,
            &args.framework,
            args.nav,
            |program, artifact, sha256| run(args, program, artifact, sha256),
        )
    })?;
    write_export_summary(
        out,
        report.units.len(),
        &args.out_dir,
        &report.tiers,
        report.hidden,
    )?;
    writeln!(out, "report: {}", args.out_dir.join(REPORT_FILE).display())?;
    for (path, e) in &report.errors {
        writeln!(out, "!! {}: {e}", path.display())?;
    }
    Ok(report)
}

/// Writes the human summary line(s) for `dexrs export`, explicitly warning when packer-hollowed
/// method bodies make the exported source incomplete.
fn write_export_summary(
    out: &mut dyn Write,
    units: usize,
    out_dir: &std::path::Path,
    tiers: &dexrs_decompile::TierCounts,
    hidden: u64,
) -> Result<()> {
    if tiers.hollowed > 0 {
        writeln!(
            out,
            "exported {units} units to {}: {} methods at tier 1, {} at tier 2, {} at tier 3, {} at \
             tier 4, {hidden} hidden, {} hollowed (incomplete: packer-removed bodies)",
            out_dir.display(),
            tiers.expression,
            tiers.statement,
            tiers.listing,
            tiers.bytecode,
            tiers.hollowed
        )?;
        writeln!(
            out,
            "warning: {} method {} hollowed by a packer; export is incomplete",
            tiers.hollowed,
            if tiers.hollowed == 1 {
                "body was"
            } else {
                "bodies were"
            }
        )?;
    } else {
        writeln!(
            out,
            "exported {units} units to {}: {} methods at tier 1, {} at tier 2, {} at tier 3, {} at \
             tier 4, {hidden} hidden",
            out_dir.display(),
            tiers.expression,
            tiers.statement,
            tiers.listing,
            tiers.bytecode
        )?;
    }
    Ok(())
}

/// Writes one JSON progress line to standard error.
fn emit_progress_json(p: ExportProgress) {
    let mut err = io::stderr().lock();
    let _ = writeln!(err, "{}", p.to_json_line());
    let _ = err.flush();
}

/// Formats one interactive terminal progress line (without carriage return or ANSI escapes).
fn format_terminal_progress(p: ExportProgress) -> String {
    const WIDTH: usize = 20;
    if p.phase == "plan" {
        return "planning...".to_owned();
    }
    let done = p.done.min(p.total);
    let pct = done.saturating_mul(100).checked_div(p.total).unwrap_or(100);
    let filled = (pct * WIDTH) / 100;
    let mut bar = String::with_capacity(WIDTH);
    for i in 0..WIDTH {
        bar.push(if i < filled { '=' } else { ' ' });
    }
    format!("exporting [{bar}] {pct:>3}% ({done}/{})", p.total)
}

/// Updates the single-line interactive progress indicator on standard error.
fn emit_progress_terminal(p: ExportProgress) {
    let line = format_terminal_progress(p);
    let mut err = io::stderr().lock();
    let _ = write!(err, "\r\x1b[K{line}");
    let _ = err.flush();
}

/// Clears the interactive progress line on standard error when dropped.
struct TerminalProgressGuard;

impl Drop for TerminalProgressGuard {
    fn drop(&mut self) {
        let mut err = io::stderr().lock();
        let _ = write!(err, "\r\x1b[K");
        let _ = err.flush();
    }
}

/// Whether interactive terminal progress should be shown on standard error.
fn show_terminal_progress(args: &ExportArgs) -> bool {
    !args.progress_json
        && !args.no_progress
        && io::stderr().is_terminal()
        && std::env::var_os("TERM").is_none_or(|t| t != "dumb")
}

/// Plans and exports `program` with the options of `args`, on the current thread pool,
/// which already has `--threads` threads.
fn run(
    args: &ExportArgs,
    program: &dexrs_model::Program<'_>,
    artifact: &dexrs_container::Artifact,
    input_sha256: Option<String>,
) -> Result<ExportReport> {
    let mut plugins = args.plugins.clone();
    apply_manifest_min_sdk(&mut plugins, artifact);
    let mut opts = DecompileOptions {
        plugins,
        rename_short: args.rename_short,
        keep_stage_irs: args.keep_stage_irs,
        tidy: args.tidy,
        target: args.target,
        kotlin_libraries: args.kotlin_libraries.clone(),
        compose_plain: args.compose_plain,
        kotlin_stripped: args.kotlin_stripped,
        verify: args.verify,
        nav: args.nav,
        input_sha256,
        ..DecompileOptions::default()
    };
    apply_resource_annotations(&mut opts, args.resolve_resources, artifact);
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
    let terminal_progress = show_terminal_progress(args);
    let _terminal_guard = terminal_progress.then(|| TerminalProgressGuard);
    if args.progress_json {
        emit_progress_json(ExportProgress::new("plan", 0, 0));
    } else if terminal_progress {
        emit_progress_terminal(ExportProgress::new("plan", 0, 0));
    }
    let plan = dexrs_decompile::plan(program, &opts, &hooks);
    if args.progress_json {
        emit_progress_json(ExportProgress::new("plan", 1, 1));
    }
    let json_cb = emit_progress_json;
    let term_cb = emit_progress_terminal;
    let progress: Option<&(dyn Fn(ExportProgress) + Sync)> = if args.progress_json {
        Some(&json_cb)
    } else if terminal_progress {
        Some(&term_cb)
    } else {
        None
    };
    Ok(dexrs_decompile::export_with_progress(
        program,
        &plan,
        &args.out_dir,
        &opts,
        &hooks,
        progress,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn terminal_progress_formats_plan_and_percentages() {
        assert_eq!(
            format_terminal_progress(ExportProgress::new("plan", 0, 0)),
            "planning..."
        );
        assert_eq!(
            format_terminal_progress(ExportProgress::new("export", 0, 10)),
            "exporting [                    ]   0% (0/10)"
        );
        assert_eq!(
            format_terminal_progress(ExportProgress::new("export", 5, 10)),
            "exporting [==========          ]  50% (5/10)"
        );
        assert_eq!(
            format_terminal_progress(ExportProgress::new("export", 10, 10)),
            "exporting [====================] 100% (10/10)"
        );
        assert_eq!(
            format_terminal_progress(ExportProgress::new("export", 0, 0)),
            "exporting [====================] 100% (0/0)"
        );
    }

    #[test]
    fn export_summary_warns_when_method_bodies_are_hollowed() {
        let mut clean = Vec::new();
        let tiers = dexrs_decompile::TierCounts {
            expression: 10,
            statement: 0,
            listing: 0,
            bytecode: 0,
            hollowed: 0,
        };
        write_export_summary(&mut clean, 2, std::path::Path::new("out"), &tiers, 0).unwrap();
        let clean_text = String::from_utf8(clean).unwrap();
        assert!(!clean_text.contains("hollowed"), "{clean_text}");
        assert!(!clean_text.contains("incomplete"), "{clean_text}");

        let mut hollow = Vec::new();
        let hollow_tiers = dexrs_decompile::TierCounts {
            hollowed: 19_240,
            ..tiers
        };
        write_export_summary(
            &mut hollow,
            2,
            std::path::Path::new("out"),
            &hollow_tiers,
            0,
        )
        .unwrap();
        let hollow_text = String::from_utf8(hollow).unwrap();
        assert!(hollow_text.contains("19240 hollowed"), "{hollow_text}");
        assert!(
            hollow_text.contains("export is incomplete"),
            "{hollow_text}"
        );
    }
}
