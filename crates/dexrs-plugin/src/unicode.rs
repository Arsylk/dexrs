//! Java `\uXXXX` Unicode escape/unescape codecs and Cyrillic/Greek homoglyph skeleton mapping
//! shared across `dexrs-vm`, `dexrs-server`, and the `dexrs` CLI.

use std::fmt::Write as _;

/// Decodes Java-style `\uXXXX` Unicode escapes (including UTF-16 surrogate pairs) inside `s`.
///
/// Strings without `\u` pass through unchanged. All other backslashes (`\n`, `\\`, trailing `\`)
/// are preserved verbatim.
///
/// # Errors
///
/// Returns `Err` on truncated or non-hex `\u` escapes or unpaired UTF-16 surrogates.
pub fn unescape_java_unicode(s: &str) -> Result<String, String> {
    if !s.contains("\\u") {
        return Ok(s.to_owned());
    }
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(idx) = rest.find("\\u") {
        let (prefix, after_prefix) = rest.split_at(idx);
        out.push_str(prefix);
        let hex_start = after_prefix.strip_prefix("\\u").unwrap_or("");
        let (code, tail) = parse_unicode_hex4(hex_start, s)?;
        if (0xD800..=0xDBFF).contains(&code) {
            let Some(low_hex) = tail.strip_prefix("\\u") else {
                return Err(format!(
                    "malformed Unicode escape in `{s}`: unpaired high surrogate \\u{code:04x}"
                ));
            };
            let (low, tail2) = parse_unicode_hex4(low_hex, s)?;
            if !(0xDC00..=0xDFFF).contains(&low) {
                return Err(format!(
                    "malformed Unicode escape in `{s}`: expected low surrogate after \\u{code:04x}, got \\u{low:04x}"
                ));
            }
            let cp = 0x10000 + (((u32::from(code) - 0xD800) << 10) | (u32::from(low) - 0xDC00));
            let ch = char::from_u32(cp)
                .ok_or_else(|| format!("invalid Unicode scalar value U+{cp:04X} in `{s}`"))?;
            out.push(ch);
            rest = tail2;
        } else if (0xDC00..=0xDFFF).contains(&code) {
            return Err(format!(
                "malformed Unicode escape in `{s}`: unpaired low surrogate \\u{code:04x}"
            ));
        } else {
            let ch = char::from_u32(u32::from(code))
                .ok_or_else(|| format!("invalid Unicode code point \\u{code:04x} in `{s}`"))?;
            out.push(ch);
            rest = tail;
        }
    }
    out.push_str(rest);
    Ok(out)
}

fn parse_unicode_hex4<'a>(input: &'a str, orig: &str) -> Result<(u16, &'a str), String> {
    let Some(hex) = input.get(..4) else {
        return Err(format!(
            "malformed `\\u` Unicode escape in `{orig}`: expected 4 hex digits"
        ));
    };
    if !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(format!(
            "malformed `\\u{hex}` Unicode escape in `{orig}`: expected 4 hex digits"
        ));
    }
    let code = u16::from_str_radix(hex, 16)
        .map_err(|_| format!("malformed `\\u{hex}` Unicode escape in `{orig}`"))?;
    Ok((code, input.get(4..).unwrap_or("")))
}

/// Formats non-ASCII and ASCII control characters in `s` as lowercase UTF-16 `\uXXXX` escapes
/// (using surrogate pairs for supplementary-plane scalar values), preserving printable ASCII
/// (`0x20..=0x7E`) verbatim.
#[must_use]
pub fn escape_non_ascii_unicode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        if ch.is_ascii() && !ch.is_ascii_control() {
            out.push(ch);
        } else {
            let mut buf = [0u16; 2];
            for unit in ch.encode_utf16(&mut buf) {
                let _ = write!(out, "\\u{unit:04x}");
            }
        }
    }
    out
}

/// Maps common Cyrillic and Greek homoglyph lookalikes used by obfuscators (as well as ASCII
/// letters) to a lowercase ASCII confusable skeleton for method-name suggestions.
#[must_use]
pub fn confusable_skeleton(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        let mapped = match ch {
            '\u{0430}' | '\u{0410}' | '\u{0391}' | '\u{03B1}' => Some('a'),
            '\u{0412}' | '\u{0432}' | '\u{042C}' | '\u{044C}' | '\u{0411}' | '\u{0392}' => {
                Some('b')
            }
            '\u{0441}' | '\u{0421}' => Some('c'),
            '\u{0414}' => Some('d'),
            '\u{0435}' | '\u{0415}' | '\u{0395}' | '\u{03B5}' => Some('e'),
            '\u{041D}' | '\u{043D}' | '\u{0397}' => Some('h'),
            '\u{0456}' | '\u{0406}' | '\u{0399}' | '\u{03B9}' => Some('i'),
            '\u{0458}' | '\u{0408}' => Some('j'),
            '\u{041A}' | '\u{043A}' | '\u{039A}' | '\u{03BA}' => Some('k'),
            '\u{041C}' | '\u{043C}' | '\u{039C}' => Some('m'),
            '\u{039D}' => Some('n'),
            '\u{043E}' | '\u{041E}' | '\u{039F}' | '\u{03BF}' => Some('o'),
            '\u{0440}' | '\u{0420}' | '\u{03A1}' | '\u{03C1}' => Some('p'),
            '\u{0433}' => Some('r'),
            '\u{0455}' | '\u{0405}' => Some('s'),
            '\u{0422}' | '\u{0442}' | '\u{03A4}' | '\u{03C4}' => Some('t'),
            '\u{03C5}' => Some('u'),
            '\u{03BD}' => Some('v'),
            '\u{03C9}' => Some('w'),
            '\u{0445}' | '\u{0425}' | '\u{03A7}' | '\u{03C7}' => Some('x'),
            '\u{0443}' | '\u{0423}' | '\u{03A5}' => Some('y'),
            '\u{0396}' => Some('z'),
            '\u{0417}' | '\u{0437}' => Some('3'),
            _ => None,
        };
        if let Some(ascii) = mapped {
            out.push(ascii);
        } else if ch.is_ascii() {
            out.push(ch.to_ascii_lowercase());
        } else {
            for lc in ch.to_lowercase() {
                out.push(lc);
            }
        }
    }
    out
}
