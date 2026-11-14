//! The six charsets of `docs/DEOBF.md` §3.2: UTF-8, UTF-16 (with its byte-order mark),
//! UTF-16BE, UTF-16LE, ISO-8859-1 and US-ASCII, by name and through `StandardCharsets`
//! (the plugin's `CharsetHandler` and `StandardCharsetsHandler`).
//!
//! Only well-formed input folds: a decode of malformed bytes, or an encode of a string with
//! an unpaired surrogate or a code unit the charset cannot represent, refuses, since the JDK
//! leaves the replacement behaviour of `String(byte[], ..)` and `getBytes` unspecified.

use super::{Host, JdkMember, arg, charset_of, new_string, ok_bool, ok_int, string};
use crate::refusal::{EvalResult, Reason, refuse};
use crate::value::{CharsetKind, EvalValue, Obj};

type R = EvalResult<Option<EvalValue>>;

/// The charset `name` denotes on every release from `min_sdk` on (§3.6 P4): the canonical
/// names in any case, and the aliases [`crate::platform`] confirms.
#[must_use]
pub fn charset_by_name(name: &[u16], min_sdk: u32) -> Option<CharsetKind> {
    let name = String::from_utf16(name).ok()?;
    let upper = name.to_ascii_uppercase();
    let canonical = [
        CharsetKind::Utf8,
        CharsetKind::Utf16,
        CharsetKind::Utf16Be,
        CharsetKind::Utf16Le,
        CharsetKind::Latin1,
        CharsetKind::Ascii,
    ]
    .into_iter()
    .find(|k| k.name() == upper);
    canonical.or_else(|| crate::platform::charset_alias(&upper, min_sdk))
}

/// Encodes `s` in `cs`.
///
/// # Errors
///
/// [`Reason::Unmodelled`] for an unpaired surrogate or a code unit `cs` cannot represent
/// (replacement is unspecified).
pub fn encode(s: &[u16], cs: CharsetKind) -> EvalResult<Vec<i8>> {
    let mut out = Vec::with_capacity(s.len());
    match cs {
        CharsetKind::Ascii | CharsetKind::Latin1 => {
            let max = if cs == CharsetKind::Ascii { 0x7F } else { 0xFF };
            for &c in s {
                if c > max {
                    return refuse(Reason::Unmodelled, "unmappable code unit");
                }
                out.push(c as u8 as i8);
            }
        }
        CharsetKind::Utf8 => {
            let text = String::from_utf16(s)
                .or_else(|_| refuse(Reason::Unmodelled, "unpaired surrogate"))?;
            out.extend(text.bytes().map(|b| b as i8));
        }
        CharsetKind::Utf16 | CharsetKind::Utf16Be | CharsetKind::Utf16Le => {
            if String::from_utf16(s).is_err() {
                return refuse(Reason::Unmodelled, "unpaired surrogate");
            }
            let le = cs == CharsetKind::Utf16Le;
            // The byte-order mark precedes the first character: an empty string encodes to
            // no bytes at all.
            if cs == CharsetKind::Utf16 && !s.is_empty() {
                out.extend([0xFEu8 as i8, 0xFFu8 as i8]);
            }
            for &c in s {
                let [hi, lo] = c.to_be_bytes();
                if le {
                    out.extend([lo as i8, hi as i8]);
                } else {
                    out.extend([hi as i8, lo as i8]);
                }
            }
        }
    }
    Ok(out)
}

