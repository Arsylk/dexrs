//! The try tidy passes of `docs/DECOMPILE.md` §8.1: dead checked catches and adjacent try
//! statements (the arithmetic signs extension of plugin run P4c is tested in
//! `tidy_expr.rs`).
//!
//! Two kinds of tests:
//!
//! - **Hand-built bodies** (the method `host` of `tests/data/tidy_try/hand`, re-declared with
//!   the body the test writes): a positive test per rewrite and a negative test for each case
//!   its condition excludes (`catch (Exception e)`, `catch (Throwable t)` and
//!   `catch (RuntimeException e)` kept; a checked catch over a body with a call, over a
//!   `throw` of a possibly matching type, over a `throw` of `null` cast to a related class
//!   (which javac counts as a throw of that class), of a class outside the known hierarchy
//!   kept; handlers that can complete normally, different handlers, a try with a `finally`
//!   and a labeled first try not merged), the declarations the merge moves, a flat list of
//!   thousands of guarded try statements held to the driver's budget, and the declaration
//!   joins of both passes and a merge over a padded local table run at two sizes, their time
//!   held to the growth of their fuel. Each result is checked with `dexrs_ast::verify`.
//! - **Whole pipeline** over `tests/data/tidy_try/tidy_try.dex` (hand-written smali modelled
//!   on `AliCrackme_1`'s `k2015.a1.Check`): exported with tidy on and off, the shapes checked
//!   in the printed Java, both exports compiled by javac (`tools/javacheck`), and the tidy-on
//!   classes run against the tidy-off ones (§13.3's harness): no difference. A test without
//!   java or javacheck is skipped with the reason printed.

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
    CatchClause, Expr, ExprKind, JBinOp, JType, LabelId, Literal, LocalId, MemberAst, MethodKind,
    Stmt, Tier, UnitAst,
};
use dexrs_container::Artifact;
use dexrs_decompile::{DecompileOptions, Hooks};
use dexrs_idioms::UnitFacts;
use dexrs_ir::Fuel;
use dexrs_model::{ClassSet, InvokeKind, Program, Role};
use dexrs_testkit::{JsonValue, ScratchDir};
use expr_common::hand::{Hand, assign, bin, call, cast, int, lift, local};

// ---------------------------------------------------------------------------------------
// Hand-built bodies

const HOST: &str = "Ltt/Hand;->host(ILjava/lang/String;)I";
const PARSE_INT: &str = "Ljava/lang/Integer;->parseInt(Ljava/lang/String;)I";
const TARGET: &str =
    "Ljava/lang/reflect/InvocationTargetException;->getTargetException()Ljava/lang/Throwable;";
const ITE: &str = "Ljava/lang/reflect/InvocationTargetException;";

