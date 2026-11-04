//! Robustness: every fixture, external and built, goes through
//! `container_sections`, `Dex::open_at`, `verify` and a walk of every
//! metadata item after 1000 single-bit flips, 100 truncations, and flips
//! aimed inside each metadata section its map lists (encoded values, debug
//! opcodes, directories, sets, class data and code), without a panic. Every
//! outcome is `Ok` or `Err`.
//!
//! Each mutation runs on its own thread, named after the mutation, with a
//! fixed stack well below the 2 MiB of a default thread and a time budget:
//! a stack overflow aborts with the thread's name, so it names its input,
//! and a mutation that runs past the budget ends the run with its name
//! instead of stalling it.

// Tests assert on fixtures they read themselves; unwrap and panic are the intended failure
// mode here, the counts are printed on purpose so `--nocapture` shows them, and a hung
// mutation is reported on stderr before the run exits.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::print_stdout,
    clippy::print_stderr
)]

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{RecvTimeoutError, channel};
use std::time::{Duration, Instant};

use dexrs_format::{CallSiteIdx, ClassDefIdx, Dex, MapItemType, Offset, container_sections};
use dexrs_testkit::{
    Mutation, XorShift64, dex_fixtures, external_fixtures, mutation_plan, mutations,
};

mod common;

const BIT_FLIPS: usize = 1000;
const TRUNCATIONS: usize = 100;
/// Flips aimed at each metadata section of a fixture.
const SECTION_FLIPS: usize = 40;
/// The stack each mutation runs on: a quarter of a default thread's, so a
/// walk whose stack grows with its input shows up here first.
const STACK: usize = 512 << 10;
/// How long one mutation may run before the run is declared hung. A debug
/// build takes well under a second for the largest fixture.
const BUDGET: Duration = Duration::from_secs(60);

/// Flips aimed inside every metadata section the maps of `bytes` list,
/// [`SECTION_FLIPS`] per section, seeded from the section.
fn section_flips(bytes: &[u8]) -> Vec<Mutation> {
    let Ok(sections) = container_sections(bytes) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for range in sections {
        let Ok(dex) = Dex::open_at(bytes, range.start) else {
            continue;
        };
        let Ok(map) = dex.map_list() else {
            continue;
        };
        let items: Vec<_> = map.iter().collect();
        for (i, item) in items.iter().enumerate() {
            if !matches!(
                item.kind,
                MapItemType::TypeList
                    | MapItemType::AnnotationSetRefList
                    | MapItemType::AnnotationSetItem
                    | MapItemType::ClassDataItem
                    | MapItemType::CodeItem
                    | MapItemType::DebugInfoItem
                    | MapItemType::AnnotationItem
                    | MapItemType::EncodedArrayItem
                    | MapItemType::AnnotationsDirectoryItem
                    | MapItemType::HiddenapiClassDataItem
            ) {
                continue;
            }
            let start = item.offset.as_usize();
            let end = items
                .get(i + 1)
                .map_or(bytes.len(), |next| next.offset.as_usize())
                .min(bytes.len());
            if end <= start {
                continue;
            }
            let mut rng = XorShift64::new(((start as u64) << 16) | u64::from(item.kind.code()));
            for _ in 0..SECTION_FLIPS {
                out.push(Mutation::BitFlip {
                    byte: start + rng.below(end - start),
                    bit: (rng.next_u32() % 8) as u8,
                });
            }
        }
    }
    out
}

/// Exercises every entry point on one input. Returns whether it opened.
fn exercise(bytes: &[u8]) -> bool {
    let mut opened = false;
    let mut probe = |dex: Dex<'_>| {
        opened = true;
        let _ = dex.verify();
        // Every metadata item through the public entry points, errors ignored.
        let _ = common::walk_metadata(&dex);
        // Lookups past the end and the sentinel must be errors, not panics.
        let _ = dex.string(dexrs_format::StringIdx::NONE);
        let _ = dex.type_descriptor(dexrs_format::TypeIdx(u32::MAX - 1));
        let _ = dex.code(Offset(u32::MAX));
        let _ = dex.class_data_at(Offset(u32::MAX - 3));
        let _ = dex.debug_info(Offset(u32::MAX - 1));
        let _ = dex.annotations_directory_at(Offset(u32::MAX - 15));
        let _ = dex.annotation_set(Offset(u32::MAX - 3));
        let _ = dex.annotation(Offset(u32::MAX - 2));
        let _ = dex.encoded_array(Offset(u32::MAX));
        let _ = dex.call_site(CallSiteIdx(u32::MAX - 1));
        let _ = dex.call_site_at(Offset(u32::MAX - 4));
        let _ = dex.hiddenapi_flags(ClassDefIdx(u32::MAX - 1));
        let _ = dex.hiddenapi_flags(ClassDefIdx::NONE);
    };
    match container_sections(bytes) {
        Ok(sections) => {
            for range in sections {
                if let Ok(dex) = Dex::open_at(bytes, range.start) {
                    probe(dex);
                }
            }
        }
        Err(_) => {
            // The walk failed; the plain entry point may still open the first file.
            if let Ok(dex) = Dex::open(bytes) {
                probe(dex);
            }
        }
    }
    opened
}

/// One input and its mutation plan.
struct Job<'a> {
    name: &'a str,
    bytes: &'a [u8],
    plan: Vec<Mutation>,
    opened: AtomicUsize,
}

