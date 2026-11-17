//! The appended-key decryptor (`docs/DEOBF.md` §11.2), an assumption mode: a candidate
//! method is read as "decrypt the blob with the configured transformation and the last
//! `key-tail-len` bytes as the key" (`Eval.tryDecrypt:73`), without interpreting its body.
//!
//! The decryption is one JVM-helper request composed of whitelisted members, so that the
//! helper's algorithm tables and the run's API range apply to it as to any `Cipher` the
//! evaluator builds (§3.4): `Cipher.doFinal([B)[B` on the recipe `Cipher.getInstance(<cipher>)`,
//! `init(DECRYPT_MODE, new SecretKeySpec(<key>, <algorithm>))`, with the ciphertext. The
//! plaintext is decoded as UTF-8 by §3.2's rule (malformed bytes are a discard, where the
//! plugin's `new String(.., UTF_8)` replaced them) and kept only when it is printable
//! ([`is_printable`], `Eval.isPrintable:181`): in this mode the printable test is part of the
//! assumption, not evidence (§6.1). [`Evaluator::appended_key`](crate::Evaluator::appended_key)
//! runs it; [`cipher_probe`] is the request the binary sends once at the start of a run to
//! report an unavailable `cipher`.

use dexrs_plugin::{BuildStep, JdkRequest, MemberRef, WireArray, WireValue};

use crate::refusal::Refusal;

/// `javax.crypto.Cipher`.
const CIPHER: &str = "Ljavax/crypto/Cipher;";
/// `javax.crypto.spec.SecretKeySpec`.
const KEY_SPEC: &str = "Ljavax/crypto/spec/SecretKeySpec;";
/// `Cipher.DECRYPT_MODE`.
const DECRYPT_MODE: i32 = 2;

/// What one appended-key decryption gave.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AppendedKeyOutcome {
    /// The plaintext, well-formed UTF-8 and printable: a string fold resting on the assumption
    /// (`FoldKind::Assumption`, with this text as the record's `assumption`, §12.2).
    Decrypted {
        /// The string, as [`WireValue::String`].
        value: WireValue,
        /// The method comment's assumption line.
        assumption: Box<str>,
    },
    /// A discard of §11.2, which the report counts.
    Discarded(Discard),
    /// No answer: the helper is absent, refused the request (the transformation or its
    /// algorithm outside its whitelist and Android's tables over the run's API range) or failed
    /// (then the evaluator keeps the failure, `jdk_failure`), or the fuel ran out.
    Refused(Refusal),
}

/// Why an appended-key decryption was discarded (§11.2's discards).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Discard {
    /// The decryption threw (a bad padding, a key of the wrong size).
    Threw,
    /// The blob is no longer than `key-tail-len`: no ciphertext before the key (the plugin's
    /// `split < 0`, and an empty ciphertext).
    Short,
    /// The plaintext is not well-formed UTF-8.
    Malformed,
    /// The plaintext is not printable (`Eval.isPrintable`), or empty.
    NotPrintable,
}

impl Discard {
    /// The discard's key in the report.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Threw => "threw",
            Self::Short => "short",
            Self::Malformed => "malformed",
            Self::NotPrintable => "not-printable",
        }
    }
}

/// The algorithm of a transformation: the text before the first `/`, or the whole name
/// (`Eval.tryDecrypt`'s `algo`).
#[must_use]
pub fn key_algorithm(cipher: &str) -> &str {
    cipher.split('/').next().unwrap_or(cipher)
}

/// The recipe of `Cipher.getInstance(cipher)`'s object.
fn instance_step(cipher: &str) -> BuildStep {
    BuildStep {
        member: MemberRef::new(
            CIPHER,
            "getInstance",
            "(Ljava/lang/String;)Ljavax/crypto/Cipher;",
        ),
        args: vec![WireValue::string(cipher)],
    }
}

/// The request that decrypts `blob` (`Eval.tryDecrypt`): its last `tail` bytes are the key of
/// `cipher`'s algorithm, the bytes before them the ciphertext. `None` when the blob holds no
/// ciphertext before the key (`tail` 0, or `blob` no longer than `tail`).
#[must_use]
pub fn appended_key_request(blob: &[i8], cipher: &str, tail: usize) -> Option<JdkRequest> {
    if tail == 0 {
        return None;
    }
    let split = blob.len().checked_sub(tail).filter(|&s| s > 0)?;
    let (text, key) = blob.split_at(split);
    let key_spec = WireValue::Object {
        ty: KEY_SPEC.into(),
        build: vec![BuildStep {
            member: MemberRef::new(KEY_SPEC, "<init>", "([BLjava/lang/String;)V"),
            args: vec![
                WireValue::Array(WireArray::Byte(key.to_vec())),
                WireValue::string(key_algorithm(cipher)),
            ],
        }],
    };
    let receiver = WireValue::Object {
        ty: CIPHER.into(),
        build: vec![
            instance_step(cipher),
            BuildStep {
                member: MemberRef::new(CIPHER, "init", "(ILjava/security/Key;)V"),
                args: vec![WireValue::Int(DECRYPT_MODE), key_spec],
            },
        ],
    };
    Some(JdkRequest {
        member: MemberRef::new(CIPHER, "doFinal", "([B)[B"),
        receiver: Some(receiver),
        args: vec![WireValue::Array(WireArray::Byte(text.to_vec()))],
    })
}

