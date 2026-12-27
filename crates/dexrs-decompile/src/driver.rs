//! The per-unit pipeline (`docs/DECOMPILE.md` §1): lift every method of the unit, build
//! the unit's signatures from the IRs, infer and structure each method, then assemble,
//! run the idioms, finish and print.
//!
//! Methods are lifted, inferred and structured in parallel and collected in id order.
//! A lift failure (an exhausted budget included) sends a method to the bytecode tier; a
//! structuring failure ends at the listing tier, an exhausted structuring budget at the
//! expression tier tries the statement tier first; an exhausted inference budget or a
//! `Bottom` type ends at the listing tier. In debug builds a panic in a method's stages is
//! caught and reported with the method's name, and the method goes to the bytecode tier.

use std::cell::OnceCell;
use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, Instant};

use dexrs_ast::{
    ClassNesting, JType, LocalNavSpan, MethodKind, NavSpans, NavTarget, PrintOptions, SourceMap,
    Tier, UnitAst,
};
use dexrs_idioms::{IdiomTarget, MethodFacts, Plan, StagePlan, UnitId};
use dexrs_ir::{Fuel, MethodIr};
use dexrs_kotlin::{Inversion, PlanCx, kir_of};
use dexrs_model::{ClassDecl, ClassDef, ClassId, Enclosing, FieldId, MethodId, Program, TypeId};
use dexrs_plugin::Hooks;
use dexrs_structure::{OutputTarget, Structured, Typing, structure_tier};
use dexrs_types::{
    DeclaredTypes, IgnoreReason, KotlinDecl, SignedMember, TypeTable, UnitSignatures, infer,
};
use dexrs_verify::{UnitVerdicts, VerifyMode};
use rayon::prelude::*;

use crate::annotations::{self, ClassAnnotations, Val};
use crate::enum_order::OnDemand;
use crate::error::DecompileError;
use crate::finish::{self, FinishRounds};
use crate::java_forms::JavaForms;
use crate::kotlin_plan;
use crate::kotlin_report::KotlinUnitSummary;
use crate::names::{binary_name, jtype_of, method_kind};
use crate::options::DecompileOptions;
use crate::report::{ClassReport, MethodReport};
use crate::stage::{StageIrs, StageRun};
use crate::stubs::hex_units;

/// The Kotlin printer's parts carried for file-group assembly (`docs/KOTLIN.md` §1.3).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct KotlinUnitOutput {
    /// File annotations (`@file:JvmName`, `@file:JvmMultifileClass`).
    pub file_annotations: Vec<String>,
    /// Dotted unescaped package, empty for the root package.
    pub package: String,
    /// Printed import paths without `import `.
    pub imports: Vec<String>,
    /// The declarations body; [`body_source_map`](Self::body_source_map) is relative to it.
    pub body: String,
    /// The source map relative to [`body`](Self::body).
    pub body_source_map: SourceMap,
    /// Simple names printed qualified (used by `export` to test group splits).
    pub qualified: Vec<String>,
    /// Identifier navigation spans relative to [`body`](Self::body), `Some` only when
    /// [`DecompileOptions::nav`] is enabled.
    pub body_nav: Option<NavSpans>,
    /// Resolved navigation targets for [`imports`](Self::imports), sorted by import string;
    /// empty unless [`DecompileOptions::nav`] is enabled.
    pub import_targets: Vec<(String, NavTarget)>,
    /// Local variable and parameter navigation spans relative to [`body`](Self::body),
    /// `Some` only when [`DecompileOptions::local_nav`] (or [`PrintOptions::local_nav`])
    /// is enabled.
    pub body_local_nav: Option<Vec<LocalNavSpan>>,
}

/// What decompiling one unit produced (`docs/DECOMPILE.md` §12).
#[derive(Clone, Debug)]
pub struct UnitOutput {
    /// The unit.
    pub unit: UnitId,
    /// Its top-level class.
    pub top: ClassId,
    /// The final AST, as printed.
    pub ast: UnitAst,
    /// The printed text (Java, or for a Kotlin unit its standalone `.kt` file text).
    pub text: String,
    /// The source map of the text.
    pub source_map: SourceMap,
    /// Identifier navigation spans relative to [`text`](Self::text), `Some` only when
    /// [`DecompileOptions::nav`] (or [`PrintOptions::nav`]) is enabled.
    pub nav: Option<NavSpans>,
    /// Local variable and parameter navigation spans relative to [`text`](Self::text),
    /// `Some` only when [`DecompileOptions::local_nav`] (or [`PrintOptions::local_nav`])
    /// is enabled.
    pub local_nav: Option<Vec<LocalNavSpan>>,
    /// The file's path relative to the export root (`com/x/Top.java` or `com/x/Top.kt`); the
    /// source map goes to the same path with `.map` appended.
    pub path: String,
    /// One report per method of the unit, in id order.
    pub methods: Vec<MethodReport>,
    /// One report per class of the unit, in id order.
    pub classes: Vec<ClassReport>,
    /// The unit-level budgets that ran out (`signatures`, `idioms`).
    pub budgets_hit: BTreeSet<&'static str>,
    /// The rounds finishing the unit took.
    pub rounds: FinishRounds,
    /// The classes the printer could not name somewhere in the text
    /// (`dexrs_ast::JavaOutput::obscured`, `docs/DECOMPILE.md` §7): a unit that lists one
    /// does not compile.
    pub obscured: Vec<String>,
    /// The verifier's verdicts of the unit's checked methods (`docs/VERIFY.md` §7, §8):
    /// `None` when the mode is `Off`.
    pub verify: Option<UnitVerdicts>,
    /// The Kotlin printer parts for file-group assembly (`Some` for Kotlin units only).
    pub kotlin_output: Option<KotlinUnitOutput>,
    /// Per-unit Kotlin accounting (`Some` under `--target kotlin`, `None` under Java).
    pub kotlin_unit: Option<KotlinUnitSummary>,
}

/// The types the stubs name, looked up once per unit.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Known {
    /// `java.lang.UnsupportedOperationException`, or another unchecked exception class
    /// when the program does not intern that one.
    pub uoe: Option<TypeId>,
    /// Its `(String)` constructor, when interned.
    pub uoe_ctor: Option<MethodId>,
    /// `java.lang.Enum`.
    pub enum_: Option<TypeId>,
    /// `java.lang.AssertionError`, which the constructor synthesised for a class without
    /// one throws (`docs/DECOMPILE.md` §9).
    pub assertion_error: Option<TypeId>,
    /// Its `(Object)` constructor, when interned.
    pub assertion_error_ctor: Option<MethodId>,
    /// `java.lang.AbstractMethodError`, which the implementation of an abstract method a
    /// class lacks throws (`docs/DECOMPILE.md` §9).
    pub abstract_method_error: Option<TypeId>,
}

