//! The instruction stream of a code item as baksmali sees it.
//!
//! The sweep decodes with [`dexrs_insn::decode`] and then follows dexlib2
//! where its opcode table differs from the runtime's. dexlib2 opens a DEX
//! file with the opcodes of the ART version that matches the file version,
//! so:
//!
//! - a first code unit whose low byte is `0x00` and whose high byte is not
//!   `0x00` to `0x03` (a `nop` with stray high bits, which the runtime
//!   ignores) is an unknown instruction of one unit;
//! - an opcode byte that no version defines, and an opcode newer than the
//!   file (`invoke-polymorphic` and `invoke-custom` before 038,
//!   `const-method-handle` and `const-method-type` before 039, see
//!   [`dexrs_insn::Opcode::min_dex_version`]), is an unknown instruction of
//!   one unit;
//! - `0x73` is `return-void-no-barrier` and `0xe3` to `0xf2` are the
//!   quickened field and invoke instructions, which exist only in optimized
//!   files and are decoded here with their own formats (`22cs`, `35ms`,
//!   `3rms`).
//!
//! baksmali prints an unknown instruction as a comment followed by `nop`,
//! and an optimized one commented out followed by `nop`.
//!
//! The payload readers here, unlike [`dexrs_insn::Payload`], accept a
//! payload at any position: dexlib2 does not check the alignment either.

use dexrs_insn::{CodeUnit, Insn, Opcode, decode};

use crate::error::{Error, Result};

/// The format of an optimized-only instruction.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum OdexFormat {
    /// `return-void-no-barrier`: no operands.
    F10x,
    /// `op vA, vB, field@CCCC`.
    F22cs,
    /// `op {vC .. vG}, vtable@BBBB`.
    F35ms,
    /// `op {vCCCC .. vNNNN}, vtable@BBBB`.
    F3rms,
}

/// An instruction that exists only in optimized files.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct OdexInsn {
    /// The opcode byte.
    pub byte: u8,
    /// The mnemonic.
    pub name: &'static str,
    /// The operand layout.
    pub format: OdexFormat,
    /// The registers of `22cs` (`vA`, `vB`) and `35ms` (in argument order).
    pub regs: [u16; 5],
    /// How many entries of `regs` are used, or the length of the range of
    /// `3rms`.
    pub count: u8,
    /// The first register of `3rms`.
    pub first: u16,
    /// The field offset of `22cs` or the vtable index of `35ms` and `3rms`.
    pub index: u16,
}

/// What one instruction of the stream is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Op {
    /// An instruction or payload the runtime defines for this file version.
    Insn(Insn),
    /// An instruction dexlib2 does not know: the first code unit's low
    /// byte, or the whole unit when the low byte is zero.
    Unknown(u16),
    /// An optimized-only instruction.
    Odex(OdexInsn),
}

/// One instruction of the stream.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Ins {
    /// Where it starts, in code units.
    pub at: u32,
    /// Its size in code units.
    pub units: u32,
    /// What it is.
    pub op: Op,
}

impl Ins {
    /// The opcode value dexlib2 gives the instruction: the opcode byte, the
    /// payload identifier (`0x100`, `0x200`, `0x300`) for a payload, and
    /// `0` (`nop`) for an unknown instruction.
    pub(crate) fn opcode_value(&self) -> u16 {
        match self.op {
            Op::Insn(insn) => insn
                .opcode()
                .payload_ident()
                .unwrap_or_else(|| u16::from(insn.opcode().byte())),
            Op::Unknown(_) => 0,
            Op::Odex(o) => u16::from(o.byte),
        }
    }

    /// The decoded instruction, when the runtime defines it.
    pub(crate) const fn insn(&self) -> Option<Insn> {
        match self.op {
            Op::Insn(insn) => Some(insn),
            _ => None,
        }
    }

    /// Whether dexlib2 sees a `nop`: a real one or an unknown instruction.
    pub(crate) fn is_nop(&self) -> bool {
        match self.op {
            Op::Insn(insn) => insn.opcode() == Opcode::Nop,
            Op::Unknown(_) => true,
            Op::Odex(_) => false,
        }
    }

    /// Whether this is a payload of the given pseudo-opcode.
    pub(crate) fn is_payload(&self, kind: Opcode) -> bool {
        matches!(self.op, Op::Insn(insn) if insn.opcode() == kind)
    }
}

/// The code unit at `at`, if inside `code`.
pub(crate) fn unit(code: &[u8], at: u32) -> Option<u16> {
    let i = usize::try_from(at).ok()?.checked_mul(2)?;
    let b = code.get(i..i.checked_add(2)?)?;
    Some(u16::from_le_bytes([*b.first()?, *b.get(1)?]))
}

