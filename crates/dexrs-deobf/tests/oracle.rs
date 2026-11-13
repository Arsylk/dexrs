//! The deobfuscation oracle of `docs/DEOBF.md` §13.2 and §13.3 on every deobf fixture set and
//! variant, with `string-decrypt` at `min-sdk` 21 and no JVM helper (the helper lives in the
//! CLI: `crates/dexrs/tests/deobf_oracle.rs` runs the same oracle with it on):
//!
//! - **Probes**: every fold record whose root is not `Other` (read through
//!   `dexrs_decompile::stage_records`) is re-run by `javacheck probe` over the original classes
//!   and the set's stubs, under `en_US` and under `tr_TR`; every probed record must be equal.
//! - **Execution equivalence**: the export with the stage on is recompiled with javac
//!   (against `android.jar`; a unit javac rejects is removed and listed, and the final round
//!   compiles against the original classes too) and run against the originals by
//!   `javacheck exec`, under both locales. No difference is allowed that the same export with
//!   the stage off does not also show, with the same content (the components that differ and
//!   their original and recompiled values, or what is missing): a stage fold that changes a
//!   method Phase 3 already gets wrong changes that content. The off side's differences are
//!   listed, with their methods, as Phase 3 defects.
//! - **The trust set** (§13.1) runs twice: with `trust-statics` on (the default), where the
//!   deliberate violation must show its wrong fold, pinned (`DeobfSet::expected_violations`:
//!   `tp.Tamper.installed()` returns 5678 in the originals and 1234 recompiled), in each
//!   locale of each variant, where the run without the stage does not show it, and any other
//!   difference, in `Tamper` too, is judged as above; and with `trust-statics=false`, where
//!   no class may show one.
//!
//! Without a JDK, `android.jar` or the platform class set the test says why and passes.

mod common;

#[allow(
    clippy::print_stdout,
    clippy::unwrap_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::too_many_lines,
    reason = "test output and failures are the test's"
)]
mod tests {
    use std::collections::BTreeMap;
    use std::time::Instant;

    use dexrs_testkit::{DeobfLocale, DeobfStubs, JsonValue};

    use super::common;
    use super::common::oracle;

    /// An `exec` result whose one set has a difference for each `(method, descriptor,
    /// original, recompiled)` of `tp.Tamper`.
    fn exec_result(diffs: &[(&str, &str, &str, &str)]) -> JsonValue {
        let diffs: Vec<String> = diffs
            .iter()
            .map(|(name, desc, o, r)| {
                format!(
                    r#"{{"subject":{{"class":"tp.Tamper","name":"{name}","descriptor":"{desc}","kind":"method"}},"tuple":0,"arguments":[],"components":[{{"component":"outcome","original":{{"returned":"{o}"}},"recompiled":{{"returned":"{r}"}},"diff":["outcome.returned: {o} | {r}"]}}]}}"#
                )
            })
            .collect();
        JsonValue::parse(&format!(
            r#"{{"sets":[{{"name":"trust","differences":[{}]}}]}}"#,
            diffs.join(",")
        ))
        .unwrap()
    }

