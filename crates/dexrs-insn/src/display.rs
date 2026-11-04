//! `dexdump`-style text for instructions. The documentation of `Insn` states the rules.

use core::fmt::{self, Write};

use crate::format::Format;
use crate::insn::{CodeUnit, Insn};
use crate::opcode::{Opcode, RefKind};

impl fmt::Display for Insn {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.is_payload() {
            let label = match self.opcode() {
                Opcode::PackedSwitchPayload => "packed-switch-data",
                Opcode::SparseSwitchPayload => "sparse-switch-data",
                _ => "array-data",
            };
            return write!(f, "{label} ({} units)", self.units());
        }
        if self.opcode() == Opcode::Nop {
            return f.write_str("nop // spacer");
        }
        f.write_str(self.name())?;
        let (va, vb, vc) = (self.va(), self.vb(), self.vc());
        let lit = self.literal();
        match self.format() {
            Format::F10x | Format::Payload => Ok(()),
            Format::F12x | Format::F22x | Format::F32x => write!(f, " v{va}, v{vb}"),
            // `dexdump` casts the literal to `u1` for 11n and to `u2` for 21s.
            Format::F11n => write!(f, " v{va}, #int {lit} // #{:x}", low8(lit)),
            Format::F21s => write!(f, " v{va}, #int {lit} // #{:x}", low16(lit)),
            Format::F11x => write!(f, " v{va}"),
            Format::F10t | Format::F20t => branch(f, " ", self.at(), self.target()),
            Format::F20bc => write!(f, " {lit}, {:04x}", self.raw_index()),
            Format::F21t => {
                write!(f, " v{va},")?;
                branch(f, " ", self.at(), self.target())
            }
            Format::F21h => {
                if self.opcode() == Opcode::ConstWideHigh16 {
                    write!(f, " v{va}, #long {lit} // #{:x}", low16(lit >> 48))
                } else {
                    write!(f, " v{va}, #int {lit} // #{:x}", low16(lit >> 16))
                }
            }
            Format::F21c => {
                write!(f, " v{va}, ")?;
                index(f, self, 4)
            }
            Format::F31c => {
                write!(f, " v{va}, ")?;
                index(f, self, 8)
            }
            Format::F23x => write!(f, " v{va}, v{vb}, v{vc}"),
            Format::F22b => write!(f, " v{va}, v{vb}, #int {lit} // #{:02x}", low8(lit)),
            Format::F22t => {
                write!(f, " v{va}, v{vb},")?;
                branch(f, " ", self.at(), self.target())
            }
            Format::F22s => write!(f, " v{va}, v{vb}, #int {lit} // #{:04x}", low16(lit)),
            Format::F22c => {
                write!(f, " v{va}, v{vb}, ")?;
                index(f, self, 4)
            }
            Format::F22cs => write!(f, " v{va}, v{vb}, [obj+{:04x}]", self.raw_index()),
            Format::F30t => write!(f, " #{:08x}", unsigned(self.target())),
            Format::F31i => {
                write!(f, " v{va}, #float ")?;
                percent_g(f, f64::from(f32::from_bits(low32(lit))))?;
                write!(f, " // #{:08x}", low32(lit))
            }
            Format::F31t => {
                let rel = unsigned(self.target());
                write!(
                    f,
                    " v{va}, {:08x} // +{rel:08x}",
                    self.at().0.wrapping_add(rel)
                )
            }
            Format::F35c
            | Format::F35ms
            | Format::F35mi
            | Format::F45cc
            | Format::F3rc
            | Format::F3rms
            | Format::F3rmi
            | Format::F4rcc => {
                f.write_str(" {")?;
                for (i, reg) in self.arg_regs().enumerate() {
                    if i > 0 {
                        f.write_str(", ")?;
                    }
                    write!(f, "v{reg}")?;
                }
                f.write_str("}, ")?;
                index(f, self, 4)
            }
            Format::F51l => {
                write!(f, " v{va}, #double ")?;
                percent_g(f, f64::from_bits(unsigned64(lit)))?;
                write!(f, " // #{:016x}", unsigned64(lit))
            }
        }
    }
}

