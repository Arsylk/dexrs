//! Anonymous classes inlined at their creation site (`docs/DECOMPILE.md` §8, the
//! anonymous-classes and inner-classes rows; readability run R1).
//!
//! Two programs, decompiled through the whole pipeline with tidy on and off:
//!
//! - **Positives**, `tests/data/anon/src` (javac, then d8 debug `anon.dex`, d8 release
//!   `anon.release.dex` and R8 `anon.r8.dex`): one method per refusal the run lifts. L1, an
//!   anonymous class nested in another reading the outer instance through the outer class's
//!   enclosing instance (`this$0.this$0`, `AliCrackme_1`'s `Main$2$1`), and a member inner class
//!   whose constructor creates an anonymous class (hink's `DropdownPopup$1`); L2, a capture of
//!   a variable d8 assigns on two paths (a fresh copy before the creating statement); L3, an
//!   enclosing instance captured as a variable (an anonymous class in the superclass
//!   constructor's arguments of an inner class `In`, whose `this$0` is the instance enclosing
//!   `In`, read as `Anon.this`); L4, an instance held in a variable of the anonymous class's
//!   type (retyped to the written type); L5, a member reached through the creation itself; L6,
//!   an instance field initialiser of the anonymous body, also one holding anonymous classes
//!   (placed inside the initialiser it became). Every variant prints them inline, with no
//!   local class or member placement left, and its output recompiles with javac and prints
//!   what the original program prints.
//! - **Negatives**, `tests/data/anon/smali` (`anon_neg.dex`): anonymous classes no compiler
//!   writes and the pass must leave as local classes, each with its reason in the comment: a
//!   second creation site, a cast and a class literal naming the class, a store that may throw
//!   before the superclass constructor runs, a capture of a variable the creating loop
//!   assigns, created in the loop's condition (a copy before the loop would read it once),
//!   a constructor parameter nothing reads whose argument has an effect, and a literal stored
//!   into a final field (as an initialiser it would make a constant variable), and a class
//!   with a class nested in it that reads its instance (`C.this`), and a subclass of a class
//!   shaped as Kotlin's `BaseContinuationImpl` under R8 renaming (coroutine machinery, left
//!   for the Kotlin printer; the same class over a base without `Serializable` is inlined).
//!   Beside them the
//!   positive of the ignored-parameter rule, L7 (R8 drops an unread `this$0` field and keeps the
//!   parameter: the creation's `this` goes with it). The output recompiles and prints what
//!   the program computes.
//!
//! A test that needs a JDK skips with the reason when there is none.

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

/// The comment of an anonymous class placed as a local class.
const LOCAL: &str = "/* anonymous class placed as a local class by dex-rs";

/// The comment of an anonymous class placed as a member.
const MEMBER: &str = "anonymous class placed as a member by dex-rs";

/// The test data directory.
fn data() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/anon")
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

/// The variants of the positive program.
const VARIANTS: [&str; 3] = ["anon.dex", "anon.release.dex", "anon.r8.dex"];

