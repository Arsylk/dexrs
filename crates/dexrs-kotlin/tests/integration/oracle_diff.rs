//! The Phase 2 acceptance test of `docs/ROADMAP.md`: for every fixture, the decoded
//! Kotlin metadata of every class equals the JSON oracle
//! `fixtures/ref/<fixture>.kotlin-metadata.json` that `tools/kmdump` writes with
//! kotlin-metadata-jvm 2.4.21.
//!
//! The comparison is structural: object members by name, arrays element by element,
//! strings unit by unit. Every difference is reported with its path. An oracle entry
//! that records an error (both `readStrict` and `readLenient` failed) only requires
//! dex-rs to fail too, since the messages differ. Every fixture must have its oracle
//! file: a missing one fails the test with its name and how to regenerate it, so a
//! regeneration that fails partway cannot turn the acceptance test into a silent pass.

// Tests assert on fixtures they read themselves; unwrap and panic are the intended failure
// mode here, and the counts are printed on purpose so `--nocapture` shows them.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::print_stdout,
    clippy::print_stderr
)]

use super::common;

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Instant;

use common::json::{Json, parse};

/// Compares `actual` with `expected`, appending a line per difference to `out`.
fn compare(path: &str, expected: &Json, actual: &Json, out: &mut Vec<String>) {
    match (expected, actual) {
        (Json::Object(e), Json::Object(a)) => {
            if e.iter().any(|(k, _)| k == "error") {
                if a.iter().all(|(k, _)| k != "error") {
                    out.push(format!(
                        "{path}: kotlin-metadata-jvm failed ({}), dex-rs decoded it",
                        expected.get("error").map_or_else(String::new, Json::brief)
                    ));
                }
                return;
            }
            if a.iter().any(|(k, _)| k == "error") {
                out.push(format!(
                    "{path}: dex-rs failed ({}), kotlin-metadata-jvm decoded it",
                    actual.get("error").map_or_else(String::new, Json::brief)
                ));
                return;
            }
            for (k, ev) in e {
                match actual.get(k) {
                    Some(av) => compare(&format!("{path}.{k}"), ev, av, out),
                    None => out.push(format!("{path}: dex-rs has no member {k}")),
                }
            }
            for (k, _) in a {
                if expected.get(k).is_none() {
                    out.push(format!("{path}: dex-rs has an extra member {k}"));
                }
            }
        }
        (Json::Array(e), Json::Array(a)) => {
            if e.len() != a.len() {
                out.push(format!(
                    "{path}: {} elements expected, {} found: {} vs {}",
                    e.len(),
                    a.len(),
                    expected.brief(),
                    actual.brief()
                ));
                return;
            }
            for (i, (ev, av)) in e.iter().zip(a).enumerate() {
                compare(&format!("{path}[{i}]"), ev, av, out);
            }
        }
        _ => {
            if expected != actual {
                out.push(format!(
                    "{path}: expected {}, dex-rs {}",
                    expected.brief(),
                    actual.brief()
                ));
            }
        }
    }
}

/// Fails when a fixture has no oracle file, naming the files.
fn require_references(missing: &[String], compared: usize) {
    assert!(
        missing.is_empty(),
        "{} of {} fixtures have no oracle under fixtures/ref ({}); regenerate them with \
         tools/kmdump/regen-fixtures.sh",
        missing.len(),
        missing.len() + compared,
        missing.join(", ")
    );
}

#[test]
#[should_panic(
    expected = "1 of 76 fixtures have no oracle under fixtures/ref (kotlin-x.kotlin-metadata.json)"
)]
fn a_missing_oracle_fails_the_comparison() {
    require_references(&["kotlin-x.kotlin-metadata.json".to_owned()], 75);
}

