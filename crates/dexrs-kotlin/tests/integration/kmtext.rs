//! dex-rs against kotlin-metadata-jvm, field by field: for every Kotlin fixture, the
//! dump of every `kotlin.Metadata` annotation in the line format of
//! `tests/java/KmText.java` must equal the dump that program printed with
//! kotlin-metadata-jvm 2.4.21 (`tests/golden/<fixture>.kmtext`).
//!
//! The format covers more than the JSON oracle does: the raw annotation elements, the
//! bytes `d1` decodes to, every flag as the integer kotlin-metadata-jvm stores, type
//! flags, outer, abbreviated and flexible types, annotations stored in the metadata,
//! version requirements, contracts, compiler plugin data and the JVM flags. To
//! regenerate the goldens, build `KmText.java` as its header says and run
//! `java ... KmText dump fixtures/dex/<fixture>.dex > tests/golden/<fixture>.kmtext`.
//!
//! The same format checks crafted metadata that no compiler writes but that both
//! readers must treat alike: `tests/golden/probes.txt`, decoded by
//! `KmText.java probe` into `tests/golden/probes.kmtext`.

// Tests assert on fixtures they read themselves; unwrap and panic are the intended failure
// mode here, and the counts and timings are printed on purpose so `--nocapture` shows
// them.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::print_stdout,
    clippy::print_stderr
)]

use super::common;

use std::fmt::Write as _;
use std::path::PathBuf;
use std::process::Command;
use std::time::Instant;

use dexrs_container::Artifact;

fn golden(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("golden")
        .join(format!("{name}.kmtext"))
}

#[test]
fn every_kotlin_fixture_matches_its_kmtext_golden() {
    let mut failures = Vec::new();
    let mut classes = 0;
    let mut checked = 0;
    for fixture in common::kotlin_fixtures() {
        let path = golden(&fixture.name);
        if !path.is_file() {
            continue;
        }
        checked += 1;
        let expected = std::fs::read_to_string(&path)
            .unwrap_or_else(|e| panic!("{}: {e}; regenerate it with KmText.java", path.display()));
        let actual = common::kmtext::dump(&fixture.path);
        classes += actual.lines().filter(|l| l.starts_with("class ")).count();
        if let Some(diff) = common::first_difference(&expected, &actual) {
            failures.push(format!("{}: {diff}", fixture.name));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    assert!(
        checked >= 22,
        "expected at least 22 kmtext goldens, checked {checked}"
    );
    // 105 classes with metadata in each of the 11 Phase 2 debug and R8 builds.
    assert!(classes >= 210, "classes with Kotlin metadata: {classes}");
}

/// The 7-bit mode of `BitEncoding`, which no fixture uses: the vectors `KmText.java
/// vectors` printed by running the compiler's own encoder decode back to their input.
#[test]
fn seven_bit_vectors_of_the_compiler_decode() {
    let text = std::fs::read_to_string(golden("vectors").with_extension("txt")).unwrap();
    let mut vectors = 0;
    for line in text.lines() {
        let Some(rest) = line.strip_prefix("vector ") else {
            continue;
        };
        let mut parts = rest.split(' ');
        let input = parts.next().unwrap();
        let bytes: Vec<u8> = (0..input.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&input[i..i + 2], 16).unwrap())
            .collect();
        let strings: Vec<Vec<u16>> = parts
            .map(|s| {
                let inner = s.trim_start_matches('[').trim_end_matches(']');
                inner
                    .split(',')
                    .filter(|u| !u.is_empty())
                    .map(|u| u16::from_str_radix(u, 16).unwrap())
                    .collect()
            })
            .collect();
        assert_eq!(
            dexrs_kotlin::bit_encoding::decode_bytes(&strings),
            bytes,
            "{line}"
        );
        vectors += 1;
    }
    assert_eq!(vectors, 12, "vectors in vectors.txt");
}

/// Crafted metadata on which dex-rs must agree with kotlin-metadata-jvm: the vectors of
/// `tests/golden/probes.txt` (messages and records that run past their stream, the
/// string table's length, ten-byte varints, field 18000, UTF-8 record strings) against
/// what `KmText.java probe` printed for them with kotlin-metadata-jvm 2.4.21. Where
/// Kotlin fails, dex-rs must fail too.
#[test]
fn crafted_metadata_decodes_as_kotlin_metadata_jvm_decodes_it() {
    let input = std::fs::read_to_string(golden("probes").with_extension("txt")).unwrap();
    let expected = std::fs::read_to_string(golden("probes")).unwrap();
    let mut actual = String::new();
    let mut probes = 0;
    for line in input.lines() {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let fields: Vec<&str> = line.split('|').collect();
        let [kind, mv, d1, d2] = fields[..] else {
            panic!("malformed probe {line}");
        };
        let bytes: Vec<u8> = (0..d1.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&d1[i..i + 2], 16).unwrap())
            .collect();
        let header = dexrs_kotlin::KotlinHeader {
            kind: Some(kind.parse().unwrap()),
            metadata_version: Some(mv.split('.').map(|n| n.parse().unwrap()).collect()),
            // BitEncoding's UTF-8 mode: a 0 marker, then one unit per byte.
            data1: vec![
                std::iter::once(0)
                    .chain(bytes.iter().map(|&b| u16::from(b)))
                    .collect(),
            ],
            data2: if d2.is_empty() {
                vec![]
            } else {
                d2.split(',').map(|s| s.encode_utf16().collect()).collect()
            },
            ..dexrs_kotlin::KotlinHeader::default()
        };
        writeln!(actual, "probe {line}").unwrap();
        match header.decode() {
            Ok(m) => actual.push_str(&common::kmtext::dump_metadata(&m)),
            Err(_) => actual.push_str("  error\n"),
        }
        probes += 1;
    }
    // Kotlin names its exception; dex-rs only has to fail.
    let expected: String = expected
        .lines()
        .map(|l| {
            if l.starts_with("  error ") {
                "  error"
            } else {
                l
            }
        })
        .flat_map(|l| [l, "\n"])
        .collect();
    if let Some(diff) = common::first_difference(&expected, &actual) {
        panic!("{diff}");
    }
    assert_eq!(probes, 37, "probes in probes.txt");
}

