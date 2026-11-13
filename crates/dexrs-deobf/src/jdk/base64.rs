//! `java.util.Base64` (basic, URL and MIME encoders and decoders, with and without padding)
//! and `android.util.Base64` as a port of AOSP's `Base64.java` state machine with every
//! flag (`docs/DEOBF.md` §3.2 "Base64"; the plugin's `JavaUtilBase64Handler`,
//! `Base64DecoderHandler`, `Base64EncoderHandler` and `AndroidBase64Handler`). A decode the
//! original rejects (`IllegalArgumentException`) refuses.

use super::{Host, JdkMember, arg, bytes, int, new_array, new_string, string};
use crate::refusal::{EvalResult, Reason, Refusal, refuse};
use crate::value::{ArrData, B64Variant, EvalValue, Obj};

type R = EvalResult<Option<EvalValue>>;

const STD: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
const URL: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

/// Character `i & 0x3f` of `alphabet`.
fn ch(alphabet: &[u8; 64], i: u32) -> u8 {
    alphabet.get((i & 0x3f) as usize).copied().unwrap_or(b'A')
}

/// The value of byte `b` in an alphabet: 0..=63, -2 for `=`, -1 for anything else.
fn sextet(b: u8, url: bool) -> i32 {
    match b {
        b'A'..=b'Z' => i32::from(b - b'A'),
        b'a'..=b'z' => i32::from(b - b'a') + 26,
        b'0'..=b'9' => i32::from(b - b'0') + 52,
        b'+' if !url => 62,
        b'/' if !url => 63,
        b'-' if url => 62,
        b'_' if url => 63,
        b'=' => -2,
        _ => -1,
    }
}

// android.util.Base64 (frameworks/base core/java/android/util/Base64.java).

/// `NO_PADDING`.
const NO_PADDING: i32 = 1;
/// `NO_WRAP`.
const NO_WRAP: i32 = 2;
/// `CRLF`.
const CRLF: i32 = 4;
/// `URL_SAFE`.
const URL_SAFE: i32 = 8;

/// `android.util.Base64.Decoder.process(input, 0, len, true)`: the decoded bytes, `None`
/// where `decode` throws `IllegalArgumentException("bad base-64")`.
#[must_use]
pub fn android_decode(input: &[u8], flags: i32) -> Option<Vec<u8>> {
    let url = flags & URL_SAFE != 0;
    let mut out = Vec::with_capacity(input.len() * 3 / 4);
    let mut state = 0;
    let mut value: i32 = 0;
    for &b in input {
        let d = sextet(b, url);
        match state {
            0 | 1 => {
                if d >= 0 {
                    value = if state == 0 { d } else { (value << 6) | d };
                    state += 1;
                } else if d != -1 {
                    return None;
                }
            }
            2 => {
                if d >= 0 {
                    value = (value << 6) | d;
                    state = 3;
                } else if d == -2 {
                    out.push((value >> 4) as u8);
                    state = 4;
                } else if d != -1 {
                    return None;
                }
            }
            3 => {
                if d >= 0 {
                    value = (value << 6) | d;
                    out.extend([(value >> 16) as u8, (value >> 8) as u8, value as u8]);
                    state = 0;
                } else if d == -2 {
                    out.extend([(value >> 10) as u8, (value >> 2) as u8]);
                    state = 5;
                } else if d != -1 {
                    return None;
                }
            }
            4 => {
                if d == -2 {
                    state = 5;
                } else if d != -1 {
                    return None;
                }
            }
            _ => {
                if d != -1 {
                    return None;
                }
            }
        }
    }
    match state {
        1 | 4 => return None,
        2 => out.push((value >> 4) as u8),
        3 => out.extend([(value >> 10) as u8, (value >> 2) as u8]),
        _ => {}
    }
    Some(out)
}

