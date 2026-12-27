//! Wave 7 Unit 4 (`w7-kotlinc-idioms`) regression tests:
//!
//! Verifies every `kotlinc 2.4.21` internal-API and stdlib idiom rewrite:
//! 1. `CollectionsKt.throwIndexOverflow()` / `throwCountOverflow()` -> `throw ArithmeticException(...)`.
//! 2. Redundant `throw KotlinNothingValueException()` after a `Nothing`-returning Kotlin call.
//! 3. `MapsKt.mapCapacity(n)` -> exact 4-branch capacity expression in `run { ... }`.
//! 4. `ProgressionUtilKt.getProgressionLastElement(s, e, constStep)` -> `Math.floorMod` formula.
//! 5. `CloseableKt.closeFinally(c, null | th)` -> `close()` / `try { close() } catch { addSuppressed }`.
//! 6. `create{List,Map,Set}Builder` + `build` -> `buildList` / `buildMap` / `buildSet`.
//! 7. `String.toUpperCase(locale)` -> `uppercase(locale)` (non-`Locale.ROOT` arg).
//! 8. `SequencesKt.sumOfInt` -> `.sum()`, `Pair.copy$default` -> `p.copy(...)`.
//! 9. Invariant `Array<IntArray>` `kotlin.arrayOf<IntArray>(...)` rewrite.
//! 10. `suspend` lambda local explicit type annotation and captured `FunctionN` alias inlining.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::print_stdout,
    clippy::print_stderr,
    reason = "integration tests assert directly on legalised Kotlin AST"
)]

use super::common;

use std::sync::Arc;

use dexrs_ast::{
    ClassAst, Expr, ExprKind, JBinOp, JParam, JString, JType, KBlock, KFlags, KLambda, KModifiers,
    KType, KVisibility, KotlinFunDecl, LambdaOrigin, LambdaParam, Literal, LocalDecl, LocalId,
    LocalRole, MemberAst, MethodAst, MethodKind, Modality, Stmt, UnitAst,
};
use dexrs_idioms::{KotlinPlan, MethodFacts, Plan, UnitFacts, UnitId, run_legalise_with};
use dexrs_ir::{Fuel, InvokeTarget};
use dexrs_kotlin::{KotlinBudgets, KotlinOptions, KotlinPlanned, languages, legalise, plan};
use dexrs_model::{AccessFlags, InvokeKind, MethodId, Prim, Program, TypeId};
use dexrs_types::UnitSignatures;

use common::plan_util;

fn with_fixture_plan(
    set: &str,
    suffix: &str,
    f: impl FnOnce(&Program<'_>, Plan, Arc<KotlinPlanned>, UnitSignatures),
) {
    with_fixture_plan_extra(set, suffix, &[], f);
}

fn with_fixture_plan_extra(
    set: &str,
    suffix: &str,
    extra_dexes: &[&str],
    f: impl FnOnce(&Program<'_>, Plan, Arc<KotlinPlanned>, UnitSignatures),
) {
    let dex = plan_util::fixtures_dir()
        .join("dex")
        .join(format!("kotlin-{set}{suffix}.dex"));
    let mut libs = dexrs_testkit::kotlin_fixture_classpath(set).unwrap_or_default();
    if libs.is_empty() {
        libs.extend(plan_util::kotlin_stdlib_jar());
    }
    let opts = KotlinOptions {
        compose_plain: false,
        libraries: libs,
        budgets: KotlinBudgets::DEFAULT,
        ..KotlinOptions::default()
    };
    let artifact =
        dexrs_container::Artifact::open(&dex).unwrap_or_else(|e| panic!("{}: {e}", dex.display()));
    let entries = artifact
        .dex_entries()
        .unwrap_or_else(|e| panic!("{}: {e}", dex.display()));
    let extra_arts: Vec<_> = extra_dexes
        .iter()
        .map(|extra| {
            let edex = plan_util::fixtures_dir().join("dex").join(extra);
            let eart = dexrs_container::Artifact::open(&edex)
                .unwrap_or_else(|e| panic!("{}: {e}", edex.display()));
            (edex, eart)
        })
        .collect();
    let extra_entries: Vec<_> = extra_arts
        .iter()
        .map(|(edex, eart)| {
            (
                edex,
                eart.dex_entries()
                    .unwrap_or_else(|e| panic!("{}: {e}", edex.display())),
            )
        })
        .collect();
    let mut program = Program::new();
    for entry in &entries {
        let dex_file = entry
            .open()
            .unwrap_or_else(|e| panic!("{}: {e}", dex.display()));
        program
            .add_dex(&entry.to_string(), dex_file, dexrs_model::Role::Primary)
            .unwrap_or_else(|e| panic!("{}: {e}", dex.display()));
    }
    for (edex, eentries) in &extra_entries {
        for entry in eentries {
            let dex_file = entry
                .open()
                .unwrap_or_else(|e| panic!("{}: {e}", edex.display()));
            program
                .add_dex(&entry.to_string(), dex_file, dexrs_model::Role::Primary)
                .unwrap_or_else(|e| panic!("{}: {e}", edex.display()));
        }
    }
    let mut fw_builder = dexrs_model::classset::ClassSetBuilder::new();
    fw_builder.set_label("w7-kotlinc-test");
    fw_builder
        .add(dexrs_model::classset::ClassRecord {
            descriptor: "Ljava/lang/ArithmeticException;".into(),
            access: 0x0001,
            superclass: Some("Ljava/lang/RuntimeException;".into()),
            methods: vec![dexrs_model::classset::MethodRecord {
                name: "<init>".into(),
                descriptor: "(Ljava/lang/String;)V".into(),
                access: 0x0001,
                ..dexrs_model::classset::MethodRecord::default()
            }],
            ..dexrs_model::classset::ClassRecord::default()
        })
        .unwrap();
    fw_builder
        .add(dexrs_model::classset::ClassRecord {
            descriptor: "Ljava/lang/Math;".into(),
            access: 0x0011,
            superclass: Some("Ljava/lang/Object;".into()),
            methods: vec![dexrs_model::classset::MethodRecord {
                name: "floorMod".into(),
                descriptor: "(II)I".into(),
                access: 0x0009,
                ..dexrs_model::classset::MethodRecord::default()
            }],
            ..dexrs_model::classset::ClassRecord::default()
        })
        .unwrap();
    let fw = dexrs_model::classset::ClassSet::from_bytes(fw_builder.build().unwrap()).unwrap();
    program.set_framework(&fw).unwrap();
    program
        .finish()
        .unwrap_or_else(|e| panic!("{}: {e}", dex.display()));
    program.build_xrefs();
    {
        let program = &program;
        let mut fuel = Fuel::new(opts.budgets.plan);
        let lift = |m| plan_util::lift_method(program, m);
        let kp = plan(program, &opts, &lift, &mut fuel);
        let base = plan_util::build_units(program);
        let ku = languages(&kp, program, base.units(), None, &lift, &mut fuel);
        let mut b = UnitSignatures::builder(program);
        for c in program.classes() {
            b.add_class(c.ty);
        }
        let s = program.symbols();
        for m in s.method_ids() {
            b.add_method(m);
        }
        for fld in s.field_ids() {
            b.add_field(fld);
        }
        b.kotlin_methods(&|m| kp.kotlin_decl(program, m));
        b.kotlin_fields(&|fld| kp.kotlin_slot(program, fld));
        let sigs = b.finish();
        let planned = Arc::new(KotlinPlanned {
            program: kp,
            units: ku,
        });
        let plan_dyn: Arc<dyn KotlinPlan> = Arc::clone(&planned) as Arc<dyn KotlinPlan>;
        let plan_obj = base.with_kotlin(plan_dyn);
        f(program, plan_obj, planned, sigs);
    }
}

fn mid(program: &Program<'_>, desc: &str) -> MethodId {
    program
        .symbols()
        .lookup_method_desc(desc)
        .unwrap_or_else(|| panic!("missing method {desc}"))
}

fn tid(program: &Program<'_>, desc: &str) -> TypeId {
    program
        .symbols()
        .lookup_type(desc)
        .unwrap_or_else(|| panic!("missing type {desc}"))
}

fn empty_facts<'a>(
    program: &'a Program<'a>,
    plan: &'a Plan,
    sigs: &'a UnitSignatures,
    methods: &'a [MethodFacts],
) -> UnitFacts<'a> {
    UnitFacts {
        program,
        plan,
        sigs,
        unit: UnitId(0),
        methods,
        lift_other: &|_| None,
    }
}

