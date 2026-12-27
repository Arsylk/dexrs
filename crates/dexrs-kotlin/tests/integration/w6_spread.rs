//! Wave 6 Worker 4 (`w6-check-spread`) regression tests:
//!
//! 1. Fix 1 (`kcall_params_of` & `rewrite_deref_not_null_expr` `param_offset`):
//!    - Member-extension suspend `KCall` (`recv = dispatch receiver`, `KArg { param: 0 } = extension
//!      receiver`, `KArg { param: 1 } = value param`) keeps slot 0 as the extension receiver.
//!    - Static top-level extension `KCall` (non-suspend and `$default`) still drops slot 0.
//!    - Static top-level non-`$default` suspend extension `KCall` (`param: 1 = first value param`)
//!      indexes JVM parameter slots instead of shifting into `Continuation`.
//!    - Member-extension `KCall` `UseSite` nullability maps `param: 0` to IR slot `1` (not `2`).
//! 2. Fix 2 (`ExprKind::Spread` `*arr` in `checker.rs`, `overload.rs`, `legalise.rs`, `typing.rs`):
//!    - `checker.rs` accepts `*arr` on `vararg` `Call`, `New`, `KCall`, and `KNew`; rejects
//!      `*nullableArr`, `*null`, `*nonArray`, bare un-spread array, and bare `null`.
//!    - `overload.rs` resolves `f(*strArr)` to `f(vararg String)` over non-vararg rival `f(Any)`,
//!      and catches ambiguity between `f(vararg Any)` and `f(vararg String)`.
//!    - `legalise.rs` wraps non-null / proven-non-null vararg arrays (including `Arrays.copyOf`) in
//!      `ExprKind::Spread`, never wraps `null` literal, never emits unprovable `!!`, and never
//!      unsafely splices a 1-element array whose sole element is an array.
//! 3. Fix 3 (Suspend-body non-null `check-cast` & spill / field-deref nullability):
//!    - `ExprKind::Cast { ty, e: Local(l) }` in a non-null slot where `l` is proven `NotNull` in
//!      its `origin` method's `TypeTable` gets proven `!!` (even when `Cast.prov` is `None`);
//!      unproven `Cast` does NOT get unprovable `!!`.
//!    - `hoist_nullable_field_derefs` hoists JVM-nullable field receivers of `ExprKind::KCall`
//!      with impure arguments so Step 6 attaches `!!` at the exact dereference point.

#![forbid(unsafe_code)]
#![deny(clippy::print_stdout)]
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::too_many_lines,
    reason = "integration tests assert directly on constructed ASTs and typing results"
)]

use super::common;

use std::path::{Path, PathBuf};
use std::sync::Arc;

use dexrs_ast::{
    Body, ClassAst, Expr, ExprKind, FieldAst, JParam, JType, JTypeArg, KArg, KCall, KClassKind,
    KLocal, KNew, KNull, KType, KTypeArg, KotlinClassDecl, Literal, LocalDecl, LocalId, MemberAst,
    MethodAst, MethodKind, Provenance, Stmt, Tier, UnitAst,
};
use dexrs_container::Artifact;
use dexrs_idioms::{
    KotlinPlan, MethodFacts, Plan, PlanParts, Scope, UnitFacts, UnitId, run_legalise_with,
};
use dexrs_ir::{Fuel, InvokeTarget, MethodIr, Op};
use dexrs_kotlin::{
    KotlinBudgets, KotlinOptions, KotlinPlanned, KotlinTypeErrorKind, check_kotlin, languages,
    legalise, plan,
};
use dexrs_model::{AccessFlags, InvokeKind, MethodId, Program, Role, TypeId};
use dexrs_types::{DeclaredTypes, KotlinDecl, KotlinSlot, Nullability, UnitSignatures, infer};

use common::plan_util;

const J_CLS: &str = "Ltest/J;";

fn no_lift(_: MethodId) -> Option<MethodIr> {
    None
}

fn j_dex_path() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/data/check/j.dex")
}

