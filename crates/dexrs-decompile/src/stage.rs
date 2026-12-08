//! The IR stage in the plan (`docs/PLUGINS.md` §3.2-§3.3, `docs/DEOBF.md` §1): the plan's
//! record of the run's hooks, [`StageRun`] (the plan's [`StagePlan`]), [`ir_of`] (the one IR
//! source every consumer of `docs/DEOBF.md` §1.2 reads) and [`stage_records`].
//!
//! When an IR stage is enabled, the plan computes the stage's whole-program facts (`scan`
//! over every class in parallel, each on its own [`Budgets::deobf_plan`], then `merge` once
//! on another), then runs the stage over every method with code in parallel, each on its own
//! lift budget and a stage budget that grows with its size from [`Budgets::deobf`] up to a cap
//! ([`Budgets::deobf_for`]), and merges the outcomes in `MethodId` order. A
//! `Cleaned` IR that fails `verify_with` counts as `Refused { reason: "verify" }`, its fold
//! records dropped. The plan keeps, per method, its outcome, its record, its notes (rendered
//! by `IrStage::notes` for a cleaned method) and, up to
//! [`DecompileOptions::keep_stage_irs`] (0 for all), the cleaned IR; a consumer of a cleaned
//! method whose IR was not kept runs the stage again with the run's hooks, on the lift and
//! stage budgets the plan ran it on (whatever budgets the consumer's options hold), which
//! gives the same IR (debug builds compare the SHA-256 of its canonical print). A JVM helper
//! failure (`Fatal`) stops the stage after the chunk of methods that met it.
//!
//! The plan also records the run's hooks in plain types ([`HooksRecord`]): the enabled
//! plugins with their versions, the plugins' options, the registered pipelines with their
//! versions, the JVM helper's identity or absence, and whether an IR stage ran. The record
//! lives in the [`StageRun`] the plan holds whenever any of these is present, also when no IR
//! stage ran (its stage results are then empty: no method is cleaned); with
//! [`Hooks::none`] and no plugin option the plan holds none, as in Phase 3.
//!
//! [`Budgets::deobf_plan`]: crate::Budgets::deobf_plan
//! [`Budgets::deobf`]: crate::Budgets::deobf
//! [`Budgets::deobf_for`]: crate::Budgets::deobf_for

use std::any::Any;
use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::sync::OnceLock;

use dexrs_idioms::{DeclRefs, Plan, RefKey, StagePlan};
use dexrs_ir::{ConstValue, Fuel, InvokeTarget, MethodIr, Op};
use dexrs_model::{
    ClassDef, ClassId, HandleTarget, MethodHandleId, MethodId, Program, ProgramValue, ProtoId,
    TypeId,
};
use dexrs_plugin::{
    ClassScan, Hooks, IrStage, JdkFailure, MethodDeobf, MethodOutcome, StageCx, StageFacts,
    StageMethod, StageOutcome, StageReport,
};
use rayon::prelude::*;

use crate::error::DecompileError;
use crate::options::DecompileOptions;

/// How many methods the plan runs the stage over at once: the cleaned IRs of one chunk are
/// all held until the chunk is merged, so this bounds the memory of IRs the plan does not
/// keep.
const CHUNK: usize = 2048;

/// Why a method has no IR: the lift error or the exhausted lift budget, as the driver
/// reports it as a fallback reason (`lift: <kind>`, `budget`; `docs/PLUGINS.md` §3.3), or
/// [`HOOKS_MISMATCH`](Self::HOOKS_MISMATCH) from [`ir_of`] for a method whose cleaned IR only
/// the plan's own hooks can recompute. It is a method's fallback reason, never a unit error.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct LiftFailure {
    reason: String,
    rejected: bool,
}

impl LiftFailure {
    /// The reason [`ir_of`] gives a method the IR stage cleaned, whose cleaned IR the plan
    /// did not keep, when it is asked with hooks or options other than the plan's
    /// ([`HooksRecord`]): the stage that could run again is not the plan's, and the lifted IR
    /// would be the wrong answer.
    pub const HOOKS_MISMATCH: &'static str = "stage: hooks mismatch";

    /// The fallback reason: `budget`, `lift: <kind>`, or
    /// [`HOOKS_MISMATCH`](Self::HOOKS_MISMATCH).
    #[must_use]
    pub fn reason(&self) -> &str {
        &self.reason
    }

    /// Whether ART's verifier rejects the code for the same reason
    /// ([`dexrs_lift::Error::verifier_rejects`]).
    #[must_use]
    pub const fn verifier_rejects(&self) -> bool {
        self.rejected
    }

    /// The failure of lifting with `dexrs_lift`.
    pub(crate) fn of(e: &dexrs_lift::Error) -> Self {
        let reason = if e.kind() == "budget" {
            "budget".to_owned()
        } else {
            format!("lift: {}", e.kind())
        };
        Self {
            reason,
            rejected: e.verifier_rejects(),
        }
    }
}

impl fmt::Display for LiftFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.reason)
    }
}

impl std::error::Error for LiftFailure {}

/// What the plan records of a run's hooks, in plain types (`docs/PLUGINS.md` §3.2): what
/// [`decompile_unit`](crate::decompile_unit()), [`decompile_units`](crate::decompile_units())
/// and [`export`](crate::export()) compare their hooks and options with, and what
/// `report.json` lists.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct HooksRecord {
    /// The enabled plugins' ids, in id order (from the options).
    pub enabled: Vec<Box<str>>,
    /// The id and version of each plugin that offered hooks (`Hooks::plugins`), in id order.
    pub plugins: Vec<(Box<str>, Box<str>)>,
    /// The plugins' options as (`<plugin>.<option>`, value text) pairs, in key order.
    pub options: Vec<(Box<str>, String)>,
    /// The registered replacement pipelines, (name, version), in registration order.
    pub pipelines: Vec<(Box<str>, Box<str>)>,
    /// The JVM helper's identity, (vendor, version), `None` without a helper.
    pub jdk: Option<(Box<str>, Box<str>)>,
    /// Whether an IR stage ran.
    pub stage: bool,
}

