//! The decoded instruction and the decoder.

use core::fmt;

use crate::bytes;
use crate::error::{Error, Result};
use crate::flags::Flags;
use crate::format::Format;
use crate::opcode::{Opcode, RefKind};

/// A position inside a code item, counted in 16-bit code units from its first
/// instruction.
///
/// This is the one code-unit type of the workspace: `dexrs-format` re-exports it for try
/// ranges, handler addresses and debug-info addresses, so positions from the file format
/// and from the decoder are the same type. `Display` prints four or more lower-case hex
/// digits, as `dexdump` and the IR printer show positions; `Debug` prints
/// `CodeUnit(0x0004)`.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct CodeUnit(pub u32);

impl CodeUnit {
    /// The position as an index into the code viewed as code units.
    #[must_use]
    pub const fn as_usize(self) -> usize {
        self.0 as usize
    }

    /// The byte offset of this code unit from the start of the code, `None` if it does
    /// not fit a `usize`.
    #[must_use]
    pub const fn byte_offset(self) -> Option<usize> {
        (self.0 as usize).checked_mul(2)
    }

    /// This position advanced by `units` code units, `None` on overflow.
    #[must_use]
    pub const fn checked_add(self, units: u32) -> Option<CodeUnit> {
        match self.0.checked_add(units) {
            Some(unit) => Some(CodeUnit(unit)),
            None => None,
        }
    }

    /// This position moved by the signed offset `rel`, `None` when the result is not
    /// a valid (non-negative, 32-bit) position.
    #[must_use]
    pub fn offset_by(self, rel: i32) -> Option<CodeUnit> {
        // Both operands fit i64 with room to spare, so the sum cannot overflow.
        u32::try_from(i64::from(self.0) + i64::from(rel))
            .ok()
            .map(CodeUnit)
    }
}

impl fmt::Debug for CodeUnit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "CodeUnit({:#06x})", self.0)
    }
}

impl fmt::Display for CodeUnit {
    /// Four or more lower-case hex digits, as `dexdump` prints positions.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:04x}", self.0)
    }
}

/// The length of `code` in code units, or an error when it exceeds what a code item can
/// hold. A trailing odd byte is not counted.
pub(crate) fn code_units(code: &[u8]) -> Result<u32> {
    u32::try_from(code.len() / 2).map_err(|_| Error::CodeTooLarge { bytes: code.len() })
}

/// The largest number of registers an instruction names inline (formats `35c`, `45cc`).
pub const MAX_INLINE_REGS: usize = 5;

/// One decoded instruction: a fixed-size `Copy` value with no heap data.
///
/// Every operand the format defines is available through an accessor; an accessor that
/// does not apply to the instruction's format returns `None`, an empty slice or `0` as
/// its documentation says. Payload pseudo-instructions decode to an `Insn` that carries
/// only its position, opcode and size; their contents are read with
/// [`Payload`](crate::Payload), [`PackedSwitch`](crate::PackedSwitch),
/// [`SparseSwitch`](crate::SparseSwitch) and [`FillArrayData`](crate::FillArrayData).
///
/// # Text
///
/// `Display` prints the instruction part of a `dexdump -d` line without the resolved
/// symbol, because this crate has no string or type tables. Where `dexdump` writes
/// `"hello" // string@000d`, an `Insn` writes `string@000d`, and `invoke-polymorphic`
/// ends in `method@BBBB, proto@HHHH`. The rest matches `dexdump` character for
/// character:
///
/// - mnemonics and register lists;
/// - the `// #..` hex comment of a literal, one byte wide for `11n` and `22b` and two
///   bytes wide for `21s`, `21h` and `22s`;
/// - branch targets as `TTTT // +OOOO`, with the target computed by wrapping 32-bit
///   addition;
/// - payload offsets as `TTTTTTTT // +OOOOOOOO` and `goto/32` as `#OOOOOOOO`;
/// - `31i` and `51l` literals as C's `%g` of the bits read as `float` or `double`;
/// - `nop // spacer`, and `packed-switch-data (N units)`, `sparse-switch-data (N units)`
///   or `array-data (N units)` for a payload.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Insn {
    at: CodeUnit,
    units: u32,
    opcode: Opcode,
    format: Format,
    raw_opcode: u8,
    reg_count: u8,
    regs: [u16; MAX_INLINE_REGS],
    range_first: u16,
    idx: u32,
    idx2: u32,
    target: i32,
    literal: i64,
}

