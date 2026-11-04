//! The three payload pseudo-instructions: `packed-switch-payload`,
//! `sparse-switch-payload` and `fill-array-data-payload`.

use crate::bytes::{self, LeI32s};
use crate::error::{Error, Result};
use crate::insn::{CodeUnit, Insn, code_units, fill_array_data_units};
use crate::opcode::{FILL_ARRAY_DATA_IDENT, PACKED_SWITCH_IDENT, SPARSE_SWITCH_IDENT};

/// Locates a payload: validates alignment and position, then reads its identifier.
///
/// Returns the byte offset of the payload, the number of code units from it to the end
/// of the code, and the identifier found there.
fn locate(code: &[u8], at: CodeUnit) -> Result<(usize, u32, u16)> {
    let len = code_units(code)?;
    let out_of_bounds = Error::OffsetOutOfBounds { at, len };
    let have = match len.checked_sub(at.0) {
        Some(have) if have > 0 => have,
        _ => return Err(out_of_bounds),
    };
    if at.0 % 2 != 0 {
        return Err(Error::UnalignedPayload { at });
    }
    let off = at.byte_offset().ok_or(out_of_bounds)?;
    let found = bytes::u16_at(code, off).ok_or(out_of_bounds)?;
    Ok((off, have, found))
}

/// Like [`locate`] but requires the identifier `expected`.
fn locate_kind(code: &[u8], at: CodeUnit, expected: u16) -> Result<(usize, u32)> {
    let (off, have, found) = locate(code, at)?;
    if found != expected {
        return Err(Error::WrongPayload {
            at,
            expected,
            found,
        });
    }
    Ok((off, have))
}

/// The `units` code units of the payload at byte offset `off` as one slice.
fn body(code: &[u8], off: usize, at: CodeUnit, have: u32, units: u32) -> Result<&[u8]> {
    let truncated = Error::Truncated {
        at,
        need: units,
        have,
    };
    if have < units {
        return Err(truncated);
    }
    let len = usize::try_from(units)
        .ok()
        .and_then(|u| u.checked_mul(2))
        .ok_or(truncated)?;
    let end = off.checked_add(len).ok_or(truncated)?;
    code.get(off..end).ok_or(truncated)
}

/// A `packed-switch-payload`: consecutive keys from `first_key` with one target each.
///
/// Layout in code units: `0x0100`, `size`, `first_key` (2 units), then `size` 2-unit
/// relative targets; `size * 2 + 4` units in all. The targets are relative to the
/// `packed-switch` instruction, not to the payload; [`CodeUnit::offset_by`] on the
/// switch's position turns them into positions. See [`Payload`] for the checks every
/// parser makes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PackedSwitch<'a> {
    at: CodeUnit,
    first_key: i32,
    targets: &'a [u8],
}

impl<'a> PackedSwitch<'a> {
    /// Parses the payload at `at`.
    pub fn parse(code: &'a [u8], at: CodeUnit) -> Result<Self> {
        let (off, have) = locate_kind(code, at, PACKED_SWITCH_IDENT)?;
        let [_, size] =
            bytes::units::<2>(code, off).ok_or(Error::Truncated { at, need: 2, have })?;
        let units = u32::from(size) * 2 + 4;
        let body = body(code, off, at, have, units)?;
        let truncated = Error::Truncated {
            at,
            need: units,
            have,
        };
        let first_key = bytes::i32_at(body, 4).ok_or(truncated)?;
        let targets = body.get(8..).ok_or(truncated)?;
        Ok(PackedSwitch {
            at,
            first_key,
            targets,
        })
    }

    /// Where the payload starts.
    pub const fn at(self) -> CodeUnit {
        self.at
    }

    /// The size of the payload in code units.
    pub fn units(self) -> u32 {
        u32::try_from(self.targets.len() / 2).map_or(u32::MAX, |n| n + 4)
    }

    /// The key of the first entry.
    pub const fn first_key(self) -> i32 {
        self.first_key
    }

    /// The number of entries.
    pub const fn len(self) -> usize {
        self.targets.len() / 4
    }