impl HooksRecord {
    /// The record of `hooks` with options `opts`.
    #[must_use]
    pub fn of(opts: &DecompileOptions, hooks: &Hooks<'_>) -> Self {
        Self {
            enabled: opts.plugins.enabled().map(Into::into).collect(),
            plugins: hooks
                .plugins
                .iter()
                .map(|(id, v)| ((*id).into(), (*v).into()))
                .collect(),
            options: opts.plugins.pairs().map(|(k, v)| (k.into(), v)).collect(),
            pipelines: hooks
                .pipelines
                .map(|p| {
                    p.pipelines()
                        .iter()
                        .map(|s| (s.name.clone(), s.version.clone()))
                        .collect()
                })
                .unwrap_or_default(),
            jdk: hooks
                .jdk
                .map(|j| (j.identity().vendor.clone(), j.identity().version.clone())),
            stage: hooks.stage.is_some(),
        }
    }

    /// Whether the record is that of [`Hooks::none`] without plugin options: the Phase 3
    /// pipeline, for which the plan records nothing.
    #[must_use]
    pub fn is_none(&self) -> bool {
        self.enabled.is_empty()
            && self.plugins.is_empty()
            && self.options.is_empty()
            && self.pipelines.is_empty()
            && self.jdk.is_none()
            && !self.stage
    }
}

/// One method the stage ran on, as the plan keeps it.
struct Entry {
    outcome: MethodOutcome,
    record: MethodDeobf,
    /// The comment lines `IrStage::notes` rendered for a cleaned method.
    notes: Box<[Box<str>]>,
    /// In debug builds, the SHA-256 of the cleaned IR's canonical print (`ir::print`,
    /// `docs/DEOBF.md` §1.3), which a recomputation must reproduce.
    #[cfg(debug_assertions)]
    digest: Option<[u8; 32]>,
}

/// The IR stage's results in the plan.
struct Results {
    facts: Box<dyn StageFacts>,
    /// The lift budget the stage's methods were lifted on, which every rerun lifts on too.
    lift: u64,
    /// The plan's [`Budgets::deobf`], from which each method's stage budget is computed
    /// ([`Budgets::deobf_for`]), on every rerun too: a rerun under the caller's budgets could
    /// end otherwise.
    ///
    /// [`Budgets::deobf`]: crate::Budgets::deobf
    /// [`Budgets::deobf_for`]: crate::Budgets::deobf_for
    deobf: u64,
    methods: BTreeMap<MethodId, Entry>,
    kept: BTreeMap<MethodId, MethodIr>,
    report: StageReport,
    /// The strings the cleaned IRs load as `Text` constants (loaded strings of
    /// `docs/PLUGINS.md` §6.2), as UTF-16 code units.
    texts: BTreeSet<Box<[u16]>>,
    /// Every cleaned IR that failed `verify_with`, with what it found (`docs/DEOBF.md`
    /// §1.1), in method order.
    verify_failures: Vec<(MethodId, String)>,
}

/// The plan's view of the run's hooks and of the IR stage's results (`docs/PLUGINS.md`
/// §3.3): `dexrs-decompile`'s implementation of [`StagePlan`], which [`plan`](crate::plan())
/// gives the plan whenever the run has plugins or hooks to record ([`HooksRecord`]). It owns
/// the stage's facts, the methods' outcomes, records and notes, the kept cleaned IRs and the
/// stage's `StageReport`, and holds no hook object.
pub struct StageRun {
    hooks: HooksRecord,
    results: Option<Results>,
    added: DeclRefs,
    fatal: OnceLock<Box<str>>,
}

impl fmt::Debug for StageRun {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut d = f.debug_struct("StageRun");
        d.field("hooks", &self.hooks);
        if let Some(r) = &self.results {
            d.field("methods", &r.methods.len())
                .field(
                    "cleaned",
                    &r.methods.values().filter(|e| is_cleaned(e)).count(),
                )
                .field("kept", &r.kept.len());
        }
        d.field("fatal", &self.fatal.get()).finish_non_exhaustive()
    }
}

fn is_cleaned(e: &Entry) -> bool {
    e.outcome == MethodOutcome::Cleaned
}

impl StagePlan for StageRun {
    fn kept_ir(&self, m: MethodId) -> Option<&MethodIr> {
        self.results.as_ref()?.kept.get(&m)
    }

    fn cleaned(&self, m: MethodId) -> bool {
        self.entry(m).is_some_and(is_cleaned)
    }

    fn notes(&self, m: MethodId) -> &[Box<str>] {
        self.entry(m).map_or(&[], |e| &e.notes)
    }

    fn added_refs(&self) -> &DeclRefs {
        &self.added
    }