impl Insn {
    const fn new(at: CodeUnit, units: u32, opcode: Opcode, raw_opcode: u8) -> Insn {
        Insn {
            at,
            units,
            opcode,
            format: opcode.format(),
            raw_opcode,
            reg_count: 0,
            regs: [0; MAX_INLINE_REGS],
            range_first: 0,
            idx: 0,
            idx2: 0,
            target: 0,
            literal: 0,
        }
    }

    /// Appends an inline register; the decoder never appends more than five.
    fn push_reg(&mut self, reg: u16) {
        if let Some(slot) = self.regs.get_mut(usize::from(self.reg_count)) {
            *slot = reg;
            self.reg_count += 1;
        }
    }

    /// The opcode.
    pub const fn opcode(self) -> Opcode {
        self.opcode
    }

    /// The low byte of the first code unit: the opcode byte as it is in the file. For an
    /// unused opcode this is the undefined byte; for a payload it is `0x00`.
    pub const fn raw_opcode(self) -> u8 {
        self.raw_opcode
    }

    /// The instruction format.
    pub const fn format(self) -> Format {
        self.format
    }

    /// The mnemonic, see [`Opcode::name`].
    pub const fn name(self) -> &'static str {
        self.opcode.name()
    }

    /// The semantic flags of the opcode, see [`Opcode::flags`].
    pub const fn flags(self) -> Flags {
        self.opcode.flags()
    }

    /// Where the instruction starts.
    pub const fn at(self) -> CodeUnit {
        self.at
    }

    /// The size in code units. For a payload this is computed from its header, so a
    /// linear sweep can step over it.
    pub const fn units(self) -> u32 {
        self.units
    }

    /// The position of the next instruction in sequence, `None` if it does not fit a
    /// `u32` (which cannot happen for an instruction decoded from a code item).
    pub const fn next(self) -> Option<CodeUnit> {
        self.at.checked_add(self.units)
    }

    /// Whether this is a payload pseudo-instruction.
    pub const fn is_payload(self) -> bool {
        self.opcode.is_payload()
    }

    /// The inline register operands in the order of the syntax: `vA, vB, vC` for the
    /// letter formats, `vC..vG` for the list formats `35c` and `45cc`. Empty for formats
    /// without registers and for the range formats, which do not store their registers
    /// inline; [`register_range`](Insn::register_range) and [`arg_regs`](Insn::arg_regs)
    /// give those.
    pub fn regs(&self) -> &[u16] {
        if self.format.is_register_range() {
            // For a range, `reg_count` is the length of the range, not of `regs`.
            return &[];
        }
        self.regs
            .get(..usize::from(self.reg_count))
            .unwrap_or_default()
    }

    /// The first register operand (`vA`, `vAA` or `vAAAA`; `vC` for the list formats),
    /// `0` when the format has no inline register, which includes the range formats. It
    /// is the destination of every instruction with [`Flags::SETS_REGISTER`].
    pub const fn va(self) -> u16 {
        self.regs[0]
    }

    /// The second register operand (`vB`, `vBB` or `vBBBB`; `vD` for the list formats),
    /// `0` when the format has no second inline register.
    pub const fn vb(self) -> u16 {
        self.regs[1]
    }

    /// The third register operand (`vC` or `vCC`; `vE` for the list formats), `0` when
    /// the format has no third inline register.
    pub const fn vc(self) -> u16 {
        self.regs[2]
    }

    /// The register range `(first, count)` of the range formats `3rc` and `4rcc`, `None`
    /// for every other format. The range `first..first + count` stays within `v65535`;
    /// the decoder rejects instructions whose range does not.
    pub const fn register_range(self) -> Option<(u16, u16)> {
        if self.format.is_register_range() {
            Some((self.range_first, self.reg_count as u16))
        } else {
            None
        }
    }

    /// The argument registers of an invoke or `filled-new-array`, in argument order,
    /// whether listed inline (`35c`, `45cc`) or given as a range (`3rc`, `4rcc`). Empty for
    /// every other format, including the formats whose operands are all registers, such as
    /// `move` or `add-int`: their registers are [`regs`](Insn::regs), and the first of them
    /// is a destination, not an argument. A wide argument occupies two consecutive
    /// entries; the prototype says which.
    pub const fn arg_regs(self) -> ArgRegs {
        let is_range = self.format.is_register_range();
        let len = if is_range || self.format.is_register_list() {
            self.reg_count
        } else {
            0
        };
        ArgRegs {
            regs: self.regs,
            first: self.range_first,
            is_range,
            len,
            pos: 0,
        }
    }

    /// The literal operand, already in its effective form:
    ///
    /// - `const/4`, `const/16`, `const-wide/16`, the `/lit8` and `/lit16` arithmetic
    ///   forms and `const-wide/32` are sign-extended from their 4, 8, 16 or 32 bits;
    /// - `const` holds its 32 bits sign-extended;
    /// - `const/high16` is the 16 bits shifted left by 16 (then sign-extended from 32);
    /// - `const-wide/high16` is the 16 bits shifted left by 48;
    /// - `const-wide` holds all 64 bits.
    ///
    /// `0` for formats without a literal.
    pub const fn literal(self) -> i64 {
        self.literal
    }

    /// The branch or payload offset in code units relative to this instruction, `0` for
    /// formats without one. See [`branch_target`](Insn::branch_target) and
    /// [`payload_target`](Insn::payload_target) for the absolute positions.
    pub const fn target(self) -> i32 {
        self.target
    }

    /// The index operand with what it refers to, `None` for formats without one. For
    /// `45cc` and `4rcc` this is the method index; the prototype is
    /// [`proto_index`](Insn::proto_index).
    pub const fn index(self) -> Option<(RefKind, u32)> {
        match self.opcode.ref_kind() {
            RefKind::None => None,
            kind => Some((kind, self.idx)),
        }
    }

    /// The raw index operand regardless of its kind, `0` for formats without one.
    pub const fn raw_index(self) -> u32 {
        self.idx
    }

    /// The prototype index of `invoke-polymorphic` and `invoke-polymorphic/range`
    /// (formats `45cc` and `4rcc`), `None` for every other format.
    pub const fn proto_index(self) -> Option<u32> {
        if matches!(self.format, Format::F45cc | Format::F4rcc) {
            Some(self.idx2)
        } else {
            None
        }
    }

    /// The absolute branch target of a `goto*` or `if-*`, `None` for other instructions
    /// and for a branch whose target lies before the start of the code or beyond
    /// `u32::MAX` (an invalid instruction; callers check the target against the code
    /// length themselves).
    pub fn branch_target(self) -> Option<CodeUnit> {
        if self.flags().contains(Flags::BRANCH) {
            self.at.offset_by(self.target)
        } else {
            None
        }
    }

    /// The absolute position of the payload of a `packed-switch`, `sparse-switch` or
    /// `fill-array-data` (format `31t`), `None` for other instructions and for an
    /// offset that leaves the valid range.
    pub fn payload_target(self) -> Option<CodeUnit> {
        if self.format == Format::F31t {
            self.at.offset_by(self.target)
        } else {
            None
        }
    }

    /// The register the instruction writes, `None` when it writes none. This is the
    /// first register operand of every instruction with [`Flags::SETS_REGISTER`]; the
    /// result of an invoke is not a register (see [`Flags::SETS_RESULT`]).
    pub fn dest_register(self) -> Option<u16> {
        if self.flags().contains(Flags::SETS_REGISTER) {
            Some(self.va())
        } else {
            None
        }
    }

    /// Whether the register written by the instruction is a wide pair (`long` or
    /// `double`), see [`Flags::SETS_WIDE`].
    pub fn is_wide_dest(self) -> bool {
        self.flags().contains(Flags::SETS_WIDE)
    }
}

