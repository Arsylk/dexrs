//! Stage K4 coroutine inversion and recovery tests (`docs/KOTLIN.md` §3.1, §4.2, §6.2;
//! `docs/VERIFY.md` §6.1).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::print_stdout,
    clippy::print_stderr
)]

use super::common;

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::path::PathBuf;

use dexrs_idioms::UnitId;
use dexrs_ir::{BlockId, EdgeKind, Fuel, MethodIr};
use dexrs_kotlin::{
    Construct, DeletedRole, Inversion, KotlinOptions, KotlinStage, PlanCx, invert, kir_of,
    languages, plan,
};
use dexrs_model::{ClassId, MethodId};

use common::plan_util;

/// `100 * n / d` as a percentage (`d` taken as at least 1), without lossy `usize` casts.
fn pct(n: usize, d: usize) -> f64 {
    let n = f64::from(u32::try_from(n).unwrap_or(u32::MAX));
    let d = f64::from(u32::try_from(d.max(1)).unwrap_or(u32::MAX));
    100.0 * n / d
}

fn stdlib_jar() -> PathBuf {
    PathBuf::from("/opt/github/jadx/jadx-cli/build/install/jadx/lib/kotlin-stdlib-2.4.21.jar")
}

fn coroutines_jar() -> PathBuf {
    PathBuf::from(
        "/opt/github/jadx/jadx-cli/build/install/jadx/lib/kotlinx-coroutines-core-jvm-1.10.2.jar",
    )
}

fn edge_key(edge: EdgeKind) -> (u8, i64) {
    match edge {
        EdgeKind::Fallthrough => (0, 0),
        EdgeKind::Jump => (1, 0),
        EdgeKind::IfTrue => (2, 0),
        EdgeKind::IfFalse => (3, 0),
        EdgeKind::Switch(k) => (4, k as i64),
        EdgeKind::SwitchDefault => (5, 0),
        EdgeKind::Catch(None) => (6, -1),
        EdgeKind::Catch(Some(t)) => (6, t.0 as i64),
    }
}

/// Independently verifies `docs/VERIFY.md` §6.1 check 1: with `inv.deleted_edges` removed from
/// `ir_of`, the blocks unreachable from `ir_of.entry` are EXACTLY `inv.deleted_blocks`.
fn assert_verify_6_1_unreachability(ir_of: &MethodIr, inv: &Inversion, label: &str) {
    let del_edges: BTreeSet<(BlockId, (u8, i64))> = inv
        .deleted_edges
        .iter()
        .map(|&(b, e)| (b, edge_key(e)))
        .collect();
    let mut reachable: BTreeSet<BlockId> = BTreeSet::new();
    let mut q = VecDeque::new();
    q.push_back(ir_of.entry);
    while let Some(b) = q.pop_front() {
        if !reachable.insert(b) {
            continue;
        }
        if let Some(blk) = ir_of.block(b) {
            for s in &blk.succs {
                if !del_edges.contains(&(b, edge_key(s.edge))) {
                    q.push_back(s.block);
                }
            }
        }
    }
    let computed_unreach: BTreeSet<BlockId> = (0..ir_of.blocks.len())
        .map(|i| BlockId(i as u32))
        .filter(|b| !reachable.contains(b))
        .collect();
    let recorded: BTreeSet<BlockId> = inv.deleted_blocks.iter().copied().collect();
    assert_eq!(
        computed_unreach, recorded,
        "{label}: VERIFY §6.1 unreachability mismatch"
    );
    // Every deleted_inst must lie in a remaining block (not in deleted_blocks).
    for &(iid, _role) in &inv.deleted_insts {
        let inst = ir_of.inst(iid).expect("deleted_inst in range");
        assert!(
            !recorded.contains(&inst.block),
            "{label}: deleted_inst {iid:?} is inside deleted block {:?}",
            inst.block
        );
    }
}

struct FixtureReport {
    total_machines: usize,
    inverted_machines: usize,
    refusals: Vec<(String, String)>,
    verify_failed: usize,
    units_total: u64,
    units_kotlin: u64,
    unit_reasons: Vec<(String, Vec<String>)>,
}

