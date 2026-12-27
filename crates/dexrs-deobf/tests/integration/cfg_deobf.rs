//! Integration tests for Phase V4 (`cfg-deobf` plugin & IR stage):
//! - Opaque predicate & constant-branch folding (two's-complement sound)
//! - Non-tautology & side-effect preservation negative tests
//! - Switch-dispatcher state-machine unflattening (straight-line, conditional + loop, bridge,
//!   hostile/try-wrapped/multi-use refusal)
//! - Plugin schema, `HookSet` composition with `string-decrypt`, and end-to-end decompiled Java
//!   verification.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    clippy::print_stderr,
    missing_docs
)]

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;

use dexrs_container::{Artifact, Bytes};
use dexrs_decompile::{DecompileOptions, Hooks};
use dexrs_deobf::{
    CFG_ID, CFG_OPTIONS, CFG_PLUGIN, CFG_VERSION, CfgDeobfOptions, ID, PLUGIN, clean_cfg,
};
use dexrs_ir::{
    BinOp, CmpOp, Cond, ConstValue, Fuel, IrBuilder, MethodIr, MethodMeta, NumKind, Op, Operands,
    SwitchCase, SwitchTable, Terminator, TypeHint,
};
use dexrs_model::{ClassSet, CodeUnit, InvokeKind, MethodId, Prim, Program, Role, TypeId};
use dexrs_plugin::{HookSet, Plugin, PluginOptions};

const JADX_LIB: &str = "/opt/github/jadx/jadx-cli/build/install/jadx/lib";

fn meta(ins: u16) -> MethodMeta {
    MethodMeta {
        registers: 8,
        ins,
        outs: 2,
        units: 256,
        ..MethodMeta::default()
    }
}

fn has_switch(ir: &MethodIr) -> bool {
    ir.blocks
        .iter()
        .any(|b| matches!(b.term, Terminator::Switch { .. }))
}

fn has_if(ir: &MethodIr) -> bool {
    ir.blocks
        .iter()
        .any(|b| matches!(b.term, Terminator::If { .. }))
}

fn has_invoke(ir: &MethodIr, m: MethodId) -> bool {
    ir.insts.iter().any(|i| {
        matches!(
            i.op,
            Op::Invoke {
                target: dexrs_ir::InvokeTarget::Method(target),
                ..
            } if target == m
        )
    })
}

fn has_const_i32(ir: &MethodIr, val: i32) -> bool {
    ir.insts
        .iter()
        .any(|i| matches!(i.op, Op::Const { value: ConstValue::I32(k), .. } if k == val))
}

// ---------------------------------------------------------------------------
// 1. Opaque Predicate & Constant-Branch Folding (Pure IR tests)
// ---------------------------------------------------------------------------

#[test]
fn opaque_consecutive_product_and_1_folds() {
    // if (((x * (x + 1)) & 1) == 0) return 111; else return 222;
    let mut b = IrBuilder::new(MethodId(1), meta(1));
    let entry = b.new_block(CodeUnit(0));
    let live = b.new_block(CodeUnit(10));
    let dead = b.new_block(CodeUnit(20));

    let x = b.new_param(TypeHint::Int32);
    let c1 = b.new_value(TypeHint::Int32);
    b.push_inst(
        entry,
        Op::Const {
            dst: c1,
            value: ConstValue::I32(1),
        },
        CodeUnit(0),
    );
    let xp1 = b.new_value(TypeHint::Int32);
    b.push_inst(
        entry,
        Op::Binary {
            dst: xp1,
            op: BinOp::Add,
            kind: NumKind::Int,
            lhs: x,
            rhs: c1,
        },
        CodeUnit(2),
    );
    let prod = b.new_value(TypeHint::Int32);
    b.push_inst(
        entry,
        Op::Binary {
            dst: prod,
            op: BinOp::Mul,
            kind: NumKind::Int,
            lhs: x,
            rhs: xp1,
        },
        CodeUnit(4),
    );
    let bit = b.new_value(TypeHint::Int32);
    b.push_inst(
        entry,
        Op::Binary {
            dst: bit,
            op: BinOp::And,
            kind: NumKind::Int,
            lhs: prod,
            rhs: c1,
        },
        CodeUnit(6),
    );
    b.set_term(
        entry,
        Terminator::If {
            cond: Cond::Eq,
            lhs: bit,
            rhs: None,
            then_: live,
            else_: dead,
        },
        Some(CodeUnit(8)),
    );

    let r_live = b.new_value(TypeHint::Int32);
    b.push_inst(
        live,
        Op::Const {
            dst: r_live,
            value: ConstValue::I32(111),
        },
        CodeUnit(10),
    );
    b.set_term(live, Terminator::Return(Some(r_live)), Some(CodeUnit(12)));

    let r_dead = b.new_value(TypeHint::Int32);
    b.push_inst(
        dead,
        Op::Const {
            dst: r_dead,
            value: ConstValue::I32(222),
        },
        CodeUnit(20),
    );
    b.set_term(dead, Terminator::Return(Some(r_dead)), Some(CodeUnit(22)));

    let ir = b.finish().unwrap();
    dexrs_ir::verify(&ir).unwrap();

    let mut fuel = Fuel::new(100_000);
    let out = clean_cfg(&ir, &CfgDeobfOptions::default(), &mut fuel);
    let cleaned = out.ir.expect("opaque predicate should fold");
    dexrs_ir::verify(&cleaned).unwrap();
    assert_eq!(out.stats.opaque_branches_folded, 1);
    assert_eq!(out.stats.blocks_pruned, 1);
    assert!(!has_if(&cleaned));
    assert!(has_const_i32(&cleaned, 111));
    assert!(!has_const_i32(&cleaned, 222));
}

#[test]
fn opaque_consecutive_product_rem_2_and_sub_1_folds() {
    // if (((x * (x - 1)) % 2) != 0) return 999; else return 777;
    let mut b = IrBuilder::new(MethodId(2), meta(1));
    let entry = b.new_block(CodeUnit(0));
    let dead = b.new_block(CodeUnit(10));
    let live = b.new_block(CodeUnit(20));

    let x = b.new_param(TypeHint::Int32);
    let c1 = b.new_value(TypeHint::Int32);
    b.push_inst(
        entry,
        Op::Const {
            dst: c1,
            value: ConstValue::I32(1),
        },
        CodeUnit(0),
    );
    let c2 = b.new_value(TypeHint::Int32);
    b.push_inst(
        entry,
        Op::Const {
            dst: c2,
            value: ConstValue::I32(2),
        },
        CodeUnit(1),
    );
    let xm1 = b.new_value(TypeHint::Int32);
    b.push_inst(
        entry,
        Op::Binary {
            dst: xm1,
            op: BinOp::Sub,
            kind: NumKind::Int,
            lhs: x,
            rhs: c1,
        },
        CodeUnit(2),
    );
    let prod = b.new_value(TypeHint::Int32);
    b.push_inst(
        entry,
        Op::Binary {
            dst: prod,
            op: BinOp::Mul,
            kind: NumKind::Int,
            lhs: xm1,
            rhs: x,
        },
        CodeUnit(4),
    );
    let rem = b.new_value(TypeHint::Int32);
    b.push_inst(
        entry,
        Op::Binary {
            dst: rem,
            op: BinOp::Rem,
            kind: NumKind::Int,
            lhs: prod,
            rhs: c2,
        },
        CodeUnit(6),
    );
    b.set_term(
        entry,
        Terminator::If {
            cond: Cond::Ne,
            lhs: rem,
            rhs: None,
            then_: dead,
            else_: live,
        },
        Some(CodeUnit(8)),
    );

    let r_dead = b.new_value(TypeHint::Int32);
    b.push_inst(
        dead,
        Op::Const {
            dst: r_dead,
            value: ConstValue::I32(999),
        },
        CodeUnit(10),
    );
    b.set_term(dead, Terminator::Return(Some(r_dead)), Some(CodeUnit(12)));

    let r_live = b.new_value(TypeHint::Int32);
    b.push_inst(
        live,
        Op::Const {
            dst: r_live,
            value: ConstValue::I32(777),
        },
        CodeUnit(20),
    );
    b.set_term(live, Terminator::Return(Some(r_live)), Some(CodeUnit(22)));

    let ir = b.finish().unwrap();
    dexrs_ir::verify(&ir).unwrap();

    let mut fuel = Fuel::new(100_000);
    let out = clean_cfg(&ir, &CfgDeobfOptions::default(), &mut fuel);
    let cleaned = out.ir.expect("consecutive product % 2 should fold");
    dexrs_ir::verify(&cleaned).unwrap();
    assert!(!has_if(&cleaned));
    assert!(has_const_i32(&cleaned, 777));
    assert!(!has_const_i32(&cleaned, 999));
}

#[test]
fn opaque_xor_self_and_bitmask_bounds_and_const_switch_fold() {
    // 1. (x ^ x) == 0 -> always true
    // 2. (x & 1) == 2 -> always false
    // 3. switch (10 ^ 5) { case 15: return 42; case 1: return 99; default: return 88; }
    let mut b = IrBuilder::new(MethodId(3), meta(1));
    let b0 = b.new_block(CodeUnit(0));
    let b1 = b.new_block(CodeUnit(10));
    let b_dead1 = b.new_block(CodeUnit(14));
    let b2 = b.new_block(CodeUnit(20));
    let b_dead2 = b.new_block(CodeUnit(26));
    let b_case15 = b.new_block(CodeUnit(30));
    let b_case1 = b.new_block(CodeUnit(34));
    let b_def = b.new_block(CodeUnit(38));

    let x = b.new_param(TypeHint::Int32);
    let xx = b.new_value(TypeHint::Int32);
    b.push_inst(
        b0,
        Op::Binary {
            dst: xx,
            op: BinOp::Xor,
            kind: NumKind::Int,
            lhs: x,
            rhs: x,
        },
        CodeUnit(0),
    );
    b.set_term(
        b0,
        Terminator::If {
            cond: Cond::Eq,
            lhs: xx,
            rhs: None,
            then_: b1,
            else_: b_dead1,
        },
        Some(CodeUnit(2)),
    );

    let d1 = b.new_value(TypeHint::Int32);
    b.push_inst(
        b_dead1,
        Op::Const {
            dst: d1,
            value: ConstValue::I32(-1),
        },
        CodeUnit(14),
    );
    b.set_term(b_dead1, Terminator::Return(Some(d1)), Some(CodeUnit(16)));

    let c1 = b.new_value(TypeHint::Int32);
    b.push_inst(
        b1,
        Op::Const {
            dst: c1,
            value: ConstValue::I32(1),
        },
        CodeUnit(10),
    );
    let c2 = b.new_value(TypeHint::Int32);
    b.push_inst(
        b1,
        Op::Const {
            dst: c2,
            value: ConstValue::I32(2),
        },
        CodeUnit(11),
    );
    let masked = b.new_value(TypeHint::Int32);
    b.push_inst(
        b1,
        Op::Binary {
            dst: masked,
            op: BinOp::And,
            kind: NumKind::Int,
            lhs: x,
            rhs: c1,
        },
        CodeUnit(12),
    );
    b.set_term(
        b1,
        Terminator::If {
            cond: Cond::Eq,
            lhs: masked,
            rhs: Some(c2),
            then_: b_dead2,
            else_: b2,
        },
        Some(CodeUnit(13)),
    );

    let d2 = b.new_value(TypeHint::Int32);
    b.push_inst(
        b_dead2,
        Op::Const {
            dst: d2,
            value: ConstValue::I32(-2),
        },
        CodeUnit(26),
    );
    b.set_term(b_dead2, Terminator::Return(Some(d2)), Some(CodeUnit(28)));

    let k10 = b.new_value(TypeHint::Int32);
    b.push_inst(
        b2,
        Op::Const {
            dst: k10,
            value: ConstValue::I32(10),
        },
        CodeUnit(20),
    );
    let k5 = b.new_value(TypeHint::Int32);
    b.push_inst(
        b2,
        Op::Const {
            dst: k5,
            value: ConstValue::I32(5),
        },
        CodeUnit(21),
    );
    let key = b.new_value(TypeHint::Int32);
    b.push_inst(
        b2,
        Op::Binary {
            dst: key,
            op: BinOp::Xor,
            kind: NumKind::Int,
            lhs: k10,
            rhs: k5,
        },
        CodeUnit(22),
    );
    let table = b.add_switch_table(SwitchTable {
        cases: vec![
            SwitchCase {
                key: 1,
                target: b_case1,
            },
            SwitchCase {
                key: 15,
                target: b_case15,
            },
        ],
    });
    b.set_term(
        b2,
        Terminator::Switch {
            key,
            table,
            default: b_def,
        },
        Some(CodeUnit(24)),
    );

    for (blk, val, at) in [(b_case15, 42, 30), (b_case1, 99, 34), (b_def, 88, 38)] {
        let rv = b.new_value(TypeHint::Int32);
        b.push_inst(
            blk,
            Op::Const {
                dst: rv,
                value: ConstValue::I32(val),
            },
            CodeUnit(at),
        );
        b.set_term(blk, Terminator::Return(Some(rv)), Some(CodeUnit(at + 2)));
    }

    let ir = b.finish().unwrap();
    dexrs_ir::verify(&ir).unwrap();

    let mut fuel = Fuel::new(100_000);
    let out = clean_cfg(&ir, &CfgDeobfOptions::default(), &mut fuel);
    let cleaned = out
        .ir
        .expect("all three opaque/constant branches should fold");
    dexrs_ir::verify(&cleaned).unwrap();
    assert_eq!(out.stats.opaque_branches_folded, 3);
    assert_eq!(out.stats.blocks_pruned, 4);
    assert!(!has_if(&cleaned));
    assert!(!has_switch(&cleaned));
    assert!(has_const_i32(&cleaned, 42));
    assert!(!has_const_i32(&cleaned, 99));
    assert!(!has_const_i32(&cleaned, 88));
}

// ---------------------------------------------------------------------------
// 2. Negative / Soundness Tests (MUST NOT falsely fold or drop side effects)
// ---------------------------------------------------------------------------

#[test]
fn non_tautology_x_squared_ge_zero_is_not_folded() {
    // x * x >= 0 is FALSE for x = 46341 in 32-bit wrapping arithmetic!
    let mut b = IrBuilder::new(MethodId(10), meta(1));
    let entry = b.new_block(CodeUnit(0));
    let t_blk = b.new_block(CodeUnit(10));
    let f_blk = b.new_block(CodeUnit(20));

    let x = b.new_param(TypeHint::Int32);
    let sq = b.new_value(TypeHint::Int32);
    b.push_inst(
        entry,
        Op::Binary {
            dst: sq,
            op: BinOp::Mul,
            kind: NumKind::Int,
            lhs: x,
            rhs: x,
        },
        CodeUnit(0),
    );
    b.set_term(
        entry,
        Terminator::If {
            cond: Cond::Ge,
            lhs: sq,
            rhs: None,
            then_: t_blk,
            else_: f_blk,
        },
        Some(CodeUnit(2)),
    );
    let v1 = b.new_value(TypeHint::Int32);
    b.push_inst(
        t_blk,
        Op::Const {
            dst: v1,
            value: ConstValue::I32(1),
        },
        CodeUnit(10),
    );
    b.set_term(t_blk, Terminator::Return(Some(v1)), Some(CodeUnit(12)));
    let v0 = b.new_value(TypeHint::Int32);
    b.push_inst(
        f_blk,
        Op::Const {
            dst: v0,
            value: ConstValue::I32(0),
        },
        CodeUnit(20),
    );
    b.set_term(f_blk, Terminator::Return(Some(v0)), Some(CodeUnit(22)));

    let ir = b.finish().unwrap();
    dexrs_ir::verify(&ir).unwrap();

    let mut fuel = Fuel::new(100_000);
    let out = clean_cfg(&ir, &CfgDeobfOptions::default(), &mut fuel);
    assert!(out.ir.is_none(), "x * x >= 0 must NOT be falsely folded");
    assert_eq!(out.stats.opaque_branches_folded, 0);
}

#[test]
fn non_tautology_x_eq_y_and_float_nan_self_cmp_are_not_folded() {
    // 1. x == y must not fold.
    let mut b = IrBuilder::new(MethodId(11), meta(2));
    let entry = b.new_block(CodeUnit(0));
    let t_blk = b.new_block(CodeUnit(10));
    let f_blk = b.new_block(CodeUnit(20));
    let x = b.new_param(TypeHint::Int32);
    let y = b.new_param(TypeHint::Int32);
    b.set_term(
        entry,
        Terminator::If {
            cond: Cond::Eq,
            lhs: x,
            rhs: Some(y),
            then_: t_blk,
            else_: f_blk,
        },
        Some(CodeUnit(2)),
    );
    b.set_term(t_blk, Terminator::Return(Some(x)), Some(CodeUnit(10)));
    b.set_term(f_blk, Terminator::Return(Some(y)), Some(CodeUnit(20)));
    let ir = b.finish().unwrap();
    dexrs_ir::verify(&ir).unwrap();
    let mut fuel = Fuel::new(100_000);
    assert!(
        clean_cfg(&ir, &CfgDeobfOptions::default(), &mut fuel)
            .ir
            .is_none()
    );

    // 2. cmpl-float(f, f) == 0 is FALSE when f is NaN! Must not fold.
    let mut bf = IrBuilder::new(MethodId(12), meta(1));
    let e = bf.new_block(CodeUnit(0));
    let tb = bf.new_block(CodeUnit(10));
    let fb = bf.new_block(CodeUnit(20));
    let fp = bf.new_param(TypeHint::Prim(Prim::Float));
    let cmp = bf.new_value(TypeHint::Prim(Prim::Int));
    bf.push_inst(
        e,
        Op::Compare {
            dst: cmp,
            op: CmpOp::CmplFloat,
            lhs: fp,
            rhs: fp,
        },
        CodeUnit(0),
    );
    bf.set_term(
        e,
        Terminator::If {
            cond: Cond::Eq,
            lhs: cmp,
            rhs: None,
            then_: tb,
            else_: fb,
        },
        Some(CodeUnit(2)),
    );
    let c1 = bf.new_value(TypeHint::Int32);
    bf.push_inst(
        tb,
        Op::Const {
            dst: c1,
            value: ConstValue::I32(1),
        },
        CodeUnit(10),
    );
    bf.set_term(tb, Terminator::Return(Some(c1)), Some(CodeUnit(12)));
    let c0 = bf.new_value(TypeHint::Int32);
    bf.push_inst(
        fb,
        Op::Const {
            dst: c0,
            value: ConstValue::I32(0),
        },
        CodeUnit(20),
    );
    bf.set_term(fb, Terminator::Return(Some(c0)), Some(CodeUnit(22)));
    let ir_f = bf.finish().unwrap();
    dexrs_ir::verify(&ir_f).unwrap();
    let mut fuel = Fuel::new(100_000);
    assert!(
        clean_cfg(&ir_f, &CfgDeobfOptions::default(), &mut fuel)
            .ir
            .is_none(),
        "cmpl-float(f, f) == 0 must NOT fold because of NaN"
    );
}

#[test]
fn opaque_predicate_preserves_side_effecting_call() {
    // int x = sideEffect();
    // if ((x ^ x) == 0) return 10; else return 20;
    // The branch folds, dead block goes away, `x ^ x` goes away, BUT `sideEffect()` MUST STAY!
    let mut b = IrBuilder::new(MethodId(13), meta(0));
    let entry = b.new_block(CodeUnit(0));
    let live = b.new_block(CodeUnit(10));
    let dead = b.new_block(CodeUnit(20));

    let side_effect_method = MethodId(99);
    let x = b.new_value(TypeHint::Int32);
    b.push_inst(
        entry,
        Op::Invoke {
            dst: Some(x),
            kind: InvokeKind::Static,
            target: dexrs_ir::InvokeTarget::Method(side_effect_method),
            args: Operands::EMPTY,
        },
        CodeUnit(0),
    );
    let xx = b.new_value(TypeHint::Int32);
    b.push_inst(
        entry,
        Op::Binary {
            dst: xx,
            op: BinOp::Xor,
            kind: NumKind::Int,
            lhs: x,
            rhs: x,
        },
        CodeUnit(4),
    );
    b.set_term(
        entry,
        Terminator::If {
            cond: Cond::Eq,
            lhs: xx,
            rhs: None,
            then_: live,
            else_: dead,
        },
        Some(CodeUnit(6)),
    );
    let r10 = b.new_value(TypeHint::Int32);
    b.push_inst(
        live,
        Op::Const {
            dst: r10,
            value: ConstValue::I32(10),
        },
        CodeUnit(10),
    );
    b.set_term(live, Terminator::Return(Some(r10)), Some(CodeUnit(12)));
    let r20 = b.new_value(TypeHint::Int32);
    b.push_inst(
        dead,
        Op::Const {
            dst: r20,
            value: ConstValue::I32(20),
        },
        CodeUnit(20),
    );
    b.set_term(dead, Terminator::Return(Some(r20)), Some(CodeUnit(22)));

    let ir = b.finish().unwrap();
    dexrs_ir::verify(&ir).unwrap();

    let mut fuel = Fuel::new(100_000);
    let out = clean_cfg(&ir, &CfgDeobfOptions::default(), &mut fuel);
    let cleaned = out.ir.expect("opaque branch should fold");
    dexrs_ir::verify(&cleaned).unwrap();
    assert!(!has_if(&cleaned));
    assert!(
        has_invoke(&cleaned, side_effect_method),
        "side-effecting call MUST NOT be dropped"
    );
    assert!(has_const_i32(&cleaned, 10));
    assert!(!has_const_i32(&cleaned, 20));
}

// ---------------------------------------------------------------------------
// 3. Switch-Dispatcher Unflattening (Pure IR tests)
// ---------------------------------------------------------------------------

