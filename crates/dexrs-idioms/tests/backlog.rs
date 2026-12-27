//! The Phase 3 backlog rules of the idioms (`docs/DECOMPILE.md` §8 as amended for the plugin
//! phase) and legalise by printed names, each over a smali program shaped as R8 and kotlinc
//! emit it:
//!
//! - an `invoke-super` through a parameter of a static method prints through a synthesised
//!   `dexrs$super$m` helper (accessors row);
//! - an interface `<clinit>` with statements between its stores prints each field's
//!   initialiser through a `dexrs$clinit` helper (field initialisers row);
//! - a constructor R8 proved never called (`throw null`), whose superclass has no accessible
//!   constructor without parameters, prints `super(<cast defaults>); throw null;`
//!   (constructor prologue row);
//! - a class R8 left without a constructor, whose superclass has no accessible constructor
//!   without parameters, prints a synthesised `private` one that calls the stub's
//!   `super(<cast defaults>)` and throws `AssertionError`, marked in the source map and listed
//!   in `report.json` (`docs/DECOMPILE.md` §9, classes R8 left without a constructor);
//! - an anonymous class with captures that another unit names keeps its captures and prints
//!   as a member class, not as a local class finish would have to stub (inner row);
//! - legalise looks members up by the names the alias table prints, so that a member a name
//!   provider renamed never makes javac bind another one (legalise row, "Legalise and
//!   printed names").
//!
//! The backlog programs run through the whole pipeline (`dexrs_decompile::plan` and
//! `decompile_unit`), recompile as `docs/DECOMPILE.md` §13.2's final round does, and run
//! side by side with Java originals of the same behaviour under §13.3
//! (`tests/data/backlog/original`). The smali is assembled at test time with the jadx
//! distribution's smali jar (`SMALI_LIB` overrides its directory); a test without java, the
//! jar or a JDK is skipped with the reason printed.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::print_stderr,
    clippy::indexing_slicing,
    clippy::too_many_lines,
    reason = "tests assert on inputs they built themselves"
)]

mod class_common;

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::Command;

use dexrs_ast::{AliasTable, Tier};
use dexrs_container::Artifact;
use dexrs_decompile::{DecompileOptions, Hooks};
use dexrs_ir::Fuel;
use dexrs_model::{ClassSet, Program, Role};
use dexrs_testkit::{JsonValue, ScratchDir};

/// The jadx distribution's library directory, holding `smali-3.0.10.jar`.
const JADX_LIB: &str = "/opt/github/jadx/jadx-cli/build/install/jadx/lib";

/// The test data directory.
fn data(rel: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/data/backlog")
        .join(rel)
}

/// Assembles the smali files of `tests/data/backlog/<dir>` into `classes.dex` in a scratch
/// directory; `None`, with the reason printed, when java or the smali jar is missing.
fn assemble(test: &str, dir: &str) -> Option<(ScratchDir, PathBuf)> {
    assemble_from(test, &data(dir))
}

/// Assembles the smali files under `src` into `classes.dex` in a scratch directory, as
/// [`assemble`] does.
fn assemble_from(test: &str, src: &Path) -> Option<(ScratchDir, PathBuf)> {
    let lib = std::env::var_os("SMALI_LIB").map_or_else(|| PathBuf::from(JADX_LIB), PathBuf::from);
    if !lib.join("smali-3.0.10.jar").is_file() {
        eprintln!("{test}: skipped, no smali-3.0.10.jar in {}", lib.display());
        return None;
    }
    let scratch = ScratchDir::new(&format!("idioms-backlog-{test}"));
    let dex = scratch.join("classes.dex");
    let out = Command::new("java")
        .arg("-cp")
        .arg(format!("{}/*", lib.display()))
        .arg("com.android.tools.smali.smali.Main")
        .arg("a")
        .arg("--api")
        .arg("26")
        .arg("-o")
        .arg(&dex)
        .arg(src)
        .output();
    match out {
        Ok(o) if o.status.success() && dex.is_file() => Some((scratch, dex)),
        Ok(o) => panic!(
            "{test}: smali failed: {}",
            String::from_utf8_lossy(&o.stderr)
        ),
        Err(e) => {
            eprintln!("{test}: skipped, java cannot run: {e}");
            None
        }
    }
}

/// The embedded framework class set.
fn framework() -> ClassSet {
    dexrs_decompile::embedded_framework().expect("embedded framework")
}

/// The finished program of the DEX file `dex` joined to `set`, with its reverse index;
/// `f` runs over it (the entries must outlive it).
fn with_program<R>(dex: &Path, set: &ClassSet, f: impl FnOnce(&Program<'_>) -> R) -> R {
    let artifact = Artifact::open(dex).expect("open");
    let entries = artifact.dex_entries().expect("entries");
    let mut program = Program::new();
    program.set_framework(set).expect("framework");
    for entry in &entries {
        let dex = entry.open().expect("dex");
        program
            .add_dex_with(
                &entry.to_string(),
                dex,
                Role::Primary,
                entry.is_art_loadable(),
            )
            .expect("add dex");
    }
    program.finish().expect("finish");
    program.build_xrefs();
    f(&program)
}

/// A method printed below the statement tier: (binary class name, name, descriptor).
type Fallback = (String, String, String);

/// What the whole pipeline prints for every unit of `p`: (path, text) per unit, the methods
/// below the statement tier with their reasons, and the fallback list in §13.3's form.
struct Export {
    sources: Vec<(String, String)>,
    low: Vec<(String, Tier, Vec<String>)>,
    fallbacks: Vec<Fallback>,
}

impl Export {
    /// The text of the unit whose path ends with `file`.
    fn unit(&self, file: &str) -> &str {
        self.sources
            .iter()
            .find(|(p, _)| p.ends_with(file))
            .map_or_else(|| panic!("no unit {file}"), |(_, t)| t.as_str())
    }
}

/// Plans and decompiles every unit of `p` with no plugin.
fn export(p: &Program<'_>) -> Export {
    let opts = DecompileOptions::default();
    let hooks = Hooks::none();
    let plan = dexrs_decompile::plan(p, &opts, &hooks);
    let mut out = Export {
        sources: Vec::new(),
        low: Vec::new(),
        fallbacks: Vec::new(),
    };
    for unit in plan.unit_ids() {
        let o = dexrs_decompile::decompile_unit(p, &plan, unit, &opts, &hooks).expect("unit");
        for m in &o.methods {
            if m.has_code && m.hidden.is_none() && m.tier > Tier::Statement {
                out.low.push((m.name.clone(), m.tier, m.reasons.clone()));
                let (class, member) = m.name.split_once("->").unwrap();
                let at = member.find('(').unwrap();
                let binary = class[1..class.len() - 1].replace('/', ".");
                out.fallbacks
                    .push((binary, member[..at].to_owned(), member[at..].to_owned()));
            }
        }
        out.sources.push((o.path, o.text));
    }
    out
}

/// The text of the member of `unit` whose declaration line contains `head`, up to its
/// closing brace at the same indentation.
fn member_text<'a>(unit: &'a str, head: &str) -> &'a str {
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

/// Compiles `sources` (path, text) with javacheck's `compile` into `dir/classes` against
/// `classpath`, asserting that javac accepts them.
fn compile(
    jc: &dexrs_testkit::Javacheck,
    dir: &Path,
    sources: &[(String, String)],
    classpath: &[PathBuf],
) -> PathBuf {
    let mut files = Vec::new();
    for (path, text) in sources {
        let file = dir.join("src").join(path);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, text).unwrap();
        files.push(file.display().to_string());
    }
    let out = dir.join("classes");
    let r = jc
        .run_with_timeout(
            "compile",
            &JsonValue::object([
                ("sources", JsonValue::strs(&files)),
                (
                    "classpath",
                    JsonValue::strs(classpath.iter().map(|p| p.display().to_string())),
                ),
                ("output", JsonValue::str(&out.display().to_string())),
            ]),
            std::time::Duration::from_secs(600),
        )
        .unwrap();
    assert_eq!(
        r.get("success").and_then(JsonValue::as_bool),
        Some(true),
        "javac rejects {}:\n{}\n{}",
        dir.display(),
        r.to_pretty(),
        sources.iter().fold(String::new(), |mut acc, (p, t)| {
            acc.push_str("// ");
            acc.push_str(p);
            acc.push('\n');
            acc.push_str(t);
            acc
        })
    );
    out
}

/// The word after `marker` in `text` (up to the first character that cannot be in a Java
/// identifier).
fn word_after<'a>(text: &'a str, marker: &str) -> &'a str {
    let at = text
        .find(marker)
        .unwrap_or_else(|| panic!("no `{marker}` in\n{text}"))
        + marker.len();
    let rest = &text[at..];
    let end = rest
        .find(|c: char| !(c.is_alphanumeric() || c == '_' || c == '$'))
        .unwrap_or(rest.len());
    &rest[..end]
}

/// The Java originals of package `bl` (the behaviour the smali program has), with the names
/// the alias table derived for the anonymous class another unit names (`__ANON__`, its
/// field `__FIELD__`) taken from the export.
fn originals(e: &Export) -> Vec<(String, String)> {
    let pz = e.unit("bl/Pz.java");
    let anon = word_after(pz, "static class ");
    let field = word_after(pz, "final String ");
    let dir = data("original/bl");
    let mut out: Vec<(String, String)> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|entry| {
            let path = entry.unwrap().path();
            let name = path.file_name().unwrap().to_string_lossy().into_owned();
            let text = std::fs::read_to_string(&path)
                .unwrap()
                .replace("__ANON__", anon)
                .replace("__FIELD__", field);
            (format!("bl/{name}"), text)
        })
        .collect();
    out.sort();
    out
}

