//! The program-wide plan of `docs/DECOMPILE.md` §2: references, units, aliases, the name
//! environment, the throws table and the framework identity.
//!
//! Everything is computed once, deterministically in `ClassId` order, from the finished
//! program with its reverse-reference index built. Work runs in parallel over classes and
//! methods; results are merged in id order, so the plan does not depend on the thread
//! count.

pub(crate) mod access;
pub(crate) mod aliases;
pub(crate) mod bridges;
pub(crate) mod env;
pub(crate) mod headers;
pub(crate) mod inner;
pub(crate) mod legal;
pub(crate) mod obscured;
pub(crate) mod passed;
pub(crate) mod refs;
pub(crate) mod shadowed;
pub(crate) mod throws;
pub(crate) mod units;

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use dexrs_idioms::{DeclRefs, FrameworkInfo, Plan, PlanParts, StagePlan, UnitParts};
use dexrs_ir::Fuel;
use dexrs_kotlin::{KotlinBudgets, KotlinOptions, KotlinPlanned};
use dexrs_model::{MethodId, Program};
use dexrs_plugin::Hooks;
use dexrs_structure::OutputTarget;

use crate::options::DecompileOptions;
use crate::stage::{HooksRecord, StageIrs, StageRun};

/// Computes the plan of `program` (`docs/DECOMPILE.md` §2) for a run with `hooks`
/// ([`Hooks::none`] for the Phase 3 pipeline). The program must be finished, with its
/// reverse-reference index built (`Program::build_xrefs`); without the index every
/// reference made by an instruction is missing and every synthetic class is its own unit.
///
/// The plan is a pure function of the program, the options, the enabled plugins with their
/// versions and options, the registered pipelines with their versions and the JVM helper's
/// identity: the units (rule (2) applied to a fixpoint), the alias table with its override
/// groups, the name environment, the throws summaries with their call-graph fixpoint, the
/// framework class set's identity, the inner-class decisions of the member classes
/// (`docs/DECOMPILE.md` §8, [`Plan::inner`]), made once from each class's own constructors
/// so that every unit that creates or extends a class applies the same one, the
/// constructors classes print for superclass constructors the program runs on them directly
/// (§9, [`Plan::passed_ctors`]), and the constructors synthesised for the classes R8 left without one (§9,
/// [`Plan::synthesised_ctor`]), decided once so that a class and its subclasses in other
/// units agree.
///
/// With an IR stage (`docs/DEOBF.md` §1.3) it runs, in order: the declaration references;
/// the stage's facts; the stage over every method with code; the references the cleaned IRs
/// add; then units, aliases, the name environment, throws and the inner table, which read
/// the cleaned IRs ([`ir_of`](crate::ir_of)). The plan records the run's hooks
/// ([`StageRun`], `plan.stage()`) whenever it has plugins or hooks to record; a JVM helper
/// failure met on the way becomes the plan's fatal error, which
/// [`decompile_unit`](crate::decompile_unit()) and [`export`](crate::export()) report. One
/// the stage meets in step 3 stops the stage after the chunk of methods that met it, and
/// the plan then holds only the units, the framework's identity and the run.
#[must_use]
pub fn plan(program: &Program<'_>, opts: &DecompileOptions, hooks: &Hooks<'_>) -> Plan {
    plan_inner(program, opts, hooks, None).unwrap_or_else(|| empty_plan(program))
}

/// Cancellable variant of [`plan`]. Returns `None` if `cancel` becomes `true` before planning
/// finishes; when `cancel` stays `false`, produces a plan identical to [`plan`].
#[must_use]
pub fn plan_cancellable(
    program: &Program<'_>,
    opts: &DecompileOptions,
    hooks: &Hooks<'_>,
    cancel: &AtomicBool,
) -> Option<Plan> {
    plan_inner(program, opts, hooks, Some(cancel))
}