#[test]
fn decoded_metadata_equals_the_kotlin_metadata_jvm_oracle() {
    let mut differences = Vec::new();
    let mut text_differences = Vec::new();
    let mut compared = 0;
    let mut classes = 0;
    let mut kotlin_classes = 0;
    let mut missing = Vec::new();
    for fixture in dexrs_testkit::require_fixtures() {
        let Some(reference) = dexrs_testkit::find_ref(&fixture.name, ".kotlin-metadata.json")
        else {
            missing.push(format!("{}.kotlin-metadata.json", fixture.name));
            continue;
        };
        let text = dexrs_testkit::read_ref(&reference);
        let expected = parse(&text).unwrap_or_else(|e| panic!("{}: {e}", reference.display()));
        let actual = common::kmjson::dump(&fixture.path);
        // The text too, which pins the writer the real-application test compares with.
        if let Some(diff) =
            common::first_difference(&String::from_utf8_lossy(&text), &actual.write())
        {
            text_differences.push(format!("{}: {diff}", fixture.name));
        }
        let n = match &expected {
            Json::Object(m) => m.len(),
            _ => panic!("{}: not an object", reference.display()),
        };
        classes += n;
        if fixture.name.starts_with("kotlin-") {
            kotlin_classes += n;
        }
        let mut out = Vec::new();
        compare(&fixture.name, &expected, &actual, &mut out);
        differences.extend(out);
        compared += 1;
    }
    require_references(&missing, compared);
    println!(
        "compared {compared} fixtures, {classes} classes with Kotlin metadata \
         ({kotlin_classes} in the Kotlin sets)"
    );
    let shown: Vec<&String> = differences.iter().take(50).collect();
    assert!(
        differences.is_empty(),
        "{} differences, the first ones:\n{}",
        differences.len(),
        shown
            .iter()
            .map(|s| s.as_str())
            .collect::<Vec<_>>()
            .join("\n")
    );
    // Every Kotlin fixture class carries metadata, and the oracle saw all of them.
    assert!(
        kotlin_classes >= 210,
        "classes of the Kotlin sets in the oracle: {kotlin_classes}"
    );
    assert!(
        text_differences.is_empty(),
        "{}",
        text_differences.join("\n")
    );
}

/// The classpath of `tools/kmdump`: `KMDUMP_CP`, or the four jars of its README in
/// `JADX_LIB` (default: the jadx installation on this machine).
fn kmdump_classpath() -> String {
    if let Ok(cp) = std::env::var("KMDUMP_CP") {
        return cp;
    }
    let lib = std::env::var("JADX_LIB")
        .unwrap_or_else(|_| "/opt/github/jadx/jadx-cli/build/install/jadx/lib".to_owned());
    [
        "smali-dexlib2-3.0.10.jar",
        "guava-33.6.0-jre.jar",
        "kotlin-metadata-jvm-2.4.21.jar",
        "kotlin-stdlib-2.4.21.jar",
    ]
    .iter()
    .map(|jar| format!("{lib}/{jar}"))
    .collect::<Vec<_>>()
    .join(":")
}

