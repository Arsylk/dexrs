//! The K4-8 builder rows (`decisions-K4.md` K4-8; row text in
//! `.orchestration/plugins/reports/k4-builders-design.md` §2, §3 and its review amendments):
//! `suspendCoroutineUninterceptedOrReturn` and `suspendCancellableCoroutine` in a suspend
//! function without a machine. Positive: the real fixtures (`intrinsic`, `Service.await`, d8
//! and `.r8`) plan Kotlin. Negative: one exactness condition broken per case, in a copy of the
//! fixture whose one method body was edited (`tests/data/k4_coro_builders/gen.py`), each
//! refused with its row's reason (D3 (i): the unit falls back to Java).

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
use dexrs_ir::Fuel;
use dexrs_kotlin::{KotlinOptions, languages, plan};

use common::plan_util;

fn libs_of(set: &str) -> Vec<PathBuf> {
    dexrs_testkit::kotlin_fixture_classpath(set).unwrap_or_default()
}

fn data(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/data/k4_coro_builders")
        .join(name)
}

/// The final-language reasons of the unit whose top class is `top`, and whether it is Kotlin.
fn unit_reasons(path: &Path, set: &str, top: &str) -> (bool, Vec<String>) {
    let libs = libs_of(set);
    assert!(!libs.is_empty(), "{set}: no --kotlin-lib class path");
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
        let symbols = program.symbols();
        for (i, unit) in unit_plan.units().iter().enumerate() {
            let top_desc = program
                .get_class_by_id(unit.top())
                .map(|d| symbols.type_desc(d.ty).to_owned());
            if top_desc.as_deref() != Some(top) {
                continue;
            }
            let u = UnitId(u32::try_from(i).unwrap());
            let reasons = ku.language(u).map_or_else(Vec::new, |l| {
                l.reasons.iter().map(|r| r.as_str().to_owned()).collect()
            });
            return (ku.is_kotlin_unit(u), reasons);
        }
        panic!("{}: no unit {top}", path.display());
    })
}

const CO_TOP: &str = "Lfx/kotlin/coroutines/CoroutinesKt;";
const CX_TOP: &str = "Lfx/kotlin/coroutinesx/CoroutinesXKt;";

/// Positive: both rows accept the real fixtures, so the facades (and their machines) plan
/// Kotlin with no coroutine refusal, on d8 and `.r8`.
#[test]
fn builder_rows_accept_the_fixtures() {
    for (dex, set, top) in [
        ("kotlin-coroutines.dex", "coroutines", CO_TOP),
        ("kotlin-coroutines.r8.dex", "coroutines", CO_TOP),
        ("kotlin-coroutinesx.dex", "coroutinesx", CX_TOP),
        ("kotlin-coroutinesx.r8.dex", "coroutinesx", CX_TOP),
    ] {
        let path = plan_util::fixtures_dir().join("dex").join(dex);
        let (kotlin, reasons) = unit_reasons(&path, set, top);
        assert!(kotlin, "{dex}: {top} is Java: {reasons:?}");
        assert!(
            !reasons.iter().any(|r| r.contains("coroutine:")),
            "{dex}: coroutine refusal left: {reasons:?}"
        );
    }
}

/// `.r8o` removed the probe test: the builders keep their refusal (only counted).
#[test]
fn builder_rows_refuse_the_r8o_fixtures() {
    for (dex, set) in [
        ("kotlin-coroutines.r8o.dex", "coroutines"),
        ("kotlin-coroutinesx.r8o.dex", "coroutinesx"),
    ] {
        let path = plan_util::fixtures_dir().join("dex").join(dex);
        let opts = KotlinOptions {
            libraries: libs_of(set),
            ..KotlinOptions::default()
        };
        plan_util::with_program(&path, |program| {
            let mut fuel = Fuel::new(opts.budgets.plan);
            let lift = |m| plan_util::lift_method(program, m);
            let kp = plan(program, &opts, &lift, &mut fuel);
            // R8 renamed kotlinx: the `suspendCancellableCoroutine` roles stay unresolved.
            assert!(
                kp.runtime().kotlinx_cancellable().is_none(),
                "{dex}: kotlinx roles resolved under renaming"
            );
        });
    }
}

