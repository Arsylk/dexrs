//! Self-tests of `tools/javacheck`, the oracle tooling of `docs/DECOMPILE.md` §13 that needs
//! no decompiler.
//!
//! - `parse` reports syntax errors with UTF-16 positions, per unit.
//! - `compile` runs javac with the §13.2 options and, under the FLOW stop policy, reports
//!   flow errors (definite assignment, unreachable code, missing return, unreported
//!   exceptions) together with attribution errors.
//! - `exec` on two identical copies of each Java fixture set's original classes (compiled
//!   with the fixture command, per-method constants and signatures read from the set's d8
//!   debug DEX file) reports no difference; it prints the calls executed, nondeterministic
//!   and original-diverges per set, and how many subjects the domain can call.
//! - `exec` on a deliberately mutated copy reports the difference, and only it.
//! - `exec` on a scratch set covers the rest of §13.3: missing subjects, fallback-reached
//!   (thrown by the call, by a returned lambda while it is applied, and by static
//!   initialisers of member classes, on every tuple) and fallback-tainted calls, removed
//!   units, nondeterminism, timeouts of the original (restart) and of the recompiled side
//!   (re-run, and the failure limit that abandons a subject hanging on every tuple),
//!   standard output, static state, argument state, `StringBuilder` text, the tuple budget,
//!   the coverage counts, drivers and classes defined only in R.
//! - `exec` on a set with a class that cannot be loaded runs the rest of the set, reports
//!   members R lacks although the domain cannot call them, and keeps its time budget; the
//!   Rust side's own timeout kills a run that takes too long.
//! - `exec` offers the original only what it can receive: no `Proxy` of an interface the
//!   original seals (java17's `Shapes.describe(Shapes$Shape)` against its unsealed
//!   recompilation, and a functional value applied to such a parameter).
//! - `exec` compares a receiver or an argument the original cannot build (`build-failed`)
//!   like any other outcome: a recompiled constructor that no longer guards
//!   re-instantiation is a difference in either direction, and the same failure on both
//!   sides is an executed call without one.
//! - `javacheck serve` answers `parse` and `compile` of every Java fixture set, `exec` over
//!   all of them and `probe` records on their classes with the JSON a one-shot process
//!   prints, byte for byte but for `elapsed_ms`; its input errors and timeouts read as the
//!   one-shot ones, and a server killed at a timeout is replaced. The classes `compile`
//!   writes are alike byte for byte in both modes. The test runs on a pool of its own.
//! - javac ending abnormally (its own `StackOverflowError`, which it catches and reports no
//!   error for) is an internal error in both modes, and the server it happened in is
//!   retired.
//! - the server pool keeps no more idle servers than its cap and stops those idle past its
//!   limit.
//!
//! Every test skips, saying why, when the machine has no JDK 17 or newer.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    clippy::print_stdout,
    clippy::print_stderr,
    reason = "tests fail by panicking on the inputs they chose and report what they measured"
)]

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use dexrs_container::Artifact;
use dexrs_format::{Dex, EncodedValue, TypeIdx};
use dexrs_insn::{Format, Payload, RefKind, insns};
use dexrs_testkit::{
    Javacheck, JavacheckMode, JsonValue, ScratchDir, compile_java_fixture, copy_tree,
    fixture_set_flags, fixtures_dir, java_fixture_sets, java_fixture_sources, javacheck_or_skip,
};

// ---------------------------------------------------------------------------------------------
// Helpers

fn run(tool: &Javacheck, command: &str, input: &JsonValue) -> JsonValue {
    tool.run(command, input)
        .unwrap_or_else(|e| panic!("javacheck {command}: {e}"))
}

/// [`run`] that fails the test after `secs` seconds instead of waiting on a run that hangs.
fn run_within(tool: &Javacheck, command: &str, input: &JsonValue, secs: u64) -> JsonValue {
    tool.run_with_timeout(command, input, Duration::from_secs(secs))
        .unwrap_or_else(|e| panic!("javacheck {command}: {e}"))
}

fn num(v: &JsonValue, key: &str) -> u64 {
    v.get(key)
        .and_then(JsonValue::as_u64)
        .unwrap_or_else(|| panic!("no number {key} in {}", v.to_json()))
}

fn text(v: &JsonValue, key: &str) -> String {
    v.get(key)
        .and_then(JsonValue::as_string)
        .unwrap_or_else(|| panic!("no string {key} in {}", v.to_json()))
}

fn path_str(p: &Path) -> String {
    p.to_str()
        .unwrap_or_else(|| panic!("non-UTF-8 path {}", p.display()))
        .to_string()
}

fn javac(tool: &Javacheck, args: &[&str], sources: &[PathBuf], out: &Path) {
    let result = std::process::Command::new(&tool.jdk().javac)
        .args(args)
        .arg("-d")
        .arg(out)
        .args(sources)
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "javac: {}",
        String::from_utf8_lossy(&result.stderr)
    );
}

fn write(path: &Path, text: &str) -> PathBuf {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
    path.to_path_buf()
}

#[allow(
    clippy::cast_precision_loss,
    reason = "a percentage of counts far below 2^52"
)]
fn percent(part: u64, whole: u64) -> f64 {
    100.0 * part as f64 / whole.max(1) as f64
}

fn print_version(tool: &Javacheck) {
    println!(
        "javacheck runs on JDK {} ({}, {})",
        text(tool.version(), "version"),
        text(tool.version(), "vendor"),
        text(tool.version(), "home")
    );
}

/// The set of a run's result by name.
fn set<'a>(result: &'a JsonValue, name: &str) -> &'a JsonValue {
    result
        .get("sets")
        .unwrap()
        .items()
        .iter()
        .find(|s| s.get("name").and_then(JsonValue::as_string).as_deref() == Some(name))
        .unwrap_or_else(|| panic!("no set {name}"))
}

/// The summary of subject `name` (any descriptor when `descriptor` is empty).
fn subject<'a>(set: &'a JsonValue, class: &str, name: &str) -> &'a JsonValue {
    set.get("subjects")
        .unwrap()
        .items()
        .iter()
        .find(|s| text(s, "class") == class && text(s, "name") == name)
        .unwrap_or_else(|| panic!("no subject {class}.{name}"))
}

// ---------------------------------------------------------------------------------------------
// Constants and signatures of the methods of a DEX file, as the exec input carries them

fn class_name(desc: &str) -> Option<String> {
    desc.strip_prefix('L')
        .and_then(|d| d.strip_suffix(';'))
        .map(|d| d.replace('/', "."))
}

fn type_desc(dex: &Dex<'_>, idx: TypeIdx) -> String {
    dex.type_desc(idx).unwrap().to_string_lossy().into_owned()
}

/// One `methods` entry per method with code: its integer constants (literal operands and
/// switch keys), its char constants (the integer constants that are UTF-16 units, for a
/// method with a `char` parameter), its string constants and its generic signature.
fn dex_methods(path: &Path) -> Vec<JsonValue> {
    let artifact = Artifact::open(path).unwrap();
    let entries = artifact.dex_entries().unwrap();
    let mut out = Vec::new();
    for entry in &entries {
        let dex = entry.open().unwrap();
        for def in &dex.class_defs() {
            let Some(class) = class_name(&type_desc(&dex, def.class)) else {
                continue;
            };
            let Some(data) = dex.class_data(&def).unwrap() else {
                continue;
            };
            let annotations = dex.annotations_directory(&def).unwrap();
            for m in data.methods() {
                let m = m.unwrap();
                let Some(code_off) = m.code_off else {
                    continue;
                };
                let id = dex.method(m.method_idx).unwrap();
                let name = dex.string(id.name).unwrap().to_string_lossy().into_owned();
                let proto = dex.proto(id.proto).unwrap();
                let params: Vec<String> = proto.params.iter().map(|t| type_desc(&dex, t)).collect();
                let descriptor = format!(
                    "({}){}",
                    params.concat(),
                    type_desc(&dex, proto.return_type)
                );
                let code = dex.code(code_off).unwrap();
                let mut ints: Vec<i64> = Vec::new();
                let mut strings: Vec<JsonValue> = Vec::new();
                for insn in insns(code.insns) {
                    let insn = insn.unwrap();
                    if insn.is_payload() {
                        match Payload::of(code.insns, &insn) {
                            Some(Ok(Payload::PackedSwitch(p))) => {
                                ints.extend(p.keys().map(i64::from));
                            }
                            Some(Ok(Payload::SparseSwitch(s))) => {
                                ints.extend(s.keys().map(i64::from));
                            }
                            _ => {}
                        }
                        continue;
                    }
                    if matches!(
                        insn.format(),
                        Format::F11n
                            | Format::F21s
                            | Format::F21h
                            | Format::F31i
                            | Format::F51l
                            | Format::F22b
                            | Format::F22s
                    ) {
                        ints.push(insn.literal());
                    }
                    if let Some((RefKind::String, idx)) = insn.index() {
                        let s = dex.string(dexrs_format::StringIdx(idx)).unwrap();
                        strings.push(JsonValue::String(s.utf16_units().collect()));
                    }
                }
                let mut seen = std::collections::BTreeSet::new();
                ints.retain(|v| seen.insert(*v));
                let chars: Vec<JsonValue> = if params.iter().any(|p| p == "C") {
                    ints.iter()
                        .filter(|v| (0..=0xFFFF).contains(*v))
                        .map(|v| JsonValue::int(*v))
                        .collect()
                } else {
                    Vec::new()
                };
                let mut signature = None;
                if let Some(dir) = &annotations {
                    if let Some(set) = dir.method_annotation_set(m.method_idx).unwrap() {
                        if let Some(a) = set.find(&dex, "Ldalvik/annotation/Signature;").unwrap() {
                            if let Some(EncodedValue::Array(parts)) =
                                a.annotation.element(&dex, "value").unwrap()
                            {
                                let mut s = String::new();
                                for part in &parts {
                                    if let EncodedValue::String(idx) = part.unwrap() {
                                        s.push_str(&dex.string(idx).unwrap().to_string_lossy());
                                    }
                                }
                                signature = Some(s);
                            }
                        }
                    }
                }
                let mut entry = vec![
                    ("class", JsonValue::str(&class)),
                    ("name", JsonValue::str(&name)),
                    ("descriptor", JsonValue::str(&descriptor)),
                    (
                        "ints",
                        JsonValue::Array(ints.iter().map(|v| JsonValue::int(*v)).collect()),
                    ),
                    ("chars", JsonValue::Array(chars)),
                    ("strings", JsonValue::Array(strings)),
                ];
                if let Some(s) = signature {
                    entry.push(("signature", JsonValue::str(&s)));
                }
                out.push(JsonValue::object(entry));
            }
        }
    }
    out
}

// ---------------------------------------------------------------------------------------------
// self-test, parse, compile