/// A record class, as the class-level fallback and the stubs see it.
#[derive(Clone, Debug)]
pub(crate) struct RecordShape {
    /// The component fields, in order.
    pub components: Vec<FieldId>,
    /// Their types.
    pub component_types: Vec<JType>,
    /// The canonical constructor.
    pub canonical: Option<MethodId>,
    /// Where the component order came from (a [`crate::record_order::source`] name).
    pub order: &'static str,
}

/// What the pipeline keeps about one class of the unit.
pub(crate) struct ClassInfo<'p> {
    pub def: &'p ClassDef,
    pub decl: Option<ClassDecl>,
    pub anns: ClassAnnotations,
    /// How the alias table nests it.
    pub nesting: ClassNesting,
    /// How its declaration nests it: [`nesting`](Self::nesting), except that a local or
    /// anonymous class the alias table makes a member (it is named outside its enclosing
    /// class) stays local or anonymous here.
    pub declared: ClassNesting,
    /// The class it is nested in, by the alias table.
    pub outer: Option<TypeId>,
    /// Whether it joined the unit by rule (2) of the units.
    pub joined: bool,
    /// Whether it prints without generic signatures and annotations.
    pub erased: bool,
    /// Its record shape, when its superclass makes it a record.
    pub record: Option<RecordShape>,
}

/// The state of one method through the pipeline.
#[derive(Clone, Debug)]
pub(crate) struct MethodState {
    pub id: MethodId,
    pub class: ClassId,
    /// Its position in its class's `ClassDef::methods`.
    pub index: usize,
    pub kind: MethodKind,
    pub has_code: bool,
    pub tier: Tier,
    /// The fallback reasons, each once ([`note`](Self::note)), in the order the tiers
    /// first dropped for them.
    pub reasons: Vec<String>,
    /// What the first `verify` or `types` failure of each reason found, in that order.
    pub details: Vec<String>,
    /// The structured body at the current tier, for tiers 1 and 2.
    pub structured: Option<Structured>,
    /// The time spent on this method alone: its lift, inference and structuring, its
    /// restructuring after a tier drop and its checks in every round.
    pub time: Duration,
    /// Its share of the unit's work (class information and record shapes, signatures,
    /// assembly, idioms, legalise, class-level fallbacks, placement, printing), in
    /// proportion to the size of its printed body.
    pub shared: Duration,
    /// The signatures ignored for it or its locals (`docs/DECOMPILE.md` §5), with why.
    pub ignored_signatures: Vec<String>,
    pub bottom: bool,
    pub forced: bool,
    /// Whether it is a constructor a packer hollowed (`docs/DECOMPILE.md` §11,
    /// [`crate::stubs::hollowed`]): it prints the packer placeholder at the bytecode tier and
    /// the report counts it apart from the tiers.
    pub hollowed: bool,
    /// Whether its IR is the IR stage's cleaned IR (`docs/DEOBF.md` §1.2): the stage's notes
    /// and the outcome `cleaned` belong to a method built from it.
    pub stage_ir: bool,
}

impl MethodState {
    /// Records that the method dropped a tier for `reason`, with what the check found: a
    /// reason already recorded is not listed again (a method that fails the same check in
    /// two finish rounds drops two tiers for one reason), so the report's per-reason totals
    /// count methods; a reason keeps the detail of its first failure.
    pub(crate) fn note(&mut self, reason: String, detail: Option<String>) {
        if self.reasons.contains(&reason) {
            return;
        }
        self.reasons.push(reason);
        self.details.extend(detail);
    }
}

/// Everything the stages of one unit share.
pub(crate) struct Cx<'p, 'a> {
    pub program: &'p Program<'a>,
    pub plan: &'p Plan,
    pub opts: &'p DecompileOptions,
    /// The run's hooks (the plugin idiom passes among them).
    pub hooks: &'p Hooks<'p>,
    /// The IRs the IR stage cleaned (`docs/DEOBF.md` §1.2).
    pub irs: &'p StageIrs<'p>,
    /// The printer's options: the caller's, with numbering on when a plugin asks for it
    /// (`docs/PLUGINS.md` §4.3).
    pub print: PrintOptions,
    pub unit: UnitId,
    pub top: ClassId,
    pub classes: Vec<ClassInfo<'p>>,
    pub sigs: UnitSignatures,
    pub known: Known,
    /// The facts of the unit's methods with code, sorted by id.
    pub facts: Vec<MethodFacts>,
    /// The IRs the class-level fallback lifts on demand, and what it reads from them, for
    /// the whole unit.
    pub on_demand: OnDemand,
    /// The language the unit prints in (`docs/KOTLIN.md` §1.2, §3.2): `Kotlin` for a unit
    /// the Kotlin plan marks Kotlin, `Java` for every other unit, also under
    /// `--target kotlin`.
    pub target: IdiomTarget,
    /// The verifier's mode for this unit: the run's explicit `--verify`, else the default
    /// of the unit's own language [`target`](Self::target) (`docs/VERIFY.md` §7).
    pub verify: VerifyMode,
    /// Coroutine inversions produced by `kir_of` for methods of this unit (`docs/KOTLIN.md`
    /// §3.1); empty for Java units.
    pub inversions: BTreeMap<MethodId, Inversion>,
    /// Whether `finish::print` should compute standalone `KotlinOutput::file_nav()` for
    /// `UnitOutput::nav`. `true` for single-unit callers (`decompile_unit`, `decompile_units`);
    /// `false` during `export` where Kotlin units are assembled via `assemble_group` using
    /// `KotlinUnitOutput::{body_nav, import_targets}` directly.
    pub build_kotlin_file_nav: bool,
    /// Whether a batch runs the unit, which gates its per-method parallelism.
    pub in_batch: bool,
    /// The Java forms of a Kotlin unit's methods, made when the first of them falls back
    /// ([`java_form`](Self::java_form)).
    pub java_forms: OnceCell<JavaForms>,
}

impl Cx<'_, '_> {
    /// The comment text showing method `m` of a Kotlin unit, which fell back, as the Java
    /// pipeline prints it (`docs/DECOMPILE.md` §11); `None` in a Java unit and for a method
    /// that has no Java form either. The first call prints the unit as Java, once.
    pub(crate) fn java_form(&self, m: MethodId) -> Option<&str> {
        // A method without an IR (forced, or its lift failed) falls back in Java too.
        if self.target != IdiomTarget::Kotlin || self.facts_ir(m).is_none() {
            return None;
        }
        self.java_forms
            .get_or_init(|| JavaForms::of(self, &java_unit(self)))
            .get(m)
    }