fn with_j_program<R>(f: impl FnOnce(&Program<'_>) -> R) -> R {
    let artifact = Artifact::open(j_dex_path()).expect("open j.dex");
    let entries = artifact.dex_entries().expect("dex entries");
    let mut program = Program::new();
    for e in &entries {
        let dex = e.open().expect("open entry");
        program
            .add_dex(&e.to_string(), dex, Role::Primary)
            .expect("add dex");
    }
    program.finish().expect("finish");
    f(&program)
}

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

fn build_j_sigs(
    program: &Program<'_>,
    km: &dyn Fn(MethodId) -> Option<KotlinDecl>,
) -> (Plan, UnitSignatures) {
    let s = program.symbols();
    let mut b = UnitSignatures::builder(program);
    for c in program.classes() {
        b.add_class(c.ty);
    }
    for m in s.method_ids() {
        b.add_method(m);
    }
    for f in s.field_ids() {
        b.add_field(f);
    }
    b.kotlin_methods(km);
    let sigs = b.finish();
    let plan = Plan::new(program, PlanParts::default()).expect("plan");
    (plan, sigs)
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

fn not_null_slot() -> KotlinSlot {
    KotlinSlot {
        ty: None,
        nullability: Nullability::NotNull,
        flexible: false,
    }
}

// ---------------------------------------------------------------------------
// Fix 1: `kcall_params_of` member-extension receiver handling
// ---------------------------------------------------------------------------

#[test]
fn member_extension_kcall_keeps_extension_receiver_at_param_zero() {
    with_j_program(|program| {
        let j_ty = tid(program, J_CLS);
        let str_ty = tid(program, "Ljava/lang/String;");
        // Instance method `J.instPick(String)` modeled as a cross-unit member extension
        // `fun String.instPick()` on class `J`: `d.params = [this: J, ext: String]`,
        // `d.receiver = Some(String)`.
        let member_ext = mid(program, "Ltest/J;->instPick(Ljava/lang/String;)V");
        let static_ext = mid(program, "Ltest/J;->extTarget(Ljava/lang/String;I)V");

        let (plan, sigs) = build_j_sigs(program, &|m| {
            if m == member_ext || m == static_ext {
                Some(KotlinDecl {
                    params: vec![not_null_slot(), not_null_slot()],
                    ret: KotlinSlot::default(),
                    receiver: Some(not_null_slot()),
                    fields: vec![],
                })
            } else {
                None
            }
        });
        let facts = UnitFacts {
            program,
            plan: &plan,
            sigs: &sigs,
            unit: UnitId(0),
            methods: &[],
            lift_other: &no_lift,
        };
        let scope = Scope::new(&facts, j_ty).with_return(&JType::VOID);

        // 1. Member extension `KCall`: `kc.recv = dispatch (this: J)`, `param 0 = ext (String)`.
        let ok_member_ext = Body {
            locals: vec![],
            stmts: vec![Stmt::Expr(Expr::synth(
                ExprKind::KCall(Box::new(KCall {
                    recv: Some(Expr::synth(ExprKind::This, JType::class(j_ty))),
                    target: member_ext,
                    kind: InvokeKind::Virtual,
                    args: vec![KArg {
                        param: 0,
                        name: None,
                        value: Expr::lit(Literal::string("ext"), JType::class(str_ty)),
                    }],
                    suspend: true,
                    composable: false,
                    default: None,
                })),
                JType::VOID,
            ))],
        };
        assert_eq!(
            check_kotlin(&ok_member_ext, &scope),
            Ok(()),
            "member-extension suspend KCall must match KArg param 0 against extension receiver"
        );

        // 2. Wrong type at param 0 on member-extension `KCall` must be rejected as Argument 0.
        let bad_member_ext = Body {
            locals: vec![],
            stmts: vec![Stmt::Expr(Expr::synth(
                ExprKind::KCall(Box::new(KCall {
                    recv: Some(Expr::synth(ExprKind::This, JType::class(j_ty))),
                    target: member_ext,
                    kind: InvokeKind::Virtual,
                    args: vec![KArg {
                        param: 0,
                        name: None,
                        value: Expr::synth(ExprKind::This, JType::class(j_ty)),
                    }],
                    suspend: true,
                    composable: false,
                    default: None,
                })),
                JType::VOID,
            ))],
        };
        let err = check_kotlin(&bad_member_ext, &scope).unwrap_err();
        assert_eq!(err.kind, KotlinTypeErrorKind::Argument { index: 0 });

        // 3. Static top-level extension `KCall` (non-suspend) still drops slot 0 (`param 0 = Int`).
        let ok_static_ext = Body {
            locals: vec![],
            stmts: vec![Stmt::Expr(Expr::synth(
                ExprKind::KCall(Box::new(KCall {
                    recv: Some(Expr::lit(Literal::string("recv"), JType::class(str_ty))),
                    target: static_ext,
                    kind: InvokeKind::Static,
                    args: vec![KArg {
                        param: 0,
                        name: None,
                        value: Expr::lit(Literal::Int(42), JType::INT),
                    }],
                    suspend: false,
                    composable: false,
                    default: None,
                })),
                JType::VOID,
            ))],
        };
        assert_eq!(
            check_kotlin(&ok_static_ext, &scope),
            Ok(()),
            "static top-level non-suspend extension KCall must still drop receiver slot 0"
        );

        // 4. Static top-level non-$default suspend extension `KCall` (`build_suspend_kcall_parts`
        //    convention: `param 1` = first value parameter `Int`, NOT shifted past `Int`!).
        let ok_static_suspend_ext = Body {
            locals: vec![],
            stmts: vec![Stmt::Expr(Expr::synth(
                ExprKind::KCall(Box::new(KCall {
                    recv: Some(Expr::lit(Literal::string("recv"), JType::class(str_ty))),
                    target: static_ext,
                    kind: InvokeKind::Virtual,
                    args: vec![KArg {
                        param: 1,
                        name: None,
                        value: Expr::lit(Literal::Int(42), JType::INT),
                    }],
                    suspend: true,
                    composable: false,
                    default: None,
                })),
                JType::VOID,
            ))],
        };
        assert_eq!(
            check_kotlin(&ok_static_suspend_ext, &scope),
            Ok(()),
            "static suspend extension KCall with param=1 must check against JVM param 1 (Int)"
        );
    });
}

// ---------------------------------------------------------------------------
// Fix 2: `ExprKind::Spread` (`*arr`) in checker, overload, and legalise
// ---------------------------------------------------------------------------

#[test]
fn spread_checker_accepts_non_null_array_and_rejects_invalid_operands() {
    with_fixture_plan("functions", "", |program, plan, _planned, sigs| {
        let cls_ty = tid(program, "Lfx/kotlin/functions/FunctionsKt;");
        let sum_m = mid(program, "Lfx/kotlin/functions/FunctionsKt;->sum([II)I");
        let int_arr_ty = JType::INT.array_of();

        let facts = UnitFacts {
            program,
            plan: &plan,
            sigs: &sigs,
            unit: UnitId(0),
            methods: &[],
            lift_other: &no_lift,
        };
        let scope = Scope::new(&facts, cls_ty).with_return(&JType::VOID);

        let mk_local = |ty: JType, nullable: bool| {
            let mut d = LocalDecl::var(ty.clone());
            d.kotlin = Some(KLocal {
                ty: if nullable {
                    KType::nullable(ty)
                } else {
                    KType::not_null(ty)
                },
                null: if nullable {
                    KNull::Nullable
                } else {
                    KNull::NotNull
                },
                explicit_type: true,
            });
            d
        };

        // 1. Positive: `KCall` with `ExprKind::Spread(non_null_arr)` passes `check_kotlin`.
        let ok_spread = Body {
            locals: vec![mk_local(int_arr_ty.clone(), false)],
            stmts: vec![Stmt::Expr(Expr::synth(
                ExprKind::KCall(Box::new(KCall {
                    recv: None,
                    target: sum_m,
                    kind: InvokeKind::Static,
                    args: vec![KArg {
                        param: 0,
                        name: None,
                        value: Expr::synth(
                            ExprKind::Spread(Box::new(Expr::local(LocalId(0), int_arr_ty.clone()))),
                            int_arr_ty.clone(),
                        ),
                    }],
                    suspend: false,
                    composable: false,
                    default: None,
                })),
                JType::INT,
            ))],
        };
        assert_eq!(check_kotlin(&ok_spread, &scope), Ok(()));

        // 2. Negative: `ExprKind::Spread(nullable_arr)` rejected with `Nullability`.
        let null_arr_spread = Body {
            locals: vec![mk_local(int_arr_ty.clone(), true)],
            stmts: vec![Stmt::Expr(Expr::synth(
                ExprKind::KCall(Box::new(KCall {
                    recv: None,
                    target: sum_m,
                    kind: InvokeKind::Static,
                    args: vec![KArg {
                        param: 0,
                        name: None,
                        value: Expr::synth(
                            ExprKind::Spread(Box::new(Expr::local(LocalId(0), int_arr_ty.clone()))),
                            int_arr_ty.clone(),
                        ),
                    }],
                    suspend: false,
                    composable: false,
                    default: None,
                })),
                JType::INT,
            ))],
        };
        let err = check_kotlin(&null_arr_spread, &scope).unwrap_err();
        assert_eq!(err.kind, KotlinTypeErrorKind::Nullability);

        // 3. Negative: `*null` (`ExprKind::Spread(Literal::Null)`) rejected with `Nullability`.
        let spread_null = Body {
            locals: vec![],
            stmts: vec![Stmt::Expr(Expr::synth(
                ExprKind::KCall(Box::new(KCall {
                    recv: None,
                    target: sum_m,
                    kind: InvokeKind::Static,
                    args: vec![KArg {
                        param: 0,
                        name: None,
                        value: Expr::synth(
                            ExprKind::Spread(Box::new(Expr::lit(Literal::Null, JType::Null))),
                            int_arr_ty.clone(),
                        ),
                    }],
                    suspend: false,
                    composable: false,
                    default: None,
                })),
                JType::INT,
            ))],
        };
        let err = check_kotlin(&spread_null, &scope).unwrap_err();
        assert_eq!(err.kind, KotlinTypeErrorKind::Nullability);

        // 4. Negative: `*42` (non-array operand) rejected with `Operand`.
        let spread_int = Body {
            locals: vec![],
            stmts: vec![Stmt::Expr(Expr::synth(
                ExprKind::KCall(Box::new(KCall {
                    recv: None,
                    target: sum_m,
                    kind: InvokeKind::Static,
                    args: vec![KArg {
                        param: 0,
                        name: None,
                        value: Expr::synth(
                            ExprKind::Spread(Box::new(Expr::lit(Literal::Int(42), JType::INT))),
                            int_arr_ty.clone(),
                        ),
                    }],
                    suspend: false,
                    composable: false,
                    default: None,
                })),
                JType::INT,
            ))],
        };
        let err = check_kotlin(&spread_int, &scope).unwrap_err();
        assert_eq!(err.kind, KotlinTypeErrorKind::Operand);

        // 5. Negative: bare un-spread `IntArray` to `vararg` STILL rejected with `NoKotlinForm`.
        let bare_arr = Body {
            locals: vec![mk_local(int_arr_ty.clone(), false)],
            stmts: vec![Stmt::Expr(Expr::synth(
                ExprKind::KCall(Box::new(KCall {
                    recv: None,
                    target: sum_m,
                    kind: InvokeKind::Static,
                    args: vec![KArg {
                        param: 0,
                        name: None,
                        value: Expr::local(LocalId(0), int_arr_ty),
                    }],
                    suspend: false,
                    composable: false,
                    default: None,
                })),
                JType::INT,
            ))],
        };
        let err = check_kotlin(&bare_arr, &scope).unwrap_err();
        assert!(matches!(err.kind, KotlinTypeErrorKind::NoKotlinForm(_)));
    });
}

#[test]
fn legalise_wraps_non_null_vararg_array_in_spread_and_never_spreads_null_or_unproven() {
    with_fixture_plan("functions", "", |program, plan, _planned, sigs| {
        let cls_ty = tid(program, "Lfx/kotlin/functions/FunctionsKt;");
        let cls_cid = program.class_id(cls_ty).unwrap();
        let sum_m = mid(program, "Lfx/kotlin/functions/FunctionsKt;->sum([II)I");
        let use_vararg_m = mid(program, "Lfx/kotlin/functions/FunctionsKt;->useVararg([I)I");
        let copy_of_m = mid(program, "Ljava/util/Arrays;->copyOf([II)[I");
        let int_arr_ty = JType::INT.array_of();

        let mk_local = |ty: JType, nullable: bool| {
            let mut d = LocalDecl::var(ty.clone());
            d.kotlin = Some(KLocal {
                ty: if nullable {
                    KType::nullable(ty)
                } else {
                    KType::not_null(ty)
                },
                null: if nullable {
                    KNull::Nullable
                } else {
                    KNull::NotNull
                },
                explicit_type: true,
            });
            d
        };

        let mut body = Body::new();
        let l_nn = body.add_local(mk_local(int_arr_ty.clone(), false)).unwrap();
        let l_null = body.add_local(mk_local(int_arr_ty.clone(), true)).unwrap();

        // Stmt 0: `sum(Arrays.copyOf(l_nn, l_nn.size))` -> `sum(*Arrays.copyOf(l_nn, l_nn.size))`
        let copy_call = Expr::synth(
            ExprKind::Call {
                recv: None,
                target: InvokeTarget::Method(copy_of_m),
                kind: InvokeKind::Static,
                type_args: Vec::new(),
                args: vec![
                    Expr::local(l_nn, int_arr_ty.clone()),
                    Expr::synth(
                        ExprKind::ArrayLength(Box::new(Expr::local(l_nn, int_arr_ty.clone()))),
                        JType::INT,
                    ),
                ],
            },
            int_arr_ty.clone(),
        );
        body.stmts.push(Stmt::Expr(Expr::synth(
            ExprKind::KCall(Box::new(KCall {
                recv: None,
                target: sum_m,
                kind: InvokeKind::Static,
                args: vec![KArg {
                    param: 0,
                    name: None,
                    value: copy_call,
                }],
                suspend: false,
                composable: false,
                default: None,
            })),
            JType::INT,
        )));

        // Stmt 1: `sum(l_null)` (unproven nullable array) -> must NOT spread or add `!!`.
        body.stmts.push(Stmt::Expr(Expr::synth(
            ExprKind::KCall(Box::new(KCall {
                recv: None,
                target: sum_m,
                kind: InvokeKind::Static,
                args: vec![KArg {
                    param: 0,
                    name: None,
                    value: Expr::local(l_null, int_arr_ty.clone()),
                }],
                suspend: false,
                composable: false,
                default: None,
            })),
            JType::INT,
        )));

        // Stmt 2: `sum(null)` -> must NEVER wrap `null` in `Spread`.
        body.stmts.push(Stmt::Expr(Expr::synth(
            ExprKind::KCall(Box::new(KCall {
                recv: None,
                target: sum_m,
                kind: InvokeKind::Static,
                args: vec![KArg {
                    param: 0,
                    name: None,
                    value: Expr::lit(Literal::Null, JType::Null),
                }],
                suspend: false,
                composable: false,
                default: None,
            })),
            JType::INT,
        )));

        let mut m = MethodAst::new(
            use_vararg_m,
            MethodKind::Static,
            AccessFlags::PUBLIC,
            JType::VOID,
        );
        m.body = body;
        let mut cls = ClassAst::new(cls_cid, cls_ty, AccessFlags::PUBLIC);
        cls.members.push(MemberAst::Method(m));
        let mut unit = UnitAst::new(cls_cid, vec![cls]);

        let facts = UnitFacts {
            program,
            plan: &plan,
            sigs: &sigs,
            unit: UnitId(0),
            methods: &[],
            lift_other: &no_lift,
        };
        let mut fuel = Fuel::new(1_000_000);
        let _ = run_legalise_with(&mut unit, &facts, legalise(), &mut fuel);

        let (_, out_m) = unit.method(use_vararg_m).unwrap();

        // Stmt 0: wrapped in `Spread(Call(Arrays.copyOf(...)))` — `Arrays.copyOf` kept intact!
        match &out_m.body.stmts[0] {
            Stmt::Expr(Expr {
                kind: ExprKind::KCall(kc),
                ..
            }) => match &kc.args[0].value.kind {
                ExprKind::Spread(inner) => {
                    assert!(
                        matches!(
                            inner.kind,
                            ExprKind::Call {
                                target: InvokeTarget::Method(m),
                                ..
                            } if m == copy_of_m
                        ),
                        "Arrays.copyOf must remain intact inside ExprKind::Spread"
                    );
                }
                other => panic!("expected ExprKind::Spread around Arrays.copyOf, got {other:?}"),
            },
            other => panic!("unexpected stmt 0: {other:?}"),
        }

        // Stmt 1: unproven nullable array NOT wrapped in `Spread` and NOT given `!!`.
        match &out_m.body.stmts[1] {
            Stmt::Expr(Expr {
                kind: ExprKind::KCall(kc),
                ..
            }) => {
                assert!(
                    matches!(kc.args[0].value.kind, ExprKind::Local(_)),
                    "unproven nullable array must stay bare Local (no Spread, no unprovable !!), got {:?}",
                    kc.args[0].value.kind
                );
            }
            other => panic!("unexpected stmt 1: {other:?}"),
        }

        // Stmt 2: `null` literal NEVER wrapped in `Spread`.
        match &out_m.body.stmts[2] {
            Stmt::Expr(Expr {
                kind: ExprKind::KCall(kc),
                ..
            }) => {
                assert!(
                    matches!(kc.args[0].value.kind, ExprKind::Lit(Literal::Null)),
                    "null literal must never be wrapped in Spread, got {:?}",
                    kc.args[0].value.kind
                );
            }
            other => panic!("unexpected stmt 2: {other:?}"),
        }
    });
}

#[test]
fn single_element_array_of_arrays_is_spread_not_spliced_into_inner_array() {
    with_fixture_plan("collections", "", |program, plan, _planned, sigs| {
        let cls_ty = tid(program, "Lfx/kotlin/collections/CollectionsKt;");
        let cls_cid = program.class_id(cls_ty).unwrap();
        let host_m = mid(
            program,
            "Lfx/kotlin/collections/CollectionsKt;->factories()I",
        );
        let list_of_vararg = mid(
            program,
            "Lkotlin/collections/CollectionsKt;->listOf([Ljava/lang/Object;)Ljava/util/List;",
        );
        let obj_ty = program.object_type();
        let obj_arr_ty = JType::class(obj_ty).array_of();
        let int_arr_ty = JType::INT.array_of();

        let mut body = Body::new();
        let mut l_decl = LocalDecl::var(int_arr_ty.clone());
        l_decl.kotlin = Some(KLocal {
            ty: KType::not_null(int_arr_ty.clone()),
            null: KNull::NotNull,
            explicit_type: true,
        });
        let l_arr = body.add_local(l_decl).unwrap();

        // `listOf(arrayOf(intArr))` passes a 1-element `Object[]` whose sole element is `intArr`.
        // It must NOT be unwrapped to `listOf(intArr)` (and definitely not `listOf(*intArr)`!),
        // and instead spreads the outer `arrayOf(intArr)` as `listOf(*arrayOf(intArr))`.
        let outer_arr = Expr::synth(
            ExprKind::ArrayLit(vec![Expr::local(l_arr, int_arr_ty)]),
            obj_arr_ty,
        );
        body.stmts.push(Stmt::Expr(Expr::synth(
            ExprKind::Call {
                recv: None,
                target: InvokeTarget::Method(list_of_vararg),
                kind: InvokeKind::Static,
                type_args: Vec::new(),
                args: vec![outer_arr],
            },
            JType::class(tid(program, "Ljava/util/List;")),
        )));

        let mut m = MethodAst::new(host_m, MethodKind::Static, AccessFlags::PUBLIC, JType::VOID);
        m.body = body;
        let mut cls = ClassAst::new(cls_cid, cls_ty, AccessFlags::PUBLIC);
        cls.members.push(MemberAst::Method(m));
        let mut unit = UnitAst::new(cls_cid, vec![cls]);

        let facts = UnitFacts {
            program,
            plan: &plan,
            sigs: &sigs,
            unit: UnitId(0),
            methods: &[],
            lift_other: &no_lift,
        };
        let mut fuel = Fuel::new(1_000_000);
        let _ = run_legalise_with(&mut unit, &facts, legalise(), &mut fuel);

        let (_, out_m) = unit.method(host_m).unwrap();
        match &out_m.body.stmts[0] {
            Stmt::Expr(Expr {
                kind: ExprKind::Call { args, .. },
                ..
            }) => {
                assert_eq!(args.len(), 1);
                match &args[0].kind {
                    ExprKind::Spread(inner) => {
                        assert!(
                            matches!(inner.kind, ExprKind::ArrayLit(_)),
                            "outer 1-element array-of-arrays must remain ArrayLit inside Spread, got {:?}",
                            inner.kind
                        );
                    }
                    other => panic!("expected Spread(ArrayLit([intArr])), got {other:?}"),
                }
            }
            other => panic!("unexpected stmt: {other:?}"),
        }

        let scope = Scope::new(&facts, cls_ty)
            .with_unit(&unit)
            .with_return(&JType::VOID);
        assert_eq!(check_kotlin(&out_m.body, &scope), Ok(()));
    });
}

// ---------------------------------------------------------------------------
// Fix 3: Suspend-body non-null `check-cast` & JVM-nullable field `KCall` hoisting
// ---------------------------------------------------------------------------

#[test]
fn cast_of_origin_proven_non_null_local_gets_proven_not_null_in_non_null_slot() {
    with_fixture_plan("collections", "", |program, plan, planned, sigs| {
        let host_cls = tid(program, "Lfx/kotlin/collections/CollectionsKt;");
        let host_cid = program.class_id(host_cls).unwrap();
        let host_m = mid(
            program,
            "Lfx/kotlin/collections/CollectionsKt;->factories()I",
        );
        let origin_m = mid(
            program,
            "Lfx/kotlin/collections/CollectionsKt;->useAll()Ljava/lang/String;",
        );
        let person_ty = JType::class(tid(program, "Lfx/kotlin/collections/Person;"));
        let str_ty = JType::class(tid(program, "Ljava/lang/String;"));
        let person_ctor = mid(
            program,
            "Lfx/kotlin/collections/Person;-><init>(Ljava/lang/String;ILjava/lang/String;)V",
        );

        let f_origin = infer_facts(program, &sigs, &planned, origin_m);
        let ir = f_origin.ir.as_ref().unwrap();
        let types = f_origin.types.as_ref().unwrap();
        // Find an IR value in `origin_m` that `TypeTable` proves `NotNull` (e.g. a String const
        // or NewInstance).
        let proven_val = ir
            .insts
            .iter()
            .filter_map(|inst| inst.op.dst())
            .find(|&v| types.nullability(v) == Nullability::NotNull)
            .expect("origin_m must have at least one NotNull IR value");

        let mut body = Body::new();
        // Proven non-null local from `origin_m`, printed as nullable `Any?` (no `KLocal`).
        let mut d_proven = LocalDecl::var(JType::class(program.object_type()));
        d_proven.origin = Some(origin_m);
        d_proven.values = vec![proven_val];
        d_proven.kotlin = Some(KLocal {
            ty: KType::nullable(JType::class(program.object_type())),
            null: KNull::Nullable,
            explicit_type: true,
        });
        let l_proven = body.add_local(d_proven).unwrap();

        // Unproven nullable local (no values).
        let mut d_unproven = LocalDecl::var(JType::class(program.object_type()));
        d_unproven.kotlin = Some(KLocal {
            ty: KType::nullable(JType::class(program.object_type())),
            null: KNull::Nullable,
            explicit_type: true,
        });
        let l_unproven = body.add_local(d_unproven).unwrap();

        // Stmt 0: `KNew(Person, [Cast(String, l_proven), 1, "x"])` with NO `Cast.prov` and NO
        // `KNew.prov` — `expr_proven_non_null` recurses into `Cast`'s inner `Local(l_proven)`
        // and proves it `NotNull` via `d_proven.origin`'s `TypeTable`!
        body.stmts.push(Stmt::Expr(Expr::synth(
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
                                e: Box::new(Expr::local(
                                    l_proven,
                                    JType::class(program.object_type()),
                                )),
                            },
                            str_ty.clone(),
                        ),
                    },
                    KArg {
                        param: 1,
                        name: None,
                        value: Expr::lit(Literal::Int(1), JType::INT),
                    },
                    KArg {
                        param: 2,
                        name: None,
                        value: Expr::lit(Literal::string("x"), str_ty.clone()),
                    },
                ],
                default: None,
            })),
            person_ty.clone(),
        )));

        // Stmt 1: `KNew(Person, [Cast(String, l_unproven), 1, "x"])` — NOT proven -> must NOT
        // receive unprovable `!!`.
        body.stmts.push(Stmt::Expr(Expr::synth(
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
                                e: Box::new(Expr::local(
                                    l_unproven,
                                    JType::class(program.object_type()),
                                )),
                            },
                            str_ty.clone(),
                        ),
                    },
                    KArg {
                        param: 1,
                        name: None,
                        value: Expr::lit(Literal::Int(1), JType::INT),
                    },
                    KArg {
                        param: 2,
                        name: None,
                        value: Expr::lit(Literal::string("x"), str_ty),
                    },
                ],
                default: None,
            })),
            person_ty,
        )));

        let mut m = MethodAst::new(host_m, MethodKind::Static, AccessFlags::PUBLIC, JType::VOID);
        m.body = body;
        let mut cls = ClassAst::new(host_cid, host_cls, AccessFlags::PUBLIC);
        cls.members.push(MemberAst::Method(m));
        let mut unit = UnitAst::new(host_cid, vec![cls]);

        let mut mfacts = vec![f_origin];
        MethodFacts::sort(&mut mfacts);
        let lift = |mid| plan_util::lift_method(program, mid);
        let facts = UnitFacts {
            program,
            plan: &plan,
            sigs: &sigs,
            unit: plan.unit_of(host_cid).unwrap(),
            methods: &mfacts,
            lift_other: &lift,
        };
        let mut fuel = Fuel::new(1_000_000);
        let _ = run_legalise_with(&mut unit, &facts, legalise(), &mut fuel);

        let (_, out_m) = unit.method(host_m).unwrap();
        match &out_m.body.stmts[0] {
            Stmt::Expr(Expr {
                kind: ExprKind::KNew(kn),
                ..
            }) => {
                assert!(
                    matches!(kn.args[0].value.kind, ExprKind::NotNull(_)),
                    "Cast of origin-proven NotNull local must get `!!`, got {:?}",
                    kn.args[0].value.kind
                );
            }
            other => panic!("unexpected stmt 0: {other:?}"),
        }
        match &out_m.body.stmts[1] {
            Stmt::Expr(Expr {
                kind: ExprKind::KNew(kn),
                ..
            }) => {
                assert!(
                    matches!(kn.args[0].value.kind, ExprKind::Cast { .. }),
                    "Cast of unproven nullable local must NOT get `!!`, got {:?}",
                    kn.args[0].value.kind
                );
            }
            other => panic!("unexpected stmt 1: {other:?}"),
        }
    });
}

