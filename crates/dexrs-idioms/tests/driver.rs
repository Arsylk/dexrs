//! The fixpoint driver with toy passes: termination, the round cap, determinism, list
//! order, per-method change attribution, the fuel budget, and the legalise hook.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    reason = "tests assert on inputs they built themselves"
)]

use std::sync::Mutex;

use dexrs_ast::{
    ClassAst, MemberAst, MemberKey, MethodAst, MethodKind, Stmt, SynthMethodAst, UnitAst,
};
use dexrs_idioms::{
    IdiomTarget, LEGALISE, MAX_ROUNDS, Pass, Plan, PlanParts, UnitFacts, UnitId, UnitParts,
    run_fixpoint, run_idioms, run_legalise,
};
use dexrs_ir::{Fuel, MethodIr};
use dexrs_model::{AccessFlags, ClassId, MethodId, Program, TypeId};
use dexrs_types::UnitSignatures;

fn no_lift(_: MethodId) -> Option<MethodIr> {
    None
}

const A: MethodId = MethodId(1);
const B: MethodId = MethodId(2);

/// One class with two empty methods, `A` and `B`.
fn unit() -> UnitAst {
    let mut c = ClassAst::new(ClassId(0), TypeId(0), AccessFlags::PUBLIC);
    for m in [A, B] {
        c.members.push(MemberAst::Method(MethodAst::new(
            m,
            MethodKind::Static,
            AccessFlags::STATIC,
            dexrs_ast::JType::VOID,
        )));
    }
    UnitAst {
        top: c.id,
        classes: vec![c],
    }
}

fn comments(u: &UnitAst, m: MethodId) -> usize {
    u.method(m).map_or(0, |(_, x)| {
        x.body
            .stmts
            .iter()
            .filter(|s| matches!(s, Stmt::Comment(_)))
            .count()
    })
}

fn push_comment(u: &mut UnitAst, m: MethodId, text: &str) {
    if let Some(x) = u.method_mut(m) {
        x.body.stmts.push(Stmt::Comment(text.into()));
    }
}

/// Adds a comment to method `0` until it holds `1` of them.
struct UpTo(MethodId, usize, &'static str);

impl Pass for UpTo {
    fn name(&self) -> &'static str {
        self.2
    }

    fn run(&self, unit: &mut UnitAst, _: &UnitFacts<'_>, _: &mut Fuel) -> bool {
        if comments(unit, self.0) < self.1 {
            push_comment(unit, self.0, self.2);
            true
        } else {
            false
        }
    }
}

/// Always changes method `0`.
struct Always(MethodId);

impl Pass for Always {
    fn name(&self) -> &'static str {
        "always"
    }

    fn run(&self, unit: &mut UnitAst, _: &UnitFacts<'_>, _: &mut Fuel) -> bool {
        push_comment(unit, self.0, "again");
        true
    }
}

/// Records the order passes run in.
struct Logging(&'static str, &'static Mutex<Vec<&'static str>>);

impl Pass for Logging {
    fn name(&self) -> &'static str {
        self.0
    }

    fn run(&self, _: &mut UnitAst, _: &UnitFacts<'_>, _: &mut Fuel) -> bool {
        self.1.lock().unwrap().push(self.0);
        false
    }
}

/// Spends `0` units of fuel itself, reporting a change while it can.
struct Hungry(u64);

impl Pass for Hungry {
    fn name(&self) -> &'static str {
        "hungry"
    }

    fn run(&self, unit: &mut UnitAst, _: &UnitFacts<'_>, fuel: &mut Fuel) -> bool {
        if fuel.consume(self.0).is_err() {
            return false;
        }
        push_comment(unit, A, "hungry");
        true
    }
}

/// Spends `0` units of fuel and adds a comment to `A`, once.
struct HungryOnce(u64);

impl Pass for HungryOnce {
    fn name(&self) -> &'static str {
        "hungry once"
    }

    fn run(&self, unit: &mut UnitAst, _: &UnitFacts<'_>, fuel: &mut Fuel) -> bool {
        if comments(unit, A) > 0 || fuel.consume(self.0).is_err() {
            return false;
        }
        push_comment(unit, A, "hungry");
        true
    }
}

/// Adds a synthesised method caused by `B`, once.
struct Synthesises;

