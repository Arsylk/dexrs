//! Positive and negative tests for Phase 4 stage K3 — Lambdas (`docs/KOTLIN.md` §4.3):
//! `fold_at_site`, `class lambda` (Kotlin `Lambda` subclasses, d8 synthetic lambdas, R8 lambda
//! groups), `Kotlin lambda`, `captured var`, `function reference`, and `SAM form`.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::print_stdout,
    clippy::print_stderr
)]

use super::common;

use std::sync::Arc;

use dexrs_ast::{
    Body, Case, CaseLabel, ClassAst, CtorKind, Expr, ExprKind, FieldAst, JBinOp, JParam, JType,
    JTypeArg, KBlock, KLambda, KLog, LambdaBody, LambdaOrigin, Literal, LocalDecl, LocalRole,
    MemberAst, MethodAst, MethodKind, RefTarget, Stmt, UnitAst,
};
use dexrs_idioms::{Pass, UnitFacts};
use dexrs_ir::{Fuel, InvokeKind, InvokeTarget};
use dexrs_kotlin::{KotlinBudgets, KotlinOptions, KotlinPlanned, languages, passes, plan};
use dexrs_model::{AccessFlags, ClassId, MethodId, Prim, Program, TypeId};
use dexrs_types::UnitSignatures;

use common::plan_util;

fn pass_by_name(name: &str) -> &'static dyn Pass {
    passes()
        .iter()
        .find(|r| r.name() == name)
        .unwrap_or_else(|| panic!("missing Kotlin pass `{name}`"))
        .pass()
}