/// Runs `mutated` on a thread of its own named `name`, with [`STACK`] bytes
/// of stack, and waits at most [`BUDGET`] for it. Returns whether the input
/// opened, or `None` when it panicked; a mutation past the budget ends the
/// process with its name, as the stuck thread cannot be stopped.
fn run_one(name: &str, mutated: Vec<u8>) -> Option<bool> {
    let (tx, rx) = channel();
    let child = std::thread::Builder::new()
        .name(name.to_owned())
        .stack_size(STACK)
        .spawn(move || {
            let outcome = catch_unwind(AssertUnwindSafe(|| exercise(&mutated)));
            // The receiver waits until the budget runs out.
            let _ = tx.send(outcome.ok());
        })
        .expect("spawning a mutation thread");
    match rx.recv_timeout(BUDGET) {
        Ok(outcome) => {
            child.join().expect("the mutation thread caught its panic");
            outcome
        }
        Err(RecvTimeoutError::Timeout) => {
            eprintln!("{name}: still running after {BUDGET:?}; the walk does not terminate");
            std::process::exit(101);
        }
        Err(RecvTimeoutError::Disconnected) => None,
    }
}

/// Runs every mutation of every job across all cores, returning the
/// descriptions of the mutations that panicked.
fn run_all(jobs: &[Job<'_>]) -> Vec<String> {
    let cases: Vec<(usize, usize)> = jobs
        .iter()
        .enumerate()
        .flat_map(|(j, job)| (0..job.plan.len()).map(move |m| (j, m)))
        .collect();
    let next = AtomicUsize::new(0);
    let failures = Mutex::new(Vec::new());
    let slowest = Mutex::new((Duration::ZERO, String::new()));
    let workers = std::thread::available_parallelism().map_or(4, std::num::NonZero::get);
    std::thread::scope(|s| {
        for _ in 0..workers {
            s.spawn(|| {
                loop {
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    let Some(&(j, m)) = cases.get(i) else { break };
                    let job = &jobs[j];
                    let mutation = &job.plan[m];
                    let name = format!("{}: {mutation}", job.name);
                    let started = Instant::now();
                    match run_one(&name, mutation.apply(job.bytes)) {
                        Some(true) => {
                            job.opened.fetch_add(1, Ordering::Relaxed);
                        }
                        Some(false) => {}
                        None => failures.lock().unwrap().push(name.clone()),
                    }
                    let took = started.elapsed();
                    let mut slow = slowest.lock().unwrap();
                    if took > slow.0 {
                        *slow = (took, name);
                    }
                }
            });
        }
    });
    for job in jobs {
        println!(
            "{}: {} mutations, {} still opened",
            job.name,
            job.plan.len(),
            job.opened.load(Ordering::Relaxed)
        );
    }
    let (took, name) = slowest.into_inner().unwrap();
    println!("slowest mutation: {name} ({took:?})");
    failures.into_inner().unwrap()
}

#[test]
fn bit_flips_and_truncations_never_panic() {
    let external = external_fixtures();
    assert!(!external.is_empty(), "no external fixtures");
    let built = dex_fixtures();
    assert!(!built.is_empty(), "no built fixtures");
    let inputs: Vec<(String, Vec<u8>)> = external
        .iter()
        .chain(&built)
        .map(|f| (f.name.clone(), f.bytes()))
        .collect();
    let mut aimed = 0;
    let jobs: Vec<Job<'_>> = inputs
        .iter()
        .map(|(name, bytes)| {
            let mut plan = mutation_plan(bytes.len(), BIT_FLIPS, TRUNCATIONS);
            assert_eq!(plan.len(), BIT_FLIPS + TRUNCATIONS, "{name}");
            let flips = section_flips(bytes);
            aimed += flips.len();
            plan.extend(flips);
            Job {
                name,
                bytes,
                plan,
                opened: AtomicUsize::new(0),
            }
        })
        .collect();
    assert!(
        aimed >= inputs.len() * SECTION_FLIPS,
        "only {aimed} aimed flips"
    );
    let failures = run_all(&jobs);
    assert!(
        failures.is_empty(),
        "panics on mutated input:\n{}",
        failures.join("\n")
    );
}

#[test]
fn the_vec_based_generator_matches_the_plan() {
    let f = external_fixtures()
        .into_iter()
        .find(|f| f.name == "tiny")
        .expect("tiny fixture");
    let bytes = f.bytes();
    let all = mutations(&bytes, 20, 5);
    let plan = mutation_plan(bytes.len(), 20, 5);
    assert_eq!(all.len(), 25);
    for (m, expect) in plan.iter().zip(&all) {
        assert_eq!(&m.apply(&bytes), expect);
    }
    let jobs = [Job {
        name: &f.name,
        bytes: &bytes,
        plan,
        opened: AtomicUsize::new(0),
    }];
    let failures = run_all(&jobs);
    assert!(failures.is_empty(), "{failures:?}");
}

#[test]
fn systematic_truncation_of_the_small_fixture_never_panics() {
    let f = external_fixtures()
        .into_iter()
        .find(|f| f.name == "tiny")
        .expect("tiny fixture");
    let bytes = f.bytes();
    // Every truncation length, and every single-bit flip of the header.
    let truncations: Vec<Mutation> = (0..bytes.len())
        .map(|len| Mutation::Truncate { len })
        .collect();
    let header_flips: Vec<Mutation> = (0..0x70 * 8)
        .map(|i| Mutation::BitFlip {
            byte: i / 8,
            bit: (i % 8) as u8,
        })
        .collect();
    let jobs = [
        Job {
            name: "tiny truncations",
            bytes: &bytes,
            plan: truncations,
            opened: AtomicUsize::new(0),
        },
        Job {
            name: "tiny header flips",
            bytes: &bytes,
            plan: header_flips,
            opened: AtomicUsize::new(0),
        },
    ];
    let failures = run_all(&jobs);
    assert!(failures.is_empty(), "{failures:?}");
    assert!(
        jobs[0].opened.load(Ordering::Relaxed) == 0,
        "no truncation of tiny.dex opens"
    );
}
