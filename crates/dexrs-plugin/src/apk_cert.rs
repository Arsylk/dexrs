//! Pure-Rust, zero-dependency APK signing certificate extractor.
//!
//! Extracts raw DER-encoded X.509 signing certificates from:
//! - JAR signature block files (`META-INF/*.RSA`, `*.DSA`, `*.EC`) encoded as PKCS#7
//!   `SignedData` ([`extract_pkcs7_certs`]), and
//! - Android APK Signature Scheme v2 (`0x7109_871a`) and v3 (`0xf053_68c0`) blocks inside an
//!   `"APK Sig Block 42"` section immediately preceding the ZIP central directory
//!   ([`extract_apk_sig_block_certs`]).
//!
//! All parsing is strictly bounds-checked, panic-free, and capped against hostile inputs.

/// Maximum number of certificates returned by either extractor.
const MAX_CERTS: usize = 16;

/// Maximum byte length of a single extracted DER X.509 certificate (64 KiB).
const MAX_CERT_BYTES: usize = 64 * 1024;

/// Maximum total byte length of an APK Signing Block (16 MiB).
const MAX_APK_SIG_BLOCK_BYTES: usize = 16 * 1024 * 1024;

/// Maximum number of ID-value pairs walked inside an APK Signing Block.
const MAX_SIG_BLOCK_PAIRS: usize = 64;

/// Maximum number of elements walked inside a PKCS#7 `[0] IMPLICIT certificates` set
/// or a v2/v3 signer/certificate sequence.
const MAX_SEQUENCE_ITEMS: usize = 64;

/// Trailing 16-byte magic of an Android APK Signing Block.
const APK_SIG_BLOCK_MAGIC: &[u8; 16] = b"APK Sig Block 42";

/// APK Signature Scheme v2 pair ID.
const APK_SIG_SCHEME_V2_ID: u32 = 0x7109_871a;

/// APK Signature Scheme v3 pair ID.
const APK_SIG_SCHEME_V3_ID: u32 = 0xf053_68c0;

/// DER-encoded OID value for `id-signedData` (`1.2.840.113549.1.7.2`).
const OID_PKCS7_SIGNED_DATA: &[u8] = &[0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 0x01, 0x07, 0x02];

/// ASN.1 universal `INTEGER` tag.
const TAG_INTEGER: u8 = 0x02;
/// ASN.1 universal `OBJECT IDENTIFIER` tag.
const TAG_OID: u8 = 0x06;
/// ASN.1 universal constructed `SEQUENCE` tag.
const TAG_SEQUENCE: u8 = 0x30;
/// ASN.1 universal constructed `SET` tag.
const TAG_SET: u8 = 0x31;
/// ASN.1 context-specific constructed `[0]` tag.
const TAG_CONTEXT_0_CONSTRUCTED: u8 = 0xa0;

/// A single strict-DER ASN.1 Tag-Length-Value element.
#[derive(Clone, Copy, Debug)]
struct DerTlv<'a> {
    tag: u8,
    full: &'a [u8],
    value: &'a [u8],
    rest: &'a [u8],
}

/// Parses one strict-DER TLV element from the start of `input`.
///
/// Rejects high-tag-number tags, BER indefinite length (`0x80`), length encodings longer than
/// 4 bytes, non-canonical long-form lengths, and truncated values.
fn parse_der_tlv(input: &[u8]) -> Option<DerTlv<'_>> {
    let &tag = input.first()?;
    // Reject high-tag-number form (low 5 bits all 1).
    if (tag & 0x1f) == 0x1f {
        return None;
    }

    let &len0 = input.get(1)?;
    let (value_start, value_len) = match len0 {
        0..0x80 => (2usize, usize::from(len0)),
        // BER indefinite length is forbidden in strict DER.
        0x80 => return None,
        _ => {
            let num_bytes = usize::from(len0 & 0x7f);
            if num_bytes == 0 || num_bytes > 4 {
                return None;
            }
            let len_slice = input.get(2..2 + num_bytes)?;
            // DER requires minimal length encoding (no redundant leading zero byte).
            if *len_slice.first()? == 0 {
                return None;
            }
            let mut len: u32 = 0;
            for &b in len_slice {
                len = (len << 8) | u32::from(b);
            }
            // Long form is only valid for lengths >= 128.
            if len < 0x80 {
                return None;
            }
            let len_usize = usize::try_from(len).ok()?;
            (2 + num_bytes, len_usize)
        }
    };

    let value_end = value_start.checked_add(value_len)?;
    let full = input.get(..value_end)?;
    let value = input.get(value_start..value_end)?;
    let rest = input.get(value_end..)?;
    Some(DerTlv {
        tag,
        full,
        value,
        rest,
    })
}