/// `android.util.Base64.encode(input, 0, len, flags)`.
#[must_use]
pub fn android_encode(input: &[u8], flags: i32) -> Vec<u8> {
    const LINE_GROUPS: i32 = 19;
    let alphabet = if flags & URL_SAFE == 0 { STD } else { URL };
    let padding = flags & NO_PADDING == 0;
    let newline = flags & NO_WRAP == 0;
    let cr = flags & CRLF != 0;
    let mut out = Vec::with_capacity(input.len() * 4 / 3 + 4);
    let mut count = if newline { LINE_GROUPS } else { -1 };
    let push_nl = |out: &mut Vec<u8>| {
        if cr {
            out.push(b'\r');
        }
        out.push(b'\n');
    };
    let mut chunks = input.chunks_exact(3);
    for c in chunks.by_ref() {
        let &[a, b, d] = c else { continue };
        let v = (u32::from(a) << 16) | (u32::from(b) << 8) | u32::from(d);
        for shift in [18, 12, 6, 0] {
            out.push(ch(alphabet, v >> shift));
        }
        count -= 1;
        if count == 0 {
            push_nl(&mut out);
            count = LINE_GROUPS;
        }
    }
    let rest = chunks.remainder();
    if let &[a] = rest {
        let v = u32::from(a) << 4;
        out.push(ch(alphabet, v >> 6));
        out.push(ch(alphabet, v));
        if padding {
            out.extend(b"==");
        }
        if newline {
            push_nl(&mut out);
        }
    } else if let &[a, b] = rest {
        let v = (u32::from(a) << 10) | (u32::from(b) << 2);
        out.push(ch(alphabet, v >> 12));
        out.push(ch(alphabet, v >> 6));
        out.push(ch(alphabet, v));
        if padding {
            out.push(b'=');
        }
        if newline {
            push_nl(&mut out);
        }
    } else if newline && !out.is_empty() && count != LINE_GROUPS {
        push_nl(&mut out);
    }
    out
}

/// The `android.util.Base64` members.
pub(crate) fn android_member(host: &mut dyn Host, m: &JdkMember, args: &[EvalValue]) -> R {
    let d = m.descriptor;
    let (input, flags): (Vec<u8>, i32) = if d.starts_with("(Ljava/lang/String;") {
        // `str.getBytes()` (UTF-8): every non-ASCII code unit becomes bytes the alphabet
        // skips, as does the `?` an unpaired surrogate becomes.
        let s = string(host, args, 0)?;
        let mapped = s
            .iter()
            .map(|&c| if c < 0x80 { c as u8 } else { 0x80 })
            .collect();
        (mapped, int(args, 1)?)
    } else if d.starts_with("([BIII)") {
        let b = bytes(host, args, 0)?;
        let (s, e) = super::range_of(int(args, 1)?, int(args, 2)?, b.len())?;
        (
            b.get(s..e)
                .unwrap_or(&[])
                .iter()
                .map(|&x| x as u8)
                .collect(),
            int(args, 3)?,
        )
    } else {
        let b = bytes(host, args, 0)?;
        (b.iter().map(|&x| x as u8).collect(), int(args, 1)?)
    };
    match m.name {
        "decode" => match android_decode(&input, flags) {
            Some(out) => new_array(
                host,
                "[B",
                ArrData::B(out.iter().map(|&x| x as i8).collect()),
            ),
            None => refuse(Reason::Throws, "bad base-64"),
        },
        "encode" => {
            let out = android_encode(&input, flags);
            new_array(
                host,
                "[B",
                ArrData::B(out.iter().map(|&x| x as i8).collect()),
            )
        }
        "encodeToString" => {
            let out = android_encode(&input, flags);
            new_string(
                host,
                out.iter().map(|&x| u16::from(x)).collect::<Vec<u16>>(),
            )
        }
        _ => refuse(Reason::Unmodelled, "android.util.Base64 member"),
    }
}

// java.util.Base64.

