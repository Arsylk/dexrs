//! Integration tests for `dexrs_kotlin::plan`, `dexrs_kotlin::languages`, library metadata,
//! `kotlin_decl`/`kotlin_slot`, census & judgement, `kir_of`, the pass registry, and
//! determinism across thread counts.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::print_stdout,
    clippy::print_stderr
)]

use super::common;

use std::collections::BTreeMap;
use std::path::PathBuf;

use dexrs_ast::{
    Body, ClassAst, Expr, ExprKind, HiddenReason, HideKind, JBinOp, JType, JvmDefaultMode,
    KClassKind, KFlags, KModifiers, KParam, KType, KotlinClassDecl, KotlinFunDecl, KotlinHide,
    Literal, LocalId, MemberAst, MethodAst, MethodKind, Provenance, Stmt, UnitAst,
};
use dexrs_format::Dex;
use dexrs_format::bytes::encode_uleb128;
use dexrs_format::header::adler32;
use dexrs_idioms::{KotlinPlan, UnitId};
use dexrs_ir::{Fuel, InvokeKind, InvokeTarget};
use dexrs_kotlin::schema::{
    PbClass, PbFunction, PbJvmMethodSignature, PbPackage, PbStringTableRecord, PbStringTableTypes,
    PbType,
};
use dexrs_kotlin::{
    CensusEntry, Construct, Instance, KotlinBudgets, KotlinOptions, KotlinPlanned, KotlinStage,
    OwnerSet, PlanCx, ResolvedBy, RoleResolution, RowScope, RuntimeMap, RuntimeRole, count_concat,
    early, judge_unit, kir_of, languages, passes, plan,
};
use dexrs_model::{AccessFlags, ClassId, CodeUnit, MethodId, Program, Role};
use dexrs_types::Nullability;

use common::dexbuild::Pb;
use common::plan_util;

fn d8_and_r8_kotlin_fixtures() -> Vec<PathBuf> {
    let dir = plan_util::fixtures_dir().join("dex");
    let mut paths: Vec<PathBuf> = std::fs::read_dir(&dir)
        .expect("read fixtures/dex")
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| {
            let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
            name.starts_with("kotlin-")
                && name.strip_suffix(".dex").is_some()
                && !name.ends_with(".r8o.dex")
                && !name.ends_with(".r8s.dex")
        })
        .collect();
    paths.sort();
    assert!(!paths.is_empty(), "expected Kotlin d8/.r8 fixtures");
    paths
}

#[test]
fn runtime_map_resolves_by_name_on_d8_and_r8_fixtures() {
    let mut libs = Vec::new();
    if let Some(j) = plan_util::kotlin_stdlib_jar() {
        libs.push(j);
    }
    if let Some(j) = plan_util::coroutines_jar() {
        libs.push(j);
    }
    let opts = KotlinOptions {
        compose_plain: false,
        libraries: libs,
        budgets: KotlinBudgets::DEFAULT,
        ..KotlinOptions::default()
    };

    let mut checked = 0usize;
    for path in d8_and_r8_kotlin_fixtures() {
        let fname = path.file_name().unwrap().to_str().unwrap();
        plan_util::with_program(&path, |program| {
            let mut fuel = Fuel::new(opts.budgets.plan);
            let lift = |m| plan_util::lift_method(program, m);
            let kp = plan(program, &opts, &lift, &mut fuel);
            let rt = kp.runtime();

            // Every role resolved on a d8 or .r8 variant must be resolved by Name or Reference
            // (never mis-resolved by shape when the runtime is on the classpath).
            for &role in RuntimeRole::ALL {
                if let RoleResolution::Resolved { by, members } = rt.get(role) {
                    assert!(
                        matches!(by, ResolvedBy::Name | ResolvedBy::Reference),
                        "{fname}: role {} resolved by {by:?} instead of Name/Reference",
                        role.name()
                    );
                    assert!(
                        !members.is_empty(),
                        "{fname}: empty resolved role {}",
                        role.name()
                    );
                }
            }

            // Spot checks for key fixtures.
            if fname == "kotlin-basics.dex" {
                assert!(
                    rt.get(RuntimeRole::CheckNotNullParameter).is_resolved(),
                    "{fname}: checkNotNullParameter should resolve"
                );
                assert!(
                    !rt.null_checks().is_empty(),
                    "{fname}: null_checks should be non-empty"
                );
            }
            if fname == "kotlin-coroutines.dex" || fname == "kotlin-coroutines.r8.dex" {
                assert!(
                    rt.get(RuntimeRole::Continuation).is_resolved(),
                    "{fname}: Continuation should resolve"
                );
                assert!(
                    rt.get(RuntimeRole::ContinuationImpl).is_resolved(),
                    "{fname}: ContinuationImpl should resolve"
                );
                assert!(
                    rt.get(RuntimeRole::SuspendLambda).is_resolved(),
                    "{fname}: SuspendLambda should resolve"
                );
                assert!(
                    rt.get(RuntimeRole::ThrowOnFailure).is_resolved(),
                    "{fname}: throwOnFailure should resolve"
                );
                assert!(
                    !kp.facts().machines().is_empty(),
                    "{fname}: should find coroutine state machines"
                );
            }
            if fname == "kotlin-compose.dex" || fname == "kotlin-compose.r8.dex" {
                assert!(
                    rt.get(RuntimeRole::Composer).is_resolved(),
                    "{fname}: Composer should resolve by reference"
                );
                assert!(
                    rt.get(RuntimeRole::StartRestartGroup).is_resolved(),
                    "{fname}: startRestartGroup should resolve by reference"
                );
                assert!(
                    !kp.facts().composables().is_empty(),
                    "{fname}: should recognise composable methods"
                );
            }
            if fname == "kotlin-classes.dex" || fname == "kotlin-classes.r8.dex" {
                assert!(
                    rt.get(RuntimeRole::DefaultConstructorMarker).is_resolved(),
                    "{fname}: DefaultConstructorMarker should resolve"
                );
            }
            checked += 1;
        });
    }
    assert!(checked >= 22, "checked {checked} d8/.r8 fixtures");
}

#[test]
fn library_metadata_and_kotlin_decl_work_with_kotlin_lib() {
    let Some(stdlib) = plan_util::kotlin_stdlib_jar() else {
        eprintln!("skipping: kotlin-stdlib jar not found");
        return;
    };
    let path = plan_util::fixtures_dir().join("dex/kotlin-basics.dex");
    let opts = KotlinOptions {
        compose_plain: false,
        libraries: vec![stdlib.clone()],
        budgets: KotlinBudgets::DEFAULT,
        ..KotlinOptions::default()
    };
    plan_util::with_program(&path, |program| {
        let mut fuel = Fuel::new(opts.budgets.plan);
        let lift = |m| plan_util::lift_method(program, m);
        let kp = plan(program, &opts, &lift, &mut fuel);

        assert_eq!(kp.library().jars().len(), 1);
        assert_eq!(kp.library().jars()[0].0, stdlib);
        assert!(kp.library().load_errors().is_empty());
        assert!(kp.library().class_count() > 0);

        // Program methods with Kotlin metadata produce a KotlinDecl.
        let mut non_null_returns = 0usize;
        let mut nullable_returns = 0usize;
        for class in program.classes() {
            for m in &class.methods {
                if let Some(decl) = kp.kotlin_decl(program, m.id) {
                    match decl.ret.nullability {
                        Nullability::NotNull => non_null_returns += 1,
                        Nullability::Nullable => nullable_returns += 1,
                        Nullability::Unknown => {}
                    }
                }
            }
        }
        assert!(
            non_null_returns > 0,
            "expected non-null Kotlin returns in kotlin-basics"
        );
        assert!(
            nullable_returns > 0,
            "expected nullable Kotlin returns in kotlin-basics"
        );

        // Backing fields of properties produce a KotlinSlot.
        let mut field_slots = 0usize;
        for class in program.classes() {
            for f in &class.fields {
                if kp.kotlin_slot(program, f.id).is_some() {
                    field_slots += 1;
                }
            }
        }
        assert!(
            field_slots > 0,
            "expected Kotlin field slots in kotlin-basics"
        );
    });
}

#[test]
fn census_and_languages_on_kotlin_fixtures() {
    let mut libs = Vec::new();
    if let Some(j) = plan_util::kotlin_stdlib_jar() {
        libs.push(j);
    }
    if let Some(j) = plan_util::coroutines_jar() {
        libs.push(j);
    }
    let opts = KotlinOptions {
        compose_plain: false,
        libraries: libs,
        budgets: KotlinBudgets::DEFAULT,
        ..KotlinOptions::default()
    };

    let mut totals: BTreeMap<Construct, u64> = BTreeMap::new();
    for path in d8_and_r8_kotlin_fixtures() {
        let fname = path.file_name().unwrap().to_str().unwrap();
        if fname.ends_with(".r8.dex") {
            continue;
        }
        plan_util::with_program(&path, |program| {
            let unit_plan = plan_util::build_units(program);
            let mut fuel = Fuel::new(opts.budgets.plan);
            let lift = |m| plan_util::lift_method(program, m);
            let kp = plan(program, &opts, &lift, &mut fuel);
            let ku = languages(&kp, program, unit_plan.units(), None, &lift, &mut fuel);

            let counts = ku.counts();
            assert!(counts.units > 0, "{fname}: expected candidate units");
            assert_eq!(counts.units, counts.kotlin + counts.java);

            // Verify KotlinPlanned implements KotlinPlan consistently.
            let planned = KotlinPlanned {
                program: kp.clone(),
                units: ku.clone(),
            };
            for i in 0..unit_plan.units().len() {
                let uid = UnitId(i as u32);
                assert_eq!(planned.is_kotlin_unit(uid), ku.is_kotlin_unit(uid));
                assert_eq!(planned.file_group(uid).0, ku.group_of(uid));
                assert!(planned.as_any().downcast_ref::<KotlinPlanned>().is_some());
            }

            // Coroutines fixture: K4 inverts the machines (no K1 `coroutine: stub` remains).
            // Without `--kotlin-lib` the library suspend callees fail E6, and `intrinsic`
            // (`suspendCoroutineUninterceptedOrReturn`) lets its completion escape, so its unit
            // falls back with K4 reasons only (D3).
            if fname == "kotlin-coroutines.dex" {
                assert!(ku.census().program(Construct::MachineContinuation) > 0);
                assert!(ku.census().program(Construct::MachineSuspendLambda) > 0);
                assert!(ku.census().program(Construct::ThrowOnFailure) > 0);
                assert!(ku.census().program(Construct::ResumeBeforeInvoke) > 0);
                for i in 0..unit_plan.units().len() {
                    let Some(lang) = ku.language(UnitId(i as u32)) else {
                        continue;
                    };
                    for r in &lang.reasons {
                        assert_ne!(r.as_str(), "coroutine: stub", "{fname}: K1 stub reason");
                        if r.as_str().starts_with("coroutine:") {
                            assert_eq!(r.owner(), KotlinStage::K4, "{fname}: {r}");
                        }
                    }
                }
                assert!(
                    ku.owner_counts()
                        .iter()
                        .all(|(o, _)| *o == OwnerSet::of(KotlinStage::K4)),
                    "{fname}: only K4 fallbacks expected: {:?}",
                    ku.owner_counts()
                );
            }

            // Compose fixture: composables cause K3 fallback ("compose: stub") in K1.
            if fname == "kotlin-compose.dex" {
                assert!(ku.census().program(Construct::ComposeRestartGroup) > 0);
                assert!(ku.census().program(Construct::ComposeTrace) > 0);
                assert!(
                    ku.owner_counts()
                        .iter()
                        .any(|(o, _)| o.contains(KotlinStage::K3))
                );
            }

            // Classes fixture: data classes, objects, companions, default ctors.
            if fname == "kotlin-classes.dex" {
                assert!(ku.census().program(Construct::DataClass) > 0);
                assert!(ku.census().program(Construct::Object) > 0);
                assert!(ku.census().program(Construct::Companion) > 0);
                assert!(ku.census().program(Construct::DefaultCtor) > 0);
            }

            // Control fixture: when_mapping.
            if fname == "kotlin-control.dex" {
                assert!(ku.census().program(Construct::WhenMapping) > 0);
            }

            // Delegation fixture: delegated_property.
            if fname == "kotlin-delegation.dex" {
                assert!(ku.census().program(Construct::DelegatedProperty) > 0);
            }

            // Functions fixture: default_stub.
            if fname == "kotlin-functions.dex" {
                assert!(ku.census().program(Construct::DefaultStub) > 0);
            }

            // Objects fixture: data_object.
            if fname == "kotlin-objects.dex" {
                assert!(ku.census().program(Construct::DataObject) > 0);
            }

            for &c in Construct::ALL {
                *totals.entry(c).or_insert(0) += ku.census().program(c);
            }
        });
    }
    println!("d8 fixture census totals: {totals:?}");
}

