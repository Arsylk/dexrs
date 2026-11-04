//! Linear sweeps over code mixing instructions and payloads.

// Tests: a failure to decode hand-built input is a test failure, so panicking is right.
#![allow(clippy::unwrap_used, clippy::indexing_slicing, clippy::panic)]

use dexrs_insn::{CodeUnit, Error, Insn, Opcode, Payload, insns, real_insns};

/// Little-endian bytes of the given code units.
fn units(units: &[u16]) -> Vec<u8> {
    units.iter().flat_map(|u| u.to_le_bytes()).collect()
}

/// A method body in the shape `d8` emits: a switch and an array fill whose payloads
/// sit, 4-byte aligned, after the last real instruction.
fn mixed_method() -> Vec<u8> {
    units(&[
        0x1012, // 0000: const/4 v0, #int 1
        0x002b, 0x0007, 0x0000, // 0001: packed-switch v0, +7 -> 0008
        0x0126, 0x0010, 0x0000, // 0004: fill-array-data v1, +16 -> 0014
        0x0000, // 0007: nop (alignment)
        0x0100, 0x0002, 0x0000, 0x0000, 0x0003, 0x0000, 0x0004,
        0x0000, // 0008: packed-switch-data (8 units)
        0x000e, // 0010: return-void
        0x0000, 0x0000, 0x0000, // 0011..0013: nop (alignment)
        0x0300, 0x0001, 0x0003, 0x0000, 0x0201,
        0x0003, // 0014: array-data (6 units), 3 bytes 1 2 3
    ])
}

#[test]
fn sweep_yields_instructions_and_payloads_in_order() {
    let code = mixed_method();
    let items: Vec<Insn> = insns(&code).map(Result::unwrap).collect();
    let summary: Vec<(u32, Opcode, u32)> = items
        .iter()
        .map(|i| (i.at().0, i.opcode(), i.units()))
        .collect();
    assert_eq!(
        summary,
        [
            (0x00, Opcode::Const4, 1),
            (0x01, Opcode::PackedSwitch, 3),
            (0x04, Opcode::FillArrayData, 3),
            (0x07, Opcode::Nop, 1),
            (0x08, Opcode::PackedSwitchPayload, 8),
            (0x10, Opcode::ReturnVoid, 1),
            (0x11, Opcode::Nop, 1),
            (0x12, Opcode::Nop, 1),
            (0x13, Opcode::Nop, 1),
            (0x14, Opcode::FillArrayDataPayload, 6),
        ]
    );
    assert_eq!(items.last().unwrap().next(), Some(CodeUnit(0x1a)));
    assert_eq!(code.len(), 0x1a * 2);

    // The switch and the fill point at the payloads the sweep found.
    assert_eq!(items[1].payload_target(), Some(items[4].at()));
    assert_eq!(items[2].payload_target(), Some(items[9].at()));
    match Payload::of(&code, &items[4]).unwrap().unwrap() {
        Payload::PackedSwitch(p) => {
            assert_eq!(p.entries().collect::<Vec<_>>(), [(0, 3), (1, 4)]);
            let targets: Vec<_> = p
                .targets()
                .map(|t| items[1].at().offset_by(t).unwrap())
                .collect();
            assert_eq!(targets, [CodeUnit(4), CodeUnit(5)]);
        }
        other => panic!("{other:?}"),
    }
    match Payload::of(&code, &items[9]).unwrap().unwrap() {
        Payload::FillArrayData(a) => assert_eq!(a.data(), &[1, 2, 3]),
        other => panic!("{other:?}"),
    }

    let text: Vec<String> = items.iter().map(ToString::to_string).collect();
    assert_eq!(
        text,
        [
            "const/4 v0, #int 1 // #1",
            "packed-switch v0, 00000008 // +00000007",
            "fill-array-data v1, 00000014 // +00000010",
            "nop // spacer",
            "packed-switch-data (8 units)",
            "return-void",
            "nop // spacer",
            "nop // spacer",
            "nop // spacer",
            "array-data (6 units)",
        ]
    );
}

#[test]
fn real_instructions_skip_payloads_only() {
    let code = mixed_method();
    let real: Vec<Opcode> = real_insns(&code).map(|r| r.unwrap().opcode()).collect();
    assert_eq!(
        real,
        [
            Opcode::Const4,
            Opcode::PackedSwitch,
            Opcode::FillArrayData,
            Opcode::Nop,
            Opcode::ReturnVoid,
            Opcode::Nop,
            Opcode::Nop,
            Opcode::Nop,
        ]
    );
}

#[test]
fn sweep_stops_at_the_first_error_and_reports_it() {
    let mut code = mixed_method();
    code.truncate(0x18 * 2); // cut the array payload short
    let items: Vec<_> = insns(&code).collect();
    assert_eq!(items.len(), 10);
    assert!(items[..9].iter().all(Result::is_ok));
    assert_eq!(
        items[9],
        Err(Error::Truncated {
            at: CodeUnit(0x14),
            need: 6,
            have: 4
        })
    );
    let real: Vec<_> = real_insns(&code).collect();
    assert_eq!(real.len(), 9);
    assert!(real[8].is_err(), "errors are not filtered out");

    let items: Vec<_> = insns(&units(&[0x206e, 0x0001])).collect();
    assert_eq!(
        items,
        [Err(Error::Truncated {
            at: CodeUnit(0),
            need: 3,
            have: 2
        })]
    );

    let items: Vec<_> = insns(&units(&[0x000e, 0x606e, 0x0001, 0x0000])).collect();
    assert_eq!(items.len(), 2);
    assert_eq!(
        items[1],
        Err(Error::RegisterCount {
            at: CodeUnit(1),
            count: 6
        })
    );
}

#[test]
fn sweep_walks_unreachable_and_unused_bytes() {
    // return-void followed by junk: every byte decodes to something, so the sweep reaches
    // the end.
    let code = units(&[0x000e, 0x003e, 0xfff9, 0x1234, 0x0073]);
    let items: Vec<Insn> = insns(&code).map(Result::unwrap).collect();
    let ops: Vec<Opcode> = items.iter().map(|i| i.opcode()).collect();
    assert_eq!(
        ops,
        [
            Opcode::ReturnVoid,
            Opcode::Unused(0x3e),
            Opcode::Unused(0xf9),
            Opcode::IfLt,
        ]
    );
    // 0x1234 is opcode 0x34, if-lt v2, v1. Its branch offset swallowed 0x0073, which
    // would otherwise be unused-73.
    let if_lt = items[3];
    assert_eq!(if_lt.at(), CodeUnit(3));
    assert_eq!(if_lt.regs(), &[2, 1]);
    assert_eq!(if_lt.target(), 0x73);
    assert_eq!(if_lt.next(), Some(CodeUnit(5)));
    assert_eq!(if_lt.to_string(), "if-lt v2, v1, 0076 // +0073");
    assert_eq!(insns(&code).count(), 4);
}

#[test]
fn sweep_is_fused_and_positions_advance() {
    let code = units(&[0x1012, 0x000e]);
    let mut it = insns(&code);
    assert_eq!(it.position(), CodeUnit(0));
    assert_eq!(it.next().unwrap().unwrap().opcode(), Opcode::Const4);
    assert_eq!(it.position(), CodeUnit(1));
    assert_eq!(it.next().unwrap().unwrap().opcode(), Opcode::ReturnVoid);
    assert_eq!(it.position(), CodeUnit(2));
    assert!(it.next().is_none());
    assert!(it.next().is_none());
    assert_eq!(it.code(), &code);
    assert_eq!(insns(&[]).next(), None);
}
