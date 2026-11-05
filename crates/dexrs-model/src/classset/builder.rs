//! Writing class sets from plain records.

use std::collections::{BTreeMap, BTreeSet, HashSet};

use super::{
    CLASS_LEN, ClassSet, FIELD_LEN, HEADER_LEN, MAGIC, MAX_VALUE_DEPTH, METHOD_LEN, NONE,
    PARAM_LEN, SetValue, TAG_ANNOTATION, TAG_ARRAY, TAG_BOOLEAN, TAG_BYTE, TAG_CHAR, TAG_CLASS,
    TAG_DOUBLE, TAG_ENUM, TAG_FLOAT, TAG_INT, TAG_LONG, TAG_SHORT, TAG_STRING, is_class_descriptor,
    is_field_descriptor, is_method_descriptor, type_kind,
};
use crate::error::{Error, Result};

/// The `InnerClasses` entry of a class for itself.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct InnerRecord {
    /// The class it is a member of (`outer_class_info`), `None` for a local
    /// or anonymous class.
    pub outer: Option<String>,
    /// Its simple name (`inner_name`), `None` for an anonymous class.
    pub name: Option<String>,
    /// Its declared access flags (`inner_class_access_flags`).
    pub access: u32,
}

/// One parameter of a method's `MethodParameters` attribute.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ParamRecord {
    /// Its name, `None` when the attribute gives none.
    pub name: Option<String>,
    /// Its access flags.
    pub access: u32,
}

/// The declaration of one field.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FieldRecord {
    /// Its name.
    pub name: String,
    /// Its type descriptor.
    pub descriptor: String,
    /// Its access flags (16 bits).
    pub access: u32,
    /// Its generic signature (`Signature`).
    pub signature: Option<String>,
    /// Its constant value (`ConstantValue`).
    pub constant: Option<SetValue>,
}

/// The declaration of one method.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MethodRecord {
    /// Its name.
    pub name: String,
    /// Its method descriptor.
    pub descriptor: String,
    /// Its access flags (16 bits).
    pub access: u32,
    /// Its generic signature (`Signature`).
    pub signature: Option<String>,
    /// The class descriptors of the exceptions it declares (`Exceptions`).
    pub exceptions: Vec<String>,
    /// Its `MethodParameters`, `None` when it has none.
    pub parameters: Option<Vec<ParamRecord>>,
    /// Its annotation default (`AnnotationDefault`).
    pub annotation_default: Option<SetValue>,
}

/// The declarations of one class, as [`ClassSetBuilder::add`] takes them.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ClassRecord {
    /// Its descriptor, such as `Ljava/util/Map$Entry;`.
    pub descriptor: String,
    /// Its access flags (16 bits).
    pub access: u32,
    /// Its superclass descriptor.
    pub superclass: Option<String>,
    /// The descriptors of the interfaces it lists, in order.
    pub interfaces: Vec<String>,
    /// Its generic signature (`Signature`).
    pub signature: Option<String>,
    /// Its own `InnerClasses` entry, when it is a nested class.
    pub inner: Option<InnerRecord>,
    /// The descriptors of its member classes.
    pub member_classes: Vec<String>,
    /// Its fields, in declaration order, which the set keeps.
    pub fields: Vec<FieldRecord>,
    /// Its methods; the set sorts them by name and descriptor.
    pub methods: Vec<MethodRecord>,
}

/// Builds a class set: records in, the bytes [`ClassSet::from_bytes`] reads
/// out.
///
/// ```
/// use dexrs_model::classset::{ClassRecord, ClassSet, ClassSetBuilder, MethodRecord};
///
/// let mut builder = ClassSetBuilder::new();
/// builder.set_label("demo");
/// builder.add(ClassRecord {
///     descriptor: "Ljava/lang/Runnable;".into(),
///     access: 0x601,
///     superclass: Some("Ljava/lang/Object;".into()),
///     methods: vec![MethodRecord {
///         name: "run".into(),
///         descriptor: "()V".into(),
///         access: 0x401,
///         ..MethodRecord::default()
///     }],
///     ..ClassRecord::default()
/// })?;
/// let set = ClassSet::from_bytes(builder.build()?)?;
/// assert_eq!(set.find("Ljava/lang/Runnable;").unwrap().methods().count(), 1);
/// # Ok::<(), dexrs_model::Error>(())
/// ```
#[derive(Clone, Debug, Default)]
pub struct ClassSetBuilder {
    label: Option<String>,
    classes: BTreeMap<String, ClassRecord>,
}

