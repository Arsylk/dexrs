//! Env-gated real-application (mobywatel) checks of the K4f runtime roles: the R8-renamed
//! kotlinx `suspendCancellableCoroutine` roles resolve by shape, the `probeCoroutineSuspended`
//! tie-break picks the tail probe, and `intercepted` accepts the facade subclass's inherited
//! static (`k4-builders-design.md` §5).
//!
//! `cargo test --profile release-test -p dexrs-kotlin --test k4f_apk -- --ignored --nocapture`

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::print_stdout,
    clippy::print_stderr
)]

use super::common;

use std::path::PathBuf;

use dexrs_idioms::UnitId;
use dexrs_ir::Fuel;
use dexrs_kotlin::{KotlinOptions, languages, plan};

use common::plan_util;

fn mobywatel_path() -> Option<PathBuf> {
    if let Ok(path) = std::env::var("DEXRS_MOBYWATEL_APK") {
        let pb = PathBuf::from(path.trim());
        if pb.is_file() {
            return Some(pb);
        }
    }
    if let Ok(env) = std::env::var("DEXRS_APKS") {
        for p in env.split(':') {
            let pb = PathBuf::from(p.trim());
            if pb
                .file_name()
                .is_some_and(|n| n.to_string_lossy().contains("mobywatel"))
                && pb.is_file()
            {
                return Some(pb);
            }
        }
    }
    None
}

#[test]
#[ignore = "real APK test (set DEXRS_APKS or DEXRS_MOBYWATEL_APK)"]
fn apk_k4f_mobywatel_builder_roles() {
    let Some(path) = mobywatel_path() else {
        eprintln!("skipping: mobywatel APK not found");
        return;
    };
    let opts = KotlinOptions::default();
    plan_util::with_program(&path, |program| {
        let mut fuel = Fuel::new(opts.budgets.plan);
        let lift = |m| plan_util::lift_method(program, m);
        let kp = plan(program, &opts, &lift, &mut fuel);
        let rt = kp.runtime();
        let s = program.symbols();
        let desc = |m| s.method_descriptor(m);
        assert_eq!(
            rt.intercepted().map(desc).as_deref(),
            Some("Luq/c;->c(Ltq/e;)Ltq/e;")
        );
        let alias = s.lookup_method_desc("Luq/b;->c(Ltq/e;)Ltq/e;").unwrap();
        assert!(rt.is_intercepted(alias), "inherited static Luq/b;->c");
        assert_eq!(
            rt.probe_coroutine_suspended().map(desc).as_deref(),
            Some("Lvq/g;->c(Ltq/e;)V")
        );
        let resumed = s.lookup_method_desc("Lvq/g;->b(Ltq/e;)V").unwrap();
        assert!(!rt.is_probe_coroutine_suspended(resumed));
        assert_eq!(
            rt.safe_continuation()
                .map(|t| s.type_desc(t).to_owned())
                .as_deref(),
            Some("Ltq/k;")
        );
        let c = rt
            .kotlinx_cancellable()
            .expect("CancellableContinuationImpl by shape");
        assert_eq!(s.type_desc(c.impl_ty), "Lju/p;");
        assert_eq!(s.type_desc(c.iface), "Lju/n;");
        assert_eq!(desc(c.ctor), "Lju/p;-><init>(Ltq/e;I)V");
        assert_eq!(desc(c.init_cancellability), "Lju/p;->D()V");
        assert_eq!(desc(c.get_result), "Lju/p;->x()Ljava/lang/Object;");
    });
}

