//! Payload pseudo-instructions: sizing by the decoder, parsing, alignment and
//! truncation, for all three kinds.

// Tests: a failure to decode hand-built input is a test failure, so panicking is right.
#![allow(clippy::unwrap_used, clippy::indexing_slicing, clippy::panic)]

use dexrs_insn::{
    CodeUnit, Error, FILL_ARRAY_DATA_IDENT, FillArrayData, Flags, Format, Opcode,
    PACKED_SWITCH_IDENT, PackedSwitch, Payload, SPARSE_SWITCH_IDENT, SparseSwitch, decode,
};

/// Little-endian bytes of the given code units.
fn units(units: &[u16]) -> Vec<u8> {
    units.iter().flat_map(|u| u.to_le_bytes()).collect()
}

/// The code units of a packed-switch payload.
fn packed(first_key: i32, targets: &[i32]) -> Vec<u16> {
    let mut out = vec![PACKED_SWITCH_IDENT, u16::try_from(targets.len()).unwrap()];
    out.extend(halves(first_key));
    out.extend(targets.iter().flat_map(|t| halves(*t)));
    out
}

/// The code units of a sparse-switch payload.
fn sparse(entries: &[(i32, i32)]) -> Vec<u16> {
    let mut out = vec![SPARSE_SWITCH_IDENT, u16::try_from(entries.len()).unwrap()];
    out.extend(entries.iter().flat_map(|(k, _)| halves(*k)));
    out.extend(entries.iter().flat_map(|(_, t)| halves(*t)));
    out
}

/// The code units of a fill-array-data payload with `data` split into `width`-byte
/// elements, padded to a whole unit.
fn array(width: u16, data: &[u8]) -> Vec<u16> {
    let count = u32::try_from(data.len() / usize::from(width)).unwrap();
    let [lo, hi] = halves(i32::from_ne_bytes(count.to_ne_bytes()));
    let mut out = vec![FILL_ARRAY_DATA_IDENT, width, lo, hi];
    let mut bytes = data.to_vec();
    if bytes.len() % 2 == 1 {
        bytes.push(0);
    }
    out.extend(
        bytes
            .chunks_exact(2)
            .map(|c| u16::from_le_bytes([c[0], c[1]])),
    );
    out
}

/// A 32-bit value as its low and high code units.
fn halves(v: i32) -> [u16; 2] {
    let [b0, b1, b2, b3] = v.to_le_bytes();
    [u16::from_le_bytes([b0, b1]), u16::from_le_bytes([b2, b3])]
}

#[test]
fn packed_switch_payload_with_negative_first_key() {
    let code = units(&packed(-5, &[0x10, -0x20, 0x30]));
    let insn = decode(&code, CodeUnit(0)).unwrap();
    assert_eq!(insn.opcode(), Opcode::PackedSwitchPayload);
    assert_eq!(insn.format(), Format::Payload);
    assert_eq!(insn.raw_opcode(), 0x00);
    assert_eq!(insn.units(), 3 * 2 + 4);
    assert_eq!(insn.flags(), Flags::ODD);
    assert!(insn.is_payload());
    assert!(insn.regs().is_empty());
    assert_eq!(insn.to_string(), "packed-switch-data (10 units)");
    let p = PackedSwitch::parse(&code, CodeUnit(0)).unwrap();
    assert_eq!(p.at(), CodeUnit(0));
    assert_eq!(p.units(), insn.units());
    assert_eq!(p.first_key(), -5);
    assert_eq!(p.len(), 3);
    assert_eq!(p.keys().collect::<Vec<_>>(), [-5, -4, -3]);
    assert_eq!(p.targets().collect::<Vec<_>>(), [0x10, -0x20, 0x30]);
    assert_eq!(
        p.entries().collect::<Vec<_>>(),
        [(-5, 0x10), (-4, -0x20), (-3, 0x30)]
    );
    assert_eq!(
        Payload::parse(&code, CodeUnit(0)),
        Ok(Payload::PackedSwitch(p))
    );
    assert_eq!(
        Payload::of(&code, &insn),
        Some(Ok(Payload::PackedSwitch(p)))
    );
}

#[test]
fn sparse_switch_payload() {
    let entries = [(-100, 8), (0, -4), (7, 0x7fff_ffff), (i32::MAX, i32::MIN)];
    let code = units(&sparse(&entries));
    let insn = decode(&code, CodeUnit(0)).unwrap();
    assert_eq!(insn.opcode(), Opcode::SparseSwitchPayload);
    assert_eq!(insn.units(), 4 * 4 + 2);
    assert_eq!(insn.to_string(), "sparse-switch-data (18 units)");
    let s = SparseSwitch::parse(&code, CodeUnit(0)).unwrap();
    assert_eq!(s.units(), 18);
    assert_eq!(s.len(), 4);
    assert_eq!(s.keys().collect::<Vec<_>>(), [-100, 0, 7, i32::MAX]);
    assert_eq!(
        s.targets().collect::<Vec<_>>(),
        [8, -4, 0x7fff_ffff, i32::MIN]
    );
    assert_eq!(s.entries().collect::<Vec<_>>(), entries);
    assert!(s.keys_are_sorted());
    assert_eq!(s.entry(3), Some((i32::MAX, i32::MIN)));
    assert_eq!(
        Payload::parse(&code, CodeUnit(0)),
        Ok(Payload::SparseSwitch(s))
    );
}

