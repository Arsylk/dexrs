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
        aliases: None,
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

/// Builds a minimal DEX defining `LSub;` and `LTest;` with three static suspend methods:
/// - `getAny(Continuation<? super Object>): Object`
/// - `getFoo(Continuation<? super Sub>): Object`
/// - `caller(Continuation<? super Sub>): Object`
fn build_suspend_return_cast_dex() -> Vec<u8> {
    fn write_uleb128(out: &mut Vec<u8>, mut v: u32) {
        loop {
            let mut byte = (v & 0x7f) as u8;
            v >>= 7;
            if v != 0 {
                byte |= 0x80;
            }
            out.push(byte);
            if v == 0 {
                break;
            }
        }
    }
    fn align4(out: &mut Vec<u8>) {
        while out.len() % 4 != 0 {
            out.push(0);
        }
    }

    let sig_any = "(Lkotlin/coroutines/Continuation<-Ljava/lang/Object;>;)Ljava/lang/Object;";
    let sig_foo = "(Lkotlin/coroutines/Continuation<-LSub;>;)Ljava/lang/Object;";
    let mut strings = vec![
        sig_any,
        sig_foo,
        "I",
        "LL",
        "LSub;",
        "LTest;",
        "Ldalvik/annotation/Signature;",
        "Ljava/lang/Object;",
        "Lkotlin/coroutines/Continuation;",
        "caller",
        "getAny",
        "getFoo",
        "hashCode",
        "value",
    ];
    strings.sort_unstable();
    let sidx = |s: &str| -> u32 {
        u32::try_from(strings.binary_search(&s).expect("string")).expect("u32")
    };

    let mut types = vec![
        "I",
        "LSub;",
        "LTest;",
        "Ldalvik/annotation/Signature;",
        "Ljava/lang/Object;",
        "Lkotlin/coroutines/Continuation;",
    ];
    types.sort_unstable_by_key(|t| sidx(t));
    let tidx = |t: &str| -> u32 {
        u32::try_from(types.iter().position(|&x| x == t).expect("type")).expect("u32")
    };

    // Protos sorted by `(ret_type_idx, params)`:
    // 0: `()I`
    // 1: `(Lkotlin/coroutines/Continuation;)Ljava/lang/Object;`
    let proto_hash_shorty = sidx("I");
    let proto_susp_shorty = sidx("LL");
    let protos: Vec<(u32, u32, Vec<u32>)> = vec![
        (proto_hash_shorty, tidx("I"), vec![]),
        (
            proto_susp_shorty,
            tidx("Ljava/lang/Object;"),
            vec![tidx("Lkotlin/coroutines/Continuation;")],
        ),
    ];

    // Methods sorted by `(class_idx, name_idx, proto_idx)`.
    let mut methods: Vec<(u32, u32, u32)> = vec![
        (tidx("Ljava/lang/Object;"), sidx("hashCode"), 0),
        (tidx("LTest;"), sidx("caller"), 1),
        (tidx("LTest;"), sidx("getAny"), 1),
        (tidx("LTest;"), sidx("getFoo"), 1),
    ];
    methods.sort_unstable();
    let midx = |cls: &str, name: &str| -> u32 {
        let k = (tidx(cls), sidx(name));
        u32::try_from(
            methods
                .iter()
                .position(|&(c, n, _)| (c, n) == k)
                .expect("method"),
        )
        .expect("u32")
    };

    let mut buf = vec![0u8; 112];
    buf[0..8].copy_from_slice(b"dex\n035\0");
    buf[36..40].copy_from_slice(&112u32.to_le_bytes());
    buf[40..44].copy_from_slice(&0x1234_5678u32.to_le_bytes());

    let str_ids_off = buf.len();
    buf.resize(buf.len() + strings.len() * 4, 0);
    let type_ids_off = buf.len();
    for t in &types {
        buf.extend_from_slice(&sidx(t).to_le_bytes());
    }
    let proto_ids_off = buf.len();
    buf.resize(buf.len() + protos.len() * 12, 0);
    let method_ids_off = buf.len();
    for &(c, n, p) in &methods {
        buf.extend_from_slice(&u16::try_from(c).unwrap().to_le_bytes());
        buf.extend_from_slice(&u16::try_from(p).unwrap().to_le_bytes());
        buf.extend_from_slice(&n.to_le_bytes());
    }
    let class_defs_off = buf.len();
    // Two classes: `LSub;` and `LTest;`.
    buf.resize(buf.len() + 2 * 32, 0);

    let data_off = buf.len();

    // String data items.
    let mut str_data_offs = Vec::with_capacity(strings.len());
    for s in &strings {
        str_data_offs.push(u32::try_from(buf.len()).unwrap());
        write_uleb128(&mut buf, u32::try_from(s.len()).unwrap());
        buf.extend_from_slice(s.as_bytes());
        buf.push(0);
    }
    for (i, off) in str_data_offs.iter().enumerate() {
        let p = str_ids_off + i * 4;
        buf[p..p + 4].copy_from_slice(&off.to_le_bytes());
    }

    // Proto type_list (only proto 1 has 1 param).
    align4(&mut buf);
    let susp_params_off = u32::try_from(buf.len()).unwrap();
    buf.extend_from_slice(&1u32.to_le_bytes());
    buf.extend_from_slice(
        &u16::try_from(tidx("Lkotlin/coroutines/Continuation;"))
            .unwrap()
            .to_le_bytes(),
    );
    align4(&mut buf);

    for (i, &(shorty, ret, ref params)) in protos.iter().enumerate() {
        let p = proto_ids_off + i * 12;
        let params_off = if params.is_empty() {
            0
        } else {
            susp_params_off
        };
        buf[p..p + 4].copy_from_slice(&shorty.to_le_bytes());
        buf[p + 4..p + 8].copy_from_slice(&ret.to_le_bytes());
        buf[p + 8..p + 12].copy_from_slice(&params_off.to_le_bytes());
    }

    // Annotation items for `Ldalvik/annotation/Signature;`.
    let write_sig_annot_set = |buf: &mut Vec<u8>, sig_str: &str| -> u32 {
        let item_off = u32::try_from(buf.len()).unwrap();
        buf.push(0x02); // VISIBILITY_SYSTEM
        write_uleb128(buf, tidx("Ldalvik/annotation/Signature;"));
        write_uleb128(buf, 1); // 1 element: "value"
        write_uleb128(buf, sidx("value"));
        buf.push(0x1c); // VALUE_ARRAY
        write_uleb128(buf, 1); // 1 string
        let si = sidx(sig_str);
        assert!(si < 256);
        buf.push(0x17); // VALUE_STRING (1 byte)
        buf.push(u8::try_from(si).unwrap());
        align4(buf);
        let set_off = u32::try_from(buf.len()).unwrap();
        buf.extend_from_slice(&1u32.to_le_bytes());
        buf.extend_from_slice(&item_off.to_le_bytes());
        set_off
    };
    let get_any_set_off = write_sig_annot_set(&mut buf, sig_any);
    let get_foo_set_off = write_sig_annot_set(&mut buf, sig_foo);

    // `annotations_directory_item` for `LTest;`.
    align4(&mut buf);
    let test_annots_dir_off = u32::try_from(buf.len()).unwrap();
    let mut method_annots = vec![
        (midx("LTest;", "getAny"), get_any_set_off),
        (midx("LTest;", "getFoo"), get_foo_set_off),
    ];
    method_annots.sort_unstable_by_key(|&(m, _)| m);
    buf.extend_from_slice(&0u32.to_le_bytes()); // class_annotations_off
    buf.extend_from_slice(&0u32.to_le_bytes()); // fields_size
    buf.extend_from_slice(&2u32.to_le_bytes()); // annotated_methods_size
    buf.extend_from_slice(&0u32.to_le_bytes()); // annotated_parameters_size
    for (m, off) in method_annots {
        buf.extend_from_slice(&m.to_le_bytes());
        buf.extend_from_slice(&off.to_le_bytes());
    }

    // Minimal `code_item` (`const/4 v0, 0; return-object v0`) shared by the 3 static methods.
    align4(&mut buf);
    let code_off = u32::try_from(buf.len()).unwrap();
    buf.extend_from_slice(&2u16.to_le_bytes()); // registers_size
    buf.extend_from_slice(&1u16.to_le_bytes()); // ins_size
    buf.extend_from_slice(&0u16.to_le_bytes()); // outs_size
    buf.extend_from_slice(&0u16.to_le_bytes()); // tries_size
    buf.extend_from_slice(&0u32.to_le_bytes()); // debug_info_off
    buf.extend_from_slice(&2u32.to_le_bytes()); // insns_size
    buf.extend_from_slice(&0x0012u16.to_le_bytes()); // const/4 v0, 0
    buf.extend_from_slice(&0x0011u16.to_le_bytes()); // return-object v0

    // `class_data_item` for `LTest;`: 3 direct methods (`caller`, `getAny`, `getFoo`).
    let test_class_data_off = u32::try_from(buf.len()).unwrap();
    let mut test_direct_ms = vec![
        midx("LTest;", "caller"),
        midx("LTest;", "getAny"),
        midx("LTest;", "getFoo"),
    ];
    test_direct_ms.sort_unstable();
    write_uleb128(&mut buf, 0); // static_fields
    write_uleb128(&mut buf, 0); // instance_fields
    write_uleb128(&mut buf, 3); // direct_methods
    write_uleb128(&mut buf, 0); // virtual_methods
    let mut prev_m = 0u32;
    let access_pub_static = (dexrs_format::access::AccessFlags::PUBLIC
        | dexrs_format::access::AccessFlags::STATIC)
        .bits();
    for m in test_direct_ms {
        write_uleb128(&mut buf, m - prev_m);
        prev_m = m;
        write_uleb128(&mut buf, access_pub_static);
        write_uleb128(&mut buf, code_off);
    }

    // Populate `class_defs`: [0] `LSub;`, [1] `LTest;`.
    let write_class_def =
        |buf: &mut [u8], idx: usize, cls_ty: u32, annots_off: u32, class_data_off: u32| {
            let p = class_defs_off + idx * 32;
            buf[p..p + 4].copy_from_slice(&cls_ty.to_le_bytes());
            buf[p + 4..p + 8].copy_from_slice(&0x0001u32.to_le_bytes()); // PUBLIC
            buf[p + 8..p + 12].copy_from_slice(&tidx("Ljava/lang/Object;").to_le_bytes());
            buf[p + 16..p + 20].copy_from_slice(&u32::MAX.to_le_bytes()); // NO_INDEX source_file
            buf[p + 20..p + 24].copy_from_slice(&annots_off.to_le_bytes());
            buf[p + 24..p + 28].copy_from_slice(&class_data_off.to_le_bytes());
        };
    write_class_def(&mut buf, 0, tidx("LSub;"), 0, 0);
    write_class_def(
        &mut buf,
        1,
        tidx("LTest;"),
        test_annots_dir_off,
        test_class_data_off,
    );

    align4(&mut buf);
    let map_off = u32::try_from(buf.len()).unwrap();
    let map_entries: [(u16, u32, u32); 6] = [
        (0x0000, 1, 0),
        (
            0x0001,
            u32::try_from(strings.len()).unwrap(),
            u32::try_from(str_ids_off).unwrap(),
        ),
        (
            0x0002,
            u32::try_from(types.len()).unwrap(),
            u32::try_from(type_ids_off).unwrap(),
        ),
        (
            0x0003,
            u32::try_from(protos.len()).unwrap(),
            u32::try_from(proto_ids_off).unwrap(),
        ),
        (
            0x0005,
            u32::try_from(methods.len()).unwrap(),
            u32::try_from(method_ids_off).unwrap(),
        ),
        (0x1000, 1, map_off),
    ];
    buf.extend_from_slice(&u32::try_from(map_entries.len()).unwrap().to_le_bytes());
    for (ty, size, off) in map_entries {
        buf.extend_from_slice(&ty.to_le_bytes());
        buf.extend_from_slice(&0u16.to_le_bytes());
        buf.extend_from_slice(&size.to_le_bytes());
        buf.extend_from_slice(&off.to_le_bytes());
    }

    let file_size = u32::try_from(buf.len()).unwrap();
    let data_size = file_size - u32::try_from(data_off).unwrap();
    buf[32..36].copy_from_slice(&file_size.to_le_bytes());
    buf[52..56].copy_from_slice(&map_off.to_le_bytes());
    buf[56..60].copy_from_slice(&u32::try_from(strings.len()).unwrap().to_le_bytes());
    buf[60..64].copy_from_slice(&u32::try_from(str_ids_off).unwrap().to_le_bytes());
    buf[64..68].copy_from_slice(&u32::try_from(types.len()).unwrap().to_le_bytes());
    buf[68..72].copy_from_slice(&u32::try_from(type_ids_off).unwrap().to_le_bytes());
    buf[72..76].copy_from_slice(&u32::try_from(protos.len()).unwrap().to_le_bytes());
    buf[76..80].copy_from_slice(&u32::try_from(proto_ids_off).unwrap().to_le_bytes());
    buf[88..92].copy_from_slice(&u32::try_from(methods.len()).unwrap().to_le_bytes());
    buf[92..96].copy_from_slice(&u32::try_from(method_ids_off).unwrap().to_le_bytes());
    buf[96..100].copy_from_slice(&2u32.to_le_bytes());
    buf[100..104].copy_from_slice(&u32::try_from(class_defs_off).unwrap().to_le_bytes());
    buf[104..108].copy_from_slice(&data_size.to_le_bytes());
    buf[108..112].copy_from_slice(&u32::try_from(data_off).unwrap().to_le_bytes());

    let mut a: u32 = 1;
    let mut b_sum: u32 = 0;
    for &byte in &buf[12..] {
        a = (a + u32::from(byte)) % 65_521;
        b_sum = (b_sum + a) % 65_521;
    }
    let adler = (b_sum << 16) | a;
    buf[8..12].copy_from_slice(&adler.to_le_bytes());
    buf
}