fn with_hand(test: &str, f: impl FnOnce(&Hand<'_>)) {
    expr_common::with_data("tidy_try/tidy_try_hand", test, |program| {
        let h = Hand::new(program, "Ltt/Hand;", BTreeMap::new());
        f(&h);
    });
}

/// Runs the tidy pass `name` once over `unit` on `fuel`.
fn tidy_on(name: &str, unit: &mut UnitAst, h: &Hand<'_>, fuel: &mut Fuel) -> bool {
    let lift = lift(h.program);
    let facts: UnitFacts<'_> = h.facts(&lift);
    let pass = dexrs_idioms::tidy::passes()
        .into_iter()
        .find(|p| p.name() == name)
        .unwrap_or_else(|| panic!("pass {name}"));
    pass.run(unit, &facts, fuel)
}

fn tidy(name: &str, unit: &mut UnitAst, h: &Hand<'_>) -> bool {
    tidy_on(name, unit, h, &mut Fuel::new(50_000_000))
}

const DEAD: &str = "dead checked catches";
const MERGE: &str = "adjacent try statements";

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

/// The host `static int host(int a, String s)` with locals `vars` (numbered from 2) and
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

/// How many try statements `stmts` hold, nested ones included.
fn tries(stmts: &[Stmt]) -> usize {
    let mut n = 0;
    count_tries(stmts, &mut n);
    n
}

fn count_tries(stmts: &[Stmt], n: &mut usize) {
    for s in stmts {
        if matches!(s, Stmt::Try { .. }) {
            *n += 1;
        }
        for l in s.child_lists() {
            count_tries(l, n);
        }
    }
}

fn x(i: u32) -> Expr {
    local(i, JType::INT)
}

fn set(l: u32, v: Expr) -> Stmt {
    assign(x(l), v)
}

/// `l = a / b;` (throws only an `ArithmeticException`).
fn div(l: u32, a: u32, b: u32) -> Stmt {
    set(l, bin(JBinOp::Div, x(a), x(b), JType::INT))
}

/// `l = Integer.parseInt(s);` (a call: may throw anything).
fn parse(h: &Hand<'_>, l: u32) -> Stmt {
    set(
        l,
        call(
            h.m(PARSE_INT),
            InvokeKind::Static,
            None,
            vec![local(1, h.string())],
            JType::INT,
        ),
    )
}

fn try_(body: Vec<Stmt>, catches: Vec<CatchClause>) -> Stmt {
    Stmt::Try {
        resources: Vec::new(),
        body,
        catches,
        finally: None,
    }
}

fn clause(ty: JType, param: u32, body: Vec<Stmt>) -> CatchClause {
    CatchClause {
        types: vec![ty],
        param: LocalId(param),
        body,
    }
}

/// `catch (InvocationTargetException e) { throw e.getTargetException(); }` with `e` local
/// `param` (of type `InvocationTargetException`).
fn rethrow(h: &Hand<'_>, param: u32) -> CatchClause {
    let ite = h.class(ITE);
    clause(
        ite.clone(),
        param,
        vec![Stmt::Throw(call(
            h.m(TARGET),
            InvokeKind::Virtual,
            Some(local(param, ite)),
            Vec::new(),
            h.class("Ljava/lang/Throwable;"),
        ))],
    )
}

/// `catch (<ty> e) { return -1; }`.
fn returns(ty: JType, param: u32) -> CatchClause {
    clause(ty, param, vec![Stmt::Return(Some(int(-1)))])
}

fn ret(e: Expr) -> Stmt {
    Stmt::Return(Some(e))
}

/// `stmts` after the declarations `int l = a;` of the `int` locals `ls` (initialised from
/// the parameter, so that no declaration joins an assignment).
fn declared(ls: &[u32], stmts: Vec<Stmt>) -> Vec<Stmt> {
    let mut out: Vec<Stmt> = ls
        .iter()
        .map(|l| Stmt::Declare {
            local: LocalId(*l),
            init: Some(x(0)),
        })
        .collect();
    out.extend(stmts);
    out
}

/// The position of the first try statement of `stmts`.
fn first_try(stmts: &[Stmt]) -> usize {
    stmts
        .iter()
        .position(|s| matches!(s, Stmt::Try { .. }))
        .unwrap_or_else(|| panic!("no try in {stmts:#?}"))
}

// ---------------------------------------------------------------------------------------
// Dead checked catches

#[test]
fn dead_checked_catches_go() {
    with_hand("dead_checked_catches_go", |h| {
        let io = h.class("Ljava/io/IOException;");
        let fnf = h.class("Ljava/io/FileNotFoundException;");
        let oops = h.class("Ltt/Oops;");
        let ite = h.class(ITE);
        let arr = JType::INT.array_of();
        // l2, l3: ints; l4: int[]; l5..l9: catch variables.
        let vars = vec![
            JType::INT,
            JType::INT,
            arr.clone(),
            io.clone(),
            ite,
            oops.clone(),
            fnf.clone(),
            io.clone(),
        ];
        let new_arr = Expr::synth(
            ExprKind::NewArray {
                ty: arr.clone(),
                dims: vec![int(3)],
                init: None,
            },
            arr.clone(),
        );
        let mut stmts = declared(&[2, 3], Vec::new());
        stmts.push(Stmt::Declare {
            local: LocalId(4),
            init: Some(Expr::lit(Literal::Null, JType::Null)),
        });
        stmts.extend(vec![
            // Arithmetic, an array creation and an array store: no call, no throw.
            try_(
                vec![div(2, 0, 0), assign(local(4, arr.clone()), new_arr)],
                vec![returns(io.clone(), 5)],
            ),
            try_(
                vec![assign(
                    Expr::synth(
                        ExprKind::ArrayIndex {
                            arr: Box::new(local(4, arr.clone())),
                            idx: Box::new(int(0)),
                        },
                        JType::INT,
                    ),
                    x(2),
                )],
                vec![rethrow(h, 6)],
            ),
            // The program's checked class, and a subclass of IOException, in one statement.
            try_(vec![div(3, 2, 0)], vec![returns(oops, 7), returns(fnf, 8)]),
            // `throw null` throws a NullPointerException, and javac counts no checked
            // exception for it.
            try_(
                vec![Stmt::If {
                    cond: bin(JBinOp::Lt, x(3), int(0), JType::BOOLEAN),
                    then: vec![Stmt::Throw(Expr::lit(Literal::Null, JType::Null))],
                    else_: Vec::new(),
                }],
                vec![returns(io, 9)],
            ),
            ret(x(3)),
        ]);
        let mut unit = host(h, vars, stmts);
        assert!(tidy(DEAD, &mut unit, h));
        verified(&unit);
        let body = body_of(&unit);
        assert_eq!(tries(body), 0, "{body:#?}");
        let java = h.java(&unit);
        assert!(!java.contains("catch"), "{java}");
        assert!(java.contains("arr[0] = i2;"), "{java}");
        // The declaration before the first statement joined the array's creation.
        assert!(java.contains("int[] arr = new int[3];"), "{java}");
        assert!(java.contains("throw null;"), "{java}");
        // A second run finds nothing.
        assert!(!tidy(DEAD, &mut unit, h));
    });
}

#[test]
fn null_casts_keep_the_catch_javac_counts_them_for() {
    with_hand("null_casts_keep_the_catch", |h| {
        let io = h.class("Ljava/io/IOException;");
        let fnf = h.class("Ljava/io/FileNotFoundException;");
        let unchecked = h.class("Ltt/Unchecked;");
        // l2 int, l3..l8 catch variables.
        let mut vars = vec![JType::INT];
        vars.extend(std::iter::repeat_n(io.clone(), 4));
        vars.extend([fnf.clone(), io.clone()]);
        let null_as = |t: &JType| cast(t.clone(), Expr::lit(Literal::Null, JType::Null));
        let throw_if = |c: Expr, t: &JType| Stmt::If {
            cond: c,
            then: vec![Stmt::Throw(null_as(t))],
            else_: Vec::new(),
        };
        let below = |k: i32| bin(JBinOp::Lt, x(0), int(k), JType::BOOLEAN);
        let marker = |t: &JType| throw_if(Expr::lit(Literal::Bool(false), JType::BOOLEAN), t);
        let stmts = declared(
            &[2],
            vec![
                // `throw (IOException) null` throws a NullPointerException, but javac counts
                // it as throwing an IOException (JLS §11.2.2): without the catch, an
                // unreported exception. The catch stays, for the class and for a subclass.
                try_(
                    vec![throw_if(below(0), &io), div(2, 0, 0)],
                    vec![returns(io.clone(), 3)],
                ),
                try_(
                    vec![throw_if(below(1), &fnf), div(2, 2, 0)],
                    vec![returns(io.clone(), 4)],
                ),
                // A class unrelated to IOException: the catch goes, the cast stays.
                try_(
                    vec![throw_if(below(2), &unchecked), div(2, 2, 0)],
                    vec![returns(io.clone(), 5)],
                ),
                // Legalise's statements of two clauses of one try statement (a subclass's
                // first): each goes with its own clause, neither keeps the other.
                try_(
                    vec![marker(&fnf), marker(&io), div(2, 2, 0)],
                    vec![returns(fnf, 7), returns(io.clone(), 8)],
                ),
                ret(x(2)),
            ],
        );
        let mut unit = host(h, vars, stmts);
        assert!(tidy(DEAD, &mut unit, h));
        verified(&unit);
        let java = h.java(&unit);
        assert_eq!(tries(body_of(&unit)), 2, "{java}");
        assert_eq!(java.matches("catch (IOException").count(), 2, "{java}");
        assert!(java.contains("throw (IOException) null;"), "{java}");
        assert!(
            java.contains("throw (FileNotFoundException) null;"),
            "{java}"
        );
        assert!(java.contains("throw (Unchecked) null;"), "{java}");
        assert!(!java.contains("if (false)"), "{java}");
        assert!(!java.contains("catch (FileNotFoundException"), "{java}");
        assert!(!tidy(DEAD, &mut unit, h));
    });
}

#[test]
fn unchecked_and_root_catches_stay() {
    with_hand("unchecked_and_root_catches_stay", |h| {
        let types = [
            "Ljava/lang/Exception;",
            "Ljava/lang/Throwable;",
            "Ljava/lang/RuntimeException;",
            "Ljava/lang/Error;",
            "Ltt/Unchecked;",
            // Named, never defined: its hierarchy is unknown.
            "Ltt/Missing;",
        ];
        let mut vars = vec![JType::INT];
        let mut stmts = declared(&[2], Vec::new());
        for (i, t) in types.iter().enumerate() {
            let ty = h.class(t);
            vars.push(ty.clone());
            stmts.push(try_(vec![div(2, 0, 0)], vec![returns(ty, 3 + i as u32)]));
        }
        stmts.push(ret(x(2)));
        let mut unit = host(h, vars, stmts);
        assert!(!tidy(DEAD, &mut unit, h));
        assert_eq!(tries(body_of(&unit)), types.len());
    });
}

#[test]
fn calls_and_matching_throws_keep_the_catch() {
    with_hand("calls_and_matching_throws_keep_the_catch", |h| {
        let io = h.class("Ljava/io/IOException;");
        let throwable = h.class("Ljava/lang/Throwable;");
        let object = h.class("Ljava/lang/Object;");
        let s = h.string();
        // l2 int, l3 String, l4..l8 IOException catch variables, l9 Object.
        let vars = vec![
            JType::INT,
            s.clone(),
            io.clone(),
            io.clone(),
            io.clone(),
            io.clone(),
            io.clone(),
            object.clone(),
        ];
        let t_field = h.f("Ltt/Hand;->t:Ljava/lang/Throwable;");
        let io_field = h.f("Ltt/Hand;->io:Ljava/io/IOException;");
        let field = |f, ty: JType| {
            Expr::synth(
                ExprKind::Field {
                    obj: None,
                    field: f,
                },
                ty,
            )
        };
        let mut stmts = declared(&[2], Vec::new());
        stmts.push(Stmt::Declare {
            local: LocalId(3),
            init: Some(local(1, s.clone())),
        });
        stmts.push(Stmt::Declare {
            local: LocalId(9),
            init: Some(local(1, s.clone())),
        });
        stmts.extend(vec![
            // A call may throw anything.
            try_(vec![parse(h, 2)], vec![returns(io.clone(), 4)]),
            // A Throwable may be an IOException; an IOException is one.
            try_(
                vec![Stmt::Throw(field(t_field, throwable))],
                vec![returns(io.clone(), 5)],
            ),
            try_(
                vec![Stmt::Throw(field(io_field, io.clone()))],
                vec![returns(io.clone(), 6)],
            ),
            // A concatenation with an Object runs its toString().
            try_(
                vec![assign(
                    local(3, s.clone()),
                    bin(JBinOp::Add, h.s("v"), local(9, object), s.clone()),
                )],
                vec![returns(io.clone(), 7)],
            ),
            // One with an int does not.
            try_(
                vec![assign(
                    local(3, s.clone()),
                    bin(JBinOp::Add, h.s("v"), x(2), s.clone()),
                )],
                vec![returns(io, 8)],
            ),
            ret(x(2)),
        ]);
        let mut unit = host(h, vars, stmts);
        assert!(tidy(DEAD, &mut unit, h));
        verified(&unit);
        // Only the last catch went.
        let body = body_of(&unit);
        assert_eq!(tries(body), 4, "{body:#?}");
        assert!(matches!(body[body.len() - 2], Stmt::Expr(_)), "{body:#?}");
    });
}

#[test]
fn multi_catches_finally_and_markers() {
    with_hand("multi_catches_finally_and_markers", |h| {
        let io = h.class("Ljava/io/IOException;");
        let oops = h.class("Ltt/Oops;");
        let rt = h.class("Ljava/lang/RuntimeException;");
        let vars = vec![JType::INT, io.clone(), io.clone(), io.clone(), io.clone()];
        let marker = Stmt::If {
            cond: Expr::lit(Literal::Bool(false), JType::BOOLEAN),
            then: vec![Stmt::Throw(cast(
                io.clone(),
                Expr::lit(Literal::Null, JType::Null),
            ))],
            else_: Vec::new(),
        };
        let multi = |types: Vec<JType>, param: u32| CatchClause {
            types,
            param: LocalId(param),
            body: vec![Stmt::Return(Some(int(-1)))],
        };
        let stmts = declared(
            &[2],
            vec![
                // Every type of a multi-catch dead: the clause goes.
                try_(vec![div(2, 0, 0)], vec![multi(vec![io.clone(), oops], 3)]),
                // One unchecked: it stays.
                try_(vec![div(2, 2, 0)], vec![multi(vec![io.clone(), rt], 4)]),
                // The catch goes, the finally stays.
                Stmt::Try {
                    resources: Vec::new(),
                    body: vec![div(2, 2, 0)],
                    catches: vec![returns(io.clone(), 5)],
                    finally: Some(vec![set(2, int(7))]),
                },
                // Legalise's marker goes with its catch.
                try_(vec![marker, div(2, 2, 0)], vec![returns(io, 6)]),
                ret(x(2)),
            ],
        );
        let mut unit = host(h, vars, stmts);
        assert!(tidy(DEAD, &mut unit, h));
        verified(&unit);
        let java = h.java(&unit);
        assert!(!java.contains("if (false)"), "{java}");
        assert!(
            java.contains("} catch (IOException | RuntimeException e) {"),
            "{java}"
        );
        assert!(java.contains("} finally {"), "{java}");
        assert_eq!(java.matches("catch (").count(), 1, "{java}");
        assert_eq!(tries(body_of(&unit)), 2, "{java}");
    });
}

#[test]
fn a_declaration_joins_its_first_assignment() {
    with_hand("a_declaration_joins_its_first_assignment", |h| {
        let io = h.class("Ljava/io/IOException;");
        let arr = JType::INT.array_of();
        // l2 int[], l3 int, l4 IOException, l5 int.
        let vars = vec![arr.clone(), JType::INT, io.clone(), JType::INT];
        let new_arr = Expr::synth(
            ExprKind::NewArray {
                ty: arr.clone(),
                dims: vec![int(3)],
                init: None,
            },
            arr.clone(),
        );
        let stmts = vec![
            Stmt::Declare {
                local: LocalId(2),
                init: Some(Expr::lit(Literal::Null, JType::Null)),
            },
            Stmt::Declare {
                local: LocalId(3),
                init: Some(int(0)),
            },
            // l5 is declared without initialiser and assigned in the body after l3 is read:
            // l3's first use is a read, so it stays.
            Stmt::Declare {
                local: LocalId(5),
                init: None,
            },
            try_(
                vec![
                    assign(local(2, arr.clone()), new_arr),
                    set(5, bin(JBinOp::Add, x(3), int(1), JType::INT)),
                    set(3, int(4)),
                ],
                vec![returns(io, 4)],
            ),
            ret(bin(
                JBinOp::Add,
                Expr::synth(ExprKind::ArrayLength(Box::new(local(2, arr))), JType::INT),
                x(5),
                JType::INT,
            )),
        ];
        let mut unit = host(h, vars, stmts);
        assert!(tidy(DEAD, &mut unit, h));
        verified(&unit);
        let java = h.java(&unit);
        assert!(java.contains("int[] arr = new int[3];"), "{java}");
        assert!(java.contains("int i3 = i2 + 1;"), "{java}");
        assert!(java.contains("int i2 = 0;"), "{java}");
        assert!(!java.contains("arr = null"), "{java}");
    });
}

#[test]
fn a_spliced_body_keeps_its_scope() {
    with_hand("a_spliced_body_keeps_its_scope", |h| {
        let io = h.class("Ljava/io/IOException;");
        // l2 int (declared in the try body and again after it), l3 IOException.
        let vars = vec![JType::INT, io.clone()];
        let declare = |v| Stmt::Declare {
            local: LocalId(2),
            init: Some(int(v)),
        };
        let stmts = vec![
            try_(vec![declare(1), div(2, 2, 0)], vec![returns(io.clone(), 3)]),
            declare(5),
            ret(x(2)),
        ];
        let mut unit = host(h, vars.clone(), stmts);
        assert!(tidy(DEAD, &mut unit, h));
        verified(&unit);
        // The body stays a block: splicing it would declare l2 twice in one scope.
        assert!(
            matches!(body_of(&unit)[0], Stmt::Nested(_)),
            "{:#?}",
            body_of(&unit)
        );
        // In a switch case group, a body that declares a local stays a block too.
        let case = |body| dexrs_ast::Case {
            labels: vec![dexrs_ast::CaseLabel::Lit(Literal::Int(1))],
            is_default: false,
            body,
        };
        let sw = Stmt::Switch {
            subject: x(0),
            cases: vec![case(vec![
                try_(vec![declare(1), div(2, 2, 0)], vec![returns(io, 3)]),
                Stmt::Break(None),
            ])],
        };
        let mut unit = host(h, vars, vec![sw, ret(x(0))]);
        assert!(tidy(DEAD, &mut unit, h));
        verified(&unit);
        let Stmt::Switch { cases, .. } = &body_of(&unit)[0] else {
            panic!()
        };
        assert!(matches!(cases[0].body[0], Stmt::Nested(_)), "{cases:#?}");
    });
}

#[test]
fn a_removed_handler_that_completed_normally_leaves_dead_code_to_the_printer() {
    with_hand("a_removed_handler_that_completed_normally", |h| {
        let io = h.class("Ljava/io/IOException;");
        let rt = h.class("Ljava/lang/RuntimeException;");
        // l2 RuntimeException, l3 IOException, l4 int.
        let vars = vec![rt.clone(), io.clone(), JType::INT];
        let stmts = vec![
            Stmt::Declare {
                local: LocalId(2),
                init: Some(Expr::synth(
                    ExprKind::New {
                        outer: None,
                        ty: rt.clone(),
                        ctor: Some(h.m("Ljava/lang/RuntimeException;-><init>()V")),
                        args: Vec::new(),
                        body: None,
                    },
                    rt.clone(),
                )),
            },
            Stmt::Declare {
                local: LocalId(4),
                init: Some(int(0)),
            },
            // A RuntimeException is no IOException: the handler never runs, so nothing after
            // the statement runs either.
            try_(
                vec![Stmt::Throw(local(2, rt))],
                vec![clause(io, 3, vec![set(4, int(-1))])],
            ),
            ret(x(4)),
        ];
        let mut unit = host(h, vars, stmts);
        assert!(tidy(DEAD, &mut unit, h));
        verified(&unit);
        let java = h.java(&unit);
        assert!(java.contains("throw runtimeException;"), "{java}");
        assert!(!java.contains("return i2;"), "{java}");
        assert!(!java.contains("catch"), "{java}");
    });
}

// ---------------------------------------------------------------------------------------
// Adjacent try statements

/// Locals of the merge tests: l2..l5 ints, l6..l13 `InvocationTargetException` catch
/// variables.
fn merge_vars(h: &Hand<'_>) -> Vec<JType> {
    let ite = h.class(ITE);
    let mut v = vec![JType::INT; 4];
    v.extend(std::iter::repeat_n(ite, 8));
    v
}

#[test]
fn adjacent_tries_with_equal_handlers_merge() {
    with_hand("adjacent_tries_with_equal_handlers_merge", |h| {
        let stmts = declared(
            &[2, 3, 4, 5],
            vec![
                try_(vec![parse(h, 2)], vec![rethrow(h, 6)]),
                // Arithmetic cannot throw an InvocationTargetException: it moves in.
                div(3, 2, 0),
                try_(vec![parse(h, 4)], vec![rethrow(h, 7)]),
                try_(vec![parse(h, 5)], vec![rethrow(h, 8)]),
                ret(bin(JBinOp::Add, x(3), x(5), JType::INT)),
            ],
        );
        let mut unit = host(h, merge_vars(h), stmts);
        assert!(tidy(MERGE, &mut unit, h));
        verified(&unit);
        let body = body_of(&unit);
        assert_eq!(tries(body), 1, "{body:#?}");
        let Stmt::Try {
            body: b, catches, ..
        } = &body[first_try(body)]
        else {
            panic!("{body:#?}")
        };
        assert_eq!(b.len(), 4);
        assert_eq!(catches[0].param, LocalId(6));
        assert!(!tidy(MERGE, &mut unit, h));
    });
}

#[test]
fn tries_that_must_stay_apart() {
    with_hand("tries_that_must_stay_apart", |h| {
        let ite = h.class(ITE);
        let io = h.class("Ljava/io/IOException;");
        let cases: Vec<(&str, Vec<Stmt>)> = vec![
            (
                "handlers that complete normally",
                vec![
                    try_(
                        vec![parse(h, 2)],
                        vec![clause(ite.clone(), 6, vec![set(2, int(0))])],
                    ),
                    try_(
                        vec![parse(h, 3)],
                        vec![clause(ite.clone(), 7, vec![set(2, int(0))])],
                    ),
                ],
            ),
            (
                "different handlers",
                vec![
                    try_(vec![parse(h, 2)], vec![rethrow(h, 6)]),
                    try_(
                        vec![parse(h, 3)],
                        vec![clause(
                            ite.clone(),
                            7,
                            vec![Stmt::Throw(local(7, ite.clone()))],
                        )],
                    ),
                ],
            ),
            (
                "different types",
                vec![
                    try_(vec![parse(h, 2)], vec![returns(ite.clone(), 6)]),
                    try_(vec![parse(h, 3)], vec![returns(io, 7)]),
                ],
            ),
            (
                "a finally",
                vec![
                    try_(vec![parse(h, 2)], vec![rethrow(h, 6)]),
                    Stmt::Try {
                        resources: Vec::new(),
                        body: vec![parse(h, 3)],
                        catches: vec![rethrow(h, 7)],
                        finally: Some(vec![set(4, int(1))]),
                    },
                ],
            ),
            (
                // The first handler's break leaves the first statement only (its target lies
                // between the two), so the second then runs; equal handlers are built on
                // purpose although the second's label does not enclose it.
                "a break whose target lies between them",
                vec![
                    Stmt::Labeled {
                        label: LabelId(1),
                        stmt: Box::new(try_(
                            vec![parse(h, 2)],
                            vec![clause(ite.clone(), 6, vec![Stmt::Break(Some(LabelId(1)))])],
                        )),
                    },
                    try_(
                        vec![parse(h, 3)],
                        vec![clause(ite.clone(), 7, vec![Stmt::Break(Some(LabelId(1)))])],
                    ),
                ],
            ),
            (
                // A call between them may throw the caught class.
                "a call between them",
                vec![
                    try_(vec![parse(h, 2)], vec![rethrow(h, 6)]),
                    parse(h, 4),
                    try_(vec![parse(h, 3)], vec![rethrow(h, 7)]),
                ],
            ),
            (
                // The first body cannot complete normally.
                "a first body that returns",
                vec![
                    try_(vec![parse(h, 2), ret(x(2))], vec![rethrow(h, 6)]),
                    try_(vec![parse(h, 3)], vec![rethrow(h, 7)]),
                ],
            ),
        ];
        for (what, mut body) in cases {
            body.push(ret(x(2)));
            let mut unit = host(h, merge_vars(h), declared(&[2, 3, 4, 5], body));
            let before = tries(body_of(&unit));
            assert!(!tidy(MERGE, &mut unit, h), "{what}: {:#?}", body_of(&unit));
            assert_eq!(tries(body_of(&unit)), before, "{what}");
        }
    });
}

#[test]
fn unchecked_catches_merge_only_across_inert_code() {
    with_hand("unchecked_catches_merge_only_across_inert_code", |h| {
        let ex = h.class("Ljava/lang/Exception;");
        let mut vars = merge_vars(h);
        vars.extend(std::iter::repeat_n(ex.clone(), 3));
        // l14..l16: Exception catch variables.
        let stmts = declared(
            &[2, 3, 5],
            vec![
                try_(vec![parse(h, 2)], vec![returns(ex.clone(), 14)]),
                Stmt::Declare {
                    local: LocalId(4),
                    init: Some(int(16)),
                },
                try_(vec![parse(h, 3)], vec![returns(ex.clone(), 15)]),
                // A division may throw an ArithmeticException, which `catch (Exception e)`
                // catches: the run ends here.
                div(4, 4, 3),
                try_(vec![parse(h, 5)], vec![returns(ex, 16)]),
                ret(bin(JBinOp::Add, x(4), x(5), JType::INT)),
            ],
        );
        let mut unit = host(h, vars, stmts);
        assert!(tidy(MERGE, &mut unit, h));
        verified(&unit);
        let body = body_of(&unit);
        assert_eq!(tries(body), 2, "{body:#?}");
        // l4 is used after the merged statement: its literal declaration stays before it.
        let t = first_try(body);
        assert!(
            matches!(&body[t - 1], Stmt::Declare { local, .. } if local == &LocalId(4)),
            "{body:#?}"
        );
        let Stmt::Try { body: merged, .. } = &body[t] else {
            panic!()
        };
        assert_eq!(merged.len(), 2, "{body:#?}");
    });
}

#[test]
fn declarations_move_with_the_merge() {
    with_hand("declarations_move_with_the_merge", |h| {
        let s = h.string();
        let mut vars = merge_vars(h);
        vars.push(s.clone());
        // l14: a String.
        let value_of = call(
            h.m("Ljava/lang/String;->valueOf(I)Ljava/lang/String;"),
            InvokeKind::Static,
            None,
            vec![x(0)],
            s.clone(),
        );
        let length = call(
            h.m("Ljava/lang/String;->length()I"),
            InvokeKind::Virtual,
            Some(local(14, s.clone())),
            Vec::new(),
            JType::INT,
        );
        let stmts = declared(
            &[2],
            vec![
                // Declared before the first statement only to share it with the second.
                Stmt::Declare {
                    local: LocalId(14),
                    init: Some(Expr::lit(Literal::Null, JType::Null)),
                },
                try_(
                    vec![assign(local(14, s.clone()), value_of)],
                    vec![rethrow(h, 6)],
                ),
                // Computed between them and read after: split.
                Stmt::Declare {
                    local: LocalId(3),
                    init: Some(bin(JBinOp::Mul, x(0), int(3), JType::INT)),
                },
                // Declared between them, used only inside: joins its assignment.
                Stmt::Declare {
                    local: LocalId(4),
                    init: Some(int(0)),
                },
                try_(vec![set(4, length), parse(h, 2)], vec![rethrow(h, 7)]),
                ret(bin(JBinOp::Add, x(3), x(2), JType::INT)),
            ],
        );
        let mut unit = host(h, vars, stmts);
        assert!(tidy(MERGE, &mut unit, h));
        verified(&unit);
        let java = h.java(&unit);
        assert_eq!(java.matches("try {").count(), 1, "{java}");
        // The declaration before the first statement joined its assignment, and so did the
        // literal one between them.
        assert!(java.contains("String str2 = String.valueOf(i);"), "{java}");
        assert!(java.contains("int i4 = str2.length();"), "{java}");
        // The computed declaration: `int i3;` before, the assignment in place.
        let decl = java.find("int i3;").unwrap_or_else(|| panic!("{java}"));
        let tr = java.find("try {").unwrap();
        assert!(decl < tr, "{java}");
        assert!(java.contains("i3 = i * 3;"), "{java}");
        assert!(!java.contains("= null"), "{java}");
        assert!(!java.contains("= 0;"), "{java}");
    });
}

#[test]
fn colliding_declarations_stop_the_run() {
    with_hand("colliding_declarations_stop_the_run", |h| {
        let declare = |v| Stmt::Declare {
            local: LocalId(2),
            init: Some(int(v)),
        };
        // Both bodies declare l2 at their top level: merged, the first declaration's scope
        // would cover the second.
        let stmts = declared(
            &[3, 4],
            vec![
                try_(vec![declare(1), parse(h, 3)], vec![rethrow(h, 6)]),
                try_(vec![declare(2), parse(h, 4)], vec![rethrow(h, 7)]),
                ret(x(3)),
            ],
        );
        let mut unit = host(h, merge_vars(h), stmts);
        assert!(!tidy(MERGE, &mut unit, h));
        assert_eq!(tries(body_of(&unit)), 2);
    });
}

#[test]
fn guarded_runs_tidy_whole() {
    with_hand("guarded_runs_tidy_whole", |h| {
        // dead, call, dead, call: the dead catches go, then one try statement remains.
        let stmts = declared(
            &[2, 3, 4, 5],
            vec![
                try_(vec![div(3, 0, 0)], vec![rethrow(h, 6)]),
                try_(vec![parse(h, 2)], vec![rethrow(h, 7)]),
                try_(vec![div(4, 2, 3)], vec![rethrow(h, 8)]),
                try_(vec![parse(h, 5)], vec![rethrow(h, 9)]),
                ret(bin(JBinOp::Add, x(4), x(5), JType::INT)),
            ],
        );
        let mut unit = host(h, merge_vars(h), stmts);
        assert!(tidy(DEAD, &mut unit, h));
        assert!(tidy(MERGE, &mut unit, h));
        verified(&unit);
        let body = body_of(&unit);
        assert_eq!(tries(body), 1, "{body:#?}");
        // The first statement's catch went: it stays before the merged one.
        assert!(matches!(body[4], Stmt::Expr(_)), "{body:#?}");
        assert_eq!(first_try(body), 5, "{body:#?}");
    });
}

#[test]
fn thousands_of_guarded_tries_stay_within_budget() {
    // AliCrackme's shape at scale: one try statement per instruction, every other one dead.
    let handle = std::thread::Builder::new()
        .stack_size(2 << 20)
        .spawn(|| {
            with_hand("thousands_of_guarded_tries", |h| {
                let ite = h.class(ITE);
                let n = 4000u32;
                let mut vars = vec![JType::INT; 4];
                vars.extend(std::iter::repeat_n(ite, n as usize));
                let mut stmts = declared(&[2, 3], Vec::new());
                for i in 0..n {
                    let body = if i % 2 == 0 {
                        vec![div(3, 2, 0)]
                    } else {
                        vec![parse(h, 2)]
                    };
                    stmts.push(try_(body, vec![rethrow(h, 6 + i)]));
                }
                stmts.push(ret(x(2)));
                let mut unit = host(h, vars, stmts);
                let nodes = 4000 * 12;
                let budget = 400 * nodes;
                let mut fuel = Fuel::new(budget);
                let start = Instant::now();
                assert!(tidy_on(DEAD, &mut unit, h, &mut fuel));
                assert!(tidy_on(MERGE, &mut unit, h, &mut fuel));
                let took = start.elapsed();
                verified(&unit);
                assert_eq!(tries(body_of(&unit)), 1);
                let used = budget - fuel.remaining();
                eprintln!("4000 guarded try statements: {used} fuel, {took:?}");
                assert!(used < budget, "{used}");
                assert!(took < Duration::from_secs(60), "{took:?}");
            });
        })
        .unwrap();
    handle.join().unwrap();
}

/// What runs of one pass over copies of a unit cost: the shortest wall time of five runs
/// (the machine may be loaded), and the fuel a run charged.
#[derive(Debug)]
struct Cost {
    took: Duration,
    fuel: u64,
}

/// Runs the tidy pass `name` five times over copies of `unit` (each run checked with
/// `check`) and measures the runs alone: the facts are made once, before.
fn cost(name: &str, unit: &UnitAst, h: &Hand<'_>, check: impl Fn(&UnitAst)) -> Cost {
    const BUDGET: u64 = 1 << 40;
    let lift = lift(h.program);
    let facts: UnitFacts<'_> = h.facts(&lift);
    let pass = dexrs_idioms::tidy::passes()
        .into_iter()
        .find(|p| p.name() == name)
        .unwrap_or_else(|| panic!("pass {name}"));
    let mut took = Duration::MAX;
    let mut fuel = 0;
    for _ in 0..5 {
        let mut u = unit.clone();
        let mut f = Fuel::new(BUDGET);
        let start = Instant::now();
        assert!(pass.run(&mut u, &facts, &mut f), "{name}");
        took = took.min(start.elapsed());
        fuel = BUDGET - f.remaining();
        check(&u);
    }
    Cost { took, fuel }
}

/// Asserts that from `small` to `large` the time of the runs grew at most twice as much as
/// the fuel they charged: the pass's work is what its fuel bounds. Linear work keeps the
/// two ratios alike, uncharged quadratic work makes the time's the square of the size's.
fn scales(what: &str, small: &Cost, large: &Cost) {
    let fuel = |c: &Cost| f64::from(u32::try_from(c.fuel).unwrap_or(u32::MAX).max(1));
    let t = large.took.as_secs_f64() / small.took.as_secs_f64().max(1e-6);
    let f = fuel(large) / fuel(small);
    eprintln!("{what}: {small:?} -> {large:?}: time x{t:.1}, fuel x{f:.1}");
    assert!(
        t <= 2.0 * f,
        "{what}: the time grew x{t:.1} for x{f:.1} the fuel ({small:?} -> {large:?})"
    );
}

/// Runs `f` on a thread with a stack large enough for the walks over long bodies.
fn on_big_stack(f: impl FnOnce() + Send + 'static) {
    std::thread::Builder::new()
        .stack_size(16 << 20)
        .spawn(f)
        .unwrap()
        .join()
        .unwrap();
}

/// How many statements of `stmts` are declarations with an initialiser, and how many
/// without.
fn declarations(stmts: &[Stmt]) -> (usize, usize) {
    let with = stmts
        .iter()
        .filter(|s| matches!(s, Stmt::Declare { init: Some(_), .. }))
        .count();
    let bare = stmts
        .iter()
        .filter(|s| matches!(s, Stmt::Declare { init: None, .. }))
        .count();
    (with, bare)
}

#[test]
fn declarations_joined_after_a_dead_catch_cost_their_fuel() {
    // `int x0; .. int xN; try { x0 = a / a; .. xN = a / a; } catch (IOException e) { .. }`:
    // the catch goes and every declaration joins its assignment in the spliced body.
    on_big_stack(|| {
        with_hand("declarations_joined_after_a_dead_catch", |h| {
            let io = h.class("Ljava/io/IOException;");
            let shape = |n: u32| {
                let mut vars = vec![JType::INT; n as usize];
                vars.push(io.clone());
                let mut stmts: Vec<Stmt> = (0..n)
                    .map(|i| Stmt::Declare {
                        local: LocalId(2 + i),
                        init: None,
                    })
                    .collect();
                stmts.push(try_(
                    (0..n).map(|i| div(2 + i, 0, 0)).collect(),
                    vec![returns(io.clone(), 2 + n)],
                ));
                stmts.push(ret(x(0)));
                host(h, vars, stmts)
            };
            let run = |n: u32| {
                cost(DEAD, &shape(n), h, |u| {
                    let body = body_of(u);
                    assert_eq!(tries(body), 0);
                    assert_eq!(declarations(body), (n as usize, 0));
                })
            };
            let small = run(8_000);
            let large = run(32_000);
            scales("declarations joined after a dead catch", &small, &large);
        });
    });
}

#[test]
fn declarations_joined_in_a_merge_cost_their_fuel() {
    // `int x0; try { x0 = a / a; } catch (InvocationTargetException e0) { rethrow } int x1;
    // try { x1 = a / a; } ..`: one try statement, every declaration joined inside it (the
    // first from before it, the others from its top level).
    on_big_stack(|| {
        with_hand("declarations_joined_in_a_merge", |h| {
            let ite = h.class(ITE);
            let shape = |n: u32| {
                let mut vars = vec![JType::INT; n as usize];
                vars.extend(std::iter::repeat_n(ite.clone(), n as usize));
                let mut stmts = Vec::new();
                for i in 0..n {
                    stmts.push(Stmt::Declare {
                        local: LocalId(2 + i),
                        init: None,
                    });
                    stmts.push(try_(vec![div(2 + i, 0, 0)], vec![rethrow(h, 2 + n + i)]));
                }
                stmts.push(ret(x(0)));
                host(h, vars, stmts)
            };
            let run = |n: u32| {
                cost(MERGE, &shape(n), h, |u| {
                    let body = body_of(u);
                    assert_eq!(tries(body), 1);
                    let Stmt::Try { body: merged, .. } = &body[first_try(body)] else {
                        panic!()
                    };
                    assert_eq!(declarations(merged), (n as usize, 0));
                    assert_eq!(merged.len(), n as usize);
                })
            };
            let small = run(4_000);
            let large = run(16_000);
            scales("declarations joined in a merge", &small, &large);
        });
    });
}

#[test]
fn a_large_local_table_does_not_slow_the_merge() {
    // 8,000 adjacent `try { i = Integer.parseInt(s); } catch (InvocationTargetException e)
    // { rethrow }` over a local table padded with locals nothing names: the same fuel, and
    // about the same time, however many there are.
    on_big_stack(|| {
        with_hand("a_large_local_table_does_not_slow_the_merge", |h| {
            let ite = h.class(ITE);
            let n = 8_000u32;
            let shape = |pad: usize| {
                let mut vars = vec![JType::INT];
                vars.extend(std::iter::repeat_n(ite.clone(), n as usize));
                vars.extend(std::iter::repeat_n(JType::INT, pad));
                let tries: Vec<Stmt> = (0..n)
                    .map(|i| try_(vec![parse(h, 2)], vec![rethrow(h, 3 + i)]))
                    .collect();
                let mut stmts = declared(&[2], tries);
                stmts.push(ret(x(2)));
                host(h, vars, stmts)
            };
            let run = |pad: usize| {
                cost(MERGE, &shape(pad), h, |u| {
                    assert_eq!(tries(body_of(u)), 1);
                })
            };
            let small = run(0);
            let large = run(64_000);
            assert_eq!(small.fuel, large.fuel);
            scales("a padded local table", &small, &large);
        });
    });
}

#[test]
fn out_of_fuel_leaves_the_body_alone() {
    with_hand("out_of_fuel_leaves_the_body_alone", |h| {
        let stmts = declared(
            &[2, 3],
            vec![
                try_(vec![parse(h, 2)], vec![rethrow(h, 6)]),
                try_(vec![parse(h, 3)], vec![rethrow(h, 7)]),
                ret(x(2)),
            ],
        );
        let mut unit = host(h, merge_vars(h), stmts);
        let before = unit.clone();
        let mut fuel = Fuel::new(3);
        assert!(!tidy_on(MERGE, &mut unit, h, &mut fuel));
        assert_eq!(unit, before);
    });
}

// ---------------------------------------------------------------------------------------
// The whole pipeline

fn data(rel: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/data/tidy_try")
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

/// Compiles `sources` with javacheck into `dir/classes` against `classpath`.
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
    let ((on, low), (off, _)) = with_program(&data("tidy_try.dex"), &set, |p| {
        (export(p, true), export(p, false))
    });
    assert!(low.is_empty(), "{low:?}");
    let on_text = unit_text(&on, "tt/Tries.java");
    let off_text = unit_text(&off, "tt/Tries.java");
    let m = |head: &str| (method(off_text, head), method(on_text, head));
    let count = |t: &str, p: &str| t.matches(p).count();
    // Per-instruction handlers: the dead ones go, the rest merge into one statement.
    let (before, after) = m("int perInstruction(");
    assert!(count(before, "try {") >= 3, "{before}");
    assert_eq!(count(after, "try {"), 1, "{after}");
    // Legalise's guard: one for the merged statement (its calls declare nothing).
    assert!(count(before, "if (false)") >= 3, "{before}");
    assert_eq!(count(after, "if (false)"), 1, "{after}");
    // Dead checked catches: removed; the declaration joins the creation.
    for head in ["int oopsDead(", "int joinDead("] {
        let (before, after) = m(head);
        assert!(before.contains("catch ("), "{before}");
        assert!(!after.contains("catch ("), "{after}");
    }
    assert!(
        m("int joinDead(").1.contains("int[] arr = "),
        "{}",
        m("int joinDead(").1
    );
    // A null cast to the caught class: javac counts `throw (IOException) null` as throwing
    // an IOException, so the catch stays (and the recompilation checks it).
    let (before, after) = m("int nullThrow(");
    for text in [before, after] {
        assert!(text.contains("throw (IOException) null;"), "{text}");
        assert_eq!(count(text, "catch (IOException"), 1, "{text}");
    }
    // Kept: unchecked and Throwable handlers, a handler over a call, over a matching throw.
    assert_eq!(count(m("int keptCatches(").1, "catch ("), 4);
    assert_eq!(count(m("int callKept(").1, "catch ("), 1);
    assert_eq!(count(m("int throwKept(").1, "catch ("), 1);
    // Not merged: different handlers, handlers that complete normally.
    assert_eq!(count(m("int differentHandlers(").1, "try {"), 2);
    assert_eq!(count(m("int normalHandlers(").1, "try {"), 2);
    // Exception handlers merge across nothing but inert code.
    let (before, after) = m("int uncheckedRuns(");
    assert_eq!(count(before, "try {"), 3, "{before}");
    assert_eq!(count(after, "try {"), 2, "{after}");
    // Signs.
    let (before, after) = m("long signs(");
    assert!(before.contains("+ -3 * i"), "{before}");
    assert!(after.contains("i - 3 * i"), "{after}");
    assert!(after.contains("j + 5L * j"), "{after}");
    assert!(after.contains("i + 7 / i"), "{after}");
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
    let ((on, low), (off, _)) = with_program(&data("tidy_try.dex"), &set, |p| {
        (export(p, true), export(p, false))
    });
    assert!(low.is_empty(), "{low:?}");
    let scratch = ScratchDir::new("tidy-try-exec");
    let mut cp = Vec::new();
    if let Ok(android) = dexrs_testkit::android_jar() {
        cp.push(android);
    }
    let off_classes = compile(jc, &scratch.join("off"), &off, &cp);
    let on_classes = compile(jc, &scratch.join("on"), &on, &cp);
    let input = JsonValue::object([
        ("variant", JsonValue::str("tidy-try")),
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
