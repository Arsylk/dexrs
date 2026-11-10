//! A JSON reader and writer (RFC 8259) whose strings are UTF-16 code units.
//!
//! The values that cross the plugin phase's boundaries are written and read here: the inputs
//! and results of the oracle tools (`tools/javacheck` first), the frames of the JVM helper and
//! of replacement pipelines, and the plugin records of `report.json` (`docs/PLUGINS.md` §2).
//! Strings are kept as UTF-16 code units, because the tools write every unit outside printable
//! ASCII as a `\u` escape and lone surrogates must survive (string constants hold some); the
//! writer escapes every unit outside printable ASCII the same way, lone surrogates as `\uXXXX`.
//! Numbers are kept as written. Object members keep their document order, and a duplicate key
//! is an error; finding one costs a set lookup, so a large object reads in `n log n`.
//!
//! An array whose elements are all scalars has a second representation,
//! [`JsonValue::Scalars`]: one [`ScalarList`] holding the elements' compact text, about the
//! size of that text instead of a node and a heap string per element. Only
//! [`JsonValue::parse_compact`] and code that builds a `ScalarList` produce it;
//! [`JsonValue::parse`] never does. It equals the [`JsonValue::Array`] of the same elements,
//! [`items`](JsonValue::items) and [`elements`](JsonValue::elements) read it like one, and the
//! writers print it like one, byte for byte.
//!
//! The crate is a leaf: it depends on nothing, so every layer, the test kit and the CLI can use
//! it (it moved here from `dexrs-testkit`, which re-exports it as `dexrs_testkit::json`).

#![forbid(unsafe_code)]
// Tests assert on inputs they built themselves, so unwrap, indexing and panic are the intended
// failure mode there. The lints stay on for the library build, which --all-targets also runs.
#![cfg_attr(
    test,
    allow(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::indexing_slicing,
        clippy::panic
    )
)]

use std::borrow::Cow;
use std::collections::BTreeSet;
use std::fmt::{self, Write as _};
use std::ops::Range;
use std::sync::OnceLock;

/// The deepest nesting [`JsonValue::parse`] accepts.
pub const MAX_JSON_DEPTH: usize = 1000;

/// An object with more members than this finds a duplicate key through a set of the keys read
/// so far rather than by scanning them.
const SCANNED_KEYS: usize = 8;

/// A JSON value.
///
/// Equality is by content: a [`Scalars`](Self::Scalars) list equals the
/// [`Array`](Self::Array) of the same elements.
#[derive(Clone, Debug)]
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
    /// An array whose elements are all scalars, held as their compact text: what
    /// [`parse_compact`](Self::parse_compact) reads for a non-empty array of scalars, and what
    /// an encoder of a long primitive list builds. Match [`is_array`](Self::is_array) or
    /// [`elements`](Self::elements) rather than `Array(_)` alone to accept both forms. Boxed,
    /// so that a value stays as small as the other variants make it.
    Scalars(Box<ScalarList>),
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
        Self::parse_with(text, false)
    }

    /// Reads like [`parse`](Self::parse), except that a non-empty array whose elements are all
    /// scalars (numbers, booleans, `null`, strings) becomes one [`Scalars`](Self::Scalars)
    /// list. The result equals what `parse` returns and writes the same text, and the same
    /// texts are refused with the same errors; a long list of numbers costs about its text
    /// rather than tens of bytes per element. The decoders of large frames read with it.
    pub fn parse_compact(text: &str) -> Result<Self, JsonError> {
        Self::parse_with(text, true)
    }

    fn parse_with(text: &str, compact: bool) -> Result<Self, JsonError> {
        let mut r = Reader {
            s: text.as_bytes(),
            pos: 0,
            compact,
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

    /// The elements of an array, or an empty slice for another value. A
    /// [`Scalars`](Self::Scalars) list builds its elements on first use and keeps them, at the
    /// cost of an [`Array`](Self::Array); [`elements`](Self::elements) reads either form
    /// without that cost.
    pub fn items(&self) -> &[JsonValue] {
        match self {
            Self::Array(items) => items,
            Self::Scalars(list) => list.items(),
            _ => &[],
        }
    }

    /// The elements of an array in either form, scalars borrowed where they can be; `None`
    /// for another value.
    pub fn elements(&self) -> Option<ElementIter<'_>> {
        match self {
            Self::Array(items) => Some(ElementIter(ElementIterRepr::Items(items.iter()))),
            Self::Scalars(list) => Some(ElementIter(ElementIterRepr::Scalars(list.iter()))),
            _ => None,
        }
    }

    /// Whether this is an array, in either form.
    pub fn is_array(&self) -> bool {
        matches!(self, Self::Array(_) | Self::Scalars(_))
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
            Self::String(units) => quote(out, units.iter().copied()),
            Self::Array(items) => {
                if items.is_empty() {
                    out.push_str("[]");
                    return;
                }
                let flat = indent.is_none() || items.iter().all(|v| !v.is_compound());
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
            Self::Scalars(list) => list.write_to(out, indent.is_some()),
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
                    quote(out, k.encode_utf16());
                    out.push_str(if indent.is_some() { ": " } else { ":" });
                    v.write_to(out, indent, level + 1);
                }
                newline(out, level);
                out.push('}');
            }
        }
    }

    /// Whether this is an array or an object (in a pretty array, such an element takes its
    /// own line).
    fn is_compound(&self) -> bool {
        matches!(self, Self::Array(_) | Self::Object(_) | Self::Scalars(_))
    }
}

