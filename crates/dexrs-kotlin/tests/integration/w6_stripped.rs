//! Regression tests for Wave 6 Worker 2 (`w6-plan-stripped`):
//! - Goal 1: Direct E6 recovery of R8-renamed `k = 4` `MultiFileClassFacade` forwarders
//!   (`BuildersKt`-style `Ll70/i;->j` -> `Ll70/k;->e`) and R8-renamed `$DefaultImpls`
//!   (`Job$a`, `MonotonicFrameClock$a`).
//! - Goal 2: `StrippedKotlinMode` (`Off` / `Auto` / `All`) candidate gate, structural
//!   `FileFacade` detection, structural `companions` detection and folding, and Compose `$stable`
//!   `<clinit>` acceptance on metadata-stripped R8 classes.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::print_stdout,
    clippy::print_stderr,
    clippy::too_many_lines,
    reason = "integration tests assert directly on plan, AST, and IR results"
)]

use super::common;

use std::collections::BTreeSet;
use std::sync::Arc;

use dexrs_ast::{
    ClassAst, ConcatMode, Expr, ExprKind, FieldAst, GroupId, JType, JvmDefaultMode, KClassKind,
    KotlinUnit, Literal, LocalDecl, MemberAst, MethodAst, MethodKind, Stmt, UnitAst,
};
use dexrs_format::Dex;
use dexrs_format::bytes::encode_uleb128;
use dexrs_format::header::adler32;
use dexrs_idioms::{UnitFacts, run_fixpoint};
use dexrs_ir::Fuel;
use dexrs_kotlin::schema::{PbClass, PbStringTableRecord, PbStringTableTypes};
use dexrs_kotlin::{KotlinOptions, KotlinPlanned, StrippedKotlinMode, languages, passes, plan};
use dexrs_model::{AccessFlags, Program, Role};
use dexrs_types::UnitSignatures;

use common::dexbuild::Pb;
use common::plan_util;

// ---------------------------------------------------------------------------
// Minimal DEX 035 builder supporting interfaces, InnerClass, and @Metadata.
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
            if let Some(meta) = &c.meta {
                align4(&mut data);
                let item_off = (data_base + data.len()) as u32;
                data.push(1);
                let ty_i = type_idx("Lkotlin/Metadata;");
                encode_uleb128(ty_i, &mut data);
                let mut elem_count = 4u32;
                if meta.xs.is_some() {
                    elem_count += 1;
                }
                encode_uleb128(elem_count, &mut data);
                encode_uleb128(str_idx_s("k"), &mut data);
                write_val_int(&mut data, meta.kind);
                encode_uleb128(str_idx_s("mv"), &mut data);
                data.push(0x1c);
                encode_uleb128(3, &mut data);
                write_val_int(&mut data, 2);
                write_val_int(&mut data, 0);
                write_val_int(&mut data, 0);
                encode_uleb128(str_idx_s("d1"), &mut data);
                data.push(0x1c);
                encode_uleb128(meta.d1.len() as u32, &mut data);
                for u in &meta.d1 {
                    let mut tmp = BTreeSet::new();
                    add_utf16_str(u, &mut tmp);
                    let bytes = tmp.into_iter().next().unwrap();
                    write_val_str(&mut data, str_idx(&bytes));
                }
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
                align4(&mut data);
                let set_off = (data_base + data.len()) as u32;
                data.extend(1u32.to_le_bytes());
                data.extend(item_off.to_le_bytes());
                let dir_off = (data_base + data.len()) as u32;
                data.extend(set_off.to_le_bytes());
                data.extend([0u8; 12]);
                class_ann_offs.push(dir_off);
            } else {
                class_ann_offs.push(0u32);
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

fn run_mini_dex<R>(bytes: &[u8], f: impl FnOnce(&Program<'_>) -> R) -> R {
    let dex = Dex::open(bytes).expect("open crafted dex");
    let mut program = Program::new();
    program
        .add_dex("classes.dex", dex, Role::Primary)
        .expect("add_dex");
    program.finish().expect("finish");
    program.build_xrefs();
    f(&program)
}

// ---------------------------------------------------------------------------
// Goal 1A: R8-renamed `k = 4` `MultiFileClassFacade` forwarders
// ---------------------------------------------------------------------------

#[test]
fn goal1_r8_multifile_facade_renamed_forwarders() {
    let mut dex = MiniDex::default();

    // Positive 1: `Ll70/i;` (`BuildersKt`) forwards `j(String)String` 1:1 to `Ll70/k;->e`,
    // even when `Ll70/k;` also defines an unrelated R8-minified `j(String)String` overload.
    dex.classes.push(MiniClass {
        desc: "Ll70/i;".into(),
        meta: Some(facade_meta(&["l70/k"])),
        methods: vec![MiniMethod {
            name: "j".into(),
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
                    "Ll70/k;".into(),
                    "e".into(),
                    "Ljava/lang/String;".into(),
                    vec!["Ljava/lang/String;".into()],
                ),
            )],
        }],
        ..MiniClass::default()
    });
    dex.classes.push(MiniClass {
        desc: "Ll70/k;".into(),
        meta: Some(empty_part_meta("kotlinx/coroutines/BuildersKt")),
        methods: vec![
            MiniMethod {
                name: "e".into(),
                proto: (
                    "Ljava/lang/String;".into(),
                    vec!["Ljava/lang/String;".into()],
                ),
                access: 0x0019,
                registers: 1,
                ins: 1,
                outs: 0,
                insns: vec![0x0011],
                patches: Vec::new(),
            },
            MiniMethod {
                name: "j".into(),
                proto: (
                    "Ljava/lang/String;".into(),
                    vec!["Ljava/lang/String;".into()],
                ),
                access: 0x0019,
                registers: 1,
                ins: 1,
                outs: 0,
                insns: vec![0x0011],
                patches: Vec::new(),
            },
        ],
        ..MiniClass::default()
    });

    // Positive 2: Kept method name `withContext` forwarding to R8-renamed part method `e`.
    dex.classes.push(MiniClass {
        desc: "Ll70/KeepFac;".into(),
        meta: Some(facade_meta(&["l70/k"])),
        methods: vec![MiniMethod {
            name: "withContext".into(),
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
                    "Ll70/k;".into(),
                    "e".into(),
                    "Ljava/lang/String;".into(),
                    vec!["Ljava/lang/String;".into()],
                ),
            )],
        }],
        ..MiniClass::default()
    });

    // Negative: non-obfuscated `aliasMethod` forwarding to different non-obfuscated `otherMethod`
    // without `decl_of_method` -> must STILL be refused as non-forwarder.
    dex.classes.push(MiniClass {
        desc: "Lp/AliasFac;".into(),
        meta: Some(facade_meta(&["p/PlainPart"])),
        methods: vec![MiniMethod {
            name: "aliasMethod".into(),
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
                    "Lp/PlainPart;".into(),
                    "otherMethod".into(),
                    "Ljava/lang/String;".into(),
                    vec!["Ljava/lang/String;".into()],
                ),
            )],
        }],
        ..MiniClass::default()
    });
    dex.classes.push(MiniClass {
        desc: "Lp/PlainPart;".into(),
        meta: Some(empty_part_meta("p/AliasFac")),
        methods: vec![MiniMethod {
            name: "otherMethod".into(),
            proto: (
                "Ljava/lang/String;".into(),
                vec!["Ljava/lang/String;".into()],
            ),
            access: 0x0019,
            registers: 1,
            ins: 1,
            outs: 0,
            insns: vec![0x0011],
            patches: Vec::new(),
        }],
        ..MiniClass::default()
    });

    // Negative 2: non-injective facade with two distinct methods forwarding to the same part method
    // -> must be refused as non-forwarder.
    dex.classes.push(MiniClass {
        desc: "Ll70/DupFac;".into(),
        meta: Some(facade_meta(&["l70/k"])),
        methods: vec![
            MiniMethod {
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
                        "Ll70/k;".into(),
                        "e".into(),
                        "Ljava/lang/String;".into(),
                        vec!["Ljava/lang/String;".into()],
                    ),
                )],
            },
            MiniMethod {
                name: "b".into(),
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
                        "Ll70/k;".into(),
                        "e".into(),
                        "Ljava/lang/String;".into(),
                        vec!["Ljava/lang/String;".into()],
                    ),
                )],
            },
        ],
        ..MiniClass::default()
    });

    let bytes = dex.build();
    run_mini_dex(&bytes, |program| {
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

        let builders_u = unit_plan.unit_of(cid("Ll70/i;")).unwrap();
        assert!(
            ku.is_kotlin_unit(builders_u),
            "R8-renamed k=4 BuildersKt forwarder must stay Kotlin: {:?}",
            ku.language(builders_u)
        );
        let keep_u = unit_plan.unit_of(cid("Ll70/KeepFac;")).unwrap();
        assert!(
            ku.is_kotlin_unit(keep_u),
            "kept facade method forwarding to R8-renamed part must stay Kotlin: {:?}",
            ku.language(keep_u)
        );
        let alias_u = unit_plan.unit_of(cid("Lp/AliasFac;")).unwrap();
        let alias_lang = ku.language(alias_u).expect("candidate");
        assert!(
            !alias_lang.kotlin
                && alias_lang
                    .reasons
                    .iter()
                    .any(|r| r.as_str() == "multi-file facade: non-forwarder method"),
            "non-obfuscated mismatched facade forwarder must be refused: {:?}",
            alias_lang.reasons
        );
        let dup_u = unit_plan.unit_of(cid("Ll70/DupFac;")).unwrap();
        let dup_lang = ku.language(dup_u).expect("candidate");
        assert!(
            !dup_lang.kotlin
                && dup_lang
                    .reasons
                    .iter()
                    .any(|r| r.as_str() == "multi-file facade: non-forwarder method"),
            "non-injective facade with two methods forwarding to the same part method must be refused: {:?}",
            dup_lang.reasons
        );
    });
}

