//! Export (`docs/DECOMPILE.md` §12): every unit in parallel, one `.java` file per unit under
//! its package path, its source map beside it as `.java.map`, and `report.json` with the
//! tier distribution, fallback reasons, budgets hit, the framework set and the timings.
//!
//! Units run in parallel and are collected in unit order; every file's content is a pure
//! function of the program, the plan and the options, so the output is byte-identical
//! whatever the thread count. `report.json` keeps every timing under its `timings` key, the
//! only part that differs between runs.
//!
//! Every unit's path is decided before any file is written: the printer's path of its
//! top-level class, and when two units meet on one path (compared without regard to case
//! on a file system that ignores case, which the export probes once in the output
//! directory) the later units in unit order go to `<stem>$unit<N>.java`, so no unit's files
//! replace another's.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use dexrs_ast::{ClassAst, PrintContext, Tier, UnitAst, print_java};
use dexrs_idioms::{FrameworkInfo, Plan, UnitId};
use dexrs_model::{ClassId, Program};
use dexrs_plugin::{Hooks, StageReport};
use rayon::prelude::*;

use crate::driver::decompile_checked;
use crate::error::{DecompileError, Error};
use crate::finish::FinishRounds;
use crate::json::Writer;
use crate::options::DecompileOptions;
use crate::report::{ClassReport, MethodReport, TierCounts};
use crate::stage::{HooksRecord, StageRun};

/// The name of the report file at the export root.
pub const REPORT_FILE: &str = "report.json";

/// How many of the slowest methods the report lists.
const SLOWEST: usize = 20;

/// What exporting one unit produced.
#[derive(Clone, Debug)]
pub struct UnitSummary {
    /// The unit.
    pub unit: UnitId,
    /// Its top-level class.
    pub top: ClassId,
    /// The source file, relative to the export root; its source map is this path with
    /// `.map` appended.
    pub path: String,
    /// The reports of its methods, in id order.
    pub methods: Vec<MethodReport>,
    /// The reports of its classes, in id order.
    pub classes: Vec<ClassReport>,
    /// The unit-level budgets that ran out.
    pub budgets_hit: Vec<&'static str>,
    /// The rounds finishing it took.
    pub rounds: FinishRounds,
    /// The classes its printer could not name somewhere (`UnitOutput::obscured`): the
    /// unit does not compile.
    pub obscured: Vec<String>,
    /// The time the unit took (excluded from comparisons).
    pub time: Duration,
}

/// The time an export took.
#[derive(Clone, Debug, Default)]
pub struct ExportTimings {
    /// The whole export, files included.
    pub total: Duration,
    /// The slowest methods by their whole cost ([`MethodReport::total_time`]: their own
    /// stages and their share of their unit's), slowest first.
    pub slowest: Vec<(String, Duration)>,
    /// The slowest units (decompiling and writing), slowest first, with their file and their
    /// number of methods with code.
    pub slowest_units: Vec<(String, usize, Duration)>,
}

/// What an export wrote and found.
#[derive(Clone, Debug, Default)]
pub struct ExportReport {
    /// Every unit, in unit order.
    pub units: Vec<UnitSummary>,
    /// The tier of every printed method with code.
    pub tiers: TierCounts,
    /// How many methods with code each fallback reason sent down a tier.
    pub reasons: BTreeMap<String, u64>,
    /// How often each budget ran out (methods for per-method budgets, units for the others).
    pub budgets_hit: BTreeMap<String, u64>,
    /// How many methods have a type `Bottom`.
    pub bottom: u64,
    /// How many methods with code a pass hid.
    pub hidden: u64,
    /// The framework class set the program joined.
    pub framework: Option<FrameworkInfo>,
    /// The run's hooks as the plan recorded them (`docs/DECOMPILE.md` §12: the enabled
    /// plugins with their versions and options, the JVM helper's identity or absence, the
    /// registered pipelines with their versions); `None` for a run without plugins or
    /// hooks, whose `report.json` lists none of these.
    pub hooks: Option<HooksRecord>,
    /// The IR stage's section (`docs/DEOBF.md` §12.3), when an IR stage ran.
    pub stage: Option<StageReport>,
    /// Why the export did not run, when it did not (`docs/PLUGINS.md` §3.2): the hooks
    /// differ from the plan's, or a JVM helper failure stopped the run. It is also the
    /// first of [`errors`](Self::errors).
    pub stopped: Option<DecompileError>,
    /// Files that could not be written, with the error.
    pub errors: Vec<(PathBuf, String)>,
    /// Timings.
    pub timings: ExportTimings,
}

