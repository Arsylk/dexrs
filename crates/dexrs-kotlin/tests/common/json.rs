//! A small JSON reader for the oracle files: RFC 8259 values, with strings kept as their
//! UTF-16 code units (the oracle escapes every unit outside printable ASCII, lone
//! surrogates included) and numbers kept as their text.

use std::fmt::Write as _;

/// A JSON value.
#[derive(Clone, Debug, PartialEq)]
pub enum Json {
    /// `null`.
    Null,
    /// `true` or `false`.
    Bool(bool),
    /// A number, as written.
    Number(String),
    /// A string, as UTF-16 code units.
    String(Vec<u16>),
    /// An array.
    Array(Vec<Json>),
    /// An object, members in file order.
    Object(Vec<(String, Json)>),
}

impl Json {
    /// A string value from a Rust string.
    pub fn str(s: &str) -> Self {
        Self::String(s.encode_utf16().collect())
    }

    /// A string value, or `null`.
    pub fn opt_str(s: Option<&str>) -> Self {
        s.map_or(Self::Null, Self::str)
    }

    /// A number value.
    pub fn int(n: i64) -> Self {
        Self::Number(n.to_string())
    }

    /// The member `key` of an object.
    pub fn get(&self, key: &str) -> Option<&Json> {
        match self {
            Self::Object(members) => members.iter().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }

    /// A short rendering for messages.
    pub fn brief(&self) -> String {
        match self {
            Self::Null => "null".into(),
            Self::Bool(b) => b.to_string(),
            Self::Number(n) => n.clone(),
            Self::String(units) => format!("{:?}", String::from_utf16_lossy(units)),
            Self::Array(items) => {
                let inner: Vec<String> = items.iter().map(Json::brief).collect();
                format!("[{}]", inner.join(", "))
            }
            Self::Object(members) => {
                let mut s = String::from("{");
                for (i, (k, v)) in members.iter().enumerate() {
                    if i > 0 {
                        s.push_str(", ");
                    }
                    let _ = write!(s, "{k}: {}", v.brief());
                }
                s.push('}');
                s
            }
        }
    }
}

impl Json {
    /// The JSON text as `KmDump.java` writes it, with a final newline: two spaces of
    /// indentation per level, one object member per line, an array of scalars on one
    /// line, strings escaped as `super::escape_units` escapes them.
    pub fn write(&self) -> String {
        let mut b = String::new();
        self.write_to(&mut b, "");
        b.push('\n');
        b
    }

    fn write_to(&self, b: &mut String, indent: &str) {
        match self {
            Self::Null => b.push_str("null"),
            Self::Bool(v) => b.push_str(if *v { "true" } else { "false" }),
            Self::Number(n) => b.push_str(n),
            Self::String(units) => quote(b, units),
            Self::Object(members) => {
                if members.is_empty() {
                    b.push_str("{}");
                    return;
                }
                let inner = format!("{indent}  ");
                b.push_str("{\n");
                for (i, (k, v)) in members.iter().enumerate() {
                    if i > 0 {
                        b.push_str(",\n");
                    }
                    b.push_str(&inner);
                    quote(b, &k.encode_utf16().collect::<Vec<u16>>());
                    b.push_str(": ");
                    v.write_to(b, &inner);
                }
                b.push('\n');
                b.push_str(indent);
                b.push('}');
            }
            Self::Array(items) => {
                if items.is_empty() {
                    b.push_str("[]");
                    return;
                }
                if items
                    .iter()
                    .all(|v| !matches!(v, Self::Object(_) | Self::Array(_)))
                {
                    b.push('[');
                    for (i, v) in items.iter().enumerate() {
                        if i > 0 {
                            b.push_str(", ");
                        }
                        v.write_to(b, indent);
                    }
                    b.push(']');
                    return;
                }
                let inner = format!("{indent}  ");
                b.push_str("[\n");
                for (i, v) in items.iter().enumerate() {
                    if i > 0 {
                        b.push_str(",\n");
                    }
                    b.push_str(&inner);
                    v.write_to(b, &inner);
                }
                b.push('\n');
                b.push_str(indent);
                b.push(']');
            }
        }
    }
}

fn quote(b: &mut String, units: &[u16]) {
    b.push('"');
    b.push_str(&super::escape_units(units.iter().copied()));
    b.push('"');
}

/// Parses a whole JSON text.
pub fn parse(text: &[u8]) -> Result<Json, String> {
    let mut p = Parser { s: text, i: 0 };
    p.ws();
    let v = p.value(0)?;
    p.ws();
    if p.i != p.s.len() {
        return Err(format!("trailing data at byte {}", p.i));
    }
    Ok(v)
}

struct Parser<'a> {
    s: &'a [u8],
    i: usize,
}

