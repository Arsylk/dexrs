//! `Printer::write_method` writes exactly the block baksmali writes for a method inside
//! its class: for every class of every fixture with a reference disassembly, every
//! method's first definition in the class data is printed alone and compared with the
//! matching `.method` ... `.end method` block of `fixtures/ref/<name>.baksmali/`.
//!
//! The reference lists one block per method entry of the class data, direct methods
//! then virtual ones, a repeated entry commented out, so the n-th block of a class file
//! belongs to the n-th entry.

#![allow(clippy::print_stdout, clippy::unwrap_used, clippy::panic)]

mod common;

use std::collections::{BTreeMap, HashSet};
use std::path::PathBuf;

use dexrs_format::{ClassDefIdx, MethodIdx};
use dexrs_smali::{ClassFiles, Error, Options, Printer};

/// The method blocks of a class file, in order: from a `.method` line to its
/// `.end method` line, both included, commented out or not.
fn blocks(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut current: Option<String> = None;
    for line in text.split_inclusive('\n') {
        let bare = line.trim_end_matches('\n');
        if current.is_none() && (bare.starts_with(".method ") || bare.starts_with("# .method ")) {
            current = Some(String::new());
        }
        if let Some(block) = current.as_mut() {
            block.push_str(line);
            if bare == ".end method" || bare == "# .end method" {
                out.extend(current.take());
            }
        }
    }
    out
}

/// The method entries of class `idx` in class-data order: direct, then virtual.
fn entries(dex: &dexrs_format::Dex<'_>, idx: ClassDefIdx) -> Vec<MethodIdx> {
    let def = dex.class_def(idx).unwrap();
    let Some(data) = dex.class_data(&def).unwrap() else {
        return Vec::new();
    };
    data.direct_methods()
        .chain(data.virtual_methods())
        .map(|m| m.unwrap().method_idx)
        .collect()
}

#[test]
fn every_method_block_matches_the_baksmali_reference() {
    let mut failures = Vec::new();
    let mut compared = 0usize;
    let mut classes = 0usize;
    for file in common::dex_files() {
        let reference = common::reference_tree(&file.ref_name);
        let dex = file.dex();
        let mut printer = Printer::new(&dex, Options::default());
        let mut names = ClassFiles::new(false);
        let all: Vec<ClassDefIdx> = dex.class_defs().entries().map(|(idx, _)| idx).collect();
        let paths: Vec<Option<PathBuf>> = names.reserve(&dex, &all);
        let mut per_file = 0usize;
        for (&idx, path) in all.iter().zip(paths) {
            let Some(expected) = path.as_ref().and_then(|p| reference.get(p)) else {
                continue;
            };
            classes += 1;
            let want = blocks(expected);
            let listed = entries(&dex, idx);
            if want.len() != listed.len() {
                failures.push(format!(
                    "{} {:?}: {} blocks in the reference, {} method entries",
                    file.ref_name,
                    path,
                    want.len(),
                    listed.len()
                ));
                continue;
            }
            let mut seen = HashSet::new();
            for (method, block) in listed.iter().zip(&want) {
                if !seen.insert(*method) {
                    continue;
                }
                let mut text = String::new();
                match printer.write_method(idx, *method, &mut text) {
                    Ok(()) if text == *block => {}
                    Ok(()) => failures.push(format!(
                        "{} {:?} method@{}:\n{}",
                        file.ref_name,
                        path,
                        method.0,
                        common::first_difference(block, &text)
                    )),
                    Err(e) => failures.push(format!(
                        "{} {:?} method@{}: {e}",
                        file.ref_name, path, method.0
                    )),
                }
                compared += 1;
                per_file += 1;
            }
        }
        println!("{:40} {per_file:6} methods", file.ref_name);
    }
    println!("total: {compared} methods of {classes} classes");
    assert!(compared > 8000, "only {compared} methods compared");
    assert!(
        failures.is_empty(),
        "{} differences:\n{}",
        failures.len(),
        failures.join("\n")
    );
}

#[test]
fn a_method_the_class_does_not_list_is_an_error() {
    let file = common::dex_files()
        .into_iter()
        .find(|f| f.ref_name == "java-trycatch")
        .unwrap();
    let dex = file.dex();
    let mut printer = Printer::new(&dex, Options::default());
    // Find a class and a method index that it does not list, with every method of the
    // class printable.
    let classes: BTreeMap<ClassDefIdx, Vec<MethodIdx>> = dex
        .class_defs()
        .entries()
        .map(|(idx, _)| (idx, entries(&dex, idx)))
        .collect();
    let (&class, listed) = classes.iter().find(|(_, m)| !m.is_empty()).unwrap();
    let foreign = (0..u32::MAX)
        .map(MethodIdx)
        .find(|m| !listed.contains(m))
        .unwrap();
    let mut text = String::new();
    let e = printer.write_method(class, foreign, &mut text).unwrap_err();
    assert!(
        matches!(
            e,
            Error::Malformed {
                what: "the class data does not list the method",
                ..
            }
        ),
        "{e}"
    );
    assert!(text.is_empty(), "nothing is written: {text}");
    // The printer stays usable: the class's own methods still print, alone and in the
    // whole class.
    let mut text = String::new();
    let first = listed.first().copied().unwrap();
    printer.write_method(class, first, &mut text).unwrap();
    assert!(text.starts_with(".method ") && text.ends_with(".end method\n"));
    let whole = printer.class_text(class).unwrap();
    assert!(whole.contains(&text));
}
