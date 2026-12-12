//! Negative coroutine (§6.1) and Compose (§6.3) verifier tests (`docs/VERIFY.md` §9).
//!
//! Each test starts from a real verified fixture method (`kotlin-coroutines.dex` or
//! `clean-compose.dex`), injects one of the exact contract-breaking corruptions listed in
//! `docs/VERIFY.md` §9, and asserts that `dexrs_verify::verify_unit` rejects it.

#![allow(
    clippy::expect_used,
    clippy::unwrap_used,
    clippy::panic,
    clippy::indexing_slicing,
    reason = "negative verifier test suite"
)]

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use dexrs_ast::{
    ComposeRole, Expr, ExprKind, JType, KParam, KType, Literal, MemberAst, MethodAst, Stmt, UnitAst,
};
use dexrs_container::Artifact;
use dexrs_decompile::{DecompileOptions, Hooks, OutputTarget, VerifyMode};
use dexrs_idioms::IdiomTarget;
use dexrs_ir::{
    BlockId, ConstValue, EdgeKind, Fuel, InstId, InvokeKind, InvokeTarget, IrBuilder, MethodIr, Op,
    Terminator, TypeHint,
};
use dexrs_kotlin::{DeletedRole, Inversion, KotlinBudgets, KotlinOptions, KotlinProgram};
use dexrs_model::{ClassSet, CodeUnit, MethodId, Program, Role};
use dexrs_verify::{KotlinVerifyInput, Verdict, VerifyInput, verify_unit};

fn embedded_framework() -> &'static ClassSet {
    static SET: LazyLock<ClassSet> =
        LazyLock::new(|| dexrs_decompile::embedded_framework().expect("embedded framework"));
    &SET
}

fn load_program<'a>(
    entries: &'a [dexrs_container::DexEntry<'a>],
    set: &'a ClassSet,
) -> Program<'a> {
    let mut program = Program::new();
    program.set_framework(set).expect("framework");
    for entry in entries {
        let dex = entry.open().unwrap_or_else(|e| panic!("{entry}: {e}"));
        program
            .add_dex_with(
                &entry.to_string(),
                dex,
                Role::Primary,
                entry.is_art_loadable(),
            )
            .unwrap_or_else(|e| panic!("{entry}: {e}"));
    }
    program.finish().expect("finish");
    program.build_xrefs();
    program
}

fn lift_ref(program: &Program<'_>, mid: MethodId) -> Option<MethodIr> {
    let mut fuel = Fuel::new(2_000_000);
    dexrs_lift::lift_method(program, mid, &mut fuel).ok()
}

fn find_method(program: &Program<'_>, substr: &str) -> MethodId {
    for c in program.classes() {
        for m in &c.methods {
            if program.symbols().method_descriptor(m.id).contains(substr) {
                return m.id;
            }
        }
    }
    panic!("method matching {substr} not found");
}

fn decompile_unit_for(
    program: &Program<'_>,
    libs: &[PathBuf],
    method_substr: &str,
) -> (UnitAst, MethodId, KotlinProgram) {
    let mut opts = DecompileOptions {
        target: OutputTarget::Kotlin,
        verify: Some(VerifyMode::Report),
        threads: 1,
        ..DecompileOptions::default()
    };
    opts.kotlin_libraries = libs.to_vec();
    let plan = dexrs_decompile::plan(program, &opts, &Hooks::none());
    let target_mid = find_method(program, method_substr);

    let k_opts = KotlinOptions {
        compose_plain: false,
        libraries: libs.to_vec(),
        budgets: KotlinBudgets::DEFAULT,
        ..KotlinOptions::default()
    };
    let mut fuel = Fuel::new(k_opts.budgets.plan);
    let lift = |m: MethodId| lift_ref(program, m);
    let kp = dexrs_kotlin::plan(program, &k_opts, &lift, &mut fuel);

    for uid in plan.unit_ids() {
        let out = dexrs_decompile::decompile_unit(program, &plan, uid, &opts, &Hooks::none())
            .expect("decompile");
        let has_m = out.ast.classes.iter().any(|c| {
            c.members
                .iter()
                .any(|mem| matches!(mem, MemberAst::Method(m) if m.id == target_mid))
        });
        if has_m {
            return (out.ast, target_mid, kp);
        }
    }
    panic!("unit for {method_substr} not found");
}

