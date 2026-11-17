//! The tidy passes of plugin run P5 (`docs/DECOMPILE.md` §8.1: integral facts, unused pure
//! expressions, redundant casts, and the box-unbox pairs of boxing (widened)) and legalise's
//! catch clause over a bare `throw null`.
//!
//! Two kinds of tests:
//!
//! - **Hand-built bodies** (the method `host` of `tests/data/tidy5/hand`, re-declared with the
//!   body the test writes): positive tests of every rewrite and a negative test for each
//!   case its condition excludes (a floating `% 1`, a negative mask, a call that may throw,
//!   a receiver that may be null, an operand without a statement form, a constant the fold
//!   would make where it matters, an upcast feeding an overloaded call, a cast to another
//!   type, a generic value whose cast checks heap pollution, a poly expression). Each
//!   result is checked with `dexrs_ast::verify`.
//! - **Whole pipeline** over `tests/data/tidy5/tidy5.dex` (hand-written smali modelled on
//!   `AliCrackme_1`'s `k2015.a1.Check`): exported with tidy on and off, the shapes checked
//!   in the printed Java, both exports compiled by javac (`tools/javacheck`), which the
//!   tidy-off export of a bare `throw null` under a checked catch failed before legalise's
//!   fix, and the tidy-on classes run against the tidy-off ones (§13.3's harness): no
//!   difference. A test without java or javacheck is skipped with the reason printed.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::print_stderr,
    clippy::too_many_lines,
    reason = "tests assert on inputs they built themselves"
)]

mod expr_common;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use dexrs_ast::{
    CatchClause, Expr, ExprKind, JBinOp, JType, JTypeArg, Literal, LocalId, MemberAst, MethodKind,
    PrintContext, PrintOptions, Stmt, Tier, UnitAst, print_java,
};
use dexrs_container::Artifact;
use dexrs_decompile::{DecompileOptions, Hooks};
use dexrs_ir::Fuel;
use dexrs_model::{ClassSet, InvokeKind, Program, Role};
use dexrs_testkit::{JsonValue, ScratchDir};
use expr_common::hand::{Hand, bin, call, cast, declare, int, lift, local};

// ---------------------------------------------------------------------------------------
// Hand-built bodies

const HOST: &str = "Lt5/Hand;->host(ILjava/lang/String;)I";
const FACTS: &str = "integral facts";
const UNUSED: &str = "unused pure expressions";
const CASTS: &str = "redundant casts";

