//! Neutrality and determinism of `dexrs-deobf` (`docs/PLUGINS.md` §7, `docs/DEOBF.md` §13.2,
//! `docs/DECOMPILE.md` §13.7), over every fixture under `fixtures/dex` (the Java, Kotlin,
//! smali, external and deobf sets):
//!
//! - **Not enabled**: with the plugin compiled in (this test links it) but not enabled, the
//!   hooks the binary builds are `Hooks::none()`'s, and every fixture exports byte-identical
//!   to `Hooks::none()` (`.java`, `.java.map` and `report.json` without timings). The
//!   build-with-and-without check of `scripts/check.sh` is the other half
//!   (`--no-default-features`), which a test build cannot run because feature unification
//!   turns the plugin on.
//! - **Enabled**: with `string-decrypt` at `min-sdk` 21 (helper off), every fixture exports
//!   the same on one thread and on sixteen; no cleaned IR fails `verify_with`; the methods at
//!   tier 1 or 2 number at least those without the plugin, every method that drops listed;
//!   and no fold record replaces a plain value (§6.2): the instruction a value fold record
//!   names is never a static read, an instance `String` read, a constant, or a phi or cast of
//!   those alone.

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
    use dexrs_ir::{Fuel, MethodIr, Op};
    use dexrs_model::Program;
    use dexrs_plugin::{FoldKind, HookSet, PluginOptions};

    use super::common;

    /// Every fixture under `fixtures/dex`: DEX files and APKs.
    fn inputs() -> Vec<(String, PathBuf)> {
        dexrs_testkit::fixtures()
            .into_iter()
            .map(|f| (f.name, f.path))
            .collect()
    }

    /// The value fold records of the plan's cleaned methods whose instruction is a plain
    /// value (§6.2): a constant, a static read, an instance `String` read, or a phi or cast
    /// of plain values only. A record's instruction is found by its code unit in the lifted
    /// IR; it is a violation when every value-defining instruction there is plain.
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
                        FoldKind::Branch | FoldKind::Removal | FoldKind::DeIndirection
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
                    let plain = plain_violations(program, plan);
                    assert!(
                        plain.is_empty(),
                        "{}: fold records that replace a plain value: {plain:?}",
                        dex.display()
                    );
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
        let mut inputs_seen = 0usize;
        let (mut with_ok, mut without_ok) = (0u64, 0u64);
        for (name, dex) in inputs() {
            inputs_seen += 1;
            let one = scratch.join(format!("{name}-1"));
            let four = scratch.join(format!("{name}-16"));
            let ra = export_on(1, &dex, Some(&opts), None, &one);
            let rb = export_on(16, &dex, Some(&opts), None, &four);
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
                    "{name}: {k} differs between 1 and 16 threads"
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
            "determinism: {inputs_seen} fixtures, {files} files identical on 1 and 16 threads; tier 1 or 2: {with_ok} with the stage, {without_ok} without; no fold replaces a plain value"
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
