//! One test per printer rule (`docs/DECOMPILE.md` §7), on small hand-built units.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    clippy::many_single_char_names,
    clippy::too_many_lines,
    reason = "tests assert on units they built themselves"
)]

mod common;

use common::*;
use dexrs_ast::{
    BodyErrorKind, Case, CaseLabel, ClassAlias, ClassNesting, CtorKind, Expr, ExprKind,
    HiddenReason, HideKind, JBinOp, JEnumConstant, JEnumConstantNamed, JRefQualifier, JType,
    JTypeArg, JUnOp, LabelId, LambdaBody, Literal, LocalDecl, LocalId, LocalRole, MAX_DEPTH,
    MAX_TYPE_DEPTH, MemberAst, MemberKey, MethodKind, Provenance, SourceMap, SpanId, Stmt, Tier,
    UnitAst, verify, verify_enum_constant,
};
use dexrs_ir::{InvokeKind, InvokeTarget};
use dexrs_model::{AccessFlags, CodeUnit};

const CLS: &str = "Lcom/t/T;";

/// A unit `com.t.T` with one static method `int m()` built by `f`.
fn unit_with(w: &mut World, f: impl FnOnce(&mut World, &mut Mb)) -> UnitAst {
    let mut c = w.class(CLS, PUB);
    let m = w.m(CLS, "m", "()I");
    let mut mb = Mb::new(m, MethodKind::Static, STATIC, JType::INT);
    f(w, &mut mb);
    c.members.push(mb.done());
    UnitAst {
        top: c.id,
        classes: vec![c],
        kotlin: None,
    }
}

fn text_of(w: &mut World, f: impl FnOnce(&mut World, &mut Mb)) -> String {
    let u = unit_with(w, f);
    w.print(&u).text
}

/// The printed form of `e` as the value of a return statement.
fn expr_text(w: &mut World, f: impl FnOnce(&mut World, &mut Mb) -> Expr) -> String {
    let t = text_of(w, |w, mb| {
        let e = f(w, mb);
        mb.push(ret(e));
    });
    let line = t
        .lines()
        .find(|l| l.trim_start().starts_with("return "))
        .unwrap();
    line.trim()
        .strip_prefix("return ")
        .unwrap()
        .strip_suffix(';')
        .unwrap()
        .to_owned()
}

fn var(i: u32) -> Expr {
    local(LocalId(i), &JType::INT)
}

/// Adds int parameters a, b, c, d, e (locals 0 to 4) and boolean p, q (5, 6).
fn params(w: &mut World, mb: &mut Mb) {
    for n in ["a", "b", "c", "d", "e"] {
        mb.param(w, JType::INT, n);
    }
    mb.param(w, JType::BOOLEAN, "p");
    mb.param(w, JType::BOOLEAN, "q");
}

fn b(op: JBinOp, l: Expr, r: Expr) -> Expr {
    let ty = if op.is_comparison() || matches!(op, JBinOp::CondAnd | JBinOp::CondOr) {
        JType::BOOLEAN
    } else {
        JType::INT
    };
    bin(op, l, r, ty)
}

fn pz() -> Expr {
    local(LocalId(5), &JType::BOOLEAN)
}

fn qz() -> Expr {
    local(LocalId(6), &JType::BOOLEAN)
}

#[test]
fn precedence_adds_exactly_the_required_parentheses() {
    let mut w = World::new();
    let cases: Vec<(Expr, &str)> = vec![
        (
            b(JBinOp::Mul, b(JBinOp::Add, var(0), var(1)), var(2)),
            "(a + b) * c",
        ),
        (
            b(JBinOp::Add, var(0), b(JBinOp::Mul, var(1), var(2))),
            "a + b * c",
        ),
        (
            b(JBinOp::Sub, b(JBinOp::Sub, var(0), var(1)), var(2)),
            "a - b - c",
        ),
        (
            b(JBinOp::Sub, var(0), b(JBinOp::Sub, var(1), var(2))),
            "a - (b - c)",
        ),
        (
            b(JBinOp::Add, var(0), b(JBinOp::Add, var(1), var(2))),
            "a + (b + c)",
        ),
        (
            b(JBinOp::Div, var(0), b(JBinOp::Mul, var(1), var(2))),
            "a / (b * c)",
        ),
        (
            b(JBinOp::Shl, var(0), b(JBinOp::Add, var(1), var(2))),
            "a << (b + c)",
        ),
        (
            b(JBinOp::Shl, b(JBinOp::Add, var(0), var(1)), var(2)),
            "(a + b) << c",
        ),
        (
            b(JBinOp::Add, b(JBinOp::Shl, var(0), var(1)), var(2)),
            "(a << b) + c",
        ),
        (
            b(JBinOp::Or, b(JBinOp::And, var(0), var(1)), var(2)),
            "(a & b) | c",
        ),
        (
            b(JBinOp::Eq, b(JBinOp::And, var(0), var(1)), int(0)),
            "(a & b) == 0",
        ),
        (
            b(JBinOp::CondOr, b(JBinOp::CondAnd, pz(), qz()), pz()),
            "(p && q) || p",
        ),
        (
            b(JBinOp::CondAnd, pz(), b(JBinOp::CondOr, qz(), pz())),
            "p && (q || p)",
        ),
        (
            b(JBinOp::CondAnd, b(JBinOp::CondAnd, pz(), qz()), pz()),
            "p && q && p",
        ),
        (
            un(JUnOp::Neg, un(JUnOp::Neg, var(0), JType::INT), JType::INT),
            "-(-a)",
        ),
        (
            un(
                JUnOp::Neg,
                un(JUnOp::PreDec, var(0), JType::INT),
                JType::INT,
            ),
            "-(--a)",
        ),
        (un(JUnOp::Neg, int(-1), JType::INT), "-(-1)"),
        (
            un(JUnOp::Plus, un(JUnOp::Neg, var(0), JType::INT), JType::INT),
            "+-a",
        ),
        (
            un(JUnOp::Neg, b(JBinOp::Add, var(0), var(1)), JType::INT),
            "-(a + b)",
        ),
        (
            b(JBinOp::Sub, var(0), un(JUnOp::Neg, var(1), JType::INT)),
            "a - -b",
        ),
        (b(JBinOp::Sub, var(0), int(-1)), "a - -1"),
        (
            un(
                JUnOp::BitNot,
                un(JUnOp::PostInc, var(0), JType::INT),
                JType::INT,
            ),
            "~a++",
        ),
        (
            cast(JType::LONG, un(JUnOp::Neg, var(0), JType::INT)),
            "(long) -a",
        ),
        (
            cast(JType::INT, b(JBinOp::Add, var(0), var(1))),
            "(int) (a + b)",
        ),
        (
            cond(pz(), var(0), cond(qz(), var(1), var(2))),
            "p ? a : q ? b : c",
        ),
        (
            cond(cond(pz(), boolean(true), qz()), var(1), var(2)),
            "(p ? true : q) ? b : c",
        ),
        (
            b(JBinOp::Add, cond(pz(), var(0), var(1)), var(2)),
            "(p ? a : b) + c",
        ),
        (assign(var(0), assign(var(1), var(2))), "a = b = c"),
        (
            b(JBinOp::Add, assign(var(0), var(1)), var(2)),
            "(a = b) + c",
        ),
        (
            un(JUnOp::Not, b(JBinOp::Lt, var(0), var(1)), JType::BOOLEAN),
            "!(a < b)",
        ),
    ];
    for (e, expected) in cases {
        let got = expr_text(&mut w, |w, mb| {
            params(w, mb);
            e
        });
        assert_eq!(got, expected);
    }
}

#[test]
fn reference_casts_and_receivers_get_parentheses() {
    let mut w = World::new();
    let object = w.j("Ljava/lang/Object;");
    let string = w.j("Ljava/lang/String;");
    let integer = w.j("Ljava/lang/Integer;");
    // (Integer) (-1): a reference cast of a negative literal.
    let got = expr_text(&mut w, |_, _| {
        cast(integer.clone(), lit(Literal::Int(-1), JType::INT))
    });
    assert_eq!(got, "(Integer) (-1)");
    // ((String) o).length()
    let got = expr_text(&mut w, |w, mb| {
        let o = mb.param(w, object.clone(), "o");
        let c = cast(string.clone(), local(o, &object));
        w.call(
            InvokeKind::Virtual,
            Some(c),
            "Ljava/lang/String;",
            "length",
            "()I",
            vec![],
        )
    });
    assert_eq!(got, "((String) o).length()");
    // (new int[]{1, 2})[0] and (new int[3]).length
    let ia = JType::INT.array_of();
    let got = expr_text(&mut w, |_, _| {
        let na = Expr::synth(
            ExprKind::NewArray {
                ty: ia.clone(),
                dims: vec![],
                init: Some(vec![int(1), int(2)]),
            },
            ia.clone(),
        );
        index(na, int(0))
    });
    assert_eq!(got, "(new int[]{1, 2})[0]");
    let got = expr_text(&mut w, |_, _| {
        let na = Expr::synth(
            ExprKind::NewArray {
                ty: ia.clone(),
                dims: vec![int(3)],
                init: None,
            },
            ia.clone(),
        );
        Expr::synth(ExprKind::ArrayLength(Box::new(na)), JType::INT)
    });
    assert_eq!(got, "(new int[3]).length");
    // An array literal outside a declaration prints as an array creation.
    let got = expr_text(&mut w, |_, _| {
        let al = Expr::synth(ExprKind::ArrayLit(vec![int(1)]), ia.clone());
        Expr::synth(ExprKind::ArrayLength(Box::new(al)), JType::INT)
    });
    assert_eq!(got, "(new int[]{1}).length");
    // instanceof sits with the relational operators.
    let got = expr_text(&mut w, |w, mb| {
        let o = mb.param(w, object.clone(), "o");
        let io = Expr::synth(
            ExprKind::InstanceOf {
                e: Box::new(local(o, &object)),
                ty: string.clone(),
            },
            JType::BOOLEAN,
        );
        cond(un(JUnOp::Not, io, JType::BOOLEAN), int(1), int(0))
    });
    assert_eq!(got, "!(o instanceof String) ? 1 : 0");
}

#[test]
fn aliases_rename_declarations_and_references() {
    let mut w = World::new();
    let ty = w.t(CLS);
    w.aliases
        .set_class(ty, ClassAlias::top_level("com.t", "Renamed").renamed("T-1"));
    let f = w.f(CLS, "do", "I");
    w.aliases.rename_field(f, "f3", "do");
    let mut c = w.class(CLS, PUB);
    c.members.push(field(f, STATIC, JType::INT, None));
    let m = w.m(CLS, "m", "()I");
    let mut mb = Mb::new(m, MethodKind::Static, STATIC, JType::INT);
    let read = w.sfield(CLS, "do", "I");
    mb.push(ret(read));
    c.members.push(mb.done());
    let u = UnitAst {
        top: c.id,
        classes: vec![c],
        kotlin: None,
    };
    let out = w.print(&u);
    assert_eq!(out.path, "com/t/Renamed.java");
    assert!(
        out.text
            .contains("/* renamed from: T-1 */\npublic class Renamed {")
    );
    assert!(
        out.text
            .contains("    /* renamed from: do */\n    static int f3;")
    );
    assert!(out.text.contains("return f3;"));
}

#[test]
fn locals_are_named_uniquely_in_nested_scopes_and_reused_in_siblings() {
    let mut w = World::new();
    let string = w.j("Ljava/lang/String;");
    let t = text_of(&mut w, |w, mb| {
        let p = mb.param(w, JType::INT, "x");
        let a = mb.var(w, JType::INT, Some("x"));
        let b = mb.var(w, JType::INT, Some("y"));
        let c = mb.var(w, JType::INT, Some("y"));
        let bad = mb.var(w, string.clone(), Some("class"));
        let bad2 = mb.var(w, string.clone(), Some("1st"));
        let typ = mb.var(w, string.clone(), Some("String"));
        mb.push(Stmt::Nested(vec![decl(a, Some(local(p, &JType::INT)))]));
        mb.push(Stmt::Nested(vec![decl(b, Some(int(1)))]));
        mb.push(Stmt::Nested(vec![decl(c, Some(int(2)))]));
        let s1 = w.string("a");
        let s2 = w.string("b");
        let s3 = w.string("c");
        mb.push(decl(bad, Some(s1)));
        mb.push(decl(bad2, Some(s2)));
        mb.push(decl(typ, Some(s3)));
        mb.push(ret(int(0)));
    });
    // The local hinted like the parameter gets a suffix; siblings reuse `y`.
    assert!(t.contains("int x2 = x;"), "{t}");
    assert!(t.contains("int y = 1;"), "{t}");
    assert!(t.contains("int y = 2;"), "{t}");
    // Invalid hints fall back to the type; the type's own name is avoided.
    assert!(t.contains("String str = \"a\";"), "{t}");
    assert!(t.contains("String str2 = \"b\";"), "{t}");
    // A hint that names a type the unit prints gets a suffix rather than obscure it.
    assert!(t.contains("String String2 = \"c\";"), "{t}");
}

#[test]
fn lambda_parameters_avoid_enclosing_locals() {
    let mut w = World::new();
    let runnable_like = w.j("Ljava/util/function/IntUnaryOperator;");
    let t = text_of(&mut w, |w, mb| {
        let x = mb.var(w, JType::INT, Some("x"));
        let lp = mb.var(w, JType::INT, Some("x"));
        let f = mb.var(w, runnable_like.clone(), Some("f"));
        mb.push(decl(x, Some(int(1))));
        let lam = Expr::synth(
            ExprKind::Lambda {
                params: vec![lp],
                typed_params: true,
                body: LambdaBody::Expr(Box::new(b(
                    JBinOp::Add,
                    local(lp, &JType::INT),
                    local(x, &JType::INT),
                ))),
                origin: dexrs_ast::LambdaOrigin::Impl(dexrs_model::MethodId(0)),
            },
            runnable_like.clone(),
        );
        mb.push(decl(f, Some(lam)));
        mb.push(ret(int(0)));
    });
    assert!(
        t.contains("IntUnaryOperator f = (int x2) -> x2 + x;"),
        "{t}"
    );
}