/// The request that asks whether `cipher` is available in this run: `Cipher.getInstance`,
/// which the helper answers with the object's recipe, or refuses (outside its whitelist or
/// Android's tables over the run's API range).
#[must_use]
pub fn cipher_probe(cipher: &str) -> JdkRequest {
    let step = instance_step(cipher);
    JdkRequest {
        member: step.member,
        receiver: None,
        args: step.args,
    }
}

/// `Eval.isPrintable:181` over UTF-16 code units: not empty, no control character but `\n`,
/// `\r` and `\t`, and every surrogate paired.
#[must_use]
pub fn is_printable(s: &[u16]) -> bool {
    if s.is_empty() {
        return false;
    }
    let mut i = 0;
    while let Some(&c) = s.get(i) {
        if c < 32 && c != u16::from(b'\n') && c != u16::from(b'\r') && c != u16::from(b'\t') {
            return false;
        }
        if (0xD800..=0xDBFF).contains(&c) {
            match s.get(i + 1) {
                Some(&d) if (0xDC00..=0xDFFF).contains(&d) => i += 1,
                _ => return false,
            }
        } else if (0xDC00..=0xDFFF).contains(&c) {
            return false;
        }
        i += 1;
    }
    true
}

/// The plaintext's UTF-16 code units when it is well-formed UTF-8 (§3.2's decoding: malformed
/// bytes are refused, never replaced).
#[must_use]
pub fn decode_plaintext(bytes: &[i8]) -> Option<Vec<u16>> {
    super::charset::decode(bytes, crate::value::CharsetKind::Utf8).ok()
}

/// The assumption line of a fold made in the mode (§12.2).
#[must_use]
pub fn assumption(cipher: &str, tail: usize) -> String {
    format!("assumes an appended-key decryptor: {cipher}, the key the blob's last {tail} bytes")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn u(s: &str) -> Vec<u16> {
        s.encode_utf16().collect()
    }

    #[test]
    fn printable_follows_the_plugin() {
        assert!(is_printable(&u("hello world")));
        assert!(is_printable(&u("tab\tline\nret\r")));
        assert!(is_printable(&u("\u{1F600} smile")));
        assert!(!is_printable(&u("")));
        assert!(!is_printable(&u("bell\u{7}")));
        assert!(!is_printable(&[0xD800, 0x41]));
        assert!(!is_printable(&[0xDC00]));
        assert!(!is_printable(&[0x41, 0xD83D]));
        // DEL and the C1 controls pass, as in the plugin (only code units below 32 fail).
        assert!(is_printable(&[0x7F, 0x85]));
    }

    #[test]
    fn the_request_splits_the_blob_at_the_key() {
        let blob: Vec<i8> = (0..20).collect();
        let req = appended_key_request(&blob, "AES/ECB/PKCS5Padding", 16).unwrap();
        assert!(req.check().is_ok());
        assert_eq!(&*req.member.name, "doFinal");
        assert_eq!(
            req.args,
            vec![WireValue::Array(WireArray::Byte(vec![0, 1, 2, 3]))]
        );
        let Some(WireValue::Object { ty, build }) = &req.receiver else {
            panic!("receiver")
        };
        assert_eq!(&**ty, CIPHER);
        assert_eq!(build.len(), 2);
        assert_eq!(
            build[0].args,
            vec![WireValue::string("AES/ECB/PKCS5Padding")]
        );
        let WireValue::Object { build: key, .. } = &build[1].args[1] else {
            panic!("key")
        };
        assert_eq!(
            key[0].args,
            vec![
                WireValue::Array(WireArray::Byte((4..20).collect())),
                WireValue::string("AES")
            ]
        );
        assert_eq!(req.recipe_steps(), 3);
        // No ciphertext before the key: no request (the plugin's `split < 0`, and empty).
        assert_eq!(appended_key_request(&blob[..16], "AES", 16), None);
        assert_eq!(appended_key_request(&blob[..3], "AES", 16), None);
        assert_eq!(appended_key_request(&blob, "AES", 0), None);
    }

    #[test]
    fn the_probe_is_the_factory_call() {
        let p = cipher_probe("DES/CBC/NoPadding");
        assert!(p.check().is_ok());
        assert_eq!(&*p.member.name, "getInstance");
        assert_eq!(p.receiver, None);
        assert_eq!(key_algorithm("DES/CBC/NoPadding"), "DES");
        assert_eq!(key_algorithm("AES"), "AES");
        assert!(assumption("AES/ECB/PKCS5Padding", 16).contains("last 16 bytes"));
    }
}
