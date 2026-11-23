//! The pass framework: the [`Pass`] trait, the pass lists, and the fixpoint driver of
//! `docs/DECOMPILE.md` §8.
//!
//! The pass list is `COMMON` (every row of the §8 pass table except records and legalise),
//! followed by the target's own list (`JAVA`: records). The two pass modules,
//! [`class`](crate::class) and [`expr`](crate::expr), register their passes; the driver
//! orders them by the table, whatever module they come from: a pass's
//! [`name`](Pass::name) must be its row's name exactly as [`COMMON_ORDER`] and
//! [`JAVA_ORDER`] spell it. A registered pass with any other name runs after the known
//! ones of its list, in name order.
//!
//! [`run_fixpoint`] runs a list in order, repeating it until no pass changes anything, at
//! most [`MAX_ROUNDS`] rounds. Legalise is not in the list: [`run_legalise`] runs it after
//! each fixpoint ([`run_idioms`] does both), and finish runs it again on every body it
//! rebuilds (`docs/DECOMPILE.md` §10).
//!
//! # Fuel
//!
//! The driver charges, before each pass run, one work unit per statement and expression of
//! the unit plus one, so that the idioms' work is bounded by the budget even when every pass
//! is linear and charges nothing itself; a pass whose work grows faster than the unit
//! charges the rest. When a charge fails, the driver's or a pass's, the driver stops and
//! reports it ([`FixpointReport::budget_exhausted`]); the pipeline turns that into the
//! fallback reason `budget` (`docs/DECOMPILE.md` §11). A budget that runs down to exactly
//! zero is not exhausted: a pass that finished every charge finished its work.
//!
//! [`Fuel`] keeps no record of a failed charge, so the driver hands each pass the budget
//! left plus one unit held back: a pass whose charges all succeed leaves at least that unit,
//! and a pass that finds the fuel empty spent the held unit too, which the real budget did
//! not have. A pass therefore sees one unit more in [`Fuel::remaining`] than the budget
//! holds.

use std::collections::BTreeMap;
use std::hash::{Hash, Hasher};

use dexrs_ast::{MemberAst, MemberKey, UnitAst};
use dexrs_ir::Fuel;
use dexrs_model::MethodId;

use crate::facts::UnitFacts;
use crate::tidy::IdiomOptions;
use crate::walk;

/// One idiom pass: a rewrite of a unit's AST with a pattern and a safety condition
/// (`docs/DECOMPILE.md` §8). A pass that cannot prove its condition leaves the code alone.
///
/// Passes are stateless and shared by every unit, possibly from several threads at once.
pub trait Pass: Send + Sync {
    /// The pass's name: its row of the §8 pass table, as [`COMMON_ORDER`] or [`JAVA_ORDER`]
    /// spells it (or [`LEGALISE`]).
    fn name(&self) -> &'static str;

    /// Runs the pass over `unit` and returns whether it changed something. The pass
    /// charges `fuel` for work beyond one visit of the unit (the driver charges that) and
    /// stops, leaving the unit consistent, when a charge fails.
    fn run(&self, unit: &mut UnitAst, facts: &UnitFacts<'_>, fuel: &mut Fuel) -> bool;

    /// The targets in whose units a plugin pass runs (`docs/KOTLIN.md` §7): only Java's by
    /// default. `dexrs-decompile`'s pass sets filter the plugin passes by it; the built-in
    /// passes are placed by `docs/KOTLIN.md` §3.2, not by this method.
    fn targets(&self) -> &'static [IdiomTarget] {
        &[IdiomTarget::Java]
    }
}

/// The most rounds the fixpoint runs.
pub const MAX_ROUNDS: u32 = 8;

/// The rows of `COMMON`, in the order of the pass table of `docs/DECOMPILE.md` §8: the
/// names the passes of both modules report.
pub const COMMON_ORDER: &[&str] = &[
    "inner and local classes",
    "access constructors",
    "accessors",
    "enums",
    "anonymous classes",
    "lambdas",
    "string concat",
    "string switch",
    "enum switch",
    "boxing",
    "compound assignment",
    "array initialisers",
    "class literals",
    "assert",
    "try-with-resources",
    "for loops",
    "for-each",
    "outer access",
    "field initialisers",
    "constructors",
    "constructor prologue",
    "generic casts",
];