#[test]
fn unflatten_three_state_straight_line_dispatcher() {
    // state = 0;
    // while (true) switch (state) {
    //   case 0: call(m0); state = 1; break;
    //   case 1: call(m1); state = 2; break;
    //   case 2: return 42;
    // }
    let mut b = IrBuilder::new(MethodId(20), meta(0));
    let entry = b.new_block(CodeUnit(0));
    let disp = b.new_block(CodeUnit(4));
    let c0 = b.new_block(CodeUnit(10));
    let c1 = b.new_block(CodeUnit(20));
    let c2 = b.new_block(CodeUnit(30));

    let s0 = b.new_value(TypeHint::Int32);
    b.push_inst(
        entry,
        Op::Const {
            dst: s0,
            value: ConstValue::I32(0),
        },
        CodeUnit(0),
    );
    b.set_term(entry, Terminator::Goto(disp), Some(CodeUnit(2)));

    let st = b.new_value(TypeHint::Int32);
    let st_phi = b.push_inst(
        disp,
        Op::Phi {
            dst: st,
            args: Operands::EMPTY,
        },
        CodeUnit(4),
    );
    let table = b.add_switch_table(SwitchTable {
        cases: vec![
            SwitchCase { key: 0, target: c0 },
            SwitchCase { key: 1, target: c1 },
            SwitchCase { key: 2, target: c2 },
        ],
    });
    b.set_term(
        disp,
        Terminator::Switch {
            key: st,
            table,
            default: disp,
        },
        Some(CodeUnit(6)),
    );

    b.push_inst(
        c0,
        Op::Invoke {
            dst: None,
            kind: InvokeKind::Static,
            target: dexrs_ir::InvokeTarget::Method(MethodId(100)),
            args: Operands::EMPTY,
        },
        CodeUnit(10),
    );
    let s1 = b.new_value(TypeHint::Int32);
    b.push_inst(
        c0,
        Op::Const {
            dst: s1,
            value: ConstValue::I32(1),
        },
        CodeUnit(14),
    );
    b.set_term(c0, Terminator::Goto(disp), Some(CodeUnit(16)));

    b.push_inst(
        c1,
        Op::Invoke {
            dst: None,
            kind: InvokeKind::Static,
            target: dexrs_ir::InvokeTarget::Method(MethodId(101)),
            args: Operands::EMPTY,
        },
        CodeUnit(20),
    );
    let s2 = b.new_value(TypeHint::Int32);
    b.push_inst(
        c1,
        Op::Const {
            dst: s2,
            value: ConstValue::I32(2),
        },
        CodeUnit(24),
    );
    b.set_term(c1, Terminator::Goto(disp), Some(CodeUnit(26)));

    let r42 = b.new_value(TypeHint::Int32);
    b.push_inst(
        c2,
        Op::Const {
            dst: r42,
            value: ConstValue::I32(42),
        },
        CodeUnit(30),
    );
    b.set_term(c2, Terminator::Return(Some(r42)), Some(CodeUnit(32)));

    // Preds of `disp` in canonical order: entry (0), disp (1, SwitchDefault), c0 (2), c1 (3).
    let d_preds = b.preds(disp).to_vec();
    let args: Vec<_> = d_preds
        .iter()
        .map(|p| {
            if p.block == entry {
                s0
            } else if p.block == disp {
                st
            } else if p.block == c0 {
                s1
            } else {
                s2
            }
        })
        .collect();
    b.set_phi_args(st_phi, &args);

    let ir = b.finish().unwrap();
    dexrs_ir::verify(&ir).unwrap();
    assert!(has_switch(&ir));

    let mut fuel = Fuel::new(100_000);
    let out = clean_cfg(&ir, &CfgDeobfOptions::default(), &mut fuel);
    let cleaned = out.ir.expect("3-state dispatcher should unflatten");
    dexrs_ir::verify(&cleaned).unwrap();
    assert!(
        !has_switch(&cleaned),
        "dispatcher switch must be completely gone"
    );
    assert_eq!(out.stats.dispatchers_unflattened, 1);
    assert_eq!(out.stats.transitions_rewired, 3);
    assert!(has_invoke(&cleaned, MethodId(100)));
    assert!(has_invoke(&cleaned, MethodId(101)));
    assert!(has_const_i32(&cleaned, 42));
}

#[test]
fn unflatten_conditional_and_loop_with_carried_variables() {
    // int acc = 0, i = 0, state = 0;
    // while (true) switch (state) {
    //   case 0: if (i < n) state = 1; else state = 2; break;
    //   case 1: acc = acc + i; i = i + 1; state = 0; break;
    //   case 2: return acc;
    // }
    let mut b = IrBuilder::new(MethodId(21), meta(1));
    let entry = b.new_block(CodeUnit(0));
    let disp = b.new_block(CodeUnit(6));
    let c0 = b.new_block(CodeUnit(10));
    let e_then = b.new_block(CodeUnit(14));
    let e_else = b.new_block(CodeUnit(18));
    let c1 = b.new_block(CodeUnit(22));
    let c2 = b.new_block(CodeUnit(30));

    let n = b.new_param(TypeHint::Int32);
    let zero = b.new_value(TypeHint::Int32);
    b.push_inst(
        entry,
        Op::Const {
            dst: zero,
            value: ConstValue::I32(0),
        },
        CodeUnit(0),
    );
    b.set_term(entry, Terminator::Goto(disp), Some(CodeUnit(4)));

    let st = b.new_value(TypeHint::Int32);
    let st_phi = b.push_inst(
        disp,
        Op::Phi {
            dst: st,
            args: Operands::EMPTY,
        },
        CodeUnit(6),
    );
    let acc = b.new_value(TypeHint::Int32);
    let acc_phi = b.push_inst(
        disp,
        Op::Phi {
            dst: acc,
            args: Operands::EMPTY,
        },
        CodeUnit(6),
    );
    let idx = b.new_value(TypeHint::Int32);
    let idx_phi = b.push_inst(
        disp,
        Op::Phi {
            dst: idx,
            args: Operands::EMPTY,
        },
        CodeUnit(6),
    );
    let table = b.add_switch_table(SwitchTable {
        cases: vec![
            SwitchCase { key: 0, target: c0 },
            SwitchCase { key: 1, target: c1 },
            SwitchCase { key: 2, target: c2 },
        ],
    });
    b.set_term(
        disp,
        Terminator::Switch {
            key: st,
            table,
            default: c2,
        },
        Some(CodeUnit(8)),
    );

    b.set_term(
        c0,
        Terminator::If {
            cond: Cond::Lt,
            lhs: idx,
            rhs: Some(n),
            then_: e_then,
            else_: e_else,
        },
        Some(CodeUnit(10)),
    );

    let s1 = b.new_value(TypeHint::Int32);
    b.push_inst(
        e_then,
        Op::Const {
            dst: s1,
            value: ConstValue::I32(1),
        },
        CodeUnit(14),
    );
    b.set_term(e_then, Terminator::Goto(disp), Some(CodeUnit(16)));

    let s2 = b.new_value(TypeHint::Int32);
    b.push_inst(
        e_else,
        Op::Const {
            dst: s2,
            value: ConstValue::I32(2),
        },
        CodeUnit(18),
    );
    b.set_term(e_else, Terminator::Goto(disp), Some(CodeUnit(20)));

    let acc1 = b.new_value(TypeHint::Int32);
    b.push_inst(
        c1,
        Op::Binary {
            dst: acc1,
            op: BinOp::Add,
            kind: NumKind::Int,
            lhs: acc,
            rhs: idx,
        },
        CodeUnit(22),
    );
    let one = b.new_value(TypeHint::Int32);
    b.push_inst(
        c1,
        Op::Const {
            dst: one,
            value: ConstValue::I32(1),
        },
        CodeUnit(24),
    );
    let idx1 = b.new_value(TypeHint::Int32);
    b.push_inst(
        c1,
        Op::Binary {
            dst: idx1,
            op: BinOp::Add,
            kind: NumKind::Int,
            lhs: idx,
            rhs: one,
        },
        CodeUnit(26),
    );
    let s0_back = b.new_value(TypeHint::Int32);
    b.push_inst(
        c1,
        Op::Const {
            dst: s0_back,
            value: ConstValue::I32(0),
        },
        CodeUnit(27),
    );
    b.set_term(c1, Terminator::Goto(disp), Some(CodeUnit(28)));

    b.set_term(c2, Terminator::Return(Some(acc)), Some(CodeUnit(30)));

    let preds = b.preds(disp).to_vec();
    let mut st_args = Vec::new();
    let mut acc_args = Vec::new();
    let mut idx_args = Vec::new();
    for p in preds {
        if p.block == entry {
            st_args.push(zero);
            acc_args.push(zero);
            idx_args.push(zero);
        } else if p.block == e_then {
            st_args.push(s1);
            acc_args.push(acc);
            idx_args.push(idx);
        } else if p.block == e_else {
            st_args.push(s2);
            acc_args.push(acc);
            idx_args.push(idx);
        } else {
            st_args.push(s0_back);
            acc_args.push(acc1);
            idx_args.push(idx1);
        }
    }
    b.set_phi_args(st_phi, &st_args);
    b.set_phi_args(acc_phi, &acc_args);
    b.set_phi_args(idx_phi, &idx_args);

    let ir = b.finish().unwrap();
    dexrs_ir::verify(&ir).unwrap();

    let mut fuel = Fuel::new(100_000);
    let out = clean_cfg(&ir, &CfgDeobfOptions::default(), &mut fuel);
    let cleaned = out
        .ir
        .expect("loop dispatcher with carried vars should unflatten");
    dexrs_ir::verify(&cleaned).unwrap();
    assert!(!has_switch(&cleaned), "dispatcher switch must be gone");
    assert!(has_if(&cleaned), "loop condition if must be preserved");
    assert_eq!(out.stats.dispatchers_unflattened, 1);
    assert_eq!(out.stats.transitions_rewired, 4);
}

#[test]
fn unflatten_bridge_merge_conditional_transition() {
    // E1 (state=1) -> M -> D; E2 (state=2) -> M -> D
    let mut b = IrBuilder::new(MethodId(22), meta(1));
    let entry = b.new_block(CodeUnit(0));
    let disp = b.new_block(CodeUnit(4));
    let c0 = b.new_block(CodeUnit(10));
    let e1 = b.new_block(CodeUnit(14));
    let e2 = b.new_block(CodeUnit(18));
    let merge = b.new_block(CodeUnit(22));
    let c1 = b.new_block(CodeUnit(26));
    let c2 = b.new_block(CodeUnit(30));

    let p = b.new_param(TypeHint::Int32);
    let s0 = b.new_value(TypeHint::Int32);
    b.push_inst(
        entry,
        Op::Const {
            dst: s0,
            value: ConstValue::I32(0),
        },
        CodeUnit(0),
    );
    b.set_term(entry, Terminator::Goto(disp), Some(CodeUnit(2)));

    let st = b.new_value(TypeHint::Int32);
    let st_phi = b.push_inst(
        disp,
        Op::Phi {
            dst: st,
            args: Operands::EMPTY,
        },
        CodeUnit(4),
    );
    let table = b.add_switch_table(SwitchTable {
        cases: vec![
            SwitchCase { key: 0, target: c0 },
            SwitchCase { key: 1, target: c1 },
            SwitchCase { key: 2, target: c2 },
        ],
    });
    b.set_term(
        disp,
        Terminator::Switch {
            key: st,
            table,
            default: c2,
        },
        Some(CodeUnit(6)),
    );

    b.set_term(
        c0,
        Terminator::If {
            cond: Cond::Ne,
            lhs: p,
            rhs: None,
            then_: e1,
            else_: e2,
        },
        Some(CodeUnit(10)),
    );

    let s1 = b.new_value(TypeHint::Int32);
    b.push_inst(
        e1,
        Op::Const {
            dst: s1,
            value: ConstValue::I32(1),
        },
        CodeUnit(14),
    );
    b.set_term(e1, Terminator::Goto(merge), Some(CodeUnit(16)));

    let s2 = b.new_value(TypeHint::Int32);
    b.push_inst(
        e2,
        Op::Const {
            dst: s2,
            value: ConstValue::I32(2),
        },
        CodeUnit(18),
    );
    b.set_term(e2, Terminator::Goto(merge), Some(CodeUnit(20)));

    let st_m = b.new_value(TypeHint::Int32);
    let st_m_phi = b.push_inst(
        merge,
        Op::Phi {
            dst: st_m,
            args: Operands::EMPTY,
        },
        CodeUnit(22),
    );
    b.set_term(merge, Terminator::Goto(disp), Some(CodeUnit(24)));

    let r1 = b.new_value(TypeHint::Int32);
    b.push_inst(
        c1,
        Op::Const {
            dst: r1,
            value: ConstValue::I32(100),
        },
        CodeUnit(26),
    );
    b.set_term(c1, Terminator::Return(Some(r1)), Some(CodeUnit(28)));

    let r2 = b.new_value(TypeHint::Int32);
    b.push_inst(
        c2,
        Op::Const {
            dst: r2,
            value: ConstValue::I32(200),
        },
        CodeUnit(30),
    );
    b.set_term(c2, Terminator::Return(Some(r2)), Some(CodeUnit(32)));

    let m_preds = b.preds(merge).to_vec();
    let m_args: Vec<_> = m_preds
        .iter()
        .map(|pr| if pr.block == e1 { s1 } else { s2 })
        .collect();
    b.set_phi_args(st_m_phi, &m_args);

    let d_preds = b.preds(disp).to_vec();
    let d_args: Vec<_> = d_preds
        .iter()
        .map(|pr| if pr.block == entry { s0 } else { st_m })
        .collect();
    b.set_phi_args(st_phi, &d_args);

    let ir = b.finish().unwrap();
    dexrs_ir::verify(&ir).unwrap();

    let mut fuel = Fuel::new(100_000);
    let out = clean_cfg(&ir, &CfgDeobfOptions::default(), &mut fuel);
    let cleaned = out.ir.expect("bridge-merged dispatcher should unflatten");
    dexrs_ir::verify(&cleaned).unwrap();
    assert!(!has_switch(&cleaned));
    assert_eq!(out.stats.dispatchers_unflattened, 1);
    assert!(has_const_i32(&cleaned, 100));
    assert!(has_const_i32(&cleaned, 200));
}

#[test]
fn hostile_try_wrapped_and_multi_use_state_dispatchers_refuse_safely() {
    // 1. Try-wrapped dispatcher (`disp` has catch edge to `handler`): must NOT unflatten.
    let mut b = IrBuilder::new(MethodId(30), meta(0));
    let entry = b.new_block(CodeUnit(0));
    let disp = b.new_block(CodeUnit(4));
    let c0 = b.new_block(CodeUnit(10));
    let c1 = b.new_block(CodeUnit(20));
    let handler = b.new_block(CodeUnit(30));

    let s0 = b.new_value(TypeHint::Int32);
    b.push_inst(
        entry,
        Op::Const {
            dst: s0,
            value: ConstValue::I32(0),
        },
        CodeUnit(0),
    );
    b.set_term(entry, Terminator::Goto(disp), Some(CodeUnit(2)));

    let st = b.new_value(TypeHint::Int32);
    let st_phi = b.push_inst(
        disp,
        Op::Phi {
            dst: st,
            args: Operands::EMPTY,
        },
        CodeUnit(4),
    );
    let table = b.add_switch_table(SwitchTable {
        cases: vec![
            SwitchCase { key: 0, target: c0 },
            SwitchCase { key: 1, target: c1 },
        ],
    });
    b.set_term(
        disp,
        Terminator::Switch {
            key: st,
            table,
            default: c1,
        },
        Some(CodeUnit(6)),
    );
    b.add_catch(disp, Some(TypeId(1)), handler);

    let s1 = b.new_value(TypeHint::Int32);
    b.push_inst(
        c0,
        Op::Const {
            dst: s1,
            value: ConstValue::I32(1),
        },
        CodeUnit(10),
    );
    b.set_term(c0, Terminator::Goto(disp), Some(CodeUnit(12)));

    let r1 = b.new_value(TypeHint::Int32);
    b.push_inst(
        c1,
        Op::Const {
            dst: r1,
            value: ConstValue::I32(1),
        },
        CodeUnit(20),
    );
    b.set_term(c1, Terminator::Return(Some(r1)), Some(CodeUnit(22)));

    let exc = b.new_value(TypeHint::Exact(TypeId(1)));
    b.push_inst(handler, Op::Exception { dst: exc }, CodeUnit(30));
    let r_err = b.new_value(TypeHint::Int32);
    b.push_inst(
        handler,
        Op::Const {
            dst: r_err,
            value: ConstValue::I32(-1),
        },
        CodeUnit(32),
    );
    b.set_term(handler, Terminator::Return(Some(r_err)), Some(CodeUnit(34)));

    let d_preds = b.preds(disp).to_vec();
    let d_args: Vec<_> = d_preds
        .iter()
        .map(|pr| if pr.block == entry { s0 } else { s1 })
        .collect();
    b.set_phi_args(st_phi, &d_args);

    let ir_try = b.finish().unwrap();
    dexrs_ir::verify(&ir_try).unwrap();
    let mut fuel = Fuel::new(100_000);
    let out_try = clean_cfg(&ir_try, &CfgDeobfOptions::default(), &mut fuel);
    assert!(
        out_try.ir.is_none(),
        "try-wrapped dispatcher must safely refuse"
    );

    // 2. Multi-use state variable (`st` is also returned in `c1`): must NOT unflatten.
    let mut b2 = IrBuilder::new(MethodId(31), meta(0));
    let entry2 = b2.new_block(CodeUnit(0));
    let disp2 = b2.new_block(CodeUnit(4));
    let c0_2 = b2.new_block(CodeUnit(10));
    let c1_2 = b2.new_block(CodeUnit(20));

    let s0_2 = b2.new_value(TypeHint::Int32);
    b2.push_inst(
        entry2,
        Op::Const {
            dst: s0_2,
            value: ConstValue::I32(0),
        },
        CodeUnit(0),
    );
    b2.set_term(entry2, Terminator::Goto(disp2), Some(CodeUnit(2)));

    let st2 = b2.new_value(TypeHint::Int32);
    let st2_phi = b2.push_inst(
        disp2,
        Op::Phi {
            dst: st2,
            args: Operands::EMPTY,
        },
        CodeUnit(4),
    );
    let table2 = b2.add_switch_table(SwitchTable {
        cases: vec![
            SwitchCase {
                key: 0,
                target: c0_2,
            },
            SwitchCase {
                key: 1,
                target: c1_2,
            },
        ],
    });
    b2.set_term(
        disp2,
        Terminator::Switch {
            key: st2,
            table: table2,
            default: c1_2,
        },
        Some(CodeUnit(6)),
    );

    let s1_2 = b2.new_value(TypeHint::Int32);
    b2.push_inst(
        c0_2,
        Op::Const {
            dst: s1_2,
            value: ConstValue::I32(1),
        },
        CodeUnit(10),
    );
    b2.set_term(c0_2, Terminator::Goto(disp2), Some(CodeUnit(12)));

    // `st2` used outside `disp2`'s Switch!
    b2.set_term(c1_2, Terminator::Return(Some(st2)), Some(CodeUnit(20)));

    let d2_preds = b2.preds(disp2).to_vec();
    let d2_args: Vec<_> = d2_preds
        .iter()
        .map(|pr| if pr.block == entry2 { s0_2 } else { s1_2 })
        .collect();
    b2.set_phi_args(st2_phi, &d2_args);

    let ir_multi = b2.finish().unwrap();
    dexrs_ir::verify(&ir_multi).unwrap();
    let mut fuel = Fuel::new(100_000);
    let out_multi = clean_cfg(&ir_multi, &CfgDeobfOptions::default(), &mut fuel);
    assert!(
        out_multi.ir.is_none(),
        "multi-use state dispatcher must safely refuse"
    );
}

#[test]
fn cfg_fuel_exhaustion_is_bounded_and_safe() {
    let mut b = IrBuilder::new(MethodId(32), meta(1));
    let entry = b.new_block(CodeUnit(0));
    let t = b.new_block(CodeUnit(10));
    let f = b.new_block(CodeUnit(20));
    let x = b.new_param(TypeHint::Int32);
    let xx = b.new_value(TypeHint::Int32);
    b.push_inst(
        entry,
        Op::Binary {
            dst: xx,
            op: BinOp::Xor,
            kind: NumKind::Int,
            lhs: x,
            rhs: x,
        },
        CodeUnit(0),
    );
    b.set_term(
        entry,
        Terminator::If {
            cond: Cond::Eq,
            lhs: xx,
            rhs: None,
            then_: t,
            else_: f,
        },
        Some(CodeUnit(2)),
    );
    b.set_term(t, Terminator::Return(Some(x)), Some(CodeUnit(10)));
    b.set_term(f, Terminator::Return(Some(x)), Some(CodeUnit(20)));
    let ir = b.finish().unwrap();

    let mut fuel = Fuel::new(2);
    let out = clean_cfg(&ir, &CfgDeobfOptions::default(), &mut fuel);
    assert!(out.fuel_exhausted);
    assert!(out.ir.is_none());
}

// ---------------------------------------------------------------------------
// 4. Plugin Registration & HookSet Composition Tests
// ---------------------------------------------------------------------------

#[test]
fn cfg_plugin_schema_and_hookset_composition() {
    assert_eq!(CFG_PLUGIN.id(), CFG_ID);
    assert_eq!(CFG_PLUGIN.version(), CFG_VERSION);
    assert_eq!(CFG_OPTIONS.len(), 3);
    for spec in &CFG_OPTIONS {
        assert_eq!(spec.check(), Ok(()), "{}", spec.name);
        assert!(!spec.doc.is_empty(), "{}", spec.name);
    }

    let available: [&dyn Plugin; 2] = [&PLUGIN, &CFG_PLUGIN];

    // 1. Neither enabled.
    let opts_none = PluginOptions::resolve(&available, &[], &[]).unwrap();
    let hooks_none = HookSet::collect(&available, &opts_none).unwrap();
    assert!(hooks_none.stage.is_none());
    assert!(hooks_none.plugins.is_empty());

    // 2. Only `string-decrypt` enabled.
    let opts_sd = PluginOptions::resolve(&available, &[ID], &[]).unwrap();
    let hooks_sd = HookSet::collect(&available, &opts_sd).unwrap();
    assert!(hooks_sd.stage.is_some());
    assert_eq!(hooks_sd.plugins, [(ID, dexrs_deobf::VERSION)]);

    // 3. Only `cfg-deobf` enabled (with option override).
    let opts_cfg =
        PluginOptions::resolve(&available, &[CFG_ID], &["cfg-deobf.max-fuel=12345"]).unwrap();
    let typed = CfgDeobfOptions::from_plugin(&opts_cfg);
    assert!(typed.opaque_predicates);
    assert!(typed.unflatten);
    assert_eq!(typed.max_fuel, 12_345);
    let hooks_cfg = HookSet::collect(&available, &opts_cfg).unwrap();
    assert!(hooks_cfg.stage.is_some());
    assert_eq!(hooks_cfg.plugins, [(CFG_ID, CFG_VERSION)]);

    // 4. BOTH `string-decrypt` AND `cfg-deobf` enabled simultaneously -> NO `SecondOffer` error!
    let opts_both = PluginOptions::resolve(
        &available,
        &[ID, CFG_ID],
        &["cfg-deobf.unflatten=true", "string-decrypt.min-sdk=21"],
    )
    .unwrap();
    let hooks_both = HookSet::collect(&available, &opts_both).unwrap();
    assert!(hooks_both.stage.is_some());
    assert_eq!(
        hooks_both.plugins,
        [(CFG_ID, CFG_VERSION), (ID, dexrs_deobf::VERSION)]
    );
}

// ---------------------------------------------------------------------------
// 5. End-to-End Smali -> DEX -> Decompile to Java Tests
// ---------------------------------------------------------------------------

const SMALI_FIXTURE: &str = r#"
.class public Lcfg/Demo;
.super Ljava/lang/Object;

.field public static sink:I

.method public static touch(I)I
    .registers 1
    sput p0, Lcfg/Demo;->sink:I
    return p0
.end method

# Opaque predicate: ((x * (x + 1)) & 1) == 0 -> always takes :real, never :dead
.method public static opaqueConsecutive(I)Ljava/lang/String;
    .registers 3
    add-int/lit8 v0, p0, 0x1
    mul-int v0, p0, v0
    and-int/lit8 v0, v0, 0x1
    if-nez v0, :dead
    const-string v1, "LIVE_CONSEC"
    return-object v1
    :dead
    const-string v1, "DEAD_CONSEC"
    return-object v1
.end method

# Opaque predicate: (x ^ x) == 0 -> always takes :real
.method public static opaqueXorSelf(I)Ljava/lang/String;
    .registers 2
    xor-int v0, p0, p0
    if-eqz v0, :dead
    :dead
    if-nez v0, :bogus
    const-string v1, "LIVE_XOR"
    return-object v1
    :bogus
    const-string v1, "DEAD_XOR"
    return-object v1
.end method

