//! The deobfuscation oracle of `docs/DEOBF.md` §13.2 and §13.3 with the JVM helper on, on every
//! deobf fixture set and variant (plugin run P4's acceptance: "probes and execution
//! equivalence ... with the JVM helper on and off"; `dexrs-deobf`'s `tests/oracle.rs` runs it
//! off). The helper lives in this crate, so the exports are the `dexrs` binary's, run as users
//! run it (`dexrs export --plugins string-decrypt -P string-decrypt.min-sdk=21 --jdk <java>`,
//! with the platform-matched class set), and the fold records come from a plan made in
//! process with the same program, options and helper; the in-process export must equal the
//! binary's, so the records probed are those of the files checked.
//!
//! - `manifest_rows_hold_with_the_helper`: every manifest row of stage 3 or P4, helper rows
//!   included, in every mode such rows name, on the binary's export of every variant.
//! - `probes_and_execution_equivalence_with_the_helper`: probes of every fold record under
//!   both locales, and execution equivalence of the recompiled export against the originals,
//!   judged against the export without the plugin; the trust set with `trust-statics` on (the
//!   deliberate violation must show its pinned wrong fold, `tp.Tamper.installed()` returning
//!   1234 recompiled against 5678, and nothing else may differ, in `Tamper` either) and off
//!   (no difference).
//!
//! Without a JDK 17 or newer, `android.jar` or the platform class set the tests say why and
//! pass (`docs/TESTING.md`).

#![cfg(feature = "string-decrypt")]
#![allow(
    clippy::print_stdout,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::too_many_lines,
    reason = "test output and failures are the test's"
)]

mod deobf_common;

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::time::Instant;

use deobf_common::{CliExport, oracle};
use dexrs_testkit::{
    DEOBF_MIN_SDK, DeobfLocale, DeobfManifestRow, DeobfRowMode, DeobfStubs, DeobfVariant,
    JdkHelperBuild,
};

/// What every test of this file needs: the helper's build (its JDK is the one the binary is
/// given) and the platform-matched class set; `None` with the reason printed.
fn setup(test: &str) -> Option<(&'static JdkHelperBuild, PathBuf)> {
    let tool = dexrs_testkit::jdkhelper_or_skip(test)?;
    let framework = dexrs_testkit::platform_class_set_or_skip(test)?;
    Some((tool, framework.to_path_buf()))
}

/// Every deobf set with every variant whose DEX file exists.
fn variants() -> Vec<(dexrs_testkit::DeobfSet, DeobfVariant, PathBuf)> {
    let mut out = Vec::new();
    for set in dexrs_testkit::deobf_sets() {
        for v in DeobfVariant::ALL {
            let dex = set.dex(v);
            if dex.is_file() {
                out.push((set.clone(), v, dex));
            }
        }
    }
    out
}

/// Exports `dex` with the binary in `mode` (with the helper) into `out`, and checks that the
/// in-process plan's export is the same and that the stage reports no defect. Returns the
/// binary's export and the plan's probe records.
fn export_both_ways(
    tool: &JdkHelperBuild,
    framework: &Path,
    dex: &Path,
    mode: &DeobfRowMode,
    out: &Path,
    cache: &Path,
) -> (CliExport, Vec<dexrs_testkit::DeobfProbeRecord>, usize) {
    let settings = deobf_common::mode_settings(mode, DEOBF_MIN_SDK);
    let java = tool.jdk().java.clone();
    let cli = deobf_common::cli_export(
        dex,
        &out.join("cli"),
        Some(framework),
        settings.as_deref(),
        Some(&java),
        cache,
    );
    let Some(settings) = settings else {
        return (cli, Vec::new(), 0);
    };
    assert!(
        cli.has_helper(),
        "{}: the binary ran without the JVM helper: {}",
        dex.display(),
        cli.helper()
    );
    let defects = deobf_common::stage_defects(&cli.report);
    assert!(defects.is_empty(), "{}: {defects:?}", dex.display());
    let plugins = deobf_common::resolve(&settings);
    let helper = deobf_common::helper(tool, &plugins);
    let lib_dir = out.join("lib");
    let (records, skipped) = deobf_common::with_plan(
        dex,
        Some(framework),
        &plugins,
        Some(&helper),
        |program, plan, opts, hooks| {
            let _ = std::fs::remove_dir_all(&lib_dir);
            std::fs::create_dir_all(&lib_dir).unwrap();
            let report = dexrs_decompile::export(program, plan, &lib_dir, opts, hooks);
            assert!(report.errors.is_empty(), "{:?}", report.errors);
            deobf_common::probe_records(program, plan)
        },
    );
    let (a, b) = (
        deobf_common::java_texts(&cli.dir),
        deobf_common::java_texts(&lib_dir),
    );
    let differ: Vec<&String> = a
        .keys()
        .chain(b.keys())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .filter(|k| a.get(*k) != b.get(*k))
        .collect();
    assert!(
        differ.is_empty(),
        "{} ({mode}): the in-process export differs from the binary's in {differ:?}",
        dex.display()
    );
    (cli, records, skipped)
}