fn with_hand(test: &str, f: impl FnOnce(&Hand<'_>)) {
    expr_common::with_data("tidy5/tidy5_hand", test, |program| {
        let h = Hand::new(program, "Lt5/Hand;", BTreeMap::new());
        f(&h);
    });
}

/// Runs the tidy pass `name` once over `unit`.
fn tidy(name: &str, unit: &mut UnitAst, h: &Hand<'_>) -> bool {
    let lift = lift(h.program);
    let facts = h.facts(&lift);
    let pass = dexrs_idioms::tidy::passes()
        .into_iter()
        .find(|p| p.name() == name)
        .unwrap_or_else(|| panic!("pass {name}"));
    pass.run(unit, &facts, &mut Fuel::new(50_000_000))
}

/// Runs every tidy pass in order over `unit`, round after round, until none changes
/// anything (at most 16 rounds), as the idiom fixpoint runs them.
fn tidy_all(unit: &mut UnitAst, h: &Hand<'_>) {
    let lift = lift(h.program);
    let facts = h.facts(&lift);
    let passes = dexrs_idioms::tidy::passes();
    let mut fuel = Fuel::new(50_000_000);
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

/// Runs legalise once over `unit`.
fn legalise(unit: &mut UnitAst, h: &Hand<'_>) -> bool {
    let lift = lift(h.program);
    let facts = h.facts(&lift);
    expr_common::hand::run(dexrs_idioms::LEGALISE, unit, &facts)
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

/// The statements of `host` in `java`, one trimmed line each.
fn lines(java: &str) -> Vec<String> {
    let start = java
        .find("int host(")
        .unwrap_or_else(|| panic!("no host in\n{java}"));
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

/// Checks the one method's body structurally.
fn verified(unit: &UnitAst) {
    for m in &unit.classes[0].members {
        if let MemberAst::Method(m) = m {
            dexrs_ast::verify(&m.body, m.kind).unwrap_or_else(|e| panic!("{e}: {:#?}", m.body));
        }
    }
}

/// The host `static int host(int i, String s)` with locals `vars` (numbered from 2) and
/// body `stmts`.
fn host(h: &Hand<'_>, vars: Vec<JType>, stmts: Vec<Stmt>) -> UnitAst {
    h.unit(
        h.m(HOST),
        MethodKind::Static,
        JType::INT,
        vec![JType::INT, h.string()],
        vars,
        stmts,
    )
}

fn i0() -> Expr {
    local(0, JType::INT)
}

fn s1(h: &Hand<'_>) -> Expr {
    local(1, h.string())
}

fn long(v: i64) -> Expr {
    Expr::lit(Literal::Long(v), JType::LONG)
}

fn bool_op(op: JBinOp, l: Expr, r: Expr) -> Expr {
    bin(op, l, r, JType::BOOLEAN)
}

fn ret(e: Expr) -> Stmt {
    Stmt::Return(Some(e))
}

fn if_(cond: Expr, then: Vec<Stmt>, else_: Vec<Stmt>) -> Stmt {
    Stmt::If { cond, then, else_ }
}

fn expr_stmt(e: Expr) -> Stmt {
    Stmt::Expr(e)
}

/// `s.hashCode()` over expression `recv`.
fn hash(h: &Hand<'_>, recv: Expr) -> Expr {
    call(
        h.m("Ljava/lang/String;->hashCode()I"),
        InvokeKind::Virtual,
        Some(recv),
        Vec::new(),
        JType::INT,
    )
}

/// `s.length()` over expression `recv`.
fn length(h: &Hand<'_>, recv: Expr) -> Expr {
    call(
        h.m("Ljava/lang/String;->length()I"),
        InvokeKind::Virtual,
        Some(recv),
        Vec::new(),
        JType::INT,
    )
}

/// `Integer.parseInt(s)`.
fn parse(h: &Hand<'_>) -> Expr {
    call(
        h.m("Ljava/lang/Integer;->parseInt(Ljava/lang/String;)I"),
        InvokeKind::Static,
        None,
        vec![s1(h)],
        JType::INT,
    )
}

fn integer(h: &Hand<'_>) -> JType {
    h.class("Ljava/lang/Integer;")
}

fn object(h: &Hand<'_>) -> JType {
    h.class("Ljava/lang/Object;")
}

/// `Integer.valueOf(x)`.
fn box_int(h: &Hand<'_>, x: Expr) -> Expr {
    call(
        h.m("Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;"),
        InvokeKind::Static,
        None,
        vec![x],
        integer(h),
    )
}

/// `x.intValue()`.
fn int_value(h: &Hand<'_>, x: Expr) -> Expr {
    call(
        h.m("Ljava/lang/Integer;->intValue()I"),
        InvokeKind::Virtual,
        Some(x),
        Vec::new(),
        JType::INT,
    )
}

/// `Boolean.valueOf(x)`.
fn box_bool(h: &Hand<'_>, x: Expr) -> Expr {
    call(
        h.m("Ljava/lang/Boolean;->valueOf(Z)Ljava/lang/Boolean;"),
        InvokeKind::Static,
        None,
        vec![x],
        h.class("Ljava/lang/Boolean;"),
    )
}

// ---------------------------------------------------------------------------------------
// Integral facts

#[test]
fn remainders_by_one_decide_conditions_and_values() {
    with_hand("remainders_by_one_decide_conditions_and_values", |h| {
        // long j = (long) i; long j2 = j % -1L; int i2 = i % 1; char c = 'a';
        // if (i % 1 != 0) { return -1; } else { s.hashCode(); }
        // return i2 + (int) j2 + c % 1;
        let stmts = vec![
            declare(2, cast(JType::LONG, i0())),
            declare(
                3,
                bin(JBinOp::Rem, local(2, JType::LONG), long(-1), JType::LONG),
            ),
            declare(4, bin(JBinOp::Rem, i0(), int(1), JType::INT)),
            declare(
                5,
                Expr::lit(Literal::Char(97), JType::Prim(dexrs_model::Prim::Char)),
            ),
            if_(
                bool_op(
                    JBinOp::Ne,
                    bin(JBinOp::Rem, i0(), int(1), JType::INT),
                    int(0),
                ),
                vec![ret(int(-1))],
                vec![expr_stmt(hash(h, s1(h)))],
            ),
            ret(bin(
                JBinOp::Add,
                bin(
                    JBinOp::Add,
                    local(4, JType::INT),
                    cast(JType::INT, local(3, JType::LONG)),
                    JType::INT,
                ),
                bin(
                    JBinOp::Rem,
                    local(5, JType::Prim(dexrs_model::Prim::Char)),
                    int(-1),
                    JType::INT,
                ),
                JType::INT,
            )),
        ];
        let mut unit = host(
            h,
            vec![
                JType::LONG,
                JType::LONG,
                JType::INT,
                JType::Prim(dexrs_model::Prim::Char),
            ],
            stmts,
        );
        assert!(tidy(FACTS, &mut unit, h));
        verified(&unit);
        let text = java(h, &unit);
        let l = lines(&text);
        assert!(!text.contains("% 1") && !text.contains("% -1"), "{text}");
        assert!(l.iter().any(|x| x.ends_with("= 0L;")), "{l:?}");
        assert!(l.iter().any(|x| x == "int i2 = 0;"), "{l:?}");
        // The dead `then` went, the `else` is spliced in place of the `if`.
        assert!(!text.contains("if ("), "{text}");
        assert!(l.contains(&"str.hashCode();".to_owned()), "{l:?}");
        assert!(
            l.iter().any(|x| x.starts_with("return i2 + (int) j2 + 0;")),
            "{l:?}"
        );
        // A second run changes nothing.
        assert!(!tidy(FACTS, &mut unit, h));
    });
}

#[test]
fn field_initialisers_fold_unless_the_field_is_final() {
    with_hand("field_initialisers_fold_unless_the_field_is_final", |h| {
        // static int f = Hand.f % 1;  (a qualified read of the class's own static: pure)
        // static final int f = Hand.f % 1;  (would become a constant variable: kept)
        let fid = h.f("Lt5/Hand;->f:I");
        let init = bin(
            JBinOp::Rem,
            Expr::synth(
                ExprKind::Field {
                    obj: None,
                    field: fid,
                },
                JType::INT,
            ),
            int(1),
            JType::INT,
        );
        let with_field = |final_: bool| {
            let mut unit = host(h, vec![], vec![ret(i0())]);
            let mut access = dexrs_model::AccessFlags::STATIC.0;
            if final_ {
                access |= dexrs_model::AccessFlags::FINAL.0;
            }
            let mut f = dexrs_ast::FieldAst::new(fid, dexrs_model::AccessFlags(access), JType::INT);
            f.init = Some(init.clone());
            unit.classes[0].members.push(MemberAst::Field(f));
            unit
        };
        let field_init = |unit: &UnitAst| {
            unit.classes[0]
                .members
                .iter()
                .find_map(|m| match m {
                    MemberAst::Field(f) => f.init.clone(),
                    _ => None,
                })
                .unwrap()
        };
        let mut unit = with_field(false);
        assert!(tidy(FACTS, &mut unit, h));
        assert!(
            matches!(field_init(&unit).kind, ExprKind::Lit(Literal::Int(0))),
            "{:?}",
            field_init(&unit)
        );
        assert!(!tidy(FACTS, &mut unit, h));
        let mut unit = with_field(true);
        assert!(!tidy(FACTS, &mut unit, h));
        assert_eq!(field_init(&unit), init);
    });
}

#[test]
fn masks_decide_comparisons_of_either_width() {
    with_hand("masks_decide_comparisons_of_either_width", |h| {
        let and = |x: Expr, m: Expr, ty: JType| bin(JBinOp::And, x, m, ty);
        let j = || local(2, JType::LONG);
        // boolean z = (i & 0xF) < 0; boolean z2 = (j & 0xFFL) >= 0L; boolean z3 = 0 > (7 & i);
        // boolean z4 = 0L <= (i & 3L); if ((i & 15) < 0 || i > 3) { return 1; }
        // return z ? 2 : z2 ? 3 : 4;
        let stmts = vec![
            declare(2, cast(JType::LONG, i0())),
            declare(
                3,
                bool_op(JBinOp::Lt, and(i0(), int(15), JType::INT), int(0)),
            ),
            declare(
                4,
                bool_op(JBinOp::Ge, and(j(), long(255), JType::LONG), long(0)),
            ),
            declare(
                5,
                bool_op(JBinOp::Gt, int(0), and(int(7), i0(), JType::INT)),
            ),
            declare(
                6,
                bool_op(JBinOp::Le, long(0), and(i0(), long(3), JType::LONG)),
            ),
            if_(
                bool_op(
                    JBinOp::CondOr,
                    bool_op(JBinOp::Lt, and(i0(), int(15), JType::INT), int(0)),
                    bool_op(JBinOp::Gt, i0(), int(3)),
                ),
                vec![ret(int(1))],
                Vec::new(),
            ),
            ret(int(0)),
        ];
        let mut unit = host(
            h,
            vec![
                JType::LONG,
                JType::BOOLEAN,
                JType::BOOLEAN,
                JType::BOOLEAN,
                JType::BOOLEAN,
            ],
            stmts,
        );
        assert!(tidy(FACTS, &mut unit, h));
        verified(&unit);
        let text = java(h, &unit);
        let l = lines(&text);
        assert_eq!(
            l.iter()
                .filter(|x| x.starts_with("boolean "))
                .cloned()
                .collect::<Vec<_>>(),
            [
                "boolean z = false;",
                "boolean z2 = true;",
                "boolean z3 = false;",
                "boolean z4 = true;"
            ],
            "{text}"
        );
        // `false || i > 3` is `i > 3`.
        assert!(l.contains(&"if (i > 3) {".to_owned()), "{l:?}");
    });
}

#[test]
fn folded_conditions_keep_their_effects_in_order() {
    with_hand("folded_conditions_keep_their_effects_in_order", |h| {
        let mask = |x: Expr, m: i32| bin(JBinOp::And, x, int(m), JType::INT);
        // if ((s.hashCode() & 7) >= 0 && (s.length() & 3) < 0) { return 1; } else { return 2; }
        // if (("x".hashCode() & 15) < 0) { return 3; }
        // if ((Integer.parseInt(s) & 15) < 0) { return 4; }
        // return 5;
        let stmts = vec![
            if_(
                bool_op(
                    JBinOp::CondAnd,
                    bool_op(JBinOp::Ge, mask(hash(h, s1(h)), 7), int(0)),
                    bool_op(JBinOp::Lt, mask(length(h, s1(h)), 3), int(0)),
                ),
                vec![ret(int(1))],
                vec![expr_stmt(hash(h, s1(h)))],
            ),
            if_(
                bool_op(JBinOp::Lt, mask(hash(h, h.s("x")), 15), int(0)),
                vec![ret(int(3))],
                Vec::new(),
            ),
            if_(
                bool_op(JBinOp::Lt, mask(parse(h), 15), int(0)),
                vec![ret(int(4))],
                Vec::new(),
            ),
            ret(int(5)),
        ];
        let mut unit = host(h, Vec::new(), stmts);
        assert!(tidy(FACTS, &mut unit, h));
        verified(&unit);
        let l = lines(&java(h, &unit));
        assert_eq!(
            l,
            [
                // The effects of the condition, in order, then the live branch.
                "str.hashCode();",
                "str.length();",
                "str.hashCode();",
                // A literal receiver: nothing to keep.
                // A call that may throw stays as a statement.
                "Integer.parseInt(str);",
                "return 5;",
            ]
        );
    });
}

#[test]
fn floating_negative_masks_and_unkept_operands_stay() {
    with_hand("floating_negative_masks_and_unkept_operands_stay", |h| {
        let f = || local(2, JType::FLOAT);
        let arr = || local(3, JType::INT.array_of());
        let num = || local(4, integer(h));
        let stmts = vec![
            // A floating remainder by one is the fractional part.
            if_(
                bool_op(
                    JBinOp::Ne,
                    bin(
                        JBinOp::Rem,
                        f(),
                        Expr::lit(Literal::float(1.0), JType::FLOAT),
                        JType::FLOAT,
                    ),
                    Expr::lit(Literal::float(0.0), JType::FLOAT),
                ),
                vec![ret(int(1))],
                Vec::new(),
            ),
            // A negative mask keeps the sign bit.
            if_(
                bool_op(
                    JBinOp::Lt,
                    bin(JBinOp::And, i0(), int(-16), JType::INT),
                    int(0),
                ),
                vec![ret(int(2))],
                Vec::new(),
            ),
            // Not a comparison with zero.
            if_(
                bool_op(
                    JBinOp::Lt,
                    bin(JBinOp::And, i0(), int(15), JType::INT),
                    int(1),
                ),
                vec![ret(int(3))],
                Vec::new(),
            ),
            // An array read may throw and has no statement form.
            if_(
                bool_op(
                    JBinOp::Lt,
                    bin(
                        JBinOp::And,
                        expr_common::hand::index(arr(), int(0), JType::INT),
                        int(15),
                        JType::INT,
                    ),
                    int(0),
                ),
                vec![ret(int(4))],
                Vec::new(),
            ),
            // A box that may be null unboxes, which may throw.
            if_(
                bool_op(
                    JBinOp::Ne,
                    bin(JBinOp::Rem, num(), int(1), JType::INT),
                    int(0),
                ),
                vec![ret(int(5))],
                Vec::new(),
            ),
            // A loop condition would become constant.
            Stmt::While {
                cond: bool_op(
                    JBinOp::Ge,
                    bin(JBinOp::And, i0(), int(15), JType::INT),
                    int(0),
                ),
                body: vec![Stmt::Break(None)],
                label: None,
            },
            ret(int(0)),
        ];
        let mut unit = host(
            h,
            vec![JType::FLOAT, JType::INT.array_of(), integer(h)],
            stmts.clone(),
        );
        assert!(!tidy(FACTS, &mut unit, h));
        assert_eq!(body_of(&unit), &stmts);
    });
}

#[test]
fn constants_that_would_change_the_meaning_stay() {
    with_hand("constants_that_would_change_the_meaning_stay", |h| {
        let byte = JType::Prim(dexrs_model::Prim::Byte);
        let rem = || bin(JBinOp::Rem, i0(), int(1), JType::INT);
        let stmts = vec![
            // A `final` local initialised with a constant is a constant variable.
            declare(2, rem()),
            // An int constant beside a byte branch retypes the conditional (JLS §15.25).
            declare(
                3,
                Expr::synth(
                    ExprKind::Cond {
                        c: Box::new(bool_op(JBinOp::Gt, i0(), int(3))),
                        t: Box::new(rem()),
                        e: Box::new(local(5, byte.clone())),
                    },
                    JType::INT,
                ),
            ),
            // A concatenation of constants is folded and interned by javac.
            declare(4, bin(JBinOp::Add, h.s("a"), rem(), h.string())),
            ret(int(0)),
        ];
        let mut unit = host(
            h,
            vec![JType::INT, JType::INT, h.string(), byte],
            stmts.clone(),
        );
        let MemberAst::Method(m) = &mut unit.classes[0].members[0] else {
            panic!()
        };
        m.body.locals[2].is_final = true;
        assert!(!tidy(FACTS, &mut unit, h));
        assert_eq!(body_of(&unit), &stmts);
        // The same remainder in a plain local folds.
        let mut unit = host(h, vec![JType::INT], vec![declare(2, rem()), ret(int(0))]);
        assert!(tidy(FACTS, &mut unit, h));
        assert!(lines(&java(h, &unit)).contains(&"int i2 = 0;".to_owned()));
    });
}

#[test]
fn a_dead_branch_declaring_a_class_keeps_its_if() {
    with_hand("a_dead_branch_declaring_a_class_keeps_its_if", |h| {
        let stmts = vec![
            if_(
                bool_op(
                    JBinOp::Ne,
                    bin(JBinOp::Rem, i0(), int(1), JType::INT),
                    int(0),
                ),
                vec![Stmt::LocalClass(h.top), ret(int(1))],
                Vec::new(),
            ),
            ret(int(0)),
        ];
        let mut unit = host(h, Vec::new(), stmts.clone());
        assert!(!tidy(FACTS, &mut unit, h));
        assert_eq!(body_of(&unit), &stmts);
    });
}

// ---------------------------------------------------------------------------------------
// Unused pure expressions

#[test]
fn pure_statements_go_and_their_effects_stay() {
    with_hand("pure_statements_go_and_their_effects_stay", |h| {
        let equals = h.m("Ljava/lang/String;->equals(Ljava/lang/Object;)Z");
        let boolean_value = h.m("Ljava/lang/Boolean;->booleanValue()Z");
        // Boolean.valueOf("4680".equals(s)).booleanValue();
        let check = call(
            boolean_value,
            InvokeKind::Virtual,
            Some(box_bool(
                h,
                call(
                    equals,
                    InvokeKind::Virtual,
                    Some(h.s("4680")),
                    vec![s1(h)],
                    JType::BOOLEAN,
                ),
            )),
            Vec::new(),
            JType::BOOLEAN,
        );
        let nano = call(
            h.m("Ljava/lang/System;->nanoTime()J"),
            InvokeKind::Static,
            None,
            Vec::new(),
            JType::LONG,
        );
        let abs = call(
            h.m("Ljava/lang/Math;->abs(I)I"),
            InvokeKind::Static,
            None,
            vec![bin(JBinOp::Mul, i0(), int(3), JType::INT)],
            JType::INT,
        );
        let get_class = call(
            h.m("Ljava/lang/Object;->getClass()Ljava/lang/Class;"),
            InvokeKind::Virtual,
            Some(h.s("x")),
            Vec::new(),
            h.class("Ljava/lang/Class;"),
        );
        let stmts = vec![
            expr_stmt(check),
            // Integer.valueOf(s.length()): the box goes, the call (s may be null) stays.
            expr_stmt(box_int(h, length(h, s1(h)))),
            expr_stmt(nano),
            expr_stmt(abs),
            expr_stmt(get_class),
            // An `if` with two empty arms over a pure condition.
            if_(bool_op(JBinOp::Gt, i0(), int(3)), Vec::new(), Vec::new()),
            // An unused cast that cannot fail, printed as an `unused` declaration.
            expr_stmt(cast(h.string(), s1(h))),
            // A read of a static field of the class, not volatile.
            expr_stmt(Expr::synth(
                ExprKind::Field {
                    obj: None,
                    field: h.f("Lt5/Hand;->f:I"),
                },
                JType::INT,
            )),
            ret(int(0)),
        ];
        let mut unit = host(h, Vec::new(), stmts);
        assert!(tidy(UNUSED, &mut unit, h));
        verified(&unit);
        let l = lines(&java(h, &unit));
        assert_eq!(l, ["str.length();", "return 0;"]);
        assert!(!tidy(UNUSED, &mut unit, h));
    });
}

#[test]
fn statements_that_may_throw_or_have_an_effect_stay() {
    with_hand("statements_that_may_throw_or_have_an_effect_stay", |h| {
        let num = || local(2, integer(h));
        let list = || {
            local(
                3,
                JType::generic(h.ty("Ljava/util/List;"), vec![JTypeArg::Type(integer(h))]),
            )
        };
        let get = call(
            h.m("Ljava/util/List;->get(I)Ljava/lang/Object;"),
            InvokeKind::Interface,
            Some(list()),
            vec![int(0)],
            object(h),
        );
        let stmts = vec![
            // A call that may throw.
            expr_stmt(parse(h)),
            // A receiver that may be null.
            expr_stmt(hash(h, s1(h))),
            expr_stmt(call(
                h.m("Ljava/lang/String;->equals(Ljava/lang/Object;)Z"),
                InvokeKind::Virtual,
                Some(s1(h)),
                vec![h.s("x")],
                JType::BOOLEAN,
            )),
            // An unboxing of a box that may be null.
            expr_stmt(int_value(h, num())),
            // A member outside the table (Object.hashCode may run any override).
            expr_stmt(call(
                h.m("Ljava/lang/Object;->hashCode()I"),
                InvokeKind::Virtual,
                Some(h.s("x")),
                Vec::new(),
                JType::INT,
            )),
            // An integral division may throw.
            expr_stmt(bin(JBinOp::Div, int(7), i0(), JType::INT)),
            // The cast of a generic value checks heap pollution.
            expr_stmt(cast(integer(h), get)),
            // A volatile read is a synchronization action (JLS §17.4.2).
            expr_stmt(Expr::synth(
                ExprKind::Field {
                    obj: None,
                    field: h.f("Lt5/Hand;->sv:I"),
                },
                JType::INT,
            )),
            // An empty `if` over a Boolean unboxes it.
            if_(
                local(4, h.class("Ljava/lang/Boolean;")),
                Vec::new(),
                Vec::new(),
            ),
            ret(int(0)),
        ];
        let mut unit = host(
            h,
            vec![
                integer(h),
                JType::generic(h.ty("Ljava/util/List;"), vec![JTypeArg::Type(integer(h))]),
                h.class("Ljava/lang/Boolean;"),
            ],
            stmts.clone(),
        );
        assert!(!tidy(UNUSED, &mut unit, h));
        assert_eq!(body_of(&unit), &stmts);
    });
}

// ---------------------------------------------------------------------------------------
// Redundant casts and box-unbox pairs

#[test]
fn casts_that_change_nothing_go() {
    with_hand("casts_that_change_nothing_go", |h| {
        let bd = h.class("Ljava/math/BigDecimal;");
        let a = || local(2, bd.clone());
        let add = call(
            h.m("Ljava/math/BigDecimal;->add(Ljava/math/BigDecimal;)Ljava/math/BigDecimal;"),
            InvokeKind::Virtual,
            Some(a()),
            vec![a()],
            bd.clone(),
        );
        let stmts = vec![
            declare(2, Expr::lit(Literal::Null, bd.clone())),
            declare(6, s1(h)),
            // BigDecimal bigDecimal2 = (BigDecimal) (Object) bigDecimal.add(bigDecimal);
            declare(3, cast(bd.clone(), cast(object(h), add))),
            // String str2 = (String) "DECIMAL64";
            declare(4, cast(h.string(), h.s("DECIMAL64"))),
            // String str3 = (String) (Object) obj;  (a downcast: the Object cast goes)
            declare(5, cast(h.string(), cast(object(h), local(6, object(h))))),
            // long j = (long) ((Integer) (Object) Integer.valueOf(i)).intValue();
            declare(
                7,
                cast(
                    JType::LONG,
                    int_value(h, cast(integer(h), cast(object(h), box_int(h, i0())))),
                ),
            ),
            // String str4 = (String) (Object) Hand.name;  (a static field that is no
            // constant variable: not final)
            declare(
                9,
                cast(
                    h.string(),
                    cast(
                        object(h),
                        Expr::synth(
                            ExprKind::Field {
                                obj: None,
                                field: h.f("Lt5/Hand;->name:Ljava/lang/String;"),
                            },
                            h.string(),
                        ),
                    ),
                ),
            ),
            // boolean z = Boolean.valueOf(i > 3);  (unboxed again by the assignment)
            declare(8, box_bool(h, bool_op(JBinOp::Gt, i0(), int(3)))),
            ret(int(0)),
        ];
        let mut unit = host(
            h,
            vec![
                bd.clone(),
                bd.clone(),
                h.string(),
                h.string(),
                object(h),
                JType::LONG,
                JType::BOOLEAN,
                h.string(),
            ],
            stmts,
        );
        assert!(tidy(CASTS, &mut unit, h));
        // The box-unbox pairs the casts uncover, then whatever casts remain.
        assert!(tidy("boxing (widened)", &mut unit, h));
        let _ = tidy(CASTS, &mut unit, h);
        verified(&unit);
        let text = java(h, &unit);
        assert!(!text.contains("(Object)"), "{text}");
        let l = lines(&text);
        for want in [
            "BigDecimal bigDecimal2 = bigDecimal.add(bigDecimal);",
            "String str2 = \"DECIMAL64\";",
            "String str3 = (String) obj;",
            "long j = (long) i;",
            "boolean z = i > 3;",
            "String str4 = name;",
        ] {
            assert!(l.contains(&want.to_owned()), "`{want}` not in {l:#?}");
        }
    });
}

#[test]
fn casts_whose_type_matters_stay() {
    with_hand("casts_whose_type_matters_stay", |h| {
        let over_obj = h.m("Lt5/Hand;->over(Ljava/lang/Object;)I");
        let pick = h.m("Lt5/Hand;->pick(Ljava/lang/Object;)Ljava/lang/Object;");
        let list_ty = JType::generic(h.ty("Ljava/util/List;"), vec![JTypeArg::Type(integer(h))]);
        let get = call(
            h.m("Ljava/util/List;->get(I)Ljava/lang/Object;"),
            InvokeKind::Interface,
            Some(local(4, list_ty.clone())),
            vec![int(0)],
            object(h),
        );
        let stmts = vec![
            // An upcast feeding an overloaded call: over(Object), not over(String).
            declare(
                2,
                call(
                    over_obj,
                    InvokeKind::Static,
                    None,
                    vec![cast(object(h), s1(h))],
                    JType::INT,
                ),
            ),
            // A cast to another type (a ClassCastException at run time).
            declare(3, cast(integer(h), cast(object(h), s1(h)))),
            // A generic value: its cast checks heap pollution.
            declare(5, cast(integer(h), cast(object(h), get))),
            // A generic method whose result is inferred from its target without the cast.
            declare(
                6,
                cast(
                    h.string(),
                    cast(
                        object(h),
                        call(pick, InvokeKind::Static, None, vec![s1(h)], h.string()),
                    ),
                ),
            ),
            // A constant: `(Object) "x"` is none, `"x"` is one.
            declare(7, cast(h.string(), cast(object(h), h.s("x")))),
            ret(int(0)),
        ];
        let mut unit = host(
            h,
            vec![
                JType::INT,
                integer(h),
                list_ty,
                integer(h),
                h.string(),
                h.string(),
            ],
            stmts.clone(),
        );
        assert!(!tidy(CASTS, &mut unit, h), "{}", java(h, &unit));
        assert_eq!(body_of(&unit), &stmts);
    });
}

#[test]
fn box_unbox_pairs_fold_and_constants_keep_them() {
    with_hand("box_unbox_pairs_fold_and_constants_keep_them", |h| {
        let long_value = h.m("Ljava/lang/Integer;->longValue()J");
        let stmts = vec![
            // Kept: the box of a constant operand (Integer.valueOf(5) is no constant).
            declare(2, int_value(h, box_int(h, int(5)))),
            // Kept: another primitive (longValue of an Integer is a conversion).
            declare(
                3,
                call(
                    long_value,
                    InvokeKind::Virtual,
                    Some(box_int(h, i0())),
                    Vec::new(),
                    JType::LONG,
                ),
            ),
            // Folded: the pair, under a cast.
            declare(4, cast(JType::LONG, int_value(h, box_int(h, i0())))),
            ret(int(0)),
        ];
        let mut unit = host(h, vec![JType::INT, JType::LONG, JType::LONG], stmts);
        assert!(tidy("boxing (widened)", &mut unit, h));
        let l = lines(&java(h, &unit));
        // The unboxing goes (the slot unboxes), the box of the constant stays.
        assert!(
            l.contains(&"int i2 = Integer.valueOf(5);".to_owned()),
            "{l:?}"
        );
        assert!(
            l.iter()
                .any(|x| x.contains("Integer.valueOf(i).longValue()")),
            "{l:?}"
        );
        assert!(l.iter().any(|x| x.ends_with("= (long) i;")), "{l:?}");
    });
}

#[test]
fn the_check_shapes_tidy_together() {
    with_hand("the_check_shapes_tidy_together", |h| {
        let boolean = h.class("Ljava/lang/Boolean;");
        let equals = h.m("Ljava/lang/String;->equals(Ljava/lang/Object;)Z");
        let boolean_value = h.m("Ljava/lang/Boolean;->booleanValue()Z");
        // Boolean.valueOf((Boolean) (Object) Boolean.valueOf(((String) "4680").equals(s)))
        //     .booleanValue();
        let inner = box_bool(
            h,
            call(
                equals,
                InvokeKind::Virtual,
                Some(cast(h.string(), h.s("4680"))),
                vec![s1(h)],
                JType::BOOLEAN,
            ),
        );
        let check = call(
            boolean_value,
            InvokeKind::Virtual,
            Some(call(
                h.m("Ljava/lang/Boolean;->valueOf(Z)Ljava/lang/Boolean;"),
                InvokeKind::Static,
                None,
                vec![cast(boolean.clone(), cast(object(h), inner))],
                boolean,
            )),
            Vec::new(),
            JType::BOOLEAN,
        );
        // if (((Integer) (Object) Integer.valueOf(s.hashCode()) & 0xF) < 0) { return 1; }
        // else { <check>; return 2; }
        let masked = bin(
            JBinOp::And,
            cast(integer(h), cast(object(h), box_int(h, hash(h, s1(h))))),
            int(15),
            JType::INT,
        );
        let stmts = vec![if_(
            bool_op(JBinOp::Lt, masked, int(0)),
            vec![ret(int(1))],
            vec![expr_stmt(check), ret(int(2))],
        )];
        let mut unit = host(h, Vec::new(), stmts);
        tidy_all(&mut unit, h);
        verified(&unit);
        assert_eq!(lines(&java(h, &unit)), ["str.hashCode();", "return 2;"]);
    });
}

// ---------------------------------------------------------------------------------------
// Legalise over a bare `throw null`

#[test]
fn legalise_marks_a_checked_catch_over_a_bare_throw_null() {
    with_hand(
        "legalise_marks_a_checked_catch_over_a_bare_throw_null",
        |h| {
            let io = h.class("Ljava/io/IOException;");
            let exception = h.class("Ljava/lang/Exception;");
            let clause = |ty: &JType, param: u32| CatchClause {
                types: vec![ty.clone()],
                param: LocalId(param),
                body: vec![ret(int(1))],
            };
            let null = Expr::lit(Literal::Null, JType::Null);
            let try_ = |body: Vec<Stmt>, ty: &JType, param: u32| Stmt::Try {
                resources: Vec::new(),
                body,
                catches: vec![clause(ty, param)],
                finally: None,
            };
            let stmts = vec![
                // `throw null` throws a NullPointerException: javac counts no IOException,
                // so the clause needs a throw of IOException; the bare `throw null` itself
                // becomes `throw (IOException) null`, which throws the same exception.
                if_(
                    bool_op(JBinOp::Gt, i0(), int(0)),
                    vec![try_(vec![Stmt::Throw(null.clone())], &io, 2)],
                    Vec::new(),
                ),
                // A bare `throw null` inside a nested try is not claimed (its own clauses
                // could catch it): the outer clause gets the `if (false)` statement.
                if_(
                    bool_op(JBinOp::Lt, i0(), int(0)),
                    vec![try_(
                        vec![try_(vec![Stmt::Throw(null.clone())], &exception, 5)],
                        &io,
                        4,
                    )],
                    Vec::new(),
                ),
                // `throw (IOException) null` counts as a throw of IOException (JLS §11.2.2).
                try_(vec![Stmt::Throw(cast(io.clone(), null))], &io, 3),
            ];
            let vars = vec![io.clone(), io.clone(), io.clone(), exception.clone()];
            let mut unit = host(h, vars, stmts);
            assert!(legalise(&mut unit, h));
            verified(&unit);
            let text = java(h, &unit);
            assert_eq!(text.matches("if (false) {").count(), 1, "{text}");
            assert_eq!(
                text.matches("throw (IOException) null;").count(),
                3,
                "{text}"
            );
            assert_eq!(text.matches("throw null;").count(), 1, "{text}");
            let marker = text.find("if (false) {").unwrap();
            let bare = text.find("throw null;").unwrap();
            assert!(marker < bare, "{text}");
            // A second run changes nothing (legalise runs again after a rebuild).
            assert!(!legalise(&mut unit, h), "{}", java(h, &unit));
        },
    );
}

#[test]
fn every_tidy_pass_of_the_run_is_listed_in_order() {
    let names: Vec<&str> = dexrs_idioms::tidy::passes()
        .iter()
        .map(|p| p.name())
        .collect();
    for n in [FACTS, UNUSED, CASTS] {
        assert!(names.contains(&n), "{n} not in {names:?}");
        assert!(dexrs_idioms::tidy::TIDY_ORDER.contains(&n), "{n}");
    }
    let at = |n: &str| names.iter().position(|x| *x == n).unwrap();
    assert!(at(CASTS) < at("boxing (widened)"));
    assert!(at("boxing (widened)") < at(FACTS));
    assert!(at(FACTS) < at(UNUSED));
    assert!(
        dexrs_idioms::tidy::passes_for(&dexrs_idioms::tidy::IdiomOptions::with_tidy(false))
            .is_empty()
    );
    // The purity table is sorted and every entry carries its reason.
    let table = dexrs_idioms::tidy::PURE_MEMBERS;
    assert!(table.windows(2).all(|w| w[0].member < w[1].member));
    assert!(table.iter().all(|p| !p.reason.is_empty()));
    assert!(
        table
            .iter()
            .any(|p| p.member == "Ljava/lang/Boolean;->valueOf(Z)Ljava/lang/Boolean;")
    );
}

// ---------------------------------------------------------------------------------------
// Conditionals over two numeric boxes

fn long_box(h: &Hand<'_>) -> JType {
    h.class("Ljava/lang/Long;")
}

/// `c ? t : f` of type `ty`.
fn cond(c: Expr, t: Expr, f: Expr, ty: JType) -> Expr {
    Expr::synth(
        ExprKind::Cond {
            c: Box::new(c),
            t: Box::new(t),
            e: Box::new(f),
        },
        ty,
    )
}

/// `Long.valueOf(x)`.
fn box_long(h: &Hand<'_>, x: Expr) -> Expr {
    call(
        h.m("Ljava/lang/Long;->valueOf(J)Ljava/lang/Long;"),
        InvokeKind::Static,
        None,
        vec![x],
        long_box(h),
    )
}

#[test]
fn a_conditional_over_two_boxes_unboxes_and_keeps_its_exception() {
    with_hand(
        "a_conditional_over_two_boxes_unboxes_and_keeps_its_exception",
        |h| {
            // Integer num = null; Long obj = null; boolean z = i > 0;
            // z ? num : obj;  (an unused value, printed as a declaration)
            // if (((z ? num : obj) & 1L) < 0L) { return 1; } return 0;
            // JLS §15.25 makes both conditionals numeric (`long`): the branch taken is
            // unboxed, and for i > 0 the first one throws NullPointerException. Neither
            // the statement nor the `if` may go.
            let z = || local(4, JType::BOOLEAN);
            let pick = || {
                cond(
                    z(),
                    local(2, integer(h)),
                    local(3, long_box(h)),
                    JType::LONG,
                )
            };
            let stmts = || {
                vec![
                    declare(2, Expr::lit(Literal::Null, integer(h))),
                    declare(3, Expr::lit(Literal::Null, long_box(h))),
                    declare(4, bool_op(JBinOp::Gt, i0(), int(0))),
                    expr_stmt(pick()),
                    if_(
                        bool_op(
                            JBinOp::Lt,
                            bin(JBinOp::And, pick(), long(1), JType::LONG),
                            long(0),
                        ),
                        vec![ret(int(1))],
                        Vec::new(),
                    ),
                    ret(int(0)),
                ]
            };
            let vars = vec![integer(h), long_box(h), JType::BOOLEAN, JType::LONG];
            for pass in [FACTS, UNUSED] {
                let mut unit = host(h, vars.clone(), stmts());
                tidy(pass, &mut unit, h);
                verified(&unit);
                let l = lines(&java(h, &unit));
                assert!(
                    l.iter()
                        .any(|x| !x.starts_with("if (") && x.contains(" ? ")),
                    "{pass}: {l:?}"
                );
                assert!(l.iter().any(|x| x.starts_with("if (")), "{pass}: {l:?}");
            }
            // Boxes proven non-null unbox without throwing: the fact decides the `if`
            // and the unused value goes.
            let safe = || cond(z(), box_int(h, i0()), box_long(h, long(7)), JType::LONG);
            let stmts = vec![
                declare(4, bool_op(JBinOp::Gt, i0(), int(0))),
                expr_stmt(safe()),
                if_(
                    bool_op(
                        JBinOp::Lt,
                        bin(JBinOp::And, safe(), long(1), JType::LONG),
                        long(0),
                    ),
                    vec![ret(int(1))],
                    Vec::new(),
                ),
                ret(int(0)),
            ];
            let mut unit = host(h, vars, stmts);
            tidy_all(&mut unit, h);
            verified(&unit);
            let l = lines(&java(h, &unit));
            assert!(!l.iter().any(|x| x.starts_with("if (")), "{l:?}");
            assert!(!l.iter().any(|x| x.contains(" ? ")), "{l:?}");
        },
    );
}

#[test]
fn legalise_casts_a_branch_of_a_reference_conditional_over_two_boxes() {
    with_hand(
        "legalise_casts_a_branch_of_a_reference_conditional_over_two_boxes",
        |h| {
            let z = || local(6, JType::BOOLEAN);
            let num = || local(2, integer(h));
            let obj = || local(3, long_box(h));
            let stmts = vec![
                declare(2, box_int(h, i0())),
                declare(3, Expr::lit(Literal::Null, long_box(h))),
                declare(6, bool_op(JBinOp::Gt, i0(), int(0))),
                // Object o = z ? num : obj;  (a reference phi)
                declare(4, cond(z(), num(), obj(), object(h))),
                // Integer same = z ? num : num;  (one box type: a reference conditional)
                declare(5, cond(z(), num(), num(), integer(h))),
                // long l = z ? num : obj;  (a primitive phi: it unboxes in the bytecode too)
                declare(7, cond(z(), num(), obj(), JType::LONG)),
                ret(int(0)),
            ];
            let vars = vec![
                integer(h),
                long_box(h),
                object(h),
                integer(h),
                JType::BOOLEAN,
                JType::LONG,
            ];
            let mut unit = host(h, vars, stmts);
            assert!(legalise(&mut unit, h));
            verified(&unit);
            let l = lines(&java(h, &unit));
            let decl = |head: &str| {
                l.iter()
                    .find(|x| x.starts_with(head))
                    .unwrap_or_else(|| panic!("no {head} in {l:?}"))
                    .clone()
            };
            assert!(decl("Object ").contains("? (Object) "), "{l:?}");
            assert!(!decl("Integer num2 = ").contains('('), "{l:?}");
            assert!(!decl("long ").contains("(Object)"), "{l:?}");
            // Legalise again: the cast branch is no box, nothing more to do.
            assert!(!legalise(&mut unit, h));
        },
    );
}

// ---------------------------------------------------------------------------------------
// Whole pipeline

fn data(rel: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/data/tidy5")
        .join(rel)
}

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

/// Every unit of `p` printed with tidy on or off: (path, text), and the methods below the
/// statement tier.
fn export(p: &Program<'_>, tidy: bool) -> (Vec<(String, String)>, Vec<String>) {
    let opts = DecompileOptions {
        tidy,
        ..DecompileOptions::default()
    };
    let hooks = Hooks::none();
    let plan = dexrs_decompile::plan(p, &opts, &hooks);
    let mut sources = Vec::new();
    let mut low = Vec::new();
    for unit in plan.unit_ids() {
        let o = dexrs_decompile::decompile_unit(p, &plan, unit, &opts, &hooks).expect("unit");
        for m in &o.methods {
            if m.has_code && m.hidden.is_none() && m.tier > Tier::Statement {
                low.push(format!("{} {:?} {:?}", m.name, m.tier, m.reasons));
            }
        }
        sources.push((o.path, o.text));
    }
    (sources, low)
}

/// The text of the method of `unit` whose declaration contains `head`, to its closing brace.
fn method<'a>(unit: &'a str, head: &str) -> &'a str {
    let start = unit
        .find(head)
        .unwrap_or_else(|| panic!("no `{head}` in\n{unit}"));
    let end = unit[start..]
        .find("\n    }\n")
        .map_or(unit.len(), |i| start + i + 6);
    &unit[start..end]
}

fn unit_text<'a>(sources: &'a [(String, String)], file: &str) -> &'a str {
    sources
        .iter()
        .find(|(p, _)| p.ends_with(file))
        .map_or_else(|| panic!("no unit {file}"), |(_, t)| t.as_str())
}

