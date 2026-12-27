//! Robustness, as `docs/TESTING.md` §4 asks: mutated input yields `Ok` or `Err`, never a
//! panic.
//!
//! - Metadata: for every Kotlin fixture, 1,000 single-bit flips and 100 truncations
//!   spread over the protobuf bytes (`d1` decoded) and the string table units (`d2`) of
//!   all its classes, each decoded with [`KotlinHeader::decode`]. A file-level flip
//!   rarely lands in the metadata, so this is where the decoder is exercised.
//! - Files: for every Kotlin fixture, 300 flips aimed at the bytes of the `d1` and `d2`
//!   strings inside the DEX file and 200 flips and 20 truncations anywhere, each file
//!   opened through `dexrs-container` and every class read with [`read_metadata`].
//!
//! Each fixture runs on its own thread, named after it, with a 1 MiB stack (half of a
//! default test thread), so a stack overflow names its fixture.
//!
//! Flips and truncations only scramble or shrink metadata. What crafted metadata does
//! to memory, time and stack (strings named many times, shared types, empty messages,
//! many names, deep types) is tested by `tests/resources.rs`, in capped processes.

// Tests assert on fixtures they read themselves; unwrap and panic are the intended failure
// mode here, and the counts are printed on purpose so `--nocapture` shows them.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::print_stdout,
    clippy::print_stderr
)]

use super::common;

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;

use dexrs_container::{Artifact, Bytes};
use dexrs_format::{Dex, EncodedValue};
use dexrs_kotlin::{KotlinHeader, METADATA_DESCRIPTOR, read_header, read_metadata};
use dexrs_testkit::{Mutation, mutation_plan};

/// The classes of a fixture whose metadata holds protobuf data, with that data.
struct Sample {
    descriptor: String,
    header: KotlinHeader,
    bytes: Vec<u8>,
    units: Vec<u16>,
}

fn samples(path: &Path) -> Vec<Sample> {
    let mut out = Vec::new();
    common::for_each_class(path, |class| {
        let Some(header) = read_header(class.dex, &class.def).unwrap() else {
            return;
        };
        if header.data1.is_empty() || header.kind() == 4 {
            return;
        }
        let bytes = header.data_bytes();
        let units = header.data2.concat();
        out.push(Sample {
            descriptor: class.descriptor_lossy(),
            header,
            bytes,
            units,
        });
    });
    out
}

/// `d1` in `BitEncoding`'s UTF-8 mode for `bytes`, so the decoder sees exactly them.
fn utf8_mode(bytes: &[u8]) -> Vec<u16> {
    std::iter::once(0)
        .chain(bytes.iter().map(|&b| u16::from(b)))
        .collect()
}

/// `d2` with its flat units replaced, cut into strings of the original lengths; a
/// shorter flat list drops the strings past its end.
fn split_like(original: &[Vec<u16>], flat: &[u16]) -> Vec<Vec<u16>> {
    let mut out = Vec::new();
    let mut at = 0;
    for s in original {
        if at >= flat.len() && !s.is_empty() {
            break;
        }
        let end = (at + s.len()).min(flat.len());
        out.push(flat[at..end].to_vec());
        at = end;
    }
    out
}

/// One mutated header: the mutation applied at `byte` of the flat space of all
/// samples, where each sample has its protobuf bytes, then two bytes per `d2` unit.
fn mutate(samples: &[Sample], m: &Mutation) -> (usize, KotlinHeader) {
    let pos = match *m {
        Mutation::BitFlip { byte, .. } => byte,
        Mutation::Truncate { len } => len,
    };
    let mut start = 0;
    for (i, s) in samples.iter().enumerate() {
        let d1_end = start + s.bytes.len();
        let end = d1_end + 2 * s.units.len();
        if pos < end {
            let mut h = s.header.clone();
            if pos < d1_end {
                let local = match *m {
                    Mutation::BitFlip { bit, .. } => Mutation::BitFlip {
                        byte: pos - start,
                        bit,
                    },
                    Mutation::Truncate { .. } => Mutation::Truncate { len: pos - start },
                };
                h.data1 = vec![utf8_mode(&local.apply(&s.bytes))];
            } else {
                let unit = (pos - d1_end) / 2;
                let mut flat = s.units.clone();
                match *m {
                    Mutation::BitFlip { bit, .. } => {
                        let shift = u32::from(bit) + 8 * u32::try_from((pos - d1_end) % 2).unwrap();
                        flat[unit] ^= 1 << shift;
                    }
                    Mutation::Truncate { .. } => flat.truncate(unit),
                }
                h.data1 = vec![utf8_mode(&s.bytes)];
                h.data2 = split_like(&s.header.data2, &flat);
            }
            return (i, h);
        }
        start = end;
    }
    panic!("mutation {m} outside the plan's space");
}

fn metadata_mutations(path: &Path) -> (usize, usize, usize) {
    let samples = samples(path);
    let space: usize = samples
        .iter()
        .map(|s| s.bytes.len() + 2 * s.units.len())
        .sum();
    let (mut ok, mut err) = (0, 0);
    let plan = mutation_plan(space, 1000, 100);
    for m in &plan {
        let (i, header) = mutate(&samples, m);
        match catch_unwind(AssertUnwindSafe(|| header.decode())) {
            Ok(Ok(_)) => ok += 1,
            Ok(Err(e)) => {
                // Errors must display.
                assert!(!e.to_string().is_empty());
                err += 1;
            }
            Err(payload) => panic!(
                "{}: {} panicked after {m}: {:?}",
                path.display(),
                samples[i].descriptor,
                payload.downcast_ref::<String>()
            ),
        }
    }
    (plan.len(), ok, err)
}

