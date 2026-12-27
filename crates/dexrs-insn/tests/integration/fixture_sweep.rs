//! The decoder over every code item of every fixture, which are well formed:
//!
//! - the linear sweep decodes each code item to its last code unit without an error,
//!   every instruction starting where the one before it ends;
//! - `real_insns` is that sweep without its payloads, and `decode` at an instruction
//!   start gives exactly what the sweep gave;
//! - every branch target and switch case is the start of an instruction;
//! - every `packed-switch`, `sparse-switch` and `fill-array-data` points at a payload of
//!   its kind that the sweep found, and the payload parses to the size the sweep stepped
//!   over; every payload is 4-byte aligned, used by an instruction and well formed:
//!   sparse-switch keys ascend and array elements are 1, 2, 4 or 8 bytes wide;
//! - every register an instruction names lies inside the method's frame, an invoke
//!   passes at most `outs_size` words, and only invokes and `filled-new-array` have
//!   argument registers;
//! - the corpus holds every defined opcode and all three payloads, so the differential
//!   test against `dexdump` (`dexdump_diff.rs`) checks the mnemonic and operands of
//!   every one of them.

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

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

use corpus::CodeItem;
use dexrs_insn::{CodeUnit, Flags, Insn, Opcode, Payload, decode, insns, real_insns};

/// How many failing code items a failure message lists.
const REPORT_LIMIT: usize = 100;

/// What the sweep saw.
struct Tally {
    dex_files: usize,
    items: usize,
    insns: u64,
    payloads: u64,
    branches: u64,
    switch_cases: u64,
    /// How often each opcode byte occurs as a real instruction.
    opcodes: [u64; 256],
    /// How often each payload kind occurs.
    packed: u64,
    sparse: u64,
    arrays: u64,
}

impl Tally {
    fn new() -> Self {
        Tally {
            dex_files: 0,
            items: 0,
            insns: 0,
            payloads: 0,
            branches: 0,
            switch_cases: 0,
            opcodes: [0; 256],
            packed: 0,
            sparse: 0,
            arrays: 0,
        }
    }
}

#[test]
fn every_fixture_code_item_sweeps_decodes_and_parses() {
    let fixtures = corpus::load();
    let mut tally = Tally::new();
    let mut failures = Vec::new();
    for fixture in &fixtures {
        tally.dex_files += fixture.dex_files;
        for item in &fixture.items {
            tally.items += 1;
            if let Err(e) = check(item, &mut tally) {
                failures.push(format!("{}: {e}", item.label));
            }
        }
    }
    let defined = (0..=u8::MAX).filter(|&b| !Opcode::from_byte(b).is_unused());
    let present = defined
        .clone()
        .filter(|&b| tally.opcodes[usize::from(b)] > 0)
        .count();
    println!(
        "fixture sweep: {} fixtures, {} DEX files, {} code items, {} instructions, {} \
         payloads ({} packed, {} sparse, {} array), {} branches, {} switch cases, {present} \
         of 224 defined opcodes",
        fixtures.len(),
        tally.dex_files,
        tally.items,
        tally.insns,
        tally.payloads,
        tally.packed,
        tally.sparse,
        tally.arrays,
        tally.branches,
        tally.switch_cases,
    );
    let shown: Vec<&str> = failures
        .iter()
        .take(REPORT_LIMIT)
        .map(String::as_str)
        .collect();
    assert!(
        failures.is_empty(),
        "{} of {} code items fail:\n{}",
        failures.len(),
        tally.items,
        shown.join("\n")
    );
    // An empty or truncated walk must not pass.
    assert!(
        tally.dex_files >= 77
            && tally.items >= 8_000
            && tally.insns >= 300_000
            && tally.payloads >= 200
            && tally.branches >= 3_000,
        "the corpus is smaller than expected: {} DEX files, {} code items, {} instructions, \
         {} payloads, {} branches",
        tally.dex_files,
        tally.items,
        tally.insns,
        tally.payloads,
        tally.branches
    );
    let missing: Vec<String> = defined
        .filter(|&b| tally.opcodes[usize::from(b)] == 0)
        .map(|b| format!("{b:#04x} {}", Opcode::from_byte(b)))
        .collect();
    assert!(
        missing.is_empty(),
        "no fixture holds these opcodes, so no differential test checks them: {}",
        missing.join(", ")
    );
    assert!(
        tally.packed > 0 && tally.sparse > 0 && tally.arrays > 0,
        "every payload kind occurs"
    );
}

