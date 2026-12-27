//! Prints the IR, the region tree and the Java of the methods `DEXRS_DUMP` names
//! (`<fixture>:<descriptor substring>`, several substrings separated by `|`), for
//! debugging. Ignored by default.

#![allow(
    clippy::unwrap_used,
    clippy::panic,
    clippy::print_stdout,
    clippy::indexing_slicing,
    clippy::print_stderr,
    reason = "a debugging aid that prints what it finds"
)]

use super::common;

use dexrs_ast::Tier;
use dexrs_ir::Fuel;
use dexrs_structure::{OutputTarget, Typing, region_tree, structure_tier};
use dexrs_types::{DeclaredTypes, UnitSignatures, infer};

#[test]
#[ignore = "debugging aid: set DEXRS_DUMP=<fixture>:<method substring>"]
fn dump() {
    let Ok(spec) = std::env::var("DEXRS_DUMP") else {
        eprintln!("skipping dump: DEXRS_DUMP is not set");
        return;
    };
    let (fixture, needle) = spec.split_once(':').unwrap_or((&spec, ""));
    let needles: Vec<&str> = needle.split('|').collect();
    let wanted = |name: &str| needles.iter().any(|n| name.contains(n));
    let set = common::class_set();
    let mut paths: Vec<std::path::PathBuf> = dexrs_testkit::fixtures()
        .into_iter()
        .filter(|f| f.name == fixture)
        .map(|f| f.path)
        .collect();
    if paths.is_empty() {
        paths.push(std::path::PathBuf::from(fixture));
    }
    for path in paths {
        let artifact = common::open(&path);
        let entries = common::entries(&artifact);
        let program = common::program(&entries, set);
        for class in program.classes() {
            let symbols = program.symbols();
            if !class
                .methods
                .iter()
                .any(|m| wanted(&symbols.method_descriptor(m.id)))
            {
                continue;
            }
            let mut irs = Vec::new();
            for m in &class.methods {
                if m.code.is_none() {
                    continue;
                }
                if let Ok(ir) = dexrs_lift::lift_method(&program, m.id, &mut Fuel::new(50_000_000))
                {
                    irs.push(ir);
                }
            }
            let sigs = UnitSignatures::of_irs(&program, irs.iter());
            for ir in &irs {
                let name = program.symbols().method_descriptor(ir.method);
                if !wanted(&name) {
                    continue;
                }
                let decl = DeclaredTypes::of_method(ir, &program, &sigs);
                let table = infer(ir, &program, &decl, &sigs, &mut Fuel::new(10_000_000));
                let types = Typing {
                    table: &table,
                    sigs: &sigs,
                };
                println!("==== {name}");
                println!("{}", dexrs_ir::print(ir, program.symbols()));
                let t = std::time::Instant::now();
                let tree = region_tree(
                    ir,
                    &types,
                    &program,
                    OutputTarget::Java,
                    &mut Fuel::new(common::FUEL),
                );
                println!("region tree: {:.2?}", t.elapsed());
                match tree {
                    Ok(t) => println!("{t}"),
                    Err(e) => println!("region tree: {e}"),
                }
                for tier in [Tier::Expression, Tier::Statement] {
                    let t = std::time::Instant::now();
                    let mut fuel = Fuel::new(common::FUEL);
                    let r =
                        structure_tier(ir, &types, &program, OutputTarget::Java, tier, &mut fuel);
                    println!(
                        "{tier}: {:.2?}, {} fuel units, {} blocks, {} instructions",
                        t.elapsed(),
                        common::FUEL - fuel.remaining(),
                        ir.blocks.len(),
                        ir.insts.len()
                    );
                    match r {
                        Ok(s) => {
                            for (h, why) in &s.ledger.monitor_catch_alls {
                                println!("monitor handler {h} is a catch-all: {why}");
                            }
                            println!("{}", common::java_of(&program, ir, &s));
                            let kind = common::method_kind(&program, ir);
                            if let Err(e) = dexrs_ast::verify(&s.body, kind) {
                                println!("verify: {e:?}");
                            }
                            break;
                        }
                        Err(e) => println!("{tier}: {e}"),
                    }
                }
            }
        }
    }
}