/// Writes ` TTTT // +OOOO` (or `-OOOO`): the absolute target as `dexdump` computes it
/// with wrapping 32-bit arithmetic, then the signed offset.
fn branch(f: &mut fmt::Formatter<'_>, sep: &str, at: CodeUnit, rel: i32) -> fmt::Result {
    let abs = at.0.wrapping_add(unsigned(rel));
    let sign = if rel < 0 { '-' } else { '+' };
    write!(f, "{sep}{abs:04x} // {sign}{:04x}", rel.unsigned_abs())
}

/// Writes the index operand as `kind@IIII`, with the prototype of `45cc`/`4rcc` after it
/// and the `dexdump` spellings of the suggested-only formats.
fn index(f: &mut fmt::Formatter<'_>, insn: &Insn, width: usize) -> fmt::Result {
    let idx = insn.raw_index();
    match insn.format() {
        Format::F35ms | Format::F3rms => write!(f, "[{idx:0width$x}] // vtable #{idx:0width$x}"),
        Format::F35mi | Format::F3rmi => write!(f, "[{idx:0width$x}] // inline #{idx:0width$x}"),
        _ => {
            let kind = insn.index().map_or(RefKind::None, |(kind, _)| kind);
            write!(f, "{kind}@{idx:0width$x}")?;
            if let Some(proto) = insn.proto_index() {
                write!(f, ", proto@{proto:0width$x}")?;
            }
            Ok(())
        }
    }
}

/// The low byte of a literal, as C's `(u1)` cast.
fn low8(v: i64) -> u8 {
    v.to_le_bytes()[0]
}

/// The low 16 bits of a literal, as C's `(u2)` cast.
fn low16(v: i64) -> u16 {
    let [b0, b1, ..] = v.to_le_bytes();
    u16::from_le_bytes([b0, b1])
}

/// The low 32 bits of a literal, as C's `(u4)` cast.
fn low32(v: i64) -> u32 {
    let [b0, b1, b2, b3, ..] = v.to_le_bytes();
    u32::from_le_bytes([b0, b1, b2, b3])
}

/// The bits of a signed offset as an unsigned value.
fn unsigned(v: i32) -> u32 {
    u32::from_ne_bytes(v.to_ne_bytes())
}

/// The bits of a 64-bit literal as an unsigned value.
fn unsigned64(v: i64) -> u64 {
    u64::from_ne_bytes(v.to_ne_bytes())
}

/// A fixed-capacity text buffer for formatting intermediate numbers without allocating.
struct Buf<const N: usize> {
    bytes: [u8; N],
    len: usize,
}

impl<const N: usize> Buf<N> {
    const fn new() -> Self {
        Buf {
            bytes: [0; N],
            len: 0,
        }
    }

    fn as_str(&self) -> Result<&str, fmt::Error> {
        let text = self.bytes.get(..self.len).ok_or(fmt::Error)?;
        core::str::from_utf8(text).map_err(|_| fmt::Error)
    }
}

impl<const N: usize> Write for Buf<N> {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        let end = self.len.checked_add(s.len()).ok_or(fmt::Error)?;
        self.bytes
            .get_mut(self.len..end)
            .ok_or(fmt::Error)?
            .copy_from_slice(s.as_bytes());
        self.len = end;
        Ok(())
    }
}

/// Writes `v` as C's `printf("%g")` does: six significant digits, fixed notation when
/// the decimal exponent is in `-4..6` and scientific notation otherwise, trailing zeros
/// removed, `inf`/`-inf` for infinities and `nan`/`-nan` by sign bit for NaNs (the
/// glibc spelling that `dexdump` output carries).
pub(crate) fn percent_g(f: &mut fmt::Formatter<'_>, v: f64) -> fmt::Result {
    if v.is_nan() {
        return f.write_str(if v.is_sign_negative() { "-nan" } else { "nan" });
    }
    if v.is_infinite() {
        return f.write_str(if v.is_sign_negative() { "-inf" } else { "inf" });
    }
    // The exponent after rounding to six significant digits picks the notation.
    let mut sci = Buf::<32>::new();
    write!(sci, "{v:.5e}")?;
    let text = sci.as_str()?;
    let (mantissa, exponent) = text.split_once('e').ok_or(fmt::Error)?;
    let exponent: i32 = exponent.parse().map_err(|_| fmt::Error)?;
    if (-4..6).contains(&exponent) {
        let precision = usize::try_from(5 - exponent).map_err(|_| fmt::Error)?;
        let mut fixed = Buf::<32>::new();
        write!(fixed, "{v:.precision$}")?;
        f.write_str(strip_trailing_zeros(fixed.as_str()?))
    } else {
        f.write_str(strip_trailing_zeros(mantissa))?;
        let sign = if exponent < 0 { '-' } else { '+' };
        write!(f, "e{sign}{:02}", exponent.unsigned_abs())
    }
}

