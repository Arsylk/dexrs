//! Real applications under `--target kotlin` (`docs/KOTLIN.md` §10.6, `docs/ROADMAP.md`
//! Phase 4 K1), env-gated by `DEXRS_APKS` and marked `#[ignore]`.
//!
//! Exports each application with `--target kotlin` and `--verify report` with no panic, and
//! prints: candidate units, Kotlin vs Java units, Java fallbacks by reason and by owner set,
//! tier distribution, runtime map highlights, and the census table (`program`, `candidate`,
//! `rewritten`, `kotlin_not_rewritten`, `java` by owner set).

use super::common;

#[allow(
    clippy::print_stdout,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::cast_precision_loss,
    reason = "test output and failures are the test's"
)]
mod tests {
    use std::time::Instant;

    use dexrs_decompile::{DecompileOptions, Hooks, OutputTarget, VerifyMode};
    use dexrs_kotlin::KotlinPlanned;

    use super::common::{self, oracle};

    #[test]
    #[ignore = "needs DEXRS_APKS; run by scripts/check.sh --apk"]
    fn apk_kotlin_real_applications() {
        let apks = dexrs_testkit::real_apks();
        assert!(!apks.is_empty(), "DEXRS_APKS names no application");
        let threads: usize = std::env::var("RUST_TEST_THREADS")
            .ok()
            .and_then(|s| s.parse().ok())
            .unwrap_or(3);
        for path in &apks {
            let size = std::fs::metadata(path).map_or(0, |m| m.len());
            println!(
                "== kotlin {} ({:.1} MB, threads={threads})",
                path.display(),
                size as f64 / 1e6
            );
            let scratch = dexrs_testkit::ScratchDir::new("dexrs-apk-kotlin");
            let t = Instant::now();
            let artifact = common::open(path);
            let entries = common::entries(&artifact);
            let program = common::program(&entries, Some(common::embedded()));
            let load = t.elapsed();
            let opts = DecompileOptions {
                target: OutputTarget::Kotlin,
                verify: Some(VerifyMode::Report),
                threads,
                ..oracle::options()
            };
            let t = Instant::now();
            let pool = rayon::ThreadPoolBuilder::new()
                .num_threads(threads)
                .build()
                .unwrap();
            let plan = pool.install(|| dexrs_decompile::plan(&program, &opts, &Hooks::none()));
            let plan_time = t.elapsed();
            let t = Instant::now();
            let report =
                dexrs_decompile::export(&program, &plan, scratch.path(), &opts, &Hooks::none());
            let export_time = t.elapsed();
            assert!(report.errors.is_empty(), "{:?}", report.errors);
            let kr = report.kotlin.as_ref().expect("kotlin report");
            println!(
                "  load={:.1}s plan={:.1}s export={:.1}s  units: kotlin={} java={}",
                load.as_secs_f64(),
                plan_time.as_secs_f64(),
                export_time.as_secs_f64(),
                kr.kotlin_units,
                kr.java_units
            );
            println!(
                "  candidates: units={} kotlin={} java={}",
                kr.candidates.units, kr.candidates.kotlin, kr.candidates.java
            );
            println!(
                "  tiers: expr={} stmt={} listing={} bytecode={} (hidden={})",
                report.tiers.expression,
                report.tiers.statement,
                report.tiers.listing,
                report.tiers.bytecode,
                report.hidden
            );
            if !kr.fallbacks.is_empty() {
                println!("  fallbacks (first reason):");
                for (why, n) in &kr.fallbacks {
                    println!("    {n:6} {why}");
                }
            }
            if let Some(planned) = plan
                .kotlin()
                .and_then(|k| k.as_any().downcast_ref::<KotlinPlanned>())
            {
                let owners = planned.units.owner_counts();
                if !owners.is_empty() {
                    println!("  fallbacks (owner set):");
                    for (o, n) in owners {
                        println!("    {n:6} {o}");
                    }
                }
            }
            println!("  runtime map highlights:");
            for (role, member, sites) in &kr.runtime_map {
                if *sites > 0 || member != "unresolved" {
                    println!("    {role:30} sites={sites:6} {member}");
                }
            }
            println!("  census:");
            for (construct, row) in &kr.census {
                if row.program > 0 || row.candidate > 0 {
                    let java_parts: Vec<String> =
                        row.java.iter().map(|(o, n)| format!("{o}={n}")).collect();
                    println!(
                        "    {construct:24} prog={:6} cand={:6} rew={:5} kt_no={:5} java=[{}]",
                        row.program,
                        row.candidate,
                        row.rewritten,
                        row.kotlin_not_rewritten,
                        java_parts.join(", ")
                    );
                }
            }
            // hink has no Kotlin metadata (`docs/ROADMAP.md` Phase 4 K1).
            if path.file_name().and_then(|n| n.to_str()) == Some("com.hddoc.hink.apk") {
                assert_eq!(kr.candidates.units, 0, "hink should have 0 candidate units");
                assert_eq!(kr.kotlin_units, 0, "hink should have 0 Kotlin units");
            }
        }
    }
}
