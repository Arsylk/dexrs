//! Property tests: every literal the printer writes reads back, through an independent Java
//! literal reader written here from JLS §3.3 and §3.10, to the same value; and Modified
//! UTF-8 decoding inverts encoding.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    clippy::many_single_char_names,
    clippy::cast_possible_truncation,
    reason = "tests assert on values they generated themselves"
)]

use dexrs_ast::{JString, Literal};
use dexrs_testkit::XorShift64;

/// JLS §3.3: translates Unicode escapes (`\` preceded by an even number of backslashes,
/// then one or more `u`, then four hex digits) into UTF-16 units.
fn unicode_translate(text: &str) -> Vec<u16> {
    let src: Vec<u16> = text.encode_utf16().collect();
    let mut out = Vec::with_capacity(src.len());
    let mut i = 0;
    let mut backslashes = 0usize;
    while i < src.len() {
        let c = src[i];
        if c == u16::from(b'\\') && backslashes % 2 == 0 && src.get(i + 1) == Some(&u16::from(b'u'))
        {
            let mut j = i + 1;
            while src.get(j) == Some(&u16::from(b'u')) {
                j += 1;
            }
            let hex = String::from_utf16(&src[j..j + 4]).unwrap();
            out.push(u16::from_str_radix(&hex, 16).unwrap());
            i = j + 4;
            backslashes = 0;
            continue;
        }
        if c == u16::from(b'\\') {
            backslashes += 1;
        } else {
            backslashes = 0;
        }
        out.push(c);
        i += 1;
    }
    out
}

/// JLS §3.10.7: the escape sequences of a character or string literal body (already
/// Unicode-translated). Raw line terminators are errors.
fn unescape(body: &[u16]) -> Result<Vec<u16>, String> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < body.len() {
        let c = body[i];
        if c == 10 || c == 13 {
            return Err("line terminator in literal".into());
        }
        if c != u16::from(b'\\') {
            out.push(c);
            i += 1;
            continue;
        }
        let e = *body.get(i + 1).ok_or("dangling backslash")?;
        i += 2;
        let ch = char::from_u32(u32::from(e)).ok_or("bad escape")?;
        let v = match ch {
            'b' => 8,
            't' => 9,
            'n' => 10,
            'f' => 12,
            'r' => 13,
            's' => 32,
            '"' => 34,
            '\'' => 39,
            '\\' => 92,
            '0'..='7' => {
                let max = if ch <= '3' { 3 } else { 2 };
                let mut v = u16::from(ch as u8 - b'0');
                let mut n = 1;
                while n < max {
                    match body.get(i).and_then(|d| char::from_u32(u32::from(*d))) {
                        Some(d @ '0'..='7') => {
                            v = v * 8 + u16::from(d as u8 - b'0');
                            i += 1;
                            n += 1;
                        }
                        _ => break,
                    }
                }
                v
            }
            _ => return Err(format!("bad escape \\{ch}")),
        };
        out.push(v);
    }
    Ok(out)
}