fn record_error(class: &str, what: &'static str) -> Error {
    Error::ClassRecord {
        class: class.into(),
        what,
    }
}

/// Checks the descriptors a value names and its depth.
fn check_value(class: &str, v: &SetValue, depth: u32) -> Result<()> {
    match v {
        SetValue::Enum { ty, .. } if !is_class_descriptor(ty) => Err(record_error(
            class,
            "enum value type is not a class descriptor",
        )),
        SetValue::Class(d) if super::Desc::Invalid == type_kind(d) => {
            Err(record_error(class, "class value is not a type descriptor"))
        }
        SetValue::Annotation { ty, elements } => {
            if !is_class_descriptor(ty) {
                return Err(record_error(
                    class,
                    "annotation type is not a class descriptor",
                ));
            }
            if depth >= MAX_VALUE_DEPTH {
                return Err(record_error(class, "values nest too deeply"));
            }
            elements
                .iter()
                .try_for_each(|(_, v)| check_value(class, v, depth + 1))
        }
        SetValue::Array(items) => {
            if depth >= MAX_VALUE_DEPTH {
                return Err(record_error(class, "values nest too deeply"));
            }
            items
                .iter()
                .try_for_each(|v| check_value(class, v, depth + 1))
        }
        _ => Ok(()),
    }
}

/// The bytes of text a value decodes to: its strings, descriptors and
/// element names, each as often as it names them, as
/// [`ClassSet::from_bytes`] charges them.
fn value_text(v: &SetValue) -> u64 {
    match v {
        SetValue::String(s) | SetValue::Class(s) => s.len() as u64,
        SetValue::Enum { ty, name } => (ty.len() + name.len()) as u64,
        SetValue::Annotation { ty, elements } => {
            elements.iter().fold(ty.len() as u64, |a, (n, v)| {
                a.saturating_add(n.len() as u64)
                    .saturating_add(value_text(v))
            })
        }
        SetValue::Array(items) => items
            .iter()
            .fold(0u64, |a, v| a.saturating_add(value_text(v))),
        _ => 0,
    }
}

/// Visits every string a value holds.
fn value_strings<'v>(v: &'v SetValue, out: &mut BTreeSet<&'v str>) {
    match v {
        SetValue::String(s) | SetValue::Class(s) => {
            out.insert(s);
        }
        SetValue::Enum { ty, name } => {
            out.insert(ty);
            out.insert(name);
        }
        SetValue::Annotation { ty, elements } => {
            out.insert(ty);
            for (name, v) in elements {
                out.insert(name);
                value_strings(v, out);
            }
        }
        SetValue::Array(items) => {
            for v in items {
                value_strings(v, out);
            }
        }
        _ => {}
    }
}

/// The output being written, with the string indices.
struct Writer<'r> {
    strings: Vec<&'r str>,
    values: Vec<u8>,
    pool: Vec<u32>,
    params: Vec<u8>,
}

