//! A small DEX file builder for the unit tests: strings, types, prototypes,
//! fields, methods, method handles and call sites are interned in the
//! order they are first asked for, and classes are laid out with their
//! class data, code, debug info, annotations and static values. Tables are
//! not sorted, which [`dexrs_format::Dex::open`] does not require.

// The records mirror the DEX items, whose fields are named after the item (`class`,
// `field`, `method`).
#![allow(clippy::struct_field_names)]

use std::collections::HashMap;

use dexrs_format::bytes::{encode_sleb128, encode_uleb128};
use dexrs_format::header::adler32;
use dexrs_format::mutf8;

/// An encoded value.
#[derive(Clone, Debug)]
pub(crate) enum Value {
    Byte(i8),
    Short(i16),
    Char(u16),
    Int(i32),
    Long(i64),
    Float(f32),
    Double(f64),
    MethodType(u32),
    MethodHandle(u32),
    String(u32),
    Type(u32),
    Field(u32),
    Method(u32),
    Enum(u32),
    Array(Vec<Value>),
    Annotation(u32, Vec<(u32, Value)>),
    Null,
    Boolean(bool),
}

/// An annotation: visibility (0 build, 1 runtime, 2 system), type and
/// elements.
#[derive(Clone, Debug)]
pub(crate) struct Ann {
    pub visibility: u8,
    pub type_: u32,
    pub elements: Vec<(u32, Value)>,
}

/// A catch handler: typed catches, then an optional catch-all address.
#[derive(Clone, Debug, Default)]
pub(crate) struct Handler {
    pub catches: Vec<(u32, u32)>,
    pub catch_all: Option<u32>,
}

/// A debug info item: the first line, the parameter names and the raw
/// state-machine program (without the final `DBG_END_SEQUENCE`).
#[derive(Clone, Debug, Default)]
pub(crate) struct Debug {
    pub line_start: u32,
    pub names: Vec<Option<u32>>,
    pub program: Vec<u8>,
}

/// A code item.
#[derive(Clone, Debug, Default)]
pub(crate) struct Code {
    pub registers: u16,
    pub ins: u16,
    pub outs: u16,
    pub insns: Vec<u16>,
    /// `(start, insn_count, handler index)`.
    pub tries: Vec<(u32, u16, usize)>,
    pub handlers: Vec<Handler>,
    pub debug: Option<Debug>,
}

/// A field of a class.
#[derive(Clone, Debug, Default)]
pub(crate) struct Field {
    pub field: u32,
    pub access: u32,
    pub annotations: Vec<Ann>,
}

/// A method of a class.
#[derive(Clone, Debug, Default)]
pub(crate) struct Method {
    pub method: u32,
    pub access: u32,
    pub code: Option<Code>,
    pub annotations: Vec<Ann>,
    /// Annotation sets per parameter.
    pub params: Option<Vec<Vec<Ann>>>,
}

/// A class definition.
#[derive(Clone, Debug, Default)]
pub(crate) struct Class {
    pub class: u32,
    pub access: u32,
    pub superclass: Option<u32>,
    pub interfaces: Vec<u32>,
    pub source: Option<u32>,
    pub annotations: Vec<Ann>,
    pub static_fields: Vec<Field>,
    pub instance_fields: Vec<Field>,
    pub direct_methods: Vec<Method>,
    pub virtual_methods: Vec<Method>,
    pub static_values: Option<Vec<Value>>,
    /// Hidden-API flags, one per member in class-data order.
    pub hiddenapi: Option<Vec<u32>>,
}

/// Where a class's items were laid out.
struct Laid {
    interfaces: u32,
    annotations: u32,
    class_data: u32,
    static_values: u32,
}

/// The builder.
pub(crate) struct Builder {
    version: [u8; 3],
    strings: Vec<Vec<u8>>,
    string_map: HashMap<Vec<u8>, u32>,
    types: Vec<u32>,
    type_map: HashMap<u32, u32>,
    protos: Vec<(u32, u32, Vec<u32>)>,
    proto_map: HashMap<(u32, Vec<u32>), u32>,
    fields: Vec<(u32, u32, u32)>,
    methods: Vec<(u32, u32, u32)>,
    handles: Vec<(u16, u16)>,
    call_sites: Vec<Vec<Value>>,
    pub classes: Vec<Class>,
}