/// Compiles `sources` with javacheck into `dir/classes`.
fn compile(jc: &dexrs_testkit::Javacheck, dir: &Path, sources: &[(String, String)]) -> PathBuf {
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
                ("classpath", JsonValue::strs(Vec::<String>::new())),
                ("output", JsonValue::str(&out.display().to_string())),
            ]),
            Duration::from_secs(600),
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

#[test]
fn pipeline_shapes_print_tidy() {
    let Ok(set) = dexrs_decompile::embedded_framework() else {
        eprintln!("pipeline_shapes_print_tidy: skipped, no embedded framework");
        return;
    };
    let ((on, low), (off, _)) = with_program(&data("tidy5.dex"), &set, |p| {
        (export(p, true), export(p, false))
    });
    assert!(low.is_empty(), "{low:?}");
    let on_text = unit_text(&on, "t5/Facts.java");
    let off_text = unit_text(&off, "t5/Facts.java");
    let m = |head: &str| (method(off_text, head), method(on_text, head));
    // Integral facts: the conditions and the remainder fold.
    let (before, after) = m("int remOne(");
    assert!(before.contains("% 1"), "{before}");
    assert!(!after.contains("% 1") && !after.contains("if ("), "{after}");
    let (before, after) = m("long remLong(");
    assert!(before.contains("% -1L"), "{before}");
    assert!(after.contains("return 0L + j;"), "{after}");
    let (_, after) = m("int maskHash(");
    assert!(
        after.contains("str.hashCode();\n        return 2;"),
        "{after}"
    );
    let (_, after) = m("int maskLong(");
    assert!(
        after.contains("return 7;") && !after.contains("if ("),
        "{after}"
    );
    let (_, after) = m("int maskTernary(");
    assert!(after.contains("return 7 + i;"), "{after}");
    // Kept: floating remainder, negative mask, array read.
    for head in ["int floatRem(", "int negMask(", "int arrayMask("] {
        let (before, after) = m(head);
        assert!(before.contains("if ("), "{before}");
        assert!(after.contains("if ("), "{after}");
    }
    // Unused pure expressions: the pure statements go, the effects stay.
    let (before, after) = m("int unused(");
    assert!(before.contains("Boolean.valueOf(\"4680\".equals(str)).booleanValue();"));
    assert!(!after.contains("Boolean.valueOf"), "{after}");
    assert!(!after.contains("nanoTime"), "{after}");
    assert!(after.contains("str.hashCode();"), "{after}");
    assert!(
        after.contains("str.length();\n        return str.length();"),
        "{after}"
    );
    // The box-unbox pair.
    let (before, after) = m("long boxPair(");
    assert!(before.contains("Integer.valueOf("), "{before}");
    assert!(
        after.contains("return (long) Integer.parseInt(str);"),
        "{after}"
    );
    // A cast to another type stays.
    let (_, after) = m("int wrongCast(");
    assert!(
        after.contains("(Integer) (Object) String.valueOf(i)"),
        "{after}"
    );
    // Legalise: the checked catch over a bare `throw null` makes that throw a throw of the
    // caught class (tidy off), with no `if (false)` statement; with tidy on the dead checked
    // catch goes, and the multi-catch keeps its clause and the cast throw.
    let (before, after) = m("int nullCatch(");
    assert!(before.contains("throw (IOException) null;"), "{before}");
    assert!(!before.contains("if (false) {"), "{before}");
    assert!(!after.contains("catch ("), "{after}");
    let (before, after) = m("int nullMulti(");
    for text in [before, after] {
        assert!(text.contains("throw (IOException) null;"), "{text}");
    }
}

