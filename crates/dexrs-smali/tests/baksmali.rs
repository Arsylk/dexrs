//! Every class of every fixture, disassembled by dex-rs, equals baksmali's
//! reference disassembly (`baksmali d --sequential-labels`, recorded under
//! `fixtures/ref/<name>.baksmali/`).
//!
//! The classes are matched by file path, so the test also checks that
//! [`dexrs_smali::ClassFiles`] names every class's file as baksmali does.
//! Each class is compared line by line; the report gives the match rate of
//! every fixture (lines in common, by the longest common subsequence, over
//! the lines of the reference) and the first difference of every class that
//! differs. Every fixture must match 100%, the `smali-*` set included, which
//! the task requires at least.
//!
//! The comparison is exact: no normalisation is applied, and no difference
//! is allowed. The differences from baksmali that the crate documents
//! (backticks around the names with spaces that baksmali writes bare in
//! three places) do not occur in the corpus.

// The match rates are printed on purpose; tests assert on fixtures they read themselves.
#![allow(clippy::print_stdout, clippy::unwrap_used, clippy::cast_precision_loss)]

mod common;

use std::collections::BTreeMap;
use std::path::PathBuf;

use dexrs_smali::{ClassFiles, Options, Printer};

#[test]
fn every_class_matches_the_baksmali_reference() {
    let mut failures = Vec::new();
    let mut total_lines = 0usize;
    let mut total_common = 0usize;
    let mut total_classes = 0usize;
    let mut files = 0usize;
    for file in common::dex_files() {
        files += 1;
        let reference = common::reference_tree(&file.ref_name);
        let dex = file.dex();
        let mut printer = Printer::new(&dex, Options::default());
        let mut names = ClassFiles::new(false);
        let mut ours: BTreeMap<PathBuf, String> = BTreeMap::new();
        let classes: Vec<_> = dex.class_defs().entries().map(|(idx, _)| idx).collect();
        let paths = names.reserve(&dex, &classes);
        for (&idx, path) in classes.iter().zip(paths) {
            let path = path.unwrap();
            match printer.class_text(idx) {
                Ok(text) => {
                    ours.insert(path, text);
                }
                Err(e) => failures.push(format!(
                    "{} {}: cannot disassemble: {e}",
                    file.ref_name,
                    path.display()
                )),
            }
        }
        let mut lines = 0usize;
        let mut same = 0usize;
        for (path, expected) in &reference {
            total_classes += 1;
            let Some(actual) = ours.get(path) else {
                failures.push(format!("{} {}: no class", file.ref_name, path.display()));
                lines += expected.lines().count();
                continue;
            };
            let (common_lines, n, _) = common::common_lines(expected, actual);
            lines += n;
            same += common_lines;
            if expected != actual {
                failures.push(format!(
                    "{} {}: {} of {} lines match\n{}",
                    file.ref_name,
                    path.display(),
                    common_lines,
                    n,
                    common::first_difference(expected, actual)
                ));
            }
        }
        for path in ours.keys() {
            if !reference.contains_key(path) {
                failures.push(format!(
                    "{} {}: no reference file",
                    file.ref_name,
                    path.display()
                ));
            }
        }
        total_lines += lines;
        total_common += same;
        println!(
            "{:40} {:5} classes {:8} lines {:8.4}%",
            file.ref_name,
            reference.len(),
            lines,
            100.0 * same as f64 / lines.max(1) as f64
        );
    }
    println!(
        "total: {files} DEX files, {total_classes} classes, {total_common} of {total_lines} lines \
         ({:.4}%)",
        100.0 * total_common as f64 / total_lines.max(1) as f64
    );
    assert!(
        files >= 70 && total_classes >= 850,
        "{files} files, {total_classes} classes"
    );
    assert!(
        failures.is_empty(),
        "{} differences:\n{}",
        failures.len(),
        failures.join("\n")
    );
}