fn shorty_char(desc: &str) -> char {
    match desc.as_bytes().first() {
        Some(b'L' | b'[') => 'L',
        Some(&c) => char::from(c),
        None => 'V',
    }
}

fn align(out: &mut Vec<u8>, to: usize) {
    while out.len() % to != 0 {
        out.push(0);
    }
}

fn u32_at(out: &mut [u8], at: usize, v: u32) {
    out[at..at + 4].copy_from_slice(&v.to_le_bytes());
}

fn uleb(out: &mut Vec<u8>, v: u32) {
    encode_uleb128(v, out);
}

impl Builder {
    /// A builder for a file of version `035`.
    pub(crate) fn new() -> Self {
        Self::with_version(*b"035")
    }

    /// A builder for a file of the given version.
    pub(crate) fn with_version(version: [u8; 3]) -> Self {
        Self {
            version,
            strings: Vec::new(),
            string_map: HashMap::new(),
            types: Vec::new(),
            type_map: HashMap::new(),
            protos: Vec::new(),
            proto_map: HashMap::new(),
            fields: Vec::new(),
            methods: Vec::new(),
            handles: Vec::new(),
            call_sites: Vec::new(),
            classes: Vec::new(),
        }
    }

    /// A string from its MUTF-8 bytes.
    pub(crate) fn string_bytes(&mut self, bytes: &[u8]) -> u32 {
        if let Some(&i) = self.string_map.get(bytes) {
            return i;
        }
        let i = self.strings.len() as u32;
        self.strings.push(bytes.to_vec());
        self.string_map.insert(bytes.to_vec(), i);
        i
    }

    pub(crate) fn string(&mut self, s: &str) -> u32 {
        self.string_bytes(&mutf8::encode(s))
    }

    pub(crate) fn type_(&mut self, desc: &str) -> u32 {
        let s = self.string(desc);
        if let Some(&i) = self.type_map.get(&s) {
            return i;
        }
        let i = self.types.len() as u32;
        self.types.push(s);
        self.type_map.insert(s, i);
        i
    }

    pub(crate) fn proto(&mut self, ret: &str, params: &[&str]) -> u32 {
        let r = self.type_(ret);
        let p: Vec<u32> = params.iter().map(|t| self.type_(t)).collect();
        if let Some(&i) = self.proto_map.get(&(r, p.clone())) {
            return i;
        }
        let shorty: String = std::iter::once(ret)
            .chain(params.iter().copied())
            .map(shorty_char)
            .collect();
        let s = self.string(&shorty);
        let i = self.protos.len() as u32;
        self.protos.push((s, r, p.clone()));
        self.proto_map.insert((r, p), i);
        i
    }

    pub(crate) fn field(&mut self, class: &str, name: &str, type_: &str) -> u32 {
        let c = self.type_(class);
        let t = self.type_(type_);
        let n = self.string(name);
        let i = self.fields.len() as u32;
        self.fields.push((c, t, n));
        i
    }

    pub(crate) fn method(&mut self, class: &str, name: &str, ret: &str, params: &[&str]) -> u32 {
        let c = self.type_(class);
        let p = self.proto(ret, params);
        let n = self.string(name);
        let i = self.methods.len() as u32;
        self.methods.push((c, p, n));
        i
    }

    pub(crate) fn method_handle(&mut self, kind: u16, member: u16) -> u32 {
        let i = self.handles.len() as u32;
        self.handles.push((kind, member));
        i
    }

    pub(crate) fn call_site(&mut self, values: Vec<Value>) -> u32 {
        let i = self.call_sites.len() as u32;
        self.call_sites.push(values);
        i
    }

    /// Adds a class and returns its index.
    pub(crate) fn class(&mut self, class: Class) -> usize {
        self.classes.push(class);
        self.classes.len() - 1
    }

