//! Real applications (`docs/DECOMPILE.md` §13.8), run by `scripts/check.sh --apk` with
//! `DEXRS_APKS` naming them: each application is planned and exported in full on 16
//! threads with the embedded framework class set, with no panic. The test lists the tier
//! distribution, the fallback reasons, the methods with a type `Bottom`, the budgets hit
//! and the 20 slowest methods, and the times. The smallest application's export (the 9 MB
//! one) is compiled with the §13.2 command against `android.jar`; the test reports its
//! method recompile rate under the §13.2 attribution (one round), the diagnostics grouped
//! by javac code, and the errors on `java.*` members absent from the `--release 17`
//! platform separately.
//!
//! Acceptance: at least 90% of methods with code at tier 1 or 2, no method over 200 ms in
//! a release build, the 151 MB application exported in under 60 s on 16 threads. The
//! timing thresholds are asserted in release builds only; all of them only with
//! `DEXRS_ORACLE_ASSERT` set, like the other oracles.

mod common;

#[allow(
    clippy::print_stdout,
    clippy::unwrap_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::cast_precision_loss,
    reason = "test output and failures are the test's"
)]
mod tests {
    use std::collections::BTreeMap;
    use std::time::{Duration, Instant};

    use dexrs_decompile::DecompileOptions;
    use dexrs_testkit::JsonValue;

    use super::common::{self, oracle};

    #[test]
    #[ignore = "needs DEXRS_APKS; run by scripts/check.sh --apk"]
    fn apk_decompile_real_applications() {
        let apks = dexrs_testkit::real_apks();
        assert!(!apks.is_empty(), "DEXRS_APKS names no application");
        let smallest = apks
            .iter()
            .min_by_key(|p| std::fs::metadata(p).map_or(u64::MAX, |m| m.len()))
            .cloned();
        let release = !cfg!(debug_assertions);
        let mut failures = Vec::new();
        for path in &apks {
            let size = std::fs::metadata(path).map_or(0, |m| m.len());
            println!("== {} ({:.1} MB)", path.display(), size as f64 / 1e6);
            let scratch = dexrs_testkit::ScratchDir::new("dexrs-apk");
            let t = Instant::now();
            let artifact = common::open(path);
            let entries = common::entries(&artifact);
            let program = common::program(&entries, Some(common::embedded()));
            let load = t.elapsed();
            let opts = DecompileOptions {
                threads: 16,
                ..DecompileOptions::default()
            };
            let t = Instant::now();
            let pool = rayon::ThreadPoolBuilder::new()
                .num_threads(16)
                .build()
                .unwrap();
            let plan = pool.install(|| dexrs_decompile::plan(&program, &opts));
            let plan_time = t.elapsed();
            let t = Instant::now();
            let report = dexrs_decompile::export(&program, &plan, scratch.path(), &opts);
            let export_time = t.elapsed();
            assert!(report.errors.is_empty(), "{:?}", report.errors);
            let tiers = report.tiers;
            let share = oracle::pct(tiers.structured() as usize, tiers.total() as usize);
            println!(
                "load {:.2}s, plan {:.2}s, export {:.2}s on 16 threads (release build: {release})",
                load.as_secs_f64(),
                plan_time.as_secs_f64(),
                export_time.as_secs_f64()
            );
            println!(
                "units {}, methods with code {} (hidden {}): tier 1 {}, tier 2 {}, tier 3 {}, tier 4 {}; \
                 tier 1 or 2: {share:.2}%",
                report.units.len(),
                tiers.total(),
                report.hidden,
                tiers.expression,
                tiers.statement,
                tiers.listing,
                tiers.bytecode
            );
            println!("type Bottom: {} methods", report.bottom);
            for (k, v) in &report.budgets_hit {
                println!("budget hit: {k} {v}");
            }
            let mut reasons: Vec<(&String, &u64)> = report.reasons.iter().collect();
            reasons.sort_by(|a, b| b.1.cmp(a.1).then(a.0.cmp(b.0)));
            for (r, n) in reasons.iter().take(30) {
                println!("  {n:7} {r}");
            }
            // A method's whole cost: its own stages and its share of its unit's work.
            println!("slowest methods (own + share of the unit):");
            for (m, d) in &report.timings.slowest {
                let own = report
                    .methods()
                    .find(|r| &r.name == m)
                    .map_or(0.0, |r| r.time.as_secs_f64() * 1000.0);
                println!(
                    "  {:8.1} ms ({own:8.1} ms own) {m}",
                    d.as_secs_f64() * 1000.0
                );
            }
            println!("slowest units:");
            for (file, n, d) in &report.timings.slowest_units {
                println!("  {:8.1} ms {n:6} methods {file}", d.as_secs_f64() * 1000.0);
            }
            if share < 90.0 {
                failures.push(format!("{}: {share:.2}% at tier 1 or 2", path.display()));
            }
            if release {
                if let Some((m, d)) = report.timings.slowest.first() {
                    if *d > Duration::from_millis(200) {
                        failures.push(format!("{m} took {:.1} ms", d.as_secs_f64() * 1000.0));
                    }
                }
                if size > 100_000_000 && export_time > Duration::from_secs(60) {
                    failures.push(format!(
                        "the export took {:.1} s",
                        export_time.as_secs_f64()
                    ));
                }
            }
            if Some(path) == smallest.as_ref() {
                compile(&report, scratch.path());
            }
        }
        if !failures.is_empty() {
            println!("acceptance not met:\n  {}", failures.join("\n  "));
        }
        assert!(
            failures.is_empty() || !common::assert_thresholds(),
            "{failures:?}"
        );
    }