/// An iterator over the argument registers of an invoke or `filled-new-array`, see
/// [`Insn::arg_regs`].
#[derive(Debug, Clone)]
pub struct ArgRegs {
    regs: [u16; MAX_INLINE_REGS],
    first: u16,
    is_range: bool,
    len: u8,
    pos: u8,
}

impl Iterator for ArgRegs {
    type Item = u16;

    fn next(&mut self) -> Option<u16> {
        if self.pos >= self.len {
            return None;
        }
        let i = self.pos;
        self.pos += 1;
        if self.is_range {
            self.first.checked_add(u16::from(i))
        } else {
            self.regs.get(usize::from(i)).copied()
        }
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        let n = usize::from(self.len.saturating_sub(self.pos));
        (n, Some(n))
    }
}

impl ExactSizeIterator for ArgRegs {}

impl core::iter::FusedIterator for ArgRegs {}

/// The low byte of a code unit.
const fn lo8(unit: u16) -> u8 {
    (unit & 0xff) as u8
}

/// The high byte of a code unit.
const fn hi8(unit: u16) -> u8 {
    (unit >> 8) as u8
}

/// The 4-bit field of a code unit starting at bit `shift`.
const fn nib(unit: u16, shift: u32) -> u8 {
    ((unit >> shift) & 0xf) as u8
}