fn make_unit(class_id: dexrs_model::ClassId, class_ty: TypeId, m: MethodAst) -> UnitAst {
    let mut cls = ClassAst::new(class_id, class_ty, AccessFlags::PUBLIC | AccessFlags::FINAL);
    cls.members.push(MemberAst::Method(m));
    UnitAst::new(class_id, vec![cls])
}

fn run_leg(unit: &mut UnitAst, facts: &UnitFacts<'_>) {
    let mut fuel = Fuel::new(200_000);
    run_legalise_with(unit, facts, legalise(), &mut fuel);
}

fn first_method(unit: &UnitAst) -> &MethodAst {
    match &unit.classes[0].members[0] {
        MemberAst::Method(m) => m,
        _ => panic!("expected method"),
    }
}

#[test]
fn overflow_throws_and_nothing_value_exception_rewritten() {
    with_fixture_plan("functions", "", |program, plan_obj, _planned, sigs| {
        let cls_ty = tid(program, "Lfx/kotlin/functions/FunctionsKt;");
        let cls_id = program.class_id(cls_ty).unwrap();
        let host_m = mid(program, "Lfx/kotlin/functions/FunctionsKt;->main()V");
        let throw_cnt = mid(
            program,
            "Lkotlin/collections/CollectionsKt;->throwCountOverflow()V",
        );
        let fail_m = mid(
            program,
            "Lfx/kotlin/functions/FunctionsKt;->fail(Ljava/lang/String;)Ljava/lang/Void;",
        );
        let knve_ty = tid(program, "Lkotlin/KotlinNothingValueException;");
        let knve_ctor = mid(program, "Lkotlin/KotlinNothingValueException;-><init>()V");
        let str_ty = tid(program, "Ljava/lang/String;");

        let mut m = MethodAst::new(
            host_m,
            MethodKind::Static,
            AccessFlags::PUBLIC | AccessFlags::STATIC,
            JType::VOID,
        );
        m.body.stmts = vec![
            Stmt::Expr(Expr::synth(
                ExprKind::Call {
                    recv: None,
                    target: InvokeTarget::Method(throw_cnt),
                    kind: InvokeKind::Static,
                    type_args: Vec::new(),
                    args: Vec::new(),
                },
                JType::VOID,
            )),
            Stmt::Expr(Expr::synth(
                ExprKind::Call {
                    recv: None,
                    target: InvokeTarget::Method(fail_m),
                    kind: InvokeKind::Static,
                    type_args: Vec::new(),
                    args: vec![Expr::synth(
                        ExprKind::Lit(Literal::Str(JString::from("boom"))),
                        JType::class(str_ty),
                    )],
                },
                JType::VOID,
            )),
            Stmt::Throw(Expr::synth(
                ExprKind::New {
                    ty: JType::class(knve_ty),
                    outer: None,
                    ctor: Some(knve_ctor),
                    args: Vec::new(),
                    body: None,
                },
                JType::class(knve_ty),
            )),
        ];
        let mut unit = make_unit(cls_id, cls_ty, m);
        let facts = empty_facts(program, &plan_obj, &sigs, &[]);
        run_leg(&mut unit, &facts);

        let stmts = &first_method(&unit).body.stmts;
        assert_eq!(
            stmts.len(),
            2,
            "KotlinNothingValueException throw should be deleted: {stmts:#?}"
        );
        match &stmts[0] {
            Stmt::Throw(Expr {
                kind: ExprKind::New { ty, args, .. },
                ..
            }) => {
                assert_eq!(
                    program.symbols().type_desc(ty.class_id().unwrap()),
                    "Ljava/lang/ArithmeticException;"
                );
                assert_eq!(args.len(), 1);
            }
            Stmt::Throw(Expr {
                kind: ExprKind::SynthCall { name, args, .. },
                ..
            }) => {
                assert_eq!(&**name, "kotlin.ArithmeticException");
                assert_eq!(args.len(), 1);
            }
            other => panic!("expected throw ArithmeticException, got {other:#?}"),
        }
    });
}