    fn fatal(&self) -> Option<&str> {
        self.fatal.get().map(|m| &**m)
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

impl StageRun {
    /// The run of `plan`, when the plan holds one.
    #[must_use]
    pub fn of(plan: &Plan) -> Option<&Self> {
        plan.stage()?.as_any().downcast_ref::<Self>()
    }

    /// What the plan recorded of the run's hooks.
    #[must_use]
    pub const fn hooks(&self) -> &HooksRecord {
        &self.hooks
    }

    /// Whether an IR stage ran.
    #[must_use]
    pub const fn ran(&self) -> bool {
        self.results.is_some()
    }

    /// The stage's section of `report.json` (`docs/DEOBF.md` §12.3), `None` when no IR stage
    /// ran.
    #[must_use]
    pub fn report(&self) -> Option<&StageReport> {
        self.results.as_ref().map(|r| &r.report)
    }

    /// The stage's outcome for method `m` (`MethodReport::deobf`), `None` when the stage did
    /// not run on it.
    #[must_use]
    pub fn outcome(&self, m: MethodId) -> Option<MethodOutcome> {
        self.entry(m).map(|e| e.outcome)
    }

    /// The record of method `m`, when the stage ran on it.
    #[must_use]
    pub fn record(&self, m: MethodId) -> Option<&MethodDeobf> {
        self.entry(m).map(|e| &e.record)
    }

    /// Whether `units` is a string some cleaned IR loads as a `Text` constant
    /// (`docs/PLUGINS.md` §6.2).
    #[must_use]
    pub fn loads_text(&self, units: &[u16]) -> bool {
        self.results
            .as_ref()
            .is_some_and(|r| r.texts.contains(units))
    }

    /// Whether some cleaned IR loads a `Text` constant, so that [`loads_text`](Self::loads_text)
    /// can answer yes.
    #[must_use]
    pub fn has_texts(&self) -> bool {
        self.results.as_ref().is_some_and(|r| !r.texts.is_empty())
    }

    /// Every cleaned IR that failed `verify_with` (`docs/DEOBF.md` §1.1, §1.3), with its
    /// method and what the check found, in method order, in debug and release builds alike;
    /// each such method keeps its lifted IR with the outcome `verify`.
    pub fn verify_failures(&self) -> impl Iterator<Item = (MethodId, &str)> {
        let list: &[(MethodId, String)] = self
            .results
            .as_ref()
            .map_or(&[], |r| r.verify_failures.as_slice());
        list.iter().map(|(m, s)| (*m, s.as_str()))
    }

    /// Records `failure` as the run's fatal error when it has none (a `JdkFailure` that a
    /// consumer of `ir_of` met while the plan was computed).
    pub(crate) fn note_fatal(&self, failure: &JdkFailure) {
        let _ = self.fatal.set(failure.to_string().into());
    }

    fn entry(&self, m: MethodId) -> Option<&Entry> {
        self.results.as_ref()?.methods.get(&m)
    }

    /// The record of a run with hooks `hooks` and no IR stage.
    pub(crate) fn without_stage(hooks: HooksRecord) -> Self {
        Self {
            hooks,
            results: None,
            added: DeclRefs::new(),
            fatal: OnceLock::new(),
        }
    }

    /// The cleaned IR of method `m`, when the stage cleaned it: the kept IR, or the stage run
    /// again over the facts with `hooks`, on the lift and stage budgets the plan ran it on
    /// whatever `opts.budgets` says. `None` when the stage did not clean it (or, for a
    /// recomputation, when `hooks` has no stage or the stage does not clean it again, which
    /// a matching plan and a pure stage rule out); `Some(Err)` when the stage's rerun met a
    /// JVM helper failure.
    pub(crate) fn cleaned_ir(
        &self,
        program: &Program<'_>,
        opts: &DecompileOptions,
        hooks: &Hooks<'_>,
        m: MethodId,
    ) -> Option<Result<Cow<'_, MethodIr>, JdkFailure>> {
        let results = self.results.as_ref()?;
        let entry = results.methods.get(&m).filter(|e| is_cleaned(e))?;
        if let Some(ir) = results.kept.get(&m) {
            return Some(Ok(Cow::Borrowed(ir)));
        }
        let stage = hooks.stage?;
        let lifted = dexrs_lift::lift_method(program, m, &mut Fuel::new(results.lift)).ok()?;
        let lift = lifter(program, results.lift);
        let cx = stage_cx(opts, hooks, &lift);
        match clean(program, stage, &*results.facts, &lifted, &cx, results.deobf) {
            Cleaned::Ir(ir, _, _) => {
                let ir = *ir;
                #[cfg(debug_assertions)]
                debug_assert_eq!(
                    entry.digest,
                    Some(digest(program, &ir)),
                    "the IR stage is not pure: method {} cleaned to another IR on its rerun",
                    program.symbols().method_descriptor(m)
                );
                let _ = entry;
                Some(Ok(Cow::Owned(ir)))
            }
            Cleaned::Fatal(f) => Some(Err(f)),
            Cleaned::Other(..) => {
                debug_assert!(
                    false,
                    "the IR stage is not pure: method {} was cleaned and is not on its rerun",
                    program.symbols().method_descriptor(m)
                );
                None
            }
        }
    }

    /// Runs `stage` over `program` (`docs/DEOBF.md` §1.3, steps 2 and 3): the facts, then
    /// every method with code, in parallel, merged in `MethodId` order; then the stage's
    /// report. The references the cleaned IRs add (§1.4) are returned in the run's
    /// [`added_refs`](StagePlan::added_refs).
    pub(crate) fn compute(
        program: &Program<'_>,
        opts: &DecompileOptions,
        hooks: &Hooks<'_>,
        stage: &dyn IrStage,
    ) -> Self {
        let lift = lifter(program, opts.budgets.lift);
        let cx = stage_cx(opts, hooks, &lift);
        let budget = opts.budgets.deobf_plan;
        // Step 2: the facts.
        let classes: Vec<ClassId> = program.classes().map(|c| c.id).collect();
        let scans: Vec<ClassScan> = classes
            .par_iter()
            .map(|&c| stage.scan(program, c, &cx, &mut Fuel::new(budget)))
            .collect();
        let facts = stage.merge(program, scans, &cx, &mut Fuel::new(budget));
        // Step 3: every method with code, in chunks merged in method order.
        let methods = methods_with_code(program);
        let (lift_budget, deobf_budget) = (opts.budgets.lift, opts.budgets.deobf);
        let mut results = Results {
            facts,
            lift: lift_budget,
            deobf: deobf_budget,
            methods: BTreeMap::new(),
            kept: BTreeMap::new(),
            report: StageReport::new(),
            texts: BTreeSet::new(),
            verify_failures: Vec::new(),
        };
        let mut added = DeclRefs::new();
        let fatal: OnceLock<Box<str>> = OnceLock::new();
        let keep = opts.keep_stage_irs;
        for chunk in methods.chunks(CHUNK) {
            let facts = &*results.facts;
            let done: Vec<Option<(MethodId, Cleaned)>> = chunk
                .par_iter()
                .map(|&m| {
                    let mut fuel = Fuel::new(lift_budget);
                    let lifted = dexrs_lift::lift_method(program, m, &mut fuel).ok()?;
                    let out = clean(program, stage, facts, &lifted, &cx, deobf_budget);
                    Some((m, with_refs(program, &lifted, out)))
                })
                .collect();
            for (m, out) in done.into_iter().flatten() {
                match out {
                    Cleaned::Fatal(f) => {
                        let _ = fatal.set(f.to_string().into());
                    }
                    Cleaned::Other(outcome, record, verify) => {
                        if let Some(v) = verify {
                            results.verify_failures.push((m, v));
                        }
                        results.methods.insert(
                            m,
                            Entry {
                                outcome,
                                record,
                                notes: Box::new([]),
                                #[cfg(debug_assertions)]
                                digest: None,
                            },
                        );
                    }
                    Cleaned::Ir(ir, record, refs) => {
                        let ir = *ir;
                        let class = program
                            .symbols()
                            .get_method(m)
                            .and_then(|x| program.class_id(x.class));
                        if let Some(class) = class {
                            for k in refs {
                                added.add(k, class);
                            }
                        }
                        results.texts.extend(texts_of(&ir));
                        let notes = stage.notes(&record, &opts.plugins).into_boxed_slice();
                        #[cfg(debug_assertions)]
                        let print_digest = Some(digest(program, &ir));
                        results.methods.insert(
                            m,
                            Entry {
                                outcome: MethodOutcome::Cleaned,
                                record,
                                notes,
                                #[cfg(debug_assertions)]
                                digest: print_digest,
                            },
                        );
                        if keep == 0 || results.kept.len() < keep {
                            results.kept.insert(m, ir);
                        }
                    }
                }
            }
            // A fatal failure stops the run: the export and every unit refuse the plan, so
            // the stage cleans nothing more. The chunks run in method order, so the failure
            // kept is the first in `MethodId` order whichever thread met it.
            if fatal.get().is_some() {
                break;
            }
        }
        added.finish();
        let listed: Vec<(MethodId, StageMethod<'_>)> = results
            .methods
            .iter()
            .map(|(&m, e)| {
                (
                    m,
                    StageMethod {
                        outcome: e.outcome,
                        record: &e.record,
                    },
                )
            })
            .collect();
        let report = stage.report(program, &*results.facts, &listed, &cx);
        drop(listed);
        results.report = report;
        Self {
            hooks: HooksRecord::of(opts, hooks),
            results: Some(results),
            added,
            fatal,
        }
    }
}

/// The outcome of one method, normalised for the plan.
enum Cleaned {
    /// A cleaned IR that passes `verify_with`, its record, and the references it makes that
    /// the lifted IR does not (filled by [`with_refs`]).
    Ir(Box<MethodIr>, MethodDeobf, Vec<RefKey>),
    /// The method keeps its lifted IR: its outcome, its record, and (for a cleaned IR that
    /// failed `verify_with`) what the check found.
    Other(MethodOutcome, MethodDeobf, Option<String>),
    /// A JVM helper infrastructure failure.
    Fatal(JdkFailure),
}

/// Runs the stage on `lifted` on its per-method budget, computed from the plan's
/// [`Budgets::deobf`](crate::Budgets::deobf) `deobf` and the size of `lifted` (its instructions
/// and blocks, [`Budgets::deobf_for`](crate::Budgets::deobf_for), `docs/DEOBF.md` §1.5): a
/// `Cleaned` IR that fails `verify_with` becomes `Refused { reason: "verify" }` without its
/// fold records (`docs/DEOBF.md` §1.1).
fn clean(
    program: &Program<'_>,
    stage: &dyn IrStage,
    facts: &dyn StageFacts,
    lifted: &MethodIr,
    cx: &StageCx<'_>,
    deobf: u64,
) -> Cleaned {
    let budgets = crate::Budgets {
        deobf,
        ..crate::Budgets::DEFAULT
    };
    let size = lifted.insts.len().saturating_add(lifted.blocks.len());
    let mut fuel = Fuel::new(budgets.deobf_for(size));
    match stage.clean(program, facts, lifted, cx, &mut fuel) {
        StageOutcome::Cleaned { ir, record } => {
            match dexrs_ir::verify_with(&ir, program.symbols()) {
                Ok(()) => Cleaned::Ir(Box::new(ir), record, Vec::new()),
                Err(e) => {
                    let mut record = record.without_folds();
                    record.refuse("verify");
                    Cleaned::Other(
                        MethodOutcome::Refused("verify"),
                        record,
                        Some(format!(
                            "{}: {e}",
                            program.symbols().method_descriptor(lifted.method)
                        )),
                    )
                }
            }
        }
        StageOutcome::Unchanged { record } => {
            Cleaned::Other(MethodOutcome::Unchanged, record, None)
        }
        StageOutcome::Refused { reason, record } => {
            Cleaned::Other(MethodOutcome::Refused(reason), record.without_folds(), None)
        }
        StageOutcome::Fatal(f) => Cleaned::Fatal(f),
    }
}

/// `out` with the references its cleaned IR makes that `lifted` does not
/// (`docs/DEOBF.md` §1.4).
fn with_refs(program: &Program<'_>, lifted: &MethodIr, out: Cleaned) -> Cleaned {
    match out {
        Cleaned::Ir(ir, record, _) => {
            let before = refs_of(program, lifted);
            let refs = refs_of(program, &ir)
                .into_iter()
                .filter(|k| !before.contains(k))
                .collect();
            Cleaned::Ir(ir, record, refs)
        }
        other => other,
    }
}

/// The references the instructions of `ir` make, as the plan's keys: a call or field access
/// under its member's key and under the key of the member's class, a type under the key of
/// the class it names (`docs/DEOBF.md` §1.4). A method handle (`const-method-handle`, the
/// bootstrap handle of an `invoke-custom` and every handle among its arguments, arrays
/// included) refers to its member as a call or field access does, which is what
/// [`referring_classes`](dexrs_idioms::referring_classes) counts for lifted code; a method
/// type (`const-method-type`, and the method types among a call site's arguments) and a
/// class literal among a call site's arguments refer to the classes they name.
pub(crate) fn refs_of(program: &Program<'_>, ir: &MethodIr) -> BTreeSet<RefKey> {
    let s = program.symbols();
    let mut out = BTreeSet::new();
    let class = |t: TypeId, out: &mut BTreeSet<RefKey>| {
        if let Some(c) = crate::plan::refs::class_of(program, t) {
            out.insert(RefKey::Class(c));
        }
    };
    let proto = |p: ProtoId, out: &mut BTreeSet<RefKey>| {
        if let Some(x) = s.get_proto(p) {
            class(x.ret, out);
            for &t in &x.params {
                class(t, out);
            }
        }
    };
    let handle = |h: MethodHandleId, out: &mut BTreeSet<RefKey>| {
        match program.method_handle(h).map(|x| x.target) {
            Ok(HandleTarget::Method(m)) => {
                out.insert(RefKey::Method(m));
                if let Some(x) = s.get_method(m) {
                    class(x.class, out);
                }
            }
            Ok(HandleTarget::Field(f)) => {
                out.insert(RefKey::Field(f));
                if let Some(x) = s.get_field(f) {
                    class(x.class, out);
                }
            }
            // A handle that does not decode names nothing (the index has no key for it).
            Err(_) => {}
        }
    };
    for b in ir.block_ids() {
        for (_, inst) in ir.insts_of(b) {
            match inst.op {
                Op::Invoke { target, .. } => match target {
                    InvokeTarget::Method(m) | InvokeTarget::Polymorphic { method: m, .. } => {
                        out.insert(RefKey::Method(m));
                        if let Some(x) = s.get_method(m) {
                            class(x.class, &mut out);
                        }
                    }
                    InvokeTarget::Extern(x) => {
                        if let Some(e) = ir.extern_method(x) {
                            class(e.class, &mut out);
                        }
                    }
                    InvokeTarget::CallSite(cs) => {
                        // A call site that does not decode names nothing.
                        if let Ok(site) = program.call_site(cs) {
                            handle(site.bootstrap, &mut out);
                            // The arguments, arrays walked with an explicit stack: they are
                            // decoded already, so the walk is bounded by their size.
                            let mut stack: Vec<&ProgramValue> = site.args.iter().collect();
                            while let Some(v) = stack.pop() {
                                match v {
                                    ProgramValue::MethodHandle(h) => handle(*h, &mut out),
                                    ProgramValue::MethodType(p) => proto(*p, &mut out),
                                    ProgramValue::Type(t) => class(*t, &mut out),
                                    ProgramValue::Array(items) => stack.extend(items.iter()),
                                    _ => {}
                                }
                            }
                        }
                    }
                },
                Op::InstanceGet { field, .. }
                | Op::InstancePut { field, .. }
                | Op::StaticGet {
                    field: dexrs_ir::FieldTarget::Field(field),
                    ..
                }
                | Op::StaticPut { field, .. } => {
                    out.insert(RefKey::Field(field));
                    if let Some(x) = s.get_field(field) {
                        class(x.class, &mut out);
                    }
                }
                Op::StaticGet {
                    field: dexrs_ir::FieldTarget::Extern(x),
                    ..
                } => {
                    if let Some(e) = ir.extern_field(x) {
                        class(e.class, &mut out);
                    }
                }
                Op::InstanceOf { ty, .. }
                | Op::CheckCast { ty, .. }
                | Op::NewInstance { ty, .. }
                | Op::NewArray { ty, .. }
                | Op::FilledNewArray { ty, .. }
                | Op::Const {
                    value: ConstValue::Class(ty),
                    ..
                } => class(ty, &mut out),
                Op::Const {
                    value: ConstValue::MethodHandle(h),
                    ..
                } => handle(h, &mut out),
                Op::Const {
                    value: ConstValue::MethodType(p),
                    ..
                } => proto(p, &mut out),
                _ => {}
            }
        }
    }
    out
}

/// The texts the `Text` constants of `ir` load.
fn texts_of(ir: &MethodIr) -> Vec<Box<[u16]>> {
    let mut out = Vec::new();
    for b in ir.block_ids() {
        for (_, inst) in ir.insts_of(b) {
            if let Op::Const {
                value: ConstValue::Text(t),
                ..
            } = inst.op
            {
                if let Some(units) = ir.text(t) {
                    out.push(units.into());
                }
            }
        }
    }
    out
}

/// The SHA-256 of the canonical print of `ir` (`docs/DEOBF.md` §1.3; debug builds).
#[cfg(debug_assertions)]
fn digest(program: &Program<'_>, ir: &MethodIr) -> [u8; 32] {
    print_digest(&dexrs_ir::print(ir, program.symbols()))
}

/// The SHA-256 of the UTF-8 bytes of `print`, a canonical IR print.
#[cfg(any(debug_assertions, test))]
fn print_digest(print: &str) -> [u8; 32] {
    use sha2::{Digest, Sha256};
    Sha256::digest(print.as_bytes()).into()
}

/// Every method of `program` with code, once, in id order.
fn methods_with_code(program: &Program<'_>) -> Vec<MethodId> {
    let mut out: Vec<MethodId> = program
        .classes()
        .flat_map(|c: &ClassDef| c.methods.iter().filter(|m| m.code.is_some()).map(|m| m.id))
        .collect();
    out.sort_unstable();
    out.dedup();
    out
}

/// The read-only lifter of other methods the stage gets (`StageCx::lift`): a method lifted
/// on its own budget of `budget` units, whose work is then charged to the caller's fuel;
/// `None` when it has no code, does not lift, or the caller's fuel cannot pay.
fn lifter<'p>(
    program: &'p Program<'p>,
    budget: u64,
) -> impl Fn(MethodId, &mut Fuel) -> Option<MethodIr> + Sync + 'p {
    move |m: MethodId, fuel: &mut Fuel| {
        let mut own = Fuel::new(budget);
        let ir = dexrs_lift::lift_method(program, m, &mut own).ok();
        let used = budget.saturating_sub(own.remaining());
        fuel.consume(used).ok()?;
        ir
    }
}