fn method_mut(unit: &mut UnitAst, mid: MethodId) -> &mut MethodAst {
    for c in &mut unit.classes {
        for mem in &mut c.members {
            if let MemberAst::Method(m) = mem {
                if m.id == mid {
                    return m;
                }
            }
        }
    }
    panic!("method {mid:?} not in unit");
}

fn clean_compose_dex() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../dexrs-kotlin/tests/data/k3_compose/clean-compose.dex")
}

fn compose_libs() -> Vec<PathBuf> {
    dexrs_testkit::kotlin_fixture_classpath("compose").expect("compose classpath")
}

fn coroutines_dex() -> PathBuf {
    dexrs_testkit::fixtures_dir().join("kotlin-coroutines.dex")
}

fn coroutines_libs() -> Vec<PathBuf> {
    dexrs_testkit::kotlin_fixture_classpath("coroutines").unwrap_or_default()
}

fn empty_remap(program: &Program<'_>, mid: MethodId) -> dexrs_ir::Remap {
    let meta = lift_ref(program, mid).expect("meta").meta;
    let mut b = IrBuilder::new(mid, meta);
    let e = b.new_block(CodeUnit(0));
    b.set_entry(e);
    b.set_term(e, Terminator::Return(None), None);
    b.finish_with_remap().expect("empty remap").1
}

fn run_verify_with_ref<'a>(
    program: &'a Program<'a>,
    unit: &'a UnitAst,
    kp: &'a KotlinProgram,
    inversions: &'a BTreeMap<MethodId, Inversion>,
    reference: &'a (dyn Fn(MethodId) -> Option<MethodIr> + Sync),
    mid: MethodId,
) -> Verdict {
    let passes = BTreeMap::new();
    let v = verify_unit(&VerifyInput {
        program,
        unit,
        target: IdiomTarget::Kotlin,
        reference,
        passes: &passes,
        budget: 2_000_000,
        kotlin: Some(KotlinVerifyInput {
            program: kp,
            inversions,
            stage_added_refs: None,
        }),
    });
    v.get(mid)
        .unwrap_or_else(|| panic!("no verdict for {mid:?}"))
        .verdict
        .clone()
}

// ===========================================================================
// Coroutine negative tests (`docs/VERIFY.md` §9)
// ===========================================================================

#[test]
fn coroutine_neg_1_deletes_reachable_block() {
    let set = embedded_framework();
    let artifact = Artifact::open(coroutines_dex()).expect("open");
    let entries = artifact.dex_entries().expect("entries");
    let program = load_program(&entries, set);
    let libs = coroutines_libs();
    let (unit, mid, kp) = decompile_unit_for(&program, &libs, "CoroutinesKt;->twoSteps(");

    // Hand-built inversion deleting entry block b0 (which is reachable!).
    let mut invs = BTreeMap::new();
    invs.insert(
        mid,
        Inversion {
            deleted_blocks: vec![BlockId(0)],
            deleted_edges: Vec::new(),
            deleted_insts: Vec::new(),
            remap: empty_remap(&program, mid),
        },
    );
    let ref_fn = |m: MethodId| lift_ref(&program, m);
    let verdict = run_verify_with_ref(&program, &unit, &kp, &invs, &ref_fn, mid);
    match verdict {
        Verdict::Rejected(r) => {
            assert_eq!(r.coroutine_check, Some(1), "expected check 1, got {r:?}");
        }
        other => panic!("expected Rejected(check 1), got {other:?}"),
    }
}

#[test]
fn coroutine_neg_2_deletes_store_read_by_other_method() {
    let set = embedded_framework();
    let path = dexrs_testkit::fixtures_dir().join("kotlin-basics.dex");
    let artifact = Artifact::open(&path).expect("open");
    let entries = artifact.dex_entries().expect("entries");
    let program = load_program(&entries, set);
    let libs = dexrs_testkit::kotlin_fixture_classpath("basics").unwrap_or_default();
    // `Account.deposit` writes `this.balance`, which `Account.getBalance` & `Account.isEmpty` read!
    let (unit, mid, kp) = decompile_unit_for(&program, &libs, "Account;->deposit(");
    let ref_ir = lift_ref(&program, mid).expect("ir");
    let put_iid = ref_ir
        .insts
        .iter()
        .enumerate()
        .find_map(|(i, inst)| matches!(inst.op, Op::InstancePut { .. }).then_some(InstId(i as u32)))
        .expect("InstancePut on Account.balance");

    let mut invs = BTreeMap::new();
    invs.insert(
        mid,
        Inversion {
            deleted_blocks: Vec::new(),
            deleted_edges: Vec::new(),
            deleted_insts: vec![(put_iid, DeletedRole::SpillStore)],
            remap: empty_remap(&program, mid),
        },
    );
    let ref_fn = |m: MethodId| lift_ref(&program, m);
    let verdict = run_verify_with_ref(&program, &unit, &kp, &invs, &ref_fn, mid);
    match verdict {
        Verdict::Rejected(r) => {
            assert_eq!(r.coroutine_check, Some(2), "expected check 2, got {r:?}");
        }
        other => panic!("expected Rejected(check 2), got {other:?}"),
    }
}