/// A 4-bit two's-complement field, sign-extended.
const fn sext4(nibble: u8) -> i64 {
    ((nibble as i64 & 0xf) ^ 0x8) - 0x8
}

/// An 8-bit two's-complement field, sign-extended.
const fn sext8(byte: u8) -> i64 {
    i8::from_ne_bytes([byte]) as i64
}

/// A 16-bit two's-complement field, sign-extended.
const fn sext16(unit: u16) -> i64 {
    i16::from_ne_bytes(unit.to_ne_bytes()) as i64
}

/// Two code units (low first) as a 32-bit two's-complement value.
const fn s32(lo: u16, hi: u16) -> i32 {
    i32::from_ne_bytes((lo as u32 | (hi as u32) << 16).to_ne_bytes())
}

/// Four code units (low first) as an unsigned 64-bit value.
const fn u64_of(units: [u16; 4]) -> u64 {
    units[0] as u64 | (units[1] as u64) << 16 | (units[2] as u64) << 32 | (units[3] as u64) << 48
}

/// Reads the `N` code units of the instruction at `at`, which starts at byte `off`.
fn fetch<const N: usize>(code: &[u8], off: usize, at: CodeUnit, have: u32) -> Result<[u16; N]> {
    bytes::units::<N>(code, off).ok_or(Error::Truncated {
        at,
        need: u32::try_from(N).unwrap_or(u32::MAX),
        have,
    })
}

/// Decodes the instruction at `at` in `code`, the little-endian code units of a code
/// item.
///
/// Exactly `format.units()` code units are read for a fixed-size format; a payload's
/// size is computed from its header, and its alignment and contents, element width
/// included, are left to the [`Payload`](crate::Payload) parsers, so that a linear sweep
/// steps over any payload whose extent fits the code. Errors:
/// [`Error::OffsetOutOfBounds`] when `at` is not inside the code, [`Error::Truncated`]
/// when the instruction does not fit, [`Error::RegisterCount`] and
/// [`Error::RegisterRange`] for malformed register operands, [`Error::PayloadTooLarge`]
/// for an absurd `fill-array-data` header, and [`Error::CodeTooLarge`] when the slice
/// exceeds a code item's maximum size. The function never allocates and never panics.
pub fn decode(code: &[u8], at: CodeUnit) -> Result<Insn> {
    let len = code_units(code)?;
    let out_of_bounds = Error::OffsetOutOfBounds { at, len };
    let have = match len.checked_sub(at.0) {
        Some(have) if have > 0 => have,
        _ => return Err(out_of_bounds),
    };
    let off = at.byte_offset().ok_or(out_of_bounds)?;
    let [first] = bytes::units::<1>(code, off).ok_or(out_of_bounds)?;
    let opcode = Opcode::from_unit(first);
    match opcode.format().units() {
        Some(n) => {
            let mut insn = Insn::new(at, u32::from(n), opcode, lo8(first));
            decode_fixed(&mut insn, code, off, first, have)?;
            Ok(insn)
        }
        None => decode_payload(code, off, at, opcode, have),
    }
}

