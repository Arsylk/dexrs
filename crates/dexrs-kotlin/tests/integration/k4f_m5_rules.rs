//! Positive and negative unit tests for every M5 coroutine fallback rule and K4 cleanup:
//! - Parameter-field self-spill & dead-parameter spill-slot reuse vs live parameter mutation;
//! - Tail-call `$default` stub continuation position & dead `dst == None` sentinel deletion vs
//!   invalid completion position / non-exit sentinel comparison;
//! - Non-trailing `Continuation` constructor parameter (null accepted, non-null refused even
//!   when the trailing capture is null);
//! - `languages()` plan-check budget cap at `min(remaining, KotlinBudgets::method)`.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use super::common;

use std::path::PathBuf;

use dexrs_idioms::UnitId;
use dexrs_ir::{
    Cond, ConstValue, ElemKind, Fuel, InvokeKind, InvokeTarget, IrBuilder, MethodMeta, Op,
    Operands, SwitchCase, SwitchTable, Terminator, TypeHint,
};
use dexrs_kotlin::{
    KotlinBudgets, KotlinOptions, PlanCx, RuntimeRole, invert, kir_of, languages, plan,
};
use dexrs_model::{ClassId, CodeUnit, MethodId, Prim};

use common::plan_util;

fn stdlib_jar() -> PathBuf {
    plan_util::kotlin_stdlib_jar().expect("kotlin-stdlib jar required")
}

fn coroutines_jar() -> PathBuf {
    plan_util::coroutines_jar().expect("kotlinx-coroutines jar required")
}

