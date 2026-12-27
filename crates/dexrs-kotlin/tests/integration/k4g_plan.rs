//! Regression tests for Kotlin Wave 4 Unit B (`k4g-plan`):
//! - Fix 1: framework SAM interfaces (`program.framework()`) and R8 bridge-renamed specialized
//!   implementation methods in `is_object_class_lambda_shape` (kept disjoint from `d8_lambdas`).
//! - Fix 2a: single-site anonymous class exemption in `check_kotlin_form`.
//! - Fix 2b: R8-widened `object` `<init>()V` and R8-stripped `$WhenMappings` detection.
//! - Fix 2c: `const_super_delegation` supporting pure `sget*`, `const-class`, and `move*`.
//! - Fix 2d: R8-repackaged `k = 4`/`k = 5` multi-file facades (same-package exact forwarders)
//!   and rejection of cast/renamed/cyclic/goto-cycle forwarders.
//! - Fix 3: `@JvmInline value class` `unbox-impl` (including R8-renamed single-field getters) in
//!   suspend-lambda `create()`.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use super::common;

use std::collections::BTreeSet;

use dexrs_format::Dex;
use dexrs_format::bytes::encode_uleb128;
use dexrs_format::header::adler32;
use dexrs_ir::Fuel;
use dexrs_kotlin::schema::{PbClass, PbStringTableRecord, PbStringTableTypes};
use dexrs_kotlin::{KotlinOptions, PlanCx, invert, languages, plan};
use dexrs_model::classset::{ClassRecord, ClassSet, ClassSetBuilder, MethodRecord};
use dexrs_model::{ClassId, Program, Role};

use common::dexbuild::Pb;
use common::plan_util;

// ---------------------------------------------------------------------------
// Minimal DEX 035 builder supporting interfaces, `Ldalvik/annotation/InnerClass;`,
// and `Lkotlin/Metadata;` annotations.
// ---------------------------------------------------------------------------

struct MiniMethod {
    name: String,
    proto: (String, Vec<String>),
    access: u32,
    registers: u16,
    ins: u16,
    outs: u16,
    insns: Vec<u16>,
    patches: Vec<(usize, DexPatch)>,
}

enum DexPatch {
    Type(String),
    Field(String, String, String),
    Method(String, String, String, Vec<String>),
}

struct MiniField {
    name: String,
    ty: String,
    access: u32,
}

struct MiniMeta {
    kind: i32,
    d1: Vec<Vec<u16>>,
    d2: Vec<String>,
    xs: Option<String>,
}

struct MiniClass {
    desc: String,
    super_desc: Option<String>,
    interfaces: Vec<String>,
    access: u32,
    source_file: Option<String>,
    anonymous_inner_class: bool,
    named_inner_class: Option<String>,
    fields: Vec<MiniField>,
    methods: Vec<MiniMethod>,
    meta: Option<MiniMeta>,
}

impl Default for MiniClass {
    fn default() -> Self {
        Self {
            desc: String::new(),
            super_desc: Some("Ljava/lang/Object;".to_owned()),
            interfaces: Vec::new(),
            access: 0x0011,
            source_file: None,
            anonymous_inner_class: false,
            named_inner_class: None,
            fields: Vec::new(),
            methods: Vec::new(),
            meta: None,
        }
    }
}

#[derive(Default)]
struct MiniDex {
    extra_types: Vec<String>,
    classes: Vec<MiniClass>,
}

