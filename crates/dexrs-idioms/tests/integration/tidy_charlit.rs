//! The char literals pass (`docs/DECOMPILE.md` §8.1, readability run R1): an `int` literal
//! of a `char` value becomes a `char` literal where a `char` operand or slot meets it.
//!
//! Two kinds of tests:
//!
//! - **Hand-built bodies** (the methods `host` and `hostChar` of
//!   `tests/data/tidy_charlit/hand`, re-declared with the body the test writes): per context a
//!   positive test and the negatives its condition excludes (arithmetic and `+=` operands,
//!   an `int` operand, a value that is no `char`, a `Character` box, a switch on an `int` and
//!   one with a label that does not fit, a conditional of two `int` literals, a call of
//!   `over(int)` beside `over(char)`, an `int` return, a `return` inside a lambda, an
//!   `int` field's initialiser, an enum constant's argument, an argument whose rewrite
//!   would pick another overload, a call whose overload set is incomplete). Each result is
//!   checked with `dexrs_ast::verify`, and a second run changes nothing.
//! - **Hostile bodies** with the driver's budget on a 2 MiB stack: deep receiver chains of
//!   calls with small `int` arguments (`int` and `char` parameters), deep nested
//!   conditionals (`int` and `char` arms), deep nested `char` arguments and a flat list of
//!   comparisons stay within 40 fuel units per node, two runs each.
//! - **Whole pipeline** over `tests/data/tidy_charlit/tidy_charlit.dex` (d8 release) and
//!   `tidy_charlit.debug.dex` (d8 debug), the Java of `tests/data/tidy_charlit/src`: what the
//!   decompiled members print with tidy on and off, then the recompilation of the output with
//!   javac and its execution against the original program (`cl.Chars.main` prints what every
//!   method computes, and classifies every `char` value against literals of each escape
//!   class: printable, quote, backslash, 0x0A, 0x0D, 0x00, 0x7F, non-ASCII, lone
//!   surrogates, the named escapes). A test that needs a JDK skips with the reason when there
//!   is none. Some of the printed assertions hold without the pass too (the base prints
//!   them): they are marked as regression guards; the hand-built bodies are the positives.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::print_stderr,
    clippy::indexing_slicing,
    clippy::too_many_lines,
    reason = "tests assert on inputs they built themselves"
)]

use super::expr_common;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;

use std::time::Instant;

use dexrs_ast::{
    Case, CaseLabel, ClassAst, Expr, ExprKind, FieldAst, JBinOp, JEnumConstant, JParam, JType,
    LambdaBody, Literal, LocalDecl, MemberAst, MethodAst, MethodKind, PrintContext, PrintOptions,
    Stmt, UnitAst, print_java,
};
use dexrs_container::Artifact;
use dexrs_decompile::{DecompileOptions, Hooks};
use dexrs_ir::Fuel;
use dexrs_model::{AccessFlags, ClassSet, InvokeKind, Program, Role};
use dexrs_testkit::ScratchDir;
use expr_common::hand::{Hand, bin, call, declare, index, int, lift, local};

// ---------------------------------------------------------------------------------------
// Hand-built bodies

const HOST: &str = "Lcl/Hand;->host(CILjava/lang/Character;Z)I";
const HOST_CHAR: &str = "Lcl/Hand;->hostChar(CI)C";
const PASS: &str = "char literals";