    fn encode_value(out: &mut Vec<u8>, v: &Value) {
        let fixed = |out: &mut Vec<u8>, ty: u8, bytes: &[u8]| {
            out.push((((bytes.len() - 1) as u8) << 5) | ty);
            out.extend_from_slice(bytes);
        };
        match v {
            Value::Byte(x) => fixed(out, 0x00, &x.to_le_bytes()),
            Value::Short(x) => fixed(out, 0x02, &x.to_le_bytes()),
            Value::Char(x) => fixed(out, 0x03, &x.to_le_bytes()),
            Value::Int(x) => fixed(out, 0x04, &x.to_le_bytes()),
            Value::Long(x) => fixed(out, 0x06, &x.to_le_bytes()),
            Value::Float(x) => fixed(out, 0x10, &x.to_bits().to_le_bytes()),
            Value::Double(x) => fixed(out, 0x11, &x.to_bits().to_le_bytes()),
            Value::MethodType(i) => fixed(out, 0x15, &i.to_le_bytes()),
            Value::MethodHandle(i) => fixed(out, 0x16, &i.to_le_bytes()),
            Value::String(i) => fixed(out, 0x17, &i.to_le_bytes()),
            Value::Type(i) => fixed(out, 0x18, &i.to_le_bytes()),
            Value::Field(i) => fixed(out, 0x19, &i.to_le_bytes()),
            Value::Method(i) => fixed(out, 0x1a, &i.to_le_bytes()),
            Value::Enum(i) => fixed(out, 0x1b, &i.to_le_bytes()),
            Value::Array(values) => {
                out.push(0x1c);
                Self::encode_array(out, values);
            }
            Value::Annotation(t, elements) => {
                out.push(0x1d);
                Self::encode_annotation(out, *t, elements);
            }
            Value::Null => out.push(0x1e),
            Value::Boolean(b) => out.push((u8::from(*b) << 5) | 0x1f),
        }
    }

    fn encode_array(out: &mut Vec<u8>, values: &[Value]) {
        uleb(out, values.len() as u32);
        for v in values {
            Self::encode_value(out, v);
        }
    }

    fn encode_annotation(out: &mut Vec<u8>, t: u32, elements: &[(u32, Value)]) {
        uleb(out, t);
        uleb(out, elements.len() as u32);
        for (name, v) in elements {
            uleb(out, *name);
            Self::encode_value(out, v);
        }
    }

    /// Writes an annotation set (and its items) and returns its offset, or
    /// 0 for an empty list.
    fn write_set(data: &mut Vec<u8>, base: usize, anns: &[Ann]) -> u32 {
        if anns.is_empty() {
            return 0;
        }
        let mut items = Vec::new();
        for a in anns {
            items.push((base + data.len()) as u32);
            data.push(a.visibility);
            Self::encode_annotation(data, a.type_, &a.elements);
        }
        align(data, 4);
        let at = (base + data.len()) as u32;
        data.extend((items.len() as u32).to_le_bytes());
        for i in items {
            data.extend(i.to_le_bytes());
        }
        at
    }

    fn write_code(data: &mut Vec<u8>, base: usize, code: &Code) -> u32 {
        let debug_off = match &code.debug {
            Some(d) => {
                let at = (base + data.len()) as u32;
                uleb(data, d.line_start);
                uleb(data, d.names.len() as u32);
                for n in &d.names {
                    uleb(data, n.map_or(0, |n| n + 1));
                }
                data.extend_from_slice(&d.program);
                data.push(0);
                at
            }
            None => 0,
        };
        align(data, 4);
        let at = (base + data.len()) as u32;
        data.extend(code.registers.to_le_bytes());
        data.extend(code.ins.to_le_bytes());
        data.extend(code.outs.to_le_bytes());
        data.extend((code.tries.len() as u16).to_le_bytes());
        data.extend(debug_off.to_le_bytes());
        data.extend((code.insns.len() as u32).to_le_bytes());
        for u in &code.insns {
            data.extend(u.to_le_bytes());
        }
        if !code.tries.is_empty() {
            if code.insns.len() % 2 == 1 {
                data.extend([0, 0]);
            }
            // Handlers first into a buffer to know their offsets.
            let mut list = Vec::new();
            uleb(&mut list, code.handlers.len() as u32);
            let mut offsets = Vec::new();
            for h in &code.handlers {
                offsets.push(list.len() as u16);
                let size = h.catches.len() as i32;
                encode_sleb128(if h.catch_all.is_some() { -size } else { size }, &mut list);
                for &(t, addr) in &h.catches {
                    uleb(&mut list, t);
                    uleb(&mut list, addr);
                }
                if let Some(addr) = h.catch_all {
                    uleb(&mut list, addr);
                }
            }
            for &(start, count, handler) in &code.tries {
                data.extend(start.to_le_bytes());
                data.extend(count.to_le_bytes());
                data.extend(offsets[handler].to_le_bytes());
            }
            data.extend(list);
        }
        at
    }