/// Decodes `b` in `cs`.
///
/// # Errors
///
/// [`Reason::Unmodelled`] for malformed input (replacement is unspecified).
pub fn decode(b: &[i8], cs: CharsetKind) -> EvalResult<Vec<u16>> {
    let bytes: Vec<u8> = b.iter().map(|&x| x as u8).collect();
    match cs {
        CharsetKind::Latin1 => Ok(bytes.iter().map(|&x| u16::from(x)).collect()),
        CharsetKind::Ascii => {
            if bytes.iter().any(|&x| x >= 0x80) {
                return refuse(Reason::Unmodelled, "malformed US-ASCII");
            }
            Ok(bytes.iter().map(|&x| u16::from(x)).collect())
        }
        CharsetKind::Utf8 => match std::str::from_utf8(&bytes) {
            Ok(text) => Ok(text.encode_utf16().collect()),
            Err(_) => refuse(Reason::Unmodelled, "malformed UTF-8"),
        },
        CharsetKind::Utf16 | CharsetKind::Utf16Be | CharsetKind::Utf16Le => {
            if bytes.len() % 2 != 0 {
                return refuse(Reason::Unmodelled, "malformed UTF-16");
            }
            let mut le = cs == CharsetKind::Utf16Le;
            let mut body = &bytes[..];
            if cs == CharsetKind::Utf16 {
                match body {
                    [0xFE, 0xFF, rest @ ..] => body = rest,
                    [0xFF, 0xFE, rest @ ..] => {
                        body = rest;
                        le = true;
                    }
                    _ => {}
                }
            }
            let units: Vec<u16> = body
                .chunks_exact(2)
                .map(|p| match *p {
                    [a, b] if le => u16::from_le_bytes([a, b]),
                    [a, b] => u16::from_be_bytes([a, b]),
                    _ => 0,
                })
                .collect();
            if String::from_utf16(&units).is_err() {
                return refuse(Reason::Unmodelled, "malformed UTF-16");
            }
            // A byte-order mark the variant does not consume is decoded differently by the
            // releases' converters; refuse rather than guess.
            if units.first().is_some_and(|&c| c == 0xFEFF || c == 0xFFFE) {
                return refuse(Reason::Platform, "UTF-16 byte-order mark");
            }
            Ok(units)
        }
    }
}

/// `Charset.forName`, `name`, `displayName`, `canEncode`, `equals`, `hashCode` and
/// `toString`. `displayName()` is the canonical name: libcore's `Charset.displayName` returns
/// it at android-4.4_r1 (`luni`), android-7.0.0_r1 and android-16.0.0_r1 (`ojluni`), and
/// Android's `CharsetICU` (libcore `luni` @ android-4.4_r1, android-7.0.0_r1; `external/icu`
/// `android_icu4j/libcore_bridge` @ android-16.0.0_r1) does not override it; the JDK's
/// returns `name()` too.
pub(crate) fn charset_member(host: &mut dyn Host, m: &JdkMember, args: &[EvalValue]) -> R {
    match m.name {
        "forName" => {
            let name = string(host, args, 0)?;
            match charset_by_name(&name, host.opts().min_sdk) {
                Some(cs) => host
                    .heap_mut()
                    .alloc(Obj::Charset(cs))
                    .map(|id| Some(EvalValue::Ref(id))),
                None => refuse(Reason::Unmodelled, "charset name"),
            }
        }
        "name" | "toString" | "displayName" => {
            let cs = charset_of(host, arg(args, 0)?)?;
            new_string(host, super::utf16(cs.name()))
        }
        "canEncode" => {
            charset_of(host, arg(args, 0)?)?;
            ok_bool(true)
        }
        "hashCode" => {
            let cs = charset_of(host, arg(args, 0)?)?;
            ok_int(super::java_hash(&super::utf16(cs.name())))
        }
        "equals" => {
            let cs = charset_of(host, arg(args, 0)?)?;
            match arg(args, 1)? {
                EvalValue::Ref(id) => {
                    ok_bool(matches!(host.heap().get(*id), Some(Obj::Charset(c)) if *c == cs))
                }
                EvalValue::Opaque(_) => refuse(Reason::Opaque, "equals with opaque"),
                _ => ok_bool(false),
            }
        }
        _ => refuse(Reason::Unmodelled, "Charset member"),
    }
}

