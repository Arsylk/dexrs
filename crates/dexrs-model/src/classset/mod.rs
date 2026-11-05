//! Class sets: compact binary files of JVM class declarations, the
//! framework knowledge of `docs/DECOMPILE.md` §3.
//!
//! A [`ClassSet`] owns the bytes of one set and reads them in place; a
//! [`ClassSetBuilder`] writes one from plain records ([`ClassRecord`] and
//! friends), which the `dexrs classset` command fills from class files.
//! [`Program::set_framework`](crate::Program::set_framework) joins a set to a
//! program's hierarchy.
//!
//! A set records, per class: its descriptor, access flags, its own
//! `InnerClasses` entry (outer class, simple name, inner access flags), its
//! member classes, superclass, interfaces and generic signature; per field
//! its name, descriptor, access flags, generic signature and constant value;
//! per method its name, descriptor, access flags, generic signature,
//! declared exceptions, parameter names and flags (`MethodParameters`) and
//! annotation default. Access flags are the class file's 16-bit ones.
//!
//! # Format, version 1
//!
//! Every integer is little-endian. Strings are UTF-8 and referenced by
//! their `u32` index in the string table; `NONE` (`0xFFFF_FFFF`) stands for
//! an absent string, value or list. The file is a 48-byte header
//! followed by eight sections, each starting where the one before it ends,
//! which together fill the file exactly:
//!
//! ```text
//! header        magic "DXCS", version u16 (1), flags u16 (0), label (string),
//!               then the counts: strings, string bytes, classes, fields,
//!               methods, pool entries, parameters, value bytes, and a u32 0
//! string ends   (strings + 1) u32: string i is data[ends[i]..ends[i + 1]];
//!               ends[0] is 0 and the last is the number of string bytes
//! string data   the UTF-8 bytes; the strings are sorted, strictly ascending
//!               by their bytes, so an index orders like the string
//! classes       52 bytes each, sorted strictly by descriptor:
//!               descriptor, access, superclass, signature, inner access
//!               (NONE without an InnerClasses entry), inner outer class,
//!               inner simple name, interfaces (pool start, length),
//!               member classes (pool start, length), fields end, methods end
//! fields        20 bytes each: name, descriptor, access, signature,
//!               constant (value offset)
//! methods       36 bytes each: name, descriptor, access, signature,
//!               exceptions (pool start, length), parameters (start, NONE
//!               without MethodParameters; length), annotation default
//!               (value offset)
//! pool          u32 string indices of class descriptors (interfaces, member
//!               classes, exceptions)
//! parameters    8 bytes each: name (string), access
//! values        tagged values, as JVMS 4.7.16.1 element values: a tag byte
//!               `B C D F I J S Z` followed by 1, 2, 8, 4, 4, 8, 2 or 1 bytes;
//!               `s` and a string; `c` and a type descriptor string; `e` and
//!               an enum type and constant name; `@`, a type, a count and that
//!               many (element name, value) pairs; `[`, a count and that many
//!               values. Nesting is at most 32 deep.
//! ```
//!
//! A class's fields are `fields[previous class's end..its end]` (the ranges
//! tile the table in class order, and the last end is the field count); the
//! same holds for methods. Fields keep their declaration order. Methods are
//! sorted strictly by (name, descriptor), so a lookup is a binary search and
//! a class declares each signature once.
//!
//! [`ClassSet::from_bytes`] checks all of it once: every offset, length,
//! count and index, the order of strings, classes and methods, that every
//! string is UTF-8, that class, field and method descriptors are well
//! formed, and that every value decodes within the value bytes. The views
//! afterwards never fail.
//!
//! It also bounds what reading the set can cost, whatever its records
//! share: the lists of all classes and methods together hold at most as
//! many entries as the pool (the builder writes each list into the pool
//! once, so they are equal), and one value decodes to at most as many bytes
//! of text as the set has bytes, so that a value which names one long
//! string many times is refused rather than copied that many times.

mod builder;

pub use builder::{
    ClassRecord, ClassSetBuilder, FieldRecord, InnerRecord, MethodRecord, ParamRecord,
};

use std::collections::HashSet;
use std::fmt;

use dexrs_format::{TypeDescriptor, TypeKind};

use crate::error::{Error, Result};

/// The magic bytes a class set starts with.
const MAGIC: [u8; 4] = *b"DXCS";
/// An absent string, list or value.
pub(crate) const NONE: u32 = u32::MAX;
/// The size of the header.
const HEADER_LEN: usize = 48;
/// The size of a class record.
const CLASS_LEN: usize = 52;
/// The size of a field record.
const FIELD_LEN: usize = 20;
/// The size of a method record.
const METHOD_LEN: usize = 36;
/// The size of a parameter record.
const PARAM_LEN: usize = 8;
/// How deep arrays and annotations may nest in a value.
pub const MAX_VALUE_DEPTH: u32 = 32;

// Value tags.
const TAG_BYTE: u8 = b'B';
const TAG_CHAR: u8 = b'C';
const TAG_DOUBLE: u8 = b'D';
const TAG_FLOAT: u8 = b'F';
const TAG_INT: u8 = b'I';
const TAG_LONG: u8 = b'J';
const TAG_SHORT: u8 = b'S';
const TAG_BOOLEAN: u8 = b'Z';
const TAG_STRING: u8 = b's';
const TAG_ENUM: u8 = b'e';
const TAG_CLASS: u8 = b'c';
const TAG_ANNOTATION: u8 = b'@';
const TAG_ARRAY: u8 = b'[';