/// Removes trailing zeros of a fractional part, and the point if nothing remains of it.
fn strip_trailing_zeros(s: &str) -> &str {
    if !s.contains('.') {
        return s;
    }
    let s = s.trim_end_matches('0');
    s.strip_suffix('.').unwrap_or(s)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::string::{String, ToString};

    struct G(f64);

    impl fmt::Display for G {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            percent_g(f, self.0)
        }
    }

    fn g(v: f64) -> String {
        G(v).to_string()
    }

    #[test]
    fn percent_g_matches_c_for_the_oracle_values() {
        assert_eq!(g(f64::from_bits(0x4009_21fb_5444_2d18)), "3.14159");
        assert_eq!(g(f64::from_bits(0x0000_0000_dead_beef)), "1.84579e-314");
        assert_eq!(g(f64::from_bits(0x0123_4567_89ab_cdef)), "3.5127e-303");
        assert_eq!(g(f64::from(f32::from_bits(0x0000_ffff))), "9.18341e-41");
        assert_eq!(g(f64::from(f32::from_bits(0x075b_cd15))), "1.6536e-34");
        assert_eq!(g(f64::from(f32::from_bits(0xf8a4_32eb))), "-2.66428e+34");
        assert_eq!(g(f64::from(f32::from_bits(0x0001_86a0))), "1.4013e-40");
        assert_eq!(g(f64::from(f32::from_bits(0xfffe_7960))), "-nan");
        assert_eq!(g(f64::from(f32::from_bits(0x7fc0_0000))), "nan");
        assert_eq!(g(f64::INFINITY), "inf");
        assert_eq!(g(f64::NEG_INFINITY), "-inf");
    }

    #[test]
    fn percent_g_notation_boundaries() {
        assert_eq!(g(0.0), "0");
        assert_eq!(g(-0.0), "-0");
        assert_eq!(g(1.0), "1");
        assert_eq!(g(42.0), "42");
        assert_eq!(g(0.5), "0.5");
        assert_eq!(g(100_000.0), "100000");
        assert_eq!(g(1_000_000.0), "1e+06");
        assert_eq!(g(999_999.5), "1e+06");
        assert_eq!(g(123_456.7), "123457");
        assert_eq!(g(0.0001), "0.0001");
        assert_eq!(g(0.000_01), "1e-05");
        assert_eq!(g(0.000_123_456_789), "0.000123457");
        assert_eq!(g(-1.5e300), "-1.5e+300");
        assert_eq!(g(2.5e-10), "2.5e-10");
        assert_eq!(g(f64::from(f32::MAX)), "3.40282e+38");
    }

    #[test]
    fn low_bits_and_unsigned_views() {
        assert_eq!(low8(-1), 0xff);
        assert_eq!(low16(-42), 0xffd6);
        assert_eq!(low32(i64::from(i32::MIN)), 0x8000_0000);
        assert_eq!(unsigned(-1), 0xffff_ffff);
        assert_eq!(unsigned64(-1), u64::MAX);
        assert_eq!(strip_trailing_zeros("42.0000"), "42");
        assert_eq!(strip_trailing_zeros("100000"), "100000");
        assert_eq!(strip_trailing_zeros("0.5000"), "0.5");
    }

    #[test]
    fn buf_rejects_overflow_instead_of_panicking() {
        let mut b = Buf::<4>::new();
        assert!(b.write_str("abcd").is_ok());
        assert!(b.write_str("e").is_err());
        assert_eq!(b.as_str(), Ok("abcd"));
    }
}
