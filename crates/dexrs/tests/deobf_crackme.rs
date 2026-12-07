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
//! Plugin run P5 adds the five rewrites past the jadx golden (`docs/ROADMAP.md`, "P5 also takes
//! five rewrites past the jadx golden"; rewrites 1 and 2 are the stage's, 3 to 5 tidy passes),
//! checked in the same export of `Check`:
//! - no `Class.forName("k2015.a1.Check")` (rewrite 1: an unused `forName` of the method's own
//!   class; counted with comments left out and literals kept);
//! - no `getField(` (rewrite 2: a reflective read of a resolved static field printed as the
//!   field read);
//! - no `% 1` or `% -1` (rewrite 3: `x % 1` is 0) and no mask comparison with a constant
//!   result (rewrite 3: `(x & m) < 0` or `(x & m) >= 0` with a literal `m >= 0`);
//! - no `(Object)` cast (rewrite 5: casts that change nothing);
//! - `Check` at most [`MAX_LINES`] lines, the base's (P4c's gate: 98).
//!
//! The whole of `Check` is printed, for the gate's report.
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

/// The most lines `Check.java` may have with the plugin: P4c's (its gate, at `min-sdk` 21 with
/// the JVM helper), which the five rewrites of plugin run P5 may only lower.
const MAX_LINES: usize = 98;

/// Rewrite 1's call: a `forName` of the calling method's own class.
const FORNAME_SELF: &str = "Class.forName(\"k2015.a1.Check\")";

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

/// The counts of `Check`'s properties in its exported source: those of `docs/DEOBF.md` §13.4,
/// then those of the five rewrites of plugin run P5.
#[derive(Debug, Default)]
struct Properties {
    invokes: usize,
    decoder_calls: usize,
    element_arithmetic: usize,
    big_integers: usize,
    big_decimal_calls: usize,
    /// Rewrite 1: `Class.forName("k2015.a1.Check")`.
    forname_self: usize,
    /// Rewrite 2: `getField(` (and, reported with it, `getDeclaredField(`).
    get_field: usize,
    get_declared_field: usize,
    /// Rewrite 3: a remainder by the literal 1 or -1.
    rem_one: usize,
    /// Rewrite 3: a mask comparison whose result is constant.
    mask_compare: usize,
    /// Rewrite 5: `(Object)` casts.
    object_casts: usize,
}

