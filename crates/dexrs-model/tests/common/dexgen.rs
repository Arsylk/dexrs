//! A raw DEX writer for the tests that need shapes no compiler writes:
//! string data, type lists, class data, code items, call sites and
//! annotations that overlap one another or are shared at scale.
//!
//! Data items are appended right after the header, so each one's offset is
//! known as soon as it is written and can be used, or aliased, by what
//! follows. The id tables, the class definitions and the map list come
//! after the data, then the call site ids and method handles (which make
//! the file version 038). Tables are not sorted and the checksum is
//! computed but nothing else ART checks is made to hold: `Dex::open` reads
//! such a file, `Dex::verify` mostly does not.

#![allow(
    clippy::cast_possible_truncation,
    reason = "test input stays far below every limit"
)]

use std::collections::HashMap;

use dexrs_format::bytes::encode_uleb128;
use dexrs_format::header::adler32;

/// The size of a version 035 header.
const HEADER: usize = 0x70;

/// The opcode of `const-string`.
pub const CONST_STRING: u16 = 0x1a;
/// The code unit of `return-void`.
pub const RETURN_VOID: u16 = 0x0e;
/// The opcode of `invoke-custom`.
pub const INVOKE_CUSTOM: u16 = 0xfc;

/// `VALUE_INT`.
pub const VALUE_INT: u8 = 0x04;
/// `VALUE_LONG`.
pub const VALUE_LONG: u8 = 0x06;
/// `VALUE_METHOD_TYPE`.
pub const VALUE_METHOD_TYPE: u8 = 0x15;
/// `VALUE_METHOD_HANDLE`.
pub const VALUE_METHOD_HANDLE: u8 = 0x16;
/// `VALUE_STRING`.
pub const VALUE_STRING: u8 = 0x17;
/// `VALUE_ARRAY`.
pub const VALUE_ARRAY: u8 = 0x1c;
/// `VALUE_NULL`.
pub const VALUE_NULL: u8 = 0x1e;
/// `METHOD_HANDLE_TYPE_INVOKE_STATIC`.
pub const INVOKE_STATIC_HANDLE: u16 = 0x04;
/// The visibility of a system annotation.
pub const VISIBILITY_SYSTEM: u8 = 0x02;

/// An `encoded_value` of an index kind (string, type, method, method type,
/// method handle ...): the header and the index in as few bytes as it takes,
/// zero-extended (so not for an `int` past 127).
pub fn value_index(kind: u8, index: u32) -> Vec<u8> {
    let bytes = index.to_le_bytes();
    let n = 4 - bytes.iter().rev().take_while(|&&b| b == 0).count().min(3);
    let mut out = vec![((n as u8 - 1) << 5) | kind];
    out.extend_from_slice(&bytes[..n]);
    out
}

/// The body of an `encoded_array`: its size and its values.
pub fn encoded_array(values: &[Vec<u8>]) -> Vec<u8> {
    let mut out = Vec::new();
    encode_uleb128(values.len() as u32, &mut out);
    for v in values {
        out.extend_from_slice(v);
    }
    out
}

/// An `encoded_value` holding an array of `values`.
pub fn value_array(values: &[Vec<u8>]) -> Vec<u8> {
    let mut out = vec![VALUE_ARRAY];
    out.extend(encoded_array(values));
    out
}

/// A class definition as the file holds it: indices and offsets, raw.
#[derive(Clone, Copy, Debug, Default)]
pub struct ClassDefRaw {
    pub class: u32,
    pub access: u32,
    pub superclass: Option<u32>,
    pub interfaces_off: u32,
    pub class_data_off: u32,
    pub annotations_off: u32,
    pub static_values_off: u32,
}

/// The writer; see the module documentation.
#[derive(Debug)]
pub struct DexWriter {
    out: Vec<u8>,
    string_offs: Vec<u32>,
    strings: HashMap<Vec<u8>, u32>,
    types: Vec<u32>,
    type_map: HashMap<String, u32>,
    protos: Vec<(u32, u32, u32)>,
    proto_map: HashMap<(String, Vec<String>), u32>,
    fields: Vec<(u16, u16, u32)>,
    methods: Vec<(u16, u16, u32)>,
    class_defs: Vec<ClassDefRaw>,
    call_site_offs: Vec<u32>,
    method_handles: Vec<(u16, u16)>,
}

impl Default for DexWriter {
    fn default() -> Self {
        Self::new()
    }
}

impl DexWriter {
    /// An empty file: the header's room and nothing else.
    pub fn new() -> Self {
        Self {
            out: vec![0; HEADER],
            string_offs: Vec::new(),
            strings: HashMap::new(),
            types: Vec::new(),
            type_map: HashMap::new(),
            protos: Vec::new(),
            proto_map: HashMap::new(),
            fields: Vec::new(),
            methods: Vec::new(),
            class_defs: Vec::new(),
            call_site_offs: Vec::new(),
            method_handles: Vec::new(),
        }
    }