#[test]
fn an_invoke_super_through_a_parameter_prints_through_a_helper() {
    let Some((_s, dex)) = assemble("super-helper", "bl") else {
        return;
    };
    let set = framework();
    with_program(&dex, &set, |p| {
        let e = export(p);
        let sub = e.unit("bl/SubA.java");
        // One helper per method the static methods call through super, private, an instance
        // method of the class, declaring what the called method declares.
        for (head, body) in [
            (
                "private String dexrs$super$greet(int ",
                "return super.greet(",
            ),
            ("private void dexrs$super$bump()", "super.bump();"),
            (
                "private String dexrs$super$risky(String ",
                "return super.risky(",
            ),
        ] {
            let text = member_text(sub, head);
            assert!(text.contains(body), "{body} not in\n{text}");
        }
        assert!(
            member_text(sub, "private String dexrs$super$risky(").contains("throws IOException"),
            "{sub}"
        );
        // The static methods call it on their parameter, at tier 1.
        let greet = member_text(sub, "public static String callGreet(");
        assert!(greet.contains(".dexrs$super$greet("), "{greet}");
        let bump = member_text(sub, "public static int callBump(");
        assert_eq!(bump.matches(".dexrs$super$bump();").count(), 2, "{bump}");
        assert_eq!(sub.matches("dexrs$super$bump() {").count(), 1, "{sub}");
        let risky = member_text(sub, "public static String callRisky(");
        assert!(risky.contains(".dexrs$super$risky("), "{risky}");
        assert!(
            !e.low.iter().any(|(m, _, _)| m.starts_with("Lbl/SubA;")),
            "{:?}",
            e.low
        );
        // A generic static method whose type variable stands for the class's own (kotlinc's
        // `$suspendImpl`): the helper names only the class's variables, through an
        // unchecked cast of its argument, and the caller casts the erased result.
        let generic = e.unit("bl/GenSub.java");
        let helper = member_text(generic, "private Object dexrs$super$id(Object ");
        assert!(helper.contains("return super.id((S) "), "{helper}");
        let call = member_text(generic, "public static <S> S callId(");
        assert!(call.contains("(S) genSub.dexrs$super$id("), "{call}");
        assert!(
            !e.low.iter().any(|(m, _, _)| m.starts_with("Lbl/GenSub;")),
            "{:?}",
            e.low
        );
        // A result typed by the called method's own type variable: the helper returns the
        // erasure (its `super` call infers the variable from the erased argument), and the
        // caller casts it.
        let subg = e.unit("bl/SubG.java");
        let helper = member_text(subg, "private Object dexrs$super$pick(Object ");
        assert!(helper.contains("return super.pick("), "{helper}");
        let call = member_text(subg, "public static String callPick(");
        assert!(call.contains("(String) subG.dexrs$super$pick("), "{call}");
        assert!(
            !e.low.iter().any(|(m, _, _)| m.starts_with("Lbl/SubG;")),
            "{:?}",
            e.low
        );
        // A class declaring a method named as the helper would be: the helper takes `$2`.
        let clash = e.unit("bl/SubClash.java");
        let helper = member_text(clash, "private String dexrs$super$greet$2(int ");
        assert!(helper.contains("return super.greet("), "{helper}");
        let call = member_text(clash, "public static String callGreet(");
        assert!(call.contains(".dexrs$super$greet$2("), "{call}");
        // An instance method calling super on another instance shares it.
        let other = member_text(clash, "public String greetOther(");
        assert!(other.contains(".dexrs$super$greet$2("), "{other}");
        assert!(
            !e.low.iter().any(|(m, _, _)| m.starts_with("Lbl/SubClash;")),
            "{:?}",
            e.low
        );
    });
}

#[test]
fn a_constructor_r8_proved_uncalled_calls_super_with_cast_defaults() {
    let Some((_s, dex)) = assemble("throw-null", "bl") else {
        return;
    };
    let set = framework();
    with_program(&dex, &set, |p| {
        let e = export(p);
        // NB has no constructor without parameters: the one with the fewest parameters.
        let thn = member_text(e.unit("bl/Thn.java"), "private Thn(int ");
        assert!(thn.contains("super(null);"), "{thn}");
        assert!(thn.contains("throw null;"), "{thn}");
        // Two constructors of one arity: the null is cast to the chosen one's parameter.
        let thn2 = member_text(e.unit("bl/Thn2.java"), "Thn2(long ");
        assert!(
            thn2.contains("super((Integer) null);") || thn2.contains("super((String) null);"),
            "{thn2}"
        );
        // Primitive parameters take their typed zeros (a `byte` in hex with the tidy
        // printing of docs/DECOMPILE.md §8.1, which the export has on).
        let thn3 = member_text(e.unit("bl/Thn3.java"), "private Thn3(String ");
        assert!(
            thn3.contains("super((byte) 0, 0L);") || thn3.contains("super((byte) 0x00, 0L);"),
            "{thn3}"
        );
        // NioT(int), first in declaration order, declares IOException, which the
        // constructor may not: NioT(String), cast (two constructors of one arity).
        let io = member_text(e.unit("bl/ThnIo.java"), "private ThnIo(long ");
        assert!(io.contains("super((String) null);"), "{io}");
        assert!(io.contains("throw null;"), "{io}");
        // A framework superclass: FileInputStream(String) and (File) declare
        // FileNotFoundException, (FileDescriptor) nothing; all three take one argument.
        let fis = member_text(e.unit("bl/ThnFis.java"), "private ThnFis(int ");
        assert!(fis.contains("super((FileDescriptor) null);"), "{fis}");
        assert!(fis.contains("throw null;"), "{fis}");
        for c in [
            "Lbl/Thn;",
            "Lbl/Thn2;",
            "Lbl/Thn3;",
            "Lbl/ThnIo;",
            "Lbl/ThnFis;",
        ] {
            assert!(
                !e.low.iter().any(|(m, _, _)| m.starts_with(c)),
                "{c}: {:?}",
                e.low
            );
        }
        // A `throw null` constructor the program calls (CallThn.run): super(..) would run
        // NSide's constructor, which prints, where the DEX throws first. It keeps its tier
        // drop.
        let called = e.unit("bl/ThnCalled.java");
        assert!(!called.contains("throw null;"), "{called}");
        assert!(
            e.low
                .iter()
                .any(|(m, _, _)| m.starts_with("Lbl/ThnCalled;-><init>()V")),
            "{:?}\n{called}",
            e.low
        );
    });
}

/// A `throw null` constructor whose superclass's accessible constructors all declare a
/// checked exception gets no `super(<cast defaults>)` (the constructor declares none, JLS
/// §11.2.3) and keeps its tier drop: a program superclass, and `java.util.zip.ZipFile`. The
/// stubs `dexrs-decompile` prints for them have the same gap, so this program is not
/// recompiled.
#[test]
fn a_throw_null_constructor_whose_superclass_constructors_all_throw_keeps_its_tier_drop() {
    let Some((_s, dex)) = assemble("throw-null-throws", "tn") else {
        return;
    };
    let set = framework();
    with_program(&dex, &set, |p| {
        let e = export(p);
        for (unit, head, ctor) in [
            (
                "tn/ThnAll.java",
                "private ThnAll(",
                "Ltn/ThnAll;-><init>(I)V",
            ),
            ("tn/Zf.java", "private Zf(", "Ltn/Zf;-><init>(I)V"),
        ] {
            let text = e.unit(unit);
            assert!(!text.contains("throw null;"), "{text}");
            assert!(text.contains(head), "{text}");
            assert!(
                e.low.iter().any(|(m, _, _)| m.starts_with(ctor)),
                "{ctor}: {:?}\n{text}",
                e.low
            );
        }
    });
}

/// The text of the constructor synthesised for a class `simple` without one, with access
/// modifier `access`.
fn synthesised_ctor(access: &str, simple: &str, throws: &str, call: &str) -> String {
    format!(
        "    {access} {simple}(){throws} {{\n        {call}\n        \
         throw new AssertionError(\"dex-rs: no constructor in the input\");\n    }}"
    )
}

#[test]
fn a_class_r8_left_without_a_constructor_gets_a_synthesised_one() {
    let Some((_s, dex)) = assemble("no-ctor", "bl") else {
        return;
    };
    let set = framework();
    with_program(&dex, &set, |p| {
        let s = p.symbols();
        let opts = DecompileOptions::default();
        let hooks = Hooks::none();
        let plan = dexrs_decompile::plan(p, &opts, &hooks);
        let synthesised = ["NoCtor", "NoCtorFis", "NoCtorPriv", "NoCtorBase"];
        for simple in synthesised.iter().chain(&["NoCtorPlain", "NoCtorSub"]) {
            let ty = s.lookup_type(&format!("Lbl/{simple};")).unwrap();
            let def = p.class(ty).unwrap();
            // The input has no constructor.
            assert!(
                !def.methods.iter().any(
                    |m| s.get_method(m.id).and_then(|x| s.get_string(x.name)) == Some("<init>")
                ),
                "{simple}"
            );
            let unit = plan.unit_of(def.id).unwrap();
            let o = dexrs_decompile::decompile_unit(p, &plan, unit, &opts, &hooks).unwrap();
            let report = o.classes.iter().find(|c| c.class == def.id).unwrap();
            let marks = &o.source_map.synthesised;
            if !synthesised.contains(simple) {
                // Log() is public and NoCtorBase() protected: javac's default constructor
                // compiles.
                assert!(!o.text.contains(&format!("{simple}(")), "{}", o.text);
                assert!(!o.text.contains("AssertionError"), "{}", o.text);
                assert!(!report.synthesised_constructor);
                assert!(marks.is_empty(), "{marks:?}");
                continue;
            }
            let expected = match *simple {
                // NB(String), its one constructor of one parameter: a plain null.
                "NoCtor" => synthesised_ctor("private", simple, "", "super(null);"),
                // PrivBase() is private to another unit: PrivBase(int).
                "NoCtorPriv" => synthesised_ctor("private", simple, "", "super(0);"),
                // NoCtorSub, without a constructor either, extends it: protected, so that
                // javac's default constructor of NoCtorSub can call it.
                "NoCtorBase" => synthesised_ctor("protected", simple, "", "super(null);"),
                // FileInputStream's three constructors take one parameter each: the first in
                // descriptor order, its null cast, and the checked exception it declares.
                _ => synthesised_ctor(
                    "private",
                    simple,
                    " throws FileNotFoundException",
                    "super((File) null);",
                ),
            };
            assert!(o.text.contains(&expected), "{expected}\n{}", o.text);
            assert!(report.synthesised_constructor, "{report:?}");
            // The source map marks the constructor's range, which carries the class's id.
            let [mark] = marks.as_slice() else {
                panic!("{marks:?}");
            };
            assert_eq!(mark.id, dexrs_ast::SpanId::Class(def.id));
            let utf16: Vec<u16> = o.text.encode_utf16().collect();
            let start = usize::try_from(mark.start).unwrap();
            let end = usize::try_from(mark.end).unwrap();
            let marked = String::from_utf16(&utf16[start..end]).unwrap();
            assert_eq!(marked, expected.trim_start(), "{}", o.text);
            assert!(o.source_map.spans.contains(mark));
            assert!(
                o.source_map.to_text().contains("\nsynthesised class "),
                "{}",
                o.source_map.to_text()
            );
        }
        // A member class of Outer extending Outer's inner class In: the stub call
        // super(null, 0) becomes a qualified call, its null qualifier cast (javac rejects
        // `null.super(0)`).
        let outer = s.lookup_type("Lbl/Outer$NoCtorInner;").unwrap();
        let unit = plan.unit_of(p.class(outer).unwrap().id).unwrap();
        let o = dexrs_decompile::decompile_unit(p, &plan, unit, &opts, &hooks).unwrap();
        let expected = "    private NoCtorInner() {\n            ((Outer) null).super(0);\n            \
                        throw new AssertionError(\"dex-rs: no constructor in the input\");";
        assert!(o.text.contains(expected), "{expected}\n{}", o.text);
        assert!(!o.text.contains("null.super("), "{}", o.text);
        // report.json lists the classes; the export writes the marks into the `.java.map`.
        let scratch = ScratchDir::new("idioms-backlog-no-ctor-export");
        let report = dexrs_decompile::export(p, &plan, scratch.path(), &opts, &hooks);
        assert!(report.errors.is_empty(), "{:?}", report.errors);
        let json = JsonValue::parse(&report.to_json(false)).unwrap();
        let mut listed: Vec<String> = json
            .get("synthesised_constructors")
            .map(JsonValue::items)
            .unwrap_or_default()
            .iter()
            .filter_map(JsonValue::as_string)
            .collect();
        listed.sort();
        assert_eq!(
            listed,
            [
                "bl.NoCtor",
                "bl.NoCtorBase",
                "bl.NoCtorFis",
                "bl.NoCtorPriv",
                "bl.Outer$NoCtorInner"
            ],
            "{}",
            json.to_pretty()
        );
        let map = std::fs::read_to_string(scratch.join("bl/NoCtor.java.map")).unwrap();
        assert_eq!(map.matches("\nsynthesised class ").count(), 1, "{map}");
        let map = std::fs::read_to_string(scratch.join("bl/NoCtorPlain.java.map")).unwrap();
        assert!(!map.contains("synthesised"), "{map}");
    });
}