impl PartialEq for JsonValue {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Null, Self::Null) => true,
            (Self::Bool(a), Self::Bool(b)) => a == b,
            (Self::Number(a), Self::Number(b)) => a == b,
            (Self::String(a), Self::String(b)) => a == b,
            (Self::Object(a), Self::Object(b)) => a == b,
            (Self::Array(a), Self::Array(b)) => a == b,
            (Self::Scalars(a), Self::Scalars(b)) => a == b,
            (Self::Array(_) | Self::Scalars(_), Self::Array(_) | Self::Scalars(_)) => {
                same_elements(self, other)
            }
            _ => false,
        }
    }
}

impl Eq for JsonValue {}

/// Whether two arrays, in either form, have equal elements.
#[inline(never)]
fn same_elements(a: &JsonValue, b: &JsonValue) -> bool {
    match (a.elements(), b.elements()) {
        (Some(a), Some(b)) => a.len() == b.len() && a.zip(b).all(|(x, y)| x == y),
        _ => false,
    }
}

impl fmt::Display for JsonValue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.to_json())
    }
}

impl From<ScalarList> for JsonValue {
    fn from(list: ScalarList) -> Self {
        Self::Scalars(Box::new(list))
    }
}

/// A list of scalars (`null`, booleans, numbers as written, strings) held as the compact JSON
/// text of its elements: comma-separated, no whitespace, every string unit outside printable
/// ASCII escaped. Build one with the `push_` methods and wrap it in [`JsonValue::Scalars`];
/// [`JsonValue::parse_compact`] reads one for each array of scalars.
#[derive(Default)]
pub struct ScalarList {
    /// The elements' text; always well formed, since only this module writes it.
    text: String,
    len: usize,
    /// The elements as values, built by the first [`items`](Self::items).
    items: OnceLock<Vec<JsonValue>>,
}

impl ScalarList {
    /// An empty list.
    pub fn new() -> Self {
        Self::default()
    }

    /// An empty list whose text has room for `bytes` bytes.
    pub fn with_capacity(bytes: usize) -> Self {
        Self {
            text: String::with_capacity(bytes),
            ..Self::default()
        }
    }

    /// Starts the next element.
    fn begin_element(&mut self) {
        if self.len > 0 {
            self.text.push(',');
        }
        self.len = self.len.saturating_add(1);
        self.items = OnceLock::new();
    }

    /// Appends `null`.
    pub fn push_null(&mut self) {
        self.begin_element();
        self.text.push_str("null");
    }

    /// Appends a boolean.
    pub fn push_bool(&mut self, b: bool) {
        self.begin_element();
        self.text.push_str(if b { "true" } else { "false" });
    }

    /// Appends an integer.
    pub fn push_i64(&mut self, n: i64) {
        self.begin_element();
        let _ = write!(self.text, "{n}");
    }

