//! `BitEncoding`: how the Kotlin compiler stores the protobuf bytes of `kotlin.Metadata`
//! in the string array `d1`.
//!
//! This is `org.jetbrains.kotlin.metadata.jvm.deserialization.BitEncoding.decodeBytes`
//! of the Kotlin compiler. JVM annotation strings cannot hold arbitrary bytes, so the
//! compiler writes them in one of two modes, told apart by the first UTF-16 unit of the
//! first string:
//!
//! - **UTF-8 mode** (the default since Kotlin 1.4.20): the first unit is
//!   [`UTF8_MODE_MARKER`] (`U+0000`), and every following unit carries one byte in its
//!   low eight bits.
//! - **7-bit mode** (older compilers, and newer ones run with
//!   `-Dkotlin.jvm.serialization.use8to7=true`): the first unit is
//!   [`EIGHT_TO_SEVEN_MODE_MARKER`] (`U+FFFF`), or there is no marker at all when the
//!   data fit in one string. Every unit carries seven bits, stored plus one modulo 128;
//!   the bits are concatenated least significant first and cut into bytes, and the
//!   leftover bits, fewer than eight, are padding.
//!
//! Decoding cannot fail: every input decodes to some bytes, exactly as the compiler's
//! decoder does. Whether those bytes are valid metadata is the protobuf reader's
//! concern.

/// The first UTF-16 unit of UTF-8 mode data.
pub const UTF8_MODE_MARKER: u16 = 0x0000;

/// The first UTF-16 unit of 7-bit mode data that spans more than one string.
pub const EIGHT_TO_SEVEN_MODE_MARKER: u16 = 0xFFFF;

/// Decodes the strings of `d1`, each given as its UTF-16 code units, into the bytes
/// they encode.
#[must_use]
pub fn decode_bytes<S: AsRef<[u16]>>(strings: &[S]) -> Vec<u8> {
    let first = strings.first().and_then(|s| s.as_ref().first().copied());
    let (skip_first_unit, utf8) = match first {
        Some(UTF8_MODE_MARKER) => (true, true),
        Some(EIGHT_TO_SEVEN_MODE_MARKER) => (true, false),
        _ => (false, false),
    };
    let units = strings
        .iter()
        .flat_map(|s| s.as_ref().iter().copied())
        .skip(usize::from(skip_first_unit));
    if utf8 {
        // stringsToBytes: each unit's low eight bits.
        return units.map(|u| u as u8).collect();
    }
    // combineStringArrayIntoBytes takes each unit's low eight bits, addModuloByte(0x7f)
    // subtracts one modulo 128, and decode7to8 concatenates the seven-bit groups.
    let total: usize = strings.iter().map(|s| s.as_ref().len()).sum();
    let groups = total.saturating_sub(usize::from(skip_first_unit));
    let mut out = Vec::with_capacity(groups / 8 * 7 + groups % 8 * 7 / 8);
    let mut acc = 0u32;
    let mut bits = 0u32;
    for u in units {
        let group = (u32::from(u as u8) + 0x7F) & 0x7F;
        acc |= group << bits;
        bits += 7;
        if bits >= 8 {
            out.push(acc as u8);
            acc >>= 8;
            bits -= 8;
        }
    }
    out
}