#[test]
fn a_lambda_in_an_initialiser_never_redeclares_the_local_it_initialises() {
    // `Runnable r = () -> { Runnable r = ..; };`: the outer local's scope starts with its own
    // initialiser (JLS §6.3, §6.4), so the locals of the nested block lambdas, all of type
    // Runnable and without a hint, each get a name of their own (javac: "variable runnable
    // is already defined"). The same holds for a try-with-resources variable. A declaration
    // whose initialiser's lambdas took no name it would get keeps its name (the test
    // `lambda_parameters_avoid_enclosing_locals` and the printer goldens).
    let mut w = World::new();
    let runnable = w.j("Ljava/lang/Runnable;");
    let closeable = w.j("Ljava/lang/AutoCloseable;");
    let t = text_of(&mut w, |w, mb| {
        let levels: Vec<LocalId> = (0..3).map(|_| mb.var(w, runnable.clone(), None)).collect();
        let print = w.call(InvokeKind::Static, None, CLS, "touch", "()V", vec![]);
        let mut body = vec![expr(print)];
        for &l in levels.iter().rev() {
            let lambda = Expr::synth(
                ExprKind::Lambda {
                    params: vec![],
                    typed_params: false,
                    body: LambdaBody::Block(body),
                    origin: dexrs_ast::LambdaOrigin::Impl(dexrs_model::MethodId(0)),
                },
                runnable.clone(),
            );
            let run = w.call(
                InvokeKind::Interface,
                Some(local(l, &runnable)),
                "Ljava/lang/Runnable;",
                "run",
                "()V",
                vec![],
            );
            body = vec![decl(l, Some(lambda)), expr(run)];
        }
        mb.m.body.stmts.extend(body);
        // try (AutoCloseable c = open(() -> { AutoCloseable c2 = null; })) {}
        let outer = mb.var(w, closeable.clone(), None);
        let inner = mb.var(w, closeable.clone(), None);
        let lambda = Expr::synth(
            ExprKind::Lambda {
                params: vec![],
                typed_params: false,
                body: LambdaBody::Block(vec![decl(
                    inner,
                    Some(Expr::lit(Literal::Null, JType::Null)),
                )]),
                origin: dexrs_ast::LambdaOrigin::Impl(dexrs_model::MethodId(0)),
            },
            runnable.clone(),
        );
        let open = w.call(
            InvokeKind::Static,
            None,
            CLS,
            "open",
            "(Ljava/lang/Runnable;)Ljava/lang/AutoCloseable;",
            vec![lambda],
        );
        mb.push(Stmt::Try {
            resources: vec![dexrs_ast::TryResource {
                local: outer,
                init: Some(open),
            }],
            body: vec![],
            catches: vec![],
            finally: None,
        });
        mb.push(ret(int(0)));
    });
    // The innermost lambda's local is named first and keeps the type's name; each
    // enclosing declaration avoids what its initialiser's lambdas declared.
    assert!(t.contains("Runnable runnable3 = () -> {"), "{t}");
    assert!(t.contains("Runnable runnable2 = () -> {"), "{t}");
    assert!(t.contains("Runnable runnable = () -> "), "{t}");
    assert!(t.contains("runnable3.run();"), "{t}");
    assert_eq!(t.matches("Runnable runnable = ").count(), 1, "{t}");
    assert!(t.contains("try (AutoCloseable autoCloseable2 = "), "{t}");
    assert!(t.contains("AutoCloseable autoCloseable = null;"), "{t}");
}

#[test]
fn static_fields_by_simple_name_are_never_shadowed() {
    let mut w = World::new();
    let f = w.f(CLS, "count", "I");
    let t = text_of(&mut w, |w, mb| {
        let l = mb.var(w, JType::INT, Some("count"));
        let read = w.sfield(CLS, "count", "I");
        mb.push(decl(l, Some(read)));
        mb.push(ret(local(l, &JType::INT)));
    });
    let _ = f;
    assert!(t.contains("int count2 = count;"), "{t}");
}

#[test]
fn imports_follow_the_name_environment() {
    let mut w = World::new();
    // A class String in the unit's own package hides java.lang.String.
    w.env.add_package_type("com.t", "String");
    // A member type Entry inherited by T blocks importing another Entry.
    let t_ty = w.t(CLS);
    w.env.add_member_type(t_ty, "Entry");
    let string = w.j("Ljava/lang/String;");
    let other_entry = w.j("Lcom/other/Entry;");
    let list = w.j("Ljava/util/List;");
    let same_pkg = w.j("Lcom/t/Helper;");
    let entry_ty = w.j("Ljava/util/Map$Entry;");
    let t = text_of(&mut w, |w, mb| {
        for (k, ty) in [&string, &other_entry, &list, &same_pkg, &entry_ty]
            .into_iter()
            .enumerate()
        {
            let v = mb.var(w, ty.clone(), Some(&format!("v{k}")));
            mb.push(decl(v, Some(null())));
        }
        mb.push(ret(int(0)));
    });
    assert!(t.contains("java.lang.String v0"), "{t}");
    assert!(t.contains("com.other.Entry v1"), "{t}");
    assert!(t.contains("\nimport java.util.List;\n"), "{t}");
    assert!(t.contains("List v2"), "{t}");
    assert!(t.contains("Helper v3"), "{t}");
    assert!(!t.contains("import com.t.Helper"), "{t}");
    assert!(t.contains("\nimport java.util.Map;\n"), "{t}");
    assert!(t.contains("Map.Entry v4"), "{t}");
}

#[test]
fn import_conflicts_qualify_all_but_one() {
    let mut w = World::new();
    let a = w.j("Lcom/a/Thing;");
    let b2 = w.j("Lcom/b/Thing;");
    let t = text_of(&mut w, |w, mb| {
        let x = mb.var(w, a.clone(), None);
        let y = mb.var(w, b2.clone(), None);
        mb.push(decl(x, Some(null())));
        mb.push(decl(y, Some(null())));
        mb.push(ret(int(0)));
    });
    assert!(t.contains("import com.a.Thing;"), "{t}");
    assert!(t.contains("Thing thing = null;"), "{t}");
    assert!(t.contains("com.b.Thing thing2 = null;"), "{t}");
}

#[test]
fn qualify_all_writes_no_import() {
    let mut w = World::new();
    let list = w.j("Ljava/util/List;");
    let mut u = unit_with(&mut w, |w, mb| {
        let x = mb.var(w, list.clone(), Some("x"));
        mb.push(decl(x, Some(null())));
        let max = w.sfield("Ljava/lang/Integer;", "MAX_VALUE", "I");
        mb.push(ret(max));
    });
    w.opts.qualify_all.insert(u.top);
    let out = w.print(&u);
    assert!(!out.text.contains("import"), "{}", out.text);
    assert!(out.text.contains("java.util.List x = null;"));
    assert!(out.text.contains("return java.lang.Integer.MAX_VALUE;"));
    u.classes[0].access = AccessFlags::NONE;
    let out2 = w.print(&u);
    assert!(out2.text.contains("\nclass T {"));
}

#[test]
fn literal_constants_name_java_lang_through_the_environment() {
    let mut w = World::new();
    w.env.add_package_type("com.t", "Integer");
    let got = expr_text(&mut w, |_, _| lit(Literal::Int(i32::MIN), JType::INT));
    assert_eq!(got, "java.lang.Integer.MIN_VALUE");
}

#[test]
fn super_calls_of_interface_methods_name_the_interface() {
    let mut w = World::new();
    let iface = "Lcom/t/I;";
    let base = "Lcom/t/Base;";
    let mut c = w.class(CLS, PUB);
    let base_t = w.j(base);
    let iface_t = w.j(iface);
    c.superclass = Some(base_t.clone());
    c.interfaces = vec![iface_t.clone()];
    let m = w.m(CLS, "m", "()V");
    let mut mb = Mb::new(m, MethodKind::Instance, PUB, JType::VOID);
    let s1 = Expr::synth(ExprKind::Super, iface_t.clone());
    let c1 = w.call(InvokeKind::Super, Some(s1), iface, "d", "()V", vec![]);
    mb.push(expr(c1));
    let s2 = Expr::synth(ExprKind::Super, base_t.clone());
    let c2 = w.call(InvokeKind::Super, Some(s2), base, "d", "()V", vec![]);
    mb.push(expr(c2));
    c.members.push(mb.done());
    let u = UnitAst {
        top: c.id,
        classes: vec![c],
        kotlin: None,
    };
    let t = w.print(&u).text;
    assert!(
        t.contains("        I.super.d();\n        super.d();\n"),
        "{t}"
    );
}

#[test]
fn statements_after_one_that_cannot_complete_are_dropped() {
    let mut w = World::new();
    let t = text_of(&mut w, |w, mb| {
        params(w, mb);
        let l = LabelId(4);
        mb.push(Stmt::Labeled {
            label: l,
            stmt: Box::new(Stmt::Nested(vec![
                Stmt::If {
                    cond: pz(),
                    then: vec![Stmt::Break(Some(l))],
                    else_: vec![],
                },
                ret(int(1)),
                expr(un(JUnOp::PostInc, var(0), JType::INT)),
            ])),
        });
        mb.push(Stmt::If {
            cond: pz(),
            then: vec![ret(int(2))],
            else_: vec![Stmt::Throw(null())],
        });
        mb.push(Stmt::Comment("kept".into()));
        mb.push(ret(int(3)));
    });
    // The labeled block can complete (its break), so the if after it prints; the if
    // cannot, so the final return is dropped while the comment stays.
    assert!(t.contains("label4: {"), "{t}");
    assert!(t.contains("break label4;"), "{t}");
    assert!(!t.contains("a++"), "{t}");
    assert!(
        t.contains("} else {\n            throw null;\n        }\n        /* kept */\n    }"),
        "{t}"
    );
    assert!(!t.contains("return 3"), "{t}");
}

#[test]
fn case_groups_that_declare_are_braced_and_char_labels_are_characters() {
    let mut w = World::new();
    let t = text_of(&mut w, |w, mb| {
        let c = mb.param(w, JType::CHAR, "c");
        let x = mb.var(w, JType::INT, Some("x"));
        mb.push(Stmt::Switch {
            subject: local(c, &JType::CHAR),
            cases: vec![
                Case {
                    labels: vec![
                        CaseLabel::Lit(Literal::Int(65)),
                        CaseLabel::Lit(Literal::Int(10)),
                    ],
                    is_default: true,
                    body: vec![decl(x, Some(int(1))), ret(local(x, &JType::INT))],
                },
                Case {
                    labels: vec![CaseLabel::Lit(Literal::Int(0x1_0000))],
                    is_default: false,
                    body: vec![],
                },
            ],
        });
        mb.push(ret(int(0)));
    });
    assert!(
        t.contains(
            "switch (c) {\n            case 'A':\n            case '\\n':\n            default: {\n                int x = 1;\n                return x;\n            }\n            case 65536:\n        }"
        ),
        "{t}"
    );
}

#[test]
fn for_initialisers_print_in_the_header_or_before_the_loop() {
    let mut w = World::new();
    let t = text_of(&mut w, |w, mb| {
        let i = mb.var(w, JType::INT, Some("i"));
        let j = mb.var(w, JType::INT, Some("j"));
        let k = mb.var(w, JType::LONG, Some("k"));
        let n = mb.var(w, JType::INT, Some("n"));
        mb.push(decl(n, Some(int(0))));
        // Two declarations of one type stay in the header.
        mb.push(Stmt::For {
            init: vec![decl(i, Some(int(0))), decl(j, Some(int(9)))],
            cond: Some(b(JBinOp::Lt, local(i, &JType::INT), local(j, &JType::INT))),
            update: vec![
                un(JUnOp::PostInc, local(i, &JType::INT), JType::INT),
                un(JUnOp::PostDec, local(j, &JType::INT), JType::INT),
            ],
            body: vec![],
            label: None,
        });
        // Declarations of two types go before the loop.
        let k2 = mb.var(w, JType::INT, Some("m"));
        mb.push(Stmt::For {
            init: vec![
                decl(k, Some(lit(Literal::Long(1), JType::LONG))),
                decl(k2, None),
            ],
            cond: None,
            update: vec![],
            body: vec![Stmt::Break(None)],
            label: None,
        });
        // Expression statements stay in the header.
        mb.push(Stmt::For {
            init: vec![expr(assign(local(n, &JType::INT), int(1)))],
            cond: Some(boolean(false)),
            update: vec![],
            body: vec![],
            label: None,
        });
        mb.push(ret(local(n, &JType::INT)));
    });
    assert!(
        t.contains("for (int i = 0, j = 9; i < j; i++, j--) {"),
        "{t}"
    );
    assert!(
        t.contains("long k = 1L;\n        int m;\n        for (;;) {"),
        "{t}"
    );
    assert!(t.contains("for (n = 1; false;) {"), "{t}");
}

#[test]
fn comments_are_escaped() {
    let mut w = World::new();
    let t = text_of(&mut w, |_, mb| {
        mb.push(Stmt::Comment(
            "line one */\nline \\u000a two\u{202e}".into(),
        ));
        mb.push(ret(int(0)));
    });
    assert!(
        t.contains("        /*\n         * line one * /\n         * line \\\\u000a two\\\\u202e\n         */\n"),
        "{t}"
    );
}

#[test]
fn markers_for_tiers_synthetic_and_bridge_members() {
    let mut w = World::new();
    let mut c = w.class(CLS, PUB);
    let m = w.m(CLS, "m", "()V");
    let mut mb = Mb::new(
        m,
        MethodKind::Instance,
        acc(&[PUB, AccessFlags::SYNTHETIC, AccessFlags::BRIDGE]),
        JType::VOID,
    );
    mb.m.tier = Tier::Bytecode;
    c.members.push(mb.done());
    let h = w.m(CLS, "h", "()V");
    let mut hb = Mb::new(h, MethodKind::Instance, PUB, JType::VOID);
    hb.m.hidden = Some(HiddenReason::absorbed(
        HideKind::Accessor,
        MemberKey::Method(m),
    ));
    c.members.push(hb.done());
    let u = UnitAst {
        top: c.id,
        classes: vec![c],
        kotlin: None,
    };
    let out = w.print(&u);
    assert!(
        out.text.contains("    /* dex-rs: tier 4 (bytecode) */\n    /* bridge */\n    /* synthetic */\n    public void m() {\n    }\n}"),
        "{}",
        out.text
    );
    assert!(!out.text.contains(" h()"));
    assert_eq!(
        out.source_map.absorbed,
        vec![(MemberKey::Method(h), MemberKey::Method(m))]
    );
    assert_eq!(
        out.source_map.absorber(MemberKey::Method(h)),
        MemberKey::Method(m)
    );
}