#[test]
fn manifest_rows_hold_with_the_helper() {
    let Some((tool, framework)) = setup("deobf manifest with the helper") else {
        return;
    };
    let rows = dexrs_testkit::deobf_manifest().unwrap();
    let required: Vec<&DeobfManifestRow> = rows
        .iter()
        .filter(|r| r.required("P4", &r.mode, true))
        .collect();
    let scratch = deobf_common::Scratch::new("deobf-manifest-helper");
    let cache = scratch.join("cache");
    let modes: BTreeSet<String> = required.iter().map(|r| r.mode.to_string()).collect();
    let mut held = 0usize;
    let mut failures = Vec::new();
    let mut vacuous = Vec::new();
    for mode_text in &modes {
        let mode_rows: Vec<&&DeobfManifestRow> = required
            .iter()
            .filter(|r| &r.mode.to_string() == mode_text)
            .collect();
        let mode = mode_rows[0].mode.clone();
        let settings = deobf_common::mode_settings(&mode, DEOBF_MIN_SDK);
        for (set, variant, dex) in variants() {
            if !mode_rows.iter().any(|r| r.set == set.name()) {
                continue;
            }
            let out = scratch.join(format!("{mode}-{}{}", set.name(), variant.suffix()));
            let cli = deobf_common::cli_export(
                &dex,
                &out,
                Some(&framework),
                settings.as_deref(),
                Some(&tool.jdk().java),
                &cache,
            );
            if settings.is_some() {
                assert!(cli.has_helper(), "{}: {}", dex.display(), cli.helper());
            }
            for row in mode_rows.iter().filter(|r| r.set == set.name()) {
                let path = deobf_common::class_file(&out, &row.class);
                let text = std::fs::read_to_string(&path)
                    .unwrap_or_else(|e| panic!("{}: {e}", path.display()));
                match row.holds(&text) {
                    Ok(true) => held += 1,
                    Ok(false) if variant == DeobfVariant::R8 && row.r8_folded.is_some() => {
                        vacuous.push(format!("{} {}", row.id, variant.name()));
                    }
                    Ok(false) => {
                        let method = row
                            .method
                            .as_deref()
                            .and_then(|m| dexrs_testkit::deobf_method_source(&text, m))
                            .unwrap_or(&text);
                        failures.push(format!(
                            "{} ({mode}, {}): {} {} {:?}\n{method}",
                            row.id,
                            variant.name(),
                            row.kind.name(),
                            row.text,
                            row.method
                        ));
                    }
                    Err(e) => {
                        failures.push(format!("{} ({mode}, {}): {e}", row.id, variant.name()));
                    }
                }
            }
        }
    }
    let helper_rows: Vec<&str> = required
        .iter()
        .filter(|r| r.helper)
        .map(|r| r.id.as_str())
        .collect();
    println!(
        "manifest with the helper: {held} row checks held ({} rows, helper rows {helper_rows:?}); R8-folded rows not holding in r8: {vacuous:?}",
        required.len()
    );
    for f in &failures {
        println!("FAILED {f}");
    }
    assert!(
        failures.is_empty(),
        "{} manifest checks failed",
        failures.len()
    );
}