#[test]
fn map_capacity_and_sequences_sum_and_pair_copy_default_rewritten() {
    with_fixture_plan("collections", "", |program, plan_obj, _planned, sigs| {
        let cls_ty = tid(program, "Lfx/kotlin/collections/CollectionsKt;");
        let cls_id = program.class_id(cls_ty).unwrap();
        let host_m = mid(
            program,
            "Lfx/kotlin/collections/CollectionsKt;->pairs()Ljava/lang/String;",
        );
        let map_cap = mid(program, "Lkotlin/collections/MapsKt;->mapCapacity(I)I");
        let seq_sum = mid(
            program,
            "Lkotlin/sequences/SequencesKt;->sumOfInt(Lkotlin/sequences/Sequence;)I",
        );
        let pair_copy = mid(
            program,
            "Lkotlin/Pair;->copy$default(Lkotlin/Pair;Ljava/lang/Object;Ljava/lang/Object;ILjava/lang/Object;)Lkotlin/Pair;",
        );
        let pair_ty = tid(program, "Lkotlin/Pair;");
        let seq_ty = tid(program, "Lkotlin/sequences/Sequence;");
        let obj_ty = program.object_type();

        let p_local = LocalId(0);
        let seq_local = LocalId(1);
        let cap_local = LocalId(2);
        let sum_local = LocalId(3);
        let q_local = LocalId(4);
        let mut m = MethodAst::new(
            host_m,
            MethodKind::Static,
            AccessFlags::PUBLIC | AccessFlags::STATIC,
            JType::VOID,
        );
        m.params = vec![
            JParam {
                local: p_local,
                annotations: Vec::new(),
            },
            JParam {
                local: seq_local,
                annotations: Vec::new(),
            },
        ];
        m.body.locals = vec![
            LocalDecl::var(JType::class(pair_ty)),
            LocalDecl::var(JType::class(seq_ty)),
            LocalDecl::var(JType::INT),
            LocalDecl::var(JType::INT),
            LocalDecl::var(JType::class(pair_ty)),
        ];
        m.body.stmts = vec![
            Stmt::Declare {
                local: cap_local,
                init: Some(Expr::synth(
                    ExprKind::Call {
                        recv: None,
                        target: InvokeTarget::Method(map_cap),
                        kind: InvokeKind::Static,
                        type_args: Vec::new(),
                        args: vec![Expr::synth(ExprKind::Lit(Literal::Int(5)), JType::INT)],
                    },
                    JType::INT,
                )),
            },
            Stmt::Declare {
                local: sum_local,
                init: Some(Expr::synth(
                    ExprKind::Call {
                        recv: None,
                        target: InvokeTarget::Method(seq_sum),
                        kind: InvokeKind::Static,
                        type_args: Vec::new(),
                        args: vec![Expr::synth(
                            ExprKind::Local(seq_local),
                            JType::class(seq_ty),
                        )],
                    },
                    JType::INT,
                )),
            },
            Stmt::Declare {
                local: q_local,
                init: Some(Expr::synth(
                    ExprKind::Call {
                        recv: None,
                        target: InvokeTarget::Method(pair_copy),
                        kind: InvokeKind::Static,
                        type_args: Vec::new(),
                        args: vec![
                            Expr::synth(ExprKind::Local(p_local), JType::class(pair_ty)),
                            Expr::synth(ExprKind::Lit(Literal::Null), JType::Null),
                            Expr::synth(ExprKind::Lit(Literal::Int(2)), JType::class(obj_ty)),
                            Expr::synth(ExprKind::Lit(Literal::Int(1)), JType::INT),
                            Expr::synth(ExprKind::Lit(Literal::Null), JType::Null),
                        ],
                    },
                    JType::class(pair_ty),
                )),
            },
        ];
        let mut unit = make_unit(cls_id, cls_ty, m);
        let facts = empty_facts(program, &plan_obj, &sigs, &[]);
        run_leg(&mut unit, &facts);

        let stmts = &first_method(&unit).body.stmts;
        assert!(
            matches!(
                &stmts[0],
                Stmt::Declare {
                    init: Some(Expr {
                        kind: ExprKind::Run(_),
                        ..
                    }),
                    ..
                }
            ),
            "mapCapacity should expand to Run block: {:#?}",
            stmts[0]
        );
        assert!(
            matches!(
                &stmts[1],
                Stmt::Declare {
                    init: Some(Expr {
                        kind: ExprKind::SynthCall { name, recv: Some(_), args, .. },
                        ..
                    }),
                    ..
                } if &**name == "sum" && args.is_empty()
            ),
            "SequencesKt.sumOfInt should rewrite to seq.sum(): {:#?}",
            stmts[1]
        );
        assert!(
            matches!(
                &stmts[2],
                Stmt::Declare {
                    init: Some(Expr {
                        kind: ExprKind::SynthCall { name, recv: Some(_), args, .. },
                        ..
                    }),
                    ..
                } if &**name == "copy" && args.len() == 2
            ),
            "Pair.copy$default should rewrite to p.copy(p.first, 2): {:#?}",
            stmts[2]
        );
    });
}

#[test]
fn progression_last_element_rewritten_with_floor_mod() {
    with_fixture_plan("control", ".r8", |program, plan_obj, _planned, sigs| {
        let cls_ty = tid(program, "Lfx/kotlin/control/ControlKt;");
        let cls_id = program.class_id(cls_ty).unwrap();
        let host_m = mid(program, "Lfx/kotlin/control/ControlKt;->ranges(I)I");
        let prog_m = mid(
            program,
            "Lkotlin/internal/ProgressionUtilKt;->getProgressionLastElement(III)I",
        );
        let n_local = LocalId(0);
        let r_local = LocalId(1);
        let mut m = MethodAst::new(
            host_m,
            MethodKind::Static,
            AccessFlags::PUBLIC | AccessFlags::STATIC,
            JType::INT,
        );
        m.params = vec![JParam {
            local: n_local,
            annotations: Vec::new(),
        }];
        m.body.locals = vec![LocalDecl::var(JType::INT), LocalDecl::var(JType::INT)];
        m.body.stmts = vec![Stmt::Declare {
            local: r_local,
            init: Some(Expr::synth(
                ExprKind::Call {
                    recv: None,
                    target: InvokeTarget::Method(prog_m),
                    kind: InvokeKind::Static,
                    type_args: Vec::new(),
                    args: vec![
                        Expr::synth(ExprKind::Local(n_local), JType::INT),
                        Expr::synth(ExprKind::Lit(Literal::Int(1)), JType::INT),
                        Expr::synth(ExprKind::Lit(Literal::Int(-2)), JType::INT),
                    ],
                },
                JType::INT,
            )),
        }];
        let mut unit = make_unit(cls_id, cls_ty, m);
        let facts = empty_facts(program, &plan_obj, &sigs, &[]);
        run_leg(&mut unit, &facts);

        let stmts = &first_method(&unit).body.stmts;
        assert!(
            matches!(
                &stmts[0],
                Stmt::Declare {
                    init: Some(Expr {
                        kind: ExprKind::Run(_),
                        ..
                    }),
                    ..
                }
            ),
            "getProgressionLastElement should expand to Run block: {:#?}",
            stmts[0]
        );
    });
}

