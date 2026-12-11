//! Integration and unit tests for Phase 4 stage K2b — Expressions (`docs/KOTLIN.md`
//! §4.5, §4.6, §4.7, §4.8, §4.13, §4.14 and per-unit `ConcatMode` in `plan/languages.rs`).
//!
//! Covers positive and negative cases per rule, exactness edge cases (order of evaluation,
//! IEEE float/double NaN semantics, nullability, smart-cast stability, `finally` assignments,
//! `continue` in counted loops, non-constant `$default` masks), and `ktcheck` serve-mode
//! compilation checks on printed Kotlin output.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::print_stdout,
    clippy::print_stderr
)]

mod common;

use std::sync::Arc;

use dexrs_ast::{
    Case, CaseLabel, CatchClause, ClassAst, ConcatMode, ElvisDefault, Expr, ExprKind, GroupId,
    HiddenReason, HideKind, JBinOp, JParam, JString, JType, JUnOp, JvmDefaultMode, KBlock,
    KClassKind, KFlags, KLocal, KLog, KModifiers, KNull, KParam, KType, KotlinClassDecl,
    KotlinFunDecl, KotlinHide, KotlinUnit, LabelId, LambdaBody, LambdaOrigin, Literal, LocalDecl,
    LocalId, LocalRole, MemberAst, MethodAst, MethodKind, NameHint, PrimaryCtor, RangeKind, Stmt,
    TemplatePart, UnitAst, WhenArm, WhenCond, WhenExpr, WhenOrigin, WhenSubject,
};
use dexrs_idioms::{IdiomTarget, Plan, PlanParts, UnitFacts, UnitId, UnitParts};
use dexrs_ir::{Fuel, InvokeKind, InvokeTarget};
use dexrs_kotlin::{
    KotlinBudgets, KotlinOptions, KotlinPlanned, RuntimeRole, languages, passes, plan,
};
use dexrs_model::{AccessFlags, ClassId, MethodId, Program, TypeId};
use dexrs_types::UnitSignatures;

use common::plan_util;

/// Looks up a registered K2b pass by its exact registry name.
fn pass_by_name(name: &str) -> &'static dyn dexrs_idioms::Pass {
    passes()
        .iter()
        .find(|r| r.name() == name)
        .unwrap_or_else(|| panic!("missing pass {name:?}"))
        .pass()
}

/// Runs a sequence of passes to a fixpoint (bounded to 8 rounds) on `unit`.
fn run_passes(names: &[&str], unit: &mut UnitAst, facts: &UnitFacts<'_>) -> bool {
    let mut any = false;
    let mut fuel = Fuel::new(2_000_000);
    for _ in 0..8 {
        let mut round = false;
        for &n in names {
            let p = pass_by_name(n);
            assert_eq!(p.targets(), &[IdiomTarget::Kotlin]);
            round |= p.run(unit, facts, &mut fuel);
        }
        any |= round;
        if !round {
            break;
        }
    }
    any
}

fn make_local(ty: JType, role: LocalRole) -> LocalDecl {
    LocalDecl {
        name_hint: None,
        ty,
        values: Vec::new(),
        is_final: role == LocalRole::Param,
        role,
        origin: None,
        kotlin: None,
    }
}

fn empty_kotlin_unit(top: ClassId, classes: Vec<ClassAst>, concat: ConcatMode) -> UnitAst {
    let mut u = UnitAst::new(top, classes);
    u.kotlin = Some(KotlinUnit {
        group: GroupId(0),
        facade: None,
        module: "test".into(),
        jvm_default: JvmDefaultMode::Enable,
        concat,
    });
    u
}

