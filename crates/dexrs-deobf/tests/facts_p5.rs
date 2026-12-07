//! Plugin run P5's whole-program facts on real applications and the obfuscated samples
//! (`docs/DEOBF.md` §4.8, §10.6): an env-gated measurement (`apk_` tests run by
//! `scripts/check.sh --apk` with `DEXRS_APKS`, and `DEXRS_DEOBF_SAMPLES` naming the samples'
//! directory, which are only read, never run). It prints, per input, the scan and merge times
//! (two threads, as measured on the shared machine), the statics classified junk and
//! parity-proven and those resting on `trust-statics`, the singletons frozen with their
//! readable fields. It asserts the facts' invariants:
//! identical at 1 and 2 threads, every classified static a private static, every frozen
//! static a `static final` one.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    clippy::print_stderr,
    missing_docs
)]

use std::path::PathBuf;
use std::time::Instant;

use dexrs_deobf::{StaticKind, merge_scans};
use dexrs_ir::Fuel;
use dexrs_model::MethodId;
use dexrs_plugin::StageCx;

#[path = "data/facts/harness.rs"]
mod harness;
use harness::*;

/// The inputs: `DEXRS_APKS` (`:`-separated) and the samples of `DEXRS_DEOBF_SAMPLES`.
fn inputs() -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = std::env::var("DEXRS_APKS")
        .unwrap_or_default()
        .split(':')
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .collect();
    if let Some(dir) = std::env::var_os("DEXRS_DEOBF_SAMPLES") {
        let dir = PathBuf::from(dir);
        for name in [
            "com.mistral.jon.classes.dex",
            "CrackMe_OLLVM.apk",
            "AliCrackme_1.apk",
            "gemalto.heavy-obfuscate6.dex",
        ] {
            let p = dir.join(name);
            if p.is_file() {
                out.push(p);
            }
        }
    }
    out
}

#[test]
#[ignore = "needs DEXRS_APKS or DEXRS_DEOBF_SAMPLES; run by scripts/check.sh --apk"]
fn apk_facts_p5_numbers() {
    let inputs = inputs();
    assert!(
        !inputs.is_empty(),
        "DEXRS_APKS and DEXRS_DEOBF_SAMPLES name nothing"
    );
    for path in inputs {
        with_program(&path, |p| {
            let opts = options(&[]);
            let lifter = |m: MethodId, fuel: &mut Fuel| lift(p, m, fuel);
            let cx = StageCx {
                opts: &opts,
                jdk: None,
                pipelines: None,
                lift: &lifter,
            };
            let t0 = Instant::now();
            let scanned = scans(p, &cx, 2, PLAN_FUEL);
            let scan = t0.elapsed();
            let t1 = Instant::now();
            let mut fuel = Fuel::new(PLAN_FUEL);
            let f = merge_scans(p, scanned, &cx, &mut fuel);
            let merge = t1.elapsed();
            let one = merge_scans(
                p,
                scans(p, &cx, 1, PLAN_FUEL),
                &cx,
                &mut Fuel::new(PLAN_FUEL),
            );
            assert_eq!(one, f, "{}: facts at 1 and 2 threads", path.display());
            let junk = f
                .static_kinds()
                .filter(|(_, k)| *k == StaticKind::Junk)
                .count();
            let parity = f.static_kinds().len() - junk;
            let rests = f
                .static_kinds()
                .filter(|(x, _)| f.kind_trust(*x).is_some())
                .count();
            for (x, _) in f.static_kinds() {
                let (c, k) = p.resolve_field_def(x).expect("program static");
                let fd = p.get_class_by_id(c).expect("class").fields[k];
                assert!(fd.is_static && fd.access.is_private());
            }
            let mut frozen_fields = 0usize;
            for (x, _, _) in f.singletons() {
                let (c, k) = p.resolve_field_def(x).expect("program static");
                let fd = p.get_class_by_id(c).expect("class").fields[k];
                assert!(fd.is_static && fd.access.is_final());
                frozen_fields += f.frozen_fields(x).count();
            }
            eprintln!(
                "{}: scan {scan:?} (2 threads), merge {merge:?} (fuel {}); {junk} junk, \
                 {parity} parity-proven ({rests} resting on trust-statics); {} singletons \
                 frozen ({frozen_fields} readable fields); exhausted {}",
                path.display(),
                PLAN_FUEL - fuel.remaining(),
                f.singletons().len(),
                f.exhausted()
            );
        });
    }
}