impl Writer<'_> {
    fn index(&self, s: &str) -> u32 {
        // Every string was collected first, so the search finds it.
        match self.strings.binary_search(&s) {
            Ok(i) => i as u32,
            Err(_) => NONE,
        }
    }

    fn opt(&self, s: Option<&String>) -> u32 {
        s.map_or(NONE, |s| self.index(s))
    }

    fn list(&mut self, items: &[String], what: &'static str) -> Result<(u32, u32)> {
        let start = len32(self.pool.len(), what)?;
        for s in items {
            let i = self.index(s);
            self.pool.push(i);
        }
        Ok((start, len32(items.len(), what)?))
    }

    fn value(&mut self, v: Option<&SetValue>) -> Result<u32> {
        let Some(v) = v else {
            return Ok(NONE);
        };
        let at = len32(self.values.len(), "value bytes")?;
        self.encode(v)?;
        len32(self.values.len(), "value bytes")?;
        Ok(at)
    }

    fn encode(&mut self, v: &SetValue) -> Result<()> {
        let out = &mut self.values;
        match v {
            SetValue::Byte(x) => {
                out.push(TAG_BYTE);
                out.extend_from_slice(&x.to_le_bytes());
            }
            SetValue::Char(x) => {
                out.push(TAG_CHAR);
                out.extend_from_slice(&x.to_le_bytes());
            }
            SetValue::Double(x) => {
                out.push(TAG_DOUBLE);
                out.extend_from_slice(&x.to_bits().to_le_bytes());
            }
            SetValue::Float(x) => {
                out.push(TAG_FLOAT);
                out.extend_from_slice(&x.to_bits().to_le_bytes());
            }
            SetValue::Int(x) => {
                out.push(TAG_INT);
                out.extend_from_slice(&x.to_le_bytes());
            }
            SetValue::Long(x) => {
                out.push(TAG_LONG);
                out.extend_from_slice(&x.to_le_bytes());
            }
            SetValue::Short(x) => {
                out.push(TAG_SHORT);
                out.extend_from_slice(&x.to_le_bytes());
            }
            SetValue::Boolean(x) => {
                out.push(TAG_BOOLEAN);
                out.push(u8::from(*x));
            }
            SetValue::String(s) => {
                let i = self.index(s);
                self.values.push(TAG_STRING);
                self.values.extend_from_slice(&i.to_le_bytes());
            }
            SetValue::Class(s) => {
                let i = self.index(s);
                self.values.push(TAG_CLASS);
                self.values.extend_from_slice(&i.to_le_bytes());
            }
            SetValue::Enum { ty, name } => {
                let (t, n) = (self.index(ty), self.index(name));
                self.values.push(TAG_ENUM);
                self.values.extend_from_slice(&t.to_le_bytes());
                self.values.extend_from_slice(&n.to_le_bytes());
            }
            SetValue::Annotation { ty, elements } => {
                let t = self.index(ty);
                let n = len32(elements.len(), "annotation elements")?;
                self.values.push(TAG_ANNOTATION);
                self.values.extend_from_slice(&t.to_le_bytes());
                self.values.extend_from_slice(&n.to_le_bytes());
                for (name, v) in elements {
                    let i = self.index(name);
                    self.values.extend_from_slice(&i.to_le_bytes());
                    self.encode(v)?;
                }
            }
            SetValue::Array(items) => {
                let n = len32(items.len(), "array values")?;
                self.values.push(TAG_ARRAY);
                self.values.extend_from_slice(&n.to_le_bytes());
                for v in items {
                    self.encode(v)?;
                }
            }
        }
        Ok(())
    }
}

/// `n` as a `u32` below the reserved [`NONE`].
fn len32(n: usize, what: &'static str) -> Result<u32> {
    u32::try_from(n)
        .ok()
        .filter(|&n| n < NONE)
        .ok_or_else(|| record_error("(the set)", what))
}

impl ClassSetBuilder {
    /// An empty builder.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Sets the label the set carries, such as the name of the platform it
    /// was built from.
    pub fn set_label(&mut self, label: impl Into<String>) {
        self.label = Some(label.into());
    }

    /// Whether a class with descriptor `descriptor` was added.
    #[must_use]
    pub fn contains(&self, descriptor: &str) -> bool {
        self.classes.contains_key(descriptor)
    }

    /// Number of classes added.
    #[must_use]
    pub fn len(&self) -> usize {
        self.classes.len()
    }

