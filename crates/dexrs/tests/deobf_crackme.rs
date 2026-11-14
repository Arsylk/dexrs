//! The crackme of `docs/DEOBF.md` §13.4: `AliCrackme_1.apk` (`DEXRS_DEOBF_SAMPLES`,
//! `docs/TESTING.md`), checked by properties of the exported `k2015.a1.Check`, which require
//! the JVM helper: its class and member names are decoded through `BigInteger` (§3.4), and its
//! decoders `access$_T11306` and `access$_T15566` take `System.out` or `System.err` as an
//! argument they ignore. Env-gated and `#[ignore]` like the other sample tests
//! (`scripts/check.sh --apk`).
//!
//! The run's `min-sdk` is the one this test states (decision D1 of plugin run P4c, §13.4): the
//! APK's `minSdkVersion` when its manifest declares one. `AliCrackme_1.apk`'s manifest has no
//! `<uses-sdk>` (`aapt dump xmltree AliCrackme_1.apk AndroidManifest.xml`, build-tools 37.0.0),
//! so Android would take 1, at which every §3.6 row and §3.2 group is on its fallback (no AOSP
//! tag below API 4 exists) and the properties cannot hold by construction; the test states 21,
//! as the sample tests of §13.1 do and as a user who knows the devices sets it (§14). It also
//! exports at `min-sdk` 1 and reports the counts there, asserting nothing on them.
//!
//! With a JDK, the export of `dexrs export --plugins string-decrypt -P string-decrypt.min-sdk=21
//! --jdk <java>` must have, in `Check` (comments and the contents of literals excluded):
//! - no `.invoke(`;
//! - no call of either decoder, and no key-table arithmetic outside the decoders: no
//!   compound assignment of one array element from another (`arr[5] -= arr[6];`) and no
//!   `new BigInteger(` over a key table;
//! - the `BigDecimal` chain called directly (`BigDecimal.valueOf(` present);
//! - the unit recompiles under `docs/DECOMPILE.md` §13.2 (javac against `android.jar` and the
//!   other recompiled units, which rounds remove when javac rejects them).
//!
//! Without a JDK it reports how many `.invoke(` calls and decoder calls are left and asserts
//! nothing else.

#![cfg(feature = "string-decrypt")]
#![allow(
    clippy::print_stdout,
    clippy::print_stderr,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    reason = "test output and failures are the test's"
)]

mod deobf_common;

use std::path::Path;

use deobf_common::oracle;

/// The `min-sdk` the test states (decision D1, §13.4): the manifest declares no
/// `minSdkVersion`, and 21 is what the sample tests of §13.1 run at.
const MIN_SDK: u32 = 21;

/// Android's default when a manifest declares no `minSdkVersion`: the counts there are
/// reported only (§13.4).
const DEFAULT_MIN_SDK: u32 = 1;

/// The decoders of `Check`.
const DECODERS: [&str; 2] = ["access$_T11306", "access$_T15566"];

/// `code` without the bodies of the methods named in [`DECODERS`] (from the header line at
/// the member indentation to the next line that is exactly `    }`).
fn without_decoders(code: &str) -> String {
    let mut out = String::new();
    let mut skipping = false;
    for line in code.lines() {
        if skipping {
            if line == "    }" {
                skipping = false;
            }
            continue;
        }
        let header = line.starts_with("    ")
            && !line.starts_with("     ")
            && line.trim_end().ends_with('{')
            && DECODERS.iter().any(|d| line.contains(&format!(" {d}(")));
        if header {
            skipping = true;
            continue;
        }
        out.push_str(line);
        out.push('\n');
    }
    out
}

/// The counts of `Check`'s properties in its exported source.
#[derive(Debug, Default)]
struct Properties {
    invokes: usize,
    decoder_calls: usize,
    element_arithmetic: usize,
    big_integers: usize,
    big_decimal_calls: usize,
}

fn properties(text: &str) -> Properties {
    let code = deobf_common::code_only(text);
    let outside = without_decoders(&code);
    let element_arithmetic = outside
        .lines()
        .filter(|l| {
            let t = l.trim();
            let element = |s: &str| {
                let s = s.trim().trim_end_matches(';');
                s.ends_with(']') && s.contains('[') && !s.contains(' ') && !s.starts_with("new")
            };
            ["-=", "+=", "^=", "*=", "|=", "&="]
                .iter()
                .filter_map(|op| t.split_once(&format!(" {op} ")))
                .any(|(lhs, rhs)| element(lhs) && element(rhs))
        })
        .count();
    Properties {
        invokes: code.matches(".invoke(").count(),
        decoder_calls: DECODERS
            .iter()
            .map(|d| outside.matches(&format!("{d}(")).count())
            .sum(),
        element_arithmetic,
        big_integers: outside.matches("new BigInteger(").count(),
        big_decimal_calls: outside.matches("BigDecimal.valueOf(").count(),
    }
}