    /// The `kir_of` IR of `ir` (`ir_of(m)`) in a Kotlin unit, or `ir` unchanged in a Java
    /// unit (`docs/KOTLIN.md` §3.1, §7).
    pub(crate) fn kotlin_ir(&self, ir: MethodIr) -> MethodIr {
        if self.target != IdiomTarget::Kotlin {
            return ir;
        }
        let Some(planned) = kotlin_plan::of(self.plan) else {
            return ir;
        };
        let langs = |u: UnitId| planned.units.is_kotlin_unit(u);
        let unit_of = |c: ClassId| self.plan.unit_of(c);
        let added = self.plan.stage().map(StagePlan::added_refs);
        let lift_budget = self.opts.budgets.lift;
        let lift_other = |m: MethodId| {
            self.irs
                .ir(self.program, m, &mut Fuel::new(lift_budget))
                .map(std::borrow::Cow::into_owned)
        };
        let plan_cx = PlanCx::new(
            self.program,
            &planned.program,
            &langs,
            &unit_of,
            added,
            &lift_other,
            Fuel::new(self.opts.budgets.kotlin),
        );
        kir_of(&ir, &plan_cx).ir.into_owned()
    }
    /// The IR of method `m` of the unit.
    pub(crate) fn facts_ir(&self, m: MethodId) -> Option<&MethodIr> {
        let i = self.facts.binary_search_by_key(&m, |f| f.method).ok()?;
        self.facts.get(i)?.ir.as_ref()
    }

    /// The facts of method `m` of the unit.
    pub(crate) fn fact(&self, m: MethodId) -> Option<&MethodFacts> {
        let i = self.facts.binary_search_by_key(&m, |f| f.method).ok()?;
        self.facts.get(i)
    }

    /// The class info of class `c` (the unit's classes are in id order).
    pub(crate) fn info(&self, c: ClassId) -> Option<&ClassInfo<'_>> {
        let i = self.classes.binary_search_by_key(&c, |i| i.def.id).ok()?;
        self.classes.get(i)
    }

    /// The IR listing of method `m` for a listing-tier comment: its lifted IR, also when the
    /// IR stage cleaned it (`docs/DEOBF.md` §1.2), which is then lifted again.
    pub(crate) fn listing(&self, m: MethodId) -> String {
        if self.irs.is_cleaned(m) || self.inversions.contains_key(&m) {
            let lifted =
                dexrs_lift::lift_method(self.program, m, &mut Fuel::new(self.opts.budgets.lift));
            return match lifted {
                Ok(ir) => dexrs_ir::print(&ir, self.program.symbols()),
                Err(_) => "no IR".to_owned(),
            };
        }
        match self.facts_ir(m) {
            Some(ir) => dexrs_ir::print(ir, self.program.symbols()),
            None => "no IR".to_owned(),
        }
    }

    /// The smali of method `m` of class `info` for a bytecode-tier comment: its block, or
    /// the error and the code item's code units in hex.
    pub(crate) fn smali(&self, info: &ClassInfo<'_>, m: MethodId) -> String {
        let def = info.def;
        let Some(dex) = self.program.get_dex(def.dex) else {
            return "the method's DEX file is not loaded".to_owned();
        };
        let Some(mdef) = def.methods.iter().find(|d| d.id == m) else {
            return "the class does not define the method".to_owned();
        };
        let mut printer = dexrs_smali::Printer::new(dex, dexrs_smali::Options::default());
        let mut out = String::new();
        match printer.write_method(def.def_idx, mdef.idx, &mut out) {
            Ok(()) => out,
            Err(e) => {
                let units = mdef
                    .code
                    .and_then(|off| dex.code(off).ok())
                    .map(|code| hex_units(code.insns))
                    .unwrap_or_default();
                format!("smali: {e}\n{units}")
            }
        }
    }

    /// Whether `sup` is `java.lang.Enum`.
    pub(crate) fn is_enum_base(&self, sup: Option<TypeId>) -> bool {
        sup.is_some() && sup == self.known.enum_
    }
}

/// Decompiles unit `unit` of `plan` (`docs/DECOMPILE.md` §1) with the run's `hooks`
/// ([`Hooks::none`] for the Phase 3 pipeline): every class of the unit, every method at the
/// best tier it reaches, printed as one Java file with its source map. A method that cannot
/// be decompiled falls back (§11); an id foreign to the plan gives an empty output.
///
/// # Errors
///
/// [`DecompileError::HooksMismatch`] when `hooks` and `opts` differ from what the plan
/// recorded (`docs/PLUGINS.md` §3.2); [`DecompileError::Stage`] when the plan holds a fatal
/// JVM helper failure, or the IR stage met one when it ran again for this unit.
pub fn decompile_unit(
    program: &Program<'_>,
    plan: &Plan,
    unit: UnitId,
    opts: &DecompileOptions,
    hooks: &Hooks<'_>,
) -> Result<UnitOutput, DecompileError> {
    crate::stage::check(plan, opts, hooks)?;
    decompile_checked(program, plan, unit, opts, hooks)
}

/// Minimum method count in a unit before batch export allows nested Rayon parallelism
/// inside [`unit_output`]; smaller units run sequentially on their outer worker thread to
/// avoid nested fork-join barriers and work-stealing stack growth.
const BATCH_INNER_PAR_THRESHOLD: usize = 64;

/// [`decompile_unit`] once the hooks were checked against the plan.
pub(crate) fn decompile_checked(
    program: &Program<'_>,
    plan: &Plan,
    unit: UnitId,
    opts: &DecompileOptions,
    hooks: &Hooks<'_>,
) -> Result<UnitOutput, DecompileError> {
    decompile_checked_with(program, plan, unit, opts, hooks, true, false)
}

/// [`decompile_checked`] for parallel batch callers (`decompile_units`), gating nested
/// per-method parallelism to giant units while keeping standalone file nav enabled.
pub(crate) fn decompile_for_batch(
    program: &Program<'_>,
    plan: &Plan,
    unit: UnitId,
    opts: &DecompileOptions,
    hooks: &Hooks<'_>,
) -> Result<UnitOutput, DecompileError> {
    decompile_checked_with(program, plan, unit, opts, hooks, true, true)
}