/// The rows of the `JAVA` target's own list.
pub const JAVA_ORDER: &[&str] = &["records"];

/// The name of the legalise pass.
pub const LEGALISE: &str = "legalise";

/// The output target, which selects the target's own pass list after `COMMON`.
/// `dexrs-decompile` maps its `OutputTarget` to it (`docs/KOTLIN.md` §3.2).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[non_exhaustive]
pub enum IdiomTarget {
    /// Java source (`JAVA`: records).
    Java,
    /// Kotlin source (`docs/KOTLIN.md` §3.2). Its own rows are `dexrs-kotlin`'s `KOTLIN`
    /// passes, which this crate cannot name: `dexrs-decompile`'s pass sets place them, so
    /// [`order`](Self::order) lists none, and the `JAVA` rows (records) do not run.
    Kotlin,
}

impl IdiomTarget {
    /// The row names of the target's own list that this crate registers: `JAVA`'s for
    /// Java, none for Kotlin.
    #[must_use]
    pub const fn order(self) -> &'static [&'static str] {
        match self {
            Self::Java => JAVA_ORDER,
            Self::Kotlin => &[],
        }
    }

    /// The target's name as `--target` spells it: `java` or `kotlin`.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Java => "java",
            Self::Kotlin => "kotlin",
        }
    }
}

/// Every registered pass of both modules, legalise excluded.
fn registered() -> Vec<&'static dyn Pass> {
    let mut all = crate::class::passes();
    all.extend(crate::expr::passes());
    all.retain(|p| p.name() != LEGALISE);
    all
}

/// The passes of `all` whose names `order` lists, in its order, then those whose names no
/// list knows (`unknown`), in name order.
fn ordered(all: &[&'static dyn Pass], order: &[&str], unknown: bool) -> Vec<&'static dyn Pass> {
    let known = |n: &str| COMMON_ORDER.contains(&n) || JAVA_ORDER.contains(&n) || n == LEGALISE;
    let mut out: Vec<(usize, &'static str, &'static dyn Pass)> = all
        .iter()
        .filter_map(|p| {
            let n = p.name();
            if let Some(i) = order.iter().position(|o| *o == n) {
                Some((i, n, *p))
            } else if unknown && !known(n) {
                Some((order.len(), n, *p))
            } else {
                None
            }
        })
        .collect();
    // Stable: passes registered under one name keep their registration order.
    out.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(b.1)));
    out.into_iter().map(|(_, _, p)| p).collect()
}

/// The registered passes of `COMMON`, in table order (passes with names no list knows
/// included, last).
#[must_use]
pub fn common_passes() -> Vec<&'static dyn Pass> {
    ordered(&registered(), COMMON_ORDER, true)
}

/// The registered passes of `target`'s own list, in table order.
#[must_use]
pub fn target_passes(target: IdiomTarget) -> Vec<&'static dyn Pass> {
    ordered(&registered(), target.order(), false)
}

/// The full list for `target`: `COMMON`, then the target's own list.
#[must_use]
pub fn pass_list(target: IdiomTarget) -> Vec<&'static dyn Pass> {
    let mut v = common_passes();
    v.extend(target_passes(target));
    v
}

/// The full list for `target` under `options`: [`pass_list`], then the tidy passes of
/// `docs/DECOMPILE.md` §8.1 ([`tidy::passes_for`](crate::tidy::passes_for)) when
/// [`IdiomOptions::tidy`] is set. Each round runs the §8 passes first and the tidy passes
/// after them; legalise is not in the list.
#[must_use]
pub fn pass_list_with(target: IdiomTarget, options: &IdiomOptions) -> Vec<&'static dyn Pass> {
    let mut v = pass_list(target);
    v.extend(crate::tidy::passes_for(options));
    v
}