/// Reads one printed literal back into a value of the literal's type.
fn read_back(text: &str) -> Result<Literal, String> {
    let units = unicode_translate(text);
    let t = String::from_utf16_lossy(&units);
    if t == "true" || t == "false" {
        return Ok(Literal::Bool(t == "true"));
    }
    if t == "null" {
        return Ok(Literal::Null);
    }
    if units.first() == Some(&u16::from(b'"')) {
        if units.len() < 2 || units.last() != Some(&u16::from(b'"')) {
            return Err("unterminated string".into());
        }
        let body = &units[1..units.len() - 1];
        // An unescaped quote inside would end the literal early.
        let mut k = 0;
        while k < body.len() {
            if body[k] == u16::from(b'\\') {
                k += 2;
                continue;
            }
            if body[k] == u16::from(b'"') {
                return Err("quote inside string".into());
            }
            k += 1;
        }
        return Ok(Literal::Str(JString::from_utf16(unescape(body)?)));
    }
    if units.first() == Some(&u16::from(b'\'')) {
        let body = &units[1..units.len() - 1];
        let v = unescape(body)?;
        if v.len() != 1 {
            return Err(format!("character literal of {} units", v.len()));
        }
        return Ok(Literal::Char(v[0]));
    }
    for (cast, short) in [("(byte) ", false), ("(short) ", true)] {
        if let Some(rest) = t.strip_prefix(cast) {
            let v: i64 = rest.parse().map_err(|e| format!("{e}"))?;
            return Ok(if short {
                Literal::Short(i16::try_from(v).map_err(|e| e.to_string())?)
            } else {
                Literal::Byte(i8::try_from(v).map_err(|e| e.to_string())?)
            });
        }
    }
    let (neg, body) = match t.strip_prefix('-') {
        Some(b) => (true, b),
        None => (false, t.as_str()),
    };
    let named = match body {
        "Integer.MIN_VALUE" => Some(Literal::Int(i32::MIN)),
        "Integer.MAX_VALUE" => Some(Literal::Int(i32::MAX)),
        "Long.MIN_VALUE" => Some(Literal::Long(i64::MIN)),
        "Long.MAX_VALUE" => Some(Literal::Long(i64::MAX)),
        "Byte.MIN_VALUE" => Some(Literal::Byte(i8::MIN)),
        "Byte.MAX_VALUE" => Some(Literal::Byte(i8::MAX)),
        "Short.MIN_VALUE" => Some(Literal::Short(i16::MIN)),
        "Short.MAX_VALUE" => Some(Literal::Short(i16::MAX)),
        "Float.NaN" => Some(Literal::float(f32::NAN)),
        "Float.POSITIVE_INFINITY" => Some(Literal::float(f32::INFINITY)),
        "Float.NEGATIVE_INFINITY" => Some(Literal::float(f32::NEG_INFINITY)),
        "Float.MAX_VALUE" => Some(Literal::float(f32::MAX)),
        "Float.MIN_VALUE" => Some(Literal::float(f32::from_bits(1))),
        "Double.NaN" => Some(Literal::double(f64::NAN)),
        "Double.POSITIVE_INFINITY" => Some(Literal::double(f64::INFINITY)),
        "Double.NEGATIVE_INFINITY" => Some(Literal::double(f64::NEG_INFINITY)),
        "Double.MAX_VALUE" => Some(Literal::double(f64::MAX)),
        "Double.MIN_VALUE" => Some(Literal::double(f64::from_bits(1))),
        _ => None,
    };
    if let Some(l) = named {
        return Ok(if neg { negate(&l)? } else { l });
    }
    if !body.starts_with(|c: char| c.is_ascii_digit()) {
        return Err(format!("not a literal: {t}"));
    }
    if let Some(digits) = body.strip_suffix('L') {
        // A decimal literal is the magnitude; the minus applies to it (it cannot be MIN).
        let v: i64 = digits.parse().map_err(|e| format!("{e}"))?;
        return Ok(Literal::Long(if neg { -v } else { v }));
    }
    if let Some(digits) = body.strip_suffix('f') {
        let v: f32 = digits.parse().map_err(|e| format!("{e}"))?;
        if v.is_infinite() || (v == 0.0 && digits.bytes().any(|b| (b'1'..=b'9').contains(&b))) {
            return Err("float literal out of range".into());
        }
        return Ok(Literal::float(if neg { -v } else { v }));
    }
    if let Some(digits) = body.strip_suffix('d') {
        let v: f64 = digits.parse().map_err(|e| format!("{e}"))?;
        if v.is_infinite() || (v == 0.0 && digits.bytes().any(|b| (b'1'..=b'9').contains(&b))) {
            return Err("double literal out of range".into());
        }
        return Ok(Literal::double(if neg { -v } else { v }));
    }
    if body.bytes().all(|b| b.is_ascii_digit()) {
        let v: i64 = body.parse().map_err(|e| format!("{e}"))?;
        // 2147483648 is legal only after a minus; an int literal never prints that way.
        let v = if neg { -v } else { v };
        return Ok(Literal::Int(i32::try_from(v).map_err(|e| e.to_string())?));
    }
    Err(format!("not a literal: {t}"))
}

fn negate(l: &Literal) -> Result<Literal, String> {
    Ok(match l {
        Literal::Float(b) => Literal::float(-f32::from_bits(*b)),
        Literal::Double(b) => Literal::double(-f64::from_bits(*b)),
        _ => return Err("negated integral constant".into()),
    })
}

fn same(a: &Literal, b: &Literal) -> bool {
    match (a, b) {
        (Literal::Float(x), Literal::Float(y)) => {
            let (x, y) = (f32::from_bits(*x), f32::from_bits(*y));
            (x.is_nan() && y.is_nan()) || x.to_bits() == y.to_bits()
        }
        (Literal::Double(x), Literal::Double(y)) => {
            let (x, y) = (f64::from_bits(*x), f64::from_bits(*y));
            (x.is_nan() && y.is_nan()) || x.to_bits() == y.to_bits()
        }
        _ => a == b,
    }
}

fn round_trip(l: &Literal) {
    let text = l.to_java();
    assert!(
        !text.contains('\n') && !text.contains('\r'),
        "{l:?} printed across lines: {text:?}"
    );
    match read_back(&text) {
        Ok(back) => assert!(same(l, &back), "{l:?} printed {text:?} read back {back:?}"),
        Err(e) => panic!("{l:?} printed {text:?}: {e}"),
    }
}

