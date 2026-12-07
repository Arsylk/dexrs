//! The execution-equivalence oracle (`docs/DECOMPILE.md` §13.3): javacheck calls the
//! original classes of every Java fixture set and the classes of its final recompilation
//! round (§13.2) side by side and compares what it observes, one `exec` per variant.
//!
//! The Rust side passes, per set: the original classes, the final round's classes, the
//! removed units, the compiled `harness/` drivers, the subjects that can reach a forced
//! or tier-3/4 method (fallback-tainted), and every DEX method's constants and signature.
//! Per set and variant the test prints calls executed, nondeterministic, original-diverges,
//! fallback-reached, fallback-tainted, unit-excluded and differences, and the coverage.
//!
//! Acceptance: no difference at all, and per variant at least 75% of the subjects the
//! domain can call executed with a non-excluded tuple; a run that ran out of budget or left
//! subjects unrun or abandoned is incomplete and does not pass. Until the idiom passes
//! converge, the decompiler's fallbacks (d8 lambda classes printed as named member classes,
//! inner classes with explicit outer parameters, throwing enum constructors) make
//! differences and low coverage expected: the test prints them, every difference listed,
//! and asserts the acceptance only with `DEXRS_ORACLE_ASSERT` set.

mod common;

#[allow(
    clippy::print_stdout,
    clippy::unwrap_used,
    clippy::panic,
    clippy::indexing_slicing,
    reason = "test output and failures are the test's"
)]
mod tests {
    use std::collections::{BTreeMap, BTreeSet};
    use std::path::PathBuf;
    use std::time::Duration;

    use dexrs_ast::Tier;
    use dexrs_testkit::JsonValue;

    use super::common::{self, exec_input, oracle};

    fn count(v: &JsonValue, key: &str) -> u64 {
        v.get(key).and_then(JsonValue::as_u64).unwrap_or(0)
    }