/// Positive + negative tests for suspend-lambda `ParamFieldStore` exactness:
/// - Positive 1: post-dispatch `CheckCast` self-spill (`v = (Object) this.L$0; this.L$0 = v`)
///   inverts cleanly.
/// - Positive 2: dead-parameter spill-slot reuse (`read(this.L$0); this.L$0 = other; return`)
///   where zero remaining reads of `L$0` are reachable from the store inverts cleanly.
/// - Negative 1: modifying `this.L$0 = other` followed by a remaining read of `this.L$0` in the
///   same block refuses with `coroutine: suspend lambda modifies parameter field`.
/// - Negative 2: modifying `this.L$0 = other` inside a loop whose header reads `this.L$0`
///   refuses with `coroutine: suspend lambda modifies parameter field`.
#[test]
fn param_field_store_positive_and_negative() {
    let path = plan_util::fixtures_dir().join("dex/kotlin-coroutinesx.dex");
    let opts = KotlinOptions {
        libraries: vec![stdlib_jar(), coroutines_jar()],
        ..KotlinOptions::default()
    };

    plan_util::with_program(&path, |program| {
        let unit_plan = plan_util::build_units(program);
        let mut fuel = Fuel::new(opts.budgets.plan);
        let lift = |m| plan_util::lift_method(program, m);
        let kp = plan(program, &opts, &lift, &mut fuel);
        let unit_of = |c: ClassId| unit_plan.unit_of(c);
        let all_kt = |_: UnitId| true;
        let symbols = program.symbols();

        // `CoroutinesXKt$launches$2` is a `SuspendLambda` with parameter field `L$0`
        // (`CoroutineScope`) stored by `create`.
        let lam_ty = symbols
            .lookup_type("Lfx/kotlin/coroutinesx/CoroutinesXKt$launches$2;")
            .expect("launches$2");
        let lam_def = program.class(lam_ty).unwrap();
        let inv_m = lam_def
            .methods
            .iter()
            .find(|m| symbols.get_string(symbols.method(m.id).name) == Some("invokeSuspend"))
            .unwrap()
            .id;
        let label_field = lam_def
            .fields
            .iter()
            .find(|f| symbols.get_string(symbols.field(f.id).name) == Some("label"))
            .unwrap()
            .id;
        let param_field = lam_def
            .fields
            .iter()
            .find(|f| symbols.get_string(symbols.field(f.id).name) == Some("L$0"))
            .unwrap()
            .id;
        let obj_ty = program.object_type();
        let ise_ty = symbols
            .lookup_type("Ljava/lang/IllegalStateException;")
            .unwrap();
        let ise_init = symbols
            .lookup_proto_desc("(Ljava/lang/String;)V")
            .and_then(|p| symbols.lookup_method(ise_ty, "<init>", p))
            .unwrap();
        let rbi_str = symbols
            .lookup_string("call to 'resume' before 'invoke' with coroutine")
            .unwrap();

        let make_cx = || {
            PlanCx::new(
                program,
                &kp,
                &all_kt,
                &unit_of,
                None,
                &lift,
                Fuel::new(opts.budgets.method),
            )
        };

        // Helper building a 0-point dispatch skeleton for `inv_m` with customizable `b_start`.
        let build_skeleton = |mode: u8| {
            let mut b = IrBuilder::new(inv_m, MethodMeta::default());
            let b0 = b.new_block(CodeUnit(0));
            let b_def = b.new_block(CodeUnit(10));
            let b_start = b.new_block(CodeUnit(20));
            let p0 = b.new_param(TypeHint::Exact(lam_ty));
            let p1 = b.new_param(TypeHint::Ref);

            let lbl = b.new_value(TypeHint::Prim(Prim::Int));
            b.push_inst(
                b0,
                Op::InstanceGet {
                    dst: lbl,
                    kind: ElemKind::Int,
                    obj: p0,
                    field: label_field,
                },
                CodeUnit(0),
            );
            let sw = b.add_switch_table(SwitchTable {
                cases: vec![SwitchCase {
                    key: 0,
                    target: b_start,
                }],
            });
            b.set_term(
                b0,
                Terminator::Switch {
                    key: lbl,
                    table: sw,
                    default: b_def,
                },
                Some(CodeUnit(2)),
            );

            let ise = b.new_value(TypeHint::Exact(ise_ty));
            let msg = b.new_value(TypeHint::Ref);
            b.push_inst(
                b_def,
                Op::NewInstance {
                    dst: ise,
                    ty: ise_ty,
                },
                CodeUnit(10),
            );
            b.push_inst(
                b_def,
                Op::Const {
                    dst: msg,
                    value: ConstValue::String(rbi_str),
                },
                CodeUnit(12),
            );
            let ops = b.operands(&[ise, msg]);
            b.push_inst(
                b_def,
                Op::Invoke {
                    dst: None,
                    kind: InvokeKind::Direct,
                    target: InvokeTarget::Method(ise_init),
                    args: ops,
                },
                CodeUnit(14),
            );
            b.set_term(b_def, Terminator::Throw(ise), Some(CodeUnit(16)));

            match mode {
                // Positive 1: post-dispatch `CheckCast` self-spill followed by another read.
                0 => {
                    let r1 = b.new_value(TypeHint::Ref);
                    b.push_inst(
                        b_start,
                        Op::InstanceGet {
                            dst: r1,
                            kind: ElemKind::Object,
                            obj: p0,
                            field: param_field,
                        },
                        CodeUnit(20),
                    );
                    let c1 = b.new_value(TypeHint::Exact(obj_ty));
                    b.push_inst(
                        b_start,
                        Op::CheckCast {
                            dst: c1,
                            obj: r1,
                            ty: obj_ty,
                        },
                        CodeUnit(22),
                    );
                    b.push_inst(
                        b_start,
                        Op::InstancePut {
                            kind: ElemKind::Object,
                            obj: p0,
                            field: param_field,
                            value: c1,
                        },
                        CodeUnit(24),
                    );
                    let r2 = b.new_value(TypeHint::Ref);
                    b.push_inst(
                        b_start,
                        Op::InstanceGet {
                            dst: r2,
                            kind: ElemKind::Object,
                            obj: p0,
                            field: param_field,
                        },
                        CodeUnit(26),
                    );
                    b.set_term(b_start, Terminator::Return(Some(r2)), Some(CodeUnit(28)));
                }
                // Positive 2: read `L$0`, then reuse `L$0` as spill slot for `p1`, no later read.
                1 => {
                    let r1 = b.new_value(TypeHint::Ref);
                    b.push_inst(
                        b_start,
                        Op::InstanceGet {
                            dst: r1,
                            kind: ElemKind::Object,
                            obj: p0,
                            field: param_field,
                        },
                        CodeUnit(20),
                    );
                    b.push_inst(
                        b_start,
                        Op::InstancePut {
                            kind: ElemKind::Object,
                            obj: p0,
                            field: param_field,
                            value: p1,
                        },
                        CodeUnit(22),
                    );
                    b.set_term(b_start, Terminator::Return(Some(r1)), Some(CodeUnit(24)));
                }
                // Negative 1: overwrite `L$0 = p1`, then read `L$0` in the same block!
                2 => {
                    b.push_inst(
                        b_start,
                        Op::InstancePut {
                            kind: ElemKind::Object,
                            obj: p0,
                            field: param_field,
                            value: p1,
                        },
                        CodeUnit(20),
                    );
                    let r2 = b.new_value(TypeHint::Ref);
                    b.push_inst(
                        b_start,
                        Op::InstanceGet {
                            dst: r2,
                            kind: ElemKind::Object,
                            obj: p0,
                            field: param_field,
                        },
                        CodeUnit(22),
                    );
                    b.set_term(b_start, Terminator::Return(Some(r2)), Some(CodeUnit(24)));
                }
                // Negative 2: loop reading `L$0` in header and overwriting `L$0 = p1` in body!
                _ => {
                    let b_loop = b.new_block(CodeUnit(30));
                    let b_exit = b.new_block(CodeUnit(40));
                    b.set_term(b_start, Terminator::Goto(b_loop), Some(CodeUnit(20)));
                    let r1 = b.new_value(TypeHint::Ref);
                    b.push_inst(
                        b_loop,
                        Op::InstanceGet {
                            dst: r1,
                            kind: ElemKind::Object,
                            obj: p0,
                            field: param_field,
                        },
                        CodeUnit(30),
                    );
                    b.push_inst(
                        b_loop,
                        Op::InstancePut {
                            kind: ElemKind::Object,
                            obj: p0,
                            field: param_field,
                            value: p1,
                        },
                        CodeUnit(32),
                    );
                    b.set_term(
                        b_loop,
                        Terminator::If {
                            cond: Cond::Eq,
                            lhs: r1,
                            rhs: None,
                            then_: b_exit,
                            else_: b_loop,
                        },
                        Some(CodeUnit(34)),
                    );
                    b.set_term(b_exit, Terminator::Return(Some(r1)), Some(CodeUnit(40)));
                }
            }
            b.finish().unwrap()
        };

        let cx = make_cx();
        assert!(
            invert(&build_skeleton(0), &cx)
                .expect("post-dispatch CheckCast self-spill must invert")
                .is_some()
        );
        assert!(
            invert(&build_skeleton(1), &cx)
                .expect("dead-param spill-slot reuse must invert")
                .is_some()
        );
        let err1 = invert(&build_skeleton(2), &cx)
            .expect_err("modifying L$0 before same-block read must refuse");
        assert_eq!(
            err1.as_str(),
            "coroutine: suspend lambda modifies parameter field"
        );
        let err2 = invert(&build_skeleton(3), &cx)
            .expect_err("modifying L$0 inside loop reading L$0 must refuse");
        assert_eq!(
            err2.as_str(),
            "coroutine: suspend lambda modifies parameter field"
        );
    });
}