fn measure_fixture(
    dex_name: &str,
    libs: Vec<PathBuf>,
    filter_prefix: Option<&str>,
) -> FixtureReport {
    let path = plan_util::fixtures_dir().join("dex").join(dex_name);
    let opts = KotlinOptions {
        libraries: libs,
        ..KotlinOptions::default()
    };

    plan_util::with_program(&path, |program| {
        let unit_plan = plan_util::build_units(program);
        let mut fuel = Fuel::new(opts.budgets.plan);
        let lift = |m| plan_util::lift_method(program, m);
        let kp = plan(program, &opts, &lift, &mut fuel);
        let ku = languages(&kp, program, unit_plan.units(), None, &lift, &mut fuel);

        let langs = |u: UnitId| ku.is_kotlin_unit(u);
        let unit_of = |c: ClassId| unit_plan.unit_of(c);
        let symbols = program.symbols();

        let mut total_machines = 0usize;
        let mut inverted_machines = 0usize;
        let mut refusals = Vec::new();
        let mut verify_failed = 0usize;

        for (&cid, mc) in kp.facts().machines() {
            let def = program.get_class_by_id(cid).unwrap();
            let desc = symbols.type_desc(def.ty);
            if let Some(pfx) = filter_prefix {
                if !desc.starts_with(pfx) {
                    continue;
                }
            }
            total_machines += 1;

            // Test inversion on the target method (owner function for Continuation, invokeSuspend
            // for SuspendLambda) assuming all units are Kotlin (isolating machine inversion from
            // cross-unit fallbacks).
            let all_kt = |_: UnitId| true;
            let cx = PlanCx::new(
                program,
                &kp,
                &all_kt,
                &unit_of,
                None,
                &lift,
                Fuel::new(opts.budgets.method),
            );
            let target_m: Option<MethodId> = if mc.kind.is_suspend_lambda() {
                let obj = program.object_type();
                let cands: Vec<MethodId> = def
                    .methods
                    .iter()
                    .filter(|m| {
                        !m.access.is_static()
                            && !m.access.is_abstract()
                            && !m.access.is_bridge()
                            && m.code.is_some()
                            && symbols
                                .get_method(m.id)
                                .and_then(|s| symbols.get_proto(s.proto))
                                .is_some_and(|p| p.params.as_ref() == [obj] && p.ret == obj)
                    })
                    .map(|m| m.id)
                    .collect();
                cands
                    .iter()
                    .copied()
                    .find(|&m| symbols.get_string(symbols.method(m).name) == Some("invokeSuspend"))
                    .or_else(|| cands.last().copied())
            } else {
                mc.owner_function
            };

            let Some(m) = target_m else {
                refusals.push((desc.to_owned(), "no target method".to_owned()));
                continue;
            };
            let Some(ir) = lift(m) else {
                refusals.push((desc.to_owned(), "cannot lift".to_owned()));
                continue;
            };
            match invert(&ir, &cx) {
                Ok(Some((new_ir, inv))) => {
                    if let Err(ve) = dexrs_ir::verify_with(&new_ir, symbols) {
                        verify_failed += 1;
                        refusals.push((desc.to_owned(), format!("verify_with failed: {ve}")));
                    } else {
                        assert_verify_6_1_unreachability(&ir, &inv, desc);
                        inverted_machines += 1;
                    }
                }
                Ok(None) => {
                    refusals.push((desc.to_owned(), "invert returned Ok(None)".to_owned()));
                }
                Err(r) => {
                    refusals.push((desc.to_owned(), r.as_str().to_owned()));
                }
            }
        }

        // Also check `kir_of` never fails verification on any method of the fixture.
        for class in program.classes() {
            for m in &class.methods {
                if let Some(ir) = lift(m.id) {
                    let cx = PlanCx::new(
                        program,
                        &kp,
                        &langs,
                        &unit_of,
                        None,
                        &lift,
                        Fuel::new(opts.budgets.method),
                    );
                    let k = kir_of(&ir, &cx);
                    assert!(
                        !k.verify_failed,
                        "{dex_name}: kir_of verify_failed on {}",
                        symbols.method_descriptor(m.id)
                    );
                }
            }
        }

        let counts = ku.counts();
        let mut unit_reasons = Vec::new();
        for (i, u) in unit_plan.units().iter().enumerate() {
            let uid = UnitId(i as u32);
            if let Some(lang) = ku.language(uid) {
                if !lang.kotlin {
                    let top_desc = program
                        .get_class_by_id(u.top())
                        .map_or("?", |d| symbols.type_desc(d.ty));
                    unit_reasons.push((
                        top_desc.to_owned(),
                        lang.reasons.iter().map(|r| r.as_str().to_owned()).collect(),
                    ));
                }
            }
        }

        FixtureReport {
            total_machines,
            inverted_machines,
            refusals,
            verify_failed,
            units_total: counts.units,
            units_kotlin: counts.kotlin,
            unit_reasons,
        }
    })
}

