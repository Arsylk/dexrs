//! Robustness of the decoder on malformed code: bit flips and truncations of the code
//! items of every fixture go through every public entry point of the crate, and every
//! outcome is an `Ok` that keeps the invariants the crate documents or an `Err` that
//! names its position, never a panic.
//!
//! The inputs, for every fixture:
//!
//! - 1,000 single-bit flips and 100 truncations (`docs/TESTING.md` section 4), planned
//!   with `dexrs_testkit::mutation_plan` over the fixture's code as a whole, each landing
//!   in the code item that holds the chosen byte;
//! - every code item as it is, and with a few flips and a truncation of its own, so that
//!   small methods are mutated too;
//! - every bit of the header of every payload, which holds the sizes a hostile file
//!   would inflate.
//!
//! Code items longer than `PLANNED_UNITS` code units are left out of the fixture-wide
//! plans. They are the 22 synthetic large methods of the corpus: `hugeLocals` (about
//! 4,300 units), `linearLong` and `loopLinear` (about 33,000 units) of
//! `fixtures/large/Large` in each external fixture, and `farForward` of `smali-control`
//! (32,823 units). They hold 83% of the corpus's code and about 90% of that of every
//! external fixture, so they would draw nearly all of its plan, at a cost that grows
//! with their size. They are exercised as they are and with their own few mutations.
//!
//! Every input runs through `insns` and `real_insns` from start to end. A code item as
//! it is then runs through `decode` and all four payload parsers at every position and
//! past the end, and through every accessor, iterator and `Display` of whatever decodes
//! or parses. A mutated one does so where the mutation can have changed the outcome:
//! decoding at a position reads at most five code units from it, so a flip of code unit
//! `u` affects only the positions `u - 4` to `u`, and a truncation to `n` units only the
//! positions just before `n` and the payloads that extend past it. The test takes a
//! wider margin and every position that holds a payload identifier; every other position
//! decodes and parses as in the unmutated item, which is checked everywhere. The test
//! runs in the dev profile, so an arithmetic overflow panics too and is reported.

// Tests assert on inputs they read themselves; unwrap, indexing and panic are the intended
// failure mode here, and the counts are printed on purpose.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    clippy::print_stdout
)]

use super::corpus;

use std::fmt::Write as _;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

use corpus::CodeItem;
use dexrs_insn::{
    CodeUnit, Error, FILL_ARRAY_DATA_IDENT, FillArrayData, Flags, Format, Insn, MAX_INLINE_REGS,
    Opcode, PACKED_SWITCH_IDENT, PackedSwitch, Payload, RefKind, SPARSE_SWITCH_IDENT, SparseSwitch,
    decode, insns, real_insns,
};
use dexrs_testkit::{Mutation, mutation_plan};

/// Single-bit flips per fixture, spread over its code items.
const BIT_FLIPS: usize = 1_000;
/// Truncations per fixture, spread over its code items.
const TRUNCATIONS: usize = 100;
/// Single-bit flips of every code item on top of the fixture's plan.
const FLIPS_PER_ITEM: usize = 4;
/// Truncations of every code item on top of the fixture's plan.
const TRUNCATIONS_PER_ITEM: usize = 1;
/// Code items longer than this, in code units, are left out of the fixture-wide plans.
const PLANNED_UNITS: usize = 1_024;
/// How many positions before the mutated code unit a mutated input is exercised at;
/// decoding reads at most five code units, so four would do.
const MARGIN: u32 = 8;
/// How many failures a failure message lists.
const REPORT_LIMIT: usize = 50;

/// One input: a code item, as it is or mutated.
struct Job {
    /// The index of the code item in the flat list of all code items.
    item: usize,
    mutation: Option<Mutation>,
}

