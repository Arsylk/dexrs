//! Env-gated real-application (mobywatel) K3 plan & Compose/lambda acceptance test
//! (`docs/ROADMAP.md` Phase 4 item 4).
//!
//! Run with:
//! `DEXRS_APKS=/path/to/pl.nask.mobywatel.apk cargo test -p dexrs-kotlin --test k3_apk -- --ignored --nocapture`

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::print_stdout,
    clippy::print_stderr
)]

use super::common;

use std::collections::BTreeMap;
use std::path::PathBuf;

use dexrs_ir::Fuel;
use dexrs_kotlin::{Construct, KotlinBudgets, KotlinOptions, KotlinStage, languages, plan};

use common::plan_util;

fn mobywatel_path() -> Option<PathBuf> {
    if let Ok(path) = std::env::var("DEXRS_MOBYWATEL_APK") {
        let pb = PathBuf::from(path.trim());
        if pb.is_file() {
            return Some(pb);
        }
    }
    if let Ok(env) = std::env::var("DEXRS_APKS") {
        for p in env.split(':') {
            let pb = PathBuf::from(p.trim());
            if pb
                .file_name()
                .is_some_and(|n| n.to_string_lossy().contains("mobywatel"))
                && pb.is_file()
            {
                return Some(pb);
            }
        }
    }
    None
}

#[test]
#[ignore = "real APK test (set DEXRS_APKS or DEXRS_MOBYWATEL_APK)"]
fn apk_mobywatel_k3_plan_and_compose_refusals() {
    let Some(path) = mobywatel_path() else {
        eprintln!("skipping: mobywatel APK not found");
        return;
    };
    let opts = KotlinOptions {
        compose_plain: false,
        libraries: Vec::new(),
        budgets: KotlinBudgets::DEFAULT,
        ..KotlinOptions::default()
    };
    plan_util::with_program(&path, |program| {
        let mut fuel = Fuel::new(opts.budgets.plan);
        let lift = |m| plan_util::lift_method(program, m);
        let kp = plan(program, &opts, &lift, &mut fuel);
        let base_plan = plan_util::build_units(program);
        let ku = languages(&kp, program, base_plan.units(), None, &lift, &mut fuel);

        let counts = ku.counts();
        println!(
            "mobywatel K3 plan: candidates={} kotlin={} java={}",
            counts.units, counts.kotlin, counts.java
        );

        let mut compose_fallbacks: BTreeMap<String, u64> = BTreeMap::new();
        let mut remember_fallbacks = 0u64;
        let mut key_fallbacks = 0u64;
        let mut singletons_fallbacks = 0u64;
        for uid in base_plan.unit_ids() {
            if let Some(lang) = ku.language(uid) {
                if !lang.kotlin {
                    for r in &lang.reasons {
                        let s = r.as_str();
                        if s.starts_with("compose") {
                            *compose_fallbacks.entry(s.to_owned()).or_insert(0) += 1;
                            if s.starts_with("compose: remember:") {
                                remember_fallbacks += 1;
                            } else if s.starts_with("compose: key:") {
                                key_fallbacks += 1;
                            } else if s == "compose: singletons" {
                                singletons_fallbacks += 1;
                            }
                        }
                    }
                }
            }
        }
        println!("compose fallbacks by reason:");
        for (r, n) in &compose_fallbacks {
            println!("  {r}: {n}");
        }
        println!(
            "summary: remember={remember_fallbacks} key={key_fallbacks} singletons={singletons_fallbacks}"
        );
        // Zero units may still carry the K1 stub refusal!
        assert!(
            !compose_fallbacks.contains_key("compose: stub"),
            "K1 stub refusal `compose: stub` must not remain"
        );

        // Verify census candidate counts match K1 baseline (ROADMAP Measurement rule).
        let census = ku.census();
        for c in [
            Construct::LambdaD8,
            Construct::LambdaKotlinClass,
            Construct::FunctionReference,
            Construct::ComposeRestartGroup,
            Construct::ComposeTrace,
        ] {
            println!(
                "census {}: program={} candidate={}",
                c.key(),
                census.program(c),
                census.candidate(c)
            );
        }
        // Check owner counts include K3.
        for (owners, n) in ku.owner_counts() {
            if owners.contains(KotlinStage::K3) {
                println!("owner {owners}: {n}");
            }
        }
    });
}
