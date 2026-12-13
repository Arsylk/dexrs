//! `java.security.MessageDigest` for MD5 (RFC 1321), SHA-1 (FIPS 180-4), and the SHA-2
//! algorithms through `sha2` (`docs/DEOBF.md` §3.2 "`MessageDigest`"; the plugin's
//! `MessageDigestHandler`). An algorithm folds only when Android's `MessageDigest` table
//! lists it at every API level from `min-sdk` on (§3.4): MD5, SHA-1, SHA-256, SHA-384 and
//! SHA-512 from 1, SHA-224 for API 1 to 8 and from 22, and SHA-512/224 and SHA-512/256 not
//! at all, so those two refuse (the original throws `NoSuchAlgorithmException` where the
//! device lacks them).

use std::rc::Rc;

use sha2::Digest as _;

use super::{Host, JdkMember, arg, bytes, int, new_array, ok_bool, ok_int, string};
use crate::refusal::{EvalResult, Reason, refuse};
use crate::value::{ArrData, DigestAlg, EvalValue, Obj};

type R = EvalResult<Option<EvalValue>>;

/// The digest algorithm `name` denotes on every release from `min_sdk` on, by Android's
/// table (`java/security/MessageDigest.java` of the API 37 sources).
#[must_use]
pub fn digest_by_name(name: &str, min_sdk: u32) -> Option<DigestAlg> {
    match name.to_ascii_uppercase().as_str() {
        "MD5" => Some(DigestAlg::Md5),
        "SHA-1" => Some(DigestAlg::Sha1),
        "SHA-224" if min_sdk >= 22 => Some(DigestAlg::Sha224),
        "SHA-256" => Some(DigestAlg::Sha256),
        "SHA-384" => Some(DigestAlg::Sha384),
        "SHA-512" => Some(DigestAlg::Sha512),
        _ => None,
    }
}