/// Fills the operands of a fixed-size instruction whose first code unit is `first`.
fn decode_fixed(insn: &mut Insn, code: &[u8], off: usize, first: u16, have: u32) -> Result<()> {
    let at = insn.at;
    match insn.format {
        // `decode` never builds a fixed-size instruction with the payload format.
        Format::F10x | Format::Payload => {}
        Format::F12x => {
            insn.push_reg(u16::from(nib(first, 8)));
            insn.push_reg(u16::from(nib(first, 12)));
        }
        Format::F11n => {
            insn.push_reg(u16::from(nib(first, 8)));
            insn.literal = sext4(nib(first, 12));
        }
        Format::F11x => insn.push_reg(u16::from(hi8(first))),
        Format::F10t => insn.target = sext8(hi8(first)) as i32,
        Format::F20t => {
            let [_, aaaa] = fetch::<2>(code, off, at, have)?;
            insn.target = sext16(aaaa) as i32;
        }
        Format::F20bc => {
            let [_, bbbb] = fetch::<2>(code, off, at, have)?;
            insn.literal = i64::from(hi8(first));
            insn.idx = u32::from(bbbb);
        }
        Format::F22x => {
            let [_, bbbb] = fetch::<2>(code, off, at, have)?;
            insn.push_reg(u16::from(hi8(first)));
            insn.push_reg(bbbb);
        }
        Format::F21t => {
            let [_, bbbb] = fetch::<2>(code, off, at, have)?;
            insn.push_reg(u16::from(hi8(first)));
            insn.target = sext16(bbbb) as i32;
        }
        Format::F21s => {
            let [_, bbbb] = fetch::<2>(code, off, at, have)?;
            insn.push_reg(u16::from(hi8(first)));
            insn.literal = sext16(bbbb);
        }
        Format::F21h => {
            let [_, bbbb] = fetch::<2>(code, off, at, have)?;
            insn.push_reg(u16::from(hi8(first)));
            insn.literal = if insn.opcode == Opcode::ConstWideHigh16 {
                sext16(bbbb) << 48
            } else {
                // A 32-bit value whose high half is BBBB, sign-extended to 64 bits.
                sext16(bbbb) << 16
            };
        }
        Format::F21c => {
            let [_, bbbb] = fetch::<2>(code, off, at, have)?;
            insn.push_reg(u16::from(hi8(first)));
            insn.idx = u32::from(bbbb);
        }
        Format::F23x => {
            let [_, ccbb] = fetch::<2>(code, off, at, have)?;
            insn.push_reg(u16::from(hi8(first)));
            insn.push_reg(u16::from(lo8(ccbb)));
            insn.push_reg(u16::from(hi8(ccbb)));
        }
        Format::F22b => {
            let [_, ccbb] = fetch::<2>(code, off, at, have)?;
            insn.push_reg(u16::from(hi8(first)));
            insn.push_reg(u16::from(lo8(ccbb)));
            insn.literal = sext8(hi8(ccbb));
        }
        Format::F22t => {
            let [_, cccc] = fetch::<2>(code, off, at, have)?;
            insn.push_reg(u16::from(nib(first, 8)));
            insn.push_reg(u16::from(nib(first, 12)));
            insn.target = sext16(cccc) as i32;
        }
        Format::F22s => {
            let [_, cccc] = fetch::<2>(code, off, at, have)?;
            insn.push_reg(u16::from(nib(first, 8)));
            insn.push_reg(u16::from(nib(first, 12)));
            insn.literal = sext16(cccc);
        }
        Format::F22c | Format::F22cs => {
            let [_, cccc] = fetch::<2>(code, off, at, have)?;
            insn.push_reg(u16::from(nib(first, 8)));
            insn.push_reg(u16::from(nib(first, 12)));
            insn.idx = u32::from(cccc);
        }
        Format::F30t => {
            let [_, lo, hi] = fetch::<3>(code, off, at, have)?;
            insn.target = s32(lo, hi);
        }
        Format::F32x => {
            let [_, aaaa, bbbb] = fetch::<3>(code, off, at, have)?;
            insn.push_reg(aaaa);
            insn.push_reg(bbbb);
        }
        Format::F31i => {
            let [_, lo, hi] = fetch::<3>(code, off, at, have)?;
            insn.push_reg(u16::from(hi8(first)));
            insn.literal = i64::from(s32(lo, hi));
        }
        Format::F31t => {
            let [_, lo, hi] = fetch::<3>(code, off, at, have)?;
            insn.push_reg(u16::from(hi8(first)));
            insn.target = s32(lo, hi);
        }
        Format::F31c => {
            let [_, lo, hi] = fetch::<3>(code, off, at, have)?;
            insn.push_reg(u16::from(hi8(first)));
            insn.idx = u32::from(lo) | u32::from(hi) << 16;
        }
        Format::F35c | Format::F35ms | Format::F35mi | Format::F45cc => {
            let (bbbb, fedc) = if insn.format == Format::F45cc {
                let [_, bbbb, fedc, hhhh] = fetch::<4>(code, off, at, have)?;
                insn.idx2 = u32::from(hhhh);
                (bbbb, fedc)
            } else {
                let [_, bbbb, fedc] = fetch::<3>(code, off, at, have)?;
                (bbbb, fedc)
            };
            let count = nib(first, 12);
            if usize::from(count) > MAX_INLINE_REGS {
                return Err(Error::RegisterCount { at, count });
            }
            // The register letters run C, D, E, F in the third unit, then G in the
            // high nibble of the first unit.
            let regs = [
                nib(fedc, 0),
                nib(fedc, 4),
                nib(fedc, 8),
                nib(fedc, 12),
                nib(first, 8),
            ];
            for reg in regs.iter().take(usize::from(count)) {
                insn.push_reg(u16::from(*reg));
            }
            insn.idx = u32::from(bbbb);
        }
        Format::F3rc | Format::F3rms | Format::F3rmi | Format::F4rcc => {
            let (bbbb, cccc) = if insn.format == Format::F4rcc {
                let [_, bbbb, cccc, hhhh] = fetch::<4>(code, off, at, have)?;
                insn.idx2 = u32::from(hhhh);
                (bbbb, cccc)
            } else {
                let [_, bbbb, cccc] = fetch::<3>(code, off, at, have)?;
                (bbbb, cccc)
            };
            let count = hi8(first);
            if u32::from(cccc) + u32::from(count) > 0x1_0000 {
                return Err(Error::RegisterRange {
                    at,
                    first: cccc,
                    count,
                });
            }
            insn.range_first = cccc;
            insn.reg_count = count;
            insn.idx = u32::from(bbbb);
        }
        Format::F51l => {
            let [_, u1, u2, u3, u4] = fetch::<5>(code, off, at, have)?;
            insn.push_reg(u16::from(hi8(first)));
            insn.literal = i64::from_ne_bytes(u64_of([u1, u2, u3, u4]).to_ne_bytes());
        }
    }
    Ok(())
}