#[test]
fn coroutine_neg_3_user_switch_as_dispatch() {
    let set = embedded_framework();
    let path = dexrs_testkit::fixtures_dir().join("kotlin-control.dex");
    let artifact = Artifact::open(&path).expect("open");
    let entries = artifact.dex_entries().expect("entries");
    let program = load_program(&entries, set);
    let libs = dexrs_testkit::kotlin_fixture_classpath("control").unwrap_or_default();
    // Dynamically find a method in `kotlin-control.dex` containing a user `Switch`.
    let sw_method_desc = program
        .classes()
        .flat_map(|c| c.methods.iter())
        .find_map(|m| {
            let ir = lift_ref(&program, m.id)?;
            let has_sw = ir
                .blocks
                .iter()
                .any(|b| matches!(b.term, Terminator::Switch { .. }));
            has_sw.then(|| program.symbols().method_descriptor(m.id))
        })
        .expect("a method with Switch in kotlin-control.dex");
    let (unit, mid, kp) = decompile_unit_for(&program, &libs, &sw_method_desc);
    let ref_ir = lift_ref(&program, mid).expect("ir");

    // Find the user `Switch` and pretend its default edge is a deleted coroutine dispatch edge.
    let (sw_bid, default_target) = ref_ir
        .blocks
        .iter()
        .enumerate()
        .find_map(|(bi, blk)| match blk.term {
            Terminator::Switch { default, .. } => Some((BlockId(bi as u32), default)),
            _ => None,
        })
        .expect("Switch in method");
    let mut invs = BTreeMap::new();
    invs.insert(
        mid,
        Inversion {
            deleted_blocks: vec![default_target],
            deleted_edges: vec![(sw_bid, EdgeKind::SwitchDefault)],
            deleted_insts: Vec::new(),
            remap: empty_remap(&program, mid),
        },
    );
    let ref_fn = |m: MethodId| lift_ref(&program, m);
    let verdict = run_verify_with_ref(&program, &unit, &kp, &invs, &ref_fn, mid);
    match verdict {
        Verdict::Rejected(r) => {
            assert!(
                r.coroutine_check.is_some(),
                "expected coroutine check failure, got {r:?}"
            );
        }
        other => panic!("expected Rejected, got {other:?}"),
    }
}