    /// Whether the switch has no entries.
    pub const fn is_empty(self) -> bool {
        self.targets.is_empty()
    }

    /// The relative targets in entry order.
    pub const fn targets(self) -> LeI32s<'a> {
        LeI32s::new(self.targets)
    }

    /// The keys in entry order: `first_key`, `first_key + 1`, and so on. The addition
    /// wraps like the interpreter's, so a switch whose keys cross `i32::MAX` is
    /// represented as it executes.
    pub fn keys(self) -> impl Iterator<Item = i32> + 'a {
        (0..=u16::MAX)
            .take(self.len())
            .map(move |i| self.first_key.wrapping_add(i32::from(i)))
    }

    /// The `(key, relative target)` pairs in entry order.
    pub fn entries(self) -> impl Iterator<Item = (i32, i32)> + 'a {
        self.keys().zip(self.targets())
    }

    /// The relative target of entry `i`, `None` past the end.
    pub fn target(self, i: usize) -> Option<i32> {
        bytes::i32_at(self.targets, i.checked_mul(4)?)
    }
}

/// A `sparse-switch-payload`: sorted keys with one target each.
///
/// Layout in code units: `0x0200`, `size`, `size` 2-unit keys, then `size` 2-unit
/// relative targets; `size * 4 + 2` units in all. As for [`PackedSwitch`], the targets
/// are relative to the `sparse-switch` instruction. Parsing does not require the keys
/// to be sorted; [`keys_are_sorted`](SparseSwitch::keys_are_sorted) checks it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SparseSwitch<'a> {
    at: CodeUnit,
    keys: &'a [u8],
    targets: &'a [u8],
}

impl<'a> SparseSwitch<'a> {
    /// Parses the payload at `at`.
    pub fn parse(code: &'a [u8], at: CodeUnit) -> Result<Self> {
        let (off, have) = locate_kind(code, at, SPARSE_SWITCH_IDENT)?;
        let [_, size] =
            bytes::units::<2>(code, off).ok_or(Error::Truncated { at, need: 2, have })?;
        let units = u32::from(size) * 4 + 2;
        let body = body(code, off, at, have, units)?;
        let truncated = Error::Truncated {
            at,
            need: units,
            have,
        };
        let table = body.get(4..).ok_or(truncated)?;
        let (keys, targets) = table
            .split_at_checked(usize::from(size) * 4)
            .ok_or(truncated)?;
        Ok(SparseSwitch { at, keys, targets })
    }

    /// Where the payload starts.
    pub const fn at(self) -> CodeUnit {
        self.at
    }

    /// The size of the payload in code units.
    pub fn units(self) -> u32 {
        u32::try_from(self.keys.len()).map_or(u32::MAX, |n| n + 2)
    }

    /// The number of entries.
    pub const fn len(self) -> usize {
        self.keys.len() / 4
    }

    /// Whether the switch has no entries.
    pub const fn is_empty(self) -> bool {
        self.keys.is_empty()
    }

    /// The keys in entry order.
    pub const fn keys(self) -> LeI32s<'a> {
        LeI32s::new(self.keys)
    }

    /// The relative targets in entry order.
    pub const fn targets(self) -> LeI32s<'a> {
        LeI32s::new(self.targets)
    }

    /// The `(key, relative target)` pairs in entry order.
    pub fn entries(self) -> impl Iterator<Item = (i32, i32)> + 'a {
        self.keys().zip(self.targets())
    }

    /// Whether the keys are in strictly ascending order, as the format requires.
    pub fn keys_are_sorted(self) -> bool {
        let mut keys = self.keys();
        let Some(mut previous) = keys.next() else {
            return true;
        };
        keys.all(|key| {
            let ascending = key > previous;
            previous = key;
            ascending
        })
    }

    /// The `(key, relative target)` of entry `i`, `None` past the end.
    pub fn entry(self, i: usize) -> Option<(i32, i32)> {
        let off = i.checked_mul(4)?;
        Some((
            bytes::i32_at(self.keys, off)?,
            bytes::i32_at(self.targets, off)?,
        ))
    }
}