#[test]
fn an_interface_initialiser_with_statements_between_its_stores_uses_helpers() {
    let Some((_s, dex)) = assemble("iface-clinit", "bl") else {
        return;
    };
    let set = framework();
    with_program(&dex, &set, |p| {
        let e = export(p);
        let ifc = e.unit("bl/Ifc.java");
        // A store with nothing before it keeps its plain initialiser; the others call their
        // helper, which runs the statements before the store.
        assert!(ifc.contains("String A = Log.make(\"a\");"), "{ifc}");
        assert!(ifc.contains("List B = dexrs$clinit();"), "{ifc}");
        assert!(ifc.contains("int C = dexrs$clinit$2();"), "{ifc}");
        let b = member_text(ifc, "private static List dexrs$clinit()");
        let (peek, new) = (
            b.find("Log.peekIfc();").unwrap(),
            b.find("return new ArrayList();").unwrap(),
        );
        assert!(peek < new, "{b}");
        let c = member_text(ifc, "private static int dexrs$clinit$2()");
        let (note, count) = (
            c.find("Log.note(\"c\");").unwrap(),
            c.find("return Log.count();").unwrap(),
        );
        assert!(note < count, "{c}");
        assert!(!ifc.contains("static {"), "{ifc}");
        assert!(
            !e.low.iter().any(|(m, _, _)| m.starts_with("Lbl/Ifc;")),
            "{:?}",
            e.low
        );
        // A value d8 kept in a register for the next store reads as the field holding it.
        let reg = e.unit("bl/IfcReg.java");
        assert!(reg.contains("String A = Log.make(\"r\");"), "{reg}");
        assert!(reg.contains("String B = dexrs$clinit();"), "{reg}");
        let b = member_text(reg, "private static String dexrs$clinit()");
        assert!(b.contains("return String.valueOf(A.length());"), "{b}");
        // A statement between the stores reads a field of the interface: no helper, and the
        // interface keeps its fallback.
        let bad = e.unit("bl/IfcBad.java");
        assert!(!bad.contains("dexrs$clinit()"), "{bad}");
        assert!(bad.contains("= dexrs$clinitFailed();"), "{bad}");
        // A call after the last store (it reads that field, which the DEX stored first): in
        // the last helper it would run before the field is assigned. The fallback stays.
        let after = e.unit("bl/IfcAfter.java");
        assert!(!after.contains("dexrs$clinit()"), "{after}");
        assert!(after.contains("= dexrs$clinitFailed();"), "{after}");
        // The interface declares a method named as the first helper: the helper takes `$2`.
        let clash = e.unit("bl/IfcClash.java");
        assert!(clash.contains("String A = dexrs$clinit$2();"), "{clash}");
        let h = member_text(clash, "private static String dexrs$clinit$2()");
        assert!(h.contains("Log.note(\"clash\");"), "{h}");
        assert!(h.contains("return \"k\";"), "{h}");
        assert!(
            !e.low.iter().any(|(m, _, _)| m.starts_with("Lbl/IfcClash;")),
            "{:?}",
            e.low
        );
    });
}

#[test]
fn an_anonymous_class_another_unit_names_keeps_its_captures_as_a_member_class() {
    let Some((_s, dex)) = assemble("named-outside", "bl") else {
        return;
    };
    let set = framework();
    with_program(&dex, &set, |p| {
        let e = export(p);
        let pz = e.unit("bl/Pz.java");
        // Not placed in make() as a local class: a member class taking its capture.
        let make = member_text(pz, "public static Runnable make(");
        assert!(!make.contains("class "), "{pz}");
        assert!(
            !e.low.iter().any(|(m, _, _)| m.starts_with("Lbl/Pz")),
            "{:?}\n{pz}",
            e.low
        );
    });
}

#[test]
fn the_backlog_shapes_recompile_and_run_as_their_originals() {
    // `docs/DECOMPILE.md` §13.2 (the final round: the export compiles against the original
    // classes) and §13.3 (the original and the recompiled classes called side by side).
    let Some(jc) =
        dexrs_testkit::javacheck_or_skip("the_backlog_shapes_recompile_and_run_as_their_originals")
    else {
        return;
    };
    let Some((_s, dex)) = assemble("backlog-exec", "bl") else {
        return;
    };
    let set = framework();
    let e = with_program(&dex, &set, export);
    if std::env::var_os("DEXRS_BACKLOG_DUMP").is_some() {
        for (path, text) in &e.sources {
            eprintln!("// {path}\n{text}");
        }
    }
    let scratch = ScratchDir::new("idioms-backlog-exec");
    let original = compile(jc, &scratch.join("original"), &originals(&e), &[]);
    let mut classpath = vec![original.clone()];
    if let Ok(android) = dexrs_testkit::android_jar() {
        classpath.push(android);
    }
    let recompiled = compile(jc, &scratch.join("recompiled"), &e.sources, &classpath);
    // Subjects that reach a method printed below the statement tier are fallback-tainted
    // (§13.3): the interface whose initialiser keeps its fallback, nothing the tests above
    // require at tier 1.
    let tainted: Vec<JsonValue> = e
        .fallbacks
        .iter()
        .map(|(class, name, descriptor)| {
            JsonValue::object([
                ("class", JsonValue::str(class)),
                ("name", JsonValue::str(name)),
                ("descriptor", JsonValue::str(descriptor)),
            ])
        })
        .collect();
    let input = JsonValue::object([
        ("variant", JsonValue::str("idioms-backlog")),
        (
            "sets",
            JsonValue::Array(vec![JsonValue::object([
                ("name", JsonValue::str("idioms-backlog")),
                (
                    "original",
                    JsonValue::strs([original.display().to_string()]),
                ),
                (
                    "recompiled",
                    JsonValue::strs([recompiled.display().to_string()]),
                ),
                ("fallback_tainted", JsonValue::Array(tainted)),
            ])]),
        ),
    ]);
    let result = jc
        .run_with_timeout("exec", &input, std::time::Duration::from_secs(900))
        .unwrap();
    let sets = result.get("sets").map(JsonValue::items).unwrap_or_default();
    let [set] = sets else {
        panic!("one set: {}", result.to_pretty());
    };
    assert!(set.get("error").is_none(), "{}", result.to_pretty());
    let count = |v: &JsonValue, key: &str| v.get(key).and_then(JsonValue::as_u64).unwrap_or(0);
    let totals = result.get("totals").unwrap();
    let counts = set.get("counts").unwrap();
    eprintln!(
        "idioms-backlog exec: {} subjects, {} executed, {} missing, {} calls, {} executed calls, \
         {} differences",
        count(counts, "subjects"),
        count(counts, "subjects_executed"),
        count(counts, "subjects_missing"),
        count(counts, "calls"),
        count(counts, "executed"),
        count(totals, "differences")
    );
    assert_eq!(count(totals, "differences"), 0, "{}", result.to_pretty());
    assert_eq!(count(totals, "subjects_unrun"), 0, "{}", result.to_pretty());
    assert_eq!(count(totals, "abandoned"), 0, "{}", result.to_pretty());
    let subjects = set
        .get("subjects")
        .map(JsonValue::items)
        .unwrap_or_default();
    let find = |class: &str, name: &str, descriptor: Option<&str>| {
        subjects
            .iter()
            .find(|s| {
                let is = |k: &str, v: &str| {
                    s.get(k).and_then(JsonValue::as_string).as_deref() == Some(v)
                };
                is("class", class)
                    && is("name", name)
                    && descriptor.is_none_or(|d| is("descriptor", d))
            })
            .unwrap_or_else(|| panic!("no subject {class}.{name}: {}", result.to_pretty()))
    };
    // Each rule's code ran on the recompiled side and agreed. The originals of the
    // interfaces are classes whose static blocks keep the DEX's order (Java gives an
    // interface none), and those of the `throw null` constructors raise the exception while
    // computing their super(..) argument, before the superclass constructor would run, as
    // the DEX does. A class R8 left without a constructor has none in the DEX, but its Java
    // original needs one: a private one that behaves as the synthesised one, so that the
    // call of that subject agrees; the class's other members and initialiser ran as well.
    for (class, name, descriptor) in [
        ("bl.SubA", "callGreet", None),
        ("bl.SubA", "callBump", None),
        ("bl.SubA", "callRisky", None),
        ("bl.GenSub", "callId", None),
        ("bl.SubG", "callPick", None),
        ("bl.SubClash", "callGreet", None),
        ("bl.Ifc", "<clinit>", None),
        ("bl.IfcReg", "<clinit>", None),
        ("bl.IfcClash", "<clinit>", None),
        ("bl.Log", "peekIfc", None),
        ("bl.Use", "fields", None),
        ("bl.Thn", "<init>", Some("(I)V")),
        ("bl.Thn2", "<init>", Some("(J)V")),
        ("bl.Thn3", "<init>", Some("(Ljava/lang/String;)V")),
        ("bl.ThnIo", "<init>", Some("(J)V")),
        ("bl.ThnFis", "<init>", Some("(I)V")),
        ("bl.Pz", "make", None),
        ("bl.PzUse", "is", None),
        ("bl.NoCtor", "<init>", Some("()V")),
        ("bl.NoCtor", "<clinit>", None),
        ("bl.NoCtor", "twice", None),
        ("bl.NoCtorFis", "<init>", Some("()V")),
        ("bl.NoCtorFis", "isStream", None),
        ("bl.NoCtorPriv", "<init>", Some("()V")),
        ("bl.NoCtorPriv", "triple", None),
        ("bl.NoCtorPlain", "<init>", Some("()V")),
        ("bl.NoCtorPlain", "plus", None),
        // NoCtorBase is abstract: its constructor runs through NoCtorSub's.
        ("bl.NoCtorBase", "name", None),
        ("bl.NoCtorSub", "<init>", Some("()V")),
        ("bl.NoCtorSub", "four", None),
        ("bl.Outer$NoCtorInner", "<init>", Some("()V")),
        ("bl.Outer$NoCtorInner", "seven", None),
    ] {
        let s = find(class, name, descriptor);
        assert!(
            count(s, "executed") >= 1,
            "{class}.{name} not executed: {}",
            s.to_pretty()
        );
        assert_eq!(count(s, "differences"), 0, "{}", s.to_pretty());
    }
}

