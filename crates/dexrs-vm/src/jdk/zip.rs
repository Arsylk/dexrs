//! Pure-Rust `java.util.zip.CRC32` (IEEE 802.3) and `java.util.zip.Adler32` (RFC 1950)
//! emulation over [`Obj::Checksum`].

use super::{Host, JdkMember, arg, bytes, int, ok_long};
use crate::refusal::{EvalResult, Reason, refuse};
use crate::value::{ChecksumKind, EvalValue, Obj};

type R = EvalResult<Option<EvalValue>>;

/// Precomputed IEEE 802.3 reflected CRC-32 table (polynomial `0xEDB8_8320`).
#[allow(
    clippy::indexing_slicing,
    reason = "compile-time 256-entry IEEE 802.3 CRC-32 lookup table"
)]
const CRC32_TABLE: [u32; 256] = {
    let mut table = [0u32; 256];
    let mut i = 0usize;
    while i < 256 {
        let mut c = i as u32;
        let mut k = 0;
        while k < 8 {
            c = if c & 1 != 0 {
                0xEDB8_8320 ^ (c >> 1)
            } else {
                c >> 1
            };
            k += 1;
        }
        table[i] = c;
        i += 1;
    }
    table
};

/// Updates an IEEE 802.3 CRC-32 state with `data`.
#[must_use]
pub fn crc32_update(state: u32, data: &[u8]) -> u32 {
    let mut crc = !state;
    for &b in data {
        let idx = ((crc ^ u32::from(b)) & 0xff) as usize;
        let entry = CRC32_TABLE.get(idx).copied().unwrap_or(0);
        crc = entry ^ (crc >> 8);
    }
    !crc
}

/// Updates an RFC 1950 Adler-32 state with `data`.
#[must_use]
pub fn adler32_update(state: u32, data: &[u8]) -> u32 {
    const MOD_ADLER: u32 = 65_521;
    // Largest run length guaranteed not to overflow u32 for s2.
    const NMAX: usize = 5552;
    let mut s1 = state & 0xffff;
    let mut s2 = (state >> 16) & 0xffff;
    for chunk in data.chunks(NMAX) {
        for &b in chunk {
            s1 += u32::from(b);
            s2 += s1;
        }
        s1 %= MOD_ADLER;
        s2 %= MOD_ADLER;
    }
    (s2 << 16) | s1
}

/// Updates a checksum state from Java signed bytes (`i8`) without allocating a copy.
fn update_signed(kind: ChecksumKind, state: u32, data: &[i8]) -> u32 {
    match kind {
        ChecksumKind::Crc32 => {
            let mut crc = !state;
            for &b in data {
                let idx = ((crc ^ u32::from(b as u8)) & 0xff) as usize;
                let entry = CRC32_TABLE.get(idx).copied().unwrap_or(0);
                crc = entry ^ (crc >> 8);
            }
            !crc
        }
        ChecksumKind::Adler32 => {
            const MOD_ADLER: u32 = 65_521;
            const NMAX: usize = 5552;
            let mut s1 = state & 0xffff;
            let mut s2 = (state >> 16) & 0xffff;
            for chunk in data.chunks(NMAX) {
                for &b in chunk {
                    s1 += u32::from(b as u8);
                    s2 += s1;
                }
                s1 %= MOD_ADLER;
                s2 %= MOD_ADLER;
            }
            (s2 << 16) | s1
        }
    }
}

/// The `java.util.zip.CRC32` and `java.util.zip.Adler32` members whose home is Rust.
pub(crate) fn checksum_member(host: &mut dyn Host, m: &JdkMember, args: &[EvalValue]) -> R {
    if m.name == "<init>" {
        let kind = match (m.class, m.descriptor) {
            ("Ljava/util/zip/CRC32;", "()V") => ChecksumKind::Crc32,
            ("Ljava/util/zip/Adler32;", "()V") => ChecksumKind::Adler32,
            _ => return refuse(Reason::Unmodelled, "Checksum.<init>"),
        };
        return super::strings::construct(
            host,
            args,
            Obj::Checksum {
                kind,
                state: kind.initial(),
            },
        );
    }

    let recv = arg(args, 0)?;
    let EvalValue::Ref(id) = *recv else {
        return match recv {
            v if v.is_null() => refuse(Reason::Throws, "null checksum"),
            EvalValue::Opaque(_) => refuse(Reason::Opaque, "opaque checksum"),
            _ => refuse(Reason::Unmodelled, "not a Checksum"),
        };
    };

    let (kind, state) = match host.heap().get(id) {
        Some(Obj::Checksum { kind, state }) => (*kind, *state),
        _ => return refuse(Reason::Unmodelled, "not a Checksum"),
    };

    match (m.name, m.descriptor) {
        ("update", "(I)V") => {
            let b = int(args, 1)? as u8;
            host.charge(1)?;
            let next = match kind {
                ChecksumKind::Crc32 => crc32_update(state, &[b]),
                ChecksumKind::Adler32 => adler32_update(state, &[b]),
            };
            if let Some(Obj::Checksum { state: s, .. }) = host.heap_mut().get_mut(id) {
                *s = next;
            }
            Ok(None)
        }
        ("update", "([B)V") => {
            let data = bytes(host, args, 1)?;
            host.charge(data.len() as u64)?;
            let next = update_signed(kind, state, &data);
            if let Some(Obj::Checksum { state: s, .. }) = host.heap_mut().get_mut(id) {
                *s = next;
            }
            Ok(None)
        }
        ("update", "([BII)V") => {
            let data = bytes(host, args, 1)?;
            let (start, end) = super::range_of(int(args, 2)?, int(args, 3)?, data.len())?;
            let slice = data.get(start..end).unwrap_or(&[]);
            host.charge(slice.len() as u64)?;
            let next = update_signed(kind, state, slice);
            if let Some(Obj::Checksum { state: s, .. }) = host.heap_mut().get_mut(id) {
                *s = next;
            }
            Ok(None)
        }
        ("getValue", "()J") => ok_long(i64::from(state)),
        ("reset", "()V") => {
            if let Some(Obj::Checksum { state: s, .. }) = host.heap_mut().get_mut(id) {
                *s = kind.initial();
            }
            Ok(None)
        }
        _ => refuse(Reason::Unmodelled, "Checksum member"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crc32_and_adler32_match_standard_vectors() {
        assert_eq!(crc32_update(0, b""), 0);
        assert_eq!(crc32_update(0, b"123456789"), 0xCBF4_3926);
        // Incremental matches one-shot.
        let part = crc32_update(0, b"1234");
        assert_eq!(crc32_update(part, b"56789"), 0xCBF4_3926);

        assert_eq!(adler32_update(1, b""), 1);
        assert_eq!(adler32_update(1, b"Wikipedia"), 0x11E6_0398);
        let apart = adler32_update(1, b"Wiki");
        assert_eq!(adler32_update(apart, b"pedia"), 0x11E6_0398);
        // Multi-chunk Adler-32 (> 5552 bytes) matches byte-by-byte.
        let big = vec![0xABu8; 12_000];
        let one_shot = adler32_update(1, &big);
        let mut by_byte = 1u32;
        for &b in &big {
            by_byte = adler32_update(by_byte, &[b]);
        }
        assert_eq!(one_shot, by_byte);
    }
}
