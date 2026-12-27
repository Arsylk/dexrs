//! The class passes over every unit of the real applications named by `DEXRS_APKS`
//! (ignored by default, run by `scripts/check.sh --apk`), under the pipeline's plan
//! (`dexrs_decompile::plan`): each unit is built as the skeleton lays it out (every method lifted, inferred and structured), checked, run
//! through the class passes, and checked again. Per application the test prints the units,
//! the verdicts per pass with their reasons (each subject once per reason), the
//! constructors still failing with `MissingCtorCall`, the bodies that failed only after the passes,
//! the time the passes took and the slowest units; it requires no panic and no regression.
//! The units run on all cores; the machine is shared, so times are as measured.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::print_stdout,
    clippy::print_stderr,
    clippy::indexing_slicing,
    clippy::cast_precision_loss,
    reason = "a test that prints what it measured and fails with the reason"
)]

use super::class_common;

use std::collections::BTreeMap;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use dexrs_container::Artifact;
use dexrs_idioms::class::run_class_passes;
use dexrs_ir::Fuel;

#[derive(Default)]
struct Totals {
    units: usize,
    bodies: usize,
    fired: BTreeMap<(&'static str, &'static str), usize>,
    left: BTreeMap<(&'static str, &'static str), usize>,
    /// Up to [`EXAMPLES`] subjects per left-alone reason, the first in unit order.
    examples: BTreeMap<(&'static str, &'static str), Vec<String>>,
    /// Constructors that still fail verify with `MissingCtorCall` after the passes.
    no_ctor_call: usize,
    /// Classes the plan's table makes inner, created or extended in another unit, that
    /// their own unit left with the outer parameter (the units would disagree on arity).
    desync: Vec<String>,
    regressions: Vec<String>,
    panics: Vec<String>,
    exhausted: usize,
    build: Duration,
    passes: Duration,
    slowest: Vec<(Duration, String)>,
}

impl Totals {
    fn add(&mut self, o: Self) {
        self.desync.extend(o.desync);
        self.units += o.units;
        self.bodies += o.bodies;
        for (k, n) in o.fired {
            *self.fired.entry(k).or_default() += n;
        }
        for (k, n) in o.left {
            *self.left.entry(k).or_default() += n;
        }
        for (k, v) in o.examples {
            let e = self.examples.entry(k).or_default();
            e.extend(v);
            e.sort();
            e.dedup();
            e.truncate(EXAMPLES);
        }
        self.no_ctor_call += o.no_ctor_call;
        self.regressions.extend(o.regressions);
        self.panics.extend(o.panics);
        self.exhausted += o.exhausted;
        self.build += o.build;
        self.passes += o.passes;
        self.slowest.extend(o.slowest);
        self.slowest.sort_by_key(|s| std::cmp::Reverse(s.0));
        self.slowest.truncate(20);
    }
}

/// How many example subjects the test prints per left-alone reason.
const EXAMPLES: usize = 3;