/// The legalise pass, once the expression module registers it.
#[must_use]
pub fn legalise_pass() -> Option<&'static dyn Pass> {
    crate::expr::legalise()
}

/// One run of one pass.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PassRun {
    /// The round, from 1 (0 for a legalise run).
    pub round: u32,
    /// The pass.
    pub pass: &'static str,
    /// Whether it reported a change.
    pub changed: bool,
}

/// What a fixpoint (or a legalise run) did to a unit.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FixpointReport {
    /// The rounds run.
    pub rounds: u32,
    /// Whether the last round changed nothing (the fixpoint was reached within
    /// [`MAX_ROUNDS`]); `false` when the cap or the budget stopped it.
    pub converged: bool,
    /// Whether the fuel ran out; the pipeline reports the reason `budget`.
    pub budget_exhausted: bool,
    /// Every pass run, in order.
    pub runs: Vec<PassRun>,
    /// For each method whose declaration or body a pass changed (a synthesised method
    /// counts for the member that caused it), the passes that changed it, each once, in the
    /// order of their first change (`docs/DECOMPILE.md` §10, step 4).
    pub changed: BTreeMap<MethodId, Vec<&'static str>>,
}

impl FixpointReport {
    /// Whether some pass changed something.
    #[must_use]
    pub fn any_change(&self) -> bool {
        self.runs.iter().any(|r| r.changed)
    }

    /// Appends `other`'s runs and changes (a legalise run after the fixpoint).
    pub fn absorb(&mut self, other: Self) {
        self.budget_exhausted |= other.budget_exhausted;
        self.runs.extend(other.runs);
        for (m, passes) in other.changed {
            let list = self.changed.entry(m).or_default();
            for p in passes {
                if !list.contains(&p) {
                    list.push(p);
                }
            }
        }
    }
}

/// The fingerprint of every method of `unit`: a hash of its declaration and body, with the
/// synthesised methods a method caused folded into it.
fn fingerprints(unit: &UnitAst) -> BTreeMap<MethodId, u64> {
    let mut out: BTreeMap<MethodId, u64> = BTreeMap::new();
    for c in &unit.classes {
        for m in &c.members {
            match m {
                MemberAst::Method(x) => {
                    let h = hash_of(x);
                    let e = out.entry(x.id).or_insert(0);
                    *e = e.wrapping_add(h);
                }
                MemberAst::Synth(s) => {
                    if let MemberKey::Method(cause) = s.cause {
                        let h = hash_of(s);
                        let e = out.entry(cause).or_insert(0);
                        *e = e.rotate_left(7).wrapping_add(h);
                    }
                }
                MemberAst::Field(_) | MemberAst::Class(_) => {}
            }
        }
    }
    out
}

fn hash_of<T: Hash>(x: &T) -> u64 {
    // Only compared within one run, so the hasher's unspecified algorithm does not matter.
    let mut h = std::collections::hash_map::DefaultHasher::new();
    x.hash(&mut h);
    h.finish()
}

/// The statements and expressions of every body and initialiser of `unit`.
fn unit_size(unit: &UnitAst) -> u64 {
    let mut n: u64 = 0;
    let mut add = |k: usize| n = n.saturating_add(k as u64);
    for c in &unit.classes {
        add(c.members.len());
        for m in &c.members {
            match m {
                MemberAst::Method(x) => add(walk::node_count(&x.body.stmts)),
                MemberAst::Synth(s) => add(walk::node_count(&s.body.stmts)),
                MemberAst::Field(f) => {
                    if let Some(e) = &f.init {
                        add(walk::for_each_expr_in(e, &mut |_| {}).nodes);
                    }
                }
                MemberAst::Class(_) => {}
            }
        }
        for k in &c.enum_constants {
            for a in &k.args {
                add(walk::for_each_expr_in(a, &mut |_| {}).nodes);
            }
        }
    }
    n
}

/// The state of one driver call: the method fingerprints and the report.
struct Runner {
    prints: BTreeMap<MethodId, u64>,
    report: FixpointReport,
}

