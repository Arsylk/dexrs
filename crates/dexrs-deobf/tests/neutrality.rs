//! Neutrality and determinism of `dexrs-deobf` (`docs/PLUGINS.md` §7, `docs/DEOBF.md` §13.2):
//!
//! - **Not enabled**: with the plugin compiled in (this test links it) but not enabled, the
//!   hooks the binary builds are `Hooks::none()`'s, and every Java fixture and deobf fixture
//!   exports byte-identical to `Hooks::none()` (`.java`, `.java.map` and `report.json`
//!   without timings). The build-with-and-without check of `scripts/check.sh` is the other
//!   half (`--no-default-features`), which a test build cannot run because feature
//!   unification turns the plugin on.
//! - **Enabled**: with `string-decrypt` at `min-sdk` 21 (helper off), every deobf fixture and
//!   every Java fixture exports the same on one thread and on four (`docs/DECOMPILE.md`
//!   §13.7); no cleaned IR fails `verify_with`; and on the Java fixtures the methods at tier 1
//!   or 2 number at least those without the plugin, every method that drops listed.

mod common;

#[allow(
    clippy::print_stdout,
    clippy::unwrap_used,
    clippy::panic,
    clippy::indexing_slicing,
    reason = "test output and failures are the test's"
)]
mod tests {
    use std::path::PathBuf;

    use dexrs_ast::Tier;
    use dexrs_decompile::{ExportReport, Hooks};
    use dexrs_plugin::{HookSet, PluginOptions};

    use super::common;

    /// Every Java fixture DEX file and every deobf fixture.
    fn inputs() -> Vec<(String, PathBuf)> {
        let mut out: Vec<(String, PathBuf)> = dexrs_testkit::fixtures()
            .into_iter()
            .filter(|f| {
                f.name.starts_with("java-") && f.path.extension().is_some_and(|e| e == "dex")
            })
            .map(|f| (f.name, f.path))
            .collect();
        for (set, v, dex) in common::variants() {
            out.push((format!("deobf-{}{}", set.name(), v.suffix()), dex));
        }
        out
    }

    /// Exports `dex` on a pool of `threads` threads.
    fn export_on(
        threads: usize,
        dex: &std::path::Path,
        plugins: Option<&PluginOptions>,
        hooks: Option<&Hooks<'static>>,
        out: &std::path::Path,
    ) -> ExportReport {
        let pool = rayon::ThreadPoolBuilder::new()
            .num_threads(threads)
            .build()
            .unwrap();
        pool.install(|| {
            common::with_plan(dex, plugins, |program, plan, opts, h| {
                let hooks = hooks.unwrap_or(h);
                let _ = std::fs::remove_dir_all(out);
                std::fs::create_dir_all(out).unwrap();
                let r = dexrs_decompile::export(program, plan, out, opts, hooks);
                assert!(r.errors.is_empty(), "{}: {:?}", dex.display(), r.errors);
                let defects = common::stage_defects(&r);
                assert!(defects.is_empty(), "{}: {defects:?}", dex.display());
                if let Some(run) = dexrs_decompile::StageRun::of(plan) {
                    let s = program.symbols();
                    let bad: Vec<String> = run
                        .verify_failures()
                        .map(|(m, e)| format!("{}: {e}", s.method_descriptor(m)))
                        .collect();
                    assert!(bad.is_empty(), "{}: {bad:?}", dex.display());
                }
                r
            })
            .unwrap()
        })
    }

    #[test]
    fn not_enabled_the_plugin_changes_no_export() {
        if common::class_set().is_none() {
            return;
        }
        let off = PluginOptions::resolve(&[&dexrs_deobf::PLUGIN], &[], &[]).unwrap();
        let hooks = HookSet::collect(&[&dexrs_deobf::PLUGIN], &off).unwrap();
        assert!(hooks.stage.is_none() && hooks.plugins.is_empty() && hooks.passes.is_empty());
        let scratch = common::scratch("neutral");
        let mut files = 0usize;
        for (name, dex) in inputs() {
            let a = export_on(4, &dex, None, None, &scratch.join(format!("{name}-none")));
            let b = export_on(
                4,
                &dex,
                None,
                Some(&hooks),
                &scratch.join(format!("{name}-off")),
            );
            let (fa, fb) = (
                common::all_files(&scratch.join(format!("{name}-none"))),
                common::all_files(&scratch.join(format!("{name}-off"))),
            );
            assert_eq!(
                fa.keys().collect::<Vec<_>>(),
                fb.keys().collect::<Vec<_>>(),
                "{name}"
            );
            for (k, v) in &fa {
                assert!(fb.get(k) == Some(v), "{name}: {k} differs");
            }
            assert_eq!(a.tiers, b.tiers, "{name}");
            files += fa.len();
        }
        println!("neutral: {files} files identical with the plugin compiled in and not enabled");
    }

    #[test]
    fn enabled_the_stage_is_deterministic_and_keeps_the_tiers() {
        if common::class_set().is_none() {
            return;
        }
        let opts = common::stage_options(&[]);
        let scratch = common::scratch("determinism");
        let mut drops: Vec<String> = Vec::new();
        let mut files = 0usize;
        let (mut with_ok, mut without_ok) = (0u64, 0u64);
        for (name, dex) in inputs() {
            let one = scratch.join(format!("{name}-1"));
            let four = scratch.join(format!("{name}-4"));
            let ra = export_on(1, &dex, Some(&opts), None, &one);
            let rb = export_on(4, &dex, Some(&opts), None, &four);
            assert_eq!(ra.tiers, rb.tiers, "{name}");
            let (fa, fb) = (common::all_files(&one), common::all_files(&four));
            assert_eq!(
                fa.keys().collect::<Vec<_>>(),
                fb.keys().collect::<Vec<_>>(),
                "{name}"
            );
            for (k, v) in &fa {
                assert!(
                    fb.get(k) == Some(v),
                    "{name}: {k} differs between 1 and 4 threads"
                );
            }
            files += fa.len();
            assert!(ra.stage.is_some(), "{name}: the stage ran");
            // The tiers against the export without the plugin.
            let plain = export_on(4, &dex, None, None, &scratch.join(format!("{name}-plain")));
            let ok = |r: &ExportReport| r.tiers.expression + r.tiers.statement;
            with_ok += ok(&ra);
            without_ok += ok(&plain);
            for m in plain.methods() {
                let on = ra.methods().find(|x| x.method == m.method);
                if let Some(on) = on {
                    if m.tier <= Tier::Statement && on.tier > Tier::Statement {
                        drops.push(format!(
                            "{name}: {} {:?} -> {:?}: {:?}",
                            m.name, m.tier, on.tier, on.reasons
                        ));
                    }
                }
            }
            let _ = std::fs::remove_dir_all(&one);
            let _ = std::fs::remove_dir_all(&four);
            let _ = std::fs::remove_dir_all(scratch.join(format!("{name}-plain")));
        }
        println!(
            "determinism: {files} files identical on 1 and 4 threads; tier 1 or 2: {with_ok} with the stage, {without_ok} without"
        );
        for d in &drops {
            println!("DROP {d}");
        }
        assert!(
            drops.is_empty(),
            "{} methods drop below tier 2 with the stage",
            drops.len()
        );
        assert!(with_ok >= without_ok);
    }
}