    /// Appends a string given as UTF-16 code units.
    pub fn push_utf16(&mut self, units: &[u16]) {
        self.begin_element();
        quote(&mut self.text, units.iter().copied());
    }

    /// Appends a string.
    pub fn push_str(&mut self, s: &str) {
        self.begin_element();
        quote(&mut self.text, s.encode_utf16());
    }

    /// Appends a number already checked against the grammar, as written.
    fn push_number(&mut self, n: &str) {
        self.begin_element();
        self.text.push_str(n);
    }

    /// How many elements the list has.
    pub fn len(&self) -> usize {
        self.len
    }

    /// Whether the list has no element.
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// The elements in order, numbers and booleans without allocating.
    pub fn iter(&self) -> ScalarIter<'_> {
        ScalarIter {
            text: &self.text,
            pos: 0,
            left: self.len,
        }
    }

    /// The elements as values, built on first use and kept: the cost of a
    /// [`JsonValue::Array`].
    pub fn items(&self) -> &[JsonValue] {
        self.items
            .get_or_init(|| self.iter().map(|s| s.to_value()).collect())
    }

    fn write_to(&self, out: &mut String, pretty: bool) {
        out.push('[');
        if pretty {
            // The text is ASCII; a comma outside a string separates two elements.
            let (mut in_string, mut escaped) = (false, false);
            for c in self.text.chars() {
                out.push(c);
                if in_string {
                    if escaped {
                        escaped = false;
                    } else if c == '\\' {
                        escaped = true;
                    } else if c == '"' {
                        in_string = false;
                    }
                } else if c == '"' {
                    in_string = true;
                } else if c == ',' {
                    out.push(' ');
                }
            }
        } else {
            out.push_str(&self.text);
        }
        out.push(']');
    }
}

impl<'a> IntoIterator for &'a ScalarList {
    type Item = Scalar<'a>;
    type IntoIter = ScalarIter<'a>;

    fn into_iter(self) -> ScalarIter<'a> {
        self.iter()
    }
}

impl Clone for ScalarList {
    fn clone(&self) -> Self {
        Self {
            text: self.text.clone(),
            len: self.len,
            items: OnceLock::new(),
        }
    }
}

impl fmt::Debug for ScalarList {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "ScalarList([{}])", self.text)
    }
}

impl PartialEq for ScalarList {
    /// Numbers are compared as written and strings are written one way, so equal text is
    /// equal content.
    fn eq(&self, other: &Self) -> bool {
        self.len == other.len && self.text == other.text
    }
}

impl Eq for ScalarList {}

/// One scalar element of an array ([`JsonValue::elements`], [`ScalarList::iter`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Scalar<'a> {
    /// `null`.
    Null,
    /// `true` or `false`.
    Bool(bool),
    /// A number, as written.
    Number(&'a str),
    /// A string's UTF-16 code units: borrowed from an [`JsonValue::Array`]'s element, decoded
    /// from a [`ScalarList`]'s text.
    String(Cow<'a, [u16]>),
}

impl Scalar<'_> {
    /// The integer a number holds, if it is one that fits an `i64`.
    pub fn as_i64(&self) -> Option<i64> {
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

    /// The scalar as a value of its own.
    pub fn to_value(&self) -> JsonValue {
        match self {
            Self::Null => JsonValue::Null,
            Self::Bool(b) => JsonValue::Bool(*b),
            Self::Number(n) => JsonValue::Number((*n).to_owned()),
            Self::String(units) => JsonValue::String(units.to_vec()),
        }
    }
}

impl fmt::Display for Scalar<'_> {
    /// The scalar's compact JSON text.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Null => f.write_str("null"),
            Self::Bool(b) => write!(f, "{b}"),
            Self::Number(n) => f.write_str(n),
            Self::String(units) => {
                let mut out = String::new();
                quote(&mut out, units.iter().copied());
                f.write_str(&out)
            }
        }
    }
}