/// Pure-Rust RFC 1321 MD5 digest.
#[must_use]
pub fn md5(data: &[u8]) -> [u8; 16] {
    const K: [u32; 64] = [
        0xd76a_a478,
        0xe8c7_b756,
        0x2420_70db,
        0xc1bd_ceee,
        0xf57c_0faf,
        0x4787_c62a,
        0xa830_4613,
        0xfd46_9501,
        0x6980_98d8,
        0x8b44_f7af,
        0xffff_5bb1,
        0x895c_d7be,
        0x6b90_1122,
        0xfd98_7193,
        0xa679_438e,
        0x49b4_0821,
        0xf61e_2562,
        0xc040_b340,
        0x265e_5a51,
        0xe9b6_c7aa,
        0xd62f_105d,
        0x0244_1453,
        0xd8a1_e681,
        0xe7d3_fbc8,
        0x21e1_cde6,
        0xc337_07d6,
        0xf4d5_0d87,
        0x455a_14ed,
        0xa9e3_e905,
        0xfcef_a3f8,
        0x676f_02d9,
        0x8d2a_4c8a,
        0xfffa_3942,
        0x8771_f681,
        0x6d9d_6122,
        0xfde5_380c,
        0xa4be_ea44,
        0x4bde_cfa9,
        0xf6bb_4b60,
        0xbebf_bc70,
        0x289b_7ec6,
        0xeaa1_27fa,
        0xd4ef_3085,
        0x0488_1d05,
        0xd9d4_d039,
        0xe6db_99e5,
        0x1fa2_7cf8,
        0xc4ac_5665,
        0xf429_2244,
        0x432a_ff97,
        0xab94_23a7,
        0xfc93_a039,
        0x655b_59c3,
        0x8f0c_cc92,
        0xffef_f47d,
        0x8584_5dd1,
        0x6fa8_7e4f,
        0xfe2c_e6e0,
        0xa301_4314,
        0x4e08_11a1,
        0xf753_7e82,
        0xbd3a_f235,
        0x2ad7_d2bb,
        0xeb86_d391,
    ];
    const S: [u32; 64] = [
        7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 5, 9, 14, 20, 5, 9, 14, 20, 5,
        9, 14, 20, 5, 9, 14, 20, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 6, 10,
        15, 21, 6, 10, 15, 21, 6, 10, 15, 21, 6, 10, 15, 21,
    ];

    fn compress(state: &mut [u32; 4], block: &[u8]) {
        let mut m = [0u32; 16];
        for (slot, chunk) in m.iter_mut().zip(block.chunks_exact(4)) {
            if let Ok(bytes) = <[u8; 4]>::try_from(chunk) {
                *slot = u32::from_le_bytes(bytes);
            }
        }
        let [mut a, mut b, mut c, mut d] = *state;
        for (i, (&k, &s)) in K.iter().zip(S.iter()).enumerate() {
            let (f, g) = match i {
                0..=15 => ((b & c) | (!b & d), i),
                16..=31 => ((d & b) | (!d & c), (5 * i + 1) & 15),
                32..=47 => (b ^ c ^ d, (3 * i + 5) & 15),
                _ => (c ^ (b | !d), (7 * i) & 15),
            };
            let mg = m.get(g).copied().unwrap_or(0);
            let next_b = b.wrapping_add(
                a.wrapping_add(f)
                    .wrapping_add(k)
                    .wrapping_add(mg)
                    .rotate_left(s),
            );
            a = d;
            d = c;
            c = b;
            b = next_b;
        }
        state[0] = state[0].wrapping_add(a);
        state[1] = state[1].wrapping_add(b);
        state[2] = state[2].wrapping_add(c);
        state[3] = state[3].wrapping_add(d);
    }

    let mut state = [0x6745_2301_u32, 0xefcd_ab89, 0x98ba_dcfe, 0x1032_5476];
    let mut chunks = data.chunks_exact(64);
    for block in &mut chunks {
        compress(&mut state, block);
    }
    let rem = chunks.remainder();
    let mut pad = [0u8; 128];
    if let Some(dst) = pad.get_mut(..rem.len()) {
        dst.copy_from_slice(rem);
    }
    if let Some(slot) = pad.get_mut(rem.len()) {
        *slot = 0x80;
    }
    let pad_len = if rem.len() < 56 { 64 } else { 128 };
    let bit_len = (data.len() as u64).wrapping_mul(8);
    if let Some(len_slot) = pad.get_mut(pad_len - 8..pad_len) {
        len_slot.copy_from_slice(&bit_len.to_le_bytes());
    }
    if let Some(tail) = pad.get(..pad_len) {
        for block in tail.chunks_exact(64) {
            compress(&mut state, block);
        }
    }
    let mut out = [0u8; 16];
    for (dst, word) in out.chunks_exact_mut(4).zip(state) {
        dst.copy_from_slice(&word.to_le_bytes());
    }
    out
}

/// Pure-Rust FIPS 180-4 SHA-1 digest.
#[must_use]
pub fn sha1(data: &[u8]) -> [u8; 20] {
    fn compress(state: &mut [u32; 5], block: &[u8]) {
        let mut w = [0u32; 80];
        for (slot, chunk) in w.iter_mut().take(16).zip(block.chunks_exact(4)) {
            if let Ok(bytes) = <[u8; 4]>::try_from(chunk) {
                *slot = u32::from_be_bytes(bytes);
            }
        }
        for t in 16..80 {
            let v = (w.get(t - 3).copied().unwrap_or(0)
                ^ w.get(t - 8).copied().unwrap_or(0)
                ^ w.get(t - 14).copied().unwrap_or(0)
                ^ w.get(t - 16).copied().unwrap_or(0))
            .rotate_left(1);
            if let Some(slot) = w.get_mut(t) {
                *slot = v;
            }
        }
        let [mut a, mut b, mut c, mut d, mut e] = *state;
        for (t, &wt) in w.iter().enumerate() {
            let (f, k) = match t {
                0..=19 => ((b & c) | (!b & d), 0x5a82_7999_u32),
                20..=39 => (b ^ c ^ d, 0x6ed9_eba1),
                40..=59 => ((b & c) | (b & d) | (c & d), 0x8f1b_bcdc),
                _ => (b ^ c ^ d, 0xca62_c1d6),
            };
            let temp = a
                .rotate_left(5)
                .wrapping_add(f)
                .wrapping_add(e)
                .wrapping_add(k)
                .wrapping_add(wt);
            e = d;
            d = c;
            c = b.rotate_left(30);
            b = a;
            a = temp;
        }
        state[0] = state[0].wrapping_add(a);
        state[1] = state[1].wrapping_add(b);
        state[2] = state[2].wrapping_add(c);
        state[3] = state[3].wrapping_add(d);
        state[4] = state[4].wrapping_add(e);
    }

    let mut state = [
        0x6745_2301_u32,
        0xefcd_ab89,
        0x98ba_dcfe,
        0x1032_5476,
        0xc3d2_e1f0,
    ];
    let mut chunks = data.chunks_exact(64);
    for block in &mut chunks {
        compress(&mut state, block);
    }
    let rem = chunks.remainder();
    let mut pad = [0u8; 128];
    if let Some(dst) = pad.get_mut(..rem.len()) {
        dst.copy_from_slice(rem);
    }
    if let Some(slot) = pad.get_mut(rem.len()) {
        *slot = 0x80;
    }
    let pad_len = if rem.len() < 56 { 64 } else { 128 };
    let bit_len = (data.len() as u64).wrapping_mul(8);
    if let Some(len_slot) = pad.get_mut(pad_len - 8..pad_len) {
        len_slot.copy_from_slice(&bit_len.to_be_bytes());
    }
    if let Some(tail) = pad.get(..pad_len) {
        for block in tail.chunks_exact(64) {
            compress(&mut state, block);
        }
    }
    let mut out = [0u8; 20];
    for (dst, word) in out.chunks_exact_mut(4).zip(state) {
        dst.copy_from_slice(&word.to_be_bytes());
    }
    out
}