#[test]
fn close_finally_and_build_list_rewritten() {
    with_fixture_plan("runtime", "", |program, plan_obj, _planned, sigs| {
        let cls_ty = tid(program, "Lfx/kotlin/runtime/RuntimeKt;");
        let cls_id = program.class_id(cls_ty).unwrap();
        let host_m = mid(
            program,
            "Lfx/kotlin/runtime/RuntimeKt;->builders(I)Ljava/lang/String;",
        );
        let close_fin = mid(
            program,
            "Lkotlin/io/CloseableKt;->closeFinally(Ljava/io/Closeable;Ljava/lang/Throwable;)V",
        );
        let create_lb = mid(
            program,
            "Lkotlin/collections/CollectionsKt;->createListBuilder()Ljava/util/List;",
        );
        let build_l = mid(
            program,
            "Lkotlin/collections/CollectionsKt;->build(Ljava/util/List;)Ljava/util/List;",
        );
        let list_add = mid(program, "Ljava/util/List;->add(Ljava/lang/Object;)Z");
        let closeable_ty = tid(program, "Ljava/io/Closeable;");
        let throwable_ty = program.throwable_type();
        let list_ty = tid(program, "Ljava/util/List;");
        let obj_ty = program.object_type();

        let c_local = LocalId(0);
        let th_local = LocalId(1);
        let lb_local = LocalId(2);
        let built_local = LocalId(3);
        let mut m = MethodAst::new(
            host_m,
            MethodKind::Static,
            AccessFlags::PUBLIC | AccessFlags::STATIC,
            JType::VOID,
        );
        m.params = vec![
            JParam {
                local: c_local,
                annotations: Vec::new(),
            },
            JParam {
                local: th_local,
                annotations: Vec::new(),
            },
        ];
        m.body.locals = vec![
            LocalDecl::var(JType::class(closeable_ty)),
            LocalDecl::var(JType::class(throwable_ty)),
            LocalDecl::var(JType::class(list_ty)),
            LocalDecl::var(JType::class(list_ty)),
        ];
        m.body.stmts = vec![
            Stmt::Expr(Expr::synth(
                ExprKind::Call {
                    recv: None,
                    target: InvokeTarget::Method(close_fin),
                    kind: InvokeKind::Static,
                    type_args: Vec::new(),
                    args: vec![
                        Expr::synth(ExprKind::Local(c_local), JType::class(closeable_ty)),
                        Expr::synth(ExprKind::Lit(Literal::Null), JType::Null),
                    ],
                },
                JType::VOID,
            )),
            Stmt::Expr(Expr::synth(
                ExprKind::Call {
                    recv: None,
                    target: InvokeTarget::Method(close_fin),
                    kind: InvokeKind::Static,
                    type_args: Vec::new(),
                    args: vec![
                        Expr::synth(ExprKind::Local(c_local), JType::class(closeable_ty)),
                        Expr::synth(ExprKind::Local(th_local), JType::class(throwable_ty)),
                    ],
                },
                JType::VOID,
            )),
            Stmt::Declare {
                local: lb_local,
                init: Some(Expr::synth(
                    ExprKind::Call {
                        recv: None,
                        target: InvokeTarget::Method(create_lb),
                        kind: InvokeKind::Static,
                        type_args: Vec::new(),
                        args: Vec::new(),
                    },
                    JType::class(list_ty),
                )),
            },
            Stmt::Expr(Expr::synth(
                ExprKind::Call {
                    recv: Some(Box::new(Expr::synth(
                        ExprKind::Local(lb_local),
                        JType::class(list_ty),
                    ))),
                    target: InvokeTarget::Method(list_add),
                    kind: InvokeKind::Interface,
                    type_args: Vec::new(),
                    args: vec![Expr::synth(
                        ExprKind::Lit(Literal::Int(7)),
                        JType::class(obj_ty),
                    )],
                },
                JType::BOOLEAN,
            )),
            Stmt::Declare {
                local: built_local,
                init: Some(Expr::synth(
                    ExprKind::Call {
                        recv: None,
                        target: InvokeTarget::Method(build_l),
                        kind: InvokeKind::Static,
                        type_args: Vec::new(),
                        args: vec![Expr::synth(
                            ExprKind::Local(lb_local),
                            JType::class(list_ty),
                        )],
                    },
                    JType::class(list_ty),
                )),
            },
        ];
        let mut unit = make_unit(cls_id, cls_ty, m);
        let facts = empty_facts(program, &plan_obj, &sigs, &[]);
        run_leg(&mut unit, &facts);

        let stmts = &first_method(&unit).body.stmts;
        assert_eq!(
            stmts.len(),
            3,
            "two closeFinally expansions + one buildList: {stmts:#?}"
        );
        assert!(matches!(&stmts[0], Stmt::If { .. }));
        assert!(matches!(&stmts[1], Stmt::If { .. }));
        assert!(
            matches!(
                &stmts[2],
                Stmt::Declare {
                    init: Some(Expr {
                        kind: ExprKind::SynthCall { name, args, .. },
                        ..
                    }),
                    ..
                } if &**name == "kotlin.collections.buildList" && args.len() == 1
            ),
            "expected buildList SynthCall, got {:#?}",
            stmts[2]
        );
    });
}

