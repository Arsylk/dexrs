//! A byte-level class file builder for the unit tests.

use crate::mutf8::encode_mutf8;

/// A constant pool under construction. Indices are returned as they are
/// assigned; nothing is deduplicated, so tests control every index.
#[derive(Debug, Clone)]
pub(crate) struct Pool {
    pub bytes: Vec<u8>,
    /// The next free index (`constant_pool_count` once finished).
    pub next: u16,
}

impl Default for Pool {
    fn default() -> Self {
        Self {
            bytes: Vec::new(),
            next: 1,
        }
    }
}

impl Pool {
    /// Appends an entry of `slots` slots with the raw bytes `entry` (tag
    /// included) and returns its index.
    pub fn raw(&mut self, entry: &[u8], slots: u16) -> u16 {
        let i = self.next;
        self.bytes.extend_from_slice(entry);
        self.next += slots;
        i
    }

    pub fn utf8_bytes(&mut self, s: &[u8]) -> u16 {
        let mut e = vec![1];
        e.extend_from_slice(&(s.len() as u16).to_be_bytes());
        e.extend_from_slice(s);
        self.raw(&e, 1)
    }

    pub fn utf8(&mut self, s: &str) -> u16 {
        self.utf8_bytes(&encode_mutf8(s))
    }

    fn u16_entry(&mut self, tag: u8, v: u16) -> u16 {
        let mut e = vec![tag];
        e.extend_from_slice(&v.to_be_bytes());
        self.raw(&e, 1)
    }

    fn u16_pair_entry(&mut self, tag: u8, a: u16, b: u16) -> u16 {
        let mut e = vec![tag];
        e.extend_from_slice(&a.to_be_bytes());
        e.extend_from_slice(&b.to_be_bytes());
        self.raw(&e, 1)
    }

    pub fn int(&mut self, v: i32) -> u16 {
        let mut e = vec![3];
        e.extend_from_slice(&v.to_be_bytes());
        self.raw(&e, 1)
    }

    pub fn float(&mut self, v: f32) -> u16 {
        let mut e = vec![4];
        e.extend_from_slice(&v.to_bits().to_be_bytes());
        self.raw(&e, 1)
    }

    pub fn long(&mut self, v: i64) -> u16 {
        let mut e = vec![5];
        e.extend_from_slice(&v.to_be_bytes());
        self.raw(&e, 2)
    }

    pub fn double(&mut self, v: f64) -> u16 {
        let mut e = vec![6];
        e.extend_from_slice(&v.to_bits().to_be_bytes());
        self.raw(&e, 2)
    }

    pub fn class_index(&mut self, name: u16) -> u16 {
        self.u16_entry(7, name)
    }

    pub fn class(&mut self, name: &str) -> u16 {
        let n = self.utf8(name);
        self.class_index(n)
    }

    pub fn string(&mut self, s: &str) -> u16 {
        let u = self.utf8(s);
        self.u16_entry(8, u)
    }

    pub fn name_and_type(&mut self, name: &str, desc: &str) -> u16 {
        let n = self.utf8(name);
        let d = self.utf8(desc);
        self.u16_pair_entry(12, n, d)
    }

    pub fn member_ref(&mut self, tag: u8, class: &str, name: &str, desc: &str) -> u16 {
        let c = self.class(class);
        let nt = self.name_and_type(name, desc);
        self.u16_pair_entry(tag, c, nt)
    }

    pub fn method_handle(&mut self, kind: u8, reference: u16) -> u16 {
        let mut e = vec![15, kind];
        e.extend_from_slice(&reference.to_be_bytes());
        self.raw(&e, 1)
    }

    pub fn method_type(&mut self, desc: &str) -> u16 {
        let d = self.utf8(desc);
        self.u16_entry(16, d)
    }

    pub fn dynamic(&mut self, tag: u8, bsm: u16, name: &str, desc: &str) -> u16 {
        let nt = self.name_and_type(name, desc);
        self.u16_pair_entry(tag, bsm, nt)
    }

    pub fn module(&mut self, name: &str) -> u16 {
        let n = self.utf8(name);
        self.u16_entry(19, n)
    }

    pub fn package(&mut self, name: &str) -> u16 {
        let n = self.utf8(name);
        self.u16_entry(20, n)
    }
}

/// An `attribute_info` with name index `name` and content `data`.
pub(crate) fn attr(name: u16, data: &[u8]) -> Vec<u8> {
    let mut out = name.to_be_bytes().to_vec();
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    out.extend_from_slice(data);
    out
}

