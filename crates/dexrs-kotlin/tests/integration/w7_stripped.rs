//! Regression tests for Wave 7 Unit 2 (`w7-stripped-clinit`):
//! - Stripped structural facade `<clinit>` placement (including `final` primitive/String constants
//!   and single-use temp local bindings `var x = e; f = C(x);` folded into `f.init` +
//!   `JavaFold::FieldInit` + `HideKind::Pass("field initialisers")`).
//! - Stripped ctor-less `object` recovery (`public final class X { public static final X a = new X(); }`
//!   with R8-deleted empty `private <init>()V`), preserving JVM supertypes and modality.
//! - Stripped Compose `$stable` (literal and R8-renamed) field hiding and `Parcelable.CREATOR`
//!   companion placement (both from visible `<clinit>` and from `FieldInit`-pre-folded `f.init`).
//! - Negative safety tests (non-Object superclass, multiple self-typed fields, user-read `int`
//!   constant, package-private / multi-write facade fields, and `StrippedKotlinMode::Off` unchanged).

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
    ClassAst, ConcatMode, Expr, ExprKind, FacadeDecl, FacadeKind, FieldAst, GroupId, HideKind,
    JType, JavaFold, JvmDefaultMode, KClassKind, KotlinHide, KotlinUnit, Literal, LocalDecl,
    MemberAst, MethodAst, MethodKind, Stmt, UnitAst,
};
use dexrs_format::Dex;
use dexrs_format::bytes::encode_uleb128;
use dexrs_format::header::adler32;
use dexrs_idioms::{UnitFacts, run_fixpoint};
use dexrs_ir::{Fuel, InvokeKind, InvokeTarget};
use dexrs_kotlin::{KotlinOptions, KotlinPlanned, StrippedKotlinMode, languages, passes, plan};
use dexrs_model::{AccessFlags, Program, Role};
use dexrs_types::UnitSignatures;

use common::plan_util;

// ---------------------------------------------------------------------------
// Minimal DEX 035 builder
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

struct MiniClass {
    desc: String,
    super_desc: Option<String>,
    interfaces: Vec<String>,
    access: u32,
    fields: Vec<MiniField>,
    methods: Vec<MiniMethod>,
}