    #[test]
    #[ignore = "measurement: prints the oracle's numbers and asserts them only with \
                DEXRS_ORACLE_ASSERT; run with --run-ignored (docs/TESTING.md)"]
    fn execution_equivalence() {
        let Some(inputs) = oracle::inputs("execution_equivalence") else {
            return;
        };
        let scratch = dexrs_testkit::ScratchDir::new("dexrs-exec");
        let mut failures = Vec::new();
        let mut drivers: BTreeMap<String, Option<PathBuf>> = BTreeMap::new();
        oracle::run_all(&inputs, scratch.path(), |variant, outcomes, originals| {
            let mut sets = Vec::new();
            for o in outcomes {
                let set = &o.set;
                let orig = &originals[set];
                // Drivers, compiled once per set against the original classes.
                let driver = drivers
                    .entry(set.clone())
                    .or_insert_with(|| {
                        let sources = dexrs_testkit::java_fixture_harness_sources(set);
                        if sources.is_empty() {
                            return None;
                        }
                        let out = scratch.join("drivers").join(set);
                        let r = inputs
                            .jc
                            .run_with_timeout(
                                "compile",
                                &JsonValue::object([
                                    (
                                        "sources",
                                        JsonValue::Array(
                                            sources
                                                .iter()
                                                .map(|p| JsonValue::str(&p.display().to_string()))
                                                .collect(),
                                        ),
                                    ),
                                    (
                                        "classpath",
                                        JsonValue::Array(vec![JsonValue::str(
                                            &orig.display().to_string(),
                                        )]),
                                    ),
                                    ("output", JsonValue::str(&out.display().to_string())),
                                ]),
                                oracle::JAVACHECK_TIMEOUT,
                            )
                            .unwrap();
                        assert_eq!(
                            r.get("success").and_then(JsonValue::as_bool),
                            Some(true),
                            "{set} drivers"
                        );
                        Some(out)
                    })
                    .clone();
                let dex = dexrs_testkit::fixtures_dir().join(variant.dex(set));
                let methods = exec_input::dex_methods(&dex);
                let tainted = common::with_fixture(
                    &variant.dex(set),
                    common::class_set(),
                    &oracle::options(),
                    |program, _| {
                        let s = program.symbols();
                        let bad: BTreeSet<_> = o
                            .methods
                            .iter()
                            .filter(|m| m.forced || m.tier > Tier::Statement)
                            .filter_map(|m| s.lookup_method_desc(&m.name))
                            .collect();
                        exec_input::fallback_tainted(program, &bad)
                    },
                );
                let removed: Vec<&str> = o.removed.iter().map(|(u, _)| u.as_str()).collect();
                let mut entry = vec![
                    ("name", JsonValue::str(set)),
                    ("original", JsonValue::strs([orig.display().to_string()])),
                    (
                        "recompiled",
                        JsonValue::strs([o.final_classes.display().to_string()]),
                    ),
                    ("removed_units", JsonValue::strs(removed)),
                    ("fallback_tainted", JsonValue::Array(tainted)),
                    ("methods", JsonValue::Array(methods)),
                ];
                if let Some(d) = driver {
                    entry.push(("drivers", JsonValue::strs([d.display().to_string()])));
                }
                sets.push(JsonValue::object(entry));
            }
            let input = JsonValue::object([
                ("variant", JsonValue::str(variant.name)),
                ("sets", JsonValue::Array(sets)),
            ]);
            let result = inputs
                .jc
                .run_with_timeout("exec", &input, Duration::from_secs(4 * 3600))
                .unwrap_or_else(|e| panic!("exec {}: {e}", variant.name));
            println!("== variant {} ==", variant.name);
            for s in result.get("sets").map(JsonValue::items).unwrap_or_default() {
                let name = s
                    .get("name")
                    .and_then(JsonValue::as_string)
                    .unwrap_or_default();
                if let Some(e) = s.get("error") {
                    println!("{name:14} error: {}", e.as_string().unwrap_or_default());
                    failures.push(format!(
                        "{} {name}: {}",
                        variant.name,
                        e.as_string().unwrap_or_default()
                    ));
                    continue;
                }
                let c = s.get("counts").unwrap();
                println!(
                    "{name:14} calls {:6} executed {:6} nondet {:4} diverges {:4} fallback-reached {:4} \
                     fallback-tainted {:5} unit-excluded {:5} differences {:3}  coverage {}/{}",
                    count(c, "calls"),
                    count(c, "executed"),
                    count(c, "nondeterministic"),
                    count(c, "original_diverges"),
                    count(c, "fallback_reached"),
                    count(c, "fallback_tainted"),
                    count(c, "unit_excluded"),
                    count(c, "differences"),
                    count(c, "coverage_executed"),
                    count(c, "coverage_callable"),
                );
                for d in s
                    .get("differences")
                    .map(JsonValue::items)
                    .unwrap_or_default()
                    .iter()
                    .take(20)
                {
                    println!("    difference: {}", d.to_json());
                }
                if count(c, "differences") > 0 {
                    failures.push(format!(
                        "{} {name}: {} differences",
                        variant.name,
                        count(c, "differences")
                    ));
                }
            }
            let t = result.get("totals").unwrap();
            let (ex, call) = (count(t, "coverage_executed"), count(t, "coverage_callable"));
            let incomplete = result.get("budget_exhausted").and_then(JsonValue::as_bool)
                == Some(true)
                || count(t, "subjects_unrun") > 0
                || count(t, "abandoned") > 0;
            println!(
                "variant {}: coverage {ex}/{call} ({:.1}%), differences {}{}",
                variant.name,
                oracle::pct(ex as usize, call as usize),
                count(t, "differences"),
                if incomplete { ", INCOMPLETE" } else { "" }
            );
            if incomplete {
                failures.push(format!("{}: the run is incomplete", variant.name));
            }
            if oracle::pct(ex as usize, call as usize) < 75.0 {
                failures.push(format!("{}: coverage under 75%", variant.name));
            }
        });
        if !failures.is_empty() {
            println!("acceptance not met:\n  {}", failures.join("\n  "));
        }
        assert!(
            failures.is_empty() || !common::assert_thresholds(),
            "acceptance not met: {failures:?}"
        );
    }
}