// ---------------------------------------------------------------------------
// Goal 1B: R8-renamed `$DefaultImpls` (`Job$a`, `MonotonicFrameClock$a`)
// ---------------------------------------------------------------------------

#[test]
fn goal1_r8_renamed_default_impls() {
    let mut dex = MiniDex::default();
    let iface_flags = 6 | (1 << 6); // public interface

    // Positive 1: `Ll70/d2;` (`Job`) + metadata-less `Ll70/d2$a;` (0 fields, 0 <init>, static(I, int))
    dex.classes.push(MiniClass {
        desc: "Ll70/d2;".into(),
        access: 0x0601,
        meta: Some(class_meta("l70/d2", iface_flags)),
        methods: vec![MiniMethod {
            name: "a".into(),
            proto: ("V".into(), vec!["I".into()]),
            access: 0x0401, // public abstract
            registers: 0,
            ins: 0,
            outs: 0,
            insns: Vec::new(),
            patches: Vec::new(),
        }],
        ..MiniClass::default()
    });
    dex.classes.push(MiniClass {
        desc: "Ll70/d2$a;".into(),
        access: 0x0011,
        methods: vec![MiniMethod {
            name: "a".into(),
            proto: ("V".into(), vec!["Ll70/d2;".into(), "I".into()]),
            access: 0x0009,
            registers: 2,
            ins: 2,
            outs: 0,
            insns: vec![0x000e],
            patches: Vec::new(),
        }],
        ..MiniClass::default()
    });

    // Positive 2: `Lz3/y1;` (`MonotonicFrameClock`) + `k = 3` `Lz3/y1$a;` with unused private `<init>()`.
    dex.classes.push(MiniClass {
        desc: "Lz3/y1;".into(),
        access: 0x0601,
        meta: Some(class_meta("z3/y1", iface_flags)),
        methods: vec![MiniMethod {
            name: "a".into(),
            proto: ("Ljava/lang/Object;".into(), Vec::new()),
            access: 0x0401, // public abstract
            registers: 0,
            ins: 0,
            outs: 0,
            insns: Vec::new(),
            patches: Vec::new(),
        }],
        ..MiniClass::default()
    });
    dex.classes.push(MiniClass {
        desc: "Lz3/y1$a;".into(),
        access: 0x0011,
        meta: Some(synthetic_meta()),
        methods: vec![
            MiniMethod {
                name: "<init>".into(),
                proto: ("V".into(), Vec::new()),
                access: 0x10002, // private constructor
                registers: 1,
                ins: 1,
                outs: 0,
                insns: vec![0x000e],
                patches: Vec::new(),
            },
            MiniMethod {
                name: "a".into(),
                proto: ("Ljava/lang/Object;".into(), vec!["Lz3/y1;".into()]),
                access: 0x0009,
                registers: 1,
                ins: 1,
                outs: 0,
                insns: vec![0x0011],
                patches: Vec::new(),
            },
        ],
        ..MiniClass::default()
    });

    // Negative 1: static method param 0 != interface `I` -> NOT `$DefaultImpls` -> refused!
    dex.classes.push(MiniClass {
        desc: "Lp/WrongParam;".into(),
        access: 0x0601,
        meta: Some(class_meta("p/WrongParam", iface_flags)),
        ..MiniClass::default()
    });
    dex.classes.push(MiniClass {
        desc: "Lp/WrongParam$a;".into(),
        access: 0x0011,
        methods: vec![MiniMethod {
            name: "a".into(),
            proto: ("V".into(), vec!["Ljava/lang/String;".into()]),
            access: 0x0009,
            registers: 1,
            ins: 1,
            outs: 0,
            insns: vec![0x000e],
            patches: Vec::new(),
        }],
        ..MiniClass::default()
    });

    // Negative 2: non-interface outer class -> NOT `$DefaultImpls` -> refused!
    dex.classes.push(MiniClass {
        desc: "Lp/NonIface;".into(),
        access: 0x0011,
        meta: Some(class_meta("p/NonIface", 6)),
        ..MiniClass::default()
    });
    dex.classes.push(MiniClass {
        desc: "Lp/NonIface$a;".into(),
        access: 0x0011,
        methods: vec![MiniMethod {
            name: "a".into(),
            proto: ("V".into(), vec!["Lp/NonIface;".into()]),
            access: 0x0009,
            registers: 1,
            ins: 1,
            outs: 0,
            insns: vec![0x000e],
            patches: Vec::new(),
        }],
        ..MiniClass::default()
    });

    let bytes = dex.build();
    run_mini_dex(&bytes, |program| {
        let unit_plan = plan_util::build_units(program);
        let lift = |m| plan_util::lift_method(program, m);
        let cid = |d: &str| {
            program
                .class_id(program.symbols().lookup_type(d).unwrap())
                .unwrap()
        };

        // Under StrippedKotlinMode::Off:
        // - `Lz3/y1$a;` (k = 3 SyntheticClass) stays Kotlin AND folds cleanly via
        //   `InterfaceDefaultsDisablePass` (hiding `Lz3/y1$a;`).
        // - Metadata-less `Ll70/d2$a;` is NOT falsely matched as `$DefaultImpls` under `Off`.
        let opts_off = KotlinOptions::default();
        let mut fuel = Fuel::new(opts_off.budgets.plan);
        let kp_off = plan(program, &opts_off, &lift, &mut fuel);
        let ku_off = languages(&kp_off, program, unit_plan.units(), None, &lift, &mut fuel);

        let job_u = unit_plan.unit_of(cid("Ll70/d2;")).unwrap();
        assert!(
            !ku_off.is_kotlin_unit(job_u),
            "metadata-less nested helper must NOT match R8 $DefaultImpls under StrippedKotlinMode::Off"
        );

        let mfc_cid = cid("Lz3/y1;");
        let mfc_di_cid = cid("Lz3/y1$a;");
        let mfc_u = unit_plan.unit_of(mfc_cid).unwrap();
        assert!(
            ku_off.is_kotlin_unit(mfc_u),
            "R8-renamed k=3 MonotonicFrameClock$a DefaultImpls must stay Kotlin: {:?}",
            ku_off.language(mfc_u)
        );
        assert_eq!(ku_off.jvm_default_mode(mfc_u), JvmDefaultMode::Disable);

        let bad_param_u = unit_plan.unit_of(cid("Lp/WrongParam;")).unwrap();
        assert!(
            !ku_off.is_kotlin_unit(bad_param_u),
            "nested helper with param 0 != interface must not be treated as DefaultImpls"
        );

        let non_iface_u = unit_plan.unit_of(cid("Lp/NonIface;")).unwrap();
        assert!(
            !ku_off.is_kotlin_unit(non_iface_u),
            "nested helper of non-interface class must not be treated as DefaultImpls"
        );

        // Verify `InterfaceDefaultsDisablePass` folds & hides R8-renamed `Lz3/y1$a;` cleanly!
        {
            let mfc_def = program.get_class_by_id(mfc_cid).unwrap();
            let di_def = program.get_class_by_id(mfc_di_cid).unwrap();
            let obj_ty = program.object_type();
            let mut iface_ast = ClassAst::new(mfc_cid, mfc_def.ty, mfc_def.access);
            let iface_m = MethodAst::new(
                mfc_def.methods[0].id,
                MethodKind::Instance,
                AccessFlags(0x0401),
                JType::class(obj_ty),
            );
            iface_ast.members.push(MemberAst::Method(iface_m));
            iface_ast.members.push(MemberAst::Class(mfc_di_cid));

            let mut di_ast = ClassAst::new(mfc_di_cid, di_def.ty, di_def.access);
            let mut di_m = MethodAst::new(
                di_def.methods[1].id,
                MethodKind::Static,
                AccessFlags(0x0009),
                JType::class(obj_ty),
            );
            let p0 = di_m
                .body
                .add_local(LocalDecl::param(JType::class(mfc_def.ty)))
                .unwrap();
            di_m.params.push(dexrs_ast::JParam {
                local: p0,
                annotations: Vec::new(),
            });
            di_m.body.stmts.push(Stmt::Return(Some(Expr::local(
                p0,
                JType::class(mfc_def.ty),
            ))));
            di_ast.members.push(MemberAst::Method(di_m));

            let mut unit = UnitAst::new(mfc_cid, vec![iface_ast, di_ast]);
            unit.kotlin = Some(KotlinUnit {
                group: GroupId(0),
                facade: None,
                module: Box::from("app"),
                jvm_default: JvmDefaultMode::Disable,
                concat: ConcatMode::Indy,
            });
            let planned = KotlinPlanned {
                program: kp_off,
                units: ku_off,
            };
            let full_plan = unit_plan.clone().with_kotlin(Arc::new(planned));
            let sigs = UnitSignatures::default();
            let facts = UnitFacts {
                program,
                plan: &full_plan,
                sigs: &sigs,
                methods: &[],
                lift_other: &lift,
                unit: mfc_u,
            };
            let di_pass = passes()
                .iter()
                .find(|r| r.name() == "interface defaults (disable)")
                .unwrap()
                .pass();
            let mut pfuel = Fuel::new(100_000);
            let _ = run_fixpoint(&mut unit, &facts, &[di_pass], &mut pfuel);
            assert!(
                unit.class(mfc_di_cid).unwrap().hidden.is_some(),
                "R8-renamed Lz3/y1$a; must be hidden after folding"
            );
            let folded_m = unit
                .class(mfc_cid)
                .unwrap()
                .methods()
                .find(|m| m.id == mfc_def.methods[0].id)
                .unwrap();
            assert!(
                !folded_m.has_no_body() && !folded_m.access.is_abstract(),
                "Lz3/y1;.a must receive the folded default body from Lz3/y1$a;"
            );
        }

        // Under StrippedKotlinMode::Auto: metadata-less `Ll70/d2$a;` IS admitted AND folded!
        let opts_auto = KotlinOptions {
            stripped: StrippedKotlinMode::Auto,
            ..KotlinOptions::default()
        };
        let mut fuel = Fuel::new(opts_auto.budgets.plan);
        let kp_auto = plan(program, &opts_auto, &lift, &mut fuel);
        let ku_auto = languages(&kp_auto, program, unit_plan.units(), None, &lift, &mut fuel);
        assert!(
            ku_auto.is_kotlin_unit(job_u),
            "R8-renamed Job$a DefaultImpls must stay Kotlin under Auto: {:?}",
            ku_auto.language(job_u)
        );
        assert_eq!(ku_auto.jvm_default_mode(job_u), JvmDefaultMode::Disable);
    });
}

