//! Prints the Java of the units `DEXRS_EXPR_DUMP` names (`<fixture>:<class substring>`)
//! before and after the expression passes and legalise, for debugging. Ignored by default.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::print_stdout,
    clippy::print_stderr,
    clippy::indexing_slicing,
    reason = "a debugging aid that prints what it finds"
)]

use super::expr_common;

use dexrs_ast::{PrintContext, PrintOptions, print_java};
use dexrs_idioms::{run_fixpoint, run_legalise};
use dexrs_ir::Fuel;

#[test]
#[ignore = "debugging aid: set DEXRS_EXPR_DUMP=<fixture>:<class substring>"]
fn dump() {
    let Ok(spec) = std::env::var("DEXRS_EXPR_DUMP") else {
        eprintln!("skipping dump: DEXRS_EXPR_DUMP is not set");
        return;
    };
    let (fixture, needle) = spec.split_once(':').unwrap_or((&spec, ""));
    let methods = std::env::var("DEXRS_EXPR_METHOD").ok();
    expr_common::with_fixture(fixture, "dump", |program| {
        let mut built = expr_common::build(program, Some(needle));
        let lift = |m| expr_common::lift_one(program, m);
        let options = PrintOptions::default();
        let units = std::mem::take(&mut built.units);
        for u in units {
            let ctx = PrintContext {
                symbols: program.symbols(),
                aliases: built.plan.aliases(),
                env: built.plan.env(),
                options: &options,
            };
            let show = |unit: &dexrs_ast::UnitAst, label: &str| {
                let text = print_java(unit, &ctx).text;
                println!("===== {label}");
                match &methods {
                    None => println!("{text}"),
                    Some(m) => {
                        // Print the lines of the methods whose header contains the filter.
                        let mut on = false;
                        for line in text.lines() {
                            if line.starts_with("    ") && !line.starts_with("     ") {
                                on = line.contains(m.as_str());
                            }
                            if on {
                                println!("{line}");
                            }
                        }
                    }
                }
            };
            show(&u.unit, "structured");
            let mut unit = u.unit.clone();
            {
                let facts = expr_common::facts(program, &built, &u, &lift);
                let passes = if std::env::var("DEXRS_EXPR_ONLY").is_ok() {
                    dexrs_idioms::expr::passes()
                } else {
                    dexrs_idioms::common_passes()
                };
                let mut fuel = Fuel::new(100_000_000);
                let report = run_fixpoint(&mut unit, &facts, &passes, &mut fuel);
                println!("fixpoint: {:?}", report.changed);
                let legal = run_legalise(&mut unit, &facts, &mut fuel);
                println!("legalise: {:?}", legal.changed);
                // The type check finish runs, per method body.
                let index = dexrs_idioms::UnitIndex::new(&unit);
                for c in &unit.classes {
                    for m in c.methods() {
                        let scope =
                            dexrs_idioms::Scope::for_method(&facts, &unit, c, m).with_index(&index);
                        if let Err(e) = dexrs_idioms::check_types(&m.body, &scope) {
                            println!(
                                "check_types {}: {e} (expected {:?}, found {:?})",
                                program.symbols().method_descriptor(m.id),
                                e.expected,
                                e.found
                            );
                        }
                    }
                }
            }
            show(&unit, "after the passes");
        }
    });
}