fn plan_inner(
    program: &Program<'_>,
    opts: &DecompileOptions,
    hooks: &Hooks<'_>,
    cancel: Option<&AtomicBool>,
) -> Option<Plan> {
    let is_cancelled = || cancel.is_some_and(|c| c.load(Ordering::Relaxed));
    if is_cancelled() {
        return None;
    }
    let mut decl_refs = refs::collect(program);
    if is_cancelled() {
        return None;
    }
    let record = HooksRecord::of(opts, hooks);
    let run: Option<StageRun> = match hooks.stage {
        Some(stage) => Some(StageRun::compute(program, opts, hooks, stage)),
        None => (!record.is_none()).then(|| StageRun::without_stage(record)),
    };
    if is_cancelled() {
        return None;
    }
    // A JVM helper failure the stage met stops the run: every unit and the export refuse
    // the plan, so nothing more is computed for it.
    let run = match run {
        Some(r) if r.fatal().is_some() => return Some(fatal_plan(program, &decl_refs, r)),
        other => other,
    };
    if let Some(run) = &run {
        let added = run.added_refs();
        if added.iter().next().is_some() {
            for (k, from) in added.iter() {
                for &c in from {
                    decl_refs.add(k, c);
                }
            }
            decl_refs.finish();
        }
    }
    let irs = StageIrs::new(run.as_ref(), opts, hooks);
    if is_cancelled() {
        return None;
    }
    // Kotlin plan call 1 (`docs/KOTLIN.md` §2.1): after steps 1–4 of DEOBF §1.3 and before
    // step 5 (units and aliases). Absent under `--target java`, so Java is untouched.
    let mut kotlin_fuel = Fuel::new(opts.budgets.kotlin_plan);
    let kotlin_program = (opts.target == OutputTarget::Kotlin).then(|| {
        let kopts = KotlinOptions {
            compose_plain: opts.compose_plain,
            stripped: opts.kotlin_stripped,
            libraries: opts.kotlin_libraries.clone(),
            budgets: KotlinBudgets {
                plan: opts.budgets.kotlin_plan,
                method: opts.budgets.kotlin,
            },
        };
        let lift_budget = opts.budgets.lift;
        let lift_other = |m: MethodId| {
            irs.ir(program, m, &mut Fuel::new(lift_budget))
                .map(std::borrow::Cow::into_owned)
        };
        dexrs_kotlin::plan(program, &kopts, &lift_other, &mut kotlin_fuel)
    });
    if is_cancelled() {
        return None;
    }
    let memberships = units::memberships(program, &decl_refs, kotlin_program.as_ref());
    // How the hierarchies print; Kotlin's own rules decide a `--target kotlin` run's.
    let hierarchy = (opts.target == OutputTarget::Java)
        .then(|| Arc::new(headers::compute(program, &opts.erase_class)));
    let bridges = hierarchy.as_deref().map_or_else(
        || bridges::Bridges::compute(program, &opts.erase_class),
        bridges::Bridges::of,
    );
    if is_cancelled() {
        return None;
    }
    let mut aliases = aliases::compute(
        program,
        &memberships,
        &decl_refs,
        &bridges,
        &aliases::AliasOptions {
            lift_budget: opts.budgets.lift,
            rename_short: opts.rename_short,
            names: hooks.names,
            kotlin: kotlin_program.as_ref(),
            hierarchy: hierarchy.as_deref(),
            user_renames: opts.user_renames.as_deref(),
        },
        &irs,
    );
    if is_cancelled() {
        return None;
    }
    let env = env::compute(program, &aliases);
    let throws = throws::compute(program, &opts.budgets, &irs, &bridges, cancel)?;
    if is_cancelled() {
        return None;
    }
    // The constructors classes print for superclass constructors the program runs on them
    // directly (`docs/DECOMPILE.md` §9): before the inner table, which leaves those classes
    // out.
    let passed = passed::table(program, &throws, opts.budgets.lift, &irs);
    passed::mark(program, &passed, &mut aliases);
    if is_cancelled() {
        return None;
    }
    let framework = framework_info(program);
    let parts = PlanParts {
        units: units::to_parts(&memberships),
        aliases,
        env,
        throws,
        framework,
        decl_refs,
    };
    let mut plan = match Plan::new(program, parts) {
        Ok(plan) => plan,
        // The units are a partition of the classes by construction; should that ever not
        // hold, every class becomes its own unit rather than the plan failing.
        Err(_) => Plan::new(program, singletons(program)).unwrap_or_else(|_| empty_plan(program)),
    }
    .with_passed_ctors(program.symbols(), passed);
    if let Some(h) = hierarchy {
        plan = plan.with_hierarchy(h);
    }
    // Kotlin plan call 2 (`docs/KOTLIN.md` §2.1): after step 5 has formed the units,
    // computing unit languages with the fallback repetition, file groups, candidate units
    // and census.
    if let Some(kp) = kotlin_program {
        let added = run.as_ref().map(StagePlan::added_refs);
        let lift_budget = opts.budgets.lift;
        let lift_other = |m: MethodId| {
            irs.ir(program, m, &mut Fuel::new(lift_budget))
                .map(std::borrow::Cow::into_owned)
        };
        let units = dexrs_kotlin::languages_cancellable(
            &kp,
            program,
            plan.units(),
            added,
            &lift_other,
            &mut kotlin_fuel,
            cancel,
        )?;
        plan = plan.with_kotlin(Arc::new(KotlinPlanned { program: kp, units }));
    }
    if is_cancelled() {
        return None;
    }
    if let Some(f) = irs.failure() {
        if let Some(run) = &run {
            run.note_fatal(f);
        }
    }
    drop(irs);
    if let Some(run) = run {
        plan = plan.with_stage(Arc::new(run));
    }
    let run = StageRun::of(&plan);
    let irs = StageIrs::new(run, opts, hooks);
    let table = inner::table(program, &plan, opts.budgets.lift, &irs);
    if is_cancelled() {
        return None;
    }
    if let (Some(f), Some(run)) = (irs.failure(), run) {
        run.note_fatal(f);
    }
    drop(irs);
    // The constructors `docs/DECOMPILE.md` §9 synthesises read the units and the throws
    // table, so they are decided once the plan holds both.
    let synthesised = crate::stubs::synthesised_table(program, &plan);
    let access = if opts.target == OutputTarget::Kotlin {
        std::collections::BTreeMap::new()
    } else {
        access::table(program, &plan)
    };
    Some(
        plan.with_inner(table)
            .with_synthesised_ctors(synthesised)
            .with_class_access(access),
    )
}

