//! `docs/DEOBF.md` §1.5's memo claim for a call that Rust tries first and then sends to the
//! JVM helper (gap (e) of plugin run P4c): `Integer.parseInt` of a string with a non-ASCII
//! digit is charged once for the Rust attempt (§3.3: one unit plus one per code unit), which
//! refuses for the helper, and once for the helper's request. The charge is deterministic (a
//! function of the call alone), a memo hit charges what the miss charged, and an evaluator
//! without the memo charges the same: removing the memo changes no fuel count. What §3.3's
//! "each call charges" undercounts is the Rust attempt, which these calls pay as well.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    clippy::print_stderr,
    missing_docs
)]

#[path = "data/facts/harness.rs"]
mod harness;

use std::sync::atomic::{AtomicUsize, Ordering};

use dexrs_deobf::{CallArg, DeobfOptions, EvalCx, EvalFacts, Evaluator, Returned, RootCall};
use dexrs_ir::Fuel;
use dexrs_model::{InvokeKind, MethodId, Program};
use dexrs_plugin::{JdkFailure, JdkIdentity, JdkOracle, JdkReply, JdkRequest, WireValue};
use harness::{lift, method, with_sources};

/// A helper that answers `Integer.parseInt` with 12, counting its requests.
struct Fake {
    identity: JdkIdentity,
    calls: AtomicUsize,
}

impl JdkOracle for Fake {
    fn identity(&self) -> &JdkIdentity {
        &self.identity
    }

    fn call(&self, req: &JdkRequest) -> Result<JdkReply, JdkFailure> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        Ok(
            if &*req.member.class == "Ljava/lang/Integer;" && &*req.member.name == "parseInt" {
                JdkReply::Value(WireValue::Int(12))
            } else {
                JdkReply::Refused {
                    reason: "fake".into(),
                }
            },
        )
    }
}

const SOURCE: &str = ".class public Lfm/P;\n.super Ljava/lang/Object;\n\n.method public static parse(Ljava/lang/String;)I\n    .registers 1\n    invoke-static {p0}, Ljava/lang/Integer;->parseInt(Ljava/lang/String;)I\n    move-result p0\n    return p0\n.end method\n";

/// Evaluates `fm.P.parse(text)` in `ev`, returning the value and the fuel charged.
fn parse(ev: &mut Evaluator<'_, '_>, m: MethodId, text: &str) -> (WireValue, u64) {
    let mut fuel = Fuel::new(10_000_000);
    let out = ev.call(
        &RootCall {
            site: m,
            kind: InvokeKind::Static,
            method: m,
            args: vec![CallArg::new(WireValue::string(text))],
        },
        &mut fuel,
    );
    let Ok(Returned::Value { value, .. }) = out.result else {
        panic!("{text}: {:?}", out.result);
    };
    assert_eq!(out.fuel, 10_000_000 - fuel.remaining(), "{text}");
    (value, out.fuel)
}

fn with_evaluator<R>(
    p: &Program<'_>,
    jdk: &dyn JdkOracle,
    f: impl FnOnce(&mut Evaluator<'_, '_>) -> R,
) -> R {
    let facts = EvalFacts::new();
    let opts = DeobfOptions {
        min_sdk: 21,
        ..DeobfOptions::default()
    };
    let l = |m, fuel: &mut Fuel| lift(p, m, fuel);
    let cx = EvalCx {
        program: p,
        facts: &facts,
        opts: &opts,
        lift: &l,
    };
    let mut ev = Evaluator::new(cx).with_jdk(Some(jdk));
    f(&mut ev)
}

#[test]
fn a_call_rust_hands_to_the_helper_is_charged_alike_with_and_without_the_memo() {
    with_sources(&[("P.smali".to_owned(), SOURCE.to_owned())], 21, |p| {
        let m = method(p, "Lfm/P;", "parse", "(Ljava/lang/String;)I");
        let fake = Fake {
            identity: JdkIdentity {
                vendor: "fake".into(),
                version: "0".into(),
            },
            calls: AtomicUsize::new(0),
        };
        // U+0661 U+0662, Arabic-Indic one and two: Rust parses ASCII only (§3.2).
        let arabic = "\u{661}\u{662}";
        let (hit, memo) = with_evaluator(p, &fake, |ev| {
            let first = parse(ev, m, arabic);
            let again = parse(ev, m, arabic);
            (first, again)
        });
        let (fresh_value, fresh) = with_evaluator(p, &fake, |ev| parse(ev, m, arabic));
        assert_eq!(hit.0, WireValue::Int(12));
        assert_eq!(fresh_value, WireValue::Int(12));
        // The memo's hit charges the miss's fuel; an evaluator without it charges the same.
        assert_eq!(hit.1, memo.1);
        assert_eq!(hit.1, fresh);
        // Two evaluations asked the helper; the memo's hit did not.
        assert_eq!(fake.calls.load(Ordering::SeqCst), 2);
        // An ASCII string of the same length is Rust's alone, and costs less: the call that
        // went to the helper also paid for the Rust attempt.
        let (ascii_value, ascii) = with_evaluator(p, &fake, |ev| parse(ev, m, "12"));
        assert_eq!(ascii_value, WireValue::Int(12));
        assert_eq!(fake.calls.load(Ordering::SeqCst), 2);
        eprintln!("parseInt fuel: ASCII in Rust {ascii}, non-ASCII through the helper {fresh}");
        assert!(fresh > ascii, "{fresh} <= {ascii}");
    });
}