// ---------------------------------------------------------------------------
// Goal 2: StrippedKotlinMode gate, structural facades, and zero false positives
// ---------------------------------------------------------------------------

#[test]
fn goal2_stripped_mode_gate_and_structural_facades() {
    let mut dex = MiniDex::default();
    dex.extra_types
        .push("Lkotlin/NoWhenBranchMatchedException;".into());

    // Minimal Kotlin runtime: `Unit` + `Function0` + `Intrinsics.areEqual`
    dex.classes.push(MiniClass {
        desc: "Lkotlin/Unit;".into(),
        access: 0x0011,
        fields: vec![MiniField {
            name: "INSTANCE".into(),
            ty: "Lkotlin/Unit;".into(),
            access: 0x0019,
        }],
        methods: vec![
            MiniMethod {
                name: "<init>".into(),
                proto: ("V".into(), Vec::new()),
                access: 0x10002,
                registers: 1,
                ins: 1,
                outs: 0,
                insns: vec![0x000e],
                patches: Vec::new(),
            },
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
                    (1, DexPatch::Type("Lkotlin/Unit;".into())),
                    (
                        3,
                        DexPatch::Method(
                            "Lkotlin/Unit;".into(),
                            "<init>".into(),
                            "V".into(),
                            vec![],
                        ),
                    ),
                    (
                        6,
                        DexPatch::Field(
                            "Lkotlin/Unit;".into(),
                            "INSTANCE".into(),
                            "Lkotlin/Unit;".into(),
                        ),
                    ),
                ],
            },
        ],
        ..MiniClass::default()
    });
    dex.classes.push(MiniClass {
        desc: "Lkotlin/jvm/functions/Function0;".into(),
        access: 0x0601,
        methods: vec![MiniMethod {
            name: "invoke".into(),
            proto: ("Ljava/lang/Object;".into(), Vec::new()),
            access: 0x0401,
            registers: 0,
            ins: 0,
            outs: 0,
            insns: Vec::new(),
            patches: Vec::new(),
        }],
        ..MiniClass::default()
    });
    dex.classes.push(MiniClass {
        desc: "Lkotlin/jvm/internal/Intrinsics;".into(),
        access: 0x0011,
        methods: vec![MiniMethod {
            name: "areEqual".into(),
            proto: (
                "Z".into(),
                vec!["Ljava/lang/Object;".into(), "Ljava/lang/Object;".into()],
            ),
            access: 0x0009,
            registers: 3,
            ins: 2,
            outs: 0,
            insns: vec![0x0012, 0x000f],
            patches: Vec::new(),
        }],
        ..MiniClass::default()
    });

    // 1. Metadata-less pure-static top-level facade `Lp/UtilFacade;` reading `Unit.INSTANCE`
    dex.classes.push(MiniClass {
        desc: "Lp/UtilFacade;".into(),
        access: 0x0011,
        methods: vec![MiniMethod {
            name: "run".into(),
            proto: ("Lkotlin/Unit;".into(), Vec::new()),
            access: 0x0009,
            registers: 1,
            ins: 0,
            outs: 0,
            insns: vec![0x0062, 0x0000, 0x0011],
            patches: vec![(
                1,
                DexPatch::Field(
                    "Lkotlin/Unit;".into(),
                    "INSTANCE".into(),
                    "Lkotlin/Unit;".into(),
                ),
            )],
        }],
        ..MiniClass::default()
    });

    // 2. Metadata-less plain Java class `Lp/PlainJava;` (no Kotlin signals at all)
    dex.classes.push(MiniClass {
        desc: "Lp/PlainJava;".into(),
        access: 0x0011,
        methods: vec![MiniMethod {
            name: "answer".into(),
            proto: ("I".into(), Vec::new()),
            access: 0x0001,
            registers: 1,
            ins: 1,
            outs: 0,
            insns: vec![0x0012, 0x000f],
            patches: Vec::new(),
        }],
        ..MiniClass::default()
    });

    // 3. Metadata-less class calling only `Intrinsics.areEqual` -> `All` only, NOT `Auto`
    dex.classes.push(MiniClass {
        desc: "Lp/EqOnly;".into(),
        access: 0x0011,
        methods: vec![MiniMethod {
            name: "eq".into(),
            proto: (
                "Z".into(),
                vec!["Ljava/lang/Object;".into(), "Ljava/lang/Object;".into()],
            ),
            access: 0x0001,
            registers: 4,
            ins: 3,
            outs: 2,
            insns: vec![0x2071, 0x0000, 0x0032, 0x000a, 0x000f],
            patches: vec![(
                1,
                DexPatch::Method(
                    "Lkotlin/jvm/internal/Intrinsics;".into(),
                    "areEqual".into(),
                    "Z".into(),
                    vec!["Ljava/lang/Object;".into(), "Ljava/lang/Object;".into()],
                ),
            )],
        }],
        ..MiniClass::default()
    });

    // 4. Metadata-less `object`-shaped class `Lp/PlainObj;` -> `All` only, NOT `Auto`, NOT in `structural_facades`
    dex.classes.push(MiniClass {
        desc: "Lp/PlainObj;".into(),
        access: 0x0011,
        fields: vec![MiniField {
            name: "INSTANCE".into(),
            ty: "Lp/PlainObj;".into(),
            access: 0x0019,
        }],
        methods: vec![
            MiniMethod {
                name: "<init>".into(),
                proto: ("V".into(), Vec::new()),
                access: 0x10002,
                registers: 1,
                ins: 1,
                outs: 0,
                insns: vec![0x000e],
                patches: Vec::new(),
            },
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
                    (1, DexPatch::Type("Lp/PlainObj;".into())),
                    (
                        3,
                        DexPatch::Method(
                            "Lp/PlainObj;".into(),
                            "<init>".into(),
                            "V".into(),
                            vec![],
                        ),
                    ),
                    (
                        6,
                        DexPatch::Field(
                            "Lp/PlainObj;".into(),
                            "INSTANCE".into(),
                            "Lp/PlainObj;".into(),
                        ),
                    ),
                ],
            },
        ],
        ..MiniClass::default()
    });

    // 5. Metadata-less class referencing `NoWhenBranchMatchedException` -> promoted in `Auto`
    dex.classes.push(MiniClass {
        desc: "Lp/NoBranch;".into(),
        access: 0x0011,
        methods: vec![MiniMethod {
            name: "fail".into(),
            proto: ("V".into(), Vec::new()),
            access: 0x0001,
            registers: 2,
            ins: 1,
            outs: 0,
            insns: vec![0x0022, 0x0000, 0x000e],
            patches: vec![(
                1,
                DexPatch::Type("Lkotlin/NoWhenBranchMatchedException;".into()),
            )],
        }],
        ..MiniClass::default()
    });

    // 6. Abstract pure-static class WITH a subclass -> must NOT be in `structural_facades`
    dex.classes.push(MiniClass {
        desc: "Lp/AbstractBase;".into(),
        access: 0x0401, // public abstract
        methods: vec![MiniMethod {
            name: "f".into(),
            proto: ("V".into(), Vec::new()),
            access: 0x0009,
            registers: 0,
            ins: 0,
            outs: 0,
            insns: vec![0x000e],
            patches: Vec::new(),
        }],
        ..MiniClass::default()
    });
    dex.classes.push(MiniClass {
        desc: "Lp/SubOfBase;".into(),
        super_desc: Some("Lp/AbstractBase;".into()),
        access: 0x0011,
        ..MiniClass::default()
    });

    let bytes = dex.build();
    run_mini_dex(&bytes, |program| {
        let unit_plan = plan_util::build_units(program);
        let lift = |m| plan_util::lift_method(program, m);
        let cid = |d: &str| {
            program
                .class_id(program.symbols().lookup_type(d).unwrap())
                .unwrap()
        };

        // Mode: Off -> 0 candidates
        let opts_off = KotlinOptions::default();
        let mut fuel = Fuel::new(opts_off.budgets.plan);
        let kp_off = plan(program, &opts_off, &lift, &mut fuel);
        let ku_off = languages(&kp_off, program, unit_plan.units(), None, &lift, &mut fuel);
        assert_eq!(ku_off.counts().units, 0);

        // Structural facade facts checks
        assert!(kp_off.facts().is_structural_facade(cid("Lp/UtilFacade;")));
        assert!(!kp_off.facts().is_structural_facade(cid("Lp/PlainObj;")));
        assert!(!kp_off.facts().is_structural_facade(cid("Lp/PlainJava;")));
        assert!(!kp_off.facts().is_structural_facade(cid("Lp/AbstractBase;")));

        // Mode: Auto
        let opts_auto = KotlinOptions {
            stripped: StrippedKotlinMode::Auto,
            ..KotlinOptions::default()
        };
        let mut fuel = Fuel::new(opts_auto.budgets.plan);
        let kp_auto = plan(program, &opts_auto, &lift, &mut fuel);
        let ku_auto = languages(&kp_auto, program, unit_plan.units(), None, &lift, &mut fuel);

        let util_u = unit_plan.unit_of(cid("Lp/UtilFacade;")).unwrap();
        let plain_u = unit_plan.unit_of(cid("Lp/PlainJava;")).unwrap();
        let eq_u = unit_plan.unit_of(cid("Lp/EqOnly;")).unwrap();
        let obj_u = unit_plan.unit_of(cid("Lp/PlainObj;")).unwrap();
        let nb_u = unit_plan.unit_of(cid("Lp/NoBranch;")).unwrap();

        assert!(ku_auto.is_candidate(util_u));
        assert!(
            ku_auto.is_kotlin_unit(util_u),
            "structural facade with Unit signal must stay Kotlin: {:?}",
            ku_auto.language(util_u)
        );
        assert!(ku_auto.is_candidate(nb_u));
        assert!(!ku_auto.is_candidate(plain_u));
        assert!(!ku_auto.is_candidate(eq_u));
        assert!(!ku_auto.is_candidate(obj_u));

        // Mode: All (strong runtime present -> EqOnly & PlainObj also promoted, PlainJava still NOT)
        let opts_all = KotlinOptions {
            stripped: StrippedKotlinMode::All,
            ..KotlinOptions::default()
        };
        let mut fuel = Fuel::new(opts_all.budgets.plan);
        let kp_all = plan(program, &opts_all, &lift, &mut fuel);
        let ku_all = languages(&kp_all, program, unit_plan.units(), None, &lift, &mut fuel);

        assert!(ku_all.is_candidate(util_u));
        assert!(ku_all.is_candidate(eq_u));
        assert!(ku_all.is_candidate(obj_u));
        assert!(
            ku_all.is_kotlin_unit(obj_u),
            "object promoted under All must stay Kotlin: {:?}",
            ku_all.language(obj_u)
        );
        assert!(!ku_all.is_candidate(plain_u));
    });
}

