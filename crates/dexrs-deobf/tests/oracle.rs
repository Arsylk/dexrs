//! The deobfuscation oracle of `docs/DEOBF.md` §13.2 and §13.3 on every deobf fixture set and
//! variant, with `string-decrypt` at `min-sdk` 21:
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
    use std::collections::{BTreeMap, BTreeSet};
    use std::path::{Path, PathBuf};
    use std::time::{Duration, Instant};

    use dexrs_decompile::ExportReport;
    use dexrs_testkit::{
        DeobfExecOptions, DeobfExecSet, DeobfLocale, DeobfProbeInput, DeobfStubs, Javacheck,
        JsonValue,
    };

    use super::common;

    /// What one export recompiled to.
    struct Recompiled {
        classes: PathBuf,
        removed: Vec<String>,
    }

    fn strs(paths: &[PathBuf]) -> JsonValue {
        JsonValue::Array(
            paths
                .iter()
                .map(|p| JsonValue::str(&p.display().to_string()))
                .collect(),
        )
    }

    /// Recompiles the export in `src`: rounds against `android.jar` that remove each unit javac
    /// reports an error in, then a final compile against the originals and `android.jar`.
    fn recompile(
        jc: &Javacheck,
        report: &ExportReport,
        src: &Path,
        jar: &Path,
        originals: &Path,
        out: &Path,
    ) -> Recompiled {
        let mut live: BTreeMap<String, PathBuf> = report
            .units
            .iter()
            .map(|u| (u.path.clone(), src.join(&u.path)))
            .collect();
        let mut removed = Vec::new();
        for round in 0..8 {
            let classpath = if round == 0 {
                vec![jar.to_path_buf()]
            } else {
                vec![originals.to_path_buf(), jar.to_path_buf()]
            };
            let _ = std::fs::remove_dir_all(out);
            let sources: Vec<PathBuf> = live.values().cloned().collect();
            let r = jc
                .run_with_timeout(
                    "compile",
                    &JsonValue::object([
                        ("sources", strs(&sources)),
                        ("flags", JsonValue::Array(Vec::new())),
                        ("classpath", strs(&classpath)),
                        ("output", JsonValue::str(&out.display().to_string())),
                    ]),
                    Duration::from_secs(900),
                )
                .unwrap();
            let errors: Vec<&JsonValue> = r
                .get("diagnostics")
                .map(JsonValue::items)
                .unwrap_or_default()
                .iter()
                .filter(|d| {
                    d.get("kind").and_then(JsonValue::as_string).as_deref() == Some("ERROR")
                })
                .collect();
            if errors.is_empty() && round > 0 {
                break;
            }
            let mut bad: BTreeSet<String> = BTreeSet::new();
            for d in &errors {
                let source = d.get("source").and_then(JsonValue::as_string);
                if let Some((rel, _)) = live
                    .iter()
                    .find(|(_, p)| Some(p.display().to_string()) == source)
                {
                    bad.insert(rel.clone());
                }
                println!(
                    "  javac: {} {}",
                    source.unwrap_or_default(),
                    d.get("message")
                        .and_then(JsonValue::as_string)
                        .unwrap_or_default()
                );
            }
            for rel in bad {
                live.remove(&rel);
                removed.push(rel.trim_end_matches(".java").replace('/', "."));
            }
        }
        Recompiled {
            classes: out.to_path_buf(),
            removed,
        }
    }

    /// The differences of an `exec` result, keyed by subject and arguments.
    /// One execution difference: what it is about (its content, compared between the two
    /// sides) and the whole record (for the message).
    struct Difference {
        content: String,
        record: String,
    }

    /// The differences of an exec result, keyed by subject and arguments (or what is
    /// missing). The content is the differing components with their original and
    /// recompiled values, or the missing part: whether the result was rerun is left out.
    fn differences(result: &JsonValue) -> BTreeMap<String, Difference> {
        let mut out = BTreeMap::new();
        for set in result.get("sets").map(JsonValue::items).unwrap_or_default() {
            for d in set
                .get("differences")
                .map(JsonValue::items)
                .unwrap_or_default()
            {
                let subject = d.get("subject").map(JsonValue::to_json).unwrap_or_default();
                let args = d
                    .get("arguments")
                    .map(JsonValue::to_json)
                    .unwrap_or_default();
                let missing = d.get("missing").map(JsonValue::to_json).unwrap_or_default();
                let components = d
                    .get("components")
                    .map(JsonValue::to_json)
                    .unwrap_or_default();
                out.insert(
                    format!("{subject} {args}{missing}"),
                    Difference {
                        content: format!("{missing}{components}"),
                        record: d.to_json(),
                    },
                );
            }
            if let Some(e) = set.get("error") {
                out.insert(
                    format!("set error {}", e.to_json()),
                    Difference {
                        content: e.to_json(),
                        record: e.to_json(),
                    },
                );
            }
        }
        out
    }

    fn num(v: &JsonValue, path: &[&str]) -> u64 {
        let mut cur = v;
        for p in path {
            match cur.get(p) {
                Some(x) => cur = x,
                None => return 0,
            }
        }
        cur.as_u64().unwrap_or(0)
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
        let scratch = common::scratch("oracle");
        let opts = common::stage_options(&[]);
        let started = Instant::now();
        let mut failures: Vec<String> = Vec::new();
        let mut defects: Vec<String> = Vec::new();
        let mut probed_total = 0u64;
        let mut skipped_total = 0usize;
        let mut compiled: BTreeMap<String, dexrs_testkit::DeobfCompiled> = BTreeMap::new();
        for (set, variant, dex) in common::variants() {
            let label = format!("{} {}", set.name(), variant.name());
            let originals = compiled
                .entry(set.name().to_owned())
                .or_insert_with(|| {
                    set.compile(jc.jdk(), &scratch.join("originals").join(set.name()))
                        .unwrap_or_else(|e| panic!("{e}"))
                })
                .clone();
            let stubs = originals.stubs(DeobfStubs::Aosp);
            let dir = scratch.join(format!("{}{}", set.name(), variant.suffix()));
            // The stage on: the export and the fold records.
            let on_src = dir.join("on");
            let (on_report, records) =
                common::with_plan(&dex, Some(&opts), |program, plan, o, h| {
                    let _ = std::fs::remove_dir_all(&on_src);
                    std::fs::create_dir_all(&on_src).unwrap();
                    let report = dexrs_decompile::export(program, plan, &on_src, o, h);
                    assert!(report.errors.is_empty(), "{label}: {:?}", report.errors);
                    let defects = common::stage_defects(&report);
                    assert!(defects.is_empty(), "{label}: {defects:?}");
                    let s = program.symbols();
                    let mut records = Vec::new();
                    let mut skipped = 0usize;
                    for (m, record) in dexrs_decompile::stage_records(plan) {
                        let json: Vec<JsonValue> = record
                            .folds
                            .iter()
                            .map(dexrs_plugin::FoldRecord::to_json)
                            .collect();
                        let (probe, skip) =
                            dexrs_testkit::deobf_probe_records(&s.method_descriptor(m), &json);
                        records.extend(probe);
                        skipped += skip.len();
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
                    skipped_total += skipped;
                    (report, records)
                })
                .unwrap();
            // Probes, under both locales.
            for locale in DeobfLocale::ALL {
                if records.is_empty() {
                    break;
                }
                let input = DeobfProbeInput {
                    classes: vec![originals.classes.clone()],
                    stubs: stubs.clone(),
                    jvm_options: locale.jvm_options(),
                    deadline_ms: None,
                    records: &records,
                };
                let report = dexrs_testkit::deobf_probe(jc, &input, Duration::from_secs(900))
                    .unwrap_or_else(|e| panic!("{label}: {e}"));
                probed_total += report.totals.probed;
                for p in report.problems() {
                    failures.push(format!(
                        "probe {label} {} {}: {:?} {:?} original {} folded {} {:?}",
                        locale.name(),
                        p.id,
                        p.status,
                        p.reason,
                        p.original
                            .as_ref()
                            .map(JsonValue::to_json)
                            .unwrap_or_default(),
                        p.folded
                            .as_ref()
                            .map(JsonValue::to_json)
                            .unwrap_or_default(),
                        p.diff
                    ));
                }
                println!(
                    "{label} {}: {} records, {} probed, {} equal",
                    locale.name(),
                    report.totals.records,
                    report.totals.probed,
                    report.totals.equal
                );
            }
            // The stage off, for the baseline of Phase 3's own differences.
            let off_src = dir.join("off");
            let off_report = common::export(&dex, None, &off_src).unwrap();
            let on = recompile(
                jc,
                &on_report,
                &on_src,
                &jar,
                &originals.classes,
                &dir.join("on-classes"),
            );
            let off = recompile(
                jc,
                &off_report,
                &off_src,
                &jar,
                &originals.classes,
                &dir.join("off-classes"),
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
            let methods = common::exec_input::dex_methods(&dex);
            let exec_set = |name: &str, r: &Recompiled| DeobfExecSet {
                name: name.to_owned(),
                original: vec![originals.classes.clone()],
                recompiled: vec![r.classes.clone()],
                stubs: stubs.clone(),
                methods: methods.clone(),
                removed_units: r.removed.clone(),
                nondeterministic: set.clock_subjects(),
                ..DeobfExecSet::default()
            };
            for locale in DeobfLocale::ALL {
                let mut results = Vec::new();
                for (side, r) in [("on", &on), ("off", &off)] {
                    let eo = DeobfExecOptions {
                        variant: format!("{} {side} {}", variant.name(), locale.name()),
                        jvm_options: locale.jvm_options(),
                        ..DeobfExecOptions::default()
                    };
                    let result = dexrs_testkit::deobf_exec(
                        jc,
                        &eo,
                        &[exec_set(set.name(), r)],
                        Duration::from_secs(3600),
                    )
                    .unwrap_or_else(|e| panic!("{label} {side}: {e}"));
                    results.push(result);
                }
                let (don, doff) = (differences(&results[0]), differences(&results[1]));
                for (k, d) in &don {
                    match doff.get(k) {
                        None => failures.push(format!(
                            "exec {label} {}: stage-only difference {}",
                            locale.name(),
                            d.record
                        )),
                        // A method Phase 3 already gets wrong, which the stage changes again.
                        Some(off) if off.content != d.content => failures.push(format!(
                            "exec {label} {}: the stage changes a Phase 3 difference: on {}, off {}",
                            locale.name(),
                            d.record,
                            off.record
                        )),
                        Some(_) => {}
                    }
                }
                for k in doff.keys() {
                    let defect = format!("{label} {}: {k}", locale.name());
                    if !defects.contains(&defect) {
                        defects.push(defect);
                    }
                }
                let coverage = |r: &JsonValue, k: &str| {
                    r.get("sets")
                        .and_then(|s| s.items().first().cloned())
                        .map_or(0, |s| num(&s, &["counts", k]))
                };
                println!(
                    "{label} {}: on {} calls, {} executed, {} differences, coverage {}/{}; off {} differences",
                    locale.name(),
                    num(&results[0], &["totals", "calls"]),
                    num(&results[0], &["totals", "executed"]),
                    don.len(),
                    coverage(&results[0], "coverage_executed"),
                    coverage(&results[0], "coverage_callable"),
                    doff.len(),
                );
            }
        }
        println!(
            "oracle: {probed_total} probes run ({skipped_total} records covered by execution equivalence only), {:.1} s",
            started.elapsed().as_secs_f64()
        );
        for d in &defects {
            println!("PHASE 3 DEFECT (also without the stage): {d}");
        }
        for f in &failures {
            println!("FAILED {f}");
        }
        assert!(failures.is_empty(), "{} oracle failures", failures.len());
    }
}
