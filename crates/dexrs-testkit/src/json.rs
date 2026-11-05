//! A small JSON reader and writer (RFC 8259) for the inputs and results of the oracle tools,
//! `tools/javacheck` first. Strings are kept as UTF-16 code units, because the tools write
//! every unit outside printable ASCII as a `\u` escape, lone surrogates included (string
//! constants of the fixtures hold some); numbers are kept as written.

use std::fmt::{self, Write as _};

/// The deepest nesting [`JsonValue::parse`] accepts.
pub const MAX_JSON_DEPTH: usize = 1000;

/// A JSON value.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum JsonValue {
    /// `null`.
    Null,
    /// `true` or `false`.
    Bool(bool),
    /// A number, as written.
    Number(String),
    /// A string, as UTF-16 code units.
    String(Vec<u16>),
    /// An array.
    Array(Vec<JsonValue>),
    /// An object, members in document order.
    Object(Vec<(String, JsonValue)>),
}

/// JSON text that does not parse, with the byte offset where reading stopped.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct JsonError {
    /// Byte offset into the text.
    pub at: usize,
    /// What was wrong there.
    pub reason: &'static str,
}

impl fmt::Display for JsonError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} at byte {}", self.reason, self.at)
    }
}

impl std::error::Error for JsonError {}

impl JsonValue {
    /// A string value from a Rust string.
    pub fn str(s: &str) -> Self {
        Self::String(s.encode_utf16().collect())
    }

    /// An integer value.
    pub fn int(n: i64) -> Self {
        Self::Number(n.to_string())
    }

    /// An array of strings.
    pub fn strs<S: AsRef<str>>(items: impl IntoIterator<Item = S>) -> Self {
        Self::Array(items.into_iter().map(|s| Self::str(s.as_ref())).collect())
    }

    /// An object from `(key, value)` pairs, in order.
    pub fn object<K: Into<String>>(members: impl IntoIterator<Item = (K, JsonValue)>) -> Self {
        Self::Object(members.into_iter().map(|(k, v)| (k.into(), v)).collect())
    }

    /// Reads one JSON value that makes up all of `text` (surrounding whitespace allowed).
    pub fn parse(text: &str) -> Result<Self, JsonError> {
        let mut r = Reader {
            s: text.as_bytes(),
            pos: 0,
        };
        r.ws();
        let v = r.value(0)?;
        r.ws();
        if r.pos != r.s.len() {
            return Err(r.err("trailing characters"));
        }
        Ok(v)
    }