/// A constant value or annotation element value of a class set, as JVMS
/// 4.7.16.1 defines element values. A field's `ConstantValue` uses the
/// scalar forms and [`String`](Self::String); a class file gives `int` for
/// `boolean`, `byte`, `char` and `short` fields, and either form is
/// accepted.
#[derive(Clone, Debug, PartialEq)]
pub enum SetValue {
    /// `B`.
    Byte(i8),
    /// `C`.
    Char(u16),
    /// `D`. The bit pattern is preserved.
    Double(f64),
    /// `F`. The bit pattern is preserved.
    Float(f32),
    /// `I`.
    Int(i32),
    /// `J`.
    Long(i64),
    /// `S`.
    Short(i16),
    /// `Z`.
    Boolean(bool),
    /// `s`.
    String(String),
    /// `e`: an enum constant.
    Enum {
        /// The enum's class descriptor.
        ty: String,
        /// The constant's name.
        name: String,
    },
    /// `c`: a class literal, as a return descriptor (`V` for `void.class`).
    Class(String),
    /// `@`: a nested annotation.
    Annotation {
        /// The annotation type's class descriptor.
        ty: String,
        /// The elements in order: name and value.
        elements: Vec<(String, SetValue)>,
    },
    /// `[`: an array of values.
    Array(Vec<SetValue>),
}

/// The counts and section positions of a class set, from its header.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Layout {
    label: u32,
    strings: u32,
    string_bytes: u32,
    classes: u32,
    fields: u32,
    methods: u32,
    pool: u32,
    params: u32,
    value_bytes: u32,
    ends_at: usize,
    data_at: usize,
    classes_at: usize,
    fields_at: usize,
    methods_at: usize,
    pool_at: usize,
    params_at: usize,
    values_at: usize,
}

/// The little-endian `u32` at `at`, if the bytes hold one there.
fn u32_at(bytes: &[u8], at: usize) -> Option<u32> {
    let end = at.checked_add(4)?;
    let b: [u8; 4] = bytes.get(at..end)?.try_into().ok()?;
    Some(u32::from_le_bytes(b))
}

fn bad(at: usize, what: &'static str) -> Error {
    Error::ClassSet {
        at: at as u64,
        what,
    }
}

/// What a string is as a descriptor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Desc {
    /// `L...;`.
    Class,
    /// An array or a primitive other than `void`.
    OtherType,
    /// `V`.
    Void,
    /// `(...)R`.
    Method,
    /// None of these.
    Invalid,
}

/// Splits one field type descriptor off the front of `s`.
fn split_type(s: &str) -> Option<(&str, &str)> {
    let dims = s.bytes().take_while(|&b| b == b'[').count();
    let rest = s.get(dims..)?;
    let len = match rest.bytes().next()? {
        b'L' => rest.find(';')? + 1,
        _ => 1,
    };
    let end = dims.checked_add(len)?;
    let head = s.get(..end)?;
    match type_kind(head) {
        Desc::Class | Desc::OtherType => Some((head, s.get(end..)?)),
        _ => None,
    }
}

/// The kind of a single type descriptor.
fn type_kind(s: &str) -> Desc {
    match TypeDescriptor::parse(s.as_bytes()) {
        Ok(d) => match d.kind() {
            TypeKind::Class => Desc::Class,
            TypeKind::Primitive(p) if p.is_void() => Desc::Void,
            _ => Desc::OtherType,
        },
        Err(_) => Desc::Invalid,
    }
}

/// What `s` is as a descriptor.
fn classify(s: &str) -> Desc {
    if let Some(mut rest) = s.strip_prefix('(') {
        while !rest.starts_with(')') {
            match split_type(rest) {
                Some((_, tail)) => rest = tail,
                None => return Desc::Invalid,
            }
        }
        return match rest.get(1..).map(type_kind) {
            Some(Desc::Class | Desc::OtherType | Desc::Void) => Desc::Method,
            _ => Desc::Invalid,
        };
    }
    type_kind(s)
}

/// Whether `s` is a well-formed class descriptor.
pub(crate) fn is_class_descriptor(s: &str) -> bool {
    type_kind(s) == Desc::Class
}

/// Whether `s` is a well-formed field type descriptor.
pub(crate) fn is_field_descriptor(s: &str) -> bool {
    matches!(type_kind(s), Desc::Class | Desc::OtherType)
}

/// Whether `s` is a well-formed method descriptor.
pub(crate) fn is_method_descriptor(s: &str) -> bool {
    s.starts_with('(') && classify(s) == Desc::Method
}

/// A class set: the declarations of a platform or library, read from its
/// bytes, which it owns. See the module documentation for the format.
#[derive(Clone)]
pub struct ClassSet {
    bytes: Box<[u8]>,
    layout: Layout,
}

impl fmt::Debug for ClassSet {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ClassSet")
            .field("label", &self.label())
            .field("bytes", &self.bytes.len())
            .field("classes", &self.layout.classes)
            .field("fields", &self.layout.fields)
            .field("methods", &self.layout.methods)
            .field("strings", &self.layout.strings)
            .finish_non_exhaustive()
    }
}

/// Checks one record field that names a string or nothing.
fn optional_string(v: u32, n: u32, at: usize) -> Result<()> {
    if v == NONE || v < n {
        Ok(())
    } else {
        Err(bad(at, "string index out of range"))
    }
}

/// The validation state: descriptor kinds known so far and value offsets
/// already checked.
struct Checker<'b> {
    set: &'b ClassSet,
    kinds: Vec<Option<Desc>>,
    values: HashSet<u32>,
    /// Values decoded so far, nested ones included: values that start
    /// inside one another are each checked, and this bounds the total.
    decoded: u64,
    /// Bytes of text the value being checked decodes to: its strings,
    /// descriptors and element names, each as often as it names them.
    text: u64,
    /// Entries of the lists checked so far: interfaces, member classes and
    /// declared exceptions.
    listed: u64,
}

/// How many values the checks may decode per byte of values: every value
/// takes a byte, and one byte lies inside at most [`MAX_VALUE_DEPTH`]
/// enclosing values, so a set whose values do not overlap stays far below.
const DECODED_PER_BYTE: u64 = 2 * MAX_VALUE_DEPTH as u64 + 2;