/// [`decompile_checked`] for `export`, skipping eager `KotlinOutput::file_nav()` computation
/// because `export_units_kotlin` builds file-level nav spans in `assemble_group`, and gating
/// nested per-method parallelism to giant units.
pub(crate) fn decompile_for_export(
    program: &Program<'_>,
    plan: &Plan,
    unit: UnitId,
    opts: &DecompileOptions,
    hooks: &Hooks<'_>,
) -> Result<UnitOutput, DecompileError> {
    decompile_checked_with(program, plan, unit, opts, hooks, false, true)
}

fn decompile_checked_with(
    program: &Program<'_>,
    plan: &Plan,
    unit: UnitId,
    opts: &DecompileOptions,
    hooks: &Hooks<'_>,
    build_kotlin_file_nav: bool,
    in_batch: bool,
) -> Result<UnitOutput, DecompileError> {
    let irs = StageIrs::new(StageRun::of(plan), opts, hooks);
    let out = unit_output(
        program,
        plan,
        unit,
        opts,
        hooks,
        &irs,
        build_kotlin_file_nav,
        in_batch,
    );
    match irs.failure() {
        Some(f) => Err(DecompileError::Stage(f.to_string().into())),
        None => Ok(out),
    }
}

/// The pipeline of one unit, reading the IRs the stage cleaned from `irs`.
#[allow(clippy::too_many_arguments)]
fn unit_output(
    program: &Program<'_>,
    plan: &Plan,
    unit: UnitId,
    opts: &DecompileOptions,
    hooks: &Hooks<'_>,
    irs: &StageIrs<'_>,
    build_kotlin_file_nav: bool,
    in_batch: bool,
) -> UnitOutput {
    let target = if plan.kotlin().is_some_and(|k| k.is_kotlin_unit(unit)) {
        IdiomTarget::Kotlin
    } else {
        IdiomTarget::Java
    };
    unit_output_as(
        program,
        plan,
        unit,
        opts,
        hooks,
        irs,
        build_kotlin_file_nav,
        in_batch,
        target,
    )
}

/// The Kotlin unit of `cx` printed as Java, for the comments of its fallback methods: the
/// Java pipeline from the lift on, under the same plan and budgets. It collects no
/// navigation data and prints no analyst comments (the Kotlin text has its own), and a
/// verifier that only reports does not run.
pub(crate) fn java_unit(cx: &Cx<'_, '_>) -> UnitOutput {
    let mut opts = cx.opts.clone();
    opts.nav = false;
    opts.local_nav = false;
    opts.user_comments = None;
    opts.print.nav = false;
    opts.print.local_nav = false;
    opts.print.user_comments = None;
    if opts.verify == Some(VerifyMode::Report) {
        opts.verify = Some(VerifyMode::Off);
    }
    unit_output_as(
        cx.program,
        cx.plan,
        cx.unit,
        &opts,
        cx.hooks,
        cx.irs,
        false,
        cx.in_batch,
        IdiomTarget::Java,
    )
}