impl Runner {
    fn new(unit: &UnitAst, converged: bool) -> Self {
        Self {
            prints: fingerprints(unit),
            report: FixpointReport {
                converged,
                ..FixpointReport::default()
            },
        }
    }

    /// Runs `pass` once, charging the unit's size first, and records the run.
    fn run(
        &mut self,
        pass: &dyn Pass,
        round: u32,
        unit: &mut UnitAst,
        facts: &UnitFacts<'_>,
        fuel: &mut Fuel,
        size: u64,
    ) -> bool {
        if fuel.consume(size.saturating_add(1)).is_err() {
            self.report.budget_exhausted = true;
            return false;
        }
        let left = fuel.remaining();
        let (changed, ran_out) = if let Some(held) = left.checked_add(1) {
            let mut lent = Fuel::new(held);
            let changed = pass.run(unit, facts, &mut lent);
            // An empty loan means a charge failed (or took the held unit, which the budget
            // did not have).
            let ran_out = lent.is_exhausted();
            *fuel = Fuel::new(lent.remaining().saturating_sub(1));
            (changed, ran_out)
        } else {
            // A budget of u64::MAX units is never spent in practice.
            let changed = pass.run(unit, facts, fuel);
            (changed, fuel.is_exhausted())
        };
        self.report.runs.push(PassRun {
            round,
            pass: pass.name(),
            changed,
        });
        if changed {
            let now = fingerprints(unit);
            for (m, h) in &now {
                if self.prints.get(m) != Some(h) {
                    let list = self.report.changed.entry(*m).or_default();
                    if !list.contains(&pass.name()) {
                        list.push(pass.name());
                    }
                }
            }
            self.prints = now;
        }
        if ran_out {
            self.report.budget_exhausted = true;
        }
        changed
    }
}

/// Runs `passes` over `unit` in order, repeating the list until a round changes nothing,
/// at most [`MAX_ROUNDS`] rounds, and stops early when `fuel` runs out. Deterministic: the
/// order is the list's and nothing depends on hashing order.
pub fn run_fixpoint(
    unit: &mut UnitAst,
    facts: &UnitFacts<'_>,
    passes: &[&dyn Pass],
    fuel: &mut Fuel,
) -> FixpointReport {
    if passes.is_empty() {
        return FixpointReport {
            converged: true,
            ..FixpointReport::default()
        };
    }
    let mut r = Runner::new(unit, false);
    for round in 1..=MAX_ROUNDS {
        r.report.rounds = round;
        let size = unit_size(unit);
        let mut any = false;
        for pass in passes {
            any |= r.run(*pass, round, unit, facts, fuel, size);
            if r.report.budget_exhausted {
                return r.report;
            }
        }
        if !any {
            r.report.converged = true;
            return r.report;
        }
    }
    r.report
}

/// Runs Java's legalise once over `unit` (no-op when the expression module registers none).
pub fn run_legalise(unit: &mut UnitAst, facts: &UnitFacts<'_>, fuel: &mut Fuel) -> FixpointReport {
    let Some(pass) = legalise_pass() else {
        return FixpointReport {
            converged: true,
            ..FixpointReport::default()
        };
    };
    run_legalise_with(unit, facts, pass, fuel)
}

/// Runs the legalise pass `pass` once over `unit`, as [`run_legalise`] runs Java's: the
/// driver charges the unit's size first and records the run in round 0
/// (`docs/KOTLIN.md` §3.2). Finish calls it with `dexrs-kotlin`'s Kotlin legalise for a
/// Kotlin unit wherever it calls [`run_legalise`] for a Java one.
pub fn run_legalise_with(
    unit: &mut UnitAst,
    facts: &UnitFacts<'_>,
    pass: &dyn Pass,
    fuel: &mut Fuel,
) -> FixpointReport {
    let mut r = Runner::new(unit, true);
    let size = unit_size(unit);
    r.run(pass, 0, unit, facts, fuel, size);
    r.report
}