    /// Whether no class was added.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.classes.is_empty()
    }

    /// Adds a class. The first record of a descriptor wins: adding another
    /// returns `Ok(false)` and changes nothing.
    ///
    /// Fails with [`Error::ClassRecord`] when the record is not well formed:
    /// a class, superclass, interface, member class, outer class, exception,
    /// enum or annotation type that is not a class descriptor; a field or
    /// method descriptor that is malformed; two fields or two methods with
    /// the same name and descriptor; access flags past 16 bits; values
    /// nested more than [`MAX_VALUE_DEPTH`] deep.
    pub fn add(&mut self, class: ClassRecord) -> Result<bool> {
        let d = class.descriptor.as_str();
        let err = |what| Err(record_error(d, what));
        if !is_class_descriptor(d) {
            return err("not a class descriptor");
        }
        if self.classes.contains_key(d) {
            return Ok(false);
        }
        let classes = class
            .superclass
            .iter()
            .chain(&class.interfaces)
            .chain(&class.member_classes)
            .chain(class.inner.iter().flat_map(|i| i.outer.iter()))
            .chain(class.methods.iter().flat_map(|m| m.exceptions.iter()));
        for c in classes {
            if !is_class_descriptor(c) {
                return err("a type it names is not a class descriptor");
            }
        }
        let flags = std::iter::once(class.access)
            .chain(class.inner.iter().map(|i| i.access))
            .chain(class.fields.iter().map(|f| f.access))
            .chain(class.methods.iter().map(|m| m.access))
            .chain(
                class
                    .methods
                    .iter()
                    .flat_map(|m| m.parameters.iter().flatten().map(|p| p.access)),
            );
        for a in flags {
            if a > 0xFFFF {
                return err("access flags exceed 16 bits");
            }
        }
        let mut seen = HashSet::new();
        for f in &class.fields {
            if !is_field_descriptor(&f.descriptor) {
                return err("malformed field descriptor");
            }
            if !seen.insert((f.name.as_str(), f.descriptor.as_str())) {
                return err("two fields with one name and descriptor");
            }
            if let Some(v) = &f.constant {
                check_value(d, v, 0)?;
            }
        }
        seen.clear();
        for m in &class.methods {
            if !is_method_descriptor(&m.descriptor) {
                return err("malformed method descriptor");
            }
            if !seen.insert((m.name.as_str(), m.descriptor.as_str())) {
                return err("two methods with one name and descriptor");
            }
            if let Some(v) = &m.annotation_default {
                check_value(d, v, 0)?;
            }
        }
        self.classes.insert(class.descriptor.clone(), class);
        Ok(true)
    }

    /// Writes the set. Fails with [`Error::ClassRecord`] when a table would
    /// outgrow the format's 32-bit indices, or when a value decodes to more
    /// text than the set has bytes (one that names a long string very many
    /// times), which [`ClassSet::from_bytes`] would refuse.
    pub fn build(&self) -> Result<Vec<u8>> {
        // Every string, sorted and unique: its position is its index.
        let mut strings: BTreeSet<&str> = BTreeSet::new();
        strings.extend(self.label.as_deref());
        for c in self.classes.values() {
            strings.insert(&c.descriptor);
            strings.extend(c.superclass.as_deref());
            strings.extend(c.interfaces.iter().map(String::as_str));
            strings.extend(c.signature.as_deref());
            if let Some(inner) = &c.inner {
                strings.extend(inner.outer.as_deref());
                strings.extend(inner.name.as_deref());
            }
            strings.extend(c.member_classes.iter().map(String::as_str));
            for f in &c.fields {
                strings.insert(&f.name);
                strings.insert(&f.descriptor);
                strings.extend(f.signature.as_deref());
                if let Some(v) = &f.constant {
                    value_strings(v, &mut strings);
                }
            }
            for m in &c.methods {
                strings.insert(&m.name);
                strings.insert(&m.descriptor);
                strings.extend(m.signature.as_deref());
                strings.extend(m.exceptions.iter().map(String::as_str));
                for p in m.parameters.iter().flatten() {
                    strings.extend(p.name.as_deref());
                }
                if let Some(v) = &m.annotation_default {
                    value_strings(v, &mut strings);
                }
            }
        }
        let mut w = Writer {
            strings: strings.into_iter().collect(),
            values: Vec::new(),
            pool: Vec::new(),
            params: Vec::new(),
        };
        // The value with the most text, which the set's size must cover.
        let mut most_text: Option<(u64, &str)> = None;
        let mut classes = Vec::with_capacity(self.classes.len() * CLASS_LEN);
        let mut fields = Vec::new();
        let mut methods = Vec::new();
        let (mut n_fields, mut n_methods) = (0usize, 0usize);
        let put = |out: &mut Vec<u8>, words: &[u32]| {
            for x in words {
                out.extend_from_slice(&x.to_le_bytes());
            }
        };
        for c in self.classes.values() {
            let values = c.fields.iter().filter_map(|f| f.constant.as_ref());
            let values = values.chain(
                c.methods
                    .iter()
                    .filter_map(|m| m.annotation_default.as_ref()),
            );
            for v in values {
                let text = value_text(v);
                if most_text.is_none_or(|(t, _)| text > t) {
                    most_text = Some((text, &c.descriptor));
                }
            }
            for f in &c.fields {
                let constant = w.value(f.constant.as_ref())?;
                put(
                    &mut fields,
                    &[
                        w.index(&f.name),
                        w.index(&f.descriptor),
                        f.access,
                        w.opt(f.signature.as_ref()),
                        constant,
                    ],
                );
            }
            n_fields += c.fields.len();
            let mut sorted: Vec<&MethodRecord> = c.methods.iter().collect();
            sorted.sort_by(|a, b| (&a.name, &a.descriptor).cmp(&(&b.name, &b.descriptor)));
            for m in sorted {
                let (ex_start, ex_len) = w.list(&m.exceptions, "pool entries")?;
                let (p_start, p_len) = match &m.parameters {
                    None => (NONE, 0),
                    Some(params) => {
                        let start = len32(w.params.len() / PARAM_LEN, "parameters")?;
                        for p in params {
                            let name = w.opt(p.name.as_ref());
                            put(&mut w.params, &[name, p.access]);
                        }
                        (start, len32(params.len(), "parameters")?)
                    }
                };
                let default = w.value(m.annotation_default.as_ref())?;
                put(
                    &mut methods,
                    &[
                        w.index(&m.name),
                        w.index(&m.descriptor),
                        m.access,
                        w.opt(m.signature.as_ref()),
                        ex_start,
                        ex_len,
                        p_start,
                        p_len,
                        default,
                    ],
                );
            }
            n_methods += c.methods.len();
            let (if_start, if_len) = w.list(&c.interfaces, "pool entries")?;
            let (mc_start, mc_len) = w.list(&c.member_classes, "pool entries")?;
            let (inner_access, inner_outer, inner_name) = match &c.inner {
                Some(i) => (i.access, w.opt(i.outer.as_ref()), w.opt(i.name.as_ref())),
                None => (NONE, NONE, NONE),
            };
            put(
                &mut classes,
                &[
                    w.index(&c.descriptor),
                    c.access,
                    w.opt(c.superclass.as_ref()),
                    w.opt(c.signature.as_ref()),
                    inner_access,
                    inner_outer,
                    inner_name,
                    if_start,
                    if_len,
                    mc_start,
                    mc_len,
                    len32(n_fields, "fields")?,
                    len32(n_methods, "methods")?,
                ],
            );
        }
        let mut ends = Vec::with_capacity(w.strings.len() + 1);
        let mut data = Vec::new();
        ends.push(0u32);
        for s in &w.strings {
            data.extend_from_slice(s.as_bytes());
            ends.push(len32(data.len(), "string bytes")?);
        }
        let header = [
            w.opt(self.label.as_ref()),
            len32(w.strings.len(), "strings")?,
            len32(data.len(), "string bytes")?,
            len32(self.classes.len(), "classes")?,
            len32(n_fields, "fields")?,
            len32(n_methods, "methods")?,
            len32(w.pool.len(), "pool entries")?,
            len32(w.params.len() / PARAM_LEN, "parameters")?,
            len32(w.values.len(), "value bytes")?,
            0,
        ];
        let mut out = Vec::with_capacity(
            HEADER_LEN
                + 4 * ends.len()
                + data.len()
                + classes.len()
                + fields.len()
                + methods.len()
                + 4 * w.pool.len()
                + w.params.len()
                + w.values.len(),
        );
        out.extend_from_slice(&MAGIC);
        out.extend_from_slice(&ClassSet::VERSION.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        put(&mut out, &header);
        debug_assert_eq!(out.len(), HEADER_LEN);
        put(&mut out, &ends);
        out.extend_from_slice(&data);
        out.extend_from_slice(&classes);
        out.extend_from_slice(&fields);
        out.extend_from_slice(&methods);
        put(&mut out, &w.pool);
        out.extend_from_slice(&w.params);
        out.extend_from_slice(&w.values);
        debug_assert_eq!(fields.len(), n_fields * FIELD_LEN);
        debug_assert_eq!(methods.len(), n_methods * METHOD_LEN);
        if let Some((text, class)) = most_text {
            if text > out.len() as u64 {
                return Err(record_error(
                    class,
                    "a value decodes to more text than the set has bytes",
                ));
            }
        }
        Ok(out)
    }
}
