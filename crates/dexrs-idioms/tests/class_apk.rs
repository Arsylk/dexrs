//! The class passes over every unit of the real applications named by `DEXRS_APKS`
//! (ignored by default, run by `scripts/check.sh --apk`): each unit is built as the
//! skeleton lays it out (every method lifted, inferred and structured), checked, run
//! through the class passes, and checked again. Per application the test prints the units,
//! the verdicts per pass with their reasons, the bodies that failed only after the passes,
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

mod class_common;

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
    regressions: Vec<String>,
    panics: Vec<String>,
    exhausted: usize,
    build: Duration,
    passes: Duration,
    slowest: Vec<(Duration, String)>,
}

impl Totals {
    fn add(&mut self, o: Self) {
        self.units += o.units;
        self.bodies += o.bodies;
        for (k, n) in o.fired {
            *self.fired.entry(k).or_default() += n;
        }
        for (k, n) in o.left {
            *self.left.entry(k).or_default() += n;
        }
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
        let (plan, groups) = class_common::plan_units(&program, None);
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
                            let regressions: Vec<String> =
                                class_common::regressions(&before, &after)
                                    .into_iter()
                                    .map(|(m, e)| {
                                        format!("{}: {e}", class_common::member_name(&program, m))
                                    })
                                    .collect();
                            (
                                before.len(),
                                verdicts,
                                regressions,
                                build,
                                passes,
                                fuel.is_exhausted(),
                            )
                        }));
                        mine.units += 1;
                        match r {
                            Ok((bodies, verdicts, regressions, build, passes, exhausted)) => {
                                mine.bodies += bodies;
                                for v in verdicts {
                                    let map = if v.fired {
                                        &mut mine.fired
                                    } else {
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
            println!("      {pass}: {n} {reason}");
        }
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
