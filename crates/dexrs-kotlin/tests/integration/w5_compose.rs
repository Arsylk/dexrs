//! Regression tests for Wave 5 Unit `w5-compose`:
//! - Compose 1.7+ / Kotlin 2.0+ strong-skipping compound `remember` invalidation tests
//! - Compose 1.6 intrinsic `And` also forwarded to a composable call `$changed` slot
//! - Secondary paired `(I)V` / `()V` `startReplaceableGroup` / `endReplaceableGroup`
//! - `k = 3` Compose singleton holder regression & soundness checks.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::print_stdout,
    clippy::print_stderr
)]

use super::common;

use std::path::{Path, PathBuf};
use std::sync::Arc;

use dexrs_ast::{
    ClassAst, ComposeElision, ComposeRole, JType, MemberAst, MethodAst, MethodKind, Stmt, UnitAst,
};
use dexrs_idioms::{Pass, UnitFacts};
use dexrs_ir::{
    BinOp, Cond, ConstValue, FieldTarget, Fuel, InvokeKind, InvokeTarget, IrBuilder, MethodIr,
    MethodMeta, NumKind, Op, Terminator, TypeHint, ValueId,
};
use dexrs_kotlin::{
    KotlinBudgets, KotlinOptions, KotlinPlanned, RuntimeRole, languages, passes, plan,
};
use dexrs_model::{AccessFlags, CodeUnit, MethodId, Program};
use dexrs_types::UnitSignatures;

use common::plan_util;

fn compose_libs() -> Vec<PathBuf> {
    dexrs_testkit::kotlin_fixture_classpath("compose").expect("resolve compose classpath jars")
}

fn clean_compose_dex() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/k3_compose/clean-compose.dex")
}

fn find_method(program: &Program<'_>, class_desc: &str, name: &str) -> MethodId {
    let ty = program
        .symbols()
        .lookup_type(class_desc)
        .unwrap_or_else(|| panic!("class {class_desc} not found"));
    let def = program.class(ty).expect("class def");
    def.methods
        .iter()
        .find(|m| {
            program
                .symbols()
                .get_string(program.symbols().method(m.id).name)
                == Some(name)
        })
        .unwrap_or_else(|| panic!("method {class_desc}->{name} not found"))
        .id
}

fn pass_by_name(name: &str) -> &'static dyn Pass {
    passes()
        .iter()
        .find(|r| r.name() == name)
        .unwrap_or_else(|| panic!("missing pass `{name}`"))
        .pass()
}