#[test]
fn fill_array_data_payload_every_width_and_odd_count() {
    let cases: [(u16, &[u8]); 6] = [
        (1, &[1, 2, 3]),
        (1, &[1, 2, 3, 4]),
        (2, &[1, 0, 2, 0, 3, 0]),
        (4, &[1, 0, 0, 0, 2, 0, 0, 0, 3, 0, 0, 0]),
        (
            8,
            &[
                1, 0, 0, 0, 0, 0, 0, 0, 2, 0, 0, 0, 0, 0, 0, 0, 3, 0, 0, 0, 0, 0, 0, 0,
            ],
        ),
        (8, &[0xff; 8]),
    ];
    for (width, data) in cases {
        let count = data.len() / usize::from(width);
        let code = units(&array(width, data));
        let expected_units = u32::try_from(data.len().div_ceil(2) + 4).unwrap();
        let insn = decode(&code, CodeUnit(0)).unwrap();
        assert_eq!(insn.opcode(), Opcode::FillArrayDataPayload, "width {width}");
        assert_eq!(insn.units(), expected_units, "width {width}");
        assert_eq!(
            insn.to_string(),
            format!("array-data ({expected_units} units)")
        );
        let a = FillArrayData::parse(&code, CodeUnit(0)).unwrap();
        assert_eq!(a.units(), expected_units);
        assert_eq!(a.element_width(), width);
        assert_eq!(usize::try_from(a.element_count()).unwrap(), count);
        assert_eq!(a.data(), data);
        let elements: Vec<&[u8]> = a.elements().collect();
        assert_eq!(elements.len(), count);
        assert_eq!(
            elements,
            data.chunks_exact(usize::from(width)).collect::<Vec<_>>()
        );
        assert_eq!(
            Payload::parse(&code, CodeUnit(0)),
            Ok(Payload::FillArrayData(a))
        );
    }
    // Width 4, 12 elements 1, 2, ..., 12.
    // dexdump: 0003 0400 0c00 0000 0100 0000 0200 ... |0026: array-data (28 units)
    let data: Vec<u8> = (1..=12i32).flat_map(i32::to_le_bytes).collect();
    let code = units(&array(4, &data));
    let insn = decode(&code, CodeUnit(0)).unwrap();
    assert_eq!(insn.units(), 28);
    assert_eq!(insn.to_string(), "array-data (28 units)");
    let a = FillArrayData::parse(&code, CodeUnit(0)).unwrap();
    assert_eq!(a.element_count(), 12);
    let values: Vec<i32> = a
        .elements()
        .map(|e| i32::from_le_bytes(e.try_into().unwrap()))
        .collect();
    assert_eq!(values, (1..=12).collect::<Vec<_>>());
}

#[test]
fn payloads_must_be_four_byte_aligned() {
    let mut code = vec![0x0000u16];
    code.extend(packed(0, &[1]));
    let bytes = units(&code);
    // The decoder sizes an unaligned payload so a sweep can step over it...
    let insn = decode(&bytes, CodeUnit(1)).unwrap();
    assert_eq!(insn.opcode(), Opcode::PackedSwitchPayload);
    assert_eq!(insn.units(), 6);
    // ...but the parsers reject it, as the format requires 4-byte alignment.
    assert_eq!(
        PackedSwitch::parse(&bytes, CodeUnit(1)),
        Err(Error::UnalignedPayload { at: CodeUnit(1) })
    );
    assert_eq!(
        Payload::parse(&bytes, CodeUnit(1)),
        Err(Error::UnalignedPayload { at: CodeUnit(1) })
    );
    let mut code = vec![0x0000u16, 0x0000];
    code.extend(sparse(&[(1, 2)]));
    let bytes = units(&code);
    assert!(SparseSwitch::parse(&bytes, CodeUnit(2)).is_ok());
    let mut code = vec![0x0000u16];
    code.extend(array(1, &[7]));
    let bytes = units(&code);
    assert_eq!(
        FillArrayData::parse(&bytes, CodeUnit(1)),
        Err(Error::UnalignedPayload { at: CodeUnit(1) })
    );
}

