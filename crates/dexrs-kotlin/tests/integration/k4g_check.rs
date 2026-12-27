//! Wave 4 Unit A (`k4g-check`) regression tests:
//!
//! 1. Suspend return nullability in `plan/decl.rs`, `check/typing.rs` (`Cx::result_type`), and
//!    exact `UseSite` argument slots on `KCall` / `KNew` in `check/legalise.rs`.
//! 2. `LocalDecl::origin` and cross-method `Provenance` resolution in `fill_locals`,
//!    `values_null`, and `expr_proven_non_null`.
//! 3. Exact kotlinc recompilation fixes for `delegation` (`ObservableProperty<V>` generic
//!    overrides), `coroutinesx` (`Stmt::LocalClass` capture-aware overwrite splitting), and
//!    `collections` (`collectionSizeOrDefault` with proven non-null receiver, `windowed$default`,
//!    `emptyList()` type argument).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::print_stdout,
    clippy::print_stderr,
    reason = "integration tests assert directly on AST and typing results"
)]

use super::common;

use std::path::Path;
use std::sync::Arc;

use dexrs_ast::{
    Body, ClassAst, Expr, ExprKind, JParam, JType, JTypeArg, KArg, KCall, KFlags, KLocal,
    KModifiers, KNew, KNull, KType, KVisibility, Literal, LocalDecl, LocalRole, MemberAst,
    MethodAst, MethodKind, Modality, Provenance, Stmt, Tier, UnitAst,
};
use dexrs_idioms::{KotlinPlan, MethodFacts, Plan, Scope, UnitFacts, run_legalise_with};
use dexrs_ir::{Fuel, InvokeTarget};
use dexrs_kotlin::{
    KotlinBudgets, KotlinOptions, KotlinPlanned, check_kotlin_with_fuel, languages, legalise, plan,
};
use dexrs_model::{AccessFlags, InvokeKind, MethodId, Prim, Program};
use dexrs_types::{DeclaredTypes, Nullability, UnitSignatures, infer};

use common::plan_util;

