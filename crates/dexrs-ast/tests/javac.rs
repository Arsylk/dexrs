//! The javac oracle of the printer: every hand-built unit compiles with
//! `javac --release 17 -encoding UTF-8 -Xlint:none`, also with every type qualified, and
//! the source map attributes javac's diagnostics on a deliberately broken unit to the
//! right members and expressions, with positions in UTF-16 code units past non-ASCII text.
//!
//! The compiler runs through `tests/support/DiagDump.java` (the `javax.tools` API, which
//! reports exact positions). Without `java` on `PATH` the tests print why and pass.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    clippy::many_single_char_names,
    clippy::print_stdout,
    reason = "tests assert on units they built themselves"
)]

mod common;

use std::path::{Path, PathBuf};
use std::process::Command;

use common::{Mb, PUB, STATIC, World, field};
use dexrs_ast::{
    BodyErrorKind, Case, JType, JavaOutput, MemberKey, MethodKind, SpanId, Stmt, UnitAst, verify,
};
use dexrs_classfile::ClassFile;
use dexrs_ir::InvokeKind;
use dexrs_model::AccessFlags;

const DIAG_DUMP: &str = include_str!("support/DiagDump.java");

#[derive(Debug)]
struct Diag {
    kind: String,
    code: String,
    start: i64,
    pos: i64,
    message: String,
}

fn java_available() -> bool {
    Command::new("java")
        .arg("-version")
        .output()
        .is_ok_and(|o| o.status.success())
}

fn scratch(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("dexrs-ast-javac-{name}"));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// Writes the printed units under `dir/src` and compiles them; returns success and the
/// diagnostics.
fn compile(dir: &Path, outputs: &[JavaOutput]) -> (bool, Vec<Diag>) {
    let src = dir.join("src");
    let mut files = Vec::new();
    for o in outputs {
        let path = src.join(&o.path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, &o.text).unwrap();
        std::fs::write(path.with_extension("java.map"), o.source_map.to_text()).unwrap();
        files.push(path);
    }
    compile_files(dir, &files, &[])
}

/// Compiles `files` into `dir/classes` with the fixed options and `options`.
fn compile_files(dir: &Path, files: &[PathBuf], options: &[&str]) -> (bool, Vec<Diag>) {
    let tool = dir.join("DiagDump.java");
    std::fs::write(&tool, DIAG_DUMP).unwrap();
    let classes = dir.join("classes");
    std::fs::create_dir_all(&classes).unwrap();
    let out = Command::new("java")
        .arg(&tool)
        .arg(&classes)
        .args(options)
        .args(files)
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&out.stdout);
    let mut diags = Vec::new();
    let mut ok = false;
    for line in stdout.lines() {
        if line == "OK" {
            ok = true;
            continue;
        }
        let f: Vec<&str> = line.splitn(7, '\t').collect();
        if f.len() == 7 {
            diags.push(Diag {
                kind: f[0].to_owned(),
                code: f[1].to_owned(),
                start: f[3].parse().unwrap(),
                pos: f[4].parse().unwrap(),
                message: f[6].to_owned(),
            });
        }
    }
    assert!(
        out.status.success(),
        "DiagDump failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    (ok, diags)
}

fn print_all(w: &World, units: &[(&str, UnitAst)]) -> Vec<JavaOutput> {
    units.iter().map(|(_, u)| w.print(u)).collect()
}

fn assert_clean(name: &str, ok: bool, diags: &[Diag], outputs: &[JavaOutput]) {
    let errors: Vec<&Diag> = diags.iter().filter(|d| d.kind == "ERROR").collect();
    if !ok || !errors.is_empty() {
        for o in outputs {
            println!("--- {}\n{}", o.path, o.text);
        }
        panic!("{name}: javac reported errors: {errors:#?}");
    }
}

#[test]
fn javac_compiles_every_unit() {
    if !java_available() {
        println!("skipping: no `java` on PATH to run javac");
        return;
    }
    let mut w = World::new();
    let units = common::units::all(&mut w);
    let outputs = print_all(&w, &units);
    let dir = scratch("units");
    let (ok, diags) = compile(&dir, &outputs);
    assert_clean("units", ok, &diags, &outputs);
    println!(
        "javac compiled {} units ({} diagnostics, none an error)",
        outputs.len(),
        diags.len()
    );
}

#[test]
fn javac_compiles_every_unit_fully_qualified() {
    if !java_available() {
        println!("skipping: no `java` on PATH to run javac");
        return;
    }
    let mut w = World::new();
    let units = common::units::all(&mut w);
    for (_, u) in &units {
        w.opts.qualify_all.insert(u.top);
    }
    let outputs = print_all(&w, &units);
    for o in &outputs {
        assert!(!o.text.contains("\nimport "), "{} has imports", o.path);
    }
    let dir = scratch("qualified");
    let (ok, diags) = compile(&dir, &outputs);
    assert_clean("qualified units", ok, &diags, &outputs);
}