#[test]
fn compose_plain_refuses_with_compose_reason() {
    let path = plan_util::fixtures_dir().join("dex/kotlin-compose.dex");
    let opts = KotlinOptions {
        compose_plain: true,
        libraries: Vec::new(),
        budgets: KotlinBudgets::DEFAULT,
        ..KotlinOptions::default()
    };
    plan_util::with_program(&path, |program| {
        let unit_plan = plan_util::build_units(program);
        let mut fuel = Fuel::new(opts.budgets.plan);
        let lift = |m| plan_util::lift_method(program, m);
        let kp = plan(program, &opts, &lift, &mut fuel);
        let ku = languages(&kp, program, unit_plan.units(), None, &lift, &mut fuel);
        assert!(
            ku.fallback_counts()
                .iter()
                .any(|(r, _)| r == "kotlin: java fallback: compose"),
            "expected 'compose' refusal under --compose-plain, got {:?}",
            ku.fallback_counts()
        );
    });
}

#[test]
fn exhausted_plan_budget_marks_units_java_with_budget_reason() {
    let path = plan_util::fixtures_dir().join("dex/kotlin-basics.dex");
    let opts = KotlinOptions {
        compose_plain: false,
        libraries: Vec::new(),
        budgets: KotlinBudgets { plan: 0, method: 0 },
        ..KotlinOptions::default()
    };
    plan_util::with_program(&path, |program| {
        let unit_plan = plan_util::build_units(program);
        let mut fuel = Fuel::new(0);
        let lift = |m| plan_util::lift_method(program, m);
        let kp = plan(program, &opts, &lift, &mut fuel);
        let ku = languages(&kp, program, unit_plan.units(), None, &lift, &mut fuel);
        assert!(kp.plan_budget_exhausted());
        assert_eq!(ku.counts().kotlin, 0);
        assert!(ku.counts().java > 0);
        for i in 0..unit_plan.units().len() {
            let uid = UnitId(i as u32);
            if let Some(lang) = ku.language(uid) {
                assert!(!lang.kotlin);
                assert!(
                    lang.reasons.iter().any(|r| r.as_str() == "budget"),
                    "expected budget reason, got {:?}",
                    lang.reasons
                );
            }
        }
    });
}

/// `kir_of` is `ir_of` (borrowed, no inversion) for methods that are not state machines.
#[test]
fn kir_of_is_identity_outside_machines() {
    let path = plan_util::fixtures_dir().join("dex/kotlin-coroutines.dex");
    let opts = KotlinOptions::default();
    plan_util::with_program(&path, |program| {
        let mut fuel = Fuel::new(opts.budgets.plan);
        let lift = |m| plan_util::lift_method(program, m);
        let kp = plan(program, &opts, &lift, &mut fuel);
        let lang_fn = |_: UnitId| true;
        let unit_of = |_: ClassId| None;
        let cx = PlanCx::new(
            program,
            &kp,
            &lang_fn,
            &unit_of,
            None,
            &lift,
            Fuel::new(opts.budgets.method),
        );
        let mut checked = 0usize;
        for class in program.classes() {
            for m in &class.methods {
                if let Some(ir) = lift(m.id) {
                    let k = kir_of(&ir, &cx);
                    assert!(matches!(k.ir, std::borrow::Cow::Borrowed(_)));
                    assert!(k.inversion.is_none());
                    assert!(!k.verify_failed);
                    checked += 1;
                    if checked >= 10 {
                        return;
                    }
                }
            }
        }
        assert!(checked > 0);
    });
}

#[test]
fn determinism_at_1_and_16_threads() {
    let path = plan_util::fixtures_dir().join("dex/kotlin-classes.dex");
    let opts = KotlinOptions::default();

    let run_with_threads = |threads: usize| {
        let pool = rayon::ThreadPoolBuilder::new()
            .num_threads(threads)
            .build()
            .unwrap();
        pool.install(|| {
            plan_util::with_program(&path, |program| {
                let unit_plan = plan_util::build_units(program);
                let mut fuel = Fuel::new(opts.budgets.plan);
                let lift = |m| plan_util::lift_method(program, m);
                let kp = plan(program, &opts, &lift, &mut fuel);
                let ku = languages(&kp, program, unit_plan.units(), None, &lift, &mut fuel);
                let rt_report = kp.runtime().report(program);
                let langs: Vec<_> = (0..unit_plan.units().len())
                    .map(|i| {
                        let u = UnitId(i as u32);
                        (
                            ku.is_kotlin_unit(u),
                            ku.language(u).cloned(),
                            ku.owners(u),
                            ku.group_of(u),
                            ku.unit_census(u).to_vec(),
                        )
                    })
                    .collect();
                (rt_report, ku.census().clone(), langs, fuel.remaining())
            })
        })
    };

    let one = run_with_threads(1);
    let sixteen = run_with_threads(16);
    assert_eq!(
        one, sixteen,
        "plan + languages must be deterministic at 1 vs 16 threads"
    );
}

#[test]
fn judge_unit_and_count_concat_on_synthetic_ast() {
    let str_ty = dexrs_model::TypeId(10);
    let str_jty = JType::class(str_ty);
    let c0 = ClassId(0);
    let m0 = MethodId(0);
    let m1 = MethodId(1);

    // Build a chained String `+`: ("a" + "b") + "c" -> 1 maximal chain.
    let lit = |s: &str| Expr::lit(Literal::string(s), str_jty.clone());
    let inner_add = Expr::synth(
        ExprKind::Binary {
            op: JBinOp::Add,
            l: Box::new(lit("a")),
            r: Box::new(lit("b")),
        },
        str_jty.clone(),
    );
    let outer_add = Expr::synth(
        ExprKind::Binary {
            op: JBinOp::Add,
            l: Box::new(inner_add),
            r: Box::new(lit("c")),
        },
        str_jty.clone(),
    );

    let mut method = MethodAst::new(m0, MethodKind::Static, AccessFlags::PUBLIC, JType::VOID);
    method.body = Body {
        locals: Vec::new(),
        stmts: vec![Stmt::Expr(outer_add)],
    };

    let mut stub = MethodAst::new(m1, MethodKind::Static, AccessFlags::PUBLIC, JType::VOID);
    stub.hidden = Some(HiddenReason::new(HideKind::Kotlin(
        KotlinHide::DefaultStub { target: m0 },
    )));

    let mut class = ClassAst::new(c0, dexrs_model::TypeId(1), AccessFlags::PUBLIC);
    class.kotlin = Some(Box::new(KotlinClassDecl {
        kind: KClassKind::Class,
        modifiers: KModifiers {
            flags: KFlags::DATA,
            ..KModifiers::default()
        },
        type_params: Vec::new(),
        supertypes: Vec::new(),
        primary: None,
        properties: Vec::new(),
        init_order: Vec::new(),
        companion: None,
        locals: Vec::new(),
    }));
    class.members = vec![MemberAst::Method(method), MemberAst::Method(stub)];
    let unit = UnitAst::new(c0, vec![class]);

    assert_eq!(count_concat(&unit, Some(str_ty)), 1);

    let entries = vec![
        CensusEntry {
            construct: Construct::DataClass,
            instance: Instance::Class(c0),
        },
        CensusEntry {
            construct: Construct::DefaultStub,
            instance: Instance::Method(m1),
        },
        CensusEntry {
            construct: Construct::AreEqual,
            instance: Instance::Site {
                method: m0,
                at: CodeUnit(4),
            },
        },
    ];

    let rt = RuntimeMap::default();
    // Kotlin unit: DataClass rewritten, DefaultStub hidden -> rewritten, AreEqual absent -> rewritten.
    let j_kt = judge_unit(
        &entries,
        &unit,
        &rt,
        Some(str_ty),
        true,
        true,
        OwnerSet::EMPTY,
        &|_| false,
    );
    assert_eq!(j_kt.get(Construct::DataClass).rewritten, 1);
    assert_eq!(j_kt.get(Construct::DefaultStub).rewritten, 1);
    assert_eq!(j_kt.get(Construct::AreEqual).rewritten, 1);
    assert_eq!(j_kt.concat_program(), 1);
    assert_eq!(j_kt.get(Construct::Concat).kotlin_not_rewritten, 1);

    // Fallback tier on m0 causes AreEqual site in m0 to count as not rewritten.
    let j_fb = judge_unit(
        &entries,
        &unit,
        &rt,
        Some(str_ty),
        true,
        true,
        OwnerSet::EMPTY,
        &|m| m == m0,
    );
    assert_eq!(j_fb.get(Construct::AreEqual).rewritten, 0);
    assert_eq!(j_fb.get(Construct::AreEqual).kotlin_not_rewritten, 1);

    // Java candidate unit: everything lands under java[owners].
    let owners = OwnerSet::of(KotlinStage::K4);
    let j_java = judge_unit(
        &entries,
        &unit,
        &rt,
        Some(str_ty),
        true,
        false,
        owners,
        &|_| false,
    );
    assert_eq!(j_java.get(Construct::DataClass).java.get(&owners), Some(&1));
    assert_eq!(j_java.get(Construct::Concat).java.get(&owners), Some(&1));

    // Verify pass registry sanity from integration test too.
    assert_eq!(passes().len(), 88);
    assert_eq!(early().len(), 2);

    // Unused imports check helper: keep InvokeKind/InvokeTarget/Provenance test for site still present.
    let _ = (
        InvokeKind::Static,
        InvokeTarget::Method(m0),
        Provenance {
            method: m0,
            at: CodeUnit(0),
        },
    );
}

#[test]
fn pass_registry_class_hiding_scopes() {
    for name in ["enum when", "composable lambda"] {
        let row = passes()
            .iter()
            .find(|r| r.name() == name)
            .unwrap_or_else(|| panic!("missing pass {name}"));
        assert_eq!(
            row.scope(),
            RowScope::Class,
            "class-hiding pass `{name}` must have RowScope::Class"
        );
    }
}