    /// The offset the next data item gets.
    pub fn here(&self) -> u32 {
        self.out.len() as u32
    }

    fn align4(&mut self) {
        while self.out.len() % 4 != 0 {
            self.out.push(0);
        }
    }

    /// Appends raw bytes and returns their offset.
    pub fn raw(&mut self, bytes: &[u8]) -> u32 {
        let at = self.here();
        self.out.extend_from_slice(bytes);
        at
    }

    /// Appends a `string_data_item` of the MUTF-8 bytes `mutf8` (which
    /// should not hold a zero byte) and returns its offset.
    pub fn string_data(&mut self, mutf8: &[u8]) -> u32 {
        let at = self.here();
        let mut len = Vec::new();
        encode_uleb128(mutf8.len() as u32, &mut len);
        self.out.extend_from_slice(&len);
        self.out.extend_from_slice(mutf8);
        self.out.push(0);
        at
    }

    /// A `string_ids` entry for the string data at `off`, which may alias
    /// any other; returns its index.
    pub fn string_at(&mut self, off: u32) -> u32 {
        self.string_offs.push(off);
        self.string_offs.len() as u32 - 1
    }

    /// The string `s`, written once.
    pub fn string(&mut self, s: &str) -> u32 {
        if let Some(&i) = self.strings.get(s.as_bytes()) {
            return i;
        }
        let off = self.string_data(s.as_bytes());
        let i = self.string_at(off);
        self.strings.insert(s.as_bytes().to_vec(), i);
        i
    }

    /// The type `desc`, written once.
    pub fn type_(&mut self, desc: &str) -> u32 {
        if let Some(&i) = self.type_map.get(desc) {
            return i;
        }
        let s = self.string(desc);
        self.types.push(s);
        let i = self.types.len() as u32 - 1;
        self.type_map.insert(desc.to_owned(), i);
        i
    }

    /// Appends a `type_list` of type indices and returns its offset.
    pub fn type_list(&mut self, types: &[u32]) -> u32 {
        self.align4();
        let at = self.here();
        self.out.extend((types.len() as u32).to_le_bytes());
        for &t in types {
            self.out.extend((t as u16).to_le_bytes());
        }
        at
    }

    /// A `proto_ids` entry whose parameters are the type list at
    /// `params_off` (0 for none), which may be shared; returns its index.
    pub fn proto_raw(&mut self, shorty: &str, ret: &str, params_off: u32) -> u32 {
        let shorty = self.string(shorty);
        let ret = self.type_(ret);
        self.protos.push((shorty, ret, params_off));
        self.protos.len() as u32 - 1
    }

    /// The prototype `(params)ret`, written once.
    pub fn proto(&mut self, ret: &str, params: &[&str]) -> u32 {
        let key = (
            ret.to_owned(),
            params.iter().map(|&p| p.to_owned()).collect::<Vec<_>>(),
        );
        if let Some(&i) = self.proto_map.get(&key) {
            return i;
        }
        let shorty: String = std::iter::once(ret)
            .chain(params.iter().copied())
            .map(|d| {
                if d.len() > 1 {
                    'L'
                } else {
                    d.as_bytes()[0] as char
                }
            })
            .collect();
        let types: Vec<u32> = params.iter().map(|p| self.type_(p)).collect();
        let off = if types.is_empty() {
            0
        } else {
            self.type_list(&types)
        };
        let i = self.proto_raw(&shorty, ret, off);
        self.proto_map.insert(key, i);
        i
    }

    /// A `field_ids` entry; returns its index.
    pub fn field(&mut self, class: &str, name: &str, ty: &str) -> u32 {
        let class = self.type_(class);
        let ty = self.type_(ty);
        let name = self.string(name);
        self.fields.push((class as u16, ty as u16, name));
        self.fields.len() as u32 - 1
    }

    /// A `method_ids` entry; returns its index.
    pub fn method(&mut self, class: &str, name: &str, ret: &str, params: &[&str]) -> u32 {
        let class = self.type_(class);
        let proto = self.proto(ret, params);
        let name = self.string(name);
        self.methods.push((class as u16, proto as u16, name));
        self.methods.len() as u32 - 1
    }

    /// Appends a `code_item` without tries or debug info and returns its
    /// offset.
    pub fn code(&mut self, registers: u16, ins: u16, outs: u16, insns: &[u16]) -> u32 {
        self.align4();
        let at = self.here();
        for v in [registers, ins, outs, 0] {
            self.out.extend(v.to_le_bytes());
        }
        self.out.extend(0u32.to_le_bytes());
        self.out.extend((insns.len() as u32).to_le_bytes());
        for &u in insns {
            self.out.extend(u.to_le_bytes());
        }
        at
    }

