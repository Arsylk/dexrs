//! (apk) The real applications named by `DEXRS_APKS`: every class of every
//! DEX file disassembles without an error, and the text equals baksmali's
//! (`baksmali d --sequential-labels` of each DEX entry) file for file.
//! Prints the number of classes and lines and the time spent. Ignored by
//! default; run by `scripts/check.sh --apk`. The comparison with baksmali
//! needs `java` and the smali jars (see `tests/roundtrip.rs`); without them
//! it prints why and checks only that every class disassembles.

// The timings are printed on purpose; failures panic with the class and the error.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    clippy::print_stdout
)]

mod common;

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::process::Command;
use std::time::Instant;

use dexrs_container::Artifact;
use dexrs_smali::{ClassFiles, Options, Printer};

#[test]
#[ignore = "needs the real applications of DEXRS_APKS"]
fn apk_every_class_disassembles_as_baksmali_does() {
    let apks = dexrs_testkit::real_apks();
    if apks.is_empty() {
        println!("DEXRS_APKS names no application; nothing to do");
        return;
    }
    let tools = common::java().zip(common::smali_cp());
    if tools.is_none() {
        println!("no java or smali jars: checking only that every class disassembles");
    }
    let scratch = std::env::temp_dir().join(format!("dexrs-smali-apk-{}", std::process::id()));
    let mut failures = Vec::new();
    let mut compared = 0u64;
    for path in apks {
        let started = Instant::now();
        let artifact = Artifact::open(&path).unwrap();
        let entries = artifact.dex_entries().unwrap();
        let (mut classes, mut lines, mut bytes) = (0u64, 0u64, 0u64);
        let mut texts: Vec<BTreeMap<PathBuf, String>> = Vec::new();
        for entry in &entries {
            let dex = entry.open().unwrap();
            let mut printer = Printer::new(&dex, Options::default());
            let mut names = ClassFiles::new(false);
            let mut ours = BTreeMap::new();
            let defs: Vec<_> = dex.class_defs().entries().map(|(idx, _)| idx).collect();
            let paths = names.reserve(&dex, &defs);
            for (&idx, rel) in defs.iter().zip(paths) {
                let def = dex.class_def(idx).unwrap();
                let descriptor = dex.type_desc(def.class).unwrap();
                match printer.class_text(idx) {
                    Ok(text) => {
                        classes += 1;
                        lines += text.lines().count() as u64;
                        bytes += text.len() as u64;
                        if let Some(rel) = rel {
                            ours.insert(rel, text);
                        }
                    }
                    Err(e) => failures.push(format!(
                        "{} {entry} {}: {e}",
                        path.display(),
                        descriptor.to_string_lossy()
                    )),
                }
            }
            texts.push(ours);
        }
        println!(
            "{}: {} DEX files, {classes} classes, {lines} lines, {} MiB of smali in {:.2?}",
            path.display(),
            entries.len(),
            bytes >> 20,
            started.elapsed()
        );
        let Some((java, cp)) = &tools else { continue };
        for (entry, ours) in entries.iter().zip(&texts) {
            // baksmali reads the first section of a container only.
            if entry.section() != 0 {
                continue;
            }
            let out = scratch.join(entry.index().to_string());
            let input = if artifact.zip().is_some() {
                format!("{}/{}", path.display(), entry.name())
            } else {
                path.display().to_string()
            };
            let status = Command::new(java)
                .args(["-cp", cp, "com.android.tools.smali.baksmali.Main", "d"])
                .args(["--sequential-labels", "-o", out.to_str().unwrap(), &input])
                .output()
                .unwrap();
            assert!(status.status.success(), "baksmali failed on {input}");
            let theirs = common::read_tree(&out);
            for (rel, text) in &theirs {
                compared += 1;
                match ours.get(rel) {
                    Some(mine) if mine == text => {}
                    Some(mine) => failures.push(format!(
                        "{input} {}: differs from baksmali\n{}",
                        rel.display(),
                        common::first_difference(text, mine)
                    )),
                    None => failures.push(format!("{input} {}: not written", rel.display())),
                }
            }
            if theirs.len() != ours.len() {
                failures.push(format!(
                    "{input}: baksmali wrote {} classes, dex-rs {}",
                    theirs.len(),
                    ours.len()
                ));
            }
            let _ = std::fs::remove_dir_all(&out);
        }
    }
    let _ = std::fs::remove_dir_all(&scratch);
    println!("{compared} classes compared with baksmali");
    assert!(
        failures.is_empty(),
        "{} failures:\n{}",
        failures.len(),
        failures
            .iter()
            .take(50)
            .cloned()
            .collect::<Vec<_>>()
            .join("\n")
    );
}
