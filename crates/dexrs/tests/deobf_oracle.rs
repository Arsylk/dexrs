//! The deobfuscation oracle of `docs/DEOBF.md` §13.2 and §13.3 with the JVM helper on, on every
//! deobf fixture set and variant (plugin run P4's acceptance: "probes and execution
//! equivalence ... with the JVM helper on and off"; `dexrs-deobf`'s `tests/oracle.rs` runs it
//! off). The helper lives in this crate, so the exports are the `dexrs` binary's, run as users
//! run it (`dexrs export --plugins string-decrypt -P string-decrypt.min-sdk=21 --jdk <java>`,
//! with the platform-matched class set), and the fold records come from a plan made in
//! process with the same program, options and helper; the in-process export must equal the
//! binary's, so the records probed are those of the files checked.
//!
//! - `manifest_rows_hold_with_the_helper`: every manifest row (stage 3, P4 and P5), helper
//!   rows included, in every mode the rows name (`appended-key-cipher` among them), on the
//!   binary's export of every variant.
//! - `appended_key_mode_is_reported`: the assumption mode of `docs/DEOBF.md` §11.2 on the
//!   `appkey` set, whose folds §13.4 reports and does not assert: the fold of the
//!   appended-key decryptor (a record of category `assumption` naming the mode's scheme), the
//!   post-XOR decryptor's discard counted in the report, the probes and the execution of the
//!   recompiled export printed; and, with a cipher the helper does not offer, the one line the
//!   binary prints at the start of the run, and no fold.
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
        .filter(|r| r.required("P5", &r.mode, true))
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
            let removed_new = oracle::units_the_stage_broke(&on, &off);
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

/// The discards of `docs/DEOBF.md` §11.2 the report of an export counts (`would_fold`'s
/// `appended_key_discards`, a number or a count per reason).
fn appended_key_discards(report: &dexrs_testkit::JsonValue) -> u64 {
    let Some(d) = report
        .get("stage")
        .and_then(|s| s.get("would_fold"))
        .and_then(|w| w.get("appended_key_discards"))
    else {
        return 0;
    };
    match d {
        dexrs_testkit::JsonValue::Object(members) => {
            members.iter().filter_map(|(_, v)| v.as_u64()).sum()
        }
        v => v.as_u64().unwrap_or(0),
    }
}

/// The lines of the standard error of the binary's run into `out` that report an unavailable
/// appended-key cipher (`docs/DEOBF.md` §11.2: "reported once, at the start of the run").
fn unavailable_cipher_lines(out: &Path) -> Vec<String> {
    let stderr = std::fs::read_to_string(format!("{}.stderr", out.display())).unwrap_or_default();
    stderr
        .lines()
        .filter(|l| l.contains("appended-key-cipher") && l.contains("unavailable"))
        .map(str::to_owned)
        .collect()
}

