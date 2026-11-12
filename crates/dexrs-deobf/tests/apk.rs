//! Real applications with `string-decrypt` (ROADMAP plugin stage 3, "Real applications"), run
//! by `scripts/check.sh --apk` with `DEXRS_APKS` naming them: each application is planned and
//! exported on 16 threads with the embedded framework class set, once without the plugin and
//! once with it (`min-sdk` 21, no JVM helper), with no panic.
//!
//! Acceptance: the methods at tier 1 or 2 with the plugin number at least those without it,
//! less 0.5% of the methods with code; every method that drops is listed with its reason.
//! The test reports the export time with and without the plugin, the stage's outcomes, folds
//! and refusals, its `during(D)` enlargements and its `clinit-order` refusals (the facts' own
//! and the stage's), and the cleaned IRs that failed `verify_with` (none may).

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
    use std::time::Instant;

    use dexrs_ast::Tier;
    use dexrs_decompile::{DecompileOptions, ExportReport, Hooks};
    use dexrs_model::{ClassSet, Program};
    use dexrs_testkit::JsonValue;

    use super::common;

    fn embedded() -> &'static ClassSet {
        static SET: std::sync::LazyLock<ClassSet> =
            std::sync::LazyLock::new(|| dexrs_decompile::embedded_framework().unwrap());
        &SET
    }

    /// Plans and exports `program` on 16 threads, returning the report, the plan and export
    /// times, and the verify failures of the cleaned IRs.
    fn run(
        program: &Program<'_>,
        opts: &DecompileOptions,
        hooks: &Hooks<'_>,
        out: &std::path::Path,
    ) -> (ExportReport, f64, f64, Vec<String>) {
        let pool = rayon::ThreadPoolBuilder::new()
            .num_threads(16)
            .build()
            .unwrap();
        pool.install(|| {
            let t = Instant::now();
            let plan = dexrs_decompile::plan(program, opts, hooks);
            let plan_s = t.elapsed().as_secs_f64();
            let t = Instant::now();
            let _ = std::fs::remove_dir_all(out);
            std::fs::create_dir_all(out).unwrap();
            let report = dexrs_decompile::export(program, &plan, out, opts, hooks);
            let export_s = t.elapsed().as_secs_f64();
            let s = program.symbols();
            let bad = dexrs_decompile::StageRun::of(&plan)
                .map(|r| {
                    r.verify_failures()
                        .map(|(m, e)| format!("{}: {e}", s.method_descriptor(m)))
                        .collect()
                })
                .unwrap_or_default();
            (report, plan_s, export_s, bad)
        })
    }

    fn member<'a>(v: &'a JsonValue, path: &[&str]) -> Option<&'a JsonValue> {
        let mut cur = v;
        for p in path {
            cur = cur.get(p)?;
        }
        Some(cur)
    }

    #[test]
    #[ignore = "needs DEXRS_APKS; run by scripts/check.sh --apk"]
    fn apk_string_decrypt_on_real_applications() {
        let apks = dexrs_testkit::real_apks();
        assert!(!apks.is_empty(), "DEXRS_APKS names no application");
        let release = !cfg!(debug_assertions);
        let mut failures = Vec::new();
        for path in &apks {
            println!("== {} (release build: {release})", path.display());
            let artifact = dexrs_container::Artifact::open(path).unwrap();
            let entries = common::entries(&artifact);
            let program = common::program(&entries, Some(embedded()));
            let scratch = common::scratch("apk");
            let plain_opts = DecompileOptions {
                threads: 16,
                ..DecompileOptions::default()
            };
            let (plain, plain_plan, plain_export, _) = run(
                &program,
                &plain_opts,
                &Hooks::none(),
                &scratch.join("plain"),
            );
            let _ = std::fs::remove_dir_all(scratch.join("plain"));
            let plugins = common::stage_options(&[]);
            let hooks = common::hooks(&plugins);
            let opts = DecompileOptions {
                threads: 16,
                plugins: plugins.clone(),
                ..DecompileOptions::default()
            };
            let (with, plan_s, export_s, bad) =
                run(&program, &opts, &hooks, &scratch.join("stage"));
            let _ = std::fs::remove_dir_all(scratch.join("stage"));
            assert!(
                plain.errors.is_empty() && with.errors.is_empty(),
                "{:?} {:?}",
                plain.errors,
                with.errors
            );
            println!(
                "without the plugin: plan {plain_plan:.2}s, export {plain_export:.2}s; with it: plan {plan_s:.2}s, export {export_s:.2}s"
            );
            let ok = |r: &ExportReport| r.tiers.expression + r.tiers.statement;
            let total = plain.tiers.total();
            println!(
                "methods with code {total}: tier 1 or 2 without {} ({:?}), with {} ({:?})",
                ok(&plain),
                plain.tiers,
                ok(&with),
                with.tiers
            );
            let tiers: BTreeMap<_, _> = with.methods().map(|m| (m.method, m)).collect();
            let mut drops = Vec::new();
            let mut unhidden = Vec::new();
            for m in plain.methods() {
                if let Some(on) = tiers.get(&m.method) {
                    if m.tier <= Tier::Statement && on.tier > Tier::Statement {
                        drops.push(format!(
                            "{} {:?} -> {:?}: {:?} {:?} (stage: {:?})",
                            m.name, m.tier, on.tier, on.reasons, on.details, on.deobf
                        ));
                    }
                    if m.hidden.is_some() && on.hidden.is_none() {
                        unhidden.push(format!(
                            "{} (hidden without the plugin: {:?}; stage: {:?})",
                            m.name, m.hidden, on.deobf
                        ));
                    }
                }
            }
            println!(
                "methods hidden by a pass: {} without the plugin, {} with it; {} printed with it only",
                plain.hidden,
                with.hidden,
                unhidden.len()
            );
            let mut by_reason: BTreeMap<String, usize> = BTreeMap::new();
            for m in plain.methods() {
                if let (Some(why), Some(on)) = (&m.hidden, tiers.get(&m.method)) {
                    if on.hidden.is_none() {
                        *by_reason.entry(why.clone()).or_default() += 1;
                    }
                }
            }
            println!(
                "printed with the plugin only, by the reason a pass hid them without it: {by_reason:?}"
            );
            for u in unhidden.iter().take(20) {
                println!("  UNHIDDEN {u}");
            }
            println!("{} methods drop below tier 2 with the plugin", drops.len());
            for d in &drops {
                println!("  DROP {d}");
            }
            let floor = ok(&plain).saturating_sub(total / 200);
            if ok(&with) < floor {
                failures.push(format!(
                    "{}: {} methods at tier 1 or 2 with the plugin, below {floor}",
                    path.display(),
                    ok(&with)
                ));
            }
            let defects = common::stage_defects(&with);
            if !defects.is_empty() {
                failures.push(format!("{}: stage defects {defects:?}", path.display()));
            }
            if !bad.is_empty() {
                println!("cleaned IRs failing verify_with: {}", bad.len());
                for b in bad.iter().take(20) {
                    println!("  VERIFY {b}");
                }
                failures.push(format!(
                    "{}: {} cleaned IRs fail verify_with",
                    path.display(),
                    bad.len()
                ));
            }
            let Some(stage) = with.stage.as_ref().map(dexrs_plugin::StageReport::to_json) else {
                failures.push(format!("{}: no stage section", path.display()));
                continue;
            };
            for key in ["outcomes", "folds", "refusals", "assumptions"] {
                if let Some(v) = stage.get(key) {
                    println!("{key}: {}", v.to_json());
                }
            }
            let enlargements =
                member(&stage, &["facts", "during_enlargements"]).map_or(&[][..], JsonValue::items);
            println!("during(D) enlargements: {}", enlargements.len());
            let mut by_cause: BTreeMap<String, (u64, u64)> = BTreeMap::new();
            for e in enlargements {
                let cause = e
                    .get("cause")
                    .and_then(JsonValue::as_string)
                    .unwrap_or_default();
                let added = e.get("added").and_then(JsonValue::as_u64).unwrap_or(0);
                let slot = by_cause.entry(cause).or_default();
                slot.0 += 1;
                slot.1 += added;
            }
            for (cause, (n, added)) in &by_cause {
                println!("  {cause}: {n} edges, {added} methods added");
            }
            for e in enlargements.iter().take(10) {
                println!("  {}", e.to_json());
            }
            let clinit_facts =
                member(&stage, &["facts", "clinit_order"]).map_or(&[][..], JsonValue::items);
            let clinit_stage = member(&stage, &["refusals", "clinit-order"])
                .and_then(JsonValue::as_u64)
                .unwrap_or(0);
            println!(
                "clinit-order refusals: {} by the facts, {clinit_stage} by the stage's folds",
                clinit_facts.len()
            );
            for c in clinit_facts.iter().take(10) {
                println!("  {}", c.to_json());
            }
            for key in ["unscanned", "unresolved_writes", "class_loaders"] {
                let n = member(&stage, &["facts", key]).map_or(0, |v| v.items().len());
                println!("facts {key}: {n}");
            }
        }
        assert!(failures.is_empty(), "{failures:?}");
    }
}