#[test]
fn interface_members_print_without_implicit_modifiers() {
    let mut w = World::new();
    let mut c = w.class(
        CLS,
        acc(&[PUB, AccessFlags::INTERFACE, AccessFlags::ABSTRACT]),
    );
    let k = w.f(CLS, "K", "I");
    c.members.push(field(
        k,
        acc(&[PUB, STATIC, FINAL]),
        JType::INT,
        Some(int(1)),
    ));
    let a = w.m(CLS, "a", "()V");
    c.members.push(
        Mb::new(
            a,
            MethodKind::Instance,
            acc(&[PUB, AccessFlags::ABSTRACT]),
            JType::VOID,
        )
        .done(),
    );
    let d = w.m(CLS, "d", "()V");
    c.members
        .push(Mb::new(d, MethodKind::Instance, PUB, JType::VOID).done());
    let s = w.m(CLS, "s", "([I)V");
    let mut sb = Mb::new(
        s,
        MethodKind::Static,
        acc(&[PUB, STATIC, AccessFlags::VARARGS]),
        JType::VOID,
    );
    sb.param(&mut w, JType::INT.array_of(), "xs");
    c.members.push(sb.done());
    let p = w.m(CLS, "p", "()V");
    c.members
        .push(Mb::new(p, MethodKind::Instance, PRIV, JType::VOID).done());
    let u = UnitAst {
        top: c.id,
        classes: vec![c],
        kotlin: None,
    };
    let t = w.print(&u).text;
    assert!(t.contains("public interface T {\n    int K = 1;\n\n    void a();\n\n    default void d() {\n    }\n\n    static void s(int... xs) {\n    }\n\n    private void p() {\n    }\n}"), "{t}");
}

#[test]
fn calls_and_fields_qualify_only_outside_the_class() {
    let mut w = World::new();
    let mut c = w.class(CLS, PUB);
    let t_ty = w.j(CLS);
    let s = w.f(CLS, "S", "I");
    c.members.push(field(s, STATIC, JType::INT, None));
    let later = w.f(CLS, "LATER", "I");
    // A field initialiser reading a static field: qualified (forward references).
    let init = w.sfield(CLS, "LATER", "I");
    let first = w.f(CLS, "FIRST", "I");
    c.members.push(field(first, STATIC, JType::INT, Some(init)));
    c.members
        .push(field(later, STATIC, JType::INT, Some(int(2))));
    let m = w.m(CLS, "m", "()I");
    let mut mb = Mb::new(m, MethodKind::Instance, PUB, JType::INT);
    let own_static = w.call(InvokeKind::Static, None, CLS, "m2", "()I", vec![]);
    let other_static = w.call(
        InvokeKind::Static,
        None,
        "Ljava/lang/Math;",
        "abs",
        "(I)I",
        vec![int(1)],
    );
    let own_virtual = w.call(
        InvokeKind::Virtual,
        Some(this(&t_ty)),
        CLS,
        "m",
        "()I",
        vec![],
    );
    let s_read = w.sfield(CLS, "S", "I");
    let mut generic_call = w.call(InvokeKind::Static, None, CLS, "g", "()I", vec![]);
    if let ExprKind::Call { type_args, .. } = &mut generic_call.kind {
        type_args.push(w.j("Ljava/lang/String;"));
    }
    let sum = [own_static, other_static, own_virtual, s_read, generic_call]
        .into_iter()
        .reduce(|a, e| b(JBinOp::Add, a, e))
        .unwrap();
    mb.push(ret(sum));
    c.members.push(mb.done());
    let u = UnitAst {
        top: c.id,
        classes: vec![c],
        kotlin: None,
    };
    let t = w.print(&u).text;
    assert!(t.contains("static int FIRST = T.LATER;"), "{t}");
    assert!(
        t.contains("return m2() + Math.abs(1) + m() + S + T.<String>g();"),
        "{t}"
    );
}

#[test]
fn constructors_inner_creation_and_qualified_super() {
    let mut w = World::new();
    let outer = "Lcom/t/T;";
    let inner = "Lcom/t/T$In;";
    let sub = "Lcom/t/T$Sub;";
    w.nest(inner, outer, "In");
    w.nest(sub, outer, "Sub");
    let outer_t = w.j(outer);
    let inner_t = w.j(inner);
    let mut c = w.class(outer, PUB);
    let mut sc = w.class(sub, STATIC);
    sc.superclass = Some(inner_t.clone());
    let ctor = w.m(sub, "<init>", "(Lcom/t/T;)V");
    let in_ctor = w.m(inner, "<init>", "(Lcom/t/T;)V");
    let mut mb = Mb::new(
        ctor,
        MethodKind::Constructor,
        AccessFlags::NONE,
        JType::VOID,
    );
    let o = mb.param(&mut w, outer_t.clone(), "o");
    mb.push(Stmt::CtorCall {
        kind: CtorKind::Super,
        outer: Some(local(o, &outer_t)),
        ctor: Some(in_ctor),
        args: vec![],
        implicit: false,
    });
    sc.members.push(mb.done());
    let m = w.m(outer, "make", "()Ljava/lang/Object;");
    let mut mb = Mb::new(m, MethodKind::Instance, PUB, w.j("Ljava/lang/Object;"));
    let creation = Expr::synth(
        ExprKind::New {
            outer: Some(Box::new(this(&outer_t))),
            ty: inner_t.clone(),
            ctor: Some(in_ctor),
            args: vec![],
            body: None,
        },
        inner_t.clone(),
    );
    mb.push(ret(creation));
    c.members.push(mb.done());
    c.members.push(MemberAst::Class(sc.id));
    let u = UnitAst {
        top: c.id,
        classes: vec![c, sc],
        kotlin: None,
    };
    let t = w.print(&u).text;
    assert!(t.contains("return this.new In();"), "{t}");
    assert!(
        t.contains("Sub(T o) {\n            o.super();\n        }"),
        "{t}"
    );
}

#[test]
fn diamond_for_wildcard_arguments_and_method_refs() {
    let mut w = World::new();
    let al = w.t("Ljava/util/ArrayList;");
    let number = w.j("Ljava/lang/Number;");
    let got = expr_text(&mut w, |w, _| {
        let mut e = w.new_obj("Ljava/util/ArrayList;", "()V", vec![]);
        if let ExprKind::New { ty, .. } = &mut e.kind {
            *ty = JType::generic(al, vec![JTypeArg::Extends(number.clone())]);
        }
        e
    });
    assert_eq!(got, "new ArrayList<>()");
    let string = w.j("Ljava/lang/String;");
    let got = expr_text(&mut w, |w, _| {
        let iface = w.t("Lcom/t/I;");
        let m = w.m("Lcom/t/I;", "d", "()V");
        let _ = string;
        Expr::synth(
            ExprKind::MethodRef {
                qualifier: JRefQualifier::IfaceSuper(iface),
                method: Some(m),
                type_args: vec![],
            },
            JType::Null,
        )
    });
    assert_eq!(got, "I.super::d");
}

#[test]
fn raw_nodes_print_something_javac_rejects() {
    let mut w = World::new();
    let site = dexrs_ir::CallSiteId {
        dex: dexrs_model::DexId(0),
        index: dexrs_model::CallSiteIdx(3),
    };
    let got = expr_text(&mut w, |_, _| {
        Expr::synth(
            ExprKind::CallSite {
                site,
                args: vec![int(1)],
            },
            JType::INT,
        )
    });
    assert_eq!(got, "/* invoke-custom call_site@3 in dex#0 */ dexrs$raw(1)");
    let t = text_of(&mut w, |_, mb| {
        mb.push(Stmt::Monitor {
            enter: true,
            obj: null(),
        });
        mb.push(ret(int(0)));
    });
    assert!(t.contains("/* monitor-enter */ dexrs$raw(null);"), "{t}");
}

#[test]
fn captured_locals_print_with_the_enclosing_name() {
    let mut w = World::new();
    let anon = "Lcom/t/T$1;";
    w.local_class(anon, CLS, "1", ClassNesting::Anonymous);
    let runnable = w.j("Ljava/lang/Runnable;");
    let mut ac = w.class(anon, AccessFlags::NONE);
    ac.interfaces = vec![runnable.clone()];
    let run = w.m(anon, "run", "()V");
    let mut rb = Mb::new(run, MethodKind::Instance, PUB, JType::VOID);
    let cap =
        rb.m.body
            .add_local(LocalDecl {
                name_hint: None,
                ty: JType::INT,
                values: vec![],
                is_final: false,
                role: LocalRole::Captured(LocalId(0)),
                origin: None,
                kotlin: None,
            })
            .unwrap();
    // A local of the anonymous method hinted like the captured one gets another name.
    let own = rb.var(&mut w, JType::INT, Some("value"));
    rb.push(decl(own, Some(local(cap, &JType::INT))));
    ac.members.push(rb.done());
    let ac_id = ac.id;
    let mut u = unit_with(&mut w, |w, mb| {
        let v = mb.var(w, JType::INT, Some("value"));
        let r = mb.var(w, runnable.clone(), Some("r"));
        mb.push(decl(v, Some(int(1))));
        let creation = Expr::synth(
            ExprKind::New {
                outer: None,
                ty: runnable.clone(),
                ctor: None,
                args: vec![],
                body: Some(ac_id),
            },
            runnable.clone(),
        );
        mb.push(decl(r, Some(creation)));
        mb.push(ret(local(v, &JType::INT)));
    });
    u.classes.push(ac);
    let t = w.print(&u).text;
    assert!(
        t.contains("Runnable r = new Runnable() {\n            public void run() {\n                int value2 = value;\n            }\n        };"),
        "{t}"
    );
}

#[test]
fn every_span_nests_and_covers_its_text() {
    let mut w = World::new();
    let mut units = common::units::all(&mut w);
    units.push(("Broken", common::units::broken(&mut w).unit));
    for (name, u) in &units {
        let out = w.print(u);
        let utf16: Vec<u16> = out.text.encode_utf16().collect();
        let spans = &out.source_map.spans;
        for (i, a) in spans.iter().enumerate() {
            assert!(
                a.start <= a.end && (a.end as usize) <= utf16.len(),
                "{name}: {a:?}"
            );
            let text = String::from_utf16_lossy(&utf16[a.start as usize..a.end as usize]);
            assert!(
                !text.starts_with(char::is_whitespace),
                "{name}: {a:?} {text:?}"
            );
            assert!(
                !text.ends_with(char::is_whitespace),
                "{name}: {a:?} {text:?}"
            );
            for x in &spans[i + 1..] {
                let disjoint = x.start >= a.end || x.end <= a.start;
                let nested = (a.start <= x.start && x.end <= a.end)
                    || (x.start <= a.start && a.end <= x.end);
                assert!(disjoint || nested, "{name}: {a:?} and {x:?} overlap");
            }
            if matches!(a.id, SpanId::Method(_)) {
                assert!(
                    text.ends_with('}') || text.ends_with(';'),
                    "{name}: {text:?}"
                );
            }
        }
        assert_eq!(
            SourceMap::parse(&out.source_map.to_text()).unwrap(),
            out.source_map
        );
    }
}

#[test]
fn expression_spans_carry_provenance() {
    let mut w = World::new();
    let m = w.m(CLS, "m", "()I");
    let u = unit_with(&mut w, |_, mb| {
        let e = at(b(JBinOp::Add, at(int(1), m, 2), int(2)), m, 4);
        mb.push(ret(e));
    });
    let out = w.print(&u);
    let spans: Vec<_> = out
        .source_map
        .spans
        .iter()
        .filter_map(|s| match s.id {
            SpanId::Expr(p) => Some((p.at, &out.text[s.start as usize..s.end as usize])),
            _ => None,
        })
        .collect();
    assert_eq!(spans, vec![(CodeUnit(4), "1 + 2"), (CodeUnit(2), "1")]);
}

#[test]
fn deep_nesting_prints_a_marker_and_fails_verify() {
    // On a 2 MiB thread, as rayon workers and test threads have.
    std::thread::Builder::new()
        .stack_size(2 << 20)
        .spawn(|| {
            let mut w = World::new();
            let u = unit_with(&mut w, |_, mb| {
                let mut e = int(1);
                for _ in 0..(MAX_DEPTH * 3) {
                    e = un(JUnOp::Neg, e, JType::INT);
                }
                mb.push(ret(e));
            });
            let out = w.print(&u);
            assert!(out.text.contains("dexrs$tooDeep"));
            let MemberAst::Method(m) = &u.classes[0].members[0] else {
                panic!()
            };
            let err = verify(&m.body, MethodKind::Static).unwrap_err();
            assert_eq!(err.kind, BodyErrorKind::TooDeep);
            drop(u);
        })
        .unwrap()
        .join()
        .unwrap();
}

#[test]
fn deeply_nested_labels_print_a_marker() {
    std::thread::Builder::new()
        .stack_size(2 << 20)
        .spawn(|| {
            let mut w = World::new();
            let u = unit_with(&mut w, |_, mb| {
                let mut s = Stmt::Nested(vec![]);
                for k in 0..(MAX_DEPTH * 3) {
                    s = Stmt::Labeled {
                        label: LabelId(u32::try_from(k).unwrap()),
                        stmt: Box::new(s),
                    };
                }
                mb.push(s);
                mb.push(ret(int(0)));
            });
            let out = w.print(&u);
            assert!(out.text.contains("nesting too deep"));
        })
        .unwrap()
        .join()
        .unwrap();
}

#[test]
fn hidden_classes_and_members_are_not_printed() {
    let mut w = World::new();
    let nested = "Lcom/t/T$N;";
    w.nest(nested, CLS, "N");
    let mut nc = w.class(nested, STATIC);
    nc.hidden = Some(HiddenReason::new(HideKind::Pass("test")));
    let mut c = w.class(CLS, PUB);
    let f = w.f(CLS, "gone", "I");
    let mut fa = dexrs_ast::FieldAst::new(f, STATIC, JType::INT);
    fa.hidden = Some(HiddenReason::new(HideKind::AssertionsDisabled));
    c.members.push(MemberAst::Field(fa));
    c.members.push(MemberAst::Class(nc.id));
    let u = UnitAst {
        top: c.id,
        classes: vec![c, nc],
        kotlin: None,
    };
    let t = w.print(&u).text;
    assert_eq!(t, "package com.t;\n\npublic class T {\n}\n");
}