#[test]
fn hoist_nullable_field_deref_handles_kcall_with_impure_arg() {
    with_j_program(|program| {
        let j_ty = tid(program, J_CLS);
        let j_cid = program.class_id(j_ty).unwrap();
        let str_ty = tid(program, "Ljava/lang/String;");
        let p_field = program
            .symbols()
            .lookup_field_desc("Ltest/J;->p:Ljava/lang/String;")
            .unwrap();
        let str_m = mid(program, "Ltest/J;->str()Ljava/lang/String;");
        let host_m = mid(program, "Ltest/J;->instPick(Ljava/lang/String;)V");
        let len_m = mid(program, "Ljava/lang/String;->charAt(I)C");
        let compute_m = mid(program, "Ltest/J;->compute()I");

        let (plan, sigs) = build_j_sigs(program, &|_| None);

        // `this.p.charAt(J.compute())` as a `KCall` (like `this.$this_unsafeFlow.emit(transform(v))`
        // inside an inverted suspend body): `this.p` is a visible JVM-nullable field and
        // `J.compute()` is an impure sibling argument.
        let mut body = Body::new();
        let recv_field = Expr::synth(
            ExprKind::Field {
                obj: Some(Box::new(Expr::synth(ExprKind::This, JType::class(j_ty)))),
                field: p_field,
            },
            JType::class(str_ty),
        );
        let impure_arg = Expr::synth(
            ExprKind::Call {
                recv: None,
                target: InvokeTarget::Method(compute_m),
                kind: InvokeKind::Static,
                type_args: Vec::new(),
                args: Vec::new(),
            },
            JType::INT,
        );
        body.stmts.push(Stmt::Expr(Expr::synth(
            ExprKind::KCall(Box::new(KCall {
                recv: Some(recv_field),
                target: len_m,
                kind: InvokeKind::Virtual,
                args: vec![KArg {
                    param: 0,
                    name: None,
                    value: impure_arg,
                }],
                suspend: false,
                composable: false,
                default: None,
            })),
            JType::CHAR,
        )));

        let mut m = MethodAst::new(
            host_m,
            MethodKind::Instance,
            AccessFlags::PUBLIC,
            JType::VOID,
        );
        m.body = body;
        let mut cls = ClassAst::new(j_cid, j_ty, AccessFlags::PUBLIC);
        cls.members.push(MemberAst::Field(FieldAst::new(
            p_field,
            AccessFlags::PUBLIC,
            JType::class(str_ty),
        )));
        cls.members.push(MemberAst::Method(m));
        let mut unit = UnitAst::new(j_cid, vec![cls]);

        let _ = str_m;
        let facts = UnitFacts {
            program,
            plan: &plan,
            sigs: &sigs,
            unit: UnitId(0),
            methods: &[],
            lift_other: &no_lift,
        };
        let mut fuel = Fuel::new(1_000_000);
        let _ = run_legalise_with(&mut unit, &facts, legalise(), &mut fuel);

        let (_, out_m) = unit.method(host_m).unwrap();
        assert_eq!(
            out_m.body.stmts.len(),
            3,
            "KCall on JVM-nullable field with impure arg must hoist recv + arg into 2 temps before KCall"
        );
        match &out_m.body.stmts[2] {
            Stmt::Expr(Expr {
                kind: ExprKind::KCall(kc),
                ..
            }) => {
                assert!(
                    matches!(
                        kc.recv.as_ref().map(|r| &r.kind),
                        Some(ExprKind::NotNull(_))
                    ),
                    "hoisted KCall receiver must receive `!!` at dereference, got {:?}",
                    kc.recv
                );
            }
            other => panic!("expected KCall at stmt 2, got {other:?}"),
        }

        let scope = Scope::new(&facts, j_ty)
            .with_unit(&unit)
            .with_return(&JType::VOID);
        assert_eq!(check_kotlin(&out_m.body, &scope), Ok(()));
    });
}