/// The file ranges of the bytes of every `d1` and `d2` string of the fixture's
/// metadata annotations.
fn metadata_string_ranges(dex: &Dex<'_>) -> Vec<std::ops::Range<usize>> {
    let mut ranges = Vec::new();
    for (_, def) in dex.class_defs().entries() {
        let Some(dir) = dex.annotations_directory(&def).unwrap() else {
            continue;
        };
        let Some(set) = dir.class_annotations().unwrap() else {
            continue;
        };
        let Some(item) = set.find(dex, METADATA_DESCRIPTOR).unwrap() else {
            continue;
        };
        for element in item.annotation.elements() {
            let element = element.unwrap();
            let name = dex.string(element.name).unwrap();
            if name != "d1" && name != "d2" {
                continue;
            }
            let EncodedValue::Array(array) = element.value else {
                continue;
            };
            for v in &array {
                if let EncodedValue::String(idx) = v.unwrap() {
                    let s = dex.string(idx).unwrap();
                    let at = s.data_offset().as_usize();
                    ranges.push(at..at + s.as_bytes().len());
                }
            }
        }
    }
    ranges
}

fn read_every_class(name: &str, bytes: Vec<u8>) -> usize {
    let Ok(artifact) = Artifact::from_bytes(name, Bytes::from_vec(bytes)) else {
        return 0;
    };
    let Ok(entries) = artifact.dex_entries() else {
        return 0;
    };
    let mut read = 0;
    for entry in &entries {
        let Ok(dex) = entry.open() else {
            continue;
        };
        for (_, def) in dex.class_defs().entries() {
            if let Ok(Some(m)) = read_metadata(&dex, &def) {
                // Something decoded: its debug output must not fail either.
                assert!(!format!("{m:?}").is_empty());
            }
            read += 1;
        }
    }
    read
}

fn file_mutations(path: &Path, name: &str) -> usize {
    let original = std::fs::read(path).unwrap();
    let ranges = {
        let dex = Dex::open(&original).unwrap();
        metadata_string_ranges(&dex)
    };
    let space: usize = ranges.iter().map(std::ops::Range::len).sum();
    let mut inputs = 0;
    // Flips aimed at the metadata strings.
    for m in mutation_plan(space, 300, 0) {
        let Mutation::BitFlip { byte, bit } = m else {
            continue;
        };
        let mut at = byte;
        let target = ranges
            .iter()
            .find_map(|r| {
                if at < r.len() {
                    Some(r.start + at)
                } else {
                    at -= r.len();
                    None
                }
            })
            .unwrap();
        let flip = Mutation::BitFlip { byte: target, bit };
        let mutated = flip.apply(&original);
        catch_unwind(AssertUnwindSafe(|| read_every_class(name, mutated)))
            .unwrap_or_else(|_| panic!("{}: panicked after {flip}", path.display()));
        inputs += 1;
    }
    // Flips and truncations anywhere.
    for m in mutation_plan(original.len(), 200, 20) {
        let mutated = m.apply(&original);
        catch_unwind(AssertUnwindSafe(|| read_every_class(name, mutated)))
            .unwrap_or_else(|_| panic!("{}: panicked after {m}", path.display()));
        inputs += 1;
    }
    inputs
}

#[test]
fn mutated_metadata_and_files_never_panic() {
    let fixtures = common::kotlin_fixtures();
    let handles: Vec<_> = fixtures
        .into_iter()
        .map(|f| {
            std::thread::Builder::new()
                .name(f.name.clone())
                .stack_size(1 << 20)
                .spawn(move || {
                    let (n, ok, err) = metadata_mutations(&f.path);
                    let files = file_mutations(&f.path, &f.name);
                    (f.name, n, ok, err, files)
                })
                .unwrap()
        })
        .collect();
    let (mut total, mut total_ok, mut total_err, mut total_files) = (0, 0, 0, 0);
    for h in handles {
        let (name, n, ok, err, files) = h.join().unwrap();
        if name.strip_suffix(".r8s").is_some() {
            assert_eq!(
                n, 0,
                "{name}: metadata-stripped variant should have 0 mutations"
            );
        } else {
            assert_eq!(n, 1100, "{name}: mutations");
        }
        total += n;
        total_ok += ok;
        total_err += err;
        total_files += files;
    }
    println!(
        "{total} metadata mutations ({total_ok} decoded, {total_err} errors), \
         {total_files} mutated files"
    );
    // The mutations reach both outcomes, so they test something.
    assert!(total_ok > 0 && total_err > 0);
}

#[test]
fn flat_d2_units_split_back_into_strings() {
    let d2 = vec![vec![1, 2], vec![], vec![3]];
    assert_eq!(split_like(&d2, &[1, 2, 3]), d2);
    // The empty string at the cut is kept; the strings after it are dropped.
    assert_eq!(split_like(&d2, &[1]), vec![vec![1], vec![]]);
    assert_eq!(split_like(&d2, &[1, 2]), vec![vec![1, 2], vec![]]);
}