#[test]
fn coroutine_neg_4_exit_test_after_non_suspend_call() {
    let set = embedded_framework();
    let artifact = Artifact::open(coroutines_dex()).expect("open");
    let entries = artifact.dex_entries().expect("entries");
    let program = load_program(&entries, set);
    let libs = coroutines_libs();
    let (unit, mid, kp) = decompile_unit_for(&program, &libs, "CoroutinesKt;->twoSteps(");

    // Build a synthetic reference IR where `r = nonSuspendCall()` is tested against
    // `COROUTINE_SUSPENDED` (`if (r == COROUTINE_SUSPENDED) return r`) and marked as an exit test.
    let get_susp = kp
        .runtime()
        .methods(dexrs_kotlin::RuntimeRole::GetCoroutineSuspended)
        .first()
        .copied()
        .expect("getCOROUTINE_SUSPENDED");
    let non_suspend_m = find_method(&program, "CoroutinesKt;->drive(");
    let orig_meta = lift_ref(&program, mid).expect("ir").meta;
    let mut b = IrBuilder::new(mid, orig_meta);
    let b0 = b.new_block(CodeUnit(0));
    let b_ret_s = b.new_block(CodeUnit(10));
    let b_ok = b.new_block(CodeUnit(20));
    b.set_entry(b0);
    let p_arg = b.new_param(TypeHint::Ref);
    let _p_cont = b.new_param(TypeHint::Ref);
    let susp_v = b.new_value(TypeHint::Ref);
    let empty_ops = b.operands(&[]);
    let susp_iid = b.push_inst(
        b0,
        Op::Invoke {
            dst: Some(susp_v),
            kind: InvokeKind::Static,
            target: InvokeTarget::Method(get_susp),
            args: empty_ops,
        },
        CodeUnit(0),
    );
    let res_v = b.new_value(TypeHint::Ref);
    let ns_args = b.operands(&[p_arg]);
    // Non-suspend call (taking Function1, not Continuation!)
    let _call_iid = b.push_inst(
        b0,
        Op::Invoke {
            dst: Some(res_v),
            kind: InvokeKind::Static,
            target: InvokeTarget::Method(non_suspend_m),
            args: ns_args,
        },
        CodeUnit(4),
    );
    b.set_term(
        b0,
        Terminator::If {
            cond: dexrs_ir::Cond::Eq,
            lhs: res_v,
            rhs: Some(susp_v),
            then_: b_ret_s,
            else_: b_ok,
        },
        Some(CodeUnit(8)),
    );
    b.set_term(
        b_ret_s,
        Terminator::Return(Some(susp_v)),
        Some(CodeUnit(10)),
    );
    b.set_term(b_ok, Terminator::Return(Some(res_v)), Some(CodeUnit(20)));
    let synth_ir = b.finish().expect("finish synth ir");

    let mut invs = BTreeMap::new();
    invs.insert(
        mid,
        Inversion {
            deleted_blocks: vec![b_ret_s],
            deleted_edges: vec![(b0, EdgeKind::IfTrue)],
            deleted_insts: vec![(susp_iid, DeletedRole::Sentinel)],
            remap: empty_remap(&program, mid),
        },
    );
    let ref_fn = |m: MethodId| {
        if m == mid {
            Some(synth_ir.clone())
        } else {
            lift_ref(&program, m)
        }
    };
    let verdict = run_verify_with_ref(&program, &unit, &kp, &invs, &ref_fn, mid);
    match verdict {
        Verdict::Rejected(r) => {
            assert_eq!(r.kind.as_ref(), "coroutine-exit-test", "got {r:?}");
            assert_eq!(r.coroutine_check, Some(3));
        }
        other => panic!("expected Rejected(coroutine-exit-test), got {other:?}"),
    }
}

#[test]
fn coroutine_neg_5_deletes_non_deletable_call() {
    let set = embedded_framework();
    let artifact = Artifact::open(coroutines_dex()).expect("open");
    let entries = artifact.dex_entries().expect("entries");
    let program = load_program(&entries, set);
    let libs = coroutines_libs();
    let (unit, mid, kp) = decompile_unit_for(&program, &libs, "CoroutinesKt;->await(");
    let ref_ir = lift_ref(&program, mid).expect("ir");
    let any_invoke = ref_ir
        .insts
        .iter()
        .enumerate()
        .find_map(|(i, inst)| matches!(inst.op, Op::Invoke { .. }).then_some(InstId(i as u32)))
        .expect("Invoke in await");

    let mut invs = BTreeMap::new();
    invs.insert(
        mid,
        Inversion {
            deleted_blocks: Vec::new(),
            deleted_edges: Vec::new(),
            deleted_insts: vec![(any_invoke, DeletedRole::ThrowOnFailure)],
            remap: empty_remap(&program, mid),
        },
    );
    let ref_fn = |m: MethodId| lift_ref(&program, m);
    let verdict = run_verify_with_ref(&program, &unit, &kp, &invs, &ref_fn, mid);
    match verdict {
        Verdict::Rejected(r) => {
            assert_eq!(r.kind.as_ref(), "coroutine-deleted-role", "got {r:?}");
            assert_eq!(r.coroutine_check, Some(3));
        }
        other => panic!("expected Rejected(coroutine-deleted-role), got {other:?}"),
    }
}

// ===========================================================================
// Compose negative tests (`docs/VERIFY.md` §9, all 11 cases)
// ===========================================================================

