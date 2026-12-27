//! Regression tests of the k4coro fix phase (`docs/KOTLIN.md` §2.1, §3.1, §4.2, §6.2, D3):
//! the coroutine plan check agrees with the final languages, inversion charges its work and
//! refuses with `budget` when the budget runs out, never with a partial answer.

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

use dexrs_idioms::UnitId;
use dexrs_ir::{Fuel, MethodIr};
use dexrs_kotlin::{KotlinOptions, PlanCx, invert, languages, plan};
use dexrs_model::{ClassId, MethodId, Program};

use common::plan_util;

fn libs_of(set: &str) -> Vec<PathBuf> {
    dexrs_testkit::kotlin_fixture_classpath(set).unwrap_or_default()
}

/// The method the coroutine step inverts for machine class `cid`: `invokeSuspend` of a
/// suspend lambda, the owner function of a continuation (`None` when not known without
/// lifting, as for R8-merged continuations).
fn machine_target(
    program: &Program<'_>,
    kp: &dexrs_kotlin::KotlinProgram,
    cid: ClassId,
) -> Option<MethodId> {
    let mc = kp.facts().machine(cid)?;
    if !mc.kind.is_suspend_lambda() {
        return mc.owner_function;
    }
    let def = program.get_class_by_id(cid)?;
    let symbols = program.symbols();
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
}

/// Inverts the machine whose target method `m` lifted to `ir`, as the plan check does: it
/// follows a synthetic `access$f` forwarder (`owner_function` may name it) to `f`, through its
/// one callee.
fn invert_machine(
    program: &Program<'_>,
    cx: &PlanCx<'_>,
    lift: &dyn Fn(MethodId) -> Option<MethodIr>,
    m: MethodId,
    ir: &MethodIr,
) -> Result<Option<(MethodIr, dexrs_kotlin::Inversion)>, dexrs_kotlin::KotlinRefusal> {
    let result = invert(ir, cx);
    if !matches!(result, Ok(None)) {
        return result;
    }
    let synthetic = program.method_def(m).is_some_and(|(c, i)| {
        c.methods
            .get(i)
            .is_some_and(|d| d.access.is_synthetic() || d.access.is_bridge())
    });
    let callees: Vec<MethodId> = program
        .callees(m)
        .map(|(_, c, _)| c)
        .filter(|&c| c != m)
        .collect();
    if let (true, [target]) = (synthetic, callees.as_slice()) {
        if let Some(tir) = lift(*target) {
            return invert(&tir, cx);
        }
    }
    result
}

/// Every machine of every Kotlin unit still inverts under the final languages (with the
/// method budget the driver gives `kir_of`): the plan's coroutine check, run on the
/// provisional languages, is exact once its read units are `suspend_deps` (§1.2, §6.2).
/// Returns (machines checked, failures).
fn check_final_languages(path: &Path, libs: Vec<PathBuf>) -> (usize, Vec<String>) {
    let opts = KotlinOptions {
        libraries: libs,
        ..KotlinOptions::default()
    };
    plan_util::with_program(path, |program| {
        let unit_plan = plan_util::build_units(program);
        let mut fuel = Fuel::new(opts.budgets.plan);
        let lift = |m| plan_util::lift_method(program, m);
        let kp = plan(program, &opts, &lift, &mut fuel);
        let ku = languages(&kp, program, unit_plan.units(), None, &lift, &mut fuel);
        let langs = |u: UnitId| ku.is_kotlin_unit(u);
        let unit_of = |c: ClassId| unit_plan.unit_of(c);
        let symbols = program.symbols();
        let mut samples: std::collections::BTreeMap<String, (usize, Vec<String>)> =
            std::collections::BTreeMap::new();
        for (i, u) in unit_plan.units().iter().enumerate() {
            let Some(lang) = ku.language(UnitId(u32::try_from(i).unwrap())) else {
                continue;
            };
            for r in &lang.reasons {
                if r.as_str().starts_with("coroutine:") {
                    let e = samples.entry(r.as_str().to_owned()).or_default();
                    e.0 += 1;
                    if e.1.len() < 2 {
                        let top = program
                            .get_class_by_id(u.top())
                            .map_or("?", |d| symbols.type_desc(d.ty));
                        e.1.push(top.to_owned());
                    }
                }
            }
        }
        for (r, (n, ex)) in &samples {
            println!("  K4 reason {r}: {n} units, e.g. {ex:?}");
        }
        let mut checked = 0usize;
        let mut failures = Vec::new();
        for &cid in kp.facts().machines().keys() {
            let Some(u) = unit_plan.unit_of(cid) else {
                continue;
            };
            if !ku.is_kotlin_unit(u) {
                continue;
            }
            let Some(m) = machine_target(program, &kp, cid) else {
                continue;
            };
            let Some(ir) = lift(m) else {
                continue;
            };
            let cx = PlanCx::new(
                program,
                &kp,
                &langs,
                &unit_of,
                None,
                &lift,
                Fuel::new(opts.budgets.method),
            );
            checked += 1;
            let desc = program
                .get_class_by_id(cid)
                .map_or("?", |d| symbols.type_desc(d.ty));
            match invert_machine(program, &cx, &lift, m, &ir) {
                Ok(Some(_)) => {}
                Ok(None) => failures.push(format!("{desc}: not a machine under final languages")),
                Err(r) => failures.push(format!("{desc}: {}", r.as_str())),
            }
        }
        (checked, failures)
    })
}