#[test]
fn pipeline_shapes_recompile_and_run_alike() {
    let Some(jc) = dexrs_testkit::javacheck_or_skip("pipeline_shapes_recompile_and_run_alike")
    else {
        return;
    };
    let Ok(set) = dexrs_decompile::embedded_framework() else {
        eprintln!("pipeline_shapes_recompile_and_run_alike: skipped, no embedded framework");
        return;
    };
    let ((on, low), (off, _)) = with_program(&data("tidy5.dex"), &set, |p| {
        (export(p, true), export(p, false))
    });
    assert!(low.is_empty(), "{low:?}");
    let scratch = ScratchDir::new("tidy5-exec");
    let off_classes = compile(jc, &scratch.join("off"), &off);
    let on_classes = compile(jc, &scratch.join("on"), &on);
    let input = JsonValue::object([
        ("variant", JsonValue::str("tidy5")),
        (
            "sets",
            JsonValue::Array(vec![JsonValue::object([
                ("name", JsonValue::str("tidy-on-vs-off")),
                (
                    "original",
                    JsonValue::strs([off_classes.display().to_string()]),
                ),
                (
                    "recompiled",
                    JsonValue::strs([on_classes.display().to_string()]),
                ),
            ])]),
        ),
    ]);
    let result = jc
        .run_with_timeout("exec", &input, Duration::from_secs(900))
        .unwrap();
    let count = |v: &JsonValue, key: &str| v.get(key).and_then(JsonValue::as_u64).unwrap_or(0);
    let totals = result.get("totals").unwrap();
    for s in result.get("sets").map(JsonValue::items).unwrap_or_default() {
        assert!(s.get("error").is_none(), "{}", result.to_pretty());
        let c = s.get("counts").unwrap();
        eprintln!(
            "{}: {} subjects, {} executed, {} calls, {} executed calls",
            s.get("name")
                .and_then(JsonValue::as_string)
                .unwrap_or_default(),
            count(c, "subjects"),
            count(c, "subjects_executed"),
            count(c, "calls"),
            count(c, "executed"),
        );
        assert!(count(c, "subjects_executed") >= 12, "{}", s.to_pretty());
    }
    assert_eq!(count(totals, "differences"), 0, "{}", result.to_pretty());
    assert_eq!(count(totals, "abandoned"), 0, "{}", result.to_pretty());
}