#[test]
fn coroutine_neg_6_suspend_return_cast_requires_declared_return_type() {
    use dexrs_ast::{
        Body, ClassAst, JParam, KCall, KFlags, KModifiers, KotlinFunDecl, LocalDecl, LocalId,
        MethodKind,
    };
    use dexrs_ir::MethodMeta;

    let bytes = build_suspend_return_cast_dex();
    let dex = dexrs_format::Dex::open(&bytes).expect("open minimal suspend dex");
    let mut program = Program::new();
    program
        .set_framework(embedded_framework())
        .expect("framework");
    program
        .add_dex("test.dex", dex, Role::Primary)
        .expect("add_dex");
    program.finish().expect("finish");

    let lift_none = |_: MethodId| None;
    let kp = dexrs_kotlin::plan(
        &program,
        &KotlinOptions::default(),
        &lift_none,
        &mut Fuel::new(500_000),
    );

    let symbols = program.symbols();
    let test_ty = symbols.lookup_type("LTest;").expect("LTest;");
    let sub_ty = symbols.lookup_type("LSub;").expect("LSub;");
    let obj_ty = program.object_type();
    let cont_ty = symbols
        .lookup_type("Lkotlin/coroutines/Continuation;")
        .expect("Continuation");
    let test_cls = program.class(test_ty).expect("LTest; def");
    let test_cid = test_cls.id;
    let caller_mid = find_method(&program, "LTest;->caller(");
    let get_any_mid = find_method(&program, "LTest;->getAny(");
    let get_foo_mid = find_method(&program, "LTest;->getFoo(");
    let int_ty = symbols.lookup_type("I").expect("I");
    let hash_proto = symbols.lookup_proto(int_ty, &[]).expect("()I");
    let hash_code_mid = symbols
        .lookup_method(obj_ty, "hashCode", hash_proto)
        .expect("Object.hashCode");

    let build_ref_ir = |callee: MethodId| -> MethodIr {
        let mut b = IrBuilder::new(caller_mid, MethodMeta::default());
        let entry = b.new_block(CodeUnit(0));
        b.set_entry(entry);
        let cont = b.new_param(TypeHint::Exact(cont_ty));
        let raw = b.new_value(TypeHint::Exact(obj_ty));
        let call_args = b.operands(&[cont]);
        b.push_inst(
            entry,
            Op::Invoke {
                dst: Some(raw),
                kind: InvokeKind::Static,
                target: InvokeTarget::Method(callee),
                args: call_args,
            },
            CodeUnit(0),
        );
        let casted = b.new_value(TypeHint::Exact(sub_ty));
        b.push_inst(
            entry,
            Op::CheckCast {
                dst: casted,
                obj: raw,
                ty: sub_ty,
            },
            CodeUnit(4),
        );
        let h_args = b.operands(&[casted]);
        let h_res = b.new_value(TypeHint::Int32);
        b.push_inst(
            entry,
            Op::Invoke {
                dst: Some(h_res),
                kind: InvokeKind::Virtual,
                target: InvokeTarget::Method(hash_code_mid),
                args: h_args,
            },
            CodeUnit(6),
        );
        b.set_term(entry, Terminator::Return(Some(casted)), Some(CodeUnit(10)));
        b.finish().expect("finish ref ir")
    };

    let build_unit = |callee: MethodId, explicit_cast: bool| -> UnitAst {
        let kcall_expr = Expr::new(
            ExprKind::KCall(Box::new(KCall {
                recv: None,
                target: callee,
                kind: InvokeKind::Static,
                args: Vec::new(),
                suspend: true,
                composable: false,
                default: None,
            })),
            // Even when `as Sub` is dropped, unprinted `expr.ty` may still say `Sub`.
            JType::class(sub_ty),
            None,
        );
        let init_expr = if explicit_cast {
            Expr::new(
                ExprKind::Cast {
                    ty: JType::class(sub_ty),
                    e: Box::new(kcall_expr),
                },
                JType::class(sub_ty),
                None,
            )
        } else {
            kcall_expr
        };
        let x_local = LocalId(0);
        let cont_local = LocalId(1);
        let stmts = vec![
            Stmt::Declare {
                local: x_local,
                init: Some(init_expr),
            },
            Stmt::Expr(Expr::new(
                ExprKind::Call {
                    recv: Some(Box::new(Expr::new(
                        ExprKind::Local(x_local),
                        JType::class(sub_ty),
                        None,
                    ))),
                    target: InvokeTarget::Method(hash_code_mid),
                    kind: InvokeKind::Virtual,
                    args: Vec::new(),
                    type_args: Vec::new(),
                },
                JType::Prim(dexrs_model::Prim::Int),
                None,
            )),
            Stmt::Return(Some(Expr::new(
                ExprKind::Local(x_local),
                JType::class(sub_ty),
                None,
            ))),
        ];
        let locals = vec![
            LocalDecl::var(JType::class(sub_ty)),
            LocalDecl::param(JType::class(cont_ty)),
        ];
        let mut method = MethodAst::new(
            caller_mid,
            MethodKind::Static,
            dexrs_format::access::AccessFlags::PUBLIC | dexrs_format::access::AccessFlags::STATIC,
            JType::class(obj_ty),
        );
        method.params = vec![JParam {
            local: cont_local,
            annotations: Vec::new(),
        }];
        method.body = Body { stmts, locals };
        method.kotlin = Some(Box::new(KotlinFunDecl {
            name: "caller".into(),
            modifiers: KModifiers {
                flags: KFlags::SUSPEND,
                ..KModifiers::PUBLIC_FINAL
            },
            type_params: Vec::new(),
            receiver: None,
            receiver_local: None,
            params: Vec::new(),
            ret: KType::not_null(JType::class(sub_ty)),
        }));
        let mut cls = ClassAst::new(test_cid, test_ty, dexrs_format::access::AccessFlags::PUBLIC);
        cls.superclass = Some(JType::class(obj_ty));
        cls.members = vec![MemberAst::Method(method)];
        UnitAst::new(test_cid, vec![cls])
    };

    let invs = BTreeMap::new();

    // 1. Positive: genuine `suspend fun getFoo(): Sub` return erasure cast is accepted without
    //    requiring an explicit `as Sub` in the AST.
    let unit_foo = build_unit(get_foo_mid, false);
    let ref_foo = build_ref_ir(get_foo_mid);
    let ref_fn_foo = |m: MethodId| (m == caller_mid).then(|| ref_foo.clone());
    let verdict_foo = run_verify_with_ref(&program, &unit_foo, &kp, &invs, &ref_fn_foo, caller_mid);
    assert!(
        matches!(verdict_foo, Verdict::Accepted | Verdict::AcceptedCanonical),
        "genuine suspend fun getFoo(): Sub return erasure cast must be accepted, got {verdict_foo:?}"
    );

    // 2. Negative: dropping `as Sub` on `suspend fun getAny(): Any` MUST be rejected even when
    //    unprinted `expr.ty` is `Sub`.
    let unit_any_dropped = build_unit(get_any_mid, false);
    let ref_any = build_ref_ir(get_any_mid);
    let ref_fn_any = |m: MethodId| (m == caller_mid).then(|| ref_any.clone());
    let verdict_any_dropped = run_verify_with_ref(
        &program,
        &unit_any_dropped,
        &kp,
        &invs,
        &ref_fn_any,
        caller_mid,
    );
    assert!(
        matches!(verdict_any_dropped, Verdict::Rejected(_)),
        "dropping `as Sub` on `suspend fun getAny(): Any` must be REJECTED, got {verdict_any_dropped:?}"
    );

    // 3. Sanity: keeping explicit `as Sub` on `suspend fun getAny(): Any` IS accepted.
    let unit_any_cast = build_unit(get_any_mid, true);
    let verdict_any_cast = run_verify_with_ref(
        &program,
        &unit_any_cast,
        &kp,
        &invs,
        &ref_fn_any,
        caller_mid,
    );
    assert!(
        matches!(
            verdict_any_cast,
            Verdict::Accepted | Verdict::AcceptedCanonical
        ),
        "explicit `as Sub` on `suspend fun getAny(): Any` must be accepted, got {verdict_any_cast:?}"
    );
}