/// The mnemonic and format of an optimized-only opcode byte, as dexlib2's
/// ART opcode table has them.
const fn odex_opcode(byte: u8) -> Option<(&'static str, OdexFormat)> {
    use OdexFormat::{F3rms, F10x, F22cs, F35ms};
    Some(match byte {
        0x73 => ("return-void-no-barrier", F10x),
        0xe3 => ("iget-quick", F22cs),
        0xe4 => ("iget-wide-quick", F22cs),
        0xe5 => ("iget-object-quick", F22cs),
        0xe6 => ("iput-quick", F22cs),
        0xe7 => ("iput-wide-quick", F22cs),
        0xe8 => ("iput-object-quick", F22cs),
        0xe9 => ("invoke-virtual-quick", F35ms),
        0xea => ("invoke-virtual-quick/range", F3rms),
        0xeb => ("iput-boolean-quick", F22cs),
        0xec => ("iput-byte-quick", F22cs),
        0xed => ("iput-char-quick", F22cs),
        0xee => ("iput-short-quick", F22cs),
        0xef => ("iget-boolean-quick", F22cs),
        0xf0 => ("iget-byte-quick", F22cs),
        0xf1 => ("iget-char-quick", F22cs),
        0xf2 => ("iget-short-quick", F22cs),
        _ => return None,
    })
}

const fn nib(v: u16, shift: u32) -> u16 {
    (v >> shift) & 0xf
}

/// Decodes the optimized-only instruction at `at`, whose first unit is
/// `first`.
fn decode_odex(
    code: &[u8],
    at: u32,
    first: u16,
    len: u32,
) -> std::result::Result<Ins, dexrs_insn::Error> {
    let byte = (first & 0xff) as u8;
    let Some((name, format)) = odex_opcode(byte) else {
        return Ok(Ins {
            at,
            units: 1,
            op: Op::Unknown(u16::from(byte)),
        });
    };
    let units: u32 = match format {
        OdexFormat::F10x => 1,
        OdexFormat::F22cs => 2,
        OdexFormat::F35ms | OdexFormat::F3rms => 3,
    };
    let have = len.saturating_sub(at);
    if units > have {
        return Err(dexrs_insn::Error::Truncated {
            at: CodeUnit(at),
            need: units,
            have,
        });
    }
    let u1 = unit(code, at + 1).unwrap_or(0);
    let u2 = unit(code, at + 2).unwrap_or(0);
    let mut insn = OdexInsn {
        byte,
        name,
        format,
        regs: [0; 5],
        count: 0,
        first: 0,
        index: 0,
    };
    match format {
        OdexFormat::F10x => {}
        OdexFormat::F22cs => {
            insn.regs = [nib(first, 8), nib(first, 12), 0, 0, 0];
            insn.count = 2;
            insn.index = u1;
        }
        OdexFormat::F35ms => {
            insn.regs = [
                nib(u2, 0),
                nib(u2, 4),
                nib(u2, 8),
                nib(u2, 12),
                nib(first, 8),
            ];
            insn.count = nib(first, 12) as u8;
            insn.index = u1;
        }
        OdexFormat::F3rms => {
            insn.count = (first >> 8) as u8;
            insn.first = u2;
            insn.index = u1;
        }
    }
    Ok(Ins {
        at,
        units,
        op: Op::Odex(insn),
    })
}

/// Decodes the instruction at `at` of `code` (whose length is `len` units)
/// as dexlib2 does for a file of `version` (the number in the magic).
pub(crate) fn decode_at(
    code: &[u8],
    at: u32,
    len: u32,
    version: u32,
) -> std::result::Result<Ins, dexrs_insn::Error> {
    let first = unit(code, at).ok_or(dexrs_insn::Error::OffsetOutOfBounds {
        at: CodeUnit(at),
        len,
    })?;
    let low = (first & 0xff) as u8;
    if low == 0 && first >> 8 > 3 {
        return Ok(Ins {
            at,
            units: 1,
            op: Op::Unknown(first),
        });
    }
    if low == 0x73 || (0xe3..=0xf2).contains(&low) {
        return decode_odex(code, at, first, len);
    }
    let insn = decode(code, CodeUnit(at))?;
    let known = insn
        .opcode()
        .min_dex_version()
        .is_some_and(|min| u32::from(min) <= version);
    if !known {
        return Ok(Ins {
            at,
            units: 1,
            op: Op::Unknown(u16::from(low)),
        });
    }
    Ok(Ins {
        at,
        units: insn.units(),
        op: Op::Insn(insn),
    })
}

