//! Wave 5 Unit `w5-check-perf` regression tests:
//!
//! Part A — Performance Win #4 (zero semantic drift):
//! 1. Zero-allocation `kotlin_builtin` / `kotlin_member_name`.
//! 2. `OverloadCache` candidate/method-index/SAM caching with exact fuel parity.
//! 3. Single-`Cx` warm-`memo` reuse across `legalise_body` and `legalise_expr_init`.
//!
//! Part B — 100%-V2-sound `kotlinc 2.4.21` recompilation fixes:
//! 4. JVM-only nullable fields & unfolded Kotlin property getters (`basics`, `runtime` guard).
//! 5. Inner-class constructor `this` receiver (`classes`: `Outer.makeInner`).
//! 6. Erased-upper-bound `TypeVar` cast stripping (`generics`: `Box.map`), `Comparable<Any?>` /
//!    `Maybe<Any?>` parameterization (`longest`, `maxKey`, `useAll`), and local vararg array
//!    folding (`collections.useAll`, `generics.useAll`).
//! 7. Raw `FunctionN.invoke` receiver casts (`lambdas`, `functions`) without breaking non-invoked
//!    `Function1` casts, private R8 helper signature refinement with `$lambda$` -> `$lmb$` rename,
//!    and function-typed property assignment coercion (`special`: `Service.start`).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::print_stdout,
    clippy::print_stderr,
    reason = "integration tests assert directly on AST, typing, and fuel behavior"
)]

use super::common;

use std::path::Path;
use std::sync::Arc;

use dexrs_ast::{
    Body, ClassAst, Expr, ExprKind, FieldAst, JParam, JType, JTypeArg, JTypeVarOwner, KBlock,
    KClassKind, KFlags, KFunType, KLambda, KModifiers, KParam, KType, KTypeParam, KVisibility,
    KotlinClassDecl, KotlinFunDecl, LambdaOrigin, LambdaParam, Literal, LocalDecl, LocalId,
    MemberAst, MethodAst, MethodKind, Modality, PropRef, PropertyAst, PropertyId, Stmt, UnitAst,
};
use dexrs_idioms::{KotlinPlan, MethodFacts, Plan, Scope, UnitFacts, UnitId, run_legalise_with};
use dexrs_ir::{Fuel, InvokeTarget};
use dexrs_kotlin::{
    KotlinBudgets, KotlinOptions, KotlinPlanned, KotlinTypeErrorKind, check_kotlin_with_fuel,
    kotlin_member_name, languages, legalise, plan,
};
use dexrs_model::{AccessFlags, FieldId, InvokeKind, MethodId, Program, TypeId};
use dexrs_types::UnitSignatures;

use common::plan_util;

fn with_fixture_plan(
    set: &str,
    suffix: &str,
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
    plan_util::with_program(Path::new(&dex), |program| {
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
    });
}

fn mid(program: &Program<'_>, desc: &str) -> MethodId {
    program
        .symbols()
        .lookup_method_desc(desc)
        .unwrap_or_else(|| panic!("missing method {desc}"))
}

