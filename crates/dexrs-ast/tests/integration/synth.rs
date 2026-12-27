//! Synthesised members: a method a pass adds without an id (legalise's `dexrs$sneaky`
//! helper, `docs/DECOMPILE.md` §8) prints like any other method under its own name, calls
//! to it print unqualified inside its class and qualified elsewhere, `verify` checks its
//! body and calls, the source map attributes it to the member that caused it, and javac
//! compiles the result (when `java` is on `PATH`). A synthesised constructor (the private
//! constructor of a class R8 left without one, `docs/DECOMPILE.md` §9) prints as a
//! constructor of its class, its span carries the class's id and is marked synthesised.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    clippy::many_single_char_names,
    clippy::print_stdout,
    reason = "tests assert on units they built themselves"
)]

use super::common;

use std::path::Path;
use std::process::Command;

use common::{Mb, PUB, STATIC, World};
use dexrs_ast::{
    BodyErrorKind, ClassAst, CtorKind, Expr, ExprKind, JParam, JType, JTypeParam, JTypeVarOwner,
    Literal, LocalDecl, MemberAst, MemberKey, MethodKind, SpanId, Stmt, SynthMethodAst, UnitAst,
    verify,
};
use dexrs_model::{AccessFlags, MethodId, TypeId};

const NAME: &str = "dexrs$sneaky";

/// `static <X extends Throwable> RuntimeException dexrs$sneaky(Throwable t) throws X { throw
/// (X) t; }`, caused by `cause`; with `broken`, its body returns an `int` instead, which
/// javac rejects.
fn sneaky(w: &mut World, cause: MethodId, broken: bool) -> SynthMethodAst {
    let throwable = w.j("Ljava/lang/Throwable;");
    let rte = w.j("Ljava/lang/RuntimeException;");
    let x = JType::TypeVar {
        owner: JTypeVarOwner::Synth,
        index: 0,
        name: "X".into(),
    };
    let mut s = SynthMethodAst::new(
        NAME.into(),
        MemberKey::Method(cause),
        AccessFlags::STATIC,
        rte,
    );
    s.type_params.push(JTypeParam {
        name: "X".into(),
        bounds: vec![throwable.clone()],
    });
    s.throws.push(x.clone());
    let t_name = w.s("t");
    let t = s
        .body
        .add_local(LocalDecl::param(throwable.clone()).named(t_name))
        .unwrap();
    s.params.push(JParam {
        local: t,
        annotations: vec![],
    });
    s.body.stmts.push(if broken {
        Stmt::Return(Some(Expr::lit(Literal::Int(1), JType::INT)))
    } else {
        Stmt::Throw(Expr::synth(
            ExprKind::Cast {
                ty: x.clone(),
                e: Box::new(Expr::local(t, throwable)),
            },
            x,
        ))
    });
    s
}

/// `dexrs$sneaky(new java.io.IOException("x"))`, a call of the helper of `class`.
fn sneaky_call(w: &mut World, class: TypeId) -> Expr {
    let msg = w.string("x");
    let ioe = w.new_obj("Ljava/io/IOException;", "(Ljava/lang/String;)V", vec![msg]);
    let rte = w.j("Ljava/lang/RuntimeException;");
    Expr::synth(
        ExprKind::SynthCall {
            class,
            name: NAME.into(),
            recv: None,
            type_args: vec![],
            args: vec![ioe],
        },
        rte,
    )
}