impl ExportReport {
    /// Every method report, in unit then id order.
    pub fn methods(&self) -> impl Iterator<Item = &MethodReport> {
        self.units.iter().flat_map(|u| u.methods.iter())
    }

    /// The first error, as the CLI reports it: why the export stopped, else the first file
    /// that could not be written.
    #[must_use]
    pub fn first_error(&self) -> Option<Error> {
        if let Some(e) = &self.stopped {
            return Some(Error::Decompile(e.clone()));
        }
        self.errors.first().map(|(path, e)| Error::Io {
            path: path.clone(),
            source: std::io::Error::other(e.clone()),
        })
    }

    /// `report.json`; without timings when `timings` is false (what the determinism oracle
    /// compares).
    #[must_use]
    pub fn to_json(&self, timings: bool) -> String {
        let mut w = Writer::new();
        w.open_object(None);
        w.str(Some("tool"), concat!("dex-rs ", env!("CARGO_PKG_VERSION")));
        match &self.framework {
            Some(f) => {
                w.open_object(Some("framework"));
                match &f.label {
                    Some(l) => w.str(Some("label"), l),
                    None => w.null(Some("label")),
                }
                w.num(Some("classes"), f.classes as u64);
                w.close_object();
            }
            None => w.null(Some("framework")),
        }
        let classes: usize = self.units.iter().map(|u| u.classes.len()).sum();
        let methods: Vec<&MethodReport> = self.methods().collect();
        w.num(Some("units"), self.units.len() as u64);
        w.num(Some("classes"), classes as u64);
        w.open_object(Some("methods"));
        w.num(Some("total"), methods.len() as u64);
        w.num(
            Some("with_code"),
            methods.iter().filter(|m| m.has_code).count() as u64,
        );
        w.num(
            Some("denominator"),
            methods
                .iter()
                .filter(|m| m.in_denominator() && m.hidden.is_none())
                .count() as u64,
        );
        w.num(Some("hidden"), self.hidden);
        w.num(Some("type_bottom"), self.bottom);
        w.close_object();
        w.open_object(Some("tiers"));
        w.num(Some("expression"), self.tiers.expression);
        w.num(Some("statement"), self.tiers.statement);
        w.num(Some("listing"), self.tiers.listing);
        w.num(Some("bytecode"), self.tiers.bytecode);
        w.close_object();
        w.open_object(Some("reasons"));
        for (k, v) in &self.reasons {
            w.num(Some(k), *v);
        }
        w.close_object();
        w.open_object(Some("budgets_hit"));
        for (k, v) in &self.budgets_hit {
            w.num(Some(k), *v);
        }
        w.close_object();
        w.open_array(Some("class_fallbacks"));
        for u in &self.units {
            for c in u.classes.iter().filter(|c| c.fallback.is_some()) {
                w.open_object(None);
                w.str(Some("class"), &c.name);
                w.str(Some("kind"), c.fallback.unwrap_or(""));
                w.str(Some("order"), c.fallback_order.unwrap_or(""));
                w.close_object();
            }
        }
        w.close_array();
        w.open_array(Some("fallbacks"));
        for m in methods
            .iter()
            .filter(|m| m.has_code && m.hidden.is_none() && m.tier > Tier::Statement)
        {
            w.open_object(None);
            w.str(Some("method"), &m.name);
            w.num(Some("tier"), u64::from(m.tier.number()));
            w.open_array(Some("reasons"));
            for r in &m.reasons {
                w.str(None, r);
            }
            w.close_array();
            if !m.details.is_empty() {
                w.open_array(Some("details"));
                for d in &m.details {
                    w.str(None, d);
                }
                w.close_array();
            }
            w.close_object();
        }
        w.close_array();
        w.open_array(Some("ignored_signatures"));
        for u in &self.units {
            for c in &u.classes {
                for why in &c.ignored_signatures {
                    w.open_object(None);
                    w.str(Some("class"), &c.name);
                    w.str(Some("reason"), why);
                    w.close_object();
                }
            }
            for m in &u.methods {
                for why in &m.ignored_signatures {
                    w.open_object(None);
                    w.str(Some("method"), &m.name);
                    w.str(Some("reason"), why);
                    w.close_object();
                }
            }
        }
        w.close_array();
        let obscured: Vec<&UnitSummary> = self
            .units
            .iter()
            .filter(|u| !u.obscured.is_empty())
            .collect();
        if !obscured.is_empty() {
            // The units whose printer could not name a class (`docs/DECOMPILE.md` §7);
            // listed only when there is one, so that a report without any is Phase 3's.
            w.open_array(Some("obscured"));
            for u in obscured {
                w.open_object(None);
                w.str(Some("file"), &u.path);
                w.open_array(Some("classes"));
                for c in &u.obscured {
                    w.str(None, c);
                }
                w.close_array();
                w.close_object();
            }
            w.close_array();
        }
        let synthesised: Vec<&ClassReport> = self
            .units
            .iter()
            .flat_map(|u| u.classes.iter())
            .filter(|c| c.synthesised_constructor)
            .collect();
        if !synthesised.is_empty() {
            // The classes printing a constructor dex-rs synthesised (`docs/DECOMPILE.md` §9);
            // listed only when there is one, so that a report without any is Phase 3's.
            w.open_array(Some("synthesised_constructors"));
            for c in synthesised {
                w.str(None, &c.name);
            }
            w.close_array();
        }
        w.open_array(Some("errors"));
        for (p, e) in &self.errors {
            w.str(None, &format!("{}: {e}", p.display()));
        }
        w.close_array();
        // The plugin entries and the stage's section (`docs/DECOMPILE.md` §12), before the
        // timings, which comparisons strip last; absent without plugins or hooks.
        if let Some(h) = &self.hooks {
            write_hooks(&mut w, h);
        }
        if let Some(stage) = &self.stage {
            w.raw(Some("stage"), &stage.to_json().to_pretty());
        }
        if timings {
            w.open_object(Some("timings"));
            w.millis(Some("total_ms"), self.timings.total);
            w.open_array(Some("slowest_methods"));
            for (name, t) in &self.timings.slowest {
                w.open_object(None);
                w.str(Some("method"), name);
                w.millis(Some("ms"), *t);
                if let Some(m) = self.methods().find(|m| &m.name == name) {
                    w.millis(Some("own_ms"), m.time);
                    w.millis(Some("shared_ms"), m.shared);
                }
                w.close_object();
            }
            w.close_array();
            w.open_array(Some("slowest_units"));
            for (path, methods, t) in &self.timings.slowest_units {
                w.open_object(None);
                w.str(Some("file"), path);
                w.num(Some("methods"), *methods as u64);
                w.millis(Some("ms"), *t);
                w.close_object();
            }
            w.close_array();
            w.close_object();
        }
        w.close_object();
        w.out.push('\n');
        w.out
    }
}

