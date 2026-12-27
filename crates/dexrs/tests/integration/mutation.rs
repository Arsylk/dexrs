//! Robustness of the commands: single-bit flips and truncations of every
//! small fixture, and of an archive built from two of them, go through
//! `info` (with the archive listing) and `dump` in-process. Neither panics,
//! every run ends in a summary or an error, and everything it writes, the
//! message of its error included, is UTF-8 and safe to print: no control
//! character other than the line feed, no bidirectional control, no
//! zero-width character and no line separator reaches the output.

// Tests assert on inputs they built themselves; unwrap, indexing and panic are the intended
// failure mode here, and the counts are printed on purpose so `--nocapture` shows them.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    clippy::print_stdout
)]

use super::common;

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use common::Scratch;
use dexrs::commands::{DumpOptions, InfoOptions, dump, info};
use dexrs_testkit::{Mutation, fixtures, fixtures_dir, mutation_plan};

const BIT_FLIPS: usize = 60;
const TRUNCATIONS: usize = 10;
/// Fixtures up to this size are mutated. The larger external ones go
/// through the sweeps of the format and container crates; here they would
/// only make the dumps slow.
const MAX_LEN: usize = 80 * 1024;

/// Runs both commands on the file at `path`. Panics, through
/// [`common::safe_text`], when what they write is not safe to print.
fn exercise(path: &std::path::Path) {
    let options = InfoOptions {
        list_entries: true,
        ..InfoOptions::new(path)
    };
    let mut out = Vec::new();
    let result = info(&options, &mut out);
    common::safe_text("info", &out);
    let message = match result {
        Ok(summary) => summary.first_error().map(|e| e.to_string()),
        Err(e) => Some(e.to_string()),
    };
    common::safe_text("info error", message.unwrap_or_default().as_bytes());
    let mut out = Vec::new();
    let result = dump(&DumpOptions::new(path), &mut out);
    common::safe_text("dump", &out);
    let message = match result {
        Ok(summary) => summary.first_error().map(|e| e.to_string()),
        Err(e) => Some(e.to_string()),
    };
    common::safe_text("dump error", message.unwrap_or_default().as_bytes());
}

/// One input and its mutation plan.
struct Job {
    name: String,
    bytes: Vec<u8>,
    plan: Vec<Mutation>,
}

/// The text of a panic.
fn panic_message(payload: &(dyn std::any::Any + Send)) -> String {
    payload
        .downcast_ref::<String>()
        .cloned()
        .or_else(|| payload.downcast_ref::<&str>().map(|s| (*s).to_owned()))
        .unwrap_or_default()
}

#[test]
fn mutated_inputs_never_panic_and_print_only_safe_text() {
    let mut jobs: Vec<Job> = fixtures()
        .into_iter()
        .map(|f| (f.name.clone(), f.bytes()))
        .filter(|(_, bytes)| bytes.len() <= MAX_LEN)
        .map(|(name, bytes)| Job {
            plan: mutation_plan(bytes.len(), BIT_FLIPS, TRUNCATIONS),
            name,
            bytes,
        })
        .collect();
    assert!(jobs.len() >= 60, "only {} fixtures to mutate", jobs.len());
    // An archive, so that flips reach the archive's names and records too.
    let read = |name: &str| std::fs::read(fixtures_dir().join(name)).unwrap();
    let apk = common::stored_zip(&[
        (b"AndroidManifest.xml", b"\x03\x00\x08\x00manifest"),
        (b"classes.dex", &read("java-arith.dex")),
        (b"classes2.dex", &read("java-strings.dex")),
        (b"res/raw/data.bin", &[0u8; 64]),
    ]);
    jobs.push(Job {
        name: "two-dex.apk".into(),
        plan: mutation_plan(apk.len(), BIT_FLIPS * 4, TRUNCATIONS * 4),
        bytes: apk,
    });
    let cases: Vec<(usize, usize)> = jobs
        .iter()
        .enumerate()
        .flat_map(|(j, job)| (0..job.plan.len()).map(move |m| (j, m)))
        .collect();
    let next = AtomicUsize::new(0);
    let failures = Mutex::new(Vec::new());
    let workers = std::thread::available_parallelism().map_or(4, std::num::NonZero::get);
    std::thread::scope(|s| {
        for worker in 0..workers {
            let (next, failures, jobs, cases) = (&next, &failures, &jobs, &cases);
            s.spawn(move || {
                let scratch = Scratch::new(&format!("mutant-{worker}"), &[]);
                loop {
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    let Some(&(j, m)) = cases.get(i) else { break };
                    let job = &jobs[j];
                    let mutation = &job.plan[m];
                    scratch.write(&mutation.apply(&job.bytes));
                    if let Err(payload) = catch_unwind(AssertUnwindSafe(|| exercise(&scratch.0))) {
                        failures.lock().unwrap().push(format!(
                            "{}: {mutation}: {}",
                            job.name,
                            panic_message(payload.as_ref())
                        ));
                    }
                }
            });
        }
    });
    println!("{} mutations of {} inputs", cases.len(), jobs.len());
    let failures = failures.into_inner().unwrap();
    assert!(
        failures.is_empty(),
        "{} of {} mutations failed:\n{}",
        failures.len(),
        cases.len(),
        failures.join("\n")
    );
}
