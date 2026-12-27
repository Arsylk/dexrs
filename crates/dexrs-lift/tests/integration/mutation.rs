//! Robustness (`docs/TESTING.md` §4): mutated code items never make the lifter panic,
//! and whatever it lifts from them still verifies.
//!
//! The lifter's input is a code item, so the code items are mutated rather than whole
//! files, as `dexrs-insn` does: a flip anywhere else in a file either leaves every code
//! item alone or makes the program fail to load. Each code item is copied into a buffer
//! of its own (its offsets are relative to its start, so it reads the same there) and
//! parsed back with `Code::parse`; debug info, call sites and the symbol tables still
//! come from the unmutated program. Per fixture, 1,000 single-bit flips and 100
//! truncations come from `mutation_plan` over the code items of up to 1,024 units, laid
//! end to end; a truncation becomes a smaller `insns_size` (the item cut short within
//! its own header, which is what reaches the decoder). The few larger items (the
//! `Large` methods of the external set, most of the corpus's code units) are left out
//! of those plans for time and get four flips and one truncation each instead.
//!
//! Every mutated item is lifted under `catch_unwind`. A panic fails the test, and so
//! does a lifted method that fails `dexrs_ir::verify` or `verify_with` and an error that
//! reports a lifter bug (`Error::is_bug`).

#![allow(
    clippy::unwrap_used,
    clippy::panic,
    clippy::print_stdout,
    clippy::indexing_slicing,
    reason = "tests fail by panicking on the inputs they chose and print what they measured"
)]

use super::common;

use std::panic::{AssertUnwindSafe, catch_unwind};

use dexrs_format::{Code, Offset};
use dexrs_model::{ClassDef, MethodDef, Program};
use dexrs_testkit::{Mutation, mutation_plan};

/// One code item of a fixture: who owns it and where it lies in the file.
struct Item<'p> {
    class: &'p ClassDef,
    method: &'p MethodDef,
    bytes: Vec<u8>,
    units: u32,
}

/// The extent of the code item at `off`: header, instructions, tries and handlers.
fn extent(file: &[u8], off: Offset, code: &Code<'_>) -> Option<Vec<u8>> {
    let start = off.as_usize();
    let mut end = start + 16 + code.insns.len();
    if code.tries_size() > 0 {
        if code.insns_size() % 2 == 1 {
            end += 2;
        }
        end += 8 * usize::from(code.tries_size());
        let list = code.catch_handlers();
        end = end.max(list.offset().as_usize());
        for h in &list {
            let h = h.ok()?;
            end = end.max(h.offset().as_usize() + h.byte_len());
        }
    }
    file.get(start..end).map(<[u8]>::to_vec)
}

/// Lifts the mutated item `bytes` of `item`; returns what went wrong, if anything.
fn try_one(program: &Program<'_>, item: &Item<'_>, bytes: &[u8]) -> Option<String> {
    let Ok(code) = Code::parse(bytes, Offset(0)) else {
        return None;
    };
    let result = catch_unwind(AssertUnwindSafe(|| {
        dexrs_lift::lift(
            program,
            item.class.dex,
            item.class,
            item.method,
            &code,
            &mut dexrs_ir::Fuel::unlimited(),
        )
    }));
    match result {
        Err(_) => Some("panicked".to_owned()),
        Ok(Err(e)) if e.is_bug() => Some(format!("{e}")),
        Ok(Err(_)) => None,
        Ok(Ok(ir)) => {
            if let Err(e) = dexrs_ir::verify(&ir) {
                return Some(format!("lifted but does not verify: {e}"));
            }
            dexrs_ir::verify_with(&ir, program.symbols())
                .err()
                .map(|e| format!("lifted but does not verify with symbols: {e}"))
        }
    }
}

/// Sets the `insns_size` of the code item `bytes` to `units`.
fn with_units(bytes: &[u8], units: u32) -> Vec<u8> {
    let mut out = bytes.to_vec();
    out[12..16].copy_from_slice(&units.to_le_bytes());
    out
}