#[test]
fn library_multifile_facades_and_inheritance_resolve() {
    let Some(stdlib) = plan_util::kotlin_stdlib_jar() else {
        eprintln!("skipping: kotlin-stdlib jar not found");
        return;
    };
    let mut libs = vec![stdlib];
    let has_coroutines = if let Some(c) = plan_util::coroutines_jar() {
        libs.push(c);
        true
    } else {
        false
    };
    let opts = KotlinOptions {
        compose_plain: false,
        libraries: libs,
        budgets: KotlinBudgets::DEFAULT,
        ..KotlinOptions::default()
    };

    // (1) IntrinsicsKt inherits getCOROUTINE_SUSPENDED from IntrinsicsKt__IntrinsicsKt.
    let coroutines_dex = plan_util::fixtures_dir().join("dex/kotlin-coroutines.dex");
    plan_util::with_program(&coroutines_dex, |program| {
        let mut fuel = Fuel::new(opts.budgets.plan);
        let lift = |m| plan_util::lift_method(program, m);
        let kp = plan(program, &opts, &lift, &mut fuel);
        assert!(
            kp.runtime()
                .get(RuntimeRole::GetCoroutineSuspended)
                .is_resolved(),
            "GetCoroutineSuspended must resolve with kotlin-stdlib jar"
        );
        let ikt = program
            .symbols()
            .lookup_type("Lkotlin/coroutines/intrinsics/IntrinsicsKt;")
            .expect("IntrinsicsKt referenced");
        assert!(kp.library().declares_class(ikt));
        assert!(kp.library().declares_method(
            ikt,
            "getCOROUTINE_SUSPENDED",
            "()Ljava/lang/Object;"
        ));
    });

    // (2) BuildersKt.withContext (k=4 MultiFileClassFacade -> k=5 part) resolves as isSuspend.
    if has_coroutines {
        let coroutinesx_dex = plan_util::fixtures_dir().join("dex/kotlin-coroutinesx.dex");
        plan_util::with_program(&coroutinesx_dex, |program| {
            let unit_plan = plan_util::build_units(program);
            let mut fuel = Fuel::new(opts.budgets.plan);
            let lift = |m| plan_util::lift_method(program, m);
            let kp = plan(program, &opts, &lift, &mut fuel);
            assert!(
                kp.runtime()
                    .get(RuntimeRole::GetCoroutineSuspended)
                    .is_resolved(),
                "GetCoroutineSuspended must resolve on kotlin-coroutinesx.dex"
            );

            let builders = program
                .symbols()
                .lookup_type("Lkotlinx/coroutines/BuildersKt;")
                .expect("BuildersKt referenced");
            let mut found_with_context = false;
            for mid in program.symbols().method_ids() {
                let sym = program.symbols().method(mid);
                if sym.class == builders
                    && program.symbols().get_string(sym.name) == Some("withContext")
                {
                    let decl = kp
                        .library()
                        .method(mid)
                        .expect("BuildersKt.withContext must resolve in LibraryMetadata");
                    let km_fn = kp
                        .library()
                        .function(decl)
                        .expect("BuildersKt.withContext must resolve to KmFunction");
                    assert!(km_fn.flags.is_suspend(), "withContext must be isSuspend");
                    let kd = kp
                        .kotlin_decl(program, mid)
                        .expect("kotlin_decl(withContext) must be Some");
                    // Static facade method: params count matches JVM proto params (no leading `this`).
                    let proto_len = program.symbols().get_proto(sym.proto).unwrap().params.len();
                    assert_eq!(kd.params.len(), proto_len);
                    found_with_context = true;
                }
            }
            assert!(
                found_with_context,
                "expected BuildersKt.withContext reference"
            );

            let ku = languages(&kp, program, unit_plan.units(), None, &lift, &mut fuel);
            for i in 0..unit_plan.units().len() {
                if let Some(lang) = ku.language(UnitId(i as u32)) {
                    assert!(
                        !lang
                            .reasons
                            .iter()
                            .any(|r| r.as_str() == "coroutine: library callee without metadata"),
                        "unexpected missing library metadata refusal on unit {i}: {:?}",
                        lang.reasons
                    );
                }
            }
        });
    }
}

#[test]
fn program_multifile_facade_maps_part_metadata() {
    let path = plan_util::fixtures_dir().join("dex/kotlin-multifile.dex");
    let opts = KotlinOptions::default();
    plan_util::with_program(&path, |program| {
        let unit_plan = plan_util::build_units(program);
        let mut fuel = Fuel::new(opts.budgets.plan);
        let lift = |m| plan_util::lift_method(program, m);
        let kp = plan(program, &opts, &lift, &mut fuel);
        let ku = languages(&kp, program, unit_plan.units(), None, &lift, &mut fuel);

        let multi_ty = program
            .symbols()
            .lookup_type("Lfx/kotlin/multifile/Multi;")
            .expect("Multi facade type");
        let multi_def = program.class(multi_ty).expect("Multi facade def");
        let mut mapped = 0usize;
        for m in &multi_def.methods {
            if m.access.is_synthetic() {
                continue;
            }
            let sym = program.symbols().method(m.id);
            let name = program.symbols().get_string(sym.name).unwrap_or("");
            if name == "<init>" || name == "<clinit>" {
                continue;
            }
            // Skip `@JvmOverloads` generated shorter overloads that have no metadata declaration
            // on the part class either; every facade method whose part has metadata must map.
            let part_has_meta = program
                .callees(m.id)
                .any(|(_, c, _)| kp.decl_of_method(c).is_some());
            if !part_has_meta {
                continue;
            }
            assert!(
                kp.decl_of_method(m.id).is_some(),
                "Multi.{name} must map to its k=5 part declaration"
            );
            assert!(
                kp.kotlin_decl(program, m.id).is_some(),
                "kotlin_decl(Multi.{name}) must be Some"
            );
            mapped += 1;
        }
        assert!(
            mapped >= 3,
            "expected >= 3 mapped methods on Multi facade, got {mapped}"
        );

        let multi_u = unit_plan.unit_of(multi_def.id).expect("Multi unit");
        if let Some(lang) = ku.language(multi_u) {
            assert!(
                !lang
                    .reasons
                    .iter()
                    .any(|r| r.as_str().starts_with("multi-file facade:")),
                "valid Multi facade should not be refused: {:?}",
                lang.reasons
            );
        }
    });
}

#[test]
fn file_groups_and_jvm_default_modes_on_fixtures() {
    // (1) kotlin-jvmdefault.dex: DefaultsKt holds d8 synthetic lambda `DefaultsKt$0` with
    // `SourceFile = "D8$$SyntheticClass"`, yet must still join the `Defaults.kt` file group.
    let jvmdefault = plan_util::fixtures_dir().join("dex/kotlin-jvmdefault.dex");
    let opts = KotlinOptions::default();
    plan_util::with_program(&jvmdefault, |program| {
        let unit_plan = plan_util::build_units(program);
        let mut fuel = Fuel::new(opts.budgets.plan);
        let lift = |m| plan_util::lift_method(program, m);
        let kp = plan(program, &opts, &lift, &mut fuel);
        let ku = languages(&kp, program, unit_plan.units(), None, &lift, &mut fuel);

        let defaults_kt = program
            .symbols()
            .lookup_type("Lfx/kotlin/jvmdefault/DefaultsKt;")
            .and_then(|t| program.class_id(t))
            .expect("DefaultsKt");
        let named = program
            .symbols()
            .lookup_type("Lfx/kotlin/jvmdefault/Named;")
            .and_then(|t| program.class_id(t))
            .expect("Named");
        let u_kt = unit_plan.unit_of(defaults_kt).unwrap();
        let u_named = unit_plan.unit_of(named).unwrap();
        assert!(ku.is_kotlin_unit(u_kt));
        assert!(ku.is_kotlin_unit(u_named));
        assert_eq!(
            ku.group_of(u_kt),
            ku.group_of(u_named),
            "DefaultsKt must share Defaults.kt file group with Named despite D8$$SyntheticClass lambda"
        );
    });

    // (2) kotlin-jvmdisable.dex: implementing classes (Base, Impl) must get JvmDefaultMode::Disable.
    let jvmdisable = plan_util::fixtures_dir().join("dex/kotlin-jvmdisable.dex");
    plan_util::with_program(&jvmdisable, |program| {
        let unit_plan = plan_util::build_units(program);
        let mut fuel = Fuel::new(opts.budgets.plan);
        let lift = |m| plan_util::lift_method(program, m);
        let kp = plan(program, &opts, &lift, &mut fuel);
        let ku = languages(&kp, program, unit_plan.units(), None, &lift, &mut fuel);

        for desc in [
            "Lfx/kotlin/jvmdisable/Named;",
            "Lfx/kotlin/jvmdisable/Base;",
            "Lfx/kotlin/jvmdisable/Impl;",
        ] {
            let cid = program
                .symbols()
                .lookup_type(desc)
                .and_then(|t| program.class_id(t))
                .unwrap_or_else(|| panic!("missing {desc}"));
            let uid = unit_plan.unit_of(cid).unwrap();
            assert_eq!(
                ku.jvm_default_mode(uid),
                JvmDefaultMode::Disable,
                "{desc} in kotlin-jvmdisable.dex must have JvmDefaultMode::Disable"
            );
        }
    });
}

#[test]
fn resume_before_invoke_outlines_exclude_normal_suspend_functions() {
    let opts = KotlinOptions::default();
    for name in ["dex/kotlin-coroutines.dex", "dex/kotlin-coroutinesx.dex"] {
        let path = plan_util::fixtures_dir().join(name);
        plan_util::with_program(&path, |program| {
            let mut fuel = Fuel::new(opts.budgets.plan);
            let lift = |m| plan_util::lift_method(program, m);
            let kp = plan(program, &opts, &lift, &mut fuel);
            assert!(
                kp.facts().resume_before_invoke_outlines().is_empty(),
                "{name}: normal top-level suspend functions must not be classified as R8 resume_before_invoke outlines, got {:?}",
                kp.facts().resume_before_invoke_outlines()
            );
        });
    }
}

#[test]
fn judge_unit_and_count_concat_visit_anonymous_classes_and_param_defaults() {
    let str_ty = dexrs_model::TypeId(10);
    let str_jty = JType::class(str_ty);
    let c0 = ClassId(0);
    let anon_c = ClassId(1);
    let m0 = MethodId(0);
    let anon_m = MethodId(1);

    let make_add = |a: &str, b: &str| {
        Expr::synth(
            ExprKind::Binary {
                op: JBinOp::Add,
                l: Box::new(Expr::lit(Literal::string(a), str_jty.clone())),
                r: Box::new(Expr::lit(Literal::string(b), str_jty.clone())),
            },
            str_jty.clone(),
        )
    };
    let make_rbi = |method: MethodId, at: u32| {
        let mut e = Expr::lit(
            Literal::string("call to 'resume' before 'invoke' with coroutine"),
            str_jty.clone(),
        );
        e.prov = Some(Provenance {
            method,
            at: CodeUnit(at),
        });
        e
    };

    // Anonymous class (HideKind::Anonymous) printed inside `ExprKind::New { body: Some(anon_c) }`.
    let mut anon_method = MethodAst::new(
        anon_m,
        MethodKind::Instance,
        AccessFlags::PUBLIC,
        JType::VOID,
    );
    anon_method.body = Body {
        locals: Vec::new(),
        stmts: vec![
            Stmt::Expr(make_add("x", "y")),
            Stmt::Expr(make_rbi(anon_m, 4)),
        ],
    };
    let mut anon_class = ClassAst::new(anon_c, dexrs_model::TypeId(2), AccessFlags::FINAL);
    anon_class.hidden = Some(HiddenReason::new(HideKind::Anonymous));
    anon_class.members = vec![MemberAst::Method(anon_method)];

    // Top-level method constructing `anon_c`, plus a Kotlin param default containing both
    // a String `+` chain and a RESUME_BEFORE_INVOKE literal.
    let new_anon = Expr::synth(
        ExprKind::New {
            outer: None,
            ty: JType::class(dexrs_model::TypeId(2)),
            ctor: None,
            args: Vec::new(),
            body: Some(anon_c),
        },
        JType::class(dexrs_model::TypeId(2)),
    );
    let param_default = Expr::synth(
        ExprKind::Binary {
            op: JBinOp::Add,
            l: Box::new(make_rbi(m0, 12)),
            r: Box::new(Expr::lit(Literal::string("!"), str_jty.clone())),
        },
        str_jty.clone(),
    );
    let mut top_method = MethodAst::new(m0, MethodKind::Static, AccessFlags::PUBLIC, JType::VOID);
    top_method.body = Body {
        locals: Vec::new(),
        stmts: vec![Stmt::Expr(new_anon)],
    };
    top_method.kotlin = Some(Box::new(KotlinFunDecl {
        name: "f".into(),
        modifiers: KModifiers::PUBLIC_FINAL,
        type_params: Vec::new(),
        receiver: None,
        receiver_local: None,
        params: vec![KParam {
            local: LocalId(0),
            name: "s".into(),
            ty: KType::not_null(str_jty.clone()),
            default: Some(param_default),
            vararg: false,
        }],
        ret: KType::not_null(JType::VOID),
    }));

    let mut top_class = ClassAst::new(c0, dexrs_model::TypeId(1), AccessFlags::PUBLIC);
    top_class.members = vec![MemberAst::Method(top_method)];
    let unit = UnitAst::new(c0, vec![top_class, anon_class]);

    assert_eq!(
        count_concat(&unit, Some(str_ty)),
        2,
        "count_concat must visit both HideKind::Anonymous bodies and method.kotlin param defaults"
    );

    let entries = vec![
        CensusEntry {
            construct: Construct::ResumeBeforeInvoke,
            instance: Instance::Site {
                method: anon_m,
                at: CodeUnit(4),
            },
        },
        CensusEntry {
            construct: Construct::ResumeBeforeInvoke,
            instance: Instance::Site {
                method: m0,
                at: CodeUnit(12),
            },
        },
    ];
    let rt = RuntimeMap::default();
    let judged = judge_unit(
        &entries,
        &unit,
        &rt,
        Some(str_ty),
        true,
        true,
        OwnerSet::EMPTY,
        &|_| false,
    );
    assert_eq!(
        judged.get(Construct::ResumeBeforeInvoke).rewritten,
        0,
        "unrewritten sites inside anonymous class or param default must not count as rewritten"
    );
    assert_eq!(
        judged
            .get(Construct::ResumeBeforeInvoke)
            .kotlin_not_rewritten,
        2
    );
}