fn with_plan(set: &str, f: impl FnOnce(&Program<'_>, Plan, Arc<KotlinPlanned>, UnitSignatures)) {
    let dex = plan_util::fixtures_dir()
        .join("dex")
        .join(format!("kotlin-{set}.dex"));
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

fn class_ty(program: &Program<'_>, desc: &str) -> JType {
    JType::class(program.symbols().lookup_type(desc).expect(desc))
}

fn infer_facts(
    program: &Program<'_>,
    sigs: &UnitSignatures,
    planned: &KotlinPlanned,
    m: MethodId,
) -> MethodFacts {
    let ir = plan_util::lift_method(program, m).expect("lift method");
    let mut decl = DeclaredTypes::of_method(&ir, program, sigs);
    decl.kotlin = Some(planned.program.kotlin_decl(program, m).unwrap_or_default());
    let mut fuel = Fuel::new(1_000_000);
    let types = infer(&ir, program, &decl, sigs, &mut fuel);
    MethodFacts {
        method: m,
        ir: Some(ir),
        types: Some(types),
        tier: Tier::Expression,
    }
}

// ---------------------------------------------------------------------------
// Fix 1a: Suspend return nullability in `plan/decl.rs`
// ---------------------------------------------------------------------------

#[test]
fn suspend_return_nullability_in_kotlin_decl() {
    with_plan("coroutinesx", |program, _plan, planned, _sigs| {
        let kp = &planned.program;

        // Concrete non-null suspend returns record `Nullability::NotNull` with `ty: None`.
        for desc in [
            "Lfx/kotlin/coroutinesx/CoroutinesXKt;->countDown(ILkotlin/coroutines/Continuation;)Ljava/lang/Object;",
            "Lfx/kotlin/coroutinesx/CoroutinesXKt;->flows(Lkotlin/coroutines/Continuation;)Ljava/lang/Object;",
            "Lfx/kotlin/coroutinesx/CoroutinesXKt;->switched(ILkotlin/coroutines/Continuation;)Ljava/lang/Object;",
        ] {
            let m = mid(program, desc);
            let kd = kp
                .kotlin_decl(program, m)
                .unwrap_or_else(|| panic!("expected KotlinDecl for {desc}"));
            assert_eq!(
                kd.ret.ty, None,
                "{desc}: JVM Object erasure must keep ty=None"
            );
            assert!(!kd.ret.flexible, "{desc}: not flexible");
            assert_eq!(
                kd.ret.nullability,
                Nullability::NotNull,
                "{desc}: non-null concrete suspend return"
            );
        }

        // Nullable generic suspend return (`withTimeoutOrNull<T>: T?`) records `Nullable`, `ty: None`.
        let wton = mid(
            program,
            "Lkotlinx/coroutines/TimeoutKt;->withTimeoutOrNull(JLkotlin/jvm/functions/Function2;Lkotlin/coroutines/Continuation;)Ljava/lang/Object;",
        );
        let wton_decl = kp
            .kotlin_decl(program, wton)
            .expect("KotlinDecl for withTimeoutOrNull");
        assert_eq!(wton_decl.ret.ty, None);
        assert!(!wton_decl.ret.flexible);
        assert_eq!(wton_decl.ret.nullability, Nullability::Nullable);

        // Unconstrained generic suspend return (`withContext<T>: T`, `coroutineScope<R>: R`) keeps `Unknown`.
        let wc = mid(
            program,
            "Lkotlinx/coroutines/BuildersKt;->withContext(Lkotlin/coroutines/CoroutineContext;Lkotlin/jvm/functions/Function2;Lkotlin/coroutines/Continuation;)Ljava/lang/Object;",
        );
        let wc_decl = kp
            .kotlin_decl(program, wc)
            .expect("KotlinDecl for withContext");
        assert_eq!(wc_decl.ret.ty, None);
        assert_eq!(wc_decl.ret.nullability, Nullability::Unknown);
    });
}

// ---------------------------------------------------------------------------
// Fix 1b: `Cx::result_type` recovers suspend nullability even when retyped
// ---------------------------------------------------------------------------

#[test]
fn suspend_kcall_recovers_exact_nullability_after_retyping_from_object() {
    with_plan("coroutinesx", |program, plan, _planned, sigs| {
        let s = program.symbols();
        let flows_m = mid(
            program,
            "Lfx/kotlin/coroutinesx/CoroutinesXKt;->flows(Lkotlin/coroutines/Continuation;)Ljava/lang/Object;",
        );
        let wton_m = mid(
            program,
            "Lkotlinx/coroutines/TimeoutKt;->withTimeoutOrNull(JLkotlin/jvm/functions/Function2;Lkotlin/coroutines/Continuation;)Ljava/lang/Object;",
        );
        let host = mid(
            program,
            "Lfx/kotlin/coroutinesx/CoroutinesXKt;->useAll()Ljava/lang/String;",
        );
        let host_cls = s.method(host).class;
        let host_cid = program.class_id(host_cls).unwrap();
        let str_ty = class_ty(program, "Ljava/lang/String;");

        let lift = |m| plan_util::lift_method(program, m);
        let facts = UnitFacts {
            program,
            plan: &plan,
            sigs: &sigs,
            methods: &[],
            lift_other: &lift,
            unit: plan.unit_of(host_cid).unwrap(),
        };
        let scope = Scope::new(&facts, host_cls)
            .with_method(host, true)
            .with_return(&str_ty);

        // Positive: `flows()` retyped from `Object` to `String` is `NotNull` -> fits `String` return.
        let mut ok_body = Body::default();
        ok_body.stmts.push(Stmt::Return(Some(Expr::synth(
            ExprKind::KCall(Box::new(KCall {
                recv: None,
                target: flows_m,
                kind: InvokeKind::Static,
                args: Vec::new(),
                suspend: true,
                composable: false,
                default: None,
            })),
            str_ty.clone(),
        ))));
        let mut fuel = Fuel::new(100_000);
        assert!(
            check_kotlin_with_fuel(&ok_body, &scope, &mut fuel).is_ok(),
            "retyped non-null suspend KCall must fit non-null String return"
        );

        // Negative: `withTimeoutOrNull(...)` (`T?`) retyped to `String` must stay `Nullable`
        // and be rejected in a non-null `String` return slot!
        let mut bad_body = Body::default();
        bad_body.stmts.push(Stmt::Return(Some(Expr::synth(
            ExprKind::KCall(Box::new(KCall {
                recv: None,
                target: wton_m,
                kind: InvokeKind::Static,
                args: vec![
                    KArg {
                        param: 0,
                        name: None,
                        value: Expr::lit(Literal::Long(10), JType::LONG),
                    },
                    KArg {
                        param: 1,
                        name: None,
                        value: Expr::lit(Literal::Null, JType::Null),
                    },
                ],
                suspend: true,
                composable: false,
                default: None,
            })),
            str_ty.clone(),
        ))));
        let mut fuel = Fuel::new(100_000);
        assert!(
            check_kotlin_with_fuel(&bad_body, &scope, &mut fuel).is_err(),
            "retyped nullable suspend KCall (`T?`) must be rejected in non-null String return"
        );
    });
}

// ---------------------------------------------------------------------------
// Fix 1c + Fix 2: `LocalDecl::origin`, cross-method `Provenance`, `KCall`/`KNew` slots
// ---------------------------------------------------------------------------

#[test]
fn fill_locals_respects_local_origin_type_table() {
    with_plan("coroutines", |program, plan, planned, sigs| {
        let s = program.symbols();
        // Pick two distinct methods whose IRs have a known non-null value and a known nullable value.
        let host = mid(
            program,
            "Lfx/kotlin/coroutines/CoroutinesKt;->useAll()Ljava/lang/String;",
        );
        let origin_m = mid(
            program,
            "Lfx/kotlin/coroutines/CoroutinesKt;->twoSteps(ILkotlin/coroutines/Continuation;)Ljava/lang/Object;",
        );
        let f_host = infer_facts(program, &sigs, &planned, host);
        let f_origin = infer_facts(program, &sigs, &planned, origin_m);

        let host_types = f_host.types.as_ref().unwrap();
        let origin_types = f_origin.types.as_ref().unwrap();
        let origin_ir = f_origin.ir.as_ref().unwrap();

        // Find a ValueId `v_nn` that is `NotNull` in `origin_m`, and a ValueId `v_diff` where
        // `origin_m` and `host` disagree (or a `NotNull` value in `origin_m` past `host`'s range).
        let v_origin_nn = (0..origin_ir.values.len())
            .map(|i| dexrs_ir::ValueId(i as u32))
            .find(|&v| {
                origin_types.nullability(v) == Nullability::NotNull
                    && host_types.nullability(v) != Nullability::NotNull
            })
            .expect("expected a ValueId that is NotNull in origin_m but not in host");

        let host_cls = s.method(host).class;
        let host_cid = program.class_id(host_cls).unwrap();
        let str_ty = class_ty(program, "Ljava/lang/String;");

        let mut body = Body::default();
        let mut from_origin = LocalDecl::var(str_ty.clone());
        from_origin.origin = Some(origin_m);
        from_origin.values.push(v_origin_nn);
        let l_origin = body.add_local(from_origin).unwrap();

        // Without `origin`, the exact same ValueId would index `host`'s TypeTable (not NotNull).
        let mut from_host = LocalDecl::var(str_ty.clone());
        from_host.values.push(v_origin_nn);
        let l_host = body.add_local(from_host).unwrap();

        body.stmts.push(Stmt::Declare {
            local: l_origin,
            init: None,
        });
        body.stmts.push(Stmt::Declare {
            local: l_host,
            init: None,
        });
        body.stmts.push(Stmt::Return(Some(Expr::lit(
            Literal::string("ok"),
            str_ty.clone(),
        ))));

        let mut m = MethodAst::new(host, MethodKind::Static, AccessFlags::PUBLIC, str_ty);
        m.body = body;
        let mut cls = ClassAst::new(host_cid, host_cls, AccessFlags::PUBLIC);
        cls.members.push(MemberAst::Method(m));
        let mut unit = UnitAst::new(host_cid, vec![cls]);

        let mut mfacts = vec![f_host, f_origin];
        MethodFacts::sort(&mut mfacts);
        let lift = |m| plan_util::lift_method(program, m);
        let facts = UnitFacts {
            program,
            plan: &plan,
            sigs: &sigs,
            methods: &mfacts,
            lift_other: &lift,
            unit: plan.unit_of(host_cid).unwrap(),
        };
        let mut fuel = Fuel::new(1_000_000);
        let _ = run_legalise_with(&mut unit, &facts, legalise(), &mut fuel);

        let (_, out_m) = unit.method(host).unwrap();
        assert_eq!(
            out_m
                .body
                .local(l_origin)
                .and_then(|d| d.kotlin.as_ref())
                .map(|k| k.null),
            Some(KNull::NotNull),
            "local with origin=Some(origin_m) must read origin_m's TypeTable"
        );
        assert_ne!(
            out_m
                .body
                .local(l_host)
                .and_then(|d| d.kotlin.as_ref())
                .map(|k| k.null),
            Some(KNull::NotNull),
            "local without origin reads host's TypeTable where v is not NotNull"
        );
    });
}

#[test]
fn kcall_and_knew_args_insert_not_null_when_proven_at_cross_method_use_site() {
    with_plan("collections", |program, plan, planned, sigs| {
        let s = program.symbols();
        // `CollectionsKt.useAll` invokes `Person.<init>(this, "Ann", 30, "Oslo")` with a
        // proven `NotNull` string constant at slot 1.
        let use_all = mid(
            program,
            "Lfx/kotlin/collections/CollectionsKt;->useAll()Ljava/lang/String;",
        );
        let person_ctor = mid(
            program,
            "Lfx/kotlin/collections/Person;-><init>(Ljava/lang/String;ILjava/lang/String;)V",
        );
        let f_use_all = infer_facts(program, &sigs, &planned, use_all);
        let ir = f_use_all.ir.as_ref().unwrap();
        let types = f_use_all.types.as_ref().unwrap();

        let ctor_at = ir
            .insts
            .iter()
            .enumerate()
            .find_map(|(ii, inst)| {
                if let dexrs_ir::Op::Invoke {
                    target: InvokeTarget::Method(m),
                    ..
                } = inst.op
                {
                    if m == person_ctor {
                        let v = ir.uses_of(inst).nth(1)?;
                        let site = dexrs_types::UseSite {
                            at: dexrs_types::UseAt::Inst(dexrs_ir::InstId(ii as u32)),
                            slot: 1,
                        };
                        if types.nullability_at(site, v) == Nullability::NotNull {
                            return Some(inst.at);
                        }
                    }
                }
                None
            })
            .expect("expected Person.<init> invoke with NotNull slot 1 in CollectionsKt.useAll");

        // Place the `KNew` / `KCall` inside a DIFFERENT host method (`main`) with cross-method
        // `Provenance { method: use_all, at: ctor_at }`.
        let host = mid(program, "Lfx/kotlin/collections/CollectionsKt;->main()V");
        let host_cls = s.method(host).class;
        let host_cid = program.class_id(host_cls).unwrap();
        let str_ty = class_ty(program, "Ljava/lang/String;");
        let person_ty = class_ty(program, "Lfx/kotlin/collections/Person;");

        let mut body = Body::default();
        let mut p_arg = LocalDecl::var(str_ty.clone());
        p_arg.kotlin = Some(KLocal {
            ty: KType::nullable(str_ty.clone()),
            null: KNull::Nullable,
            explicit_type: true,
        });
        let l_arg = body.add_local(p_arg).unwrap();
        let l_u = body.add_local(LocalDecl::var(person_ty.clone())).unwrap();
        body.stmts.push(Stmt::Declare {
            local: l_arg,
            init: None,
        });
        // Positive: KNew with cross-method `prov` whose slot 1 is proven NotNull -> gets `!!`.
        body.stmts.push(Stmt::Declare {
            local: l_u,
            init: Some(Expr::new(
                ExprKind::KNew(Box::new(KNew {
                    outer: None,
                    ty: person_ty.clone(),
                    ctor: person_ctor,
                    args: vec![
                        KArg {
                            param: 0,
                            name: None,
                            value: Expr::synth(
                                ExprKind::Cast {
                                    ty: str_ty.clone(),
                                    e: Box::new(Expr::synth(
                                        ExprKind::Local(l_arg),
                                        str_ty.clone(),
                                    )),
                                },
                                str_ty.clone(),
                            ),
                        },
                        KArg {
                            param: 1,
                            name: None,
                            value: Expr::lit(Literal::Int(30), JType::INT),
                        },
                        KArg {
                            param: 2,
                            name: None,
                            value: Expr::lit(Literal::string("Oslo"), str_ty.clone()),
                        },
                    ],
                    default: None,
                })),
                person_ty.clone(),
                Some(Provenance {
                    method: use_all,
                    at: ctor_at,
                }),
            )),
        });
        // Negative: KNew with no provenance (unproven nullable arg) -> must NOT get `!!`.
        let l_u2 = body.add_local(LocalDecl::var(person_ty.clone())).unwrap();
        body.stmts.push(Stmt::Declare {
            local: l_u2,
            init: Some(Expr::synth(
                ExprKind::KNew(Box::new(KNew {
                    outer: None,
                    ty: person_ty.clone(),
                    ctor: person_ctor,
                    args: vec![
                        KArg {
                            param: 0,
                            name: None,
                            value: Expr::synth(
                                ExprKind::Cast {
                                    ty: str_ty.clone(),
                                    e: Box::new(Expr::synth(
                                        ExprKind::Local(l_arg),
                                        str_ty.clone(),
                                    )),
                                },
                                str_ty.clone(),
                            ),
                        },
                        KArg {
                            param: 1,
                            name: None,
                            value: Expr::lit(Literal::Int(30), JType::INT),
                        },
                        KArg {
                            param: 2,
                            name: None,
                            value: Expr::lit(Literal::string("Oslo"), str_ty.clone()),
                        },
                    ],
                    default: None,
                })),
                person_ty.clone(),
            )),
        });
        // Positive: KCall with cross-method `prov` matching exact UseSite slot -> gets `!!`.
        let l_call = body.add_local(LocalDecl::var(JType::VOID)).unwrap();
        body.stmts.push(Stmt::Declare {
            local: l_call,
            init: Some(Expr::new(
                ExprKind::KCall(Box::new(KCall {
                    recv: Some(Expr::synth(ExprKind::Local(l_u), person_ty)),
                    target: person_ctor,
                    kind: InvokeKind::Direct,
                    args: vec![
                        KArg {
                            param: 0,
                            name: None,
                            value: Expr::synth(
                                ExprKind::Cast {
                                    ty: str_ty.clone(),
                                    e: Box::new(Expr::synth(
                                        ExprKind::Local(l_arg),
                                        str_ty.clone(),
                                    )),
                                },
                                str_ty.clone(),
                            ),
                        },
                        KArg {
                            param: 1,
                            name: None,
                            value: Expr::lit(Literal::Int(30), JType::INT),
                        },
                        KArg {
                            param: 2,
                            name: None,
                            value: Expr::lit(Literal::string("Oslo"), str_ty),
                        },
                    ],
                    suspend: false,
                    composable: false,
                    default: None,
                })),
                JType::VOID,
                Some(Provenance {
                    method: use_all,
                    at: ctor_at,
                }),
            )),
        });

        let mut m = MethodAst::new(host, MethodKind::Static, AccessFlags::PUBLIC, JType::VOID);
        m.body = body;
        let mut cls = ClassAst::new(host_cid, host_cls, AccessFlags::PUBLIC);
        cls.members.push(MemberAst::Method(m));
        let mut unit = UnitAst::new(host_cid, vec![cls]);

        let mut mfacts = vec![f_use_all];
        MethodFacts::sort(&mut mfacts);
        let lift = |m| plan_util::lift_method(program, m);
        let facts = UnitFacts {
            program,
            plan: &plan,
            sigs: &sigs,
            methods: &mfacts,
            lift_other: &lift,
            unit: plan.unit_of(host_cid).unwrap(),
        };
        let mut fuel = Fuel::new(1_000_000);
        let _ = run_legalise_with(&mut unit, &facts, legalise(), &mut fuel);

        let (_, out_m) = unit.method(host).unwrap();
        let has_not_null = match &out_m.body.stmts[1] {
            Stmt::Declare {
                init:
                    Some(Expr {
                        kind: ExprKind::KNew(kn),
                        ..
                    }),
                ..
            } => matches!(kn.args[0].value.kind, ExprKind::NotNull(_)),
            other => panic!("unexpected stmt: {other:#?}"),
        };
        assert!(
            has_not_null,
            "KNew argument proven NotNull at cross-method UseSite slot 1 must receive `!!`"
        );
        let neg_has_not_null = match &out_m.body.stmts[2] {
            Stmt::Declare {
                init:
                    Some(Expr {
                        kind: ExprKind::KNew(kn),
                        ..
                    }),
                ..
            } => matches!(kn.args[0].value.kind, ExprKind::NotNull(_)),
            other => panic!("unexpected stmt 2: {other:#?}"),
        };
        assert!(
            !neg_has_not_null,
            "unproven nullable KNew argument must NOT receive `!!`"
        );
        let kcall_has_not_null = match &out_m.body.stmts[3] {
            Stmt::Declare {
                init:
                    Some(Expr {
                        kind: ExprKind::KCall(kc),
                        ..
                    }),
                ..
            } => matches!(kc.args[0].value.kind, ExprKind::NotNull(_)),
            other => panic!("unexpected stmt 3: {other:#?}"),
        };
        assert!(
            kcall_has_not_null,
            "KCall argument proven NotNull at cross-method UseSite slot 1 must receive `!!`"
        );
    });
}

// ---------------------------------------------------------------------------
// Fix 3a: `delegation` — `ObservableProperty<Int>` generic override alignment
// ---------------------------------------------------------------------------

#[test]
fn observable_property_int_overrides_align_params_and_boolean_return() {
    with_plan("delegation", |program, plan, _planned, sigs| {
        let s = program.symbols();
        let obs_cls_ty = s
            .lookup_type("Lfx/kotlin/delegation/Config$special$$inlined$observable$1;")
            .expect("observable anonymous class");
        let obs_cid = program.class_id(obs_cls_ty).unwrap();
        let after_m = mid(
            program,
            "Lfx/kotlin/delegation/Config$special$$inlined$observable$1;->afterChange(Lkotlin/reflect/KProperty;Ljava/lang/Object;Ljava/lang/Object;)V",
        );
        let vet_cls_ty = s
            .lookup_type("Lfx/kotlin/delegation/Config$special$$inlined$vetoable$1;")
            .expect("vetoable anonymous class");
        let vet_cid = program.class_id(vet_cls_ty).unwrap();
        let before_m = mid(
            program,
            "Lfx/kotlin/delegation/Config$special$$inlined$vetoable$1;->beforeChange(Lkotlin/reflect/KProperty;Ljava/lang/Object;Ljava/lang/Object;)Z",
        );
        let check_param = mid(
            program,
            "Lkotlin/jvm/internal/Intrinsics;->checkNotNullParameter(Ljava/lang/Object;Ljava/lang/String;)V",
        );
        let int_value_m = mid(program, "Ljava/lang/Number;->intValue()I");
        let obs_super = s
            .lookup_type("Lkotlin/properties/ObservableProperty;")
            .unwrap();
        let kprop_ty = class_ty(program, "Lkotlin/reflect/KProperty;");
        let obj_ty = class_ty(program, "Ljava/lang/Object;");
        let num_ty = class_ty(program, "Ljava/lang/Number;");
        let str_ty = class_ty(program, "Ljava/lang/String;");
        let int_box_ty = class_ty(program, "Ljava/lang/Integer;");

        let build_override_class =
            |cid, cls_ty, m_id, ret: JType, with_param_check: bool, with_unbox: bool| {
                let mut m = MethodAst::new(m_id, MethodKind::Instance, AccessFlags::PROTECTED, ret);
                let p0 = m
                    .body
                    .add_local(LocalDecl::param(kprop_ty.clone()))
                    .unwrap();
                let p1 = m.body.add_local(LocalDecl::param(obj_ty.clone())).unwrap();
                let p2 = m.body.add_local(LocalDecl::param(obj_ty.clone())).unwrap();
                m.params = vec![
                    JParam {
                        local: p0,
                        annotations: Vec::new(),
                    },
                    JParam {
                        local: p1,
                        annotations: Vec::new(),
                    },
                    JParam {
                        local: p2,
                        annotations: Vec::new(),
                    },
                ];
                if with_param_check {
                    m.body.stmts.push(Stmt::Expr(Expr::synth(
                        ExprKind::Call {
                            recv: None,
                            target: InvokeTarget::Method(check_param),
                            kind: InvokeKind::Static,
                            type_args: Vec::new(),
                            args: vec![
                                Expr::synth(ExprKind::Local(p0), kprop_ty.clone()),
                                Expr::lit(Literal::string("property"), str_ty.clone()),
                            ],
                        },
                        JType::VOID,
                    )));
                }
                if with_unbox {
                    for p in [p2, p1] {
                        m.body.stmts.push(Stmt::Expr(Expr::synth(
                            ExprKind::Call {
                                recv: Some(Box::new(Expr::synth(
                                    ExprKind::Cast {
                                        ty: num_ty.clone(),
                                        e: Box::new(Expr::synth(
                                            ExprKind::Local(p),
                                            obj_ty.clone(),
                                        )),
                                    },
                                    num_ty.clone(),
                                ))),
                                target: InvokeTarget::Method(int_value_m),
                                kind: InvokeKind::Virtual,
                                type_args: Vec::new(),
                                args: Vec::new(),
                            },
                            JType::INT,
                        )));
                    }
                }
                if m.ret == JType::BOOLEAN {
                    m.body.stmts.push(Stmt::Return(Some(Expr::lit(
                        Literal::Bool(true),
                        JType::BOOLEAN,
                    ))));
                }
                let mut cls = ClassAst::new(cid, cls_ty, AccessFlags::PUBLIC);
                cls.superclass = Some(JType::Class {
                    ty: obs_super,
                    args: vec![JTypeArg::Type(int_box_ty.clone())],
                    outer: None,
                });
                cls.members.push(MemberAst::Method(m));
                cls
            };

        // Positive: `afterChange` and `beforeChange` with `checkNotNullParameter(property, ...)`
        // and entry `((Number) p).intValue()` unboxes synthesize `(KProperty<*>, Int, Int)`.
        let cls_obs = build_override_class(obs_cid, obs_cls_ty, after_m, JType::VOID, true, true);
        let cls_vet =
            build_override_class(vet_cid, vet_cls_ty, before_m, JType::BOOLEAN, true, true);
        let mut unit = UnitAst::new(obs_cid, vec![cls_obs, cls_vet]);
        let lift = |m| plan_util::lift_method(program, m);
        let facts = UnitFacts {
            program,
            plan: &plan,
            sigs: &sigs,
            methods: &[],
            lift_other: &lift,
            unit: plan.unit_of(obs_cid).unwrap(),
        };
        let mut fuel = Fuel::new(1_000_000);
        let _ = run_legalise_with(&mut unit, &facts, legalise(), &mut fuel);

        let (_, m_after) = unit.method(after_m).unwrap();
        let kf_after = m_after
            .kotlin
            .as_deref()
            .expect("afterChange must receive synthesized KotlinFunDecl");
        assert_eq!(kf_after.params.len(), 3);
        assert!(!kf_after.params[0].ty.nullable, "property: KProperty<*>");
        assert_eq!(kf_after.params[1].ty.ty, JType::Prim(Prim::Int));
        assert_eq!(kf_after.params[2].ty.ty, JType::Prim(Prim::Int));
        assert!(kf_after.ret.ty.is_void());

        let (_, m_before) = unit.method(before_m).unwrap();
        let kf_before = m_before
            .kotlin
            .as_deref()
            .expect("beforeChange must receive synthesized KotlinFunDecl");
        assert_eq!(kf_before.params[1].ty.ty, JType::Prim(Prim::Int));
        assert_eq!(kf_before.params[2].ty.ty, JType::Prim(Prim::Int));
        assert_eq!(kf_before.ret.ty, JType::Prim(Prim::Boolean));

        // Negative 1: without `checkNotNullParameter` or first-eval deref on non-null `property`,
        // `align_generic_super_overrides` must NOT synthesize a non-null `KotlinFunDecl`.
        let cls_neg = build_override_class(obs_cid, obs_cls_ty, after_m, JType::VOID, false, true);
        let mut unit_neg = UnitAst::new(obs_cid, vec![cls_neg]);
        let mut fuel = Fuel::new(1_000_000);
        let _ = run_legalise_with(&mut unit_neg, &facts, legalise(), &mut fuel);
        let (_, m_neg) = unit_neg.method(after_m).unwrap();
        assert!(
            m_neg.kotlin.is_none(),
            "must not synthesize non-null KProperty<*> parameter without check or first-eval deref"
        );

        // Negative 2: when `oldValue`/`newValue` have JVM type `Object` (not primitive) and are
        // NOT unboxed/dereferenced on entry, must NOT synthesize non-null `Int` parameters.
        let cls_neg2 = build_override_class(obs_cid, obs_cls_ty, after_m, JType::VOID, true, false);
        let mut unit_neg2 = UnitAst::new(obs_cid, vec![cls_neg2]);
        let mut fuel = Fuel::new(1_000_000);
        let _ = run_legalise_with(&mut unit_neg2, &facts, legalise(), &mut fuel);
        let (_, m_neg2) = unit_neg2.method(after_m).unwrap();
        assert!(
            m_neg2.kotlin.is_none(),
            "must not synthesize non-null Int parameter from Object JVM slot without entry unbox/deref"
        );
    });
}

// ---------------------------------------------------------------------------
// Fix 3b: `coroutinesx` — `Stmt::LocalClass` capture-aware overwrite splitting
// ---------------------------------------------------------------------------

#[test]
fn overwrite_split_skips_only_actually_captured_local_classes() {
    with_plan("collections", |program, plan, _planned, sigs| {
        let s = program.symbols();
        let host = mid(
            program,
            "Lfx/kotlin/collections/CollectionsKt;->factories()I",
        );
        let host_cls = s.method(host).class;
        let host_cid = program.class_id(host_cls).unwrap();
        let person_cls = s.lookup_type("Lfx/kotlin/collections/Person;").unwrap();
        let person_cid = program.class_id(person_cls).unwrap();
        let str_ty = class_ty(program, "Ljava/lang/String;");
        let list_ty = class_ty(program, "Ljava/util/List;");
        let empty_list_m = mid(
            program,
            "Lkotlin/collections/CollectionsKt;->emptyList()Ljava/util/List;",
        );

        let run_case = |capture_x: bool| -> usize {
            let mut body = Body::default();
            let lx = body.add_local(LocalDecl::var(str_ty.clone())).unwrap();
            let ly = body.add_local(LocalDecl::var(str_ty.clone())).unwrap();
            body.stmts.push(Stmt::Declare {
                local: ly,
                init: Some(Expr::lit(Literal::string("y"), str_ty.clone())),
            });
            body.stmts.push(Stmt::Declare {
                local: lx,
                init: Some(Expr::lit(Literal::string("x"), str_ty.clone())),
            });
            body.stmts.push(Stmt::LocalClass(person_cid));
            // Overwrite `lx` with an incompatible type (`List` into `String` var).
            body.stmts.push(Stmt::Expr(Expr::synth(
                ExprKind::Assign {
                    target: Box::new(Expr::synth(ExprKind::Local(lx), str_ty.clone())),
                    op: None,
                    value: Box::new(Expr::synth(
                        ExprKind::Call {
                            recv: None,
                            target: InvokeTarget::Method(empty_list_m),
                            kind: InvokeKind::Static,
                            type_args: Vec::new(),
                            args: Vec::new(),
                        },
                        list_ty.clone(),
                    )),
                },
                list_ty.clone(),
            )));
            body.stmts
                .push(Stmt::Return(Some(Expr::lit(Literal::Int(0), JType::INT))));

            let mut host_m =
                MethodAst::new(host, MethodKind::Static, AccessFlags::PUBLIC, JType::INT);
            host_m.body = body;
            let mut cls = ClassAst::new(host_cid, host_cls, AccessFlags::PUBLIC);
            cls.members.push(MemberAst::Method(host_m));

            // Local class `person_cid`: captures `lx` iff `capture_x`, otherwise captures `ly`.
            let mut lc = ClassAst::new(person_cid, person_cls, AccessFlags::PUBLIC);
            let dummy_m_id = mid(
                program,
                "Lfx/kotlin/collections/Person;->getName()Ljava/lang/String;",
            );
            let mut lc_m = MethodAst::new(
                dummy_m_id,
                MethodKind::Instance,
                AccessFlags::PUBLIC,
                str_ty.clone(),
            );
            let mut cap = LocalDecl::var(str_ty.clone());
            cap.role = LocalRole::Captured(if capture_x { lx } else { ly });
            let _ = lc_m.body.add_local(cap);
            lc.members.push(MemberAst::Method(lc_m));

            let mut unit = UnitAst::new(host_cid, vec![cls, lc]);
            let lift = |m| plan_util::lift_method(program, m);
            let facts = UnitFacts {
                program,
                plan: &plan,
                sigs: &sigs,
                methods: &[],
                lift_other: &lift,
                unit: plan.unit_of(host_cid).unwrap(),
            };
            let mut fuel = Fuel::new(1_000_000);
            let _ = run_legalise_with(&mut unit, &facts, legalise(), &mut fuel);
            let (_, out_m) = unit.method(host).unwrap();
            out_m
                .body
                .stmts
                .iter()
                .filter(|st| matches!(st, Stmt::Declare { .. }))
                .count()
        };

        assert_eq!(
            run_case(false),
            3,
            "uncaptured local overwrite across Stmt::LocalClass must be split into a fresh Declare"
        );
        assert_eq!(
            run_case(true),
            2,
            "local captured via LocalRole::Captured by Stmt::LocalClass must NOT be split"
        );
    });
}

// ---------------------------------------------------------------------------
// Fix 3c: `collections` — `collectionSizeOrDefault`, `windowed$default`, `emptyList()`
// ---------------------------------------------------------------------------

#[test]
fn collections_rewrites_empty_list_and_windowed_default() {
    with_plan("collections", |program, plan, _planned, sigs| {
        let s = program.symbols();
        let host = mid(
            program,
            "Lfx/kotlin/collections/CollectionsKt;->factories()I",
        );
        let host_cls = s.method(host).class;
        let host_cid = program.class_id(host_cls).unwrap();
        let list_ty = class_ty(program, "Ljava/util/List;");
        let range_ty = class_ty(program, "Lkotlin/ranges/IntRange;");
        let empty_list_m = mid(
            program,
            "Lkotlin/collections/CollectionsKt;->emptyList()Ljava/util/List;",
        );
        let windowed_def_m = mid(
            program,
            "Lkotlin/collections/CollectionsKt;->windowed$default(Ljava/lang/Iterable;IIZILjava/lang/Object;)Ljava/util/List;",
        );

        let mut body = Body::default();
        let l_untyped = body.add_local(LocalDecl::var(list_ty.clone())).unwrap();
        let mut d_explicit = LocalDecl::var(list_ty.clone());
        d_explicit.kotlin = Some(KLocal {
            ty: KType::not_null(list_ty.clone()),
            null: KNull::NotNull,
            explicit_type: true,
        });
        let l_explicit = body.add_local(d_explicit).unwrap();
        let l_range = body.add_local(LocalDecl::var(range_ty.clone())).unwrap();
        let l_win = body.add_local(LocalDecl::var(list_ty.clone())).unwrap();

        let make_empty = || {
            Expr::synth(
                ExprKind::Call {
                    recv: None,
                    target: InvokeTarget::Method(empty_list_m),
                    kind: InvokeKind::Static,
                    type_args: Vec::new(),
                    args: Vec::new(),
                },
                list_ty.clone(),
            )
        };
        body.stmts.push(Stmt::Declare {
            local: l_untyped,
            init: Some(make_empty()),
        });
        body.stmts.push(Stmt::Declare {
            local: l_explicit,
            init: Some(make_empty()),
        });
        body.stmts.push(Stmt::Declare {
            local: l_range,
            init: None,
        });
        body.stmts.push(Stmt::Declare {
            local: l_win,
            init: Some(Expr::synth(
                ExprKind::Call {
                    recv: None,
                    target: InvokeTarget::Method(windowed_def_m),
                    kind: InvokeKind::Static,
                    type_args: Vec::new(),
                    args: vec![
                        Expr::synth(ExprKind::Local(l_range), range_ty),
                        Expr::lit(Literal::Int(2), JType::INT),
                        Expr::lit(Literal::Int(1), JType::INT),
                        Expr::lit(Literal::Bool(false), JType::BOOLEAN),
                        Expr::lit(Literal::Int(4), JType::INT),
                        Expr::lit(Literal::Null, JType::Null),
                    ],
                },
                list_ty,
            )),
        });
        body.stmts
            .push(Stmt::Return(Some(Expr::lit(Literal::Int(0), JType::INT))));

        let mut m = MethodAst::new(host, MethodKind::Static, AccessFlags::PUBLIC, JType::INT);
        m.body = body;
        m.kotlin = Some(Box::new(dexrs_ast::KotlinFunDecl {
            name: "factories".into(),
            modifiers: KModifiers {
                visibility: KVisibility::Public,
                modality: Modality::Final,
                flags: KFlags::NONE,
                jvm: Vec::new(),
            },
            type_params: Vec::new(),
            receiver: None,
            receiver_local: None,
            params: Vec::new(),
            ret: KType::not_null(JType::INT),
        }));
        let mut cls = ClassAst::new(host_cid, host_cls, AccessFlags::PUBLIC);
        cls.members.push(MemberAst::Method(m));
        let mut unit = UnitAst::new(host_cid, vec![cls]);
        let lift = |m| plan_util::lift_method(program, m);
        let facts = UnitFacts {
            program,
            plan: &plan,
            sigs: &sigs,
            methods: &[],
            lift_other: &lift,
            unit: plan.unit_of(host_cid).unwrap(),
        };
        let mut fuel = Fuel::new(1_000_000);
        let _ = run_legalise_with(&mut unit, &facts, legalise(), &mut fuel);

        let (_, out_m) = unit.method(host).unwrap();
        // 1. Untyped `var l = emptyList()` gets explicit `<Any>`.
        let untyped_ta = match &out_m.body.stmts[0] {
            Stmt::Declare {
                init:
                    Some(Expr {
                        kind: ExprKind::Call { type_args, .. },
                        ..
                    }),
                ..
            } => type_args.len(),
            other => panic!("unexpected stmt 0: {other:#?}"),
        };
        assert_eq!(untyped_ta, 1, "untyped emptyList() must get <Any> type arg");

        // 2. Explicitly typed `val l: List<...> = emptyList()` stays untouched.
        let explicit_ta = match &out_m.body.stmts[1] {
            Stmt::Declare {
                init:
                    Some(Expr {
                        kind: ExprKind::Call { type_args, .. },
                        ..
                    }),
                ..
            } => type_args.len(),
            other => panic!("unexpected stmt 1: {other:#?}"),
        };
        assert_eq!(
            explicit_ta, 0,
            "explicitly typed local must not force <Any> on emptyList()"
        );

        // 3. `windowed$default(r, 2, 1, false, 4, null)` rewrites to `r.windowed(2, 1)`.
        match &out_m.body.stmts[3] {
            Stmt::Declare {
                init:
                    Some(Expr {
                        kind: ExprKind::SynthCall { name, args, .. },
                        ..
                    }),
                ..
            } => {
                assert_eq!(name.as_ref(), "windowed");
                assert_eq!(args.len(), 2);
            }
            other => panic!("expected SynthCall windowed(2, 1), got: {other:#?}"),
        }
    });
}

// ---------------------------------------------------------------------------
// Blind-review regressions:
// 1. `kotlin/Result` and nullable-underlying `@JvmInline value class` suspend returns
// 2. `TypeParameter` flexible `T!` suspend return (`Null::Platform`) & raw `Call` stays `Object`
// 3. `local_captured_in_stmts` / `CLASS_CAPTURED_LOCALS` fails closed when absent or truncated
// ---------------------------------------------------------------------------

struct CraftedMethod {
    name: String,
    ret: String,
    params: Vec<String>,
    access: u32,
}

struct CraftedClass {
    desc: String,
    methods: Vec<CraftedMethod>,
    meta_k: i32,
    meta_d1: Vec<Vec<u16>>,
    meta_d2: Vec<String>,
}

fn build_crafted_dex(classes: &[CraftedClass]) -> Vec<u8> {
    use dexrs_format::bytes::encode_uleb128;
    use dexrs_format::header::adler32;
    use dexrs_format::mutf8;
    use std::collections::BTreeSet;

    let mut strings: BTreeSet<Vec<u8>> = BTreeSet::new();
    let mut types: BTreeSet<String> = BTreeSet::new();
    let mut protos: BTreeSet<(String, Vec<String>)> = BTreeSet::new();
    let mut methods: BTreeSet<(String, String, String, Vec<String>)> = BTreeSet::new();

    let add_s = |s: &str, set: &mut BTreeSet<Vec<u8>>| {
        set.insert(mutf8::encode(s));
    };
    let add_u16 = |units: &[u16], set: &mut BTreeSet<Vec<u8>>| {
        let mut out = Vec::with_capacity(units.len() * 2);
        for &u in units {
            if u != 0 && u <= 0x7F {
                out.push(u as u8);
            } else if u <= 0x7FF {
                out.push(0xC0 | ((u >> 6) as u8 & 0x1F));
                out.push(0x80 | (u as u8 & 0x3F));
            } else {
                out.push(0xE0 | ((u >> 12) as u8 & 0x0F));
                out.push(0x80 | ((u >> 6) as u8 & 0x3F));
                out.push(0x80 | (u as u8 & 0x3F));
            }
        }
        set.insert(out);
    };

    types.insert("Ljava/lang/Object;".to_owned());
    types.insert("Ljava/lang/String;".to_owned());
    types.insert("Lkotlin/Metadata;".to_owned());
    types.insert("Lkotlin/coroutines/Continuation;".to_owned());
    types.insert("I".to_owned());
    for k in ["k", "mv", "d1", "d2"] {
        add_s(k, &mut strings);
    }

    for c in classes {
        types.insert(c.desc.clone());
        for m in &c.methods {
            add_s(&m.name, &mut strings);
            types.insert(m.ret.clone());
            for p in &m.params {
                types.insert(p.clone());
            }
            protos.insert((m.ret.clone(), m.params.clone()));
            methods.insert((
                c.desc.clone(),
                m.name.clone(),
                m.ret.clone(),
                m.params.clone(),
            ));
        }
        for d1 in &c.meta_d1 {
            add_u16(d1, &mut strings);
        }
        for d2 in &c.meta_d2 {
            add_s(d2, &mut strings);
        }
    }
    for t in &types {
        add_s(t, &mut strings);
    }
    let shorty = |ret: &str, ps: &[String]| -> String {
        let ch = |d: &str| match d.as_bytes().first().copied() {
            Some(b'L' | b'[') => 'L',
            Some(b) => b as char,
            None => 'V',
        };
        let mut s = String::new();
        s.push(ch(ret));
        for p in ps {
            s.push(ch(p));
        }
        s
    };
    for (r, ps) in &protos {
        add_s(&shorty(r, ps), &mut strings);
    }

    let str_list: Vec<Vec<u8>> = strings.into_iter().collect();
    let str_idx_b =
        |b: &[u8]| -> u32 { str_list.binary_search_by(|a| a.as_slice().cmp(b)).unwrap() as u32 };
    let str_idx = |s: &str| str_idx_b(&mutf8::encode(s));
    let str_idx_u16 = |units: &[u16]| -> u32 {
        let mut out = Vec::with_capacity(units.len() * 2);
        for &u in units {
            if u != 0 && u <= 0x7F {
                out.push(u as u8);
            } else if u <= 0x7FF {
                out.push(0xC0 | ((u >> 6) as u8 & 0x1F));
                out.push(0x80 | (u as u8 & 0x3F));
            } else {
                out.push(0xE0 | ((u >> 12) as u8 & 0x0F));
                out.push(0x80 | ((u >> 6) as u8 & 0x3F));
                out.push(0x80 | (u as u8 & 0x3F));
            }
        }
        str_idx_b(&out)
    };

    let mut type_list: Vec<String> = types.into_iter().collect();
    type_list.sort_by_key(|t| str_idx(t));
    let type_idx = |t: &str| -> u32 {
        type_list
            .binary_search_by_key(&str_idx(t), |x| str_idx(x))
            .unwrap() as u32
    };

    let mut proto_list: Vec<(String, Vec<String>)> = protos.into_iter().collect();
    proto_list.sort_by_key(|(r, ps)| {
        (
            type_idx(r),
            ps.iter().map(|p| type_idx(p)).collect::<Vec<_>>(),
        )
    });
    let proto_idx = |r: &str, ps: &[String]| -> u32 {
        let key = (
            type_idx(r),
            ps.iter().map(|p| type_idx(p)).collect::<Vec<_>>(),
        );
        proto_list
            .binary_search_by_key(&key, |(rr, pp)| {
                (
                    type_idx(rr),
                    pp.iter().map(|p| type_idx(p)).collect::<Vec<_>>(),
                )
            })
            .unwrap() as u32
    };

    let mut method_list: Vec<(String, String, String, Vec<String>)> = methods.into_iter().collect();
    method_list.sort_by_key(|(c, n, r, ps)| (type_idx(c), str_idx(n), proto_idx(r, ps)));
    let method_idx = |c: &str, n: &str, r: &str, ps: &[String]| -> u32 {
        let key = (type_idx(c), str_idx(n), proto_idx(r, ps));
        method_list
            .binary_search_by_key(&key, |(cc, nn, rr, pp)| {
                (type_idx(cc), str_idx(nn), proto_idx(rr, pp))
            })
            .unwrap() as u32
    };

    let string_ids_off = 0x70usize;
    let type_ids_off = string_ids_off + 4 * str_list.len();
    let proto_ids_off = type_ids_off + 4 * type_list.len();
    let method_ids_off = proto_ids_off + 12 * proto_list.len();
    let class_defs_off = method_ids_off + 8 * method_list.len();
    let data_base = class_defs_off + 32 * classes.len();

    let mut data = Vec::new();
    let align4 = |buf: &mut Vec<u8>| {
        while buf.len() % 4 != 0 {
            buf.push(0);
        }
    };
    let push_enc_str = |buf: &mut Vec<u8>, idx: u32| {
        let bytes = idx.to_le_bytes();
        let n = 4 - bytes.iter().rev().take_while(|&&b| b == 0).count().min(3);
        buf.push(0x17 | (((n as u8) - 1) << 5));
        buf.extend(&bytes[..n]);
    };
    let push_enc_int = |buf: &mut Vec<u8>, v: i32| {
        buf.push(0x04 | (3 << 5));
        buf.extend(v.to_le_bytes());
    };

    // 1. String data.
    let mut string_offs = Vec::with_capacity(str_list.len());
    for sb in &str_list {
        string_offs.push((data_base + data.len()) as u32);
        encode_uleb128(mutf8::utf16_len(sb).unwrap_or(sb.len()) as u32, &mut data);
        data.extend_from_slice(sb);
        data.push(0);
    }

    // 2. Proto param type lists.
    let mut proto_param_offs = Vec::with_capacity(proto_list.len());
    for (_, ps) in &proto_list {
        if ps.is_empty() {
            proto_param_offs.push(0u32);
        } else {
            align4(&mut data);
            proto_param_offs.push((data_base + data.len()) as u32);
            data.extend((ps.len() as u32).to_le_bytes());
            for p in ps {
                data.extend((type_idx(p) as u16).to_le_bytes());
            }
        }
    }

    // 3. Class data & annotations.
    let mut class_data_offs = Vec::with_capacity(classes.len());
    let mut class_ann_offs = Vec::with_capacity(classes.len());
    for c in classes {
        // Minimal method bodies (`const/4 v0, 0; return-object v0` or `return-void`).
        let mut dm: Vec<(u32, u32, u32)> = Vec::new();
        for m in &c.methods {
            align4(&mut data);
            let code_off = (data_base + data.len()) as u32;
            let ins_regs = (m.params.len() as u16) + u16::from((m.access & 0x0008) == 0);
            let regs = ins_regs.max(1);
            let insns: Vec<u16> = if m.ret == "V" {
                vec![0x000e] // return-void
            } else if m.ret == "I" {
                vec![0x0012, 0x000f] // const/4 v0, 0; return v0
            } else {
                vec![0x0012, 0x0011] // const/4 v0, 0; return-object v0
            };
            data.extend(regs.to_le_bytes());
            data.extend(ins_regs.to_le_bytes());
            data.extend(0u16.to_le_bytes()); // outs
            data.extend(0u16.to_le_bytes()); // tries
            data.extend(0u32.to_le_bytes()); // debug
            data.extend((insns.len() as u32).to_le_bytes());
            for u in insns {
                data.extend(u.to_le_bytes());
            }
            dm.push((
                method_idx(&c.desc, &m.name, &m.ret, &m.params),
                m.access,
                code_off,
            ));
        }
        dm.sort_by_key(|&(idx, _, _)| idx);

        let cd_off = if dm.is_empty() {
            0
        } else {
            let off = (data_base + data.len()) as u32;
            encode_uleb128(0, &mut data); // static_fields
            encode_uleb128(0, &mut data); // instance_fields
            encode_uleb128(dm.len() as u32, &mut data); // direct_methods
            encode_uleb128(0, &mut data); // virtual_methods
            let mut prev = 0u32;
            for (idx, acc, code) in dm {
                encode_uleb128(idx - prev, &mut data);
                encode_uleb128(acc, &mut data);
                encode_uleb128(code, &mut data);
                prev = idx;
            }
            off
        };
        class_data_offs.push(cd_off);

        // Annotation item for `Lkotlin/Metadata;`.
        let ann_item = (data_base + data.len()) as u32;
        data.push(1); // VISIBILITY_RUNTIME
        encode_uleb128(type_idx("Lkotlin/Metadata;"), &mut data);
        encode_uleb128(4, &mut data); // k, mv, d1, d2
        // k
        encode_uleb128(str_idx("k"), &mut data);
        push_enc_int(&mut data, c.meta_k);
        // mv = [2, 1, 0]
        encode_uleb128(str_idx("mv"), &mut data);
        data.push(0x1c);
        encode_uleb128(3, &mut data);
        push_enc_int(&mut data, 2);
        push_enc_int(&mut data, 1);
        push_enc_int(&mut data, 0);
        // d1
        encode_uleb128(str_idx("d1"), &mut data);
        data.push(0x1c);
        encode_uleb128(c.meta_d1.len() as u32, &mut data);
        for u in &c.meta_d1 {
            push_enc_str(&mut data, str_idx_u16(u));
        }
        // d2
        encode_uleb128(str_idx("d2"), &mut data);
        data.push(0x1c);
        encode_uleb128(c.meta_d2.len() as u32, &mut data);
        for s in &c.meta_d2 {
            push_enc_str(&mut data, str_idx(s));
        }

        align4(&mut data);
        let ann_set = (data_base + data.len()) as u32;
        data.extend(1u32.to_le_bytes());
        data.extend(ann_item.to_le_bytes());
        let ann_dir = (data_base + data.len()) as u32;
        data.extend(ann_set.to_le_bytes());
        data.extend([0u8; 12]);
        class_ann_offs.push(ann_dir);
    }

    align4(&mut data);
    let map_off = (data_base + data.len()) as u32;
    let map: [(u16, usize, usize); 7] = [
        (0x0000, 1, 0),
        (0x0001, str_list.len(), string_ids_off),
        (0x0002, type_list.len(), type_ids_off),
        (0x0003, proto_list.len(), proto_ids_off),
        (0x0005, method_list.len(), method_ids_off),
        (0x0006, classes.len(), class_defs_off),
        (0x1000, 1, map_off as usize),
    ];
    data.extend((map.len() as u32).to_le_bytes());
    for (k, cnt, at) in map {
        data.extend(k.to_le_bytes());
        data.extend([0u8; 2]);
        data.extend((cnt as u32).to_le_bytes());
        data.extend((at as u32).to_le_bytes());
    }

    let mut out = vec![0u8; data_base];
    let put_u32 = |buf: &mut [u8], at: usize, v: u32| {
        buf[at..at + 4].copy_from_slice(&v.to_le_bytes());
    };
    let put_u16 = |buf: &mut [u8], at: usize, v: u16| {
        buf[at..at + 2].copy_from_slice(&v.to_le_bytes());
    };
    out[..8].copy_from_slice(b"dex\n035\0");
    put_u32(&mut out, 32, (data_base + data.len()) as u32);
    put_u32(&mut out, 36, 0x70);
    put_u32(&mut out, 40, 0x1234_5678);
    put_u32(&mut out, 52, map_off);
    put_u32(&mut out, 56, str_list.len() as u32);
    put_u32(&mut out, 60, string_ids_off as u32);
    put_u32(&mut out, 64, type_list.len() as u32);
    put_u32(&mut out, 68, type_ids_off as u32);
    put_u32(&mut out, 72, proto_list.len() as u32);
    put_u32(&mut out, 76, proto_ids_off as u32);
    put_u32(&mut out, 88, method_list.len() as u32);
    put_u32(&mut out, 92, method_ids_off as u32);
    put_u32(&mut out, 96, classes.len() as u32);
    put_u32(&mut out, 100, class_defs_off as u32);
    put_u32(&mut out, 104, data.len() as u32);
    put_u32(&mut out, 108, data_base as u32);

    for (i, &off) in string_offs.iter().enumerate() {
        put_u32(&mut out, string_ids_off + 4 * i, off);
    }
    for (i, t) in type_list.iter().enumerate() {
        put_u32(&mut out, type_ids_off + 4 * i, str_idx(t));
    }
    for (i, ((r, ps), &poff)) in proto_list.iter().zip(&proto_param_offs).enumerate() {
        let at = proto_ids_off + 12 * i;
        put_u32(&mut out, at, str_idx(&shorty(r, ps)));
        put_u32(&mut out, at + 4, type_idx(r));
        put_u32(&mut out, at + 8, poff);
    }
    for (i, (c, n, r, ps)) in method_list.iter().enumerate() {
        let at = method_ids_off + 8 * i;
        put_u16(&mut out, at, type_idx(c) as u16);
        put_u16(&mut out, at + 2, proto_idx(r, ps) as u16);
        put_u32(&mut out, at + 4, str_idx(n));
    }
    let obj_idx = type_idx("Ljava/lang/Object;");
    for (i, ((c, &cd_off), &ann_off)) in classes
        .iter()
        .zip(&class_data_offs)
        .zip(&class_ann_offs)
        .enumerate()
    {
        let at = class_defs_off + 32 * i;
        put_u32(&mut out, at, type_idx(&c.desc));
        put_u32(&mut out, at + 4, 0x0011); // public final
        put_u32(&mut out, at + 8, obj_idx);
        put_u32(&mut out, at + 16, u32::MAX);
        put_u32(&mut out, at + 20, ann_off);
        put_u32(&mut out, at + 24, cd_off);
    }

    out.extend(data);
    let checksum = adler32(&out[12..]);
    put_u32(&mut out, 8, checksum);
    out
}

#[test]
fn suspend_result_and_nullable_value_class_returns_are_not_not_null() {
    use common::dexbuild::Pb;
    use dexrs_format::Dex;
    use dexrs_kotlin::schema::{
        PbClass, PbFunction, PbJvmMethodSignature, PbPackage, PbStringTableRecord,
        PbStringTableTypes, PbType,
    };
    use dexrs_model::Role;

    let d2_st = |n: usize| {
        Pb::default().msg(
            PbStringTableTypes::RECORD,
            &Pb::default().int(PbStringTableRecord::RANGE, n as i32),
        )
    };

    // 1. `@JvmInline value class NullableWrap(val s: String?)`
    let nul_wrap_d2 = vec![
        "pkg/NullableWrap".to_owned(),
        "s".to_owned(),
        "kotlin/String".to_owned(),
    ];
    let nul_str_pb = Pb::default()
        .int(PbType::NULLABLE, 1)
        .int(PbType::CLASS_NAME, 2);
    let nul_wrap_cls_pb = Pb::default()
        .int(PbClass::FLAGS, 6 | (1 << 13)) // public final value class
        .int(PbClass::FQ_NAME, 0)
        .int(PbClass::INLINE_CLASS_UNDERLYING_PROPERTY_NAME, 1)
        .msg(PbClass::INLINE_CLASS_UNDERLYING_TYPE, &nul_str_pb);

    // 2. `@JvmInline value class OuterWrap(val inner: NullableWrap)` (nested value class!)
    let outer_wrap_d2 = vec![
        "pkg/OuterWrap".to_owned(),
        "inner".to_owned(),
        "pkg/NullableWrap".to_owned(),
    ];
    let inner_ty_pb = Pb::default().int(PbType::CLASS_NAME, 2);
    let outer_wrap_cls_pb = Pb::default()
        .int(PbClass::FLAGS, 6 | (1 << 13))
        .int(PbClass::FQ_NAME, 0)
        .int(PbClass::INLINE_CLASS_UNDERLYING_PROPERTY_NAME, 1)
        .msg(PbClass::INLINE_CLASS_UNDERLYING_TYPE, &inner_ty_pb);

    // 3. `@JvmInline value class NonNullWrap(val s: String)`
    let nn_wrap_d2 = vec![
        "pkg/NonNullWrap".to_owned(),
        "s".to_owned(),
        "kotlin/String".to_owned(),
    ];
    let nn_str_pb = Pb::default().int(PbType::CLASS_NAME, 2);
    let nn_wrap_cls_pb = Pb::default()
        .int(PbClass::FLAGS, 6 | (1 << 13))
        .int(PbClass::FQ_NAME, 0)
        .int(PbClass::INLINE_CLASS_UNDERLYING_PROPERTY_NAME, 1)
        .msg(PbClass::INLINE_CLASS_UNDERLYING_TYPE, &nn_str_pb);

    // 4. File facade `pkg/FacadeKt` with four `suspend fun`s returning:
    //    - `kotlin/Result`
    //    - `pkg/NullableWrap`
    //    - `pkg/OuterWrap` (wraps `NullableWrap` -> `String?`)
    //    - `pkg/NonNullWrap` (wraps non-null `String`)
    let facade_d2 = vec![
        "retResult".to_owned(),                                            // 0
        "kotlin/Result".to_owned(),                                        // 1
        "retNulWrap".to_owned(),                                           // 2
        "pkg/NullableWrap".to_owned(),                                     // 3
        "retOuterWrap".to_owned(),                                         // 4
        "pkg/OuterWrap".to_owned(),                                        // 5
        "retNnWrap".to_owned(),                                            // 6
        "pkg/NonNullWrap".to_owned(),                                      // 7
        "(Lkotlin/coroutines/Continuation;)Ljava/lang/Object;".to_owned(), // 8
    ];
    let mk_fn_pb = |name_idx: i32, ret_cls_idx: i32| {
        let ret_ty = Pb::default().int(PbType::CLASS_NAME, ret_cls_idx);
        let sig = Pb::default()
            .int(PbJvmMethodSignature::NAME_FIELD, name_idx)
            .int(PbJvmMethodSignature::DESC, 8);
        Pb::default()
            .int(PbFunction::FLAGS, 6 | (1 << 13)) // public final suspend
            .int(PbFunction::NAME_FIELD, name_idx)
            .msg(PbFunction::RETURN_TYPE, &ret_ty)
            .msg(PbFunction::METHOD_SIGNATURE, &sig)
    };
    let pkg_pb = Pb::default()
        .msg(PbPackage::FUNCTION, &mk_fn_pb(0, 1))
        .msg(PbPackage::FUNCTION, &mk_fn_pb(2, 3))
        .msg(PbPackage::FUNCTION, &mk_fn_pb(4, 5))
        .msg(PbPackage::FUNCTION, &mk_fn_pb(6, 7));

    let cont_p = vec!["Lkotlin/coroutines/Continuation;".to_owned()];
    let bytes = build_crafted_dex(&[
        CraftedClass {
            desc: "Lpkg/NullableWrap;".to_owned(),
            methods: Vec::new(),
            meta_k: 1,
            meta_d1: vec![d2_st(nul_wrap_d2.len()).jvm_d1(&nul_wrap_cls_pb)],
            meta_d2: nul_wrap_d2,
        },
        CraftedClass {
            desc: "Lpkg/OuterWrap;".to_owned(),
            methods: Vec::new(),
            meta_k: 1,
            meta_d1: vec![d2_st(outer_wrap_d2.len()).jvm_d1(&outer_wrap_cls_pb)],
            meta_d2: outer_wrap_d2,
        },
        CraftedClass {
            desc: "Lpkg/NonNullWrap;".to_owned(),
            methods: Vec::new(),
            meta_k: 1,
            meta_d1: vec![d2_st(nn_wrap_d2.len()).jvm_d1(&nn_wrap_cls_pb)],
            meta_d2: nn_wrap_d2,
        },
        CraftedClass {
            desc: "Lpkg/FacadeKt;".to_owned(),
            methods: vec![
                CraftedMethod {
                    name: "retResult".to_owned(),
                    ret: "Ljava/lang/Object;".to_owned(),
                    params: cont_p.clone(),
                    access: 0x0009,
                },
                CraftedMethod {
                    name: "retNulWrap".to_owned(),
                    ret: "Ljava/lang/Object;".to_owned(),
                    params: cont_p.clone(),
                    access: 0x0009,
                },
                CraftedMethod {
                    name: "retOuterWrap".to_owned(),
                    ret: "Ljava/lang/Object;".to_owned(),
                    params: cont_p.clone(),
                    access: 0x0009,
                },
                CraftedMethod {
                    name: "retNnWrap".to_owned(),
                    ret: "Ljava/lang/Object;".to_owned(),
                    params: cont_p,
                    access: 0x0009,
                },
            ],
            meta_k: 2,
            meta_d1: vec![d2_st(facade_d2.len()).jvm_d1(&pkg_pb)],
            meta_d2: facade_d2,
        },
    ]);

    let dex = Dex::open(&bytes).expect("open crafted dex");
    let mut program = Program::new();
    program
        .add_dex("crafted.dex", dex, Role::Primary)
        .expect("add dex");
    program.finish().expect("finish program");
    let opts = KotlinOptions {
        compose_plain: false,
        libraries: Vec::new(),
        budgets: KotlinBudgets::DEFAULT,
        ..KotlinOptions::default()
    };
    let mut fuel = Fuel::new(opts.budgets.plan);
    let lift = |m| plan_util::lift_method(&program, m);
    let kp = plan(&program, &opts, &lift, &mut fuel);
    for c in program.classes() {
        assert!(
            kp.metadata(c.id).is_some(),
            "class {} metadata error: {:?}",
            program.symbols().type_desc(c.ty),
            kp.metadata_error(c.id)
        );
    }

    for (name, expected_null) in [
        ("retResult", Nullability::Unknown),
        ("retNulWrap", Nullability::Unknown),
        ("retOuterWrap", Nullability::Unknown),
        ("retNnWrap", Nullability::NotNull),
    ] {
        let desc =
            format!("Lpkg/FacadeKt;->{name}(Lkotlin/coroutines/Continuation;)Ljava/lang/Object;");
        let m = mid(&program, &desc);
        let kd = kp
            .kotlin_decl(&program, m)
            .unwrap_or_else(|| panic!("expected KotlinDecl for {desc}"));
        assert_eq!(kd.ret.ty, None, "{name}: suspend return keeps ty=None");
        assert_eq!(
            kd.ret.nullability, expected_null,
            "{name}: unexpected suspend return nullability"
        );
    }
}

#[test]
fn suspend_flexible_type_param_returns_platform_and_raw_call_stays_object() {
    use common::dexbuild::Pb;
    use dexrs_format::Dex;
    use dexrs_kotlin::schema::{
        PbFunction, PbJvmMethodSignature, PbPackage, PbStringTableRecord, PbStringTableTypes,
        PbType, PbTypeParameter,
    };
    use dexrs_model::Role;

    // Facade `pkg/FlexKt` declaring:
    // - `suspend fun <T> flexT(): T!` (flexible TypeParameter)
    // - `suspend fun <T> nullT(): T?` (nullable TypeParameter)
    // - `suspend fun getInt(): Int` (primitive suspend return)
    // - `fun host(): String` / `fun hostInt(): Int`
    let d2 = vec![
        "flexT".to_owned(),                                                // 0
        "T".to_owned(),                                                    // 1
        "kotlin.jvm.PlatformType".to_owned(),                              // 2
        "nullT".to_owned(),                                                // 3
        "getInt".to_owned(),                                               // 4
        "kotlin/Int".to_owned(),                                           // 5
        "(Lkotlin/coroutines/Continuation;)Ljava/lang/Object;".to_owned(), // 6
        "hostStr".to_owned(),                                              // 7
        "kotlin/String".to_owned(),                                        // 8
        "()Ljava/lang/String;".to_owned(),                                 // 9
    ];
    let tp_pb = Pb::default()
        .int(PbTypeParameter::ID, 0)
        .int(PbTypeParameter::NAME_FIELD, 1);

    // `T!`: TypeParameter(0) with `flexible_upper_bound = T?` and `flexible_type_capabilities_id = 2`.
    let tp_upper_pb = Pb::default()
        .int(PbType::NULLABLE, 1)
        .int(PbType::TYPE_PARAMETER, 0);
    let flex_tp_pb = Pb::default()
        .int(PbType::TYPE_PARAMETER, 0)
        .int(PbType::FLEXIBLE_TYPE_CAPABILITIES_ID, 2)
        .msg(PbType::FLEXIBLE_UPPER_BOUND, &tp_upper_pb);
    let flex_fn_pb = Pb::default()
        .int(PbFunction::FLAGS, 6 | (1 << 13))
        .int(PbFunction::NAME_FIELD, 0)
        .msg(PbFunction::TYPE_PARAMETER, &tp_pb)
        .msg(PbFunction::RETURN_TYPE, &flex_tp_pb)
        .msg(
            PbFunction::METHOD_SIGNATURE,
            &Pb::default()
                .int(PbJvmMethodSignature::NAME_FIELD, 0)
                .int(PbJvmMethodSignature::DESC, 6),
        );

    let null_tp_pb = Pb::default()
        .int(PbType::NULLABLE, 1)
        .int(PbType::TYPE_PARAMETER, 0);
    let null_fn_pb = Pb::default()
        .int(PbFunction::FLAGS, 6 | (1 << 13))
        .int(PbFunction::NAME_FIELD, 3)
        .msg(PbFunction::TYPE_PARAMETER, &tp_pb)
        .msg(PbFunction::RETURN_TYPE, &null_tp_pb)
        .msg(
            PbFunction::METHOD_SIGNATURE,
            &Pb::default()
                .int(PbJvmMethodSignature::NAME_FIELD, 3)
                .int(PbJvmMethodSignature::DESC, 6),
        );

    let int_ty_pb = Pb::default().int(PbType::CLASS_NAME, 5);
    let int_fn_pb = Pb::default()
        .int(PbFunction::FLAGS, 6 | (1 << 13))
        .int(PbFunction::NAME_FIELD, 4)
        .msg(PbFunction::RETURN_TYPE, &int_ty_pb)
        .msg(
            PbFunction::METHOD_SIGNATURE,
            &Pb::default()
                .int(PbJvmMethodSignature::NAME_FIELD, 4)
                .int(PbJvmMethodSignature::DESC, 6),
        );

    let str_ty_pb = Pb::default().int(PbType::CLASS_NAME, 8);
    let host_str_fn_pb = Pb::default()
        .int(PbFunction::FLAGS, 6)
        .int(PbFunction::NAME_FIELD, 7)
        .msg(PbFunction::RETURN_TYPE, &str_ty_pb)
        .msg(
            PbFunction::METHOD_SIGNATURE,
            &Pb::default()
                .int(PbJvmMethodSignature::NAME_FIELD, 7)
                .int(PbJvmMethodSignature::DESC, 9),
        );

    let pkg_pb = Pb::default()
        .msg(PbPackage::FUNCTION, &flex_fn_pb)
        .msg(PbPackage::FUNCTION, &null_fn_pb)
        .msg(PbPackage::FUNCTION, &int_fn_pb)
        .msg(PbPackage::FUNCTION, &host_str_fn_pb);

    let cont_p = vec!["Lkotlin/coroutines/Continuation;".to_owned()];
    let bytes = build_crafted_dex(&[CraftedClass {
        desc: "Lpkg/FlexKt;".to_owned(),
        methods: vec![
            CraftedMethod {
                name: "flexT".to_owned(),
                ret: "Ljava/lang/Object;".to_owned(),
                params: cont_p.clone(),
                access: 0x0009,
            },
            CraftedMethod {
                name: "nullT".to_owned(),
                ret: "Ljava/lang/Object;".to_owned(),
                params: cont_p.clone(),
                access: 0x0009,
            },
            CraftedMethod {
                name: "getInt".to_owned(),
                ret: "Ljava/lang/Object;".to_owned(),
                params: cont_p,
                access: 0x0009,
            },
            CraftedMethod {
                name: "hostStr".to_owned(),
                ret: "Ljava/lang/String;".to_owned(),
                params: Vec::new(),
                access: 0x0009,
            },
            CraftedMethod {
                name: "hostInt".to_owned(),
                ret: "I".to_owned(),
                params: Vec::new(),
                access: 0x0009,
            },
        ],
        meta_k: 2,
        meta_d1: vec![
            Pb::default()
                .msg(
                    PbStringTableTypes::RECORD,
                    &Pb::default().int(PbStringTableRecord::RANGE, d2.len() as i32),
                )
                .jvm_d1(&pkg_pb),
        ],
        meta_d2: d2,
    }]);

    let dex = Dex::open(&bytes).expect("open crafted dex");
    let mut program = Program::new();
    program
        .add_dex("crafted.dex", dex, Role::Primary)
        .expect("add dex");
    program.finish().expect("finish program");
    let opts = KotlinOptions {
        compose_plain: false,
        libraries: Vec::new(),
        budgets: KotlinBudgets::DEFAULT,
        ..KotlinOptions::default()
    };
    let mut fuel = Fuel::new(opts.budgets.plan);
    let lift = |m| plan_util::lift_method(&program, m);
    let kp = plan(&program, &opts, &lift, &mut fuel);
    for c in program.classes() {
        assert!(
            kp.metadata(c.id).is_some(),
            "class {} metadata error: {:?}",
            program.symbols().type_desc(c.ty),
            kp.metadata_error(c.id)
        );
    }
    let base = plan_util::build_units(&program);
    let ku = languages(&kp, &program, base.units(), None, &lift, &mut fuel);
    let mut b = UnitSignatures::builder(&program);
    for c in program.classes() {
        b.add_class(c.ty);
    }
    let s = program.symbols();
    for m in s.method_ids() {
        b.add_method(m);
    }
    b.kotlin_methods(&|m| kp.kotlin_decl(&program, m));
    let sigs = b.finish();
    let planned = Arc::new(KotlinPlanned {
        program: kp,
        units: ku,
    });
    let plan_obj = base.with_kotlin(Arc::clone(&planned) as Arc<dyn KotlinPlan>);

    let flex_m = mid(
        &program,
        "Lpkg/FlexKt;->flexT(Lkotlin/coroutines/Continuation;)Ljava/lang/Object;",
    );
    let null_m = mid(
        &program,
        "Lpkg/FlexKt;->nullT(Lkotlin/coroutines/Continuation;)Ljava/lang/Object;",
    );
    let get_int_m = mid(
        &program,
        "Lpkg/FlexKt;->getInt(Lkotlin/coroutines/Continuation;)Ljava/lang/Object;",
    );
    let host_str = mid(&program, "Lpkg/FlexKt;->hostStr()Ljava/lang/String;");
    let host_int = mid(&program, "Lpkg/FlexKt;->hostInt()I");
    let host_cls = s.method(host_str).class;
    let host_cid = program.class_id(host_cls).unwrap();
    let str_ty = class_ty(&program, "Ljava/lang/String;");
    let obj_ty = class_ty(&program, "Ljava/lang/Object;");

    let facts = UnitFacts {
        program: &program,
        plan: &plan_obj,
        sigs: &sigs,
        methods: &[],
        lift_other: &lift,
        unit: plan_obj.unit_of(host_cid).unwrap(),
    };
    let str_scope = Scope::new(&facts, host_cls)
        .with_method(host_str, true)
        .with_return(&str_ty);

    // 1. Flexible `TypeParameter` `T!` suspend return gets `Null::Platform` -> fits non-null `String`!
    let mut flex_body = Body::default();
    flex_body.stmts.push(Stmt::Return(Some(Expr::synth(
        ExprKind::KCall(Box::new(KCall {
            recv: None,
            target: flex_m,
            kind: InvokeKind::Static,
            args: Vec::new(),
            suspend: true,
            composable: false,
            default: None,
        })),
        str_ty.clone(),
    ))));
    let mut fuel = Fuel::new(100_000);
    assert!(
        check_kotlin_with_fuel(&flex_body, &str_scope, &mut fuel).is_ok(),
        "flexible TypeParameter `T!` suspend return must be typed Null::Platform and fit String"
    );

    // Control: `T?` (nullable TypeParameter, non-flexible) must be rejected in non-null `String`.
    let mut null_body = Body::default();
    null_body.stmts.push(Stmt::Return(Some(Expr::synth(
        ExprKind::KCall(Box::new(KCall {
            recv: None,
            target: null_m,
            kind: InvokeKind::Static,
            args: Vec::new(),
            suspend: true,
            composable: false,
            default: None,
        })),
        str_ty.clone(),
    ))));
    let mut fuel = Fuel::new(100_000);
    assert!(
        check_kotlin_with_fuel(&null_body, &str_scope, &mut fuel).is_err(),
        "nullable TypeParameter `T?` suspend return must be rejected in non-null String return"
    );

    // 2. Raw JVM `ExprKind::Call` to `suspend fun getInt(): Int` must stay `Object` (rejected in
    //    `Int` return slot), while `KCall { suspend: true }` unwraps to `Int` (accepted).
    let int_scope = Scope::new(&facts, host_cls)
        .with_method(host_int, true)
        .with_return(&JType::INT);
    let mut raw_call_body = Body::default();
    raw_call_body.stmts.push(Stmt::Return(Some(Expr::synth(
        ExprKind::Call {
            recv: None,
            target: InvokeTarget::Method(get_int_m),
            kind: InvokeKind::Static,
            type_args: Vec::new(),
            args: vec![Expr::lit(Literal::Null, JType::Null)],
        },
        obj_ty.clone(),
    ))));
    let mut fuel = Fuel::new(100_000);
    assert!(
        check_kotlin_with_fuel(&raw_call_body, &int_scope, &mut fuel).is_err(),
        "raw JVM Call to suspend fun(): Int must remain Object, not unboxed Int"
    );

    let mut kcall_body = Body::default();
    kcall_body.stmts.push(Stmt::Return(Some(Expr::synth(
        ExprKind::KCall(Box::new(KCall {
            recv: None,
            target: get_int_m,
            kind: InvokeKind::Static,
            args: Vec::new(),
            suspend: true,
            composable: false,
            default: None,
        })),
        obj_ty,
    ))));
    let mut fuel = Fuel::new(100_000);
    assert!(
        check_kotlin_with_fuel(&kcall_body, &int_scope, &mut fuel).is_ok(),
        "suspend KCall to suspend fun(): Int must unwrap to Int"
    );
}

#[test]
fn local_class_capture_fails_closed_when_absent_from_unit() {
    with_plan("collections", |program, plan, _planned, sigs| {
        let s = program.symbols();
        let host = mid(
            program,
            "Lfx/kotlin/collections/CollectionsKt;->factories()I",
        );
        let host_cls = s.method(host).class;
        let host_cid = program.class_id(host_cls).unwrap();
        let person_cls = s.lookup_type("Lfx/kotlin/collections/Person;").unwrap();
        let person_cid = program.class_id(person_cls).unwrap();
        let str_ty = class_ty(program, "Ljava/lang/String;");
        let list_ty = class_ty(program, "Ljava/util/List;");
        let empty_list_m = mid(
            program,
            "Lkotlin/collections/CollectionsKt;->emptyList()Ljava/util/List;",
        );

        let mut body = Body::default();
        let lx = body.add_local(LocalDecl::var(str_ty.clone())).unwrap();
        body.stmts.push(Stmt::Declare {
            local: lx,
            init: Some(Expr::lit(Literal::string("x"), str_ty.clone())),
        });
        // Reference `person_cid`, which is intentionally NOT in `unit.classes`.
        body.stmts.push(Stmt::LocalClass(person_cid));
        body.stmts.push(Stmt::Expr(Expr::synth(
            ExprKind::Assign {
                target: Box::new(Expr::synth(ExprKind::Local(lx), str_ty)),
                op: None,
                value: Box::new(Expr::synth(
                    ExprKind::Call {
                        recv: None,
                        target: InvokeTarget::Method(empty_list_m),
                        kind: InvokeKind::Static,
                        type_args: Vec::new(),
                        args: Vec::new(),
                    },
                    list_ty.clone(),
                )),
            },
            list_ty,
        )));
        body.stmts
            .push(Stmt::Return(Some(Expr::lit(Literal::Int(0), JType::INT))));

        let mut host_m = MethodAst::new(host, MethodKind::Static, AccessFlags::PUBLIC, JType::INT);
        host_m.body = body;
        let mut cls = ClassAst::new(host_cid, host_cls, AccessFlags::PUBLIC);
        cls.members.push(MemberAst::Method(host_m));
        // Only `cls` is in `unit`; `person_cid` is absent from `CLASS_CAPTURED_LOCALS`.
        let mut unit = UnitAst::new(host_cid, vec![cls]);
        let lift = |m| plan_util::lift_method(program, m);
        let facts = UnitFacts {
            program,
            plan: &plan,
            sigs: &sigs,
            methods: &[],
            lift_other: &lift,
            unit: plan.unit_of(host_cid).unwrap(),
        };
        let mut fuel = Fuel::new(1_000_000);
        let _ = run_legalise_with(&mut unit, &facts, legalise(), &mut fuel);
        let (_, out_m) = unit.method(host).unwrap();
        let decl_count = out_m
            .body
            .stmts
            .iter()
            .filter(|st| matches!(st, Stmt::Declare { .. }))
            .count();
        assert_eq!(
            decl_count, 1,
            "absent ClassId in CLASS_CAPTURED_LOCALS must fail closed and refuse to split local"
        );
    });
}