/// Checks one code item, returning the first problem found.
fn check(item: &CodeItem, tally: &mut Tally) -> Result<(), String> {
    let code = item.insns.as_slice();
    if code.len() % 2 != 0 {
        return Err(format!("insns has {} bytes, an odd number", code.len()));
    }
    let end = u32::try_from(code.len() / 2).unwrap();

    // The sweep reaches the end without an error, each instruction where the last ended.
    let mut swept: Vec<Insn> = Vec::new();
    let mut at = CodeUnit(0);
    for result in insns(code) {
        let insn = result.map_err(|e| format!("the sweep stops at {at}: {e}"))?;
        if insn.at() != at {
            return Err(format!(
                "the sweep yields {} where {at} was next",
                insn.at()
            ));
        }
        at = insn
            .next()
            .ok_or_else(|| format!("{at}: {insn} has no next position"))?;
        swept.push(insn);
    }
    if at.0 != end {
        return Err(format!("the sweep ends at {at} of {end} code units"));
    }
    let real: Vec<Insn> = real_insns(code)
        .collect::<Result<_, _>>()
        .map_err(|e| format!("real_insns: {e}"))?;
    if !real
        .iter()
        .eq(swept.iter().filter(|insn| !insn.is_payload()))
    {
        return Err("real_insns is not the sweep without its payloads".to_owned());
    }

    let starts: BTreeMap<u32, Insn> = swept.iter().map(|insn| (insn.at().0, *insn)).collect();
    let is_instruction = |unit: CodeUnit| starts.get(&unit.0).is_some_and(|i| !i.is_payload());
    let mut used_payloads = BTreeSet::new();
    let mut text = String::new();
    for insn in &swept {
        let here = insn.at();
        if decode(code, here) != Ok(*insn) {
            return Err(format!("{here}: decode differs from the sweep's {insn}"));
        }
        text.clear();
        write!(text, "{insn}").map_err(|_| format!("{here}: Display fails"))?;
        check_registers(item, insn)?;
        if insn.is_payload() {
            tally.payloads += 1;
            check_payload(code, insn, tally)?;
            continue;
        }
        tally.insns += 1;
        tally.opcodes[usize::from(insn.raw_opcode())] += 1;
        if insn.flags().contains(Flags::BRANCH) {
            tally.branches += 1;
            match insn.branch_target() {
                Some(target) if is_instruction(target) => {}
                target => return Err(format!("{here}: {insn} branches to {target:?}")),
            }
        }
        let Some(target) = insn.payload_target() else {
            continue;
        };
        let kind = match insn.opcode() {
            Opcode::PackedSwitch => Opcode::PackedSwitchPayload,
            Opcode::SparseSwitch => Opcode::SparseSwitchPayload,
            _ => Opcode::FillArrayDataPayload,
        };
        let pseudo = starts
            .get(&target.0)
            .filter(|p| p.opcode() == kind)
            .ok_or_else(|| {
                format!("{here}: {insn} points at {target}, where the sweep has no {kind}")
            })?;
        used_payloads.insert(target.0);
        let payload = Payload::parse(code, target).map_err(|e| format!("{here}: {insn}: {e}"))?;
        if payload.units() != pseudo.units() {
            return Err(format!(
                "{here}: the payload at {target} parses to {} units, the sweep stepped over {}",
                payload.units(),
                pseudo.units()
            ));
        }
        let cases: Vec<i32> = match payload {
            Payload::PackedSwitch(p) => p.targets().collect(),
            Payload::SparseSwitch(s) => s.targets().collect(),
            Payload::FillArrayData(_) => Vec::new(),
        };
        for rel in cases {
            tally.switch_cases += 1;
            match here.offset_by(rel) {
                Some(case) if is_instruction(case) => {}
                case => return Err(format!("{here}: {insn} has a case at {case:?}")),
            }
        }
    }
    if let Some(unused) = starts
        .values()
        .find(|insn| insn.is_payload() && !used_payloads.contains(&insn.at().0))
    {
        return Err(format!("{}: no instruction uses {unused}", unused.at()));
    }
    Ok(())
}

