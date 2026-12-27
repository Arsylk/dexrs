//! `dexrs disasm`: the command line, the text of one class and of every
//! class, the tree of `.smali` files it writes, and its exit codes. The
//! text is compared with baksmali's reference disassemblies of the
//! fixtures, which dex-rs reproduces exactly.

// Tests assert on inputs and processes they set up themselves; unwrap and panic are the
// intended failure mode.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic
)]

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;

use dexrs::Error;
use dexrs::cli::{self, Command as Cli};
use dexrs::commands::{DisasmOptions, disasm};
use dexrs_testkit::{fixtures_dir, malformed_fixtures, read_ref, refs_dir};

fn fixture(name: &str) -> PathBuf {
    fixtures_dir().join(name)
}

/// Every `.smali` file under `root`, by path relative to it (a `.gz`
/// suffix dropped).
fn tree(root: &Path) -> BTreeMap<PathBuf, String> {
    fn walk(root: &Path, dir: &Path, out: &mut BTreeMap<PathBuf, String>) {
        let mut entries: Vec<PathBuf> = std::fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().path())
            .collect();
        entries.sort();
        for path in entries {
            if path.is_dir() {
                walk(root, &path, out);
                continue;
            }
            let rel = path.strip_prefix(root).unwrap();
            let rel = if rel.extension().is_some_and(|e| e == "gz") {
                rel.with_extension("")
            } else {
                rel.to_path_buf()
            };
            out.insert(rel, String::from_utf8(read_ref(&path)).unwrap());
        }
    }
    let mut out = BTreeMap::new();
    walk(root, root, &mut out);
    out
}

fn reference(name: &str) -> BTreeMap<PathBuf, String> {
    tree(&refs_dir().join(format!("{name}.baksmali")))
}

/// A scratch directory that is removed when the test ends.
struct Scratch(PathBuf);