fn with_planned_fixture<R>(
    fixture_name: &str,
    f: impl FnOnce(&Program<'_>, &Plan, &KotlinPlanned) -> R,
) -> R {
    let path = plan_util::fixtures_dir().join("dex").join(fixture_name);
    let mut libs = Vec::new();
    if let Some(j) = plan_util::kotlin_stdlib_jar() {
        libs.push(j);
    }
    let opts = KotlinOptions {
        compose_plain: false,
        libraries: libs,
        budgets: KotlinBudgets::DEFAULT,
        ..KotlinOptions::default()
    };
    plan_util::with_program(&path, |program| {
        let mut fuel = Fuel::new(opts.budgets.plan);
        let lift = |m| plan_util::lift_method(program, m);
        let kp = plan(program, &opts, &lift, &mut fuel);
        let base_plan = plan_util::build_units(program);
        let ku = languages(&kp, program, base_plan.units(), None, &lift, &mut fuel);
        let planned = Arc::new(KotlinPlanned {
            program: kp,
            units: ku,
        });
        let full_plan = Plan::new(
            program,
            PlanParts {
                units: base_plan
                    .units()
                    .iter()
                    .map(|u| UnitParts {
                        top: u.top(),
                        classes: u.classes().to_vec(),
                    })
                    .collect(),
                ..PlanParts::default()
            },
        )
        .expect("Plan::new")
        .with_kotlin(planned.clone());
        f(program, &full_plan, &planned)
    })
}

fn find_method(program: &Program<'_>, class_desc: &str, name: &str) -> MethodId {
    let sym = program.symbols();
    let ty = sym
        .lookup_type(class_desc)
        .unwrap_or_else(|| panic!("missing type {class_desc}"));
    let def = program
        .class(ty)
        .unwrap_or_else(|| panic!("missing class {class_desc}"));
    def.methods
        .iter()
        .find(|m| sym.get_string(sym.method(m.id).name) == Some(name))
        .unwrap_or_else(|| panic!("missing method {class_desc}->{name}"))
        .id
}

fn has_log(log: &[(&'static str, KLog)], pass: &str, is_rewrite: bool) -> bool {
    log.iter().any(|(p, k)| {
        *p == pass
            && match k {
                KLog::Rewrite => is_rewrite,
                KLog::Refused(_) => !is_rewrite,
            }
    })
}

fn has_refusal_containing(log: &[(&'static str, KLog)], pass: &str, needle: &str) -> bool {
    log.iter().any(|(p, k)| {
        *p == pass
            && match k {
                KLog::Refused(why) => why.contains(needle),
                KLog::Rewrite => false,
            }
    })
}

// ============================================================================
// 1. Per-unit ConcatMode detection (`plan/languages.rs`) & Templates (§4.7)
// ============================================================================

#[test]
fn concat_mode_detects_inline_on_concat18_and_indy_on_strings() {
    with_planned_fixture("kotlin-concat18.dex", |program, _plan, planned| {
        let mut saw_inline = false;
        for i in 0..planned.units.unit_count() {
            let uid = UnitId(u32::try_from(i).unwrap());
            if planned.units.is_kotlin_unit(uid)
                && planned.units.concat_mode(uid) == ConcatMode::Inline
            {
                saw_inline = true;
            }
        }
        assert!(
            saw_inline,
            "kotlin-concat18 should record ConcatMode::Inline on its Kotlin unit(s); classes={}",
            program.classes().count()
        );
    });

    with_planned_fixture("kotlin-strings.dex", |_program, _plan, planned| {
        for i in 0..planned.units.unit_count() {
            let uid = UnitId(u32::try_from(i).unwrap());
            if planned.units.is_kotlin_unit(uid) {
                assert_eq!(
                    planned.units.concat_mode(uid),
                    ConcatMode::Indy,
                    "kotlin-strings Kotlin unit {uid:?} should record ConcatMode::Indy"
                );
            }
        }
    });
}

#[test]
fn template_positive_and_negative_rules() {
    with_planned_fixture("kotlin-strings.dex", |program, plan, _planned| {
        let sym = program.symbols();
        let str_ty = sym.lookup_type("Ljava/lang/String;").unwrap();
        let str_jty = JType::class(str_ty);
        let item_ty = sym.lookup_type("Lfx/kotlin/strings/Item;").unwrap();
        let item_cid = program.class_id(item_ty).unwrap();
        let m_id = find_method(program, "Lfx/kotlin/strings/Item;", "toString");

        // Positive: `"Item(" + x + ')'` with Byte cast `(int) b` stripped and char folded.
        let mut cls = ClassAst::new(item_cid, item_ty, AccessFlags::PUBLIC);
        let mut m = MethodAst::new(
            m_id,
            MethodKind::Instance,
            AccessFlags::PUBLIC,
            str_jty.clone(),
        );
        m.body.locals = vec![
            make_local(JType::BYTE, LocalRole::Var),
            make_local(JType::Array(Box::new(JType::CHAR)), LocalRole::Var),
        ];
        // `"v=" + (int) b + ')'`
        let pos_add = Expr::synth(
            ExprKind::Binary {
                op: JBinOp::Add,
                l: Box::new(Expr::synth(
                    ExprKind::Binary {
                        op: JBinOp::Add,
                        l: Box::new(Expr::lit(
                            Literal::Str(JString::from("v=")),
                            str_jty.clone(),
                        )),
                        r: Box::new(Expr::synth(
                            ExprKind::Cast {
                                ty: JType::INT,
                                e: Box::new(Expr::local(LocalId(0), JType::BYTE)),
                            },
                            JType::INT,
                        )),
                    },
                    str_jty.clone(),
                )),
                r: Box::new(Expr::lit(Literal::Char(u16::from(b')')), JType::CHAR)),
            },
            str_jty.clone(),
        );
        // Negative: `"arr=" + charArr` (char[] operand must be refused!).
        let neg_add = Expr::synth(
            ExprKind::Binary {
                op: JBinOp::Add,
                l: Box::new(Expr::lit(
                    Literal::Str(JString::from("arr=")),
                    str_jty.clone(),
                )),
                r: Box::new(Expr::local(LocalId(1), JType::Array(Box::new(JType::CHAR)))),
            },
            str_jty.clone(),
        );
        m.body.stmts = vec![Stmt::Expr(pos_add), Stmt::Return(Some(neg_add))];
        cls.members.push(MemberAst::Method(m));

        let mut unit = empty_kotlin_unit(item_cid, vec![cls], ConcatMode::Indy);
        let sigs = UnitSignatures::default();
        let lift = |mid| plan_util::lift_method(program, mid);
        let facts = UnitFacts {
            program,
            plan,
            sigs: &sigs,
            methods: &[],
            lift_other: &lift,
            unit: UnitId(0),
        };
        assert!(run_passes(&["template"], &mut unit, &facts));
        let MemberAst::Method(m_after) = &unit.classes[0].members[0] else {
            panic!("expected method");
        };
        // First statement rewritten to `StringTemplate([Text("v="), Expr(Local(0)), Text(")")])`.
        let Stmt::Expr(Expr {
            kind: ExprKind::StringTemplate(parts),
            ..
        }) = &m_after.body.stmts[0]
        else {
            panic!("expected StringTemplate, got {:?}", m_after.body.stmts[0]);
        };
        assert_eq!(parts.len(), 3);
        assert_eq!(parts[0], TemplatePart::Text(JString::from("v=")));
        assert!(
            matches!(&parts[1], TemplatePart::Expr(e) if matches!(e.kind, ExprKind::Local(LocalId(0))))
        );
        assert_eq!(parts[2], TemplatePart::Text(JString::from(")")));

        // Second statement refused because of `char[]`.
        assert!(matches!(
            &m_after.body.stmts[1],
            Stmt::Return(Some(Expr {
                kind: ExprKind::Binary {
                    op: JBinOp::Add,
                    ..
                },
                ..
            }))
        ));
        assert!(has_log(&m_after.kotlin_log, "template", true));
        assert!(has_refusal_containing(
            &m_after.kotlin_log,
            "template",
            "char[]"
        ));
    });
}

// ============================================================================
// 2. Intrinsics (§4.8): param check, expression check, !!, areEqual, non-null
//    cast, compare, lateinit dead return null
// ============================================================================

#[test]
fn intrinsics_param_expr_notnull_cast_areequal_and_lateinit() {
    with_planned_fixture("kotlin-runtime.dex", |program, plan, planned| {
        let sym = program.symbols();
        let str_ty = sym.lookup_type("Ljava/lang/String;").unwrap();
        let str_jty = JType::class(str_ty);
        let obj_ty = program.object_type();
        let obj_jty = JType::class(obj_ty);
        let late_ty = sym.lookup_type("Lfx/kotlin/runtime/Late;").unwrap();
        let late_cid = program.class_id(late_ty).unwrap();

        let param_check_m = planned
            .program
            .runtime()
            .methods(RuntimeRole::CheckNotNullParameter)[0];
        let expr_check_m = planned
            .program
            .runtime()
            .methods(RuntimeRole::CheckNotNullExpressionValue)[0];
        let cnm_m = planned
            .program
            .runtime()
            .methods(RuntimeRole::CheckNotNullMessage)[0];
        let are_eq_m = planned.program.runtime().methods(RuntimeRole::AreEqual)[0];
        let uninit_m = planned
            .program
            .runtime()
            .methods(RuntimeRole::ThrowUninitializedProperty)[0];

        let set_name_id = find_method(program, "Lfx/kotlin/runtime/Late;", "setName");
        let get_name_id = find_method(program, "Lfx/kotlin/runtime/Late;", "getName");
        let to_string_m = sym
            .lookup_type("Ljava/lang/Object;")
            .and_then(|ot| {
                (0..sym.method_count()).find_map(|i| {
                    let mid = MethodId(u32::try_from(i).ok()?);
                    let ms = sym.get_method(mid)?;
                    (ms.class == ot && sym.get_string(ms.name) == Some("toString")).then_some(mid)
                })
            })
            .expect("Object.toString");

        let mut cls = ClassAst::new(late_cid, late_ty, AccessFlags::PUBLIC);

        // Method 1: positive param check + expression check + non-null cast + negative non-null cast + areEqual
        let mut m1 = MethodAst::new(
            set_name_id,
            MethodKind::Instance,
            AccessFlags::PUBLIC,
            JType::VOID,
        );
        m1.params = vec![JParam {
            local: LocalId(0),
            annotations: Vec::new(),
        }];
        m1.body.locals = vec![
            make_local(str_jty.clone(), LocalRole::Param),
            make_local(str_jty.clone(), LocalRole::Var),
            make_local(obj_jty.clone(), LocalRole::Var),
        ];
        m1.body.stmts = vec![
            // Positive param check:
            Stmt::Expr(Expr::synth(
                ExprKind::Call {
                    recv: None,
                    target: InvokeTarget::Method(param_check_m),
                    kind: InvokeKind::Static,
                    type_args: Vec::new(),
                    args: vec![
                        Expr::local(LocalId(0), str_jty.clone()),
                        Expr::lit(Literal::Str(JString::from("myName")), str_jty.clone()),
                    ],
                },
                JType::VOID,
            )),
            // Positive expression check after Java platform call `toString()`:
            Stmt::Declare {
                local: LocalId(1),
                init: Some(Expr::synth(
                    ExprKind::Call {
                        recv: Some(Box::new(Expr::local(LocalId(0), str_jty.clone()))),
                        target: InvokeTarget::Method(to_string_m),
                        kind: InvokeKind::Virtual,
                        type_args: Vec::new(),
                        args: Vec::new(),
                    },
                    str_jty.clone(),
                )),
            },
            Stmt::Expr(Expr::synth(
                ExprKind::Call {
                    recv: None,
                    target: InvokeTarget::Method(expr_check_m),
                    kind: InvokeKind::Static,
                    type_args: Vec::new(),
                    args: vec![
                        Expr::local(LocalId(1), str_jty.clone()),
                        Expr::lit(
                            Literal::Str(JString::from("toString(...)")),
                            str_jty.clone(),
                        ),
                    ],
                },
                JType::VOID,
            )),
            // Positive non-null cast:
            Stmt::Expr(Expr::synth(
                ExprKind::Call {
                    recv: None,
                    target: InvokeTarget::Method(cnm_m),
                    kind: InvokeKind::Static,
                    type_args: Vec::new(),
                    args: vec![
                        Expr::local(LocalId(2), obj_jty.clone()),
                        Expr::lit(
                            Literal::Str(JString::from(
                                "null cannot be cast to non-null type kotlin.String",
                            )),
                            str_jty.clone(),
                        ),
                    ],
                },
                JType::VOID,
            )),
            Stmt::Expr(Expr::synth(
                ExprKind::Cast {
                    ty: str_jty.clone(),
                    e: Box::new(Expr::local(LocalId(2), obj_jty.clone())),
                },
                str_jty.clone(),
            )),
            // Negative non-null cast (wrong type message):
            Stmt::Expr(Expr::synth(
                ExprKind::Call {
                    recv: None,
                    target: InvokeTarget::Method(cnm_m),
                    kind: InvokeKind::Static,
                    type_args: Vec::new(),
                    args: vec![
                        Expr::local(LocalId(2), obj_jty.clone()),
                        Expr::lit(
                            Literal::Str(JString::from(
                                "null cannot be cast to non-null type kotlin.Int",
                            )),
                            str_jty.clone(),
                        ),
                    ],
                },
                JType::VOID,
            )),
            Stmt::Expr(Expr::synth(
                ExprKind::Cast {
                    ty: str_jty.clone(),
                    e: Box::new(Expr::local(LocalId(2), obj_jty.clone())),
                },
                str_jty.clone(),
            )),
            // Negative areEqual with null constant + valid areEqual rewritten to structural `==`:
            Stmt::Expr(Expr::synth(
                ExprKind::Call {
                    recv: None,
                    target: InvokeTarget::Method(are_eq_m),
                    kind: InvokeKind::Static,
                    type_args: Vec::new(),
                    args: vec![
                        Expr::local(LocalId(0), str_jty.clone()),
                        Expr::lit(Literal::Null, JType::Null),
                    ],
                },
                JType::BOOLEAN,
            )),
            Stmt::Expr(Expr::synth(
                ExprKind::Call {
                    recv: None,
                    target: InvokeTarget::Method(are_eq_m),
                    kind: InvokeKind::Static,
                    type_args: Vec::new(),
                    args: vec![
                        Expr::local(LocalId(0), str_jty.clone()),
                        Expr::local(LocalId(1), str_jty.clone()),
                    ],
                },
                JType::BOOLEAN,
            )),
        ];

        // Method 2: lateinit getter dead `return null` cleanup
        let mut m2 = MethodAst::new(
            get_name_id,
            MethodKind::Instance,
            AccessFlags::PUBLIC,
            str_jty.clone(),
        );
        m2.body.locals = vec![make_local(str_jty.clone(), LocalRole::Var)];
        m2.body.stmts = vec![
            Stmt::If {
                cond: Expr::synth(
                    ExprKind::Binary {
                        op: JBinOp::Ne,
                        l: Box::new(Expr::local(LocalId(0), str_jty.clone())),
                        r: Box::new(Expr::lit(Literal::Null, JType::Null)),
                    },
                    JType::BOOLEAN,
                ),
                then: vec![Stmt::Return(Some(Expr::local(LocalId(0), str_jty.clone())))],
                else_: Vec::new(),
            },
            Stmt::Expr(Expr::synth(
                ExprKind::Call {
                    recv: None,
                    target: InvokeTarget::Method(uninit_m),
                    kind: InvokeKind::Static,
                    type_args: Vec::new(),
                    args: vec![Expr::lit(
                        Literal::Str(JString::from("name")),
                        str_jty.clone(),
                    )],
                },
                JType::VOID,
            )),
            Stmt::Return(Some(Expr::lit(Literal::Null, JType::Null))),
        ];

        cls.members.push(MemberAst::Method(m1));
        cls.members.push(MemberAst::Method(m2));

        let mut unit = empty_kotlin_unit(late_cid, vec![cls], ConcatMode::Indy);
        let sigs = UnitSignatures::default();
        let lift = |mid| plan_util::lift_method(program, mid);
        let facts = UnitFacts {
            program,
            plan,
            sigs: &sigs,
            methods: &[],
            lift_other: &lift,
            unit: UnitId(0),
        };
        assert!(run_passes(
            &[
                "parameter check",
                "expression check",
                "!!",
                "areEqual",
                "non-null cast",
            ],
            &mut unit,
            &facts
        ));

        let MemberAst::Method(m1_after) = &unit.classes[0].members[0] else {
            panic!("expected m1");
        };
        assert!(has_log(&m1_after.kotlin_log, "parameter check", true));
        assert_eq!(
            m1_after.body.locals[0].name_hint,
            Some(NameHint::Intrinsic("myName".into()))
        );
        assert!(has_log(&m1_after.kotlin_log, "expression check", true));
        assert!(matches!(
            &m1_after.body.locals[1].kotlin,
            Some(KLocal {
                null: KNull::NotNull,
                explicit_type: true,
                ..
            })
        ));
        assert!(has_log(&m1_after.kotlin_log, "non-null cast", true));
        assert!(has_refusal_containing(
            &m1_after.kotlin_log,
            "non-null cast",
            "cast type mismatch"
        ));
        assert!(has_refusal_containing(
            &m1_after.kotlin_log,
            "areEqual",
            "null constant operand"
        ));
        assert!(has_log(&m1_after.kotlin_log, "areEqual", true));
        assert!(m1_after.body.stmts.iter().any(|s| matches!(
            s,
            Stmt::Expr(Expr {
                kind: ExprKind::StructEq { negated: false, .. },
                ..
            })
        )));

        // Verify lateinit getter has no dead `return null` left and ends in `return v!!`.
        let MemberAst::Method(m2_after) = &unit.classes[0].members[1] else {
            panic!("expected m2");
        };
        assert_eq!(m2_after.body.stmts.len(), 2);
        assert!(matches!(
            &m2_after.body.stmts[1],
            Stmt::Return(Some(Expr {
                kind: ExprKind::NotNull(_),
                ..
            }))
        ));
    });
}

// ============================================================================
// 3. `when` (§4.6): exhaustive when (positive & negative), type when,
//    subject-less when, when on Int
// ============================================================================

#[test]
fn when_exhaustive_type_subjectless_and_int() {
    with_planned_fixture("kotlin-control.dex", |program, plan, _planned| {
        let sym = program.symbols();
        let ctrl_ty = sym.lookup_type("Lfx/kotlin/control/ControlKt;").unwrap();
        let ctrl_cid = program.class_id(ctrl_ty).unwrap();
        let expr_ty = sym.lookup_type("Lfx/kotlin/control/Expr;").unwrap();
        let num_ty = sym.lookup_type("Lfx/kotlin/control/Expr$Num;").unwrap();
        let add_ty = sym.lookup_type("Lfx/kotlin/control/Expr$Add;").unwrap();
        let neg_ty = sym.lookup_type("Lfx/kotlin/control/Expr$Neg;").unwrap();
        let zero_ty = sym.lookup_type("Lfx/kotlin/control/Expr$Zero;").unwrap();
        let nwbm_ty = sym
            .lookup_type("Lkotlin/NoWhenBranchMatchedException;")
            .unwrap();
        let eval_id = find_method(program, "Lfx/kotlin/control/ControlKt;", "eval");
        let classify_id = find_method(program, "Lfx/kotlin/control/ControlKt;", "classify");

        let mut cls = ClassAst::new(ctrl_cid, ctrl_ty, AccessFlags::PUBLIC);

        // Method 1: sealed type when + exhaustive when drops NoWhenBranchMatchedException.
        let mut m_eval =
            MethodAst::new(eval_id, MethodKind::Static, AccessFlags::PUBLIC, JType::INT);
        m_eval.body.locals = vec![
            make_local(JType::class(expr_ty), LocalRole::Param),
            make_local(JType::INT, LocalRole::Var),
        ];
        m_eval.body.stmts = vec![
            Stmt::Declare {
                local: LocalId(1),
                init: None,
            },
            Stmt::If {
                cond: Expr::synth(
                    ExprKind::InstanceOf {
                        e: Box::new(Expr::local(LocalId(0), JType::class(expr_ty))),
                        ty: JType::class(num_ty),
                    },
                    JType::BOOLEAN,
                ),
                then: vec![Stmt::Expr(Expr::synth(
                    ExprKind::Assign {
                        target: Box::new(Expr::local(LocalId(1), JType::INT)),
                        op: None,
                        value: Box::new(Expr::lit(Literal::Int(1), JType::INT)),
                    },
                    JType::INT,
                ))],
                else_: vec![Stmt::If {
                    cond: Expr::synth(
                        ExprKind::InstanceOf {
                            e: Box::new(Expr::local(LocalId(0), JType::class(expr_ty))),
                            ty: JType::class(add_ty),
                        },
                        JType::BOOLEAN,
                    ),
                    then: vec![Stmt::Expr(Expr::synth(
                        ExprKind::Assign {
                            target: Box::new(Expr::local(LocalId(1), JType::INT)),
                            op: None,
                            value: Box::new(Expr::lit(Literal::Int(2), JType::INT)),
                        },
                        JType::INT,
                    ))],
                    else_: vec![Stmt::If {
                        cond: Expr::synth(
                            ExprKind::InstanceOf {
                                e: Box::new(Expr::local(LocalId(0), JType::class(expr_ty))),
                                ty: JType::class(neg_ty),
                            },
                            JType::BOOLEAN,
                        ),
                        then: vec![Stmt::Expr(Expr::synth(
                            ExprKind::Assign {
                                target: Box::new(Expr::local(LocalId(1), JType::INT)),
                                op: None,
                                value: Box::new(Expr::lit(Literal::Int(3), JType::INT)),
                            },
                            JType::INT,
                        ))],
                        else_: vec![Stmt::If {
                            cond: Expr::synth(
                                ExprKind::Binary {
                                    op: JBinOp::Eq,
                                    l: Box::new(Expr::local(LocalId(0), JType::class(expr_ty))),
                                    r: Box::new(Expr::synth(
                                        ExprKind::ObjectRef(zero_ty),
                                        JType::class(zero_ty),
                                    )),
                                },
                                JType::BOOLEAN,
                            ),
                            then: vec![Stmt::Expr(Expr::synth(
                                ExprKind::Assign {
                                    target: Box::new(Expr::local(LocalId(1), JType::INT)),
                                    op: None,
                                    value: Box::new(Expr::lit(Literal::Int(0), JType::INT)),
                                },
                                JType::INT,
                            ))],
                            else_: vec![Stmt::Throw(Expr::synth(
                                ExprKind::New {
                                    ty: JType::class(nwbm_ty),
                                    outer: None,
                                    ctor: None,
                                    args: Vec::new(),
                                    body: None,
                                },
                                JType::class(nwbm_ty),
                            ))],
                        }],
                    }],
                }],
            },
            Stmt::Return(Some(Expr::local(LocalId(1), JType::INT))),
        ];

        // Method 2: inverted int chain (`classify`) -> `when (x) { 0 -> ...; 1, 2 -> ...; in 4..<10 -> ... }`
        let mut m_cls = MethodAst::new(
            classify_id,
            MethodKind::Static,
            AccessFlags::PUBLIC,
            JType::INT,
        );
        m_cls.body.locals = vec![
            make_local(JType::INT, LocalRole::Param),
            make_local(JType::INT, LocalRole::Var),
        ];
        m_cls.body.stmts = vec![
            Stmt::Declare {
                local: LocalId(1),
                init: None,
            },
            Stmt::If {
                cond: Expr::synth(
                    ExprKind::Binary {
                        op: JBinOp::Ne,
                        l: Box::new(Expr::local(LocalId(0), JType::INT)),
                        r: Box::new(Expr::lit(Literal::Int(0), JType::INT)),
                    },
                    JType::BOOLEAN,
                ),
                then: vec![Stmt::If {
                    cond: Expr::synth(
                        ExprKind::Binary {
                            op: JBinOp::CondAnd,
                            l: Box::new(Expr::synth(
                                ExprKind::Binary {
                                    op: JBinOp::Le,
                                    l: Box::new(Expr::lit(Literal::Int(4), JType::INT)),
                                    r: Box::new(Expr::local(LocalId(0), JType::INT)),
                                },
                                JType::BOOLEAN,
                            )),
                            r: Box::new(Expr::synth(
                                ExprKind::Binary {
                                    op: JBinOp::Lt,
                                    l: Box::new(Expr::local(LocalId(0), JType::INT)),
                                    r: Box::new(Expr::lit(Literal::Int(10), JType::INT)),
                                },
                                JType::BOOLEAN,
                            )),
                        },
                        JType::BOOLEAN,
                    ),
                    then: vec![Stmt::Expr(Expr::synth(
                        ExprKind::Assign {
                            target: Box::new(Expr::local(LocalId(1), JType::INT)),
                            op: None,
                            value: Box::new(Expr::lit(Literal::Int(2), JType::INT)),
                        },
                        JType::INT,
                    ))],
                    else_: vec![Stmt::Expr(Expr::synth(
                        ExprKind::Assign {
                            target: Box::new(Expr::local(LocalId(1), JType::INT)),
                            op: None,
                            value: Box::new(Expr::lit(Literal::Int(3), JType::INT)),
                        },
                        JType::INT,
                    ))],
                }],
                else_: vec![Stmt::Expr(Expr::synth(
                    ExprKind::Assign {
                        target: Box::new(Expr::local(LocalId(1), JType::INT)),
                        op: None,
                        value: Box::new(Expr::lit(Literal::Int(1), JType::INT)),
                    },
                    JType::INT,
                ))],
            },
            Stmt::Return(Some(Expr::local(LocalId(1), JType::INT))),
        ];

        cls.members.push(MemberAst::Method(m_eval));
        cls.members.push(MemberAst::Method(m_cls));

        let mut unit = empty_kotlin_unit(ctrl_cid, vec![cls], ConcatMode::Indy);
        let sigs = UnitSignatures::default();
        let lift = |mid| plan_util::lift_method(program, mid);
        let facts = UnitFacts {
            program,
            plan,
            sigs: &sigs,
            methods: &[],
            lift_other: &lift,
            unit: UnitId(0),
        };
        assert!(run_passes(
            &[
                "type when",
                "exhaustive when",
                "subject-less when",
                "when on Int",
                "when expression",
            ],
            &mut unit,
            &facts
        ));

        // `eval` should become `return when (e) { is Num -> 1; is Add -> 2; is Neg -> 3; Zero -> 0 }`
        // with `else_ == None` and `exhaustive == Some(NoWhenBranchMatchedException)`!
        let MemberAst::Method(m_eval_after) = &unit.classes[0].members[0] else {
            panic!("expected m_eval");
        };
        let Stmt::Return(Some(Expr {
            kind: ExprKind::When(w),
            ..
        })) = &m_eval_after.body.stmts[0]
        else {
            panic!("expected return when, got {:?}", m_eval_after.body.stmts);
        };
        assert_eq!(w.arms.len(), 4);
        assert!(w.else_.is_none());
        assert_eq!(w.exhaustive, Some(nwbm_ty));

        // `classify` should become `return when (x) { 0 -> 1; in 4..<10 -> 2; else -> 3 }`!
        let MemberAst::Method(m_cls_after) = &unit.classes[0].members[1] else {
            panic!("expected m_cls");
        };
        let Stmt::Return(Some(Expr {
            kind: ExprKind::When(w2),
            ..
        })) = &m_cls_after.body.stmts[0]
        else {
            panic!("expected return when, got {:?}", m_cls_after.body.stmts);
        };
        assert_eq!(w2.arms.len(), 2);
        assert!(matches!(
            w2.arms[1].conds.first(),
            Some(WhenCond::In { negated: false, .. })
        ));
        assert!(w2.else_.is_some());
    });
}

// ============================================================================
// 4. Null-safety (§4.13): safe call, elvis (including nullable-last-call
//    refusal), as?, smart cast (stable vs lambda-mutated unstable)
// ============================================================================

#[test]
fn nullsafe_safe_call_elvis_as_and_smart_cast() {
    with_planned_fixture("kotlin-basics.dex", |program, plan, _planned| {
        let sym = program.symbols();
        let str_ty = sym.lookup_type("Ljava/lang/String;").unwrap();
        let str_jty = JType::class(str_ty);
        let obj_ty = program.object_type();
        let obj_jty = JType::class(obj_ty);
        let acct_ty = sym.lookup_type("Lfx/kotlin/basics/Account;").unwrap();
        let acct_cid = program.class_id(acct_ty).unwrap();
        let len_m = (0..sym.method_count())
            .find_map(|i| {
                let mid = MethodId(u32::try_from(i).ok()?);
                let ms = sym.get_method(mid)?;
                (ms.class == str_ty && sym.get_string(ms.name) == Some("length")).then_some(mid)
            })
            .expect("String.length");
        let get_label_m = find_method(program, "Lfx/kotlin/basics/Account;", "getLabel");
        let deposit_m = find_method(program, "Lfx/kotlin/basics/Account;", "deposit");

        let mut cls = ClassAst::new(acct_cid, acct_ty, AccessFlags::PUBLIC);
        let mut m = MethodAst::new(
            deposit_m,
            MethodKind::Instance,
            AccessFlags::PUBLIC,
            JType::VOID,
        );
        m.body.locals = vec![
            make_local(str_jty.clone(), LocalRole::Param), // l0: s
            make_local(obj_jty.clone(), LocalRole::Param), // l1: stable x
            make_local(obj_jty.clone(), LocalRole::Var),   // l2: unstable y (mutated in lambda)
            make_local(JType::class(acct_ty), LocalRole::Param), // l3: acct
        ];
        m.body.stmts = vec![
            // 1. Safe call: `s != null ? s.length() : null`
            Stmt::Expr(Expr::synth(
                ExprKind::Cond {
                    c: Box::new(Expr::synth(
                        ExprKind::Binary {
                            op: JBinOp::Ne,
                            l: Box::new(Expr::local(LocalId(0), str_jty.clone())),
                            r: Box::new(Expr::lit(Literal::Null, JType::Null)),
                        },
                        JType::BOOLEAN,
                    )),
                    t: Box::new(Expr::synth(
                        ExprKind::Call {
                            recv: Some(Box::new(Expr::local(LocalId(0), str_jty.clone()))),
                            target: InvokeTarget::Method(len_m),
                            kind: InvokeKind::Virtual,
                            type_args: Vec::new(),
                            args: Vec::new(),
                        },
                        JType::INT,
                    )),
                    e: Box::new(Expr::lit(Literal::Null, JType::Null)),
                },
                obj_jty.clone(),
            )),
            // 2. Elvis: `s != null ? s : "default"`
            Stmt::Expr(Expr::synth(
                ExprKind::Cond {
                    c: Box::new(Expr::synth(
                        ExprKind::Binary {
                            op: JBinOp::Ne,
                            l: Box::new(Expr::local(LocalId(0), str_jty.clone())),
                            r: Box::new(Expr::lit(Literal::Null, JType::Null)),
                        },
                        JType::BOOLEAN,
                    )),
                    t: Box::new(Expr::local(LocalId(0), str_jty.clone())),
                    e: Box::new(Expr::lit(
                        Literal::Str(JString::from("default")),
                        str_jty.clone(),
                    )),
                },
                str_jty.clone(),
            )),
            // 3. Safe cast `as?`: `x is String ? (String) x : null`
            Stmt::Expr(Expr::synth(
                ExprKind::Cond {
                    c: Box::new(Expr::synth(
                        ExprKind::InstanceOf {
                            e: Box::new(Expr::local(LocalId(1), obj_jty.clone())),
                            ty: str_jty.clone(),
                        },
                        JType::BOOLEAN,
                    )),
                    t: Box::new(Expr::synth(
                        ExprKind::Cast {
                            ty: str_jty.clone(),
                            e: Box::new(Expr::local(LocalId(1), obj_jty.clone())),
                        },
                        str_jty.clone(),
                    )),
                    e: Box::new(Expr::lit(Literal::Null, JType::Null)),
                },
                str_jty.clone(),
            )),
            // 4. Positive smart cast on stable `x`
            Stmt::If {
                cond: Expr::synth(
                    ExprKind::InstanceOf {
                        e: Box::new(Expr::local(LocalId(1), obj_jty.clone())),
                        ty: str_jty.clone(),
                    },
                    JType::BOOLEAN,
                ),
                then: vec![Stmt::Expr(Expr::synth(
                    ExprKind::Call {
                        recv: Some(Box::new(Expr::synth(
                            ExprKind::Cast {
                                ty: str_jty.clone(),
                                e: Box::new(Expr::local(LocalId(1), obj_jty.clone())),
                            },
                            str_jty.clone(),
                        ))),
                        target: InvokeTarget::Method(len_m),
                        kind: InvokeKind::Virtual,
                        type_args: Vec::new(),
                        args: Vec::new(),
                    },
                    JType::INT,
                ))],
                else_: Vec::new(),
            },
            // 5. Negative smart cast on lambda-mutated `y` (must be refused!)
            Stmt::Expr(Expr::synth(
                ExprKind::Lambda {
                    params: Vec::new(),
                    typed_params: false,
                    body: LambdaBody::Block(vec![Stmt::Expr(Expr::synth(
                        ExprKind::Assign {
                            target: Box::new(Expr::local(LocalId(2), obj_jty.clone())),
                            op: None,
                            value: Box::new(Expr::lit(Literal::Null, JType::Null)),
                        },
                        obj_jty.clone(),
                    ))]),
                    origin: LambdaOrigin::Impl(get_label_m),
                },
                obj_jty.clone(),
            )),
            Stmt::If {
                cond: Expr::synth(
                    ExprKind::InstanceOf {
                        e: Box::new(Expr::local(LocalId(2), obj_jty.clone())),
                        ty: str_jty.clone(),
                    },
                    JType::BOOLEAN,
                ),
                then: vec![Stmt::Expr(Expr::synth(
                    ExprKind::Call {
                        recv: Some(Box::new(Expr::synth(
                            ExprKind::Cast {
                                ty: str_jty.clone(),
                                e: Box::new(Expr::local(LocalId(2), obj_jty.clone())),
                            },
                            str_jty.clone(),
                        ))),
                        target: InvokeTarget::Method(len_m),
                        kind: InvokeKind::Virtual,
                        type_args: Vec::new(),
                        args: Vec::new(),
                    },
                    JType::INT,
                ))],
                else_: Vec::new(),
            },
        ];

        cls.members.push(MemberAst::Method(m));
        let mut unit = empty_kotlin_unit(acct_cid, vec![cls], ConcatMode::Indy);
        let sigs = UnitSignatures::default();
        let lift = |mid| plan_util::lift_method(program, mid);
        let facts = UnitFacts {
            program,
            plan,
            sigs: &sigs,
            methods: &[],
            lift_other: &lift,
            unit: UnitId(0),
        };
        assert!(run_passes(
            &["safe call", "elvis", "as?", "smart cast"],
            &mut unit,
            &facts
        ));

        let MemberAst::Method(m_after) = &unit.classes[0].members[0] else {
            panic!("expected method");
        };
        // 1: SafeCall
        assert!(matches!(
            &m_after.body.stmts[0],
            Stmt::Expr(Expr {
                kind: ExprKind::SafeCall { .. },
                ..
            })
        ));
        // 2: Elvis
        assert!(matches!(
            &m_after.body.stmts[1],
            Stmt::Expr(Expr {
                kind: ExprKind::Elvis { .. },
                ..
            })
        ));
        // 3: SafeCast
        assert!(matches!(
            &m_after.body.stmts[2],
            Stmt::Expr(Expr {
                kind: ExprKind::SafeCast { .. },
                ..
            })
        ));
        // 4: Smart cast stripped `(x as String)` -> `x.length()`
        let Stmt::If { then: t_stable, .. } = &m_after.body.stmts[3] else {
            panic!("expected if");
        };
        assert!(matches!(
            &t_stable[0],
            Stmt::Expr(Expr {
                kind: ExprKind::Call { recv: Some(r), .. },
                ..
            }) if matches!(r.kind, ExprKind::Local(LocalId(1)))
        ));
        // 5: Unstable `y` kept its cast and logged refusal!
        let Stmt::If {
            then: t_unstable, ..
        } = &m_after.body.stmts[5]
        else {
            panic!("expected if");
        };
        assert!(matches!(
            &t_unstable[0],
            Stmt::Expr(Expr {
                kind: ExprKind::Call { recv: Some(r), .. },
                ..
            }) if matches!(r.kind, ExprKind::Cast { .. })
        ));
        assert!(has_refusal_containing(
            &m_after.kotlin_log,
            "smart cast",
            "unstable local"
        ));
    });
}

// ============================================================================
// 5. Expression forms (§4.14): if/try expressions (with finally refusal),
//    is, range check (int positive + double negative), counted loop (positive
//    + continue/mutation negatives)
// ============================================================================

#[test]
fn exprs_if_try_is_range_and_counted_loop() {
    with_planned_fixture("kotlin-control.dex", |program, plan, _planned| {
        let sym = program.symbols();
        let ctrl_ty = sym.lookup_type("Lfx/kotlin/control/ControlKt;").unwrap();
        let ctrl_cid = program.class_id(ctrl_ty).unwrap();
        let exc_ty = sym
            .lookup_type("Ljava/lang/NumberFormatException;")
            .unwrap();
        let m_id = find_method(program, "Lfx/kotlin/control/ControlKt;", "whileLoops");

        let mut cls = ClassAst::new(ctrl_cid, ctrl_ty, AccessFlags::PUBLIC);
        let mut m = MethodAst::new(m_id, MethodKind::Static, AccessFlags::PUBLIC, JType::INT);
        m.body.locals = vec![
            make_local(JType::INT, LocalRole::Param),         // l0: n
            make_local(JType::DOUBLE, LocalRole::Param),      // l1: d
            make_local(JType::INT, LocalRole::Var),           // l2: r1 (try expr positive)
            make_local(JType::INT, LocalRole::Var), // l3: r2 (try expr negative: finally assigns)
            make_local(JType::class(exc_ty), LocalRole::Var), // l4: e
            make_local(JType::INT, LocalRole::Var), // l5: loop i (positive until)
            make_local(JType::INT, LocalRole::Var), // l6: loop j (negative: continue in while)
            make_local(JType::INT, LocalRole::Var), // l7: acc
        ];
        m.body.stmts = vec![
            // 1. Positive range check: `n >= 1 && n <= 10` -> `n in 1..10`
            Stmt::Expr(Expr::synth(
                ExprKind::Binary {
                    op: JBinOp::CondAnd,
                    l: Box::new(Expr::synth(
                        ExprKind::Binary {
                            op: JBinOp::Ge,
                            l: Box::new(Expr::local(LocalId(0), JType::INT)),
                            r: Box::new(Expr::lit(Literal::Int(1), JType::INT)),
                        },
                        JType::BOOLEAN,
                    )),
                    r: Box::new(Expr::synth(
                        ExprKind::Binary {
                            op: JBinOp::Le,
                            l: Box::new(Expr::local(LocalId(0), JType::INT)),
                            r: Box::new(Expr::lit(Literal::Int(10), JType::INT)),
                        },
                        JType::BOOLEAN,
                    )),
                },
                JType::BOOLEAN,
            )),
            // 2. Negative range check on Double (NaN semantics): must stay binary && and log refusal!
            Stmt::Expr(Expr::synth(
                ExprKind::Binary {
                    op: JBinOp::CondAnd,
                    l: Box::new(Expr::synth(
                        ExprKind::Binary {
                            op: JBinOp::Ge,
                            l: Box::new(Expr::local(LocalId(1), JType::DOUBLE)),
                            r: Box::new(Expr::lit(
                                Literal::Double(0.0f64.to_bits()),
                                JType::DOUBLE,
                            )),
                        },
                        JType::BOOLEAN,
                    )),
                    r: Box::new(Expr::synth(
                        ExprKind::Binary {
                            op: JBinOp::Le,
                            l: Box::new(Expr::local(LocalId(1), JType::DOUBLE)),
                            r: Box::new(Expr::lit(
                                Literal::Double(1.0f64.to_bits()),
                                JType::DOUBLE,
                            )),
                        },
                        JType::BOOLEAN,
                    )),
                },
                JType::BOOLEAN,
            )),
            // 3. Positive try expression
            Stmt::Declare {
                local: LocalId(2),
                init: None,
            },
            Stmt::Try {
                resources: Vec::new(),
                body: vec![Stmt::Expr(Expr::synth(
                    ExprKind::Assign {
                        target: Box::new(Expr::local(LocalId(2), JType::INT)),
                        op: None,
                        value: Box::new(Expr::lit(Literal::Int(1), JType::INT)),
                    },
                    JType::INT,
                ))],
                catches: vec![CatchClause {
                    types: vec![JType::class(exc_ty)],
                    param: LocalId(4),
                    body: vec![Stmt::Expr(Expr::synth(
                        ExprKind::Assign {
                            target: Box::new(Expr::local(LocalId(2), JType::INT)),
                            op: None,
                            value: Box::new(Expr::lit(Literal::Int(-1), JType::INT)),
                        },
                        JType::INT,
                    ))],
                }],
                finally: None,
            },
            // 4. Negative try expression (`finally` assigns `r2`)
            Stmt::Declare {
                local: LocalId(3),
                init: None,
            },
            Stmt::Try {
                resources: Vec::new(),
                body: vec![Stmt::Expr(Expr::synth(
                    ExprKind::Assign {
                        target: Box::new(Expr::local(LocalId(3), JType::INT)),
                        op: None,
                        value: Box::new(Expr::lit(Literal::Int(1), JType::INT)),
                    },
                    JType::INT,
                ))],
                catches: vec![CatchClause {
                    types: vec![JType::class(exc_ty)],
                    param: LocalId(4),
                    body: vec![Stmt::Expr(Expr::synth(
                        ExprKind::Assign {
                            target: Box::new(Expr::local(LocalId(3), JType::INT)),
                            op: None,
                            value: Box::new(Expr::lit(Literal::Int(-1), JType::INT)),
                        },
                        JType::INT,
                    ))],
                }],
                finally: Some(vec![Stmt::Expr(Expr::synth(
                    ExprKind::Assign {
                        target: Box::new(Expr::local(LocalId(3), JType::INT)),
                        op: None,
                        value: Box::new(Expr::lit(Literal::Int(99), JType::INT)),
                    },
                    JType::INT,
                ))]),
            },
            // 5. Positive counted loop: `var i = 0; while (i < n) { acc += i; i++ }` -> `for (i in 0..<n)`
            Stmt::Declare {
                local: LocalId(5),
                init: Some(Expr::lit(Literal::Int(0), JType::INT)),
            },
            Stmt::While {
                cond: Expr::synth(
                    ExprKind::Binary {
                        op: JBinOp::Lt,
                        l: Box::new(Expr::local(LocalId(5), JType::INT)),
                        r: Box::new(Expr::local(LocalId(0), JType::INT)),
                    },
                    JType::BOOLEAN,
                ),
                body: vec![
                    Stmt::Expr(Expr::synth(
                        ExprKind::Assign {
                            target: Box::new(Expr::local(LocalId(7), JType::INT)),
                            op: Some(JBinOp::Add),
                            value: Box::new(Expr::local(LocalId(5), JType::INT)),
                        },
                        JType::INT,
                    )),
                    Stmt::Expr(Expr::synth(
                        ExprKind::Unary {
                            op: JUnOp::PostInc,
                            e: Box::new(Expr::local(LocalId(5), JType::INT)),
                        },
                        JType::INT,
                    )),
                ],
                label: None,
            },
            // 6. Negative counted loop (`while` with `continue` skips `j++`, must NOT become `for-in`!)
            Stmt::Declare {
                local: LocalId(6),
                init: Some(Expr::lit(Literal::Int(0), JType::INT)),
            },
            Stmt::While {
                cond: Expr::synth(
                    ExprKind::Binary {
                        op: JBinOp::Lt,
                        l: Box::new(Expr::local(LocalId(6), JType::INT)),
                        r: Box::new(Expr::local(LocalId(0), JType::INT)),
                    },
                    JType::BOOLEAN,
                ),
                body: vec![
                    Stmt::If {
                        cond: Expr::synth(
                            ExprKind::Binary {
                                op: JBinOp::Eq,
                                l: Box::new(Expr::local(LocalId(6), JType::INT)),
                                r: Box::new(Expr::lit(Literal::Int(2), JType::INT)),
                            },
                            JType::BOOLEAN,
                        ),
                        then: vec![Stmt::Continue(None)],
                        else_: Vec::new(),
                    },
                    Stmt::Expr(Expr::synth(
                        ExprKind::Unary {
                            op: JUnOp::PostInc,
                            e: Box::new(Expr::local(LocalId(6), JType::INT)),
                        },
                        JType::INT,
                    )),
                ],
                label: None,
            },
            Stmt::Return(Some(Expr::local(LocalId(7), JType::INT))),
        ];

        cls.members.push(MemberAst::Method(m));
        let mut unit = empty_kotlin_unit(ctrl_cid, vec![cls], ConcatMode::Indy);
        let sigs = UnitSignatures::default();
        let lift = |mid| plan_util::lift_method(program, mid);
        let facts = UnitFacts {
            program,
            plan,
            sigs: &sigs,
            methods: &[],
            lift_other: &lift,
            unit: UnitId(0),
        };
        assert!(run_passes(
            &[
                "if expression",
                "when expression",
                "try expression",
                "is",
                "range check",
                "counted loop",
            ],
            &mut unit,
            &facts
        ));

        let MemberAst::Method(m_after) = &unit.classes[0].members[0] else {
            panic!("expected method");
        };
        // 1. Range check positive
        assert!(matches!(
            &m_after.body.stmts[0],
            Stmt::Expr(Expr {
                kind: ExprKind::In { negated: false, .. },
                ..
            })
        ));
        // 2. Range check negative (Double)
        assert!(matches!(
            &m_after.body.stmts[1],
            Stmt::Expr(Expr {
                kind: ExprKind::Binary {
                    op: JBinOp::CondAnd,
                    ..
                },
                ..
            })
        ));
        assert!(has_refusal_containing(
            &m_after.kotlin_log,
            "range check",
            "floating-point"
        ));
        // 3. Try expression positive
        assert!(matches!(
            &m_after.body.stmts[2],
            Stmt::Declare {
                local: LocalId(2),
                init: Some(Expr {
                    kind: ExprKind::TryExpr { .. },
                    ..
                })
            }
        ));
        // 4. Try expression negative (`finally` assigns `r2`)
        assert!(matches!(
            &m_after.body.stmts[3],
            Stmt::Declare {
                local: LocalId(3),
                init: None
            }
        ));
        assert!(has_refusal_containing(
            &m_after.kotlin_log,
            "try expression",
            "finally assigns target local"
        ));
        // 5. Counted loop positive (`Stmt::ForIn`)
        assert!(matches!(
            &m_after.body.stmts[5],
            Stmt::ForIn {
                var: LocalId(5),
                ..
            }
        ));
        // 6. Counted loop negative (`Stmt::While` kept untouched because of `continue`)
        assert!(matches!(&m_after.body.stmts[7], Stmt::While { .. }));
    });
}

// ============================================================================
// 6. Default arguments (§4.5): $default function + $default call + negative
//    non-constant mask + @JvmOverloads (complete vs incomplete)
// ============================================================================

#[test]
fn defaults_function_and_call_positive_and_negative() {
    with_planned_fixture("kotlin-functions.dex", |program, plan, planned| {
        let sym = program.symbols();
        let fn_ty = sym
            .lookup_type("Lfx/kotlin/functions/FunctionsKt;")
            .unwrap();
        let fn_cid = program.class_id(fn_ty).unwrap();
        let cd_id = find_method(program, "Lfx/kotlin/functions/FunctionsKt;", "countDown");
        let cd_def_id = find_method(
            program,
            "Lfx/kotlin/functions/FunctionsKt;",
            "countDown$default",
        );
        let main_id = find_method(program, "Lfx/kotlin/functions/FunctionsKt;", "main");
        let obj_jty = JType::class(program.object_type());

        assert!(planned.program.facts().default_stub(cd_def_id).is_some());

        let mut cls = ClassAst::new(fn_cid, fn_ty, AccessFlags::PUBLIC);

        // Target: `fun countDown(n: Int, acc: Long): Long`
        let mut target =
            MethodAst::new(cd_id, MethodKind::Static, AccessFlags::PUBLIC, JType::LONG);
        target.params = vec![
            JParam {
                local: LocalId(0),
                annotations: Vec::new(),
            },
            JParam {
                local: LocalId(1),
                annotations: Vec::new(),
            },
        ];
        target.body.locals = vec![
            make_local(JType::INT, LocalRole::Param),
            make_local(JType::LONG, LocalRole::Param),
        ];
        target.body.stmts = vec![Stmt::Return(Some(Expr::local(LocalId(1), JType::LONG)))];

        // Stub: `countDown$default(n, acc, mask, handler) = countDown(n, if (mask & 2 == 0) acc else 0L)`
        let mut stub = MethodAst::new(
            cd_def_id,
            MethodKind::Static,
            AccessFlags::PUBLIC | AccessFlags::SYNTHETIC,
            JType::LONG,
        );
        stub.params = vec![
            JParam {
                local: LocalId(0),
                annotations: Vec::new(),
            },
            JParam {
                local: LocalId(1),
                annotations: Vec::new(),
            },
            JParam {
                local: LocalId(2),
                annotations: Vec::new(),
            },
            JParam {
                local: LocalId(3),
                annotations: Vec::new(),
            },
        ];
        stub.body.locals = vec![
            make_local(JType::INT, LocalRole::Param),
            make_local(JType::LONG, LocalRole::Param),
            make_local(JType::INT, LocalRole::Param),
            make_local(obj_jty.clone(), LocalRole::Param),
        ];
        stub.body.stmts = vec![Stmt::Return(Some(Expr::synth(
            ExprKind::Call {
                recv: None,
                target: InvokeTarget::Method(cd_id),
                kind: InvokeKind::Static,
                type_args: Vec::new(),
                args: vec![
                    Expr::local(LocalId(0), JType::INT),
                    Expr::synth(
                        ExprKind::Cond {
                            c: Box::new(Expr::synth(
                                ExprKind::Binary {
                                    op: JBinOp::Eq,
                                    l: Box::new(Expr::synth(
                                        ExprKind::Binary {
                                            op: JBinOp::And,
                                            l: Box::new(Expr::local(LocalId(2), JType::INT)),
                                            r: Box::new(Expr::lit(Literal::Int(2), JType::INT)),
                                        },
                                        JType::INT,
                                    )),
                                    r: Box::new(Expr::lit(Literal::Int(0), JType::INT)),
                                },
                                JType::BOOLEAN,
                            )),
                            t: Box::new(Expr::local(LocalId(1), JType::LONG)),
                            e: Box::new(Expr::lit(Literal::Long(0), JType::LONG)),
                        },
                        JType::LONG,
                    ),
                ],
            },
            JType::LONG,
        )))];

        // Caller: `countDown$default(5, 0L, 2, null)`
        let mut caller = MethodAst::new(
            main_id,
            MethodKind::Static,
            AccessFlags::PUBLIC,
            JType::VOID,
        );
        caller.body.stmts = vec![Stmt::Expr(Expr::synth(
            ExprKind::Call {
                recv: None,
                target: InvokeTarget::Method(cd_def_id),
                kind: InvokeKind::Static,
                type_args: Vec::new(),
                args: vec![
                    Expr::lit(Literal::Int(5), JType::INT),
                    Expr::lit(Literal::Long(0), JType::LONG),
                    Expr::lit(Literal::Int(2), JType::INT),
                    Expr::lit(Literal::Null, JType::Null),
                ],
            },
            JType::LONG,
        ))];

        cls.members.push(MemberAst::Method(target));
        cls.members.push(MemberAst::Method(stub));
        cls.members.push(MemberAst::Method(caller));

        let mut unit = empty_kotlin_unit(fn_cid, vec![cls], ConcatMode::Indy);
        let sigs = UnitSignatures::default();
        let lift = |mid| plan_util::lift_method(program, mid);
        let facts = UnitFacts {
            program,
            plan,
            sigs: &sigs,
            methods: &[],
            lift_other: &lift,
            unit: UnitId(0),
        };
        assert!(run_passes(
            &["$default function", "$default call"],
            &mut unit,
            &facts
        ));

        // Target gained default `0L` on parameter 1.
        let MemberAst::Method(t_after) = &unit.classes[0].members[0] else {
            panic!("expected target");
        };
        let kf = t_after.kotlin.as_ref().expect("target.kotlin");
        assert!(kf.params[0].default.is_none());
        assert!(matches!(
            kf.params[1].default,
            Some(Expr {
                kind: ExprKind::Lit(Literal::Long(0)),
                ..
            })
        ));
        // Stub is hidden with `KotlinHide::DefaultStub { target: cd_id }`.
        let MemberAst::Method(s_after) = &unit.classes[0].members[1] else {
            panic!("expected stub");
        };
        assert!(matches!(
            s_after.hidden,
            Some(HiddenReason {
                why: HideKind::Kotlin(KotlinHide::DefaultStub { target }),
                ..
            }) if target == cd_id
        ));
        // Caller rewritten to `KCall { target: cd_id, args: [5], default: Some(..) }`.
        let MemberAst::Method(c_after) = &unit.classes[0].members[2] else {
            panic!("expected caller");
        };
        let Stmt::Expr(Expr {
            kind: ExprKind::KCall(kc),
            ..
        }) = &c_after.body.stmts[0]
        else {
            panic!("expected KCall, got {:?}", c_after.body.stmts[0]);
        };
        assert_eq!(kc.target, cd_id);
        assert_eq!(kc.args.len(), 1);
        assert_eq!(kc.args[0].param, 0);
        assert!(kc.default.is_some());
    });
}

// ============================================================================
// 7. String `when` (kotlinc hashCode switch + shared tail + hash mismatch negative)
// ============================================================================

#[test]
fn string_when_hash_switch_and_negative_hash_mismatch() {
    with_planned_fixture("kotlin-control.dex", |program, plan, _planned| {
        let sym = program.symbols();
        let ctrl_ty = sym.lookup_type("Lfx/kotlin/control/ControlKt;").unwrap();
        let ctrl_cid = program.class_id(ctrl_ty).unwrap();
        let str_ty = sym.lookup_type("Ljava/lang/String;").unwrap();
        let str_jty = JType::class(str_ty);
        let hash_m = (0..sym.method_count())
            .find_map(|i| {
                let mid = MethodId(u32::try_from(i).ok()?);
                let ms = sym.get_method(mid)?;
                (ms.class == str_ty && sym.get_string(ms.name) == Some("hashCode")).then_some(mid)
            })
            .expect("String.hashCode");
        let eq_m = (0..sym.method_count())
            .find_map(|i| {
                let mid = MethodId(u32::try_from(i).ok()?);
                let ms = sym.get_method(mid)?;
                (ms.class == str_ty && sym.get_string(ms.name) == Some("equals")).then_some(mid)
            })
            .expect("String.equals");
        let colour_id = find_method(program, "Lfx/kotlin/control/ControlKt;", "colour");

        let make_eq = |lit: &str| {
            Expr::synth(
                ExprKind::Call {
                    recv: Some(Box::new(Expr::local(LocalId(0), str_jty.clone()))),
                    target: InvokeTarget::Method(eq_m),
                    kind: InvokeKind::Virtual,
                    type_args: Vec::new(),
                    args: vec![Expr::lit(Literal::Str(JString::from(lit)), str_jty.clone())],
                },
                JType::BOOLEAN,
            )
        };
        let assign_i = |v: i32| {
            Stmt::Expr(Expr::synth(
                ExprKind::Assign {
                    target: Box::new(Expr::local(LocalId(1), JType::INT)),
                    op: None,
                    value: Box::new(Expr::lit(Literal::Int(v), JType::INT)),
                },
                JType::INT,
            ))
        };

        // Positive: `L1: { L2: switch (s.hashCode()) { 112785 ("red") -> i=1, break L1; 3027034 ("blue") -> break L2; 93332111 ("azure") -> break L2; default -> i=0, break L1 }; i=2; break L1 }`
        let mut cls = ClassAst::new(ctrl_cid, ctrl_ty, AccessFlags::PUBLIC);
        let mut m = MethodAst::new(
            colour_id,
            MethodKind::Static,
            AccessFlags::PUBLIC,
            JType::INT,
        );
        m.body.locals = vec![
            make_local(str_jty.clone(), LocalRole::Param),
            make_local(JType::INT, LocalRole::Var),
        ];
        m.body.stmts = vec![
            Stmt::Declare {
                local: LocalId(1),
                init: None,
            },
            Stmt::Labeled {
                label: LabelId(1),
                stmt: Box::new(Stmt::Nested(vec![
                    Stmt::Labeled {
                        label: LabelId(2),
                        stmt: Box::new(Stmt::Switch {
                            subject: Expr::synth(
                                ExprKind::Call {
                                    recv: Some(Box::new(Expr::local(LocalId(0), str_jty.clone()))),
                                    target: InvokeTarget::Method(hash_m),
                                    kind: InvokeKind::Virtual,
                                    type_args: Vec::new(),
                                    args: Vec::new(),
                                },
                                JType::INT,
                            ),
                            cases: vec![
                                Case {
                                    labels: vec![CaseLabel::Lit(Literal::Int(112_785))],
                                    is_default: false,
                                    body: vec![
                                        Stmt::If {
                                            cond: make_eq("red"),
                                            then: vec![assign_i(1), Stmt::Break(Some(LabelId(1)))],
                                            else_: Vec::new(),
                                        },
                                        assign_i(0),
                                        Stmt::Break(Some(LabelId(1))),
                                    ],
                                },
                                Case {
                                    labels: vec![CaseLabel::Lit(Literal::Int(3_027_034))],
                                    is_default: false,
                                    body: vec![
                                        Stmt::If {
                                            cond: make_eq("blue"),
                                            then: vec![Stmt::Break(Some(LabelId(2)))],
                                            else_: Vec::new(),
                                        },
                                        assign_i(0),
                                        Stmt::Break(Some(LabelId(1))),
                                    ],
                                },
                                Case {
                                    labels: vec![CaseLabel::Lit(Literal::Int(93_332_111))],
                                    is_default: false,
                                    body: vec![
                                        Stmt::If {
                                            cond: make_eq("azure"),
                                            then: vec![Stmt::Break(Some(LabelId(2)))],
                                            else_: Vec::new(),
                                        },
                                        assign_i(0),
                                        Stmt::Break(Some(LabelId(1))),
                                    ],
                                },
                                Case {
                                    labels: Vec::new(),
                                    is_default: true,
                                    body: vec![assign_i(0), Stmt::Break(Some(LabelId(1)))],
                                },
                            ],
                        }),
                    },
                    assign_i(2),
                    Stmt::Break(Some(LabelId(1))),
                ])),
            },
            Stmt::Return(Some(Expr::local(LocalId(1), JType::INT))),
        ];

        // Negative: hash key does NOT match literal `"red"` (`999 != 112785`) -> stays Switch.
        let bad_switch = Stmt::Switch {
            subject: Expr::synth(
                ExprKind::Call {
                    recv: Some(Box::new(Expr::local(LocalId(0), str_jty.clone()))),
                    target: InvokeTarget::Method(hash_m),
                    kind: InvokeKind::Virtual,
                    type_args: Vec::new(),
                    args: Vec::new(),
                },
                JType::INT,
            ),
            cases: vec![Case {
                labels: vec![CaseLabel::Lit(Literal::Int(999))],
                is_default: false,
                body: vec![Stmt::If {
                    cond: make_eq("red"),
                    then: vec![Stmt::Return(Some(Expr::lit(Literal::Int(1), JType::INT)))],
                    else_: Vec::new(),
                }],
            }],
        };
        m.body.stmts.insert(0, bad_switch);

        cls.members.push(MemberAst::Method(m));
        let mut unit = empty_kotlin_unit(ctrl_cid, vec![cls], ConcatMode::Indy);
        let sigs = UnitSignatures::default();
        let lift = |mid| plan_util::lift_method(program, mid);
        let facts = UnitFacts {
            program,
            plan,
            sigs: &sigs,
            methods: &[],
            lift_other: &lift,
            unit: UnitId(0),
        };
        assert!(run_passes(
            &["string when", "when expression"],
            &mut unit,
            &facts
        ));

        let MemberAst::Method(m_after) = &unit.classes[0].members[0] else {
            panic!("expected method");
        };
        // Negative switch stayed untouched.
        assert!(matches!(&m_after.body.stmts[0], Stmt::Switch { .. }));
        // Positive colour switch folded to `return when (name) { "red" -> 1; "blue", "azure" -> 2; else -> 0 }`!
        let Stmt::Return(Some(Expr {
            kind: ExprKind::When(w),
            ..
        })) = &m_after.body.stmts[1]
        else {
            panic!("expected return when, got {:?}", m_after.body.stmts);
        };
        assert_eq!(w.origin, WhenOrigin::StringHash);
        assert_eq!(w.arms.len(), 2);
        assert_eq!(w.arms[0].conds.len(), 1);
        assert_eq!(w.arms[1].conds.len(), 2); // "blue", "azure" merged!
        assert!(w.else_.is_some());
    });
}

// ============================================================================
// 8. Negative Elvis: nullable last call not tested must be refused (§4.13)
// ============================================================================

#[test]
fn elvis_refuses_untested_nullable_last_call() {
    with_planned_fixture("kotlin-functions.dex", |program, plan, _planned| {
        let sym = program.symbols();
        let fn_ty = sym
            .lookup_type("Lfx/kotlin/functions/FunctionsKt;")
            .unwrap();
        let fn_cid = program.class_id(fn_ty).unwrap();
        let str_ty = sym.lookup_type("Ljava/lang/String;").unwrap();
        let str_jty = JType::class(str_ty);
        // `StringBuilder.toString()` is Java/platform (NOT provably NotNull in Kotlin metadata),
        // so `s != null ? s.toString() : "fallback"` must NOT become `s?.toString() ?: "fallback"`.
        let sb_ty = sym.lookup_type("Ljava/lang/StringBuilder;").unwrap();
        let to_string_m = (0..sym.method_count())
            .find_map(|i| {
                let mid = MethodId(u32::try_from(i).ok()?);
                let ms = sym.get_method(mid)?;
                (ms.class == sb_ty && sym.get_string(ms.name) == Some("toString")).then_some(mid)
            })
            .expect("StringBuilder.toString");
        let or_dash_id = find_method(program, "Lfx/kotlin/functions/FunctionsKt;", "orDash");

        let mut cls = ClassAst::new(fn_cid, fn_ty, AccessFlags::PUBLIC);
        let mut m = MethodAst::new(
            or_dash_id,
            MethodKind::Static,
            AccessFlags::PUBLIC,
            str_jty.clone(),
        );
        m.body.locals = vec![make_local(str_jty.clone(), LocalRole::Param)];
        m.body.stmts = vec![Stmt::Return(Some(Expr::synth(
            ExprKind::Cond {
                c: Box::new(Expr::synth(
                    ExprKind::Binary {
                        op: JBinOp::Ne,
                        l: Box::new(Expr::local(LocalId(0), str_jty.clone())),
                        r: Box::new(Expr::lit(Literal::Null, JType::Null)),
                    },
                    JType::BOOLEAN,
                )),
                t: Box::new(Expr::synth(
                    ExprKind::Call {
                        recv: Some(Box::new(Expr::local(LocalId(0), str_jty.clone()))),
                        target: InvokeTarget::Method(to_string_m),
                        kind: InvokeKind::Virtual,
                        type_args: Vec::new(),
                        args: Vec::new(),
                    },
                    str_jty.clone(),
                )),
                e: Box::new(Expr::lit(Literal::Str(JString::from("-")), str_jty.clone())),
            },
            str_jty.clone(),
        )))];

        cls.members.push(MemberAst::Method(m));
        let mut unit = empty_kotlin_unit(fn_cid, vec![cls], ConcatMode::Indy);
        let sigs = UnitSignatures::default();
        let lift = |mid| plan_util::lift_method(program, mid);
        let facts = UnitFacts {
            program,
            plan,
            sigs: &sigs,
            methods: &[],
            lift_other: &lift,
            unit: UnitId(0),
        };
        assert!(!run_passes(&["elvis"], &mut unit, &facts));
        let MemberAst::Method(m_after) = &unit.classes[0].members[0] else {
            panic!("expected method");
        };
        assert!(matches!(
            &m_after.body.stmts[0],
            Stmt::Return(Some(Expr {
                kind: ExprKind::Cond { .. },
                ..
            }))
        ));
        assert!(has_refusal_containing(
            &m_after.kotlin_log,
            "elvis",
            "nullable last call"
        ));
    });
}

// ============================================================================
// 9. End-to-end `ktcheck` serve-mode compilation of printed K2b rewrites
//    (templates, safe call, elvis, as?, smart cast, when, range check,
//    counted loop, if/try expressions, $default function + call)
// ============================================================================

#[test]
fn k2b_rewrites_pass_verify_legalise_check_and_ktcheck() {
    let Some(kt) = dexrs_testkit::ktcheck_or_skip("k2b_expressions") else {
        return;
    };
    with_planned_fixture("kotlin-functions.dex", |program, plan, _planned| {
        let sym = program.symbols();
        let fn_ty = sym
            .lookup_type("Lfx/kotlin/functions/FunctionsKt;")
            .unwrap();
        let fn_cid = program.class_id(fn_ty).unwrap();
        let str_ty = sym.lookup_type("Ljava/lang/String;").unwrap();
        let str_jty = JType::class(str_ty);
        let obj_jty = JType::class(program.object_type());
        let cd_id = find_method(program, "Lfx/kotlin/functions/FunctionsKt;", "countDown");
        let cd_def_id = find_method(
            program,
            "Lfx/kotlin/functions/FunctionsKt;",
            "countDown$default",
        );
        let or_dash_id = find_method(program, "Lfx/kotlin/functions/FunctionsKt;", "orDash");

        let mut cls = ClassAst::new(fn_cid, fn_ty, AccessFlags::PUBLIC | AccessFlags::FINAL);

        // Method 1: `countDown(n: Int, acc: Long = 0L): Long` using counted loop + range check
        let mut m_cd = MethodAst::new(cd_id, MethodKind::Static, AccessFlags::PUBLIC, JType::LONG);
        m_cd.params = vec![
            JParam {
                local: LocalId(0),
                annotations: Vec::new(),
            },
            JParam {
                local: LocalId(1),
                annotations: Vec::new(),
            },
        ];
        m_cd.body.locals = vec![
            make_local(JType::INT, LocalRole::Param),
            make_local(JType::LONG, LocalRole::Param),
            make_local(JType::INT, LocalRole::Var),
            make_local(JType::LONG, LocalRole::Var),
        ];
        m_cd.body.stmts = vec![
            Stmt::Declare {
                local: LocalId(3),
                init: Some(Expr::local(LocalId(1), JType::LONG)),
            },
            Stmt::Declare {
                local: LocalId(2),
                init: Some(Expr::lit(Literal::Int(0), JType::INT)),
            },
            Stmt::While {
                cond: Expr::synth(
                    ExprKind::Binary {
                        op: JBinOp::Lt,
                        l: Box::new(Expr::local(LocalId(2), JType::INT)),
                        r: Box::new(Expr::local(LocalId(0), JType::INT)),
                    },
                    JType::BOOLEAN,
                ),
                body: vec![
                    Stmt::If {
                        cond: Expr::synth(
                            ExprKind::Binary {
                                op: JBinOp::CondAnd,
                                l: Box::new(Expr::synth(
                                    ExprKind::Binary {
                                        op: JBinOp::Ge,
                                        l: Box::new(Expr::local(LocalId(2), JType::INT)),
                                        r: Box::new(Expr::lit(Literal::Int(0), JType::INT)),
                                    },
                                    JType::BOOLEAN,
                                )),
                                r: Box::new(Expr::synth(
                                    ExprKind::Binary {
                                        op: JBinOp::Le,
                                        l: Box::new(Expr::local(LocalId(2), JType::INT)),
                                        r: Box::new(Expr::lit(Literal::Int(100), JType::INT)),
                                    },
                                    JType::BOOLEAN,
                                )),
                            },
                            JType::BOOLEAN,
                        ),
                        then: vec![Stmt::Expr(Expr::synth(
                            ExprKind::Assign {
                                target: Box::new(Expr::local(LocalId(3), JType::LONG)),
                                op: Some(JBinOp::Add),
                                value: Box::new(Expr::synth(
                                    ExprKind::Cast {
                                        ty: JType::LONG,
                                        e: Box::new(Expr::local(LocalId(2), JType::INT)),
                                    },
                                    JType::LONG,
                                )),
                            },
                            JType::LONG,
                        ))],
                        else_: Vec::new(),
                    },
                    Stmt::Expr(Expr::synth(
                        ExprKind::Unary {
                            op: JUnOp::PostInc,
                            e: Box::new(Expr::local(LocalId(2), JType::INT)),
                        },
                        JType::INT,
                    )),
                ],
                label: None,
            },
            Stmt::Return(Some(Expr::local(LocalId(3), JType::LONG))),
        ];

        // Stub: `countDown$default(n, acc, mask, handler)`
        let mut m_stub = MethodAst::new(
            cd_def_id,
            MethodKind::Static,
            AccessFlags::PUBLIC | AccessFlags::SYNTHETIC,
            JType::LONG,
        );
        m_stub.params = vec![
            JParam {
                local: LocalId(0),
                annotations: Vec::new(),
            },
            JParam {
                local: LocalId(1),
                annotations: Vec::new(),
            },
            JParam {
                local: LocalId(2),
                annotations: Vec::new(),
            },
            JParam {
                local: LocalId(3),
                annotations: Vec::new(),
            },
        ];
        m_stub.body.locals = vec![
            make_local(JType::INT, LocalRole::Param),
            make_local(JType::LONG, LocalRole::Param),
            make_local(JType::INT, LocalRole::Param),
            make_local(obj_jty, LocalRole::Param),
        ];
        m_stub.body.stmts = vec![
            Stmt::If {
                cond: Expr::synth(
                    ExprKind::Binary {
                        op: JBinOp::Ne,
                        l: Box::new(Expr::synth(
                            ExprKind::Binary {
                                op: JBinOp::And,
                                l: Box::new(Expr::local(LocalId(2), JType::INT)),
                                r: Box::new(Expr::lit(Literal::Int(2), JType::INT)),
                            },
                            JType::INT,
                        )),
                        r: Box::new(Expr::lit(Literal::Int(0), JType::INT)),
                    },
                    JType::BOOLEAN,
                ),
                then: vec![Stmt::Expr(Expr::synth(
                    ExprKind::Assign {
                        target: Box::new(Expr::local(LocalId(1), JType::LONG)),
                        op: None,
                        value: Box::new(Expr::lit(Literal::Long(0), JType::LONG)),
                    },
                    JType::LONG,
                ))],
                else_: Vec::new(),
            },
            Stmt::Return(Some(Expr::synth(
                ExprKind::Call {
                    recv: None,
                    target: InvokeTarget::Method(cd_id),
                    kind: InvokeKind::Static,
                    type_args: Vec::new(),
                    args: vec![
                        Expr::local(LocalId(0), JType::INT),
                        Expr::local(LocalId(1), JType::LONG),
                    ],
                },
                JType::LONG,
            ))),
        ];

        // Method 2: `orDash(s: String?): String` using elvis + template + `$default` call
        let mut m_od = MethodAst::new(
            or_dash_id,
            MethodKind::Static,
            AccessFlags::PUBLIC,
            str_jty.clone(),
        );
        m_od.params = vec![JParam {
            local: LocalId(0),
            annotations: Vec::new(),
        }];
        m_od.body.locals = vec![make_local(str_jty.clone(), LocalRole::Param)];
        m_od.body.stmts = vec![Stmt::Return(Some(Expr::synth(
            ExprKind::Binary {
                op: JBinOp::Add,
                l: Box::new(Expr::synth(
                    ExprKind::Cond {
                        c: Box::new(Expr::synth(
                            ExprKind::Binary {
                                op: JBinOp::Ne,
                                l: Box::new(Expr::local(LocalId(0), str_jty.clone())),
                                r: Box::new(Expr::lit(Literal::Null, JType::Null)),
                            },
                            JType::BOOLEAN,
                        )),
                        t: Box::new(Expr::local(LocalId(0), str_jty.clone())),
                        e: Box::new(Expr::lit(Literal::Str(JString::from("-")), str_jty.clone())),
                    },
                    str_jty.clone(),
                )),
                r: Box::new(Expr::synth(
                    ExprKind::Call {
                        recv: None,
                        target: InvokeTarget::Method(cd_def_id),
                        kind: InvokeKind::Static,
                        type_args: Vec::new(),
                        args: vec![
                            Expr::lit(Literal::Int(5), JType::INT),
                            Expr::lit(Literal::Long(0), JType::LONG),
                            Expr::lit(Literal::Int(2), JType::INT),
                            Expr::lit(Literal::Null, JType::Null),
                        ],
                    },
                    JType::LONG,
                )),
            },
            str_jty.clone(),
        )))];

        cls.members.push(MemberAst::Method(m_cd));
        cls.members.push(MemberAst::Method(m_stub));
        cls.members.push(MemberAst::Method(m_od));

        let mut unit = UnitAst::new(fn_cid, vec![cls]);
        unit.kotlin = Some(KotlinUnit {
            group: GroupId(0),
            facade: Some(dexrs_ast::FacadeDecl {
                class: fn_cid,
                kind: dexrs_ast::FacadeKind::File,
                jvm_name: None,
            }),
            module: "test".into(),
            jvm_default: JvmDefaultMode::Enable,
            concat: ConcatMode::Indy,
        });
        let sigs = UnitSignatures::default();
        let lift = |mid| plan_util::lift_method(program, mid);
        let facts = UnitFacts {
            program,
            plan,
            sigs: &sigs,
            methods: &[],
            lift_other: &lift,
            unit: UnitId(0),
        };
        assert!(run_passes(
            &[
                "$default function",
                "$default call",
                "template",
                "elvis",
                "range check",
                "counted loop",
            ],
            &mut unit,
            &facts
        ));

        let mut fuel = Fuel::new(2_000_000);
        let _ =
            dexrs_idioms::run_legalise_with(&mut unit, &facts, dexrs_kotlin::legalise(), &mut fuel);

        // Verify structural & Kotlin typing on every non-hidden method.
        let idx = dexrs_idioms::UnitIndex::new(&unit);
        for m in unit.classes[0].methods() {
            if m.hidden.is_some() {
                continue;
            }
            dexrs_ast::verify_kotlin_method(&unit.classes[0], m, Some(sym))
                .unwrap_or_else(|e| panic!("verify_kotlin_method failed: {e}"));
            let scope = dexrs_idioms::Scope::for_method(&facts, &unit, &unit.classes[0], m)
                .with_index(&idx);
            dexrs_kotlin::check_kotlin(&m.body, &scope)
                .unwrap_or_else(|e| panic!("check_kotlin failed: {e}"));
        }

        // Print Kotlin and compile with `ktcheck` serve mode!
        let popts = dexrs_ast::PrintOptions::default();
        let ctx = dexrs_ast::PrintContext {
            symbols: sym,
            aliases: plan.aliases(),
            env: plan.env(),
            options: &popts,
        };
        let out = dexrs_ast::print_kotlin(&unit, &ctx);
        let src = out.file_text();
        assert!(src.contains("for ("), "expected counted loop in:\n{src}");
        assert!(src.contains("in 0..100"), "expected range check in:\n{src}");
        assert!(src.contains("?:"), "expected elvis in:\n{src}");
        assert!(src.contains("= 0L"), "expected default param in:\n{src}");
        assert!(
            src.contains("countDown(5)"),
            "expected default call in:\n{src}"
        );
        assert!(src.contains("${"), "expected string template in:\n{src}");

        let tmp_dir =
            std::env::temp_dir().join(format!("dexrs-k2b-ktcheck-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp_dir);
        std::fs::create_dir_all(&tmp_dir).unwrap();
        let kt_file = tmp_dir.join("Functions.kt");
        std::fs::write(&kt_file, &src).unwrap();
        let out_dir = tmp_dir.join("classes");
        std::fs::create_dir_all(&out_dir).unwrap();
        let stdlib = kt.kotlin().home.join("lib").join("kotlin-stdlib.jar");
        let input = dexrs_testkit::JsonValue::object([
            (
                "sources",
                dexrs_testkit::JsonValue::Array(vec![dexrs_testkit::JsonValue::str(
                    &kt_file.display().to_string(),
                )]),
            ),
            (
                "classpath",
                dexrs_testkit::JsonValue::Array(vec![dexrs_testkit::JsonValue::str(
                    &stdlib.display().to_string(),
                )]),
            ),
            ("flags", dexrs_testkit::JsonValue::strs(["-nowarn"])),
            (
                "output",
                dexrs_testkit::JsonValue::str(&out_dir.display().to_string()),
            ),
        ]);
        let res = kt.run("compile", &input).expect("ktcheck compile");
        let _ = std::fs::remove_dir_all(&tmp_dir);
        assert_eq!(
            res.get("success")
                .and_then(dexrs_testkit::JsonValue::as_bool),
            Some(true),
            "ktcheck rejected K2b Kotlin output:\n{src}\ndiagnostics:\n{}",
            res.to_pretty()
        );
    });
}

// ============================================================================
// 10. Additional per-rule positive & negative tests:
//     stringPlus, compare, R8 parameter check, missing check,
//     $default constructor, marker accessor, @JvmOverloads, enum when
// ============================================================================

#[test]
fn defaults_ctor_with_expr_call_tail_and_jvm_overloads_positive_and_negative() {
    with_planned_fixture("kotlin-special.dex", |program, plan, planned| {
        let sym = program.symbols();
        let greeter_ty = sym.lookup_type("Lfx/kotlin/special/Greeter;").unwrap();
        let greeter_cid = program.class_id(greeter_ty).unwrap();
        let str_ty = sym.lookup_type("Ljava/lang/String;").unwrap();
        let str_jty = JType::class(str_ty);
        let marker_ty = planned
            .program
            .runtime()
            .types(RuntimeRole::DefaultConstructorMarker)[0];

        // Locate Greeter's `<init>(String, I)V` and `<init>(String, I, I, DefaultConstructorMarker)V`.
        let gdef = program.class(greeter_ty).unwrap();
        let target_ctor = gdef
            .methods
            .iter()
            .find(|m| {
                sym.get_string(sym.method(m.id).name) == Some("<init>")
                    && sym.get_proto(sym.method(m.id).proto).unwrap().params.len() == 2
            })
            .unwrap()
            .id;
        let stub_ctor = gdef
            .methods
            .iter()
            .find(|m| {
                sym.get_string(sym.method(m.id).name) == Some("<init>")
                    && sym.get_proto(sym.method(m.id).proto).unwrap().params.len() == 4
            })
            .unwrap()
            .id;
        assert!(planned.program.facts().default_stub(stub_ctor).is_some());

        let mut cls = ClassAst::new(greeter_cid, greeter_ty, AccessFlags::PUBLIC);
        cls.kotlin = Some(Box::new(KotlinClassDecl {
            kind: KClassKind::Class,
            modifiers: KModifiers::PUBLIC_FINAL,
            type_params: Vec::new(),
            supertypes: Vec::new(),
            primary: Some(PrimaryCtor {
                ctor: target_ctor,
                visibility: dexrs_ast::KVisibility::Public,
                params: vec![
                    KParam {
                        local: LocalId(0),
                        name: "greeting".into(),
                        ty: KType::not_null(str_jty.clone()),
                        default: None,
                        vararg: false,
                    },
                    KParam {
                        local: LocalId(1),
                        name: "times".into(),
                        ty: KType::not_null(JType::INT),
                        default: None,
                        vararg: false,
                    },
                ],
                property: vec![None, None],
                delegation: None,
                jvm: Vec::new(),
            }),
            properties: Vec::new(),
            init_order: Vec::new(),
            companion: None,
            locals: vec![
                make_local(str_jty.clone(), LocalRole::Param),
                make_local(JType::INT, LocalRole::Param),
            ],
        }));

        let mut m_target = MethodAst::new(
            target_ctor,
            MethodKind::Constructor,
            AccessFlags::PUBLIC,
            JType::VOID,
        );
        m_target.params = vec![
            JParam {
                local: LocalId(0),
                annotations: Vec::new(),
            },
            JParam {
                local: LocalId(1),
                annotations: Vec::new(),
            },
        ];
        m_target.body.locals = vec![
            make_local(str_jty.clone(), LocalRole::Param),
            make_local(JType::INT, LocalRole::Param),
        ];

        // Stub with `Stmt::Expr(Call { recv: Some(This), target: target_ctor, .. })` tail!
        let mut m_stub = MethodAst::new(
            stub_ctor,
            MethodKind::Constructor,
            AccessFlags::PUBLIC | AccessFlags::SYNTHETIC,
            JType::VOID,
        );
        m_stub.params = vec![
            JParam {
                local: LocalId(0),
                annotations: Vec::new(),
            },
            JParam {
                local: LocalId(1),
                annotations: Vec::new(),
            },
            JParam {
                local: LocalId(2),
                annotations: Vec::new(),
            },
            JParam {
                local: LocalId(3),
                annotations: Vec::new(),
            },
        ];
        m_stub.body.locals = vec![
            make_local(str_jty.clone(), LocalRole::Param),
            make_local(JType::INT, LocalRole::Param),
            make_local(JType::INT, LocalRole::Param),
            make_local(JType::class(marker_ty), LocalRole::Param),
        ];
        m_stub.body.stmts = vec![
            Stmt::If {
                cond: Expr::synth(
                    ExprKind::Binary {
                        op: JBinOp::Ne,
                        l: Box::new(Expr::synth(
                            ExprKind::Binary {
                                op: JBinOp::And,
                                l: Box::new(Expr::local(LocalId(2), JType::INT)),
                                r: Box::new(Expr::lit(Literal::Int(1), JType::INT)),
                            },
                            JType::INT,
                        )),
                        r: Box::new(Expr::lit(Literal::Int(0), JType::INT)),
                    },
                    JType::BOOLEAN,
                ),
                then: vec![Stmt::Expr(Expr::synth(
                    ExprKind::Assign {
                        target: Box::new(Expr::local(LocalId(0), str_jty.clone())),
                        op: None,
                        value: Box::new(Expr::lit(
                            Literal::Str(JString::from("hi")),
                            str_jty.clone(),
                        )),
                    },
                    str_jty.clone(),
                ))],
                else_: Vec::new(),
            },
            Stmt::If {
                cond: Expr::synth(
                    ExprKind::Binary {
                        op: JBinOp::Ne,
                        l: Box::new(Expr::synth(
                            ExprKind::Binary {
                                op: JBinOp::And,
                                l: Box::new(Expr::local(LocalId(2), JType::INT)),
                                r: Box::new(Expr::lit(Literal::Int(2), JType::INT)),
                            },
                            JType::INT,
                        )),
                        r: Box::new(Expr::lit(Literal::Int(0), JType::INT)),
                    },
                    JType::BOOLEAN,
                ),
                then: vec![Stmt::Expr(Expr::synth(
                    ExprKind::Assign {
                        target: Box::new(Expr::local(LocalId(1), JType::INT)),
                        op: None,
                        value: Box::new(Expr::lit(Literal::Int(1), JType::INT)),
                    },
                    JType::INT,
                ))],
                else_: Vec::new(),
            },
            Stmt::Expr(Expr::synth(
                ExprKind::Call {
                    recv: Some(Box::new(Expr::synth(
                        ExprKind::This,
                        JType::class(greeter_ty),
                    ))),
                    target: InvokeTarget::Method(target_ctor),
                    kind: InvokeKind::Direct,
                    type_args: Vec::new(),
                    args: vec![
                        Expr::local(LocalId(0), str_jty.clone()),
                        Expr::local(LocalId(1), JType::INT),
                    ],
                },
                JType::VOID,
            )),
        ];

        // Caller method creating `new Greeter("yo", 0, 2, null)` -> `Greeter("yo")`
        let greet_m = find_method(program, "Lfx/kotlin/special/Greeter;", "getGreeting");
        let mut m_caller = MethodAst::new(
            greet_m,
            MethodKind::Instance,
            AccessFlags::PUBLIC,
            str_jty.clone(),
        );
        m_caller.body.stmts = vec![Stmt::Expr(Expr::synth(
            ExprKind::New {
                ty: JType::class(greeter_ty),
                outer: None,
                ctor: Some(stub_ctor),
                args: vec![
                    Expr::lit(Literal::Str(JString::from("yo")), str_jty),
                    Expr::lit(Literal::Int(0), JType::INT),
                    Expr::lit(Literal::Int(2), JType::INT),
                    Expr::lit(Literal::Null, JType::Null),
                ],
                body: None,
            },
            JType::class(greeter_ty),
        ))];

        cls.members.push(MemberAst::Method(m_target));
        cls.members.push(MemberAst::Method(m_stub));
        cls.members.push(MemberAst::Method(m_caller));

        let mut unit = empty_kotlin_unit(greeter_cid, vec![cls], ConcatMode::Indy);
        let sigs = UnitSignatures::default();
        let lift = |mid| plan_util::lift_method(program, mid);
        let facts = UnitFacts {
            program,
            plan,
            sigs: &sigs,
            methods: &[],
            lift_other: &lift,
            unit: UnitId(0),
        };
        assert!(run_passes(
            &["$default constructor", "$default call"],
            &mut unit,
            &facts
        ));

        // PrimaryCtor gained defaults `"hi"` and `1`.
        let primary = unit.classes[0]
            .kotlin
            .as_ref()
            .unwrap()
            .primary
            .as_ref()
            .unwrap();
        assert!(primary.params[0].default.is_some());
        assert!(primary.params[1].default.is_some());

        // Stub hidden with `KotlinHide::DefaultStub`.
        let MemberAst::Method(s_after) = &unit.classes[0].members[1] else {
            panic!("expected stub");
        };
        assert!(matches!(
            s_after.hidden,
            Some(HiddenReason {
                why: HideKind::Kotlin(KotlinHide::DefaultStub { target }),
                ..
            }) if target == target_ctor
        ));

        // Call site rewritten to `new Greeter("yo")` with `ctor: Some(target_ctor)`.
        let MemberAst::Method(c_after) = &unit.classes[0].members[2] else {
            panic!("expected caller");
        };
        assert!(matches!(
            &c_after.body.stmts[0],
            Stmt::Expr(Expr {
                kind: ExprKind::New {
                    ctor: Some(c),
                    args,
                    ..
                },
                ..
            }) if *c == target_ctor && args.len() == 1
        ));
    });
}

#[test]
fn enum_when_upgrades_common_hide_and_handles_nullable_and_if_chain() {
    with_planned_fixture("kotlin-control.dex", |program, plan, planned| {
        let sym = program.symbols();
        let ctrl_ty = sym.lookup_type("Lfx/kotlin/control/ControlKt;").unwrap();
        let ctrl_cid = program.class_id(ctrl_ty).unwrap();
        let day_ty = sym.lookup_type("Lfx/kotlin/control/Day;").unwrap();
        let (&map_cid, mc) = planned
            .program
            .facts()
            .mapping_classes()
            .iter()
            .next()
            .expect("ControlKt$WhenMappings");
        let map_ty = program.get_class_by_id(map_cid).unwrap().ty;
        let map_field = mc.fields[0];
        let ord_m = (0..sym.method_count())
            .find_map(|i| {
                let mid = MethodId(u32::try_from(i).ok()?);
                let ms = sym.get_method(mid)?;
                (sym.get_string(ms.name) == Some("ordinal")).then_some(mid)
            })
            .expect("Enum.ordinal");
        let is_wknd_id = find_method(program, "Lfx/kotlin/control/ControlKt;", "isWeekend");

        // Build ControlKt with a nullable enum switch `switch (d == null ? -1 : M.map[d.ordinal()])`
        // AND a 1-arm `if (M.map[d.ordinal()] == 1)` plus the mapping class in the unit.
        let mut cls = ClassAst::new(ctrl_cid, ctrl_ty, AccessFlags::PUBLIC);
        let mut m = MethodAst::new(
            is_wknd_id,
            MethodKind::Static,
            AccessFlags::PUBLIC,
            JType::BOOLEAN,
        );
        m.body.locals = vec![make_local(JType::class(day_ty), LocalRole::Param)];
        let lookup = Expr::synth(
            ExprKind::ArrayIndex {
                arr: Box::new(Expr::synth(
                    ExprKind::Field {
                        obj: None,
                        field: map_field,
                    },
                    JType::Array(Box::new(JType::INT)),
                )),
                idx: Box::new(Expr::synth(
                    ExprKind::Call {
                        recv: Some(Box::new(Expr::local(LocalId(0), JType::class(day_ty)))),
                        target: InvokeTarget::Method(ord_m),
                        kind: InvokeKind::Virtual,
                        type_args: Vec::new(),
                        args: Vec::new(),
                    },
                    JType::INT,
                )),
            },
            JType::INT,
        );
        m.body.stmts = vec![
            Stmt::Switch {
                subject: Expr::synth(
                    ExprKind::Cond {
                        c: Box::new(Expr::synth(
                            ExprKind::Binary {
                                op: JBinOp::Eq,
                                l: Box::new(Expr::local(LocalId(0), JType::class(day_ty))),
                                r: Box::new(Expr::lit(Literal::Null, JType::Null)),
                            },
                            JType::BOOLEAN,
                        )),
                        t: Box::new(Expr::lit(Literal::Int(-1), JType::INT)),
                        e: Box::new(lookup.clone()),
                    },
                    JType::INT,
                ),
                cases: vec![
                    Case {
                        labels: vec![CaseLabel::Lit(Literal::Int(-1))],
                        is_default: false,
                        body: vec![Stmt::Return(Some(Expr::lit(
                            Literal::Bool(false),
                            JType::BOOLEAN,
                        )))],
                    },
                    Case {
                        labels: vec![CaseLabel::Lit(Literal::Int(1))],
                        is_default: false,
                        body: vec![Stmt::Return(Some(Expr::lit(
                            Literal::Bool(true),
                            JType::BOOLEAN,
                        )))],
                    },
                ],
            },
            // 1-arm `if (M.map[d.ordinal()] == 1) return true`
            Stmt::If {
                cond: Expr::synth(
                    ExprKind::Binary {
                        op: JBinOp::Eq,
                        l: Box::new(lookup),
                        r: Box::new(Expr::lit(Literal::Int(1), JType::INT)),
                    },
                    JType::BOOLEAN,
                ),
                then: vec![Stmt::Return(Some(Expr::lit(
                    Literal::Bool(true),
                    JType::BOOLEAN,
                )))],
                else_: Vec::new(),
            },
        ];
        cls.members.push(MemberAst::Method(m));
        let map_cls = ClassAst::new(
            map_cid,
            map_ty,
            AccessFlags::PUBLIC | AccessFlags::SYNTHETIC,
        );

        let mut unit = empty_kotlin_unit(ctrl_cid, vec![cls, map_cls], ConcatMode::Indy);
        let sigs = UnitSignatures::default();
        let lift = |mid| plan_util::lift_method(program, mid);
        let facts = UnitFacts {
            program,
            plan,
            sigs: &sigs,
            methods: &[],
            lift_other: &lift,
            unit: UnitId(0),
        };
        assert!(run_passes(&["enum when"], &mut unit, &facts));

        // Mapping class hidden with `KotlinHide::WhenMapping`!
        assert!(matches!(
            unit.classes[1].hidden,
            Some(HiddenReason {
                why: HideKind::Kotlin(KotlinHide::WhenMapping),
                ..
            })
        ));
        // Both the nullable switch AND the 1-arm `if` became `ExprKind::When` with `WhenOrigin::EnumMap`!
        let MemberAst::Method(m_after) = &unit.classes[0].members[0] else {
            panic!("expected method");
        };
        let Stmt::Expr(Expr {
            kind: ExprKind::When(w1),
            ..
        }) = &m_after.body.stmts[0]
        else {
            panic!("expected nullable enum when");
        };
        assert!(matches!(w1.origin, WhenOrigin::EnumMap { .. }));
        assert_eq!(w1.arms[0].conds, vec![WhenCond::Null]);
        assert!(matches!(
            &m_after.body.stmts[1],
            Stmt::Expr(Expr {
                kind: ExprKind::When(w2),
                ..
            }) if matches!(w2.origin, WhenOrigin::EnumMap { .. })
        ));
    });
}

// ============================================================================
// 11. Helper smoke check: all 33 K2b passes registered
// ============================================================================

#[test]
fn all_k2b_passes_registered_with_exact_names_and_scopes() {
    let expected = [
        "$default function",
        "$default call",
        "$default constructor",
        "marker accessor",
        "@JvmOverloads",
        "enum when",
        "enum when, raw",
        "exhaustive when",
        "string when",
        "type when",
        "subject-less when",
        "when on Int",
        "template",
        "stringPlus",
        "parameter check",
        "R8 parameter check",
        "missing check",
        "expression check",
        "!!",
        "areEqual",
        "areEqual (IEEE)",
        "non-null cast",
        "compare",
        "safe call",
        "elvis",
        "as?",
        "smart cast",
        "if expression",
        "when expression",
        "try expression",
        "is",
        "range check",
        "counted loop",
    ];
    for name in expected {
        let p = pass_by_name(name);
        assert_eq!(p.name(), name);
        assert_eq!(p.targets(), &[IdiomTarget::Kotlin]);
    }
    // Keep AST test imports exercised if needed.
    let _ = (
        std::any::type_name::<Case>(),
        std::any::type_name::<CaseLabel>(),
        std::any::type_name::<ElvisDefault>(),
        std::any::type_name::<KBlock>(),
        std::any::type_name::<KClassKind>(),
        std::any::type_name::<KFlags>(),
        std::any::type_name::<KModifiers>(),
        std::any::type_name::<KParam>(),
        std::any::type_name::<KType>(),
        std::any::type_name::<KotlinClassDecl>(),
        std::any::type_name::<KotlinFunDecl>(),
        std::any::type_name::<LabelId>(),
        std::any::type_name::<PrimaryCtor>(),
        std::any::type_name::<RangeKind>(),
        std::any::type_name::<TypeId>(),
        std::any::type_name::<WhenArm>(),
        std::any::type_name::<WhenExpr>(),
        std::any::type_name::<WhenOrigin>(),
        std::any::type_name::<WhenSubject>(),
    );
}

// ============================================================================
// 12. Review-fix regression tests (all critical, major, and minor K2b findings)
// ============================================================================

#[test]
fn fix_try_expr_pattern2_refuses_finally_read_and_nested_finally() {
    with_planned_fixture("kotlin-control.dex", |program, plan, _planned| {
        let sym = program.symbols();
        let ctrl_ty = sym.lookup_type("Lfx/kotlin/control/ControlKt;").unwrap();
        let ctrl_cid = program.class_id(ctrl_ty).unwrap();
        let ex_ty = sym
            .lookup_type("Ljava/lang/NumberFormatException;")
            .unwrap();
        let eval_id = find_method(program, "Lfx/kotlin/control/ControlKt;", "eval");

        let mut cls = ClassAst::new(ctrl_cid, ctrl_ty, AccessFlags::PUBLIC);
        let mut m = MethodAst::new(eval_id, MethodKind::Static, AccessFlags::PUBLIC, JType::INT);
        m.body.locals = vec![
            make_local(JType::INT, LocalRole::Var),
            make_local(JType::class(ex_ty), LocalRole::Var),
            make_local(JType::INT, LocalRole::Var),
        ];
        // Case 1: Pattern 2 where `finally` reads `v` (LocalId(0)) — must be refused!
        let try_reads_v = Stmt::Try {
            resources: Vec::new(),
            body: vec![Stmt::Expr(Expr::synth(
                ExprKind::Assign {
                    target: Box::new(Expr::local(LocalId(0), JType::INT)),
                    op: None,
                    value: Box::new(Expr::lit(Literal::Int(42), JType::INT)),
                },
                JType::INT,
            ))],
            catches: vec![CatchClause {
                types: vec![JType::class(ex_ty)],
                param: LocalId(1),
                body: vec![Stmt::Expr(Expr::synth(
                    ExprKind::Assign {
                        target: Box::new(Expr::local(LocalId(0), JType::INT)),
                        op: None,
                        value: Box::new(Expr::lit(Literal::Int(-1), JType::INT)),
                    },
                    JType::INT,
                ))],
            }],
            finally: Some(vec![Stmt::Expr(Expr::synth(
                ExprKind::Assign {
                    target: Box::new(Expr::local(LocalId(2), JType::INT)),
                    op: None,
                    value: Box::new(Expr::local(LocalId(0), JType::INT)),
                },
                JType::INT,
            ))]),
        };
        // Case 2: Pattern 2 nested inside an outer `try` with a non-empty `finally` — must be refused!
        let inner_try = Stmt::Try {
            resources: Vec::new(),
            body: vec![Stmt::Expr(Expr::synth(
                ExprKind::Assign {
                    target: Box::new(Expr::local(LocalId(0), JType::INT)),
                    op: None,
                    value: Box::new(Expr::lit(Literal::Int(7), JType::INT)),
                },
                JType::INT,
            ))],
            catches: vec![CatchClause {
                types: vec![JType::class(ex_ty)],
                param: LocalId(1),
                body: vec![Stmt::Expr(Expr::synth(
                    ExprKind::Assign {
                        target: Box::new(Expr::local(LocalId(0), JType::INT)),
                        op: None,
                        value: Box::new(Expr::lit(Literal::Int(8), JType::INT)),
                    },
                    JType::INT,
                ))],
            }],
            finally: Some(vec![Stmt::Expr(Expr::synth(
                ExprKind::Assign {
                    target: Box::new(Expr::local(LocalId(2), JType::INT)),
                    op: None,
                    value: Box::new(Expr::lit(Literal::Int(99), JType::INT)),
                },
                JType::INT,
            ))]),
        };
        let outer_try = Stmt::Try {
            resources: Vec::new(),
            body: vec![inner_try],
            catches: vec![CatchClause {
                types: vec![JType::class(ex_ty)],
                param: LocalId(1),
                body: vec![Stmt::Return(Some(Expr::local(LocalId(0), JType::INT)))],
            }],
            finally: None,
        };
        m.body.stmts = vec![
            Stmt::Declare {
                local: LocalId(0),
                init: Some(Expr::lit(Literal::Int(0), JType::INT)),
            },
            try_reads_v,
            outer_try,
            Stmt::Return(Some(Expr::local(LocalId(0), JType::INT))),
        ];
        cls.members.push(MemberAst::Method(m));
        let mut unit = empty_kotlin_unit(ctrl_cid, vec![cls], ConcatMode::Indy);
        let sigs = UnitSignatures::default();
        let lift = |mid| plan_util::lift_method(program, mid);
        let facts = UnitFacts {
            program,
            plan,
            sigs: &sigs,
            methods: &[],
            lift_other: &lift,
            unit: UnitId(0),
        };
        assert!(!run_passes(&["try expression"], &mut unit, &facts));
        let MemberAst::Method(m_after) = &unit.classes[0].members[0] else {
            panic!("expected method");
        };
        assert!(matches!(&m_after.body.stmts[1], Stmt::Try { .. }));
        assert!(has_refusal_containing(
            &m_after.kotlin_log,
            "try expression",
            "finally reads target local"
        ));
        assert!(has_refusal_containing(
            &m_after.kotlin_log,
            "try expression",
            "finally in enclosing try"
        ));
    });
}

#[test]
fn fix_if_expr_refuses_prefix_write_and_labeled_stmt_expr_rewritten() {
    with_planned_fixture("kotlin-control.dex", |program, plan, _planned| {
        let sym = program.symbols();
        let ctrl_ty = sym.lookup_type("Lfx/kotlin/control/ControlKt;").unwrap();
        let ctrl_cid = program.class_id(ctrl_ty).unwrap();
        let str_ty = sym.lookup_type("Ljava/lang/String;").unwrap();
        let obj_ty = program.object_type();
        let eval_id = find_method(program, "Lfx/kotlin/control/ControlKt;", "eval");

        let mut cls = ClassAst::new(ctrl_cid, ctrl_ty, AccessFlags::PUBLIC);
        let mut m = MethodAst::new(eval_id, MethodKind::Static, AccessFlags::PUBLIC, JType::INT);
        m.body.locals = vec![
            make_local(JType::BOOLEAN, LocalRole::Param),
            make_local(JType::INT, LocalRole::Var),
            make_local(JType::class(obj_ty), LocalRole::Param),
        ];
        // `var v; if (c) { v = 1; v = 2 } else { v = 3 }; return v;` must NOT fold Pattern 1
        // because prefix writes `v` (would reference undeclared `v` after removing `Declare(v)`).
        m.body.stmts = vec![
            Stmt::Declare {
                local: LocalId(1),
                init: None,
            },
            Stmt::If {
                cond: Expr::local(LocalId(0), JType::BOOLEAN),
                then: vec![
                    Stmt::Expr(Expr::synth(
                        ExprKind::Assign {
                            target: Box::new(Expr::local(LocalId(1), JType::INT)),
                            op: None,
                            value: Box::new(Expr::lit(Literal::Int(1), JType::INT)),
                        },
                        JType::INT,
                    )),
                    Stmt::Expr(Expr::synth(
                        ExprKind::Assign {
                            target: Box::new(Expr::local(LocalId(1), JType::INT)),
                            op: None,
                            value: Box::new(Expr::lit(Literal::Int(2), JType::INT)),
                        },
                        JType::INT,
                    )),
                ],
                else_: vec![Stmt::Expr(Expr::synth(
                    ExprKind::Assign {
                        target: Box::new(Expr::local(LocalId(1), JType::INT)),
                        op: None,
                        value: Box::new(Expr::lit(Literal::Int(3), JType::INT)),
                    },
                    JType::INT,
                ))],
            },
            // Labeled statement whose direct `cond` is `(x instanceof String) == false` (`is` pass).
            Stmt::Labeled {
                label: LabelId(0),
                stmt: Box::new(Stmt::If {
                    cond: Expr::synth(
                        ExprKind::Binary {
                            op: JBinOp::Eq,
                            l: Box::new(Expr::synth(
                                ExprKind::InstanceOf {
                                    e: Box::new(Expr::local(LocalId(2), JType::class(obj_ty))),
                                    ty: JType::class(str_ty),
                                },
                                JType::BOOLEAN,
                            )),
                            r: Box::new(Expr::lit(Literal::Bool(false), JType::BOOLEAN)),
                        },
                        JType::BOOLEAN,
                    ),
                    then: vec![Stmt::Return(Some(Expr::lit(Literal::Int(0), JType::INT)))],
                    else_: Vec::new(),
                }),
            },
            Stmt::Return(Some(Expr::local(LocalId(1), JType::INT))),
        ];
        cls.members.push(MemberAst::Method(m));
        let mut unit = empty_kotlin_unit(ctrl_cid, vec![cls], ConcatMode::Indy);
        let sigs = UnitSignatures::default();
        let lift = |mid| plan_util::lift_method(program, mid);
        let facts = UnitFacts {
            program,
            plan,
            sigs: &sigs,
            methods: &[],
            lift_other: &lift,
            unit: UnitId(0),
        };
        assert!(run_passes(&["if expression", "is"], &mut unit, &facts));
        let MemberAst::Method(m_after) = &unit.classes[0].members[0] else {
            panic!("expected method");
        };
        // `Declare(LocalId(1), None)` must NOT have been deleted!
        assert!(matches!(
            &m_after.body.stmts[0],
            Stmt::Declare {
                local: LocalId(1),
                init: None
            }
        ));
        // Direct expression on `Stmt::Labeled { stmt: Stmt::If { cond, .. } }` WAS rewritten to `!(x is String)`!
        let Stmt::Labeled { stmt: inner, .. } = &m_after.body.stmts[2] else {
            panic!("expected Labeled");
        };
        let Stmt::If { cond, .. } = &**inner else {
            panic!("expected If");
        };
        assert!(matches!(&cond.kind, ExprKind::Unary { op: JUnOp::Not, .. }));
    });
}

#[test]
fn fix_counted_loop_refuses_i64_min_step_and_impure_start() {
    with_planned_fixture("kotlin-control.dex", |program, plan, _planned| {
        let sym = program.symbols();
        let ctrl_ty = sym.lookup_type("Lfx/kotlin/control/ControlKt;").unwrap();
        let ctrl_cid = program.class_id(ctrl_ty).unwrap();
        let eval_id = find_method(program, "Lfx/kotlin/control/ControlKt;", "eval");
        let prog_ty = sym
            .lookup_type("Lkotlin/internal/ProgressionUtilKt;")
            .unwrap();
        let prog_m = sym
            .lookup_proto_desc("(III)I")
            .and_then(|p| sym.lookup_method(prog_ty, "getProgressionLastElement", p))
            .unwrap();

        let mut cls = ClassAst::new(ctrl_cid, ctrl_ty, AccessFlags::PUBLIC);
        let mut m = MethodAst::new(
            eval_id,
            MethodKind::Static,
            AccessFlags::PUBLIC,
            JType::VOID,
        );
        m.body.locals = vec![
            make_local(JType::LONG, LocalRole::Var), // 0: last
            make_local(JType::LONG, LocalRole::Var), // 1: i
            make_local(JType::INT, LocalRole::Var),  // 2: j
        ];
        // Pattern 3 with `step = i64::MIN` must NOT wrap to negative step!
        let call_min = Expr::synth(
            ExprKind::Call {
                recv: None,
                target: InvokeTarget::Method(prog_m),
                kind: InvokeKind::Static,
                type_args: Vec::new(),
                args: vec![
                    Expr::lit(Literal::Long(10), JType::LONG),
                    Expr::lit(Literal::Long(0), JType::LONG),
                    Expr::lit(Literal::Long(i64::MIN), JType::LONG),
                ],
            },
            JType::LONG,
        );
        let loop_min = Stmt::If {
            cond: Expr::synth(
                ExprKind::Binary {
                    op: JBinOp::Le,
                    l: Box::new(Expr::local(LocalId(0), JType::LONG)),
                    r: Box::new(Expr::lit(Literal::Long(10), JType::LONG)),
                },
                JType::BOOLEAN,
            ),
            then: vec![
                Stmt::Declare {
                    local: LocalId(1),
                    init: Some(Expr::lit(Literal::Long(10), JType::LONG)),
                },
                Stmt::While {
                    cond: Expr::lit(Literal::Bool(true), JType::BOOLEAN),
                    body: vec![
                        Stmt::If {
                            cond: Expr::synth(
                                ExprKind::Binary {
                                    op: JBinOp::Eq,
                                    l: Box::new(Expr::local(LocalId(1), JType::LONG)),
                                    r: Box::new(Expr::local(LocalId(0), JType::LONG)),
                                },
                                JType::BOOLEAN,
                            ),
                            then: vec![Stmt::Break(None)],
                            else_: Vec::new(),
                        },
                        Stmt::Expr(Expr::synth(
                            ExprKind::Assign {
                                target: Box::new(Expr::local(LocalId(1), JType::LONG)),
                                op: Some(JBinOp::Add),
                                value: Box::new(Expr::lit(Literal::Long(i64::MIN), JType::LONG)),
                            },
                            JType::LONG,
                        )),
                    ],
                    label: None,
                },
            ],
            else_: Vec::new(),
        };
        // Pattern 4 with impure `start = eval()` must NOT fold!
        let impure_start = Expr::synth(
            ExprKind::Call {
                recv: None,
                target: InvokeTarget::Method(eval_id),
                kind: InvokeKind::Static,
                type_args: Vec::new(),
                args: Vec::new(),
            },
            JType::INT,
        );
        let impure_loop = Stmt::If {
            cond: Expr::synth(
                ExprKind::Binary {
                    op: JBinOp::Le,
                    l: Box::new(impure_start.clone()),
                    r: Box::new(Expr::lit(Literal::Int(10), JType::INT)),
                },
                JType::BOOLEAN,
            ),
            then: vec![
                Stmt::Declare {
                    local: LocalId(2),
                    init: Some(impure_start),
                },
                Stmt::While {
                    cond: Expr::lit(Literal::Bool(true), JType::BOOLEAN),
                    body: vec![
                        Stmt::If {
                            cond: Expr::synth(
                                ExprKind::Binary {
                                    op: JBinOp::Eq,
                                    l: Box::new(Expr::local(LocalId(2), JType::INT)),
                                    r: Box::new(Expr::lit(Literal::Int(10), JType::INT)),
                                },
                                JType::BOOLEAN,
                            ),
                            then: vec![Stmt::Break(None)],
                            else_: Vec::new(),
                        },
                        Stmt::Expr(Expr::synth(
                            ExprKind::Unary {
                                op: JUnOp::PostInc,
                                e: Box::new(Expr::local(LocalId(2), JType::INT)),
                            },
                            JType::INT,
                        )),
                    ],
                    label: None,
                },
            ],
            else_: Vec::new(),
        };

        m.body.stmts = vec![
            Stmt::Declare {
                local: LocalId(0),
                init: Some(call_min),
            },
            loop_min,
            impure_loop,
        ];
        cls.members.push(MemberAst::Method(m));
        let mut unit = empty_kotlin_unit(ctrl_cid, vec![cls], ConcatMode::Indy);
        let sigs = UnitSignatures::default();
        let lift = |mid| plan_util::lift_method(program, mid);
        let facts = UnitFacts {
            program,
            plan,
            sigs: &sigs,
            methods: &[],
            lift_other: &lift,
            unit: UnitId(0),
        };
        assert!(!run_passes(&["counted loop"], &mut unit, &facts));
    });
}

#[test]
fn fix_non_null_cast_does_not_short_circuit_and_param_expr_checks_sound() {
    with_planned_fixture("kotlin-runtime.dex", |program, plan, planned| {
        let sym = program.symbols();
        let str_ty = sym.lookup_type("Ljava/lang/String;").unwrap();
        let str_jty = JType::class(str_ty);
        let obj_ty = program.object_type();
        let obj_jty = JType::class(obj_ty);
        let late_ty = sym.lookup_type("Lfx/kotlin/runtime/Late;").unwrap();
        let late_cid = program.class_id(late_ty).unwrap();
        let set_name_id = find_method(program, "Lfx/kotlin/runtime/Late;", "setName");
        let get_name_id = find_method(program, "Lfx/kotlin/runtime/Late;", "getName");
        let param_check_m = planned
            .program
            .runtime()
            .methods(RuntimeRole::CheckNotNullParameter)[0];
        let expr_check_m = planned
            .program
            .runtime()
            .methods(RuntimeRole::CheckNotNullExpressionValue)[0];
        let cnm_m = planned
            .program
            .runtime()
            .methods(RuntimeRole::CheckNotNullMessage)[0];
        let to_string_m = sym
            .lookup_proto_desc("()Ljava/lang/String;")
            .and_then(|p| sym.lookup_method(obj_ty, "toString", p))
            .unwrap();

        let mut cls = ClassAst::new(late_cid, late_ty, AccessFlags::PUBLIC);
        let mut m = MethodAst::new(
            set_name_id,
            MethodKind::Instance,
            AccessFlags::PUBLIC,
            JType::VOID,
        );
        m.params = vec![JParam {
            local: LocalId(0),
            annotations: Vec::new(),
        }];
        m.body.locals = vec![
            make_local(str_jty.clone(), LocalRole::Param), // 0: p
            make_local(JType::BOOLEAN, LocalRole::Var),    // 1: flag
            make_local(obj_jty.clone(), LocalRole::Var),   // 2: x
            make_local(str_jty.clone(), LocalRole::Var),   // 3: reassigned var
            make_local(str_jty.clone(), LocalRole::Var),   // 4: kotlin non-null callee result
        ];
        m.body.stmts = vec![
            // Refused leading check (effectful non-param) followed by valid param check:
            // must stop and NOT delete the second check!
            Stmt::Expr(Expr::synth(
                ExprKind::Call {
                    recv: None,
                    target: InvokeTarget::Method(param_check_m),
                    kind: InvokeKind::Static,
                    type_args: Vec::new(),
                    args: vec![
                        Expr::synth(
                            ExprKind::Call {
                                recv: Some(Box::new(Expr::synth(
                                    ExprKind::This,
                                    JType::class(late_ty),
                                ))),
                                target: InvokeTarget::Method(get_name_id),
                                kind: InvokeKind::Virtual,
                                type_args: Vec::new(),
                                args: Vec::new(),
                            },
                            str_jty.clone(),
                        ),
                        Expr::lit(Literal::Str(JString::from("side")), str_jty.clone()),
                    ],
                },
                JType::VOID,
            )),
            Stmt::Expr(Expr::synth(
                ExprKind::Call {
                    recv: None,
                    target: InvokeTarget::Method(param_check_m),
                    kind: InvokeKind::Static,
                    type_args: Vec::new(),
                    args: vec![
                        Expr::local(LocalId(0), str_jty.clone()),
                        Expr::lit(Literal::Str(JString::from("name")), str_jty.clone()),
                    ],
                },
                JType::VOID,
            )),
            // Non-null cast before `flag && ((String) x) != null` — must NOT move into RHS of &&!
            Stmt::Expr(Expr::synth(
                ExprKind::Call {
                    recv: None,
                    target: InvokeTarget::Method(cnm_m),
                    kind: InvokeKind::Static,
                    type_args: Vec::new(),
                    args: vec![
                        Expr::local(LocalId(2), obj_jty.clone()),
                        Expr::lit(
                            Literal::Str(JString::from(
                                "null cannot be cast to non-null type kotlin.String",
                            )),
                            str_jty.clone(),
                        ),
                    ],
                },
                JType::VOID,
            )),
            Stmt::If {
                cond: Expr::synth(
                    ExprKind::Binary {
                        op: JBinOp::CondAnd,
                        l: Box::new(Expr::local(LocalId(1), JType::BOOLEAN)),
                        r: Box::new(Expr::synth(
                            ExprKind::Binary {
                                op: JBinOp::Ne,
                                l: Box::new(Expr::synth(
                                    ExprKind::Cast {
                                        ty: str_jty.clone(),
                                        e: Box::new(Expr::local(LocalId(2), obj_jty.clone())),
                                    },
                                    str_jty.clone(),
                                )),
                                r: Box::new(Expr::lit(Literal::Null, JType::Null)),
                            },
                            JType::BOOLEAN,
                        )),
                    },
                    JType::BOOLEAN,
                ),
                then: Vec::new(),
                else_: Vec::new(),
            },
            // Expression check on a reassigned var — must be refused!
            Stmt::Declare {
                local: LocalId(3),
                init: Some(Expr::synth(
                    ExprKind::Call {
                        recv: Some(Box::new(Expr::local(LocalId(2), obj_jty.clone()))),
                        target: InvokeTarget::Method(to_string_m),
                        kind: InvokeKind::Virtual,
                        type_args: Vec::new(),
                        args: Vec::new(),
                    },
                    str_jty.clone(),
                )),
            },
            Stmt::Expr(Expr::synth(
                ExprKind::Call {
                    recv: None,
                    target: InvokeTarget::Method(expr_check_m),
                    kind: InvokeKind::Static,
                    type_args: Vec::new(),
                    args: vec![
                        Expr::local(LocalId(3), str_jty.clone()),
                        Expr::lit(
                            Literal::Str(JString::from("toString(...)")),
                            str_jty.clone(),
                        ),
                    ],
                },
                JType::VOID,
            )),
            Stmt::Expr(Expr::synth(
                ExprKind::Assign {
                    target: Box::new(Expr::local(LocalId(3), str_jty.clone())),
                    op: None,
                    value: Box::new(Expr::lit(
                        Literal::Str(JString::from("other")),
                        str_jty.clone(),
                    )),
                },
                str_jty.clone(),
            )),
            // Expression check after a Kotlin non-null callee (`Late.getName(): String`) — must be refused!
            Stmt::Declare {
                local: LocalId(4),
                init: Some(Expr::synth(
                    ExprKind::Call {
                        recv: Some(Box::new(Expr::synth(ExprKind::This, JType::class(late_ty)))),
                        target: InvokeTarget::Method(get_name_id),
                        kind: InvokeKind::Virtual,
                        type_args: Vec::new(),
                        args: Vec::new(),
                    },
                    str_jty.clone(),
                )),
            },
            Stmt::Expr(Expr::synth(
                ExprKind::Call {
                    recv: None,
                    target: InvokeTarget::Method(expr_check_m),
                    kind: InvokeKind::Static,
                    type_args: Vec::new(),
                    args: vec![
                        Expr::local(LocalId(4), str_jty.clone()),
                        Expr::lit(Literal::Str(JString::from("getName(...)")), str_jty.clone()),
                    ],
                },
                JType::VOID,
            )),
        ];
        cls.members.push(MemberAst::Method(m));
        let mut unit = empty_kotlin_unit(late_cid, vec![cls], ConcatMode::Indy);
        let sigs = UnitSignatures::default();
        let lift = |mid| plan_util::lift_method(program, mid);
        let facts = UnitFacts {
            program,
            plan,
            sigs: &sigs,
            methods: &[],
            lift_other: &lift,
            unit: UnitId(0),
        };
        assert!(!run_passes(
            &["parameter check", "non-null cast", "expression check"],
            &mut unit,
            &facts
        ));
        let MemberAst::Method(m_after) = &unit.classes[0].members[0] else {
            panic!("expected method");
        };
        // Both parameter checks stayed intact.
        assert_eq!(m_after.body.stmts.len(), 9);
        assert!(has_refusal_containing(
            &m_after.kotlin_log,
            "expression check",
            "single-assignment"
        ));
        assert!(has_refusal_containing(
            &m_after.kotlin_log,
            "expression check",
            "already non-null"
        ));
    });
}

#[test]
fn fix_smart_cast_invalidates_after_diverging_if_while_break_and_when_expr() {
    with_planned_fixture("kotlin-basics.dex", |program, plan, _planned| {
        let sym = program.symbols();
        let str_ty = sym.lookup_type("Ljava/lang/String;").unwrap();
        let str_jty = JType::class(str_ty);
        let obj_ty = program.object_type();
        let obj_jty = JType::class(obj_ty);
        let acct_ty = sym.lookup_type("Lfx/kotlin/basics/Account;").unwrap();
        let acct_cid = program.class_id(acct_ty).unwrap();
        let m_id = find_method(program, "Lfx/kotlin/basics/Account;", "getLabel");

        let cast_x_to_str = || {
            Stmt::Expr(Expr::synth(
                ExprKind::Cast {
                    ty: str_jty.clone(),
                    e: Box::new(Expr::local(LocalId(0), obj_jty.clone())),
                },
                str_jty.clone(),
            ))
        };
        let mut cls = ClassAst::new(acct_cid, acct_ty, AccessFlags::PUBLIC);
        let mut m = MethodAst::new(m_id, MethodKind::Instance, AccessFlags::PUBLIC, JType::VOID);
        m.body.locals = vec![
            make_local(obj_jty.clone(), LocalRole::Var),  // 0: x
            make_local(JType::BOOLEAN, LocalRole::Param), // 1: abort
        ];
        m.body.stmts = vec![
            // 1. Diverging `then`, but `else_` reassigns `x` -> cast after `if` must NOT be stripped!
            Stmt::If {
                cond: Expr::synth(
                    ExprKind::Unary {
                        op: JUnOp::Not,
                        e: Box::new(Expr::synth(
                            ExprKind::InstanceOf {
                                e: Box::new(Expr::local(LocalId(0), obj_jty.clone())),
                                ty: str_jty.clone(),
                            },
                            JType::BOOLEAN,
                        )),
                    },
                    JType::BOOLEAN,
                ),
                then: vec![Stmt::Return(None)],
                else_: vec![Stmt::Expr(Expr::synth(
                    ExprKind::Assign {
                        target: Box::new(Expr::local(LocalId(0), obj_jty.clone())),
                        op: None,
                        value: Box::new(Expr::lit(Literal::Null, JType::Null)),
                    },
                    obj_jty.clone(),
                ))],
            },
            cast_x_to_str(),
            // 2. `while (x !is String) { if (abort) break }` -> cast after `while` must NOT be stripped!
            Stmt::While {
                cond: Expr::synth(
                    ExprKind::Unary {
                        op: JUnOp::Not,
                        e: Box::new(Expr::synth(
                            ExprKind::InstanceOf {
                                e: Box::new(Expr::local(LocalId(0), obj_jty.clone())),
                                ty: str_jty.clone(),
                            },
                            JType::BOOLEAN,
                        )),
                    },
                    JType::BOOLEAN,
                ),
                body: vec![Stmt::If {
                    cond: Expr::local(LocalId(1), JType::BOOLEAN),
                    then: vec![Stmt::Break(None)],
                    else_: Vec::new(),
                }],
                label: None,
            },
            cast_x_to_str(),
            // 3. `if (x is String) { when { abort -> x = null }; (String) x }` -> must NOT be stripped!
            Stmt::If {
                cond: Expr::synth(
                    ExprKind::InstanceOf {
                        e: Box::new(Expr::local(LocalId(0), obj_jty.clone())),
                        ty: str_jty.clone(),
                    },
                    JType::BOOLEAN,
                ),
                then: vec![
                    Stmt::Expr(Expr::synth(
                        ExprKind::When(Box::new(WhenExpr {
                            subject: None,
                            arms: vec![WhenArm {
                                conds: vec![WhenCond::Value(Expr::local(
                                    LocalId(1),
                                    JType::BOOLEAN,
                                ))],
                                body: KBlock::stmts(vec![Stmt::Expr(Expr::synth(
                                    ExprKind::Assign {
                                        target: Box::new(Expr::local(LocalId(0), obj_jty.clone())),
                                        op: None,
                                        value: Box::new(Expr::lit(Literal::Null, JType::Null)),
                                    },
                                    obj_jty.clone(),
                                ))]),
                            }],
                            else_: None,
                            origin: WhenOrigin::Chain,
                            exhaustive: None,
                        })),
                        JType::VOID,
                    )),
                    cast_x_to_str(),
                ],
                else_: Vec::new(),
            },
        ];
        cls.members.push(MemberAst::Method(m));
        let mut unit = empty_kotlin_unit(acct_cid, vec![cls], ConcatMode::Indy);
        let sigs = UnitSignatures::default();
        let lift = |mid| plan_util::lift_method(program, mid);
        let facts = UnitFacts {
            program,
            plan,
            sigs: &sigs,
            methods: &[],
            lift_other: &lift,
            unit: UnitId(0),
        };
        assert!(!run_passes(&["smart cast"], &mut unit, &facts));
    });
}

#[test]
fn fix_safe_call_widening_and_elvis_reassigned_and_explicit_type_temp() {
    with_planned_fixture("kotlin-basics.dex", |program, plan, _planned| {
        let sym = program.symbols();
        let str_ty = sym.lookup_type("Ljava/lang/String;").unwrap();
        let str_jty = JType::class(str_ty);
        let int_box_ty = sym.lookup_type("Ljava/lang/Integer;").unwrap();
        let int_value_of = sym
            .lookup_proto_desc("(I)Ljava/lang/Integer;")
            .and_then(|p| sym.lookup_method(int_box_ty, "valueOf", p))
            .unwrap();
        let acct_ty = sym.lookup_type("Lfx/kotlin/basics/Account;").unwrap();
        let acct_cid = program.class_id(acct_ty).unwrap();
        let get_name_m = find_method(program, "Lfx/kotlin/basics/Account;", "getLabel");

        let mut cls = ClassAst::new(acct_cid, acct_ty, AccessFlags::PUBLIC);
        let mut m = MethodAst::new(
            get_name_m,
            MethodKind::Instance,
            AccessFlags::PUBLIC,
            str_jty.clone(),
        );
        let mut explicit_tmp = make_local(str_jty.clone(), LocalRole::Var);
        explicit_tmp.kotlin = Some(KLocal {
            ty: KType::not_null(str_jty.clone()),
            null: KNull::NotNull,
            explicit_type: true,
        });
        m.body.locals = vec![
            make_local(str_jty.clone(), LocalRole::Param), // 0: a
            make_local(str_jty.clone(), LocalRole::Var),   // 1: reassigned x
            explicit_tmp,                                  // 2: explicit_type temp
        ];
        // 1. SafeCall: `a != null ? Integer.valueOf(a.getByte(): Byte) : null` must NOT unwrap!
        let bad_widening = Expr::synth(
            ExprKind::Cond {
                c: Box::new(Expr::synth(
                    ExprKind::Binary {
                        op: JBinOp::Ne,
                        l: Box::new(Expr::local(LocalId(0), str_jty.clone())),
                        r: Box::new(Expr::lit(Literal::Null, JType::Null)),
                    },
                    JType::BOOLEAN,
                )),
                t: Box::new(Expr::synth(
                    ExprKind::Call {
                        recv: None,
                        target: InvokeTarget::Method(int_value_of),
                        kind: InvokeKind::Static,
                        type_args: Vec::new(),
                        args: vec![Expr::synth(
                            ExprKind::Call {
                                recv: Some(Box::new(Expr::local(LocalId(0), str_jty.clone()))),
                                target: InvokeTarget::Method(get_name_m),
                                kind: InvokeKind::Virtual,
                                type_args: Vec::new(),
                                args: Vec::new(),
                            },
                            JType::BYTE, // mismatched primitive width vs Integer.valueOf(I)!
                        )],
                    },
                    JType::class(int_box_ty),
                )),
                e: Box::new(Expr::lit(Literal::Null, JType::Null)),
            },
            JType::class(int_box_ty),
        );
        m.body.stmts = vec![
            Stmt::Expr(bad_widening),
            // 2. Elvis form 1 on reassigned `var x`: must NOT narrow `x` via `?: return`!
            Stmt::Declare {
                local: LocalId(1),
                init: Some(Expr::local(LocalId(0), str_jty.clone())),
            },
            Stmt::If {
                cond: Expr::synth(
                    ExprKind::Binary {
                        op: JBinOp::Eq,
                        l: Box::new(Expr::local(LocalId(1), str_jty.clone())),
                        r: Box::new(Expr::lit(Literal::Null, JType::Null)),
                    },
                    JType::BOOLEAN,
                ),
                then: vec![Stmt::Return(Some(Expr::lit(
                    Literal::Str(JString::from("")),
                    str_jty.clone(),
                )))],
                else_: Vec::new(),
            },
            Stmt::Expr(Expr::synth(
                ExprKind::Assign {
                    target: Box::new(Expr::local(LocalId(1), str_jty.clone())),
                    op: None,
                    value: Box::new(Expr::lit(Literal::Null, JType::Null)),
                },
                str_jty.clone(),
            )),
            // 3. Elvis temp inlining on `explicit_type: true` local: must NOT inline!
            Stmt::Declare {
                local: LocalId(2),
                init: Some(Expr::local(LocalId(0), str_jty.clone())),
            },
            Stmt::Return(Some(Expr::synth(
                ExprKind::Elvis {
                    value: Box::new(Expr::local(LocalId(2), str_jty.clone())),
                    default: Box::new(ElvisDefault::Expr(Expr::lit(
                        Literal::Str(JString::from("d")),
                        str_jty.clone(),
                    ))),
                },
                str_jty.clone(),
            ))),
        ];
        cls.members.push(MemberAst::Method(m));
        let mut unit = empty_kotlin_unit(acct_cid, vec![cls], ConcatMode::Indy);
        let sigs = UnitSignatures::default();
        let lift = |mid| plan_util::lift_method(program, mid);
        let facts = UnitFacts {
            program,
            plan,
            sigs: &sigs,
            methods: &[],
            lift_other: &lift,
            unit: UnitId(0),
        };
        assert!(!run_passes(&["safe call", "elvis"], &mut unit, &facts));
    });
}

#[test]
fn fix_template_mode_mismatch_explicit_sb_and_nested_concat_order() {
    with_planned_fixture("kotlin-strings.dex", |program, plan, _planned| {
        let sym = program.symbols();
        let str_ty = sym.lookup_type("Ljava/lang/String;").unwrap();
        let str_jty = JType::class(str_ty);
        let sb_ty = sym.lookup_type("Ljava/lang/StringBuilder;").unwrap();
        let sb_jty = JType::class(sb_ty);
        let append_str = sym
            .lookup_proto_desc("(Ljava/lang/String;)Ljava/lang/StringBuilder;")
            .and_then(|p| sym.lookup_method(sb_ty, "append", p))
            .unwrap();
        let item_ty = sym.lookup_type("Lfx/kotlin/strings/Item;").unwrap();
        let item_cid = program.class_id(item_ty).unwrap();
        let m_id = find_method(program, "Lfx/kotlin/strings/Item;", "toString");

        let mut cls = ClassAst::new(item_cid, item_ty, AccessFlags::PUBLIC);
        let mut m = MethodAst::new(
            m_id,
            MethodKind::Instance,
            AccessFlags::PUBLIC,
            str_jty.clone(),
        );
        m.body.locals = vec![make_local(sb_jty.clone(), LocalRole::Param)];

        let sb_append_y = Expr::synth(
            ExprKind::Call {
                recv: Some(Box::new(Expr::local(LocalId(0), sb_jty.clone()))),
                target: InvokeTarget::Method(append_str),
                kind: InvokeKind::Virtual,
                type_args: Vec::new(),
                args: vec![Expr::lit(Literal::Str(JString::from("y")), str_jty.clone())],
            },
            sb_jty.clone(),
        );

        // 1. Mode-dependent chain (`"" + sb + sb.append("y")`) with unconfirmed IR mode ->
        // must NOT stay `Binary(Add)` and must NOT fold to template; emits explicit StringBuilder `KCall`!
        let mode_dep = Expr::synth(
            ExprKind::Binary {
                op: JBinOp::Add,
                l: Box::new(Expr::synth(
                    ExprKind::Binary {
                        op: JBinOp::Add,
                        l: Box::new(Expr::lit(Literal::Str(JString::from("")), str_jty.clone())),
                        r: Box::new(Expr::local(LocalId(0), sb_jty.clone())),
                    },
                    str_jty.clone(),
                )),
                r: Box::new(sb_append_y.clone()),
            },
            str_jty.clone(),
        );

        // 2. Nested `("" + sb) + ("" + sb.append("y"))` -> outer left operand is separate `String`
        // template `"$sb"` (evaluated before `sb.append("y")`), so inner template MUST NOT flatten
        // into the outer template!
        let nested = Expr::synth(
            ExprKind::Binary {
                op: JBinOp::Add,
                l: Box::new(Expr::synth(
                    ExprKind::Binary {
                        op: JBinOp::Add,
                        l: Box::new(Expr::lit(Literal::Str(JString::from("")), str_jty.clone())),
                        r: Box::new(Expr::local(LocalId(0), sb_jty.clone())),
                    },
                    str_jty.clone(),
                )),
                r: Box::new(Expr::synth(
                    ExprKind::Binary {
                        op: JBinOp::Add,
                        l: Box::new(Expr::lit(Literal::Str(JString::from("")), str_jty.clone())),
                        r: Box::new(sb_append_y),
                    },
                    str_jty.clone(),
                )),
            },
            str_jty.clone(),
        );

        m.body.stmts = vec![Stmt::Expr(mode_dep), Stmt::Return(Some(nested))];
        cls.members.push(MemberAst::Method(m));
        let mut unit = empty_kotlin_unit(item_cid, vec![cls], ConcatMode::Indy);
        let sigs = UnitSignatures::default();
        let lift = |mid| plan_util::lift_method(program, mid);
        let facts = UnitFacts {
            program,
            plan,
            sigs: &sigs,
            methods: &[],
            lift_other: &lift,
            unit: UnitId(0),
        };
        assert!(run_passes(&["template"], &mut unit, &facts));
        let MemberAst::Method(m_after) = &unit.classes[0].members[0] else {
            panic!("expected method");
        };
        // First statement must be an explicit `KCall` (`StringBuilder().append(..).toString()`), NOT `Binary(Add)` or `StringTemplate`!
        assert!(
            matches!(
                &m_after.body.stmts[0],
                Stmt::Expr(Expr {
                    kind: ExprKind::KCall(_),
                    ..
                })
            ),
            "expected explicit StringBuilder KCall chain, got {:?}",
            m_after.body.stmts[0]
        );
        // Second statement: `("" + sb)` must NOT have been flattened past `sb.append("y")`!
        // Because `("" + sb)` becomes `StringTemplate([Expr(sb)])` (which has `String` type -> immutable)
        // and the outer template is allowed, its first expr part must still be the nested `StringTemplate`
        // (never raw `Local(0)` directly in the outer template).
        let Stmt::Return(Some(Expr {
            kind: ExprKind::StringTemplate(parts),
            ..
        })) = &m_after.body.stmts[1]
        else {
            panic!(
                "expected outer StringTemplate, got {:?}",
                m_after.body.stmts[1]
            );
        };
        assert!(
            matches!(
                parts.first(),
                Some(TemplatePart::Expr(Expr {
                    kind: ExprKind::StringTemplate(_),
                    ..
                }))
            ),
            "inner mutable template must stay nested, got {parts:?}"
        );
    });
}

#[test]
fn fix_when_overlong_chains_not_truncated_and_type_int_string_exhaustive_exactness() {
    with_planned_fixture("kotlin-control.dex", |program, plan, _planned| {
        let sym = program.symbols();
        let ctrl_ty = sym.lookup_type("Lfx/kotlin/control/ControlKt;").unwrap();
        let ctrl_cid = program.class_id(ctrl_ty).unwrap();
        let str_ty = sym.lookup_type("Ljava/lang/String;").unwrap();
        let str_jty = JType::class(str_ty);
        let obj_ty = program.object_type();
        let expr_ty = sym.lookup_type("Lfx/kotlin/control/Expr;").unwrap();
        let num_ty = sym.lookup_type("Lfx/kotlin/control/Expr$Num;").unwrap();
        let color_ty = sym.lookup_type("Lfx/kotlin/control/Day;").unwrap();
        let color_red = program
            .class(color_ty)
            .unwrap()
            .fields
            .iter()
            .find(|f| f.is_static && f.access.is_enum())
            .unwrap()
            .id;
        let eval_id = find_method(program, "Lfx/kotlin/control/ControlKt;", "eval");
        let hash_m = sym
            .lookup_proto_desc("()I")
            .and_then(|p| sym.lookup_method(str_ty, "hashCode", p))
            .unwrap();
        let eq_m = sym
            .lookup_proto_desc("(Ljava/lang/Object;)Z")
            .and_then(|p| sym.lookup_method(str_ty, "equals", p))
            .unwrap();

        // Build a 66-arm subject-less `if / else if ... else` chain: must NOT be silently truncated!
        let mut chain = vec![Stmt::Return(Some(Expr::lit(Literal::Int(999), JType::INT)))];
        for k in (0..66).rev() {
            chain = vec![Stmt::If {
                cond: Expr::synth(
                    ExprKind::Binary {
                        op: JBinOp::Eq,
                        l: Box::new(Expr::local(LocalId(0), JType::INT)),
                        r: Box::new(Expr::lit(Literal::Int(k), JType::INT)),
                    },
                    JType::BOOLEAN,
                ),
                then: vec![Stmt::Return(Some(Expr::lit(Literal::Int(k), JType::INT)))],
                else_: chain,
            }];
        }
        let overlong_if = chain.pop().unwrap();

        // TypeWhen with `x === Color.RED` (non-object static field): must NOT convert `===` to `==`!
        let bad_type_if = Stmt::If {
            cond: Expr::synth(
                ExprKind::InstanceOf {
                    e: Box::new(Expr::local(LocalId(1), JType::class(expr_ty))),
                    ty: JType::class(num_ty),
                },
                JType::BOOLEAN,
            ),
            then: vec![Stmt::Return(Some(Expr::lit(Literal::Int(1), JType::INT)))],
            else_: vec![Stmt::If {
                cond: Expr::synth(
                    ExprKind::Binary {
                        op: JBinOp::Eq,
                        l: Box::new(Expr::local(LocalId(1), JType::class(expr_ty))),
                        r: Box::new(Expr::synth(
                            ExprKind::Field {
                                obj: None,
                                field: color_red,
                            },
                            JType::class(color_ty),
                        )),
                    },
                    JType::BOOLEAN,
                ),
                then: vec![Stmt::Return(Some(Expr::lit(Literal::Int(2), JType::INT)))],
                else_: Vec::new(),
            }],
        };

        // StringWhen: bucket whose `then` falls through to trailing `bar(); break;` -> must refuse!
        let bad_string_sw = Stmt::Switch {
            subject: Expr::synth(
                ExprKind::Call {
                    recv: Some(Box::new(Expr::local(LocalId(2), str_jty.clone()))),
                    target: InvokeTarget::Method(hash_m),
                    kind: InvokeKind::Virtual,
                    type_args: Vec::new(),
                    args: Vec::new(),
                },
                JType::INT,
            ),
            cases: vec![Case {
                labels: vec![CaseLabel::Lit(Literal::Int(97))],
                is_default: false,
                body: vec![
                    Stmt::If {
                        cond: Expr::synth(
                            ExprKind::Call {
                                recv: Some(Box::new(Expr::local(LocalId(2), str_jty.clone()))),
                                target: InvokeTarget::Method(eq_m),
                                kind: InvokeKind::Virtual,
                                type_args: Vec::new(),
                                args: vec![Expr::lit(
                                    Literal::Str(JString::from("a")),
                                    str_jty.clone(),
                                )],
                            },
                            JType::BOOLEAN,
                        ),
                        // No break/return/throw here -> falls through to `return 2`!
                        then: vec![Stmt::Expr(Expr::lit(Literal::Int(1), JType::INT))],
                        else_: Vec::new(),
                    },
                    Stmt::Return(Some(Expr::lit(Literal::Int(2), JType::INT))),
                ],
            }],
        };

        // StringWhen on nullable `LocalId(2)`: valid `hashCode()` switch MUST wrap subject in `!!`!
        let nullable_string_sw = Stmt::Switch {
            subject: Expr::synth(
                ExprKind::Call {
                    recv: Some(Box::new(Expr::local(LocalId(2), str_jty.clone()))),
                    target: InvokeTarget::Method(hash_m),
                    kind: InvokeKind::Virtual,
                    type_args: Vec::new(),
                    args: Vec::new(),
                },
                JType::INT,
            ),
            cases: vec![Case {
                labels: vec![CaseLabel::Lit(Literal::Int(97))],
                is_default: false,
                body: vec![Stmt::If {
                    cond: Expr::synth(
                        ExprKind::Call {
                            recv: Some(Box::new(Expr::local(LocalId(2), str_jty.clone()))),
                            target: InvokeTarget::Method(eq_m),
                            kind: InvokeKind::Virtual,
                            type_args: Vec::new(),
                            args: vec![Expr::lit(
                                Literal::Str(JString::from("a")),
                                str_jty.clone(),
                            )],
                        },
                        JType::BOOLEAN,
                    ),
                    then: vec![Stmt::Return(Some(Expr::lit(Literal::Int(1), JType::INT)))],
                    else_: Vec::new(),
                }],
            }],
        };

        // WhenOnInt on `Byte` subject: must refuse (no `IntRange.contains(Byte)` in Kotlin)!
        let byte_if = Stmt::If {
            cond: Expr::synth(
                ExprKind::Binary {
                    op: JBinOp::Eq,
                    l: Box::new(Expr::local(LocalId(3), JType::BYTE)),
                    r: Box::new(Expr::lit(Literal::Int(1), JType::INT)),
                },
                JType::BOOLEAN,
            ),
            then: vec![Stmt::Return(Some(Expr::lit(Literal::Int(1), JType::INT)))],
            else_: vec![Stmt::If {
                cond: Expr::synth(
                    ExprKind::Binary {
                        op: JBinOp::Eq,
                        l: Box::new(Expr::local(LocalId(3), JType::BYTE)),
                        r: Box::new(Expr::lit(Literal::Int(2), JType::INT)),
                    },
                    JType::BOOLEAN,
                ),
                then: vec![Stmt::Return(Some(Expr::lit(Literal::Int(2), JType::INT)))],
                else_: vec![Stmt::If {
                    cond: Expr::synth(
                        ExprKind::Binary {
                            op: JBinOp::Eq,
                            l: Box::new(Expr::local(LocalId(3), JType::BYTE)),
                            r: Box::new(Expr::lit(Literal::Int(3), JType::INT)),
                        },
                        JType::BOOLEAN,
                    ),
                    then: vec![Stmt::Return(Some(Expr::lit(Literal::Int(3), JType::INT)))],
                    else_: Vec::new(),
                }],
            }],
        };

        let mut cls = ClassAst::new(ctrl_cid, ctrl_ty, AccessFlags::PUBLIC);
        let mut m = MethodAst::new(eval_id, MethodKind::Static, AccessFlags::PUBLIC, JType::INT);
        let mut nullable_s = make_local(str_jty.clone(), LocalRole::Var);
        nullable_s.kotlin = Some(KLocal {
            ty: KType::nullable(str_jty.clone()),
            null: KNull::Nullable,
            explicit_type: false,
        });
        m.body.locals = vec![
            make_local(JType::INT, LocalRole::Var),
            make_local(JType::class(expr_ty), LocalRole::Var),
            nullable_s,
            make_local(JType::BYTE, LocalRole::Var),
            make_local(JType::class(obj_ty), LocalRole::Var),
        ];
        m.body.stmts = vec![
            overlong_if,
            bad_type_if,
            bad_string_sw,
            nullable_string_sw,
            byte_if,
        ];
        cls.members.push(MemberAst::Method(m));
        let mut unit = empty_kotlin_unit(ctrl_cid, vec![cls], ConcatMode::Indy);
        let sigs = UnitSignatures::default();
        let lift = |mid| plan_util::lift_method(program, mid);
        let facts = UnitFacts {
            program,
            plan,
            sigs: &sigs,
            methods: &[],
            lift_other: &lift,
            unit: UnitId(0),
        };
        assert!(run_passes(
            &[
                "string when",
                "type when",
                "subject-less when",
                "when on Int",
            ],
            &mut unit,
            &facts
        ));
        let MemberAst::Method(m_after) = &unit.classes[0].members[0] else {
            panic!("expected method");
        };
        // 66-arm chain stayed `Stmt::If` (not truncated!).
        assert!(matches!(&m_after.body.stmts[0], Stmt::If { .. }));
        // TypeWhen with `=== Color.RED` stayed `Stmt::If`!
        assert!(matches!(&m_after.body.stmts[1], Stmt::If { .. }));
        // StringWhen with fallthrough `then` was refused by `string when` (may be printed by
        // `when on Int` as `when (s.hashCode())` preserving both statements, never `StringHash`)!
        assert!(
            !matches!(
                &m_after.body.stmts[2],
                Stmt::Expr(Expr {
                    kind: ExprKind::When(w),
                    ..
                }) if w.origin == WhenOrigin::StringHash
            ),
            "fallthrough string hash bucket must not become WhenOrigin::StringHash: {:?}",
            m_after.body.stmts[2]
        );
        // Valid nullable StringWhen folded with `s!!` (`ExprKind::NotNull`)!
        let Stmt::Expr(Expr {
            kind: ExprKind::When(w),
            ..
        }) = &m_after.body.stmts[3]
        else {
            panic!("expected When for nullable string switch");
        };
        assert!(matches!(
            w.subject.as_ref().map(|s| &s.e.kind),
            Some(ExprKind::NotNull(_))
        ));
        // Byte comparison chain was NOT turned into `WhenOnInt` (though subject-less when may fold it).
        if let Stmt::Expr(Expr {
            kind: ExprKind::When(wb),
            ..
        }) = &m_after.body.stmts[4]
        {
            assert!(
                wb.subject.is_none(),
                "Byte subject must not become WhenOnInt"
            );
        }
    });
}

#[test]
fn fix_exhaustive_when_refuses_untyped_local_and_custom_runtime_exception() {
    with_planned_fixture("kotlin-control.dex", |program, plan, _planned| {
        let sym = program.symbols();
        let ctrl_ty = sym.lookup_type("Lfx/kotlin/control/ControlKt;").unwrap();
        let ctrl_cid = program.class_id(ctrl_ty).unwrap();
        let color_ty = sym.lookup_type("Lfx/kotlin/control/Day;").unwrap();
        let nwbm_ty = sym
            .lookup_type("Lkotlin/NoWhenBranchMatchedException;")
            .unwrap();
        let rte_ty = sym
            .lookup_type("Ljava/lang/NumberFormatException;")
            .unwrap();
        let eval_id = find_method(program, "Lfx/kotlin/control/ControlKt;", "eval");
        let all_color_fields: Vec<_> = program
            .class(color_ty)
            .unwrap()
            .fields
            .iter()
            .filter(|f| f.is_static && f.access.is_enum())
            .map(|f| f.id)
            .collect();

        let make_arms = || {
            all_color_fields
                .iter()
                .map(|&f| WhenArm {
                    conds: vec![WhenCond::Value(Expr::synth(
                        ExprKind::Field {
                            obj: None,
                            field: f,
                        },
                        JType::class(color_ty),
                    ))],
                    body: KBlock::stmts(vec![Stmt::Return(Some(Expr::lit(
                        Literal::Int(1),
                        JType::INT,
                    )))]),
                })
                .collect::<Vec<_>>()
        };

        let mut cls = ClassAst::new(ctrl_cid, ctrl_ty, AccessFlags::PUBLIC);
        let mut m = MethodAst::new(eval_id, MethodKind::Static, AccessFlags::PUBLIC, JType::INT);
        let mut nn_color = make_local(JType::class(color_ty), LocalRole::Var);
        nn_color.kotlin = Some(KLocal {
            ty: KType::not_null(JType::class(color_ty)),
            null: KNull::NotNull,
            explicit_type: false,
        });
        m.body.locals = vec![
            make_local(JType::class(color_ty), LocalRole::Var), // 0: untyped (kotlin: None)
            nn_color,                                           // 1: non-null Color
        ];
        m.body.stmts = vec![
            // 1. Untyped local `LocalId(0)` without `null ->` arm: must keep `else`!
            Stmt::Expr(Expr::synth(
                ExprKind::When(Box::new(WhenExpr {
                    subject: Some(WhenSubject {
                        e: Expr::local(LocalId(0), JType::class(color_ty)),
                        binding: None,
                    }),
                    arms: make_arms(),
                    else_: Some(KBlock::stmts(vec![Stmt::Throw(Expr::synth(
                        ExprKind::New {
                            ty: JType::class(nwbm_ty),
                            outer: None,
                            ctor: None,
                            args: Vec::new(),
                            body: None,
                        },
                        JType::class(nwbm_ty),
                    ))])),
                    origin: WhenOrigin::EnumOrdinal,
                    exhaustive: None,
                })),
                JType::VOID,
            )),
            // 2. Non-null `LocalId(1)` throwing arbitrary RuntimeException subclass: must keep `else`!
            Stmt::Expr(Expr::synth(
                ExprKind::When(Box::new(WhenExpr {
                    subject: Some(WhenSubject {
                        e: Expr::local(LocalId(1), JType::class(color_ty)),
                        binding: None,
                    }),
                    arms: make_arms(),
                    else_: Some(KBlock::stmts(vec![Stmt::Throw(Expr::synth(
                        ExprKind::New {
                            ty: JType::class(rte_ty),
                            outer: None,
                            ctor: None,
                            args: Vec::new(),
                            body: None,
                        },
                        JType::class(rte_ty),
                    ))])),
                    origin: WhenOrigin::EnumOrdinal,
                    exhaustive: None,
                })),
                JType::VOID,
            )),
        ];
        cls.members.push(MemberAst::Method(m));
        let mut unit = empty_kotlin_unit(ctrl_cid, vec![cls], ConcatMode::Indy);
        let sigs = UnitSignatures::default();
        let lift = |mid| plan_util::lift_method(program, mid);
        let facts = UnitFacts {
            program,
            plan,
            sigs: &sigs,
            methods: &[],
            lift_other: &lift,
            unit: UnitId(0),
        };
        assert!(!run_passes(&["exhaustive when"], &mut unit, &facts));
    });
}

#[test]
fn fix_jvm_overloads_checks_visibility_and_skips_check_not_null_param() {
    with_planned_fixture("kotlin-special.dex", |program, plan, planned| {
        let sym = program.symbols();
        let greeter_ty = sym.lookup_type("Lfx/kotlin/special/Greeter;").unwrap();
        let greeter_cid = program.class_id(greeter_ty).unwrap();
        let str_ty = sym.lookup_type("Ljava/lang/String;").unwrap();
        let str_jty = JType::class(str_ty);

        // `Greeter.greet(name: String, suffix: String = "!", loud: Boolean = false): String`
        let greet_full = program
            .class(greeter_ty)
            .unwrap()
            .methods
            .iter()
            .find(|m| {
                sym.get_string(sym.get_method(m.id).unwrap().name) == Some("greet")
                    && sym
                        .get_proto(sym.get_method(m.id).unwrap().proto)
                        .unwrap()
                        .params
                        .len()
                        == 3
            })
            .unwrap()
            .id;
        let greet_ov2 = program
            .class(greeter_ty)
            .unwrap()
            .methods
            .iter()
            .find(|m| {
                sym.get_string(sym.get_method(m.id).unwrap().name) == Some("greet")
                    && sym
                        .get_proto(sym.get_method(m.id).unwrap().proto)
                        .unwrap()
                        .params
                        .len()
                        == 2
            })
            .unwrap()
            .id;
        let greet_ov1 = program
            .class(greeter_ty)
            .unwrap()
            .methods
            .iter()
            .find(|m| {
                sym.get_string(sym.get_method(m.id).unwrap().name) == Some("greet")
                    && sym
                        .get_proto(sym.get_method(m.id).unwrap().proto)
                        .unwrap()
                        .params
                        .len()
                        == 1
            })
            .unwrap()
            .id;
        let greet_stub = planned
            .program
            .facts()
            .default_stubs()
            .values()
            .find(|ds| ds.target == greet_full)
            .unwrap()
            .stub;
        let param_check_m = planned
            .program
            .runtime()
            .methods(RuntimeRole::CheckNotNullParameter)[0];

        let build_unit = |ov_access: AccessFlags| {
            let mut cls = ClassAst::new(greeter_cid, greeter_ty, AccessFlags::PUBLIC);
            let mut target = MethodAst::new(
                greet_full,
                MethodKind::Instance,
                AccessFlags::PUBLIC,
                str_jty.clone(),
            );
            target.params = vec![
                JParam {
                    local: LocalId(0),
                    annotations: Vec::new(),
                },
                JParam {
                    local: LocalId(1),
                    annotations: Vec::new(),
                },
                JParam {
                    local: LocalId(2),
                    annotations: Vec::new(),
                },
            ];
            target.body.locals = vec![
                make_local(str_jty.clone(), LocalRole::Param),
                make_local(str_jty.clone(), LocalRole::Param),
                make_local(JType::BOOLEAN, LocalRole::Param),
            ];
            target.kotlin = Some(Box::new(KotlinFunDecl {
                name: "greet".into(),
                modifiers: KModifiers::default(),
                type_params: Vec::new(),
                receiver: None,
                receiver_local: None,
                params: vec![
                    KParam {
                        local: LocalId(0),
                        name: "name".into(),
                        ty: KType::not_null(str_jty.clone()),
                        default: None,
                        vararg: false,
                    },
                    KParam {
                        local: LocalId(1),
                        name: "suffix".into(),
                        ty: KType::not_null(str_jty.clone()),
                        default: Some(Expr::lit(Literal::Str(JString::from("!")), str_jty.clone())),
                        vararg: false,
                    },
                    KParam {
                        local: LocalId(2),
                        name: "loud".into(),
                        ty: KType::not_null(JType::BOOLEAN),
                        default: Some(Expr::lit(Literal::Bool(false), JType::BOOLEAN)),
                        vararg: false,
                    },
                ],
                ret: KType::not_null(str_jty.clone()),
            }));
            target.body.stmts = vec![Stmt::Return(Some(Expr::local(LocalId(0), str_jty.clone())))];

            let mut stub_m = MethodAst::new(
                greet_stub,
                MethodKind::Static,
                AccessFlags::PUBLIC | AccessFlags::STATIC | AccessFlags::SYNTHETIC,
                str_jty.clone(),
            );
            stub_m.hidden = Some(HiddenReason::new(HideKind::Kotlin(
                KotlinHide::DefaultStub { target: greet_full },
            )));

            // Overload 2: `greet(name, suffix)` omitting `loud` (mask = 4), with leading checkNotNullParameter!
            let mut ov2 =
                MethodAst::new(greet_ov2, MethodKind::Instance, ov_access, str_jty.clone());
            ov2.params = vec![
                JParam {
                    local: LocalId(0),
                    annotations: Vec::new(),
                },
                JParam {
                    local: LocalId(1),
                    annotations: Vec::new(),
                },
            ];
            ov2.body.locals = vec![
                make_local(str_jty.clone(), LocalRole::Param),
                make_local(str_jty.clone(), LocalRole::Param),
            ];
            ov2.body.stmts = vec![
                Stmt::Expr(Expr::synth(
                    ExprKind::Call {
                        recv: None,
                        target: InvokeTarget::Method(param_check_m),
                        kind: InvokeKind::Static,
                        type_args: Vec::new(),
                        args: vec![
                            Expr::local(LocalId(0), str_jty.clone()),
                            Expr::lit(Literal::Str(JString::from("name")), str_jty.clone()),
                        ],
                    },
                    JType::VOID,
                )),
                Stmt::Expr(Expr::synth(
                    ExprKind::Call {
                        recv: None,
                        target: InvokeTarget::Method(param_check_m),
                        kind: InvokeKind::Static,
                        type_args: Vec::new(),
                        args: vec![
                            Expr::local(LocalId(1), str_jty.clone()),
                            Expr::lit(Literal::Str(JString::from("suffix")), str_jty.clone()),
                        ],
                    },
                    JType::VOID,
                )),
                Stmt::Return(Some(Expr::synth(
                    ExprKind::Call {
                        recv: None,
                        target: InvokeTarget::Method(greet_stub),
                        kind: InvokeKind::Static,
                        type_args: Vec::new(),
                        args: vec![
                            Expr::synth(ExprKind::This, JType::class(greeter_ty)),
                            Expr::local(LocalId(0), str_jty.clone()),
                            Expr::local(LocalId(1), str_jty.clone()),
                            Expr::lit(Literal::Bool(false), JType::BOOLEAN),
                            Expr::lit(Literal::Int(4), JType::INT),
                            Expr::lit(Literal::Null, JType::Null),
                        ],
                    },
                    str_jty.clone(),
                ))),
            ];

            // Overload 1: `greet(name)` omitting `suffix` and `loud` (mask = 6), with leading checkNotNullParameter!
            let mut ov1 =
                MethodAst::new(greet_ov1, MethodKind::Instance, ov_access, str_jty.clone());
            ov1.params = vec![JParam {
                local: LocalId(0),
                annotations: Vec::new(),
            }];
            ov1.body.locals = vec![make_local(str_jty.clone(), LocalRole::Param)];
            ov1.body.stmts = vec![
                Stmt::Expr(Expr::synth(
                    ExprKind::Call {
                        recv: None,
                        target: InvokeTarget::Method(param_check_m),
                        kind: InvokeKind::Static,
                        type_args: Vec::new(),
                        args: vec![
                            Expr::local(LocalId(0), str_jty.clone()),
                            Expr::lit(Literal::Str(JString::from("name")), str_jty.clone()),
                        ],
                    },
                    JType::VOID,
                )),
                Stmt::Return(Some(Expr::synth(
                    ExprKind::Call {
                        recv: None,
                        target: InvokeTarget::Method(greet_stub),
                        kind: InvokeKind::Static,
                        type_args: Vec::new(),
                        args: vec![
                            Expr::synth(ExprKind::This, JType::class(greeter_ty)),
                            Expr::local(LocalId(0), str_jty.clone()),
                            Expr::lit(Literal::Null, JType::Null),
                            Expr::lit(Literal::Bool(false), JType::BOOLEAN),
                            Expr::lit(Literal::Int(6), JType::INT),
                            Expr::lit(Literal::Null, JType::Null),
                        ],
                    },
                    str_jty.clone(),
                ))),
            ];

            cls.members.push(MemberAst::Method(target));
            cls.members.push(MemberAst::Method(stub_m));
            cls.members.push(MemberAst::Method(ov2));
            cls.members.push(MemberAst::Method(ov1));
            empty_kotlin_unit(greeter_cid, vec![cls], ConcatMode::Indy)
        };

        let sigs = UnitSignatures::default();
        let lift = |mid| plan_util::lift_method(program, mid);
        let facts = UnitFacts {
            program,
            plan,
            sigs: &sigs,
            methods: &[],
            lift_other: &lift,
            unit: UnitId(0),
        };

        // 1. Mismatched visibility (`private` overload for `public` target) -> must NOT hide!
        let mut unit_priv = build_unit(AccessFlags::PRIVATE);
        assert!(!run_passes(&["@JvmOverloads"], &mut unit_priv, &facts));

        // 2. Matching visibility (`public`) WITH leading `checkNotNullParameter` -> MUST match & hide!
        let mut unit_pub = build_unit(AccessFlags::PUBLIC);
        assert!(run_passes(&["@JvmOverloads"], &mut unit_pub, &facts));
        let MemberAst::Method(ov_after) = &unit_pub.classes[0].members[2] else {
            panic!("expected overload");
        };
        assert!(matches!(
            ov_after.hidden,
            Some(HiddenReason {
                why: HideKind::Kotlin(KotlinHide::JvmOverload { .. }),
                ..
            })
        ));
    });
}

#[test]
fn fix_enum_when_preserves_outer_idx_and_wraps_non_local_nullable_subject() {
    with_planned_fixture("kotlin-control.dex", |program, plan, planned| {
        let sym = program.symbols();
        let ctrl_ty = sym.lookup_type("Lfx/kotlin/control/ControlKt;").unwrap();
        let ctrl_cid = program.class_id(ctrl_ty).unwrap();
        let color_ty = sym.lookup_type("Lfx/kotlin/control/Day;").unwrap();
        let eval_id = find_method(program, "Lfx/kotlin/control/ControlKt;", "eval");
        let ordinal_m = sym
            .lookup_proto_desc("()I")
            .and_then(|p| sym.lookup_method(color_ty, "ordinal", p))
            .unwrap();
        let (&map_cid, mc) = planned
            .program
            .facts()
            .mapping_classes()
            .iter()
            .next()
            .unwrap();
        let map_field = mc.fields[0];
        let map_ty = program.get_class_by_id(map_cid).unwrap().ty;

        let mut cls = ClassAst::new(ctrl_cid, ctrl_ty, AccessFlags::PUBLIC);
        let mut m = MethodAst::new(eval_id, MethodKind::Static, AccessFlags::PUBLIC, JType::INT);
        m.body.locals = vec![
            make_local(JType::class(color_ty), LocalRole::Var), // 0: e
            make_local(JType::INT, LocalRole::Var),             // 1: idx (outer scope!)
            make_local(JType::BOOLEAN, LocalRole::Param),       // 2: cond
        ];
        // 1. Nested `if (cond) { idx = M.map[e.ordinal()]; switch (idx) { case 1: return 10; } }; return idx;`
        //    Because `idx` is read AFTER the `if`, deleting `idx = M.map[e.ordinal()]` would leave `idx` stale!
        let nested_outer_idx = Stmt::If {
            cond: Expr::local(LocalId(2), JType::BOOLEAN),
            then: vec![
                Stmt::Expr(Expr::synth(
                    ExprKind::Assign {
                        target: Box::new(Expr::local(LocalId(1), JType::INT)),
                        op: None,
                        value: Box::new(Expr::synth(
                            ExprKind::ArrayIndex {
                                arr: Box::new(Expr::synth(
                                    ExprKind::Field {
                                        obj: None,
                                        field: map_field,
                                    },
                                    JType::Array(Box::new(JType::INT)),
                                )),
                                idx: Box::new(Expr::synth(
                                    ExprKind::Call {
                                        recv: Some(Box::new(Expr::local(
                                            LocalId(0),
                                            JType::class(color_ty),
                                        ))),
                                        target: InvokeTarget::Method(ordinal_m),
                                        kind: InvokeKind::Virtual,
                                        type_args: Vec::new(),
                                        args: Vec::new(),
                                    },
                                    JType::INT,
                                )),
                            },
                            JType::INT,
                        )),
                    },
                    JType::INT,
                )),
                Stmt::Switch {
                    subject: Expr::local(LocalId(1), JType::INT),
                    cases: vec![Case {
                        labels: vec![CaseLabel::Lit(Literal::Int(1))],
                        is_default: false,
                        body: vec![Stmt::Return(Some(Expr::lit(Literal::Int(10), JType::INT)))],
                    }],
                },
            ],
            else_: Vec::new(),
        };
        // 2. Direct `switch (M.map[getColor().ordinal()])` where subject is a non-local call with
        //    unknown/nullable return type -> MUST wrap subject in `NotNull` (`!!`)!
        let non_local_subj = Expr::synth(
            ExprKind::ExternCall {
                recv: None,
                class: ctrl_ty,
                name: "getColor".into(),
                descriptor: "()Lfx/kotlin/control/Color;".into(),
                kind: InvokeKind::Static,
                type_args: Vec::new(),
                args: Vec::new(),
            },
            JType::class(color_ty),
        );
        let non_local_sw = Stmt::Switch {
            subject: Expr::synth(
                ExprKind::ArrayIndex {
                    arr: Box::new(Expr::synth(
                        ExprKind::Field {
                            obj: None,
                            field: map_field,
                        },
                        JType::Array(Box::new(JType::INT)),
                    )),
                    idx: Box::new(Expr::synth(
                        ExprKind::Call {
                            recv: Some(Box::new(non_local_subj)),
                            target: InvokeTarget::Method(ordinal_m),
                            kind: InvokeKind::Virtual,
                            type_args: Vec::new(),
                            args: Vec::new(),
                        },
                        JType::INT,
                    )),
                },
                JType::INT,
            ),
            cases: vec![Case {
                labels: vec![CaseLabel::Lit(Literal::Int(1))],
                is_default: false,
                body: vec![Stmt::Return(Some(Expr::lit(Literal::Int(20), JType::INT)))],
            }],
        };

        m.body.stmts = vec![
            Stmt::Declare {
                local: LocalId(1),
                init: Some(Expr::lit(Literal::Int(0), JType::INT)),
            },
            nested_outer_idx,
            non_local_sw,
            Stmt::Return(Some(Expr::local(LocalId(1), JType::INT))),
        ];
        cls.members.push(MemberAst::Method(m));
        let map_cls = ClassAst::new(
            map_cid,
            map_ty,
            AccessFlags::PUBLIC | AccessFlags::SYNTHETIC,
        );
        let mut unit = empty_kotlin_unit(ctrl_cid, vec![cls, map_cls], ConcatMode::Indy);
        let sigs = UnitSignatures::default();
        let lift = |mid| plan_util::lift_method(program, mid);
        let facts = UnitFacts {
            program,
            plan,
            sigs: &sigs,
            methods: &[],
            lift_other: &lift,
            unit: UnitId(0),
        };
        assert!(run_passes(&["enum when"], &mut unit, &facts));
        let MemberAst::Method(m_after) = &unit.classes[0].members[0] else {
            panic!("expected method");
        };
        // Nested `if` kept its `idx = M.map[e.ordinal()]` assignment (not deleted)!
        let Stmt::If { then, .. } = &m_after.body.stmts[1] else {
            panic!("expected If");
        };
        assert_eq!(
            then.len(),
            2,
            "outer-read idx assignment must not be deleted"
        );
        // Non-local nullable enum subject wrapped in `NotNull` (`!!`)!
        let Stmt::Expr(Expr {
            kind: ExprKind::When(w),
            ..
        }) = &m_after.body.stmts[2]
        else {
            panic!("expected When for non-local enum switch");
        };
        assert!(matches!(
            w.subject.as_ref().map(|s| &s.e.kind),
            Some(ExprKind::NotNull(_))
        ));
    });
}

#[test]
fn fix_default_constructor_refuses_when_call_uses_non_trailing_named_default() {
    with_planned_fixture("kotlin-special.dex", |program, plan, planned| {
        let sym = program.symbols();
        let greeter_ty = sym.lookup_type("Lfx/kotlin/special/Greeter;").unwrap();
        let greeter_cid = program.class_id(greeter_ty).unwrap();
        let str_ty = sym.lookup_type("Ljava/lang/String;").unwrap();
        let str_jty = JType::class(str_ty);
        let ds = planned
            .program
            .facts()
            .default_stubs()
            .values()
            .find(|d| {
                d.kind == dexrs_kotlin::DefaultStubKind::Constructor
                    && program
                        .method_def(d.target)
                        .is_some_and(|(c, _)| c.id == greeter_cid)
            })
            .copied()
            .unwrap();
        let target_id = ds.target;
        let stub_id = ds.stub;
        let caller_id = find_method(program, "Lfx/kotlin/special/Greeter;", "getGreeting");

        // Positive: a non-trailing omitted parameter prints a named argument
        // (`ExprKind::KNew`). Negative: a placeholder that is not the zero value keeps the
        // call and the stub, so the primary constructor gets no defaults.
        for positive in [true, false] {
            let omitted = if positive {
                Expr::lit(Literal::Null, JType::Null)
            } else {
                Expr::lit(Literal::Str(JString::from("x")), str_jty.clone())
            };
            let mut cls = ClassAst::new(greeter_cid, greeter_ty, AccessFlags::PUBLIC);
            cls.kotlin = Some(Box::new(KotlinClassDecl {
                kind: KClassKind::Class,
                modifiers: KModifiers::default(),
                type_params: Vec::new(),
                primary: Some(PrimaryCtor {
                    ctor: target_id,
                    visibility: dexrs_ast::KVisibility::Public,
                    params: vec![
                        KParam {
                            local: LocalId(0),
                            name: "prefix".into(),
                            ty: KType::not_null(str_jty.clone()),
                            default: None,
                            vararg: false,
                        },
                        KParam {
                            local: LocalId(1),
                            name: "suffix".into(),
                            ty: KType::not_null(JType::INT),
                            default: None,
                            vararg: false,
                        },
                    ],
                    property: vec![None, None],
                    delegation: None,
                    jvm: Vec::new(),
                }),
                supertypes: Vec::new(),
                properties: Vec::new(),
                init_order: Vec::new(),
                locals: vec![
                    make_local(str_jty.clone(), LocalRole::Param),
                    make_local(JType::INT, LocalRole::Param),
                ],
                companion: None,
            }));
            let mut m_target = MethodAst::new(
                target_id,
                MethodKind::Constructor,
                AccessFlags::PUBLIC,
                JType::VOID,
            );
            m_target.params = vec![
                JParam {
                    local: LocalId(0),
                    annotations: Vec::new(),
                },
                JParam {
                    local: LocalId(1),
                    annotations: Vec::new(),
                },
            ];
            m_target.body.locals = vec![
                make_local(str_jty.clone(), LocalRole::Param),
                make_local(JType::INT, LocalRole::Param),
            ];

            // Stub with bit 0 defaulting param 0 to "hi".
            let mut m_stub = MethodAst::new(
                stub_id,
                MethodKind::Constructor,
                AccessFlags::PUBLIC | AccessFlags::SYNTHETIC,
                JType::VOID,
            );
            m_stub.params = vec![
                JParam {
                    local: LocalId(0),
                    annotations: Vec::new(),
                },
                JParam {
                    local: LocalId(1),
                    annotations: Vec::new(),
                },
                JParam {
                    local: LocalId(2),
                    annotations: Vec::new(),
                },
                JParam {
                    local: LocalId(3),
                    annotations: Vec::new(),
                },
            ];
            m_stub.body.locals = vec![
                make_local(str_jty.clone(), LocalRole::Param),
                make_local(JType::INT, LocalRole::Param),
                make_local(JType::INT, LocalRole::Param),
                make_local(JType::class(program.object_type()), LocalRole::Param),
            ];
            m_stub.body.stmts = vec![
                Stmt::If {
                    cond: Expr::synth(
                        ExprKind::Binary {
                            op: JBinOp::Ne,
                            l: Box::new(Expr::synth(
                                ExprKind::Binary {
                                    op: JBinOp::And,
                                    l: Box::new(Expr::local(LocalId(2), JType::INT)),
                                    r: Box::new(Expr::lit(Literal::Int(1), JType::INT)),
                                },
                                JType::INT,
                            )),
                            r: Box::new(Expr::lit(Literal::Int(0), JType::INT)),
                        },
                        JType::BOOLEAN,
                    ),
                    then: vec![Stmt::Expr(Expr::synth(
                        ExprKind::Assign {
                            target: Box::new(Expr::local(LocalId(0), str_jty.clone())),
                            op: None,
                            value: Box::new(Expr::lit(
                                Literal::Str(JString::from("hi")),
                                str_jty.clone(),
                            )),
                        },
                        str_jty.clone(),
                    ))],
                    else_: Vec::new(),
                },
                Stmt::CtorCall {
                    kind: dexrs_ast::CtorKind::This,
                    outer: None,
                    ctor: Some(target_id),
                    args: vec![
                        Expr::local(LocalId(0), str_jty.clone()),
                        Expr::local(LocalId(1), JType::INT),
                    ],
                    implicit: false,
                },
            ];

            // Caller omits param 0 (mask = 1) while passing param 1 (non-trailing named ctor default!)
            // -> DefaultCallPass refuses it, so DefaultConstructorPass MUST ALSO refuse attaching
            // defaults onto `primary` (preventing Platform declaration clash)!
            let mut m_caller = MethodAst::new(
                caller_id,
                MethodKind::Static,
                AccessFlags::PUBLIC | AccessFlags::STATIC,
                JType::class(greeter_ty),
            );
            m_caller.body.stmts = vec![Stmt::Return(Some(Expr::synth(
                ExprKind::New {
                    ty: JType::class(greeter_ty),
                    outer: None,
                    ctor: Some(stub_id),
                    args: vec![
                        omitted.clone(),
                        Expr::lit(Literal::Int(7), JType::INT),
                        Expr::lit(Literal::Int(1), JType::INT),
                        Expr::lit(Literal::Null, JType::Null),
                    ],
                    body: None,
                },
                JType::class(greeter_ty),
            )))];

            cls.members.push(MemberAst::Method(m_target));
            cls.members.push(MemberAst::Method(m_stub));
            cls.members.push(MemberAst::Method(m_caller));

            let mut unit = empty_kotlin_unit(greeter_cid, vec![cls], ConcatMode::Indy);
            let sigs = UnitSignatures::default();
            let lift = |mid| plan_util::lift_method(program, mid);
            let facts = UnitFacts {
                program,
                plan,
                sigs: &sigs,
                methods: &[],
                lift_other: &lift,
                unit: UnitId(0),
            };
            let changed = run_passes(
                &["$default constructor", "$default call"],
                &mut unit,
                &facts,
            );
            if positive {
                // The omitted `prefix` prints as a named call: `Greeter(suffix = 7)`.
                assert!(changed);
                let MemberAst::Method(caller) = &unit.classes[0].members[2] else {
                    panic!("caller");
                };
                let Some(Stmt::Return(Some(Expr {
                    kind: ExprKind::KNew(n),
                    ..
                }))) = caller.body.stmts.first()
                else {
                    panic!("expected a KNew, got {:?}", caller.body.stmts);
                };
                assert_eq!(n.ctor, target_id);
                assert_eq!(n.args.len(), 1);
                assert_eq!(n.args[0].param, 1);
                assert_eq!(n.args[0].name.as_deref(), Some("times"));
                assert_eq!(n.default.as_ref().map(|d| d.stub), Some(stub_id));
                continue;
            }
            assert!(!changed);
            // Primary ctor must NOT have defaults attached while stub stays visible!
            let primary = unit.classes[0]
                .kotlin
                .as_ref()
                .unwrap()
                .primary
                .as_ref()
                .unwrap();
            assert!(primary.params.iter().all(|p| p.default.is_none()));
            assert!(has_refusal_containing(
                &unit.classes[0].kotlin_log,
                "$default constructor",
                "not rewritable"
            ));
        }
    });
}