#[test]
fn unused_expressions_become_declarations() {
    let mut w = World::new();
    let t = text_of(&mut w, |w, mb| {
        let f = w.sfield("Ljava/lang/System;", "out", "Ljava/io/PrintStream;");
        mb.push(expr(f));
        mb.push(expr(b(JBinOp::Add, int(1), int(2))));
        mb.push(ret(int(0)));
    });
    assert!(t.contains("PrintStream unused = System.out;"), "{t}");
    assert!(t.contains("int unused2 = 1 + 2;"), "{t}");
}

#[test]
fn hostile_names_cannot_break_the_text() {
    let mut w = World::new();
    let bad = w.m(CLS, "a*/b\nc\\u000a", "()I");
    let mut c = w.class(CLS, PUB);
    let mut mb = Mb::new(bad, MethodKind::Static, STATIC, JType::INT);
    mb.push(ret(int(0)));
    c.members.push(mb.done());
    let u = UnitAst {
        top: c.id,
        classes: vec![c],
        kotlin: None,
    };
    let t = w.print(&u).text;
    assert!(t.contains("static int a*_b_c_u000a() {"), "{t}");
}

#[test]
fn malformed_trees_print_without_panicking() {
    // Ids foreign to the symbol table, missing classes, self-nesting classes, captures
    // without an enclosing method: all print something, none panics.
    let mut w = World::new();
    let ghost_class = dexrs_model::ClassId(999);
    let ghost_method = dexrs_model::MethodId(9999);
    let ghost_type = dexrs_model::TypeId(9999);
    let ghost_field = dexrs_model::FieldId(9999);
    let selfish = "Lcom/t/T$Self;";
    w.aliases.set_class(
        w.sym.lookup_type("Ljava/util/Map;").unwrap(),
        ClassAlias::member(
            "java.util",
            w.sym.lookup_type("Ljava/util/Map;").unwrap(),
            "Map",
        ),
    );
    let mut sc = w.class(selfish, STATIC);
    let sc_id = sc.id;
    let mut u = unit_with(&mut w, |w, mb| {
        let map = w.j("Ljava/util/Map;");
        let v = mb.var(w, map, None);
        let cap =
            mb.m.body
                .add_local(LocalDecl {
                    name_hint: Some(dexrs_ast::NameHint::Dex(dexrs_model::StringId(9999))),
                    ty: JType::class(ghost_type),
                    values: vec![],
                    is_final: false,
                    role: LocalRole::Captured(LocalId(77)),
                    origin: None,
                    kotlin: None,
                })
                .unwrap();
        mb.push(decl(v, Some(local(cap, &JType::INT))));
        mb.push(expr(Expr::synth(
            ExprKind::Call {
                recv: None,
                target: InvokeTarget::Method(ghost_method),
                kind: InvokeKind::Static,
                type_args: vec![],
                args: vec![local(LocalId(4242), &JType::INT)],
            },
            JType::VOID,
        )));
        mb.push(expr(Expr::synth(
            ExprKind::New {
                outer: None,
                ty: JType::class(ghost_type),
                ctor: None,
                args: vec![],
                body: Some(ghost_class),
            },
            JType::Null,
        )));
        mb.push(expr(assign(
            Expr::synth(
                ExprKind::Field {
                    obj: None,
                    field: ghost_field,
                },
                JType::INT,
            ),
            int(1),
        )));
        mb.push(Stmt::LocalClass(sc_id));
        mb.push(ret(int(0)));
    });
    // A class whose body creates itself as an anonymous class.
    let m = w.m(selfish, "x", "()V");
    let mut mb = Mb::new(m, MethodKind::Instance, PUB, JType::VOID);
    mb.push(expr(Expr::synth(
        ExprKind::New {
            outer: None,
            ty: JType::Null,
            ctor: None,
            args: vec![],
            body: Some(sc_id),
        },
        JType::Null,
    )));
    sc.members.push(mb.done());
    sc.members.push(MemberAst::Class(sc_id));
    u.classes[0].members.push(MemberAst::Class(sc_id));
    u.classes.push(sc);
    let out = w.print(&u);
    assert!(
        out.text.contains("class printed inside itself"),
        "{}",
        out.text
    );
    // A unit whose top class is missing prints just its header.
    let empty = UnitAst {
        top: ghost_class,
        classes: vec![],
        kotlin: None,
    };
    let out = w.print(&empty);
    assert_eq!(out.text, "");
    assert_eq!(out.path, "Unit.java");
}

// ---- nesting limits ---------------------------------------------------------------------

/// Runs `f` on a 2 MiB thread, the stack of test threads and rayon workers.
fn on_small_stack(f: impl FnOnce() + Send + 'static) {
    std::thread::Builder::new()
        .stack_size(2 << 20)
        .spawn(f)
        .unwrap()
        .join()
        .unwrap();
}

/// The statement kinds that nest, with the levels one wrapping adds.
const KINDS: [(&str, usize); 12] = [
    ("if", 1),
    ("else-if", 1),
    ("while", 1),
    ("do", 1),
    ("for", 1),
    ("for-each", 1),
    ("switch", 1),
    ("try", 1),
    ("synchronized", 1),
    ("labeled", 2),
    ("nested", 1),
    ("lambda", 3),
];

/// A unit `com.t.T` with `static void m(boolean p, Object o, int i, Object[] arr)` whose
/// body nests `x();` inside statements of `kind` so that the deepest expression is exactly
/// `depth` levels down (the call statement and its call take two).
fn deep_unit(w: &mut World, kind: &str, levels: usize, depth: usize) -> UnitAst {
    let mut c = w.class(CLS, PUB);
    let m = w.m(CLS, "m", "(ZLjava/lang/Object;I[Ljava/lang/Object;)V");
    let mut mb = Mb::new(m, MethodKind::Static, STATIC, JType::VOID);
    let object = w.j("Ljava/lang/Object;");
    let p = mb.param(w, JType::BOOLEAN, "p");
    let o = mb.param(w, object.clone(), "o");
    let i = mb.param(w, JType::INT, "i");
    let arr = mb.param(w, object.clone().array_of(), "arr");
    let x = w.call(InvokeKind::Static, None, CLS, "x", "()V", vec![]);
    let mut s = vec![expr(x)];
    let wraps = (depth - 2) / levels;
    for _ in 0..(depth - 2) % levels {
        s = vec![Stmt::Nested(s)];
    }
    for k in 0..wraps {
        let cond = local(p, &JType::BOOLEAN);
        s = vec![match kind {
            "if" => Stmt::If {
                cond,
                then: s,
                else_: vec![],
            },
            "else-if" => Stmt::If {
                cond,
                then: vec![],
                else_: s,
            },
            "while" => Stmt::While {
                cond,
                body: s,
                label: None,
            },
            "do" => Stmt::DoWhile {
                body: s,
                cond,
                label: None,
            },
            "for" => Stmt::For {
                init: vec![],
                cond: Some(cond),
                update: vec![],
                body: s,
                label: None,
            },
            "for-each" => {
                let var = mb.var(w, object.clone(), Some("e"));
                Stmt::ForEach {
                    var,
                    iter: local(arr, &object.clone().array_of()),
                    body: s,
                    label: None,
                }
            }
            "switch" => Stmt::Switch {
                subject: local(i, &JType::INT),
                cases: vec![Case {
                    labels: vec![CaseLabel::Lit(Literal::Int(1))],
                    is_default: false,
                    body: s,
                }],
            },
            "try" => Stmt::Try {
                resources: vec![],
                body: s,
                catches: vec![],
                finally: Some(vec![]),
            },
            "synchronized" => Stmt::Synchronized {
                lock: local(o, &object),
                body: s,
            },
            "labeled" => Stmt::Labeled {
                label: LabelId(u32::try_from(k).unwrap()),
                stmt: Box::new(Stmt::Nested(s)),
            },
            "nested" => Stmt::Nested(s),
            "lambda" => {
                let runnable = w.j("Ljava/lang/Runnable;");
                let lambda = Expr::synth(
                    ExprKind::Lambda {
                        params: vec![],
                        typed_params: false,
                        body: LambdaBody::Block(s),
                        origin: dexrs_ast::LambdaOrigin::Impl(dexrs_model::MethodId(0)),
                    },
                    runnable,
                );
                expr(w.call(
                    InvokeKind::Static,
                    None,
                    CLS,
                    "run",
                    "(Ljava/lang/Runnable;)V",
                    vec![lambda],
                ))
            }
            _ => unreachable!(),
        }];
    }
    mb.m.body.stmts = s;
    c.members.push(mb.done());
    UnitAst {
        top: c.id,
        classes: vec![c],
        kotlin: None,
    }
}

fn method_of(u: &UnitAst, class: usize, member: usize) -> &dexrs_ast::MethodAst {
    match &u.classes[class].members[member] {
        MemberAst::Method(m) => m,
        _ => panic!("not a method"),
    }
}

#[test]
fn every_statement_kind_nests_to_max_depth_on_a_small_stack() {
    // verify and the printer agree at the boundary for every kind of nesting, and neither
    // exhausts a 2 MiB stack in a debug build.
    on_small_stack(|| {
        for (kind, levels) in KINDS {
            for extra in [0, 1] {
                let mut w = World::new();
                let u = deep_unit(&mut w, kind, levels, MAX_DEPTH + extra);
                let m = method_of(&u, 0, 0);
                let verified = verify(&m.body, MethodKind::Static).map_err(|e| e.kind);
                let out = w.print(&u);
                let marked = out.text.contains("dexrs$tooDeep");
                if extra == 0 {
                    assert_eq!(verified, Ok(()), "{kind}");
                    assert!(!marked, "{kind}: {}", out.text);
                    assert!(out.text.contains("x();"), "{kind}");
                    assert!(out.too_deep.is_empty(), "{kind}");
                } else {
                    assert_eq!(verified, Err(BodyErrorKind::TooDeep), "{kind}");
                    assert!(marked, "{kind}");
                    assert_eq!(out.too_deep, vec![MemberKey::Method(m.id)], "{kind}");
                }
            }
        }
    });
}

/// `n + 1` classes `T`, `T$a`, `T$a$a`, ..., each the only member of the previous one.
fn chain(w: &mut World, n: usize, how: &str) -> UnitAst {
    let mut descs = vec![CLS.to_owned()];
    for k in 1..=n {
        descs.push(format!("Lcom/t/T{};", "$a".repeat(k)));
    }
    let mut classes = Vec::new();
    for (k, d) in descs.iter().enumerate() {
        if k > 0 {
            let nesting = match how {
                "member" => ClassNesting::Member,
                "local" => ClassNesting::Local,
                _ => ClassNesting::Anonymous,
            };
            w.local_class(d, &descs[k - 1], &format!("A{k}"), nesting);
        }
        let access = if how == "member" && k > 0 {
            STATIC
        } else {
            AccessFlags::NONE
        };
        classes.push(w.class(d, access));
    }
    let object = w.j("Ljava/lang/Object;");
    for k in 0..n {
        let next = classes[k + 1].id;
        if how == "member" {
            classes[k].members.push(MemberAst::Class(next));
            continue;
        }
        let m = w.m(&descs[k], "m", "()V");
        let mut mb = Mb::new(m, MethodKind::Instance, PUB, JType::VOID);
        mb.push(if how == "local" {
            Stmt::LocalClass(next)
        } else {
            expr(Expr::synth(
                ExprKind::New {
                    outer: None,
                    ty: object.clone(),
                    ctor: None,
                    args: vec![],
                    body: Some(next),
                },
                object.clone(),
            ))
        });
        classes[k].members.push(mb.done());
    }
    UnitAst {
        top: classes[0].id,
        classes,
        kotlin: None,
    }
}

#[test]
fn chains_of_nested_classes_stop_at_the_class_limit() {
    // A hostile chain of InnerClass annotations nests thousands of classes: the printer
    // stops at 64, with a marker javac rejects, and its output stays small.
    on_small_stack(|| {
        for how in ["member", "local", "anonymous"] {
            let mut w = World::new();
            let u = chain(&mut w, 3000, how);
            let out = w.print(&u);
            assert!(
                out.text.contains("/* dex-rs: class nesting too deep */"),
                "{how}"
            );
            assert!(out.text.contains("dexrs$tooDeep();"), "{how}");
            // The top class and 63 nested ones print, then the marker (which an anonymous
            // class's creation precedes).
            let printed = if how == "anonymous" {
                out.text.matches("new Object() {").count() - 1
            } else {
                out.text.matches("class A").count()
            };
            assert_eq!(printed, 63, "{how}");
            assert_eq!(out.text.matches("class nesting too deep").count(), 1);
            assert!(out.text.len() < 200_000, "{how}: {} bytes", out.text.len());
            assert_eq!(
                out.too_deep,
                vec![MemberKey::Class(u.classes[64].id)],
                "{how}"
            );
        }
    });
}

/// `com.t.T` whose static method `m` holds, `outer` levels down, an anonymous class whose
/// method `run` nests `x();` to depth `inner`.
fn anonymous_under_deep_code(w: &mut World, outer: usize, inner: usize) -> UnitAst {
    let anon = "Lcom/t/T$1;";
    w.local_class(anon, CLS, "1", ClassNesting::Anonymous);
    let mut ac = w.class(anon, AccessFlags::NONE);
    let deep = deep_unit(w, "if", 1, inner);
    let mut run = method_of(&deep, 0, 0).clone();
    run.id = w.m(anon, "run", "(ZLjava/lang/Object;I[Ljava/lang/Object;)V");
    run.kind = MethodKind::Instance;
    run.access = PUB;
    ac.members.push(MemberAst::Method(run));
    let object = w.j("Ljava/lang/Object;");
    let creation = expr(Expr::synth(
        ExprKind::New {
            outer: None,
            ty: object.clone(),
            ctor: None,
            args: vec![],
            body: Some(ac.id),
        },
        object,
    ));
    let mut c = w.class(CLS, PUB);
    let m = w.m(CLS, "m", "(Z)V");
    let mut mb = Mb::new(m, MethodKind::Static, STATIC, JType::VOID);
    let p = mb.param(w, JType::BOOLEAN, "p");
    // The creation statement and the `new` take two levels.
    let mut s = vec![creation];
    for _ in 0..(outer - 2) {
        s = vec![Stmt::If {
            cond: local(p, &JType::BOOLEAN),
            then: s,
            else_: vec![],
        }];
    }
    mb.m.body.stmts = s;
    c.members.push(mb.done());
    UnitAst {
        top: c.id,
        classes: vec![c, ac],
        kotlin: None,
    }
}