# Opaque predicate: (x & 1) == 2 -> always false
.method public static opaqueMaskBound(I)Ljava/lang/String;
    .registers 3
    and-int/lit8 v0, p0, 0x1
    const/4 v1, 0x2
    if-ne v0, v1, :live
    const-string v2, "DEAD_MASK"
    return-object v2
    :live
    const-string v2, "LIVE_MASK"
    return-object v2
.end method

# Non-tautology: x * x >= 0 must keep BOTH branches!
.method public static nonTautologySquare(I)Ljava/lang/String;
    .registers 2
    mul-int v0, p0, p0
    if-gez v0, :nonneg
    const-string v1, "NEG_OVERFLOW"
    return-object v1
    :nonneg
    const-string v1, "NONNEG_SQ"
    return-object v1
.end method

# Opaque predicate with side-effecting call: call MUST stay, dead branch MUST go!
.method public static opaqueWithSideEffect(I)Ljava/lang/String;
    .registers 3
    invoke-static {p0}, Lcfg/Demo;->touch(I)I
    move-result v0
    xor-int v1, v0, v0
    if-nez v1, :dead
    const-string v2, "LIVE_SIDE"
    return-object v2
    :dead
    const-string v2, "DEAD_SIDE"
    return-object v2
.end method

# 3-state straight-line flattened method
.method public static flattenedStraight()I
    .registers 2
    const/4 v0, 0x0
    :dispatch
    packed-switch v0, :pswitch_data
    goto :dispatch

    :case0
    const/4 v1, 0x1
    invoke-static {v1}, Lcfg/Demo;->touch(I)I
    const/4 v0, 0x1
    goto :dispatch

    :case1
    const/4 v1, 0x2
    invoke-static {v1}, Lcfg/Demo;->touch(I)I
    const/4 v0, 0x2
    goto :dispatch

    :case2
    const/16 v1, 0x2a
    return v1

    :pswitch_data
    .packed-switch 0x0
        :case0
        :case1
        :case2
    .end packed-switch
.end method

# Flattened conditional branch + loop computing sum 0..n-1
.method public static flattenedLoop(I)I
    .registers 4
    const/4 v0, 0x0
    const/4 v1, 0x0
    const/4 v2, 0x0
    :dispatch
    packed-switch v0, :loop_switch
    goto :case2

    :case0
    if-ge v2, p0, :go_exit
    const/4 v0, 0x1
    goto :dispatch
    :go_exit
    const/4 v0, 0x2
    goto :dispatch

    :case1
    add-int/2addr v1, v2
    add-int/lit8 v2, v2, 0x1
    const/4 v0, 0x0
    goto :dispatch

    :case2
    return v1

    :loop_switch
    .packed-switch 0x0
        :case0
        :case1
        :case2
    .end packed-switch
.end method
"#;

fn assemble_demo_dex() -> Option<&'static [u8]> {
    static DEX: OnceLock<Option<Vec<u8>>> = OnceLock::new();
    DEX.get_or_init(|| {
        let lib =
            std::env::var_os("SMALI_LIB").map_or_else(|| PathBuf::from(JADX_LIB), PathBuf::from);
        if !lib.join("smali-3.0.10.jar").is_file() {
            eprintln!("skipped: no smali-3.0.10.jar in {}", lib.display());
            return None;
        }
        let dir = Path::new(env!("CARGO_TARGET_TMPDIR"))
            .join(format!("dexrs-cfg-deobf-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("create temp dir");
        let smali_path = dir.join("Demo.smali");
        let out_dex = dir.join("classes.dex");
        std::fs::write(&smali_path, SMALI_FIXTURE).expect("write Demo.smali");
        let run = Command::new("java")
            .arg("-cp")
            .arg(format!("{}/*", lib.display()))
            .arg("com.android.tools.smali.smali.Main")
            .args(["a", "--api", "26", "-o"])
            .arg(&out_dex)
            .arg(&smali_path)
            .output();
        let bytes = match run {
            Ok(o) if o.status.success() => Some(std::fs::read(&out_dex).expect("read classes.dex")),
            Ok(o) => panic!("smali failed: {}", String::from_utf8_lossy(&o.stderr)),
            Err(e) => {
                eprintln!("skipped: java cannot run: {e}");
                None
            }
        };
        let _ = std::fs::remove_dir_all(&dir);
        bytes
    })
    .as_deref()
}

fn framework() -> &'static ClassSet {
    static SET: OnceLock<ClassSet> = OnceLock::new();
    SET.get_or_init(|| dexrs_decompile::embedded_framework().expect("embedded framework"))
}

fn decompile_demo(plugins: &[&str]) -> Option<String> {
    let dex_bytes = assemble_demo_dex()?;
    let artifact =
        Artifact::from_bytes("demo.dex", Bytes::from(dex_bytes.to_vec())).expect("open artifact");
    let entries = artifact.dex_entries().expect("entries");
    let mut program = Program::new();
    program.set_framework(framework()).expect("framework");
    for entry in &entries {
        program
            .add_dex_with(
                &entry.to_string(),
                entry.open().expect("dex"),
                Role::Primary,
                entry.is_art_loadable(),
            )
            .expect("add dex");
    }
    program.finish().expect("finish");
    program.build_xrefs();

    let available: [&dyn Plugin; 2] = [&PLUGIN, &CFG_PLUGIN];
    let plugin_opts = PluginOptions::resolve(&available, plugins, &[]).expect("resolve plugins");
    let hooks = if plugins.is_empty() {
        Hooks::none()
    } else {
        HookSet::collect(&available, &plugin_opts).expect("collect hooks")
    };
    let opts = DecompileOptions {
        plugins: plugin_opts,
        ..DecompileOptions::default()
    };
    let plan = dexrs_decompile::plan(&program, &opts, &hooks);
    assert_eq!(plan.units().len(), 1);
    let out =
        dexrs_decompile::decompile_unit(&program, &plan, dexrs_idioms::UnitId(0), &opts, &hooks)
            .expect("decompile unit");
    Some(out.text)
}

fn method_slice<'a>(java: &'a str, name: &str) -> &'a str {
    let start = java
        .find(name)
        .unwrap_or_else(|| panic!("method `{name}` not found in:\n{java}"));
    let rest = &java[start..];
    // Slice until next `public static` or end of file.
    let end = rest[name.len()..]
        .find("public static")
        .map_or(rest.len(), |i| i + name.len());
    &rest[..end]
}

#[test]
fn end_to_end_decompiled_java_eliminates_opaque_branches_and_dispatchers() {
    let Some(java) = decompile_demo(&[CFG_ID]) else {
        return;
    };

    // Opaque predicates: dead branches completely gone from Java output!
    let consec = method_slice(&java, "opaqueConsecutive(");
    assert!(consec.contains("LIVE_CONSEC"), "{consec}");
    assert!(!consec.contains("DEAD_CONSEC"), "{consec}");

    let xor_self = method_slice(&java, "opaqueXorSelf(");
    assert!(xor_self.contains("LIVE_XOR"), "{xor_self}");
    assert!(!xor_self.contains("DEAD_XOR"), "{xor_self}");

    let mask = method_slice(&java, "opaqueMaskBound(");
    assert!(mask.contains("LIVE_MASK"), "{mask}");
    assert!(!mask.contains("DEAD_MASK"), "{mask}");

    // Non-tautology: BOTH branches MUST survive!
    let sq = method_slice(&java, "nonTautologySquare(");
    assert!(sq.contains("NEG_OVERFLOW"), "{sq}");
    assert!(sq.contains("NONNEG_SQ"), "{sq}");

    // Side-effect preservation: dead branch gone, `touch(...)` MUST stay!
    let side = method_slice(&java, "opaqueWithSideEffect(");
    assert!(side.contains("touch("), "{side}");
    assert!(side.contains("LIVE_SIDE"), "{side}");
    assert!(!side.contains("DEAD_SIDE"), "{side}");

    // 3-state straight-line flattened method: no `switch` in Java output!
    let straight = method_slice(&java, "flattenedStraight(");
    assert!(!straight.contains("switch"), "{straight}");
    assert!(straight.contains("touch(1)"), "{straight}");
    assert!(straight.contains("touch(2)"), "{straight}");
    assert!(straight.contains("42"), "{straight}");

    // Flattened conditional + loop: no `switch`, structured loop (`while` or `for`) recovered!
    let looped = method_slice(&java, "flattenedLoop(");
    assert!(!looped.contains("switch"), "{looped}");
    assert!(
        looped.contains("while") || looped.contains("for"),
        "expected structured loop in:\n{looped}"
    );
}

#[test]
fn opaque_long_consecutive_product_and_or_mask_and_reflexive_fold() {
    // 1. 64-bit `((x * (x + 1L)) & 1L) == 0L` via `cmp-long` + `if-eqz`
    // 2. `(y | 0x0F) == 0x00` -> always false
    // 3. `y <= y` -> always true
    let mut b = IrBuilder::new(MethodId(4), meta(3));
    let b0 = b.new_block(CodeUnit(0));
    let b1 = b.new_block(CodeUnit(12));
    let b_dead0 = b.new_block(CodeUnit(16));
    let b2 = b.new_block(CodeUnit(24));
    let b_dead1 = b.new_block(CodeUnit(28));
    let b3 = b.new_block(CodeUnit(36));
    let b_dead2 = b.new_block(CodeUnit(40));

    let x64 = b.new_param(TypeHint::Prim(Prim::Long));
    let y32 = b.new_param(TypeHint::Int32);

    let l1 = b.new_value(TypeHint::Wide);
    b.push_inst(
        b0,
        Op::Const {
            dst: l1,
            value: ConstValue::I64(1),
        },
        CodeUnit(0),
    );
    let l0 = b.new_value(TypeHint::Wide);
    b.push_inst(
        b0,
        Op::Const {
            dst: l0,
            value: ConstValue::I64(0),
        },
        CodeUnit(2),
    );
    let xp1 = b.new_value(TypeHint::Wide);
    b.push_inst(
        b0,
        Op::Binary {
            dst: xp1,
            op: BinOp::Add,
            kind: NumKind::Long,
            lhs: x64,
            rhs: l1,
        },
        CodeUnit(4),
    );
    let prod = b.new_value(TypeHint::Wide);
    b.push_inst(
        b0,
        Op::Binary {
            dst: prod,
            op: BinOp::Mul,
            kind: NumKind::Long,
            lhs: x64,
            rhs: xp1,
        },
        CodeUnit(6),
    );
    let bit = b.new_value(TypeHint::Wide);
    b.push_inst(
        b0,
        Op::Binary {
            dst: bit,
            op: BinOp::And,
            kind: NumKind::Long,
            lhs: prod,
            rhs: l1,
        },
        CodeUnit(8),
    );
    let cmp = b.new_value(TypeHint::Prim(Prim::Int));
    b.push_inst(
        b0,
        Op::Compare {
            dst: cmp,
            op: CmpOp::CmpLong,
            lhs: bit,
            rhs: l0,
        },
        CodeUnit(9),
    );
    b.set_term(
        b0,
        Terminator::If {
            cond: Cond::Eq,
            lhs: cmp,
            rhs: None,
            then_: b1,
            else_: b_dead0,
        },
        Some(CodeUnit(10)),
    );

    let d0 = b.new_value(TypeHint::Int32);
    b.push_inst(
        b_dead0,
        Op::Const {
            dst: d0,
            value: ConstValue::I32(-10),
        },
        CodeUnit(16),
    );
    b.set_term(b_dead0, Terminator::Return(Some(d0)), Some(CodeUnit(18)));

    // (y32 | 0x0F) == 0 -> always false
    let mask = b.new_value(TypeHint::Int32);
    b.push_inst(
        b1,
        Op::Const {
            dst: mask,
            value: ConstValue::I32(0x0F),
        },
        CodeUnit(12),
    );
    let ored = b.new_value(TypeHint::Int32);
    b.push_inst(
        b1,
        Op::Binary {
            dst: ored,
            op: BinOp::Or,
            kind: NumKind::Int,
            lhs: y32,
            rhs: mask,
        },
        CodeUnit(13),
    );
    b.set_term(
        b1,
        Terminator::If {
            cond: Cond::Eq,
            lhs: ored,
            rhs: None,
            then_: b_dead1,
            else_: b2,
        },
        Some(CodeUnit(14)),
    );

    let d1 = b.new_value(TypeHint::Int32);
    b.push_inst(
        b_dead1,
        Op::Const {
            dst: d1,
            value: ConstValue::I32(-20),
        },
        CodeUnit(28),
    );
    b.set_term(b_dead1, Terminator::Return(Some(d1)), Some(CodeUnit(30)));

    // Reflexive `y32 <= y32` -> always true
    b.set_term(
        b2,
        Terminator::If {
            cond: Cond::Le,
            lhs: y32,
            rhs: Some(y32),
            then_: b3,
            else_: b_dead2,
        },
        Some(CodeUnit(24)),
    );

    let d2 = b.new_value(TypeHint::Int32);
    b.push_inst(
        b_dead2,
        Op::Const {
            dst: d2,
            value: ConstValue::I32(-30),
        },
        CodeUnit(40),
    );
    b.set_term(b_dead2, Terminator::Return(Some(d2)), Some(CodeUnit(42)));

    let ok = b.new_value(TypeHint::Int32);
    b.push_inst(
        b3,
        Op::Const {
            dst: ok,
            value: ConstValue::I32(555),
        },
        CodeUnit(36),
    );
    b.set_term(b3, Terminator::Return(Some(ok)), Some(CodeUnit(38)));

    let ir = b.finish().unwrap();
    dexrs_ir::verify(&ir).unwrap();

    let mut fuel = Fuel::new(100_000);
    let out = clean_cfg(&ir, &CfgDeobfOptions::default(), &mut fuel);
    let cleaned = out
        .ir
        .expect("all 64-bit/or-mask/reflexive branches should fold");
    dexrs_ir::verify(&cleaned).unwrap();
    assert_eq!(out.stats.opaque_branches_folded, 3);
    assert_eq!(out.stats.blocks_pruned, 3);
    assert!(!has_if(&cleaned));
    assert!(has_const_i32(&cleaned, 555));
}

#[test]
fn end_to_end_composed_string_decrypt_and_cfg_deobf() {
    let Some(java_both) = decompile_demo(&[ID, CFG_ID]) else {
        return;
    };
    let consec = method_slice(&java_both, "opaqueConsecutive(");
    assert!(consec.contains("LIVE_CONSEC"), "{consec}");
    assert!(!consec.contains("DEAD_CONSEC"), "{consec}");

    let straight = method_slice(&java_both, "flattenedStraight(");
    assert!(!straight.contains("switch"), "{straight}");

    let looped = method_slice(&java_both, "flattenedLoop(");
    assert!(!looped.contains("switch"), "{looped}");
}

// ---------------------------------------------------------------------------
// 6. Review-Finding Regression Tests (M9, m4, m5, m6)
// ---------------------------------------------------------------------------

#[test]
fn hostile_deep_linear_chain_carried_var_does_not_stack_overflow() {
    // M9: 12,000-block linear chain referencing a carried dispatcher variable at the very end.
    // With recursive `BraunSsa::read_var`, this overflows a small Rust thread stack; with the
    // iterative heap-stack implementation, it completes (or hits fuel cleanly) without overflow.
    const CHAIN_LEN: usize = 12_000;

    let build_deep_ir = || {
        let mut b = IrBuilder::new(
            MethodId(40),
            MethodMeta {
                registers: 8,
                ins: 1,
                outs: 0,
                units: (CHAIN_LEN as u32 + 64) * 4,
                ..MethodMeta::default()
            },
        );
        let entry = b.new_block(CodeUnit(0));
        let disp = b.new_block(CodeUnit(4));
        let c0 = b.new_block(CodeUnit(8));
        let c1 = b.new_block(CodeUnit(12));

        let mut chain = Vec::with_capacity(CHAIN_LEN);
        for k in 0..CHAIN_LEN {
            chain.push(b.new_block(CodeUnit(16 + (k as u32) * 2)));
        }

        let x = b.new_param(TypeHint::Int32);
        let s0 = b.new_value(TypeHint::Int32);
        b.push_inst(
            entry,
            Op::Const {
                dst: s0,
                value: ConstValue::I32(0),
            },
            CodeUnit(0),
        );
        b.set_term(entry, Terminator::Goto(disp), Some(CodeUnit(2)));

        let st = b.new_value(TypeHint::Int32);
        let st_phi = b.push_inst(
            disp,
            Op::Phi {
                dst: st,
                args: Operands::EMPTY,
            },
            CodeUnit(4),
        );
        let carried = b.new_value(TypeHint::Int32);
        let carried_phi = b.push_inst(
            disp,
            Op::Phi {
                dst: carried,
                args: Operands::EMPTY,
            },
            CodeUnit(4),
        );
        let table = b.add_switch_table(SwitchTable {
            cases: vec![
                SwitchCase { key: 0, target: c0 },
                SwitchCase { key: 1, target: c1 },
            ],
        });
        b.set_term(
            disp,
            Terminator::Switch {
                key: st,
                table,
                default: disp,
            },
            Some(CodeUnit(6)),
        );

        let one = b.new_value(TypeHint::Int32);
        b.push_inst(
            c0,
            Op::Const {
                dst: one,
                value: ConstValue::I32(1),
            },
            CodeUnit(8),
        );
        let carried_next = b.new_value(TypeHint::Int32);
        b.push_inst(
            c0,
            Op::Binary {
                dst: carried_next,
                op: BinOp::Add,
                kind: NumKind::Int,
                lhs: carried,
                rhs: one,
            },
            CodeUnit(9),
        );
        b.set_term(c0, Terminator::Goto(disp), Some(CodeUnit(10)));

        // `c1` enters the 12,000-block chain; only the final block reads `carried`.
        b.set_term(c1, Terminator::Goto(chain[0]), Some(CodeUnit(14)));
        for k in 0..CHAIN_LEN - 1 {
            b.set_term(
                chain[k],
                Terminator::Goto(chain[k + 1]),
                Some(CodeUnit(16 + (k as u32) * 2)),
            );
        }
        b.set_term(
            chain[CHAIN_LEN - 1],
            Terminator::Return(Some(carried)),
            Some(CodeUnit(16 + ((CHAIN_LEN - 1) as u32) * 2)),
        );

        let d_preds = b.preds(disp).to_vec();
        let mut st_args = Vec::with_capacity(d_preds.len());
        let mut carried_args = Vec::with_capacity(d_preds.len());
        for p in d_preds {
            if p.block == entry {
                st_args.push(s0);
                carried_args.push(x);
            } else if p.block == disp {
                st_args.push(st);
                carried_args.push(carried);
            } else {
                st_args.push(one);
                carried_args.push(carried_next);
            }
        }
        b.set_phi_args(st_phi, &st_args);
        b.set_phi_args(carried_phi, &carried_args);

        b.finish().unwrap()
    };

    let ir = build_deep_ir();
    dexrs_ir::verify(&ir).unwrap();

    // Run on a deliberately small stack (512 KiB) so any O(depth) Rust recursion would blow up.
    let ir_for_full = ir.clone();
    std::thread::Builder::new()
        .name("m9-deep-chain-full".to_string())
        .stack_size(512 * 1024)
        .spawn(move || {
            let mut fuel = Fuel::new(10_000_000);
            let opts = CfgDeobfOptions {
                opaque_predicates: false,
                unflatten: true,
                max_fuel: 10_000_000,
            };
            let out = clean_cfg(&ir_for_full, &opts, &mut fuel);
            let cleaned = out
                .ir
                .expect("12,000-block chain dispatcher should unflatten iteratively");
            dexrs_ir::verify(&cleaned).unwrap();
            assert!(!has_switch(&cleaned));
            assert_eq!(out.stats.dispatchers_unflattened, 1);
            assert!(!out.fuel_exhausted);
        })
        .unwrap()
        .join()
        .unwrap();

    // Also verify tight fuel stops cleanly mid-chain without stack overflow.
    std::thread::Builder::new()
        .name("m9-deep-chain-fuel".to_string())
        .stack_size(512 * 1024)
        .spawn(move || {
            let mut fuel = Fuel::new(20_000);
            let opts = CfgDeobfOptions {
                opaque_predicates: false,
                unflatten: true,
                max_fuel: 20_000,
            };
            let out = clean_cfg(&ir, &opts, &mut fuel);
            assert!(out.fuel_exhausted);
            assert!(out.ir.is_none());
        })
        .unwrap()
        .join()
        .unwrap();
}

#[test]
fn opaque_fold_does_not_overcount_unreachable_or_pruned_branches() {
    // m4 (case 1 — valid verified IR): `entry` folds `(x ^ x) == 0 -> live` (skipping
    // `pruned_dead`), while `pruned_dead` also contains a foldable opaque branch `x == x`.
    // Only `entry` (1 branch) must be counted and recorded!
    let mut b = IrBuilder::new(MethodId(41), meta(1));
    let entry = b.new_block(CodeUnit(0));
    let live = b.new_block(CodeUnit(10));
    let pruned_dead = b.new_block(CodeUnit(20));
    let d1 = b.new_block(CodeUnit(30));
    let d2 = b.new_block(CodeUnit(40));

    let x = b.new_param(TypeHint::Int32);
    let xx = b.new_value(TypeHint::Int32);
    b.push_inst(
        entry,
        Op::Binary {
            dst: xx,
            op: BinOp::Xor,
            kind: NumKind::Int,
            lhs: x,
            rhs: x,
        },
        CodeUnit(0),
    );
    b.set_term(
        entry,
        Terminator::If {
            cond: Cond::Eq,
            lhs: xx,
            rhs: None,
            then_: live,
            else_: pruned_dead,
        },
        Some(CodeUnit(2)),
    );

    let r_live = b.new_value(TypeHint::Int32);
    b.push_inst(
        live,
        Op::Const {
            dst: r_live,
            value: ConstValue::I32(11),
        },
        CodeUnit(10),
    );
    b.set_term(live, Terminator::Return(Some(r_live)), Some(CodeUnit(12)));

    // `pruned_dead` has a foldable branch, reachable before rewrite but pruned by `entry`.
    b.set_term(
        pruned_dead,
        Terminator::If {
            cond: Cond::Eq,
            lhs: x,
            rhs: Some(x),
            then_: d1,
            else_: d2,
        },
        Some(CodeUnit(22)),
    );
    b.set_term(d1, Terminator::Return(Some(x)), Some(CodeUnit(32)));
    b.set_term(d2, Terminator::Return(Some(x)), Some(CodeUnit(42)));

    let ir = b.finish().unwrap();
    dexrs_ir::verify(&ir).unwrap();

    let mut fuel = Fuel::new(100_000);
    let out = clean_cfg(&ir, &CfgDeobfOptions::default(), &mut fuel);
    let cleaned = out.ir.expect("entry opaque predicate should fold");
    dexrs_ir::verify(&cleaned).unwrap();
    assert_eq!(
        out.stats.opaque_branches_folded, 1,
        "pruned dead blocks must not inflate opaque_branches_folded"
    );
    assert_eq!(
        out.folds.len(),
        1,
        "pruned dead blocks must not emit FoldRecords"
    );
    assert_eq!(out.folds[0].at, CodeUnit(2));

    // m4 (case 2 — IR containing an already-unreachable orphan block with a foldable branch):
    // `orphan` is unreachable in `src`, so it must neither be folded nor counted.
    let mut b2 = IrBuilder::new(MethodId(44), meta(1));
    let e2 = b2.new_block(CodeUnit(0));
    let l2 = b2.new_block(CodeUnit(10));
    let d_arm = b2.new_block(CodeUnit(20));
    let orphan = b2.new_block(CodeUnit(50));
    let o1 = b2.new_block(CodeUnit(60));
    let o2 = b2.new_block(CodeUnit(70));
    let x2 = b2.new_param(TypeHint::Int32);
    b2.set_term(
        e2,
        Terminator::If {
            cond: Cond::Eq,
            lhs: x2,
            rhs: Some(x2),
            then_: l2,
            else_: d_arm,
        },
        Some(CodeUnit(4)),
    );
    b2.set_term(l2, Terminator::Return(Some(x2)), Some(CodeUnit(12)));
    b2.set_term(d_arm, Terminator::Return(Some(x2)), Some(CodeUnit(22)));
    b2.set_term(
        orphan,
        Terminator::If {
            cond: Cond::Eq,
            lhs: x2,
            rhs: Some(x2),
            then_: o1,
            else_: o2,
        },
        Some(CodeUnit(52)),
    );
    b2.set_term(o1, Terminator::Return(Some(x2)), Some(CodeUnit(62)));
    b2.set_term(o2, Terminator::Return(Some(x2)), Some(CodeUnit(72)));
    let ir_orphan = b2.finish().unwrap();

    let mut fuel2 = Fuel::new(100_000);
    let out2 = clean_cfg(&ir_orphan, &CfgDeobfOptions::default(), &mut fuel2);
    let cleaned2 = out2.ir.expect("reachable entry predicate should fold");
    dexrs_ir::verify(&cleaned2).unwrap();
    assert_eq!(
        out2.stats.opaque_branches_folded, 1,
        "unreachable orphan block must not inflate opaque_branches_folded"
    );
    assert_eq!(out2.folds.len(), 1);
    assert_eq!(out2.folds[0].at, CodeUnit(4));
}

