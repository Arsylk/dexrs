//! Plugin run P5's whole-program facts on real applications and the obfuscated samples
//! (`docs/DEOBF.md` §4.8, §10.6): an env-gated measurement (`apk_` tests run by
//! `scripts/check.sh --apk` with `DEXRS_APKS`, and `DEXRS_DEOBF_SAMPLES` naming the samples'
//! directory, which are only read, never run). It prints, per input, the scan and merge times
//! (two threads, as measured on the shared machine), the statics classified junk and
//! parity-proven and those resting on `trust-statics`, the singletons frozen with their
//! readable fields, and the folds that rest on each: the stage run over the methods whose
//! evaluation may reach a classified static or a frozen singleton (the methods that name one,
//! and their callers through `invoke` sites up to the evaluator's call depth), with the facts
//! and with the classification or the singletons removed. It asserts the facts' invariants:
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

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::time::Instant;

use dexrs_deobf::{DeobfOptions, EvalFacts, MAX_DEPTH, StaticKind, clean_method, merge_scans};
use dexrs_ir::Fuel;
use dexrs_model::{MethodId, Program};
use dexrs_plugin::{StageCx, StageOutcome};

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

/// The methods whose evaluation may reach one of `fields`: those that name one, and their
/// callers up to [`MAX_DEPTH`] invoke sites away.
fn reaching(p: &Program<'_>, fields: &BTreeSet<dexrs_model::FieldId>) -> BTreeSet<MethodId> {
    let mut out: BTreeSet<MethodId> = BTreeSet::new();
    let mut frontier: BTreeSet<MethodId> = BTreeSet::new();
    for &f in fields {
        for site in p.xrefs_to_field(f) {
            frontier.insert(site.method);
        }
    }
    for _ in 0..MAX_DEPTH {
        let new: Vec<MethodId> = frontier
            .iter()
            .copied()
            .filter(|m| out.insert(*m))
            .collect();
        frontier.clear();
        for m in new {
            for site in p.xrefs_to_method(m) {
                if !out.contains(&site.method) {
                    frontier.insert(site.method);
                }
            }
        }
        if frontier.is_empty() {
            break;
        }
    }
    out
}

/// The folds the stage makes over `methods` with `facts`, on two threads.
fn folds(p: &Program<'_>, facts: &EvalFacts, methods: &[MethodId]) -> u64 {
    let opts = DeobfOptions::from_plugin(&options(&[]));
    let l = |m: MethodId, fuel: &mut Fuel| lift(p, m, fuel);
    let chunk = methods.len().div_ceil(2).max(1);
    std::thread::scope(|sc| {
        let hs: Vec<_> = methods
            .chunks(chunk)
            .map(|ch| {
                let (opts, l) = (&opts, &l);
                sc.spawn(move || {
                    let mut n = 0u64;
                    for &m in ch {
                        let Some(ir) = l(m, &mut Fuel::new(50_000_000)) else {
                            continue;
                        };
                        let mut fuel = Fuel::new(50_000_000);
                        if let StageOutcome::Cleaned { record, .. } =
                            clean_method(p, facts, &ir, opts, l, &mut fuel)
                        {
                            n += record.folds.len() as u64;
                        }
                    }
                    n
                })
            })
            .collect();
        hs.into_iter()
            .map(|h| h.join().expect("stage thread"))
            .sum()
    })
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
            // The folds resting on each.
            let kinds: BTreeSet<_> = f.static_kinds().map(|(x, _)| x).collect();
            let singles: BTreeSet<_> = f.singletons().map(|(x, _, _)| x).collect();
            let (kind_folds, single_folds, kind_methods, single_methods) = {
                let km: Vec<MethodId> = reaching(p, &kinds).into_iter().collect();
                let sm: Vec<MethodId> = reaching(p, &singles).into_iter().collect();
                let mut no_kinds = f.clone();
                no_kinds.remove_static_kinds();
                let mut no_singles = f.clone();
                no_singles.remove_singletons();
                let kf = folds(p, &f, &km).saturating_sub(folds(p, &no_kinds, &km));
                let sf = folds(p, &f, &sm).saturating_sub(folds(p, &no_singles, &sm));
                (kf, sf, km.len(), sm.len())
            };
            eprintln!(
                "{}: scan {scan:?} (2 threads), merge {merge:?} (fuel {}); {junk} junk, \
                 {parity} parity-proven ({rests} resting on trust-statics); {} singletons \
                 frozen ({frozen_fields} readable fields); folds resting on the kinds \
                 {kind_folds} (over {kind_methods} methods), on the singletons {single_folds} \
                 (over {single_methods} methods); exhausted {}",
                path.display(),
                PLAN_FUEL - fuel.remaining(),
                f.singletons().len(),
                f.exhausted()
            );
        });
    }
}