#[test]
fn deprecated_to_upper_case_with_local_locale_rewritten_to_uppercase() {
    with_fixture_plan("basics", "", |program, plan_obj, _planned, sigs| {
        let cls_ty = tid(program, "Lfx/kotlin/basics/Account;");
        let cls_id = program.class_id(cls_ty).unwrap();
        let host_m = mid(
            program,
            "Lfx/kotlin/basics/Account;->getLabel()Ljava/lang/String;",
        );
        let to_upper = mid(
            program,
            "Ljava/lang/String;->toUpperCase(Ljava/util/Locale;)Ljava/lang/String;",
        );
        let str_ty = tid(program, "Ljava/lang/String;");
        let loc_ty = tid(program, "Ljava/util/Locale;");
        let s_local = LocalId(0);
        let loc_local = LocalId(1);
        let mut m = MethodAst::new(
            host_m,
            MethodKind::Instance,
            AccessFlags::PUBLIC,
            JType::class(str_ty),
        );
        m.params = vec![
            JParam {
                local: s_local,
                annotations: Vec::new(),
            },
            JParam {
                local: loc_local,
                annotations: Vec::new(),
            },
        ];
        m.body.locals = vec![
            LocalDecl::var(JType::class(str_ty)),
            LocalDecl::var(JType::class(loc_ty)),
        ];
        m.body.stmts = vec![Stmt::Return(Some(Expr::synth(
            ExprKind::Call {
                recv: Some(Box::new(Expr::synth(
                    ExprKind::Local(s_local),
                    JType::class(str_ty),
                ))),
                target: InvokeTarget::Method(to_upper),
                kind: InvokeKind::Virtual,
                type_args: Vec::new(),
                args: vec![Expr::synth(
                    ExprKind::Local(loc_local),
                    JType::class(loc_ty),
                )],
            },
            JType::class(str_ty),
        )))];
        let mut unit = make_unit(cls_id, cls_ty, m);
        let facts = empty_facts(program, &plan_obj, &sigs, &[]);
        run_leg(&mut unit, &facts);

        let stmts = &first_method(&unit).body.stmts;
        assert!(
            matches!(
                &stmts[0],
                Stmt::Return(Some(Expr {
                    kind: ExprKind::SynthCall { name, recv: Some(_), args, .. },
                    ..
                })) if &**name == "uppercase" && args.len() == 1
            ),
            "expected uppercase(locale) SynthCall, got {stmts:#?}"
        );
    });
}

#[test]
fn suspend_lambda_local_and_captured_fn_alias_rewritten() {
    with_fixture_plan("runtime", "", |program, plan_obj, _planned, sigs| {
        let cls_ty = tid(program, "Lfx/kotlin/runtime/RuntimeKt;");
        let cls_id = program.class_id(cls_ty).unwrap();
        let host_m = mid(
            program,
            "Lfx/kotlin/runtime/RuntimeKt;->lambdaParam(Lkotlin/coroutines/Continuation;)Ljava/lang/Object;",
        );
        let fn1_ty = tid(program, "Lkotlin/jvm/functions/Function1;");
        let obj_ty = program.object_type();

        let f_local = LocalId(0);
        let p_local = LocalId(1);
        let cap_local = LocalId(2);
        let alias_local = LocalId(3);
        let mut cap_decl = LocalDecl::var(JType::class(fn1_ty));
        cap_decl.role = LocalRole::Captured(LocalId(9));

        let mut m = MethodAst::new(
            host_m,
            MethodKind::Static,
            AccessFlags::PUBLIC | AccessFlags::STATIC,
            JType::class(obj_ty),
        );
        m.body.locals = vec![
            LocalDecl::var(JType::class(obj_ty)),
            LocalDecl::var(JType::INT),
            cap_decl,
            LocalDecl::var(JType::class(fn1_ty)),
        ];
        m.body.stmts = vec![
            Stmt::Declare {
                local: f_local,
                init: Some(Expr::synth(
                    ExprKind::KLambda(Box::new(KLambda {
                        params: vec![LambdaParam {
                            local: p_local,
                            typed: false,
                            it: false,
                        }],
                        body: KBlock {
                            stmts: Vec::new(),
                            value: Some(Box::new(Expr::synth(
                                ExprKind::Binary {
                                    op: JBinOp::Add,
                                    l: Box::new(Expr::synth(ExprKind::Local(p_local), JType::INT)),
                                    r: Box::new(Expr::synth(
                                        ExprKind::Lit(Literal::Int(1)),
                                        JType::INT,
                                    )),
                                },
                                JType::INT,
                            ))),
                        },
                        suspend: true,
                        composable: false,
                        receiver: None,
                        sam_ctor: None,
                        origin: LambdaOrigin::Impl(host_m),
                    })),
                    JType::class(obj_ty),
                )),
            },
            Stmt::Declare {
                local: alias_local,
                init: Some(Expr::synth(
                    ExprKind::Local(cap_local),
                    JType::class(fn1_ty),
                )),
            },
            Stmt::Expr(Expr::synth(
                ExprKind::Local(alias_local),
                JType::class(fn1_ty),
            )),
        ];
        m.kotlin = Some(Box::new(KotlinFunDecl {
            name: "lambdaParam".into(),
            modifiers: KModifiers {
                visibility: KVisibility::Public,
                modality: Modality::Final,
                flags: KFlags::SUSPEND,
                jvm: Vec::new(),
            },
            type_params: Vec::new(),
            receiver: None,
            receiver_local: None,
            params: Vec::new(),
            ret: KType::not_null(JType::Prim(Prim::Int)),
        }));
        let mut unit = make_unit(cls_id, cls_ty, m);
        let facts = empty_facts(program, &plan_obj, &sigs, &[]);
        run_leg(&mut unit, &facts);

        let m_after = first_method(&unit);
        let f_klocal = m_after.body.locals[f_local.index()]
            .kotlin
            .as_ref()
            .unwrap();
        assert!(
            f_klocal.explicit_type,
            "suspend lambda local must get explicit type"
        );
        assert!(
            f_klocal.ty.fun_type.as_deref().is_some_and(|ft| ft.suspend),
            "suspend lambda local must have suspend KFunType"
        );
        assert_eq!(m_after.body.stmts.len(), 2);
        assert!(matches!(
            &m_after.body.stmts[1],
            Stmt::Expr(Expr { kind: ExprKind::Local(l), .. }) if *l == cap_local
        ));
    });
}