#[test]
fn unflatten_bridge_targeting_self_trampoline_refuses_safely() {
    // m5: `disp` has a `self_trampoline` block (`tramp` -> `disp` via `default`), and a bridge
    // merge block `merge` -> `disp` whose `e2` arm sets `state = 99` (resolving to `default` =
    // `tramp`). `try_resolve_bridge` must reject `tramp` via `self_trampolines.contains(&target)`.
    let mut b = IrBuilder::new(MethodId(42), meta(1));
    let entry = b.new_block(CodeUnit(0));
    let disp = b.new_block(CodeUnit(4));
    let tramp = b.new_block(CodeUnit(8));
    let c0 = b.new_block(CodeUnit(12));
    let e1 = b.new_block(CodeUnit(16));
    let e2 = b.new_block(CodeUnit(20));
    let merge = b.new_block(CodeUnit(24));
    let c1 = b.new_block(CodeUnit(28));

    let p = b.new_param(TypeHint::Int32);
    let s0 = b.new_value(TypeHint::Int32);
    b.push_inst(
        entry,
        Op::Const {
            dst: s0,
            value: ConstValue::I32(0),
        },
        CodeUnit(0),
    );
    b.set_term(entry, Terminator::Goto(disp), Some(CodeUnit(2)));

    let st = b.new_value(TypeHint::Int32);
    let st_phi = b.push_inst(
        disp,
        Op::Phi {
            dst: st,
            args: Operands::EMPTY,
        },
        CodeUnit(4),
    );
    let table = b.add_switch_table(SwitchTable {
        cases: vec![
            SwitchCase { key: 0, target: c0 },
            SwitchCase { key: 1, target: c1 },
        ],
    });
    b.set_term(
        disp,
        Terminator::Switch {
            key: st,
            table,
            default: tramp,
        },
        Some(CodeUnit(6)),
    );

    // Self-trampoline: empty block reached only from `disp` jumping unconditionally back to `disp`.
    b.set_term(tramp, Terminator::Goto(disp), Some(CodeUnit(8)));

    b.set_term(
        c0,
        Terminator::If {
            cond: Cond::Ne,
            lhs: p,
            rhs: None,
            then_: e1,
            else_: e2,
        },
        Some(CodeUnit(12)),
    );

    let s1 = b.new_value(TypeHint::Int32);
    b.push_inst(
        e1,
        Op::Const {
            dst: s1,
            value: ConstValue::I32(1),
        },
        CodeUnit(16),
    );
    b.set_term(e1, Terminator::Goto(merge), Some(CodeUnit(18)));

    let s99 = b.new_value(TypeHint::Int32);
    b.push_inst(
        e2,
        Op::Const {
            dst: s99,
            value: ConstValue::I32(99),
        },
        CodeUnit(20),
    );
    b.set_term(e2, Terminator::Goto(merge), Some(CodeUnit(22)));

    let st_m = b.new_value(TypeHint::Int32);
    let st_m_phi = b.push_inst(
        merge,
        Op::Phi {
            dst: st_m,
            args: Operands::EMPTY,
        },
        CodeUnit(24),
    );
    b.set_term(merge, Terminator::Goto(disp), Some(CodeUnit(26)));

    let r1 = b.new_value(TypeHint::Int32);
    b.push_inst(
        c1,
        Op::Const {
            dst: r1,
            value: ConstValue::I32(7),
        },
        CodeUnit(28),
    );
    b.set_term(c1, Terminator::Return(Some(r1)), Some(CodeUnit(30)));

    let m_preds = b.preds(merge).to_vec();
    let m_args: Vec<_> = m_preds
        .iter()
        .map(|pr| if pr.block == e1 { s1 } else { s99 })
        .collect();
    b.set_phi_args(st_m_phi, &m_args);

    let d_preds = b.preds(disp).to_vec();
    let d_args: Vec<_> = d_preds
        .iter()
        .map(|pr| {
            if pr.block == entry {
                s0
            } else if pr.block == tramp {
                st
            } else {
                st_m
            }
        })
        .collect();
    b.set_phi_args(st_phi, &d_args);

    let ir = b.finish().unwrap();
    dexrs_ir::verify(&ir).unwrap();

    let mut fuel = Fuel::new(100_000);
    let out = clean_cfg(&ir, &CfgDeobfOptions::default(), &mut fuel);
    // `try_resolve_bridge` rejects `merge` (whose `e2` arm targets `tramp`), and partial
    // unflattening refuses redirecting `entry -> c0` because `c0` can reach `disp` (which
    // would risk creating a cycle/irreducible region while `disp` remains live).
    assert!(
        out.ir.is_none(),
        "partial unflatten must refuse cycle-reaching targets when bridge is rejected"
    );
}

#[test]
fn composed_cfg_sub_budget_exhaustion_preserves_string_decrypt_outcome() {
    // m6: In composed mode (`string-decrypt,cfg-deobf`), if `cfg-deobf` hits its own tight
    // `cfg-deobf.max-fuel` sub-budget without making changes while `string-decrypt` returns
    // `Unchanged` with main fuel remaining, the composed stage must NOT return
    // `StageOutcome::Refused { reason: "budget" }`.
    let mut b = IrBuilder::new(MethodId(43), meta(1));
    let entry = b.new_block(CodeUnit(0));
    let x = b.new_param(TypeHint::Int32);
    b.set_term(entry, Terminator::Return(Some(x)), Some(CodeUnit(0)));
    let ir = b.finish().unwrap();

    let available: [&dyn Plugin; 2] = [&PLUGIN, &CFG_PLUGIN];
    let plugin_opts =
        PluginOptions::resolve(&available, &[ID, CFG_ID], &["cfg-deobf.max-fuel=1"]).unwrap();
    let hooks = HookSet::collect(&available, &plugin_opts).unwrap();
    let stage = hooks.stage.expect("composed stage should be active");

    let program = Program::new();
    let facts = dexrs_deobf::EvalFacts::new();
    let lift = |_: MethodId, _: &mut Fuel| None;
    let cx = dexrs_plugin::StageCx {
        opts: &plugin_opts,
        jdk: None,
        pipelines: None,
        lift: &lift,
    };
    let mut fuel = Fuel::new(100_000);
    let outcome = stage.clean(&program, &facts, &ir, &cx, &mut fuel);
    assert!(
        !fuel.is_exhausted(),
        "main method fuel must still have ample budget remaining"
    );
    match outcome {
        dexrs_plugin::StageOutcome::Unchanged { record } => {
            assert_eq!(
                record.refusals.get("budget-share").copied(),
                Some(1),
                "sub-budget exhaustion should be noted as budget-share"
            );
            assert!(
                !record.refusals.contains_key("budget"),
                "whole-method budget refusal must not be recorded when main fuel remains"
            );
        }
        other => panic!("expected StageOutcome::Unchanged, got {other:?}"),
    }
}

// ---------------------------------------------------------------------------
// 7. NP Manager Static-Int Range, Dead-Write Promotion & Partial Unflattening
// ---------------------------------------------------------------------------

#[test]
fn unflatten_partial_sparse_switch_with_self_trampoline() {
    // Dalvik sparse-switch dispatcher with `default -> tramp -> disp` self-trampoline,
    // 2 cycle-reaching constant transitions (`entry -> 100 -> c100`, `c100 -> 200 -> c200`),
    // 1 direct-arm exit-only constant transition (`c150 -> 300 -> c300` which returns and
    // cannot reach `disp` or another switch target), and 1 dynamic transition
    // (`c200 -> dyn_state -> disp`), plus carried var `acc`.
    // Safe partial unflattening MUST refuse redirecting to `c100`/`c200` (which reach `disp`)
    // while still redirecting the direct-arm exit-only transition `c150 -> c300` with zero
    // irreducibility or malformed switch fallthrough!
    let mut b = IrBuilder::new(MethodId(50), meta(1));
    let entry = b.new_block(CodeUnit(0));
    let disp = b.new_block(CodeUnit(4));
    let tramp = b.new_block(CodeUnit(8));
    let c100 = b.new_block(CodeUnit(12));
    let c150 = b.new_block(CodeUnit(16));
    let c200 = b.new_block(CodeUnit(20));
    let c300 = b.new_block(CodeUnit(28));

    let dyn_state = b.new_param(TypeHint::Int32);
    let s100 = b.new_value(TypeHint::Int32);
    b.push_inst(
        entry,
        Op::Const {
            dst: s100,
            value: ConstValue::I32(100),
        },
        CodeUnit(0),
    );
    let acc0 = b.new_value(TypeHint::Int32);
    b.push_inst(
        entry,
        Op::Const {
            dst: acc0,
            value: ConstValue::I32(0),
        },
        CodeUnit(1),
    );
    b.set_term(entry, Terminator::Goto(disp), Some(CodeUnit(2)));

    let st = b.new_value(TypeHint::Int32);
    let st_phi = b.push_inst(
        disp,
        Op::Phi {
            dst: st,
            args: Operands::EMPTY,
        },
        CodeUnit(4),
    );
    let acc = b.new_value(TypeHint::Int32);
    let acc_phi = b.push_inst(
        disp,
        Op::Phi {
            dst: acc,
            args: Operands::EMPTY,
        },
        CodeUnit(4),
    );
    let table = b.add_switch_table(SwitchTable {
        cases: vec![
            SwitchCase {
                key: 100,
                target: c100,
            },
            SwitchCase {
                key: 150,
                target: c150,
            },
            SwitchCase {
                key: 200,
                target: c200,
            },
            SwitchCase {
                key: 300,
                target: c300,
            },
        ],
    });
    b.set_term(
        disp,
        Terminator::Switch {
            key: st,
            table,
            default: tramp,
        },
        Some(CodeUnit(6)),
    );

    // Self-trampoline: empty block reached only from `disp` jumping back to `disp`.
    b.set_term(tramp, Terminator::Goto(disp), Some(CodeUnit(8)));

    // case 100: acc = acc + 10; state = 200; goto disp (target `c200` reaches `disp`)
    let k10 = b.new_value(TypeHint::Int32);
    b.push_inst(
        c100,
        Op::Const {
            dst: k10,
            value: ConstValue::I32(10),
        },
        CodeUnit(12),
    );
    let acc1 = b.new_value(TypeHint::Int32);
    b.push_inst(
        c100,
        Op::Binary {
            dst: acc1,
            op: BinOp::Add,
            kind: NumKind::Int,
            lhs: acc,
            rhs: k10,
        },
        CodeUnit(13),
    );
    let s200 = b.new_value(TypeHint::Int32);
    b.push_inst(
        c100,
        Op::Const {
            dst: s200,
            value: ConstValue::I32(200),
        },
        CodeUnit(14),
    );
    b.set_term(c100, Terminator::Goto(disp), Some(CodeUnit(15)));

    // case 150: acc = acc + 15; state = 300; goto disp (direct arm targeting exit-only `c300`)
    let k15 = b.new_value(TypeHint::Int32);
    b.push_inst(
        c150,
        Op::Const {
            dst: k15,
            value: ConstValue::I32(15),
        },
        CodeUnit(16),
    );
    let acc15 = b.new_value(TypeHint::Int32);
    b.push_inst(
        c150,
        Op::Binary {
            dst: acc15,
            op: BinOp::Add,
            kind: NumKind::Int,
            lhs: acc,
            rhs: k15,
        },
        CodeUnit(17),
    );
    let s300 = b.new_value(TypeHint::Int32);
    b.push_inst(
        c150,
        Op::Const {
            dst: s300,
            value: ConstValue::I32(300),
        },
        CodeUnit(18),
    );
    b.set_term(c150, Terminator::Goto(disp), Some(CodeUnit(19)));

    // case 200: acc = acc + 20; state = dyn_state; goto disp
    let k20 = b.new_value(TypeHint::Int32);
    b.push_inst(
        c200,
        Op::Const {
            dst: k20,
            value: ConstValue::I32(20),
        },
        CodeUnit(20),
    );
    let acc2 = b.new_value(TypeHint::Int32);
    b.push_inst(
        c200,
        Op::Binary {
            dst: acc2,
            op: BinOp::Add,
            kind: NumKind::Int,
            lhs: acc,
            rhs: k20,
        },
        CodeUnit(22),
    );
    b.set_term(c200, Terminator::Goto(disp), Some(CodeUnit(24)));

    // case 300: return acc (exit-only target: cannot reach `disp`)
    b.set_term(c300, Terminator::Return(Some(acc)), Some(CodeUnit(28)));

    let d_preds = b.preds(disp).to_vec();
    let mut st_args = Vec::with_capacity(d_preds.len());
    let mut acc_args = Vec::with_capacity(d_preds.len());
    for p in d_preds {
        if p.block == entry {
            st_args.push(s100);
            acc_args.push(acc0);
        } else if p.block == tramp {
            st_args.push(st);
            acc_args.push(acc);
        } else if p.block == c100 {
            st_args.push(s200);
            acc_args.push(acc1);
        } else if p.block == c150 {
            st_args.push(s300);
            acc_args.push(acc15);
        } else {
            st_args.push(dyn_state);
            acc_args.push(acc2);
        }
    }
    b.set_phi_args(st_phi, &st_args);
    b.set_phi_args(acc_phi, &acc_args);

    let ir = b.finish().unwrap();
    dexrs_ir::verify(&ir).unwrap();
    assert_eq!(
        dexrs_deobf::cfg::is_reducible(&ir, &mut Fuel::new(100_000)),
        Ok(true)
    );

    let mut fuel = Fuel::new(100_000);
    let out = clean_cfg(&ir, &CfgDeobfOptions::default(), &mut fuel);
    let cleaned = out
        .ir
        .expect("partial unflattening should redirect exit-only c150 -> c300");
    dexrs_ir::verify(&cleaned).unwrap();
    assert_eq!(
        dexrs_deobf::cfg::is_reducible(&cleaned, &mut Fuel::new(100_000)),
        Ok(true),
        "partially unflattened CFG must stay strictly reducible"
    );
    assert_eq!(out.stats.dispatchers_unflattened, 1);
    assert_eq!(
        out.stats.transitions_rewired, 1,
        "only the exit-only direct-arm transition (c150 -> c300) should redirect"
    );
    assert!(
        has_switch(&cleaned),
        "dispatcher switch must survive for the dynamic/cycle edges"
    );
    // `entry` must still jump to `disp` (CodeUnit(4)).
    let entry_blk = cleaned.block(cleaned.entry).unwrap();
    let Terminator::Goto(entry_succ) = entry_blk.term else {
        panic!("expected entry Goto, got {:?}", entry_blk.term);
    };
    assert_eq!(
        cleaned.block(entry_succ).unwrap().start,
        CodeUnit(4),
        "entry -> c100 must not redirect while disp stays live"
    );
    // `c150` (CodeUnit(16)) must jump directly to `c300` (CodeUnit(28)).
    let c150_blk = cleaned
        .blocks
        .iter()
        .find(|blk| blk.start == CodeUnit(16))
        .expect("c150 block");
    let Terminator::Goto(c150_succ) = c150_blk.term else {
        panic!("expected c150 Goto, got {:?}", c150_blk.term);
    };
    assert_eq!(
        cleaned.block(c150_succ).unwrap().start,
        CodeUnit(28),
        "exit-only transition c150 should redirect directly to c300"
    );
}

const NP_MANAGER_SMALI: &str = r#"
.class public Lcfg/NpDemo;
.super Ljava/lang/Object;

.field public static f:I
.field public static g:I
.field public static sink:I

.method static constructor <clinit>()V
    .registers 1
    const/16 v0, 0x128
    sput v0, Lcfg/NpDemo;->f:I
    const/16 v0, 0x15
    sput v0, Lcfg/NpDemo;->g:I
    return-void
.end method

.method public static touch(I)V
    .registers 1
    sput p0, Lcfg/NpDemo;->sink:I
    return-void
.end method

.method public static npFlow()Ljava/lang/String;
    .registers 4
    sget v0, Lcfg/NpDemo;->f:I
    if-gtz v0, :after_decoy
    const/16 v1, 0x41
    sput v1, Lcfg/NpDemo;->f:I
    const-string v2, "DEAD_DECOY"
    return-object v2

    :after_decoy
    const/16 v1, 0xe9a
    div-int v1, v0, v1
    if-nez v1, :dead_div

    sget v2, Lcfg/NpDemo;->g:I
    or-int v2, v0, v2
    if-lez v2, :dead_or

    move v3, v0
    :dispatch
    sparse-switch v3, :sswitch_data
    goto :dispatch

    :case296
    const/4 v1, 0x1
    invoke-static {v1}, Lcfg/NpDemo;->touch(I)V
    const/16 v3, 0x1f4
    goto :dispatch

    :case500
    const-string v2, "LIVE_NP_MANAGER"
    return-object v2

    :dead_div
    const-string v2, "DEAD_DIV"
    return-object v2

    :dead_or
    const-string v2, "DEAD_OR"
    return-object v2

    :sswitch_data
    .sparse-switch
        0x128 -> :case296
        0x1f4 -> :case500
    .end sparse-switch
.end method
"#;