#[test]
fn goal2_pure_java_dex_has_zero_candidates_under_all_stripped_modes() {
    // Pure Java DEX with NO `Unit`/`FunctionFamily`/`Continuation`/`Composer`, only a Java
    // `$SwitchMap`-like MappingClass and a singleton `INSTANCE` class: must report 0 candidates
    // under `Off`, `Auto`, AND `All`.
    let mut dex = MiniDex::default();
    dex.extra_types.push("[I".into());
    dex.extra_types.push("Lp/JavaEnum;".into());

    dex.classes.push(MiniClass {
        desc: "Lp/JavaHost;".into(),
        access: 0x0011,
        ..MiniClass::default()
    });
    dex.classes.push(MiniClass {
        desc: "Lp/JavaHost$1;".into(),
        access: 0x1010, // synthetic final (javac $SwitchMap shape)
        fields: vec![MiniField {
            name: "$SwitchMap$p$JavaEnum".into(),
            ty: "[I".into(),
            access: 0x1018, // synthetic static final
        }],
        methods: vec![MiniMethod {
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
                    DexPatch::Method("Lp/JavaEnum;".into(), "ordinal".into(), "I".into(), vec![]),
                ),
                (
                    5,
                    DexPatch::Field(
                        "Lp/JavaHost$1;".into(),
                        "$SwitchMap$p$JavaEnum".into(),
                        "[I".into(),
                    ),
                ),
            ],
        }],
        ..MiniClass::default()
    });

    let bytes = dex.build();
    run_mini_dex(&bytes, |program| {
        let unit_plan = plan_util::build_units(program);
        let lift = |m| plan_util::lift_method(program, m);
        for mode in [
            StrippedKotlinMode::Off,
            StrippedKotlinMode::Auto,
            StrippedKotlinMode::All,
        ] {
            let opts = KotlinOptions {
                stripped: mode,
                ..KotlinOptions::default()
            };
            let mut fuel = Fuel::new(opts.budgets.plan);
            let kp = plan(program, &opts, &lift, &mut fuel);
            let ku = languages(&kp, program, unit_plan.units(), None, &lift, &mut fuel);
            assert_eq!(
                ku.counts().units,
                0,
                "pure Java DEX must have 0 candidates under {mode:?}"
            );
        }
    });
}