#[test]
fn mutated_code_items_never_panic() {
    let started = Instant::now();
    let fixtures = corpus::load();
    let items: Vec<&CodeItem> = fixtures.iter().flat_map(|f| &f.items).collect();
    let mut jobs = Vec::new();
    let mut first = 0;
    for fixture in &fixtures {
        let before = jobs.len();
        let (flips, truncations) = plan_fixture(&fixture.items, first, &mut jobs);
        if fixture.code_bytes() > 0 {
            assert!(
                flips >= BIT_FLIPS && truncations >= TRUNCATIONS,
                "{}: {flips} flips and {truncations} truncations",
                fixture.name
            );
        }
        println!(
            "{}: {} code items, {} inputs ({flips} flips and {truncations} truncations)",
            fixture.name,
            fixture.items.len(),
            jobs.len() - before
        );
        first += fixture.items.len();
    }
    let failures = run(&jobs, &items);
    println!(
        "mutation: {} fixtures, {} code items, {} inputs, {} panics or broken invariants, \
         {:.1} s",
        fixtures.len(),
        items.len(),
        jobs.len(),
        failures.len(),
        started.elapsed().as_secs_f64()
    );
    assert!(
        items.len() >= 8_000 && jobs.len() >= 100_000,
        "the corpus is smaller than expected: {} code items, {} inputs",
        items.len(),
        jobs.len()
    );
    let shown: Vec<&str> = failures
        .iter()
        .take(REPORT_LIMIT)
        .map(String::as_str)
        .collect();
    assert!(
        failures.is_empty(),
        "{} inputs panic or break an invariant:\n{}",
        failures.len(),
        shown.join("\n")
    );
}

/// Appends the inputs for the code items of one fixture, the first of which is item
/// `first` of the flat list; returns how many flips and truncations they hold.
fn plan_fixture(items: &[CodeItem], first: usize, jobs: &mut Vec<Job>) -> (usize, usize) {
    let mut flips = 0;
    let mut truncations = 0;
    let mut push = |jobs: &mut Vec<Job>, item: usize, mutation: Mutation| {
        match mutation {
            Mutation::BitFlip { .. } => flips += 1,
            Mutation::Truncate { .. } => truncations += 1,
        }
        jobs.push(Job {
            item,
            mutation: Some(mutation),
        });
    };
    for (i, item) in items.iter().enumerate() {
        jobs.push(Job {
            item: first + i,
            mutation: None,
        });
        for mutation in mutation_plan(item.insns.len(), FLIPS_PER_ITEM, TRUNCATIONS_PER_ITEM) {
            push(jobs, first + i, mutation);
        }
        // Every bit of every payload header: the identifier and the size, and for an
        // array the element width and count.
        for payload in insns(&item.insns).filter_map(Result::ok) {
            let header_units = match payload.opcode() {
                Opcode::PackedSwitchPayload | Opcode::SparseSwitchPayload => 2,
                Opcode::FillArrayDataPayload => 4,
                _ => continue,
            };
            let start = payload.at().byte_offset().unwrap();
            for byte in start..start + 2 * header_units {
                for bit in 0..8 {
                    push(jobs, first + i, Mutation::BitFlip { byte, bit });
                }
            }
        }
    }
    // The fixture's plan over the code of its items of at most `PLANNED_UNITS` code
    // units, each mutation moved into the item that holds the byte it chose.
    // `starts[j]` is where item `planned[j]` begins.
    let planned: Vec<usize> = (0..items.len())
        .filter(|&k| items[k].insns.len() <= 2 * PLANNED_UNITS)
        .collect();
    let mut starts = Vec::with_capacity(planned.len());
    let mut total = 0;
    for &k in &planned {
        starts.push(total);
        total += items[k].insns.len();
    }
    // The last item that begins at or before `pos` holds it; empty items begin where the
    // next one does and are never chosen.
    let locate = |pos: usize| starts.partition_point(|&start| start <= pos) - 1;
    for mutation in mutation_plan(total, BIT_FLIPS, TRUNCATIONS) {
        let (j, local) = match mutation {
            Mutation::BitFlip { byte, bit } => {
                let j = locate(byte);
                let byte = byte - starts[j];
                (j, Mutation::BitFlip { byte, bit })
            }
            Mutation::Truncate { len } => {
                let j = locate(len);
                let len = len - starts[j];
                (j, Mutation::Truncate { len })
            }
        };
        push(jobs, first + planned[j], local);
    }
    (flips, truncations)
}

