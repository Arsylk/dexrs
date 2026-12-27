//! The `dexrs` binary: exit code 0 with output on standard output for a
//! readable input, 1 with a message on standard error for a missing,
//! malformed or invalid input or a checksum mismatch (0 again when told to
//! ignore it), 2 for a command line it cannot understand, and a quiet 0 when
//! the reader of its output goes away. Names from a hostile archive reach
//! neither stream unescaped.

// Tests assert on processes they ran themselves; unwrap and panic are the intended failure mode.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic
)]

use std::ffi::OsStr;
use std::io::Read;
use std::path::Path;
use std::process::{Command, Stdio};

use dexrs_testkit::{fixtures_dir, malformed_fixtures};

use super::common;

/// The process outcome: exit code, standard output, standard error.
struct Outcome {
    code: i32,
    stdout: String,
    stderr: String,
}

fn dexrs<I, S>(args: I) -> Outcome
where
    I: IntoIterator<Item = S>,
    S: AsRef<OsStr>,
{
    // A run with string-decrypt builds the JVM helper into the user's cache; the tests' build
    // goes under the target directory instead (docs/DEOBF.md §3.4).
    let output = Command::new(env!("CARGO_BIN_EXE_dexrs"))
        .args(args)
        .env(
            "XDG_CACHE_HOME",
            Path::new(env!("CARGO_TARGET_TMPDIR")).join("xdg-cache"),
        )
        .output()
        .unwrap();
    Outcome {
        code: output.status.code().unwrap(),
        stdout: String::from_utf8(output.stdout).unwrap(),
        stderr: String::from_utf8(output.stderr).unwrap(),
    }
}

fn fixture(name: &str) -> String {
    fixtures_dir().join(name).to_str().unwrap().to_owned()
}