/// `public class Sneaky { public void run() { throw dexrs$sneaky(..); } static class Inner {
/// void go() { throw Sneaky.dexrs$sneaky(..); } } <the helper> }`.
fn unit(w: &mut World, broken: bool) -> (UnitAst, MethodId) {
    let cls = "Lcom/example/Sneaky;";
    let inner_cls = "Lcom/example/Sneaky$Inner;";
    w.nest(inner_cls, cls, "Inner");
    let mut c: ClassAst = w.class(cls, PUB);
    let mut inner = w.class(inner_cls, STATIC);
    let run = w.m(cls, "run", "()V");
    let mut mb = Mb::new(run, MethodKind::Instance, PUB, JType::VOID);
    let call = sneaky_call(w, c.ty);
    mb.push(Stmt::Throw(call));
    c.members.push(mb.done());
    let go = w.m(inner_cls, "go", "()V");
    let mut mb = Mb::new(go, MethodKind::Instance, AccessFlags::NONE, JType::VOID);
    let call = sneaky_call(w, c.ty);
    mb.push(Stmt::Throw(call));
    inner.members.push(mb.done());
    c.members.push(MemberAst::Class(inner.id));
    c.members.push(MemberAst::Synth(sneaky(w, run, broken)));
    (
        UnitAst {
            top: c.id,
            classes: vec![c, inner],
            kotlin: None,
        },
        run,
    )
}

#[test]
fn a_synthesised_helper_prints_like_a_method_and_its_calls_resolve() {
    let mut w = World::new();
    let (u, run) = unit(&mut w, false);
    let out = w.print(&u);
    println!("{}", out.text);
    assert!(
        out.text.contains(
            "static <X extends Throwable> RuntimeException dexrs$sneaky(Throwable t) throws X {"
        ),
        "{}",
        out.text
    );
    assert!(out.text.contains("throw (X) t;"), "{}", out.text);
    assert!(
        out.text
            .contains("throw dexrs$sneaky(new IOException(\"x\"));"),
        "{}",
        out.text
    );
    assert!(
        out.text
            .contains("throw Sneaky.dexrs$sneaky(new IOException(\"x\"));"),
        "{}",
        out.text
    );
    // The helper's span carries the id of the method that caused it: two declaration spans
    // of `run`, and a position inside the helper attributes to `run`.
    let spans: Vec<_> = out.source_map.spans_of(SpanId::Method(run)).collect();
    assert_eq!(spans.len(), 2, "{:?}", out.source_map.spans);
    let helper_at = out.text.find("throw (X) t;").unwrap();
    let pos = u32::try_from(out.text[..helper_at].encode_utf16().count()).unwrap();
    assert_eq!(out.source_map.attribute(pos), Some(MemberKey::Method(run)));
    // The class's helpers are found by name; methods by id do not see them.
    let top = u.top_class().unwrap();
    assert!(top.synth_method(NAME).is_some());
    assert_eq!(top.synth_methods().count(), 1);
    assert_eq!(top.methods().count(), 1);
}

#[test]
fn verify_checks_synthesised_bodies_and_calls() {
    let mut w = World::new();
    let (u, _) = unit(&mut w, false);
    let top = u.top_class().unwrap();
    let s = top.synth_method(NAME).unwrap();
    assert_eq!(s.kind(), MethodKind::Static);
    assert_eq!(verify(&s.body, s.kind()), Ok(()));
    let run = top.methods().next().unwrap();
    assert_eq!(verify(&run.body, run.kind), Ok(()));
    // A raw node among the arguments of a call of a synthesised method is found.
    let mut bad = run.body.clone();
    if let Some(Stmt::Throw(Expr {
        kind: ExprKind::SynthCall { args, .. },
        ..
    })) = bad.stmts.first_mut()
    {
        args.push(Expr::synth(
            ExprKind::MethodTypeConst(dexrs_model::ProtoId(0)),
            JType::Null,
        ));
    }
    assert_eq!(
        verify(&bad, MethodKind::Instance).map_err(|e| e.kind),
        Err(BodyErrorKind::RawNode("const-method-type"))
    );
    // A call of a synthesised method is a statement expression.
    let call = sneaky_call(&mut w, u.top_class().unwrap().ty);
    assert!(call.is_statement_expression());
    let mut n = 0;
    call.for_each_child(|_| n += 1);
    assert_eq!(n, 1);
}

fn java_available() -> bool {
    Command::new("java")
        .arg("-version")
        .output()
        .is_ok_and(|o| o.status.success())
}

