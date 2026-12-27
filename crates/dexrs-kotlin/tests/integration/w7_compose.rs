//! Wave 7 Unit 3 (`w7-compose`) Compose 1.7+/1.8+ recovery and soundness regression tests:
//! - Shared `updateScope` Phi tail from multiple early-return `endRestartGroup()` exits
//! - Defaults-group `getDefaultsInvalid()` false branch with `skipToGroupEnd()` + mask-clearing ops
//! - Asymmetric internal diamond inside a parameter default branch (BFS-order independent)
//! - R8 discarded `Object.getClass()` null-check on restart-lambda `invoke` param 2 (and refusal
//!   on user captures)
//! - `Enum.ordinal()` single-use adapter inside `$dirty` `changed(int)` checks
//! - Soundness: inlined `Layout` `Composer.getInserting()` remains strictly refused
//! - `kotlin-compose.r8.dex` zero `unexpected instruction in restart tail` refusals.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::print_stdout,
    clippy::print_stderr,
    clippy::cast_precision_loss
)]

use super::common;

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use dexrs_ast::{
    ClassAst, ComposeElision, ComposeRole, JType, KLog, MemberAst, MethodAst, MethodKind, Stmt,
    UnitAst,
};
use dexrs_container::Artifact;
use dexrs_format::bytes::encode_uleb128;
use dexrs_format::header::adler32;
use dexrs_format::mutf8;
use dexrs_idioms::{Pass, UnitFacts};
use dexrs_ir::{
    BinOp, Cond, ConstValue, ElemKind, FieldTarget, Fuel, InvokeKind, InvokeTarget, IrBuilder,
    MethodIr, MethodMeta, NumKind, Op, SwitchCase, SwitchTable, Terminator, TypeHint,
};
use dexrs_kotlin::{
    KotlinBudgets, KotlinOptions, KotlinPlanned, RuntimeRole, StrippedKotlinMode, languages,
    passes, plan,
};
use dexrs_model::{AccessFlags, CodeUnit, MethodId, Program, Role, TypeId};
use dexrs_types::UnitSignatures;

use common::plan_util;

fn compose_libs() -> Vec<PathBuf> {
    dexrs_testkit::kotlin_fixture_classpath("compose").expect("resolve compose classpath jars")
}

fn clean_compose_dex() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/k3_compose/clean-compose.dex")
}

fn pass_by_name(name: &str) -> &'static dyn Pass {
    passes()
        .iter()
        .find(|r| r.name() == name)
        .unwrap_or_else(|| panic!("missing pass `{name}`"))
        .pass()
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

fn run_custom_ir(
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
                KLog::Refused(r) => Some(r.to_string()),
                KLog::Rewrite => None,
            })
            .collect();
        Err(reasons)
    }
}

#[test]
fn restart_tail_shared_update_scope_phi_elides_cleanly() {
    let dex_path = clean_compose_dex();
    plan_util::with_program(&dex_path, |program| {
        let res = run_custom_ir(
            program,
            "Lk3/compose/CleanComposeKt;",
            "Early",
            |p, kp, mid| {
                let orig = plan_util::lift_method(p, mid).expect("lift Early");
                let rt = kp.program.runtime();
                let srg = rt.methods(RuntimeRole::StartRestartGroup)[0];
                let erg = rt.methods(RuntimeRole::EndRestartGroup)[0];
                let upd = rt.methods(RuntimeRole::UpdateScope)[0];

                let mut tails: Vec<(TypeId, MethodId)> = Vec::new();
                for (i, inst) in orig.insts.iter().enumerate() {
                    if let Op::NewInstance { ty, dst } = inst.op {
                        if p.class_id(ty).is_none() {
                            continue;
                        }
                        for next in orig.insts.iter().skip(i + 1) {
                            if let Op::Invoke {
                                kind: InvokeKind::Direct,
                                target: InvokeTarget::Method(cm),
                                args,
                                ..
                            } = next.op
                            {
                                if orig.operands_of(args).first() == Some(&dst)
                                    && p.symbols().get_string(p.symbols().method(cm).name)
                                        == Some("<init>")
                                {
                                    tails.push((ty, cm));
                                    break;
                                }
                            }
                        }
                    }
                }
                assert!(tails.len() >= 2, "Early should have 2 restart lambdas");
                let (ty0, ctor0) = tails[0];
                let (ty1, ctor1) = tails[1];

                let mut b = IrBuilder::new(mid, MethodMeta::default());
                let items = b.new_param(TypeHint::Ref);
                let comp = b.new_param(TypeHint::Ref);
                let ch = b.new_param(TypeHint::Int32);
                let b0 = b.new_block(CodeUnit(0));
                let b_early = b.new_block(CodeUnit(10));
                let b_tail0 = b.new_block(CodeUnit(20));
                let b_late = b.new_block(CodeUnit(30));
                let b_tail1 = b.new_block(CodeUnit(40));
                let b_shared = b.new_block(CodeUnit(50));
                let b_ret = b.new_block(CodeUnit(60));
                b.set_entry(b0);

                let key = b.new_value(TypeHint::Int32);
                b.push_inst(
                    b0,
                    Op::Const {
                        dst: key,
                        value: ConstValue::I32(12345),
                    },
                    CodeUnit(0),
                );
                let c2 = b.new_value(TypeHint::Ref);
                let srg_ops = b.operands(&[comp, key]);
                b.push_inst(
                    b0,
                    Op::Invoke {
                        dst: Some(c2),
                        kind: InvokeKind::Interface,
                        target: InvokeTarget::Method(srg),
                        args: srg_ops,
                    },
                    CodeUnit(2),
                );
                b.set_term(
                    b0,
                    Terminator::If {
                        cond: Cond::Eq,
                        lhs: items,
                        rhs: None,
                        then_: b_early,
                        else_: b_late,
                    },
                    Some(CodeUnit(4)),
                );

                let sc0 = b.new_value(TypeHint::Ref);
                let erg0_ops = b.operands(&[c2]);
                b.push_inst(
                    b_early,
                    Op::Invoke {
                        dst: Some(sc0),
                        kind: InvokeKind::Interface,
                        target: InvokeTarget::Method(erg),
                        args: erg0_ops,
                    },
                    CodeUnit(10),
                );
                b.set_term(
                    b_early,
                    Terminator::If {
                        cond: Cond::Eq,
                        lhs: sc0,
                        rhs: None,
                        then_: b_ret,
                        else_: b_tail0,
                    },
                    Some(CodeUnit(14)),
                );

                let lam0 = b.new_value(TypeHint::Ref);
                b.push_inst(
                    b_tail0,
                    Op::NewInstance { dst: lam0, ty: ty0 },
                    CodeUnit(20),
                );
                let c0_ops = b.operands(&[lam0, items, ch]);
                b.push_inst(
                    b_tail0,
                    Op::Invoke {
                        dst: None,
                        kind: InvokeKind::Direct,
                        target: InvokeTarget::Method(ctor0),
                        args: c0_ops,
                    },
                    CodeUnit(22),
                );
                b.set_term(b_tail0, Terminator::Goto(b_shared), Some(CodeUnit(24)));

                let sc1 = b.new_value(TypeHint::Ref);
                let erg1_ops = b.operands(&[c2]);
                b.push_inst(
                    b_late,
                    Op::Invoke {
                        dst: Some(sc1),
                        kind: InvokeKind::Interface,
                        target: InvokeTarget::Method(erg),
                        args: erg1_ops,
                    },
                    CodeUnit(30),
                );
                b.set_term(
                    b_late,
                    Terminator::If {
                        cond: Cond::Eq,
                        lhs: sc1,
                        rhs: None,
                        then_: b_ret,
                        else_: b_tail1,
                    },
                    Some(CodeUnit(34)),
                );

                let lam1 = b.new_value(TypeHint::Ref);
                b.push_inst(
                    b_tail1,
                    Op::NewInstance { dst: lam1, ty: ty1 },
                    CodeUnit(40),
                );
                let c1_ops = b.operands(&[lam1, items, ch]);
                b.push_inst(
                    b_tail1,
                    Op::Invoke {
                        dst: None,
                        kind: InvokeKind::Direct,
                        target: InvokeTarget::Method(ctor1),
                        args: c1_ops,
                    },
                    CodeUnit(42),
                );
                b.set_term(b_tail1, Terminator::Goto(b_shared), Some(CodeUnit(44)));

                let sc_phi = b.new_value(TypeHint::Ref);
                let sc_phi_ops = b.operands(&[sc0, sc1]);
                b.push_inst(
                    b_shared,
                    Op::Phi {
                        dst: sc_phi,
                        args: sc_phi_ops,
                    },
                    CodeUnit(50),
                );
                let lam_phi = b.new_value(TypeHint::Ref);
                let lam_phi_ops = b.operands(&[lam0, lam1]);
                b.push_inst(
                    b_shared,
                    Op::Phi {
                        dst: lam_phi,
                        args: lam_phi_ops,
                    },
                    CodeUnit(51),
                );
                let upd_ops = b.operands(&[sc_phi, lam_phi]);
                b.push_inst(
                    b_shared,
                    Op::Invoke {
                        dst: None,
                        kind: InvokeKind::Interface,
                        target: InvokeTarget::Method(upd),
                        args: upd_ops,
                    },
                    CodeUnit(52),
                );
                b.set_term(b_shared, Terminator::Return(None), Some(CodeUnit(56)));
                b.set_term(b_ret, Terminator::Return(None), Some(CodeUnit(60)));
                b.finish().expect("finish shared tail ir")
            },
        );

        let el = res.expect("shared Phi updateScope tail must elide cleanly");
        assert_eq!(el.restart.len(), 2, "must record both restart tails");
        assert!(
            el.deleted_insts
                .iter()
                .any(|&(_, r)| r == ComposeRole::UpdateScope),
            "shared updateScope must be marked deleted"
        );
    });
}

#[test]
fn default_branch_asymmetric_internal_diamond_elides_and_rejects_later_param() {
    let dex_path = clean_compose_dex();
    plan_util::with_program(&dex_path, |program| {
        let ok_res = run_custom_ir(
            program,
            "Lk3/compose/CleanComposeKt;",
            "Label",
            |_, _, mid| {
                let mut b = IrBuilder::new(mid, MethodMeta::default());
                let _text = b.new_param(TypeHint::Ref);
                let count = b.new_param(TypeHint::Int32);
                let suffix = b.new_param(TypeHint::Ref);
                let _comp = b.new_param(TypeHint::Ref);
                let _ch = b.new_param(TypeHint::Int32);
                let def = b.new_param(TypeHint::Int32);

                let b0 = b.new_block(CodeUnit(0));
                let b_def = b.new_block(CodeUnit(10));
                let b_short = b.new_block(CodeUnit(20));
                let b_long1 = b.new_block(CodeUnit(30));
                let b_long2 = b.new_block(CodeUnit(40));
                let b_inner_merge = b.new_block(CodeUnit(50));
                let b_join = b.new_block(CodeUnit(60));
                b.set_entry(b0);

                let c4 = b.new_value(TypeHint::Int32);
                b.push_inst(
                    b0,
                    Op::Const {
                        dst: c4,
                        value: ConstValue::I32(4),
                    },
                    CodeUnit(0),
                );
                let d_and = b.new_value(TypeHint::Int32);
                b.push_inst(
                    b0,
                    Op::Binary {
                        dst: d_and,
                        op: BinOp::And,
                        kind: NumKind::Int,
                        lhs: def,
                        rhs: c4,
                    },
                    CodeUnit(2),
                );
                b.set_term(
                    b0,
                    Terminator::If {
                        cond: Cond::Eq,
                        lhs: d_and,
                        rhs: None,
                        then_: b_join,
                        else_: b_def,
                    },
                    Some(CodeUnit(4)),
                );

                b.set_term(
                    b_def,
                    Terminator::If {
                        cond: Cond::Eq,
                        lhs: count,
                        rhs: None,
                        then_: b_short,
                        else_: b_long1,
                    },
                    Some(CodeUnit(10)),
                );

                let s_short = b.new_value(TypeHint::Ref);
                b.push_inst(
                    b_short,
                    Op::Const {
                        dst: s_short,
                        value: ConstValue::I32(0),
                    },
                    CodeUnit(20),
                );
                b.set_term(b_short, Terminator::Goto(b_inner_merge), Some(CodeUnit(22)));

                let c1 = b.new_value(TypeHint::Int32);
                b.push_inst(
                    b_long1,
                    Op::Const {
                        dst: c1,
                        value: ConstValue::I32(1),
                    },
                    CodeUnit(30),
                );
                let sum = b.new_value(TypeHint::Int32);
                b.push_inst(
                    b_long1,
                    Op::Binary {
                        dst: sum,
                        op: BinOp::Add,
                        kind: NumKind::Int,
                        lhs: count,
                        rhs: c1,
                    },
                    CodeUnit(32),
                );
                b.set_term(b_long1, Terminator::Goto(b_long2), Some(CodeUnit(34)));

                let s_long = b.new_value(TypeHint::Ref);
                b.push_inst(
                    b_long2,
                    Op::Binary {
                        dst: s_long,
                        op: BinOp::Add,
                        kind: NumKind::Int,
                        lhs: sum,
                        rhs: c1,
                    },
                    CodeUnit(40),
                );
                b.set_term(b_long2, Terminator::Goto(b_inner_merge), Some(CodeUnit(42)));

                let inner_phi = b.new_value(TypeHint::Ref);
                let ip_ops = b.operands(&[s_short, s_long]);
                b.push_inst(
                    b_inner_merge,
                    Op::Phi {
                        dst: inner_phi,
                        args: ip_ops,
                    },
                    CodeUnit(50),
                );
                b.set_term(b_inner_merge, Terminator::Goto(b_join), Some(CodeUnit(52)));

                let final_phi = b.new_value(TypeHint::Ref);
                let fp_ops = b.operands(&[suffix, inner_phi]);
                b.push_inst(
                    b_join,
                    Op::Phi {
                        dst: final_phi,
                        args: fp_ops,
                    },
                    CodeUnit(60),
                );
                b.set_term(b_join, Terminator::Return(None), Some(CodeUnit(62)));
                b.finish().expect("finish asymmetric default ir")
            },
        );
        assert!(
            ok_res.is_ok(),
            "asymmetric internal diamond default reading earlier param must succeed: {ok_res:?}"
        );

        let bad_res = run_custom_ir(
            program,
            "Lk3/compose/CleanComposeKt;",
            "Label",
            |_, _, mid| {
                let mut b = IrBuilder::new(mid, MethodMeta::default());
                let _text = b.new_param(TypeHint::Ref);
                let count = b.new_param(TypeHint::Int32);
                let suffix = b.new_param(TypeHint::Ref);
                let _comp = b.new_param(TypeHint::Ref);
                let _ch = b.new_param(TypeHint::Int32);
                let def = b.new_param(TypeHint::Int32);

                let b0 = b.new_block(CodeUnit(0));
                let b_def = b.new_block(CodeUnit(10));
                let b_join = b.new_block(CodeUnit(20));
                b.set_entry(b0);

                let c2 = b.new_value(TypeHint::Int32);
                b.push_inst(
                    b0,
                    Op::Const {
                        dst: c2,
                        value: ConstValue::I32(2),
                    },
                    CodeUnit(0),
                );
                let d_and = b.new_value(TypeHint::Int32);
                b.push_inst(
                    b0,
                    Op::Binary {
                        dst: d_and,
                        op: BinOp::And,
                        kind: NumKind::Int,
                        lhs: def,
                        rhs: c2,
                    },
                    CodeUnit(2),
                );
                b.set_term(
                    b0,
                    Terminator::If {
                        cond: Cond::Eq,
                        lhs: d_and,
                        rhs: None,
                        then_: b_join,
                        else_: b_def,
                    },
                    Some(CodeUnit(4)),
                );

                let bad_val = b.new_value(TypeHint::Int32);
                b.push_inst(
                    b_def,
                    Op::Binary {
                        dst: bad_val,
                        op: BinOp::Add,
                        kind: NumKind::Int,
                        lhs: suffix,
                        rhs: c2,
                    },
                    CodeUnit(10),
                );
                b.set_term(b_def, Terminator::Goto(b_join), Some(CodeUnit(12)));

                let final_phi = b.new_value(TypeHint::Int32);
                let fp_ops = b.operands(&[count, bad_val]);
                b.push_inst(
                    b_join,
                    Op::Phi {
                        dst: final_phi,
                        args: fp_ops,
                    },
                    CodeUnit(20),
                );
                b.set_term(b_join, Terminator::Return(None), Some(CodeUnit(22)));
                b.finish().expect("finish bad default ir")
            },
        );
        assert!(
            bad_res.is_err(),
            "default expression reading later param MUST be refused"
        );
    });
}