/// Builds the `Insn` of a payload pseudo-instruction, sizing it from its header.
fn decode_payload(
    code: &[u8],
    off: usize,
    at: CodeUnit,
    opcode: Opcode,
    have: u32,
) -> Result<Insn> {
    let units = match opcode {
        Opcode::PackedSwitchPayload => {
            let [_, size] = fetch::<2>(code, off, at, have)?;
            // ident, size, first_key (2 units) and `size` 2-unit targets.
            u32::from(size) * 2 + 4
        }
        Opcode::SparseSwitchPayload => {
            let [_, size] = fetch::<2>(code, off, at, have)?;
            // ident, size, `size` 2-unit keys and `size` 2-unit targets.
            u32::from(size) * 4 + 2
        }
        _ => {
            let [_, width, lo, hi] = fetch::<4>(code, off, at, have)?;
            let count = u32::from(lo) | u32::from(hi) << 16;
            fill_array_data_units(width, count).ok_or(Error::PayloadTooLarge {
                at,
                element_width: width,
                element_count: count,
            })?
        }
    };
    if have < units {
        return Err(Error::Truncated {
            at,
            need: units,
            have,
        });
    }
    Ok(Insn::new(at, units, opcode, 0x00))
}

/// The size in code units of a `fill-array-data` payload with the given header, `None`
/// when it exceeds `u32::MAX`.
pub(crate) fn fill_array_data_units(element_width: u16, element_count: u32) -> Option<u32> {
    // At most 2^48 bytes, so the u64 arithmetic cannot overflow.
    let data_bytes = u64::from(element_count) * u64::from(element_width);
    u32::try_from(data_bytes.div_ceil(2) + 4).ok()
}

#[cfg(test)]
mod tests {
    // Tests: a failure to decode hand-built input is a test failure, so panicking is right.
    #![allow(clippy::unwrap_used, clippy::indexing_slicing, clippy::panic)]

    use super::*;
    use std::vec::Vec;

    fn is_copy<T: Copy + Send + Sync>() {}