/// Positive + negative tests for tail-call `COROUTINE_SUSPENDED` handling:
/// - Positive: tail-call with dead `dst == None` `getCOROUTINE_SUSPENDED()` inverts cleanly and
///   deletes the dead sentinel instruction.
/// - Negative: tail-call whose `getCOROUTINE_SUSPENDED()` is returned directly (not an exit test)
///   is NOT inverted by `invert_tail_call`.
#[test]
fn tail_call_dead_sentinel_positive_and_negative() {
    let path = plan_util::fixtures_dir().join("dex/kotlin-coroutines.dex");
    let opts = KotlinOptions {
        libraries: vec![stdlib_jar()],
        ..KotlinOptions::default()
    };

    plan_util::with_program(&path, |program| {
        let unit_plan = plan_util::build_units(program);
        let mut fuel = Fuel::new(opts.budgets.plan);
        let lift = |m| plan_util::lift_method(program, m);
        let kp = plan(program, &opts, &lift, &mut fuel);
        let unit_of = |c: ClassId| unit_plan.unit_of(c);
        let all_kt = |_: UnitId| true;
        let symbols = program.symbols();

        let kt_ty = symbols
            .lookup_type("Lfx/kotlin/coroutines/CoroutinesKt;")
            .unwrap();
        let kt_def = program.class(kt_ty).unwrap();
        let immediate = kt_def
            .methods
            .iter()
            .find(|m| symbols.get_string(symbols.method(m.id).name) == Some("immediate"))
            .unwrap()
            .id;
        let await_m = kt_def
            .methods
            .iter()
            .find(|m| symbols.get_string(symbols.method(m.id).name) == Some("await"))
            .unwrap()
            .id;
        let get_susp = kp.runtime().methods(RuntimeRole::GetCoroutineSuspended)[0];

        let cx = PlanCx::new(
            program,
            &kp,
            &all_kt,
            &unit_of,
            None,
            &lift,
            Fuel::new(opts.budgets.method),
        );

        let imm_meta = lift(immediate).unwrap().meta;

        // Positive: `r = await(comp); getCOROUTINE_SUSPENDED() [dst=None]; return r`
        {
            let mut b = IrBuilder::new(immediate, imm_meta.clone());
            let b0 = b.new_block(CodeUnit(0));
            let _x = b.new_param(TypeHint::Prim(Prim::Int));
            let comp = b.new_param(TypeHint::Ref);
            let r = b.new_value(TypeHint::Ref);
            let ops = b.operands(&[comp]);
            b.push_inst(
                b0,
                Op::Invoke {
                    dst: Some(r),
                    kind: InvokeKind::Static,
                    target: InvokeTarget::Method(await_m),
                    args: ops,
                },
                CodeUnit(0),
            );
            b.push_inst(
                b0,
                Op::Invoke {
                    dst: None,
                    kind: InvokeKind::Static,
                    target: InvokeTarget::Method(get_susp),
                    args: Operands::EMPTY,
                },
                CodeUnit(4),
            );
            b.set_term(b0, Terminator::Return(Some(r)), Some(CodeUnit(6)));
            let ir = b.finish().unwrap();
            let kir = kir_of(&ir, &cx);
            assert!(
                !kir.verify_failed,
                "kir verify_failed on dead sentinel tail-call"
            );
            assert!(
                kir.inversion.is_some(),
                "dead dst==None sentinel in tail-call must invert"
            );
            assert!(
                !kir.ir.insts.iter().any(|i| matches!(
                    i.op,
                    Op::Invoke { target: InvokeTarget::Method(m), .. } if m == get_susp
                )),
                "dead sentinel must be deleted from inverted IR"
            );
        }

        // Negative: `s = getCOROUTINE_SUSPENDED(); return s` (surviving sentinel value, not dead!)
        {
            let mut b = IrBuilder::new(immediate, imm_meta);
            let b0 = b.new_block(CodeUnit(0));
            let _x = b.new_param(TypeHint::Prim(Prim::Int));
            let _comp = b.new_param(TypeHint::Ref);
            let s = b.new_value(TypeHint::Ref);
            b.push_inst(
                b0,
                Op::Invoke {
                    dst: Some(s),
                    kind: InvokeKind::Static,
                    target: InvokeTarget::Method(get_susp),
                    args: Operands::EMPTY,
                },
                CodeUnit(0),
            );
            b.set_term(b0, Terminator::Return(Some(s)), Some(CodeUnit(4)));
            let ir = b.finish().unwrap();
            let kir = kir_of(&ir, &cx);
            assert!(
                kir.inversion.is_none(),
                "live returned sentinel must NOT be deleted as dead sentinel"
            );
        }
    });
}