    /// The member `key` of an object; `None` for another value or a missing member.
    pub fn get(&self, key: &str) -> Option<&JsonValue> {
        match self {
            Self::Object(members) => members.iter().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }

    /// The elements of an array, or an empty slice for another value.
    pub fn items(&self) -> &[JsonValue] {
        match self {
            Self::Array(items) => items,
            _ => &[],
        }
    }

    /// The members of an object, or an empty slice for another value.
    pub fn members(&self) -> &[(String, JsonValue)] {
        match self {
            Self::Object(members) => members,
            _ => &[],
        }
    }

    /// The integer a number holds, if it is one that fits an `i64`.
    pub fn as_i64(&self) -> Option<i64> {
        match self {
            Self::Number(n) => n.parse().ok(),
            _ => None,
        }
    }

    /// The integer a number holds, if it is one that fits a `u64`.
    pub fn as_u64(&self) -> Option<u64> {
        match self {
            Self::Number(n) => n.parse().ok(),
            _ => None,
        }
    }

    /// The value of a boolean.
    pub fn as_bool(&self) -> Option<bool> {
        match self {
            Self::Bool(b) => Some(*b),
            _ => None,
        }
    }

    /// The UTF-16 units of a string.
    pub fn as_utf16(&self) -> Option<&[u16]> {
        match self {
            Self::String(units) => Some(units),
            _ => None,
        }
    }

    /// A string's text, with any lone surrogate replaced by U+FFFD.
    pub fn as_string(&self) -> Option<String> {
        self.as_utf16().map(String::from_utf16_lossy)
    }

    /// Whether this is `null`.
    pub fn is_null(&self) -> bool {
        matches!(self, Self::Null)
    }

    /// The compact JSON text: no whitespace, every unit outside printable ASCII escaped.
    pub fn to_json(&self) -> String {
        let mut out = String::new();
        self.write_to(&mut out, None, 0);
        out
    }

    /// The JSON text indented by two spaces per level, with a final newline.
    pub fn to_pretty(&self) -> String {
        let mut out = String::new();
        self.write_to(&mut out, Some("  "), 0);
        out.push('\n');
        out
    }

    fn write_to(&self, out: &mut String, indent: Option<&str>, level: usize) {
        let newline = |out: &mut String, level: usize| {
            if let Some(ind) = indent {
                out.push('\n');
                for _ in 0..level {
                    out.push_str(ind);
                }
            }
        };
        match self {
            Self::Null => out.push_str("null"),
            Self::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
            Self::Number(n) => out.push_str(n),
            Self::String(units) => quote(out, units),
            Self::Array(items) => {
                if items.is_empty() {
                    out.push_str("[]");
                    return;
                }
                let flat = indent.is_none()
                    || items
                        .iter()
                        .all(|v| !matches!(v, Self::Array(_) | Self::Object(_)));
                out.push('[');
                for (i, v) in items.iter().enumerate() {
                    if i > 0 {
                        out.push_str(if flat && indent.is_some() { ", " } else { "," });
                    }
                    if !flat {
                        newline(out, level + 1);
                    }
                    v.write_to(out, indent, level + 1);
                }
                if !flat {
                    newline(out, level);
                }
                out.push(']');
            }
            Self::Object(members) => {
                if members.is_empty() {
                    out.push_str("{}");
                    return;
                }
                out.push('{');
                for (i, (k, v)) in members.iter().enumerate() {
                    if i > 0 {
                        out.push(',');
                    }
                    newline(out, level + 1);
                    quote(out, &k.encode_utf16().collect::<Vec<_>>());
                    out.push_str(if indent.is_some() { ": " } else { ":" });
                    v.write_to(out, indent, level + 1);
                }
                newline(out, level);
                out.push('}');
            }
        }
    }
}

impl fmt::Display for JsonValue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.to_json())
    }
}

fn quote(out: &mut String, units: &[u16]) {
    out.push('"');
    for &u in units {
        match u {
            0x22 => out.push_str("\\\""),
            0x5c => out.push_str("\\\\"),
            0x0a => out.push_str("\\n"),
            0x0d => out.push_str("\\r"),
            0x09 => out.push_str("\\t"),
            0x20..=0x7e => out.push(char::from(u as u8)),
            _ => {
                let _ = write!(out, "\\u{u:04x}");
            }
        }
    }
    out.push('"');
}

struct Reader<'a> {
    s: &'a [u8],
    pos: usize,
}