    /// Compiles an application's export once with the §13.2 command and reports the rate.
    fn compile(report: &dexrs_decompile::ExportReport, dir: &std::path::Path) {
        let Some(inputs) = oracle::inputs("apk_decompile_real_applications (javac)") else {
            return;
        };
        let sources: Vec<JsonValue> = report
            .units
            .iter()
            .map(|u| JsonValue::str(&dir.join(&u.path).display().to_string()))
            .collect();
        let t = Instant::now();
        let r = inputs
            .jc
            .run_with_timeout(
                "compile",
                &JsonValue::object([
                    ("sources", JsonValue::Array(sources)),
                    (
                        "classpath",
                        JsonValue::Array(vec![JsonValue::str(
                            &inputs.android_jar.display().to_string(),
                        )]),
                    ),
                    (
                        "output",
                        JsonValue::str(&dir.join("javac-out").display().to_string()),
                    ),
                ]),
                Duration::from_secs(3600),
            )
            .unwrap();
        let mut codes: BTreeMap<String, usize> = BTreeMap::new();
        let mut bad_files: BTreeMap<String, usize> = BTreeMap::new();
        let mut places: BTreeMap<String, Vec<oracle::Place>> = BTreeMap::new();
        let mut files: BTreeMap<String, (dexrs_ast::SourceMap, Vec<u16>)> = BTreeMap::new();
        let mut java_members = 0;
        for d in r
            .get("diagnostics")
            .map(JsonValue::items)
            .unwrap_or_default()
        {
            if d.get("kind").and_then(JsonValue::as_string).as_deref() != Some("ERROR") {
                continue;
            }
            let code = d
                .get("code")
                .and_then(JsonValue::as_string)
                .unwrap_or_default();
            let msg = d
                .get("message")
                .and_then(JsonValue::as_string)
                .unwrap_or_default();
            if code.contains("cant.resolve") && msg.contains("java.") {
                java_members += 1;
            }
            *codes.entry(code).or_default() += 1;
            let source = d
                .get("source")
                .and_then(JsonValue::as_string)
                .unwrap_or_default();
            *bad_files.entry(source.clone()).or_default() += 1;
            let pos = d
                .get("position")
                .and_then(JsonValue::as_u64)
                .or_else(|| d.get("start").and_then(JsonValue::as_u64));
            let (map, text) = files.entry(source.clone()).or_insert_with(|| {
                let text = std::fs::read_to_string(&source).unwrap_or_default();
                let map = oracle::read_map(std::path::Path::new(&format!("{source}.map")));
                (map, oracle::utf16(&text))
            });
            let place = oracle::place(map, text, pos);
            places.entry(source).or_default().push(place);
        }
        // One round of the §13.2 attribution: a method recompiles when it is in the
        // denominator, at tier 1 or 2, with no error attributed to it, in a unit without
        // class-level errors.
        let (mut ok, mut den) = (0usize, 0usize);
        for u in &report.units {
            let unit_places = places
                .get(&dir.join(&u.path).display().to_string())
                .cloned()
                .unwrap_or_default();
            let class_level = unit_places
                .iter()
                .any(|p| !matches!(p, oracle::Place::Method(_)));
            for m in u
                .methods
                .iter()
                .filter(|m| m.in_denominator() && m.hidden.is_none())
            {
                den += 1;
                let attributed = unit_places.contains(&oracle::Place::Method(m.method));
                if !class_level && !attributed && m.tier <= dexrs_ast::Tier::Statement {
                    ok += 1;
                }
            }
        }
        println!(
            "javac ({:.1}s): {} files with errors of {}; methods in error-free files at tier 1 or 2: \
             {ok}/{den} ({:.1}%); errors on java.* members absent from release 17: {java_members}",
            t.elapsed().as_secs_f64(),
            bad_files.len(),
            report.units.len(),
            oracle::pct(ok, den)
        );
        let mut codes: Vec<(String, usize)> = codes.into_iter().collect();
        codes.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
        for (c, n) in codes.iter().take(40) {
            println!("  {n:7} {c}");
        }
    }
}
