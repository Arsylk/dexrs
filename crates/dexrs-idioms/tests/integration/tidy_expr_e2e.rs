//! The expression tidy passes and the tidy printing forms through the whole pipeline
//! (`dexrs_decompile`, tidy on by default) over `tests/data/tidy_expr/tidy_expr.dex` (d8
//! release) and `tidy_expr.debug.dex` (d8 debug), the Java of `tests/data/tidy_expr/src`:
//! what the decompiled members print, then the recompilation of the output with javac and its
//! execution against the original program (`tx.Shapes.main` prints what every method
//! computes), with tidy on and off. A test that needs a JDK skips with the reason when there
//! is none.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::print_stderr,
    clippy::indexing_slicing,
    reason = "tests assert on inputs they built themselves"
)]

use std::path::{Path, PathBuf};
use std::process::Command;

use dexrs_container::Artifact;
use dexrs_decompile::{DecompileOptions, Hooks};
use dexrs_model::{ClassSet, Program, Role};
use dexrs_testkit::ScratchDir;

/// The test data directory.
fn data() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/tidy_expr")
}

/// The embedded framework class set.
fn framework() -> ClassSet {
    dexrs_decompile::embedded_framework().expect("embedded framework")
}

/// The (path, text) of every unit of `dex`, decompiled with tidy on or off.
fn export(dex: &Path, tidy: bool) -> Vec<(String, String)> {
    let set = framework();
    let artifact = Artifact::open(dex).expect("open");
    let entries = artifact.dex_entries().expect("entries");
    let mut program = Program::new();
    program.set_framework(&set).expect("framework");
    for entry in &entries {
        let d = entry.open().expect("dex");
        program
            .add_dex_with(
                &entry.to_string(),
                d,
                Role::Primary,
                entry.is_art_loadable(),
            )
            .expect("add dex");
    }
    program.finish().expect("finish");
    program.build_xrefs();
    let opts = DecompileOptions {
        tidy,
        ..DecompileOptions::default()
    };
    let hooks = Hooks::none();
    let plan = dexrs_decompile::plan(&program, &opts, &hooks);
    let mut out = Vec::new();
    for unit in plan.unit_ids() {
        let o =
            dexrs_decompile::decompile_unit(&program, &plan, unit, &opts, &hooks).expect("unit");
        out.push((o.path, o.text));
    }
    out.sort();
    out
}

/// The text of the unit whose path ends with `file`.
fn unit<'a>(units: &'a [(String, String)], file: &str) -> &'a str {
    units
        .iter()
        .find(|(p, _)| p.ends_with(file))
        .map_or_else(|| panic!("no unit {file}"), |(_, t)| t.as_str())
}

/// The text of the member whose declaration line contains `head`, up to its closing brace
/// at the same indentation.
fn member<'a>(unit: &'a str, head: &str) -> &'a str {
    let start = unit
        .find(head)
        .unwrap_or_else(|| panic!("no `{head}` in\n{unit}"));
    let line_start = unit[..start].rfind('\n').map_or(0, |i| i + 1);
    let indent = &unit[line_start..start];
    let indent = &indent[..indent.len() - indent.trim_start().len()];
    let close = format!("\n{indent}}}");
    let end = unit[start..]
        .find(&close)
        .map_or(unit.len(), |i| start + i + close.len());
    &unit[line_start..end]
}

