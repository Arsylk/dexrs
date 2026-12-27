//! The expression tidy passes of `docs/DECOMPILE.md` §8.1 on hand-built bodies over
//! `tests/data/tidy_expr/tidy_expr.dex` (the Java of `tests/data/tidy_expr/src`, d8 release):
//! for each pass the rewrites it makes and a negative test for every case its condition
//! excludes, printed with the tidy switch on. The whole pipeline over the same program, its
//! recompilation and its execution are in `tidy_expr_e2e.rs`.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::too_many_lines,
    clippy::many_single_char_names,
    reason = "tests assert on inputs they built themselves; short names mirror the Java"
)]

use super::expr_common;

use std::collections::BTreeMap;

use dexrs_ast::{
    Expr, ExprKind, JBinOp, JType, JUnOp, LocalDecl, LocalId, LocalRole, MemberAst, MethodAst,
    MethodKind, NameHint, PrintContext, PrintOptions, Stmt, UnitAst, print_java,
};
use dexrs_idioms::Pass;
use dexrs_ir::{Fuel, InvokeKind};
use dexrs_model::AccessFlags;
use expr_common::hand::{
    Hand, assign, bin, body, call, cast, declare, inc, index, int, lift, local,
};

const SHAPES: &str = "Ltx/Shapes;";