#[test]
fn compose_neg_1_deletes_block_with_user_call() {
    let set = embedded_framework();
    let artifact = Artifact::open(clean_compose_dex()).expect("open");
    let entries = artifact.dex_entries().expect("entries");
    let program = load_program(&entries, set);
    let libs = compose_libs();
    let (mut unit, mid, kp) = decompile_unit_for(&program, &libs, "CleanComposeKt;->Conditional(");
    let ref_ir = lift_ref(&program, mid).expect("ir");

    // Pick a surviving block that holds a user call (`Sink` / `Emit`) and delete its incoming edge + block.
    let m = method_mut(&mut unit, mid);
    let el = m.compose.as_mut().expect("compose elision");
    let del_set: std::collections::BTreeSet<BlockId> = el.deleted_blocks.iter().copied().collect();
    let user_call_blk = ref_ir
        .blocks
        .iter()
        .enumerate()
        .find_map(|(bi, blk)| {
            let bid = BlockId(bi as u32);
            if del_set.contains(&bid) || bid == ref_ir.entry {
                return None;
            }
            let has_user_call = blk.insts.iter().any(|&iid| {
                matches!(
                    ref_ir.inst(iid).map(|i| i.op),
                    Some(Op::Invoke {
                        target: InvokeTarget::Method(cm),
                        ..
                    }) if kp.runtime().role_of_method(cm).is_none()
                )
            });
            has_user_call.then_some(bid)
        })
        .expect("user call block");
    // Delete all edges into `user_call_blk` and mark it deleted.
    for pred in &ref_ir.block(user_call_blk).unwrap().preds {
        el.deleted_edges.push((pred.block, pred.edge));
    }
    el.deleted_blocks.push(user_call_blk);

    let invs = BTreeMap::new();
    let ref_fn = |m: MethodId| lift_ref(&program, m);
    let verdict = run_verify_with_ref(&program, &unit, &kp, &invs, &ref_fn, mid);
    assert!(
        matches!(verdict, Verdict::Rejected(_)),
        "expected Rejected for deleting block with user call, got {verdict:?}"
    );
}

#[test]
fn compose_neg_2_deleted_edge_on_non_composer_value() {
    let set = embedded_framework();
    let artifact = Artifact::open(clean_compose_dex()).expect("open");
    let entries = artifact.dex_entries().expect("entries");
    let program = load_program(&entries, set);
    let libs = compose_libs();
    let (mut unit, mid, kp) = decompile_unit_for(&program, &libs, "CleanComposeKt;->Conditional(");
    let ref_ir = lift_ref(&program, mid).expect("ir");

    // Find the user `if (show)` branch (testing param 0, NOT a Composer/scaffolding value) and delete its edge!
    let m = method_mut(&mut unit, mid);
    let el = m.compose.as_mut().expect("compose elision");
    let p0 = ref_ir.params[0];
    let (if_bid, dead_target) = ref_ir
        .blocks
        .iter()
        .enumerate()
        .find_map(|(bi, blk)| match blk.term {
            Terminator::If { lhs, then_, .. } if lhs == p0 => Some((BlockId(bi as u32), then_)),
            _ => None,
        })
        .expect("user if on param 0");
    el.deleted_edges.push((if_bid, EdgeKind::IfTrue));
    el.deleted_blocks.push(dead_target);

    let invs = BTreeMap::new();
    let ref_fn = |m: MethodId| lift_ref(&program, m);
    let verdict = run_verify_with_ref(&program, &unit, &kp, &invs, &ref_fn, mid);
    assert!(
        matches!(verdict, Verdict::Rejected(_)),
        "expected Rejected for deleted edge on user value, got {verdict:?}"
    );
}