/// Helper: runs `composable signature` on `target_mid` using a custom `MethodIr` override and
/// returns `Ok(ComposeElision)` on success or `Err(log_reasons)` on refusal.
fn analyze_custom_ir(
    program: &Program<'_>,
    class_desc: &str,
    method_name: &str,
    build_ir: impl FnOnce(&Program<'_>, &KotlinPlanned, MethodId) -> MethodIr,
) -> Result<ComposeElision, Vec<String>> {
    let opts = KotlinOptions {
        compose_plain: false,
        libraries: compose_libs(),
        budgets: KotlinBudgets::DEFAULT,
        ..KotlinOptions::default()
    };
    let mut fuel = Fuel::new(opts.budgets.plan);
    let real_lift = |m| plan_util::lift_method(program, m);
    let kp = plan(program, &opts, &real_lift, &mut fuel);
    let base_plan = plan_util::build_units(program);
    let ku = languages(&kp, program, base_plan.units(), None, &real_lift, &mut fuel);
    let planned = Arc::new(KotlinPlanned {
        program: kp,
        units: ku,
    });
    let full_plan =
        base_plan.with_kotlin(Arc::clone(&planned) as Arc<dyn dexrs_idioms::KotlinPlan>);

    let mid = find_method(program, class_desc, method_name);
    let custom_ir = build_ir(program, &planned, mid);

    let ty = program.symbols().lookup_type(class_desc).unwrap();
    let cid = program.class_id(ty).unwrap();
    let uid = full_plan.unit_of(cid).unwrap();
    let mut m = MethodAst::new(mid, MethodKind::Static, AccessFlags(0x9), JType::VOID);
    m.body.stmts.push(Stmt::Return(None));
    let mut cls = ClassAst::new(cid, ty, AccessFlags(0x1));
    cls.members.push(MemberAst::Method(m));
    let mut unit = UnitAst::new(cid, vec![cls]);
    let sigs = UnitSignatures::default();
    let custom_lift = |id: MethodId| {
        if id == mid {
            Some(custom_ir.clone())
        } else {
            plan_util::lift_method(program, id)
        }
    };
    let facts = UnitFacts {
        program,
        plan: &full_plan,
        sigs: &sigs,
        methods: &[],
        lift_other: &custom_lift,
        unit: uid,
    };
    let mut pass_fuel = Fuel::new(2_000_000);
    let ok = pass_by_name("composable signature").run(&mut unit, &facts, &mut pass_fuel);
    let (_, ma) = unit.method(mid).unwrap();
    if ok {
        Ok(ma
            .compose
            .as_deref()
            .expect("MethodAst::compose populated")
            .clone())
    } else {
        let reasons = ma
            .kotlin_log
            .iter()
            .filter_map(|(_, l)| match l {
                dexrs_ast::KLog::Refused(r) => Some(r.to_string()),
                dexrs_ast::KLog::Rewrite => None,
            })
            .collect();
        Err(reasons)
    }
}

/// Configuration for building a synthetic Compose 1.7+ strong-skipping compound `remember` test.
struct CompoundCfg {
    /// Parameter slot `j` in word 0 (0..10).
    slot_j: u32,
    /// `ValueId` index in `ir.params` to pass to `composer.changed*(...)`.
    changed_param_idx: usize,
    /// Whether to use `Cond::Gt` (`xor > cmp`) instead of `Cond::Le` (`xor <= cmp`).
    use_gt: bool,
    /// Whether to emit a direct 3-pred `Phi(1, 1, 0)` instead of 2-pred `Phi` via `true_bb`/`false_bb`.
    direct_three_pred_phi: bool,
    /// Optional mask override for `and1` (default `7 << (3*j + 1)`).
    mask1_override: Option<i32>,
    /// Optional xor override (default `3 << (3*j + 1)`).
    xor_override: Option<i32>,
    /// Invert polarity of `mask2_bb` (`Eq -> 0`, `Ne -> 1`).
    invert_mask2: bool,
    /// Inject a stray non-Compose static call inside `changed_bb`.
    inject_user_call_in_changed: bool,
}

impl CompoundCfg {
    fn valid(slot_j: u32, changed_param_idx: usize) -> Self {
        Self {
            slot_j,
            changed_param_idx,
            use_gt: false,
            direct_three_pred_phi: false,
            mask1_override: None,
            xor_override: None,
            invert_mask2: false,
            inject_user_call_in_changed: false,
        }
    }
}

/// Builds a synthetic composable method IR for `CleanComposeKt;->Keys(String, String, String, Composer, int)`
/// (or `RefusedRememberKt;->Defaulted(...)`) containing a Compose 1.7+ strong-skipping compound
/// `remember` invalidation test.
fn build_compound_remember_ir(
    program: &Program<'_>,
    planned: &KotlinPlanned,
    mid: MethodId,
    n_user_params: usize,
    has_default_param: bool,
    cfg: &CompoundCfg,
) -> MethodIr {
    let rt = planned.program.runtime();
    let changed_m = rt
        .methods(RuntimeRole::Changed)
        .into_iter()
        .find(|&m| {
            program
                .symbols()
                .proto_descriptor(program.symbols().method(m).proto)
                == "(Ljava/lang/Object;)Z"
        })
        .expect("Composer.changed(Object)Z");
    let remembered_m = rt.methods(RuntimeRole::RememberedValue)[0];
    let update_rem_m = rt.methods(RuntimeRole::UpdateRememberedValue)[0];
    let get_empty_m = rt.methods(RuntimeRole::GetEmpty)[0];
    let companion_f = program
        .symbols()
        .lookup_type("Landroidx/compose/runtime/Composer;")
        .and_then(|ct| {
            let comp_ty = program
                .symbols()
                .lookup_type("Landroidx/compose/runtime/Composer$Companion;")?;
            program.symbols().lookup_field(ct, "Companion", comp_ty)
        })
        .expect("Composer.Companion");

    let mut b = IrBuilder::new(mid, MethodMeta::default());
    let mut params: Vec<ValueId> = Vec::new();
    for _ in 0..n_user_params {
        params.push(b.new_param(TypeHint::Ref));
    }
    let composer = b.new_param(TypeHint::Ref);
    let dirty = b.new_param(TypeHint::Int32);
    if has_default_param {
        let _def = b.new_param(TypeHint::Int32);
    }

    let shift = 3 * cfg.slot_j + 1;
    let mask1 = cfg.mask1_override.unwrap_or(7i32 << shift);
    let xor_c = cfg.xor_override.unwrap_or(3i32 << shift);
    let mask2 = 3i32 << shift;
    let cmp_c = 2i32 << shift;

    let b_xor = b.new_block(CodeUnit(0));
    let b_changed = b.new_block(CodeUnit(20));
    let b_mask2 = b.new_block(CodeUnit(40));
    let b_true = (!cfg.direct_three_pred_phi).then(|| b.new_block(CodeUnit(60)));
    let b_false = (!cfg.direct_three_pred_phi).then(|| b.new_block(CodeUnit(70)));
    let b_phi = b.new_block(CodeUnit(80));
    let b_empty = b.new_block(CodeUnit(100));
    let b_calc = b.new_block(CodeUnit(120));
    let b_done = b.new_block(CodeUnit(140));
    b.set_entry(b_xor);

    // Block `b_xor`: `((dirty & mask1) ^ xor_c) > cmp_c`
    let c_mask1 = b.new_value(TypeHint::Int32);
    b.push_inst(
        b_xor,
        Op::Const {
            dst: c_mask1,
            value: ConstValue::I32(mask1),
        },
        CodeUnit(0),
    );
    let and1 = b.new_value(TypeHint::Int32);
    b.push_inst(
        b_xor,
        Op::Binary {
            dst: and1,
            op: BinOp::And,
            kind: NumKind::Int,
            lhs: dirty,
            rhs: c_mask1,
        },
        CodeUnit(2),
    );
    let c_xor = b.new_value(TypeHint::Int32);
    b.push_inst(
        b_xor,
        Op::Const {
            dst: c_xor,
            value: ConstValue::I32(xor_c),
        },
        CodeUnit(4),
    );
    let xor_v = b.new_value(TypeHint::Int32);
    b.push_inst(
        b_xor,
        Op::Binary {
            dst: xor_v,
            op: BinOp::Xor,
            kind: NumKind::Int,
            lhs: and1,
            rhs: c_xor,
        },
        CodeUnit(6),
    );
    let c_cmp = b.new_value(TypeHint::Int32);
    b.push_inst(
        b_xor,
        Op::Const {
            dst: c_cmp,
            value: ConstValue::I32(cmp_c),
        },
        CodeUnit(8),
    );
    let c0 = b.new_value(TypeHint::Int32);
    b.push_inst(
        b_xor,
        Op::Const {
            dst: c0,
            value: ConstValue::I32(0),
        },
        CodeUnit(10),
    );
    let c1 = b.new_value(TypeHint::Int32);
    b.push_inst(
        b_xor,
        Op::Const {
            dst: c1,
            value: ConstValue::I32(1),
        },
        CodeUnit(12),
    );
    if cfg.use_gt {
        b.set_term(
            b_xor,
            Terminator::If {
                cond: Cond::Gt,
                lhs: xor_v,
                rhs: Some(c_cmp),
                then_: b_changed,
                else_: b_mask2,
            },
            Some(CodeUnit(14)),
        );
    } else {
        b.set_term(
            b_xor,
            Terminator::If {
                cond: Cond::Le,
                lhs: xor_v,
                rhs: Some(c_cmp),
                then_: b_mask2,
                else_: b_changed,
            },
            Some(CodeUnit(14)),
        );
    }

    // Block `b_changed`: `composer.changed(param)`
    if cfg.inject_user_call_in_changed {
        let user_m = find_method(program, "Lk3/compose/Sink;", "emit");
        let u_args = b.operands(&[params[0]]);
        b.push_inst(
            b_changed,
            Op::Invoke {
                dst: None,
                kind: InvokeKind::Static,
                target: InvokeTarget::Method(user_m),
                args: u_args,
            },
            CodeUnit(20),
        );
    }
    let ch_res = b.new_value(TypeHint::Int32);
    let ch_ops = b.operands(&[composer, params[cfg.changed_param_idx]]);
    b.push_inst(
        b_changed,
        Op::Invoke {
            dst: Some(ch_res),
            kind: InvokeKind::Interface,
            target: InvokeTarget::Method(changed_m),
            args: ch_ops,
        },
        CodeUnit(24),
    );
    let true_target = b_true.unwrap_or(b_phi);
    b.set_term(
        b_changed,
        Terminator::If {
            cond: Cond::Ne,
            lhs: ch_res,
            rhs: None,
            then_: true_target,
            else_: b_mask2,
        },
        Some(CodeUnit(28)),
    );

    // Block `b_mask2`: `(dirty & mask2) == cmp_c`
    let c_mask2 = b.new_value(TypeHint::Int32);
    b.push_inst(
        b_mask2,
        Op::Const {
            dst: c_mask2,
            value: ConstValue::I32(mask2),
        },
        CodeUnit(40),
    );
    let and2 = b.new_value(TypeHint::Int32);
    b.push_inst(
        b_mask2,
        Op::Binary {
            dst: and2,
            op: BinOp::And,
            kind: NumKind::Int,
            lhs: dirty,
            rhs: c_mask2,
        },
        CodeUnit(42),
    );
    let false_target = b_false.unwrap_or(b_phi);
    if cfg.invert_mask2 {
        b.set_term(
            b_mask2,
            Terminator::If {
                cond: Cond::Eq,
                lhs: and2,
                rhs: Some(c_cmp),
                then_: false_target,
                else_: true_target,
            },
            Some(CodeUnit(46)),
        );
    } else {
        b.set_term(
            b_mask2,
            Terminator::If {
                cond: Cond::Ne,
                lhs: and2,
                rhs: Some(c_cmp),
                then_: false_target,
                else_: true_target,
            },
            Some(CodeUnit(46)),
        );
    }

    if let (Some(bt), Some(bf)) = (b_true, b_false) {
        b.set_term(bt, Terminator::Goto(b_phi), Some(CodeUnit(60)));
        b.set_term(bf, Terminator::Goto(b_phi), Some(CodeUnit(70)));
    }

    // Block `b_phi`: `phi = Phi(...)`, `it = composer.rememberedValue()`, `if (phi == 0) empty else calc`
    // Pred order when `direct_three_pred_phi`:
    //   0: `(b_changed, IfTrue)`  -> `1`
    //   1: `(b_mask2, IfTrue)`    -> `0` (for `Cond::Ne` -> `false_target`)
    //   2: `(b_mask2, IfFalse)`   -> `1` (for `Cond::Ne` -> `true_target`)
    let phi_v = b.new_value(TypeHint::Int32);
    let phi_ops = if cfg.direct_three_pred_phi {
        b.operands(&[c1, c0, c1])
    } else {
        b.operands(&[c1, c0])
    };
    b.push_inst(
        b_phi,
        Op::Phi {
            dst: phi_v,
            args: phi_ops,
        },
        CodeUnit(80),
    );
    let it_v = b.new_value(TypeHint::Ref);
    let rem_ops = b.operands(&[composer]);
    b.push_inst(
        b_phi,
        Op::Invoke {
            dst: Some(it_v),
            kind: InvokeKind::Interface,
            target: InvokeTarget::Method(remembered_m),
            args: rem_ops,
        },
        CodeUnit(84),
    );
    b.set_term(
        b_phi,
        Terminator::If {
            cond: Cond::Eq,
            lhs: phi_v,
            rhs: None,
            then_: b_empty,
            else_: b_calc,
        },
        Some(CodeUnit(88)),
    );

    // Block `b_empty`: `if (it == Composer.Companion.getEmpty()) calc else done`
    let comp_v = b.new_value(TypeHint::Ref);
    b.push_inst(
        b_empty,
        Op::StaticGet {
            dst: comp_v,
            kind: dexrs_ir::ElemKind::Object,
            field: FieldTarget::Field(companion_f),
        },
        CodeUnit(100),
    );
    let empty_v = b.new_value(TypeHint::Ref);
    let ge_ops = b.operands(&[comp_v]);
    b.push_inst(
        b_empty,
        Op::Invoke {
            dst: Some(empty_v),
            kind: InvokeKind::Virtual,
            target: InvokeTarget::Method(get_empty_m),
            args: ge_ops,
        },
        CodeUnit(104),
    );
    b.set_term(
        b_empty,
        Terminator::If {
            cond: Cond::Eq,
            lhs: it_v,
            rhs: Some(empty_v),
            then_: b_calc,
            else_: b_done,
        },
        Some(CodeUnit(108)),
    );

    // Block `b_calc`: `composer.updateRememberedValue(params[0])`
    let upd_ops = b.operands(&[composer, params[0]]);
    b.push_inst(
        b_calc,
        Op::Invoke {
            dst: None,
            kind: InvokeKind::Interface,
            target: InvokeTarget::Method(update_rem_m),
            args: upd_ops,
        },
        CodeUnit(120),
    );
    b.set_term(b_calc, Terminator::Goto(b_done), Some(CodeUnit(124)));

    // Block `b_done`: return
    b.set_term(b_done, Terminator::Return(None), Some(CodeUnit(140)));

    b.finish().expect("finish compound remember IR")
}

// ---------------------------------------------------------------------------
// 1. Compose 1.7+ strong-skipping compound `remember` invalidation tests
// ---------------------------------------------------------------------------

#[test]
fn strong_skipping_compound_remember_accepts_2pred_and_3pred_forms() {
    plan_util::with_program(&clean_compose_dex(), |program| {
        // 1a. 2-pred Phi via `true_bb` (2 preds) + `false_bb`, `Cond::Le`, slot 0 (`0xE`, `6`, `4`).
        let el0 = analyze_custom_ir(
            program,
            "Lk3/compose/CleanComposeKt;",
            "Keys",
            |p, kp, m| build_compound_remember_ir(p, kp, m, 3, false, &CompoundCfg::valid(0, 0)),
        )
        .expect("2-pred compound remember on slot 0 must succeed");
        assert!(
            el0.deleted_insts
                .iter()
                .any(|&(_, r)| r == ComposeRole::RememberParam { slot: 0 }),
            "expected RememberParam {{ slot: 0 }}, got {:?}",
            el0.deleted_insts
        );
        assert!(
            el0.deleted_insts
                .iter()
                .any(|&(_, r)| r == ComposeRole::Changed),
            "expected Changed role on inner composer.changed(param)"
        );

        // 1b. Direct 3-pred Phi(1, 1, 0), `Cond::Gt`, slot 1 (`0x70`, `0x30`, `0x20`).
        let mut cfg1 = CompoundCfg::valid(1, 1);
        cfg1.use_gt = true;
        cfg1.direct_three_pred_phi = true;
        let el1 = analyze_custom_ir(
            program,
            "Lk3/compose/CleanComposeKt;",
            "Keys",
            |p, kp, m| build_compound_remember_ir(p, kp, m, 3, false, &cfg1),
        )
        .expect("3-pred compound remember on slot 1 must succeed");
        assert!(
            el1.deleted_insts
                .iter()
                .any(|&(_, r)| r == ComposeRole::RememberParam { slot: 1 }),
            "expected RememberParam {{ slot: 1 }}, got {:?}",
            el1.deleted_insts
        );
    });
}

#[test]
fn strong_skipping_compound_remember_rejects_mismatched_param_masks_polarity_and_side_effects() {
    plan_util::with_program(&clean_compose_dex(), |program| {
        // Mismatched param: mask tests slot 0, but `changed()` tests param 1!
        let err_param = analyze_custom_ir(
            program,
            "Lk3/compose/CleanComposeKt;",
            "Keys",
            |p, kp, m| build_compound_remember_ir(p, kp, m, 3, false, &CompoundCfg::valid(0, 1)),
        )
        .expect_err("mismatched param in changed() must be refused");
        assert!(
            err_param.iter().any(|r| r.contains("compose: remember:")),
            "unexpected refusal: {err_param:?}"
        );

        // Wrong `and1` mask (`0xC` instead of `0xE`).
        let mut bad_mask = CompoundCfg::valid(0, 0);
        bad_mask.mask1_override = Some(0xC);
        assert!(
            analyze_custom_ir(
                program,
                "Lk3/compose/CleanComposeKt;",
                "Keys",
                |p, kp, m| { build_compound_remember_ir(p, kp, m, 3, false, &bad_mask) }
            )
            .is_err(),
            "wrong mask1 must be refused"
        );

        // Wrong `xor` constant (`4` instead of `6`).
        let mut bad_xor = CompoundCfg::valid(0, 0);
        bad_xor.xor_override = Some(4);
        assert!(
            analyze_custom_ir(
                program,
                "Lk3/compose/CleanComposeKt;",
                "Keys",
                |p, kp, m| { build_compound_remember_ir(p, kp, m, 3, false, &bad_xor) }
            )
            .is_err(),
            "wrong xor constant must be refused"
        );

        // Inverted polarity on `mask2_bb`.
        let mut inv = CompoundCfg::valid(0, 0);
        inv.invert_mask2 = true;
        assert!(
            analyze_custom_ir(
                program,
                "Lk3/compose/CleanComposeKt;",
                "Keys",
                |p, kp, m| { build_compound_remember_ir(p, kp, m, 3, false, &inv) }
            )
            .is_err(),
            "inverted polarity must be refused"
        );

        // User side-effect call inside `changed_bb`.
        let mut side_fx = CompoundCfg::valid(0, 0);
        side_fx.inject_user_call_in_changed = true;
        assert!(
            analyze_custom_ir(
                program,
                "Lk3/compose/CleanComposeKt;",
                "Keys",
                |p, kp, m| { build_compound_remember_ir(p, kp, m, 3, false, &side_fx) }
            )
            .is_err(),
            "user call in changed_bb must be refused"
        );

        // Defaulted parameter in compound test (`RefusedRememberKt.Defaulted` param 0 has default!).
        let err_def = analyze_custom_ir(
            program,
            "Lk3/compose/RefusedRememberKt;",
            "Defaulted",
            |p, kp, m| build_compound_remember_ir(p, kp, m, 1, true, &CompoundCfg::valid(0, 0)),
        )
        .expect_err("defaulted parameter must stay strictly refused");
        assert!(
            err_def
                .iter()
                .any(|r| r.contains("compose: remember: defaulted parameter")),
            "expected defaulted parameter refusal, got {err_def:?}"
        );
    });
}

// ---------------------------------------------------------------------------
// 2. Secondary `startReplaceableGroup` / `endReplaceableGroup` pairing
// ---------------------------------------------------------------------------

#[test]
fn secondary_replaceable_group_pairs_balanced_and_rejects_unpaired_or_non_const() {
    plan_util::with_program(&clean_compose_dex(), |program| {
        // Pick a `(I)V` and `()V` on `Composer` from `clean-compose.dex` (`startReplaceGroup` and
        // `endReplaceGroup`) and verify balanced vs unpaired vs non-constant key behavior.
        let run_group = |balanced: bool, const_key: bool| {
            analyze_custom_ir(
                program,
                "Lk3/compose/CleanComposeKt;",
                "Keys",
                |p, kp, mid| {
                    let rt = kp.program.runtime();
                    let start_m = rt.methods(RuntimeRole::StartReplaceGroup)[0];
                    let end_m = rt.methods(RuntimeRole::EndReplaceGroup)[0];
                    let _ = p;

                    let mut b = IrBuilder::new(mid, MethodMeta::default());
                    let _p0 = b.new_param(TypeHint::Ref);
                    let _p1 = b.new_param(TypeHint::Ref);
                    let _p2 = b.new_param(TypeHint::Ref);
                    let composer = b.new_param(TypeHint::Ref);
                    let dirty = b.new_param(TypeHint::Int32);

                    let b0 = b.new_block(CodeUnit(0));
                    b.set_entry(b0);
                    let key_v = if const_key {
                        let k = b.new_value(TypeHint::Int32);
                        b.push_inst(
                            b0,
                            Op::Const {
                                dst: k,
                                value: ConstValue::I32(12345),
                            },
                            CodeUnit(0),
                        );
                        k
                    } else {
                        dirty
                    };
                    let s_ops = b.operands(&[composer, key_v]);
                    b.push_inst(
                        b0,
                        Op::Invoke {
                            dst: None,
                            kind: InvokeKind::Interface,
                            target: InvokeTarget::Method(start_m),
                            args: s_ops,
                        },
                        CodeUnit(4),
                    );
                    if balanced {
                        let e_ops = b.operands(&[composer]);
                        b.push_inst(
                            b0,
                            Op::Invoke {
                                dst: None,
                                kind: InvokeKind::Interface,
                                target: InvokeTarget::Method(end_m),
                                args: e_ops,
                            },
                            CodeUnit(8),
                        );
                    }
                    b.set_term(b0, Terminator::Return(None), Some(CodeUnit(12)));
                    b.finish().expect("finish group IR")
                },
            )
        };

        let ok = run_group(true, true).expect("balanced const replace group must pass");
        assert!(
            ok.deleted_insts
                .iter()
                .any(|&(_, r)| r == ComposeRole::StartReplaceGroup)
        );
        assert!(
            ok.deleted_insts
                .iter()
                .any(|&(_, r)| r == ComposeRole::EndReplaceGroup)
        );
        assert!(
            run_group(false, true).is_err(),
            "unpaired startReplaceGroup must be refused"
        );
        assert!(
            run_group(true, false).is_err(),
            "non-constant startReplaceGroup key must be refused"
        );
    });
}

// ---------------------------------------------------------------------------
// 3. Compose 1.7+ strong-skipping unstable-parameter 4-arm `remember` test
//    `((dirty & (7 << s)) == (2 << s)) || ((dirty & (4 << s)) != 0 && c.changed*(param))`
// ---------------------------------------------------------------------------

fn build_unstable_compound_remember_ir(
    program: &Program<'_>,
    planned: &KotlinPlanned,
    mid: MethodId,
    slot_j: u32,
    changed_param_idx: usize,
    bit2_mask_override: Option<i32>,
) -> MethodIr {
    let rt = planned.program.runtime();
    let changed_inst_m = rt
        .methods(RuntimeRole::ChangedInstance)
        .into_iter()
        .next()
        .or_else(|| {
            rt.methods(RuntimeRole::Changed).into_iter().find(|&m| {
                program
                    .symbols()
                    .proto_descriptor(program.symbols().method(m).proto)
                    == "(Ljava/lang/Object;)Z"
            })
        })
        .expect("changedInstance or changed(Object)Z");
    let remembered_m = rt.methods(RuntimeRole::RememberedValue)[0];
    let update_rem_m = rt.methods(RuntimeRole::UpdateRememberedValue)[0];
    let get_empty_m = rt.methods(RuntimeRole::GetEmpty)[0];
    let companion_f = program
        .symbols()
        .lookup_type("Landroidx/compose/runtime/Composer;")
        .and_then(|ct| {
            let comp_ty = program
                .symbols()
                .lookup_type("Landroidx/compose/runtime/Composer$Companion;")?;
            program.symbols().lookup_field(ct, "Companion", comp_ty)
        })
        .expect("Composer.Companion");

    let mut b = IrBuilder::new(mid, MethodMeta::default());
    let p0 = b.new_param(TypeHint::Ref);
    let p1 = b.new_param(TypeHint::Ref);
    let p2 = b.new_param(TypeHint::Ref);
    let params = [p0, p1, p2];
    let composer = b.new_param(TypeHint::Ref);
    let dirty = b.new_param(TypeHint::Int32);

    let shift = 3 * slot_j + 1;
    let mask1 = 7i32 << shift;
    let cmp1 = 2i32 << shift;
    let bit2_mask = bit2_mask_override.unwrap_or(4i32 << shift);

    let b_m1 = b.new_block(CodeUnit(0));
    let b_bit2 = b.new_block(CodeUnit(20));
    let b_ch = b.new_block(CodeUnit(40));
    let b_true = b.new_block(CodeUnit(60));
    let b_false = b.new_block(CodeUnit(70));
    let b_phi = b.new_block(CodeUnit(80));
    let b_empty = b.new_block(CodeUnit(100));
    let b_calc = b.new_block(CodeUnit(120));
    let b_done = b.new_block(CodeUnit(140));
    b.set_entry(b_m1);

    // Block `b_m1`: `(dirty & mask1) == cmp1` -> `b_true`, else `b_bit2`
    let c_m1 = b.new_value(TypeHint::Int32);
    b.push_inst(
        b_m1,
        Op::Const {
            dst: c_m1,
            value: ConstValue::I32(mask1),
        },
        CodeUnit(0),
    );
    let and1 = b.new_value(TypeHint::Int32);
    b.push_inst(
        b_m1,
        Op::Binary {
            dst: and1,
            op: BinOp::And,
            kind: NumKind::Int,
            lhs: dirty,
            rhs: c_m1,
        },
        CodeUnit(2),
    );
    let c_cmp1 = b.new_value(TypeHint::Int32);
    b.push_inst(
        b_m1,
        Op::Const {
            dst: c_cmp1,
            value: ConstValue::I32(cmp1),
        },
        CodeUnit(4),
    );
    let c0 = b.new_value(TypeHint::Int32);
    b.push_inst(
        b_m1,
        Op::Const {
            dst: c0,
            value: ConstValue::I32(0),
        },
        CodeUnit(6),
    );
    let c1 = b.new_value(TypeHint::Int32);
    b.push_inst(
        b_m1,
        Op::Const {
            dst: c1,
            value: ConstValue::I32(1),
        },
        CodeUnit(8),
    );
    b.set_term(
        b_m1,
        Terminator::If {
            cond: Cond::Eq,
            lhs: and1,
            rhs: Some(c_cmp1),
            then_: b_true,
            else_: b_bit2,
        },
        Some(CodeUnit(10)),
    );

    // Block `b_bit2`: `(dirty & bit2_mask) != 0` -> `b_ch`, else `b_false`
    let c_b2 = b.new_value(TypeHint::Int32);
    b.push_inst(
        b_bit2,
        Op::Const {
            dst: c_b2,
            value: ConstValue::I32(bit2_mask),
        },
        CodeUnit(20),
    );
    let and2 = b.new_value(TypeHint::Int32);
    b.push_inst(
        b_bit2,
        Op::Binary {
            dst: and2,
            op: BinOp::And,
            kind: NumKind::Int,
            lhs: dirty,
            rhs: c_b2,
        },
        CodeUnit(22),
    );
    b.set_term(
        b_bit2,
        Terminator::If {
            cond: Cond::Ne,
            lhs: and2,
            rhs: None,
            then_: b_ch,
            else_: b_false,
        },
        Some(CodeUnit(24)),
    );

    // Block `b_ch`: `composer.changedInstance(param)` -> `b_true`, else `b_false`
    let ch_v = b.new_value(TypeHint::Int32);
    let ch_ops = b.operands(&[composer, params[changed_param_idx]]);
    b.push_inst(
        b_ch,
        Op::Invoke {
            dst: Some(ch_v),
            kind: InvokeKind::Interface,
            target: InvokeTarget::Method(changed_inst_m),
            args: ch_ops,
        },
        CodeUnit(40),
    );
    b.set_term(
        b_ch,
        Terminator::If {
            cond: Cond::Ne,
            lhs: ch_v,
            rhs: None,
            then_: b_true,
            else_: b_false,
        },
        Some(CodeUnit(44)),
    );

    b.set_term(b_true, Terminator::Goto(b_phi), Some(CodeUnit(60)));
    b.set_term(b_false, Terminator::Goto(b_phi), Some(CodeUnit(70)));

    let phi_v = b.new_value(TypeHint::Int32);
    let phi_ops = b.operands(&[c1, c0]);
    b.push_inst(
        b_phi,
        Op::Phi {
            dst: phi_v,
            args: phi_ops,
        },
        CodeUnit(80),
    );
    let it_v = b.new_value(TypeHint::Ref);
    let rem_ops = b.operands(&[composer]);
    b.push_inst(
        b_phi,
        Op::Invoke {
            dst: Some(it_v),
            kind: InvokeKind::Interface,
            target: InvokeTarget::Method(remembered_m),
            args: rem_ops,
        },
        CodeUnit(84),
    );
    b.set_term(
        b_phi,
        Terminator::If {
            cond: Cond::Eq,
            lhs: phi_v,
            rhs: None,
            then_: b_empty,
            else_: b_calc,
        },
        Some(CodeUnit(88)),
    );

    let comp_v = b.new_value(TypeHint::Ref);
    b.push_inst(
        b_empty,
        Op::StaticGet {
            dst: comp_v,
            kind: dexrs_ir::ElemKind::Object,
            field: FieldTarget::Field(companion_f),
        },
        CodeUnit(100),
    );
    let empty_v = b.new_value(TypeHint::Ref);
    let ge_ops = b.operands(&[comp_v]);
    b.push_inst(
        b_empty,
        Op::Invoke {
            dst: Some(empty_v),
            kind: InvokeKind::Virtual,
            target: InvokeTarget::Method(get_empty_m),
            args: ge_ops,
        },
        CodeUnit(104),
    );
    b.set_term(
        b_empty,
        Terminator::If {
            cond: Cond::Eq,
            lhs: it_v,
            rhs: Some(empty_v),
            then_: b_calc,
            else_: b_done,
        },
        Some(CodeUnit(108)),
    );

    let upd_ops = b.operands(&[composer, p0]);
    b.push_inst(
        b_calc,
        Op::Invoke {
            dst: None,
            kind: InvokeKind::Interface,
            target: InvokeTarget::Method(update_rem_m),
            args: upd_ops,
        },
        CodeUnit(120),
    );
    b.set_term(b_calc, Terminator::Goto(b_done), Some(CodeUnit(124)));
    b.set_term(b_done, Terminator::Return(None), Some(CodeUnit(140)));
    b.finish().expect("finish unstable compound IR")
}

#[test]
fn strong_skipping_unstable_compound_remember_accepts_valid_and_rejects_mismatched() {
    plan_util::with_program(&clean_compose_dex(), |program| {
        let el = analyze_custom_ir(
            program,
            "Lk3/compose/CleanComposeKt;",
            "Keys",
            |p, kp, m| build_unstable_compound_remember_ir(p, kp, m, 0, 0, None),
        )
        .expect("unstable compound remember on slot 0 must succeed");
        assert!(
            el.deleted_insts
                .iter()
                .any(|&(_, r)| r == ComposeRole::RememberParam { slot: 0 }),
            "expected RememberParam {{ slot: 0 }}, got {:?}",
            el.deleted_insts
        );

        // Wrong `changedInstance` parameter (param 1 for slot 0).
        assert!(
            analyze_custom_ir(
                program,
                "Lk3/compose/CleanComposeKt;",
                "Keys",
                |p, kp, m| { build_unstable_compound_remember_ir(p, kp, m, 0, 1, None) }
            )
            .is_err(),
            "mismatched param in unstable compound test must be refused"
        );

        // Wrong bit2 mask (`4` instead of `8`).
        assert!(
            analyze_custom_ir(
                program,
                "Lk3/compose/CleanComposeKt;",
                "Keys",
                |p, kp, m| { build_unstable_compound_remember_ir(p, kp, m, 0, 0, Some(4)) }
            )
            .is_err(),
            "wrong bit2 mask in unstable compound test must be refused"
        );
    });
}

#[test]
fn strong_skipping_refuses_unsafe_downcast_adapter_and_catch_on_mask_blocks() {
    plan_util::with_program(&clean_compose_dex(), |program| {
        // 1. Unsafe narrowing `CheckCast` adapter (String -> Integer) inside `changed_bb` must be
        //    refused (cannot throw ClassCastException after elision).
        let res = analyze_custom_ir(
            program,
            "Lk3/compose/CleanComposeKt;",
            "Keys",
            |p, kp, mid| {
                let mut ir = build_unstable_compound_remember_ir(p, kp, mid, 0, 0, None);
                let int_box_ty = p
                    .symbols()
                    .lookup_type("Ljava/lang/Integer;")
                    .unwrap_or_else(|| {
                        p.symbols()
                            .lookup_type("Landroidx/compose/runtime/Composer;")
                            .unwrap()
                    });
                // Find `changed*(p0)` in `b_ch` (block 2) and wrap `p0` in a narrowing `CheckCast`.
                let ch_blk_idx = 2usize;
                let p0 = ir.params[0];
                let cast_dst = ValueId(u32::try_from(ir.values.len()).unwrap());
                let cast_ii = dexrs_ir::InstId(u32::try_from(ir.insts.len()).unwrap());
                ir.values.push(dexrs_ir::Value {
                    hint: TypeHint::Exact(int_box_ty),
                    def: dexrs_ir::Def::Inst(cast_ii),
                });
                ir.insts.push(dexrs_ir::Inst {
                    op: Op::CheckCast {
                        dst: cast_dst,
                        obj: p0,
                        ty: int_box_ty,
                    },
                    block: dexrs_ir::BlockId(u32::try_from(ch_blk_idx).unwrap()),
                    at: CodeUnit(41),
                });
                // Rewire `changed*(composer, p0)` -> `changed*(composer, cast_dst)`.
                let old_ch_ii = ir.blocks[ch_blk_idx].insts[0];
                if let Op::Invoke { args, .. } = ir.insts[old_ch_ii.index()].op {
                    let start = args.start as usize;
                    ir.operands[start + 1] = cast_dst;
                }
                ir.blocks[ch_blk_idx].insts.insert(0, cast_ii);
                ir
            },
        );
        assert!(
            res.is_err(),
            "narrowing CheckCast adapter in changed_bb must be refused, got {res:?}"
        );

        // 2. Non-empty catch list on `m1_blk` (block 0) must be refused.
        let res_catch = analyze_custom_ir(
            program,
            "Lk3/compose/CleanComposeKt;",
            "Keys",
            |p, kp, mid| {
                let mut ir = build_unstable_compound_remember_ir(p, kp, mid, 0, 0, None);
                ir.blocks[0].catches.push(dexrs_ir::Catch {
                    ty: None,
                    handler: dexrs_ir::BlockId(8),
                });
                ir
            },
        );
        assert!(
            res_catch.is_err(),
            "catch handler on m1_blk in strong-skipping test must be refused"
        );
    });
}