/// The digest of `data`.
#[must_use]
pub fn digest(alg: DigestAlg, data: &[u8]) -> Vec<u8> {
    match alg {
        DigestAlg::Md5 => md5(data).to_vec(),
        DigestAlg::Sha1 => sha1(data).to_vec(),
        DigestAlg::Sha224 => sha2::Sha224::digest(data).to_vec(),
        DigestAlg::Sha256 => sha2::Sha256::digest(data).to_vec(),
        DigestAlg::Sha384 => sha2::Sha384::digest(data).to_vec(),
        DigestAlg::Sha512 => sha2::Sha512::digest(data).to_vec(),
        DigestAlg::Sha512_224 => sha2::Sha512_224::digest(data).to_vec(),
        DigestAlg::Sha512_256 => sha2::Sha512_256::digest(data).to_vec(),
    }
}

fn length(alg: DigestAlg) -> i32 {
    match alg {
        DigestAlg::Md5 => 16,
        DigestAlg::Sha1 => 20,
        DigestAlg::Sha224 | DigestAlg::Sha512_224 => 28,
        DigestAlg::Sha256 | DigestAlg::Sha512_256 => 32,
        DigestAlg::Sha384 => 48,
        DigestAlg::Sha512 => 64,
    }
}

/// The `MessageDigest` members whose home is Rust.
pub(crate) fn digest_member(host: &mut dyn Host, m: &JdkMember, args: &[EvalValue]) -> R {
    match m.name {
        "getInstance" => {
            let name = string(host, args, 0)?;
            let text = String::from_utf16(&name)
                .map_err(|_| crate::refusal::Refusal::new(Reason::Unmodelled, "name"))?;
            let Some(alg) = digest_by_name(&text, host.opts().min_sdk) else {
                return refuse(Reason::HelperAbsent, "digest algorithm");
            };
            return host
                .heap_mut()
                .alloc(Obj::Digest {
                    alg,
                    name,
                    data: Vec::new(),
                })
                .map(|id| Some(EvalValue::Ref(id)));
        }
        "isEqual" => {
            let (a, b) = (bytes(host, args, 0)?, bytes(host, args, 1)?);
            return ok_bool(a == b);
        }
        _ => {}
    }
    let EvalValue::Ref(id) = arg(args, 0)? else {
        return refuse(Reason::Throws, "null digest");
    };
    let id = *id;
    let (alg, name) = match host.heap().get(id) {
        Some(Obj::Digest { alg, name, .. }) => (*alg, Rc::clone(name)),
        _ => return refuse(Reason::Unmodelled, "not a MessageDigest"),
    };
    // The input is fed in place: an `update` costs what it adds, never a copy of what the
    // digest already holds.
    match (m.name, m.descriptor) {
        ("update", "(B)V") => {
            let b = int(args, 1)? as u8;
            host.heap_mut().charge(1)?;
            input(host, id)?.push(b);
            Ok(None)
        }
        ("update", "([B)V") => {
            let b = bytes(host, args, 1)?;
            host.heap_mut().charge(b.len())?;
            input(host, id)?.extend(b.iter().map(|&x| x as u8));
            Ok(None)
        }
        ("update", "([BII)V") => {
            let b = bytes(host, args, 1)?;
            let (s, e) = super::range_of(int(args, 2)?, int(args, 3)?, b.len())?;
            host.heap_mut().charge(e - s)?;
            input(host, id)?.extend(b.get(s..e).unwrap_or(&[]).iter().map(|&x| x as u8));
            Ok(None)
        }
        ("digest", "()[B" | "([B)[B") => {
            if m.descriptor == "([B)[B" {
                let b = bytes(host, args, 1)?;
                host.heap_mut().charge(b.len())?;
                input(host, id)?.extend(b.iter().map(|&x| x as u8));
            }
            let n = input(host, id)?.len();
            host.charge(n as u64)?;
            let data = std::mem::take(input(host, id)?);
            let out = digest(alg, &data);
            new_array(
                host,
                "[B",
                ArrData::B(out.iter().map(|&x| x as i8).collect()),
            )
        }
        ("reset", _) => {
            input(host, id)?.clear();
            Ok(None)
        }
        ("getAlgorithm", _) => super::new_string(host, name),
        ("getDigestLength", _) => ok_int(length(alg)),
        _ => refuse(Reason::Unmodelled, "MessageDigest member"),
    }
}