    /// Appends a `class_data_item` of methods only, given raw as (index
    /// delta, access flags, code offset), and returns its offset.
    pub fn class_data(&mut self, direct: &[(u32, u32, u32)], virtuals: &[(u32, u32, u32)]) -> u32 {
        self.class_data_with_fields(&[], direct, virtuals)
    }

    /// Appends a `class_data_item` of static fields, given raw as (index
    /// delta, access flags), and methods, and returns its offset.
    pub fn class_data_with_fields(
        &mut self,
        statics: &[(u32, u32)],
        direct: &[(u32, u32, u32)],
        virtuals: &[(u32, u32, u32)],
    ) -> u32 {
        let at = self.here();
        let mut out = Vec::new();
        for n in [
            statics.len() as u32,
            0,
            direct.len() as u32,
            virtuals.len() as u32,
        ] {
            encode_uleb128(n, &mut out);
        }
        for &(delta, access) in statics {
            encode_uleb128(delta, &mut out);
            encode_uleb128(access, &mut out);
        }
        for &(delta, access, code) in direct.iter().chain(virtuals) {
            encode_uleb128(delta, &mut out);
            encode_uleb128(access, &mut out);
            encode_uleb128(code, &mut out);
        }
        self.out.extend_from_slice(&out);
        at
    }

    /// A class definition.
    pub fn class_def(&mut self, def: ClassDefRaw) {
        self.class_defs.push(def);
    }

    /// A `method_handles` entry of kind `kind` naming method or field
    /// `member`; returns its index.
    pub fn method_handle(&mut self, kind: u16, member: u16) -> u32 {
        self.method_handles.push((kind, member));
        self.method_handles.len() as u32 - 1
    }

    /// A `call_site_ids` entry for the `call_site_item` at `off`, which may
    /// alias any other; returns its index.
    pub fn call_site_id(&mut self, off: u32) -> u32 {
        self.call_site_offs.push(off);
        self.call_site_offs.len() as u32 - 1
    }

    /// Appends an `encoded_array_item` (a `call_site_item`, static values)
    /// of `values` and returns its offset.
    pub fn encoded_array_item(&mut self, values: &[Vec<u8>]) -> u32 {
        let body = encoded_array(values);
        self.raw(&body)
    }

    /// Appends an `annotation_item` of type `ty` with `elements` (name
    /// string index, encoded value) and returns its offset.
    pub fn annotation(&mut self, visibility: u8, ty: u32, elements: &[(u32, Vec<u8>)]) -> u32 {
        let at = self.here();
        let mut out = vec![visibility];
        encode_uleb128(ty, &mut out);
        encode_uleb128(elements.len() as u32, &mut out);
        for (name, value) in elements {
            encode_uleb128(*name, &mut out);
            out.extend_from_slice(value);
        }
        self.out.extend_from_slice(&out);
        at
    }

    /// Appends an `annotation_set_item` of the annotations at `items` and
    /// returns its offset.
    pub fn annotation_set(&mut self, items: &[u32]) -> u32 {
        self.align4();
        let at = self.here();
        self.out.extend((items.len() as u32).to_le_bytes());
        for &i in items {
            self.out.extend(i.to_le_bytes());
        }
        at
    }

    /// Appends an `annotations_directory_item` with the class annotation
    /// set at `class_set` (0 for none) and the method annotation sets
    /// `methods` (method index, set offset), and returns its offset.
    pub fn annotations_directory(&mut self, class_set: u32, methods: &[(u32, u32)]) -> u32 {
        self.align4();
        let at = self.here();
        for v in [class_set, 0, methods.len() as u32, 0] {
            self.out.extend(v.to_le_bytes());
        }
        for &(m, set) in methods {
            self.out.extend(m.to_le_bytes());
            self.out.extend(set.to_le_bytes());
        }
        at
    }