/// The stage's context for a run with `opts` and `hooks`.
fn stage_cx<'a>(
    opts: &'a DecompileOptions,
    hooks: &Hooks<'a>,
    lift: &'a (dyn Fn(MethodId, &mut Fuel) -> Option<MethodIr> + Sync),
) -> StageCx<'a> {
    StageCx {
        opts: &opts.plugins,
        jdk: hooks.jdk,
        pipelines: hooks.pipelines,
        lift,
    }
}

/// The IR of method `m` (`docs/PLUGINS.md` §3.3, `docs/DEOBF.md` §1.2): the stage's cleaned
/// IR when `stage` cleaned it (the kept IR, or the stage run again with `hooks` on the
/// budgets the plan ran it on), otherwise the method lifted on
/// [`Budgets::lift`](crate::Budgets::lift) of `opts`, or why it does not lift. Without a
/// stage it is the lift.
///
/// Only the plan's own hooks can recompute a cleaned IR the plan did not keep
/// ([`DecompileOptions::keep_stage_irs`]): asked for such a method with hooks or options
/// whose [`HooksRecord`] differs from the plan's, `ir_of` answers the lift failure
/// [`LiftFailure::HOOKS_MISMATCH`] rather than the lifted IR, which is not the IR the plan
/// computed with. A kept IR, and the IR of a method the stage left alone, do not depend on
/// the hooks.
///
/// # Errors
///
/// The outer error is the JVM helper infrastructure failure the stage met when it ran again
/// (`docs/DEOBF.md` §3.4), which stops the run; the inner one is the method's lift failure
/// (a fallback reason, `lift: <kind>`, `budget` or [`LiftFailure::HOOKS_MISMATCH`]).
pub fn ir_of<'r>(
    program: &Program<'_>,
    stage: Option<&'r StageRun>,
    opts: &DecompileOptions,
    hooks: &Hooks<'_>,
    m: MethodId,
) -> Result<Result<Cow<'r, MethodIr>, LiftFailure>, JdkFailure> {
    if let Some(run) = stage {
        let recomputed = run.cleaned(m) && run.kept_ir(m).is_none();
        if recomputed && *run.hooks() != HooksRecord::of(opts, hooks) {
            return Ok(Err(LiftFailure {
                reason: LiftFailure::HOOKS_MISMATCH.to_owned(),
                rejected: false,
            }));
        }
        if let Some(r) = run.cleaned_ir(program, opts, hooks, m) {
            return r.map(Ok);
        }
    }
    Ok(
        dexrs_lift::lift_method(program, m, &mut Fuel::new(opts.budgets.lift))
            .map(Cow::Owned)
            .map_err(|e| LiftFailure::of(&e)),
    )
}