/// The input digest `id` holds, mutably.
fn input(host: &mut dyn Host, id: crate::value::ObjId) -> EvalResult<&mut Vec<u8>> {
    match host.heap_mut().get_mut(id) {
        Some(Obj::Digest { data, .. }) => Ok(data),
        _ => refuse(Reason::Unmodelled, "not a MessageDigest"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hex(bytes: &[u8]) -> String {
        let mut out = String::with_capacity(bytes.len() * 2);
        for b in bytes {
            use std::fmt::Write as _;
            let _ = write!(out, "{b:02x}");
        }
        out
    }

    #[test]
    fn android_table_decides_the_algorithms() {
        assert_eq!(digest_by_name("md5", 1), Some(DigestAlg::Md5));
        assert_eq!(digest_by_name("MD5", 30), Some(DigestAlg::Md5));
        assert_eq!(digest_by_name("SHA-1", 1), Some(DigestAlg::Sha1));
        assert_eq!(digest_by_name("sha-1", 21), Some(DigestAlg::Sha1));
        assert_eq!(digest_by_name("sha", 1), None);
        assert_eq!(digest_by_name("SHA1", 21), None);
        assert_eq!(digest_by_name("sha-256", 1), Some(DigestAlg::Sha256));
        assert_eq!(digest_by_name("SHA-224", 21), None);
        assert_eq!(digest_by_name("SHA-224", 22), Some(DigestAlg::Sha224));
        assert_eq!(digest_by_name("SHA-512/256", 30), None);
        assert_eq!(digest_by_name("MD2", 30), None);
        let abc = digest(DigestAlg::Sha256, b"abc");
        assert_eq!(abc[..4], [0xba, 0x78, 0x16, 0xbf]);
        assert_eq!(digest(DigestAlg::Sha512_224, b"").len(), 28);
    }

    #[test]
    fn md5_and_sha1_match_official_vectors() {
        assert_eq!(hex(&md5(b"")), "d41d8cd98f00b204e9800998ecf8427e");
        assert_eq!(hex(&md5(b"abc")), "900150983cd24fb0d6963f7d28e17f72");
        assert_eq!(
            hex(&md5(b"message digest")),
            "f96b697d7cb7938d525a2f31aaf161d0"
        );
        // Multi-block and 56-byte boundary (triggers 2-block padding).
        assert_eq!(
            hex(&md5(
                b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"
            )),
            "8215ef0796a20bcaaae116d3876c664a"
        );
        assert_eq!(hex(&sha1(b"")), "da39a3ee5e6b4b0d3255bfef95601890afd80709");
        assert_eq!(
            hex(&sha1(b"abc")),
            "a9993e364706816aba3e25717850c26c9cd0d89d"
        );
        assert_eq!(
            hex(&sha1(
                b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"
            )),
            "84983e441c3bd26ebaae4aa1f95129e5e54670f1"
        );
    }
}
