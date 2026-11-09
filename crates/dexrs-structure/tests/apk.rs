//! Structures every method of the real applications named by `DEXRS_APKS` (ignored by
//! default, run by `scripts/check.sh --apk`): no panic, the completeness check on every
//! method structured, and per application the tier counts, the failure reasons, what
//! `dexrs_ast::verify` says, the fuel and the slowest methods.
//!
//! Each class is a unit: its methods are lifted, its `UnitSignatures` built from them,
//! each method inferred and structured with its own budget, on all cores, against a
//! program that joins the platform-matched class set. The machine is shared, so times
//! are as measured.

#![allow(
    clippy::unwrap_used,
    clippy::panic,
    clippy::print_stdout,
    clippy::cast_precision_loss,
    clippy::indexing_slicing,
    clippy::print_stderr,
    clippy::expect_used,
    reason = "tests fail by panicking on the inputs they chose and print what they measured"
)]

mod common;

use std::time::{Duration, Instant};

use common::Tally;
use dexrs_ir::Fuel;
use dexrs_model::{ClassDef, Program};
use dexrs_structure::Typing;
use dexrs_types::{DeclaredTypes, UnitSignatures, infer};

#[derive(Default)]
struct Totals {
    tally: Tally,
    classes: u64,
    lift: Duration,
    infer: Duration,
    structure: Duration,
    fuel_total: u64,
    fuel_max: u64,
    slowest: Vec<(Duration, String)>,
    panics: Vec<String>,
}

impl Totals {
    fn add(&mut self, o: Self) {
        self.tally.merge(o.tally);
        self.classes += o.classes;
        self.lift += o.lift;
        self.infer += o.infer;
        self.structure += o.structure;
        self.fuel_total += o.fuel_total;
        self.fuel_max = self.fuel_max.max(o.fuel_max);
        self.slowest.extend(o.slowest);
        self.slowest.sort_by_key(|s| std::cmp::Reverse(s.0));
        self.slowest.truncate(20);
        self.panics.extend(o.panics);
    }
}

fn structure_class(program: &Program<'_>, class: &ClassDef, out: &mut Totals) {
    out.classes += 1;
    let t = Instant::now();
    let mut irs = Vec::new();
    for m in &class.methods {
        if m.code.is_none() {
            continue;
        }
        match dexrs_lift::lift_method(program, m.id, &mut Fuel::new(50_000_000)) {
            Ok(ir) => irs.push(ir),
            Err(_) => out.tally.lift_failed += 1,
        }
    }
    out.lift += t.elapsed();
    let sigs = UnitSignatures::of_irs(program, irs.iter());
    for ir in &irs {
        let t = Instant::now();
        let decl = DeclaredTypes::of_method(ir, program, &sigs);
        let table = infer(ir, program, &decl, &sigs, &mut Fuel::new(2_000_000));
        out.infer += t.elapsed();
        let types = Typing {
            table: &table,
            sigs: &sigs,
        };
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            common::structure_one(program, ir, &types, false)
        }));
        match r {
            Ok(o) => {
                out.structure += o.time;
                out.fuel_total += o.fuel;
                out.fuel_max = out.fuel_max.max(o.fuel);
                if out.slowest.len() < 20
                    || o.time > out.slowest.last().map_or(Duration::ZERO, |s| s.0)
                {
                    out.slowest.push((o.time, o.name.clone()));
                    out.slowest.sort_by_key(|s| std::cmp::Reverse(s.0));
                    out.slowest.truncate(20);
                }
                out.tally.add(&o);
            }
            Err(_) => out
                .panics
                .push(program.symbols().method_descriptor(ir.method)),
        }
    }
}

