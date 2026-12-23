//! Shared helpers of the integration tests: programs built from fixtures with the
//! platform-matched class set (`docs/DECOMPILE.md` §3), and their plans.

#![allow(
    dead_code,
    reason = "each test crate uses a different part of the helpers"
)]
#![allow(
    clippy::print_stderr,
    clippy::print_stdout,
    clippy::expect_used,
    clippy::unwrap_used,
    clippy::panic,
    clippy::indexing_slicing,
    reason = "test support: a skip is reported on stderr, and failures are the test's"
)]

pub mod exec_input;
pub mod oracle;
pub mod smali;

use std::path::Path;
use std::sync::LazyLock;

use dexrs_container::{Artifact, DexEntry};
use dexrs_decompile::DecompileOptions;
use dexrs_idioms::Plan;
use dexrs_model::{ClassSet, Program, Role};

/// The platform-matched class set, `None` (with the reason printed) when its inputs are
/// missing.
pub fn class_set() -> Option<&'static ClassSet> {
    static SET: LazyLock<Option<ClassSet>> = LazyLock::new(|| {
        let path = dexrs_testkit::platform_class_set_or_skip("dexrs-decompile tests")?;
        let bytes = std::fs::read(path).expect("read the class set");
        Some(ClassSet::from_bytes(bytes).expect("parse the class set"))
    });
    SET.as_ref()
}

/// The embedded framework class set.
pub fn embedded() -> &'static ClassSet {
    static SET: LazyLock<ClassSet> =
        LazyLock::new(|| dexrs_decompile::embedded_framework().expect("the embedded set"));
    &SET
}

/// The lines of a printed Kotlin file, numbered from 0, each cut at its first comment: empty
/// inside a block comment of several lines, where a fallback quotes the method's Java form or
/// its IR (`docs/KOTLIN.md` §6.1).
pub fn kotlin_code(text: &str) -> impl Iterator<Item = (usize, &str)> {
    let mut in_comment = false;
    text.lines().enumerate().map(move |(i, line)| {
        if in_comment {
            in_comment = !line.trim_end().ends_with("*/");
            return (i, "");
        }
        in_comment = line.trim() == "/*";
        (i, line.split("/*").next().unwrap_or(""))
    })
}

/// Opens an artifact, panicking with its path on failure.
pub fn open(path: &Path) -> Artifact {
    Artifact::open(path).unwrap_or_else(|e| panic!("open {}: {e}", path.display()))
}

/// The DEX entries of an artifact in load order.
pub fn entries(artifact: &Artifact) -> Vec<DexEntry<'_>> {
    artifact
        .dex_entries()
        .unwrap_or_else(|e| panic!("{}: {e}", artifact.path().display()))
}

/// A finished program of every entry, with `framework` joined and the reverse-reference
/// index built.
pub fn program<'a>(entries: &'a [DexEntry<'_>], framework: Option<&'a ClassSet>) -> Program<'a> {
    let mut program = Program::new();
    if let Some(set) = framework {
        program.set_framework(set).unwrap();
    }
    for entry in entries {
        let dex = entry.open().unwrap_or_else(|e| panic!("{entry}: {e}"));
        program
            .add_dex_with(
                &entry.to_string(),
                dex,
                Role::Primary,
                entry.is_art_loadable(),
            )
            .unwrap_or_else(|e| panic!("{entry}: {e}"));
    }
    program.finish().unwrap();
    program.build_xrefs();
    program
}

