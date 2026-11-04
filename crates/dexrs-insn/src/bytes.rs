//! Little-endian readers over `&[u8]`.
//!
//! The code of a method is a run of 16-bit code units with no alignment guarantee, so
//! everything is read byte-wise. Every reader bounds-checks once and returns `None`
//! instead of panicking.

/// Reads `N` consecutive little-endian code units starting at byte offset `off`.
///
/// One bounds check covers the whole record.
#[inline]
pub(crate) fn units<const N: usize>(bytes: &[u8], off: usize) -> Option<[u16; N]> {
    let end = off.checked_add(N.checked_mul(2)?)?;
    let mut rest = bytes.get(off..end)?;
    let mut out = [0u16; N];
    for unit in &mut out {
        let (pair, tail) = rest.split_first_chunk::<2>()?;
        *unit = u16::from_le_bytes(*pair);
        rest = tail;
    }
    Some(out)
}

/// Reads a little-endian `u16` at byte offset `off`.
#[inline]
pub(crate) fn u16_at(bytes: &[u8], off: usize) -> Option<u16> {
    let (pair, _) = bytes.get(off..)?.split_first_chunk::<2>()?;
    Some(u16::from_le_bytes(*pair))
}

/// Reads a little-endian `i32` at byte offset `off`.
#[inline]
pub(crate) fn i32_at(bytes: &[u8], off: usize) -> Option<i32> {
    let (quad, _) = bytes.get(off..)?.split_first_chunk::<4>()?;
    Some(i32::from_le_bytes(*quad))
}

/// An iterator over consecutive little-endian `i32` values of a byte slice.
///
/// A trailing partial value (fewer than four bytes) is never yielded; the parsers that
/// construct this iterator size the slice exactly.
#[derive(Debug, Clone)]
pub struct LeI32s<'a> {
    bytes: &'a [u8],
}

impl<'a> LeI32s<'a> {
    pub(crate) const fn new(bytes: &'a [u8]) -> Self {
        Self { bytes }
    }
}

impl Iterator for LeI32s<'_> {
    type Item = i32;

    #[inline]
    fn next(&mut self) -> Option<i32> {
        let (quad, tail) = self.bytes.split_first_chunk::<4>()?;
        self.bytes = tail;
        Some(i32::from_le_bytes(*quad))
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        let n = self.bytes.len() / 4;
        (n, Some(n))
    }
}

impl ExactSizeIterator for LeI32s<'_> {}

impl core::iter::FusedIterator for LeI32s<'_> {}

#[cfg(test)]
mod tests {
    use super::*;
    use std::vec::Vec;

    #[test]
    fn units_reads_little_endian_records() {
        let bytes = [0x34, 0x12, 0x78, 0x56, 0xbc, 0x9a];
        assert_eq!(units::<1>(&bytes, 0), Some([0x1234]));
        assert_eq!(units::<3>(&bytes, 0), Some([0x1234, 0x5678, 0x9abc]));
        assert_eq!(units::<2>(&bytes, 2), Some([0x5678, 0x9abc]));
    }

    #[test]
    fn units_is_none_when_the_record_does_not_fit() {
        let bytes = [0x34, 0x12, 0x78];
        assert_eq!(units::<2>(&bytes, 0), None);
        assert_eq!(units::<1>(&bytes, 2), None);
        assert_eq!(units::<1>(&bytes, 4), None);
        assert_eq!(units::<1>(&bytes, usize::MAX), None);
        assert_eq!(units::<0>(&bytes, 3), Some([]));
    }

    #[test]
    fn scalar_readers_check_bounds() {
        let bytes = [0x01, 0x02, 0x03, 0x04, 0x05];
        assert_eq!(u16_at(&bytes, 3), Some(0x0504));
        assert_eq!(u16_at(&bytes, 4), None);
        assert_eq!(i32_at(&bytes, 1), Some(0x0504_0302));
        assert_eq!(i32_at(&bytes, 2), None);
        assert_eq!(i32_at(&[0xff, 0xff, 0xff, 0xff], 0), Some(-1));
        assert_eq!(i32_at(&[0xff, 0xff, 0xff], 0), None);
        assert_eq!(i32_at(&bytes, usize::MAX), None);
        assert_eq!(u16_at(&bytes, usize::MAX), None);
    }

    #[test]
    fn le_i32s_yields_whole_values_only() {
        let bytes = [0xfe, 0xff, 0xff, 0xff, 0x02, 0x00, 0x00, 0x00, 0x99];
        let it = LeI32s::new(&bytes);
        assert_eq!(it.len(), 2);
        assert_eq!(it.collect::<Vec<_>>(), [-2, 2]);
        assert_eq!(LeI32s::new(&[]).next(), None);
    }
}