#[test]
fn the_release_build_prints_the_tidy_forms() {
    let units = export(&data().join("tidy_expr.dex"), true);
    let flags = unit(&units, "tx/Flags.java");
    assert!(
        member(flags, "void fn()")
            .contains("this.prop1 = true;\n        this.prop2 = true;\n        this.prop3 = true;"),
        "{flags}"
    );
    let s = unit(&units, "tx/Shapes.java");
    let has = |head: &str, text: &str| {
        let m = member(s, head);
        assert!(m.contains(text), "`{text}` not in\n{m}");
    };
    // Array initialisers (widened): the field-initialiser shape, a field of `this` filled in
    // a constructor, and a local published twice before its fills.
    assert!(
        s.contains("static long[] TABLE = new long[]{7L, -1L, 4886718345L, Long.MIN_VALUE};"),
        "{s}"
    );
    assert!(!s.contains("static {"), "{s}");
    has("Shapes() {", "this.cells = new int[]{1, 2, 3};");
    has("Shapes(int ", "int[] arr = new int[]{i, i + 1};");
    // A static filled outside its class's initialiser stays, its bytes in hex.
    has(
        "static void bytes()",
        "BYTES = arr;\n        arr[0] = (byte) 0xF4;",
    );
    // Hex operands, shift distances in decimal.
    has(
        "static int masks(",
        "(i & 0xFF) + (0x358049D7 ^ i) + (i | 0xFFFFFF00) + (int) (j & 0xFFFFFFFFL) + (i << 24) + \
         (0xFF << (i & 7))",
    );
    // Arithmetic signs; the minimum value prints without a sign and stays.
    has("static long signs(", "(long) (i - 3) + (j - 100000L)");
    has("static long signs(", "(long) (i - Integer.MIN_VALUE)");
    // Boolean values, with the statement forms the control-flow passes add.
    has("static boolean eqTrue(", "return z && !z2;");
    // Boxing (widened): the overload re-check drops what keeps its method, and keeps the
    // conversions whose removal would change it, compare references, print "null" instead of
    // throwing, or drop a null check.
    has("static String overDropped(", "return pick2(num);");
    has(
        "static String overKept(",
        "return pickOver(num.intValue());",
    );
    has(
        "static Object removeAt(",
        "return list.remove(num.intValue());",
    );
    has("static String appendBox(", "sb.append(Integer.valueOf(i))");
    has("static String concat(", "return \"\" + num.intValue();");
    has("static void unused(", "num.intValue();");
    has("static void compound(", "arr[0] += num;");
    has("static int sum(", "return num + i;");
    has("static boolean eqBoxed(", "num2.intValue()");
    // `this` qualifiers: no call on `this` keeps the qualifier in this unit.
    assert!(!s.contains("this.flags()"), "{s}");
}

#[test]
fn with_tidy_off_the_output_keeps_the_previous_forms() {
    let units = export(&data().join("tidy_expr.dex"), false);
    let s = unit(&units, "tx/Shapes.java");
    assert!(s.contains("(i & 255)"), "{s}");
    assert!(s.contains("(i + -3)"), "{s}");
    assert!(s.contains("arr[0] = (byte) -12;"), "{s}");
    assert!(s.contains("static {"), "{s}");
    assert!(s.contains("return pick2(num.intValue());"), "{s}");
}

#[test]
fn the_debug_build_keeps_its_named_locals() {
    let units = export(&data().join("tidy_expr.debug.dex"), true);
    let s = unit(&units, "tx/Shapes.java");
    // The array local has its source name: it stays, filled, and is published after.
    let m = member(s, "Shapes() {");
    assert!(
        m.contains("int[] a = new int[]{1, 2, 3};\n        this.cells = a;"),
        "{m}"
    );
    assert!(
        s.contains("static long[] TABLE = new long[]{7L, -1L, 4886718345L, Long.MIN_VALUE};"),
        "{s}"
    );
}

/// The number of tier markers (`/* dex-rs: tier N (..) */`) in `text`.
fn tier_markers(text: &str) -> usize {
    text.matches("/* dex-rs: tier").count()
}