impl Checker<'_> {
    fn kind(&mut self, s: u32, at: usize) -> Result<Desc> {
        let slot = self
            .kinds
            .get_mut(s as usize)
            .ok_or_else(|| bad(at, "string index out of range"))?;
        if let Some(k) = *slot {
            return Ok(k);
        }
        let k = classify(self.set.string_or_empty(s));
        *slot = Some(k);
        Ok(k)
    }

    fn class_descriptor(&mut self, s: u32, at: usize) -> Result<()> {
        match self.kind(s, at)? {
            Desc::Class => Ok(()),
            _ => Err(bad(at, "not a class descriptor")),
        }
    }

    fn optional_class(&mut self, s: u32, at: usize) -> Result<()> {
        if s == NONE {
            Ok(())
        } else {
            self.class_descriptor(s, at)
        }
    }

    /// Checks the value at `off` of the value bytes, once per offset.
    fn value(&mut self, off: u32, at: usize) -> Result<()> {
        if off == NONE || !self.values.insert(off) {
            return Ok(());
        }
        self.text = 0;
        let end = self.skip_value(off as usize, 0, at)?;
        debug_assert!(end <= self.set.layout.value_bytes as usize);
        Ok(())
    }

    /// Charges string `s` to the text of the value being checked.
    fn charge(&mut self, s: u32, at: usize) -> Result<()> {
        self.text = self.text.saturating_add(self.set.string_len(s));
        if self.text > self.set.bytes.len() as u64 {
            return Err(bad(
                at,
                "a value decodes to more text than the set has bytes",
            ));
        }
        Ok(())
    }

    /// Checks the list of `len` pool entries from `start`: within the pool,
    /// and with the lists before it holding no more entries than the pool.
    fn list(&mut self, start: u32, len: u32, at: usize) -> Result<()> {
        match start.checked_add(len) {
            Some(end) if end <= self.set.layout.pool => {}
            _ => return Err(bad(at, "list runs past the pool")),
        }
        self.listed += u64::from(len);
        if self.listed > u64::from(self.set.layout.pool) {
            return Err(bad(at, "lists hold more entries than the pool"));
        }
        Ok(())
    }

    /// Checks the value starting at `pos` of the value bytes and returns
    /// where it ends.
    fn skip_value(&mut self, pos: usize, depth: u32, at: usize) -> Result<usize> {
        let set = self.set;
        self.decoded += 1;
        let limit = DECODED_PER_BYTE * (u64::from(set.layout.value_bytes) + 1);
        if self.decoded > limit {
            return Err(bad(at, "values overlap more than any writer makes them"));
        }
        let values = set.values();
        let tag = *values
            .get(pos)
            .ok_or_else(|| bad(at, "value offset out of range"))?;
        let body = pos + 1;
        let fixed = |n: usize| -> Result<usize> {
            let end = body
                .checked_add(n)
                .filter(|&e| e <= values.len())
                .ok_or_else(|| bad(at, "value runs past the value bytes"))?;
            Ok(end)
        };
        let word =
            |p: usize| u32_at(values, p).ok_or_else(|| bad(at, "value runs past the value bytes"));
        match tag {
            TAG_BYTE => fixed(1),
            TAG_BOOLEAN => match values.get(body) {
                Some(0 | 1) => fixed(1),
                _ => Err(bad(at, "boolean value is neither 0 nor 1")),
            },
            TAG_CHAR | TAG_SHORT => fixed(2),
            TAG_INT | TAG_FLOAT => fixed(4),
            TAG_LONG | TAG_DOUBLE => fixed(8),
            TAG_STRING => {
                let s = word(body)?;
                optional_string(s, set.layout.strings, at)?;
                if s == NONE {
                    return Err(bad(at, "string value names no string"));
                }
                self.charge(s, at)?;
                fixed(4)
            }
            TAG_CLASS => {
                let s = word(body)?;
                match self.kind(s, at)? {
                    Desc::Class | Desc::OtherType | Desc::Void => {
                        self.charge(s, at)?;
                        fixed(4)
                    }
                    _ => Err(bad(at, "class value is not a return descriptor")),
                }
            }
            TAG_ENUM => {
                let ty = word(body)?;
                self.class_descriptor(ty, at)?;
                let name = word(body + 4)?;
                if name >= set.layout.strings {
                    return Err(bad(at, "string index out of range"));
                }
                self.charge(ty, at)?;
                self.charge(name, at)?;
                fixed(8)
            }
            TAG_ANNOTATION | TAG_ARRAY => {
                if depth >= MAX_VALUE_DEPTH {
                    return Err(bad(at, "values nest too deeply"));
                }
                let mut p = body;
                if tag == TAG_ANNOTATION {
                    let ty = word(p)?;
                    self.class_descriptor(ty, at)?;
                    self.charge(ty, at)?;
                    p += 4;
                }
                let count = word(p)?;
                p += 4;
                for _ in 0..count {
                    if tag == TAG_ANNOTATION {
                        let name = word(p)?;
                        if name >= set.layout.strings {
                            return Err(bad(at, "string index out of range"));
                        }
                        self.charge(name, at)?;
                        p += 4;
                    }
                    // Each element takes at least one byte, so the loop ends
                    // within the value bytes or fails.
                    p = self.skip_value(p, depth + 1, at)?;
                }
                Ok(p)
            }
            _ => Err(bad(at, "unknown value tag")),
        }
    }
}

impl ClassSet {
    /// The format version this crate writes and reads.
    pub const VERSION: u16 = 1;

    /// Reads a class set, checking all of it (see the module
    /// documentation). Fails with [`Error::ClassSet`] at the first problem.
    pub fn from_bytes(bytes: impl Into<Box<[u8]>>) -> Result<ClassSet> {
        let bytes = bytes.into();
        let layout = Self::layout(&bytes)?;
        let set = ClassSet { bytes, layout };
        set.check()?;
        Ok(set)
    }

