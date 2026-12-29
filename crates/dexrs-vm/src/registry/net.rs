//! `java.net.URLEncoder` and `java.net.URLDecoder`, after libcore's
//! `application/x-www-form-urlencoded` code. The one-argument members use Android's default
//! charset, UTF-8.

use super::ClassDef;
use super::io_text::decode_all;
use super::support::{Handled, IAE, arg, encode_units};
use crate::eval::Evaluator;
use crate::value::{CharsetKind, EvalValue};

const UNSUPPORTED_ENCODING: &str = "Ljava/io/UnsupportedEncodingException;";
const PERCENT: u16 = b'%' as u16;

/// `URLEncoder.dontNeedEncoding`, which has the space too: it becomes a `+`.
fn is_plain(unit: u16) -> bool {
    u8::try_from(unit).is_ok_and(|b| b.is_ascii_alphanumeric() || b" -_.*".contains(&b))
}

/// `URLEncoder.encode(s, cs)`. Each run of other characters is encoded as one string, which
/// `UTF-16` starts with a byte-order mark.
fn encode(units: &[u16], cs: CharsetKind) -> Vec<u16> {
    let mut out = Vec::with_capacity(units.len());
    for run in units.chunk_by(|a, b| is_plain(*a) == is_plain(*b)) {
        if run.first().is_some_and(|&u| is_plain(u)) {
            out.extend(run.iter().map(|&u| if u == 0x20 { 0x2b } else { u }));
            continue;
        }
        let mark: &[u8] = if cs == CharsetKind::Utf16 {
            &[0xfe, 0xff]
        } else {
            &[]
        };
        for &b in mark.iter().chain(&encode_units(run, cs)) {
            out.extend(format!("%{b:02X}").encode_utf16());
        }
    }
    out
}

/// `URLDecoder.decode(s, cs)`, or the message of its `IllegalArgumentException`. Each run of
/// escapes is decoded as one string.
fn decode(units: &[u16], cs: CharsetKind) -> Result<Vec<u16>, String> {
    let hex = |u: u16| char::from_u32(u32::from(u)).and_then(|c| c.to_digit(16));
    let mut out = Vec::with_capacity(units.len());
    let mut rest = units;
    while let [first, tail @ ..] = rest {
        if *first != PERCENT {
            out.push(if *first == 0x2b { 0x20 } else { *first });
            rest = tail;
            continue;
        }
        let mut bytes = Vec::new();
        while let [PERCENT, high, low, tail @ ..] = rest {
            let (Some(h), Some(l)) = (hex(*high), hex(*low)) else {
                let escape = String::from_utf16_lossy(&[PERCENT, *high, *low]);
                return Err(format!(
                    "URLDecoder: Illegal hex characters in escape (%) pattern : {escape}"
                ));
            };
            bytes.push((h << 4 | l) as u8);
            rest = tail;
        }
        if rest.first() == Some(&PERCENT) {
            return Err("URLDecoder: Incomplete trailing escape (%) pattern".to_owned());
        }
        out.extend(decode_all(&bytes, cs));
    }
    Ok(out)
}

fn charset(ev: &mut Evaluator<'_, '_>, args: &[EvalValue]) -> crate::EvalResult<CharsetKind> {
    match args.get(1) {
        Some(_) => ev.charset_arg(&arg(args, 1), UNSUPPORTED_ENCODING),
        None => Ok(CharsetKind::Utf8),
    }
}

/// The result, `s` itself if nothing changed.
fn changed(ev: &mut Evaluator<'_, '_>, s: EvalValue, old: &[u16], new: Vec<u16>) -> Handled {
    if new == old {
        return Ok(Some(s));
    }
    ev.new_units(new).map(Some)
}

fn url_encode(
    ev: &mut Evaluator<'_, '_>,
    _class: &str,
    _name: &str,
    _desc: &str,
    args: &[EvalValue],
) -> Handled {
    let cs = charset(ev, args)?;
    let s = arg(args, 0);
    let units = ev.units_of(&s)?;
    changed(ev, s, &units, encode(&units, cs))
}

fn url_decode(
    ev: &mut Evaluator<'_, '_>,
    _class: &str,
    _name: &str,
    _desc: &str,
    args: &[EvalValue],
) -> Handled {
    let cs = charset(ev, args)?;
    let s = arg(args, 0);
    let units = ev.units_of(&s)?;
    match decode(&units, cs) {
        Ok(new) => changed(ev, s, &units, new),
        Err(message) => ev.throw_java(IAE, Some(&message)),
    }
}

class! {
    URL_ENCODER = "Ljava/net/URLEncoder;" extends "Ljava/lang/Object;" implements [];
    static "encode" "(Ljava/lang/String;)Ljava/lang/String;" => url_encode;
    static "encode" "(Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;" => url_encode;
}

class! {
    URL_DECODER = "Ljava/net/URLDecoder;" extends "Ljava/lang/Object;" implements [];
    static "decode" "(Ljava/lang/String;)Ljava/lang/String;" => url_decode;
    static "decode" "(Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;" => url_decode;
}

pub static ALL_CLASSES: &[&ClassDef] = &[&URL_ENCODER, &URL_DECODER];