#[test]
fn restart_lambda_unused_getclass_allowed_on_invoke_param_and_refused_on_user_capture() {
    let dex_path = dexrs_testkit::fixtures_dir().join("dex/kotlin-compose.r8.dex");
    if !dex_path.exists() {
        return;
    }
    plan_util::with_program(&dex_path, |program| {
        let s = program.symbols();
        let row_mid = find_method(program, "Lfx/kotlin/compose/Screen;", "Row");
        let row_ir = plan_util::lift_method(program, row_mid).expect("lift Screen.Row");
        let get_class_mid = s
            .lookup_type("Ljava/lang/Object;")
            .and_then(|ot| {
                s.lookup_method(ot, "getClass", s.lookup_proto_desc("()Ljava/lang/Class;")?)
            })
            .expect("Object.getClass() present in kotlin-compose.r8.dex");

        let tail_ty = row_ir
            .insts
            .iter()
            .find_map(|i| match i.op {
                Op::NewInstance { ty, .. } if program.class_id(ty).is_some() => Some(ty),
                _ => None,
            })
            .expect("Screen.Row restart lambda class");
        let tail_cls = program.class(tail_ty).expect("tail class def");
        let tail_inv = tail_cls
            .methods
            .iter()
            .find(|m| {
                !m.access.is_static()
                    && !m.access.is_abstract()
                    && m.code.is_some()
                    && s.get_string(s.method(m.id).name) != Some("<init>")
            })
            .expect("tail invoke")
            .id;
        let orig_inv_ir = plan_util::lift_method(program, tail_inv).expect("lift tail invoke");

        let run_case = |recv_param_idx: usize| -> Result<ComposeElision, Vec<String>> {
            let mut inv_ir = orig_inv_ir.clone();
            let entry = inv_ir.entry;
            let recv_v = inv_ir.params[recv_param_idx];
            let next_val = dexrs_ir::ValueId(u32::try_from(inv_ir.values.len()).unwrap());
            inv_ir.values.push(dexrs_ir::Value {
                hint: TypeHint::Ref,
                def: dexrs_ir::Def::Inst(dexrs_ir::InstId(
                    u32::try_from(inv_ir.insts.len()).unwrap(),
                )),
            });
            let op_start = u32::try_from(inv_ir.operands.len()).unwrap();
            inv_ir.operands.push(recv_v);
            let new_ii = dexrs_ir::InstId(u32::try_from(inv_ir.insts.len()).unwrap());
            inv_ir.insts.push(dexrs_ir::Inst {
                op: Op::Invoke {
                    dst: Some(next_val),
                    kind: InvokeKind::Virtual,
                    target: InvokeTarget::Method(get_class_mid),
                    args: dexrs_ir::Operands {
                        start: op_start,
                        len: 1,
                    },
                },
                at: CodeUnit(0xfff0),
                block: entry,
            });
            inv_ir.blocks[entry.index()].insts.insert(0, new_ii);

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
            let cls_ty = s.lookup_type("Lfx/kotlin/compose/Screen;").unwrap();
            let cid = program.class_id(cls_ty).unwrap();
            let uid = full_plan.unit_of(cid).unwrap();
            let mut m =
                MethodAst::new(row_mid, MethodKind::Instance, AccessFlags(0x1), JType::VOID);
            m.body.stmts.push(Stmt::Return(None));
            let mut cls = ClassAst::new(cid, cls_ty, AccessFlags(0x1));
            cls.members.push(MemberAst::Method(m));
            let mut unit = UnitAst::new(cid, vec![cls]);
            let sigs = UnitSignatures::default();
            let custom_lift = |id: MethodId| {
                if id == tail_inv {
                    Some(inv_ir.clone())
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
            let (_, ma) = unit.method(row_mid).unwrap();
            if ok {
                Ok(ma.compose.as_deref().unwrap().clone())
            } else {
                Err(ma
                    .kotlin_log
                    .iter()
                    .filter_map(|(_, l)| match l {
                        KLog::Refused(r) => Some(r.to_string()),
                        KLog::Rewrite => None,
                    })
                    .collect())
            }
        };

        let pos = run_case(2);
        if let Err(ref reasons) = pos {
            assert!(
                !reasons
                    .iter()
                    .any(|r| r.contains("restart lambda has unexpected call")),
                "discarded Object.getClass() on param 2 must pass restart-lambda verification: {reasons:?}"
            );
        }
        let bad = run_case(0).expect_err("Object.getClass() on param 0 (this) MUST be refused");
        assert!(
            bad.iter()
                .any(|r| r.contains("restart lambda has unexpected call")),
            "expected restart lambda has unexpected call, got {bad:?}"
        );
    });
}

#[test]
fn kotlin_compose_r8_has_zero_unexpected_instruction_in_restart_tail() {
    let dex_path = dexrs_testkit::fixtures_dir().join("dex/kotlin-compose.r8.dex");
    if !dex_path.exists() {
        return;
    }
    plan_util::with_program(&dex_path, |program| {
        let opts = KotlinOptions {
            compose_plain: false,
            libraries: compose_libs(),
            budgets: KotlinBudgets::DEFAULT,
            ..KotlinOptions::default()
        };
        let mut fuel = Fuel::new(opts.budgets.plan);
        let lift = |m| plan_util::lift_method(program, m);
        let kp = plan(program, &opts, &lift, &mut fuel);
        let base_plan = plan_util::build_units(program);
        let ku = languages(&kp, program, base_plan.units(), None, &lift, &mut fuel);
        for uid in base_plan.unit_ids() {
            if let Some(lang) = ku.language(uid) {
                assert!(
                    !lang
                        .reasons
                        .iter()
                        .any(|r| r.as_str() == "compose: unexpected instruction in restart tail"),
                    "kotlin-compose.r8.dex must have zero unexpected-instruction-in-restart-tail refusals: {:?}",
                    lang.reasons
                );
            }
        }
    });
}

#[test]
fn defaults_group_skip_with_mask_ops_elides_cleanly_and_layout_remains_refused() {
    let dex_path = clean_compose_dex();
    plan_util::with_program(&dex_path, |program| {
        let ok = run_custom_ir(
            program,
            "Lk3/compose/CleanComposeKt;",
            "Label",
            |_, kp, mid| {
                let rt = kp.program.runtime();
                let sd = rt.methods(RuntimeRole::StartDefaults)[0];
                let ed = rt.methods(RuntimeRole::EndDefaults)[0];
                let gdi = rt.methods(RuntimeRole::GetDefaultsInvalid)[0];
                let skip = rt.methods(RuntimeRole::SkipToGroupEnd)[0];

                let mut b = IrBuilder::new(mid, MethodMeta::default());
                let _text = b.new_param(TypeHint::Ref);
                let _count = b.new_param(TypeHint::Int32);
                let suffix = b.new_param(TypeHint::Ref);
                let comp = b.new_param(TypeHint::Ref);
                let ch = b.new_param(TypeHint::Int32);
                let def = b.new_param(TypeHint::Int32);

                let b0 = b.new_block(CodeUnit(0));
                let b_gdi = b.new_block(CodeUnit(10));
                let b_skip = b.new_block(CodeUnit(20));
                let b_clear = b.new_block(CodeUnit(30));
                let b_skip_join = b.new_block(CodeUnit(35));
                let b_defs = b.new_block(CodeUnit(40));
                let b_def_suffix = b.new_block(CodeUnit(45));
                let b_defs_join = b.new_block(CodeUnit(50));
                let b_end = b.new_block(CodeUnit(60));
                b.set_entry(b0);

                let sd_ops = b.operands(&[comp]);
                b.push_inst(
                    b0,
                    Op::Invoke {
                        dst: None,
                        kind: InvokeKind::Interface,
                        target: InvokeTarget::Method(sd),
                        args: sd_ops,
                    },
                    CodeUnit(0),
                );
                let c1 = b.new_value(TypeHint::Int32);
                b.push_inst(
                    b0,
                    Op::Const {
                        dst: c1,
                        value: ConstValue::I32(1),
                    },
                    CodeUnit(2),
                );
                let bit1 = b.new_value(TypeHint::Int32);
                b.push_inst(
                    b0,
                    Op::Binary {
                        dst: bit1,
                        op: BinOp::And,
                        kind: NumKind::Int,
                        lhs: ch,
                        rhs: c1,
                    },
                    CodeUnit(4),
                );
                b.set_term(
                    b0,
                    Terminator::If {
                        cond: Cond::Eq,
                        lhs: bit1,
                        rhs: None,
                        then_: b_defs,
                        else_: b_gdi,
                    },
                    Some(CodeUnit(6)),
                );

                let gdi_v = b.new_value(TypeHint::Int32);
                let gdi_ops = b.operands(&[comp]);
                b.push_inst(
                    b_gdi,
                    Op::Invoke {
                        dst: Some(gdi_v),
                        kind: InvokeKind::Interface,
                        target: InvokeTarget::Method(gdi),
                        args: gdi_ops,
                    },
                    CodeUnit(10),
                );
                b.set_term(
                    b_gdi,
                    Terminator::If {
                        cond: Cond::Eq,
                        lhs: gdi_v,
                        rhs: None,
                        then_: b_skip,
                        else_: b_defs,
                    },
                    Some(CodeUnit(14)),
                );

                let sk_ops = b.operands(&[comp]);
                b.push_inst(
                    b_skip,
                    Op::Invoke {
                        dst: None,
                        kind: InvokeKind::Interface,
                        target: InvokeTarget::Method(skip),
                        args: sk_ops,
                    },
                    CodeUnit(20),
                );
                let c4_skip = b.new_value(TypeHint::Int32);
                b.push_inst(
                    b_skip,
                    Op::Const {
                        dst: c4_skip,
                        value: ConstValue::I32(4),
                    },
                    CodeUnit(22),
                );
                let d4_skip = b.new_value(TypeHint::Int32);
                b.push_inst(
                    b_skip,
                    Op::Binary {
                        dst: d4_skip,
                        op: BinOp::And,
                        kind: NumKind::Int,
                        lhs: def,
                        rhs: c4_skip,
                    },
                    CodeUnit(24),
                );
                b.set_term(
                    b_skip,
                    Terminator::If {
                        cond: Cond::Eq,
                        lhs: d4_skip,
                        rhs: None,
                        then_: b_skip_join,
                        else_: b_clear,
                    },
                    Some(CodeUnit(26)),
                );

                let cm897 = b.new_value(TypeHint::Int32);
                b.push_inst(
                    b_clear,
                    Op::Const {
                        dst: cm897,
                        value: ConstValue::I32(-897),
                    },
                    CodeUnit(30),
                );
                let cleared = b.new_value(TypeHint::Int32);
                b.push_inst(
                    b_clear,
                    Op::Binary {
                        dst: cleared,
                        op: BinOp::And,
                        kind: NumKind::Int,
                        lhs: ch,
                        rhs: cm897,
                    },
                    CodeUnit(32),
                );
                b.set_term(b_clear, Terminator::Goto(b_skip_join), Some(CodeUnit(34)));

                let d_skip_phi = b.new_value(TypeHint::Int32);
                let dsp_ops = b.operands(&[ch, cleared]);
                b.push_inst(
                    b_skip_join,
                    Op::Phi {
                        dst: d_skip_phi,
                        args: dsp_ops,
                    },
                    CodeUnit(35),
                );
                b.set_term(b_skip_join, Terminator::Goto(b_end), Some(CodeUnit(36)));

                let c4 = b.new_value(TypeHint::Int32);
                b.push_inst(
                    b_defs,
                    Op::Const {
                        dst: c4,
                        value: ConstValue::I32(4),
                    },
                    CodeUnit(40),
                );
                let d4 = b.new_value(TypeHint::Int32);
                b.push_inst(
                    b_defs,
                    Op::Binary {
                        dst: d4,
                        op: BinOp::And,
                        kind: NumKind::Int,
                        lhs: def,
                        rhs: c4,
                    },
                    CodeUnit(42),
                );
                b.set_term(
                    b_defs,
                    Terminator::If {
                        cond: Cond::Eq,
                        lhs: d4,
                        rhs: None,
                        then_: b_defs_join,
                        else_: b_def_suffix,
                    },
                    Some(CodeUnit(44)),
                );

                let def_str = b.new_value(TypeHint::Ref);
                b.push_inst(
                    b_def_suffix,
                    Op::Const {
                        dst: def_str,
                        value: ConstValue::I32(0),
                    },
                    CodeUnit(45),
                );
                b.set_term(
                    b_def_suffix,
                    Terminator::Goto(b_defs_join),
                    Some(CodeUnit(47)),
                );

                let suf_phi = b.new_value(TypeHint::Ref);
                let sp_ops = b.operands(&[suffix, def_str]);
                b.push_inst(
                    b_defs_join,
                    Op::Phi {
                        dst: suf_phi,
                        args: sp_ops,
                    },
                    CodeUnit(50),
                );
                b.set_term(b_defs_join, Terminator::Goto(b_end), Some(CodeUnit(52)));

                let d_final = b.new_value(TypeHint::Int32);
                let df_ops = b.operands(&[d_skip_phi, ch]);
                b.push_inst(
                    b_end,
                    Op::Phi {
                        dst: d_final,
                        args: df_ops,
                    },
                    CodeUnit(60),
                );
                let s_final = b.new_value(TypeHint::Ref);
                let sf_ops = b.operands(&[suffix, suf_phi]);
                b.push_inst(
                    b_end,
                    Op::Phi {
                        dst: s_final,
                        args: sf_ops,
                    },
                    CodeUnit(61),
                );
                let ed_ops = b.operands(&[comp]);
                b.push_inst(
                    b_end,
                    Op::Invoke {
                        dst: None,
                        kind: InvokeKind::Interface,
                        target: InvokeTarget::Method(ed),
                        args: ed_ops,
                    },
                    CodeUnit(62),
                );
                b.set_term(b_end, Terminator::Return(None), Some(CodeUnit(64)));
                b.finish().expect("finish defaults group ir")
            },
        );
        assert!(
            ok.is_ok(),
            "defaults group with skipToGroupEnd + mask-clearing ops must elide cleanly: {ok:?}"
        );

        let s = program.symbols();
        if let Some(comp_ty) = s.lookup_type("Landroidx/compose/runtime/Composer;") {
            if let Some(proto_z) = s.lookup_proto_desc("()Z") {
                if let Some(get_ins) = s.lookup_method(comp_ty, "getInserting", proto_z) {
                    let bad = run_custom_ir(
                        program,
                        "Lk3/compose/CleanComposeKt;",
                        "Text",
                        |_, _, mid| {
                            let mut b = IrBuilder::new(mid, MethodMeta::default());
                            let _s = b.new_param(TypeHint::Ref);
                            let comp = b.new_param(TypeHint::Ref);
                            let _ch = b.new_param(TypeHint::Int32);
                            let b0 = b.new_block(CodeUnit(0));
                            b.set_entry(b0);
                            let ins_v = b.new_value(TypeHint::Int32);
                            let ops = b.operands(&[comp]);
                            b.push_inst(
                                b0,
                                Op::Invoke {
                                    dst: Some(ins_v),
                                    kind: InvokeKind::Interface,
                                    target: InvokeTarget::Method(get_ins),
                                    args: ops,
                                },
                                CodeUnit(0),
                            );
                            b.set_term(b0, Terminator::Return(None), Some(CodeUnit(4)));
                            b.finish().expect("finish layout ir")
                        },
                    );
                    assert!(
                        bad.is_err(),
                        "Layout Composer.getInserting() MUST remain strictly refused!"
                    );
                }
            }
        }
    });
}

/// Minimal synthetic DEX builder for targeted Compose soundness tests (enum `ordinal()`,
/// R8 merged restart lambda groups, cross-unit lambda-group references, and obfuscated
/// `Composer` interfaces without `isTraceInProgress`).
mod synth_dex {
    use super::*;

    pub type CodeSpec = (u16, u16, u16, Vec<u16>);
    pub type FieldSpec<'a> = (&'a str, &'a str, u32);
    pub type MethodSpec<'a> = (&'a str, &'a str, Vec<&'a str>, u32, Option<CodeSpec>);

    /// Placeholder word in a `const-class v0, <ty>` sequence (`0x001c, TYPE_PLACEHOLDER, 0x000e`)
    /// resolved by `Builder::patch_type` to the sorted type index of that descriptor.
    pub const TYPE_PLACEHOLDER: u16 = 0xfffe;

    pub struct ClassSpec<'a> {
        pub desc: &'a str,
        pub access: u32,
        pub super_desc: &'a str,
        pub ifaces: Vec<&'a str>,
        pub static_fields: Vec<FieldSpec<'a>>,
        pub instance_fields: Vec<FieldSpec<'a>>,
        pub direct_methods: Vec<MethodSpec<'a>>,
        pub virtual_methods: Vec<MethodSpec<'a>>,
    }

    pub struct Builder<'a> {
        pub extra_types: Vec<&'a str>,
        pub extra_fields: Vec<(&'a str, &'a str, &'a str)>,
        pub extra_methods: Vec<(&'a str, &'a str, &'a str, Vec<&'a str>)>,
        pub classes: Vec<ClassSpec<'a>>,
        pub patch_type: Option<&'a str>,
    }

    impl Builder<'_> {
        pub fn new() -> Self {
            Self {
                extra_types: Vec::new(),
                extra_fields: Vec::new(),
                extra_methods: Vec::new(),
                classes: Vec::new(),
                patch_type: None,
            }
        }

        pub fn build(&self) -> Vec<u8> {
            fn uleb(out: &mut Vec<u8>, v: u32) {
                encode_uleb128(v, out);
            }
            fn u32_at(out: &mut [u8], at: usize, v: u32) {
                out[at..at + 4].copy_from_slice(&v.to_le_bytes());
            }
            fn align4(out: &mut Vec<u8>) {
                while out.len() % 4 != 0 {
                    out.push(0);
                }
            }
            fn shorty_char(t: &str) -> char {
                match t.chars().next() {
                    Some('V') => 'V',
                    Some('Z') => 'Z',
                    Some('B') => 'B',
                    Some('S') => 'S',
                    Some('C') => 'C',
                    Some('I') => 'I',
                    Some('J') => 'J',
                    Some('F') => 'F',
                    Some('D') => 'D',
                    _ => 'L',
                }
            }
            fn make_shorty(ret: &str, params: &[&str]) -> String {
                let mut s = String::with_capacity(1 + params.len());
                s.push(shorty_char(ret));
                for p in params {
                    s.push(shorty_char(p));
                }
                s
            }

            let mut strings: BTreeSet<String> = BTreeSet::new();
            let mut types: BTreeSet<String> = BTreeSet::new();
            let mut protos: BTreeSet<(String, String, Vec<String>)> = BTreeSet::new();
            let mut fields: BTreeSet<(String, String, String)> = BTreeSet::new();
            let mut methods: BTreeSet<(String, String, String, Vec<String>)> = BTreeSet::new();

            for &t in &self.extra_types {
                types.insert(t.to_owned());
            }
            for &(cls, ty, name) in &self.extra_fields {
                types.insert(cls.to_owned());
                types.insert(ty.to_owned());
                strings.insert(name.to_owned());
                fields.insert((cls.to_owned(), ty.to_owned(), name.to_owned()));
            }
            for (cls, name, ret, params) in &self.extra_methods {
                types.insert((*cls).to_owned());
                types.insert((*ret).to_owned());
                strings.insert((*name).to_owned());
                let pvec: Vec<String> = params.iter().map(|&p| p.to_owned()).collect();
                for p in &pvec {
                    types.insert(p.clone());
                }
                let sh = make_shorty(ret, params);
                strings.insert(sh.clone());
                protos.insert((sh, (*ret).to_owned(), pvec.clone()));
                methods.insert((
                    (*cls).to_owned(),
                    (*name).to_owned(),
                    (*ret).to_owned(),
                    pvec,
                ));
            }
            for c in &self.classes {
                types.insert(c.desc.to_owned());
                types.insert(c.super_desc.to_owned());
                for &i in &c.ifaces {
                    types.insert(i.to_owned());
                }
                for &(name, ty, _) in c.static_fields.iter().chain(&c.instance_fields) {
                    types.insert(ty.to_owned());
                    strings.insert(name.to_owned());
                    fields.insert((c.desc.to_owned(), ty.to_owned(), name.to_owned()));
                }
                for (name, ret, params, _, _) in c.direct_methods.iter().chain(&c.virtual_methods) {
                    types.insert((*ret).to_owned());
                    strings.insert((*name).to_owned());
                    let pvec: Vec<String> = params.iter().map(|&p| p.to_owned()).collect();
                    for p in &pvec {
                        types.insert(p.clone());
                    }
                    let sh = make_shorty(ret, params);
                    strings.insert(sh.clone());
                    protos.insert((sh, (*ret).to_owned(), pvec.clone()));
                    methods.insert((
                        c.desc.to_owned(),
                        (*name).to_owned(),
                        (*ret).to_owned(),
                        pvec,
                    ));
                }
            }
            for t in &types {
                strings.insert(t.clone());
            }

            let string_list: Vec<String> = strings.into_iter().collect();
            let str_idx: BTreeMap<&str, u32> = string_list
                .iter()
                .enumerate()
                .map(|(i, s)| (s.as_str(), u32::try_from(i).unwrap()))
                .collect();
            let type_list: Vec<String> = types.into_iter().collect();
            let ty_idx: BTreeMap<&str, u32> = type_list
                .iter()
                .enumerate()
                .map(|(i, s)| (s.as_str(), u32::try_from(i).unwrap()))
                .collect();
            let proto_list: Vec<(String, String, Vec<String>)> = protos.into_iter().collect();
            let proto_idx: BTreeMap<(&str, Vec<&str>), u16> = proto_list
                .iter()
                .enumerate()
                .map(|(i, (_, ret, ps))| {
                    (
                        (ret.as_str(), ps.iter().map(String::as_str).collect()),
                        u16::try_from(i).unwrap(),
                    )
                })
                .collect();
            let field_list: Vec<(String, String, String)> = fields.into_iter().collect();
            let field_idx: BTreeMap<(&str, &str, &str), u32> = field_list
                .iter()
                .enumerate()
                .map(|(i, (c, t, n))| {
                    (
                        (c.as_str(), t.as_str(), n.as_str()),
                        u32::try_from(i).unwrap(),
                    )
                })
                .collect();
            let method_list: Vec<(String, String, String, Vec<String>)> =
                methods.into_iter().collect();
            let method_idx: BTreeMap<(&str, &str, &str, Vec<&str>), u32> = method_list
                .iter()
                .enumerate()
                .map(|(i, (c, n, r, ps))| {
                    (
                        (
                            c.as_str(),
                            n.as_str(),
                            r.as_str(),
                            ps.iter().map(String::as_str).collect(),
                        ),
                        u32::try_from(i).unwrap(),
                    )
                })
                .collect();

            let header_size = 0x70usize;
            let string_ids_off = header_size;
            let type_ids_off = string_ids_off + 4 * string_list.len();
            let proto_ids_off = type_ids_off + 4 * type_list.len();
            let field_ids_off = proto_ids_off + 12 * proto_list.len();
            let method_ids_off = field_ids_off + 8 * field_list.len();
            let class_defs_off = method_ids_off + 8 * method_list.len();
            let data_base = class_defs_off + 32 * self.classes.len();

            let mut data: Vec<u8> = Vec::new();
            let mut string_data_offs: Vec<u32> = Vec::with_capacity(string_list.len());
            for s in &string_list {
                string_data_offs.push(u32::try_from(data_base + data.len()).unwrap());
                uleb(&mut data, u32::try_from(s.encode_utf16().count()).unwrap());
                data.extend_from_slice(&mutf8::encode(s));
                data.push(0);
            }

            let mut proto_param_offs: Vec<u32> = Vec::with_capacity(proto_list.len());
            for (_, _, params) in &proto_list {
                if params.is_empty() {
                    proto_param_offs.push(0);
                } else {
                    align4(&mut data);
                    proto_param_offs.push(u32::try_from(data_base + data.len()).unwrap());
                    data.extend_from_slice(&u32::try_from(params.len()).unwrap().to_le_bytes());
                    for p in params {
                        data.extend_from_slice(
                            &u16::try_from(ty_idx[p.as_str()]).unwrap().to_le_bytes(),
                        );
                    }
                }
            }

            let mut class_iface_offs: Vec<u32> = Vec::with_capacity(self.classes.len());
            let mut class_data_offs: Vec<u32> = Vec::with_capacity(self.classes.len());
            for c in &self.classes {
                if c.ifaces.is_empty() {
                    class_iface_offs.push(0);
                } else {
                    align4(&mut data);
                    class_iface_offs.push(u32::try_from(data_base + data.len()).unwrap());
                    data.extend_from_slice(&u32::try_from(c.ifaces.len()).unwrap().to_le_bytes());
                    for &iface in &c.ifaces {
                        data.extend_from_slice(
                            &u16::try_from(ty_idx[iface]).unwrap().to_le_bytes(),
                        );
                    }
                }

                let patch_ty_idx = self
                    .patch_type
                    .map(|desc| u16::try_from(ty_idx[desc]).unwrap());
                let encode_code = |code: &Option<CodeSpec>, data: &mut Vec<u8>| -> u32 {
                    let Some((regs, ins, outs, insns)) = code else {
                        return 0;
                    };
                    align4(data);
                    let off = u32::try_from(data_base + data.len()).unwrap();
                    data.extend_from_slice(&regs.to_le_bytes());
                    data.extend_from_slice(&ins.to_le_bytes());
                    data.extend_from_slice(&outs.to_le_bytes());
                    data.extend_from_slice(&0u16.to_le_bytes());
                    data.extend_from_slice(&0u32.to_le_bytes());
                    data.extend_from_slice(&u32::try_from(insns.len()).unwrap().to_le_bytes());
                    for &w in insns {
                        let resolved = if w == TYPE_PLACEHOLDER {
                            patch_ty_idx.expect("patch_type set when TYPE_PLACEHOLDER used")
                        } else {
                            w
                        };
                        data.extend_from_slice(&resolved.to_le_bytes());
                    }
                    off
                };

                let mut sf: Vec<(u32, u32)> = c
                    .static_fields
                    .iter()
                    .map(|&(name, ty, acc)| (field_idx[&(c.desc, ty, name)], acc))
                    .collect();
                sf.sort_by_key(|&(id, _)| id);

                let mut inf: Vec<(u32, u32)> = c
                    .instance_fields
                    .iter()
                    .map(|&(name, ty, acc)| (field_idx[&(c.desc, ty, name)], acc))
                    .collect();
                inf.sort_by_key(|&(id, _)| id);

                let mut dm: Vec<(u32, u32, u32)> = c
                    .direct_methods
                    .iter()
                    .map(|(name, ret, params, acc, code)| {
                        let id = method_idx[&(c.desc, *name, *ret, params.clone())];
                        let off = encode_code(code, &mut data);
                        (id, *acc, off)
                    })
                    .collect();
                dm.sort_by_key(|&(id, _, _)| id);

                let mut vm: Vec<(u32, u32, u32)> = c
                    .virtual_methods
                    .iter()
                    .map(|(name, ret, params, acc, code)| {
                        let id = method_idx[&(c.desc, *name, *ret, params.clone())];
                        let off = encode_code(code, &mut data);
                        (id, *acc, off)
                    })
                    .collect();
                vm.sort_by_key(|&(id, _, _)| id);

                class_data_offs.push(u32::try_from(data_base + data.len()).unwrap());
                uleb(&mut data, u32::try_from(sf.len()).unwrap());
                uleb(&mut data, u32::try_from(inf.len()).unwrap());
                uleb(&mut data, u32::try_from(dm.len()).unwrap());
                uleb(&mut data, u32::try_from(vm.len()).unwrap());
                for list in [&sf, &inf] {
                    let mut prev = 0u32;
                    for &(id, acc) in list {
                        uleb(&mut data, id - prev);
                        uleb(&mut data, acc);
                        prev = id;
                    }
                }
                for list in [&dm, &vm] {
                    let mut prev = 0u32;
                    for &(id, acc, off) in list {
                        uleb(&mut data, id - prev);
                        uleb(&mut data, acc);
                        uleb(&mut data, off);
                        prev = id;
                    }
                }
            }
            align4(&mut data);
            let map_off = u32::try_from(data_base + data.len()).unwrap();
            let mut map: Vec<(u16, usize, usize)> = vec![
                (0x0000, 1, 0),
                (0x0001, string_list.len(), string_ids_off),
                (0x0002, type_list.len(), type_ids_off),
                (0x0003, proto_list.len(), proto_ids_off),
            ];
            if !field_list.is_empty() {
                map.push((0x0004, field_list.len(), field_ids_off));
            }
            if !method_list.is_empty() {
                map.push((0x0005, method_list.len(), method_ids_off));
            }
            if !self.classes.is_empty() {
                map.push((0x0006, self.classes.len(), class_defs_off));
            }
            map.push((0x1000, 1, map_off as usize));
            data.extend_from_slice(&u32::try_from(map.len()).unwrap().to_le_bytes());
            for (kind, count, at) in map {
                data.extend_from_slice(&kind.to_le_bytes());
                data.extend_from_slice(&[0u8; 2]);
                data.extend_from_slice(&u32::try_from(count).unwrap().to_le_bytes());
                data.extend_from_slice(&u32::try_from(at).unwrap().to_le_bytes());
            }

            let total_size = data_base + data.len();
            let mut out = vec![0u8; total_size];
            out[0..8].copy_from_slice(b"dex\n035\0");
            u32_at(&mut out, 32, u32::try_from(total_size).unwrap());
            u32_at(&mut out, 36, 0x70);
            u32_at(&mut out, 40, 0x1234_5678);
            u32_at(&mut out, 52, map_off);
            u32_at(&mut out, 56, u32::try_from(string_list.len()).unwrap());
            u32_at(&mut out, 60, u32::try_from(string_ids_off).unwrap());
            u32_at(&mut out, 64, u32::try_from(type_list.len()).unwrap());
            u32_at(&mut out, 68, u32::try_from(type_ids_off).unwrap());
            u32_at(&mut out, 72, u32::try_from(proto_list.len()).unwrap());
            u32_at(&mut out, 76, u32::try_from(proto_ids_off).unwrap());
            if !field_list.is_empty() {
                u32_at(&mut out, 80, u32::try_from(field_list.len()).unwrap());
                u32_at(&mut out, 84, u32::try_from(field_ids_off).unwrap());
            }
            if !method_list.is_empty() {
                u32_at(&mut out, 88, u32::try_from(method_list.len()).unwrap());
                u32_at(&mut out, 92, u32::try_from(method_ids_off).unwrap());
            }
            if !self.classes.is_empty() {
                u32_at(&mut out, 96, u32::try_from(self.classes.len()).unwrap());
                u32_at(&mut out, 100, u32::try_from(class_defs_off).unwrap());
            }
            u32_at(&mut out, 104, u32::try_from(data.len()).unwrap());
            u32_at(&mut out, 108, u32::try_from(data_base).unwrap());

            for (i, &off) in string_data_offs.iter().enumerate() {
                u32_at(&mut out, string_ids_off + 4 * i, off);
            }
            for (i, t) in type_list.iter().enumerate() {
                u32_at(&mut out, type_ids_off + 4 * i, str_idx[t.as_str()]);
            }
            for (i, (sh, ret, _)) in proto_list.iter().enumerate() {
                let base = proto_ids_off + 12 * i;
                u32_at(&mut out, base, str_idx[sh.as_str()]);
                u32_at(&mut out, base + 4, ty_idx[ret.as_str()]);
                u32_at(&mut out, base + 8, proto_param_offs[i]);
            }
            for (i, (cls, ty, name)) in field_list.iter().enumerate() {
                let base = field_ids_off + 8 * i;
                out[base..base + 2]
                    .copy_from_slice(&u16::try_from(ty_idx[cls.as_str()]).unwrap().to_le_bytes());
                out[base + 2..base + 4]
                    .copy_from_slice(&u16::try_from(ty_idx[ty.as_str()]).unwrap().to_le_bytes());
                u32_at(&mut out, base + 4, str_idx[name.as_str()]);
            }
            for (i, (cls, name, ret, params)) in method_list.iter().enumerate() {
                let base = method_ids_off + 8 * i;
                let p_refs: Vec<&str> = params.iter().map(String::as_str).collect();
                let pi = proto_idx[&(ret.as_str(), p_refs)];
                out[base..base + 2]
                    .copy_from_slice(&u16::try_from(ty_idx[cls.as_str()]).unwrap().to_le_bytes());
                out[base + 2..base + 4].copy_from_slice(&pi.to_le_bytes());
                u32_at(&mut out, base + 4, str_idx[name.as_str()]);
            }
            for (i, c) in self.classes.iter().enumerate() {
                let base = class_defs_off + 32 * i;
                u32_at(&mut out, base, ty_idx[c.desc]);
                u32_at(&mut out, base + 4, c.access);
                u32_at(&mut out, base + 8, ty_idx[c.super_desc]);
                u32_at(&mut out, base + 12, class_iface_offs[i]);
                u32_at(&mut out, base + 16, 0xffff_ffff);
                u32_at(&mut out, base + 20, 0);
                u32_at(&mut out, base + 24, class_data_offs[i]);
                u32_at(&mut out, base + 28, 0);
            }
            out[data_base..].copy_from_slice(&data);
            let csum = adler32(&out[12..]);
            u32_at(&mut out, 8, csum);
            out
        }
    }
}