/// A `fill-array-data-payload`: the raw little-endian element bytes of an array.
///
/// Layout in code units: `0x0300`, `element_width`, `size` (2 units), then
/// `size * element_width` bytes padded to a whole code unit;
/// `(size * element_width + 1) / 2 + 4` units in all.
///
/// Parsing rejects an element width of zero with [`Error::BadElementWidth`]: such a
/// header could declare up to 2^32 - 1 elements that no data backs. Every parsed payload
/// therefore holds `element_width` bytes for each element it declares.
/// [`decode`](crate::decode) sizes a zero-width payload all the same, so a linear sweep
/// steps over it.
///
/// The runtime further requires the width to be the size of the array's primitive
/// component type, 1, 2, 4 or 8 bytes. Only a caller that knows which array the
/// `fill-array-data` fills can check that (a width of 2 is as wrong for an `int[]` as a
/// width of 3), so any other nonzero width parses, and a disassembler can show such a
/// payload as it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FillArrayData<'a> {
    at: CodeUnit,
    element_width: u16,
    element_count: u32,
    data: &'a [u8],
}

impl<'a> FillArrayData<'a> {
    /// Parses the payload at `at`.
    pub fn parse(code: &'a [u8], at: CodeUnit) -> Result<Self> {
        let (off, have) = locate_kind(code, at, FILL_ARRAY_DATA_IDENT)?;
        let [_, element_width, lo, hi] =
            bytes::units::<4>(code, off).ok_or(Error::Truncated { at, need: 4, have })?;
        let element_count = u32::from(lo) | u32::from(hi) << 16;
        let units =
            fill_array_data_units(element_width, element_count).ok_or(Error::PayloadTooLarge {
                at,
                element_width,
                element_count,
            })?;
        let body = body(code, off, at, have, units)?;
        let truncated = Error::Truncated {
            at,
            need: units,
            have,
        };
        // The body is at most 2 * u32::MAX bytes, so the product fits a usize wherever
        // the body itself does.
        let data_len = usize::try_from(u64::from(element_count) * u64::from(element_width))
            .map_err(|_| truncated)?;
        let end = data_len.checked_add(8).ok_or(truncated)?;
        let data = body.get(8..end).ok_or(truncated)?;
        // Checked after the extent, so that `decode` and this parser agree on every
        // structural error; a zero width only fails here.
        if element_width == 0 {
            return Err(Error::BadElementWidth { at, element_width });
        }
        Ok(FillArrayData {
            at,
            element_width,
            element_count,
            data,
        })
    }

    /// Where the payload starts.
    pub const fn at(self) -> CodeUnit {
        self.at
    }

    /// The size of the payload in code units.
    pub fn units(self) -> u32 {
        fill_array_data_units(self.element_width, self.element_count).unwrap_or(u32::MAX)
    }

    /// The width of one element in bytes, never 0. The runtime accepts only the size of
    /// the array's component type, 1, 2, 4 or 8, which the caller checks against the
    /// array the payload fills.
    pub const fn element_width(self) -> u16 {
        self.element_width
    }

    /// The number of elements. Every one of them is backed by data: [`data`] holds
    /// `element_count * element_width` bytes and [`elements`] yields `element_count`
    /// slices.
    ///
    /// [`data`]: FillArrayData::data
    /// [`elements`]: FillArrayData::elements
    pub const fn element_count(self) -> u32 {
        self.element_count
    }

    /// The element bytes, little-endian, `element_count * element_width` long and
    /// without the padding code unit.
    pub const fn data(self) -> &'a [u8] {
        self.data
    }

    /// The elements as byte slices of `element_width` bytes each.
    pub fn elements(self) -> Elements<'a> {
        Elements {
            data: self.data,
            width: usize::from(self.element_width),
        }
    }
}

/// An iterator over the elements of a [`FillArrayData`], each a little-endian byte slice
/// of the element width.
#[derive(Debug, Clone)]
pub struct Elements<'a> {
    data: &'a [u8],
    width: usize,
}

impl<'a> Iterator for Elements<'a> {
    type Item = &'a [u8];