// ===========================================================================
// Accessor tests (`docs/VERIFY.md` §3.9)
// ===========================================================================

/// An accessor's reference IR: `body` pushes the instructions and returns the result.
fn accessor_ir(
    program: &Program<'_>,
    mid: MethodId,
    body: impl FnOnce(&mut IrBuilder, BlockId, &[dexrs_ir::ValueId]) -> Option<dexrs_ir::ValueId>,
) -> MethodIr {
    let lifted = lift_ref(program, mid).expect("accessor IR");
    let symbols = program.symbols();
    let proto = symbols.get_method(mid).expect("method").proto;
    let mut b = IrBuilder::new(mid, lifted.meta);
    let entry = b.new_block(CodeUnit(0));
    b.set_entry(entry);
    let params: Vec<_> = (symbols.get_proto(proto).expect("proto").params.iter())
        .map(|&t| b.new_param(TypeHint::Exact(t)))
        .collect();
    let ret = body(&mut b, entry, &params);
    b.set_term(entry, Terminator::Return(ret), Some(CodeUnit(9)));
    b.finish().expect("accessor IR")
}

#[test]
fn accessor_expansion_past_an_effectful_initialiser_stays_exact() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/accessors/accessors.dex");
    let artifact = Artifact::open(&path).expect("open accessors.dex");
    let entries = artifact.dex_entries().expect("entries");
    let program = load_program(&entries, embedded_framework());
    let (unit, store, kp) = decompile_unit_for(&program, &[], "Owner$Peer;->store(");
    let find = |s: &str| find_method(&program, s);
    let (load, call) = (find("Owner$Peer;->load("), find("Owner$Peer;->call("));
    let (set_first, join) = (find("->access$setFirst$p("), find("->access$join("));
    let invs = BTreeMap::new();

    // As compiled: `Owner.<clinit>` prints, and the three accessor calls are still accepted.
    let lift = |m: MethodId| lift_ref(&program, m);
    for mid in [store, load, call, find("Owner;->reset(")] {
        let verdict = run_verify_with_ref(&program, &unit, &kp, &invs, &lift, mid);
        assert_eq!(verdict, Verdict::Accepted, "{mid:?}");
    }
    // The file's functions: a `vararg` of a primitive, a generic result unboxed through
    // `Number`, and a loop at the entry.
    for name in ["AccessorsKt;->total(", "AccessorsKt;->spin("] {
        let (unit, mid, kp) = decompile_unit_for(&program, &[], name);
        let verdict = run_verify_with_ref(&program, &unit, &kp, &invs, &lift, mid);
        assert_eq!(verdict, Verdict::Accepted, "{name}");
    }

    let owner = program
        .symbols()
        .lookup_type("Lfx/accessors/Owner;")
        .expect("Owner");
    let field = |name: &str| {
        let str_ty = program.symbols().lookup_type("Ljava/lang/String;").unwrap();
        let f = program.symbols().lookup_field(owner, name, str_ty);
        f.expect("field")
    };
    let put = |b: &mut IrBuilder, at: BlockId, p: &[dexrs_ir::ValueId], name: &str, pc: u32| {
        b.push_inst(
            at,
            Op::InstancePut {
                kind: dexrs_ir::ElemKind::Object,
                obj: p[0],
                field: field(name),
                value: p[1],
            },
            CodeUnit(pc),
        );
    };
    let ready = find("->ready(");
    let run_ready = |b: &mut IrBuilder, at: BlockId, pc: u32| {
        let args = b.operands(&[]);
        b.push_inst(
            at,
            Op::Invoke {
                dst: None,
                kind: InvokeKind::Static,
                target: InvokeTarget::Method(ready),
                args,
            },
            CodeUnit(pc),
        );
    };
    let owner_join = match lift_ref(&program, join).expect("join").insts[0].op {
        Op::Invoke { target, .. } => target,
        ref op => panic!("access$join is no forwarder: {op:?}"),
    };

    // The printed code stays the same; the accessor it stands for does something else.
    let string = |b: &mut IrBuilder| b.new_value(TypeHint::Ref);
    let wrong: [(&str, MethodId, MethodId, MethodIr); 5] = [
        (
            "writes another field",
            store,
            set_first,
            accessor_ir(&program, set_first, |b, e, p| {
                put(b, e, p, "second", 0);
                None
            }),
        ),
        (
            "writes two fields",
            store,
            set_first,
            accessor_ir(&program, set_first, |b, e, p| {
                put(b, e, p, "first", 0);
                put(b, e, p, "second", 2);
                None
            }),
        ),
        (
            "has an effect before the write",
            store,
            set_first,
            accessor_ir(&program, set_first, |b, e, p| {
                run_ready(b, e, 0);
                put(b, e, p, "first", 3);
                None
            }),
        ),
        (
            "has an effect after the write",
            store,
            set_first,
            accessor_ir(&program, set_first, |b, e, p| {
                put(b, e, p, "first", 0);
                run_ready(b, e, 2);
                None
            }),
        ),
        (
            "swaps its arguments",
            call,
            join,
            accessor_ir(&program, join, |b, e, p| {
                let dst = string(b);
                let args = b.operands(&[p[0], p[2], p[1]]);
                b.push_inst(
                    e,
                    Op::Invoke {
                        dst: Some(dst),
                        kind: InvokeKind::Direct,
                        target: owner_join,
                        args,
                    },
                    CodeUnit(0),
                );
                Some(dst)
            }),
        ),
    ];
    for (what, caller, accessor, ir) in wrong {
        let reference = |m: MethodId| {
            if m == accessor {
                Some(ir.clone())
            } else {
                lift_ref(&program, m)
            }
        };
        let verdict = run_verify_with_ref(&program, &unit, &kp, &invs, &reference, caller);
        assert!(
            matches!(verdict, Verdict::Rejected(_)),
            "an accessor that {what} must be rejected, got {verdict:?}"
        );
    }
}