/// Mutates the code items of one fixture; returns the failures.
fn fixture(fixture: &dexrs_testkit::Fixture) -> (usize, Vec<String>) {
    let artifact = common::open(&fixture.path);
    let entries = common::entries(&artifact);
    let program = common::program(&entries);
    let mut small = Vec::new();
    let mut large = Vec::new();
    for class in program.definitions() {
        let dex = program.dex(class.dex);
        for method in &class.methods {
            let Some(off) = method.code else { continue };
            let Ok(code) = dex.code(off) else { continue };
            let Some(bytes) = extent(dex.bytes(), off, &code) else {
                continue;
            };
            let item = Item {
                class,
                method,
                bytes,
                units: code.insns_size(),
            };
            if item.units <= 1024 {
                small.push(item);
            } else {
                large.push(item);
            }
        }
    }
    let mut failures = Vec::new();
    let mut runs = 0usize;
    let mut run = |item: &Item<'_>, mutation: &str, bytes: Vec<u8>, failures: &mut Vec<String>| {
        runs += 1;
        if let Some(what) = try_one(&program, item, &bytes) {
            failures.push(format!(
                "{} {}: {mutation}: {what}",
                fixture.name,
                common::name(&program, item.method)
            ));
        }
    };
    // The fixture-wide plan over the small items, end to end.
    let mut starts = Vec::with_capacity(small.len());
    let mut total = 0usize;
    for item in &small {
        starts.push(total);
        total += item.bytes.len();
    }
    for m in mutation_plan(total, 1000, 100) {
        let pos = match m {
            Mutation::BitFlip { byte, .. } => byte,
            Mutation::Truncate { len } => len,
        };
        let k = starts.partition_point(|&s| s <= pos) - 1;
        let item = &small[k];
        let local = pos - starts[k];
        let (label, bytes) = match m {
            Mutation::BitFlip { bit, .. } => (
                format!("flip bit {bit} of byte {local:#x}"),
                Mutation::BitFlip { byte: local, bit }.apply(&item.bytes),
            ),
            Mutation::Truncate { .. } => {
                let units = (local.saturating_sub(16) / 2) as u32;
                (
                    format!("insns_size {units}"),
                    with_units(&item.bytes, units.min(item.units)),
                )
            }
        };
        run(item, &label, bytes, &mut failures);
    }
    // A few mutations of each large item of its own.
    for item in &large {
        for m in mutation_plan(item.bytes.len(), 4, 1) {
            let (label, bytes) = match m {
                Mutation::BitFlip { byte, bit } => (
                    format!("flip bit {bit} of byte {byte:#x}"),
                    Mutation::BitFlip { byte, bit }.apply(&item.bytes),
                ),
                Mutation::Truncate { len } => {
                    let units = (len.saturating_sub(16) / 2) as u32;
                    (
                        format!("insns_size {units}"),
                        with_units(&item.bytes, units),
                    )
                }
            };
            run(item, &label, bytes, &mut failures);
        }
    }
    (runs, failures)
}

#[test]
fn mutated_code_items_never_panic_and_what_lifts_verifies() {
    let fixtures = dexrs_testkit::require_fixtures();
    let results: Vec<(usize, Vec<String>)> = std::thread::scope(|s| {
        let handles: Vec<_> = fixtures
            .iter()
            .map(|f| s.spawn(move || fixture(f)))
            .collect();
        handles.into_iter().map(|h| h.join().unwrap()).collect()
    });
    let runs: usize = results.iter().map(|r| r.0).sum();
    let failures: Vec<String> = results.into_iter().flat_map(|r| r.1).collect();
    println!(
        "{runs} mutated code items lifted over {} fixtures",
        fixtures.len()
    );
    assert!(runs > 70_000, "the plans cover every fixture");
    assert!(
        failures.is_empty(),
        "{} failures, the first:\n{}",
        failures.len(),
        failures
            .iter()
            .take(30)
            .cloned()
            .collect::<Vec<_>>()
            .join("\n")
    );
}