/// Extracts raw DER-encoded X.509 certificates from a PKCS#7 `SignedData` `ContentInfo`
/// (as stored in APK `META-INF/*.RSA`, `*.DSA`, and `*.EC` v1 signature blocks).
///
/// Returns an empty `Vec` on any malformed, truncated, indefinite-length, or non-`SignedData`
/// input without panicking. Output is capped at 16 certificates, each at most 64 KiB.
#[must_use]
pub fn extract_pkcs7_certs(der: &[u8]) -> Vec<Vec<u8>> {
    extract_pkcs7_certs_inner(der).unwrap_or_default()
}

fn extract_pkcs7_certs_inner(der: &[u8]) -> Option<Vec<Vec<u8>>> {
    // ContentInfo ::= SEQUENCE { contentType OID, content [0] EXPLICIT SignedData }
    let content_info = parse_der_tlv(der)?;
    if content_info.tag != TAG_SEQUENCE {
        return None;
    }

    let content_type = parse_der_tlv(content_info.value)?;
    if content_type.tag != TAG_OID || content_type.value != OID_PKCS7_SIGNED_DATA {
        return None;
    }

    let explicit_content = parse_der_tlv(content_type.rest)?;
    if explicit_content.tag != TAG_CONTEXT_0_CONSTRUCTED {
        return None;
    }

    // SignedData ::= SEQUENCE {
    //     version INTEGER,
    //     digestAlgorithms SET,
    //     encapContentInfo SEQUENCE,
    //     certificates [0] IMPLICIT CertificateSet OPTIONAL,
    //     ...
    // }
    let signed_data = parse_der_tlv(explicit_content.value)?;
    if signed_data.tag != TAG_SEQUENCE {
        return None;
    }

    let version = parse_der_tlv(signed_data.value)?;
    if version.tag != TAG_INTEGER {
        return None;
    }

    let digest_algs = parse_der_tlv(version.rest)?;
    if digest_algs.tag != TAG_SET {
        return None;
    }

    let encap_content_info = parse_der_tlv(digest_algs.rest)?;
    if encap_content_info.tag != TAG_SEQUENCE {
        return None;
    }

    // `[0] IMPLICIT certificates` is optional; if the next element is not `[0]`, there are none.
    let certs_tlv = parse_der_tlv(encap_content_info.rest)?;
    if certs_tlv.tag != TAG_CONTEXT_0_CONSTRUCTED {
        return Some(Vec::new());
    }

    let mut certs = Vec::new();
    let mut cursor = certs_tlv.value;
    let mut visited = 0usize;
    while !cursor.is_empty() && certs.len() < MAX_CERTS && visited < MAX_SEQUENCE_ITEMS {
        visited += 1;
        let elem = parse_der_tlv(cursor)?;
        if elem.tag == TAG_SEQUENCE && !elem.value.is_empty() && elem.full.len() <= MAX_CERT_BYTES {
            certs.push(elem.full.to_vec());
        }
        cursor = elem.rest;
    }

    Some(certs)
}

/// Extracts raw DER-encoded X.509 certificates from an Android APK Signing Block
/// (`"APK Sig Block 42"`) immediately preceding `cd_offset`, supporting APK Signature Scheme
/// v2 (`0x7109_871a`) and v3 (`0xf053_68c0`).
///
/// Returns an empty `Vec` if no valid APK Signing Block precedes `cd_offset` or on any
/// malformed/truncated/oversized input without panicking. Output is capped at 16 unique
/// certificates, each at most 64 KiB.
#[must_use]
pub fn extract_apk_sig_block_certs(apk_bytes: &[u8], cd_offset: u64) -> Vec<Vec<u8>> {
    extract_apk_sig_block_certs_inner(apk_bytes, cd_offset).unwrap_or_default()
}

