//! Positive and negative tests for Phase 4 stage K3 — Compose (`docs/KOTLIN.md` §4.4, §6.2,
//! §9, §11 D10/D12; `docs/VERIFY.md` §6.3).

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
use std::path::{Path, PathBuf};
use std::sync::Arc;

use dexrs_ast::{
    Body, ClassAst, ComposeRole, Expr, ExprKind, FieldAst, JType, KotlinHide, Literal, MemberAst,
    MethodAst, MethodKind, Stmt, UnitAst,
};
use dexrs_idioms::{Pass, UnitFacts, UnitId};
use dexrs_ir::Fuel;
use dexrs_kotlin::{KotlinBudgets, KotlinOptions, KotlinPlanned, PlanCx, languages, passes, plan};
use dexrs_model::{AccessFlags, ClassId, MethodId, Program};
use dexrs_types::UnitSignatures;

use common::plan_util;

fn compose_libs() -> Vec<PathBuf> {
    dexrs_testkit::kotlin_fixture_classpath("compose").expect("resolve compose classpath jars")
}

fn k3_compose_dex() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/k3_compose/clean-compose.dex")
}

fn run_plan_and_languages(
    dex_path: &Path,
    compose_plain: bool,
    f: impl FnOnce(&Program<'_>, &dexrs_idioms::Plan, &KotlinPlanned),
) {
    let opts = KotlinOptions {
        compose_plain,
        libraries: compose_libs(),
        budgets: KotlinBudgets::DEFAULT,
        ..KotlinOptions::default()
    };
    plan_util::with_program(dex_path, |program| {
        let mut fuel = Fuel::new(opts.budgets.plan);
        let lift = |m| plan_util::lift_method(program, m);
        let kp = plan(program, &opts, &lift, &mut fuel);
        let base_plan = plan_util::build_units(program);
        let ku = languages(&kp, program, base_plan.units(), None, &lift, &mut fuel);
        let planned = Arc::new(KotlinPlanned {
            program: kp,
            units: ku,
        });
        let full_plan =
            base_plan.with_kotlin(Arc::clone(&planned) as Arc<dyn dexrs_idioms::KotlinPlan>);
        f(program, &full_plan, &planned);
    });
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

fn unit_desc<'a>(program: &'a Program<'_>, plan: &dexrs_idioms::Plan, uid: UnitId) -> &'a str {
    let top = plan.unit(uid).unwrap().top();
    program.symbols().type_desc(program.class_by_id(top).ty)
}

fn pass_by_name(name: &str) -> &'static dyn Pass {
    passes()
        .iter()
        .find(|r| r.name() == name)
        .unwrap_or_else(|| panic!("missing pass `{name}`"))
        .pass()
}

// ---------------------------------------------------------------------------
// 1. K0's `kotlin-compose.dex`: verify every §9 fact and refusal directly
// ---------------------------------------------------------------------------

#[test]
fn k0_compose_fixture_refuses_defaulted_and_key_return_with_exact_reasons() {
    let path = plan_util::fixtures_dir().join("dex/kotlin-compose.dex");
    run_plan_and_languages(&path, false, |program, full_plan, planned| {
        let mut by_desc: BTreeMap<&str, (bool, Vec<String>)> = BTreeMap::new();
        for uid in full_plan.unit_ids() {
            let desc = unit_desc(program, full_plan, uid);
            if let Some(lang) = planned.units.language(uid) {
                by_desc.insert(
                    desc,
                    (
                        lang.kotlin,
                        lang.reasons.iter().map(|r| r.as_str().to_owned()).collect(),
                    ),
                );
            }
        }
        // `ComposeKt` contains K0's refused `Defaulted` (intrinsic remember on defaulted param)
        // and `KeyReturn` (early return leaving `key` block), so `ComposeKt` MUST carry both
        // `compose: remember: ...` and `compose: key: ...` refusals!
        let (kt_is_kotlin, kt_reasons) = by_desc
            .get("Lfx/kotlin/compose/ComposeKt;")
            .expect("ComposeKt candidate");
        assert!(
            !kt_is_kotlin,
            "ComposeKt must fall back due to Defaulted & KeyReturn"
        );
        assert!(
            kt_reasons
                .iter()
                .any(|r| r.starts_with("compose: remember:")),
            "expected `compose: remember: ..` refusal on ComposeKt, got {kt_reasons:?}"
        );
        assert!(
            kt_reasons.iter().any(|r| r.starts_with("compose: key:")),
            "expected `compose: key: ..` refusal on ComposeKt, got {kt_reasons:?}"
        );

        // Plain classes without composables (`Theme`, `Item`, `NoNodes`) stay Kotlin (note: `Sink`
        // has a `<clinit>` judged by K2a's `clinit_plan_check`).
        for plain in [
            "Lfx/kotlin/compose/Theme;",
            "Lfx/kotlin/compose/Item;",
            "Lfx/kotlin/compose/NoNodes;",
        ] {
            let (is_kt, reasons) = by_desc
                .get(plain)
                .unwrap_or_else(|| panic!("missing {plain}"));
            assert!(
                *is_kt || reasons.iter().all(|r| !r.starts_with("compose")),
                "{plain} should have no compose refusal, got {reasons:?}"
            );
        }
    });
}

#[test]
fn k0_compose_plain_mode_sends_every_composable_unit_to_java_with_reason_compose() {
    let path = plan_util::fixtures_dir().join("dex/kotlin-compose.dex");
    run_plan_and_languages(&path, true, |program, full_plan, planned| {
        for desc in [
            "Lfx/kotlin/compose/ComposeKt;",
            "Lfx/kotlin/compose/Screen;",
            "Lfx/kotlin/compose/LambdasKt;",
            "Lfx/kotlin/compose/ComposableSingletons$LambdasKt;",
        ] {
            let ty = program.symbols().lookup_type(desc).unwrap();
            let cid = program.class_id(ty).unwrap();
            let uid = full_plan.unit_of(cid).unwrap();
            let lang = planned.units.language(uid).unwrap();
            assert!(!lang.kotlin, "{desc} must be Java under --compose-plain");
            assert!(
                lang.reasons.iter().any(|r| r.as_str() == "compose"),
                "{desc} must carry exact reason `compose`, got {:?}",
                lang.reasons
            );
        }
    });
}

// ---------------------------------------------------------------------------
// 2. Clean Compose fixture (`tests/data/k3_compose/clean-compose.dex`):
//    all valid Compose units stay Kotlin; RefusedRememberKt and RefusedKeyKt
//    fall back with exact `compose: remember: ..` and `compose: key: ..` reasons!
// ---------------------------------------------------------------------------

#[test]
fn clean_compose_keeps_all_valid_units_kotlin_and_refuses_only_bad_units() {
    let path = k3_compose_dex();
    run_plan_and_languages(&path, false, |program, full_plan, planned| {
        let check_unit = |desc: &str| {
            let ty = program
                .symbols()
                .lookup_type(desc)
                .unwrap_or_else(|| panic!("missing type {desc}"));
            let cid = program.class_id(ty).unwrap();
            let uid = full_plan.unit_of(cid).unwrap();
            planned.units.language(uid).unwrap().clone()
        };

        // Every valid composable & singleton unit MUST stay Kotlin (zero compose refusals)!
        for valid in [
            "Lk3/compose/CleanComposeKt;",
            "Lk3/compose/Screen;",
            "Lk3/compose/CleanLambdasKt;",
            "Lk3/compose/ComposableSingletons$CleanComposeKt;",
            "Lk3/compose/ComposableSingletons$CleanLambdasKt;",
            "Lk3/compose/Theme;",
            "Lk3/compose/Item;",
        ] {
            let lang = check_unit(valid);
            let compose_reasons: Vec<_> = lang
                .reasons
                .iter()
                .filter(|r| r.as_str().starts_with("compose"))
                .collect();
            assert!(
                compose_reasons.is_empty(),
                "{valid} unexpectedly refused by Compose: {compose_reasons:?} (all reasons: {:?})",
                lang.reasons
            );
        }

        // `RefusedRememberKt` (Defaulted) MUST fall back with `compose: remember: defaulted parameter`!
        let rem_lang = check_unit("Lk3/compose/RefusedRememberKt;");
        assert!(!rem_lang.kotlin, "RefusedRememberKt must fall back to Java");
        assert!(
            rem_lang
                .reasons
                .iter()
                .any(|r| r.as_str() == "compose: remember: defaulted parameter"),
            "RefusedRememberKt reasons: {:?}",
            rem_lang.reasons
        );

        // `RefusedKeyKt` (KeyReturn) MUST fall back with `compose: key: ..`!
        let key_lang = check_unit("Lk3/compose/RefusedKeyKt;");
        assert!(!key_lang.kotlin, "RefusedKeyKt must fall back to Java");
        assert!(
            key_lang
                .reasons
                .iter()
                .any(|r| r.as_str().starts_with("compose: key:")),
            "RefusedKeyKt reasons: {:?}",
            key_lang.reasons
        );
    });
}

#[test]
fn clean_compose_plain_mode_refuses_all_composables_and_keeps_plain_classes() {
    let path = k3_compose_dex();
    run_plan_and_languages(&path, true, |program, full_plan, planned| {
        for comp_desc in [
            "Lk3/compose/CleanComposeKt;",
            "Lk3/compose/Screen;",
            "Lk3/compose/CleanLambdasKt;",
            "Lk3/compose/ComposableSingletons$CleanLambdasKt;",
            "Lk3/compose/RefusedRememberKt;",
            "Lk3/compose/RefusedKeyKt;",
        ] {
            let ty = program.symbols().lookup_type(comp_desc).unwrap();
            let cid = program.class_id(ty).unwrap();
            let uid = full_plan.unit_of(cid).unwrap();
            let lang = planned.units.language(uid).unwrap();
            assert!(
                !lang.kotlin,
                "{comp_desc} must be Java under --compose-plain"
            );
            assert!(
                lang.reasons.iter().any(|r| r.as_str() == "compose"),
                "{comp_desc} must carry `compose`, got {:?}",
                lang.reasons
            );
        }
        // Plain classes without composables carry no `compose` refusal under `--compose-plain`.
        for plain in ["Lk3/compose/Theme;", "Lk3/compose/Item;"] {
            let ty = program.symbols().lookup_type(plain).unwrap();
            let cid = program.class_id(ty).unwrap();
            let uid = full_plan.unit_of(cid).unwrap();
            let lang = planned.units.language(uid).unwrap();
            assert!(
                !lang
                    .reasons
                    .iter()
                    .any(|r| r.as_str().starts_with("compose")),
                "{plain} should not be refused for compose under --compose-plain: {:?}",
                lang.reasons
            );
        }
    });
}

// ---------------------------------------------------------------------------
// 3. Settled §9 slot & role verification via `composable signature` pass
// ---------------------------------------------------------------------------

#[test]
fn compose_elision_records_exact_slots_and_roles_on_clean_compose() {
    let path = k3_compose_dex();
    run_plan_and_languages(&path, false, |program, full_plan, planned| {
        // Run `composable signature` on a synthetic `MethodAst` for each method to inspect the
        // exact `ComposeElision` record produced by `compose::elision`!
        let inspect = |class_desc: &str, m_name: &str| {
            let mid = find_method(program, class_desc, m_name);
            let ty = program.symbols().lookup_type(class_desc).unwrap();
            let cid = program.class_id(ty).unwrap();
            let uid = full_plan.unit_of(cid).unwrap();
            let mut m = MethodAst::new(mid, MethodKind::Static, AccessFlags(0x9), JType::VOID);
            m.body.stmts.push(Stmt::Return(None));
            let mut cls = ClassAst::new(cid, ty, AccessFlags(0x1));
            cls.members.push(MemberAst::Method(m));
            let mut unit = UnitAst::new(cid, vec![cls]);
            let sigs = UnitSignatures::default();
            let lift = |id| plan_util::lift_method(program, id);
            let facts = UnitFacts {
                program,
                plan: full_plan,
                sigs: &sigs,
                methods: &[],
                lift_other: &lift,
                unit: uid,
            };
            let mut fuel = Fuel::new(2_000_000);
            assert!(
                pass_by_name("composable signature").run(&mut unit, &facts, &mut fuel),
                "composable signature should succeed on {class_desc}->{m_name} (log: {:?})",
                unit.method(mid).map(|(_, m)| &m.kotlin_log)
            );
            let (_, ma) = unit.method(mid).unwrap();
            let el = ma
                .compose
                .as_deref()
                .expect("MethodAst::compose populated")
                .clone();
            let _ = planned;
            el
        };

        // 1. `Twelve`: 12th param `p12` lives in `$changed1` -> `RememberParam { slot: 11 }`!
        let twelve = inspect("Lk3/compose/CleanComposeKt;", "Twelve");
        assert!(
            twelve
                .deleted_insts
                .iter()
                .any(|&(_, r)| r == ComposeRole::RememberParam { slot: 11 }),
            "Twelve must record RememberParam {{ slot: 11 }}, got {:?}",
            twelve.deleted_insts
        );

        // 2. `Screen.Row(String, Int)`: extension receiver is slot 0, `width` is slot 1, `this` is slot 2!
        let row = inspect("Lk3/compose/Screen;", "Row");
        assert!(
            row.deleted_insts
                .iter()
                .any(|&(_, r)| r == ComposeRole::RememberParam { slot: 1 }),
            "Screen.Row remember(width) must record RememberParam {{ slot: 1 }}, got {:?}",
            row.deleted_insts
        );

        // 3. `Screen.Header(Int)`: `level` is slot 0, `this` is slot 1!
        let header = inspect("Lk3/compose/Screen;", "Header");
        assert!(
            header
                .deleted_insts
                .iter()
                .any(|&(_, r)| r == ComposeRole::RememberParam { slot: 0 }),
            "Screen.Header remember(level) must record RememberParam {{ slot: 0 }}"
        );

        // 4. `Int.Badge()`: extension receiver is slot 0!
        let badge = inspect("Lk3/compose/CleanComposeKt;", "Badge");
        assert!(
            badge
                .deleted_insts
                .iter()
                .any(|&(_, r)| r == ComposeRole::RememberParam { slot: 0 }),
            "Badge remember(this) must record RememberParam {{ slot: 0 }}"
        );

        // 5. `Mixed(p)`: both intrinsic `RememberParam { slot: 0 }` and keyed `RememberKey`!
        let mixed = inspect("Lk3/compose/CleanComposeKt;", "Mixed");
        assert!(
            mixed
                .deleted_insts
                .iter()
                .any(|&(_, r)| r == ComposeRole::RememberParam { slot: 0 }),
            "Mixed must record RememberParam {{ slot: 0 }}"
        );
        assert!(
            mixed
                .deleted_insts
                .iter()
                .any(|&(_, r)| r == ComposeRole::RememberKey),
            "Mixed must record RememberKey"
        );

        // 6. `Keys(a, b, c)`: 3 `StartMovableGroup`, 3 `EndMovableGroup`, 3 `JoinKey` (0+1+2)!
        let keys = inspect("Lk3/compose/CleanComposeKt;", "Keys");
        let n_start = keys
            .deleted_insts
            .iter()
            .filter(|&&(_, r)| r == ComposeRole::StartMovableGroup)
            .count();
        let n_end = keys
            .deleted_insts
            .iter()
            .filter(|&&(_, r)| r == ComposeRole::EndMovableGroup)
            .count();
        let n_join = keys
            .deleted_insts
            .iter()
            .filter(|&&(_, r)| r == ComposeRole::JoinKey)
            .count();
        assert_eq!(
            (n_start, n_end, n_join),
            (3, 3, 3),
            "Keys movable group counts"
        );

        // 7. `Early(items)`: 2 restart tails!
        let early = inspect("Lk3/compose/CleanComposeKt;", "Early");
        assert_eq!(early.restart.len(), 2, "Early must record 2 restart tails");

        // 8. `Conditional(show, text)`: paired `StartReplaceGroup` and `EndReplaceGroup`!
        let cond = inspect("Lk3/compose/CleanComposeKt;", "Conditional");
        assert_eq!(
            cond.deleted_insts
                .iter()
                .filter(|&&(_, r)| r == ComposeRole::StartReplaceGroup)
                .count(),
            2
        );
        assert_eq!(
            cond.deleted_insts
                .iter()
                .filter(|&&(_, r)| r == ComposeRole::EndReplaceGroup)
                .count(),
            2
        );
    });
}

// ---------------------------------------------------------------------------
// 4. Stability field pass (elision hides $stable; --compose-plain emits companion const val;
//    non-constant $stable write is refused)
// ---------------------------------------------------------------------------

#[test]
fn stability_field_hides_under_elision_and_synthesises_companion_const_under_compose_plain() {
    let path = k3_compose_dex();
    let run_case = |compose_plain: bool, const_init: bool| -> (bool, bool, Option<i32>) {
        let mut hidden = false;
        let mut has_companion_const = false;
        let mut const_val = None;
        run_plan_and_languages(&path, compose_plain, |program, full_plan, _| {
            let ty = program.symbols().lookup_type("Lk3/compose/Theme;").unwrap();
            let cid = program.class_id(ty).unwrap();
            let uid = full_plan.unit_of(cid).unwrap();
            let def = program.get_class_by_id(cid).unwrap();
            let stable_f = def
                .fields
                .iter()
                .find(|f| {
                    program
                        .symbols()
                        .get_string(program.symbols().field(f.id).name)
                        == Some("$stable")
                })
                .expect("$stable field")
                .id;
            let clinit_m = def
                .methods
                .iter()
                .find(|m| {
                    program
                        .symbols()
                        .get_string(program.symbols().method(m.id).name)
                        == Some("<clinit>")
                })
                .expect("<clinit>")
                .id;

            let mut cls = ClassAst::new(cid, ty, AccessFlags(0x11));
            cls.members.push(MemberAst::Field(FieldAst::new(
                stable_f,
                AccessFlags(0x19),
                JType::INT,
            )));
            let mut clinit = MethodAst::new(
                clinit_m,
                MethodKind::StaticInit,
                AccessFlags(0x8),
                JType::VOID,
            );
            let rhs = if const_init {
                Expr::lit(Literal::Int(8), JType::INT)
            } else {
                // Non-constant expression (reading a field or binary over non-const).
                Expr::synth(
                    ExprKind::Field {
                        obj: None,
                        field: stable_f,
                    },
                    JType::INT,
                )
            };
            clinit.body = Body {
                stmts: vec![Stmt::Expr(Expr::synth(
                    ExprKind::Assign {
                        target: Box::new(Expr::synth(
                            ExprKind::Field {
                                obj: None,
                                field: stable_f,
                            },
                            JType::INT,
                        )),
                        op: None,
                        value: Box::new(rhs),
                    },
                    JType::INT,
                ))],
                locals: vec![],
            };
            cls.members.push(MemberAst::Method(clinit));
            let mut unit = UnitAst::new(cid, vec![cls]);
            let sigs = UnitSignatures::default();
            let lift = |id| plan_util::lift_method(program, id);
            let facts = UnitFacts {
                program,
                plan: full_plan,
                sigs: &sigs,
                methods: &[],
                lift_other: &lift,
                unit: uid,
            };
            let mut fuel = Fuel::new(2_000_000);
            let changed = pass_by_name("stability field").run(&mut unit, &facts, &mut fuel);
            hidden = changed
                && unit
                    .field(stable_f)
                    .unwrap()
                    .1
                    .hidden
                    .as_ref()
                    .is_some_and(|h| {
                        matches!(
                            h.why,
                            dexrs_ast::HideKind::Kotlin(KotlinHide::ComposeStability)
                        )
                    });
            if let Some(comp_cid) = unit
                .class(cid)
                .and_then(|c| c.kotlin.as_deref())
                .and_then(|kd| kd.companion)
            {
                if let Some(comp_cls) = unit.class(comp_cid) {
                    if let Some(comp_kd) = comp_cls.kotlin.as_deref() {
                        if let Some(prop) = comp_kd
                            .properties
                            .iter()
                            .find(|p| p.name.as_ref() == "$stable" && p.constant)
                        {
                            has_companion_const = true;
                            if let Some(Expr {
                                kind: ExprKind::Lit(Literal::Int(v)),
                                ..
                            }) = &prop.init
                            {
                                const_val = Some(*v);
                            }
                        }
                    }
                }
            }
        });
        (hidden, has_companion_const, const_val)
    };

    // 1. Default elision: `$stable` hidden, no companion synthesised.
    let (h_elide, comp_elide, _) = run_case(false, true);
    assert!(h_elide, "$stable must be hidden under default elision");
    assert!(!comp_elide, "no companion should be added under elision");

    // 2. `--compose-plain`: raw static field hidden AND `const val $stable: Int = 8` placed in
    //    a synthesised companion object (`docs/KOTLIN.md` §4.4).
    let (h_plain, comp_plain, val_plain) = run_case(true, true);
    assert!(
        h_plain,
        "raw static $stable field must be hidden under --compose-plain once moved to companion"
    );
    assert!(
        comp_plain,
        "--compose-plain must place `const val $stable: Int = 8` in a companion object"
    );
    assert_eq!(val_plain, Some(8));

    // 3. Non-constant `$stable` write: MUST NOT be hidden under either mode!
    let (h_bad_elide, _, _) = run_case(false, false);
    assert!(
        !h_bad_elide,
        "non-constant $stable write must NOT be hidden under elision"
    );
    let (h_bad_plain, comp_bad_plain, _) = run_case(true, false);
    assert!(
        !h_bad_plain && !comp_bad_plain,
        "non-constant $stable write must NOT be moved to companion under --compose-plain"
    );
}

// ---------------------------------------------------------------------------
// 5. Singleton holder pass obeys plan registration and unit language (no Java clash)
// ---------------------------------------------------------------------------

#[test]
fn singleton_holder_pass_respects_plan_facts_and_holder_unit_language() {
    let path = k3_compose_dex();
    run_plan_and_languages(&path, false, |program, full_plan, planned| {
        let ty = program
            .symbols()
            .lookup_type("Lk3/compose/ComposableSingletons$CleanLambdasKt;")
            .expect("ComposableSingletons$CleanLambdasKt");
        let cid: ClassId = program.class_id(ty).unwrap();
        let uid = full_plan.unit_of(cid).unwrap();
        let is_registered = planned.program.facts().is_singleton_holder(cid);
        let is_kotlin = planned.units.is_kotlin_unit(uid);
        let cls = ClassAst::new(cid, ty, AccessFlags(0x11));
        let mut unit = UnitAst::new(cid, vec![cls]);
        let sigs = UnitSignatures::default();
        let lift = |id| plan_util::lift_method(program, id);
        let facts = UnitFacts {
            program,
            plan: full_plan,
            sigs: &sigs,
            methods: &[],
            lift_other: &lift,
            unit: uid,
        };
        let mut fuel = Fuel::new(2_000_000);
        let changed = pass_by_name("singleton holder").run(&mut unit, &facts, &mut fuel);
        if is_registered && is_kotlin {
            assert!(changed, "registered Kotlin singleton holder must be hidden");
            assert!(unit.class(cid).unwrap().hidden.as_ref().is_some_and(|h| {
                matches!(
                    h.why,
                    dexrs_ast::HideKind::Kotlin(KotlinHide::ComposeSingletons)
                )
            }));
        } else {
            assert!(
                !changed,
                "unregistered or Java-fallback holder must NOT be hidden by singleton holder pass"
            );
            assert!(unit.class(cid).unwrap().hidden.is_none());
        }
    });
}

// ---------------------------------------------------------------------------
// 6. PlanCx smoke test: direct compose refusal prefix check
// ---------------------------------------------------------------------------

#[test]
fn plan_cx_compose_refusal_owners_are_k3() {
    for r in [
        "compose",
        "compose: remember: defaulted parameter",
        "compose: key: return or jump leaves movable group",
        "compose: singletons",
        "compose: callee in Java unit",
    ] {
        assert_eq!(
            dexrs_kotlin::KotlinRefusal::new(r).owner(),
            dexrs_kotlin::KotlinStage::K3
        );
    }
    let _ = std::any::type_name::<PlanCx<'_>>();
}

// ---------------------------------------------------------------------------
// 7. Regression tests for D7 (remember/movable/defaults AST safety)
// ---------------------------------------------------------------------------

#[test]
fn defaults_group_does_not_drop_extra_statements_in_default_branch() {
    let path = k3_compose_dex();
    run_plan_and_languages(&path, false, |program, full_plan, _| {
        let mid = find_method(program, "Lk3/compose/CleanComposeKt;", "Label");
        let ty = program
            .symbols()
            .lookup_type("Lk3/compose/CleanComposeKt;")
            .unwrap();
        let cid = program.class_id(ty).unwrap();
        let uid = full_plan.unit_of(cid).unwrap();

        let mut m = MethodAst::new(mid, MethodKind::Static, AccessFlags(0x9), JType::VOID);
        // Params: text (0), size (1), prefix (2), composer (3), $changed (4), $default (5)
        let mut param_locals = Vec::new();
        for _ in 0..6 {
            let l = m
                .body
                .add_local(dexrs_ast::LocalDecl::var(JType::INT))
                .unwrap();
            m.body.local_mut(l).unwrap().role = dexrs_ast::LocalRole::Param;
            m.params.push(dexrs_ast::JParam {
                local: l,
                annotations: vec![],
            });
            param_locals.push(l);
        }
        // Build `if (($default & 2) != 0) { sideEffect(); size = 12; }`:
        // `extract_param_assign_from_branch` MUST refuse and keep the `if` intact (not drop sideEffect)!
        m.body.stmts.push(Stmt::If {
            cond: Expr::synth(
                ExprKind::Binary {
                    op: dexrs_ast::JBinOp::Ne,
                    l: Box::new(Expr::synth(
                        ExprKind::Binary {
                            op: dexrs_ast::JBinOp::And,
                            l: Box::new(Expr::local(param_locals[5], JType::INT)),
                            r: Box::new(Expr::lit(Literal::Int(2), JType::INT)),
                        },
                        JType::INT,
                    )),
                    r: Box::new(Expr::lit(Literal::Int(0), JType::INT)),
                },
                JType::BOOLEAN,
            ),
            then: vec![
                Stmt::Expr(Expr::lit(Literal::Int(999), JType::INT)),
                Stmt::Expr(Expr::synth(
                    ExprKind::Assign {
                        target: Box::new(Expr::local(param_locals[1], JType::INT)),
                        op: None,
                        value: Box::new(Expr::lit(Literal::Int(12), JType::INT)),
                    },
                    JType::INT,
                )),
            ],
            else_: vec![],
        });
        m.compose = Some(Box::new(dexrs_ast::ComposeElision::default()));
        m.kotlin = Some(Box::new(dexrs_ast::KotlinFunDecl {
            name: "Label".into(),
            modifiers: dexrs_ast::KModifiers::PUBLIC_FINAL,
            type_params: vec![],
            receiver: None,
            receiver_local: None,
            params: vec![dexrs_ast::KParam {
                local: param_locals[1],
                name: "size".into(),
                ty: dexrs_ast::KType::not_null(JType::INT),
                default: None,
                vararg: false,
            }],
            ret: dexrs_ast::KType::not_null(JType::VOID),
        }));

        let mut cls = ClassAst::new(cid, ty, AccessFlags(0x11));
        cls.members.push(MemberAst::Method(m));
        let mut unit = UnitAst::new(cid, vec![cls]);
        let sigs = UnitSignatures::default();
        let lift = |id| plan_util::lift_method(program, id);
        let facts = UnitFacts {
            program,
            plan: full_plan,
            sigs: &sigs,
            methods: &[],
            lift_other: &lift,
            unit: uid,
        };
        let mut fuel = Fuel::new(2_000_000);
        pass_by_name("defaults group").run(&mut unit, &facts, &mut fuel);
        let (_, m_after) = unit.method(mid).unwrap();
        assert_eq!(
            m_after.body.stmts.len(),
            1,
            "default branch with extra statement must NOT be removed or have its statement dropped"
        );
    });
}
