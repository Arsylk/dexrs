//! The program-wide plan of `docs/DECOMPILE.md` §2: references, units, aliases, the name
//! environment, the throws table and the framework identity.
//!
//! Everything is computed once, deterministically in `ClassId` order, from the finished
//! program with its reverse-reference index built. Work runs in parallel over classes and
//! methods; results are merged in id order, so the plan does not depend on the thread
//! count.

pub(crate) mod aliases;
pub(crate) mod bridges;
pub(crate) mod env;
pub(crate) mod refs;
pub(crate) mod throws;
pub(crate) mod units;

use dexrs_idioms::{DeclRefs, FrameworkInfo, Plan, PlanParts, UnitParts};
use dexrs_model::Program;

use crate::options::DecompileOptions;

/// Computes the plan of `program` (`docs/DECOMPILE.md` §2). The program must be finished,
/// with its reverse-reference index built (`Program::build_xrefs`); without the index every
/// reference made by an instruction is missing and every synthetic class is its own unit.
///
/// The plan is a pure function of the program and the options' budgets: the units (rule
/// (2) applied to a fixpoint), the alias table with its override groups, the name
/// environment, the throws summaries with their call-graph fixpoint, and the framework
/// class set's identity.
#[must_use]
pub fn plan(program: &Program<'_>, opts: &DecompileOptions) -> Plan {
    let decl_refs = refs::collect(program);
    let memberships = units::memberships(program, &decl_refs);
    let bridges = bridges::Bridges::compute(program, &opts.erase_class);
    let aliases = aliases::compute(
        program,
        &memberships,
        &decl_refs,
        &bridges,
        opts.budgets.lift,
    );
    let env = env::compute(program, &aliases);
    let throws = throws::compute(program, &opts.budgets);
    let framework = program.framework().map(|set| FrameworkInfo {
        label: set.label().map(Into::into),
        classes: set.len(),
        digest: None,
    });
    let parts = PlanParts {
        units: units::to_parts(&memberships),
        aliases,
        env,
        throws,
        framework,
        decl_refs,
    };
    match Plan::new(program, parts) {
        Ok(plan) => plan,
        // The units are a partition of the classes by construction; should that ever not
        // hold, every class becomes its own unit rather than the plan failing.
        Err(_) => Plan::new(program, singletons(program)).unwrap_or_else(|_| empty_plan(program)),
    }
}

/// The units of `program` (`docs/DECOMPILE.md` §2, "Units"), as [`plan`] computes them:
/// rule (1) through the enclosing annotations, rule (2) to a fixpoint over the references
/// `decl_refs` and the program's index record, rule (3) for every other class. Sorted by
/// top-level class.
#[must_use]
pub fn plan_units(program: &Program<'_>, decl_refs: &DeclRefs) -> Vec<UnitParts> {
    units::compute(program, decl_refs)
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
