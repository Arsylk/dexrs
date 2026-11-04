//! Little-endian scalar readers, LEB128 codecs and a cursor for
//! variable-length records.
//!
//! Every reader takes the whole file and an absolute position, so errors
//! carry absolute offsets. Fixed-layout records slice once with [`array()`] and
//! read their fields from the array; the [`Cursor`] is for LEB128 sequences.
//!
//! LEB128 values are at most five bytes long (32 bits). The decoders follow
//! ART's: the fifth byte ends a value whatever its continuation bit, and its
//! payload bits beyond bit 31 are dropped. The format says the last byte of
//! a value has its high bit clear, but ART reads such files, and so must a
//! tool that analyses what ART runs. A value is therefore only ever cut
//! short ([`Error::Truncated`]), never rejected for its length.

use std::fmt;

use crate::error::{Error, Result};
use crate::ids::Offset;

/// Converts a slice position to an [`Offset`] for error reports.
#[inline]
pub(crate) fn off(at: usize) -> Offset {
    Offset::saturating_from(at)
}

#[inline]
fn truncated(at: usize, need: usize) -> Error {
    Error::Truncated { at: off(at), need }
}

/// `len` bytes starting at `at`.
#[inline]
pub fn slice(bytes: &[u8], at: usize, len: usize) -> Result<&[u8]> {
    at.checked_add(len)
        .and_then(|end| bytes.get(at..end))
        .ok_or_else(|| truncated(at, len))
}

/// The `N` bytes starting at `at`, as an array reference, so that a fixed
/// record is bounds-checked once and its fields read by constant index.
#[inline]
pub fn array<const N: usize>(bytes: &[u8], at: usize) -> Result<&[u8; N]> {
    bytes
        .get(at..)
        .and_then(|s| s.first_chunk::<N>())
        .ok_or_else(|| truncated(at, N))
}

/// Index of the first zero byte in `bytes`, or `None`.
///
/// Scans eight bytes at a time; string data is the hottest path of the
/// crate and every string ends in a zero byte.
#[inline]
pub fn find_nul(bytes: &[u8]) -> Option<usize> {
    const LO: u64 = 0x0101_0101_0101_0101;
    const HI: u64 = 0x8080_8080_8080_8080;
    let mut chunks = bytes.chunks_exact(8);
    for (i, chunk) in (&mut chunks).enumerate() {
        let Some(c) = chunk.first_chunk::<8>() else {
            break;
        };
        let v = u64::from_le_bytes(*c);
        if v.wrapping_sub(LO) & !v & HI != 0 {
            return chunk.iter().position(|&b| b == 0).map(|p| i * 8 + p);
        }
    }
    let tail = chunks.remainder();
    let done = bytes.len() - tail.len();
    tail.iter().position(|&b| b == 0).map(|p| done + p)
}

/// The byte at `at`.
#[inline]
pub fn read_u8(bytes: &[u8], at: usize) -> Result<u8> {
    bytes.get(at).copied().ok_or_else(|| truncated(at, 1))
}

/// The little-endian `u16` at `at`.
#[inline]
pub fn read_u16(bytes: &[u8], at: usize) -> Result<u16> {
    array::<2>(bytes, at).map(|a| u16::from_le_bytes(*a))
}

/// The little-endian `u32` at `at`.
#[inline]
pub fn read_u32(bytes: &[u8], at: usize) -> Result<u32> {
    array::<4>(bytes, at).map(|a| u32::from_le_bytes(*a))
}

/// The little-endian `u64` at `at`.
#[inline]
pub fn read_u64(bytes: &[u8], at: usize) -> Result<u64> {
    array::<8>(bytes, at).map(|a| u64::from_le_bytes(*a))
}

/// Decodes the ULEB128 value at `at`, returning it with its encoded length.
pub fn uleb128(bytes: &[u8], at: usize) -> Result<(u32, usize)> {
    let s = bytes.get(at..).ok_or_else(|| truncated(at, 1))?;
    let mut value: u32 = 0;
    for (i, &b) in s.iter().take(5).enumerate() {
        if i == 4 {
            // The fifth byte holds bits 28..31 and ends the value; the shift
            // drops its bits 4..7, the continuation bit included, as ART does.
            return Ok((value | (u32::from(b) << 28), 5));
        }
        value |= u32::from(b & 0x7F) << (7 * i);
        if b & 0x80 == 0 {
            return Ok((value, i + 1));
        }
    }
    // Every available byte had its continuation bit set.
    Err(truncated(at, s.len() + 1))
}