#[test]
fn member_extension_kcall_use_site_slot_aligns_param_zero_to_ir_slot_one() {
    with_fixture_plan("collections", "", |program, plan, planned, sigs| {
        let host_cls = tid(program, "Lfx/kotlin/collections/CollectionsKt;");
        let host_cid = program.class_id(host_cls).unwrap();
        let host_m = mid(
            program,
            "Lfx/kotlin/collections/CollectionsKt;->factories()I",
        );
        let use_all = mid(
            program,
            "Lfx/kotlin/collections/CollectionsKt;->useAll()Ljava/lang/String;",
        );
        let person_ty = JType::class(tid(program, "Lfx/kotlin/collections/Person;"));
        let str_ty = JType::class(tid(program, "Ljava/lang/String;"));
        let person_ctor = mid(
            program,
            "Lfx/kotlin/collections/Person;-><init>(Ljava/lang/String;ILjava/lang/String;)V",
        );

        // Locate an `Invoke` of `Person.<init>(String, int, String)` in `useAll` where IR slot 1
        // (first JVM param after `this`) is proven `NotNull` in `useAll`'s `TypeTable`.
        let f_use_all = infer_facts(program, &sigs, &planned, use_all);
        let ir = f_use_all.ir.as_ref().unwrap();
        let types = f_use_all.types.as_ref().unwrap();
        let ctor_at = ir
            .insts
            .iter()
            .enumerate()
            .find_map(|(ii, inst)| match &inst.op {
                Op::Invoke {
                    target: InvokeTarget::Method(m),
                    ..
                } if *m == person_ctor => {
                    let v = ir.uses_of(inst).nth(1)?;
                    let site = dexrs_types::UseSite {
                        at: dexrs_types::UseAt::Inst(dexrs_ir::InstId(u32::try_from(ii).ok()?)),
                        slot: 1,
                    };
                    (types.nullability_at(site, v) == Nullability::NotNull).then_some(inst.at)
                }
                _ => None,
            })
            .expect("useAll invokes Person.<init> with NotNull slot 1");

        // Override `sigs` so `person_ctor` is modeled as a cross-unit instance **member extension**
        // (`d.params.len() == proto.params.len() + 1` AND `d.receiver = Some(NotNull)`).
        // With the bug, `param_offset` was `1 + 1 = 2`, checking IR slot 2 (`int`) instead of
        // IR slot 1 (`String`); with Fix 1, `param_offset = 1`, checking IR slot 1 (`String`)!
        let mut sb = UnitSignatures::builder(program);
        for c in program.classes() {
            sb.add_class(c.ty);
        }
        let s = program.symbols();
        for m in s.method_ids() {
            sb.add_method(m);
        }
        for f in s.field_ids() {
            sb.add_field(f);
        }
        sb.kotlin_methods(&|m| {
            if m == person_ctor {
                Some(KotlinDecl {
                    params: vec![
                        not_null_slot(), // this
                        not_null_slot(), // ext recv (slot 1)
                        not_null_slot(), // int (slot 2)
                        not_null_slot(), // String (slot 3)
                    ],
                    ret: KotlinSlot::default(),
                    receiver: Some(not_null_slot()),
                    fields: vec![],
                })
            } else {
                None
            }
        });
        let sigs_ext = sb.finish();

        let mut body = Body::new();
        let mut d_recv = LocalDecl::var(person_ty.clone());
        d_recv.kotlin = Some(KLocal {
            ty: KType::not_null(person_ty.clone()),
            null: KNull::NotNull,
            explicit_type: true,
        });
        let l_recv = body.add_local(d_recv).unwrap();
        let mut d_arg = LocalDecl::var(str_ty.clone());
        d_arg.kotlin = Some(KLocal {
            ty: KType::nullable(str_ty.clone()),
            null: KNull::Nullable,
            explicit_type: true,
        });
        let l_arg = body.add_local(d_arg).unwrap();

        body.stmts.push(Stmt::Expr(Expr::new(
            ExprKind::KCall(Box::new(KCall {
                recv: Some(Expr::local(l_recv, person_ty)),
                target: person_ctor,
                kind: InvokeKind::Direct,
                args: vec![
                    KArg {
                        param: 0,
                        name: None,
                        value: Expr::synth(
                            ExprKind::Cast {
                                ty: str_ty.clone(),
                                e: Box::new(Expr::local(l_arg, str_ty.clone())),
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
                suspend: true,
                composable: false,
                default: None,
            })),
            JType::VOID,
            Some(Provenance {
                method: use_all,
                at: ctor_at,
            }),
        )));

        let mut m = MethodAst::new(host_m, MethodKind::Static, AccessFlags::PUBLIC, JType::VOID);
        m.body = body;
        let mut cls = ClassAst::new(host_cid, host_cls, AccessFlags::PUBLIC);
        cls.members.push(MemberAst::Method(m));
        let mut unit = UnitAst::new(host_cid, vec![cls]);

        let mut mfacts = vec![f_use_all];
        MethodFacts::sort(&mut mfacts);
        let lift = |mid| plan_util::lift_method(program, mid);
        let facts = UnitFacts {
            program,
            plan: &plan,
            sigs: &sigs_ext,
            unit: plan.unit_of(host_cid).unwrap(),
            methods: &mfacts,
            lift_other: &lift,
        };
        let mut fuel = Fuel::new(1_000_000);
        let _ = run_legalise_with(&mut unit, &facts, legalise(), &mut fuel);

        let (_, out_m) = unit.method(host_m).unwrap();
        match &out_m.body.stmts[0] {
            Stmt::Expr(Expr {
                kind: ExprKind::KCall(kc),
                ..
            }) => {
                assert!(
                    matches!(kc.args[0].value.kind, ExprKind::NotNull(_)),
                    "member-extension KCall param 0 must map to IR UseSite slot 1 and receive `!!`, got {:?}",
                    kc.args[0].value.kind
                );
            }
            other => panic!("unexpected stmt: {other:?}"),
        }
    });
}

#[test]
fn non_trailing_vararg_call_rewrites_to_named_kcall_with_spread() {
    with_fixture_plan("functions", "", |program, plan, _planned, sigs| {
        let cls_ty = tid(program, "Lfx/kotlin/functions/FunctionsKt;");
        let cls_cid = program.class_id(cls_ty).unwrap();
        let sum_m = mid(program, "Lfx/kotlin/functions/FunctionsKt;->sum([II)I");
        let use_vararg_m = mid(program, "Lfx/kotlin/functions/FunctionsKt;->useVararg([I)I");
        let copy_of_m = mid(program, "Ljava/util/Arrays;->copyOf([II)[I");
        let int_arr_ty = JType::INT.array_of();

        let mut body = Body::new();
        let mut d_arr = LocalDecl::var(int_arr_ty.clone());
        d_arr.kotlin = Some(KLocal {
            ty: KType::not_null(int_arr_ty.clone()),
            null: KNull::NotNull,
            explicit_type: true,
        });
        let l_arr = body.add_local(d_arr).unwrap();

        // `sum(Arrays.copyOf(arr, arr.size), 2)` -> `sum(*Arrays.copyOf(arr, arr.size), scale = 2)`.
        let copy_call = Expr::synth(
            ExprKind::Call {
                recv: None,
                target: InvokeTarget::Method(copy_of_m),
                kind: InvokeKind::Static,
                type_args: Vec::new(),
                args: vec![
                    Expr::local(l_arr, int_arr_ty.clone()),
                    Expr::synth(
                        ExprKind::ArrayLength(Box::new(Expr::local(l_arr, int_arr_ty.clone()))),
                        JType::INT,
                    ),
                ],
            },
            int_arr_ty,
        );
        body.stmts.push(Stmt::Expr(Expr::synth(
            ExprKind::Call {
                recv: None,
                target: InvokeTarget::Method(sum_m),
                kind: InvokeKind::Static,
                type_args: Vec::new(),
                args: vec![copy_call, Expr::lit(Literal::Int(2), JType::INT)],
            },
            JType::INT,
        )));

        let mut m = MethodAst::new(
            use_vararg_m,
            MethodKind::Static,
            AccessFlags::PUBLIC,
            JType::VOID,
        );
        m.body = body;
        let mut cls = ClassAst::new(cls_cid, cls_ty, AccessFlags::PUBLIC);
        cls.members.push(MemberAst::Method(m));
        let mut unit = UnitAst::new(cls_cid, vec![cls]);

        let facts = UnitFacts {
            program,
            plan: &plan,
            sigs: &sigs,
            unit: UnitId(0),
            methods: &[],
            lift_other: &no_lift,
        };
        let mut fuel = Fuel::new(1_000_000);
        let _ = run_legalise_with(&mut unit, &facts, legalise(), &mut fuel);

        let (_, out_m) = unit.method(use_vararg_m).unwrap();
        match &out_m.body.stmts[0] {
            Stmt::Expr(Expr {
                kind: ExprKind::KCall(kc),
                ..
            }) => {
                assert_eq!(kc.args.len(), 2);
                assert!(
                    matches!(kc.args[0].value.kind, ExprKind::Spread(_)),
                    "non-trailing vararg arg 0 must be wrapped in Spread, got {:?}",
                    kc.args[0].value.kind
                );
                assert_eq!(kc.args[1].name.as_deref(), Some("scale"));
            }
            other => panic!("expected KCall with spread + named trailing arg, got {other:?}"),
        }

        let scope = Scope::new(&facts, cls_ty)
            .with_unit(&unit)
            .with_return(&JType::VOID);
        assert_eq!(check_kotlin(&out_m.body, &scope), Ok(()));
    });
}

#[test]
fn spread_overload_resolution_prefers_vararg_over_non_vararg_any_rival() {
    with_fixture_plan("collections", "", |program, plan, _planned, sigs| {
        let cls_ty = tid(program, "Lfx/kotlin/collections/CollectionsKt;");
        let list_of_vararg = mid(
            program,
            "Lkotlin/collections/CollectionsKt;->listOf([Ljava/lang/Object;)Ljava/util/List;",
        );
        let str_arr_ty = JType::class(tid(program, "Ljava/lang/String;")).array_of();

        let facts = UnitFacts {
            program,
            plan: &plan,
            sigs: &sigs,
            unit: UnitId(0),
            methods: &[],
            lift_other: &no_lift,
        };
        let scope = Scope::new(&facts, cls_ty).with_return(&JType::VOID);

        // `CollectionsKt.listOf` has BOTH `listOf(Object)` (non-vararg rival!) and
        // `listOf(Object...)` (vararg). Passing `*strArr` MUST resolve unambiguously to
        // `listOf(Object...)` because `*` is not applicable to `listOf(Object)`.
        let mut d_arr = LocalDecl::var(str_arr_ty.clone());
        d_arr.kotlin = Some(KLocal {
            ty: KType::not_null(str_arr_ty.clone()),
            null: KNull::NotNull,
            explicit_type: true,
        });
        let body = Body {
            locals: vec![d_arr],
            stmts: vec![Stmt::Expr(Expr::synth(
                ExprKind::Call {
                    recv: None,
                    target: InvokeTarget::Method(list_of_vararg),
                    kind: InvokeKind::Static,
                    type_args: Vec::new(),
                    args: vec![Expr::synth(
                        ExprKind::Spread(Box::new(Expr::local(LocalId(0), str_arr_ty.clone()))),
                        str_arr_ty,
                    )],
                },
                JType::class(tid(program, "Ljava/util/List;")),
            ))],
        };
        assert_eq!(
            check_kotlin(&body, &scope),
            Ok(()),
            "listOf(*strArr) must resolve unambiguously to vararg listOf over non-vararg listOf(Object)"
        );
    });
}

// ---------------------------------------------------------------------------
// Blind-review regressions (`fix-w6-check`):
// 1. `call_vararg_param` on inner-class / enum vararg constructors & short proto guard
// 2. Rejecting non-trailing vararg plain `Call` and unnamed trailing `KCall` args
// 3. Skipping non-trailing vararg `Call -> KCall` for invalid / duplicate param names
// 4. `hoist_nullable_field_derefs` skipping `Call` with `Spread`/`ArrayLit` and
//    static nullable-receiver extension `KCall`s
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
    let encode_u16 = |units: &[u16]| -> Vec<u8> {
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
        out
    };

    types.insert("Ljava/lang/Object;".to_owned());
    types.insert("Ljava/lang/String;".to_owned());
    types.insert("Lkotlin/Metadata;".to_owned());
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
            strings.insert(encode_u16(d1));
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
    let str_idx_u16 = |units: &[u16]| -> u32 { str_idx_b(&encode_u16(units)) };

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

    let mut string_offs = Vec::with_capacity(str_list.len());
    for sb in &str_list {
        string_offs.push((data_base + data.len()) as u32);
        encode_uleb128(mutf8::utf16_len(sb).unwrap_or(sb.len()) as u32, &mut data);
        data.extend_from_slice(sb);
        data.push(0);
    }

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

    let mut class_data_offs = Vec::with_capacity(classes.len());
    let mut class_ann_offs = Vec::with_capacity(classes.len());
    for c in classes {
        let mut dm: Vec<(u32, u32, u32)> = Vec::new();
        for m in &c.methods {
            align4(&mut data);
            let code_off = (data_base + data.len()) as u32;
            let ins_regs = (m.params.len() as u16) + u16::from((m.access & 0x0008) == 0);
            let regs = ins_regs.max(1);
            let insns: Vec<u16> = if m.ret == "V" {
                vec![0x000e]
            } else if m.ret == "I" {
                vec![0x0012, 0x000f]
            } else {
                vec![0x0012, 0x0011]
            };
            data.extend(regs.to_le_bytes());
            data.extend(ins_regs.to_le_bytes());
            data.extend(0u16.to_le_bytes());
            data.extend(0u16.to_le_bytes());
            data.extend(0u32.to_le_bytes());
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
            encode_uleb128(0, &mut data);
            encode_uleb128(0, &mut data);
            encode_uleb128(dm.len() as u32, &mut data);
            encode_uleb128(0, &mut data);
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

        let ann_item = (data_base + data.len()) as u32;
        data.push(1);
        encode_uleb128(type_idx("Lkotlin/Metadata;"), &mut data);
        encode_uleb128(4, &mut data);
        encode_uleb128(str_idx("k"), &mut data);
        push_enc_int(&mut data, c.meta_k);
        encode_uleb128(str_idx("mv"), &mut data);
        data.push(0x1c);
        encode_uleb128(3, &mut data);
        push_enc_int(&mut data, 2);
        push_enc_int(&mut data, 1);
        push_enc_int(&mut data, 0);
        encode_uleb128(str_idx("d1"), &mut data);
        data.push(0x1c);
        encode_uleb128(c.meta_d1.len() as u32, &mut data);
        for u in &c.meta_d1 {
            push_enc_str(&mut data, str_idx_u16(u));
        }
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
        put_u32(&mut out, at + 4, 0x0011);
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
fn inner_and_enum_vararg_ctor_shifts_leading_synthetic_jvm_params() {
    use common::dexbuild::Pb;
    use dexrs_format::Dex;
    use dexrs_kotlin::schema::{
        PbClass, PbConstructor, PbJvmMethodSignature, PbStringTableRecord, PbStringTableTypes,
        PbType, PbValueParameter,
    };

    let d2_st = |n: usize| {
        Pb::default().msg(
            PbStringTableTypes::RECORD,
            &Pb::default().int(PbStringTableRecord::RANGE, n as i32),
        )
    };

    // 1. `Outer$Inner(vararg xs: Int)` -> JVM `<init>(Lpkg/Outer;[I)V` (1 leading synthetic outer).
    let inner_d2 = vec![
        "pkg/Outer.Inner".to_owned(),  // 0
        "xs".to_owned(),               // 1
        "kotlin/IntArray".to_owned(),  // 2
        "kotlin/Int".to_owned(),       // 3
        "<init>".to_owned(),           // 4
        "(Lpkg/Outer;[I)V".to_owned(), // 5
    ];
    let inner_vp = Pb::default()
        .int(PbValueParameter::NAME_FIELD, 1)
        .msg(
            PbValueParameter::TYPE,
            &Pb::default().int(PbType::CLASS_NAME, 2),
        )
        .msg(
            PbValueParameter::VARARG_ELEMENT_TYPE,
            &Pb::default().int(PbType::CLASS_NAME, 3),
        );
    let inner_sig = Pb::default()
        .int(PbJvmMethodSignature::NAME_FIELD, 4)
        .int(PbJvmMethodSignature::DESC, 5);
    let inner_ctor_pb = Pb::default()
        .int(PbConstructor::FLAGS, 6)
        .msg(PbConstructor::VALUE_PARAMETER, &inner_vp)
        .msg(PbConstructor::CONSTRUCTOR_SIGNATURE, &inner_sig);
    let inner_cls_pb = Pb::default()
        .int(PbClass::FLAGS, 6 | (1 << 6)) // public final inner class
        .int(PbClass::FQ_NAME, 0)
        .msg(PbClass::CONSTRUCTOR, &inner_ctor_pb);

    // 2. `enum class MyEnum(vararg tags: String)` -> JVM `<init>(Ljava/lang/String;I[Ljava/lang/String;)V`
    //    (2 leading synthetic params: name + ordinal).
    let enum_d2 = vec![
        "pkg/MyEnum".to_owned(),                                // 0
        "tags".to_owned(),                                      // 1
        "kotlin/Array".to_owned(),                              // 2
        "kotlin/String".to_owned(),                             // 3
        "<init>".to_owned(),                                    // 4
        "(Ljava/lang/String;I[Ljava/lang/String;)V".to_owned(), // 5
    ];
    let enum_vp = Pb::default()
        .int(PbValueParameter::NAME_FIELD, 1)
        .msg(
            PbValueParameter::TYPE,
            &Pb::default().int(PbType::CLASS_NAME, 2),
        )
        .msg(
            PbValueParameter::VARARG_ELEMENT_TYPE,
            &Pb::default().int(PbType::CLASS_NAME, 3),
        );
    let enum_sig = Pb::default()
        .int(PbJvmMethodSignature::NAME_FIELD, 4)
        .int(PbJvmMethodSignature::DESC, 5);
    let enum_ctor_pb = Pb::default()
        .int(PbConstructor::FLAGS, 6)
        .msg(PbConstructor::VALUE_PARAMETER, &enum_vp)
        .msg(PbConstructor::CONSTRUCTOR_SIGNATURE, &enum_sig);
    let enum_cls_pb = Pb::default()
        .int(PbClass::FLAGS, 6 | (3 << 6)) // public final enum class
        .int(PbClass::FQ_NAME, 0)
        .msg(PbClass::CONSTRUCTOR, &enum_ctor_pb);

    // 3. `ShortCtor`: malformed/R8-shortened JVM proto `(I)V` with 2 Kotlin value params
    //    `[vararg xs: Int, scale: Int]` -> `proto.params.len() < kc.value_parameters.len()`
    //    must return `None` cleanly (no underflow, no false spread).
    let short_d2 = vec![
        "pkg/ShortCtor".to_owned(),   // 0
        "xs".to_owned(),              // 1
        "kotlin/IntArray".to_owned(), // 2
        "kotlin/Int".to_owned(),      // 3
        "scale".to_owned(),           // 4
        "<init>".to_owned(),          // 5
        "(I)V".to_owned(),            // 6
    ];
    let short_vp0 = Pb::default()
        .int(PbValueParameter::NAME_FIELD, 1)
        .msg(
            PbValueParameter::TYPE,
            &Pb::default().int(PbType::CLASS_NAME, 2),
        )
        .msg(
            PbValueParameter::VARARG_ELEMENT_TYPE,
            &Pb::default().int(PbType::CLASS_NAME, 3),
        );
    let short_vp1 = Pb::default().int(PbValueParameter::NAME_FIELD, 4).msg(
        PbValueParameter::TYPE,
        &Pb::default().int(PbType::CLASS_NAME, 3),
    );
    let short_sig = Pb::default()
        .int(PbJvmMethodSignature::NAME_FIELD, 5)
        .int(PbJvmMethodSignature::DESC, 6);
    let short_ctor_pb = Pb::default()
        .int(PbConstructor::FLAGS, 6)
        .msg(PbConstructor::VALUE_PARAMETER, &short_vp0)
        .msg(PbConstructor::VALUE_PARAMETER, &short_vp1)
        .msg(PbConstructor::CONSTRUCTOR_SIGNATURE, &short_sig);
    let short_cls_pb = Pb::default()
        .int(PbClass::FLAGS, 6)
        .int(PbClass::FQ_NAME, 0)
        .msg(PbClass::CONSTRUCTOR, &short_ctor_pb);

    let outer_d2 = vec!["pkg/Outer".to_owned()];
    let outer_cls_pb = Pb::default()
        .int(PbClass::FLAGS, 6)
        .int(PbClass::FQ_NAME, 0);

    let bytes = build_crafted_dex(&[
        CraftedClass {
            desc: "Lpkg/Outer;".to_owned(),
            methods: vec![CraftedMethod {
                name: "host".to_owned(),
                ret: "V".to_owned(),
                params: Vec::new(),
                access: 0x0009,
            }],
            meta_k: 1,
            meta_d1: vec![d2_st(outer_d2.len()).jvm_d1(&outer_cls_pb)],
            meta_d2: outer_d2,
        },
        CraftedClass {
            desc: "Lpkg/Outer$Inner;".to_owned(),
            methods: vec![CraftedMethod {
                name: "<init>".to_owned(),
                ret: "V".to_owned(),
                params: vec!["Lpkg/Outer;".to_owned(), "[I".to_owned()],
                access: 0x10001, // public constructor (no ACC_VARARGS to prove KmConstructor shift!)
            }],
            meta_k: 1,
            meta_d1: vec![d2_st(inner_d2.len()).jvm_d1(&inner_cls_pb)],
            meta_d2: inner_d2,
        },
        CraftedClass {
            desc: "Lpkg/MyEnum;".to_owned(),
            methods: vec![CraftedMethod {
                name: "<init>".to_owned(),
                ret: "V".to_owned(),
                params: vec![
                    "Ljava/lang/String;".to_owned(),
                    "I".to_owned(),
                    "[Ljava/lang/String;".to_owned(),
                ],
                access: 0x10001, // public constructor (no ACC_VARARGS to prove KmConstructor shift!)
            }],
            meta_k: 1,
            meta_d1: vec![d2_st(enum_d2.len()).jvm_d1(&enum_cls_pb)],
            meta_d2: enum_d2,
        },
        CraftedClass {
            desc: "Lpkg/ShortCtor;".to_owned(),
            methods: vec![CraftedMethod {
                name: "<init>".to_owned(),
                ret: "V".to_owned(),
                params: vec!["I".to_owned()],
                access: 0x10001,
            }],
            meta_k: 1,
            meta_d1: vec![d2_st(short_d2.len()).jvm_d1(&short_cls_pb)],
            meta_d2: short_d2,
        },
    ]);

    let dex = Dex::open(&bytes).expect("open crafted dex");
    let mut program = Program::new();
    program
        .add_dex("crafted", dex, Role::Primary)
        .expect("add dex");
    program.finish().expect("finish");

    let opts = KotlinOptions {
        compose_plain: false,
        libraries: plan_util::kotlin_stdlib_jar().into_iter().collect(),
        budgets: KotlinBudgets::DEFAULT,
        ..KotlinOptions::default()
    };
    let mut fuel = Fuel::new(opts.budgets.plan);
    let lift = |m| plan_util::lift_method(&program, m);
    let kp = plan(&program, &opts, &lift, &mut fuel);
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

    let outer_ty = tid(&program, "Lpkg/Outer;");
    let outer_cid = program.class_id(outer_ty).unwrap();
    let host_m = mid(&program, "Lpkg/Outer;->host()V");
    let inner_ty = tid(&program, "Lpkg/Outer$Inner;");
    let inner_ctor = mid(&program, "Lpkg/Outer$Inner;-><init>(Lpkg/Outer;[I)V");
    let enum_ty = tid(&program, "Lpkg/MyEnum;");
    let enum_ctor = mid(
        &program,
        "Lpkg/MyEnum;-><init>(Ljava/lang/String;I[Ljava/lang/String;)V",
    );
    let short_ty = tid(&program, "Lpkg/ShortCtor;");
    let short_ctor = mid(&program, "Lpkg/ShortCtor;-><init>(I)V");
    let int_arr_ty = JType::INT.array_of();
    let str_ty = JType::class(tid(&program, "Ljava/lang/String;"));
    let str_arr_ty = str_ty.clone().array_of();

    let mk_nn_local = |ty: JType| {
        let mut d = LocalDecl::var(ty.clone());
        d.kotlin = Some(KLocal {
            ty: KType::not_null(ty),
            null: KNull::NotNull,
            explicit_type: true,
        });
        d
    };

    let mut body = Body::new();
    let l_outer = body.add_local(mk_nn_local(JType::class(outer_ty))).unwrap();
    let l_ints = body.add_local(mk_nn_local(int_arr_ty.clone())).unwrap();
    let l_strs = body.add_local(mk_nn_local(str_arr_ty.clone())).unwrap();

    // Stmt 0: `New(Outer$Inner, [outer, ints])` -> index 1 (`ints`) spread, index 0 untouched!
    body.stmts.push(Stmt::Expr(Expr::synth(
        ExprKind::New {
            outer: None,
            ty: JType::class(inner_ty),
            ctor: Some(inner_ctor),
            args: vec![
                Expr::local(l_outer, JType::class(outer_ty)),
                Expr::local(l_ints, int_arr_ty),
            ],
            body: None,
        },
        JType::class(inner_ty),
    )));
    // Stmt 1: `New(MyEnum, ["A", 0, strs])` -> index 2 (`strs`) spread, indices 0..2 untouched!
    body.stmts.push(Stmt::Expr(Expr::synth(
        ExprKind::New {
            outer: None,
            ty: JType::class(enum_ty),
            ctor: Some(enum_ctor),
            args: vec![
                Expr::lit(Literal::string("A"), str_ty),
                Expr::lit(Literal::Int(0), JType::INT),
                Expr::local(l_strs, str_arr_ty),
            ],
            body: None,
        },
        JType::class(enum_ty),
    )));
    // Stmt 2: `New(ShortCtor, [7])` -> `proto.params.len() < kc.value_parameters.len()` returns `None`.
    body.stmts.push(Stmt::Expr(Expr::synth(
        ExprKind::New {
            outer: None,
            ty: JType::class(short_ty),
            ctor: Some(short_ctor),
            args: vec![Expr::lit(Literal::Int(7), JType::INT)],
            body: None,
        },
        JType::class(short_ty),
    )));

    let mut m = MethodAst::new(host_m, MethodKind::Static, AccessFlags::PUBLIC, JType::VOID);
    m.body = body;
    let mut cls = ClassAst::new(outer_cid, outer_ty, AccessFlags::PUBLIC);
    cls.members.push(MemberAst::Method(m));
    let mut unit = UnitAst::new(outer_cid, vec![cls]);

    let facts = UnitFacts {
        program: &program,
        plan: &plan_obj,
        sigs: &sigs,
        unit: plan_obj.unit_of(outer_cid).unwrap(),
        methods: &[],
        lift_other: &no_lift,
    };
    let mut leg_fuel = Fuel::new(1_000_000);
    let _ = run_legalise_with(&mut unit, &facts, legalise(), &mut leg_fuel);

    let (_, out_m) = unit.method(host_m).unwrap();
    match &out_m.body.stmts[0] {
        Stmt::Expr(Expr {
            kind: ExprKind::New { args, .. },
            ..
        }) => {
            assert!(
                matches!(args[0].kind, ExprKind::Local(_)),
                "inner ctor arg 0 (outer this) must NOT be spread, got {:?}",
                args[0].kind
            );
            assert!(
                matches!(args[1].kind, ExprKind::Spread(_)),
                "inner ctor arg 1 (vararg IntArray) must be spread, got {:?}",
                args[1].kind
            );
        }
        other => panic!("unexpected stmt 0: {other:?}"),
    }
    match &out_m.body.stmts[1] {
        Stmt::Expr(Expr {
            kind: ExprKind::New { args, .. },
            ..
        }) => {
            assert!(
                matches!(args[0].kind, ExprKind::Lit(_)),
                "enum ctor arg 0 (name) must NOT be spread, got {:?}",
                args[0].kind
            );
            assert!(
                matches!(args[1].kind, ExprKind::Lit(_)),
                "enum ctor arg 1 (ordinal) must NOT be spread, got {:?}",
                args[1].kind
            );
            assert!(
                matches!(args[2].kind, ExprKind::Spread(_)),
                "enum ctor arg 2 (vararg String[]) must be spread, got {:?}",
                args[2].kind
            );
        }
        other => panic!("unexpected stmt 1: {other:?}"),
    }
    match &out_m.body.stmts[2] {
        Stmt::Expr(Expr {
            kind: ExprKind::New { args, .. },
            ..
        }) => {
            assert!(
                matches!(args[0].kind, ExprKind::Lit(Literal::Int(7))),
                "short-proto ctor arg 0 must remain plain Int literal, got {:?}",
                args[0].kind
            );
        }
        other => panic!("unexpected stmt 2: {other:?}"),
    }

    let scope = Scope::new(&facts, outer_ty)
        .with_unit(&unit)
        .with_return(&JType::VOID);
    assert_eq!(check_kotlin(&out_m.body, &scope), Ok(()));
}

#[test]
fn non_trailing_vararg_plain_call_and_unnamed_kcall_are_rejected() {
    with_fixture_plan("functions", "", |program, plan, _planned, sigs| {
        let cls_ty = tid(program, "Lfx/kotlin/functions/FunctionsKt;");
        let sum_m = mid(program, "Lfx/kotlin/functions/FunctionsKt;->sum([II)I");
        let int_arr_ty = JType::INT.array_of();

        let facts = UnitFacts {
            program,
            plan: &plan,
            sigs: &sigs,
            unit: UnitId(0),
            methods: &[],
            lift_other: &no_lift,
        };
        let scope = Scope::new(&facts, cls_ty).with_return(&JType::VOID);

        let mk_nn_arr = || {
            let mut d = LocalDecl::var(int_arr_ty.clone());
            d.kotlin = Some(KLocal {
                ty: KType::not_null(int_arr_ty.clone()),
                null: KNull::NotNull,
                explicit_type: true,
            });
            d
        };

        // 1. Plain `Call` to non-trailing vararg `sum(*arr, 2)` (even with `Spread`!) MUST be
        //    rejected as `NoKotlinForm` because plain `Call` cannot emit `scale = 2`.
        let plain_spread_call = Body {
            locals: vec![mk_nn_arr()],
            stmts: vec![Stmt::Expr(Expr::synth(
                ExprKind::Call {
                    recv: None,
                    target: InvokeTarget::Method(sum_m),
                    kind: InvokeKind::Static,
                    type_args: Vec::new(),
                    args: vec![
                        Expr::synth(
                            ExprKind::Spread(Box::new(Expr::local(LocalId(0), int_arr_ty.clone()))),
                            int_arr_ty.clone(),
                        ),
                        Expr::lit(Literal::Int(2), JType::INT),
                    ],
                },
                JType::INT,
            ))],
        };
        let err = check_kotlin(&plain_spread_call, &scope).unwrap_err();
        assert!(
            matches!(err.kind, KotlinTypeErrorKind::NoKotlinForm(_)),
            "plain Call with Spread on non-trailing vararg must fail as NoKotlinForm, got {err:?}"
        );

        // 2. Plain `Call` with single element `sum(1, 2)` on non-trailing vararg MUST also fail.
        let plain_elem_call = Body {
            locals: vec![],
            stmts: vec![Stmt::Expr(Expr::synth(
                ExprKind::Call {
                    recv: None,
                    target: InvokeTarget::Method(sum_m),
                    kind: InvokeKind::Static,
                    type_args: Vec::new(),
                    args: vec![
                        Expr::lit(Literal::Int(1), JType::INT),
                        Expr::lit(Literal::Int(2), JType::INT),
                    ],
                },
                JType::INT,
            ))],
        };
        let err = check_kotlin(&plain_elem_call, &scope).unwrap_err();
        assert!(
            matches!(err.kind, KotlinTypeErrorKind::NoKotlinForm(_)),
            "plain Call with element on non-trailing vararg must fail as NoKotlinForm, got {err:?}"
        );

        // 3. `KCall` with unnamed trailing arg (`param: 1, name: None`) MUST fail as `NoKotlinForm`.
        let unnamed_kcall = Body {
            locals: vec![mk_nn_arr()],
            stmts: vec![Stmt::Expr(Expr::synth(
                ExprKind::KCall(Box::new(KCall {
                    recv: None,
                    target: sum_m,
                    kind: InvokeKind::Static,
                    args: vec![
                        KArg {
                            param: 0,
                            name: None,
                            value: Expr::synth(
                                ExprKind::Spread(Box::new(Expr::local(
                                    LocalId(0),
                                    int_arr_ty.clone(),
                                ))),
                                int_arr_ty.clone(),
                            ),
                        },
                        KArg {
                            param: 1,
                            name: None,
                            value: Expr::lit(Literal::Int(2), JType::INT),
                        },
                    ],
                    suspend: false,
                    composable: false,
                    default: None,
                })),
                JType::INT,
            ))],
        };
        let err = check_kotlin(&unnamed_kcall, &scope).unwrap_err();
        assert!(
            matches!(err.kind, KotlinTypeErrorKind::NoKotlinForm(_)),
            "KCall with unnamed arg after vararg must fail as NoKotlinForm, got {err:?}"
        );

        // 4. `KCall` with named trailing arg (`scale = 2`) passes `check_kotlin`.
        let named_kcall = Body {
            locals: vec![mk_nn_arr()],
            stmts: vec![Stmt::Expr(Expr::synth(
                ExprKind::KCall(Box::new(KCall {
                    recv: None,
                    target: sum_m,
                    kind: InvokeKind::Static,
                    args: vec![
                        KArg {
                            param: 0,
                            name: None,
                            value: Expr::synth(
                                ExprKind::Spread(Box::new(Expr::local(
                                    LocalId(0),
                                    int_arr_ty.clone(),
                                ))),
                                int_arr_ty,
                            ),
                        },
                        KArg {
                            param: 1,
                            name: Some("scale".into()),
                            value: Expr::lit(Literal::Int(2), JType::INT),
                        },
                    ],
                    suspend: false,
                    composable: false,
                    default: None,
                })),
                JType::INT,
            ))],
        };
        assert_eq!(check_kotlin(&named_kcall, &scope), Ok(()));
    });
}

#[test]
fn non_trailing_vararg_call_skips_kcall_rewrite_for_invalid_or_duplicate_param_names() {
    use common::dexbuild::Pb;
    use dexrs_format::Dex;
    use dexrs_kotlin::schema::{
        PbFunction, PbJvmMethodSignature, PbPackage, PbStringTableRecord, PbStringTableTypes,
        PbType, PbValueParameter,
    };

    let d2_st = |n: usize| {
        Pb::default().msg(
            PbStringTableTypes::RECORD,
            &Pb::default().int(PbStringTableRecord::RANGE, n as i32),
        )
    };

    // Facade `pkg/BadVarargsKt` with:
    // - `fun badKw(vararg xs: Int, `in`: Int): Int` (hard keyword, not a bare Kotlin identifier)
    // - `fun dupName(vararg xs: Int, x: Int, x: Int): Int` (duplicate trailing param name)
    let facade_d2 = vec![
        "badKw".to_owned(),           // 0
        "dupName".to_owned(),         // 1
        "xs".to_owned(),              // 2
        "in".to_owned(),              // 3 (hard keyword!)
        "x".to_owned(),               // 4
        "kotlin/IntArray".to_owned(), // 5
        "kotlin/Int".to_owned(),      // 6
        "([II)I".to_owned(),          // 7
        "([III)I".to_owned(),         // 8
    ];
    let vp_vararg = Pb::default()
        .int(PbValueParameter::NAME_FIELD, 2)
        .msg(
            PbValueParameter::TYPE,
            &Pb::default().int(PbType::CLASS_NAME, 5),
        )
        .msg(
            PbValueParameter::VARARG_ELEMENT_TYPE,
            &Pb::default().int(PbType::CLASS_NAME, 6),
        );
    let vp_kw = Pb::default().int(PbValueParameter::NAME_FIELD, 3).msg(
        PbValueParameter::TYPE,
        &Pb::default().int(PbType::CLASS_NAME, 6),
    );
    let vp_x = Pb::default().int(PbValueParameter::NAME_FIELD, 4).msg(
        PbValueParameter::TYPE,
        &Pb::default().int(PbType::CLASS_NAME, 6),
    );
    let int_ty_pb = Pb::default().int(PbType::CLASS_NAME, 6);

    let fn_bad_kw = Pb::default()
        .int(PbFunction::FLAGS, 6)
        .int(PbFunction::NAME_FIELD, 0)
        .msg(PbFunction::RETURN_TYPE, &int_ty_pb)
        .msg(PbFunction::VALUE_PARAMETER, &vp_vararg)
        .msg(PbFunction::VALUE_PARAMETER, &vp_kw)
        .msg(
            PbFunction::METHOD_SIGNATURE,
            &Pb::default()
                .int(PbJvmMethodSignature::NAME_FIELD, 0)
                .int(PbJvmMethodSignature::DESC, 7),
        );
    let fn_dup_name = Pb::default()
        .int(PbFunction::FLAGS, 6)
        .int(PbFunction::NAME_FIELD, 1)
        .msg(PbFunction::RETURN_TYPE, &int_ty_pb)
        .msg(PbFunction::VALUE_PARAMETER, &vp_vararg)
        .msg(PbFunction::VALUE_PARAMETER, &vp_x)
        .msg(PbFunction::VALUE_PARAMETER, &vp_x)
        .msg(
            PbFunction::METHOD_SIGNATURE,
            &Pb::default()
                .int(PbJvmMethodSignature::NAME_FIELD, 1)
                .int(PbJvmMethodSignature::DESC, 8),
        );
    let pkg_pb = Pb::default()
        .msg(PbPackage::FUNCTION, &fn_bad_kw)
        .msg(PbPackage::FUNCTION, &fn_dup_name);

    let bytes = build_crafted_dex(&[CraftedClass {
        desc: "Lpkg/BadVarargsKt;".to_owned(),
        methods: vec![
            CraftedMethod {
                name: "badKw".to_owned(),
                ret: "I".to_owned(),
                params: vec!["[I".to_owned(), "I".to_owned()],
                access: 0x0009,
            },
            CraftedMethod {
                name: "dupName".to_owned(),
                ret: "I".to_owned(),
                params: vec!["[I".to_owned(), "I".to_owned(), "I".to_owned()],
                access: 0x0009,
            },
            CraftedMethod {
                name: "caller".to_owned(),
                ret: "V".to_owned(),
                params: Vec::new(),
                access: 0x0009,
            },
        ],
        meta_k: 2,
        meta_d1: vec![d2_st(facade_d2.len()).jvm_d1(&pkg_pb)],
        meta_d2: facade_d2,
    }]);

    let dex = Dex::open(&bytes).expect("open crafted dex");
    let mut program = Program::new();
    program
        .add_dex("crafted", dex, Role::Primary)
        .expect("add dex");
    program.finish().expect("finish");

    let opts = KotlinOptions {
        compose_plain: false,
        libraries: plan_util::kotlin_stdlib_jar().into_iter().collect(),
        budgets: KotlinBudgets::DEFAULT,
        ..KotlinOptions::default()
    };
    let mut fuel = Fuel::new(opts.budgets.plan);
    let lift = |m| plan_util::lift_method(&program, m);
    let kp = plan(&program, &opts, &lift, &mut fuel);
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

    let cls_ty = tid(&program, "Lpkg/BadVarargsKt;");
    let cls_cid = program.class_id(cls_ty).unwrap();
    let bad_kw_m = mid(&program, "Lpkg/BadVarargsKt;->badKw([II)I");
    let dup_name_m = mid(&program, "Lpkg/BadVarargsKt;->dupName([III)I");
    let caller_m = mid(&program, "Lpkg/BadVarargsKt;->caller()V");
    let int_arr_ty = JType::INT.array_of();

    let mut body = Body::new();
    let mut d_arr = LocalDecl::var(int_arr_ty.clone());
    d_arr.kotlin = Some(KLocal {
        ty: KType::not_null(int_arr_ty.clone()),
        null: KNull::NotNull,
        explicit_type: true,
    });
    let l_arr = body.add_local(d_arr).unwrap();

    body.stmts.push(Stmt::Expr(Expr::synth(
        ExprKind::Call {
            recv: None,
            target: InvokeTarget::Method(bad_kw_m),
            kind: InvokeKind::Static,
            type_args: Vec::new(),
            args: vec![
                Expr::local(l_arr, int_arr_ty.clone()),
                Expr::lit(Literal::Int(1), JType::INT),
            ],
        },
        JType::INT,
    )));
    body.stmts.push(Stmt::Expr(Expr::synth(
        ExprKind::Call {
            recv: None,
            target: InvokeTarget::Method(dup_name_m),
            kind: InvokeKind::Static,
            type_args: Vec::new(),
            args: vec![
                Expr::local(l_arr, int_arr_ty),
                Expr::lit(Literal::Int(1), JType::INT),
                Expr::lit(Literal::Int(2), JType::INT),
            ],
        },
        JType::INT,
    )));

    let mut m = MethodAst::new(
        caller_m,
        MethodKind::Static,
        AccessFlags::PUBLIC,
        JType::VOID,
    );
    m.body = body;
    let mut cls = ClassAst::new(cls_cid, cls_ty, AccessFlags::PUBLIC);
    cls.members.push(MemberAst::Method(m));
    let mut unit = UnitAst::new(cls_cid, vec![cls]);

    let facts = UnitFacts {
        program: &program,
        plan: &plan_obj,
        sigs: &sigs,
        unit: plan_obj.unit_of(cls_cid).unwrap(),
        methods: &[],
        lift_other: &no_lift,
    };
    let mut leg_fuel = Fuel::new(1_000_000);
    let _ = run_legalise_with(&mut unit, &facts, legalise(), &mut leg_fuel);

    let (_, out_m) = unit.method(caller_m).unwrap();
    for (idx, stmt) in out_m.body.stmts.iter().enumerate() {
        match stmt {
            Stmt::Expr(Expr {
                kind: ExprKind::Call { args, .. },
                ..
            }) => {
                assert!(
                    !matches!(args[0].kind, ExprKind::Spread(_)),
                    "stmt {idx}: plain non-trailing vararg Call must not get Spread, got {:?}",
                    args[0].kind
                );
            }
            other => panic!(
                "stmt {idx}: invalid/duplicate trailing param name must not rewrite Call to KCall, got {other:?}"
            ),
        }
    }

    let scope = Scope::new(&facts, cls_ty)
        .with_unit(&unit)
        .with_return(&JType::VOID);
    let err = check_kotlin(&out_m.body, &scope).unwrap_err();
    assert!(matches!(err.kind, KotlinTypeErrorKind::NoKotlinForm(_)));
}

#[test]
fn hoist_nullable_field_deref_skips_call_with_spread_or_array_lit_and_static_nullable_ext() {
    with_j_program(|program| {
        let j_ty = tid(program, J_CLS);
        let j_cid = program.class_id(j_ty).unwrap();
        let str_ty = tid(program, "Ljava/lang/String;");
        let str_arr_ty = JType::class(str_ty).array_of();
        let p_field = program
            .symbols()
            .lookup_field_desc("Ltest/J;->p:Ljava/lang/String;")
            .unwrap();
        let host_m = mid(program, "Ltest/J;->instPick(Ljava/lang/String;)V");
        let target_m = mid(program, "Ltest/J;->takeArr([Ljava/lang/String;)V");
        let static_ext = mid(program, "Ltest/J;->extTarget(Ljava/lang/String;I)V");
        let compute_m = mid(program, "Ltest/J;->compute()I");

        let nullable_slot = KotlinSlot {
            ty: None,
            nullability: Nullability::Nullable,
            flexible: false,
        };
        let (plan, sigs) = build_j_sigs(program, &|m| {
            if m == static_ext {
                Some(KotlinDecl {
                    params: vec![nullable_slot.clone(), not_null_slot()],
                    ret: KotlinSlot::default(),
                    receiver: Some(nullable_slot.clone()),
                    fields: vec![],
                })
            } else {
                None
            }
        });

        let mk_field_recv = || {
            Expr::synth(
                ExprKind::Field {
                    obj: Some(Box::new(Expr::synth(ExprKind::This, JType::class(j_ty)))),
                    field: p_field,
                },
                JType::class(str_ty),
            )
        };
        let mk_impure = || {
            Expr::synth(
                ExprKind::Call {
                    recv: None,
                    target: InvokeTarget::Method(compute_m),
                    kind: InvokeKind::Static,
                    type_args: Vec::new(),
                    args: Vec::new(),
                },
                JType::INT,
            )
        };

        let mut body = Body::new();
        let mut d_arr = LocalDecl::var(str_arr_ty.clone());
        d_arr.kotlin = Some(KLocal {
            ty: KType::not_null(str_arr_ty.clone()),
            null: KNull::NotNull,
            explicit_type: true,
        });
        let l_arr = body.add_local(d_arr).unwrap();

        // Stmt 0: `this.p.takeArr(*arr)` — `Spread` is unhoistable, must NOT hoist into a local.
        body.stmts.push(Stmt::Expr(Expr::synth(
            ExprKind::Call {
                recv: Some(Box::new(mk_field_recv())),
                target: InvokeTarget::Method(target_m),
                kind: InvokeKind::Virtual,
                type_args: Vec::new(),
                args: vec![Expr::synth(
                    ExprKind::Spread(Box::new(Expr::local(l_arr, str_arr_ty.clone()))),
                    str_arr_ty.clone(),
                )],
            },
            JType::VOID,
        )));

        // Stmt 1: `this.p.takeArr(arrayOf("a"))` — `ArrayLit` is unhoistable, must NOT hoist.
        body.stmts.push(Stmt::Expr(Expr::synth(
            ExprKind::Call {
                recv: Some(Box::new(mk_field_recv())),
                target: InvokeTarget::Method(target_m),
                kind: InvokeKind::Virtual,
                type_args: Vec::new(),
                args: vec![Expr::synth(
                    ExprKind::ArrayLit(vec![Expr::lit(Literal::string("a"), JType::class(str_ty))]),
                    str_arr_ty,
                )],
            },
            JType::VOID,
        )));

        // Stmt 2: static nullable-receiver extension `this.p.extTarget(J.compute())` where
        // `param: 0` is the value parameter (not a member-extension receiver): must NOT hoist!
        body.stmts.push(Stmt::Expr(Expr::synth(
            ExprKind::KCall(Box::new(KCall {
                recv: Some(mk_field_recv()),
                target: static_ext,
                kind: InvokeKind::Static,
                args: vec![KArg {
                    param: 0,
                    name: None,
                    value: mk_impure(),
                }],
                suspend: false,
                composable: false,
                default: None,
            })),
            JType::VOID,
        )));

        let mut m = MethodAst::new(
            host_m,
            MethodKind::Instance,
            AccessFlags::PUBLIC,
            JType::VOID,
        );
        m.body = body;
        let mut cls = ClassAst::new(j_cid, j_ty, AccessFlags::PUBLIC);
        cls.members.push(MemberAst::Field(FieldAst::new(
            p_field,
            AccessFlags::PUBLIC,
            JType::class(str_ty),
        )));
        cls.members.push(MemberAst::Method(m));
        let mut unit = UnitAst::new(j_cid, vec![cls]);

        let facts = UnitFacts {
            program,
            plan: &plan,
            sigs: &sigs,
            unit: UnitId(0),
            methods: &[],
            lift_other: &no_lift,
        };
        let mut fuel = Fuel::new(1_000_000);
        let _ = run_legalise_with(&mut unit, &facts, legalise(), &mut fuel);

        let (_, out_m) = unit.method(host_m).unwrap();
        assert_eq!(
            out_m.body.stmts.len(),
            3,
            "Call with Spread/ArrayLit and static nullable-receiver ext KCall must not hoist temps; got {:#?}",
            out_m.body.stmts
        );
    });
}

// ---------------------------------------------------------------------------
// Types without metadata: `param_null`, `super_null` and `generic_read`
// ---------------------------------------------------------------------------

/// The AST of `m` with its parameters (types `tys`) and no body.
fn bare_method(
    m: MethodId,
    kind: MethodKind,
    access: AccessFlags,
    ret: JType,
    tys: &[JType],
) -> MethodAst {
    let mut out = MethodAst::new(m, kind, access, ret);
    for ty in tys {
        let local = out.body.add_local(LocalDecl::param(ty.clone())).unwrap();
        out.params.push(JParam {
            local,
            annotations: Vec::new(),
        });
    }
    out
}

fn param_null(m: &MethodAst, i: usize) -> Option<KNull> {
    let d = m.body.local(m.params[i].local)?;
    d.kotlin.as_ref().map(|k| k.null)
}

#[test]
fn values_only_ever_passed_non_null_print_with_non_null_types() {
    with_fixture_plan("lambdas", "", |program, plan, planned, sigs| {
        // `fun runnable(name: String): Runnable = Runnable { println(name) }`: the d8 class
        // `LambdasKt$10` captures `name` and passes it to `runnable$lambda$0`.
        let top = tid(program, "Lfx/kotlin/lambdas/LambdasKt;");
        let lambda = tid(program, "Lfx/kotlin/lambdas/LambdasKt$10;");
        let str_ty = JType::class(tid(program, "Ljava/lang/String;"));
        let creator = mid(
            program,
            "Lfx/kotlin/lambdas/LambdasKt;->runnable(Ljava/lang/String;)Ljava/lang/Runnable;",
        );
        let helper = mid(
            program,
            "Lfx/kotlin/lambdas/LambdasKt;->runnable$lambda$0(Ljava/lang/String;)V",
        );
        let ctor = mid(
            program,
            "Lfx/kotlin/lambdas/LambdasKt$10;-><init>(Ljava/lang/String;)V",
        );
        let run = mid(program, "Lfx/kotlin/lambdas/LambdasKt$10;->run()V");
        let field = program.class(lambda).unwrap().fields[0].id;
        let (top_id, lambda_id) = (
            program.class_id(top).unwrap(),
            program.class_id(lambda).unwrap(),
        );

        let legalised = |known: &[MethodId]| {
            let mut methods: Vec<MethodFacts> = known
                .iter()
                .map(|&m| infer_facts(program, &sigs, &planned, m))
                .collect();
            MethodFacts::sort(&mut methods);
            let mut top_cls = ClassAst::new(top_id, top, AccessFlags::PUBLIC);
            top_cls.members.push(MemberAst::Method(bare_method(
                helper,
                MethodKind::Static,
                AccessFlags::STATIC,
                JType::VOID,
                std::slice::from_ref(&str_ty),
            )));
            let mut lambda_cls = ClassAst::new(lambda_id, lambda, AccessFlags::PUBLIC);
            lambda_cls.members.push(MemberAst::Field(FieldAst::new(
                field,
                AccessFlags::PUBLIC | AccessFlags::FINAL,
                str_ty.clone(),
            )));
            lambda_cls.members.push(MemberAst::Method(bare_method(
                ctor,
                MethodKind::Constructor,
                AccessFlags::PUBLIC,
                JType::VOID,
                std::slice::from_ref(&str_ty),
            )));
            let mut unit = UnitAst::new(top_id, vec![top_cls, lambda_cls]);
            let facts = UnitFacts {
                program,
                plan: &plan,
                sigs: &sigs,
                unit: plan.unit_of(top_id).unwrap(),
                methods: &methods,
                lift_other: &no_lift,
            };
            let mut fuel = Fuel::new(1_000_000);
            let _ = run_legalise_with(&mut unit, &facts, legalise(), &mut fuel);
            let non_null = |m| param_null(unit.method(m).unwrap().1, 0) == Some(KNull::NotNull);
            let MemberAst::Field(f) = &unit.classes[1].members[0] else {
                panic!("the capture");
            };
            (non_null(helper), non_null(ctor), f.kotlin_non_null)
        };
        assert_eq!(legalised(&[creator, helper, ctor, run]), (true, true, true));
        // Without the code that creates the lambda, nothing says what it captures.
        assert_eq!(legalised(&[helper, ctor, run]), (false, false, false));
    });
}

#[test]
fn a_bridge_without_metadata_takes_the_types_of_the_function_it_overrides() {
    with_fixture_plan("generics", "", |program, plan, planned, sigs| {
        // `class IntToString : Converter<Int, String>`: `convert(Object)` unboxes its argument
        // before anything else, and returns what `convert(Int): String` does.
        let cls = tid(program, "Lfx/kotlin/generics/IntToString;");
        let conv = tid(program, "Lfx/kotlin/generics/Converter;");
        let object = JType::class(program.object_type());
        let str_ty = JType::class(tid(program, "Ljava/lang/String;"));
        let bridge = mid(
            program,
            "Lfx/kotlin/generics/IntToString;->convert(Ljava/lang/Object;)Ljava/lang/Object;",
        );
        let id = program.class_id(cls).unwrap();
        let methods = vec![infer_facts(program, &sigs, &planned, bridge)];
        let legalised = |arg: KType| {
            let mut c = ClassAst::new(id, cls, AccessFlags::PUBLIC);
            let mut k = KotlinClassDecl::new(KClassKind::Class);
            let mut sup = KType::not_null(JType::class(conv));
            sup.args = vec![
                KTypeArg::Type(arg),
                KTypeArg::Type(KType::not_null(str_ty.clone())),
            ];
            k.supertypes.push(sup);
            c.kotlin = Some(Box::new(k));
            c.members.push(MemberAst::Method(bare_method(
                bridge,
                MethodKind::Instance,
                AccessFlags::PUBLIC | AccessFlags::BRIDGE,
                str_ty.clone(),
                std::slice::from_ref(&object),
            )));
            let mut unit = UnitAst::new(id, vec![c]);
            let facts = UnitFacts {
                program,
                plan: &plan,
                sigs: &sigs,
                unit: plan.unit_of(id).unwrap(),
                methods: &methods,
                lift_other: &no_lift,
            };
            let mut fuel = Fuel::new(1_000_000);
            let _ = run_legalise_with(&mut unit, &facts, legalise(), &mut fuel);
            let m = unit.method(bridge).unwrap().1;
            (param_null(m, 0), m.kotlin_ret_non_null)
        };
        assert_eq!(
            legalised(KType::not_null(JType::INT)),
            (Some(KNull::NotNull), true)
        );
        // `Converter<Int?, String>` hands it `null`: the parameter stays nullable.
        assert_eq!(legalised(KType::nullable(JType::INT)), (None, true));
    });
}

#[test]
fn casts_of_generic_reads_give_way_to_the_type_the_declaration_names() {
    with_fixture_plan("generics", "", |program, plan, _planned, sigs| {
        let facade = tid(program, "Lfx/kotlin/generics/GenericsKt;");
        let id = program.class_id(facade).unwrap();
        let list = JType::class(tid(program, "Ljava/util/List;"));
        let object = JType::class(program.object_type());
        let host = mid(
            program,
            "Lfx/kotlin/generics/GenericsKt;->useAll()Ljava/lang/String;",
        );
        // `fun sizeOfAny(xs: List<*>): Int`
        let size_of = mid(
            program,
            "Lfx/kotlin/generics/GenericsKt;->sizeOfAny(Ljava/util/List;)I",
        );
        let get = mid(program, "Ljava/util/List;->get(I)Ljava/lang/Object;");
        let call = |recv: Option<Expr>, m: MethodId, args: Vec<Expr>, ty: &JType| {
            Expr::synth(
                ExprKind::Call {
                    kind: if recv.is_some() {
                        InvokeKind::Virtual
                    } else {
                        InvokeKind::Static
                    },
                    recv: recv.map(Box::new),
                    target: InvokeTarget::Method(m),
                    type_args: Vec::new(),
                    args,
                },
                ty.clone(),
            )
        };
        let cast = |ty: &JType, e: Expr| {
            Expr::synth(
                ExprKind::Cast {
                    ty: ty.clone(),
                    e: Box::new(e),
                },
                ty.clone(),
            )
        };
        let mut body = Body::new();
        let mut local = |ty: &JType| {
            let mut d = LocalDecl::var(ty.clone());
            d.kotlin = Some(KLocal {
                ty: KType::not_null(ty.clone()),
                null: KNull::NotNull,
                explicit_type: true,
            });
            body.add_local(d).unwrap()
        };
        let (list_local, item) = (local(&list), local(&object));
        let sized = |arg: Expr| Stmt::Expr(call(None, size_of, vec![arg], &JType::INT));
        body.stmts = vec![
            // `sizeOfAny(xs.get(0) as List?)`
            sized(cast(
                &list,
                call(
                    Some(Expr::local(list_local, list.clone())),
                    get,
                    vec![Expr::lit(Literal::Int(0), JType::INT)],
                    &object,
                ),
            )),
            // `for (x in xs) sizeOfAny(x as List?)`
            Stmt::ForEach {
                var: item,
                iter: Expr::local(list_local, list.clone()),
                body: vec![sized(cast(&list, Expr::local(item, object.clone())))],
                label: None,
            },
        ];
        body.locals[item.index()].kotlin = None;
        let mut method = MethodAst::new(host, MethodKind::Static, AccessFlags::STATIC, JType::VOID);
        method.body = body;
        let mut class = ClassAst::new(id, facade, AccessFlags::PUBLIC);
        class.members.push(MemberAst::Method(method));
        let mut unit = UnitAst::new(id, vec![class]);
        let facts = UnitFacts {
            program,
            plan: &plan,
            sigs: &sigs,
            unit: plan.unit_of(id).unwrap(),
            methods: &[],
            lift_other: &no_lift,
        };
        let mut fuel = Fuel::new(1_000_000);
        let _ = run_legalise_with(&mut unit, &facts, legalise(), &mut fuel);
        let stmts = &unit.method(host).unwrap().1.body.stmts;
        let arg = |s: &Stmt| match s {
            Stmt::Expr(Expr {
                kind: ExprKind::Call { args, .. },
                ..
            }) => args[0].clone(),
            s => panic!("a call, got {s:?}"),
        };

        // `sizeOfAny((xs as List<List<*>>).get(0))`
        let ExprKind::Call { recv: Some(r), .. } = arg(&stmts[0]).kind else {
            panic!("the read without its cast: {:?}", stmts[0]);
        };
        assert!(
            matches!(&r.kind, ExprKind::NotNullCast { ty: JType::Class { args, .. }, .. }
                if *args == [JTypeArg::Type(list.clone())]),
            "{r:?}"
        );
        // `for (x in xs as Iterable<List<*>>) sizeOfAny(x)`
        let Stmt::ForEach { iter, body, .. } = &stmts[1] else {
            panic!("the loop: {:?}", stmts[1]);
        };
        assert!(
            matches!(iter.kind, ExprKind::NotNullCast { .. }),
            "{iter:?}"
        );
        assert!(matches!(arg(&body[0]).kind, ExprKind::Local(l) if l == item));
    });
}

#[test]
fn a_value_of_a_type_parameter_s_type_may_be_null() {
    with_fixture_plan("delegation", ".r8", |program, plan, planned, sigs| {
        // `fun <T> constant(v: T): ReadOnlyProperty<Any?, T>` hands `v` to a class of its own:
        // the metadata's `T` has no `?`, and `v` can be `null`.
        let top = tid(program, "Lfx/kotlin/delegation/DelegationKt;");
        let holder = tid(program, "Lfx/kotlin/delegation/DelegationKt$0;");
        let (top_id, id) = (
            program.class_id(top).unwrap(),
            program.class_id(holder).unwrap(),
        );
        let def = program.class(holder).unwrap();
        let object = JType::class(program.object_type());
        let ctor = mid(
            program,
            "Lfx/kotlin/delegation/DelegationKt$0;-><init>(Ljava/lang/Object;)V",
        );
        let creators = program.xrefs_to_method(ctor).iter().map(|s| s.method);
        let mut methods: Vec<MethodFacts> = creators
            .chain([ctor])
            .map(|m| infer_facts(program, &sigs, &planned, m))
            .collect();
        MethodFacts::sort(&mut methods);
        let mut c = ClassAst::new(id, holder, AccessFlags::PUBLIC);
        c.members.push(MemberAst::Field(FieldAst::new(
            def.fields[0].id,
            AccessFlags::PUBLIC | AccessFlags::FINAL,
            object.clone(),
        )));
        c.members.push(MemberAst::Method(bare_method(
            ctor,
            MethodKind::Constructor,
            AccessFlags::PUBLIC,
            JType::VOID,
            std::slice::from_ref(&object),
        )));
        let top_cls = ClassAst::new(top_id, top, AccessFlags::PUBLIC);
        let mut unit = UnitAst::new(top_id, vec![top_cls, c]);
        let facts = UnitFacts {
            program,
            plan: &plan,
            sigs: &sigs,
            unit: plan.unit_of(top_id).unwrap(),
            methods: &methods,
            lift_other: &no_lift,
        };
        let mut fuel = Fuel::new(1_000_000);
        let _ = run_legalise_with(&mut unit, &facts, legalise(), &mut fuel);
        assert_eq!(param_null(unit.method(ctor).unwrap().1, 0), None);
        let MemberAst::Field(f) = &unit.classes[1].members[0] else {
            panic!("the capture");
        };
        assert!(!f.kotlin_non_null);
    });
}