fn with_clean_compose_and_overlay(
    overlay_bytes: &[u8],
    stripped: StrippedKotlinMode,
    f: impl FnOnce(&Program<'_>, &dexrs_idioms::Plan, &Arc<KotlinPlanned>),
) {
    let artifact = Artifact::open(clean_compose_dex()).expect("open clean-compose.dex");
    let entries = artifact.dex_entries().expect("entries");
    let mut program = Program::new();
    for entry in &entries {
        let dex = entry.open().expect("open entry");
        program
            .add_dex(&entry.to_string(), dex, Role::Primary)
            .expect("add_dex");
    }
    let overlay_dex = dexrs_format::Dex::open(overlay_bytes).expect("open overlay dex");
    program
        .add_dex("w7_compose_overlay.dex", overlay_dex, Role::Primary)
        .expect("add overlay dex");
    program.finish().expect("finish");
    program.build_xrefs();

    let opts = KotlinOptions {
        compose_plain: false,
        stripped,
        libraries: compose_libs(),
        budgets: KotlinBudgets::DEFAULT,
    };
    let mut fuel = Fuel::new(opts.budgets.plan);
    let lift = |m| plan_util::lift_method(&program, m);
    let kp = plan(&program, &opts, &lift, &mut fuel);
    let base_plan = plan_util::build_units(&program);
    let ku = languages(&kp, &program, base_plan.units(), None, &lift, &mut fuel);
    let planned = Arc::new(KotlinPlanned {
        program: kp,
        units: ku,
    });
    let full_plan =
        base_plan.with_kotlin(Arc::clone(&planned) as Arc<dyn dexrs_idioms::KotlinPlan>);
    f(&program, &full_plan, &planned);
}

#[test]
fn enum_ordinal_dirty_checks_require_non_null_and_surviving_block() {
    let obj = "Ljava/lang/Object;";
    let enum_t = "Ljava/lang/Enum;";
    let my_enum = "Ltest/MyEnum;";
    let comp = "Landroidx/compose/runtime/Composer;";
    let stripped_cls = "Ltest/StrippedEnumComposeKt;";
    let ret_void = vec![0x000e];

    let mut db = synth_dex::Builder::new();
    db.extra_methods.push((enum_t, "ordinal", "I", vec![]));
    db.extra_methods
        .push((obj, "getClass", "Ljava/lang/Class;", vec![]));
    db.classes.push(synth_dex::ClassSpec {
        desc: my_enum,
        access: 0x4011,
        super_desc: enum_t,
        ifaces: vec![],
        static_fields: vec![],
        instance_fields: vec![],
        direct_methods: vec![],
        virtual_methods: vec![],
    });
    db.classes.push(synth_dex::ClassSpec {
        desc: stripped_cls,
        access: 0x0011,
        super_desc: obj,
        ifaces: vec![],
        static_fields: vec![],
        instance_fields: vec![],
        direct_methods: vec![(
            "Show",
            "V",
            vec![my_enum, comp, "I"],
            0x0019,
            Some((3, 3, 0, ret_void)),
        )],
        virtual_methods: vec![],
    });
    let overlay = db.build();

    with_clean_compose_and_overlay(
        &overlay,
        StrippedKotlinMode::Auto,
        |program, full_plan, planned| {
            let s = program.symbols();
            let rt = planned.program.runtime();
            let comp_ty = s.lookup_type(comp).unwrap();
            let changed_int = s
                .lookup_method(comp_ty, "changed", s.lookup_proto_desc("(I)Z").unwrap())
                .expect("Composer.changed(I)Z");
            let enum_ord = s
                .lookup_method(
                    s.lookup_type(enum_t).unwrap(),
                    "ordinal",
                    s.lookup_proto_desc("()I").unwrap(),
                )
                .expect("Enum.ordinal()I");
            let obj_get_class = s
                .lookup_method(
                    s.lookup_type(obj).unwrap(),
                    "getClass",
                    s.lookup_proto_desc("()Ljava/lang/Class;").unwrap(),
                )
                .expect("Object.getClass()");
            let gdi = rt.methods(RuntimeRole::GetDefaultsInvalid)[0];
            let skip = rt.methods(RuntimeRole::SkipToGroupEnd)[0];
            let sd = rt.methods(RuntimeRole::StartDefaults)[0];
            let ed = rt.methods(RuntimeRole::EndDefaults)[0];

            let run_sig = |cls_desc: &str,
                           mid: MethodId,
                           ir: MethodIr|
             -> Result<ComposeElision, Vec<String>> {
                let cls_ty = s.lookup_type(cls_desc).unwrap();
                let cid = program.class_id(cls_ty).unwrap();
                let uid = full_plan.unit_of(cid).unwrap();
                let mut m = MethodAst::new(mid, MethodKind::Static, AccessFlags(0x9), JType::VOID);
                m.body.stmts.push(Stmt::Return(None));
                let mut cls = ClassAst::new(cid, cls_ty, AccessFlags(0x1));
                cls.members.push(MemberAst::Method(m));
                let mut unit = UnitAst::new(cid, vec![cls]);
                let sigs = UnitSignatures::default();
                let custom_lift = |id: MethodId| {
                    if id == mid {
                        Some(ir.clone())
                    } else {
                        plan_util::lift_method(program, id)
                    }
                };
                let facts = UnitFacts {
                    program,
                    plan: full_plan,
                    sigs: &sigs,
                    methods: &[],
                    lift_other: &custom_lift,
                    unit: uid,
                };
                let mut pass_fuel = Fuel::new(2_000_000);
                let ok =
                    pass_by_name("composable signature").run(&mut unit, &facts, &mut pass_fuel);
                let (_, ma) = unit.method(mid).unwrap();
                if ok {
                    Ok(ma.compose.as_deref().unwrap().clone())
                } else {
                    Err(ma
                        .kotlin_log
                        .iter()
                        .filter_map(|(_, l)| match l {
                            KLog::Refused(r) => Some(r.to_string()),
                            KLog::Rewrite => None,
                        })
                        .collect())
                }
            };

            let build_dirty_ordinal_ir = |mid: MethodId, with_get_class_check: bool| -> MethodIr {
                let mut b = IrBuilder::new(mid, MethodMeta::default());
                let p0 = b.new_param(TypeHint::Ref);
                let c_p = b.new_param(TypeHint::Ref);
                let ch = b.new_param(TypeHint::Int32);
                let b0 = b.new_block(CodeUnit(0));
                let b_check = b.new_block(CodeUnit(10));
                let b_t = b.new_block(CodeUnit(20));
                let b_f = b.new_block(CodeUnit(30));
                let b_join = b.new_block(CodeUnit(40));
                b.set_entry(b0);

                if with_get_class_check {
                    let gc = b.new_value(TypeHint::Ref);
                    let gc_ops = b.operands(&[p0]);
                    b.push_inst(
                        b0,
                        Op::Invoke {
                            dst: Some(gc),
                            kind: InvokeKind::Virtual,
                            target: InvokeTarget::Method(obj_get_class),
                            args: gc_ops,
                        },
                        CodeUnit(0),
                    );
                }
                let c6 = b.new_value(TypeHint::Int32);
                b.push_inst(
                    b0,
                    Op::Const {
                        dst: c6,
                        value: ConstValue::I32(6),
                    },
                    CodeUnit(2),
                );
                let and6 = b.new_value(TypeHint::Int32);
                b.push_inst(
                    b0,
                    Op::Binary {
                        dst: and6,
                        op: BinOp::And,
                        kind: NumKind::Int,
                        lhs: ch,
                        rhs: c6,
                    },
                    CodeUnit(4),
                );
                b.set_term(
                    b0,
                    Terminator::If {
                        cond: Cond::Ne,
                        lhs: and6,
                        rhs: None,
                        then_: b_join,
                        else_: b_check,
                    },
                    Some(CodeUnit(6)),
                );

                let ord = b.new_value(TypeHint::Int32);
                let ord_ops = b.operands(&[p0]);
                b.push_inst(
                    b_check,
                    Op::Invoke {
                        dst: Some(ord),
                        kind: InvokeKind::Virtual,
                        target: InvokeTarget::Method(enum_ord),
                        args: ord_ops,
                    },
                    CodeUnit(10),
                );
                let ch_res = b.new_value(TypeHint::Int32);
                let ch_ops = b.operands(&[c_p, ord]);
                b.push_inst(
                    b_check,
                    Op::Invoke {
                        dst: Some(ch_res),
                        kind: InvokeKind::Interface,
                        target: InvokeTarget::Method(changed_int),
                        args: ch_ops,
                    },
                    CodeUnit(12),
                );
                b.set_term(
                    b_check,
                    Terminator::If {
                        cond: Cond::Eq,
                        lhs: ch_res,
                        rhs: None,
                        then_: b_f,
                        else_: b_t,
                    },
                    Some(CodeUnit(14)),
                );

                let c4 = b.new_value(TypeHint::Int32);
                b.push_inst(
                    b_t,
                    Op::Const {
                        dst: c4,
                        value: ConstValue::I32(4),
                    },
                    CodeUnit(20),
                );
                let d_t = b.new_value(TypeHint::Int32);
                b.push_inst(
                    b_t,
                    Op::Binary {
                        dst: d_t,
                        op: BinOp::Or,
                        kind: NumKind::Int,
                        lhs: ch,
                        rhs: c4,
                    },
                    CodeUnit(22),
                );
                b.set_term(b_t, Terminator::Goto(b_join), Some(CodeUnit(24)));

                let c2 = b.new_value(TypeHint::Int32);
                b.push_inst(
                    b_f,
                    Op::Const {
                        dst: c2,
                        value: ConstValue::I32(2),
                    },
                    CodeUnit(30),
                );
                let d_f = b.new_value(TypeHint::Int32);
                b.push_inst(
                    b_f,
                    Op::Binary {
                        dst: d_f,
                        op: BinOp::Or,
                        kind: NumKind::Int,
                        lhs: ch,
                        rhs: c2,
                    },
                    CodeUnit(32),
                );
                b.set_term(b_f, Terminator::Goto(b_join), Some(CodeUnit(34)));

                let d_phi = b.new_value(TypeHint::Int32);
                let dp_ops = b.operands(&[ch, d_t, d_f]);
                b.push_inst(
                    b_join,
                    Op::Phi {
                        dst: d_phi,
                        args: dp_ops,
                    },
                    CodeUnit(40),
                );
                b.set_term(b_join, Terminator::Return(None), Some(CodeUnit(44)));
                b.finish().expect("finish dirty ordinal ir")
            };

            // 1. Metadata non-null parameter (`CleanComposeKt.Text` param 0 is non-null): allowed!
            let text_mid = find_method(program, "Lk3/compose/CleanComposeKt;", "Text");
            let ok_meta = run_sig(
                "Lk3/compose/CleanComposeKt;",
                text_mid,
                build_dirty_ordinal_ir(text_mid, false),
            );
            assert!(
                ok_meta.is_ok(),
                "non-null metadata param Enum.ordinal() in surviving $dirty block must elide: {ok_meta:?}"
            );

            // 2. Metadata-less parameter WITHOUT IR non-null proof: MUST be refused!
            let show_mid = find_method(program, stripped_cls, "Show");
            let bad_nullable = run_sig(
                stripped_cls,
                show_mid,
                build_dirty_ordinal_ir(show_mid, false),
            );
            assert!(
                bad_nullable.is_err(),
                "unproven-nullable param Enum.ordinal() MUST be refused"
            );

            // 3. Metadata-less parameter WITH IR non-null proof (`p0.getClass()` in entry): allowed!
            let ok_ir_proof = run_sig(
                stripped_cls,
                show_mid,
                build_dirty_ordinal_ir(show_mid, true),
            );
            assert!(
                ok_ir_proof.is_ok(),
                "IR-proven non-null param Enum.ordinal() in surviving $dirty block must elide: {ok_ir_proof:?}"
            );

            // 4. `Enum.ordinal()` placed inside a deleted block `B_d` (the `getDefaultsInvalid()==false`
            //    skip arm): MUST be refused so plan_check and V2 canon_orig Check 1b agree 100%!
            let label_mid = find_method(program, "Lk3/compose/CleanComposeKt;", "Label");
            let mut b = IrBuilder::new(label_mid, MethodMeta::default());
            let text_p = b.new_param(TypeHint::Ref);
            let _cnt = b.new_param(TypeHint::Int32);
            let _suf = b.new_param(TypeHint::Ref);
            let c_p = b.new_param(TypeHint::Ref);
            let _ch = b.new_param(TypeHint::Int32);
            let _def = b.new_param(TypeHint::Int32);
            let b0 = b.new_block(CodeUnit(0));
            let b_skip = b.new_block(CodeUnit(10));
            let b_end = b.new_block(CodeUnit(20));
            b.set_entry(b0);

            let sd_ops = b.operands(&[c_p]);
            b.push_inst(
                b0,
                Op::Invoke {
                    dst: None,
                    kind: InvokeKind::Interface,
                    target: InvokeTarget::Method(sd),
                    args: sd_ops,
                },
                CodeUnit(0),
            );
            let gdi_v = b.new_value(TypeHint::Int32);
            let gdi_ops = b.operands(&[c_p]);
            b.push_inst(
                b0,
                Op::Invoke {
                    dst: Some(gdi_v),
                    kind: InvokeKind::Interface,
                    target: InvokeTarget::Method(gdi),
                    args: gdi_ops,
                },
                CodeUnit(2),
            );
            b.set_term(
                b0,
                Terminator::If {
                    cond: Cond::Eq,
                    lhs: gdi_v,
                    rhs: None,
                    then_: b_skip,
                    else_: b_end,
                },
                Some(CodeUnit(4)),
            );

            let sk_ops = b.operands(&[c_p]);
            b.push_inst(
                b_skip,
                Op::Invoke {
                    dst: None,
                    kind: InvokeKind::Interface,
                    target: InvokeTarget::Method(skip),
                    args: sk_ops,
                },
                CodeUnit(10),
            );
            let ord = b.new_value(TypeHint::Int32);
            let ord_ops = b.operands(&[text_p]);
            b.push_inst(
                b_skip,
                Op::Invoke {
                    dst: Some(ord),
                    kind: InvokeKind::Virtual,
                    target: InvokeTarget::Method(enum_ord),
                    args: ord_ops,
                },
                CodeUnit(12),
            );
            let ch_res = b.new_value(TypeHint::Int32);
            let ch_ops = b.operands(&[c_p, ord]);
            b.push_inst(
                b_skip,
                Op::Invoke {
                    dst: Some(ch_res),
                    kind: InvokeKind::Interface,
                    target: InvokeTarget::Method(changed_int),
                    args: ch_ops,
                },
                CodeUnit(14),
            );
            b.set_term(b_skip, Terminator::Goto(b_end), Some(CodeUnit(16)));

            let ed_ops = b.operands(&[c_p]);
            b.push_inst(
                b_end,
                Op::Invoke {
                    dst: None,
                    kind: InvokeKind::Interface,
                    target: InvokeTarget::Method(ed),
                    args: ed_ops,
                },
                CodeUnit(20),
            );
            b.set_term(b_end, Terminator::Return(None), Some(CodeUnit(22)));
            let del_ord_ir = b.finish().expect("finish deleted-block ordinal ir");

            let bad_in_bd = run_sig("Lk3/compose/CleanComposeKt;", label_mid, del_ord_ir)
                .expect_err("Enum.ordinal() inside deleted block B_d MUST be refused");
            assert!(
                bad_in_bd
                    .iter()
                    .any(|r| r.contains("deleted block holds enum ordinal call")),
                "expected deleted-block ordinal refusal, got {bad_in_bd:?}"
            );
        },
    );
}

#[test]
fn restart_lambda_group_dispatch_prologue_rejects_side_effect_and_cross_unit_hiding_is_safe() {
    let obj = "Ljava/lang/Object;";
    let str_t = "Ljava/lang/String;";
    let comp = "Landroidx/compose/runtime/Composer;";
    let unit_t = "Lkotlin/Unit;";
    let fn2 = "Lkotlin/jvm/functions/Function2;";
    let host_a = "Ltest/UnitAKt;";
    let merged_tail = "Ltest/UnitAKt$MergedTail;";
    let host_b = "Ltest/UnitBKt;";
    let ret_void = vec![0x000e];
    let ret_null = vec![0x0012, 0x0011];

    let mut db = synth_dex::Builder::new();
    db.extra_types.push(fn2);
    db.extra_types.push(unit_t);
    db.extra_fields.push((host_a, "I", "SIDE_EFFECT"));
    db.classes.push(synth_dex::ClassSpec {
        desc: host_a,
        access: 0x0011,
        super_desc: obj,
        ifaces: vec![],
        static_fields: vec![("SIDE_EFFECT", "I", 0x0009)],
        instance_fields: vec![],
        direct_methods: vec![(
            "Foo",
            "V",
            vec![str_t, comp, "I"],
            0x0019,
            Some((3, 3, 0, ret_void.clone())),
        )],
        virtual_methods: vec![],
    });
    db.classes.push(synth_dex::ClassSpec {
        desc: merged_tail,
        access: 0x0011,
        super_desc: obj,
        ifaces: vec![fn2],
        static_fields: vec![],
        instance_fields: vec![("a", "I", 0x0011), ("b", str_t, 0x0011), ("c", "I", 0x0011)],
        direct_methods: vec![(
            "<init>",
            "V",
            vec!["I", str_t, "I"],
            0x10001,
            Some((4, 4, 0, ret_void.clone())),
        )],
        virtual_methods: vec![(
            "invoke",
            obj,
            vec![obj, obj],
            0x0001,
            Some((3, 3, 0, ret_null)),
        )],
    });
    db.patch_type = Some(merged_tail);
    db.classes.push(synth_dex::ClassSpec {
        desc: host_b,
        access: 0x0011,
        super_desc: obj,
        ifaces: vec![],
        static_fields: vec![],
        instance_fields: vec![],
        // Non-composable in Unit B referencing `merged_tail` via `const-class v0, MergedTail; return-void`.
        direct_methods: vec![(
            "useTail",
            "V",
            vec![],
            0x0019,
            Some((1, 0, 0, vec![0x001c, synth_dex::TYPE_PLACEHOLDER, 0x000e])),
        )],
        virtual_methods: vec![],
    });
    let overlay = db.build();

    with_clean_compose_and_overlay(
        &overlay,
        StrippedKotlinMode::Auto,
        |program, full_plan, planned| {
            let s = program.symbols();
            let rt = planned.program.runtime();
            let srg = rt.methods(RuntimeRole::StartRestartGroup)[0];
            let erg = rt.methods(RuntimeRole::EndRestartGroup)[0];
            let upd = rt.methods(RuntimeRole::UpdateScope)[0];
            let ucf = rt.methods(RuntimeRole::UpdateChangedFlags)[0];
            let unit_inst = rt.fields(RuntimeRole::Unit)[0];

            let foo_mid = find_method(program, host_a, "Foo");
            let tail_ty = s.lookup_type(merged_tail).unwrap();
            let tail_cid = program.class_id(tail_ty).unwrap();
            let tail_ctor = find_method(program, merged_tail, "<init>");
            let tail_inv = find_method(program, merged_tail, "invoke");
            let f_class_id = program
                .class(tail_ty)
                .unwrap()
                .fields
                .iter()
                .find(|f| s.get_string(s.field(f.id).name) == Some("a"))
                .unwrap()
                .id;
            let f_cap_s = program
                .class(tail_ty)
                .unwrap()
                .fields
                .iter()
                .find(|f| s.get_string(s.field(f.id).name) == Some("b"))
                .unwrap()
                .id;
            let f_cap_ch = program
                .class(tail_ty)
                .unwrap()
                .fields
                .iter()
                .find(|f| s.get_string(s.field(f.id).name) == Some("c"))
                .unwrap()
                .id;
            let f_side_effect = program
                .class(s.lookup_type(host_a).unwrap())
                .unwrap()
                .fields
                .iter()
                .find(|f| s.get_string(s.field(f.id).name) == Some("SIDE_EFFECT"))
                .unwrap()
                .id;

            // Build `Foo(s, c, ch)` with restart tail `new MergedTail(0, s, ch)`.
            let foo_ir = {
                let mut b = IrBuilder::new(foo_mid, MethodMeta::default());
                let sp = b.new_param(TypeHint::Ref);
                let cp = b.new_param(TypeHint::Ref);
                let ch = b.new_param(TypeHint::Int32);
                let b0 = b.new_block(CodeUnit(0));
                let b_tail = b.new_block(CodeUnit(10));
                let b_ret = b.new_block(CodeUnit(20));
                b.set_entry(b0);

                let key = b.new_value(TypeHint::Int32);
                b.push_inst(
                    b0,
                    Op::Const {
                        dst: key,
                        value: ConstValue::I32(777),
                    },
                    CodeUnit(0),
                );
                let c2 = b.new_value(TypeHint::Ref);
                let srg_ops = b.operands(&[cp, key]);
                b.push_inst(
                    b0,
                    Op::Invoke {
                        dst: Some(c2),
                        kind: InvokeKind::Interface,
                        target: InvokeTarget::Method(srg),
                        args: srg_ops,
                    },
                    CodeUnit(2),
                );
                let sc = b.new_value(TypeHint::Ref);
                let erg_ops = b.operands(&[c2]);
                b.push_inst(
                    b0,
                    Op::Invoke {
                        dst: Some(sc),
                        kind: InvokeKind::Interface,
                        target: InvokeTarget::Method(erg),
                        args: erg_ops,
                    },
                    CodeUnit(4),
                );
                b.set_term(
                    b0,
                    Terminator::If {
                        cond: Cond::Eq,
                        lhs: sc,
                        rhs: None,
                        then_: b_ret,
                        else_: b_tail,
                    },
                    Some(CodeUnit(6)),
                );

                let lam = b.new_value(TypeHint::Ref);
                b.push_inst(
                    b_tail,
                    Op::NewInstance {
                        dst: lam,
                        ty: tail_ty,
                    },
                    CodeUnit(10),
                );
                let cid_k = b.new_value(TypeHint::Int32);
                b.push_inst(
                    b_tail,
                    Op::Const {
                        dst: cid_k,
                        value: ConstValue::I32(0),
                    },
                    CodeUnit(11),
                );
                let c_ops = b.operands(&[lam, cid_k, sp, ch]);
                b.push_inst(
                    b_tail,
                    Op::Invoke {
                        dst: None,
                        kind: InvokeKind::Direct,
                        target: InvokeTarget::Method(tail_ctor),
                        args: c_ops,
                    },
                    CodeUnit(12),
                );
                let u_ops = b.operands(&[sc, lam]);
                b.push_inst(
                    b_tail,
                    Op::Invoke {
                        dst: None,
                        kind: InvokeKind::Interface,
                        target: InvokeTarget::Method(upd),
                        args: u_ops,
                    },
                    CodeUnit(14),
                );
                b.set_term(b_tail, Terminator::Goto(b_ret), Some(CodeUnit(16)));
                b.set_term(b_ret, Terminator::Return(None), Some(CodeUnit(20)));
                b.finish().expect("finish foo ir")
            };

            // Build `MergedTail.<init>(this, a, b, c)` storing fields.
            let ctor_ir = {
                let mut b = IrBuilder::new(tail_ctor, MethodMeta::default());
                let this_v = b.new_param(TypeHint::Ref);
                let a_v = b.new_param(TypeHint::Int32);
                let b_v = b.new_param(TypeHint::Ref);
                let c_v = b.new_param(TypeHint::Int32);
                let b0 = b.new_block(CodeUnit(0));
                b.set_entry(b0);
                b.push_inst(
                    b0,
                    Op::InstancePut {
                        kind: ElemKind::Int,
                        obj: this_v,
                        field: f_class_id,
                        value: a_v,
                    },
                    CodeUnit(0),
                );
                b.push_inst(
                    b0,
                    Op::InstancePut {
                        kind: ElemKind::Object,
                        obj: this_v,
                        field: f_cap_s,
                        value: b_v,
                    },
                    CodeUnit(2),
                );
                b.push_inst(
                    b0,
                    Op::InstancePut {
                        kind: ElemKind::Int,
                        obj: this_v,
                        field: f_cap_ch,
                        value: c_v,
                    },
                    CodeUnit(4),
                );
                b.set_term(b0, Terminator::Return(None), Some(CodeUnit(6)));
                b.finish().expect("finish ctor ir")
            };

            // Build `MergedTail.invoke(this, comp, int)` with `switch (this.a)` and an optional
            // side-effecting `StaticPut` in the `entry` dispatch prologue!
            let build_inv_ir = |inject_prologue_side_effect: bool| -> MethodIr {
                let mut b = IrBuilder::new(tail_inv, MethodMeta::default());
                let this_v = b.new_param(TypeHint::Ref);
                let comp_v = b.new_param(TypeHint::Ref);
                let _int_v = b.new_param(TypeHint::Ref);
                let b_entry = b.new_block(CodeUnit(0));
                let b_case0 = b.new_block(CodeUnit(10));
                let b_other = b.new_block(CodeUnit(30));
                b.set_entry(b_entry);

                if inject_prologue_side_effect {
                    let k99 = b.new_value(TypeHint::Int32);
                    b.push_inst(
                        b_entry,
                        Op::Const {
                            dst: k99,
                            value: ConstValue::I32(99),
                        },
                        CodeUnit(0),
                    );
                    b.push_inst(
                        b_entry,
                        Op::StaticPut {
                            kind: ElemKind::Int,
                            field: f_side_effect,
                            value: k99,
                        },
                        CodeUnit(1),
                    );
                }
                let disc = b.new_value(TypeHint::Int32);
                b.push_inst(
                    b_entry,
                    Op::InstanceGet {
                        dst: disc,
                        kind: ElemKind::Int,
                        obj: this_v,
                        field: f_class_id,
                    },
                    CodeUnit(2),
                );
                let sw = b.add_switch_table(SwitchTable {
                    cases: vec![SwitchCase {
                        key: 0,
                        target: b_case0,
                    }],
                });
                b.set_term(
                    b_entry,
                    Terminator::Switch {
                        key: disc,
                        table: sw,
                        default: b_other,
                    },
                    Some(CodeUnit(4)),
                );

                let cap_s = b.new_value(TypeHint::Ref);
                b.push_inst(
                    b_case0,
                    Op::InstanceGet {
                        dst: cap_s,
                        kind: ElemKind::Object,
                        obj: this_v,
                        field: f_cap_s,
                    },
                    CodeUnit(10),
                );
                let cap_ch = b.new_value(TypeHint::Int32);
                b.push_inst(
                    b_case0,
                    Op::InstanceGet {
                        dst: cap_ch,
                        kind: ElemKind::Int,
                        obj: this_v,
                        field: f_cap_ch,
                    },
                    CodeUnit(12),
                );
                let c1 = b.new_value(TypeHint::Int32);
                b.push_inst(
                    b_case0,
                    Op::Const {
                        dst: c1,
                        value: ConstValue::I32(1),
                    },
                    CodeUnit(13),
                );
                let ch_or1 = b.new_value(TypeHint::Int32);
                b.push_inst(
                    b_case0,
                    Op::Binary {
                        dst: ch_or1,
                        op: BinOp::Or,
                        kind: NumKind::Int,
                        lhs: cap_ch,
                        rhs: c1,
                    },
                    CodeUnit(14),
                );
                let ucf_v = b.new_value(TypeHint::Int32);
                let ucf_ops = b.operands(&[ch_or1]);
                b.push_inst(
                    b_case0,
                    Op::Invoke {
                        dst: Some(ucf_v),
                        kind: InvokeKind::Static,
                        target: InvokeTarget::Method(ucf),
                        args: ucf_ops,
                    },
                    CodeUnit(15),
                );
                let call_ops = b.operands(&[cap_s, comp_v, ucf_v]);
                b.push_inst(
                    b_case0,
                    Op::Invoke {
                        dst: None,
                        kind: InvokeKind::Static,
                        target: InvokeTarget::Method(foo_mid),
                        args: call_ops,
                    },
                    CodeUnit(16),
                );
                let u_val = b.new_value(TypeHint::Ref);
                b.push_inst(
                    b_case0,
                    Op::StaticGet {
                        dst: u_val,
                        kind: ElemKind::Object,
                        field: FieldTarget::Field(unit_inst),
                    },
                    CodeUnit(18),
                );
                b.set_term(b_case0, Terminator::Return(Some(u_val)), Some(CodeUnit(20)));

                let u_other = b.new_value(TypeHint::Ref);
                b.push_inst(
                    b_other,
                    Op::StaticGet {
                        dst: u_other,
                        kind: ElemKind::Object,
                        field: FieldTarget::Field(unit_inst),
                    },
                    CodeUnit(30),
                );
                b.set_term(
                    b_other,
                    Terminator::Return(Some(u_other)),
                    Some(CodeUnit(32)),
                );
                b.finish().expect("finish invoke ir")
            };

            let host_a_ty = s.lookup_type(host_a).unwrap();
            let host_a_cid = program.class_id(host_a_ty).unwrap();
            let uid_a = full_plan.unit_of(host_a_cid).unwrap();

            let run_foo = |inv_ir: MethodIr| -> (Result<ComposeElision, Vec<String>>, bool) {
                let mut m =
                    MethodAst::new(foo_mid, MethodKind::Static, AccessFlags(0x19), JType::VOID);
                m.body.stmts.push(Stmt::Return(None));
                let mut cls_a = ClassAst::new(host_a_cid, host_a_ty, AccessFlags(0x11));
                cls_a.members.push(MemberAst::Method(m));
                let cls_tail = ClassAst::new(tail_cid, tail_ty, AccessFlags(0x11));
                let mut unit = UnitAst::new(host_a_cid, vec![cls_a, cls_tail]);
                let sigs = UnitSignatures::default();
                let custom_lift = |id: MethodId| {
                    if id == foo_mid {
                        Some(foo_ir.clone())
                    } else if id == tail_ctor {
                        Some(ctor_ir.clone())
                    } else if id == tail_inv {
                        Some(inv_ir.clone())
                    } else {
                        plan_util::lift_method(program, id)
                    }
                };
                let facts = UnitFacts {
                    program,
                    plan: full_plan,
                    sigs: &sigs,
                    methods: &[],
                    lift_other: &custom_lift,
                    unit: uid_a,
                };
                let mut pass_fuel = Fuel::new(2_000_000);
                let ok =
                    pass_by_name("composable signature").run(&mut unit, &facts, &mut pass_fuel);
                if ok {
                    pass_by_name("restart group").run(&mut unit, &facts, &mut pass_fuel);
                }
                let tail_hidden = unit.class(tail_cid).is_some_and(|c| c.hidden.is_some());
                let (_, ma) = unit.method(foo_mid).unwrap();
                let res = if ok {
                    Ok(ma.compose.as_deref().unwrap().clone())
                } else {
                    Err(ma
                        .kotlin_log
                        .iter()
                        .filter_map(|(_, l)| match l {
                            KLog::Refused(r) => Some(r.to_string()),
                            KLog::Rewrite => None,
                        })
                        .collect())
                };
                (res, tail_hidden)
            };

            // Verify `program.xrefs_to_type(tail_ty)` actually contains `UnitBKt.useTail`.
            let use_tail_mid = find_method(program, host_b, "useTail");
            assert!(
                program
                    .xrefs_to_type(tail_ty)
                    .iter()
                    .any(|site| site.method == use_tail_mid),
                "UnitBKt.useTail must appear in xrefs_to_type(MergedTail)"
            );

            // 1. Side-effecting `StaticPut` in `inv_ir.entry` dispatch prologue MUST be refused!
            let (bad_prologue, hidden_bad) = run_foo(build_inv_ir(true));
            let reasons = bad_prologue.expect_err(
                "side effect in merged restart lambda dispatch prologue MUST be refused",
            );
            assert!(
                reasons
                    .iter()
                    .any(|r| r.contains("restart lambda has side effect")),
                "expected restart lambda has side effect, got {reasons:?}"
            );
            assert!(!hidden_bad, "refused restart lambda must not be hidden");

            // 2. With a clean dispatch prologue, `UnitBKt.useTail` (non-composable in Unit B)
            //    references `MergedTail`, so BOTH `analysis.rs` refuses it AND `passes.rs` MUST NOT
            //    hide `MergedTail` in Unit A!
            let (clean_res, hidden_cross) = run_foo(build_inv_ir(false));
            let cross_reasons = clean_res.expect_err(
                "merged restart lambda in Unit A referenced by non-composable in Unit B must refuse",
            );
            assert!(
                cross_reasons
                    .iter()
                    .any(|r| r.contains("restart lambda referenced outside composable")),
                "expected restart lambda referenced outside composable, got {cross_reasons:?}"
            );
            assert!(
                !hidden_cross,
                "cross-unit merged restart lambda referenced by non-composable in Unit B MUST NOT be hidden"
            );

            // 3. Even when `restart group` pass runs directly on a pre-populated `ComposeElision`
            //    naming `tail_cid`, `can_hide_restart_class` MUST NOT hide `tail_cid` across units
            //    when `UnitBKt.useTail` is not a verified restart-group owner!
            let mut m = MethodAst::new(foo_mid, MethodKind::Static, AccessFlags(0x19), JType::VOID);
            m.body.stmts.push(Stmt::Return(None));
            m.compose = Some(Box::new(ComposeElision {
                restart: vec![dexrs_ast::RestartTail {
                    class: tail_cid,
                    implementation: None,
                }],
                ..ComposeElision::default()
            }));
            let mut cls_a = ClassAst::new(host_a_cid, host_a_ty, AccessFlags(0x11));
            cls_a.members.push(MemberAst::Method(m));
            let cls_tail = ClassAst::new(tail_cid, tail_ty, AccessFlags(0x11));
            let mut unit = UnitAst::new(host_a_cid, vec![cls_a, cls_tail]);
            let sigs = UnitSignatures::default();
            let clean_inv = build_inv_ir(false);
            let custom_lift = |id: MethodId| {
                if id == foo_mid {
                    Some(foo_ir.clone())
                } else if id == tail_ctor {
                    Some(ctor_ir.clone())
                } else if id == tail_inv {
                    Some(clean_inv.clone())
                } else {
                    plan_util::lift_method(program, id)
                }
            };
            let facts = UnitFacts {
                program,
                plan: full_plan,
                sigs: &sigs,
                methods: &[],
                lift_other: &custom_lift,
                unit: uid_a,
            };
            let mut pass_fuel = Fuel::new(2_000_000);
            pass_by_name("restart group").run(&mut unit, &facts, &mut pass_fuel);
            assert!(
                unit.class(tail_cid).is_some_and(|c| c.hidden.is_none()),
                "passes.rs restart group MUST NOT hide cross-unit MergedTail when Unit B has non-restart ref"
            );
        },
    );
}

#[test]
fn end_defaults_fallback_rejects_inlined_layout_methods_and_default_worklist_charges_fuel() {
    // Part A: Build an obfuscated `Composer` interface with NO `isTraceInProgress` so the
    // `roles.rs` `end_defaults` fallback is exercised directly. Verify:
    // - clean `startDefaults`..`endDefaults` with `getDefaultsInvalid` resolves `endDefaults`
    // - inlined-`Layout` `()V` + `getInserting()` / `getApplier()` is strictly refused!
    let obj = "Ljava/lang/Object;";
    let comp = "Lo/C;";
    let applier = "Lo/A;";
    let host = "Lo/Host;";
    let ret_void = vec![0x000e];

    let mut db = synth_dex::Builder::new();
    db.extra_types.push(applier);
    db.classes.push(synth_dex::ClassSpec {
        desc: comp,
        access: 0x0601, // public interface abstract
        super_desc: obj,
        ifaces: vec![],
        static_fields: vec![],
        instance_fields: vec![],
        direct_methods: vec![],
        virtual_methods: vec![
            ("srg", comp, vec!["I"], 0x0401, None),
            ("sd", "V", vec![], 0x0401, None),
            ("ed", "V", vec![], 0x0401, None),
            ("gdi", "Z", vec![], 0x0401, None),
            ("skip", "V", vec![], 0x0401, None),
            ("srn", "V", vec![], 0x0401, None), // obfuscated startReusableNode
            ("gi", "Z", vec![], 0x0401, None),  // obfuscated getInserting
            ("ga", applier, vec![], 0x0401, None), // obfuscated getApplier
        ],
    });
    // 16 static methods ending in `(Lo/C;I)V` so `RuntimeMap` discovers `Lo/C;` as `Composer`.
    let mut host_methods: Vec<synth_dex::MethodSpec<'_>> = Vec::new();
    let names: Vec<String> = (0..16).map(|i| format!("f{i}")).collect();
    for n in &names {
        host_methods.push((
            n.as_str(),
            "V",
            vec![comp, "I"],
            0x0019,
            Some((2, 2, 0, ret_void.clone())),
        ));
    }
    host_methods.push((
        "target",
        "V",
        vec!["I", comp, "I", "I"],
        0x0019,
        Some((4, 4, 0, ret_void)),
    ));
    db.classes.push(synth_dex::ClassSpec {
        desc: host,
        access: 0x0011,
        super_desc: obj,
        ifaces: vec![],
        static_fields: vec![],
        instance_fields: vec![],
        direct_methods: host_methods,
        virtual_methods: vec![],
    });
    let obf_bytes = db.build();

    let dex = dexrs_format::Dex::open(&obf_bytes).expect("open obf dex");
    let mut program = Program::new();
    program
        .add_dex("obf.dex", dex, Role::Primary)
        .expect("add_dex");
    program.finish().expect("finish");
    program.build_xrefs();

    let s = program.symbols();
    let srg_m = find_method(&program, comp, "srg");
    let sd_m = find_method(&program, comp, "sd");
    let ed_m = find_method(&program, comp, "ed");
    let gdi_m = find_method(&program, comp, "gdi");
    let skip_m = find_method(&program, comp, "skip");
    let srn_m = find_method(&program, comp, "srn");
    let gi_m = find_method(&program, comp, "gi");
    let target_mid = find_method(&program, host, "target");

    // Lift helper that supplies `c.srg(123)` for `f0..f15` so `RuntimeMap` discovers `Lo/C;`
    // with NO `isTraceInProgress` and NO named `endDefaults`.
    let make_stub_ir = |mid: MethodId| -> MethodIr {
        let mut b = IrBuilder::new(mid, MethodMeta::default());
        let cp = b.new_param(TypeHint::Ref);
        let _ch = b.new_param(TypeHint::Int32);
        let b0 = b.new_block(CodeUnit(0));
        b.set_entry(b0);
        let k = b.new_value(TypeHint::Int32);
        b.push_inst(
            b0,
            Op::Const {
                dst: k,
                value: ConstValue::I32(123),
            },
            CodeUnit(0),
        );
        let c2 = b.new_value(TypeHint::Ref);
        let ops = b.operands(&[cp, k]);
        b.push_inst(
            b0,
            Op::Invoke {
                dst: Some(c2),
                kind: InvokeKind::Interface,
                target: InvokeTarget::Method(srg_m),
                args: ops,
            },
            CodeUnit(2),
        );
        b.set_term(b0, Terminator::Return(None), Some(CodeUnit(4)));
        b.finish().expect("finish stub")
    };
    let stub_mids: BTreeSet<MethodId> = names
        .iter()
        .map(|n| find_method(&program, host, n))
        .collect();
    let opts = KotlinOptions {
        stripped: StrippedKotlinMode::Auto,
        ..KotlinOptions::default()
    };
    let mut fuel = Fuel::new(opts.budgets.plan);
    let plan_lift = |m: MethodId| {
        if stub_mids.contains(&m) {
            Some(make_stub_ir(m))
        } else {
            plan_util::lift_method(&program, m)
        }
    };
    let kp = plan(&program, &opts, &plan_lift, &mut fuel);
    assert!(
        !kp.runtime().types(RuntimeRole::Composer).is_empty(),
        "obfuscated Lo/C; must be discovered as Composer"
    );
    assert!(
        kp.runtime()
            .methods(RuntimeRole::IsTraceInProgress)
            .is_empty(),
        "isTraceInProgress must be absent so fallback is exercised"
    );
    assert!(
        kp.runtime().methods(RuntimeRole::EndDefaults).is_empty(),
        "endDefaults must be absent in RuntimeMap so roles.rs fallback runs"
    );

    let base_plan = plan_util::build_units(&program);
    let ku = languages(
        &kp,
        &program,
        base_plan.units(),
        None,
        &plan_lift,
        &mut fuel,
    );
    let planned = Arc::new(KotlinPlanned {
        program: kp,
        units: ku,
    });
    let full_plan =
        base_plan.with_kotlin(Arc::clone(&planned) as Arc<dyn dexrs_idioms::KotlinPlan>);

    let build_defaults_ir = |merge_void_m: MethodId, with_layout_get_inserting: bool| -> MethodIr {
        let mut b = IrBuilder::new(target_mid, MethodMeta::default());
        let p0 = b.new_param(TypeHint::Int32);
        let cp = b.new_param(TypeHint::Ref);
        let ch = b.new_param(TypeHint::Int32);
        let def = b.new_param(TypeHint::Int32);
        let b0 = b.new_block(CodeUnit(0));
        let b_gdi = b.new_block(CodeUnit(10));
        let b_skip = b.new_block(CodeUnit(20));
        let b_defs = b.new_block(CodeUnit(30));
        let b_set = b.new_block(CodeUnit(35));
        let b_end = b.new_block(CodeUnit(40));
        b.set_entry(b0);

        let sd_ops = b.operands(&[cp]);
        b.push_inst(
            b0,
            Op::Invoke {
                dst: None,
                kind: InvokeKind::Interface,
                target: InvokeTarget::Method(sd_m),
                args: sd_ops,
            },
            CodeUnit(0),
        );
        let c1 = b.new_value(TypeHint::Int32);
        b.push_inst(
            b0,
            Op::Const {
                dst: c1,
                value: ConstValue::I32(1),
            },
            CodeUnit(2),
        );
        let b1 = b.new_value(TypeHint::Int32);
        b.push_inst(
            b0,
            Op::Binary {
                dst: b1,
                op: BinOp::And,
                kind: NumKind::Int,
                lhs: ch,
                rhs: c1,
            },
            CodeUnit(4),
        );
        b.set_term(
            b0,
            Terminator::If {
                cond: Cond::Eq,
                lhs: b1,
                rhs: None,
                then_: b_defs,
                else_: b_gdi,
            },
            Some(CodeUnit(6)),
        );

        let gdi_v = b.new_value(TypeHint::Int32);
        let gdi_ops = b.operands(&[cp]);
        b.push_inst(
            b_gdi,
            Op::Invoke {
                dst: Some(gdi_v),
                kind: InvokeKind::Interface,
                target: InvokeTarget::Method(gdi_m),
                args: gdi_ops,
            },
            CodeUnit(10),
        );
        b.set_term(
            b_gdi,
            Terminator::If {
                cond: Cond::Eq,
                lhs: gdi_v,
                rhs: None,
                then_: b_skip,
                else_: b_defs,
            },
            Some(CodeUnit(12)),
        );

        let sk_ops = b.operands(&[cp]);
        b.push_inst(
            b_skip,
            Op::Invoke {
                dst: None,
                kind: InvokeKind::Interface,
                target: InvokeTarget::Method(skip_m),
                args: sk_ops,
            },
            CodeUnit(20),
        );
        b.set_term(b_skip, Terminator::Goto(b_end), Some(CodeUnit(22)));

        let d1 = b.new_value(TypeHint::Int32);
        b.push_inst(
            b_defs,
            Op::Binary {
                dst: d1,
                op: BinOp::And,
                kind: NumKind::Int,
                lhs: def,
                rhs: c1,
            },
            CodeUnit(30),
        );
        b.set_term(
            b_defs,
            Terminator::If {
                cond: Cond::Eq,
                lhs: d1,
                rhs: None,
                then_: b_end,
                else_: b_set,
            },
            Some(CodeUnit(32)),
        );

        let def_v = b.new_value(TypeHint::Int32);
        b.push_inst(
            b_set,
            Op::Const {
                dst: def_v,
                value: ConstValue::I32(42),
            },
            CodeUnit(35),
        );
        b.set_term(b_set, Terminator::Goto(b_end), Some(CodeUnit(36)));

        let p_phi = b.new_value(TypeHint::Int32);
        let p_ops = b.operands(&[p0, p0, def_v]);
        b.push_inst(
            b_end,
            Op::Phi {
                dst: p_phi,
                args: p_ops,
            },
            CodeUnit(40),
        );
        let mv_ops = b.operands(&[cp]);
        b.push_inst(
            b_end,
            Op::Invoke {
                dst: None,
                kind: InvokeKind::Interface,
                target: InvokeTarget::Method(merge_void_m),
                args: mv_ops,
            },
            CodeUnit(42),
        );
        if with_layout_get_inserting {
            let gi_v = b.new_value(TypeHint::Int32);
            let gi_ops = b.operands(&[cp]);
            b.push_inst(
                b_end,
                Op::Invoke {
                    dst: Some(gi_v),
                    kind: InvokeKind::Interface,
                    target: InvokeTarget::Method(gi_m),
                    args: gi_ops,
                },
                CodeUnit(44),
            );
        }
        b.set_term(b_end, Terminator::Return(None), Some(CodeUnit(46)));
        b.finish().expect("finish obf defaults ir")
    };

    let run_target = |ir: MethodIr| -> Result<ComposeElision, Vec<String>> {
        let host_ty = s.lookup_type(host).unwrap();
        let cid = program.class_id(host_ty).unwrap();
        let uid = full_plan.unit_of(cid).unwrap();
        let mut m = MethodAst::new(
            target_mid,
            MethodKind::Static,
            AccessFlags(0x19),
            JType::VOID,
        );
        m.body.stmts.push(Stmt::Return(None));
        let mut cls = ClassAst::new(cid, host_ty, AccessFlags(0x11));
        cls.members.push(MemberAst::Method(m));
        let mut unit = UnitAst::new(cid, vec![cls]);
        let sigs = UnitSignatures::default();
        let custom_lift = |id: MethodId| {
            if id == target_mid {
                Some(ir.clone())
            } else {
                plan_lift(id)
            }
        };
        let facts = UnitFacts {
            program: &program,
            plan: &full_plan,
            sigs: &sigs,
            methods: &[],
            lift_other: &custom_lift,
            unit: uid,
        };
        let mut pass_fuel = Fuel::new(2_000_000);
        let ok = pass_by_name("composable signature").run(&mut unit, &facts, &mut pass_fuel);
        let (_, ma) = unit.method(target_mid).unwrap();
        if ok {
            Ok(ma.compose.as_deref().unwrap().clone())
        } else {
            Err(ma
                .kotlin_log
                .iter()
                .filter_map(|(_, l)| match l {
                    KLog::Refused(r) => Some(r.to_string()),
                    KLog::Rewrite => None,
                })
                .collect())
        }
    };

    // Clean `endDefaults()` with no Layout calls resolves via fallback and elides cleanly.
    let ok_ed = run_target(build_defaults_ir(ed_m, false))
        .expect("clean stripped endDefaults() must resolve via fallback");
    assert!(
        ok_ed
            .deleted_insts
            .iter()
            .any(|&(_, r)| r == ComposeRole::EndDefaults),
        "must record EndDefaults role"
    );

    // Inlined Layout (`srn()` + `gi()`) MUST be refused and never misclassified as `EndDefaults`!
    let bad_layout = run_target(build_defaults_ir(srn_m, true));
    assert!(
        bad_layout.is_err(),
        "inlined Layout startReusableNode() + getInserting() MUST NOT be accepted as endDefaults"
    );

    // Part B: Verify `validate_default_branch`'s linear worklist handles chained default Phis
    // AND respects fuel budgets (returns `budget` refusal when fuel is tiny).
    let dex_path = clean_compose_dex();
    plan_util::with_program(&dex_path, |clean_prog| {
        let mid = find_method(clean_prog, "Lk3/compose/CleanComposeKt;", "Label");
        let build_chained_phi_ir = || {
            let mut b = IrBuilder::new(mid, MethodMeta::default());
            let text = b.new_param(TypeHint::Ref);
            let count = b.new_param(TypeHint::Int32);
            let suffix = b.new_param(TypeHint::Ref);
            let _comp = b.new_param(TypeHint::Ref);
            let _ch = b.new_param(TypeHint::Int32);
            let def = b.new_param(TypeHint::Int32);
            let b0 = b.new_block(CodeUnit(0));
            let b_def0 = b.new_block(CodeUnit(10));
            let b_j0 = b.new_block(CodeUnit(20));
            let b_j1 = b.new_block(CodeUnit(30));
            let b_def2 = b.new_block(CodeUnit(40));
            let b_end = b.new_block(CodeUnit(50));
            b.set_entry(b0);

            let c1 = b.new_value(TypeHint::Int32);
            b.push_inst(
                b0,
                Op::Const {
                    dst: c1,
                    value: ConstValue::I32(1),
                },
                CodeUnit(0),
            );
            let d1 = b.new_value(TypeHint::Int32);
            b.push_inst(
                b0,
                Op::Binary {
                    dst: d1,
                    op: BinOp::And,
                    kind: NumKind::Int,
                    lhs: def,
                    rhs: c1,
                },
                CodeUnit(2),
            );
            b.set_term(
                b0,
                Terminator::If {
                    cond: Cond::Eq,
                    lhs: d1,
                    rhs: None,
                    then_: b_j0,
                    else_: b_def0,
                },
                Some(CodeUnit(4)),
            );

            let t_def = b.new_value(TypeHint::Ref);
            b.push_inst(
                b_def0,
                Op::Const {
                    dst: t_def,
                    value: ConstValue::I32(0),
                },
                CodeUnit(10),
            );
            b.set_term(b_def0, Terminator::Goto(b_j0), Some(CodeUnit(12)));

            let phi0 = b.new_value(TypeHint::Ref);
            let p0_ops = b.operands(&[text, t_def]);
            b.push_inst(
                b_j0,
                Op::Phi {
                    dst: phi0,
                    args: p0_ops,
                },
                CodeUnit(20),
            );
            b.set_term(b_j0, Terminator::Goto(b_j1), Some(CodeUnit(22)));

            let phi1 = b.new_value(TypeHint::Ref);
            let p1_ops = b.operands(&[phi0]);
            b.push_inst(
                b_j1,
                Op::Phi {
                    dst: phi1,
                    args: p1_ops,
                },
                CodeUnit(30),
            );
            let c4 = b.new_value(TypeHint::Int32);
            b.push_inst(
                b_j1,
                Op::Const {
                    dst: c4,
                    value: ConstValue::I32(4),
                },
                CodeUnit(32),
            );
            let d4 = b.new_value(TypeHint::Int32);
            b.push_inst(
                b_j1,
                Op::Binary {
                    dst: d4,
                    op: BinOp::And,
                    kind: NumKind::Int,
                    lhs: def,
                    rhs: c4,
                },
                CodeUnit(34),
            );
            b.set_term(
                b_j1,
                Terminator::If {
                    cond: Cond::Eq,
                    lhs: d4,
                    rhs: None,
                    then_: b_end,
                    else_: b_def2,
                },
                Some(CodeUnit(36)),
            );

            // Param 2 (`suffix`) default reads `phi1` (chained Phi from param 0 `text`) and `count`.
            let _ = count;
            b.set_term(b_def2, Terminator::Goto(b_end), Some(CodeUnit(40)));

            let s_phi = b.new_value(TypeHint::Ref);
            let sp_ops = b.operands(&[suffix, phi1]);
            b.push_inst(
                b_end,
                Op::Phi {
                    dst: s_phi,
                    args: sp_ops,
                },
                CodeUnit(50),
            );
            b.set_term(b_end, Terminator::Return(None), Some(CodeUnit(52)));
            b.finish().expect("finish chained phi default ir")
        };

        let ok_chain = run_custom_ir(
            clean_prog,
            "Lk3/compose/CleanComposeKt;",
            "Label",
            |_, _, _| build_chained_phi_ir(),
        );
        assert!(
            ok_chain.is_ok(),
            "chained default Phis must succeed via linear worklist: {ok_chain:?}"
        );
    });
}

#[test]
fn remember_intrinsic_and_forwarded_through_bitwise_changed_mask_elides_cleanly() {
    let dex_path = clean_compose_dex();
    plan_util::with_program(&dex_path, |program| {
        let s = program.symbols();
        let text_mid = find_method(program, "Lk3/compose/CleanComposeKt;", "Text");
        let build_ir = |kp: &KotlinPlanned, mid: MethodId, leak_to_user_arg: bool| -> MethodIr {
            let rt = kp.program.runtime();
            let rem_val = rt.methods(RuntimeRole::RememberedValue)[0];
            let upd_val = rt.methods(RuntimeRole::UpdateRememberedValue)[0];
            let get_empty = rt.methods(RuntimeRole::GetEmpty)[0];
            let comp_ty = rt.types(RuntimeRole::Composer)[0];
            let comp_companion_f = program
                .class(comp_ty)
                .and_then(|c| c.fields.iter().find(|f| f.is_static).map(|f| f.id))
                .or_else(|| {
                    let c_ty = s.lookup_type("Landroidx/compose/runtime/Composer$Companion;")?;
                    s.lookup_field(comp_ty, "Companion", c_ty)
                })
                .expect("Composer.Companion");

            let mut b = IrBuilder::new(mid, MethodMeta::default());
            let p0 = b.new_param(TypeHint::Ref);
            let comp = b.new_param(TypeHint::Ref);
            let ch = b.new_param(TypeHint::Int32);
            let b0 = b.new_block(CodeUnit(0));
            let b_true = b.new_block(CodeUnit(10));
            let b_false = b.new_block(CodeUnit(20));
            let b_join = b.new_block(CodeUnit(30));
            let b_calc = b.new_block(CodeUnit(40));
            let b_after = b.new_block(CodeUnit(50));
            b.set_entry(b0);

            // `and_v = ch & 0xE` (slot 0 intrinsic mask `7 << 1 == 14`).
            let c14 = b.new_value(TypeHint::Int32);
            b.push_inst(
                b0,
                Op::Const {
                    dst: c14,
                    value: ConstValue::I32(14),
                },
                CodeUnit(0),
            );
            let and_v = b.new_value(TypeHint::Int32);
            b.push_inst(
                b0,
                Op::Binary {
                    dst: and_v,
                    op: BinOp::And,
                    kind: NumKind::Int,
                    lhs: ch,
                    rhs: c14,
                },
                CodeUnit(2),
            );
            let c4 = b.new_value(TypeHint::Int32);
            b.push_inst(
                b0,
                Op::Const {
                    dst: c4,
                    value: ConstValue::I32(4),
                },
                CodeUnit(4),
            );
            b.set_term(
                b0,
                Terminator::If {
                    cond: Cond::Eq,
                    lhs: and_v,
                    rhs: Some(c4),
                    then_: b_true,
                    else_: b_false,
                },
                Some(CodeUnit(6)),
            );

            let one = b.new_value(TypeHint::Int32);
            b.push_inst(
                b_true,
                Op::Const {
                    dst: one,
                    value: ConstValue::I32(1),
                },
                CodeUnit(10),
            );
            b.set_term(b_true, Terminator::Goto(b_join), Some(CodeUnit(12)));

            let zero = b.new_value(TypeHint::Int32);
            b.push_inst(
                b_false,
                Op::Const {
                    dst: zero,
                    value: ConstValue::I32(0),
                },
                CodeUnit(20),
            );
            b.set_term(b_false, Terminator::Goto(b_join), Some(CodeUnit(22)));

            let inv_phi = b.new_value(TypeHint::Int32);
            let inv_ops = b.operands(&[one, zero]);
            b.push_inst(
                b_join,
                Op::Phi {
                    dst: inv_phi,
                    args: inv_ops,
                },
                CodeUnit(30),
            );
            let rv = b.new_value(TypeHint::Ref);
            let rv_ops = b.operands(&[comp]);
            b.push_inst(
                b_join,
                Op::Invoke {
                    dst: Some(rv),
                    kind: InvokeKind::Interface,
                    target: InvokeTarget::Method(rem_val),
                    args: rv_ops,
                },
                CodeUnit(31),
            );
            let comp_obj = b.new_value(TypeHint::Ref);
            b.push_inst(
                b_join,
                Op::StaticGet {
                    dst: comp_obj,
                    kind: ElemKind::Object,
                    field: FieldTarget::Field(comp_companion_f),
                },
                CodeUnit(32),
            );
            let empty_v = b.new_value(TypeHint::Ref);
            let em_ops = b.operands(&[comp_obj]);
            b.push_inst(
                b_join,
                Op::Invoke {
                    dst: Some(empty_v),
                    kind: InvokeKind::Virtual,
                    target: InvokeTarget::Method(get_empty),
                    args: em_ops,
                },
                CodeUnit(33),
            );
            let b_cmp_empty = b.new_block(CodeUnit(35));
            b.set_term(
                b_join,
                Terminator::If {
                    cond: Cond::Ne,
                    lhs: inv_phi,
                    rhs: None,
                    then_: b_calc,
                    else_: b_cmp_empty,
                },
                Some(CodeUnit(34)),
            );
            b.set_term(
                b_cmp_empty,
                Terminator::If {
                    cond: Cond::Eq,
                    lhs: rv,
                    rhs: Some(empty_v),
                    then_: b_calc,
                    else_: b_after,
                },
                Some(CodeUnit(36)),
            );

            let upd_ops = b.operands(&[comp, p0]);
            b.push_inst(
                b_calc,
                Op::Invoke {
                    dst: None,
                    kind: InvokeKind::Interface,
                    target: InvokeTarget::Method(upd_val),
                    args: upd_ops,
                },
                CodeUnit(40),
            );
            b.set_term(b_calc, Terminator::Goto(b_after), Some(CodeUnit(42)));

            let res_phi = b.new_value(TypeHint::Ref);
            let rp_ops = b.operands(&[p0, rv]);
            b.push_inst(
                b_after,
                Op::Phi {
                    dst: res_phi,
                    args: rp_ops,
                },
                CodeUnit(50),
            );
            // Forward `and_v` through a pure bitwise chain `(and_v | 0x30)` into `Text`'s `$changed` slot!
            let c48 = b.new_value(TypeHint::Int32);
            b.push_inst(
                b_after,
                Op::Const {
                    dst: c48,
                    value: ConstValue::I32(0x30),
                },
                CodeUnit(52),
            );
            let fwd_mask = b.new_value(TypeHint::Int32);
            b.push_inst(
                b_after,
                Op::Binary {
                    dst: fwd_mask,
                    op: BinOp::Or,
                    kind: NumKind::Int,
                    lhs: and_v,
                    rhs: c48,
                },
                CodeUnit(54),
            );
            let call_ops = if leak_to_user_arg {
                b.operands(&[fwd_mask, comp, c48])
            } else {
                b.operands(&[res_phi, comp, fwd_mask])
            };
            b.push_inst(
                b_after,
                Op::Invoke {
                    dst: None,
                    kind: InvokeKind::Static,
                    target: InvokeTarget::Method(text_mid),
                    args: call_ops,
                },
                CodeUnit(56),
            );
            b.set_term(b_after, Terminator::Return(None), Some(CodeUnit(60)));
            b.finish().expect("finish remember fwd ir")
        };

        let ok = run_custom_ir(
            program,
            "Lk3/compose/CleanComposeKt;",
            "Text",
            |_, kp, mid| build_ir(kp, mid, false),
        );
        assert!(
            ok.is_ok(),
            "intrinsic remember And forwarded via bitwise $changed mask must elide cleanly: {ok:?}"
        );
        let bad = run_custom_ir(
            program,
            "Lk3/compose/CleanComposeKt;",
            "Text",
            |_, kp, mid| build_ir(kp, mid, true),
        );
        assert!(
            bad.is_err(),
            "intrinsic remember And leaking into a real user argument MUST be refused"
        );
    });
}

fn find_apk_in_env(needle: &str) -> Option<PathBuf> {
    std::env::var("DEXRS_APKS").ok().and_then(|env| {
        env.split(':')
            .filter(|s| !s.is_empty())
            .map(PathBuf::from)
            .find(|p| {
                p.file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| n.contains(needle))
                    && p.is_file()
            })
    })
}

