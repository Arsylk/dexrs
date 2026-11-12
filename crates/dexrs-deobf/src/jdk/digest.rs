//! `java.security.MessageDigest` for the SHA-2 algorithms through `sha2`
//! (`docs/DEOBF.md` §3.2 "`MessageDigest`"; the plugin's `MessageDigestHandler`). An
//! algorithm folds only when Android's `MessageDigest` table lists it at every API level from
//! `min-sdk` on (§3.4): SHA-224 is listed for API 1 to 8 and from 22, SHA-256, SHA-384 and
//! SHA-512 from 1, and SHA-512/224 and SHA-512/256 not at all, so those two refuse (the
//! original throws `NoSuchAlgorithmException` where the device lacks them).

use std::rc::Rc;

use sha2::Digest as _;

use super::{Host, JdkMember, arg, bytes, int, new_array, ok_bool, ok_int, string};
use crate::refusal::{EvalResult, Reason, refuse};
use crate::value::{ArrData, DigestAlg, EvalValue, Obj};

type R = EvalResult<Option<EvalValue>>;

/// The SHA-2 algorithm `name` denotes on every release from `min_sdk` on, by Android's
/// table (`java/security/MessageDigest.java` of the API 37 sources).
#[must_use]
pub fn digest_by_name(name: &str, min_sdk: u32) -> Option<DigestAlg> {
    match name.to_ascii_uppercase().as_str() {
        "SHA-224" if min_sdk >= 22 => Some(DigestAlg::Sha224),
        "SHA-256" => Some(DigestAlg::Sha256),
        "SHA-384" => Some(DigestAlg::Sha384),
        "SHA-512" => Some(DigestAlg::Sha512),
        _ => None,
    }
}

/// The digest of `data`.
#[must_use]
pub fn digest(alg: DigestAlg, data: &[u8]) -> Vec<u8> {
    match alg {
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

    #[test]
    fn android_table_decides_the_algorithms() {
        assert_eq!(digest_by_name("sha-256", 1), Some(DigestAlg::Sha256));
        assert_eq!(digest_by_name("SHA-224", 21), None);
        assert_eq!(digest_by_name("SHA-224", 22), Some(DigestAlg::Sha224));
        assert_eq!(digest_by_name("SHA-512/256", 30), None);
        assert_eq!(digest_by_name("MD5", 30), None);
        let abc = digest(DigestAlg::Sha256, b"abc");
        assert_eq!(abc[..4], [0xba, 0x78, 0x16, 0xbf]);
        assert_eq!(digest(DigestAlg::Sha512_224, b"").len(), 28);
    }
}