#[test]
fn appended_key_mode_is_reported() {
    let Some((tool, framework)) = setup("appended-key mode") else {
        return;
    };
    let scratch = deobf_common::Scratch::new("deobf-appended-key");
    let cache = scratch.join("cache");
    let set = dexrs_testkit::DeobfSet::new("appkey");
    let dex = set.dex(DeobfVariant::Debug);
    let mode = DeobfRowMode::AppendedKeyCipher;
    let (cli, records, skipped) =
        export_both_ways(tool, &framework, &dex, &mode, &scratch.join("on"), &cache);
    let use_java = std::fs::read_to_string(deobf_common::class_file(&cli.dir, "ak.Use")).unwrap();
    println!("appkey in the appended-key-cipher mode:\n{use_java}");
    let discards = appended_key_discards(&cli.report);
    let would = cli
        .report
        .get("stage")
        .and_then(|s| s.get("would_fold"))
        .map(dexrs_testkit::JsonValue::to_json)
        .unwrap_or_default();
    println!("would_fold: {would}");
    let assumption: Vec<&dexrs_testkit::DeobfProbeRecord> =
        records.iter().filter(|r| r.assumption.is_some()).collect();
    println!(
        "§11.2 folds with a probe-able root: {} ({} records covered by execution only)",
        assumption.len(),
        skipped
    );
    for r in &assumption {
        println!(
            "  {} = {} ({})",
            r.id,
            r.value.to_json(),
            r.assumption.as_deref().unwrap_or("")
        );
    }
    // Reported, not asserted (§13.4): the probes of the mode's folds against the decryptors
    // run on the JVM, and execution equivalence of the recompiled export.
    if let (Some(jc), Ok(jar)) = (
        dexrs_testkit::javacheck_or_skip("appended-key probes"),
        dexrs_testkit::android_jar(),
    ) {
        let originals = set
            .compile(jc.jdk(), &scratch.join("originals"))
            .unwrap_or_else(|e| panic!("{e}"));
        let stubs = originals.stubs(DeobfStubs::Aosp);
        let (probe_failures, probed) = oracle::probe_both_locales(
            jc,
            "appkey appended-key-cipher",
            &records,
            &originals.classes,
            &stubs,
        );
        println!(
            "§11.2 (reported only): {probed} probes, {} unequal {probe_failures:?}",
            probe_failures.len()
        );
        let on = oracle::recompile(
            jc,
            oracle::java_units(&cli.dir),
            &jar,
            &originals.classes,
            &scratch.join("on-classes"),
        );
        let methods = deobf_common::exec_input::dex_methods(&dex);
        for locale in DeobfLocale::ALL {
            let r = oracle::exec_side(
                jc,
                "d8-debug appended-key-cipher",
                &set,
                &originals.classes,
                &stubs,
                &methods,
                &on,
                locale,
            );
            let d = oracle::differences(&r);
            println!(
                "§11.2 (reported only) {}: {} differences {:?}",
                locale.name(),
                d.len(),
                d.values().map(|x| x.record.clone()).collect::<Vec<_>>()
            );
        }
    }
    let mut failures = Vec::new();
    let secret = dexrs_testkit::deobf_method_source(&use_java, "secret").unwrap_or("");
    if !secret.contains("return \"appended key secret\";") {
        failures.push(format!(
            "the appended-key decryptor did not fold:\n{secret}"
        ));
    }
    let post = dexrs_testkit::deobf_method_source(&use_java, "postXor").unwrap_or("");
    if !post.contains("return Dec.b(") {
        failures.push(format!("the post-XOR decryptor folded:\n{post}"));
    }
    if discards == 0 {
        failures.push(format!("no §11.2 discard counted: {would}"));
    }
    if !unavailable_cipher_lines(&scratch.join("on").join("cli")).is_empty() {
        failures.push("the default cipher is reported unavailable".to_owned());
    }
    // A cipher the helper does not offer: reported once, at the start, and nothing folds.
    let settings = deobf_common::mode_settings(&mode, DEOBF_MIN_SDK).map(|mut s| {
        s.push("string-decrypt.cipher=NOSUCH/ECB/PKCS5Padding".to_owned());
        s
    });
    let bad_out = scratch.join("no-such-cipher");
    let bad = deobf_common::cli_export(
        &dex,
        &bad_out,
        Some(&framework),
        settings.as_deref(),
        Some(&tool.jdk().java),
        &cache,
    );
    let lines = unavailable_cipher_lines(&bad_out);
    println!("unavailable cipher: {lines:?}");
    if lines.len() != 1 {
        failures.push(format!(
            "an unavailable cipher is reported {} times, not once: {lines:?}",
            lines.len()
        ));
    }
    let bad_use = std::fs::read_to_string(deobf_common::class_file(&bad.dir, "ak.Use")).unwrap();
    if bad_use.contains("\"appended key secret\"") {
        failures.push("a fold with an unavailable cipher".to_owned());
    }
    for f in &failures {
        println!("FAILED {f}");
    }
    assert!(failures.is_empty(), "{} failures", failures.len());
}