/// [`unit_output`] in the language `target`.
#[allow(
    clippy::too_many_arguments,
    reason = "what unit_output takes, and the language"
)]
fn unit_output_as(
    program: &Program<'_>,
    plan: &Plan,
    unit: UnitId,
    opts: &DecompileOptions,
    hooks: &Hooks<'_>,
    irs: &StageIrs<'_>,
    build_kotlin_file_nav: bool,
    in_batch: bool,
    target: IdiomTarget,
) -> UnitOutput {
    let Some(up) = plan.unit(unit) else {
        return empty_output(unit);
    };
    // The classes' information, record shapes included (their constructors and `toString`
    // are lifted and read): unit-wide work, shared out like the signatures'.
    let info_start = Instant::now();
    let mut classes: Vec<ClassInfo<'_>> = up
        .classes()
        .iter()
        .filter_map(|&c| program.get_class_by_id(c))
        .map(|def| class_info(program, plan, def, up.top(), opts, irs))
        .collect();
    classes.sort_by_key(|i| i.def.id);
    let info_time = info_start.elapsed();
    let known = known_types(program);
    // Every method once, in id order.
    let mut states: Vec<MethodState> = Vec::new();
    let mut seen: BTreeSet<MethodId> = BTreeSet::new();
    for info in &classes {
        for (i, m) in info.def.methods.iter().enumerate() {
            if !seen.insert(m.id) {
                continue;
            }
            let access = program.method_decl(m.id).map_or(m.access, |d| d.access);
            let forced = m.code.is_some() && opts.force_fallback.contains(&m.id);
            states.push(MethodState {
                id: m.id,
                class: info.def.id,
                index: i,
                kind: method_kind(program, m.id, access),
                has_code: m.code.is_some(),
                tier: if forced {
                    Tier::Bytecode
                } else {
                    Tier::Expression
                },
                reasons: if forced {
                    vec!["forced".to_owned()]
                } else {
                    Vec::new()
                },
                details: Vec::new(),
                structured: None,
                time: Duration::ZERO,
                shared: Duration::ZERO,
                ignored_signatures: Vec::new(),
                bottom: false,
                forced,
                hollowed: false,
                stage_ir: false,
            });
        }
    }
    states.sort_by_key(|s| s.id);
    let par_methods = !in_batch || states.len() >= BATCH_INNER_PAR_THRESHOLD;
    // Lift.
    let lift_state = |st: &MethodState| -> LiftOutcome {
        if !st.has_code || st.forced {
            return LiftOutcome {
                ir: None,
                failure: None,
                time: Duration::ZERO,
                stage_ir: false,
            };
        }
        let start = Instant::now();
        // A method the IR stage cleaned is its cleaned IR (`docs/DEOBF.md` §1.2).
        if let crate::stage::StageIr::Cleaned(ir) = irs.cleaned(program, st.id) {
            return LiftOutcome {
                ir: Some(ir.into_owned()),
                failure: None,
                time: start.elapsed(),
                stage_ir: true,
            };
        }
        let r = guarded(program, st.id, || lift_one(program, &classes, st, opts));
        let time = start.elapsed();
        match r {
            Ok(Ok(ir)) => LiftOutcome {
                ir: Some(ir),
                failure: None,
                time,
                stage_ir: false,
            },
            Ok(Err(err)) => LiftOutcome {
                ir: None,
                failure: Some(err),
                time,
                stage_ir: false,
            },
            Err(reason) => LiftOutcome {
                ir: None,
                failure: Some((reason, false)),
                time,
                stage_ir: false,
            },
        }
    };
    let lifted: Vec<LiftOutcome> = if par_methods {
        states.par_iter().map(lift_state).collect()
    } else {
        states.iter().map(lift_state).collect()
    };
    let mut method_irs: Vec<Option<MethodIr>> = Vec::with_capacity(states.len());
    for (
        st,
        LiftOutcome {
            mut ir,
            failure,
            time,
            stage_ir,
        },
    ) in states.iter_mut().zip(lifted)
    {
        st.time = time;
        st.stage_ir = stage_ir;
        if let Some((reason, verifier_rejected)) = failure {
            st.tier = Tier::Bytecode;
            if verifier_rejected {
                // Hard ART verifier rejection (`dexrs_lift::Error::verifier_rejects`,
                // `docs/DECOMPILE.md` §11): the bytecode cannot run as it is (packer junk),
                // so it prints the hollowed placeholder and is counted under `hollowed`.
                st.hollowed = true;
            } else {
                st.note(reason, None);
            }
        }
        // A constructor a packer hollowed cannot run as it is: it prints the placeholder,
        // without its IR, like a forced method (`docs/DECOMPILE.md` §11).
        if st.kind == MethodKind::Constructor
            && !stage_ir
            && ir.as_ref().is_some_and(crate::stubs::hollowed)
            && !is_object(program, st.class)
        {
            st.hollowed = true;
            st.tier = Tier::Bytecode;
            ir = None;
        }
        method_irs.push(ir);
    }
    // Kotlin IR step (`docs/KOTLIN.md` §3.1): `kir_of(m)` for a Kotlin unit, pure and
    // deterministic under `Budgets::kotlin`. Java units skip this step entirely.
    let mut inversions: BTreeMap<MethodId, Inversion> = BTreeMap::new();
    let mut coroutines_inverted = 0u64;
    let mut coroutines_verify_failed = 0u64;
    let planned_kotlin = kotlin_plan::of(plan);
    if target == IdiomTarget::Kotlin {
        if let Some(planned) = planned_kotlin {
            let langs = |u: UnitId| planned.units.is_kotlin_unit(u);
            let unit_of = |c: ClassId| plan.unit_of(c);
            let added = plan.stage().map(StagePlan::added_refs);
            let lift_budget = opts.budgets.lift;
            let lift_other = |m: MethodId| {
                irs.ir(program, m, &mut Fuel::new(lift_budget))
                    .map(std::borrow::Cow::into_owned)
            };
            for (st, slot) in states.iter().zip(method_irs.iter_mut()) {
                let Some(ir) = slot.as_ref() else {
                    continue;
                };
                let plan_cx = PlanCx::new(
                    program,
                    &planned.program,
                    &langs,
                    &unit_of,
                    added,
                    &lift_other,
                    Fuel::new(opts.budgets.kotlin),
                );
                let kir = kir_of(ir, &plan_cx);
                if kir.verify_failed {
                    coroutines_verify_failed = coroutines_verify_failed.saturating_add(1);
                }
                if let Some(inv) = kir.inversion {
                    coroutines_inverted = coroutines_inverted.saturating_add(1);
                    inversions.insert(st.id, inv);
                    *slot = Some(kir.ir.into_owned());
                }
            }
        }
    }
    // A phi of zeros is a constant from here on, typed at each use (`docs/TYPES.md` §3.1).
    // The verifier's reference is lifted anew and keeps the phi.
    for ir in method_irs.iter_mut().flatten() {
        dexrs_types::fold_zero_phis(ir);
    }
    // Signatures from the IRs and every declaration of the unit.
    let sigs_start = Instant::now();
    let mut budgets_hit = BTreeSet::new();
    let mut builder =
        UnitSignatures::builder(program).with_printed(plan.hierarchy().map(|h| &h.decls));
    for info in &classes {
        builder.add_class(info.def.ty);
        for f in &info.def.fields {
            builder.add_field(f.id);
        }
        for m in &info.def.methods {
            builder.add_method(m.id);
        }
    }
    for ir in method_irs.iter().flatten() {
        builder.add_ir(ir);
    }
    if target == IdiomTarget::Kotlin {
        if let Some(planned) = planned_kotlin {
            let kp = &planned.program;
            builder.kotlin_methods(&|m| resolve_kotlin_method(program, kp, m));
            builder.kotlin_fields(&|f| resolve_kotlin_field(program, kp, f));
            builder.null_checks(kp.runtime().null_checks());
        }
    }
    let sigs = builder.finish_charged(&mut Fuel::new(opts.budgets.signatures));
    if sigs.budget_exhausted() {
        budgets_hit.insert("signatures");
    }
    let sigs_time = sigs_start.elapsed();
    let class_ignored = ignored_signatures(program, &sigs, &mut states);
    // Infer and structure.
    let out_target = match target {
        IdiomTarget::Kotlin => OutputTarget::Kotlin,
        _ => OutputTarget::Java,
    };
    let analyse_one = |(st, ir): (&MethodState, &Option<MethodIr>)| -> Option<Analysed> {
        let ir = ir.as_ref()?;
        let kdecl = if target == IdiomTarget::Kotlin {
            let d = planned_kotlin
                .and_then(|pk| pk.program.kotlin_decl(program, st.id))
                .unwrap_or_default();
            Some(d)
        } else {
            None
        };
        let start = Instant::now();
        let r = guarded(program, st.id, || {
            analyse(program, &sigs, ir, opts, out_target, kdecl)
        });
        let time = start.elapsed();
        Some(match r {
            Ok(a) => Analysed { time, ..a },
            Err(reason) => Analysed {
                table: None,
                structured: None,
                tier: Tier::Bytecode,
                reasons: vec![reason],
                bottom: false,
                time,
            },
        })
    };
    let analysed: Vec<Option<Analysed>> = if par_methods {
        states
            .par_iter()
            .zip(method_irs.par_iter())
            .map(analyse_one)
            .collect()
    } else {
        states
            .iter()
            .zip(method_irs.iter())
            .map(analyse_one)
            .collect()
    };
    let mut facts = Vec::new();
    for ((st, ir), a) in states.iter_mut().zip(method_irs).zip(analysed) {
        let Some(a) = a else {
            continue;
        };
        st.time += a.time;
        st.tier = a.tier;
        for r in a.reasons {
            st.note(r, None);
        }
        st.structured = a.structured;
        st.bottom = a.bottom;
        facts.push(MethodFacts {
            method: st.id,
            ir,
            types: a.table,
            tier: st.tier,
        });
    }
    MethodFacts::sort(&mut facts);
    let print = PrintOptions {
        number_duplicates: opts.print.number_duplicates || hooks.number_duplicates,
        // The printing forms of the tidy passes (`docs/DECOMPILE.md` §8.1) follow
        // `DecompileOptions::tidy`, whatever `opts.print` says.
        tidy: opts.tidy,
        nav: opts.nav || opts.print.nav,
        local_nav: opts.local_nav || opts.print.local_nav,
        user_comments: opts
            .user_comments
            .clone()
            .or_else(|| opts.print.user_comments.clone()),
        resources: opts
            .resources
            .clone()
            .or_else(|| opts.print.resources.clone()),
        ..opts.print.clone()
    };
    let mut cx = Cx {
        program,
        plan,
        opts,
        hooks,
        irs,
        print,
        unit,
        top: up.top(),
        classes,
        sigs,
        known,
        facts,
        on_demand: OnDemand::new(opts.budgets.lift),
        target,
        // An explicit `--verify` applies to every unit; otherwise each unit takes the
        // default of the language it prints in, so a Java unit under `--target kotlin`
        // prints exactly as under `--target java` (`docs/VERIFY.md` §7).
        verify: opts
            .verify
            .unwrap_or_else(|| VerifyMode::default_for(target)),
        inversions,
        build_kotlin_file_nav,
        in_batch,
        java_forms: OnceCell::new(),
    };
    let done = finish::run(&mut cx, &mut states, &mut budgets_hit);
    // The signatures and the classes' information were built for the whole unit: their
    // time is shared out too.
    let weights = finish::weights(&states, &done.ast);
    finish::apportion(&mut states, &weights, sigs_time.saturating_add(info_time));
    let printed = crate::report::Printed::of(&done.ast);
    let methods: Vec<MethodReport> = states
        .iter()
        .map(|st| MethodReport::of(&cx, st, &printed, &done.passes))
        .collect();
    let kotlin_unit = planned_kotlin.map(|planned| {
        let tiers: BTreeMap<MethodId, Tier> = states.iter().map(|st| (st.id, st.tier)).collect();
        KotlinUnitSummary::collect(
            program,
            planned,
            unit,
            &done.ast,
            target == IdiomTarget::Kotlin,
            &tiers,
            coroutines_inverted,
            coroutines_verify_failed,
        )
    });
    let obscured = done.output.obscured;
    let classes = cx
        .classes
        .iter()
        .map(|info| {
            let ignored = class_ignored.get(&info.def.id).cloned().unwrap_or_default();
            ClassReport::of(&cx, info, &printed, &done.class_fallbacks, ignored)
        })
        .collect();
    UnitOutput {
        unit,
        top: cx.top,
        ast: done.ast,
        text: done.output.text,
        source_map: done.output.source_map,
        nav: done.output.nav,
        local_nav: done.output.local_nav,
        path: done.output.path,
        methods,
        classes,
        budgets_hit,
        rounds: done.rounds,
        obscured,
        verify: done.verify,
        kotlin_output: done.output.kotlin,
        kotlin_unit,
    }
}