    /// Reads the header and places the sections.
    fn layout(bytes: &[u8]) -> Result<Layout> {
        if bytes.len() < HEADER_LEN {
            return Err(bad(bytes.len(), "shorter than a class set header"));
        }
        if bytes.get(..4) != Some(&MAGIC[..]) {
            return Err(bad(0, "not a class set: bad magic"));
        }
        let half = |at: usize| {
            let b: [u8; 2] = bytes.get(at..at + 2)?.try_into().ok()?;
            Some(u16::from_le_bytes(b))
        };
        if half(4) != Some(Self::VERSION) {
            return Err(bad(4, "unsupported class set version"));
        }
        if half(6) != Some(0) {
            return Err(bad(6, "unknown class set flags"));
        }
        let word = |at: usize| u32_at(bytes, at).unwrap_or(NONE);
        if word(44) != 0 {
            return Err(bad(44, "reserved header word is not zero"));
        }
        let mut l = Layout {
            label: word(8),
            strings: word(12),
            string_bytes: word(16),
            classes: word(20),
            fields: word(24),
            methods: word(28),
            pool: word(32),
            params: word(36),
            value_bytes: word(40),
            ..Layout::default()
        };
        if l.strings == NONE || l.classes == NONE || l.fields == NONE || l.methods == NONE {
            return Err(bad(12, "a count is the reserved value"));
        }
        let mut at = HEADER_LEN as u64;
        let mut place = |count: u32, size: u64| -> Result<usize> {
            let start = at;
            at = u64::from(count)
                .checked_mul(size)
                .and_then(|n| at.checked_add(n))
                .filter(|&end| end <= bytes.len() as u64)
                .ok_or_else(|| bad(start as usize, "a section runs past the end of the file"))?;
            usize::try_from(start).map_err(|_| bad(0, "class set too large"))
        };
        l.ends_at = place(l.strings.saturating_add(1), 4)?;
        l.data_at = place(l.string_bytes, 1)?;
        l.classes_at = place(l.classes, CLASS_LEN as u64)?;
        l.fields_at = place(l.fields, FIELD_LEN as u64)?;
        l.methods_at = place(l.methods, METHOD_LEN as u64)?;
        l.pool_at = place(l.pool, 4)?;
        l.params_at = place(l.params, PARAM_LEN as u64)?;
        l.values_at = place(l.value_bytes, 1)?;
        if at != bytes.len() as u64 {
            return Err(bad(at as usize, "bytes after the last section"));
        }
        Ok(l)
    }

    /// Checks every record; see the module documentation.
    fn check(&self) -> Result<()> {
        let l = self.layout;
        // Strings: monotonic ends, UTF-8, strictly ascending.
        if self.end(0) != Some(0) || self.end(l.strings) != Some(l.string_bytes) {
            return Err(bad(l.ends_at, "string ends do not span the string bytes"));
        }
        let mut prev: Option<&[u8]> = None;
        for i in 0..l.strings {
            let at = l.ends_at + 4 * i as usize;
            let (Some(s), Some(e)) = (self.end(i), self.end(i + 1)) else {
                return Err(bad(at, "string end out of range"));
            };
            if e < s {
                return Err(bad(at, "string ends decrease"));
            }
            let raw = self
                .data()
                .get(s as usize..e as usize)
                .ok_or_else(|| bad(at, "string runs past the string bytes"))?;
            if std::str::from_utf8(raw).is_err() {
                return Err(bad(l.data_at + s as usize, "string is not UTF-8"));
            }
            if prev.is_some_and(|p| p >= raw) {
                return Err(bad(at, "strings are not strictly ascending"));
            }
            prev = Some(raw);
        }
        optional_string(l.label, l.strings, 8)?;
        let mut c = Checker {
            set: self,
            kinds: vec![None; l.strings as usize],
            values: HashSet::new(),
            decoded: 0,
            text: 0,
            listed: 0,
        };
        // Every pool entry is a class descriptor, checked once here so that
        // overlapping ranges cost nothing more.
        for i in 0..l.pool {
            let at = l.pool_at + 4 * i as usize;
            c.class_descriptor(self.pool_entry(i), at)?;
        }
        for i in 0..l.params {
            let at = l.params_at + PARAM_LEN * i as usize;
            optional_string(self.param_word(i, 0), l.strings, at)?;
            if self.param_word(i, 1) > 0xFFFF {
                return Err(bad(at, "parameter flags exceed 16 bits"));
            }
        }
        let (mut fields_end, mut methods_end) = (0u32, 0u32);
        let mut prev_desc: Option<u32> = None;
        for i in 0..l.classes {
            let at = l.classes_at + CLASS_LEN * i as usize;
            let w = |k: usize| self.class_word(i, k);
            let desc = w(0);
            c.class_descriptor(desc, at)?;
            if prev_desc.is_some_and(|p| p >= desc) {
                return Err(bad(at, "classes are not sorted strictly by descriptor"));
            }
            prev_desc = Some(desc);
            if w(1) > 0xFFFF {
                return Err(bad(at + 4, "class flags exceed 16 bits"));
            }
            c.optional_class(w(2), at + 8)?;
            optional_string(w(3), l.strings, at + 12)?;
            if w(4) == NONE {
                if w(5) != NONE || w(6) != NONE {
                    return Err(bad(at + 16, "inner class names without an inner entry"));
                }
            } else if w(4) > 0xFFFF {
                return Err(bad(at + 16, "inner class flags exceed 16 bits"));
            }
            c.optional_class(w(5), at + 20)?;
            optional_string(w(6), l.strings, at + 24)?;
            c.list(w(7), w(8), at + 28)?;
            c.list(w(9), w(10), at + 36)?;
            let (fe, me) = (w(11), w(12));
            if fe < fields_end || fe > l.fields || me < methods_end || me > l.methods {
                return Err(bad(at + 44, "member ranges do not tile the member tables"));
            }
            for f in fields_end..fe {
                self.check_field(&mut c, f)?;
            }
            let mut prev_key: Option<(u32, u32)> = None;
            for m in methods_end..me {
                let key = (self.method_word(m, 0), self.method_word(m, 1));
                if prev_key.is_some_and(|p| p >= key) {
                    let at = l.methods_at + METHOD_LEN * m as usize;
                    return Err(bad(
                        at,
                        "methods are not sorted strictly by name and descriptor",
                    ));
                }
                prev_key = Some(key);
                self.check_method(&mut c, m)?;
            }
            fields_end = fe;
            methods_end = me;
        }
        if fields_end != l.fields || methods_end != l.methods {
            return Err(bad(
                l.classes_at,
                "member ranges do not tile the member tables",
            ));
        }
        Ok(())
    }