/// The idioms of `docs/DECOMPILE.md` §1 for one unit: the fixpoint of `target`'s §8 list
/// ([`pass_list`], without the tidy passes), then legalise (skipped when the fixpoint ran out
/// of fuel). [`run_idioms_with`] runs the tidy passes too.
pub fn run_idioms(
    unit: &mut UnitAst,
    facts: &UnitFacts<'_>,
    target: IdiomTarget,
    fuel: &mut Fuel,
) -> FixpointReport {
    let passes = pass_list(target);
    run_list(unit, facts, &passes, fuel)
}

/// The idioms for one unit under `options`: the fixpoint of [`pass_list_with`] (the §8
/// passes, then the tidy passes when [`IdiomOptions::tidy`] is set), then legalise (skipped
/// when the fixpoint ran out of fuel).
pub fn run_idioms_with(
    unit: &mut UnitAst,
    facts: &UnitFacts<'_>,
    target: IdiomTarget,
    options: &IdiomOptions,
    fuel: &mut Fuel,
) -> FixpointReport {
    let passes = pass_list_with(target, options);
    run_list(unit, facts, &passes, fuel)
}

/// The fixpoint of `passes`, then legalise unless the fuel ran out.
fn run_list(
    unit: &mut UnitAst,
    facts: &UnitFacts<'_>,
    passes: &[&dyn Pass],
    fuel: &mut Fuel,
) -> FixpointReport {
    let mut report = run_fixpoint(unit, facts, passes, fuel);
    if !report.budget_exhausted {
        let legal = run_legalise(unit, facts, fuel);
        report.absorb(legal);
    }
    report
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Named(&'static str);

    impl Pass for Named {
        fn name(&self) -> &'static str {
            self.0
        }

        fn run(&self, _: &mut UnitAst, _: &UnitFacts<'_>, _: &mut Fuel) -> bool {
            false
        }
    }

    static FOR_LOOPS: Named = Named("for loops");
    static LAMBDAS: Named = Named("lambdas");
    static RECORDS: Named = Named("records");
    static ACCESSORS: Named = Named("accessors");
    static UNKNOWN_B: Named = Named("zz other");
    static UNKNOWN_A: Named = Named("aa other");
    static LEGAL: Named = Named(LEGALISE);

    #[test]
    fn passes_run_in_table_order_whatever_module_registers_them() {
        let all: Vec<&'static dyn Pass> = vec![
            &FOR_LOOPS, &UNKNOWN_B, &RECORDS, &LAMBDAS, &UNKNOWN_A, &ACCESSORS, &LEGAL,
        ];
        let names = |v: Vec<&'static dyn Pass>| v.iter().map(|p| p.name()).collect::<Vec<_>>();
        assert_eq!(
            names(ordered(&all, COMMON_ORDER, true)),
            ["accessors", "lambdas", "for loops", "aa other", "zz other"]
        );
        assert_eq!(
            names(ordered(&all, IdiomTarget::Java.order(), false)),
            ["records"]
        );
    }

    #[test]
    fn a_pass_runs_in_java_units_unless_it_says_otherwise() {
        assert_eq!(FOR_LOOPS.targets(), &[IdiomTarget::Java]);
        assert!(IdiomTarget::Kotlin.order().is_empty());
        assert_eq!(IdiomTarget::Java.order(), JAVA_ORDER);
        assert_eq!(IdiomTarget::Kotlin.name(), "kotlin");
        // The Kotlin list of this crate is COMMON's: records do not run.
        assert!(
            pass_list(IdiomTarget::Kotlin)
                .iter()
                .all(|p| !JAVA_ORDER.contains(&p.name()))
        );
    }

    #[test]
    fn the_table_lists_every_row_once() {
        assert_eq!(COMMON_ORDER.len(), 22);
        let mut all: Vec<&str> = COMMON_ORDER.iter().chain(JAVA_ORDER).copied().collect();
        all.sort_unstable();
        all.dedup();
        assert_eq!(all.len(), 23);
        assert!(!all.contains(&LEGALISE));
        // The registries are empty until the pass modules fill them.
        assert!(
            pass_list(IdiomTarget::Java)
                .iter()
                .all(|p| COMMON_ORDER.contains(&p.name()) || JAVA_ORDER.contains(&p.name()))
        );
    }
}
