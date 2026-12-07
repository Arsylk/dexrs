//! Smoke tests of `tools/javacheck`, the oracle tooling of `docs/DECOMPILE.md` §13 that needs
//! no decompiler: the two answers every oracle of the decompiler rests on.
//!
//! - `compile` runs javac with the §13.2 options and, under the FLOW stop policy, reports
//!   flow errors (definite assignment, unreachable code, missing return, unreported
//!   exceptions) together with attribution errors: a recompilation oracle that counted a
//!   failing unit as compiled would pass on anything.
//! - `exec` on a deliberately mutated copy of a fixture set reports the difference, and only
//!   it: an execution oracle that saw no difference would pass on anything.
//!
//! The rest of javacheck (the server mode, restarts, exclusions, every component) runs inside
//! the decompiler's oracles on every fixture, where a fault of its own fails them.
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

use std::path::{Path, PathBuf};
use std::time::Duration;

use dexrs_container::Artifact;
use dexrs_format::{Dex, EncodedValue, TypeIdx};
use dexrs_insn::{Format, Payload, RefKind, insns};
use dexrs_testkit::{
    Javacheck, JsonValue, ScratchDir, compile_java_fixture, fixtures_dir, java_fixture_sources,
    javacheck_or_skip,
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
// compile and exec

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