#[test]
fn compose_neg_3_restart_and_trace_key_differ() {
    let set = embedded_framework();
    let artifact = Artifact::open(clean_compose_dex()).expect("open");
    let entries = artifact.dex_entries().expect("entries");
    let program = load_program(&entries, set);
    let libs = compose_libs();
    let (unit, mid, kp) = decompile_unit_for(&program, &libs, "CleanComposeKt;->Keys(");
    let mut mut_ir = lift_ref(&program, mid).expect("ir");

    // Mutate the constant int key passed to `traceEventStart(key, ...)` so it disagrees with
    // `startRestartGroup(key)`. Allocate a fresh `ValueId` so we don't also mutate a shared const!
    let mut mutated = false;
    let trace_call = mut_ir.insts.iter().enumerate().find_map(|(ii, inst)| {
        if let Op::Invoke {
            target: InvokeTarget::Method(cm),
            args,
            ..
        } = inst.op
        {
            if kp
                .runtime()
                .is(cm, dexrs_kotlin::RuntimeRole::TraceEventStart)
            {
                return Some((ii, inst.block, args.start as usize));
            }
        }
        None
    });
    if let Some((_ii, tblk, arg0_pos)) = trace_call {
        let old_v = mut_ir.operands[arg0_pos];
        let old_k = mut_ir
            .value(old_v)
            .and_then(|v| v.def.inst())
            .and_then(|di| mut_ir.inst(di))
            .and_then(|i| match i.op {
                Op::Const {
                    value: ConstValue::I32(k),
                    ..
                } => Some(k),
                _ => None,
            })
            .expect("const key");
        let new_vid = dexrs_ir::ValueId(mut_ir.values.len() as u32);
        let new_iid = InstId(mut_ir.insts.len() as u32);
        mut_ir.values.push(dexrs_ir::Value {
            hint: TypeHint::Int32,
            def: dexrs_ir::Def::Inst(new_iid),
        });
        mut_ir.insts.push(dexrs_ir::Inst {
            block: tblk,
            at: CodeUnit(0),
            op: Op::Const {
                dst: new_vid,
                value: ConstValue::I32(old_k.wrapping_add(1)),
            },
        });
        mut_ir.blocks[tblk.index()].insts.insert(0, new_iid);
        mut_ir.operands[arg0_pos] = new_vid;
        mutated = true;
    }
    assert!(mutated, "expected to mutate traceEventStart key in Label");

    let invs = BTreeMap::new();
    let ref_fn = |m: MethodId| {
        if m == mid {
            Some(mut_ir.clone())
        } else {
            lift_ref(&program, m)
        }
    };
    let verdict = run_verify_with_ref(&program, &unit, &kp, &invs, &ref_fn, mid);
    match verdict {
        Verdict::Rejected(r) => {
            assert_eq!(
                r.kind.as_ref(),
                "compose-restart-trace-key-mismatch",
                "got {r:?}"
            );
        }
        other => panic!("expected Rejected(compose-restart-trace-key-mismatch), got {other:?}"),
    }
}

#[test]
fn compose_neg_4_restart_lambda_reordered_args() {
    let set = embedded_framework();
    let artifact = Artifact::open(clean_compose_dex()).expect("open");
    let entries = artifact.dex_entries().expect("entries");
    let program = load_program(&entries, set);
    let libs = compose_libs();
    let (unit, mid, kp) = decompile_unit_for(&program, &libs, "CleanComposeKt;->Keys(");

    // Find Keys's restart lambda implementation and swap its first two captured arguments in the call to Keys!
    let m_ast = unit
        .classes
        .iter()
        .flat_map(|c| c.members.iter())
        .find_map(|mem| match mem {
            MemberAst::Method(m) if m.id == mid => Some(m),
            _ => None,
        })
        .expect("Keys method");
    let impl_mid = m_ast
        .compose
        .as_ref()
        .and_then(|el| el.restart.iter().find_map(|t| t.implementation))
        .expect("Keys restart lambda impl");
    let mut impl_ir = lift_ref(&program, impl_mid).expect("impl ir");
    let mut swapped = false;
    for inst in &impl_ir.insts {
        if let Op::Invoke {
            target: InvokeTarget::Method(_),
            args,
            ..
        } = inst.op
        {
            if args.len >= 3 {
                let start = args.start as usize;
                impl_ir.operands.swap(start, start + 1);
                swapped = true;
                break;
            }
        }
    }
    assert!(
        swapped,
        "expected to swap two captured args in restart lambda"
    );

    let invs = BTreeMap::new();
    let ref_fn = |m: MethodId| {
        if m == impl_mid {
            Some(impl_ir.clone())
        } else {
            lift_ref(&program, m)
        }
    };
    let verdict = run_verify_with_ref(&program, &unit, &kp, &invs, &ref_fn, mid);
    match verdict {
        Verdict::Rejected(r) => {
            assert_eq!(r.kind.as_ref(), "compose-restart-arg-order", "got {r:?}");
        }
        other => panic!("expected Rejected(compose-restart-arg-order), got {other:?}"),
    }
}

#[test]
fn compose_neg_5_drops_remember_changed_key() {
    fn drop_remember_key(stmts: &mut [Stmt]) -> bool {
        for s in stmts {
            match s {
                Stmt::Declare { init: Some(e), .. } | Stmt::Expr(e) => {
                    if let ExprKind::Remember { keys, .. } = &mut e.kind {
                        if !keys.is_empty() {
                            keys.pop();
                            return true;
                        }
                    }
                }
                _ => {}
            }
        }
        false
    }
    let set = embedded_framework();
    let artifact = Artifact::open(clean_compose_dex()).expect("open");
    let entries = artifact.dex_entries().expect("entries");
    let program = load_program(&entries, set);
    let libs = compose_libs();
    let (mut unit, mid, kp) = decompile_unit_for(&program, &libs, "CleanComposeKt;->Mixed(");

    assert!(
        drop_remember_key(&mut method_mut(&mut unit, mid).body.stmts),
        "expected Remember in Mixed"
    );

    let invs = BTreeMap::new();
    let ref_fn = |m: MethodId| lift_ref(&program, m);
    let verdict = run_verify_with_ref(&program, &unit, &kp, &invs, &ref_fn, mid);
    assert!(
        matches!(verdict, Verdict::Rejected(_)),
        "expected Rejected when dropping a remember key, got {verdict:?}"
    );
}