fn empty_output(unit: UnitId) -> UnitOutput {
    UnitOutput {
        unit,
        top: ClassId(u32::MAX),
        ast: UnitAst::new(ClassId(u32::MAX), Vec::new()),
        text: String::new(),
        source_map: SourceMap::default(),
        nav: None,
        local_nav: None,
        path: String::new(),
        methods: Vec::new(),
        classes: Vec::new(),
        budgets_hit: BTreeSet::new(),
        rounds: FinishRounds::default(),
        obscured: Vec::new(),
        verify: None,
        kotlin_output: None,
        kotlin_unit: None,
    }
}

/// The result of inferring and structuring one method.
struct Analysed {
    table: Option<TypeTable>,
    structured: Option<Structured>,
    tier: Tier,
    reasons: Vec<String>,
    bottom: bool,
    time: Duration,
}

/// The outcome of lifting one method of a unit.
struct LiftOutcome {
    ir: Option<MethodIr>,
    failure: Option<(String, bool)>,
    time: Duration,
    stage_ir: bool,
}

/// Lifts one method. Returns `(reason, verifier_rejected)` on failure.
fn lift_one(
    program: &Program<'_>,
    classes: &[ClassInfo<'_>],
    st: &MethodState,
    opts: &DecompileOptions,
) -> Result<MethodIr, (String, bool)> {
    let info = classes
        .binary_search_by_key(&st.class, |i| i.def.id)
        .ok()
        .and_then(|i| classes.get(i))
        .ok_or_else(|| ("lift: not-defined".to_owned(), false))?;
    let def = info
        .def
        .methods
        .get(st.index)
        .ok_or_else(|| ("lift: not-defined".to_owned(), false))?;
    let off = def
        .code
        .ok_or_else(|| ("lift: no-code".to_owned(), false))?;
    let dex = program
        .get_dex(info.def.dex)
        .ok_or_else(|| ("lift: not-defined".to_owned(), false))?;
    let code = dex
        .code(off)
        .map_err(|e| (format!("lift: format: {e}"), false))?;
    let mut fuel = Fuel::new(opts.budgets.lift);
    dexrs_lift::lift(program, info.def.dex, info.def, def, &code, &mut fuel).map_err(|e| {
        let reason = if e.kind() == "budget" {
            "budget".to_owned()
        } else {
            format!("lift: {}", e.kind())
        };
        (reason, e.verifier_rejects())
    })
}

/// Infers and structures one method: the expression tier, then (after an exhausted
/// budget) the statement tier, else the listing tier.
fn analyse(
    program: &Program<'_>,
    sigs: &UnitSignatures,
    ir: &MethodIr,
    opts: &DecompileOptions,
    target: OutputTarget,
    kotlin: Option<KotlinDecl>,
) -> Analysed {
    let mut decl = DeclaredTypes::of_method(ir, program, sigs);
    decl.kotlin = kotlin;
    let table = infer(ir, program, &decl, sigs, &mut Fuel::new(opts.budgets.infer));
    let bottom = table.has_bottom();
    if table.budget_exhausted() {
        return Analysed {
            table: Some(table),
            structured: None,
            tier: Tier::Listing,
            reasons: vec!["budget".to_owned()],
            bottom,
            time: Duration::ZERO,
        };
    }
    let mut reasons = Vec::new();
    let typing = Typing {
        table: &table,
        sigs,
    };
    let mut structured = None;
    let mut tier = Tier::Listing;
    for t in [Tier::Expression, Tier::Statement] {
        let mut fuel = Fuel::new(opts.budgets.structure);
        match structure_tier(ir, &typing, program, target, t, &mut fuel) {
            Ok(s) => {
                tier = t;
                structured = Some(s);
                break;
            }
            Err(e) => {
                let budget = e.reason() == "budget";
                if !reasons.iter().any(|r| r == e.reason()) {
                    reasons.push(e.reason().to_owned());
                }
                // A structuring failure other than the budget ends at the listing tier:
                // the statement tier uses the same region tree.
                if !budget {
                    break;
                }
            }
        }
    }
    Analysed {
        table: Some(table),
        structured,
        tier,
        reasons,
        bottom,
        time: Duration::ZERO,
    }
}

/// Structures method `m` at the statement tier, for a body that failed at the expression
/// tier.
pub(crate) fn restructure(cx: &Cx<'_, '_>, m: MethodId) -> Result<Structured, String> {
    let f = cx.fact(m).ok_or_else(|| "no IR".to_owned())?;
    let (Some(ir), Some(table)) = (&f.ir, &f.types) else {
        return Err("no IR".to_owned());
    };
    let typing = Typing {
        table,
        sigs: &cx.sigs,
    };
    let mut fuel = Fuel::new(cx.opts.budgets.structure);
    let target = match cx.target {
        IdiomTarget::Kotlin => OutputTarget::Kotlin,
        _ => OutputTarget::Java,
    };
    guarded(cx.program, m, || {
        structure_tier(ir, &typing, cx.program, target, Tier::Statement, &mut fuel)
            .map_err(|e| e.reason().to_owned())
    })
    .and_then(|r| r)
}

/// Resolves a method reference `m` to its Kotlin declaration in `kp`, falling back from the
/// referenced `MethodId` to its resolved defining declaration (`docs/KOTLIN.md` §2.3) so
/// inherited calls keep their Kotlin nullability.
fn resolve_kotlin_method(
    program: &Program<'_>,
    kp: &dexrs_kotlin::KotlinProgram,
    m: MethodId,
) -> Option<dexrs_types::KotlinDecl> {
    if let Some(d) = kp.kotlin_decl(program, m) {
        return Some(d);
    }
    for kind in [
        dexrs_model::InvokeKind::Virtual,
        dexrs_model::InvokeKind::Interface,
        dexrs_model::InvokeKind::Static,
    ] {
        if let Some((cid, idx)) = program.resolve_method_def(m, kind) {
            if let Some(def_id) = program
                .get_class_by_id(cid)
                .and_then(|c| c.methods.get(idx))
                .map(|md| md.id)
            {
                if def_id != m {
                    if let Some(d) = kp.kotlin_decl(program, def_id) {
                        return Some(d);
                    }
                }
            }
        }
    }
    None
}

/// Resolves a field reference `f` to its Kotlin slot in `kp`, falling back from the
/// referenced `FieldId` to its resolved defining declaration so inherited field reads keep
/// their Kotlin nullability.
fn resolve_kotlin_field(
    program: &Program<'_>,
    kp: &dexrs_kotlin::KotlinProgram,
    f: dexrs_model::FieldId,
) -> Option<dexrs_types::KotlinSlot> {
    if let Some(s) = kp.kotlin_slot(program, f) {
        return Some(s);
    }
    if let Some((cid, idx)) = program.resolve_field_def(f) {
        if let Some(def_id) = program
            .get_class_by_id(cid)
            .and_then(|c| c.fields.get(idx))
            .map(|fd| fd.id)
        {
            if def_id != f {
                return kp.kotlin_slot(program, def_id);
            }
        }
    }
    None
}

/// Runs `f`, in debug builds catching a panic and turning it into the reason
/// `panic: <method>: <message>`.
fn guarded<T>(program: &Program<'_>, m: MethodId, f: impl FnOnce() -> T) -> Result<T, String> {
    #[cfg(debug_assertions)]
    {
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)).map_err(|payload| {
            let msg = payload
                .downcast_ref::<&str>()
                .map(|s| (*s).to_owned())
                .or_else(|| payload.downcast_ref::<String>().cloned())
                .unwrap_or_else(|| "panic".to_owned());
            format!("panic: {}: {msg}", program.symbols().method_descriptor(m))
        })
    }
    #[cfg(not(debug_assertions))]
    {
        let _ = (program, m);
        Ok(f())
    }
}