/// Negative: each case breaks one exactness condition of a row; the unit refuses with the
/// row's reason (and only for that function).
#[test]
fn builder_rows_refuse_each_broken_condition() {
    const ESCAPES: &str = "coroutine: completion stored or passed elsewhere";
    const KOTLINX: &str = "coroutine: kotlinx builder";
    const TAIL: &str = "coroutine: builder tail not recognised";
    let cases: &[(&str, &str, &str, Option<&str>)] = &[
        // suspendCoroutineUninterceptedOrReturn (CoroutinesKt.intrinsic, d8)
        ("sc_return_in_region", "coroutines", CO_TOP, Some(ESCAPES)),
        (
            "sc_instance_of",
            "coroutines",
            CO_TOP,
            Some("coroutine: continuation escapes"),
        ),
        ("sc_k_receiver", "coroutines", CO_TOP, Some(ESCAPES)),
        ("sc_suspend_call", "coroutines", CO_TOP, Some(ESCAPES)),
        ("sc_intercepted", "coroutines", CO_TOP, Some(KOTLINX)),
        ("sc_no_probe", "coroutines", CO_TOP, Some(ESCAPES)),
        // A monitor nested inside the region is accepted.
        ("sc_monitor_inside_ok", "coroutines", CO_TOP, None),
        // A monitor held across the region (entered before the body, exited after the tail):
        // the exit between the tail and `return r` leaves no tail use the row accepts.
        ("sc_monitor_crossing", "coroutines", CO_TOP, Some(TAIL)),
        // The builder under a catch handler in a function without a machine: the handler
        // edge leaves the region (single exit).
        ("sc_in_try", "coroutines", CO_TOP, Some(ESCAPES)),
        // suspendCancellableCoroutine (CoroutinesXKt.await, .r8)
        ("cc_mode2", "coroutinesx", CX_TOP, Some(KOTLINX)),
        // `s` used after `getResult` (outside the region): no tail use the row accepts.
        ("cc_s_after_result", "coroutinesx", CX_TOP, Some(TAIL)),
        (
            "cc_no_init_cancellability",
            "coroutinesx",
            CX_TOP,
            Some(KOTLINX),
        ),
        ("cc_k_in_body", "coroutinesx", CX_TOP, Some(ESCAPES)),
        ("cc_impl_member", "coroutinesx", CX_TOP, Some(KOTLINX)),
        // The body names the CCI role: `s` cast to the implementation class and stored, or a
        // second `new CancellableContinuationImpl` (the row's inherited naming condition).
        ("cc_cast_impl", "coroutinesx", CX_TOP, Some(KOTLINX)),
        ("cc_second_cci", "coroutinesx", CX_TOP, Some(KOTLINX)),
        (
            "cc_get_result_not_adjacent",
            "coroutinesx",
            CX_TOP,
            Some(KOTLINX),
        ),
    ];
    let mut problems = Vec::new();
    for &(case, set, top, want) in cases {
        let path = data(&format!("{case}.dex"));
        let (kotlin, reasons) = unit_reasons(&path, set, top);
        let coro: Vec<&String> = reasons
            .iter()
            .filter(|r| r.contains("coroutine:"))
            .collect();
        match want {
            Some(w) => {
                if kotlin || coro.len() != 1 || !coro[0].ends_with(w) {
                    problems.push(format!(
                        "{case}: expected only {w:?}, got kotlin {kotlin} {reasons:?}"
                    ));
                }
            }
            None => {
                if !kotlin || !coro.is_empty() {
                    problems.push(format!(
                        "{case}: expected Kotlin, got kotlin {kotlin} {reasons:?}"
                    ));
                }
            }
        }
    }
    assert!(problems.is_empty(), "\n  {}", problems.join("\n  "));
}

/// Renamed kotlinx (review fixup r2): the coroutinesx d8 fixture with
/// `CancellableContinuationImpl`, `CancellableContinuation` and `IntrinsicsKt.intercepted`
/// renamed (`zz/P`, `zz/N`, `zz/I.a`), the probe and sentinel keeping their names. No CCI role
/// resolves and `intercepted` is unknown, so `P(I.a(K), 1)` must not pass as a
/// `suspendCoroutineUninterceptedOrReturn` body using K as a plain value: K passed to a
/// `(Continuation)Continuation` static, or to the constructor of a class implementing
/// `Continuation`, refuses. The unit falls back to Java (D3 (i)).
#[test]
fn builder_rows_refuse_renamed_cci_with_unresolved_intercepted() {
    let path = data("renamed_cci_unresolved_intercepted.dex");
    let (kotlin, reasons) = unit_reasons(&path, "coroutinesx", CX_TOP);
    assert!(
        !kotlin,
        "renamed CCI planned Kotlin (raw builder would print): {reasons:?}"
    );
    assert!(
        reasons.iter().any(|r| r.contains("coroutine:")),
        "renamed CCI: no coroutine refusal: {reasons:?}"
    );
}