/// `java.util.Base64.Encoder.encode` (`encode0` of the `OpenJDK` class Android ships).
#[must_use]
pub fn jdk_encode(src: &[u8], variant: B64Variant, padding: bool) -> Vec<u8> {
    let alphabet = if variant == B64Variant::Url { URL } else { STD };
    let linemax: usize = if variant == B64Variant::Mime { 76 } else { 0 };
    let mut out = Vec::with_capacity(src.len() * 4 / 3 + 4);
    let mut sp = 0;
    let mut line = 0;
    let mut chunks = src.chunks_exact(3);
    for c in chunks.by_ref() {
        let &[a, b, d] = c else { continue };
        let v = (u32::from(a) << 16) | (u32::from(b) << 8) | u32::from(d);
        for shift in [18, 12, 6, 0] {
            out.push(ch(alphabet, v >> shift));
        }
        sp += 3;
        line += 4;
        if linemax > 0 && line == linemax && sp < src.len() {
            out.extend(b"\r\n");
            line = 0;
        }
    }
    match *chunks.remainder() {
        [a] => {
            let b0 = u32::from(a);
            out.push(ch(alphabet, b0 >> 2));
            out.push(ch(alphabet, b0 << 4));
            if padding {
                out.extend(b"==");
            }
        }
        [a, b] => {
            let (b0, b1) = (u32::from(a), u32::from(b));
            out.push(ch(alphabet, b0 >> 2));
            out.push(ch(alphabet, ((b0 << 4) & 0x3f) | (b1 >> 4)));
            out.push(ch(alphabet, b1 << 2));
            if padding {
                out.push(b'=');
            }
        }
        _ => {}
    }
    out
}

/// The API level from which `java.util.Base64`'s MIME decoder skips a byte of 0x80 or above
/// after the encoded data instead of throwing (libcore `ojluni/src/main/java/java/util/
/// Base64.java`: `base64[src[sp++]]` at android-8.0.0_r1 to android-13.0.0_r1,
/// `base64[src[sp++] & 0xff]` at android-14.0.0_r1 and android-16.0.0_r1).
pub(crate) const MIME_HIGH_BYTE_FROM: u32 = 34;

/// `java.util.Base64.Decoder.decode` (`decodedOutLength`'s length check and `decode0` of the
/// `OpenJDK` class Android ships); `None` where it throws `IllegalArgumentException`.
#[must_use]
pub fn jdk_decode(src: &[u8], variant: B64Variant) -> Option<Vec<u8>> {
    let url = variant == B64Variant::Url;
    let mime = variant == B64Variant::Mime;
    if src.is_empty() {
        return Some(Vec::new());
    }
    if src.len() < 2 {
        // `decodedOutLength`: `if (isMIME && base64[0] == -1) return 0;` reads table entry
        // 0 (NUL, never in the alphabet), so a one-byte MIME input decodes to nothing.
        return mime.then(Vec::new);
    }
    let mut out = Vec::with_capacity(src.len() * 3 / 4);
    let mut bits: i32 = 0;
    let mut shiftto = 18;
    let mut sp = 0;
    while let Some(&byte) = src.get(sp) {
        let b = sextet(byte, url);
        sp += 1;
        if b < 0 {
            if b == -2 {
                if shiftto == 6
                    && (sp == src.len() || {
                        let next = src.get(sp).copied();
                        sp += 1;
                        next != Some(b'=')
                    })
                    || shiftto == 18
                {
                    return None;
                }
                break;
            }
            if mime {
                continue;
            }
            return None;
        }
        bits |= b << shiftto;
        shiftto -= 6;
        if shiftto < 0 {
            out.extend([(bits >> 16) as u8, (bits >> 8) as u8, bits as u8]);
            shiftto = 18;
            bits = 0;
        }
    }
    match shiftto {
        6 => out.push((bits >> 16) as u8),
        0 => out.extend([(bits >> 16) as u8, (bits >> 8) as u8]),
        12 => return None,
        _ => {}
    }
    while let Some(&b) = src.get(sp) {
        sp += 1;
        if mime && sextet(b, url) < 0 {
            continue;
        }
        return None;
    }
    Some(out)
}