    #[test]
    fn judge_requires_the_pinned_violation_and_judges_every_other_difference() {
        let expected = dexrs_testkit::DeobfSet::new("trust").expected_violations();
        let wrong = ("installed", "()I", "int:5678", "int:1234");
        let none = exec_result(&[]);
        let judge = |on: &JsonValue, off: &JsonValue| oracle::judge("t", on, off, &expected);
        // The wrong fold alone: the violation, nothing else.
        let v = judge(&exec_result(&[wrong]), &none);
        assert_eq!(
            (v.violations.len(), v.failures.len()),
            (1, 0),
            "{:?}",
            v.failures
        );
        // Another difference of Tamper is a failure, not a second violation.
        let install = ("install", "(Ljava/lang/String;[J)V", "void", "throws");
        let v = judge(&exec_result(&[wrong, install]), &none);
        assert_eq!(
            (v.violations.len(), v.failures.len()),
            (1, 1),
            "{:?}",
            v.failures
        );
        assert!(
            v.failures[0].contains("stage-only difference"),
            "{:?}",
            v.failures
        );
        // A Tamper difference other than the pinned one does not stand in for it.
        let secret = ("secret", "()I", "int:5678", "int:1234");
        let v = judge(&exec_result(&[secret]), &none);
        assert!(v.violations.is_empty());
        assert_eq!(v.failures.len(), 2, "{:?}", v.failures);
        assert!(v.failures.iter().any(|f| f.contains("did not show")));
        let other = ("installed", "()I", "int:5678", "int:9");
        let v = judge(&exec_result(&[other]), &none);
        assert!(v.violations.is_empty());
        assert_eq!(v.failures.len(), 2, "{:?}", v.failures);
        // The same difference without the stage is Phase 3's, not the stage's wrong fold.
        let v = judge(&exec_result(&[wrong]), &exec_result(&[wrong]));
        assert!(v.violations.is_empty());
        assert_eq!(v.defects.len(), 1);
        assert_eq!(v.failures.len(), 1, "{:?}", v.failures);
        assert!(v.failures[0].contains("did not show"), "{:?}", v.failures);
        // Phase 3 differing there with other content: the stage's change is the wrong fold.
        let v = judge(&exec_result(&[wrong]), &exec_result(&[other]));
        assert_eq!(
            (v.violations.len(), v.failures.len()),
            (1, 0),
            "{:?}",
            v.failures
        );
        // With trust-statics off nothing is expected: the difference is a failure.
        let v = oracle::judge("t", &exec_result(&[wrong]), &none, &[]);
        assert!(v.violations.is_empty());
        assert_eq!(v.failures.len(), 1, "{:?}", v.failures);
    }