// ---------------------------------------------------------------------------------------
// Mini DEX 035 + ZIP builder for adversarial and boundary tests.

struct MiniMethod {
    name: String,
    proto: (String, Vec<String>),
    access: u32,
    registers: u16,
    ins: u16,
    outs: u16,
    /// Dalvik code units, with optional symbolic patchups resolved after tables are sorted.
    insns: Vec<u16>,
    /// `(word_index, Patch)` resolving string/type/field/method ids into `insns[word_index]`.
    patches: Vec<(usize, DexPatch)>,
}

enum DexPatch {
    String(String),
    Type(String),
    Field(String, String, String),
    Method(String, String, String, Vec<String>),
}

struct MiniField {
    name: String,
    ty: String,
    access: u32,
}

struct MiniMeta {
    kind: i32,
    d1: Vec<Vec<u16>>,
    d2: Vec<String>,
    xs: Option<String>,
}

struct MiniClass {
    desc: String,
    super_desc: Option<String>,
    access: u32,
    source_file: Option<String>,
    fields: Vec<MiniField>,
    methods: Vec<MiniMethod>,
    meta: Option<MiniMeta>,
}

#[derive(Default)]
struct MiniDex {
    extra_types: Vec<String>,
    classes: Vec<MiniClass>,
}

impl MiniDex {
    fn build(&self) -> Vec<u8> {
        use std::collections::BTreeSet;

        let mut strings: BTreeSet<Vec<u8>> = BTreeSet::new();
        let mut types: BTreeSet<String> = BTreeSet::new();
        let mut protos: BTreeSet<(String, Vec<String>)> = BTreeSet::new();
        let mut fields: BTreeSet<(String, String, String)> = BTreeSet::new();
        let mut methods: BTreeSet<(String, String, String, Vec<String>)> = BTreeSet::new();

        let add_str = |s: &str, set: &mut BTreeSet<Vec<u8>>| {
            set.insert(dexrs_format::mutf8::encode(s));
        };
        let add_utf16_str = |units: &[u16], set: &mut BTreeSet<Vec<u8>>| {
            let mut out = Vec::new();
            for &u in units {
                if u == 0 {
                    out.extend_from_slice(&[0xc0, 0x80]);
                } else if u < 0x80 {
                    out.push(u as u8);
                } else if u < 0x800 {
                    out.push(0xc0 | ((u >> 6) as u8));
                    out.push(0x80 | ((u & 0x3f) as u8));
                } else {
                    out.push(0xe0 | ((u >> 12) as u8));
                    out.push(0x80 | (((u >> 6) & 0x3f) as u8));
                    out.push(0x80 | ((u & 0x3f) as u8));
                }
            }
            set.insert(out);
        };
        let shorty_of = |ret: &str, params: &[String]| -> String {
            let ch = |d: &str| match d.as_bytes().first().copied().unwrap_or(b'L') {
                b'[' => 'L',
                b => b as char,
            };
            let mut s = String::with_capacity(1 + params.len());
            s.push(ch(ret));
            for p in params {
                s.push(ch(p));
            }
            s
        };

        for t in &self.extra_types {
            types.insert(t.clone());
        }
        types.insert("Ljava/lang/Object;".to_owned());
        for c in &self.classes {
            types.insert(c.desc.clone());
            if let Some(sup) = &c.super_desc {
                types.insert(sup.clone());
            }
            if let Some(sf) = &c.source_file {
                add_str(sf, &mut strings);
            }
            for f in &c.fields {
                types.insert(f.ty.clone());
                fields.insert((c.desc.clone(), f.name.clone(), f.ty.clone()));
            }
            for m in &c.methods {
                types.insert(m.proto.0.clone());
                for p in &m.proto.1 {
                    types.insert(p.clone());
                }
                protos.insert(m.proto.clone());
                methods.insert((
                    c.desc.clone(),
                    m.name.clone(),
                    m.proto.0.clone(),
                    m.proto.1.clone(),
                ));
                for (_, patch) in &m.patches {
                    match patch {
                        DexPatch::String(s) => add_str(s, &mut strings),
                        DexPatch::Type(t) => {
                            types.insert(t.clone());
                        }
                        DexPatch::Field(cls, nm, ty) => {
                            types.insert(cls.clone());
                            types.insert(ty.clone());
                            fields.insert((cls.clone(), nm.clone(), ty.clone()));
                        }
                        DexPatch::Method(cls, nm, ret, ps) => {
                            types.insert(cls.clone());
                            types.insert(ret.clone());
                            for p in ps {
                                types.insert(p.clone());
                            }
                            protos.insert((ret.clone(), ps.clone()));
                            methods.insert((cls.clone(), nm.clone(), ret.clone(), ps.clone()));
                        }
                    }
                }
            }
            if let Some(meta) = &c.meta {
                types.insert("Lkotlin/Metadata;".to_owned());
                for k in ["k", "mv", "d1", "d2", "xs"] {
                    add_str(k, &mut strings);
                }
                for u in &meta.d1 {
                    add_utf16_str(u, &mut strings);
                }
                for s in &meta.d2 {
                    add_str(s, &mut strings);
                }
                if let Some(xs) = &meta.xs {
                    add_str(xs, &mut strings);
                }
            }
        }
        for t in &types {
            add_str(t, &mut strings);
        }
        for (ret, ps) in &protos {
            add_str(&shorty_of(ret, ps), &mut strings);
        }
        for (_, nm, _) in &fields {
            add_str(nm, &mut strings);
        }
        for (_, nm, _, _) in &methods {
            add_str(nm, &mut strings);
        }

        let string_list: Vec<Vec<u8>> = strings.into_iter().collect();
        let str_idx = |bytes: &[u8]| -> u32 {
            string_list
                .binary_search_by(|a| a.as_slice().cmp(bytes))
                .unwrap() as u32
        };
        let str_idx_s = |s: &str| str_idx(&dexrs_format::mutf8::encode(s));

        let mut type_list: Vec<String> = types.into_iter().collect();
        type_list.sort_by_key(|t| str_idx_s(t));
        let type_idx = |t: &str| -> u32 {
            type_list
                .binary_search_by_key(&str_idx_s(t), |x| str_idx_s(x))
                .unwrap() as u32
        };

        let mut proto_list: Vec<(String, Vec<String>)> = protos.into_iter().collect();
        proto_list.sort_by_key(|(ret, ps)| {
            (
                type_idx(ret),
                ps.iter().map(|p| type_idx(p)).collect::<Vec<_>>(),
            )
        });
        let proto_idx = |ret: &str, ps: &[String]| -> u32 {
            let key = (
                type_idx(ret),
                ps.iter().map(|p| type_idx(p)).collect::<Vec<_>>(),
            );
            proto_list
                .binary_search_by_key(&key, |(r, p)| {
                    (type_idx(r), p.iter().map(|x| type_idx(x)).collect())
                })
                .unwrap() as u32
        };

        let mut field_list: Vec<(String, String, String)> = fields.into_iter().collect();
        field_list.sort_by_key(|(c, n, t)| (type_idx(c), str_idx_s(n), type_idx(t)));
        let field_idx = |c: &str, n: &str, t: &str| -> u32 {
            let key = (type_idx(c), str_idx_s(n), type_idx(t));
            field_list
                .binary_search_by_key(&key, |(cc, nn, tt)| {
                    (type_idx(cc), str_idx_s(nn), type_idx(tt))
                })
                .unwrap() as u32
        };

        let mut method_list: Vec<(String, String, String, Vec<String>)> =
            methods.into_iter().collect();
        method_list.sort_by_key(|(c, n, r, ps)| (type_idx(c), str_idx_s(n), proto_idx(r, ps)));
        let method_idx = |c: &str, n: &str, r: &str, ps: &[String]| -> u32 {
            let key = (type_idx(c), str_idx_s(n), proto_idx(r, ps));
            method_list
                .binary_search_by_key(&key, |(cc, nn, rr, pps)| {
                    (type_idx(cc), str_idx_s(nn), proto_idx(rr, pps))
                })
                .unwrap() as u32
        };

        let string_ids_off = 0x70usize;
        let type_ids_off = string_ids_off + 4 * string_list.len();
        let proto_ids_off = type_ids_off + 4 * type_list.len();
        let field_ids_off = proto_ids_off + 12 * proto_list.len();
        let method_ids_off = field_ids_off + 8 * field_list.len();
        let class_defs_off = method_ids_off + 8 * method_list.len();
        let data_base = class_defs_off + 32 * self.classes.len();

        let mut data: Vec<u8> = Vec::new();
        let align4 = |d: &mut Vec<u8>| {
            while d.len() % 4 != 0 {
                d.push(0);
            }
        };

        // String data
        let mut string_offs = Vec::with_capacity(string_list.len());
        for s in &string_list {
            string_offs.push((data_base + data.len()) as u32);
            encode_uleb128(
                dexrs_format::mutf8::utf16_len(s).unwrap_or(s.len()) as u32,
                &mut data,
            );
            data.extend_from_slice(s);
            data.push(0);
        }

        // Proto parameter type_lists
        align4(&mut data);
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

        // Per-class annotations, code items, and class_data items
        let mut class_ann_offs = Vec::with_capacity(self.classes.len());
        let mut class_data_offs = Vec::with_capacity(self.classes.len());

        let write_val_int = |d: &mut Vec<u8>, v: i32| {
            d.push(0x04 | (3 << 5));
            d.extend(v.to_le_bytes());
        };
        let write_val_str = |d: &mut Vec<u8>, idx: u32| {
            let bytes = idx.to_le_bytes();
            let n = 4 - bytes.iter().rev().take_while(|&&b| b == 0).count().min(3);
            d.push(0x17 | (((n as u8) - 1) << 5));
            d.extend(&bytes[..n]);
        };

        for c in &self.classes {
            // Annotations directory
            if let Some(meta) = &c.meta {
                align4(&mut data);
                let item_off = (data_base + data.len()) as u32;
                data.push(1); // VISIBILITY_RUNTIME
                encode_uleb128(type_idx("Lkotlin/Metadata;"), &mut data);
                let mut elem_count = 4u32;
                if meta.xs.is_some() {
                    elem_count += 1;
                }
                encode_uleb128(elem_count, &mut data);
                // k
                encode_uleb128(str_idx_s("k"), &mut data);
                write_val_int(&mut data, meta.kind);
                // mv = [2, 0, 0]
                encode_uleb128(str_idx_s("mv"), &mut data);
                data.push(0x1c);
                encode_uleb128(3, &mut data);
                write_val_int(&mut data, 2);
                write_val_int(&mut data, 0);
                write_val_int(&mut data, 0);
                // d1
                encode_uleb128(str_idx_s("d1"), &mut data);
                data.push(0x1c);
                encode_uleb128(meta.d1.len() as u32, &mut data);
                for u in &meta.d1 {
                    let mut tmp = BTreeSet::new();
                    add_utf16_str(u, &mut tmp);
                    let bytes = tmp.into_iter().next().unwrap();
                    write_val_str(&mut data, str_idx(&bytes));
                }
                // d2
                encode_uleb128(str_idx_s("d2"), &mut data);
                data.push(0x1c);
                encode_uleb128(meta.d2.len() as u32, &mut data);
                for s in &meta.d2 {
                    write_val_str(&mut data, str_idx_s(s));
                }
                // xs
                if let Some(xs) = &meta.xs {
                    encode_uleb128(str_idx_s("xs"), &mut data);
                    write_val_str(&mut data, str_idx_s(xs));
                }
                align4(&mut data);
                let set_off = (data_base + data.len()) as u32;
                data.extend(1u32.to_le_bytes());
                data.extend(item_off.to_le_bytes());
                let dir_off = (data_base + data.len()) as u32;
                data.extend(set_off.to_le_bytes());
                data.extend([0u8; 12]);
                class_ann_offs.push(dir_off);
            } else {
                class_ann_offs.push(0u32);
            }

            // Code items + class_data
            if c.fields.is_empty() && c.methods.is_empty() {
                class_data_offs.push(0u32);
                continue;
            }
            let mut static_fields: Vec<(u32, u32)> = Vec::new();
            let mut inst_fields: Vec<(u32, u32)> = Vec::new();
            for f in &c.fields {
                let fid = field_idx(&c.desc, &f.name, &f.ty);
                if f.access & 0x0008 != 0 {
                    static_fields.push((fid, f.access));
                } else {
                    inst_fields.push((fid, f.access));
                }
            }
            static_fields.sort_by_key(|&(id, _)| id);
            inst_fields.sort_by_key(|&(id, _)| id);

            let mut direct_methods: Vec<(u32, u32, u32)> = Vec::new();
            let mut virtual_methods: Vec<(u32, u32, u32)> = Vec::new();
            for m in &c.methods {
                let mid = method_idx(&c.desc, &m.name, &m.proto.0, &m.proto.1);
                let code_off = if m.insns.is_empty() {
                    0u32
                } else {
                    align4(&mut data);
                    let off = (data_base + data.len()) as u32;
                    let mut words = m.insns.clone();
                    for (pos, patch) in &m.patches {
                        let val = match patch {
                            DexPatch::String(s) => str_idx_s(s),
                            DexPatch::Type(t) => type_idx(t),
                            DexPatch::Field(fc, fnm, ft) => field_idx(fc, fnm, ft),
                            DexPatch::Method(mc, mn, mr, mps) => method_idx(mc, mn, mr, mps),
                        };
                        words[*pos] = val as u16;
                    }
                    data.extend(m.registers.to_le_bytes());
                    data.extend(m.ins.to_le_bytes());
                    data.extend(m.outs.to_le_bytes());
                    data.extend(0u16.to_le_bytes()); // tries_size
                    data.extend(0u32.to_le_bytes()); // debug_info_off
                    data.extend((words.len() as u32).to_le_bytes());
                    for w in words {
                        data.extend(w.to_le_bytes());
                    }
                    off
                };
                let is_direct = (m.access & 0x000a) != 0 || (m.access & 0x10000) != 0;
                if is_direct {
                    direct_methods.push((mid, m.access, code_off));
                } else {
                    virtual_methods.push((mid, m.access, code_off));
                }
            }
            direct_methods.sort_by_key(|&(id, _, _)| id);
            virtual_methods.sort_by_key(|&(id, _, _)| id);

            let cd_off = (data_base + data.len()) as u32;
            encode_uleb128(static_fields.len() as u32, &mut data);
            encode_uleb128(inst_fields.len() as u32, &mut data);
            encode_uleb128(direct_methods.len() as u32, &mut data);
            encode_uleb128(virtual_methods.len() as u32, &mut data);
            let mut prev = 0u32;
            for (fid, acc) in static_fields {
                encode_uleb128(fid - prev, &mut data);
                encode_uleb128(acc, &mut data);
                prev = fid;
            }
            prev = 0;
            for (fid, acc) in inst_fields {
                encode_uleb128(fid - prev, &mut data);
                encode_uleb128(acc, &mut data);
                prev = fid;
            }
            prev = 0;
            for (mid, acc, coff) in direct_methods {
                encode_uleb128(mid - prev, &mut data);
                encode_uleb128(acc, &mut data);
                encode_uleb128(coff, &mut data);
                prev = mid;
            }
            prev = 0;
            for (mid, acc, coff) in virtual_methods {
                encode_uleb128(mid - prev, &mut data);
                encode_uleb128(acc, &mut data);
                encode_uleb128(coff, &mut data);
                prev = mid;
            }
            class_data_offs.push(cd_off);
        }

        align4(&mut data);
        let map_off = (data_base + data.len()) as u32;
        let mut map: Vec<(u16, usize, usize)> = vec![(0x0000, 1, 0)];
        if !string_list.is_empty() {
            map.push((0x0001, string_list.len(), string_ids_off));
        }
        if !type_list.is_empty() {
            map.push((0x0002, type_list.len(), type_ids_off));
        }
        if !proto_list.is_empty() {
            map.push((0x0003, proto_list.len(), proto_ids_off));
        }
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
        data.extend((map.len() as u32).to_le_bytes());
        for (kind, count, at) in map {
            data.extend(kind.to_le_bytes());
            data.extend([0u8, 0]);
            data.extend((count as u32).to_le_bytes());
            data.extend((at as u32).to_le_bytes());
        }

        let mut out = vec![0u8; data_base];
        let u32_at = |buf: &mut [u8], at: usize, v: u32| {
            buf[at..at + 4].copy_from_slice(&v.to_le_bytes());
        };
        let u16_at = |buf: &mut [u8], at: usize, v: u16| {
            buf[at..at + 2].copy_from_slice(&v.to_le_bytes());
        };
        out[..8].copy_from_slice(b"dex\n035\0");
        u32_at(&mut out, 32, (data_base + data.len()) as u32);
        u32_at(&mut out, 36, 0x70);
        u32_at(&mut out, 40, 0x1234_5678);
        u32_at(&mut out, 52, map_off);
        u32_at(&mut out, 56, string_list.len() as u32);
        u32_at(
            &mut out,
            60,
            if string_list.is_empty() {
                0
            } else {
                string_ids_off as u32
            },
        );
        u32_at(&mut out, 64, type_list.len() as u32);
        u32_at(
            &mut out,
            68,
            if type_list.is_empty() {
                0
            } else {
                type_ids_off as u32
            },
        );
        u32_at(&mut out, 72, proto_list.len() as u32);
        u32_at(
            &mut out,
            76,
            if proto_list.is_empty() {
                0
            } else {
                proto_ids_off as u32
            },
        );
        u32_at(&mut out, 80, field_list.len() as u32);
        u32_at(
            &mut out,
            84,
            if field_list.is_empty() {
                0
            } else {
                field_ids_off as u32
            },
        );
        u32_at(&mut out, 88, method_list.len() as u32);
        u32_at(
            &mut out,
            92,
            if method_list.is_empty() {
                0
            } else {
                method_ids_off as u32
            },
        );
        u32_at(&mut out, 96, self.classes.len() as u32);
        u32_at(
            &mut out,
            100,
            if self.classes.is_empty() {
                0
            } else {
                class_defs_off as u32
            },
        );
        u32_at(&mut out, 104, data.len() as u32);
        u32_at(&mut out, 108, data_base as u32);

        for (i, &off) in string_offs.iter().enumerate() {
            u32_at(&mut out, string_ids_off + 4 * i, off);
        }
        for (i, t) in type_list.iter().enumerate() {
            u32_at(&mut out, type_ids_off + 4 * i, str_idx_s(t));
        }
        for (i, ((ret, ps), &poff)) in proto_list.iter().zip(&proto_param_offs).enumerate() {
            let at = proto_ids_off + 12 * i;
            u32_at(&mut out, at, str_idx_s(&shorty_of(ret, ps)));
            u32_at(&mut out, at + 4, type_idx(ret));
            u32_at(&mut out, at + 8, poff);
        }
        for (i, (c, n, t)) in field_list.iter().enumerate() {
            let at = field_ids_off + 8 * i;
            u16_at(&mut out, at, type_idx(c) as u16);
            u16_at(&mut out, at + 2, type_idx(t) as u16);
            u32_at(&mut out, at + 4, str_idx_s(n));
        }
        for (i, (c, n, r, ps)) in method_list.iter().enumerate() {
            let at = method_ids_off + 8 * i;
            u16_at(&mut out, at, type_idx(c) as u16);
            u16_at(&mut out, at + 2, proto_idx(r, ps) as u16);
            u32_at(&mut out, at + 4, str_idx_s(n));
        }
        for (i, ((c, &ann_off), &cd_off)) in self
            .classes
            .iter()
            .zip(&class_ann_offs)
            .zip(&class_data_offs)
            .enumerate()
        {
            let at = class_defs_off + 32 * i;
            u32_at(&mut out, at, type_idx(&c.desc));
            u32_at(&mut out, at + 4, c.access);
            u32_at(
                &mut out,
                at + 8,
                c.super_desc.as_deref().map_or(u32::MAX, type_idx),
            );
            u32_at(&mut out, at + 12, 0); // interfaces_off
            u32_at(
                &mut out,
                at + 16,
                c.source_file.as_deref().map_or(u32::MAX, str_idx_s),
            );
            u32_at(&mut out, at + 20, ann_off);
            u32_at(&mut out, at + 24, cd_off);
            u32_at(&mut out, at + 28, 0); // static_values_off
        }

        out.extend(data);
        let checksum = adler32(&out[12..]);
        u32_at(&mut out, 8, checksum);
        out
    }
}