fn fid(program: &Program<'_>, desc: &str) -> FieldId {
    program
        .symbols()
        .lookup_field_desc(desc)
        .unwrap_or_else(|| panic!("missing field {desc}"))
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

// ---------------------------------------------------------------------------
// Part A: Zero-allocation `kotlin_builtin`, `OverloadCache` fuel parity, warm `memo`
// ---------------------------------------------------------------------------

#[test]
fn zero_alloc_kotlin_member_name_matches_jdk_builtins() {
    with_fixture_plan("collections", "", |program, _plan, _planned, _sigs| {
        let len_m = mid(program, "Ljava/lang/String;->length()I");
        assert_eq!(kotlin_member_name(program, len_m), Some("length"));

        let size_m = mid(program, "Ljava/util/Map;->size()I");
        assert_eq!(kotlin_member_name(program, size_m), Some("size"));

        let rem_m = mid(program, "Ljava/util/List;->remove(I)Ljava/lang/Object;");
        assert_eq!(kotlin_member_name(program, rem_m), Some("removeAt"));

        let int_val_m = mid(program, "Ljava/lang/Number;->intValue()I");
        assert_eq!(kotlin_member_name(program, int_val_m), Some("toInt"));

        let entry_set_m = mid(program, "Ljava/util/Map;->entrySet()Ljava/util/Set;");
        assert_eq!(kotlin_member_name(program, entry_set_m), Some("entries"));

        let add_m = mid(program, "Ljava/util/ArrayList;->add(Ljava/lang/Object;)Z");
        assert_eq!(kotlin_member_name(program, add_m), None);
    });
}

#[test]
fn overload_cache_preserves_fuel_parity_and_exhaustion() {
    with_fixture_plan("basics", "", |program, plan, _planned, sigs| {
        let cls_ty = tid(program, "Lfx/kotlin/basics/BasicsKt;");
        let sb_ty = tid(program, "Ljava/lang/StringBuilder;");
        let append_int = mid(
            program,
            "Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;",
        );
        let append_str = mid(
            program,
            "Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;",
        );
        let str_ty = tid(program, "Ljava/lang/String;");

        let mut stmts = Vec::new();
        for _ in 0..8 {
            stmts.push(Stmt::Expr(Expr::synth(
                ExprKind::Call {
                    recv: Some(Box::new(Expr::local(LocalId(0), JType::class(sb_ty)))),
                    target: InvokeTarget::Method(append_int),
                    kind: InvokeKind::Virtual,
                    type_args: Vec::new(),
                    args: vec![Expr::lit(Literal::Int(1), JType::INT)],
                },
                JType::class(sb_ty),
            )));
            stmts.push(Stmt::Expr(Expr::synth(
                ExprKind::Call {
                    recv: Some(Box::new(Expr::local(LocalId(0), JType::class(sb_ty)))),
                    target: InvokeTarget::Method(append_str),
                    kind: InvokeKind::Virtual,
                    type_args: Vec::new(),
                    args: vec![Expr::lit(Literal::Str("x".into()), JType::class(str_ty))],
                },
                JType::class(sb_ty),
            )));
        }

        let body = Body {
            locals: vec![LocalDecl::param(JType::class(sb_ty))],
            stmts,
        };
        let methods: Vec<MethodFacts> = Vec::new();
        let facts = empty_facts(program, &plan, &sigs, &methods);
        let scope = Scope::new(&facts, cls_ty);

        let mut generous = Fuel::new(200_000);
        check_kotlin_with_fuel(&body, &scope, &mut generous).expect("check_kotlin should succeed");
        let spent = 200_000 - generous.remaining();
        assert!(
            spent > 16,
            "cached overload hits must still charge fuel, spent={spent}"
        );

        let mut tight = Fuel::new(spent / 4);
        let err = check_kotlin_with_fuel(&body, &scope, &mut tight)
            .expect_err("tight fuel must trigger Budget exhaustion even with OverloadCache");
        assert_eq!(err.kind, KotlinTypeErrorKind::Budget);
    });
}

// ---------------------------------------------------------------------------
// Part B: Basics (JVM nullable fields, unfolded property getters, hoisting)
// ---------------------------------------------------------------------------

#[test]
fn unfolded_getter_and_jvm_nullable_field_derefs_get_not_null() {
    with_fixture_plan("basics", "", |program, plan, _planned, sigs| {
        let acct_ty = tid(program, "Lfx/kotlin/basics/Account;");
        let basics_ty = tid(program, "Lfx/kotlin/basics/BasicsKt;");
        let str_ty = tid(program, "Ljava/lang/String;");
        let locale_ty = tid(program, "Ljava/util/Locale;");
        let label_f = fid(
            program,
            "Lfx/kotlin/basics/Account;->label:Ljava/lang/String;",
        );
        let get_label = mid(
            program,
            "Lfx/kotlin/basics/Account;->getLabel()Ljava/lang/String;",
        );
        let main_m = mid(program, "Lfx/kotlin/basics/BasicsKt;->main()V");
        let str_len = mid(program, "Ljava/lang/String;->length()I");
        let to_upper = mid(
            program,
            "Ljava/lang/String;->toUpperCase(Ljava/util/Locale;)Ljava/lang/String;",
        );
        let locale_root = fid(program, "Ljava/util/Locale;->ROOT:Ljava/util/Locale;");

        let acct_id = program.class_id(acct_ty).unwrap();
        let mut acct_cls = ClassAst::new(acct_id, acct_ty, AccessFlags::PUBLIC);
        acct_cls.members.push(MemberAst::Field(FieldAst {
            id: label_f,
            access: AccessFlags::PRIVATE,
            ty: JType::class(str_ty),
            annotations: Vec::new(),
            init: None,
            locals: Vec::new(),
            comments: Vec::new(),
            hidden: None,
            kotlin_non_null: false,
        }));
        let mut get_label_m = MethodAst::new(
            get_label,
            MethodKind::Instance,
            AccessFlags::PUBLIC,
            JType::class(str_ty),
        );
        get_label_m.body.stmts.push(Stmt::Return(Some(Expr::synth(
            ExprKind::Call {
                recv: Some(Box::new(Expr::synth(
                    ExprKind::Field {
                        obj: Some(Box::new(Expr::synth(ExprKind::This, JType::class(acct_ty)))),
                        field: label_f,
                    },
                    JType::class(str_ty),
                ))),
                target: InvokeTarget::Method(to_upper),
                kind: InvokeKind::Virtual,
                type_args: Vec::new(),
                args: vec![Expr::synth(
                    ExprKind::Field {
                        obj: None,
                        field: locale_root,
                    },
                    JType::class(locale_ty),
                )],
            },
            JType::class(str_ty),
        ))));
        acct_cls.members.push(MemberAst::Method(get_label_m));

        let basics_id = program.class_id(basics_ty).unwrap();
        let mut basics_cls = ClassAst::new(basics_id, basics_ty, AccessFlags::PUBLIC);
        let mut main_ast = MethodAst::new(
            main_m,
            MethodKind::Static,
            AccessFlags::PUBLIC | AccessFlags::STATIC,
            JType::VOID,
        );
        main_ast
            .body
            .locals
            .push(LocalDecl::var(JType::class(acct_ty)));
        main_ast.body.stmts.push(Stmt::Expr(Expr::synth(
            ExprKind::Call {
                recv: Some(Box::new(Expr::synth(
                    ExprKind::Call {
                        recv: Some(Box::new(Expr::local(LocalId(0), JType::class(acct_ty)))),
                        target: InvokeTarget::Method(get_label),
                        kind: InvokeKind::Virtual,
                        type_args: Vec::new(),
                        args: Vec::new(),
                    },
                    JType::class(str_ty),
                ))),
                target: InvokeTarget::Method(str_len),
                kind: InvokeKind::Virtual,
                type_args: Vec::new(),
                args: Vec::new(),
            },
            JType::INT,
        )));
        basics_cls.members.push(MemberAst::Method(main_ast));

        let mut unit = UnitAst::new(acct_id, vec![acct_cls, basics_cls]);
        let methods: Vec<MethodFacts> = Vec::new();
        let facts = empty_facts(program, &plan, &sigs, &methods);
        let mut fuel = Fuel::new(200_000);
        run_legalise_with(&mut unit, &facts, legalise(), &mut fuel);

        let MemberAst::Method(gl) = &unit.classes[0].members[1] else {
            panic!("expected getLabel method");
        };
        assert_eq!(
            gl.body.stmts.len(),
            3,
            "expected hoisted recv + locale + return, got {:?}",
            gl.body.stmts
        );
        let Stmt::Return(Some(Expr {
            kind: ExprKind::Call { recv: Some(r), .. } | ExprKind::SynthCall { recv: Some(r), .. },
            ..
        })) = &gl.body.stmts[2]
        else {
            panic!("expected return call, got {:?}", gl.body.stmts[2]);
        };
        assert!(
            matches!(r.kind, ExprKind::NotNull(_)),
            "expected hoisted recv wrapped in NotNull, got {:?}",
            r.kind
        );

        let MemberAst::Method(mm) = &unit.classes[1].members[0] else {
            panic!("expected main method");
        };
        let Stmt::Expr(Expr {
            kind: ExprKind::Call { recv: Some(r), .. },
            ..
        }) = &mm.body.stmts[0]
        else {
            panic!("expected call stmt");
        };
        assert!(
            matches!(r.kind, ExprKind::NotNull(_)),
            "unfolded getter call receiver must get !!: {:?}",
            r.kind
        );
    });
}

// ---------------------------------------------------------------------------
// Part B: Classes (`Outer.Inner(1)` -> `this.Inner(1)`)
// ---------------------------------------------------------------------------

#[test]
fn inner_class_ctor_gets_this_receiver_inside_outer_instance_method() {
    with_fixture_plan("classes", "", |program, plan, _planned, sigs| {
        let outer_ty = tid(program, "Lfx/kotlin/classes/Outer;");
        let inner_ty = tid(program, "Lfx/kotlin/classes/Outer$Inner;");
        let inner_ctor = mid(
            program,
            "Lfx/kotlin/classes/Outer$Inner;-><init>(Lfx/kotlin/classes/Outer;I)V",
        );
        let make_inner = mid(
            program,
            "Lfx/kotlin/classes/Outer;->makeInner()Lfx/kotlin/classes/Outer$Inner;",
        );

        let outer_id = program.class_id(outer_ty).unwrap();
        let mut cls = ClassAst::new(outer_id, outer_ty, AccessFlags::PUBLIC);
        let mut m = MethodAst::new(
            make_inner,
            MethodKind::Instance,
            AccessFlags::PUBLIC,
            JType::class(inner_ty),
        );
        m.body.stmts.push(Stmt::Return(Some(Expr::synth(
            ExprKind::New {
                outer: None,
                ty: JType::class(inner_ty),
                ctor: Some(inner_ctor),
                args: vec![Expr::lit(Literal::Int(1), JType::INT)],
                body: None,
            },
            JType::class(inner_ty),
        ))));
        cls.members.push(MemberAst::Method(m));

        let mut unit = UnitAst::new(outer_id, vec![cls]);
        let methods: Vec<MethodFacts> = Vec::new();
        let facts = empty_facts(program, &plan, &sigs, &methods);
        let mut fuel = Fuel::new(200_000);
        run_legalise_with(&mut unit, &facts, legalise(), &mut fuel);

        let MemberAst::Method(m) = &unit.classes[0].members[0] else {
            panic!("expected makeInner");
        };
        let Stmt::Return(Some(Expr {
            kind: ExprKind::New { outer, .. },
            ..
        })) = &m.body.stmts[0]
        else {
            panic!("expected return New");
        };
        assert!(
            matches!(outer.as_deref().map(|o| &o.kind), Some(ExprKind::This)),
            "inner class construction must attach outer = Some(This), got {outer:?}"
        );
    });
}

// ---------------------------------------------------------------------------
// Part B: Generics (`Box.map` TypeVar bound cast, `Comparable<Any?>`, vararg array fold)
// ---------------------------------------------------------------------------

#[test]
fn generics_box_map_strips_erased_bound_cast_and_specialises_box_r() {
    with_fixture_plan("generics", "", |program, plan, _planned, sigs| {
        let box_ty = tid(program, "Lfx/kotlin/generics/Box;");
        let comp_ty = tid(program, "Ljava/lang/Comparable;");
        let fn1_ty = tid(program, "Lkotlin/jvm/functions/Function1;");
        let obj_ty = program.object_type();
        let map_m = mid(
            program,
            "Lfx/kotlin/generics/Box;->map(Lkotlin/jvm/functions/Function1;)Lfx/kotlin/generics/Box;",
        );
        let box_ctor = mid(
            program,
            "Lfx/kotlin/generics/Box;-><init>(Ljava/lang/Comparable;)V",
        );
        let invoke_m = mid(
            program,
            "Lkotlin/jvm/functions/Function1;->invoke(Ljava/lang/Object;)Ljava/lang/Object;",
        );

        let r_tv = JType::TypeVar {
            owner: JTypeVarOwner::Method(map_m),
            index: 0,
            name: "R".into(),
        };
        let t_tv = JType::TypeVar {
            owner: JTypeVarOwner::Class(box_ty),
            index: 0,
            name: "T".into(),
        };

        let box_id = program.class_id(box_ty).unwrap();
        let mut cls = ClassAst::new(box_id, box_ty, AccessFlags::PUBLIC);
        let mut m = MethodAst::new(
            map_m,
            MethodKind::Instance,
            AccessFlags::PUBLIC,
            JType::class(box_ty),
        );
        m.body.locals.push(LocalDecl::param(JType::class(fn1_ty)));
        m.body.locals.push(LocalDecl::var(t_tv.clone()));
        m.params.push(JParam {
            local: LocalId(0),
            annotations: Vec::new(),
        });
        m.kotlin = Some(Box::new(KotlinFunDecl {
            name: "map".into(),
            modifiers: KModifiers {
                visibility: KVisibility::Public,
                modality: Modality::Final,
                flags: KFlags::NONE,
                jvm: Vec::new(),
            },
            type_params: vec![KTypeParam {
                name: "R".into(),
                variance: dexrs_ast::KVariance::Invariant,
                reified: false,
                bounds: vec![KType::not_null(JType::class(comp_ty))],
            }],
            receiver: None,
            receiver_local: None,
            params: vec![KParam {
                local: LocalId(0),
                name: "f".into(),
                ty: KType {
                    ty: JType::class(fn1_ty),
                    args: Vec::new(),
                    nullable: false,
                    flexible: false,
                    mutable: false,
                    fun_type: Some(Box::new(KFunType {
                        suspend: false,
                        composable: false,
                        receiver: None,
                        params: vec![KType::not_null(t_tv.clone())],
                        ret: KType::not_null(r_tv.clone()),
                    })),
                },
                default: None,
                vararg: false,
            }],
            ret: KType {
                ty: JType::class(box_ty),
                args: vec![dexrs_ast::KTypeArg::Type(KType::not_null(r_tv.clone()))],
                nullable: false,
                flexible: false,
                mutable: false,
                fun_type: None,
            },
        }));

        m.body.stmts.push(Stmt::Return(Some(Expr::synth(
            ExprKind::New {
                outer: None,
                ty: JType::class(box_ty),
                ctor: Some(box_ctor),
                args: vec![Expr::synth(
                    ExprKind::Cast {
                        ty: JType::class(comp_ty),
                        e: Box::new(Expr::synth(
                            ExprKind::Call {
                                recv: Some(Box::new(Expr::local(LocalId(0), JType::class(fn1_ty)))),
                                target: InvokeTarget::Method(invoke_m),
                                kind: InvokeKind::Interface,
                                type_args: Vec::new(),
                                args: vec![Expr::local(LocalId(1), t_tv)],
                            },
                            JType::class(obj_ty),
                        )),
                    },
                    JType::class(comp_ty),
                )],
                body: None,
            },
            JType::class(box_ty),
        ))));
        cls.members.push(MemberAst::Method(m));

        let mut unit = UnitAst::new(box_id, vec![cls]);
        let methods: Vec<MethodFacts> = Vec::new();
        let facts = empty_facts(program, &plan, &sigs, &methods);
        let mut fuel = Fuel::new(200_000);
        run_legalise_with(&mut unit, &facts, legalise(), &mut fuel);

        let MemberAst::Method(m) = &unit.classes[0].members[0] else {
            panic!("expected map method");
        };
        let Stmt::Return(Some(Expr {
            kind:
                ExprKind::New {
                    ty: JType::Class { args: box_args, .. },
                    args: call_args,
                    ..
                },
            ..
        })) = &m.body.stmts[0]
        else {
            panic!("expected return Box<R>(...)");
        };
        assert_eq!(
            box_args.as_slice(),
            &[JTypeArg::Type(r_tv)],
            "Box constructor must be specialised to Box<R>, not Box<Comparable<*>>"
        );
        assert!(
            matches!(call_args[0].kind, ExprKind::Call { .. }),
            "erased upper-bound cast `as Comparable` must be stripped, got {:?}",
            call_args[0].kind
        );
        assert_eq!(
            call_args[0].ty,
            JType::class(comp_ty),
            "stripped inner call must preserve erased Comparable JType for V2 maybe_erasure_cast"
        );
    });
}

#[test]
fn raw_comparable_cast_and_invoked_raw_function_cast_are_parameterized() {
    with_fixture_plan("generics", "", |program, plan, _planned, sigs| {
        let gen_ty = tid(program, "Lfx/kotlin/generics/GenericsKt;");
        let comp_ty = tid(program, "Ljava/lang/Comparable;");
        let fn1_ty = tid(program, "Lkotlin/jvm/functions/Function1;");
        let obj_ty = program.object_type();
        let cmp_m = mid(
            program,
            "Ljava/lang/Comparable;->compareTo(Ljava/lang/Object;)I",
        );
        let invoke_m = mid(
            program,
            "Lkotlin/jvm/functions/Function1;->invoke(Ljava/lang/Object;)Ljava/lang/Object;",
        );
        let main_m = mid(program, "Lfx/kotlin/generics/GenericsKt;->main()V");

        let gen_id = program.class_id(gen_ty).unwrap();
        let mut cls = ClassAst::new(gen_id, gen_ty, AccessFlags::PUBLIC);
        let mut m = MethodAst::new(
            main_m,
            MethodKind::Static,
            AccessFlags::PUBLIC | AccessFlags::STATIC,
            JType::VOID,
        );
        m.body.locals.push(LocalDecl::param(JType::class(obj_ty)));
        m.body.locals.push(LocalDecl::param(JType::class(obj_ty)));

        // Statement 0: `(p0 as Comparable).compareTo(p1)`
        m.body.stmts.push(Stmt::Expr(Expr::synth(
            ExprKind::Call {
                recv: Some(Box::new(Expr::synth(
                    ExprKind::Cast {
                        ty: JType::class(comp_ty),
                        e: Box::new(Expr::local(LocalId(0), JType::class(obj_ty))),
                    },
                    JType::class(comp_ty),
                ))),
                target: InvokeTarget::Method(cmp_m),
                kind: InvokeKind::Interface,
                type_args: Vec::new(),
                args: vec![Expr::local(LocalId(1), JType::class(obj_ty))],
            },
            JType::INT,
        )));
        // Statement 1: `(p0 as Function1).invoke(p1)` -> cast parameterized in place
        m.body.stmts.push(Stmt::Expr(Expr::synth(
            ExprKind::Call {
                recv: Some(Box::new(Expr::synth(
                    ExprKind::Cast {
                        ty: JType::class(fn1_ty),
                        e: Box::new(Expr::local(LocalId(0), JType::class(obj_ty))),
                    },
                    JType::class(fn1_ty),
                ))),
                target: InvokeTarget::Method(invoke_m),
                kind: InvokeKind::Interface,
                type_args: Vec::new(),
                args: vec![Expr::local(LocalId(1), JType::class(obj_ty))],
            },
            JType::class(obj_ty),
        )));
        // Statement 2: non-invoked `p0 as Function1` must NOT be forcibly rewritten
        m.body.stmts.push(Stmt::Expr(Expr::synth(
            ExprKind::Cast {
                ty: JType::class(fn1_ty),
                e: Box::new(Expr::local(LocalId(0), JType::class(obj_ty))),
            },
            JType::class(fn1_ty),
        )));
        cls.members.push(MemberAst::Method(m));

        let mut unit = UnitAst::new(gen_id, vec![cls]);
        let methods: Vec<MethodFacts> = Vec::new();
        let facts = empty_facts(program, &plan, &sigs, &methods);
        let mut fuel = Fuel::new(200_000);
        run_legalise_with(&mut unit, &facts, legalise(), &mut fuel);

        let MemberAst::Method(m) = &unit.classes[0].members[0] else {
            panic!("expected main");
        };
        let Stmt::Expr(Expr {
            kind: ExprKind::Call { recv: Some(r0), .. },
            ..
        }) = &m.body.stmts[0]
        else {
            panic!("expected compareTo call");
        };
        let ExprKind::NotNull(inner0) = &r0.kind else {
            panic!("expected NotNull on compareTo recv, got {:?}", r0.kind);
        };
        let ExprKind::Cast {
            ty: JType::Class { args: c_args, .. },
            ..
        } = &inner0.kind
        else {
            panic!("expected Cast on compareTo recv, got {:?}", inner0.kind);
        };
        assert_eq!(c_args.len(), 1, "Comparable cast must be Comparable<Any?>");

        let Stmt::Expr(Expr {
            kind: ExprKind::Call { recv: Some(r1), .. },
            ..
        }) = &m.body.stmts[1]
        else {
            panic!("expected invoke call");
        };
        let ExprKind::NotNull(inner1) = &r1.kind else {
            panic!("expected NotNull on invoke recv, got {:?}", r1.kind);
        };
        let ExprKind::Cast {
            ty: JType::Class { args: f_args, .. },
            ..
        } = &inner1.kind
        else {
            panic!("expected Cast on invoke recv, got {:?}", inner1.kind);
        };
        assert_eq!(
            f_args.len(),
            2,
            "invoked Function1 cast must be (Any?) -> Any?"
        );

        let Stmt::Expr(Expr {
            kind:
                ExprKind::Cast {
                    ty: JType::Class { args: raw_args, .. },
                    ..
                },
            ..
        }) = &m.body.stmts[2]
        else {
            panic!("expected raw Function1 cast");
        };
        assert!(
            raw_args.is_empty(),
            "non-invoked Function1 cast must stay raw so typed slots don't mismatch"
        );
    });
}

#[test]
fn local_vararg_array_is_folded_and_unwrapped_for_stdlib_vararg() {
    with_fixture_plan("generics", "", |program, plan, _planned, sigs| {
        let gen_ty = tid(program, "Lfx/kotlin/generics/GenericsKt;");
        let num_ty = tid(program, "Ljava/lang/Number;");
        let list_ty = tid(program, "Ljava/util/List;");
        let mutable_list_of = mid(
            program,
            "Lkotlin/collections/CollectionsKt;->mutableListOf([Ljava/lang/Object;)Ljava/util/List;",
        );
        let main_m = mid(program, "Lfx/kotlin/generics/GenericsKt;->main()V");

        let arr_jty = JType::array_of(JType::class(num_ty));
        let gen_id = program.class_id(gen_ty).unwrap();
        let mut cls = ClassAst::new(gen_id, gen_ty, AccessFlags::PUBLIC);
        let mut m = MethodAst::new(
            main_m,
            MethodKind::Static,
            AccessFlags::PUBLIC | AccessFlags::STATIC,
            JType::VOID,
        );
        m.body.locals.push(LocalDecl::var(arr_jty.clone()));
        m.body.locals.push(LocalDecl::var(JType::INT));
        // `var arr = new Number[2]; var n = 1; arr[0] = n; arr[1] = 2; mutableListOf(arr)`
        m.body.stmts.push(Stmt::Declare {
            local: LocalId(0),
            init: Some(Expr::synth(
                ExprKind::NewArray {
                    ty: arr_jty.clone(),
                    dims: vec![Expr::lit(Literal::Int(2), JType::INT)],
                    init: None,
                },
                arr_jty.clone(),
            )),
        });
        m.body.stmts.push(Stmt::Declare {
            local: LocalId(1),
            init: Some(Expr::lit(Literal::Int(1), JType::INT)),
        });
        m.body.stmts.push(Stmt::Expr(Expr::synth(
            ExprKind::Assign {
                target: Box::new(Expr::synth(
                    ExprKind::ArrayIndex {
                        arr: Box::new(Expr::local(LocalId(0), arr_jty.clone())),
                        idx: Box::new(Expr::lit(Literal::Int(0), JType::INT)),
                    },
                    JType::class(num_ty),
                )),
                op: None,
                value: Box::new(Expr::local(LocalId(1), JType::INT)),
            },
            JType::class(num_ty),
        )));
        m.body.stmts.push(Stmt::Expr(Expr::synth(
            ExprKind::Assign {
                target: Box::new(Expr::synth(
                    ExprKind::ArrayIndex {
                        arr: Box::new(Expr::local(LocalId(0), arr_jty.clone())),
                        idx: Box::new(Expr::lit(Literal::Int(1), JType::INT)),
                    },
                    JType::class(num_ty),
                )),
                op: None,
                value: Box::new(Expr::lit(Literal::Int(2), JType::INT)),
            },
            JType::class(num_ty),
        )));
        m.body.stmts.push(Stmt::Expr(Expr::synth(
            ExprKind::Call {
                recv: None,
                target: InvokeTarget::Method(mutable_list_of),
                kind: InvokeKind::Static,
                type_args: Vec::new(),
                args: vec![Expr::local(LocalId(0), arr_jty)],
            },
            JType::class(list_ty),
        )));
        cls.members.push(MemberAst::Method(m));

        let mut unit = UnitAst::new(gen_id, vec![cls]);
        let methods: Vec<MethodFacts> = Vec::new();
        let facts = empty_facts(program, &plan, &sigs, &methods);
        let mut fuel = Fuel::new(200_000);
        run_legalise_with(&mut unit, &facts, legalise(), &mut fuel);

        let MemberAst::Method(m) = &unit.classes[0].members[0] else {
            panic!("expected main");
        };
        assert_eq!(
            m.body.stmts.len(),
            2,
            "expected `var n = 1; mutableListOf(n, 2)`, got {:?}",
            m.body.stmts
        );
        let Stmt::Expr(Expr {
            kind: ExprKind::Call { args, .. },
            ..
        }) = &m.body.stmts[1]
        else {
            panic!("expected mutableListOf call");
        };
        assert_eq!(
            args.len(),
            2,
            "vararg local array must be folded and unwrapped to 2 args, got {args:?}"
        );
    });
}

// ---------------------------------------------------------------------------
// Part B: Private R8 helper refinement + `$lambda$` -> `$lmb$` rename + prop assign cast
// ---------------------------------------------------------------------------

#[test]
fn private_r8_klambda_helper_refines_return_and_renames_lambda_suffix() {
    with_fixture_plan("lambdas", ".r8", |program, plan, _planned, sigs| {
        let lkt_ty = tid(program, "Lfx/kotlin/lambdas/LambdasKt;");
        let fn1_ty = tid(program, "Lkotlin/jvm/functions/Function1;");
        let helper_m = mid(
            program,
            "Lfx/kotlin/lambdas/LambdasKt;->curried$lambda$0(II)Lkotlin/jvm/functions/Function1;",
        );

        let lkt_id = program.class_id(lkt_ty).unwrap();
        let mut cls = ClassAst::new(lkt_id, lkt_ty, AccessFlags::PUBLIC);
        let mut m = MethodAst::new(
            helper_m,
            MethodKind::Static,
            AccessFlags::PRIVATE | AccessFlags::STATIC,
            JType::class(fn1_ty),
        );
        m.body.locals.push(LocalDecl::param(JType::INT));
        m.body.locals.push(LocalDecl::param(JType::INT));
        m.body.locals.push(LocalDecl::var(JType::INT));
        m.params.push(JParam {
            local: LocalId(0),
            annotations: Vec::new(),
        });
        m.params.push(JParam {
            local: LocalId(1),
            annotations: Vec::new(),
        });
        m.body.stmts.push(Stmt::Return(Some(Expr::synth(
            ExprKind::KLambda(Box::new(KLambda {
                params: vec![LambdaParam {
                    local: LocalId(2),
                    typed: true,
                    it: false,
                }],
                receiver: None,
                body: KBlock {
                    stmts: Vec::new(),
                    value: Some(Box::new(Expr::local(LocalId(2), JType::INT))),
                },
                origin: LambdaOrigin::KotlinClass(lkt_id),
                suspend: false,
                composable: false,
                sam_ctor: None,
            })),
            JType::class(fn1_ty),
        ))));
        cls.members.push(MemberAst::Method(m));

        let mut unit = UnitAst::new(lkt_id, vec![cls]);
        let methods: Vec<MethodFacts> = Vec::new();
        let facts = empty_facts(program, &plan, &sigs, &methods);
        let mut fuel = Fuel::new(200_000);
        run_legalise_with(&mut unit, &facts, legalise(), &mut fuel);

        let MemberAst::Method(m) = &unit.classes[0].members[0] else {
            panic!("expected helper");
        };
        let kf = m
            .kotlin
            .as_deref()
            .expect("helper should gain KotlinFunDecl");
        assert_eq!(
            &*kf.name, "curried$lmb$0",
            "private $lambda$ helper must rename to $lmb$ to avoid JVM declaration clash"
        );
        assert!(
            !kf.ret.nullable && kf.ret.fun_type.is_some(),
            "helper returning KLambda must have non-null KFunType return, got {:?}",
            kf.ret
        );
    });
}

#[test]
fn property_fun_assignment_coerces_raw_synth_function() {
    with_fixture_plan("special", ".r8", |program, plan, _planned, sigs| {
        let svc_ty = tid(program, "Lfx/kotlin/special/Service;");
        let svc0_ty = tid(program, "Lfx/kotlin/special/Service$0;");
        let fn1_ty = tid(program, "Lkotlin/jvm/functions/Function1;");
        let start_m = mid(
            program,
            "Lfx/kotlin/special/Service;->start()Ljava/lang/String;",
        );
        let svc0_ctor = mid(program, "Lfx/kotlin/special/Service$0;-><init>(B)V");

        let svc_id = program.class_id(svc_ty).unwrap();
        let mut cls = ClassAst::new(svc_id, svc_ty, AccessFlags::PUBLIC);
        let pid = PropertyId {
            class: svc_id,
            index: 0,
        };
        let mut kcls = KotlinClassDecl::new(KClassKind::Class);
        kcls.properties.push(PropertyAst {
            name: "callback".into(),
            modifiers: KModifiers::default(),
            mutable: true,
            lateinit: true,
            constant: false,
            jvm_field: false,
            setter_access: None,
            ty: KType {
                ty: JType::class(fn1_ty),
                args: Vec::new(),
                nullable: false,
                flexible: false,
                mutable: false,
                fun_type: Some(Box::new(KFunType {
                    suspend: false,
                    composable: false,
                    receiver: None,
                    params: vec![KType::not_null(JType::INT)],
                    ret: KType::not_null(JType::VOID),
                })),
            },
            init: None,
            delegate: None,
            field: None,
            getter: None,
            setter: None,
            get_body: None,
            set_body: None,
            annotations: Vec::new(),
        });
        cls.kotlin = Some(Box::new(kcls));

        let mut m = MethodAst::new(
            start_m,
            MethodKind::Instance,
            AccessFlags::PUBLIC,
            JType::VOID,
        );
        m.body.stmts.push(Stmt::Expr(Expr::synth(
            ExprKind::Assign {
                target: Box::new(Expr::synth(
                    ExprKind::PropertyRead {
                        recv: Some(Box::new(Expr::synth(ExprKind::This, JType::class(svc_ty)))),
                        prop: PropRef::Kotlin(pid),
                    },
                    JType::class(fn1_ty),
                )),
                op: None,
                value: Box::new(Expr::synth(
                    ExprKind::New {
                        outer: None,
                        ty: JType::class(svc0_ty),
                        ctor: Some(svc0_ctor),
                        args: vec![Expr::lit(Literal::Byte(0), JType::BYTE)],
                        body: None,
                    },
                    JType::class(svc0_ty),
                )),
            },
            JType::class(fn1_ty),
        )));
        cls.members.push(MemberAst::Method(m));

        let mut unit = UnitAst::new(svc_id, vec![cls]);
        let methods: Vec<MethodFacts> = Vec::new();
        let facts = empty_facts(program, &plan, &sigs, &methods);
        let mut fuel = Fuel::new(200_000);
        run_legalise_with(&mut unit, &facts, legalise(), &mut fuel);

        let MemberAst::Method(m) = &unit.classes[0].members[0] else {
            panic!("expected start");
        };
        let Stmt::Expr(Expr {
            kind: ExprKind::Assign { value, .. },
            ..
        }) = &m.body.stmts[0]
        else {
            panic!("expected assignment");
        };
        assert!(
            matches!(value.kind, ExprKind::NotNullCast { .. }),
            "raw synth Function1 assigned to `(Int) -> Unit` property must get NotNullCast, got {:?}",
            value.kind
        );
    });
}

// ---------------------------------------------------------------------------
// Blind-review regression tests (Findings 2–8)
// ---------------------------------------------------------------------------

#[test]
fn fold_vararg_array_hoists_out_of_order_mutated_and_impure_target_prefix() {
    with_fixture_plan("generics", "", |program, plan, _planned, sigs| {
        let gen_ty = tid(program, "Lfx/kotlin/generics/GenericsKt;");
        let num_ty = tid(program, "Ljava/lang/Number;");
        let list_ty = tid(program, "Ljava/util/List;");
        let obj_ty = program.object_type();
        let mutable_list_of = mid(
            program,
            "Lkotlin/collections/CollectionsKt;->mutableListOf([Ljava/lang/Object;)Ljava/util/List;",
        );
        let main_m = mid(program, "Lfx/kotlin/generics/GenericsKt;->main()V");
        let hash_code = mid(program, "Ljava/lang/Object;->hashCode()I");
        let arr_jty = JType::array_of(JType::class(num_ty));
        let gen_id = program.class_id(gen_ty).unwrap();

        // Case A: Out-of-order impure stores `arr[1] = f(); arr[0] = g(); mutableListOf(arr)`
        // must hoist `f()` before `g()` in exact original order!
        {
            let mut cls = ClassAst::new(gen_id, gen_ty, AccessFlags::PUBLIC);
            let mut m = MethodAst::new(
                main_m,
                MethodKind::Static,
                AccessFlags::PUBLIC | AccessFlags::STATIC,
                JType::VOID,
            );
            m.body.locals.push(LocalDecl::var(arr_jty.clone()));
            m.body.locals.push(LocalDecl::param(JType::class(obj_ty)));
            m.body.locals.push(LocalDecl::param(JType::class(obj_ty)));
            let call_f = Expr::synth(
                ExprKind::Call {
                    recv: Some(Box::new(Expr::local(LocalId(1), JType::class(obj_ty)))),
                    target: InvokeTarget::Method(hash_code),
                    kind: InvokeKind::Virtual,
                    type_args: Vec::new(),
                    args: Vec::new(),
                },
                JType::INT,
            );
            let call_g = Expr::synth(
                ExprKind::Call {
                    recv: Some(Box::new(Expr::local(LocalId(2), JType::class(obj_ty)))),
                    target: InvokeTarget::Method(hash_code),
                    kind: InvokeKind::Virtual,
                    type_args: Vec::new(),
                    args: Vec::new(),
                },
                JType::INT,
            );
            m.body.stmts.push(Stmt::Declare {
                local: LocalId(0),
                init: Some(Expr::synth(
                    ExprKind::NewArray {
                        ty: arr_jty.clone(),
                        dims: vec![Expr::lit(Literal::Int(2), JType::INT)],
                        init: None,
                    },
                    arr_jty.clone(),
                )),
            });
            // arr[1] = call_f (stored FIRST)
            m.body.stmts.push(Stmt::Expr(Expr::synth(
                ExprKind::Assign {
                    target: Box::new(Expr::synth(
                        ExprKind::ArrayIndex {
                            arr: Box::new(Expr::local(LocalId(0), arr_jty.clone())),
                            idx: Box::new(Expr::lit(Literal::Int(1), JType::INT)),
                        },
                        JType::class(num_ty),
                    )),
                    op: None,
                    value: Box::new(call_f),
                },
                JType::class(num_ty),
            )));
            // arr[0] = call_g (stored SECOND)
            m.body.stmts.push(Stmt::Expr(Expr::synth(
                ExprKind::Assign {
                    target: Box::new(Expr::synth(
                        ExprKind::ArrayIndex {
                            arr: Box::new(Expr::local(LocalId(0), arr_jty.clone())),
                            idx: Box::new(Expr::lit(Literal::Int(0), JType::INT)),
                        },
                        JType::class(num_ty),
                    )),
                    op: None,
                    value: Box::new(call_g),
                },
                JType::class(num_ty),
            )));
            m.body.stmts.push(Stmt::Expr(Expr::synth(
                ExprKind::Call {
                    recv: None,
                    target: InvokeTarget::Method(mutable_list_of),
                    kind: InvokeKind::Static,
                    type_args: Vec::new(),
                    args: vec![Expr::local(LocalId(0), arr_jty.clone())],
                },
                JType::class(list_ty),
            )));
            cls.members.push(MemberAst::Method(m));

            let mut unit = UnitAst::new(gen_id, vec![cls]);
            let methods: Vec<MethodFacts> = Vec::new();
            let facts = empty_facts(program, &plan, &sigs, &methods);
            let mut fuel = Fuel::new(200_000);
            run_legalise_with(&mut unit, &facts, legalise(), &mut fuel);

            let MemberAst::Method(m) = &unit.classes[0].members[0] else {
                panic!("expected main");
            };
            assert_eq!(
                m.body.stmts.len(),
                3,
                "out-of-order impure stores must hoist BOTH in original order: {:?}",
                m.body.stmts
            );
            let Stmt::Declare {
                local: first_tmp, ..
            } = &m.body.stmts[0]
            else {
                panic!("expected first hoisted temp for arr[1]");
            };
            let Stmt::Declare {
                local: second_tmp, ..
            } = &m.body.stmts[1]
            else {
                panic!("expected second hoisted temp for arr[0]");
            };
            let Stmt::Expr(Expr {
                kind: ExprKind::Call { args, .. },
                ..
            }) = &m.body.stmts[2]
            else {
                panic!("expected mutableListOf call");
            };
            assert_eq!(args.len(), 2);
            assert!(
                matches!(args[0].kind, ExprKind::Local(l) if l == *second_tmp)
                    && matches!(args[1].kind, ExprKind::Local(l) if l == *first_tmp),
                "mutableListOf args must be (second_tmp, first_tmp), got {args:?}"
            );
        }

        // Case B: Mutation inside `store_set` (`arr[0] = x; arr[1] = (x = 2); mutableListOf(arr)`)
        // must hoist `x` BEFORE `x = 2`!
        {
            let mut cls = ClassAst::new(gen_id, gen_ty, AccessFlags::PUBLIC);
            let mut m = MethodAst::new(
                main_m,
                MethodKind::Static,
                AccessFlags::PUBLIC | AccessFlags::STATIC,
                JType::VOID,
            );
            m.body.locals.push(LocalDecl::var(arr_jty.clone()));
            m.body.locals.push(LocalDecl::var(JType::INT));
            m.body.stmts.push(Stmt::Declare {
                local: LocalId(1),
                init: Some(Expr::lit(Literal::Int(1), JType::INT)),
            });
            m.body.stmts.push(Stmt::Declare {
                local: LocalId(0),
                init: Some(Expr::synth(
                    ExprKind::NewArray {
                        ty: arr_jty.clone(),
                        dims: vec![Expr::lit(Literal::Int(2), JType::INT)],
                        init: None,
                    },
                    arr_jty.clone(),
                )),
            });
            m.body.stmts.push(Stmt::Expr(Expr::synth(
                ExprKind::Assign {
                    target: Box::new(Expr::synth(
                        ExprKind::ArrayIndex {
                            arr: Box::new(Expr::local(LocalId(0), arr_jty.clone())),
                            idx: Box::new(Expr::lit(Literal::Int(0), JType::INT)),
                        },
                        JType::class(num_ty),
                    )),
                    op: None,
                    value: Box::new(Expr::local(LocalId(1), JType::INT)),
                },
                JType::class(num_ty),
            )));
            m.body.stmts.push(Stmt::Expr(Expr::synth(
                ExprKind::Assign {
                    target: Box::new(Expr::synth(
                        ExprKind::ArrayIndex {
                            arr: Box::new(Expr::local(LocalId(0), arr_jty.clone())),
                            idx: Box::new(Expr::lit(Literal::Int(1), JType::INT)),
                        },
                        JType::class(num_ty),
                    )),
                    op: None,
                    value: Box::new(Expr::synth(
                        ExprKind::Assign {
                            target: Box::new(Expr::local(LocalId(1), JType::INT)),
                            op: None,
                            value: Box::new(Expr::lit(Literal::Int(2), JType::INT)),
                        },
                        JType::INT,
                    )),
                },
                JType::class(num_ty),
            )));
            m.body.stmts.push(Stmt::Expr(Expr::synth(
                ExprKind::Call {
                    recv: None,
                    target: InvokeTarget::Method(mutable_list_of),
                    kind: InvokeKind::Static,
                    type_args: Vec::new(),
                    args: vec![Expr::local(LocalId(0), arr_jty)],
                },
                JType::class(list_ty),
            )));
            cls.members.push(MemberAst::Method(m));

            let mut unit = UnitAst::new(gen_id, vec![cls]);
            let methods: Vec<MethodFacts> = Vec::new();
            let facts = empty_facts(program, &plan, &sigs, &methods);
            let mut fuel = Fuel::new(200_000);
            run_legalise_with(&mut unit, &facts, legalise(), &mut fuel);

            let MemberAst::Method(m) = &unit.classes[0].members[0] else {
                panic!("expected main");
            };
            // `var x = 1; var tmp = x; ...` — `x` must be snapshot BEFORE `x = 2`!
            assert!(
                matches!(
                    &m.body.stmts[1],
                    Stmt::Declare {
                        local,
                        init: Some(Expr {
                            kind: ExprKind::Local(src),
                            ..
                        }),
                    } if *local != LocalId(1) && *src == LocalId(1)
                ),
                "expected hoisted snapshot of mutated local x before store_set mutation, got {:?}",
                m.body.stmts
            );
        }
    });
}

#[test]
fn hoist_nullable_field_deref_hoists_all_args_up_to_last_impure() {
    with_fixture_plan("basics", "", |program, plan, _planned, sigs| {
        let acct_ty = tid(program, "Lfx/kotlin/basics/Account;");
        let str_ty = tid(program, "Ljava/lang/String;");
        let label_f = fid(
            program,
            "Lfx/kotlin/basics/Account;->label:Ljava/lang/String;",
        );
        let get_label = mid(
            program,
            "Lfx/kotlin/basics/Account;->getLabel()Ljava/lang/String;",
        );
        let to_upper = mid(
            program,
            "Ljava/lang/String;->toUpperCase(Ljava/util/Locale;)Ljava/lang/String;",
        );
        let str_len = mid(program, "Ljava/lang/String;->length()I");

        let acct_id = program.class_id(acct_ty).unwrap();
        let mut acct_cls = ClassAst::new(acct_id, acct_ty, AccessFlags::PUBLIC);
        acct_cls.members.push(MemberAst::Field(FieldAst {
            id: label_f,
            access: AccessFlags::PRIVATE,
            ty: JType::class(str_ty),
            annotations: Vec::new(),
            init: None,
            locals: Vec::new(),
            comments: Vec::new(),
            hidden: None,
            kotlin_non_null: false,
        }));
        let mut m = MethodAst::new(
            get_label,
            MethodKind::Instance,
            AccessFlags::PUBLIC,
            JType::class(str_ty),
        );
        m.body.locals.push(LocalDecl::var(JType::INT));
        m.body.locals.push(LocalDecl::param(JType::class(str_ty)));
        // `this.label.call(1, x, impureCall())`: `1` (Lit) stays inline, `x` (Local before
        // `impureCall()`) MUST be hoisted before `impureCall()`!
        m.body.stmts.push(Stmt::Return(Some(Expr::synth(
            ExprKind::Call {
                recv: Some(Box::new(Expr::synth(
                    ExprKind::Field {
                        obj: Some(Box::new(Expr::synth(ExprKind::This, JType::class(acct_ty)))),
                        field: label_f,
                    },
                    JType::class(str_ty),
                ))),
                target: InvokeTarget::Method(to_upper),
                kind: InvokeKind::Virtual,
                type_args: Vec::new(),
                args: vec![
                    Expr::lit(Literal::Int(1), JType::INT),
                    Expr::local(LocalId(0), JType::INT),
                    Expr::synth(
                        ExprKind::Call {
                            recv: Some(Box::new(Expr::local(LocalId(1), JType::class(str_ty)))),
                            target: InvokeTarget::Method(str_len),
                            kind: InvokeKind::Virtual,
                            type_args: Vec::new(),
                            args: Vec::new(),
                        },
                        JType::INT,
                    ),
                ],
            },
            JType::class(str_ty),
        ))));
        acct_cls.members.push(MemberAst::Method(m));

        let mut unit = UnitAst::new(acct_id, vec![acct_cls]);
        let methods: Vec<MethodFacts> = Vec::new();
        let facts = empty_facts(program, &plan, &sigs, &methods);
        let mut fuel = Fuel::new(200_000);
        run_legalise_with(&mut unit, &facts, legalise(), &mut fuel);

        let MemberAst::Method(gl) = &unit.classes[0].members[1] else {
            panic!("expected getLabel");
        };
        // Expected 4 stmts: `var r = this.label; var a0 = x; var a1 = s.length(); return r!!.call(1, a0, a1)`
        assert_eq!(
            gl.body.stmts.len(),
            4,
            "expected recv + x + impureCall hoisted (keeping Lit 1 inline), got {:?}",
            gl.body.stmts
        );
        assert!(
            matches!(
                &gl.body.stmts[1],
                Stmt::Declare {
                    init: Some(Expr {
                        kind: ExprKind::Local(l),
                        ..
                    }),
                    ..
                } if *l == LocalId(0)
            ),
            "pure local x before impure arg must be hoisted before impure arg: {:?}",
            gl.body.stmts
        );
        assert!(
            matches!(
                &gl.body.stmts[2],
                Stmt::Declare {
                    init: Some(Expr {
                        kind: ExprKind::Call { .. },
                        ..
                    }),
                    ..
                }
            ),
            "impure arg must be hoisted after x: {:?}",
            gl.body.stmts
        );
    });
}

#[test]
fn inner_class_ctor_receiver_checks_proto_and_uses_outer_this_in_receiver_lambda() {
    with_fixture_plan("classes", "", |program, plan, _planned, sigs| {
        let outer_ty = tid(program, "Lfx/kotlin/classes/Outer;");
        let inner_ty = tid(program, "Lfx/kotlin/classes/Outer$Inner;");
        let str_ty = tid(program, "Ljava/lang/String;");
        let obj_ty = program.object_type();
        let inner_ctor = mid(
            program,
            "Lfx/kotlin/classes/Outer$Inner;-><init>(Lfx/kotlin/classes/Outer;I)V",
        );
        let make_inner = mid(
            program,
            "Lfx/kotlin/classes/Outer;->makeInner()Lfx/kotlin/classes/Outer$Inner;",
        );

        let outer_id = program.class_id(outer_ty).unwrap();
        let mut cls = ClassAst::new(outer_id, outer_ty, AccessFlags::PUBLIC);
        let mut m = MethodAst::new(
            make_inner,
            MethodKind::Instance,
            AccessFlags::PUBLIC,
            JType::class(inner_ty),
        );
        // Stmt 0: `ctor: None` -> must NOT attach `outer`!
        m.body.stmts.push(Stmt::Expr(Expr::synth(
            ExprKind::New {
                outer: None,
                ty: JType::class(inner_ty),
                ctor: None,
                args: vec![Expr::lit(Literal::Int(1), JType::INT)],
                body: None,
            },
            JType::class(inner_ty),
        )));
        // Stmt 1: `args.len() == proto.params.len()` (outer arg still present!) -> must NOT attach!
        m.body.stmts.push(Stmt::Expr(Expr::synth(
            ExprKind::New {
                outer: None,
                ty: JType::class(inner_ty),
                ctor: Some(inner_ctor),
                args: vec![
                    Expr::synth(ExprKind::This, JType::class(outer_ty)),
                    Expr::lit(Literal::Int(1), JType::INT),
                ],
                body: None,
            },
            JType::class(inner_ty),
        )));
        // Stmt 2: inside a receiver-`KLambda` -> must attach `OuterThis(outer_ty)`, NOT bare `This`!
        m.body.stmts.push(Stmt::Expr(Expr::synth(
            ExprKind::KLambda(Box::new(KLambda {
                params: Vec::new(),
                receiver: Some(KType::not_null(JType::class(str_ty))),
                body: KBlock {
                    stmts: Vec::new(),
                    value: Some(Box::new(Expr::synth(
                        ExprKind::New {
                            outer: None,
                            ty: JType::class(inner_ty),
                            ctor: Some(inner_ctor),
                            args: vec![Expr::lit(Literal::Int(1), JType::INT)],
                            body: None,
                        },
                        JType::class(inner_ty),
                    ))),
                },
                origin: LambdaOrigin::KotlinClass(outer_id),
                suspend: false,
                composable: false,
                sam_ctor: None,
            })),
            JType::class(obj_ty),
        )));
        cls.members.push(MemberAst::Method(m));

        let mut unit = UnitAst::new(outer_id, vec![cls]);
        let methods: Vec<MethodFacts> = Vec::new();
        let facts = empty_facts(program, &plan, &sigs, &methods);
        let mut fuel = Fuel::new(200_000);
        run_legalise_with(&mut unit, &facts, legalise(), &mut fuel);

        let MemberAst::Method(m) = &unit.classes[0].members[0] else {
            panic!("expected makeInner");
        };
        let Stmt::Expr(Expr {
            kind: ExprKind::New { outer: o0, .. },
            ..
        }) = &m.body.stmts[0]
        else {
            panic!("expected stmt 0 New");
        };
        assert!(
            o0.is_none(),
            "New with ctor == None must not attach outer receiver"
        );

        let Stmt::Expr(Expr {
            kind: ExprKind::New { outer: o1, .. },
            ..
        }) = &m.body.stmts[1]
        else {
            panic!("expected stmt 1 New");
        };
        assert!(
            o1.is_none(),
            "New whose args already include outer param must not attach outer receiver"
        );

        let Stmt::Expr(Expr {
            kind: ExprKind::KLambda(kl),
            ..
        }) = &m.body.stmts[2]
        else {
            panic!("expected stmt 2 KLambda");
        };
        let Some(Expr {
            kind: ExprKind::New { outer: o2, .. },
            ..
        }) = kl.body.value.as_deref()
        else {
            panic!("expected New inside receiver KLambda");
        };
        assert!(
            matches!(o2.as_deref().map(|o| &o.kind), Some(ExprKind::OuterThis(t)) if *t == outer_ty),
            "inside receiver KLambda, inner ctor must attach OuterThis(outer_ty), not bare This; got {o2:?}"
        );
    });
}

#[test]
fn raw_projected_recv_not_wrapped_in_not_null_cast_when_platform_and_impure_args() {
    with_fixture_plan("generics", "", |program, plan, _planned, sigs| {
        let gen_ty = tid(program, "Lfx/kotlin/generics/GenericsKt;");
        let fn1_ty = tid(program, "Lkotlin/jvm/functions/Function1;");
        let obj_ty = program.object_type();
        let invoke_m = mid(
            program,
            "Lkotlin/jvm/functions/Function1;->invoke(Ljava/lang/Object;)Ljava/lang/Object;",
        );
        let hash_code_m = mid(program, "Ljava/lang/Object;->hashCode()I");
        let main_m = mid(program, "Lfx/kotlin/generics/GenericsKt;->main()V");

        let gen_id = program.class_id(gen_ty).unwrap();
        let mut cls = ClassAst::new(gen_id, gen_ty, AccessFlags::PUBLIC);
        let mut m = MethodAst::new(
            main_m,
            MethodKind::Static,
            AccessFlags::PUBLIC | AccessFlags::STATIC,
            JType::VOID,
        );
        // Platform-typed raw `Function1` from an `ExternField` (Null::Platform, NOT proven non-null).
        m.body.locals.push(LocalDecl::param(JType::class(obj_ty)));
        let platform_fn = || {
            Expr::synth(
                ExprKind::ExternField {
                    class: obj_ty,
                    name: "fnField".into(),
                    descriptor: "Lkotlin/jvm/functions/Function1;".into(),
                },
                JType::class(fn1_ty),
            )
        };
        // Stmt 0: `platformFn.invoke(p0.hashCode())` (impure arg!) -> must NOT wrap in NotNullCast!
        m.body.stmts.push(Stmt::Expr(Expr::synth(
            ExprKind::Call {
                recv: Some(Box::new(platform_fn())),
                target: InvokeTarget::Method(invoke_m),
                kind: InvokeKind::Interface,
                type_args: Vec::new(),
                args: vec![Expr::synth(
                    ExprKind::Call {
                        recv: Some(Box::new(Expr::local(LocalId(0), JType::class(obj_ty)))),
                        target: InvokeTarget::Method(hash_code_m),
                        kind: InvokeKind::Virtual,
                        type_args: Vec::new(),
                        args: Vec::new(),
                    },
                    JType::INT,
                )],
            },
            JType::class(obj_ty),
        )));
        // Stmt 1: `platformFn.invoke(p0)` (pure arg!) -> MAY wrap in NotNullCast!
        m.body.stmts.push(Stmt::Expr(Expr::synth(
            ExprKind::Call {
                recv: Some(Box::new(platform_fn())),
                target: InvokeTarget::Method(invoke_m),
                kind: InvokeKind::Interface,
                type_args: Vec::new(),
                args: vec![Expr::local(LocalId(0), JType::class(obj_ty))],
            },
            JType::class(obj_ty),
        )));
        cls.members.push(MemberAst::Method(m));

        let mut unit = UnitAst::new(gen_id, vec![cls]);
        let methods: Vec<MethodFacts> = Vec::new();
        let facts = empty_facts(program, &plan, &sigs, &methods);
        let mut fuel = Fuel::new(200_000);
        run_legalise_with(&mut unit, &facts, legalise(), &mut fuel);

        let MemberAst::Method(m) = &unit.classes[0].members[0] else {
            panic!("expected main");
        };
        let Stmt::Expr(Expr {
            kind: ExprKind::Call { recv: Some(r0), .. },
            ..
        }) = &m.body.stmts[0]
        else {
            panic!("expected stmt 0 call");
        };
        assert!(
            !matches!(r0.kind, ExprKind::NotNullCast { .. }),
            "platform raw Function1 recv with impure arg must NOT get eager NotNullCast, got {:?}",
            r0.kind
        );

        let Stmt::Expr(Expr {
            kind: ExprKind::Call { recv: Some(r1), .. },
            ..
        }) = &m.body.stmts[1]
        else {
            panic!("expected stmt 1 call");
        };
        assert!(
            matches!(r1.kind, ExprKind::NotNullCast { .. }),
            "platform raw Function1 recv with pure arg should get NotNullCast, got {:?}",
            r1.kind
        );
    });
}

#[test]
fn shadowed_method_type_param_does_not_inherit_class_upper_bound() {
    with_fixture_plan("generics", "", |program, plan, _planned, sigs| {
        let box_ty = tid(program, "Lfx/kotlin/generics/Box;");
        let comp_ty = tid(program, "Ljava/lang/Comparable;");
        let map_m = mid(
            program,
            "Lfx/kotlin/generics/Box;->map(Lkotlin/jvm/functions/Function1;)Lfx/kotlin/generics/Box;",
        );
        let box_id = program.class_id(box_ty).unwrap();
        let mut cls = ClassAst::new(box_id, box_ty, AccessFlags::PUBLIC);

        // Class `Box<T : Comparable<T>>` has bounded `T`, but our method declares an UNBOUNDED
        // method type param ALSO named `T` (shadowing the class's `T`).
        let shadowed_t = JType::TypeVar {
            owner: JTypeVarOwner::Method(map_m),
            index: 0,
            name: "T".into(),
        };
        let mut m = MethodAst::new(
            map_m,
            MethodKind::Instance,
            AccessFlags::PUBLIC,
            JType::class(comp_ty),
        );
        m.body.locals.push(LocalDecl::param(shadowed_t.clone()));
        m.params.push(JParam {
            local: LocalId(0),
            annotations: Vec::new(),
        });
        m.kotlin = Some(Box::new(KotlinFunDecl {
            name: "shadowTest".into(),
            modifiers: KModifiers {
                visibility: KVisibility::Public,
                modality: Modality::Final,
                flags: KFlags::NONE,
                jvm: Vec::new(),
            },
            type_params: vec![KTypeParam {
                name: "T".into(),
                variance: dexrs_ast::KVariance::Invariant,
                reified: false,
                bounds: Vec::new(), // unbounded!
            }],
            receiver: None,
            receiver_local: None,
            params: vec![KParam {
                local: LocalId(0),
                name: "x".into(),
                ty: KType::not_null(shadowed_t.clone()),
                default: None,
                vararg: false,
            }],
            ret: KType::not_null(JType::class(comp_ty)),
        }));
        m.body.stmts.push(Stmt::Return(Some(Expr::synth(
            ExprKind::Cast {
                ty: JType::class(comp_ty),
                e: Box::new(Expr::local(LocalId(0), shadowed_t)),
            },
            JType::class(comp_ty),
        ))));
        cls.members.push(MemberAst::Method(m));

        let mut unit = UnitAst::new(box_id, vec![cls]);
        let methods: Vec<MethodFacts> = Vec::new();
        let facts = empty_facts(program, &plan, &sigs, &methods);
        let mut fuel = Fuel::new(200_000);
        run_legalise_with(&mut unit, &facts, legalise(), &mut fuel);

        let MemberAst::Method(m) = &unit.classes[0].members[0] else {
            panic!("expected shadowTest");
        };
        let Stmt::Return(Some(ret_e)) = &m.body.stmts[0] else {
            panic!("expected return");
        };
        assert!(
            matches!(
                ret_e.kind,
                ExprKind::Cast { .. } | ExprKind::NotNullCast { .. }
            ),
            "unbounded method type param T shadowing class T : Comparable must NOT strip `as Comparable`, got {:?}",
            ret_e.kind
        );
    });
}

#[test]
fn refine_private_r8_helpers_rejects_early_value_return_klambda() {
    with_fixture_plan("lambdas", ".r8", |program, plan, _planned, sigs| {
        let lkt_ty = tid(program, "Lfx/kotlin/lambdas/LambdasKt;");
        let fn1_ty = tid(program, "Lkotlin/jvm/functions/Function1;");
        let helper_m = mid(
            program,
            "Lfx/kotlin/lambdas/LambdasKt;->curried$lambda$0(II)Lkotlin/jvm/functions/Function1;",
        );

        let lkt_id = program.class_id(lkt_ty).unwrap();
        let mut cls = ClassAst::new(lkt_id, lkt_ty, AccessFlags::PUBLIC);
        let mut m = MethodAst::new(
            helper_m,
            MethodKind::Static,
            AccessFlags::PRIVATE | AccessFlags::STATIC,
            JType::class(fn1_ty),
        );
        m.body.locals.push(LocalDecl::param(JType::INT));
        m.body.locals.push(LocalDecl::param(JType::INT));
        m.body.locals.push(LocalDecl::var(JType::INT));
        m.params.push(JParam {
            local: LocalId(0),
            annotations: Vec::new(),
        });
        m.params.push(JParam {
            local: LocalId(1),
            annotations: Vec::new(),
        });
        // `body.value == None`, but `body.stmts` has `Stmt::Return(Some(42))` -> MUST NOT infer `Unit`!
        m.body.stmts.push(Stmt::Return(Some(Expr::synth(
            ExprKind::KLambda(Box::new(KLambda {
                params: vec![LambdaParam {
                    local: LocalId(2),
                    typed: true,
                    it: false,
                }],
                receiver: None,
                body: KBlock {
                    stmts: vec![Stmt::Return(Some(Expr::lit(Literal::Int(42), JType::INT)))],
                    value: None,
                },
                origin: LambdaOrigin::KotlinClass(lkt_id),
                suspend: false,
                composable: false,
                sam_ctor: None,
            })),
            JType::class(fn1_ty),
        ))));
        cls.members.push(MemberAst::Method(m));

        let mut unit = UnitAst::new(lkt_id, vec![cls]);
        let methods: Vec<MethodFacts> = Vec::new();
        let facts = empty_facts(program, &plan, &sigs, &methods);
        let mut fuel = Fuel::new(200_000);
        run_legalise_with(&mut unit, &facts, legalise(), &mut fuel);

        let MemberAst::Method(m) = &unit.classes[0].members[0] else {
            panic!("expected helper");
        };
        assert!(
            m.kotlin.is_none(),
            "KLambda with body.value == None and Stmt::Return(Some(_)) must NOT infer Unit return: {:?}",
            m.kotlin
        );
    });
}

#[test]
fn folded_kotlin_getter_is_not_overridden_to_nullable() {
    with_fixture_plan("basics", "", |program, plan, _planned, sigs| {
        let acct_ty = tid(program, "Lfx/kotlin/basics/Account;");
        let basics_ty = tid(program, "Lfx/kotlin/basics/BasicsKt;");
        let str_ty = tid(program, "Ljava/lang/String;");
        let get_label = mid(
            program,
            "Lfx/kotlin/basics/Account;->getLabel()Ljava/lang/String;",
        );
        let main_m = mid(program, "Lfx/kotlin/basics/BasicsKt;->main()V");
        let str_len = mid(program, "Ljava/lang/String;->length()I");

        let acct_id = program.class_id(acct_ty).unwrap();
        let mut acct_cls = ClassAst::new(acct_id, acct_ty, AccessFlags::PUBLIC);
        let mut get_label_m = MethodAst::new(
            get_label,
            MethodKind::Instance,
            AccessFlags::PUBLIC,
            JType::class(str_ty),
        );
        // Mark `getLabel` as hidden (folded into a Kotlin property).
        get_label_m.hidden = Some(dexrs_ast::HiddenReason::new(dexrs_ast::HideKind::Accessor));
        acct_cls.members.push(MemberAst::Method(get_label_m));

        let basics_id = program.class_id(basics_ty).unwrap();
        let mut basics_cls = ClassAst::new(basics_id, basics_ty, AccessFlags::PUBLIC);
        let mut main_ast = MethodAst::new(
            main_m,
            MethodKind::Static,
            AccessFlags::PUBLIC | AccessFlags::STATIC,
            JType::VOID,
        );
        main_ast
            .body
            .locals
            .push(LocalDecl::var(JType::class(acct_ty)));
        main_ast.body.stmts.push(Stmt::Expr(Expr::synth(
            ExprKind::Call {
                recv: Some(Box::new(Expr::synth(
                    ExprKind::Call {
                        recv: Some(Box::new(Expr::local(LocalId(0), JType::class(acct_ty)))),
                        target: InvokeTarget::Method(get_label),
                        kind: InvokeKind::Virtual,
                        type_args: Vec::new(),
                        args: Vec::new(),
                    },
                    JType::class(str_ty),
                ))),
                target: InvokeTarget::Method(str_len),
                kind: InvokeKind::Virtual,
                type_args: Vec::new(),
                args: Vec::new(),
            },
            JType::INT,
        )));
        basics_cls.members.push(MemberAst::Method(main_ast));

        let mut unit = UnitAst::new(acct_id, vec![acct_cls, basics_cls]);
        let methods: Vec<MethodFacts> = Vec::new();
        let facts = empty_facts(program, &plan, &sigs, &methods);
        let mut fuel = Fuel::new(200_000);
        run_legalise_with(&mut unit, &facts, legalise(), &mut fuel);

        let MemberAst::Method(mm) = &unit.classes[1].members[0] else {
            panic!("expected main method");
        };
        let Stmt::Expr(Expr {
            kind: ExprKind::Call { recv: Some(r), .. },
            ..
        }) = &mm.body.stmts[0]
        else {
            panic!("expected call stmt");
        };
        assert!(
            !matches!(r.kind, ExprKind::NotNull(_)),
            "folded (hidden) Kotlin getter with non-null metadata must NOT be overridden to Nullable: {:?}",
            r.kind
        );
    });
}