/// The registers of `insn` lie in the frame of `item`, and only the list and range
/// formats have argument registers.
fn check_registers(item: &CodeItem, insn: &Insn) -> Result<(), String> {
    let here = insn.at();
    let frame = u32::from(item.registers);
    let format = insn.format();
    let args: Vec<u16> = insn.arg_regs().collect();
    if args.len() != insn.arg_regs().len() {
        return Err(format!("{here}: {insn}: arg_regs miscounts"));
    }
    if format.is_register_list() {
        if args != insn.regs() {
            return Err(format!("{here}: {insn}: arg_regs {args:?} is not regs"));
        }
    } else if let Some((first, count)) = insn.register_range() {
        if !insn.regs().is_empty() || args.len() != usize::from(count) {
            return Err(format!("{here}: {insn}: range {first}+{count} vs {args:?}"));
        }
        if u32::from(first) + u32::from(count) > frame {
            return Err(format!(
                "{here}: {insn}: range leaves the {frame} registers"
            ));
        }
    } else if !args.is_empty() {
        return Err(format!("{here}: {insn} has argument registers {args:?}"));
    }
    if let Some(reg) = insn
        .regs()
        .iter()
        .chain(&args)
        .find(|&&reg| u32::from(reg) >= frame)
    {
        return Err(format!("{here}: {insn} names v{reg} of {frame} registers"));
    }
    if insn.is_wide_dest() && u32::from(insn.va()) + 1 >= frame {
        return Err(format!(
            "{here}: {insn} writes a pair past the {frame} registers"
        ));
    }
    if insn.flags().contains(Flags::INVOKE) && args.len() > usize::from(item.outs) {
        return Err(format!(
            "{here}: {insn} passes {} words, outs_size is {}",
            args.len(),
            item.outs
        ));
    }
    Ok(())
}

/// A payload of the sweep is aligned and parses to the size the sweep gave it.
fn check_payload(code: &[u8], insn: &Insn, tally: &mut Tally) -> Result<(), String> {
    let here = insn.at();
    if here.0 % 2 != 0 {
        return Err(format!("{here}: {insn} is not 4-byte aligned"));
    }
    let payload = match Payload::of(code, insn) {
        Some(Ok(payload)) => payload,
        other => return Err(format!("{here}: {insn} parses to {other:?}")),
    };
    if payload.at() != here || payload.units() != insn.units() {
        return Err(format!(
            "{here}: {insn} parses to {} units at {}",
            payload.units(),
            payload.at()
        ));
    }
    match payload {
        Payload::PackedSwitch(p) => {
            tally.packed += 1;
            if p.targets().len() != p.len() || p.keys().count() != p.len() {
                return Err(format!("{here}: packed-switch of {} entries", p.len()));
            }
        }
        Payload::SparseSwitch(s) => {
            tally.sparse += 1;
            if !s.keys_are_sorted() {
                return Err(format!("{here}: sparse-switch keys are not sorted"));
            }
        }
        Payload::FillArrayData(a) => {
            tally.arrays += 1;
            let width = usize::from(a.element_width());
            let count = usize::try_from(a.element_count()).unwrap();
            if !matches!(width, 1 | 2 | 4 | 8)
                || a.data().len() != width * count
                || a.elements().len() != count
                || a.elements().any(|e| e.len() != width)
            {
                return Err(format!(
                    "{here}: array-data of {count} elements of {width} bytes holds {} bytes",
                    a.data().len()
                ));
            }
        }
    }
    Ok(())
}