impl Default for MiniClass {
    fn default() -> Self {
        Self {
            desc: String::new(),
            super_desc: Some("Ljava/lang/Object;".to_owned()),
            interfaces: Vec::new(),
            access: 0x0011,
            fields: Vec::new(),
            methods: Vec::new(),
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

        let mut class_data_offs = Vec::with_capacity(self.classes.len());
        for c in &self.classes {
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
        for (i, ((c, &iface_off), &cd_off)) in self
            .classes
            .iter()
            .zip(&class_iface_offs)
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
            u32_at(&mut out, at + 16, u32::MAX);
            u32_at(&mut out, at + 20, 0);
            u32_at(&mut out, at + 24, cd_off);
            u32_at(&mut out, at + 28, 0);
        }

        out.extend(data);
        let checksum = adler32(&out[12..]);
        u32_at(&mut out, 8, checksum);
        out
    }
}

fn push_minimal_kotlin_runtime(dex: &mut MiniDex) {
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
// 1. Structural facade `<clinit>` placement & `InitPass` folding
// ---------------------------------------------------------------------------

#[test]
fn stripped_structural_facade_clinit_folds_into_field_inits() {
    let mut dex = MiniDex::default();
    push_minimal_kotlin_runtime(&mut dex);

    dex.classes.push(MiniClass {
        desc: "Lp/Box;".into(),
        access: 0x0011,
        methods: vec![MiniMethod {
            name: "<init>".into(),
            proto: ("V".into(), vec!["I".into()]),
            access: 0x10001,
            registers: 2,
            ins: 2,
            outs: 0,
            insns: vec![0x000e],
            patches: Vec::new(),
        }],
        ..MiniClass::default()
    });

    // Positive: metadata-less structural facade `Lp/Fac;` initializing `a: Int = 42` and
    // `b: Box = Box(a)` in `<clinit>`.
    dex.classes.push(MiniClass {
        desc: "Lp/Fac;".into(),
        access: 0x0011,
        fields: vec![
            MiniField {
                name: "a".into(),
                ty: "I".into(),
                access: 0x0019, // public static final
            },
            MiniField {
                name: "b".into(),
                ty: "Lp/Box;".into(),
                access: 0x0019,
            },
        ],
        methods: vec![
            MiniMethod {
                name: "<clinit>".into(),
                proto: ("V".into(), Vec::new()),
                access: 0x10008,
                registers: 2,
                ins: 0,
                outs: 2,
                // const/16 v0, 42; sput v0, Lp/Fac;->a:I;
                // new-instance v1, Lp/Box;; invoke-direct {v1, v0}, Lp/Box;-><init>(I)V;
                // sput-object v1, Lp/Fac;->b:Lp/Box;; return-void
                insns: vec![
                    0x0013, 0x002a, 0x0067, 0x0000, 0x0122, 0x0000, 0x2070, 0x0000, 0x0001, 0x0169,
                    0x0000, 0x000e,
                ],
                patches: vec![
                    (3, DexPatch::Field("Lp/Fac;".into(), "a".into(), "I".into())),
                    (5, DexPatch::Type("Lp/Box;".into())),
                    (
                        7,
                        DexPatch::Method(
                            "Lp/Box;".into(),
                            "<init>".into(),
                            "V".into(),
                            vec!["I".into()],
                        ),
                    ),
                    (
                        10,
                        DexPatch::Field("Lp/Fac;".into(), "b".into(), "Lp/Box;".into()),
                    ),
                ],
            },
            MiniMethod {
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
            },
        ],
        ..MiniClass::default()
    });

    // Negative: structural facade with a package-private static field `p` -> must be refused.
    dex.classes.push(MiniClass {
        desc: "Lp/PkgFac;".into(),
        access: 0x0011,
        fields: vec![MiniField {
            name: "p".into(),
            ty: "I".into(),
            access: 0x0018, // package-private static final
        }],
        methods: vec![
            MiniMethod {
                name: "<clinit>".into(),
                proto: ("V".into(), Vec::new()),
                access: 0x10008,
                registers: 1,
                ins: 0,
                outs: 0,
                insns: vec![0x0013, 0x0007, 0x0067, 0x0000, 0x000e],
                patches: vec![(
                    3,
                    DexPatch::Field("Lp/PkgFac;".into(), "p".into(), "I".into()),
                )],
            },
            MiniMethod {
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

        // Under Off: neither is a candidate.
        let opts_off = KotlinOptions::default();
        let mut fuel = Fuel::new(opts_off.budgets.plan);
        let kp_off = plan(program, &opts_off, &lift, &mut fuel);
        let ku_off = languages(&kp_off, program, base_plan.units(), None, &lift, &mut fuel);
        assert_eq!(ku_off.counts().units, 0);

        // Under Auto: `Fac` is Kotlin, `PkgFac` is refused.
        let opts_auto = KotlinOptions {
            stripped: StrippedKotlinMode::Auto,
            ..KotlinOptions::default()
        };
        let mut fuel = Fuel::new(opts_auto.budgets.plan);
        let kp = plan(program, &opts_auto, &lift, &mut fuel);
        let ku = languages(&kp, program, base_plan.units(), None, &lift, &mut fuel);

        let fac_cid = cid("Lp/Fac;");
        let fac_u = base_plan.unit_of(fac_cid).unwrap();
        assert!(
            ku.is_kotlin_unit(fac_u),
            "stripped structural facade with straight-line <clinit> must be Kotlin: {:?}",
            ku.language(fac_u)
        );
        let pkg_u = base_plan.unit_of(cid("Lp/PkgFac;")).unwrap();
        assert!(
            !ku.is_kotlin_unit(pkg_u),
            "structural facade with package-private static field must be refused"
        );

        // Verify `InitPass::fold_structural_facade_clinit` folds temp-local `var t = 42; a = t; b = new Box(t);`
        // into `f.init` + `JavaFold::FieldInit` and hides `<clinit>` with `HideKind::Pass("field initialisers")`.
        let fac_def = program.get_class_by_id(fac_cid).unwrap();
        let box_ty = program.symbols().lookup_type("Lp/Box;").unwrap();
        let box_ctor = program.get_class_by_id(cid("Lp/Box;")).unwrap().methods[0].id;
        let f_a = fac_def.fields[0].id;
        let f_b = fac_def.fields[1].id;
        let clinit_id = fac_def.methods[0].id;

        let mut cls_ast = ClassAst::new(fac_cid, fac_def.ty, fac_def.access);
        cls_ast.members.push(MemberAst::Field(FieldAst::new(
            f_a,
            AccessFlags(0x0019),
            JType::INT,
        )));
        cls_ast.members.push(MemberAst::Field(FieldAst::new(
            f_b,
            AccessFlags(0x0019),
            JType::class(box_ty),
        )));
        let mut clinit_ast = MethodAst::new(
            clinit_id,
            MethodKind::StaticInit,
            AccessFlags(0x10008),
            JType::VOID,
        );
        let tmp = clinit_ast
            .body
            .add_local(LocalDecl::var(JType::INT))
            .unwrap();
        // `int tmp = 42; a = 42; b = new Box(tmp);` — tests single-use temp local substitution.
        clinit_ast.body.stmts.push(Stmt::Expr(Expr::synth(
            ExprKind::Assign {
                target: Box::new(Expr::synth(
                    ExprKind::Field {
                        obj: None,
                        field: f_a,
                    },
                    JType::INT,
                )),
                op: None,
                value: Box::new(Expr::lit(Literal::Int(42), JType::INT)),
            },
            JType::INT,
        )));
        clinit_ast.body.stmts.push(Stmt::Declare {
            local: tmp,
            init: Some(Expr::lit(Literal::Int(42), JType::INT)),
        });
        clinit_ast.body.stmts.push(Stmt::Expr(Expr::synth(
            ExprKind::Assign {
                target: Box::new(Expr::synth(
                    ExprKind::Field {
                        obj: None,
                        field: f_b,
                    },
                    JType::class(box_ty),
                )),
                op: None,
                value: Box::new(Expr::synth(
                    ExprKind::New {
                        ty: JType::class(box_ty),
                        outer: None,
                        ctor: Some(box_ctor),
                        args: vec![Expr::local(tmp, JType::INT)],
                        body: None,
                    },
                    JType::class(box_ty),
                )),
            },
            JType::class(box_ty),
        )));
        cls_ast.members.push(MemberAst::Method(clinit_ast));

        let mut unit = UnitAst::new(fac_cid, vec![cls_ast]);
        unit.kotlin = Some(KotlinUnit {
            group: GroupId(0),
            facade: Some(FacadeDecl {
                class: fac_cid,
                kind: FacadeKind::File,
                jvm_name: Some("Fac".into()),
            }),
            module: Box::from("app"),
            jvm_default: JvmDefaultMode::Enable,
            concat: ConcatMode::Indy,
        });
        let full_plan = base_plan.with_kotlin(Arc::new(KotlinPlanned {
            program: kp,
            units: ku,
        }));
        let sigs = UnitSignatures::default();
        let facts = UnitFacts {
            program,
            plan: &full_plan,
            sigs: &sigs,
            methods: &[],
            lift_other: &lift,
            unit: fac_u,
        };
        let init_pass = passes().iter().find(|r| r.name() == "init").unwrap().pass();
        let mut pfuel = Fuel::new(100_000);
        let _ = run_fixpoint(&mut unit, &facts, &[init_pass], &mut pfuel);

        let after_cls = unit.class(fac_cid).unwrap();
        let after_clinit = after_cls.methods().find(|m| m.id == clinit_id).unwrap();
        assert!(
            matches!(
                after_clinit.hidden.as_ref().map(|h| &h.why),
                Some(HideKind::Pass("field initialisers"))
            ),
            "structural facade <clinit> must be hidden with field initialisers, got {:?}",
            after_clinit.hidden
        );
        for f in after_cls.fields() {
            assert!(
                f.init.is_some(),
                "folded facade field {:?} must have f.init populated",
                f.id
            );
        }
        let fold_count = after_cls
            .folds
            .iter()
            .filter(|fold| matches!(fold, JavaFold::FieldInit { into, .. } if into.contains(&clinit_id)))
            .count();
        assert_eq!(
            fold_count, 2,
            "both facade fields must record JavaFold::FieldInit"
        );
    });
}

// ---------------------------------------------------------------------------
// 2. Stripped ctor-less `object` recovery & supertype preservation
// ---------------------------------------------------------------------------

#[test]
fn stripped_ctorless_object_recovery_preserves_supertypes() {
    let mut dex = MiniDex::default();
    push_minimal_kotlin_runtime(&mut dex);

    dex.classes.push(MiniClass {
        desc: "Lp/Marker;".into(),
        access: 0x0601, // public interface
        ..MiniClass::default()
    });
    dex.classes.push(MiniClass {
        desc: "Lp/Base;".into(),
        access: 0x0401, // public abstract class
        methods: vec![MiniMethod {
            name: "<init>".into(),
            proto: ("V".into(), vec!["I".into()]),
            access: 0x10001,
            registers: 2,
            ins: 2,
            outs: 0,
            insns: vec![0x000e],
            patches: Vec::new(),
        }],
        ..MiniClass::default()
    });

    // Positive: R8-inlined `object EmptyObj : Marker` with 0 `<init>`, 0 instance fields,
    // `public static final EmptyObj a = new EmptyObj();`.
    dex.classes.push(MiniClass {
        desc: "Lp/EmptyObj;".into(),
        interfaces: vec!["Lp/Marker;".into()],
        access: 0x0011,
        fields: vec![MiniField {
            name: "a".into(),
            ty: "Lp/EmptyObj;".into(),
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
                    (1, DexPatch::Type("Lp/EmptyObj;".into())),
                    (
                        3,
                        DexPatch::Method(
                            "Ljava/lang/Object;".into(),
                            "<init>".into(),
                            "V".into(),
                            vec![],
                        ),
                    ),
                    (
                        6,
                        DexPatch::Field("Lp/EmptyObj;".into(), "a".into(), "Lp/EmptyObj;".into()),
                    ),
                ],
            },
            MiniMethod {
                name: "ping".into(),
                proto: ("Lkotlin/Unit;".into(), Vec::new()),
                access: 0x0011,
                registers: 2,
                ins: 1,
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
            },
        ],
        ..MiniClass::default()
    });

    // Negative: non-Object superclass with 0 `<init>` (e.g. `NonCancellable`) must stay refused.
    dex.classes.push(MiniClass {
        desc: "Lp/SubObj;".into(),
        super_desc: Some("Lp/Base;".into()),
        access: 0x0011,
        fields: vec![MiniField {
            name: "a".into(),
            ty: "Lp/SubObj;".into(),
            access: 0x0019,
        }],
        methods: vec![
            MiniMethod {
                name: "<clinit>".into(),
                proto: ("V".into(), Vec::new()),
                access: 0x10008,
                registers: 2,
                ins: 0,
                outs: 2,
                insns: vec![
                    0x0022, 0x0000, 0x0112, 0x2070, 0x0000, 0x0010, 0x0069, 0x0000, 0x000e,
                ],
                patches: vec![
                    (1, DexPatch::Type("Lp/SubObj;".into())),
                    (
                        4,
                        DexPatch::Method(
                            "Lp/Base;".into(),
                            "<init>".into(),
                            "V".into(),
                            vec!["I".into()],
                        ),
                    ),
                    (
                        7,
                        DexPatch::Field("Lp/SubObj;".into(), "a".into(), "Lp/SubObj;".into()),
                    ),
                ],
            },
            MiniMethod {
                name: "ping".into(),
                proto: ("Lkotlin/Unit;".into(), Vec::new()),
                access: 0x0011,
                registers: 2,
                ins: 1,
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

        let opts = KotlinOptions {
            stripped: StrippedKotlinMode::Auto,
            ..KotlinOptions::default()
        };
        let mut fuel = Fuel::new(opts.budgets.plan);
        let kp = plan(program, &opts, &lift, &mut fuel);
        let ku = languages(&kp, program, base_plan.units(), None, &lift, &mut fuel);

        let obj_cid = cid("Lp/EmptyObj;");
        let obj_u = base_plan.unit_of(obj_cid).unwrap();
        assert!(
            ku.is_kotlin_unit(obj_u),
            "stripped ctor-less Object-extending object must be Kotlin: {:?}",
            ku.language(obj_u)
        );
        let sub_u = base_plan.unit_of(cid("Lp/SubObj;")).unwrap();
        assert!(
            !ku.is_kotlin_unit(sub_u),
            "ctor-less class with non-Object superclass must be refused"
        );

        // Verify `ObjectPass` marks `KClassKind::Object`, hides `a`, and preserves `: Marker`!
        let obj_def = program.get_class_by_id(obj_cid).unwrap();
        let marker_ty = program.symbols().lookup_type("Lp/Marker;").unwrap();
        let f_a = obj_def.fields[0].id;
        let mut cls_ast = ClassAst::new(obj_cid, obj_def.ty, obj_def.access);
        cls_ast.interfaces.push(JType::class(marker_ty));
        cls_ast.members.push(MemberAst::Field(FieldAst::new(
            f_a,
            AccessFlags(0x0019),
            JType::class(obj_def.ty),
        )));
        let mut unit = UnitAst::new(obj_cid, vec![cls_ast]);
        unit.kotlin = Some(KotlinUnit {
            group: GroupId(0),
            facade: None,
            module: Box::from("app"),
            jvm_default: JvmDefaultMode::Enable,
            concat: ConcatMode::Indy,
        });
        let full_plan = base_plan.with_kotlin(Arc::new(KotlinPlanned {
            program: kp,
            units: ku,
        }));
        let sigs = UnitSignatures::default();
        let facts = UnitFacts {
            program,
            plan: &full_plan,
            sigs: &sigs,
            methods: &[],
            lift_other: &lift,
            unit: obj_u,
        };
        let obj_pass = passes()
            .iter()
            .find(|r| r.name() == "object")
            .unwrap()
            .pass();
        let mut pfuel = Fuel::new(100_000);
        let _ = run_fixpoint(&mut unit, &facts, &[obj_pass], &mut pfuel);

        let after_cls = unit.class(obj_cid).unwrap();
        let kd = after_cls.kotlin.as_deref().expect("kotlin decl");
        assert_eq!(kd.kind, KClassKind::Object);
        assert_eq!(
            kd.supertypes.len(),
            1,
            "supertype `Marker` must be preserved on stripped ctor-less object"
        );
        assert_eq!(kd.supertypes[0].ty.class_id(), Some(marker_ty));
        assert!(
            after_cls
                .fields()
                .find(|f| f.id == f_a)
                .unwrap()
                .hidden
                .is_some(),
            "singleton field `a` must be hidden by ObjectPass"
        );
    });
}

// ---------------------------------------------------------------------------
// 3. Stripped Compose `$stable` + `Parcelable.CREATOR` recovery
// ---------------------------------------------------------------------------

#[test]
fn stripped_compose_stable_and_parcelable_creator_recovery() {
    let mut dex = MiniDex::default();
    push_minimal_kotlin_runtime(&mut dex);

    dex.classes.push(MiniClass {
        desc: "Landroidx/compose/runtime/Composer;".into(),
        access: 0x0601,
        ..MiniClass::default()
    });
    dex.classes.push(MiniClass {
        desc: "Landroid/os/Parcelable;".into(),
        access: 0x0601,
        ..MiniClass::default()
    });
    dex.classes.push(MiniClass {
        desc: "Landroid/os/Parcelable$Creator;".into(),
        access: 0x0601,
        ..MiniClass::default()
    });
    dex.classes.push(MiniClass {
        desc: "Lp/ProfileCreator;".into(),
        interfaces: vec!["Landroid/os/Parcelable$Creator;".into()],
        access: 0x0011,
        methods: vec![MiniMethod {
            name: "<init>".into(),
            proto: ("V".into(), Vec::new()),
            access: 0x10001,
            registers: 1,
            ins: 1,
            outs: 0,
            insns: vec![0x000e],
            patches: Vec::new(),
        }],
        ..MiniClass::default()
    });

    // Positive: metadata-less stripped `Parcelable` with `$stable` + R8-renamed `e = 8` + `CREATOR`.
    dex.classes.push(MiniClass {
        desc: "Lp/Profile;".into(),
        interfaces: vec!["Landroid/os/Parcelable;".into()],
        access: 0x0011,
        fields: vec![
            MiniField {
                name: "$stable".into(),
                ty: "I".into(),
                access: 0x0019,
            },
            MiniField {
                name: "e".into(),
                ty: "I".into(),
                access: 0x0019,
            },
            MiniField {
                name: "CREATOR".into(),
                ty: "Landroid/os/Parcelable$Creator;".into(),
                access: 0x0019,
            },
        ],
        methods: vec![
            MiniMethod {
                name: "<clinit>".into(),
                proto: ("V".into(), Vec::new()),
                access: 0x10008,
                registers: 2,
                ins: 0,
                outs: 1,
                // const/16 v0, 0; sput v0, $stable; const/16 v0, 8; sput v0, e;
                // new-instance v1, ProfileCreator; invoke-direct {v1}, <init>; sput-object v1, CREATOR; return-void
                insns: vec![
                    0x0013, 0x0000, 0x0067, 0x0000, 0x0013, 0x0008, 0x0067, 0x0000, 0x0122, 0x0000,
                    0x1070, 0x0000, 0x0001, 0x0169, 0x0000, 0x000e,
                ],
                patches: vec![
                    (
                        3,
                        DexPatch::Field("Lp/Profile;".into(), "$stable".into(), "I".into()),
                    ),
                    (
                        7,
                        DexPatch::Field("Lp/Profile;".into(), "e".into(), "I".into()),
                    ),
                    (9, DexPatch::Type("Lp/ProfileCreator;".into())),
                    (
                        11,
                        DexPatch::Method(
                            "Lp/ProfileCreator;".into(),
                            "<init>".into(),
                            "V".into(),
                            vec![],
                        ),
                    ),
                    (
                        14,
                        DexPatch::Field(
                            "Lp/Profile;".into(),
                            "CREATOR".into(),
                            "Landroid/os/Parcelable$Creator;".into(),
                        ),
                    ),
                ],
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

    // Negative: user-read `static final int v = 8` MUST stay refused!
    dex.classes.push(MiniClass {
        desc: "Lp/BadStable;".into(),
        access: 0x0011,
        fields: vec![MiniField {
            name: "v".into(),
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
                insns: vec![0x0013, 0x0008, 0x0067, 0x0000, 0x000e],
                patches: vec![(
                    3,
                    DexPatch::Field("Lp/BadStable;".into(), "v".into(), "I".into()),
                )],
            },
            MiniMethod {
                name: "getV".into(),
                proto: ("I".into(), Vec::new()),
                access: 0x0001,
                registers: 2,
                ins: 1,
                outs: 0,
                insns: vec![0x0060, 0x0000, 0x000f],
                patches: vec![(
                    1,
                    DexPatch::Field("Lp/BadStable;".into(), "v".into(), "I".into()),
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

        let opts = KotlinOptions {
            stripped: StrippedKotlinMode::Auto,
            ..KotlinOptions::default()
        };
        let mut fuel = Fuel::new(opts.budgets.plan);
        let kp = plan(program, &opts, &lift, &mut fuel);
        let ku = languages(&kp, program, base_plan.units(), None, &lift, &mut fuel);

        let prof_cid = cid("Lp/Profile;");
        let prof_u = base_plan.unit_of(prof_cid).unwrap();
        assert!(
            ku.is_kotlin_unit(prof_u),
            "stripped Parcelable with $stable + R8-renamed e + CREATOR must be Kotlin: {:?}",
            ku.language(prof_u)
        );
        let bad_u = base_plan.unit_of(cid("Lp/BadStable;")).unwrap();
        assert!(
            !ku.is_kotlin_unit(bad_u),
            "user-read `static final int v = 8` must NOT be accepted as $stable"
        );

        // Verify `InitPass` hides `$stable` & `e`, folds `FieldInit`-pre-folded `CREATOR` into a
        // synthesised `companion object`, preserves `: Parcelable`, and hides `<clinit>`.
        let prof_def = program.get_class_by_id(prof_cid).unwrap();
        let parcelable_ty = program
            .symbols()
            .lookup_type("Landroid/os/Parcelable;")
            .unwrap();
        let creator_ty = program
            .symbols()
            .lookup_type("Landroid/os/Parcelable$Creator;")
            .unwrap();
        let pcreator_ty = program.symbols().lookup_type("Lp/ProfileCreator;").unwrap();
        let pcreator_ctor = program
            .get_class_by_id(cid("Lp/ProfileCreator;"))
            .unwrap()
            .methods[0]
            .id;
        let f_stable = prof_def.fields[0].id;
        let f_creator = prof_def.fields[1].id;
        let f_e = prof_def.fields[2].id;
        let clinit_id = prof_def.methods[0].id;

        let mut cls_ast = ClassAst::new(prof_cid, prof_def.ty, prof_def.access);
        cls_ast.interfaces.push(JType::class(parcelable_ty));
        cls_ast.members.push(MemberAst::Field(FieldAst::new(
            f_stable,
            AccessFlags(0x0019),
            JType::INT,
        )));
        let mut creator_fa =
            FieldAst::new(f_creator, AccessFlags(0x0019), JType::class(creator_ty));
        // Simulate `FieldInit` having already folded `CREATOR = new ProfileCreator()` into `f.init`.
        creator_fa.init = Some(Expr::synth(
            ExprKind::New {
                ty: JType::class(pcreator_ty),
                outer: None,
                ctor: Some(pcreator_ctor),
                args: Vec::new(),
                body: None,
            },
            JType::class(pcreator_ty),
        ));
        cls_ast.members.push(MemberAst::Field(creator_fa));
        cls_ast.members.push(MemberAst::Field(FieldAst::new(
            f_e,
            AccessFlags(0x0019),
            JType::INT,
        )));
        cls_ast.folds.push(JavaFold::FieldInit {
            field: f_creator,
            into: vec![clinit_id],
        });
        let mut clinit_ast = MethodAst::new(
            clinit_id,
            MethodKind::StaticInit,
            AccessFlags(0x10008),
            JType::VOID,
        );
        clinit_ast.body.stmts.push(Stmt::Expr(Expr::synth(
            ExprKind::Assign {
                target: Box::new(Expr::synth(
                    ExprKind::Field {
                        obj: None,
                        field: f_stable,
                    },
                    JType::INT,
                )),
                op: None,
                value: Box::new(Expr::lit(Literal::Int(0), JType::INT)),
            },
            JType::INT,
        )));
        clinit_ast.body.stmts.push(Stmt::Expr(Expr::synth(
            ExprKind::Assign {
                target: Box::new(Expr::synth(
                    ExprKind::Field {
                        obj: None,
                        field: f_e,
                    },
                    JType::INT,
                )),
                op: None,
                value: Box::new(Expr::lit(Literal::Int(8), JType::INT)),
            },
            JType::INT,
        )));
        cls_ast.members.push(MemberAst::Method(clinit_ast));

        let mut unit = UnitAst::new(prof_cid, vec![cls_ast]);
        unit.kotlin = Some(KotlinUnit {
            group: GroupId(0),
            facade: None,
            module: Box::from("app"),
            jvm_default: JvmDefaultMode::Enable,
            concat: ConcatMode::Indy,
        });
        let full_plan = base_plan.with_kotlin(Arc::new(KotlinPlanned {
            program: kp,
            units: ku,
        }));
        let sigs = UnitSignatures::default();
        let facts = UnitFacts {
            program,
            plan: &full_plan,
            sigs: &sigs,
            methods: &[],
            lift_other: &lift,
            unit: prof_u,
        };
        let init_pass = passes().iter().find(|r| r.name() == "init").unwrap().pass();
        let mut pfuel = Fuel::new(100_000);
        let _ = run_fixpoint(&mut unit, &facts, &[init_pass], &mut pfuel);

        let after_cls = unit.class(prof_cid).unwrap();
        assert!(
            matches!(
                after_cls
                    .fields()
                    .find(|f| f.id == f_stable)
                    .unwrap()
                    .hidden
                    .as_ref()
                    .map(|h| &h.why),
                Some(HideKind::Kotlin(KotlinHide::ComposeStability))
            ),
            "$stable must be hidden as ComposeStability"
        );
        assert!(
            matches!(
                after_cls
                    .fields()
                    .find(|f| f.id == f_e)
                    .unwrap()
                    .hidden
                    .as_ref()
                    .map(|h| &h.why),
                Some(HideKind::Kotlin(KotlinHide::ComposeStability))
            ),
            "R8-renamed $stable field `e` must be hidden as ComposeStability"
        );
        let creator_after = after_cls.fields().find(|f| f.id == f_creator).unwrap();
        assert!(
            creator_after.hidden.is_some(),
            "CREATOR field must be hidden"
        );
        assert!(
            creator_after.init.is_some(),
            "CREATOR.init must stay preserved for V2 lower_clinit_from_class"
        );
        assert!(
            after_cls
                .methods()
                .find(|m| m.id == clinit_id)
                .unwrap()
                .hidden
                .is_some(),
            "<clinit> must be hidden once emptied"
        );
        let kd = after_cls.kotlin.as_deref().expect("kotlin decl");
        assert_eq!(
            kd.supertypes.len(),
            1,
            "supertype `Parcelable` must be preserved on Profile"
        );
        assert_eq!(kd.supertypes[0].ty.class_id(), Some(parcelable_ty));
        let comp_cid = kd.companion.expect("synthesised companion for CREATOR");
        let comp_kd = unit.class(comp_cid).unwrap().kotlin.as_deref().unwrap();
        assert!(
            comp_kd
                .properties
                .iter()
                .any(|p| p.name.as_ref() == "CREATOR" && p.jvm_field),
            "synthesised companion must contain @JvmField val CREATOR"
        );
        let _ = (InvokeKind::Static, InvokeTarget::Method(clinit_id));
    });
}

// ---------------------------------------------------------------------------
// 4. Real APK check: hink MUST report 0 candidates under Off, Auto, and All
// ---------------------------------------------------------------------------

#[test]
#[ignore = "real-application APK test (set DEXRS_APKS)"]
fn apk_hink_zero_candidates_all_stripped_modes() {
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
        eprintln!("skipping apk_hink_zero_candidates_all_stripped_modes: hink APK not found");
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
                "hink must have 0 candidates under {mode:?}"
            );
            assert_eq!(
                ku.counts().kotlin,
                0,
                "hink must have 0 Kotlin units under {mode:?}"
            );
        }
    });
}