#[test]
fn compose_neg_6_unpaired_start_replace_group() {
    let set = embedded_framework();
    let artifact = Artifact::open(clean_compose_dex()).expect("open");
    let entries = artifact.dex_entries().expect("entries");
    let program = load_program(&entries, set);
    let libs = compose_libs();
    let (mut unit, mid, kp) = decompile_unit_for(&program, &libs, "CleanComposeKt;->Conditional(");

    // Remove `EndReplaceGroup` from `deleted_insts` so `StartReplaceGroup` is left unpaired on exit!
    let el = method_mut(&mut unit, mid)
        .compose
        .as_mut()
        .expect("compose");
    let before = el.deleted_insts.len();
    el.deleted_insts.retain(|(_, r)| {
        !matches!(
            r,
            ComposeRole::EndReplaceGroup | ComposeRole::EndMovableGroup
        )
    });
    assert!(
        el.deleted_insts.len() < before,
        "expected EndReplaceGroup in Conditional"
    );

    let invs = BTreeMap::new();
    let ref_fn = |m: MethodId| lift_ref(&program, m);
    let verdict = run_verify_with_ref(&program, &unit, &kp, &invs, &ref_fn, mid);
    match verdict {
        Verdict::Rejected(r) => {
            assert_eq!(r.kind.as_ref(), "compose-unpaired-group", "got {r:?}");
        }
        other => panic!("expected Rejected(compose-unpaired-group), got {other:?}"),
    }
}

#[test]
fn compose_neg_7_remember_param_slot_mismatch_mask() {
    let set = embedded_framework();
    let artifact = Artifact::open(clean_compose_dex()).expect("open");
    let entries = artifact.dex_entries().expect("entries");
    let program = load_program(&entries, set);
    let libs = compose_libs();
    let (mut unit, mid, kp) = decompile_unit_for(&program, &libs, "CleanComposeKt;->Intrinsic(");

    // Corrupt `ComposeRole::RememberParam { slot: 0 }` to `slot: 1` (disagreeing with the mask constant!).
    let el = method_mut(&mut unit, mid)
        .compose
        .as_mut()
        .expect("compose");
    let mut changed = false;
    for (_, role) in &mut el.deleted_insts {
        if let ComposeRole::RememberParam { slot } = role {
            *slot += 1;
            changed = true;
            break;
        }
    }
    assert!(changed, "expected RememberParam in Intrinsic");

    let invs = BTreeMap::new();
    let ref_fn = |m: MethodId| lift_ref(&program, m);
    let verdict = run_verify_with_ref(&program, &unit, &kp, &invs, &ref_fn, mid);
    match verdict {
        Verdict::Rejected(r) => {
            assert_eq!(r.kind.as_ref(), "compose-remember-param-mask", "got {r:?}");
        }
        other => panic!("expected Rejected(compose-remember-param-mask), got {other:?}"),
    }
}

#[test]
fn compose_neg_8_remember_param_names_defaulted_param() {
    let set = embedded_framework();
    let artifact = Artifact::open(clean_compose_dex()).expect("open");
    let entries = artifact.dex_entries().expect("entries");
    let program = load_program(&entries, set);
    let libs = compose_libs();
    let (mut unit, mid, kp) = decompile_unit_for(&program, &libs, "CleanComposeKt;->Intrinsic(");

    // Mark param 0 of `Intrinsic` as having a default value while `RememberParam { slot: 0 }` tests it!
    let m = method_mut(&mut unit, mid);
    let kd = m.kotlin.as_deref_mut().expect("kotlin decl");
    if let Some(p0) = kd.params.first_mut() {
        p0.default = Some(Expr::lit(Literal::Int(0), JType::INT));
    } else {
        kd.params.push(KParam {
            local: dexrs_ast::LocalId(0),
            name: "x".into(),
            ty: KType::not_null(JType::INT),
            default: Some(Expr::lit(Literal::Int(0), JType::INT)),
            vararg: false,
        });
    }

    let invs = BTreeMap::new();
    let ref_fn = |m: MethodId| lift_ref(&program, m);
    let verdict = run_verify_with_ref(&program, &unit, &kp, &invs, &ref_fn, mid);
    match verdict {
        Verdict::Rejected(r) => {
            assert_eq!(
                r.kind.as_ref(),
                "compose-remember-defaulted-param",
                "got {r:?}"
            );
        }
        other => panic!("expected Rejected(compose-remember-defaulted-param), got {other:?}"),
    }
}