/// Runs `f` on the program and plan of fixture file `name` (under `fixtures/dex`), joined
/// to `framework`.
pub fn with_fixture<R>(
    name: &str,
    framework: Option<&ClassSet>,
    opts: &DecompileOptions,
    f: impl FnOnce(&Program<'_>, &Plan) -> R,
) -> R {
    let path = dexrs_testkit::fixtures_dir().join(name);
    let artifact = open(&path);
    let entries = entries(&artifact);
    let program = program(&entries, framework);
    let plan = dexrs_decompile::plan(&program, opts, &dexrs_decompile::Hooks::none());
    f(&program, &plan)
}

/// The binary name of class `ty` (`fx/java/inner/Outer$In`).
pub fn binary(program: &Program<'_>, ty: dexrs_model::TypeId) -> String {
    let d = program.symbols().type_desc(ty);
    d.strip_prefix('L')
        .and_then(|d| d.strip_suffix(';'))
        .unwrap_or(d)
        .to_owned()
}

/// The class of binary name `name`.
pub fn class_named(program: &Program<'_>, name: &str) -> dexrs_model::ClassId {
    let ty = program
        .symbols()
        .lookup_type(&format!("L{name};"))
        .unwrap_or_else(|| panic!("no type {name}"));
    program
        .class_id(ty)
        .unwrap_or_else(|| panic!("{name} is not defined"))
}

/// Compiles `sources` (each a path under the source root, `t/A.java`, and its text)
/// together with the JDK's javac, `--release 17`, against `android.jar` when the SDK has it:
/// `None`, with the reason printed, without a JDK; else javac's diagnostics when it rejects
/// them.
pub fn javac(name: &str, sources: &[(&str, &str)]) -> Option<Result<(), String>> {
    let jdk = match dexrs_testkit::jdk() {
        Ok(jdk) => jdk,
        Err(why) => {
            eprintln!("{name}: skipped the javac check: {why}");
            return None;
        }
    };
    let scratch = dexrs_testkit::ScratchDir::new(&format!("decompile-{name}"));
    let mut files = Vec::new();
    for (path, text) in sources {
        let file = scratch.join("src").join(path);
        std::fs::create_dir_all(file.parent().expect("a source file has a directory"))
            .expect("create a source directory");
        std::fs::write(&file, text).expect("write a source file");
        files.push(file);
    }
    let mut cmd = std::process::Command::new(&jdk.javac);
    cmd.args([
        "--release",
        "17",
        "-nowarn",
        "-proc:none",
        "-encoding",
        "UTF-8",
    ]);
    if let Ok(android) = dexrs_testkit::android_jar() {
        cmd.arg("-cp").arg(android);
    }
    let out = cmd
        .arg("-d")
        .arg(scratch.join("classes"))
        .args(&files)
        .output()
        .expect("run javac");
    Some(if out.status.success() {
        Ok(())
    } else {
        Err(format!(
            "{}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        ))
    })
}

/// Compiles `sources` as [`javac`] does (without `android.jar`, so that they run on the
/// JDK) and runs class `main` (a binary name with dots) with the JDK's `java`: `None`, with
/// the reason printed, without a JDK; else what the run printed on its standard output, or
/// javac's diagnostics or the run's error output when either fails.
pub fn java_run(
    name: &str,
    sources: &[(&str, &str)],
    main: &str,
) -> Option<Result<String, String>> {
    let jdk = match dexrs_testkit::jdk() {
        Ok(jdk) => jdk,
        Err(why) => {
            eprintln!("{name}: skipped the run: {why}");
            return None;
        }
    };
    let scratch = dexrs_testkit::ScratchDir::new(&format!("decompile-run-{name}"));
    let mut files = Vec::new();
    for (path, text) in sources {
        let file = scratch.join("src").join(path);
        std::fs::create_dir_all(file.parent().expect("a source file has a directory"))
            .expect("create a source directory");
        std::fs::write(&file, text).expect("write a source file");
        files.push(file);
    }
    let classes = scratch.join("classes");
    let out = std::process::Command::new(&jdk.javac)
        .args([
            "--release",
            "17",
            "-nowarn",
            "-proc:none",
            "-encoding",
            "UTF-8",
        ])
        .arg("-d")
        .arg(&classes)
        .args(&files)
        .output()
        .expect("run javac");
    if !out.status.success() {
        return Some(Err(format!(
            "javac: {}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        )));
    }
    let run = std::process::Command::new(&jdk.java)
        .arg("-Xss1m")
        .arg("-cp")
        .arg(&classes)
        .arg(main)
        .output()
        .expect("run java");
    Some(if run.status.success() {
        Ok(String::from_utf8_lossy(&run.stdout).into_owned())
    } else {
        Err(format!(
            "java: {}{}",
            String::from_utf8_lossy(&run.stdout),
            String::from_utf8_lossy(&run.stderr)
        ))
    })
}

/// Whether the environment asks the oracles to assert their acceptance thresholds
/// (`DEXRS_ORACLE_ASSERT` set): without it they print their numbers and pass, because the
/// thresholds are met only once the idiom passes converge.
pub fn assert_thresholds() -> bool {
    std::env::var_os("DEXRS_ORACLE_ASSERT").is_some()
}