    fn check_field(&self, c: &mut Checker<'_>, f: u32) -> Result<()> {
        let l = self.layout;
        let at = l.fields_at + FIELD_LEN * f as usize;
        let w = |k: usize| self.field_word(f, k);
        if w(0) >= l.strings {
            return Err(bad(at, "string index out of range"));
        }
        match c.kind(w(1), at + 4)? {
            Desc::Class | Desc::OtherType => {}
            _ => return Err(bad(at + 4, "not a field descriptor")),
        }
        if w(2) > 0xFFFF {
            return Err(bad(at + 8, "field flags exceed 16 bits"));
        }
        optional_string(w(3), l.strings, at + 12)?;
        c.value(w(4), at + 16)
    }

    fn check_method(&self, c: &mut Checker<'_>, m: u32) -> Result<()> {
        let l = self.layout;
        let at = l.methods_at + METHOD_LEN * m as usize;
        let w = |k: usize| self.method_word(m, k);
        if w(0) >= l.strings {
            return Err(bad(at, "string index out of range"));
        }
        if c.kind(w(1), at + 4)? != Desc::Method {
            return Err(bad(at + 4, "not a method descriptor"));
        }
        if w(2) > 0xFFFF {
            return Err(bad(at + 8, "method flags exceed 16 bits"));
        }
        optional_string(w(3), l.strings, at + 12)?;
        c.list(w(4), w(5), at + 16)?;
        let (start, len) = (w(6), w(7));
        if start == NONE {
            if len != 0 {
                return Err(bad(at + 28, "parameters without MethodParameters"));
            }
        } else if start.checked_add(len).is_none_or(|end| end > l.params) {
            return Err(bad(at + 24, "parameters run past the parameter table"));
        }
        c.value(w(8), at + 32)
    }

    // ---- raw access; every position was checked by `from_bytes` ----

    fn end(&self, i: u32) -> Option<u32> {
        u32_at(&self.bytes, self.layout.ends_at + 4 * i as usize)
    }

    fn data(&self) -> &[u8] {
        let l = self.layout;
        self.bytes
            .get(l.data_at..l.data_at + l.string_bytes as usize)
            .unwrap_or(&[])
    }

    fn values(&self) -> &[u8] {
        let l = self.layout;
        self.bytes
            .get(l.values_at..l.values_at + l.value_bytes as usize)
            .unwrap_or(&[])
    }

    fn word(&self, base: usize, record: usize, i: u32, k: usize) -> u32 {
        u32_at(&self.bytes, base + record * i as usize + 4 * k).unwrap_or(NONE)
    }

    pub(crate) fn class_word(&self, i: u32, k: usize) -> u32 {
        self.word(self.layout.classes_at, CLASS_LEN, i, k)
    }

    pub(crate) fn field_word(&self, i: u32, k: usize) -> u32 {
        self.word(self.layout.fields_at, FIELD_LEN, i, k)
    }

    pub(crate) fn method_word(&self, i: u32, k: usize) -> u32 {
        self.word(self.layout.methods_at, METHOD_LEN, i, k)
    }

    fn param_word(&self, i: u32, k: usize) -> u32 {
        self.word(self.layout.params_at, PARAM_LEN, i, k)
    }

    fn pool_entry(&self, i: u32) -> u32 {
        self.word(self.layout.pool_at, 4, i, 0)
    }