    /// Little-endian bytes of the given code units.
    fn le(units: &[u16]) -> Vec<u8> {
        units.iter().flat_map(|u| u.to_le_bytes()).collect()
    }

    #[test]
    fn code_unit_helpers() {
        assert_eq!(CodeUnit(3).byte_offset(), Some(6));
        assert_eq!(CodeUnit(0).byte_offset(), Some(0));
        assert_eq!(CodeUnit(7).checked_add(2), Some(CodeUnit(9)));
        assert_eq!(CodeUnit(u32::MAX).checked_add(1), None);
        assert_eq!(CodeUnit(10).offset_by(-4), Some(CodeUnit(6)));
        assert_eq!(CodeUnit(10).offset_by(-11), None);
        assert_eq!(CodeUnit(0).offset_by(i32::MIN), None);
        assert_eq!(CodeUnit(u32::MAX).offset_by(1), None);
        assert_eq!(
            CodeUnit(u32::MAX).offset_by(-1),
            Some(CodeUnit(u32::MAX - 1))
        );
        assert_eq!(std::format!("{}", CodeUnit(0x1a)), "001a");
        assert_eq!(std::format!("{}", CodeUnit(0x12345)), "12345");
    }

    #[test]
    fn bit_helpers() {
        assert_eq!(lo8(0x12f0), 0xf0);
        assert_eq!(hi8(0x12f0), 0x12);
        assert_eq!(nib(0xabcd, 0), 0xd);
        assert_eq!(nib(0xabcd, 4), 0xc);
        assert_eq!(nib(0xabcd, 8), 0xb);
        assert_eq!(nib(0xabcd, 12), 0xa);
        assert_eq!(sext4(0x0), 0);
        assert_eq!(sext4(0x7), 7);
        assert_eq!(sext4(0x8), -8);
        assert_eq!(sext4(0xf), -1);
        assert_eq!(sext8(0x7f), 127);
        assert_eq!(sext8(0x80), -128);
        assert_eq!(sext8(0xff), -1);
        assert_eq!(sext16(0x7fff), 32767);
        assert_eq!(sext16(0x8000), -32768);
        assert_eq!(sext16(0xffd6), -42);
        assert_eq!(s32(0xffff, 0xffff), -1);
        assert_eq!(s32(0x0000, 0x8000), i32::MIN);
        assert_eq!(s32(0xbeef, 0xdead), 0xdead_beef_u32 as i32);
        assert_eq!(
            u64_of([0xcdef, 0x89ab, 0x4567, 0x0123]),
            0x0123_4567_89ab_cdef
        );
    }

    #[test]
    fn fill_array_data_sizes() {
        assert_eq!(fill_array_data_units(1, 0), Some(4));
        assert_eq!(fill_array_data_units(1, 1), Some(5));
        assert_eq!(fill_array_data_units(1, 2), Some(5));
        assert_eq!(fill_array_data_units(1, 3), Some(6));
        assert_eq!(fill_array_data_units(4, 12), Some(28));
        assert_eq!(fill_array_data_units(8, 3), Some(16));
        assert_eq!(fill_array_data_units(0, u32::MAX), Some(4));
        // (2 * 0xffff_fffb + 1) / 2 + 4 is exactly u32::MAX; one more element overflows.
        assert_eq!(fill_array_data_units(2, 0xffff_fffb), Some(u32::MAX));
        assert_eq!(fill_array_data_units(2, 0xffff_fffc), None);
        assert_eq!(fill_array_data_units(1, u32::MAX), Some(0x8000_0004));
        assert_eq!(fill_array_data_units(u16::MAX, u32::MAX), None);
    }

    #[test]
    fn insn_is_a_small_copy_value() {
        // Two words of opcode/format/counts, five registers, two indices, a target, a
        // literal and the position: well under one cache line.
        assert!(core::mem::size_of::<Insn>() <= 64);
        is_copy::<Insn>();
        is_copy::<CodeUnit>();
    }