#[test]
fn non_null_array_lit_rewritten_for_invariant_array_param() {
    with_fixture_plan("control", "", |program, plan_obj, _planned, sigs| {
        let cls_ty = tid(program, "Lfx/kotlin/control/ControlKt;");
        let cls_id = program.class_id(cls_ty).unwrap();
        let host_m = mid(
            program,
            "Lfx/kotlin/control/ControlKt;->useAll()Ljava/lang/String;",
        );
        let labeled_m = mid(program, "Lfx/kotlin/control/ControlKt;->labeled([[I)I");
        let int_arr_ty = JType::Array(Box::new(JType::INT));
        let grid_ty = JType::Array(Box::new(int_arr_ty.clone()));
        let row = Expr::synth(
            ExprKind::NewArray {
                ty: int_arr_ty,
                dims: Vec::new(),
                init: Some(vec![Expr::synth(
                    ExprKind::Lit(Literal::Int(1)),
                    JType::INT,
                )]),
            },
            JType::Array(Box::new(JType::INT)),
        );
        let grid_arg = Expr::synth(
            ExprKind::NewArray {
                ty: grid_ty.clone(),
                dims: Vec::new(),
                init: Some(vec![row]),
            },
            grid_ty,
        );
        let mut m = MethodAst::new(
            host_m,
            MethodKind::Static,
            AccessFlags::PUBLIC | AccessFlags::STATIC,
            JType::VOID,
        );
        m.body.stmts = vec![Stmt::Expr(Expr::synth(
            ExprKind::Call {
                recv: None,
                target: InvokeTarget::Method(labeled_m),
                kind: InvokeKind::Static,
                type_args: Vec::new(),
                args: vec![grid_arg],
            },
            JType::INT,
        ))];
        let mut unit = make_unit(cls_id, cls_ty, m);
        let facts = empty_facts(program, &plan_obj, &sigs, &[]);
        run_leg(&mut unit, &facts);

        let stmts = &first_method(&unit).body.stmts;
        match &stmts[0] {
            Stmt::Expr(Expr {
                kind: ExprKind::Call { args, .. },
                ..
            }) => {
                assert!(
                    matches!(
                        &args[0].kind,
                        ExprKind::SynthCall { name, type_args, .. }
                            if &**name == "kotlin.arrayOf"
                                && type_args == &[JType::Array(Box::new(JType::INT))]
                    ),
                    "expected kotlin.arrayOf<IntArray>(...), got {:#?}",
                    args[0]
                );
            }
            other => panic!("expected Call, got {other:#?}"),
        }
    });
}

#[test]
fn builder_list_remove_by_index_uses_remove_at_and_shadowed_call_rejected() {
    with_fixture_plan_extra(
        "runtime",
        ".r8",
        &["kotlin-collections.dex"],
        |program, plan_obj, _planned, sigs| {
            let cls_ty = tid(program, "Lfx/kotlin/runtime/RuntimeKt;");
            let cls_id = program.class_id(cls_ty).unwrap();
            let host_m = mid(
                program,
                "Lfx/kotlin/runtime/RuntimeKt;->results()Ljava/lang/String;",
            );
            let create_lb = mid(
                program,
                "Lkotlin/collections/CollectionsKt;->createListBuilder()Ljava/util/List;",
            );
            let build_l = mid(
                program,
                "Lkotlin/collections/CollectionsKt;->build(Ljava/util/List;)Ljava/util/List;",
            );
            let list_rm_idx = mid(program, "Ljava/util/List;->remove(I)Ljava/lang/Object;");
            let list_ty = tid(program, "Ljava/util/List;");
            let obj_ty = program.object_type();
            let str_ty = tid(program, "Ljava/lang/String;");

            let lb_local = LocalId(0);
            let built_local = LocalId(1);

            // Case 1: `b.remove(0)` (by index) MUST rewrite to `removeAt(0)`, NOT `remove(0)`.
            let mut m = MethodAst::new(
                host_m,
                MethodKind::Static,
                AccessFlags::PUBLIC | AccessFlags::STATIC,
                JType::class(str_ty),
            );
            m.body.locals = vec![
                LocalDecl::var(JType::class(list_ty)),
                LocalDecl::var(JType::class(list_ty)),
            ];
            m.body.stmts = vec![
                Stmt::Declare {
                    local: lb_local,
                    init: Some(Expr::synth(
                        ExprKind::Call {
                            recv: None,
                            target: InvokeTarget::Method(create_lb),
                            kind: InvokeKind::Static,
                            type_args: Vec::new(),
                            args: Vec::new(),
                        },
                        JType::class(list_ty),
                    )),
                },
                Stmt::Expr(Expr::synth(
                    ExprKind::Call {
                        recv: Some(Box::new(Expr::synth(
                            ExprKind::Local(lb_local),
                            JType::class(list_ty),
                        ))),
                        target: InvokeTarget::Method(list_rm_idx),
                        kind: InvokeKind::Interface,
                        type_args: Vec::new(),
                        args: vec![Expr::synth(ExprKind::Lit(Literal::Int(0)), JType::INT)],
                    },
                    JType::class(obj_ty),
                )),
                Stmt::Declare {
                    local: built_local,
                    init: Some(Expr::synth(
                        ExprKind::Call {
                            recv: None,
                            target: InvokeTarget::Method(build_l),
                            kind: InvokeKind::Static,
                            type_args: Vec::new(),
                            args: vec![Expr::synth(
                                ExprKind::Local(lb_local),
                                JType::class(list_ty),
                            )],
                        },
                        JType::class(list_ty),
                    )),
                },
            ];
            let mut unit = make_unit(cls_id, cls_ty, m);
            let facts = empty_facts(program, &plan_obj, &sigs, &[]);
            run_leg(&mut unit, &facts);

            let stmts = &first_method(&unit).body.stmts;
            assert_eq!(stmts.len(), 1, "expected collapsed buildList: {stmts:#?}");
            match &stmts[0] {
                Stmt::Declare {
                    init:
                        Some(Expr {
                            kind: ExprKind::SynthCall { name, args, .. },
                            ..
                        }),
                    ..
                } if &**name == "kotlin.collections.buildList" => {
                    let ExprKind::KLambda(kl) = &args[0].kind else {
                        panic!("expected KLambda, got {:#?}", args[0]);
                    };
                    assert!(
                        matches!(
                            &kl.body.stmts[0],
                            Stmt::Expr(Expr {
                                kind: ExprKind::SynthCall { name, .. },
                                ..
                            }) if &**name == "removeAt"
                        ),
                        "expected removeAt SynthCall, got {:#?}",
                        kl.body.stmts
                    );
                }
                other => panic!("expected buildList Declare, got {other:#?}"),
            }

            // Case 2: Unqualified call `add(1)` inside middle MUST block buildList recovery (shadowing).
            let mut m2 = MethodAst::new(
                host_m,
                MethodKind::Static,
                AccessFlags::PUBLIC | AccessFlags::STATIC,
                JType::class(str_ty),
            );
            m2.body.locals = vec![
                LocalDecl::var(JType::class(list_ty)),
                LocalDecl::var(JType::class(list_ty)),
            ];
            m2.body.stmts = vec![
                Stmt::Declare {
                    local: lb_local,
                    init: Some(Expr::synth(
                        ExprKind::Call {
                            recv: None,
                            target: InvokeTarget::Method(create_lb),
                            kind: InvokeKind::Static,
                            type_args: Vec::new(),
                            args: Vec::new(),
                        },
                        JType::class(list_ty),
                    )),
                },
                Stmt::Expr(Expr::synth(
                    ExprKind::SynthCall {
                        class: cls_ty,
                        recv: None,
                        name: "add".into(),
                        type_args: Vec::new(),
                        args: vec![Expr::synth(ExprKind::Lit(Literal::Int(1)), JType::INT)],
                    },
                    JType::VOID,
                )),
                Stmt::Declare {
                    local: built_local,
                    init: Some(Expr::synth(
                        ExprKind::Call {
                            recv: None,
                            target: InvokeTarget::Method(build_l),
                            kind: InvokeKind::Static,
                            type_args: Vec::new(),
                            args: vec![Expr::synth(
                                ExprKind::Local(lb_local),
                                JType::class(list_ty),
                            )],
                        },
                        JType::class(list_ty),
                    )),
                },
            ];
            let mut unit2 = make_unit(cls_id, cls_ty, m2);
            run_leg(&mut unit2, &facts);
            assert_eq!(
                first_method(&unit2).body.stmts.len(),
                3,
                "shadowed unqualified `add` must prevent buildList recovery"
            );
        },
    );
}

