//! A DEX file builder for crafted metadata: strings, types, and classes whose only
//! content is a `kotlin.Metadata` annotation with the elements a test chooses, in its
//! order and with repetitions. Tables are not sorted, which `Dex::open` does not need.

use std::collections::HashMap;

use dexrs_format::bytes::encode_uleb128;
use dexrs_format::header::adler32;
use dexrs_format::mutf8;

/// An encoded value of an annotation element.
#[derive(Clone, Debug)]
pub enum Value {
    /// `VALUE_INT`.
    Int(i32),
    /// `VALUE_STRING` with this string index.
    String(u32),
    /// `VALUE_ARRAY`.
    Array(Vec<Value>),
    /// `VALUE_NULL`.
    Null,
}

/// Builds a DEX file of version 035.
#[derive(Default)]
pub struct DexBuilder {
    strings: Vec<Vec<u8>>,
    string_map: HashMap<Vec<u8>, u32>,
    types: Vec<u32>,
    type_map: HashMap<String, u32>,
    /// Each class's type and the elements of its `kotlin.Metadata` annotation.
    classes: Vec<(u32, Vec<(u32, Value)>)>,
}

fn uleb(out: &mut Vec<u8>, v: u32) {
    encode_uleb128(v, out);
}

fn u32_at(out: &mut [u8], at: usize, v: u32) {
    out[at..at + 4].copy_from_slice(&v.to_le_bytes());
}

fn align4(out: &mut Vec<u8>) {
    while out.len() % 4 != 0 {
        out.push(0);
    }
}

impl DexBuilder {
    /// The index of the string `s`, added when it is new.
    pub fn string(&mut self, s: &str) -> u32 {
        let bytes = mutf8::encode(s);
        if let Some(&i) = self.string_map.get(&bytes) {
            return i;
        }
        let i = self.strings.len() as u32;
        self.strings.push(bytes.clone());
        self.string_map.insert(bytes, i);
        i
    }

    /// The index of the type `desc`, added when it is new.
    pub fn type_(&mut self, desc: &str) -> u32 {
        if let Some(&i) = self.type_map.get(desc) {
            return i;
        }
        let s = self.string(desc);
        let i = self.types.len() as u32;
        self.types.push(s);
        self.type_map.insert(desc.to_owned(), i);
        i
    }

    /// Adds the class `desc` with a `kotlin.Metadata` annotation of `elements`: pairs
    /// of a name's string index and a value.
    pub fn class(&mut self, desc: &str, elements: Vec<(u32, Value)>) {
        let t = self.type_(desc);
        self.type_("Lkotlin/Metadata;");
        self.classes.push((t, elements));
    }

    fn value(out: &mut Vec<u8>, v: &Value) {
        match v {
            Value::Int(i) => {
                out.push(0x04 | 3 << 5);
                out.extend(i.to_le_bytes());
            }
            Value::String(idx) => {
                let bytes = idx.to_le_bytes();
                let n = 4 - bytes.iter().rev().take_while(|&&b| b == 0).count().min(3);
                out.push(0x17 | ((n as u8 - 1) << 5));
                out.extend(&bytes[..n]);
            }
            Value::Array(values) => {
                out.push(0x1c);
                uleb(out, values.len() as u32);
                for v in values {
                    Self::value(out, v);
                }
            }
            Value::Null => out.push(0x1e),
        }
    }

