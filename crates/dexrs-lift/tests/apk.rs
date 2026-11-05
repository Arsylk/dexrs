//! Lifts and verifies every method of the real applications named by `DEXRS_APKS`
//! (ignored by default, run by `scripts/check.sh --apk`): the "(apk)" half of the Phase 2
//! acceptance item for the lifter.
//!
//! Every method with code of every class definition (shadowed ones included) is lifted
//! on all cores and checked with `dexrs_ir::verify` and `dexrs_ir::verify_with`, with no
//! failure tolerated, and against its code item's instruction positions. The
//! run prints the counts, the lift errors by kind with the first 20 methods and offsets
//! of each, the time spent lifting and the slowest methods. It requires zero verifier
//! failures; lift errors are input the lifter rejects, and are listed. In release builds
//! no method may take more than 50 ms to lift; a method over the bound is lifted three
//! more times and its fastest time counts, because the machine is shared.

#![allow(
    clippy::unwrap_used,
    clippy::panic,
    clippy::print_stdout,
    clippy::cast_precision_loss,
    reason = "tests fail by panicking on the inputs they chose and print what they measured"
)]

mod common;

use std::time::{Duration, Instant};

use common::Outcome;
use dexrs_model::ClassDef;

const PER_METHOD: Duration = Duration::from_millis(50);

#[test]
#[ignore = "needs DEXRS_APKS; run by scripts/check.sh --apk"]
fn apk_every_method_lifts_and_verifies() {
    let apks = dexrs_testkit::real_apks();
    assert!(
        !apks.is_empty(),
        "set DEXRS_APKS to the applications to lift"
    );
    for path in &apks {
        let artifact = common::open(path);
        let entries = common::entries(&artifact);
        let load = Instant::now();
        let program = common::program(&entries);
        let load = load.elapsed();
        let classes: Vec<&ClassDef> = program.definitions().collect();
        let threads = std::thread::available_parallelism().map_or(4, usize::from);
        let chunk = classes.len().div_ceil(threads).max(1);
        let wall = Instant::now();
        let mut total = Outcome::default();
        std::thread::scope(|s| {
            let handles: Vec<_> = classes
                .chunks(chunk)
                .map(|part| {
                    let program = &program;
                    s.spawn(move || {
                        let mut out = Outcome::default();
                        for class in part {
                            for method in &class.methods {
                                common::lift_one(program, class, method, &mut out);
                            }
                        }
                        out
                    })
                })
                .collect();
            for h in handles {
                total.merge(h.join().unwrap());
            }
        });
        let wall = wall.elapsed();
        println!(
            "{}: {} DEX files, {} class definitions loaded in {load:.3?}",
            path.display(),
            entries.len(),
            classes.len()
        );
        println!(
            "  {} methods with code, {} lifted and verified, {} code units, {} IR instructions, \
             {} blocks",
            total.methods, total.lifted, total.units, total.insts, total.blocks
        );
        println!(
            "  lifting: {:.3?} on {threads} threads ({:.3?} of thread time, {:.1} us per method)",
            wall,
            total.time,
            total.time.as_secs_f64() * 1e6 / total.methods.max(1) as f64
        );
        println!("  {}", total.locals);
        println!(
            "  fuel: {} units in all, at most {} for one method ({})",
            total.fuel, total.max_fuel.0, total.max_fuel.1
        );
        let failed: usize = total.errors.values().map(|e| e.0).sum();
        println!("  lift errors: {failed}");
        print!("{}", total.error_summary());
        for (dt, name, units) in &total.slowest {
            println!("  slow: {dt:9.3?} {units:6} units {name}");
        }
        assert!(
            total.verify_failures.is_empty(),
            "{} verifier failures, the first:\n{}",
            total.verify_failures.len(),
            total
                .verify_failures
                .iter()
                .take(20)
                .cloned()
                .collect::<Vec<_>>()
                .join("\n")
        );
        assert!(
            total.position_failures.is_empty(),
            "position failures:\n{}",
            total
                .position_failures
                .iter()
                .take(20)
                .cloned()
                .collect::<Vec<_>>()
                .join("\n")
        );
        assert_eq!(total.lifted + failed, total.methods);
        if !cfg!(debug_assertions) {
            for (dt, name, _) in total.slowest.iter().filter(|s| s.0 > PER_METHOD) {
                let best = remeasure(&program, name);
                println!("  remeasured {name}: {dt:?} at first, {best:?} at best of 3");
                assert!(best <= PER_METHOD, "{name} takes {best:?} to lift");
            }
        }
    }
}

/// The fastest of three lifts of the method named `name`.
fn remeasure(program: &dexrs_model::Program<'_>, name: &str) -> Duration {
    let id = program
        .symbols()
        .lookup_method_desc(name)
        .unwrap_or_else(|| panic!("{name} is not interned"));
    (0..3)
        .map(|_| {
            let t = Instant::now();
            let _ = dexrs_lift::lift_method(program, id, &mut dexrs_ir::Fuel::unlimited());
            t.elapsed()
        })
        .min()
        .unwrap_or(Duration::MAX)
}