fn with_hand(test: &str, f: impl FnOnce(&Hand<'_>)) {
    expr_common::with_data("tidy_charlit/tidy_charlit_hand", test, |program| {
        let h = Hand::new(program, "Lcl/Hand;", BTreeMap::new());
        f(&h);
    });
}

/// Runs the char literals pass once over `unit`.
fn tidy(unit: &mut UnitAst, h: &Hand<'_>) -> bool {
    let lift = lift(h.program);
    let facts = h.facts(&lift);
    let pass = dexrs_idioms::tidy::passes()
        .into_iter()
        .find(|p| p.name() == PASS)
        .unwrap_or_else(|| panic!("pass {PASS}"));
    pass.run(unit, &facts, &mut Fuel::new(50_000_000))
}

/// Runs the pass, checks the result structurally, and checks that a second run is a no-op.
fn tidy_checked(unit: &mut UnitAst, h: &Hand<'_>) -> bool {
    let changed = tidy(unit, h);
    for m in &unit.classes[0].members {
        if let MemberAst::Method(m) = m {
            dexrs_ast::verify(&m.body, m.kind).unwrap_or_else(|e| panic!("{e}: {:#?}", m.body));
        }
    }
    assert!(
        !tidy(unit, h),
        "a second run changes nothing:\n{}",
        java(h, unit)
    );
    changed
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

/// The statements of the method declared on the line containing `head`, one trimmed line
/// each.
fn lines(java: &str, head: &str) -> Vec<String> {
    let start = java
        .find(head)
        .unwrap_or_else(|| panic!("no {head} in\n{java}"));
    java[start..]
        .lines()
        .skip(1)
        .take_while(|l| *l != "    }")
        .map(|l| l.trim().to_owned())
        .filter(|l| !l.is_empty())
        .collect()
}

/// The one method's statements.
fn body_of(unit: &UnitAst) -> &Vec<Stmt> {
    for m in &unit.classes[0].members {
        if let MemberAst::Method(m) = m {
            return &m.body.stmts;
        }
    }
    panic!("no method");
}

fn character(h: &Hand<'_>) -> JType {
    h.class("Ljava/lang/Character;")
}

/// `static int host(char c, int i, Character ch, boolean z)` with locals `vars` (numbered
/// from 4) and body `stmts`.
fn host(h: &Hand<'_>, vars: Vec<JType>, stmts: Vec<Stmt>) -> UnitAst {
    h.unit(
        h.m(HOST),
        MethodKind::Static,
        JType::INT,
        vec![JType::CHAR, JType::INT, character(h), JType::BOOLEAN],
        vars,
        stmts,
    )
}

/// `static char hostChar(char c, int i)` with locals `vars` (numbered from 2) and body
/// `stmts`.
fn host_char(h: &Hand<'_>, vars: Vec<JType>, stmts: Vec<Stmt>) -> UnitAst {
    h.unit(
        h.m(HOST_CHAR),
        MethodKind::Static,
        JType::CHAR,
        vec![JType::CHAR, JType::INT],
        vars,
        stmts,
    )
}

fn c0() -> Expr {
    local(0, JType::CHAR)
}

fn i1() -> Expr {
    local(1, JType::INT)
}

fn ret(e: Expr) -> Stmt {
    Stmt::Return(Some(e))
}

fn if_ret(cond: Expr, v: i32) -> Stmt {
    Stmt::If {
        cond,
        then: vec![ret(int(v))],
        else_: Vec::new(),
    }
}

fn cmp(op: JBinOp, l: Expr, r: Expr) -> Expr {
    bin(op, l, r, JType::BOOLEAN)
}

fn compound(target: Expr, op: Option<JBinOp>, value: Expr) -> Stmt {
    let ty = target.ty.clone();
    Stmt::Expr(Expr::synth(
        ExprKind::Assign {
            target: Box::new(target),
            op,
            value: Box::new(value),
        },
        ty,
    ))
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

fn labels(cases: &[Case]) -> Vec<&Literal> {
    cases
        .iter()
        .flat_map(|c| c.labels.iter())
        .map(|l| match l {
            CaseLabel::Lit(lit) => lit,
            CaseLabel::Enum(_) => panic!("an enum label"),
        })
        .collect()
}

#[test]
fn comparisons_with_a_char_operand_take_char_literals() {
    with_hand("comparisons_with_a_char_operand_take_char_literals", |h| {
        let ch = || local(2, character(h));
        let mut unit = host(
            h,
            Vec::new(),
            vec![
                if_ret(cmp(JBinOp::Eq, c0(), int(66)), 1),
                if_ret(cmp(JBinOp::Lt, int(97), c0()), 2),
                if_ret(cmp(JBinOp::Ge, c0(), int(0x80)), 3),
                if_ret(cmp(JBinOp::Ne, c0(), int(0)), 4),
                // A value that is no char, an int operand and a box stay.
                if_ret(cmp(JBinOp::Ne, c0(), int(-1)), 5),
                if_ret(cmp(JBinOp::Eq, c0(), int(70_000)), 6),
                if_ret(cmp(JBinOp::Eq, i1(), int(66)), 7),
                if_ret(cmp(JBinOp::Eq, ch(), int(66)), 8),
                // Arithmetic operands stay numeric, inside a comparison too.
                if_ret(
                    cmp(
                        JBinOp::Gt,
                        bin(JBinOp::Add, c0(), int(1), JType::INT),
                        int(66),
                    ),
                    9,
                ),
                ret(bin(JBinOp::Sub, c0(), int(48), JType::INT)),
            ],
        );
        assert!(tidy_checked(&mut unit, h));
        let j = java(h, &unit);
        assert_eq!(
            lines(&j, "int host("),
            [
                "if (c == 'B') {",
                "return 1;",
                "}",
                "if ('a' < c) {",
                "return 2;",
                "}",
                "if (c >= '\\u0080') {",
                "return 3;",
                "}",
                "if (c != '\\u0000') {",
                "return 4;",
                "}",
                "if (c != -1) {",
                "return 5;",
                "}",
                "if (c == 70000) {",
                "return 6;",
                "}",
                "if (i == 66) {",
                "return 7;",
                "}",
                "if (ch == 66) {",
                "return 8;",
                "}",
                "if (c + 1 > 66) {",
                "return 9;",
                "}",
                "return c - 48;",
            ],
            "{j}"
        );
    });
}

#[test]
fn bitwise_operands_beside_a_char_take_char_literals_before_hex() {
    with_hand(
        "bitwise_operands_beside_a_char_take_char_literals_before_hex",
        |h| {
            let sum = |a: Expr, b: Expr| bin(JBinOp::Add, a, b, JType::INT);
            let mut unit = host(
                h,
                Vec::new(),
                vec![ret(sum(
                    sum(
                        sum(
                            bin(JBinOp::Xor, c0(), int(116), JType::INT),
                            bin(JBinOp::And, int(0xFF), c0(), JType::INT),
                        ),
                        bin(JBinOp::Or, c0(), int(32), JType::INT),
                    ),
                    sum(
                        // An int operand keeps the hex form; a shift is no context.
                        bin(JBinOp::Xor, i1(), int(116), JType::INT),
                        bin(JBinOp::Shl, c0(), int(116), JType::INT),
                    ),
                ))],
            );
            assert!(tidy_checked(&mut unit, h));
            let j = java(h, &unit);
            assert_eq!(
                lines(&j, "int host("),
                ["return (c ^ 't') + ('ÿ' & c) + (c | ' ') + ((i ^ 0x74) + (c << 116));"],
                "{j}"
            );
        },
    );
}

#[test]
fn case_labels_of_a_char_switch_take_char_literals() {
    with_hand("case_labels_of_a_char_switch_take_char_literals", |h| {
        let case = |v: i32, r: i32| Case {
            labels: vec![CaseLabel::Lit(Literal::Int(v))],
            is_default: false,
            body: vec![ret(int(r))],
        };
        // The subject's expression type says `int`: the pass decides by the local's
        // declared type, `char`, and makes the labels char literals.
        let char_subject = Expr::local(dexrs_ast::LocalId(0), JType::INT);
        let mut unit = host(
            h,
            Vec::new(),
            vec![
                Stmt::Switch {
                    subject: char_subject.clone(),
                    cases: vec![case(97, 1), case(10, 2), case(0x5C, 3)],
                },
                // An int switch keeps its labels.
                Stmt::Switch {
                    subject: i1(),
                    cases: vec![case(97, 4)],
                },
                ret(int(0)),
            ],
        );
        assert!(tidy_checked(&mut unit, h));
        let body = body_of(&unit);
        let Stmt::Switch { cases, .. } = &body[0] else {
            panic!("{body:#?}")
        };
        assert_eq!(
            labels(cases),
            [&Literal::Char(97), &Literal::Char(10), &Literal::Char(0x5C)]
        );
        let Stmt::Switch { cases, .. } = &body[1] else {
            panic!("{body:#?}")
        };
        assert_eq!(labels(cases), [&Literal::Int(97)]);
        let j = java(h, &unit);
        assert!(j.contains("case 'a':"), "{j}");
        assert!(j.contains("case '\\\\':"), "{j}");
        assert!(j.contains("case 97:"), "{j}");

        // A label that does not fit a char leaves every label of the switch alone.
        let mut unit = host(
            h,
            Vec::new(),
            vec![
                Stmt::Switch {
                    subject: char_subject,
                    cases: vec![case(97, 1), case(70_000, 2)],
                },
                ret(int(0)),
            ],
        );
        assert!(!tidy_checked(&mut unit, h));
    });
}

#[test]
fn assignments_to_char_variables_take_char_literals() {
    with_hand("assignments_to_char_variables_take_char_literals", |h| {
        let d = || local(4, JType::CHAR);
        let arr = || local(5, JType::CHAR.array_of());
        let k = || local(6, JType::INT);
        let elem = || index(arr(), i1(), JType::CHAR);
        let mut unit = host(
            h,
            vec![JType::CHAR, JType::CHAR.array_of(), JType::INT],
            vec![
                declare(4, int(66)),
                declare(
                    5,
                    Expr::synth(
                        ExprKind::NewArray {
                            ty: JType::CHAR.array_of(),
                            dims: Vec::new(),
                            init: Some(vec![int(120), c0()]),
                        },
                        JType::CHAR.array_of(),
                    ),
                ),
                compound(d(), Some(JBinOp::Xor), int(116)),
                compound(d(), Some(JBinOp::And), int(0xFF)),
                compound(d(), None, int(10)),
                compound(elem(), Some(JBinOp::Xor), int(116)),
                compound(elem(), Some(JBinOp::Or), int(32)),
                // Arithmetic compound assignments and an int target stay.
                compound(d(), Some(JBinOp::Add), int(1)),
                compound(elem(), Some(JBinOp::Sub), int(48)),
                compound(d(), Some(JBinOp::Shl), int(1)),
                declare(6, int(66)),
                compound(k(), Some(JBinOp::Xor), int(116)),
                ret(bin(JBinOp::Add, d(), k(), JType::INT)),
            ],
        );
        assert!(tidy_checked(&mut unit, h));
        let j = java(h, &unit);
        assert_eq!(
            lines(&j, "int host("),
            [
                "char c2 = 'B';",
                "char[] arr = new char[]{'x', c};",
                "c2 ^= 't';",
                "c2 &= 'ÿ';",
                "c2 = '\\n';",
                "arr[i] ^= 't';",
                "arr[i] |= ' ';",
                "c2 += 1;",
                "arr[i] -= 48;",
                "c2 <<= 1;",
                "int i2 = 66;",
                "i2 ^= 0x74;",
                "return c2 + i2;",
            ],
            "{j}"
        );
    });
}

#[test]
fn returns_and_conditional_arms_of_char_type_take_char_literals() {
    with_hand(
        "returns_and_conditional_arms_of_char_type_take_char_literals",
        |h| {
            let z = || cmp(JBinOp::Eq, i1(), int(0));
            let mut unit = host_char(
                h,
                Vec::new(),
                vec![
                    if_ret(cmp(JBinOp::Gt, i1(), int(3)), 66),
                    ret(cond(z(), int(0x27), c0(), JType::CHAR)),
                ],
            );
            assert!(tidy_checked(&mut unit, h));
            let j = java(h, &unit);
            assert_eq!(
                lines(&j, "char hostChar("),
                [
                    "if (i > 3) {",
                    "return 'B';",
                    "}",
                    "return i == 0 ? '\\'' : c;",
                ],
                "{j}"
            );

            // An int method's return and a conditional of two int literals (type int, which
            // a char arm would change) stay; so does an arm beside a `Character`.
            let ch = local(2, character(h));
            let zz = local(3, JType::BOOLEAN);
            let mut unit = host(
                h,
                Vec::new(),
                vec![
                    if_ret(cmp(JBinOp::Eq, i1(), int(1)), 66),
                    Stmt::If {
                        cond: zz.clone(),
                        then: vec![ret(cond(zz.clone(), int(66), int(67), JType::INT))],
                        else_: Vec::new(),
                    },
                    ret(cond(zz, int(66), ch, JType::INT)),
                ],
            );
            assert!(!tidy_checked(&mut unit, h), "{}", java(h, &unit));
        },
    );
}

#[test]
fn char_arguments_take_char_literals_where_the_overload_stays() {
    with_hand(
        "char_arguments_take_char_literals_where_the_overload_stays",
        |h| {
            let str_ty = h.string();
            let st = |desc: &str, arg: Expr| {
                call(
                    h.m(desc),
                    InvokeKind::Static,
                    None,
                    vec![arg],
                    str_ty.clone(),
                )
            };
            let concat = |a: Expr, b: Expr| bin(JBinOp::Add, a, b, str_ty.clone());
            let mut unit = host(
                h,
                vec![str_ty.clone()],
                vec![
                    declare(
                        4,
                        concat(
                            concat(
                                // over(char) beside over(int): the call still resolves to
                                // over(char) with a char argument.
                                st("Lcl/Hand;->over(C)Ljava/lang/String;", int(66)),
                                // The only method of its name.
                                st("Lcl/Hand;->only(C)Ljava/lang/String;", int(10)),
                            ),
                            concat(
                                // over(int) has an int parameter: no context.
                                st("Lcl/Hand;->over(I)Ljava/lang/String;", int(67)),
                                st("Lcl/Hand;->wide(I)Ljava/lang/String;", int(68)),
                            ),
                        ),
                    ),
                    ret(int(0)),
                ],
            );
            assert!(tidy_checked(&mut unit, h));
            let j = java(h, &unit);
            assert!(
                j.contains("over('B') + only('\\n') + (over(67) + wide(68))"),
                "{j}"
            );
        },
    );
}

#[test]
fn returns_inside_a_lambda_keep_their_int_literals() {
    with_hand("returns_inside_a_lambda_keep_their_int_literals", |h| {
        // static char hostChar(char c, int i) {
        //     Supplier s = () -> { return 66; };  // returns an Object: 66 stays an Integer
        //     return 66;                           // the method's char result: 'B'
        // }
        let supplier = h.class("Ljava/util/function/Supplier;");
        let lambda = Expr::synth(
            ExprKind::Lambda {
                params: Vec::new(),
                typed_params: false,
                body: LambdaBody::Block(vec![ret(int(66))]),
                origin: dexrs_ast::LambdaOrigin::Impl(dexrs_model::MethodId(0)),
            },
            supplier.clone(),
        );
        let mut unit = host_char(h, vec![supplier], vec![declare(2, lambda), ret(int(66))]);
        assert!(tidy_checked(&mut unit, h));
        let j = java(h, &unit);
        let body = lines(&j, "char hostChar(");
        assert!(body.iter().any(|l| l == "return 66;"), "{j}");
        assert_eq!(body.last().map(String::as_str), Some("return 'B';"), "{j}");
    });
}

/// A static field member of `Hand` with initialiser `init`.
fn field(h: &Hand<'_>, desc: &str, ty: JType, init: Expr) -> MemberAst {
    let mut f = FieldAst::new(h.f(desc), AccessFlags(AccessFlags::STATIC.0), ty);
    f.init = Some(init);
    MemberAst::Field(f)
}

#[test]
fn field_initialisers_take_char_literals_and_enum_arguments_stay() {
    with_hand(
        "field_initialisers_take_char_literals_and_enum_arguments_stay",
        |h| {
            let mut unit = host(h, Vec::new(), vec![ret(int(0))]);
            let members = &mut unit.classes[0].members;
            // A char field's initialiser is an assignment context; an int field's is not.
            members.push(field(h, "Lcl/Hand;->sc:C", JType::CHAR, int(66)));
            members.push(field(h, "Lcl/Hand;->si:I", JType::INT, int(66)));
            members.push(field(
                h,
                "Lcl/Hand;->sa:[C",
                JType::CHAR.array_of(),
                Expr::synth(
                    ExprKind::NewArray {
                        ty: JType::CHAR.array_of(),
                        dims: Vec::new(),
                        init: Some(vec![int(120)]),
                    },
                    JType::CHAR.array_of(),
                ),
            ));
            assert!(tidy_checked(&mut unit, h));
            let j = java(h, &unit);
            assert!(j.contains("static char sc = 'B';"), "{j}");
            assert!(j.contains("static int si = 66;"), "{j}");
            assert!(j.contains("static char[] sa = new char[]{'x'};"), "{j}");
        },
    );
    // enum Letter { A(66); final char c = 66; Letter(char c) {} }: the field's initialiser
    // changes; the constant's argument is an invocation context (JLS §5.3), where the
    // literal's type takes part in resolution, and stays although the one constructor of
    // its arity takes a char.
    expr_common::with_data(
        "tidy_charlit/tidy_charlit_hand",
        "field_initialisers_take_char_literals_and_enum_arguments_stay",
        |program| {
            let h = Hand::new(program, "Lcl/Letter;", BTreeMap::new());
            let def = program.class_by_id(h.top);
            let mut class = ClassAst::new(h.top, def.ty, def.access);
            class.superclass = def.superclass.map(JType::class);
            class.enum_constants.push(JEnumConstant {
                field: h.f("Lcl/Letter;->A:Lcl/Letter;"),
                args: vec![int(66)],
                body: None,
                locals: Vec::new(),
                annotations: Vec::new(),
                comments: Vec::new(),
            });
            let mut c = FieldAst::new(
                h.f("Lcl/Letter;->c:C"),
                AccessFlags(AccessFlags::FINAL.0),
                JType::CHAR,
            );
            c.init = Some(int(66));
            class.members.push(MemberAst::Field(c));
            let mut ctor = MethodAst::new(
                h.m("Lcl/Letter;-><init>(Ljava/lang/String;IC)V"),
                MethodKind::Constructor,
                AccessFlags(0),
                JType::VOID,
            );
            let p = ctor.body.add_local(LocalDecl::param(JType::CHAR)).unwrap();
            ctor.params.push(JParam {
                local: p,
                annotations: Vec::new(),
            });
            class.members.push(MemberAst::Method(ctor));
            let mut unit = UnitAst::new(h.top, vec![class]);
            assert!(tidy(&mut unit, &h));
            assert!(!tidy(&mut unit, &h), "a second run changes nothing");
            let class = &unit.classes[0];
            assert_eq!(class.enum_constants[0].args, [int(66)]);
            let init = class.members.iter().find_map(|m| match m {
                MemberAst::Field(f) => f.init.as_ref(),
                _ => None,
            });
            assert_eq!(
                init.map(|e| &e.kind),
                Some(&ExprKind::Lit(Literal::Char(66)))
            );
        },
    );
}

#[test]
fn an_argument_stays_where_the_rewrite_would_pick_another_overload() {
    with_hand(
        "an_argument_stays_where_the_rewrite_would_pick_another_overload",
        |h| {
            let str_ty = h.string();
            let object = h.class("Ljava/lang/Object;");
            let s = || local(4, h.string());
            let o = || local(5, h.class("Ljava/lang/Object;"));
            let st = |desc: &str, args: Vec<Expr>| {
                Stmt::Expr(call(h.m(desc), InvokeKind::Static, None, args, h.string()))
            };
            let pick_object = "Lcl/Hand;->pick(CLjava/lang/Object;)Ljava/lang/String;";
            let pick_string = "Lcl/Hand;->pick(CLjava/lang/String;)Ljava/lang/String;";
            let mut unit = host(
                h,
                vec![str_ty, object],
                vec![
                    declare(4, h.s("s")),
                    declare(5, s()),
                    // pick(char, Object) with a String: with 'B', javac would bind the more
                    // specific pick(char, String).
                    st(pick_object, vec![int(66), s()]),
                    // pick(char, String) itself, and pick(char, Object) with an Object,
                    // where pick(char, String) does not apply: both change.
                    st(pick_string, vec![int(66), s()]),
                    st(pick_object, vec![int(67), o()]),
                    // Sub's superclass is missing: the overload set is incomplete and may
                    // hide a rival, so even the only part(char) keeps its literal.
                    st("Lcl/Sub;->part(C)Ljava/lang/String;", vec![int(68)]),
                    ret(int(0)),
                ],
            );
            assert!(tidy_checked(&mut unit, h));
            let j = java(h, &unit);
            let body = lines(&j, "int host(");
            assert_eq!(
                body[2..6],
                [
                    "pick(66, str);",
                    "pick('B', str);",
                    "pick('C', obj);",
                    "Sub.part(68);",
                ],
                "{j}"
            );
        },
    );
}

#[test]
fn the_pass_runs_after_every_listed_tidy_pass() {
    // The pass is TIDY_ORDER's last row, after "trailing return": tidy::passes puts it after
    // every other listed pass. This fails if its row moves or another pass sorts after it.
    let names: Vec<&str> = dexrs_idioms::tidy::passes()
        .iter()
        .map(|p| p.name())
        .collect();
    assert_eq!(dexrs_idioms::tidy::TIDY_ORDER.last(), Some(&PASS));
    assert_eq!(names.last(), Some(&PASS), "{names:?}");
    assert_eq!(names.iter().filter(|n| **n == PASS).count(), 1);
    let at = |n: &str| names.iter().position(|x| *x == n);
    for row in dexrs_idioms::tidy::TIDY_ORDER {
        if *row != PASS {
            assert!(at(row) < at(PASS), "{row} runs after {PASS}: {names:?}");
        }
    }
}

// ---------------------------------------------------------------------------------------
// Hostile bodies

/// The idiom fixpoint's budget for a unit of `nodes` nodes, as the driver gives it.
fn driver_budget(nodes: u64) -> u64 {
    let o = DecompileOptions::default();
    o.budgets
        .idioms
        .saturating_add(o.budgets.idioms_per_node.saturating_mul(nodes))
}

/// The depth of the deep bodies: close to what `dexrs_ast::verify` accepts.
const DEEP: usize = 190;

/// The fuel per node the pass may use on a hostile body, as for the passes of
/// `tests/tidy5.rs` (the idiom budget is 400 per node for some 60 passes).
const PER_NODE: u64 = 40;

/// Runs the pass with the driver's budget over the body `make` builds, twice: neither run
/// may run out of fuel or use more than [`PER_NODE`] units per node, the body must stay
/// verifiable, and the second run changes nothing. `changes` is whether the first does.
fn linear(label: &str, h: &Hand<'_>, make: &dyn Fn() -> UnitAst, changes: bool) {
    let mut unit = make();
    let nodes = dexrs_idioms::walk::node_count(body_of(&unit)) as u64;
    for round in 0..2 {
        let budget = driver_budget(nodes);
        let lift = lift(h.program);
        let facts = h.facts(&lift);
        let pass = dexrs_idioms::tidy::passes()
            .into_iter()
            .find(|p| p.name() == PASS)
            .unwrap_or_else(|| panic!("pass {PASS}"));
        let mut fuel = Fuel::new(budget);
        let t = Instant::now();
        let changed = pass.run(&mut unit, &facts, &mut fuel);
        let used = budget - fuel.remaining();
        eprintln!(
            "{label} (run {round}): {nodes} nodes, {used} units ({}/node), {:?}",
            used / nodes.max(1),
            t.elapsed()
        );
        assert!(!fuel.is_exhausted(), "{label}: the budget ran out");
        assert!(
            used <= PER_NODE.saturating_mul(nodes),
            "{label} (run {round}): {used} units for {nodes} nodes"
        );
        assert_eq!(changed, changes && round == 0, "{label} (run {round})");
        for m in &unit.classes[0].members {
            if let MemberAst::Method(m) = m {
                dexrs_ast::verify(&m.body, m.kind).unwrap_or_else(|e| panic!("{label}: {e}"));
            }
        }
    }
}

/// Runs `f` on a thread with a 2 MiB stack, the size of a rayon worker's.
fn on_small_stack(f: impl FnOnce() + Send + 'static) {
    std::thread::Builder::new()
        .stack_size(2 << 20)
        .spawn(f)
        .unwrap()
        .join()
        .unwrap();
}

#[test]
fn hostile_bodies_stay_linear() {
    on_small_stack(|| {
        with_hand("hostile_bodies_stay_linear", |h| {
            let chain = h.class("Lcl/Chain;");
            // 50 statements `ch.app(32).app(32)...`, DEEP calls deep: app takes an int, so
            // nothing changes, every round; appc takes a char, so every 32 becomes ' '.
            for (method, changes) in [
                ("Lcl/Chain;->app(I)Lcl/Chain;", false),
                ("Lcl/Chain;->appc(C)Lcl/Chain;", true),
            ] {
                let make = || {
                    let mut body = vec![declare(4, Expr::lit(Literal::Null, chain.clone()))];
                    for _ in 0..50 {
                        let mut e = local(4, chain.clone());
                        for _ in 0..DEEP {
                            e = call(
                                h.m(method),
                                InvokeKind::Virtual,
                                Some(e),
                                vec![int(32)],
                                chain.clone(),
                            );
                        }
                        body.push(Stmt::Expr(e));
                    }
                    body.push(ret(int(0)));
                    host(h, vec![chain.clone()], body)
                };
                linear(method, h, &make, changes);
            }
            // 50 statements `i = c == 1000 + k ? k : (... (c + 0))`, nested DEEP deep: the
            // arms are int (no arm changes), the comparisons' literals do.
            let make = || {
                let mut body = Vec::new();
                for _ in 0..50 {
                    let mut e = bin(JBinOp::Add, c0(), int(0), JType::INT);
                    for k in 0..DEEP {
                        let k = i32::try_from(k).unwrap();
                        e = cond(cmp(JBinOp::Eq, c0(), int(1000 + k)), int(k), e, JType::INT);
                    }
                    body.push(compound(i1(), None, e));
                }
                body.push(ret(int(0)));
                host(h, Vec::new(), body)
            };
            linear("nested conditionals, int arms", h, &make, true);
            // The same with a char at the bottom: every arm is beside a char and changes.
            let z = || local(3, JType::BOOLEAN);
            let make = || {
                let mut body = vec![declare(4, c0())];
                for _ in 0..50 {
                    let mut e = c0();
                    for k in 0..DEEP {
                        let k = i32::try_from(k).unwrap();
                        e = cond(z(), int(32 + k), e, JType::CHAR);
                    }
                    body.push(compound(local(4, JType::CHAR), None, e));
                }
                body.push(ret(int(0)));
                host(h, vec![JType::CHAR], body)
            };
            linear("nested conditionals, char arms", h, &make, true);
            // twice(twice(... twice(c, 66) ..., 66), 66), DEEP deep.
            let make = || {
                let mut body = vec![declare(4, c0())];
                for _ in 0..50 {
                    let mut e = c0();
                    for _ in 0..DEEP {
                        e = call(
                            h.m("Lcl/Hand;->twice(CC)C"),
                            InvokeKind::Static,
                            None,
                            vec![e, int(66)],
                            JType::CHAR,
                        );
                    }
                    body.push(compound(local(4, JType::CHAR), None, e));
                }
                body.push(ret(int(0)));
                host(h, vec![JType::CHAR], body)
            };
            linear("nested char arguments", h, &make, true);
            // A flat list: 5,000 `if (c == 66) { return 1; }`.
            let make = || {
                let mut body: Vec<Stmt> = (0..5_000)
                    .map(|_| if_ret(cmp(JBinOp::Eq, c0(), int(66)), 1))
                    .collect();
                body.push(ret(int(0)));
                host(h, Vec::new(), body)
            };
            linear("flat comparisons", h, &make, true);
        });
    });
}

// ---------------------------------------------------------------------------------------
// Whole pipeline

/// The test data directory.
fn data() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/tidy_charlit")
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

#[test]
fn the_pipeline_prints_char_literals_in_char_contexts() {
    for dex in ["tidy_charlit.dex", "tidy_charlit.debug.dex"] {
        let units = export(&data().join(dex), true);
        let s = unit(&units, "cl/Chars.java");
        let has = |head: &str, text: &str| {
            let m = member(s, head);
            assert!(m.contains(text), "{dex}: `{text}` not in\n{m}");
        };
        let lacks = |head: &str, text: &str| {
            let m = member(s, head);
            assert!(!m.contains(text), "{dex}: `{text}` in\n{m}");
        };
        // (a) Comparisons, `charAt` and a char local.
        let m = member(s, "static int compare(");
        assert!(
            m.contains(".charAt(0) != 'B'") || m.contains(".charAt(0) == 'B'"),
            "{dex}: {m}"
        );
        has("static int compare(", ".charAt(1) != '\\n'");
        has("static int compare(", ".charAt(2) < 'a'");
        has("static int compare(", ".charAt(2) >= '\\u0080'");
        // `c > 'z' || c <= ' '`, which the release build inverts.
        has("static int compare(", " 'z'");
        has("static int compare(", " ' '");
        lacks("static int compare(", " 122");
        lacks("static int compare(", " 32");
        // (a) Negatives: arithmetic, an int operand, values that are no char.
        has("static int arithmetic(", "+ 1) * (");
        has("static int arithmetic(", " - 48)");
        has("static boolean intCompare(", " != 66");
        has("static boolean outOfRange(", "70000 + ");
        has("static boolean outOfRange(", " > -1 - ");
        // (b) Bitwise operands: char literals before hex; int operands keep hex.
        has("static int bits(", " ^ 't') + (");
        has("static int bits(", " & 'ÿ') + (");
        has("static int bits(", " | ' ')");
        has("static String xorAll(", "[i] ^= 't';");
        has("static int intBits(", "0x74");
        has("static int intBits(", "0xFF00");
        lacks("static int intBits(", "'t'");
        // (c) Labels of a char switch (the release build makes an if chain of the small
        // one); an int switch keeps its numbers. Regression guards: the base without the
        // pass prints classifySwitch's labels (and the debug build's caseOf switch) as char
        // literals already; the positives are the comparisons of the release build's caseOf
        // and the hand-built switch of case_labels_of_a_char_switch_take_char_literals.
        has("static int classifySwitch(", "case '\\'':");
        has("static int classifySwitch(", "case '\\\\':");
        has("static int classifySwitch(", "case '\\u0000':");
        has("static int classifySwitch(", "case '\\ud800':");
        has("static int caseOf(", "'\\\\'");
        has("static int caseOf(", "'\\''");
        has("static int caseOfInt(", "92");
        lacks("static int caseOfInt(", "'\\\\'");
        // (d) Assignments: the bitwise forms, compound or not; `+=` and `-=` stay.
        has("String assign(", "'ÿ'");
        has("String assign(", "' '");
        has("String assign(", "'\\u0001'");
        lacks("String assign(", "0xFF");
        // Regression guards: the base prints these two already (a char constant stored to a
        // char slot); the hand-built assignments and field initialisers are the positives.
        has("String assign(", "'x'");
        has("String assign(", " = 'q';");
        lacks("static char plusAssign(", "'\\u0001'");
        lacks("static char plusAssign(", "'\\u0002'");
        // (e) The overload over(int) keeps its int; a conditional of two ints stays.
        // Regression guards: the base prints `over('B')` and `return 'r';` already; the
        // hand-built returns and arguments are the positives.
        has("static String overloads(", "over(67) + over('B')");
        has("static String condInt(", "67 : 66");
        lacks("static String condInt(", "'C'");
        has("static char ret(", "return 'r';");
        // The escape classes.
        let classify = member(s, "static int classify(");
        for lit in [
            "'A'",
            "'\\''",
            "'\\\\'",
            "'\\n'",
            "'\\r'",
            "'\\u0000'",
            "'\\u007f'",
            "'é'",
            "'\\ud800'",
            "'\"'",
            "'\\t'",
            "'\\b'",
            "'\\f'",
            "'\\u2028'",
            "'\\u0085'",
            "'\\uffff'",
            "'\\udfff'",
            "'Ж'",
            "'Ａ'",
        ] {
            assert!(classify.contains(lit), "{dex}: {lit} not in\n{classify}");
        }
        assert!(
            !classify.contains("== 1") && !classify.contains("!= 1"),
            "{dex}: a number left\n{classify}"
        );
    }
}

#[test]
fn with_tidy_off_the_output_keeps_the_int_literals() {
    let units = export(&data().join("tidy_charlit.dex"), false);
    let s = unit(&units, "cl/Chars.java");
    assert!(s.contains("(c ^ 116) + (c & 255) + (c | 32)"), "{s}");
    assert!(s.contains(".charAt(0) != 66"), "{s}");
    assert!(s.contains("c == 65"), "{s}");
}

/// Compiles `sources` (path, text) with `javac` into `dir/classes` and runs `cl.Chars` from
/// there; the standard output.
fn compile_and_run(jdk: &dexrs_testkit::Jdk, dir: &Path, sources: &[(String, String)]) -> String {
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
        .arg("cl.Chars")
        .output()
        .expect("java runs");
    assert!(
        run.status.success(),
        "cl.Chars fails: {}",
        String::from_utf8_lossy(&run.stderr)
    );
    String::from_utf8_lossy(&run.stdout).into_owned()
}

/// The original sources of `tests/data/tidy_charlit/src`.
fn originals() -> Vec<(String, String)> {
    let dir = data().join("src/cl");
    let mut out: Vec<(String, String)> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|entry| {
            let path = entry.unwrap().path();
            let name = path.file_name().unwrap().to_string_lossy().into_owned();
            (
                format!("cl/{name}"),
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
    let scratch = ScratchDir::new("idioms-tidy-charlit");
    let expected = compile_and_run(jdk, &scratch.join("original"), &originals());
    // Every escape class was found at its value: 'A' 65, '\'' 39, '\\' 92, '\n' 10,
    // '\r' 13, '\0' 0, DEL 127, 'é' 233, the lone surrogates 55296 and 57343, '"' 34.
    for hit in [
        "1@65,",
        "2@39,",
        "3@92,",
        "4@10,",
        "5@13,",
        "6@0,",
        "7@127,",
        "8@233,",
        "9@55296,",
        "10@34,",
        "11@8,",
        "11@9,",
        "11@12,",
        "12@133,",
        "12@8232,",
        "12@57343,",
        "12@65535,",
        "13@1046,",
        "13@65313,",
    ] {
        assert!(expected.contains(hit), "{hit} not in {expected}");
    }
    for (dex, tidy) in [
        ("tidy_charlit.dex", true),
        ("tidy_charlit.dex", false),
        ("tidy_charlit.debug.dex", true),
        ("tidy_charlit.debug.dex", false),
    ] {
        let units = export(&data().join(dex), tidy);
        let got = compile_and_run(jdk, &scratch.join(format!("{dex}-{tidy}")), &units);
        assert_eq!(got, expected, "{dex} with tidy {tidy}");
    }
}
