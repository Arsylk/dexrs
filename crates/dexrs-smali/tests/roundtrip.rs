//! The round trip of docs/ROADMAP.md, Phase 2: for every DEX file of every
//! fixture, dex-rs disassembles every class, `smali` 3.0.10 assembles the
//! text into a new DEX file, `baksmali` disassembles both the original and
//! the new file (`d --sequential-labels`), and the two disassemblies must
//! be equal file for file.
//!
//! The tools are run with `java` from `PATH` (or `JAVA`) and the classpath
//! `SMALI_CP`, or the smali, baksmali, guava, antlr, stringtemplate and
//! jcommander jars of a jadx distribution (`JADX_LIB`, default
//! `/opt/github/jadx/jadx-cli/build/install/jadx/lib`), as
//! `scripts/build-fixtures.sh` finds them. Without either the test prints
//! why and passes without comparing. The new file is assembled for the API
//! level of the original's DEX version, so every opcode and name of the
//! original is allowed, except that a version 041 original is assembled as
//! version 040: smali 3.0.10 writes version 041 files that baksmali cannot
//! read (a 0x70-byte header under the 041 magic, with no container fields).
//! Only the first section of the version 041 container is used, the one
//! baksmali reads.
//!
//! Two differences come from smali itself and are normalised on both sides
//! before the comparison; baksmali's own output shows them after the same
//! round trip:
//!
//! - smali numbers call sites by the order of their encoded arrays, not by
//!   their names, so the `call_site_N` names are renumbered in the order
//!   they first appear in each file;
//! - smali drops default values (`0x0`, `false`, `null`, `0.0`, ...) from
//!   the end of a class's static values, so a `.field` line's default
//!   initial value is left out.

// The skip message and progress are printed on purpose; failures panic with the details.
#![allow(
    clippy::print_stdout,
    clippy::print_stderr,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic
)]

mod common;

use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use dexrs_smali::{Options, write_dex};

/// The API level smali assembles for, so that it writes a file of the
/// original's version.
fn api_for(version: u32) -> u32 {
    match version {
        35 => 23,
        37 => 25,
        38 => 27,
        39 => 28,
        _ => 30,
    }
}

/// The default values smali leaves out of the end of the static values.
const DEFAULTS: [&str; 11] = [
    "0x0",
    "0x0t",
    "0x0s",
    "0x0L",
    "'\\u0000'",
    "0.0f",
    "-0.0f",
    "0.0",
    "-0.0",
    "false",
    "null",
];

/// Normalises what smali changes on its own: call sites are renumbered in
/// the order they first appear, and default initial values of fields are
/// dropped.
fn normalize(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut call_sites: Vec<String> = Vec::new();
    for line in text.lines() {
        let mut line = line;
        if line.starts_with(".field ") {
            for d in DEFAULTS {
                if let Some(stripped) = line.strip_suffix(&format!(" = {d}")) {
                    line = stripped;
                    break;
                }
            }
        }
        let mut rest = line;
        while let Some(at) = rest.find("call_site_") {
            let (before, after) = rest.split_at(at + "call_site_".len());
            out.push_str(before);
            let digits: String = after.chars().take_while(char::is_ascii_digit).collect();
            let k = call_sites
                .iter()
                .position(|c| *c == digits)
                .unwrap_or_else(|| {
                    call_sites.push(digits.clone());
                    call_sites.len() - 1
                });
            let _ = write!(out, "#{k}");
            rest = &after[digits.len()..];
        }
        out.push_str(rest);
        out.push('\n');
    }
    out
}

fn run(java: &Path, cp: &str, args: &[&str]) -> Result<(), String> {
    let out = Command::new(java)
        .arg("-cp")
        .arg(cp)
        .args(args)
        .output()
        .map_err(|e| format!("cannot run java: {e}"))?;
    let stderr = String::from_utf8_lossy(&out.stderr);
    // smali reports errors on standard error but may still exit 0.
    if !out.status.success() || stderr.contains("rror") {
        return Err(format!(
            "java {} failed ({}):\n{stderr}",
            args.join(" "),
            out.status
        ));
    }
    Ok(())
}