/// Runs every input across all cores and returns a description of each one that
/// panicked or broke an invariant.
fn run(jobs: &[Job], items: &[&CodeItem]) -> Vec<String> {
    let next = AtomicUsize::new(0);
    let failures = Mutex::new(Vec::new());
    let workers = std::thread::available_parallelism().map_or(4, std::num::NonZero::get);
    std::thread::scope(|s| {
        for _ in 0..workers {
            s.spawn(|| {
                let mut text = String::new();
                loop {
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    let Some(job) = jobs.get(i) else { break };
                    let item = items[job.item];
                    let mutated;
                    let (code, window): (&[u8], _) = match &job.mutation {
                        Some(mutation) => {
                            mutated = mutation.apply(&item.insns);
                            (&mutated, Some(window(mutation)))
                        }
                        None => (&item.insns, None),
                    };
                    let outcome =
                        catch_unwind(AssertUnwindSafe(|| exercise(code, window, &mut text)));
                    if let Err(panic) = outcome {
                        let message = panic
                            .downcast_ref::<String>()
                            .map(String::as_str)
                            .or_else(|| panic.downcast_ref::<&str>().copied())
                            .unwrap_or("(no message)");
                        let what = job
                            .mutation
                            .as_ref()
                            .map_or_else(|| "as it is".to_owned(), ToString::to_string);
                        failures
                            .lock()
                            .unwrap()
                            .push(format!("{} ({what}): {message}", item.label));
                    }
                }
            });
        }
    });
    failures.into_inner().unwrap()
}

/// The positions around a mutation at which the mutated input is exercised in full:
/// from `MARGIN` code units before the code unit it changed (for a truncation, the new
/// end) to just after it.
fn window(mutation: &Mutation) -> (u32, u32) {
    let unit = match *mutation {
        Mutation::BitFlip { byte, .. } => byte / 2,
        Mutation::Truncate { len } => len / 2,
    };
    let unit = u32::try_from(unit).unwrap();
    (unit.saturating_sub(MARGIN), unit + 1)
}

/// Whether the code unit at `at` is one of the three payload identifiers.
fn holds_payload_ident(code: &[u8], at: u32) -> bool {
    let off = usize::try_from(at).unwrap() * 2;
    code.get(off..off + 2).is_some_and(|pair| {
        matches!(
            u16::from_le_bytes([pair[0], pair[1]]),
            PACKED_SWITCH_IDENT | SPARSE_SWITCH_IDENT | FILL_ARRAY_DATA_IDENT
        )
    })
}

/// Runs `code` through every entry point, asserting what holds for any input: the sweep
/// from start to end, then the positions `window` names and every position that holds a
/// payload identifier, or every position when there is no window.
fn exercise(code: &[u8], window: Option<(u32, u32)>, text: &mut String) {
    let len = u32::try_from(code.len() / 2).unwrap();

    // The sweep: each instruction where the last ended, inside the code, and at most one
    // error, which is the last item and names the position the sweep had reached.
    let mut sweep = insns(code);
    let mut swept: Vec<Insn> = Vec::new();
    let mut expected = CodeUnit(0);
    let mut items = 0usize;
    let mut failed = false;
    while let Some(item) = sweep.next() {
        assert!(!failed, "the sweep goes on after an error");
        items += 1;
        assert!(
            items <= code.len() / 2 + 1,
            "the sweep yields too many items"
        );
        match item {
            Ok(insn) => {
                assert_eq!(insn.at(), expected, "the sweep skips");
                expected = insn.next().unwrap();
                assert_eq!(sweep.position(), expected);
                swept.push(insn);
            }
            Err(e) => {
                failed = true;
                assert_eq!(e.at(), Some(expected), "{e:?} is not where the sweep was");
                touch_error(e, text);
            }
        }
    }
    assert!(sweep.next().is_none(), "the sweep is not fused");
    if !failed {
        assert_eq!(expected.0, len, "the sweep stops early without an error");
        assert_eq!(code.len() % 2, 0, "a trailing byte goes unreported");
    }
    let payloads = swept.iter().filter(|insn| insn.is_payload()).count();
    assert_eq!(real_insns(code).count() + payloads, items, "real_insns");

    // decode and the payload parsers at the chosen positions, in ascending order, then at
    // the end and past it. Where the sweep reached, decode gives what the sweep gave.
    let positions: Vec<u32> = match window {
        None => (0..len).collect(),
        Some((from, to)) => {
            let mut positions: Vec<u32> = (from..to.min(len))
                .chain((0..len).filter(|&at| holds_payload_ident(code, at)))
                .collect();
            positions.sort_unstable();
            positions.dedup();
            positions
        }
    };
    let mut swept = swept.iter().peekable();
    for at in positions
        .into_iter()
        .chain([len, len.saturating_add(1), u32::MAX])
    {
        let at = CodeUnit(at);
        while swept.next_if(|insn| insn.at() < at).is_some() {}
        let from_sweep = swept.next_if(|insn| insn.at() == at);
        match decode(code, at) {
            Ok(insn) => {
                assert_eq!(insn.at(), at);
                if let Some(&reached) = from_sweep {
                    assert_eq!(reached, insn, "decode differs from the sweep");
                }
                touch(code, &insn, text);
            }
            Err(e) => {
                assert!(from_sweep.is_none(), "decode fails where the sweep did not");
                assert_eq!(e.at(), Some(at), "decode at {at} fails with {e:?}");
                if at.0 >= len {
                    assert_eq!(e, Error::OffsetOutOfBounds { at, len });
                }
                touch_error(e, text);
            }
        }
        parse_payloads(code, at, text);
    }
}