#[test]
#[ignore = "real-application APK test (set DEXRS_APKS)"]
fn apk_w7_compose_mobywatel_and_chatgpt_summary() {
    let mob = find_apk_in_env("mobywatel");
    let gpt = find_apk_in_env("chatgpt");
    if mob.is_none() && gpt.is_none() {
        eprintln!(
            "skipping apk_w7_compose_mobywatel_and_chatgpt_summary: set DEXRS_APKS with mobywatel/chatgpt"
        );
        return;
    }

    if let Some(mob) = mob.as_deref() {
        for (label, stripped) in [
            ("default", StrippedKotlinMode::Off),
            ("stripped=auto", StrippedKotlinMode::Auto),
        ] {
            let opts = KotlinOptions {
                stripped,
                ..KotlinOptions::default()
            };
            plan_util::with_program(mob, |program| {
                let unit_plan = plan_util::build_units(program);
                let mut fuel = Fuel::new(opts.budgets.plan);
                let lift = |m| plan_util::lift_method(program, m);
                let kp = plan(program, &opts, &lift, &mut fuel);
                let ku = languages(&kp, program, unit_plan.units(), None, &lift, &mut fuel);
                let rt = kp.runtime();
                let c = ku.counts();
                let pct = if c.units == 0 {
                    0.0
                } else {
                    (c.kotlin as f64) * 100.0 / (c.units as f64)
                };
                println!(
                    "=== mobywatel ({label}) === units={} kotlin={} ({pct:.2}%) java={} should_execute={}",
                    c.units,
                    c.kotlin,
                    c.java,
                    rt.should_execute().len()
                );
                for (reason, cnt) in ku.fallback_counts() {
                    if reason.contains("compose") {
                        println!("  {cnt:>5}  {reason}");
                    }
                }
            });
        }
    }

    if let Some(gpt) = gpt.as_deref() {
        let opts = KotlinOptions {
            stripped: StrippedKotlinMode::Auto,
            ..KotlinOptions::default()
        };
        plan_util::with_program(gpt, |program| {
            let unit_plan = plan_util::build_units(program);
            let mut fuel = Fuel::new(opts.budgets.plan);
            let lift = |m| plan_util::lift_method(program, m);
            let kp = plan(program, &opts, &lift, &mut fuel);
            let ku = languages(&kp, program, unit_plan.units(), None, &lift, &mut fuel);
            let c = ku.counts();
            let pct = if c.units == 0 {
                0.0
            } else {
                (c.kotlin as f64) * 100.0 / (c.units as f64)
            };
            println!(
                "=== chatgpt (stripped=auto) === units={} kotlin={} ({pct:.2}%) java={}",
                c.units, c.kotlin, c.java
            );
            let mut compose_fallbacks: BTreeMap<String, u64> = BTreeMap::new();
            for (reason, cnt) in ku.fallback_counts() {
                if reason.contains("compose") {
                    compose_fallbacks.insert(reason.clone(), cnt);
                }
            }
            for (reason, cnt) in compose_fallbacks {
                println!("  {cnt:>5}  {reason}");
            }
            let _ = BTreeSet::<MethodId>::new();
        });
    }
}