fn assemble_smali(tag: &str, src: &str) -> Option<Vec<u8>> {
    let lib = std::env::var_os("SMALI_LIB").map_or_else(|| PathBuf::from(JADX_LIB), PathBuf::from);
    if !lib.join("smali-3.0.10.jar").is_file() {
        eprintln!("skipped: no smali-3.0.10.jar in {}", lib.display());
        return None;
    }
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("dexrs-cfg-{tag}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("create temp dir");
    let smali_path = dir.join(format!("{tag}.smali"));
    let out_dex = dir.join("classes.dex");
    std::fs::write(&smali_path, src).expect("write smali");
    let run = Command::new("java")
        .arg("-cp")
        .arg(format!("{}/*", lib.display()))
        .arg("com.android.tools.smali.smali.Main")
        .args(["a", "--api", "26", "-o"])
        .arg(&out_dex)
        .arg(&smali_path)
        .output();
    let bytes = match run {
        Ok(o) if o.status.success() => Some(std::fs::read(&out_dex).expect("read classes.dex")),
        Ok(o) => panic!("smali failed: {}", String::from_utf8_lossy(&o.stderr)),
        Err(e) => {
            eprintln!("skipped: java cannot run: {e}");
            None
        }
    };
    let _ = std::fs::remove_dir_all(&dir);
    bytes
}

#[test]
fn np_manager_static_int_range_dead_write_promotion_and_unflatten() {
    let Some(dex_bytes) = assemble_smali("np_demo", NP_MANAGER_SMALI) else {
        return;
    };
    let artifact = Artifact::from_bytes("np.dex", Bytes::from(dex_bytes)).expect("open artifact");
    let entries = artifact.dex_entries().expect("entries");
    let mut program = Program::new();
    program.set_framework(framework()).expect("framework");
    for entry in &entries {
        program
            .add_dex_with(
                &entry.to_string(),
                entry.open().expect("dex"),
                Role::Primary,
                entry.is_art_loadable(),
            )
            .expect("add dex");
    }
    program.finish().expect("finish");
    program.build_xrefs();
    let s = program.symbols();
    let np_ty = s.lookup_type("Lcfg/NpDemo;").expect("Lcfg/NpDemo;");
    let np_cd = program.class(np_ty).expect("class def");
    let f_id = np_cd
        .fields
        .iter()
        .find(|fd| s.get_field(fd.id).and_then(|fs| s.get_string(fs.name)) == Some("f"))
        .expect("field f")
        .id;
    let np_flow_id = np_cd
        .methods
        .iter()
        .find(|md| s.get_method(md.id).and_then(|ms| s.get_string(ms.name)) == Some("npFlow"))
        .expect("method npFlow")
        .id;

    let available: [&dyn Plugin; 2] = [&PLUGIN, &CFG_PLUGIN];
    let lift = |m: MethodId, fuel: &mut Fuel| dexrs_lift::lift_method(&program, m, fuel).ok();

    // 1. Plain `string-decrypt` (WITHOUT `cfg-deobf`):
    //    `f` MUST NOT be promoted into `facts.statics` and `static_int_ranges` is NOT
    //    populated when `cfg-deobf` is disabled.
    let opts_sd = PluginOptions::resolve(&available, &[ID], &[]).unwrap();
    let cx_sd = dexrs_plugin::StageCx {
        opts: &opts_sd,
        jdk: None,
        pipelines: None,
        lift: &lift,
    };
    let scans_sd: Vec<_> = program
        .classes()
        .map(|cd| dexrs_deobf::scan_class(&program, cd.id, &cx_sd, &mut Fuel::new(10_000_000)))
        .collect();
    let facts_sd = dexrs_deobf::merge_scans(&program, scans_sd, &cx_sd, &mut Fuel::new(10_000_000));
    assert!(
        facts_sd.static_fact(f_id).is_none(),
        "plain string-decrypt must NOT promote static int fields with non-<clinit> writes"
    );
    assert!(
        facts_sd.static_int_ranges().is_empty(),
        "plain string-decrypt without cfg-deobf must not populate static_int_ranges"
    );

    // 2. With `cfg-deobf` enabled:
    //    `static_int_range` folds `if (f > 0)`, prunes the dead `f = 65` decoy write, and
    //    promotes `f == 296` into `facts.statics` (removing it from `static_int_ranges`).
    let opts_cfg = PluginOptions::resolve(&available, &[CFG_ID], &[]).unwrap();
    let cx_cfg = dexrs_plugin::StageCx {
        opts: &opts_cfg,
        jdk: None,
        pipelines: None,
        lift: &lift,
    };
    let scans_cfg: Vec<_> = program
        .classes()
        .map(|cd| dexrs_deobf::scan_class(&program, cd.id, &cx_cfg, &mut Fuel::new(10_000_000)))
        .collect();
    let facts_cfg =
        dexrs_deobf::merge_scans(&program, scans_cfg, &cx_cfg, &mut Fuel::new(10_000_000));
    assert_eq!(
        facts_cfg.static_value(f_id, np_flow_id),
        Some(&dexrs_deobf::WireValue::Int(296)),
        "dead-write promotion should prove f == 296"
    );
    assert!(
        !facts_cfg.static_int_ranges().contains_key(&f_id),
        "promoted field f should be removed from static_int_ranges"
    );

    // 3. End-to-end decompile under BOTH standalone `cfg-deobf` and composed
    //    `string-decrypt,cfg-deobf`: opaque predicates folded, dead branches pruned, switch
    //    unflattened!
    for plugins in [&[CFG_ID][..], &[ID, CFG_ID][..]] {
        let plugin_opts = PluginOptions::resolve(&available, plugins, &[]).unwrap();
        let hooks = HookSet::collect(&available, &plugin_opts).unwrap();
        let opts = DecompileOptions {
            plugins: plugin_opts,
            ..DecompileOptions::default()
        };
        let plan = dexrs_decompile::plan(&program, &opts, &hooks);
        let out = dexrs_decompile::decompile_unit(
            &program,
            &plan,
            dexrs_idioms::UnitId(0),
            &opts,
            &hooks,
        )
        .expect("decompile NpDemo");
        let flow = method_slice(&out.text, "npFlow(");
        assert!(flow.contains("LIVE_NP_MANAGER"), "{plugins:?}:\n{flow}");
        assert!(flow.contains("touch(1)"), "{plugins:?}:\n{flow}");
        assert!(!flow.contains("DEAD_DECOY"), "{plugins:?}:\n{flow}");
        assert!(!flow.contains("DEAD_DIV"), "{plugins:?}:\n{flow}");
        assert!(!flow.contains("DEAD_OR"), "{plugins:?}:\n{flow}");
        assert!(
            !flow.contains("switch"),
            "switch should be completely unflattened for {plugins:?}:\n{flow}"
        );
    }
}

// ---------------------------------------------------------------------------
// 8. Reducibility, 0-arg `()I` Helpers & Post-Promotion `<clinit>` Table Recovery
// ---------------------------------------------------------------------------

#[test]
fn is_reducible_detects_irreducible_cycles_and_partial_unflatten_preserves_reducibility() {
    // 1. Classic 2-entry irreducible loop: entry -> {a, b}, a -> b, b -> a, b -> exit.
    let mut bi = IrBuilder::new(MethodId(60), meta(2));
    let entry = bi.new_block(CodeUnit(0));
    let blk_a = bi.new_block(CodeUnit(4));
    let blk_b = bi.new_block(CodeUnit(8));
    let exit = bi.new_block(CodeUnit(12));
    let p = bi.new_param(TypeHint::Int32);
    let q = bi.new_param(TypeHint::Int32);
    bi.set_term(
        entry,
        Terminator::If {
            cond: Cond::Ne,
            lhs: p,
            rhs: None,
            then_: blk_a,
            else_: blk_b,
        },
        Some(CodeUnit(0)),
    );
    bi.set_term(blk_a, Terminator::Goto(blk_b), Some(CodeUnit(4)));
    bi.set_term(
        blk_b,
        Terminator::If {
            cond: Cond::Ne,
            lhs: q,
            rhs: None,
            then_: blk_a,
            else_: exit,
        },
        Some(CodeUnit(8)),
    );
    bi.set_term(exit, Terminator::Return(Some(p)), Some(CodeUnit(12)));
    let ir_irred = bi.finish().unwrap();
    dexrs_ir::verify(&ir_irred).unwrap();
    assert_eq!(
        dexrs_deobf::cfg::is_reducible(&ir_irred, &mut Fuel::new(100_000)),
        Ok(false),
        "2-entry cycle must be classified irreducible"
    );

    // 2. Partial unflattening on a dispatcher where:
    //    - redirecting `arm_const -> c1` would create a 2-entry irreducible cycle
    //      (`entry -> {arm_const -> c1, arm_dyn -> disp}`, `c1 -> disp`, `disp -> c1`),
    //    - redirecting nested `c1_exit -> c2` while `c1` stays in the loop would trigger a
    //      malformed switch-fallthrough hoist,
    //    - while direct switch arm `c3 -> c2` (return 99) is a safe exit-only transition.
    let mut b = IrBuilder::new(MethodId(61), meta(2));
    let e = b.new_block(CodeUnit(0));
    let arm_const = b.new_block(CodeUnit(4));
    let arm_dyn = b.new_block(CodeUnit(8));
    let disp = b.new_block(CodeUnit(12));
    let c1 = b.new_block(CodeUnit(16));
    let c1_loop = b.new_block(CodeUnit(20));
    let c1_exit = b.new_block(CodeUnit(24));
    let c3 = b.new_block(CodeUnit(26));
    let c2 = b.new_block(CodeUnit(28));

    let cond1 = b.new_param(TypeHint::Int32);
    let dyn_st = b.new_param(TypeHint::Int32);
    b.set_term(
        e,
        Terminator::If {
            cond: Cond::Ne,
            lhs: cond1,
            rhs: None,
            then_: arm_const,
            else_: arm_dyn,
        },
        Some(CodeUnit(0)),
    );
    let k1_a = b.new_value(TypeHint::Int32);
    b.push_inst(
        arm_const,
        Op::Const {
            dst: k1_a,
            value: ConstValue::I32(1),
        },
        CodeUnit(4),
    );
    b.set_term(arm_const, Terminator::Goto(disp), Some(CodeUnit(6)));
    b.set_term(arm_dyn, Terminator::Goto(disp), Some(CodeUnit(8)));

    let st = b.new_value(TypeHint::Int32);
    let st_phi = b.push_inst(
        disp,
        Op::Phi {
            dst: st,
            args: Operands::EMPTY,
        },
        CodeUnit(12),
    );
    let table = b.add_switch_table(SwitchTable {
        cases: vec![
            SwitchCase { key: 1, target: c1 },
            SwitchCase { key: 2, target: c2 },
            SwitchCase { key: 3, target: c3 },
        ],
    });
    b.set_term(
        disp,
        Terminator::Switch {
            key: st,
            table,
            default: c2,
        },
        Some(CodeUnit(14)),
    );

    b.set_term(
        c1,
        Terminator::If {
            cond: Cond::Ne,
            lhs: dyn_st,
            rhs: None,
            then_: c1_loop,
            else_: c1_exit,
        },
        Some(CodeUnit(16)),
    );
    let k1_loop = b.new_value(TypeHint::Int32);
    b.push_inst(
        c1_loop,
        Op::Const {
            dst: k1_loop,
            value: ConstValue::I32(1),
        },
        CodeUnit(20),
    );
    b.set_term(c1_loop, Terminator::Goto(disp), Some(CodeUnit(22)));

    let k2_exit = b.new_value(TypeHint::Int32);
    b.push_inst(
        c1_exit,
        Op::Const {
            dst: k2_exit,
            value: ConstValue::I32(2),
        },
        CodeUnit(24),
    );
    b.set_term(c1_exit, Terminator::Goto(disp), Some(CodeUnit(25)));

    let k2_c3 = b.new_value(TypeHint::Int32);
    b.push_inst(
        c3,
        Op::Const {
            dst: k2_c3,
            value: ConstValue::I32(2),
        },
        CodeUnit(26),
    );
    b.set_term(c3, Terminator::Goto(disp), Some(CodeUnit(27)));

    let r99 = b.new_value(TypeHint::Int32);
    b.push_inst(
        c2,
        Op::Const {
            dst: r99,
            value: ConstValue::I32(99),
        },
        CodeUnit(28),
    );
    b.set_term(c2, Terminator::Return(Some(r99)), Some(CodeUnit(30)));

    let preds = b.preds(disp).to_vec();
    let args: Vec<_> = preds
        .iter()
        .map(|pr| {
            if pr.block == arm_const {
                k1_a
            } else if pr.block == arm_dyn {
                dyn_st
            } else if pr.block == c1_loop {
                k1_loop
            } else if pr.block == c1_exit {
                k2_exit
            } else {
                k2_c3
            }
        })
        .collect();
    b.set_phi_args(st_phi, &args);

    let ir = b.finish().unwrap();
    dexrs_ir::verify(&ir).unwrap();
    assert_eq!(
        dexrs_deobf::cfg::is_reducible(&ir, &mut Fuel::new(100_000)),
        Ok(true),
        "flattened dispatcher CFG starts reducible"
    );

    let mut fuel = Fuel::new(100_000);
    let out = clean_cfg(&ir, &CfgDeobfOptions::default(), &mut fuel);
    let cleaned = out
        .ir
        .expect("direct-arm exit-only transition c3 -> c2 should still redirect");
    dexrs_ir::verify(&cleaned).unwrap();
    assert_eq!(
        dexrs_deobf::cfg::is_reducible(&cleaned, &mut Fuel::new(100_000)),
        Ok(true),
        "partial unflatten must preserve reducibility (zero irreducibility)"
    );
    assert_eq!(
        out.stats.transitions_rewired, 1,
        "only the direct-arm exit-only c3 -> c2 transition may redirect"
    );
    assert!(has_switch(&cleaned));
}

fn assemble_smali_files(tag: &str, files: &[(&str, &str)]) -> Option<Vec<u8>> {
    assemble_smali_files_api(tag, "26", files)
}

fn assemble_smali_files_api(tag: &str, api: &str, files: &[(&str, &str)]) -> Option<Vec<u8>> {
    let lib = std::env::var_os("SMALI_LIB").map_or_else(|| PathBuf::from(JADX_LIB), PathBuf::from);
    if !lib.join("smali-3.0.10.jar").is_file() {
        eprintln!("skipped: no smali-3.0.10.jar in {}", lib.display());
        return None;
    }
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("dexrs-cfg-{tag}-{}", std::process::id()));
    let smali_dir = dir.join("smali");
    std::fs::create_dir_all(&smali_dir).expect("create smali dir");
    for &(name, src) in files {
        std::fs::write(smali_dir.join(name), src).expect("write smali file");
    }
    let out_dex = dir.join("classes.dex");
    let run = Command::new("java")
        .arg("-cp")
        .arg(format!("{}/*", lib.display()))
        .arg("com.android.tools.smali.smali.Main")
        .args(["a", "--api", api, "-o"])
        .arg(&out_dex)
        .arg(&smali_dir)
        .output();
    let bytes = match run {
        Ok(o) if o.status.success() => Some(std::fs::read(&out_dex).expect("read classes.dex")),
        Ok(o) => panic!("smali failed: {}", String::from_utf8_lossy(&o.stderr)),
        Err(e) => {
            eprintln!("skipped: java cannot run: {e}");
            None
        }
    };
    let _ = std::fs::remove_dir_all(&dir);
    bytes
}

const NP_INT_HELPER_SMALI: &str = r#"
.class public Lcfg/NpHelper;
.super Ljava/lang/Object;

.field public static flag:I

.method static constructor <clinit>()V
    .registers 1
    const/16 v0, 0x128
    sput v0, Lcfg/NpHelper;->flag:I
    return-void
.end method

# NP Manager 0-arg `()I` helper: return 0xFFFFFDC3 ^ NpHelper.flag
.method public static m49()I
    .registers 2
    sget v0, Lcfg/NpHelper;->flag:I
    const/16 v1, -0x23d
    xor-int/2addr v0, v1
    return v0
.end method

# Decoy write guarded by opaque `if (m49() >= 0)` (always false because flag in {65, 296} >= 0
# and 0xFFFFFDC3 < 0 => m49() < 0 for every possible value of flag!)
.method public static check()Ljava/lang/String;
    .registers 2
    invoke-static {}, Lcfg/NpHelper;->m49()I
    move-result v0
    if-ltz v0, :live_branch
    const/16 v1, 0x41
    sput v1, Lcfg/NpHelper;->flag:I
    const-string v1, "DEAD_HELPER"
    return-object v1

    :live_branch
    const-string v1, "LIVE_HELPER"
    return-object v1
.end method
"#;

#[test]
fn np_manager_zero_arg_int_helper_folds_opaque_and_promotes_decoy_writes() {
    let Some(dex_bytes) = assemble_smali("np_helper", NP_INT_HELPER_SMALI) else {
        return;
    };
    let artifact = Artifact::from_bytes("np_helper.dex", Bytes::from(dex_bytes)).expect("artifact");
    let entries = artifact.dex_entries().expect("entries");
    let mut program = Program::new();
    program.set_framework(framework()).expect("framework");
    for entry in &entries {
        program
            .add_dex_with(
                &entry.to_string(),
                entry.open().expect("dex"),
                Role::Primary,
                entry.is_art_loadable(),
            )
            .expect("add dex");
    }
    program.finish().expect("finish");
    program.build_xrefs();
    let s = program.symbols();
    let ty = s.lookup_type("Lcfg/NpHelper;").expect("Lcfg/NpHelper;");
    let cd = program.class(ty).expect("class def");
    let flag_id = cd
        .fields
        .iter()
        .find(|fd| s.get_field(fd.id).and_then(|fs| s.get_string(fs.name)) == Some("flag"))
        .expect("field flag")
        .id;
    let m49_id = cd
        .methods
        .iter()
        .find(|md| s.get_method(md.id).and_then(|ms| s.get_string(ms.name)) == Some("m49"))
        .expect("method m49")
        .id;
    let check_id = cd
        .methods
        .iter()
        .find(|md| s.get_method(md.id).and_then(|ms| s.get_string(ms.name)) == Some("check"))
        .expect("method check")
        .id;

    let available: [&dyn Plugin; 2] = [&PLUGIN, &CFG_PLUGIN];
    let lift = |m: MethodId, fuel: &mut Fuel| dexrs_lift::lift_method(&program, m, fuel).ok();
    let opts_cfg = PluginOptions::resolve(&available, &[CFG_ID], &[]).unwrap();
    let cx_cfg = dexrs_plugin::StageCx {
        opts: &opts_cfg,
        jdk: None,
        pipelines: None,
        lift: &lift,
    };
    let scans: Vec<_> = program
        .classes()
        .map(|c| dexrs_deobf::scan_class(&program, c.id, &cx_cfg, &mut Fuel::new(10_000_000)))
        .collect();
    let facts = dexrs_deobf::merge_scans(&program, scans, &cx_cfg, &mut Fuel::new(10_000_000));

    // `flag` must be promoted to exact `0x128` (296) once `m49()` folds `if (m49() >= 0)`.
    assert_eq!(
        facts.static_value(flag_id, check_id),
        Some(&dexrs_deobf::WireValue::Int(0x128)),
        "0-arg ()I helper should fold guard and promote decoy-written flag to 296"
    );
    let helper_range = facts
        .int_helper_range(m49_id, check_id)
        .expect("m49() should have a recorded int_helper_range");
    let expected = 0x128_i32 ^ (-0x23d_i32);
    assert_eq!(helper_range.min, expected);
    assert_eq!(helper_range.max, expected);

    // End-to-end decompilation under `cfg-deobf`: dead branch gone!
    let hooks = HookSet::collect(&available, &opts_cfg).unwrap();
    let decomp_opts = DecompileOptions {
        plugins: opts_cfg,
        ..DecompileOptions::default()
    };
    let plan = dexrs_decompile::plan(&program, &decomp_opts, &hooks);
    let out = dexrs_decompile::decompile_unit(
        &program,
        &plan,
        dexrs_idioms::UnitId(0),
        &decomp_opts,
        &hooks,
    )
    .expect("decompile NpHelper");
    let check_java = method_slice(&out.text, "check(");
    assert!(check_java.contains("LIVE_HELPER"), "{check_java}");
    assert!(!check_java.contains("DEAD_HELPER"), "{check_java}");
}

const TABLE_FLAG_SMALI: &str = r"
.class public Lcfg/TableFlag;
.super Ljava/lang/Object;

.field public static gate:I

.method static constructor <clinit>()V
    .registers 1
    const/16 v0, 0x10
    sput v0, Lcfg/TableFlag;->gate:I
    return-void
.end method
";

const TABLE_HOST_SMALI: &str = r"
.class public Lcfg/TableHost;
.super Ljava/lang/Object;