fn run_mini_dex<R>(bytes: &[u8], f: impl FnOnce(&Program<'_>) -> R) -> R {
    let dex = Dex::open(bytes).expect("open crafted dex");
    let mut program = Program::new();
    program
        .add_dex("classes.dex", dex, Role::Primary)
        .expect("add_dex");
    program.finish().expect("finish");
    program.build_xrefs();
    f(&program)
}

/// Builds a minimal RFC 1951 fixed-Huffman deflate stream encoding `total_zeros` zero bytes
/// (~1 KB for 1 MiB of zeros).
fn deflate_zeros(total_zeros: usize) -> Vec<u8> {
    struct BitWriter {
        out: Vec<u8>,
        cur: u8,
        bits: u8,
    }
    impl BitWriter {
        fn push_bits(&mut self, val: u32, n: u8) {
            for i in 0..n {
                if (val >> i) & 1 != 0 {
                    self.cur |= 1 << self.bits;
                }
                self.bits += 1;
                if self.bits == 8 {
                    self.out.push(self.cur);
                    self.cur = 0;
                    self.bits = 0;
                }
            }
        }
        fn push_rev_bits(&mut self, val: u32, n: u8) {
            for i in (0..n).rev() {
                if (val >> i) & 1 != 0 {
                    self.cur |= 1 << self.bits;
                }
                self.bits += 1;
                if self.bits == 8 {
                    self.out.push(self.cur);
                    self.cur = 0;
                    self.bits = 0;
                }
            }
        }
        fn finish(mut self) -> Vec<u8> {
            if self.bits > 0 {
                self.out.push(self.cur);
            }
            self.out
        }
    }
    let mut bw = BitWriter {
        out: Vec::new(),
        cur: 0,
        bits: 0,
    };
    // BFINAL=1, BTYPE=01 (fixed Huffman)
    bw.push_bits(1, 1);
    bw.push_bits(1, 2);
    if total_zeros > 0 {
        // Literal 0 -> 8-bit fixed code 00110000 (0x30)
        bw.push_rev_bits(0x30, 8);
        let mut left = total_zeros - 1;
        while left >= 258 {
            // Length 258 = symbol 285 -> 8-bit fixed code 11000101 (0xC5), 0 extra bits
            bw.push_rev_bits(0xC5, 8);
            // Distance 1 = symbol 0 -> 5-bit code 00000
            bw.push_rev_bits(0, 5);
            left -= 258;
        }
        while left > 0 {
            bw.push_rev_bits(0x30, 8);
            left -= 1;
        }
    }
    // End of block = symbol 256 -> 7-bit fixed code 0000000
    bw.push_rev_bits(0, 7);
    bw.finish()
}

/// Builds a hostile overlapping ZIP archive where `count` entries all point to one shared 1 MiB
/// deflated block of zeros, plus one malformed `.class` entry (`p/Bad.class`).
fn build_overlapping_zip_bomb(count: usize) -> Vec<u8> {
    let uncomp_len: u32 = 1 << 20;
    let deflated = deflate_zeros(uncomp_len as usize);
    let comp_len = deflated.len() as u32;
    let crc = dexrs_container::crc32(&vec![0u8; uncomp_len as usize]);

    let mut zip = Vec::new();
    // Single shared local file header for the overlapping entries.
    let shared_lfh_off = 0u32;
    let first_name = b"p/C00000.class";
    zip.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
    zip.extend_from_slice(&20u16.to_le_bytes());
    zip.extend_from_slice(&0u16.to_le_bytes());
    zip.extend_from_slice(&8u16.to_le_bytes()); // Deflate
    zip.extend_from_slice(&0u32.to_le_bytes()); // mod time/date
    zip.extend_from_slice(&crc.to_le_bytes());
    zip.extend_from_slice(&comp_len.to_le_bytes());
    zip.extend_from_slice(&uncomp_len.to_le_bytes());
    zip.extend_from_slice(&(first_name.len() as u16).to_le_bytes());
    zip.extend_from_slice(&0u16.to_le_bytes());
    zip.extend_from_slice(first_name);
    zip.extend_from_slice(&deflated);

    // One stored malformed class file entry `p/Bad.class`.
    let bad_lfh_off = zip.len() as u32;
    let bad_name = b"p/Bad.class";
    let bad_data = b"NOT_A_CLASS_FILE";
    let bad_crc = dexrs_container::crc32(bad_data);
    zip.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
    zip.extend_from_slice(&20u16.to_le_bytes());
    zip.extend_from_slice(&0u16.to_le_bytes());
    zip.extend_from_slice(&0u16.to_le_bytes()); // Stored
    zip.extend_from_slice(&0u32.to_le_bytes());
    zip.extend_from_slice(&bad_crc.to_le_bytes());
    zip.extend_from_slice(&(bad_data.len() as u32).to_le_bytes());
    zip.extend_from_slice(&(bad_data.len() as u32).to_le_bytes());
    zip.extend_from_slice(&(bad_name.len() as u16).to_le_bytes());
    zip.extend_from_slice(&0u16.to_le_bytes());
    zip.extend_from_slice(bad_name);
    zip.extend_from_slice(bad_data);

    // Central directory: `count` overlapping entries + `p/Bad.class`.
    let cd_off = zip.len() as u32;
    for i in 0..count {
        let name = format!("p/C{i:05}.class");
        zip.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
        zip.extend_from_slice(&20u16.to_le_bytes());
        zip.extend_from_slice(&20u16.to_le_bytes());
        zip.extend_from_slice(&0u16.to_le_bytes());
        zip.extend_from_slice(&8u16.to_le_bytes()); // Deflate
        zip.extend_from_slice(&0u32.to_le_bytes());
        zip.extend_from_slice(&crc.to_le_bytes());
        zip.extend_from_slice(&comp_len.to_le_bytes());
        zip.extend_from_slice(&uncomp_len.to_le_bytes());
        zip.extend_from_slice(&(name.len() as u16).to_le_bytes());
        zip.extend_from_slice(&0u16.to_le_bytes());
        zip.extend_from_slice(&0u16.to_le_bytes());
        zip.extend_from_slice(&0u16.to_le_bytes());
        zip.extend_from_slice(&0u16.to_le_bytes());
        zip.extend_from_slice(&0u32.to_le_bytes());
        zip.extend_from_slice(&shared_lfh_off.to_le_bytes());
        zip.extend_from_slice(name.as_bytes());
    }
    zip.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
    zip.extend_from_slice(&20u16.to_le_bytes());
    zip.extend_from_slice(&20u16.to_le_bytes());
    zip.extend_from_slice(&0u16.to_le_bytes());
    zip.extend_from_slice(&0u16.to_le_bytes());
    zip.extend_from_slice(&0u32.to_le_bytes());
    zip.extend_from_slice(&bad_crc.to_le_bytes());
    zip.extend_from_slice(&(bad_data.len() as u32).to_le_bytes());
    zip.extend_from_slice(&(bad_data.len() as u32).to_le_bytes());
    zip.extend_from_slice(&(bad_name.len() as u16).to_le_bytes());
    zip.extend_from_slice(&0u16.to_le_bytes());
    zip.extend_from_slice(&0u16.to_le_bytes());
    zip.extend_from_slice(&0u16.to_le_bytes());
    zip.extend_from_slice(&0u16.to_le_bytes());
    zip.extend_from_slice(&0u32.to_le_bytes());
    zip.extend_from_slice(&bad_lfh_off.to_le_bytes());
    zip.extend_from_slice(bad_name);

    let cd_size = (zip.len() as u32) - cd_off;
    let total_entries = (count + 1) as u16;
    zip.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
    zip.extend_from_slice(&0u16.to_le_bytes());
    zip.extend_from_slice(&0u16.to_le_bytes());
    zip.extend_from_slice(&total_entries.to_le_bytes());
    zip.extend_from_slice(&total_entries.to_le_bytes());
    zip.extend_from_slice(&cd_size.to_le_bytes());
    zip.extend_from_slice(&cd_off.to_le_bytes());
    zip.extend_from_slice(&0u16.to_le_bytes());
    zip
}

#[test]
fn adversarial_overlapping_zip_bomb_and_malformed_classfile_in_kotlin_lib() {
    let zip_bytes = build_overlapping_zip_bomb(100);
    assert!(
        zip_bytes.len() < 16_384,
        "overlapping bomb should be tiny, got {} bytes",
        zip_bytes.len()
    );
    let scratch = dexrs_testkit::ScratchDir::new("k1plan-zip-bomb");
    let jar_path = scratch.path().join("bomb.jar");
    std::fs::write(&jar_path, &zip_bytes).expect("write bomb.jar");

    let mut dex = MiniDex::default();
    for i in 0..100 {
        dex.extra_types.push(format!("Lp/C{i:05};"));
    }
    dex.extra_types.push("Lp/Bad;".to_owned());
    let dex_bytes = dex.build();

    // (1) Tight fuel: must charge fuel and stop immediately without inflating 100 MiB.
    run_mini_dex(&dex_bytes, |program| {
        let opts = KotlinOptions {
            compose_plain: false,
            libraries: vec![jar_path.clone()],
            budgets: KotlinBudgets {
                plan: 100,
                method: 100,
            },
            ..KotlinOptions::default()
        };
        let mut fuel = Fuel::new(100);
        let lift = |m| plan_util::lift_method(program, m);
        let kp = plan(program, &opts, &lift, &mut fuel);
        assert!(
            kp.plan_budget_exhausted(),
            "tiny fuel must exhaust on hostile --kotlin-lib jar"
        );
        assert!(
            fuel.remaining() < 100,
            "library loading must spend plan fuel"
        );
    });

    // (2) Full fuel: cumulative expansion ratio check must block inflating all 100 MiB.
    run_mini_dex(&dex_bytes, |program| {
        let opts = KotlinOptions {
            compose_plain: false,
            libraries: vec![jar_path.clone()],
            budgets: KotlinBudgets::DEFAULT,
            ..KotlinOptions::default()
        };
        let mut fuel = Fuel::new(opts.budgets.plan);
        let lift = |m| plan_util::lift_method(program, m);
        let kp = plan(program, &opts, &lift, &mut fuel);
        assert_eq!(kp.library().jars().len(), 1);
        assert!(
            kp.library().load_errors().len() >= 90,
            "cumulative ratio check and malformed class must produce load errors, got {}",
            kp.library().load_errors().len()
        );
        assert_eq!(kp.library().class_count(), 0);
    });
}

#[test]
fn adversarial_deep_and_cyclic_class_hierarchies() {
    let mut dex = MiniDex::default();
    dex.extra_types
        .push("Lkotlin/coroutines/jvm/internal/ContinuationImpl;".to_owned());
    dex.extra_types
        .push("Lkotlin/jvm/internal/Lambda;".to_owned());
    dex.extra_types
        .push("Lkotlin/jvm/internal/FunctionReferenceImpl;".to_owned());

    // 500-deep linear chain C_0 -> C_1 -> ... -> C_499 -> Object.
    let n = 500usize;
    for i in 0..n {
        let sup = if i + 1 < n {
            format!("Ldeep/C{};", i + 1)
        } else {
            "Ljava/lang/Object;".to_owned()
        };
        dex.classes.push(MiniClass {
            desc: format!("Ldeep/C{i};"),
            super_desc: Some(sup),
            access: 0x0001,
            source_file: None,
            fields: Vec::new(),
            methods: Vec::new(),
            meta: None,
        });
    }
    // Cyclic hierarchy CycA -> CycB -> CycA.
    dex.classes.push(MiniClass {
        desc: "Ldeep/CycA;".to_owned(),
        super_desc: Some("Ldeep/CycB;".to_owned()),
        access: 0x0001,
        source_file: None,
        fields: Vec::new(),
        methods: Vec::new(),
        meta: None,
    });
    dex.classes.push(MiniClass {
        desc: "Ldeep/CycB;".to_owned(),
        super_desc: Some("Ldeep/CycA;".to_owned()),
        access: 0x0001,
        source_file: None,
        fields: Vec::new(),
        methods: Vec::new(),
        meta: None,
    });

    let bytes = dex.build();
    run_mini_dex(&bytes, |program| {
        let opts = KotlinOptions::default();
        let mut fuel = Fuel::new(opts.budgets.plan);
        let lift = |m| plan_util::lift_method(program, m);
        let kp = plan(program, &opts, &lift, &mut fuel);
        assert!(kp.facts().machines().is_empty());
        assert!(kp.facts().kotlin_class_lambdas().is_empty());
        assert!(kp.facts().function_references().is_empty());
    });
}

/// Builds a `StringTableTypes` message exposing `count` entries from `d2[0..count]`.
fn d2_string_table(count: i32) -> Pb {
    Pb::default().msg(
        PbStringTableTypes::RECORD,
        &Pb::default().int(PbStringTableRecord::RANGE, count),
    )
}

/// Builds a `k = 2` `FileFacade` metadata declaring one `suspend fun f(): Any?` with JVM
/// signature `f(Lkotlin/coroutines/Continuation;)Ljava/lang/Object;`.
fn suspend_facade_meta() -> MiniMeta {
    // d2 = ["f", "(Lkotlin/coroutines/Continuation;)Ljava/lang/Object;", "kotlin/Any"]
    let st = d2_string_table(3);
    // KmType: nullable = true (1), class_name = 2 ("kotlin/Any")
    let ret_ty = Pb::default()
        .int(PbType::NULLABLE, 1)
        .int(PbType::CLASS_NAME, 2);
    // JvmMethodSignature: name = 0 ("f"), desc = 1
    let jvm_sig = Pb::default()
        .int(PbJvmMethodSignature::NAME_FIELD, 0)
        .int(PbJvmMethodSignature::DESC, 1);
    // KmFunction: flags = public(6) | suspend(1 << 13), name = 0, return_type, ext 100 = jvm_sig
    let fn_flags: i32 = 6 | (1 << 13);
    let km_fn = Pb::default()
        .int(PbFunction::FLAGS, fn_flags)
        .int(PbFunction::NAME_FIELD, 0)
        .msg(PbFunction::RETURN_TYPE, &ret_ty)
        .msg(100, &jvm_sig);
    // Package: function = km_fn
    let pkg = Pb::default().msg(PbPackage::FUNCTION, &km_fn);
    MiniMeta {
        kind: 2,
        d1: vec![st.jvm_d1(&pkg)],
        d2: vec![
            "f".to_owned(),
            "(Lkotlin/coroutines/Continuation;)Ljava/lang/Object;".to_owned(),
            "kotlin/Any".to_owned(),
        ],
        xs: None,
    }
}

#[test]
fn long_chain_and_cycle_owner_set_exact_fixpoint() {
    // 45 file-facade units U_0..U_44 where U_i.f calls suspend U_{i+1}.f, and U_44 has a
    // non-empty `<clinit>` (`clinit: stub` -> K2a). Plus a cycle U_45 <-> U_46 where U_46 also
    // calls U_44.f. U_0 is 44 hops away from U_44 (past the old clamped cap of 33).
    let chain_len = 45usize;
    let total = chain_len + 2;
    let mut dex = MiniDex::default();
    dex.extra_types
        .push("Lkotlin/coroutines/Continuation;".to_owned());

    let cont = "Lkotlin/coroutines/Continuation;".to_owned();
    let obj = "Ljava/lang/Object;".to_owned();

    for i in 0..total {
        let desc = format!("Lchain/U{i:02}Kt;");
        let mut methods = Vec::new();
        if i < chain_len - 1 {
            let next_desc = format!("Lchain/U{:02}Kt;", i + 1);
            // invoke-static {v0}, next_desc.f(Cont)Object; move-result-object v0; return-object v0
            methods.push(MiniMethod {
                name: "f".to_owned(),
                proto: (obj.clone(), vec![cont.clone()]),
                access: 0x0009, // public static
                registers: 1,
                ins: 1,
                outs: 1,
                insns: vec![0x1071, 0x0000, 0x0000, 0x000c, 0x0011],
                patches: vec![(
                    1,
                    DexPatch::Method(next_desc, "f".to_owned(), obj.clone(), vec![cont.clone()]),
                )],
            });
        } else if i == chain_len - 1 {
            // U_44: leaf suspend function + non-empty `<clinit>` (const/4 v0, 1; sput v0, X; return-void)
            methods.push(MiniMethod {
                name: "f".to_owned(),
                proto: (obj.clone(), vec![cont.clone()]),
                access: 0x0009,
                registers: 1,
                ins: 1,
                outs: 0,
                insns: vec![0x0011], // return-object v0
                patches: Vec::new(),
            });
            methods.push(MiniMethod {
                name: "<clinit>".to_owned(),
                proto: ("V".to_owned(), Vec::new()),
                access: 0x10008, // static constructor
                registers: 1,
                ins: 0,
                outs: 0,
                insns: vec![0x1012, 0x0067, 0x0000, 0x000e], // const/4 v0, 1; sput v0, X; return-void
                patches: vec![(
                    2,
                    DexPatch::Field(desc.clone(), "X".to_owned(), "I".to_owned()),
                )],
            });
        } else if i == chain_len {
            // U_45 calls U_46 (cycle)
            let peer = format!("Lchain/U{:02}Kt;", chain_len + 1);
            methods.push(MiniMethod {
                name: "f".to_owned(),
                proto: (obj.clone(), vec![cont.clone()]),
                access: 0x0009,
                registers: 1,
                ins: 1,
                outs: 1,
                insns: vec![0x1071, 0x0000, 0x0000, 0x000c, 0x0011],
                patches: vec![(
                    1,
                    DexPatch::Method(peer, "f".to_owned(), obj.clone(), vec![cont.clone()]),
                )],
            });
        } else {
            // U_46 calls U_45 AND U_44
            let peer = format!("Lchain/U{chain_len:02}Kt;");
            let leaf = format!("Lchain/U{:02}Kt;", chain_len - 1);
            methods.push(MiniMethod {
                name: "f".to_owned(),
                proto: (obj.clone(), vec![cont.clone()]),
                access: 0x0009,
                registers: 1,
                ins: 1,
                outs: 1,
                insns: vec![
                    0x1071, 0x0000, 0x0000, 0x1071, 0x0000, 0x0000, 0x000c, 0x0011,
                ],
                patches: vec![
                    (
                        1,
                        DexPatch::Method(peer, "f".to_owned(), obj.clone(), vec![cont.clone()]),
                    ),
                    (
                        4,
                        DexPatch::Method(leaf, "f".to_owned(), obj.clone(), vec![cont.clone()]),
                    ),
                ],
            });
        }
        let fields = if i == chain_len - 1 {
            vec![MiniField {
                name: "X".to_owned(),
                ty: "I".to_owned(),
                access: 0x0009,
            }]
        } else {
            Vec::new()
        };
        dex.classes.push(MiniClass {
            desc,
            super_desc: Some("Ljava/lang/Object;".to_owned()),
            access: 0x0011,
            source_file: None,
            fields,
            methods,
            meta: Some(suspend_facade_meta()),
        });
    }

    let bytes = dex.build();
    run_mini_dex(&bytes, |program| {
        let unit_plan = plan_util::build_units(program);
        let opts = KotlinOptions::default();
        let mut fuel = Fuel::new(opts.budgets.plan);
        let lift = |m| plan_util::lift_method(program, m);
        let kp = plan(program, &opts, &lift, &mut fuel);
        let ku = languages(&kp, program, unit_plan.units(), None, &lift, &mut fuel);

        assert_eq!(ku.counts().units, total as u64);
        assert_eq!(ku.counts().kotlin, 0);
        assert_eq!(ku.counts().java, total as u64);

        let u0_cid = program
            .class_id(program.symbols().lookup_type("Lchain/U00Kt;").unwrap())
            .unwrap();
        let u0 = unit_plan.unit_of(u0_cid).unwrap();
        let owners0 = ku.owners(u0);
        assert!(
            owners0.contains(KotlinStage::K2a) && owners0.contains(KotlinStage::K4),
            "U_0 (44 hops from U_44) must receive K2a+K4 via exact least fixpoint, got {owners0}"
        );

        let u45_cid = program
            .class_id(program.symbols().lookup_type("Lchain/U45Kt;").unwrap())
            .unwrap();
        let u45 = unit_plan.unit_of(u45_cid).unwrap();
        let owners45 = ku.owners(u45);
        assert!(
            owners45.contains(KotlinStage::K2a) && owners45.contains(KotlinStage::K4),
            "cyclic U_45 must receive K2a+K4, got {owners45}"
        );
    });
}

#[test]
fn runtime_unit_deduplicates_multiple_string_xrefs_and_allows_no_ctor() {
    // Obfuscated Unit-shaped class `La/U;`: final, 0 `<init>` methods (like R8), `<clinit>`
    // allocates `new La/U;` and stores into `a`, and `toString()` loads `"kotlin.Unit"` twice.
    let mut dex = MiniDex::default();
    dex.classes.push(MiniClass {
        desc: "La/U;".to_owned(),
        super_desc: Some("Ljava/lang/Object;".to_owned()),
        access: 0x0011, // public final
        source_file: None,
        fields: vec![MiniField {
            name: "a".to_owned(),
            ty: "La/U;".to_owned(),
            access: 0x0019, // public static final
        }],
        methods: vec![
            MiniMethod {
                name: "<clinit>".to_owned(),
                proto: ("V".to_owned(), Vec::new()),
                access: 0x10008,
                registers: 1,
                ins: 0,
                outs: 1,
                // new-instance v0, La/U;; invoke-direct {v0}, Object.<init>(); sput-object v0, La/U;->a; return-void
                insns: vec![
                    0x0022, 0x0000, 0x1070, 0x0000, 0x0000, 0x0069, 0x0000, 0x000e,
                ],
                patches: vec![
                    (1, DexPatch::Type("La/U;".to_owned())),
                    (
                        3,
                        DexPatch::Method(
                            "Ljava/lang/Object;".to_owned(),
                            "<init>".to_owned(),
                            "V".to_owned(),
                            Vec::new(),
                        ),
                    ),
                    (
                        6,
                        DexPatch::Field("La/U;".to_owned(), "a".to_owned(), "La/U;".to_owned()),
                    ),
                ],
            },
            MiniMethod {
                name: "toString".to_owned(),
                proto: ("Ljava/lang/String;".to_owned(), Vec::new()),
                access: 0x0011,
                registers: 2,
                ins: 1,
                outs: 0,
                // Two const-string "kotlin.Unit" instructions in the same toString() method.
                insns: vec![0x001a, 0x0000, 0x001a, 0x0000, 0x0011],
                patches: vec![
                    (1, DexPatch::String("kotlin.Unit".to_owned())),
                    (3, DexPatch::String("kotlin.Unit".to_owned())),
                ],
            },
        ],
        meta: None,
    });
    let bytes = dex.build();
    run_mini_dex(&bytes, |program| {
        let opts = KotlinOptions::default();
        let mut fuel = Fuel::new(opts.budgets.plan);
        let lift = |m| plan_util::lift_method(program, m);
        let kp = plan(program, &opts, &lift, &mut fuel);
        assert!(
            kp.runtime().get(RuntimeRole::Unit).is_resolved(),
            "Unit with duplicate string xrefs and 0 <init> must resolve uniquely, got {:?}",
            kp.runtime().get(RuntimeRole::Unit)
        );
    });
}

/// A static another unit calls stays on its class: an `inner` class has no companion for it
/// (`docs/KOTLIN.md` §5.2, §6.2), a plain class does.
#[test]
fn leftover_static_of_an_inner_class_refuses_the_unit() {
    let mut dex = MiniDex::default();
    let class = |desc: &str, name: &str, flags: i32| {
        let st = d2_string_table(1);
        let cls = Pb::default()
            .int(PbClass::FLAGS, flags)
            .int(PbClass::FQ_NAME, 0);
        MiniClass {
            desc: desc.to_owned(),
            super_desc: Some("Ljava/lang/Object;".to_owned()),
            access: 0x0011,
            source_file: None,
            fields: Vec::new(),
            methods: vec![MiniMethod {
                name: "go".to_owned(),
                proto: ("V".to_owned(), Vec::new()),
                access: 0x1009, // public static synthetic
                registers: 0,
                ins: 0,
                outs: 0,
                insns: vec![0x000e],
                patches: Vec::new(),
            }],
            meta: Some(MiniMeta {
                kind: 1,
                d1: vec![st.jvm_d1(&cls)],
                d2: vec![name.to_owned()],
                xs: None,
            }),
        }
    };
    dex.classes.push(class("Lt/Plain;", "t/Plain", 6));
    dex.classes.push(class("Lt/Outer;", "t/Outer", 6));
    dex.classes
        .push(class("Lt/Outer$In;", "t/Outer.In", 6 | (1 << 9)));
    let call = |at: usize, owner: &str| {
        (
            at,
            DexPatch::Method(
                owner.to_owned(),
                "go".to_owned(),
                "V".to_owned(),
                Vec::new(),
            ),
        )
    };
    dex.classes.push(MiniClass {
        desc: "Lt/Merged;".to_owned(),
        super_desc: Some("Ljava/lang/Object;".to_owned()),
        access: 0x0011,
        source_file: None,
        fields: Vec::new(),
        methods: vec![MiniMethod {
            name: "run".to_owned(),
            proto: ("V".to_owned(), Vec::new()),
            access: 0x0009,
            registers: 0,
            ins: 0,
            outs: 0,
            insns: vec![0x0071, 0x0000, 0x0000, 0x0071, 0x0000, 0x0000, 0x000e],
            patches: vec![call(1, "Lt/Plain;"), call(4, "Lt/Outer$In;")],
        }],
        meta: None,
    });
    let bytes = dex.build();
    run_mini_dex(&bytes, |program| {
        let unit_plan = plan_util::build_units(program);
        let opts = KotlinOptions::default();
        let mut fuel = Fuel::new(opts.budgets.plan);
        let lift = |m| plan_util::lift_method(program, m);
        let kp = plan(program, &opts, &lift, &mut fuel);
        let ku = languages(&kp, program, unit_plan.units(), None, &lift, &mut fuel);
        let reasons = |desc: &str| -> Vec<String> {
            let ty = program.symbols().lookup_type(desc).unwrap();
            let uid = unit_plan.unit_of(program.class_id(ty).unwrap()).unwrap();
            let language = ku.language(uid).expect("candidate unit");
            language
                .reasons
                .iter()
                .map(|r| r.as_str().to_owned())
                .collect()
        };
        assert_eq!(reasons("Lt/Plain;"), Vec::<String>::new());
        assert_eq!(
            reasons("Lt/Outer;"),
            ["no Kotlin form: Lt/Outer$In;: static method go in an inner class"]
        );
    });
}

#[test]
fn check_kotlin_form_and_multifile_forwarder_regressions() {
    // Build a DEX testing:
    // 1. Nested non-metadata class with package-private `<init>()V` -> refused (`package-private method <init>`).
    // 2. Nested non-metadata class extending a synthetic supertype -> refused (`synthetic supertype`).
    // 3. Metadata class with an `open` method whose JVM name differs from its metadata name -> refused (`unproducible JVM name`).
    // 4. k=4 MultiFileClassFacade calling k=5 part method `()I` but returning constant `0` -> refused (`non-forwarder method`).
    let mut dex = MiniDex::default();

    let empty_class_meta = |name: &str| {
        let st = d2_string_table(1);
        let cls = Pb::default()
            .int(PbClass::FLAGS, 6)
            .int(PbClass::FQ_NAME, 0);
        MiniMeta {
            kind: 1,
            d1: vec![st.jvm_d1(&cls)],
            d2: vec![name.to_owned()],
            xs: None,
        }
    };

    // Case 1: Outer1 + Outer1$PkgCtor (package-private `<init>()V`).
    dex.classes.push(MiniClass {
        desc: "Lt/Outer1;".to_owned(),
        super_desc: Some("Ljava/lang/Object;".to_owned()),
        access: 0x0011,
        source_file: None,
        fields: Vec::new(),
        methods: Vec::new(),
        meta: Some(empty_class_meta("t/Outer1")),
    });
    dex.classes.push(MiniClass {
        desc: "Lt/Outer1$PkgCtor;".to_owned(),
        super_desc: Some("Ljava/lang/Object;".to_owned()),
        access: 0x0011,
        source_file: None,
        fields: Vec::new(),
        methods: vec![MiniMethod {
            name: "<init>".to_owned(),
            proto: ("V".to_owned(), Vec::new()),
            access: 0x10000, // package-private constructor (no public/protected/private bit!)
            registers: 1,
            ins: 1,
            outs: 0,
            insns: vec![0x000e],
            patches: Vec::new(),
        }],
        meta: None,
    });

    // Case 2: Synthetic supertype `Lt/SynthBase;` + `Lt/Outer2;` + `Lt/Outer2$Sub;`.
    dex.classes.push(MiniClass {
        desc: "Lt/SynthBase;".to_owned(),
        super_desc: Some("Ljava/lang/Object;".to_owned()),
        access: 0x1001, // public synthetic
        source_file: None,
        fields: Vec::new(),
        methods: Vec::new(),
        meta: None,
    });
    dex.classes.push(MiniClass {
        desc: "Lt/Outer2;".to_owned(),
        super_desc: Some("Ljava/lang/Object;".to_owned()),
        access: 0x0011,
        source_file: None,
        fields: Vec::new(),
        methods: Vec::new(),
        meta: Some(empty_class_meta("t/Outer2")),
    });
    dex.classes.push(MiniClass {
        desc: "Lt/Outer2$Sub;".to_owned(),
        super_desc: Some("Lt/SynthBase;".to_owned()),
        access: 0x0011,
        source_file: None,
        fields: Vec::new(),
        methods: Vec::new(),
        meta: None,
    });

    // Case 3: Metadata class with `open fun foo(): Unit` whose JVM name is `bar` (unproducible via @JvmName).
    {
        // d2 = ["t/OpenBad", "foo", "bar", "()V", "kotlin/Unit"]
        let st = d2_string_table(5);
        let unit_ty = Pb::default().int(PbType::CLASS_NAME, 4);
        let jvm_sig = Pb::default()
            .int(PbJvmMethodSignature::NAME_FIELD, 2)
            .int(PbJvmMethodSignature::DESC, 3); // bar()V
        // Modality::Open = 1 in bits 4..6 (1 << 4 = 16); visibility Public = 2 in bits 1..4 (2 << 1 = 4) -> 20
        let open_fn_flags = 4 | (1 << 4);
        let km_fn = Pb::default()
            .int(PbFunction::FLAGS, open_fn_flags)
            .int(PbFunction::NAME_FIELD, 1) // kotlin name "foo"
            .msg(PbFunction::RETURN_TYPE, &unit_ty)
            .msg(100, &jvm_sig);
        let km_cls = Pb::default()
            .int(PbClass::FLAGS, 20)
            .int(PbClass::FQ_NAME, 0)
            .msg(PbClass::FUNCTION, &km_fn);
        dex.classes.push(MiniClass {
            desc: "Lt/OpenBad;".to_owned(),
            super_desc: Some("Ljava/lang/Object;".to_owned()),
            access: 0x0001,
            source_file: None,
            fields: Vec::new(),
            methods: vec![MiniMethod {
                name: "bar".to_owned(),
                proto: ("V".to_owned(), Vec::new()),
                access: 0x0001,
                registers: 1,
                ins: 1,
                outs: 0,
                insns: vec![0x000e],
                patches: Vec::new(),
            }],
            meta: Some(MiniMeta {
                kind: 1,
                d1: vec![st.jvm_d1(&km_cls)],
                d2: vec![
                    "t/OpenBad".to_owned(),
                    "foo".to_owned(),
                    "bar".to_owned(),
                    "()V".to_owned(),
                    "kotlin/Unit".to_owned(),
                ],
                xs: None,
            }),
        });
    }

    // Case 4: k=4 facade `Lt/BadFac;` calling k=5 part `Lt/BadFac__P;` `g()I` but returning `0`.
    {
        let st = d2_string_table(3);
        let int_ty = Pb::default().int(PbType::CLASS_NAME, 2);
        let jvm_sig = Pb::default()
            .int(PbJvmMethodSignature::NAME_FIELD, 0)
            .int(PbJvmMethodSignature::DESC, 1);
        let km_fn = Pb::default()
            .int(PbFunction::FLAGS, 6)
            .int(PbFunction::NAME_FIELD, 0)
            .msg(PbFunction::RETURN_TYPE, &int_ty)
            .msg(100, &jvm_sig);
        let pkg = Pb::default().msg(PbPackage::FUNCTION, &km_fn);
        dex.classes.push(MiniClass {
            desc: "Lt/BadFac__P;".to_owned(),
            super_desc: Some("Ljava/lang/Object;".to_owned()),
            access: 0x0011,
            source_file: None,
            fields: Vec::new(),
            methods: vec![MiniMethod {
                name: "g".to_owned(),
                proto: ("I".to_owned(), Vec::new()),
                access: 0x0009,
                registers: 1,
                ins: 0,
                outs: 0,
                insns: vec![0x1012, 0x000f], // const/4 v0, 1; return v0
                patches: Vec::new(),
            }],
            meta: Some(MiniMeta {
                kind: 5,
                d1: vec![st.jvm_d1(&pkg)],
                d2: vec!["g".to_owned(), "()I".to_owned(), "kotlin/Int".to_owned()],
                xs: Some("t/BadFac".to_owned()),
            }),
        });
        dex.classes.push(MiniClass {
            desc: "Lt/BadFac;".to_owned(),
            super_desc: Some("Ljava/lang/Object;".to_owned()),
            access: 0x0011,
            source_file: None,
            fields: Vec::new(),
            methods: vec![MiniMethod {
                name: "g".to_owned(),
                proto: ("I".to_owned(), Vec::new()),
                access: 0x0009,
                registers: 1,
                ins: 0,
                outs: 0,
                // Calls BadFac__P.g()I, IGNORES return value, returns const 0!
                insns: vec![0x0071, 0x0000, 0x0000, 0x0012, 0x000f],
                patches: vec![(
                    1,
                    DexPatch::Method(
                        "Lt/BadFac__P;".to_owned(),
                        "g".to_owned(),
                        "I".to_owned(),
                        Vec::new(),
                    ),
                )],
            }],
            meta: Some(MiniMeta {
                kind: 4,
                d1: vec!["t/BadFac__P".encode_utf16().collect()],
                d2: Vec::new(),
                xs: None,
            }),
        });
    }

    // Case 5: a k=4 facade that only forwards, its synthetic k=5 part in its own unit (the test's
    // `build_units` goes by the `$` in the name).
    {
        let st = d2_string_table(3);
        let int_ty = Pb::default().int(PbType::CLASS_NAME, 2);
        let jvm_sig = Pb::default()
            .int(PbJvmMethodSignature::NAME_FIELD, 0)
            .int(PbJvmMethodSignature::DESC, 1);
        let km_fn = Pb::default()
            .int(PbFunction::FLAGS, 6)
            .int(PbFunction::NAME_FIELD, 0)
            .msg(PbFunction::RETURN_TYPE, &int_ty)
            .msg(100, &jvm_sig);
        let pkg = Pb::default().msg(PbPackage::FUNCTION, &km_fn);
        dex.classes.push(MiniClass {
            desc: "Lt/InFac$P;".to_owned(),
            super_desc: Some("Ljava/lang/Object;".to_owned()),
            access: 0x1010,
            source_file: None,
            fields: Vec::new(),
            methods: vec![MiniMethod {
                name: "g".to_owned(),
                proto: ("I".to_owned(), Vec::new()),
                access: 0x0009,
                registers: 1,
                ins: 0,
                outs: 0,
                insns: vec![0x1012, 0x000f], // const/4 v0, 1; return v0
                patches: Vec::new(),
            }],
            meta: Some(MiniMeta {
                kind: 5,
                d1: vec![st.jvm_d1(&pkg)],
                d2: vec!["g".to_owned(), "()I".to_owned(), "kotlin/Int".to_owned()],
                xs: Some("t/InFac".to_owned()),
            }),
        });
        dex.classes.push(MiniClass {
            desc: "Lt/InFac;".to_owned(),
            super_desc: Some("Ljava/lang/Object;".to_owned()),
            access: 0x0011,
            source_file: None,
            fields: Vec::new(),
            methods: vec![MiniMethod {
                name: "g".to_owned(),
                proto: ("I".to_owned(), Vec::new()),
                access: 0x0009,
                registers: 1,
                ins: 0,
                outs: 0,
                insns: vec![0x0071, 0x0000, 0x0000, 0x000a, 0x000f], // return InFac$P.g()
                patches: vec![(
                    1,
                    DexPatch::Method(
                        "Lt/InFac$P;".to_owned(),
                        "g".to_owned(),
                        "I".to_owned(),
                        Vec::new(),
                    ),
                )],
            }],
            meta: Some(MiniMeta {
                kind: 4,
                d1: vec!["t/InFac$P".encode_utf16().collect()],
                d2: Vec::new(),
                xs: None,
            }),
        });
    }

    let bytes = dex.build();
    run_mini_dex(&bytes, |program| {
        let unit_plan = plan_util::build_units(program);
        let opts = KotlinOptions::default();
        let mut fuel = Fuel::new(opts.budgets.plan);
        let lift = |m| plan_util::lift_method(program, m);
        let kp = plan(program, &opts, &lift, &mut fuel);
        let ku = languages(&kp, program, unit_plan.units(), None, &lift, &mut fuel);

        let reasons_of = |desc: &str| -> Vec<String> {
            let cid = program
                .class_id(program.symbols().lookup_type(desc).unwrap())
                .unwrap();
            let uid = unit_plan.unit_of(cid).unwrap();
            ku.language(uid)
                .expect("candidate unit")
                .reasons
                .iter()
                .map(|r| r.as_str().to_owned())
                .collect()
        };

        assert!(
            reasons_of("Lt/Outer1;")
                .iter()
                .any(|r| r.contains("package-private method <init>")),
            "Outer1 must refuse package-private ctor, got {:?}",
            reasons_of("Lt/Outer1;")
        );
        assert!(
            reasons_of("Lt/Outer2;")
                .iter()
                .any(|r| r.contains("synthetic supertype")),
            "Outer2 must refuse synthetic supertype, got {:?}",
            reasons_of("Lt/Outer2;")
        );
        assert!(
            reasons_of("Lt/OpenBad;")
                .iter()
                .any(|r| r.contains("unproducible JVM name bar")),
            "OpenBad must refuse unproducible JVM name on open method, got {:?}",
            reasons_of("Lt/OpenBad;")
        );
        assert!(
            reasons_of("Lt/BadFac;")
                .iter()
                .any(|r| r == "multi-file facade: non-forwarder method"),
            "BadFac ignoring part return value must be refused as non-forwarder, got {:?}",
            reasons_of("Lt/BadFac;")
        );
        assert_eq!(
            reasons_of("Lt/InFac;"),
            vec!["multi-file facade: part in the facade's unit"],
            "hiding InFac would hide its part as well"
        );

        // With 0 fuel during languages(), BadFac must record ONLY `budget`, not a spurious
        // `multi-file facade: non-forwarder method` ahead of `budget`.
        let mut zero_fuel = Fuel::new(0);
        let ku_budget = languages(&kp, program, unit_plan.units(), None, &lift, &mut zero_fuel);
        let bad_fac_cid = program
            .class_id(program.symbols().lookup_type("Lt/BadFac;").unwrap())
            .unwrap();
        let bad_fac_u = unit_plan.unit_of(bad_fac_cid).unwrap();
        let b_reasons: Vec<&str> = ku_budget
            .language(bad_fac_u)
            .unwrap()
            .reasons
            .iter()
            .map(dexrs_kotlin::KotlinRefusal::as_str)
            .collect();
        assert_eq!(
            b_reasons,
            vec!["budget"],
            "exhausted fuel in check_multifile_facades must report only `budget`, got {b_reasons:?}"
        );
    });
}
