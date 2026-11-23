//! Real-application `apk_` tests (`docs/ROADMAP.md` Phase 4 K1 acceptance,
//! `docs/notes/kotlin-survey-2026-11-18.md` §3.3):
//!
//! - `apk_hink_runtime_map_and_no_candidates`: verifies the null-check roles at survey §3.3's
//!   exact counts (205, 121, 70, 50 and 11, 11 and 3) and zero candidate units.
//! - `apk_mobywatel_runtime_map_and_census`: verifies `areEqual` at 37,654 call sites, the
//!   11,263 state-machine classes (8,186 suspend lambdas, 3,039 continuations), `Composer`,
//!   and prints every census row's program count beside the survey's volume.
//!
//! Marked `#[ignore]` by default (`scripts/check.sh --apk` runs them with `DEXRS_APKS`).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::print_stdout,
    clippy::print_stderr
)]

mod common;

use std::path::PathBuf;
use std::time::Instant;

use dexrs_ir::Fuel;
use dexrs_kotlin::{Construct, KotlinOptions, MachineKind, RuntimeRole, languages, plan};

use common::plan_util;

fn locate_apk(needle: &str, default_path: &str) -> Option<PathBuf> {
    if let Ok(env) = std::env::var("DEXRS_APKS") {
        for part in env.split(':').filter(|s| !s.is_empty()) {
            let p = PathBuf::from(part);
            if p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.contains(needle))
                && p.is_file()
            {
                return Some(p);
            }
        }
    }
    let fallback = PathBuf::from(default_path);
    fallback.is_file().then_some(fallback)
}

#[test]
#[ignore = "real-application APK test (run with --ignored or scripts/check.sh --apk)"]
fn apk_hink_runtime_map_and_no_candidates() {
    let Some(apk) = locate_apk("hink", "/opt/github/jadx/com.hddoc.hink.apk") else {
        eprintln!("skipping apk_hink_runtime_map_and_no_candidates: APK not found");
        return;
    };
    let t0 = Instant::now();
    let opts = KotlinOptions::default();
    plan_util::with_program(&apk, |program| {
        let unit_plan = plan_util::build_units(program);
        let mut fuel = Fuel::new(opts.budgets.plan);
        let lift = |m| plan_util::lift_method(program, m);
        let kp = plan(program, &opts, &lift, &mut fuel);
        let ku = languages(&kp, program, unit_plan.units(), None, &lift, &mut fuel);
        let rt = kp.runtime();

        println!("hink plan+languages in {:.2?}", t0.elapsed());
        for row in rt.report(program) {
            if row.member != "unresolved" {
                println!(
                    "  {:40} {:>6} sites  [{}] {}",
                    row.role, row.call_sites, row.by, row.member
                );
                if row.member == "ambiguous" {
                    if let Some(role) = RuntimeRole::from_name(row.role) {
                        if let dexrs_kotlin::RoleResolution::Ambiguous(ms) = rt.get(role) {
                            let descs: Vec<String> = ms
                                .iter()
                                .map(|m| dexrs_kotlin::plan::runtime::member_desc(program, *m))
                                .collect();
                            println!("      candidates: {descs:?}");
                        }
                    }
                }
            }
        }

        // Survey §3.3 exact counts on hink:
        assert_eq!(rt.call_sites(RuntimeRole::CheckNotNullParameter), 205);
        assert_eq!(rt.call_sites(RuntimeRole::CheckNotNullExpressionValue), 121);
        assert_eq!(rt.call_sites(RuntimeRole::ThrowUninitializedProperty), 70);
        assert_eq!(rt.call_sites(RuntimeRole::CheckNotNull), 50);
        assert_eq!(rt.call_sites(RuntimeRole::CheckNotNullMessage), 11);
        assert_eq!(rt.call_sites(RuntimeRole::CheckParameterIsNotNull), 11);
        assert_eq!(rt.call_sites(RuntimeRole::CheckExpressionValueIsNotNull), 3);
        assert_eq!(rt.call_sites(RuntimeRole::AreEqual), 41);
        assert_eq!(rt.call_sites(RuntimeRole::StringPlus), 14);

        // No Kotlin metadata -> 0 candidate units.
        assert_eq!(ku.counts().units, 0);
        assert_eq!(ku.counts().kotlin, 0);
        assert_eq!(ku.counts().java, 0);
    });
}