#[test]
fn every_lifted_refusal_prints_its_class_at_the_creation_site() {
    for dex in VARIANTS {
        for tidy in [true, false] {
            let units = export(&data().join(dex), tidy);
            let s = unit(&units, "an/Anon.java");
            let at = format!("{dex} tidy {tidy}");
            assert!(!s.contains(LOCAL), "{at}: a local class is left\n{s}");
            assert!(!s.contains(MEMBER), "{at}: a member placement is left\n{s}");
            assert!(!s.contains("this$"), "{at}: an outer field is left\n{s}");
            assert!(!s.contains("val$"), "{at}: a captured field is left\n{s}");
            // L4: the variables of the anonymous types take the written types.
            let held = member(s, "String held()");
            assert!(held.contains(" = new Runnable() {"), "{at}\n{held}");
            assert!(
                held.contains(" = new ByteArrayOutputStream(8) {"),
                "{at}\n{held}"
            );
            // L5: a member only the anonymous class declares, through its creation.
            let direct = member(s, "int direct()");
            assert!(direct.contains("return new Object() {"), "{at}\n{direct}");
            assert!(direct.contains("}.twice(21);"), "{at}\n{direct}");
            // L1: the inner class reads the outer instance as `Anon.this`.
            let nested = member(s, "String nested(");
            assert!(nested.contains("new Thread() {"), "{at}\n{nested}");
            assert!(nested.contains("Anon.this.name"), "{at}\n{nested}");
            // L1: the member inner class's constructor holds the anonymous class.
            let popup = member(s, "Popup(String label)");
            assert!(
                popup.contains("this.action = new Runnable() {"),
                "{at}\n{popup}"
            );
            assert!(popup.contains("Anon.this"), "{at}\n{popup}");
            assert!(popup.contains("Popup.this"), "{at}\n{popup}");
            // L2: the variable assigned on two paths is copied before the creation.
            let copied = member(s, "String copied(");
            assert!(copied.contains("new Runnable() {"), "{at}\n{copied}");
            // L6: the constructor's store is the field's initialiser.
            let click = member(s, "Click click()");
            assert!(
                click.contains(
                    "final String label = Anon.this.name.toUpperCase() + Anon.this.count;"
                ),
                "{at}\n{click}"
            );
            // L6 with anonymous classes in the values: they print inside the initialisers.
            let nest3 = member(s, "Get nest3()");
            assert!(
                nest3.contains("final Runnable inner = new Runnable() {"),
                "{at}\n{nest3}"
            );
            assert!(
                nest3.contains("final Runnable picked = Anon.this.pick(new Runnable() {"),
                "{at}\n{nest3}"
            );
            // L3: the capture of the instance enclosing `In` reads as `Anon.this`.
            let in_super = member(s, "In() {");
            assert!(
                in_super.contains("super(new Runnable() {"),
                "{at}\n{in_super}"
            );
            assert!(in_super.contains("Anon.this"), "{at}\n{in_super}");
        }
    }
}

#[test]
fn the_negatives_stay_local_classes_with_their_reason() {
    for tidy in [true, false] {
        let units = export(&data().join("anon_neg.dex"), tidy);
        let s = unit(&units, "an/Neg.java");
        for (head, why) in [
            (
                "String twoSites(",
                "captures kept, anonymous class not created at one site",
            ),
            (
                "int cast()",
                "named by an expression other than its creation",
            ),
            (
                "boolean literal()",
                "named by an expression other than its creation",
            ),
            (
                "String early(",
                "constructor does more than call its superclass",
            ),
            (
                "int countdown(",
                "captures kept, captured value could not be extracted",
            ),
            (
                "String effect()",
                "an argument its constructor ignores has an effect",
            ),
            (
                "int constant()",
                "constructor stores a constant into a final field",
            ),
            ("int nestedThis()", "read as C.this by a class nested in it"),
            (
                "String coroutine(",
                "Kotlin coroutine machinery, left for the Kotlin printer",
            ),
        ] {
            let m = member(s, head);
            assert!(m.contains(&format!("{LOCAL}: {why}")), "{head}\n{m}");
        }
        // The class literal and the cast still name the local class.
        let literal = member(s, "boolean literal()");
        assert!(literal.contains(".getClass()"), "{literal}");
        assert!(literal.contains(".class"), "{literal}");
        assert!(member(s, "int cast()").contains("((C"), "{s}");
        // The loop condition creates the class from the variable the loop assigns.
        assert!(member(s, "int countdown(").contains("while (new C"), "{s}");
        // L7: a constructor parameter nothing reads goes with its pure argument (`this`).
        let ignored = member(s, "String ignored()");
        assert!(!ignored.contains(LOCAL), "{ignored}");
        assert!(ignored.contains("return new Object() {"), "{ignored}");
        assert!(
            member(s, "String effect()").contains("(noisy(this))"),
            "{s}"
        );
        // The same class over a base without the coroutine shape is inlined.
        let plain = member(s, "String plain(");
        assert!(!plain.contains(LOCAL), "{plain}");
        assert!(plain.contains(" = new Kc(ka) {"), "{plain}");
        // L4: a method the class declares and that overrides nothing, called through a local
        // of its type, is not found from a written supertype: the class stays local.
        let held = member(s, "int heldOwn()");
        assert!(
            held.contains(&format!(
                "{LOCAL}: named by an expression other than its creation"
            )),
            "{held}"
        );
        // L3: a captured value of the enclosing type that is not `this` stays a variable.
        let foreign = member(s, "String foreign(");
        assert!(!foreign.contains(LOCAL), "{foreign}");
        assert!(foreign.contains("return new Object() {"), "{foreign}");
        assert!(foreign.contains("neg != Neg.this"), "{foreign}");
        // L1: this$0 is written outside the constructor, so this$1.this$0 is no `Neg.this`.
        let chain = member(s, "int chain()");
        assert!(
            chain.contains(&format!(
                "{LOCAL}: captures kept, synthetic field written elsewhere"
            )),
            "{chain}"
        );
        assert!(chain.contains(".this.this$0 != null"), "{chain}");
        assert!(!chain.contains("Neg.this"), "{chain}");
        // L1: the creation passes another Neg, not the enclosing instance.
        let other = member(s, "int chainOther()");
        assert!(
            other.contains(&format!(
                "{LOCAL}: captures kept, synthetic field read through another object"
            )),
            "{other}"
        );
        assert!(other.contains(".this.this$0 != null"), "{other}");
        assert!(!other.contains("Neg.this"), "{other}");
    }
}