impl MiniDex {
    fn build(&self) -> Vec<u8> {
        let mut strings: BTreeSet<Vec<u8>> = BTreeSet::new();
        let mut types: BTreeSet<String> = BTreeSet::new();
        let mut protos: BTreeSet<(String, Vec<String>)> = BTreeSet::new();
        let mut fields: BTreeSet<(String, String, String)> = BTreeSet::new();
        let mut methods: BTreeSet<(String, String, String, Vec<String>)> = BTreeSet::new();

        let add_str = |s: &str, set: &mut BTreeSet<Vec<u8>>| {
            set.insert(dexrs_format::mutf8::encode(s));
        };
        let add_utf16_str = |units: &[u16], set: &mut BTreeSet<Vec<u8>>| {
            let mut out = Vec::new();
            for &u in units {
                if u == 0 {
                    out.extend_from_slice(&[0xc0, 0x80]);
                } else if u < 0x80 {
                    out.push(u as u8);
                } else if u < 0x800 {
                    out.push(0xc0 | ((u >> 6) as u8));
                    out.push(0x80 | ((u & 0x3f) as u8));
                } else {
                    out.push(0xe0 | ((u >> 12) as u8));
                    out.push(0x80 | (((u >> 6) & 0x3f) as u8));
                    out.push(0x80 | ((u & 0x3f) as u8));
                }
            }
            set.insert(out);
        };
        let shorty_of = |ret: &str, params: &[String]| -> String {
            let ch = |d: &str| match d.as_bytes().first().copied().unwrap_or(b'L') {
                b'[' => 'L',
                b => b as char,
            };
            let mut s = String::with_capacity(1 + params.len());
            s.push(ch(ret));
            for p in params {
                s.push(ch(p));
            }
            s
        };

        for t in &self.extra_types {
            types.insert(t.clone());
        }
        types.insert("Ljava/lang/Object;".to_owned());
        for c in &self.classes {
            types.insert(c.desc.clone());
            if let Some(sup) = &c.super_desc {
                types.insert(sup.clone());
            }
            for iface in &c.interfaces {
                types.insert(iface.clone());
            }
            if let Some(sf) = &c.source_file {
                add_str(sf, &mut strings);
            }
            if c.anonymous_inner_class || c.named_inner_class.is_some() {
                types.insert("Ldalvik/annotation/InnerClass;".to_owned());
                add_str("accessFlags", &mut strings);
                add_str("name", &mut strings);
                if let Some(nm) = &c.named_inner_class {
                    add_str(nm, &mut strings);
                }
            }
            for f in &c.fields {
                types.insert(f.ty.clone());
                fields.insert((c.desc.clone(), f.name.clone(), f.ty.clone()));
            }
            for m in &c.methods {
                types.insert(m.proto.0.clone());
                for p in &m.proto.1 {
                    types.insert(p.clone());
                }
                protos.insert(m.proto.clone());
                methods.insert((
                    c.desc.clone(),
                    m.name.clone(),
                    m.proto.0.clone(),
                    m.proto.1.clone(),
                ));
                for (_, patch) in &m.patches {
                    match patch {
                        DexPatch::Type(t) => {
                            types.insert(t.clone());
                        }
                        DexPatch::Field(cls, nm, ty) => {
                            types.insert(cls.clone());
                            types.insert(ty.clone());
                            fields.insert((cls.clone(), nm.clone(), ty.clone()));
                        }
                        DexPatch::Method(cls, nm, ret, ps) => {
                            types.insert(cls.clone());
                            types.insert(ret.clone());
                            for p in ps {
                                types.insert(p.clone());
                            }
                            protos.insert((ret.clone(), ps.clone()));
                            methods.insert((cls.clone(), nm.clone(), ret.clone(), ps.clone()));
                        }
                    }
                }
            }
            if let Some(meta) = &c.meta {
                types.insert("Lkotlin/Metadata;".to_owned());
                for k in ["k", "mv", "d1", "d2", "xs"] {
                    add_str(k, &mut strings);
                }
                for u in &meta.d1 {
                    add_utf16_str(u, &mut strings);
                }
                for s in &meta.d2 {
                    add_str(s, &mut strings);
                }
                if let Some(xs) = &meta.xs {
                    add_str(xs, &mut strings);
                }
            }
        }
        for t in &types {
            add_str(t, &mut strings);
        }
        for (ret, ps) in &protos {
            add_str(&shorty_of(ret, ps), &mut strings);
        }
        for (_, nm, _) in &fields {
            add_str(nm, &mut strings);
        }
        for (_, nm, _, _) in &methods {
            add_str(nm, &mut strings);
        }

        let string_list: Vec<Vec<u8>> = strings.into_iter().collect();
        let str_idx = |bytes: &[u8]| -> u32 {
            string_list
                .binary_search_by(|a| a.as_slice().cmp(bytes))
                .unwrap() as u32
        };
        let str_idx_s = |s: &str| str_idx(&dexrs_format::mutf8::encode(s));

        let mut type_list: Vec<String> = types.into_iter().collect();
        type_list.sort_by_key(|t| str_idx_s(t));
        let type_idx = |t: &str| -> u32 {
            type_list
                .binary_search_by_key(&str_idx_s(t), |x| str_idx_s(x))
                .unwrap() as u32
        };

        let mut proto_list: Vec<(String, Vec<String>)> = protos.into_iter().collect();
        proto_list.sort_by_key(|(ret, ps)| {
            (
                type_idx(ret),
                ps.iter().map(|p| type_idx(p)).collect::<Vec<_>>(),
            )
        });
        let proto_idx = |ret: &str, ps: &[String]| -> u32 {
            let key = (
                type_idx(ret),
                ps.iter().map(|p| type_idx(p)).collect::<Vec<_>>(),
            );
            proto_list
                .binary_search_by_key(&key, |(r, p)| {
                    (type_idx(r), p.iter().map(|x| type_idx(x)).collect())
                })
                .unwrap() as u32
        };

        let mut field_list: Vec<(String, String, String)> = fields.into_iter().collect();
        field_list.sort_by_key(|(c, n, t)| (type_idx(c), str_idx_s(n), type_idx(t)));
        let field_idx = |c: &str, n: &str, t: &str| -> u32 {
            let key = (type_idx(c), str_idx_s(n), type_idx(t));
            field_list
                .binary_search_by_key(&key, |(cc, nn, tt)| {
                    (type_idx(cc), str_idx_s(nn), type_idx(tt))
                })
                .unwrap() as u32
        };

        let mut method_list: Vec<(String, String, String, Vec<String>)> =
            methods.into_iter().collect();
        method_list.sort_by_key(|(c, n, r, ps)| (type_idx(c), str_idx_s(n), proto_idx(r, ps)));
        let method_idx = |c: &str, n: &str, r: &str, ps: &[String]| -> u32 {
            let key = (type_idx(c), str_idx_s(n), proto_idx(r, ps));
            method_list
                .binary_search_by_key(&key, |(cc, nn, rr, pps)| {
                    (type_idx(cc), str_idx_s(nn), proto_idx(rr, pps))
                })
                .unwrap() as u32
        };

        let string_ids_off = 0x70usize;
        let type_ids_off = string_ids_off + 4 * string_list.len();
        let proto_ids_off = type_ids_off + 4 * type_list.len();
        let field_ids_off = proto_ids_off + 12 * proto_list.len();
        let method_ids_off = field_ids_off + 8 * field_list.len();
        let class_defs_off = method_ids_off + 8 * method_list.len();
        let data_base = class_defs_off + 32 * self.classes.len();

        let mut data: Vec<u8> = Vec::new();
        let align4 = |d: &mut Vec<u8>| {
            while d.len() % 4 != 0 {
                d.push(0);
            }
        };

        // String data
        let mut string_offs = Vec::with_capacity(string_list.len());
        for s in &string_list {
            string_offs.push((data_base + data.len()) as u32);
            encode_uleb128(
                dexrs_format::mutf8::utf16_len(s).unwrap_or(s.len()) as u32,
                &mut data,
            );
            data.extend_from_slice(s);
            data.push(0);
        }

        // Proto parameter type_lists
        align4(&mut data);
        let mut proto_param_offs = Vec::with_capacity(proto_list.len());
        for (_, ps) in &proto_list {
            if ps.is_empty() {
                proto_param_offs.push(0u32);
            } else {
                align4(&mut data);
                proto_param_offs.push((data_base + data.len()) as u32);
                data.extend((ps.len() as u32).to_le_bytes());
                for p in ps {
                    data.extend((type_idx(p) as u16).to_le_bytes());
                }
            }
        }

        // Interface type_lists
        let mut class_iface_offs = Vec::with_capacity(self.classes.len());
        for c in &self.classes {
            if c.interfaces.is_empty() {
                class_iface_offs.push(0u32);
            } else {
                align4(&mut data);
                class_iface_offs.push((data_base + data.len()) as u32);
                data.extend((c.interfaces.len() as u32).to_le_bytes());
                for iface in &c.interfaces {
                    data.extend((type_idx(iface) as u16).to_le_bytes());
                }
            }
        }

        // Per-class annotations, code items, and class_data items
        let mut class_ann_offs = Vec::with_capacity(self.classes.len());
        let mut class_data_offs = Vec::with_capacity(self.classes.len());

        let write_val_int = |d: &mut Vec<u8>, v: i32| {
            d.push(0x04 | (3 << 5));
            d.extend(v.to_le_bytes());
        };
        let write_val_str = |d: &mut Vec<u8>, idx: u32| {
            let bytes = idx.to_le_bytes();
            let n = 4 - bytes.iter().rev().take_while(|&&b| b == 0).count().min(3);
            d.push(0x17 | (((n as u8) - 1) << 5));
            d.extend(&bytes[..n]);
        };

        for c in &self.classes {
            let mut ann_items: Vec<(u32, u32)> = Vec::new();
            if let Some(meta) = &c.meta {
                align4(&mut data);
                let item_off = (data_base + data.len()) as u32;
                data.push(1); // VISIBILITY_RUNTIME
                let ty_i = type_idx("Lkotlin/Metadata;");
                encode_uleb128(ty_i, &mut data);
                let mut elem_count = 4u32;
                if meta.xs.is_some() {
                    elem_count += 1;
                }
                encode_uleb128(elem_count, &mut data);
                // k
                encode_uleb128(str_idx_s("k"), &mut data);
                write_val_int(&mut data, meta.kind);
                // mv = [2, 0, 0]
                encode_uleb128(str_idx_s("mv"), &mut data);
                data.push(0x1c);
                encode_uleb128(3, &mut data);
                write_val_int(&mut data, 2);
                write_val_int(&mut data, 0);
                write_val_int(&mut data, 0);
                // d1
                encode_uleb128(str_idx_s("d1"), &mut data);
                data.push(0x1c);
                encode_uleb128(meta.d1.len() as u32, &mut data);
                for u in &meta.d1 {
                    let mut tmp = BTreeSet::new();
                    add_utf16_str(u, &mut tmp);
                    let bytes = tmp.into_iter().next().unwrap();
                    write_val_str(&mut data, str_idx(&bytes));
                }
                // d2
                encode_uleb128(str_idx_s("d2"), &mut data);
                data.push(0x1c);
                encode_uleb128(meta.d2.len() as u32, &mut data);
                for s in &meta.d2 {
                    write_val_str(&mut data, str_idx_s(s));
                }
                if let Some(xs) = &meta.xs {
                    encode_uleb128(str_idx_s("xs"), &mut data);
                    write_val_str(&mut data, str_idx_s(xs));
                }
                ann_items.push((ty_i, item_off));
            }
            if c.anonymous_inner_class || c.named_inner_class.is_some() {
                align4(&mut data);
                let item_off = (data_base + data.len()) as u32;
                data.push(2); // VISIBILITY_SYSTEM
                let ty_i = type_idx("Ldalvik/annotation/InnerClass;");
                encode_uleb128(ty_i, &mut data);
                encode_uleb128(2, &mut data);
                encode_uleb128(str_idx_s("accessFlags"), &mut data);
                write_val_int(&mut data, c.access as i32);
                encode_uleb128(str_idx_s("name"), &mut data);
                if let Some(nm) = &c.named_inner_class {
                    write_val_str(&mut data, str_idx_s(nm));
                } else {
                    data.push(0x1e); // VALUE_NULL
                }
                ann_items.push((ty_i, item_off));
            }
            if ann_items.is_empty() {
                class_ann_offs.push(0u32);
            } else {
                ann_items.sort_by_key(|&(t, _)| t);
                align4(&mut data);
                let set_off = (data_base + data.len()) as u32;
                data.extend((ann_items.len() as u32).to_le_bytes());
                for (_, off) in ann_items {
                    data.extend(off.to_le_bytes());
                }
                let dir_off = (data_base + data.len()) as u32;
                data.extend(set_off.to_le_bytes());
                data.extend([0u8; 12]);
                class_ann_offs.push(dir_off);
            }

            if c.fields.is_empty() && c.methods.is_empty() {
                class_data_offs.push(0u32);
                continue;
            }
            let mut static_fields: Vec<(u32, u32)> = Vec::new();
            let mut inst_fields: Vec<(u32, u32)> = Vec::new();
            for f in &c.fields {
                let fid = field_idx(&c.desc, &f.name, &f.ty);
                if f.access & 0x0008 != 0 {
                    static_fields.push((fid, f.access));
                } else {
                    inst_fields.push((fid, f.access));
                }
            }
            static_fields.sort_by_key(|&(id, _)| id);
            inst_fields.sort_by_key(|&(id, _)| id);

            let mut direct_methods: Vec<(u32, u32, u32)> = Vec::new();
            let mut virtual_methods: Vec<(u32, u32, u32)> = Vec::new();
            for m in &c.methods {
                let mid = method_idx(&c.desc, &m.name, &m.proto.0, &m.proto.1);
                let code_off = if m.insns.is_empty() {
                    0u32
                } else {
                    align4(&mut data);
                    let off = (data_base + data.len()) as u32;
                    let mut words = m.insns.clone();
                    for (pos, patch) in &m.patches {
                        let val = match patch {
                            DexPatch::Type(t) => type_idx(t),
                            DexPatch::Field(fc, fnm, ft) => field_idx(fc, fnm, ft),
                            DexPatch::Method(mc, mn, mr, mps) => method_idx(mc, mn, mr, mps),
                        };
                        words[*pos] = val as u16;
                    }
                    data.extend(m.registers.to_le_bytes());
                    data.extend(m.ins.to_le_bytes());
                    data.extend(m.outs.to_le_bytes());
                    data.extend(0u16.to_le_bytes());
                    data.extend(0u32.to_le_bytes());
                    data.extend((words.len() as u32).to_le_bytes());
                    for w in words {
                        data.extend(w.to_le_bytes());
                    }
                    off
                };
                let is_direct = (m.access & 0x000a) != 0 || (m.access & 0x10000) != 0;
                if is_direct {
                    direct_methods.push((mid, m.access, code_off));
                } else {
                    virtual_methods.push((mid, m.access, code_off));
                }
            }
            direct_methods.sort_by_key(|&(id, _, _)| id);
            virtual_methods.sort_by_key(|&(id, _, _)| id);

            let cd_off = (data_base + data.len()) as u32;
            encode_uleb128(static_fields.len() as u32, &mut data);
            encode_uleb128(inst_fields.len() as u32, &mut data);
            encode_uleb128(direct_methods.len() as u32, &mut data);
            encode_uleb128(virtual_methods.len() as u32, &mut data);
            let mut prev = 0u32;
            for (fid, acc) in static_fields {
                encode_uleb128(fid - prev, &mut data);
                encode_uleb128(acc, &mut data);
                prev = fid;
            }
            prev = 0;
            for (fid, acc) in inst_fields {
                encode_uleb128(fid - prev, &mut data);
                encode_uleb128(acc, &mut data);
                prev = fid;
            }
            prev = 0;
            for (mid, acc, coff) in direct_methods {
                encode_uleb128(mid - prev, &mut data);
                encode_uleb128(acc, &mut data);
                encode_uleb128(coff, &mut data);
                prev = mid;
            }
            prev = 0;
            for (mid, acc, coff) in virtual_methods {
                encode_uleb128(mid - prev, &mut data);
                encode_uleb128(acc, &mut data);
                encode_uleb128(coff, &mut data);
                prev = mid;
            }
            class_data_offs.push(cd_off);
        }

        align4(&mut data);
        let map_off = (data_base + data.len()) as u32;
        let mut map: Vec<(u16, usize, usize)> = vec![(0x0000, 1, 0)];
        if !string_list.is_empty() {
            map.push((0x0001, string_list.len(), string_ids_off));
        }
        if !type_list.is_empty() {
            map.push((0x0002, type_list.len(), type_ids_off));
        }
        if !proto_list.is_empty() {
            map.push((0x0003, proto_list.len(), proto_ids_off));
        }
        if !field_list.is_empty() {
            map.push((0x0004, field_list.len(), field_ids_off));
        }
        if !method_list.is_empty() {
            map.push((0x0005, method_list.len(), method_ids_off));
        }
        if !self.classes.is_empty() {
            map.push((0x0006, self.classes.len(), class_defs_off));
        }
        map.push((0x1000, 1, map_off as usize));
        data.extend((map.len() as u32).to_le_bytes());
        for (kind, count, at) in map {
            data.extend(kind.to_le_bytes());
            data.extend([0u8, 0]);
            data.extend((count as u32).to_le_bytes());
            data.extend((at as u32).to_le_bytes());
        }

        let mut out = vec![0u8; data_base];
        let u32_at = |buf: &mut [u8], at: usize, v: u32| {
            buf[at..at + 4].copy_from_slice(&v.to_le_bytes());
        };
        let u16_at = |buf: &mut [u8], at: usize, v: u16| {
            buf[at..at + 2].copy_from_slice(&v.to_le_bytes());
        };
        out[..8].copy_from_slice(b"dex\n035\0");
        u32_at(&mut out, 32, (data_base + data.len()) as u32);
        u32_at(&mut out, 36, 0x70);
        u32_at(&mut out, 40, 0x1234_5678);
        u32_at(&mut out, 52, map_off);
        u32_at(&mut out, 56, string_list.len() as u32);
        u32_at(&mut out, 60, string_ids_off as u32);
        u32_at(&mut out, 64, type_list.len() as u32);
        u32_at(&mut out, 68, type_ids_off as u32);
        u32_at(&mut out, 72, proto_list.len() as u32);
        u32_at(
            &mut out,
            76,
            if proto_list.is_empty() {
                0
            } else {
                proto_ids_off as u32
            },
        );
        u32_at(&mut out, 80, field_list.len() as u32);
        u32_at(
            &mut out,
            84,
            if field_list.is_empty() {
                0
            } else {
                field_ids_off as u32
            },
        );
        u32_at(&mut out, 88, method_list.len() as u32);
        u32_at(
            &mut out,
            92,
            if method_list.is_empty() {
                0
            } else {
                method_ids_off as u32
            },
        );
        u32_at(&mut out, 96, self.classes.len() as u32);
        u32_at(&mut out, 100, class_defs_off as u32);
        u32_at(&mut out, 104, data.len() as u32);
        u32_at(&mut out, 108, data_base as u32);

        for (i, &off) in string_offs.iter().enumerate() {
            u32_at(&mut out, string_ids_off + 4 * i, off);
        }
        for (i, t) in type_list.iter().enumerate() {
            u32_at(&mut out, type_ids_off + 4 * i, str_idx_s(t));
        }
        for (i, ((ret, ps), &poff)) in proto_list.iter().zip(&proto_param_offs).enumerate() {
            let at = proto_ids_off + 12 * i;
            u32_at(&mut out, at, str_idx_s(&shorty_of(ret, ps)));
            u32_at(&mut out, at + 4, type_idx(ret));
            u32_at(&mut out, at + 8, poff);
        }
        for (i, (c, n, t)) in field_list.iter().enumerate() {
            let at = field_ids_off + 8 * i;
            u16_at(&mut out, at, type_idx(c) as u16);
            u16_at(&mut out, at + 2, type_idx(t) as u16);
            u32_at(&mut out, at + 4, str_idx_s(n));
        }
        for (i, (c, n, r, ps)) in method_list.iter().enumerate() {
            let at = method_ids_off + 8 * i;
            u16_at(&mut out, at, type_idx(c) as u16);
            u16_at(&mut out, at + 2, proto_idx(r, ps) as u16);
            u32_at(&mut out, at + 4, str_idx_s(n));
        }
        for (i, (((c, &iface_off), &ann_off), &cd_off)) in self
            .classes
            .iter()
            .zip(&class_iface_offs)
            .zip(&class_ann_offs)
            .zip(&class_data_offs)
            .enumerate()
        {
            let at = class_defs_off + 32 * i;
            u32_at(&mut out, at, type_idx(&c.desc));
            u32_at(&mut out, at + 4, c.access);
            u32_at(
                &mut out,
                at + 8,
                c.super_desc.as_deref().map_or(u32::MAX, type_idx),
            );
            u32_at(&mut out, at + 12, iface_off);
            u32_at(
                &mut out,
                at + 16,
                c.source_file.as_deref().map_or(u32::MAX, str_idx_s),
            );
            u32_at(&mut out, at + 20, ann_off);
            u32_at(&mut out, at + 24, cd_off);
            u32_at(&mut out, at + 28, 0);
        }

        out.extend(data);
        let checksum = adler32(&out[12..]);
        u32_at(&mut out, 8, checksum);
        out
    }
}