/// The ids of `Lln/Base;->a:I` and `Lln/Base;->go(Ljava/lang/Object;)Ljava/lang/String;`
/// renamed `count` and `run`, as a name provider might propose them (`docs/PLUGINS.md`
/// §4.3): names other members of `Sub` already have. The plan's own rules would refuse the
/// method rename (an overload of the same arity); the test sets the table directly to see
/// what legalise does with names that bind elsewhere.
fn renamed(p: &Program<'_>) -> AliasTable {
    let s = p.symbols();
    let mut t = AliasTable::new();
    let field = s
        .field_ids()
        .find(|f| s.field_descriptor(*f) == "Lln/Base;->a:I")
        .expect("Base.a");
    t.rename_field(field, "count", "a");
    let method = s
        .method_ids()
        .find(|m| s.method_descriptor(*m) == "Lln/Base;->go(Ljava/lang/Object;)Ljava/lang/String;")
        .expect("Base.go");
    t.rename_method(method, "run", "go");
    t
}

#[test]
fn legalise_binds_members_by_their_printed_names() {
    let Some((_s, dex)) = assemble("printed-names", "ln") else {
        return;
    };
    let set = framework();
    let sources: Vec<(String, String)> = with_program(&dex, &set, |p| {
        let (plan, groups) = class_common::plan_units_with(p, None, renamed(p));
        let lift = |m| class_common::lift_one(p, m);
        let mut out = Vec::new();
        for (id, top, classes) in &groups {
            let mut u = class_common::build_unit(p, *id, *top, classes);
            let facts = class_common::facts_with(p, &plan, &u, &lift);
            let mut unit = u.unit.clone();
            let mut fuel = Fuel::new(200_000_000);
            let report = dexrs_idioms::run_idioms(
                &mut unit,
                &facts,
                dexrs_idioms::IdiomTarget::Java,
                &mut fuel,
            );
            assert!(!report.budget_exhausted, "budget");
            u.unit = unit;
            let desc = p.symbols().type_desc(p.class_by_id(*top).ty);
            let path = format!("{}.java", &desc[1..desc.len() - 1]);
            out.push((path, class_common::java(p, &plan, &u.unit)));
        }
        out
    });
    let user = &sources
        .iter()
        .find(|(p, _)| p == "ln/User.java")
        .expect("User")
        .1;
    // `s.count` would bind Sub's own field, `s.run("x")` Sub's run(String).
    assert!(user.contains("((Base) "), "{user}");
    assert!(user.contains(").count;"), "{user}");
    assert!(user.contains(".run((Object) \"x\")"), "{user}");
    // javac binds what the bytecode named.
    let Some(jc) =
        dexrs_testkit::javacheck_or_skip("legalise_binds_members_by_their_printed_names")
    else {
        return;
    };
    let scratch = ScratchDir::new("idioms-printed-names");
    let classes = compile(jc, &scratch.join("recompiled"), &sources, &[]);
    let javap = Command::new("javap")
        .arg("-c")
        .arg("-p")
        .arg(classes.join("ln/User.class"))
        .output();
    let Ok(javap) = javap else {
        eprintln!("legalise_binds_members_by_their_printed_names: skipped javap, it cannot run");
        return;
    };
    let code = String::from_utf8_lossy(&javap.stdout);
    assert!(code.contains("Field ln/Base.count:I"), "{code}");
    assert!(!code.contains("Field ln/Sub.count:I"), "{code}");
    assert!(
        code.contains(".run:(Ljava/lang/Object;)Ljava/lang/String;"),
        "{code}"
    );
    assert!(
        !code.contains(".run:(Ljava/lang/String;)Ljava/lang/String;"),
        "{code}"
    );
}

/// Replaces every call of `Class.forName(String)` in `unit` with the extern call of the same
/// framework method (`docs/DEOBF.md` §2.2: what the deobfuscation stage makes of a method
/// the program has no id for); returns how many it replaced.
fn forname_as_extern(program: &Program<'_>, unit: &mut dexrs_ast::UnitAst) -> usize {
    use dexrs_ast::{ExprKind, MemberAst};
    use dexrs_ir::InvokeTarget;
    let symbols = program.symbols();
    let class = symbols.lookup_type("Ljava/lang/Class;").expect("Class");
    let mut replaced = 0;
    for c in &mut unit.classes {
        for m in &mut c.members {
            let MemberAst::Method(m) = m else {
                continue;
            };
            dexrs_idioms::walk::rewrite_exprs(&mut m.body.stmts, |e| {
                let ExprKind::Call {
                    target: InvokeTarget::Method(t),
                    kind,
                    args,
                    ..
                } = &e.kind
                else {
                    return false;
                };
                if symbols.method_descriptor(*t)
                    != "Ljava/lang/Class;->forName(Ljava/lang/String;)Ljava/lang/Class;"
                {
                    return false;
                }
                e.kind = ExprKind::ExternCall {
                    class,
                    name: "forName".into(),
                    descriptor: "(Ljava/lang/String;)Ljava/lang/Class;".into(),
                    kind: *kind,
                    recv: None,
                    args: args.clone(),
                    type_args: Vec::new(),
                };
                replaced += 1;
                true
            });
        }
    }
    replaced
}

#[test]
fn an_extern_call_declaring_what_the_static_initialiser_raises_stays_in_the_block() {
    // The field initialisers row: a store whose value calls a method declaring a checked
    // exception `<clinit>` raises stays in the static block, which legalise wraps. An extern
    // call is judged by the declaration JVM method resolution finds in the class set.
    let Some((_s, dex)) = assemble("extern-throws", "ex") else {
        return;
    };
    let set = framework();
    with_program(&dex, &set, |p| {
        let s = p.symbols();
        let class = s.lookup_type("Ljava/lang/Class;").unwrap();
        let cnfe = s.lookup_type("Ljava/lang/ClassNotFoundException;");
        let decl = dexrs_types::resolve_framework_method(
            p,
            class,
            "forName",
            "(Ljava/lang/String;)Ljava/lang/Class;",
        )
        .expect("Class.forName in the class set");
        let Some(cnfe) = cnfe.filter(|t| decl.1.throws.contains(t)) else {
            panic!("Class.forName declares no ClassNotFoundException the program interns");
        };
        let clinit = s
            .method_ids()
            .find(|m| s.method_descriptor(*m) == "Lex/Ex;-><clinit>()V")
            .unwrap();
        let (plan, groups) = class_common::plan_units_edited(p, None, |parts| {
            parts.throws.insert(
                clinit,
                dexrs_idioms::MethodThrows {
                    raised: vec![cnfe].into(),
                    undeclarable: vec![cnfe].into(),
                    ..dexrs_idioms::MethodThrows::default()
                },
            );
        });
        let lift = |m| class_common::lift_one(p, m);
        let [(id, top, classes)] = groups.as_slice() else {
            panic!("one unit");
        };
        for extern_call in [false, true] {
            let mut u = class_common::build_unit(p, *id, *top, classes);
            if extern_call {
                assert_eq!(forname_as_extern(p, &mut u.unit), 1);
            }
            let facts = class_common::facts_with(p, &plan, &u, &lift);
            let mut unit = u.unit.clone();
            let mut fuel = Fuel::new(200_000_000);
            dexrs_idioms::class::run_class_passes(&mut unit, &facts, &mut fuel);
            u.unit = unit;
            let java = class_common::java(p, &plan, &u.unit);
            // K keeps its store in the static block; L, after it, too (no store moves across
            // another).
            assert!(java.contains("static {"), "extern {extern_call}:\n{java}");
            assert!(
                !java.contains("Class K = "),
                "extern {extern_call}: K took an initialiser:\n{java}"
            );
        }
    });
}

/// The class of `unit` whose type is `ty`, by position.
fn class_at(unit: &dexrs_ast::UnitAst, ty: dexrs_model::TypeId) -> usize {
    unit.classes
        .iter()
        .position(|c| c.ty == ty)
        .expect("class in the unit")
}