/// Removes a scratch directory when dropped.
struct Scratch(PathBuf);

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn run(command: &mut Command) {
    let out = command
        .output()
        .unwrap_or_else(|e| panic!("cannot run {command:?}: {e}; a JDK 17+ is needed"));
    assert!(
        out.status.success(),
        "{command:?} failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}

/// The oracle's JSON for `apk`: `tools/kmdump/KmDump.java` compiled and run in a
/// scratch directory.
fn kmdump(apk: &Path) -> String {
    let scratch =
        Scratch(std::env::temp_dir().join(format!("dexrs-kotlin-kmdump-{}", std::process::id())));
    let classes = scratch.0.join("classes");
    std::fs::create_dir_all(&classes).unwrap();
    let cp = kmdump_classpath();
    let source = dexrs_testkit::workspace_root().join("tools/kmdump/KmDump.java");
    run(Command::new("javac")
        .args(["--release", "17", "-cp", &cp, "-d"])
        .arg(&classes)
        .arg(&source));
    let out = scratch.0.join("out.json");
    run(Command::new("java")
        .arg("-Xmx4g")
        .arg("-cp")
        .arg(format!("{}:{cp}", classes.display()))
        .args(["KmDump", "-q", "-o"])
        .arg(&out)
        .arg(apk));
    std::fs::read_to_string(&out).unwrap()
}

/// The real applications of `DEXRS_APKS` against kotlin-metadata-jvm: the JSON of every
/// class, as `tools/kmdump` writes it, line for line. Needs a JDK and the jars of
/// `tools/kmdump/README.md`; without them it fails and says why.
#[test]
#[ignore = "needs DEXRS_APKS and a JDK; run by scripts/check.sh --apk"]
fn apk_metadata_equals_the_kotlin_metadata_jvm_oracle() {
    let apks = dexrs_testkit::real_apks();
    assert!(!apks.is_empty(), "DEXRS_APKS names no application");
    for apk in apks {
        let start = Instant::now();
        let expected = kmdump(&apk);
        let oracle_time = start.elapsed();
        let start = Instant::now();
        let dump = common::kmjson::dump(&apk);
        let classes = match &dump {
            Json::Object(m) => m.len(),
            _ => 0,
        };
        let actual = dump.write();
        let dexrs_time = start.elapsed();
        let e: Vec<&str> = expected.lines().collect();
        let a: Vec<&str> = actual.lines().collect();
        let mut mismatched = 0usize;
        let mut first = Vec::new();
        let mut class = "";
        for i in 0..e.len().max(a.len()) {
            let (el, al) = (e.get(i).copied(), a.get(i).copied());
            if let Some(l) = el.filter(|l| l.starts_with("  \"") && l.ends_with(": {")) {
                class = l;
            }
            if el != al {
                mismatched += 1;
                if first.len() < 10 {
                    first.push(format!(
                        "line {}, class {class}:\n  - {}\n  + {}",
                        i + 1,
                        el.unwrap_or("<end>"),
                        al.unwrap_or("<end>")
                    ));
                }
            }
        }
        println!(
            "{}: {classes} classes with Kotlin metadata, {} lines; kmdump {:.1} s, \
             dex-rs decode and render {:.1} s; {mismatched} lines differ",
            apk.display(),
            e.len(),
            oracle_time.as_secs_f64(),
            dexrs_time.as_secs_f64()
        );
        assert_eq!(mismatched, 0, "{}:\n{}", apk.display(), first.join("\n"));
    }
}

#[test]
fn the_comparison_reports_every_kind_of_difference() {
    let e = parse(br#"{"a": [1, 2], "b": {"c": "x"}, "d": null}"#).unwrap();
    let a = parse(br#"{"a": [1], "b": {"c": "y", "z": 1}, "e": null}"#).unwrap();
    let mut out = Vec::new();
    compare("t", &e, &a, &mut out);
    assert_eq!(out.len(), 5, "{out:#?}");
    // An oracle error only asks dex-rs to fail too.
    let e = parse(br#"{"x": {"error": "boom", "kind": null}}"#).unwrap();
    let a = parse(br#"{"x": {"error": "other", "kind": null}}"#).unwrap();
    let mut out = Vec::new();
    compare("t", &e, &a, &mut out);
    assert!(out.is_empty());
    let a = parse(br#"{"x": {"kind": "Class"}}"#).unwrap();
    compare("t", &e, &a, &mut out);
    assert_eq!(out.len(), 1);
}

/// The test helpers' JSON reader and writer, and Java's number formatting (`common/`), run
/// here once instead of in every binary that includes them.
#[cfg(test)]
#[allow(
    clippy::unwrap_used,
    clippy::indexing_slicing,
    reason = "tests fail by panicking on the inputs they chose"
)]
mod common_json {
    use super::common::json::*;

    #[test]
    fn values_parse() {
        let v = parse(br#"{"a": [1, -2, true, null], "b": "x\"\\\u00e9\ud800", "c": {}}"#).unwrap();
        assert_eq!(
            v.get("a"),
            Some(&Json::Array(vec![
                Json::int(1),
                Json::int(-2),
                Json::Bool(true),
                Json::Null
            ]))
        );
        assert_eq!(
            v.get("b"),
            Some(&Json::String(vec![0x78, 0x22, 0x5C, 0xE9, 0xD800]))
        );
        assert_eq!(v.get("c"), Some(&Json::Object(vec![])));
        assert_eq!(
            v.write(),
            "{\n  \"a\": [1, -2, true, null],\n  \"b\": \"x\\\"\\\\\\u00e9\\ud800\",\n  \"c\": {}\n}\n"
        );
        let nested = parse(br#"[{"a": []}, [1]]"#).unwrap();
        assert_eq!(nested.write(), "[\n  {\n    \"a\": []\n  },\n  [1]\n]\n");
        assert!(parse(b"[1,]").is_err());
        assert!(parse(b"{} x").is_err());
    }
}

#[cfg(test)]
#[allow(
    clippy::unwrap_used,
    clippy::indexing_slicing,
    reason = "tests fail by panicking on the inputs they chose"
)]
mod common_kmjson {
    use super::common::kmjson::*;

    #[test]
    fn java_number_formatting() {
        assert_eq!(java_double(1.5), "1.5");
        assert_eq!(java_double(100.0), "100.0");
        assert_eq!(java_double(0.001), "0.001");
        assert_eq!(java_double(0.0001), "1.0E-4");
        assert_eq!(java_double(1e7), "1.0E7");
        assert_eq!(java_double(1_234_567.0), "1234567.0");
        assert_eq!(java_double(-0.0), "-0.0");
        assert_eq!(java_double(f64::NAN), "NaN");
        assert_eq!(java_float(f32::NEG_INFINITY), "-Infinity");
        assert_eq!(java_float(0.1), "0.1");
        assert_eq!(java_float(3.402_823_5e38), "3.4028235E38");
    }
}