// ---------------------------------------------------------------------------------------
// Conditionals over two numeric boxes, against the bytecode

/// Calls the methods of `t5.Boxes` and checks each result against what the bytecode does
/// (it moves a reference): the very object of the branch taken, `null` included.
const BOX_DRIVER: &str = r#"
import java.util.ArrayList;
import java.util.List;

public class BoxDriver {
    static void check(boolean ok, String what) {
        if (!ok) {
            throw new AssertionError(what);
        }
    }

    public static void main(String[] args) {
        Integer five = Integer.valueOf(5);
        Long seven = Long.valueOf(7L);
        Character c = Character.valueOf('c');
        check(t5.Boxes.mixBox(true, five, seven) == five, "mixBox(true, 5, 7L) is the Integer");
        check(t5.Boxes.mixBox(false, five, seven) == seven, "mixBox(false, 5, 7L) is the Long");
        check(t5.Boxes.mixBox(false, five, null) == null, "mixBox(false, 5, null) is null");
        check(t5.Boxes.mixBox(true, null, seven) == null, "mixBox(true, null, 7L) is null");
        check(t5.Boxes.mixChar(true, five, c) == five, "mixChar(true, 5, 'c') is the Integer");
        check(t5.Boxes.mixChar(false, five, c) == c, "mixChar(false, 5, 'c') is the Character");
        check(t5.Boxes.mixChar(false, five, null) == null, "mixChar(false, 5, null) is null");
        List<Integer> ints = new ArrayList<>();
        ints.add(five);
        List<Long> longs = new ArrayList<>();
        longs.add(null);
        check(t5.Boxes.lists(true, ints, longs) == five, "lists(true) is the Integer");
        check(t5.Boxes.lists(false, ints, longs) == null, "lists(false) is null");
        check(t5.Boxes.sameBox(false, five, null) == null, "sameBox(false, 5, null) is null");
        check(t5.Boxes.primBox(true, five, seven) == 5L, "primBox(true, 5, 7L) is 5L");
        check(t5.Boxes.primBox(false, five, seven) == 7L, "primBox(false, 5, 7L) is 7L");
        System.out.println("ok");
    }
}
"#;