// ---------------------------------------------------------------------------
// Goal 2: Structural companion detection + CompanionPass folding + `$stable`
// ---------------------------------------------------------------------------

#[test]
fn goal2_structural_companion_and_compose_stable() {
    let mut dex = MiniDex::default();

    // Runtime markers: `DefaultConstructorMarker`, `Unit`, `Composer`
    dex.classes.push(MiniClass {
        desc: "Lkotlin/jvm/internal/DefaultConstructorMarker;".into(),
        access: 0x0011,
        methods: vec![MiniMethod {
            name: "<init>".into(),
            proto: ("V".into(), Vec::new()),
            access: 0x10002,
            registers: 1,
            ins: 1,
            outs: 0,
            insns: vec![0x000e],
            patches: Vec::new(),
        }],
        ..MiniClass::default()
    });
    dex.classes.push(MiniClass {
        desc: "Landroidx/compose/runtime/Composer;".into(),
        access: 0x0601,
        ..MiniClass::default()
    });

    // Metadata-less outer class `Lp/Host;` with structural companion `Lp/Host$a;`
    dex.classes.push(MiniClass {
        desc: "Lp/Host;".into(),
        access: 0x0011,
        fields: vec![MiniField {
            name: "a".into(),
            ty: "Lp/Host$a;".into(),
            access: 0x0019, // public static final
        }],
        methods: vec![
            MiniMethod {
                name: "<clinit>".into(),
                proto: ("V".into(), Vec::new()),
                access: 0x10008,
                registers: 2,
                ins: 0,
                outs: 2,
                // new-instance v0, Lp/Host$a;
                // const/4 v1, 0
                // invoke-direct {v0, v1}, Lp/Host$a;-><init>(DefaultConstructorMarker)V
                // sput-object v0, Lp/Host;->a:Lp/Host$a;
                // return-void
                insns: vec![
                    0x0022, 0x0000, 0x0112, 0x2070, 0x0000, 0x0010, 0x0069, 0x0000, 0x000e,
                ],
                patches: vec![
                    (1, DexPatch::Type("Lp/Host$a;".into())),
                    (
                        4,
                        DexPatch::Method(
                            "Lp/Host$a;".into(),
                            "<init>".into(),
                            "V".into(),
                            vec!["Lkotlin/jvm/internal/DefaultConstructorMarker;".into()],
                        ),
                    ),
                    (
                        7,
                        DexPatch::Field("Lp/Host;".into(), "a".into(), "Lp/Host$a;".into()),
                    ),
                ],
            },
            MiniMethod {
                name: "useComp".into(),
                proto: ("Lp/Host$a;".into(), Vec::new()),
                access: 0x0001,
                registers: 2,
                ins: 1,
                outs: 0,
                insns: vec![0x0062, 0x0000, 0x0011],
                patches: vec![(
                    1,
                    DexPatch::Field("Lp/Host;".into(), "a".into(), "Lp/Host$a;".into()),
                )],
            },
        ],
        ..MiniClass::default()
    });
    dex.classes.push(MiniClass {
        desc: "Lp/Host$a;".into(),
        access: 0x0011,
        methods: vec![
            MiniMethod {
                name: "<init>".into(),
                proto: ("V".into(), Vec::new()),
                access: 0x10002, // private constructor
                registers: 1,
                ins: 1,
                outs: 0,
                insns: vec![0x000e],
                patches: Vec::new(),
            },
            MiniMethod {
                name: "<init>".into(),
                proto: (
                    "V".into(),
                    vec!["Lkotlin/jvm/internal/DefaultConstructorMarker;".into()],
                ),
                access: 0x11001, // public synthetic constructor
                registers: 2,
                ins: 2,
                outs: 1,
                // invoke-direct {v0}, Lp/Host$a;-><init>()V; return-void
                insns: vec![0x1070, 0x0000, 0x0000, 0x000e],
                patches: vec![(
                    1,
                    DexPatch::Method("Lp/Host$a;".into(), "<init>".into(), "V".into(), vec![]),
                )],
            },
        ],
        ..MiniClass::default()
    });

    // Metadata-less Compose class `Lp/UiModel;` with R8-renamed `$stable` field `a:I` written in `<clinit>`
    dex.classes.push(MiniClass {
        desc: "Lp/UiModel;".into(),
        access: 0x0011,
        fields: vec![MiniField {
            name: "a".into(),
            ty: "I".into(),
            access: 0x0019, // public static final int
        }],
        methods: vec![
            MiniMethod {
                name: "<clinit>".into(),
                proto: ("V".into(), Vec::new()),
                access: 0x10008,
                registers: 1,
                ins: 0,
                outs: 0,
                // const/4 v0, 0; sput v0, Lp/UiModel;->a:I; return-void
                insns: vec![0x0012, 0x0067, 0x0000, 0x000e],
                patches: vec![(
                    2,
                    DexPatch::Field("Lp/UiModel;".into(), "a".into(), "I".into()),
                )],
            },
            MiniMethod {
                name: "render".into(),
                proto: (
                    "V".into(),
                    vec!["Landroidx/compose/runtime/Composer;".into(), "I".into()],
                ),
                access: 0x0001,
                registers: 3,
                ins: 3,
                outs: 0,
                insns: vec![0x000e],
                patches: Vec::new(),
            },
        ],
        ..MiniClass::default()
    });

    let bytes = dex.build();
    run_mini_dex(&bytes, |program| {
        let base_plan = plan_util::build_units(program);
        let lift = |m| plan_util::lift_method(program, m);
        let cid = |d: &str| {
            program
                .class_id(program.symbols().lookup_type(d).unwrap())
                .unwrap()
        };
        let host_cid = cid("Lp/Host;");
        let comp_cid = cid("Lp/Host$a;");
        let ui_cid = cid("Lp/UiModel;");

        // Under Off: `companions()` untouched, 0 candidates!
        let opts_off = KotlinOptions::default();
        let mut fuel = Fuel::new(opts_off.budgets.plan);
        let kp_off = plan(program, &opts_off, &lift, &mut fuel);
        let ku_off = languages(&kp_off, program, base_plan.units(), None, &lift, &mut fuel);
        assert!(kp_off.facts().companions().is_empty());
        assert_eq!(
            kp_off.facts().structural_companions().get(&comp_cid),
            Some(&host_cid)
        );
        assert_eq!(ku_off.counts().units, 0);

        // Under Auto: Host + Host$a promoted & stays Kotlin; UiModel passes `$stable` `<clinit>`!
        let opts_auto = KotlinOptions {
            stripped: StrippedKotlinMode::Auto,
            ..KotlinOptions::default()
        };
        let mut fuel = Fuel::new(opts_auto.budgets.plan);
        let kp = plan(program, &opts_auto, &lift, &mut fuel);
        let ku = languages(&kp, program, base_plan.units(), None, &lift, &mut fuel);

        let host_u = base_plan.unit_of(host_cid).unwrap();
        assert!(
            ku.is_kotlin_unit(host_u),
            "metadata-less class with structural companion must stay Kotlin: {:?}",
            ku.language(host_u)
        );

        // Verify `clinit_plan_check` accepts `$stable` on metadata-less `UiModel` under `Auto`!
        let ui_u = base_plan.unit_of(ui_cid).unwrap();
        assert!(ku.is_candidate(ui_u));
        // `UiModel` must NOT fail with `clinit: unplaceable static field a`!
        let ui_lang = ku.language(ui_u).unwrap();
        assert!(
            !ui_lang
                .reasons
                .iter()
                .any(|r| r.as_str().contains("clinit: unplaceable static field")),
            "Compose $stable on stripped class must pass clinit_plan_check: {:?}",
            ui_lang.reasons
        );

        // Verify `CompanionPass` folds `Host$a` cleanly on a synthetic `UnitAst`!
        let host_def = program.get_class_by_id(host_cid).unwrap();
        let comp_def = program.get_class_by_id(comp_cid).unwrap();
        let host_field = host_def.fields[0].id;
        let host_clinit = host_def.methods[0].id;
        let host_use = host_def.methods[1].id;
        let comp_ctor0 = comp_def.methods[0].id;
        let comp_ctor1 = comp_def.methods[1].id;

        let mut host_ast = ClassAst::new(host_cid, host_def.ty, host_def.access);
        host_ast.members.push(MemberAst::Field(FieldAst::new(
            host_field,
            AccessFlags(0x0019),
            JType::class(comp_def.ty),
        )));
        let mut cl_m = MethodAst::new(
            host_clinit,
            MethodKind::StaticInit,
            AccessFlags(0x10008),
            JType::VOID,
        );
        cl_m.body.stmts.push(Stmt::Expr(Expr::synth(
            ExprKind::Assign {
                target: Box::new(Expr::synth(
                    ExprKind::Field {
                        obj: None,
                        field: host_field,
                    },
                    JType::class(comp_def.ty),
                )),
                op: None,
                value: Box::new(Expr::synth(
                    ExprKind::New {
                        ty: JType::class(comp_def.ty),
                        ctor: Some(comp_ctor1),
                        outer: None,
                        args: vec![Expr::lit(Literal::Null, JType::Null)],
                        body: None,
                    },
                    JType::class(comp_def.ty),
                )),
            },
            JType::class(comp_def.ty),
        )));
        host_ast.members.push(MemberAst::Method(cl_m));
        let mut use_m = MethodAst::new(
            host_use,
            MethodKind::Instance,
            AccessFlags(0x0001),
            JType::class(comp_def.ty),
        );
        use_m.body.stmts.push(Stmt::Return(Some(Expr::synth(
            ExprKind::Field {
                obj: None,
                field: host_field,
            },
            JType::class(comp_def.ty),
        ))));
        host_ast.members.push(MemberAst::Method(use_m));
        host_ast.members.push(MemberAst::Class(comp_cid));

        let mut comp_ast = ClassAst::new(comp_cid, comp_def.ty, comp_def.access);
        comp_ast.members.push(MemberAst::Method(MethodAst::new(
            comp_ctor0,
            MethodKind::Constructor,
            AccessFlags(0x10002),
            JType::VOID,
        )));
        let mut c1 = MethodAst::new(
            comp_ctor1,
            MethodKind::Constructor,
            AccessFlags(0x11001),
            JType::VOID,
        );
        let marker_ty = program
            .symbols()
            .lookup_type("Lkotlin/jvm/internal/DefaultConstructorMarker;")
            .unwrap();
        let p0_local = c1
            .body
            .add_local(LocalDecl::param(JType::class(marker_ty)))
            .expect("add_local");
        c1.params.push(dexrs_ast::JParam {
            local: p0_local,
            annotations: Vec::new(),
        });
        comp_ast.members.push(MemberAst::Method(c1));

        let mut unit = UnitAst::new(host_cid, vec![host_ast, comp_ast]);

        let planned = KotlinPlanned {
            program: kp,
            units: ku,
        };
        let full_plan = base_plan.with_kotlin(Arc::new(planned));
        let sigs = UnitSignatures::default();
        let facts = UnitFacts {
            program,
            plan: &full_plan,
            sigs: &sigs,
            methods: &[],
            lift_other: &lift,
            unit: host_u,
        };
        let comp_pass = passes()
            .iter()
            .find(|r| r.name() == "companion")
            .unwrap()
            .pass();
        let mut pfuel = Fuel::new(100_000);
        let _ = run_fixpoint(&mut unit, &facts, &[comp_pass], &mut pfuel);

        let comp_after = unit.class(comp_cid).unwrap();
        assert!(
            matches!(
                comp_after.kotlin.as_deref().map(|k| &k.kind),
                Some(KClassKind::Companion(Some(_)))
            ),
            "expected named companion, got {:?}",
            comp_after.kotlin.as_deref().map(|k| &k.kind)
        );
        let host_after = unit.class(host_cid).unwrap();
        assert_eq!(
            host_after.kotlin.as_deref().and_then(|k| k.companion),
            Some(comp_cid)
        );
        assert!(
            host_after.fields().next().unwrap().hidden.is_some(),
            "outer companion singleton field must be hidden"
        );
        // `useComp()` should rewrite `Host.a` to `ObjectRef(Host$a)`.
        let use_after = host_after.methods().find(|m| m.id == host_use).unwrap();
        assert!(matches!(
            use_after.body.stmts.first(),
            Some(Stmt::Return(Some(Expr { kind: ExprKind::ObjectRef(ty), .. }))) if *ty == comp_def.ty
        ));
    });
}