.field public static short:[S
.field public static looper:Landroid/os/Looper;

.method static constructor <clinit>()V
    .registers 2
    # Non-whitelisted framework call stops initial <clinit> simulation before `sput-object short`!
    invoke-static {}, Landroid/os/Looper;->getMainLooper()Landroid/os/Looper;
    move-result-object v0
    sput-object v0, Lcfg/TableHost;->looper:Landroid/os/Looper;

    # Flattened switch + opaque predicate over `TableFlag.gate`
    const/4 v0, 0x0
    :dispatch
    packed-switch v0, :sw_data
    goto :dispatch

    :case0
    sget v1, Lcfg/TableFlag;->gate:I
    if-gtz v1, :case1_next
    const/4 v0, 0x2
    goto :dispatch
    :case1_next
    const/4 v0, 0x1
    goto :dispatch

    :case1
    const/4 v1, 0x4
    new-array v1, v1, [S
    fill-array-data v1, :short_data
    sput-object v1, Lcfg/TableHost;->short:[S
    return-void

    :case2
    return-void

    :sw_data
    .packed-switch 0x0
        :case0
        :case1
        :case2
    .end packed-switch

    :short_data
    .array-data 2
        0x0as
        0x14s
        0x1es
        0x28s
    .end array-data
.end method

.method public static readThird()S
    .registers 2
    sget-object v0, Lcfg/TableHost;->short:[S
    const/4 v1, 0x2
    aget-short v0, v0, v1
    return v0
.end method
";

const TABLE_CATCH_SMALI: &str = r"
.class public Lcfg/TableCatch;
.super Ljava/lang/Object;

.field public static bad:[S
.field public static looper:Landroid/os/Looper;

.method static constructor <clinit>()V
    .registers 2
    :try_start
    invoke-static {}, Landroid/os/Looper;->getMainLooper()Landroid/os/Looper;
    move-result-object v0
    sput-object v0, Lcfg/TableCatch;->looper:Landroid/os/Looper;
    const/4 v1, 0x2
    new-array v1, v1, [S
    fill-array-data v1, :bad_data
    sput-object v1, Lcfg/TableCatch;->bad:[S
    :try_end
    .catch Ljava/lang/Throwable; {:try_start .. :try_end} :catch_all
    return-void

    :catch_all
    move-exception v0
    # Catch handler returns normally, bypassing `sput-object bad`: MUST NOT recover!
    return-void

    :bad_data
    .array-data 2
        0x01s
        0x02s
    .end array-data
.end method
";

#[test]
fn post_promotion_clinit_fill_array_data_table_recovery() {
    let Some(dex_bytes) = assemble_smali_files(
        "clinit_table",
        &[
            ("TableFlag.smali", TABLE_FLAG_SMALI),
            ("TableHost.smali", TABLE_HOST_SMALI),
            ("TableCatch.smali", TABLE_CATCH_SMALI),
        ],
    ) else {
        return;
    };
    let artifact =
        Artifact::from_bytes("clinit_table.dex", Bytes::from(dex_bytes)).expect("artifact");
    let entries = artifact.dex_entries().expect("entries");
    let mut program = Program::new();
    program.set_framework(framework()).expect("framework");
    for entry in &entries {
        program
            .add_dex_with(
                &entry.to_string(),
                entry.open().expect("dex"),
                Role::Primary,
                entry.is_art_loadable(),
            )
            .expect("add dex");
    }
    program.finish().expect("finish");
    program.build_xrefs();
    let s = program.symbols();
    let host_ty = s.lookup_type("Lcfg/TableHost;").expect("Lcfg/TableHost;");
    let host_cd = program.class(host_ty).expect("TableHost def");
    let short_id = host_cd
        .fields
        .iter()
        .find(|fd| s.get_field(fd.id).and_then(|fs| s.get_string(fs.name)) == Some("short"))
        .expect("field short")
        .id;
    let read_id = host_cd
        .methods
        .iter()
        .find(|md| s.get_method(md.id).and_then(|ms| s.get_string(ms.name)) == Some("readThird"))
        .expect("method readThird")
        .id;

    let catch_ty = s.lookup_type("Lcfg/TableCatch;").expect("Lcfg/TableCatch;");
    let catch_cd = program.class(catch_ty).expect("TableCatch def");
    let bad_id = catch_cd
        .fields
        .iter()
        .find(|fd| s.get_field(fd.id).and_then(|fs| s.get_string(fs.name)) == Some("bad"))
        .expect("field bad")
        .id;

    let available: [&dyn Plugin; 2] = [&PLUGIN, &CFG_PLUGIN];
    let lift = |m: MethodId, fuel: &mut Fuel| dexrs_lift::lift_method(&program, m, fuel).ok();

    // 1. Plain `string-decrypt` (without `cfg-deobf`): initial `<clinit>` simulation stops at
    //    `Looper.getMainLooper()`, so `short` is NOT in `facts.statics`.
    let opts_sd = PluginOptions::resolve(&available, &[ID], &[]).unwrap();
    let cx_sd = dexrs_plugin::StageCx {
        opts: &opts_sd,
        jdk: None,
        pipelines: None,
        lift: &lift,
    };
    let scans_sd: Vec<_> = program
        .classes()
        .map(|c| dexrs_deobf::scan_class(&program, c.id, &cx_sd, &mut Fuel::new(10_000_000)))
        .collect();
    let facts_sd = dexrs_deobf::merge_scans(&program, scans_sd, &cx_sd, &mut Fuel::new(10_000_000));
    assert!(
        facts_sd.static_fact(short_id).is_none(),
        "without cfg-deobf, unmodelled Looper.getMainLooper stops <clinit> simulation"
    );

    // 2. Composed `string-decrypt,cfg-deobf`: post-promotion `<clinit>` table recovery cleans
    //    the flattened `<clinit>`, proves `sput-object short` dominates every reachable
    //    `return`, and recovers `short = [10, 20, 30, 40]`, while refusing `TableCatch.bad`!
    let opts_both = PluginOptions::resolve(&available, &[ID, CFG_ID], &[]).unwrap();
    let cx_both = dexrs_plugin::StageCx {
        opts: &opts_both,
        jdk: None,
        pipelines: None,
        lift: &lift,
    };
    let scans_both: Vec<_> = program
        .classes()
        .map(|c| dexrs_deobf::scan_class(&program, c.id, &cx_both, &mut Fuel::new(10_000_000)))
        .collect();
    let facts_both =
        dexrs_deobf::merge_scans(&program, scans_both, &cx_both, &mut Fuel::new(10_000_000));
    assert_eq!(
        facts_both.static_value(short_id, read_id),
        Some(&dexrs_deobf::WireValue::Array(
            dexrs_deobf::WireArray::Short(vec![10, 20, 30, 40])
        )),
        "post-promotion <clinit> recovery must recover TableHost.short:[S"
    );
    assert!(
        facts_both.static_fact(bad_id).is_none(),
        "catch-handler normal return bypassing sput-object must NOT be recovered"
    );

    // 3. End-to-end decompilation of `TableHost`: `readThird()` folds `short[2]` to `30`!
    let hooks = HookSet::collect(&available, &opts_both).unwrap();
    let decomp_opts = DecompileOptions {
        plugins: opts_both,
        ..DecompileOptions::default()
    };
    let plan = dexrs_decompile::plan(&program, &decomp_opts, &hooks);
    let host_unit = plan
        .units()
        .iter()
        .enumerate()
        .find_map(|(idx, _)| {
            let text = dexrs_decompile::decompile_unit(
                &program,
                &plan,
                dexrs_idioms::UnitId(idx as u32),
                &decomp_opts,
                &hooks,
            )
            .ok()?
            .text;
            text.contains("class TableHost").then_some(text)
        })
        .expect("decompiled TableHost");
    let read_java = method_slice(&host_unit, "readThird(");
    assert!(
        read_java.contains("30"),
        "TableHost.readThird() should fold short[2] to 30:\n{read_java}"
    );
}

const HASHCODE_PROXY_SMALI: &str = r#"
.class public Lcfg/HashProxy;
.super Ljava/lang/Object;

.field public static sink:I

.method public static h(Ljava/lang/Object;)I
    .registers 2
    check-cast p0, Ljava/lang/String;
    invoke-virtual {p0}, Ljava/lang/String;->hashCode()I
    move-result v0
    return v0
.end method

.method public static hObj(Ljava/lang/Object;)I
    .registers 2
    invoke-virtual {p0}, Ljava/lang/Object;->hashCode()I
    move-result v0
    return v0
.end method

.method public static touch(I)V
    .registers 1
    sput p0, Lcfg/HashProxy;->sink:I
    return-void
.end method

.method public static flow()Ljava/lang/String;
    .registers 3
    # "abc".hashCode() == 96354 == 0x17862
    const-string v0, "abc"
    invoke-static {v0}, Lcfg/HashProxy;->h(Ljava/lang/Object;)I
    move-result v0

    :dispatch
    sparse-switch v0, :sw_data
    goto :dispatch

    :case_abc
    const/4 v1, 0x1
    invoke-static {v1}, Lcfg/HashProxy;->touch(I)V
    # "def".hashCode() == 99333 == 0x18405
    const-string v0, "def"
    invoke-static {v0}, Lcfg/HashProxy;->hObj(Ljava/lang/Object;)I
    move-result v0
    goto :dispatch

    :case_def
    const/4 v1, 0x2
    invoke-static {v1}, Lcfg/HashProxy;->touch(I)V
    # "ghi".hashCode() == 102312 == 0x18fa8 (direct String.hashCode())
    const-string v0, "ghi"
    invoke-virtual {v0}, Ljava/lang/String;->hashCode()I
    move-result v0
    goto :dispatch

    :case_ghi
    const-string v2, "HASH_PROXY_OK"
    return-object v2

    :sw_data
    .sparse-switch
        0x17862 -> :case_abc
        0x18405 -> :case_def
        0x18fa8 -> :case_ghi
    .end sparse-switch
.end method
"#;

#[test]
fn hashcode_proxy_folds_state_ids_and_unflattens_switch() {
    let Some(dex_bytes) = assemble_smali("hash_proxy", HASHCODE_PROXY_SMALI) else {
        return;
    };
    let artifact =
        Artifact::from_bytes("hash_proxy.dex", Bytes::from(dex_bytes)).expect("artifact");
    let entries = artifact.dex_entries().expect("entries");
    let mut program = Program::new();
    program.set_framework(framework()).expect("framework");
    for entry in &entries {
        program
            .add_dex_with(
                &entry.to_string(),
                entry.open().expect("dex"),
                Role::Primary,
                entry.is_art_loadable(),
            )
            .expect("add dex");
    }
    program.finish().expect("finish");
    program.build_xrefs();
    let s = program.symbols();
    let ty = s.lookup_type("Lcfg/HashProxy;").expect("Lcfg/HashProxy;");
    let cd = program.class(ty).expect("HashProxy def");
    let h_id = cd
        .methods
        .iter()
        .find(|md| s.get_method(md.id).and_then(|ms| s.get_string(ms.name)) == Some("h"))
        .expect("method h")
        .id;
    let h_obj_id = cd
        .methods
        .iter()
        .find(|md| s.get_method(md.id).and_then(|ms| s.get_string(ms.name)) == Some("hObj"))
        .expect("method hObj")
        .id;

    let available: [&dyn Plugin; 2] = [&PLUGIN, &CFG_PLUGIN];
    let lift = |m: MethodId, fuel: &mut Fuel| dexrs_lift::lift_method(&program, m, fuel).ok();

    // 1. Plain `string-decrypt` (without `cfg-deobf`) does NOT populate `hashcode_proxies`.
    let opts_sd = PluginOptions::resolve(&available, &[ID], &[]).unwrap();
    let cx_sd = dexrs_plugin::StageCx {
        opts: &opts_sd,
        jdk: None,
        pipelines: None,
        lift: &lift,
    };
    let scans_sd: Vec<_> = program
        .classes()
        .map(|c| dexrs_deobf::scan_class(&program, c.id, &cx_sd, &mut Fuel::new(10_000_000)))
        .collect();
    let facts_sd = dexrs_deobf::merge_scans(&program, scans_sd, &cx_sd, &mut Fuel::new(10_000_000));
    assert!(!facts_sd.is_hashcode_proxy(h_id));
    assert!(!facts_sd.is_hashcode_proxy(h_obj_id));

    // 2. With `cfg-deobf`, both `h` and `hObj` are recognized as pure 1-arg `hashCode()` proxies.
    let opts_cfg = PluginOptions::resolve(&available, &[CFG_ID], &[]).unwrap();
    let cx_cfg = dexrs_plugin::StageCx {
        opts: &opts_cfg,
        jdk: None,
        pipelines: None,
        lift: &lift,
    };
    let scans_cfg: Vec<_> = program
        .classes()
        .map(|c| dexrs_deobf::scan_class(&program, c.id, &cx_cfg, &mut Fuel::new(10_000_000)))
        .collect();
    let facts_cfg =
        dexrs_deobf::merge_scans(&program, scans_cfg, &cx_cfg, &mut Fuel::new(10_000_000));
    assert!(
        facts_cfg.is_hashcode_proxy(h_id),
        "String check-cast hashCode proxy must be recorded"
    );
    assert!(
        facts_cfg.is_hashcode_proxy(h_obj_id),
        "Object.hashCode proxy must be recorded"
    );

    // 3. End-to-end decompilation under BOTH standalone `cfg-deobf` and composed
    //    `string-decrypt,cfg-deobf`: switch dispatcher completely unflattened!
    for plugins in [&[CFG_ID][..], &[ID, CFG_ID][..]] {
        let plugin_opts = PluginOptions::resolve(&available, plugins, &[]).unwrap();
        let hooks = HookSet::collect(&available, &plugin_opts).unwrap();
        let decomp_opts = DecompileOptions {
            plugins: plugin_opts,
            ..DecompileOptions::default()
        };
        let plan = dexrs_decompile::plan(&program, &decomp_opts, &hooks);
        let out = dexrs_decompile::decompile_unit(
            &program,
            &plan,
            dexrs_idioms::UnitId(0),
            &decomp_opts,
            &hooks,
        )
        .expect("decompile HashProxy");
        let flow = method_slice(&out.text, "flow(");
        assert!(flow.contains("touch(1)"), "{plugins:?}:\n{flow}");
        assert!(flow.contains("touch(2)"), "{plugins:?}:\n{flow}");
        assert!(flow.contains("HASH_PROXY_OK"), "{plugins:?}:\n{flow}");
        assert!(
            !flow.contains("switch"),
            "hashCode-proxy switch should unflatten for {plugins:?}:\n{flow}"
        );
    }
}

const PREFIX_PROXY_SMALI: &str = r"
.class public Lcfg/PrefixProxy;
.super Ljava/lang/Object;

.method public static h(Ljava/lang/Object;)I
    .registers 2
    invoke-virtual {p0}, Ljava/lang/Object;->hashCode()I
    move-result v0
    return v0
.end method
";

const PREFIX_SERVICE_SMALI: &str = r#"
.class public Lcfg/PrefixService;
.super Ljava/lang/Object;

.field public static short:[S
.field public static looper:Landroid/os/Looper;
.field public static dynState:I

.method static constructor <clinit>()V
    .registers 2
    # "s0".hashCode() == 3613 == 0xe1d
    const-string v0, "s0"
    invoke-static {v0}, Lcfg/PrefixProxy;->h(Ljava/lang/Object;)I
    move-result v0

    :dispatch
    sparse-switch v0, :sw_data
    goto :dispatch

    :case_table
    const/4 v1, 0x5
    new-array v1, v1, [S
    fill-array-data v1, :short_data
    sput-object v1, Lcfg/PrefixService;->short:[S
    # "s1".hashCode() == 3614 == 0xe1e
    const-string v0, "s1"
    invoke-static {v0}, Lcfg/PrefixProxy;->h(Ljava/lang/Object;)I
    move-result v0
    goto :dispatch

    :case_dyn
    invoke-static {}, Landroid/os/Looper;->getMainLooper()Landroid/os/Looper;
    move-result-object v1
    sput-object v1, Lcfg/PrefixService;->looper:Landroid/os/Looper;
    # Dynamic state keeps the switch dispatcher alive after the entry prefix!
    sget v0, Lcfg/PrefixService;->dynState:I
    goto :dispatch

    :case_ret
    return-void

    :sw_data
    .sparse-switch
        0xe1d -> :case_table
        0xe1e -> :case_dyn
        0xe1f -> :case_ret
    .end sparse-switch

    :short_data
    .array-data 2
        0x68s
        0x65s
        0x6cs
        0x6cs
        0x6fs
    .end array-data
.end method

.method public static setDynState(I)V
    .registers 1
    sput p0, Lcfg/PrefixService;->dynState:I
    return-void
.end method

.method public static decode(III)Ljava/lang/String;
    .registers 8
    sget-object v0, Lcfg/PrefixService;->short:[S
    new-array v1, p1, [C
    const/4 v2, 0x0
    :loop
    if-ge v2, p1, :done
    add-int v3, p0, v2
    aget-short v3, v0, v3
    xor-int/2addr v3, p2
    int-to-char v3, v3
    aput-char v3, v1, v2
    add-int/lit8 v2, v2, 0x1
    goto :loop
    :done
    new-instance v3, Ljava/lang/String;
    invoke-direct {v3, v1}, Ljava/lang/String;-><init>([C)V
    return-object v3
.end method

.method public static greeting()Ljava/lang/String;
    .registers 3
    const/4 v0, 0x0
    const/4 v1, 0x5
    const/16 v2, 0x20
    invoke-static {v0, v1, v2}, Lcfg/PrefixService;->decode(III)Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method
"#;

const PREFIX_CATCH_SMALI: &str = r#"
.class public Lcfg/PrefixCatch;
.super Ljava/lang/Object;

.field public static bad:[S
.field public static dynState:I

.method static constructor <clinit>()V
    .registers 2
    :try_start
    const-string v0, "s0"
    invoke-static {v0}, Lcfg/PrefixProxy;->h(Ljava/lang/Object;)I
    move-result v0

    :dispatch
    sparse-switch v0, :sw_data
    goto :dispatch

    :case_table
    const/4 v1, 0x2
    new-array v1, v1, [S
    fill-array-data v1, :bad_data
    sput-object v1, Lcfg/PrefixCatch;->bad:[S
    sget v0, Lcfg/PrefixCatch;->dynState:I
    goto :dispatch
    :try_end
    .catch Ljava/lang/Throwable; {:try_start .. :try_end} :catch_ret

    :case_ret
    return-void

    :catch_ret
    move-exception v0
    return-void

    :sw_data
    .sparse-switch
        0xe1d -> :case_table
        0xe1f -> :case_ret
    .end sparse-switch

    :bad_data
    .array-data 2
        0x01s
        0x02s
    .end array-data
.end method
"#;

#[test]
fn clinit_entry_prefix_recovers_short_table_with_dynamic_tail_and_decrypts_string() {
    let Some(dex_bytes) = assemble_smali_files(
        "clinit_prefix",
        &[
            ("PrefixProxy.smali", PREFIX_PROXY_SMALI),
            ("PrefixService.smali", PREFIX_SERVICE_SMALI),
            ("PrefixCatch.smali", PREFIX_CATCH_SMALI),
        ],
    ) else {
        return;
    };
    let artifact =
        Artifact::from_bytes("clinit_prefix.dex", Bytes::from(dex_bytes)).expect("artifact");
    let entries = artifact.dex_entries().expect("entries");
    let mut program = Program::new();
    program.set_framework(framework()).expect("framework");
    for entry in &entries {
        program
            .add_dex_with(
                &entry.to_string(),
                entry.open().expect("dex"),
                Role::Primary,
                entry.is_art_loadable(),
            )
            .expect("add dex");
    }
    program.finish().expect("finish");
    program.build_xrefs();
    let s = program.symbols();
    let svc_ty = s
        .lookup_type("Lcfg/PrefixService;")
        .expect("Lcfg/PrefixService;");
    let svc_cd = program.class(svc_ty).expect("PrefixService def");
    let short_id = svc_cd
        .fields
        .iter()
        .find(|fd| s.get_field(fd.id).and_then(|fs| s.get_string(fs.name)) == Some("short"))
        .expect("field short")
        .id;
    let greeting_id = svc_cd
        .methods
        .iter()
        .find(|md| s.get_method(md.id).and_then(|ms| s.get_string(ms.name)) == Some("greeting"))
        .expect("method greeting")
        .id;
    let catch_ty = s
        .lookup_type("Lcfg/PrefixCatch;")
        .expect("Lcfg/PrefixCatch;");
    let catch_cd = program.class(catch_ty).expect("PrefixCatch def");
    let bad_id = catch_cd
        .fields
        .iter()
        .find(|fd| s.get_field(fd.id).and_then(|fs| s.get_string(fs.name)) == Some("bad"))
        .expect("field bad")
        .id;

    let available: [&dyn Plugin; 2] = [&PLUGIN, &CFG_PLUGIN];
    let lift = |m: MethodId, fuel: &mut Fuel| dexrs_lift::lift_method(&program, m, fuel).ok();
    let opts_both =
        PluginOptions::resolve(&available, &[ID, CFG_ID], &["string-decrypt.min-sdk=21"]).unwrap();
    let cx_both = dexrs_plugin::StageCx {
        opts: &opts_both,
        jdk: None,
        pipelines: None,
        lift: &lift,
    };
    let scans: Vec<_> = program
        .classes()
        .map(|c| dexrs_deobf::scan_class(&program, c.id, &cx_both, &mut Fuel::new(10_000_000)))
        .collect();
    let facts = dexrs_deobf::merge_scans(&program, scans, &cx_both, &mut Fuel::new(10_000_000));

    assert_eq!(
        facts.static_value(short_id, greeting_id),
        Some(&dexrs_deobf::WireValue::Array(
            dexrs_deobf::WireArray::Short(vec![0x68, 0x65, 0x6c, 0x6c, 0x6f])
        )),
        "deterministic entry-prefix recovery must recover PrefixService.short:[S even with dynamic switch tail + Looper.getMainLooper()"
    );
    assert!(
        facts.static_fact(bad_id).is_none(),
        "try/catch-wrapped entry prefix with normal catch return must NOT be recovered"
    );

    // End-to-end decompilation under `string-decrypt,cfg-deobf`: `greeting()` decrypts `"HELLO"`!
    let hooks = HookSet::collect(&available, &opts_both).unwrap();
    let decomp_opts = DecompileOptions {
        plugins: opts_both,
        ..DecompileOptions::default()
    };
    let plan = dexrs_decompile::plan(&program, &decomp_opts, &hooks);
    let svc_unit = plan
        .units()
        .iter()
        .enumerate()
        .find_map(|(idx, _)| {
            let text = dexrs_decompile::decompile_unit(
                &program,
                &plan,
                dexrs_idioms::UnitId(idx as u32),
                &decomp_opts,
                &hooks,
            )
            .ok()?
            .text;
            text.contains("class PrefixService").then_some(text)
        })
        .expect("decompiled PrefixService");
    let greet_java = method_slice(&svc_unit, "greeting(");
    assert!(
        greet_java.contains("\"HELLO\""),
        "PrefixService.greeting() should decrypt short[] table to \"HELLO\":\n{greet_java}"
    );
    assert!(
        svc_unit.contains("dex-rs deobf:"),
        "deobf method comment should be preserved on PrefixService:\n{svc_unit}"
    );
}

// ---------------------------------------------------------------------------
// 9. Wave 10A: Small-Set StaticIntRange, Read-Only Array Getters, StrConst Phi Bridges
// ---------------------------------------------------------------------------

const SMALL_SET_REM_SMALI: &str = r#"
.class public Lcfg/SmallSetDemo;
.super Ljava/lang/Object;

.field public static f:I

.method static constructor <clinit>()V
    .registers 1
    const/16 v0, 0x165
    sput v0, Lcfg/SmallSetDemo;->f:I
    return-void
.end method

# Decoy write `f = 31` guarded by `if (f % 83 <= 0)`.
# Interval `[31, 357] % 83` widens to `[0, 82]` (cannot prove `> 0`), whereas exact small-set
# `{31, 357} % 83 = {25, 31}` proves `f % 83 > 0` ALWAYS, pruning the decoy write and
# promoting `f == 357`!
.method public static check()Ljava/lang/String;
    .registers 3
    sget v0, Lcfg/SmallSetDemo;->f:I
    const/16 v1, 0x53
    rem-int v2, v0, v1
    if-gtz v2, :live
    const/16 v2, 0x1f
    sput v2, Lcfg/SmallSetDemo;->f:I
    const-string v2, "DEAD_REM"
    return-object v2

    :live
    const-string v2, "LIVE_REM"
    return-object v2
.end method
"#;

#[test]
fn small_set_static_int_range_rem_folds_opaque_and_promotes_static() {
    // 1. Direct `StaticIntRange::from_values` small-set invariants (<= 8 sorted/deduped vs > 8 zeroed).
    let r2 = dexrs_deobf::StaticIntRange::from_values(TypeId(1), [357, 31, 357]).unwrap();
    assert_eq!(r2.small_len, 2);
    assert_eq!(r2.small_values, [31, 357, 0, 0, 0, 0, 0, 0]);
    let r8 =
        dexrs_deobf::StaticIntRange::from_values(TypeId(1), [8, 7, 6, 5, 4, 3, 2, 1, 8]).unwrap();
    assert_eq!(r8.small_len, 8);
    assert_eq!(r8.small_values, [1, 2, 3, 4, 5, 6, 7, 8]);
    let r9 =
        dexrs_deobf::StaticIntRange::from_values(TypeId(1), [1, 2, 3, 4, 5, 6, 7, 8, 9]).unwrap();
    assert_eq!(r9.small_len, 0);
    assert_eq!(r9.small_values, [0; 8]);

    // 2. End-to-end smali promotion & decompile on `{31, 357} % 83 > 0`.
    let Some(dex_bytes) = assemble_smali("small_set_rem", SMALL_SET_REM_SMALI) else {
        return;
    };
    let artifact =
        Artifact::from_bytes("small_set_rem.dex", Bytes::from(dex_bytes)).expect("artifact");
    let entries = artifact.dex_entries().expect("entries");
    let mut program = Program::new();
    program.set_framework(framework()).expect("framework");
    for entry in &entries {
        program
            .add_dex_with(
                &entry.to_string(),
                entry.open().expect("dex"),
                Role::Primary,
                entry.is_art_loadable(),
            )
            .expect("add dex");
    }
    program.finish().expect("finish");
    program.build_xrefs();
    let s = program.symbols();
    let ty = s
        .lookup_type("Lcfg/SmallSetDemo;")
        .expect("Lcfg/SmallSetDemo;");
    let cd = program.class(ty).expect("SmallSetDemo def");
    let f_id = cd
        .fields
        .iter()
        .find(|fd| s.get_field(fd.id).and_then(|fs| s.get_string(fs.name)) == Some("f"))
        .expect("field f")
        .id;
    let check_id = cd
        .methods
        .iter()
        .find(|md| s.get_method(md.id).and_then(|ms| s.get_string(ms.name)) == Some("check"))
        .expect("method check")
        .id;

    let available: [&dyn Plugin; 2] = [&PLUGIN, &CFG_PLUGIN];
    let lift = |m: MethodId, fuel: &mut Fuel| dexrs_lift::lift_method(&program, m, fuel).ok();
    let opts_cfg = PluginOptions::resolve(&available, &[CFG_ID], &[]).unwrap();
    let cx_cfg = dexrs_plugin::StageCx {
        opts: &opts_cfg,
        jdk: None,
        pipelines: None,
        lift: &lift,
    };
    let scans: Vec<_> = program
        .classes()
        .map(|c| dexrs_deobf::scan_class(&program, c.id, &cx_cfg, &mut Fuel::new(10_000_000)))
        .collect();
    let facts = dexrs_deobf::merge_scans(&program, scans, &cx_cfg, &mut Fuel::new(10_000_000));

    assert_eq!(
        facts.static_value(f_id, check_id),
        Some(&dexrs_deobf::WireValue::Int(357)),
        "exact small-set {{31, 357}} % 83 = {{25, 31}} > 0 must prune decoy write and promote f == 357"
    );

    let hooks = HookSet::collect(&available, &opts_cfg).unwrap();
    let decomp_opts = DecompileOptions {
        plugins: opts_cfg,
        ..DecompileOptions::default()
    };
    let plan = dexrs_decompile::plan(&program, &decomp_opts, &hooks);
    let out = dexrs_decompile::decompile_unit(
        &program,
        &plan,
        dexrs_idioms::UnitId(0),
        &decomp_opts,
        &hooks,
    )
    .expect("decompile SmallSetDemo");
    let check_java = method_slice(&out.text, "check(");
    assert!(check_java.contains("LIVE_REM"), "{check_java}");
    assert!(!check_java.contains("DEAD_REM"), "{check_java}");
}

const GETTER_XOR_HELPER_SMALI: &str = r"
.class public Lcfg/XorHelper;
.super Ljava/lang/Object;

.method public static dec([SIII)Ljava/lang/String;
    .registers 7
    new-array v1, p2, [C
    const/4 v0, 0x0
    :loop
    if-ge v0, p2, :done
    add-int v2, p1, v0
    aget-short v2, p0, v2
    xor-int/2addr v2, p3
    int-to-char v2, v2
    aput-char v2, v1, v0
    add-int/lit8 v0, v0, 0x1
    goto :loop
    :done
    new-instance v0, Ljava/lang/String;
    invoke-direct {v0, v1}, Ljava/lang/String;-><init>([C)V
    return-object v0
.end method
";

const GETTER_SAFE_SERVICE_SMALI: &str = r"
.class public Lcfg/SafeGetterService;
.super Ljava/lang/Object;

.field private static final short_table:[S
.field public static looper:Landroid/os/Looper;

.method static constructor <clinit>()V
    .registers 2
    invoke-static {}, Landroid/os/Looper;->getMainLooper()Landroid/os/Looper;
    move-result-object v0
    sput-object v0, Lcfg/SafeGetterService;->looper:Landroid/os/Looper;
    const/4 v1, 0x5
    new-array v1, v1, [S
    fill-array-data v1, :short_data
    sput-object v1, Lcfg/SafeGetterService;->short_table:[S
    return-void

    :short_data
    .array-data 2
        0x68s
        0x65s
        0x6cs
        0x6cs
        0x6fs
    .end array-data
.end method

.method public static getShort()[S
    .registers 1
    sget-object v0, Lcfg/SafeGetterService;->short_table:[S
    return-object v0
.end method

.method public static greeting()Ljava/lang/String;
    .registers 4
    invoke-static {}, Lcfg/SafeGetterService;->getShort()[S
    move-result-object v0
    const/4 v1, 0x0
    const/4 v2, 0x5
    const/16 v3, 0x20
    invoke-static {v0, v1, v2, v3}, Lcfg/XorHelper;->dec([SIII)Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method
";

const GETTER_MUT_SERVICE_SMALI: &str = r"
.class public Lcfg/MutGetterService;
.super Ljava/lang/Object;

.field private static final bad_table:[S
.field public static looper:Landroid/os/Looper;

.method static constructor <clinit>()V
    .registers 2
    invoke-static {}, Landroid/os/Looper;->getMainLooper()Landroid/os/Looper;
    move-result-object v0
    sput-object v0, Lcfg/MutGetterService;->looper:Landroid/os/Looper;
    const/4 v1, 0x2
    new-array v1, v1, [S
    fill-array-data v1, :bad_data
    sput-object v1, Lcfg/MutGetterService;->bad_table:[S
    return-void

    :bad_data
    .array-data 2
        0x41s
        0x42s
    .end array-data
.end method

.method public static getBad()[S
    .registers 1
    sget-object v0, Lcfg/MutGetterService;->bad_table:[S
    return-object v0
.end method

.method public static corrupt()V
    .registers 3
    invoke-static {}, Lcfg/MutGetterService;->getBad()[S
    move-result-object v0
    const/4 v1, 0x0
    const/4 v2, 0x1
    aput-short v2, v0, v1
    return-void
.end method
";

#[test]
fn interprocedural_readonly_static_array_getter_recovers_safe_and_refuses_mutating_caller() {
    let Some(dex_bytes) = assemble_smali_files(
        "readonly_getter",
        &[
            ("XorHelper.smali", GETTER_XOR_HELPER_SMALI),
            ("SafeGetterService.smali", GETTER_SAFE_SERVICE_SMALI),
            ("MutGetterService.smali", GETTER_MUT_SERVICE_SMALI),
        ],
    ) else {
        return;
    };
    let artifact =
        Artifact::from_bytes("readonly_getter.dex", Bytes::from(dex_bytes)).expect("artifact");
    let entries = artifact.dex_entries().expect("entries");
    let mut program = Program::new();
    program.set_framework(framework()).expect("framework");
    for entry in &entries {
        program
            .add_dex_with(
                &entry.to_string(),
                entry.open().expect("dex"),
                Role::Primary,
                entry.is_art_loadable(),
            )
            .expect("add dex");
    }
    program.finish().expect("finish");
    program.build_xrefs();
    let s = program.symbols();

    let safe_ty = s
        .lookup_type("Lcfg/SafeGetterService;")
        .expect("SafeGetterService");
    let safe_cd = program.class(safe_ty).expect("SafeGetterService def");
    let safe_field = safe_cd
        .fields
        .iter()
        .find(|fd| s.get_field(fd.id).and_then(|fs| s.get_string(fs.name)) == Some("short_table"))
        .expect("short_table")
        .id;
    let greeting_id = safe_cd
        .methods
        .iter()
        .find(|md| s.get_method(md.id).and_then(|ms| s.get_string(ms.name)) == Some("greeting"))
        .expect("greeting")
        .id;

    let mut_ty = s
        .lookup_type("Lcfg/MutGetterService;")
        .expect("MutGetterService");
    let mut_cd = program.class(mut_ty).expect("MutGetterService def");
    let bad_field = mut_cd
        .fields
        .iter()
        .find(|fd| s.get_field(fd.id).and_then(|fs| s.get_string(fs.name)) == Some("bad_table"))
        .expect("bad_table")
        .id;

    let available: [&dyn Plugin; 2] = [&PLUGIN, &CFG_PLUGIN];
    let lift = |m: MethodId, fuel: &mut Fuel| dexrs_lift::lift_method(&program, m, fuel).ok();

    // 1. Plain `string-decrypt` (WITHOUT `cfg-deobf`): stays 100% unchanged (refuses getter).
    let opts_sd = PluginOptions::resolve(&available, &[ID], &[]).unwrap();
    let cx_sd = dexrs_plugin::StageCx {
        opts: &opts_sd,
        jdk: None,
        pipelines: None,
        lift: &lift,
    };
    let scans_sd: Vec<_> = program
        .classes()
        .map(|c| dexrs_deobf::scan_class(&program, c.id, &cx_sd, &mut Fuel::new(10_000_000)))
        .collect();
    let facts_sd = dexrs_deobf::merge_scans(&program, scans_sd, &cx_sd, &mut Fuel::new(10_000_000));
    assert!(
        facts_sd.static_fact(safe_field).is_none(),
        "plain string-decrypt without cfg-deobf must NOT bypass static array getter check"
    );

    // 2. Composed `string-decrypt,cfg-deobf`:
    //    - `SafeGetterService.short_table` verifies interprocedurally and recovers `[S`!
    //    - `MutGetterService.bad_table` fails closed because `corrupt()` executes `aput-short`!
    let opts_both =
        PluginOptions::resolve(&available, &[ID, CFG_ID], &["string-decrypt.min-sdk=21"]).unwrap();
    let cx_both = dexrs_plugin::StageCx {
        opts: &opts_both,
        jdk: None,
        pipelines: None,
        lift: &lift,
    };
    let scans_both: Vec<_> = program
        .classes()
        .map(|c| dexrs_deobf::scan_class(&program, c.id, &cx_both, &mut Fuel::new(10_000_000)))
        .collect();
    let facts_both =
        dexrs_deobf::merge_scans(&program, scans_both, &cx_both, &mut Fuel::new(10_000_000));
    assert_eq!(
        facts_both.static_value(safe_field, greeting_id),
        Some(&dexrs_deobf::WireValue::Array(
            dexrs_deobf::WireArray::Short(vec![0x68, 0x65, 0x6c, 0x6c, 0x6f])
        )),
        "SafeGetterService.short_table should recover through read-only getter + read-only XorHelper"
    );
    assert!(
        facts_both.static_fact(bad_field).is_none(),
        "MutGetterService.bad_table MUST fail closed when a caller mutates getBad()[0]"
    );

    // 3. End-to-end decompilation: `SafeGetterService.greeting()` decrypts `"HELLO"`!
    let hooks = HookSet::collect(&available, &opts_both).unwrap();
    let decomp_opts = DecompileOptions {
        plugins: opts_both,
        ..DecompileOptions::default()
    };
    let plan = dexrs_decompile::plan(&program, &decomp_opts, &hooks);
    let safe_unit = plan
        .units()
        .iter()
        .enumerate()
        .find_map(|(idx, _)| {
            let text = dexrs_decompile::decompile_unit(
                &program,
                &plan,
                dexrs_idioms::UnitId(idx as u32),
                &decomp_opts,
                &hooks,
            )
            .ok()?
            .text;
            text.contains("class SafeGetterService").then_some(text)
        })
        .expect("decompiled SafeGetterService");
    let greet_java = method_slice(&safe_unit, "greeting(");
    assert!(
        greet_java.contains("\"HELLO\""),
        "SafeGetterService.greeting() should decrypt short_table via getShort() to \"HELLO\":\n{greet_java}"
    );
}

const STR_PHI_BRIDGE_SMALI: &str = r#"
.class public Lcfg/StrBridgeDemo;
.super Ljava/lang/Object;

.method public static hashProxy(Ljava/lang/Object;)I
    .registers 2
    check-cast p0, Ljava/lang/String;
    invoke-virtual {p0}, Ljava/lang/String;->hashCode()I
    move-result v0
    return v0
.end method

.method public static route(Z)Ljava/lang/String;
    .registers 3
    # "init".hashCode() == 3237136 == 0x316510
    const-string v0, "init"
    invoke-static {v0}, Lcfg/StrBridgeDemo;->hashProxy(Ljava/lang/Object;)I
    move-result v1

    :dispatch
    sparse-switch v1, :sw_data
    goto :dispatch

    :case_init
    if-eqz p0, :branch_b
    const-string v0, "aaa"
    goto :merge

    :branch_b
    const-string v0, "bbb"

    :merge
    invoke-static {v0}, Lcfg/StrBridgeDemo;->hashProxy(Ljava/lang/Object;)I
    move-result v1
    goto :dispatch

    :case_aaa
    const-string v2, "FROM_AAA"
    return-object v2

    :case_bbb
    const-string v2, "FROM_BBB"
    return-object v2

    :sw_data
    .sparse-switch
        0x17841 -> :case_aaa
        0x17c22 -> :case_bbb
        0x316510 -> :case_init
    .end sparse-switch
.end method
"#;

#[test]
fn str_const_phi_bridge_unflattens_cleanly_and_stays_reducible() {
    let Some(dex_bytes) = assemble_smali("str_phi_bridge", STR_PHI_BRIDGE_SMALI) else {
        return;
    };
    let artifact =
        Artifact::from_bytes("str_phi_bridge.dex", Bytes::from(dex_bytes)).expect("artifact");
    let entries = artifact.dex_entries().expect("entries");
    let mut program = Program::new();
    program.set_framework(framework()).expect("framework");
    for entry in &entries {
        program
            .add_dex_with(
                &entry.to_string(),
                entry.open().expect("dex"),
                Role::Primary,
                entry.is_art_loadable(),
            )
            .expect("add dex");
    }
    program.finish().expect("finish");
    program.build_xrefs();

    let s = program.symbols();
    let ty = s
        .lookup_type("Lcfg/StrBridgeDemo;")
        .expect("Lcfg/StrBridgeDemo;");
    let cd = program.class(ty).expect("StrBridgeDemo def");
    let route_id = cd
        .methods
        .iter()
        .find(|md| s.get_method(md.id).and_then(|ms| s.get_string(ms.name)) == Some("route"))
        .expect("method route")
        .id;

    let available: [&dyn Plugin; 2] = [&PLUGIN, &CFG_PLUGIN];
    let lift = |m: MethodId, fuel: &mut Fuel| dexrs_lift::lift_method(&program, m, fuel).ok();
    let opts_cfg = PluginOptions::resolve(&available, &[CFG_ID], &[]).unwrap();
    let cx_cfg = dexrs_plugin::StageCx {
        opts: &opts_cfg,
        jdk: None,
        pipelines: None,
        lift: &lift,
    };
    let scans: Vec<_> = program
        .classes()
        .map(|c| dexrs_deobf::scan_class(&program, c.id, &cx_cfg, &mut Fuel::new(10_000_000)))
        .collect();
    let facts = dexrs_deobf::merge_scans(&program, scans, &cx_cfg, &mut Fuel::new(10_000_000));

    // Verify IR-level cleaning directly via `CfgDeobf::clean`: switch gone, verified, reducible!
    let raw_ir =
        dexrs_lift::lift_method(&program, route_id, &mut Fuel::new(1_000_000)).expect("lift route");
    assert!(has_switch(&raw_ir), "raw IR should start with a switch");
    let stage: &dyn dexrs_plugin::IrStage = &CFG_PLUGIN;
    let outcome = stage.clean(
        &program,
        &facts,
        &raw_ir,
        &cx_cfg,
        &mut Fuel::new(1_000_000),
    );
    let cleaned = match outcome {
        dexrs_plugin::StageOutcome::Cleaned { ir, .. } => ir,
        other => panic!("expected Cleaned outcome, got {other:?}"),
    };
    dexrs_ir::verify_with(&cleaned, program.symbols()).expect("verified cleaned IR");
    assert_eq!(
        dexrs_deobf::cfg::is_reducible(&cleaned, &mut Fuel::new(100_000)),
        Ok(true),
        "unflattened StrConst phi bridge CFG must be reducible"
    );
    assert!(
        !has_switch(&cleaned),
        "StrConst phi bridge switch dispatcher must be completely eliminated"
    );

    // End-to-end decompilation under BOTH `cfg-deobf` and `string-decrypt,cfg-deobf`.
    for plugins in [&[CFG_ID][..], &[ID, CFG_ID][..]] {
        let plugin_opts = PluginOptions::resolve(&available, plugins, &[]).unwrap();
        let hooks = HookSet::collect(&available, &plugin_opts).unwrap();
        let decomp_opts = DecompileOptions {
            plugins: plugin_opts,
            ..DecompileOptions::default()
        };
        let plan = dexrs_decompile::plan(&program, &decomp_opts, &hooks);
        let out = dexrs_decompile::decompile_unit(
            &program,
            &plan,
            dexrs_idioms::UnitId(0),
            &decomp_opts,
            &hooks,
        )
        .expect("decompile StrBridgeDemo");
        let route_java = method_slice(&out.text, "route(");
        assert!(
            route_java.contains("FROM_AAA"),
            "{plugins:?}:\n{route_java}"
        );
        assert!(
            route_java.contains("FROM_BBB"),
            "{plugins:?}:\n{route_java}"
        );
        assert!(
            !route_java.contains("switch"),
            "switch should be completely unflattened for {plugins:?}:\n{route_java}"
        );
    }
}

const SIDE_EFFECT_PROXY_SMALI: &str = r#"
.class public Lcfg/SideEffectProxy;
.super Ljava/lang/Object;

.method static constructor <clinit>()V
    .registers 2
    sget-object v0, Ljava/lang/System;->out:Ljava/io/PrintStream;
    const-string v1, "SideEffectProxy.<clinit>"
    invoke-virtual {v0, v1}, Ljava/io/PrintStream;->println(Ljava/lang/String;)V
    return-void
.end method

.method public static hashProxy(Ljava/lang/Object;)I
    .registers 2
    check-cast p0, Ljava/lang/String;
    invoke-virtual {p0}, Ljava/lang/String;->hashCode()I
    move-result v0
    return v0
.end method
"#;

const STR_PHI_BRIDGE_SIDE_EFFECT_SMALI: &str = r#"
.class public Lcfg/StrBridgeSideEffectDemo;
.super Ljava/lang/Object;

.method public static route(Z)Ljava/lang/String;
    .registers 3
    # Enter dispatcher directly with int state 0x316510 so SideEffectProxy.<clinit>
    # has NOT yet executed before the StrHashPhi bridge at :merge.
    const v1, 0x316510

    :dispatch
    sparse-switch v1, :sw_data
    goto :dispatch

    :case_init
    if-eqz p0, :branch_b
    const-string v0, "aaa"
    goto :merge

    :branch_b
    const-string v0, "bbb"

    :merge
    invoke-static {v0}, Lcfg/SideEffectProxy;->hashProxy(Ljava/lang/Object;)I
    move-result v1
    goto :dispatch

    :case_aaa
    const-string v2, "FROM_AAA"
    return-object v2

    :case_bbb
    const-string v2, "FROM_BBB"
    return-object v2

    :sw_data
    .sparse-switch
        0x17841 -> :case_aaa
        0x17c22 -> :case_bbb
        0x316510 -> :case_init
    .end sparse-switch
.end method
"#;

#[test]
fn str_const_phi_bridge_preserves_side_effecting_cross_class_hashcode_proxy() {
    let Some(dex_bytes) = assemble_smali_files(
        "str_phi_bridge_side_effect",
        &[
            ("SideEffectProxy.smali", SIDE_EFFECT_PROXY_SMALI),
            (
                "StrBridgeSideEffectDemo.smali",
                STR_PHI_BRIDGE_SIDE_EFFECT_SMALI,
            ),
        ],
    ) else {
        return;
    };
    let artifact = Artifact::from_bytes("str_phi_bridge_side_effect.dex", Bytes::from(dex_bytes))
        .expect("artifact");
    let entries = artifact.dex_entries().expect("entries");
    let mut program = Program::new();
    program.set_framework(framework()).expect("framework");
    for entry in &entries {
        program
            .add_dex_with(
                &entry.to_string(),
                entry.open().expect("dex"),
                Role::Primary,
                entry.is_art_loadable(),
            )
            .expect("add dex");
    }
    program.finish().expect("finish");
    program.build_xrefs();

    let s = program.symbols();
    let proxy_ty = s
        .lookup_type("Lcfg/SideEffectProxy;")
        .expect("Lcfg/SideEffectProxy;");
    let proxy_cd = program.class(proxy_ty).expect("SideEffectProxy def");
    let proxy_id = proxy_cd
        .methods
        .iter()
        .find(|md| s.get_method(md.id).and_then(|ms| s.get_string(ms.name)) == Some("hashProxy"))
        .expect("method hashProxy")
        .id;

    let demo_ty = s
        .lookup_type("Lcfg/StrBridgeSideEffectDemo;")
        .expect("Lcfg/StrBridgeSideEffectDemo;");
    let demo_cd = program.class(demo_ty).expect("StrBridgeSideEffectDemo def");
    let route_id = demo_cd
        .methods
        .iter()
        .find(|md| s.get_method(md.id).and_then(|ms| s.get_string(ms.name)) == Some("route"))
        .expect("method route")
        .id;

    let available: [&dyn Plugin; 2] = [&PLUGIN, &CFG_PLUGIN];
    let lift = |m: MethodId, fuel: &mut Fuel| dexrs_lift::lift_method(&program, m, fuel).ok();
    let opts_cfg = PluginOptions::resolve(&available, &[CFG_ID], &[]).unwrap();
    let cx_cfg = dexrs_plugin::StageCx {
        opts: &opts_cfg,
        jdk: None,
        pipelines: None,
        lift: &lift,
    };
    let scans: Vec<_> = program
        .classes()
        .map(|c| dexrs_deobf::scan_class(&program, c.id, &cx_cfg, &mut Fuel::new(10_000_000)))
        .collect();
    let facts = dexrs_deobf::merge_scans(&program, scans, &cx_cfg, &mut Fuel::new(10_000_000));

    assert!(
        facts.is_hashcode_proxy(proxy_id),
        "SideEffectProxy.hashProxy should be recognized as a hashcode proxy"
    );
    assert!(
        !facts.init_pure(proxy_ty),
        "SideEffectProxy must NOT be init_pure because its <clinit> has observable side effects"
    );

    let raw_ir =
        dexrs_lift::lift_method(&program, route_id, &mut Fuel::new(1_000_000)).expect("lift route");
    let stage: &dyn dexrs_plugin::IrStage = &CFG_PLUGIN;
    let outcome = stage.clean(
        &program,
        &facts,
        &raw_ir,
        &cx_cfg,
        &mut Fuel::new(1_000_000),
    );
    let final_ir = match outcome {
        dexrs_plugin::StageOutcome::Cleaned { ir, .. } => ir,
        dexrs_plugin::StageOutcome::Unchanged { .. } => raw_ir,
        other => panic!("unexpected outcome: {other:?}"),
    };
    let has_proxy_invoke = final_ir.block_ids().any(|b| {
        final_ir.insts_of(b).any(|(_, inst)| {
            matches!(
                inst.op,
                Op::Invoke {
                    kind: dexrs_model::InvokeKind::Static,
                    target: dexrs_ir::InvokeTarget::Method(m),
                    ..
                } if m == proxy_id
            )
        })
    });
    assert!(
        has_proxy_invoke,
        "StrHashPhi bridge calling a static hashcode_proxy on another class with a side-effecting <clinit> MUST NOT be eliminated"
    );
    assert!(
        has_switch(&final_ir),
        "switch dispatcher depending on side-effecting cross-class hashcode_proxy bridge MUST NOT be eliminated"
    );
}

const SUB_MH_BASE_SMALI: &str = r"
.class public Lcfg/BaseMhGetter;
.super Ljava/lang/Object;

.field private static final mh_table:[S
.field public static looper:Landroid/os/Looper;

.method static constructor <clinit>()V
    .registers 2
    invoke-static {}, Landroid/os/Looper;->getMainLooper()Landroid/os/Looper;
    move-result-object v0
    sput-object v0, Lcfg/BaseMhGetter;->looper:Landroid/os/Looper;
    const/4 v1, 0x2
    new-array v1, v1, [S
    fill-array-data v1, :tbl_data
    sput-object v1, Lcfg/BaseMhGetter;->mh_table:[S
    return-void

    :tbl_data
    .array-data 2
        0x41s
        0x42s
    .end array-data
.end method

.method public static getArr()[S
    .registers 1
    sget-object v0, Lcfg/BaseMhGetter;->mh_table:[S
    return-object v0
.end method

.method public static useBase()S
    .registers 2
    invoke-static {}, Lcfg/BaseMhGetter;->getArr()[S
    move-result-object v0
    const/4 v1, 0x0
    aget-short v0, v0, v1
    return v0
.end method
";

const SUB_MH_CHILD_SMALI: &str = r"
.class public Lcfg/SubMhGetter;
.super Lcfg/BaseMhGetter;

.method public static handle()Ljava/lang/invoke/MethodHandle;
    .registers 1
    const-method-handle v0, invoke-static@Lcfg/SubMhGetter;->getArr()[S
    return-object v0
.end method
";

const SUB_REFL_BASE_SMALI: &str = r"
.class public Lcfg/BaseReflGetter;
.super Ljava/lang/Object;

.field private static final refl_table:[S
.field public static looper:Landroid/os/Looper;

.method static constructor <clinit>()V
    .registers 2
    invoke-static {}, Landroid/os/Looper;->getMainLooper()Landroid/os/Looper;
    move-result-object v0
    sput-object v0, Lcfg/BaseReflGetter;->looper:Landroid/os/Looper;
    const/4 v1, 0x2
    new-array v1, v1, [S
    fill-array-data v1, :tbl_data
    sput-object v1, Lcfg/BaseReflGetter;->refl_table:[S
    return-void

    :tbl_data
    .array-data 2
        0x43s
        0x44s
    .end array-data
.end method

.method public static getArr()[S
    .registers 1
    sget-object v0, Lcfg/BaseReflGetter;->refl_table:[S
    return-object v0
.end method

.method public static useBase()S
    .registers 2
    invoke-static {}, Lcfg/BaseReflGetter;->getArr()[S
    move-result-object v0
    const/4 v1, 0x0
    aget-short v0, v0, v1
    return v0
.end method
";

const SUB_REFL_CHILD_SMALI: &str = r"
.class public Lcfg/SubReflGetter;
.super Lcfg/BaseReflGetter;

.method public static probe(Ljava/lang/String;)Ljava/lang/Object;
    .registers 5
    const-class v0, Lcfg/SubReflGetter;
    const/4 v1, 0x0
    new-array v1, v1, [Ljava/lang/Class;
    invoke-virtual {v0, p0, v1}, Ljava/lang/Class;->getMethod(Ljava/lang/String;[Ljava/lang/Class;)Ljava/lang/reflect/Method;
    move-result-object v2
    const/4 v3, 0x0
    invoke-virtual {v2, v3, v3}, Ljava/lang/reflect/Method;->invoke(Ljava/lang/Object;[Ljava/lang/Object;)Ljava/lang/Object;
    move-result-object v2
    return-object v2
.end method
";

#[test]
fn getter_array_subclass_method_handle_and_reflection_fail_closed() {
    let Some(dex_bytes) = assemble_smali_files_api(
        "getter_subclass_escape",
        "28",
        &[
            ("BaseMhGetter.smali", SUB_MH_BASE_SMALI),
            ("SubMhGetter.smali", SUB_MH_CHILD_SMALI),
            ("BaseReflGetter.smali", SUB_REFL_BASE_SMALI),
            ("SubReflGetter.smali", SUB_REFL_CHILD_SMALI),
        ],
    ) else {
        return;
    };
    let artifact = Artifact::from_bytes("getter_subclass_escape.dex", Bytes::from(dex_bytes))
        .expect("artifact");
    let entries = artifact.dex_entries().expect("entries");
    let mut program = Program::new();
    program.set_framework(framework()).expect("framework");
    for entry in &entries {
        program
            .add_dex_with(
                &entry.to_string(),
                entry.open().expect("dex"),
                Role::Primary,
                entry.is_art_loadable(),
            )
            .expect("add dex");
    }
    program.finish().expect("finish");
    program.build_xrefs();

    let s = program.symbols();
    let mh_base_ty = s
        .lookup_type("Lcfg/BaseMhGetter;")
        .expect("Lcfg/BaseMhGetter;");
    let mh_field = program
        .class(mh_base_ty)
        .expect("BaseMhGetter def")
        .fields
        .iter()
        .find(|fd| s.get_field(fd.id).and_then(|fs| s.get_string(fs.name)) == Some("mh_table"))
        .expect("mh_table")
        .id;

    let refl_base_ty = s
        .lookup_type("Lcfg/BaseReflGetter;")
        .expect("Lcfg/BaseReflGetter;");
    let refl_field = program
        .class(refl_base_ty)
        .expect("BaseReflGetter def")
        .fields
        .iter()
        .find(|fd| s.get_field(fd.id).and_then(|fs| s.get_string(fs.name)) == Some("refl_table"))
        .expect("refl_table")
        .id;

    let available: [&dyn Plugin; 2] = [&PLUGIN, &CFG_PLUGIN];
    let lift = |m: MethodId, fuel: &mut Fuel| dexrs_lift::lift_method(&program, m, fuel).ok();

    // 1. Trusting mode: subclass const-method-handle STILL fails closed; subclass reflection
    //    records TrustRule::Writes when trusting writes.
    let opts_trust =
        PluginOptions::resolve(&available, &[ID, CFG_ID], &["string-decrypt.min-sdk=28"]).unwrap();
    let cx_trust = dexrs_plugin::StageCx {
        opts: &opts_trust,
        jdk: None,
        pipelines: None,
        lift: &lift,
    };
    let scans_trust: Vec<_> = program
        .classes()
        .map(|c| dexrs_deobf::scan_class(&program, c.id, &cx_trust, &mut Fuel::new(10_000_000)))
        .collect();
    let facts_trust =
        dexrs_deobf::merge_scans(&program, scans_trust, &cx_trust, &mut Fuel::new(10_000_000));
    assert!(
        facts_trust.static_fact(mh_field).is_none(),
        "subclass const-method-handle referencing inherited static getter MUST fail closed"
    );
    assert_eq!(
        facts_trust.static_trust(refl_field),
        Some(dexrs_deobf::TrustRule::Writes),
        "subclass reflection reaching inherited static getter must record TrustRule::Writes under trusting mode"
    );

    // 2. Strict mode (`trust-statics=false`): BOTH subclass MethodHandle AND subclass reflection
    //    MUST fail closed!
    let opts_strict = PluginOptions::resolve(
        &available,
        &[ID, CFG_ID],
        &[
            "string-decrypt.min-sdk=28",
            "string-decrypt.trust-statics=false",
        ],
    )
    .unwrap();
    let cx_strict = dexrs_plugin::StageCx {
        opts: &opts_strict,
        jdk: None,
        pipelines: None,
        lift: &lift,
    };
    let scans_strict: Vec<_> = program
        .classes()
        .map(|c| dexrs_deobf::scan_class(&program, c.id, &cx_strict, &mut Fuel::new(10_000_000)))
        .collect();
    let facts_strict = dexrs_deobf::merge_scans(
        &program,
        scans_strict,
        &cx_strict,
        &mut Fuel::new(10_000_000),
    );
    assert!(
        facts_strict.static_fact(mh_field).is_none(),
        "subclass const-method-handle MUST fail closed in strict mode"
    );
    assert!(
        facts_strict.static_fact(refl_field).is_none(),
        "subclass reflection (SubReflGetter.class.getMethod(...)) MUST fail closed in strict mode"
    );
}

#[test]
fn dexguard_parity_counters_and_mba_fold_and_slice_soundly() {
    let smali = r"
.class public Lcfg/ParityCounters;
.super Ljava/lang/Object;

.field private static $10:I
.field private static $11:I
.field private static broken:I

.method static constructor <clinit>()V
    .registers 2
    const/4 v0, 0x0
    sput v0, Lcfg/ParityCounters;->$10:I
    const/4 v1, 0x1
    sput v1, Lcfg/ParityCounters;->$11:I
    sput v1, Lcfg/ParityCounters;->broken:I
    return-void
.end method

# Breaks parity of `broken` (stores even value into initially-odd static).
.method public static breakParity()V
    .registers 1
    const/4 v0, 0x2
    sput v0, Lcfg/ParityCounters;->broken:I
    return-void
.end method

# DexGuard 2-counter parity opaque branch + MBA `(x & 0x79) + (x | 0x79)`:
# $10 stays even, $11 stays odd, so `($11 + 19) % 2 == 0` is ALWAYS true and
# `(($10 & 0x79) + ($10 | 0x79)) % 2 != 0` is ALWAYS true.
.method public static compute(I)I
    .registers 5
    sget v0, Lcfg/ParityCounters;->$11:I
    add-int/lit8 v0, v0, 0x13
    rem-int/lit16 v1, v0, 0x80
    sput v1, Lcfg/ParityCounters;->$10:I
    rem-int/lit8 v0, v0, 0x2
    if-nez v0, :dead_div

    # MBA addition on $10 (even): (x & 0x79) + (x | 0x79) == x + 0x79 (odd!)
    sget v0, Lcfg/ParityCounters;->$10:I
    and-int/lit8 v1, v0, 0x79
    or-int/lit8 v2, v0, 0x79
    add-int v1, v1, v2
    rem-int/lit16 v2, v1, 0x80
    sput v2, Lcfg/ParityCounters;->$11:I
    rem-int/lit8 v1, v1, 0x2
    if-eqz v1, :dead_mba

    add-int/lit8 v3, p0, 0x2a
    return v3

    :dead_div
    const/16 v3, 0x35
    const/4 v4, 0x0
    div-int/2addr v3, v4
    return v3

    :dead_mba
    const/16 v3, 0x3e7
    return v3
.end method

# Negative test: `broken` has no parity invariant -> MUST NOT fold branch or slice store.
.method public static brokenCheck(I)I
    .registers 3
    sget v0, Lcfg/ParityCounters;->broken:I
    rem-int/lit8 v0, v0, 0x2
    if-nez v0, :odd
    add-int/lit8 v1, p0, 0x1
    return v1
    :odd
    add-int/lit8 v1, p0, 0x2
    return v1
.end method
";
    let Some(dex_bytes) =
        assemble_smali_files("parity_counters", &[("ParityCounters.smali", smali)])
    else {
        return;
    };
    let artifact =
        Artifact::from_bytes("parity_counters.dex", Bytes::from(dex_bytes)).expect("artifact");
    let entries = artifact.dex_entries().expect("entries");
    let mut program = Program::new();
    program.set_framework(framework()).expect("framework");
    for entry in &entries {
        program
            .add_dex_with(
                &entry.to_string(),
                entry.open().expect("dex"),
                Role::Primary,
                entry.is_art_loadable(),
            )
            .expect("add dex");
    }
    program.finish().expect("finish");
    program.build_xrefs();

    let available: [&dyn Plugin; 2] = [&PLUGIN, &CFG_PLUGIN];
    let opts =
        PluginOptions::resolve(&available, &[CFG_ID], &[]).expect("resolve cfg-deobf options");
    let lift = |m: MethodId, fuel: &mut Fuel| dexrs_lift::lift_method(&program, m, fuel).ok();
    let cx = dexrs_plugin::StageCx {
        opts: &opts,
        jdk: None,
        pipelines: None,
        lift: &lift,
    };
    let stage: &dyn dexrs_plugin::IrStage = &CFG_PLUGIN;
    let scans: Vec<_> = program
        .classes()
        .map(|c| stage.scan(&program, c.id, &cx, &mut Fuel::new(10_000_000)))
        .collect();
    let facts = stage.merge(&program, scans, &cx, &mut Fuel::new(10_000_000));

    let s = program.symbols();
    let cls = s
        .lookup_type("Lcfg/ParityCounters;")
        .expect("ParityCounters");
    let proto = s.lookup_proto_desc("(I)I").expect("(I)I");
    let compute_m = s.lookup_method(cls, "compute", proto).expect("compute");
    let broken_m = s
        .lookup_method(cls, "brokenCheck", proto)
        .expect("brokenCheck");
    let clinit_m = s
        .lookup_method(cls, "<clinit>", s.lookup_proto_desc("()V").expect("()V"))
        .expect("<clinit>");

    let compute_ir =
        dexrs_lift::lift_method(&program, compute_m, &mut Fuel::new(5_000_000)).unwrap();
    let dexrs_plugin::StageOutcome::Cleaned { ir: cleaned, .. } = stage.clean(
        &program,
        &*facts,
        &compute_ir,
        &cx,
        &mut Fuel::new(5_000_000),
    ) else {
        panic!("expected compute() to be cleaned");
    };
    dexrs_ir::verify_with(&cleaned, s).expect("verified");
    assert!(
        !has_if(&cleaned),
        "both DexGuard parity opaque branches (plain + MBA) must fold"
    );
    assert!(
        !has_const_i32(&cleaned, 0x3e7),
        "dead MBA branch must be pruned"
    );
    assert!(
        !cleaned
            .insts
            .iter()
            .any(|i| matches!(i.op, Op::StaticPut { .. } | Op::StaticGet { .. })),
        "non-<clinit> parity counter updates ($10/$11) must be sliced away"
    );
    assert!(
        has_const_i32(&cleaned, 0x2a),
        "real return expression `p0 + 42` must survive"
    );

    // `<clinit>` MUST keep its initial `$10`/`$11` parity-establishing stores!
    let clinit_ir = dexrs_lift::lift_method(&program, clinit_m, &mut Fuel::new(5_000_000)).unwrap();
    let clinit_out = stage.clean(
        &program,
        &*facts,
        &clinit_ir,
        &cx,
        &mut Fuel::new(5_000_000),
    );
    let clinit_final = match &clinit_out {
        dexrs_plugin::StageOutcome::Cleaned { ir, .. } => ir,
        _ => &clinit_ir,
    };
    let clinit_sputs = clinit_final
        .insts
        .iter()
        .filter(|i| matches!(i.op, Op::StaticPut { .. }))
        .count();
    assert_eq!(
        clinit_sputs, 3,
        "<clinit> must preserve initial stores of Parity fields"
    );

    // `brokenCheck` MUST NOT fold its branch.
    let broken_ir = dexrs_lift::lift_method(&program, broken_m, &mut Fuel::new(5_000_000)).unwrap();
    let broken_out = stage.clean(
        &program,
        &*facts,
        &broken_ir,
        &cx,
        &mut Fuel::new(5_000_000),
    );
    assert!(
        matches!(broken_out, dexrs_plugin::StageOutcome::Unchanged { .. }),
        "broken parity counter must NOT be folded or sliced"
    );
}

#[test]
fn hmeatoyster_dead_junk_instance_fields_slice_soundly_with_negative_guards() {
    let hmeat_smali = r"
.class public Lcfg/HmeatoysterLike;
.super Ljava/lang/Object;

.field private o:I
.field private q:I
.field private w:I
.field private p:I
.field private liveOut:I

.method public constructor <init>()V
    .registers 2
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    const/4 v0, 0x3
    iput v0, p0, Lcfg/HmeatoysterLike;->o:I
    const/4 v0, 0x7
    iput v0, p0, Lcfg/HmeatoysterLike;->q:I
    return-void
.end method

.method public compute(I)I
    .registers 5
    iget v0, p0, Lcfg/HmeatoysterLike;->q:I
    iget v1, p0, Lcfg/HmeatoysterLike;->o:I
    mul-int v2, v0, v1
    add-int/lit8 v2, v2, 0xb
    iput v2, p0, Lcfg/HmeatoysterLike;->w:I
    xor-int/lit8 v2, v2, 0x55
    iput v2, p0, Lcfg/HmeatoysterLike;->p:I
    add-int/lit8 v3, p1, 0x5
    iput v3, p0, Lcfg/HmeatoysterLike;->liveOut:I
    return v3
.end method

.method public getLive()I
    .registers 2
    iget v0, p0, Lcfg/HmeatoysterLike;->liveOut:I
    return v0
.end method

# Negative NPE guard: nullable parameter `other` MUST NOT have its `iput` sliced!
.method public static touchOther(Lcfg/HmeatoysterLike;)V
    .registers 4
    iget v0, p0, Lcfg/HmeatoysterLike;->q:I
    iget v1, p0, Lcfg/HmeatoysterLike;->o:I
    mul-int v2, v0, v1
    iput v2, p0, Lcfg/HmeatoysterLike;->w:I
    return-void
.end method
";
    let dto_smali = r"
.class public Lcfg/PlainDto;
.super Ljava/lang/Object;

.field private id:I
.field private count:I

.method public constructor <init>(II)V
    .registers 3
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    iput p1, p0, Lcfg/PlainDto;->id:I
    iput p2, p0, Lcfg/PlainDto;->count:I
    return-void
.end method
";
    let ser_smali = r"
.class public Lcfg/SerJunk;
.super Ljava/lang/Object;
.implements Ljava/io/Serializable;

.field private a:I
.field private b:I

.method public constructor <init>()V
    .registers 2
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    const/4 v0, 0x3
    iput v0, p0, Lcfg/SerJunk;->a:I
    return-void
.end method

.method public run()V
    .registers 2
    iget v0, p0, Lcfg/SerJunk;->a:I
    add-int/lit8 v0, v0, 0x1
    iput v0, p0, Lcfg/SerJunk;->b:I
    return-void
.end method
";
    let Some(dex_bytes) = assemble_smali_files(
        "hmeatoyster_junk",
        &[
            ("HmeatoysterLike.smali", hmeat_smali),
            ("PlainDto.smali", dto_smali),
            ("SerJunk.smali", ser_smali),
        ],
    ) else {
        return;
    };
    let artifact =
        Artifact::from_bytes("hmeatoyster_junk.dex", Bytes::from(dex_bytes)).expect("artifact");
    let entries = artifact.dex_entries().expect("entries");
    let mut program = Program::new();
    program.set_framework(framework()).expect("framework");
    for entry in &entries {
        program
            .add_dex_with(
                &entry.to_string(),
                entry.open().expect("dex"),
                Role::Primary,
                entry.is_art_loadable(),
            )
            .expect("add dex");
    }
    program.finish().expect("finish");
    program.build_xrefs();

    let available: [&dyn Plugin; 2] = [&PLUGIN, &CFG_PLUGIN];
    let opts =
        PluginOptions::resolve(&available, &[CFG_ID], &[]).expect("resolve cfg-deobf options");
    let lift = |m: MethodId, fuel: &mut Fuel| dexrs_lift::lift_method(&program, m, fuel).ok();
    let cx = dexrs_plugin::StageCx {
        opts: &opts,
        jdk: None,
        pipelines: None,
        lift: &lift,
    };
    let stage: &dyn dexrs_plugin::IrStage = &CFG_PLUGIN;
    let scans: Vec<_> = program
        .classes()
        .map(|c| stage.scan(&program, c.id, &cx, &mut Fuel::new(10_000_000)))
        .collect();
    let facts = stage.merge(&program, scans, &cx, &mut Fuel::new(10_000_000));

    let s = program.symbols();
    let hm_cls = s
        .lookup_type("Lcfg/HmeatoysterLike;")
        .expect("HmeatoysterLike");
    let compute_m = s
        .lookup_method(hm_cls, "compute", s.lookup_proto_desc("(I)I").unwrap())
        .unwrap();
    let touch_other_m = s
        .lookup_method(
            hm_cls,
            "touchOther",
            s.lookup_proto_desc("(Lcfg/HmeatoysterLike;)V").unwrap(),
        )
        .unwrap();
    let dto_cls = s.lookup_type("Lcfg/PlainDto;").expect("PlainDto");
    let dto_init = s
        .lookup_method(dto_cls, "<init>", s.lookup_proto_desc("(II)V").unwrap())
        .unwrap();
    let ser_cls = s.lookup_type("Lcfg/SerJunk;").expect("SerJunk");
    let ser_run = s
        .lookup_method(ser_cls, "run", s.lookup_proto_desc("()V").unwrap())
        .unwrap();

    // 1. `HmeatoysterLike.compute`: `w` and `p` writes + dead `q`/`o` reads + arithmetic MUST slice,
    //    while `this.liveOut = p1 + 5` MUST remain!
    let compute_ir =
        dexrs_lift::lift_method(&program, compute_m, &mut Fuel::new(5_000_000)).unwrap();
    let dexrs_plugin::StageOutcome::Cleaned { ir: cleaned, .. } = stage.clean(
        &program,
        &*facts,
        &compute_ir,
        &cx,
        &mut Fuel::new(5_000_000),
    ) else {
        panic!("expected HmeatoysterLike.compute to be cleaned");
    };
    dexrs_ir::verify_with(&cleaned, s).expect("verified");
    let remaining_iputs: Vec<_> = cleaned
        .insts
        .iter()
        .filter_map(|i| match i.op {
            Op::InstancePut { field, .. } => {
                s.get_field(field).and_then(|fs| s.get_string(fs.name))
            }
            _ => None,
        })
        .collect();
    assert_eq!(
        remaining_iputs,
        vec!["liveOut"],
        "only liveOut write may survive; dead junk writes w/p must be sliced"
    );
    assert!(
        !cleaned
            .insts
            .iter()
            .any(|i| matches!(i.op, Op::InstanceGet { .. })),
        "dead junk reads q/o on non-null `this` must be pruned too"
    );

    // 2. `touchOther(nullable)`: receiver is nullable param -> MUST NOT slice (preserves NPE!).
    let touch_ir =
        dexrs_lift::lift_method(&program, touch_other_m, &mut Fuel::new(5_000_000)).unwrap();
    let touch_out = stage.clean(&program, &*facts, &touch_ir, &cx, &mut Fuel::new(5_000_000));
    assert!(
        matches!(touch_out, dexrs_plugin::StageOutcome::Unchanged { .. }),
        "nullable parameter receiver must NOT have iput/iget sliced"
    );

    // 3. `PlainDto.<init>`: plain constructor-only field stores -> MUST NOT slice (DTO safety!).
    let dto_ir = dexrs_lift::lift_method(&program, dto_init, &mut Fuel::new(5_000_000)).unwrap();
    let dto_out = stage.clean(&program, &*facts, &dto_ir, &cx, &mut Fuel::new(5_000_000));
    assert!(
        matches!(dto_out, dexrs_plugin::StageOutcome::Unchanged { .. }),
        "plain DTO constructor fields must NOT be sliced"
    );

    // 4. `SerJunk.run`: Serializable class -> MUST NOT slice!
    let ser_ir = dexrs_lift::lift_method(&program, ser_run, &mut Fuel::new(5_000_000)).unwrap();
    let ser_out = stage.clean(&program, &*facts, &ser_ir, &cx, &mut Fuel::new(5_000_000));
    assert!(
        matches!(ser_out, dexrs_plugin::StageOutcome::Unchanged { .. }),
        "Serializable class fields must NOT be sliced"
    );
}

#[test]
fn dexguard_null_checked_byte_table_and_hibyte_string_decryptor_folds() {
    let smali = r"
.class public Lcfg/DgTable;
.super Ljava/lang/Object;

.field private static final $$c:[B

.method static constructor <clinit>()V
    .registers 1
    const/4 v0, 0x4
    new-array v0, v0, [B
    fill-array-data v0, :arr
    sput-object v0, Lcfg/DgTable;->$$c:[B
    return-void
    :arr
    .array-data 1
        0x1t
        0x2t
        0x3t
        0x4t
    .end array-data
.end method

.method private static $$g(I)Ljava/lang/String;
    .registers 6
    sget-object v0, Lcfg/DgTable;->$$c:[B
    const/4 v1, 0x2
    new-array v2, v1, [B
    if-eqz v0, :null_branch
    const/4 v3, 0x0
    aget-byte v4, v0, v3
    add-int/2addr v4, p0
    int-to-byte v4, v4
    aput-byte v4, v2, v3
    const/4 v3, 0x1
    aget-byte v4, v0, v3
    add-int/2addr v4, p0
    int-to-byte v4, v4
    aput-byte v4, v2, v3
    new-instance v0, Ljava/lang/String;
    const/4 v3, 0x0
    invoke-direct {v0, v2, v3}, Ljava/lang/String;-><init>([BI)V
    return-object v0
    :null_branch
    const-string v0, ''
    return-object v0
.end method

.method public static greeting()Ljava/lang/String;
    .registers 1
    const/16 v0, 0x40
    invoke-static {v0}, Lcfg/DgTable;->$$g(I)Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method
"
    .replace("''", "\"\"");
    let Some(dex_bytes) = assemble_smali_files("dg_table", &[("DgTable.smali", &smali)]) else {
        return;
    };
    let artifact = Artifact::from_bytes("dg_table.dex", Bytes::from(dex_bytes)).expect("artifact");
    let entries = artifact.dex_entries().expect("entries");
    let mut program = Program::new();
    program.set_framework(framework()).expect("framework");
    for entry in &entries {
        program
            .add_dex_with(
                &entry.to_string(),
                entry.open().expect("dex"),
                Role::Primary,
                entry.is_art_loadable(),
            )
            .expect("add dex");
    }
    program.finish().expect("finish");
    program.build_xrefs();

    let available: [&dyn Plugin; 2] = [&PLUGIN, &CFG_PLUGIN];
    let opts = PluginOptions::resolve(&available, &[ID, CFG_ID], &["string-decrypt.min-sdk=21"])
        .expect("resolve options");
    let lift = |m: MethodId, fuel: &mut Fuel| dexrs_lift::lift_method(&program, m, fuel).ok();
    let cx = dexrs_plugin::StageCx {
        opts: &opts,
        jdk: None,
        pipelines: None,
        lift: &lift,
    };
    let stage: &dyn dexrs_plugin::IrStage = &PLUGIN;
    let scans: Vec<_> = program
        .classes()
        .map(|c| stage.scan(&program, c.id, &cx, &mut Fuel::new(10_000_000)))
        .collect();
    let facts = stage.merge(&program, scans, &cx, &mut Fuel::new(10_000_000));

    let s = program.symbols();
    let cls = s.lookup_type("Lcfg/DgTable;").expect("DgTable");
    let greeting_m = s
        .lookup_method(
            cls,
            "greeting",
            s.lookup_proto_desc("()Ljava/lang/String;").unwrap(),
        )
        .unwrap();
    let ir = dexrs_lift::lift_method(&program, greeting_m, &mut Fuel::new(5_000_000)).unwrap();
    let dexrs_plugin::StageOutcome::Cleaned {
        ir: cleaned,
        record,
    } = stage.clean(&program, &*facts, &ir, &cx, &mut Fuel::new(5_000_000))
    else {
        panic!("expected DgTable.greeting() to fold via $$g and String([BI)V");
    };
    dexrs_ir::verify_with(&cleaned, s).expect("verified");
    assert!(
        record
            .folds
            .iter()
            .any(|f| { f.value.as_ref() == Some(&dexrs_plugin::WireValue::string("AB")) }),
        "expected greeting() to fold to \"AB\" (0x41, 0x42); folds: {:?}",
        record.folds
    );
}