/// Compiles `text` as `com/example/Sneaky.java` with javac `--release 17`; returns whether
/// it compiled and the UTF-16 positions of the errors.
fn javac(dir: &Path, text: &str) -> (bool, Vec<u32>) {
    let _ = std::fs::remove_dir_all(dir);
    let src = dir.join("src/com/example");
    std::fs::create_dir_all(&src).unwrap();
    let file = src.join("Sneaky.java");
    std::fs::write(&file, text).unwrap();
    let tool = dir.join("DiagDump.java");
    std::fs::write(&tool, include_str!("../support/DiagDump.java")).unwrap();
    let classes = dir.join("classes");
    std::fs::create_dir_all(&classes).unwrap();
    let out = Command::new("java")
        .arg(&tool)
        .arg(&classes)
        .arg(&file)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "DiagDump failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    let mut ok = false;
    let mut errors = Vec::new();
    for line in stdout.lines() {
        if line == "OK" {
            ok = true;
            continue;
        }
        let f: Vec<&str> = line.splitn(7, '\t').collect();
        if f.len() == 7 && f[0] == "ERROR" {
            errors.push(f[4].parse().unwrap());
        }
    }
    (ok, errors)
}

#[test]
fn javac_compiles_the_helper_and_blames_its_cause() {
    if !java_available() {
        println!("skipping: no `java` on PATH to run javac");
        return;
    }
    let base = Path::new(env!("CARGO_TARGET_TMPDIR"));
    let mut w = World::new();
    let (good, _) = unit(&mut w, false);
    let out = w.print(&good);
    let (ok, errors) = javac(&base.join("dexrs-ast-synth-good"), &out.text);
    assert!(ok && errors.is_empty(), "{errors:?}\n{}", out.text);

    let mut w = World::new();
    let (bad, run) = unit(&mut w, true);
    let out = w.print(&bad);
    let (ok, errors) = javac(&base.join("dexrs-ast-synth-bad"), &out.text);
    assert!(!ok && !errors.is_empty(), "{}", out.text);
    for pos in errors {
        assert_eq!(
            out.source_map.attribute(pos),
            Some(MemberKey::Method(run)),
            "error at {pos}\n{}",
            out.text
        );
    }
}

/// `public class Sneaky extends java.io.FileInputStream { public static int one() { return 1; }
/// private Sneaky() throws FileNotFoundException { super((String) null); throw new
/// AssertionError("dex-rs: no constructor in the input"); } }`, the constructor synthesised
/// for a class R8 left without one; without its `throws` clause when `broken` (javac then
/// rejects the call of `FileInputStream(String)`).
fn ctor_unit(w: &mut World, broken: bool) -> UnitAst {
    let cls = "Lcom/example/Sneaky;";
    let fis = "Ljava/io/FileInputStream;";
    let mut c: ClassAst = w.class(cls, PUB);
    c.superclass = Some(w.j(fis));
    let one = w.m(cls, "one", "()I");
    let mut mb = Mb::new(one, MethodKind::Static, PUB.with(STATIC), JType::INT);
    mb.push(Stmt::Return(Some(Expr::lit(Literal::Int(1), JType::INT))));
    c.members.push(mb.done());
    let string = w.j("Ljava/lang/String;");
    let sup = w.m(fis, "<init>", "(Ljava/lang/String;)V");
    let mut ctor = SynthMethodAst::constructor(MemberKey::Class(c.id), AccessFlags::PRIVATE);
    let text = w.string("dex-rs: no constructor in the input");
    let error = w.new_obj(
        "Ljava/lang/AssertionError;",
        "(Ljava/lang/Object;)V",
        vec![text],
    );
    ctor.body.stmts = vec![
        Stmt::CtorCall {
            kind: CtorKind::Super,
            outer: None,
            ctor: Some(sup),
            args: vec![Expr::synth(
                ExprKind::Cast {
                    ty: string.clone(),
                    e: Box::new(Expr::lit(Literal::Null, JType::Null)),
                },
                string,
            )],
            implicit: false,
        },
        Stmt::Throw(error),
    ];
    if !broken {
        ctor.throws.push(w.j("Ljava/io/FileNotFoundException;"));
    }
    c.members.push(MemberAst::Synth(ctor));
    UnitAst {
        top: c.id,
        classes: vec![c],
        kotlin: None,
    }
}