#[test]
fn coroutines_d8_and_r8_invert_at_least_90_percent() {
    let libs = vec![stdlib_jar()];
    for dex in ["kotlin-coroutines.dex", "kotlin-coroutines.r8.dex"] {
        let rep = measure_fixture(dex, libs.clone(), None);
        println!(
            "{dex}: inverted {}/{} ({:.1}%), verify_failed={}, units={}/{} kt, refusals={:?}, java_units={:?}",
            rep.inverted_machines,
            rep.total_machines,
            pct(rep.inverted_machines, rep.total_machines),
            rep.verify_failed,
            rep.units_kotlin,
            rep.units_total,
            rep.refusals,
            rep.unit_reasons,
        );
        assert_eq!(rep.verify_failed, 0, "{dex}: verify_with failed");
        assert!(rep.total_machines >= 10, "{dex}: expected >= 10 machines");
        assert!(
            rep.inverted_machines * 10 >= rep.total_machines * 9,
            "{dex}: inverted {}/{} < 90%; refusals={:?}",
            rep.inverted_machines,
            rep.total_machines,
            rep.refusals
        );
    }
}

#[test]
fn coroutinesx_d8_and_r8_invert_at_least_90_percent() {
    let libs = vec![stdlib_jar(), coroutines_jar()];
    for dex in ["kotlin-coroutinesx.dex", "kotlin-coroutinesx.r8.dex"] {
        let rep = measure_fixture(dex, libs.clone(), None);
        println!(
            "{dex}: inverted {}/{} ({:.1}%), verify_failed={}, units={}/{} kt, refusals={:?}, java_units={:?}",
            rep.inverted_machines,
            rep.total_machines,
            pct(rep.inverted_machines, rep.total_machines),
            rep.verify_failed,
            rep.units_kotlin,
            rep.units_total,
            rep.refusals,
            rep.unit_reasons,
        );
        assert_eq!(rep.verify_failed, 0, "{dex}: verify_with failed");
        assert!(rep.total_machines >= 15, "{dex}: expected >= 15 machines");
        assert!(
            rep.inverted_machines * 10 >= rep.total_machines * 9,
            "{dex}: inverted {}/{} < 90%; refusals={:?}",
            rep.inverted_machines,
            rep.total_machines,
            rep.refusals
        );
    }
}

#[test]
fn coroutines_r8o_and_coroutinesx_r8o_report_and_helpers() {
    for dex in ["kotlin-coroutines.r8o.dex", "kotlin-coroutinesx.r8o.dex"] {
        let rep = measure_fixture(dex, Vec::new(), None);
        println!(
            "{dex}: inverted {}/{} ({:.1}%), verify_failed={}, units={}/{} kt, refusals={:?}",
            rep.inverted_machines,
            rep.total_machines,
            pct(rep.inverted_machines, rep.total_machines),
            rep.verify_failed,
            rep.units_kotlin,
            rep.units_total,
            rep.refusals,
        );
        assert_eq!(rep.verify_failed, 0, "{dex}: verify_with failed");
    }

    // Verify helper resolution on `kotlin-coroutines.r8o.dex` (KOTLIN §9):
    // `SafeContinuation` -> `Lr0;`, `Continuation.getContext` -> `Lc;->b()Lt;`,
    // `getOrThrow`/`intercepted`/`probeCoroutineSuspended` inlined/removed by R8 9.5.28 -> None.
    let path = plan_util::fixtures_dir().join("dex/kotlin-coroutines.r8o.dex");
    let opts = KotlinOptions::default();
    plan_util::with_program(&path, |program| {
        let mut fuel = Fuel::new(opts.budgets.plan);
        let lift = |m| plan_util::lift_method(program, m);
        let kp = plan(program, &opts, &lift, &mut fuel);
        let rt = kp.runtime();
        let s = program.symbols();
        let sc = rt.safe_continuation().map(|t| s.type_desc(t));
        let ctx_getters: Vec<String> = rt
            .continuation_context_getters()
            .iter()
            .map(|&m| s.method_descriptor(m))
            .collect();
        println!(
            "coroutines.r8o helpers: safe_cont={sc:?}, getOrThrow={:?}, intercepted={:?}, probe={:?}, ctx_getters={ctx_getters:?}",
            rt.safe_continuation_get_or_throw(),
            rt.intercepted(),
            rt.probe_coroutine_suspended(),
        );
        assert_eq!(sc, Some("Lr0;"));
        assert!(!ctx_getters.is_empty());
        assert!(rt.safe_continuation_get_or_throw().is_none());
        assert!(rt.intercepted().is_none());
        assert!(rt.probe_coroutine_suspended().is_none());
    });
}