/// The records of the methods the IR stage cleaned, in `MethodId` order (`docs/PLUGINS.md`
/// §3.3; the probe tests of `docs/DEOBF.md` §13.2 read them). Empty when no IR stage ran.
pub fn stage_records(plan: &Plan) -> impl Iterator<Item = (MethodId, &MethodDeobf)> {
    StageRun::of(plan)
        .and_then(|r| r.results.as_ref())
        .into_iter()
        .flat_map(|r| r.methods.iter())
        .filter(|(_, e)| is_cleaned(e))
        .map(|(m, e)| (*m, &e.record))
}

/// Checks `hooks` and `opts` against what `plan` recorded (`docs/PLUGINS.md` §3.2), then the
/// plan's fatal error.
///
/// # Errors
///
/// [`DecompileError::HooksMismatch`] when the plugins, their options, the pipelines, the
/// helper's identity or the presence of an IR stage differ; [`DecompileError::Stage`] when
/// the plan holds a fatal JVM helper failure.
pub(crate) fn check(
    plan: &Plan,
    opts: &DecompileOptions,
    hooks: &Hooks<'_>,
) -> Result<(), DecompileError> {
    let now = HooksRecord::of(opts, hooks);
    match StageRun::of(plan) {
        Some(run) if run.hooks != now => return Err(DecompileError::HooksMismatch),
        None if !now.is_none() => return Err(DecompileError::HooksMismatch),
        _ => {}
    }
    if let Some(f) = plan.stage().and_then(StagePlan::fatal) {
        return Err(DecompileError::Stage(f.into()));
    }
    Ok(())
}