impl Reader<'_> {
    fn err(&self, reason: &'static str) -> JsonError {
        JsonError {
            at: self.pos,
            reason,
        }
    }

    fn peek(&self) -> Option<u8> {
        self.s.get(self.pos).copied()
    }

    fn ws(&mut self) {
        while matches!(self.peek(), Some(b' ' | b'\t' | b'\n' | b'\r')) {
            self.pos += 1;
        }
    }

    fn expect(&mut self, b: u8) -> Result<(), JsonError> {
        if self.peek() == Some(b) {
            self.pos += 1;
            Ok(())
        } else {
            Err(self.err("unexpected character"))
        }
    }

    fn value(&mut self, depth: usize) -> Result<JsonValue, JsonError> {
        if depth > MAX_JSON_DEPTH {
            return Err(self.err("nesting too deep"));
        }
        match self.peek() {
            None => Err(self.err("unexpected end of input")),
            Some(b'{') => self.object(depth),
            Some(b'[') => self.array(depth),
            Some(b'"') => Ok(JsonValue::String(self.string()?)),
            Some(b't') => self.literal("true", JsonValue::Bool(true)),
            Some(b'f') => self.literal("false", JsonValue::Bool(false)),
            Some(b'n') => self.literal("null", JsonValue::Null),
            Some(b'-' | b'0'..=b'9') => self.number(),
            Some(_) => Err(self.err("unexpected character")),
        }
    }

    fn literal(&mut self, word: &str, v: JsonValue) -> Result<JsonValue, JsonError> {
        if self
            .s
            .get(self.pos..)
            .is_some_and(|r| r.starts_with(word.as_bytes()))
        {
            self.pos += word.len();
            Ok(v)
        } else {
            Err(self.err("bad literal"))
        }
    }

    fn object(&mut self, depth: usize) -> Result<JsonValue, JsonError> {
        self.expect(b'{')?;
        let mut members: Vec<(String, JsonValue)> = Vec::new();
        self.ws();
        if self.peek() == Some(b'}') {
            self.pos += 1;
            return Ok(JsonValue::Object(members));
        }
        loop {
            self.ws();
            let at = self.pos;
            let key = String::from_utf16_lossy(&self.string()?);
            if members.iter().any(|(k, _)| *k == key) {
                return Err(JsonError {
                    at,
                    reason: "duplicate key",
                });
            }
            self.ws();
            self.expect(b':')?;
            self.ws();
            let v = self.value(depth + 1)?;
            members.push((key, v));
            self.ws();
            if self.peek() == Some(b',') {
                self.pos += 1;
                continue;
            }
            self.expect(b'}')?;
            return Ok(JsonValue::Object(members));
        }
    }

    fn array(&mut self, depth: usize) -> Result<JsonValue, JsonError> {
        self.expect(b'[')?;
        let mut items = Vec::new();
        self.ws();
        if self.peek() == Some(b']') {
            self.pos += 1;
            return Ok(JsonValue::Array(items));
        }
        loop {
            self.ws();
            items.push(self.value(depth + 1)?);
            self.ws();
            if self.peek() == Some(b',') {
                self.pos += 1;
                continue;
            }
            self.expect(b']')?;
            return Ok(JsonValue::Array(items));
        }
    }

    fn hex4(&mut self) -> Result<u16, JsonError> {
        let digits = self
            .s
            .get(self.pos..self.pos.saturating_add(4))
            .ok_or_else(|| self.err("short \\u escape"))?;
        let text = std::str::from_utf8(digits).map_err(|_| self.err("bad \\u escape"))?;
        let unit = u16::from_str_radix(text, 16).map_err(|_| self.err("bad \\u escape"))?;
        if !text.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(self.err("bad \\u escape"));
        }
        self.pos += 4;
        Ok(unit)
    }

    fn string(&mut self) -> Result<Vec<u16>, JsonError> {
        self.expect(b'"')?;
        let mut out = Vec::new();
        loop {
            let start = self.pos;
            // A run of plain bytes, copied as UTF-8 text.
            while let Some(b) = self.peek() {
                if b == b'"' || b == b'\\' || b < 0x20 {
                    break;
                }
                self.pos += 1;
            }
            if self.pos > start {
                let run = self.s.get(start..self.pos).unwrap_or_default();
                let text = std::str::from_utf8(run).map_err(|_| JsonError {
                    at: start,
                    reason: "invalid UTF-8",
                })?;
                out.extend(text.encode_utf16());
            }
            match self.peek() {
                None => return Err(self.err("unterminated string")),
                Some(b'"') => {
                    self.pos += 1;
                    return Ok(out);
                }
                Some(b'\\') => {
                    self.pos += 1;
                    let e = self.peek().ok_or_else(|| self.err("unterminated escape"))?;
                    self.pos += 1;
                    match e {
                        b'"' => out.push(0x22),
                        b'\\' => out.push(0x5c),
                        b'/' => out.push(0x2f),
                        b'b' => out.push(0x08),
                        b'f' => out.push(0x0c),
                        b'n' => out.push(0x0a),
                        b'r' => out.push(0x0d),
                        b't' => out.push(0x09),
                        b'u' => {
                            let u = self.hex4()?;
                            out.push(u);
                        }
                        _ => return Err(self.err("bad escape")),
                    }
                }
                Some(_) => return Err(self.err("control character in string")),
            }
        }
    }

    fn number(&mut self) -> Result<JsonValue, JsonError> {
        let start = self.pos;
        if self.peek() == Some(b'-') {
            self.pos += 1;
        }
        let int_start = self.pos;
        while matches!(self.peek(), Some(b'0'..=b'9')) {
            self.pos += 1;
        }
        if self.pos == int_start {
            return Err(self.err("digit expected"));
        }
        if self.s.get(int_start) == Some(&b'0') && self.pos - int_start > 1 {
            return Err(JsonError {
                at: int_start,
                reason: "leading zero",
            });
        }
        if self.peek() == Some(b'.') {
            self.pos += 1;
            let f = self.pos;
            while matches!(self.peek(), Some(b'0'..=b'9')) {
                self.pos += 1;
            }
            if self.pos == f {
                return Err(self.err("digit expected after '.'"));
            }
        }
        if matches!(self.peek(), Some(b'e' | b'E')) {
            self.pos += 1;
            if matches!(self.peek(), Some(b'+' | b'-')) {
                self.pos += 1;
            }
            let f = self.pos;
            while matches!(self.peek(), Some(b'0'..=b'9')) {
                self.pos += 1;
            }
            if self.pos == f {
                return Err(self.err("digit expected in exponent"));
            }
        }
        let text = self.s.get(start..self.pos).unwrap_or_default();
        Ok(JsonValue::Number(
            String::from_utf8_lossy(text).into_owned(),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_and_writes_every_kind() {
        let text = r#"{"a":[1,-2.5e3,true,false,null],"s":"x\ud800y\u00e9\n\"","o":{}}"#;
        let v = JsonValue::parse(text).unwrap();
        assert_eq!(v.get("a").unwrap().items().len(), 5);
        assert_eq!(v.get("a").unwrap().items()[0].as_i64(), Some(1));
        assert_eq!(
            v.get("s").unwrap().as_utf16().unwrap(),
            &[0x78, 0xd800, 0x79, 0xe9, 0x0a, 0x22]
        );
        assert_eq!(v.to_json(), text);
        assert_eq!(JsonValue::parse(&v.to_pretty()).unwrap(), v);
        assert_eq!(
            JsonValue::object([("k", JsonValue::strs(["é", "b"]))]).to_pretty(),
            "{\n  \"k\": [\"\\u00e9\", \"b\"]\n}\n"
        );
    }

    #[test]
    fn rejects_malformed_text() {
        for bad in [
            "",
            "{",
            "[1,]",
            "{\"a\" 1}",
            "01",
            "\"\\x\"",
            "nul",
            "[1] 2",
            "{\"a\":1,\"a\":2}",
            "\"\u{1}\"",
            "\"\\u12g4\"",
            "1.",
            "-",
        ] {
            assert!(JsonValue::parse(bad).is_err(), "{bad:?}");
        }
        let deep = "[".repeat(MAX_JSON_DEPTH + 2);
        assert_eq!(
            JsonValue::parse(&deep).unwrap_err().reason,
            "nesting too deep"
        );
    }

    #[test]
    fn non_ascii_text_round_trips() {
        let v = JsonValue::str("a😀\u{7f}");
        assert_eq!(v.to_json(), "\"a\\ud83d\\ude00\\u007f\"");
        assert_eq!(JsonValue::parse("\"a😀\"").unwrap(), JsonValue::str("a😀"));
        assert_eq!(v.as_string().unwrap(), "a😀\u{7f}");
    }
}