/// The signatures of the unit's declarations that `sigs` ignored (`docs/DECOMPILE.md` §5),
/// and the method signatures whose parameter count still differs from the descriptor's,
/// which the skeleton prints with erased parameters: a method's (and its locals') go into
/// its state, a class's and its fields' are returned by class.
fn ignored_signatures(
    program: &Program<'_>,
    sigs: &UnitSignatures,
    states: &mut [MethodState],
) -> std::collections::BTreeMap<ClassId, Vec<String>> {
    let s = program.symbols();
    let mut by_class: std::collections::BTreeMap<ClassId, Vec<String>> =
        std::collections::BTreeMap::new();
    let to_method = |states: &mut [MethodState], m: MethodId, text: String| {
        if let Ok(i) = states.binary_search_by_key(&m, |st| st.id) {
            if let Some(st) = states.get_mut(i) {
                if !st.ignored_signatures.contains(&text) {
                    st.ignored_signatures.push(text);
                }
            }
        }
    };
    for ig in sigs.ignored() {
        let why = ignore_reason(&ig.reason);
        match ig.member {
            SignedMember::Method(m) => to_method(states, m, format!("method: {why}")),
            SignedMember::Local { method, local } => {
                to_method(states, method, format!("local {local}: {why}"));
            }
            SignedMember::Class(ty) => {
                if let Some(c) = program.class_id(ty) {
                    by_class.entry(c).or_default().push(format!("class: {why}"));
                }
            }
            SignedMember::Field(f) => {
                let Some(sym) = s.get_field(f) else { continue };
                if let Some(c) = program.class_id(sym.class) {
                    let name = s.get_string(sym.name).unwrap_or("?");
                    by_class
                        .entry(c)
                        .or_default()
                        .push(format!("field {name}: {why}"));
                }
            }
        }
    }
    // The skeleton's own alignment: a signature whose parameters still do not match the
    // descriptor's count prints erased.
    for i in 0..states.len() {
        let Some(m) = states.get(i).map(|st| st.id) else {
            continue;
        };
        let Some(g) = sigs.method(m).filter(|g| g.from_signature) else {
            continue;
        };
        let descriptor = s
            .get_method(m)
            .and_then(|x| s.get_proto(x.proto))
            .map_or(0, |p| p.params.len());
        if g.params.len() != descriptor {
            to_method(
                states,
                m,
                format!(
                    "method: {} signature parameters for {descriptor} descriptor parameters, \
                     printed erased",
                    g.params.len()
                ),
            );
        }
    }
    by_class
}

