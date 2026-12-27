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

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use dexrs_ast::{
    GroupId, LocalNavSpan, NavKind, NavSpan, NavSpans, NavTarget, SourceMap, Tier,
    kotlin_import_ident_range, kotlin_name, normalize_local_nav,
};
use dexrs_idioms::{FrameworkInfo, Plan, UnitId};
use dexrs_model::{ClassId, Program};
use dexrs_plugin::{Hooks, StageReport};
use dexrs_verify::{UnitVerdicts, VerifyReport};
use rayon::prelude::*;

use crate::driver::{KotlinUnitOutput, UnitOutput, decompile_for_batch, decompile_for_export};
use crate::error::{DecompileError, Error};
use crate::finish::FinishRounds;
use crate::json::Writer;
use crate::kotlin_plan;
use crate::kotlin_report::{KotlinReport, KotlinUnitSummary};
use crate::nav::{NAV_FILE, NavSpool, prepare_nav_unit};
use crate::options::DecompileOptions;
use crate::report::{ClassReport, MethodReport, TierCounts};
use crate::stage::{HooksRecord, StageRun};

/// Identity of a single source file produced by decompilation: either one compilation unit
/// (Java or standalone/split Kotlin) or a merged Kotlin file group.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum FileKey {
    /// A single compilation unit.
    Unit(UnitId),
    /// A merged Kotlin file group (`docs/KOTLIN.md` §1.3).
    Group(GroupId),
}

/// A deterministically planned output file for a unit or Kotlin file group.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlannedFile {
    /// Identity of the file (`Unit` or `Group`).
    pub key: FileKey,
    /// Relative path under the export or cache source root (e.g. `com/example/Foo.java` or
    /// `com/example/Main.kt`), deduplicated deterministically.
    pub path: String,
    /// The units belonging to this file, in `UnitId` order.
    pub units: Vec<UnitId>,
    /// Whether this file prints as Kotlin (`true`) or Java (`false`).
    pub is_kotlin: bool,
}

/// Borrowed per-unit Kotlin printer parts passed to [`can_merge_kotlin_group`] and
/// [`assemble_kotlin_group`].
#[derive(Clone, Copy, Debug)]
pub struct KotlinGroupMember<'a> {
    /// The unit id.
    pub unit: UnitId,
    /// The unit's printed Kotlin parts.
    pub output: &'a KotlinUnitOutput,
    /// Printed simple name of the top-level class when this unit is a `FacadeKind::File`,
    /// used to inject `@file:JvmName` when the final `.kt` stem differs from kotlinc's
    /// default facade class name (`docs/KOTLIN.md` §1.3).
    pub facade_simple: Option<&'a str>,
}

/// The assembled `.kt` file produced by [`assemble_kotlin_group`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AssembledKotlinGroup {
    /// Combined `.kt` file text (file annotations, package, deduplicated imports, bodies).
    pub text: String,
    /// Combined source map with all unit spans shifted to [`text`](Self::text) offsets.
    pub source_map: SourceMap,
    /// Combined identifier navigation spans (import spans + shifted body spans), when
    /// requested.
    pub nav: Option<NavSpans>,
    /// Combined local-variable navigation spans (shifted body spans), `Some` when any
    /// member carries [`KotlinUnitOutput::body_local_nav`].
    pub local_nav: Option<Vec<LocalNavSpan>>,
}

/// Returns the printed simple name of `out`'s top-level class when `out` is a Kotlin
/// `FacadeKind::File` unit (needed by [`KotlinGroupMember::facade_simple`]).
#[must_use]
pub fn kotlin_facade_simple(
    program: &Program<'_>,
    plan: &Plan,
    out: &UnitOutput,
) -> Option<String> {
    out.ast
        .kotlin
        .as_ref()
        .and_then(|ku| {
            let f = ku.facade.as_ref()?;
            matches!(f.kind, dexrs_ast::FacadeKind::File).then(|| {
                program
                    .get_class_by_id(f.class)
                    .map(|d| {
                        plan.aliases()
                            .class_name(program.symbols(), d.ty)
                            .simple
                            .into_owned()
                    })
                    .unwrap_or_default()
            })
        })
        .filter(|s| !s.is_empty())
}

/// Returns the `.kt` filename stem of a relative path like `com/x/Foo.kt` (`"Foo"`).
#[must_use]
pub fn kotlin_file_stem(path: &str) -> &str {
    crate::kotlin_plan::kt_file_stem(path)
}

/// Deterministically plans canonical relative output paths for every unit and Kotlin file
/// group of `plan`, matching [`export`]'s path assignment rules.
///
/// When `case_fold` is `true`, path collisions are checked case-insensitively and resolved
/// with `$unit<N>` suffixes.
#[must_use]
pub fn plan_file_paths(
    program: &Program<'_>,
    plan: &Plan,
    _opts: &DecompileOptions,
    case_fold: bool,
) -> Vec<PlannedFile> {
    let ids: Vec<UnitId> = plan.unit_ids().collect();
    let Some(kplan) = plan.kotlin() else {
        let planned: Vec<String> = ids
            .par_iter()
            .map(|&id| unit_path(program, plan, id))
            .collect();
        let paths = assign_paths(&ids, &planned, case_fold);
        return ids
            .into_iter()
            .zip(paths)
            .map(|(id, path)| PlannedFile {
                key: FileKey::Unit(id),
                path,
                units: vec![id],
                is_kotlin: false,
            })
            .collect();
    };

    let mut java_ids: Vec<UnitId> = Vec::new();
    let mut groups: BTreeMap<GroupId, Vec<UnitId>> = BTreeMap::new();
    for &id in &ids {
        if kplan.is_kotlin_unit(id) {
            groups.entry(kplan.file_group(id)).or_default().push(id);
        } else {
            java_ids.push(id);
        }
    }

    let mut out = Vec::with_capacity(java_ids.len() + groups.len());
    if !java_ids.is_empty() {
        let planned: Vec<String> = java_ids
            .par_iter()
            .map(|&id| unit_path(program, plan, id))
            .collect();
        let paths = assign_paths(&java_ids, &planned, case_fold);
        for (id, path) in java_ids.into_iter().zip(paths) {
            out.push(PlannedFile {
                key: FileKey::Unit(id),
                path,
                units: vec![id],
                is_kotlin: false,
            });
        }
    }

    let mut taken_kt: BTreeSet<String> = BTreeSet::new();
    let key_fn = |p: &str| {
        if case_fold {
            p.to_lowercase()
        } else {
            p.to_owned()
        }
    };
    let mut claim_kt = |planned: &str, id: UnitId| -> String {
        if planned.is_empty() {
            return String::new();
        }
        if taken_kt.insert(key_fn(planned)) {
            return planned.to_owned();
        }
        let stem = planned.strip_suffix(".kt").unwrap_or(planned);
        let base = format!("{stem}$unit{}", id.0);
        let mut candidate = format!("{base}.kt");
        let mut k = 0u32;
        while !taken_kt.insert(key_fn(&candidate)) {
            k = k.saturating_add(1);
            candidate = format!("{base}_{k}.kt");
        }
        candidate
    };

    for (gid, members) in groups {
        let Some(&first) = members.first() else {
            continue;
        };
        let planned = if members.len() > 1 {
            planned_kotlin_group_path(program, plan, first)
        } else {
            kt_unit_path(program, plan, first)
        };
        let path = claim_kt(&planned, first);
        let key = if members.len() > 1 {
            FileKey::Group(gid)
        } else {
            FileKey::Unit(first)
        };
        out.push(PlannedFile {
            key,
            path,
            units: members,
            is_kotlin: true,
        });
    }
    out
}

/// The name of the report file at the export root.
pub const REPORT_FILE: &str = "report.json";

/// Progress update emitted during an opt-in progress-reporting export
/// (`dexrs export --progress=json`, `docs/DECOMPILE.md` §12).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ExportProgress {
    /// Current phase (`"plan"` or `"export"`).
    pub phase: &'static str,
    /// Items finished so far in this phase.
    pub done: usize,
    /// Total items in this phase (`0` when unknown or for a phase start marker).
    pub total: usize,
}

impl ExportProgress {
    /// Creates a progress update.
    #[must_use]
    pub const fn new(phase: &'static str, done: usize, total: usize) -> Self {
        Self { phase, done, total }
    }