#[test]
fn class_bodies_get_their_own_budget_and_deep_placement_is_reported() {
    on_small_stack(|| {
        // 90 levels down to the anonymous class, 2 for the class, 200 in its method: each
        // body is within MAX_DEPTH, and the cumulative nesting within the printer's stack
        // limit, so nothing is marked although it is deeper than MAX_DEPTH in all.
        let mut w = World::new();
        let u = anonymous_under_deep_code(&mut w, 90, MAX_DEPTH);
        for (class, kind) in [(0, MethodKind::Static), (1, MethodKind::Instance)] {
            assert_eq!(verify(&method_of(&u, class, 0).body, kind), Ok(()));
        }
        let out = w.print(&u);
        assert!(!out.text.contains("dexrs$tooDeep"), "{}", out.text);
        assert!(out.text.contains("x();"));
        assert!(out.too_deep.is_empty());
        // 150 + 2 + 190: both bodies verify, but together they nest past the printer's
        // stack limit. The marker javac rejects is printed and the inner method reported.
        let mut w = World::new();
        let u = anonymous_under_deep_code(&mut w, 150, 190);
        for (class, kind) in [(0, MethodKind::Static), (1, MethodKind::Instance)] {
            assert_eq!(verify(&method_of(&u, class, 0).body, kind), Ok(()));
        }
        let out = w.print(&u);
        assert!(out.text.contains("dexrs$tooDeep();"));
        assert_eq!(
            out.too_deep,
            vec![MemberKey::Method(method_of(&u, 1, 0).id)]
        );
    });
}

#[test]
fn types_print_on_their_own_budget() {
    on_small_stack(|| {
        // A cast at the deepest level a body allows keeps its type.
        let mut w = World::new();
        let u = unit_with(&mut w, |w, mb| {
            let object = w.j("Ljava/lang/Object;");
            let strings = w.j("[Ljava/lang/String;");
            let o = mb.param(w, object.clone(), "o");
            let mut s = vec![Stmt::Return(Some(cast(strings, local(o, &object))))];
            for _ in 0..(MAX_DEPTH - 3) {
                s = vec![Stmt::Nested(s)];
            }
            mb.m.body.stmts = s;
            mb.m.ret = w.j("[Ljava/lang/String;");
        });
        assert_eq!(
            verify(&method_of(&u, 0, 0).body, MethodKind::Static),
            Ok(())
        );
        let out = w.print(&u);
        assert!(out.text.contains("return (String[]) o;"), "{}", out.text);
        assert!(out.too_deep.is_empty());

        // A type nested MAX_TYPE_DEPTH levels prints; one more level fails verify and
        // prints a type javac cannot resolve.
        for extra in [0, 1] {
            let mut w = World::new();
            let list = w.t("Ljava/util/List;");
            let mut ty = w.j("Ljava/lang/Integer;");
            for _ in 1..(MAX_TYPE_DEPTH + extra) {
                ty = JType::generic(list, vec![JTypeArg::Type(ty)]);
            }
            let u = unit_with(&mut w, |w, mb| {
                let l = mb.var(w, ty.clone(), Some("deep"));
                mb.push(decl(l, Some(null())));
                mb.push(ret(int(0)));
            });
            let m = method_of(&u, 0, 0);
            let out = w.print(&u);
            if extra == 0 {
                assert_eq!(verify(&m.body, MethodKind::Static), Ok(()));
                assert!(!out.text.contains("TooDeep"));
                assert!(out.text.contains("<Integer>>"), "{}", out.text);
                assert!(out.text.contains(">> deep = null;"), "{}", out.text);
                assert_eq!(out.text.matches("List<").count(), MAX_TYPE_DEPTH - 1);
            } else {
                assert_eq!(
                    verify(&m.body, MethodKind::Static).unwrap_err().kind,
                    BodyErrorKind::TypeTooDeep
                );
                assert!(
                    out.text
                        .contains("/* dex-rs: type nesting too deep */ dexrs$TooDeep")
                );
                assert_eq!(out.too_deep, vec![MemberKey::Method(m.id)]);
            }
        }
        // An array type is one level, however many dimensions.
        let mut w = World::new();
        let u = unit_with(&mut w, |w, mb| {
            let mut t = JType::INT;
            for _ in 0..255 {
                t = t.array_of();
            }
            let l = mb.var(w, t, Some("a"));
            mb.push(decl(l, Some(null())));
            mb.push(ret(int(0)));
        });
        let out = w.print(&u);
        assert!(
            out.text
                .contains(&format!("int{} a = null;", "[]".repeat(255)))
        );
    });
}

// ---- names --------------------------------------------------------------------------------

#[test]
fn member_types_named_in_a_class_header_print_qualified() {
    // The header of a class is outside its body: its own member types are not in scope
    // there (JLS §6.3), those of the enclosing classes are.
    let mut w = World::new();
    let holder = "Lcom/t/T$Holder;";
    let g = "Lcom/t/T$G;";
    let g_inner = "Lcom/t/T$G$Inner;";
    let sub = "Lcom/t/T$Sub;";
    w.nest(holder, CLS, "Holder");
    w.nest(g, CLS, "G");
    w.nest(g_inner, g, "Inner");
    w.nest(sub, CLS, "Sub");
    let mut c = w.class(CLS, PUB);
    let holder_t = w.j(holder);
    let al = w.t("Ljava/util/ArrayList;");
    c.superclass = Some(JType::generic(al, vec![JTypeArg::Type(holder_t.clone())]));
    let hc = w.class(holder, STATIC);
    let mut gc = w.class(g, STATIC);
    let gic = w.class(g_inner, STATIC);
    gc.type_params = vec![dexrs_ast::JTypeParam {
        name: "X".into(),
        bounds: vec![w.j(g_inner)],
    }];
    gc.members.push(MemberAst::Class(gic.id));
    // A member class extending its sibling prints it by simple name.
    let mut sc = w.class(sub, STATIC);
    sc.superclass = Some(holder_t.clone());
    let f = w.f(CLS, "h", holder);
    c.members.push(field(f, AccessFlags::NONE, holder_t, None));
    for k in [&hc, &gc, &sc] {
        c.members.push(MemberAst::Class(k.id));
    }
    let u = UnitAst {
        top: c.id,
        classes: vec![c, hc, gc, gic, sc],
        kotlin: None,
    };
    let t = w.print(&u).text;
    assert!(
        t.contains("public class T extends ArrayList<T.Holder> {"),
        "{t}"
    );
    assert!(t.contains("    Holder h;"), "{t}");
    assert!(t.contains("static class G<X extends G.Inner> {"), "{t}");
    assert!(t.contains("static class Sub extends Holder {"), "{t}");
}

#[test]
fn fields_obscure_class_names_in_expressions() {
    // R8 names member classes and fields alike: `b$a` is the member class `a` of `b`, which
    // also declares a field `a`. In an expression `a` and `b.a` both mean the field
    // (JLS §6.5.2); a cast names the class.
    let mut w = World::new();
    let b = "Lcom/t/b;";
    let a = "Lcom/t/b$a;";
    let q = "Lcom/t/b$q;";
    let z = "Lcom/t/b$Z;";
    let loc = "Lcom/t/b$1c;";
    w.nest(a, b, "a");
    w.nest(q, b, "q");
    w.nest(z, b, "Z");
    w.local_class(loc, b, "c", ClassNesting::Local);
    let string = w.j("Ljava/lang/String;");
    let mut bc = w.class(b, PUB);
    let fa = w.f(b, "a", "Ljava/lang/String;");
    let fc = w.f(b, "c", "Ljava/lang/String;");
    bc.members
        .push(field(fa, AccessFlags::NONE, string.clone(), None));
    bc.members
        .push(field(fc, AccessFlags::NONE, string.clone(), None));
    let ac = w.class(a, STATIC);
    let qc = w.class(q, STATIC);
    let lc = w.class(loc, AccessFlags::NONE);
    // In Z, which declares a field q, `q` alone is the field but `b.q` is the class.
    let mut zc = w.class(z, STATIC);
    let fq = w.f(z, "q", "Ljava/lang/String;");
    zc.members
        .push(field(fq, AccessFlags::NONE, string.clone(), None));
    let zm = w.m(z, "zq", "()I");
    let mut mb = Mb::new(zm, MethodKind::Instance, AccessFlags::NONE, JType::INT);
    let call_q = w.call(InvokeKind::Static, None, q, "m", "()I", vec![]);
    mb.push(ret(call_q));
    zc.members.push(mb.done());
    for k in [&ac, &qc, &zc] {
        bc.members.push(MemberAst::Class(k.id));
    }
    let m = w.m(b, "use", "()I");
    let mut mb = Mb::new(m, MethodKind::Instance, AccessFlags::NONE, JType::INT);
    let call_a = w.call(InvokeKind::Static, None, a, "m", "()I", vec![]);
    let field_a = w.sfield(a, "f", "I");
    let call_q2 = w.call(InvokeKind::Static, None, q, "m", "()I", vec![]);
    mb.push(Stmt::LocalClass(lc.id));
    let call_c = w.call(InvokeKind::Static, None, loc, "m", "()I", vec![]);
    let supplier = w.j("Ljava/util/function/IntSupplier;");
    let am = w.m(a, "g", "()I");
    let a_ty = w.j(a);
    let r = mb.var(&mut w, supplier.clone(), Some("r"));
    mb.push(decl(
        r,
        Some(Expr::synth(
            ExprKind::MethodRef {
                qualifier: JRefQualifier::Type(a_ty.clone()),
                method: Some(am),
                type_args: vec![],
            },
            supplier,
        )),
    ));
    // `a::new` names a type, which no field obscures (JLS §15.13).
    let a_ctor = w.m(a, "<init>", "()V");
    let make = w.j("Ljava/util/function/Supplier;");
    let mk = mb.var(&mut w, make.clone(), Some("mk"));
    mb.push(decl(
        mk,
        Some(Expr::synth(
            ExprKind::MethodRef {
                qualifier: JRefQualifier::Type(a_ty),
                method: Some(a_ctor),
                type_args: vec![],
            },
            make,
        )),
    ));
    let sum = [call_a, field_a, call_q2, call_c]
        .into_iter()
        .reduce(|x, y| b_(JBinOp::Add, x, y))
        .unwrap();
    mb.push(ret(sum));
    bc.members.push(mb.done());
    let u = UnitAst {
        top: bc.id,
        classes: vec![bc, ac, qc, zc, lc],
        kotlin: None,
    };
    let out = w.print(&u);
    let t = &out.text;
    assert!(
        t.contains("return ((a) null).m() + ((a) null).f + q.m() + ((c) null).m();"),
        "{t}"
    );
    assert!(t.contains("return b.q.m();"), "{t}");
    // A method reference has no such form: the plan must rename, and the text says so.
    assert!(
        t.contains("/* dex-rs: class com.t.b.a is obscured by a field */ dexrs$obscured::g"),
        "{t}"
    );
    assert!(t.contains("Supplier mk = a::new;"), "{t}");
    assert_eq!(out.obscured, ["com.t.b.a"]);
}

fn b_(op: JBinOp, l: Expr, r: Expr) -> Expr {
    b(op, l, r)
}

#[test]
fn local_classes_shadow_member_types() {
    // A local class X in scope shadows the member type X (JLS §6.4.1): the member prints
    // qualified, or `new X()` would create the local class.
    let mut w = World::new();
    let x = "Lcom/t/T$X;";
    let lx = "Lcom/t/T$1X;";
    w.nest(x, CLS, "X");
    w.local_class(lx, CLS, "X", ClassNesting::Local);
    let mut c = w.class(CLS, PUB);
    let xc = w.class(x, STATIC);
    let lc = w.class(lx, AccessFlags::NONE);
    c.members.push(MemberAst::Class(xc.id));
    let m = w.m(CLS, "m", "()Ljava/lang/Object;");
    let object = w.j("Ljava/lang/Object;");
    let mut mb = Mb::new(m, MethodKind::Static, STATIC, object);
    mb.push(Stmt::LocalClass(lc.id));
    let new_x = w.new_obj(x, "()V", vec![]);
    mb.push(ret(new_x));
    c.members.push(mb.done());
    let u = UnitAst {
        top: c.id,
        classes: vec![c, xc, lc],
        kotlin: None,
    };
    let t = w.print(&u).text;
    assert!(t.contains("        class X {\n        }\n"), "{t}");
    assert!(t.contains("return new T.X();"), "{t}");
}

#[test]
fn qualified_super_calls_and_calls_named_yield() {
    let mut w = World::new();
    let inner = "Lcom/t/T$In;";
    w.nest(inner, CLS, "In");
    let t_ty = w.t(CLS);
    let this_t = w.j(CLS);
    let mut c = w.class(CLS, PUB);
    let mut ic = w.class(inner, AccessFlags::NONE);
    let s = w.m(inner, "s", "()Ljava/lang/String;");
    let string = w.j("Ljava/lang/String;");
    let object = w.j("Ljava/lang/Object;");
    let mut mb = Mb::new(s, MethodKind::Instance, AccessFlags::NONE, string);
    let sup = w.call(
        InvokeKind::Super,
        Some(Expr::synth(ExprKind::OuterSuper(t_ty), object)),
        "Ljava/lang/Object;",
        "toString",
        "()Ljava/lang/String;",
        vec![],
    );
    mb.push(ret(sup));
    ic.members.push(mb.done());
    c.members.push(MemberAst::Class(ic.id));
    // `yield(..)` alone does not call a method: keep the qualifier.
    let m = w.m(CLS, "go", "()V");
    let mut mb = Mb::new(m, MethodKind::Instance, AccessFlags::NONE, JType::VOID);
    let y1 = w.call(
        InvokeKind::Virtual,
        Some(this(&this_t)),
        CLS,
        "yield",
        "(I)V",
        vec![int(1)],
    );
    let y2 = w.call(
        InvokeKind::Static,
        None,
        CLS,
        "yield",
        "(J)V",
        vec![lit(Literal::Long(2), JType::LONG)],
    );
    let other = w.call(
        InvokeKind::Virtual,
        Some(this(&this_t)),
        CLS,
        "go",
        "()V",
        vec![],
    );
    mb.push(expr(y1));
    mb.push(expr(y2));
    mb.push(expr(other));
    c.members.push(mb.done());
    let u = UnitAst {
        top: c.id,
        classes: vec![c, ic],
        kotlin: None,
    };
    let t = w.print(&u).text;
    assert!(t.contains("return T.super.toString();"), "{t}");
    assert!(
        t.contains("this.yield(1);\n        T.yield(2L);\n        go();"),
        "{t}"
    );
}