/// Decodes the SLEB128 value at `at`, returning it with its encoded length.
pub fn sleb128(bytes: &[u8], at: usize) -> Result<(i32, usize)> {
    let s = bytes.get(at..).ok_or_else(|| truncated(at, 1))?;
    let mut value: u32 = 0;
    for (i, &b) in s.iter().take(5).enumerate() {
        if i == 4 {
            // Bits 28..31 come from the low nibble and the byte ends the
            // value; the shift discards the rest, the continuation bit
            // included, as ART does.
            return Ok(((value | (u32::from(b) << 28)) as i32, 5));
        }
        let shift = 7 * i;
        value |= u32::from(b & 0x7F) << shift;
        if b & 0x80 == 0 {
            if b & 0x40 != 0 {
                // Sign-extend from bit `shift + 6` (at most bit 27).
                value |= u32::MAX << (shift + 7);
            }
            return Ok((value as i32, i + 1));
        }
    }
    Err(truncated(at, s.len() + 1))
}

/// Decodes the `ULEB128p1`value at `at` (`uleb128 - 1`), returning it with
/// its encoded length. The encoded zero decodes to `0xFFFF_FFFF`, which is
/// how the format spells `-1` (`NO_INDEX`).
pub fn uleb128p1(bytes: &[u8], at: usize) -> Result<(u32, usize)> {
    let (v, n) = uleb128(bytes, at)?;
    Ok((v.wrapping_sub(1), n))
}

/// Appends the ULEB128 encoding of `v`.
pub fn encode_uleb128(mut v: u32, out: &mut Vec<u8>) {
    loop {
        let b = (v & 0x7F) as u8;
        v >>= 7;
        if v == 0 {
            out.push(b);
            return;
        }
        out.push(b | 0x80);
    }
}

/// Appends the SLEB128 encoding of `v`.
pub fn encode_sleb128(mut v: i32, out: &mut Vec<u8>) {
    loop {
        let b = (v & 0x7F) as u8;
        v >>= 7;
        let done = (v == 0 && b & 0x40 == 0) || (v == -1 && b & 0x40 != 0);
        if done {
            out.push(b);
            return;
        }
        out.push(b | 0x80);
    }
}

/// Appends the `ULEB128p1`encoding of `v`; `0xFFFF_FFFF` encodes as zero.
pub fn encode_uleb128p1(v: u32, out: &mut Vec<u8>) {
    encode_uleb128(v.wrapping_add(1), out);
}

/// A position in a byte slice with reads that advance it.
///
/// Positions are absolute within the slice the cursor was created over,
/// which should be the whole file so that errors carry file offsets.
#[derive(Clone, Copy)]
pub struct Cursor<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl fmt::Debug for Cursor<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Cursor")
            .field("pos", &self.pos)
            .field("len", &self.bytes.len())
            .finish()
    }
}

impl<'a> Cursor<'a> {
    /// A cursor over `bytes` positioned at `pos`.
    #[must_use]
    pub const fn new(bytes: &'a [u8], pos: usize) -> Self {
        Self { bytes, pos }
    }

    /// The current position.
    #[must_use]
    pub const fn pos(&self) -> usize {
        self.pos
    }

    /// The current position as an [`Offset`].
    #[must_use]
    pub fn offset(&self) -> Offset {
        off(self.pos)
    }

    /// Moves to `pos`. Reads validate positions; this does not.
    pub const fn set_pos(&mut self, pos: usize) {
        self.pos = pos;
    }