#[test]
#[ignore = "real APK test (set DEXRS_APKS or DEXRS_MOBYWATEL_APK)"]
fn apk_k4f_mobywatel_builder_sites() {
    let Some(path) = mobywatel_path() else {
        eprintln!("skipping: mobywatel APK not found");
        return;
    };
    let opts = KotlinOptions::default();
    plan_util::with_program(&path, |program| {
        let unit_plan = plan_util::build_units(program);
        let mut fuel = Fuel::new(opts.budgets.plan);
        let lift = |m| plan_util::lift_method(program, m);
        let kp = plan(program, &opts, &lift, &mut fuel);
        let ku = languages(&kp, program, unit_plan.units(), None, &lift, &mut fuel);
        let s = program.symbols();

        let mut cls_to_unit = std::collections::BTreeMap::new();
        for (ui, unit) in unit_plan.units().iter().enumerate() {
            let uid = UnitId(u32::try_from(ui).unwrap());
            for cid in unit.classes() {
                cls_to_unit.insert(cid, uid);
            }
        }
        let all_kt = |_: UnitId| true;
        let unit_of = |cid| cls_to_unit.get(&cid).copied();

        // 1. Unit-tail (b) machine-less CCI sites and in-machine CCI sites whose units plan Kotlin
        //    with zero refusals.
        for desc in [
            "La4/z0;->D1(Ler/p;Ltq/e;)Ljava/lang/Object;",
            "La4/z0$a;->k2(La4/q;Ltq/e;)Ljava/lang/Object;",
            "Lu4/c;->d(Lu4/s0;Landroid/content/Context;Ltq/e;)Ljava/lang/Object;",
            "Lzz/d;->b(Ljava/lang/String;Ltq/e;)Ljava/lang/Object;",
            "Loz/a;->a(Ltq/e;)Ljava/lang/Object;",
            "Lmu/s0;->e(Ltq/e;)Ljava/lang/Object;",
            "Lju/z0;->a(Ltq/e;)Ljava/lang/Object;",
            "Lju/z0;->b(JLtq/e;)Ljava/lang/Object;",
            "Led/r;->a(Landroidx/lifecycle/j;Ltq/e;)Ljava/lang/Object;",
            "Llc/e;->a(Ltq/e;)Ljava/lang/Object;",
            "Lf2/al;->d(Lf2/xl;Ltq/e;)Ljava/lang/Object;",
        ] {
            let m = s.lookup_method_desc(desc).expect(desc);
            let cid = program.class_id(s.method(m).class).expect(desc);
            let uid = cls_to_unit[&cid];
            assert!(
                ku.is_kotlin_unit(uid),
                "{desc}: expected Kotlin unit, got reasons {:?}",
                ku.language(uid).map(|l| &l.reasons)
            );
        }

        // 2. Unit-tail (b), in-machine (including inside try), and in-suspend-lambda CCI sites
        //    invert cleanly with `verify_failed == false`.
        for desc in [
            "Lmu/s0;->e(Ltq/e;)Ljava/lang/Object;",
            "Lju/z0;->a(Ltq/e;)Ljava/lang/Object;",
            "Lju/z0;->b(JLtq/e;)Ljava/lang/Object;",
            "Led/r;->a(Landroidx/lifecycle/j;Ltq/e;)Ljava/lang/Object;",
            "Llc/e;->a(Ltq/e;)Ljava/lang/Object;",
            "Lf2/al;->d(Lf2/xl;Ltq/e;)Ljava/lang/Object;",
            "Lja/i1;->a0(Ler/a;Ltq/e;)Ljava/lang/Object;",
            "Llu/u;->b(Llu/w;Ler/a;Ltq/e;)Ljava/lang/Object;",
            "Lu0/m1;->a0(Ltq/e;)Ljava/lang/Object;",
            "Lu0/m1;->b0(Ltq/e;)Ljava/lang/Object;",
            "Landroidx/lifecycle/g0$a$a;->J(Ljava/lang/Object;)Ljava/lang/Object;",
            "Lf2/mr$b;->J(Ljava/lang/Object;)Ljava/lang/Object;",
            "Lh2/i0$b;->J(Ljava/lang/Object;)Ljava/lang/Object;",
            "Lqw/a$b;->J(Ljava/lang/Object;)Ljava/lang/Object;",
        ] {
            let m = s.lookup_method_desc(desc).expect(desc);
            let ir = lift(m).expect(desc);
            let cx = dexrs_kotlin::PlanCx::new(
                program,
                &kp,
                &all_kt,
                &unit_of,
                None,
                &lift,
                Fuel::new(opts.budgets.method),
            );
            let kir = dexrs_kotlin::kir_of(&ir, &cx);
            assert!(!kir.verify_failed, "{desc}: kir verify_failed");
            assert!(
                kir.inversion.is_some(),
                "{desc}: expected inversion, got refusal {:?}",
                kir.refusal
            );
        }

        // 3. Non-matching kotlinx builders remain refused as `coroutine: kotlinx builder`.
        for desc in [
            "Landroidx/concurrent/futures/e;->b(Lcom/google/common/util/concurrent/q;Ltq/e;)Ljava/lang/Object;",
            "Lju/j2;->B(Ltq/e;)Ljava/lang/Object;",
            "Llu/e;->d1(Llu/m;IJLtq/e;)Ljava/lang/Object;",
        ] {
            let m = s.lookup_method_desc(desc).expect(desc);
            let cid = program.class_id(s.method(m).class).expect(desc);
            let uid = cls_to_unit[&cid];
            assert!(!ku.is_kotlin_unit(uid), "{desc}: must stay Java");
            let has_kotlinx = ku.language(uid).is_some_and(|l| {
                l.reasons
                    .iter()
                    .any(|r| r.as_str() == "coroutine: kotlinx builder")
            });
            assert!(
                has_kotlinx,
                "{desc}: expected `coroutine: kotlinx builder`, got {:?}",
                ku.language(uid).map(|l| &l.reasons)
            );
        }
    });
}