impl Scratch {
    fn new(name: &str) -> Self {
        let dir =
            std::env::temp_dir().join(format!("dexrs-disasm-test-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        Self(dir)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn parse(args: &[&str]) -> Cli {
    cli::parse(args).unwrap()
}

fn parse_err(args: &[&str]) -> String {
    match cli::parse(args) {
        Err(Error::Usage(msg)) => msg,
        other => panic!("expected a usage error, got {other:?}"),
    }
}

#[test]
fn command_line_options() {
    assert_eq!(
        parse(&["disasm", "a.dex"]),
        Cli::Disasm(DisasmOptions::new("a.dex"))
    );
    assert_eq!(
        parse(&[
            "disasm",
            "--class",
            "com.foo.Bar",
            "-o",
            "out",
            "--address-labels",
            "--no-debug-info",
            "--no-accessor-comments",
            "a.apk",
        ]),
        Cli::Disasm(DisasmOptions {
            path: PathBuf::from("a.apk"),
            class: Some("com.foo.Bar".into()),
            out_dir: Some(PathBuf::from("out")),
            sequential_labels: false,
            debug_info: false,
            accessor_comments: false,
            offsets: false,
        })
    );
    assert_eq!(
        parse(&["disasm", "a.dex", "--output=dir", "--class=LA;"]),
        Cli::Disasm(DisasmOptions {
            class: Some("LA;".into()),
            out_dir: Some(PathBuf::from("dir")),
            ..DisasmOptions::new("a.dex")
        })
    );
    assert_eq!(parse(&["disasm", "--help"]), Cli::Help(cli::DISASM_USAGE));
    assert!(cli::USAGE.contains("disasm <file>"));
    assert_eq!(parse_err(&["disasm"]), "disasm needs a file");
    assert_eq!(
        parse_err(&["disasm", "a.dex", "-o"]),
        "option `-o` needs a value"
    );
    assert_eq!(
        parse_err(&["disasm", "--no-debug-info=1", "a.dex"]),
        "option `--no-debug-info` takes no value"
    );
    assert_eq!(
        parse_err(&["disasm", "--section", "code", "a.dex"]),
        "unknown option `--section` for disasm"
    );
}

#[test]
fn one_class_is_exactly_its_smali_file() {
    let expected = reference("smali-payloads");
    let (path, text) = expected.iter().next().unwrap();
    assert_eq!(path, Path::new("fx/smali/payloads/Payloads.smali"));
    for class in ["fx.smali.payloads.Payloads", "Lfx/smali/payloads/Payloads;"] {
        let mut out = Vec::new();
        let options = DisasmOptions {
            class: Some(class.into()),
            ..DisasmOptions::new(fixture("smali-payloads.dex"))
        };
        let summary = disasm(&options, &mut out).unwrap();
        assert!(summary.first_error().is_none(), "{summary:?}");
        assert_eq!(
            (summary.entries, summary.classes, summary.failed),
            (1, 1, 0)
        );
        assert_eq!(String::from_utf8(out).unwrap(), *text);
    }
}

#[test]
fn every_class_goes_to_the_output_in_file_order() {
    let path = fixture("smali-misc.dex");
    let dex_bytes = std::fs::read(&path).unwrap();
    let dex = dexrs_format::Dex::open(&dex_bytes).unwrap();
    let expected = reference("smali-misc");
    // The classes in class_defs order, an empty line between two.
    let mut want = String::new();
    for def in &dex.class_defs() {
        let descriptor = dex
            .type_desc(def.class)
            .unwrap()
            .to_string_lossy()
            .into_owned();
        let rel = format!("{}.smali", &descriptor[1..descriptor.len() - 1]);
        if !want.is_empty() {
            want.push('\n');
        }
        want.push_str(&expected[Path::new(&rel)]);
    }
    let mut out = Vec::new();
    let summary = disasm(&DisasmOptions::new(&path), &mut out).unwrap();
    assert_eq!(summary.classes, expected.len() as u64);
    assert_eq!(String::from_utf8(out).unwrap(), want);
}

#[test]
fn trees_match_the_reference_disassembly() {
    let scratch = Scratch::new("tree");
    let options = DisasmOptions {
        out_dir: Some(scratch.0.clone()),
        ..DisasmOptions::new(fixture("java-inner.dex"))
    };
    let mut out = Vec::new();
    let summary = disasm(&options, &mut out).unwrap();
    assert!(summary.first_error().is_none(), "{summary:?}");
    let report = String::from_utf8(out).unwrap();
    assert!(
        report.starts_with("java-inner.dex: 17 classes in "),
        "{report}"
    );
    assert_eq!(tree(&scratch.0), reference("java-inner"));
}

#[test]
fn every_dex_file_of_an_archive_gets_a_directory() {
    let scratch = Scratch::new("apk");
    let options = DisasmOptions {
        out_dir: Some(scratch.0.clone()),
        ..DisasmOptions::new(fixture("external-multidex.apk"))
    };
    let mut out = Vec::new();
    let summary = disasm(&options, &mut out).unwrap();
    assert!(summary.first_error().is_none(), "{summary:?}");
    assert_eq!(summary.entries, 2);
    let report = String::from_utf8(out).unwrap();
    assert!(report.contains("classes.dex: 48 classes in "), "{report}");
    assert!(report.contains("classes2.dex: 2 classes in "), "{report}");
    assert_eq!(
        tree(&scratch.0.join("classes")),
        reference("external-multidex.classes")
    );
    assert_eq!(
        tree(&scratch.0.join("classes2")),
        reference("external-multidex.classes2")
    );
}

#[test]
fn an_unknown_class_is_an_error() {
    let options = DisasmOptions {
        class: Some("fx.Nope".into()),
        ..DisasmOptions::new(fixture("smali-misc.dex"))
    };
    let mut out = Vec::new();
    let summary = disasm(&options, &mut out).unwrap();
    assert!(out.is_empty());
    assert!(
        matches!(summary.first_error(), Some(Error::ClassNotFound { class }) if class == "Lfx/Nope;")
    );
}

#[test]
fn malformed_inputs_end_in_an_error_not_a_panic() {
    let malformed = malformed_fixtures();
    assert!(!malformed.is_empty(), "no malformed fixtures");
    for f in malformed {
        let mut out = Vec::new();
        let result = disasm(&DisasmOptions::new(&f.path), &mut out);
        if let Ok(summary) = &result {
            // Whatever was printed reports the problem.
            let text = String::from_utf8_lossy(&out);
            if summary.first_error().is_some() {
                assert!(
                    text.contains("!!") || summary.class_not_found.is_some(),
                    "{}",
                    f.name
                );
            }
        }
    }
}

/// Runs the binary.
fn dexrs(args: &[&str]) -> (i32, String, String) {
    let output = Command::new(env!("CARGO_BIN_EXE_dexrs"))
        .args(args)
        .output()
        .unwrap();
    (
        output.status.code().unwrap(),
        String::from_utf8(output.stdout).unwrap(),
        String::from_utf8(output.stderr).unwrap(),
    )
}

#[test]
fn the_binary_exits_with_the_documented_codes() {
    let dex = fixture("smali-strings.dex");
    let dex = dex.to_str().unwrap();
    let (code, stdout, stderr) = dexrs(&["disasm", dex]);
    assert_eq!(code, 0, "{stderr}");
    assert_eq!(
        stdout,
        reference("smali-strings")[Path::new("fx/smali/strings/Strings.smali")]
    );
    let (code, _, stderr) = dexrs(&["disasm", "--class", "LNope;", dex]);
    assert_eq!(code, 1);
    assert!(stderr.contains("class LNope; not found"), "{stderr}");
    let (code, _, stderr) = dexrs(&["disasm", "/nonexistent/x.dex"]);
    assert_eq!(code, 1, "{stderr}");
    let (code, _, stderr) = dexrs(&["disasm", "--bogus", dex]);
    assert_eq!(code, 2);
    assert!(
        stderr.contains("unknown option `--bogus` for disasm"),
        "{stderr}"
    );
    let (code, stdout, _) = dexrs(&["disasm", "--help"]);
    assert_eq!(code, 0);
    assert!(stdout.starts_with("usage: dexrs disasm"));
}

#[test]
fn a_class_that_cannot_be_disassembled_is_reported_and_the_rest_written() {
    let path = fixture("smali-misc.dex");
    let bytes = std::fs::read(&path).unwrap();
    let dex = dexrs_format::Dex::open(&bytes).unwrap();
    // In a copy, point the first class's source file at a string that does
    // not exist: that class cannot be printed, the others can.
    let at = dex
        .class_defs()
        .record_offset(dexrs_format::ClassDefIdx(0))
        .unwrap();
    let mut damaged = bytes.clone();
    let source_file = at.as_usize() + 16;
    damaged[source_file..source_file + 4].copy_from_slice(&0x00ff_fff0u32.to_le_bytes());
    let classes = dex.class_defs().len() as u64;
    let scratch = Scratch::new("damaged");
    std::fs::create_dir_all(&scratch.0).unwrap();
    let input = scratch.0.join("damaged.dex");
    std::fs::write(&input, &damaged).unwrap();
    let mut out = Vec::new();
    let summary = disasm(&DisasmOptions::new(&input), &mut out).unwrap();
    assert_eq!(summary.failed, 1);
    assert_eq!(summary.classes, classes - 1);
    assert!(matches!(summary.first_error(), Some(Error::Format { .. })));
    let text = String::from_utf8(out).unwrap();
    assert!(
        text.contains("# !! damaged.dex: cannot disassemble "),
        "{text}"
    );
    let input = input.to_str().unwrap();
    let (code, _, stderr) = dexrs(&["disasm", input]);
    assert_eq!(code, 1);
    assert!(stderr.starts_with("dexrs: damaged.dex: "), "{stderr}");
}
