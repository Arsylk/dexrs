//! A DEX file builder and a small assembler for the unit tests.
//!
//! [`Builder`] interns strings, types, prototypes, fields, methods, method handles and
//! call sites in the order they are asked for and lays out classes with their class data
//! and code items; the tables are not sorted, which `Dex::open` and the program model do
//! not require. [`Asm`] writes code units with labels for branches, switches and
//! payloads.

#![allow(
    clippy::cast_possible_truncation,
    reason = "test input stays far below every limit"
)]

use std::collections::HashMap;

use dexrs_format::bytes::{encode_sleb128, encode_uleb128};
use dexrs_format::header::adler32;
use dexrs_format::mutf8;
use dexrs_insn::Opcode;

/// A catch handler: typed catches `(type index, address)` and an optional catch-all.
#[derive(Clone, Debug, Default)]
pub(crate) struct Handler {
    pub catches: Vec<(u32, u32)>,
    pub catch_all: Option<u32>,
}

/// A code item. `debug` is a complete `debug_info_item` without its end opcode.
#[derive(Clone, Debug, Default)]
pub(crate) struct CodeItem {
    pub registers: u16,
    pub ins: u16,
    pub outs: u16,
    pub insns: Vec<u16>,
    /// `(start, insn_count, handler index)`.
    pub tries: Vec<(u32, u16, usize)>,
    pub handlers: Vec<Handler>,
    pub debug: Option<Vec<u8>>,
}

/// A method of a class: its `method_ids` index, access flags and code.
#[derive(Clone, Debug, Default)]
pub(crate) struct MethodItem {
    pub method: u32,
    pub access: u32,
    pub code: Option<CodeItem>,
}

/// A class definition.
#[derive(Clone, Debug, Default)]
pub(crate) struct ClassItem {
    pub class: u32,
    pub access: u32,
    pub superclass: Option<u32>,
    pub direct: Vec<MethodItem>,
    pub virtuals: Vec<MethodItem>,
}

/// An encoded value of a call site's arguments.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Value {
    MethodHandle(u32),
    String(u32),
    MethodType(u32),
}

/// The file builder.
#[derive(Debug, Default)]
pub(crate) struct Builder {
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
    pub classes: Vec<ClassItem>,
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

fn u16_at(out: &mut [u8], at: usize, v: u16) {
    out[at..at + 2].copy_from_slice(&v.to_le_bytes());
}

fn uleb(out: &mut Vec<u8>, v: u32) {
    encode_uleb128(v, out);
}

impl Builder {
    pub(crate) fn new() -> Self {
        Self::default()
    }