/// Every accessor of a decoded instruction, the payload it points at and the payload it
/// is, checked against each other.
fn touch(code: &[u8], insn: &Insn, text: &mut String) {
    let opcode = insn.opcode();
    let format = insn.format();
    let units = insn.units();
    assert!(units >= 1, "{insn:?} has no size");
    let next = insn.next().unwrap();
    assert!(
        next.byte_offset().unwrap() <= code.len(),
        "{insn:?} ends past the code"
    );
    assert_eq!(format, opcode.format());
    assert_eq!(insn.name(), opcode.name());
    assert_eq!(insn.flags(), opcode.flags());
    assert_eq!(insn.is_payload(), opcode.is_payload());
    assert_eq!(insn.is_payload(), format == Format::Payload);
    if let Some(n) = format.units() {
        assert_eq!(units, u32::from(n), "{insn:?}");
    }
    if insn.is_payload() {
        assert_eq!(insn.raw_opcode(), 0);
        assert!(opcode.payload_ident().is_some());
    } else {
        assert_eq!(Opcode::from_byte(insn.raw_opcode()), opcode);
    }
    let _ = (
        opcode.byte(),
        opcode.min_dex_version(),
        format.id(),
        format.layout(),
        insn.literal(),
        insn.target(),
        insn.is_wide_dest(),
    );

    // Registers: inline for the letter and list formats, a range for the range formats,
    // and arguments only for the list and range formats.
    let regs = insn.regs();
    assert!(regs.len() <= MAX_INLINE_REGS);
    assert_eq!(insn.va(), regs.first().copied().unwrap_or(0));
    assert_eq!(insn.vb(), regs.get(1).copied().unwrap_or(0));
    assert_eq!(insn.vc(), regs.get(2).copied().unwrap_or(0));
    let args = insn.arg_regs();
    assert_eq!(args.len(), args.clone().count(), "{insn:?}");
    if format.is_register_range() {
        let (first, count) = insn.register_range().unwrap();
        assert!(regs.is_empty());
        assert!(u32::from(first) + u32::from(count) <= 0x1_0000, "{insn:?}");
        assert!(args.eq((0..count).map(|i| first + i)), "{insn:?}");
    } else {
        assert_eq!(insn.register_range(), None);
        if format.is_register_list() {
            assert!(args.eq(regs.iter().copied()), "{insn:?}");
        } else {
            assert_eq!(args.len(), 0, "{insn:?} has argument registers");
        }
    }

    // Indices, targets and the destination follow the opcode.
    assert_eq!(insn.index().is_some(), opcode.ref_kind() != RefKind::None);
    if let Some((kind, idx)) = insn.index() {
        assert_eq!((kind, idx), (opcode.ref_kind(), insn.raw_index()));
    }
    assert_eq!(
        insn.proto_index().is_some(),
        matches!(format, Format::F45cc | Format::F4rcc)
    );
    if insn.branch_target().is_some() {
        assert!(insn.flags().contains(Flags::BRANCH), "{insn:?}");
    }
    if insn.payload_target().is_some() {
        assert_eq!(format, Format::F31t, "{insn:?}");
    }
    assert_eq!(
        insn.dest_register().is_some(),
        insn.flags().contains(Flags::SETS_REGISTER)
    );

    // The text never fails and starts with the mnemonic.
    text.clear();
    write!(text, "{insn}").unwrap();
    let head = match opcode {
        Opcode::Nop => "nop // spacer",
        Opcode::PackedSwitchPayload => "packed-switch-data (",
        Opcode::SparseSwitchPayload => "sparse-switch-data (",
        Opcode::FillArrayDataPayload => "array-data (",
        _ => opcode.name(),
    };
    assert!(text.starts_with(head), "{insn:?} prints `{text}`");

    if let Some(target) = insn.payload_target()
        && let Ok(payload) = Payload::parse(code, target)
    {
        touch_payload(payload);
    }
    // A payload that decodes fails to parse only for its alignment or element width,
    // and parses to the size the decoder gave it.
    match Payload::of(code, insn) {
        None => assert!(!insn.is_payload()),
        Some(Ok(payload)) => {
            assert_eq!((payload.at(), payload.units()), (insn.at(), units));
            touch_payload(payload);
        }
        Some(Err(e)) => {
            assert!(
                matches!(
                    e,
                    Error::UnalignedPayload { .. } | Error::BadElementWidth { .. }
                ),
                "{insn:?} decodes but does not parse: {e:?}"
            );
            assert_eq!(e.at(), Some(insn.at()));
            touch_error(e, text);
        }
    }
}