/// Writes the plugin entries of `report.json` (`docs/DECOMPILE.md` §12): the enabled
/// plugins with their versions and options, the JVM helper's identity or absence, the
/// registered pipelines with their versions.
fn write_hooks(w: &mut Writer, h: &HooksRecord) {
    w.open_array(Some("plugins"));
    for id in &h.enabled {
        w.open_object(None);
        w.str(Some("id"), id);
        match h.plugins.iter().find(|(p, _)| p == id) {
            Some((_, v)) => w.str(Some("version"), v),
            None => w.null(Some("version")),
        }
        w.open_object(Some("options"));
        let prefix = format!("{id}.");
        for (k, v) in &h.options {
            if let Some(name) = k.strip_prefix(&prefix) {
                w.str(Some(name), v);
            }
        }
        w.close_object();
        w.close_object();
    }
    w.close_array();
    match &h.jdk {
        Some((vendor, version)) => {
            w.open_object(Some("jdk_helper"));
            w.str(Some("vendor"), vendor);
            w.str(Some("version"), version);
            w.close_object();
        }
        None => w.null(Some("jdk_helper")),
    }
    w.open_array(Some("pipelines"));
    for (name, version) in &h.pipelines {
        w.open_object(None);
        w.str(Some("name"), name);
        w.str(Some("version"), version);
        w.close_object();
    }
    w.close_array();
}