/// One element of an array in either form ([`JsonValue::elements`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Element<'a> {
    /// A scalar.
    Scalar(Scalar<'a>),
    /// An array or an object.
    Compound(&'a JsonValue),
}

impl<'a> Element<'a> {
    fn of(v: &'a JsonValue) -> Self {
        match v {
            JsonValue::Null => Self::Scalar(Scalar::Null),
            JsonValue::Bool(b) => Self::Scalar(Scalar::Bool(*b)),
            JsonValue::Number(n) => Self::Scalar(Scalar::Number(n)),
            JsonValue::String(units) => Self::Scalar(Scalar::String(Cow::Borrowed(units))),
            JsonValue::Array(_) | JsonValue::Object(_) | JsonValue::Scalars(_) => Self::Compound(v),
        }
    }
}

/// The elements of an array in either form, in order ([`JsonValue::elements`]).
#[derive(Clone, Debug)]
pub struct ElementIter<'a>(ElementIterRepr<'a>);

#[derive(Clone, Debug)]
enum ElementIterRepr<'a> {
    Items(std::slice::Iter<'a, JsonValue>),
    Scalars(ScalarIter<'a>),
}

impl<'a> Iterator for ElementIter<'a> {
    type Item = Element<'a>;

    fn next(&mut self) -> Option<Element<'a>> {
        match &mut self.0 {
            ElementIterRepr::Items(it) => it.next().map(Element::of),
            ElementIterRepr::Scalars(it) => it.next().map(Element::Scalar),
        }
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        match &self.0 {
            ElementIterRepr::Items(it) => it.size_hint(),
            ElementIterRepr::Scalars(it) => it.size_hint(),
        }
    }
}

impl ExactSizeIterator for ElementIter<'_> {}

/// The elements of a [`ScalarList`], in order.
#[derive(Clone, Debug)]
pub struct ScalarIter<'a> {
    text: &'a str,
    pos: usize,
    left: usize,
}

impl<'a> Iterator for ScalarIter<'a> {
    type Item = Scalar<'a>;

    fn next(&mut self) -> Option<Scalar<'a>> {
        if self.left == 0 {
            return None;
        }
        let mut r = Reader {
            s: self.text.as_bytes(),
            pos: self.pos,
            compact: false,
        };
        if r.peek() == Some(b',') {
            r.pos += 1;
        }
        // The list's text is well formed, so reading never fails; were it to, the list
        // would end there rather than yield something it does not hold.
        if let Ok(s) = r.scalar(self.text) {
            self.pos = r.pos;
            self.left -= 1;
            Some(s)
        } else {
            self.left = 0;
            None
        }
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        (self.left, Some(self.left))
    }
}

impl ExactSizeIterator for ScalarIter<'_> {}

/// Whether `key` is among the keys of `members`, read so far; past [`SCANNED_KEYS`] members
/// the keys are kept in `keys`, which then also takes `key`.
#[inline(never)]
fn is_duplicate(
    members: &[(String, JsonValue)],
    keys: &mut Option<BTreeSet<String>>,
    key: &str,
) -> bool {
    if let Some(set) = keys {
        return !set.insert(key.to_owned());
    }
    let seen = members.iter().any(|(k, _)| k == key);
    if !seen && members.len() >= SCANNED_KEYS {
        let mut set: BTreeSet<String> = members.iter().map(|(k, _)| k.clone()).collect();
        set.insert(key.to_owned());
        *keys = Some(set);
    }
    seen
}

