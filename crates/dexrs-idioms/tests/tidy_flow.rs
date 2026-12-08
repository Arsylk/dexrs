//! The control-flow tidy passes of `docs/DECOMPILE.md` §8.1: labeled blocks, guard clauses,
//! loop conditions, the statement forms of boolean values, the `if`/`else` form of
//! negations, redundant copies and trailing returns.
//!
//! Two kinds of tests:
//!
//! - **Hand-built bodies** (a method of the `java-loops` fixture re-declared with the body the
//!   test writes): one positive test per rewrite and a negative test for each case its
//!   condition excludes (a tail inside a `try`, a tail before a resource's `close()`, a tail
//!   that unboxes, a `do` with a `continue`, a guard whose move would collide names, a copy
//!   across an exceptional edge, a `Boolean` condition, ...), and the hostile shapes
//!   (thousands of labels, deep nesting, flat lists of thousands of statements holding a
//!   `break`, blocks, guards and loops that declare locals, large sets of copy facts), run on
//!   a 2 MiB stack and held to the driver's budget, with the fuel they use bounded per
//!   node. Each result is checked with `dexrs_ast::verify`.
//! - **Whole pipeline** over `tests/data/tidy_flow/smali` (hand-written shapes modelled on
//!   what R8 and d8 leave, and d8's output of `tests/data/tidy_flow/original/tf/Flow.java`
//!   and `Twr.java`), assembled at test time with the jadx distribution's smali jar
//!   (`SMALI_LIB` overrides its directory): exported with tidy on and off, the shapes checked
//!   in the printed Java, both exports compiled by javac (`tools/javacheck`), and the tidy-on
//!   classes run against the tidy-off ones and against the originals' own classes (§13.3's
//!   harness): no difference. A test without java, the jar or javacheck is skipped with the
//!   reason printed.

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
use std::process::Command;
use std::time::{Duration, Instant};

use dexrs_ast::{
    CatchClause, Expr, ExprKind, JType, JUnOp, LabelId, Literal, LocalId, MemberAst, MethodKind,
    NameHint, Stmt, Tier, UnitAst,
};
use dexrs_container::Artifact;
use dexrs_decompile::{DecompileOptions, Hooks};
use dexrs_idioms::UnitFacts;
use dexrs_ir::Fuel;
use dexrs_model::{ClassSet, Program, Role};
use dexrs_testkit::{JsonValue, ScratchDir};
use expr_common::hand::{Hand, assign, int, local};

// ---------------------------------------------------------------------------------------
// Hand-built bodies

/// The host method: `static int collatz(int)` of `fx.java.loops.Loops`, re-declared.
const HOST: &str = "Lfx/java/loops/Loops;->collatz(I)I";