/// The classpath `KmText.java` needs: `KMDUMP_CP`, or the jars of a jadx installation
/// in `JADX_LIB` (default: the one on this machine).
fn classpath() -> String {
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

fn run(command: &mut Command) -> Vec<u8> {
    let out = command
        .output()
        .unwrap_or_else(|e| panic!("cannot run {command:?}: {e}; a JDK 17+ is needed"));
    assert!(
        out.status.success(),
        "{command:?} failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    out.stdout
}

/// The real applications of `DEXRS_APKS` against kotlin-metadata-jvm in the full line
/// format: every DEX file of the application is written to a scratch directory,
/// `KmText.java` dumps it, and dex-rs's dump of the same file must equal it line for
/// line. Needs a JDK and the jars `KmText.java` names; without them it fails and says
/// why. Version 041 containers are left out, since `KmText.java` reads plain DEX files.
#[test]
#[ignore = "needs DEXRS_APKS and a JDK; run by scripts/check.sh --apk"]
fn apk_kmtext_equals_kotlin_metadata_jvm() {
    let apks = dexrs_testkit::real_apks();
    assert!(!apks.is_empty(), "DEXRS_APKS names no application");
    let scratch =
        Scratch(std::env::temp_dir().join(format!("dexrs-kotlin-kmtext-{}", std::process::id())));
    let classes = scratch.0.join("classes");
    std::fs::create_dir_all(&classes).unwrap();
    let cp = classpath();
    let source = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/java/KmText.java");
    run(Command::new("javac")
        .args(["-cp", &cp, "-d"])
        .arg(&classes)
        .arg(&source));
    for apk in apks {
        let artifact = Artifact::open(&apk).unwrap();
        let mut files = Vec::new();
        for entry in artifact.dex_entries().unwrap() {
            if entry.section_count() > 1 || entry.header_offset() != 0 {
                continue;
            }
            let path = scratch.0.join(format!("{}.dex", entry.index()));
            std::fs::write(&path, &entry.bytes()[entry.range()]).unwrap();
            files.push(path);
        }
        let start = Instant::now();
        let expected = String::from_utf8(run(Command::new("java")
            .arg("-Xmx4g")
            .arg("-cp")
            .arg(format!("{}:{cp}", classes.display()))
            .args(["KmText", "dump"])
            .args(&files)))
        .unwrap();
        let oracle_time = start.elapsed();
        let start = Instant::now();
        let actual: String = files.iter().map(|f| common::kmtext::dump(f)).collect();
        let dexrs_time = start.elapsed();
        let classes = actual.lines().filter(|l| l.starts_with("class ")).count();
        println!(
            "{}: {} DEX files, {classes} classes with Kotlin metadata, {} lines; KmText {:.1} s, \
             dex-rs {:.1} s",
            apk.display(),
            files.len(),
            expected.lines().count(),
            oracle_time.as_secs_f64(),
            dexrs_time.as_secs_f64()
        );
        if let Some(diff) = common::first_difference(&expected, &actual) {
            let at = diff
                .lines()
                .next()
                .and_then(|l| l.strip_prefix("first difference at line "))
                .and_then(|n| n.trim_end_matches(':').parse::<usize>().ok())
                .unwrap_or(0);
            let class = expected
                .lines()
                .take(at)
                .filter(|l| l.starts_with("class "))
                .last()
                .unwrap_or("");
            panic!("{}: {class}\n{diff}", apk.display());
        }
    }
}
