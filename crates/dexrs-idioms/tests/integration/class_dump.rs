//! Prints the Java of the units `DEXRS_CLASS_DUMP` names (`<fixture>:<class substring>`)
//! before and after the class passes, for debugging. Ignored by default.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::print_stdout,
    clippy::print_stderr,
    clippy::indexing_slicing,
    reason = "a debugging aid that prints what it finds"
)]

use super::class_common;

use dexrs_ir::Fuel;

#[test]
#[ignore = "debugging aid: set DEXRS_CLASS_DUMP=<fixture>:<class substring>"]
fn dump() {
    let Ok(spec) = std::env::var("DEXRS_CLASS_DUMP") else {
        eprintln!("skipping dump: DEXRS_CLASS_DUMP is not set");
        return;
    };
    let (fixture, needle) = spec.split_once(':').unwrap_or((&spec, ""));
    let only_after = std::env::var("DEXRS_CLASS_AFTER").is_ok();
    class_common::with_fixture(fixture, "dump", |program| {
        let mut built = class_common::build(program, Some(needle));
        let lift = |m| class_common::lift_one(program, m);
        let units = std::mem::take(&mut built.units);
        for u in units {
            if !only_after {
                println!("===== structured");
                println!("{}", class_common::java(program, &built.plan, &u.unit));
            }
            let mut unit = u.unit.clone();
            {
                let facts = class_common::facts(program, &built, &u, &lift);
                if std::env::var("DEXRS_CLASS_TIME").is_ok() {
                    // Time each pass, round by round, on a copy.
                    let mut timed = unit.clone();
                    let mut fuel = Fuel::new(1_000_000_000);
                    for round in 1..=8 {
                        let mut any = false;
                        for p in dexrs_idioms::class::passes() {
                            let t = std::time::Instant::now();
                            let changed = p.run(&mut timed, &facts, &mut fuel);
                            println!(
                                "round {round} {}: {} ms{}",
                                p.name(),
                                t.elapsed().as_millis(),
                                if changed { " (changed)" } else { "" }
                            );
                            any |= changed;
                        }
                        if !any {
                            break;
                        }
                    }
                }
                let mut fuel = Fuel::new(100_000_000);
                let verdicts = dexrs_idioms::class::run_class_passes(&mut unit, &facts, &mut fuel);
                for v in &verdicts {
                    println!(
                        "verdict {} {} {:?}: {}",
                        v.pass,
                        if v.fired { "FIRED" } else { "left" },
                        v.subject,
                        v.reason
                    );
                }
                let before = class_common::health(&u.unit, &facts);
                let after = class_common::health(&unit, &facts);
                for (m, e) in class_common::regressions(&before, &after) {
                    println!("REGRESSION {}: {e}", class_common::member_name(program, m));
                }
                for (m, r) in &after {
                    if let Err(e) = r {
                        println!("fails {}: {e}", class_common::member_name(program, *m));
                    }
                }
            }
            println!("===== after the class passes");
            println!("{}", class_common::java(program, &built.plan, &unit));
            let printed = dexrs_idioms::printed_classes(&unit);
            for c in &unit.classes {
                if printed.contains(&c.id) {
                    continue;
                }
                println!("===== unplaced class {:?} hidden {:?}", c.id, c.hidden);
                let mut alone = unit.clone();
                alone.top = c.id;
                if let Some(k) = alone.class_mut(c.id) {
                    k.hidden = None;
                }
                println!("{}", class_common::java(program, &built.plan, &alone));
            }
        }
    });
}
