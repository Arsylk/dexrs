//! Robustness: for every DEX file of every fixture, 1,000 single-bit flips
//! and 100 truncations (docs/TESTING.md §4). Each mutated file that still
//! opens is built into a program together with the fixture's other,
//! unmutated, entries, and then every public entry point of the model runs
//! over it. None may panic; building may fail with an error.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    clippy::print_stdout,
    reason = "tests fail by panicking on the inputs they chose and report what they did"
)]

mod common;

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

use dexrs_format::Dex;
use dexrs_model::{CallSiteIdx, InvokeKind, MethodHandleIdx, Program, Role, Subtype};
use dexrs_testkit::{mutation_plan, require_fixtures};
use rayon::prelude::*;

const KINDS: [InvokeKind; 7] = [
    InvokeKind::Virtual,
    InvokeKind::Super,
    InvokeKind::Direct,
    InvokeKind::Static,
    InvokeKind::Interface,
    InvokeKind::Polymorphic,
    InvokeKind::Custom,
];

/// Every `step`-th of `n` ids, at most `limit` of them.
fn sample(n: usize, limit: usize) -> impl Iterator<Item = u32> {
    let step = n.div_ceil(limit).max(1);
    (0..n).step_by(step).map(|i| i as u32)
}

/// Runs every query of the model over `p`; returns a checksum so that
/// nothing is optimized away.
fn exercise(p: &Program<'_>) -> u64 {
    let s = p.symbols();
    let mut sum = 0u64;
    let object = p.object_type();
    let types: Vec<_> = sample(s.type_count(), 60)
        .map(dexrs_model::TypeId)
        .collect();
    for (i, &t) in types.iter().enumerate() {
        sum += p.superclass_chain(t).count() as u64;
        sum += p.subclasses(t).len() as u64 + p.implementers(t).len() as u64;
        let other = types[(i * 7 + 3) % types.len()];
        sum += u64::from(p.is_subtype(t, other) == Subtype::Yes);
        sum += u64::from(p.is_subtype(other, t) == Subtype::Unknown);
        sum += u64::from(p.is_subtype(t, object) == Subtype::Yes);
        sum += u64::from(p.lub(t, other).widened) + u64::from(p.join(other, t).0);
        sum += p.xrefs_to_type(t).len() as u64;
        sum += u64::from(p.superclass(t).is_some()) + u64::from(p.class(t).is_some());
        sum += s.java_name(t).len() as u64 + u64::from(s.package_hint(t).is_some());
    }
    for m in sample(s.method_count(), 60).map(dexrs_model::MethodId) {
        for kind in KINDS {
            sum += u64::from(matches!(
                p.resolve_method(m, kind),
                dexrs_model::Resolution::Unresolved
            ));
            sum += u64::from(p.resolve_method_def(m, kind).is_some());
        }
        sum += p.possible_targets(m, InvokeKind::Virtual).len() as u64;
        sum += p.possible_targets(m, InvokeKind::Interface).len() as u64;
        sum += p.overrides_of(m).len() as u64 + p.overridden_by(m).len() as u64;
        sum += p.callees(m).count() as u64;
        sum += p.xrefs_to_method(m).len() as u64;
        sum += u64::from(p.method_def(m).is_some());
        sum += s.method_descriptor(m).len() as u64;
    }
    for f in sample(s.field_count(), 40).map(dexrs_model::FieldId) {
        sum += u64::from(p.resolve_field_def(f).is_some());
        sum += u64::from(matches!(
            p.resolve_field(f),
            dexrs_model::Resolution::External { .. }
        ));
        sum += p.field_reads(f).count() as u64 + p.field_writes(f).count() as u64;
        sum += u64::from(p.field_def(f).is_some());
    }
    for id in sample(s.string_count(), 40).map(dexrs_model::StringId) {
        sum += p.xrefs_to_string(id).len() as u64 + u64::from(s.is_lossy(id));
    }
    for q in sample(s.proto_count(), 20).map(dexrs_model::ProtoId) {
        sum += p.xrefs_to_proto(q).len() as u64 + s.proto_descriptor(q).len() as u64;
    }
    for (dex, d) in p.dexes() {
        for i in 0..d.call_site_ids().len().min(20) {
            sum += p.xrefs_to_call_site(dex, CallSiteIdx(i)).len() as u64;
        }
        for i in 0..d.method_handles().len().min(20) {
            sum += p.xrefs_to_method_handle(dex, MethodHandleIdx(i)).len() as u64;
        }
        sum += u64::from(p.dex_info(dex).is_some()) + u64::from(p.dex_map(dex).is_some());
    }
    for def in p.definitions().take(200) {
        sum += u64::from(p.wins(def)) + p.shadowed(def.id).count() as u64;
        for m in def.methods.iter().take(8) {
            sum += u64::from(p.method_def(m.id).is_some());
        }
    }
    sum += p.strings_matching("a").take(10).count() as u64;
    sum += p.anomalies().len() as u64 + p.heap_bytes() as u64;
    sum += format!("{p:?}").len() as u64;
    sum += p.xref_stats().map_or(0, |x| x.sites);
    sum
}

#[test]
fn mutated_dex_files_never_panic_the_model() {
    let start = Instant::now();
    let failures = Mutex::new(Vec::new());
    let (inputs, opened, built) = (AtomicU64::new(0), AtomicU64::new(0), AtomicU64::new(0));
    let mut files = 0;
    for fixture in require_fixtures() {
        let artifact = common::open(&fixture.path);
        let entries = common::entries(&artifact);
        for (k, entry) in entries.iter().enumerate() {
            files += 1;
            let base = entry.bytes().to_vec();
            let at = entry.header_offset();
            let plan = mutation_plan(base.len(), 1000, 100);
            plan.par_iter().for_each(|mutation| {
                let bytes = mutation.apply(&base);
                inputs.fetch_add(1, Ordering::Relaxed);
                let outcome = catch_unwind(AssertUnwindSafe(|| {
                    let Ok(dex) = Dex::open_at(&bytes, at) else {
                        return;
                    };
                    opened.fetch_add(1, Ordering::Relaxed);
                    let mut p = Program::new();
                    for (i, other) in entries.iter().enumerate() {
                        let result = if i == k {
                            p.add_dex("mutated", dex.clone(), Role::Primary)
                        } else {
                            p.add_dex(&other.to_string(), other.open().unwrap(), Role::Library)
                        };
                        // A file the reader refuses is not added; the rest goes on.
                        let _ = result;
                    }
                    if p.finish().is_err() {
                        return;
                    }
                    p.build_xrefs();
                    built.fetch_add(1, Ordering::Relaxed);
                    std::hint::black_box(exercise(&p));
                }));
                if outcome.is_err() {
                    failures.lock().unwrap().push(format!(
                        "{} entry {k} ({entry}): {mutation:?}",
                        fixture.name
                    ));
                }
            });
        }
    }
    let failures = failures.into_inner().unwrap();
    let (inputs, opened, built) = (inputs.into_inner(), opened.into_inner(), built.into_inner());
    println!(
        "{files} DEX files, {inputs} mutations, {opened} opened, {built} built into programs and \
         queried, in {:.1} s",
        start.elapsed().as_secs_f64()
    );
    assert!(
        failures.is_empty(),
        "{} mutations panicked:\n{}",
        failures.len(),
        failures.join("\n")
    );
    assert!(files >= 78, "{files} DEX files");
    assert!(
        built > inputs / 4,
        "only {built} of {inputs} mutations reached the model"
    );
}