/// Sweeps `code` from the first unit to the end into `out`, as dexlib2
/// lists a method's instructions. A truncated instruction ends the sweep
/// with an error, as it does for dexlib2.
pub(crate) fn sweep(
    code: &[u8],
    version: u32,
    code_off: dexrs_format::Offset,
    out: &mut Vec<Ins>,
) -> Result<()> {
    out.clear();
    let len = u32::try_from(code.len() / 2).unwrap_or(u32::MAX);
    let mut at = 0u32;
    while at < len {
        let ins = decode_at(code, at, len, version).map_err(|source| Error::Insn {
            code: code_off,
            source,
        })?;
        out.push(ins);
        at = at.checked_add(ins.units).ok_or(Error::Malformed {
            at: code_off,
            what: "instruction stream overflows",
        })?;
    }
    Ok(())
}

/// Reads a little-endian `i32` from two code units at `at` and `at + 1`.
fn read_i32(code: &[u8], at: u32) -> Option<i32> {
    let lo = unit(code, at)?;
    let hi = unit(code, at.checked_add(1)?)?;
    Some(i32::from(lo) | (i32::from(hi) << 16))
}

/// A `packed-switch-payload`, read at any position.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Packed<'a> {
    code: &'a [u8],
    at: u32,
    /// The number of targets.
    pub len: u32,
    /// The first key.
    pub first_key: i32,
}

impl<'a> Packed<'a> {
    /// Reads the payload at `at`; the sweep has checked that it fits.
    pub(crate) fn read(code: &'a [u8], at: u32) -> Option<Self> {
        Some(Self {
            code,
            at,
            len: u32::from(unit(code, at.checked_add(1)?)?),
            first_key: read_i32(code, at.checked_add(2)?)?,
        })
    }

    /// Target `i`, relative to the switch.
    pub(crate) fn target(&self, i: u32) -> Option<i32> {
        read_i32(
            self.code,
            self.at.checked_add(4)?.checked_add(i.checked_mul(2)?)?,
        )
    }
}

/// A `sparse-switch-payload`, read at any position.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Sparse<'a> {
    code: &'a [u8],
    at: u32,
    /// The number of entries.
    pub len: u32,
}

impl<'a> Sparse<'a> {
    /// Reads the payload at `at`; the sweep has checked that it fits.
    pub(crate) fn read(code: &'a [u8], at: u32) -> Option<Self> {
        Some(Self {
            code,
            at,
            len: u32::from(unit(code, at.checked_add(1)?)?),
        })
    }

    /// Entry `i`: its key and its target relative to the switch.
    pub(crate) fn entry(&self, i: u32) -> Option<(i32, i32)> {
        let keys = self.at.checked_add(2)?;
        let key = read_i32(self.code, keys.checked_add(i.checked_mul(2)?)?)?;
        let targets = keys.checked_add(self.len.checked_mul(2)?)?;
        let target = read_i32(self.code, targets.checked_add(i.checked_mul(2)?)?)?;
        Some((key, target))
    }
}

/// A `fill-array-data-payload`, read at any position.
#[derive(Clone, Copy, Debug)]
pub(crate) struct ArrayData<'a> {
    data: &'a [u8],
    /// The element width in bytes.
    pub width: u16,
    /// The number of elements.
    pub count: u32,
}

impl<'a> ArrayData<'a> {
    /// Reads the payload at `at`; the sweep has checked that it fits.
    pub(crate) fn read(code: &'a [u8], at: u32) -> Option<Self> {
        let width = unit(code, at.checked_add(1)?)?;
        let count = read_i32(code, at.checked_add(2)?)? as u32;
        let start = usize::try_from(at.checked_add(4)?).ok()?.checked_mul(2)?;
        let len = usize::from(width).checked_mul(usize::try_from(count).ok()?)?;
        let data = code.get(start..start.checked_add(len)?)?;
        Some(Self { data, width, count })
    }