/// Runs the round trip of one DEX file in `work`, returning what differs.
fn round_trip(file: &common::DexFile, work: &Path, java: &Path, cp: &str) -> Result<(), String> {
    std::fs::create_dir_all(work).unwrap();
    let dex = file.dex();
    let ours = work.join("dexrs");
    let summary = write_dex(&dex, &ours, Options::default()).map_err(|e| e.to_string())?;
    if let Some((idx, e)) = summary.failed.first() {
        return Err(format!("dex-rs cannot disassemble class {idx:?}: {e}"));
    }
    let original = work.join("original.dex");
    // A version 041 container is written whole; baksmali reads its first
    // section.
    std::fs::write(&original, &file.bytes).unwrap();
    let assembled = work.join("roundtrip.dex");
    let api = api_for(dex.version().number()).to_string();
    run(
        java,
        cp,
        &[
            "com.android.tools.smali.smali.Main",
            "assemble",
            "--api",
            &api,
            "-o",
            assembled.to_str().unwrap(),
            ours.to_str().unwrap(),
        ],
    )?;
    if !assembled.is_file() {
        return Err("smali wrote no file".into());
    }
    for (dex_file, dir) in [
        (&original, "baksmali-original"),
        (&assembled, "baksmali-roundtrip"),
    ] {
        run(
            java,
            cp,
            &[
                "com.android.tools.smali.baksmali.Main",
                "d",
                "--sequential-labels",
                "-o",
                work.join(dir).to_str().unwrap(),
                dex_file.to_str().unwrap(),
            ],
        )?;
    }
    let normalize_tree = |dir: &str| -> std::collections::BTreeMap<PathBuf, String> {
        common::read_tree(&work.join(dir))
            .into_iter()
            .map(|(path, text)| (path, normalize(&text)))
            .collect()
    };
    let expected = normalize_tree("baksmali-original");
    let actual = normalize_tree("baksmali-roundtrip");
    if expected.is_empty() {
        return Err("baksmali wrote nothing for the original".into());
    }
    let mut problems = Vec::new();
    for (path, text) in &expected {
        match actual.get(path) {
            None => problems.push(format!("{}: missing after the round trip", path.display())),
            Some(other) if other != text => problems.push(format!(
                "{}: differs after the round trip\n{}",
                path.display(),
                common::first_difference(text, other)
            )),
            Some(_) => {}
        }
    }
    for path in actual.keys() {
        if !expected.contains_key(path) {
            problems.push(format!("{}: only after the round trip", path.display()));
        }
    }
    if problems.is_empty() {
        Ok(())
    } else {
        Err(problems.join("\n"))
    }
}

#[test]
fn normalisation_renumbers_call_sites_and_drops_default_values() {
    let text = "invoke-custom {}, call_site_7(\"a\")@X\ninvoke-custom {}, call_site_2(\"b\")@X\n\
                invoke-custom {}, call_site_7(\"a\")@X\n.field public static Z:Z = false\n\
                .field public static I:I = 0x1\n";
    assert_eq!(
        normalize(text),
        "invoke-custom {}, call_site_#0(\"a\")@X\ninvoke-custom {}, call_site_#1(\"b\")@X\n\
         invoke-custom {}, call_site_#0(\"a\")@X\n.field public static Z:Z\n\
         .field public static I:I = 0x1\n"
    );
}

#[test]
fn smali_reassembles_every_fixture_into_an_equivalent_file() {
    let Some(java) = common::java() else {
        println!("skipping the smali round trip: no `java` on PATH (set JAVA)");
        return;
    };
    let Some(cp) = common::smali_cp() else {
        println!("skipping the smali round trip: smali jars not found (set SMALI_CP or JADX_LIB)");
        return;
    };
    let files = common::dex_files();
    let root = std::env::temp_dir().join(format!("dexrs-smali-roundtrip-{}", std::process::id()));
    let next = AtomicUsize::new(0);
    let failures = Mutex::new(Vec::new());
    let workers = std::thread::available_parallelism()
        .map_or(4, std::num::NonZeroUsize::get)
        .clamp(1, 8);
    std::thread::scope(|s| {
        for _ in 0..workers {
            s.spawn(|| {
                loop {
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    let Some(file) = files.get(i) else { break };
                    let work = root.join(&file.ref_name);
                    match round_trip(file, &work, &java, &cp) {
                        Ok(()) => {
                            let _ = std::fs::remove_dir_all(&work);
                        }
                        Err(e) => failures.lock().unwrap().push(format!(
                            "{} (kept in {}):\n{e}",
                            file.ref_name,
                            work.display()
                        )),
                    }
                }
            });
        }
    });
    let failures = failures.into_inner().unwrap();
    println!(
        "smali round trip: {} of {} DEX files equal after the round trip",
        files.len() - failures.len(),
        files.len()
    );
    assert!(files.len() >= 70, "only {} DEX files", files.len());
    if failures.is_empty() {
        let _ = std::fs::remove_dir_all(&root);
    }
    assert!(failures.is_empty(), "{}", failures.join("\n\n"));
}

/// The helper's own test (`common/mod.rs`), run here once.
#[test]
fn common_lines_counts_the_longest_common_subsequence() {
    assert_eq!(common::common_lines("a\nb\nc\n", "a\nb\nc\n"), (3, 3, 3));
    assert_eq!(common::common_lines("a\nb\nc\n", "a\nc\n"), (2, 3, 2));
    assert_eq!(common::common_lines("a\nb\n", "x\ny\n"), (0, 2, 2));
    assert_eq!(common::common_lines("", "a\n"), (0, 0, 1));
    assert_eq!(common::common_lines("a\nb\nc\nd\n", "b\nx\nd\n"), (2, 4, 3));
}