    /// Formats this update as a single compact JSON object line (without trailing `\n`).
    #[must_use]
    pub fn to_json_line(&self) -> String {
        let mut out = String::with_capacity(64);
        out.push_str("{\"phase\":");
        crate::json::string(&mut out, self.phase);
        let _ = write!(out, ",\"done\":{},\"total\":{}}}", self.done, self.total);
        out
    }
}

/// Monotonic, throttled progress tracker shared across rayon worker threads during export.
///
/// Only constructed when [`export_with_progress`] is given `Some(cb)`; the fast path per unit is
/// a single relaxed atomic increment and only acquires the mutex on throttled boundaries (at most
/// ~200 times per export), calling `cb` while holding the mutex so emitted `done` counts are
/// strictly monotonic across threads.
struct ProgressTracker<'a> {
    cb: &'a (dyn Fn(ExportProgress) + Sync),
    total: usize,
    step: usize,
    done: AtomicUsize,
    last_emitted: Mutex<usize>,
}

impl<'a> ProgressTracker<'a> {
    fn new(cb: &'a (dyn Fn(ExportProgress) + Sync), total: usize) -> Self {
        cb(ExportProgress::new("export", 0, total));
        Self {
            cb,
            total,
            step: (total / 200).max(1),
            done: AtomicUsize::new(0),
            last_emitted: Mutex::new(0),
        }
    }

    fn unit_done(&self) {
        let done = self.done.fetch_add(1, Ordering::Relaxed) + 1;
        if done < self.total && done % self.step == 0 {
            let mut last = self
                .last_emitted
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let cur = self.done.load(Ordering::Relaxed);
            if cur > *last && cur < self.total {
                *last = cur;
                (self.cb)(ExportProgress::new("export", cur, self.total));
            }
        }
    }

    fn finish(&self, completed: usize) {
        let mut last = self
            .last_emitted
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let done = completed.min(self.total).max(*last);
        *last = done;
        (self.cb)(ExportProgress::new("export", done, self.total));
    }
}