#[test]
#[ignore = "needs DEXRS_APKS; run by scripts/check.sh --apk"]
fn apk_structure_every_method() {
    let apks = dexrs_testkit::real_apks();
    assert!(
        !apks.is_empty(),
        "set DEXRS_APKS to the applications to structure"
    );
    let set = common::class_set();
    for path in &apks {
        let artifact = common::open(path);
        let entries = common::entries(&artifact);
        let program = common::program(&entries, set);
        let classes: Vec<&ClassDef> = program.classes().collect();
        let threads = std::thread::available_parallelism().map_or(4, usize::from);
        let chunk = classes.len().div_ceil(threads * 8).max(1);
        let wall = Instant::now();
        let next = std::sync::atomic::AtomicUsize::new(0);
        let parts: Vec<&[&ClassDef]> = classes.chunks(chunk).collect();
        let mut total = Totals::default();
        std::thread::scope(|s| {
            let handles: Vec<_> = (0..threads)
                .map(|_| {
                    let (program, parts, next) = (&program, &parts, &next);
                    // The 2 MiB stack of rayon's workers and of test threads: what the
                    // pipeline runs on.
                    std::thread::Builder::new()
                        .stack_size(2 << 20)
                        .spawn_scoped(s, move || {
                            let mut out = Totals::default();
                            loop {
                                let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                                let Some(part) = parts.get(i) else { break };
                                for class in *part {
                                    structure_class(program, class, &mut out);
                                }
                            }
                            out
                        })
                        .unwrap()
                })
                .collect();
            for h in handles {
                total.add(h.join().unwrap());
            }
        });
        let wall = wall.elapsed();
        common::write_records(
            &path
                .file_name()
                .map_or_else(String::new, |n| n.to_string_lossy().into_owned()),
            &total.tally,
        );
        let t = &total.tally;
        println!("{}:", path.display());
        println!(
            "  {} classes, {} methods ({} failed to lift), framework set: {}",
            total.classes,
            t.methods,
            t.lift_failed,
            if set.is_some() { "platform" } else { "none" }
        );
        println!(
            "  tier 1 {} ({:.2}%), tier 2 {}, failed {} ({:.2}%); verify passes {} of {}",
            t.tier1,
            100.0 * t.tier1 as f64 / t.methods.max(1) as f64,
            t.tier2,
            t.failed,
            100.0 * t.failed as f64 / t.methods.max(1) as f64,
            t.verified,
            t.tier1 + t.tier2
        );
        println!("  rules applied: {:?}", t.rules);
        println!("  failure reasons (expression tier):");
        for (k, v) in &t.reasons {
            println!("    {v:>6} {k}");
            for e in &t.examples[k] {
                println!("           {e}");
            }
        }
        println!("  monitor handlers kept as catch-alls (their monitor operations print raw):");
        for (k, v) in &t.monitor_why {
            println!("    {v:>6} {k}");
            for e in t.monitor_examples.get(k).map_or(&[][..], Vec::as_slice) {
                println!("           {e}");
            }
        }
        println!("  verify results of structured bodies:");
        for (k, v) in &t.verify_reasons {
            println!("    {v:>6} {k}");
            for e in t.verify_examples.get(k).map_or(&[][..], Vec::as_slice) {
                println!("           {e}");
            }
        }
        println!(
            "  wall {wall:.2?} on {threads} threads; thread time: lift {:.2?}, infer {:.2?}, structure {:.2?} ({:.1} us per method)",
            total.lift,
            total.infer,
            total.structure,
            total.structure.as_secs_f64() * 1e6 / t.methods.max(1) as f64
        );
        println!(
            "  fuel: {} units in all, at most {} for one method (budget {} per tier)",
            total.fuel_total,
            total.fuel_max,
            common::FUEL
        );
        println!("  slowest structurings:");
        for (d, name) in &total.slowest {
            println!("    {d:.2?} {name}");
        }
        assert!(total.panics.is_empty(), "panics in {:?}", total.panics);
        // A regression that sends methods to the listing tier fails here: both
        // applications reached tier 1 for more than 99.9% of their methods when this was
        // set, and no method ran out of budget.
        assert!(
            t.tier1 * 1000 >= t.methods * 995,
            "tier 1 for {} of {} methods",
            t.tier1,
            t.methods
        );
        assert!(
            t.reasons.keys().all(|r| !r.starts_with("budget")),
            "{:?}",
            t.reasons
        );
    }
}