#[test]
fn compose_neg_9_reordered_key_block_keys() {
    let set = embedded_framework();
    let artifact = Artifact::open(clean_compose_dex()).expect("open");
    let entries = artifact.dex_entries().expect("entries");
    let program = load_program(&entries, set);
    let libs = compose_libs();
    let (mut unit, mid, kp) = decompile_unit_for(&program, &libs, "CleanComposeKt;->Keys(");

    // Reverse the keys of a multi-key `Stmt::ComposeKey { keys, .. }`!
    let mut reversed = false;
    for s in &mut method_mut(&mut unit, mid).body.stmts {
        if let Stmt::ComposeKey { keys, .. } = s {
            if keys.len() >= 2 {
                keys.reverse();
                reversed = true;
                break;
            }
        }
    }
    assert!(reversed, "expected multi-key ComposeKey in Keys");

    let invs = BTreeMap::new();
    let ref_fn = |m: MethodId| lift_ref(&program, m);
    let verdict = run_verify_with_ref(&program, &unit, &kp, &invs, &ref_fn, mid);
    assert!(
        matches!(verdict, Verdict::Rejected(_)),
        "expected Rejected for reordered key() block keys, got {verdict:?}"
    );
}

#[test]
fn compose_neg_10_drops_default_bit_on_composable_call() {
    let set = embedded_framework();
    let artifact = Artifact::open(clean_compose_dex()).expect("open");
    let entries = artifact.dex_entries().expect("entries");
    let program = load_program(&entries, set);
    let libs = compose_libs();
    let (mut unit, mid, kp) = decompile_unit_for(&program, &libs, "CleanComposeKt;->Labels(");

    // In `Labels`, the second call passes `Label("b", 14)` (defaulting param 2 only -> `$default=4`);
    // remove the explicit `14` arg so lowering computes `$default=6` instead of `4`!
    let mut dropped = false;
    for s in &mut method_mut(&mut unit, mid).body.stmts {
        if let Stmt::Expr(e) = s {
            if let ExprKind::KCall(kc) = &mut e.kind {
                if kc.composable && kc.args.len() >= 2 {
                    kc.args.pop();
                    dropped = true;
                    break;
                }
            }
        }
    }
    assert!(dropped, "expected defaulted KCall with >=2 args in Labels");

    let invs = BTreeMap::new();
    let ref_fn = |m: MethodId| lift_ref(&program, m);
    let verdict = run_verify_with_ref(&program, &unit, &kp, &invs, &ref_fn, mid);
    assert!(
        matches!(verdict, Verdict::Rejected(_)),
        "expected Rejected for dropped $default bit on composable call, got {verdict:?}"
    );
}

#[test]
fn compose_neg_11_singleton_holder_getter_at_two_sites() {
    let set = embedded_framework();
    let artifact = Artifact::open(clean_compose_dex()).expect("open");
    let entries = artifact.dex_entries().expect("entries");
    let program = load_program(&entries, set);
    let libs = compose_libs();
    let (unit, mid, kp) = decompile_unit_for(&program, &libs, "CleanLambdasKt;->Singletons(");
    let orig_ir = lift_ref(&program, mid).expect("ir");

    // Duplicate the singleton holder getter call inside a second method's reference IR so
    // the holder getter now appears at two call sites in the program!
    let other_mid = find_method(&program, "CleanLambdasKt;->Other(");
    let invs = BTreeMap::new();
    let ref_fn = |m: MethodId| {
        if m == other_mid {
            Some(orig_ir.clone())
        } else {
            lift_ref(&program, m)
        }
    };
    let verdict = run_verify_with_ref(&program, &unit, &kp, &invs, &ref_fn, mid);
    match verdict {
        Verdict::Rejected(r) => {
            assert_eq!(r.kind.as_ref(), "compose-singleton-multi-site", "got {r:?}");
        }
        other => panic!("expected Rejected(compose-singleton-multi-site), got {other:?}"),
    }
}
