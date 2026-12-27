//! The program model against `tools/refmodel`, the reference model over the
//! `dex-mcp` engine: class lines with superclass and interfaces, the
//! subclass and implementer sets they imply, and the number of referencing
//! instructions of every method, field, string and type.
//!
//! On the fixtures the model's listing must equal the committed reference
//! `fixtures/ref/<name>.refmodel.txt` (gzipped for the `external-*` set).
//! On the real applications of `DEXRS_APKS` (`apk_refmodel_diff`, ignored by
//! default) the tool is built and run at test time.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    clippy::print_stdout,
    clippy::print_stderr,
    reason = "tests fail by panicking on the inputs they chose and report what they compared"
)]

use super::common;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Instant;

use dexrs_model::Program;
use dexrs_testkit::{find_ref, read_ref, real_apks, require_fixtures, workspace_root};

/// The subclass and implementer sets the class lines of a listing imply,
/// keyed by supertype descriptor, from the first line of every class (the
/// definition that wins, as in ART).
fn sets_of_listing(
    listing: &str,
) -> (BTreeMap<String, Vec<String>>, BTreeMap<String, Vec<String>>) {
    let mut seen = std::collections::HashSet::new();
    let mut subs: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut impls: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for line in listing.lines() {
        let Some(rest) = line.strip_prefix("class ") else {
            continue;
        };
        let mut parts = rest.split(' ');
        let class = parts.next().unwrap().to_owned();
        let sup = parts.next().unwrap().strip_prefix("super=").unwrap();
        let ifaces = parts.next().unwrap().strip_prefix("ifaces=").unwrap();
        if !seen.insert(class.clone()) {
            continue;
        }
        if sup != "-" {
            subs.entry(sup.to_owned()).or_default().push(class.clone());
        }
        if ifaces != "-" {
            let mut list: Vec<&str> = ifaces.split(',').collect();
            list.sort_unstable();
            list.dedup();
            for i in list {
                impls.entry(i.to_owned()).or_default().push(class.clone());
            }
        }
    }
    for v in subs.values_mut().chain(impls.values_mut()) {
        v.sort();
    }
    (subs, impls)
}

/// The same sets from the model's hierarchy.
fn sets_of_model(
    program: &Program<'_>,
) -> (BTreeMap<String, Vec<String>>, BTreeMap<String, Vec<String>>) {
    let s = program.symbols();
    let name = |t| {
        let mut out = String::new();
        common::escape(&mut out, &common::type_key(s, t));
        out
    };
    let mut subs = BTreeMap::new();
    let mut impls = BTreeMap::new();
    for t in s.type_ids() {
        let of = |ids: &[dexrs_model::ClassId]| {
            let mut v: Vec<String> = ids
                .iter()
                .map(|&c| name(program.class_by_id(c).ty))
                .collect();
            v.sort();
            v
        };
        if !program.subclasses(t).is_empty() {
            subs.insert(name(t), of(program.subclasses(t)));
        }
        if !program.implementers(t).is_empty() {
            impls.insert(name(t), of(program.implementers(t)));
        }
    }
    (subs, impls)
}

/// Compares the model of `entries` with a refmodel listing; the
/// differences, at most `limit` shown, and the lines compared.
fn compare(
    context: &str,
    expected: &str,
    program: &Program<'_>,
    limit: usize,
) -> (usize, Vec<String>, usize) {
    let actual = common::refmodel_listing(program);
    let (mut count, mut shown) = common::diff_listings(expected, &actual, limit);
    let (want_subs, want_impls) = sets_of_listing(expected);
    let (have_subs, have_impls) = sets_of_model(program);
    for (what, want, have) in [
        ("subclasses", &want_subs, &have_subs),
        ("implementers", &want_impls, &have_impls),
    ] {
        if want != have {
            count += 1;
            let keys: Vec<&String> = want
                .keys()
                .chain(have.keys())
                .filter(|k| want.get(*k) != have.get(*k))
                .take(3)
                .collect();
            for k in keys {
                shown.push(format!(
                    "{what} of {k}: refmodel {:?}, model {:?}",
                    want.get(k),
                    have.get(k)
                ));
            }
        }
    }
    for line in &mut shown {
        *line = format!("{context}: {line}");
    }
    (count, shown, expected.lines().count())
}