/// The `java.util.Base64` factories and the `Encoder` and `Decoder` members.
pub(crate) fn jdk_member(host: &mut dyn Host, m: &JdkMember, args: &[EvalValue]) -> R {
    let alloc = |host: &mut dyn Host, obj: Obj| -> R {
        host.heap_mut()
            .alloc(obj)
            .map(|id| Some(EvalValue::Ref(id)))
    };
    match (m.class, m.name) {
        ("Ljava/util/Base64;", name) => {
            let variant = match name {
                "getEncoder" | "getDecoder" => B64Variant::Basic,
                "getUrlEncoder" | "getUrlDecoder" => B64Variant::Url,
                "getMimeEncoder" | "getMimeDecoder" => B64Variant::Mime,
                _ => return refuse(Reason::Unmodelled, "Base64 factory"),
            };
            if name.ends_with("Encoder") {
                alloc(
                    host,
                    Obj::B64Encoder {
                        variant,
                        padding: true,
                    },
                )
            } else {
                alloc(host, Obj::B64Decoder(variant))
            }
        }
        ("Ljava/util/Base64$Encoder;", name) => {
            let (variant, padding) = match arg(args, 0)? {
                EvalValue::Ref(id) => match host.heap().get(*id) {
                    Some(Obj::B64Encoder { variant, padding }) => (*variant, *padding),
                    _ => return refuse(Reason::Unmodelled, "not an Encoder"),
                },
                _ => return refuse(Reason::Throws, "null Encoder"),
            };
            match name {
                "withoutPadding" => {
                    if !padding {
                        return Ok(Some(arg(args, 0)?.clone()));
                    }
                    alloc(
                        host,
                        Obj::B64Encoder {
                            variant,
                            padding: false,
                        },
                    )
                }
                "encode" | "encodeToString" => {
                    let src: Vec<u8> = bytes(host, args, 1)?.iter().map(|&x| x as u8).collect();
                    let out = jdk_encode(&src, variant, padding);
                    if name == "encode" {
                        new_array(
                            host,
                            "[B",
                            ArrData::B(out.iter().map(|&x| x as i8).collect()),
                        )
                    } else {
                        new_string(
                            host,
                            out.iter().map(|&x| u16::from(x)).collect::<Vec<u16>>(),
                        )
                    }
                }
                _ => refuse(Reason::Unmodelled, "Encoder member"),
            }
        }
        ("Ljava/util/Base64$Decoder;", "decode") => {
            let variant = match arg(args, 0)? {
                EvalValue::Ref(id) => match host.heap().get(*id) {
                    Some(Obj::B64Decoder(v)) => *v,
                    _ => return refuse(Reason::Unmodelled, "not a Decoder"),
                },
                _ => return refuse(Reason::Throws, "null Decoder"),
            };
            let src: Vec<u8> = if m.descriptor.starts_with("(Ljava/lang/String;") {
                let s = string(host, args, 1)?;
                if s.iter().any(|&c| c > 0xFF) {
                    return refuse(Reason::Unmodelled, "unmappable ISO-8859-1");
                }
                s.iter().map(|&c| c as u8).collect()
            } else {
                bytes(host, args, 1)?.iter().map(|&x| x as u8).collect()
            };
            // Up to android-13 (API 33) the MIME decoder indexed its table with the signed
            // byte when it skipped the bytes after the encoded data (`base64[src[sp++]]`),
            // so a byte of 0x80 or above there throws `ArrayIndexOutOfBoundsException`;
            // from android-14 (API 34) it is masked and skipped. Refused below API 34.
            if variant == B64Variant::Mime
                && host.opts().min_sdk < MIME_HIGH_BYTE_FROM
                && src.iter().any(|&b| b >= 0x80)
            {
                return refuse(
                    Reason::Platform,
                    "MIME decode of a byte above 0x7f below API 34",
                );
            }
            match jdk_decode(&src, variant) {
                Some(out) => new_array(
                    host,
                    "[B",
                    ArrData::B(out.iter().map(|&x| x as i8).collect()),
                ),
                None => refuse(Reason::Throws, "IllegalArgumentException"),
            }
        }
        _ => {
            let _ = Refusal::budget;
            refuse(Reason::Unmodelled, "Base64 member")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_android_decoder_matches_the_framework_state_machine() {
        // HandlerUnitTest.androidBase64DecodeMatchesTheFrameworkStateMachine.
        let d = |s: &str, f: i32| android_decode(s.as_bytes(), f);
        assert_eq!(d("aGVsbG8=", 0).as_deref(), Some(&b"hello"[..]));
        assert_eq!(
            d("aGVsbG8", 0).as_deref(),
            Some(&b"hello"[..]),
            "missing padding tolerated"
        );
        assert_eq!(
            d("aGVs\nbG8=\n", 0).as_deref(),
            Some(&b"hello"[..]),
            "line wraps skipped"
        );
        assert_eq!(
            d("QUI=QUI=", 0),
            None,
            "data after padding throws on device"
        );
        assert_eq!(d("QUJD=", 0), None, "padding after a full quantum throws");
        assert_eq!(d("=QUI", 0), None, "padding where data is due throws");
        assert_eq!(
            d("QQ", 0).as_deref(),
            Some(&b"A"[..]),
            "two sextets, no padding"
        );
        assert_eq!(d("Q", 0), None, "a lone sextet throws");
        assert_eq!(d("-_8=", 8).as_deref(), Some(&[0xfb, 0xff][..]));
        assert_eq!(
            d("+/8=", 8),
            None,
            "'+' and '/' are skipped in URL_SAFE mode, leaving '8='"
        );
        assert_eq!(
            d("+/-_", 8).as_deref(),
            Some(&[0xfb][..]),
            "only the URL-safe pair counts"
        );
        assert_eq!(d("+/8=", 0).as_deref(), Some(&[0xfb, 0xff][..]));
    }

    #[test]
    fn the_android_encoder_wraps_as_the_framework_does() {
        let e = |b: &[u8], f: i32| String::from_utf8(android_encode(b, f)).unwrap();
        assert_eq!(e(b"hello", 0), "aGVsbG8=\n");
        assert_eq!(e(b"hello", NO_WRAP), "aGVsbG8=");
        assert_eq!(e(b"hello", NO_WRAP | NO_PADDING), "aGVsbG8");
        assert_eq!(e(b"hel", CRLF), "aGVs\r\n");
        assert_eq!(e(&[0xfb, 0xff], NO_WRAP | URL_SAFE), "-_8=");
        assert_eq!(e(b"", 0), "");
        let long = vec![0u8; 57 * 2];
        let text = e(&long, 0);
        assert_eq!(text.lines().count(), 2);
        assert!(text.lines().all(|l| l.len() == 76));
        assert!(text.ends_with('\n'));
        assert_eq!(android_decode(text.as_bytes(), 0).unwrap(), long);
    }

    #[test]
    fn the_jdk_codec_follows_openjdk() {
        let e = |b: &[u8], v, p| String::from_utf8(jdk_encode(b, v, p)).unwrap();
        assert_eq!(e(b"hello", B64Variant::Basic, true), "aGVsbG8=");
        assert_eq!(e(b"hello", B64Variant::Basic, false), "aGVsbG8");
        assert_eq!(e(&[0xfb, 0xff], B64Variant::Url, true), "-_8=");
        let long = vec![0u8; 58];
        let mime = e(&long, B64Variant::Mime, true);
        assert_eq!(
            mime.split("\r\n").map(str::len).collect::<Vec<_>>(),
            [76, 4]
        );
        let d = |s: &str, v| jdk_decode(s.as_bytes(), v);
        assert_eq!(
            d("aGVsbG8=", B64Variant::Basic).as_deref(),
            Some(&b"hello"[..])
        );
        assert_eq!(
            d("aGVsbG8", B64Variant::Basic).as_deref(),
            Some(&b"hello"[..])
        );
        assert_eq!(d("aGVsbG8==", B64Variant::Basic), None);
        assert_eq!(d("aGVs\nbG8=", B64Variant::Basic), None);
        assert_eq!(
            d("aGVs\r\nbG8=", B64Variant::Mime).as_deref(),
            Some(&b"hello"[..])
        );
        assert_eq!(d("Q", B64Variant::Basic), None);
        assert_eq!(d("QQ=", B64Variant::Basic), None);
        assert_eq!(d("QQ==", B64Variant::Basic).as_deref(), Some(&b"A"[..]));
        assert_eq!(d("QQ==QQ", B64Variant::Basic), None);
        assert_eq!(d("", B64Variant::Basic).as_deref(), Some(&b""[..]));
        assert_eq!(d(&mime, B64Variant::Mime).unwrap(), long);
    }
}