impl Parser<'_> {
    fn err(&self, what: &str) -> String {
        format!("{what} at byte {}", self.i)
    }

    fn peek(&self) -> Option<u8> {
        self.s.get(self.i).copied()
    }

    fn ws(&mut self) {
        while matches!(self.peek(), Some(b' ' | b'\t' | b'\n' | b'\r')) {
            self.i += 1;
        }
    }

    fn eat(&mut self, b: u8) -> Result<(), String> {
        if self.peek() == Some(b) {
            self.i += 1;
            Ok(())
        } else {
            Err(self.err(&format!("expected {:?}", char::from(b))))
        }
    }

    fn literal(&mut self, word: &str, v: Json) -> Result<Json, String> {
        if self.s[self.i..].starts_with(word.as_bytes()) {
            self.i += word.len();
            Ok(v)
        } else {
            Err(self.err("bad literal"))
        }
    }

    fn value(&mut self, depth: usize) -> Result<Json, String> {
        if depth > 512 {
            return Err(self.err("nested too deeply"));
        }
        match self.peek() {
            Some(b'n') => self.literal("null", Json::Null),
            Some(b't') => self.literal("true", Json::Bool(true)),
            Some(b'f') => self.literal("false", Json::Bool(false)),
            Some(b'"') => self.string().map(Json::String),
            Some(b'[') => {
                self.i += 1;
                let mut items = Vec::new();
                self.ws();
                if self.peek() == Some(b']') {
                    self.i += 1;
                    return Ok(Json::Array(items));
                }
                loop {
                    self.ws();
                    items.push(self.value(depth + 1)?);
                    self.ws();
                    match self.peek() {
                        Some(b',') => self.i += 1,
                        Some(b']') => {
                            self.i += 1;
                            return Ok(Json::Array(items));
                        }
                        _ => return Err(self.err("expected , or ]")),
                    }
                }
            }
            Some(b'{') => {
                self.i += 1;
                let mut members = Vec::new();
                self.ws();
                if self.peek() == Some(b'}') {
                    self.i += 1;
                    return Ok(Json::Object(members));
                }
                loop {
                    self.ws();
                    let key = String::from_utf16(&self.string()?)
                        .map_err(|_| self.err("key is not valid Unicode"))?;
                    self.ws();
                    self.eat(b':')?;
                    self.ws();
                    members.push((key, self.value(depth + 1)?));
                    self.ws();
                    match self.peek() {
                        Some(b',') => self.i += 1,
                        Some(b'}') => {
                            self.i += 1;
                            return Ok(Json::Object(members));
                        }
                        _ => return Err(self.err("expected , or }")),
                    }
                }
            }
            Some(b'-' | b'0'..=b'9') => {
                let start = self.i;
                while matches!(
                    self.peek(),
                    Some(b'-' | b'+' | b'.' | b'e' | b'E' | b'0'..=b'9')
                ) {
                    self.i += 1;
                }
                let text = std::str::from_utf8(&self.s[start..self.i])
                    .map_err(|_| self.err("bad number"))?;
                Ok(Json::Number(text.to_owned()))
            }
            _ => Err(self.err("expected a value")),
        }
    }

    fn string(&mut self) -> Result<Vec<u16>, String> {
        self.eat(b'"')?;
        let mut out = Vec::new();
        loop {
            let b = self.peek().ok_or_else(|| self.err("unterminated string"))?;
            self.i += 1;
            match b {
                b'"' => return Ok(out),
                b'\\' => {
                    let e = self.peek().ok_or_else(|| self.err("unterminated escape"))?;
                    self.i += 1;
                    match e {
                        b'"' => out.push(0x22),
                        b'\\' => out.push(0x5C),
                        b'/' => out.push(0x2F),
                        b'b' => out.push(0x08),
                        b'f' => out.push(0x0C),
                        b'n' => out.push(0x0A),
                        b'r' => out.push(0x0D),
                        b't' => out.push(0x09),
                        b'u' => {
                            let hex = self
                                .s
                                .get(self.i..self.i + 4)
                                .ok_or_else(|| self.err("short \\u escape"))?;
                            let hex = std::str::from_utf8(hex).map_err(|_| self.err("bad \\u"))?;
                            out.push(
                                u16::from_str_radix(hex, 16).map_err(|_| self.err("bad \\u"))?,
                            );
                            self.i += 4;
                        }
                        _ => return Err(self.err("unknown escape")),
                    }
                }
                b if b < 0x20 => return Err(self.err("control character in string")),
                b if b < 0x80 => out.push(u16::from(b)),
                _ => {
                    // Multi-byte UTF-8 (the oracle never writes it, but JSON allows it).
                    let start = self.i - 1;
                    let len = match b {
                        0xC0..=0xDF => 2,
                        0xE0..=0xEF => 3,
                        _ => 4,
                    };
                    let bytes = self
                        .s
                        .get(start..start + len)
                        .ok_or_else(|| self.err("truncated UTF-8"))?;
                    let s = std::str::from_utf8(bytes).map_err(|_| self.err("bad UTF-8"))?;
                    out.extend(s.encode_utf16());
                    self.i = start + len;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_parse() {
        let v = parse(br#"{"a": [1, -2, true, null], "b": "x\"\\\u00e9\ud800", "c": {}}"#).unwrap();
        assert_eq!(
            v.get("a"),
            Some(&Json::Array(vec![
                Json::int(1),
                Json::int(-2),
                Json::Bool(true),
                Json::Null
            ]))
        );
        assert_eq!(
            v.get("b"),
            Some(&Json::String(vec![0x78, 0x22, 0x5C, 0xE9, 0xD800]))
        );
        assert_eq!(v.get("c"), Some(&Json::Object(vec![])));
        assert_eq!(
            v.write(),
            "{\n  \"a\": [1, -2, true, null],\n  \"b\": \"x\\\"\\\\\\u00e9\\ud800\",\n  \"c\": {}\n}\n"
        );
        let nested = parse(br#"[{"a": []}, [1]]"#).unwrap();
        assert_eq!(nested.write(), "[\n  {\n    \"a\": []\n  },\n  [1]\n]\n");
        assert!(parse(b"[1,]").is_err());
        assert!(parse(b"{} x").is_err());
    }
}