/// The four payload parsers at `at`, which agree with each other and with the decoder.
fn parse_payloads(code: &[u8], at: CodeUnit, text: &mut String) {
    let packed = PackedSwitch::parse(code, at);
    let sparse = SparseSwitch::parse(code, at);
    let array = FillArrayData::parse(code, at);
    match Payload::parse(code, at) {
        Ok(payload) => {
            assert_eq!(payload.at(), at);
            assert_eq!(at.0 % 2, 0, "a payload at an odd code unit parses");
            let insn = decode(code, at).unwrap();
            assert!(insn.is_payload());
            assert_eq!(insn.units(), payload.units());
            match payload {
                Payload::PackedSwitch(p) => {
                    assert_eq!(packed, Ok(p));
                    assert!(sparse.is_err() && array.is_err());
                }
                Payload::SparseSwitch(s) => {
                    assert_eq!(sparse, Ok(s));
                    assert!(packed.is_err() && array.is_err());
                }
                Payload::FillArrayData(a) => {
                    assert_eq!(array, Ok(a));
                    assert!(packed.is_err() && sparse.is_err());
                }
            }
            touch_payload(payload);
        }
        Err(e) => {
            assert_eq!(e.at(), Some(at), "{e:?}");
            assert!(packed.is_err() && sparse.is_err() && array.is_err());
            touch_error(e, text);
        }
    }
    for e in [packed.err(), sparse.err(), array.err()]
        .into_iter()
        .flatten()
    {
        assert_eq!(e.at(), Some(at), "{e:?}");
    }
}

/// Every view of a parsed payload, checked against its size.
fn touch_payload(payload: Payload<'_>) {
    let units = usize::try_from(payload.units()).unwrap();
    match payload {
        Payload::PackedSwitch(p) => {
            let n = p.len();
            assert_eq!(units, n * 2 + 4);
            assert_eq!(p.is_empty(), n == 0);
            assert_eq!(p.targets().len(), n);
            assert_eq!(p.keys().count(), n);
            assert_eq!(p.entries().count(), n);
            assert_eq!(p.target(n), None);
            assert_eq!(p.target(usize::MAX), None);
            if let Some(last) = n.checked_sub(1) {
                assert_eq!(p.target(last), p.targets().last());
            }
            let first = p.first_key();
            assert!(
                p.keys()
                    .zip(0..)
                    .all(|(key, i)| key == first.wrapping_add(i))
            );
        }
        Payload::SparseSwitch(s) => {
            let n = s.len();
            assert_eq!(units, n * 4 + 2);
            assert_eq!(s.is_empty(), n == 0);
            assert_eq!(s.keys().len(), n);
            assert_eq!(s.targets().len(), n);
            assert_eq!(s.entries().count(), n);
            assert_eq!(s.entry(n), None);
            assert_eq!(s.entry(usize::MAX), None);
            if let Some(last) = n.checked_sub(1) {
                assert_eq!(s.entry(last), s.entries().last());
            }
            let _ = s.keys_are_sorted();
        }
        Payload::FillArrayData(a) => {
            let width = usize::from(a.element_width());
            let count = usize::try_from(a.element_count()).unwrap();
            assert_ne!(width, 0, "a zero element width parses");
            assert_eq!(a.data().len(), width * count);
            assert_eq!(a.elements().len(), count);
            assert!(a.elements().all(|e| e.len() == width));
            assert_eq!(units, (width * count).div_ceil(2) + 4);
        }
    }
}

/// The text and position of an error.
fn touch_error(e: Error, text: &mut String) {
    text.clear();
    write!(text, "{e}").unwrap();
    assert!(!text.is_empty());
    assert!(
        e.at().is_some() || matches!(e, Error::CodeTooLarge { .. }),
        "{e:?}"
    );
}