/// Decodes `d1` given as Rust strings. A convenience over [`decode_bytes`] for data that
/// holds no lone surrogates, which a `&str` cannot.
#[must_use]
pub fn decode_str_bytes<S: AsRef<str>>(strings: &[S]) -> Vec<u8> {
    let units: Vec<Vec<u16>> = strings
        .iter()
        .map(|s| s.as_ref().encode_utf16().collect())
        .collect();
    decode_bytes(&units)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The 7-bit encoder of the compiler (`encode8to7`, `addModuloByte(1)` and
    /// `splitBytesToStringArray`), as test support for the decoder.
    pub(crate) fn encode_7bit(data: &[u8]) -> Vec<Vec<u16>> {
        let mut groups = Vec::new();
        let mut acc = 0u32;
        let mut bits = 0u32;
        for &b in data {
            acc |= u32::from(b) << bits;
            bits += 8;
            while bits >= 7 {
                groups.push((acc & 0x7F) as u8);
                acc >>= 7;
                bits -= 7;
            }
        }
        if bits > 0 {
            groups.push((acc & 0x7F) as u8);
        }
        for g in &mut groups {
            *g = (*g + 1) & 0x7F;
        }
        // splitBytesToStringArray with MAX_UTF8_INFO_LENGTH = 65535.
        let mut out: Vec<Vec<u16>> = Vec::new();
        let mut off = 0;
        let mut len = 2usize;
        let mut marker = false;
        for (i, &g) in groups.iter().enumerate() {
            if len >= 65534 {
                let mut s: Vec<u16> = groups[off..i].iter().map(|&b| u16::from(b)).collect();
                if !marker {
                    marker = true;
                    s.insert(0, EIGHT_TO_SEVEN_MODE_MARKER);
                }
                out.push(s);
                off = i;
                len = 0;
            }
            len += if g == 0 { 2 } else { 1 };
        }
        out.push(groups[off..].iter().map(|&b| u16::from(b)).collect());
        out
    }

    fn hex(s: &str) -> Vec<u8> {
        (0..s.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap())
            .collect()
    }

    /// Vectors printed by `tests/java/KmText.java vectors`, which runs the compiler's
    /// own `BitEncoding.encodeBytes` with `-Dkotlin.jvm.serialization.use8to7=true`:
    /// input bytes, then the UTF-16 units of each output string.
    const SEVEN_BIT_VECTORS: &[(&str, &[&[u16]])] = &[
        ("", &[&[]]),
        ("5a", &[&[0x5b, 0x1]]),
        ("5a7f", &[&[0x5b, 0x7f, 0x2]]),
        ("5a7fa4", &[&[0x5b, 0x7f, 0x12, 0x6]]),
        ("5a7fa4c9", &[&[0x5b, 0x7f, 0x12, 0x4e, 0xd]]),
        ("5a7fa4c9ee", &[&[0x5b, 0x7f, 0x12, 0x4e, 0x6d, 0x1e]]),
        (
            "5a7fa4c9ee13",
            &[&[0x5b, 0x7f, 0x12, 0x4e, 0x6d, 0x7e, 0x5]],
        ),
        (
            "5a7fa4c9ee1338",
            &[&[0x5b, 0x7f, 0x12, 0x4e, 0x6d, 0x7e, 0x5, 0x1d]],
        ),
        (
            "5a7fa4c9ee13385d",
            &[&[0x5b, 0x7f, 0x12, 0x4e, 0x6d, 0x7e, 0x5, 0x1d, 0x5e, 0x1]],
        ),
        (
            "5a7fa4c9ee13385d82",
            &[&[
                0x5b, 0x7f, 0x12, 0x4e, 0x6d, 0x7e, 0x5, 0x1d, 0x5e, 0x5, 0x3,
            ]],
        ),
        (
            "007f80ff017efe40",
            &[&[0x1, 0x7f, 0x2, 0x7d, 0x20, 0x41, 0x20, 0x0, 0x41, 0x1]],
        ),
    ];

    #[test]
    fn seven_bit_vectors_of_the_compiler_decode() {
        for (input, strings) in SEVEN_BIT_VECTORS {
            let want = hex(input);
            assert_eq!(decode_bytes(strings), want, "{input}");
            // The test encoder reproduces the compiler's output.
            let encoded = encode_7bit(&want);
            let as_slices: Vec<&[u16]> = encoded.iter().map(Vec::as_slice).collect();
            assert_eq!(&as_slices, strings, "{input}");
        }
    }

    #[test]
    fn seven_bit_mode_covers_every_byte_value() {
        let all: Vec<u8> = (0..=255).collect();
        assert_eq!(decode_bytes(&encode_7bit(&all)), all);
    }

    /// The long vector of `KmText.java vectors`: 150,000 bytes of xorshift output,
    /// which the compiler splits into three strings of 64,999, 65,040 and 41,391
    /// units, the first starting with the 7-bit marker. The SHA-256 of the strings
    /// as UTF-16LE is what the Java program printed.
    #[test]
    fn seven_bit_mode_spans_strings_after_the_marker() {
        use sha2::{Digest, Sha256};
        let mut x: u64 = 0x9E37_79B9_7F4A_7C15;
        let big: Vec<u8> = (0..150_000)
            .map(|_| {
                x ^= x << 13;
                x ^= x >> 7;
                x ^= x << 17;
                x as u8
            })
            .collect();
        let strings = encode_7bit(&big);
        let lens: Vec<usize> = strings.iter().map(Vec::len).collect();
        assert_eq!(lens, [64_999, 65_040, 41_391]);
        assert_eq!(strings[0][0], EIGHT_TO_SEVEN_MODE_MARKER);
        let mut h = Sha256::new();
        for s in &strings {
            for u in s {
                h.update(u.to_le_bytes());
            }
        }
        let digest = h.finalize().iter().fold(String::new(), |mut s, b| {
            use std::fmt::Write as _;
            let _ = write!(s, "{b:02x}");
            s
        });
        assert_eq!(
            digest,
            "405c5bf27e8168dcc6c40176ec4298d41229ae85018286fe15397caa19efb3d7"
        );
        assert_eq!(decode_bytes(&strings), big);
    }

    #[test]
    fn utf8_mode_takes_the_low_byte_of_each_unit() {
        let strings: &[&[u16]] = &[&[0x0000, 0x28, 0x0A, 0xFF, 0x80], &[0x00, 0x7F]];
        assert_eq!(decode_bytes(strings), [0x28, 0x0A, 0xFF, 0x80, 0x00, 0x7F]);
        // Units above 0xFF keep only their low byte, as the compiler's cast does.
        let strings: &[&[u16]] = &[&[0x0000, 0x0141, 0xD800]];
        assert_eq!(decode_bytes(strings), [0x41, 0x00]);
        // The marker alone is empty data.
        assert_eq!(decode_bytes(&[[0x0000u16]]), Vec::<u8>::new());
    }

    #[test]
    fn first_string_decides_the_mode() {
        // An empty first string carries no marker: the data are 7-bit.
        let strings: &[&[u16]] = &[&[], &[0x5b, 0x1]];
        assert_eq!(decode_bytes(strings), [0x5a]);
        // No strings at all.
        assert_eq!(decode_bytes::<&[u16]>(&[]), Vec::<u8>::new());
        // A marker in a later string is data, not a mode switch: the three units
        // 5b 01 00 are 7-bit groups 5a 00 7f, which decode7to8 cuts into 7 * 3 / 8 = 2
        // bytes, 5a and (00 >> 1) | (7f & 3) << 6 = c0.
        let strings: &[&[u16]] = &[&[0x5b, 0x1], &[0x0000]];
        assert_eq!(decode_bytes(strings), [0x5a, 0xc0]);
    }

    #[test]
    fn fixture_data_decode_as_kotlin_decodes_them() {
        // The start of d1 of fx/kotlin/basics/Account (kotlin-basics.dex), whose
        // decoded bytes the Java harness printed as 280a0218020a0210000a00...
        let d1 = "\u{0}(\n\u{2}\u{18}\u{2}\n\u{2}\u{10}\u{0}\n\u{0}";
        assert_eq!(decode_str_bytes(&[d1]), hex("280a0218020a0210000a00"));
    }
}