/// The first `JdkFailure` the IR closures of one call met (`docs/PLUGINS.md` §3.3): they map
/// a failure to `None`, as a failed lift, and keep the first here.
#[derive(Debug, Default)]
pub(crate) struct FirstFailure(OnceLock<JdkFailure>);

impl FirstFailure {
    /// Keeps `f` when no failure was kept yet.
    pub(crate) fn note(&self, f: JdkFailure) {
        let _ = self.0.set(f);
    }

    /// The failure kept, if any.
    pub(crate) fn get(&self) -> Option<&JdkFailure> {
        self.0.get()
    }
}

/// What the IR stage made of one method, for a consumer of `ir_of`.
#[allow(
    clippy::large_enum_variant,
    reason = "a return value its caller consumes at once"
)]
pub(crate) enum StageIr<'a> {
    /// The stage left the method alone: its IR is its lift.
    Left,
    /// The stage's cleaned IR.
    Cleaned(Cow<'a, MethodIr>),
    /// The stage's rerun met a JVM helper failure: the method reads as one that does not
    /// lift, and the failure stops the run.
    Failed,
}

/// Where the plan's and the driver's consumers read the IR of a method the stage cleaned
/// (`docs/DEOBF.md` §1.2): the run's [`StageRun`], with the options and hooks to run the
/// stage again, and the first `JdkFailure` a rerun met. Without an IR stage it answers
/// nothing and every consumer lifts as it always did.
pub(crate) struct StageIrs<'a> {
    run: Option<&'a StageRun>,
    opts: &'a DecompileOptions,
    hooks: &'a Hooks<'a>,
    failure: FirstFailure,
}