/// Recomputes only the [`AliasTable`](dexrs_ast::AliasTable) and [`NameEnv`](dexrs_ast::NameEnv)
/// of `base_plan` under `opts` (typically after a [`UserRenames`](crate::UserRenames) edit),
/// reusing `base_plan`'s `StageRun`, `KotlinPlanned`, `decl_refs`, `units`, `throws`,
/// `inner`, `synthesised_ctors` and `passed_ctors` via `Arc::clone`.
///
/// Never re-runs `StageRun::compute` (`IrStage::scan` / `merge`), `dexrs_kotlin::plan`,
/// `dexrs_kotlin::languages`, or `throws::compute`, and produces aliases and name
/// environments identical to a full [`plan`] call.
#[must_use]
pub fn replan_aliases(
    program: &Program<'_>,
    base_plan: &Plan,
    opts: &DecompileOptions,
    hooks: &Hooks<'_>,
) -> Plan {
    if base_plan.stage().and_then(StagePlan::fatal).is_some() {
        return base_plan.clone();
    }
    let decl_refs = base_plan.decl_refs();
    let run = StageRun::of(base_plan);
    let irs = StageIrs::new(run, opts, hooks);
    let kotlin_program = crate::kotlin_plan::of(base_plan).map(|kp| &kp.program);
    let memberships = units::memberships(program, decl_refs, kotlin_program);
    let hierarchy = base_plan.hierarchy();
    let bridges = hierarchy.map_or_else(
        || bridges::Bridges::compute(program, &opts.erase_class),
        bridges::Bridges::of,
    );
    let mut aliases = aliases::compute(
        program,
        &memberships,
        decl_refs,
        &bridges,
        &aliases::AliasOptions {
            lift_budget: opts.budgets.lift,
            rename_short: opts.rename_short,
            names: hooks.names,
            kotlin: kotlin_program,
            hierarchy,
            user_renames: opts.user_renames.as_deref(),
        },
        &irs,
    );
    // No rename changes a constructor's parameters.
    for def in program.classes() {
        for p in base_plan.passed_ctors(def.id) {
            aliases.set_ctor_markers(def.ty, p.ctor, p.markers);
        }
    }
    let env = env::compute(program, &aliases);
    if let (Some(f), Some(run)) = (irs.failure(), run) {
        run.note_fatal(f);
    }
    drop(irs);
    base_plan.clone().with_aliases_and_env(aliases, env)
}

/// The units of `program` (`docs/DECOMPILE.md` §2, "Units"), as [`plan`] computes them:
/// rule (1) through the enclosing annotations, rule (2) to a fixpoint over the references
/// `decl_refs` and the program's index record, rule (3) for every other class. Sorted by
/// top-level class.
#[must_use]
pub fn plan_units(program: &Program<'_>, decl_refs: &DeclRefs) -> Vec<UnitParts> {
    units::compute(program, decl_refs)
}

/// The plan of a run the IR stage stopped (`run.fatal()` holds the first JVM helper failure
/// in `MethodId` order): the program's units over the declaration references, the
/// framework's identity and the run, and no aliases, name environment, throws or inner
/// table, which no caller reaches since every unit and the export refuse the plan
/// (`docs/PLUGINS.md` §3.2).
fn fatal_plan(program: &Program<'_>, decl_refs: &DeclRefs, run: StageRun) -> Plan {
    let memberships = units::memberships(program, decl_refs, None);
    let parts = PlanParts {
        units: units::to_parts(&memberships),
        framework: framework_info(program),
        ..PlanParts::default()
    };
    let plan = Plan::new(program, parts)
        .or_else(|_| Plan::new(program, singletons(program)))
        .unwrap_or_else(|_| empty_plan(program));
    plan.with_stage(Arc::new(run))
}

/// The framework class set's identity.
fn framework_info(program: &Program<'_>) -> Option<FrameworkInfo> {
    program.framework().map(|set| FrameworkInfo {
        label: set.label().map(Into::into),
        classes: set.len(),
        digest: None,
    })
}

/// Every class its own unit.
fn singletons(program: &Program<'_>) -> PlanParts {
    PlanParts {
        units: program
            .classes()
            .map(|c| UnitParts {
                top: c.id,
                classes: Vec::new(),
            })
            .collect(),
        ..PlanParts::default()
    }
}

/// The plan of no unit.
#[allow(
    clippy::expect_used,
    reason = "Plan::new refuses only inconsistent units, and the default parts list none"
)]
fn empty_plan(program: &Program<'_>) -> Plan {
    Plan::new(program, PlanParts::default()).expect("a plan without units is always valid")
}
