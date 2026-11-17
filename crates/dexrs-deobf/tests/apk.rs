//! Real applications with `string-decrypt` (ROADMAP plugin stages 3 and 4b, "Real
//! applications"), run by `scripts/check.sh --apk` with `DEXRS_APKS` naming them: each
//! application is planned and exported on 16 threads with the embedded framework class set,
//! once without the plugin and once with it (`min-sdk` 21, defaults: `trust-statics` on, no
//! JVM helper), with no panic.
//!
//! Acceptance: on the methods both exports print (present and hidden by no pass in either),
//! the methods at tier 1 or 2 with the plugin number at least those without it, less 0.5% of
//! the methods with code; every method that drops is listed with its reason; no fold record
//! replaces a plain value (`docs/DEOBF.md` §6.2: the instruction a value fold names is never a
//! static read, an instance `String` read, a constant, or a phi or cast of those alone). The
//! test reports the export time with and without the plugin, the stage's outcomes, folds and
//! refusals, its `trust-statics` counts, its `during(D)` enlargements and its `clinit-order`
//! refusals (the facts' own and the stage's), and the cleaned IRs that failed `verify_with`
//! (none may).
//!
//! `apk_string_decrypt_on_obfuscated_samples` does the same over the obfuscated samples of
//! `DEXRS_DEOBF_SAMPLES` (`docs/DEOBF.md` §13.1; exported, never run), with `trust-statics` on
//! and off.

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
    use dexrs_ir::{Fuel, MethodIr, Op};
    use dexrs_model::{ClassSet, Program};
    use dexrs_plugin::{FoldKind, PluginOptions};
    use dexrs_testkit::JsonValue;

    use super::common;

    fn embedded() -> &'static ClassSet {
        static SET: std::sync::LazyLock<ClassSet> =
            std::sync::LazyLock::new(|| dexrs_decompile::embedded_framework().unwrap());
        &SET
    }

    /// What one run gave: the report, the plan and export times, the verify failures of the
    /// cleaned IRs, and the fold records that replace a plain value.
    struct Run {
        report: ExportReport,
        plan_s: f64,
        export_s: f64,
        bad: Vec<String>,
        plain: Vec<String>,
    }

    /// Plans and exports `program` on 16 threads.
    fn run(
        program: &Program<'_>,
        opts: &DecompileOptions,
        hooks: &Hooks<'_>,
        out: &std::path::Path,
    ) -> Run {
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
            let plain = plain_violations(program, &plan);
            Run {
                report,
                plan_s,
                export_s,
                bad,
                plain,
            }
        })
    }

    /// The value fold records of the plan's cleaned methods whose instruction is a plain
    /// value (§6.2), found by code unit in the lifted IR (a violation when every
    /// value-defining instruction there is plain).
    fn plain_violations(program: &Program<'_>, plan: &dexrs_idioms::Plan) -> Vec<String> {
        let s = program.symbols();
        let mut out = Vec::new();
        for (m, record) in dexrs_decompile::stage_records(plan) {
            let values: Vec<_> = record
                .folds
                .iter()
                .filter(|f| {
                    !matches!(
                        f.kind,
                        FoldKind::Branch
                            | FoldKind::Removal
                            | FoldKind::DeIndirection
                            | FoldKind::InlinedWrapper
                    )
                })
                .collect();
            if values.is_empty() {
                continue;
            }
            let Ok(ir) = dexrs_lift::lift_method(program, m, &mut Fuel::new(50_000_000)) else {
                continue;
            };
            let plain = plain_values(&ir, s);
            for f in values {
                let defs: Vec<bool> = ir
                    .block_ids()
                    .flat_map(|b| ir.insts_of(b))
                    .filter(|(_, i)| i.at == f.at && !i.op.is_exception())
                    .filter_map(|(_, i)| i.op.dst())
                    .map(|d| plain.get(d.index()).copied().unwrap_or(false))
                    .collect();
                if !defs.is_empty() && defs.iter().all(|p| *p) {
                    out.push(format!(
                        "{} at {:#x}: {:?} {:?}",
                        s.method_descriptor(m),
                        f.at.0,
                        f.kind,
                        f.value
                    ));
                }
            }
        }
        out
    }

    /// The plain values of `ir` (§6.2): the greatest set closed under phis and casts.
    fn plain_values(ir: &MethodIr, s: &dexrs_model::Symbols) -> Vec<bool> {
        let mut plain = vec![false; ir.values.len()];
        let insts: Vec<_> = ir
            .block_ids()
            .flat_map(|b| ir.insts_of(b))
            .map(|(_, i)| *i)
            .collect();
        for i in &insts {
            // Phis and casts start plain and lose it below unless every input is plain.
            match i.op {
                Op::Const { dst, .. }
                | Op::StaticGet { dst, .. }
                | Op::Phi { dst, .. }
                | Op::CheckCast { dst, .. } => plain[dst.index()] = true,
                Op::InstanceGet { dst, field, .. }
                    if s.get_field(field)
                        .is_some_and(|f| s.type_desc(f.ty) == "Ljava/lang/String;") =>
                {
                    plain[dst.index()] = true;
                }
                _ => {}
            }
        }
        loop {
            let mut changed = false;
            for i in &insts {
                let (dst, args): (_, Vec<_>) = match i.op {
                    Op::Phi { dst, args } => (dst, ir.operands_of(args).to_vec()),
                    Op::CheckCast { dst, obj, .. } => (dst, vec![obj]),
                    _ => continue,
                };
                if plain[dst.index()] && args.iter().any(|a| *a != dst && !plain[a.index()]) {
                    plain[dst.index()] = false;
                    changed = true;
                }
            }
            if !changed {
                return plain;
            }
        }
    }

    /// Exports `path` without the plugin and with it under `plugins`, checks the acceptance
    /// of the module documentation, prints what it measured, and returns the failures.
    #[allow(clippy::too_many_lines, reason = "one application's report, in order")]
    fn check(path: &std::path::Path, plugins: &PluginOptions, label: &str) -> Vec<String> {
        let mut failures = Vec::new();
        println!("== {} {label}", path.display());
        let artifact = dexrs_container::Artifact::open(path).unwrap();
        let entries = common::entries(&artifact);
        let program = common::program(&entries, Some(embedded()));
        let scratch = common::scratch("apk");
        let plain_opts = DecompileOptions {
            threads: 16,
            ..DecompileOptions::default()
        };
        let base = run(
            &program,
            &plain_opts,
            &Hooks::none(),
            &scratch.join("plain"),
        );
        let _ = std::fs::remove_dir_all(scratch.join("plain"));
        let hooks = common::hooks(plugins);
        let opts = DecompileOptions {
            threads: 16,
            plugins: plugins.clone(),
            ..DecompileOptions::default()
        };
        let with = run(&program, &opts, &hooks, &scratch.join("stage"));
        let _ = std::fs::remove_dir_all(scratch.join("stage"));
        let (plain, with_r) = (&base.report, &with.report);
        if !plain.errors.is_empty() || !with_r.errors.is_empty() {
            failures.push(format!(
                "{}: export errors {:?} {:?}",
                path.display(),
                plain.errors,
                with_r.errors
            ));
        }
        println!(
            "without the plugin: plan {:.2}s, export {:.2}s; with it: plan {:.2}s, export {:.2}s",
            base.plan_s, base.export_s, with.plan_s, with.export_s
        );
        let ok = |r: &ExportReport| r.tiers.expression + r.tiers.statement;
        let total = plain.tiers.total();
        println!(
            "methods with code {total}: tier 1 or 2 without {} ({:?}), with {} ({:?})",
            ok(plain),
            plain.tiers,
            ok(with_r),
            with_r.tiers
        );
        // The same methods: those both exports print, hidden by no pass in either.
        let tiers: BTreeMap<_, _> = with_r.methods().map(|m| (m.method, m)).collect();
        let (mut same, mut same_without, mut same_with) = (0u64, 0u64, 0u64);
        let mut drops = Vec::new();
        let mut unhidden = Vec::new();
        let mut hidden_only_with = 0u64;
        for m in plain.methods() {
            let Some(on) = tiers.get(&m.method) else {
                continue;
            };
            match (m.hidden.is_some(), on.hidden.is_some()) {
                (false, false) => {
                    same += 1;
                    same_without += u64::from(m.tier <= Tier::Statement);
                    same_with += u64::from(on.tier <= Tier::Statement);
                }
                (true, false) => unhidden.push(format!(
                    "{} (hidden without the plugin: {:?}; stage: {:?})",
                    m.name, m.hidden, on.deobf
                )),
                (false, true) => hidden_only_with += 1,
                (true, true) => {}
            }
            if m.hidden.is_none()
                && on.hidden.is_none()
                && m.tier <= Tier::Statement
                && on.tier > Tier::Statement
            {
                drops.push(format!(
                    "{} {:?} -> {:?}: {:?} {:?} (stage: {:?})",
                    m.name, m.tier, on.tier, on.reasons, on.details, on.deobf
                ));
            }
        }
        println!(
            "the same methods ({same}, printed by both): tier 1 or 2 without {same_without}, with {same_with}"
        );
        println!(
            "methods hidden by a pass: {} without the plugin, {} with it; {} printed with it only, {} hidden with it only",
            plain.hidden,
            with_r.hidden,
            unhidden.len(),
            hidden_only_with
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
        let floor = same_without.saturating_sub(total / 200);
        if same_with < floor {
            failures.push(format!(
                "{}: {same_with} of the same methods at tier 1 or 2 with the plugin, below {floor}",
                path.display()
            ));
        }
        let defects = common::stage_defects(with_r);
        if !defects.is_empty() {
            failures.push(format!("{}: stage defects {defects:?}", path.display()));
        }
        if !with.bad.is_empty() {
            println!("cleaned IRs failing verify_with: {}", with.bad.len());
            for b in with.bad.iter().take(20) {
                println!("  VERIFY {b}");
            }
            failures.push(format!(
                "{}: {} cleaned IRs fail verify_with",
                path.display(),
                with.bad.len()
            ));
        }
        println!(
            "fold records replacing a plain value (§6.2): {}",
            with.plain.len()
        );
        if !with.plain.is_empty() {
            for b in with.plain.iter().take(20) {
                println!("  PLAIN {b}");
            }
            failures.push(format!(
                "{}: {} fold records replace a plain value",
                path.display(),
                with.plain.len()
            ));
        }
        let Some(stage) = with_r
            .stage
            .as_ref()
            .map(dexrs_plugin::StageReport::to_json)
        else {
            failures.push(format!("{}: no stage section", path.display()));
            return failures;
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
        failures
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
        println!("release build: {}", !cfg!(debug_assertions));
        let plugins = common::stage_options(&[]);
        let mut failures = Vec::new();
        for path in &apks {
            failures.extend(check(path, &plugins, "(trust-statics on)"));
        }
        assert!(failures.is_empty(), "{failures:?}");
    }

    #[test]
    #[ignore = "needs DEXRS_DEOBF_SAMPLES; run by scripts/check.sh --apk"]
    fn apk_string_decrypt_on_obfuscated_samples() {
        let Some(dir) = std::env::var_os("DEXRS_DEOBF_SAMPLES") else {
            println!("skipped: DEXRS_DEOBF_SAMPLES is not set");
            return;
        };
        let mut samples: Vec<std::path::PathBuf> = std::fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|e| e == "dex" || e == "apk"))
            .collect();
        samples.sort();
        assert!(
            !samples.is_empty(),
            "no sample in {}",
            dir.to_string_lossy()
        );
        println!("release build: {}", !cfg!(debug_assertions));
        let mut failures = Vec::new();
        for path in &samples {
            for (label, extra) in [
                ("(trust-statics on)", &[][..]),
                (
                    "(trust-statics off)",
                    &["string-decrypt.trust-statics=false"][..],
                ),
            ] {
                let plugins = common::stage_options(extra);
                failures.extend(check(path, &plugins, label));
            }
        }
        assert!(failures.is_empty(), "{failures:?}");
    }
}