    fn class_data(out: &mut Vec<u8>, class: &Class, code_offs: &[u32]) {
        uleb(out, class.static_fields.len() as u32);
        uleb(out, class.instance_fields.len() as u32);
        uleb(out, class.direct_methods.len() as u32);
        uleb(out, class.virtual_methods.len() as u32);
        for list in [&class.static_fields, &class.instance_fields] {
            let mut prev = 0;
            for f in list {
                uleb(out, f.field - prev);
                uleb(out, f.access);
                prev = f.field;
            }
        }
        let mut k = 0;
        for list in [&class.direct_methods, &class.virtual_methods] {
            let mut prev = 0;
            for m in list {
                uleb(out, m.method - prev);
                uleb(out, m.access);
                uleb(out, code_offs[k]);
                k += 1;
                prev = m.method;
            }
        }
    }

    /// Lays the file out.
    pub(crate) fn build(&self) -> Vec<u8> {
        let header = 0x70usize;
        let string_ids = header;
        let type_ids = string_ids + 4 * self.strings.len();
        let proto_ids = type_ids + 4 * self.types.len();
        let field_ids = proto_ids + 12 * self.protos.len();
        let method_ids = field_ids + 8 * self.fields.len();
        let class_defs = method_ids + 8 * self.methods.len();
        let call_site_ids = class_defs + 32 * self.classes.len();
        let handles = call_site_ids + 4 * self.call_sites.len();
        let data_start = handles + 8 * self.handles.len();
        let base = data_start;
        let mut data = Vec::new();
        // Strings.
        let mut string_offs = Vec::new();
        for s in &self.strings {
            string_offs.push((base + data.len()) as u32);
            let units = mutf8::utf16_len(s).unwrap_or(s.len());
            uleb(&mut data, units as u32);
            data.extend_from_slice(s);
            data.push(0);
        }
        // Type lists of the prototypes.
        let mut proto_params = Vec::new();
        for (_, _, params) in &self.protos {
            if params.is_empty() {
                proto_params.push(0);
                continue;
            }
            align(&mut data, 4);
            proto_params.push((base + data.len()) as u32);
            data.extend((params.len() as u32).to_le_bytes());
            for &p in params {
                data.extend((p as u16).to_le_bytes());
            }
        }
        // Call sites.
        let mut call_site_offs = Vec::new();
        for values in &self.call_sites {
            call_site_offs.push((base + data.len()) as u32);
            Self::encode_array(&mut data, values);
        }
        // Classes.
        let mut laid = Vec::new();
        for class in &self.classes {
            let interfaces = if class.interfaces.is_empty() {
                0
            } else {
                align(&mut data, 4);
                let at = (base + data.len()) as u32;
                data.extend((class.interfaces.len() as u32).to_le_bytes());
                for &t in &class.interfaces {
                    data.extend((t as u16).to_le_bytes());
                }
                at
            };
            // Annotations.
            let class_set = Self::write_set(&mut data, base, &class.annotations);
            let mut field_sets = Vec::new();
            for f in class.static_fields.iter().chain(&class.instance_fields) {
                let set = Self::write_set(&mut data, base, &f.annotations);
                if set != 0 {
                    field_sets.push((f.field, set));
                }
            }
            let mut method_sets = Vec::new();
            let mut param_lists = Vec::new();
            for m in class.direct_methods.iter().chain(&class.virtual_methods) {
                let set = Self::write_set(&mut data, base, &m.annotations);
                if set != 0 {
                    method_sets.push((m.method, set));
                }
                if let Some(params) = &m.params {
                    let sets: Vec<u32> = params
                        .iter()
                        .map(|p| Self::write_set(&mut data, base, p))
                        .collect();
                    align(&mut data, 4);
                    let at = (base + data.len()) as u32;
                    data.extend((sets.len() as u32).to_le_bytes());
                    for s in sets {
                        data.extend(s.to_le_bytes());
                    }
                    param_lists.push((m.method, at));
                }
            }
            field_sets.sort_unstable();
            method_sets.sort_unstable();
            param_lists.sort_unstable();
            let annotations = if class_set == 0
                && field_sets.is_empty()
                && method_sets.is_empty()
                && param_lists.is_empty()
            {
                0
            } else {
                align(&mut data, 4);
                let at = (base + data.len()) as u32;
                data.extend(class_set.to_le_bytes());
                data.extend((field_sets.len() as u32).to_le_bytes());
                data.extend((method_sets.len() as u32).to_le_bytes());
                data.extend((param_lists.len() as u32).to_le_bytes());
                for list in [&field_sets, &method_sets, &param_lists] {
                    for &(i, off) in list {
                        data.extend(i.to_le_bytes());
                        data.extend(off.to_le_bytes());
                    }
                }
                at
            };
            // Code.
            let mut code_offs = Vec::new();
            for m in class.direct_methods.iter().chain(&class.virtual_methods) {
                code_offs.push(match &m.code {
                    Some(c) => Self::write_code(&mut data, base, c),
                    None => 0,
                });
            }
            let has_members = !(class.static_fields.is_empty()
                && class.instance_fields.is_empty()
                && class.direct_methods.is_empty()
                && class.virtual_methods.is_empty());
            let class_data = if has_members {
                let at = (base + data.len()) as u32;
                Self::class_data(&mut data, class, &code_offs);
                at
            } else {
                0
            };
            let static_values = match &class.static_values {
                Some(values) => {
                    let at = (base + data.len()) as u32;
                    Self::encode_array(&mut data, values);
                    at
                }
                None => 0,
            };
            laid.push(Laid {
                interfaces,
                annotations,
                class_data,
                static_values,
            });
        }
        // Hidden-API section.
        let hiddenapi = if self.classes.iter().any(|c| c.hiddenapi.is_some()) {
            align(&mut data, 4);
            let at = base + data.len();
            let header_len = 4 + 4 * self.classes.len();
            let mut flags = Vec::new();
            let mut offsets = Vec::new();
            for c in &self.classes {
                match &c.hiddenapi {
                    Some(values) => {
                        offsets.push((header_len + flags.len()) as u32);
                        for &v in values {
                            uleb(&mut flags, v);
                        }
                    }
                    None => offsets.push(0),
                }
            }
            data.extend(((header_len + flags.len()) as u32).to_le_bytes());
            for o in offsets {
                data.extend(o.to_le_bytes());
            }
            data.extend(flags);
            Some((at as u32, 1u32))
        } else {
            None
        };
        // Map list.
        align(&mut data, 4);
        let map_off = (base + data.len()) as u32;
        let mut map: Vec<(u16, u32, u32)> = vec![(0x0000, 1, 0)];
        let tables = [
            (0x0001, self.strings.len(), string_ids),
            (0x0002, self.types.len(), type_ids),
            (0x0003, self.protos.len(), proto_ids),
            (0x0004, self.fields.len(), field_ids),
            (0x0005, self.methods.len(), method_ids),
            (0x0006, self.classes.len(), class_defs),
            (0x0007, self.call_sites.len(), call_site_ids),
            (0x0008, self.handles.len(), handles),
        ];
        for (kind, count, at) in tables {
            if count > 0 {
                map.push((kind, count as u32, at as u32));
            }
        }
        if let Some((at, count)) = hiddenapi {
            map.push((0xF000, count, at));
        }
        map.push((0x1000, 1, map_off));
        data.extend((map.len() as u32).to_le_bytes());
        for (kind, count, at) in &map {
            data.extend(kind.to_le_bytes());
            data.extend([0, 0]);
            data.extend(count.to_le_bytes());
            data.extend(at.to_le_bytes());
        }
        // Header and tables.
        let mut out = vec![0u8; data_start];
        out[..4].copy_from_slice(b"dex\n");
        out[4..7].copy_from_slice(&self.version);
        let file_size = (data_start + data.len()) as u32;
        u32_at(&mut out, 32, file_size);
        u32_at(&mut out, 36, 0x70);
        u32_at(&mut out, 40, 0x1234_5678);
        u32_at(&mut out, 52, map_off);
        let counts = [
            (self.strings.len(), string_ids),
            (self.types.len(), type_ids),
            (self.protos.len(), proto_ids),
            (self.fields.len(), field_ids),
            (self.methods.len(), method_ids),
            (self.classes.len(), class_defs),
        ];
        for (i, (count, at)) in counts.into_iter().enumerate() {
            u32_at(&mut out, 56 + 8 * i, count as u32);
            u32_at(&mut out, 60 + 8 * i, if count > 0 { at as u32 } else { 0 });
        }
        u32_at(&mut out, 104, data.len() as u32);
        u32_at(&mut out, 108, data_start as u32);
        for (i, &off) in string_offs.iter().enumerate() {
            u32_at(&mut out, string_ids + 4 * i, off);
        }
        for (i, &s) in self.types.iter().enumerate() {
            u32_at(&mut out, type_ids + 4 * i, s);
        }
        for (i, (shorty, ret, _)) in self.protos.iter().enumerate() {
            u32_at(&mut out, proto_ids + 12 * i, *shorty);
            u32_at(&mut out, proto_ids + 12 * i + 4, *ret);
            u32_at(&mut out, proto_ids + 12 * i + 8, proto_params[i]);
        }
        for (i, &(c, t, n)) in self.fields.iter().enumerate() {
            let at = field_ids + 8 * i;
            out[at..at + 2].copy_from_slice(&(c as u16).to_le_bytes());
            out[at + 2..at + 4].copy_from_slice(&(t as u16).to_le_bytes());
            u32_at(&mut out, at + 4, n);
        }
        for (i, &(c, p, n)) in self.methods.iter().enumerate() {
            let at = method_ids + 8 * i;
            out[at..at + 2].copy_from_slice(&(c as u16).to_le_bytes());
            out[at + 2..at + 4].copy_from_slice(&(p as u16).to_le_bytes());
            u32_at(&mut out, at + 4, n);
        }
        for (i, (class, l)) in self.classes.iter().zip(&laid).enumerate() {
            let at = class_defs + 32 * i;
            u32_at(&mut out, at, class.class);
            u32_at(&mut out, at + 4, class.access);
            u32_at(&mut out, at + 8, class.superclass.unwrap_or(u32::MAX));
            u32_at(&mut out, at + 12, l.interfaces);
            u32_at(&mut out, at + 16, class.source.unwrap_or(u32::MAX));
            u32_at(&mut out, at + 20, l.annotations);
            u32_at(&mut out, at + 24, l.class_data);
            u32_at(&mut out, at + 28, l.static_values);
        }
        for (i, &off) in call_site_offs.iter().enumerate() {
            u32_at(&mut out, call_site_ids + 4 * i, off);
        }
        for (i, &(kind, member)) in self.handles.iter().enumerate() {
            let at = handles + 8 * i;
            out[at..at + 2].copy_from_slice(&kind.to_le_bytes());
            out[at + 4..at + 6].copy_from_slice(&member.to_le_bytes());
        }
        out.extend(data);
        let checksum = adler32(&out[12..]);
        u32_at(&mut out, 8, checksum);
        out
    }
}

/// Shorthand for an instance method with code.
pub(crate) fn code(registers: u16, ins: u16, insns: &[u16]) -> Code {
    Code {
        registers,
        ins,
        outs: 0,
        insns: insns.to_vec(),
        ..Code::default()
    }
}