/// The `StandardCharsets` fields.
pub(crate) fn standard_charset(host: &mut dyn Host, m: &JdkMember, _args: &[EvalValue]) -> R {
    let cs = match m.name {
        "UTF_8" => CharsetKind::Utf8,
        "UTF_16" => CharsetKind::Utf16,
        "UTF_16BE" => CharsetKind::Utf16Be,
        "UTF_16LE" => CharsetKind::Utf16Le,
        "ISO_8859_1" => CharsetKind::Latin1,
        "US_ASCII" => CharsetKind::Ascii,
        _ => return refuse(Reason::Unmodelled, "StandardCharsets field"),
    };
    host.heap_mut()
        .alloc(Obj::Charset(cs))
        .map(|id| Some(EvalValue::Ref(id)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn u(s: &str) -> Vec<u16> {
        s.encode_utf16().collect()
    }

    fn b(v: &[u8]) -> Vec<i8> {
        v.iter().map(|&x| x as i8).collect()
    }

    #[test]
    fn well_formed_text_round_trips() {
        let s = u("h\u{e9}\u{1F600}");
        for cs in [
            CharsetKind::Utf8,
            CharsetKind::Utf16,
            CharsetKind::Utf16Be,
            CharsetKind::Utf16Le,
        ] {
            let e = encode(&s, cs).unwrap();
            assert_eq!(decode(&e, cs).unwrap(), s, "{cs:?}");
        }
        assert_eq!(
            encode(&u("\u{e9}"), CharsetKind::Utf8).unwrap(),
            b(&[0xC3, 0xA9])
        );
        assert_eq!(
            encode(&u("A"), CharsetKind::Utf16).unwrap(),
            b(&[0xFE, 0xFF, 0, 0x41])
        );
        assert_eq!(
            encode(&u("A"), CharsetKind::Utf16Le).unwrap(),
            b(&[0x41, 0])
        );
        assert_eq!(encode(&[], CharsetKind::Utf16).unwrap(), b(&[]));
        assert_eq!(
            decode(&b(&[0xFF, 0xFE, 0x41, 0]), CharsetKind::Utf16).unwrap(),
            u("A")
        );
        assert_eq!(decode(&b(&[0, 0x41]), CharsetKind::Utf16).unwrap(), u("A"));
        assert_eq!(
            decode(&b(&[0xE9]), CharsetKind::Latin1).unwrap(),
            u("\u{e9}")
        );
        assert_eq!(
            encode(&u("\u{e9}"), CharsetKind::Latin1).unwrap(),
            b(&[0xE9])
        );
    }

    #[test]
    fn malformed_and_unmappable_input_refuses() {
        assert!(decode(&b(&[0xC3]), CharsetKind::Utf8).is_err());
        assert!(
            decode(&b(&[0xED, 0xA0, 0x80]), CharsetKind::Utf8).is_err(),
            "CESU surrogate"
        );
        assert!(
            decode(&b(&[0xC0, 0x80]), CharsetKind::Utf8).is_err(),
            "overlong"
        );
        assert!(decode(&b(&[0x80]), CharsetKind::Ascii).is_err());
        assert!(decode(&b(&[0, 0x41, 0]), CharsetKind::Utf16Be).is_err());
        assert!(decode(&b(&[0xD8, 0, 0, 0x41]), CharsetKind::Utf16Be).is_err());
        assert!(encode(&[0xD800], CharsetKind::Utf8).is_err());
        assert!(encode(&u("\u{e9}"), CharsetKind::Ascii).is_err());
        assert!(encode(&u("\u{100}"), CharsetKind::Latin1).is_err());
    }

    #[test]
    fn names_fold_in_any_case() {
        assert_eq!(charset_by_name(&u("utf-8"), 1), Some(CharsetKind::Utf8));
        assert_eq!(
            charset_by_name(&u("Iso-8859-1"), 1),
            Some(CharsetKind::Latin1)
        );
        assert_eq!(charset_by_name(&u("UTF-32"), 1), None);
        assert_eq!(charset_by_name(&[0xD800], 1), None);
    }
}