#[test]
fn truncated_payloads_in_every_kind() {
    let full = [
        packed(1, &[2, 3]),
        sparse(&[(1, 2), (3, 4)]),
        array(2, &[1, 2, 3, 4, 5, 6]),
    ];
    for code in full {
        let need = u32::try_from(code.len()).unwrap();
        assert_eq!(decode(&units(&code), CodeUnit(0)).unwrap().units(), need);
        for keep in 1..code.len() {
            let have = u32::try_from(keep).unwrap();
            let header = match code[0] {
                FILL_ARRAY_DATA_IDENT => 4,
                _ => 2,
            };
            let expected = Error::Truncated {
                at: CodeUnit(0),
                need: if keep < header {
                    u32::try_from(header).unwrap()
                } else {
                    need
                },
                have,
            };
            let bytes = units(&code[..keep]);
            assert_eq!(
                decode(&bytes, CodeUnit(0)),
                Err(expected),
                "{code:04x?} cut to {keep}"
            );
            assert_eq!(
                Payload::parse(&bytes, CodeUnit(0)),
                Err(expected),
                "{code:04x?} cut to {keep}"
            );
        }
    }
}

#[test]
fn wrong_and_missing_payload_identifiers() {
    let code = units(&packed(0, &[]));
    assert_eq!(
        SparseSwitch::parse(&code, CodeUnit(0)),
        Err(Error::WrongPayload {
            at: CodeUnit(0),
            expected: SPARSE_SWITCH_IDENT,
            found: PACKED_SWITCH_IDENT
        })
    );
    assert_eq!(
        FillArrayData::parse(&code, CodeUnit(0)),
        Err(Error::WrongPayload {
            at: CodeUnit(0),
            expected: FILL_ARRAY_DATA_IDENT,
            found: PACKED_SWITCH_IDENT
        })
    );
    let code = units(&[0x000e, 0x0000]);
    assert_eq!(
        PackedSwitch::parse(&code, CodeUnit(0)),
        Err(Error::WrongPayload {
            at: CodeUnit(0),
            expected: PACKED_SWITCH_IDENT,
            found: 0x000e
        })
    );
    assert_eq!(
        Payload::parse(&code, CodeUnit(0)),
        Err(Error::NotAPayload {
            at: CodeUnit(0),
            found: 0x000e
        })
    );
    assert_eq!(
        Payload::parse(&code, CodeUnit(2)),
        Err(Error::OffsetOutOfBounds {
            at: CodeUnit(2),
            len: 2
        })
    );
    assert_eq!(
        Payload::parse(&[], CodeUnit(0)),
        Err(Error::OffsetOutOfBounds {
            at: CodeUnit(0),
            len: 0
        })
    );
    let nop = decode(&code, CodeUnit(0)).unwrap();
    assert_eq!(Payload::of(&code, &nop), None);
}

#[test]
fn hostile_fill_array_data_header_is_an_error_not_an_allocation() {
    let code = units(&[FILL_ARRAY_DATA_IDENT, 0xffff, 0xffff, 0xffff]);
    let expected = Error::PayloadTooLarge {
        at: CodeUnit(0),
        element_width: 0xffff,
        element_count: 0xffff_ffff,
    };
    assert_eq!(decode(&code, CodeUnit(0)), Err(expected));
    assert_eq!(FillArrayData::parse(&code, CodeUnit(0)), Err(expected));
    // Fits u32 but not the code: a plain truncation.
    let code = units(&[FILL_ARRAY_DATA_IDENT, 0x0004, 0x0000, 0x0001]);
    let expected = Error::Truncated {
        at: CodeUnit(0),
        need: 0x0002_0004,
        have: 4,
    };
    assert_eq!(decode(&code, CodeUnit(0)), Err(expected));
    assert_eq!(FillArrayData::parse(&code, CodeUnit(0)), Err(expected));
    // A huge packed switch is bounded by its 16-bit size.
    let code = units(&[PACKED_SWITCH_IDENT, 0xffff, 0, 0]);
    assert_eq!(
        decode(&code, CodeUnit(0)),
        Err(Error::Truncated {
            at: CodeUnit(0),
            need: 0xffff * 2 + 4,
            have: 4
        })
    );
    let code = units(&[SPARSE_SWITCH_IDENT, 0xffff]);
    assert_eq!(
        decode(&code, CodeUnit(0)),
        Err(Error::Truncated {
            at: CodeUnit(0),
            need: 0xffff * 4 + 2,
            have: 2
        })
    );
}

#[test]
fn switch_targets_resolve_relative_to_the_switch_instruction() {
    // 0000: packed-switch v0, +4 ; 0003: nop ; 0004: payload (first_key 1: +8, -3)
    let mut code = vec![0x002b, 0x0004, 0x0000, 0x0000];
    code.extend(packed(1, &[8, -3]));
    let bytes = units(&code);
    let switch = decode(&bytes, CodeUnit(0)).unwrap();
    let target = switch.payload_target().unwrap();
    assert_eq!(target, CodeUnit(4));
    let p = PackedSwitch::parse(&bytes, target).unwrap();
    let resolved: Vec<_> = p
        .entries()
        .map(|(k, t)| (k, switch.at().offset_by(t)))
        .collect();
    assert_eq!(resolved, [(1, Some(CodeUnit(8))), (2, None)]);
}