fn read_u32_le(buf: &[u8], offset: usize) -> Option<u32> {
    let end = offset.checked_add(4)?;
    let bytes: [u8; 4] = buf.get(offset..end)?.try_into().ok()?;
    Some(u32::from_le_bytes(bytes))
}

fn read_u64_le(buf: &[u8], offset: usize) -> Option<u64> {
    let end = offset.checked_add(8)?;
    let bytes: [u8; 8] = buf.get(offset..end)?.try_into().ok()?;
    Some(u64::from_le_bytes(bytes))
}

/// Reads a `u32` little-endian length-prefixed byte slice from the front of `buf`.
fn read_len_prefixed_u32(buf: &[u8]) -> Option<(&[u8], &[u8])> {
    let len = usize::try_from(read_u32_le(buf, 0)?).ok()?;
    let end = 4usize.checked_add(len)?;
    let data = buf.get(4..end)?;
    let rest = buf.get(end..)?;
    Some((data, rest))
}

fn extract_apk_sig_block_certs_inner(apk_bytes: &[u8], cd_offset: u64) -> Option<Vec<Vec<u8>>> {
    let cd_off = usize::try_from(cd_offset).ok()?;
    if cd_off > apk_bytes.len() || cd_off < 32 {
        return None;
    }

    let magic = apk_bytes.get(cd_off - 16..cd_off)?;
    if magic != APK_SIG_BLOCK_MAGIC {
        return None;
    }

    let trailing_size = read_u64_le(apk_bytes, cd_off - 24)?;
    // `size_of_block` covers pairs + trailing u64 (8) + magic (16), so minimum is 24.
    if trailing_size < 24 {
        return None;
    }
    let total_block_size = trailing_size.checked_add(8)?;
    if total_block_size > MAX_APK_SIG_BLOCK_BYTES as u64 {
        return None;
    }
    let total_block_usize = usize::try_from(total_block_size).ok()?;
    let block_start = cd_off.checked_sub(total_block_usize)?;

    let leading_size = read_u64_le(apk_bytes, block_start)?;
    if leading_size != trailing_size {
        return None;
    }

    let pairs_start = block_start.checked_add(8)?;
    let pairs_end = cd_off - 24;
    let mut pairs = apk_bytes.get(pairs_start..pairs_end)?;

    let mut certs: Vec<Vec<u8>> = Vec::new();
    let mut pair_count = 0usize;
    while !pairs.is_empty() && pair_count < MAX_SIG_BLOCK_PAIRS && certs.len() < MAX_CERTS {
        pair_count += 1;
        let pair_len = read_u64_le(pairs, 0)?;
        if pair_len < 4 {
            break;
        }
        let pair_len_usize = usize::try_from(pair_len).ok()?;
        let body_end = 8usize.checked_add(pair_len_usize)?;
        let pair_body = pairs.get(8..body_end)?;
        pairs = pairs.get(body_end..)?;

        let id = read_u32_le(pair_body, 0)?;
        let payload = pair_body.get(4..)?;
        if id == APK_SIG_SCHEME_V2_ID || id == APK_SIG_SCHEME_V3_ID {
            extract_v2_v3_block_certs(payload, &mut certs);
        }
    }

    Some(certs)
}