#[test]
#[ignore = "real-application APK test (run with --ignored or scripts/check.sh --apk)"]
fn apk_mobywatel_runtime_map_and_census() {
    let Some(apk) = locate_apk("mobywatel", "/home/arsylk/pl.nask.mobywatel.apk") else {
        eprintln!("skipping apk_mobywatel_runtime_map_and_census: APK not found");
        return;
    };
    let t0 = Instant::now();
    let opts = KotlinOptions::default();
    plan_util::with_program(&apk, |program| {
        let t_prog = t0.elapsed();
        let unit_plan = plan_util::build_units(program);
        let mut fuel = Fuel::new(opts.budgets.plan);
        let lift = |m| plan_util::lift_method(program, m);
        let kp = plan(program, &opts, &lift, &mut fuel);
        let t_plan = t0.elapsed();
        let ku = languages(&kp, program, unit_plan.units(), None, &lift, &mut fuel);
        let t_all = t0.elapsed();
        let rt = kp.runtime();

        println!(
            "mobywatel timings: program={t_prog:.2?}, plan={:.2?}, languages={:.2?}, total={t_all:.2?}",
            t_plan.saturating_sub(t_prog),
            t_all.saturating_sub(t_plan)
        );
        for row in rt.report(program) {
            if row.member != "unresolved" {
                println!(
                    "  {:40} {:>6} sites  [{}] {}",
                    row.role, row.call_sites, row.by, row.member
                );
                if row.member == "ambiguous" {
                    if let Some(role) = RuntimeRole::from_name(row.role) {
                        if let dexrs_kotlin::RoleResolution::Ambiguous(ms) = rt.get(role) {
                            let descs: Vec<String> = ms
                                .iter()
                                .map(|m| dexrs_kotlin::plan::runtime::member_desc(program, *m))
                                .collect();
                            println!("      candidates: {descs:?}");
                        }
                    }
                }
            }
        }

        // Exact acceptance checks from ROADMAP K1:
        assert_eq!(rt.call_sites(RuntimeRole::AreEqual), 37_654);
        assert!(
            rt.get(RuntimeRole::Composer).is_resolved(),
            "Composer role must resolve on mobywatel"
        );

        let mut suspend_lambdas = 0usize;
        let mut continuations = 0usize;
        let mut restricted_lambdas = 0usize;
        let mut restricted_continuations = 0usize;
        for m in kp.facts().machines().values() {
            match m.kind {
                MachineKind::SuspendLambda => suspend_lambdas += 1,
                MachineKind::Continuation => continuations += 1,
                MachineKind::RestrictedSuspendLambda => restricted_lambdas += 1,
                MachineKind::RestrictedContinuation => restricted_continuations += 1,
            }
        }
        let total_machines = kp.facts().machines().len();
        println!(
            "mobywatel state machines: total={total_machines}, suspend_lambda={suspend_lambdas}, \
             continuation={continuations}, restricted_lambda={restricted_lambdas}, \
             restricted_continuation={restricted_continuations}"
        );
        assert_eq!(total_machines, 11_263);
        assert_eq!(suspend_lambdas, 8_186);
        assert_eq!(continuations, 3_039);

        // Candidate summary & fallbacks.
        println!("mobywatel candidates: {:?}", ku.counts());
        println!("mobywatel fallbacks: {:?}", ku.fallback_counts());
        println!("mobywatel owners: {:?}", ku.owner_counts());

        // Print every census row's program count beside survey §3.3's volume.
        let survey_volumes: &[(Construct, Option<u64>)] = &[
            (Construct::MachineContinuation, Some(3_041)), // 3,039 + 2 restricted
            (Construct::MachineSuspendLambda, Some(8_222)), // 8,186 + 36 restricted
            (Construct::ThrowOnFailure, Some(22_727)),
            (Construct::ResumeBeforeInvoke, Some(11_252)),
            (Construct::ComposeRestartGroup, Some(3_025)),
            (Construct::ComposeTrace, Some(8_928)),
            (Construct::LambdaD8, Some(24_103)),
            (Construct::LambdaKotlinClass, Some(628)),
            (Construct::FunctionReference, Some(278)),
            (Construct::DataClass, Some(12_428)),
            (Construct::DataObject, Some(6_836)),
            (Construct::Object, Some(1_009)),
            (Construct::Companion, Some(1_783)),
            (Construct::DelegatedProperty, Some(826)),
            (Construct::DefaultStub, Some(1_778)),
            (Construct::DefaultCtor, Some(1_472)),
            (Construct::WhenMapping, Some(1_062)), // 1,062 with metadata (1,258 total)
            (Construct::AreEqual, Some(37_654)),
            (Construct::ParamCheck, Some(0)),
            (Construct::ExpressionCheck, Some(0)),
            (Construct::NonNullCast, Some(0)),
        ];
        println!("\nCensus program vs survey volumes:");
        for &(c, survey) in survey_volumes {
            let prog = ku.census().program(c);
            let cand = ku.census().candidate(c);
            let diff_note = match survey {
                Some(0) => {
                    if prog == 0 {
                        "exact 0".to_owned()
                    } else {
                        format!("DIFF >5% (survey 0, got {prog})")
                    }
                }
                Some(s) => {
                    let pct_tenths = prog.abs_diff(s).saturating_mul(1000) / s;
                    let whole = pct_tenths / 10;
                    let frac = pct_tenths % 10;
                    if pct_tenths > 50 {
                        format!("DIFF {whole}.{frac}% (>5%)")
                    } else {
                        format!("diff {whole}.{frac}%")
                    }
                }
                None => "n/a".to_owned(),
            };
            println!(
                "  {:24} program={:>7} candidate={:>7} survey={:>7}  {}",
                c.key(),
                prog,
                cand,
                survey.map_or_else(|| "-".to_owned(), |v| v.to_string()),
                diff_note
            );
        }
    });
}