#[test]
fn final_languages_invert_every_machine_of_kotlin_units() {
    let mut failures = Vec::new();
    let mut checked = 0usize;
    for set in ["coroutines", "coroutinesx", "lambdas", "classes", "basics"] {
        for suffix in ["", ".r8"] {
            let path = plan_util::fixtures_dir()
                .join("dex")
                .join(format!("kotlin-{set}{suffix}.dex"));
            if !path.is_file() {
                continue;
            }
            let (n, f) = check_final_languages(&path, libs_of(set));
            checked += n;
            failures.extend(f.into_iter().map(|x| format!("{set}{suffix}: {x}")));
        }
    }
    println!("final-languages machines checked: {checked}");
    assert!(
        failures.is_empty(),
        "plan check not exact:\n  {}",
        failures.join("\n  ")
    );
}

/// Legitimate refusals of one fixture: `(unit top class, the unit's only fallback reason,
/// machine class suffixes after `$`)`.
type LegitTable = &'static [(&'static str, &'static str, &'static [&'static str])];

/// The machines of the coroutine fixtures whose refusal `docs/KOTLIN.md` mandates
/// (decisions-K4 K4-7), as `(unit top class, the unit's only fallback reason, machine
/// classes)`. Empty since K4-8 widened D3 with the `suspendCoroutineUninterceptedOrReturn`
/// (`CoroutinesKt.intrinsic`) and `suspendCancellableCoroutine` (`CoroutinesXKt.await`) rows:
/// no fixture machine is excluded.
const COROUTINES_LEGIT: LegitTable = &[];

/// See [`COROUTINES_LEGIT`].
const COROUTINESX_LEGIT: LegitTable = &[];

/// One state machine of a fixture as the export decides it: its class, its unit's top class,
/// whether the unit is Kotlin under the final languages, the unit's fallback reasons, and
/// whether its machine inverts under those languages.
struct MachineRow {
    class: String,
    unit_top: String,
    kotlin: bool,
    reasons: Vec<String>,
    inverts: bool,
}

/// The machines of `path` with the plan's final unit languages (`languages`, the call the
/// driver makes, `docs/KOTLIN.md` §1.2): a machine is rewritten in the export exactly when its
/// unit is Kotlin, and D3 requires every machine of a Kotlin unit to invert.
fn machine_rows(path: &Path, libs: Vec<PathBuf>) -> Vec<MachineRow> {
    let opts = KotlinOptions {
        libraries: libs,
        ..KotlinOptions::default()
    };
    plan_util::with_program(path, |program| {
        let unit_plan = plan_util::build_units(program);
        let mut fuel = Fuel::new(opts.budgets.plan);
        let lift = |m| plan_util::lift_method(program, m);
        let kp = plan(program, &opts, &lift, &mut fuel);
        let ku = languages(&kp, program, unit_plan.units(), None, &lift, &mut fuel);
        let langs = |u: UnitId| ku.is_kotlin_unit(u);
        let unit_of = |c: ClassId| unit_plan.unit_of(c);
        let symbols = program.symbols();
        let desc_of = |c: ClassId| {
            program
                .get_class_by_id(c)
                .map_or("?", |d| symbols.type_desc(d.ty))
                .to_owned()
        };
        let mut rows = Vec::new();
        for &cid in kp.facts().machines().keys() {
            let u = unit_plan
                .unit_of(cid)
                .unwrap_or_else(|| panic!("{}: machine without a unit", desc_of(cid)));
            let unit = unit_plan.units().get(u.index()).expect("unit");
            let lang = ku.language(u);
            let kotlin = ku.is_kotlin_unit(u);
            let cx = PlanCx::new(
                program,
                &kp,
                &langs,
                &unit_of,
                None,
                &lift,
                Fuel::new(opts.budgets.method),
            );
            let inverts = machine_target(program, &kp, cid)
                .and_then(|m| lift(m).map(|ir| (m, ir)))
                .is_some_and(|(m, ir)| {
                    matches!(invert_machine(program, &cx, &lift, m, &ir), Ok(Some(_)))
                });
            rows.push(MachineRow {
                class: desc_of(cid),
                unit_top: desc_of(unit.top()),
                kotlin,
                reasons: lang.map_or_else(Vec::new, |l| {
                    l.reasons.iter().map(|r| r.as_str().to_owned()).collect()
                }),
                inverts,
            });
        }
        rows
    })
}

/// decisions-K4 K4-7: on the four coroutine fixtures, with the fixtures' `--kotlin-lib` class
/// path and the final unit languages, `rewritten / (machines - legitimately refused)` is at
/// least 90% per variant and overall. The legitimate refusals are listed exactly: every one is
/// in a Java unit whose only reason is the listed one, and every other machine is rewritten.
/// D3 holds: no Kotlin unit keeps a machine that does not invert.
#[test]
fn export_rate_excluding_legit_refusals_is_at_least_90_percent() {
    let variants: [(&str, &str, LegitTable, usize); 4] = [
        ("coroutines", "", COROUTINES_LEGIT, 17),
        ("coroutines", ".r8", COROUTINES_LEGIT, 17),
        ("coroutinesx", "", COROUTINESX_LEGIT, 28),
        ("coroutinesx", ".r8", COROUTINESX_LEGIT, 28),
    ];
    let (mut all_machines, mut all_legit, mut all_rewritten) = (0usize, 0usize, 0usize);
    for (set, suffix, legit, census) in variants {
        let name = format!("kotlin-{set}{suffix}");
        let path = plan_util::fixtures_dir()
            .join("dex")
            .join(format!("{name}.dex"));
        let libs = libs_of(set);
        assert!(!libs.is_empty(), "{name}: no --kotlin-lib class path");
        let rows = machine_rows(&path, libs);
        assert_eq!(rows.len(), census, "{name}: machine census");
        // The exact legitimate set: `class -> (unit top, reason)`.
        let mut expected = std::collections::BTreeMap::new();
        for &(top, reason, machines) in legit {
            let outer = top.trim_end_matches(';');
            for m in machines {
                expected.insert(format!("{outer}${m};"), (top, reason));
            }
        }
        let mut problems = Vec::new();
        let (mut n_legit, mut rewritten) = (0usize, 0usize);
        for row in &rows {
            if row.kotlin && !row.inverts {
                problems.push(format!(
                    "D3: {} prints uninverted in a Kotlin unit",
                    row.class
                ));
            }
            let rewritten_here = row.kotlin && row.inverts;
            match expected.get(row.class.as_str()) {
                Some(&(top, reason)) => {
                    n_legit += 1;
                    if rewritten_here {
                        problems.push(format!(
                            "{}: listed legit but now rewritten; update the list",
                            row.class
                        ));
                    }
                    if row.unit_top != top || row.kotlin {
                        problems.push(format!(
                            "{}: expected in Java unit {top}, got {} (kotlin {})",
                            row.class, row.unit_top, row.kotlin
                        ));
                    }
                    let want = format!("{}{reason}", dexrs_kotlin::FALLBACK_PREFIX);
                    if row.reasons != [reason] && row.reasons != [want.clone()] {
                        problems.push(format!(
                            "{}: unit reasons {:?}, expected only {reason:?}",
                            row.class, row.reasons
                        ));
                    }
                }
                None if rewritten_here => rewritten += 1,
                None => problems.push(format!(
                    "{}: not rewritten and not a legitimate refusal (unit {}, kotlin {}, \
                     inverts {}, reasons {:?})",
                    row.class, row.unit_top, row.kotlin, row.inverts, row.reasons
                )),
            }
        }
        assert_eq!(
            n_legit,
            expected.len(),
            "{name}: a listed legit machine is missing"
        );
        let denom = rows.len() - n_legit;
        println!(
            "{name}: machines {}, legit {n_legit}, rewritten {rewritten}/{denom}",
            rows.len()
        );
        assert!(problems.is_empty(), "{name}:\n  {}", problems.join("\n  "));
        assert!(
            rewritten * 10 >= denom * 9,
            "{name}: rewritten {rewritten}/{denom} < 90%"
        );
        all_machines += rows.len();
        all_legit += n_legit;
        all_rewritten += rewritten;
    }
    let denom = all_machines - all_legit;
    println!(
        "overall: machines {all_machines}, legit {all_legit}, rewritten {all_rewritten}/{denom}"
    );
    assert_eq!((all_machines, all_legit), (90, 0));
    assert!(denom > 0 && all_rewritten * 10 >= denom * 9);
}

/// The coroutine fixtures' suspend functions without a machine are plan checked; since K4-8
/// the builder functions `intrinsic` (`suspendCoroutineUninterceptedOrReturn`) and
/// `Service.await` (`suspendCancellableCoroutine`) are accepted, so no unit keeps a coroutine
/// refusal (`tests/k4_coro_builders.rs` has the refused shapes).
#[test]
fn suspend_functions_without_machine_are_plan_checked() {
    // K4-8: the builder functions (`intrinsic`, `Service.await`) are accepted, so no unit of
    // the four fixtures keeps a coroutine refusal.
    for (dex, expect) in [
        ("kotlin-coroutines.dex", &[][..]),
        ("kotlin-coroutines.r8.dex", &[][..]),
        ("kotlin-coroutinesx.dex", &[][..]),
        ("kotlin-coroutinesx.r8.dex", &[][..]),
    ] {
        let expect: &[&str] = expect;
        let set = if dex.contains("coroutinesx") {
            "coroutinesx"
        } else {
            "coroutines"
        };
        let opts = KotlinOptions {
            libraries: libs_of(set),
            ..KotlinOptions::default()
        };
        let path = plan_util::fixtures_dir().join("dex").join(dex);
        plan_util::with_program(&path, |program| {
            let unit_plan = plan_util::build_units(program);
            let mut fuel = Fuel::new(opts.budgets.plan);
            let lift = |m| plan_util::lift_method(program, m);
            let kp = plan(program, &opts, &lift, &mut fuel);
            let ku = languages(&kp, program, unit_plan.units(), None, &lift, &mut fuel);
            let mut reasons = Vec::new();
            for i in 0..unit_plan.units().len() {
                if let Some(lang) = ku.language(UnitId(u32::try_from(i).unwrap())) {
                    reasons.extend(lang.reasons.iter().map(|r| r.as_str().to_owned()));
                }
            }
            for e in expect {
                assert!(
                    reasons.iter().any(|r| r == e),
                    "{dex}: expected reason {e:?}, got {reasons:?}"
                );
            }
            assert!(
                !reasons.iter().any(|r| r == "coroutine: stub"),
                "{dex}: K1 stub reason left: {reasons:?}"
            );
            assert!(
                !reasons.iter().any(|r| r.contains("coroutine:")),
                "{dex}: coroutine refusal left: {reasons:?}"
            );
        });
    }
}

fn two_steps_ir<R>(
    f: impl FnOnce(&Program<'_>, &dexrs_kotlin::KotlinProgram, &MethodIr) -> R,
) -> R {
    let path = plan_util::fixtures_dir().join("dex/kotlin-coroutines.dex");
    let opts = KotlinOptions {
        libraries: libs_of("coroutines"),
        ..KotlinOptions::default()
    };
    plan_util::with_program(&path, |program| {
        let mut fuel = Fuel::new(opts.budgets.plan);
        let lift = |m| plan_util::lift_method(program, m);
        let kp = plan(program, &opts, &lift, &mut fuel);
        let symbols = program.symbols();
        let ty = symbols
            .lookup_type("Lfx/kotlin/coroutines/CoroutinesKt;")
            .unwrap();
        let def = program.class(ty).unwrap();
        let m = def
            .methods
            .iter()
            .find(|m| symbols.get_string(symbols.method(m.id).name) == Some("twoSteps"))
            .unwrap();
        let ir = lift(m.id).unwrap();
        f(program, &kp, &ir)
    })
}

/// An exhausted or short budget refuses with `budget`; every budget either gives the full
/// answer or `budget`, never a partial inversion (§2.1).
#[test]
fn invert_short_budget_refuses_with_budget() {
    two_steps_ir(|program, kp, ir| {
        let all_kt = |_: UnitId| true;
        let unit_of = |_: ClassId| None;
        let lift = |m| plan_util::lift_method(program, m);
        let run = |units: u64| {
            let cx = PlanCx::new(
                program,
                kp,
                &all_kt,
                &unit_of,
                None,
                &lift,
                Fuel::new(units),
            );
            let r = invert(ir, &cx);
            (r, units.saturating_sub(cx.fuel_left()))
        };
        let (full, full_cost) = run(2_000_000);
        let (full_ir, _) = full.expect("inverts").expect("a machine");
        // Every whole-IR pass is charged: far more than the old flat unit.
        let passes = (ir.insts.len() + ir.blocks.len()) as u64;
        assert!(
            full_cost >= passes,
            "charged {full_cost} < one pass {passes}"
        );
        let mut budget_refusals = 0usize;
        let mut units = 0u64;
        while units <= full_cost + 1 {
            match run(units).0 {
                Err(r) => {
                    assert_eq!(r.as_str(), "budget", "budget {units}");
                    budget_refusals += 1;
                }
                Ok(Some((got, _))) => assert_eq!(got, full_ir, "budget {units}: partial answer"),
                Ok(None) => panic!("budget {units}: not a machine"),
            }
            units = units * 2 + 1;
        }
        assert!(budget_refusals > 0);
        assert!(run(0).0.is_err_and(|r| r.as_str() == "budget"));
    });
}

/// `kir_of` reports why a machine stayed uninverted (`KirOf::refusal`, a plan mismatch in a
/// Kotlin unit), and nothing for a method that is not a machine.
#[test]
fn kir_of_reports_its_refusal() {
    two_steps_ir(|program, kp, ir| {
        let all_kt = |_: UnitId| true;
        let unit_of = |_: ClassId| None;
        let lift = |m| plan_util::lift_method(program, m);
        let cx = PlanCx::new(program, kp, &all_kt, &unit_of, None, &lift, Fuel::new(3));
        let k = dexrs_kotlin::kir_of(ir, &cx);
        assert!(k.inversion.is_none());
        assert_eq!(
            k.refusal.as_ref().map(dexrs_kotlin::KotlinRefusal::as_str),
            Some("budget")
        );
        let cx = PlanCx::new(
            program,
            kp,
            &all_kt,
            &unit_of,
            None,
            &lift,
            Fuel::new(2_000_000),
        );
        let k = dexrs_kotlin::kir_of(ir, &cx);
        assert!(k.inversion.is_some() && k.refusal.is_none());
    });
}

/// On mobywatel, every machine of every Kotlin unit inverts under the final languages: the
/// plan never leaves a raw machine to a Kotlin unit's rows (D3).
#[test]
#[ignore = "real-application APK test; run with DEXRS_APKS or DEXRS_MOBYWATEL_APK"]
fn apk_k4_mobywatel_final_languages_invert_every_machine() {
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
    let (checked, failures) = check_final_languages(&apk, Vec::new());
    println!(
        "mobywatel: {checked} machines of Kotlin units checked, {} failed",
        failures.len()
    );
    for f in failures.iter().take(20) {
        println!("  {f}");
    }
    assert!(checked > 1_000);
    assert!(
        failures.is_empty(),
        "{} machines not inverted",
        failures.len()
    );
}

/// The `--kotlin-lib` index records each referenced library class's superclasses and
/// superinterfaces transitively, through library classes the program never names, so a
/// widening cast `Dispatchers.Default as CoroutineContext` is known redundant
/// (`CoroutineDispatcher` -> `AbstractCoroutineContextElement` / `ContinuationInterceptor` ->
/// `CoroutineContext$Element` -> `CoroutineContext`; repair-K4, `coroutinesx`'s `switched`).
#[test]
fn library_supertype_closure_crosses_unreferenced_library_classes() {
    let path = plan_util::fixtures_dir()
        .join("dex")
        .join("kotlin-coroutinesx.dex");
    let opts = KotlinOptions {
        libraries: libs_of("coroutinesx"),
        ..KotlinOptions::default()
    };
    plan_util::with_program(&path, |program| {
        let mut fuel = Fuel::new(opts.budgets.plan);
        let lift = |m| plan_util::lift_method(program, m);
        let kp = plan(program, &opts, &lift, &mut fuel);
        let s = program.symbols();
        let disp = s
            .lookup_type("Lkotlinx/coroutines/CoroutineDispatcher;")
            .expect("CoroutineDispatcher referenced");
        let lib = kp.library();
        assert!(lib.class_file_subtype(disp, "Lkotlin/coroutines/CoroutineContext;"));
        assert!(lib.class_file_subtype(disp, "Lkotlin/coroutines/ContinuationInterceptor;"));
        assert!(
            lib.class_file_subtype(disp, "Lkotlin/coroutines/AbstractCoroutineContextElement;")
        );
        assert!(!lib.class_file_subtype(disp, "Lkotlinx/coroutines/Job;"));
        assert!(!lib.class_file_subtype(disp, "Ljava/lang/Object;"));
    });
}
