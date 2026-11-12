//! A minimal JSON writer for `report.json` (no external crates in library code).

use std::fmt::Write as _;

/// Appends `s` to `out` as a JSON string literal, escaping quotes, backslashes and control
/// characters; everything else is written as it is (the file is UTF-8).
pub(crate) fn string(out: &mut String, s: &str) {
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 || c == '\u{2028}' || c == '\u{2029}' => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

/// A JSON object or array being written, with comma placement handled.
pub(crate) struct Writer {
    pub out: String,
    first: Vec<bool>,
    indent: usize,
}

impl Writer {
    pub(crate) const fn new() -> Self {
        Self {
            out: String::new(),
            first: Vec::new(),
            indent: 0,
        }
    }

    fn sep(&mut self) {
        if let Some(f) = self.first.last_mut() {
            if *f {
                *f = false;
            } else {
                self.out.push(',');
            }
            self.out.push('\n');
            for _ in 0..self.indent {
                self.out.push_str("  ");
            }
        }
    }

    fn key(&mut self, k: Option<&str>) {
        self.sep();
        if let Some(k) = k {
            string(&mut self.out, k);
            self.out.push_str(": ");
        }
    }

    /// Opens an object (as the value of `k` inside an object, or as an array element).
    pub(crate) fn open_object(&mut self, k: Option<&str>) {
        self.key(k);
        self.out.push('{');
        self.first.push(true);
        self.indent += 1;
    }

    /// Opens an array.
    pub(crate) fn open_array(&mut self, k: Option<&str>) {
        self.key(k);
        self.out.push('[');
        self.first.push(true);
        self.indent += 1;
    }

    /// Closes the innermost object.
    pub(crate) fn close_object(&mut self) {
        self.close('}');
    }

    /// Closes the innermost array.
    pub(crate) fn close_array(&mut self) {
        self.close(']');
    }

    fn close(&mut self, c: char) {
        let empty = self.first.pop().unwrap_or(true);
        self.indent = self.indent.saturating_sub(1);
        if !empty {
            self.out.push('\n');
            for _ in 0..self.indent {
                self.out.push_str("  ");
            }
        }
        self.out.push(c);
    }

    /// Writes a string value.
    pub(crate) fn str(&mut self, k: Option<&str>, v: &str) {
        self.key(k);
        string(&mut self.out, v);
    }

    /// Writes a number.
    pub(crate) fn num(&mut self, k: Option<&str>, v: u64) {
        self.key(k);
        let _ = write!(self.out, "{v}");
    }

    /// Writes a number with three decimals (milliseconds).
    pub(crate) fn millis(&mut self, k: Option<&str>, v: std::time::Duration) {
        self.key(k);
        let _ = write!(self.out, "{:.3}", v.as_secs_f64() * 1000.0);
    }

    /// Writes `null`.
    pub(crate) fn null(&mut self, k: Option<&str>) {
        self.key(k);
        self.out.push_str("null");
    }

    /// Writes `json`, JSON text written elsewhere and indented by two spaces per level
    /// (`dexrs_json::JsonValue::to_pretty`), at the writer's indentation.
    pub(crate) fn raw(&mut self, k: Option<&str>, json: &str) {
        self.key(k);
        let mut lines = json.trim_end_matches('\n').split('\n');
        if let Some(first) = lines.next() {
            self.out.push_str(first);
        }
        for line in lines {
            self.out.push('\n');
            for _ in 0..self.indent {
                self.out.push_str("  ");
            }
            self.out.push_str(line);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strings_are_escaped() {
        let mut s = String::new();
        string(&mut s, "a\"b\\c\nd\u{1}é");
        assert_eq!(s, "\"a\\\"b\\\\c\\nd\\u0001é\"");
    }

    #[test]
    fn raw_text_is_indented_at_its_place() {
        let mut w = Writer::new();
        w.open_object(None);
        w.raw(Some("a"), "{\n  \"b\": 1\n}\n");
        w.close_object();
        assert_eq!(w.out, "{\n  \"a\": {\n    \"b\": 1\n  }\n}");
    }

    #[test]
    fn nesting_places_commas() {
        let mut w = Writer::new();
        w.open_object(None);
        w.num(Some("a"), 1);
        w.open_array(Some("b"));
        w.str(None, "x");
        w.num(None, 2);
        w.close_array();
        w.open_object(Some("c"));
        w.close_object();
        w.close_object();
        assert_eq!(
            w.out,
            "{\n  \"a\": 1,\n  \"b\": [\n    \"x\",\n    2\n  ],\n  \"c\": {}\n}"
        );
    }
}