    /// The string indices of pool entries `start..start + len`.
    pub(crate) fn pool_indices(&self, start: u32, len: u32) -> impl Iterator<Item = u32> + '_ {
        let end = start.saturating_add(len).min(self.layout.pool);
        (start.min(end)..end).map(move |i| self.pool_entry(i))
    }

    /// The length in bytes of string `i`, zero for an index past the table.
    fn string_len(&self, i: u32) -> u64 {
        match (self.end(i), i.checked_add(1).and_then(|j| self.end(j))) {
            (Some(s), Some(e)) => u64::from(e.saturating_sub(s)),
            _ => 0,
        }
    }

    /// String `i`, empty for an index past the table.
    pub(crate) fn string_or_empty(&self, i: u32) -> &str {
        self.string(i).unwrap_or("")
    }

    /// String `i` of the string table.
    #[must_use]
    pub fn string(&self, i: u32) -> Option<&str> {
        let (s, e) = (self.end(i)?, self.end(i.checked_add(1)?)?);
        std::str::from_utf8(self.data().get(s as usize..e as usize)?).ok()
    }

    /// The string `i` names, `None` for [`NONE`](self).
    fn opt_string(&self, i: u32) -> Option<&str> {
        if i == NONE { None } else { self.string(i) }
    }

    /// The index of string `s` in the string table, if the set holds it.
    #[must_use]
    pub fn find_string(&self, s: &str) -> Option<u32> {
        let (mut lo, mut hi) = (0u32, self.layout.strings);
        let key = s.as_bytes();
        while lo < hi {
            let mid = lo + (hi - lo) / 2;
            match self.string_or_empty(mid).as_bytes().cmp(key) {
                std::cmp::Ordering::Less => lo = mid + 1,
                std::cmp::Ordering::Greater => hi = mid,
                std::cmp::Ordering::Equal => return Some(mid),
            }
        }
        None
    }

    /// The bytes of the set, as [`from_bytes`](Self::from_bytes) read them
    /// and [`ClassSetBuilder::build`] wrote them.
    #[must_use]
    pub fn as_bytes(&self) -> &[u8] {
        &self.bytes
    }

    /// The label the set was built with, such as the name of the platform.
    #[must_use]
    pub fn label(&self) -> Option<&str> {
        self.opt_string(self.layout.label)
    }

    /// Number of classes.
    #[must_use]
    pub fn len(&self) -> usize {
        self.layout.classes as usize
    }

    /// Whether the set holds no class.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.layout.classes == 0
    }

    /// Number of strings in the string table.
    #[must_use]
    pub fn string_count(&self) -> usize {
        self.layout.strings as usize
    }

    /// Number of fields of all classes.
    #[must_use]
    pub fn field_count(&self) -> usize {
        self.layout.fields as usize
    }

    /// Number of methods of all classes.
    #[must_use]
    pub fn method_count(&self) -> usize {
        self.layout.methods as usize
    }

    /// Class `i`, in descriptor order.
    #[must_use]
    pub fn class(&self, i: usize) -> Option<SetClass<'_>> {
        let index = u32::try_from(i).ok().filter(|&i| i < self.layout.classes)?;
        Some(SetClass { set: self, index })
    }

    /// Every class, in descriptor order.
    pub fn classes(&self) -> impl ExactSizeIterator<Item = SetClass<'_>> + '_ {
        (0..self.layout.classes).map(move |index| SetClass { set: self, index })
    }

    /// The class with descriptor `descriptor` (`Ljava/lang/String;`).
    #[must_use]
    pub fn find(&self, descriptor: &str) -> Option<SetClass<'_>> {
        let s = self.find_string(descriptor)?;
        let (mut lo, mut hi) = (0u32, self.layout.classes);
        while lo < hi {
            let mid = lo + (hi - lo) / 2;
            match self.class_word(mid, 0).cmp(&s) {
                std::cmp::Ordering::Less => lo = mid + 1,
                std::cmp::Ordering::Greater => hi = mid,
                std::cmp::Ordering::Equal => {
                    return Some(SetClass {
                        set: self,
                        index: mid,
                    });
                }
            }
        }
        None
    }

    /// The strings of pool entries `start..start + len`.
    fn pool_strings(&self, start: u32, len: u32) -> SetStrings<'_> {
        SetStrings {
            set: self,
            next: start,
            end: start.saturating_add(len).min(self.layout.pool),
        }
    }

    /// Decodes the value at `off` of the value bytes.
    fn read_value(&self, off: u32) -> Option<SetValue> {
        if off == NONE {
            return None;
        }
        self.decode(off as usize, 0).map(|(v, _)| v)
    }

    fn decode(&self, pos: usize, depth: u32) -> Option<(SetValue, usize)> {
        let values = self.values();
        let tag = *values.get(pos)?;
        let p = pos + 1;
        let bytes = |n: usize| values.get(p..p.checked_add(n)?);
        let word = |at: usize| u32_at(values, at);
        let s = |at: usize| self.string(word(at)?).map(str::to_owned);
        Some(match tag {
            TAG_BYTE => (
                SetValue::Byte(i8::from_le_bytes(bytes(1)?.try_into().ok()?)),
                p + 1,
            ),
            TAG_BOOLEAN => (SetValue::Boolean(*bytes(1)?.first()? != 0), p + 1),
            TAG_CHAR => (
                SetValue::Char(u16::from_le_bytes(bytes(2)?.try_into().ok()?)),
                p + 2,
            ),
            TAG_SHORT => (
                SetValue::Short(i16::from_le_bytes(bytes(2)?.try_into().ok()?)),
                p + 2,
            ),
            TAG_INT => (
                SetValue::Int(i32::from_le_bytes(bytes(4)?.try_into().ok()?)),
                p + 4,
            ),
            TAG_FLOAT => (
                SetValue::Float(f32::from_bits(u32::from_le_bytes(
                    bytes(4)?.try_into().ok()?,
                ))),
                p + 4,
            ),
            TAG_LONG => (
                SetValue::Long(i64::from_le_bytes(bytes(8)?.try_into().ok()?)),
                p + 8,
            ),
            TAG_DOUBLE => (
                SetValue::Double(f64::from_bits(u64::from_le_bytes(
                    bytes(8)?.try_into().ok()?,
                ))),
                p + 8,
            ),
            TAG_STRING => (SetValue::String(s(p)?), p + 4),
            TAG_CLASS => (SetValue::Class(s(p)?), p + 4),
            TAG_ENUM => (
                SetValue::Enum {
                    ty: s(p)?,
                    name: s(p + 4)?,
                },
                p + 8,
            ),
            TAG_ANNOTATION | TAG_ARRAY if depth < MAX_VALUE_DEPTH => {
                let mut at = p;
                let ty = if tag == TAG_ANNOTATION {
                    at += 4;
                    Some(s(p)?)
                } else {
                    None
                };
                let count = word(at)?;
                at += 4;
                let mut elements = Vec::new();
                let mut items = Vec::new();
                for _ in 0..count {
                    if ty.is_some() {
                        let name = s(at)?;
                        at += 4;
                        let (v, next) = self.decode(at, depth + 1)?;
                        elements.push((name, v));
                        at = next;
                    } else {
                        let (v, next) = self.decode(at, depth + 1)?;
                        items.push(v);
                        at = next;
                    }
                }
                match ty {
                    Some(ty) => (SetValue::Annotation { ty, elements }, at),
                    None => (SetValue::Array(items), at),
                }
            }
            _ => return None,
        })
    }

    /// Visits the strings a value refers to, without decoding it into an
    /// owned value: `string` for string constants and element names,
    /// `class` for class descriptors (enum and annotation types and class
    /// literals that name a class), `field` for enum constants (type, name).
    pub(crate) fn visit_value(&self, off: u32, visit: &mut dyn FnMut(ValueRef)) {
        if off != NONE {
            self.visit_at(off as usize, 0, visit);
        }
    }

    fn visit_at(&self, pos: usize, depth: u32, visit: &mut dyn FnMut(ValueRef)) -> Option<usize> {
        let values = self.values();
        let tag = *values.get(pos)?;
        let p = pos + 1;
        let word = |at: usize| u32_at(values, at);
        match tag {
            TAG_BYTE | TAG_BOOLEAN => Some(p + 1),
            TAG_CHAR | TAG_SHORT => Some(p + 2),
            TAG_INT | TAG_FLOAT => Some(p + 4),
            TAG_LONG | TAG_DOUBLE => Some(p + 8),
            TAG_STRING => {
                visit(ValueRef::String(word(p)?));
                Some(p + 4)
            }
            TAG_CLASS => {
                visit(ValueRef::Class(word(p)?));
                Some(p + 4)
            }
            TAG_ENUM => {
                visit(ValueRef::Enum(word(p)?, word(p + 4)?));
                Some(p + 8)
            }
            TAG_ANNOTATION | TAG_ARRAY if depth < MAX_VALUE_DEPTH => {
                let mut at = p;
                if tag == TAG_ANNOTATION {
                    visit(ValueRef::Class(word(at)?));
                    at += 4;
                }
                let count = word(at)?;
                at += 4;
                for _ in 0..count {
                    if tag == TAG_ANNOTATION {
                        visit(ValueRef::String(word(at)?));
                        at += 4;
                    }
                    at = self.visit_at(at, depth + 1, visit)?;
                }
                Some(at)
            }
            _ => None,
        }
    }
}

