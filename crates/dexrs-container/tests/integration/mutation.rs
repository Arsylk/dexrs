//! Robustness: mutated archives, containers and DEX files go through
//! `Artifact::from_bytes_with`, `dex_entries`, the archive reader, `open`
//! and `verify`, read by default and strictly, without a panic. Every
//! outcome is `Ok` or `Err`.
//!
//! The mutations reach different depths:
//! - flips and truncations anywhere in a file (the multidex fixture, the
//!   version 041 container, hand-built archives);
//! - flips confined to an archive's own structures (local headers, the
//!   central directory, the zip64 records and the end of central directory
//!   record), so that they hit the fields the reader parses rather than
//!   entry data;
//! - flips and truncations of a DEX payload that is then built into an
//!   archive with a matching CRC-32 and sizes, so that mutated DEX and
//!   container bytes reach `split`, `container_sections` and `Dex::open`
//!   through the archive path (a truncated payload is an entry cut short
//!   with its directory rewritten).
//!
//! One hand-built archive carries an APK Signing Block between its last
//! entry and its central directory, as every v2-signed application does.

// Tests assert on inputs they built or read themselves; unwrap and panic are the intended
// failure mode here, and the counts are printed on purpose so `--nocapture` shows them.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    clippy::print_stdout
)]

use super::common;

use std::ops::Range;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use common::{Entry, ZipBuilder, external, signing_block, tiny_dex};
use dexrs_container::{Artifact, Bytes, ZipArchive, ZipLimits};
use dexrs_testkit::{Mutation, XorShift64, mutation_plan};

/// Exercises every entry point on one input, read by default and strictly.
/// Returns whether any DEX file opened.
fn exercise(bytes: &[u8]) -> bool {
    let mut opened = false;
    for limits in [ZipLimits::DEFAULT, ZipLimits::DEFAULT.with_strict(true)] {
        let Ok(artifact) =
            Artifact::from_bytes_with("mutated", Bytes::from(bytes.to_vec()), limits)
        else {
            continue;
        };
        if let Some(zip) = artifact.zip() {
            for entry in zip.entries() {
                let Ok(entry) = entry else { break };
                let _ = entry.extent();
                let _ = entry.compressed_data();
                let mut budget = u64::MAX;
                let _ = entry.read_checked(&mut budget);
            }
        }
        let Ok(entries) = artifact.dex_entries() else {
            continue;
        };
        for entry in &entries {
            let _ = entry.to_string();
            let _ = (entry.crc_ok(), entry.overlaps(), entry.is_art_loadable());
            if entry.bytes().len() <= 1 << 16 {
                let _ = entry.sha256();
            }
            if let Ok(dex) = entry.open() {
                opened = true;
                // The DEX layer does not depend on how the archive was read; verify once.
                if !limits.strict {
                    let _ = dex.verify();
                }
            }
        }
    }
    opened
}

/// What a job mutates.
enum Source {
    /// The bytes themselves.
    Whole(Vec<u8>),
    /// A DEX payload, which the function then builds into an archive.
    Payload(Vec<u8>, fn(&[u8]) -> Vec<u8>),
}

struct Job {
    name: String,
    source: Source,
    plan: Vec<Mutation>,
    opened: AtomicUsize,
}

impl Job {
    fn input(&self, mutation: Option<&Mutation>) -> Vec<u8> {
        match (&self.source, mutation) {
            (Source::Whole(bytes), Some(m)) => m.apply(bytes),
            (Source::Whole(bytes), None) => bytes.clone(),
            (Source::Payload(payload, wrap), Some(m)) => wrap(&m.apply(payload)),
            (Source::Payload(payload, wrap), None) => wrap(payload),
        }
    }
}

fn run_all(jobs: &[Job]) -> Vec<String> {
    let cases: Vec<(usize, usize)> = jobs
        .iter()
        .enumerate()
        .flat_map(|(j, job)| (0..job.plan.len()).map(move |m| (j, m)))
        .collect();
    let next = AtomicUsize::new(0);
    let failures = Mutex::new(Vec::new());
    let workers = std::thread::available_parallelism().map_or(4, std::num::NonZero::get);
    std::thread::scope(|s| {
        for _ in 0..workers {
            s.spawn(|| {
                loop {
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    let Some(&(j, m)) = cases.get(i) else { break };
                    let job = &jobs[j];
                    let mutation = &job.plan[m];
                    let outcome = catch_unwind(AssertUnwindSafe(|| {
                        let mutated = job.input(Some(mutation));
                        exercise(&mutated)
                    }));
                    match outcome {
                        Ok(true) => {
                            job.opened.fetch_add(1, Ordering::Relaxed);
                        }
                        Ok(false) => {}
                        Err(_) => failures
                            .lock()
                            .unwrap()
                            .push(format!("{}: {mutation}", job.name)),
                    }
                }
            });
        }
    });
    for job in jobs {
        println!(
            "{}: {} mutations, {} still opened a DEX",
            job.name,
            job.plan.len(),
            job.opened.load(Ordering::Relaxed)
        );
    }
    failures.into_inner().unwrap()
}

fn job(name: &str, source: Source, plan: Vec<Mutation>) -> Job {
    Job {
        name: name.to_owned(),
        source,
        plan,
        opened: AtomicUsize::new(0),
    }
}

/// A job of random flips and truncations over the whole of `bytes`.
fn anywhere(name: &str, bytes: Vec<u8>, flips: usize, truncations: usize) -> Job {
    let plan = mutation_plan(bytes.len(), flips, truncations);
    assert_eq!(plan.len(), flips + truncations, "{name}");
    job(name, Source::Whole(bytes), plan)
}