/// Walks an APK Signature Scheme v2 or v3 block payload and appends unique DER X.509
/// certificates (up to [`MAX_CERTS`], each `<= MAX_CERT_BYTES`) into `out`.
fn extract_v2_v3_block_certs(payload: &[u8], out: &mut Vec<Vec<u8>>) {
    let Some((mut signers, _)) = read_len_prefixed_u32(payload) else {
        return;
    };

    let mut signer_count = 0usize;
    while !signers.is_empty() && signer_count < MAX_SEQUENCE_ITEMS && out.len() < MAX_CERTS {
        signer_count += 1;
        let Some((signer, next_signers)) = read_len_prefixed_u32(signers) else {
            break;
        };
        signers = next_signers;

        let Some((signed_data, _)) = read_len_prefixed_u32(signer) else {
            continue;
        };
        // Skip length-prefixed `digests` sequence.
        let Some((_digests, after_digests)) = read_len_prefixed_u32(signed_data) else {
            continue;
        };
        let Some((mut cert_seq, _)) = read_len_prefixed_u32(after_digests) else {
            continue;
        };

        let mut cert_count = 0usize;
        while !cert_seq.is_empty() && cert_count < MAX_SEQUENCE_ITEMS && out.len() < MAX_CERTS {
            cert_count += 1;
            let Some((cert_bytes, next_certs)) = read_len_prefixed_u32(cert_seq) else {
                break;
            };
            cert_seq = next_certs;

            if !cert_bytes.is_empty()
                && cert_bytes.len() <= MAX_CERT_BYTES
                && !out.iter().any(|existing| existing.as_slice() == cert_bytes)
            {
                out.push(cert_bytes.to_vec());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn der_tlv(tag: u8, value: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        out.push(tag);
        let len = value.len();
        if len < 0x80 {
            out.push(len as u8);
        } else if len <= 0xff {
            out.push(0x81);
            out.push(len as u8);
        } else if len <= 0xffff {
            out.push(0x82);
            out.extend_from_slice(&(len as u16).to_be_bytes());
        } else if len <= 0x00ff_ffff {
            out.push(0x83);
            let b = (len as u32).to_be_bytes();
            out.extend_from_slice(&b[1..]);
        } else {
            out.push(0x84);
            out.extend_from_slice(&(len as u32).to_be_bytes());
        }
        out.extend_from_slice(value);
        out
    }

    fn build_synthetic_cert(seed: u8, payload_len: usize) -> Vec<u8> {
        let mut body = vec![seed; payload_len];
        if !body.is_empty() {
            body[0] = 0x30;
        }
        der_tlv(TAG_SEQUENCE, &body)
    }

    fn build_pkcs7_signed_data(certs: &[&[u8]]) -> Vec<u8> {
        let version = der_tlv(TAG_INTEGER, &[1]);
        let digest_algs = der_tlv(TAG_SET, &[]);
        let encap_ci = der_tlv(
            TAG_SEQUENCE,
            &der_tlv(
                TAG_OID,
                &[0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 0x01, 0x07, 0x01],
            ),
        );

        let mut sd_body = Vec::new();
        sd_body.extend_from_slice(&version);
        sd_body.extend_from_slice(&digest_algs);
        sd_body.extend_from_slice(&encap_ci);
        if !certs.is_empty() {
            let mut cert_concat = Vec::new();
            for cert in certs {
                cert_concat.extend_from_slice(cert);
            }
            sd_body.extend_from_slice(&der_tlv(TAG_CONTEXT_0_CONSTRUCTED, &cert_concat));
        }
        // Trailing signerInfos SET
        sd_body.extend_from_slice(&der_tlv(TAG_SET, &[]));

        let signed_data = der_tlv(TAG_SEQUENCE, &sd_body);
        let explicit_0 = der_tlv(TAG_CONTEXT_0_CONSTRUCTED, &signed_data);
        let oid = der_tlv(TAG_OID, OID_PKCS7_SIGNED_DATA);

        let mut ci_body = Vec::new();
        ci_body.extend_from_slice(&oid);
        ci_body.extend_from_slice(&explicit_0);
        der_tlv(TAG_SEQUENCE, &ci_body)
    }

    fn len_prefix_u32(data: &[u8]) -> Vec<u8> {
        let mut out = Vec::with_capacity(4 + data.len());
        out.extend_from_slice(&(data.len() as u32).to_le_bytes());
        out.extend_from_slice(data);
        out
    }

    fn build_v2_or_v3_payload(is_v3: bool, signers_certs: &[&[&[u8]]]) -> Vec<u8> {
        let mut signers_buf = Vec::new();
        for certs in signers_certs {
            // digests: 1 fake digest entry
            let digests = len_prefix_u32(&[0x01, 0x02, 0x03, 0x04]);

            // certificates
            let mut cert_seq = Vec::new();
            for cert in *certs {
                cert_seq.extend_from_slice(&len_prefix_u32(cert));
            }
            let certs_block = len_prefix_u32(&cert_seq);

            // signedData body
            let mut signed_data_body = Vec::new();
            signed_data_body.extend_from_slice(&digests);
            signed_data_body.extend_from_slice(&certs_block);
            if is_v3 {
                signed_data_body.extend_from_slice(&28u32.to_le_bytes()); // minSDK
                signed_data_body.extend_from_slice(&u32::MAX.to_le_bytes()); // maxSDK
            }
            signed_data_body.extend_from_slice(&len_prefix_u32(&[])); // additional attributes

            let mut signer_body = Vec::new();
            signer_body.extend_from_slice(&len_prefix_u32(&signed_data_body));
            if is_v3 {
                signer_body.extend_from_slice(&28u32.to_le_bytes()); // minSDK
                signer_body.extend_from_slice(&u32::MAX.to_le_bytes()); // maxSDK
            }
            signer_body.extend_from_slice(&len_prefix_u32(&[])); // signatures
            signer_body.extend_from_slice(&len_prefix_u32(&[0xaa, 0xbb])); // public key

            signers_buf.extend_from_slice(&len_prefix_u32(&signer_body));
        }
        len_prefix_u32(&signers_buf)
    }

    fn wrap_apk_sig_block(prefix: &[u8], pairs: &[(u32, &[u8])], suffix: &[u8]) -> (Vec<u8>, u64) {
        let mut pairs_buf = Vec::new();
        for &(id, payload) in pairs {
            let pair_len = (4 + payload.len()) as u64;
            pairs_buf.extend_from_slice(&pair_len.to_le_bytes());
            pairs_buf.extend_from_slice(&id.to_le_bytes());
            pairs_buf.extend_from_slice(payload);
        }
        let size_of_block = (pairs_buf.len() + 8 + 16) as u64;

        let mut apk = Vec::new();
        apk.extend_from_slice(prefix);
        apk.extend_from_slice(&size_of_block.to_le_bytes());
        apk.extend_from_slice(&pairs_buf);
        apk.extend_from_slice(&size_of_block.to_le_bytes());
        apk.extend_from_slice(APK_SIG_BLOCK_MAGIC);
        let cd_offset = apk.len() as u64;
        apk.extend_from_slice(suffix);
        (apk, cd_offset)
    }

    #[test]
    fn pkcs7_extracts_one_and_two_certs_exact_bytes() {
        // Short-form length cert + 2-byte long-form length cert (>= 256 bytes)
        let cert1 = build_synthetic_cert(0x11, 24);
        let cert2 = build_synthetic_cert(0x22, 300);

        let one = build_pkcs7_signed_data(&[&cert1]);
        assert_eq!(extract_pkcs7_certs(&one), vec![cert1.clone()]);

        let two = build_pkcs7_signed_data(&[&cert1, &cert2]);
        assert_eq!(extract_pkcs7_certs(&two), vec![cert1, cert2]);
    }

    #[test]
    fn pkcs7_caps_cert_count_and_handles_missing_cert_set_or_wrong_oid() {
        let cert_storage: Vec<Vec<u8>> = (0..20u8)
            .map(|i| build_synthetic_cert(i.wrapping_add(1), 16))
            .collect();
        let refs: Vec<&[u8]> = cert_storage.iter().map(Vec::as_slice).collect();
        let pkcs7 = build_pkcs7_signed_data(&refs);
        let extracted = extract_pkcs7_certs(&pkcs7);
        assert_eq!(extracted.len(), MAX_CERTS);
        assert_eq!(extracted[0], cert_storage[0]);
        assert_eq!(extracted[15], cert_storage[15]);

        // No `[0] IMPLICIT certificates`
        let no_certs = build_pkcs7_signed_data(&[]);
        assert!(extract_pkcs7_certs(&no_certs).is_empty());

        // Wrong OID (id-data instead of id-signedData)
        let mut wrong_oid = build_pkcs7_signed_data(&[&cert_storage[0]]);
        let pos = wrong_oid
            .windows(OID_PKCS7_SIGNED_DATA.len())
            .position(|w| w == OID_PKCS7_SIGNED_DATA)
            .unwrap();
        wrong_oid[pos + OID_PKCS7_SIGNED_DATA.len() - 1] = 0x01;
        assert!(extract_pkcs7_certs(&wrong_oid).is_empty());
    }

    #[test]
    fn apk_sig_block_extracts_v2_and_v3_certs_exact_bytes() {
        let cert_v2_a = build_synthetic_cert(0x31, 40);
        let cert_v2_b = build_synthetic_cert(0x32, 180);
        let cert_v3 = build_synthetic_cert(0x41, 64);

        // V2 with 2 signers + an unrelated padding pair before it
        let v2_payload = build_v2_or_v3_payload(false, &[&[&cert_v2_a], &[&cert_v2_b]]);
        let (apk_v2, cd_v2) = wrap_apk_sig_block(
            b"PK\x03\x04dummy-local-entry",
            &[
                (0x4272_6577, &[0u8; 16]),
                (APK_SIG_SCHEME_V2_ID, &v2_payload),
            ],
            b"PK\x01\x02dummy-cd",
        );
        assert_eq!(
            extract_apk_sig_block_certs(&apk_v2, cd_v2),
            vec![cert_v2_a.clone(), cert_v2_b]
        );

        // V3 only
        let v3_payload = build_v2_or_v3_payload(true, &[&[&cert_v3]]);
        let (apk_v3, cd_v3) = wrap_apk_sig_block(
            b"PK\x03\x04local",
            &[(APK_SIG_SCHEME_V3_ID, &v3_payload)],
            b"PK\x01\x02cd",
        );
        assert_eq!(
            extract_apk_sig_block_certs(&apk_v3, cd_v3),
            vec![cert_v3.clone()]
        );

        // Both v2 and v3 with same cert deduplicates, distinct cert keeps both
        let v2_same = build_v2_or_v3_payload(false, &[&[&cert_v3]]);
        let (apk_dup, cd_dup) = wrap_apk_sig_block(
            b"PK\x03\x04",
            &[
                (APK_SIG_SCHEME_V2_ID, &v2_same),
                (APK_SIG_SCHEME_V3_ID, &v3_payload),
            ],
            b"PK\x01\x02",
        );
        assert_eq!(
            extract_apk_sig_block_certs(&apk_dup, cd_dup),
            vec![cert_v3.clone()]
        );

        let v2_rot = build_v2_or_v3_payload(false, &[&[&cert_v2_a]]);
        let (apk_rot, cd_rot) = wrap_apk_sig_block(
            b"PK\x03\x04",
            &[
                (APK_SIG_SCHEME_V2_ID, &v2_rot),
                (APK_SIG_SCHEME_V3_ID, &v3_payload),
            ],
            b"PK\x01\x02",
        );
        assert_eq!(
            extract_apk_sig_block_certs(&apk_rot, cd_rot),
            vec![cert_v2_a, cert_v3]
        );
    }

    #[test]
    fn hostile_truncated_indefinite_length_and_oversized_inputs_return_empty_without_panic() {
        // 1. Empty and garbage inputs
        assert!(extract_pkcs7_certs(&[]).is_empty());
        assert!(extract_pkcs7_certs(&[0x30]).is_empty());
        assert!(extract_pkcs7_certs(&[0xff; 64]).is_empty());
        assert!(extract_apk_sig_block_certs(&[], 0).is_empty());
        assert!(extract_apk_sig_block_certs(&[0u8; 64], 64).is_empty());
        assert!(extract_apk_sig_block_certs(&[0u8; 64], 999).is_empty());
        assert!(extract_apk_sig_block_certs(&[0u8; 64], u64::MAX).is_empty());

        // 2. Every truncated prefix of a valid PKCS#7 fails safely with empty Vec
        let cert = build_synthetic_cert(0x55, 20);
        let valid_pkcs7 = build_pkcs7_signed_data(&[&cert]);
        for cut in 0..valid_pkcs7.len() {
            assert!(
                extract_pkcs7_certs(&valid_pkcs7[..cut]).is_empty(),
                "truncated PKCS#7 at {cut} should not extract certs"
            );
        }

        // 3. Indefinite-length BER (`0x80`) rejected
        let indefinite_outer = [
            TAG_SEQUENCE,
            0x80,
            TAG_OID,
            0x09,
            0x2a,
            0x86,
            0x48,
            0x86,
            0xf7,
            0x0d,
            0x01,
            0x07,
            0x02,
            0x00,
            0x00,
        ];
        assert!(extract_pkcs7_certs(&indefinite_outer).is_empty());

        // Non-canonical DER lengths: 0x81 0x05 (< 128), 0x82 0x00 0x80 (leading 0), 0x85 (> 4 bytes)
        assert!(parse_der_tlv(&[TAG_SEQUENCE, 0x81, 0x05, 1, 2, 3, 4, 5]).is_none());
        assert!(parse_der_tlv(&[TAG_SEQUENCE, 0x82, 0x00, 0x80]).is_none());
        assert!(parse_der_tlv(&[TAG_SEQUENCE, 0x85, 0x01, 0x00, 0x00, 0x00, 0x00]).is_none());
        // High-tag-number form
        assert!(parse_der_tlv(&[0x1f, 0x01, 0x00]).is_none());

        // 4. Oversized certificate (> 64 KiB) in PKCS#7 and in v2 block rejected
        let oversized_cert = build_synthetic_cert(0x77, MAX_CERT_BYTES + 1);
        assert!(oversized_cert.len() > MAX_CERT_BYTES);
        let oversized_pkcs7 = build_pkcs7_signed_data(&[&oversized_cert]);
        assert!(extract_pkcs7_certs(&oversized_pkcs7).is_empty());

        let oversized_v2 = build_v2_or_v3_payload(false, &[&[&oversized_cert]]);
        let (apk_over_cert, cd_over_cert) =
            wrap_apk_sig_block(b"PK\x03\x04", &[(APK_SIG_SCHEME_V2_ID, &oversized_v2)], b"");
        assert!(extract_apk_sig_block_certs(&apk_over_cert, cd_over_cert).is_empty());

        // 5. Mismatched leading/trailing sizes in APK Signing Block
        let v2_ok = build_v2_or_v3_payload(false, &[&[&cert]]);
        let (mut apk_mismatch, cd_mismatch) =
            wrap_apk_sig_block(b"", &[(APK_SIG_SCHEME_V2_ID, &v2_ok)], b"");
        apk_mismatch[0] ^= 0x01; // corrupt leading size u64
        assert!(extract_apk_sig_block_certs(&apk_mismatch, cd_mismatch).is_empty());

        // 6. Claimed APK Signing Block size > 16 MiB rejected cleanly
        let mut huge_block_hdr = vec![0u8; 64];
        let bogus_size = (MAX_APK_SIG_BLOCK_BYTES as u64) + 1024;
        huge_block_hdr[40..48].copy_from_slice(&bogus_size.to_le_bytes());
        huge_block_hdr[48..64].copy_from_slice(APK_SIG_BLOCK_MAGIC);
        assert!(extract_apk_sig_block_certs(&huge_block_hdr, 64).is_empty());

        // 7. Trailing size < 24 rejected cleanly
        let mut tiny_block = vec![0u8; 40];
        tiny_block[16..24].copy_from_slice(&16u64.to_le_bytes());
        tiny_block[24..40].copy_from_slice(APK_SIG_BLOCK_MAGIC);
        assert!(extract_apk_sig_block_certs(&tiny_block, 40).is_empty());

        // 8. Truncated v2 payload at every cut point never panics and yields empty Vec
        for cut in 0..v2_ok.len() {
            let (apk_cut, cd_cut) =
                wrap_apk_sig_block(b"", &[(APK_SIG_SCHEME_V2_ID, &v2_ok[..cut])], b"");
            assert!(
                extract_apk_sig_block_certs(&apk_cut, cd_cut).is_empty(),
                "truncated v2 payload at {cut} should not yield certs"
            );
        }

        // 9. Malformed pair_len < 4 inside APK Signing Block stops safely
        let mut bad_pairs = Vec::new();
        bad_pairs.extend_from_slice(&2u64.to_le_bytes()); // pair_len = 2 (< 4)
        bad_pairs.extend_from_slice(&[0u8; 2]);
        let size_of_block = (bad_pairs.len() + 8 + 16) as u64;
        let mut apk_bad_pair = Vec::new();
        apk_bad_pair.extend_from_slice(&size_of_block.to_le_bytes());
        apk_bad_pair.extend_from_slice(&bad_pairs);
        apk_bad_pair.extend_from_slice(&size_of_block.to_le_bytes());
        apk_bad_pair.extend_from_slice(APK_SIG_BLOCK_MAGIC);
        let cd = apk_bad_pair.len() as u64;
        assert!(extract_apk_sig_block_certs(&apk_bad_pair, cd).is_empty());
    }
}