#[test]
fn compound_assignments_in_initialisers_read_qualified() {
    // `x++` and `y += 2` read the field, so before its declaration they need `T.x` (JLS
    // §8.3.3); a plain assignment keeps the simple name a blank final needs (JLS §16).
    let mut w = World::new();
    let mut c = w.class(CLS, PUB);
    let clinit = w.m(CLS, "<clinit>", "()V");
    let mut mb = Mb::new(clinit, MethodKind::StaticInit, STATIC, JType::VOID);
    let x = w.sfield(CLS, "x", "I");
    let y = w.sfield(CLS, "y", "I");
    let z = w.sfield(CLS, "z", "I");
    let x2 = w.sfield(CLS, "x", "I");
    mb.push(expr(un(JUnOp::PostInc, x, JType::INT)));
    mb.push(expr(un(JUnOp::PreDec, x2, JType::INT)));
    mb.push(expr(compound(y, JBinOp::Add, int(2))));
    mb.push(expr(assign(z, int(3))));
    c.members.push(mb.done());
    for n in ["x", "y", "z"] {
        let f = w.f(CLS, n, "I");
        c.members.push(field(f, STATIC, JType::INT, None));
    }
    let u = UnitAst {
        top: c.id,
        classes: vec![c],
        kotlin: None,
    };
    let t = w.print(&u).text;
    assert!(
        t.contains(
            "static {\n        T.x++;\n        --T.x;\n        T.y += 2;\n        z = 3;\n    }"
        ),
        "{t}"
    );
}

#[test]
fn a_local_declared_in_sibling_scopes_keeps_one_name() {
    // Duplicated code declares one local in two sibling blocks. A local between them must
    // not take its name, or the second declaration would redeclare it.
    let mut w = World::new();
    let u = unit_with(&mut w, |w, mb| {
        let v = mb.var(w, JType::INT, Some("v"));
        let v2 = mb.var(w, JType::INT, Some("v"));
        mb.push(Stmt::Nested(vec![decl(v, Some(int(1)))]));
        mb.push(decl(v2, Some(int(2))));
        mb.push(Stmt::Nested(vec![
            decl(v, Some(int(3))),
            expr(compound(local(v2, &JType::INT), JBinOp::Add, var(0))),
        ]));
        mb.push(ret(local(v2, &JType::INT)));
    });
    assert_eq!(
        verify(&method_of(&u, 0, 0).body, MethodKind::Static),
        Ok(())
    );
    let t = w.print(&u).text;
    assert!(
        t.contains("{\n            int v = 1;\n        }\n        int v2 = 2;\n        {\n            int v = 3;\n            v2 += v;\n        }\n        return v2;"),
        "{t}"
    );
}

#[test]
fn printing_time_grows_linearly_with_the_unit() {
    // Each piece of code used to copy the unit-wide set of names locals avoid, which made
    // printing quadratic in the number of classes. Compare 8N classes with N: linear is 8
    // times slower, quadratic 64. The minimum of a few runs absorbs load on the machine.
    fn unit(w: &mut World, n: usize) -> UnitAst {
        let mut c = w.class(CLS, PUB);
        let mut classes = Vec::new();
        for k in 0..n {
            let d = format!("Lcom/t/T$C{k};");
            w.nest(&d, CLS, &format!("C{k}"));
            let mut k_c = w.class(&d, STATIC);
            let m = w.m(&d, "m", "()I");
            let mut mb = Mb::new(m, MethodKind::Instance, AccessFlags::NONE, JType::INT);
            let x = mb.var(w, JType::INT, Some("x"));
            mb.push(decl(x, Some(int(1))));
            mb.push(ret(local(x, &JType::INT)));
            k_c.members.push(mb.done());
            c.members.push(MemberAst::Class(k_c.id));
            classes.push(k_c);
        }
        classes.insert(0, c);
        UnitAst {
            top: classes[0].id,
            classes,
            kotlin: None,
        }
    }
    let time = |n: usize| {
        let mut w = World::new();
        let u = unit(&mut w, n);
        (0..5)
            .map(|_| {
                let t0 = std::time::Instant::now();
                let out = w.print(&u);
                let d = t0.elapsed();
                assert!(out.text.len() > n * 20);
                d
            })
            .min()
            .unwrap()
    };
    let (small, large) = (time(200), time(1600));
    let ratio = large.as_secs_f64() / small.as_secs_f64().max(1e-9);
    assert!(ratio < 24.0, "ratio {ratio:.1}: {small:?} -> {large:?}");
}

#[test]
fn compact_canonical_constructors_print_without_parameters() {
    // `Records$Range` of the java17 fixture: the compact constructor prints its modifiers,
    // the record's name and the body; the body reads the implicit parameters by the
    // components' names, though they have no hints (an untyped namer would say `i`, `i2`).
    let mut w = World::new();
    let compact = common::units::records(&mut w, true);
    let t = w.print(&compact).text;
    let expected = "    public record Range(int lo, int hi) {
        public Range {
            if (lo > hi) {
                throw new IllegalArgumentException(\"lo > hi: \" + lo + \" > \" + hi);
            }
        }

        public int length() {
            return this.hi - this.lo;
        }
    }
";
    assert!(t.contains(expected), "{t}");
    // The explicit canonical constructor names its parameters after the components too
    // (JLS §8.10.4.1).
    let explicit = common::units::records(&mut w, false);
    let t = w.print(&explicit).text;
    assert!(
        t.contains("        public Range(int lo, int hi) {\n"),
        "{t}"
    );
    assert!(
        t.contains("            this.lo = lo;\n            this.hi = hi;\n"),
        "{t}"
    );
    // Where the flag does not fit, the declaration prints with its parameter list: a
    // constructor that is not canonical, one with a throws clause, a class that is not a
    // record. `verify_method` rejects all three.
    let mut odd = compact.clone();
    let rc = odd.classes.get_mut(1).unwrap();
    let m = rc
        .members
        .iter_mut()
        .find_map(|m| match m {
            MemberAst::Method(m) if m.kind == MethodKind::Constructor => Some(m),
            _ => None,
        })
        .unwrap();
    let throwable = w.j("Ljava/lang/Exception;");
    m.throws.push(throwable);
    let t = w.print(&odd).text;
    assert!(
        t.contains("public Range(int lo, int hi) throws Exception {"),
        "{t}"
    );
    let rc = odd.classes.get(1).unwrap();
    let m = rc.methods().find(|m| m.compact).unwrap();
    assert_eq!(
        dexrs_ast::verify_method(rc, m).map_err(|e| e.kind),
        Err(BodyErrorKind::CompactNotCanonical)
    );
    let mut not_record = compact.clone();
    not_record.classes.get_mut(1).unwrap().kind = dexrs_ast::JClassKind::Class;
    let t = w.print(&not_record).text;
    assert!(t.contains("public Range(int i, int i2) {"), "{t}");
    let rc = compact.classes.get(1).unwrap();
    let m = rc.methods().find(|m| m.compact).unwrap();
    assert_eq!(dexrs_ast::verify_method(rc, m), Ok(()));
    // The components' printed names are their aliases.
    let lo_f = w.f("Lfx/java/java17/Records$Range;", "lo", "I");
    w.aliases.rename_field(lo_f, "low", "lo");
    let t = w.print(&compact).text;
    assert!(t.contains("record Range(int low, int hi)"), "{t}");
    assert!(t.contains("if (low > hi) {"), "{t}");
}

#[test]
fn supertypes_in_the_environment_hide_and_obscure() {
    // `T extends Base implements Iface`, the names recorded only for the type that
    // declares them: Base's member type `Entry` blocks importing another `Entry`, and
    // Iface's field `Util` obscures the class `com.other.Util` in an expression (JLS
    // §6.4.2), which then prints fully qualified.
    let mut w = World::new();
    let t_ty = w.t(CLS);
    let base = w.t("Lcom/t/Base;");
    let iface = w.t("Lcom/t/Iface;");
    let root = w.t("Lcom/t/Root;");
    w.env.add_supertypes(t_ty, &[base, iface]);
    w.env.add_supertypes(base, &[root]);
    // A cycle in the input's hierarchy.
    w.env.add_supertypes(root, &[t_ty]);
    w.env.add_member_type(root, "Entry");
    w.env.add_field_name(iface, "Util");
    let other_entry = w.j("Lcom/other/Entry;");
    let list = w.j("Ljava/util/List;");
    let t = text_of(&mut w, |w, mb| {
        for (k, ty) in [&other_entry, &list].into_iter().enumerate() {
            let v = mb.var(w, ty.clone(), Some(&format!("v{k}")));
            mb.push(decl(v, Some(null())));
        }
        let call = w.call(
            InvokeKind::Static,
            None,
            "Lcom/other/Util;",
            "m",
            "()I",
            vec![],
        );
        mb.push(ret(call));
    });
    assert!(t.contains("com.other.Entry v0"), "{t}");
    assert!(!t.contains("import com.other.Entry"), "{t}");
    assert!(t.contains("\nimport java.util.List;\n"), "{t}");
    assert!(t.contains("return com.other.Util.m();"), "{t}");
    // Without the supertypes the same names import and print simply.
    let mut w2 = World::new();
    let t2 = text_of(&mut w2, |w, mb| {
        let entry = w.j("Lcom/other/Entry;");
        let v = mb.var(w, entry, Some("v0"));
        mb.push(decl(v, Some(null())));
        let call = w.call(
            InvokeKind::Static,
            None,
            "Lcom/other/Util;",
            "m",
            "()I",
            vec![],
        );
        mb.push(ret(call));
    });
    assert!(t2.contains("\nimport com.other.Entry;\n"), "{t2}");
    assert!(t2.contains("return Util.m();"), "{t2}");
}

/// A unit `p.k` (a class `k` in package `p`, which also has classes `d` and `q`) whose one
/// static method `int m()` is built by `f`, with `superclass`.
fn obscuring_unit(
    w: &mut World,
    superclass: Option<&str>,
    f: impl FnOnce(&mut World, &mut Mb, &mut dexrs_ast::ClassAst),
) -> UnitAst {
    for s in ["k", "d", "q"] {
        w.env.add_package_type("p", s);
    }
    let mut c = w.class("Lp/k;", PUB);
    c.superclass = superclass.map(|s| w.j(s));
    let m = w.m("Lp/k;", "m", "()I");
    let mut mb = Mb::new(m, MethodKind::Static, STATIC, JType::INT);
    f(w, &mut mb, &mut c);
    c.members.push(mb.done());
    UnitAst {
        top: c.id,
        classes: vec![c],
        kotlin: None,
    }
}

#[test]
fn obscured_root_packages_import_the_type() {
    // hink's androidx/appcompat/view/menu/k.java: `class k extends k.d`, where `k.d` meant
    // class `d` of package `k` but javac reads it as a member `d` of the class `k` itself
    // (JLS §6.4.2), a cyclic inheritance. The type is imported and printed by its simple
    // name, although the unit's package has a class `d` too: the unit does not name that
    // one, and the import shadows it in this file (JLS §6.4.1).
    let mut w = World::new();
    let u = obscuring_unit(&mut w, Some("Lk/d;"), |w, mb, _| {
        let call = w.call(InvokeKind::Static, None, "Lk/d;", "m", "()I", vec![]);
        mb.push(ret(call));
    });
    let out = w.print(&u);
    let t = &out.text;
    assert!(t.contains("\nimport k.d;\n"), "{t}");
    assert!(t.contains("public class k extends d {"), "{t}");
    assert!(t.contains("return d.m();"), "{t}");
    assert!(!t.contains("extends k.d") && !t.contains("k.d.m"), "{t}");
    assert!(out.obscured.is_empty(), "{:?}", out.obscured);
    // Without the class `k` in scope (another unit name), the package is free and nothing
    // changes: `k.d` prints qualified as before, since `d` is a type of the package.
    let mut w2 = World::new();
    w2.env.add_package_type("p", "d");
    let mut c = w2.class("Lp/other;", PUB);
    c.superclass = Some(w2.j("Lk/d;"));
    let u2 = UnitAst {
        top: c.id,
        classes: vec![c],
        kotlin: None,
    };
    let t2 = w2.print(&u2).text;
    assert!(t2.contains("public class other extends k.d {"), "{t2}");
    assert!(!t2.contains("import"), "{t2}");
}

#[test]
fn obscured_imports_shadow_the_package_type_which_prints_qualified() {
    // The unit names its own package's `d` as well (hink's k.java has a field `public
    // final d f;` of `androidx.appcompat.view.menu.d`): that one prints qualified through
    // its free root `p`, and `k.d` takes the simple name.
    let mut w = World::new();
    let u = obscuring_unit(&mut w, Some("Lk/d;"), |w, mb, c| {
        let f = w.f("Lp/k;", "f", "Lp/d;");
        let pd = w.j("Lp/d;");
        c.members
            .push(field(f, AccessFlags::NONE, pd.clone(), None));
        let x = mb.var(w, pd, Some("x"));
        mb.push(decl(x, Some(null())));
        mb.push(ret(int(0)));
    });
    let out = w.print(&u);
    let t = &out.text;
    assert!(t.contains("\nimport k.d;\n"), "{t}");
    assert!(t.contains("public class k extends d {"), "{t}");
    assert!(t.contains("    p.d f;"), "{t}");
    assert!(t.contains("p.d x = null;"), "{t}");
    assert!(out.obscured.is_empty(), "{:?}", out.obscured);
}