    /// The finished file.
    pub fn finish(mut self) -> Vec<u8> {
        self.align4();
        let data_end = self.out.len();
        let table = |out: &mut Vec<u8>, count: usize, size: usize| {
            let at = out.len();
            out.resize(at + count * size, 0);
            at
        };
        let string_ids = table(&mut self.out, self.string_offs.len(), 4);
        let type_ids = table(&mut self.out, self.types.len(), 4);
        let proto_ids = table(&mut self.out, self.protos.len(), 12);
        let field_ids = table(&mut self.out, self.fields.len(), 8);
        let method_ids = table(&mut self.out, self.methods.len(), 8);
        let class_defs = table(&mut self.out, self.class_defs.len(), 32);
        let call_site_ids = table(&mut self.out, self.call_site_offs.len(), 4);
        let method_handles = table(&mut self.out, self.method_handles.len(), 8);
        let map_off = self.out.len();
        let u32_at = |out: &mut Vec<u8>, at: usize, v: u32| {
            out[at..at + 4].copy_from_slice(&v.to_le_bytes());
        };
        let out = &mut self.out;
        for (i, &off) in self.string_offs.iter().enumerate() {
            u32_at(out, string_ids + 4 * i, off);
        }
        for (i, &s) in self.types.iter().enumerate() {
            u32_at(out, type_ids + 4 * i, s);
        }
        for (i, &(shorty, ret, params)) in self.protos.iter().enumerate() {
            u32_at(out, proto_ids + 12 * i, shorty);
            u32_at(out, proto_ids + 12 * i + 4, ret);
            u32_at(out, proto_ids + 12 * i + 8, params);
        }
        for (i, &(class, ty, name)) in self.fields.iter().enumerate() {
            let at = field_ids + 8 * i;
            out[at..at + 2].copy_from_slice(&class.to_le_bytes());
            out[at + 2..at + 4].copy_from_slice(&ty.to_le_bytes());
            u32_at(out, at + 4, name);
        }
        for (i, &(class, proto, name)) in self.methods.iter().enumerate() {
            let at = method_ids + 8 * i;
            out[at..at + 2].copy_from_slice(&class.to_le_bytes());
            out[at + 2..at + 4].copy_from_slice(&proto.to_le_bytes());
            u32_at(out, at + 4, name);
        }
        for (i, d) in self.class_defs.iter().enumerate() {
            let at = class_defs + 32 * i;
            let words = [
                d.class,
                d.access,
                d.superclass.unwrap_or(u32::MAX),
                d.interfaces_off,
                u32::MAX,
                d.annotations_off,
                d.class_data_off,
                d.static_values_off,
            ];
            for (k, w) in words.into_iter().enumerate() {
                u32_at(out, at + 4 * k, w);
            }
        }
        for (i, &off) in self.call_site_offs.iter().enumerate() {
            u32_at(out, call_site_ids + 4 * i, off);
        }
        for (i, &(kind, member)) in self.method_handles.iter().enumerate() {
            let at = method_handles + 8 * i;
            out[at..at + 2].copy_from_slice(&kind.to_le_bytes());
            out[at + 4..at + 6].copy_from_slice(&member.to_le_bytes());
        }
        let tables = [
            (0x0001u16, self.string_offs.len(), string_ids),
            (0x0002, self.types.len(), type_ids),
            (0x0003, self.protos.len(), proto_ids),
            (0x0004, self.fields.len(), field_ids),
            (0x0005, self.methods.len(), method_ids),
            (0x0006, self.class_defs.len(), class_defs),
            (0x0007, self.call_site_offs.len(), call_site_ids),
            (0x0008, self.method_handles.len(), method_handles),
        ];
        let mut map = vec![(0x0000u16, 1usize, 0usize)];
        map.extend(tables.iter().filter(|t| t.1 > 0).copied());
        map.push((0x1000, 1, map_off));
        out.extend((map.len() as u32).to_le_bytes());
        for &(kind, count, at) in &map {
            out.extend(kind.to_le_bytes());
            out.extend([0, 0]);
            out.extend((count as u32).to_le_bytes());
            out.extend((at as u32).to_le_bytes());
        }
        let modern = !self.call_site_offs.is_empty() || !self.method_handles.is_empty();
        out[..8].copy_from_slice(if modern { b"dex\n038\0" } else { b"dex\n035\0" });
        let file_size = out.len() as u32;
        u32_at(out, 32, file_size);
        u32_at(out, 36, HEADER as u32);
        u32_at(out, 40, 0x1234_5678);
        u32_at(out, 52, map_off as u32);
        let counts = [
            (self.string_offs.len(), string_ids),
            (self.types.len(), type_ids),
            (self.protos.len(), proto_ids),
            (self.fields.len(), field_ids),
            (self.methods.len(), method_ids),
            (self.class_defs.len(), class_defs),
        ];
        for (i, (count, at)) in counts.into_iter().enumerate() {
            u32_at(out, 56 + 8 * i, count as u32);
            u32_at(out, 60 + 8 * i, if count > 0 { at as u32 } else { 0 });
        }
        u32_at(out, 104, (data_end - HEADER) as u32);
        u32_at(out, 108, HEADER as u32);
        let checksum = adler32(&out[12..]);
        u32_at(out, 8, checksum);
        self.out
    }
}