#[test]
#[ignore = "real APK test (set DEXRS_APKS or DEXRS_MOBYWATEL_APK)"]
fn apk_k4f_mobywatel_m5_fallback_buckets() {
    let Some(path) = mobywatel_path() else {
        eprintln!("skipping: mobywatel APK not found");
        return;
    };
    let opts = KotlinOptions::default();
    plan_util::with_program(&path, |program| {
        let unit_plan = plan_util::build_units(program);
        let mut fuel = Fuel::new(opts.budgets.plan);
        let lift = |m| plan_util::lift_method(program, m);
        let kp = plan(program, &opts, &lift, &mut fuel);
        let ku = languages(&kp, program, unit_plan.units(), None, &lift, &mut fuel);
        let s = program.symbols();

        let mut cls_to_unit = std::collections::BTreeMap::new();
        for (ui, unit) in unit_plan.units().iter().enumerate() {
            let uid = UnitId(u32::try_from(ui).unwrap());
            for &cid in unit.classes() {
                cls_to_unit.insert(cid, uid);
            }
        }
        let unit_of = |cid| cls_to_unit.get(&cid).copied();
        let all_kt = |_: UnitId| true;

        // 1. M5 buckets reduced to 0 across all candidate units:
        //    - `suspend lambda modifies parameter field`
        //    - `COROUTINE_SUSPENDED test not inverted`
        //    - `suspend lambda created with non-null completion`
        for (reason, count) in ku.fallback_counts() {
            for eliminated in [
                "coroutine: suspend lambda modifies parameter field",
                "coroutine: COROUTINE_SUSPENDED test not inverted",
                "coroutine: suspend lambda created with non-null completion",
            ] {
                assert!(
                    !reason.contains(eliminated),
                    "expected 0 units with `{eliminated}`, got {count} ({reason})"
                );
            }
        }

        // 2. Representative mobywatel methods from each M5 rule invert with `verify_failed == false`:
        //    - Room DAO static synthetic `invoke-super` forwarder (`a$d.J`)
        //    - Post-dispatch `CheckCast` self-spill & dead-param spill-slot reuse (`h0$c.J`, `a$e.J`, `k2$b.J`)
        //    - `$default` stub tail-call (`La2/m3;->g`) & dead `dst == None` sentinel tail-call (`Lju/y;->I`)
        //    - Non-trailing `Continuation` `<init>` (`Le/r1$b.J`, `Lz64/i$b.J`)
        for desc in [
            "Lpl/gov/coi/mjunior/technical/async/data/storage/a$d;->J(Ljava/lang/Object;)Ljava/lang/Object;",
            "Landroidx/compose/ui/platform/h0$c;->J(Ljava/lang/Object;)Ljava/lang/Object;",
            "Landroidx/compose/foundation/a$e;->J(Ljava/lang/Object;)Ljava/lang/Object;",
            "La2/k2$b;->J(Ljava/lang/Object;)Ljava/lang/Object;",
            "La2/m3;->g(Ltq/e;)Ljava/lang/Object;",
            "Lju/y;->I(Ltq/e;)Ljava/lang/Object;",
            "Le/r1$b;->J(Ljava/lang/Object;)Ljava/lang/Object;",
            "Lz64/i$b;->J(Ljava/lang/Object;)Ljava/lang/Object;",
        ] {
            let m = s.lookup_method_desc(desc).expect(desc);
            let ir = lift(m).expect(desc);
            let cx = dexrs_kotlin::PlanCx::new(
                program,
                &kp,
                &all_kt,
                &unit_of,
                None,
                &lift,
                Fuel::new(opts.budgets.method),
            );
            let kir = dexrs_kotlin::kir_of(&ir, &cx);
            assert!(!kir.verify_failed, "{desc}: kir verify_failed");
            assert!(
                kir.inversion.is_some(),
                "{desc}: expected inversion, got refusal {:?}",
                kir.refusal
            );
        }

        // 3. True refusals remain refused (no weakening):
        //    - `SmartAppService`: private obfuscated non-metadata suspend helper -> `non-suspend callee`
        //    - `Lnu/w;` (`SafeCollector`): hand-written ContinuationImpl -> `non-canonical continuation invokeSuspend`
        for (tdesc, want) in [
            (
                "Lcom/pl/pwpw/mobile/edoapp/edoLibrary/api/SmartAppService;",
                "coroutine: non-suspend callee",
            ),
            (
                "Lnu/w;",
                "coroutine: non-canonical continuation invokeSuspend",
            ),
        ] {
            let cid = s
                .lookup_type(tdesc)
                .and_then(|t| program.class_id(t))
                .expect(tdesc);
            let uid = cls_to_unit[&cid];
            assert!(!ku.is_kotlin_unit(uid), "{tdesc}: must stay Java");
            assert!(
                ku.language(uid)
                    .is_some_and(|l| l.reasons.iter().any(|r| r.as_str() == want)),
                "{tdesc}: expected `{want}`, got {:?}",
                ku.language(uid).map(|l| &l.reasons)
            );
        }
    });
}