#[test]
fn a_synthesised_constructor_prints_as_a_constructor_of_its_class() {
    let mut w = World::new();
    let u = ctor_unit(&mut w, false);
    let top = u.top_class().unwrap();
    let ctor = top.synth_constructor().unwrap();
    assert_eq!(ctor.kind(), MethodKind::Constructor);
    assert_eq!(&*ctor.name, SynthMethodAst::CONSTRUCTOR_NAME);
    assert_eq!(verify(&ctor.body, ctor.kind()), Ok(()));
    // A constructor's body must start with its constructor call.
    let mut late = ctor.body.clone();
    late.stmts.reverse();
    assert_eq!(
        verify(&late, ctor.kind()).map_err(|e| e.kind),
        Err(BodyErrorKind::MissingCtorCall)
    );
    assert!(top.synth_method("one").is_none());
    let out = w.print(&u);
    println!("{}", out.text);
    assert!(
        out.text
            .contains("    private Sneaky() throws FileNotFoundException {\n        super((String) null);\n        throw new AssertionError(\"dex-rs: no constructor in the input\");\n    }"),
        "{}",
        out.text
    );
    assert!(!out.text.contains("<init>"), "{}", out.text);
    // Its span carries the class's id and is marked synthesised; the map says so in text.
    let at = out.text.find("private Sneaky()").unwrap();
    let pos = u32::try_from(out.text[..at].encode_utf16().count()).unwrap();
    let class = SpanId::Class(top.id);
    let inner = out
        .source_map
        .innermost(pos, |id| id == class)
        .copied()
        .unwrap();
    assert_eq!(inner.start, pos);
    assert!(out.source_map.is_synthesised(&inner));
    assert_eq!(out.source_map.synthesised, vec![inner]);
    assert_eq!(
        out.source_map.attribute(pos),
        Some(MemberKey::Class(top.id))
    );
    let line = format!(
        "synthesised class {} {} {}\n",
        inner.start, inner.end, top.id.0
    );
    assert!(
        out.source_map.to_text().contains(&line),
        "{}",
        out.source_map.to_text()
    );
    // The class's own span is not marked.
    let whole = out
        .source_map
        .spans_of(class)
        .find(|s| s.start == 0)
        .copied();
    assert!(whole.is_none_or(|s| !out.source_map.is_synthesised(&s)));
}

#[test]
fn javac_compiles_the_synthesised_constructor_and_blames_its_class() {
    if !java_available() {
        println!("skipping: no `java` on PATH to run javac");
        return;
    }
    let base = Path::new(env!("CARGO_TARGET_TMPDIR"));
    let mut w = World::new();
    let good = ctor_unit(&mut w, false);
    let out = w.print(&good);
    let (ok, errors) = javac(&base.join("dexrs-ast-synth-ctor-good"), &out.text);
    assert!(ok && errors.is_empty(), "{errors:?}\n{}", out.text);

    let mut w = World::new();
    let bad = ctor_unit(&mut w, true);
    let class = bad.top;
    let out = w.print(&bad);
    let (ok, errors) = javac(&base.join("dexrs-ast-synth-ctor-bad"), &out.text);
    assert!(!ok && !errors.is_empty(), "{}", out.text);
    for pos in errors {
        assert_eq!(
            out.source_map.attribute(pos),
            Some(MemberKey::Class(class)),
            "error at {pos}\n{}",
            out.text
        );
        let span = out
            .source_map
            .innermost(pos, |id| id == SpanId::Class(class))
            .unwrap();
        assert!(
            out.source_map.is_synthesised(span),
            "error at {pos}\n{}",
            out.text
        );
    }
}