#[test]
fn coroutines_without_kotlin_lib_refuses_library_callees_e6() {
    // Without `--kotlin-lib`, `CoroutinesKt$countdown$1` calls `SequenceScope.yield` (no metadata)
    // and must be refused by E6 with `coroutine: library callee without metadata`.
    let path = plan_util::fixtures_dir().join("dex/kotlin-coroutines.dex");
    let opts = KotlinOptions::default();
    plan_util::with_program(&path, |program| {
        let unit_plan = plan_util::build_units(program);
        let mut fuel = Fuel::new(opts.budgets.plan);
        let lift = |m| plan_util::lift_method(program, m);
        let kp = plan(program, &opts, &lift, &mut fuel);
        let ku = languages(&kp, program, unit_plan.units(), None, &lift, &mut fuel);
        assert!(
            ku.owner_counts()
                .iter()
                .any(|(o, _)| o.contains(KotlinStage::K4)),
            "without --kotlin-lib, stdlib suspend calls must fail E6 under K4"
        );
        let has_lib_refusal = (0..unit_plan.units().len()).any(|i| {
            ku.language(UnitId(i as u32)).is_some_and(|l| {
                l.reasons
                    .iter()
                    .any(|r| r.as_str() == "coroutine: library callee without metadata")
            })
        });
        assert!(
            has_lib_refusal,
            "expected 'coroutine: library callee without metadata' refusal"
        );
    });
}

#[test]
fn coroutines_d8_specific_rules_inverted_with_exact_roles() {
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
        let all_kt = |_: UnitId| true;
        let unit_of = |c: ClassId| unit_plan.unit_of(c);
        let symbols = program.symbols();

        // Check `twoSteps`, `loop`, `guarded`, `applySuspend`, `Fetcher.both`, `Fetcher.fetch`,
        // `Fetcher.plusFetched` all invert and pass `verify_with`.
        for (cls_desc, mname) in [
            ("Lfx/kotlin/coroutines/CoroutinesKt;", "twoSteps"),
            ("Lfx/kotlin/coroutines/CoroutinesKt;", "loop"),
            ("Lfx/kotlin/coroutines/CoroutinesKt;", "guarded"),
            ("Lfx/kotlin/coroutines/CoroutinesKt;", "applySuspend"),
            ("Lfx/kotlin/coroutines/Fetcher;", "fetch"),
            ("Lfx/kotlin/coroutines/Fetcher;", "plusFetched"),
            ("Lfx/kotlin/coroutines/Fetcher;", "both"),
        ] {
            let ty = symbols.lookup_type(cls_desc).unwrap();
            let cdef = program.class(ty).unwrap();
            let mdef = cdef
                .methods
                .iter()
                .find(|m| symbols.get_string(symbols.method(m.id).name) == Some(mname))
                .unwrap();
            let ir = lift(mdef.id).unwrap();
            let cx = PlanCx::new(
                program,
                &kp,
                &all_kt,
                &unit_of,
                None,
                &lift,
                Fuel::new(opts.budgets.method),
            );
            let (new_ir, inv) = invert(&ir, &cx)
                .unwrap_or_else(|e| panic!("{cls_desc}->{mname} refused: {e}"))
                .unwrap_or_else(|| panic!("{cls_desc}->{mname} returned None"));
            dexrs_ir::verify_with(&new_ir, symbols)
                .unwrap_or_else(|e| panic!("{cls_desc}->{mname} verify_with: {e}"));
            assert_verify_6_1_unreachability(&ir, &inv, mname);
            assert!(
                inv.deleted_insts
                    .iter()
                    .any(|&(_, r)| r == DeletedRole::Prologue),
                "{mname}: expected Prologue deletions"
            );
            assert!(
                inv.deleted_insts
                    .iter()
                    .any(|&(_, r)| r == DeletedRole::LabelRead),
                "{mname}: expected LabelRead deletion"
            );
            assert!(
                inv.deleted_insts
                    .iter()
                    .any(|&(_, r)| r == DeletedRole::LabelStore),
                "{mname}: expected LabelStore deletion"
            );
        }

        // Check `immediate` (suspend function without points) returns Ok(None).
        let kt_ty = symbols
            .lookup_type("Lfx/kotlin/coroutines/CoroutinesKt;")
            .unwrap();
        let kt_def = program.class(kt_ty).unwrap();
        let imm = kt_def
            .methods
            .iter()
            .find(|m| symbols.get_string(symbols.method(m.id).name) == Some("immediate"))
            .unwrap();
        let imm_ir = lift(imm.id).unwrap();
        let cx = PlanCx::new(
            program,
            &kp,
            &all_kt,
            &unit_of,
            None,
            &lift,
            Fuel::new(opts.budgets.method),
        );
        assert!(
            invert(&imm_ir, &cx).unwrap().is_none(),
            "immediate (no suspension points) should leave IR unchanged"
        );

        // Check `CoroutinesKt$viaLambda$2` (suspend lambda with pre-dispatch param read + self-spill)
        // records `DeletedRole::ParamFieldStore`!
        let lam_ty = symbols
            .lookup_type("Lfx/kotlin/coroutines/CoroutinesKt$viaLambda$2;")
            .unwrap();
        let lam_def = program.class(lam_ty).unwrap();
        let inv_m = lam_def
            .methods
            .iter()
            .find(|m| symbols.get_string(symbols.method(m.id).name) == Some("invokeSuspend"))
            .unwrap();
        let lam_ir = lift(inv_m.id).unwrap();
        let (new_lam_ir, lam_inv) = invert(&lam_ir, &cx)
            .expect("viaLambda$2 should invert")
            .expect("viaLambda$2 should be Some");
        dexrs_ir::verify_with(&new_lam_ir, symbols).expect("viaLambda$2 verify_with");
        assert_verify_6_1_unreachability(&lam_ir, &lam_inv, "viaLambda$2");
        assert!(
            lam_inv
                .deleted_insts
                .iter()
                .any(|&(_, r)| r == DeletedRole::ParamFieldStore),
            "viaLambda$2 should delete kotlinc 2.4.21 param self-spill with ParamFieldStore"
        );

        // Check `CoroutinesKt$fibonacci$1` (RestrictedSuspendLambda) and `CoroutinesKt$countdown$1`
        // both invert and pass `verify_with` + VERIFY §6.1.
        for r_desc in [
            "Lfx/kotlin/coroutines/CoroutinesKt$fibonacci$1;",
            "Lfx/kotlin/coroutines/CoroutinesKt$evensThenOdds$1;",
            "Lfx/kotlin/coroutines/CoroutinesKt$countdown$1;",
        ] {
            let rty = symbols.lookup_type(r_desc).unwrap();
            let rdef = program.class(rty).unwrap();
            let rinv = rdef
                .methods
                .iter()
                .find(|m| symbols.get_string(symbols.method(m.id).name) == Some("invokeSuspend"))
                .unwrap();
            let rir = lift(rinv.id).unwrap();
            let (new_rir, r_inversion) = invert(&rir, &cx)
                .unwrap_or_else(|e| panic!("{r_desc} refused: {e}"))
                .unwrap_or_else(|| panic!("{r_desc} returned None"));
            dexrs_ir::verify_with(&new_rir, symbols)
                .unwrap_or_else(|e| panic!("{r_desc} verify_with: {e}"));
            assert_verify_6_1_unreachability(&rir, &r_inversion, r_desc);
        }

        // Check `coroutines.dex` resolves `SafeContinuation`, `getOrThrow`, `intercepted`,
        // `probeCoroutineSuspended`, and `Continuation.getContext` by name/reference.
        let rt = kp.runtime();
        assert!(
            rt.safe_continuation().is_some(),
            "expected SafeContinuation"
        );
        assert!(
            rt.safe_continuation_get_or_throw().is_some(),
            "expected SafeContinuation.getOrThrow"
        );
        assert!(
            rt.intercepted().is_some(),
            "expected IntrinsicsKt.intercepted"
        );
        assert!(
            rt.probe_coroutine_suspended().is_some(),
            "expected DebugProbesKt.probeCoroutineSuspended"
        );
    });
}