    fn next(&mut self) -> Option<&'a [u8]> {
        if self.width == 0 || self.data.is_empty() {
            return None;
        }
        let (element, rest) = self.data.split_at_checked(self.width)?;
        self.data = rest;
        Some(element)
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        let n = self.data.len().checked_div(self.width).unwrap_or(0);
        (n, Some(n))
    }
}

impl ExactSizeIterator for Elements<'_> {}

impl core::iter::FusedIterator for Elements<'_> {}

/// Any of the three payloads, parsed according to the identifier found at the position.
///
/// Parse a payload at the position that [`Insn::payload_target`] gives for a
/// `packed-switch`, `sparse-switch` or `fill-array-data`, or at a payload
/// pseudo-instruction found by a linear sweep, with [`Payload::of`]. Every parser makes
/// these checks in order:
///
/// 1. The position is inside the code, else [`Error::OffsetOutOfBounds`].
/// 2. The position is an even code unit, because the reference requires payloads to be
///    4-byte aligned, else [`Error::UnalignedPayload`].
/// 3. The identifier is the expected one, else [`Error::WrongPayload`], or
///    [`Error::NotAPayload`] from [`Payload::parse`].
/// 4. The whole payload lies inside the code, else [`Error::Truncated`], or
///    [`Error::PayloadTooLarge`] for a `fill-array-data` header that no code item can
///    hold.
/// 5. A `fill-array-data` element is at least one byte wide, else
///    [`Error::BadElementWidth`].
///
/// [`decode`](crate::decode) makes check 4, with the same errors, when it sizes a payload
/// pseudo-instruction, so a payload pseudo-instruction that decodes fails to parse only
/// for its alignment (check 2) or its element width (check 5), and the parsed payload
/// has the size the decoder gave it. The parsed views borrow the code and never
/// allocate.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Payload<'a> {
    /// A `packed-switch-payload`.
    PackedSwitch(PackedSwitch<'a>),
    /// A `sparse-switch-payload`.
    SparseSwitch(SparseSwitch<'a>),
    /// A `fill-array-data-payload`.
    FillArrayData(FillArrayData<'a>),
}

impl<'a> Payload<'a> {
    /// Parses whichever payload starts at `at`; [`Error::NotAPayload`] when the code unit
    /// there is not one of the three identifiers.
    pub fn parse(code: &'a [u8], at: CodeUnit) -> Result<Self> {
        let (_, _, found) = locate(code, at)?;
        match found {
            PACKED_SWITCH_IDENT => PackedSwitch::parse(code, at).map(Payload::PackedSwitch),
            SPARSE_SWITCH_IDENT => SparseSwitch::parse(code, at).map(Payload::SparseSwitch),
            FILL_ARRAY_DATA_IDENT => FillArrayData::parse(code, at).map(Payload::FillArrayData),
            _ => Err(Error::NotAPayload { at, found }),
        }
    }

    /// Parses the payload a decoded payload pseudo-instruction stands for, `None` when
    /// `insn` is not a payload.
    pub fn of(code: &'a [u8], insn: &Insn) -> Option<Result<Self>> {
        insn.is_payload().then(|| Payload::parse(code, insn.at()))
    }

    /// Where the payload starts.
    pub const fn at(self) -> CodeUnit {
        match self {
            Payload::PackedSwitch(p) => p.at(),
            Payload::SparseSwitch(p) => p.at(),
            Payload::FillArrayData(p) => p.at(),
        }
    }

    /// The size of the payload in code units.
    pub fn units(self) -> u32 {
        match self {
            Payload::PackedSwitch(p) => p.units(),
            Payload::SparseSwitch(p) => p.units(),
            Payload::FillArrayData(p) => p.units(),
        }
    }
}

#[cfg(test)]
mod tests {
    // Tests: a failure to parse hand-built input is a test failure, so panicking is right.
    #![allow(clippy::unwrap_used, clippy::indexing_slicing, clippy::panic)]

    use super::*;
    use std::vec::Vec;

    fn units(units: &[u16]) -> Vec<u8> {
        units.iter().flat_map(|u| u.to_le_bytes()).collect()
    }

    #[test]
    fn packed_switch_entries_and_lookup() {
        // size 3, first_key -1, targets 0x10, 0x20, -0x30
        let code = units(&[
            0x0100, 0x0003, 0xffff, 0xffff, 0x0010, 0x0000, 0x0020, 0x0000, 0xffd0, 0xffff,
        ]);
        let p = PackedSwitch::parse(&code, CodeUnit(0)).unwrap();
        assert_eq!(p.first_key(), -1);
        assert_eq!(p.len(), 3);
        assert!(!p.is_empty());
        assert_eq!(p.units(), 10);
        assert_eq!(p.keys().collect::<Vec<_>>(), [-1, 0, 1]);
        assert_eq!(p.targets().collect::<Vec<_>>(), [0x10, 0x20, -0x30]);
        assert_eq!(
            p.entries().collect::<Vec<_>>(),
            [(-1, 0x10), (0, 0x20), (1, -0x30)]
        );
        assert_eq!(p.target(2), Some(-0x30));
        assert_eq!(p.target(3), None);
        assert_eq!(p.target(usize::MAX), None);
    }

    #[test]
    fn packed_switch_keys_wrap_like_the_interpreter() {
        let code = units(&[
            0x0100, 0x0002, 0xffff, 0x7fff, 0x0001, 0x0000, 0x0002, 0x0000,
        ]);
        let p = PackedSwitch::parse(&code, CodeUnit(0)).unwrap();
        assert_eq!(p.keys().collect::<Vec<_>>(), [i32::MAX, i32::MIN]);
    }

    #[test]
    fn empty_switches_are_fine() {
        let code = units(&[0x0100, 0x0000, 0x0005, 0x0000]);
        let p = PackedSwitch::parse(&code, CodeUnit(0)).unwrap();
        assert!(p.is_empty());
        assert_eq!(p.units(), 4);
        assert_eq!(p.entries().count(), 0);
        let code = units(&[0x0200, 0x0000]);
        let s = SparseSwitch::parse(&code, CodeUnit(0)).unwrap();
        assert!(s.is_empty());
        assert_eq!(s.units(), 2);
        assert!(s.keys_are_sorted());
        assert_eq!(s.entry(0), None);
    }

    #[test]
    fn sparse_switch_entries_and_order_check() {
        let code = units(&[
            0x0200, 0x0002, 0xfff6, 0xffff, 0x0064, 0x0000, 0x0008, 0x0000, 0xfff0, 0xffff,
        ]);
        let s = SparseSwitch::parse(&code, CodeUnit(0)).unwrap();
        assert_eq!(s.len(), 2);
        assert_eq!(s.units(), 10);
        assert_eq!(s.keys().collect::<Vec<_>>(), [-10, 100]);
        assert_eq!(s.targets().collect::<Vec<_>>(), [8, -16]);
        assert_eq!(s.entries().collect::<Vec<_>>(), [(-10, 8), (100, -16)]);
        assert_eq!(s.entry(1), Some((100, -16)));
        assert_eq!(s.entry(2), None);
        assert!(s.keys_are_sorted());
        let unsorted = units(&[0x0200, 0x0002, 0x0064, 0x0000, 0x0064, 0x0000, 0, 0, 0, 0]);
        assert!(
            !SparseSwitch::parse(&unsorted, CodeUnit(0))
                .unwrap()
                .keys_are_sorted()
        );
    }

    #[test]
    fn fill_array_data_elements() {
        // width 2, count 3, data 1 2 3, then padding
        let code = units(&[0x0300, 0x0002, 0x0003, 0x0000, 0x0001, 0x0002, 0x0003]);
        let a = FillArrayData::parse(&code, CodeUnit(0)).unwrap();
        assert_eq!(a.element_width(), 2);
        assert_eq!(a.element_count(), 3);
        assert_eq!(a.units(), 7);
        assert_eq!(a.data(), &[1, 0, 2, 0, 3, 0]);
        let elements = a.elements();
        assert_eq!(elements.len(), 3);
        assert_eq!(
            elements.collect::<Vec<_>>(),
            [&[1, 0][..], &[2, 0], &[3, 0]]
        );
        // A zero element width would let 8 bytes declare 2^32 - 1 elements that no data
        // backs. The payload is sized (4 units), so a sweep steps over it, but its
        // contents do not parse.
        let code = units(&[0x0300, 0x0000, 0xffff, 0xffff]);
        let bad = Err(Error::BadElementWidth {
            at: CodeUnit(0),
            element_width: 0,
        });
        assert_eq!(FillArrayData::parse(&code, CodeUnit(0)), bad);
        assert_eq!(
            Payload::parse(&code, CodeUnit(0)).map(Payload::units),
            bad.map(FillArrayData::units)
        );
        let insn = crate::decode(&code, CodeUnit(0)).unwrap();
        assert_eq!(insn.units(), 4);
        assert_eq!(
            Payload::of(&code, &insn),
            Some(bad.map(Payload::FillArrayData))
        );
    }

    #[test]
    fn fill_array_data_needs_a_nonzero_element_width() {
        // One element of every width up to 16 bytes, holding the bytes 1, 2, 3, ..., and
        // no element of the widest width a header can declare: each parses to exactly
        // the elements it declares, each `width` bytes of its data. Whether the width
        // fits the array (1, 2, 4 or 8 bytes) is for a caller that knows the array.
        for width in (1..=16u16).chain([u16::MAX]) {
            let count = u16::from(width <= 16);
            let data: Vec<u8> = (1..=16u8).take(usize::from(width * count)).collect();
            let mut padded = data.clone();
            if padded.len() % 2 == 1 {
                padded.push(0);
            }
            let mut code = std::vec![0x0300, width, count, 0x0000];
            code.extend(
                padded
                    .chunks_exact(2)
                    .map(|pair| u16::from_le_bytes([pair[0], pair[1]])),
            );
            let code = units(&code);
            let insn = crate::decode(&code, CodeUnit(0)).unwrap();
            let a = FillArrayData::parse(&code, CodeUnit(0)).unwrap();
            assert_eq!(a.element_width(), width);
            assert_eq!(a.element_count(), u32::from(count));
            assert_eq!(a.data(), data, "width {width}");
            assert_eq!(a.elements().len(), usize::from(count));
            let elements: Vec<&[u8]> = a.elements().collect();
            let expected: Vec<&[u8]> = data.chunks(usize::from(width)).collect();
            assert_eq!(elements, expected, "width {width}");
            assert_eq!(a.units(), insn.units(), "width {width}");
        }
        // Zero-width elements: with any count, and also with none, the contents do not
        // parse, but the payload is sized (4 units) so that a sweep steps over it.
        for count in [0u16, 1, 0xffff] {
            let code = units(&[0x0300, 0x0000, count, count, 0x000e]);
            let bad = Error::BadElementWidth {
                at: CodeUnit(0),
                element_width: 0,
            };
            assert_eq!(FillArrayData::parse(&code, CodeUnit(0)), Err(bad));
            assert_eq!(
                Payload::parse(&code, CodeUnit(0)).map(Payload::at),
                Err(bad)
            );
            let swept: Vec<_> = crate::insns(&code)
                .map(|i| i.map(|i| (i.opcode(), i.units())))
                .collect();
            assert_eq!(
                swept,
                [
                    Ok((crate::Opcode::FillArrayDataPayload, 4)),
                    Ok((crate::Opcode::ReturnVoid, 1))
                ]
            );
        }
        // The reviewer's case, width 3: one element of three bytes, which a sweep steps
        // over.
        let code = units(&[0x0300, 0x0003, 0x0001, 0x0000, 0x0201, 0x0003, 0x000e]);
        let a = FillArrayData::parse(&code, CodeUnit(0)).unwrap();
        assert_eq!(a.elements().collect::<Vec<_>>(), [&[1, 2, 3][..]]);
        assert_eq!(a.units(), 6);
        let swept: Vec<_> = crate::insns(&code)
            .map(|i| i.map(crate::Insn::opcode))
            .collect();
        assert_eq!(
            swept,
            [
                Ok(crate::Opcode::FillArrayDataPayload),
                Ok(crate::Opcode::ReturnVoid)
            ]
        );
        // A structural error comes first: a header cut short, too large, or truncated.
        let cut = units(&[0x0300, 0x0000, 0x0001]);
        assert_eq!(
            FillArrayData::parse(&cut, CodeUnit(0)),
            Err(Error::Truncated {
                at: CodeUnit(0),
                need: 4,
                have: 3
            })
        );
        let huge = units(&[0x0300, 0x0003, 0xffff, 0xffff]);
        assert!(matches!(
            FillArrayData::parse(&huge, CodeUnit(0)),
            Err(Error::PayloadTooLarge { .. })
        ));
        let short = units(&[0x0300, 0x0003, 0x0002, 0x0000, 0x0000]);
        assert_eq!(
            FillArrayData::parse(&short, CodeUnit(0)),
            Err(Error::Truncated {
                at: CodeUnit(0),
                need: 7,
                have: 5
            })
        );
    }

    #[test]
    fn errors_name_the_problem() {
        let code = units(&[0x0000, 0x0100, 0x0001, 0x0000, 0x0000, 0x0010, 0x0000]);
        assert_eq!(
            PackedSwitch::parse(&code, CodeUnit(1)),
            Err(Error::UnalignedPayload { at: CodeUnit(1) })
        );
        assert_eq!(
            PackedSwitch::parse(&code, CodeUnit(7)),
            Err(Error::OffsetOutOfBounds {
                at: CodeUnit(7),
                len: 7
            })
        );
        assert_eq!(
            SparseSwitch::parse(&code, CodeUnit(2)),
            Err(Error::WrongPayload {
                at: CodeUnit(2),
                expected: 0x0200,
                found: 0x0001
            })
        );
        assert_eq!(
            Payload::parse(&code, CodeUnit(0)),
            Err(Error::NotAPayload {
                at: CodeUnit(0),
                found: 0x0000
            })
        );
        // one target short
        let short = units(&[0x0100, 0x0002, 0, 0, 0x10, 0]);
        assert_eq!(
            PackedSwitch::parse(&short, CodeUnit(0)),
            Err(Error::Truncated {
                at: CodeUnit(0),
                need: 8,
                have: 6
            })
        );
        let header_only = units(&[0x0300, 0x0004]);
        assert_eq!(
            FillArrayData::parse(&header_only, CodeUnit(0)),
            Err(Error::Truncated {
                at: CodeUnit(0),
                need: 4,
                have: 2
            })
        );
        let huge = units(&[0x0300, 0xffff, 0xffff, 0xffff]);
        assert_eq!(
            FillArrayData::parse(&huge, CodeUnit(0)),
            Err(Error::PayloadTooLarge {
                at: CodeUnit(0),
                element_width: 0xffff,
                element_count: 0xffff_ffff
            })
        );
    }

    #[test]
    fn payload_enum_dispatches_on_the_identifier() {
        // 0000: sparse-switch-data (size 0); 0002..0005: nop; 0006: array-data holding
        // one byte, b'A'. Both payloads start on an even code unit, as they must.
        let code = units(&[
            0x0200, 0x0000, 0x0000, 0x0000, 0x0000, 0x0000, 0x0300, 0x0001, 0x0001, 0x0000, 0x0041,
        ]);
        assert!(matches!(
            Payload::parse(&code, CodeUnit(0)),
            Ok(Payload::SparseSwitch(_))
        ));
        let p = Payload::parse(&code, CodeUnit(0)).unwrap();
        assert_eq!(p.at(), CodeUnit(0));
        assert_eq!(p.units(), 2);
        match Payload::parse(&code, CodeUnit(6)).unwrap() {
            Payload::FillArrayData(a) => assert_eq!(a.data(), b"A"),
            other => panic!("{other:?}"),
        }
        let insn = crate::decode(&code, CodeUnit(6)).unwrap();
        assert!(matches!(
            Payload::of(&code, &insn),
            Some(Ok(Payload::FillArrayData(_)))
        ));
        let nop = crate::decode(&code, CodeUnit(4)).unwrap();
        assert!(Payload::of(&code, &nop).is_none());
    }
}