#[test]
fn fixtures_match_the_refmodel_references() {
    let mut missing = Vec::new();
    let mut compared = 0usize;
    let mut lines = 0usize;
    let mut failures = Vec::new();
    for fixture in require_fixtures() {
        let Some(path) = find_ref(&fixture.name, ".refmodel.txt") else {
            missing.push(fixture.name.clone());
            continue;
        };
        let expected = String::from_utf8(read_ref(&path)).expect("a refmodel listing is ASCII");
        let artifact = common::open(&fixture.path);
        let entries = common::entries(&artifact);
        let program = common::build(&entries);
        let (n, shown, compared_lines) = compare(&fixture.name, &expected, &program, 10);
        if n > 0 {
            failures.push(format!(
                "{}: {n} differences\n  {}",
                fixture.name,
                shown.join("\n  ")
            ));
        }
        compared += 1;
        lines += compared_lines;
    }
    if !missing.is_empty() {
        eprintln!(
            "no refmodel reference for {} fixtures, not compared: {} \
             (tools/refmodel/regen-fixtures.sh writes them)",
            missing.len(),
            missing.join(", ")
        );
    }
    println!("{compared} fixtures, {lines} lines compared with tools/refmodel");
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn a_framework_set_changes_nothing_the_reference_model_compares() {
    // Framework classes are no definitions and have no code: the class
    // lines, the subclass and implementer sets and every count stay.
    let set = common::small_platform();
    let mut failures = Vec::new();
    let mut compared = 0;
    for fixture in require_fixtures() {
        let Some(path) = find_ref(&fixture.name, ".refmodel.txt") else {
            continue;
        };
        let expected = String::from_utf8(read_ref(&path)).unwrap();
        let artifact = common::open(&fixture.path);
        let entries = common::entries(&artifact);
        let program = common::build_with(&entries, &set);
        let (n, shown, _) = compare(&fixture.name, &expected, &program, 5);
        if n > 0 {
            failures.push(format!(
                "{}: {n} differences\n  {}",
                fixture.name,
                shown.join("\n  ")
            ));
        }
        compared += 1;
    }
    println!("{compared} fixtures compared with a framework set joined");
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn the_comparison_notices_a_difference() {
    let fixture = require_fixtures()
        .into_iter()
        .find(|f| f.name == "external-multidex")
        .expect("external-multidex fixture");
    let artifact = common::open(&fixture.path);
    let entries = common::entries(&artifact);
    let program = common::build(&entries);
    let listing = common::refmodel_listing(&program);
    assert_eq!(compare("same", &listing, &program, 5).0, 0);
    // One count off, one class line gone, a superclass changed.
    let changed = listing.replacen(" 1\n", " 2\n", 1);
    assert!(compare("count", &changed, &program, 5).0 > 0);
    let first_class = listing.lines().next().unwrap();
    let without = listing.replacen(&format!("{first_class}\n"), "", 1);
    assert!(compare("class", &without, &program, 5).0 > 0);
    let resuper = listing.replacen("super=Ljava/lang/Object;", "super=Lfixtures/Arith;", 1);
    let (n, shown, _) = compare("super", &resuper, &program, 5);
    assert!(
        n >= 2,
        "a changed superclass changes a line and the subclass sets: {shown:?}"
    );
}

/// Builds `tools/refmodel` with the Go command `go` into this test's
/// scratch directory, without network access.
fn build_refmodel(go: &str) -> PathBuf {
    let dir = workspace_root().join("tools").join("refmodel");
    let out = Path::new(env!("CARGO_TARGET_TMPDIR")).join("refmodel");
    let result = Command::new(go)
        .arg("build")
        .arg("-o")
        .arg(&out)
        .arg(".")
        .current_dir(&dir)
        .env("GOWORK", "off")
        .env("GOFLAGS", "-mod=readonly")
        .env("GOPROXY", "off")
        .output();
    let output = match result {
        Ok(output) => output,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => panic!(
            "no `{go}` on PATH to build the reference model tools/refmodel, so the real \
             applications cannot be compared with it: install Go (the version \
             tools/refmodel/go.mod names), or leave this test out with `--skip apk_refmodel_diff`"
        ),
        Err(e) => panic!("cannot run {go}: {e}"),
    };
    assert!(
        output.status.success(),
        "go build failed in {}:\n{}{}",
        dir.display(),
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    out
}

#[test]
#[should_panic(expected = "no `dexrs-no-such-go` on PATH")]
fn the_reference_model_needs_go() {
    build_refmodel("dexrs-no-such-go");
}

#[test]
#[ignore = "needs DEXRS_APKS and the go tool; run by scripts/check.sh --apk"]
fn apk_refmodel_diff() {
    let apks = real_apks();
    assert!(!apks.is_empty(), "DEXRS_APKS names no application");
    let t = Instant::now();
    let tool = build_refmodel("go");
    println!(
        "built {} in {:.1} s",
        tool.display(),
        t.elapsed().as_secs_f64()
    );
    let mut failures = Vec::new();
    for apk in &apks {
        let context = apk.display().to_string();
        let out = Path::new(env!("CARGO_TARGET_TMPDIR")).join("apk.refmodel.txt");
        let t = Instant::now();
        let status = Command::new(&tool)
            .arg("-o")
            .arg(&out)
            .arg(apk)
            .status()
            .unwrap_or_else(|e| panic!("run {}: {e}", tool.display()));
        assert!(status.success(), "{} failed on {context}", tool.display());
        let tool_time = t.elapsed();
        let expected = std::fs::read_to_string(&out).unwrap();
        let t = Instant::now();
        let artifact = common::open(apk);
        let entries = common::entries(&artifact);
        let program = common::build(&entries);
        let model_time = t.elapsed();
        let t = Instant::now();
        let (n, shown, lines) = compare(&context, &expected, &program, 20);
        println!(
            "{context}: {} DEX files, {} classes, {lines} lines; refmodel {:.2} s, model {:.2} s, \
             compared in {:.2} s; {n} differences",
            program.dex_count(),
            program.class_count(),
            tool_time.as_secs_f64(),
            model_time.as_secs_f64(),
            t.elapsed().as_secs_f64()
        );
        if n > 0 {
            failures.push(format!(
                "{context}: {n} differences\n  {}",
                shown.join("\n  ")
            ));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