    /// The file.
    pub fn build(&self) -> Vec<u8> {
        let metadata = self.type_map["Lkotlin/Metadata;"];
        let string_ids = 0x70;
        let type_ids = string_ids + 4 * self.strings.len();
        let class_defs = type_ids + 4 * self.types.len();
        let base = class_defs + 32 * self.classes.len();
        let mut data = Vec::new();
        let mut string_offs = Vec::new();
        for s in &self.strings {
            string_offs.push((base + data.len()) as u32);
            uleb(&mut data, mutf8::utf16_len(s).unwrap_or(s.len()) as u32);
            data.extend_from_slice(s);
            data.push(0);
        }
        let mut directories = Vec::new();
        for (_, elements) in &self.classes {
            let item = (base + data.len()) as u32;
            data.push(1);
            uleb(&mut data, metadata);
            uleb(&mut data, elements.len() as u32);
            for (name, v) in elements {
                uleb(&mut data, *name);
                Self::value(&mut data, v);
            }
            align4(&mut data);
            let set = (base + data.len()) as u32;
            data.extend(1u32.to_le_bytes());
            data.extend(item.to_le_bytes());
            let directory = (base + data.len()) as u32;
            data.extend(set.to_le_bytes());
            data.extend([0; 12]);
            directories.push(directory);
        }
        align4(&mut data);
        let map_off = (base + data.len()) as u32;
        let map: [(u16, usize, usize); 5] = [
            (0x0000, 1, 0),
            (0x0001, self.strings.len(), string_ids),
            (0x0002, self.types.len(), type_ids),
            (0x0006, self.classes.len(), class_defs),
            (0x1000, 1, map_off as usize),
        ];
        data.extend((map.len() as u32).to_le_bytes());
        for (kind, count, at) in map {
            data.extend(kind.to_le_bytes());
            data.extend([0, 0]);
            data.extend((count as u32).to_le_bytes());
            data.extend((at as u32).to_le_bytes());
        }
        let mut out = vec![0u8; base];
        out[..8].copy_from_slice(b"dex\n035\0");
        u32_at(&mut out, 32, (base + data.len()) as u32);
        u32_at(&mut out, 36, 0x70);
        u32_at(&mut out, 40, 0x1234_5678);
        u32_at(&mut out, 52, map_off);
        u32_at(&mut out, 56, self.strings.len() as u32);
        u32_at(&mut out, 60, string_ids as u32);
        u32_at(&mut out, 64, self.types.len() as u32);
        u32_at(&mut out, 68, type_ids as u32);
        u32_at(&mut out, 96, self.classes.len() as u32);
        u32_at(&mut out, 100, class_defs as u32);
        u32_at(&mut out, 104, data.len() as u32);
        u32_at(&mut out, 108, base as u32);
        for (i, &off) in string_offs.iter().enumerate() {
            u32_at(&mut out, string_ids + 4 * i, off);
        }
        for (i, &s) in self.types.iter().enumerate() {
            u32_at(&mut out, type_ids + 4 * i, s);
        }
        for (i, ((t, _), &directory)) in self.classes.iter().zip(&directories).enumerate() {
            let at = class_defs + 32 * i;
            u32_at(&mut out, at, *t);
            u32_at(&mut out, at + 4, 1);
            u32_at(&mut out, at + 8, u32::MAX);
            u32_at(&mut out, at + 16, u32::MAX);
            u32_at(&mut out, at + 20, directory);
        }
        out.extend(data);
        let checksum = adler32(&out[12..]);
        u32_at(&mut out, 8, checksum);
        out
    }
}

/// A protobuf writer for crafted `d1` data.
#[derive(Clone, Default)]
pub struct Pb(pub Vec<u8>);

impl Pb {
    /// A varint.
    pub fn varint(mut self, mut v: u64) -> Self {
        loop {
            let b = (v & 0x7F) as u8;
            v >>= 7;
            if v == 0 {
                self.0.push(b);
                return self;
            }
            self.0.push(b | 0x80);
        }
    }

    /// An `int32` field.
    pub fn int(self, field: u32, v: i32) -> Self {
        self.varint(u64::from(field << 3))
            .varint(i64::from(v) as u64)
    }

    /// A length-delimited field.
    pub fn bytes(mut self, field: u32, b: &[u8]) -> Self {
        self = self
            .varint(u64::from(field << 3 | 2))
            .varint(b.len() as u64);
        self.0.extend_from_slice(b);
        self
    }

    /// An embedded message.
    pub fn msg(self, field: u32, m: &Pb) -> Self {
        self.bytes(field, &m.0)
    }

    /// A packed repeated `int32` field.
    pub fn packed(self, field: u32, values: impl IntoIterator<Item = i32>) -> Self {
        let mut p = Pb::default();
        for v in values {
            p = p.varint(i64::from(v) as u64);
        }
        self.bytes(field, &p.0)
    }

    /// JVM metadata: this string table, length-delimited, then `message`, as the units
    /// of a `d1` string in `BitEncoding`'s UTF-8 mode.
    pub fn jvm_d1(&self, message: &Pb) -> Vec<u16> {
        let mut bytes = Pb::default().varint(self.0.len() as u64).0;
        bytes.extend(&self.0);
        bytes.extend(&message.0);
        std::iter::once(0)
            .chain(bytes.iter().map(|&b| u16::from(b)))
            .collect()
    }
}