    #[test]
    fn arg_regs_covers_lists_and_ranges() {
        // invoke-virtual {v1, v2, v3, v4, v5}: A = 5 and G = 5 in the high byte 0x55.
        let list = decode(&[0x6e, 0x55, 0x02, 0x00, 0x21, 0x43], CodeUnit(0)).unwrap();
        let regs = list.arg_regs();
        assert_eq!(regs.len(), 5);
        assert_eq!(regs.collect::<std::vec::Vec<_>>(), [1, 2, 3, 4, 5]);
        let range = decode(&[0x74, 0x03, 0x02, 0x00, 0x10, 0x00], CodeUnit(0)).unwrap();
        let regs = range.arg_regs();
        assert_eq!(regs.len(), 3);
        assert_eq!(regs.collect::<std::vec::Vec<_>>(), [16, 17, 18]);
        assert_eq!(
            decode(&[0x0e, 0x00], CodeUnit(0))
                .unwrap()
                .arg_regs()
                .count(),
            0
        );
    }

    #[test]
    fn arg_regs_is_empty_outside_the_list_and_range_formats() {
        // Each case names registers; they are operands, and the first is a destination,
        // but none of them is an argument.
        let cases: [(&[u16], Format); 11] = [
            // move v1, v2
            (&[0x2101], Format::F12x),
            // add-int v3, v4, v5
            (&[0x0390, 0x0504], Format::F23x),
            // iget v1, v2, field@0003
            (&[0x2152, 0x0003], Format::F22c),
            // const/4 v7, #int 0
            (&[0x0712], Format::F11n),
            // move/16 v256, v15
            (&[0x0003, 0x0100, 0x000f], Format::F32x),
            // const-string v1, string@000d
            (&[0x011a, 0x000d], Format::F21c),
            // move-result v255
            (&[0xff0a], Format::F11x),
            // move/from16 v0, v24
            (&[0x0002, 0x0018], Format::F22x),
            // if-eq v1, v2, +7
            (&[0x2132, 0x0007], Format::F22t),
            // add-int/lit8 v0, v2, #int 100
            (&[0x00d8, 0x6402], Format::F22b),
            // const-wide v6, #1
            (&[0x0618, 1, 0, 0, 0], Format::F51l),
        ];
        for (units, format) in cases {
            let insn = decode(&le(units), CodeUnit(0)).unwrap();
            assert_eq!(insn.format(), format);
            assert!(
                !insn.regs().is_empty(),
                "{format}: the case names registers"
            );
            let mut args = insn.arg_regs();
            assert_eq!(args.len(), 0, "{format}");
            assert_eq!(args.next(), None, "{format}");
        }
    }

    #[test]
    fn arg_regs_follows_the_format_of_every_opcode() {
        // Nonzero operands for every byte: the high byte 0x23 is A = 2, G = 3 for the list
        // formats and a 35-register range for the range formats; 0x4321 names v1, v2, v3,
        // v4 in a list and is the first register of a range.
        for byte in 0..=u8::MAX {
            let code = le(&[u16::from(byte) | 0x2300, 0x0001, 0x4321, 0x0001, 0x0000]);
            let insn = decode(&code, CodeUnit(0)).unwrap();
            let format = insn.format();
            let args: Vec<u16> = insn.arg_regs().collect();
            assert_eq!(args.len(), insn.arg_regs().len(), "{byte:#04x}");
            if format.is_register_list() {
                assert_eq!(args, [1, 2], "{byte:#04x} ({format})");
                assert_eq!(args, insn.regs(), "{byte:#04x} ({format})");
            } else if format.is_register_range() {
                assert_eq!(insn.register_range(), Some((0x4321, 0x23)));
                assert_eq!(args, (0x4321..0x4321 + 0x23).collect::<Vec<u16>>());
            } else {
                assert!(args.is_empty(), "{byte:#04x} ({format}) yields {args:?}");
            }
        }
    }

    #[test]
    fn short_ranges_have_no_inline_registers() {
        // invoke-static/range {v16 .. v16+count-1}, method@0002, for every count that
        // would fit the inline register array.
        for count in 1..=5u8 {
            let code = [0x77, count, 0x02, 0x00, 0x10, 0x00];
            let insn = decode(&code, CodeUnit(0)).unwrap();
            assert_eq!(insn.register_range(), Some((16, u16::from(count))));
            assert!(insn.regs().is_empty(), "count {count}");
            assert_eq!((insn.va(), insn.vb(), insn.vc()), (0, 0, 0));
            assert_eq!(insn.arg_regs().len(), usize::from(count));
            assert_eq!(insn.arg_regs().next(), Some(16));
        }
    }
}