/// Compiles `sources` (path, text) with `javac` into `dir/classes` and runs `main` of class
/// `class` from there; the standard output.
fn compile_and_run(
    jdk: &dexrs_testkit::Jdk,
    dir: &Path,
    sources: &[(String, String)],
    class: &str,
) -> String {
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
        .arg("-Dfile.encoding=UTF-8")
        .arg("-cp")
        .arg(&classes)
        .arg(class)
        .output()
        .expect("java runs");
    assert!(
        run.status.success(),
        "{class} fails: {}",
        String::from_utf8_lossy(&run.stderr)
    );
    String::from_utf8_lossy(&run.stdout).into_owned()
}

/// The original sources of `tests/data/anon/src`.
fn originals() -> Vec<(String, String)> {
    let dir = data().join("src/an");
    let mut out: Vec<(String, String)> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|entry| {
            let path = entry.unwrap().path();
            let name = path.file_name().unwrap().to_string_lossy().into_owned();
            (
                format!("an/{name}"),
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
    let scratch = ScratchDir::new("idioms-anon");
    let expected = compile_and_run(jdk, &scratch.join("original"), &originals(), "an.Anon");
    for line in [
        "held buf:2 2 [run anon, run anon]",
        "direct 42",
        "nested x0:anon;x1:anon;",
        "popup 2 [p1anon2, p2anon2]",
        "copied [got v] [got v, got null]",
        "click ANON2!1 ANON2!2 ANON100!1",
        "nest3 ok3anon [inner3, picked3]",
        "inSuper 102 [in101, in102]",
    ] {
        assert!(expected.contains(line), "{line} not in {expected}");
    }
    for dex in VARIANTS {
        for tidy in [true, false] {
            let units = export(&data().join(dex), tidy);
            let got = compile_and_run(
                jdk,
                &scratch.join(format!("{dex}-{tidy}")),
                &units,
                "an.Anon",
            );
            assert_eq!(got, expected, "{dex} with tidy {tidy}");
        }
    }
}

#[test]
fn the_negatives_recompile_and_run_as_the_program() {
    let jdk = match dexrs_testkit::jdk() {
        Ok(j) => j,
        Err(why) => {
            eprintln!("the_negatives_recompile_and_run_as_the_program: skipped, {why}");
            return;
        }
    };
    let scratch = ScratchDir::new("idioms-anon-neg");
    for tidy in [true, false] {
        let units = export(&data().join("anon_neg.dex"), tidy);
        let got = compile_and_run(jdk, &scratch.join(format!("neg-{tidy}")), &units, "an.Neg");
        assert_eq!(
            got,
            "a\nb\n2\ntrue\n3\nignored\nnoisy\neffect\n7\n9\ncoro\nplain\n4\nsame\nother\n0\n1\n",
            "tidy {tidy}"
        );
    }
}