// ---------------------------------------------------------------------------
// Blind-review regression tests: reversed checkNotNull, structural companion
// negative guards, and stripped Compose $stable negative guards.
// ---------------------------------------------------------------------------

#[test]
fn blind_review_reversed_check_not_null_and_stripped_guards() {
    let mut dex = MiniDex::default();

    // Runtime markers: Composer + reversed checkNotNull(String, Object)V.
    dex.classes.push(MiniClass {
        desc: "Landroidx/compose/runtime/Composer;".into(),
        access: 0x0601,
        ..MiniClass::default()
    });
    dex.classes.push(MiniClass {
        desc: "Lp/Intr;".into(),
        access: 0x0011,
        methods: vec![MiniMethod {
            name: "r".into(),
            proto: (
                "V".into(),
                vec!["Ljava/lang/String;".into(), "Ljava/lang/Object;".into()],
            ),
            access: 0x0009,
            // v1 = msg (String), v2 = obj (Object), v0 = NPE
            // 0: if-nez v2, +6 (to 6: return-void)
            // 2: new-instance v0, Ljava/lang/NullPointerException;
            // 4: invoke-direct {v0, v1}, NullPointerException.<init>(String)V
            // 7: throw v0
            // 8: return-void
            registers: 3,
            ins: 2,
            outs: 2,
            insns: vec![
                0x0239, 0x0008, // if-nez v2, +8 (idx 0 -> idx 8)
                0x0022, 0x0000, // new-instance v0, NPE (patch idx 3)
                0x2070, 0x0000,
                0x0010, // invoke-direct {v0, v1}, NPE.<init>(String)V (patch idx 5)
                0x0027, // throw v0 (idx 7)
                0x000e, // return-void (idx 8)
            ],
            patches: vec![
                (3, DexPatch::Type("Ljava/lang/NullPointerException;".into())),
                (
                    5,
                    DexPatch::Method(
                        "Ljava/lang/NullPointerException;".into(),
                        "<init>".into(),
                        "V".into(),
                        vec!["Ljava/lang/String;".into()],
                    ),
                ),
            ],
        }],
        ..MiniClass::default()
    });

    // Target class using reversed checkNotNull(String, Object)V.
    dex.classes.push(MiniClass {
        desc: "Lp/CastUser;".into(),
        access: 0x0011,
        meta: Some(class_meta("p/CastUser", 6)),
        methods: vec![MiniMethod {
            name: "cast".into(),
            proto: (
                "Ljava/lang/String;".into(),
                vec!["Ljava/lang/Object;".into()],
            ),
            access: 0x0009,
            registers: 1,
            ins: 1,
            outs: 0,
            insns: vec![0x0011],
            patches: Vec::new(),
        }],
        ..MiniClass::default()
    });

    // Negative structural companion 1: plain Java `Lp/JavaOuter;` holding `INSTANCE: Lp/JavaOuter$Inner;`
    // with private `<init>()` and NO DefaultConstructorMarker.
    dex.classes.push(MiniClass {
        desc: "Lp/JavaOuter;".into(),
        access: 0x0011,
        fields: vec![MiniField {
            name: "INSTANCE".into(),
            ty: "Lp/JavaOuter$Inner;".into(),
            access: 0x0019,
        }],
        methods: vec![MiniMethod {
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
                (1, DexPatch::Type("Lp/JavaOuter$Inner;".into())),
                (
                    3,
                    DexPatch::Method(
                        "Lp/JavaOuter$Inner;".into(),
                        "<init>".into(),
                        "V".into(),
                        vec![],
                    ),
                ),
                (
                    6,
                    DexPatch::Field(
                        "Lp/JavaOuter;".into(),
                        "INSTANCE".into(),
                        "Lp/JavaOuter$Inner;".into(),
                    ),
                ),
            ],
        }],
        ..MiniClass::default()
    });
    dex.classes.push(MiniClass {
        desc: "Lp/JavaOuter$Inner;".into(),
        access: 0x0011,
        methods: vec![MiniMethod {
            name: "<init>".into(),
            proto: ("V".into(), Vec::new()),
            access: 0x10002,
            registers: 1,
            ins: 1,
            outs: 0,
            insns: vec![0x000e],
            patches: Vec::new(),
        }],
        ..MiniClass::default()
    });

    // Negative structural companion 2: Kotlin `object` (`Lp/ObjOuter;`) with `INSTANCE: Lp/ObjOuter;`
    // AND nested `Companion: Lp/ObjOuter$Companion;` must NOT get a structural companion.
    dex.classes.push(MiniClass {
        desc: "Lp/ObjOuter;".into(),
        access: 0x0011,
        fields: vec![
            MiniField {
                name: "INSTANCE".into(),
                ty: "Lp/ObjOuter;".into(),
                access: 0x0019,
            },
            MiniField {
                name: "Companion".into(),
                ty: "Lp/ObjOuter$Companion;".into(),
                access: 0x0019,
            },
        ],
        methods: vec![
            MiniMethod {
                name: "<init>".into(),
                proto: ("V".into(), Vec::new()),
                access: 0x10002,
                registers: 1,
                ins: 1,
                outs: 0,
                insns: vec![0x000e],
                patches: Vec::new(),
            },
            MiniMethod {
                name: "<clinit>".into(),
                proto: ("V".into(), Vec::new()),
                access: 0x10008,
                registers: 1,
                ins: 0,
                outs: 1,
                insns: vec![
                    0x0022, 0x0000, 0x1070, 0x0000, 0x0000, 0x0069, 0x0000, 0x0022, 0x0000, 0x1070,
                    0x0000, 0x0000, 0x0069, 0x0000, 0x000e,
                ],
                patches: vec![
                    (1, DexPatch::Type("Lp/ObjOuter;".into())),
                    (
                        3,
                        DexPatch::Method(
                            "Lp/ObjOuter;".into(),
                            "<init>".into(),
                            "V".into(),
                            vec![],
                        ),
                    ),
                    (
                        6,
                        DexPatch::Field(
                            "Lp/ObjOuter;".into(),
                            "INSTANCE".into(),
                            "Lp/ObjOuter;".into(),
                        ),
                    ),
                    (8, DexPatch::Type("Lp/ObjOuter$Companion;".into())),
                    (
                        10,
                        DexPatch::Method(
                            "Lp/ObjOuter$Companion;".into(),
                            "<init>".into(),
                            "V".into(),
                            vec![],
                        ),
                    ),
                    (
                        13,
                        DexPatch::Field(
                            "Lp/ObjOuter;".into(),
                            "Companion".into(),
                            "Lp/ObjOuter$Companion;".into(),
                        ),
                    ),
                ],
            },
        ],
        ..MiniClass::default()
    });
    dex.classes.push(MiniClass {
        desc: "Lp/ObjOuter$Companion;".into(),
        access: 0x0011,
        methods: vec![MiniMethod {
            name: "<init>".into(),
            proto: ("V".into(), Vec::new()),
            access: 0x10002,
            registers: 1,
            ins: 1,
            outs: 0,
            insns: vec![0x000e],
            patches: Vec::new(),
        }],
        ..MiniClass::default()
    });

    // Negative stripped `$stable`: `public static final int VERSION = 8` read by a non-`<clinit>`
    // user method `getVersion()` must NOT be accepted as `$stable`.
    dex.classes.push(MiniClass {
        desc: "Lp/Versioned;".into(),
        access: 0x0011,
        fields: vec![MiniField {
            name: "VERSION".into(),
            ty: "I".into(),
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
                // const/16 v0, 8; sput v0, Lp/Versioned;->VERSION:I; return-void
                insns: vec![0x0013, 0x0008, 0x0067, 0x0000, 0x000e],
                patches: vec![(
                    3,
                    DexPatch::Field("Lp/Versioned;".into(), "VERSION".into(), "I".into()),
                )],
            },
            MiniMethod {
                name: "getVersion".into(),
                proto: ("I".into(), Vec::new()),
                access: 0x0001,
                registers: 2,
                ins: 1,
                outs: 0,
                // sget v0, Lp/Versioned;->VERSION:I; return v0
                insns: vec![0x0060, 0x0000, 0x000f],
                patches: vec![(
                    1,
                    DexPatch::Field("Lp/Versioned;".into(), "VERSION".into(), "I".into()),
                )],
            },
            MiniMethod {
                name: "render".into(),
                proto: (
                    "V".into(),
                    vec!["Landroidx/compose/runtime/Composer;".into(), "I".into()],
                ),
                access: 0x0001,
                registers: 3,
                ins: 3,
                outs: 0,
                insns: vec![0x000e],
                patches: Vec::new(),
            },
        ],
        ..MiniClass::default()
    });

    let bytes = dex.build();
    run_mini_dex(&bytes, |program| {
        let base_plan = plan_util::build_units(program);
        let lift = |m| plan_util::lift_method(program, m);
        let opts = KotlinOptions {
            stripped: StrippedKotlinMode::Auto,
            ..KotlinOptions::default()
        };
        let mut fuel = Fuel::new(opts.budgets.plan);
        let kp = plan(program, &opts, &lift, &mut fuel);
        let ku = languages(&kp, program, base_plan.units(), None, &lift, &mut fuel);

        let cid = |d: &str| {
            program
                .class_id(program.symbols().lookup_type(d).unwrap())
                .unwrap()
        };

        // 1. Plain Java `JavaOuter$Inner` with `INSTANCE` field must NOT be a structural companion.
        let inner_cid = cid("Lp/JavaOuter$Inner;");
        assert!(
            !kp.facts().structural_companions().contains_key(&inner_cid),
            "plain Java Outer$Inner singleton holder must NOT be a structural companion"
        );

        // 2. Kotlin `object` (`ObjOuter`) must NOT acquire a structural companion.
        let obj_outer_cid = cid("Lp/ObjOuter;");
        let obj_comp_cid = cid("Lp/ObjOuter$Companion;");
        assert!(kp.facts().objects().contains(&obj_outer_cid));
        assert!(
            !kp.facts()
                .structural_companions()
                .contains_key(&obj_comp_cid),
            "Kotlin object must NOT get a structural companion"
        );

        // 3. `Versioned.VERSION = 8` read by `getVersion()` must fail `clinit_plan_check`
        //    (NOT treated as Compose `$stable`).
        let ver_u = base_plan.unit_of(cid("Lp/Versioned;")).unwrap();
        let ver_lang = ku
            .language(ver_u)
            .expect("Versioned is composable candidate");
        assert!(
            ver_lang.reasons.iter().any(|r| r
                .as_str()
                .contains("clinit: unplaceable static field VERSION")),
            "user-read VERSION = 8 must NOT be treated as Compose $stable: {:?}",
            ver_lang.reasons
        );

        // 4. Reversed `checkNotNull(String, Object)V` must fold NonNullCast cleanly!
        let intr_cid = cid("Lp/Intr;");
        let intr_m = program.get_class_by_id(intr_cid).unwrap().methods[0].id;
        assert_eq!(
            kp.runtime().role_of_method(intr_m),
            Some(dexrs_kotlin::RuntimeRole::CheckNotNullMessage),
            "reversed checkNotNull(String, Object)V must resolve to CheckNotNullMessage"
        );
        let cast_cid = cid("Lp/CastUser;");
        let cast_def = program.get_class_by_id(cast_cid).unwrap();
        let cast_mid = cast_def.methods[0].id;
        let cast_u = base_plan.unit_of(cast_cid).unwrap();
        let str_ty = program.symbols().lookup_type("Ljava/lang/String;").unwrap();
        let obj_ty = program.object_type();

        let mut cls_ast = ClassAst::new(cast_cid, cast_def.ty, cast_def.access);
        let mut m_ast = MethodAst::new(
            cast_mid,
            MethodKind::Static,
            AccessFlags(0x0009),
            JType::class(str_ty),
        );
        let p0 = m_ast
            .body
            .add_local(LocalDecl::param(JType::class(obj_ty)))
            .unwrap();
        m_ast.params.push(dexrs_ast::JParam {
            local: p0,
            annotations: Vec::new(),
        });
        // Reversed argument order: (msg: String, obj: Object)
        m_ast.body.stmts.push(Stmt::Expr(Expr::synth(
            ExprKind::Call {
                recv: None,
                target: dexrs_ir::InvokeTarget::Method(intr_m),
                kind: dexrs_ir::InvokeKind::Static,
                type_args: Vec::new(),
                args: vec![
                    Expr::lit(
                        Literal::Str("null cannot be cast to non-null type kotlin.String".into()),
                        JType::class(str_ty),
                    ),
                    Expr::local(p0, JType::class(obj_ty)),
                ],
            },
            JType::VOID,
        )));
        m_ast.body.stmts.push(Stmt::Return(Some(Expr::synth(
            ExprKind::Cast {
                ty: JType::class(str_ty),
                e: Box::new(Expr::local(p0, JType::class(obj_ty))),
            },
            JType::class(str_ty),
        ))));
        cls_ast.members.push(MemberAst::Method(m_ast));

        let mut unit = UnitAst::new(cast_cid, vec![cls_ast]);
        let planned = KotlinPlanned {
            program: kp,
            units: ku,
        };
        let full_plan = base_plan.with_kotlin(Arc::new(planned));
        let sigs = UnitSignatures::default();
        let facts = UnitFacts {
            program,
            plan: &full_plan,
            sigs: &sigs,
            methods: &[],
            lift_other: &lift,
            unit: cast_u,
        };
        let nnc_pass = passes()
            .iter()
            .find(|r| r.name() == "non-null cast")
            .unwrap()
            .pass();
        let mut pfuel = Fuel::new(100_000);
        let _ = run_fixpoint(&mut unit, &facts, &[nnc_pass], &mut pfuel);
        let after_m = unit.class(cast_cid).unwrap().methods().next().unwrap();
        assert_eq!(
            after_m.body.stmts.len(),
            1,
            "reversed checkNotNull statement must be folded into the following cast: {:?}",
            after_m.body.stmts
        );
    });
}