#[test]
#[ignore = "needs DEXRS_APKS; run by scripts/check.sh --apk"]
fn apk_class_passes_over_real_applications() {
    let apks = dexrs_testkit::real_apks();
    if apks.is_empty() {
        eprintln!("skipping apk_class_passes_over_real_applications: DEXRS_APKS is not set");
        return;
    }
    let Some(set) = class_common::class_set("apk_class_passes_over_real_applications") else {
        return;
    };
    for path in apks {
        let artifact = Artifact::open(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        let entries = artifact.dex_entries().expect("entries");
        let program = class_common::program(&entries, set);
        let t = Instant::now();
        // The pipeline's own plan: its alias table names R8-renamed enum constants after
        // their `<clinit>` strings, and it holds the inner-class table when the plan builds
        // one; the units are its units.
        let plan = dexrs_decompile::plan(
            &program,
            &dexrs_decompile::DecompileOptions::default(),
            &dexrs_decompile::Hooks::none(),
        );
        let groups: Vec<_> = plan
            .unit_ids()
            .filter_map(|id| plan.unit(id).map(|u| (id, u.top(), u.classes().to_vec())))
            .collect();
        let plan_time = t.elapsed();
        let next = AtomicUsize::new(0);
        let totals = Mutex::new(Totals::default());
        let threads = std::thread::available_parallelism().map_or(4, std::num::NonZero::get);
        let wall = Instant::now();
        std::thread::scope(|s| {
            for _ in 0..threads {
                s.spawn(|| {
                    let mut mine = Totals::default();
                    loop {
                        let i = next.fetch_add(1, Ordering::Relaxed);
                        let Some((id, top, classes)) = groups.get(i) else {
                            break;
                        };
                        let name = program
                            .symbols()
                            .type_desc(program.class_by_id(*top).ty)
                            .to_owned();
                        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                            let t = Instant::now();
                            let u = class_common::build_unit(&program, *id, *top, classes);
                            let build = t.elapsed();
                            let lift = |m| class_common::lift_one(&program, m);
                            let facts = class_common::facts_with(&program, &plan, &u, &lift);
                            let before = class_common::health(&u.unit, &facts);
                            let mut unit = u.unit.clone();
                            let mut fuel = Fuel::new(500_000_000);
                            let t = Instant::now();
                            let verdicts = run_class_passes(&mut unit, &facts, &mut fuel);
                            let passes = t.elapsed();
                            let after = class_common::health(&unit, &facts);
                            // A class the plan's table makes inner and other units create
                            // is rewritten whatever the type check says (the units must agree
                            // on its constructors' arity): a body of it failing afterwards is
                            // expected (finish drops it a tier) and listed apart.
                            let forced: std::collections::BTreeSet<dexrs_model::ClassId> = verdicts
                                .iter()
                                .filter(|v| v.fired && v.reason == "inner class (the plan's table)")
                                .filter_map(|v| {
                                    if let dexrs_ast::MemberKey::Class(c) = v.subject {
                                        Some(c)
                                    } else {
                                        None
                                    }
                                })
                                .collect();
                            let in_forced = |m: dexrs_ast::MemberKey| {
                                let ty = match m {
                                    dexrs_ast::MemberKey::Method(x) => {
                                        program.symbols().get_method(x).map(|s| s.class)
                                    }
                                    dexrs_ast::MemberKey::Field(x) => {
                                        program.symbols().get_field(x).map(|s| s.class)
                                    }
                                    dexrs_ast::MemberKey::Class(_) => None,
                                };
                                ty.and_then(|t| program.class_id(t))
                                    .is_some_and(|c| forced.contains(&c))
                            };
                            let (expected, regressions): (Vec<_>, Vec<_>) =
                                class_common::regressions(&before, &after)
                                    .into_iter()
                                    .partition(|(m, _)| in_forced(*m));
                            let name = |(m, e): (dexrs_ast::MemberKey, String)| {
                                format!("{}: {e}", class_common::member_name(&program, m))
                            };
                            let regressions: Vec<String> =
                                regressions.into_iter().map(name).collect();
                            let expected: Vec<String> = expected.into_iter().map(name).collect();
                            let mut desync: Vec<String> = expected
                                .into_iter()
                                .map(|e| format!("forced, fails: {e}"))
                                .collect();
                            if let Some(table) = plan.inner_table() {
                                for c in &unit.classes {
                                    let Some(d) = table.get(c.id) else {
                                        continue;
                                    };
                                    let elsewhere = d.dropped.keys().any(|m| {
                                        !facts.all_refs_in_unit(dexrs_idioms::RefKey::Method(*m))
                                    });
                                    let done = d.outer_field.is_some_and(|f| {
                                        c.field(f).is_some_and(|x| x.hidden.is_some())
                                    });
                                    if elsewhere && !done {
                                        // With what the inner-classes pass said of it.
                                        let key = dexrs_ast::MemberKey::Class(c.id);
                                        let mut why: Vec<&str> = verdicts
                                            .iter()
                                            .filter(|v| {
                                                v.pass == "inner and local classes"
                                                    && v.subject == key
                                            })
                                            .map(|v| v.reason)
                                            .collect();
                                        why.dedup();
                                        desync.push(format!(
                                            "{} ({})",
                                            class_common::member_name(&program, key),
                                            why.join(", ")
                                        ));
                                    }
                                }
                            }
                            let no_ctor_call = after
                                .values()
                                .filter(|r| {
                                    r.as_ref().is_err_and(|e| e.contains("MissingCtorCall"))
                                })
                                .count();
                            let verdicts: Vec<_> = verdicts
                                .into_iter()
                                .map(|v| {
                                    let n = class_common::member_name(&program, v.subject);
                                    (v, n)
                                })
                                .collect();
                            (
                                before.len(),
                                verdicts,
                                regressions,
                                build,
                                passes,
                                fuel.is_exhausted(),
                                no_ctor_call,
                                desync,
                            )
                        }));
                        mine.units += 1;
                        match r {
                            Ok((
                                bodies,
                                verdicts,
                                regressions,
                                build,
                                passes,
                                exhausted,
                                no_ctor_call,
                                desync,
                            )) => {
                                mine.desync.extend(desync);
                                mine.bodies += bodies;
                                mine.no_ctor_call += no_ctor_call;
                                // A verdict the fixpoint repeats round after round counts once.
                                let mut seen = std::collections::BTreeSet::new();
                                for (v, subject) in verdicts {
                                    if !seen.insert((v.pass, v.reason, v.fired, subject.clone())) {
                                        continue;
                                    }
                                    let map = if v.fired {
                                        &mut mine.fired
                                    } else {
                                        let e =
                                            mine.examples.entry((v.pass, v.reason)).or_default();
                                        if e.len() < EXAMPLES && !e.contains(&subject) {
                                            e.push(subject);
                                        }
                                        &mut mine.left
                                    };
                                    *map.entry((v.pass, v.reason)).or_default() += 1;
                                }
                                mine.regressions.extend(regressions);
                                mine.exhausted += usize::from(exhausted);
                                mine.build += build;
                                mine.passes += passes;
                                mine.slowest.push((passes, name));
                                mine.slowest.sort_by_key(|s| std::cmp::Reverse(s.0));
                                mine.slowest.truncate(20);
                            }
                            Err(_) => mine.panics.push(name),
                        }
                    }
                    totals.lock().unwrap().add(mine);
                });
            }
        });
        let t = totals.into_inner().unwrap();
        println!(
            "== {}: {} units, {} checked bodies; plan {} ms, wall {} s on {threads} threads, \
             build {} s and passes {} s summed over threads; {} budgets exhausted",
            path.display(),
            t.units,
            t.bodies,
            plan_time.as_millis(),
            wall.elapsed().as_secs(),
            t.build.as_secs(),
            t.passes.as_secs_f64(),
            t.exhausted
        );
        println!("   fired:");
        for ((pass, reason), n) in &t.fired {
            println!("      {pass}: {n} {reason}");
        }
        println!("   left alone:");
        for ((pass, reason), n) in &t.left {
            let e = t
                .examples
                .get(&(*pass, *reason))
                .map(|v| v.join(", "))
                .unwrap_or_default();
            println!("      {pass}: {n} {reason} (e.g. {e})");
        }
        println!(
            "   constructors failing verify with MissingCtorCall after the class passes: {}",
            t.no_ctor_call
        );
        println!(
            "   classes the plan's table makes inner, created or extended elsewhere: left with \
             their outer parameter by their own unit {:?}; bodies failing after the table's \
             rewrite {:?}",
            t.desync
                .iter()
                .filter(|d| !d.starts_with("forced"))
                .collect::<Vec<_>>(),
            t.desync
                .iter()
                .filter(|d| d.starts_with("forced"))
                .collect::<Vec<_>>()
        );
        println!("   slowest units in the passes:");
        for (d, n) in &t.slowest {
            println!("      {} ms {n}", d.as_millis());
        }
        println!("   regressions: {}", t.regressions.len());
        for r in t.regressions.iter().take(40) {
            println!("      {r}");
        }
        assert!(t.panics.is_empty(), "panics in {:?}", t.panics);
        assert!(
            t.regressions.is_empty(),
            "{} bodies failed only after the passes",
            t.regressions.len()
        );
    }
}