/// The names of the synthesised methods of `class` with prefix `prefix`, in order.
fn synth_names(class: &dexrs_ast::ClassAst, prefix: &str) -> Vec<String> {
    class
        .synth_methods()
        .filter(|s| s.name.starts_with(prefix))
        .map(|s| s.name.to_string())
        .collect()
}

#[test]
fn an_incremental_round_reuses_the_super_helper_whose_body_finish_set_aside() {
    // Finish's incremental round (`docs/DECOMPILE.md` §10) rebuilds one method and sets every
    // other body aside, synthesised ones included, before legalise runs on the rebuilt one:
    // legalise must recognise the class's helper by its name and parameters, not add a
    // second one (`dexrs$super$greet$2`).
    let Some((_s, dex)) = assemble("super-helper-rounds", "bl") else {
        return;
    };
    let set = framework();
    with_program(&dex, &set, |p| {
        let s = p.symbols();
        let (plan, groups) = class_common::plan_units(p, Some("bl/SubA"));
        let [(id, top, classes)] = groups.as_slice() else {
            panic!("one unit");
        };
        let lift = |m| class_common::lift_one(p, m);
        let u = class_common::build_unit(p, *id, *top, classes);
        let facts = class_common::facts_with(p, &plan, &u, &lift);
        let sub = s.lookup_type("Lbl/SubA;").unwrap();
        let call_greet = s
            .lookup_method_desc("Lbl/SubA;->callGreet(Lbl/SubA;I)Ljava/lang/String;")
            .unwrap();
        let built = u.unit.clone();
        let mut unit = u.unit.clone();
        let mut fuel = Fuel::new(200_000_000);
        let report = dexrs_idioms::run_idioms(
            &mut unit,
            &facts,
            dexrs_idioms::IdiomTarget::Java,
            &mut fuel,
        );
        assert!(!report.budget_exhausted, "budget");
        let ci = class_at(&unit, sub);
        let helpers = synth_names(&unit.classes[ci], "dexrs$super$");
        assert_eq!(
            helpers,
            ["dexrs$super$bump", "dexrs$super$greet", "dexrs$super$risky"],
            "{}",
            class_common::java(p, &plan, &unit)
        );
        // The round: every body set aside but callGreet's, which is rebuilt as structured.
        let rebuilt = built.classes[class_at(&built, sub)]
            .method(call_greet)
            .unwrap()
            .body
            .stmts
            .clone();
        for c in &mut unit.classes {
            for m in &mut c.members {
                match m {
                    dexrs_ast::MemberAst::Method(m) if m.id == call_greet => {
                        m.body.stmts = rebuilt.clone();
                    }
                    dexrs_ast::MemberAst::Method(m) => m.body.stmts.clear(),
                    dexrs_ast::MemberAst::Synth(m) => m.body.stmts.clear(),
                    _ => {}
                }
            }
        }
        let report = dexrs_idioms::run_legalise(&mut unit, &facts, &mut Fuel::new(200_000_000));
        assert!(!report.budget_exhausted, "budget");
        let c = &unit.classes[ci];
        assert_eq!(synth_names(c, "dexrs$super$"), helpers);
        let java = class_common::java(p, &plan, &unit);
        let greet = member_text(&java, "public static String callGreet(");
        assert!(greet.contains(".dexrs$super$greet("), "{java}");
        assert!(!java.contains("dexrs$super$greet$2"), "{java}");
    });
}

/// Writes smali files `(name, text)` under a new scratch directory and assembles them.
fn assemble_generated(
    test: &str,
    files: &[(String, String)],
) -> Option<(ScratchDir, ScratchDir, PathBuf)> {
    let src = ScratchDir::new(&format!("idioms-backlog-src-{test}"));
    for (name, text) in files {
        let path = src.join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, text).unwrap();
    }
    let (out, dex) = assemble_from(test, &src.join(""))?;
    Some((src, out, dex))
}

/// A public class `desc` extending `sup` with a public constructor without parameters and
/// the extra `members`.
fn smali_class(desc: &str, sup: &str, members: &str) -> String {
    format!(
        ".class public {desc}\n.super {sup}\n\n.method public constructor <init>()V\n    \
         .registers 1\n    invoke-direct {{p0}}, {sup}-><init>()V\n    return-void\n.end method\n\n\
         {members}"
    )
}

#[test]
fn a_class_gets_at_most_64_super_helpers() {
    // 65 static methods each calling another superclass method through `invoke-super` on
    // their parameter: 64 helpers, and the method needing a 65th keeps its tier drop.
    let mut sup = String::new();
    let mut sub = String::new();
    for k in 0..65 {
        let _ = write!(
            sup,
            ".method public m{k}()V\n    .registers 1\n    return-void\n.end method\n\n"
        );
        let _ = write!(
            sub,
            ".method public static c{k}(Lcap/SubMany;)V\n    .registers 1\n    \
             invoke-super {{p0}}, Lcap/SupMany;->m{k}()V\n    return-void\n.end method\n\n"
        );
    }
    let files = [
        (
            "cap/SupMany.smali".to_owned(),
            smali_class("Lcap/SupMany;", "Ljava/lang/Object;", &sup),
        ),
        (
            "cap/SubMany.smali".to_owned(),
            smali_class("Lcap/SubMany;", "Lcap/SupMany;", &sub),
        ),
    ];
    let Some((_src, _out, dex)) = assemble_generated("super-cap", &files) else {
        return;
    };
    let set = framework();
    with_program(&dex, &set, |p| {
        let e = export(p);
        let text = e.unit("cap/SubMany.java");
        assert_eq!(
            text.matches("private void dexrs$super$m").count(),
            64,
            "{text}"
        );
        let low: Vec<_> = e
            .low
            .iter()
            .filter(|(m, _, _)| m.starts_with("Lcap/SubMany;"))
            .collect();
        assert_eq!(low.len(), 1, "{low:?}");
        assert!(
            low[0].2.iter().any(|r| r.contains("invoke-super")),
            "{low:?}"
        );
    });
}

#[test]
fn an_interface_gets_at_most_64_initialiser_helpers() {
    // Interfaces whose every field's store follows a call: 64 helpers fit, 65 do not (the
    // interface keeps its fallback).
    let iface = |name: &str, n: usize| {
        let mut fields = String::new();
        let mut code = String::new();
        for k in 0..n {
            let _ = writeln!(fields, ".field public static final f{k}:I");
            let _ = write!(
                code,
                "    const-string v0, \"{k}\"\n    invoke-static {{v0}}, Lcap/L;->note(Ljava/lang/String;)V\n    \
                 invoke-static {{}}, Lcap/L;->count()I\n    move-result v0\n    sput v0, Lcap/{name};->f{k}:I\n"
            );
        }
        format!(
            ".class public interface abstract Lcap/{name};\n.super Ljava/lang/Object;\n\n{fields}\n\
             .method static constructor <clinit>()V\n    .registers 1\n{code}    return-void\n.end method\n"
        )
    };
    let log = smali_class(
        "Lcap/L;",
        "Ljava/lang/Object;",
        ".field public static n:I\n\n\
         .method public static note(Ljava/lang/String;)V\n    .registers 2\n    sget v0, Lcap/L;->n:I\n    \
         add-int/lit8 v0, v0, 0x1\n    sput v0, Lcap/L;->n:I\n    return-void\n.end method\n\n\
         .method public static count()I\n    .registers 1\n    sget v0, Lcap/L;->n:I\n    return v0\n.end method\n",
    );
    let files = [
        ("cap/L.smali".to_owned(), log),
        ("cap/I64.smali".to_owned(), iface("I64", 64)),
        ("cap/I65.smali".to_owned(), iface("I65", 65)),
    ];
    let Some((_src, _out, dex)) = assemble_generated("iface-cap", &files) else {
        return;
    };
    let set = framework();
    with_program(&dex, &set, |p| {
        let e = export(p);
        let fits = e.unit("cap/I64.java");
        assert!(fits.contains("int f63 = dexrs$clinit$64();"), "{fits}");
        assert!(!fits.contains("dexrs$clinitFailed"), "{fits}");
        let over = e.unit("cap/I65.java");
        assert!(!over.contains("dexrs$clinit()"), "{over}");
        assert!(over.contains("dexrs$clinitFailed"), "{over}");
    });
}

/// The fuel `run_class_passes` spends on the unit whose top-level class descriptor contains
/// `only`, and its verdicts, with a budget of `budget` units.
fn class_passes_spend(
    p: &Program<'_>,
    only: &str,
    budget: u64,
) -> (u64, Vec<dexrs_idioms::class::ClassVerdict>) {
    let (plan, groups) = class_common::plan_units(p, Some(only));
    let [(id, top, classes)] = groups.as_slice() else {
        panic!("one unit");
    };
    let lift = |m| class_common::lift_one(p, m);
    let u = class_common::build_unit(p, *id, *top, classes);
    let facts = class_common::facts_with(p, &plan, &u, &lift);
    let mut unit = u.unit.clone();
    let mut fuel = Fuel::new(budget);
    let verdicts = dexrs_idioms::class::run_class_passes(&mut unit, &facts, &mut fuel);
    (budget - fuel.remaining(), verdicts)
}