// ---------------------------------------------------------------------------
// Real APK check: hink MUST report 0 candidates under Off, Auto, and All
// ---------------------------------------------------------------------------

#[test]
#[ignore = "real-application APK test (set DEXRS_APKS)"]
fn apk_hink_zero_candidates_under_stripped_modes() {
    let apk = std::env::var("DEXRS_APKS").ok().and_then(|env| {
        env.split(':')
            .filter(|s| !s.is_empty())
            .map(std::path::PathBuf::from)
            .find(|p| {
                p.file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| n.contains("hink"))
                    && p.is_file()
            })
    });
    let Some(apk) = apk else {
        eprintln!("skipping apk_hink_zero_candidates_under_stripped_modes: hink APK not found");
        return;
    };
    plan_util::with_program(&apk, |program| {
        let unit_plan = plan_util::build_units(program);
        let lift = |m| plan_util::lift_method(program, m);
        for mode in [
            StrippedKotlinMode::Off,
            StrippedKotlinMode::Auto,
            StrippedKotlinMode::All,
        ] {
            let opts = KotlinOptions {
                stripped: mode,
                ..KotlinOptions::default()
            };
            let mut fuel = Fuel::new(opts.budgets.plan);
            let kp = plan(program, &opts, &lift, &mut fuel);
            let ku = languages(&kp, program, unit_plan.units(), None, &lift, &mut fuel);
            assert_eq!(
                ku.counts().units,
                0,
                "hink must have 0 Kotlin candidates under {mode:?}"
            );
        }
    });
}
