//! De-indirection and class initialisation (`docs/DEOBF.md` §8.2 (3), decision D2 of plugin
//! run P4c): ART's `Method.invoke` initialises the target's declaring class before it checks
//! the receiver, a direct call on a `null` receiver initialises nothing, and a direct call of
//! an interface method never initialises the interface. So an instance target is made direct
//! only when the receiver is proven non-null and the declaring class is a class, or when the
//! declaring class's initialisation is guaranteed at the call under §7.1 (c).
//!
//! The cases are the trust set's package `ri` (`fixtures/src/deobf/trust/ri`), whose
//! execution `tests/oracle.rs` checks in every variant and locale: `Target` and `Iface` have
//! static initialisers that add to `Use.log`, which the oracle observes after each call. On
//! the JVM, `Method.invoke` of an interface method initialises the interface, so a
//! de-indirected `viaInterface` shows a difference there; the JVM checks a `null` receiver
//! before it initialises the class, unlike ART, so `maybeNull` behaves alike in both forms on
//! the JVM and only this test pins its decision.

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

use dexrs_deobf::{DeobfOptions, EvalFacts, clean_method};
use dexrs_ir::{Fuel, InvokeTarget, MethodIr, Op};
use dexrs_model::{InvokeKind, Program};
use dexrs_plugin::{FoldKind, MethodDeobf, StageOutcome};
use harness::{facts, fixture, lift, method, with_program};

/// The three variants of the trust set.
const VARIANTS: [&str; 3] = [
    "deobf-trust.dex",
    "deobf-trust.release.dex",
    "deobf-trust.r8.dex",
];

/// Cleans `ri.Use.name desc` at `min-sdk` 21 over the facts `f`.
fn clean(p: &Program<'_>, f: &EvalFacts, name: &str, desc: &str) -> StageOutcome {
    let m = method(p, "Lri/Use;", name, desc);
    let ir = lift(p, m, &mut Fuel::new(5_000_000)).expect("lift");
    let opts = DeobfOptions {
        min_sdk: 21,
        ..DeobfOptions::default()
    };
    let l = |m, fuel: &mut Fuel| lift(p, m, fuel);
    clean_method(p, f, &ir, &opts, &l, &mut Fuel::new(50_000_000))
}

/// The record of any outcome.
fn record(out: &StageOutcome) -> &MethodDeobf {
    match out {
        StageOutcome::Cleaned { record, .. }
        | StageOutcome::Unchanged { record }
        | StageOutcome::Refused { record, .. } => record,
        StageOutcome::Fatal(f) => panic!("helper failure without a helper: {f}"),
    }
}

/// The calls of the IR, as `class.name` with the invoke kind.
fn calls(p: &Program<'_>, ir: &MethodIr) -> Vec<(String, InvokeKind)> {
    let s = p.symbols();
    ir.blocks
        .iter()
        .flat_map(|b| &b.insts)
        .filter_map(|&i| match ir.inst(i)?.op {
            Op::Invoke {
                kind,
                target: InvokeTarget::Method(m),
                ..
            } => {
                let sym = s.get_method(m)?;
                Some((
                    format!(
                        "{}.{}",
                        s.type_desc(sym.class),
                        s.get_string(sym.name).unwrap_or("")
                    ),
                    kind,
                ))
            }
            _ => None,
        })
        .collect()
}

/// Whether the IR still calls `Method.invoke`.
fn reflective(p: &Program<'_>, ir: &MethodIr) -> bool {
    calls(p, ir)
        .iter()
        .any(|(c, _)| c == "Ljava/lang/reflect/Method;.invoke")
}

/// Asserts the reflective call of `out` stayed, counting `deindirect-receiver`.
fn stays(p: &Program<'_>, out: &StageOutcome, what: &str) {
    if let StageOutcome::Cleaned { ir, .. } = out {
        assert!(
            reflective(p, ir),
            "{what}: made direct\n{}",
            dexrs_ir::print(ir, p.symbols())
        );
    }
    assert!(
        record(out).refusals.contains_key("deindirect-receiver"),
        "{what}: {:?}",
        record(out).refusals
    );
}

/// Asserts the reflective call of `out` became a direct call of `target` with `kind`.
fn direct(p: &Program<'_>, out: &StageOutcome, target: &str, kind: InvokeKind, what: &str) {
    let StageOutcome::Cleaned { ir, record } = out else {
        panic!("{what}: not cleaned: {:?}", record_of(out));
    };
    assert!(
        !reflective(p, ir),
        "{what}: still reflective\n{}",
        dexrs_ir::print(ir, p.symbols())
    );
    assert!(
        calls(p, ir).iter().any(|(c, k)| c == target && *k == kind),
        "{what}: {:?}",
        calls(p, ir)
    );
    assert!(
        record
            .folds
            .iter()
            .any(|f| f.kind == FoldKind::DeIndirection),
        "{what}: {record:?}"
    );
    assert!(
        !record.refusals.contains_key("deindirect-receiver"),
        "{what}: {:?}",
        record.refusals
    );
}

fn record_of(out: &StageOutcome) -> String {
    format!("{:?}", record(out).refusals)
}

#[test]
fn a_receiver_that_may_be_null_needs_the_class_initialised_at_the_call() {
    for v in VARIANTS {
        let path = fixture(v);
        if !path.is_file() {
            eprintln!("skipped: no {}", path.display());
            return;
        }
        with_program(&path, |p| {
            let f = facts(p);
            // Target's initialisation adds to Use.log, and nothing initialises Target before
            // the call: Method.invoke would initialise it before it throws for a `null` t.
            let out = clean(p, &f, "maybeNull", "(Lri/Target;)I");
            stays(p, &out, &format!("{v} maybeNull"));
            // A dominating read of Target.K initialises it: then a `null` receiver throws
            // NullPointerException, unwrapped, in both forms.
            let out = clean(p, &f, "afterRead", "(Lri/Target;)I");
            direct(
                p,
                &out,
                "Lri/Target;.value",
                InvokeKind::Virtual,
                &format!("{v} afterRead"),
            );
            // A receiver proven non-null is an instance of a subclass of the class: its
            // initialisation initialised the class.
            let out = clean(p, &f, "fresh", "()I");
            direct(
                p,
                &out,
                "Lri/Target;.value",
                InvokeKind::Virtual,
                &format!("{v} fresh"),
            );
        });
    }
}

#[test]
fn an_interface_target_needs_the_interface_initialised_at_the_call() {
    for v in VARIANTS {
        let path = fixture(v);
        if !path.is_file() {
            eprintln!("skipped: no {}", path.display());
            return;
        }
        with_program(&path, |p| {
            let f = facts(p);
            // A non-null receiver does not help: its class's initialisation does not
            // initialise an interface without default methods, and a direct call does not
            // either, while Method.invoke does.
            let out = clean(p, &f, "viaInterface", "()I");
            stays(p, &out, &format!("{v} viaInterface"));
            // A dominating read of Iface.Y initialises the interface.
            let out = clean(p, &f, "viaInterfaceAfterRead", "()I");
            direct(
                p,
                &out,
                "Lri/Iface;.get",
                InvokeKind::Interface,
                &format!("{v} viaInterfaceAfterRead"),
            );
        });
    }
}