#[test]
fn an_interface_initialiser_walked_for_helpers_is_charged_to_the_fuel() {
    // R8-shaped hostile input: `Object x = H.e(); F = x; F = x;` k times in an interface's
    // `<clinit>`. The static stores stop at the first statement; the walk for helpers reads
    // every statement and is charged for each (so a budget short of it stops there, with
    // the reason `budget`), and whether F has one store is read once.
    const K: usize = 3000;
    let mut code = String::new();
    for k in 0..K {
        let r = k % 200;
        let _ = write!(
            code,
            "    invoke-static {{}}, Lhf/H;->e()Ljava/lang/Object;\n    move-result-object v{r}\n    \
             sput-object v{r}, Lhf/I;->F:Ljava/lang/Object;\n    sput-object v{r}, Lhf/I;->F:Ljava/lang/Object;\n"
        );
    }
    let files = [
        (
            "hf/H.smali".to_owned(),
            smali_class(
                "Lhf/H;",
                "Ljava/lang/Object;",
                ".method public static e()Ljava/lang/Object;\n    .registers 1\n    \
                 new-instance v0, Ljava/lang/Object;\n    invoke-direct {v0}, Ljava/lang/Object;-><init>()V\n    \
                 return-object v0\n.end method\n",
            ),
        ),
        (
            "hf/I.smali".to_owned(),
            format!(
                ".class public interface abstract Lhf/I;\n.super Ljava/lang/Object;\n\n\
                 .field public static final F:Ljava/lang/Object;\n\n\
                 .method static constructor <clinit>()V\n    .registers 200\n{code}    return-void\n.end method\n"
            ),
        ),
    ];
    let Some((_src, _out, dex)) = assemble_generated("iface-fuel", &files) else {
        return;
    };
    let set = framework();
    with_program(&dex, &set, |p| {
        let s = p.symbols();
        let clinit = s.lookup_method_desc("Lhf/I;-><clinit>()V").unwrap();
        let key = dexrs_ast::MemberKey::Method(clinit);
        let verdict = |vs: &[dexrs_idioms::class::ClassVerdict]| {
            vs.iter()
                .filter(|v| v.pass == "field initialisers" && v.subject == key)
                .map(|v| v.reason)
                .collect::<Vec<_>>()
        };
        let start = std::time::Instant::now();
        let (spent, verdicts) = class_passes_spend(p, "hf/I", u64::MAX);
        eprintln!(
            "iface-fuel: k {K}, {spent} units, {:.2} s (shared machine, debug)",
            start.elapsed().as_secs_f64()
        );
        let full = verdict(&verdicts);
        assert!(!full.contains(&"budget"), "{full:?}");
        // What the walk for helpers reads: every statement of the structured `<clinit>`.
        let (plan, groups) = class_common::plan_units(p, Some("hf/I"));
        let [(id, top, classes)] = groups.as_slice() else {
            panic!("one unit");
        };
        let _ = plan;
        let u = class_common::build_unit(p, *id, *top, classes);
        let body = &u.unit.classes[0].method(clinit).unwrap().body.stmts;
        let walk: u64 = body
            .iter()
            .map(|st| dexrs_idioms::walk::node_count(std::slice::from_ref(st)) as u64 + 1)
            .sum();
        assert!(walk >= 3 * K as u64, "{walk}");
        // A budget short of half that walk runs out in it.
        let (_, verdicts) = class_passes_spend(p, "hf/I", spent - walk / 2);
        let short = verdict(&verdicts);
        assert!(short.contains(&"budget"), "{short:?}");
    });
}

#[test]
fn the_stub_superclass_constructor_is_chosen_once_per_class_and_charged() {
    // A class with K `throw null` constructors whose superclass has M constructors and none
    // without parameters: the choice reads the M constructors once per class, charged to the
    // fuel, whatever K is.
    let protos = |bits: u32, n: usize| -> Vec<String> {
        (0..n)
            .map(|v| {
                (0..bits)
                    .map(|b| if v >> b & 1 == 1 { 'I' } else { 'J' })
                    .collect()
            })
            .collect()
    };
    let program = |k: usize, m: usize| {
        let mut sup = String::new();
        for p in protos(9, m) {
            let _ = write!(
                sup,
                ".method public constructor <init>({p})V\n    .locals 0\n    \
                 invoke-direct {{p0}}, Ljava/lang/Object;-><init>()V\n    return-void\n.end method\n\n"
            );
        }
        let mut sub = String::new();
        for p in protos(6, k) {
            let _ = write!(
                sub,
                ".method private constructor <init>({p})V\n    .locals 1\n    const/4 v0, 0x0\n    \
                 throw v0\n.end method\n\n"
            );
        }
        [
            (
                "hs/Sup.smali".to_owned(),
                format!(".class public Lhs/Sup;\n.super Ljava/lang/Object;\n\n{sup}"),
            ),
            (
                "hs/Sub.smali".to_owned(),
                format!(".class public Lhs/Sub;\n.super Lhs/Sup;\n\n{sub}"),
            ),
        ]
    };
    let set = framework();
    let mut spent = BTreeMap::new();
    for (k, m) in [(1, 1), (1, 512), (64, 1), (64, 512)] {
        let Some((_src, _out, dex)) =
            assemble_generated(&format!("stub-fuel-{k}-{m}"), &program(k, m))
        else {
            return;
        };
        with_program(&dex, &set, |p| {
            let start = std::time::Instant::now();
            let (units, verdicts) = class_passes_spend(p, "hs/Sub", u64::MAX);
            eprintln!(
                "stub-fuel: K {k}, M {m}: {units} units, {:.2} s (shared machine, debug)",
                start.elapsed().as_secs_f64()
            );
            let fired = verdicts
                .iter()
                .filter(|v| v.pass == "constructor prologue" && v.fired)
                .count();
            assert_eq!(fired, k, "{verdicts:?}");
            spent.insert((k, m), units);
        });
    }
    let more = spent[&(1, 512)] - spent[&(1, 1)];
    assert!(more >= 511, "{spent:?}");
    assert_eq!(spent[&(64, 512)] - spent[&(64, 1)], more, "{spent:?}");
}

/// Replaces the call of `String.valueOf(Object)` in `unit` with the extern call of the same
/// method whose explicit type argument is the class's type variable `T`.
fn value_of_as_generic_extern(
    program: &Program<'_>,
    unit: &mut dexrs_ast::UnitAst,
    owner: dexrs_model::TypeId,
) -> usize {
    use dexrs_ast::{ExprKind, JType, JTypeVarOwner, MemberAst};
    use dexrs_ir::InvokeTarget;
    let symbols = program.symbols();
    let string = symbols.lookup_type("Ljava/lang/String;").expect("String");
    let mut replaced = 0;
    for c in &mut unit.classes {
        for m in &mut c.members {
            let MemberAst::Method(m) = m else {
                continue;
            };
            dexrs_idioms::walk::rewrite_exprs(&mut m.body.stmts, |e| {
                let ExprKind::Call {
                    target: InvokeTarget::Method(t),
                    kind,
                    args,
                    ..
                } = &e.kind
                else {
                    return false;
                };
                if symbols.method_descriptor(*t)
                    != "Ljava/lang/String;->valueOf(Ljava/lang/Object;)Ljava/lang/String;"
                {
                    return false;
                }
                e.kind = ExprKind::ExternCall {
                    class: string,
                    name: "valueOf".into(),
                    descriptor: "(Ljava/lang/Object;)Ljava/lang/String;".into(),
                    kind: *kind,
                    recv: None,
                    args: args.clone(),
                    type_args: vec![JType::TypeVar {
                        owner: JTypeVarOwner::Class(owner),
                        index: 0,
                        name: "T".into(),
                    }],
                };
                replaced += 1;
                true
            });
        }
    }
    replaced
}

#[test]
fn a_prologue_helper_never_takes_an_extern_call_naming_a_type_variable() {
    // The constructor-prologue row: a this-free prologue computing the argument of super(..)
    // moves into a static `dexrs$arg` helper, unless its statements name a type variable
    // (a static helper cannot). An extern call's explicit type arguments count.
    let Some((_s, dex)) = assemble("prologue-extern", "pa") else {
        return;
    };
    let set = framework();
    with_program(&dex, &set, |p| {
        let generic = p.symbols().lookup_type("Lpa/Gen;").unwrap();
        let (plan, groups) = class_common::plan_units(p, Some("pa/Gen"));
        let [(id, top, classes)] = groups.as_slice() else {
            panic!("one unit");
        };
        let lift = |m| class_common::lift_one(p, m);
        for extern_call in [false, true] {
            let mut u = class_common::build_unit(p, *id, *top, classes);
            if extern_call {
                assert_eq!(value_of_as_generic_extern(p, &mut u.unit, generic), 1);
            }
            let facts = class_common::facts_with(p, &plan, &u, &lift);
            let mut unit = u.unit.clone();
            let mut fuel = Fuel::new(200_000_000);
            let verdicts = dexrs_idioms::class::run_class_passes(&mut unit, &facts, &mut fuel);
            let java = class_common::java(p, &plan, &unit);
            if extern_call {
                assert!(!java.contains("dexrs$arg"), "{java}");
                assert!(
                    verdicts.iter().any(|v| v.pass == "constructor prologue"
                        && !v.fired
                        && v.reason == "a type variable in the statements before the call"),
                    "{verdicts:?}"
                );
            } else {
                assert!(java.contains("dexrs$arg("), "{java}");
            }
        }
    });
}

#[test]
fn a_renamed_method_keeps_the_casts_its_dex_name_rivals_called_for() {
    // `docs/DECOMPILE.md` §8, "Legalise and printed names": with no plugin the output stays
    // what it was before lookups went by printed names. X declares a(String)I, a(String)V and
    // a(Integer)V; the plan renames a(String)V (m<id>), whose call with `null` javac would
    // bind alone under its new name, and the cast its DEX-named rival a(Integer) called for
    // stays.
    let Some((_s, dex)) = assemble("printed-names-neutral", "ov") else {
        return;
    };
    let set = framework();
    with_program(&dex, &set, |p| {
        let e = export(p);
        let u = e.unit("ov/U.java");
        let go = member_text(u, "public static void go(");
        assert!(
            go.contains("((String) null);"),
            "{go}\n{}",
            e.unit("ov/X.java")
        );
        assert!(!go.contains(".a((String) null)"), "{go}");
    });
}

#[test]
fn a_statement_an_interface_helper_takes_from_clinit_is_legalised() {
    // The interface's `<clinit>` calls an overloaded method with `null` between its stores:
    // the call moves into B's helper during the fixpoint, and legalise, which runs after it,
    // casts the argument there as it would in a method body (`H.over(null)` is ambiguous).
    let Some((_s, dex)) = assemble("iface-helper-legalise", "rv") else {
        return;
    };
    let set = framework();
    with_program(&dex, &set, |p| {
        let e = export(p);
        let i = e.unit("rv/I.java");
        assert!(i.contains("String A = H.make(\"a\");"), "{i}");
        assert!(i.contains("String B = dexrs$clinit();"), "{i}");
        let helper = member_text(i, "private static String dexrs$clinit()");
        assert!(helper.contains("H.over((String) null);"), "{helper}");
        assert!(helper.contains("return H.make(\"b\");"), "{helper}");
        assert!(
            !e.low.iter().any(|(m, _, _)| m.starts_with("Lrv/I;")),
            "{:?}",
            e.low
        );
    });
}

