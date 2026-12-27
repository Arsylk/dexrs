//! Every class file of the oracle corpora parses: each `.class` entry of
//! the SDK's `android.jar`, each `.class` of the running JDK's
//! `java.base.jmod`, and each `.sig` entry of its `lib/ct.sym` (the inputs
//! of `dexrs classset`). Skips with a printed reason when an input is
//! missing; `javap_oracle.rs` compares what is read.

// Tests assert on inputs they read themselves; the counts are printed on purpose so
// `--nocapture` shows them.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::print_stdout,
    clippy::print_stderr
)]

use super::common;

use std::time::Instant;

use common::{ClassEntry, Jdk, android_jar, ct_sym, java_base};
use dexrs_classfile::{ClassFile, CpEntry};

/// Parses every entry and checks every string is well-formed modified
/// UTF-8; returns the error lines.
fn parse_all(label: &str, entries: &[ClassEntry]) -> Vec<String> {
    let started = Instant::now();
    let mut errors = Vec::new();
    let (mut members, mut bytes) = (0usize, 0usize);
    for e in entries {
        bytes += e.bytes.len();
        match ClassFile::parse(&e.bytes) {
            Ok(cf) => {
                members += cf.fields().len() + cf.methods().len();
                for (i, entry) in cf.pool().entries() {
                    if let CpEntry::Utf8(u) = entry {
                        if let Err(err) = u.validate() {
                            errors.push(format!("{label}:{}: pool {i}: {err}", e.name));
                        }
                    }
                }
            }
            Err(err) => errors.push(format!("{label}:{}: {err}", e.name)),
        }
    }
    println!(
        "{label}: {} class files ({} KiB, {members} members) parsed in {:.2}s, {} errors",
        entries.len(),
        bytes / 1024,
        started.elapsed().as_secs_f64(),
        errors.len()
    );
    errors
}

#[test]
fn every_corpus_class_parses() {
    let mut inputs = vec![("android.jar", android_jar())];
    match Jdk::find() {
        Ok(jdk) => {
            inputs.push(("java.base", java_base(&jdk)));
            inputs.push(("ct.sym", ct_sym(&jdk)));
        }
        Err(why) => println!("skipped the JDK corpora: {why}"),
    }
    let mut errors = Vec::new();
    for (label, entries) in inputs {
        match entries {
            Ok(entries) => errors.extend(parse_all(label, &entries)),
            Err(why) => println!("skipped {label}: {why}"),
        }
    }
    assert!(errors.is_empty(), "{}", errors.join("\n"));
}