#[test]
fn binary_succeeds_on_readable_inputs() {
    let apk = fixture("external-multidex.apk");
    let run = dexrs(["info", apk.as_str()]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert!(run.stderr.is_empty(), "{}", run.stderr);
    assert!(run.stdout.contains("kind       : ZIP archive\n"));
    assert!(run.stdout.contains("entry #1 classes2.dex: version 035"));
    let dex = fixture("java-arith.dex");
    let run = dexrs(["dump", "--section", "code", dex.as_str()]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert!(run.stderr.is_empty(), "{}", run.stderr);
    assert!(
        run.stdout
            .contains("invoke-direct {v0}, method@0015 // Ljava/lang/Object;-><init>()V")
    );
    // Options may follow the file.
    let run = dexrs([
        "dump",
        dex.as_str(),
        "--class=fx.java.arith.Arith",
        "--no-insns",
    ]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert!(
        run.stdout
            .contains("  class_defs[0]: Lfx/java/arith/Arith;\n")
    );
}

#[test]
fn binary_exit_code_1_for_missing_malformed_and_unmatched_inputs() {
    let missing = fixture("no-such-file.dex");
    for command in ["info", "dump"] {
        let run = dexrs([command, missing.as_str()]);
        assert_eq!(run.code, 1, "{command}");
        assert!(
            run.stderr.starts_with("dexrs: "),
            "{command}: {}",
            run.stderr
        );
        assert!(run.stderr.contains("no-such-file.dex"), "{}", run.stderr);
        assert!(run.stdout.is_empty(), "{command}: {}", run.stdout);
    }
    let malformed = malformed_fixtures();
    assert!(!malformed.is_empty());
    for fixture in malformed {
        for command in ["info", "dump"] {
            let run = dexrs([OsStr::new(command), fixture.path.as_os_str()]);
            assert_eq!(run.code, 1, "{command} {}: {}", fixture.name, run.stderr);
            assert!(run.stderr.starts_with("dexrs: "), "{}", run.stderr);
            assert_eq!(run.stderr.lines().count(), 1, "{}", run.stderr);
        }
    }
    let dex = fixture("java-arith.dex");
    let run = dexrs(["dump", "--class", "Lno/Such;", dex.as_str()]);
    assert_eq!(run.code, 1);
    assert_eq!(run.stderr, "dexrs: class Lno/Such; not found\n");
    let run = dexrs(["dump", "--entry", "classes2.dex", dex.as_str()]);
    assert_eq!(run.code, 1);
    assert_eq!(run.stderr, "dexrs: no DEX entry named classes2.dex\n");
}

#[test]
fn binary_exit_code_2_for_bad_arguments() {
    let dex = fixture("java-arith.dex");
    let cases: [&[&str]; 8] = [
        &["frobnicate"],
        &["--bogus"],
        &["info"],
        &["dump"],
        &["info", dex.as_str(), "extra"],
        &["dump", "--section", "nope", dex.as_str()],
        &["dump", dex.as_str(), "--class"],
        &["info", "--no-insns", dex.as_str()],
    ];
    for args in cases {
        let run = dexrs(args);
        assert_eq!(run.code, 2, "{args:?}");
        assert!(run.stdout.is_empty(), "{args:?}");
        assert!(
            run.stderr.starts_with("dexrs: "),
            "{args:?}: {}",
            run.stderr
        );
        assert!(
            run.stderr.ends_with("run `dexrs --help` for the usage\n"),
            "{}",
            run.stderr
        );
    }
}

#[cfg(all(feature = "smart-naming", feature = "string-decrypt"))]
#[test]
fn binary_exit_code_2_for_bad_plugin_flags() {
    let dex = fixture("java-arith.dex");
    let d = dex.as_str();
    let cases: Vec<(Vec<&str>, &str)> = vec![
        (
            vec!["decompile", d, "--plugins", "nope"],
            "unknown plugin `nope`",
        ),
        (
            vec!["export", d, "-o", "x", "--plugins", "nope"],
            "unknown plugin `nope`",
        ),
        (
            vec!["decompile", d, "-P", "smart-naming.impl-naming=false"],
            "which is not enabled",
        ),
        (
            vec![
                "export",
                d,
                "-o",
                "x",
                "--plugins",
                "smart-naming",
                "-P",
                "smart-naming.x=1",
            ],
            "plugin `smart-naming` has no option `x`",
        ),
        (
            vec![
                "decompile",
                d,
                "--plugins",
                "string-decrypt",
                "-P",
                "string-decrypt.min-sdk=x",
            ],
            "the option takes an integer",
        ),
        (
            vec![
                "decompile",
                d,
                "--plugins",
                "string-decrypt",
                "-P",
                "string-decrypt.min-sdk=0",
            ],
            "an integer from 1 to 1000",
        ),
        (vec!["decompile", d, "-P", "bad"], "a setting is written"),
        (
            vec!["decompile", d, "--keep-stage-irs", "x"],
            "--keep-stage-irs needs a number",
        ),
        (vec!["plugins", "extra"], "unexpected argument `extra`"),
    ];
    for (args, message) in cases {
        let run = dexrs(&args);
        assert_eq!(run.code, 2, "{args:?}: {}", run.stderr);
        assert!(run.stdout.is_empty(), "{args:?}");
        assert!(run.stderr.contains(message), "{args:?}: {}", run.stderr);
        assert!(
            run.stderr.ends_with("run `dexrs --help` for the usage\n"),
            "{}",
            run.stderr
        );
    }
}

#[cfg(all(
    feature = "cfg-deobf",
    feature = "smart-naming",
    feature = "string-decrypt"
))]
#[test]
fn binary_lists_the_plugins_of_its_build() {
    let run = dexrs(["plugins"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert!(run.stderr.is_empty(), "{}", run.stderr);
    assert!(
        run.stdout.starts_with("cfg-deobf 0.1.0\n"),
        "{}",
        run.stdout
    );
    assert!(
        run.stdout.contains("\nsmart-naming 1.1.2\n"),
        "{}",
        run.stdout
    );
    assert!(
        run.stdout.contains("\nstring-decrypt 2.0.0\n"),
        "{}",
        run.stdout
    );
    assert!(
        run.stdout
            .contains("  -P string-decrypt.min-sdk=<integer 1..=1000>  (default: 1)\n"),
        "{}",
        run.stdout
    );
    let run = dexrs(["plugins", "--help"]);
    assert_eq!(run.code, 0);
    assert!(run.stdout.starts_with("usage: dexrs plugins"));
    // The plugin flags parse and the export runs: the skeleton plugins offer no hook yet.
    let dex = fixture("java-arith.dex");
    let run = dexrs([
        "decompile",
        dex.as_str(),
        "--class",
        "fx.java.arith.Arith",
        "--plugins",
        "cfg-deobf,smart-naming,string-decrypt",
        "-P",
        "string-decrypt.min-sdk=21",
        "--rename-short",
        "--keep-stage-irs",
        "1",
    ]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert!(run.stdout.contains("class Arith"), "{}", run.stdout);
}

/// The plugin flags reach the driver (`docs/DECOMPILE.md` §12): `report.json` lists the
/// enabled plugins with their versions and options, the helper's absence and the pipelines,
/// before the timings; a plain export lists none of these. `--rename-short` renames the short
/// names of the export.
#[cfg(feature = "smart-naming")]
#[test]
fn binary_export_records_its_plugins_and_renames_short_names() {
    // java-inner declares the member classes `In` and `Op`.
    let dex = fixture("java-inner.dex");
    let scratch = dexrs_testkit::ScratchDir::new("dexrs-cli-plugins");
    let plain = scratch.join("plain");
    let run = dexrs(["export", dex.as_str(), "-o", plain.to_str().unwrap()]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    let report = std::fs::read_to_string(plain.join("report.json")).unwrap();
    assert!(!report.contains("\"plugins\""), "{report}");
    assert!(!report.contains("\"jdk_helper\""), "{report}");
    let with = scratch.join("with");
    let run = dexrs([
        "export",
        dex.as_str(),
        "-o",
        with.to_str().unwrap(),
        "--plugins",
        "smart-naming",
        "-P",
        "smart-naming.number-duplicates=false",
        "--rename-short",
    ]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    let report = std::fs::read_to_string(with.join("report.json")).unwrap();
    let plugins = report.find("\"plugins\": [").expect("the plugin entries");
    let timings = report.find("\"timings\": {").expect("the timings");
    assert!(plugins < timings, "{report}");
    for want in [
        "\"id\": \"smart-naming\"",
        "\"version\": \"1.1.2\"",
        "\"number-duplicates\": \"false\"",
        "\"impl-naming\": \"true\"",
        "\"jdk_helper\": null",
        "\"pipelines\": []",
    ] {
        assert!(report.contains(want), "{want}: {report}");
    }
    // No IR stage ran: no stage section.
    assert!(!report.contains("\"stage\""), "{report}");
    // --rename-short renamed some short name of the set.
    let mut renamed = 0;
    let mut stack = vec![with.clone()];
    while let Some(d) = stack.pop() {
        for e in std::fs::read_dir(&d).unwrap().flatten() {
            let p = e.path();
            if p.is_dir() {
                stack.push(p);
            } else if p.extension().is_some_and(|x| x == "java") {
                renamed += std::fs::read_to_string(&p)
                    .unwrap()
                    .matches("/* renamed from: ")
                    .count();
            }
        }
    }
    assert!(renamed > 0, "--rename-short renamed nothing");
}

/// A build without a plugin's feature refuses to enable it, and lists it as left out.
#[cfg(not(all(
    feature = "cfg-deobf",
    feature = "smart-naming",
    feature = "string-decrypt"
)))]
#[test]
fn binary_refuses_a_plugin_its_build_leaves_out() {
    let dex = fixture("java-arith.dex");
    let left_out = if !cfg!(feature = "cfg-deobf") {
        "cfg-deobf"
    } else if !cfg!(feature = "smart-naming") {
        "smart-naming"
    } else {
        "string-decrypt"
    };
    let run = dexrs(["decompile", dex.as_str(), "--plugins", left_out]);
    assert_eq!(run.code, 2, "{}", run.stderr);
    assert!(
        run.stderr.contains(&format!(
            "plugin `{left_out}` is not compiled into this build"
        )),
        "{}",
        run.stderr
    );
    let run = dexrs(["plugins"]);
    assert_eq!(run.code, 0);
    assert!(
        run.stdout
            .contains(&format!("{left_out} (not compiled into this build)\n")),
        "{}",
        run.stdout
    );
}

#[test]
fn binary_prints_help_and_version() {
    for args in [&[][..], &["help"], &["--help"], &["-h"]] {
        let run = dexrs(args);
        assert_eq!(run.code, 0, "{args:?}");
        assert!(run.stdout.starts_with("usage: dexrs <command>"), "{args:?}");
    }
    let run = dexrs(["dump", "--help"]);
    assert_eq!(run.code, 0);
    assert!(run.stdout.starts_with("usage: dexrs dump [options] <file>"));
    assert!(run.stdout.contains("--section <name>"));
    let run = dexrs(["info", "-h"]);
    assert_eq!(run.code, 0);
    assert!(run.stdout.starts_with("usage: dexrs info [options] <file>"));
    let run = dexrs(["--version"]);
    assert_eq!(run.code, 0);
    assert_eq!(run.stdout, format!("dexrs {}\n", env!("CARGO_PKG_VERSION")));
}

#[cfg(unix)]
#[test]
fn binary_rejects_arguments_that_are_not_utf8() {
    use std::os::unix::ffi::OsStrExt;
    let run = dexrs([OsStr::new("info"), OsStr::from_bytes(b"bad\xffname.dex")]);
    assert_eq!(run.code, 2);
    assert!(run.stderr.contains("is not valid UTF-8"), "{}", run.stderr);
}

#[test]
fn binary_is_quiet_when_the_reader_goes_away() {
    // The full dump of this fixture is several megabytes, far more than a
    // pipe holds, so the process is still writing when the pipe closes.
    let mut child = Command::new(env!("CARGO_BIN_EXE_dexrs"))
        .args(["dump", fixture("external-container041.dex").as_str()])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdout = child.stdout.take().unwrap();
    let mut head = [0u8; 64];
    stdout.read_exact(&mut head).unwrap();
    assert!(head.starts_with(b"==== external-container041.dex#0 (#0): version 041"));
    drop(stdout);
    let mut stderr = String::new();
    child
        .stderr
        .take()
        .unwrap()
        .read_to_string(&mut stderr)
        .unwrap();
    let status = child.wait().unwrap();
    assert_eq!(status.code(), Some(0), "{stderr}");
    assert!(stderr.is_empty(), "{stderr}");
}

#[test]
fn binary_exit_code_1_for_a_checksum_mismatch_unless_told_to_ignore_it() {
    let mut file = std::fs::read(fixtures_dir().join("java-arith.dex")).unwrap();
    file[12] ^= 0xff;
    let scratch = common::Scratch::new("cli-checksum.dex", &file);
    let path = scratch.0.to_str().unwrap();
    for command in ["info", "dump"] {
        let run = dexrs([command, path]);
        assert_eq!(run.code, 1, "{command}: {}", run.stderr);
        assert!(
            run.stdout.contains("checksum: MISMATCH: header 0x"),
            "{command}: {}",
            run.stdout
        );
        assert!(
            run.stderr.starts_with("dexrs: ")
                && run
                    .stderr
                    .contains(": checksum mismatch: the header says 0x"),
            "{command}: {}",
            run.stderr
        );
        assert_eq!(run.stderr.lines().count(), 1, "{}", run.stderr);
        let run = dexrs([command, "--ignore-checksum", path]);
        assert_eq!(run.code, 0, "{command}: {}", run.stderr);
        assert!(run.stderr.is_empty(), "{command}: {}", run.stderr);
        assert!(
            run.stdout.contains(" (ignored)\n"),
            "{command}: {}",
            run.stdout
        );
    }
}

#[test]
fn binary_output_and_messages_are_safe_to_print() {
    let scratch = common::Scratch::new("cli-hostile.apk", &common::hostile_names_apk());
    let (_, printed) = common::hostile_labels(&scratch.0);
    let path = scratch.0.to_str().unwrap();
    for args in [&["info", "--list", path][..], &["dump", path]] {
        let output = Command::new(env!("CARGO_BIN_EXE_dexrs"))
            .args(args)
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(1), "{args:?}");
        common::safe_text("standard output", &output.stdout);
        let stderr = common::safe_text("standard error", &output.stderr);
        assert!(
            stderr.starts_with(&format!("dexrs: {printed}: invalid DEX file: ")),
            "{stderr}"
        );
        assert_eq!(stderr.lines().count(), 1, "{stderr}");
    }
}