fn quote(out: &mut String, units: impl IntoIterator<Item = u16>) {
    out.push('"');
    for u in units {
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
    /// Whether arrays of scalars are read as [`JsonValue::Scalars`].
    compact: bool,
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
            Some(b'[') if self.compact => self.compact_array(depth),
            Some(b'[') => self.array(depth),
            Some(b'"') => Ok(JsonValue::String(self.string()?)),
            Some(b't') => self.literal("true", JsonValue::Bool(true)),
            Some(b'f') => self.literal("false", JsonValue::Bool(false)),
            Some(b'n') => self.literal("null", JsonValue::Null),
            Some(b'-' | b'0'..=b'9') => self.number_value(),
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
        // The keys read so far, once there are more than a scan should cover.
        let mut keys: Option<BTreeSet<String>> = None;
        self.ws();
        if self.peek() == Some(b'}') {
            self.pos += 1;
            return Ok(JsonValue::Object(members));
        }
        loop {
            self.ws();
            let at = self.pos;
            let key = String::from_utf16_lossy(&self.string()?);
            let duplicate = is_duplicate(&members, &mut keys, &key);
            if duplicate {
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

    /// [`array`](Self::array) in compact mode: a list of scalars when every element is one.
    /// A separate copy, so that [`JsonValue::parse`] recurses through frames no larger than
    /// they were before compact reading existed.
    fn compact_array(&mut self, depth: usize) -> Result<JsonValue, JsonError> {
        self.expect(b'[')?;
        let mut items = Vec::new();
        self.ws();
        if self.peek() == Some(b']') {
            self.pos += 1;
            return Ok(JsonValue::Array(items));
        }
        if let Some(v) = self.scalar_run(depth, &mut items)? {
            return Ok(v);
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

    /// In compact mode, reads the array's elements from the first while they are scalars:
    /// the whole array as one list when every element is one (the closing bracket read), else
    /// `None` with the scalars before the first compound element in `items` (the cursor on
    /// it). Kept out of [`array`](Self::array), which recursion stacks a thousand deep.
    #[inline(never)]
    fn scalar_run(
        &mut self,
        depth: usize,
        items: &mut Vec<JsonValue>,
    ) -> Result<Option<JsonValue>, JsonError> {
        let mut list = ScalarList::new();
        loop {
            self.ws();
            if !matches!(
                self.peek(),
                Some(b'"' | b't' | b'f' | b'n' | b'-' | b'0'..=b'9')
            ) {
                items.extend(list.iter().map(|s| s.to_value()));
                return Ok(None);
            }
            if depth + 1 > MAX_JSON_DEPTH {
                return Err(self.err("nesting too deep"));
            }
            self.push_scalar(&mut list)?;
            self.ws();
            if self.peek() == Some(b',') {
                self.pos += 1;
                continue;
            }
            self.expect(b']')?;
            return Ok(Some(JsonValue::from(list)));
        }
    }

    /// Reads the scalar at the cursor onto `list`, checked as [`value`](Self::value) checks
    /// it.
    fn push_scalar(&mut self, list: &mut ScalarList) -> Result<(), JsonError> {
        match self.peek() {
            Some(b'"') => {
                let units = self.string()?;
                list.push_utf16(&units);
            }
            Some(b't') => {
                self.literal("true", JsonValue::Null)?;
                list.push_bool(true);
            }
            Some(b'f') => {
                self.literal("false", JsonValue::Null)?;
                list.push_bool(false);
            }
            Some(b'n') => {
                self.literal("null", JsonValue::Null)?;
                list.push_null();
            }
            _ => {
                let range = self.number()?;
                let text = self
                    .s
                    .get(range)
                    .and_then(|t| std::str::from_utf8(t).ok())
                    .unwrap_or_default();
                list.push_number(text);
            }
        }
        Ok(())
    }

    /// Reads the scalar at the cursor of `text` (which the reader reads), borrowing a number.
    fn scalar<'t>(&mut self, text: &'t str) -> Result<Scalar<'t>, JsonError> {
        Ok(match self.peek() {
            Some(b'"') => Scalar::String(Cow::Owned(self.string()?)),
            Some(b't') => {
                self.literal("true", JsonValue::Null)?;
                Scalar::Bool(true)
            }
            Some(b'f') => {
                self.literal("false", JsonValue::Null)?;
                Scalar::Bool(false)
            }
            Some(b'n') => {
                self.literal("null", JsonValue::Null)?;
                Scalar::Null
            }
            _ => Scalar::Number(text.get(self.number()?).unwrap_or_default()),
        })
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

    /// Reads the number at the cursor as a value.
    #[inline(never)]
    fn number_value(&mut self) -> Result<JsonValue, JsonError> {
        let range = self.number()?;
        let text = self.s.get(range).unwrap_or_default();
        Ok(JsonValue::Number(
            String::from_utf8_lossy(text).into_owned(),
        ))
    }

    /// Checks the number at the cursor against the grammar and returns where it lies.
    fn number(&mut self) -> Result<Range<usize>, JsonError> {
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
        Ok(start..self.pos)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Texts that parse, covering every kind, nesting, mixed arrays and the pretty writer's
    /// flat and broken arrays.
    const CORPUS: &[&str] = &[
        r#"{"a":[1,-2.5e3,true,false,null],"s":"x\ud800y\u00e9\n\"","o":{}}"#,
        "[]",
        "[[]]",
        "[1]",
        "[[1,2],[3]]",
        r#"[1,"a,b","c\"d\\",null,true,2E+5]"#,
        r#"[1,{"k":[2,3]},[4,[5]]]"#,
        r#"{"v":[ 1 , 2 ,3 ],"w":[{"x":[]}],"y":["\u0001","\/"]}"#,
        r#"[{"a":1},2]"#,
        "[\"é😀\"]",
        "0",
        "\"s\"",
    ];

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
            "[01]",
            "[1,nul]",
            "[\"a\",\"\\q\"]",
            "[1 2]",
            "[1,{]",
        ] {
            let e = JsonValue::parse(bad).unwrap_err();
            // The compact reader refuses the same texts the same way.
            assert_eq!(JsonValue::parse_compact(bad).unwrap_err(), e, "{bad:?}");
        }
        let deep = "[".repeat(MAX_JSON_DEPTH + 2);
        assert_eq!(
            JsonValue::parse(&deep).unwrap_err().reason,
            "nesting too deep"
        );
    }

    #[test]
    fn lone_surrogates_and_controls_are_escaped() {
        let v = JsonValue::String(vec![0xdc00, 0x01, 0x2f, 0x7f, 0xd83d]);
        assert_eq!(v.to_json(), "\"\\udc00\\u0001/\\u007f\\ud83d\"");
        assert_eq!(JsonValue::parse(&v.to_json()).unwrap(), v);
        assert_eq!(v.as_string().unwrap(), "\u{fffd}\u{1}/\u{7f}\u{fffd}");
    }

    #[test]
    fn nesting_up_to_the_limit_is_accepted() {
        let n = MAX_JSON_DEPTH + 1;
        let deepest = format!("{}{}", "[".repeat(n), "]".repeat(n));
        assert!(JsonValue::parse(&deepest).is_ok());
        assert!(JsonValue::parse_compact(&deepest).is_ok());
        // A scalar one level below the deepest array is one level too deep, in both readers.
        let over = format!("{}1{}", "[".repeat(n), "]".repeat(n));
        let e = JsonValue::parse(&over).unwrap_err();
        assert_eq!(e.reason, "nesting too deep");
        assert_eq!(JsonValue::parse_compact(&over).unwrap_err(), e);
        let at_limit = format!("{}1{}", "[".repeat(n - 1), "]".repeat(n - 1));
        assert_eq!(
            JsonValue::parse_compact(&at_limit).unwrap(),
            JsonValue::parse(&at_limit).unwrap()
        );
        let e = JsonValue::parse("{\"a\":1,\"a\":2}").unwrap_err();
        assert_eq!((e.at, e.reason), (7, "duplicate key"));
        assert_eq!(e.to_string(), "duplicate key at byte 7");
    }

    #[test]
    fn non_ascii_text_round_trips() {
        let v = JsonValue::str("a😀\u{7f}");
        assert_eq!(v.to_json(), "\"a\\ud83d\\ude00\\u007f\"");
        assert_eq!(JsonValue::parse("\"a😀\"").unwrap(), JsonValue::str("a😀"));
        assert_eq!(v.as_string().unwrap(), "a😀\u{7f}");
    }

    #[test]
    fn duplicate_keys_are_found_in_large_objects() {
        // Past the scanned prefix, the set finds the duplicate at the same offset a scan would.
        let mut text = String::from("{");
        for i in 0..20 {
            let _ = write!(text, "\"k{i}\":{i},");
        }
        let at = text.len();
        text.push_str("\"k3\":0}");
        let e = JsonValue::parse(&text).unwrap_err();
        assert_eq!((e.at, e.reason), (at, "duplicate key"));
        // Keys that differ only in lone surrogates are one key once read lossily.
        assert_eq!(
            JsonValue::parse(r#"{"\ud800":1,"\ud801":2}"#)
                .unwrap_err()
                .reason,
            "duplicate key"
        );
        assert!(JsonValue::parse(&text.replace("\"k3\":0}", "\"k20\":0}")).is_ok());
    }

    #[test]
    fn a_large_object_reads_in_n_log_n() {
        // 200,000 members: scanning every earlier key took tens of minutes in a debug build
        // (80 s for 160,000 in release); with the set it takes well under a second on an idle
        // machine. The bound only catches the quadratic return on a loaded one.
        let n = 200_000;
        let mut text = String::with_capacity(n * 16);
        text.push('{');
        for i in 0..n {
            if i > 0 {
                text.push(',');
            }
            let _ = write!(text, "\"k{i}\":{i}");
        }
        text.push('}');
        let start = std::time::Instant::now();
        let v = JsonValue::parse(&text).unwrap();
        let took = start.elapsed();
        assert_eq!(v.members().len(), n);
        assert_eq!(v.get("k199999").unwrap().as_i64(), Some(199_999));
        assert!(took.as_secs() < 60, "{took:?}");
    }

    #[test]
    fn compact_reading_changes_only_the_representation() {
        for text in CORPUS {
            let tree = JsonValue::parse(text).unwrap();
            let compact = JsonValue::parse_compact(text).unwrap();
            assert_eq!(compact, tree, "{text}");
            assert_eq!(tree, compact, "{text}");
            assert_eq!(compact.to_json(), tree.to_json(), "{text}");
            assert_eq!(compact.to_pretty(), tree.to_pretty(), "{text}");
            assert_eq!(JsonValue::parse_compact(&compact.to_json()).unwrap(), tree);
        }
        let v = JsonValue::parse_compact(r#"{"a":[1,2,3],"b":[1,{}],"c":[],"d":[[1]]}"#).unwrap();
        assert!(matches!(v.get("a"), Some(JsonValue::Scalars(l)) if l.len() == 3));
        assert!(matches!(v.get("b"), Some(JsonValue::Array(items)) if items.len() == 2));
        assert!(matches!(v.get("c"), Some(JsonValue::Array(items)) if items.is_empty()));
        let d = v.get("d").unwrap();
        assert!(matches!(d, JsonValue::Array(items) if matches!(items[0], JsonValue::Scalars(_))));
        // Lists of different content differ, whatever their form.
        assert_ne!(
            JsonValue::parse_compact("[1,2]").unwrap(),
            JsonValue::parse("[1,3]").unwrap()
        );
        assert_ne!(
            JsonValue::parse_compact("[1,2]").unwrap(),
            JsonValue::parse("[1,2,3]").unwrap()
        );
        assert_ne!(
            JsonValue::parse_compact("[1]").unwrap(),
            JsonValue::parse("[[1]]").unwrap()
        );
        assert_ne!(JsonValue::parse_compact("[1]").unwrap(), JsonValue::int(1));
        // Numbers stay as written.
        assert_ne!(
            JsonValue::parse_compact("[1.0]").unwrap(),
            JsonValue::parse("[1]").unwrap()
        );
    }

    #[test]
    fn scalar_lists_read_like_arrays() {
        let text = r#"[1,-2,true,null,"a\ud800,\"",3e2]"#;
        let tree = JsonValue::parse(text).unwrap();
        let compact = JsonValue::parse_compact(text).unwrap();
        assert!(compact.is_array() && tree.is_array() && !JsonValue::Null.is_array());
        assert_eq!(compact.items(), tree.items());
        let a: Vec<Element<'_>> = compact.elements().unwrap().collect();
        let b: Vec<Element<'_>> = tree.elements().unwrap().collect();
        assert_eq!(a, b);
        assert_eq!(compact.elements().unwrap().len(), 6);
        assert_eq!(
            a[..4],
            [
                Element::Scalar(Scalar::Number("1")),
                Element::Scalar(Scalar::Number("-2")),
                Element::Scalar(Scalar::Bool(true)),
                Element::Scalar(Scalar::Null),
            ]
        );
        match &a[4] {
            Element::Scalar(s) => {
                assert_eq!(s.as_utf16().unwrap(), &[0x61, 0xd800, 0x2c, 0x22]);
                assert_eq!(s.to_string(), r#""a\ud800,\"""#);
            }
            Element::Compound(_) => panic!("a string"),
        }
        assert_eq!(Scalar::Number("-2").as_i64(), Some(-2));
        assert_eq!(Scalar::Number("3e2").as_i64(), None);
        assert_eq!(Scalar::Bool(true).as_bool(), Some(true));
        assert_eq!(Scalar::Null.to_value(), JsonValue::Null);
        assert_eq!(Scalar::Null.to_string(), "null");
        assert!(JsonValue::int(1).elements().is_none());
        let nested = JsonValue::parse("[[1],{}]").unwrap();
        assert!(
            nested
                .elements()
                .unwrap()
                .all(|e| matches!(e, Element::Compound(_)))
        );
    }

    #[test]
    fn built_lists_write_and_compare_like_arrays() {
        let mut list = ScalarList::with_capacity(32);
        assert!(list.is_empty());
        list.push_i64(-5);
        list.push_bool(false);
        list.push_null();
        list.push_utf16(&[0x41, 0xdc00]);
        list.push_str("é,\"");
        assert_eq!(list.len(), 5);
        assert_eq!(
            format!("{list:?}"),
            r#"ScalarList([-5,false,null,"A\udc00","\u00e9,\""])"#
        );
        let v = JsonValue::from(list.clone());
        let text = r#"[-5,false,null,"A\udc00","\u00e9,\""]"#;
        assert_eq!(v.to_json(), text);
        assert_eq!(v, JsonValue::parse(text).unwrap());
        assert_eq!(v, JsonValue::parse_compact(text).unwrap());
        assert_eq!(v.to_pretty(), JsonValue::parse(text).unwrap().to_pretty());
        // A comma inside a string is not a separator.
        assert_eq!(
            v.to_pretty(),
            "[-5, false, null, \"A\\udc00\", \"\\u00e9,\\\"\"]\n"
        );
        // A list built after its items were read reads its new element.
        assert_eq!(list.items().len(), 5);
        list.push_i64(7);
        assert_eq!(list.items().len(), 6);
        assert_eq!(list.items()[5], JsonValue::int(7));
        assert_eq!(list.clone(), list);
        // An empty list is an empty array.
        let empty = JsonValue::from(ScalarList::new());
        assert_eq!(empty.to_json(), "[]");
        assert_eq!(empty.to_pretty(), "[]\n");
        assert_eq!(empty, JsonValue::Array(Vec::new()));
        // Nested in a tree, a list breaks its parent's line like an array does.
        let tree = JsonValue::Array(vec![v.clone()]);
        assert_eq!(
            tree.to_pretty(),
            JsonValue::parse(&tree.to_json()).unwrap().to_pretty()
        );
    }

    #[test]
    fn values_stay_small() {
        // Four words: a scalar list is boxed, so trees of other values cost what they did.
        assert!(std::mem::size_of::<JsonValue>() <= 4 * std::mem::size_of::<usize>());
    }

    #[test]
    fn a_long_number_list_is_one_string() {
        // 1,000,000 elements: one list of about the text's size, not a node per element.
        let n = 1_000_000_usize;
        let mut text = String::with_capacity(n * 5);
        let mut expected = 0_i64;
        text.push('[');
        for i in 0..n {
            if i > 0 {
                text.push(',');
            }
            let x = (i % 256) as i64 - 128;
            expected += x;
            let _ = write!(text, "{x}");
        }
        text.push(']');
        let v = JsonValue::parse_compact(&text).unwrap();
        let JsonValue::Scalars(list) = &v else {
            panic!("not a scalar list");
        };
        assert_eq!(list.len(), n);
        assert!(list.text.len() < text.len());
        assert_eq!(v.to_json(), text);
        let sum: i64 = v
            .elements()
            .unwrap()
            .map(|e| match e {
                Element::Scalar(s) => s.as_i64().unwrap(),
                Element::Compound(_) => panic!("a number"),
            })
            .sum();
        assert_eq!(sum, expected);
    }
}