#[test]
fn a_prologue_constant_the_body_uses_stays_that_constant() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/accessors/accessors.dex");
    let artifact = Artifact::open(&path).expect("open accessors.dex");
    let entries = artifact.dex_entries().expect("entries");
    let program = load_program(&entries, embedded_framework());
    let (mut unit, mid, kp) = decompile_unit_for(&program, &[], "AccessorsKt;->spin(");
    // `return "done"`, the constant counted to the deleted prologue, as where d8 loads it above
    // a coroutine's state machine.
    let ir = lift_ref(&program, mid).expect("ir");
    let done = (ir.insts.iter())
        .position(|i| {
            let Op::Const { dst, .. } = i.op else {
                return false;
            };
            (ir.blocks.iter()).any(|b| b.term == Terminator::Return(Some(dst)))
        })
        .expect("the returned constant");
    let mut invs = BTreeMap::new();
    invs.insert(
        mid,
        Inversion {
            deleted_blocks: Vec::new(),
            deleted_edges: Vec::new(),
            deleted_insts: vec![(InstId(done as u32), DeletedRole::Prologue)],
            remap: empty_remap(&program, mid),
        },
    );
    let lift = |m: MethodId| lift_ref(&program, m);
    let verdict = run_verify_with_ref(&program, &unit, &kp, &invs, &lift, mid);
    assert_eq!(verdict, Verdict::AcceptedCanonical);

    let Some(Stmt::Return(Some(e))) = method_mut(&mut unit, mid).body.stmts.last_mut() else {
        panic!("spin ends in a return");
    };
    e.kind = ExprKind::Lit(Literal::Str("gone".into()));
    let verdict = run_verify_with_ref(&program, &unit, &kp, &invs, &lift, mid);
    assert!(matches!(verdict, Verdict::Rejected(_)), "got {verdict:?}");
}