    /// The bytes of each element.
    pub(crate) fn raw_elements(&self) -> impl Iterator<Item = &'a [u8]> {
        self.data.chunks(usize::from(self.width).max(1))
    }

    /// Element `i`, sign-extended from its width of 1, 2, 4 or 8 bytes.
    pub(crate) fn element(&self, index: u32) -> Option<i64> {
        let width = usize::from(self.width);
        let start = usize::try_from(index).ok()?.checked_mul(width)?;
        let bytes = self.data.get(start..start.checked_add(width)?)?;
        Some(match width {
            1 => i64::from(i8::from_le_bytes(bytes.try_into().ok()?)),
            2 => i64::from(i16::from_le_bytes(bytes.try_into().ok()?)),
            4 => i64::from(i32::from_le_bytes(bytes.try_into().ok()?)),
            8 => i64::from_le_bytes(bytes.try_into().ok()?),
            _ => return None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn code(units: &[u16]) -> Vec<u8> {
        units.iter().flat_map(|u| u.to_le_bytes()).collect()
    }

    fn ops(units: &[u16], version: u32) -> Vec<(u32, u32, Op)> {
        let bytes = code(units);
        let mut out = Vec::new();
        sweep(&bytes, version, dexrs_format::Offset(0), &mut out).unwrap();
        out.into_iter().map(|i| (i.at, i.units, i.op)).collect()
    }

    #[test]
    fn unknown_opcodes_take_one_unit() {
        // unused-3e, a nop with a stray high byte, then return-void.
        let got = ops(&[0x003e, 0x0400, 0x000e], 35);
        assert_eq!(got[0], (0, 1, Op::Unknown(0x3e)));
        assert_eq!(got[1], (1, 1, Op::Unknown(0x0400)));
        assert!(matches!(got[2], (2, 1, Op::Insn(i)) if i.opcode() == Opcode::ReturnVoid));
    }

    #[test]
    fn newer_opcodes_are_unknown_in_older_files() {
        // const-method-type v0, proto@1 then return-void: unknown in 038,
        // known in 039.
        let units = [0x00ff, 0x0001, 0x000e];
        let old = ops(&units, 38);
        assert_eq!(old[0], (0, 1, Op::Unknown(0xff)));
        assert_eq!(old.len(), 3);
        let new = ops(&units, 39);
        assert!(matches!(new[0], (0, 2, Op::Insn(i)) if i.opcode() == Opcode::ConstMethodType));
        assert_eq!(new.len(), 2);
        // invoke-custom {}, call_site@0 is 3 units from 038 on.
        let units = [0x00fc, 0x0000, 0x0000, 0x000e];
        assert_eq!(ops(&units, 37)[0], (0, 1, Op::Unknown(0xfc)));
        assert!(matches!(ops(&units, 38)[0], (0, 3, Op::Insn(_))));
    }

    #[test]
    fn optimized_opcodes_have_their_formats() {
        // iget-quick v1, v2, field@0x10; invoke-virtual-quick {v3, v4},
        // vtable@5; invoke-virtual-quick/range {v6 .. v8}, vtable@7;
        // return-void-no-barrier.
        let got = ops(
            &[
                0x21e3, 0x0010, 0x20e9, 0x0005, 0x0043, 0x03ea, 0x0007, 0x0006, 0x0073,
            ],
            35,
        );
        let Op::Odex(a) = got[0].2 else { panic!() };
        assert_eq!(
            (a.name, a.format, a.regs[0], a.regs[1], a.index),
            ("iget-quick", OdexFormat::F22cs, 1, 2, 0x10)
        );
        let Op::Odex(b) = got[1].2 else { panic!() };
        assert_eq!(
            (b.format, b.count, b.regs[0], b.regs[1], b.index),
            (OdexFormat::F35ms, 2, 3, 4, 5)
        );
        let Op::Odex(c) = got[2].2 else { panic!() };
        assert_eq!(
            (c.format, c.count, c.first, c.index),
            (OdexFormat::F3rms, 3, 6, 7)
        );
        let Op::Odex(d) = got[3].2 else { panic!() };
        assert_eq!(
            (d.name, got[3].0, got[3].1),
            ("return-void-no-barrier", 8, 1)
        );
        // Truncated quick instructions are errors.
        let bytes = code(&[0x21e3]);
        let mut out = Vec::new();
        assert!(matches!(
            sweep(&bytes, 35, dexrs_format::Offset(0), &mut out),
            Err(Error::Insn { .. })
        ));
    }

    #[test]
    fn payloads_read_at_any_position() {
        // A packed-switch payload at the odd unit 1, after a nop.
        let bytes = code(&[0x0000, 0x0100, 2, 5, 0, 7, 0, 0xfff7, 0xffff]);
        let p = Packed::read(&bytes, 1).unwrap();
        assert_eq!(
            (p.len, p.first_key, p.target(0), p.target(1), p.target(2)),
            (2, 5, Some(7), Some(-9), None)
        );
        let bytes = code(&[0x0200, 2, 1, 0, 0x100, 0, 9, 0, 0xfffe, 0xffff]);
        let s = Sparse::read(&bytes, 0).unwrap();
        assert_eq!(
            (s.len, s.entry(0), s.entry(1), s.entry(2)),
            (2, Some((1, 9)), Some((0x100, -2)), None)
        );
        let bytes = code(&[0x0300, 2, 3, 0, 0x8001, 0x7fff, 0xffff, 0]);
        let a = ArrayData::read(&bytes, 0).unwrap();
        assert_eq!(
            (
                a.width,
                a.count,
                a.element(0),
                a.element(1),
                a.element(2),
                a.element(3)
            ),
            (2, 3, Some(-32767), Some(0x7fff), Some(-1), None)
        );
    }
}
