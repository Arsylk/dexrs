//! Regression tests for Wave 5 (`w5-objects-perf`):
//! - Precomputed per-package Kotlin facade extension property names (`MetadataIndex`)
//! - R8-renamed / metadata-stripped `Companion` detection and folding
//! - Straight-line `<clinit>` improvements:
//!   (a) Enum constant values feeding `$VALUES` (`FilledNewArray` / `ArrayPut`)
//!   (b) Pure `static final` `StaticGet` CSE across initialiser stretches
//!   (c) Dead trailing `NewInstance` of `EnumEntries` / init-free class on enums (+ `dexrs$init` strip)
//!   (d) Single-value `if`/`&&`/`||` diamond inside `<clinit>` (and rejection of loops / puts in arms)
//!   (e) `@Parcelize` / `Parcelable` `CREATOR` placed into `companion object { @JvmField val CREATOR }`

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::print_stdout,
    clippy::print_stderr,
    clippy::too_many_lines,
    reason = "integration tests assert directly on AST, IR, and plan results"
)]

use super::common;

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use dexrs_ast::{
    ClassAst, Expr, ExprKind, FieldAst, JClassKind, JType, KClassKind, Literal, MemberAst,
    MethodAst, MethodKind, Stmt, UnitAst,
};
use dexrs_format::Dex;
use dexrs_format::bytes::encode_uleb128;
use dexrs_format::header::adler32;
use dexrs_idioms::{Plan, UnitFacts, UnitId, run_fixpoint};
use dexrs_insn::CodeUnit;
use dexrs_ir::{
    Cond, ConstValue, ElemKind, FieldTarget, Fuel, IrBuilder, MethodMeta, Op, Terminator, TypeHint,
};
use dexrs_kotlin::{
    KotlinBudgets, KotlinMetadata, KotlinOptions, KotlinPlanned, KotlinStage, languages, passes,
    plan,
};
use dexrs_model::{AccessFlags, MethodId, Program, Role};
use dexrs_types::UnitSignatures;

use common::dexbuild::Pb;
use common::plan_util;

fn fixture_dex(name: &str) -> PathBuf {
    plan_util::fixtures_dir().join("dex").join(name)
}

fn pass_by_name(name: &str) -> &'static dyn dexrs_idioms::Pass {
    passes()
        .iter()
        .find(|r| r.name() == name)
        .unwrap_or_else(|| panic!("missing pass {name:?}"))
        .pass()
}