/// How many units [`decompile_units`] holds at once.
const UNITS_IN_FLIGHT: usize = 256;

/// Decompiles `units` of `plan` with the run's `hooks` in parallel and hands each output to
/// `each` in the order of `units`, holding at most a few hundred outputs at once. Stops at
/// the first error `each` returns, and before any unit when the hooks or the plan refuse
/// the run.
///
/// # Errors
///
/// [`DecompileError::HooksMismatch`] or [`DecompileError::Stage`] (converted into `E`) as
/// [`decompile_unit`](crate::decompile_unit()) returns them, the first of a unit in
/// `units` order; else the first error `each` returns.
pub fn decompile_units<E: From<DecompileError>>(
    program: &Program<'_>,
    plan: &Plan,
    units: &[UnitId],
    opts: &DecompileOptions,
    hooks: &Hooks<'_>,
    mut each: impl FnMut(crate::UnitOutput) -> std::result::Result<(), E>,
) -> std::result::Result<(), E> {
    crate::stage::check(plan, opts, hooks)?;
    for chunk in units.chunks(UNITS_IN_FLIGHT) {
        let outs: Vec<Result<crate::UnitOutput, DecompileError>> = chunk
            .par_iter()
            .map(|&id| decompile_checked(program, plan, id, opts, hooks))
            .collect();
        for out in outs {
            each(out?)?;
        }
    }
    Ok(())
}

/// Runs `f` on a thread pool of `threads` threads, so that every parallel stage it starts
/// (the program's reference index, the plan, the units) uses that many; on the calling
/// thread's pool when `threads` is 0 or no pool can be built.
pub fn with_threads<R: Send>(threads: usize, f: impl FnOnce() -> R + Send) -> R {
    if threads == 0 {
        return f();
    }
    match rayon::ThreadPoolBuilder::new().num_threads(threads).build() {
        Ok(pool) => pool.install(f),
        Err(_) => f(),
    }
}

/// Exports every unit of `plan` with the run's `hooks` under `out_dir`
/// (`docs/DECOMPILE.md` §12): one `.java` per unit under its package path, a `.java.map`
/// beside each, and `report.json`. Units run in parallel on `opts.threads` threads (rayon's
/// default when 0). Files that cannot be written are listed in the report's errors; the
/// export goes on past them.
///
/// Before writing anything it checks the hooks and options against the plan and the plan's
/// fatal error (`docs/PLUGINS.md` §3.2): either stops the export with nothing written, and
/// is the report's [`stopped`](ExportReport::stopped) reason and first error. A JVM helper
/// failure the IR stage meets while units are written leaves those units unwritten and is
/// recorded the same way.
pub fn export(
    program: &Program<'_>,
    plan: &Plan,
    out_dir: &Path,
    opts: &DecompileOptions,
    hooks: &Hooks<'_>,
) -> ExportReport {
    if let Err(e) = crate::stage::check(plan, opts, hooks) {
        return ExportReport {
            framework: plan.framework().cloned(),
            errors: vec![(out_dir.to_path_buf(), e.to_string())],
            stopped: Some(e),
            ..ExportReport::default()
        };
    }
    let start = Instant::now();
    let run = || export_units(program, plan, out_dir, opts, hooks);
    let (units, mut errors, stopped) = if opts.threads > 0 {
        match rayon::ThreadPoolBuilder::new()
            .num_threads(opts.threads)
            .build()
        {
            Ok(pool) => pool.install(run),
            Err(_) => run(),
        }
    } else {
        run()
    };
    let record = StageRun::of(plan);
    let mut report = ExportReport {
        framework: plan.framework().cloned(),
        hooks: record.map(|r| r.hooks().clone()),
        stage: record.and_then(StageRun::report).cloned(),
        ..ExportReport::default()
    };
    if let Some(e) = &stopped {
        errors.insert(0, (out_dir.to_path_buf(), e.to_string()));
    }
    report.stopped = stopped;
    let mut slowest: Vec<(String, Duration)> = Vec::new();
    for u in &units {
        for b in &u.budgets_hit {
            *report.budgets_hit.entry((*b).to_owned()).or_default() += 1;
        }
        for m in &u.methods {
            if !m.has_code {
                continue;
            }
            if m.hidden.is_some() {
                report.hidden += 1;
                continue;
            }
            report.tiers.add(m.tier);
            if m.bottom {
                report.bottom += 1;
            }
            for r in &m.reasons {
                *report.reasons.entry(r.clone()).or_default() += 1;
                if r == "budget" {
                    *report.budgets_hit.entry("method".to_owned()).or_default() += 1;
                }
            }
            slowest.push((m.name.clone(), m.total_time()));
        }
    }
    slowest.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    slowest.truncate(SLOWEST);
    let mut slowest_units: Vec<(String, usize, Duration)> = units
        .iter()
        .map(|u| {
            let n = u.methods.iter().filter(|m| m.has_code).count();
            (u.path.clone(), n, u.time)
        })
        .collect();
    slowest_units.sort_by(|a, b| b.2.cmp(&a.2).then_with(|| a.0.cmp(&b.0)));
    slowest_units.truncate(SLOWEST);
    report.units = units;
    report.timings = ExportTimings {
        total: Duration::ZERO,
        slowest,
        slowest_units,
    };
    let path = out_dir.join(REPORT_FILE);
    report.timings.total = start.elapsed();
    // The report lists what went wrong before it: files not written, and a unit's failure
    // that stopped the export.
    report.errors = errors;
    if let Err(e) = std::fs::write(&path, report.to_json(true)) {
        report.errors.push((path, e.to_string()));
    }
    report
}

