//! Regression test of the K4 `guarded()` fix (`reports/fix-guarded.json`): the Kotlin printer
//! prints nothing after a statement that cannot complete normally. It prints the fixture unit
//! end to end through `dexrs_decompile`, so it lives here rather than in `dexrs-kotlin`
//! (a dev-dependency there would make a cycle).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::print_stdout,
    clippy::print_stderr
)]

use std::path::Path;

/// The Kotlin text `dexrs_decompile` prints for the unit of `class` (dotted) in `dex`, with
/// the embedded framework and `--kotlin-lib` class path of fixture `set`, as `export`.
fn printed_kotlin(dex: &Path, set: &str, class: &str) -> String {
    let framework = dexrs_decompile::embedded_framework().expect("the embedded set");
    let artifact = dexrs_container::Artifact::open(dex).expect("open the fixture");
    let entries = artifact.dex_entries().expect("dex entries");
    let mut program = dexrs_model::Program::new();
    program.set_framework(&framework).expect("framework");
    for entry in &entries {
        let file = entry.open().expect("open dex");
        program
            .add_dex_with(
                &entry.to_string(),
                file,
                dexrs_model::Role::Primary,
                entry.is_art_loadable(),
            )
            .expect("add dex");
    }
    program.finish().expect("finish");
    program.build_xrefs();
    let opts = dexrs_decompile::DecompileOptions {
        target: dexrs_decompile::OutputTarget::Kotlin,
        kotlin_libraries: dexrs_testkit::kotlin_fixture_classpath(set).unwrap_or_default(),
        threads: 3,
        ..dexrs_decompile::DecompileOptions::default()
    };
    let hooks = dexrs_decompile::Hooks::none();
    let plan = dexrs_decompile::plan(&program, &opts, &hooks);
    let desc = format!("L{};", class.replace('.', "/"));
    let ty = program.symbols().lookup_type(&desc).expect("class type");
    let cid = program.class_id(ty).expect("class");
    let unit = plan.unit_of(cid).expect("unit");
    let out = dexrs_decompile::decompile_unit(&program, &plan, unit, &opts, &hooks)
        .expect("decompile the unit");
    assert!(
        Path::new(&out.path).extension().is_some_and(|e| e == "kt"),
        "{class} printed as Java: {}",
        out.path
    );
    out.text
}

/// The lines of the top-level function whose header contains `header`, through its `}`.
fn function_lines<'t>(text: &'t str, header: &str) -> Vec<&'t str> {
    let mut lines = text.lines().skip_while(|l| !l.contains(header));
    let mut out = Vec::new();
    for l in lines.by_ref() {
        out.push(l);
        if l == "}" {
            break;
        }
    }
    out
}

fn indent_of(l: &str) -> usize {
    l.len() - l.trim_start().len()
}

/// Gate 2 of K4 (`reports/stagegate-K4-2.json`): on d8 `guarded()` (try/catch/finally around
/// two suspension points) the labeled-blocks tidy pass copies the continuation `throw th`
/// of the catch-all path before a `break` that already follows the jump of another copy,
/// so the printed `catch (e: IllegalStateException)` read `r = -r; break@L2; throw th;
/// break@L2` with `var th: Throwable` assigned only in `catch (e: Throwable)`: kotlinc 2.4
/// rejects it ("variable 'th' must be initialized"). The Kotlin printer, like the Java one,
/// prints nothing after a statement that cannot complete normally, so no catch temp is read
/// on a path that does not assign it, and the function compiles.
#[test]
fn guarded_reads_no_unassigned_catch_temp() {
    let dex = dexrs_testkit::fixtures_dir().join("kotlin-coroutines.dex");
    let text = printed_kotlin(&dex, "coroutines", "fx.kotlin.coroutines.CoroutinesKt");
    let fun = function_lines(&text, "suspend fun guarded(");
    assert!(
        fun.first()
            .is_some_and(|l| l.contains("suspend fun guarded(fail: Boolean): Int")),
        "guarded() not printed as an inverted suspend function:\n{text}"
    );
    let body = fun.join("\n");
    for raw in [
        "invokeSuspend",
        "label",
        "COROUTINE_SUSPENDED",
        "$continuation",
    ] {
        assert!(!body.contains(raw), "raw machinery {raw:?} in:\n{body}");
    }
    // Locals declared without a value (the catch-path temps).
    let unassigned: Vec<&str> = fun
        .iter()
        .filter_map(|l| {
            let d = l.trim().strip_prefix("var ")?;
            (!d.contains('=')).then(|| d.split(':').next().unwrap_or(d).trim())
        })
        .collect();
    assert!(
        !unassigned.is_empty(),
        "expected the catch-all temp `var th: Throwable`:\n{body}"
    );
    let mut problems = Vec::new();
    for (i, l) in fun.iter().enumerate() {
        let t = l.trim();
        let ind = indent_of(l);
        // Nothing follows a jump in its block.
        let jump = t == "break"
            || t == "continue"
            || t.starts_with("break@")
            || t.starts_with("continue@")
            || t.starts_with("return")
            || t.starts_with("throw ");
        if jump {
            if let Some(n) = fun.get(i + 1) {
                if indent_of(n) == ind && !n.trim().starts_with('}') {
                    problems.push(format!("line {} follows a jump: {}", i + 2, n.trim()));
                }
            }
        }
        // Every read of a temp by `throw` is preceded by its store in the same block.
        for v in &unassigned {
            if t == format!("throw {v}") {
                let store = format!("{v} = ");
                let assigned = fun[..i]
                    .iter()
                    .rev()
                    .take_while(|p| indent_of(p) >= ind)
                    .any(|p| indent_of(p) == ind && p.trim().starts_with(&store));
                if !assigned {
                    problems.push(format!("line {}: {t} reads an unassigned {v}", i + 1));
                }
            }
        }
    }
    assert!(problems.is_empty(), "{}\n{body}", problems.join("\n"));
    if let Some(tool) = dexrs_testkit::ktcheck_or_skip("k4_guarded") {
        compile_kotlin(
            tool,
            &format!("package fx.kotlin.coroutines\n\nsuspend fun await(): Int = 1\n\n{body}\n"),
        );
    }
}

/// Compiles one Kotlin file against the toolchain's stdlib through `ktcheck` serve mode.
fn compile_kotlin(tool: &dexrs_testkit::Ktcheck, source: &str) {
    use dexrs_testkit::JsonValue;
    let dir = std::env::temp_dir().join(format!("dexrs-k4-guarded-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("out")).unwrap();
    let src = dir.join("Guarded.kt");
    std::fs::write(&src, source).unwrap();
    let stdlib = tool.kotlin().home.join("lib").join("kotlin-stdlib.jar");
    let input = JsonValue::object([
        (
            "sources",
            JsonValue::Array(vec![JsonValue::str(&src.display().to_string())]),
        ),
        (
            "classpath",
            JsonValue::Array(vec![JsonValue::str(&stdlib.display().to_string())]),
        ),
        ("flags", JsonValue::strs(["-nowarn"])),
        (
            "output",
            JsonValue::str(&dir.join("out").display().to_string()),
        ),
    ]);
    let resp = tool.run("compile", &input).expect("ktcheck compile");
    let _ = std::fs::remove_dir_all(&dir);
    assert!(
        resp.get("success")
            .and_then(JsonValue::as_bool)
            .unwrap_or(false),
        "kotlinc rejected:\n{source}\n{resp:?}"
    );
}