/// The text of `text` from UTF-16 offset `start`, `len` code units long.
fn utf16_slice(text: &str, start: usize, len: usize) -> String {
    let units: Vec<u16> = text.encode_utf16().collect();
    String::from_utf16_lossy(&units[start..(start + len).min(units.len())])
}

#[test]
fn source_map_matches_javac_positions() {
    if !java_available() {
        println!("skipping: no `java` on PATH to run javac");
        return;
    }
    let mut w = World::new();
    let broken = common::units::broken(&mut w);
    let out = w.print(&broken.unit);
    let dir = scratch("broken");
    let (ok, diags) = compile(&dir, std::slice::from_ref(&out));
    assert!(!ok, "the broken unit compiled");
    let errors: Vec<&Diag> = diags.iter().filter(|d| d.kind == "ERROR").collect();
    assert!(!errors.is_empty());
    let map = &out.source_map;
    let mut hit: Vec<bool> = vec![false; broken.expect.len()];
    for d in &errors {
        let pos = u32::try_from(d.pos).unwrap();
        let member = map.attribute(pos);
        let expr = map
            .innermost(pos, |id| matches!(id, SpanId::Expr(_)))
            .map(|s| (s.id, s.start, s.end));
        println!(
            "{} at {} (start {}): {:?}, innermost expression {:?}: {}",
            d.code, d.pos, d.start, member, expr, d.message
        );
        let found = broken.expect.iter().position(|(m, prov)| {
            Some(*m) == member
                && match prov {
                    Some(p) => expr.is_some_and(|(id, _, _)| id == SpanId::Expr(*p)),
                    None => true,
                }
        });
        let Some(k) = found else {
            println!("{}", out.text);
            panic!(
                "diagnostic {d:?} attributed to {member:?} / {expr:?}, not to an expected place"
            );
        };
        hit[k] = true;
    }
    assert!(
        hit.iter().all(|h| *h),
        "not every broken place was reported: {:?} {:?}",
        broken.expect,
        hit
    );
    // UTF-16 offsets: the expression `"😀".noSuch()` starts exactly where its span says, after
    // the non-ASCII literal before it on the same line.
    let p = broken.expect[1].1.unwrap();
    let span = map.spans_of(SpanId::Expr(p)).next().unwrap();
    assert_eq!(
        utf16_slice(&out.text, span.start as usize, 11),
        "\"😀\".noSuch",
        "span {span:?}"
    );
    // The hidden lambda method maps to the method that absorbed it.
    assert!(
        map.absorbed
            .iter()
            .any(|(h, by)| matches!((h, by), (MemberKey::Method(_), MemberKey::Method(_))))
    );
}

#[test]
fn what_verify_rejects_javac_rejects() {
    // A static initialiser that returns and a switch group without a label: verify rejects
    // both bodies, and javac rejects their printed form, the error in that method. (Two
    // units: javac stops at the switch's syntax error before it checks returns.)
    if !java_available() {
        println!("skipping: no `java` on PATH to run javac");
        return;
    }
    let mut w = World::new();
    let cls = "Lcom/example/Returns;";
    let mut c = w.class(cls, PUB);
    let flag = w.f(cls, "flag", "Z");
    c.members.push(field(flag, STATIC, JType::BOOLEAN, None));
    let clinit = w.m(cls, "<clinit>", "()V");
    let mut mb = Mb::new(clinit, MethodKind::StaticInit, STATIC, JType::VOID);
    let read = w.sfield(cls, "flag", "Z");
    mb.push(Stmt::If {
        cond: read,
        then: vec![Stmt::Return(None)],
        else_: vec![],
    });
    let clinit_body = mb.m.body.clone();
    c.members.push(mb.done());
    let returns = UnitAst {
        top: c.id,
        classes: vec![c],
    };
    let cls = "Lcom/example/Unlabeled;";
    let mut c = w.class(cls, PUB);
    let sw = w.m(cls, "s", "(I)V");
    let mut mb = Mb::new(sw, MethodKind::Static, STATIC, JType::VOID);
    let i = mb.param(&mut w, JType::INT, "i");
    mb.push(Stmt::Switch {
        subject: common::local(i, &JType::INT),
        cases: vec![Case {
            labels: vec![],
            is_default: false,
            body: vec![Stmt::Return(None)],
        }],
    });
    let switch_body = mb.m.body.clone();
    c.members.push(mb.done());
    let unlabeled = UnitAst {
        top: c.id,
        classes: vec![c],
    };
    assert_eq!(
        verify(&clinit_body, MethodKind::StaticInit).map_err(|e| e.kind),
        Err(BodyErrorKind::ReturnInStaticInitializer)
    );
    assert_eq!(
        verify(&switch_body, MethodKind::Static).map_err(|e| e.kind),
        Err(BodyErrorKind::UnlabeledCase)
    );
    for (name, u, method) in [("returns", returns, clinit), ("unlabeled", unlabeled, sw)] {
        let out = w.print(&u);
        let dir = scratch(name);
        let (ok, diags) = compile(&dir, std::slice::from_ref(&out));
        assert!(!ok, "{}", out.text);
        let errors: Vec<&Diag> = diags.iter().filter(|d| d.kind == "ERROR").collect();
        assert!(!errors.is_empty());
        for d in errors {
            let member = out.source_map.attribute(u32::try_from(d.pos).unwrap());
            assert_eq!(
                member,
                Some(MemberKey::Method(method)),
                "{d:?}\n{}",
                out.text
            );
        }
    }
}

