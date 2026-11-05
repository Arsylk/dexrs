//! Synthesised members: a method a pass adds without an id (legalise's `dexrs$sneaky`
//! helper, `docs/DECOMPILE.md` §8) prints like any other method under its own name, calls
//! to it print unqualified inside its class and qualified elsewhere, `verify` checks its
//! body and calls, the source map attributes it to the member that caused it, and javac
//! compiles the result (when `java` is on `PATH`).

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

use std::path::Path;
use std::process::Command;

use common::{Mb, PUB, STATIC, World};
use dexrs_ast::{
    BodyErrorKind, ClassAst, Expr, ExprKind, JParam, JType, JTypeParam, JTypeVarOwner, Literal,
    LocalDecl, MemberAst, MemberKey, MethodKind, SpanId, Stmt, SynthMethodAst, UnitAst, verify,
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
    std::fs::write(&tool, include_str!("support/DiagDump.java")).unwrap();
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