impl<'a> StageIrs<'a> {
    /// The IRs of `run` (when an IR stage ran) with `opts` and `hooks`.
    pub(crate) fn new(
        run: Option<&'a StageRun>,
        opts: &'a DecompileOptions,
        hooks: &'a Hooks<'a>,
    ) -> Self {
        Self {
            run: run.filter(|r| r.ran()),
            opts,
            hooks,
            failure: FirstFailure::default(),
        }
    }

    /// The run, when an IR stage ran.
    pub(crate) const fn run(&self) -> Option<&'a StageRun> {
        self.run
    }

    /// Whether the stage cleaned method `m`.
    pub(crate) fn is_cleaned(&self, m: MethodId) -> bool {
        self.run.is_some_and(|r| r.cleaned(m))
    }

    /// What the stage made of method `m`: [`StageIr::Left`] when it left the method alone
    /// (the caller lifts it as it always did), its cleaned IR, or [`StageIr::Failed`] when the
    /// stage's rerun met a JVM helper failure, which is kept ([`failure`](Self::failure)) and
    /// read as a failed lift.
    pub(crate) fn cleaned(&self, program: &Program<'_>, m: MethodId) -> StageIr<'a> {
        let Some(run) = self.run else {
            return StageIr::Left;
        };
        match run.cleaned_ir(program, self.opts, self.hooks, m) {
            None => StageIr::Left,
            Some(Ok(ir)) => StageIr::Cleaned(ir),
            Some(Err(f)) => {
                self.failure.note(f);
                StageIr::Failed
            }
        }
    }

    /// `ir_of(m)` with the lift on `fuel` for a method the stage left alone: the cleaned IR,
    /// or the method lifted as the caller lifts it; `None` when it does not lift.
    pub(crate) fn ir(
        &self,
        program: &Program<'_>,
        m: MethodId,
        fuel: &mut Fuel,
    ) -> Option<Cow<'a, MethodIr>> {
        match self.cleaned(program, m) {
            StageIr::Cleaned(ir) => Some(ir),
            StageIr::Failed => None,
            StageIr::Left => dexrs_lift::lift_method(program, m, fuel)
                .ok()
                .map(Cow::Owned),
        }
    }

    /// The first `JdkFailure` a rerun met.
    pub(crate) fn failure(&self) -> Option<&JdkFailure> {
        self.failure.get()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The digest a rerun's cleaned IR is compared with is the SHA-256 of the canonical
    /// print (`docs/DEOBF.md` §1.3): the FIPS 180-2 test vectors.
    #[test]
    fn the_digest_of_a_print_is_its_sha256() {
        let hex = |d: [u8; 32]| {
            d.iter().fold(String::new(), |mut s, b| {
                use std::fmt::Write as _;
                let _ = write!(s, "{b:02x}");
                s
            })
        };
        assert_eq!(
            hex(print_digest("")),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            hex(print_digest("abc")),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn the_record_of_no_hooks_is_none() {
        let r = HooksRecord::of(&DecompileOptions::default(), &Hooks::none());
        assert!(r.is_none());
        assert_eq!(r, HooksRecord::default());
        let with_stage = HooksRecord {
            stage: true,
            ..HooksRecord::default()
        };
        assert!(!with_stage.is_none());
    }

    /// The references a cleaned IR adds (`docs/DEOBF.md` §1.4) are the instruction
    /// references its lifted IR does not make: a call under the method's key and its class's
    /// key, a field access under the field's and its class's, a type under its class's.
    #[test]
    fn a_cleaned_ir_adds_the_references_its_lifted_ir_lacks() {
        let path = dexrs_testkit::fixtures_dir().join("java-invoke.dex");
        let artifact = dexrs_container::Artifact::open(&path).unwrap();
        let entries = artifact.dex_entries().unwrap();
        let mut program = Program::new();
        for entry in &entries {
            let dex = entry.open().unwrap();
            program
                .add_dex_with(
                    &entry.to_string(),
                    dex,
                    dexrs_model::Role::Primary,
                    entry.is_art_loadable(),
                )
                .unwrap();
        }
        program.finish().unwrap();
        let s = program.symbols();
        let lift = |d: &str| {
            let m = s.lookup_method_desc(d).unwrap();
            dexrs_lift::lift_method(&program, m, &mut Fuel::unlimited()).unwrap()
        };
        // callStatic calls Base.twice; callDirect does not.
        let calls = lift("Lfx/java/invoke/Invoke;->callStatic(I)I");
        let other = lift("Lfx/java/invoke/Invoke;->callDirect()I");
        let Cleaned::Ir(_, _, added) = with_refs(
            &program,
            &other,
            Cleaned::Ir(Box::new(calls.clone()), MethodDeobf::default(), Vec::new()),
        ) else {
            panic!("a cleaned IR stays cleaned");
        };
        let twice = s
            .lookup_method_desc("Lfx/java/invoke/Invoke$Base;->twice(I)I")
            .unwrap();
        let abs = s.lookup_method_desc("Ljava/lang/Math;->abs(I)I").unwrap();
        let math = s.lookup_type("Ljava/lang/Math;").unwrap();
        assert!(added.contains(&RefKey::Method(twice)), "{added:?}");
        assert!(added.contains(&RefKey::Method(abs)), "{added:?}");
        assert!(added.contains(&RefKey::Class(math)), "{added:?}");
        // Every member's class is referred to, by the cleaned IR or already by the lifted one.
        let before = refs_of(&program, &other);
        for k in &added {
            let class = match *k {
                RefKey::Method(m) => s.get_method(m).map(|x| x.class),
                RefKey::Field(f) => s.get_field(f).map(|x| x.class),
                RefKey::Class(_) => None,
            };
            if let Some(c) = class {
                let key = RefKey::Class(c);
                assert!(added.contains(&key) || before.contains(&key), "{k:?}");
            }
        }
        // Nothing the lifted IR names already is added again.
        let Cleaned::Ir(_, _, none) = with_refs(
            &program,
            &calls,
            Cleaned::Ir(Box::new(calls.clone()), MethodDeobf::default(), Vec::new()),
        ) else {
            panic!("a cleaned IR stays cleaned");
        };
        assert!(none.is_empty(), "{none:?}");
        // Other outcomes add nothing.
        assert!(matches!(
            with_refs(
                &program,
                &calls,
                Cleaned::Other(MethodOutcome::Unchanged, MethodDeobf::default(), None)
            ),
            Cleaned::Other(..)
        ));
    }

    /// The program of the DEX entries `entries`, without a framework, its index built.
    fn fixture_program<'a>(entries: &'a [dexrs_container::DexEntry<'_>]) -> Program<'a> {
        let mut program = Program::new();
        for entry in entries {
            let dex = entry.open().unwrap();
            program
                .add_dex_with(
                    &entry.to_string(),
                    dex,
                    dexrs_model::Role::Primary,
                    entry.is_art_loadable(),
                )
                .unwrap();
        }
        program.finish().unwrap();
        program.build_xrefs();
        program
    }

    /// Method handles, method types and call sites name what the plan's reference index
    /// counts for them (`docs/DEOBF.md` §1.4): a handle its field or method and the
    /// member's class, a method type the classes of its prototype, a call site its
    /// bootstrap method and the methods its handle arguments name, with their classes.
    #[test]
    fn handles_method_types_and_call_sites_are_references() {
        let open = |name: &str| {
            dexrs_container::Artifact::open(dexrs_testkit::fixtures_dir().join(name)).unwrap()
        };
        let opcodes = open("smali-opcodes.dex");
        let entries = opcodes.dex_entries().unwrap();
        let program = fixture_program(&entries);
        let s = program.symbols();
        let lift = |p: &Program<'_>, d: &str| {
            let m = p.symbols().lookup_method_desc(d).unwrap();
            dexrs_lift::lift_method(p, m, &mut Fuel::unlimited()).unwrap()
        };
        let class = |d: &str| RefKey::Class(s.lookup_type(d).unwrap());
        let field = |desc: &str| {
            let (class, rest) = desc.split_once("->").unwrap();
            let (name, ty) = rest.split_once(':').unwrap();
            let f = s
                .lookup_field(
                    s.lookup_type(class).unwrap(),
                    name,
                    s.lookup_type(ty).unwrap(),
                )
                .unwrap();
            RefKey::Field(f)
        };
        let method = |d: &str| RefKey::Method(s.lookup_method_desc(d).unwrap());
        let refs = refs_of(
            &program,
            &lift(&program, "Lfx/smali/opcodes/Opcodes;->handles()V"),
        );
        for k in [
            field("Lfx/smali/opcodes/Opcodes;->si:I"),
            field("Lfx/smali/opcodes/Opcodes;->fi:I"),
            method("Lfx/smali/opcodes/Opcodes;->stat(II)I"),
            class("Lfx/smali/opcodes/Opcodes;"),
        ] {
            assert!(refs.contains(&k), "{k:?} in {refs:?}");
        }
        let refs = refs_of(
            &program,
            &lift(&program, "Lfx/smali/opcodes/Opcodes;->consts()V"),
        );
        assert!(refs.contains(&method("Lfx/smali/opcodes/Opcodes;->retInt()I")));
        assert!(
            refs.contains(&class("Ljava/lang/String;")),
            "the method type's parameter"
        );
        let indy = open("java-invokedynamic.dex");
        let entries = indy.dex_entries().unwrap();
        let program = fixture_program(&entries);
        let s = program.symbols();
        let method = |d: &str| RefKey::Method(s.lookup_method_desc(d).unwrap());
        let class = |d: &str| RefKey::Class(s.lookup_type(d).unwrap());
        let refs = refs_of(
            &program,
            &lift(
                &program,
                "Lfx/java/invokedynamic/InvokeDynamic;->arrayConstructor()Ljava/util/function/Function;",
            ),
        );
        for k in [
            method(
                "Lfx/java/invokedynamic/InvokeDynamic;->lambda$arrayConstructor$0(Ljava/lang/Integer;)[J",
            ),
            class("Lfx/java/invokedynamic/InvokeDynamic;"),
            class("Ljava/lang/invoke/LambdaMetafactory;"),
            class("Ljava/lang/Integer;"),
        ] {
            assert!(refs.contains(&k), "{k:?} in {refs:?}");
        }
        // What the index counts for the lifted code, `refs_of` counts too.
        let lambda = s
            .lookup_method_desc("Lfx/java/invokedynamic/InvokeDynamic;->lambda$block$0(I)I")
            .unwrap();
        assert!(!program.handle_refs_to_method(lambda).is_empty());
        let refs = refs_of(
            &program,
            &lift(
                &program,
                "Lfx/java/invokedynamic/InvokeDynamic;->block()Ljava/util/function/IntUnaryOperator;",
            ),
        );
        assert!(refs.contains(&RefKey::Method(lambda)), "{refs:?}");
    }

    #[test]
    fn a_lift_failure_reads_as_the_driver_reports_it() {
        let f = LiftFailure {
            reason: "budget".to_owned(),
            rejected: false,
        };
        assert_eq!(f.reason(), "budget");
        assert_eq!(f.to_string(), "budget");
    }
}