#[test]
fn reference_conditionals_over_two_boxes_print_cast_and_run_as_the_bytecode() {
    let Ok(set) = dexrs_decompile::embedded_framework() else {
        eprintln!("reference_conditionals_over_two_boxes_print_cast: skipped, no framework");
        return;
    };
    let exports = with_program(&data("tidy5_boxes.dex"), &set, |p| {
        [export(p, true), export(p, false)]
    });
    for (sources, low) in &exports {
        assert!(low.is_empty(), "{low:?}");
        let text = unit_text(sources, "t5/Boxes.java");
        let has = |head: &str, needle: &str| {
            let m = method(text, head);
            assert!(m.contains(needle), "`{needle}` not in\n{m}");
        };
        has("Number mixBox(", "? (Number) ");
        has("Object mixChar(", "? (Object) ");
        // The variable the phi stands for is typed `Number` there (both values are).
        has("Object lists(", "? (Number) ");
        for head in ["Integer sameBox(", "long primBox("] {
            let m = method(text, head);
            assert!(!m.contains("(Number)") && !m.contains("(Object)"), "{m}");
        }
    }
    let Some(jc) = dexrs_testkit::javacheck_or_skip("reference_conditionals_over_two_boxes") else {
        return;
    };
    let Ok(jdk) = dexrs_testkit::jdk() else {
        eprintln!("reference_conditionals_over_two_boxes: skipped, no JDK");
        return;
    };
    let scratch = ScratchDir::new("tidy5-boxes");
    for (k, (sources, _)) in exports.iter().enumerate() {
        let mut all = sources.clone();
        all.push(("BoxDriver.java".to_owned(), BOX_DRIVER.to_owned()));
        let classes = compile(jc, &scratch.join(format!("t{k}")), &all);
        let out = std::process::Command::new(&jdk.java)
            .arg("-cp")
            .arg(&classes)
            .arg("BoxDriver")
            .output()
            .unwrap();
        let stdout = String::from_utf8_lossy(&out.stdout);
        assert!(
            out.status.success() && stdout.trim() == "ok",
            "{}\n{stdout}\n{}",
            out.status,
            String::from_utf8_lossy(&out.stderr)
        );
    }
}