/// Formats one file's `unit` JSONL line lock-free and appends it to `spool`.
#[allow(clippy::too_many_arguments)]
fn spool_nav_unit(
    spool: &Mutex<NavSpool>,
    program: &Program<'_>,
    plan: &Plan,
    path: String,
    target: &'static str,
    units: &[UnitId],
    classes: &[&ClassReport],
    methods: &[&MethodReport],
    source_map: &SourceMap,
    refs: &NavSpans,
) {
    let prepared = prepare_nav_unit(
        program, plan, path, target, units, methods, source_map, refs,
    );
    let mut guard = spool
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    guard.record_unit(program, prepared, classes, methods, source_map, refs);
}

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
    /// The verifier's verdicts of the unit (`docs/VERIFY.md` §8), `None` when the mode is
    /// `Off`.
    pub verify: Option<UnitVerdicts>,
    /// Per-unit Kotlin accounting (`docs/KOTLIN.md` §6.2, §6.3), `None` under `--target java`.
    pub kotlin_unit: Option<KotlinUnitSummary>,
    /// Whether the unit is Java that compiles only as Java 25: a constructor of it prints
    /// a flexible body (JEP 513, `docs/DECOMPILE.md` §8, constructor-prologue row); every
    /// other unit is Java 17.
    pub java25: bool,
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
    /// The Kotlin section (`docs/KOTLIN.md` §6.2, §6.3), written under `--target kotlin`
    /// only, after `stage` and before `verify` and `timings`.
    pub kotlin: Option<KotlinReport>,
    /// The verifier's section (`docs/VERIFY.md` §8), the units' verdicts summed in unit
    /// order; `None` when the mode is `Off`, so a Java run at its default is unchanged.
    pub verify: Option<VerifyReport>,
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
        // Constructors a packer hollowed (`docs/DECOMPILE.md` §11), in none of the tiers;
        // listed only when there is one, so that a report without any is Phase 3's.
        if self.tiers.hollowed > 0 {
            w.num(Some("hollowed"), self.tiers.hollowed);
        }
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
                if let Some(why) = &c.fallback_reason {
                    w.str(Some("reason"), why);
                }
                w.close_object();
            }
        }
        w.close_array();
        w.open_array(Some("fallbacks"));
        for m in methods
            .iter()
            .filter(|m| m.has_code && m.hidden.is_none() && !m.hollowed && m.tier > Tier::Statement)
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
        let java25: Vec<&UnitSummary> = self.units.iter().filter(|u| u.java25).collect();
        if !java25.is_empty() {
            // The units that compile only as Java 25 (flexible constructor bodies,
            // `docs/DECOMPILE.md` §8); listed only when there is one.
            w.open_array(Some("java25"));
            for u in java25 {
                w.str(None, &u.path);
            }
            w.close_array();
        }
        let hollowed: Vec<&&MethodReport> = methods
            .iter()
            .filter(|m| m.hollowed && m.hidden.is_none())
            .collect();
        if !hollowed.is_empty() {
            // The constructors a packer hollowed (`docs/DECOMPILE.md` §11), printed as the
            // packer placeholder; listed only when there is one.
            w.open_array(Some("hollowed"));
            for m in hollowed {
                w.str(None, &m.name);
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
        // The Kotlin section (`docs/KOTLIN.md` §6.2, §6.3), after `stage` and before `verify`
        // and `timings`; absent under `--target java`.
        if let Some(kotlin) = &self.kotlin {
            w.raw(Some("kotlin"), &kotlin.to_json().to_pretty());
        }
        // The verifier's section (`docs/VERIFY.md` §8), after the `kotlin` section and
        // before the timings; absent under `--verify off`.
        if let Some(v) = &self.verify {
            w.raw(Some("verify"), &v.to_json().to_pretty());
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
            .map(|&id| decompile_for_batch(program, plan, id, opts, hooks))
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
    export_with_progress(program, plan, out_dir, opts, hooks, None)
}

/// Like [`export`], with an opt-in progress callback (`docs/DECOMPILE.md` §12). When
/// `progress` is `None`, no progress tracking runs.
pub fn export_with_progress(
    program: &Program<'_>,
    plan: &Plan,
    out_dir: &Path,
    opts: &DecompileOptions,
    hooks: &Hooks<'_>,
    progress: Option<&(dyn Fn(ExportProgress) + Sync)>,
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
    let total_units = plan.unit_ids().count();
    let tracker = progress.map(|cb| ProgressTracker::new(cb, total_units));
    let mut init_errors = Vec::new();
    if let Err(e) = std::fs::create_dir_all(out_dir) {
        init_errors.push((out_dir.to_path_buf(), e.to_string()));
    }
    let mut nav_create_err: Option<String> = None;
    let nav_spool: Option<Mutex<NavSpool>> = if opts.nav {
        match NavSpool::create(program, out_dir) {
            Ok(s) => Some(Mutex::new(s)),
            Err(e) => {
                nav_create_err = Some(e.to_string());
                None
            }
        }
    } else {
        None
    };
    let run = || {
        export_units(
            program,
            plan,
            out_dir,
            opts,
            hooks,
            tracker.as_ref(),
            nav_spool.as_ref(),
        )
    };
    let (units, unit_errors, stopped) = if opts.threads > 0 {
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
    let mut errors = init_errors;
    errors.extend(unit_errors);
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
    if let Some(planned) = kotlin_plan::of(plan) {
        let per_unit: Vec<(UnitId, Option<&KotlinUnitSummary>)> = units
            .iter()
            .map(|u| (u.unit, u.kotlin_unit.as_ref()))
            .collect();
        report.kotlin = Some(KotlinReport::build(program, planned, &per_unit));
    }
    let mode = opts.verify_mode();
    if mode.is_on() {
        let mut v = VerifyReport::new(mode);
        let symbols = program.symbols();
        for u in &units {
            if let Some(verdicts) = &u.verify {
                v.add(verdicts, &|m| symbols.method_descriptor(m));
            }
        }
        report.verify = Some(v);
    }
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
            report.tiers.add_method(m);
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
    if opts.nav && report.stopped.is_none() {
        if let Some(spool) = nav_spool {
            let spool = spool
                .into_inner()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if let Err(e) =
                spool.finish(program, out_dir, opts.target, opts.input_sha256.as_deref())
            {
                errors.push((out_dir.join(NAV_FILE), e.to_string()));
            }
        } else if let Some(msg) = nav_create_err {
            errors.push((out_dir.join(NAV_FILE), msg));
        }
    } else {
        // Ensure any temporary spool file is deleted before report.json and final progress.
        drop(nav_spool);
    }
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
    if let Some(t) = tracker {
        t.finish(report.units.len());
    }
    report
}

/// What [`export_units`] returns: the summaries in unit order, the write errors, and the first
/// unit's failure in unit order.
type Exported = (
    Vec<UnitSummary>,
    Vec<(PathBuf, String)>,
    Option<DecompileError>,
);

/// One unit decompiled and written: its summary and its write errors, or why it stopped.
type UnitResult = Result<(UnitSummary, Vec<(PathBuf, String)>), DecompileError>;

/// Estimates the decompilation cost of unit `id` as the sum of Dalvik code-unit lengths
/// across its classes' methods, used for Longest-Processing-Time-First (LPT) scheduling.
fn unit_weight(program: &Program<'_>, plan: &Plan, id: UnitId) -> usize {
    let Some(up) = plan.unit(id) else {
        return 0;
    };
    let mut weight = 0usize;
    for &cid in up.classes() {
        let Some(def) = program.get_class_by_id(cid) else {
            continue;
        };
        let dex = program.get_dex(def.dex);
        for m in &def.methods {
            let insns = m
                .code
                .and_then(|off| dex?.code(off).ok())
                .map_or(1, |c| c.insns_size() as usize);
            weight = weight.saturating_add(insns.max(1));
        }
    }
    weight
}

/// Computes per-unit bytecode weights for `ids`.
fn unit_weights(program: &Program<'_>, plan: &Plan, ids: &[UnitId]) -> Vec<usize> {
    if ids.len() >= 256 {
        ids.par_iter()
            .map(|&id| unit_weight(program, plan, id))
            .collect()
    } else {
        ids.iter()
            .map(|&id| unit_weight(program, plan, id))
            .collect()
    }
}

/// Executes `f(idx)` for every `idx` in `0..len` in Longest-Processing-Time-First order
/// using a dynamic work-stealing cursor so the heaviest units start immediately at `t = 0`,
/// then re-assembles results in exact `0..len` deterministic index order.
fn par_map_lpt<T: Send>(len: usize, weights: &[usize], f: impl Fn(usize) -> T + Sync) -> Vec<T> {
    if len == 0 {
        return Vec::new();
    }
    if len == 1 {
        return vec![f(0)];
    }
    let mut order: Vec<usize> = (0..len).collect();
    order.sort_unstable_by(|&a, &b| {
        let wa = weights.get(a).copied().unwrap_or(0);
        let wb = weights.get(b).copied().unwrap_or(0);
        wb.cmp(&wa).then_with(|| a.cmp(&b))
    });
    let workers = rayon::current_num_threads().clamp(1, len);
    let cursor = AtomicUsize::new(0);
    let chunks: Vec<Vec<(usize, T)>> = (0..workers)
        .into_par_iter()
        .map(|_| {
            let mut local = Vec::new();
            loop {
                let pos = cursor.fetch_add(1, Ordering::Relaxed);
                let Some(&idx) = order.get(pos) else {
                    break;
                };
                local.push((idx, f(idx)));
            }
            local
        })
        .collect();
    let mut slots: Vec<Option<T>> = (0..len).map(|_| None).collect();
    for chunk in chunks {
        for (idx, val) in chunk {
            if let Some(slot) = slots.get_mut(idx) {
                *slot = Some(val);
            }
        }
    }
    slots.into_iter().flatten().collect()
}

/// Pre-creates every unique parent directory of `paths` under `out_dir` once, skipping
/// directories already seen in `created`. Errors are intentionally deferred to [`write_unit`]
/// so per-unit error reporting remains deterministic and identical.
fn precreate_parent_dirs<'a>(
    out_dir: &Path,
    paths: impl Iterator<Item = &'a str>,
    created: &mut HashSet<String>,
) {
    for path in paths {
        if let Some((parent, _)) = path.rsplit_once('/') {
            if !parent.is_empty() && !created.contains(parent) {
                created.insert(parent.to_owned());
                let _ = std::fs::create_dir_all(out_dir.join(parent));
            }
        }
    }
}

/// Decompiles and writes Java `ids` in LPT order, returning results in `ids` order.
#[allow(clippy::too_many_arguments)]
fn export_java_units(
    program: &Program<'_>,
    plan: &Plan,
    ids: &[UnitId],
    out_dir: &Path,
    opts: &DecompileOptions,
    hooks: &Hooks<'_>,
    tracker: Option<&ProgressTracker<'_>>,
    nav_spool: Option<&Mutex<NavSpool>>,
    fold: bool,
    created_dirs: &mut HashSet<String>,
) -> Vec<UnitResult> {
    let planned: Vec<String> = ids
        .par_iter()
        .map(|&id| unit_path(program, plan, id))
        .collect();
    let paths = assign_paths(ids, &planned, fold);
    precreate_parent_dirs(out_dir, paths.iter().map(String::as_str), created_dirs);
    let weights = unit_weights(program, plan, ids);
    par_map_lpt(ids.len(), &weights, |idx| {
        let Some(&id) = ids.get(idx) else {
            return Ok((
                UnitSummary {
                    unit: UnitId(0),
                    top: ClassId(u32::MAX),
                    path: String::new(),
                    methods: Vec::new(),
                    classes: Vec::new(),
                    budgets_hit: Vec::new(),
                    rounds: FinishRounds::default(),
                    obscured: Vec::new(),
                    verify: None,
                    kotlin_unit: None,
                    java25: false,
                    time: Duration::ZERO,
                },
                Vec::new(),
            ));
        };
        let path = paths.get(idx).map_or("", String::as_str);
        let start = Instant::now();
        let out = decompile_for_export(program, plan, id, opts, hooks)?;
        let mut errs = Vec::new();
        write_unit(
            out_dir,
            path,
            &out.text,
            &out.source_map.to_text(),
            &mut errs,
        );
        if let Some(spool) = nav_spool {
            if !path.is_empty() {
                let class_refs: Vec<&ClassReport> = out.classes.iter().collect();
                let method_refs: Vec<&MethodReport> = out.methods.iter().collect();
                let empty_nav = NavSpans::new();
                let nav_refs = out.nav.as_ref().unwrap_or(&empty_nav);
                spool_nav_unit(
                    spool,
                    program,
                    plan,
                    path.to_owned(),
                    "java",
                    &[id],
                    &class_refs,
                    &method_refs,
                    &out.source_map,
                    nav_refs,
                );
            }
        }
        let summary = UnitSummary {
            unit: id,
            top: out.top,
            path: path.to_owned(),
            methods: out.methods,
            classes: out.classes,
            budgets_hit: out.budgets_hit.into_iter().collect(),
            rounds: out.rounds,
            obscured: out.obscured,
            verify: out.verify,
            kotlin_unit: out.kotlin_unit,
            java25: out.ast.kotlin.is_none() && dexrs_ast::unit_uses_flexible_ctor(&out.ast),
            time: start.elapsed(),
        };
        if let Some(t) = tracker {
            t.unit_done();
        }
        Ok((summary, errs))
    })
}

/// Decompiles and writes every unit; the summaries in unit order, the write errors, and the
/// first failure of a unit (a JVM helper failure of the IR stage's rerun), whose unit is not
/// written.
fn export_units(
    program: &Program<'_>,
    plan: &Plan,
    out_dir: &Path,
    opts: &DecompileOptions,
    hooks: &Hooks<'_>,
    tracker: Option<&ProgressTracker<'_>>,
    nav_spool: Option<&Mutex<NavSpool>>,
) -> Exported {
    if plan.kotlin().is_some() {
        return export_units_kotlin(program, plan, out_dir, opts, hooks, tracker, nav_spool);
    }
    let ids: Vec<UnitId> = plan.unit_ids().collect();
    let mut errors = Vec::new();
    let fold = !case_sensitive(out_dir);
    let mut created_dirs = HashSet::new();
    let results = export_java_units(
        program,
        plan,
        &ids,
        out_dir,
        opts,
        hooks,
        tracker,
        nav_spool,
        fold,
        &mut created_dirs,
    );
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

/// Maximum number of Kotlin units one parallel batch compiles before writing to disk
/// (`export_units_kotlin`), keeping peak memory bounded by unit count rather than group count
/// while assigning paths strictly in deterministic `UnitId` order.
const KOTLIN_UNIT_BATCH: usize = 256;

/// Slim per-unit output retained across a Kotlin export batch: drops `UnitOutput::ast` and
/// avoids duplicating standalone `text`/`source_map` alongside `kotlin_output`.
struct ExportedKotlinUnit {
    /// [`UnitSummary::java25`].
    java25: bool,
    unit: UnitId,
    top: ClassId,
    path: String,
    /// Printed simple name of `top` when the unit is a `FacadeKind::File`, used to inject
    /// `@file:JvmName` whenever the final `.kt` stem (merged group or `$unitN.kt` collision
    /// rename) does not default to this class name under kotlinc.
    facade_simple: Option<String>,
    kotlin_output: Option<KotlinUnitOutput>,
    /// Populated only when `kotlin_output` is `None` (defensive fallback).
    fallback_text: Option<(String, SourceMap, Option<NavSpans>)>,
    methods: Vec<crate::report::MethodReport>,
    classes: Vec<crate::report::ClassReport>,
    budgets_hit: Vec<&'static str>,
    rounds: FinishRounds,
    obscured: Vec<String>,
    verify: Option<dexrs_verify::UnitVerdicts>,
    kotlin_unit: Option<KotlinUnitSummary>,
    time: Duration,
}

impl ExportedKotlinUnit {
    fn from_output(program: &Program<'_>, plan: &Plan, out: UnitOutput, time: Duration) -> Self {
        let facade_simple = kotlin_facade_simple(program, plan, &out);
        let fallback_text =
            out.kotlin_output
                .is_none()
                .then_some((out.text, out.source_map, out.nav));
        // `out.ast` is dropped here (and standalone `text`/`source_map` when `kotlin_output`
        // is present) before collecting across the parallel batch.
        Self {
            java25: out.ast.kotlin.is_none() && dexrs_ast::unit_uses_flexible_ctor(&out.ast),
            unit: out.unit,
            top: out.top,
            path: out.path,
            facade_simple,
            kotlin_output: out.kotlin_output,
            fallback_text,
            methods: out.methods,
            classes: out.classes,
            budgets_hit: out.budgets_hit.into_iter().collect(),
            rounds: out.rounds,
            obscured: out.obscured,
            verify: out.verify,
            kotlin_unit: out.kotlin_unit,
            time,
        }
    }

    fn into_summary(self, path: String) -> UnitSummary {
        UnitSummary {
            unit: self.unit,
            top: self.top,
            path,
            methods: self.methods,
            classes: self.classes,
            budgets_hit: self.budgets_hit,
            rounds: self.rounds,
            obscured: self.obscured,
            verify: self.verify,
            kotlin_unit: self.kotlin_unit,
            java25: self.java25,
            time: self.time,
        }
    }
}

/// One Kotlin file ready to assemble and write after its deterministic path was claimed.
enum KotlinWriteTask {
    Merged {
        path: String,
        outs: Vec<ExportedKotlinUnit>,
    },
    Single {
        path: String,
        out: Box<ExportedKotlinUnit>,
    },
}

/// Summaries and write errors produced by executing one [`KotlinWriteTask`].
type KotlinWriteOutcome = (Vec<UnitSummary>, Vec<(PathBuf, String)>);

impl KotlinWriteTask {
    fn path(&self) -> &str {
        match self {
            Self::Merged { path, .. } | Self::Single { path, .. } => path,
        }
    }
}

/// Export under `--target kotlin` (`docs/KOTLIN.md` §1.3): Java units write `.java` and
/// `.java.map` immediately in parallel; Kotlin units are grouped by [`KotlinPlan::file_group`],
/// decompiled in parallel chunks, assembled (or split when imports or `qualified` conflict)
/// with offset `.kt.map` source maps, and written with deterministic path deduplication.
fn export_units_kotlin(
    program: &Program<'_>,
    plan: &Plan,
    out_dir: &Path,
    opts: &DecompileOptions,
    hooks: &Hooks<'_>,
    tracker: Option<&ProgressTracker<'_>>,
    nav_spool: Option<&Mutex<NavSpool>>,
) -> Exported {
    let ids: Vec<UnitId> = plan.unit_ids().collect();
    let mut errors = Vec::new();
    let fold = !case_sensitive(out_dir);
    let Some(kplan) = plan.kotlin() else {
        return (Vec::new(), errors, None);
    };

    let mut java_ids: Vec<UnitId> = Vec::new();
    let mut groups: BTreeMap<GroupId, Vec<UnitId>> = BTreeMap::new();
    for &id in &ids {
        if kplan.is_kotlin_unit(id) {
            groups.entry(kplan.file_group(id)).or_default().push(id);
        } else {
            java_ids.push(id);
        }
    }

    // 1. Java units: pre-assigned `.java` paths, written immediately in parallel (LPT order).
    let mut by_unit: BTreeMap<UnitId, UnitSummary> = BTreeMap::new();
    let mut stopped: Option<DecompileError> = None;
    let mut created_dirs = HashSet::new();
    if !java_ids.is_empty() {
        let results = export_java_units(
            program,
            plan,
            &java_ids,
            out_dir,
            opts,
            hooks,
            tracker,
            nav_spool,
            fold,
            &mut created_dirs,
        );
        for r in results {
            match r {
                Ok((u, e)) => {
                    by_unit.insert(u.unit, u);
                    errors.extend(e);
                }
                Err(e) => {
                    stopped.get_or_insert(e);
                }
            }
        }
    }

    // 2. Kotlin file groups, in deterministic `GroupId` (least `UnitId`) order, chunked so
    //    peak memory stays small while decompilation, assembly and writes run across threads.
    let group_list: Vec<(GroupId, Vec<UnitId>)> = groups.into_iter().collect();
    let mut taken_kt: BTreeSet<String> = BTreeSet::new();
    let key = |p: &str| if fold { p.to_lowercase() } else { p.to_owned() };
    let mut claim_kt = |planned: &str, id: UnitId| -> String {
        if planned.is_empty() {
            return String::new();
        }
        if taken_kt.insert(key(planned)) {
            return planned.to_owned();
        }
        let stem = planned.strip_suffix(".kt").unwrap_or(planned);
        let base = format!("{stem}$unit{}", id.0);
        let mut candidate = format!("{base}.kt");
        let mut k = 0u32;
        while !taken_kt.insert(key(&candidate)) {
            k = k.saturating_add(1);
            candidate = format!("{base}_{k}.kt");
        }
        candidate
    };

    let mut batch_start = 0usize;
    while batch_start < group_list.len() {
        let mut batch_end = batch_start;
        let mut batch_units = 0usize;
        while let Some((_, members)) = group_list.get(batch_end) {
            let group_len = members.len();
            if batch_end > batch_start && batch_units.saturating_add(group_len) > KOTLIN_UNIT_BATCH
            {
                break;
            }
            batch_units = batch_units.saturating_add(group_len);
            batch_end += 1;
            if batch_units >= KOTLIN_UNIT_BATCH {
                break;
            }
        }
        let chunk = group_list.get(batch_start..batch_end).unwrap_or(&[]);
        batch_start = batch_end;

        let flat: Vec<UnitId> = chunk
            .iter()
            .flat_map(|(_, members)| members.iter().copied())
            .collect();
        let mut chunk_outputs: BTreeMap<UnitId, ExportedKotlinUnit> = BTreeMap::new();
        for sub in flat.chunks(KOTLIN_UNIT_BATCH) {
            let weights = unit_weights(program, plan, sub);
            let compiled: Vec<Result<ExportedKotlinUnit, DecompileError>> =
                par_map_lpt(sub.len(), &weights, |idx| {
                    let Some(&id) = sub.get(idx) else {
                        return Err(DecompileError::Stage("missing unit".into()));
                    };
                    let start = Instant::now();
                    let out = decompile_for_export(program, plan, id, opts, hooks)?;
                    if let Some(t) = tracker {
                        t.unit_done();
                    }
                    Ok(ExportedKotlinUnit::from_output(
                        program,
                        plan,
                        out,
                        start.elapsed(),
                    ))
                });
            for r in compiled {
                match r {
                    Ok(u) => {
                        chunk_outputs.insert(u.unit, u);
                    }
                    Err(e) => {
                        stopped.get_or_insert(e);
                    }
                }
            }
        }

        // Phase 1 (sequential, deterministic `GroupId` / `UnitId` order): claim paths and
        // prepare assembly/write tasks.
        let mut write_tasks: Vec<KotlinWriteTask> = Vec::with_capacity(chunk.len());
        for (_, members) in chunk {
            let mut outs: Vec<ExportedKotlinUnit> = Vec::with_capacity(members.len());
            for &id in members {
                if let Some(entry) = chunk_outputs.remove(&id) {
                    outs.push(entry);
                }
            }
            if outs.is_empty() {
                continue;
            }
            if outs.len() > 1 && can_merge_group(&outs) {
                let has_non_empty = outs.iter().any(|u| {
                    u.kotlin_output
                        .as_ref()
                        .is_some_and(|k| !k.body.trim().is_empty())
                });
                if has_non_empty {
                    let first_id = outs.first().map_or(UnitId(0), |o| o.unit);
                    let planned_path = group_file_path(program, plan, &outs);
                    let path = claim_kt(&planned_path, first_id);
                    write_tasks.push(KotlinWriteTask::Merged { path, outs });
                } else {
                    for out in outs {
                        let unit_id = out.unit;
                        by_unit.insert(unit_id, out.into_summary(String::new()));
                    }
                }
            } else {
                for out in outs {
                    let unit_id = out.unit;
                    let empty = out
                        .kotlin_output
                        .as_ref()
                        .is_some_and(|k| k.body.trim().is_empty());
                    if empty {
                        by_unit.insert(unit_id, out.into_summary(String::new()));
                    } else {
                        let path = claim_kt(&out.path, unit_id);
                        write_tasks.push(KotlinWriteTask::Single {
                            path,
                            out: Box::new(out),
                        });
                    }
                }
            }
        }

        precreate_parent_dirs(
            out_dir,
            write_tasks.iter().map(KotlinWriteTask::path),
            &mut created_dirs,
        );

        // Phase 2 (parallel): assemble Kotlin files, format `.kt.map`, write to disk, and
        // spool nav units.
        let written: Vec<KotlinWriteOutcome> = write_tasks
            .into_par_iter()
            .map(|task| {
                let mut task_errs = Vec::new();
                match task {
                    KotlinWriteTask::Merged { path, outs } => {
                        let stem = crate::kotlin_plan::kt_file_stem(&path);
                        let (text, map, nav) = assemble_group(&outs, stem, opts.nav);
                        write_unit(out_dir, &path, &text, &map.to_text(), &mut task_errs);
                        if let Some(spool) = nav_spool {
                            if !path.is_empty() {
                                let unit_ids: Vec<UnitId> = outs.iter().map(|o| o.unit).collect();
                                let class_refs: Vec<&ClassReport> =
                                    outs.iter().flat_map(|o| o.classes.iter()).collect();
                                let method_refs: Vec<&MethodReport> =
                                    outs.iter().flat_map(|o| o.methods.iter()).collect();
                                let empty_nav = NavSpans::new();
                                let nav_refs = nav.as_ref().unwrap_or(&empty_nav);
                                spool_nav_unit(
                                    spool,
                                    program,
                                    plan,
                                    path.clone(),
                                    "kotlin",
                                    &unit_ids,
                                    &class_refs,
                                    &method_refs,
                                    &map,
                                    nav_refs,
                                );
                            }
                        }
                        let summaries = outs
                            .into_iter()
                            .map(|out| out.into_summary(path.clone()))
                            .collect();
                        (summaries, task_errs)
                    }
                    KotlinWriteTask::Single { path, out } => {
                        let out = *out;
                        let unit_id = out.unit;
                        if out.kotlin_output.is_some() {
                            let stem = crate::kotlin_plan::kt_file_stem(&path);
                            let (text, map, nav) =
                                assemble_group(std::slice::from_ref(&out), stem, opts.nav);
                            write_unit(out_dir, &path, &text, &map.to_text(), &mut task_errs);
                            if let Some(spool) = nav_spool {
                                if !path.is_empty() {
                                    let class_refs: Vec<&ClassReport> =
                                        out.classes.iter().collect();
                                    let method_refs: Vec<&MethodReport> =
                                        out.methods.iter().collect();
                                    let empty_nav = NavSpans::new();
                                    let nav_refs = nav.as_ref().unwrap_or(&empty_nav);
                                    spool_nav_unit(
                                        spool,
                                        program,
                                        plan,
                                        path.clone(),
                                        "kotlin",
                                        &[unit_id],
                                        &class_refs,
                                        &method_refs,
                                        &map,
                                        nav_refs,
                                    );
                                }
                            }
                        } else if let Some((ref text, ref map, ref nav)) = out.fallback_text {
                            write_unit(out_dir, &path, text, &map.to_text(), &mut task_errs);
                            if let Some(spool) = nav_spool {
                                if !path.is_empty() {
                                    let class_refs: Vec<&ClassReport> =
                                        out.classes.iter().collect();
                                    let method_refs: Vec<&MethodReport> =
                                        out.methods.iter().collect();
                                    let empty_nav = NavSpans::new();
                                    let nav_refs = nav.as_ref().unwrap_or(&empty_nav);
                                    spool_nav_unit(
                                        spool,
                                        program,
                                        plan,
                                        path.clone(),
                                        "kotlin",
                                        &[unit_id],
                                        &class_refs,
                                        &method_refs,
                                        map,
                                        nav_refs,
                                    );
                                }
                            }
                        }
                        (vec![out.into_summary(path)], task_errs)
                    }
                }
            })
            .collect();

        // Phase 3 (sequential in deterministic task order): record summaries and write errors.
        for (summaries, task_errs) in written {
            errors.extend(task_errs);
            for summary in summaries {
                by_unit.insert(summary.unit, summary);
            }
        }
    }

    let units = by_unit.into_values().collect();
    (units, errors, stopped)
}

/// Whether the Kotlin units of a multi-unit group can print into one `.kt` file
/// (`docs/KOTLIN.md` §1.3): same package, at most one `@file:JvmName` / file facade, no two
/// imports binding different types to one simple name, and no unit's `qualified` simple name
/// imported by another unit (without that unit itself importing the same path).
#[must_use]
pub fn can_merge_kotlin_group(members: &[KotlinGroupMember<'_>]) -> bool {
    let mut package: Option<&str> = None;
    let mut jvm_name: Option<String> = None;
    let mut imported_by_simple: BTreeMap<String, (&str, BTreeSet<UnitId>)> = BTreeMap::new();
    for m in members {
        let ko = m.output;
        if ko.body.trim().is_empty() {
            continue;
        }
        match package {
            None => package = Some(&ko.package),
            Some(p) if p != ko.package => return false,
            Some(_) => {}
        }
        if let Some(simple) = m.facade_simple {
            let ann = crate::kotlin_plan::file_jvm_name_annotation(simple);
            match &jvm_name {
                None => jvm_name = Some(ann),
                Some(prev) if *prev != ann => return false,
                Some(_) => {}
            }
        }
        for a in &ko.file_annotations {
            if a.starts_with("@file:JvmName(") {
                match &jvm_name {
                    None => jvm_name = Some(a.clone()),
                    Some(prev) if prev != a => return false,
                    Some(_) => {}
                }
            }
        }
        for imp in &ko.imports {
            let simple = import_simple_name(imp);
            if let Some((prev, units)) = imported_by_simple.get_mut(&simple) {
                if *prev != imp.as_str() {
                    return false;
                }
                units.insert(m.unit);
            } else {
                let mut units = BTreeSet::new();
                units.insert(m.unit);
                imported_by_simple.insert(simple, (imp.as_str(), units));
            }
        }
    }
    for m in members {
        let ko = m.output;
        if ko.body.trim().is_empty() {
            continue;
        }
        for q in &ko.qualified {
            if let Some((_, importers)) = imported_by_simple.get(q.as_str()) {
                // Split only when another unit introduces an import of `q` that this unit
                // itself did not already import.
                if !importers.contains(&m.unit) {
                    return false;
                }
            }
        }
    }
    true
}

fn can_merge_group(outs: &[ExportedKotlinUnit]) -> bool {
    let mut members = Vec::with_capacity(outs.len());
    for out in outs {
        let Some(ko) = out.kotlin_output.as_ref() else {
            return false;
        };
        members.push(KotlinGroupMember {
            unit: out.unit,
            output: ko,
            facade_simple: out.facade_simple.as_deref(),
        });
    }
    can_merge_kotlin_group(&members)
}

/// The simple name an import line introduces (the alias after ` as `, else the last segment
/// after `.`), stripped of enclosing backticks so it matches `KotlinOutput::qualified`.
fn import_simple_name(imp: &str) -> String {
    let raw = imp
        .rsplit_once(" as ")
        .map_or_else(|| imp.rsplit('.').next().unwrap_or(imp), |(_, alias)| alias);
    raw.trim()
        .strip_prefix('`')
        .and_then(|s| s.strip_suffix('`'))
        .unwrap_or(raw.trim())
        .to_owned()
}

/// Whether a DEX `SourceFile` string is a safe, bounded single-component `.kt` filename.
fn is_safe_kt_filename(s: &str) -> bool {
    s.len() > 3
        && s.len() <= 200
        && Path::new(s)
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("kt"))
        && !s.contains("..")
        && s.chars().all(|c| {
            !c.is_control()
                && !matches!(
                    c,
                    '\0' | '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|'
                )
                && dexrs_ast::is_printable(c)
        })
}

/// The planned file path of a merged Kotlin group (`docs/KOTLIN.md` §1.3): `<pkg>/<SourceFile>`
/// when the top-level class carries a safe `.kt` `SourceFile`, else the first unit's path.
fn group_file_path(program: &Program<'_>, plan: &Plan, outs: &[ExportedKotlinUnit]) -> String {
    let Some(first) = outs.first() else {
        return String::new();
    };
    let source = program
        .get_class_by_id(first.top)
        .and_then(|d| d.source_file)
        .and_then(|sid| program.symbols().get_string(sid))
        .filter(|s| is_safe_kt_filename(s));
    let Some(file) = source else {
        return first.path.clone();
    };
    let pkg = program
        .get_class_by_id(first.top)
        .map(|d| {
            plan.aliases()
                .class_name(program.symbols(), d.ty)
                .package
                .into_owned()
        })
        .unwrap_or_default();
    if pkg.is_empty() {
        file.to_owned()
    } else {
        format!("{}/{file}", pkg.replace('.', "/"))
    }
}

/// Assembles one or more Kotlin units into a single `.kt` file text, combined `.kt.map`,
/// optional identifier navigation spans (`collect_nav`), and combined local-variable
/// navigation spans (when present on members), injecting `@file:JvmName` when a file
/// facade's class name differs from kotlinc's default for `final_stem`, and offsetting each
/// unit's `body`-relative spans in O(total bytes) (`docs/KOTLIN.md` §1.3).
#[must_use]
pub fn assemble_kotlin_group(
    members: &[KotlinGroupMember<'_>],
    final_stem: &str,
    collect_nav: bool,
) -> AssembledKotlinGroup {
    let collect_local_nav = members.iter().any(|m| m.output.body_local_nav.is_some());
    let parts: Vec<&KotlinGroupMember<'_>> = members
        .iter()
        .filter(|m| !m.output.body.trim().is_empty())
        .collect();
    let Some(&first) = parts.first() else {
        return AssembledKotlinGroup {
            text: String::new(),
            source_map: SourceMap::default(),
            nav: collect_nav.then(NavSpans::new),
            local_nav: collect_local_nav.then(Vec::new),
        };
    };
    let mut annotations: BTreeSet<String> = BTreeSet::new();
    let mut imports: BTreeSet<&str> = BTreeSet::new();
    let mut import_targets: BTreeMap<&str, NavTarget> = BTreeMap::new();
    let package = first.output.package.as_str();
    for m in &parts {
        let k = m.output;
        for a in &k.file_annotations {
            annotations.insert(a.clone());
        }
        if let Some(simple) = m.facade_simple {
            if crate::kotlin_plan::default_facade_class_name(final_stem) != simple {
                annotations.insert(crate::kotlin_plan::file_jvm_name_annotation(simple));
            }
        }
        for i in &k.imports {
            imports.insert(i.as_str());
        }
        if collect_nav {
            for (imp, target) in &k.import_targets {
                import_targets.entry(imp.as_str()).or_insert(*target);
            }
        }
    }
    let mut text = String::new();
    for a in &annotations {
        text.push_str(a);
        text.push('\n');
    }
    if !annotations.is_empty() {
        text.push('\n');
    }
    if !package.is_empty() {
        text.push_str("package ");
        for (i, seg) in package.split('.').enumerate() {
            if i > 0 {
                text.push('.');
            }
            if let Some(esc) = kotlin_name(seg) {
                text.push_str(&esc);
            } else {
                text.push_str("`dexrs$unprintable`");
            }
        }
        text.push_str("\n\n");
    }
    let mut nav = collect_nav.then(NavSpans::new);
    let mut local_nav = collect_local_nav.then(Vec::new);
    let mut utf16_len = if collect_nav {
        text.encode_utf16().count()
    } else {
        0
    };
    for i in &imports {
        let path_start = if collect_nav {
            u32::try_from(utf16_len.saturating_add(7)).unwrap_or(u32::MAX)
        } else {
            0
        };
        text.push_str("import ");
        text.push_str(i);
        text.push('\n');
        if let Some(ref mut nav_spans) = nav {
            if let Some(&target) = import_targets.get(*i) {
                let (rs, re) = kotlin_import_ident_range(i);
                if re > rs {
                    nav_spans.spans.push(NavSpan {
                        start: path_start.saturating_add(rs),
                        end: path_start.saturating_add(re),
                        kind: NavKind::Import,
                        target,
                    });
                }
            }
            utf16_len = utf16_len
                .saturating_add(7)
                .saturating_add(i.encode_utf16().count())
                .saturating_add(1);
        }
    }
    if !imports.is_empty() {
        text.push('\n');
        if collect_nav {
            utf16_len = utf16_len.saturating_add(1);
        }
    }
    if !collect_nav {
        utf16_len = text.encode_utf16().count();
    }
    let mut map = SourceMap::default();
    for (idx, m) in parts.iter().enumerate() {
        let k = m.output;
        if idx > 0 {
            if !text.ends_with('\n') {
                text.push('\n');
                utf16_len = utf16_len.saturating_add(1);
            }
            text.push('\n');
            utf16_len = utf16_len.saturating_add(1);
        }
        let shift = u32::try_from(utf16_len).unwrap_or(u32::MAX);
        text.push_str(&k.body);
        utf16_len = utf16_len.saturating_add(k.body.encode_utf16().count());
        for s in &k.body_source_map.spans {
            let mut shifted = *s;
            shifted.start = shifted.start.saturating_add(shift);
            shifted.end = shifted.end.saturating_add(shift);
            map.spans.push(shifted);
        }
        for s in &k.body_source_map.synthesised {
            let mut shifted = *s;
            shifted.start = shifted.start.saturating_add(shift);
            shifted.end = shifted.end.saturating_add(shift);
            map.synthesised.push(shifted);
        }
        for &(hidden, owner) in &k.body_source_map.absorbed {
            map.absorbed.push((hidden, owner));
        }
        if let (Some(nav_spans), Some(body_nav)) = (nav.as_mut(), k.body_nav.as_ref()) {
            for s in &body_nav.spans {
                nav_spans.spans.push(NavSpan {
                    start: s.start.saturating_add(shift),
                    end: s.end.saturating_add(shift),
                    kind: s.kind,
                    target: s.target,
                });
            }
        }
        if let (Some(lnav), Some(body_lnav)) = (local_nav.as_mut(), k.body_local_nav.as_ref()) {
            for s in body_lnav {
                let mut shifted = *s;
                shifted.start = shifted.start.saturating_add(shift);
                shifted.end = shifted.end.saturating_add(shift);
                lnav.push(shifted);
            }
        }
    }
    map.normalize();
    if let Some(ref mut nav_spans) = nav {
        nav_spans.normalize();
    }
    if let Some(ref mut lnav) = local_nav {
        normalize_local_nav(lnav);
    }
    AssembledKotlinGroup {
        text,
        source_map: map,
        nav,
        local_nav,
    }
}

fn assemble_group(
    outs: &[ExportedKotlinUnit],
    final_stem: &str,
    collect_nav: bool,
) -> (String, SourceMap, Option<NavSpans>) {
    let members: Vec<KotlinGroupMember<'_>> = outs
        .iter()
        .filter_map(|u| {
            let ko = u.kotlin_output.as_ref()?;
            Some(KotlinGroupMember {
                unit: u.unit,
                output: ko,
                facade_simple: u.facade_simple.as_deref(),
            })
        })
        .collect();
    let assembled = assemble_kotlin_group(&members, final_stem, collect_nav);
    (assembled.text, assembled.source_map, assembled.nav)
}

/// Computes the planned `.kt` path for a single Kotlin unit from `plan` without
/// decompiling it, matching `Printer::kt_path`.
fn kt_unit_path(program: &Program<'_>, plan: &Plan, id: UnitId) -> String {
    let Some(def) = plan.unit(id).and_then(|u| program.get_class_by_id(u.top())) else {
        return String::new();
    };
    let cn = plan.aliases().class_name(program.symbols(), def.ty);
    let simple = cn.simple.as_ref();
    let pkg = cn.package.as_ref();
    let is_facade = crate::kotlin_plan::of(plan).is_some_and(|kp| {
        matches!(
            kp.program.metadata(def.id).map(|m| &m.metadata),
            Some(
                dexrs_kotlin::KotlinMetadata::FileFacade(_)
                    | dexrs_kotlin::KotlinMetadata::MultiFileClassPart { .. }
            )
        )
    });
    let stem = if is_facade {
        simple
            .strip_suffix("Kt")
            .filter(|s| !s.is_empty())
            .unwrap_or(simple)
    } else {
        simple
    };
    format_sanitized_path(pkg, stem, ".kt")
}

/// Computes the planned `.kt` path for a multi-unit Kotlin file group from `plan`, matching
/// [`group_file_path`].
fn planned_kotlin_group_path(program: &Program<'_>, plan: &Plan, first: UnitId) -> String {
    let Some(top) = plan.unit(first).map(dexrs_idioms::UnitPlan::top) else {
        return String::new();
    };
    let source = program
        .get_class_by_id(top)
        .and_then(|d| d.source_file)
        .and_then(|sid| program.symbols().get_string(sid))
        .filter(|s| is_safe_kt_filename(s));
    let Some(file) = source else {
        return kt_unit_path(program, plan, first);
    };
    let pkg = program
        .get_class_by_id(top)
        .map(|d| {
            plan.aliases()
                .class_name(program.symbols(), d.ty)
                .package
                .into_owned()
        })
        .unwrap_or_default();
    if pkg.is_empty() {
        file.to_owned()
    } else {
        format!("{}/{file}", pkg.replace('.', "/"))
    }
}

/// Appends `name` sanitized to match `dexrs_ast::print::sanitize_ident`.
fn push_sanitized_path_ident(out: &mut String, name: &str) {
    if name.is_empty() {
        out.push('_');
        return;
    }
    for c in name.chars() {
        if dexrs_ast::is_printable(c) && !matches!(c, '\\' | '/' | ' ') {
            out.push(c);
        } else {
            out.push('_');
        }
    }
}

/// Formats `<pkg>/<stem><ext>` with every path segment sanitized identically to
/// `dexrs_ast::print::sanitize_ident`, in a single allocation.
fn format_sanitized_path(pkg: &str, stem: &str, ext: &str) -> String {
    let mut out = String::with_capacity(
        pkg.len()
            .saturating_add(stem.len())
            .saturating_add(ext.len())
            .saturating_add(2),
    );
    if !pkg.is_empty() {
        for seg in pkg.split('.') {
            push_sanitized_path_ident(&mut out, seg);
            out.push('/');
        }
    }
    push_sanitized_path_ident(&mut out, stem);
    out.push_str(ext);
    out
}

/// The file the printer gives unit `id`: the package path and name of its top-level class,
/// computed directly from `plan.aliases()` to match `dexrs_ast::print_java(&unit, &ctx).path`.
fn unit_path(program: &Program<'_>, plan: &Plan, id: UnitId) -> String {
    let Some(def) = plan.unit(id).and_then(|u| program.get_class_by_id(u.top())) else {
        return String::new();
    };
    let cn = plan.aliases().class_name(program.symbols(), def.ty);
    format_sanitized_path(&cn.package, &cn.simple, ".java")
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
    if std::fs::write(&file, text).is_err() {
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
    }
    let mut map_os = file.into_os_string();
    map_os.push(".map");
    let map_file = PathBuf::from(map_os);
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

    fn fake_kotlin_unit(
        id: u32,
        pkg: &str,
        imports: &[&str],
        qualified: &[&str],
        body: &str,
        span_end: u32,
        facade_simple: Option<&str>,
    ) -> ExportedKotlinUnit {
        let mut map = SourceMap::default();
        if span_end > 0 {
            map.spans.push(dexrs_ast::SourceSpan {
                start: 0,
                end: span_end,
                id: dexrs_ast::SpanId::Class(ClassId(id)),
            });
        }
        ExportedKotlinUnit {
            java25: false,
            unit: UnitId(id),
            top: ClassId(id),
            path: format!("p/C{id}.kt"),
            facade_simple: facade_simple.map(str::to_owned),
            kotlin_output: Some(KotlinUnitOutput {
                file_annotations: Vec::new(),
                package: pkg.to_owned(),
                imports: imports.iter().map(|s| (*s).to_owned()).collect(),
                body: body.to_owned(),
                body_source_map: map,
                qualified: qualified.iter().map(|s| (*s).to_owned()).collect(),
                body_nav: None,
                import_targets: Vec::new(),
                body_local_nav: None,
            }),
            fallback_text: None,
            methods: Vec::new(),
            classes: Vec::new(),
            budgets_hit: Vec::new(),
            rounds: FinishRounds::default(),
            obscured: Vec::new(),
            verify: None,
            kotlin_unit: None,
            time: Duration::ZERO,
        }
    }

    #[test]
    fn kotlin_file_group_merges_and_offsets_source_maps() {
        let a = fake_kotlin_unit(
            0,
            "com.example",
            &["java.io.File"],
            &[],
            "class A // 😀\n",
            7,
            None,
        );
        let b = fake_kotlin_unit(
            1,
            "com.example",
            &["java.util.List"],
            &[],
            "class B\n",
            7,
            None,
        );
        let outs = vec![a, b];
        assert!(can_merge_group(&outs));
        let (text, map, nav) = assemble_group(&outs, "Combined", false);
        assert!(nav.is_none());
        assert!(text.contains("package com.example\n\n"));
        assert!(text.contains("import java.io.File\nimport java.util.List\n\n"));
        assert!(text.ends_with("class A // 😀\n\nclass B\n"));
        assert_eq!(map.spans.len(), 2);
        let a_utf16 = text[..text.find("class A").unwrap()].encode_utf16().count() as u32;
        let b_utf16 = text[..text.find("class B").unwrap()].encode_utf16().count() as u32;
        assert_eq!(map.spans[0].start, a_utf16);
        assert_eq!(map.spans[0].end, a_utf16 + 7);
        assert_eq!(map.spans[1].start, b_utf16);
        assert_eq!(map.spans[1].end, b_utf16 + 7);
    }

    #[test]
    fn kotlin_file_group_splits_on_import_or_qualified_conflict() {
        // Two units importing different types with the same simple name.
        let a = fake_kotlin_unit(0, "p", &["java.util.Date"], &[], "class A\n", 7, None);
        let b = fake_kotlin_unit(1, "p", &["java.sql.Date"], &[], "class B\n", 7, None);
        assert!(!can_merge_group(&[a, b]));
        // One unit printing `List` qualified while another unit imports `java.util.List`.
        let c = fake_kotlin_unit(2, "p", &["java.util.List"], &[], "class C\n", 7, None);
        let d = fake_kotlin_unit(3, "p", &[], &["List"], "class D\n", 7, None);
        assert!(!can_merge_group(&[c, d]));
        // Self-import matching own `qualified` must NOT split the group (docs/KOTLIN.md §1.3).
        let self_imp =
            fake_kotlin_unit(4, "p", &["java.util.List"], &["List"], "class E\n", 7, None);
        let facade = fake_kotlin_unit(5, "p", &[], &[], "fun helper() {}\n", 15, Some("UtilsKt"));
        assert!(can_merge_group(&[self_imp, facade]));
        // Backticked and aliased import simple names.
        assert_eq!(import_simple_name("a.b.`in`"), "in");
        assert_eq!(import_simple_name("a.b.Foo as Bar"), "Bar");
    }

    #[test]
    fn assemble_group_injects_file_jvm_name_for_merged_and_collision_stems() {
        // Merged group `MyFile.kt` containing class A + facade `BarKt` must get @file:JvmName("BarKt").
        let cls = fake_kotlin_unit(0, "p", &[], &[], "class A\n", 7, None);
        let fac = fake_kotlin_unit(1, "p", &[], &[], "fun helper() {}\n", 15, Some("BarKt"));
        let (merged, _, _) = assemble_group(&[cls, fac], "MyFile", false);
        assert!(
            merged.starts_with("@file:JvmName(\"BarKt\")\n\n"),
            "expected @file:JvmName(\"BarKt\") in:\n{merged}"
        );

        // Collision-renamed lone facade `Foo$unit1.kt` for `FooKt` must get @file:JvmName("FooKt").
        let lone = fake_kotlin_unit(2, "p", &[], &[], "fun f() {}\n", 10, Some("FooKt"));
        let (renamed, _, _) = assemble_group(std::slice::from_ref(&lone), "Foo$unit1", false);
        assert!(
            renamed.starts_with("@file:JvmName(\"FooKt\")\n\n"),
            "expected @file:JvmName(\"FooKt\") in:\n{renamed}"
        );

        // Matching lone stem `Foo.kt` for `FooKt` omits @file:JvmName.
        let (normal, _, _) = assemble_group(std::slice::from_ref(&lone), "Foo", false);
        assert!(
            !normal.contains("@file:JvmName"),
            "unexpected @file:JvmName in:\n{normal}"
        );
    }

    #[test]
    fn hostile_source_file_names_are_rejected() {
        assert!(is_safe_kt_filename("Main.kt"));
        assert!(!is_safe_kt_filename("evil\0name.kt"));
        assert!(!is_safe_kt_filename("a\nb.kt"));
        assert!(!is_safe_kt_filename("a:b.kt"));
        assert!(!is_safe_kt_filename("../escape.kt"));
        assert!(!is_safe_kt_filename("a/b.kt"));
        assert!(!is_safe_kt_filename(&format!("{}.kt", "a".repeat(250))));
        assert!(!is_safe_kt_filename(".kt"));
    }

    #[test]
    fn assemble_group_collects_import_and_shifted_body_nav_spans() {
        let mut a = fake_kotlin_unit(
            0,
            "com.example",
            &["java.io.File"],
            &[],
            "class A // 😀\n",
            7,
            None,
        );
        if let Some(ko) = a.kotlin_output.as_mut() {
            ko.import_targets = vec![(
                "java.io.File".to_owned(),
                NavTarget::Type(dexrs_model::TypeId(10)),
            )];
            ko.body_nav = Some(NavSpans {
                spans: vec![NavSpan {
                    start: 6,
                    end: 7,
                    kind: NavKind::DeclClass,
                    target: NavTarget::Class(ClassId(0)),
                }],
            });
        }
        let mut b = fake_kotlin_unit(
            1,
            "com.example",
            &["java.util.List"],
            &[],
            "class B\n",
            7,
            None,
        );
        if let Some(ko) = b.kotlin_output.as_mut() {
            ko.import_targets = vec![(
                "java.util.List".to_owned(),
                NavTarget::Type(dexrs_model::TypeId(11)),
            )];
            ko.body_nav = Some(NavSpans {
                spans: vec![NavSpan {
                    start: 6,
                    end: 7,
                    kind: NavKind::DeclClass,
                    target: NavTarget::Class(ClassId(1)),
                }],
            });
        }
        let (text, _, nav) = assemble_group(&[a, b], "Combined", true);
        let nav = nav.expect("nav spans");
        let utf16: Vec<u16> = text.encode_utf16().collect();
        let slice = |s: u32, e: u32| String::from_utf16(&utf16[s as usize..e as usize]).unwrap();
        let items: Vec<(String, NavKind, NavTarget)> = nav
            .spans
            .iter()
            .map(|sp| (slice(sp.start, sp.end), sp.kind, sp.target))
            .collect();
        assert_eq!(
            items,
            vec![
                (
                    "File".to_owned(),
                    NavKind::Import,
                    NavTarget::Type(dexrs_model::TypeId(10))
                ),
                (
                    "List".to_owned(),
                    NavKind::Import,
                    NavTarget::Type(dexrs_model::TypeId(11))
                ),
                (
                    "A".to_owned(),
                    NavKind::DeclClass,
                    NavTarget::Class(ClassId(0))
                ),
                (
                    "B".to_owned(),
                    NavKind::DeclClass,
                    NavTarget::Class(ClassId(1))
                ),
            ]
        );
    }

    #[test]
    fn export_progress_json_line_parses() {
        let p = ExportProgress::new("export", 3, 10);
        let line = p.to_json_line();
        assert_eq!(line, "{\"phase\":\"export\",\"done\":3,\"total\":10}");
        let v = dexrs_json::JsonValue::parse(&line).unwrap();
        assert_eq!(
            v.get("phase")
                .and_then(dexrs_json::JsonValue::as_string)
                .as_deref(),
            Some("export")
        );
        assert_eq!(
            v.get("done").and_then(dexrs_json::JsonValue::as_i64),
            Some(3)
        );
        assert_eq!(
            v.get("total").and_then(dexrs_json::JsonValue::as_i64),
            Some(10)
        );
    }

    #[test]
    fn direct_unit_path_matches_print_java_across_fixtures() {
        use dexrs_ast::{ClassAst, PrintContext, UnitAst, print_java};
        use dexrs_container::Artifact;
        use dexrs_model::Role;

        let framework = crate::embedded_framework().unwrap();
        let opts = DecompileOptions::default();
        let hooks = Hooks::none();
        let mut units_checked = 0usize;

        for fx in dexrs_testkit::fixtures() {
            let name = fx.path.file_name().unwrap().to_string_lossy().into_owned();
            let path = dexrs_testkit::fixtures_dir().join(&name);
            let artifact = Artifact::open(&path).unwrap();
            let entries = artifact.dex_entries().unwrap();
            let mut program = Program::new();
            program.set_framework(&framework).unwrap();
            for e in &entries {
                let dex = e.open().unwrap();
                program
                    .add_dex_with(&e.to_string(), dex, Role::Primary, e.is_art_loadable())
                    .unwrap();
            }
            program.finish().unwrap();
            let plan = crate::plan(&program, &opts, &hooks);
            for id in plan.unit_ids() {
                let fast = unit_path(&program, &plan, id);
                let slow = match plan.unit(id).and_then(|u| program.get_class_by_id(u.top())) {
                    Some(def) => {
                        let unit =
                            UnitAst::new(def.id, vec![ClassAst::new(def.id, def.ty, def.access)]);
                        let ctx = PrintContext {
                            symbols: program.symbols(),
                            aliases: plan.aliases(),
                            env: plan.env(),
                            options: &opts.print,
                        };
                        print_java(&unit, &ctx).path
                    }
                    None => String::new(),
                };
                assert_eq!(fast, slow, "unit_path mismatch on {name} unit {id:?}");
                units_checked += 1;
            }
        }
        assert!(units_checked > 0, "expected units across fixtures");
    }

    #[test]
    fn par_map_lpt_preserves_index_order() {
        let weights = [5, 100, 1, 50, 100, 0, 42, 7, 999, 12];
        let out = par_map_lpt(weights.len(), &weights, |i| (i, weights[i] * 2));
        let expected: Vec<(usize, usize)> = weights
            .iter()
            .enumerate()
            .map(|(i, &w)| (i, w * 2))
            .collect();
        assert_eq!(out, expected);
        assert!(par_map_lpt::<usize>(0, &[], |i| i).is_empty());
        assert_eq!(par_map_lpt(1, &[42], |i| i + 10), vec![10]);
    }
}