#[test]
fn fields_obscure_root_packages_in_expressions() {
    // hink's g7/l.java:687 `v.d.T` with an int field `v` in scope: javac reads `v` as the
    // field ("int cannot be dereferenced"). In an expression the type is imported; in a
    // type context a field obscures nothing (JLS §6.5.4.1), so a type of root `v` named
    // only there, whose simple name a type of the unit's package takes, stays qualified.
    let mut w = World::new();
    w.env.add_package_type("com.t", "e");
    let mut c = w.class(CLS, PUB);
    let v = w.f(CLS, "v", "I");
    c.members
        .push(field(v, AccessFlags::NONE, JType::INT, None));
    let m = w.m(CLS, "m", "()I");
    let mut mb = Mb::new(m, MethodKind::Instance, AccessFlags::NONE, JType::INT);
    let ve = w.j("Lv/e;");
    let x = mb.var(&mut w, ve, Some("x"));
    mb.push(decl(x, Some(null())));
    let t_field = w.sfield("Lv/d;", "T", "I");
    mb.push(ret(t_field));
    c.members.push(mb.done());
    let u = UnitAst {
        top: c.id,
        classes: vec![c],
        kotlin: None,
    };
    let out = w.print(&u);
    let t = &out.text;
    assert!(t.contains("\nimport v.d;\n"), "{t}");
    assert!(t.contains("return d.T;"), "{t}");
    assert!(t.contains("v.e x = null;"), "{t}");
    assert!(!t.contains("import v.e"), "{t}");
    assert!(out.obscured.is_empty(), "{:?}", out.obscured);
}

#[test]
fn an_imported_name_obscured_by_a_field_qualifies_through_a_cast() {
    // hink's m5/n.java:166 `q.g.b(this.c)`, `q` a class in scope ("non-static variable g
    // cannot be referenced from a static context"): `q.g` is imported, but the unit also has
    // a field `g`, so neither `g.b(..)` nor `q.g.b(..)` names the class in an expression;
    // the static call's qualifier becomes a cast, which names it as a type.
    let mut w = World::new();
    let u = obscuring_unit(&mut w, None, |w, mb, c| {
        let g = w.f("Lp/k;", "g", "I");
        c.members
            .push(field(g, AccessFlags::NONE, JType::INT, None));
        let call = w.call(InvokeKind::Static, None, "Lq/g;", "b", "()I", vec![]);
        mb.push(ret(call));
    });
    let out = w.print(&u);
    let t = &out.text;
    assert!(t.contains("\nimport q.g;\n"), "{t}");
    assert!(t.contains("return ((g) null).b();"), "{t}");
    assert!(out.obscured.is_empty(), "{:?}", out.obscured);
}

#[test]
fn obscured_types_sharing_a_simple_name() {
    // `k.d` and `q.d` are both obscured (the class `k` and the package's class `q`): one
    // simple name, one import; the other is listed, for the plan's aliases to prevent, and
    // prints as a marker javac rejects, never as `q.d`, which javac would read as a member
    // of the class `q`. `r.d` under a free root prints qualified, as it always did.
    let mut w = World::new();
    let u = obscuring_unit(&mut w, None, |w, mb, _| {
        for (k, desc) in ["Lk/d;", "Lq/d;", "Lr/d;"].into_iter().enumerate() {
            let ty = w.j(desc);
            let v = mb.var(w, ty, Some(&format!("v{k}")));
            mb.push(decl(v, Some(null())));
        }
        mb.push(ret(int(0)));
    });
    let out = w.print(&u);
    let t = &out.text;
    assert!(t.contains("\nimport k.d;\n"), "{t}");
    assert!(t.contains("d v0 = null;"), "{t}");
    assert!(
        t.contains("/* dex-rs: class q.d is obscured by the name q */ dexrs$obscured v1 = null;"),
        "{t}"
    );
    assert!(!t.contains("q.d v1"), "{t}");
    assert!(t.contains("r.d v2 = null;"), "{t}");
    assert_eq!(out.obscured, ["q.d"]);
    // A type under a free root that held the name gives it up and prints qualified: `a.e`
    // sorts first and would be imported, `k.e` needs the name.
    let mut w2 = World::new();
    let u2 = obscuring_unit(&mut w2, None, |w, mb, _| {
        for (k, desc) in ["La/e;", "Lk/e;"].into_iter().enumerate() {
            let ty = w.j(desc);
            let v = mb.var(w, ty, Some(&format!("v{k}")));
            mb.push(decl(v, Some(null())));
        }
        mb.push(ret(int(0)));
    });
    let out2 = w2.print(&u2);
    let t2 = &out2.text;
    assert!(t2.contains("\nimport k.e;\n"), "{t2}");
    assert!(!t2.contains("import a.e"), "{t2}");
    assert!(t2.contains("a.e v0 = null;"), "{t2}");
    assert!(t2.contains("e v1 = null;"), "{t2}");
    assert!(out2.obscured.is_empty(), "{:?}", out2.obscured);
}

#[test]
fn obscured_names_the_printer_cannot_free_are_listed() {
    // hink's androidx/activity/ComponentActivity.java:431: the member class `b` implements
    // `b.b` of package `b`; no import can bring in a second `b`. The unit's own top-level
    // name and a member type's name cannot be imported either (JLS §7.5.1, §6.4.1). Both
    // print as markers javac rejects: `b.b` there is the member class `b`'s own member `b`
    // (javac reported a cyclic inheritance), never the interface of package `b`.
    let mut w = World::new();
    let outer = "Lcom/t/ComponentActivity;";
    let inner = "Lcom/t/ComponentActivity$b;";
    w.nest(inner, outer, "b");
    let mut c = w.class(outer, PUB);
    let mut ic = w.class(inner, acc(&[PUB, STATIC, FINAL]));
    ic.interfaces = vec![w.j("Lb/b;")];
    let other_top = w.j("Lb/ComponentActivity;");
    let f = w.f(outer, "x", "Lb/ComponentActivity;");
    c.members.push(field(f, AccessFlags::NONE, other_top, None));
    c.members.push(MemberAst::Class(ic.id));
    let u = UnitAst {
        top: c.id,
        classes: vec![c, ic],
        kotlin: None,
    };
    let out = w.print(&u);
    let t = &out.text;
    assert!(
        t.contains(
            "public static final class b implements \
             /* dex-rs: class b.b is obscured by the name b */ dexrs$obscured {"
        ),
        "{t}"
    );
    assert!(
        t.contains(
            "    /* dex-rs: class b.ComponentActivity is obscured by the name b */ \
             dexrs$obscured x;"
        ),
        "{t}"
    );
    assert!(
        !t.contains("b.ComponentActivity x") && !t.contains("b.b {"),
        "{t}"
    );
    assert!(!t.contains("import b."), "{t}");
    assert_eq!(out.obscured, ["b.ComponentActivity", "b.b"]);
}

#[test]
fn imports_that_obscure_further_packages_repeat_until_stable() {
    // Importing `k.d` brings the type name `d` into the file, which obscures the root
    // package of `d.x.Y` in turn; and a qualified name inside a unit printed with every
    // type qualified is still never one that cannot mean its type.
    let mut w = World::new();
    let u = obscuring_unit(&mut w, Some("Lk/d;"), |w, mb, _| {
        let y = w.j("Ld/x/Y;");
        let v = mb.var(w, y, Some("y"));
        mb.push(decl(v, Some(null())));
        let z = w.j("Lz/x/Z;");
        let v2 = mb.var(w, z, Some("z"));
        mb.push(decl(v2, Some(null())));
        mb.push(ret(int(0)));
    });
    let out = w.print(&u);
    let t = &out.text;
    assert!(
        t.contains("\nimport d.x.Y;\nimport k.d;\nimport z.x.Z;\n"),
        "{t}"
    );
    assert!(t.contains("public class k extends d {"), "{t}");
    assert!(t.contains("Y y = null;"), "{t}");
    w.opts.qualify_all.insert(u.top);
    let out = w.print(&u);
    let t = &out.text;
    assert!(t.contains("\nimport d.x.Y;\nimport k.d;\n\n"), "{t}");
    assert!(t.contains("public class k extends d {"), "{t}");
    assert!(t.contains("z.x.Z z2 = null;"), "{t}");
    assert!(out.obscured.is_empty(), "{:?}", out.obscured);
}

#[test]
fn static_qualifiers_no_import_can_free() {
    // When the type cannot be imported: under a root only a field obscures, the qualifier
    // becomes a cast, which names the type where the field does not reach (JLS §6.5.4.1);
    // under a root a type obscures, nothing reaches it, and a marker javac rejects prints
    // in its place and the type is listed (`q.d.m()` would call a static member `d` of the
    // class `q`: hink's j0/C2653.java case).
    let mut w = World::new();
    let u = obscuring_unit(&mut w, None, |w, mb, c| {
        // `d` is the name of a class of the package that the unit names (taken by `k.d`,
        // which needs it too), `v` a field.
        let v = w.f("Lp/k;", "v", "I");
        c.members
            .push(field(v, AccessFlags::NONE, JType::INT, None));
        let kd = w.j("Lk/d;");
        let x = mb.var(w, kd, Some("x"));
        mb.push(decl(x, Some(null())));
        let qd = w.call(InvokeKind::Static, None, "Lq/d;", "m", "()I", vec![]);
        let vd = w.call(InvokeKind::Static, None, "Lv/d;", "m", "()I", vec![]);
        mb.push(ret(b(JBinOp::Add, qd, vd)));
    });
    let out = w.print(&u);
    let t = &out.text;
    assert!(t.contains("\nimport k.d;\n"), "{t}");
    assert!(
        t.contains(
            "return /* dex-rs: class q.d is obscured by the name q */ dexrs$obscured.m() \
             + ((v.d) null).m();"
        ),
        "{t}"
    );
    assert_eq!(out.obscured, ["q.d"]);
}

/// An enum `com.t.E` whose constants are the field constants `fields` (each passing the
/// int given) and the constants `named` that no field names, at their ordinals; `<clinit>`
/// is the provenance of the arguments.
fn enum_unit(
    w: &mut World,
    fields: &[(&str, i32)],
    named: &[(usize, &str, Option<i32>)],
) -> (UnitAst, dexrs_model::MethodId) {
    let e = "Lcom/t/E;";
    let mut ec = w.class(e, acc(&[PUB, FINAL, AccessFlags::ENUM]));
    let clinit = w.m(e, "<clinit>", "()V");
    for (i, (name, v)) in fields.iter().enumerate() {
        let f = w.f(e, name, e);
        ec.enum_constants.push(JEnumConstant {
            field: f,
            args: vec![at(int(*v), clinit, 0x10 * u32::try_from(i).unwrap())],
            body: None,
            locals: vec![],
            annotations: vec![],
            comments: vec![],
        });
    }
    for (i, (ordinal, name, v)) in named.iter().enumerate() {
        ec.named_enum_constants.push((
            *ordinal,
            JEnumConstantNamed {
                name: (*name).into(),
                args: v
                    .map(|v| at(int(v), clinit, 0x100 + u32::try_from(i).unwrap()))
                    .into_iter()
                    .collect(),
                body: None,
                locals: vec![],
                annotations: vec![],
                comments: vec![format!("dex-rs: no field names {name}").into()],
            },
        ));
    }
    (
        UnitAst {
            top: ec.id,
            classes: vec![ec],
            kotlin: None,
        },
        clinit,
    )
}

#[test]
fn enum_constants_no_field_names_print_by_name_in_ordinal_order() {
    // hink j1.u: R8 removed the field of a constant nothing reads (SOFTWARE: `<clinit>`
    // creates it and puts it in the constants array, but stores it in no field). It prints
    // under the name `<clinit>` passes, at its ordinal: here between two field constants,
    // and one more at the end.
    let mut w = World::new();
    let (u, clinit) = enum_unit(
        &mut w,
        &[("AUTOMATIC", 0), ("HARDWARE", 2)],
        &[(1, "SOFTWARE", Some(1)), (3, "LEGACY", None)],
    );
    for k in u.classes[0].enum_constants_in_order() {
        assert_eq!(verify_enum_constant(k), Ok(()));
    }
    let out = w.print(&u);
    let t = &out.text;
    assert!(
        t.contains(
            "public enum E {\n    AUTOMATIC(0),\n    /* dex-rs: no field names SOFTWARE */\n    \
             SOFTWARE(1),\n    HARDWARE(2),\n    /* dex-rs: no field names LEGACY */\n    \
             LEGACY\n}"
        ),
        "{t}"
    );
    // Source map: a field constant's declaration spans its field; one no field names has
    // no declaration span, so its name attributes to the enum and its argument to the
    // provenance of the argument.
    let map = &out.source_map;
    let c = &u.classes[0];
    for k in &c.enum_constants {
        let span = map.spans_of(SpanId::Field(k.field)).next().unwrap();
        let name = w.aliases.field_name(&w.sym, k.field);
        assert!(t[span.start as usize..].starts_with(name), "{span:?}");
    }
    let field_spans = map
        .spans
        .iter()
        .filter(|s| matches!(s.id, SpanId::Field(_)))
        .count();
    assert_eq!(field_spans, 2);
    for name in ["SOFTWARE(", "LEGACY\n"] {
        let pos = u32::try_from(t.find(name).unwrap()).unwrap();
        assert_eq!(map.attribute(pos), Some(MemberKey::Class(c.id)), "{name}");
        assert!(
            map.innermost(pos, |id| matches!(id, SpanId::Field(_)))
                .is_none()
        );
    }
    let arg = u32::try_from(t.find("SOFTWARE(1)").unwrap() + "SOFTWARE(".len()).unwrap();
    assert_eq!(map.attribute(arg), Some(MemberKey::Method(clinit)));
    assert_eq!(
        map.innermost(arg, |id| matches!(id, SpanId::Expr(_)))
            .map(|s| s.id),
        Some(SpanId::Expr(Provenance {
            method: clinit,
            at: CodeUnit(0x100),
        }))
    );
}

#[test]
fn enum_constants_no_field_names_at_the_edges() {
    // First, only named ones, and ordinals past the end (appended in list order).
    let mut w = World::new();
    let (u, _) = enum_unit(&mut w, &[("B", 2)], &[(0, "A", Some(1))]);
    let t = w.print(&u).text;
    assert!(t.contains("    A(1),\n    B(2)\n}"), "{t}");
    let mut w = World::new();
    let (u, _) = enum_unit(&mut w, &[], &[(0, "A", None), (1, "B", None)]);
    let t = w.print(&u).text;
    assert!(t.contains("    A,\n"), "{t}");
    assert!(t.contains("    B\n}"), "{t}");
    let mut w = World::new();
    let (u, _) = enum_unit(&mut w, &[("A", 1)], &[(7, "Y", None), (5, "Z", None)]);
    let t = w.print(&u).text;
    let (a, y, z) = (
        t.find("A(1),").unwrap(),
        t.find("    Y,").unwrap(),
        t.find("    Z\n").unwrap(),
    );
    assert!(a < y && y < z, "{t}");
}