fn d2_string_table(count: i32) -> Pb {
    Pb::default().msg(
        PbStringTableTypes::RECORD,
        &Pb::default().int(PbStringTableRecord::RANGE, count),
    )
}

fn class_meta(name: &str, flags: i32) -> MiniMeta {
    let st = d2_string_table(1);
    let cls = Pb::default()
        .int(PbClass::FLAGS, flags)
        .int(PbClass::FQ_NAME, 0);
    MiniMeta {
        kind: 1,
        d1: vec![st.jvm_d1(&cls)],
        d2: vec![name.to_owned()],
        xs: None,
    }
}

fn synthetic_meta() -> MiniMeta {
    MiniMeta {
        kind: 3,
        d1: Vec::new(),
        d2: Vec::new(),
        xs: None,
    }
}

fn empty_part_meta(facade: &str) -> MiniMeta {
    let st = d2_string_table(0);
    let pkg = Pb::default();
    MiniMeta {
        kind: 5,
        d1: vec![st.jvm_d1(&pkg)],
        d2: Vec::new(),
        xs: Some(facade.to_owned()),
    }
}

fn facade_meta(parts: &[&str]) -> MiniMeta {
    MiniMeta {
        kind: 4,
        d1: parts.iter().map(|s| s.encode_utf16().collect()).collect(),
        d2: Vec::new(),
        xs: None,
    }
}

