//! The plugin phase's AST vocabulary (`docs/PLUGINS.md` §4.3, `docs/DEOBF.md` §2.2,
//! `docs/DECOMPILE.md` §4 and §7): numbering of duplicate local names on and off, proposed
//! name hints, extern calls (printed and verified) and method notes.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    clippy::many_single_char_names,
    reason = "tests assert on units they built themselves"
)]

use super::common;

use common::*;
use dexrs_ast::{
    BodyErrorKind, Expr, ExprKind, JType, LocalDecl, LocalId, MethodKind, NameHint, UnitAst, verify,
};
use dexrs_ir::{ExternId, InvokeKind, InvokeTarget};

const CLS: &str = "Lcom/t/T;";

/// A unit `com.t.T` with one static method `void m()` built by `f`.
fn unit_with(w: &mut World, f: impl FnOnce(&mut World, &mut Mb)) -> UnitAst {
    let mut c = w.class(CLS, PUB);
    let m = w.m(CLS, "m", "()V");
    let mut mb = Mb::new(m, MethodKind::Static, STATIC, JType::VOID);
    f(w, &mut mb);
    c.members.push(mb.done());
    UnitAst {
        top: c.id,
        classes: vec![c],
        kotlin: None,
    }
}

/// Adds a variable of type `ty` with hint `hint` and declares it with `init`.
fn declare(mb: &mut Mb, ty: JType, hint: Option<NameHint>, init: Expr) -> LocalId {
    let mut d = LocalDecl::var(ty);
    d.name_hint = hint;
    let id = mb.m.body.add_local(d).unwrap();
    mb.push(decl(id, Some(init)));
    id
}

/// The printed names of the method's declarations, in order: `T name = ..;` gives `name`.
fn declared_names(text: &str) -> Vec<String> {
    text.lines()
        .filter_map(|l| {
            let l = l.trim();
            let (head, _) = l.split_once(" = ")?;
            head.rsplit(' ').next().map(str::to_owned)
        })
        .collect()
}

/// Four `String` locals (the first hinted `str2` by the program), two proposed `count`, and
/// one `int`.
fn duplicates(w: &mut World, number: bool) -> Vec<String> {
    w.opts.number_duplicates = number;
    let u = unit_with(w, |w, mb| {
        let string = w.j("Ljava/lang/String;");
        let hint = Some(NameHint::Dex(w.s("str2")));
        let a = w.string("a");
        declare(mb, string.clone(), hint, a);
        for v in ["b", "c"] {
            let e = w.string(v);
            declare(mb, string.clone(), None, e);
        }
        for v in [1, 2] {
            declare(
                mb,
                JType::INT,
                Some(NameHint::Proposed("count".into())),
                int(v),
            );
        }
        declare(mb, JType::BOOLEAN, None, boolean(true));
    });
    let text = w.print(&u).text;
    declared_names(&text)
}

#[test]
fn numbering_off_keeps_the_first_of_a_base_plain() {
    let mut w = World::new();
    assert_eq!(
        duplicates(&mut w, false),
        ["str2", "str", "str3", "count", "count2", "z"]
    );
}

#[test]
fn numbering_on_numbers_every_local_of_a_shared_base_from_one() {
    let mut w = World::new();
    // `str2` is the program's name of one local: a base one local takes stays plain, and
    // the two unnamed strings share `str`, so they take 1 and then 3, the next free number.
    assert_eq!(
        duplicates(&mut w, true),
        ["str2", "str1", "str3", "count1", "count2", "z"]
    );
}

#[test]
fn numbering_on_leaves_a_lone_base_plain() {
    let mut w = World::new();
    w.opts.number_duplicates = true;
    let u = unit_with(&mut w, |w, mb| {
        let string = w.j("Ljava/lang/String;");
        let e = w.string("x");
        declare(mb, string, None, e);
        declare(mb, JType::INT, None, int(3));
    });
    assert_eq!(declared_names(&w.print(&u).text), ["str", "i"]);
}