/// An attribute named `name`, adding the name to `pool`.
pub(crate) fn named_attr(pool: &mut Pool, name: &str, data: &[u8]) -> Vec<u8> {
    let n = pool.utf8(name);
    attr(n, data)
}

/// Big-endian `u16` values, concatenated.
pub(crate) fn u16s(values: &[u16]) -> Vec<u8> {
    values.iter().flat_map(|v| v.to_be_bytes()).collect()
}

/// A `field_info` or `method_info`.
pub(crate) fn member(access: u16, name: u16, desc: u16, attrs: &[Vec<u8>]) -> Vec<u8> {
    let mut out = u16s(&[access, name, desc, attrs.len() as u16]);
    for a in attrs {
        out.extend_from_slice(a);
    }
    out
}

/// An `annotation` with type index `ty` and `(name index, element value)`
/// pairs.
pub(crate) fn annotation(ty: u16, pairs: &[(u16, Vec<u8>)]) -> Vec<u8> {
    let mut out = u16s(&[ty, pairs.len() as u16]);
    for (name, value) in pairs {
        out.extend_from_slice(&name.to_be_bytes());
        out.extend_from_slice(value);
    }
    out
}

/// A `num_annotations`-prefixed annotation list.
pub(crate) fn annotations(list: &[Vec<u8>]) -> Vec<u8> {
    let mut out = (list.len() as u16).to_be_bytes().to_vec();
    for a in list {
        out.extend_from_slice(a);
    }
    out
}

/// An element value with tag `tag` and one two-byte index.
pub(crate) fn ev(tag: u8, index: u16) -> Vec<u8> {
    let mut out = vec![tag];
    out.extend_from_slice(&index.to_be_bytes());
    out
}

/// An enum element value.
pub(crate) fn ev_enum(ty: u16, name: u16) -> Vec<u8> {
    let mut out = vec![b'e'];
    out.extend_from_slice(&u16s(&[ty, name]));
    out
}

/// An array element value.
pub(crate) fn ev_array(values: &[Vec<u8>]) -> Vec<u8> {
    let mut out = vec![b'['];
    out.extend_from_slice(&(values.len() as u16).to_be_bytes());
    for v in values {
        out.extend_from_slice(v);
    }
    out
}

/// A nested-annotation element value.
pub(crate) fn ev_annotation(annotation: &[u8]) -> Vec<u8> {
    let mut out = vec![b'@'];
    out.extend_from_slice(annotation);
    out
}

/// A class file under construction.
#[derive(Debug, Clone)]
pub(crate) struct ClassBuilder {
    pub pool: Pool,
    pub minor: u16,
    pub major: u16,
    pub access: u16,
    pub this_class: u16,
    pub super_class: u16,
    pub interfaces: Vec<u16>,
    pub fields: Vec<Vec<u8>>,
    pub methods: Vec<Vec<u8>>,
    pub attributes: Vec<Vec<u8>>,
}

impl ClassBuilder {
    /// A public class `name` extending `java/lang/Object`, version 61.0.
    pub fn new(name: &str) -> Self {
        let mut pool = Pool::default();
        let this_class = pool.class(name);
        let super_class = pool.class("java/lang/Object");
        Self {
            pool,
            minor: 0,
            major: 61,
            access: 0x0021,
            this_class,
            super_class,
            interfaces: Vec::new(),
            fields: Vec::new(),
            methods: Vec::new(),
            attributes: Vec::new(),
        }
    }

    /// The class file bytes.
    pub fn build(&self) -> Vec<u8> {
        let mut out = 0xCAFE_BABE_u32.to_be_bytes().to_vec();
        out.extend_from_slice(&u16s(&[self.minor, self.major, self.pool.next]));
        out.extend_from_slice(&self.pool.bytes);
        out.extend_from_slice(&u16s(&[
            self.access,
            self.this_class,
            self.super_class,
            self.interfaces.len() as u16,
        ]));
        out.extend_from_slice(&u16s(&self.interfaces));
        for (list, count) in [
            (&self.fields, self.fields.len()),
            (&self.methods, self.methods.len()),
            (&self.attributes, self.attributes.len()),
        ] {
            out.extend_from_slice(&(count as u16).to_be_bytes());
            for item in list {
                out.extend_from_slice(item);
            }
        }
        out
    }

    /// Where the fields count is in the built bytes.
    pub fn fields_count_offset(&self) -> usize {
        4 + 6 + self.pool.bytes.len() + 8 + 2 * self.interfaces.len()
    }
}