#[test]
fn a_super_helper_takes_its_result_through_the_class_supertype() {
    // C<T> extends S<T>; two static methods call S.get() (`T get()`) through super on a
    // C<String> parameter. Their shared helper's `super.get()` returns C's T, so the helper
    // returns the erasure (never the String the call site's receiver gives), and the call
    // that needs a String casts.
    let Some((_s, dex)) = assemble("super-helper-result", "rv") else {
        return;
    };
    let set = framework();
    with_program(&dex, &set, |p| {
        let e = export(p);
        let c = e.unit("rv/C.java");
        let helper = member_text(c, "private Object dexrs$super$get()");
        assert!(helper.contains("return super.get();"), "{helper}");
        assert_eq!(c.matches("dexrs$super$get() {").count(), 1, "{c}");
        let f = member_text(c, "public static String f(");
        assert!(f.contains("(String) "), "{f}");
        assert!(f.contains(".dexrs$super$get()"), "{f}");
        let g = member_text(c, "public static Object g(");
        assert!(g.contains(".dexrs$super$get()"), "{g}");
        assert!(
            !e.low.iter().any(|(m, _, _)| m.starts_with("Lrv/C;")),
            "{:?}",
            e.low
        );
    });
}

#[test]
fn a_throw_null_constructor_casts_through_the_generic_superclass() {
    // Sub extends Base<Integer>; Base has Base(T extends Number) and Base(String). The cast
    // default takes the parameter type Sub sees, Integer: `(Number) null` would convert to
    // neither constructor.
    let Some((_s, dex)) = assemble("throw-null-generic", "rv") else {
        return;
    };
    let set = framework();
    with_program(&dex, &set, |p| {
        let e = export(p);
        let sub = e.unit("rv/Sub.java");
        assert!(sub.contains("super((Integer) null);"), "{sub}");
        assert!(sub.contains("throw null;"), "{sub}");
        assert!(
            !e.low.iter().any(|(m, _, _)| m.starts_with("Lrv/Sub;")),
            "{:?}",
            e.low
        );
    });
}

#[test]
fn a_constructor_argument_helper_is_legalised() {
    // `docs/DECOMPILE.md` §8, legalise row: C's constructor calls the overloaded `H.over`
    // with `null` before computing the argument of `super(..)`; the constructor prologue
    // moves both statements into a `dexrs$arg` helper during the fixpoint, and legalise,
    // which runs after it, casts the argument there as it would in a method body
    // (`H.over(null)` is ambiguous). The export compiles.
    let Some((_s, dex)) = assemble("arg-helper-legalise", "ag") else {
        return;
    };
    let set = framework();
    let e = with_program(&dex, &set, export);
    let c = e.unit("ag/C.java");
    assert!(c.contains("super(dexrs$arg());"), "{c}");
    let helper = member_text(c, "private static String dexrs$arg()");
    assert!(helper.contains("H.over((String) null);"), "{helper}");
    assert!(helper.contains("return H.make(\"x\");"), "{helper}");
    assert!(e.low.is_empty(), "{:?}", e.low);
    let Some(jc) = dexrs_testkit::javacheck_or_skip("a_constructor_argument_helper_is_legalised")
    else {
        return;
    };
    let scratch = ScratchDir::new("idioms-arg-helper-recompile");
    let mut classpath = Vec::new();
    if let Ok(android) = dexrs_testkit::android_jar() {
        classpath.push(android);
    }
    compile(jc, &scratch.join("recompiled"), &e.sources, &classpath);
}

#[test]
fn the_review_shapes_recompile() {
    // `docs/DECOMPILE.md` §13.2: the export of the rv program (the interface helper with a
    // legalised call, the shared super helper of a parameterised receiver, the throw-null
    // constructor of a generic superclass) compiles.
    let Some(jc) = dexrs_testkit::javacheck_or_skip("the_review_shapes_recompile") else {
        return;
    };
    let Some((_s, dex)) = assemble("review-recompile", "rv") else {
        return;
    };
    let set = framework();
    let e = with_program(&dex, &set, export);
    assert!(e.low.is_empty(), "{:?}", e.low);
    let scratch = ScratchDir::new("idioms-review-recompile");
    let mut classpath = Vec::new();
    if let Ok(android) = dexrs_testkit::android_jar() {
        classpath.push(android);
    }
    compile(jc, &scratch.join("recompiled"), &e.sources, &classpath);
}

#[test]
fn an_incremental_round_never_takes_the_helper_of_a_method_named_with_a_suffix() {
    // S declares m(int) and m$2(int); C's static callA and callB call them through super:
    // helpers dexrs$super$m and dexrs$super$m$2. Finish's round rebuilding callA drops its
    // helper (nothing else calls it) and sets the other's body aside: dexrs$super$m$2 has
    // the name and parameters of m's second helper, but it is m$2's first, and callA must
    // not call it.
    let Some((_s, dex)) = assemble("super-helper-suffix", "sr") else {
        return;
    };
    let set = framework();
    with_program(&dex, &set, |p| {
        let s = p.symbols();
        let (plan, groups) = class_common::plan_units(p, Some("sr/C"));
        let [(id, top, classes)] = groups.as_slice() else {
            panic!("one unit");
        };
        let lift = |m| class_common::lift_one(p, m);
        let u = class_common::build_unit(p, *id, *top, classes);
        let facts = class_common::facts_with(p, &plan, &u, &lift);
        let c_ty = s.lookup_type("Lsr/C;").unwrap();
        let call_a = s.lookup_method_desc("Lsr/C;->callA(Lsr/C;I)V").unwrap();
        let built = u.unit.clone();
        let mut unit = u.unit.clone();
        let report = dexrs_idioms::run_idioms(
            &mut unit,
            &facts,
            dexrs_idioms::IdiomTarget::Java,
            &mut Fuel::new(200_000_000),
        );
        assert!(!report.budget_exhausted, "budget");
        let ci = class_at(&unit, c_ty);
        assert_eq!(
            synth_names(&unit.classes[ci], "dexrs$super$"),
            ["dexrs$super$m", "dexrs$super$m$2"],
            "{}",
            class_common::java(p, &plan, &unit)
        );
        let whole = class_common::java(p, &plan, &unit);
        assert!(
            member_text(&whole, "public static void callA(").contains(".dexrs$super$m("),
            "{whole}"
        );
        // The round: callA rebuilt as structured, its helper dropped as an orphan, every
        // other body set aside.
        let rebuilt = built.classes[class_at(&built, c_ty)]
            .method(call_a)
            .unwrap()
            .body
            .stmts
            .clone();
        unit.classes[ci].members.retain(
            |m| !matches!(m, dexrs_ast::MemberAst::Synth(x) if &*x.name == "dexrs$super$m"),
        );
        for c in &mut unit.classes {
            for m in &mut c.members {
                match m {
                    dexrs_ast::MemberAst::Method(m) if m.id == call_a => {
                        m.body.stmts = rebuilt.clone();
                    }
                    dexrs_ast::MemberAst::Method(m) => m.body.stmts.clear(),
                    dexrs_ast::MemberAst::Synth(m) => m.body.stmts.clear(),
                    _ => {}
                }
            }
        }
        let report = dexrs_idioms::run_legalise(&mut unit, &facts, &mut Fuel::new(200_000_000));
        assert!(!report.budget_exhausted, "budget");
        let java = class_common::java(p, &plan, &unit);
        let a = member_text(&java, "public static void callA(");
        assert!(a.contains(".dexrs$super$m("), "{java}");
        assert!(!a.contains("dexrs$super$m$2"), "{java}");
        let names = synth_names(&unit.classes[ci], "dexrs$super$");
        assert!(names.iter().any(|n| n == "dexrs$super$m"), "{names:?}");
        assert!(names.iter().any(|n| n == "dexrs$super$m$2"), "{names:?}");
    });
}

/// The fuel `run_legalise` spends on the unit whose top-level class descriptor contains
/// `only`, after the fixpoint ran on it.
fn legalise_spend(p: &Program<'_>, only: &str) -> u64 {
    let (plan, groups) = class_common::plan_units(p, Some(only));
    let [(id, top, classes)] = groups.as_slice() else {
        panic!("one unit");
    };
    let lift = |m| class_common::lift_one(p, m);
    let u = class_common::build_unit(p, *id, *top, classes);
    let facts = class_common::facts_with(p, &plan, &u, &lift);
    let mut unit = u.unit.clone();
    let passes = dexrs_idioms::pass_list(dexrs_idioms::IdiomTarget::Java);
    let report =
        dexrs_idioms::run_fixpoint(&mut unit, &facts, &passes, &mut Fuel::new(u64::MAX / 4));
    assert!(!report.budget_exhausted, "budget");
    let budget = u64::MAX / 4;
    let mut fuel = Fuel::new(budget);
    let report = dexrs_idioms::run_legalise(&mut unit, &facts, &mut fuel);
    assert!(!report.budget_exhausted, "budget");
    budget - fuel.remaining()
}

#[test]
fn field_hiding_lookups_index_each_class_once() {
    // h/User reads Base.f through a Sub-typed parameter A times; Sub declares F fields of its
    // own. The field clause indexes Sub's fields once (charged F) and answers each access
    // with one lookup per class of the chain, whatever F is (it scanned every field of the
    // chain per access, uncharged).
    let program = |f: usize, a: usize| {
        let mut sub = String::new();
        for k in 0..f {
            let _ = writeln!(sub, ".field public g{k}:I");
        }
        let mut run = String::new();
        for _ in 0..a {
            run.push_str("    iget v0, p0, Lh/Base;->f:I\n    sput v0, Lh/User;->s:I\n");
        }
        [
            (
                "h/Base.smali".to_owned(),
                smali_class("Lh/Base;", "Ljava/lang/Object;", ".field public f:I\n"),
            ),
            (
                "h/Sub.smali".to_owned(),
                smali_class("Lh/Sub;", "Lh/Base;", &sub),
            ),
            (
                "h/User.smali".to_owned(),
                smali_class(
                    "Lh/User;",
                    "Ljava/lang/Object;",
                    &format!(
                        ".field public static s:I\n\n.method public static run(Lh/Sub;)V\n    \
                         .registers 2\n{run}    return-void\n.end method\n"
                    ),
                ),
            ),
        ]
    };
    let set = framework();
    let mut spent = BTreeMap::new();
    for (f, a) in [(1, 1), (2000, 1), (1, 300), (2000, 300)] {
        let Some((_src, _out, dex)) =
            assemble_generated(&format!("field-index-{f}-{a}"), &program(f, a))
        else {
            return;
        };
        with_program(&dex, &set, |p| {
            let start = std::time::Instant::now();
            let units = legalise_spend(p, "h/User");
            eprintln!(
                "field-index: F {f}, A {a}: {units} units, {:.2} s (shared machine, debug)",
                start.elapsed().as_secs_f64()
            );
            spent.insert((f, a), units);
        });
    }
    // Sub's fields are read, and charged, once per run.
    let index = spent[&(2000, 1)] - spent[&(1, 1)];
    assert!(index >= 1999, "{spent:?}");
    assert_eq!(spent[&(2000, 300)] - spent[&(1, 300)], index, "{spent:?}");
}