/// A string a value of a class set refers to, by string index, see
/// [`ClassSet::visit_value`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ValueRef {
    /// A string constant or an annotation element name.
    String(u32),
    /// A type descriptor: an annotation or enum type, or a class literal.
    Class(u32),
    /// An enum constant: its type and its name.
    Enum(u32, u32),
}

/// The class descriptors of a list of a class set: interfaces, member
/// classes or declared exceptions.
#[derive(Clone, Debug)]
pub struct SetStrings<'s> {
    set: &'s ClassSet,
    next: u32,
    end: u32,
}

impl<'s> Iterator for SetStrings<'s> {
    type Item = &'s str;

    fn next(&mut self) -> Option<&'s str> {
        if self.next >= self.end {
            return None;
        }
        let s = self.set.pool_entry(self.next);
        self.next += 1;
        Some(self.set.string_or_empty(s))
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        let n = (self.end - self.next.min(self.end)) as usize;
        (n, Some(n))
    }
}

impl ExactSizeIterator for SetStrings<'_> {}

/// The `InnerClasses` entry of a class for itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SetInner<'s> {
    /// The class it is a member of; `None` for a local or anonymous class.
    pub outer: Option<&'s str>,
    /// Its simple name; `None` for an anonymous class.
    pub name: Option<&'s str>,
    /// The access flags it was declared with.
    pub access: u32,
}

/// One class of a [`ClassSet`].
#[derive(Clone, Copy)]
pub struct SetClass<'s> {
    set: &'s ClassSet,
    index: u32,
}

impl fmt::Debug for SetClass<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SetClass")
            .field("index", &self.index)
            .field("descriptor", &self.descriptor())
            .finish_non_exhaustive()
    }
}

impl<'s> SetClass<'s> {
    fn w(&self, k: usize) -> u32 {
        self.set.class_word(self.index, k)
    }

    /// Its position in the set's classes.
    #[must_use]
    pub fn index(&self) -> usize {
        self.index as usize
    }

    /// Its descriptor, such as `Ljava/util/Map$Entry;`.
    #[must_use]
    pub fn descriptor(&self) -> &'s str {
        self.set.string_or_empty(self.w(0))
    }

    /// Its access flags as the class file gives them.
    #[must_use]
    pub fn access(&self) -> u32 {
        self.w(1)
    }

    /// Its superclass, `None` for `java.lang.Object` and for interfaces of
    /// a set built without one.
    #[must_use]
    pub fn superclass(&self) -> Option<&'s str> {
        self.set.opt_string(self.w(2))
    }

    /// Its generic signature.
    #[must_use]
    pub fn signature(&self) -> Option<&'s str> {
        self.set.opt_string(self.w(3))
    }

    /// Its own `InnerClasses` entry, if it is a nested class.
    #[must_use]
    pub fn inner(&self) -> Option<SetInner<'s>> {
        let access = self.w(4);
        (access != NONE).then(|| SetInner {
            outer: self.set.opt_string(self.w(5)),
            name: self.set.opt_string(self.w(6)),
            access,
        })
    }

    /// The interfaces it lists, in order.
    #[must_use]
    pub fn interfaces(&self) -> SetStrings<'s> {
        self.set.pool_strings(self.w(7), self.w(8))
    }

    /// Its member classes.
    #[must_use]
    pub fn member_classes(&self) -> SetStrings<'s> {
        self.set.pool_strings(self.w(9), self.w(10))
    }

    /// The range of its fields in the set's field table.
    pub(crate) fn field_range(&self) -> std::ops::Range<u32> {
        let start = match self.index.checked_sub(1) {
            Some(prev) => self.set.class_word(prev, 11),
            None => 0,
        };
        start..self.w(11).max(start)
    }

    /// The range of its methods in the set's method table.
    pub(crate) fn method_range(&self) -> std::ops::Range<u32> {
        let start = match self.index.checked_sub(1) {
            Some(prev) => self.set.class_word(prev, 12),
            None => 0,
        };
        start..self.w(12).max(start)
    }

    /// Its fields, in declaration order.
    pub fn fields(&self) -> impl ExactSizeIterator<Item = SetField<'s>> + 's {
        let set = self.set;
        self.field_range().map(move |index| SetField { set, index })
    }

    /// Its methods, sorted by name and descriptor.
    pub fn methods(&self) -> impl ExactSizeIterator<Item = SetMethod<'s>> + 's {
        let set = self.set;
        self.method_range()
            .map(move |index| SetMethod { set, index })
    }

    /// The range of its methods named by string `name`.
    pub(crate) fn methods_named_index(&self, name: u32) -> std::ops::Range<u32> {
        let r = self.method_range();
        let set = self.set;
        let first = |pred: &dyn Fn(u32) -> bool| {
            let (mut lo, mut hi) = (r.start, r.end);
            while lo < hi {
                let mid = lo + (hi - lo) / 2;
                if pred(set.method_word(mid, 0)) {
                    lo = mid + 1;
                } else {
                    hi = mid;
                }
            }
            lo
        };
        let start = first(&|n| n < name);
        let end = first(&|n| n <= name);
        start..end
    }

    /// Its methods named `name`: the overloads, sorted by descriptor.
    pub fn methods_named(&self, name: &str) -> impl Iterator<Item = SetMethod<'s>> + 's {
        let set = self.set;
        let range = match set.find_string(name) {
            Some(n) => self.methods_named_index(n),
            None => 0..0,
        };
        range.map(move |index| SetMethod { set, index })
    }

    /// Its method `name` with descriptor `descriptor`.
    #[must_use]
    pub fn method(&self, name: &str, descriptor: &str) -> Option<SetMethod<'s>> {
        self.methods_named(name)
            .find(|m| m.descriptor() == descriptor)
    }

    /// Its field `name` of type `descriptor`.
    #[must_use]
    pub fn field(&self, name: &str, descriptor: &str) -> Option<SetField<'s>> {
        self.fields()
            .find(|f| f.name() == name && f.descriptor() == descriptor)
    }
}