/// The access flags and `MethodParameters` (name and flags per parameter) of method
/// `name``desc` in the class file `path`.
fn method_declaration(path: &Path, name: &str, desc: &str) -> String {
    let bytes = std::fs::read(path).unwrap();
    let class = ClassFile::parse(&bytes).unwrap();
    let m = class
        .methods()
        .iter()
        .find(|m| m.name.to_string() == name && m.descriptor.to_string() == desc)
        .unwrap_or_else(|| panic!("{name}{desc} not in {}", path.display()));
    let params: Vec<String> = m
        .parameters
        .iter()
        .flatten()
        .map(|p| {
            format!(
                "{} {:#06x}",
                p.name.map_or_else(|| "-".to_owned(), |n| n.to_string()),
                p.access.bits()
            )
        })
        .collect();
    format!("{:#06x} params {}", m.access.bits(), params.join(","))
}

#[test]
fn compact_constructors_compile_to_the_original_declaration() {
    // The declarations oracle (DECOMPILE.md §13.4) found `Records$Range.<init>(II)V` with
    // parameters `lo 0x0000,hi 0x0000` where javac's compact canonical constructor has
    // `lo 0x8000,hi 0x8000` (MANDATED). The compact form prints the same declaration as
    // the fixture's source, compiled with the fixture's -parameters; the explicit form does
    // not. Both compile, with parameters named after the components though none has a hint.
    if !java_available() {
        println!("skipping: no `java` on PATH to run javac");
        return;
    }
    let source =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/src/java/java17/Records.java");
    let dir = scratch("records-original");
    let (ok, diags) = compile_files(&dir, &[source], &["-parameters"]);
    assert!(ok, "the fixture did not compile: {diags:#?}");
    let range = "fx/java/java17/Records$Range.class";
    let original = method_declaration(&dir.join("classes").join(range), "<init>", "(II)V");
    assert_eq!(original, "0x0001 params lo 0x8000,hi 0x8000");
    for compact in [true, false] {
        let mut w = World::new();
        let unit = common::units::records(&mut w, compact);
        let out = w.print(&unit);
        let ctor = if compact {
            "public Range {"
        } else {
            "public Range(int lo, int hi) {"
        };
        assert!(out.text.contains(ctor), "{}", out.text);
        let dir = scratch(if compact {
            "records-compact"
        } else {
            "records-explicit"
        });
        let src = dir.join("src").join(&out.path);
        std::fs::create_dir_all(src.parent().unwrap()).unwrap();
        std::fs::write(&src, &out.text).unwrap();
        let (ok, diags) = compile_files(&dir, &[src], &["-parameters"]);
        assert_clean("records", ok, &diags, std::slice::from_ref(&out));
        let printed = method_declaration(&dir.join("classes").join(range), "<init>", "(II)V");
        if compact {
            assert_eq!(printed, original, "{}", out.text);
        } else {
            assert_eq!(printed, "0x0001 params lo 0x0000,hi 0x0000", "{}", out.text);
        }
    }
}

/// A public class `desc` with one static method `name()` returning `value` (an int or a
/// string literal), as its own unit.
fn holder(w: &mut World, desc: &str, name: &str, value: Option<i32>) -> UnitAst {
    let mut c = w.class(desc, PUB);
    let (proto, ty, e) = match value {
        Some(v) => ("()I", JType::INT, common::int(v)),
        None => (
            "()Ljava/lang/String;",
            w.j("Ljava/lang/String;"),
            w.string(""),
        ),
    };
    let m = w.m(desc, name, proto);
    let mut mb = Mb::new(m, MethodKind::Static, PUB.with(STATIC), ty);
    mb.push(common::ret(e));
    c.members.push(mb.done());
    UnitAst {
        top: c.id,
        classes: vec![c],
    }
}