fn with_loops(f: impl FnOnce(&Hand<'_>)) {
    expr_common::with_fixture("java-loops", "tidy_flow", |program| {
        let h = Hand::new(program, "Lfx/java/loops/Loops;", BTreeMap::new());
        f(&h);
    });
}

/// Runs the tidy pass `name` once over `unit`.
fn tidy(name: &str, unit: &mut UnitAst, facts: &UnitFacts<'_>) -> bool {
    tidy_with(name, unit, facts, &mut Fuel::new(50_000_000))
}

fn tidy_with(name: &str, unit: &mut UnitAst, facts: &UnitFacts<'_>, fuel: &mut Fuel) -> bool {
    let pass = dexrs_idioms::tidy::passes()
        .into_iter()
        .find(|p| p.name() == name)
        .unwrap_or_else(|| panic!("pass {name}"));
    pass.run(unit, facts, fuel)
}

/// The one method's statements.
fn stmts(unit: &UnitAst) -> &Vec<Stmt> {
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

/// Gives local `l` of the one method the name `name` (as a provider would propose it).
fn name_local(unit: &mut UnitAst, l: u32, name: &str) {
    for m in &mut unit.classes[0].members {
        if let MemberAst::Method(m) = m {
            m.body.locals[l as usize].name_hint = Some(NameHint::Proposed(name.into()));
        }
    }
}

fn b(i: u32) -> Expr {
    local(i, JType::BOOLEAN)
}

fn x(i: u32) -> Expr {
    local(i, JType::INT)
}

fn brk(l: u32) -> Stmt {
    Stmt::Break(Some(LabelId(l)))
}

fn labeled(l: u32, body: Vec<Stmt>) -> Stmt {
    Stmt::Labeled {
        label: LabelId(l),
        stmt: Box::new(Stmt::Nested(body)),
    }
}

fn if_(c: Expr, then: Vec<Stmt>, else_: Vec<Stmt>) -> Stmt {
    Stmt::If {
        cond: c,
        then,
        else_,
    }
}

fn set(l: u32, v: i32) -> Stmt {
    assign(x(l), int(v))
}

/// `l /= d`: may throw (division by zero), so it is never moved under a handler.
fn div(l: u32, d: u32) -> Stmt {
    Stmt::Expr(Expr::synth(
        ExprKind::Assign {
            target: Box::new(x(l)),
            op: Some(dexrs_ast::JBinOp::Div),
            value: Box::new(x(d)),
        },
        JType::INT,
    ))
}

fn ret(e: Expr) -> Stmt {
    Stmt::Return(Some(e))
}

fn tru() -> Expr {
    Expr::lit(Literal::Bool(true), JType::BOOLEAN)
}

fn lit_bool(v: bool) -> Expr {
    Expr::lit(Literal::Bool(v), JType::BOOLEAN)
}

fn while_true(body: Vec<Stmt>) -> Stmt {
    Stmt::While {
        cond: tru(),
        body,
        label: None,
    }
}

fn has_label(stmts: &[Stmt]) -> bool {
    let mut hit = false;
    dexrs_idioms::walk::for_each_stmt(stmts, &mut |s| {
        hit |= matches!(s, Stmt::Labeled { .. } | Stmt::Break(Some(_)));
    });
    hit
}

/// Runs `f` over a unit of one static `int` method with parameters `params` and locals
/// `vars`, whose body is `body`, with its facts.
fn case(
    h: &Hand<'_>,
    params: Vec<JType>,
    vars: Vec<JType>,
    body: Vec<Stmt>,
    f: impl FnOnce(&mut UnitAst, &UnitFacts<'_>),
) {
    let lift = expr_common::hand::lift(h.program);
    let facts = h.facts(&lift);
    let mut unit = h.unit(
        h.m(HOST),
        MethodKind::Static,
        JType::INT,
        params,
        vars,
        body,
    );
    f(&mut unit, &facts);
}

#[test]
fn labeled_blocks_else_ify_merge_and_copy_tails() {
    with_loops(|h| {
        // (a)+(b): L0: { if (p0) { if (p1) { x = 1; break L0; } } x = 2; } return x;
        let body = vec![
            Stmt::Declare {
                local: LocalId(2),
                init: None,
            },
            labeled(
                0,
                vec![
                    if_(
                        b(0),
                        vec![if_(b(1), vec![set(2, 1), brk(0)], vec![])],
                        vec![],
                    ),
                    set(2, 2),
                ],
            ),
            ret(x(2)),
        ];
        let p = vec![JType::BOOLEAN, JType::BOOLEAN];
        case(h, p.clone(), vec![JType::INT], body, |unit, facts| {
            assert!(tidy("labeled blocks", unit, facts));
            verified(unit);
            let s = stmts(unit);
            assert!(!has_label(s), "{s:#?}");
            // The merged condition and both arms: if (p0 && p1) { x = 1; } else { x = 2; }
            let Stmt::If { cond, then, else_ } = &s[1] else {
                panic!("{s:#?}")
            };
            assert!(matches!(
                cond.kind,
                ExprKind::Binary {
                    op: dexrs_ast::JBinOp::CondAnd,
                    ..
                }
            ));
            assert_eq!(then, &vec![set(2, 1)]);
            assert_eq!(else_, &vec![set(2, 2)]);
        });
        // (c): L0: { if (p0) { x = 3; if (p1) { x = 1; break L0; } } x = 2; } return x;
        // the one-statement tail is copied to both fall-through points.
        let body = vec![
            Stmt::Declare {
                local: LocalId(2),
                init: None,
            },
            labeled(
                0,
                vec![
                    if_(
                        b(0),
                        vec![set(2, 3), if_(b(1), vec![set(2, 1), brk(0)], vec![])],
                        vec![],
                    ),
                    set(2, 2),
                ],
            ),
            ret(x(2)),
        ];
        case(h, p.clone(), vec![JType::INT], body, |unit, facts| {
            assert!(tidy("labeled blocks", unit, facts));
            verified(unit);
            let s = stmts(unit);
            assert!(!has_label(s), "{s:#?}");
            let mut copies = 0;
            dexrs_idioms::walk::for_each_stmt(s, &mut |st| copies += usize::from(*st == set(2, 2)));
            assert_eq!(copies, 2, "{s:#?}");
        });
        // (c) refused: a tail of three statements is not copied.
        let body = vec![
            Stmt::Declare {
                local: LocalId(2),
                init: None,
            },
            labeled(
                0,
                vec![
                    if_(
                        b(0),
                        vec![set(2, 3), if_(b(1), vec![set(2, 1), brk(0)], vec![])],
                        vec![],
                    ),
                    set(2, 2),
                    set(2, 4),
                    set(2, 5),
                ],
            ),
            ret(x(2)),
        ];
        case(h, p, vec![JType::INT], body, |unit, facts| {
            let before = stmts(unit).clone();
            tidy("labeled blocks", unit, facts);
            assert_eq!(stmts(unit), &before);
        });
    });
}

#[test]
fn labeled_blocks_keep_a_tail_a_try_would_cover() {
    with_loops(|h| {
        // L0: { try { if (p0) { x = 1; break L0; } } catch (Throwable t) { x = 3; } x /= y; }
        // `x /= y` may throw: moved into the try, the handler would catch it.
        let throwable = JType::class(h.ty("Ljava/lang/Throwable;"));
        let body = |tail: Stmt| {
            vec![
                Stmt::Declare {
                    local: LocalId(2),
                    init: Some(int(0)),
                },
                labeled(
                    0,
                    vec![
                        Stmt::Try {
                            resources: vec![],
                            body: vec![if_(b(0), vec![set(2, 1), brk(0)], vec![])],
                            catches: vec![CatchClause {
                                types: vec![throwable.clone()],
                                param: LocalId(3),
                                body: vec![set(2, 3)],
                            }],
                            finally: None,
                        },
                        tail,
                    ],
                ),
                ret(x(2)),
            ]
        };
        let vars = vec![JType::INT, throwable.clone()];
        case(
            h,
            vec![JType::BOOLEAN, JType::INT],
            vars.clone(),
            body(div(2, 1)),
            |unit, facts| {
                let before = stmts(unit).clone();
                tidy("labeled blocks", unit, facts);
                assert_eq!(stmts(unit), &before);
            },
        );
        // The same with a tail that cannot throw (`x = 2`) moves into the try and its clause.
        case(
            h,
            vec![JType::BOOLEAN, JType::INT],
            vars,
            body(set(2, 2)),
            |unit, facts| {
                assert!(tidy("labeled blocks", unit, facts));
                verified(unit);
                assert!(!has_label(stmts(unit)), "{:#?}", stmts(unit));
            },
        );
        // With a `finally`, nothing moves into the try even when it cannot throw.
        let body = vec![
            Stmt::Declare {
                local: LocalId(2),
                init: Some(int(0)),
            },
            labeled(
                0,
                vec![
                    Stmt::Try {
                        resources: vec![],
                        body: vec![if_(b(0), vec![set(2, 1), brk(0)], vec![])],
                        catches: vec![],
                        finally: Some(vec![set(2, 7)]),
                    },
                    set(2, 2),
                ],
            ),
            ret(x(2)),
        ];
        case(
            h,
            vec![JType::BOOLEAN, JType::INT],
            vec![JType::INT],
            body,
            |unit, facts| {
                let before = stmts(unit).clone();
                tidy("labeled blocks", unit, facts);
                assert_eq!(stmts(unit), &before);
            },
        );
    });
}

/// `x ? t : f` of type `ty`.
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

#[test]
fn labeled_blocks_keep_a_tail_a_resource_close_or_an_unboxing_would_cover() {
    with_loops(|h| {
        let throwable = JType::class(h.ty("Ljava/lang/Throwable;"));
        let closeable = JType::class(h.ty("Ljava/lang/AutoCloseable;"));
        let integer = JType::class(h.ty("Ljava/lang/Integer;"));
        let boolean = JType::class(h.ty("Ljava/lang/Boolean;"));
        // Parameters: p0 boolean, p1 AutoCloseable, p2 Integer, p3 Boolean, p4 int. Locals:
        // x (5), the catch parameter (6), the resource (7), v (8).
        let params = vec![
            JType::BOOLEAN,
            closeable.clone(),
            integer.clone(),
            boolean.clone(),
            JType::INT,
        ];
        let vars = vec![JType::INT, throwable.clone(), closeable.clone(), JType::INT];
        let catch = |body: Vec<Stmt>| CatchClause {
            types: vec![throwable.clone()],
            param: LocalId(6),
            body,
        };
        let resource = || {
            vec![dexrs_ast::TryResource {
                local: LocalId(7),
                init: Some(local(1, closeable.clone())),
            }]
        };
        let decl_x = Stmt::Declare {
            local: LocalId(5),
            init: Some(int(0)),
        };
        let unchanged = |body: Vec<Stmt>, what: &str| {
            case(h, params.clone(), vars.clone(), body, |unit, facts| {
                let before = stmts(unit).clone();
                tidy("labeled blocks", unit, facts);
                assert_eq!(stmts(unit), &before, "{what}");
            });
        };
        let rewritten = |body: Vec<Stmt>, what: &str| {
            case(h, params.clone(), vars.clone(), body, |unit, facts| {
                assert!(tidy("labeled blocks", unit, facts), "{what}");
                verified(unit);
                assert!(!has_label(stmts(unit)), "{what}: {:#?}", stmts(unit));
            });
        };
        // try (AutoCloseable r = p1) { x = 1; } catch (Throwable t) { break L0; } x = 2;
        // The resource's close() runs after the body like a `finally`: moved to the end of
        // the body, `x = 2` would run before a close() that throws, and the code after the
        // block would see 2 instead of 0.
        let twr = |body: Vec<Stmt>, clause: Vec<Stmt>, tail: Stmt| {
            vec![
                decl_x.clone(),
                labeled(
                    0,
                    vec![
                        Stmt::Try {
                            resources: resource(),
                            body,
                            catches: vec![catch(clause)],
                            finally: None,
                        },
                        tail,
                    ],
                ),
                ret(x(5)),
            ]
        };
        unchanged(
            twr(vec![set(5, 1)], vec![brk(0)], set(5, 2)),
            "a continuation moved before a resource's close()",
        );
        // try (r = p1) { if (p0) { break L0; } x = 1; } catch (Throwable t) { x = 3; } x = 2;
        // The clause falls through to the continuation: copied into the body and the clause,
        // it would run twice when close() throws.
        unchanged(
            twr(
                vec![if_(b(0), vec![brk(0)], vec![]), set(5, 1)],
                vec![set(5, 3)],
                set(5, 2),
            ),
            "a continuation copied into a resource body and its clause",
        );
        // Without a continuation nothing moves: a `break L0` that ends the block is kept as
        // the end of the clause.
        case(
            h,
            params.clone(),
            vars.clone(),
            vec![
                decl_x.clone(),
                labeled(
                    0,
                    vec![Stmt::Try {
                        resources: resource(),
                        body: vec![set(5, 1)],
                        catches: vec![catch(vec![set(5, 3), brk(0)])],
                        finally: None,
                    }],
                ),
                ret(x(5)),
            ],
            |unit, facts| {
                assert!(tidy("labeled blocks", unit, facts));
                verified(unit);
                assert!(!has_label(stmts(unit)), "{:#?}", stmts(unit));
            },
        );
        // The plain try of the same shape moves its quiet continuation.
        let plain = |tail: Vec<Stmt>| {
            let mut block = vec![Stmt::Try {
                resources: vec![],
                body: vec![if_(b(0), vec![set(5, 1), brk(0)], vec![])],
                catches: vec![catch(vec![set(5, 3)])],
                finally: None,
            }];
            block.extend(tail);
            vec![decl_x.clone(), labeled(0, block), ret(x(5))]
        };
        // int v = p2; x = v;  unboxes p2 (an Integer): moved into the try, the handler would
        // catch the NullPointerException of a null p2.
        unchanged(
            plain(vec![
                Stmt::Declare {
                    local: LocalId(8),
                    init: Some(local(2, integer.clone())),
                },
                assign(x(5), x(8)),
            ]),
            "a declaration that unboxes",
        );
        // x = p3 ? 1 : 2;  unboxes the Boolean p3.
        unchanged(
            plain(vec![assign(
                x(5),
                cond(local(3, boolean.clone()), int(1), int(2), JType::INT),
            )]),
            "a conditional over a Boolean",
        );
        // x = p0 ? 1 : p2;  unboxes the arm p2 (the conditional is an int).
        unchanged(
            plain(vec![assign(
                x(5),
                cond(b(0), int(1), local(2, integer.clone()), JType::INT),
            )]),
            "a conditional with a boxed arm",
        );
        // The same without a conversion is moved: int v = p4; x = v; and x = p0 ? 1 : 2.
        rewritten(
            plain(vec![
                Stmt::Declare {
                    local: LocalId(8),
                    init: Some(x(4)),
                },
                assign(x(5), x(8)),
            ]),
            "a declaration without a conversion",
        );
        rewritten(
            plain(vec![assign(x(5), cond(b(0), int(1), int(2), JType::INT))]),
            "a conditional over a boolean",
        );
    });
}

#[test]
fn labeled_jumps_to_the_innermost_loop_lose_their_label() {
    with_loops(|h| {
        // L5: while (true) { if (p0) { break L5; } x++; continue L5; } return x;
        let lp = Stmt::While {
            cond: tru(),
            body: vec![
                if_(b(0), vec![brk(5)], vec![]),
                set(1, 1),
                Stmt::Continue(Some(LabelId(5))),
            ],
            label: Some(LabelId(5)),
        };
        let body = vec![
            Stmt::Declare {
                local: LocalId(1),
                init: Some(int(0)),
            },
            lp,
            ret(x(1)),
        ];
        case(
            h,
            vec![JType::BOOLEAN],
            vec![JType::INT],
            body,
            |unit, facts| {
                assert!(tidy("labeled blocks", unit, facts));
                verified(unit);
                assert!(!has_label(stmts(unit)), "{:#?}", stmts(unit));
            },
        );
    });
}

#[test]
fn loop_conditions_lead_and_trail() {
    with_loops(|h| {
        // while (true) { if (p0) { break; } x = 1; } -> while (!p0) { x = 1; }
        let body = vec![
            Stmt::Declare {
                local: LocalId(1),
                init: Some(int(0)),
            },
            while_true(vec![if_(b(0), vec![Stmt::Break(None)], vec![]), set(1, 1)]),
            ret(x(1)),
        ];
        case(
            h,
            vec![JType::BOOLEAN],
            vec![JType::INT],
            body,
            |unit, facts| {
                assert!(tidy("loop conditions", unit, facts));
                verified(unit);
                let Stmt::While { cond, body, .. } = &stmts(unit)[1] else {
                    panic!("{:#?}", stmts(unit))
                };
                assert!(matches!(cond.kind, ExprKind::Unary { op: JUnOp::Not, .. }));
                assert_eq!(body, &vec![set(1, 1)]);
            },
        );
        // while (true) { x = 1; if (p0) { break; } } -> do { x = 1; } while (!p0);
        let body = vec![
            Stmt::Declare {
                local: LocalId(1),
                init: Some(int(0)),
            },
            while_true(vec![set(1, 1), if_(b(0), vec![Stmt::Break(None)], vec![])]),
            ret(x(1)),
        ];
        case(
            h,
            vec![JType::BOOLEAN],
            vec![JType::INT],
            body,
            |unit, facts| {
                assert!(tidy("loop conditions", unit, facts));
                verified(unit);
                assert!(
                    matches!(stmts(unit)[1], Stmt::DoWhile { .. }),
                    "{:#?}",
                    stmts(unit)
                );
            },
        );
        // A `continue` would test the condition in a `do`: the loop stays.
        let body = vec![
            Stmt::Declare {
                local: LocalId(1),
                init: Some(int(0)),
            },
            while_true(vec![
                set(1, 1),
                if_(b(1), vec![Stmt::Continue(None)], vec![]),
                set(1, 2),
                if_(b(0), vec![Stmt::Break(None)], vec![]),
            ]),
            ret(x(1)),
        ];
        case(
            h,
            vec![JType::BOOLEAN, JType::BOOLEAN],
            vec![JType::INT],
            body,
            |unit, facts| {
                let before = stmts(unit).clone();
                assert!(!tidy("loop conditions", unit, facts));
                assert_eq!(stmts(unit), &before);
            },
        );
        // Exit code with another break out of the loop: moving it after the loop would run
        // it on the other break too. The loop stays.
        let body = vec![
            Stmt::Declare {
                local: LocalId(2),
                init: Some(int(0)),
            },
            while_true(vec![
                if_(b(0), vec![set(2, 9), Stmt::Break(None)], vec![]),
                if_(b(1), vec![Stmt::Break(None)], vec![]),
                set(2, 1),
            ]),
            ret(x(2)),
        ];
        case(
            h,
            vec![JType::BOOLEAN, JType::BOOLEAN],
            vec![JType::INT],
            body,
            |unit, facts| {
                let before = stmts(unit).clone();
                assert!(!tidy("loop conditions", unit, facts));
                assert_eq!(stmts(unit), &before);
            },
        );
    });
}

#[test]
fn guard_clauses_and_names() {
    with_loops(|h| {
        let throwable = JType::class(h.ty("Ljava/lang/Throwable;"));
        // if (p0) { int a = 1; x = a; x = 2; } else { throw t; } return x;
        // -> if (!p0) { throw t; } int a = 1; x = a; x = 2; return x;
        let body = |later: bool| {
            let mut v = vec![
                Stmt::Declare {
                    local: LocalId(2),
                    init: Some(int(0)),
                },
                if_(
                    b(0),
                    vec![
                        Stmt::Declare {
                            local: LocalId(3),
                            init: Some(int(1)),
                        },
                        assign(x(2), x(3)),
                        set(2, 2),
                    ],
                    vec![Stmt::Throw(local(1, throwable.clone()))],
                ),
            ];
            if later {
                v.push(Stmt::Declare {
                    local: LocalId(4),
                    init: Some(int(5)),
                });
                v.push(assign(x(2), x(4)));
            }
            v.push(ret(x(2)));
            v
        };
        let params = vec![JType::BOOLEAN, throwable.clone()];
        let vars = vec![JType::INT, JType::INT, JType::INT];
        case(
            h,
            params.clone(),
            vars.clone(),
            body(false),
            |unit, facts| {
                assert!(tidy("guard clauses", unit, facts));
                verified(unit);
                let s = stmts(unit);
                let Stmt::If { cond, then, else_ } = &s[1] else {
                    panic!("{s:#?}")
                };
                assert!(matches!(cond.kind, ExprKind::Unary { op: JUnOp::Not, .. }));
                assert!(matches!(then[..], [Stmt::Throw(_)]));
                assert!(else_.is_empty());
                assert_eq!(s.len(), 6, "{s:#?}");
            },
        );
        // A local named like the moved one, declared after the `if`: the two would share a
        // scope and a name. The guard is refused.
        case(h, params, vars, body(true), |unit, facts| {
            name_local(unit, 3, "count");
            name_local(unit, 4, "count");
            let before = stmts(unit).clone();
            assert!(!tidy("guard clauses", unit, facts));
            assert_eq!(stmts(unit), &before);
        });
        // Else-after-return: if (p0) { return 1; } else { x = 2; } return x;
        let body = vec![
            Stmt::Declare {
                local: LocalId(1),
                init: Some(int(0)),
            },
            if_(b(0), vec![ret(int(1))], vec![set(1, 2)]),
            ret(x(1)),
        ];
        case(
            h,
            vec![JType::BOOLEAN],
            vec![JType::INT],
            body,
            |unit, facts| {
                assert!(tidy("guard clauses", unit, facts));
                verified(unit);
                let s = stmts(unit);
                assert!(matches!(&s[1], Stmt::If { else_, .. } if else_.is_empty()));
                assert_eq!(s[2], set(1, 2));
            },
        );
    });
}

#[test]
fn boolean_statements() {
    with_loops(|h| {
        // if (p0) { return true; } return false;  ->  return p0;  (and swapped: !p0)
        for (t, negated) in [(true, false), (false, true)] {
            let body = vec![if_(b(0), vec![ret(lit_bool(t))], vec![]), ret(lit_bool(!t))];
            case(h, vec![JType::BOOLEAN], vec![], body, |unit, facts| {
                assert!(tidy("boolean values (statements)", unit, facts));
                let s = stmts(unit);
                let [Stmt::Return(Some(v))] = &s[..] else {
                    panic!("{s:#?}")
                };
                assert_eq!(
                    matches!(v.kind, ExprKind::Unary { op: JUnOp::Not, .. }),
                    negated,
                    "{v:?}"
                );
            });
        }
        // if (p0) { z = true; } else { z = false; }  ->  z = p0;
        let z = || local(1, JType::BOOLEAN);
        let body = vec![
            Stmt::Declare {
                local: LocalId(1),
                init: None,
            },
            if_(
                b(0),
                vec![assign(z(), lit_bool(true))],
                vec![assign(z(), lit_bool(false))],
            ),
            ret(int(0)),
        ];
        case(
            h,
            vec![JType::BOOLEAN],
            vec![JType::BOOLEAN],
            body,
            |unit, facts| {
                assert!(tidy("boolean values (statements)", unit, facts));
                verified(unit);
                assert_eq!(stmts(unit)[1], assign(z(), b(0)));
            },
        );
        // A `Boolean` condition unboxes and may throw: left alone.
        let boxed = JType::class(h.ty("Ljava/lang/Boolean;"));
        let body = vec![
            if_(local(0, boxed.clone()), vec![ret(lit_bool(true))], vec![]),
            ret(lit_bool(false)),
        ];
        case(h, vec![boxed], vec![], body, |unit, facts| {
            assert!(!tidy("boolean values (statements)", unit, facts));
        });
    });
}

#[test]
fn negations_trailing_return_and_redundant_copies() {
    with_loops(|h| {
        // if (!p0) { x = 1; } else { x = 2; }  ->  if (p0) { x = 2; } else { x = 1; }
        let body = vec![
            Stmt::Declare {
                local: LocalId(1),
                init: None,
            },
            if_(
                Expr::synth(
                    ExprKind::Unary {
                        op: JUnOp::Not,
                        e: Box::new(b(0)),
                    },
                    JType::BOOLEAN,
                ),
                vec![set(1, 1)],
                vec![set(1, 2)],
            ),
            ret(x(1)),
        ];
        case(
            h,
            vec![JType::BOOLEAN],
            vec![JType::INT],
            body,
            |unit, facts| {
                assert!(tidy("negations (if-else)", unit, facts));
                assert_eq!(stmts(unit)[1], if_(b(0), vec![set(1, 2)], vec![set(1, 1)]));
            },
        );
        // A trailing `return;`.
        let mut unit = h.unit(
            h.m(HOST),
            MethodKind::Static,
            JType::VOID,
            vec![JType::INT],
            vec![],
            vec![set(0, 1), Stmt::Return(None)],
        );
        let lift = expr_common::hand::lift(h.program);
        let facts = h.facts(&lift);
        assert!(tidy("trailing return", &mut unit, &facts));
        assert_eq!(stmts(&unit), &vec![set(0, 1)]);
        // Redundant copies: x = y; f(); x = y;  ->  the second goes. Across an exceptional
        // edge into a handler (the catch clause's own `x = y`) and after a write of `y`, the
        // copies stay.
        let throwable = JType::class(h.ty("Ljava/lang/Throwable;"));
        let body = vec![
            Stmt::Declare {
                local: LocalId(1),
                init: Some(int(0)),
            },
            Stmt::Declare {
                local: LocalId(2),
                init: Some(x(0)),
            },
            Stmt::Try {
                resources: vec![],
                body: vec![
                    assign(x(1), x(2)),
                    div(0, 2),
                    assign(x(1), x(2)),
                    div(0, 2),
                    assign(x(1), x(2)),
                    set(2, 4),
                    assign(x(1), x(2)),
                ],
                catches: vec![CatchClause {
                    types: vec![throwable.clone()],
                    param: LocalId(3),
                    body: vec![assign(x(1), x(2)), ret(x(1))],
                }],
                finally: None,
            },
            ret(x(1)),
        ];
        case(
            h,
            vec![JType::INT],
            vec![JType::INT, JType::INT, throwable],
            body,
            |unit, facts| {
                assert!(tidy("redundant copies", unit, facts));
                verified(unit);
                let Stmt::Try { body, catches, .. } = &stmts(unit)[2] else {
                    panic!()
                };
                assert_eq!(
                    body,
                    &vec![
                        assign(x(1), x(2)),
                        div(0, 2),
                        div(0, 2),
                        set(2, 4),
                        assign(x(1), x(2)),
                    ]
                );
                assert_eq!(catches[0].body.len(), 2);
            },
        );
    });
}

#[test]
fn hostile_labels_and_nesting_stay_within_budget() {
    with_loops(|h| {
        // 3,000 labeled blocks in a row, each `L: { if (p0) { x = k; break L; } x = -k; }`, and
        // 60 labeled blocks nested in each other (as deep as a body verifies), each breaking
        // to the outermost.
        let mut body = vec![Stmt::Declare {
            local: LocalId(1),
            init: Some(int(0)),
        }];
        for k in 0..3_000u32 {
            body.push(labeled(
                k,
                vec![
                    if_(b(0), vec![set(1, k as i32), brk(k)], vec![]),
                    set(1, -(k as i32)),
                ],
            ));
        }
        let mut nest = vec![if_(b(0), vec![brk(10_000)], vec![]), set(1, 7)];
        for k in 1..60u32 {
            nest = vec![
                labeled(10_000 + k, nest),
                if_(b(0), vec![brk(10_000)], vec![]),
            ];
        }
        body.push(labeled(10_000, nest));
        body.push(ret(x(1)));
        case(
            h,
            vec![JType::BOOLEAN],
            vec![JType::INT],
            body.clone(),
            |unit, facts| {
                verified(unit);
                let t = Instant::now();
                assert!(tidy("labeled blocks", unit, facts));
                let took = t.elapsed();
                eprintln!("hostile labels: {took:?}");
                assert!(took < Duration::from_secs(60), "{took:?}");
                verified(unit);
            },
        );
        // Copies of copies: 40 statements `if (p0) { x = k; if (p1) { break L; } }` in a row
        // before a one-statement tail, each of which would copy everything after it into
        // both of its fall-throughs (2^40 statements): refused as soon as a copy exceeds the
        // tail limits, so the label stays and the run stays short.
        let mut chain = Vec::new();
        for k in 0..40 {
            chain.push(if_(
                b(0),
                vec![set(2, k), if_(b(1), vec![brk(20_000)], vec![])],
                vec![],
            ));
        }
        chain.push(set(2, 0));
        let doubling = vec![
            Stmt::Declare {
                local: LocalId(2),
                init: Some(int(0)),
            },
            labeled(20_000, chain),
            ret(x(2)),
        ];
        let p = vec![JType::BOOLEAN, JType::BOOLEAN];
        case(h, p, vec![JType::INT], doubling, |unit, facts| {
            let t = Instant::now();
            tidy("labeled blocks", unit, facts);
            let took = t.elapsed();
            eprintln!("doubling copies: {took:?}");
            assert!(took < Duration::from_secs(20), "{took:?}");
            verified(unit);
            assert!(has_label(stmts(unit)));
        });
        // A small budget runs out without harm: the body is still well formed, and the pass
        // says it ran out.
        case(
            h,
            vec![JType::BOOLEAN],
            vec![JType::INT],
            body,
            |unit, facts| {
                let mut fuel = Fuel::new(20_000);
                tidy_with("labeled blocks", unit, facts, &mut fuel);
                assert!(fuel.is_exhausted());
                verified(unit);
            },
        );
    });
}

/// The idiom fixpoint's budget for a unit of `nodes` nodes, as the driver gives it
/// (`DecompileOptions::default()`: `idioms` + `idioms_per_node` per node).
fn driver_budget(nodes: u64) -> u64 {
    let o = DecompileOptions::default();
    o.budgets
        .idioms
        .saturating_add(o.budgets.idioms_per_node.saturating_mul(nodes))
}

/// Runs pass `name` once over `unit` with the driver's budget for it; returns whether it
/// changed something, the fuel it used and the body's size in nodes. The budget must not
/// run out, and the fuel used must stay within `per_node` units per node.
fn budgeted(
    name: &str,
    unit: &mut UnitAst,
    facts: &UnitFacts<'_>,
    per_node: u64,
) -> (bool, u64, u64) {
    let nodes = dexrs_idioms::walk::node_count(stmts(unit)) as u64;
    let budget = driver_budget(nodes);
    let mut fuel = Fuel::new(budget);
    let t = Instant::now();
    let changed = tidy_with(name, unit, facts, &mut fuel);
    let used = budget - fuel.remaining();
    eprintln!(
        "{name}: {nodes} nodes, {used} units ({}/node), {:?}",
        used / nodes.max(1),
        t.elapsed()
    );
    assert!(!fuel.is_exhausted(), "{name}: the budget ran out");
    assert!(
        used <= per_node.saturating_mul(nodes),
        "{name}: {used} units for {nodes} nodes"
    );
    (changed, used, nodes)
}

/// Runs `f` on a thread with a 2 MiB stack, the size of a rayon worker's, so that a walk
/// recursing once per statement of a list shows as a stack overflow.
fn on_small_stack(f: impl FnOnce() + Send + 'static) {
    std::thread::Builder::new()
        .stack_size(2 << 20)
        .spawn(f)
        .unwrap()
        .join()
        .unwrap();
}

/// The statements of a hostile flat list.
const N: u32 = 3_000;
/// The locals holding a literal in the hostile copies case.
const M: u32 = 5_000;
/// The locals holding a long string in the hostile copies case.
const S: u32 = 2_000;

#[test]
fn hostile_flat_lists_stay_within_budget() {
    on_small_stack(|| {
        with_loops(|h| {
            let throwable = JType::class(h.ty("Ljava/lang/Throwable;"));
            // L0: { try { x /= p1; } catch (Throwable t) { x = k; break L0; } (x 3,000)
            // x = -1; } return x;  every try holds a break of the one block: the shape
            // string-encryption obfuscators leave hundreds of times in one method.
            let mut block = Vec::new();
            for k in 0..N {
                block.push(Stmt::Try {
                    resources: vec![],
                    body: vec![div(2, 1)],
                    catches: vec![CatchClause {
                        types: vec![throwable.clone()],
                        param: LocalId(3),
                        body: vec![set(2, k as i32), brk(0)],
                    }],
                    finally: None,
                });
            }
            block.push(set(2, -1));
            let body = vec![
                Stmt::Declare {
                    local: LocalId(2),
                    init: Some(int(0)),
                },
                labeled(0, block),
                ret(x(2)),
            ];
            let p = vec![JType::BOOLEAN, JType::INT];
            case(
                h,
                p.clone(),
                vec![JType::INT, throwable.clone()],
                body,
                |unit, facts| {
                    budgeted("labeled blocks", unit, facts, 40);
                    verified(unit);
                    // A try's continuation (the next try) can throw: the label stays.
                    assert!(has_label(stmts(unit)));
                },
            );
            // L0: { if (p0) { x = k; break L0; } (x 3,000) x = -1; } return x;  each `if`
            // would take the rest in its `else`: 3,000 levels, far deeper than a body may
            // nest, so the label stays.
            let mut block = Vec::new();
            for k in 0..N {
                block.push(if_(b(0), vec![set(2, k as i32), brk(0)], vec![]));
            }
            block.push(set(2, -1));
            let body = vec![
                Stmt::Declare {
                    local: LocalId(2),
                    init: Some(int(0)),
                },
                labeled(0, block),
                ret(x(2)),
            ];
            case(h, p.clone(), vec![JType::INT], body, |unit, facts| {
                budgeted("labeled blocks", unit, facts, 40);
                verified(unit);
                assert!(has_label(stmts(unit)));
            });
            // 3,000 blocks that declare a local:
            // L_k: { int y_k = k; if (p0) { x = y_k; break L_k; } x = y_k; }  each freed block
            // joins the list after a scope check of everything that follows it.
            let mut body = vec![Stmt::Declare {
                local: LocalId(2),
                init: Some(int(0)),
            }];
            for k in 0..N {
                let y = 3 + k;
                body.push(labeled(
                    k,
                    vec![
                        Stmt::Declare {
                            local: LocalId(y),
                            init: Some(int(k as i32)),
                        },
                        if_(b(0), vec![assign(x(2), x(y)), brk(k)], vec![]),
                        assign(x(2), x(y)),
                    ],
                ));
            }
            body.push(ret(x(2)));
            let vars = vec![JType::INT; 1 + N as usize];
            case(h, p.clone(), vars.clone(), body, |unit, facts| {
                let (changed, _, _) = budgeted("labeled blocks", unit, facts, 40);
                assert!(changed);
                verified(unit);
                assert!(!has_label(stmts(unit)));
                // Every block joined the method's list.
                assert!(
                    stmts(unit)
                        .iter()
                        .all(|s| !matches!(s, Stmt::Nested(_) | Stmt::Labeled { .. }))
                );
            });
            // 3,000 guards whose else arm declares a local:
            // if (p0) { return k; } else { int y_k = k; x = y_k; }
            let mut body = vec![Stmt::Declare {
                local: LocalId(2),
                init: Some(int(0)),
            }];
            for k in 0..N {
                let y = 3 + k;
                body.push(if_(
                    b(0),
                    vec![ret(int(k as i32))],
                    vec![
                        Stmt::Declare {
                            local: LocalId(y),
                            init: Some(int(k as i32)),
                        },
                        assign(x(2), x(y)),
                    ],
                ));
            }
            body.push(ret(x(2)));
            case(h, p.clone(), vars.clone(), body, |unit, facts| {
                let (changed, _, _) = budgeted("guard clauses", unit, facts, 40);
                assert!(changed);
                verified(unit);
                assert!(stmts(unit).iter().all(|s| !matches!(
                    s,
                    Stmt::If { else_, .. } if !else_.is_empty()
                )));
            });
            // 3,000 loops whose exit code declares a local:
            // while (true) { if (p0) { int y_k = k; x = y_k; break; } x += 1; }
            let mut body = vec![Stmt::Declare {
                local: LocalId(2),
                init: Some(int(0)),
            }];
            for k in 0..N {
                let y = 3 + k;
                body.push(while_true(vec![
                    if_(
                        b(0),
                        vec![
                            Stmt::Declare {
                                local: LocalId(y),
                                init: Some(int(k as i32)),
                            },
                            assign(x(2), x(y)),
                            Stmt::Break(None),
                        ],
                        vec![],
                    ),
                    set(2, 1),
                ]));
            }
            body.push(ret(x(2)));
            case(h, p.clone(), vars, body, |unit, facts| {
                let (changed, _, _) = budgeted("loop conditions", unit, facts, 40);
                assert!(changed);
                verified(unit);
                assert!(
                    stmts(unit)
                        .iter()
                        .all(|s| !matches!(s, Stmt::While { cond, .. } if *cond == tru()))
                );
            });
            // Redundant copies over a large fact set: 5,000 locals holding literals, then
            // 5,000 `if (p0) { v_1 = 5; }` (each arm entered with every fact).
            let mut body = Vec::new();
            for k in 0..M {
                body.push(Stmt::Declare {
                    local: LocalId(2 + k),
                    init: Some(int(k as i32)),
                });
            }
            for _ in 0..M {
                body.push(if_(b(0), vec![set(2, 5)], vec![]));
            }
            body.push(ret(x(2)));
            case(
                h,
                p.clone(),
                vec![JType::INT; M as usize],
                body,
                |unit, facts| {
                    budgeted("redundant copies", unit, facts, 40);
                    verified(unit);
                },
            );
            // The same with long strings: 2,000 `String s_k = "<1,000 chars>";`, then 2,000
            // `if (p0) { s_1 = s_2; }`.
            let string = h.string();
            let mut body = Vec::new();
            for k in 0..S {
                let text = format!("{k:04}{}", "s".repeat(996));
                body.push(Stmt::Declare {
                    local: LocalId(2 + k),
                    init: Some(h.s(&text)),
                });
            }
            for _ in 0..S {
                body.push(if_(
                    b(0),
                    vec![assign(local(2, string.clone()), local(3, string.clone()))],
                    vec![],
                ));
            }
            body.push(ret(int(0)));
            case(
                h,
                p,
                vec![string.clone(); S as usize],
                body,
                |unit, facts| {
                    budgeted("redundant copies", unit, facts, 40);
                    verified(unit);
                },
            );
        });
    });
}

// ---------------------------------------------------------------------------------------
// The whole pipeline over smali

/// The jadx distribution's library directory, holding `smali-3.0.10.jar`.
const JADX_LIB: &str = "/opt/github/jadx/jadx-cli/build/install/jadx/lib";

fn data(rel: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/data/tidy_flow")
        .join(rel)
}

/// Assembles `tests/data/tidy_flow/smali` into `classes.dex` in a scratch directory; `None`,
/// with the reason printed, when java or the smali jar is missing.
fn assemble(test: &str) -> Option<(ScratchDir, PathBuf)> {
    let lib = std::env::var_os("SMALI_LIB").map_or_else(|| PathBuf::from(JADX_LIB), PathBuf::from);
    if !lib.join("smali-3.0.10.jar").is_file() {
        eprintln!("{test}: skipped, no smali-3.0.10.jar in {}", lib.display());
        return None;
    }
    let scratch = ScratchDir::new(&format!("tidy-flow-{test}"));
    let dex = scratch.join("classes.dex");
    let out = Command::new("java")
        .arg("-cp")
        .arg(format!("{}/*", lib.display()))
        .arg("com.android.tools.smali.smali.Main")
        .arg("a")
        .arg("-o")
        .arg(&dex)
        .arg(data("smali"))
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
fn smali_shapes_print_tidy() {
    let Some((_s, dex)) = assemble("shapes") else {
        return;
    };
    let set = dexrs_decompile::embedded_framework().expect("embedded framework");
    let (on, off) = with_program(&dex, &set, |p| (export(p, true), export(p, false)));
    let (on, low) = on;
    assert!(low.is_empty(), "{low:?}");
    let (off, _) = off;
    let shapes_on = unit_text(&on, "tf/Shapes.java");
    let shapes_off = unit_text(&off, "tf/Shapes.java");
    let flow_on = unit_text(&on, "tf/Flow.java");
    let m = |head: &str| (method(shapes_off, head), method(shapes_on, head));
    // Labeled blocks gone where the contract allows (including `longTail`, `tailAfterTry`,
    // `unboxDecl` and `unboxCond`, whose `break label0;` jumps to a quiet `return` and is
    // eliminated by *jump to return* while keeping the long/throwing/unboxing tail outside
    // the `try`), kept where it does not (`Twr.g7` has try-with-resources).
    for head in [
        "int tailOne(",
        "boolean rightAngle(",
        "int copiedTail(",
        "int loopExit(",
        "int longTail(",
        "int tailAfterTry(",
        "int unboxDecl(",
        "int unboxCond(",
    ] {
        let (before, after) = m(head);
        if head != "boolean rightAngle(" {
            assert!(before.contains("label"), "{before}");
        }
        assert!(!after.contains("label"), "{after}");
    }
    // `tailAfterTry`, `unboxDecl`, `unboxCond` must keep their throwing/unboxing tails
    // outside the `try` body (after `catch`).
    for (head, catch_hdr, tail_tok) in [
        (
            "int tailAfterTry(",
            "catch (IllegalStateException",
            "return next(",
        ),
        ("int unboxDecl(", "catch (RuntimeException", "= num;"),
        ("int unboxCond(", "catch (RuntimeException", "? "),
    ] {
        let txt = m(head).1;
        assert!(
            txt.find(catch_hdr).unwrap() < txt.rfind(tail_tok).unwrap(),
            "{head}:\n{txt}"
        );
    }
    // A try-with-resources: the statement after it stays after the resource's close().
    let (twr_on, twr_off) = (
        unit_text(&on, "tf/Twr.java"),
        unit_text(&off, "tf/Twr.java"),
    );
    let (before, after) = (method(twr_off, "int g7("), method(twr_on, "int g7("));
    assert!(before.contains("label"), "{before}");
    assert!(after.contains("label"), "{after}");
    assert!(
        m("int tailOne(").1.contains("&& !"),
        "{}",
        m("int tailOne(").1
    );
    // Loops: the trailing test is a `do`, unless a `continue` would test it.
    assert!(m("int trailingTest(").1.contains("} while ("));
    assert!(m("int trailingWithContinue(").1.contains("while (true)"));
    // Redundant copies: the repeated `x = y;` lines go but one.
    let repeated = |text: &str| {
        let lines: Vec<&str> = text.lines().map(str::trim).collect();
        lines
            .windows(1)
            .filter(|w| {
                let l = w[0];
                l.ends_with(';')
                    && l.split_once(" = ").is_some_and(|(a, b)| {
                        !a.contains(' ')
                            && b.trim_end_matches(';').chars().all(char::is_alphanumeric)
                    })
                    && lines.iter().filter(|x| **x == l).count() > 1
            })
            .count()
    };
    let (before, after) = m("int copies(");
    assert!(repeated(before) > repeated(after), "{before}\n{after}");
    // Else-after-return.
    assert!(!m("int elseAfterReturn(").1.contains("} else"));
    // A `Boolean` condition keeps its `if`.
    assert!(m("boolean boxed(").1.contains("if ("));
    // d8's Flow: guards and boolean returns.
    assert!(method(flow_on, "boolean notBoth(").contains("return !(a && b);"));
    assert!(!method(flow_on, "int guard(").contains("else"));
    assert!(!flow_on.contains("label"), "{flow_on}");
}

#[test]
fn smali_shapes_recompile_and_run_alike() {
    let Some(jc) = dexrs_testkit::javacheck_or_skip("smali_shapes_recompile_and_run_alike") else {
        return;
    };
    let Some((_s, dex)) = assemble("exec") else {
        return;
    };
    let set = dexrs_decompile::embedded_framework().expect("embedded framework");
    let ((on, low), (off, _)) = with_program(&dex, &set, |p| (export(p, true), export(p, false)));
    assert!(low.is_empty(), "{low:?}");
    let scratch = ScratchDir::new("tidy-flow-exec");
    let mut cp = Vec::new();
    if let Ok(android) = dexrs_testkit::android_jar() {
        cp.push(android);
    }
    let off_classes = compile(jc, &scratch.join("off"), &off, &cp);
    let on_classes = compile(jc, &scratch.join("on"), &on, &cp);
    let originals: Vec<(String, String)> = ["tf/Flow.java", "tf/Twr.java"]
        .iter()
        .map(|f| {
            let text = std::fs::read_to_string(data(&format!("original/{f}"))).unwrap();
            ((*f).to_owned(), text)
        })
        .collect();
    let orig_classes = compile(jc, &scratch.join("original"), &originals, &cp);
    let set = |name: &str, original: &Path, recompiled: &Path| {
        JsonValue::object([
            ("name", JsonValue::str(name)),
            (
                "original",
                JsonValue::strs([original.display().to_string()]),
            ),
            (
                "recompiled",
                JsonValue::strs([recompiled.display().to_string()]),
            ),
        ])
    };
    let input = JsonValue::object([
        ("variant", JsonValue::str("tidy-flow")),
        (
            "sets",
            JsonValue::Array(vec![
                set("tidy-on-vs-off", &off_classes, &on_classes),
                set("tidy-on-vs-java", &orig_classes, &on_classes),
            ]),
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
        assert!(count(c, "subjects_executed") > 10, "{}", s.to_pretty());
    }
    assert_eq!(count(totals, "differences"), 0, "{}", result.to_pretty());
    assert_eq!(count(totals, "abandoned"), 0, "{}", result.to_pretty());
}