fn random_units(rng: &mut XorShift64, len: usize) -> Vec<u16> {
    const SPECIAL: [u16; 16] = [
        0, 8, 9, 10, 12, 13, 34, 39, 92, 117, 0x7F, 0x85, 0xA0, 0x2028, 0x202E, 0xFEFF,
    ];
    (0..len)
        .map(|_| match rng.below(6) {
            0 => SPECIAL[rng.below(SPECIAL.len())],
            1 => 0xD800 + (rng.next_u32() % 0x800) as u16,
            2 => rng.next_u32() as u16,
            3 => 0x20 + (rng.next_u32() % 0x5F) as u16,
            4 => u16::from(b'\\'),
            _ => [u16::from(b'u'), u16::from(b'0'), u16::from(b'a')][rng.below(3)],
        })
        .collect()
}

#[test]
fn literals_round_trip() {
    let mut rng = XorShift64::new(0x5eed_1234);
    let mut fixed = vec![
        Literal::Null,
        Literal::Bool(true),
        Literal::Bool(false),
        Literal::Int(0),
        Literal::Int(-1),
        Literal::Int(i32::MIN),
        Literal::Int(i32::MIN + 1),
        Literal::Int(i32::MAX),
        Literal::Long(i64::MIN),
        Literal::Long(i64::MIN + 1),
        Literal::Long(i64::MAX),
        Literal::Byte(i8::MIN),
        Literal::Byte(i8::MAX),
        Literal::Byte(-1),
        Literal::Short(i16::MIN),
        Literal::Short(-300),
        Literal::Char(0),
        Literal::Char(0xFFFF),
        Literal::Char(0xD800),
        Literal::Char(0xDFFF),
        Literal::float(-0.0),
        Literal::float(0.0),
        Literal::float(f32::MIN_POSITIVE),
        Literal::float(f32::from_bits(1)),
        Literal::float(-f32::from_bits(1)),
        Literal::float(f32::from_bits(0x7FC0_0001)),
        Literal::float(f32::EPSILON),
        Literal::double(-0.0),
        Literal::double(f64::MIN_POSITIVE),
        Literal::double(f64::from_bits(1)),
        Literal::double(f64::from_bits(0x000F_FFFF_FFFF_FFFF)),
        Literal::double(1e23),
        Literal::double(f64::MAX),
        Literal::double(-f64::MAX),
        Literal::string(""),
        Literal::string("\\u0022"),
        Literal::string("\\\\u000a"),
        Literal::string("😀 \u{e000} \u{10ffff}"),
    ];
    for c in 0..=0xFFFFu16 {
        fixed.push(Literal::Char(c));
    }
    for l in &fixed {
        round_trip(l);
    }
    for _ in 0..20_000 {
        let x = rng.next_u64();
        round_trip(&Literal::Int(x as i32));
        round_trip(&Literal::Long(x as i64));
        round_trip(&Literal::Byte(x as i8));
        round_trip(&Literal::Short(x as i16));
        round_trip(&Literal::Float(x as u32));
        round_trip(&Literal::Double(x));
        // Small magnitudes too, where the shortest form has few digits.
        round_trip(&Literal::float(f32::from((x % 10_000) as u16) / 100.0));
        round_trip(&Literal::double(f64::from((x % 1_000_000) as u32) / 1000.0));
    }
    for _ in 0..5_000 {
        let len = rng.below(12);
        round_trip(&Literal::Str(JString::from_utf16(random_units(
            &mut rng, len,
        ))));
    }
}

/// Encodes UTF-16 units as Modified UTF-8 (each unit separately, NUL as two bytes).
fn mutf8(units: &[u16]) -> Vec<u8> {
    let mut out = Vec::new();
    for &u in units {
        let u = u32::from(u);
        if u != 0 && u < 0x80 {
            out.push(u as u8);
        } else if u < 0x800 {
            out.push(0xC0 | (u >> 6) as u8);
            out.push(0x80 | (u & 0x3F) as u8);
        } else {
            out.push(0xE0 | (u >> 12) as u8);
            out.push(0x80 | ((u >> 6) & 0x3F) as u8);
            out.push(0x80 | (u & 0x3F) as u8);
        }
    }
    out
}

#[test]
fn mutf8_decoding_inverts_encoding() {
    let mut rng = XorShift64::new(77);
    for _ in 0..5_000 {
        let len = rng.below(20);
        let units = random_units(&mut rng, len);
        let decoded = JString::from_mutf8(&mutf8(&units)).unwrap();
        assert_eq!(decoded.units(), units.as_slice());
    }
}