/// A job of flips confined to the structures of the archive in `bytes`.
fn in_structures(name: &str, bytes: Vec<u8>, flips: usize) -> Job {
    let plan = flips_within(&structures(&bytes), flips, bytes.len() as u64);
    job(name, Source::Whole(bytes), plan)
}

/// A job of flips and truncations of `payload`, each built into an archive
/// by `wrap`.
fn payload(
    name: &str,
    payload: Vec<u8>,
    wrap: fn(&[u8]) -> Vec<u8>,
    flips: usize,
    truncations: usize,
) -> Job {
    let plan = mutation_plan(payload.len(), flips, truncations);
    job(name, Source::Payload(payload, wrap), plan)
}

/// The byte ranges of an archive's own structures, read from the unmutated
/// archive: each local header with its name and extra field, and the
/// central directory with everything after it.
fn structures(file: &[u8]) -> Vec<Range<usize>> {
    let zip = ZipArchive::parse(file).unwrap();
    let mut ranges = Vec::new();
    for e in zip.entries() {
        let e = e.unwrap();
        let data_at = e.compressed_data().unwrap().as_ptr() as usize - file.as_ptr() as usize;
        ranges.push(e.local_header_offset() as usize..data_at);
    }
    ranges.push(zip.central_directory().start as usize..file.len());
    ranges
}

/// `count` bit flips at positions inside `ranges`, the same on every run.
fn flips_within(ranges: &[Range<usize>], count: usize, seed: u64) -> Vec<Mutation> {
    let total: usize = ranges.iter().map(ExactSizeIterator::len).sum();
    assert!(total > 0);
    let mut rng = XorShift64::new(seed);
    (0..count)
        .map(|_| {
            let mut k = rng.below(total);
            let mut byte = 0;
            for r in ranges {
                if k < r.len() {
                    byte = r.start + k;
                    break;
                }
                k -= r.len();
            }
            Mutation::BitFlip {
                byte,
                bit: (rng.next_u32() % 8) as u8,
            }
        })
        .collect()
}

/// A v2-signed APK of one DEX file, stored, deflated and behind a data
/// descriptor.
fn signed_apk(dex: &[u8]) -> Vec<u8> {
    let mut descriptor = Entry::deflated("classes3.dex", dex);
    descriptor.descriptor = true;
    ZipBuilder::new()
        .entry(Entry::deflated("AndroidManifest.xml", b"<manifest/>"))
        .entry(Entry::stored("classes.dex", dex))
        .entry(Entry::deflated("classes2.dex", dex))
        .entry(descriptor)
        .gap(&signing_block(512))
        .build()
}

/// An APK of one stored DEX file.
fn stored_apk(dex: &[u8]) -> Vec<u8> {
    ZipBuilder::new()
        .entry(Entry::stored("classes.dex", dex))
        .build()
}

/// An AAB module whose DEX file, stored, is `container`.
fn module(container: &[u8]) -> Vec<u8> {
    ZipBuilder::new()
        .entry(Entry::stored(
            "base/manifest/AndroidManifest.xml",
            b"<manifest/>",
        ))
        .entry(Entry::stored("base/dex/classes.dex", container))
        .build()
}

#[test]
fn bit_flips_and_truncations_never_panic() {
    let dex = tiny_dex();
    let mut descriptor = Entry::deflated("classes2.dex", &dex);
    descriptor.descriptor = true;
    let mut zip64 = Entry::stored("classes3.dex", &dex);
    zip64.zip64 = true;
    let built = ZipBuilder::new()
        .entry(Entry::stored("classes.dex", &dex))
        .entry(descriptor)
        .entry(zip64)
        .entry(Entry::deflated("classes4.dex", &dex))
        .entry(Entry::stored(
            "META-INF/MANIFEST.MF",
            b"Manifest-Version: 1.0\n",
        ))
        .comment(b"mutation fodder")
        .zip64()
        .build();
    let multidex = external("multidex.apk");
    let big_dex = ZipArchive::parse(&multidex)
        .unwrap()
        .find(b"classes.dex")
        .unwrap()
        .unwrap()
        .extract()
        .unwrap();
    let jobs = vec![
        anywhere("multidex.apk", multidex.clone(), 1000, 100),
        in_structures("multidex.apk structures", multidex, 500),
        anywhere("container041.dex", external("container041.dex"), 300, 50),
        anywhere("hand-built zip64", built.clone(), 1000, 100),
        in_structures("hand-built zip64 structures", built, 1000),
        anywhere("signed apk", signed_apk(&dex), 500, 50),
        in_structures("signed apk structures", signed_apk(&dex), 500),
        payload("tiny.dex in a signed apk", dex, signed_apk, 1000, 100),
        payload(
            "multidex classes.dex in an apk",
            big_dex,
            stored_apk,
            150,
            15,
        ),
        payload(
            "container041 in a module",
            external("container041.dex"),
            module,
            150,
            25,
        ),
    ];
    for j in &jobs {
        assert!(
            exercise(&j.input(None)),
            "{}: the unmutated input must open",
            j.name
        );
    }
    let failures = run_all(&jobs);
    assert!(failures.is_empty(), "panics:\n{}", failures.join("\n"));
    // The payload jobs build every mutated DEX file into an archive whose CRC-32 and sizes
    // match, so the reader hands most of them on, and a good share still opens.
    for j in jobs
        .iter()
        .filter(|j| matches!(j.source, Source::Payload(..)))
    {
        let opened = j.opened.load(Ordering::Relaxed);
        assert!(
            opened * 4 >= j.plan.len(),
            "{}: only {opened} of {} mutated payloads opened",
            j.name,
            j.plan.len()
        );
    }
}