/// Positive + negative test for `ctor_completion_arg_index` on a suspend lambda with a
/// non-trailing `Continuation` parameter (using `PlanCx`'s `lift_other` override):
/// - Positive: `<init>(Continuation, Capture)` called with `(null, capture)` inverts cleanly.
/// - Negative: `<init>(Continuation, Capture)` called with `(non_null, null)` refuses with
///   `coroutine: suspend lambda created with non-null completion` (even though the last arg is 0!).
#[test]
fn non_trailing_completion_ctor_positive_and_negative() {
    let path = plan_util::fixtures_dir().join("dex/kotlin-coroutinesx.dex");
    let opts = KotlinOptions {
        libraries: vec![stdlib_jar(), coroutines_jar()],
        ..KotlinOptions::default()
    };

    plan_util::with_program(&path, |program| {
        let unit_plan = plan_util::build_units(program);
        let mut fuel = Fuel::new(opts.budgets.plan);
        let real_lift = |m| plan_util::lift_method(program, m);
        let kp = plan(program, &opts, &real_lift, &mut fuel);
        let unit_of = |c: ClassId| unit_plan.unit_of(c);
        let all_kt = |_: UnitId| true;
        let symbols = program.symbols();

        // `CoroutinesXKt$launches$2` has `<init>(List, Continuation)` created by `launches`.
        let lam_ty = symbols
            .lookup_type("Lfx/kotlin/coroutinesx/CoroutinesXKt$launches$2;")
            .unwrap();
        let lam_def = program.class(lam_ty).unwrap();
        let ctor_m = lam_def
            .methods
            .iter()
            .find(|m| symbols.get_string(symbols.method(m.id).name) == Some("<init>"))
            .unwrap()
            .id;
        let inv_m = lam_def
            .methods
            .iter()
            .find(|m| symbols.get_string(symbols.method(m.id).name) == Some("invokeSuspend"))
            .unwrap()
            .id;
        let creator_m = program
            .xrefs_to_type(lam_ty)
            .iter()
            .find(|s| symbols.method(s.method).class != lam_ty)
            .unwrap()
            .method;
        let super_ctor = real_lift(ctor_m)
            .unwrap()
            .insts
            .iter()
            .find_map(|i| match i.op {
                Op::Invoke {
                    kind: InvokeKind::Direct,
                    target: InvokeTarget::Method(cm),
                    ..
                } if symbols.method(cm).class != lam_ty => Some(cm),
                _ => None,
            })
            .unwrap();

        // Synthesize a constructor IR where `param 1` (FIRST arg, not last!) is passed to
        // `super(2, param1)`, and a creator IR calling `new Lam(arg1, arg2)`.
        let make_swapped_ctor = || {
            let mut b = IrBuilder::new(ctor_m, MethodMeta::default());
            let b0 = b.new_block(CodeUnit(0));
            let p0 = b.new_param(TypeHint::Exact(lam_ty));
            let p1 = b.new_param(TypeHint::Ref); // completion is param 1 (NOT last!)
            let _p2 = b.new_param(TypeHint::Ref); // capture is param 2 (last!)
            let arity = b.new_value(TypeHint::Prim(Prim::Int));
            b.push_inst(
                b0,
                Op::Const {
                    dst: arity,
                    value: ConstValue::I32(2),
                },
                CodeUnit(0),
            );
            let ops = b.operands(&[p0, arity, p1]);
            b.push_inst(
                b0,
                Op::Invoke {
                    dst: None,
                    kind: InvokeKind::Direct,
                    target: InvokeTarget::Method(super_ctor),
                    args: ops,
                },
                CodeUnit(2),
            );
            b.set_term(b0, Terminator::Return(None), Some(CodeUnit(4)));
            b.finish().unwrap()
        };

        let make_creator = |comp_is_null: bool| {
            let mut b = IrBuilder::new(creator_m, MethodMeta::default());
            let b0 = b.new_block(CodeUnit(0));
            let cap = b.new_param(TypeHint::Ref);
            let _k = b.new_param(TypeHint::Ref);
            let obj = b.new_value(TypeHint::Exact(lam_ty));
            let zero = b.new_value(TypeHint::Prim(Prim::Int));
            b.push_inst(
                b0,
                Op::NewInstance {
                    dst: obj,
                    ty: lam_ty,
                },
                CodeUnit(0),
            );
            b.push_inst(
                b0,
                Op::Const {
                    dst: zero,
                    value: ConstValue::I32(0),
                },
                CodeUnit(2),
            );
            let (arg1, arg2) = if comp_is_null {
                (zero, cap) // Positive: completion (arg1) is null, trailing capture (arg2) is non-null!
            } else {
                (cap, zero) // Negative: completion (arg1) is non-null, trailing capture (arg2) is null!
            };
            let ops = b.operands(&[obj, arg1, arg2]);
            b.push_inst(
                b0,
                Op::Invoke {
                    dst: None,
                    kind: InvokeKind::Direct,
                    target: InvokeTarget::Method(ctor_m),
                    args: ops,
                },
                CodeUnit(4),
            );
            b.set_term(b0, Terminator::Return(Some(obj)), Some(CodeUnit(6)));
            b.finish().unwrap()
        };

        let inv_ir = real_lift(inv_m).unwrap();
        let swapped_ctor = make_swapped_ctor();

        // Positive: `(null, cap)` passes null at param 1 (the `super` completion slot).
        let pos_creator = make_creator(true);
        let lift_pos = |m: MethodId| {
            if m == ctor_m {
                Some(swapped_ctor.clone())
            } else if m == creator_m {
                Some(pos_creator.clone())
            } else {
                real_lift(m)
            }
        };
        let cx_pos = PlanCx::new(
            program,
            &kp,
            &all_kt,
            &unit_of,
            None,
            &lift_pos,
            Fuel::new(opts.budgets.method),
        );
        assert!(
            invert(&inv_ir, &cx_pos)
                .expect("null at non-trailing completion slot must invert")
                .is_some()
        );

        // Negative: `(cap, null)` passes non-null at param 1 even though last arg is null!
        let neg_creator = make_creator(false);
        let lift_neg = |m: MethodId| {
            if m == ctor_m {
                Some(swapped_ctor.clone())
            } else if m == creator_m {
                Some(neg_creator.clone())
            } else {
                real_lift(m)
            }
        };
        let cx_neg = PlanCx::new(
            program,
            &kp,
            &all_kt,
            &unit_of,
            None,
            &lift_neg,
            Fuel::new(opts.budgets.method),
        );
        let err = invert(&inv_ir, &cx_neg)
            .expect_err("non-null at non-trailing completion slot must refuse");
        assert_eq!(
            err.as_str(),
            "coroutine: suspend lambda created with non-null completion"
        );
    });
}