fn run_mini_dex_with_fw<R>(
    bytes: &[u8],
    fw: Option<&ClassSet>,
    f: impl FnOnce(&Program<'_>) -> R,
) -> R {
    let dex = Dex::open(bytes).expect("open crafted dex");
    let mut program = Program::new();
    if let Some(set) = fw {
        program.set_framework(set).expect("set_framework");
    }
    program
        .add_dex("classes.dex", dex, Role::Primary)
        .expect("add_dex");
    program.finish().expect("finish");
    program.build_xrefs();
    f(&program)
}

fn build_test_framework() -> ClassSet {
    let mut b = ClassSetBuilder::new();
    b.set_label("k4g-test");
    b.add(ClassRecord {
        descriptor: "Ljava/lang/Runnable;".into(),
        access: 0x0601, // public interface abstract
        superclass: Some("Ljava/lang/Object;".into()),
        methods: vec![MethodRecord {
            name: "run".into(),
            descriptor: "()V".into(),
            access: 0x0401, // public abstract
            ..MethodRecord::default()
        }],
        ..ClassRecord::default()
    })
    .unwrap();
    // Comparator redeclares `equals(Ljava/lang/Object;)Z` abstractly — must still be SAM!
    b.add(ClassRecord {
        descriptor: "Ljava/util/Comparator;".into(),
        access: 0x0601,
        superclass: Some("Ljava/lang/Object;".into()),
        methods: vec![
            MethodRecord {
                name: "compare".into(),
                descriptor: "(Ljava/lang/Object;Ljava/lang/Object;)I".into(),
                access: 0x0401,
                ..MethodRecord::default()
            },
            MethodRecord {
                name: "equals".into(),
                descriptor: "(Ljava/lang/Object;)Z".into(),
                access: 0x0401,
                ..MethodRecord::default()
            },
        ],
        ..ClassRecord::default()
    })
    .unwrap();
    // Two non-Object abstract methods -> NOT a SAM interface!
    b.add(ClassRecord {
        descriptor: "Ljava/lang/TwoAbstract;".into(),
        access: 0x0601,
        superclass: Some("Ljava/lang/Object;".into()),
        methods: vec![
            MethodRecord {
                name: "first".into(),
                descriptor: "()V".into(),
                access: 0x0401,
                ..MethodRecord::default()
            },
            MethodRecord {
                name: "second".into(),
                descriptor: "()V".into(),
                access: 0x0401,
                ..MethodRecord::default()
            },
        ],
        ..ClassRecord::default()
    })
    .unwrap();
    ClassSet::from_bytes(b.build().unwrap()).unwrap()
}

// ---------------------------------------------------------------------------
// Fix 1: Framework SAM interfaces & R8 bridge-renamed impl methods
// ---------------------------------------------------------------------------

#[test]
fn fix1_framework_sam_and_r8_bridge_lambda_shape() {
    let fw = build_test_framework();
    let mut dex = MiniDex::default();

    // Unit 1: `Lt/OuterRun;` with R8-stripped Runnable lambda `Lt/OuterRun$a;` (no ACC_SYNTHETIC
    // on class, synthetic final capture field, package-private `<init>`).
    dex.classes.push(MiniClass {
        desc: "Lt/OuterRun;".into(),
        meta: Some(class_meta("t/OuterRun", 6)),
        ..MiniClass::default()
    });
    dex.classes.push(MiniClass {
        desc: "Lt/OuterRun$a;".into(),
        interfaces: vec!["Ljava/lang/Runnable;".into()],
        access: 0x0010, // final (no ACC_SYNTHETIC)
        fields: vec![MiniField {
            name: "a".into(),
            ty: "I".into(),
            access: 0x1010, // synthetic final
        }],
        methods: vec![
            MiniMethod {
                name: "<init>".into(),
                proto: ("V".into(), vec!["I".into()]),
                access: 0x10000, // package-private constructor
                registers: 2,
                ins: 2,
                outs: 0,
                insns: vec![0x000e],
                patches: Vec::new(),
            },
            MiniMethod {
                name: "run".into(),
                proto: ("V".into(), Vec::new()),
                access: 0x0011,
                registers: 1,
                ins: 1,
                outs: 0,
                insns: vec![0x000e],
                patches: Vec::new(),
            },
        ],
        ..MiniClass::default()
    });

    // Unit 2: `Lt/OuterCmp;` with `k = 3` Comparator singleton `Lt/OuterCmp$a;` whose bridge
    // `compare(Object, Object)I` calls R8-renamed `c(String, String)I`.
    dex.classes.push(MiniClass {
        desc: "Lt/OuterCmp;".into(),
        meta: Some(class_meta("t/OuterCmp", 6)),
        ..MiniClass::default()
    });
    dex.classes.push(MiniClass {
        desc: "Lt/OuterCmp$a;".into(),
        interfaces: vec!["Ljava/util/Comparator;".into()],
        access: 0x0010,
        meta: Some(synthetic_meta()),
        fields: vec![MiniField {
            name: "a".into(),
            ty: "Lt/OuterCmp$a;".into(),
            access: 0x0019, // public static final
        }],
        methods: vec![
            MiniMethod {
                name: "<clinit>".into(),
                proto: ("V".into(), Vec::new()),
                access: 0x10008,
                registers: 1,
                ins: 0,
                outs: 0,
                insns: vec![0x000e],
                patches: Vec::new(),
            },
            MiniMethod {
                name: "<init>".into(),
                proto: ("V".into(), Vec::new()),
                access: 0x10000,
                registers: 1,
                ins: 1,
                outs: 0,
                insns: vec![0x000e],
                patches: Vec::new(),
            },
            MiniMethod {
                name: "compare".into(),
                proto: (
                    "I".into(),
                    vec!["Ljava/lang/Object;".into(), "Ljava/lang/Object;".into()],
                ),
                access: 0x1041, // public bridge synthetic
                registers: 4,
                ins: 3,
                outs: 3,
                // invoke-virtual {v1, v2, v3}, Lt/OuterCmp$a;->c(Ljava/lang/String;Ljava/lang/String;)I
                // move-result v0; return v0
                insns: vec![0x306e, 0x0000, 0x0321, 0x000a, 0x000f],
                patches: vec![(
                    1,
                    DexPatch::Method(
                        "Lt/OuterCmp$a;".into(),
                        "c".into(),
                        "I".into(),
                        vec!["Ljava/lang/String;".into(), "Ljava/lang/String;".into()],
                    ),
                )],
            },
            MiniMethod {
                name: "c".into(),
                proto: (
                    "I".into(),
                    vec!["Ljava/lang/String;".into(), "Ljava/lang/String;".into()],
                ),
                access: 0x0011,
                registers: 3,
                ins: 3,
                outs: 0,
                // const/4 v0, 0; return v0
                insns: vec![0x0012, 0x000f],
                patches: Vec::new(),
            },
        ],
        ..MiniClass::default()
    });

    // Unit 3: `Lt/OuterNonSam;` with a class implementing 2-abstract framework interface
    // `Ljava/lang/TwoAbstract;` -> must NOT match `object_class_lambdas` and must fail K1!
    dex.classes.push(MiniClass {
        desc: "Lt/OuterNonSam;".into(),
        meta: Some(class_meta("t/OuterNonSam", 6)),
        ..MiniClass::default()
    });
    dex.classes.push(MiniClass {
        desc: "Lt/OuterNonSam$a;".into(),
        interfaces: vec!["Ljava/lang/TwoAbstract;".into()],
        access: 0x0010,
        meta: Some(synthetic_meta()),
        methods: vec![
            MiniMethod {
                name: "<init>".into(),
                proto: ("V".into(), Vec::new()),
                access: 0x10000,
                registers: 1,
                ins: 1,
                outs: 0,
                insns: vec![0x000e],
                patches: Vec::new(),
            },
            MiniMethod {
                name: "first".into(),
                proto: ("V".into(), Vec::new()),
                access: 0x0011,
                registers: 1,
                ins: 1,
                outs: 0,
                insns: vec![0x000e],
                patches: Vec::new(),
            },
            MiniMethod {
                name: "second".into(),
                proto: ("V".into(), Vec::new()),
                access: 0x0011,
                registers: 1,
                ins: 1,
                outs: 0,
                insns: vec![0x000e],
                patches: Vec::new(),
            },
        ],
        ..MiniClass::default()
    });

    // Unit 4: Top-level `k = 3` singleton `Lt/TopSingle;` implementing `Runnable` with `static a`:
    // `ClassLambdaPass` never folds `unit.top()`, so `check_kotlin_form` must NOT exempt it.
    dex.classes.push(MiniClass {
        desc: "Lt/TopSingle;".into(),
        interfaces: vec!["Ljava/lang/Runnable;".into()],
        access: 0x0011,
        meta: Some(synthetic_meta()),
        fields: vec![MiniField {
            name: "a".into(),
            ty: "Lt/TopSingle;".into(),
            access: 0x0019,
        }],
        methods: vec![
            MiniMethod {
                name: "<clinit>".into(),
                proto: ("V".into(), Vec::new()),
                access: 0x10008,
                registers: 1,
                ins: 0,
                outs: 0,
                insns: vec![0x000e],
                patches: Vec::new(),
            },
            MiniMethod {
                name: "<init>".into(),
                proto: ("V".into(), Vec::new()),
                access: 0x10001,
                registers: 1,
                ins: 1,
                outs: 0,
                insns: vec![0x000e],
                patches: Vec::new(),
            },
            MiniMethod {
                name: "run".into(),
                proto: ("V".into(), Vec::new()),
                access: 0x0011,
                registers: 1,
                ins: 1,
                outs: 0,
                insns: vec![0x000e],
                patches: Vec::new(),
            },
        ],
        ..MiniClass::default()
    });

    let bytes = dex.build();
    run_mini_dex_with_fw(&bytes, Some(&fw), |program| {
        let unit_plan = plan_util::build_units(program);
        let opts = KotlinOptions::default();
        let mut fuel = Fuel::new(opts.budgets.plan);
        let lift = |m| plan_util::lift_method(program, m);
        let kp = plan(program, &opts, &lift, &mut fuel);
        let ku = languages(&kp, program, unit_plan.units(), None, &lift, &mut fuel);

        let cid = |d: &str| {
            let t = program.symbols().lookup_type(d).unwrap();
            program.class_id(t).unwrap()
        };

        let run_a = cid("Lt/OuterRun$a;");
        assert!(kp.facts().object_class_lambdas().contains(&run_a));
        assert!(!kp.facts().d8_lambdas().contains(&run_a));
        assert!(ku.is_kotlin_unit(unit_plan.unit_of(cid("Lt/OuterRun;")).unwrap()));

        let cmp_a = cid("Lt/OuterCmp$a;");
        assert!(kp.facts().object_class_lambdas().contains(&cmp_a));
        assert!(!kp.facts().d8_lambdas().contains(&cmp_a));
        assert!(ku.is_kotlin_unit(unit_plan.unit_of(cid("Lt/OuterCmp;")).unwrap()));

        let non_sam = cid("Lt/OuterNonSam$a;");
        assert!(!kp.facts().object_class_lambdas().contains(&non_sam));
        assert!(!ku.is_kotlin_unit(unit_plan.unit_of(cid("Lt/OuterNonSam;")).unwrap()));

        let top_single = cid("Lt/TopSingle;");
        assert!(kp.facts().object_class_lambdas().contains(&top_single));
        let top_lang = ku
            .language(unit_plan.unit_of(top_single).unwrap())
            .expect("candidate");
        assert!(
            !top_lang.kotlin,
            "top-level singleton lambda must not bypass check_kotlin_form"
        );
    });
}

// ---------------------------------------------------------------------------
// Fix 2a: Single-site anonymous class exemption
// ---------------------------------------------------------------------------

#[test]
fn fix2a_single_site_anonymous_class_exemption() {
    let mut dex = MiniDex::default();

    // Unit 1: `Lt/SingleAnon;` allocates `Lt/SingleAnon$1;` at 1 site inside the unit;
    // `Lt/SingleAnon$1;` has anonymous `InnerClass`, package-private `<init>(I)V` and
    // package-private final capture field `cap:I`, and no statics -> stays Kotlin!
    dex.classes.push(MiniClass {
        desc: "Lt/SingleAnon;".into(),
        meta: Some(class_meta("t/SingleAnon", 6)),
        methods: vec![MiniMethod {
            name: "make".into(),
            proto: ("Ljava/lang/Object;".into(), vec!["I".into()]),
            access: 0x0001,
            registers: 3,
            ins: 2,
            outs: 2,
            // new-instance v0, Lt/SingleAnon$1;
            // invoke-direct {v0, v2}, Lt/SingleAnon$1;-><init>(I)V
            // return-object v0
            insns: vec![0x0022, 0x0000, 0x2070, 0x0000, 0x0020, 0x0011],
            patches: vec![
                (1, DexPatch::Type("Lt/SingleAnon$1;".into())),
                (
                    3,
                    DexPatch::Method(
                        "Lt/SingleAnon$1;".into(),
                        "<init>".into(),
                        "V".into(),
                        vec!["I".into()],
                    ),
                ),
            ],
        }],
        ..MiniClass::default()
    });
    dex.classes.push(MiniClass {
        desc: "Lt/SingleAnon$1;".into(),
        access: 0x0010,
        anonymous_inner_class: true,
        fields: vec![MiniField {
            name: "cap".into(),
            ty: "I".into(),
            access: 0x0010, // package-private final
        }],
        methods: vec![MiniMethod {
            name: "<init>".into(),
            proto: ("V".into(), vec!["I".into()]),
            access: 0x10000, // package-private constructor
            registers: 2,
            ins: 2,
            outs: 0,
            insns: vec![0x000e],
            patches: Vec::new(),
        }],
        ..MiniClass::default()
    });

    // Unit 2: `Lt/TwoSiteAnon;` allocates `Lt/TwoSiteAnon$1;` at 2 sites -> must STILL refuse!
    dex.classes.push(MiniClass {
        desc: "Lt/TwoSiteAnon;".into(),
        meta: Some(class_meta("t/TwoSiteAnon", 6)),
        methods: vec![MiniMethod {
            name: "makeTwice".into(),
            proto: ("V".into(), Vec::new()),
            access: 0x0001,
            registers: 2,
            ins: 1,
            outs: 1,
            // new-instance v0; invoke-direct {v0}; new-instance v0; invoke-direct {v0}; return-void
            insns: vec![
                0x0022, 0x0000, 0x1070, 0x0000, 0x0000, 0x0022, 0x0000, 0x1070, 0x0000, 0x0000,
                0x000e,
            ],
            patches: vec![
                (1, DexPatch::Type("Lt/TwoSiteAnon$1;".into())),
                (
                    3,
                    DexPatch::Method(
                        "Lt/TwoSiteAnon$1;".into(),
                        "<init>".into(),
                        "V".into(),
                        vec![],
                    ),
                ),
                (6, DexPatch::Type("Lt/TwoSiteAnon$1;".into())),
                (
                    8,
                    DexPatch::Method(
                        "Lt/TwoSiteAnon$1;".into(),
                        "<init>".into(),
                        "V".into(),
                        vec![],
                    ),
                ),
            ],
        }],
        ..MiniClass::default()
    });
    dex.classes.push(MiniClass {
        desc: "Lt/TwoSiteAnon$1;".into(),
        access: 0x0010,
        anonymous_inner_class: true,
        methods: vec![MiniMethod {
            name: "<init>".into(),
            proto: ("V".into(), Vec::new()),
            access: 0x10000,
            registers: 1,
            ins: 1,
            outs: 0,
            insns: vec![0x000e],
            patches: Vec::new(),
        }],
        ..MiniClass::default()
    });

    let bytes = dex.build();
    run_mini_dex_with_fw(&bytes, None, |program| {
        let unit_plan = plan_util::build_units(program);
        let opts = KotlinOptions::default();
        let mut fuel = Fuel::new(opts.budgets.plan);
        let lift = |m| plan_util::lift_method(program, m);
        let kp = plan(program, &opts, &lift, &mut fuel);
        let ku = languages(&kp, program, unit_plan.units(), None, &lift, &mut fuel);

        let cid = |d: &str| {
            program
                .class_id(program.symbols().lookup_type(d).unwrap())
                .unwrap()
        };
        let u1 = unit_plan.unit_of(cid("Lt/SingleAnon;")).unwrap();
        assert!(
            ku.is_kotlin_unit(u1),
            "single-site anonymous class should keep unit Kotlin: {:?}",
            ku.language(u1)
        );

        let u2 = unit_plan.unit_of(cid("Lt/TwoSiteAnon;")).unwrap();
        assert!(
            !ku.is_kotlin_unit(u2),
            "two-site anonymous class with package-private <init> must remain Java"
        );
    });
}

// ---------------------------------------------------------------------------
// Fix 2b: R8-widened `object` `<init>()V` and R8-stripped `$WhenMappings`
// ---------------------------------------------------------------------------

#[test]
fn fix2b_r8_relaxed_object_and_stripped_when_mappings() {
    let mut dex = MiniDex::default();
    dex.extra_types.push("[I".into());
    dex.extra_types.push("Lt/MyEnum;".into());

    // Unit 1: Kotlin outer `Lt/ObjHost;` with metadata-less nested `Lt/ObjHost$Inst;` whose
    // `<init>()V` was widened to package-private by R8 `-allowaccessmodification`, called ONLY
    // from `<clinit>`, and `INSTANCE` written ONLY in `<clinit>`.
    dex.classes.push(MiniClass {
        desc: "Lt/ObjHost;".into(),
        meta: Some(class_meta("t/ObjHost", 6)),
        ..MiniClass::default()
    });
    dex.classes.push(MiniClass {
        desc: "Lt/ObjHost$Inst;".into(),
        access: 0x0011,
        fields: vec![MiniField {
            name: "a".into(),
            ty: "Lt/ObjHost$Inst;".into(),
            access: 0x0019,
        }],
        methods: vec![
            MiniMethod {
                name: "<clinit>".into(),
                proto: ("V".into(), Vec::new()),
                access: 0x10008,
                registers: 1,
                ins: 0,
                outs: 1,
                // new-instance v0, Lt/ObjHost$Inst;
                // invoke-direct {v0}, Lt/ObjHost$Inst;-><init>()V
                // sput-object v0, Lt/ObjHost$Inst;->a:Lt/ObjHost$Inst;
                // return-void
                insns: vec![
                    0x0022, 0x0000, 0x1070, 0x0000, 0x0000, 0x0069, 0x0000, 0x000e,
                ],
                patches: vec![
                    (1, DexPatch::Type("Lt/ObjHost$Inst;".into())),
                    (
                        3,
                        DexPatch::Method(
                            "Lt/ObjHost$Inst;".into(),
                            "<init>".into(),
                            "V".into(),
                            vec![],
                        ),
                    ),
                    (
                        6,
                        DexPatch::Field(
                            "Lt/ObjHost$Inst;".into(),
                            "a".into(),
                            "Lt/ObjHost$Inst;".into(),
                        ),
                    ),
                ],
            },
            MiniMethod {
                name: "<init>".into(),
                proto: ("V".into(), Vec::new()),
                access: 0x10000, // package-private (R8 widened from private)
                registers: 1,
                ins: 1,
                outs: 0,
                insns: vec![0x000e],
                patches: Vec::new(),
            },
        ],
        ..MiniClass::default()
    });

    // Unit 2: Kotlin outer `Lt/WhenHost;` with R8-stripped `$WhenMappings` (`Lt/WhenHost$a;`,
    // no `@Metadata`, no `ACC_SYNTHETIC`, `final`, only `static final [I` field written only in
    // `<clinit>` which calls `ordinal()I`).
    dex.classes.push(MiniClass {
        desc: "Lt/WhenHost;".into(),
        meta: Some(class_meta("t/WhenHost", 6)),
        ..MiniClass::default()
    });
    dex.classes.push(MiniClass {
        desc: "Lt/WhenHost$a;".into(),
        access: 0x0011, // final, NO ACC_SYNTHETIC
        fields: vec![MiniField {
            name: "a".into(),
            ty: "[I".into(),
            access: 0x0019, // public static final (NO ACC_SYNTHETIC)
        }],
        methods: vec![MiniMethod {
            name: "<clinit>".into(),
            proto: ("V".into(), Vec::new()),
            access: 0x10008,
            registers: 2,
            ins: 0,
            outs: 1,
            // const/4 v0, 0
            // invoke-virtual {v0}, Lt/MyEnum;->ordinal()I
            // sput-object v0, Lt/WhenHost$a;->a:[I
            // return-void
            insns: vec![0x0012, 0x106e, 0x0000, 0x0000, 0x0069, 0x0000, 0x000e],
            patches: vec![
                (
                    2,
                    DexPatch::Method("Lt/MyEnum;".into(), "ordinal".into(), "I".into(), vec![]),
                ),
                (
                    5,
                    DexPatch::Field("Lt/WhenHost$a;".into(), "a".into(), "[I".into()),
                ),
            ],
        }],
        ..MiniClass::default()
    });

    let bytes = dex.build();
    run_mini_dex_with_fw(&bytes, None, |program| {
        let unit_plan = plan_util::build_units(program);
        let opts = KotlinOptions::default();
        let mut fuel = Fuel::new(opts.budgets.plan);
        let lift = |m| plan_util::lift_method(program, m);
        let kp = plan(program, &opts, &lift, &mut fuel);
        let ku = languages(&kp, program, unit_plan.units(), None, &lift, &mut fuel);

        let cid = |d: &str| {
            program
                .class_id(program.symbols().lookup_type(d).unwrap())
                .unwrap()
        };
        let inst_cid = cid("Lt/ObjHost$Inst;");
        assert!(
            kp.facts().objects().contains(&inst_cid),
            "R8-widened object with <init> called only from <clinit> must be recognized"
        );
        assert!(ku.is_kotlin_unit(unit_plan.unit_of(cid("Lt/ObjHost;")).unwrap()));

        let wm_cid = cid("Lt/WhenHost$a;");
        let mc = kp
            .facts()
            .mapping_classes()
            .get(&wm_cid)
            .expect("R8-stripped $WhenMappings must be recognized");
        assert!(
            !mc.has_metadata,
            "metadata-less $WhenMappings must keep has_metadata == false to preserve K01 census"
        );
        assert!(ku.is_kotlin_unit(unit_plan.unit_of(cid("Lt/WhenHost;")).unwrap()));
    });
}

// ---------------------------------------------------------------------------
// Fix 2c: `const_super_delegation` with `sget-object` and `const-class`
// ---------------------------------------------------------------------------

#[test]
fn fix2c_const_super_delegation_sget_and_const_class() {
    let mut dex = MiniDex::default();
    dex.extra_types.push("Ljava/lang/Class;".into());

    // Superclass `Lt/Base;` with `<init>(Lt/Tag;Ljava/lang/Class;)V`
    dex.classes.push(MiniClass {
        desc: "Lt/Tag;".into(),
        meta: Some(class_meta("t/Tag", 6)),
        fields: vec![MiniField {
            name: "A".into(),
            ty: "Lt/Tag;".into(),
            access: 0x0019,
        }],
        ..MiniClass::default()
    });
    dex.classes.push(MiniClass {
        desc: "Lt/Base;".into(),
        access: 0x0001,
        meta: Some(class_meta("t/Base", 6)),
        methods: vec![MiniMethod {
            name: "<init>".into(),
            proto: (
                "V".into(),
                vec!["Lt/Tag;".into(), "Ljava/lang/Class;".into()],
            ),
            access: 0x10001,
            registers: 3,
            ins: 3,
            outs: 0,
            insns: vec![0x000e],
            patches: Vec::new(),
        }],
        ..MiniClass::default()
    });

    // Kotlin `object Lt/SubObj; : Lt/Base;(Tag.A, Tag::class.java)`
    // Class flags for Kotlin `object`: visibility=public (6) | kind=OBJECT (5 << 6)
    let obj_flags = 6 | (5 << 6);
    dex.classes.push(MiniClass {
        desc: "Lt/SubObj;".into(),
        super_desc: Some("Lt/Base;".into()),
        access: 0x0011,
        meta: Some(class_meta("t/SubObj", obj_flags)),
        fields: vec![MiniField {
            name: "INSTANCE".into(),
            ty: "Lt/SubObj;".into(),
            access: 0x0019,
        }],
        methods: vec![
            MiniMethod {
                name: "<clinit>".into(),
                proto: ("V".into(), Vec::new()),
                access: 0x10008,
                registers: 1,
                ins: 0,
                outs: 1,
                insns: vec![
                    0x0022, 0x0000, 0x1070, 0x0000, 0x0000, 0x0069, 0x0000, 0x000e,
                ],
                patches: vec![
                    (1, DexPatch::Type("Lt/SubObj;".into())),
                    (
                        3,
                        DexPatch::Method("Lt/SubObj;".into(), "<init>".into(), "V".into(), vec![]),
                    ),
                    (
                        6,
                        DexPatch::Field(
                            "Lt/SubObj;".into(),
                            "INSTANCE".into(),
                            "Lt/SubObj;".into(),
                        ),
                    ),
                ],
            },
            MiniMethod {
                name: "<init>".into(),
                proto: ("V".into(), Vec::new()),
                access: 0x10002, // private constructor
                registers: 3,
                ins: 1,
                outs: 3,
                // sget-object v0, Lt/Tag;->A:Lt/Tag;
                // const-class v1, Lt/Tag;
                // invoke-direct {v2, v0, v1}, Lt/Base;-><init>(Lt/Tag;Ljava/lang/Class;)V
                // return-void
                insns: vec![
                    0x0062, 0x0000, 0x011c, 0x0000, 0x3070, 0x0000, 0x0102, 0x000e,
                ],
                patches: vec![
                    (
                        1,
                        DexPatch::Field("Lt/Tag;".into(), "A".into(), "Lt/Tag;".into()),
                    ),
                    (3, DexPatch::Type("Lt/Tag;".into())),
                    (
                        5,
                        DexPatch::Method(
                            "Lt/Base;".into(),
                            "<init>".into(),
                            "V".into(),
                            vec!["Lt/Tag;".into(), "Ljava/lang/Class;".into()],
                        ),
                    ),
                ],
            },
        ],
        ..MiniClass::default()
    });

    let bytes = dex.build();
    run_mini_dex_with_fw(&bytes, None, |program| {
        let unit_plan = plan_util::build_units(program);
        let opts = KotlinOptions::default();
        let mut fuel = Fuel::new(opts.budgets.plan);
        let lift = |m| plan_util::lift_method(program, m);
        let kp = plan(program, &opts, &lift, &mut fuel);
        let ku = languages(&kp, program, unit_plan.units(), None, &lift, &mut fuel);

        let cid = program
            .class_id(program.symbols().lookup_type("Lt/SubObj;").unwrap())
            .unwrap();
        let uid = unit_plan.unit_of(cid).unwrap();
        assert!(
            ku.is_kotlin_unit(uid),
            "object with sget-object + const-class super delegation must stay Kotlin: {:?}",
            ku.language(uid)
        );
    });
}

// ---------------------------------------------------------------------------
// Fix 2d: R8-repackaged multi-file facades & strict forwarder validation
// ---------------------------------------------------------------------------

#[test]
fn fix2d_multifile_facade_r8_repackaged_and_strict_forwarders() {
    let mut dex = MiniDex::default();

    // Case 1 (positive): R8 repackaged `k = 4` `Lp/Fac;` and `k = 5` `Lp/PartA;` into package `p`,
    // leaving stale `xs = "orig/pkg/FacKt"` on `Lp/PartA;`. `Lp/Fac;->a(String)String` directly
    // forwards its parameter to the exact same-name, same-proto `Lp/PartA;->a(String)String`.
    dex.classes.push(MiniClass {
        desc: "Lp/Fac;".into(),
        meta: Some(facade_meta(&["p/PartA"])),
        methods: vec![MiniMethod {
            name: "a".into(),
            proto: (
                "Ljava/lang/String;".into(),
                vec!["Ljava/lang/String;".into()],
            ),
            access: 0x0019,
            registers: 2,
            ins: 1,
            outs: 1,
            // invoke-static {v1}, Lp/PartA;->a(Ljava/lang/String;)Ljava/lang/String;
            // move-result-object v0
            // return-object v0
            insns: vec![0x1071, 0x0000, 0x0001, 0x000c, 0x0011],
            patches: vec![(
                1,
                DexPatch::Method(
                    "Lp/PartA;".into(),
                    "a".into(),
                    "Ljava/lang/String;".into(),
                    vec!["Ljava/lang/String;".into()],
                ),
            )],
        }],
        ..MiniClass::default()
    });
    dex.classes.push(MiniClass {
        desc: "Lp/PartA;".into(),
        meta: Some(empty_part_meta("orig/pkg/FacKt")),
        methods: vec![MiniMethod {
            name: "a".into(),
            proto: (
                "Ljava/lang/String;".into(),
                vec!["Ljava/lang/String;".into()],
            ),
            access: 0x0019,
            registers: 1,
            ins: 1,
            outs: 0,
            // return-object v0
            insns: vec![0x0011],
            patches: Vec::new(),
        }],
        ..MiniClass::default()
    });

    // Case 2 (negative): `k = 4` `Lp/CastFac;->a(Object)Object` does a `check-cast` and calls
    // renamed `Lp/PartA;->a(String)String` (different descriptor) -> must be refused!
    dex.classes.push(MiniClass {
        desc: "Lp/CastFac;".into(),
        meta: Some(facade_meta(&["p/PartA"])),
        methods: vec![MiniMethod {
            name: "a".into(),
            proto: (
                "Ljava/lang/Object;".into(),
                vec!["Ljava/lang/Object;".into()],
            ),
            access: 0x0019,
            registers: 2,
            ins: 1,
            outs: 1,
            // check-cast v1, Ljava/lang/String;
            // invoke-static {v1}, Lp/PartA;->a(Ljava/lang/String;)Ljava/lang/String;
            // move-result-object v0
            // return-object v0
            insns: vec![0x011f, 0x0000, 0x1071, 0x0000, 0x0001, 0x000c, 0x0011],
            patches: vec![
                (1, DexPatch::Type("Ljava/lang/String;".into())),
                (
                    3,
                    DexPatch::Method(
                        "Lp/PartA;".into(),
                        "a".into(),
                        "Ljava/lang/String;".into(),
                        vec!["Ljava/lang/String;".into()],
                    ),
                ),
            ],
        }],
        ..MiniClass::default()
    });

    // Case 3 (negative): self-referencing facade `Lp/SelfFac;` listing itself in `part_names`
    // and calling itself -> must be refused as non-forwarder!
    dex.classes.push(MiniClass {
        desc: "Lp/SelfFac;".into(),
        meta: Some(facade_meta(&["p/SelfFac"])),
        methods: vec![MiniMethod {
            name: "a".into(),
            proto: (
                "Ljava/lang/String;".into(),
                vec!["Ljava/lang/String;".into()],
            ),
            access: 0x0019,
            registers: 2,
            ins: 1,
            outs: 1,
            insns: vec![0x1071, 0x0000, 0x0001, 0x000c, 0x0011],
            patches: vec![(
                1,
                DexPatch::Method(
                    "Lp/SelfFac;".into(),
                    "a".into(),
                    "Ljava/lang/String;".into(),
                    vec!["Ljava/lang/String;".into()],
                ),
            )],
        }],
        ..MiniClass::default()
    });

    // Case 4 (negative): cyclic facades `Lp/CycA;` <-> `Lp/CycB;` listing each other -> must be
    // refused as non-forwarder!
    dex.classes.push(MiniClass {
        desc: "Lp/CycA;".into(),
        meta: Some(facade_meta(&["p/CycB"])),
        methods: vec![MiniMethod {
            name: "a".into(),
            proto: (
                "Ljava/lang/String;".into(),
                vec!["Ljava/lang/String;".into()],
            ),
            access: 0x0019,
            registers: 2,
            ins: 1,
            outs: 1,
            insns: vec![0x1071, 0x0000, 0x0001, 0x000c, 0x0011],
            patches: vec![(
                1,
                DexPatch::Method(
                    "Lp/CycB;".into(),
                    "a".into(),
                    "Ljava/lang/String;".into(),
                    vec!["Ljava/lang/String;".into()],
                ),
            )],
        }],
        ..MiniClass::default()
    });
    dex.classes.push(MiniClass {
        desc: "Lp/CycB;".into(),
        meta: Some(facade_meta(&["p/CycA"])),
        methods: vec![MiniMethod {
            name: "a".into(),
            proto: (
                "Ljava/lang/String;".into(),
                vec!["Ljava/lang/String;".into()],
            ),
            access: 0x0019,
            registers: 2,
            ins: 1,
            outs: 1,
            insns: vec![0x1071, 0x0000, 0x0001, 0x000c, 0x0011],
            patches: vec![(
                1,
                DexPatch::Method(
                    "Lp/CycA;".into(),
                    "a".into(),
                    "Ljava/lang/String;".into(),
                    vec!["Ljava/lang/String;".into()],
                ),
            )],
        }],
        ..MiniClass::default()
    });

    // Case 5 (negative): `Goto` cycle in facade forwarder `Lp/LoopFac;` -> must be refused!
    dex.classes.push(MiniClass {
        desc: "Lp/LoopFac;".into(),
        meta: Some(facade_meta(&["p/PartA"])),
        methods: vec![MiniMethod {
            name: "a".into(),
            proto: (
                "Ljava/lang/String;".into(),
                vec!["Ljava/lang/String;".into()],
            ),
            access: 0x0019,
            registers: 2,
            ins: 1,
            outs: 1,
            // goto/16 +0 (infinite self-loop); unreachable call + return
            insns: vec![0x0029, 0x0000, 0x1071, 0x0000, 0x0001, 0x000c, 0x0011],
            patches: vec![(
                3,
                DexPatch::Method(
                    "Lp/PartA;".into(),
                    "a".into(),
                    "Ljava/lang/String;".into(),
                    vec!["Ljava/lang/String;".into()],
                ),
            )],
        }],
        ..MiniClass::default()
    });

    // Case 6 (negative): `k = 4` `Lq1/SplitFac;` lists parts in TWO genuinely different DEX
    // packages (`Lq1/Part1;` and `Lq2/Part2;`) -> must STILL refuse with
    // `multi-file facade: parts in different packages`!
    dex.classes.push(MiniClass {
        desc: "Lq1/SplitFac;".into(),
        meta: Some(facade_meta(&["q1/Part1", "q2/Part2"])),
        ..MiniClass::default()
    });
    dex.classes.push(MiniClass {
        desc: "Lq1/Part1;".into(),
        meta: Some(empty_part_meta("q1/SplitFac")),
        ..MiniClass::default()
    });
    dex.classes.push(MiniClass {
        desc: "Lq2/Part2;".into(),
        meta: Some(empty_part_meta("q1/SplitFac")),
        ..MiniClass::default()
    });

    let bytes = dex.build();
    run_mini_dex_with_fw(&bytes, None, |program| {
        let unit_plan = plan_util::build_units(program);
        let opts = KotlinOptions::default();
        let mut fuel = Fuel::new(opts.budgets.plan);
        let lift = |m| plan_util::lift_method(program, m);
        let kp = plan(program, &opts, &lift, &mut fuel);
        let ku = languages(&kp, program, unit_plan.units(), None, &lift, &mut fuel);

        let cid = |d: &str| {
            program
                .class_id(program.symbols().lookup_type(d).unwrap())
                .unwrap()
        };
        let fac_u = unit_plan.unit_of(cid("Lp/Fac;")).unwrap();
        let part_u = unit_plan.unit_of(cid("Lp/PartA;")).unwrap();
        assert!(
            ku.is_kotlin_unit(fac_u),
            "R8-repackaged k=4 facade with exact forwarder must stay Kotlin: {:?}",
            ku.language(fac_u)
        );
        assert!(
            ku.is_kotlin_unit(part_u),
            "R8-repackaged k=5 part in same DEX package must stay Kotlin: {:?}",
            ku.language(part_u)
        );

        for bad in [
            "Lp/CastFac;",
            "Lp/SelfFac;",
            "Lp/CycA;",
            "Lp/CycB;",
            "Lp/LoopFac;",
        ] {
            let u = unit_plan.unit_of(cid(bad)).unwrap();
            let lang = ku.language(u).expect("candidate");
            assert!(
                !lang.kotlin
                    && lang
                        .reasons
                        .iter()
                        .any(|r| r.as_str() == "multi-file facade: non-forwarder method"),
                "{bad} must be refused as non-forwarder, got {:?}",
                lang.reasons
            );
        }

        let split_u = unit_plan.unit_of(cid("Lq1/SplitFac;")).unwrap();
        let split_lang = ku.language(split_u).expect("candidate");
        assert!(!split_lang.kotlin);
        assert!(
            split_lang
                .reasons
                .iter()
                .any(|r| r.as_str() == "multi-file facade: parts in different packages"),
            "genuinely split packages must be refused, got {:?}",
            split_lang.reasons
        );
    });
}

// ---------------------------------------------------------------------------
// Fix 3: Value-class `unbox-impl` in suspend-lambda `create()`
// ---------------------------------------------------------------------------

#[test]
fn fix3_value_class_unbox_impl_in_suspend_lambda_create() {
    // Load `kotlin-coroutinesx.dex` to verify standard suspend lambdas still invert, and also
    // test a crafted DEX with a `@JvmInline value class` whose R8-renamed `o()J` (`unbox-impl`)
    // is called inside `SuspendLambda.create(Object, Continuation)`.
    let mut dex = MiniDex::default();

    // Minimal coroutine runtime types so `RuntimeMap` resolves `Continuation` and `SuspendLambda`.
    dex.classes.push(MiniClass {
        desc: "Lkotlin/coroutines/Continuation;".into(),
        access: 0x0601,
        ..MiniClass::default()
    });
    dex.classes.push(MiniClass {
        desc: "Lkotlin/coroutines/jvm/internal/BaseContinuationImpl;".into(),
        interfaces: vec!["Lkotlin/coroutines/Continuation;".into()],
        access: 0x0401,
        ..MiniClass::default()
    });
    dex.classes.push(MiniClass {
        desc: "Lkotlin/coroutines/jvm/internal/ContinuationImpl;".into(),
        super_desc: Some("Lkotlin/coroutines/jvm/internal/BaseContinuationImpl;".into()),
        access: 0x0401,
        ..MiniClass::default()
    });
    dex.classes.push(MiniClass {
        desc: "Lkotlin/coroutines/jvm/internal/SuspendLambda;".into(),
        super_desc: Some("Lkotlin/coroutines/jvm/internal/ContinuationImpl;".into()),
        access: 0x0401,
        methods: vec![MiniMethod {
            name: "<init>".into(),
            proto: (
                "V".into(),
                vec!["I".into(), "Lkotlin/coroutines/Continuation;".into()],
            ),
            access: 0x10001,
            registers: 3,
            ins: 3,
            outs: 0,
            insns: vec![0x000e],
            patches: Vec::new(),
        }],
        ..MiniClass::default()
    });
    dex.classes.push(MiniClass {
        desc: "Lkotlin/coroutines/intrinsics/IntrinsicsKt;".into(),
        access: 0x0011,
        methods: vec![MiniMethod {
            name: "getCOROUTINE_SUSPENDED".into(),
            proto: ("Ljava/lang/Object;".into(), Vec::new()),
            access: 0x0009,
            registers: 1,
            ins: 0,
            outs: 0,
            insns: vec![0x0012, 0x0011],
            patches: Vec::new(),
        }],
        ..MiniClass::default()
    });
    dex.classes.push(MiniClass {
        desc: "Lkotlin/ResultKt;".into(),
        access: 0x0011,
        methods: vec![MiniMethod {
            name: "throwOnFailure".into(),
            proto: ("V".into(), vec!["Ljava/lang/Object;".into()]),
            access: 0x0009,
            registers: 1,
            ins: 1,
            outs: 0,
            insns: vec![0x000e],
            patches: Vec::new(),
        }],
        ..MiniClass::default()
    });

    // `@JvmInline value class` `Lt/ValLong;` with `is_value` flag (bit 13 = `1 << 13`) and
    // R8-renamed `o()J` returning its single instance field `a: J`.
    let value_cls_flags = 6 | (1 << 13);
    dex.classes.push(MiniClass {
        desc: "Lt/ValLong;".into(),
        access: 0x0011,
        meta: Some(class_meta("t/ValLong", value_cls_flags)),
        fields: vec![MiniField {
            name: "a".into(),
            ty: "J".into(),
            access: 0x0012, // private final
        }],
        methods: vec![MiniMethod {
            name: "o".into(),
            proto: ("J".into(), Vec::new()),
            access: 0x1011, // public final synthetic
            registers: 3,
            ins: 1,
            outs: 0,
            // iget-wide v0, v2, Lt/ValLong;->a:J
            // return-wide v0
            insns: vec![0x2053, 0x0000, 0x0010],
            patches: vec![(
                1,
                DexPatch::Field("Lt/ValLong;".into(), "a".into(), "J".into()),
            )],
        }],
        ..MiniClass::default()
    });

    // Non-value class `Lt/NotVal;` with `o()J` -> must STILL be rejected in `create()`.
    dex.classes.push(MiniClass {
        desc: "Lt/NotVal;".into(),
        access: 0x0011,
        meta: Some(class_meta("t/NotVal", 6)),
        fields: vec![MiniField {
            name: "a".into(),
            ty: "J".into(),
            access: 0x0012,
        }],
        methods: vec![MiniMethod {
            name: "o".into(),
            proto: ("J".into(), Vec::new()),
            access: 0x0011,
            registers: 3,
            ins: 1,
            outs: 0,
            insns: vec![0x2053, 0x0000, 0x0010],
            patches: vec![(
                1,
                DexPatch::Field("Lt/NotVal;".into(), "a".into(), "J".into()),
            )],
        }],
        ..MiniClass::default()
    });

    // Helper to build a SuspendLambda whose `create(Object, Continuation)` unboxes via `unbox_cls->o()J`.
    let make_sl = |desc: &str, unbox_cls: &str| MiniClass {
        desc: desc.to_owned(),
        super_desc: Some("Lkotlin/coroutines/jvm/internal/SuspendLambda;".into()),
        access: 0x0011,
        fields: vec![
            MiniField {
                name: "label".into(),
                ty: "I".into(),
                access: 0x0000,
            },
            MiniField {
                name: "J$0".into(),
                ty: "J".into(),
                access: 0x1000,
            },
        ],
        methods: vec![
            MiniMethod {
                name: "<init>".into(),
                proto: ("V".into(), vec!["Lkotlin/coroutines/Continuation;".into()]),
                access: 0x10001,
                registers: 3,
                ins: 2,
                outs: 3,
                // const/4 v0, 2
                // invoke-direct {v1, v0, v2}, SuspendLambda.<init>(I, Continuation)V
                // return-void
                insns: vec![0x2012, 0x3070, 0x0000, 0x0201, 0x000e],
                patches: vec![(
                    2,
                    DexPatch::Method(
                        "Lkotlin/coroutines/jvm/internal/SuspendLambda;".into(),
                        "<init>".into(),
                        "V".into(),
                        vec!["I".into(), "Lkotlin/coroutines/Continuation;".into()],
                    ),
                )],
            },
            MiniMethod {
                name: "create".into(),
                proto: (
                    "Lkotlin/coroutines/Continuation;".into(),
                    vec![
                        "Ljava/lang/Object;".into(),
                        "Lkotlin/coroutines/Continuation;".into(),
                    ],
                ),
                access: 0x0011,
                registers: 6,
                ins: 3,
                outs: 2,
                // params: this=v3, p1=v4, cont=v5
                // new-instance v0, <desc>
                // invoke-direct {v0, v5}, <desc>-><init>(Continuation)V
                // check-cast v4, <unbox_cls>
                // invoke-virtual {v4}, <unbox_cls>->o()J
                // move-result-wide v1
                // iput-wide v1, v0, <desc>->J$0:J
                // return-object v0
                insns: vec![
                    0x0022, 0x0000, // new-instance v0
                    0x2070, 0x0000, 0x0050, // invoke-direct {v0, v5}
                    0x041f, 0x0000, // check-cast v4
                    0x106e, 0x0000, 0x0004, // invoke-virtual {v4}
                    0x010b, // move-result-wide v1
                    0x015a, 0x0000, // iput-wide v1, v0, J$0
                    0x0011, // return-object v0
                ],
                patches: vec![
                    (1, DexPatch::Type(desc.to_owned())),
                    (
                        3,
                        DexPatch::Method(
                            desc.to_owned(),
                            "<init>".into(),
                            "V".into(),
                            vec!["Lkotlin/coroutines/Continuation;".into()],
                        ),
                    ),
                    (6, DexPatch::Type(unbox_cls.to_owned())),
                    (
                        8,
                        DexPatch::Method(unbox_cls.to_owned(), "o".into(), "J".into(), vec![]),
                    ),
                    (
                        12,
                        DexPatch::Field(desc.to_owned(), "J$0".into(), "J".into()),
                    ),
                ],
            },
            MiniMethod {
                name: "invokeSuspend".into(),
                proto: (
                    "Ljava/lang/Object;".into(),
                    vec!["Ljava/lang/Object;".into()],
                ),
                access: 0x0011,
                registers: 4,
                ins: 2,
                outs: 1,
                // params: this=v2, result=v3
                // invoke-static {}, IntrinsicsKt.getCOROUTINE_SUSPENDED()Object
                // iget v0, v2, label:I
                // if-eqz v0, +5 (skip throw)
                // const/4 v1, 0
                // throw v1
                // invoke-static {v3}, ResultKt.throwOnFailure(Object)V
                // return-object v3
                insns: vec![
                    0x0071, 0x0000, 0x0000, // invoke-static getCOROUTINE_SUSPENDED
                    0x2052, 0x0000, // iget v0, v2, label
                    0x0038, 0x0004, // if-eqz v0, +4 (to invoke throwOnFailure)
                    0x0112, // const/4 v1, 0
                    0x0127, // throw v1
                    0x1071, 0x0000, 0x0003, // invoke-static {v3}, throwOnFailure
                    0x0311, // return-object v3
                ],
                patches: vec![
                    (
                        1,
                        DexPatch::Method(
                            "Lkotlin/coroutines/intrinsics/IntrinsicsKt;".into(),
                            "getCOROUTINE_SUSPENDED".into(),
                            "Ljava/lang/Object;".into(),
                            vec![],
                        ),
                    ),
                    (
                        4,
                        DexPatch::Field(desc.to_owned(), "label".into(), "I".into()),
                    ),
                    (
                        10,
                        DexPatch::Method(
                            "Lkotlin/ResultKt;".into(),
                            "throwOnFailure".into(),
                            "V".into(),
                            vec!["Ljava/lang/Object;".into()],
                        ),
                    ),
                ],
            },
        ],
        ..MiniClass::default()
    };

    // Host classes creating each SuspendLambda at a single site inside its unit so `invert`
    // reaches `analyze_suspend_lambda_fields`.
    let make_host = |host_desc: &str, sl_desc: &str| MiniClass {
        desc: host_desc.to_owned(),
        meta: Some(class_meta(
            host_desc.trim_start_matches('L').trim_end_matches(';'),
            6,
        )),
        methods: vec![MiniMethod {
            name: "make".into(),
            proto: ("Ljava/lang/Object;".into(), Vec::new()),
            access: 0x0009,
            registers: 2,
            ins: 0,
            outs: 2,
            // new-instance v0, <sl_desc>
            // const/4 v1, 0
            // invoke-direct {v0, v1}, <sl_desc>-><init>(Continuation)V
            // return-object v0
            insns: vec![0x0022, 0x0000, 0x0112, 0x2070, 0x0000, 0x0010, 0x0011],
            patches: vec![
                (1, DexPatch::Type(sl_desc.to_owned())),
                (
                    4,
                    DexPatch::Method(
                        sl_desc.to_owned(),
                        "<init>".into(),
                        "V".into(),
                        vec!["Lkotlin/coroutines/Continuation;".into()],
                    ),
                ),
            ],
        }],
        ..MiniClass::default()
    };

    dex.classes
        .push(make_host("Lt/SlGoodHost;", "Lt/SlGoodHost$1;"));
    dex.classes.push(make_sl("Lt/SlGoodHost$1;", "Lt/ValLong;"));
    dex.classes
        .push(make_host("Lt/SlBadHost;", "Lt/SlBadHost$1;"));
    dex.classes.push(make_sl("Lt/SlBadHost$1;", "Lt/NotVal;"));

    let bytes = dex.build();
    run_mini_dex_with_fw(&bytes, None, |program| {
        let unit_plan = plan_util::build_units(program);
        let opts = KotlinOptions::default();
        let mut fuel = Fuel::new(opts.budgets.plan);
        let lift = |m| plan_util::lift_method(program, m);
        let kp = plan(program, &opts, &lift, &mut fuel);
        let all_kt = |_: dexrs_idioms::UnitId| true;
        let unit_of = |c: ClassId| unit_plan.unit_of(c);

        let inv_of = |desc: &str| {
            let ty = program.symbols().lookup_type(desc).unwrap();
            let def = program.class(ty).unwrap();
            let m = def
                .methods
                .iter()
                .find(|m| {
                    program
                        .symbols()
                        .get_string(program.symbols().method(m.id).name)
                        == Some("invokeSuspend")
                })
                .unwrap()
                .id;
            let ir = lift(m).expect("lift invokeSuspend");
            let cx = PlanCx::new(
                program,
                &kp,
                &all_kt,
                &unit_of,
                None,
                &lift,
                Fuel::new(opts.budgets.method),
            );
            invert(&ir, &cx)
        };

        let good = inv_of("Lt/SlGoodHost$1;");
        assert!(
            !matches!(&good, Err(r) if r.as_str() == "coroutine: create does more than store"),
            "value-class unbox-impl in create() must not fail `create does more than store`, got {good:?}"
        );

        let bad = inv_of("Lt/SlBadHost$1;");
        assert!(
            matches!(&bad, Err(r) if r.as_str() == "coroutine: create does more than store"),
            "non-value-class call in create() must still refuse with `create does more than store`, got {bad:?}"
        );
    });
}

// ---------------------------------------------------------------------------
// Blind-review negative & edge-case regressions
// ---------------------------------------------------------------------------

#[test]
fn blind_review_negative_edge_cases() {
    let fw = build_test_framework();
    let mut dex = MiniDex::default();
    dex.extra_types.push("[I".into());
    dex.extra_types.push("Lt/MyEnum;".into());

    // 1. Multi-singleton constant class (`ZERO = new MultiConst(); ONE = new MultiConst()`):
    //    must NOT be misclassified as Kotlin `object` by `is_object_shape`!
    dex.classes.push(MiniClass {
        desc: "Lt/MultiConst;".into(),
        access: 0x0011,
        fields: vec![
            MiniField {
                name: "ZERO".into(),
                ty: "Lt/MultiConst;".into(),
                access: 0x0019,
            },
            MiniField {
                name: "ONE".into(),
                ty: "Lt/MultiConst;".into(),
                access: 0x0019,
            },
        ],
        methods: vec![
            MiniMethod {
                name: "<clinit>".into(),
                proto: ("V".into(), Vec::new()),
                access: 0x10008,
                registers: 1,
                ins: 0,
                outs: 1,
                insns: vec![
                    0x0022, 0x0000, 0x1070, 0x0000, 0x0000, 0x0069, 0x0000, // ZERO
                    0x0022, 0x0000, 0x1070, 0x0000, 0x0000, 0x0069, 0x0000, // ONE
                    0x000e,
                ],
                patches: vec![
                    (1, DexPatch::Type("Lt/MultiConst;".into())),
                    (
                        3,
                        DexPatch::Method(
                            "Lt/MultiConst;".into(),
                            "<init>".into(),
                            "V".into(),
                            vec![],
                        ),
                    ),
                    (
                        6,
                        DexPatch::Field(
                            "Lt/MultiConst;".into(),
                            "ZERO".into(),
                            "Lt/MultiConst;".into(),
                        ),
                    ),
                    (8, DexPatch::Type("Lt/MultiConst;".into())),
                    (
                        10,
                        DexPatch::Method(
                            "Lt/MultiConst;".into(),
                            "<init>".into(),
                            "V".into(),
                            vec![],
                        ),
                    ),
                    (
                        13,
                        DexPatch::Field(
                            "Lt/MultiConst;".into(),
                            "ONE".into(),
                            "Lt/MultiConst;".into(),
                        ),
                    ),
                ],
            },
            MiniMethod {
                name: "<init>".into(),
                proto: ("V".into(), Vec::new()),
                access: 0x10000, // package-private
                registers: 1,
                ins: 1,
                outs: 0,
                insns: vec![0x000e],
                patches: Vec::new(),
            },
        ],
        ..MiniClass::default()
    });

    // 2. R8-stripped `$WhenMappings` that declares an `<init>()V` method -> must be REJECTED!
    dex.classes.push(MiniClass {
        desc: "Lt/WhenWithCtor;".into(),
        access: 0x0011,
        fields: vec![MiniField {
            name: "a".into(),
            ty: "[I".into(),
            access: 0x0019,
        }],
        methods: vec![
            MiniMethod {
                name: "<clinit>".into(),
                proto: ("V".into(), Vec::new()),
                access: 0x10008,
                registers: 2,
                ins: 0,
                outs: 1,
                insns: vec![0x0012, 0x106e, 0x0000, 0x0000, 0x0069, 0x0000, 0x000e],
                patches: vec![
                    (
                        2,
                        DexPatch::Method("Lt/MyEnum;".into(), "ordinal".into(), "I".into(), vec![]),
                    ),
                    (
                        5,
                        DexPatch::Field("Lt/WhenWithCtor;".into(), "a".into(), "[I".into()),
                    ),
                ],
            },
            MiniMethod {
                name: "<init>".into(),
                proto: ("V".into(), Vec::new()),
                access: 0x10001,
                registers: 1,
                ins: 1,
                outs: 0,
                insns: vec![0x000e],
                patches: Vec::new(),
            },
        ],
        ..MiniClass::default()
    });

    // 3. Named inner class `Lt/OuterNamed$MyTask;` implementing `Runnable` with synthetic
    //    `this$0` capture field -> must NOT match `is_object_class_lambda_shape`!
    dex.classes.push(MiniClass {
        desc: "Lt/OuterNamed;".into(),
        meta: Some(class_meta("t/OuterNamed", 6)),
        ..MiniClass::default()
    });
    dex.classes.push(MiniClass {
        desc: "Lt/OuterNamed$MyTask;".into(),
        interfaces: vec!["Ljava/lang/Runnable;".into()],
        access: 0x0011, // public final (NOT synthetic)
        named_inner_class: Some("MyTask".into()),
        fields: vec![MiniField {
            name: "this$0".into(),
            ty: "Lt/OuterNamed;".into(),
            access: 0x1010, // synthetic final
        }],
        methods: vec![
            MiniMethod {
                name: "<init>".into(),
                proto: ("V".into(), vec!["Lt/OuterNamed;".into()]),
                access: 0x10001,
                registers: 2,
                ins: 2,
                outs: 0,
                insns: vec![0x000e],
                patches: Vec::new(),
            },
            MiniMethod {
                name: "run".into(),
                proto: ("V".into(), Vec::new()),
                access: 0x0011,
                registers: 1,
                ins: 1,
                outs: 0,
                insns: vec![0x000e],
                patches: Vec::new(),
            },
        ],
        ..MiniClass::default()
    });

    // 4. Non-singleton unnamed R8-stripped `Runnable` class called at 2 `<init>` sites ->
    //    must NOT match `is_object_class_lambda_shape`!
    dex.classes.push(MiniClass {
        desc: "Lt/TwoCallHost;".into(),
        meta: Some(class_meta("t/TwoCallHost", 6)),
        methods: vec![MiniMethod {
            name: "makeTwice".into(),
            proto: ("V".into(), vec!["I".into()]),
            access: 0x0001,
            registers: 3,
            ins: 2,
            outs: 2,
            insns: vec![
                0x0022, 0x0000, 0x2070, 0x0000, 0x0020, // new + init #1
                0x0022, 0x0000, 0x2070, 0x0000, 0x0020, // new + init #2
                0x000e,
            ],
            patches: vec![
                (1, DexPatch::Type("Lt/TwoCallHost$a;".into())),
                (
                    3,
                    DexPatch::Method(
                        "Lt/TwoCallHost$a;".into(),
                        "<init>".into(),
                        "V".into(),
                        vec!["I".into()],
                    ),
                ),
                (6, DexPatch::Type("Lt/TwoCallHost$a;".into())),
                (
                    8,
                    DexPatch::Method(
                        "Lt/TwoCallHost$a;".into(),
                        "<init>".into(),
                        "V".into(),
                        vec!["I".into()],
                    ),
                ),
            ],
        }],
        ..MiniClass::default()
    });
    dex.classes.push(MiniClass {
        desc: "Lt/TwoCallHost$a;".into(),
        interfaces: vec!["Ljava/lang/Runnable;".into()],
        access: 0x0010,
        fields: vec![MiniField {
            name: "a".into(),
            ty: "I".into(),
            access: 0x1010,
        }],
        methods: vec![
            MiniMethod {
                name: "<init>".into(),
                proto: ("V".into(), vec!["I".into()]),
                access: 0x10000,
                registers: 2,
                ins: 2,
                outs: 0,
                insns: vec![0x000e],
                patches: Vec::new(),
            },
            MiniMethod {
                name: "run".into(),
                proto: ("V".into(), Vec::new()),
                access: 0x0011,
                registers: 1,
                ins: 1,
                outs: 0,
                insns: vec![0x000e],
                patches: Vec::new(),
            },
        ],
        ..MiniClass::default()
    });

    let bytes = dex.build();
    run_mini_dex_with_fw(&bytes, Some(&fw), |program| {
        let opts = KotlinOptions::default();
        let mut fuel = Fuel::new(opts.budgets.plan);
        let lift = |m| plan_util::lift_method(program, m);
        let kp = plan(program, &opts, &lift, &mut fuel);

        let cid = |d: &str| {
            program
                .class_id(program.symbols().lookup_type(d).unwrap())
                .unwrap()
        };

        assert!(
            !kp.facts().objects().contains(&cid("Lt/MultiConst;")),
            "multi-singleton constant class must NOT be classified as Kotlin object"
        );
        assert!(
            !kp.facts()
                .mapping_classes()
                .contains_key(&cid("Lt/WhenWithCtor;")),
            "R8-stripped $WhenMappings with <init> must NOT be classified as mapping class"
        );
        assert!(
            !kp.facts()
                .object_class_lambdas()
                .contains(&cid("Lt/OuterNamed$MyTask;")),
            "named inner class implementing Runnable must NOT match object_class_lambdas"
        );
        assert!(
            !kp.facts()
                .object_class_lambdas()
                .contains(&cid("Lt/TwoCallHost$a;")),
            "non-singleton unnamed Runnable called at >1 ctor sites must NOT match object_class_lambdas"
        );
    });
}