#[test]
fn javacheck_self_test_passes() {
    let Some(tool) = javacheck_or_skip("javacheck_self_test_passes") else {
        return;
    };
    print_version(tool);
    let out = tool.command().arg("self-test").output().unwrap();
    let stdout = String::from_utf8_lossy(&out.stdout);
    println!("{stdout}");
    assert!(
        out.status.success(),
        "{stdout}{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(stdout.contains("checks passed"), "{stdout}");
    let usage = tool
        .command()
        .arg("no-such-command")
        .arg("-")
        .output()
        .unwrap();
    assert_eq!(usage.status.code(), Some(2));
    let missing = tool
        .command()
        .arg("parse")
        .arg("/no/such/input.json")
        .output()
        .unwrap();
    assert_eq!(missing.status.code(), Some(1));
}

#[test]
fn parse_reports_syntax_errors_with_utf16_positions() {
    let Some(tool) = javacheck_or_skip("parse_reports_syntax_errors_with_utf16_positions") else {
        return;
    };
    let dir = ScratchDir::new("javacheck-parse");
    // A character outside the BMP (two UTF-16 units, four UTF-8 bytes) ahead of the error.
    let bad_text = "class P {\n  String s = \"\u{1F600}\";\n  void f( { }\n}\n";
    let bad = write(&dir.join("P.java"), bad_text);
    let good = write(&dir.join("Q.java"), "class Q { int f() { return 1; } }\n");
    let out = run(
        tool,
        "parse",
        &JsonValue::object([(
            "sources",
            JsonValue::strs([path_str(&bad), path_str(&good)]),
        )]),
    );
    let units = out.get("units").unwrap().items();
    assert_eq!(units.len(), 2);
    assert_eq!(text(&units[0], "source"), path_str(&bad));
    assert_eq!(units[0].get("ok").and_then(JsonValue::as_bool), Some(false));
    assert_eq!(units[1].get("ok").and_then(JsonValue::as_bool), Some(true));
    let err = &units[0].get("errors").unwrap().items()[0];
    let at = bad_text.find("{ }").unwrap();
    let utf16 = bad_text[..at].encode_utf16().count() as u64;
    assert_eq!(num(err, "position"), utf16, "{}", err.to_json());
    assert_ne!(
        utf16, at as u64,
        "the test needs UTF-16 and byte offsets to differ"
    );
    assert_eq!(num(err, "line"), 3);
    assert_eq!(num(err, "column_utf16"), 11);
    assert_eq!(text(err, "kind"), "ERROR");
    assert!(
        text(err, "code").starts_with("compiler.err."),
        "{}",
        err.to_json()
    );
}

#[test]
fn compile_reports_flow_and_attribution_errors_together() {
    let Some(tool) = javacheck_or_skip("compile_reports_flow_and_attribution_errors_together")
    else {
        return;
    };
    let dir = ScratchDir::new("javacheck-compile");
    // One attribution error and four flow errors, each in a method of its own; tabs make
    // javac's column differ from the UTF-16 column.
    let src = write(
        &dir.join("src/Src.java"),
        "class Src {\n\tvoid a() { undefinedVar++; }\n\tint b() { int x; return x; }\n\
         \tint d() { }\n\tvoid e() { throw new Exception(); }\n\
         \tvoid f() { while (true) {} int y = 1; }\n}\n",
    );
    let out = run(
        tool,
        "compile",
        &JsonValue::object([
            ("sources", JsonValue::strs([path_str(&src)])),
            ("classpath", JsonValue::Array(Vec::new())),
            ("output", JsonValue::str(&path_str(&dir.join("out")))),
        ]),
    );
    let options: Vec<String> = out
        .get("options")
        .unwrap()
        .items()
        .iter()
        .map(|o| o.as_string().unwrap())
        .collect();
    assert_eq!(
        &options[..12],
        [
            "--release",
            "17",
            "-proc:none",
            "-encoding",
            "UTF-8",
            "-parameters",
            "-implicit:none",
            "-Xmaxerrs",
            "1000000",
            "-Xmaxwarns",
            "0",
            "-XDshould-stop.ifError=FLOW"
        ]
    );
    let codes: Vec<String> = out
        .get("diagnostics")
        .unwrap()
        .items()
        .iter()
        .map(|d| text(d, "code"))
        .collect();
    println!("diagnostics: {codes:?}");
    for code in [
        "compiler.err.cant.resolve.location",
        "compiler.err.var.might.not.have.been.initialized",
        "compiler.err.missing.ret.stmt",
        "compiler.err.unreported.exception.need.to.catch.or.throw",
        "compiler.err.unreachable.stmt",
    ] {
        assert!(
            codes.iter().any(|c| c == code),
            "{code} missing from {codes:?}"
        );
    }
    assert_eq!(out.get("success").and_then(JsonValue::as_bool), Some(false));
    assert_eq!(num(&out, "errors"), 5);
    assert_eq!(
        out.get("classes_written").and_then(JsonValue::as_bool),
        Some(false)
    );
    let first = &out.get("diagnostics").unwrap().items()[0];
    assert_eq!(text(first, "source"), path_str(&src));
    assert_eq!((num(first, "line"), num(first, "column")), (2, 20));
    assert_eq!(num(first, "column_utf16"), 13);
    let src_text = std::fs::read_to_string(&src).unwrap();
    assert_eq!(
        num(first, "start") as usize,
        src_text.find("undefinedVar").unwrap()
    );

    // A clean source writes its classes; the set's flags come after the base options.
    let ok = write(
        &dir.join("src/ok/Ok.java"),
        "package ok;\npublic class Ok { static class In {} String s(int i) { return \"\" + i; } }\n",
    );
    let out = run(
        tool,
        "compile",
        &JsonValue::object([
            ("sources", JsonValue::strs([path_str(&ok)])),
            ("flags", JsonValue::strs(["-XDstringConcat=inline"])),
            ("output", JsonValue::str(&path_str(&dir.join("ok-out")))),
        ]),
    );
    assert_eq!(out.get("success").and_then(JsonValue::as_bool), Some(true));
    assert_eq!(
        out.get("classes_written").and_then(JsonValue::as_bool),
        Some(true)
    );
    assert_eq!(
        out.get("classes").unwrap().to_json(),
        r#"["ok.Ok","ok.Ok$In"]"#
    );
    assert!(dir.join("ok-out/ok/Ok$In.class").is_file());
    let options = out.get("options").unwrap().items();
    assert_eq!(options[12].as_string().unwrap(), "-XDstringConcat=inline");

    // An option javac rejects is an input error.
    let bad = tool.run(
        "compile",
        &JsonValue::object([
            ("sources", JsonValue::strs([path_str(&ok)])),
            ("flags", JsonValue::strs(["--no-such-javac-option"])),
            ("output", JsonValue::str(&path_str(&dir.join("bad-out")))),
        ]),
    );
    let err = bad.unwrap_err();
    assert!(
        err.contains("exit status: 1") && err.contains("javac rejected"),
        "{err}"
    );
}

// ---------------------------------------------------------------------------------------------
// exec

/// Compiles every Java fixture set with the fixture command into `<dir>/<set>/orig`, a few
/// sets at a time.
fn compile_all(tool: &Javacheck, dir: &Path, sets: &[String]) {
    let chunks: Vec<&[String]> = sets.chunks(sets.len().div_ceil(4).max(1)).collect();
    std::thread::scope(|s| {
        for chunk in chunks {
            s.spawn(move || {
                for set in chunk {
                    compile_java_fixture(tool.jdk(), set, &dir.join(set).join("orig"))
                        .unwrap_or_else(|e| panic!("{e}"));
                }
            });
        }
    });
}

#[test]
fn exec_on_identical_copies_of_every_java_fixture_finds_no_difference() {
    let Some(tool) =
        javacheck_or_skip("exec_on_identical_copies_of_every_java_fixture_finds_no_difference")
    else {
        return;
    };
    print_version(tool);
    let dir = ScratchDir::new("javacheck-exec");
    let sets = java_fixture_sets();
    assert!(sets.len() >= 20, "{sets:?}");
    let start = Instant::now();
    compile_all(tool, dir.path(), &sets);
    let compile_time = start.elapsed();
    let mut inputs = Vec::new();
    for set in &sets {
        let orig = dir.join(set).join("orig");
        let copy = dir.join(set).join("copy");
        copy_tree(&orig, &copy).unwrap();
        let dex = fixtures_dir().join(format!("java-{set}.dex"));
        let methods = dex_methods(&dex);
        assert!(
            !methods.is_empty(),
            "no methods with code in {}",
            dex.display()
        );
        inputs.push(JsonValue::object([
            ("name", JsonValue::str(set)),
            ("original", JsonValue::strs([path_str(&orig)])),
            ("recompiled", JsonValue::strs([path_str(&copy)])),
            ("methods", JsonValue::Array(methods)),
        ]));
    }
    let start = Instant::now();
    // About 1.5 minutes on this machine under load; the bound only turns a hang into a
    // failure.
    let result = run_within(
        tool,
        "exec",
        &JsonValue::object([
            ("variant", JsonValue::str("identical copies")),
            ("sets", JsonValue::Array(inputs)),
        ]),
        1800,
    );
    let exec_time = start.elapsed();
    // methods: the constructors and methods among the subjects (class initialisation is a
    // subject of every named class besides), m-callable: those the domain can call.
    println!(
        "{:<14} {:>8} {:>8} {:>8} {:>10} {:>8} {:>8} {:>8} {:>8} {:>8} {:>8} {:>7}",
        "set",
        "subjects",
        "callable",
        "subj-run",
        "methods",
        "m-callable",
        "calls",
        "executed",
        "nondet",
        "diverges",
        "diffs",
        "ms"
    );
    let (mut methods, mut methods_callable) = (0, 0);
    let mut failures = Vec::new();
    let mut capped = Vec::new();
    for set_name in &sets {
        let s = set(&result, set_name);
        if let Some(e) = s.get("error") {
            failures.push(format!("{set_name}: {}", e.to_json()));
            continue;
        }
        let c = s.get("counts").unwrap();
        let kinds = s.get("by_kind").unwrap();
        let (m, mc) = ["method", "constructor"]
            .iter()
            .filter_map(|k| kinds.get(k))
            .fold((0, 0), |(a, b), k| {
                (a + num(k, "subjects"), b + num(k, "callable"))
            });
        methods += m;
        methods_callable += mc;
        println!(
            "{:<14} {:>8} {:>8} {:>8} {:>10} {:>8} {:>8} {:>8} {:>8} {:>8} {:>8} {:>7}",
            set_name,
            num(c, "subjects"),
            num(c, "callable"),
            num(c, "subjects_executed"),
            m,
            mc,
            num(c, "calls"),
            num(c, "executed"),
            num(c, "nondeterministic"),
            num(c, "original_diverges"),
            num(c, "differences"),
            num(s, "elapsed_ms")
        );
        if num(c, "differences") != 0 {
            failures.push(format!(
                "{set_name}: {} differences, first {}",
                num(c, "differences"),
                s.get("differences").unwrap().items()[0].to_pretty()
            ));
        }
        if num(c, "subjects_error") != 0
            || num(c, "subjects_unrun") != 0
            || num(c, "abandoned") != 0
            || num(c, "callable") == 0
            || num(c, "executed") == 0
        {
            failures.push(format!("{set_name}: {}", c.to_json()));
        }
        for subj in s.get("subjects").unwrap().items() {
            if text(subj, "status") == "error" {
                failures.push(format!("{set_name}: {}", subj.to_json()));
            }
            if subj.get("domain_cap").is_some() {
                capped.push(format!(
                    "{set_name}: {}.{}{} {} -> {}",
                    text(subj, "class"),
                    text(subj, "name"),
                    text(subj, "descriptor"),
                    subj.get("domain_sizes").unwrap().to_json(),
                    num(subj, "domain_cap")
                ));
            }
        }
    }
    let totals = result.get("totals").unwrap();
    println!(
        "total: {} subjects, {} callable ({:.1}%), {} with an executed call; methods and \
         constructors: {methods_callable} of {methods} callable ({:.1}%); section 13.3 \
         coverage: {} of {} ({:.1}%); {} calls, {} executed, {} nondeterministic, {} \
         original-diverges; child {}; compile {:.1}s, exec {:.1}s",
        num(totals, "subjects"),
        num(totals, "callable"),
        percent(num(totals, "callable"), num(totals, "subjects")),
        num(totals, "subjects_executed"),
        percent(methods_callable, methods),
        num(totals, "coverage_executed"),
        num(totals, "coverage_callable"),
        percent(
            num(totals, "coverage_executed"),
            num(totals, "coverage_callable")
        ),
        num(totals, "calls"),
        num(totals, "executed"),
        num(totals, "nondeterministic"),
        num(totals, "original_diverges"),
        result.get("child").unwrap().to_json(),
        compile_time.as_secs_f64(),
        exec_time.as_secs_f64()
    );
    println!(
        "subjects cut to the tuple budget: {}",
        if capped.is_empty() {
            "none".to_string()
        } else {
            capped.join("; ")
        }
    );
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    assert_eq!(num(totals, "differences"), 0);
    assert_eq!(
        result.get("budget_exhausted").and_then(JsonValue::as_bool),
        Some(false)
    );
    // Coverage counts methods and constructors, and the class initialisation of classes
    // with a DEX <clinit> only; it is never above the plain counts.
    assert!(num(totals, "coverage_callable") >= methods_callable);
    assert!(num(totals, "coverage_callable") < num(totals, "callable"));
    assert!(num(totals, "coverage_executed") <= num(totals, "subjects_executed"));
    // The corpus exercises the nondeterminism filter (Statics.NOW is System.nanoTime()) and
    // the restart after a timeout of the original (Loops and Synchronize.waitNotify do not
    // terminate on some arguments).
    assert!(num(totals, "nondeterministic") > 0, "{}", totals.to_json());
    assert!(num(totals, "original_diverges") > 0, "{}", totals.to_json());
    assert_eq!(
        num(totals, "fallback_reached")
            + num(totals, "fallback_tainted")
            + num(totals, "unit_excluded"),
        0
    );
}

#[test]
fn exec_reports_a_mutated_copy_and_nothing_else() {
    let Some(tool) = javacheck_or_skip("exec_reports_a_mutated_copy_and_nothing_else") else {
        return;
    };
    let dir = ScratchDir::new("javacheck-mutated");
    let orig = dir.join("orig");
    compile_java_fixture(tool.jdk(), "arith", &orig).unwrap();
    // The scratch copy of Arith.java with one change in intBinary: a + b becomes
    // a + b + 1 when a is 7.
    let sources = java_fixture_sources("arith");
    assert_eq!(sources.len(), 1);
    let original = std::fs::read_to_string(&sources[0]).unwrap();
    let needle = "        int add = a + b;\n";
    assert_eq!(original.matches(needle).count(), 1);
    let mutated = original.replace(needle, "        int add = a + b + (a == 7 ? 1 : 0);\n");
    let src = write(&dir.join("src/Arith.java"), &mutated);
    let copy = dir.join("mutated");
    javac(
        tool,
        &[
            "-g",
            "-parameters",
            "--release",
            "17",
            "-encoding",
            "UTF-8",
            "-Xlint:none",
        ],
        &[src],
        &copy,
    );
    let result = run_within(
        tool,
        "exec",
        &JsonValue::object([
            ("variant", JsonValue::str("mutated")),
            (
                "sets",
                JsonValue::Array(vec![JsonValue::object([
                    ("name", JsonValue::str("arith")),
                    ("original", JsonValue::strs([path_str(&orig)])),
                    ("recompiled", JsonValue::strs([path_str(&copy)])),
                    (
                        "methods",
                        JsonValue::Array(dex_methods(&fixtures_dir().join("java-arith.dex"))),
                    ),
                ])]),
            ),
        ]),
        900,
    );
    let s = set(&result, "arith");
    let c = s.get("counts").unwrap();
    println!("mutated arith: {}", c.to_json());
    let diffs = s.get("differences").unwrap().items();
    assert!(
        !diffs.is_empty(),
        "the mutation was not seen: {}",
        c.to_json()
    );
    println!("first difference: {}", diffs[0].to_pretty());
    for d in diffs {
        let subj = d.get("subject").unwrap();
        assert_eq!(text(subj, "name"), "intBinary", "{}", d.to_json());
        let args = d.get("arguments").unwrap().items();
        assert_eq!(args[0].as_string().unwrap(), "int:7", "{}", d.to_json());
        let comp = &d.get("components").unwrap().items()[0];
        assert_eq!(text(comp, "component"), "outcome");
        let line = comp.get("diff").unwrap().items()[0].as_string().unwrap();
        assert!(line.starts_with("outcome.returned: int:"), "{line}");
    }
    // a is 7 in 7 of the 49 tuples of intBinary(int, int); b = 0 throws ArithmeticException
    // on both sides before the result.
    assert_eq!(num(c, "differences"), 6);
    assert_eq!(
        num(
            subject(s, "fx.java.arith.Arith", "intBinary"),
            "differences"
        ),
        6
    );
    assert_eq!(num(c, "subjects_executed"), num(c, "callable"));
}

/// The original and recompiled sources of the scratch set, and its driver.
const SUBJECT: &str = r#"package jc;

public class Subject {
    static int counter;
    private final int x;

    public Subject(int x) {
        this.x = x;
    }

    public int get() {
        return x;
    }

    public static int add(int a, int b) {
        return a + b;
    }

    public static int mutated(int a) {
        return a * 2;
    }

    public static long time() {
        return System.nanoTime();
    }

    public static int spin(int a) {
        if (a == 42) {
            while (true) {
                Thread.onSpinWait();
            }
        }
        return a;
    }

    public static int hangsInR(int a) {
        return a;
    }

    public static int fallback(int a) {
        return a;
    }

    public static int tainted(int a) {
        return a + 1;
    }

    public static void print(String s) {
        System.out.println("v=" + s);
    }

    public static void bump(int a) {
        counter += a;
    }

    public static void fill(int[] xs) {
        if (xs != null) {
            for (int i = 0; i < xs.length; i++) {
                xs[i] = i;
            }
        }
    }

    public static int missing(int a) {
        return a;
    }

    public static int useRemoved(int a) {
        return Removed.f(a) + 1;
    }

    public static int hangsAlways(int a) {
        return a;
    }

    public static java.util.function.IntUnaryOperator make() {
        return x -> x + 1;
    }

    public static StringBuilder tag(boolean b) {
        return new StringBuilder("id@").append(b ? 1 : 2);
    }

    public static int xor(int a, int b) {
        return a ^ b;
    }
}
"#;

const REMOVED: &str = "package jc;\n\npublic class Removed {\n    public static int f(int a) {\n        return a;\n    }\n}\n";
const ONLY_IN_R: &str = "package jc;\n\npublic class OnlyInR {\n}\n";
const DRIVER: &str = "package jc;\n\npublic class Driver {\n    public static int run(int a) {\n        return Subject.add(a, 1) + Subject.mutated(a);\n    }\n}\n";
/// Classes whose member classes' statics every subject of them observes, with static
/// initialisers that fall back in R. The first access to such a class throws an
/// `ExceptionInInitializerError` caused by the fallback, every later one a
/// `NoClassDefFoundError`. `Direct.N`'s initialiser is the fallback stub itself: the JVM's
/// record of it, the cause of the later errors, quotes the fallback. `Outer.A`'s reads
/// `Init`, whose initialiser is the stub: the JVM's record of A's failure quotes only an
/// `ExceptionInInitializerError`, so A's later errors are recognised from the first one's
/// stack.
const DIRECT: &str = "package jc;\n\npublic class Direct {\n    public static int f(boolean b) {\n        return b ? 1 : 0;\n    }\n\n    static class N {\n        static int x = 5;\n    }\n}\n";
const DIRECT_R: &str = "package jc;\n\npublic class Direct {\n    public static int f(boolean b) {\n        return b ? 1 : 0;\n    }\n\n    static class N {\n        static int x;\n\n        static {\n            if (true) {\n                throw new UnsupportedOperationException(\"dex-rs: forced\");\n            }\n        }\n    }\n}\n";
const OUTER: &str = "package jc;\n\npublic class Outer {\n    public static int f(boolean b) {\n        return b ? 1 : 0;\n    }\n\n    static class A {\n        static int x = Init.y + 1;\n    }\n}\n";
const INIT: &str = "package jc;\n\npublic class Init {\n    static int y = 5;\n}\n";
const INIT_R: &str = "package jc;\n\npublic class Init {\n    static int y;\n\n    static {\n        if (true) {\n            throw new UnsupportedOperationException(\"dex-rs: forced\");\n        }\n    }\n}\n";

fn recompiled_subject() -> String {
    let edits = [
        ("return a * 2;", "return a * 2 + (a == 7 ? 1 : 0);"),
        (
            "    public static int hangsInR(int a) {\n        return a;",
            "    public static int hangsInR(int a) {\n        while (a == 1) {\n            Thread.onSpinWait();\n        }\n        return a;",
        ),
        (
            "    public static int fallback(int a) {\n        return a;",
            "    public static int fallback(int a) {\n        throw new IllegalStateException(\"wrapped\", new UnsupportedOperationException(\"dex-rs: forced\"));",
        ),
        ("return a + 1;", "return a + 2;"),
        (
            "System.out.println(\"v=\" + s);",
            "System.out.println(\"w=\" + s);",
        ),
        ("counter += a;", "counter -= a;"),
        ("xs[i] = i;", "xs[i] = i + 1;"),
        (
            "\n    public static int missing(int a) {\n        return a;\n    }\n",
            "",
        ),
        (
            "    public static int hangsAlways(int a) {\n        return a;",
            "    public static int hangsAlways(int a) {\n        while (a == a) {\n            Thread.onSpinWait();\n        }\n        return a;",
        ),
        (
            "return x -> x + 1;",
            "return x -> {\n            throw new UnsupportedOperationException(\"dex-rs: forced\");\n        };",
        ),
        ("append(b ? 1 : 2)", "append(b ? 3 : 4)"),
    ];
    let mut s = SUBJECT.to_string();
    for (from, to) in edits {
        assert_eq!(s.matches(from).count(), 1, "{from}");
        s = s.replace(from, to);
    }
    s
}

#[test]
fn exec_covers_restarts_reruns_exclusions_and_every_component() {
    let Some(tool) =
        javacheck_or_skip("exec_covers_restarts_reruns_exclusions_and_every_component")
    else {
        return;
    };
    let dir = ScratchDir::new("javacheck-behaviours");
    let orig = dir.join("orig");
    let rec = dir.join("rec");
    let drv = dir.join("drv");
    javac(
        tool,
        &["--release", "17"],
        &[
            write(&dir.join("o/jc/Subject.java"), SUBJECT),
            write(&dir.join("o/jc/Removed.java"), REMOVED),
            write(&dir.join("o/jc/Outer.java"), OUTER),
            write(&dir.join("o/jc/Init.java"), INIT),
            write(&dir.join("o/jc/Direct.java"), DIRECT),
        ],
        &orig,
    );
    // R lacks the removed unit jc.Removed: the harness gives R its original class file.
    javac(
        tool,
        &["--release", "17", "-cp", &path_str(&orig)],
        &[
            write(&dir.join("r/jc/Subject.java"), &recompiled_subject()),
            write(&dir.join("r/jc/OnlyInR.java"), ONLY_IN_R),
            write(&dir.join("r/jc/Outer.java"), OUTER),
            write(&dir.join("r/jc/Init.java"), INIT_R),
            write(&dir.join("r/jc/Direct.java"), DIRECT_R),
        ],
        &rec,
    );
    assert!(!rec.join("jc/Removed.class").exists());
    javac(
        tool,
        &["--release", "17", "-cp", &path_str(&orig)],
        &[write(&dir.join("d/jc/Driver.java"), DRIVER)],
        &drv,
    );
    // xor(int, int) with 50 integer constants: 7 + 3 * 50 = 157 values per position, whose
    // all-pairs cover would hold 24,649 tuples.
    let xor_ints: Vec<JsonValue> = (0..50).map(|i| JsonValue::int(1000 + 10 * i)).collect();
    let input = JsonValue::object([
        ("variant", JsonValue::str("behaviours")),
        // A short deadline keeps the timeouts and the re-run (ten times as long) quick.
        ("deadline_ms", JsonValue::int(400)),
        // A small tuple budget keeps xor quick: the largest square within 600 is 24 * 24.
        ("tuple_budget", JsonValue::int(600)),
        (
            "sets",
            JsonValue::Array(vec![JsonValue::object([
                ("name", JsonValue::str("jc")),
                ("original", JsonValue::strs([path_str(&orig)])),
                ("recompiled", JsonValue::strs([path_str(&rec)])),
                ("drivers", JsonValue::strs([path_str(&drv)])),
                ("removed_units", JsonValue::strs(["jc.Removed"])),
                (
                    "fallback_tainted",
                    JsonValue::Array(vec![JsonValue::object([
                        ("class", JsonValue::str("jc.Subject")),
                        ("name", JsonValue::str("tainted")),
                        ("descriptor", JsonValue::str("(I)I")),
                    ])]),
                ),
                (
                    "methods",
                    JsonValue::Array(vec![
                        JsonValue::object([
                            ("class", JsonValue::str("jc.Subject")),
                            ("name", JsonValue::str("add")),
                            ("descriptor", JsonValue::str("(II)I")),
                            ("ints", JsonValue::Array(vec![JsonValue::int(100)])),
                        ]),
                        JsonValue::object([
                            ("class", JsonValue::str("jc.Subject")),
                            ("name", JsonValue::str("xor")),
                            ("descriptor", JsonValue::str("(II)I")),
                            ("ints", JsonValue::Array(xor_ints)),
                        ]),
                        // A <clinit> entry: the DEX has a static initialiser for jc.Outer$A.
                        JsonValue::object([
                            ("class", JsonValue::str("jc.Outer$A")),
                            ("name", JsonValue::str("<clinit>")),
                            ("descriptor", JsonValue::str("()V")),
                        ]),
                    ]),
                ),
            ])]),
        ),
    ]);
    let start = Instant::now();
    let result = run_within(tool, "exec", &input, 600);
    println!(
        "child {} in {:.1}s",
        result.get("child").unwrap().to_json(),
        start.elapsed().as_secs_f64()
    );
    let s = set(&result, "jc");
    let c = s.get("counts").unwrap();
    println!("counts {}", c.to_json());
    let per: BTreeMap<String, &JsonValue> = s
        .get("subjects")
        .unwrap()
        .items()
        .iter()
        .map(|x| (format!("{}.{}", text(x, "class"), text(x, "name")), x))
        .collect();
    for (k, v) in &per {
        println!("  {k}: {}", v.to_json());
    }
    let count = |name: &str, key: &str| num(per[name], key);

    // add(int, int) with the constant 100: 7 + 3 values per position, the full product.
    assert_eq!(count("jc.Subject.add", "tuples"), 100);
    assert_eq!(count("jc.Subject.add", "executed"), 100);
    // One instance receiver (Subject(0)) for get().
    assert_eq!(count("jc.Subject.get", "executed"), 1);
    // mutated differs at a == 7 only; the driver calls it and differs there too.
    assert_eq!(count("jc.Subject.mutated", "differences"), 1);
    assert_eq!(count("jc.Driver.run", "differences"), 1);
    // nanoTime differs between O1 and O2: nondeterministic, never a difference.
    assert_eq!(count("jc.Subject.time", "nondeterministic"), 1);
    assert_eq!(count("jc.Subject.time", "differences"), 0);
    // spin(42) never returns in the original: original-diverges, and the child restarts
    // to run the remaining tuples.
    assert_eq!(count("jc.Subject.spin", "original_diverges"), 1);
    assert_eq!(count("jc.Subject.spin", "executed"), 6);
    // hangsInR(1) never returns in R: re-run with ten times the deadline, then a difference.
    assert_eq!(count("jc.Subject.hangsInR", "differences"), 1);
    assert_eq!(count("jc.Subject.hangsInR", "executed"), 7);
    // The dex-rs: fallback in R's cause chain excludes every call.
    assert_eq!(count("jc.Subject.fallback", "fallback_reached"), 7);
    assert_eq!(count("jc.Subject.fallback", "differences"), 0);
    assert_eq!(count("jc.Subject.tainted", "fallback_tainted"), 7);
    assert_eq!(count("jc.Subject.tainted", "differences"), 0);
    // Standard output, static state and argument state.
    assert_eq!(count("jc.Subject.print", "differences"), 6);
    assert_eq!(count("jc.Subject.bump", "differences"), 5);
    assert_eq!(count("jc.Subject.fill", "differences"), 1);
    // Removed units are not called; a method R lacks is one difference.
    assert_eq!(text(per["jc.Removed.f"], "status"), "unit-excluded");
    assert_eq!(count("jc.Removed.f", "unit_excluded"), 7);
    assert_eq!(text(per["jc.Subject.missing"], "status"), "missing");
    assert_eq!(count("jc.Subject.useRemoved", "executed"), 7);
    assert_eq!(count("jc.Subject.useRemoved", "differences"), 0);
    assert_eq!(
        s.get("r_only_classes").unwrap().to_json(),
        r#"["jc.OnlyInR"]"#
    );

    // hangsAlways never returns in R: the first failure is re-run and persists, the next
    // three count without a re-run, and the fourth ends the subject (3 tuples abandoned).
    assert_eq!(count("jc.Subject.hangsAlways", "differences"), 4);
    assert_eq!(count("jc.Subject.hangsAlways", "executed"), 4);
    assert_eq!(count("jc.Subject.hangsAlways", "abandoned"), 3);
    assert_eq!(count("jc.Subject.hangsAlways", "calls"), 7);
    assert!(
        text(per["jc.Subject.hangsAlways"], "reason").contains("4 recompiled-side failures"),
        "{}",
        per["jc.Subject.hangsAlways"].to_json()
    );
    // The lambda make() returns falls back in R when applied: fallback-reached, not a
    // difference.
    assert_eq!(count("jc.Subject.make", "fallback_reached"), 1);
    assert_eq!(count("jc.Subject.make", "differences"), 0);
    // StringBuilder text is compared as it is: "id@1" and "id@3" differ.
    assert_eq!(count("jc.Subject.tag", "differences"), 2);
    // xor's 157 x 157 values are cut to their first 24 to fit the tuple budget of 600.
    let xor = per["jc.Subject.xor"];
    assert_eq!(xor.get("domain_sizes").unwrap().to_json(), "[157,157]");
    assert_eq!(num(xor, "domain_cap"), 24);
    assert_eq!(num(xor, "tuples"), 24 * 24);
    assert_eq!(num(xor, "executed"), 24 * 24);
    assert!(per["jc.Subject.add"].get("domain_cap").is_none());
    // The static initialisers of Direct.N, Init and (through Init) Outer.A fall back in R:
    // every tuple of every subject that reads their statics is fallback-reached, the first
    // access and the later ones alike. Class initialisation of Direct and Outer reads only
    // their own (no) statics.
    assert_eq!(count("jc.Direct.f", "fallback_reached"), 2);
    assert_eq!(count("jc.Outer.f", "fallback_reached"), 2);
    let fallback_classes = ["jc.Direct", "jc.Outer", "jc.Init"];
    for (name, v) in per
        .iter()
        .filter(|(k, _)| fallback_classes.iter().any(|c| k.starts_with(c)))
    {
        assert_eq!(num(v, "differences"), 0, "{name}: {}", v.to_json());
        if name == "jc.Direct.<clinit>" || name == "jc.Outer.<clinit>" {
            assert_eq!(num(v, "executed"), 1, "{name}: {}", v.to_json());
        } else {
            assert_eq!(
                num(v, "fallback_reached"),
                num(v, "calls"),
                "{name}: {}",
                v.to_json()
            );
        }
    }

    assert_eq!(num(c, "differences"), 1 + 1 + 1 + 6 + 5 + 1 + 1 + 4 + 2);
    assert_eq!(num(c, "abandoned"), 3);
    assert_eq!(num(c, "subjects_unit_excluded"), 3);
    assert_eq!(num(c, "subjects_missing"), 1);
    assert_eq!(num(c, "subjects_tainted"), 1);
    assert_eq!(num(c, "subjects_unrun"), 0);
    assert_eq!(
        s.get("budget_exhausted").and_then(JsonValue::as_bool),
        Some(false)
    );
    let child = result.get("child").unwrap();
    // One re-run each for hangsInR and hangsAlways. Restarts: spin(42) once, hangsInR once,
    // hangsAlways four times (seven and seven re-runs without the failure limit).
    assert_eq!(num(child, "reruns"), 2, "{}", child.to_json());
    assert!(
        (6..=7).contains(&num(child, "restarts")),
        "{}",
        child.to_json()
    );

    // Coverage: methods and constructors other than the driver's, and class initialisation
    // only where the DEX has a <clinit> (jc.Outer$A here).
    let subjects = s.get("subjects").unwrap().items();
    let clinit = |class: &str| {
        subjects
            .iter()
            .find(|x| text(x, "class") == class && text(x, "kind") == "class-init")
            .and_then(|x| x.get("clinit"))
            .and_then(JsonValue::as_bool)
    };
    assert_eq!(clinit("jc.Outer$A"), Some(true));
    assert_eq!(clinit("jc.Subject"), Some(false));
    let in_coverage = |x: &&JsonValue| {
        text(x, "class") != "jc.Driver"
            && (text(x, "kind") != "class-init"
                || x.get("clinit").and_then(JsonValue::as_bool) == Some(true))
    };
    // A subject the domain can call has at least one tuple (jc.Subject.missing included).
    let callable = subjects
        .iter()
        .filter(in_coverage)
        .filter(|x| num(x, "tuples") > 0)
        .count() as u64;
    let executed = subjects
        .iter()
        .filter(in_coverage)
        .filter(|x| num(x, "executed") > 0)
        .count() as u64;
    assert_eq!(num(c, "coverage_callable"), callable, "{}", c.to_json());
    assert_eq!(num(c, "coverage_executed"), executed, "{}", c.to_json());
    assert!(num(c, "coverage_callable") < num(c, "callable"));

    // The differences are readable: each names the component and the differing leaf.
    let diffs = s.get("differences").unwrap().items();
    let find = |name: &str| {
        diffs
            .iter()
            .filter(|d| text(d.get("subject").unwrap(), "name") == name)
            .collect::<Vec<_>>()
    };
    let hang = find("hangsInR");
    assert_eq!(
        hang[0].get("rerun").and_then(JsonValue::as_bool),
        Some(true)
    );
    let line = |d: &JsonValue| {
        d.get("components").unwrap().items()[0]
            .get("diff")
            .unwrap()
            .items()[0]
            .as_string()
            .unwrap()
    };
    assert_eq!(line(hang[0]), r#"outcome: {"returned":"int:1"} | timeout"#);
    assert_eq!(line(find("print")[2]), "stdout: v=abc\n | w=abc\n");
    assert_eq!(
        line(find("bump")[0]),
        "static jc.Subject.counter: int:1 | int:-1"
    );
    assert_eq!(
        line(find("fill")[0]),
        "argument 0.elements[0]: int:0 | int:1"
    );
    assert_eq!(
        line(find("mutated")[0]),
        "outcome.returned: int:14 | int:15"
    );
    assert!(find("missing")[0].get("missing").is_some());
}

/// An abstract class whose members the domain cannot call (an abstract method, a `Map`
/// parameter) besides one it can; R lacks the first two.
const SHAPE: &str = "package p;\n\npublic abstract class Shape {\n    public abstract int area();\n\n    public static int size(java.util.Map<String, Integer> m) {\n        return m == null ? 0 : m.size();\n    }\n\n    public static int f(int a) {\n        return a;\n    }\n}\n";
const SHAPE_R: &str = "package p;\n\npublic abstract class Shape {\n    public static int f(int a) {\n        return a;\n    }\n}\n";
const PLAIN: &str = "package p;\n\npublic class C {\n    public static int g(int a) {\n        return a + 1;\n    }\n}\n";

#[test]
fn exec_reports_unloadable_classes_missing_members_and_keeps_its_time_bounds() {
    let Some(tool) = javacheck_or_skip(
        "exec_reports_unloadable_classes_missing_members_and_keeps_its_time_bounds",
    ) else {
        return;
    };
    let dir = ScratchDir::new("javacheck-bounds");
    let orig = dir.join("orig");
    let rec = dir.join("rec");
    javac(
        tool,
        &["--release", "17"],
        &[
            write(
                &dir.join("o/p/B.java"),
                "package p;\n\npublic class B {\n}\n",
            ),
            write(
                &dir.join("o/p/A.java"),
                "package p;\n\npublic class A extends B {\n    public static int g(int a) {\n        return a;\n    }\n}\n",
            ),
            write(&dir.join("o/p/C.java"), PLAIN),
            write(&dir.join("o/p/Shape.java"), SHAPE),
        ],
        &orig,
    );
    // p.A's superclass is gone: the reflection loader cannot load p.A.
    std::fs::remove_file(orig.join("p/B.class")).unwrap();
    javac(
        tool,
        &["--release", "17"],
        &[
            write(&dir.join("r/p/C.java"), PLAIN),
            write(&dir.join("r/p/Shape.java"), SHAPE_R),
        ],
        &rec,
    );
    let input = |budget_ms: i64| {
        JsonValue::object([
            ("variant", JsonValue::str("bounds")),
            ("deadline_ms", JsonValue::int(400)),
            ("budget_ms", JsonValue::int(budget_ms)),
            (
                "sets",
                JsonValue::Array(vec![JsonValue::object([
                    ("name", JsonValue::str("p")),
                    ("original", JsonValue::strs([path_str(&orig)])),
                    ("recompiled", JsonValue::strs([path_str(&rec)])),
                ])]),
            ),
        ])
    };

    // The class that cannot be loaded is a class error; the rest of the set runs.
    let result = run_within(tool, "exec", &input(0), 300);
    let s = set(&result, "p");
    assert!(s.get("error").is_none(), "{}", s.to_json());
    let errors = s.get("class_errors").unwrap().items();
    assert_eq!(errors.len(), 1, "{}", s.to_json());
    assert_eq!(text(&errors[0], "class"), "p.A");
    assert!(
        text(&errors[0], "error").contains("p/B"),
        "{}",
        errors[0].to_json()
    );
    assert_eq!(num(subject(s, "p.C", "g"), "executed"), 7);
    assert_eq!(num(subject(s, "p.Shape", "f"), "executed"), 7);
    // Members R lacks are differences whether or not the domain can call them.
    for name in ["area", "size"] {
        let x = subject(s, "p.Shape", name);
        assert_eq!(text(x, "status"), "missing", "{}", x.to_json());
        assert_eq!(num(x, "differences"), 1, "{}", x.to_json());
        assert_eq!(num(x, "tuples"), 0, "{}", x.to_json());
    }
    assert_eq!(
        text(subject(s, "p.Shape", "<init>"), "status"),
        "not-callable"
    );
    let c = s.get("counts").unwrap();
    println!("counts {}", c.to_json());
    assert_eq!(num(c, "differences"), 2);
    assert_eq!(num(c, "subjects_missing"), 2);
    let missing: Vec<String> = s
        .get("differences")
        .unwrap()
        .items()
        .iter()
        .map(|d| text(d, "missing"))
        .collect();
    assert_eq!(
        missing,
        [
            "R's p.Shape has no area()I",
            "R's p.Shape has no size(Ljava/util/Map;)I"
        ]
    );

    // A spent time budget leaves every subject unrun and says so.
    let result = run_within(tool, "exec", &input(1), 300);
    assert_eq!(
        result.get("budget_exhausted").and_then(JsonValue::as_bool),
        Some(true)
    );
    let s = set(&result, "p");
    assert_eq!(
        s.get("budget_exhausted").and_then(JsonValue::as_bool),
        Some(true)
    );
    let c = s.get("counts").unwrap();
    assert_eq!(
        num(c, "subjects_unrun"),
        num(c, "subjects"),
        "{}",
        c.to_json()
    );
    assert_eq!(num(c, "calls"), 0);
    for x in s.get("subjects").unwrap().items() {
        assert_eq!(text(x, "status"), "unrun", "{}", x.to_json());
    }

    // The Rust side bounds its wait too: a run past its timeout is killed and reported. The
    // input is slow on any machine: its one subject never returns on either side, so exec
    // cannot finish before that call's deadline (2 s), ten times the 200 ms the wait allows.
    // The subject sleeps rather than spins, and the child exec leaves behind halts at the
    // deadline (its parent gone), so nothing keeps a core busy after the kill.
    let (slow_orig, slow_rec) = (dir.join("slow-orig"), dir.join("slow-rec"));
    for (side, out) in [("so", &slow_orig), ("sr", &slow_rec)] {
        javac(
            tool,
            &["--release", "17"],
            &[write(&dir.join(format!("{side}/q/Slow.java")), SLOW)],
            out,
        );
    }
    let slow = JsonValue::object([
        ("variant", JsonValue::str("bounds-slow")),
        ("deadline_ms", JsonValue::int(2000)),
        (
            "sets",
            JsonValue::Array(vec![JsonValue::object([
                ("name", JsonValue::str("q")),
                ("original", JsonValue::strs([path_str(&slow_orig)])),
                ("recompiled", JsonValue::strs([path_str(&slow_rec)])),
            ])]),
        ),
    ]);
    let started = Instant::now();
    let err = tool
        .run_with_timeout("exec", &slow, Duration::from_millis(200))
        .unwrap_err();
    assert!(err.contains("did not finish within"), "{err}");
    assert!(started.elapsed() < Duration::from_secs(60), "{err}");
}

/// A subject that never returns: it sleeps for ever (without using a core), on both sides.
const SLOW: &str = "package q;\n\npublic class Slow {\n    public static int never(int a) {\n        while (true) {\n            try {\n                Thread.sleep(1000);\n            } catch (InterruptedException e) {\n                return a;\n            }\n        }\n    }\n}\n";

/// A sealed one-method interface, a method taking it, and a functional value whose method
/// takes it. The JDK refuses to proxy a sealed interface, so the original can never receive
/// a `Proxy` of `S`; below min-api 34 the DEX does not record the sealing, and the
/// decompiled `S` (`unsealed(SEALED)`) is an ordinary interface.
const SEALED: &str = "package sl;\n\npublic class Sealed {\n    public sealed interface S permits Impl {\n        int value();\n    }\n\n    public static final class Impl implements S {\n        public int value() {\n            return 1;\n        }\n    }\n\n    public interface Handler {\n        String handle(S s);\n    }\n\n    public static String describe(S s) {\n        return s == null ? \"null\" : \"value \" + s.value();\n    }\n\n    public static Handler handler() {\n        return s -> s == null ? \"none\" : \"some \" + s.value();\n    }\n}\n";
/// A class whose original constructor throws when it builds a second instance in one loader:
/// the original cannot build the second `Fragile` argument of [`PAIR`]'s tuples. The
/// recompiled copy [`FRAGILE_R`] lost the guard (what a dropped `throw` or a wrong condition
/// in a constructor prologue looks like) and never throws.
const FRAGILE: &str = "package fg;\n\npublic class Fragile {\n    static int built;\n\n    public Fragile() {\n        if (++built > 1) {\n            throw new IllegalStateException(\"built twice\");\n        }\n    }\n}\n";
const FRAGILE_R: &str = "package fg;\n\npublic class Fragile {\n    static int built;\n\n    public Fragile() {\n        ++built;\n    }\n}\n";
const PAIR: &str = "package fg;\n\npublic class Pair {\n    public static int both(Fragile a, Fragile b) {\n        return (a == null ? 0 : 1) + (b == null ? 0 : 2);\n    }\n}\n";

fn unsealed(source: &str) -> String {
    source
        .replace("sealed interface S permits Impl", "interface S")
        .replace(
            " sealed interface Shape permits Circle, Square, Poly",
            " interface Shape",
        )
        .replace(" sealed class Poly", " class Poly")
        .replace(" non-sealed class Quad", " class Quad")
}

#[test]
fn exec_offers_the_original_only_what_it_can_receive() {
    let Some(tool) = javacheck_or_skip("exec_offers_the_original_only_what_it_can_receive") else {
        return;
    };
    let dir = ScratchDir::new("javacheck-sealed");
    // The scratch set: the original is sealed, the recompiled copy unsealed.
    let (orig, rec) = (dir.join("orig"), dir.join("rec"));
    let sealed_r = unsealed(SEALED);
    assert!(!sealed_r.contains("sealed"), "{sealed_r}");
    javac(
        tool,
        &["--release", "17"],
        &[write(&dir.join("o/sl/Sealed.java"), SEALED)],
        &orig,
    );
    javac(
        tool,
        &["--release", "17"],
        &[write(&dir.join("r/sl/Sealed.java"), &sealed_r)],
        &rec,
    );
    // The fixture that showed it: java17's Shapes, compiled with the fixture command, against
    // the same source as dex-rs prints it from a min-api 26 DEX, without its sealing.
    let shapes = java_fixture_sources("java17")
        .into_iter()
        .find(|p| p.file_name().is_some_and(|n| n == "Shapes.java"))
        .unwrap();
    let shapes_src = std::fs::read_to_string(&shapes).unwrap();
    let shapes_r = unsealed(&shapes_src);
    for sealing in [
        "permits Circle",
        "sealed interface Shape",
        "sealed class Poly",
        "non-sealed class Quad",
    ] {
        assert!(!shapes_r.contains(sealing), "{sealing} in {shapes_r}");
    }
    let fixture_args = [
        "-g",
        "-parameters",
        "--release",
        "17",
        "-encoding",
        "UTF-8",
        "-Xlint:none",
    ];
    let (shapes_orig, shapes_rec) = (dir.join("shapes-orig"), dir.join("shapes-rec"));
    javac(
        tool,
        &fixture_args,
        std::slice::from_ref(&shapes),
        &shapes_orig,
    );
    javac(
        tool,
        &fixture_args,
        &[write(&dir.join("shapes/Shapes.java"), &shapes_r)],
        &shapes_rec,
    );
    let entry = |name: &str, o: &Path, r: &Path| {
        let mut e = vec![
            ("name", JsonValue::str(name)),
            ("original", JsonValue::strs([path_str(o)])),
            ("recompiled", JsonValue::strs([path_str(r)])),
        ];
        if name == "java17" {
            e.push((
                "methods",
                JsonValue::Array(dex_methods(&fixtures_dir().join("java-java17.dex"))),
            ));
        }
        JsonValue::object(e)
    };
    let result = run_within(
        tool,
        "exec",
        &JsonValue::object([
            ("variant", JsonValue::str("sealed")),
            (
                "sets",
                JsonValue::Array(vec![
                    entry("sl", &orig, &rec),
                    entry("java17", &shapes_orig, &shapes_rec),
                ]),
            ),
        ]),
        600,
    );

    let s = set(&result, "sl");
    let c = s.get("counts").unwrap();
    println!("sealed scratch set: {}", c.to_json());
    assert_eq!(
        num(c, "differences"),
        0,
        "{}",
        s.get("differences").unwrap().to_pretty()
    );
    // describe(S): null only, no Proxy of the sealed interface.
    let describe = subject(s, "sl.Sealed", "describe");
    assert_eq!(
        describe.get("domain_sizes").unwrap().to_json(),
        "[1]",
        "{}",
        describe.to_json()
    );
    assert_eq!(num(describe, "executed"), 1, "{}", describe.to_json());
    // handler(): the returned lambda is applied to the original's domain of S on every side,
    // although R's S is not sealed.
    let handler = subject(s, "sl.Sealed", "handler");
    assert_eq!(num(handler, "executed"), 1, "{}", handler.to_json());
    assert_eq!(num(c, "original_diverges"), 0, "{}", c.to_json());

    let s = set(&result, "java17");
    let c = s.get("counts").unwrap();
    println!("java17 Shapes, unsealed in R: {}", c.to_json());
    assert_eq!(
        num(c, "differences"),
        0,
        "{}",
        s.get("differences").unwrap().to_pretty()
    );
    let describe = subject(s, "fx.java.java17.Shapes", "describe");
    assert_eq!(
        describe.get("domain_sizes").unwrap().to_json(),
        "[1]",
        "{}",
        describe.to_json()
    );
    assert_eq!(num(describe, "executed"), 1, "{}", describe.to_json());
    assert_eq!(num(c, "subjects_executed"), num(c, "callable"));
}

/// A registry that refuses a second instance per loader, and a method taking one: the
/// original builds `Use.use`'s first `Registry` argument and fails on every later one.
const REGISTRY: &str = "package sg;\n\npublic class Registry {\n    static Registry instance;\n\n    public Registry() {\n        if (instance != null) {\n            throw new IllegalStateException(\"one registry per process\");\n        }\n        instance = this;\n    }\n\n    public int id() {\n        return 1;\n    }\n}\n";
const USE: &str = "package sg;\n\npublic class Use {\n    public static int use(Registry a, int x) {\n        return a == null ? x : x + a.id();\n    }\n}\n";

/// [`REGISTRY`] with its guard turned off, as a wrong condition in a constructor would.
fn unguarded(registry: &str) -> String {
    let guard = "if (instance != null) {";
    assert_eq!(registry.matches(guard).count(), 1, "{registry}");
    registry.replace(guard, "if (false) {")
}

/// The differences of a set, each checked to be on subject `class.name` with an `outcome`
/// component whose original is `original` (`build-failed` or `returned`) and whose recompiled
/// side is `recompiled`, besides at most the state of arguments the original built; returns
/// their tuple indices.
fn outcome_differences(
    set: &JsonValue,
    class: &str,
    name: &str,
    original: &str,
    recompiled: &str,
) -> Vec<u64> {
    let mut tuples = Vec::new();
    for d in set.get("differences").unwrap().items() {
        let subj = d.get("subject").unwrap();
        assert_eq!(
            (text(subj, "class").as_str(), text(subj, "name").as_str()),
            (class, name),
            "{}",
            d.to_pretty()
        );
        let comps = d.get("components").unwrap().items();
        assert_eq!(text(&comps[0], "component"), "outcome", "{}", d.to_pretty());
        assert!(
            comps[0].get("original").unwrap().get(original).is_some(),
            "{}",
            d.to_pretty()
        );
        assert!(
            comps[0]
                .get("recompiled")
                .unwrap()
                .get(recompiled)
                .is_some(),
            "{}",
            d.to_pretty()
        );
        for comp in &comps[1..] {
            assert!(
                text(comp, "component").starts_with("argument "),
                "{}",
                d.to_pretty()
            );
        }
        tuples.push(num(d, "tuple"));
    }
    tuples
}

#[test]
fn exec_compares_what_the_original_cannot_build() {
    let Some(tool) = javacheck_or_skip("exec_compares_what_the_original_cannot_build") else {
        return;
    };
    let dir = ScratchDir::new("javacheck-build-failed");
    let compile = |out: &str, files: &[(&str, &str)]| {
        let sources: Vec<PathBuf> = files
            .iter()
            .map(|(name, text)| write(&dir.join(format!("{out}-src")).join(name), text))
            .collect();
        let classes = dir.join(out);
        javac(tool, &["--release", "17"], &sources, &classes);
        classes
    };
    let fragile = compile(
        "fragile",
        &[("fg/Fragile.java", FRAGILE), ("fg/Pair.java", PAIR)],
    );
    let fragile_r = compile(
        "fragile-r",
        &[("fg/Fragile.java", FRAGILE_R), ("fg/Pair.java", PAIR)],
    );
    let registry = compile(
        "sg",
        &[("sg/Registry.java", REGISTRY), ("sg/Use.java", USE)],
    );
    let registry_r = compile(
        "sg-r",
        &[
            ("sg/Registry.java", &unguarded(REGISTRY)),
            ("sg/Use.java", USE),
        ],
    );
    let entry = |name: &str, o: &Path, r: &Path| {
        JsonValue::object([
            ("name", JsonValue::str(name)),
            ("original", JsonValue::strs([path_str(o)])),
            ("recompiled", JsonValue::strs([path_str(r)])),
        ])
    };
    let result = run_within(
        tool,
        "exec",
        &JsonValue::object([
            ("variant", JsonValue::str("build-failed")),
            (
                "sets",
                JsonValue::Array(vec![
                    entry("fragile", &fragile, &fragile_r),
                    entry("fragile-same", &fragile, &fragile),
                    entry("registry", &registry, &registry_r),
                    entry("registry-swapped", &registry_r, &registry),
                ]),
            ),
        ]),
        600,
    );

    // Pair.both(Fragile, Fragile): (null, null), (null, new), (new, null), (new, new). The
    // original builds one Fragile per loader and throws on the next, so tuples 2 and 3 are
    // build-failed in the original; R, whose constructor lost the guard, returns. Both are
    // executed and both are differences.
    let s = set(&result, "fragile");
    let c = s.get("counts").unwrap();
    println!("guard dropped in R (Fragile): {}", c.to_json());
    let both = subject(s, "fg.Pair", "both");
    assert_eq!(num(both, "tuples"), 4, "{}", both.to_json());
    assert_eq!(num(both, "executed"), 4, "{}", both.to_json());
    assert_eq!(num(both, "original_diverges"), 0, "{}", both.to_json());
    assert_eq!(num(both, "differences"), 2, "{}", both.to_json());
    assert_eq!(
        outcome_differences(s, "fg.Pair", "both", "build-failed", "returned"),
        [2, 3]
    );
    assert_eq!(num(c, "differences"), 2, "{}", c.to_json());
    assert_eq!(num(c, "original_diverges"), 0, "{}", c.to_json());

    // The same classes on both sides: the original's build failures are executed calls that R
    // reproduces, not exclusions.
    let s = set(&result, "fragile-same");
    let c = s.get("counts").unwrap();
    println!("identical copies (Fragile): {}", c.to_json());
    let both = subject(s, "fg.Pair", "both");
    assert_eq!(num(both, "executed"), 4, "{}", both.to_json());
    assert_eq!(num(c, "differences"), 0, "{}", s.to_json());
    assert_eq!(num(c, "original_diverges"), 0, "{}", c.to_json());
    assert_eq!(num(c, "calls"), num(c, "executed"), "{}", c.to_json());

    // Use.use(Registry, int): seven ints with null, then seven with a new Registry, of which
    // the original builds the first and refuses the other six.
    let s = set(&result, "registry");
    let c = s.get("counts").unwrap();
    println!("guard dropped in R (Registry): {}", c.to_json());
    let use_ = subject(s, "sg.Use", "use");
    assert_eq!(num(use_, "tuples"), 14, "{}", use_.to_json());
    assert_eq!(num(use_, "executed"), 14, "{}", use_.to_json());
    assert_eq!(num(use_, "original_diverges"), 0, "{}", use_.to_json());
    assert_eq!(
        outcome_differences(s, "sg.Use", "use", "build-failed", "returned"),
        (8..14).collect::<Vec<u64>>()
    );
    assert_eq!(num(c, "differences"), 6, "{}", c.to_json());
    assert_eq!(num(c, "original_diverges"), 0, "{}", c.to_json());
    assert_eq!(num(c, "calls"), num(c, "executed"), "{}", c.to_json());

    // The other direction: the original lacks the guard and R refuses.
    let s = set(&result, "registry-swapped");
    let c = s.get("counts").unwrap();
    println!("guard added in R (Registry): {}", c.to_json());
    assert_eq!(
        outcome_differences(s, "sg.Use", "use", "returned", "build-failed"),
        (8..14).collect::<Vec<u64>>()
    );
    assert_eq!(num(c, "differences"), 6, "{}", c.to_json());
    assert_eq!(num(c, "original_diverges"), 0, "{}", c.to_json());
}

// ---------------------------------------------------------------------------------------------
// serve

/// `text` with the value of every `elapsed_ms` member replaced by `_`: the one part of a
/// result that is a timing. `Json.pretty` puts every member on a line of its own.
fn without_timings(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for line in text.split_inclusive('\n') {
        let body = line.trim_start();
        if body.starts_with("\"elapsed_ms\": ") {
            let indent = &line[..line.len() - body.len()];
            let comma = if body.trim_end().ends_with(',') {
                ","
            } else {
                ""
            };
            let newline = if line.ends_with('\n') { "\n" } else { "" };
            for part in [indent, "\"elapsed_ms\": _", comma, newline] {
                out.push_str(part);
            }
        } else {
            out.push_str(line);
        }
    }
    out
}

/// The input of a request's server run when it is not the one-shot run's: a compile that
/// writes its classes to a directory of its own, so that the two trees can be compared. The
/// server's answer names `served_output` where the one-shot answer names `output`.
struct ServedInput {
    input: JsonValue,
    output: String,
    served_output: String,
}

/// One request of the equivalence test: its label, command and input, and the server run's
/// own input when it has one.
type Request = (String, &'static str, JsonValue, Option<ServedInput>);

/// Runs `command` on `input` one-shot and through a server (on `served.input` when given),
/// one after the other or, when `together`, at once, and returns the first line where the
/// two answers differ (timings aside, and the server's output directory read as the
/// one-shot one's), or `None` when they are alike. Both must succeed.
fn mode_difference_io(
    tool: &Javacheck,
    label: &str,
    command: &str,
    input: &JsonValue,
    served: Option<&ServedInput>,
    secs: u64,
    together: bool,
) -> Option<String> {
    let limit = Some(Duration::from_secs(secs));
    let run = |mode: JavacheckMode| {
        let input = match (mode, served) {
            (JavacheckMode::Server, Some(s)) => &s.input,
            _ => input,
        };
        tool.run_text(mode, command, input, limit)
            .unwrap_or_else(|e| panic!("{label}, {mode:?}: {e}"))
    };
    let (one, mut served_text) = if together {
        std::thread::scope(|s| {
            let served = s.spawn(|| run(JavacheckMode::Server));
            let one = run(JavacheckMode::OneShot);
            (one, served.join().unwrap())
        })
    } else {
        (run(JavacheckMode::OneShot), run(JavacheckMode::Server))
    };
    if let Some(s) = served {
        let quoted = |p: &str| JsonValue::str(p).to_json();
        served_text = served_text.replace(&quoted(&s.served_output), &quoted(&s.output));
    }
    let (a, b) = (without_timings(&one), without_timings(&served_text));
    if a == b {
        return None;
    }
    let at = a
        .lines()
        .zip(b.lines())
        .position(|(x, y)| x != y)
        .unwrap_or(a.lines().count().min(b.lines().count()));
    Some(format!(
        "{label}: line {}: one-shot {:?}, server {:?}",
        at + 1,
        a.lines().nth(at),
        b.lines().nth(at)
    ))
}

/// [`mode_difference_io`] on one input.
fn mode_difference_with(
    tool: &Javacheck,
    label: &str,
    command: &str,
    input: &JsonValue,
    secs: u64,
    together: bool,
) -> Option<String> {
    mode_difference_io(tool, label, command, input, None, secs, together)
}

/// [`mode_difference_with`], one mode after the other.
fn mode_difference(
    tool: &Javacheck,
    label: &str,
    command: &str,
    input: &JsonValue,
    secs: u64,
) -> Option<String> {
    mode_difference_with(tool, label, command, input, secs, false)
}

/// The files under `dir`, by path relative to it, with their bytes.
fn tree(dir: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    fn walk(root: &Path, dir: &Path, out: &mut BTreeMap<PathBuf, Vec<u8>>) {
        for e in std::fs::read_dir(dir).unwrap_or_else(|e| panic!("{}: {e}", dir.display())) {
            let path = e.unwrap().path();
            if path.is_dir() {
                walk(root, &path, out);
            } else {
                let bytes = std::fs::read(&path).unwrap();
                out.insert(path.strip_prefix(root).unwrap().to_path_buf(), bytes);
            }
        }
    }
    let mut out = BTreeMap::new();
    walk(dir, dir, &mut out);
    out
}

/// How the class files under `a` and `b` differ, or `None` when the trees are byte for byte
/// alike.
fn tree_difference(label: &str, a: &Path, b: &Path) -> Option<String> {
    let (ta, tb) = (tree(a), tree(b));
    if ta.is_empty() {
        return Some(format!("{label}: no classes in {}", a.display()));
    }
    let only_a: Vec<&PathBuf> = ta.keys().filter(|k| !tb.contains_key(*k)).collect();
    let only_b: Vec<&PathBuf> = tb.keys().filter(|k| !ta.contains_key(*k)).collect();
    let changed: Vec<&PathBuf> = ta
        .iter()
        .filter(|(k, v)| tb.get(*k).is_some_and(|w| w != *v))
        .map(|(k, _)| k)
        .collect();
    (!only_a.is_empty() || !only_b.is_empty() || !changed.is_empty()).then(|| {
        format!(
            "{label}: class files differ: one-shot only {only_a:?}, server only {only_b:?}, \
             different bytes {changed:?}"
        )
    })
}

#[test]
fn server_and_one_shot_answer_alike() {
    let Some(shared) = javacheck_or_skip("server_and_one_shot_answer_alike") else {
        return;
    };
    // A pool of its own: the counts below, and the server killed at the end, are this
    // test's, though other tests of the process call javacheck at the same time (cargo test
    // runs a binary's tests as threads of one process).
    let own = shared.with_own_pool();
    let tool = &own;
    let before = tool.server_stats();
    let dir = ScratchDir::new("javacheck-modes");
    let sets = java_fixture_sets();
    assert!(sets.len() >= 20, "{sets:?}");
    compile_all(tool, dir.path(), &sets);

    // parse and compile of every set (compile into a directory per mode, whose class files
    // must be alike; the output path is part of the answer), and parse of a unit with a
    // syntax error.
    let broken = write(
        &dir.join("broken/P.java"),
        "class P {\n  String s = \"\u{1F600}\";\n  void f( { }\n}\n",
    );
    let mut requests: Vec<Request> = vec![(
        "parse broken".to_string(),
        "parse",
        JsonValue::object([("sources", JsonValue::strs([path_str(&broken)]))]),
        None,
    )];
    for set in &sets {
        let sources: Vec<String> = java_fixture_sources(set)
            .iter()
            .map(|p| path_str(p))
            .collect();
        let flags = fixture_set_flags("java", set, "javac.flags");
        requests.push((
            format!("parse {set}"),
            "parse",
            JsonValue::object([
                ("sources", JsonValue::strs(&sources)),
                ("flags", JsonValue::strs(&flags)),
            ]),
            None,
        ));
        let compile = |output: &str| {
            JsonValue::object([
                ("sources", JsonValue::strs(&sources)),
                ("flags", JsonValue::strs(&flags)),
                ("output", JsonValue::str(output)),
            ])
        };
        let output = path_str(&dir.join(set).join("rec"));
        let served_output = path_str(&dir.join(set).join("rec-served"));
        requests.push((
            format!("compile {set}"),
            "compile",
            compile(&output),
            Some(ServedInput {
                input: compile(&served_output),
                output,
                served_output,
            }),
        ));
    }
    let n_quick = requests.len();
    let chunks: Vec<&[Request]> = requests.chunks(requests.len().div_ceil(4)).collect();
    let mut differences: Vec<String> = std::thread::scope(|s| {
        let handles: Vec<_> = chunks
            .into_iter()
            .map(|chunk| {
                s.spawn(move || {
                    chunk
                        .iter()
                        .filter_map(|(label, command, input, served)| {
                            mode_difference_io(
                                tool,
                                label,
                                command,
                                input,
                                served.as_ref(),
                                600,
                                false,
                            )
                        })
                        .collect::<Vec<_>>()
                })
            })
            .collect();
        handles
            .into_iter()
            .flat_map(|h| h.join().unwrap())
            .collect()
    });

    for set in &sets {
        differences.extend(tree_difference(
            &format!("compile {set}"),
            &dir.join(set).join("rec"),
            &dir.join(set).join("rec-served"),
        ));
    }

    // exec over every set, original classes against the classes compile wrote, at the
    // default deadline (2 s), which the calls that never end (loops to Integer.MAX_VALUE,
    // Synchronize.waitNotify) reach under any load and the others do not.
    let exec_sets: Vec<JsonValue> = sets
        .iter()
        .map(|set| {
            JsonValue::object([
                ("name", JsonValue::str(set)),
                (
                    "original",
                    JsonValue::strs([path_str(&dir.join(set).join("orig"))]),
                ),
                (
                    "recompiled",
                    JsonValue::strs([path_str(&dir.join(set).join("rec"))]),
                ),
                (
                    "methods",
                    JsonValue::Array(dex_methods(&fixtures_dir().join(format!("java-{set}.dex")))),
                ),
            ])
        })
        .collect();
    let exec = JsonValue::object([
        ("variant", JsonValue::str("modes")),
        ("sets", JsonValue::Array(exec_sets)),
    ]);
    differences.extend(mode_difference_with(
        tool, "exec", "exec", &exec, 3600, true,
    ));

    // probe: an equal record, a different one, a static element, a string call, a refusal
    // and a record that cannot run.
    let int = |v: i64| JsonValue::object([("t", JsonValue::str("int")), ("v", JsonValue::int(v))]);
    let string =
        |v: &str| JsonValue::object([("t", JsonValue::str("string")), ("v", JsonValue::str(v))]);
    let call = |class: &str, name: &str, descriptor: &str, args: Vec<JsonValue>| {
        JsonValue::object([
            ("kind", JsonValue::str("call")),
            ("class", JsonValue::str(class)),
            ("name", JsonValue::str(name)),
            ("descriptor", JsonValue::str(descriptor)),
            ("receiver", JsonValue::Null),
            ("args", JsonValue::Array(args)),
        ])
    };
    let record = |id: &str, root: JsonValue, value: JsonValue| {
        JsonValue::object([("id", JsonValue::str(id)), ("root", root), ("value", value)])
    };
    let arith = "Lfx/java/arith/Arith;";
    let records = vec![
        record(
            "binary",
            call(arith, "intBinary", "(II)I", vec![int(7), int(3)]),
            int(0),
        ),
        record(
            "element",
            JsonValue::object([
                ("kind", JsonValue::str("static-element")),
                (
                    "field",
                    JsonValue::object([
                        ("class", JsonValue::str("Lfx/java/statics/Statics;")),
                        ("name", JsonValue::str("ARRAY")),
                        ("descriptor", JsonValue::str("[I")),
                    ]),
                ),
                ("indices", JsonValue::Array(vec![JsonValue::int(1)])),
            ]),
            int(2),
        ),
        record(
            "repeat",
            call(
                "Lfx/java/strings/Strings;",
                "repeat",
                "(Ljava/lang/String;I)Ljava/lang/String;",
                vec![string("ab"), int(3)],
            ),
            string("ababab"),
        ),
        record(
            "other",
            JsonValue::object([("kind", JsonValue::str("other"))]),
            int(1),
        ),
        record(
            "missing",
            call("Lno/such/Class;", "f", "()I", Vec::new()),
            int(1),
        ),
    ];
    let probe = JsonValue::object([
        ("deadline_ms", JsonValue::int(10_000)),
        (
            "classes",
            JsonValue::strs(
                ["arith", "statics", "strings"].map(|set| path_str(&dir.join(set).join("orig"))),
            ),
        ),
        ("records", JsonValue::Array(records)),
    ]);
    differences.extend(mode_difference(tool, "probe", "probe", &probe, 600));
    assert!(differences.is_empty(), "{}", differences.join("\n"));

    // Every request above had a server answer it: the comparison was not one-shot twice.
    let after = tool.server_stats();
    assert!(
        after.served - before.served >= n_quick as u64 + 2,
        "{before:?} -> {after:?}"
    );

    // Failures read alike: an option javac rejects, an input of the wrong shape.
    let bad_compile = JsonValue::object([
        ("sources", JsonValue::strs([path_str(&broken)])),
        ("flags", JsonValue::strs(["--no-such-javac-option"])),
        ("output", JsonValue::str(&path_str(&dir.join("bad-out")))),
    ]);
    let no_sets = JsonValue::object([("variant", JsonValue::str("no sets"))]);
    for (command, input) in [("compile", &bad_compile), ("exec", &no_sets)] {
        let one = tool
            .run_text(JavacheckMode::OneShot, command, input, None)
            .unwrap_err();
        let served = tool
            .run_text(JavacheckMode::Server, command, input, None)
            .unwrap_err();
        assert!(one.contains("exit status: 1"), "{one}");
        assert_eq!(one, served);
    }

    // A timeout kills the server running the request, and the next request gets a new one.
    let (slow_orig, slow_rec) = (dir.join("slow-orig"), dir.join("slow-rec"));
    for (side, out) in [("so", &slow_orig), ("sr", &slow_rec)] {
        javac(
            tool,
            &["--release", "17"],
            &[write(&dir.join(format!("{side}/q/Slow.java")), SLOW)],
            out,
        );
    }
    let slow = JsonValue::object([
        ("variant", JsonValue::str("modes-slow")),
        (
            "sets",
            JsonValue::Array(vec![JsonValue::object([
                ("name", JsonValue::str("q")),
                ("original", JsonValue::strs([path_str(&slow_orig)])),
                ("recompiled", JsonValue::strs([path_str(&slow_rec)])),
            ])]),
        ),
    ]);
    for mode in [JavacheckMode::OneShot, JavacheckMode::Server] {
        let err = tool
            .run_text(mode, "exec", &slow, Some(Duration::from_millis(200)))
            .unwrap_err();
        assert!(
            err.contains("did not finish within 0.2 s"),
            "{mode:?}: {err}"
        );
    }
    let parse = &requests[0].2;
    assert!(mode_difference(tool, "parse after a timeout", "parse", parse, 600).is_none());
    let last = tool.server_stats();
    assert!(last.dropped > after.dropped, "{after:?} -> {last:?}");
    assert!(last.served > after.served, "{after:?} -> {last:?}");

    // A server that dies in the middle of a request fails the call as a one-shot process
    // killed the same way would, and is replaced.
    #[cfg(target_os = "linux")]
    {
        let killed = std::thread::scope(|s| {
            let call = s.spawn(|| {
                tool.run_text(
                    JavacheckMode::Server,
                    "exec",
                    &slow,
                    Some(Duration::from_secs(600)),
                )
            });
            // The busy server is the one with a child JVM: kill it once it has one.
            let start = Instant::now();
            while start.elapsed() < Duration::from_secs(300) {
                if let Some(pid) = busy_server(&tool.server_pids()) {
                    let _ = std::process::Command::new("kill")
                        .args(["-9", &pid.to_string()])
                        .status();
                    break;
                }
                std::thread::sleep(Duration::from_millis(100));
            }
            call.join().unwrap()
        });
        let err = killed.unwrap_err();
        assert!(
            err.starts_with("javacheck exec failed (signal: 9 (SIGKILL))"),
            "{err}"
        );
        let before_parse = tool.server_stats();
        assert!(mode_difference(tool, "parse after a death", "parse", parse, 600).is_none());
        let end = tool.server_stats();
        assert!(end.dropped > last.dropped, "{last:?} -> {end:?}");
        assert!(
            end.served > before_parse.served,
            "{before_parse:?} -> {end:?}"
        );
    }
}

/// One of the `javacheck serve` processes `pids` (a pool's) that has a child process of its
/// own (an `exec` child JVM), from `/proc`.
#[cfg(target_os = "linux")]
fn busy_server(pids: &[u32]) -> Option<u32> {
    let me = std::process::id();
    let mut parent_of = Vec::new();
    for e in std::fs::read_dir("/proc").ok()?.flatten() {
        let Ok(pid) = e.file_name().to_string_lossy().parse::<u32>() else {
            continue;
        };
        let Ok(stat) = std::fs::read_to_string(e.path().join("stat")) else {
            continue;
        };
        // The parent pid is the second field after the parenthesised command name.
        let ppid = stat
            .rsplit_once(") ")
            .and_then(|(_, rest)| rest.split(' ').nth(1))
            .and_then(|p| p.parse::<u32>().ok());
        if let Some(ppid) = ppid {
            parent_of.push((pid, ppid));
        }
    }
    parent_of
        .iter()
        .filter(|(pid, ppid)| *ppid == me && pids.contains(pid))
        .map(|(pid, _)| *pid)
        .find(|pid| {
            let cmdline = std::fs::read(format!("/proc/{pid}/cmdline")).unwrap_or_default();
            let serve = cmdline.split(|b| *b == 0).any(|arg| arg == b"serve");
            serve && parent_of.iter().any(|(_, ppid)| ppid == pid)
        })
}

/// A source nested so deep that javac's parser overflows its stack in any JVM, warm or cold.
fn too_deep_for_javac(dir: &Path) -> PathBuf {
    let depth = 100_000;
    let body = format!("{}x{}", "(".repeat(depth), ")".repeat(depth));
    write(
        &dir.join("deep/Deep.java"),
        &format!("class Deep {{\n  int f(int x) {{\n    return {body};\n  }}\n}}\n"),
    )
}

#[test]
fn javac_ending_abnormally_is_an_internal_error_in_both_modes() {
    let Some(shared) =
        javacheck_or_skip("javac_ending_abnormally_is_an_internal_error_in_both_modes")
    else {
        return;
    };
    // A pool of its own, so that the counts are this test's.
    let own = shared.with_own_pool();
    let tool = &own;
    let dir = ScratchDir::new("javacheck-abnormal");
    let deep = too_deep_for_javac(dir.path());
    let good = write(
        &dir.join("good/Good.java"),
        "class Good {\n  int f(int x) {\n    return x + 1;\n  }\n}\n",
    );
    let compile = |source: &Path, out: &str| {
        JsonValue::object([
            ("sources", JsonValue::strs([path_str(source)])),
            ("output", JsonValue::str(&path_str(&dir.join(out)))),
        ])
    };
    let parse = JsonValue::object([("sources", JsonValue::strs([path_str(&deep)]))]);

    // javac's compile catches its own StackOverflowError, prints its "An exception has
    // occurred in the compiler" banner and fails without reporting an error. That is no
    // result: the call fails with javacheck's internal error, exit status 3, in both modes,
    // so that an oracle cannot read it as sources that compiled. (parse either rethrows the
    // error, or returns fewer trees than sources, which javacheck reports the same way.)
    for mode in [JavacheckMode::OneShot, JavacheckMode::Server] {
        for (command, input) in [
            ("compile", compile(&deep, "deep-out")),
            ("parse", parse.clone()),
        ] {
            let err = tool.run_text(mode, command, &input, None).unwrap_err();
            assert!(
                err.starts_with(&format!("javacheck {command} failed (exit status: 3)")),
                "{mode:?} {command}: {err}"
            );
            assert!(
                err.contains("StackOverflowError"),
                "{mode:?} {command}: {err}"
            );
            // javac's parse rethrows the error on recent JDKs; its compile never does.
            if command == "compile" {
                assert!(
                    err.contains("ended abnormally"),
                    "{mode:?} {command}: {err}"
                );
            }
        }
    }

    // A server warmed by good compiles meets the same input: it answers status 3, exits
    // and is retired, and the next request goes to a new server.
    for _ in 0..3 {
        let ok = tool
            .run_text(
                JavacheckMode::Server,
                "compile",
                &compile(&good, "good-out"),
                None,
            )
            .unwrap();
        assert!(ok.contains("\"success\": true"), "{ok}");
    }
    let warm = tool.server_stats();
    let err = tool
        .run_text(
            JavacheckMode::Server,
            "compile",
            &compile(&deep, "deep-out"),
            None,
        )
        .unwrap_err();
    assert!(err.contains("exit status: 3"), "{err}");
    let after = tool.server_stats();
    assert_eq!(after.dropped, warm.dropped + 1, "{warm:?} -> {after:?}");
    assert_eq!(after.started, warm.started, "{warm:?} -> {after:?}");
    let ok = tool
        .run_text(
            JavacheckMode::Server,
            "compile",
            &compile(&good, "good-out"),
            None,
        )
        .unwrap();
    assert!(ok.contains("\"success\": true"), "{ok}");
    let end = tool.server_stats();
    assert_eq!(end.started, after.started + 1, "{after:?} -> {end:?}");
    assert_eq!(end.served, after.served + 1, "{after:?} -> {end:?}");
}

#[test]
fn the_server_pool_keeps_at_most_its_cap_and_stops_idle_servers() {
    let Some(shared) =
        javacheck_or_skip("the_server_pool_keeps_at_most_its_cap_and_stops_idle_servers")
    else {
        return;
    };
    // At most one idle server, stopped after 2 s idle (the defaults: the test threads, 30 s).
    let own = shared.with_own_pool_limits(1, Duration::from_secs(2));
    let tool = &own;
    let dir = ScratchDir::new("javacheck-pool");
    let good = write(
        &dir.join("good/Good.java"),
        "class Good {\n  int f(int x) {\n    return x + 1;\n  }\n}\n",
    );
    let parse = JsonValue::object([("sources", JsonValue::strs([path_str(&good)]))]);

    // Calls at once each get a server of their own; only one of them stays in the pool.
    std::thread::scope(|s| {
        for _ in 0..3 {
            s.spawn(|| {
                tool.run_text(JavacheckMode::Server, "parse", &parse, None)
                    .unwrap()
            });
        }
    });
    let busy = tool.server_stats();
    assert!(busy.started >= 2, "{busy:?}");
    assert_eq!(busy.retired, busy.started - 1, "{busy:?}");
    assert_eq!(busy.dropped, 0, "{busy:?}");

    // The one left stops once it has been idle for its limit.
    let start = Instant::now();
    while tool.server_stats().retired < busy.started && start.elapsed() < Duration::from_secs(60) {
        std::thread::sleep(Duration::from_millis(200));
    }
    let idle = tool.server_stats();
    assert_eq!(idle.retired, idle.started, "{idle:?}");
    #[cfg(target_os = "linux")]
    for pid in tool.server_pids() {
        assert!(
            !Path::new(&format!("/proc/{pid}")).exists(),
            "server {pid} still runs"
        );
    }

    // The next call starts a server again.
    tool.run_text(JavacheckMode::Server, "parse", &parse, None)
        .unwrap();
    let end = tool.server_stats();
    assert_eq!(end.started, idle.started + 1, "{idle:?} -> {end:?}");
}