impl Pass for Synthesises {
    fn name(&self) -> &'static str {
        "synthesises"
    }

    fn run(&self, unit: &mut UnitAst, _: &UnitFacts<'_>, _: &mut Fuel) -> bool {
        let c = &mut unit.classes[0];
        if c.synth_method("helper").is_some() {
            return false;
        }
        c.members.push(MemberAst::Synth(SynthMethodAst::new(
            "helper".into(),
            MemberKey::Method(B),
            AccessFlags::STATIC,
            dexrs_ast::JType::VOID,
        )));
        true
    }
}

/// Runs `f` with the facts of the one unit of an empty program.
fn with_facts<R>(f: impl FnOnce(&UnitFacts<'_>) -> R) -> R {
    let mut program = Program::new();
    program.finish().unwrap();
    program.build_xrefs();
    let plan = Plan::new(
        &program,
        PlanParts {
            units: vec![UnitParts {
                top: ClassId(0),
                classes: vec![],
            }],
            ..PlanParts::default()
        },
    )
    .unwrap();
    let sigs = UnitSignatures::new();
    let facts = UnitFacts {
        program: &program,
        plan: &plan,
        sigs: &sigs,
        methods: &[],
        lift_other: &no_lift,
        unit: UnitId(0),
    };
    f(&facts)
}

#[test]
fn the_fixpoint_stops_when_a_round_changes_nothing() {
    with_facts(|facts| {
        let mut u = unit();
        let once = UpTo(A, 1, "once");
        let thrice = UpTo(B, 3, "thrice");
        let passes: [&dyn Pass; 2] = [&once, &thrice];
        let r = run_fixpoint(&mut u, facts, &passes, &mut Fuel::unlimited());
        assert!(r.converged);
        assert!(!r.budget_exhausted);
        assert_eq!(
            r.rounds, 4,
            "three rounds change B, a fourth changes nothing"
        );
        assert_eq!(r.runs.len(), 8);
        assert_eq!(comments(&u, A), 1);
        assert_eq!(comments(&u, B), 3);
        assert_eq!(r.changed.get(&A), Some(&vec!["once"]));
        assert_eq!(r.changed.get(&B), Some(&vec!["thrice"]));
        assert!(r.any_change());
        // Run again: nothing changes, one round.
        let r = run_fixpoint(&mut u, facts, &passes, &mut Fuel::unlimited());
        assert!(r.converged && !r.any_change());
        assert_eq!(r.rounds, 1);
        assert!(r.changed.is_empty());
    });
}

#[test]
fn the_fixpoint_stops_at_the_round_cap() {
    with_facts(|facts| {
        let mut u = unit();
        let always = Always(A);
        let r = run_fixpoint(&mut u, facts, &[&always], &mut Fuel::unlimited());
        assert_eq!(r.rounds, MAX_ROUNDS);
        assert!(!r.converged);
        assert_eq!(r.runs.len(), 8);
        assert_eq!(comments(&u, A), 8);
        assert_eq!(r.changed.get(&A), Some(&vec!["always"]));
    });
}

#[test]
fn the_fixpoint_is_deterministic_and_runs_the_list_in_order() {
    static LOG: Mutex<Vec<&'static str>> = Mutex::new(Vec::new());
    with_facts(|facts| {
        let first = Logging("first", &LOG);
        let second = Logging("second", &LOG);
        let mut u = unit();
        let r = run_fixpoint(&mut u, facts, &[&second, &first], &mut Fuel::unlimited());
        assert_eq!(*LOG.lock().unwrap(), ["second", "first"]);
        assert_eq!(r.rounds, 1);
        let once = UpTo(A, 2, "a");
        let other = UpTo(B, 1, "b");
        let run = || {
            let mut u = unit();
            let r = run_fixpoint(&mut u, facts, &[&once, &other], &mut Fuel::unlimited());
            (u, r)
        };
        let (u1, r1) = run();
        let (u2, r2) = run();
        assert_eq!(u1, u2);
        assert_eq!(r1, r2);
    });
}

#[test]
fn the_budget_stops_the_fixpoint_and_is_reported() {
    with_facts(|facts| {
        // The driver's own charge (the unit's size plus one per run) runs out.
        let mut u = unit();
        let always = Always(A);
        let mut fuel = Fuel::new(10);
        let r = run_fixpoint(&mut u, facts, &[&always], &mut fuel);
        assert!(r.budget_exhausted);
        assert!(!r.converged);
        assert!(r.rounds < MAX_ROUNDS);
        assert!(fuel.is_exhausted());
        // A pass that exhausts the fuel itself stops the driver after its run.
        let mut u = unit();
        let hungry = Hungry(1_000);
        let r = run_fixpoint(&mut u, facts, &[&hungry], &mut Fuel::new(2_500));
        assert!(r.budget_exhausted);
        assert_eq!(comments(&u, A), 2);
        // A budget the work uses up exactly is not exhausted: one empty class (driver charge
        // 1) and a pass that changes nothing converge in one round.
        let mut one = UnitAst {
            top: ClassId(0),
            classes: vec![ClassAst::new(ClassId(0), TypeId(0), AccessFlags::PUBLIC)],
        };
        let idle = UpTo(A, 0, "idle");
        let mut fuel = Fuel::new(1);
        let r = run_fixpoint(&mut one, facts, &[&idle], &mut fuel);
        assert_eq!(
            (r.rounds, r.converged, r.budget_exhausted),
            (1, true, false)
        );
        assert_eq!(fuel.remaining(), 0);
        // A pass that spends exactly what is left finished its work too: round 1 charges 3
        // (two members plus one) and the pass 1,000, round 2 charges 4 (a comment more) and
        // the pass changes nothing.
        let mut u = unit();
        let mut fuel = Fuel::new(3 + 1_000 + 4);
        let r = run_fixpoint(&mut u, facts, &[&HungryOnce(1_000)], &mut fuel);
        assert_eq!(
            (r.rounds, r.converged, r.budget_exhausted),
            (2, true, false),
            "{r:?}"
        );
        assert_eq!(fuel.remaining(), 0);
        assert_eq!(comments(&u, A), 1);
        // One unit short, the budget is exhausted (the pass's charge took the unit the
        // driver held back) and the fixpoint stops.
        let mut u = unit();
        let mut fuel = Fuel::new(3 + 999);
        let r = run_fixpoint(&mut u, facts, &[&HungryOnce(1_000)], &mut fuel);
        assert!(r.budget_exhausted && !r.converged);
        assert_eq!(r.rounds, 1);
        assert!(fuel.is_exhausted());
        // Two short, the charge itself fails.
        let mut u = unit();
        let r = run_fixpoint(
            &mut u,
            facts,
            &[&HungryOnce(1_000)],
            &mut Fuel::new(3 + 998),
        );
        assert!(r.budget_exhausted);
        assert_eq!(comments(&u, A), 0);
        // The registered list on no fuel: the first charge fails, the budget is reported
        // exhausted, and legalise is skipped after the budget stop.
        let r = run_idioms(&mut unit(), facts, IdiomTarget::Java, &mut Fuel::new(0));
        assert!(r.budget_exhausted && !r.converged, "{r:?}");
        assert!(r.runs.iter().all(|x| x.pass != LEGALISE), "{r:?}");
        // An empty list charges nothing, so no fuel is enough.
        let r = run_fixpoint(&mut unit(), facts, &[], &mut Fuel::new(0));
        assert!(r.converged && !r.budget_exhausted && r.runs.is_empty());
    });
}

#[test]
fn a_synthesised_method_counts_for_its_cause() {
    with_facts(|facts| {
        let mut u = unit();
        let r = run_fixpoint(&mut u, facts, &[&Synthesises], &mut Fuel::unlimited());
        assert!(r.converged);
        assert_eq!(r.changed.get(&B), Some(&vec!["synthesises"]));
        assert!(!r.changed.contains_key(&A));
    });
}

#[test]
fn legalise_runs_once_and_the_full_list_converges() {
    with_facts(|facts| {
        let mut u = unit();
        // Legalise is one run of the one registered legalise pass, in round 0.
        let r = run_legalise(&mut u, facts, &mut Fuel::unlimited());
        assert_eq!(
            r.runs.iter().map(|x| (x.round, x.pass)).collect::<Vec<_>>(),
            [(0, LEGALISE)],
            "{r:?}"
        );
        assert!(!r.budget_exhausted);
        // The full list reaches its fixpoint, then legalise runs once more.
        let r = run_idioms(&mut u, facts, IdiomTarget::Java, &mut Fuel::unlimited());
        assert!(r.converged && !r.budget_exhausted, "{r:?}");
        assert!(r.rounds >= 1 && r.rounds <= MAX_ROUNDS);
        assert_eq!(r.runs.iter().filter(|x| x.pass == LEGALISE).count(), 1);
        assert_eq!(
            r.runs.last().map(|x| (x.round, x.pass)),
            Some((0, LEGALISE))
        );
        // An empty list does nothing.
        let r = run_fixpoint(&mut u, facts, &[], &mut Fuel::new(0));
        assert!(r.converged && !r.budget_exhausted && r.runs.is_empty());
    });
}