/// The report text of why a signature was ignored.
fn ignore_reason(r: &IgnoreReason) -> String {
    match r {
        IgnoreReason::Malformed(e) => format!("malformed ({e})"),
        IgnoreReason::UnknownTypeVariable(v) => format!("unknown type variable {v}"),
        IgnoreReason::ParamCount {
            signature,
            descriptor,
        } => format!("{signature} parameters for {descriptor} in the descriptor"),
        IgnoreReason::Erasure {
            signature,
            descriptor,
        } => format!("erases to {signature}, not {descriptor}"),
        IgnoreReason::TooDeep => "nested too deeply".to_owned(),
        IgnoreReason::Hierarchy => "does not fit the supertypes as they print".to_owned(),
    }
}

/// The types the stubs name.
fn known_types(program: &Program<'_>) -> Known {
    let s = program.symbols();
    let uoe = [
        "Ljava/lang/UnsupportedOperationException;",
        "Ljava/lang/IllegalStateException;",
        "Ljava/lang/RuntimeException;",
        "Ljava/lang/Error;",
    ]
    .iter()
    .find_map(|d| s.lookup_type(d));
    let uoe_ctor = uoe.and_then(|t| {
        let proto = s.lookup_proto_desc("(Ljava/lang/String;)V")?;
        s.lookup_method(t, "<init>", proto)
    });
    let assertion_error = s.lookup_type("Ljava/lang/AssertionError;");
    let assertion_error_ctor = assertion_error.and_then(|t| {
        let proto = s.lookup_proto_desc("(Ljava/lang/Object;)V")?;
        s.lookup_method(t, "<init>", proto)
    });
    Known {
        uoe,
        uoe_ctor,
        enum_: s.lookup_type("Ljava/lang/Enum;"),
        assertion_error,
        assertion_error_ctor,
        abstract_method_error: s.lookup_type("Ljava/lang/AbstractMethodError;"),
    }
}

/// What the pipeline keeps about class `def`.
fn class_info<'p>(
    program: &'p Program<'_>,
    plan: &Plan,
    def: &'p ClassDef,
    top: ClassId,
    opts: &DecompileOptions,
    irs: &StageIrs<'_>,
) -> ClassInfo<'p> {
    let decl = program.class_decl(def.ty);
    let anns = annotations::read(program, def);
    let alias = plan.aliases().class(def.ty);
    let nesting = alias.map_or(ClassNesting::TopLevel, |a| a.nesting);
    let declared = match (nesting, &decl) {
        (ClassNesting::Member, Some(d)) if d.simple_name.is_none() => ClassNesting::Anonymous,
        (ClassNesting::Member, Some(d)) if matches!(d.enclosing, Enclosing::Method(_)) => {
            ClassNesting::Local
        }
        (n, _) => n,
    };
    let outer = alias.and_then(|a| a.outer);
    let joined = def.id != top
        && decl
            .as_ref()
            .is_none_or(|d| matches!(d.enclosing, Enclosing::None));
    let record = record_shape(program, def, &anns, opts.budgets.lift, irs);
    ClassInfo {
        def,
        decl,
        anns,
        nesting,
        declared,
        outer,
        joined,
        erased: opts.erase_class.contains(&def.id),
        record,
    }
}

/// The record shape of `def`: a class whose superclass is `java.lang.Record` or d8's
/// `com.android.tools.r8.RecordTag`; its components from its `dalvik.annotation.Record`
/// annotation when it has one, otherwise its instance fields in component order
/// ([`crate::record_order`]); the canonical constructor takes exactly the components'
/// types.
fn record_shape(
    program: &Program<'_>,
    def: &ClassDef,
    anns: &ClassAnnotations,
    lift_budget: u64,
    irs: &StageIrs<'_>,
) -> Option<RecordShape> {
    let s = program.symbols();
    let sup = s.type_desc(def.superclass?);
    if sup != "Ljava/lang/Record;" && sup != "Lcom/android/tools/r8/RecordTag;" {
        return None;
    }
    let instance: Vec<FieldId> = def
        .fields
        .iter()
        .filter(|f| !f.access.is_static())
        .map(|f| f.id)
        .collect();
    let mut from_annotation = None;
    if let Some(a) = anns
        .class
        .iter()
        .find(|a| s.type_desc(a.ty) == "Ldalvik/annotation/Record;")
    {
        let names: Vec<String> = a
            .elements
            .iter()
            .filter(|(n, _)| s.get_string(*n) == Some("componentNames"))
            .flat_map(|(_, v)| match v {
                Val::Array(items) => items.clone(),
                _ => Vec::new(),
            })
            .filter_map(|v| match v {
                Val::Lit(dexrs_ast::Literal::Str(t)) => Some(t.to_string_lossy()),
                _ => None,
            })
            .collect();
        if !names.is_empty() {
            from_annotation = crate::record_order::FieldNames::new(program, &instance)
                .all(names.iter().map(String::as_str));
        }
    }
    // Without the annotation the DEX field order (sorted by name) is no evidence: the
    // order comes from the canonical constructor or the generated toString.
    let (components, order, ctor) = match from_annotation {
        Some(c) => (c, crate::record_order::source::ANNOTATION, None),
        None => crate::record_order::components(program, def, &instance, lift_budget, irs),
    };
    let types: Vec<TypeId> = components
        .iter()
        .filter_map(|&f| s.get_field(f).map(|x| x.ty))
        .collect();
    let canonical = ctor.or_else(|| {
        def.methods
            .iter()
            .find(|m| {
                s.get_method(m.id).is_some_and(|sym| {
                    s.get_string(sym.name) == Some("<init>")
                        && s.get_proto(sym.proto).is_some_and(|p| *p.params == *types)
                })
            })
            .map(|m| m.id)
    });
    Some(RecordShape {
        component_types: types.iter().map(|&t| jtype_of(s, t)).collect(),
        components,
        canonical,
        order,
    })
}

/// The binary name of class `c`, for reports.
pub(crate) fn class_name(program: &Program<'_>, c: ClassId) -> String {
    program
        .get_class_by_id(c)
        .map(|d| binary_name(program.symbols(), d.ty).replace('/', "."))
        .unwrap_or_default()
}

/// Whether `class` is `java.lang.Object`, whose constructor alone returns without calling
/// another constructor.
fn is_object(program: &Program<'_>, class: ClassId) -> bool {
    program
        .get_class_by_id(class)
        .is_some_and(|c| program.symbols().type_desc(c.ty) == "Ljava/lang/Object;")
}