fn setup_plan_on_fixture(
    path: &std::path::Path,
    f: impl FnOnce(&Program<'_>, &dexrs_idioms::Plan, &KotlinPlanned),
) {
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
    plan_util::with_program(path, |program| {
        let mut fuel = Fuel::new(opts.budgets.plan);
        let lift = |m| plan_util::lift_method(program, m);
        let kp = plan(program, &opts, &lift, &mut fuel);
        let base_plan = plan_util::build_units(program);
        let ku = languages(&kp, program, base_plan.units(), None, &lift, &mut fuel);
        let planned = Arc::new(KotlinPlanned {
            program: kp,
            units: ku,
        });
        let full_plan =
            base_plan.with_kotlin(Arc::clone(&planned) as Arc<dyn dexrs_idioms::KotlinPlan>);
        f(program, &full_plan, &planned);
    });
}

fn run_on_unit(
    program: &Program<'_>,
    full_plan: &dexrs_idioms::Plan,
    unit_id: dexrs_idioms::UnitId,
    unit: &mut UnitAst,
    pass_name: &str,
) -> bool {
    let sigs = UnitSignatures::default();
    let lift = |m| plan_util::lift_method(program, m);
    let facts = UnitFacts {
        program,
        plan: full_plan,
        sigs: &sigs,
        methods: &[],
        lift_other: &lift,
        unit: unit_id,
    };
    let mut fuel = Fuel::new(2_000_000);
    pass_by_name(pass_name).run(unit, &facts, &mut fuel)
}

fn find_unit_for_desc(
    program: &Program<'_>,
    full_plan: &dexrs_idioms::Plan,
    desc: &str,
) -> (dexrs_idioms::UnitId, ClassId, TypeId) {
    let ty = program
        .symbols()
        .lookup_type(desc)
        .unwrap_or_else(|| panic!("type {desc} not found"));
    let cid = program
        .class_id(ty)
        .unwrap_or_else(|| panic!("class {desc} not defined"));
    let uid = full_plan
        .unit_of(cid)
        .unwrap_or_else(|| panic!("unit for {desc} not found"));
    (uid, cid, ty)
}

fn mk_method(
    id: MethodId,
    kind: MethodKind,
    access: AccessFlags,
    ret: JType,
    params: Vec<JParam>,
    body: Body,
) -> MethodAst {
    let mut m = MethodAst::new(id, kind, access, ret);
    m.params = params;
    m.body = body;
    m
}

// ---------------------------------------------------------------------------
// 1. Kotlin lambda row (positive + negative)
// ---------------------------------------------------------------------------

#[test]
fn kotlin_lambda_converts_function1_drops_unit_and_names_it() {
    let path = plan_util::fixtures_dir().join("dex/kotlin-lambdas.dex");
    setup_plan_on_fixture(&path, |program, full_plan, _| {
        let (uid, holder_cid, holder_ty) =
            find_unit_for_desc(program, full_plan, "Lfx/kotlin/lambdas/Holder;");
        let fn1_ty = program
            .symbols()
            .lookup_type("Lkotlin/jvm/functions/Function1;")
            .expect("Function1");
        let unit_ty = program
            .symbols()
            .lookup_type("Lkotlin/Unit;")
            .expect("Unit");
        let unit_inst = program
            .symbols()
            .lookup_field(unit_ty, "INSTANCE", unit_ty)
            .expect("Unit.INSTANCE");
        let str_ty = program.symbols().lookup_type("Ljava/lang/String;").unwrap();
        let m_id = program.get_class_by_id(holder_cid).unwrap().methods[0].id;

        let fn1_jty = JType::Class {
            ty: fn1_ty,
            args: vec![
                JTypeArg::Type(JType::class(str_ty)),
                JTypeArg::Type(JType::class(unit_ty)),
            ],
            outer: None,
        };
        let mut body = Body::new();
        let p0 = body
            .add_local(LocalDecl::var(JType::class(str_ty)))
            .unwrap();
        let lam = Expr::synth(
            ExprKind::Lambda {
                params: vec![p0],
                typed_params: false,
                body: LambdaBody::Block(vec![Stmt::Return(Some(Expr::synth(
                    ExprKind::Field {
                        obj: None,
                        field: unit_inst,
                    },
                    JType::class(unit_ty),
                )))]),
                origin: LambdaOrigin::Impl(m_id),
            },
            fn1_jty.clone(),
        );
        body.stmts.push(Stmt::Return(Some(lam)));

        let mut cls = ClassAst::new(holder_cid, holder_ty, AccessFlags(0));
        cls.members.push(MemberAst::Method(mk_method(
            m_id,
            MethodKind::Instance,
            AccessFlags(0),
            fn1_jty,
            vec![],
            body,
        )));
        let mut unit = UnitAst::new(holder_cid, vec![cls]);

        assert!(run_on_unit(
            program,
            full_plan,
            uid,
            &mut unit,
            "Kotlin lambda"
        ));
        let MemberAst::Method(m) = &unit.classes[0].members[0] else {
            panic!("expected method");
        };
        let Stmt::Return(Some(e)) = &m.body.stmts[0] else {
            panic!("expected return");
        };
        let ExprKind::KLambda(kl) = &e.kind else {
            panic!("expected KLambda, got {:?}", e.kind);
        };
        assert_eq!(kl.params.len(), 1);
        assert!(
            kl.params[0].it,
            "unnamed single param should use implicit `it`"
        );
        assert!(
            kl.body.stmts.is_empty() && kl.body.value.is_none(),
            "trailing `return Unit.INSTANCE` should be dropped"
        );
        assert_eq!(kl.origin, LambdaOrigin::Impl(m_id));
    });
}

#[test]
fn kotlin_lambda_negative_leaves_non_sam_interface_untouched() {
    let path = plan_util::fixtures_dir().join("dex/kotlin-lambdas.dex");
    setup_plan_on_fixture(&path, |program, full_plan, _| {
        let (uid, holder_cid, holder_ty) =
            find_unit_for_desc(program, full_plan, "Lfx/kotlin/lambdas/Holder;");
        let m_id = program.get_class_by_id(holder_cid).unwrap().methods[0].id;
        // `Holder` is a concrete class, NOT a FunctionN or SAM interface.
        let mut body = Body::new();
        let lam = Expr::synth(
            ExprKind::Lambda {
                params: vec![],
                typed_params: false,
                body: LambdaBody::Block(vec![]),
                origin: LambdaOrigin::Impl(m_id),
            },
            JType::class(holder_ty),
        );
        body.stmts.push(Stmt::Return(Some(lam)));

        let mut cls = ClassAst::new(holder_cid, holder_ty, AccessFlags(0));
        cls.members.push(MemberAst::Method(mk_method(
            m_id,
            MethodKind::Instance,
            AccessFlags(0),
            JType::class(holder_ty),
            vec![],
            body,
        )));
        let mut unit = UnitAst::new(holder_cid, vec![cls]);

        assert!(!run_on_unit(
            program,
            full_plan,
            uid,
            &mut unit,
            "Kotlin lambda"
        ));
        let MemberAst::Method(m) = &unit.classes[0].members[0] else {
            panic!();
        };
        let Stmt::Return(Some(e)) = &m.body.stmts[0] else {
            panic!();
        };
        assert!(matches!(e.kind, ExprKind::Lambda { .. }));
    });
}

// ---------------------------------------------------------------------------
// 2. Captured var row (positive + escaping negative)
// ---------------------------------------------------------------------------

#[test]
fn captured_var_unboxes_int_ref_into_mutable_var() {
    let path = plan_util::fixtures_dir().join("dex/kotlin-lambdas.dex");
    setup_plan_on_fixture(&path, |program, full_plan, _| {
        let (uid, holder_cid, holder_ty) =
            find_unit_for_desc(program, full_plan, "Lfx/kotlin/lambdas/Holder;");
        let int_ref_ty = program
            .symbols()
            .lookup_type("Lkotlin/jvm/internal/Ref$IntRef;")
            .expect("Ref$IntRef");
        let int_ty = program.symbols().lookup_type("I").unwrap();
        let elem_field = program
            .symbols()
            .lookup_field(int_ref_ty, "element", int_ty)
            .expect("Ref$IntRef.element");
        let m_id = program.get_class_by_id(holder_cid).unwrap().methods[0].id;

        let mut body = Body::new();
        let box_l = body
            .add_local(LocalDecl::var(JType::class(int_ref_ty)))
            .unwrap();
        // `Ref$IntRef box = new Ref$IntRef(); box.element = 5; { box.element = box.element + 1 }; return box.element;`
        let field_ref = || {
            Expr::synth(
                ExprKind::Field {
                    obj: Some(Box::new(Expr::local(box_l, JType::class(int_ref_ty)))),
                    field: elem_field,
                },
                JType::INT,
            )
        };
        let lam_body = KBlock::stmts(vec![Stmt::Expr(Expr::synth(
            ExprKind::Assign {
                target: Box::new(field_ref()),
                op: Some(JBinOp::Add),
                value: Box::new(Expr::lit(Literal::Int(1), JType::INT)),
            },
            JType::INT,
        ))]);
        let fn0_ty = program
            .symbols()
            .lookup_type("Lkotlin/jvm/functions/Function0;")
            .unwrap();
        body.stmts = vec![
            Stmt::Declare {
                local: box_l,
                init: Some(Expr::synth(
                    ExprKind::New {
                        outer: None,
                        ty: JType::class(int_ref_ty),
                        ctor: None,
                        args: vec![],
                        body: None,
                    },
                    JType::class(int_ref_ty),
                )),
            },
            Stmt::Expr(Expr::synth(
                ExprKind::Assign {
                    target: Box::new(field_ref()),
                    op: None,
                    value: Box::new(Expr::lit(Literal::Int(5), JType::INT)),
                },
                JType::INT,
            )),
            Stmt::Expr(Expr::synth(
                ExprKind::KLambda(Box::new(KLambda {
                    params: vec![],
                    body: lam_body,
                    suspend: false,
                    composable: false,
                    receiver: None,
                    sam_ctor: None,
                    origin: LambdaOrigin::Impl(m_id),
                })),
                JType::class(fn0_ty),
            )),
            Stmt::Return(Some(field_ref())),
        ];

        let mut cls = ClassAst::new(holder_cid, holder_ty, AccessFlags(0));
        cls.members.push(MemberAst::Method(mk_method(
            m_id,
            MethodKind::Instance,
            AccessFlags(0),
            JType::INT,
            vec![],
            body,
        )));
        let mut unit = UnitAst::new(holder_cid, vec![cls]);

        assert!(run_on_unit(
            program,
            full_plan,
            uid,
            &mut unit,
            "captured var"
        ));
        let MemberAst::Method(m) = &unit.classes[0].members[0] else {
            panic!();
        };
        assert_eq!(m.body.local(box_l).unwrap().ty, JType::INT);
        assert!(
            !m.body.local(box_l).unwrap().is_final,
            "unboxed captured var must be `var`"
        );
        assert!(matches!(
            &m.body.stmts[0],
            Stmt::Declare { local, init: Some(e) }
            if *local == box_l && matches!(e.kind, ExprKind::Lit(Literal::Int(5)))
        ));
        assert!(matches!(
            m.body.stmts.last(),
            Some(Stmt::Return(Some(e))) if matches!(e.kind, ExprKind::Local(l) if l == box_l)
        ));
    });
}

#[test]
fn captured_var_negative_refuses_escaping_ref_box() {
    let path = plan_util::fixtures_dir().join("dex/kotlin-lambdas.dex");
    setup_plan_on_fixture(&path, |program, full_plan, _| {
        let (uid, holder_cid, holder_ty) =
            find_unit_for_desc(program, full_plan, "Lfx/kotlin/lambdas/Holder;");
        let int_ref_ty = program
            .symbols()
            .lookup_type("Lkotlin/jvm/internal/Ref$IntRef;")
            .expect("Ref$IntRef");
        let int_ty = program.symbols().lookup_type("I").unwrap();
        let elem_field = program
            .symbols()
            .lookup_field(int_ref_ty, "element", int_ty)
            .expect("Ref$IntRef.element");
        let m_id = program.get_class_by_id(holder_cid).unwrap().methods[0].id;

        let mut body = Body::new();
        let box_l = body
            .add_local(LocalDecl::var(JType::class(int_ref_ty)))
            .unwrap();
        // Box escapes via `return box;`!
        body.stmts = vec![
            Stmt::Declare {
                local: box_l,
                init: Some(Expr::synth(
                    ExprKind::New {
                        outer: None,
                        ty: JType::class(int_ref_ty),
                        ctor: None,
                        args: vec![],
                        body: None,
                    },
                    JType::class(int_ref_ty),
                )),
            },
            Stmt::Expr(Expr::synth(
                ExprKind::Assign {
                    target: Box::new(Expr::synth(
                        ExprKind::Field {
                            obj: Some(Box::new(Expr::local(box_l, JType::class(int_ref_ty)))),
                            field: elem_field,
                        },
                        JType::INT,
                    )),
                    op: None,
                    value: Box::new(Expr::lit(Literal::Int(1), JType::INT)),
                },
                JType::INT,
            )),
            Stmt::Return(Some(Expr::local(box_l, JType::class(int_ref_ty)))),
        ];

        let mut cls = ClassAst::new(holder_cid, holder_ty, AccessFlags(0));
        cls.members.push(MemberAst::Method(mk_method(
            m_id,
            MethodKind::Instance,
            AccessFlags(0),
            JType::class(int_ref_ty),
            vec![],
            body,
        )));
        let mut unit = UnitAst::new(holder_cid, vec![cls]);

        assert!(!run_on_unit(
            program,
            full_plan,
            uid,
            &mut unit,
            "captured var"
        ));
        let MemberAst::Method(m) = &unit.classes[0].members[0] else {
            panic!();
        };
        assert_eq!(m.body.local(box_l).unwrap().ty, JType::class(int_ref_ty));
        assert!(
            m.kotlin_log
                .iter()
                .any(|(p, l)| *p == "captured var" && matches!(l, KLog::Refused(_)))
        );
    });
}

// ---------------------------------------------------------------------------
// 3. Class lambda + fold_at_site (positive single-site, negative multi-INSTANCE, R8 group)
// ---------------------------------------------------------------------------

#[test]
fn class_lambda_folds_d8_holder_lambda_and_hides_helper() {
    let path = plan_util::fixtures_dir().join("dex/kotlin-lambdas.dex");
    setup_plan_on_fixture(&path, |program, full_plan, _| {
        let (uid, holder_cid, holder_ty) =
            find_unit_for_desc(program, full_plan, "Lfx/kotlin/lambdas/Holder;");
        let (_, lam0_cid, lam0_ty) =
            find_unit_for_desc(program, full_plan, "Lfx/kotlin/lambdas/Holder$0;");
        let fn0_ty = program
            .symbols()
            .lookup_type("Lkotlin/jvm/functions/Function0;")
            .unwrap();
        let obj_ty = program.object_type();
        let holder_def = program.get_class_by_id(holder_cid).unwrap();
        let lam0_def = program.get_class_by_id(lam0_cid).unwrap();

        let maker_id = holder_def
            .methods
            .iter()
            .find(|m| {
                program
                    .symbols()
                    .get_string(program.symbols().method(m.id).name)
                    == Some("maker")
            })
            .unwrap()
            .id;
        let helper_id = holder_def
            .methods
            .iter()
            .find(|m| {
                program
                    .symbols()
                    .get_string(program.symbols().method(m.id).name)
                    == Some("maker$lambda$0")
            })
            .unwrap()
            .id;
        let base_field = holder_def.fields[0].id;
        let f0_field = lam0_def.fields[0].id;
        let lam0_ctor = lam0_def
            .methods
            .iter()
            .find(|m| {
                program
                    .symbols()
                    .get_string(program.symbols().method(m.id).name)
                    == Some("<init>")
            })
            .unwrap()
            .id;
        let lam0_invoke = lam0_def
            .methods
            .iter()
            .find(|m| {
                program
                    .symbols()
                    .get_string(program.symbols().method(m.id).name)
                    == Some("invoke")
            })
            .unwrap()
            .id;

        // Build `Holder` with `maker()` -> `return new Holder$0(this);` and `maker$lambda$0(h)` -> `return h.base + 1;`.
        let mut holder_cls = ClassAst::new(holder_cid, holder_ty, AccessFlags(0x1));
        let mut maker_body = Body::new();
        maker_body.stmts.push(Stmt::Return(Some(Expr::synth(
            ExprKind::New {
                outer: None,
                ty: JType::class(lam0_ty),
                ctor: Some(lam0_ctor),
                args: vec![Expr::synth(ExprKind::This, JType::class(holder_ty))],
                body: None,
            },
            JType::class(fn0_ty),
        ))));
        holder_cls.members.push(MemberAst::Method(mk_method(
            maker_id,
            MethodKind::Instance,
            AccessFlags(0x1),
            JType::class(fn0_ty),
            vec![],
            maker_body,
        )));

        let mut helper_body = Body::new();
        let hp0 = helper_body
            .add_local(LocalDecl::var(JType::class(holder_ty)))
            .unwrap();
        helper_body.local_mut(hp0).unwrap().role = LocalRole::Param;
        helper_body.stmts.push(Stmt::Return(Some(Expr::synth(
            ExprKind::Binary {
                op: JBinOp::Add,
                l: Box::new(Expr::synth(
                    ExprKind::Field {
                        obj: Some(Box::new(Expr::local(hp0, JType::class(holder_ty)))),
                        field: base_field,
                    },
                    JType::INT,
                )),
                r: Box::new(Expr::lit(Literal::Int(1), JType::INT)),
            },
            JType::INT,
        ))));
        holder_cls.members.push(MemberAst::Method(mk_method(
            helper_id,
            MethodKind::Static,
            AccessFlags(0x18), // static final
            JType::INT,
            vec![JParam {
                local: hp0,
                annotations: vec![],
            }],
            helper_body,
        )));

        // Build `Holder$0` with `f$0`, `<init>(h)`, and `invoke()`.
        let mut lam_cls = ClassAst::new(lam0_cid, lam0_ty, AccessFlags(0x1011));
        lam_cls.superclass = Some(JType::class(obj_ty));
        lam_cls.interfaces = vec![JType::class(fn0_ty)];
        lam_cls.members.push(MemberAst::Field(FieldAst::new(
            f0_field,
            AccessFlags(0x1011),
            JType::class(holder_ty),
        )));

        let mut ctor_body = Body::new();
        let cp0 = ctor_body
            .add_local(LocalDecl::var(JType::class(holder_ty)))
            .unwrap();
        ctor_body.local_mut(cp0).unwrap().role = LocalRole::Param;
        ctor_body.stmts.push(Stmt::CtorCall {
            kind: CtorKind::Super,
            outer: None,
            ctor: None,
            args: vec![],
            implicit: true,
        });
        ctor_body.stmts.push(Stmt::Expr(Expr::synth(
            ExprKind::Assign {
                target: Box::new(Expr::synth(
                    ExprKind::Field {
                        obj: Some(Box::new(Expr::synth(ExprKind::This, JType::class(lam0_ty)))),
                        field: f0_field,
                    },
                    JType::class(holder_ty),
                )),
                op: None,
                value: Box::new(Expr::local(cp0, JType::class(holder_ty))),
            },
            JType::class(holder_ty),
        )));
        lam_cls.members.push(MemberAst::Method(mk_method(
            lam0_ctor,
            MethodKind::Constructor,
            AccessFlags(0x1001),
            JType::VOID,
            vec![JParam {
                local: cp0,
                annotations: vec![],
            }],
            ctor_body,
        )));

        let mut inv_body = Body::new();
        inv_body.stmts.push(Stmt::Return(Some(Expr::synth(
            ExprKind::Call {
                recv: None,
                target: InvokeTarget::Method(helper_id),
                kind: InvokeKind::Static,
                type_args: vec![],
                args: vec![Expr::synth(
                    ExprKind::Field {
                        obj: Some(Box::new(Expr::synth(ExprKind::This, JType::class(lam0_ty)))),
                        field: f0_field,
                    },
                    JType::class(holder_ty),
                )],
            },
            JType::INT,
        ))));
        lam_cls.members.push(MemberAst::Method(mk_method(
            lam0_invoke,
            MethodKind::Instance,
            AccessFlags(0x11),
            JType::class(obj_ty),
            vec![],
            inv_body,
        )));

        let mut unit = UnitAst::new(holder_cid, vec![holder_cls, lam_cls]);
        assert!(run_on_unit(
            program,
            full_plan,
            uid,
            &mut unit,
            "class lambda"
        ));
        assert!(
            unit.class(lam0_cid).unwrap().hidden.is_some(),
            "Holder$0 should be hidden"
        );
        assert!(
            unit.method(helper_id).unwrap().1.hidden.is_some(),
            "maker$lambda$0 should be hidden"
        );

        let (_, maker_m) = unit.method(maker_id).unwrap();
        let Stmt::Return(Some(e)) = &maker_m.body.stmts[0] else {
            panic!();
        };
        let ExprKind::KLambda(kl) = &e.kind else {
            panic!("expected KLambda, got {:?}", e.kind);
        };
        assert_eq!(
            kl.origin,
            LambdaOrigin::D8Class {
                class: lam0_cid,
                forwarder: Some(lam0_invoke)
            }
        );
        assert!(kl.body.value.is_some(), "body should be `this.base + 1`");
    });
}

#[test]
fn class_lambda_negative_refuses_instance_read_at_multiple_sites() {
    let path = plan_util::fixtures_dir().join("dex/kotlin-legacy.dex");
    setup_plan_on_fixture(&path, |program, full_plan, _| {
        let (uid, top_cid, top_ty) =
            find_unit_for_desc(program, full_plan, "Lfx/kotlin/legacy/LegacyKt;");
        let (_, sq_cid, sq_ty) = find_unit_for_desc(
            program,
            full_plan,
            "Lfx/kotlin/legacy/LegacyKt$lambdas$square$1;",
        );
        let lam_base = program
            .symbols()
            .lookup_type("Lkotlin/jvm/internal/Lambda;")
            .unwrap();
        let fn1_ty = program
            .symbols()
            .lookup_type("Lkotlin/jvm/functions/Function1;")
            .unwrap();
        let sq_def = program.get_class_by_id(sq_cid).unwrap();
        let inst_f = sq_def.fields[0].id;
        let sq_clinit = sq_def
            .methods
            .iter()
            .find(|m| {
                program
                    .symbols()
                    .get_string(program.symbols().method(m.id).name)
                    == Some("<clinit>")
            })
            .unwrap()
            .id;
        let sq_ctor = sq_def
            .methods
            .iter()
            .find(|m| {
                program
                    .symbols()
                    .get_string(program.symbols().method(m.id).name)
                    == Some("<init>")
            })
            .unwrap()
            .id;
        let sq_inv = sq_def
            .methods
            .iter()
            .find(|m| {
                !m.access.is_bridge()
                    && program
                        .symbols()
                        .get_string(program.symbols().method(m.id).name)
                        == Some("invoke")
            })
            .unwrap()
            .id;
        let top_m = program.get_class_by_id(top_cid).unwrap().methods[0].id;

        // Read `INSTANCE` TWICE in `top_m`!
        let mut top_cls = ClassAst::new(top_cid, top_ty, AccessFlags(0x1));
        let mut top_body = Body::new();
        let read_inst = || {
            Expr::synth(
                ExprKind::Field {
                    obj: None,
                    field: inst_f,
                },
                JType::class(sq_ty),
            )
        };
        top_body.stmts.push(Stmt::Expr(read_inst()));
        top_body.stmts.push(Stmt::Return(Some(read_inst())));
        top_cls.members.push(MemberAst::Method(mk_method(
            top_m,
            MethodKind::Static,
            AccessFlags(0x9),
            JType::class(fn1_ty),
            vec![],
            top_body,
        )));

        let mut sq_cls = ClassAst::new(sq_cid, sq_ty, AccessFlags(0x10));
        sq_cls.superclass = Some(JType::class(lam_base));
        sq_cls.interfaces = vec![JType::class(fn1_ty)];
        sq_cls.members.push(MemberAst::Field(FieldAst::new(
            inst_f,
            AccessFlags(0x19),
            JType::class(sq_ty),
        )));
        let mut clinit_b = Body::new();
        clinit_b.stmts.push(Stmt::Expr(Expr::synth(
            ExprKind::Assign {
                target: Box::new(read_inst()),
                op: None,
                value: Box::new(Expr::synth(
                    ExprKind::New {
                        outer: None,
                        ty: JType::class(sq_ty),
                        ctor: Some(sq_ctor),
                        args: vec![],
                        body: None,
                    },
                    JType::class(sq_ty),
                )),
            },
            JType::class(sq_ty),
        )));
        sq_cls.members.push(MemberAst::Method(mk_method(
            sq_clinit,
            MethodKind::StaticInit,
            AccessFlags(0x8),
            JType::VOID,
            vec![],
            clinit_b,
        )));
        let mut ctor_b = Body::new();
        ctor_b.stmts.push(Stmt::CtorCall {
            kind: CtorKind::Super,
            outer: None,
            ctor: None,
            args: vec![Expr::lit(Literal::Int(1), JType::INT)],
            implicit: false,
        });
        sq_cls.members.push(MemberAst::Method(mk_method(
            sq_ctor,
            MethodKind::Constructor,
            AccessFlags(0),
            JType::VOID,
            vec![],
            ctor_b,
        )));
        let mut inv_b = Body::new();
        let ip0 = inv_b.add_local(LocalDecl::var(JType::INT)).unwrap();
        inv_b.local_mut(ip0).unwrap().role = LocalRole::Param;
        inv_b
            .stmts
            .push(Stmt::Return(Some(Expr::local(ip0, JType::INT))));
        sq_cls.members.push(MemberAst::Method(mk_method(
            sq_inv,
            MethodKind::Instance,
            AccessFlags(0x11),
            JType::INT,
            vec![JParam {
                local: ip0,
                annotations: vec![],
            }],
            inv_b,
        )));

        let mut unit = UnitAst::new(top_cid, vec![top_cls, sq_cls]);
        assert!(!run_on_unit(
            program,
            full_plan,
            uid,
            &mut unit,
            "class lambda"
        ));
        assert!(unit.class(sq_cid).unwrap().hidden.is_none());
        assert!(
            unit.class(sq_cid)
                .unwrap()
                .kotlin_log
                .iter()
                .any(|(p, l)| *p == "class lambda" && matches!(l, KLog::Refused(_)))
        );
    });
}

#[test]
fn class_lambda_folds_r8_lambda_group_switch() {
    let path = plan_util::fixtures_dir().join("dex/kotlin-lambdas.dex");
    setup_plan_on_fixture(&path, |program, full_plan, _| {
        let (uid, holder_cid, holder_ty) =
            find_unit_for_desc(program, full_plan, "Lfx/kotlin/lambdas/Holder;");
        let (_, grp_cid, grp_ty) =
            find_unit_for_desc(program, full_plan, "Lfx/kotlin/lambdas/Holder$0;");
        let fn0_ty = program
            .symbols()
            .lookup_type("Lkotlin/jvm/functions/Function0;")
            .unwrap();
        let obj_ty = program.object_type();
        let holder_def = program.get_class_by_id(holder_cid).unwrap();
        let grp_def = program.get_class_by_id(grp_cid).unwrap();
        let maker_id = holder_def.methods[0].id;
        let id_field = grp_def.fields[0].id;
        let grp_ctor = grp_def
            .methods
            .iter()
            .find(|m| {
                program
                    .symbols()
                    .get_string(program.symbols().method(m.id).name)
                    == Some("<init>")
            })
            .unwrap()
            .id;
        let grp_invoke = grp_def
            .methods
            .iter()
            .find(|m| {
                program
                    .symbols()
                    .get_string(program.symbols().method(m.id).name)
                    == Some("invoke")
            })
            .unwrap()
            .id;

        // Caller creates `new G(0)` and `new G(1)`.
        let mut holder_cls = ClassAst::new(holder_cid, holder_ty, AccessFlags(0x1));
        let mut body = Body::new();
        let mk_new = |k: i32| {
            Expr::synth(
                ExprKind::New {
                    outer: None,
                    ty: JType::class(grp_ty),
                    ctor: Some(grp_ctor),
                    args: vec![Expr::lit(Literal::Int(k), JType::INT)],
                    body: None,
                },
                JType::class(fn0_ty),
            )
        };
        body.stmts.push(Stmt::Expr(mk_new(0)));
        body.stmts.push(Stmt::Return(Some(mk_new(1))));
        holder_cls.members.push(MemberAst::Method(mk_method(
            maker_id,
            MethodKind::Instance,
            AccessFlags(0x1),
            JType::class(fn0_ty),
            vec![],
            body,
        )));

        // Group class `G`: `<init>(int id)` stores `this.id = id`; `invoke()` switches on `this.id`.
        let mut grp_cls = ClassAst::new(grp_cid, grp_ty, AccessFlags(0x1011));
        grp_cls.superclass = Some(JType::class(obj_ty));
        grp_cls.interfaces = vec![JType::class(fn0_ty)];
        grp_cls.members.push(MemberAst::Field(FieldAst::new(
            id_field,
            AccessFlags(0x1011),
            JType::Prim(Prim::Int),
        )));
        let mut ctor_b = Body::new();
        let cp0 = ctor_b.add_local(LocalDecl::var(JType::INT)).unwrap();
        ctor_b.local_mut(cp0).unwrap().role = LocalRole::Param;
        ctor_b.stmts.push(Stmt::CtorCall {
            kind: CtorKind::Super,
            outer: None,
            ctor: None,
            args: vec![],
            implicit: true,
        });
        ctor_b.stmts.push(Stmt::Expr(Expr::synth(
            ExprKind::Assign {
                target: Box::new(Expr::synth(
                    ExprKind::Field {
                        obj: Some(Box::new(Expr::synth(ExprKind::This, JType::class(grp_ty)))),
                        field: id_field,
                    },
                    JType::INT,
                )),
                op: None,
                value: Box::new(Expr::local(cp0, JType::INT)),
            },
            JType::INT,
        )));
        grp_cls.members.push(MemberAst::Method(mk_method(
            grp_ctor,
            MethodKind::Constructor,
            AccessFlags(0x1001),
            JType::VOID,
            vec![JParam {
                local: cp0,
                annotations: vec![],
            }],
            ctor_b,
        )));

        let mut inv_b = Body::new();
        inv_b.stmts.push(Stmt::Switch {
            subject: Expr::synth(
                ExprKind::Field {
                    obj: Some(Box::new(Expr::synth(ExprKind::This, JType::class(grp_ty)))),
                    field: id_field,
                },
                JType::INT,
            ),
            cases: vec![
                Case {
                    labels: vec![CaseLabel::Lit(Literal::Int(0))],
                    is_default: false,
                    body: vec![Stmt::Return(Some(Expr::lit(Literal::Int(10), JType::INT)))],
                },
                Case {
                    labels: vec![],
                    is_default: true,
                    body: vec![Stmt::Return(Some(Expr::lit(Literal::Int(20), JType::INT)))],
                },
            ],
        });
        grp_cls.members.push(MemberAst::Method(mk_method(
            grp_invoke,
            MethodKind::Instance,
            AccessFlags(0x11),
            JType::class(obj_ty),
            vec![],
            inv_b,
        )));

        let mut unit = UnitAst::new(holder_cid, vec![holder_cls, grp_cls]);
        assert!(run_on_unit(
            program,
            full_plan,
            uid,
            &mut unit,
            "class lambda"
        ));
        assert!(unit.class(grp_cid).unwrap().hidden.is_some());
        let (_, m) = unit.method(maker_id).unwrap();
        assert!(
            matches!(&m.body.stmts[0], Stmt::Expr(e) if matches!(e.kind, ExprKind::KLambda(_)))
        );
        assert!(
            matches!(&m.body.stmts[1], Stmt::Return(Some(e)) if matches!(e.kind, ExprKind::KLambda(_)))
        );
    });
}

// ---------------------------------------------------------------------------
// 4. Function reference row (positive + negative renamed target)
// ---------------------------------------------------------------------------

#[test]
fn function_reference_folds_top_bound_ctor_and_refuses_renamed() {
    let path = plan_util::fixtures_dir().join("dex/kotlin-legacy.dex");
    setup_plan_on_fixture(&path, |program, full_plan, _| {
        let (uid, top_cid, top_ty) =
            find_unit_for_desc(program, full_plan, "Lfx/kotlin/legacy/LegacyKt;");
        let (_, ref_cid, ref_ty) = find_unit_for_desc(
            program,
            full_plan,
            "Lfx/kotlin/legacy/LegacyKt$references$top$1;",
        );
        let fn1_ty = program
            .symbols()
            .lookup_type("Lkotlin/jvm/functions/Function1;")
            .unwrap();
        let ref_base = program
            .symbols()
            .lookup_type("Lkotlin/jvm/internal/FunctionReferenceImpl;")
            .unwrap();
        let ref_def = program.get_class_by_id(ref_cid).unwrap();
        let inst_f = ref_def.fields[0].id;
        let ref_clinit = ref_def
            .methods
            .iter()
            .find(|m| {
                program
                    .symbols()
                    .get_string(program.symbols().method(m.id).name)
                    == Some("<clinit>")
            })
            .unwrap()
            .id;
        let ref_ctor = ref_def
            .methods
            .iter()
            .find(|m| {
                program
                    .symbols()
                    .get_string(program.symbols().method(m.id).name)
                    == Some("<init>")
            })
            .unwrap()
            .id;
        let top_m = program.get_class_by_id(top_cid).unwrap().methods[0].id;
        let str_ty = program.symbols().lookup_type("Ljava/lang/String;").unwrap();
        let cls_ty = program.symbols().lookup_type("Ljava/lang/Class;").unwrap();

        let make_unit = |ref_name: &str, ref_sig: &str| {
            let mut top_cls = ClassAst::new(top_cid, top_ty, AccessFlags(0x1));
            let mut body = Body::new();
            body.stmts.push(Stmt::Return(Some(Expr::synth(
                ExprKind::Field {
                    obj: None,
                    field: inst_f,
                },
                JType::class(ref_ty),
            ))));
            top_cls.members.push(MemberAst::Method(mk_method(
                top_m,
                MethodKind::Static,
                AccessFlags(0x9),
                JType::class(fn1_ty),
                vec![],
                body,
            )));

            let mut ref_cls = ClassAst::new(ref_cid, ref_ty, AccessFlags(0x1010));
            ref_cls.superclass = Some(JType::class(ref_base));
            ref_cls.interfaces = vec![JType::class(fn1_ty)];
            ref_cls.members.push(MemberAst::Field(FieldAst::new(
                inst_f,
                AccessFlags(0x19),
                JType::class(ref_ty),
            )));
            let mut clinit_b = Body::new();
            clinit_b.stmts.push(Stmt::Expr(Expr::synth(
                ExprKind::Assign {
                    target: Box::new(Expr::synth(
                        ExprKind::Field {
                            obj: None,
                            field: inst_f,
                        },
                        JType::class(ref_ty),
                    )),
                    op: None,
                    value: Box::new(Expr::synth(
                        ExprKind::New {
                            outer: None,
                            ty: JType::class(ref_ty),
                            ctor: Some(ref_ctor),
                            args: vec![],
                            body: None,
                        },
                        JType::class(ref_ty),
                    )),
                },
                JType::class(ref_ty),
            )));
            ref_cls.members.push(MemberAst::Method(mk_method(
                ref_clinit,
                MethodKind::StaticInit,
                AccessFlags(0x8),
                JType::VOID,
                vec![],
                clinit_b,
            )));
            let mut ctor_b = Body::new();
            ctor_b.stmts.push(Stmt::CtorCall {
                kind: CtorKind::Super,
                outer: None,
                ctor: None,
                args: vec![
                    Expr::lit(Literal::Int(1), JType::INT),
                    Expr::synth(
                        ExprKind::ClassLit(JType::class(top_ty)),
                        JType::class(cls_ty),
                    ),
                    Expr::lit(Literal::Str(ref_name.into()), JType::class(str_ty)),
                    Expr::lit(Literal::Str(ref_sig.into()), JType::class(str_ty)),
                    Expr::lit(Literal::Int(1), JType::INT),
                ],
                implicit: false,
            });
            ref_cls.members.push(MemberAst::Method(mk_method(
                ref_ctor,
                MethodKind::Constructor,
                AccessFlags(0),
                JType::VOID,
                vec![],
                ctor_b,
            )));
            UnitAst::new(top_cid, vec![top_cls, ref_cls])
        };

        // Positive: `twice` resolves on `LegacyKt`.
        let mut pos_unit = make_unit("twice", "twice(I)I");
        assert!(run_on_unit(
            program,
            full_plan,
            uid,
            &mut pos_unit,
            "function reference"
        ));
        let (_, m) = pos_unit.method(top_m).unwrap();
        let Stmt::Return(Some(e)) = &m.body.stmts[0] else {
            panic!();
        };
        assert!(matches!(
            &e.kind,
            ExprKind::CallableRef {
                recv: None,
                target: RefTarget::Method(_),
                origin: Some(c),
            } if *c == ref_cid
        ));

        // Negative: `"renamedAway"` does not resolve -> refused!
        let mut neg_unit = make_unit("renamedAway", "renamedAway(I)I");
        assert!(!run_on_unit(
            program,
            full_plan,
            uid,
            &mut neg_unit,
            "function reference"
        ));
        assert!(
            neg_unit
                .class(ref_cid)
                .unwrap()
                .kotlin_log
                .iter()
                .any(|(p, l)| *p == "function reference" && matches!(l, KLog::Refused(_)))
        );
    });
}

// ---------------------------------------------------------------------------
// 5. SAM form row (positive fun-interface bare, negative direct return keeps Sam { .. })
// ---------------------------------------------------------------------------

#[test]
fn sam_form_bare_on_fun_interface_call_and_kept_on_return() {
    let path = plan_util::fixtures_dir().join("dex/kotlin-lambdas.dex");
    setup_plan_on_fixture(&path, |program, full_plan, _| {
        let (uid, kt_cid, kt_ty) =
            find_unit_for_desc(program, full_plan, "Lfx/kotlin/lambdas/LambdasKt;");
        let tf_ty = program
            .symbols()
            .lookup_type("Lfx/kotlin/lambdas/Transformer;")
            .expect("Transformer");
        let kt_def = program.get_class_by_id(kt_cid).unwrap();
        let transform_all = kt_def
            .methods
            .iter()
            .find(|m| {
                program
                    .symbols()
                    .get_string(program.symbols().method(m.id).name)
                    == Some("transformAll")
            })
            .unwrap()
            .id;
        let caller_m = kt_def
            .methods
            .iter()
            .find(|m| {
                program
                    .symbols()
                    .get_string(program.symbols().method(m.id).name)
                    == Some("useTransformer")
            })
            .unwrap()
            .id;

        let mk_sam_lambda = || {
            Expr::synth(
                ExprKind::KLambda(Box::new(KLambda {
                    params: vec![],
                    body: KBlock::value(Expr::lit(Literal::Int(1), JType::INT)),
                    suspend: false,
                    composable: false,
                    receiver: None,
                    sam_ctor: Some(tf_ty),
                    origin: LambdaOrigin::Impl(caller_m),
                })),
                JType::class(tf_ty),
            )
        };

        let mut body = Body::new();
        // Positive: `transformAll(null, Transformer { 1 })` -> `sam_ctor` cleared to `None`!
        body.stmts.push(Stmt::Expr(Expr::synth(
            ExprKind::Call {
                recv: None,
                target: InvokeTarget::Method(transform_all),
                kind: InvokeKind::Static,
                type_args: vec![],
                args: vec![
                    Expr::lit(Literal::Null, JType::Array(Box::new(JType::INT))),
                    mk_sam_lambda(),
                ],
            },
            JType::Array(Box::new(JType::INT)),
        )));
        // Negative: `return Transformer { 1 };` -> `sam_ctor` MUST stay `Some(tf_ty)`!
        body.stmts.push(Stmt::Return(Some(mk_sam_lambda())));

        let mut cls = ClassAst::new(kt_cid, kt_ty, AccessFlags(0x1));
        cls.members.push(MemberAst::Method(mk_method(
            caller_m,
            MethodKind::Static,
            AccessFlags(0x9),
            JType::class(tf_ty),
            vec![],
            body,
        )));
        let mut unit = UnitAst::new(kt_cid, vec![cls]);

        assert!(run_on_unit(program, full_plan, uid, &mut unit, "SAM form"));
        let (_, m) = unit.method(caller_m).unwrap();
        let Stmt::Expr(call_e) = &m.body.stmts[0] else {
            panic!();
        };
        let ExprKind::Call { args, .. } = &call_e.kind else {
            panic!();
        };
        let ExprKind::KLambda(arg_kl) = &args[1].kind else {
            panic!();
        };
        assert_eq!(
            arg_kl.sam_ctor, None,
            "bare lambda allowed for fun interface parameter"
        );

        let Stmt::Return(Some(ret_e)) = &m.body.stmts[1] else {
            panic!();
        };
        let ExprKind::KLambda(ret_kl) = &ret_e.kind else {
            panic!();
        };
        assert_eq!(
            ret_kl.sam_ctor,
            Some(tf_ty),
            "direct return must keep SAM constructor"
        );
    });
}

#[test]
fn function_reference_folds_already_anonymous_bound_ref() {
    let path = plan_util::fixtures_dir().join("dex/kotlin-legacy.dex");
    setup_plan_on_fixture(&path, |program, full_plan, _| {
        let (uid, top_cid, top_ty) =
            find_unit_for_desc(program, full_plan, "Lfx/kotlin/legacy/LegacyKt;");
        let (_, ref_cid, ref_ty) = find_unit_for_desc(
            program,
            full_plan,
            "Lfx/kotlin/legacy/LegacyKt$references$bound$1;",
        );
        let scaler_ty = program
            .symbols()
            .lookup_type("Lfx/kotlin/legacy/Scaler;")
            .unwrap();
        let fn1_ty = program
            .symbols()
            .lookup_type("Lkotlin/jvm/functions/Function1;")
            .unwrap();
        let ref_base = program
            .symbols()
            .lookup_type("Lkotlin/jvm/internal/FunctionReferenceImpl;")
            .unwrap();
        let ref_def = program.get_class_by_id(ref_cid).unwrap();
        let ref_ctor = ref_def
            .methods
            .iter()
            .find(|m| {
                program
                    .symbols()
                    .get_string(program.symbols().method(m.id).name)
                    == Some("<init>")
            })
            .unwrap()
            .id;
        let top_m = program.get_class_by_id(top_cid).unwrap().methods[0].id;
        let str_ty = program.symbols().lookup_type("Ljava/lang/String;").unwrap();
        let cls_ty = program.symbols().lookup_type("Ljava/lang/Class;").unwrap();
        let obj_ty = program.object_type();

        let mut top_cls = ClassAst::new(top_cid, top_ty, AccessFlags(0x1));
        let mut body = Body::new();
        let recv_l = body
            .add_local(LocalDecl::var(JType::class(scaler_ty)))
            .unwrap();
        // Simulate `COMMON`'s `"anonymous classes"` having folded `new bound$1(recv_l)` into
        // `ExprKind::New { ty: FunctionReferenceImpl, args: [1, recv_l, Scaler.class, "scale", "scale(I)I", 0], body: Some(ref_cid) }`
        // and hidden BOTH `ref_cid` and `ref_cid.<init>` with `HideKind::Anonymous`!
        body.stmts.push(Stmt::Return(Some(Expr::synth(
            ExprKind::New {
                outer: None,
                ty: JType::class(ref_base),
                ctor: Some(ref_ctor),
                args: vec![
                    Expr::lit(Literal::Int(1), JType::INT),
                    Expr::local(recv_l, JType::class(scaler_ty)),
                    Expr::synth(
                        ExprKind::ClassLit(JType::class(scaler_ty)),
                        JType::class(cls_ty),
                    ),
                    Expr::lit(Literal::Str("scale".into()), JType::class(str_ty)),
                    Expr::lit(Literal::Str("scale(I)I".into()), JType::class(str_ty)),
                    Expr::lit(Literal::Int(0), JType::INT),
                ],
                body: Some(ref_cid),
            },
            JType::class(fn1_ty),
        ))));
        top_cls.members.push(MemberAst::Method(mk_method(
            top_m,
            MethodKind::Static,
            AccessFlags(0x9),
            JType::class(fn1_ty),
            vec![],
            body,
        )));

        let mut ref_cls = ClassAst::new(ref_cid, ref_ty, AccessFlags(0x1010));
        ref_cls.superclass = Some(JType::class(ref_base));
        ref_cls.interfaces = vec![JType::class(fn1_ty)];
        ref_cls.hidden = Some(dexrs_ast::HiddenReason::new(dexrs_ast::HideKind::Anonymous));
        let mut ctor_b = Body::new();
        let cp0 = ctor_b
            .add_local(LocalDecl::var(JType::class(obj_ty)))
            .unwrap();
        ctor_b.local_mut(cp0).unwrap().role = LocalRole::Param;
        ctor_b.stmts.push(Stmt::CtorCall {
            kind: CtorKind::Super,
            outer: None,
            ctor: None,
            args: vec![
                Expr::lit(Literal::Int(1), JType::INT),
                Expr::local(cp0, JType::class(obj_ty)),
                Expr::synth(
                    ExprKind::ClassLit(JType::class(scaler_ty)),
                    JType::class(cls_ty),
                ),
                Expr::lit(Literal::Str("scale".into()), JType::class(str_ty)),
                Expr::lit(Literal::Str("scale(I)I".into()), JType::class(str_ty)),
                Expr::lit(Literal::Int(0), JType::INT),
            ],
            implicit: false,
        });
        let mut ctor_m = mk_method(
            ref_ctor,
            MethodKind::Constructor,
            AccessFlags(0),
            JType::VOID,
            vec![JParam {
                local: cp0,
                annotations: vec![],
            }],
            ctor_b,
        );
        ctor_m.hidden = Some(dexrs_ast::HiddenReason::new(dexrs_ast::HideKind::Anonymous));
        ref_cls.members.push(MemberAst::Method(ctor_m));

        let mut unit = UnitAst::new(top_cid, vec![top_cls, ref_cls]);
        assert!(run_on_unit(
            program,
            full_plan,
            uid,
            &mut unit,
            "function reference"
        ));
        let (_, m) = unit.method(top_m).unwrap();
        let Stmt::Return(Some(e)) = &m.body.stmts[0] else {
            panic!();
        };
        assert!(matches!(
            &e.kind,
            ExprKind::CallableRef {
                recv: Some(r),
                target: RefTarget::Method(_),
                origin: Some(c),
            } if *c == ref_cid && matches!(r.kind, ExprKind::Local(l) if l == recv_l)
        ));
    });
}

#[test]
fn class_lambda_folds_this_capture_and_tier4_ctor_clinit_bridge() {
    // 1. Regression test: capturing `ExprKind::This` from the enclosing class must NOT be
    // rejected as a bare `this` of the lambda class itself!
    let path = plan_util::fixtures_dir().join("dex/kotlin-lambdas.dex");
    setup_plan_on_fixture(&path, |program, full_plan, _| {
        let (uid, holder_cid, holder_ty) =
            find_unit_for_desc(program, full_plan, "Lfx/kotlin/lambdas/Holder;");
        let (_, lam_cid, lam_ty) =
            find_unit_for_desc(program, full_plan, "Lfx/kotlin/lambdas/Holder$0;");
        let fn0_ty = program
            .symbols()
            .lookup_type("Lkotlin/jvm/functions/Function0;")
            .unwrap();
        let obj_ty = program.object_type();
        let holder_def = program.get_class_by_id(holder_cid).unwrap();
        let lam_def = program.get_class_by_id(lam_cid).unwrap();
        let maker_id = holder_def.methods[0].id;
        let cap_field = lam_def.fields[0].id;
        let lam_ctor = lam_def
            .methods
            .iter()
            .find(|m| {
                program
                    .symbols()
                    .get_string(program.symbols().method(m.id).name)
                    == Some("<init>")
            })
            .unwrap()
            .id;
        let lam_invoke = lam_def
            .methods
            .iter()
            .find(|m| {
                program
                    .symbols()
                    .get_string(program.symbols().method(m.id).name)
                    == Some("invoke")
            })
            .unwrap()
            .id;

        let mut holder_cls = ClassAst::new(holder_cid, holder_ty, AccessFlags(0x1));
        let mut maker_b = Body::new();
        maker_b.stmts.push(Stmt::Return(Some(Expr::synth(
            ExprKind::New {
                outer: None,
                ty: JType::class(lam_ty),
                ctor: Some(lam_ctor),
                args: vec![Expr::synth(ExprKind::This, JType::class(holder_ty))],
                body: None,
            },
            JType::class(fn0_ty),
        ))));
        holder_cls.members.push(MemberAst::Method(mk_method(
            maker_id,
            MethodKind::Instance,
            AccessFlags(0x1),
            JType::class(fn0_ty),
            vec![],
            maker_b,
        )));

        let mut lam_cls = ClassAst::new(lam_cid, lam_ty, AccessFlags(0x1011));
        lam_cls.superclass = Some(JType::class(obj_ty));
        lam_cls.interfaces = vec![JType::class(fn0_ty)];
        lam_cls.members.push(MemberAst::Field(FieldAst::new(
            cap_field,
            AccessFlags(0x1011),
            JType::class(holder_ty),
        )));
        let mut ctor_b = Body::new();
        let cp0 = ctor_b
            .add_local(LocalDecl::var(JType::class(holder_ty)))
            .unwrap();
        ctor_b.local_mut(cp0).unwrap().role = LocalRole::Param;
        ctor_b.stmts.push(Stmt::CtorCall {
            kind: CtorKind::Super,
            outer: None,
            ctor: None,
            args: vec![],
            implicit: true,
        });
        ctor_b.stmts.push(Stmt::Expr(Expr::synth(
            ExprKind::Assign {
                target: Box::new(Expr::synth(
                    ExprKind::Field {
                        obj: Some(Box::new(Expr::synth(ExprKind::This, JType::class(lam_ty)))),
                        field: cap_field,
                    },
                    JType::class(holder_ty),
                )),
                op: None,
                value: Box::new(Expr::local(cp0, JType::class(holder_ty))),
            },
            JType::class(holder_ty),
        )));
        lam_cls.members.push(MemberAst::Method(mk_method(
            lam_ctor,
            MethodKind::Constructor,
            AccessFlags(0x1001),
            JType::VOID,
            vec![JParam {
                local: cp0,
                annotations: vec![],
            }],
            ctor_b,
        )));
        let mut inv_b = Body::new();
        inv_b.stmts.push(Stmt::Return(Some(Expr::synth(
            ExprKind::Field {
                obj: Some(Box::new(Expr::synth(ExprKind::This, JType::class(lam_ty)))),
                field: cap_field,
            },
            JType::class(holder_ty),
        ))));
        lam_cls.members.push(MemberAst::Method(mk_method(
            lam_invoke,
            MethodKind::Instance,
            AccessFlags(0x11),
            JType::class(obj_ty),
            vec![],
            inv_b,
        )));

        let mut unit = UnitAst::new(holder_cid, vec![holder_cls, lam_cls]);
        assert!(run_on_unit(
            program,
            full_plan,
            uid,
            &mut unit,
            "class lambda"
        ));
        assert!(unit.class(lam_cid).unwrap().hidden.is_some());
    });

    // 2. Regression test: Kotlin `Lambda` subclass whose `<clinit>`, `<init>`, and bridge
    // `invoke` dropped to Tier 3/4 (`has_no_body()`) still folds via IR fallback!
    let legacy = plan_util::fixtures_dir().join("dex/kotlin-legacy.dex");
    setup_plan_on_fixture(&legacy, |program, full_plan, _| {
        let (uid, top_cid, top_ty) =
            find_unit_for_desc(program, full_plan, "Lfx/kotlin/legacy/LegacyKt;");
        let (_, sq_cid, sq_ty) = find_unit_for_desc(
            program,
            full_plan,
            "Lfx/kotlin/legacy/LegacyKt$lambdas$square$1;",
        );
        let lam_base = program
            .symbols()
            .lookup_type("Lkotlin/jvm/internal/Lambda;")
            .unwrap();
        let fn1_ty = program
            .symbols()
            .lookup_type("Lkotlin/jvm/functions/Function1;")
            .unwrap();
        let sq_def = program.get_class_by_id(sq_cid).unwrap();
        let inst_f = sq_def.fields[0].id;
        let sq_clinit = sq_def
            .methods
            .iter()
            .find(|m| {
                program
                    .symbols()
                    .get_string(program.symbols().method(m.id).name)
                    == Some("<clinit>")
            })
            .unwrap()
            .id;
        let sq_ctor = sq_def
            .methods
            .iter()
            .find(|m| {
                program
                    .symbols()
                    .get_string(program.symbols().method(m.id).name)
                    == Some("<init>")
            })
            .unwrap()
            .id;
        let sq_bridge = sq_def
            .methods
            .iter()
            .find(|m| {
                m.access.is_bridge()
                    && program
                        .symbols()
                        .get_string(program.symbols().method(m.id).name)
                        == Some("invoke")
            })
            .unwrap()
            .id;
        let sq_inv = sq_def
            .methods
            .iter()
            .find(|m| {
                !m.access.is_bridge()
                    && program
                        .symbols()
                        .get_string(program.symbols().method(m.id).name)
                        == Some("invoke")
            })
            .unwrap()
            .id;
        let top_m = program.get_class_by_id(top_cid).unwrap().methods[0].id;

        let mut top_cls = ClassAst::new(top_cid, top_ty, AccessFlags(0x1));
        let mut top_body = Body::new();
        top_body.stmts.push(Stmt::Return(Some(Expr::synth(
            ExprKind::Field {
                obj: None,
                field: inst_f,
            },
            JType::class(sq_ty),
        ))));
        top_cls.members.push(MemberAst::Method(mk_method(
            top_m,
            MethodKind::Static,
            AccessFlags(0x9),
            JType::class(fn1_ty),
            vec![],
            top_body,
        )));

        // Leave `<clinit>`, `<init>`, and bridge at Tier 3/4 (stub body).
        let mut sq_cls = ClassAst::new(sq_cid, sq_ty, AccessFlags(0x10));
        sq_cls.superclass = Some(JType::class(lam_base));
        sq_cls.interfaces = vec![JType::class(fn1_ty)];
        sq_cls.members.push(MemberAst::Field(FieldAst::new(
            inst_f,
            AccessFlags(0x19),
            JType::class(sq_ty),
        )));
        let mut clinit_m = MethodAst::new(
            sq_clinit,
            MethodKind::StaticInit,
            AccessFlags(0x8),
            JType::VOID,
        );
        clinit_m.tier = dexrs_ast::Tier::Bytecode;
        sq_cls.members.push(MemberAst::Method(clinit_m));

        let mut ctor_m = MethodAst::new(
            sq_ctor,
            MethodKind::Constructor,
            AccessFlags(0),
            JType::VOID,
        );
        ctor_m.tier = dexrs_ast::Tier::Bytecode;
        sq_cls.members.push(MemberAst::Method(ctor_m));

        let mut br_b = Body::new();
        let bp0 = br_b
            .add_local(LocalDecl::var(JType::class(program.object_type())))
            .unwrap();
        br_b.local_mut(bp0).unwrap().role = LocalRole::Param;
        let mut br_m = mk_method(
            sq_bridge,
            MethodKind::Instance,
            AccessFlags(0x1041),
            JType::class(program.object_type()),
            vec![JParam {
                local: bp0,
                annotations: vec![],
            }],
            br_b,
        );
        br_m.tier = dexrs_ast::Tier::Listing;
        sq_cls.members.push(MemberAst::Method(br_m));

        let mut inv_b = Body::new();
        let ip0 = inv_b.add_local(LocalDecl::var(JType::INT)).unwrap();
        inv_b.local_mut(ip0).unwrap().role = LocalRole::Param;
        inv_b
            .stmts
            .push(Stmt::Return(Some(Expr::local(ip0, JType::INT))));
        sq_cls.members.push(MemberAst::Method(mk_method(
            sq_inv,
            MethodKind::Instance,
            AccessFlags(0x11),
            JType::INT,
            vec![JParam {
                local: ip0,
                annotations: vec![],
            }],
            inv_b,
        )));

        let mut unit = UnitAst::new(top_cid, vec![top_cls, sq_cls]);
        assert!(run_on_unit(
            program,
            full_plan,
            uid,
            &mut unit,
            "class lambda"
        ));
        assert!(unit.class(sq_cid).unwrap().hidden.is_some());
    });
}

// ---------------------------------------------------------------------------
// 7. Regression tests for review findings (A1, A2, A5, A7, A10)
// ---------------------------------------------------------------------------

#[test]
fn captured_var_preserves_self_referential_init_and_explicit_any_for_object_ref() {
    let path = plan_util::fixtures_dir().join("dex/kotlin-lambdas.dex");
    setup_plan_on_fixture(&path, |program, full_plan, _| {
        let (uid, top_cid, top_ty) =
            find_unit_for_desc(program, full_plan, "Lfx/kotlin/lambdas/LambdasKt;");
        let int_ref_ty = program
            .symbols()
            .lookup_type("Lkotlin/jvm/internal/Ref$IntRef;")
            .expect("Ref$IntRef");
        let int_ty = program.symbols().lookup_type("I").unwrap();
        let elem_f = program
            .symbols()
            .lookup_field(int_ref_ty, "element", int_ty)
            .expect("Ref$IntRef.element");
        let top_m = program.get_class_by_id(top_cid).unwrap().methods[0].id;

        // 1. Self-referential `box = new Ref$IntRef(); box.element = box.element + 1;`
        //    MUST NOT merge `box.element + 1` into `Declare::init` (which would cause `var box = box + 1`)!
        let mut body = Body::new();
        let box_l = body
            .add_local(LocalDecl::var(JType::class(int_ref_ty)))
            .unwrap();
        body.stmts.push(Stmt::Declare {
            local: box_l,
            init: Some(Expr::synth(
                ExprKind::New {
                    outer: None,
                    ty: JType::class(int_ref_ty),
                    ctor: None,
                    args: vec![],
                    body: None,
                },
                JType::class(int_ref_ty),
            )),
        });
        body.stmts.push(Stmt::Expr(Expr::synth(
            ExprKind::Assign {
                target: Box::new(Expr::synth(
                    ExprKind::Field {
                        obj: Some(Box::new(Expr::local(box_l, JType::class(int_ref_ty)))),
                        field: elem_f,
                    },
                    JType::INT,
                )),
                op: None,
                value: Box::new(Expr::synth(
                    ExprKind::Binary {
                        op: JBinOp::Add,
                        l: Box::new(Expr::synth(
                            ExprKind::Field {
                                obj: Some(Box::new(Expr::local(box_l, JType::class(int_ref_ty)))),
                                field: elem_f,
                            },
                            JType::INT,
                        )),
                        r: Box::new(Expr::lit(Literal::Int(1), JType::INT)),
                    },
                    JType::INT,
                )),
            },
            JType::INT,
        )));

        let mut top_cls = ClassAst::new(top_cid, top_ty, AccessFlags(0x11));
        top_cls.members.push(MemberAst::Method(mk_method(
            top_m,
            MethodKind::Static,
            AccessFlags(0x9),
            JType::VOID,
            vec![],
            body,
        )));
        let mut unit = UnitAst::new(top_cid, vec![top_cls]);
        assert!(run_on_unit(
            program,
            full_plan,
            uid,
            &mut unit,
            "captured var"
        ));
        let (_, m) = unit.method(top_m).unwrap();
        assert_eq!(
            m.body.stmts.len(),
            2,
            "self-referential box.element = box.element + 1 must remain 2 statements (not merged into init)"
        );
        assert!(matches!(
            &m.body.stmts[0],
            Stmt::Declare { local, init: Some(init) }
                if *local == box_l && matches!(init.kind, ExprKind::Lit(Literal::Int(0)))
        ));
    });
}

#[test]
fn class_lambda_refuses_user_declared_k1_class_and_defaults_unchecked_ref_param_nullable() {
    let path = plan_util::fixtures_dir().join("dex/kotlin-lambdas.dex");
    setup_plan_on_fixture(&path, |program, full_plan, _| {
        let (uid, holder_cid, holder_ty) =
            find_unit_for_desc(program, full_plan, "Lfx/kotlin/lambdas/Holder;");
        let (_, lam_cid, lam_ty) =
            find_unit_for_desc(program, full_plan, "Lfx/kotlin/lambdas/Holder$0;");
        let fn1_ty = program
            .symbols()
            .lookup_type("Lkotlin/jvm/functions/Function1;")
            .unwrap();
        let str_ty = program.symbols().lookup_type("Ljava/lang/String;").unwrap();
        let obj_ty = program.object_type();
        let holder_def = program.get_class_by_id(holder_cid).unwrap();
        let lam_def = program.get_class_by_id(lam_cid).unwrap();
        let maker_id = holder_def.methods[0].id;
        let lam_ctor = lam_def
            .methods
            .iter()
            .find(|m| {
                program
                    .symbols()
                    .get_string(program.symbols().method(m.id).name)
                    == Some("<init>")
            })
            .unwrap()
            .id;
        let lam_inv = lam_def
            .methods
            .iter()
            .find(|m| {
                program
                    .symbols()
                    .get_string(program.symbols().method(m.id).name)
                    == Some("invoke")
            })
            .unwrap()
            .id;

        // 1. A user-declared `k = 1` class (e.g. `Scaler`) MUST NEVER be folded by `class lambda`,
        //    even if we give it a 1-method SAM interface and single creation site!
        let (_, scaler_cid, scaler_ty) =
            find_unit_for_desc(program, full_plan, "Lfx/kotlin/lambdas/Scaler;");
        let scaler_def = program.get_class_by_id(scaler_cid).unwrap();
        let sc_ctor = scaler_def
            .methods
            .iter()
            .find(|m| {
                program
                    .symbols()
                    .get_string(program.symbols().method(m.id).name)
                    == Some("<init>")
            })
            .unwrap()
            .id;
        let sc_m = scaler_def
            .methods
            .iter()
            .find(|m| {
                program
                    .symbols()
                    .get_string(program.symbols().method(m.id).name)
                    != Some("<init>")
            })
            .unwrap()
            .id;
        let mut h_cls = ClassAst::new(holder_cid, holder_ty, AccessFlags(0x11));
        let mut hb = Body::new();
        hb.stmts.push(Stmt::Return(Some(Expr::synth(
            ExprKind::New {
                outer: None,
                ty: JType::class(scaler_ty),
                ctor: Some(sc_ctor),
                args: vec![],
                body: None,
            },
            JType::class(fn1_ty),
        ))));
        h_cls.members.push(MemberAst::Method(mk_method(
            maker_id,
            MethodKind::Instance,
            AccessFlags(0x1),
            JType::class(fn1_ty),
            vec![],
            hb,
        )));
        let mut sc_cls = ClassAst::new(scaler_cid, scaler_ty, AccessFlags(0x11));
        sc_cls.interfaces = vec![JType::class(fn1_ty)];
        let mut sc_cb = Body::new();
        sc_cb.stmts.push(Stmt::CtorCall {
            kind: CtorKind::Super,
            outer: None,
            ctor: None,
            args: vec![],
            implicit: true,
        });
        sc_cls.members.push(MemberAst::Method(mk_method(
            sc_ctor,
            MethodKind::Constructor,
            AccessFlags(0x1),
            JType::VOID,
            vec![],
            sc_cb,
        )));
        let mut sc_ib = Body::new();
        let sp0 = sc_ib
            .add_local(LocalDecl::var(JType::class(obj_ty)))
            .unwrap();
        sc_ib.local_mut(sp0).unwrap().role = LocalRole::Param;
        sc_ib
            .stmts
            .push(Stmt::Return(Some(Expr::local(sp0, JType::class(obj_ty)))));
        sc_cls.members.push(MemberAst::Method(mk_method(
            sc_m,
            MethodKind::Instance,
            AccessFlags(0x1),
            JType::class(obj_ty),
            vec![JParam {
                local: sp0,
                annotations: vec![],
            }],
            sc_ib,
        )));
        let mut u1 = UnitAst::new(holder_cid, vec![h_cls, sc_cls]);
        assert!(
            !run_on_unit(program, full_plan, uid, &mut u1, "class lambda"),
            "user-declared k=1 class Scaler must NOT be folded by class lambda"
        );
        assert!(u1.class(scaler_cid).unwrap().hidden.is_none());

        // 2. Synthetic class lambda implementing raw `Function1` whose `invoke(Object p0)` casts
        //    `String s = (String) p0; return s;` WITHOUT `checkNotNullParameter` MUST give `s` a
        //    nullable `KType` (`String?`), NOT `String`!
        let mut h_cls2 = ClassAst::new(holder_cid, holder_ty, AccessFlags(0x11));
        let mut hb2 = Body::new();
        hb2.stmts.push(Stmt::Return(Some(Expr::synth(
            ExprKind::New {
                outer: None,
                ty: JType::class(lam_ty),
                ctor: Some(lam_ctor),
                args: vec![],
                body: None,
            },
            JType::class(fn1_ty),
        ))));
        h_cls2.members.push(MemberAst::Method(mk_method(
            maker_id,
            MethodKind::Instance,
            AccessFlags(0x1),
            JType::class(fn1_ty),
            vec![],
            hb2,
        )));
        let mut l_cls = ClassAst::new(lam_cid, lam_ty, AccessFlags(0x1011));
        l_cls.interfaces = vec![JType::class(fn1_ty)];
        let mut l_cb = Body::new();
        l_cb.stmts.push(Stmt::CtorCall {
            kind: CtorKind::Super,
            outer: None,
            ctor: None,
            args: vec![],
            implicit: true,
        });
        l_cls.members.push(MemberAst::Method(mk_method(
            lam_ctor,
            MethodKind::Constructor,
            AccessFlags(0x1),
            JType::VOID,
            vec![],
            l_cb,
        )));
        let mut l_ib = Body::new();
        let lp0 = l_ib
            .add_local(LocalDecl::var(JType::class(obj_ty)))
            .unwrap();
        l_ib.local_mut(lp0).unwrap().role = LocalRole::Param;
        let ls = l_ib
            .add_local(LocalDecl::var(JType::class(str_ty)))
            .unwrap();
        l_ib.stmts.push(Stmt::Declare {
            local: ls,
            init: Some(Expr::synth(
                ExprKind::Cast {
                    ty: JType::class(str_ty),
                    e: Box::new(Expr::local(lp0, JType::class(obj_ty))),
                },
                JType::class(str_ty),
            )),
        });
        l_ib.stmts
            .push(Stmt::Return(Some(Expr::local(ls, JType::class(str_ty)))));
        l_cls.members.push(MemberAst::Method(mk_method(
            lam_inv,
            MethodKind::Instance,
            AccessFlags(0x1),
            JType::class(obj_ty),
            vec![JParam {
                local: lp0,
                annotations: vec![],
            }],
            l_ib,
        )));
        let mut u2 = UnitAst::new(holder_cid, vec![h_cls2, l_cls]);
        assert!(run_on_unit(
            program,
            full_plan,
            uid,
            &mut u2,
            "class lambda"
        ));
        let (_, m) = u2.method(maker_id).unwrap();
        let Stmt::Return(Some(e)) = &m.body.stmts[0] else {
            panic!();
        };
        let ExprKind::KLambda(kl) = &e.kind else {
            panic!("expected KLambda");
        };
        assert_eq!(kl.params.len(), 1);
        let p_decl = m.body.local(kl.params[0].local).unwrap();
        assert!(
            p_decl.kotlin.as_ref().is_some_and(|k| k.ty.nullable),
            "unwrapped reference param without checkNotNullParameter must be nullable `String?`"
        );
    });
}

#[test]
fn class_lambda_r8_group_rejects_fallthrough_switch_case() {
    let path = plan_util::fixtures_dir().join("dex/kotlin-lambdas.dex");
    setup_plan_on_fixture(&path, |program, full_plan, _| {
        let (uid, holder_cid, holder_ty) =
            find_unit_for_desc(program, full_plan, "Lfx/kotlin/lambdas/Holder;");
        let (_, grp_cid, grp_ty) =
            find_unit_for_desc(program, full_plan, "Lfx/kotlin/lambdas/Holder$0;");
        let fn0_ty = program
            .symbols()
            .lookup_type("Lkotlin/jvm/functions/Function0;")
            .unwrap();
        let holder_def = program.get_class_by_id(holder_cid).unwrap();
        let grp_def = program.get_class_by_id(grp_cid).unwrap();
        let maker_id = holder_def.methods[0].id;
        let id_field = grp_def.fields[0].id;
        let grp_ctor = grp_def
            .methods
            .iter()
            .find(|m| {
                program
                    .symbols()
                    .get_string(program.symbols().method(m.id).name)
                    == Some("<init>")
            })
            .unwrap()
            .id;
        let grp_inv = grp_def
            .methods
            .iter()
            .find(|m| {
                program
                    .symbols()
                    .get_string(program.symbols().method(m.id).name)
                    == Some("invoke")
            })
            .unwrap()
            .id;

        let mut h_cls = ClassAst::new(holder_cid, holder_ty, AccessFlags(0x11));
        let mut hb = Body::new();
        // Two creation sites (`new Group(0)` and `new Group(1)`) so `try_fold_single_lambda`
        // skips it and `try_fold_r8_lambda_group` must handle (and reject) the fallthrough switch!
        hb.stmts.push(Stmt::Expr(Expr::synth(
            ExprKind::New {
                outer: None,
                ty: JType::class(grp_ty),
                ctor: Some(grp_ctor),
                args: vec![Expr::lit(Literal::Int(0), JType::INT)],
                body: None,
            },
            JType::class(fn0_ty),
        )));
        hb.stmts.push(Stmt::Expr(Expr::synth(
            ExprKind::New {
                outer: None,
                ty: JType::class(grp_ty),
                ctor: Some(grp_ctor),
                args: vec![Expr::lit(Literal::Int(1), JType::INT)],
                body: None,
            },
            JType::class(fn0_ty),
        )));
        h_cls.members.push(MemberAst::Method(mk_method(
            maker_id,
            MethodKind::Instance,
            AccessFlags(0x1),
            JType::VOID,
            vec![],
            hb,
        )));

        let mut g_cls = ClassAst::new(grp_cid, grp_ty, AccessFlags(0x1011));
        g_cls.interfaces = vec![JType::class(fn0_ty)];
        g_cls.members.push(MemberAst::Field(FieldAst::new(
            id_field,
            AccessFlags(0x1012),
            JType::INT,
        )));
        let mut cb = Body::new();
        let cp0 = cb.add_local(LocalDecl::var(JType::INT)).unwrap();
        cb.local_mut(cp0).unwrap().role = LocalRole::Param;
        cb.stmts.push(Stmt::CtorCall {
            kind: CtorKind::Super,
            outer: None,
            ctor: None,
            args: vec![],
            implicit: true,
        });
        cb.stmts.push(Stmt::Expr(Expr::synth(
            ExprKind::Assign {
                target: Box::new(Expr::synth(
                    ExprKind::Field {
                        obj: Some(Box::new(Expr::synth(ExprKind::This, JType::class(grp_ty)))),
                        field: id_field,
                    },
                    JType::INT,
                )),
                op: None,
                value: Box::new(Expr::local(cp0, JType::INT)),
            },
            JType::INT,
        )));
        g_cls.members.push(MemberAst::Method(mk_method(
            grp_ctor,
            MethodKind::Constructor,
            AccessFlags(0x1),
            JType::VOID,
            vec![JParam {
                local: cp0,
                annotations: vec![],
            }],
            cb,
        )));
        // Switch with fallthrough (case 0 does NOT end in Return/Throw/Break)!
        let mut ib = Body::new();
        ib.stmts.push(Stmt::Switch {
            subject: Expr::synth(
                ExprKind::Field {
                    obj: Some(Box::new(Expr::synth(ExprKind::This, JType::class(grp_ty)))),
                    field: id_field,
                },
                JType::INT,
            ),
            cases: vec![
                Case {
                    labels: vec![CaseLabel::Lit(Literal::Int(0))],
                    is_default: false,
                    body: vec![Stmt::Expr(Expr::lit(Literal::Int(1), JType::INT))], // FALLTHROUGH!
                },
                Case {
                    labels: vec![],
                    is_default: true,
                    body: vec![Stmt::Return(Some(Expr::lit(Literal::Int(2), JType::INT)))],
                },
            ],
        });
        g_cls.members.push(MemberAst::Method(mk_method(
            grp_inv,
            MethodKind::Instance,
            AccessFlags(0x1),
            JType::INT,
            vec![],
            ib,
        )));
        let mut unit = UnitAst::new(holder_cid, vec![h_cls, g_cls]);
        assert!(
            !run_on_unit(program, full_plan, uid, &mut unit, "class lambda"),
            "R8 lambda group with switch fallthrough must be refused"
        );
    });
}