/// One field of a [`ClassSet`].
#[derive(Clone, Copy)]
pub struct SetField<'s> {
    set: &'s ClassSet,
    index: u32,
}

impl fmt::Debug for SetField<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SetField")
            .field("name", &self.name())
            .field("descriptor", &self.descriptor())
            .finish_non_exhaustive()
    }
}

impl<'s> SetField<'s> {
    fn w(&self, k: usize) -> u32 {
        self.set.field_word(self.index, k)
    }

    /// Its position in the set's field table.
    #[must_use]
    pub fn index(&self) -> usize {
        self.index as usize
    }

    /// The field at position `index` of the set's field table.
    pub(crate) fn at(set: &'s ClassSet, index: u32) -> Self {
        Self { set, index }
    }

    /// The index of its name in the set's string table.
    pub(crate) fn name_index(&self) -> u32 {
        self.w(0)
    }

    /// Its name.
    #[must_use]
    pub fn name(&self) -> &'s str {
        self.set.string_or_empty(self.w(0))
    }

    /// Its type descriptor.
    #[must_use]
    pub fn descriptor(&self) -> &'s str {
        self.set.string_or_empty(self.w(1))
    }

    /// Its access flags as the class file gives them.
    #[must_use]
    pub fn access(&self) -> u32 {
        self.w(2)
    }

    /// Its generic signature.
    #[must_use]
    pub fn signature(&self) -> Option<&'s str> {
        self.set.opt_string(self.w(3))
    }

    /// Its constant value (`ConstantValue`).
    #[must_use]
    pub fn constant(&self) -> Option<SetValue> {
        self.set.read_value(self.w(4))
    }

    /// The offset of its constant value in the value bytes.
    pub(crate) fn constant_offset(&self) -> u32 {
        self.w(4)
    }
}

/// One parameter of a method's `MethodParameters`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SetParam<'s> {
    /// Its name, `None` when the attribute gives none.
    pub name: Option<&'s str>,
    /// Its access flags (`final`, `synthetic`, `mandated`).
    pub access: u32,
}

/// One method of a [`ClassSet`].
#[derive(Clone, Copy)]
pub struct SetMethod<'s> {
    set: &'s ClassSet,
    index: u32,
}

impl fmt::Debug for SetMethod<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SetMethod")
            .field("name", &self.name())
            .field("descriptor", &self.descriptor())
            .finish_non_exhaustive()
    }
}

impl<'s> SetMethod<'s> {
    fn w(&self, k: usize) -> u32 {
        self.set.method_word(self.index, k)
    }

    /// Its position in the set's method table.
    #[must_use]
    pub fn index(&self) -> usize {
        self.index as usize
    }

    /// The method at position `index` of the set's method table.
    pub(crate) fn at(set: &'s ClassSet, index: u32) -> Self {
        Self { set, index }
    }

    /// The index of its name in the set's string table.
    pub(crate) fn name_index(&self) -> u32 {
        self.w(0)
    }

    /// Its name.
    #[must_use]
    pub fn name(&self) -> &'s str {
        self.set.string_or_empty(self.w(0))
    }

    /// Its method descriptor.
    #[must_use]
    pub fn descriptor(&self) -> &'s str {
        self.set.string_or_empty(self.w(1))
    }

    /// Its access flags as the class file gives them.
    #[must_use]
    pub fn access(&self) -> u32 {
        self.w(2)
    }

    /// Its generic signature.
    #[must_use]
    pub fn signature(&self) -> Option<&'s str> {
        self.set.opt_string(self.w(3))
    }

    /// The exceptions it declares (`Exceptions`), in order.
    #[must_use]
    pub fn exceptions(&self) -> SetStrings<'s> {
        self.set.pool_strings(self.w(4), self.w(5))
    }

    /// Its `MethodParameters`, `None` when it has none.
    pub fn parameters(&self) -> Option<impl ExactSizeIterator<Item = SetParam<'s>> + 's> {
        let start = self.w(6);
        if start == NONE {
            return None;
        }
        let set = self.set;
        let end = start.saturating_add(self.w(7)).min(set.layout.params);
        Some((start.min(end)..end).map(move |i| SetParam {
            name: set.opt_string(set.param_word(i, 0)),
            access: set.param_word(i, 1),
        }))
    }

    /// Its annotation default (`AnnotationDefault`).
    #[must_use]
    pub fn annotation_default(&self) -> Option<SetValue> {
        self.set.read_value(self.w(8))
    }

    /// The offset of its annotation default in the value bytes.
    pub(crate) fn default_offset(&self) -> u32 {
        self.w(8)
    }
}

#[cfg(test)]
mod tests;