#[test]
fn enum_constants_no_field_names_obscure_types_like_fields() {
    // A constant is a field in Java even when the DEX has none: inside the enum, a type of
    // its simple name in an expression context is obscured (JLS §6.4.2) and prints
    // qualified, as it does for a field constant.
    let with_constant = |named: bool| {
        let mut w = World::new();
        let (mut u, _) = enum_unit(&mut w, &[("A", 0)], &[]);
        if named {
            let (v, _) = enum_unit(&mut w, &[("A", 0)], &[(1, "B", Some(1))]);
            u.classes[0].named_enum_constants = v.classes[0].named_enum_constants.clone();
        }
        let m = w.m("Lcom/t/E;", "use", "()I");
        let mut mb = Mb::new(m, MethodKind::Static, STATIC, JType::INT);
        let call = w.call(InvokeKind::Static, None, "Lcom/t/B;", "m", "()I", vec![]);
        mb.push(ret(call));
        u.classes[0].members.push(mb.done());
        w.print(&u).text
    };
    let plain = with_constant(false);
    assert!(plain.contains("return B.m();"), "{plain}");
    let named = with_constant(true);
    assert!(named.contains("    B(1);\n"), "{named}");
    assert!(named.contains("return com.t.B.m();"), "{named}");
}

#[test]
fn static_interface_methods_take_no_cast() {
    // hink's m5/n.java shape (`q.g.b()`, `q` a class of the package, a field `g` in scope)
    // with `q.g` an interface. For a class the qualifier becomes a cast; a static method of
    // an interface is invoked only through the interface's name (JLS §15.12.3: javac reports
    // "illegal static interface method call"), and no name reaches it here, so a marker
    // prints and the interface is listed. A static field of an interface still reads
    // through the cast. The plan records interfaces in the name environment.
    let build = |w: &mut World| {
        obscuring_unit(w, None, |w, mb, c| {
            let g = w.f("Lp/k;", "g", "I");
            c.members
                .push(field(g, AccessFlags::NONE, JType::INT, None));
            let call = w.call(InvokeKind::Static, None, "Lq/g;", "b", "()I", vec![]);
            let read = w.sfield("Lq/g;", "F", "I");
            mb.push(ret(b(JBinOp::Add, call, read)));
        })
    };
    let mut w = World::new();
    let g = w.t("Lq/g;");
    w.env.add_interface(g);
    let u = build(&mut w);
    let out = w.print(&u);
    let t = &out.text;
    assert!(t.contains("\nimport q.g;\n"), "{t}");
    assert!(
        t.contains(
            "return /* dex-rs: class q.g is obscured by a field and takes no cast */ \
             dexrs$obscured.b() + ((g) null).F;"
        ),
        "{t}"
    );
    assert!(!t.contains("((g) null).b()"), "{t}");
    assert_eq!(out.obscured, ["q.g"]);
    // A type the environment does not record as an interface prints as a class.
    let mut w = World::new();
    let u = build(&mut w);
    let out = w.print(&u);
    assert!(
        out.text.contains("return ((g) null).b() + ((g) null).F;"),
        "{}",
        out.text
    );
    assert!(out.obscured.is_empty(), "{:?}", out.obscured);
}

#[test]
fn static_methods_of_the_units_interfaces_take_no_cast() {
    // A member interface `I` of `p.k`, which declares a field `I` too: `I.m()` and `k.I.m()`
    // both start with the field (JLS §6.5.2), and a cast cannot qualify the static method
    // of an interface. The printer knows the unit's own interfaces by their kind.
    let mut w = World::new();
    let outer = "Lp/k;";
    let inner = "Lp/k$I;";
    w.nest(inner, outer, "I");
    let mut c = w.class(outer, PUB);
    let mut ic = w.class(
        inner,
        acc(&[PUB, STATIC, AccessFlags::INTERFACE, AccessFlags::ABSTRACT]),
    );
    ic.kind = dexrs_ast::JClassKind::Interface;
    let im = w.m(inner, "m", "()I");
    let mut mb = Mb::new(im, MethodKind::Static, PUB.with(STATIC), JType::INT);
    mb.push(ret(int(1)));
    ic.members.push(mb.done());
    let f = w.f(inner, "F", "I");
    ic.members.push(field(
        f,
        acc(&[PUB, STATIC, FINAL]),
        JType::INT,
        Some(int(2)),
    ));
    let i_field = w.f(outer, "I", "I");
    c.members
        .push(field(i_field, AccessFlags::NONE, JType::INT, None));
    c.members.push(MemberAst::Class(ic.id));
    let run = w.m(outer, "run", "()I");
    let mut mb = Mb::new(run, MethodKind::Static, STATIC, JType::INT);
    let call = w.call(InvokeKind::Static, None, inner, "m", "()I", vec![]);
    let read = w.sfield(inner, "F", "I");
    mb.push(ret(b(JBinOp::Add, call, read)));
    c.members.push(mb.done());
    let u = UnitAst {
        top: c.id,
        classes: vec![c, ic],
        kotlin: None,
    };
    let out = w.print(&u);
    let t = &out.text;
    assert!(
        t.contains(
            "return /* dex-rs: class p.k.I is obscured by a field and takes no cast */ \
             dexrs$obscured.m() + ((I) null).F;"
        ),
        "{t}"
    );
    assert_eq!(out.obscured, ["p.k.I"]);
}

#[test]
fn qualify_all_keeps_the_own_class_named_like_its_package() {
    // Unit `a.a`, R8's class `a` of package `a`, with a static field `a`: inside it `a.a`
    // means the class's member `a` (JLS §6.4.2), so the class prints by its simple name,
    // `((a) null).m()` where the field obscures it in an expression, also when every type
    // prints qualified (the recompilation oracle's retry). A type of another package still
    // prints qualified there.
    let mut w = World::new();
    w.env.add_package_type("a", "a");
    let top = "La/a;";
    let inner = "La/a$b;";
    w.nest(inner, top, "b");
    let mut c = w.class(top, PUB);
    let xy = w.j("Lx/y;");
    let fa = w.f(top, "a", "Lx/y;");
    c.members.push(field(fa, STATIC, xy, None));
    let m = w.m(top, "m", "()I");
    let mut mb = Mb::new(m, MethodKind::Static, STATIC, JType::INT);
    mb.push(ret(int(1)));
    c.members.push(mb.done());
    let mut bc = w.class(inner, STATIC);
    let n = w.m(inner, "n", "()I");
    let mut mb = Mb::new(n, MethodKind::Static, STATIC, JType::INT);
    let a_ty = w.j(top);
    let v = mb.var(&mut w, a_ty, Some("v"));
    mb.push(decl(v, Some(null())));
    let call = w.call(InvokeKind::Static, None, top, "m", "()I", vec![]);
    mb.push(ret(call));
    bc.members.push(mb.done());
    c.members.push(MemberAst::Class(bc.id));
    let u = UnitAst {
        top: c.id,
        classes: vec![c, bc],
        kotlin: None,
    };
    for qualified in [false, true] {
        if qualified {
            w.opts.qualify_all.insert(u.top);
        }
        let out = w.print(&u);
        let t = &out.text;
        assert!(t.contains("a v = null;"), "{t}");
        assert!(t.contains("return ((a) null).m();"), "{t}");
        assert!(!t.contains("a.a"), "{t}");
        let xy_decl = if qualified {
            "static x.y a;"
        } else {
            "static y a;"
        };
        assert!(t.contains(xy_decl), "{t}");
        assert!(out.obscured.is_empty(), "{:?}", out.obscured);
    }
}

#[test]
fn canonical_constructors_declare_the_components_types() {
    // `record R(List<String> a, int... xs)` whose canonical constructor's locals are typed
    // `List` and `int[]` (the constructor lost its Signature, the fields kept theirs): the
    // parameters print with the components' types and arity, which Java requires (JLS
    // §8.10.4.1; javac: "invalid canonical constructor in record R").
    let mut w = World::new();
    let u = common::units::generic_record(&mut w);
    let t = w.print(&u).text;
    assert!(
        t.contains("public record R(List<String> a, int... xs) {"),
        "{t}"
    );
    assert!(
        t.contains("    public R(List<String> a, int... xs) {\n"),
        "{t}"
    );
    assert!(t.contains("this.a = a;\n        this.xs = xs;"), "{t}");
}

#[test]
fn compact_constructors_keep_parameter_annotations_their_components_lack() {
    // The compact form prints no parameters, and javac gives its implicit parameters the
    // components' annotations only. A parameter annotation its component lacks (javac put
    // a PARAMETER-only annotation there, which the component's field cannot carry) keeps
    // the explicit form, which prints it; on the component too, the compact form stays.
    let mut w = World::new();
    let note = dexrs_ast::JAnnotation {
        ty: w.t("Ljava/lang/Deprecated;"),
        elements: vec![],
    };
    let mut u = common::units::records(&mut w, true);
    let rc = u.classes.get_mut(1).unwrap();
    let m = rc
        .members
        .iter_mut()
        .find_map(|m| match m {
            MemberAst::Method(m) if m.kind == MethodKind::Constructor => Some(m),
            _ => None,
        })
        .unwrap();
    m.params[0].annotations.push(note.clone());
    let rc = u.classes.get(1).unwrap();
    let m = rc.methods().find(|m| m.compact).unwrap();
    assert!(!rc.can_be_compact(m));
    assert_eq!(
        dexrs_ast::verify_method(rc, m).map_err(|e| e.kind),
        Err(BodyErrorKind::CompactNotCanonical)
    );
    let t = w.print(&u).text;
    assert!(
        t.contains("public Range(@Deprecated int lo, int hi) {"),
        "{t}"
    );
    u.classes.get_mut(1).unwrap().record_components[0]
        .annotations
        .push(note);
    let rc = u.classes.get(1).unwrap();
    let m = rc.methods().find(|m| m.compact).unwrap();
    assert_eq!(dexrs_ast::verify_method(rc, m), Ok(()));
    let t = w.print(&u).text;
    assert!(
        t.contains("public record Range(@Deprecated int lo, int hi) {"),
        "{t}"
    );
    assert!(t.contains("        public Range {\n"), "{t}");
}

#[test]
fn an_imported_type_that_obscures_a_package_gives_up_its_simple_name() {
    // hink's TabLayout: member class `f`, field types `i0.f` (whose simple name the member
    // class takes) and `j0.i0`, which imported makes `i0` a type. `j0.i0` prints qualified.
    let mut w = World::new();
    let f = "Lcom/t/T$f;";
    w.nest(f, CLS, "f");
    let mut c = w.class(CLS, PUB);
    let fc = w.class(f, STATIC);
    for (name, ty) in [("x", "Li0/f;"), ("y", "Lj0/i0;")] {
        let id = w.f(CLS, name, ty);
        let t = w.j(ty);
        c.members.push(field(id, AccessFlags::NONE, t, None));
    }
    c.members.push(MemberAst::Class(fc.id));
    let out = w.print(&UnitAst {
        top: c.id,
        classes: vec![c, fc],
        kotlin: None,
    });
    let t = &out.text;
    assert!(t.contains("    i0.f x;"), "{t}");
    assert!(t.contains("    j0.i0 y;"), "{t}");
    assert!(out.obscured.is_empty(), "{:?}", out.obscured);
}

#[test]
fn an_inner_class_of_a_generic_class_prints_qualified_in_a_static_context() {
    // `In` alone would mean `T<X>.In`, whose `X` a static member does not have.
    let mut w = World::new();
    let inner = "Lcom/t/T$In;";
    w.nest(inner, CLS, "In");
    let mut c = w.class(CLS, PUB);
    c.type_params = vec![dexrs_ast::JTypeParam {
        name: "X".into(),
        bounds: Vec::new(),
    }];
    let ic = w.class(inner, AccessFlags::NONE);
    let t = w.j(inner);
    for (name, access) in [("s", STATIC), ("i", AccessFlags::NONE)] {
        let id = w.f(CLS, name, inner);
        c.members.push(field(id, access, t.clone(), None));
    }
    c.members.push(MemberAst::Class(ic.id));
    let text = w
        .print(&UnitAst {
            top: c.id,
            classes: vec![c, ic],
            kotlin: None,
        })
        .text;
    assert!(text.contains("    static T.In s;"), "{text}");
    assert!(text.contains("    In i;"), "{text}");
}

#[test]
fn an_anonymous_class_placed_as_a_member_prints_qualified_out_of_scope() {
    // `T$A` holds the anonymous class `T$A$1`, placed as a member class; `T$B` names it.
    let mut w = World::new();
    let (a, b, c1) = ("Lcom/t/T$A;", "Lcom/t/T$B;", "Lcom/t/T$A$1;");
    w.nest(a, CLS, "A");
    w.nest(b, CLS, "B");
    w.nest(c1, a, "C1");
    let ty = w.t(c1);
    let mut alias = w.aliases.class(ty).unwrap().clone();
    alias.nesting = ClassNesting::Anonymous;
    w.aliases.set_class(ty, alias);
    let mut c = w.class(CLS, PUB);
    let mut ac = w.class(a, STATIC);
    let mut bc = w.class(b, STATIC);
    let cc = w.class(c1, STATIC);
    let t = w.j(c1);
    for (owner, k) in [(a, &mut ac), (b, &mut bc)] {
        let f = w.f(owner, "x", c1);
        k.members
            .push(field(f, AccessFlags::NONE, t.clone(), None));
    }
    ac.members.push(MemberAst::Class(cc.id));
    for k in [&ac, &bc] {
        c.members.push(MemberAst::Class(k.id));
    }
    let text = w
        .print(&UnitAst {
            top: c.id,
            classes: vec![c, ac, bc, cc],
            kotlin: None,
        })
        .text;
    assert!(text.contains("        C1 x;"), "{text}");
    assert!(text.contains("        A.C1 x;"), "{text}");
}