#[test]
fn obscured_packages_compile_to_the_types_they_mean() {
    // The hink shapes of `docs/DECOMPILE.md` §7 "Obscured packages" (JLS §6.4.2): class `k`
    // of package `p` extends `k.d` and calls its static method, beside a class `d` of its
    // own package whose static method returns another type, and calls `q.g.b()` with `q` a
    // class of the package and a field `g` in scope; class `com.t.T` reads `v.d.T` with an
    // int field `v` in scope. Each name must resolve to the type it means: the methods
    // return different types, so a wrong resolution is a type error. Also with every type
    // qualified, which still imports what no qualified name can reach.
    if !java_available() {
        println!("skipping: no `java` on PATH to run javac");
        return;
    }
    let mut w = World::new();
    for s in ["k", "d", "q"] {
        w.env.add_package_type("p", s);
    }
    let mut units = vec![
        holder(&mut w, "Lk/d;", "m", Some(1)),
        holder(&mut w, "Lp/d;", "m", None),
        holder(&mut w, "Lp/q;", "unused", Some(0)),
        holder(&mut w, "Lq/g;", "b", Some(2)),
    ];
    // `v.d` with a static int field `T`.
    let mut vd = w.class("Lv/d;", PUB);
    let t = w.f("Lv/d;", "T", "I");
    vd.members
        .push(field(t, PUB.with(STATIC), JType::INT, Some(common::int(3))));
    units.push(UnitAst {
        top: vd.id,
        classes: vec![vd],
    });
    // p.k extends k.d { p.d f; int g; int run() { .. } }
    let mut k = w.class("Lp/k;", PUB);
    k.superclass = Some(w.j("Lk/d;"));
    let pd = w.j("Lp/d;");
    let f = w.f("Lp/k;", "f", "Lp/d;");
    k.members
        .push(field(f, AccessFlags::NONE, pd.clone(), None));
    let g = w.f("Lp/k;", "g", "I");
    k.members
        .push(field(g, AccessFlags::NONE, JType::INT, None));
    let run = w.m("Lp/k;", "run", "()I");
    let mut mb = Mb::new(run, MethodKind::Instance, AccessFlags::NONE, JType::INT);
    let string = w.j("Ljava/lang/String;");
    let s = mb.var(&mut w, string, Some("s"));
    let pdm = w.call(
        InvokeKind::Static,
        None,
        "Lp/d;",
        "m",
        "()Ljava/lang/String;",
        vec![],
    );
    mb.push(common::decl(s, Some(pdm)));
    let kdm = w.call(InvokeKind::Static, None, "Lk/d;", "m", "()I", vec![]);
    let qgb = w.call(InvokeKind::Static, None, "Lq/g;", "b", "()I", vec![]);
    mb.push(common::ret(common::bin(
        dexrs_ast::JBinOp::Add,
        kdm,
        qgb,
        JType::INT,
    )));
    k.members.push(mb.done());
    units.push(UnitAst {
        top: k.id,
        classes: vec![k],
    });
    // com.t.T { int v; int read() { return v.d.T; } }
    let mut tc = w.class("Lcom/t/T;", PUB);
    let v = w.f("Lcom/t/T;", "v", "I");
    tc.members
        .push(field(v, AccessFlags::NONE, JType::INT, None));
    let read = w.m("Lcom/t/T;", "read", "()I");
    let mut mb = Mb::new(read, MethodKind::Instance, AccessFlags::NONE, JType::INT);
    let vdt = w.sfield("Lv/d;", "T", "I");
    mb.push(common::ret(vdt));
    tc.members.push(mb.done());
    units.push(UnitAst {
        top: tc.id,
        classes: vec![tc],
    });
    for qualified in [false, true] {
        if qualified {
            for u in &units {
                w.opts.qualify_all.insert(u.top);
            }
        }
        let outputs: Vec<JavaOutput> = units.iter().map(|u| w.print(u)).collect();
        let k_text = &outputs[5].text;
        assert!(k_text.contains("import k.d;"), "{k_text}");
        assert!(k_text.contains("extends d {"), "{k_text}");
        assert!(k_text.contains("((g) null).b()"), "{k_text}");
        assert!(
            outputs[6].text.contains("import v.d;"),
            "{}",
            outputs[6].text
        );
        for o in &outputs {
            assert!(o.obscured.is_empty(), "{}: {:?}", o.path, o.obscured);
        }
        let dir = scratch(if qualified {
            "obscured-qualified"
        } else {
            "obscured"
        });
        let (ok, diags) = compile(&dir, &outputs);
        assert_clean("obscured packages", ok, &diags, &outputs);
    }
}