/// Recompiles the export in `dir` and returns whether the unit of `Check` compiled.
fn recompiles(dir: &Path, out: &Path) -> Option<bool> {
    let jc = dexrs_testkit::javacheck_or_skip("apk_deobf_crackme recompilation")?;
    let jar = match dexrs_testkit::android_jar() {
        Ok(j) => j,
        Err(e) => {
            println!("apk_deobf_crackme: no recompilation: {e}");
            return None;
        }
    };
    // The originals are not available as class files: the final round compiles against
    // android.jar alone (an empty directory stands for them).
    let none = out.join("none");
    std::fs::create_dir_all(&none).unwrap();
    let r = oracle::recompile(
        jc,
        oracle::java_units(dir),
        &jar,
        &none,
        &out.join("classes"),
    );
    println!(
        "apk_deobf_crackme: {} units removed by javac: {:?}",
        r.removed.len(),
        r.removed
    );
    Some(!r.removed.iter().any(|u| u == "k2015.a1.Check"))
}

#[test]
#[ignore = "reads DEXRS_DEOBF_SAMPLES; run by scripts/check.sh --apk"]
fn apk_deobf_crackme() {
    let test = "apk_deobf_crackme";
    let Some(dir) = deobf_common::samples(test) else {
        return;
    };
    let apk = dir.join("AliCrackme_1.apk");
    if !apk.is_file() {
        eprintln!("skipping {test}: {} is missing", apk.display());
        return;
    }
    let tool = dexrs_testkit::jdkhelper().ok();
    let out = deobf_common::Scratch::new(test);
    let settings = vec![format!("string-decrypt.min-sdk={MIN_SDK}")];
    let java = tool.map(|t| t.jdk().java.clone());
    let none = deobf_common::cli_export(
        &apk,
        &out.join("none"),
        None,
        None,
        None,
        &out.join("cache"),
    );
    let on = deobf_common::cli_export(
        &apk,
        &out.join("on"),
        None,
        Some(&settings),
        java.as_deref(),
        &out.join("cache"),
    );
    let default_settings = vec![format!("string-decrypt.min-sdk={DEFAULT_MIN_SDK}")];
    let at_default = deobf_common::cli_export(
        &apk,
        &out.join("default"),
        None,
        Some(&default_settings),
        java.as_deref(),
        &out.join("cache"),
    );
    let check = |dir: &Path| {
        std::fs::read_to_string(deobf_common::class_file(dir, "k2015.a1.Check")).unwrap()
    };
    let before = properties(&check(&none.dir));
    let after = properties(&check(&on.dir));
    let default = properties(&check(&at_default.dir));
    println!(
        "{test}: min-sdk {MIN_SDK} as the test states (no <uses-sdk> in the manifest); helper {}",
        on.helper()
    );
    println!("{test}: without the plugin {before:?}");
    println!("{test}: with string-decrypt {after:?}");
    println!(
        "{test}: with string-decrypt at min-sdk {DEFAULT_MIN_SDK} (Android's default, reported only) {default:?}"
    );
    println!(
        "{test}: Check.java {} lines (without the plugin {})",
        check(&on.dir).lines().count(),
        check(&none.dir).lines().count()
    );
    if let Some(stage) = on.report.get("stage") {
        for k in ["outcomes", "folds", "refusals"] {
            println!(
                "{test}: {k} {}",
                stage
                    .get(k)
                    .map(dexrs_testkit::JsonValue::to_json)
                    .unwrap_or_default()
            );
        }
    }
    if tool.is_none() {
        println!(
            "{test}: no JDK: {} .invoke( calls and {} decoder calls left; nothing else is asserted (docs/DEOBF.md §13.4)",
            after.invokes, after.decoder_calls
        );
        return;
    }
    assert!(
        on.has_helper(),
        "{test}: the run had no helper: {}",
        on.helper()
    );
    let mut failures = Vec::new();
    if after.invokes != 0 {
        failures.push(format!("{} .invoke( calls left in Check", after.invokes));
    }
    if after.decoder_calls != 0 {
        failures.push(format!(
            "{} decoder calls left in Check",
            after.decoder_calls
        ));
    }
    if after.element_arithmetic != 0 || after.big_integers != 0 {
        failures.push(format!(
            "key-table arithmetic left in Check: {} element compound assignments, {} new BigInteger(",
            after.element_arithmetic, after.big_integers
        ));
    }
    if after.big_decimal_calls == 0 {
        failures.push(
            "the BigDecimal chain is not called directly (no BigDecimal.valueOf()".to_owned(),
        );
    }
    match recompiles(&on.dir, &out.join("javac")) {
        Some(true) => println!("{test}: the unit of Check recompiles"),
        Some(false) => failures.push("the unit of Check does not recompile".to_owned()),
        None => println!("{test}: recompilation skipped"),
    }
    for f in &failures {
        println!("FAILED {f}");
    }
    assert!(failures.is_empty(), "{} failures", failures.len());
}

#[test]
fn check_properties_are_counted_outside_the_decoders() {
    let text = "public class Check {\n    private static String access$_T11306(Object obj, String str) {\n        arr[1] -= arr[2];\n        return m.invoke(str);\n    }\n\n    public static boolean check(String str) throws Throwable {\n        arr[5] -= arr[6];\n        String s = access$_T11306(System.out, \"x\");\n        BigInteger b = new BigInteger(arr);\n        BigDecimal d = BigDecimal.valueOf(0L, 0);\n        return m.invoke(s) != null;\n    }\n}\n";
    let p = properties(text);
    assert_eq!(p.invokes, 2, "{p:?}");
    assert_eq!(p.decoder_calls, 1, "{p:?}");
    assert_eq!(p.element_arithmetic, 1, "{p:?}");
    assert_eq!(p.big_integers, 1, "{p:?}");
    assert_eq!(p.big_decimal_calls, 1, "{p:?}");
}