    #[test]
    fn probes_and_execution_equivalence_on_every_variant() {
        let Some(jc) = dexrs_testkit::javacheck_or_skip("deobf oracle") else {
            return;
        };
        let jar = match dexrs_testkit::android_jar() {
            Ok(j) => j,
            Err(e) => {
                println!("skipped: {e}");
                return;
            }
        };
        if common::class_set().is_none() {
            return;
        }
        let scratch = common::Scratch::new("oracle");
        let default = common::stage_options(&[]);
        let strict = common::stage_options(&["string-decrypt.trust-statics=false"]);
        let started = Instant::now();
        let mut failures: Vec<String> = Vec::new();
        let mut defects: Vec<String> = Vec::new();
        let mut violations: Vec<String> = Vec::new();
        let mut probed_total = 0u64;
        let mut skipped_total = 0usize;
        let mut compiled: BTreeMap<String, dexrs_testkit::DeobfCompiled> = BTreeMap::new();
        for (set, variant, dex) in common::variants() {
            let originals = compiled
                .entry(set.name().to_owned())
                .or_insert_with(|| {
                    set.compile(jc.jdk(), &scratch.join("originals").join(set.name()))
                        .unwrap_or_else(|e| panic!("{e}"))
                })
                .clone();
            let stubs = originals.stubs(DeobfStubs::Aosp);
            let dir = scratch.join(format!("{}{}", set.name(), variant.suffix()));
            let methods = common::exec_input::dex_methods(&dex);
            // The stage off, the baseline of Phase 3's own differences.
            let off_src = dir.join("off");
            let _ = common::export(&dex, None, &off_src).unwrap();
            let off = oracle::recompile(
                jc,
                oracle::java_units(&off_src),
                &jar,
                &originals.classes,
                &dir.join("off-classes"),
            );
            // The stage on; the trust set also with trust-statics=false.
            let mut modes = vec![("on", &default, set.expected_violations())];
            if set.name() == "trust" {
                modes.push(("strict", &strict, Vec::new()));
            }
            for (side, opts, expected) in modes {
                let label = format!("{} {} {side}", set.name(), variant.name());
                let on_src = dir.join(side);
                let records = common::with_plan(&dex, Some(opts), |program, plan, o, h| {
                    let _ = std::fs::remove_dir_all(&on_src);
                    std::fs::create_dir_all(&on_src).unwrap();
                    let report = dexrs_decompile::export(program, plan, &on_src, o, h);
                    assert!(report.errors.is_empty(), "{label}: {:?}", report.errors);
                    let defects = common::stage_defects(&report);
                    assert!(defects.is_empty(), "{label}: {defects:?}");
                    let s = program.symbols();
                    let mut records = Vec::new();
                    for (m, record) in dexrs_decompile::stage_records(plan) {
                        let json: Vec<JsonValue> = record
                            .folds
                            .iter()
                            .map(dexrs_plugin::FoldRecord::to_json)
                            .collect();
                        let (probe, skip) =
                            dexrs_testkit::deobf_probe_records(&s.method_descriptor(m), &json);
                        records.extend(probe);
                        skipped_total += skip.len();
                    }
                    let run = dexrs_decompile::StageRun::of(plan).unwrap();
                    let bad: Vec<String> = run
                        .verify_failures()
                        .map(|(m, e)| format!("{}: {e}", s.method_descriptor(m)))
                        .collect();
                    assert!(
                        bad.is_empty(),
                        "{label}: cleaned IRs fail verify_with: {bad:?}"
                    );
                    records
                })
                .unwrap();
                // Probes, under both locales. A probe runs in a fresh loader, where nothing
                // tampered with a table yet: Tamper's folds probe equal too.
                let (probe_failures, probed) =
                    oracle::probe_both_locales(jc, &label, &records, &originals.classes, &stubs);
                failures.extend(probe_failures);
                probed_total += probed;
                let on = oracle::recompile(
                    jc,
                    oracle::java_units(&on_src),
                    &jar,
                    &originals.classes,
                    &dir.join(format!("{side}-classes")),
                );
                if !on.removed.is_empty() || !off.removed.is_empty() {
                    println!(
                        "{label}: units removed by javac: on {:?}, off {:?}",
                        on.removed, off.removed
                    );
                }
                let removed_new: Vec<&String> = on
                    .removed
                    .iter()
                    .filter(|u| !off.removed.contains(u))
                    .collect();
                if !removed_new.is_empty() {
                    failures.push(format!(
                        "{label}: the stage made units javac rejects: {removed_new:?}"
                    ));
                }
                for locale in DeobfLocale::ALL {
                    let run = |r: &oracle::Recompiled, s: &str| {
                        oracle::exec_side(
                            jc,
                            &format!("{} {s}", variant.name()),
                            &set,
                            &originals.classes,
                            &stubs,
                            &methods,
                            r,
                            locale,
                        )
                    };
                    let (ron, roff) = (run(&on, side), run(&off, "off"));
                    let at = format!("{label} {}", locale.name());
                    let verdict = oracle::judge(&at, &ron, &roff, &expected);
                    failures.extend(verdict.failures);
                    violations.extend(verdict.violations);
                    for d in verdict.defects {
                        if !defects.contains(&d) {
                            defects.push(d);
                        }
                    }
                    let (executed, callable) = oracle::coverage(&ron);
                    println!(
                        "{at}: {} calls, {} executed, {} differences, coverage {executed}/{callable}",
                        oracle::num(&ron, &["totals", "calls"]),
                        oracle::num(&ron, &["totals", "executed"]),
                        oracle::differences(&ron).len(),
                    );
                }
            }
        }
        println!(
            "oracle: {probed_total} probes run ({skipped_total} records covered by execution equivalence only), {:.1} s",
            started.elapsed().as_secs_f64()
        );
        for v in &violations {
            println!("TRUST VIOLATION (expected, docs/DEOBF.md §13.1): {v}");
        }
        for d in &defects {
            println!("PHASE 3 DEFECT (also without the stage): {d}");
        }
        for f in &failures {
            println!("FAILED {f}");
        }
        assert!(failures.is_empty(), "{} oracle failures", failures.len());
    }
}
