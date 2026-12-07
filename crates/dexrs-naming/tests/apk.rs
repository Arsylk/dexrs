//! Real applications with the smart-naming plugin and `--rename-short` (`docs/ROADMAP.md`,
//! plugin stage 2; `docs/DECOMPILE.md` §13.8), run by `scripts/check.sh --apk` with
//! `DEXRS_APKS` naming them. Each application is planned and exported in full on 16 threads
//! with the embedded framework class set two ways: with `--rename-short` and the plugin
//! (default options), and with `--rename-short` alone (the plain export is `dexrs-decompile`'s
//! `apk.rs`). Acceptance: no panic, and the
//! methods at tier 1 or 2 with the plugin number at least those without it (both with
//! `--rename-short`) less 0.5% of the methods with code. Every method that drops a tier with
//! the plugin is listed with its reason, and the export times and the names the plan gave
//! are reported.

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
    use dexrs_decompile::{DecompileOptions, ExportReport};
    use dexrs_idioms::Plan;
    use dexrs_model::{MethodId, Program};

    use super::common;

    /// One export of a run: its report, its plan's rename counts and its times.
    struct Run {
        report: ExportReport,
        renamed: (usize, usize, usize, usize),
        plan_secs: f64,
        export_secs: f64,
    }

    /// How many classes, fields and methods the plan renamed, and how many of the methods
    /// print as `get..`/`set..` accessors.
    fn renamed(program: &Program<'_>, plan: &Plan) -> (usize, usize, usize, usize) {
        let a = plan.aliases();
        let mut out = (0, 0, 0, 0);
        for c in program.classes() {
            if a.class(c.ty).is_some_and(|x| x.renamed_from.is_some()) {
                out.0 += 1;
            }
            for f in &c.fields {
                if a.field(f.id).is_some_and(|x| x.renamed_from.is_some()) {
                    out.1 += 1;
                }
            }
            for m in &c.methods {
                if let Some(x) = a.method(m.id).filter(|x| x.renamed_from.is_some()) {
                    out.2 += 1;
                    if x.name.starts_with("get") || x.name.starts_with("set") {
                        out.3 += 1;
                    }
                }
            }
        }
        out
    }

    fn run(program: &Program<'_>, opts: &DecompileOptions) -> Run {
        let hooks = common::hooks(opts);
        let scratch = dexrs_testkit::ScratchDir::new("dexrs-naming-apk");
        let pool = rayon::ThreadPoolBuilder::new()
            .num_threads(16)
            .build()
            .unwrap();
        let t = Instant::now();
        let plan = pool.install(|| dexrs_decompile::plan(program, opts, &hooks));
        let plan_secs = t.elapsed().as_secs_f64();
        let renamed = renamed(program, &plan);
        let t = Instant::now();
        let report = dexrs_decompile::export(program, &plan, scratch.path(), opts, &hooks);
        let export_secs = t.elapsed().as_secs_f64();
        assert!(report.errors.is_empty(), "{:?}", report.errors);
        Run {
            report,
            renamed,
            plan_secs,
            export_secs,
        }
    }

    #[test]
    #[ignore = "needs DEXRS_APKS; run by scripts/check.sh --apk"]
    fn apk_smart_naming_with_rename_short() {
        let apks = dexrs_testkit::real_apks();
        assert!(!apks.is_empty(), "DEXRS_APKS names no application");
        let release = !cfg!(debug_assertions);
        let mut failures = Vec::new();
        for path in &apks {
            println!("== {} (release build: {release})", path.display());
            let name = path.file_name().unwrap().to_string_lossy().into_owned();
            let path_str = path.display().to_string();
            common::with_program_at(&path_str, Some(common::embedded()), |program| {
                let configs = [
                    ("smart-naming + --rename-short", Some(&[][..]), true),
                    ("--rename-short", None, true),
                ];
                let mut runs = Vec::new();
                for (label, plugin, rename_short) in configs {
                    let mut opts = common::options(plugin, rename_short);
                    opts.threads = 16;
                    let r = run(program, &opts);
                    let t = r.report.tiers;
                    println!(
                        "{label:32} plan {:6.2}s export {:6.2}s; methods with code {}: tier 1 {}, \
                         tier 2 {}, tier 3 {}, tier 4 {} (tier 1 or 2: {:.3}%); renamed {} \
                         classes, {} fields, {} methods ({} get/set)",
                        r.plan_secs,
                        r.export_secs,
                        t.total(),
                        t.expression,
                        t.statement,
                        t.listing,
                        t.bytecode,
                        100.0 * t.structured() as f64 / t.total().max(1) as f64,
                        r.renamed.0,
                        r.renamed.1,
                        r.renamed.2,
                        r.renamed.3
                    );
                    runs.push(r);
                }
                let (with, without) = (&runs[0], &runs[1]);
                let total = with.report.tiers.total();
                let (w, n) = (
                    with.report.tiers.structured(),
                    without.report.tiers.structured(),
                );
                let allowance = total / 200;
                println!(
                    "{name}: tier 1 or 2 with the plugin {w}, without {n} (allowance {allowance} \
                     = 0.5% of {total})"
                );
                if w + allowance < n {
                    failures.push(format!("{name}: {w} at tier 1 or 2 with, {n} without"));
                }
                // Every method that drops with the plugin, with its reason.
                let tiers = |r: &ExportReport| -> BTreeMap<MethodId, (Tier, String, String)> {
                    r.methods()
                        .filter(|m| m.has_code)
                        .map(|m| (m.method, (m.tier, m.name.clone(), m.reasons.join("; "))))
                        .collect()
                };
                let before = tiers(&without.report);
                let mut dropped = 0;
                for (m, (tier, desc, why)) in tiers(&with.report) {
                    if let Some((old, _, _)) = before.get(&m) {
                        if tier > *old {
                            dropped += 1;
                            println!("  drops {old:?} -> {tier:?}: {desc}: {why}");
                        }
                    }
                }
                let raised = tiers(&with.report)
                    .iter()
                    .filter(|(m, (t, _, _))| before.get(m).is_some_and(|(o, _, _)| t < o))
                    .count();
                println!("{name}: {dropped} methods drop a tier with the plugin, {raised} rise");
            });
        }
        if !failures.is_empty() {
            println!("acceptance not met:\n  {}", failures.join("\n  "));
        }
        assert!(failures.is_empty(), "acceptance not met: {failures:?}");
    }
}