fn plan_fixture(
    dex_path: &Path,
    set_name: &str,
    f: impl FnOnce(&Program<'_>, Plan, &KotlinPlanned),
) {
    let mut libs = Vec::new();
    let cp = dexrs_testkit::kotlin_fixture_classpath(set_name).unwrap_or_default();
    if !cp.is_empty() {
        libs.extend(cp);
    } else if let Some(j) = plan_util::kotlin_stdlib_jar() {
        libs.push(j);
    }
    let opts = KotlinOptions {
        compose_plain: false,
        libraries: libs,
        budgets: KotlinBudgets::DEFAULT,
        ..KotlinOptions::default()
    };
    plan_util::with_program(dex_path, |program| {
        let mut fuel = Fuel::new(opts.budgets.plan);
        let lift = |m| plan_util::lift_method(program, m);
        let kp = plan(program, &opts, &lift, &mut fuel);
        let base_plan = plan_util::build_units(program);
        let ku = languages(&kp, program, base_plan.units(), None, &lift, &mut fuel);
        let planned = KotlinPlanned {
            program: kp,
            units: ku,
        };
        let full_plan = base_plan.with_kotlin(Arc::new(planned.clone()));
        f(program, full_plan, &planned);
    });
}

// ---------------------------------------------------------------------------
// 1. Performance Win #2: precomputed facade extension property names per pkg
// ---------------------------------------------------------------------------

#[test]
fn facade_ext_props_precomputed_index_matches_full_scan() {
    for (set, dex_name) in [
        ("functions", "kotlin-functions.dex"),
        ("multifile", "kotlin-multifile.dex"),
        ("basics", "kotlin-basics.dex"),
        ("classes", "kotlin-classes.dex"),
    ] {
        let dex = fixture_dex(dex_name);
        plan_fixture(&dex, set, |program, _plan_obj, planned| {
            let s = program.symbols();
            let kp = &planned.program;
            let mut pkgs: BTreeSet<&str> = BTreeSet::new();
            pkgs.insert("");
            for cd in program.classes() {
                let d = s.type_desc(cd.ty);
                let pkg = d.rsplit_once('/').map_or("", |(p, _)| p);
                pkgs.insert(pkg);
            }
            for pkg in pkgs {
                // Full scan reference.
                let mut expected: Vec<String> = Vec::new();
                for cd in program.classes() {
                    let d = s.type_desc(cd.ty);
                    let cpkg = d.rsplit_once('/').map_or("", |(p, _)| p);
                    if cpkg != pkg {
                        continue;
                    }
                    if let Some(
                        KotlinMetadata::FileFacade(pm)
                        | KotlinMetadata::MultiFileClassPart { package: pm, .. },
                    ) = kp.metadata(cd.id).map(|m| &m.metadata)
                    {
                        for p in &pm.properties {
                            if p.receiver_parameter_type.is_some() {
                                expected.push(p.name.clone());
                            }
                        }
                    }
                }
                expected.sort_unstable();
                expected.dedup();
                let actual: Vec<String> = kp
                    .index()
                    .facade_ext_props_in_package(pkg)
                    .iter()
                    .map(|n| n.as_ref().to_owned())
                    .collect();
                assert_eq!(
                    actual, expected,
                    "{dex_name} pkg={pkg:?}: precomputed facade ext props must match full scan"
                );
            }
        });
    }
}

// ---------------------------------------------------------------------------
// 2. Fix 2(a): Enum constant values reused in `$VALUES` (`FilledNewArray`)
// ---------------------------------------------------------------------------

#[test]
fn clinit_enum_const_values_feeding_values_array_accepted() {
    let dex = fixture_dex("kotlin-classes.dex");
    plan_fixture(&dex, "classes", |program, plan_obj, planned| {
        let s = program.symbols();
        let planet_ty = s.lookup_type("Lfx/kotlin/classes/Planet;").unwrap();
        let planet_cid = program.class_id(planet_ty).unwrap();
        let planet_uid = plan_obj.unit_of(planet_cid).unwrap();
        let planet_def = program.get_class_by_id(planet_cid).unwrap();
        let clinit_id = planet_def
            .methods
            .iter()
            .find(|m| m.access.is_static() && s.get_string(s.method(m.id).name) == Some("<clinit>"))
            .unwrap()
            .id;

        let const_fields: Vec<_> = planet_def
            .fields
            .iter()
            .filter(|f| f.is_static && f.access.is_enum())
            .map(|f| f.id)
            .collect();
        assert!(const_fields.len() >= 2);
        let values_f = planet_def
            .fields
            .iter()
            .find(|f| s.get_string(s.field(f.id).name) == Some("$VALUES"))
            .unwrap()
            .id;
        let arr_ty = s.field(values_f).ty;

        // Build R8-inlined `<clinit>`: store each enum constant, then reuse those ValueIds
        // directly in `FilledNewArray` for `$VALUES`.
        let mut b = IrBuilder::new(clinit_id, MethodMeta::default());
        let b0 = b.new_block(CodeUnit(0));
        let mut vals = Vec::new();
        for (i, &cf) in const_fields.iter().enumerate() {
            let v = b.new_value(TypeHint::Exact(planet_ty));
            b.push_inst(
                b0,
                Op::NewInstance {
                    dst: v,
                    ty: planet_ty,
                },
                CodeUnit((i * 4) as u32),
            );
            b.push_inst(
                b0,
                Op::StaticPut {
                    kind: ElemKind::Object,
                    field: cf,
                    value: v,
                },
                CodeUnit((i * 4 + 2) as u32),
            );
            vals.push(v);
        }
        let arr_v = b.new_value(TypeHint::Exact(arr_ty));
        let elems = b.operands(&vals);
        b.push_inst(
            b0,
            Op::FilledNewArray {
                dst: Some(arr_v),
                ty: arr_ty,
                elems,
            },
            CodeUnit(100),
        );
        b.push_inst(
            b0,
            Op::StaticPut {
                kind: ElemKind::Object,
                field: values_f,
                value: arr_v,
            },
            CodeUnit(102),
        );
        b.set_term(b0, Terminator::Return(None), Some(CodeUnit(104)));
        let crafted = b.finish().unwrap();

        let lift = |m: MethodId| {
            if m == clinit_id {
                Some(crafted.clone())
            } else {
                plan_util::lift_method(program, m)
            }
        };
        let mut fuel = Fuel::new(KotlinBudgets::DEFAULT.plan);
        let ku = languages(
            &planned.program,
            program,
            plan_obj.units(),
            None,
            &lift,
            &mut fuel,
        );
        let lang = ku.language(planet_uid).unwrap();
        assert!(
            lang.kotlin,
            "R8-inlined $VALUES reusing enum constant values must be accepted: {lang:?}"
        );
    });
}

// ---------------------------------------------------------------------------
// 3. Fix 2(b): Pure `static final` `StaticGet` CSE across stretches
// ---------------------------------------------------------------------------

#[test]
fn clinit_static_final_sget_cse_accepted_and_mutable_sget_refused() {
    let dex = fixture_dex("kotlin-classes.dex");
    plan_fixture(&dex, "classes", |program, plan_obj, planned| {
        let s = program.symbols();
        let planet_ty = s.lookup_type("Lfx/kotlin/classes/Planet;").unwrap();
        let planet_cid = program.class_id(planet_ty).unwrap();
        let planet_uid = plan_obj.unit_of(planet_cid).unwrap();
        let planet_def = program.get_class_by_id(planet_cid).unwrap();
        let clinit_id = planet_def
            .methods
            .iter()
            .find(|m| m.access.is_static() && s.get_string(s.method(m.id).name) == Some("<clinit>"))
            .unwrap()
            .id;
        let const_fields: Vec<_> = planet_def
            .fields
            .iter()
            .filter(|f| f.is_static && f.access.is_enum())
            .map(|f| f.id)
            .collect();
        let f0 = const_fields[0];
        let f1 = const_fields[1];

        // Find an external `static final` field from another class in the program.
        let ext_static_final = program
            .classes()
            .filter(|c| c.id != planet_cid)
            .flat_map(|c| c.fields.iter())
            .find(|f| f.is_static && f.access.is_final())
            .expect("program must have an external static final field")
            .id;

        // Positive: `sget ext_static_final` read once in stretch 0, reused in stretch 1.
        let mut b = IrBuilder::new(clinit_id, MethodMeta::default());
        let b0 = b.new_block(CodeUnit(0));
        let shared = b.new_value(TypeHint::Ref);
        b.push_inst(
            b0,
            Op::StaticGet {
                dst: shared,
                kind: ElemKind::Object,
                field: FieldTarget::Field(ext_static_final),
            },
            CodeUnit(0),
        );
        b.push_inst(
            b0,
            Op::StaticPut {
                kind: ElemKind::Object,
                field: f0,
                value: shared,
            },
            CodeUnit(2),
        );
        b.push_inst(
            b0,
            Op::StaticPut {
                kind: ElemKind::Object,
                field: f1,
                value: shared,
            },
            CodeUnit(4),
        );
        b.set_term(b0, Terminator::Return(None), Some(CodeUnit(6)));
        let cse_ir = b.finish().unwrap();

        let lift_cse = |m: MethodId| {
            if m == clinit_id {
                Some(cse_ir.clone())
            } else {
                plan_util::lift_method(program, m)
            }
        };
        let mut fuel = Fuel::new(KotlinBudgets::DEFAULT.plan);
        let ku = languages(
            &planned.program,
            program,
            plan_obj.units(),
            None,
            &lift_cse,
            &mut fuel,
        );
        let lang = ku.language(planet_uid).unwrap();
        assert!(
            lang.kotlin,
            "CSE'd external static final StaticGet across stretches must be accepted: {lang:?}"
        );

        // Negative: reading an UNSTORED own static final field (not yet stored) before it's stored
        // and reusing it across stretches must still be refused!
        let mut b_bad = IrBuilder::new(clinit_id, MethodMeta::default());
        let bb0 = b_bad.new_block(CodeUnit(0));
        let unstored = b_bad.new_value(TypeHint::Ref);
        b_bad.push_inst(
            bb0,
            Op::StaticGet {
                dst: unstored,
                kind: ElemKind::Object,
                field: FieldTarget::Field(f1),
            },
            CodeUnit(0),
        );
        b_bad.push_inst(
            bb0,
            Op::StaticPut {
                kind: ElemKind::Object,
                field: f0,
                value: unstored,
            },
            CodeUnit(2),
        );
        b_bad.push_inst(
            bb0,
            Op::StaticPut {
                kind: ElemKind::Object,
                field: f1,
                value: unstored,
            },
            CodeUnit(4),
        );
        b_bad.set_term(bb0, Terminator::Return(None), Some(CodeUnit(6)));
        let bad_ir = b_bad.finish().unwrap();

        let lift_bad = |m: MethodId| {
            if m == clinit_id {
                Some(bad_ir.clone())
            } else {
                plan_util::lift_method(program, m)
            }
        };
        let mut fuel2 = Fuel::new(KotlinBudgets::DEFAULT.plan);
        let ku_bad = languages(
            &planned.program,
            program,
            plan_obj.units(),
            None,
            &lift_bad,
            &mut fuel2,
        );
        let lang_bad = ku_bad.language(planet_uid).unwrap();
        assert!(
            !lang_bad.kotlin
                && lang_bad
                    .reasons
                    .iter()
                    .any(|r| r.as_str().contains("value crosses initialiser stretch")),
            "unstored own field crossing stretches must be refused: {lang_bad:?}"
        );
    });
}

// ---------------------------------------------------------------------------
// 4. Fix 2(c): Dead trailing `NewInstance` on enum `<clinit>` + `InitPass` strip
// ---------------------------------------------------------------------------

#[test]
fn clinit_dead_trailing_enum_entries_new_instance_accepted_and_stripped() {
    let dex = fixture_dex("kotlin-classes.dex");
    plan_fixture(&dex, "classes", |program, plan_obj, planned| {
        let s = program.symbols();
        let planet_ty = s.lookup_type("Lfx/kotlin/classes/Planet;").unwrap();
        let planet_cid = program.class_id(planet_ty).unwrap();
        let planet_uid = plan_obj.unit_of(planet_cid).unwrap();
        let planet_def = program.get_class_by_id(planet_cid).unwrap();
        let clinit_id = planet_def
            .methods
            .iter()
            .find(|m| m.access.is_static() && s.get_string(s.method(m.id).name) == Some("<clinit>"))
            .unwrap()
            .id;
        let f0 = planet_def
            .fields
            .iter()
            .find(|f| f.is_static && f.access.is_enum())
            .unwrap()
            .id;
        // Pick a concrete init-free class (non-abstract, non-interface, extending Object, no
        // `<clinit>`) to stand in for R8-renamed `EnumEntriesList`.
        let obj_ty = s.lookup_type("Ljava/lang/Object;");
        let init_free_ty = program
            .classes()
            .find(|c| {
                c.id != planet_cid
                    && !c.access.is_abstract()
                    && !c.access.is_interface()
                    && c.superclass == obj_ty
                    && !c.methods.iter().any(|m| {
                        m.access.is_static()
                            && s.get_string(s.method(m.id).name) == Some("<clinit>")
                    })
            })
            .expect("program must have a concrete init-free class extending Object")
            .ty;

        let mut b = IrBuilder::new(clinit_id, MethodMeta::default());
        let b0 = b.new_block(CodeUnit(0));
        let v0 = b.new_value(TypeHint::Exact(planet_ty));
        b.push_inst(
            b0,
            Op::NewInstance {
                dst: v0,
                ty: planet_ty,
            },
            CodeUnit(0),
        );
        b.push_inst(
            b0,
            Op::StaticPut {
                kind: ElemKind::Object,
                field: f0,
                value: v0,
            },
            CodeUnit(2),
        );
        let dead = b.new_value(TypeHint::Exact(init_free_ty));
        b.push_inst(
            b0,
            Op::NewInstance {
                dst: dead,
                ty: init_free_ty,
            },
            CodeUnit(4),
        );
        b.set_term(b0, Terminator::Return(None), Some(CodeUnit(6)));
        let dead_ni_ir = b.finish().unwrap();

        let lift = |m: MethodId| {
            if m == clinit_id {
                Some(dead_ni_ir.clone())
            } else {
                plan_util::lift_method(program, m)
            }
        };
        let mut fuel = Fuel::new(KotlinBudgets::DEFAULT.plan);
        let ku = languages(
            &planned.program,
            program,
            plan_obj.units(),
            None,
            &lift,
            &mut fuel,
        );
        let lang = ku.language(planet_uid).unwrap();
        assert!(
            lang.kotlin,
            "dead 0-use NewInstance of init-free class in enum <clinit> must be accepted: {lang:?}"
        );

        // Also verify `InitPass` strips `dexrs$init(InitFree.class);` from enum `<clinit>` and
        // hides the resulting empty `<clinit>`.
        let init_pass = pass_by_name("init");
        let sigs = UnitSignatures::default();
        let facts = UnitFacts {
            program,
            plan: &plan_obj,
            sigs: &sigs,
            methods: &[],
            lift_other: &lift,
            unit: planet_uid,
        };
        let mut m_clinit = MethodAst::new(
            clinit_id,
            MethodKind::StaticInit,
            AccessFlags::STATIC,
            JType::VOID,
        );
        m_clinit.body.stmts.push(Stmt::Expr(Expr {
            kind: ExprKind::SynthCall {
                class: planet_ty,
                name: "dexrs$init".into(),
                recv: None,
                type_args: Vec::new(),
                args: vec![Expr {
                    kind: ExprKind::ClassLit(JType::class(init_free_ty)),
                    ty: JType::class(init_free_ty),
                    prov: None,
                }],
            },
            ty: JType::VOID,
            prov: None,
        }));
        m_clinit.body.stmts.push(Stmt::Return(None));
        let mut cls = ClassAst::new(planet_cid, planet_ty, AccessFlags::PUBLIC);
        cls.kind = JClassKind::Enum;
        cls.members.push(MemberAst::Method(m_clinit));
        let mut unit = UnitAst::new(planet_cid, vec![cls]);
        let mut pfuel = Fuel::new(100_000);
        let _ = run_fixpoint(&mut unit, &facts, &[init_pass], &mut pfuel);
        let (_, m_after) = unit.method(clinit_id).unwrap();
        assert!(
            m_after.hidden.is_some(),
            "InitPass must strip dead dexrs$init(InitFree.class) and hide empty enum <clinit>"
        );
    });
}

// ---------------------------------------------------------------------------
// 5. Fix 2(d): Single-value `if`/`&&`/`||` diamond in `<clinit>`
// ---------------------------------------------------------------------------

#[test]
fn clinit_single_value_diamond_accepted_and_invalid_branches_refused() {
    let dex = fixture_dex("kotlin-classes.dex");
    plan_fixture(&dex, "classes", |program, plan_obj, planned| {
        let s = program.symbols();
        let planet_ty = s.lookup_type("Lfx/kotlin/classes/Planet;").unwrap();
        let planet_cid = program.class_id(planet_ty).unwrap();
        let planet_uid = plan_obj.unit_of(planet_cid).unwrap();
        let planet_def = program.get_class_by_id(planet_cid).unwrap();
        let clinit_id = planet_def
            .methods
            .iter()
            .find(|m| m.access.is_static() && s.get_string(s.method(m.id).name) == Some("<clinit>"))
            .unwrap()
            .id;
        let f0 = planet_def
            .fields
            .iter()
            .find(|f| f.is_static && f.access.is_enum())
            .unwrap()
            .id;

        // Positive: `if (cond) { v1 = new Planet() } else { v2 = new Planet() }; f0 = phi(v1, v2)`
        let mut b = IrBuilder::new(clinit_id, MethodMeta::default());
        let b0 = b.new_block(CodeUnit(0));
        let b1 = b.new_block(CodeUnit(10));
        let b2 = b.new_block(CodeUnit(20));
        let b3 = b.new_block(CodeUnit(30));
        let cond_v = b.new_value(TypeHint::Int32);
        b.push_inst(
            b0,
            Op::Const {
                dst: cond_v,
                value: ConstValue::I32(1),
            },
            CodeUnit(0),
        );
        b.set_term(
            b0,
            Terminator::If {
                cond: Cond::Ne,
                lhs: cond_v,
                rhs: None,
                then_: b1,
                else_: b2,
            },
            Some(CodeUnit(2)),
        );
        let v1 = b.new_value(TypeHint::Exact(planet_ty));
        b.push_inst(
            b1,
            Op::NewInstance {
                dst: v1,
                ty: planet_ty,
            },
            CodeUnit(10),
        );
        b.set_term(b1, Terminator::Goto(b3), Some(CodeUnit(12)));
        let v2 = b.new_value(TypeHint::Exact(planet_ty));
        b.push_inst(
            b2,
            Op::NewInstance {
                dst: v2,
                ty: planet_ty,
            },
            CodeUnit(20),
        );
        b.set_term(b2, Terminator::Goto(b3), Some(CodeUnit(22)));
        let phi_v = b.new_value(TypeHint::Exact(planet_ty));
        let phi_args = b.operands(&[v1, v2]);
        b.push_inst(
            b3,
            Op::Phi {
                dst: phi_v,
                args: phi_args,
            },
            CodeUnit(30),
        );
        b.push_inst(
            b3,
            Op::StaticPut {
                kind: ElemKind::Object,
                field: f0,
                value: phi_v,
            },
            CodeUnit(32),
        );
        b.set_term(b3, Terminator::Return(None), Some(CodeUnit(34)));
        let diamond_ir = b.finish().unwrap();

        let lift_ok = |m: MethodId| {
            if m == clinit_id {
                Some(diamond_ir.clone())
            } else {
                plan_util::lift_method(program, m)
            }
        };
        let mut fuel = Fuel::new(KotlinBudgets::DEFAULT.plan);
        let ku = languages(
            &planned.program,
            program,
            plan_obj.units(),
            None,
            &lift_ok,
            &mut fuel,
        );
        let lang = ku.language(planet_uid).unwrap();
        assert!(
            lang.kotlin,
            "single-value if-else diamond feeding placeable field must be accepted: {lang:?}"
        );

        // Negative 1: `StaticPut` inside a branch arm must still be refused!
        let mut b_put = IrBuilder::new(clinit_id, MethodMeta::default());
        let p0 = b_put.new_block(CodeUnit(0));
        let p1 = b_put.new_block(CodeUnit(10));
        let p2 = b_put.new_block(CodeUnit(20));
        let p3 = b_put.new_block(CodeUnit(30));
        let pc = b_put.new_value(TypeHint::Int32);
        b_put.push_inst(
            p0,
            Op::Const {
                dst: pc,
                value: ConstValue::I32(1),
            },
            CodeUnit(0),
        );
        b_put.set_term(
            p0,
            Terminator::If {
                cond: Cond::Ne,
                lhs: pc,
                rhs: None,
                then_: p1,
                else_: p2,
            },
            Some(CodeUnit(2)),
        );
        let pv1 = b_put.new_value(TypeHint::Exact(planet_ty));
        b_put.push_inst(
            p1,
            Op::NewInstance {
                dst: pv1,
                ty: planet_ty,
            },
            CodeUnit(10),
        );
        b_put.push_inst(
            p1,
            Op::StaticPut {
                kind: ElemKind::Object,
                field: f0,
                value: pv1,
            },
            CodeUnit(12),
        );
        b_put.set_term(p1, Terminator::Goto(p3), Some(CodeUnit(14)));
        b_put.set_term(p2, Terminator::Goto(p3), Some(CodeUnit(20)));
        b_put.set_term(p3, Terminator::Return(None), Some(CodeUnit(30)));
        let put_in_arm_ir = b_put.finish().unwrap();

        let lift_put = |m: MethodId| {
            if m == clinit_id {
                Some(put_in_arm_ir.clone())
            } else {
                plan_util::lift_method(program, m)
            }
        };
        let mut fuel2 = Fuel::new(KotlinBudgets::DEFAULT.plan);
        let ku_put = languages(
            &planned.program,
            program,
            plan_obj.units(),
            None,
            &lift_put,
            &mut fuel2,
        );
        let lang_put = ku_put.language(planet_uid).unwrap();
        assert!(
            !lang_put.kotlin
                && lang_put
                    .reasons
                    .iter()
                    .any(|r| r.owner() == KotlinStage::K2a && r.as_str().contains("branch")),
            "StaticPut inside branch arm must be refused: {lang_put:?}"
        );

        // Negative 2: loop back-edge in `<clinit>` must be refused with `loop`.
        let mut b_loop = IrBuilder::new(clinit_id, MethodMeta::default());
        let l0 = b_loop.new_block(CodeUnit(0));
        let l1 = b_loop.new_block(CodeUnit(10));
        let lc = b_loop.new_value(TypeHint::Int32);
        b_loop.push_inst(
            l0,
            Op::Const {
                dst: lc,
                value: ConstValue::I32(1),
            },
            CodeUnit(0),
        );
        b_loop.set_term(
            l0,
            Terminator::If {
                cond: Cond::Ne,
                lhs: lc,
                rhs: None,
                then_: l0,
                else_: l1,
            },
            Some(CodeUnit(2)),
        );
        b_loop.set_term(l1, Terminator::Return(None), Some(CodeUnit(10)));
        let loop_ir = b_loop.finish().unwrap();

        let lift_loop = |m: MethodId| {
            if m == clinit_id {
                Some(loop_ir.clone())
            } else {
                plan_util::lift_method(program, m)
            }
        };
        let mut fuel3 = Fuel::new(KotlinBudgets::DEFAULT.plan);
        let ku_loop = languages(
            &planned.program,
            program,
            plan_obj.units(),
            None,
            &lift_loop,
            &mut fuel3,
        );
        let lang_loop = ku_loop.language(planet_uid).unwrap();
        assert!(
            !lang_loop.kotlin
                && lang_loop
                    .reasons
                    .iter()
                    .any(|r| r.owner() == KotlinStage::K2a && r.as_str().contains("loop")),
            "loop in <clinit> must be refused: {lang_loop:?}"
        );
    });
}

// ---------------------------------------------------------------------------
// 6. Fix 1: R8-renamed companions & widened constructor hiding
// ---------------------------------------------------------------------------

#[test]
fn companion_pass_hides_r8_widened_companion_constructor() {
    let dex = fixture_dex("kotlin-objects.r8.dex");
    plan_fixture(&dex, "objects", |program, plan_obj, planned| {
        let s = program.symbols();
        // Verify all units in kotlin-objects.r8.dex have zero K2a clinit fallbacks.
        let ku = &planned.units;
        for (i, u) in plan_obj.units().iter().enumerate() {
            let uid = UnitId(i as u32);
            if let Some(lang) = ku.language(uid) {
                for r in &lang.reasons {
                    assert_ne!(
                        r.owner(),
                        KotlinStage::K2a,
                        "unexpected K2a refusal on unit {}: {r:?}",
                        program
                            .get_class_by_id(u.top())
                            .map_or("?", |d| s.type_desc(d.ty))
                    );
                }
            }
        }

        // Verify `CompanionPass` folds a companion whose 0-arg constructor was widened to public
        // by R8 (called only from `<clinit>` / marker ctor).
        let Some((&comp_cid, &outer_cid)) = planned.program.facts().companions().iter().next()
        else {
            return;
        };
        let comp_def = program.get_class_by_id(comp_cid).unwrap();
        let outer_def = program.get_class_by_id(outer_cid).unwrap();
        let Some(uid) = plan_obj.unit_of(outer_cid) else {
            return;
        };
        if plan_obj.unit_of(comp_cid) != Some(uid) {
            return;
        }
        let Some(zero_ctor) = comp_def.methods.iter().find(|m| {
            !m.access.is_static()
                && s.get_string(s.method(m.id).name) == Some("<init>")
                && s.get_proto(s.method(m.id).proto)
                    .is_some_and(|p| p.params.is_empty())
        }) else {
            return;
        };
        // Simulate R8 `-allowaccessmodification`: construct AST with `PUBLIC` (not `PRIVATE`) ctor.
        let m_ctor = MethodAst::new(
            zero_ctor.id,
            MethodKind::Constructor,
            AccessFlags::PUBLIC,
            JType::VOID,
        );
        let mut comp_cls = ClassAst::new(comp_cid, comp_def.ty, AccessFlags::PUBLIC);
        comp_cls.members.push(MemberAst::Method(m_ctor));
        let mut outer_cls = ClassAst::new(outer_cid, outer_def.ty, AccessFlags::PUBLIC);
        outer_cls.members.push(MemberAst::Class(comp_cid));
        let mut unit = UnitAst::new(outer_cid, vec![outer_cls, comp_cls]);

        let lift = |m| plan_util::lift_method(program, m);
        let sigs = UnitSignatures::default();
        let facts = UnitFacts {
            program,
            plan: &plan_obj,
            sigs: &sigs,
            methods: &[],
            lift_other: &lift,
            unit: uid,
        };
        let comp_pass = pass_by_name("companion");
        let mut fuel = Fuel::new(100_000);
        let _ = run_fixpoint(&mut unit, &facts, &[comp_pass], &mut fuel);
        assert!(
            unit.class(comp_cid)
                .and_then(|c| c.kotlin.as_deref())
                .is_some_and(|kd| matches!(kd.kind, KClassKind::Companion(_))),
            "CompanionPass must fold companion class"
        );
        let (_, ctor_after) = unit.method(zero_ctor.id).unwrap();
        let called_only_by_init = !program.xrefs_to_method(zero_ctor.id).is_empty();
        if called_only_by_init {
            assert!(
                ctor_after.hidden.is_some(),
                "CompanionPass must hide R8-widened companion constructor called only from init"
            );
        }
    });
}

// ---------------------------------------------------------------------------
// 7. Fix 2(e): `@Parcelize` `CREATOR` folded into companion object
// ---------------------------------------------------------------------------

#[test]
fn init_pass_keeps_non_parcelable_static_field_untouched() {
    // Negative sanity check: a non-Parcelable class with a non-CREATOR static field must NOT
    // get a synthesised companion object from `InitPass`.
    let dex = fixture_dex("kotlin-classes.dex");
    plan_fixture(&dex, "classes", |program, plan_obj, _planned| {
        let s = program.symbols();
        let planet_ty = s.lookup_type("Lfx/kotlin/classes/Planet;").unwrap();
        let planet_cid = program.class_id(planet_ty).unwrap();
        let planet_uid = plan_obj.unit_of(planet_cid).unwrap();
        let planet_def = program.get_class_by_id(planet_cid).unwrap();
        let clinit_id = planet_def
            .methods
            .iter()
            .find(|m| m.access.is_static() && s.get_string(s.method(m.id).name) == Some("<clinit>"))
            .unwrap()
            .id;
        let f0 = planet_def
            .fields
            .iter()
            .find(|f| f.is_static && f.access.is_enum())
            .unwrap()
            .id;

        let mut m_clinit = MethodAst::new(
            clinit_id,
            MethodKind::StaticInit,
            AccessFlags::STATIC,
            JType::VOID,
        );
        m_clinit.body.stmts.push(Stmt::Expr(Expr {
            kind: ExprKind::Assign {
                target: Box::new(Expr {
                    kind: ExprKind::Field {
                        obj: None,
                        field: f0,
                    },
                    ty: JType::class(planet_ty),
                    prov: None,
                }),
                op: None,
                value: Box::new(Expr {
                    kind: ExprKind::Lit(Literal::Null),
                    ty: JType::Null,
                    prov: None,
                }),
            },
            ty: JType::class(planet_ty),
            prov: None,
        }));
        let f_ast = FieldAst::new(
            f0,
            AccessFlags(AccessFlags::PUBLIC.0 | AccessFlags::STATIC.0 | AccessFlags::FINAL.0),
            JType::class(planet_ty),
        );
        let mut cls = ClassAst::new(planet_cid, planet_ty, AccessFlags::PUBLIC);
        cls.members.push(MemberAst::Field(f_ast));
        cls.members.push(MemberAst::Method(m_clinit));
        let mut unit = UnitAst::new(planet_cid, vec![cls]);

        let lift = |m| plan_util::lift_method(program, m);
        let sigs = UnitSignatures::default();
        let facts = UnitFacts {
            program,
            plan: &plan_obj,
            sigs: &sigs,
            methods: &[],
            lift_other: &lift,
            unit: planet_uid,
        };
        let init_pass = pass_by_name("init");
        let mut fuel = Fuel::new(100_000);
        let _ = run_fixpoint(&mut unit, &facts, &[init_pass], &mut fuel);
        assert!(
            unit.class(planet_cid)
                .and_then(|c| c.kotlin.as_deref())
                .and_then(|kd| kd.companion)
                .is_none(),
            "non-Parcelable class must NOT receive a synthesised companion object"
        );
    });
}

// ---------------------------------------------------------------------------
// 8. End-to-end synthetic DEX tests for R8-renamed Companion & @Parcelize CREATOR
// ---------------------------------------------------------------------------

#[derive(Clone)]
struct MiniMeta {
    k: i32,
    d1: Vec<Vec<u16>>,
    d2: Vec<String>,
}

#[derive(Clone)]
struct MiniField {
    name: String,
    ty: String,
    access: u32,
}

#[derive(Clone)]
enum MiniPatch {
    Type(String),
    Field(String, String, String),
    Method(String, String, String, Vec<String>),
}

#[derive(Clone)]
struct MiniMethod {
    name: String,
    proto: (String, Vec<String>),
    access: u32,
    registers: u16,
    ins: u16,
    outs: u16,
    insns: Vec<u16>,
    patches: Vec<(usize, MiniPatch)>,
}

#[derive(Clone)]
struct MiniClass {
    desc: String,
    access: u32,
    super_desc: Option<String>,
    interfaces: Vec<String>,
    meta: Option<MiniMeta>,
    fields: Vec<MiniField>,
    methods: Vec<MiniMethod>,
}

#[derive(Default)]
struct MiniDex {
    classes: Vec<MiniClass>,
}

fn shorty_of(ret: &str, params: &[String]) -> String {
    let ch = |d: &str| match d.as_bytes().first().copied().unwrap_or(b'L') {
        b'[' => 'L',
        c => c as char,
    };
    let mut s = String::new();
    s.push(ch(ret));
    for p in params {
        s.push(ch(p));
    }
    s
}

fn align4(out: &mut Vec<u8>) {
    while out.len() % 4 != 0 {
        out.push(0);
    }
}

fn u16_at(out: &mut [u8], at: usize, v: u16) {
    out[at..at + 2].copy_from_slice(&v.to_le_bytes());
}

fn u32_at(out: &mut [u8], at: usize, v: u32) {
    out[at..at + 4].copy_from_slice(&v.to_le_bytes());
}

fn write_val_int(out: &mut Vec<u8>, v: i32) {
    out.push(0x04 | (3 << 5));
    out.extend(v.to_le_bytes());
}

fn write_val_str(out: &mut Vec<u8>, idx: u32) {
    let bytes = idx.to_le_bytes();
    let n = 4 - bytes.iter().rev().take_while(|&&b| b == 0).count().min(3);
    out.push(0x17 | (((n as u8) - 1) << 5));
    out.extend(&bytes[..n]);
}

impl MiniDex {
    fn build(&self) -> Vec<u8> {
        let mut strings: BTreeSet<Vec<u8>> = BTreeSet::new();
        let mut types: BTreeSet<String> = BTreeSet::new();
        let mut protos: BTreeSet<(String, Vec<String>)> = BTreeSet::new();
        let mut fields: BTreeSet<(String, String, String)> = BTreeSet::new();
        let mut methods: BTreeSet<(String, String, String, Vec<String>)> = BTreeSet::new();

        let add_str = |s: &str, set: &mut BTreeSet<Vec<u8>>| {
            set.insert(dexrs_format::mutf8::encode(s));
        };
        let add_u16 = |units: &[u16], set: &mut BTreeSet<Vec<u8>>| {
            let mut out = Vec::new();
            for &u in units {
                if u == 0 || (0x0080..=0x07FF).contains(&u) {
                    out.push(0xC0 | ((u >> 6) as u8));
                    out.push(0x80 | ((u & 0x3F) as u8));
                } else if u < 0x0080 {
                    out.push(u as u8);
                } else {
                    out.push(0xE0 | ((u >> 12) as u8));
                    out.push(0x80 | (((u >> 6) & 0x3F) as u8));
                    out.push(0x80 | ((u & 0x3F) as u8));
                }
            }
            set.insert(out);
        };

        for c in &self.classes {
            types.insert(c.desc.clone());
            if let Some(sup) = &c.super_desc {
                types.insert(sup.clone());
            }
            for iface in &c.interfaces {
                types.insert(iface.clone());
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
                        MiniPatch::Type(t) => {
                            types.insert(t.clone());
                        }
                        MiniPatch::Field(fc, fnm, ft) => {
                            types.insert(fc.clone());
                            types.insert(ft.clone());
                            fields.insert((fc.clone(), fnm.clone(), ft.clone()));
                        }
                        MiniPatch::Method(mc, mn, mr, mps) => {
                            types.insert(mc.clone());
                            types.insert(mr.clone());
                            for p in mps {
                                types.insert(p.clone());
                            }
                            protos.insert((mr.clone(), mps.clone()));
                            methods.insert((mc.clone(), mn.clone(), mr.clone(), mps.clone()));
                        }
                    }
                }
            }
            if let Some(meta) = &c.meta {
                types.insert("Lkotlin/Metadata;".to_owned());
                for k in ["k", "mv", "d1", "d2"] {
                    add_str(k, &mut strings);
                }
                for u in &meta.d1 {
                    add_u16(u, &mut strings);
                }
                for s in &meta.d2 {
                    add_str(s, &mut strings);
                }
            }
        }
        for t in &types {
            add_str(t, &mut strings);
        }
        for (r, ps) in &protos {
            add_str(&shorty_of(r, ps), &mut strings);
        }
        for (_, n, _) in &fields {
            add_str(n, &mut strings);
        }
        for (_, n, _, _) in &methods {
            add_str(n, &mut strings);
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
                    (type_idx(rr), pp.iter().map(|x| type_idx(x)).collect())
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
                .binary_search_by_key(&key, |(cc, nn, rr, pp)| {
                    (type_idx(cc), str_idx_s(nn), proto_idx(rr, pp))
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
        let mut string_data_offs: Vec<u32> = Vec::with_capacity(string_list.len());
        for bytes in &string_list {
            string_data_offs.push((data_base + data.len()) as u32);
            let mut u16_len = 0u32;
            let mut i = 0usize;
            while i < bytes.len() {
                let b = bytes[i];
                if b < 0x80 {
                    i += 1;
                } else if (b & 0xE0) == 0xC0 {
                    i += 2;
                } else {
                    i += 3;
                }
                u16_len += 1;
            }
            encode_uleb128(u16_len, &mut data);
            data.extend_from_slice(bytes);
            data.push(0);
        }

        let mut proto_param_offs: Vec<u32> = Vec::with_capacity(proto_list.len());
        for (_, ps) in &proto_list {
            if ps.is_empty() {
                proto_param_offs.push(0);
            } else {
                align4(&mut data);
                proto_param_offs.push((data_base + data.len()) as u32);
                data.extend((ps.len() as u32).to_le_bytes());
                for p in ps {
                    data.extend((type_idx(p) as u16).to_le_bytes());
                }
            }
        }

        let mut class_iface_offs: Vec<u32> = Vec::with_capacity(self.classes.len());
        let mut class_ann_offs: Vec<u32> = Vec::with_capacity(self.classes.len());
        let mut class_data_offs: Vec<u32> = Vec::with_capacity(self.classes.len());

        for c in &self.classes {
            if c.interfaces.is_empty() {
                class_iface_offs.push(0);
            } else {
                align4(&mut data);
                class_iface_offs.push((data_base + data.len()) as u32);
                data.extend((c.interfaces.len() as u32).to_le_bytes());
                for iface in &c.interfaces {
                    data.extend((type_idx(iface) as u16).to_le_bytes());
                }
            }

            if let Some(meta) = &c.meta {
                let item_off = (data_base + data.len()) as u32;
                data.push(1); // VISIBILITY_RUNTIME
                encode_uleb128(type_idx("Lkotlin/Metadata;"), &mut data);
                encode_uleb128(4, &mut data);
                encode_uleb128(str_idx_s("k"), &mut data);
                write_val_int(&mut data, meta.k);
                encode_uleb128(str_idx_s("mv"), &mut data);
                data.push(0x1c);
                encode_uleb128(3, &mut data);
                write_val_int(&mut data, 2);
                write_val_int(&mut data, 1);
                write_val_int(&mut data, 0);
                encode_uleb128(str_idx_s("d1"), &mut data);
                data.push(0x1c);
                encode_uleb128(meta.d1.len() as u32, &mut data);
                for u in &meta.d1 {
                    let mut enc = Vec::new();
                    for &ch in u {
                        if ch == 0 || (0x0080..=0x07FF).contains(&ch) {
                            enc.push(0xC0 | ((ch >> 6) as u8));
                            enc.push(0x80 | ((ch & 0x3F) as u8));
                        } else if ch < 0x0080 {
                            enc.push(ch as u8);
                        } else {
                            enc.push(0xE0 | ((ch >> 12) as u8));
                            enc.push(0x80 | (((ch >> 6) & 0x3F) as u8));
                            enc.push(0x80 | ((ch & 0x3F) as u8));
                        }
                    }
                    write_val_str(&mut data, str_idx(&enc));
                }
                encode_uleb128(str_idx_s("d2"), &mut data);
                data.push(0x1c);
                encode_uleb128(meta.d2.len() as u32, &mut data);
                for s in &meta.d2 {
                    write_val_str(&mut data, str_idx_s(s));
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
                class_ann_offs.push(0);
            }

            if c.fields.is_empty() && c.methods.is_empty() {
                class_data_offs.push(0);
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
                            MiniPatch::Type(t) => type_idx(t),
                            MiniPatch::Field(fc, fnm, ft) => field_idx(fc, fnm, ft),
                            MiniPatch::Method(mc, mn, mr, mps) => method_idx(mc, mn, mr, mps),
                        };
                        words[*pos] = val as u16;
                    }
                    data.extend(m.registers.to_le_bytes());
                    data.extend(m.ins.to_le_bytes());
                    data.extend(m.outs.to_le_bytes());
                    data.extend(0u16.to_le_bytes());
                    data.extend(0u32.to_le_bytes());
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
        for (kind, count, off) in map {
            data.extend(kind.to_le_bytes());
            data.extend(0u16.to_le_bytes());
            data.extend((count as u32).to_le_bytes());
            data.extend((off as u32).to_le_bytes());
        }

        let file_size = (data_base + data.len()) as u32;
        let mut out = vec![0u8; data_base];
        out[0..8].copy_from_slice(b"dex\n035\0");
        u32_at(&mut out, 32, file_size);
        u32_at(&mut out, 36, 0x70);
        u32_at(&mut out, 40, 0x1234_5678);
        u32_at(&mut out, 52, map_off);
        u32_at(&mut out, 56, string_list.len() as u32);
        u32_at(&mut out, 60, string_ids_off as u32);
        u32_at(&mut out, 64, type_list.len() as u32);
        u32_at(&mut out, 68, type_ids_off as u32);
        u32_at(&mut out, 72, proto_list.len() as u32);
        u32_at(&mut out, 76, proto_ids_off as u32);
        u32_at(&mut out, 80, field_list.len() as u32);
        u32_at(&mut out, 84, field_ids_off as u32);
        u32_at(&mut out, 88, method_list.len() as u32);
        u32_at(&mut out, 92, method_ids_off as u32);
        u32_at(&mut out, 96, self.classes.len() as u32);
        u32_at(&mut out, 100, class_defs_off as u32);
        u32_at(&mut out, 104, data.len() as u32);
        u32_at(&mut out, 108, data_base as u32);

        for (i, &off) in string_data_offs.iter().enumerate() {
            u32_at(&mut out, string_ids_off + 4 * i, off);
        }
        for (i, t) in type_list.iter().enumerate() {
            u32_at(&mut out, type_ids_off + 4 * i, str_idx_s(t));
        }
        for (i, ((r, ps), &poff)) in proto_list.iter().zip(&proto_param_offs).enumerate() {
            let at = proto_ids_off + 12 * i;
            u32_at(&mut out, at, str_idx_s(&shorty_of(r, ps)));
            u32_at(&mut out, at + 4, type_idx(r));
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
        for (i, (((c, &iface_off), &ann_off), &cd_off)) in self
            .classes
            .iter()
            .zip(&class_iface_offs)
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
            u32_at(&mut out, at + 12, iface_off);
            u32_at(&mut out, at + 16, u32::MAX);
            u32_at(&mut out, at + 20, ann_off);
            u32_at(&mut out, at + 24, cd_off);
            u32_at(&mut out, at + 28, 0);
        }
        out.extend(data);
        let checksum = adler32(&out[12..]);
        u32_at(&mut out, 8, checksum);
        out
    }
}

fn with_mini_dex<R>(dex: &MiniDex, f: impl FnOnce(&Program<'_>) -> R) -> R {
    let bytes = dex.build();
    let opened = Dex::open(&bytes).expect("open crafted dex");
    let mut program = Program::new();
    program
        .add_dex("classes.dex", opened, Role::Primary)
        .expect("add_dex");
    program.finish().expect("finish");
    program.build_xrefs();
    f(&program)
}

#[test]
fn r8_renamed_companion_detected_and_clinit_accepted() {
    // Build a synthetic DEX with:
    // - `Lp/Foo;` carrying `@Metadata(k=1)` declaring `companion_object = "Companion"`,
    //   static final field `Companion: Lp/Foo$b;`, `<clinit>` storing `new Foo$b(null)`
    // - `Lp/Foo$b;` (R8-renamed companion, NO `@Metadata`), final extending Object,
    //   `private <init>()` + `public synthetic <init>(Lkotlin/jvm/internal/DefaultConstructorMarker;)`
    // - `Lkotlin/jvm/internal/DefaultConstructorMarker;`
    let str_tbl = Pb::default()
        .msg(1, &Pb::default().int(3, 0)) // record 0 -> "p/Foo"
        .msg(1, &Pb::default().int(3, 1)); // record 1 -> "Companion"
    let km_cls = Pb::default().int(1, 6).int(3, 0).int(4, 1);
    let d1 = str_tbl.jvm_d1(&km_cls);

    let marker = "Lkotlin/jvm/internal/DefaultConstructorMarker;";
    let mut md = MiniDex::default();
    md.classes.push(MiniClass {
        desc: marker.to_owned(),
        access: 0x0011, // public final
        super_desc: Some("Ljava/lang/Object;".to_owned()),
        interfaces: Vec::new(),
        meta: None,
        fields: Vec::new(),
        methods: Vec::new(),
    });
    md.classes.push(MiniClass {
        desc: "Lp/Foo$b;".to_owned(),
        access: 0x0011, // public final
        super_desc: Some("Ljava/lang/Object;".to_owned()),
        interfaces: Vec::new(),
        meta: None,
        fields: Vec::new(),
        methods: vec![
            MiniMethod {
                name: "<init>".to_owned(),
                proto: ("V".to_owned(), Vec::new()),
                access: 0x10002, // private constructor
                registers: 1,
                ins: 1,
                outs: 1,
                // invoke-direct {v0}, Object.<init>()V; return-void
                insns: vec![0x1070, 0, 0x0000, 0x000e],
                patches: vec![(
                    1,
                    MiniPatch::Method(
                        "Ljava/lang/Object;".to_owned(),
                        "<init>".to_owned(),
                        "V".to_owned(),
                        Vec::new(),
                    ),
                )],
            },
            MiniMethod {
                name: "<init>".to_owned(),
                proto: ("V".to_owned(), vec![marker.to_owned()]),
                access: 0x11001, // public synthetic constructor
                registers: 2,
                ins: 2,
                outs: 1,
                // invoke-direct {v0}, Foo$b.<init>()V; return-void
                insns: vec![0x1070, 0, 0x0000, 0x000e],
                patches: vec![(
                    1,
                    MiniPatch::Method(
                        "Lp/Foo$b;".to_owned(),
                        "<init>".to_owned(),
                        "V".to_owned(),
                        Vec::new(),
                    ),
                )],
            },
        ],
    });
    md.classes.push(MiniClass {
        desc: "Lp/Foo;".to_owned(),
        access: 0x0011, // public final
        super_desc: Some("Ljava/lang/Object;".to_owned()),
        interfaces: Vec::new(),
        meta: Some(MiniMeta {
            k: 1,
            d1: vec![d1],
            d2: vec!["p/Foo".to_owned(), "Companion".to_owned()],
        }),
        fields: vec![MiniField {
            name: "Companion".to_owned(),
            ty: "Lp/Foo$b;".to_owned(),
            access: 0x0019, // public static final
        }],
        methods: vec![MiniMethod {
            name: "<clinit>".to_owned(),
            proto: ("V".to_owned(), Vec::new()),
            access: 0x10008, // static constructor
            registers: 2,
            ins: 0,
            outs: 2,
            // new-instance v0, Lp/Foo$b;
            // const/4 v1, 0
            // invoke-direct {v0, v1}, Lp/Foo$b;-><init>(Lkotlin/jvm/internal/DefaultConstructorMarker;)V
            // sput-object v0, Lp/Foo;->Companion:Lp/Foo$b;
            // return-void
            insns: vec![
                0x0022, 0,      // new-instance v0, type@0
                0x0112, // const/4 v1, 0
                0x2070, 0, 0x0010, // invoke-direct {v0, v1}, meth@0
                0x0069, 0,      // sput-object v0, field@0
                0x000e, // return-void
            ],
            patches: vec![
                (1, MiniPatch::Type("Lp/Foo$b;".to_owned())),
                (
                    4,
                    MiniPatch::Method(
                        "Lp/Foo$b;".to_owned(),
                        "<init>".to_owned(),
                        "V".to_owned(),
                        vec![marker.to_owned()],
                    ),
                ),
                (
                    7,
                    MiniPatch::Field(
                        "Lp/Foo;".to_owned(),
                        "Companion".to_owned(),
                        "Lp/Foo$b;".to_owned(),
                    ),
                ),
            ],
        }],
    });

    with_mini_dex(&md, |program| {
        let opts = KotlinOptions::default();
        let mut fuel = Fuel::new(opts.budgets.plan);
        let lift = |m| plan_util::lift_method(program, m);
        let kp = plan(program, &opts, &lift, &mut fuel);
        let base_plan = plan_util::build_units(program);
        let ku = languages(&kp, program, base_plan.units(), None, &lift, &mut fuel);

        let s = program.symbols();
        let foo_cid = program.class_id(s.lookup_type("Lp/Foo;").unwrap()).unwrap();
        let comp_cid = program
            .class_id(s.lookup_type("Lp/Foo$b;").unwrap())
            .unwrap();
        assert_eq!(kp.facts().r8_companions().get(&comp_cid), Some(&foo_cid));
        assert_eq!(kp.facts().companions().get(&comp_cid), Some(&foo_cid));
        assert_eq!(kp.facts().companion_outer(comp_cid), Some(foo_cid));

        let foo_uid = base_plan.unit_of(foo_cid).unwrap();
        let lang = ku.language(foo_uid).unwrap();
        assert!(
            lang.kotlin,
            "class with R8-renamed companion Foo$b must pass clinit_plan_check: {lang:?}"
        );
    });
}

#[test]
fn parcelable_creator_accepted_and_folded_into_companion_e2e() {
    // Build a synthetic DEX with:
    // - `Lp/MyParcel;` carrying `@Metadata(k=1)`, implementing `Landroid/os/Parcelable;`,
    //   `public static final Landroid/os/Parcelable$Creator; CREATOR`,
    //   `<clinit>` storing `CREATOR = new MyParcel$Creator()`.
    // - `Lp/MyParcel$Creator;` implementing `Landroid/os/Parcelable$Creator;` with `public <init>()`.
    let str_tbl = Pb::default().msg(1, &Pb::default().int(3, 0));
    let km_cls = Pb::default().int(1, 6).int(3, 0);
    let d1 = str_tbl.jvm_d1(&km_cls);

    let mut md = MiniDex::default();
    md.classes.push(MiniClass {
        desc: "Lp/MyParcel$Creator;".to_owned(),
        access: 0x0011,
        super_desc: Some("Ljava/lang/Object;".to_owned()),
        interfaces: vec!["Landroid/os/Parcelable$Creator;".to_owned()],
        meta: None,
        fields: Vec::new(),
        methods: vec![MiniMethod {
            name: "<init>".to_owned(),
            proto: ("V".to_owned(), Vec::new()),
            access: 0x10001,
            registers: 1,
            ins: 1,
            outs: 1,
            insns: vec![0x1070, 0, 0x0000, 0x000e],
            patches: vec![(
                1,
                MiniPatch::Method(
                    "Ljava/lang/Object;".to_owned(),
                    "<init>".to_owned(),
                    "V".to_owned(),
                    Vec::new(),
                ),
            )],
        }],
    });
    md.classes.push(MiniClass {
        desc: "Lp/MyParcel;".to_owned(),
        access: 0x0011,
        super_desc: Some("Ljava/lang/Object;".to_owned()),
        interfaces: vec!["Landroid/os/Parcelable;".to_owned()],
        meta: Some(MiniMeta {
            k: 1,
            d1: vec![d1],
            d2: vec!["p/MyParcel".to_owned()],
        }),
        fields: vec![MiniField {
            name: "CREATOR".to_owned(),
            ty: "Landroid/os/Parcelable$Creator;".to_owned(),
            access: 0x0019, // public static final
        }],
        methods: vec![MiniMethod {
            name: "<clinit>".to_owned(),
            proto: ("V".to_owned(), Vec::new()),
            access: 0x10008,
            registers: 1,
            ins: 0,
            outs: 1,
            // new-instance v0, Lp/MyParcel$Creator;
            // invoke-direct {v0}, Lp/MyParcel$Creator;-><init>()V
            // sput-object v0, Lp/MyParcel;->CREATOR:Landroid/os/Parcelable$Creator;
            // return-void
            insns: vec![
                0x0022, 0, // new-instance v0, type@0
                0x1070, 0, 0x0000, // invoke-direct {v0}, meth@0
                0x0069, 0,      // sput-object v0, field@0
                0x000e, // return-void
            ],
            patches: vec![
                (1, MiniPatch::Type("Lp/MyParcel$Creator;".to_owned())),
                (
                    3,
                    MiniPatch::Method(
                        "Lp/MyParcel$Creator;".to_owned(),
                        "<init>".to_owned(),
                        "V".to_owned(),
                        Vec::new(),
                    ),
                ),
                (
                    6,
                    MiniPatch::Field(
                        "Lp/MyParcel;".to_owned(),
                        "CREATOR".to_owned(),
                        "Landroid/os/Parcelable$Creator;".to_owned(),
                    ),
                ),
            ],
        }],
    });

    with_mini_dex(&md, |program| {
        let opts = KotlinOptions::default();
        let mut fuel = Fuel::new(opts.budgets.plan);
        let lift = |m| plan_util::lift_method(program, m);
        let kp = plan(program, &opts, &lift, &mut fuel);
        let base_plan = plan_util::build_units(program);
        let ku = languages(&kp, program, base_plan.units(), None, &lift, &mut fuel);

        let s = program.symbols();
        let parcel_ty = s.lookup_type("Lp/MyParcel;").unwrap();
        let parcel_cid = program.class_id(parcel_ty).unwrap();
        let creator_cls_ty = s.lookup_type("Lp/MyParcel$Creator;").unwrap();
        let creator_iface_ty = s.lookup_type("Landroid/os/Parcelable$Creator;").unwrap();
        let parcel_uid = base_plan.unit_of(parcel_cid).unwrap();
        let lang = ku.language(parcel_uid).unwrap();
        assert!(
            lang.kotlin,
            "@Parcelize MyParcel with CREATOR must pass clinit_plan_check: {lang:?}"
        );

        // Run `InitPass` on an AST with `CREATOR = new MyParcel$Creator()` and verify it
        // synthesises `companion object { @JvmField val CREATOR = MyParcel$Creator() }`, hides
        // the raw static field, and hides `<clinit>`.
        let planned = KotlinPlanned {
            program: kp,
            units: ku,
        };
        let full_plan = base_plan.with_kotlin(Arc::new(planned));
        let parcel_def = program.get_class_by_id(parcel_cid).unwrap();
        let creator_fid = parcel_def.fields[0].id;
        let clinit_id = parcel_def.methods[0].id;
        let creator_ctor_id = program.class(creator_cls_ty).unwrap().methods[0].id;

        let mut m_clinit = MethodAst::new(
            clinit_id,
            MethodKind::StaticInit,
            AccessFlags::STATIC,
            JType::VOID,
        );
        m_clinit.body.stmts.push(Stmt::Expr(Expr {
            kind: ExprKind::Assign {
                target: Box::new(Expr {
                    kind: ExprKind::Field {
                        obj: None,
                        field: creator_fid,
                    },
                    ty: JType::class(creator_iface_ty),
                    prov: None,
                }),
                op: None,
                value: Box::new(Expr {
                    kind: ExprKind::New {
                        ty: JType::class(creator_cls_ty),
                        outer: None,
                        ctor: Some(creator_ctor_id),
                        args: Vec::new(),
                        body: None,
                    },
                    ty: JType::class(creator_cls_ty),
                    prov: None,
                }),
            },
            ty: JType::class(creator_iface_ty),
            prov: None,
        }));
        let f_ast = FieldAst::new(
            creator_fid,
            AccessFlags(AccessFlags::PUBLIC.0 | AccessFlags::STATIC.0 | AccessFlags::FINAL.0),
            JType::class(creator_iface_ty),
        );
        let mut cls = ClassAst::new(parcel_cid, parcel_ty, AccessFlags::PUBLIC);
        cls.members.push(MemberAst::Field(f_ast));
        cls.members.push(MemberAst::Method(m_clinit));
        let mut unit = UnitAst::new(parcel_cid, vec![cls]);

        let sigs = UnitSignatures::default();
        let facts = UnitFacts {
            program,
            plan: &full_plan,
            sigs: &sigs,
            methods: &[],
            lift_other: &lift,
            unit: parcel_uid,
        };
        let init_pass = pass_by_name("init");
        let mut pfuel = Fuel::new(100_000);
        let _ = run_fixpoint(&mut unit, &facts, &[init_pass], &mut pfuel);

        let parcel_after = unit.class(parcel_cid).unwrap();
        assert!(
            parcel_after.fields().next().unwrap().hidden.is_some(),
            "raw static CREATOR field must be hidden"
        );
        assert!(
            unit.method(clinit_id).unwrap().1.hidden.is_some(),
            "empty <clinit> after folding CREATOR must be hidden"
        );
        let comp_cid = parcel_after
            .kotlin
            .as_deref()
            .and_then(|kd| kd.companion)
            .expect("InitPass must synthesise a companion object for CREATOR");
        let comp_kd = unit
            .class(comp_cid)
            .and_then(|c| c.kotlin.as_deref())
            .expect("synthesised companion must have KotlinClassDecl");
        assert!(matches!(comp_kd.kind, KClassKind::Companion(None)));
        assert!(
            comp_kd
                .properties
                .iter()
                .any(|p| p.name.as_ref() == "CREATOR" && p.jvm_field && p.init.is_some()),
            "synthesised companion must hold `@JvmField val CREATOR = ...`"
        );
    });
}

#[test]
fn r8_renamed_companion_detected_when_marker_is_ambiguous() {
    // Two empty final marker classes so `RuntimeRole::DefaultConstructorMarker` is ambiguous
    // (mirrors real R8 APKs like mBank): structural marker detection must still detect `Foo$b`.
    let str_tbl = Pb::default()
        .msg(1, &Pb::default().int(3, 0))
        .msg(1, &Pb::default().int(3, 1));
    let km_cls = Pb::default().int(1, 6).int(3, 0).int(4, 1);
    let d1 = str_tbl.jvm_d1(&km_cls);

    let marker_a = "Lp/MarkerA;";
    let marker_b = "Lp/MarkerB;";
    let mut md = MiniDex::default();
    for mdesc in [marker_a, marker_b] {
        md.classes.push(MiniClass {
            desc: mdesc.to_owned(),
            access: 0x0011,
            super_desc: Some("Ljava/lang/Object;".to_owned()),
            interfaces: Vec::new(),
            meta: None,
            fields: Vec::new(),
            methods: Vec::new(),
        });
    }
    md.classes.push(MiniClass {
        desc: "Lp/Bar$b;".to_owned(),
        access: 0x0011,
        super_desc: Some("Ljava/lang/Object;".to_owned()),
        interfaces: Vec::new(),
        meta: None,
        fields: Vec::new(),
        methods: vec![
            MiniMethod {
                name: "<init>".to_owned(),
                proto: ("V".to_owned(), Vec::new()),
                access: 0x10002,
                registers: 1,
                ins: 1,
                outs: 1,
                insns: vec![0x1070, 0, 0x0000, 0x000e],
                patches: vec![(
                    1,
                    MiniPatch::Method(
                        "Ljava/lang/Object;".to_owned(),
                        "<init>".to_owned(),
                        "V".to_owned(),
                        Vec::new(),
                    ),
                )],
            },
            MiniMethod {
                name: "<init>".to_owned(),
                proto: ("V".to_owned(), vec![marker_a.to_owned()]),
                access: 0x11001,
                registers: 2,
                ins: 2,
                outs: 1,
                insns: vec![0x1070, 0, 0x0000, 0x000e],
                patches: vec![(
                    1,
                    MiniPatch::Method(
                        "Lp/Bar$b;".to_owned(),
                        "<init>".to_owned(),
                        "V".to_owned(),
                        Vec::new(),
                    ),
                )],
            },
        ],
    });
    md.classes.push(MiniClass {
        desc: "Lp/Bar;".to_owned(),
        access: 0x0011,
        super_desc: Some("Ljava/lang/Object;".to_owned()),
        interfaces: Vec::new(),
        meta: Some(MiniMeta {
            k: 1,
            d1: vec![d1],
            d2: vec!["p/Bar".to_owned(), "Companion".to_owned()],
        }),
        fields: vec![MiniField {
            name: "Companion".to_owned(),
            ty: "Lp/Bar$b;".to_owned(),
            access: 0x0019,
        }],
        methods: vec![MiniMethod {
            name: "<clinit>".to_owned(),
            proto: ("V".to_owned(), Vec::new()),
            access: 0x10008,
            registers: 2,
            ins: 0,
            outs: 2,
            insns: vec![0x0022, 0, 0x0112, 0x2070, 0, 0x0010, 0x0069, 0, 0x000e],
            patches: vec![
                (1, MiniPatch::Type("Lp/Bar$b;".to_owned())),
                (
                    4,
                    MiniPatch::Method(
                        "Lp/Bar$b;".to_owned(),
                        "<init>".to_owned(),
                        "V".to_owned(),
                        vec![marker_a.to_owned()],
                    ),
                ),
                (
                    7,
                    MiniPatch::Field(
                        "Lp/Bar;".to_owned(),
                        "Companion".to_owned(),
                        "Lp/Bar$b;".to_owned(),
                    ),
                ),
            ],
        }],
    });

    with_mini_dex(&md, |program| {
        let opts = KotlinOptions::default();
        let mut fuel = Fuel::new(opts.budgets.plan);
        let lift = |m| plan_util::lift_method(program, m);
        let kp = plan(program, &opts, &lift, &mut fuel);
        let base_plan = plan_util::build_units(program);
        let ku = languages(&kp, program, base_plan.units(), None, &lift, &mut fuel);

        let s = program.symbols();
        let bar_cid = program.class_id(s.lookup_type("Lp/Bar;").unwrap()).unwrap();
        let comp_cid = program
            .class_id(s.lookup_type("Lp/Bar$b;").unwrap())
            .unwrap();
        assert_eq!(kp.facts().r8_companions().get(&comp_cid), Some(&bar_cid));
        let bar_uid = base_plan.unit_of(bar_cid).unwrap();
        assert!(
            ku.language(bar_uid).unwrap().kotlin,
            "R8 companion with ambiguous DefaultConstructorMarker must be accepted"
        );
    });
}

#[test]
fn clinit_fieldless_r8_enum_constant_feeding_values_accepted() {
    let dex = fixture_dex("kotlin-classes.dex");
    plan_fixture(&dex, "classes", |program, plan_obj, planned| {
        let s = program.symbols();
        let planet_ty = s.lookup_type("Lfx/kotlin/classes/Planet;").unwrap();
        let planet_cid = program.class_id(planet_ty).unwrap();
        let planet_uid = plan_obj.unit_of(planet_cid).unwrap();
        let planet_def = program.get_class_by_id(planet_cid).unwrap();
        let clinit_id = planet_def
            .methods
            .iter()
            .find(|m| m.access.is_static() && s.get_string(s.method(m.id).name) == Some("<clinit>"))
            .unwrap()
            .id;
        let f0 = planet_def
            .fields
            .iter()
            .find(|f| f.is_static && f.access.is_enum())
            .unwrap()
            .id;
        let values_f = planet_def
            .fields
            .iter()
            .find(|f| s.get_string(s.field(f.id).name) == Some("$VALUES"))
            .unwrap()
            .id;
        let arr_ty = s.field(values_f).ty;

        // v0 = new Planet() [fieldless, dead-stripped by R8]
        // v1 = new Planet(); sput v1, f0
        // v2 = filled-new-array {v0, v1}; sput v2, $VALUES
        let mut b = IrBuilder::new(clinit_id, MethodMeta::default());
        let b0 = b.new_block(CodeUnit(0));
        let v0 = b.new_value(TypeHint::Exact(planet_ty));
        b.push_inst(
            b0,
            Op::NewInstance {
                dst: v0,
                ty: planet_ty,
            },
            CodeUnit(0),
        );
        let v1 = b.new_value(TypeHint::Exact(planet_ty));
        b.push_inst(
            b0,
            Op::NewInstance {
                dst: v1,
                ty: planet_ty,
            },
            CodeUnit(2),
        );
        b.push_inst(
            b0,
            Op::StaticPut {
                kind: ElemKind::Object,
                field: f0,
                value: v1,
            },
            CodeUnit(4),
        );
        let v2 = b.new_value(TypeHint::Exact(arr_ty));
        let elems = b.operands(&[v0, v1]);
        b.push_inst(
            b0,
            Op::FilledNewArray {
                dst: Some(v2),
                ty: arr_ty,
                elems,
            },
            CodeUnit(6),
        );
        b.push_inst(
            b0,
            Op::StaticPut {
                kind: ElemKind::Object,
                field: values_f,
                value: v2,
            },
            CodeUnit(8),
        );
        b.set_term(b0, Terminator::Return(None), Some(CodeUnit(10)));
        let crafted = b.finish().unwrap();

        let lift = |m: MethodId| {
            if m == clinit_id {
                Some(crafted.clone())
            } else {
                plan_util::lift_method(program, m)
            }
        };
        let mut fuel = Fuel::new(KotlinBudgets::DEFAULT.plan);
        let ku = languages(
            &planned.program,
            program,
            plan_obj.units(),
            None,
            &lift,
            &mut fuel,
        );
        assert!(
            ku.language(planet_uid).unwrap().kotlin,
            "R8 fieldless enum constant feeding $VALUES must be accepted"
        );
    });
}

// ---------------------------------------------------------------------------
// 9. Blind-review regression tests for Wave 5 Objects fixes (Findings 1-5)
// ---------------------------------------------------------------------------

#[test]
fn parcelable_creator_never_partially_mutates_clinit_and_preserves_order_with_companion() {
    // Build a synthetic DEX with:
    // - `Lp/Par$Creator;` implementing `Parcelable$Creator`
    // - `Lp/Par;` implementing `Parcelable`, with `CREATOR` and an extra static field `OTHER`,
    //   NO companion object.
    // - `Lp/ParWithComp;` implementing `Parcelable`, WITH a real companion `Lp/ParWithComp$Companion;`
    //   and `<clinit>` statements `[BEFORE, CREATOR, AFTER]`.
    let mut md = MiniDex::default();
    md.classes.push(MiniClass {
        desc: "Lp/Par$Creator;".to_owned(),
        access: 0x0011,
        super_desc: Some("Ljava/lang/Object;".to_owned()),
        interfaces: vec!["Landroid/os/Parcelable$Creator;".to_owned()],
        meta: None,
        fields: Vec::new(),
        methods: vec![MiniMethod {
            name: "<init>".to_owned(),
            proto: ("V".to_owned(), Vec::new()),
            access: 0x10001,
            registers: 1,
            ins: 1,
            outs: 1,
            insns: vec![0x1070, 0, 0x0000, 0x000e],
            patches: vec![(
                1,
                MiniPatch::Method(
                    "Ljava/lang/Object;".to_owned(),
                    "<init>".to_owned(),
                    "V".to_owned(),
                    Vec::new(),
                ),
            )],
        }],
    });
    let str_tbl = Pb::default().msg(1, &Pb::default().int(3, 0));
    let km_cls = Pb::default().int(1, 6).int(3, 0);
    let d1 = str_tbl.jvm_d1(&km_cls);
    md.classes.push(MiniClass {
        desc: "Lp/Par;".to_owned(),
        access: 0x0011,
        super_desc: Some("Ljava/lang/Object;".to_owned()),
        interfaces: vec!["Landroid/os/Parcelable;".to_owned()],
        meta: Some(MiniMeta {
            k: 1,
            d1: vec![d1],
            d2: vec!["p/Par".to_owned()],
        }),
        fields: vec![
            MiniField {
                name: "CREATOR".to_owned(),
                ty: "Landroid/os/Parcelable$Creator;".to_owned(),
                access: 0x0019,
            },
            MiniField {
                name: "OTHER".to_owned(),
                ty: "I".to_owned(),
                access: 0x0019,
            },
        ],
        methods: vec![MiniMethod {
            name: "<clinit>".to_owned(),
            proto: ("V".to_owned(), Vec::new()),
            access: 0x10008,
            registers: 1,
            ins: 0,
            outs: 1,
            insns: vec![0x0022, 0, 0x1070, 0, 0x0000, 0x0069, 0, 0x000e],
            patches: vec![
                (1, MiniPatch::Type("Lp/Par$Creator;".to_owned())),
                (
                    3,
                    MiniPatch::Method(
                        "Lp/Par$Creator;".to_owned(),
                        "<init>".to_owned(),
                        "V".to_owned(),
                        Vec::new(),
                    ),
                ),
                (
                    6,
                    MiniPatch::Field(
                        "Lp/Par;".to_owned(),
                        "CREATOR".to_owned(),
                        "Landroid/os/Parcelable$Creator;".to_owned(),
                    ),
                ),
            ],
        }],
    });
    md.classes.push(MiniClass {
        desc: "Lp/Par$Companion;".to_owned(),
        access: 0x0011,
        super_desc: Some("Ljava/lang/Object;".to_owned()),
        interfaces: Vec::new(),
        meta: None,
        fields: Vec::new(),
        methods: Vec::new(),
    });

    with_mini_dex(&md, |program| {
        let opts = KotlinOptions::default();
        let mut fuel = Fuel::new(opts.budgets.plan);
        let lift = |m| plan_util::lift_method(program, m);
        let kp = plan(program, &opts, &lift, &mut fuel);
        let base_plan = plan_util::build_units(program);
        let ku = languages(&kp, program, base_plan.units(), None, &lift, &mut fuel);
        let planned = KotlinPlanned {
            program: kp,
            units: ku,
        };
        let full_plan = base_plan.with_kotlin(Arc::new(planned));

        let s = program.symbols();
        let par_ty = s.lookup_type("Lp/Par;").unwrap();
        let par_cid = program.class_id(par_ty).unwrap();
        let par_uid = full_plan.unit_of(par_cid).unwrap();
        let comp_ty = s.lookup_type("Lp/Par$Companion;").unwrap();
        let comp_cid = program.class_id(comp_ty).unwrap();
        let creator_cls_ty = s.lookup_type("Lp/Par$Creator;").unwrap();
        let creator_iface_ty = s.lookup_type("Landroid/os/Parcelable$Creator;").unwrap();
        let par_def = program.get_class_by_id(par_cid).unwrap();
        let creator_fid = par_def.fields[0].id;
        let other_fid = par_def.fields[1].id;
        let clinit_id = par_def.methods[0].id;
        let creator_ctor_id = program.class(creator_cls_ty).unwrap().methods[0].id;

        let make_creator_stmt = || {
            Stmt::Expr(Expr::synth(
                ExprKind::Assign {
                    target: Box::new(Expr::synth(
                        ExprKind::Field {
                            obj: None,
                            field: creator_fid,
                        },
                        JType::class(creator_iface_ty),
                    )),
                    op: None,
                    value: Box::new(Expr::synth(
                        ExprKind::New {
                            ty: JType::class(creator_cls_ty),
                            outer: None,
                            args: Vec::new(),
                            ctor: Some(creator_ctor_id),
                            body: None,
                        },
                        JType::class(creator_cls_ty),
                    )),
                },
                JType::class(creator_iface_ty),
            ))
        };
        let make_other_stmt = |val: i32| {
            Stmt::Expr(Expr::synth(
                ExprKind::Assign {
                    target: Box::new(Expr::synth(
                        ExprKind::Field {
                            obj: None,
                            field: other_fid,
                        },
                        JType::INT,
                    )),
                    op: None,
                    value: Box::new(Expr::synth(ExprKind::Lit(Literal::Int(val)), JType::INT)),
                },
                JType::INT,
            ))
        };

        // Case 1: NO companion and `<clinit>` has OTHER + CREATOR -> must NOT partially mutate
        // `<clinit>` or fold `CREATOR`!
        {
            let mut clinit = MethodAst::new(
                clinit_id,
                MethodKind::StaticInit,
                AccessFlags(0x8),
                JType::VOID,
            );
            clinit.body.stmts.push(make_other_stmt(1));
            clinit.body.stmts.push(make_creator_stmt());
            let creator_field = FieldAst::new(
                creator_fid,
                AccessFlags(0x0019),
                JType::class(creator_iface_ty),
            );
            let other_field = FieldAst::new(other_fid, AccessFlags(0x0019), JType::INT);
            let mut cls = ClassAst::new(par_cid, par_ty, AccessFlags::PUBLIC);
            cls.members.push(MemberAst::Field(creator_field));
            cls.members.push(MemberAst::Field(other_field));
            cls.members.push(MemberAst::Method(clinit));
            let mut unit = UnitAst::new(par_cid, vec![cls]);
            let sigs = UnitSignatures::default();
            let facts = UnitFacts {
                program,
                plan: &full_plan,
                sigs: &sigs,
                methods: &[],
                lift_other: &lift,
                unit: par_uid,
            };
            let mut pfuel = Fuel::new(100_000);
            let _ = pass_by_name("init").run(&mut unit, &facts, &mut pfuel);
            let par_after = unit.class(par_cid).unwrap();
            assert!(
                par_after.fields().next().unwrap().hidden.is_none(),
                "CREATOR must NOT be hidden when <clinit> has other statements and no companion"
            );
            let clinit_after = par_after.methods().next().unwrap();
            assert!(
                clinit_after.hidden.is_none() && clinit_after.body.stmts.len() == 2,
                "<clinit> must remain completely untouched (2 stmts), got len={}",
                clinit_after.body.stmts.len()
            );
        }

        // Case 2: WITH an existing real companion, `<clinit>` = [OTHER = 1, CREATOR = new, OTHER = 2]
        // must preserve exact order: `[Block(OTHER = 1), Property(CREATOR), Block(OTHER = 2)]`!
        {
            let mut clinit = MethodAst::new(
                clinit_id,
                MethodKind::StaticInit,
                AccessFlags(0x8),
                JType::VOID,
            );
            clinit.body.stmts.push(make_other_stmt(1));
            clinit.body.stmts.push(make_creator_stmt());
            clinit.body.stmts.push(make_other_stmt(2));
            let creator_field = FieldAst::new(
                creator_fid,
                AccessFlags(0x0019),
                JType::class(creator_iface_ty),
            );
            let other_field = FieldAst::new(other_fid, AccessFlags(0x0019), JType::INT);
            let mut cls = ClassAst::new(par_cid, par_ty, AccessFlags::PUBLIC);
            let mut kd = dexrs_ast::KotlinClassDecl::new(KClassKind::Class);
            kd.companion = Some(comp_cid);
            cls.kotlin = Some(Box::new(kd));
            cls.members.push(MemberAst::Field(creator_field));
            cls.members.push(MemberAst::Field(other_field));
            cls.members.push(MemberAst::Method(clinit));
            cls.members.push(MemberAst::Class(comp_cid));
            let mut comp_cls = ClassAst::new(comp_cid, comp_ty, AccessFlags::PUBLIC);
            comp_cls.kotlin = Some(Box::new(dexrs_ast::KotlinClassDecl::new(
                KClassKind::Companion(None),
            )));
            let mut unit = UnitAst::new(par_cid, vec![cls, comp_cls]);
            let sigs = UnitSignatures::default();
            let facts = UnitFacts {
                program,
                plan: &full_plan,
                sigs: &sigs,
                methods: &[],
                lift_other: &lift,
                unit: par_uid,
            };
            let mut pfuel = Fuel::new(100_000);
            let _ = pass_by_name("init").run(&mut unit, &facts, &mut pfuel);
            let par_after = unit.class(par_cid).unwrap();
            assert!(par_after.fields().next().unwrap().hidden.is_some());
            assert!(par_after.methods().next().unwrap().hidden.is_some());
            let comp_kd = unit.class(comp_cid).unwrap().kotlin.as_deref().unwrap();
            assert_eq!(
                comp_kd.init_order.len(),
                3,
                "expected [Block, Property(CREATOR), Block], got {:?}",
                comp_kd.init_order
            );
            assert!(matches!(comp_kd.init_order[0], dexrs_ast::KInit::Block(_)));
            assert!(matches!(
                comp_kd.init_order[1],
                dexrs_ast::KInit::Property(0)
            ));
            assert!(matches!(comp_kd.init_order[2], dexrs_ast::KInit::Block(_)));
        }
    });
}

#[test]
fn clinit_blind_review_soundness_rejects_prebranch_array_mut_multi_phi_unused_phi_and_reordered_sget()
 {
    let dex = fixture_dex("kotlin-classes.dex");
    plan_fixture(&dex, "classes", |program, plan_obj, planned| {
        let s = program.symbols();
        let planet_ty = s.lookup_type("Lfx/kotlin/classes/Planet;").unwrap();
        let planet_cid = program.class_id(planet_ty).unwrap();
        let planet_uid = plan_obj.unit_of(planet_cid).unwrap();
        let planet_def = program.get_class_by_id(planet_cid).unwrap();
        let clinit_id = planet_def
            .methods
            .iter()
            .find(|m| m.access.is_static() && s.get_string(s.method(m.id).name) == Some("<clinit>"))
            .unwrap()
            .id;
        let const_fields: Vec<_> = planet_def
            .fields
            .iter()
            .filter(|f| f.is_static && f.access.is_enum())
            .map(|f| f.id)
            .collect();
        let f0 = const_fields[0];
        let f1 = const_fields[1];
        let values_f = planet_def
            .fields
            .iter()
            .find(|f| s.get_string(s.field(f.id).name) == Some("$VALUES"))
            .unwrap()
            .id;
        let arr_ty = s.field(values_f).ty;

        let check_refused = |ir: dexrs_ir::MethodIr, msg: &str| {
            let lift = |m: MethodId| {
                if m == clinit_id {
                    Some(ir.clone())
                } else {
                    plan_util::lift_method(program, m)
                }
            };
            let mut fuel = Fuel::new(KotlinBudgets::DEFAULT.plan);
            let ku = languages(
                &planned.program,
                program,
                plan_obj.units(),
                None,
                &lift,
                &mut fuel,
            );
            assert!(!ku.language(planet_uid).unwrap().kotlin, "{msg}");
        };

        // 1. Pre-branch `NewArray` mutated by `ArrayPut` inside a non-spine branch -> REFUSED.
        {
            let mut b = IrBuilder::new(clinit_id, MethodMeta::default());
            let b0 = b.new_block(CodeUnit(0));
            let b_then = b.new_block(CodeUnit(10));
            let b_else = b.new_block(CodeUnit(20));
            let b_join = b.new_block(CodeUnit(30));
            let len = b.new_value(TypeHint::Int32);
            b.push_inst(
                b0,
                Op::Const {
                    dst: len,
                    value: ConstValue::I32(1),
                },
                CodeUnit(0),
            );
            let arr = b.new_value(TypeHint::Exact(arr_ty));
            b.push_inst(
                b0,
                Op::NewArray {
                    dst: arr,
                    ty: arr_ty,
                    len,
                },
                CodeUnit(2),
            );
            let cond = b.new_value(TypeHint::Int32);
            b.push_inst(
                b0,
                Op::Const {
                    dst: cond,
                    value: ConstValue::I32(1),
                },
                CodeUnit(4),
            );
            b.set_term(
                b0,
                Terminator::If {
                    cond: Cond::Ne,
                    lhs: cond,
                    rhs: None,
                    then_: b_then,
                    else_: b_else,
                },
                Some(CodeUnit(6)),
            );

            let idx0 = b.new_value(TypeHint::Int32);
            b.push_inst(
                b_then,
                Op::Const {
                    dst: idx0,
                    value: ConstValue::I32(0),
                },
                CodeUnit(10),
            );
            let el1 = b.new_value(TypeHint::Exact(planet_ty));
            b.push_inst(
                b_then,
                Op::Const {
                    dst: el1,
                    value: ConstValue::I32(0),
                },
                CodeUnit(12),
            );
            b.push_inst(
                b_then,
                Op::ArrayPut {
                    kind: ElemKind::Object,
                    array: arr,
                    index: idx0,
                    value: el1,
                },
                CodeUnit(14),
            );
            b.set_term(b_then, Terminator::Goto(b_join), Some(CodeUnit(16)));

            let el2 = b.new_value(TypeHint::Exact(planet_ty));
            b.push_inst(
                b_else,
                Op::Const {
                    dst: el2,
                    value: ConstValue::I32(0),
                },
                CodeUnit(20),
            );
            b.set_term(b_else, Terminator::Goto(b_join), Some(CodeUnit(22)));

            let phi = b.new_value(TypeHint::Exact(arr_ty));
            let ph = b.operands(&[arr, arr]);
            b.push_inst(b_join, Op::Phi { dst: phi, args: ph }, CodeUnit(30));
            b.push_inst(
                b_join,
                Op::StaticPut {
                    kind: ElemKind::Object,
                    field: values_f,
                    value: phi,
                },
                CodeUnit(32),
            );
            b.set_term(b_join, Terminator::Return(None), Some(CodeUnit(34)));
            check_refused(
                b.finish().unwrap(),
                "ArrayPut on pre-branch array in branch must be refused",
            );
        }

        // 2. Two `Op::Phi` on closing spine block -> REFUSED.
        {
            let mut b = IrBuilder::new(clinit_id, MethodMeta::default());
            let b0 = b.new_block(CodeUnit(0));
            let b_then = b.new_block(CodeUnit(10));
            let b_else = b.new_block(CodeUnit(20));
            let b_join = b.new_block(CodeUnit(30));
            let cond = b.new_value(TypeHint::Int32);
            b.push_inst(
                b0,
                Op::Const {
                    dst: cond,
                    value: ConstValue::I32(1),
                },
                CodeUnit(0),
            );
            b.set_term(
                b0,
                Terminator::If {
                    cond: Cond::Ne,
                    lhs: cond,
                    rhs: None,
                    then_: b_then,
                    else_: b_else,
                },
                Some(CodeUnit(2)),
            );

            let a1 = b.new_value(TypeHint::Exact(planet_ty));
            let c1 = b.new_value(TypeHint::Exact(planet_ty));
            b.push_inst(
                b_then,
                Op::Const {
                    dst: a1,
                    value: ConstValue::I32(0),
                },
                CodeUnit(10),
            );
            b.push_inst(
                b_then,
                Op::Const {
                    dst: c1,
                    value: ConstValue::I32(0),
                },
                CodeUnit(12),
            );
            b.set_term(b_then, Terminator::Goto(b_join), Some(CodeUnit(14)));

            let a2 = b.new_value(TypeHint::Exact(planet_ty));
            let c2 = b.new_value(TypeHint::Exact(planet_ty));
            b.push_inst(
                b_else,
                Op::Const {
                    dst: a2,
                    value: ConstValue::I32(0),
                },
                CodeUnit(20),
            );
            b.push_inst(
                b_else,
                Op::Const {
                    dst: c2,
                    value: ConstValue::I32(0),
                },
                CodeUnit(22),
            );
            b.set_term(b_else, Terminator::Goto(b_join), Some(CodeUnit(24)));

            let p1 = b.new_value(TypeHint::Exact(planet_ty));
            let ph1 = b.operands(&[a1, a2]);
            b.push_inst(b_join, Op::Phi { dst: p1, args: ph1 }, CodeUnit(30));
            let p2 = b.new_value(TypeHint::Exact(planet_ty));
            let ph2 = b.operands(&[c1, c2]);
            b.push_inst(b_join, Op::Phi { dst: p2, args: ph2 }, CodeUnit(32));
            b.push_inst(
                b_join,
                Op::StaticPut {
                    kind: ElemKind::Object,
                    field: f0,
                    value: p1,
                },
                CodeUnit(34),
            );
            b.set_term(b_join, Terminator::Return(None), Some(CodeUnit(36)));
            check_refused(
                b.finish().unwrap(),
                "two Phis on closing spine block must be refused",
            );
        }

        // 3. Unused dummy closing `Op::Phi` -> REFUSED.
        {
            let mut b = IrBuilder::new(clinit_id, MethodMeta::default());
            let b0 = b.new_block(CodeUnit(0));
            let b_then = b.new_block(CodeUnit(10));
            let b_else = b.new_block(CodeUnit(20));
            let b_join = b.new_block(CodeUnit(30));
            let cond = b.new_value(TypeHint::Int32);
            b.push_inst(
                b0,
                Op::Const {
                    dst: cond,
                    value: ConstValue::I32(1),
                },
                CodeUnit(0),
            );
            b.set_term(
                b0,
                Terminator::If {
                    cond: Cond::Ne,
                    lhs: cond,
                    rhs: None,
                    then_: b_then,
                    else_: b_else,
                },
                Some(CodeUnit(2)),
            );
            let a1 = b.new_value(TypeHint::Int32);
            b.push_inst(
                b_then,
                Op::Const {
                    dst: a1,
                    value: ConstValue::I32(1),
                },
                CodeUnit(10),
            );
            b.set_term(b_then, Terminator::Goto(b_join), Some(CodeUnit(12)));
            let a2 = b.new_value(TypeHint::Int32);
            b.push_inst(
                b_else,
                Op::Const {
                    dst: a2,
                    value: ConstValue::I32(2),
                },
                CodeUnit(20),
            );
            b.set_term(b_else, Terminator::Goto(b_join), Some(CodeUnit(22)));
            let dummy = b.new_value(TypeHint::Int32);
            let ph = b.operands(&[a1, a2]);
            b.push_inst(
                b_join,
                Op::Phi {
                    dst: dummy,
                    args: ph,
                },
                CodeUnit(30),
            );
            let nv = b.new_value(TypeHint::Exact(planet_ty));
            b.push_inst(
                b_join,
                Op::Const {
                    dst: nv,
                    value: ConstValue::I32(0),
                },
                CodeUnit(32),
            );
            b.push_inst(
                b_join,
                Op::StaticPut {
                    kind: ElemKind::Object,
                    field: f0,
                    value: nv,
                },
                CodeUnit(34),
            );
            b.set_term(b_join, Terminator::Return(None), Some(CodeUnit(36)));
            check_refused(
                b.finish().unwrap(),
                "unused dummy closing Phi must be refused",
            );
        }

        // 4. Own `static final` written TWICE in `<clinit>` cannot be reused across stretches.
        {
            let mut b = IrBuilder::new(clinit_id, MethodMeta::default());
            let b0 = b.new_block(CodeUnit(0));
            let n0 = b.new_value(TypeHint::Exact(planet_ty));
            b.push_inst(
                b0,
                Op::Const {
                    dst: n0,
                    value: ConstValue::I32(0),
                },
                CodeUnit(0),
            );
            b.push_inst(
                b0,
                Op::StaticPut {
                    kind: ElemKind::Object,
                    field: f0,
                    value: n0,
                },
                CodeUnit(2),
            );
            let read_f0 = b.new_value(TypeHint::Exact(planet_ty));
            b.push_inst(
                b0,
                Op::StaticGet {
                    dst: read_f0,
                    kind: ElemKind::Object,
                    field: FieldTarget::Field(f0),
                },
                CodeUnit(4),
            );
            let n1 = b.new_value(TypeHint::Exact(planet_ty));
            b.push_inst(
                b0,
                Op::Const {
                    dst: n1,
                    value: ConstValue::I32(0),
                },
                CodeUnit(6),
            );
            b.push_inst(
                b0,
                Op::StaticPut {
                    kind: ElemKind::Object,
                    field: f0,
                    value: n1,
                },
                CodeUnit(8),
            );
            b.push_inst(
                b0,
                Op::StaticPut {
                    kind: ElemKind::Object,
                    field: f1,
                    value: read_f0,
                },
                CodeUnit(10),
            );
            b.set_term(b0, Terminator::Return(None), Some(CodeUnit(12)));
            check_refused(
                b.finish().unwrap(),
                "twice-written own static final must not be reused across stretches",
            );
        }

        // 5. External `static final` on a class WITH `<clinit>` NOT used in its defining stretch -> REFUSED.
        if let Some(ext_clinit_sf) = program
            .classes()
            .filter(|c| {
                c.id != planet_cid
                    && c.methods.iter().any(|m| {
                        m.access.is_static()
                            && s.get_string(s.method(m.id).name) == Some("<clinit>")
                    })
            })
            .flat_map(|c| c.fields.iter())
            .find(|f| f.is_static && f.access.is_final())
            .map(|f| f.id)
        {
            let mut b = IrBuilder::new(clinit_id, MethodMeta::default());
            let b0 = b.new_block(CodeUnit(0));
            let ext_v = b.new_value(TypeHint::Ref);
            b.push_inst(
                b0,
                Op::StaticGet {
                    dst: ext_v,
                    kind: ElemKind::Object,
                    field: FieldTarget::Field(ext_clinit_sf),
                },
                CodeUnit(0),
            );
            let n0 = b.new_value(TypeHint::Exact(planet_ty));
            b.push_inst(
                b0,
                Op::Const {
                    dst: n0,
                    value: ConstValue::I32(0),
                },
                CodeUnit(2),
            );
            // Stretch 0 does NOT use `ext_v`; stretch 1 tries to use `ext_v`.
            b.push_inst(
                b0,
                Op::StaticPut {
                    kind: ElemKind::Object,
                    field: f0,
                    value: n0,
                },
                CodeUnit(4),
            );
            b.push_inst(
                b0,
                Op::StaticPut {
                    kind: ElemKind::Object,
                    field: f1,
                    value: ext_v,
                },
                CodeUnit(6),
            );
            b.set_term(b0, Terminator::Return(None), Some(CodeUnit(8)));
            check_refused(
                b.finish().unwrap(),
                "external static final with <clinit> unused in its defining stretch must be refused",
            );
        }

        // 6. Dead trailing `NewInstance` of an abstract/interface class -> REFUSED.
        if let Some(abs_ty) = program
            .classes()
            .find(|c| c.id != planet_cid && (c.access.is_abstract() || c.access.is_interface()))
            .map(|c| c.ty)
        {
            let mut b = IrBuilder::new(clinit_id, MethodMeta::default());
            let b0 = b.new_block(CodeUnit(0));
            let n0 = b.new_value(TypeHint::Exact(planet_ty));
            b.push_inst(
                b0,
                Op::Const {
                    dst: n0,
                    value: ConstValue::I32(0),
                },
                CodeUnit(0),
            );
            b.push_inst(
                b0,
                Op::StaticPut {
                    kind: ElemKind::Object,
                    field: f0,
                    value: n0,
                },
                CodeUnit(2),
            );
            let dead = b.new_value(TypeHint::Exact(abs_ty));
            b.push_inst(
                b0,
                Op::NewInstance {
                    dst: dead,
                    ty: abs_ty,
                },
                CodeUnit(4),
            );
            b.set_term(b0, Terminator::Return(None), Some(CodeUnit(6)));
            check_refused(
                b.finish().unwrap(),
                "dead NewInstance of abstract/interface class must be refused",
            );
        }
    });
}

#[test]
fn find_r8_companion_tight_guards_reject_instance_fields_dup_fields_multi_ctor_and_public_marker() {
    // Helper to build a synthetic DEX testing `find_r8_companion` when `!name_match` (field is
    // named `a`, NOT `Companion`).
    let build_and_check = |add_instance_field: bool,
                           add_dup_static_field: bool,
                           double_ctor_call: bool,
                           marker_public_ctor: bool,
                           marker_abstract_empty: bool|
     -> bool {
        let str_tbl = Pb::default()
            .msg(1, &Pb::default().int(3, 0))
            .msg(1, &Pb::default().int(3, 1));
        let km_cls = Pb::default().int(1, 6).int(3, 0).int(4, 1);
        let d1 = str_tbl.jvm_d1(&km_cls);

        let mut md = MiniDex::default();
        // Two marker classes so `RuntimeRole::DefaultConstructorMarker` is ambiguous and
        // `is_default_ctor_marker_type` is exercised directly.
        for mdesc in ["Lp/MA;", "Lp/MB;"] {
            let methods = if marker_public_ctor {
                vec![MiniMethod {
                    name: "<init>".to_owned(),
                    proto: ("V".to_owned(), Vec::new()),
                    access: 0x10001, // public <init>()V -> must be rejected as marker!
                    registers: 1,
                    ins: 1,
                    outs: 1,
                    insns: vec![0x1070, 0, 0x0000, 0x000e],
                    patches: vec![(
                        1,
                        MiniPatch::Method(
                            "Ljava/lang/Object;".to_owned(),
                            "<init>".to_owned(),
                            "V".to_owned(),
                            Vec::new(),
                        ),
                    )],
                }]
            } else {
                Vec::new()
            };
            md.classes.push(MiniClass {
                desc: mdesc.to_owned(),
                access: if marker_abstract_empty {
                    0x0401
                } else {
                    0x0011
                },
                super_desc: Some("Ljava/lang/Object;".to_owned()),
                interfaces: Vec::new(),
                meta: None,
                fields: Vec::new(),
                methods,
            });
        }

        let mut comp_fields = Vec::new();
        if add_instance_field {
            comp_fields.push(MiniField {
                name: "x".to_owned(),
                ty: "I".to_owned(),
                access: 0x0002, // private int x (instance field!)
            });
        }
        md.classes.push(MiniClass {
            desc: "Lp/Baz$b;".to_owned(),
            access: 0x0011,
            super_desc: Some("Ljava/lang/Object;".to_owned()),
            interfaces: Vec::new(),
            meta: None,
            fields: comp_fields,
            methods: vec![
                MiniMethod {
                    name: "<init>".to_owned(),
                    proto: ("V".to_owned(), Vec::new()),
                    access: 0x10002, // private <init>()V
                    registers: 1,
                    ins: 1,
                    outs: 1,
                    insns: vec![0x1070, 0, 0x0000, 0x000e],
                    patches: vec![(
                        1,
                        MiniPatch::Method(
                            "Ljava/lang/Object;".to_owned(),
                            "<init>".to_owned(),
                            "V".to_owned(),
                            Vec::new(),
                        ),
                    )],
                },
                MiniMethod {
                    name: "<init>".to_owned(),
                    proto: ("V".to_owned(), vec!["Lp/MA;".to_owned()]),
                    access: 0x11001, // public synthetic <init>(MA)V
                    registers: 2,
                    ins: 2,
                    outs: 1,
                    insns: vec![0x1070, 0, 0x0000, 0x000e],
                    patches: vec![(
                        1,
                        MiniPatch::Method(
                            "Lp/Baz$b;".to_owned(),
                            "<init>".to_owned(),
                            "V".to_owned(),
                            Vec::new(),
                        ),
                    )],
                },
            ],
        });

        let mut outer_fields = vec![MiniField {
            name: "a".to_owned(), // renamed field (!name_match!)
            ty: "Lp/Baz$b;".to_owned(),
            access: 0x0019,
        }];
        if add_dup_static_field {
            outer_fields.push(MiniField {
                name: "b".to_owned(),
                ty: "Lp/Baz$b;".to_owned(),
                access: 0x0019,
            });
        }
        let (clinit_insns, clinit_patches) = if double_ctor_call {
            (
                vec![
                    0x0022, 0, 0x0112, 0x2070, 0, 0x0010, // first new + ctor
                    0x0022, 0, 0x0112, 0x2070, 0, 0x0010, // second new + ctor
                    0x0069, 0, 0x000e,
                ],
                vec![
                    (1, MiniPatch::Type("Lp/Baz$b;".to_owned())),
                    (
                        4,
                        MiniPatch::Method(
                            "Lp/Baz$b;".to_owned(),
                            "<init>".to_owned(),
                            "V".to_owned(),
                            vec!["Lp/MA;".to_owned()],
                        ),
                    ),
                    (7, MiniPatch::Type("Lp/Baz$b;".to_owned())),
                    (
                        10,
                        MiniPatch::Method(
                            "Lp/Baz$b;".to_owned(),
                            "<init>".to_owned(),
                            "V".to_owned(),
                            vec!["Lp/MA;".to_owned()],
                        ),
                    ),
                    (
                        13,
                        MiniPatch::Field(
                            "Lp/Baz;".to_owned(),
                            "a".to_owned(),
                            "Lp/Baz$b;".to_owned(),
                        ),
                    ),
                ],
            )
        } else {
            (
                vec![0x0022, 0, 0x0112, 0x2070, 0, 0x0010, 0x0069, 0, 0x000e],
                vec![
                    (1, MiniPatch::Type("Lp/Baz$b;".to_owned())),
                    (
                        4,
                        MiniPatch::Method(
                            "Lp/Baz$b;".to_owned(),
                            "<init>".to_owned(),
                            "V".to_owned(),
                            vec!["Lp/MA;".to_owned()],
                        ),
                    ),
                    (
                        7,
                        MiniPatch::Field(
                            "Lp/Baz;".to_owned(),
                            "a".to_owned(),
                            "Lp/Baz$b;".to_owned(),
                        ),
                    ),
                ],
            )
        };
        md.classes.push(MiniClass {
            desc: "Lp/Baz;".to_owned(),
            access: 0x0011,
            super_desc: Some("Ljava/lang/Object;".to_owned()),
            interfaces: Vec::new(),
            meta: Some(MiniMeta {
                k: 1,
                d1: vec![d1],
                d2: vec!["p/Baz".to_owned(), "Companion".to_owned()],
            }),
            fields: outer_fields,
            methods: vec![MiniMethod {
                name: "<clinit>".to_owned(),
                proto: ("V".to_owned(), Vec::new()),
                access: 0x10008,
                registers: 2,
                ins: 0,
                outs: 2,
                insns: clinit_insns,
                patches: clinit_patches,
            }],
        });

        let mut detected = false;
        with_mini_dex(&md, |program| {
            let opts = KotlinOptions::default();
            let mut fuel = Fuel::new(opts.budgets.plan);
            let lift = |m| plan_util::lift_method(program, m);
            let kp = plan(program, &opts, &lift, &mut fuel);
            let comp_cid = program
                .class_id(program.symbols().lookup_type("Lp/Baz$b;").unwrap())
                .unwrap();
            detected = kp.facts().r8_companions().contains_key(&comp_cid);
        });
        detected
    };

    assert!(
        build_and_check(false, false, false, false, false),
        "clean !name_match R8 companion with final marker must be detected"
    );
    assert!(
        build_and_check(false, false, false, false, true),
        "clean !name_match R8 companion with empty abstract 0-subclass marker must be detected"
    );
    assert!(
        !build_and_check(true, false, false, false, false),
        "!name_match candidate with instance field must be rejected"
    );
    assert!(
        !build_and_check(false, true, false, false, false),
        "!name_match candidate with two static final fields of same type must be rejected"
    );
    assert!(
        !build_and_check(false, false, true, false, false),
        "!name_match candidate whose ctor is called twice in <clinit> must be rejected"
    );
    assert!(
        !build_and_check(false, false, false, true, false),
        "marker class with public constructor must be rejected by is_default_ctor_marker_type"
    );
}