fn properties(text: &str) -> Properties {
    let with_literals = dexrs_testkit::deobf_strip_comments(text);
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
        forname_self: with_literals.matches(FORNAME_SELF).count(),
        get_field: code.matches("getField(").count(),
        get_declared_field: code.matches("getDeclaredField(").count(),
        rem_one: deobf_common::remainders_by_one(&code),
        mask_compare: deobf_common::constant_mask_comparisons(&code),
        object_casts: code.matches("(Object)").count(),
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
    let lines = check(&on.dir).lines().count();
    println!(
        "{test}: Check.java {lines} lines (without the plugin {})",
        check(&none.dir).lines().count()
    );
    println!(
        "{test}: Check.java with string-decrypt (min-sdk {MIN_SDK}):\n{}",
        check(&on.dir)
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
    // The five rewrites of plugin run P5 (rows 1 and 2 the stage's, 3 to 5 tidy passes).
    let rewrites = [
        (
            after.forname_self,
            "1: Class.forName(\"k2015.a1.Check\") left",
        ),
        (after.get_field, "2: getField( left"),
        (after.rem_one, "3: a remainder by 1 left"),
        (
            after.mask_compare,
            "3: a mask comparison with a constant result left",
        ),
        (after.object_casts, "5: (Object) casts left"),
    ];
    for (n, what) in rewrites {
        if n != 0 {
            failures.push(format!("rewrite {what}: {n}"));
        }
    }
    if lines > MAX_LINES {
        failures.push(format!(
            "Check.java has {lines} lines, more than {MAX_LINES}"
        ));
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
fn the_five_rewrites_are_counted_on_p4c_s_check() {
    // P4c's Check (its gate's export, .orchestration/plugins/reports/P4c/Check.sd-min21.java),
    // the lines that hold what the five rewrites remove.
    let text = "public class Check {\n    public static boolean check(String str) throws ClassNotFoundException {\n        Class.forName(\"k2015.a1.Check\");\n        Field field = MathContext.class.getField((String) \"DECIMAL64\");\n        BigDecimal bigDecimal = (BigDecimal) (Object) BigDecimal.valueOf(0L, 0);\n        if (i % 1 != 0) {\n        }\n        long j3 = x % 1000000L + 124750L;\n        if (((Integer) (Object) Integer.valueOf(str2.hashCode()) & 0xF) < 0) {\n        }\n        String s = \"Class.forName(\\\"k2015.a1.Check\\\") % 1 (Object)\";\n        // Class.forName(\"k2015.a1.Check\") % 1\n        return z;\n    }\n}\n";
    let p = properties(text);
    assert_eq!(p.forname_self, 1, "{p:?}");
    assert_eq!(p.get_field, 1, "{p:?}");
    assert_eq!(p.get_declared_field, 0, "{p:?}");
    assert_eq!(p.rem_one, 1, "{p:?}");
    assert_eq!(p.mask_compare, 1, "{p:?}");
    assert_eq!(p.object_casts, 2, "{p:?}");
}

#[test]
fn remainders_and_masks_count_only_the_constant_forms() {
    let rem = |s: &str| deobf_common::remainders_by_one(&deobf_common::code_only(s));
    assert_eq!(rem("a % 1;"), 1);
    assert_eq!(rem("a % -1L;"), 1);
    assert_eq!(rem("a %= 1;"), 1);
    assert_eq!(rem("a % 0x1;"), 1);
    assert_eq!(
        rem("a % 10; a % 1000000L; a % 1.0; a % 1_0; a % 128; a % 2"),
        0
    );
    assert_eq!(rem("a % 1e3; a % 1.5f; a % b1"), 0);
    let mask = |s: &str| deobf_common::constant_mask_comparisons(&deobf_common::code_only(s));
    assert_eq!(mask("if ((h & 0xF) < 0) {"), 1);
    assert_eq!(mask("if ((h & 15) >= 0) {"), 1);
    assert_eq!(mask("if ((h & 0x7FFFFFFFFFFFFFFFL) < 0) {"), 1);
    // A mask that is negative as Java reads it, a comparison with another value or operator,
    // a variable mask: not constant.
    assert_eq!(mask("if ((h & 0xFFFFFFFF) < 0) {"), 0);
    assert_eq!(mask("if ((h & 0x80000000) >= 0) {"), 0);
    assert_eq!(mask("if ((h & 0xFFFFFFFFFFFFFFFFL) < 0) {"), 0);
    assert_eq!(mask("if ((h & 15) < 1) {"), 0);
    assert_eq!(mask("if ((h & 15) > 0) {"), 0);
    assert_eq!(mask("if ((h & 15) <= 0) {"), 0);
    assert_eq!(mask("if ((h & m) < 0) {"), 0);
    assert_eq!(mask("if ((h & 15) < 0x10) {"), 0);
    assert_eq!(mask("if ((h & 15L) < 0L) {"), 1);
    assert_eq!(mask("if ((h & 15) < 0.0) {"), 0);
    // The `&` is not the operand's top-level operator: a call's argument, under a looser
    // `|`, `^`, `?:` or an assignment; `&&`. None is constant.
    assert_eq!(mask("return Integer.compare(a, b & 1) < 0;"), 0);
    assert_eq!(mask("if (f(b & 1) < 0) {"), 0);
    assert_eq!(mask("if ((a | b & 1) < 0) {"), 0);
    assert_eq!(mask("if ((a ^ b & 1) >= 0) {"), 0);
    assert_eq!(mask("x = (c ? -5 : y & 3) < 0;"), 0);
    assert_eq!(mask("x = (y -= z & 3) < 0;"), 0);
    assert_eq!(mask("x = (p && q & 1) < 0;"), 0);
    // The `&` at the top: after a cast, `return`, tighter operators, nested parentheses, an
    // index or a call on its left.
    assert_eq!(mask("return (h & 1) < 0;"), 1);
    assert_eq!(mask("z = (int) (h & 1) >= 0;"), 1);
    assert_eq!(mask("if ((a + b << 2 & 1) < 0) {"), 1);
    assert_eq!(mask("if ((a * b & 1) < 0 || (g(x, y) & 7) >= 0) {"), 2);
    assert_eq!(mask("if ((arr[i | 1] & 7) < 0) {"), 1);
    assert_eq!(mask("if ((h & k & 0xF) < 0) {"), 1);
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

/// The shared helpers' own tests (`deobf_common/`), run here once instead of in every binary
/// that includes them.
#[cfg(test)]
#[allow(
    clippy::unwrap_used,
    clippy::indexing_slicing,
    reason = "tests fail by panicking on the inputs they chose"
)]
mod deobf_common_tests {
    use std::process::Command;
    use std::time::{Duration, Instant};

    use super::deobf_common::{Scratch, code_only, run_bounded};

    #[test]
    fn a_run_past_its_bound_is_killed_and_reported() {
        let dir = Scratch::new("run-bounded");
        let started = Instant::now();
        let e = run_bounded(
            Command::new("sh").args(["-c", "echo begun; sleep 60"]),
            Duration::from_secs(1),
            &dir.join("slow"),
        )
        .err()
        .unwrap();
        assert!(started.elapsed() < Duration::from_secs(30), "{e}");
        assert!(e.contains("killed after") && e.contains("begun"), "{e}");
        // The logs' directory need not exist yet (cli_export's `<out>/cli`).
        let ran = run_bounded(
            Command::new("sh").args(["-c", "echo out; echo err >&2; exit 3"]),
            Duration::from_secs(60),
            &dir.join("new").join("quick"),
        )
        .unwrap();
        assert_eq!(ran.status.code(), Some(3));
        assert_eq!(
            (ran.stdout.as_str(), ran.stderr.as_str()),
            ("out\n", "err\n")
        );
    }

    #[test]
    fn a_scratch_directory_is_removed_unless_the_test_fails() {
        let kept = std::panic::catch_unwind(|| {
            let dir = Scratch::new("guard-failing");
            std::fs::write(dir.join("f"), "x").unwrap();
            std::panic::panic_any(dir.to_path_buf());
        })
        .err()
        .and_then(|p| p.downcast::<std::path::PathBuf>().ok())
        .unwrap();
        assert!(
            kept.join("f").is_file(),
            "a failing test keeps {}",
            kept.display()
        );
        std::fs::remove_dir_all(&*kept).unwrap();
        let dir = Scratch::new("guard-passing");
        std::fs::write(dir.join("f"), "x").unwrap();
        let path = dir.to_path_buf();
        drop(dir);
        assert!(!path.exists());
    }

    #[test]
    fn code_only_drops_comments_and_literals() {
        let src = "int a = b ^ c; // x ^ y\n/* p ^ q */ s = \"^\" + '^' + \"\\\"^\";\nd ^= 1;";
        let code = code_only(src);
        assert_eq!(code.matches('^').count(), 2, "{code}");
        assert_eq!(code.lines().count(), 3);
    }
}