#[test]
fn numbering_on_counts_only_the_locals_the_code_names() {
    // A table entry nothing declares or reads (an idiom pass inlined it and left its
    // declaration in the table) is never printed: the one printed `String` stays plain.
    let mut w = World::new();
    w.opts.number_duplicates = true;
    let u = unit_with(&mut w, |w, mb| {
        let string = w.j("Ljava/lang/String;");
        let e = w.string("x");
        declare(mb, string.clone(), None, e);
        mb.m.body.add_local(LocalDecl::var(string)).unwrap();
    });
    let text = w.print(&u).text;
    assert_eq!(declared_names(&text), ["str"], "{text}");
    // A variable the code only reads (never declared) is printed, so it counts.
    let mut w = World::new();
    w.opts.number_duplicates = true;
    let u = unit_with(&mut w, |w, mb| {
        let string = w.j("Ljava/lang/String;");
        let read = mb.m.body.add_local(LocalDecl::var(string.clone())).unwrap();
        let e = w.string("x");
        let declared = declare(mb, string.clone(), None, e);
        mb.push(expr(assign(local(declared, &string), local(read, &string))));
    });
    let text = w.print(&u).text;
    assert!(text.contains("String str1 = \"x\";"), "{text}");
    assert!(text.contains("str1 = str2;"), "{text}");
}

#[test]
fn numbering_on_counts_parameters_and_catch_free_locals_alike() {
    let mut w = World::new();
    w.opts.number_duplicates = true;
    let mut c = w.class(CLS, PUB);
    let m = w.m(CLS, "m", "(II)V");
    let mut mb = Mb::new(m, MethodKind::Static, STATIC, JType::VOID);
    for _ in 0..2 {
        let p = mb.m.body.add_local(LocalDecl::param(JType::INT)).unwrap();
        mb.m.params.push(dexrs_ast::JParam {
            local: p,
            annotations: vec![],
        });
    }
    declare(&mut mb, JType::INT, None, int(7));
    c.members.push(mb.done());
    let u = UnitAst {
        top: c.id,
        classes: vec![c],
        kotlin: None,
    };
    let text = w.print(&u).text;
    assert!(text.contains("static void m(int i1, int i2) {"), "{text}");
    assert_eq!(declared_names(&text), ["i3"]);
}

#[test]
fn a_proposed_hint_is_taken_before_the_type() {
    let mut w = World::new();
    let u = unit_with(&mut w, |w, mb| {
        let string = w.j("Ljava/lang/String;");
        let e = w.string("x");
        declare(mb, string, Some(NameHint::Proposed("userName".into())), e);
    });
    assert_eq!(declared_names(&w.print(&u).text), ["userName"]);
}

#[test]
fn a_proposal_that_is_no_identifier_or_is_restricted_is_refused() {
    for bad in [
        "1abc", "a-b", "", "class", "null", "_", "var", "yield", "record", "sealed", "permits",
    ] {
        let mut w = World::new();
        let u = unit_with(&mut w, |w, mb| {
            let string = w.j("Ljava/lang/String;");
            let e = w.string("x");
            declare(mb, string, Some(NameHint::Proposed(bad.into())), e);
        });
        assert_eq!(declared_names(&w.print(&u).text), ["str"], "{bad:?}");
    }
}

#[test]
fn a_proposal_meets_uniqueness_and_type_names_like_any_base() {
    let mut w = World::new();
    let u = unit_with(&mut w, |w, mb| {
        let string = w.j("Ljava/lang/String;");
        // A proposal equal to a type the unit prints is avoided, and so is one another
        // local took.
        let e = w.string("x");
        declare(
            mb,
            string.clone(),
            Some(NameHint::Proposed("String".into())),
            e,
        );
        let e = w.string("y");
        declare(mb, string.clone(), Some(NameHint::Dex(w.s("name"))), e);
        let e = w.string("z");
        declare(mb, string, Some(NameHint::Proposed("name".into())), e);
    });
    assert_eq!(
        declared_names(&w.print(&u).text),
        ["String2", "name", "name2"]
    );
}