/// What [`export_units`] returns: the summaries in unit order, the write errors, and the
/// first unit's failure in unit order.
type Exported = (
    Vec<UnitSummary>,
    Vec<(PathBuf, String)>,
    Option<DecompileError>,
);

/// One unit decompiled and written: its summary and its write errors, or why it stopped.
type UnitResult = Result<(UnitSummary, Vec<(PathBuf, String)>), DecompileError>;

/// Decompiles and writes every unit; the summaries in unit order, the write errors, and the
/// first failure of a unit (a JVM helper failure of the IR stage's rerun), whose unit is not
/// written.
fn export_units(
    program: &Program<'_>,
    plan: &Plan,
    out_dir: &Path,
    opts: &DecompileOptions,
    hooks: &Hooks<'_>,
) -> Exported {
    let ids: Vec<UnitId> = plan.unit_ids().collect();
    let mut errors = Vec::new();
    if let Err(e) = std::fs::create_dir_all(out_dir) {
        errors.push((out_dir.to_path_buf(), e.to_string()));
    }
    let fold = !case_sensitive(out_dir);
    let planned: Vec<String> = ids
        .par_iter()
        .map(|&id| unit_path(program, plan, id, opts))
        .collect();
    let paths = assign_paths(&ids, &planned, fold);
    let results: Vec<UnitResult> = ids
        .par_iter()
        .zip(&paths)
        .map(|(&id, path)| {
            let start = Instant::now();
            let out = decompile_checked(program, plan, id, opts, hooks)?;
            let mut errors = Vec::new();
            write_unit(
                out_dir,
                path,
                &out.text,
                &out.source_map.to_text(),
                &mut errors,
            );
            let summary = UnitSummary {
                unit: id,
                top: out.top,
                path: path.clone(),
                methods: out.methods,
                classes: out.classes,
                budgets_hit: out.budgets_hit.into_iter().collect(),
                rounds: out.rounds,
                obscured: out.obscured,
                time: start.elapsed(),
            };
            Ok((summary, errors))
        })
        .collect();
    let mut units = Vec::with_capacity(results.len());
    let mut stopped = None;
    for r in results {
        match r {
            Ok((u, e)) => {
                units.push(u);
                errors.extend(e);
            }
            Err(e) => {
                stopped.get_or_insert(e);
            }
        }
    }
    (units, errors, stopped)
}

/// The file the printer gives unit `id`: the package path and name of its top-level class
/// (an empty unit holding only that class prints it).
fn unit_path(program: &Program<'_>, plan: &Plan, id: UnitId, opts: &DecompileOptions) -> String {
    let Some(def) = plan.unit(id).and_then(|u| program.get_class_by_id(u.top())) else {
        return String::new();
    };
    let unit = UnitAst {
        top: def.id,
        classes: vec![ClassAst::new(def.id, def.ty, def.access)],
    };
    let ctx = PrintContext {
        symbols: program.symbols(),
        aliases: plan.aliases(),
        env: plan.env(),
        options: &opts.print,
    };
    print_java(&unit, &ctx).path
}