#[test]
fn coroutines_negative_e1_to_e8_and_kotlinx_builders_refused() {
    use dexrs_ir::{
        Cond, ConstValue, ElemKind, InvokeKind, InvokeTarget, IrBuilder, Op, SwitchCase,
        SwitchTable, Terminator, TypeHint,
    };
    use dexrs_model::CodeUnit;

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
        let symbols = program.symbols();

        // 1. E6 refusal: callee in Java unit!
        let all_java = |_: UnitId| false;
        let cx_java = PlanCx::new(
            program,
            &kp,
            &all_java,
            &unit_of,
            None,
            &lift,
            Fuel::new(opts.budgets.method),
        );
        let kt_ty = symbols
            .lookup_type("Lfx/kotlin/coroutines/CoroutinesKt;")
            .unwrap();
        let kt_def = program.class(kt_ty).unwrap();
        let two_steps = kt_def
            .methods
            .iter()
            .find(|m| symbols.get_string(symbols.method(m.id).name) == Some("twoSteps"))
            .unwrap();
        let ts_ir = lift(two_steps.id).unwrap();
        let err = invert(&ts_ir, &cx_java).expect_err("Java callee must fail E6");
        assert_eq!(err.as_str(), "coroutine: callee in Java unit");

        // 2. E2 refusal: dispatch key 1 targets the start block (`case 0` and `case 1` share target).
        let all_kt = |_: UnitId| true;
        let cx_kt = PlanCx::new(
            program,
            &kp,
            &all_kt,
            &unit_of,
            None,
            &lift,
            Fuel::new(opts.budgets.method),
        );
        let lam_ty = symbols
            .lookup_type("Lfx/kotlin/coroutines/CoroutinesKt$useAll$a$1;")
            .unwrap();
        let lam_def = program.class(lam_ty).unwrap();
        let inv_m = lam_def
            .methods
            .iter()
            .find(|m| symbols.get_string(symbols.method(m.id).name) == Some("invokeSuspend"))
            .unwrap();
        let label_field = lam_def
            .fields
            .iter()
            .find(|f| symbols.get_string(symbols.field(f.id).name) == Some("label"))
            .unwrap()
            .id;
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
        let get_susp = kp
            .runtime()
            .methods(dexrs_kotlin::RuntimeRole::GetCoroutineSuspended)[0];

        {
            let mut b = IrBuilder::new(inv_m.id, dexrs_ir::MethodMeta::default());
            let b0 = b.new_block(CodeUnit(0));
            let b_def = b.new_block(CodeUnit(10));
            let b_start = b.new_block(CodeUnit(20));
            let p0 = b.new_param(TypeHint::Exact(lam_ty));
            let _p1 = b.new_param(TypeHint::Ref);
            let lbl = b.new_value(TypeHint::Prim(dexrs_model::Prim::Int));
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
                cases: vec![
                    SwitchCase {
                        key: 0,
                        target: b_start,
                    },
                    SwitchCase {
                        key: 1,
                        target: b_start,
                    },
                ],
            });
            b.set_term(
                b0,
                Terminator::Switch {
                    key: lbl,
                    table: sw,
                    default: b_def,
                },
                Some(CodeUnit(4)),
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
            let ret_null = b.new_value(TypeHint::Ref);
            b.push_inst(
                b_start,
                Op::Const {
                    dst: ret_null,
                    value: ConstValue::I32(0),
                },
                CodeUnit(20),
            );
            b.set_term(
                b_start,
                Terminator::Return(Some(ret_null)),
                Some(CodeUnit(22)),
            );
            let bad_ir = b.finish().unwrap();
            let err = invert(&bad_ir, &cx_kt).expect_err("case 1 -> start must be refused");
            assert_eq!(err.as_str(), "coroutine: dispatch key targets start");
        }

        // 3. E1 refusal: unrecognised sentinel comparison in start region (comparing a non-call
        //    value against `COROUTINE_SUSPENDED` with a non-exit branch).
        {
            let mut b = IrBuilder::new(inv_m.id, dexrs_ir::MethodMeta::default());
            let b0 = b.new_block(CodeUnit(0));
            let b_def = b.new_block(CodeUnit(10));
            let b_start = b.new_block(CodeUnit(20));
            let b_then = b.new_block(CodeUnit(30));
            let b_else = b.new_block(CodeUnit(40));
            let p0 = b.new_param(TypeHint::Exact(lam_ty));
            let p1 = b.new_param(TypeHint::Ref);
            let sent = b.new_value(TypeHint::Ref);
            b.push_inst(
                b0,
                Op::Invoke {
                    dst: Some(sent),
                    kind: InvokeKind::Static,
                    target: InvokeTarget::Method(get_susp),
                    args: dexrs_ir::Operands::EMPTY,
                },
                CodeUnit(0),
            );
            let lbl = b.new_value(TypeHint::Prim(dexrs_model::Prim::Int));
            b.push_inst(
                b0,
                Op::InstanceGet {
                    dst: lbl,
                    kind: ElemKind::Int,
                    obj: p0,
                    field: label_field,
                },
                CodeUnit(2),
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
                Some(CodeUnit(4)),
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
            // User comparison `if (p1 == SUSPENDED) return p0 else return p1`: NOT a suspend exit!
            b.set_term(
                b_start,
                Terminator::If {
                    cond: Cond::Eq,
                    lhs: p1,
                    rhs: Some(sent),
                    then_: b_then,
                    else_: b_else,
                },
                Some(CodeUnit(20)),
            );
            b.set_term(b_then, Terminator::Return(Some(p0)), Some(CodeUnit(30)));
            b.set_term(b_else, Terminator::Return(Some(p1)), Some(CodeUnit(40)));
            let bad_ir = b.finish().unwrap();
            let err =
                invert(&bad_ir, &cx_kt).expect_err("unrecognised sentinel compare must refuse");
            assert_eq!(err.as_str(), "coroutine: unrecognised sentinel comparison");
        }

        // 4. E7 refusal: continuation `this` returned directly from `invokeSuspend`.
        {
            let mut b = IrBuilder::new(inv_m.id, dexrs_ir::MethodMeta::default());
            let b0 = b.new_block(CodeUnit(0));
            let b_def = b.new_block(CodeUnit(10));
            let b_start = b.new_block(CodeUnit(20));
            let p0 = b.new_param(TypeHint::Exact(lam_ty));
            let _p1 = b.new_param(TypeHint::Ref);
            let lbl = b.new_value(TypeHint::Prim(dexrs_model::Prim::Int));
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
                Some(CodeUnit(4)),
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
            // Escapes `p0` via Return!
            b.set_term(b_start, Terminator::Return(Some(p0)), Some(CodeUnit(20)));
            let bad_ir = b.finish().unwrap();
            let err = invert(&bad_ir, &cx_kt).expect_err("escaping continuation must fail E7");
            assert!(
                err.as_str().contains("continuation escapes"),
                "unexpected refusal: {err}"
            );
        }
    });

    // 5. Refused kotlinx builder: `Service.await` (`suspendCancellableCoroutine`) in `coroutinesx`
    //    must NOT be inverted by `kir::invert` (D3).
    let x_path = plan_util::fixtures_dir().join("dex/kotlin-coroutinesx.dex");
    let x_opts = KotlinOptions {
        libraries: vec![stdlib_jar(), coroutines_jar()],
        ..KotlinOptions::default()
    };
    plan_util::with_program(&x_path, |program| {
        let unit_plan = plan_util::build_units(program);
        let mut fuel = Fuel::new(x_opts.budgets.plan);
        let lift = |m| plan_util::lift_method(program, m);
        let kp = plan(program, &x_opts, &lift, &mut fuel);
        let all_kt = |_: UnitId| true;
        let unit_of = |c: ClassId| unit_plan.unit_of(c);
        let symbols = program.symbols();
        let kt_ty = symbols
            .lookup_type("Lfx/kotlin/coroutinesx/CoroutinesXKt;")
            .unwrap();
        let kt_def = program.class(kt_ty).unwrap();
        let await_m = kt_def
            .methods
            .iter()
            .find(|m| symbols.get_string(symbols.method(m.id).name) == Some("await"))
            .unwrap();
        let ir = lift(await_m.id).unwrap();
        let cx = PlanCx::new(
            program,
            &kp,
            &all_kt,
            &unit_of,
            None,
            &lift,
            Fuel::new(x_opts.budgets.method),
        );
        assert!(
            invert(&ir, &cx).unwrap().is_none(),
            "suspendCancellableCoroutine must be left untouched per D3"
        );
    });
}