#[test]
fn name_hint_helpers_tell_program_names_from_proposals() {
    let mut w = World::new();
    let s = w.s("x");
    let d = LocalDecl::var(JType::INT).named(s);
    assert_eq!(d.dex_hint(), Some(s));
    assert_eq!(d.name_hint, Some(NameHint::Dex(s)));
    assert_eq!(d.origin, None);
    let p = LocalDecl::param(JType::INT).proposed("count");
    assert_eq!(p.dex_hint(), None);
    assert_eq!(p.name_hint, Some(NameHint::Proposed("count".into())));
}

/// An extern call of `class.name(descriptor)` returning `ty`.
fn extern_call(
    w: &mut World,
    kind: InvokeKind,
    recv: Option<Expr>,
    (class, name, descriptor): (&str, &str, &str),
    args: Vec<Expr>,
    ty: JType,
) -> Expr {
    let class = w.t(class);
    Expr::synth(
        ExprKind::ExternCall {
            class,
            name: name.into(),
            descriptor: descriptor.into(),
            kind,
            recv: recv.map(Box::new),
            args,
            type_args: vec![],
        },
        ty,
    )
}

#[test]
fn extern_calls_print_like_calls_of_the_class_set() {
    let mut w = World::new();
    let u = unit_with(&mut w, |w, mb| {
        let string = w.j("Ljava/lang/String;");
        let arg = w.string("12");
        let parse = extern_call(
            w,
            InvokeKind::Static,
            None,
            ("Ljava/lang/Integer;", "parseInt", "(Ljava/lang/String;)I"),
            vec![arg],
            JType::INT,
        );
        declare(mb, JType::INT, None, parse);
        let e = w.string("abc");
        let s = declare(mb, string.clone(), Some(NameHint::Dex(w.s("s"))), e);
        let len = extern_call(
            w,
            InvokeKind::Virtual,
            Some(local(s, &string)),
            ("Ljava/lang/String;", "length", "()I"),
            vec![],
            JType::INT,
        );
        declare(mb, JType::INT, Some(NameHint::Dex(w.s("n"))), len);
        let sb = w.j("Ljava/lang/StringBuilder;");
        let builder = w.new_obj("Ljava/lang/StringBuilder;", "()V", vec![]);
        let b = declare(mb, sb.clone(), None, builder);
        let set = extern_call(
            w,
            InvokeKind::Virtual,
            Some(local(b, &sb)),
            ("Ljava/lang/StringBuilder;", "setLength", "(I)V"),
            vec![int(0)],
            JType::VOID,
        );
        mb.push(expr(set));
    });
    let text = w.print(&u).text;
    for want in [
        "int i = Integer.parseInt(\"12\");",
        "int n = s.length();",
        "sb.setLength(0);",
    ] {
        assert!(text.contains(want), "{want} not in\n{text}");
    }
}

#[test]
fn an_extern_super_call_names_its_interface() {
    let mut w = World::new();
    let iface = w.j("Ljava/util/Collection;");
    let mut c = w.class(CLS, PUB);
    c.interfaces = vec![iface];
    let m = w.m(CLS, "m", "()Z");
    let mut mb = Mb::new(m, MethodKind::Instance, PUB, JType::BOOLEAN);
    let sup = Expr::synth(ExprKind::Super, JType::Null);
    let call = extern_call(
        &mut w,
        InvokeKind::Super,
        Some(sup),
        ("Ljava/util/Collection;", "isEmpty", "()Z"),
        vec![],
        JType::BOOLEAN,
    );
    mb.push(ret(call));
    c.members.push(mb.done());
    let u = UnitAst {
        top: c.id,
        classes: vec![c],
        kotlin: None,
    };
    let text = w.print(&u).text;
    assert!(
        text.contains("return Collection.super.isEmpty();"),
        "{text}"
    );
}

fn verify_one(e: Expr, kind: MethodKind) -> Result<(), BodyErrorKind> {
    let mut b = dexrs_ast::Body::new();
    b.stmts.push(expr(e));
    verify(&b, kind).map_err(|err| err.kind)
}