/// Runs `f` over the test program with a plan whose unit is `tx.Shapes`.
fn with_shapes(test: &str, f: impl FnOnce(&Hand<'_>)) {
    expr_common::with_data("tidy_expr/tidy_expr", test, |program| {
        let h = Hand::new(program, SHAPES, BTreeMap::new());
        f(&h);
    });
}

/// Runs the tidy pass named `name` once over `unit`.
fn run(name: &str, unit: &mut UnitAst, h: &Hand<'_>) -> bool {
    let lift = lift(h.program);
    let facts = h.facts(&lift);
    let pass: &dyn Pass = dexrs_idioms::tidy::expr::passes()
        .into_iter()
        .find(|p| p.name() == name)
        .unwrap_or_else(|| panic!("pass {name}"));
    pass.run(unit, &facts, &mut Fuel::new(10_000_000))
}

/// Runs the tidy pass named `name` once over `unit` on `fuel`.
fn run_on(name: &str, unit: &mut UnitAst, h: &Hand<'_>, fuel: &mut Fuel) -> bool {
    let lift = lift(h.program);
    let facts = h.facts(&lift);
    let pass: &dyn Pass = dexrs_idioms::tidy::expr::passes()
        .into_iter()
        .find(|p| p.name() == name)
        .unwrap_or_else(|| panic!("pass {name}"));
    pass.run(unit, &facts, fuel)
}

/// Runs every tidy pass in order over `unit`, round after round, until none changes
/// anything (at most 16 rounds), as the idiom fixpoint runs them.
fn run_all_tidy(unit: &mut UnitAst, h: &Hand<'_>) {
    let lift = lift(h.program);
    let facts = h.facts(&lift);
    let passes = dexrs_idioms::tidy::passes();
    let mut fuel = Fuel::new(10_000_000);
    for _ in 0..16 {
        let mut changed = false;
        for p in &passes {
            changed |= p.run(unit, &facts, &mut fuel);
        }
        if !changed {
            return;
        }
    }
    panic!("the tidy passes did not reach a fixpoint");
}

/// The Java of `unit` with the tidy switch on.
fn java(h: &Hand<'_>, unit: &UnitAst) -> String {
    let options = PrintOptions {
        tidy: true,
        ..PrintOptions::default()
    };
    let ctx = PrintContext {
        symbols: h.program.symbols(),
        aliases: h.plan.aliases(),
        env: h.plan.env(),
        options: &options,
    };
    print_java(unit, &ctx).text
}

fn lit_bool(b: bool) -> Expr {
    Expr::lit(dexrs_ast::Literal::Bool(b), JType::BOOLEAN)
}

fn lit(l: dexrs_ast::Literal, ty: JType) -> Expr {
    Expr::lit(l, ty)
}

fn this(h: &Hand<'_>) -> Expr {
    Expr::synth(ExprKind::This, h.class(SHAPES))
}

fn field(h: &Hand<'_>, obj: Option<Expr>, desc: &str, ty: JType) -> Expr {
    Expr::synth(
        ExprKind::Field {
            obj: obj.map(Box::new),
            field: h.f(desc),
        },
        ty,
    )
}

fn cond(c: Expr, t: Expr, e: Expr, ty: JType) -> Expr {
    Expr::synth(
        ExprKind::Cond {
            c: Box::new(c),
            t: Box::new(t),
            e: Box::new(e),
        },
        ty,
    )
}

fn not(e: Expr) -> Expr {
    Expr::synth(
        ExprKind::Unary {
            op: JUnOp::Not,
            e: Box::new(e),
        },
        JType::BOOLEAN,
    )
}

fn neg(e: Expr) -> Expr {
    let ty = e.ty.clone();
    Expr::synth(
        ExprKind::Unary {
            op: JUnOp::Neg,
            e: Box::new(e),
        },
        ty,
    )
}

/// The one method of `unit`.
fn method_of(unit: &mut UnitAst) -> &mut MethodAst {
    unit.classes[0]
        .members
        .iter_mut()
        .find_map(|m| match m {
            MemberAst::Method(m) => Some(m),
            _ => None,
        })
        .unwrap()
}

/// The statements of the method whose header contains `head`, one trimmed line each, up to
/// the method's closing brace.
fn lines_of(java: &str, head: &str) -> Vec<String> {
    let start = java
        .find(head)
        .unwrap_or_else(|| panic!("no `{head}` in\n{java}"));
    java[start..]
        .lines()
        .skip(1)
        .take_while(|l| *l != "    }")
        .map(|l| l.trim().to_owned())
        .filter(|l| !l.is_empty())
        .collect()
}

// ---------------------------------------------------------------------------------------
// Constant locals

#[test]
fn constant_locals_inline_a_boolean_into_three_fields() {
    with_shapes("constant_locals_users_example", |h| {
        let m = h.m("Ltx/Shapes;->flags()V");
        let f = |name: &str| {
            field(
                h,
                Some(this(h)),
                &format!("Ltx/Shapes;->{name}:Z"),
                JType::BOOLEAN,
            )
        };
        let z = || local(0, JType::BOOLEAN);
        let stmts = vec![
            declare(0, lit_bool(true)),
            assign(f("pa"), z()),
            assign(f("pb"), z()),
            assign(f("pc"), z()),
        ];
        let mut unit = h.unit(
            m,
            MethodKind::Instance,
            JType::VOID,
            vec![],
            vec![JType::BOOLEAN],
            stmts,
        );
        assert!(run("constant locals", &mut unit, h));
        let java = java(h, &unit);
        assert_eq!(
            lines_of(&java, "void flags()"),
            ["this.pa = true;", "this.pb = true;", "this.pc = true;"],
            "{java}"
        );
        // The table keeps the entry, nothing declares or reads it.
        assert_eq!(body(&unit).len(), 3);
    });
}

#[test]
fn a_long_constant_local_passed_to_an_overloaded_method_keeps_5l() {
    with_shapes("constant_locals_long", |h| {
        let m = h.m("Ltx/Shapes;->longArg()Ljava/lang/String;");
        let pick = h.m("Ltx/Shapes;->pickOver(J)Ljava/lang/String;");
        // `long j = 5;` with an `int` literal (the declaration widens it) and `long k = 6L;`.
        let stmts = vec![
            declare(0, int(5)),
            declare(1, lit(dexrs_ast::Literal::Long(6), JType::LONG)),
            Stmt::Return(Some(bin(
                JBinOp::Add,
                call(
                    pick,
                    InvokeKind::Static,
                    None,
                    vec![local(0, JType::LONG)],
                    h.string(),
                ),
                call(
                    pick,
                    InvokeKind::Static,
                    None,
                    vec![local(1, JType::LONG)],
                    h.string(),
                ),
                h.string(),
            ))),
        ];
        let mut unit = h.unit(
            m,
            MethodKind::Static,
            h.string(),
            vec![],
            vec![JType::LONG, JType::LONG],
            stmts,
        );
        assert!(run("constant locals", &mut unit, h));
        let java = java(h, &unit);
        assert_eq!(
            lines_of(&java, "String longArg()"),
            ["return pickOver(5L) + pickOver(6L);"],
            "{java}"
        );
    });
}

#[test]
fn a_null_constant_local_keeps_its_calls_resolution() {
    with_shapes("constant_locals_null", |h| {
        let m = h.m("Ltx/Shapes;->nullArg()Ljava/lang/String;");
        let take = h.m("Ltx/Shapes;->take(Ljava/lang/String;)Ljava/lang/String;");
        let s = || local(0, h.string());
        let name = field(h, None, "Ltx/Shapes;->NAME:Ljava/lang/String;", h.string());
        let stmts = vec![
            declare(0, Expr::lit(dexrs_ast::Literal::Null, h.string())),
            // An assignment and a comparison take a bare `null`; an argument the cast.
            assign(name.clone(), s()),
            Stmt::If {
                cond: bin(JBinOp::Eq, name, s(), JType::BOOLEAN),
                then: vec![Stmt::Return(Some(call(
                    take,
                    InvokeKind::Static,
                    None,
                    vec![s()],
                    h.string(),
                )))],
                else_: vec![],
            },
            Stmt::Return(Some(s())),
        ];
        let mut unit = h.unit(
            m,
            MethodKind::Static,
            h.string(),
            vec![],
            vec![h.string()],
            stmts,
        );
        assert!(run("constant locals", &mut unit, h));
        let java = java(h, &unit);
        assert_eq!(
            lines_of(&java, "String nullArg()"),
            [
                "NAME = null;",
                "if (NAME == null) {",
                "return take((String) null);",
                "}",
                "return null;"
            ],
            "{java}"
        );
    });
}

#[test]
fn a_constant_local_named_by_debug_info_stays() {
    with_shapes("constant_locals_debug_name", |h| {
        let m = h.m("Ltx/Shapes;->flags()V");
        let f = |name: &str| {
            field(
                h,
                Some(this(h)),
                &format!("Ltx/Shapes;->{name}:Z"),
                JType::BOOLEAN,
            )
        };
        let stmts = vec![
            declare(0, lit_bool(true)),
            assign(f("pa"), local(0, JType::BOOLEAN)),
            assign(f("pb"), local(0, JType::BOOLEAN)),
        ];
        let mut unit = h.unit(
            m,
            MethodKind::Instance,
            JType::VOID,
            vec![],
            vec![JType::BOOLEAN],
            stmts,
        );
        // Any string of the program serves as the debug-info name.
        let x = h
            .program
            .symbols()
            .lookup_string("x")
            .expect("the string x");
        method_of(&mut unit).body.locals[0].name_hint = Some(NameHint::Dex(x));
        assert!(!run("constant locals", &mut unit, h));
        let java = java(h, &unit);
        assert!(
            java.contains("boolean x = true;\n        this.pa = x;"),
            "{java}"
        );
    });
}

#[test]
fn constant_locals_written_twice_or_read_outside_the_writes_list_stay() {
    with_shapes("constant_locals_writes", |h| {
        let m = h.m("Ltx/Shapes;->constants(I)Ljava/lang/String;");
        let pick = h.m("Ltx/Shapes;->pickOver(I)Ljava/lang/String;");
        // int i = 5; i = 6; and int k; if (n > 0) { k = 7; } with reads after both.
        let stmts = vec![
            declare(1, int(5)),
            assign(local(1, JType::INT), int(6)),
            Stmt::Declare {
                local: LocalId(2),
                init: None,
            },
            assign(local(2, JType::INT), int(0)),
            Stmt::If {
                cond: bin(JBinOp::Gt, local(0, JType::INT), int(0), JType::BOOLEAN),
                then: vec![assign(local(2, JType::INT), int(7))],
                else_: vec![],
            },
            Stmt::Return(Some(bin(
                JBinOp::Add,
                call(
                    pick,
                    InvokeKind::Static,
                    None,
                    vec![local(1, JType::INT)],
                    h.string(),
                ),
                call(
                    pick,
                    InvokeKind::Static,
                    None,
                    vec![local(2, JType::INT)],
                    h.string(),
                ),
                h.string(),
            ))),
        ];
        let mut unit = h.unit(
            m,
            MethodKind::Static,
            h.string(),
            vec![JType::INT],
            vec![JType::INT, JType::INT],
            stmts,
        );
        assert!(!run("constant locals", &mut unit, h));
    });
}

#[test]
fn an_int_constant_beside_a_byte_branch_of_a_conditional_stays() {
    with_shapes("constant_locals_narrowing", |h| {
        let m = h.m("Ltx/Shapes;->narrowing(ZB)I");
        // int five = 5; return (c ? five : b) + 1; `c ? 5 : b` would be a byte (JLS §15.25).
        let stmts = vec![
            declare(2, int(5)),
            Stmt::Return(Some(bin(
                JBinOp::Add,
                cond(
                    local(0, JType::BOOLEAN),
                    local(2, JType::INT),
                    local(1, JType::BYTE),
                    JType::INT,
                ),
                int(1),
                JType::INT,
            ))),
        ];
        let mut unit = h.unit(
            m,
            MethodKind::Static,
            JType::INT,
            vec![JType::BOOLEAN, JType::BYTE],
            vec![JType::INT],
            stmts.clone(),
        );
        assert!(!run("constant locals", &mut unit, h));
        // Against an `int` branch the conditional stays an `int`: inlined.
        let mut stmts = stmts;
        if let Stmt::Return(Some(Expr {
            kind: ExprKind::Binary { l, .. },
            ..
        })) = &mut stmts[1]
        {
            if let ExprKind::Cond { e, .. } = &mut l.kind {
                **e = int(9);
            }
        }
        let mut unit = h.unit(
            m,
            MethodKind::Static,
            JType::INT,
            vec![JType::BOOLEAN, JType::BYTE],
            vec![JType::INT],
            stmts,
        );
        assert!(run("constant locals", &mut unit, h));
        let java = java(h, &unit);
        assert!(java.contains("return (z ? 5 : 9) + 1;"), "{java}");
    });
}

#[test]
fn a_string_constant_completing_a_constant_concatenation_stays() {
    with_shapes("constant_locals_concat", |h| {
        let m = h.m("Ltx/Shapes;->constants(I)Ljava/lang/String;");
        let s = h.string();
        // String a = "ab"; return a + "c";: "ab" + "c" would be a constant, folded and
        // interned by javac.
        let stmts = vec![
            declare(1, h.s("ab")),
            Stmt::Return(Some(bin(
                JBinOp::Add,
                local(1, s.clone()),
                h.s("c"),
                s.clone(),
            ))),
        ];
        let mut unit = h.unit(
            m,
            MethodKind::Static,
            s.clone(),
            vec![JType::INT],
            vec![s.clone()],
            stmts,
        );
        assert!(!run("constant locals", &mut unit, h));
        // With an operand that is not a constant, the concatenation stays a new string.
        let stmts = vec![
            declare(1, h.s("ab")),
            Stmt::Return(Some(bin(
                JBinOp::Add,
                local(1, s.clone()),
                local(0, JType::INT),
                s.clone(),
            ))),
        ];
        let mut unit = h.unit(
            m,
            MethodKind::Static,
            s.clone(),
            vec![JType::INT],
            vec![s],
            stmts,
        );
        assert!(run("constant locals", &mut unit, h));
        let java = java(h, &unit);
        assert!(java.contains("return \"ab\" + i;"), "{java}");
    });
}

#[test]
fn a_false_constant_in_a_while_condition_stays() {
    with_shapes("constant_locals_while", |h| {
        let m = h.m("Ltx/Shapes;->constants(I)Ljava/lang/String;");
        let s = h.string();
        // boolean z = false; while (z) { .. }: `while (false)` makes its body unreachable.
        let stmts = vec![
            declare(1, lit_bool(false)),
            Stmt::While {
                cond: local(1, JType::BOOLEAN),
                body: vec![Stmt::Return(Some(h.s("x")))],
                label: None,
            },
            Stmt::Return(Some(h.s("y"))),
        ];
        let mut unit = h.unit(
            m,
            MethodKind::Static,
            s,
            vec![JType::INT],
            vec![JType::BOOLEAN],
            stmts,
        );
        assert!(!run("constant locals", &mut unit, h));
    });
}

#[test]
fn a_char_or_boolean_constant_making_an_int_branch_constant_beside_a_byte_stays() {
    with_shapes("constant_locals_char_branch", |h| {
        let m = h.m("Ltx/Shapes;->narrowing(ZB)I");
        let z = || local(0, JType::BOOLEAN);
        // char c = 'A'; return z ? c + 1 : <other>;
        let char_plus_one = |other: Expr| {
            vec![
                declare(2, lit(dexrs_ast::Literal::Char(65), JType::CHAR)),
                Stmt::Return(Some(cond(
                    z(),
                    bin(JBinOp::Add, local(2, JType::CHAR), int(1), JType::INT),
                    other,
                    JType::INT,
                ))),
            ]
        };
        let unit_of = |vars: Vec<JType>, stmts: Vec<Stmt>| {
            h.unit(
                m,
                MethodKind::Static,
                JType::INT,
                vec![JType::BOOLEAN, JType::BYTE],
                vars,
                stmts,
            )
        };
        // `z ? 'A' + 1 : b` is a byte (JLS §15.25), `z ? c + 1 : b` an int: boxed, it would
        // be a Byte instead of an Integer.
        let mut unit = unit_of(vec![JType::CHAR], char_plus_one(local(1, JType::BYTE)));
        assert!(!run("constant locals", &mut unit, h));
        // A boolean local in a nested conditional: `y ? 66 : 67` becomes a constant int.
        let nested = vec![
            declare(2, lit_bool(true)),
            Stmt::Return(Some(cond(
                z(),
                cond(local(2, JType::BOOLEAN), int(66), int(67), JType::INT),
                local(1, JType::BYTE),
                JType::INT,
            ))),
        ];
        let mut unit = unit_of(vec![JType::BOOLEAN], nested);
        assert!(!run("constant locals", &mut unit, h));
        // Beside an `int` branch the conditional stays an `int`: inlined.
        let mut unit = unit_of(vec![JType::CHAR], char_plus_one(int(9)));
        assert!(run("constant locals", &mut unit, h));
        let java = java(h, &unit);
        assert!(java.contains("return z ? 'A' + 1 : 9;"), "{java}");
    });
}

/// `boolean z = <lit>; int i = 0; <loop over z and i> return "y";` in
/// `constants(I)Ljava/lang/String;` (`z` local 1, `i` local 2).
fn loop_unit(h: &Hand<'_>, lit: bool, the_loop: Stmt) -> UnitAst {
    let m = h.m("Ltx/Shapes;->constants(I)Ljava/lang/String;");
    let stmts = vec![
        declare(1, lit_bool(lit)),
        declare(2, int(0)),
        the_loop,
        Stmt::Return(Some(h.s("y"))),
    ];
    h.unit(
        m,
        MethodKind::Static,
        h.string(),
        vec![JType::INT],
        vec![JType::BOOLEAN, JType::INT],
        stmts,
    )
}

/// `if (z) break;`, `z` local 1.
fn exit_test() -> Stmt {
    Stmt::If {
        cond: local(1, JType::BOOLEAN),
        then: vec![Stmt::Break(None)],
        else_: vec![],
    }
}

#[test]
fn a_constant_exit_test_of_a_while_true_loop_stays() {
    with_shapes("constant_locals_exit_test", |h| {
        let i = || local(2, JType::INT);
        // boolean z = true; while (true) { if (z) break; i++; }: the loop conditions pass
        // would make `while (!true) { i++; }`, whose body javac rejects as unreachable.
        let leading = Stmt::While {
            cond: lit_bool(true),
            body: vec![exit_test(), inc(i())],
            label: None,
        };
        let mut unit = loop_unit(h, true, leading.clone());
        assert!(!run("constant locals", &mut unit, h));
        let mut unit = loop_unit(h, true, leading);
        run_all_tidy(&mut unit, h);
        let out = java(h, &unit);
        assert!(!out.contains("while (false)"), "{out}");
        assert!(!out.contains("while (!true)"), "{out}");
        assert!(out.contains("boolean z = true;"), "{out}");
        // The trailing test: `do { i++; } while (!false);` would make `return "y";`
        // unreachable.
        let trailing = Stmt::While {
            cond: lit_bool(true),
            body: vec![inc(i()), exit_test()],
            label: None,
        };
        let mut unit = loop_unit(h, false, trailing.clone());
        assert!(!run("constant locals", &mut unit, h));
        let mut unit = loop_unit(h, false, trailing);
        run_all_tidy(&mut unit, h);
        let out = java(h, &unit);
        assert!(!out.contains("while (true);"), "{out}");
        assert!(out.contains("return \"y\";"), "{out}");
        // An `if` that does not lead the body yet: the declaration before it is removed.
        let m = h.m("Ltx/Shapes;->constants(I)Ljava/lang/String;");
        let inner = vec![
            declare(2, int(0)),
            Stmt::While {
                cond: lit_bool(true),
                body: vec![declare(1, lit_bool(true)), exit_test(), inc(i())],
                label: None,
            },
            Stmt::Return(Some(h.s("y"))),
        ];
        let mut unit = h.unit(
            m,
            MethodKind::Static,
            h.string(),
            vec![JType::INT],
            vec![JType::BOOLEAN, JType::INT],
            inner,
        );
        assert!(!run("constant locals", &mut unit, h));
        // Outside a loop, an `if` condition may become a constant (`if (true)` completes
        // normally whatever its branch does, JLS §14.22).
        let top = vec![
            declare(1, lit_bool(true)),
            Stmt::If {
                cond: local(1, JType::BOOLEAN),
                then: vec![Stmt::Return(Some(h.s("x")))],
                else_: vec![],
            },
            Stmt::Return(Some(h.s("y"))),
        ];
        let mut unit = h.unit(
            m,
            MethodKind::Static,
            h.string(),
            vec![JType::INT],
            vec![JType::BOOLEAN],
            top,
        );
        assert!(run("constant locals", &mut unit, h));
        let out = java(h, &unit);
        assert!(out.contains("if (true) {"), "{out}");
    });
}

#[test]
fn a_true_constant_in_a_do_while_condition_stays() {
    with_shapes("constant_locals_do_while", |h| {
        // boolean z = true; do { i++; } while (z); return "y";: `while (true)` would make
        // the `return` unreachable.
        let the_loop = Stmt::DoWhile {
            body: vec![inc(local(2, JType::INT))],
            cond: local(1, JType::BOOLEAN),
            label: None,
        };
        let mut unit = loop_unit(h, true, the_loop);
        assert!(!run("constant locals", &mut unit, h));
    });
}

#[test]
fn a_constant_local_an_anonymous_class_captures_stays() {
    with_shapes("constant_locals_capture", |h| {
        let m = h.m("Ltx/Shapes;->flags()V");
        let f = |name: &str| {
            field(
                h,
                Some(this(h)),
                &format!("Ltx/Shapes;->{name}:Z"),
                JType::BOOLEAN,
            )
        };
        // A class of the unit stands for an anonymous class created in the body, whose
        // method captures the local.
        let flags_ty = h.ty("Ltx/Flags;");
        let flags_id = h.program.class_id(flags_ty).unwrap();
        let creation = Expr::synth(
            ExprKind::New {
                outer: None,
                ty: JType::class(flags_ty),
                ctor: Some(h.m("Ltx/Flags;-><init>()V")),
                args: vec![],
                body: Some(flags_id),
            },
            JType::class(flags_ty),
        );
        let stmts = vec![
            declare(0, lit_bool(true)),
            assign(f("pa"), local(0, JType::BOOLEAN)),
            Stmt::Expr(creation),
        ];
        let mut unit = h.unit(
            m,
            MethodKind::Instance,
            JType::VOID,
            vec![],
            vec![JType::BOOLEAN],
            stmts,
        );
        let mut anon = dexrs_ast::ClassAst::new(flags_id, flags_ty, AccessFlags::NONE);
        let fun = h.m("Ltx/Flags;->fn()V");
        let mut am = MethodAst::new(fun, MethodKind::Instance, AccessFlags::PUBLIC, JType::VOID);
        let mut captured = LocalDecl::var(JType::BOOLEAN);
        captured.role = LocalRole::Captured(LocalId(0));
        am.body.add_local(captured);
        anon.members.push(MemberAst::Method(am));
        unit.classes.push(anon);
        assert!(!run("constant locals", &mut unit, h));
    });
}

// ---------------------------------------------------------------------------------------
// Boolean values

#[test]
fn boolean_conditionals_and_comparisons_with_literals_fold() {
    with_shapes("boolean_values", |h| {
        let m = h.m("Ltx/Shapes;->eqTrue(ZZ)Z");
        let z = || local(0, JType::BOOLEAN);
        let y = || local(1, JType::BOOLEAN);
        let b = JType::BOOLEAN;
        let stmts = vec![
            declare(
                2,
                cond(
                    bin(JBinOp::Gt, int(1), local(3, JType::INT), b.clone()),
                    lit_bool(true),
                    lit_bool(false),
                    b.clone(),
                ),
            ),
            declare(4, cond(z(), lit_bool(false), lit_bool(true), b.clone())),
            declare(5, bin(JBinOp::Eq, z(), lit_bool(true), b.clone())),
            declare(6, bin(JBinOp::Ne, lit_bool(true), y(), b.clone())),
            declare(7, bin(JBinOp::Eq, y(), lit_bool(false), b.clone())),
            declare(8, bin(JBinOp::Ne, z(), lit_bool(false), b.clone())),
            declare(9, not(not(y()))),
            Stmt::Return(Some(local(2, b.clone()))),
        ];
        let vars = vec![
            b.clone(),
            JType::INT,
            b.clone(),
            b.clone(),
            b.clone(),
            b.clone(),
            b.clone(),
            b,
        ];
        let mut unit = h.unit(
            m,
            MethodKind::Static,
            JType::BOOLEAN,
            vec![JType::BOOLEAN, JType::BOOLEAN],
            vars,
            stmts,
        );
        method_of(&mut unit)
            .body
            .stmts
            .insert(0, declare(3, int(0)));
        assert!(run("boolean values", &mut unit, h));
        let java = java(h, &unit);
        let lines = lines_of(&java, "boolean eqTrue(");
        assert_eq!(
            lines[1..8],
            [
                "boolean z3 = 1 > i;",
                "boolean z4 = !z;",
                "boolean z5 = z;",
                "boolean z6 = !z2;",
                "boolean z7 = !z2;",
                "boolean z8 = z;",
                "boolean z9 = z2;",
            ],
            "{java}"
        );
    });
}

#[test]
fn boolean_values_leave_boxed_operands_alone() {
    with_shapes("boolean_values_boxed", |h| {
        let m = h.m("Ltx/Shapes;->boxedFlag(Ljava/lang/Boolean;)Z");
        let boxed = h.class("Ljava/lang/Boolean;");
        let b = JType::BOOLEAN;
        // A Boolean unboxes, which may throw: `B == true`, `B ? true : false` and `!!B` stay.
        let stmts = vec![
            declare(
                1,
                bin(
                    JBinOp::Eq,
                    local(0, boxed.clone()),
                    lit_bool(true),
                    b.clone(),
                ),
            ),
            declare(
                2,
                cond(
                    local(0, boxed.clone()),
                    lit_bool(true),
                    lit_bool(false),
                    b.clone(),
                ),
            ),
            declare(3, not(not(local(0, boxed.clone())))),
            Stmt::Return(Some(local(1, b.clone()))),
        ];
        let mut unit = h.unit(
            m,
            MethodKind::Static,
            b.clone(),
            vec![boxed],
            vec![b.clone(), b.clone(), b],
            stmts,
        );
        assert!(!run("boolean values", &mut unit, h));
    });
}

// ---------------------------------------------------------------------------------------
// Negations

#[test]
fn negated_comparisons_flip_for_integral_operands_and_any_equality() {
    with_shapes("negations", |h| {
        let m = h.m("Ltx/Shapes;->signs(IJDF)J");
        let b = JType::BOOLEAN;
        let i = || local(0, JType::INT);
        let j = || local(1, JType::LONG);
        let d = || local(2, JType::DOUBLE);
        let stmts = vec![
            declare(4, not(bin(JBinOp::Lt, i(), int(3), b.clone()))),
            declare(
                5,
                not(bin(
                    JBinOp::Le,
                    j(),
                    lit(dexrs_ast::Literal::Long(9), JType::LONG),
                    b.clone(),
                )),
            ),
            declare(
                6,
                not(bin(
                    JBinOp::Eq,
                    d(),
                    lit(dexrs_ast::Literal::double(1.5), JType::DOUBLE),
                    b.clone(),
                )),
            ),
            declare(
                7,
                not(bin(
                    JBinOp::Ne,
                    i(),
                    lit(dexrs_ast::Literal::Char(97), JType::CHAR),
                    b.clone(),
                )),
            ),
            Stmt::Return(Some(j())),
        ];
        let mut unit = h.unit(
            m,
            MethodKind::Static,
            JType::LONG,
            vec![JType::INT, JType::LONG, JType::DOUBLE, JType::FLOAT],
            vec![b.clone(), b.clone(), b.clone(), b],
            stmts,
        );
        assert!(run("negations", &mut unit, h));
        let java = java(h, &unit);
        let lines = lines_of(&java, "long signs(");
        assert_eq!(
            lines[..4],
            [
                "boolean z = i >= 3;",
                "boolean z2 = j > 9L;",
                "boolean z3 = d != 1.5d;",
                "boolean z4 = i == 'a';",
            ],
            "{java}"
        );
    });
}

#[test]
fn negated_floating_point_order_comparisons_stay() {
    with_shapes("negations_floating", |h| {
        let m = h.m("Ltx/Shapes;->signs(IJDF)J");
        let b = JType::BOOLEAN;
        let stmts = vec![
            declare(
                4,
                not(bin(
                    JBinOp::Lt,
                    local(2, JType::DOUBLE),
                    lit(dexrs_ast::Literal::double(1.0), JType::DOUBLE),
                    b.clone(),
                )),
            ),
            declare(
                5,
                not(bin(
                    JBinOp::Ge,
                    local(3, JType::FLOAT),
                    local(3, JType::FLOAT),
                    b.clone(),
                )),
            ),
            Stmt::Return(Some(local(1, JType::LONG))),
        ];
        let mut unit = h.unit(
            m,
            MethodKind::Static,
            JType::LONG,
            vec![JType::INT, JType::LONG, JType::DOUBLE, JType::FLOAT],
            vec![b.clone(), b],
            stmts,
        );
        assert!(!run("negations", &mut unit, h));
    });
}

// ---------------------------------------------------------------------------------------
// Arithmetic signs

#[test]
fn negative_literal_operands_lose_their_sign() {
    with_shapes("arithmetic_signs", |h| {
        let m = h.m("Ltx/Shapes;->signs(IJDF)J");
        let stmts = vec![
            declare(
                4,
                bin(JBinOp::Add, local(0, JType::INT), int(-3), JType::INT),
            ),
            declare(
                5,
                bin(
                    JBinOp::Sub,
                    local(1, JType::LONG),
                    lit(dexrs_ast::Literal::Long(-5), JType::LONG),
                    JType::LONG,
                ),
            ),
            declare(
                6,
                bin(
                    JBinOp::Add,
                    local(2, JType::DOUBLE),
                    lit(dexrs_ast::Literal::double(-0.5), JType::DOUBLE),
                    JType::DOUBLE,
                ),
            ),
            declare(
                7,
                bin(
                    JBinOp::Add,
                    local(3, JType::FLOAT),
                    neg(lit(dexrs_ast::Literal::float(2.5), JType::FLOAT)),
                    JType::FLOAT,
                ),
            ),
            declare(
                8,
                bin(
                    JBinOp::Add,
                    local(2, JType::DOUBLE),
                    lit(dexrs_ast::Literal::double(-0.0), JType::DOUBLE),
                    JType::DOUBLE,
                ),
            ),
            Stmt::Return(Some(local(5, JType::LONG))),
        ];
        let mut unit = h.unit(
            m,
            MethodKind::Static,
            JType::LONG,
            vec![JType::INT, JType::LONG, JType::DOUBLE, JType::FLOAT],
            vec![
                JType::INT,
                JType::LONG,
                JType::DOUBLE,
                JType::FLOAT,
                JType::DOUBLE,
            ],
            stmts,
        );
        assert!(run("arithmetic signs", &mut unit, h));
        let java = java(h, &unit);
        let lines = lines_of(&java, "long signs(");
        assert_eq!(
            lines[..5],
            [
                "int i2 = i - 3;",
                "long j2 = j + 5L;",
                "double d2 = d - 0.5d;",
                "float f2 = f - 2.5f;",
                "double d3 = d - 0.0d;",
            ],
            "{java}"
        );
    });
}

#[test]
fn concatenations_and_unsigned_extremes_keep_their_sign() {
    with_shapes("arithmetic_signs_kept", |h| {
        let m = h.m("Ltx/Shapes;->constants(I)Ljava/lang/String;");
        let s = h.string();
        let stmts = vec![
            declare(1, bin(JBinOp::Add, h.s("n"), int(-1), s.clone())),
            declare(
                2,
                bin(JBinOp::Add, local(0, JType::INT), int(i32::MIN), JType::INT),
            ),
            Stmt::Return(Some(local(1, s.clone()))),
        ];
        let mut unit = h.unit(
            m,
            MethodKind::Static,
            s.clone(),
            vec![JType::INT],
            vec![s, JType::INT],
            stmts,
        );
        assert!(!run("arithmetic signs", &mut unit, h));
        let java = java(h, &unit);
        assert!(java.contains("String str = \"n\" + -1;"), "{java}");
    });
}

#[test]
fn products_lose_the_sign_of_their_negative_literal() {
    // Plugin run P4c: `x + -k * y` is `x - k * y`, `x - -k * y` is `x + k * y`, and the
    // same for a quotient or a remainder led by the negative literal.
    with_shapes("arithmetic_signs_products", |h| {
        let m = h.m("Ltx/Shapes;->signs(IJDF)J");
        let i = || local(0, JType::INT);
        let j = || local(1, JType::LONG);
        let d = || local(2, JType::DOUBLE);
        let f = || local(3, JType::FLOAT);
        let stmts = vec![
            declare(
                4,
                bin(
                    JBinOp::Add,
                    i(),
                    bin(JBinOp::Mul, int(-3), i(), JType::INT),
                    JType::INT,
                ),
            ),
            declare(
                5,
                bin(
                    JBinOp::Sub,
                    j(),
                    bin(
                        JBinOp::Mul,
                        lit(dexrs_ast::Literal::Long(-5), JType::LONG),
                        j(),
                        JType::LONG,
                    ),
                    JType::LONG,
                ),
            ),
            declare(
                6,
                bin(
                    JBinOp::Add,
                    d(),
                    bin(
                        JBinOp::Div,
                        lit(dexrs_ast::Literal::double(-1.5), JType::DOUBLE),
                        d(),
                        JType::DOUBLE,
                    ),
                    JType::DOUBLE,
                ),
            ),
            declare(
                7,
                bin(
                    JBinOp::Sub,
                    f(),
                    bin(
                        JBinOp::Rem,
                        lit(dexrs_ast::Literal::float(-2.0), JType::FLOAT),
                        f(),
                        JType::FLOAT,
                    ),
                    JType::FLOAT,
                ),
            ),
            // A negated literal, and a float product in a double sum (widening a float to a
            // double commutes with its negation).
            declare(
                8,
                bin(
                    JBinOp::Add,
                    j(),
                    bin(
                        JBinOp::Mul,
                        neg(lit(dexrs_ast::Literal::Long(7), JType::LONG)),
                        j(),
                        JType::LONG,
                    ),
                    JType::LONG,
                ),
            ),
            declare(
                9,
                bin(
                    JBinOp::Add,
                    d(),
                    bin(
                        JBinOp::Mul,
                        lit(dexrs_ast::Literal::float(-2.5), JType::FLOAT),
                        f(),
                        JType::FLOAT,
                    ),
                    JType::DOUBLE,
                ),
            ),
            Stmt::Return(Some(local(5, JType::LONG))),
        ];
        let mut unit = h.unit(
            m,
            MethodKind::Static,
            JType::LONG,
            vec![JType::INT, JType::LONG, JType::DOUBLE, JType::FLOAT],
            vec![
                JType::INT,
                JType::LONG,
                JType::DOUBLE,
                JType::FLOAT,
                JType::LONG,
                JType::DOUBLE,
            ],
            stmts,
        );
        assert!(run("arithmetic signs", &mut unit, h));
        let java = java(h, &unit);
        let lines = lines_of(&java, "long signs(");
        assert_eq!(
            lines[..6],
            [
                "int i2 = i - 3 * i;",
                "long j2 = j + 5L * j;",
                "double d2 = d - 1.5d / d;",
                "float f2 = f + 2.0f % f;",
                "long j3 = j - 7L * j;",
                "double d3 = d - 2.5f * f;",
            ],
            "{java}"
        );
        assert!(!run("arithmetic signs", &mut unit, h));
    });
}

#[test]
fn products_that_keep_their_sign() {
    with_shapes("arithmetic_signs_products_kept", |h| {
        let m = h.m("Ltx/Shapes;->signs(IJDF)J");
        let s = h.string();
        let i = || local(0, JType::INT);
        let j = || local(1, JType::LONG);
        let stmts = vec![
            // `+` may be a concatenation.
            declare(
                4,
                bin(
                    JBinOp::Add,
                    h.s("s"),
                    bin(JBinOp::Mul, int(-1), i(), JType::INT),
                    s.clone(),
                ),
            ),
            // The minimum value: `-(Integer.MIN_VALUE)` is itself, so (-k)/y is not -(k/y);
            // `Integer.MIN_VALUE` prints without a sign.
            declare(
                5,
                bin(
                    JBinOp::Add,
                    i(),
                    bin(JBinOp::Div, neg(int(i32::MIN)), i(), JType::INT),
                    JType::INT,
                ),
            ),
            declare(
                6,
                bin(
                    JBinOp::Sub,
                    i(),
                    bin(JBinOp::Rem, int(i32::MIN), i(), JType::INT),
                    JType::INT,
                ),
            ),
            // An int product in a long sum: -(2 * i) is not the negation of the widened
            // product when 2 * i is Integer.MIN_VALUE.
            declare(
                7,
                bin(
                    JBinOp::Add,
                    j(),
                    bin(JBinOp::Mul, int(-2), i(), JType::INT),
                    JType::LONG,
                ),
            ),
            // The literal is the right operand of the product.
            declare(
                8,
                bin(
                    JBinOp::Add,
                    i(),
                    bin(JBinOp::Mul, i(), int(-3), JType::INT),
                    JType::INT,
                ),
            ),
            Stmt::Return(Some(local(7, JType::LONG))),
        ];
        let mut unit = h.unit(
            m,
            MethodKind::Static,
            JType::LONG,
            vec![JType::INT, JType::LONG, JType::DOUBLE, JType::FLOAT],
            vec![s, JType::INT, JType::INT, JType::LONG, JType::INT],
            stmts,
        );
        assert!(!run("arithmetic signs", &mut unit, h));
    });
}

#[test]
fn constructor_argument_helpers_lose_their_signs_too() {
    // A `dexrs$arg` helper holds statements of a constructor's prologue (legalise rewrites
    // its body as a method's): the expression passes visit it, and leave a synthesised
    // method of any other name alone.
    with_shapes("arithmetic_signs_helper", |h| {
        let m = h.m("Ltx/Shapes;->signs(IJDF)J");
        let mut unit = h.unit(
            m,
            MethodKind::Static,
            JType::LONG,
            vec![JType::INT, JType::LONG, JType::DOUBLE, JType::FLOAT],
            vec![],
            vec![Stmt::Return(Some(local(1, JType::LONG)))],
        );
        for name in ["dexrs$arg$1", "dexrs$sneaky"] {
            let mut helper = dexrs_ast::SynthMethodAst::new(
                name.into(),
                dexrs_ast::MemberKey::Method(m),
                AccessFlags(AccessFlags::PRIVATE.0 | AccessFlags::STATIC.0),
                JType::INT,
            );
            let x = helper.body.add_local(LocalDecl::var(JType::INT)).unwrap();
            helper.body.stmts = vec![
                Stmt::Declare {
                    local: x,
                    init: Some(bin(JBinOp::Add, int(7), int(-1), JType::INT)),
                },
                Stmt::Return(Some(Expr::local(x, JType::INT))),
            ];
            unit.classes[0].members.push(MemberAst::Synth(helper));
        }
        assert!(run("arithmetic signs", &mut unit, h));
        let java = java(h, &unit);
        assert!(java.contains("int i = 7 - 1;"), "{java}");
        assert!(java.contains("int i = 7 + -1;"), "{java}");
    });
}

// ---------------------------------------------------------------------------------------
// Literal casts

#[test]
fn literal_casts_fold_and_let_constant_locals_inline_them() {
    // `float f2 = (float) 255; long j2 = (long) 4194304;` read twice each (hink's j5/a and
    // q5/j shapes): the casts fold to `255.0f` and `4194304L`, and the constant locals pass
    // then inlines them as it inlines any literal.
    with_shapes("literal_casts", |h| {
        let m = h.m("Ltx/Shapes;->signs(IJDF)J");
        let f2 = || local(4, JType::FLOAT);
        let j2 = || local(5, JType::LONG);
        let stmts = vec![
            declare(4, cast(JType::FLOAT, int(255))),
            declare(5, cast(JType::LONG, int(4_194_304))),
            Stmt::Return(Some(bin(
                JBinOp::Add,
                bin(JBinOp::Mul, local(1, JType::LONG), j2(), JType::LONG),
                cast(
                    JType::LONG,
                    bin(
                        JBinOp::Sub,
                        f2(),
                        bin(JBinOp::Mul, f2(), local(3, JType::FLOAT), JType::FLOAT),
                        JType::FLOAT,
                    ),
                ),
                JType::LONG,
            ))),
        ];
        let mut unit = h.unit(
            m,
            MethodKind::Static,
            JType::LONG,
            vec![JType::INT, JType::LONG, JType::DOUBLE, JType::FLOAT],
            vec![JType::FLOAT, JType::LONG],
            stmts,
        );
        run_all_tidy(&mut unit, h);
        let java = java(h, &unit);
        let lines = lines_of(&java, "long signs(");
        assert_eq!(
            lines,
            ["return j * 4194304L + (long) (255.0f - 255.0f * f);"],
            "{java}"
        );
    });
}

#[test]
fn literal_casts_narrow_as_java_does_and_leave_other_casts() {
    // `(byte) -21267` is the byte 0xED; `(int) 2147483648L` is Integer.MIN_VALUE; a cast of a
    // local and a cast to a reference type stay.
    with_shapes("literal_casts_kept", |h| {
        let m = h.m("Ltx/Shapes;->signs(IJDF)J");
        let object = h.class("Ljava/lang/Object;");
        let stmts = vec![
            declare(4, cast(JType::BYTE, int(-21_267))),
            declare(
                5,
                cast(
                    JType::INT,
                    lit(dexrs_ast::Literal::Long(2_147_483_648), JType::LONG),
                ),
            ),
            declare(6, cast(JType::INT, local(1, JType::LONG))),
            declare(7, cast(object, int(5))),
            Stmt::Return(Some(local(1, JType::LONG))),
        ];
        let mut unit = h.unit(
            m,
            MethodKind::Static,
            JType::LONG,
            vec![JType::INT, JType::LONG, JType::DOUBLE, JType::FLOAT],
            vec![
                JType::BYTE,
                JType::INT,
                JType::INT,
                h.class("Ljava/lang/Object;"),
            ],
            stmts,
        );
        assert!(run("literal casts", &mut unit, h));
        assert!(!run("literal casts", &mut unit, h));
        let java = java(h, &unit);
        let lines = lines_of(&java, "long signs(");
        assert_eq!(
            lines[..4],
            [
                "byte b = (byte) 0xED;",
                "int i2 = Integer.MIN_VALUE;",
                "int i3 = (int) j;",
                "Object obj = (Object) 5;",
            ],
            "{java}"
        );
    });
}

// ---------------------------------------------------------------------------------------
// Boxing (widened)

fn int_value(h: &Hand<'_>, recv: Expr) -> Expr {
    call(
        h.m("Ljava/lang/Integer;->intValue()I"),
        InvokeKind::Virtual,
        Some(recv),
        vec![],
        JType::INT,
    )
}

#[test]
fn widened_boxing_strips_compound_operands_and_rechecked_arguments() {
    with_shapes("boxing_widened", |h| {
        let m = h.m("Ltx/Shapes;->compound([ILjava/lang/Integer;)V");
        let integer = h.class("Ljava/lang/Integer;");
        let ints = JType::INT.array_of();
        let pick2 = h.m("Ltx/Shapes;->pick2(I)Ljava/lang/String;");
        let pick_over = h.m("Ltx/Shapes;->pickOver(I)Ljava/lang/String;");
        let elem = || index(local(0, ints.clone()), int(0), JType::INT);
        let compound = Expr::synth(
            ExprKind::Assign {
                target: Box::new(elem()),
                op: Some(JBinOp::Add),
                value: Box::new(int_value(h, local(1, integer.clone()))),
            },
            JType::INT,
        );
        let stmts = vec![
            Stmt::Expr(compound),
            // pick2(int) / pick2(String): pick2(d) still calls pick2(int).
            Stmt::Expr(call(
                pick2,
                InvokeKind::Static,
                None,
                vec![int_value(h, local(1, integer.clone()))],
                h.string(),
            )),
            // pickOver(int) / (long) / (Object): pickOver(d) would call pickOver(Object).
            Stmt::Expr(call(
                pick_over,
                InvokeKind::Static,
                None,
                vec![int_value(h, local(1, integer.clone()))],
                h.string(),
            )),
            // An unused unboxing is a null check.
            Stmt::Expr(int_value(h, local(1, integer.clone()))),
        ];
        let mut unit = h.unit(
            m,
            MethodKind::Static,
            JType::VOID,
            vec![ints, integer],
            vec![],
            stmts,
        );
        // The plain pass leaves the compound assignment and the overloaded calls.
        let lift = lift(h.program);
        let facts = h.facts(&lift);
        let mut plain = unit.clone();
        expr_common::hand::run("boxing", &mut plain, &facts);
        let plain_java = java(h, &plain);
        assert!(
            plain_java.contains("arr[0] += num.intValue();"),
            "{plain_java}"
        );
        assert!(
            plain_java.contains("pick2(num.intValue());"),
            "{plain_java}"
        );
        assert!(run("boxing (widened)", &mut unit, h));
        let java = java(h, &unit);
        assert_eq!(
            lines_of(&java, "void compound("),
            [
                "arr[0] += num;",
                "pick2(num);",
                "pickOver(num.intValue());",
                "num.intValue();"
            ],
            "{java}"
        );
    });
}

#[test]
fn widened_boxing_keeps_reference_comparisons_concatenations_and_list_remove() {
    with_shapes("boxing_widened_kept", |h| {
        let m = h.m("Ltx/Shapes;->removeAt(Ljava/util/List;Ljava/lang/Integer;)Ljava/lang/Object;");
        let integer = h.class("Ljava/lang/Integer;");
        let list = h.class("Ljava/util/List;");
        let object = h.class("Ljava/lang/Object;");
        let remove = h.m("Ljava/util/List;->remove(I)Ljava/lang/Object;");
        let s = h.string();
        let n = || local(1, integer.clone());
        let stmts = vec![
            // Two Integers compared: one unboxing stays.
            declare(
                2,
                bin(
                    JBinOp::Eq,
                    int_value(h, n()),
                    int_value(h, local(3, integer.clone())),
                    JType::BOOLEAN,
                ),
            ),
            // "" + i.intValue() would print "null" instead of throwing.
            declare(4, bin(JBinOp::Add, h.s(""), int_value(h, n()), s.clone())),
            // String s; s += i.intValue(): a concatenation.
            Stmt::Expr(Expr::synth(
                ExprKind::Assign {
                    target: Box::new(local(4, s.clone())),
                    op: Some(JBinOp::Add),
                    value: Box::new(int_value(h, n())),
                },
                s.clone(),
            )),
            // list.remove(i.intValue()): list.remove(i) calls remove(Object).
            Stmt::Return(Some(call(
                remove,
                InvokeKind::Interface,
                Some(local(0, list.clone())),
                vec![int_value(h, n())],
                object.clone(),
            ))),
        ];
        let first = declare(3, n());
        let mut unit = h.unit(
            m,
            MethodKind::Static,
            object,
            vec![list, integer.clone()],
            vec![JType::BOOLEAN, integer, s],
            stmts,
        );
        method_of(&mut unit).body.stmts.insert(0, first);
        run("boxing (widened)", &mut unit, h);
        let java = java(h, &unit);
        let lines = lines_of(&java, "Object removeAt(");
        assert!(
            lines
                .iter()
                .any(|l| l.contains("num.intValue() ==") || l.contains("== num2.intValue()")),
            "{java}"
        );
        assert!(
            lines.contains(&"String str = \"\" + num.intValue();".to_owned()),
            "{java}"
        );
        assert!(
            lines.contains(&"str += num.intValue();".to_owned()),
            "{java}"
        );
        assert!(
            lines.contains(&"return list.remove(num.intValue());".to_owned()),
            "{java}"
        );
    });
}

#[test]
fn widened_boxing_takes_number_unboxing_of_a_box_and_the_right_side_of_a_comparison() {
    with_shapes("boxing_widened_number", |h| {
        let m = h.m("Ltx/Shapes;->viaNumber(Ljava/lang/Number;Ljava/lang/Integer;)I");
        let integer = h.class("Ljava/lang/Integer;");
        let number = h.class("Ljava/lang/Number;");
        let long = h.class("Ljava/lang/Long;");
        let via_number = |recv: Expr| {
            call(
                h.m("Ljava/lang/Number;->intValue()I"),
                InvokeKind::Virtual,
                Some(recv),
                vec![],
                JType::INT,
            )
        };
        let stmts = vec![
            // R8 binds `num.intValue()` of an Integer to Number.intValue(): the unboxing.
            declare(
                2,
                bin(
                    JBinOp::Add,
                    via_number(local(1, integer.clone())),
                    int(1),
                    JType::INT,
                ),
            ),
            // On a Long it is a narrowing, not an unboxing: kept.
            declare(
                3,
                bin(
                    JBinOp::Add,
                    via_number(local(4, long.clone())),
                    int(1),
                    JType::INT,
                ),
            ),
            // On a Number it is no unboxing at all: kept.
            declare(
                5,
                bin(
                    JBinOp::Add,
                    via_number(local(0, number.clone())),
                    int(1),
                    JType::INT,
                ),
            ),
            // A primitive left side: the right side loses its unboxing.
            declare(
                6,
                bin(
                    JBinOp::Ne,
                    local(2, JType::INT),
                    int_value(h, local(1, integer.clone())),
                    JType::BOOLEAN,
                ),
            ),
            Stmt::Return(Some(local(2, JType::INT))),
        ];
        let first = declare(4, Expr::lit(dexrs_ast::Literal::Null, long.clone()));
        let mut unit = h.unit(
            m,
            MethodKind::Static,
            JType::INT,
            vec![number, integer],
            vec![JType::INT, JType::INT, long, JType::INT, JType::BOOLEAN],
            stmts,
        );
        method_of(&mut unit).body.stmts.insert(0, first);
        let mut plain = unit.clone();
        let lift = lift(h.program);
        let facts = h.facts(&lift);
        expr_common::hand::run("boxing", &mut plain, &facts);
        let plain_java = java(h, &plain);
        assert!(
            plain_java.contains("int i = num.intValue() + 1;"),
            "{plain_java}"
        );
        assert!(plain_java.contains("i != num.intValue()"), "{plain_java}");
        assert!(run("boxing (widened)", &mut unit, h));
        let java = java(h, &unit);
        let lines = lines_of(&java, "int viaNumber(");
        assert_eq!(
            lines[1..5],
            [
                "int i = num + 1;",
                "int i2 = obj.intValue() + 1;",
                "int i3 = number.intValue() + 1;",
                "boolean z = i != num;",
            ],
            "{java}"
        );
    });
}

// ---------------------------------------------------------------------------------------
// Array initialisers (widened)

#[test]
fn an_array_read_between_its_store_and_its_fills_is_not_folded() {
    with_shapes("array_init_read_between", |h| {
        let m = h.m("Ltx/Shapes;-><init>()V");
        let ints = JType::INT.array_of();
        let cells = || field(h, Some(this(h)), "Ltx/Shapes;->cells:[I", ints.clone());
        let create = Expr::synth(
            ExprKind::NewArray {
                ty: ints.clone(),
                dims: vec![int(2)],
                init: None,
            },
            ints.clone(),
        );
        let ctor = Stmt::CtorCall {
            kind: dexrs_ast::CtorKind::Super,
            outer: None,
            ctor: Some(h.m("Ljava/lang/Object;-><init>()V")),
            args: vec![],
            implicit: true,
        };
        let read = Expr::synth(ExprKind::ArrayLength(Box::new(cells())), JType::INT);
        let stmts = vec![
            ctor.clone(),
            declare(0, create.clone()),
            assign(cells(), local(0, ints.clone())),
            declare(1, read),
            assign(index(local(0, ints.clone()), int(0), JType::INT), int(1)),
            assign(
                index(local(0, ints.clone()), int(1), JType::INT),
                local(1, JType::INT),
            ),
        ];
        let mut unit = h.unit(
            m,
            MethodKind::Constructor,
            JType::VOID,
            vec![],
            vec![ints.clone(), JType::INT],
            stmts,
        );
        assert!(!run("array initialisers (widened)", &mut unit, h));
        // Without the read the stores fold into the creation, which then goes into the store.
        let stmts = vec![
            ctor,
            declare(0, create),
            assign(cells(), local(0, ints.clone())),
            assign(index(local(0, ints.clone()), int(0), JType::INT), int(1)),
            assign(index(local(0, ints.clone()), int(1), JType::INT), int(-2)),
        ];
        let mut unit = h.unit(
            m,
            MethodKind::Constructor,
            JType::VOID,
            vec![],
            vec![ints],
            stmts,
        );
        assert!(run("array initialisers (widened)", &mut unit, h));
        let java = java(h, &unit);
        assert!(java.contains("this.cells = new int[]{1, -2};"), "{java}");
    });
}

#[test]
fn a_static_array_filled_outside_its_class_initialiser_is_not_folded() {
    with_shapes("array_init_static_outside_clinit", |h| {
        let m = h.m("Ltx/Shapes;->bytes()V");
        let bytes = JType::BYTE.array_of();
        let field = || field(h, None, "Ltx/Shapes;->BYTES:[B", bytes.clone());
        let stmts = vec![
            assign(
                field(),
                Expr::synth(
                    ExprKind::NewArray {
                        ty: bytes.clone(),
                        dims: vec![int(1)],
                        init: None,
                    },
                    bytes.clone(),
                ),
            ),
            assign(
                index(field(), int(0), JType::BYTE),
                lit(dexrs_ast::Literal::Byte(-12), JType::BYTE),
            ),
        ];
        let mut unit = h.unit(m, MethodKind::Static, JType::VOID, vec![], vec![], stmts);
        assert!(!run("array initialisers (widened)", &mut unit, h));
        let java = java(h, &unit);
        assert!(java.contains("BYTES[0] = (byte) 0xF4;"), "{java}");
    });
}

#[test]
fn an_element_value_reading_a_local_the_array_was_published_into_is_not_folded() {
    with_shapes("array_init_alias_read", |h| {
        let m = h.m("Ltx/Shapes;->removeAt(Ljava/util/List;Ljava/lang/Integer;)Ljava/lang/Object;");
        let object = h.class("Ljava/lang/Object;");
        let objects = object.clone().array_of();
        let integer = h.class("Ljava/lang/Integer;");
        let list = h.class("Ljava/util/List;");
        let create = || {
            Expr::synth(
                ExprKind::NewArray {
                    ty: objects.clone(),
                    dims: vec![int(1)],
                    init: None,
                },
                objects.clone(),
            )
        };
        let unit_of = |vars: Vec<JType>, stmts: Vec<Stmt>| {
            h.unit(
                m,
                MethodKind::Static,
                object.clone(),
                vec![list.clone(), integer.clone()],
                vars,
                stmts,
            )
        };
        // Object[] a = new Object[1]; Object[] b = a; a[0] = b; return b;: folded, the
        // initialiser would read `b` before its declaration.
        let a = || local(2, objects.clone());
        let b = || local(3, objects.clone());
        let stmts = vec![
            declare(2, create()),
            declare(3, a()),
            assign(index(a(), int(0), object.clone()), b()),
            Stmt::Return(Some(b())),
        ];
        let mut unit = unit_of(vec![objects.clone(), objects.clone()], stmts);
        assert!(!run("array initialisers (widened)", &mut unit, h));
        // Object o = num; Object[] a = new Object[1]; o = a; a[0] = o; return o;: folded,
        // element 0 would be `num` instead of the array.
        let o = || local(2, object.clone());
        let a = || local(3, objects.clone());
        let stmts = vec![
            declare(2, local(1, integer.clone())),
            declare(3, create()),
            assign(o(), a()),
            assign(index(a(), int(0), object.clone()), o()),
            Stmt::Return(Some(o())),
        ];
        let mut unit = unit_of(vec![object.clone(), objects.clone()], stmts);
        assert!(!run("array initialisers (widened)", &mut unit, h));
        // A value that reads neither: folded.
        let a = || local(2, objects.clone());
        let stmts = vec![
            declare(2, create()),
            declare(3, a()),
            assign(
                index(a(), int(0), object.clone()),
                local(1, integer.clone()),
            ),
            Stmt::Return(Some(b())),
        ];
        let mut unit = unit_of(vec![objects.clone(), objects.clone()], stmts);
        assert!(run("array initialisers (widened)", &mut unit, h));
        let java = java(h, &unit);
        assert!(java.contains("new Object[]{num}"), "{java}");
    });
}

/// `new T[n]` of element type `elem`.
fn new_array(elem: &JType, n: i32) -> Expr {
    let ty = elem.clone().array_of();
    Expr::synth(
        ExprKind::NewArray {
            ty: ty.clone(),
            dims: vec![int(n)],
            init: None,
        },
        ty,
    )
}

#[test]
fn large_creations_no_store_fills_cost_the_widened_pass_no_budget() {
    with_shapes("array_init_large_creations", |h| {
        let ints = JType::INT.array_of();
        let cells = || field(h, Some(this(h)), "Ltx/Shapes;->cells:[I", ints.clone());
        let ctor = Stmt::CtorCall {
            kind: dexrs_ast::CtorKind::Super,
            outer: None,
            ctor: Some(h.m("Ljava/lang/Object;-><init>()V")),
            args: vec![],
            implicit: true,
        };
        // A field of `this` in a constructor (2^31 - 16, 2^20 and 65,536 elements), and a
        // local published into another local (2^31 - 16), none filled.
        let stmts = vec![
            ctor,
            assign(cells(), new_array(&JType::INT, 0x7FFF_FFF0)),
            assign(cells(), new_array(&JType::INT, 1 << 20)),
            assign(cells(), new_array(&JType::INT, 65_536)),
            declare(0, new_array(&JType::INT, 0x7FFF_FFF0)),
            declare(1, local(0, ints.clone())),
            assign(cells(), local(1, ints.clone())),
        ];
        let mut unit = h.unit(
            h.m("Ltx/Shapes;-><init>()V"),
            MethodKind::Constructor,
            JType::VOID,
            vec![],
            vec![ints.clone(), ints.clone()],
            stmts,
        );
        let mut fuel = Fuel::new(1_000);
        assert!(!run_on(
            "array initialisers (widened)",
            &mut unit,
            h,
            &mut fuel
        ));
        assert!(!fuel.is_exhausted());
        assert!(fuel.remaining() > 500, "{}", fuel.remaining());
        // A static field initialiser of 50,000,000 elements whose static block stores two.
        let longs = JType::LONG.array_of();
        let table = || field(h, None, "Ltx/Shapes;->TABLE:[J", longs.clone());
        let long = |v: i64| lit(dexrs_ast::Literal::Long(v), JType::LONG);
        let stmts = vec![
            assign(index(table(), int(0), JType::LONG), long(1)),
            assign(index(table(), int(1), JType::LONG), long(2)),
        ];
        let mut unit = h.unit(
            h.m("Ltx/Shapes;-><clinit>()V"),
            MethodKind::StaticInit,
            JType::VOID,
            vec![],
            vec![],
            stmts,
        );
        let mut fd = dexrs_ast::FieldAst::new(
            h.f("Ltx/Shapes;->TABLE:[J"),
            AccessFlags::STATIC,
            longs.clone(),
        );
        fd.init = Some(new_array(&JType::LONG, 50_000_000));
        unit.classes[0].members.insert(0, MemberAst::Field(fd));
        let mut fuel = Fuel::new(1_000);
        assert!(!run_on(
            "array initialisers (widened)",
            &mut unit,
            h,
            &mut fuel
        ));
        assert!(!fuel.is_exhausted());
        assert!(fuel.remaining() > 500, "{}", fuel.remaining());
    });
}

/// A static field `f` of type `int[]` with initialiser `init` (a made-up field id: the
/// static-initialiser shape of the widened pass looks no field up).
fn static_ints(id: u32, init: Option<Expr>) -> MemberAst {
    let mut fd = dexrs_ast::FieldAst::new(
        dexrs_model::FieldId(id),
        AccessFlags::STATIC,
        JType::INT.array_of(),
    );
    fd.init = init;
    MemberAst::Field(fd)
}

/// A read of static field `id` (made up) of type `int[]`.
fn static_read(id: u32) -> Expr {
    Expr::synth(
        ExprKind::Field {
            obj: None,
            field: dexrs_model::FieldId(id),
        },
        JType::INT.array_of(),
    )
}

/// The initialiser of field member `i` of `unit`'s class.
fn init_of(unit: &UnitAst, i: usize) -> &Expr {
    match &unit.classes[0].members[i] {
        MemberAst::Field(f) => f.init.as_ref().unwrap(),
        m => panic!("{m:?}"),
    }
}

/// The elements of `new T[]{..}` `e` as `int` literals.
fn int_elements(e: &Expr) -> Vec<i32> {
    match &e.kind {
        ExprKind::NewArray { init: Some(v), .. } => v
            .iter()
            .map(|x| match &x.kind {
                ExprKind::Lit(dexrs_ast::Literal::Int(i)) => *i,
                k => panic!("{k:?}"),
            })
            .collect(),
        k => panic!("not an initialiser: {k:?}"),
    }
}

#[test]
fn the_static_block_folds_direct_and_aliased_stores_and_stops_where_the_old_scan_stopped() {
    with_shapes("array_init_static_scan", |h| {
        let clinit = h.m("Ltx/Shapes;-><clinit>()V");
        let take = h.m("Ltx/Shapes;->take(Ljava/lang/Object;)Ljava/lang/String;");
        let ints = JType::INT.array_of();
        let store = |arr: Expr, j: i32, v: i32| assign(index(arr, int(j), JType::INT), int(v));
        // f1[0] = 1; f1[1] = 2; int[] a = f2; a[0] = 3; int[] c = f3; c[0] = 4; f4[0] = 5;
        // take(c);: f1 and f2 fold (a goes with its stores), f3 folds and `c` stays, read by
        // `take(c)`; the scan stops there, so f4 keeps its store.
        let stmts = vec![
            store(static_read(1), 0, 1),
            store(static_read(1), 1, 2),
            declare(0, static_read(2)),
            store(local(0, ints.clone()), 0, 3),
            declare(1, static_read(3)),
            store(local(1, ints.clone()), 0, 4),
            store(static_read(4), 0, 5),
            Stmt::Expr(call(
                take,
                InvokeKind::Static,
                None,
                vec![local(1, ints.clone())],
                h.string(),
            )),
        ];
        let mut unit = h.unit(
            clinit,
            MethodKind::StaticInit,
            JType::VOID,
            vec![],
            vec![ints.clone(), ints.clone()],
            stmts,
        );
        let fields = [
            static_ints(1, Some(new_array(&JType::INT, 2))),
            static_ints(2, Some(new_array(&JType::INT, 1))),
            static_ints(3, Some(new_array(&JType::INT, 1))),
            static_ints(4, Some(new_array(&JType::INT, 1))),
        ];
        for (i, f) in fields.into_iter().enumerate() {
            unit.classes[0].members.insert(i, f);
        }
        assert!(run("array initialisers (widened)", &mut unit, h));
        assert_eq!(int_elements(init_of(&unit, 0)), [1, 2]);
        assert_eq!(int_elements(init_of(&unit, 1)), [3]);
        assert_eq!(int_elements(init_of(&unit, 2)), [4]);
        assert!(matches!(
            init_of(&unit, 3).kind,
            ExprKind::NewArray { init: None, .. }
        ));
        let left = body(&unit);
        assert_eq!(left.len(), 3, "{left:?}");
        assert!(matches!(&left[0], Stmt::Declare { local, init: Some(_) } if *local == LocalId(1)));
        // A static field whose initialiser is not inert lies between g1 and the block: g2
        // (after it) folds, g1 does not.
        let stmts = vec![store(static_read(12), 0, 7), store(static_read(10), 0, 8)];
        let mut unit = h.unit(
            clinit,
            MethodKind::StaticInit,
            JType::VOID,
            vec![],
            vec![],
            stmts,
        );
        let effect = call(take, InvokeKind::Static, None, vec![h.s("x")], h.string());
        let fields = [
            static_ints(10, Some(new_array(&JType::INT, 1))),
            {
                let mut fd = dexrs_ast::FieldAst::new(
                    dexrs_model::FieldId(11),
                    AccessFlags::STATIC,
                    h.string(),
                );
                fd.init = Some(effect);
                MemberAst::Field(fd)
            },
            static_ints(12, Some(new_array(&JType::INT, 1))),
        ];
        for (i, f) in fields.into_iter().enumerate() {
            unit.classes[0].members.insert(i, f);
        }
        assert!(run("array initialisers (widened)", &mut unit, h));
        assert_eq!(int_elements(init_of(&unit, 2)), [7]);
        assert!(matches!(
            init_of(&unit, 0).kind,
            ExprKind::NewArray { init: None, .. }
        ));
        assert_eq!(body(&unit).len(), 1);
    });
}

#[test]
fn a_static_block_filling_many_fields_folds_them_all_on_linear_fuel() {
    with_shapes("array_init_many_statics", |h| {
        // 20,000 static `int[]` fields of one element each, and a static block that stores
        // each one's element: one scan of the block, fuel linear in the class.
        const F: u32 = 20_000;
        let stmts: Vec<Stmt> = (0..F)
            .map(|k| {
                assign(
                    index(static_read(k), int(0), JType::INT),
                    int(i32::try_from(k).unwrap()),
                )
            })
            .collect();
        let mut unit = h.unit(
            h.m("Ltx/Shapes;-><clinit>()V"),
            MethodKind::StaticInit,
            JType::VOID,
            vec![],
            vec![],
            stmts,
        );
        let method = unit.classes[0].members.pop().unwrap();
        unit.classes[0].members = (0..F)
            .map(|k| static_ints(k, Some(new_array(&JType::INT, 1))))
            .collect();
        unit.classes[0].members.push(method);
        let mut fuel = Fuel::new(10 * u64::from(F));
        assert!(run_on(
            "array initialisers (widened)",
            &mut unit,
            h,
            &mut fuel
        ));
        assert!(!fuel.is_exhausted());
        for k in 0..F {
            let k = usize::try_from(k).unwrap();
            assert_eq!(int_elements(init_of(&unit, k)), [i32::try_from(k).unwrap()]);
        }
        let MemberAst::Method(m) = unit.classes[0].members.last().unwrap() else {
            panic!("no method");
        };
        assert!(m.body.stmts.is_empty());
        assert!(m.hidden.is_some());
    });
}