/// The final path of every unit: its planned path, unless an earlier unit (in unit order)
/// has that path (compared in lower case when `fold`), in which case `<stem>$unit<N>.java`
/// with a number appended while that is taken too.
fn assign_paths(ids: &[UnitId], planned: &[String], fold: bool) -> Vec<String> {
    let key = |p: &str| if fold { p.to_lowercase() } else { p.to_owned() };
    let mut taken: BTreeSet<String> = BTreeSet::new();
    let mut out: Vec<Option<String>> = planned
        .iter()
        .map(|p| (p.is_empty() || taken.insert(key(p))).then(|| p.clone()))
        .collect();
    for ((slot, p), id) in out.iter_mut().zip(planned).zip(ids) {
        if slot.is_some() {
            continue;
        }
        let stem = p.strip_suffix(".java").unwrap_or(p);
        let base = format!("{stem}$unit{}", id.0);
        let mut candidate = format!("{base}.java");
        let mut k = 0u32;
        while !taken.insert(key(&candidate)) {
            k = k.saturating_add(1);
            candidate = format!("{base}_{k}.java");
        }
        *slot = Some(candidate);
    }
    out.into_iter().map(Option::unwrap_or_default).collect()
}

/// Whether file names in `dir` differ by case: a probe file with a lower-case name is
/// created and looked for under its upper-case name. A directory that cannot be probed
/// counts as ignoring case, which only renames more.
fn case_sensitive(dir: &Path) -> bool {
    let lower = dir.join(format!("dexrs-case-probe-{}", std::process::id()));
    let upper = dir.join(format!("DEXRS-CASE-PROBE-{}", std::process::id()));
    if std::fs::write(&lower, b"").is_err() {
        return false;
    }
    let sensitive = !upper.exists();
    let _ = std::fs::remove_file(&lower);
    sensitive
}

/// Writes one unit's source and source map.
fn write_unit(
    out_dir: &Path,
    path: &str,
    text: &str,
    map: &str,
    errors: &mut Vec<(PathBuf, String)>,
) {
    if path.is_empty() {
        return;
    }
    let file = out_dir.join(path);
    if let Some(dir) = file.parent() {
        if let Err(e) = std::fs::create_dir_all(dir) {
            errors.push((dir.to_path_buf(), e.to_string()));
            return;
        }
    }
    if let Err(e) = std::fs::write(&file, text) {
        errors.push((file.clone(), e.to_string()));
        return;
    }
    let map_file = out_dir.join(format!("{path}.map"));
    if let Err(e) = std::fs::write(&map_file, map) {
        errors.push((map_file, e.to_string()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn units_meeting_on_one_path_get_their_own_files() {
        let ids: Vec<UnitId> = (0..4).map(UnitId).collect();
        let planned: Vec<String> = ["p/a.java", "p/A.java", "p/a.java", "p/b.java"]
            .iter()
            .map(|s| (*s).to_owned())
            .collect();
        // A file system that keeps case apart: only the exact repeat moves.
        assert_eq!(
            assign_paths(&ids, &planned, false),
            ["p/a.java", "p/A.java", "p/a$unit2.java", "p/b.java"]
        );
        // One that ignores case: `p/A.java` would replace `p/a.java`.
        assert_eq!(
            assign_paths(&ids, &planned, true),
            ["p/a.java", "p/A$unit1.java", "p/a$unit2.java", "p/b.java"]
        );
        // A renamed path that is taken already gets a number.
        let planned: Vec<String> = ["p/a.java", "p/a$unit1.java", "p/a.java"]
            .iter()
            .map(|s| (*s).to_owned())
            .collect();
        let ids: Vec<UnitId> = vec![UnitId(0), UnitId(2), UnitId(1)];
        assert_eq!(
            assign_paths(&ids, &planned, true),
            ["p/a.java", "p/a$unit1.java", "p/a$unit1_1.java"]
        );
    }
}