/// Positive + negative test for the K4 cleanup capping every plan check in `languages()` at
/// `min(remaining, KotlinBudgets::method)`:
/// - Positive: with default `KotlinBudgets::method`, `CoroutinesKt` plans Kotlin.
/// - Negative: with `KotlinBudgets::method = 1` (and huge `plan` budget), `CoroutinesKt` falls
///   back with `budget` even though the overall plan budget is far from exhausted.
#[test]
fn languages_plan_checks_capped_at_method_budget() {
    let path = plan_util::fixtures_dir().join("dex/kotlin-coroutines.dex");

    plan_util::with_program(&path, |program| {
        let unit_plan = plan_util::build_units(program);
        let lift = |m| plan_util::lift_method(program, m);
        let kt_cid = program
            .class_id(
                program
                    .symbols()
                    .lookup_type("Lfx/kotlin/coroutines/CoroutinesKt;")
                    .unwrap(),
            )
            .unwrap();
        let kt_uid = unit_plan.unit_of(kt_cid).unwrap();

        // Positive: default method budget -> Kotlin.
        let opts_ok = KotlinOptions {
            libraries: vec![stdlib_jar()],
            ..KotlinOptions::default()
        };
        let mut fuel_ok = Fuel::new(opts_ok.budgets.plan);
        let kp_ok = plan(program, &opts_ok, &lift, &mut fuel_ok);
        let ku_ok = languages(
            &kp_ok,
            program,
            unit_plan.units(),
            None,
            &lift,
            &mut fuel_ok,
        );
        assert!(
            ku_ok.is_kotlin_unit(kt_uid),
            "CoroutinesKt must plan Kotlin under default method budget, got {:?}",
            ku_ok.language(kt_uid).map(|l| &l.reasons)
        );

        // Negative: tiny `method = 1`, huge `plan = 200_000_000` -> falls back with `budget`.
        let opts_tiny = KotlinOptions {
            libraries: vec![stdlib_jar()],
            budgets: KotlinBudgets {
                plan: KotlinBudgets::DEFAULT.plan,
                method: 1,
            },
            ..KotlinOptions::default()
        };
        let mut fuel_tiny = Fuel::new(opts_tiny.budgets.plan);
        let kp_tiny = plan(program, &opts_tiny, &lift, &mut fuel_tiny);
        let ku_tiny = languages(
            &kp_tiny,
            program,
            unit_plan.units(),
            None,
            &lift,
            &mut fuel_tiny,
        );
        assert!(
            !ku_tiny.is_kotlin_unit(kt_uid),
            "CoroutinesKt must fall back when method cap is 1"
        );
        assert!(
            ku_tiny
                .language(kt_uid)
                .is_some_and(|l| l.reasons.iter().any(|r| r.as_str() == "budget")),
            "expected `budget` refusal under method cap = 1, got {:?}",
            ku_tiny.language(kt_uid).map(|l| &l.reasons)
        );
        // Overall plan fuel was NOT exhausted (capped per check, not draining the whole plan).
        assert!(fuel_tiny.remaining() > 100_000_000);
    });
}