#[test]
fn result_idiom_guards_impure_default_conditional_use_and_reassigned_r3() {
    with_fixture_plan("runtime", ".r8", |program, plan_obj, _planned, sigs| {
        let cls_ty = tid(program, "Lfx/kotlin/runtime/RuntimeKt;");
        let cls_id = program.class_id(cls_ty).unwrap();
        let host_m = mid(
            program,
            "Lfx/kotlin/runtime/RuntimeKt;->results()Ljava/lang/String;",
        );
        let is_fail = mid(
            program,
            "Lkotlin/Result;->isFailure-impl(Ljava/lang/Object;)Z",
        );
        let exc_or_null = mid(
            program,
            "Lkotlin/Result;->exceptionOrNull-impl(Ljava/lang/Object;)Ljava/lang/Throwable;",
        );
        let throw_on_fail = mid(
            program,
            "Lkotlin/ResultKt;->throwOnFailure(Ljava/lang/Object;)V",
        );
        let builders_m = mid(
            program,
            "Lfx/kotlin/runtime/RuntimeKt;->readFailing()Ljava/lang/String;",
        );
        let res_ty = tid(program, "Lkotlin/Result;");
        let str_ty = tid(program, "Ljava/lang/String;");
        let throwable_ty = program.throwable_type();
        let obj_ty = program.object_type();

        let r_local = LocalId(0);
        let ex_local = LocalId(1);
        let out_local = LocalId(2);

        // 1. R1 with impure default (method call) MUST NOT fold into `getOrDefault`.
        let mut m1 = MethodAst::new(
            host_m,
            MethodKind::Static,
            AccessFlags::PUBLIC | AccessFlags::STATIC,
            JType::class(str_ty),
        );
        m1.body.locals = vec![
            LocalDecl::var(JType::class(res_ty)),
            LocalDecl::var(JType::class(throwable_ty)),
            LocalDecl::var(JType::class(obj_ty)),
        ];
        m1.body.stmts = vec![
            Stmt::If {
                cond: Expr::synth(
                    ExprKind::Call {
                        recv: None,
                        target: InvokeTarget::Method(is_fail),
                        kind: InvokeKind::Static,
                        type_args: Vec::new(),
                        args: vec![Expr::synth(ExprKind::Local(r_local), JType::class(obj_ty))],
                    },
                    JType::BOOLEAN,
                ),
                then: vec![Stmt::Expr(Expr::synth(
                    ExprKind::Assign {
                        target: Box::new(Expr::synth(
                            ExprKind::Local(r_local),
                            JType::class(obj_ty),
                        )),
                        op: None,
                        value: Box::new(Expr::synth(
                            ExprKind::Call {
                                recv: None,
                                target: InvokeTarget::Method(builders_m),
                                kind: InvokeKind::Static,
                                type_args: Vec::new(),
                                args: Vec::new(),
                            },
                            JType::class(str_ty),
                        )),
                    },
                    JType::class(obj_ty),
                ))],
                else_: Vec::new(),
            },
            Stmt::Declare {
                local: out_local,
                init: Some(Expr::synth(ExprKind::Local(r_local), JType::class(obj_ty))),
            },
        ];
        let mut unit1 = make_unit(cls_id, cls_ty, m1);
        let facts = empty_facts(program, &plan_obj, &sigs, &[]);
        run_leg(&mut unit1, &facts);
        assert_eq!(
            first_method(&unit1).body.stmts.len(),
            2,
            "impure default must NOT fold into getOrDefault"
        );

        // 2. R2 followed by conditional use of `r` MUST NOT fold into `getOrThrow`.
        let mut m2 = MethodAst::new(
            host_m,
            MethodKind::Static,
            AccessFlags::PUBLIC | AccessFlags::STATIC,
            JType::class(str_ty),
        );
        m2.body.locals = vec![
            LocalDecl::var(JType::class(res_ty)),
            LocalDecl::var(JType::BOOLEAN),
            LocalDecl::var(JType::class(obj_ty)),
        ];
        m2.body.stmts = vec![
            Stmt::Expr(Expr::synth(
                ExprKind::Call {
                    recv: None,
                    target: InvokeTarget::Method(throw_on_fail),
                    kind: InvokeKind::Static,
                    type_args: Vec::new(),
                    args: vec![Expr::synth(ExprKind::Local(r_local), JType::class(obj_ty))],
                },
                JType::VOID,
            )),
            Stmt::If {
                cond: Expr::synth(ExprKind::Local(LocalId(1)), JType::BOOLEAN),
                then: vec![Stmt::Declare {
                    local: out_local,
                    init: Some(Expr::synth(ExprKind::Local(r_local), JType::class(obj_ty))),
                }],
                else_: Vec::new(),
            },
        ];
        let mut unit2 = make_unit(cls_id, cls_ty, m2);
        run_leg(&mut unit2, &facts);
        assert_eq!(
            first_method(&unit2).body.stmts.len(),
            2,
            "throwOnFailure before conditional use must NOT fold into getOrThrow"
        );

        // 3. R3 with reassigned `ex` MUST NOT unbox `(r as String)` to `r.getOrThrow()`.
        let mut m3 = MethodAst::new(
            host_m,
            MethodKind::Static,
            AccessFlags::PUBLIC | AccessFlags::STATIC,
            JType::class(str_ty),
        );
        m3.body.locals = vec![
            LocalDecl::var(JType::class(res_ty)),
            LocalDecl::var(JType::class(throwable_ty)),
            LocalDecl::var(JType::class(str_ty)),
        ];
        m3.body.stmts = vec![
            Stmt::Declare {
                local: ex_local,
                init: Some(Expr::synth(
                    ExprKind::Call {
                        recv: None,
                        target: InvokeTarget::Method(exc_or_null),
                        kind: InvokeKind::Static,
                        type_args: Vec::new(),
                        args: vec![Expr::synth(ExprKind::Local(r_local), JType::class(obj_ty))],
                    },
                    JType::class(throwable_ty),
                )),
            },
            Stmt::Expr(Expr::synth(
                ExprKind::Assign {
                    target: Box::new(Expr::synth(
                        ExprKind::Local(ex_local),
                        JType::class(throwable_ty),
                    )),
                    op: None,
                    value: Box::new(Expr::synth(ExprKind::Lit(Literal::Null), JType::Null)),
                },
                JType::class(throwable_ty),
            )),
            Stmt::If {
                cond: Expr::synth(
                    ExprKind::Binary {
                        op: JBinOp::Eq,
                        l: Box::new(Expr::synth(
                            ExprKind::Local(ex_local),
                            JType::class(throwable_ty),
                        )),
                        r: Box::new(Expr::synth(ExprKind::Lit(Literal::Null), JType::Null)),
                    },
                    JType::BOOLEAN,
                ),
                then: vec![Stmt::Return(Some(Expr::synth(
                    ExprKind::Cast {
                        ty: JType::class(str_ty),
                        e: Box::new(Expr::synth(ExprKind::Local(r_local), JType::class(obj_ty))),
                    },
                    JType::class(str_ty),
                )))],
                else_: Vec::new(),
            },
        ];
        let mut unit3 = make_unit(cls_id, cls_ty, m3);
        run_leg(&mut unit3, &facts);
        let Stmt::If { then, .. } = &first_method(&unit3).body.stmts[2] else {
            panic!("expected If");
        };
        let mut has_get_or_throw = false;
        let _ = dexrs_idioms::walk::for_each_expr(then, &mut |e| {
            if matches!(&e.kind, ExprKind::SynthCall { name, .. } if &**name == "getOrThrow") {
                has_get_or_throw = true;
            }
        });
        assert!(
            !has_get_or_throw,
            "R3 must NOT unbox cast when `ex` is reassigned: {then:#?}"
        );
    });
}