#[test]
#[ignore = "real-application APK test; run with DEXRS_APKS or DEXRS_MOBYWATEL_APK"]
fn apk_k4_mobywatel_coroutines() {
    let apk = std::env::var_os("DEXRS_MOBYWATEL_APK")
        .map(PathBuf::from)
        .filter(|p| p.is_file())
        .or_else(|| {
            std::env::var("DEXRS_APKS").ok().and_then(|env| {
                env.split(':').map(|p| PathBuf::from(p.trim())).find(|pb| {
                    pb.file_name()
                        .is_some_and(|n| n.to_string_lossy().contains("mobywatel"))
                        && pb.is_file()
                })
            })
        });
    let Some(apk) = apk else {
        return;
    };
    let opts = KotlinOptions::default();
    plan_util::with_program(&apk, |program| {
        let unit_plan = plan_util::build_units(program);
        let mut fuel = Fuel::new(opts.budgets.plan);
        let lift = |m| plan_util::lift_method(program, m);
        let kp = plan(program, &opts, &lift, &mut fuel);
        let ku = languages(&kp, program, unit_plan.units(), None, &lift, &mut fuel);
        let census = ku.census();

        // Census baseline invariant (KOTLIN §6.3 / decisions-K4.md K4-3).
        assert_eq!(census.candidate(Construct::MachineContinuation), 2_972);
        assert_eq!(census.candidate(Construct::MachineSuspendLambda), 8_215);
        assert_eq!(census.candidate(Construct::ThrowOnFailure), 22_631);
        assert_eq!(census.candidate(Construct::ResumeBeforeInvoke), 11_195);

        let mut k4_reasons: BTreeMap<String, u64> = BTreeMap::new();
        let mut samples: BTreeMap<String, Vec<String>> = BTreeMap::new();
        let symbols = program.symbols();
        for i in 0..unit_plan.units().len() {
            if let Some(lang) = ku.language(UnitId(i as u32)) {
                if !lang.kotlin {
                    let top_desc = program
                        .get_class_by_id(unit_plan.units()[i].top())
                        .map_or("?", |d| symbols.type_desc(d.ty));
                    for r in &lang.reasons {
                        if r.owner() == KotlinStage::K4 {
                            *k4_reasons.entry(r.as_str().to_owned()).or_insert(0) += 1;
                            let v = samples.entry(r.as_str().to_owned()).or_default();
                            if v.len() < 3 {
                                v.push(top_desc.to_owned());
                            }
                        }
                    }
                }
            }
        }
        let rt = kp.runtime();
        println!(
            "mobywatel runtime: singletons={:?}, get_susp={:?}, susp_field={:?}, throw_fail={:?}, cont={:?}",
            rt.get(dexrs_kotlin::RuntimeRole::CoroutineSingletons),
            rt.get(dexrs_kotlin::RuntimeRole::GetCoroutineSuspended),
            rt.coroutine_suspended_field()
                .map(|f| symbols.field_descriptor(f)),
            rt.get(dexrs_kotlin::RuntimeRole::ThrowOnFailure),
            rt.get(dexrs_kotlin::RuntimeRole::Continuation),
        );
        let counts = ku.counts();
        println!(
            "mobywatel: units={}/{} kt ({} java), K4 refusal reasons={k4_reasons:#?}",
            counts.kotlin, counts.units, counts.java
        );
        for (reason, exs) in &samples {
            println!("  sample [{reason}]: {exs:?}");
        }
        // Count per-machine inversion rate across all candidate machines!
        let mut cand_machines = 0usize;
        let mut cand_in_kt_units = 0usize;
        let mut cand_in_java_k4 = 0usize;
        for &cid in kp.facts().machines().keys() {
            if let Some(uid) = unit_plan.unit_of(cid) {
                if ku.is_candidate(uid) {
                    cand_machines += 1;
                    if ku.is_kotlin_unit(uid) {
                        cand_in_kt_units += 1;
                    } else if ku.owners(uid).contains(KotlinStage::K4) {
                        cand_in_java_k4 += 1;
                    }
                }
            }
        }
        println!(
            "mobywatel candidate machines: total={cand_machines}, in_kotlin_units={cand_in_kt_units} ({:.1}%), in_java_with_k4={cand_in_java_k4}",
            pct(cand_in_kt_units, cand_machines)
        );
        // Print isolated machine inversion rate & check why `Lju/g3;` / `Lju/i;` / `Lju/k;` fell back.
        let all_kt = |_: UnitId| true;
        let unit_of = |c: ClassId| unit_plan.unit_of(c);
        let mut iso_ok = 0usize;
        let mut iso_refusals: BTreeMap<String, usize> = BTreeMap::new();
        for (&cid, mc) in kp.facts().machines() {
            if !unit_plan.unit_of(cid).is_some_and(|u| ku.is_candidate(u)) {
                continue;
            }
            let cx = PlanCx::new(
                program,
                &kp,
                &all_kt,
                &unit_of,
                None,
                &lift,
                Fuel::new(opts.budgets.method),
            );
            let target_m: Option<MethodId> = if mc.kind.is_suspend_lambda() {
                let def = program.get_class_by_id(cid).unwrap();
                let obj = program.object_type();
                let cands: Vec<MethodId> = def
                    .methods
                    .iter()
                    .filter(|m| {
                        !m.access.is_static()
                            && !m.access.is_abstract()
                            && !m.access.is_bridge()
                            && m.code.is_some()
                            && symbols
                                .get_method(m.id)
                                .and_then(|s| symbols.get_proto(s.proto))
                                .is_some_and(|p| p.params.as_ref() == [obj] && p.ret == obj)
                    })
                    .map(|m| m.id)
                    .collect();
                cands
                    .iter()
                    .copied()
                    .find(|&m| symbols.get_string(symbols.method(m).name) == Some("invokeSuspend"))
                    .or_else(|| cands.last().copied())
            } else {
                mc.owner_function
            };
            let Some(m) = target_m else {
                *iso_refusals.entry("no target".to_owned()).or_default() += 1;
                continue;
            };
            let Some(ir) = lift(m) else {
                *iso_refusals.entry("no lift".to_owned()).or_default() += 1;
                continue;
            };
            match invert(&ir, &cx) {
                Ok(Some(_)) => iso_ok += 1,
                Ok(None) => *iso_refusals.entry("Ok(None)".to_owned()).or_default() += 1,
                Err(r) => *iso_refusals.entry(r.as_str().to_owned()).or_default() += 1,
            }
        }
        println!(
            "mobywatel isolated machines: ok={iso_ok}/{cand_machines} ({:.1}%), refusals={iso_refusals:#?}",
            pct(iso_ok, cand_machines)
        );
        for probe_desc in [
            "Lju/g3;", "Lju/i;", "Lju/k;", "Lmu/i;", "La1/c;", "La1/h;", "Lz0/d3;",
        ] {
            if let Some(ty) = symbols.lookup_type(probe_desc) {
                if let Some(cid) = program.class_id(ty) {
                    if let Some(uid) = unit_plan.unit_of(cid) {
                        println!(
                            "  probe {probe_desc}: lang={:?}, owners={}",
                            ku.language(uid),
                            ku.owners(uid)
                        );
                    }
                }
            }
        }
    });
}