    pub(crate) fn string(&mut self, s: &str) -> u32 {
        let bytes = mutf8::encode(s);
        if let Some(&i) = self.string_map.get(&bytes) {
            return i;
        }
        let i = self.strings.len() as u32;
        self.string_map.insert(bytes.clone(), i);
        self.strings.push(bytes);
        i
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

    /// The bytes of `code` as a code item at offset 0, without debug info.
    pub(crate) fn code_item_bytes(code: &CodeItem) -> Vec<u8> {
        let mut data = Vec::new();
        Self::write_code(
            &mut data,
            0,
            &CodeItem {
                debug: None,
                ..code.clone()
            },
        );
        data
    }

    fn write_code(data: &mut Vec<u8>, base: usize, code: &CodeItem) -> u32 {
        let debug_off = match &code.debug {
            Some(d) => {
                let at = (base + data.len()) as u32;
                data.extend_from_slice(d);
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

    fn encode_index(out: &mut Vec<u8>, ty: u8, v: u32) {
        let bytes = v.to_le_bytes();
        let len = bytes.iter().rposition(|&b| b != 0).map_or(1, |i| i + 1);
        out.push((((len - 1) as u8) << 5) | ty);
        out.extend_from_slice(&bytes[..len]);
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
        let mut string_offs = Vec::new();
        for s in &self.strings {
            string_offs.push((base + data.len()) as u32);
            let units = mutf8::utf16_len(s).unwrap_or(s.len());
            uleb(&mut data, units as u32);
            data.extend_from_slice(s);
            data.push(0);
        }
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
        let mut call_site_offs = Vec::new();
        for values in &self.call_sites {
            call_site_offs.push((base + data.len()) as u32);
            uleb(&mut data, values.len() as u32);
            for v in values {
                match *v {
                    Value::MethodHandle(i) => Self::encode_index(&mut data, 0x16, i),
                    Value::String(i) => Self::encode_index(&mut data, 0x17, i),
                    Value::MethodType(i) => Self::encode_index(&mut data, 0x15, i),
                }
            }
        }
        let mut class_data_offs = Vec::new();
        for class in &self.classes {
            let mut code_offs = Vec::new();
            for m in class.direct.iter().chain(&class.virtuals) {
                code_offs.push(match &m.code {
                    Some(c) => Self::write_code(&mut data, base, c),
                    None => 0,
                });
            }
            if class.direct.is_empty() && class.virtuals.is_empty() {
                class_data_offs.push(0);
                continue;
            }
            class_data_offs.push((base + data.len()) as u32);
            uleb(&mut data, 0);
            uleb(&mut data, 0);
            uleb(&mut data, class.direct.len() as u32);
            uleb(&mut data, class.virtuals.len() as u32);
            let mut k = 0;
            for list in [&class.direct, &class.virtuals] {
                let mut prev = 0;
                for m in list {
                    uleb(&mut data, m.method - prev);
                    uleb(&mut data, m.access);
                    uleb(&mut data, code_offs[k]);
                    k += 1;
                    prev = m.method;
                }
            }
        }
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
        map.push((0x1000, 1, map_off));
        data.extend((map.len() as u32).to_le_bytes());
        for (kind, count, at) in &map {
            data.extend(kind.to_le_bytes());
            data.extend([0, 0]);
            data.extend(count.to_le_bytes());
            data.extend(at.to_le_bytes());
        }
        let mut out = vec![0u8; data_start];
        out[..4].copy_from_slice(b"dex\n");
        out[4..8].copy_from_slice(b"038\0");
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
            u16_at(&mut out, at, c as u16);
            u16_at(&mut out, at + 2, t as u16);
            u32_at(&mut out, at + 4, n);
        }
        for (i, &(c, p, n)) in self.methods.iter().enumerate() {
            let at = method_ids + 8 * i;
            u16_at(&mut out, at, c as u16);
            u16_at(&mut out, at + 2, p as u16);
            u32_at(&mut out, at + 4, n);
        }
        for (i, class) in self.classes.iter().enumerate() {
            let at = class_defs + 32 * i;
            u32_at(&mut out, at, class.class);
            u32_at(&mut out, at + 4, class.access);
            u32_at(&mut out, at + 8, class.superclass.unwrap_or(u32::MAX));
            u32_at(&mut out, at + 12, 0);
            u32_at(&mut out, at + 16, u32::MAX);
            u32_at(&mut out, at + 20, 0);
            u32_at(&mut out, at + 24, class_data_offs[i]);
            u32_at(&mut out, at + 28, 0);
        }
        for (i, &off) in call_site_offs.iter().enumerate() {
            u32_at(&mut out, call_site_ids + 4 * i, off);
        }
        for (i, &(kind, member)) in self.handles.iter().enumerate() {
            let at = handles + 8 * i;
            u16_at(&mut out, at, kind);
            u16_at(&mut out, at + 4, member);
        }
        out.extend(data);
        let checksum = adler32(&out[12..]);
        u32_at(&mut out, 8, checksum);
        out
    }
}

/// Where a label's offset goes once the label is placed.
#[derive(Clone, Copy, Debug)]
enum Slot {
    /// The high byte of the first unit (`10t`).
    Byte,
    /// One unit (`20t`, `21t`, `22t`).
    Unit,
    /// Two units (`30t`, `31t`, payload targets).
    Pair,
}

#[derive(Clone, Debug)]
struct Fixup {
    /// The position the offset is relative to.
    base: Base,
    /// Where the offset is stored.
    unit: usize,
    slot: Slot,
    label: &'static str,
}

#[derive(Clone, Copy, Debug)]
enum Base {
    At(u32),
    Label(&'static str),
}

/// An assembler: instructions as code units, with labels for branch, switch and payload
/// offsets. Register operands are not checked; tests write malformed code on purpose.
#[derive(Clone, Debug, Default)]
pub(crate) struct Asm {
    units: Vec<u16>,
    labels: HashMap<&'static str, u32>,
    fixups: Vec<Fixup>,
}

fn op(o: Opcode) -> u16 {
    u16::from(o.byte())
}

impl Asm {
    pub(crate) fn new() -> Self {
        Self::default()
    }

    /// The position of the next instruction.
    pub(crate) fn pos(&self) -> u32 {
        self.units.len() as u32
    }

    /// The position of label `name`.
    pub(crate) fn at(&self, name: &str) -> u32 {
        self.labels[name]
    }

    /// Places `name` at the next instruction.
    pub(crate) fn label(&mut self, name: &'static str) -> &mut Self {
        self.labels.insert(name, self.pos());
        self
    }

    /// Appends raw code units.
    pub(crate) fn raw(&mut self, units: &[u16]) -> &mut Self {
        self.units.extend_from_slice(units);
        self
    }

    pub(crate) fn i10x(&mut self, o: Opcode) -> &mut Self {
        self.raw(&[op(o)])
    }

    pub(crate) fn i12x(&mut self, o: Opcode, a: u16, b: u16) -> &mut Self {
        self.raw(&[op(o) | (a & 0xf) << 8 | (b & 0xf) << 12])
    }

    pub(crate) fn i11n(&mut self, o: Opcode, a: u16, lit: i8) -> &mut Self {
        self.raw(&[op(o) | (a & 0xf) << 8 | ((lit as u16) & 0xf) << 12])
    }

    pub(crate) fn i11x(&mut self, o: Opcode, aa: u16) -> &mut Self {
        self.raw(&[op(o) | (aa & 0xff) << 8])
    }

    pub(crate) fn i22x(&mut self, o: Opcode, aa: u16, bbbb: u16) -> &mut Self {
        self.raw(&[op(o) | (aa & 0xff) << 8, bbbb])
    }

    pub(crate) fn i32x(&mut self, o: Opcode, aaaa: u16, bbbb: u16) -> &mut Self {
        self.raw(&[op(o), aaaa, bbbb])
    }

    pub(crate) fn i21s(&mut self, o: Opcode, aa: u16, lit: i16) -> &mut Self {
        self.raw(&[op(o) | (aa & 0xff) << 8, lit as u16])
    }

    pub(crate) fn i21c(&mut self, o: Opcode, aa: u16, index: u32) -> &mut Self {
        self.raw(&[op(o) | (aa & 0xff) << 8, index as u16])
    }

    pub(crate) fn i23x(&mut self, o: Opcode, aa: u16, bb: u16, cc: u16) -> &mut Self {
        self.raw(&[op(o) | (aa & 0xff) << 8, (bb & 0xff) | (cc & 0xff) << 8])
    }

    pub(crate) fn i22b(&mut self, o: Opcode, aa: u16, bb: u16, lit: i8) -> &mut Self {
        self.raw(&[
            op(o) | (aa & 0xff) << 8,
            (bb & 0xff) | u16::from(lit as u8) << 8,
        ])
    }

    pub(crate) fn i22s(&mut self, o: Opcode, a: u16, b: u16, lit: i16) -> &mut Self {
        self.raw(&[op(o) | (a & 0xf) << 8 | (b & 0xf) << 12, lit as u16])
    }

    pub(crate) fn i22c(&mut self, o: Opcode, a: u16, b: u16, index: u32) -> &mut Self {
        self.raw(&[op(o) | (a & 0xf) << 8 | (b & 0xf) << 12, index as u16])
    }

    pub(crate) fn i31i(&mut self, o: Opcode, aa: u16, lit: i32) -> &mut Self {
        let v = lit as u32;
        self.raw(&[op(o) | (aa & 0xff) << 8, v as u16, (v >> 16) as u16])
    }

    pub(crate) fn i51l(&mut self, o: Opcode, aa: u16, lit: i64) -> &mut Self {
        let v = lit as u64;
        self.raw(&[
            op(o) | (aa & 0xff) << 8,
            v as u16,
            (v >> 16) as u16,
            (v >> 32) as u16,
            (v >> 48) as u16,
        ])
    }

    /// A `35c` or `45cc` register list; `proto` is the second index of `45cc`.
    pub(crate) fn i35c(&mut self, o: Opcode, regs: &[u16], index: u32) -> &mut Self {
        let r = |i: usize| regs.get(i).copied().unwrap_or(0) & 0xf;
        let count = regs.len() as u16;
        self.raw(&[
            op(o) | r(4) << 8 | count << 12,
            index as u16,
            r(0) | r(1) << 4 | r(2) << 8 | r(3) << 12,
        ])
    }

    pub(crate) fn i45cc(&mut self, o: Opcode, regs: &[u16], index: u32, proto: u32) -> &mut Self {
        self.i35c(o, regs, index).raw(&[proto as u16])
    }

    pub(crate) fn i3rc(&mut self, o: Opcode, first: u16, count: u8, index: u32) -> &mut Self {
        self.raw(&[op(o) | u16::from(count) << 8, index as u16, first])
    }

    fn fixup(&mut self, base: Base, unit: usize, slot: Slot, label: &'static str) {
        self.fixups.push(Fixup {
            base,
            unit,
            slot,
            label,
        });
    }

    /// `goto` (`10t`) to `label`.
    pub(crate) fn goto(&mut self, label: &'static str) -> &mut Self {
        let at = self.pos();
        self.fixup(Base::At(at), at as usize, Slot::Byte, label);
        self.raw(&[op(Opcode::Goto)])
    }

    /// `goto/32` to `label`.
    pub(crate) fn goto32(&mut self, label: &'static str) -> &mut Self {
        let at = self.pos();
        self.fixup(Base::At(at), at as usize + 1, Slot::Pair, label);
        self.raw(&[op(Opcode::Goto32), 0, 0])
    }

    /// An `if-test` (`22t`) to `label`.
    pub(crate) fn if_(&mut self, o: Opcode, a: u16, b: u16, label: &'static str) -> &mut Self {
        let at = self.pos();
        self.fixup(Base::At(at), at as usize + 1, Slot::Unit, label);
        self.raw(&[op(o) | (a & 0xf) << 8 | (b & 0xf) << 12, 0])
    }

    /// An `if-testz` (`21t`) to `label`.
    pub(crate) fn ifz(&mut self, o: Opcode, aa: u16, label: &'static str) -> &mut Self {
        let at = self.pos();
        self.fixup(Base::At(at), at as usize + 1, Slot::Unit, label);
        self.raw(&[op(o) | (aa & 0xff) << 8, 0])
    }

    /// A `31t` instruction (`packed-switch`, `sparse-switch`, `fill-array-data`) whose
    /// payload is at `payload`.
    pub(crate) fn i31t(&mut self, o: Opcode, aa: u16, payload: &'static str) -> &mut Self {
        let at = self.pos();
        self.fixup(Base::At(at), at as usize + 1, Slot::Pair, payload);
        self.raw(&[op(o) | (aa & 0xff) << 8, 0, 0])
    }

    /// Pads with a `nop` to an even position, where payloads must start.
    pub(crate) fn align(&mut self) -> &mut Self {
        if self.pos() % 2 == 1 {
            self.raw(&[0]);
        }
        self
    }

    /// A `packed-switch-payload` for the switch at label `switch`.
    pub(crate) fn packed_payload(
        &mut self,
        switch: &'static str,
        first_key: i32,
        targets: &[&'static str],
    ) -> &mut Self {
        let k = first_key as u32;
        self.raw(&[0x0100, targets.len() as u16, k as u16, (k >> 16) as u16]);
        for &t in targets {
            let unit = self.units.len();
            self.fixup(Base::Label(switch), unit, Slot::Pair, t);
            self.raw(&[0, 0]);
        }
        self
    }

    /// A `sparse-switch-payload` for the switch at label `switch`.
    pub(crate) fn sparse_payload(
        &mut self,
        switch: &'static str,
        cases: &[(i32, &'static str)],
    ) -> &mut Self {
        self.raw(&[0x0200, cases.len() as u16]);
        for &(key, _) in cases {
            let k = key as u32;
            self.raw(&[k as u16, (k >> 16) as u16]);
        }
        for &(_, t) in cases {
            let unit = self.units.len();
            self.fixup(Base::Label(switch), unit, Slot::Pair, t);
            self.raw(&[0, 0]);
        }
        self
    }

    /// A `fill-array-data-payload` of `count` elements of `width` bytes.
    pub(crate) fn array_payload(&mut self, width: u16, count: u32, data: &[u8]) -> &mut Self {
        self.raw(&[0x0300, width, count as u16, (count >> 16) as u16]);
        for pair in data.chunks(2) {
            let lo = u16::from(pair[0]);
            let hi = u16::from(pair.get(1).copied().unwrap_or(0));
            self.raw(&[lo | hi << 8]);
        }
        self
    }

    /// The code units with every label offset filled in.
    pub(crate) fn finish(&self) -> Vec<u16> {
        let mut units = self.units.clone();
        for f in &self.fixups {
            let target = i64::from(self.labels[f.label]);
            let base = match f.base {
                Base::At(at) => i64::from(at),
                Base::Label(l) => i64::from(self.labels[l]),
            };
            let rel = (target - base) as i32;
            match f.slot {
                Slot::Byte => {
                    units[f.unit] = (units[f.unit] & 0xff) | u16::from(rel as i8 as u8) << 8;
                }
                Slot::Unit => units[f.unit] = rel as i16 as u16,
                Slot::Pair => {
                    units[f.unit] = rel as u32 as u16;
                    units[f.unit + 1] = ((rel as u32) >> 16) as u16;
                }
            }
        }
        units
    }
}