// ---------------------------------------------------------------------------------------
// Hostile bodies: fuel, depth and flat lists

/// The passes of the run.
const P5_PASSES: [&str; 4] = [FACTS, UNUSED, CASTS, "boxing (widened)"];

/// The idiom fixpoint's budget for a unit of `nodes` nodes, as the driver gives it.
fn driver_budget(nodes: u64) -> u64 {
    let o = DecompileOptions::default();
    o.budgets
        .idioms
        .saturating_add(o.budgets.idioms_per_node.saturating_mul(nodes))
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

fn node_count(unit: &UnitAst) -> u64 {
    dexrs_idioms::walk::node_count(body_of(unit)) as u64
}

/// Runs pass `name` once over `unit` with `budget`; returns the fuel used and whether it
/// ran out.
fn run_on(name: &str, unit: &mut UnitAst, h: &Hand<'_>, budget: u64) -> (u64, bool) {
    let lift = lift(h.program);
    let facts = h.facts(&lift);
    let pass = dexrs_idioms::tidy::passes()
        .into_iter()
        .find(|p| p.name() == name)
        .unwrap_or_else(|| panic!("pass {name}"));
    let mut fuel = Fuel::new(budget);
    pass.run(unit, &facts, &mut fuel);
    (budget - fuel.remaining(), fuel.is_exhausted())
}

/// Runs every pass of the run once over the body `make` builds, with the driver's budget:
/// the budget must not run out, the fuel used must stay within `per_node` units per node
/// ([`BOXING_PER_NODE`] for boxing (widened)), and the body must stay verifiable.
fn linear(label: &str, h: &Hand<'_>, make: &dyn Fn() -> UnitAst, per_node: u64) {
    for p in P5_PASSES {
        let per_node = if p == "boxing (widened)" {
            per_node.max(BOXING_PER_NODE)
        } else {
            per_node
        };
        let mut unit = make();
        let nodes = node_count(&unit);
        let t = Instant::now();
        let (used, out) = run_on(p, &mut unit, h, driver_budget(nodes));
        eprintln!(
            "{label} / {p}: {nodes} nodes, {used} units ({}/node), {:?}",
            used / nodes.max(1),
            t.elapsed()
        );
        assert!(!out, "{label} / {p}: the budget ran out");
        assert!(
            used <= per_node.saturating_mul(nodes),
            "{label} / {p}: {used} units for {nodes} nodes"
        );
        verified(&unit);
    }
}

/// `(i & 1) >= 0`, decided `true` without an effect.
fn mask_true() -> Expr {
    bool_op(
        JBinOp::Ge,
        bin(JBinOp::And, i0(), int(1), JType::INT),
        int(0),
    )
}

/// `(s.hashCode() & 1) < 0`, decided `false` after the call.
fn mask_false_call(h: &Hand<'_>) -> Expr {
    bool_op(
        JBinOp::Lt,
        bin(JBinOp::And, hash(h, s1(h)), int(1), JType::INT),
        int(0),
    )
}

/// `Hand.f = e;`
fn store_f(h: &Hand<'_>, e: Expr) -> Stmt {
    expr_common::hand::assign(
        Expr::synth(
            ExprKind::Field {
                obj: None,
                field: h.f("Lt5/Hand;->f:I"),
            },
            JType::INT,
        ),
        e,
    )
}

/// The depth of the deep bodies: close to what `dexrs_ast::verify` accepts.
const DEEP: usize = 190;

/// The fuel per node a pass of the run may use on a hostile body (a pass of the earlier
/// rows uses up to 40 on theirs; the idiom budget is 400 per node for some 60 passes).
const PER_NODE: u64 = 40;

/// The fuel per node boxing (widened) may use: it types an operand at each level of a deep
/// chain, some 100 units per node at depth 190 (as at the base of the run, before its
/// forms were widened); the bound keeps it from growing.
const BOXING_PER_NODE: u64 = 120;

#[test]
fn hostile_deep_expressions_stay_linear() {
    on_small_stack(|| {
        with_hand("hostile_deep_expressions_stay_linear", |h| {
            // Hand.f = s.hashCode() % 1 + i + i + ... (190 deep, left and right): the
            // remainder keeps its call (s may be null), so the shape stays every round.
            for right in [false, true] {
                let make = || {
                    let mut body = Vec::new();
                    for _ in 0..20 {
                        let mut e = bin(JBinOp::Rem, hash(h, s1(h)), int(1), JType::INT);
                        for _ in 0..DEEP {
                            e = if right {
                                bin(JBinOp::Add, i0(), e, JType::INT)
                            } else {
                                bin(JBinOp::Add, e, i0(), JType::INT)
                            };
                        }
                        body.push(store_f(h, e));
                    }
                    body.push(ret(i0()));
                    host(h, Vec::new(), body)
                };
                linear(
                    &format!("persistent add chain, right {right}"),
                    h,
                    &make,
                    PER_NODE,
                );
            }
            // Hand.f = (s.hashCode() + i + ... (190 deep)) % 1: a deep operand under the
            // shape; and Hand.f = ((s.hashCode() % 1) % 1) ... % 1, 190 remainders.
            let make = || {
                let mut e = hash(h, s1(h));
                for _ in 0..DEEP {
                    e = bin(JBinOp::Add, e, i0(), JType::INT);
                }
                let deep_operand = bin(JBinOp::Rem, e, int(1), JType::INT);
                let mut e = hash(h, s1(h));
                for _ in 0..DEEP {
                    e = bin(JBinOp::Rem, e, int(1), JType::INT);
                }
                host(
                    h,
                    Vec::new(),
                    vec![store_f(h, deep_operand), store_f(h, e), ret(i0())],
                )
            };
            linear("deep operands of remainders", h, &make, PER_NODE);
            // s.hashCode() + i + ... (190 deep); and i + i + ...: unused values, the first
            // reduced to its call, the second gone.
            let make = || {
                let mut e = hash(h, s1(h));
                let mut p = i0();
                for _ in 0..DEEP {
                    e = bin(JBinOp::Add, e, i0(), JType::INT);
                    p = bin(JBinOp::Add, p, i0(), JType::INT);
                }
                host(h, Vec::new(), vec![expr_stmt(e), expr_stmt(p), ret(i0())])
            };
            linear("deep unused values", h, &make, PER_NODE);
            // if (((((s.hashCode() & 1) < 0 || i == -1) && i == 0) && i == 1) ...) { .. }:
            // undecided, a mask deep in a left-nested && chain.
            let make = || {
                let mut c = bool_op(
                    JBinOp::CondOr,
                    mask_false_call(h),
                    bool_op(JBinOp::Eq, i0(), int(-1)),
                );
                for k in 0..DEEP / 2 {
                    c = bool_op(JBinOp::CondAnd, c, bool_op(JBinOp::Eq, i0(), int(k as i32)));
                }
                host(
                    h,
                    Vec::new(),
                    vec![if_(c, vec![expr_stmt(hash(h, s1(h)))], vec![]), ret(i0())],
                )
            };
            linear("undecided left && chain", h, &make, PER_NODE);
            // i == 0 && (i == 1 && (... && (i & 1) >= 0)), a statement: decided only at
            // the bottom.
            let make = || {
                let mut c = mask_true();
                for k in 0..DEEP / 2 {
                    c = bool_op(JBinOp::CondAnd, bool_op(JBinOp::Eq, i0(), int(k as i32)), c);
                }
                host(h, Vec::new(), vec![expr_stmt(c), ret(i0())])
            };
            linear("right && statement", h, &make, PER_NODE);
            // i == k ? k : (i == k - 1 ? .. : i % 1): nested conditionals.
            let make = || {
                let mut e = bin(JBinOp::Rem, i0(), int(1), JType::INT);
                for k in 0..DEEP / 2 {
                    e = cond(
                        bool_op(JBinOp::Eq, i0(), int(k as i32)),
                        int(k as i32),
                        e,
                        JType::INT,
                    );
                }
                host(h, Vec::new(), vec![store_f(h, e), ret(i0())])
            };
            linear("nested conditionals", h, &make, PER_NODE);
            // !!!...((s.hashCode() & 1) < 0): a decided `if` under 190 negations.
            let make = || {
                let mut c = mask_false_call(h);
                for _ in 0..DEEP {
                    c = Expr::synth(
                        ExprKind::Unary {
                            op: dexrs_ast::JUnOp::Not,
                            e: Box::new(c),
                        },
                        JType::BOOLEAN,
                    );
                }
                host(
                    h,
                    Vec::new(),
                    vec![if_(c, vec![ret(int(1))], vec![]), ret(i0())],
                )
            };
            linear("negations", h, &make, PER_NODE);
            // (int) (int) ... i, and (Object) ... (Object) s.
            let make = || {
                let mut e = i0();
                for _ in 0..DEEP {
                    e = cast(JType::INT, e);
                }
                let mut o = s1(h);
                for _ in 0..DEEP {
                    o = cast(object(h), o);
                }
                host(h, Vec::new(), vec![store_f(h, e), expr_stmt(o), ret(i0())])
            };
            linear("cast chains", h, &make, PER_NODE);
        });
    });
}

/// The statements of a hostile flat list.
const FLAT: usize = 3_000;

#[test]
fn hostile_flat_lists_stay_linear() {
    on_small_stack(|| {
        with_hand("hostile_flat_lists_stay_linear", |h| {
            // 3,000 decided `if`s whose live branch declares a local: each splice checks
            // the scope of what follows.
            let make = || {
                let mut body = Vec::new();
                for k in 0..FLAT {
                    body.push(if_(
                        mask_false_call(h),
                        vec![ret(int(-1))],
                        vec![
                            declare(2 + k as u32, int(k as i32)),
                            expr_stmt(hash(h, s1(h))),
                        ],
                    ));
                }
                body.push(ret(i0()));
                host(h, vec![JType::INT; FLAT], body)
            };
            linear("decided ifs", h, &make, PER_NODE);
            // 3,000 unused pure statements and 3,000 empty `if`s.
            let make = || {
                let mut body = Vec::new();
                for k in 0..FLAT {
                    let b = box_bool(h, bool_op(JBinOp::Eq, i0(), int(k as i32)));
                    body.push(expr_stmt(call(
                        h.m("Ljava/lang/Boolean;->booleanValue()Z"),
                        InvokeKind::Virtual,
                        Some(b),
                        Vec::new(),
                        JType::BOOLEAN,
                    )));
                    body.push(if_(
                        bool_op(JBinOp::Eq, i0(), int(k as i32)),
                        vec![],
                        vec![],
                    ));
                }
                body.push(ret(i0()));
                host(h, Vec::new(), body)
            };
            linear("unused statements", h, &make, PER_NODE);
        });
    });
}

#[test]
fn a_deep_persistent_shape_keeps_the_unit_within_the_idiom_budget() {
    on_small_stack(|| {
        with_hand(
            "a_deep_persistent_shape_keeps_the_unit_within_the_idiom_budget",
            |h| {
                // 100 statements Hand.f = s.hashCode() % 1 + i + ... (190 deep): before the
                // integral facts pass surveyed each expression once, it spent some 244 units
                // per node in one run and the unit ran out of its budget. The budget here
                // is the driver's per-node part alone (no fixed part), which the §8 passes
                // and the tidy passes together must fit in.
                for right in [false, true] {
                    let mut body = Vec::new();
                    for _ in 0..100 {
                        let mut e = bin(JBinOp::Rem, hash(h, s1(h)), int(1), JType::INT);
                        for _ in 0..DEEP {
                            e = if right {
                                bin(JBinOp::Add, i0(), e, JType::INT)
                            } else {
                                bin(JBinOp::Add, e, i0(), JType::INT)
                            };
                        }
                        body.push(store_f(h, e));
                    }
                    body.push(ret(i0()));
                    let mut unit = host(h, Vec::new(), body);
                    verified(&unit);
                    let nodes = node_count(&unit);
                    let lift = lift(h.program);
                    let facts = h.facts(&lift);
                    let budget = DecompileOptions::default()
                        .budgets
                        .idioms_per_node
                        .saturating_mul(nodes);
                    let mut fuel = Fuel::new(budget);
                    let t = Instant::now();
                    let r = dexrs_idioms::tidy::run_idioms_with(
                        &mut unit,
                        &facts,
                        dexrs_idioms::IdiomTarget::Java,
                        &dexrs_idioms::tidy::IdiomOptions::default(),
                        &mut fuel,
                    );
                    let used = budget - fuel.remaining();
                    eprintln!(
                        "persistent unit, right {right}: {nodes} nodes, {used} of {budget} \
                         units ({}/node), {} rounds, {:?}",
                        used / nodes.max(1),
                        r.rounds,
                        t.elapsed()
                    );
                    assert!(!r.budget_exhausted, "right {right}: {used} of {budget}");
                    verified(&unit);
                }
            },
        );
    });
}

#[test]
fn every_partial_run_leaves_a_verifiable_body() {
    on_small_stack(|| {
        with_hand("every_partial_run_leaves_a_verifiable_body", |h| {
            // A body with every shape of the run, each pass run on budgets 0, 3, 6, ..,
            // 2,400: whatever a pass did before its fuel ran out leaves a body verify
            // accepts.
            let make = || {
                let mut body = Vec::new();
                for k in 0..4u32 {
                    body.push(if_(
                        mask_false_call(h),
                        vec![ret(int(-1))],
                        vec![declare(2 + k, int(k as i32)), expr_stmt(hash(h, s1(h)))],
                    ));
                    body.push(declare(10 + k, bin(JBinOp::Rem, i0(), int(1), JType::INT)));
                    body.push(expr_stmt(box_int(h, hash(h, s1(h)))));
                    body.push(expr_stmt(cast(h.string(), cast(object(h), s1(h)))));
                    body.push(store_f(
                        h,
                        cond(mask_true(), int(k as i32), i0(), JType::INT),
                    ));
                    body.push(expr_stmt(int_value(h, box_int(h, i0()))));
                }
                body.push(ret(i0()));
                host(h, vec![JType::INT; 16], body)
            };
            for p in P5_PASSES {
                for k in (0..=2_400).step_by(3) {
                    let mut unit = make();
                    run_on(p, &mut unit, h, k);
                    for m in &unit.classes[0].members {
                        if let MemberAst::Method(m) = m {
                            if let Err(e) = dexrs_ast::verify(&m.body, m.kind) {
                                panic!("{p} at fuel {k}: {e}");
                            }
                        }
                    }
                }
            }
        });
    });
}