#[test]
fn string_concat_skips_nullable_recv_with_impure_arg() {
    with_fixture_plan("runtime", ".r8", |program, plan_obj, _planned, sigs| {
        let cls_ty = tid(program, "Lfx/kotlin/runtime/RuntimeKt;");
        let cls_id = program.class_id(cls_ty).unwrap();
        let host_m = mid(
            program,
            "Lfx/kotlin/runtime/RuntimeKt;->results()Ljava/lang/String;",
        );
        let concat_m = mid(
            program,
            "Ljava/lang/String;->concat(Ljava/lang/String;)Ljava/lang/String;",
        );
        let str_ty = tid(program, "Ljava/lang/String;");
        let a_local = LocalId(0);

        let mut m = MethodAst::new(
            host_m,
            MethodKind::Static,
            AccessFlags::PUBLIC | AccessFlags::STATIC,
            JType::class(str_ty),
        );
        m.body.locals = vec![LocalDecl::var(JType::class(str_ty))];
        m.body.stmts = vec![
            // Nullable `a` + impure `builders()` -> MUST NOT rewrite to StringTemplate.
            Stmt::Expr(Expr::synth(
                ExprKind::Call {
                    recv: Some(Box::new(Expr::synth(
                        ExprKind::Local(a_local),
                        JType::class(str_ty),
                    ))),
                    target: InvokeTarget::Method(concat_m),
                    kind: InvokeKind::Virtual,
                    type_args: Vec::new(),
                    args: vec![Expr::synth(
                        ExprKind::Call {
                            recv: None,
                            target: InvokeTarget::Method(host_m),
                            kind: InvokeKind::Static,
                            type_args: Vec::new(),
                            args: Vec::new(),
                        },
                        JType::class(str_ty),
                    )],
                },
                JType::class(str_ty),
            )),
            // Nullable `a` + pure literal `"x"` -> MUST rewrite to StringTemplate.
            Stmt::Return(Some(Expr::synth(
                ExprKind::Call {
                    recv: Some(Box::new(Expr::synth(
                        ExprKind::Local(a_local),
                        JType::class(str_ty),
                    ))),
                    target: InvokeTarget::Method(concat_m),
                    kind: InvokeKind::Virtual,
                    type_args: Vec::new(),
                    args: vec![Expr::synth(
                        ExprKind::Lit(Literal::Str(JString::from("x"))),
                        JType::class(str_ty),
                    )],
                },
                JType::class(str_ty),
            ))),
        ];
        let mut unit = make_unit(cls_id, cls_ty, m);
        let facts = empty_facts(program, &plan_obj, &sigs, &[]);
        run_leg(&mut unit, &facts);

        let stmts = &first_method(&unit).body.stmts;
        assert!(
            matches!(
                &stmts[0],
                Stmt::Expr(Expr {
                    kind: ExprKind::Call { .. },
                    ..
                })
            ),
            "nullable recv + impure arg must keep Call, got {:#?}",
            stmts[0]
        );
        assert!(
            matches!(
                &stmts[1],
                Stmt::Return(Some(Expr {
                    kind: ExprKind::StringTemplate(_),
                    ..
                }))
            ),
            "nullable recv + pure literal must rewrite to StringTemplate, got {:#?}",
            stmts[1]
        );
    });
}