    /// The bytes from the current position to the end.
    #[must_use]
    pub fn remaining(&self) -> &'a [u8] {
        self.bytes.get(self.pos..).unwrap_or(&[])
    }

    /// Whether no bytes remain.
    #[must_use]
    pub const fn is_at_end(&self) -> bool {
        self.pos >= self.bytes.len()
    }

    /// Reads a `u8`.
    pub fn u8(&mut self) -> Result<u8> {
        let v = read_u8(self.bytes, self.pos)?;
        self.pos += 1;
        Ok(v)
    }

    /// Reads a little-endian `u16`.
    pub fn u16(&mut self) -> Result<u16> {
        let v = read_u16(self.bytes, self.pos)?;
        self.pos += 2;
        Ok(v)
    }

    /// Reads a little-endian `u32`.
    pub fn u32(&mut self) -> Result<u32> {
        let v = read_u32(self.bytes, self.pos)?;
        self.pos += 4;
        Ok(v)
    }

    /// Reads a little-endian `u64`.
    pub fn u64(&mut self) -> Result<u64> {
        let v = read_u64(self.bytes, self.pos)?;
        self.pos += 8;
        Ok(v)
    }

    /// Reads a ULEB128 value.
    pub fn uleb128(&mut self) -> Result<u32> {
        let (v, n) = uleb128(self.bytes, self.pos)?;
        self.pos += n;
        Ok(v)
    }

    /// Reads an SLEB128 value.
    pub fn sleb128(&mut self) -> Result<i32> {
        let (v, n) = sleb128(self.bytes, self.pos)?;
        self.pos += n;
        Ok(v)
    }

    /// Reads a `ULEB128p1`value (see [`uleb128p1`]).
    pub fn uleb128p1(&mut self) -> Result<u32> {
        let (v, n) = uleb128p1(self.bytes, self.pos)?;
        self.pos += n;
        Ok(v)
    }

    /// Reads `len` bytes.
    pub fn bytes(&mut self, len: usize) -> Result<&'a [u8]> {
        let s = slice(self.bytes, self.pos, len)?;
        self.pos += len;
        Ok(s)
    }

    /// Reads `N` bytes as an array reference.
    pub fn array<const N: usize>(&mut self) -> Result<&'a [u8; N]> {
        let a = array::<N>(self.bytes, self.pos)?;
        self.pos += N;
        Ok(a)
    }

    /// Skips `len` bytes, which must exist.
    pub fn skip(&mut self, len: usize) -> Result<()> {
        self.bytes(len).map(|_| ())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn uleb_bytes(v: u32) -> Vec<u8> {
        let mut out = Vec::new();
        encode_uleb128(v, &mut out);
        out
    }

    fn sleb_bytes(v: i32) -> Vec<u8> {
        let mut out = Vec::new();
        encode_sleb128(v, &mut out);
        out
    }

    #[test]
    fn find_nul_matches_a_linear_scan() {
        assert_eq!(find_nul(&[]), None);
        assert_eq!(find_nul(b"abc"), None);
        assert_eq!(find_nul(b"\0"), Some(0));
        assert_eq!(find_nul(b"abcdefgh\0"), Some(8));
        assert_eq!(find_nul(b"abcdefg\0h"), Some(7));
        assert_eq!(find_nul(b"\x80\xFF\x01\0"), Some(3));
        let mut rng = dexrs_testkit::XorShift64::new(7);
        for _ in 0..2_000 {
            let len = rng.below(40);
            let bytes: Vec<u8> = (0..len)
                .map(|_| {
                    if rng.below(5) == 0 {
                        0
                    } else {
                        rng.next_u32() as u8
                    }
                })
                .collect();
            assert_eq!(
                find_nul(&bytes),
                bytes.iter().position(|&b| b == 0),
                "{bytes:?}"
            );
        }
    }

    #[test]
    fn scalar_readers_read_little_endian() {
        let b = [0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08, 0x09];
        assert_eq!(read_u8(&b, 8), Ok(9));
        assert_eq!(read_u16(&b, 1), Ok(0x0302));
        assert_eq!(read_u32(&b, 1), Ok(0x0504_0302));
        assert_eq!(read_u64(&b, 1), Ok(0x0908_0706_0504_0302));
        assert_eq!(slice(&b, 7, 2), Ok(&b[7..9]));
        assert_eq!(array::<2>(&b, 7), Ok(&[8, 9]));
    }

    #[test]
    fn scalar_readers_report_truncation_at_every_boundary() {
        let b = [0u8; 8];
        assert_eq!(
            read_u8(&b, 8),
            Err(Error::Truncated {
                at: Offset(8),
                need: 1
            })
        );
        assert_eq!(
            read_u16(&b, 7),
            Err(Error::Truncated {
                at: Offset(7),
                need: 2
            })
        );
        assert_eq!(
            read_u32(&b, 5),
            Err(Error::Truncated {
                at: Offset(5),
                need: 4
            })
        );
        assert_eq!(read_u32(&b, 4), Ok(0));
        assert_eq!(
            read_u64(&b, 1),
            Err(Error::Truncated {
                at: Offset(1),
                need: 8
            })
        );
        assert_eq!(read_u64(&b, 0), Ok(0));
        assert_eq!(
            slice(&b, 6, 3),
            Err(Error::Truncated {
                at: Offset(6),
                need: 3
            })
        );
        assert_eq!(
            slice(&b, 9, 0),
            Err(Error::Truncated {
                at: Offset(9),
                need: 0
            })
        );
        assert_eq!(slice(&b, 8, 0), Ok(&[][..]));
        assert_eq!(
            slice(&b, usize::MAX, 1),
            Err(Error::Truncated {
                at: Offset(u32::MAX),
                need: 1
            })
        );
        assert_eq!(
            array::<4>(&b, usize::MAX),
            Err(Error::Truncated {
                at: Offset(u32::MAX),
                need: 4
            })
        );
        assert_eq!(
            read_u8(&[], 0),
            Err(Error::Truncated {
                at: Offset(0),
                need: 1
            })
        );
    }

    #[test]
    fn uleb128_decodes_every_length() {
        assert_eq!(uleb128(&[0x00], 0), Ok((0, 1)));
        assert_eq!(uleb128(&[0x7F], 0), Ok((0x7F, 1)));
        assert_eq!(uleb128(&[0x80, 0x01], 0), Ok((0x80, 2)));
        assert_eq!(uleb128(&[0xFF, 0x7F], 0), Ok((0x3FFF, 2)));
        assert_eq!(uleb128(&[0x80, 0x80, 0x01], 0), Ok((0x4000, 3)));
        assert_eq!(uleb128(&[0xFF, 0xFF, 0x7F], 0), Ok((0x1F_FFFF, 3)));
        assert_eq!(uleb128(&[0x80, 0x80, 0x80, 0x01], 0), Ok((0x20_0000, 4)));
        assert_eq!(uleb128(&[0xFF, 0xFF, 0xFF, 0x7F], 0), Ok((0x0FFF_FFFF, 4)));
        assert_eq!(
            uleb128(&[0x80, 0x80, 0x80, 0x80, 0x01], 0),
            Ok((0x1000_0000, 5))
        );
        assert_eq!(
            uleb128(&[0xFF, 0xFF, 0xFF, 0xFF, 0x0F], 0),
            Ok((u32::MAX, 5))
        );
        // Non-canonical but legal: padding continuation bytes.
        assert_eq!(uleb128(&[0x81, 0x80, 0x00], 0), Ok((1, 3)));
        // Position is respected and only the value's bytes are consumed.
        assert_eq!(uleb128(&[0xAA, 0x85, 0x01, 0xBB], 1), Ok((0x85, 2)));
    }

    #[test]
    fn uleb128_stops_after_five_bytes_and_drops_high_bits_like_art() {
        // ART's DecodeUnsignedLeb128 reads at most five bytes, whatever the
        // fifth byte's continuation bit says, so `81 80 80 80 80` is 1.
        assert_eq!(uleb128(&[0x81, 0x80, 0x80, 0x80, 0x80], 0), Ok((1, 5)));
        let six = [0x80, 0x80, 0x80, 0x80, 0x80, 0x00];
        assert_eq!(uleb128(&six, 0), Ok((0, 5)), "the sixth byte is not read");
        // Bits 4..7 of a fifth byte lie beyond bit 31; ART drops them.
        let high = [0xFF, 0xFF, 0xFF, 0xFF, 0x10];
        assert_eq!(uleb128(&high, 0), Ok((0x0FFF_FFFF, 5)));
        let high = [0x80, 0x80, 0x80, 0x80, 0x7F];
        assert_eq!(uleb128(&high, 0), Ok((0xF000_0000, 5)));
        let five_cont = [0xFF, 0xFF, 0xFF, 0xFF, 0x8F];
        assert_eq!(uleb128(&five_cont, 0), Ok((u32::MAX, 5)));
        assert_eq!(
            uleb128(&five_cont, 2),
            Err(Error::Truncated {
                at: Offset(2),
                need: 4
            })
        );
        assert_eq!(
            uleb128p1(&[0x80, 0x80, 0x80, 0x80, 0x80], 0),
            Ok((u32::MAX, 5))
        );
    }

    #[test]
    fn uleb128_reports_truncation_at_every_length() {
        for n in 0..5 {
            let bytes = vec![0x80u8; n];
            assert_eq!(
                uleb128(&bytes, 0),
                Err(Error::Truncated {
                    at: Offset(0),
                    need: n + 1
                }),
                "{n} continuation bytes"
            );
        }
        assert_eq!(
            uleb128(&[0x00], 1),
            Err(Error::Truncated {
                at: Offset(1),
                need: 1
            })
        );
        assert_eq!(
            uleb128(&[0x00], 2),
            Err(Error::Truncated {
                at: Offset(2),
                need: 1
            })
        );
    }

    #[test]
    fn sleb128_decodes_signed_values() {
        assert_eq!(sleb128(&[0x00], 0), Ok((0, 1)));
        assert_eq!(sleb128(&[0x3F], 0), Ok((63, 1)));
        assert_eq!(sleb128(&[0x40], 0), Ok((-64, 1)));
        assert_eq!(sleb128(&[0x7F], 0), Ok((-1, 1)));
        assert_eq!(sleb128(&[0xC0, 0x00], 0), Ok((64, 2)));
        assert_eq!(sleb128(&[0xBF, 0x7F], 0), Ok((-65, 2)));
        assert_eq!(sleb128(&[0x80, 0x7F], 0), Ok((-128, 2)));
        assert_eq!(
            sleb128(&[0xFF, 0xFF, 0xFF, 0xFF, 0x07], 0),
            Ok((i32::MAX, 5))
        );
        assert_eq!(
            sleb128(&[0x80, 0x80, 0x80, 0x80, 0x78], 0),
            Ok((i32::MIN, 5))
        );
        assert_eq!(sleb128(&[0xFF, 0xFF, 0xFF, 0xFF, 0x7F], 0), Ok((-1, 5)));
        assert_eq!(sleb128(&[0x80, 0x80, 0x80, 0x40], 0), Ok((-(1 << 27), 4)));
        assert_eq!(sleb128(&[0x80, 0x80, 0x80, 0x7F], 0), Ok((-(1 << 21), 4)));
        assert_eq!(
            sleb128(&[0xFF, 0xFF, 0xFF, 0x3F], 0),
            Ok(((1 << 27) - 1, 4))
        );
    }

    #[test]
    fn sleb128_stops_after_five_bytes_and_reports_truncation() {
        // As in ART, the fifth byte ends the value and only its low nibble counts.
        assert_eq!(
            sleb128(&[0x80, 0x80, 0x80, 0x80, 0x80, 0x7F], 0),
            Ok((0, 5))
        );
        assert_eq!(sleb128(&[0xFF, 0xFF, 0xFF, 0xFF, 0xFF], 0), Ok((-1, 5)));
        assert_eq!(
            sleb128(&[0x80, 0x80, 0x80, 0x80, 0x88], 0),
            Ok((i32::MIN, 5))
        );
        for n in 0..5 {
            let bytes = vec![0xFFu8; n];
            assert_eq!(
                sleb128(&bytes, 0),
                Err(Error::Truncated {
                    at: Offset(0),
                    need: n + 1
                })
            );
        }
    }

    #[test]
    fn uleb128p1_maps_zero_to_no_index() {
        assert_eq!(uleb128p1(&[0x00], 0), Ok((u32::MAX, 1)));
        assert_eq!(uleb128p1(&[0x01], 0), Ok((0, 1)));
        assert_eq!(uleb128p1(&[0x80, 0x01], 0), Ok((0x7F, 2)));
        assert_eq!(
            uleb128p1(&[], 0),
            Err(Error::Truncated {
                at: Offset(0),
                need: 1
            })
        );
    }

    #[test]
    fn encoders_produce_canonical_forms() {
        assert_eq!(uleb_bytes(0), [0x00]);
        assert_eq!(uleb_bytes(0x7F), [0x7F]);
        assert_eq!(uleb_bytes(0x80), [0x80, 0x01]);
        assert_eq!(uleb_bytes(u32::MAX), [0xFF, 0xFF, 0xFF, 0xFF, 0x0F]);
        assert_eq!(sleb_bytes(0), [0x00]);
        assert_eq!(sleb_bytes(-1), [0x7F]);
        assert_eq!(sleb_bytes(63), [0x3F]);
        assert_eq!(sleb_bytes(64), [0xC0, 0x00]);
        assert_eq!(sleb_bytes(-64), [0x40]);
        assert_eq!(sleb_bytes(-65), [0xBF, 0x7F]);
        assert_eq!(sleb_bytes(i32::MAX), [0xFF, 0xFF, 0xFF, 0xFF, 0x07]);
        assert_eq!(sleb_bytes(i32::MIN), [0x80, 0x80, 0x80, 0x80, 0x78]);
        let mut out = Vec::new();
        encode_uleb128p1(u32::MAX, &mut out);
        encode_uleb128p1(0, &mut out);
        assert_eq!(out, [0x00, 0x01]);
    }

    #[test]
    fn leb128_round_trips_over_a_value_sweep() {
        let mut values: Vec<u32> = vec![0, 1, u32::MAX];
        for bit in 0..32 {
            let p = 1u32 << bit;
            values.extend([p, p - 1, p + 1, p.wrapping_mul(3)]);
        }
        let mut rng = dexrs_testkit::XorShift64::new(0x5EED);
        values.extend((0..20_000).map(|_| rng.next_u32()));
        for &v in &values {
            let enc = uleb_bytes(v);
            assert!(enc.len() <= 5);
            assert_eq!(uleb128(&enc, 0), Ok((v, enc.len())), "uleb {v:#x}");
            let s = v as i32;
            let enc = sleb_bytes(s);
            assert!(enc.len() <= 5);
            assert_eq!(sleb128(&enc, 0), Ok((s, enc.len())), "sleb {s}");
            let mut enc = Vec::new();
            encode_uleb128p1(v, &mut enc);
            assert_eq!(uleb128p1(&enc, 0), Ok((v, enc.len())), "uleb128p1 {v:#x}");
            // A prefix of a multi-byte encoding is always a truncation error.
            if enc.len() > 1 {
                let cut = &enc[..enc.len() - 1];
                assert_eq!(
                    uleb128(cut, 0),
                    Err(Error::Truncated {
                        at: Offset(0),
                        need: cut.len() + 1
                    })
                );
            }
        }
    }

    #[test]
    fn cursor_reads_sequentially_with_absolute_offsets() {
        let mut bytes = vec![0xAA, 0xBB];
        bytes.extend([0x01, 0x02, 0x03, 0x04]);
        bytes.extend(uleb_bytes(300));
        bytes.extend(sleb_bytes(-300));
        bytes.extend([0x00]);
        bytes.extend([0x10, 0x11, 0x12]);
        let mut c = Cursor::new(&bytes, 2);
        assert_eq!(c.pos(), 2);
        assert_eq!(c.u16(), Ok(0x0201));
        assert_eq!(c.u8(), Ok(0x03));
        assert_eq!(c.u8(), Ok(0x04));
        assert_eq!(c.uleb128(), Ok(300));
        assert_eq!(c.sleb128(), Ok(-300));
        assert_eq!(c.uleb128p1(), Ok(u32::MAX));
        assert_eq!(c.bytes(2), Ok(&[0x10, 0x11][..]));
        assert_eq!(c.offset(), Offset(13));
        assert!(!c.is_at_end());
        assert_eq!(c.remaining(), &[0x12]);
        assert_eq!(
            c.u32(),
            Err(Error::Truncated {
                at: Offset(13),
                need: 4
            })
        );
        assert_eq!(c.pos(), 13, "a failed read does not advance");
        assert_eq!(format!("{c:?}"), "Cursor { pos: 13, len: 14 }");
        assert_eq!(c.skip(1), Ok(()));
        assert!(c.is_at_end());
        assert_eq!(c.remaining(), &[]);
        assert_eq!(
            c.skip(1),
            Err(Error::Truncated {
                at: Offset(14),
                need: 1
            })
        );
        c.set_pos(100);
        assert_eq!(c.remaining(), &[]);
        assert_eq!(
            c.u8(),
            Err(Error::Truncated {
                at: Offset(100),
                need: 1
            })
        );
        let mut c = Cursor::new(&bytes, 0);
        assert_eq!(c.array::<2>(), Ok(&[0xAA, 0xBB]));
        assert_eq!(c.u64(), Ok(0x7DD4_02AC_0403_0201));
        c.set_pos(bytes.len() - 7);
        assert_eq!(
            c.u64(),
            Err(Error::Truncated {
                at: Offset(7),
                need: 8
            })
        );
    }
}