#[test]
fn a_method_without_a_super_helper_is_refused_once_per_class() {
    // sc/Sub declares M filler methods and, with `clash`, dexrs$super$m and dexrs$super$m$2
    // .. $64, so that S.m gets no helper; one static method calls it through super N times.
    // The class's names are read once (charged), the 64 candidate names are tried once
    // (each charged), and the later calls are answered from the refusal; before, every call
    // searched the names again over every member, uncharged.
    let program = |m: usize, n: usize, clash: bool| {
        let mut sub = String::new();
        for k in 0..m {
            let _ = write!(
                sub,
                ".method public filler{k}()V\n    .registers 1\n    return-void\n.end method\n\n"
            );
        }
        for k in 1..=64 {
            let name = match (clash, k) {
                (false, _) => format!("other{k}"),
                (true, 1) => "dexrs$super$m".to_owned(),
                (true, _) => format!("dexrs$super$m${k}"),
            };
            let _ = write!(
                sub,
                ".method public {name}()V\n    .registers 1\n    return-void\n.end method\n\n"
            );
        }
        sub.push_str(".method public static run(Lsc/Sub;)V\n    .registers 1\n");
        for _ in 0..n {
            sub.push_str("    invoke-super {p0}, Lsc/Sup;->m()V\n");
        }
        sub.push_str("    return-void\n.end method\n");
        [
            (
                "sc/Sup.smali".to_owned(),
                smali_class(
                    "Lsc/Sup;",
                    "Ljava/lang/Object;",
                    ".method public m()V\n    .registers 1\n    return-void\n.end method\n",
                ),
            ),
            (
                "sc/Sub.smali".to_owned(),
                smali_class("Lsc/Sub;", "Lsc/Sup;", &sub),
            ),
        ]
    };
    let set = framework();
    let mut spent = BTreeMap::new();
    for (m, n, clash) in [
        (1, 0, true),
        (1, 1, true),
        (2000, 0, true),
        (2000, 1, true),
        (1, 300, true),
        (2000, 300, true),
        (1, 1, false),
        (1, 300, false),
    ] {
        let Some((_src, _out, dex)) = assemble_generated(
            &format!("super-refusal-{m}-{n}-{clash}"),
            &program(m, n, clash),
        ) else {
            return;
        };
        with_program(&dex, &set, |p| {
            let start = std::time::Instant::now();
            let units = legalise_spend(p, "sc/Sub");
            eprintln!(
                "super-refusal: M {m}, N {n}, clash {clash}: {units} units, {:.2} s \
                 (shared machine, debug)",
                start.elapsed().as_secs_f64()
            );
            spent.insert((m, n, clash), units);
        });
    }
    // The first call reads the class's members twice (its helpers, the names taken), each
    // charged once.
    let first = |m: usize| spent[&(m, 1, true)] - spent[&(m, 0, true)];
    assert!(first(2000) - first(1) >= 2 * 1999, "{spent:?}");
    // The later calls cost the same whatever the class holds, and about what a call costs
    // whose helper was found: the 64 names are not tried again per call.
    let later = |m: usize, clash: bool| spent[&(m, 300, clash)] - spent[&(m, 1, clash)];
    assert_eq!(later(2000, true), later(1, true), "{spent:?}");
    assert!(later(1, true) < later(1, false) + 299 * 16, "{spent:?}");
}

/// A method of `class` of name `name` and descriptor `desc` with the access `access`
/// (smali keywords) that returns.
fn smali_void(access: &str, name: &str, desc: &str) -> String {
    format!(".method {access} {name}{desc}\n    .registers 2\n    return-void\n.end method\n\n")
}

/// A member class `th/Outer$<simple>` of `th/Outer` extending `sup` (implementing `iface`
/// when given) whose `go()` makes each of `calls` (`invoke-virtual` or `invoke-interface`
/// on `this` of a method reference `Lcls;->m()V`, as R8's member rebinding leaves them).
fn smali_member(simple: &str, sup: &str, iface: Option<&str>, calls: &[(&str, &str)]) -> String {
    let mut go = String::new();
    for (op, method) in calls {
        let _ = writeln!(go, "    {op} {{p0}}, {method}");
    }
    let implements = iface.map_or_else(String::new, |i| format!(".implements {i}\n"));
    format!(
        ".class public Lth/Outer${simple};\n.super {sup}\n{implements}\n\
         .annotation system Ldalvik/annotation/EnclosingClass;\n    value = Lth/Outer;\n.end annotation\n\n\
         .annotation system Ldalvik/annotation/InnerClass;\n    accessFlags = 0x9\n    name = \"{simple}\"\n.end annotation\n\n\
         .method public constructor <init>()V\n    .registers 1\n    invoke-direct {{p0}}, {sup}-><init>()V\n    return-void\n.end method\n\n\
         .method public go()V\n    .registers 1\n{go}    return-void\n.end method\n"
    )
}

#[test]
fn this_qualifiers_follow_the_members_of_the_class_this_denotes() {
    // `th.Outer` declares `shared()`, `pkg()`, `dflt()`, `far()` and `own()`; each of its
    // static member classes calls a method of that name on `this` through a reference to
    // the declaring supertype. `docs/DECOMPILE.md` §8.1: `m()` alone searches the innermost
    // class with a member `m` (JLS §15.12.1), so the call prints unqualified where the
    // member class has one (declared, or inherited by JLS §8.4.8) and keeps `this.` where
    // only `Outer` would be found.
    let base = smali_class(
        "Lth/Base;",
        "Ljava/lang/Object;",
        &[
            smali_void("public", "shared", "()V"),
            smali_void("", "pkg", "()V"),
        ]
        .concat(),
    );
    let far = smali_class(
        "Lother/Far;",
        "Ljava/lang/Object;",
        &smali_void("", "far", "()V"),
    );
    let iface = ".class public interface abstract Lth/Iface;\n.super Ljava/lang/Object;\n\n"
        .to_owned()
        + &smali_void("public", "dflt", "()V");
    let outer_methods = [
        smali_void("public", "shared", "()V"),
        smali_void("public", "pkg", "()V"),
        smali_void("public", "dflt", "()V"),
        smali_void("public", "far", "()V"),
        smali_void("public", "own", "()V"),
    ]
    .concat();
    let outer = smali_class("Lth/Outer;", "Ljava/lang/Object;", &outer_methods).replace(
        ".super Ljava/lang/Object;\n",
        ".super Ljava/lang/Object;\n\n.annotation system Ldalvik/annotation/MemberClasses;\n    value = {\n        \
         Lth/Outer$A;,\n        Lth/Outer$B;,\n        Lth/Outer$C;,\n        Lth/Outer$D;\n    }\n.end annotation\n",
    );
    // A: inherited `shared()` (public) and `pkg()` (package access, same package): members.
    let member_a = smali_member(
        "A",
        "Lth/Base;",
        None,
        &[
            ("invoke-virtual", "Lth/Base;->shared()V"),
            ("invoke-virtual", "Lth/Base;->pkg()V"),
        ],
    );
    // B: a default method of its interface: a member.
    let member_b = smali_member(
        "B",
        "Ljava/lang/Object;",
        Some("Lth/Iface;"),
        &[("invoke-interface", "Lth/Iface;->dflt()V")],
    );
    // C: `far()` has package access in another package: not inherited, so `far()` alone
    // would find `Outer.far()`; the qualifier stays.
    let member_c = smali_member(
        "C",
        "Lother/Far;",
        None,
        &[("invoke-virtual", "Lother/Far;->far()V")],
    );
    // D: declares `own(int)` itself, and calls `own()` of its superclass.
    let member_d = smali_member(
        "D",
        "Lth/Own;",
        None,
        &[("invoke-virtual", "Lth/Own;->own()V")],
    )
    .replace(
        ".method public go()V",
        &(smali_void("public", "own", "(I)V") + ".method public go()V"),
    );
    let own = smali_class(
        "Lth/Own;",
        "Ljava/lang/Object;",
        &smali_void("public", "own", "()V"),
    );
    let files = [
        ("th/Base.smali".to_owned(), base),
        ("other/Far.smali".to_owned(), far),
        ("th/Iface.smali".to_owned(), iface),
        ("th/Own.smali".to_owned(), own),
        ("th/Outer.smali".to_owned(), outer),
        ("th/Outer$A.smali".to_owned(), member_a),
        ("th/Outer$B.smali".to_owned(), member_b),
        ("th/Outer$C.smali".to_owned(), member_c),
        ("th/Outer$D.smali".to_owned(), member_d),
    ];
    let Some((_src, _out, dex)) = assemble_generated("this-qualifiers", &files) else {
        return;
    };
    let set = framework();
    with_program(&dex, &set, |p| {
        let e = export(p);
        let text = e.unit("th/Outer.java");
        let go = |class: &str| {
            let at = text
                .find(&format!("class {class} "))
                .unwrap_or_else(|| panic!("no class {class}:\n{text}"));
            let rest = &text[at..];
            let start = rest.find("void go()").unwrap();
            let end = rest[start..].find("\n        }").unwrap();
            rest[start..=start + end].to_owned()
        };
        let in_a = go("A");
        assert!(in_a.contains("            shared();\n"), "{in_a}");
        assert!(in_a.contains("            pkg();\n"), "{in_a}");
        let in_b = go("B");
        assert!(in_b.contains("            dflt();\n"), "{in_b}");
        let in_c = go("C");
        assert!(in_c.contains("this.far();"), "{in_c}");
        let in_d = go("D");
        assert!(in_d.contains("            own();\n"), "{in_d}");
        assert!(
            !text.contains("this.shared()") && !text.contains("this.own()"),
            "{text}"
        );
    });
}