#[test]
fn tidy_spends_no_budget_on_large_creations_and_keeps_every_tier() {
    // `tests/data/tidy_expr/src/tx/Big.java`: creations of 2^31 - 16, 50,000,000, 32 Mi,
    // 10 Mi and 65,536 elements that no store fills, in a static block, constructors, a
    // published local and a static field initialiser.
    for dex in ["tidy_expr.dex", "tidy_expr.debug.dex"] {
        let on = export(&data().join(dex), true);
        let off = export(&data().join(dex), false);
        assert_eq!(on.len(), off.len(), "{dex}");
        for ((path, t_on), (path_off, t_off)) in on.iter().zip(&off) {
            assert_eq!(path, path_off, "{dex}");
            for (tidy, t) in [(true, t_on), (false, t_off)] {
                assert!(
                    !t.contains("dex-rs: budget"),
                    "{dex} {path} with tidy {tidy} ran out of budget:\n{t}"
                );
            }
            assert!(
                tier_markers(t_on) <= tier_markers(t_off),
                "{dex} {path}: more tier markers with tidy on\n{t_on}\n---- tidy off\n{t_off}"
            );
        }
        for file in [
            "tx/Big.java",
            "tx/BigCtor.java",
            "tx/BigLocal.java",
            "tx/BigFill.java",
        ] {
            let t = unit(&on, file);
            assert_eq!(tier_markers(t), 0, "{dex} {file}:\n{t}");
        }
        let big = unit(&on, "tx/Big.java");
        assert!(big.contains(".toCharArray()) {"), "{big}");
        let ctor = unit(&on, "tx/BigCtor.java");
        assert!(ctor.contains("this.buf = new byte[33554432];"), "{ctor}");
        assert!(ctor.contains("this.buf = new byte[10485760];"), "{ctor}");
        assert!(ctor.contains("this.buf = new byte[65536];"), "{ctor}");
        let fill = unit(&on, "tx/BigFill.java");
        assert!(
            fill.contains("static int[] big = new int[50000000];"),
            "{fill}"
        );
        assert!(fill.contains("big[1] = 2;"), "{fill}");
    }
}

/// Compiles `sources` (path, text) with `javac` into `dir/classes` and runs `tx.Shapes`
/// from there; the standard output.
fn compile_and_run(jdk: &dexrs_testkit::Jdk, dir: &Path, sources: &[(String, String)]) -> String {
    let mut files = Vec::new();
    for (path, text) in sources {
        let file = dir.join("src").join(path);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, text).unwrap();
        files.push(file);
    }
    let classes = dir.join("classes");
    let out = Command::new(&jdk.javac)
        .arg("-nowarn")
        .arg("-encoding")
        .arg("UTF-8")
        .arg("-d")
        .arg(&classes)
        .args(&files)
        .output()
        .expect("javac runs");
    assert!(
        out.status.success(),
        "javac rejects {}:\n{}\n{}",
        dir.display(),
        String::from_utf8_lossy(&out.stderr),
        sources.iter().fold(String::new(), |mut acc, (p, t)| {
            acc.push_str("// ");
            acc.push_str(p);
            acc.push('\n');
            acc.push_str(t);
            acc
        })
    );
    let run = Command::new(&jdk.java)
        .arg("-cp")
        .arg(&classes)
        .arg("tx.Shapes")
        .output()
        .expect("java runs");
    assert!(
        run.status.success(),
        "tx.Shapes fails: {}",
        String::from_utf8_lossy(&run.stderr)
    );
    String::from_utf8(run.stdout).unwrap()
}

/// The original sources of `tests/data/tidy_expr/src`.
fn originals() -> Vec<(String, String)> {
    let dir = data().join("src/tx");
    let mut out: Vec<(String, String)> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|entry| {
            let path = entry.unwrap().path();
            let name = path.file_name().unwrap().to_string_lossy().into_owned();
            (
                format!("tx/{name}"),
                std::fs::read_to_string(&path).unwrap(),
            )
        })
        .collect();
    out.sort();
    out
}

#[test]
fn the_output_recompiles_and_runs_as_the_original_with_tidy_on_and_off() {
    let jdk = match dexrs_testkit::jdk() {
        Ok(j) => j,
        Err(why) => {
            eprintln!("the_output_recompiles_and_runs_as_the_original: skipped, {why}");
            return;
        }
    };
    let scratch = ScratchDir::new("idioms-tidy-expr");
    let expected = compile_and_run(jdk, &scratch.join("original"), &originals());
    assert!(expected.contains("truetruetrue"), "{expected}");
    for (dex, tidy) in [
        ("tidy_expr.dex", true),
        ("tidy_expr.dex", false),
        ("tidy_expr.debug.dex", true),
    ] {
        let units = export(&data().join(dex), tidy);
        let got = compile_and_run(jdk, &scratch.join(format!("{dex}-{tidy}")), &units);
        assert_eq!(got, expected, "{dex} with tidy {tidy}");
    }
}