#[test]
fn probes_and_execution_equivalence_with_the_helper() {
    let Some((tool, framework)) = setup("deobf oracle with the helper") else {
        return;
    };
    let Some(jc) = dexrs_testkit::javacheck_or_skip("deobf oracle with the helper") else {
        return;
    };
    let jar = match dexrs_testkit::android_jar() {
        Ok(j) => j,
        Err(e) => {
            println!("skipped: {e}");
            return;
        }
    };
    let scratch = deobf_common::Scratch::new("deobf-oracle-helper");
    let cache = scratch.join("cache");
    let started = Instant::now();
    let mut failures: Vec<String> = Vec::new();
    let mut defects: Vec<String> = Vec::new();
    let mut violations: Vec<String> = Vec::new();
    let mut probed_total = 0u64;
    let mut skipped_total = 0usize;
    let mut compiled: BTreeMap<String, dexrs_testkit::DeobfCompiled> = BTreeMap::new();
    let strict = DeobfRowMode::Option {
        name: "trust-statics".into(),
        value: "false".into(),
    };
    for (set, variant, dex) in variants() {
        let originals = compiled
            .entry(set.name().to_owned())
            .or_insert_with(|| {
                set.compile(jc.jdk(), &scratch.join("originals").join(set.name()))
                    .unwrap_or_else(|e| panic!("{e}"))
            })
            .clone();
        let stubs = originals.stubs(DeobfStubs::Aosp);
        let dir = scratch.join(format!("{}{}", set.name(), variant.suffix()));
        let methods = deobf_common::exec_input::dex_methods(&dex);
        // The plugin off, the baseline of Phase 3's own differences.
        let (off_export, ..) = export_both_ways(
            tool,
            &framework,
            &dex,
            &DeobfRowMode::Disabled,
            &dir.join("off"),
            &cache,
        );
        let off = oracle::recompile(
            jc,
            oracle::java_units(&off_export.dir),
            &jar,
            &originals.classes,
            &dir.join("off-classes"),
        );
        let mut modes = vec![("on", DeobfRowMode::Default, set.expected_violations())];
        if set.name() == "trust" {
            modes.push(("strict", strict.clone(), Vec::new()));
        }
        for (side, mode, expected) in modes {
            let label = format!("{} {} {side} (helper)", set.name(), variant.name());
            let (on_export, records, skipped) =
                export_both_ways(tool, &framework, &dex, &mode, &dir.join(side), &cache);
            skipped_total += skipped;
            let (probe_failures, probed) =
                oracle::probe_both_locales(jc, &label, &records, &originals.classes, &stubs);
            failures.extend(probe_failures);
            probed_total += probed;
            let on = oracle::recompile(
                jc,
                oracle::java_units(&on_export.dir),
                &jar,
                &originals.classes,
                &dir.join(format!("{side}-classes")),
            );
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
            for locale in DeobfLocale::ALL {
                let run = |r: &oracle::Recompiled, s: &str| {
                    oracle::exec_side(
                        jc,
                        &format!("{} {s} helper", variant.name()),
                        &set,
                        &originals.classes,
                        &stubs,
                        &methods,
                        r,
                        locale,
                    )
                };
                let (ron, roff) = (run(&on, side), run(&off, "off"));
                let at = format!("{label} {}", locale.name());
                let verdict = oracle::judge(&at, &ron, &roff, &expected);
                failures.extend(verdict.failures);
                violations.extend(verdict.violations);
                for d in verdict.defects {
                    if !defects.contains(&d) {
                        defects.push(d);
                    }
                }
                let (executed, callable) = oracle::coverage(&ron);
                println!(
                    "{at}: {} calls, {} executed, {} differences, coverage {executed}/{callable}",
                    oracle::num(&ron, &["totals", "calls"]),
                    oracle::num(&ron, &["totals", "executed"]),
                    oracle::differences(&ron).len(),
                );
            }
        }
    }
    println!(
        "oracle with the helper: {probed_total} probes run ({skipped_total} records covered by execution equivalence only), {:.1} s",
        started.elapsed().as_secs_f64()
    );
    for v in &violations {
        println!("TRUST VIOLATION (expected, docs/DEOBF.md §13.1): {v}");
    }
    for d in &defects {
        println!("PHASE 3 DEFECT (also without the plugin): {d}");
    }
    for f in &failures {
        println!("FAILED {f}");
    }
    assert!(failures.is_empty(), "{} oracle failures", failures.len());
}