#[test]
fn verify_rejects_a_call_with_an_extern_target_and_checks_extern_calls() {
    let mut w = World::new();
    let call = Expr::synth(
        ExprKind::Call {
            recv: None,
            target: InvokeTarget::Extern(ExternId(0)),
            kind: InvokeKind::Static,
            type_args: vec![],
            args: vec![],
        },
        JType::VOID,
    );
    assert_eq!(
        verify_one(call, MethodKind::Static),
        Err(BodyErrorKind::ExternTarget)
    );
    let ok = extern_call(
        &mut w,
        InvokeKind::Static,
        None,
        ("Ljava/lang/System;", "gc", "()V"),
        vec![],
        JType::VOID,
    );
    assert_eq!(verify_one(ok, MethodKind::Static), Ok(()));
    let ctor = extern_call(
        &mut w,
        InvokeKind::Direct,
        Some(Expr::synth(ExprKind::This, JType::Null)),
        ("Ljava/lang/Object;", "<init>", "()V"),
        vec![],
        JType::VOID,
    );
    assert_eq!(
        verify_one(ctor, MethodKind::Instance),
        Err(BodyErrorKind::ExternName)
    );
    // A virtual call through `super` would dispatch differently.
    let through_super = extern_call(
        &mut w,
        InvokeKind::Virtual,
        Some(Expr::synth(ExprKind::Super, JType::Null)),
        ("Ljava/lang/Object;", "hashCode", "()I"),
        vec![],
        JType::INT,
    );
    assert_eq!(
        verify_one(through_super, MethodKind::Instance),
        Err(BodyErrorKind::InvokeSuperMismatch)
    );
    // `invoke-super` on another object has no Java form.
    let s = w.string("x");
    let other = extern_call(
        &mut w,
        InvokeKind::Super,
        Some(s),
        ("Ljava/lang/Object;", "hashCode", "()I"),
        vec![],
        JType::INT,
    );
    assert_eq!(
        verify_one(other, MethodKind::Instance),
        Err(BodyErrorKind::RawNode("invoke-super on another object"))
    );
    let custom = extern_call(
        &mut w,
        InvokeKind::Custom,
        None,
        ("Ljava/lang/Object;", "x", "()V"),
        vec![],
        JType::VOID,
    );
    assert_eq!(
        verify_one(custom, MethodKind::Static),
        Err(BodyErrorKind::RawNode("invoke-custom"))
    );
}

#[test]
fn extern_calls_are_statement_expressions_whose_children_are_visited() {
    let mut w = World::new();
    let arg = w.string("12");
    let e = extern_call(
        &mut w,
        InvokeKind::Static,
        None,
        ("Ljava/lang/Integer;", "parseInt", "(Ljava/lang/String;)I"),
        vec![arg],
        JType::INT,
    );
    assert!(e.is_statement_expression());
    let mut n = 0;
    e.for_each_child(|_| n += 1);
    assert_eq!(n, 1);
}

#[test]
fn notes_print_as_one_block_comment_before_the_declaration() {
    let mut w = World::new();
    let mut c = w.class(CLS, PUB);
    let m = w.m(CLS, "m", "()V");
    let mut mb = Mb::new(m, MethodKind::Static, acc(&[PUB, STATIC]), JType::VOID);
    mb.m.notes = vec![
        "dex-rs: 2 strings decrypted".into(),
        "folded \"a*/b\" from \\u0041\nnext".into(),
    ];
    mb.m.comments = vec!["kept".into()];
    c.members.push(mb.done());
    let u = UnitAst {
        top: c.id,
        classes: vec![c],
        kotlin: None,
    };
    let text = w.print(&u).text;
    let want = "    /*\n     * dex-rs: 2 strings decrypted\n     * folded \"a* /b\" from \
                \\\\u0041\\nnext\n     */\n    /* kept */\n    public static void m() {";
    assert!(text.contains(want), "{want}\nnot in\n{text}");
    // No notes, no comment.
    let mut w = World::new();
    let mut c = w.class(CLS, PUB);
    let m = w.m(CLS, "m", "()V");
    c.members
        .push(Mb::new(m, MethodKind::Static, STATIC, JType::VOID).done());
    let u = UnitAst {
        top: c.id,
        classes: vec![c],
        kotlin: None,
    };
    assert!(!w.print(&u).text.contains("/*"));
}
