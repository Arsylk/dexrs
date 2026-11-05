//! Robustness: single-bit flips and truncations of every fixture DEX file
//! go through the printer, every class of every mutant, and never panic;
//! every class ends in text or an error.
//!
//! Files up to 80 KiB get the plan of docs/TESTING.md, 1,000 flips and 100
//! truncations. The larger external files print well over a hundred
//! thousand lines each, so they get a tenth of it: the format and decoder
//! crates sweep them with the full plan, and the printer meets the same
//! code shapes in the small files. The mutants run in parallel.

// Tests assert on inputs they built themselves; the counts are printed on purpose.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    clippy::print_stdout
)]

mod common;

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::time::Instant;

use dexrs_format::Dex;
use dexrs_smali::{Options, Printer};
use dexrs_testkit::{Mutation, mutation_plan};

const SMALL: usize = 80 * 1024;

/// Prints every class of the mutant, returning how many printed and how
/// many failed.
fn exercise(bytes: &[u8], header_offset: usize, options: Options) -> (u64, u64) {
    let Ok(dex) = Dex::open_at(bytes, header_offset) else {
        return (0, 0);
    };
    let mut printer = Printer::new(&dex, options);
    let mut text = String::new();
    let (mut ok, mut failed) = (0, 0);
    for (idx, _) in dex.class_defs().entries() {
        text.clear();
        match printer.write_class(idx, &mut text) {
            Ok(()) => ok += 1,
            Err(_) => failed += 1,
        }
    }
    (ok, failed)
}

fn panic_message(payload: &(dyn std::any::Any + Send)) -> String {
    payload
        .downcast_ref::<String>()
        .cloned()
        .or_else(|| payload.downcast_ref::<&str>().map(|s| (*s).to_owned()))
        .unwrap_or_default()
}

#[test]
fn mutated_files_never_panic() {
    let started = Instant::now();
    let files = common::dex_files();
    let plans: Vec<Vec<Mutation>> = files
        .iter()
        .map(|f| {
            let (flips, truncations) = if f.bytes.len() <= SMALL {
                (1000, 100)
            } else {
                (100, 10)
            };
            mutation_plan(f.bytes.len(), flips, truncations)
        })
        .collect();
    let cases: Vec<(usize, usize)> = plans
        .iter()
        .enumerate()
        .flat_map(|(f, plan)| (0..plan.len()).map(move |m| (f, m)))
        .collect();
    let next = AtomicUsize::new(0);
    let printed = AtomicU64::new(0);
    let refused = AtomicU64::new(0);
    let failures = Mutex::new(Vec::new());
    let workers = std::thread::available_parallelism().map_or(4, std::num::NonZero::get);
    std::thread::scope(|s| {
        for _ in 0..workers {
            s.spawn(|| {
                loop {
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    let Some(&(f, m)) = cases.get(i) else { break };
                    let file = &files[f];
                    let mutation = &plans[f][m];
                    let mutant = mutation.apply(&file.bytes);
                    // Alternate the options, so that both label styles and
                    // the debug-free path meet hostile input.
                    let options = if m % 2 == 0 {
                        Options::default()
                    } else {
                        Options::default()
                            .with_sequential_labels(false)
                            .with_debug_info(false)
                    };
                    match catch_unwind(AssertUnwindSafe(|| {
                        exercise(&mutant, file.header_offset, options)
                    })) {
                        Ok((ok, failed)) => {
                            printed.fetch_add(ok, Ordering::Relaxed);
                            refused.fetch_add(failed, Ordering::Relaxed);
                        }
                        Err(payload) => failures.lock().unwrap().push(format!(
                            "{}: {mutation}: {}",
                            file.ref_name,
                            panic_message(payload.as_ref())
                        )),
                    }
                }
            });
        }
    });
    println!(
        "{} mutants of {} DEX files: {} classes printed, {} refused, in {:.1?}",
        cases.len(),
        files.len(),
        printed.into_inner(),
        refused.into_inner(),
        started.elapsed()
    );
    let failures = failures.into_inner().unwrap();
    assert!(
        failures.is_empty(),
        "{} of {} mutants panicked:\n{}",
        failures.len(),
        cases.len(),
        failures.join("\n")
    );
}
