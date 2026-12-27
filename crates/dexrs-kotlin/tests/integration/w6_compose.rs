//! Regression tests for Wave 6 Worker 3 (`w6-compose`):
//! - Goal 1: `Composer.consume(CompositionLocal)` -> `local.current` via `ExprKind::ComposeConsume`
//!   (both interface `Composer` and devirtualized `ComposerImpl`, plus malformed-argument refusal)
//! - Goal 2a: Metadata-free Compose recovery (`build_param_slots` + JVM-fallback
//!   `apply_composable_fun_decl`, keeping lambda blocks distinct and preserving defaulted-param
//!   intrinsic `remember` refusal)
//! - Goal 2b: `kotlin-compose.r8o.dex` restart-lambda horizontally-merged `Unit` static read fix
//! - Goal 2c: Metadata-free `$default` function & constructor stub folding in `pass/defaults.rs`
//!   (same-unit, cross-unit, named args, and shifted-bit extension soundness rejection).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::print_stdout,
    clippy::print_stderr
)]

use super::common;

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use dexrs_ast::{
    ClassAst, Expr, ExprKind, JBinOp, JParam, JType, KFlags, KLog, KNull, Literal, LocalDecl,
    LocalId, LocalRole, MemberAst, MethodAst, MethodKind, Provenance, Stmt, UnitAst,
};
use dexrs_container::Artifact;
use dexrs_format::bytes::encode_uleb128;
use dexrs_format::header::adler32;
use dexrs_format::mutf8;
use dexrs_idioms::{Pass, Plan, UnitFacts};
use dexrs_ir::{
    BinOp, Cond, ConstValue, Fuel, InvokeKind, InvokeTarget, IrBuilder, MethodMeta, NumKind, Op,
    Terminator, TypeHint,
};
use dexrs_kotlin::{
    KotlinBudgets, KotlinOptions, KotlinPlanned, RuntimeRole, StrippedKotlinMode, languages,
    passes, plan,
};
use dexrs_model::{AccessFlags, CodeUnit, MethodId, Program, Role};
use dexrs_types::UnitSignatures;

use common::plan_util;

fn compose_libs() -> Vec<PathBuf> {
    dexrs_testkit::kotlin_fixture_classpath("compose").expect("resolve compose classpath jars")
}

fn clean_compose_dex() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/k3_compose/clean-compose.dex")
}

fn pass_by_name(name: &str) -> &'static dyn Pass {
    passes()
        .iter()
        .find(|r| r.name() == name)
        .unwrap_or_else(|| panic!("missing pass `{name}`"))
        .pass()
}

fn find_method(program: &Program<'_>, class_desc: &str, name: &str) -> MethodId {
    let ty = program
        .symbols()
        .lookup_type(class_desc)
        .unwrap_or_else(|| panic!("class {class_desc} not found"));
    let def = program.class(ty).expect("class def");
    def.methods
        .iter()
        .find(|m| {
            program
                .symbols()
                .get_string(program.symbols().method(m.id).name)
                == Some(name)
        })
        .unwrap_or_else(|| panic!("method {class_desc}->{name} not found"))
        .id
}

fn make_local(ty: JType, role: LocalRole) -> LocalDecl {
    let mut d = LocalDecl::var(ty);
    d.role = role;
    d
}

/// Minimal synthetic DEX containing:
/// - `Landroidx/compose/runtime/ComposerImpl;` implementing `Landroidx/compose/runtime/Composer;`
///   with `consume(Landroidx/compose/runtime/CompositionLocal;)Ljava/lang/Object;`
/// - `Ltest/StrippedCompose;` (no `@Metadata`) with named, non-restartable, defaulted, and lambda
///   composable methods
/// - `Ltest/StrippedDefaults;` (no `@Metadata`) with `$default` function, shifted-bit extension
///   `$default` stub, and `$default` constructor
/// - `Ltest/StrippedCaller;` (no `@Metadata`) for cross-unit `$default` call testing.
fn build_w6_compose_synth_dex() -> Vec<u8> {
    type CodeSpec = (u16, u16, u16, Vec<u16>);
    type MethodSpec<'a> = (&'a str, &'a str, u32, Option<CodeSpec>);
    struct ClassSpec<'a> {
        desc: &'a str,
        access: u32,
        super_desc: &'a str,
        ifaces: Vec<&'a str>,
        direct_methods: Vec<MethodSpec<'a>>,
        virtual_methods: Vec<MethodSpec<'a>>,
    }

    let obj = "Ljava/lang/Object;";
    let str_t = "Ljava/lang/String;";
    let comp = "Landroidx/compose/runtime/Composer;";
    let comp_impl = "Landroidx/compose/runtime/ComposerImpl;";
    let comp_local = "Landroidx/compose/runtime/CompositionLocal;";
    let dcm = "Lkotlin/jvm/internal/DefaultConstructorMarker;";
    let s_comp = "Ltest/StrippedCompose;";
    let s_def = "Ltest/StrippedDefaultsKt;";
    let s_ctor_def = "Ltest/StrippedCtorDefaults;";
    let s_call = "Ltest/StrippedCallerKt;";

    // Method prototypes: (shorty, ret, params)
    let protos: Vec<(&str, &str, Vec<&str>)> = vec![
        ("LL", obj, vec![comp_local]),
        ("V", "V", vec![]),
        ("VL", "V", vec![comp, "I"]), // overridden below via unique key
        ("VLLI", "V", vec![str_t, comp, "I"]),
        ("ILLI", "I", vec![str_t, comp, "I"]),
        ("VLLII", "V", vec![str_t, "I", comp, "I", "I"]),
        ("III", "I", vec!["I", "I"]),
        ("IIIIL", "I", vec!["I", "I", "I", obj]),
        ("ILII", "I", vec![str_t, "I", "I"]),
        ("ILIIIL", "I", vec![str_t, "I", "I", "I", obj]),
        ("VII", "V", vec!["I", "I"]),
        ("VIIIL", "V", vec!["I", "I", "I", dcm]),
        ("I", "I", vec![]),
        ("VL", "V", vec![comp, "I"]),
    ];
    // Deduplicate protos cleanly by (ret, params).
    let mut proto_list: Vec<(&str, &str, Vec<&str>)> = Vec::new();
    let mut proto_map: BTreeMap<(&str, Vec<&str>), u16> = BTreeMap::new();
    let mut add_proto =
        |shorty: &'static str, ret: &'static str, params: Vec<&'static str>| -> u16 {
            if let Some(&idx) = proto_map.get(&(ret, params.clone())) {
                return idx;
            }
            let idx = u16::try_from(proto_list.len()).unwrap();
            proto_map.insert((ret, params.clone()), idx);
            proto_list.push((shorty, ret, params));
            idx
        };
    let _ = protos;
    let p_consume = add_proto("LL", obj, vec![comp_local]);
    let p_void = add_proto("V", "V", vec![]);
    let p_comp_0 = add_proto("VLI", "V", vec![comp, "I"]);
    let p_comp_str = add_proto("VLLI", "V", vec![str_t, comp, "I"]);
    let p_comp_str_ret_i = add_proto("ILLI", "I", vec![str_t, comp, "I"]);
    let p_comp_def = add_proto("VLILII", "V", vec![str_t, "I", comp, "I", "I"]);
    let p_ii_i = add_proto("III", "I", vec!["I", "I"]);
    let p_ii_def = add_proto("IIIIL", "I", vec!["I", "I", "I", obj]);
    let p_sii_i = add_proto("ILII", "I", vec![str_t, "I", "I"]);
    let p_sii_def = add_proto("ILIIIL", "I", vec![str_t, "I", "I", "I", obj]);
    let p_ctor_ii = add_proto("VII", "V", vec!["I", "I"]);
    let p_ctor_def = add_proto("VIIIL", "V", vec!["I", "I", "I", dcm]);
    let p_ret_i = add_proto("I", "I", vec![]);

    // Collect method_ids (class, proto_idx, name)
    let mut method_list: Vec<(&str, u16, &str)> = Vec::new();
    let mut add_method = |cls: &'static str, p: u16, name: &'static str| -> u16 {
        if let Some(pos) = method_list
            .iter()
            .position(|&(c, pi, n)| c == cls && pi == p && n == name)
        {
            return u16::try_from(pos).unwrap();
        }
        let idx = u16::try_from(method_list.len()).unwrap();
        method_list.push((cls, p, name));
        idx
    };

    let m_obj_init = add_method(obj, p_void, "<init>");
    let _m_comp_consume = add_method(comp, p_consume, "consume");
    let _m_impl_consume = add_method(comp_impl, p_consume, "consume");
    let _m_screen = add_method(s_comp, p_comp_str, "Screen");
    let _m_non_restart = add_method(s_comp, p_comp_str_ret_i, "NonRestartable");
    let _m_lambda0 = add_method(s_comp, p_comp_0, "Screen$lambda$0");
    let _m_def_screen = add_method(s_comp, p_comp_def, "DefaultedScreen");

    let m_compute = add_method(s_def, p_ii_i, "compute");
    let m_compute_def = add_method(s_def, p_ii_def, "compute$default");
    let m_ext = add_method(s_def, p_sii_i, "extShift");
    let _m_ext_def = add_method(s_def, p_sii_def, "extShift$default");
    let m_ctor = add_method(s_ctor_def, p_ctor_ii, "<init>");
    let _m_ctor_def = add_method(s_ctor_def, p_ctor_def, "<init>");
    let _m_caller = add_method(s_call, p_ret_i, "callCompute");

    // Simple Dalvik bytecode helpers:
    // return-void: 0x000e
    // const/4 v0, 0; return v0: 0x0012, 0x000f
    // const/4 v0, 0; return-object v0: 0x0012, 0x0011
    let ret_void = vec![0x000e];
    let ret_zero = vec![0x0012, 0x000f];
    let ret_null = vec![0x0012, 0x0011];

    // compute$default(v0=p0, v1=p1, v2=mask, v3=handler):
    //   and-int/lit8 v3, v2, 1   (0x03dd, 0x0102)
    //   if-eqz v3, +2            (0x0338, 0x0002)
    //   const/4 v0, 5            (0x5012)
    //   invoke-static {v0, v1}, compute(II)I  (0x2071, m_compute, 0x0010)
    //   move-result v0           (0x000a)
    //   return v0                (0x000f)
    let compute_def_code = vec![
        0x03dd, 0x0102, 0x0338, 0x0002, 0x5012, 0x2071, m_compute, 0x0010, 0x000a, 0x000f,
    ];

    // extShift$default(v0=recv, v1=p1, v2=p2, v3=mask, v4=handler):
    //   bit 0 (mask & 1) modifies v1 (param 1, NOT param 0!) -> shifted extension stub!
    //   and-int/lit8 v4, v3, 1   (0x04dd, 0x0103)
    //   if-eqz v4, +2            (0x0438, 0x0002)
    //   const/4 v1, 3            (0x3112)
    //   invoke-static {v0, v1, v2}, extShift(String, II)I (0x3071, m_ext, 0x0210)
    //   move-result v0           (0x000a)
    //   return v0                (0x000f)
    let ext_def_code = vec![
        0x04dd, 0x0103, 0x0438, 0x0002, 0x3112, 0x3071, m_ext, 0x0210, 0x000a, 0x000f,
    ];

    // <init>(v0=this, v1=a, v2=b): invoke-direct {v0}, Object.<init>(); return-void
    let ctor_code = vec![0x1070, m_obj_init, 0x0000, 0x000e];
    // <init>$default(v0=this, v1=a, v2=b, v3=mask, v4=marker):
    //   and-int/lit8 v4, v3, 1   (0x04dd, 0x0103)
    //   if-eqz v4, +2            (0x0438, 0x0002)
    //   const/4 v1, 4            (0x4112)
    //   invoke-direct {v0, v1, v2}, <init>(II)V (0x3070, m_ctor, 0x0210)
    //   return-void              (0x000e)
    let ctor_def_code = vec![
        0x04dd, 0x0103, 0x0438, 0x0002, 0x4112, 0x3070, m_ctor, 0x0210, 0x000e,
    ];

    // StrippedCaller.callCompute():
    //   const/4 v0, 0; const/4 v1, 7; const/4 v2, 1; const/4 v3, 0;
    //   invoke-static {v0, v1, v2, v3}, compute$default; move-result v0; return v0
    let caller_code = vec![
        0x0012,
        0x7112,
        0x1212,
        0x0312,
        0x4071,
        m_compute_def,
        0x3210,
        0x000a,
        0x000f,
    ];

    let classes: Vec<ClassSpec<'_>> = vec![
        ClassSpec {
            desc: comp_impl,
            access: 0x0011, // public final
            super_desc: obj,
            ifaces: vec![comp],
            direct_methods: vec![],
            virtual_methods: vec![("consume", "LL", 0x0001, Some((2, 2, 0, ret_null.clone())))],
        },
        ClassSpec {
            desc: s_comp,
            access: 0x0011,
            super_desc: obj,
            ifaces: vec![],
            direct_methods: vec![
                ("Screen", "VLLI", 0x0019, Some((3, 3, 0, ret_void.clone()))),
                (
                    "NonRestartable",
                    "ILLI",
                    0x0019,
                    Some((3, 3, 0, ret_zero.clone())),
                ),
                (
                    "Screen$lambda$0",
                    "VLI",
                    0x101a, // private static final synthetic
                    Some((2, 2, 0, ret_void.clone())),
                ),
                (
                    "DefaultedScreen",
                    "VLILII",
                    0x0019,
                    Some((5, 5, 0, ret_void)),
                ),
            ],
            virtual_methods: vec![],
        },
        ClassSpec {
            desc: s_def,
            access: 0x0011,
            super_desc: obj,
            ifaces: vec![],
            direct_methods: vec![
                ("compute", "III", 0x0019, Some((2, 2, 0, ret_zero.clone()))),
                (
                    "compute$default",
                    "IIIIL",
                    0x1019,
                    Some((4, 4, 2, compute_def_code)),
                ),
                ("extShift", "ILII", 0x0019, Some((3, 3, 0, ret_zero))),
                (
                    "extShift$default",
                    "ILIIIL",
                    0x1019,
                    Some((5, 5, 3, ext_def_code)),
                ),
            ],
            virtual_methods: vec![],
        },
        ClassSpec {
            desc: s_ctor_def,
            access: 0x0011,
            super_desc: obj,
            ifaces: vec![],
            direct_methods: vec![
                ("<init>", "VII", 0x10001, Some((3, 3, 1, ctor_code))),
                (
                    "<init>",
                    "VIIIL",
                    0x11001, // public synthetic constructor
                    Some((5, 5, 3, ctor_def_code)),
                ),
            ],
            virtual_methods: vec![],
        },
        ClassSpec {
            desc: s_call,
            access: 0x0011,
            super_desc: obj,
            ifaces: vec![],
            direct_methods: vec![("callCompute", "I", 0x0019, Some((4, 0, 4, caller_code)))],
            virtual_methods: vec![],
        },
    ];

    // Collect all strings & types.
    let mut strings_set: BTreeSet<&str> = BTreeSet::new();
    let mut types_set: BTreeSet<&str> = BTreeSet::new();
    for (sh, ret, ps) in &proto_list {
        strings_set.insert(sh);
        types_set.insert(ret);
        for p in ps {
            types_set.insert(p);
        }
    }
    for (cls, _, name) in &method_list {
        types_set.insert(cls);
        strings_set.insert(name);
    }
    for c in &classes {
        types_set.insert(c.desc);
        types_set.insert(c.super_desc);
        for i in &c.ifaces {
            types_set.insert(i);
        }
    }
    for t in &types_set {
        strings_set.insert(t);
    }
    let strings: Vec<&str> = strings_set.into_iter().collect();
    let str_idx: BTreeMap<&str, u32> = strings
        .iter()
        .enumerate()
        .map(|(i, &s)| (s, u32::try_from(i).unwrap()))
        .collect();
    let types: Vec<&str> = types_set.into_iter().collect();
    let ty_idx: BTreeMap<&str, u32> = types
        .iter()
        .enumerate()
        .map(|(i, &t)| (t, u32::try_from(i).unwrap()))
        .collect();

    let string_ids_off = 0x70usize;
    let type_ids_off = string_ids_off + 4 * strings.len();
    let proto_ids_off = type_ids_off + 4 * types.len();
    let method_ids_off = proto_ids_off + 12 * proto_list.len();
    let class_defs_off = method_ids_off + 8 * method_list.len();
    let data_base = class_defs_off + 32 * classes.len();

    let align4 = |v: &mut Vec<u8>| {
        while v.len() % 4 != 0 {
            v.push(0);
        }
    };
    let u32_at = |buf: &mut [u8], at: usize, val: u32| {
        buf[at..at + 4].copy_from_slice(&val.to_le_bytes());
    };

    let mut data = Vec::new();
    // 1. string_data_items
    let mut string_offs = Vec::new();
    for &s in &strings {
        let enc = mutf8::encode(s);
        string_offs.push(u32::try_from(data_base + data.len()).unwrap());
        encode_uleb128(
            u32::try_from(mutf8::utf16_len(&enc).unwrap_or(enc.len())).unwrap(),
            &mut data,
        );
        data.extend_from_slice(&enc);
        data.push(0);
    }
    align4(&mut data);

    // 2. proto parameter type_lists
    let mut proto_param_offs = Vec::new();
    for (_, _, ps) in &proto_list {
        if ps.is_empty() {
            proto_param_offs.push(0u32);
            continue;
        }
        align4(&mut data);
        proto_param_offs.push(u32::try_from(data_base + data.len()).unwrap());
        data.extend_from_slice(&u32::try_from(ps.len()).unwrap().to_le_bytes());
        for p in ps {
            data.extend_from_slice(&u16::try_from(ty_idx[p]).unwrap().to_le_bytes());
        }
    }
    align4(&mut data);

    // 3. class interface type_lists
    let mut class_iface_offs = Vec::new();
    for c in &classes {
        if c.ifaces.is_empty() {
            class_iface_offs.push(0u32);
            continue;
        }
        align4(&mut data);
        class_iface_offs.push(u32::try_from(data_base + data.len()).unwrap());
        data.extend_from_slice(&u32::try_from(c.ifaces.len()).unwrap().to_le_bytes());
        for i in &c.ifaces {
            data.extend_from_slice(&u16::try_from(ty_idx[i]).unwrap().to_le_bytes());
        }
    }
    align4(&mut data);

    // Helper: find method_id index by (cls, shorty, name)
    let find_mid = |cls: &str, shorty: &str, name: &str| -> u32 {
        let pi = proto_list
            .iter()
            .position(|(sh, _, _)| *sh == shorty)
            .unwrap();
        let pos = method_list
            .iter()
            .position(|&(c, p, n)| c == cls && usize::from(p) == pi && n == name)
            .unwrap();
        u32::try_from(pos).unwrap()
    };

    // 4. code_items + class_data_items
    let mut class_data_offs = Vec::new();
    for c in &classes {
        let mut d_entries: Vec<(u32, u32, u32)> = Vec::new();
        for &(mname, shorty, acc, ref code) in &c.direct_methods {
            let mid = find_mid(c.desc, shorty, mname);
            let coff = if let Some((regs, ins, outs, insns)) = code {
                align4(&mut data);
                let off = u32::try_from(data_base + data.len()).unwrap();
                data.extend_from_slice(&regs.to_le_bytes());
                data.extend_from_slice(&ins.to_le_bytes());
                data.extend_from_slice(&outs.to_le_bytes());
                data.extend_from_slice(&0u16.to_le_bytes());
                data.extend_from_slice(&0u32.to_le_bytes());
                data.extend_from_slice(&u32::try_from(insns.len()).unwrap().to_le_bytes());
                for &cu in insns {
                    data.extend_from_slice(&cu.to_le_bytes());
                }
                off
            } else {
                0
            };
            d_entries.push((mid, acc, coff));
        }
        d_entries.sort_by_key(|e| e.0);

        let mut v_entries: Vec<(u32, u32, u32)> = Vec::new();
        for &(mname, shorty, acc, ref code) in &c.virtual_methods {
            let mid = find_mid(c.desc, shorty, mname);
            let coff = if let Some((regs, ins, outs, insns)) = code {
                align4(&mut data);
                let off = u32::try_from(data_base + data.len()).unwrap();
                data.extend_from_slice(&regs.to_le_bytes());
                data.extend_from_slice(&ins.to_le_bytes());
                data.extend_from_slice(&outs.to_le_bytes());
                data.extend_from_slice(&0u16.to_le_bytes());
                data.extend_from_slice(&0u32.to_le_bytes());
                data.extend_from_slice(&u32::try_from(insns.len()).unwrap().to_le_bytes());
                for &cu in insns {
                    data.extend_from_slice(&cu.to_le_bytes());
                }
                off
            } else {
                0
            };
            v_entries.push((mid, acc, coff));
        }
        v_entries.sort_by_key(|e| e.0);

        let cdo = u32::try_from(data_base + data.len()).unwrap();
        encode_uleb128(0, &mut data); // static fields
        encode_uleb128(0, &mut data); // instance fields
        encode_uleb128(u32::try_from(d_entries.len()).unwrap(), &mut data);
        encode_uleb128(u32::try_from(v_entries.len()).unwrap(), &mut data);
        let mut prev = 0u32;
        for (mid, acc, coff) in d_entries {
            encode_uleb128(mid - prev, &mut data);
            prev = mid;
            encode_uleb128(acc, &mut data);
            encode_uleb128(coff, &mut data);
        }
        let mut prev_v = 0u32;
        for (mid, acc, coff) in v_entries {
            encode_uleb128(mid - prev_v, &mut data);
            prev_v = mid;
            encode_uleb128(acc, &mut data);
            encode_uleb128(coff, &mut data);
        }
        class_data_offs.push(cdo);
    }
    // 5. map_list
    align4(&mut data);
    let map_off = u32::try_from(data_base + data.len()).unwrap();
    let map: [(u16, usize, usize); 7] = [
        (0x0000, 1, 0),
        (0x0001, strings.len(), string_ids_off),
        (0x0002, types.len(), type_ids_off),
        (0x0003, proto_list.len(), proto_ids_off),
        (0x0005, method_list.len(), method_ids_off),
        (0x0006, classes.len(), class_defs_off),
        (0x1000, 1, map_off as usize),
    ];
    data.extend_from_slice(&u32::try_from(map.len()).unwrap().to_le_bytes());
    for (kind, count, at) in map {
        data.extend_from_slice(&kind.to_le_bytes());
        data.extend_from_slice(&[0u8; 2]);
        data.extend_from_slice(&u32::try_from(count).unwrap().to_le_bytes());
        data.extend_from_slice(&u32::try_from(at).unwrap().to_le_bytes());
    }

    let file_size = data_base + data.len();
    let mut out = vec![0u8; file_size];
    out[0..8].copy_from_slice(b"dex\n035\0");
    u32_at(&mut out, 32, u32::try_from(file_size).unwrap());
    u32_at(&mut out, 36, 0x70);
    u32_at(&mut out, 40, 0x1234_5678);
    u32_at(&mut out, 52, map_off);
    u32_at(&mut out, 56, u32::try_from(strings.len()).unwrap());
    u32_at(&mut out, 60, u32::try_from(string_ids_off).unwrap());
    u32_at(&mut out, 64, u32::try_from(types.len()).unwrap());
    u32_at(&mut out, 68, u32::try_from(type_ids_off).unwrap());
    u32_at(&mut out, 72, u32::try_from(proto_list.len()).unwrap());
    u32_at(&mut out, 76, u32::try_from(proto_ids_off).unwrap());
    u32_at(&mut out, 88, u32::try_from(method_list.len()).unwrap());
    u32_at(&mut out, 92, u32::try_from(method_ids_off).unwrap());
    u32_at(&mut out, 96, u32::try_from(classes.len()).unwrap());
    u32_at(&mut out, 100, u32::try_from(class_defs_off).unwrap());
    u32_at(&mut out, 104, u32::try_from(data.len()).unwrap());
    u32_at(&mut out, 108, u32::try_from(data_base).unwrap());

    for (i, &off) in string_offs.iter().enumerate() {
        u32_at(&mut out, string_ids_off + 4 * i, off);
    }
    for (i, &t) in types.iter().enumerate() {
        u32_at(&mut out, type_ids_off + 4 * i, str_idx[t]);
    }
    for (i, (sh, ret, _)) in proto_list.iter().enumerate() {
        let base = proto_ids_off + 12 * i;
        u32_at(&mut out, base, str_idx[sh]);
        u32_at(&mut out, base + 4, ty_idx[ret]);
        u32_at(&mut out, base + 8, proto_param_offs[i]);
    }
    for (i, &(cls, pi, name)) in method_list.iter().enumerate() {
        let base = method_ids_off + 8 * i;
        out[base..base + 2].copy_from_slice(&u16::try_from(ty_idx[cls]).unwrap().to_le_bytes());
        out[base + 2..base + 4].copy_from_slice(&pi.to_le_bytes());
        u32_at(&mut out, base + 4, str_idx[name]);
    }
    for (i, c) in classes.iter().enumerate() {
        let base = class_defs_off + 32 * i;
        u32_at(&mut out, base, ty_idx[c.desc]);
        u32_at(&mut out, base + 4, c.access);
        u32_at(&mut out, base + 8, ty_idx[c.super_desc]);
        u32_at(&mut out, base + 12, class_iface_offs[i]);
        u32_at(&mut out, base + 16, 0xffff_ffff); // NO_INDEX source_file
        u32_at(&mut out, base + 20, 0);
        u32_at(&mut out, base + 24, class_data_offs[i]);
        u32_at(&mut out, base + 28, 0);
    }
    out[data_base..].copy_from_slice(&data);
    let csum = adler32(&out[12..]);
    u32_at(&mut out, 8, csum);
    out
}

fn with_synth_program(
    stripped: StrippedKotlinMode,
    f: impl FnOnce(&Program<'_>, &Plan, &Arc<KotlinPlanned>),
) {
    let artifact = Artifact::open(clean_compose_dex()).expect("open clean-compose.dex");
    let entries = artifact.dex_entries().expect("entries");
    let synth_bytes = build_w6_compose_synth_dex();

    let mut program = Program::new();
    for entry in &entries {
        let dex = entry.open().expect("open entry");
        program
            .add_dex(&entry.to_string(), dex, Role::Primary)
            .expect("add_dex");
    }
    let synth_dex = dexrs_format::Dex::open(&synth_bytes).expect("open synth dex");
    program
        .add_dex("w6_compose_synth.dex", synth_dex, Role::Primary)
        .expect("add synth dex");
    program.finish().expect("finish");
    program.build_xrefs();

    let opts = KotlinOptions {
        compose_plain: false,
        stripped,
        libraries: compose_libs(),
        budgets: KotlinBudgets::DEFAULT,
    };
    let mut fuel = Fuel::new(opts.budgets.plan);
    let lift = |m| plan_util::lift_method(&program, m);
    let kp = plan(&program, &opts, &lift, &mut fuel);
    let base_plan = plan_util::build_units(&program);
    let ku = languages(&kp, &program, base_plan.units(), None, &lift, &mut fuel);
    let planned = Arc::new(KotlinPlanned {
        program: kp,
        units: ku,
    });
    let full_plan =
        base_plan.with_kotlin(Arc::clone(&planned) as Arc<dyn dexrs_idioms::KotlinPlan>);
    f(&program, &full_plan, &planned);
}

#[test]
fn compose_consume_rewrites_interface_and_impl_and_rejects_malformed() {
    with_synth_program(StrippedKotlinMode::Off, |program, full_plan, planned| {
        let rt = planned.program.runtime();
        let sym = program.symbols();
        let consume_iface = *rt
            .methods(RuntimeRole::Consume)
            .first()
            .expect("RuntimeRole::Consume must resolve");
        let consume_impl = find_method(
            program,
            "Landroidx/compose/runtime/ComposerImpl;",
            "consume",
        );
        let target_mid = find_method(program, "Lk3/compose/CleanComposeKt;", "Text");
        let comp_cls_ty = sym.lookup_type("Lk3/compose/CleanComposeKt;").unwrap();
        let comp_cid = program.class_id(comp_cls_ty).unwrap();
        let uid = full_plan.unit_of(comp_cid).unwrap();
        let comp_local_ty = sym
            .lookup_type("Landroidx/compose/runtime/CompositionLocal;")
            .unwrap();
        let obj_ty = program.object_type();
        let consume_at = CodeUnit(10);

        // Positive: both Interface (`Composer.consume`) and Virtual (`ComposerImpl.consume`)!
        for (callee, inv_kind) in [
            (consume_iface, InvokeKind::Interface),
            (consume_impl, InvokeKind::Virtual),
        ] {
            let mut b = IrBuilder::new(target_mid, MethodMeta::default());
            let s_p = b.new_param(TypeHint::Ref);
            let c_p = b.new_param(TypeHint::Ref);
            let _ch_p = b.new_param(TypeHint::Int32);
            let b0 = b.new_block(CodeUnit(0));
            b.set_entry(b0);
            let res = b.new_value(TypeHint::Ref);
            let ops = b.operands(&[c_p, s_p]);
            b.push_inst(
                b0,
                Op::Invoke {
                    dst: Some(res),
                    kind: inv_kind,
                    target: InvokeTarget::Method(callee),
                    args: ops,
                },
                consume_at,
            );
            b.set_term(b0, Terminator::Return(None), Some(CodeUnit(14)));
            let custom_ir = b.finish().expect("finish ir");

            // Build AST method with `composer.consume(local)` at `consume_at`.
            let mut m = MethodAst::new(
                target_mid,
                MethodKind::Static,
                AccessFlags(0x19),
                JType::VOID,
            );
            m.params = vec![
                JParam {
                    local: LocalId(0),
                    annotations: Vec::new(),
                },
                JParam {
                    local: LocalId(1),
                    annotations: Vec::new(),
                },
                JParam {
                    local: LocalId(2),
                    annotations: Vec::new(),
                },
            ];
            m.body.locals = vec![
                make_local(JType::class(comp_local_ty), LocalRole::Param),
                make_local(JType::class(obj_ty), LocalRole::Param),
                make_local(JType::INT, LocalRole::Param),
                make_local(JType::class(obj_ty), LocalRole::Var),
            ];
            let call_expr = Expr {
                kind: ExprKind::Call {
                    recv: Some(Box::new(Expr::local(LocalId(1), JType::class(obj_ty)))),
                    target: InvokeTarget::Method(callee),
                    kind: inv_kind,
                    type_args: Vec::new(),
                    args: vec![Expr::local(LocalId(0), JType::class(comp_local_ty))],
                },
                ty: JType::class(obj_ty),
                prov: Some(Provenance {
                    method: target_mid,
                    at: consume_at,
                }),
            };
            m.body.stmts = vec![
                Stmt::Declare {
                    local: LocalId(3),
                    init: Some(call_expr),
                },
                Stmt::Return(None),
            ];

            let mut cls = ClassAst::new(comp_cid, comp_cls_ty, AccessFlags(0x11));
            cls.members.push(MemberAst::Method(m));
            let mut unit = UnitAst::new(comp_cid, vec![cls]);
            let sigs = UnitSignatures::default();
            let custom_lift = |id: MethodId| {
                if id == target_mid {
                    Some(custom_ir.clone())
                } else {
                    plan_util::lift_method(program, id)
                }
            };
            let facts = UnitFacts {
                program,
                plan: full_plan,
                sigs: &sigs,
                methods: &[],
                lift_other: &custom_lift,
                unit: uid,
            };
            let mut fuel = Fuel::new(2_000_000);
            assert!(
                pass_by_name("composable signature").run(&mut unit, &facts, &mut fuel),
                "composable signature must accept Composer.consume ({inv_kind:?})"
            );
            assert!(
                pass_by_name("composable call").run(&mut unit, &facts, &mut fuel),
                "composable call must rewrite Composer.consume ({inv_kind:?})"
            );
            let (_, ma) = unit.method(target_mid).unwrap();
            assert!(
                ma.compose.as_deref().unwrap().deleted_insts.is_empty(),
                "Composer.consume must NOT be deleted from ref_ir (V2 lowers ComposeConsume back)"
            );
            let Stmt::Declare {
                init: Some(rewritten),
                ..
            } = &ma.body.stmts[0]
            else {
                panic!("expected Declare, got {:?}", ma.body.stmts);
            };
            assert_eq!(rewritten.ty, JType::class(obj_ty));
            assert_eq!(
                rewritten.prov,
                Some(Provenance {
                    method: target_mid,
                    at: consume_at,
                })
            );
            assert!(
                matches!(
                    &rewritten.kind,
                    ExprKind::ComposeConsume { local, consume, kind }
                        if *consume == callee
                            && *kind == inv_kind
                            && matches!(local.kind, ExprKind::Local(LocalId(0)))
                ),
                "expected ComposeConsume, got {:?}",
                rewritten.kind
            );
        }

        // Negative: passing composer or `$changed` mask as the `local` argument MUST be refused!
        for leak_mask in [false, true] {
            let mut b = IrBuilder::new(target_mid, MethodMeta::default());
            let _s_p = b.new_param(TypeHint::Ref);
            let c_p = b.new_param(TypeHint::Ref);
            let ch_p = b.new_param(TypeHint::Int32);
            let b0 = b.new_block(CodeUnit(0));
            b.set_entry(b0);
            let res = b.new_value(TypeHint::Ref);
            let bad_arg = if leak_mask { ch_p } else { c_p };
            let ops = b.operands(&[c_p, bad_arg]);
            b.push_inst(
                b0,
                Op::Invoke {
                    dst: Some(res),
                    kind: InvokeKind::Interface,
                    target: InvokeTarget::Method(consume_iface),
                    args: ops,
                },
                consume_at,
            );
            b.set_term(b0, Terminator::Return(None), Some(CodeUnit(14)));
            let bad_ir = b.finish().expect("finish bad ir");

            let mut m = MethodAst::new(
                target_mid,
                MethodKind::Static,
                AccessFlags(0x19),
                JType::VOID,
            );
            m.body.stmts.push(Stmt::Return(None));
            let mut cls = ClassAst::new(comp_cid, comp_cls_ty, AccessFlags(0x11));
            cls.members.push(MemberAst::Method(m));
            let mut unit = UnitAst::new(comp_cid, vec![cls]);
            let sigs = UnitSignatures::default();
            let custom_lift = |id: MethodId| {
                if id == target_mid {
                    Some(bad_ir.clone())
                } else {
                    plan_util::lift_method(program, id)
                }
            };
            let facts = UnitFacts {
                program,
                plan: full_plan,
                sigs: &sigs,
                methods: &[],
                lift_other: &custom_lift,
                unit: uid,
            };
            let mut fuel = Fuel::new(2_000_000);
            assert!(
                !pass_by_name("composable signature").run(&mut unit, &facts, &mut fuel),
                "malformed Composer.consume (leak_mask={leak_mask}) MUST be refused"
            );
            let (_, ma) = unit.method(target_mid).unwrap();
            assert!(
                ma.kotlin_log.iter().any(|(_, l)| matches!(
                    l,
                    KLog::Refused(r) if r.contains("malformed Composer.consume")
                )),
                "expected malformed Composer.consume refusal, got {:?}",
                ma.kotlin_log
            );
        }
    });
}

#[test]
fn metadata_free_compose_synthesizes_fun_decl_and_keeps_lambda_blocks_distinct() {
    with_synth_program(StrippedKotlinMode::Auto, |program, full_plan, planned| {
        let sym = program.symbols();
        let sc_ty = sym.lookup_type("Ltest/StrippedCompose;").unwrap();
        let sc_cid = program.class_id(sc_ty).unwrap();
        let uid = full_plan.unit_of(sc_cid).unwrap();
        let str_ty = sym.lookup_type("Ljava/lang/String;").unwrap();
        let comp_ty = sym
            .lookup_type("Landroidx/compose/runtime/Composer;")
            .unwrap();
        let srg = planned
            .program
            .runtime()
            .methods(RuntimeRole::StartRestartGroup)[0];
        let erg = planned
            .program
            .runtime()
            .methods(RuntimeRole::EndRestartGroup)[0];

        let screen_mid = find_method(program, "Ltest/StrippedCompose;", "Screen");
        let non_restart_mid = find_method(program, "Ltest/StrippedCompose;", "NonRestartable");
        let lambda0_mid = find_method(program, "Ltest/StrippedCompose;", "Screen$lambda$0");
        let def_screen_mid = find_method(program, "Ltest/StrippedCompose;", "DefaultedScreen");

        assert!(planned.program.decl_of_method(screen_mid).is_none());
        assert!(planned.program.facts().is_composable(screen_mid));
        assert!(planned.program.facts().is_composable(non_restart_mid));
        assert!(planned.program.facts().is_composable(lambda0_mid));
        assert!(planned.program.facts().is_composable(def_screen_mid));

        // 1. Named composable WITHOUT `KmFunction` (NonRestartable returning `Int`) gets
        //    synthesized `KotlinFunDecl` with `KFlags::COMPOSABLE`, `Composer` + `$changed`
        //    truncated, `String` -> `KType::platform`.
        let mut m_nr = MethodAst::new(
            non_restart_mid,
            MethodKind::Static,
            AccessFlags(0x19),
            JType::INT,
        );
        m_nr.params = vec![
            JParam {
                local: LocalId(0),
                annotations: Vec::new(),
            },
            JParam {
                local: LocalId(1),
                annotations: Vec::new(),
            },
            JParam {
                local: LocalId(2),
                annotations: Vec::new(),
            },
        ];
        m_nr.body.locals = vec![
            make_local(JType::class(str_ty), LocalRole::Param),
            make_local(JType::class(comp_ty), LocalRole::Param),
            make_local(JType::INT, LocalRole::Param),
        ];
        m_nr.body.stmts = vec![Stmt::Return(Some(Expr::lit(Literal::Int(0), JType::INT)))];

        // 2. Named composable WITHOUT `KmFunction` (Screen) + synthetic lambda block (`Screen$lambda$0`).
        //    Include `DECLARED_SYNCHRONIZED | STRICT` (`0x20800`) to verify `build_fun_decl_from_jvm`
        //    preserves `@Synchronized` and `@Strictfp`.
        let mut m_sc = MethodAst::new(
            screen_mid,
            MethodKind::Static,
            AccessFlags(0x20819),
            JType::VOID,
        );
        m_sc.params = vec![
            JParam {
                local: LocalId(0),
                annotations: Vec::new(),
            },
            JParam {
                local: LocalId(1),
                annotations: Vec::new(),
            },
            JParam {
                local: LocalId(2),
                annotations: Vec::new(),
            },
        ];
        m_sc.body.locals = vec![
            make_local(JType::class(str_ty), LocalRole::Param),
            make_local(JType::class(comp_ty), LocalRole::Param),
            make_local(JType::INT, LocalRole::Param),
        ];
        m_sc.body.stmts = vec![Stmt::Return(None)];

        let mut m_lam = MethodAst::new(
            lambda0_mid,
            MethodKind::Static,
            AccessFlags(0x101a),
            JType::VOID,
        );
        m_lam.params = vec![
            JParam {
                local: LocalId(0),
                annotations: Vec::new(),
            },
            JParam {
                local: LocalId(1),
                annotations: Vec::new(),
            },
        ];
        m_lam.body.locals = vec![
            make_local(JType::class(comp_ty), LocalRole::Param),
            make_local(JType::INT, LocalRole::Param),
        ];
        m_lam.body.stmts = vec![Stmt::Return(None)];

        let mut cls = ClassAst::new(sc_cid, sc_ty, AccessFlags(0x11));
        cls.members.push(MemberAst::Method(m_nr));
        cls.members.push(MemberAst::Method(m_sc));
        cls.members.push(MemberAst::Method(m_lam));
        let mut unit = UnitAst::new(sc_cid, vec![cls]);
        let sigs = UnitSignatures::default();
        let lift = |id: MethodId| plan_util::lift_method(program, id);
        let facts = UnitFacts {
            program,
            plan: full_plan,
            sigs: &sigs,
            methods: &[],
            lift_other: &lift,
            unit: uid,
        };
        let mut fuel = Fuel::new(2_000_000);
        assert!(pass_by_name("composable signature").run(&mut unit, &facts, &mut fuel));

        // Named composables received synthesized `KotlinFunDecl`!
        let (_, nr_after) = unit.method(non_restart_mid).unwrap();
        let nr_kd = nr_after
            .kotlin
            .as_deref()
            .expect("metadata-less named composable must synthesize KotlinFunDecl");
        assert!(nr_kd.modifiers.flags.contains(KFlags::COMPOSABLE));
        assert_eq!(
            nr_kd.params.len(),
            1,
            "Composer + $changed must be truncated"
        );
        assert_eq!(nr_kd.params[0].name.as_ref(), "p0");
        assert_eq!(nr_kd.params[0].ty.null(), KNull::Platform);
        assert_eq!(nr_kd.ret.ty, JType::INT);

        let (_, sc_after) = unit.method(screen_mid).unwrap();
        let sc_kd = sc_after
            .kotlin
            .as_deref()
            .expect("metadata-less Screen must synthesize KotlinFunDecl");
        assert!(sc_kd.modifiers.flags.contains(KFlags::COMPOSABLE));
        assert_eq!(sc_kd.params.len(), 1);
        assert!(
            sc_kd
                .modifiers
                .jvm
                .contains(&dexrs_ast::JvmAnnotation::Synchronized),
            "build_fun_decl_from_jvm must preserve @Synchronized: {:?}",
            sc_kd.modifiers.jvm
        );
        assert!(
            sc_kd
                .modifiers
                .jvm
                .contains(&dexrs_ast::JvmAnnotation::Strictfp),
            "build_fun_decl_from_jvm must preserve @Strictfp: {:?}",
            sc_kd.modifiers.jvm
        );

        // Synthetic `$lambda$0` stayed `is_lambda_block = true` -> NO `KotlinFunDecl`!
        let (_, lam_after) = unit.method(lambda0_mid).unwrap();
        assert!(lam_after.compose.is_some());
        assert!(
            lam_after.kotlin.is_none(),
            "synthetic composable lambda block must remain is_lambda_block = true"
        );

        // 3. Metadata-less composable with `$default` bit 1 tested on param 1 MUST refuse
        //    intrinsic `remember` on defaulted param 1!
        let rt = planned.program.runtime();
        let rem_val = rt.methods(RuntimeRole::RememberedValue)[0];
        let upd_rem = rt.methods(RuntimeRole::UpdateRememberedValue)[0];
        let get_empty = rt.methods(RuntimeRole::GetEmpty)[0];
        let mut b = IrBuilder::new(def_screen_mid, MethodMeta::default());
        let _p0 = b.new_param(TypeHint::Ref);
        let p1 = b.new_param(TypeHint::Int32);
        let c_p = b.new_param(TypeHint::Ref);
        let ch_p = b.new_param(TypeHint::Int32);
        let def_p = b.new_param(TypeHint::Int32);
        let b0 = b.new_block(CodeUnit(0));
        let b_def = b.new_block(CodeUnit(8));
        let b_join = b.new_block(CodeUnit(12));
        let b_calc = b.new_block(CodeUnit(24));
        let b_done = b.new_block(CodeUnit(30));
        b.set_entry(b0);
        // Test `$default & 2` (marks param 1 as defaulted!).
        let c2 = b.new_value(TypeHint::Int32);
        b.push_inst(
            b0,
            Op::Const {
                dst: c2,
                value: ConstValue::I32(2),
            },
            CodeUnit(0),
        );
        let d_and = b.new_value(TypeHint::Int32);
        b.push_inst(
            b0,
            Op::Binary {
                dst: d_and,
                op: BinOp::And,
                kind: NumKind::Int,
                lhs: def_p,
                rhs: c2,
            },
            CodeUnit(2),
        );
        b.set_term(
            b0,
            Terminator::If {
                cond: Cond::Ne,
                lhs: d_and,
                rhs: None,
                then_: b_def,
                else_: b_join,
            },
            Some(CodeUnit(4)),
        );
        let c42 = b.new_value(TypeHint::Int32);
        b.push_inst(
            b_def,
            Op::Const {
                dst: c42,
                value: ConstValue::I32(42),
            },
            CodeUnit(8),
        );
        b.set_term(b_def, Terminator::Goto(b_join), Some(CodeUnit(10)));
        // Intrinsic `remember` testing slot 1 (`7 << 4 == 112`, `2 << 4 == 32`).
        let p1_phi = b.new_value(TypeHint::Int32);
        let phi_ops = b.operands(&[p1, c42]);
        b.push_inst(
            b_join,
            Op::Phi {
                dst: p1_phi,
                args: phi_ops,
            },
            CodeUnit(12),
        );
        let c112 = b.new_value(TypeHint::Int32);
        b.push_inst(
            b_join,
            Op::Const {
                dst: c112,
                value: ConstValue::I32(112),
            },
            CodeUnit(13),
        );
        let mask1 = b.new_value(TypeHint::Int32);
        b.push_inst(
            b_join,
            Op::Binary {
                dst: mask1,
                op: BinOp::And,
                kind: NumKind::Int,
                lhs: ch_p,
                rhs: c112,
            },
            CodeUnit(14),
        );
        let c32 = b.new_value(TypeHint::Int32);
        b.push_inst(
            b_join,
            Op::Const {
                dst: c32,
                value: ConstValue::I32(32),
            },
            CodeUnit(15),
        );
        let rv = b.new_value(TypeHint::Ref);
        let rv_ops = b.operands(&[c_p]);
        b.push_inst(
            b_join,
            Op::Invoke {
                dst: Some(rv),
                kind: InvokeKind::Interface,
                target: InvokeTarget::Method(rem_val),
                args: rv_ops,
            },
            CodeUnit(16),
        );
        let _ = (srg, erg, upd_rem, get_empty);
        b.set_term(
            b_join,
            Terminator::If {
                cond: Cond::Eq,
                lhs: mask1,
                rhs: Some(c32),
                then_: b_calc,
                else_: b_done,
            },
            Some(CodeUnit(20)),
        );
        let u_ops = b.operands(&[c_p, rv]);
        b.push_inst(
            b_calc,
            Op::Invoke {
                dst: None,
                kind: InvokeKind::Interface,
                target: InvokeTarget::Method(upd_rem),
                args: u_ops,
            },
            CodeUnit(24),
        );
        b.set_term(b_calc, Terminator::Goto(b_done), Some(CodeUnit(28)));
        b.set_term(b_done, Terminator::Return(None), Some(CodeUnit(30)));
        let def_ir = b.finish().expect("finish def_ir");

        let mut m_def = MethodAst::new(
            def_screen_mid,
            MethodKind::Static,
            AccessFlags(0x19),
            JType::VOID,
        );
        m_def.body.stmts.push(Stmt::Return(None));
        let mut cls2 = ClassAst::new(sc_cid, sc_ty, AccessFlags(0x11));
        cls2.members.push(MemberAst::Method(m_def));
        let mut unit2 = UnitAst::new(sc_cid, vec![cls2]);
        let lift_def = |id: MethodId| {
            if id == def_screen_mid {
                Some(def_ir.clone())
            } else {
                plan_util::lift_method(program, id)
            }
        };
        let facts2 = UnitFacts {
            program,
            plan: full_plan,
            sigs: &sigs,
            methods: &[],
            lift_other: &lift_def,
            unit: uid,
        };
        let mut fuel2 = Fuel::new(2_000_000);
        assert!(
            !pass_by_name("composable signature").run(&mut unit2, &facts2, &mut fuel2),
            "metadata-less composable must refuse intrinsic remember on defaulted parameter"
        );
    });
}

#[test]
fn kotlin_compose_r8o_has_zero_restart_lambda_static_read_fallbacks() {
    let dex_path = dexrs_testkit::fixtures_dir().join("kotlin-compose.r8o.dex");
    plan_util::with_program(&dex_path, |program| {
        let opts = KotlinOptions {
            compose_plain: false,
            libraries: compose_libs(),
            budgets: KotlinBudgets::DEFAULT,
            ..KotlinOptions::default()
        };
        let mut fuel = Fuel::new(opts.budgets.plan);
        let lift = |m| plan_util::lift_method(program, m);
        let kp = plan(program, &opts, &lift, &mut fuel);
        let base_plan = plan_util::build_units(program);
        let ku = languages(&kp, program, base_plan.units(), None, &lift, &mut fuel);
        let fallbacks = ku.fallback_counts();
        assert!(
            !fallbacks
                .iter()
                .any(|(reason, _)| reason.contains("restart lambda has unexpected static read")),
            "kotlin-compose.r8o.dex must have ZERO restart-lambda static-read fallbacks, got {fallbacks:?}"
        );
    });
}

#[test]
fn metadata_free_default_stubs_fold_same_unit_cross_unit_and_reject_shifted_ext() {
    with_synth_program(StrippedKotlinMode::Auto, |program, full_plan, planned| {
        let sym = program.symbols();
        let def_ty = sym.lookup_type("Ltest/StrippedDefaultsKt;").unwrap();
        let def_cid = program.class_id(def_ty).unwrap();
        let ctor_ty = sym.lookup_type("Ltest/StrippedCtorDefaults;").unwrap();
        let ctor_cid = program.class_id(ctor_ty).unwrap();
        let call_ty = sym.lookup_type("Ltest/StrippedCallerKt;").unwrap();
        let call_cid = program.class_id(call_ty).unwrap();
        let def_uid = full_plan.unit_of(def_cid).unwrap();
        let ctor_uid = full_plan.unit_of(ctor_cid).unwrap();
        let call_uid = full_plan.unit_of(call_cid).unwrap();
        let obj_jty = JType::class(program.object_type());
        let str_jty = JType::class(sym.lookup_type("Ljava/lang/String;").unwrap());
        let dcm_jty = JType::class(
            sym.lookup_type("Lkotlin/jvm/internal/DefaultConstructorMarker;")
                .unwrap(),
        );

        let compute_mid = find_method(program, "Ltest/StrippedDefaultsKt;", "compute");
        let compute_def_mid = find_method(program, "Ltest/StrippedDefaultsKt;", "compute$default");
        let ext_mid = find_method(program, "Ltest/StrippedDefaultsKt;", "extShift");
        let ext_def_mid = find_method(program, "Ltest/StrippedDefaultsKt;", "extShift$default");
        let call_compute_mid = find_method(program, "Ltest/StrippedCallerKt;", "callCompute");

        // Find `<init>(II)V` and `<init>(IIILDefaultConstructorMarker;)V`.
        let ctor_cls_def = program.get_class_by_id(ctor_cid).unwrap();
        let ctor_mid = ctor_cls_def
            .methods
            .iter()
            .find(|m| {
                sym.get_string(sym.method(m.id).name) == Some("<init>") && !m.access.is_synthetic()
            })
            .unwrap()
            .id;
        let ctor_def_mid = ctor_cls_def
            .methods
            .iter()
            .find(|m| {
                sym.get_string(sym.method(m.id).name) == Some("<init>") && m.access.is_synthetic()
            })
            .unwrap()
            .id;

        assert!(planned.program.decl_of_method(compute_mid).is_none());
        assert!(
            planned
                .program
                .facts()
                .default_stub(compute_def_mid)
                .is_some()
        );
        assert!(planned.program.facts().default_stub(ext_def_mid).is_some());
        assert!(planned.program.facts().default_stub(ctor_def_mid).is_some());
        assert!(planned.units.is_kotlin_unit(def_uid));
        assert!(planned.units.is_kotlin_unit(ctor_uid));

        // 1. Same-unit metadata-free `$default` function folding WITH non-trailing named call
        //    `compute$default(0, 7, 1, null)` -> `compute(p1 = 7)`!
        let mut m_compute = MethodAst::new(
            compute_mid,
            MethodKind::Static,
            AccessFlags(0x19),
            JType::INT,
        );
        m_compute.params = vec![
            JParam {
                local: LocalId(0),
                annotations: Vec::new(),
            },
            JParam {
                local: LocalId(1),
                annotations: Vec::new(),
            },
        ];
        m_compute.body.locals = vec![
            make_local(JType::INT, LocalRole::Param),
            make_local(JType::INT, LocalRole::Param),
        ];
        m_compute.body.stmts = vec![Stmt::Return(Some(Expr::local(LocalId(0), JType::INT)))];

        let mut m_compute_def = MethodAst::new(
            compute_def_mid,
            MethodKind::Static,
            AccessFlags(0x1019),
            JType::INT,
        );
        m_compute_def.params = vec![
            JParam {
                local: LocalId(0),
                annotations: Vec::new(),
            },
            JParam {
                local: LocalId(1),
                annotations: Vec::new(),
            },
            JParam {
                local: LocalId(2),
                annotations: Vec::new(),
            },
            JParam {
                local: LocalId(3),
                annotations: Vec::new(),
            },
        ];
        m_compute_def.body.locals = vec![
            make_local(JType::INT, LocalRole::Param),
            make_local(JType::INT, LocalRole::Param),
            make_local(JType::INT, LocalRole::Param),
            make_local(obj_jty.clone(), LocalRole::Param),
        ];
        m_compute_def.body.stmts = vec![
            Stmt::If {
                cond: Expr::synth(
                    ExprKind::Binary {
                        op: JBinOp::Ne,
                        l: Box::new(Expr::synth(
                            ExprKind::Binary {
                                op: JBinOp::And,
                                l: Box::new(Expr::local(LocalId(2), JType::INT)),
                                r: Box::new(Expr::lit(Literal::Int(1), JType::INT)),
                            },
                            JType::INT,
                        )),
                        r: Box::new(Expr::lit(Literal::Int(0), JType::INT)),
                    },
                    JType::BOOLEAN,
                ),
                then: vec![Stmt::Expr(Expr::synth(
                    ExprKind::Assign {
                        target: Box::new(Expr::local(LocalId(0), JType::INT)),
                        op: None,
                        value: Box::new(Expr::lit(Literal::Int(5), JType::INT)),
                    },
                    JType::INT,
                ))],
                else_: Vec::new(),
            },
            Stmt::Return(Some(Expr::synth(
                ExprKind::Call {
                    recv: None,
                    target: InvokeTarget::Method(compute_mid),
                    kind: InvokeKind::Static,
                    type_args: Vec::new(),
                    args: vec![
                        Expr::local(LocalId(0), JType::INT),
                        Expr::local(LocalId(1), JType::INT),
                    ],
                },
                JType::INT,
            ))),
        ];

        // Shifted extension stub `extShift$default(recv, p1, p2, mask, handler)` where bit 0
        // assigns p1 (index 1, NOT index 0) -> MUST be refused!
        let mut m_ext = MethodAst::new(ext_mid, MethodKind::Static, AccessFlags(0x19), JType::INT);
        m_ext.params = vec![
            JParam {
                local: LocalId(0),
                annotations: Vec::new(),
            },
            JParam {
                local: LocalId(1),
                annotations: Vec::new(),
            },
            JParam {
                local: LocalId(2),
                annotations: Vec::new(),
            },
        ];
        m_ext.body.locals = vec![
            make_local(str_jty.clone(), LocalRole::Param),
            make_local(JType::INT, LocalRole::Param),
            make_local(JType::INT, LocalRole::Param),
        ];
        m_ext.body.stmts = vec![Stmt::Return(Some(Expr::local(LocalId(1), JType::INT)))];

        let mut m_ext_def = MethodAst::new(
            ext_def_mid,
            MethodKind::Static,
            AccessFlags(0x1019),
            JType::INT,
        );
        m_ext_def.params = vec![
            JParam {
                local: LocalId(0),
                annotations: Vec::new(),
            },
            JParam {
                local: LocalId(1),
                annotations: Vec::new(),
            },
            JParam {
                local: LocalId(2),
                annotations: Vec::new(),
            },
            JParam {
                local: LocalId(3),
                annotations: Vec::new(),
            },
            JParam {
                local: LocalId(4),
                annotations: Vec::new(),
            },
        ];
        m_ext_def.body.locals = vec![
            make_local(str_jty, LocalRole::Param),
            make_local(JType::INT, LocalRole::Param),
            make_local(JType::INT, LocalRole::Param),
            make_local(JType::INT, LocalRole::Param),
            make_local(obj_jty.clone(), LocalRole::Param),
        ];
        m_ext_def.body.stmts = vec![
            Stmt::If {
                cond: Expr::synth(
                    ExprKind::Binary {
                        op: JBinOp::Ne,
                        l: Box::new(Expr::synth(
                            ExprKind::Binary {
                                op: JBinOp::And,
                                l: Box::new(Expr::local(LocalId(3), JType::INT)),
                                r: Box::new(Expr::lit(Literal::Int(1), JType::INT)),
                            },
                            JType::INT,
                        )),
                        r: Box::new(Expr::lit(Literal::Int(0), JType::INT)),
                    },
                    JType::BOOLEAN,
                ),
                then: vec![Stmt::Expr(Expr::synth(
                    ExprKind::Assign {
                        target: Box::new(Expr::local(LocalId(1), JType::INT)),
                        op: None,
                        value: Box::new(Expr::lit(Literal::Int(3), JType::INT)),
                    },
                    JType::INT,
                ))],
                else_: Vec::new(),
            },
            Stmt::Return(Some(Expr::synth(
                ExprKind::Call {
                    recv: None,
                    target: InvokeTarget::Method(ext_mid),
                    kind: InvokeKind::Static,
                    type_args: Vec::new(),
                    args: vec![
                        Expr::local(LocalId(0), JType::class(program.object_type())),
                        Expr::local(LocalId(1), JType::INT),
                        Expr::local(LocalId(2), JType::INT),
                    ],
                },
                JType::INT,
            ))),
        ];

        // Metadata-free `$default` constructor + target constructor + in-unit named call!
        let mut m_ctor = MethodAst::new(
            ctor_mid,
            MethodKind::Constructor,
            AccessFlags(0x10001),
            JType::VOID,
        );
        m_ctor.params = vec![
            JParam {
                local: LocalId(0),
                annotations: Vec::new(),
            },
            JParam {
                local: LocalId(1),
                annotations: Vec::new(),
            },
        ];
        m_ctor.body.locals = vec![
            make_local(JType::INT, LocalRole::Param),
            make_local(JType::INT, LocalRole::Param),
        ];
        m_ctor.body.stmts = vec![Stmt::Return(None)];

        let mut m_ctor_def = MethodAst::new(
            ctor_def_mid,
            MethodKind::Constructor,
            AccessFlags(0x11001),
            JType::VOID,
        );
        m_ctor_def.params = vec![
            JParam {
                local: LocalId(0),
                annotations: Vec::new(),
            },
            JParam {
                local: LocalId(1),
                annotations: Vec::new(),
            },
            JParam {
                local: LocalId(2),
                annotations: Vec::new(),
            },
            JParam {
                local: LocalId(3),
                annotations: Vec::new(),
            },
        ];
        m_ctor_def.body.locals = vec![
            make_local(JType::INT, LocalRole::Param),
            make_local(JType::INT, LocalRole::Param),
            make_local(JType::INT, LocalRole::Param),
            make_local(dcm_jty, LocalRole::Param),
        ];
        m_ctor_def.body.stmts = vec![
            Stmt::If {
                cond: Expr::synth(
                    ExprKind::Binary {
                        op: JBinOp::Ne,
                        l: Box::new(Expr::synth(
                            ExprKind::Binary {
                                op: JBinOp::And,
                                l: Box::new(Expr::local(LocalId(2), JType::INT)),
                                r: Box::new(Expr::lit(Literal::Int(1), JType::INT)),
                            },
                            JType::INT,
                        )),
                        r: Box::new(Expr::lit(Literal::Int(0), JType::INT)),
                    },
                    JType::BOOLEAN,
                ),
                then: vec![Stmt::Expr(Expr::synth(
                    ExprKind::Assign {
                        target: Box::new(Expr::local(LocalId(0), JType::INT)),
                        op: None,
                        value: Box::new(Expr::lit(Literal::Int(4), JType::INT)),
                    },
                    JType::INT,
                ))],
                else_: Vec::new(),
            },
            Stmt::CtorCall {
                kind: dexrs_ast::CtorKind::This,
                outer: None,
                ctor: Some(ctor_mid),
                args: vec![
                    Expr::local(LocalId(0), JType::INT),
                    Expr::local(LocalId(1), JType::INT),
                ],
                implicit: false,
            },
        ];

        // In-unit caller calling `compute$default(0, 7, 1, null)` and cross-unit `new StrippedCtorDefaults(0, 9, 1, null)`.
        let mut m_in_unit_caller = MethodAst::new(
            MethodId(u32::MAX - 1),
            MethodKind::Static,
            AccessFlags(0x19),
            JType::INT,
        );
        m_in_unit_caller.body.stmts = vec![
            Stmt::Expr(Expr::synth(
                ExprKind::New {
                    ty: JType::class(ctor_ty),
                    outer: None,
                    ctor: Some(ctor_def_mid),
                    args: vec![
                        Expr::lit(Literal::Int(0), JType::INT),
                        Expr::lit(Literal::Int(9), JType::INT),
                        Expr::lit(Literal::Int(1), JType::INT),
                        Expr::lit(Literal::Null, JType::Null),
                    ],
                    body: None,
                },
                JType::class(ctor_ty),
            )),
            Stmt::Return(Some(Expr::synth(
                ExprKind::Call {
                    recv: None,
                    target: InvokeTarget::Method(compute_def_mid),
                    kind: InvokeKind::Static,
                    type_args: Vec::new(),
                    args: vec![
                        Expr::lit(Literal::Int(0), JType::INT),
                        Expr::lit(Literal::Int(7), JType::INT),
                        Expr::lit(Literal::Int(1), JType::INT),
                        Expr::lit(Literal::Null, JType::Null),
                    ],
                },
                JType::INT,
            ))),
        ];

        let mut cls = ClassAst::new(def_cid, def_ty, AccessFlags(0x11));
        cls.members.push(MemberAst::Method(m_compute));
        cls.members.push(MemberAst::Method(m_compute_def));
        cls.members.push(MemberAst::Method(m_ext));
        cls.members.push(MemberAst::Method(m_ext_def));
        cls.members.push(MemberAst::Method(m_in_unit_caller));

        let mut unit = UnitAst::new(def_cid, vec![cls]);
        let sigs = UnitSignatures::default();
        let lift = |id: MethodId| plan_util::lift_method(program, id);
        let facts = UnitFacts {
            program,
            plan: full_plan,
            sigs: &sigs,
            methods: &[],
            lift_other: &lift,
            unit: def_uid,
        };
        let mut fuel = Fuel::new(2_000_000);
        // Run fixed-point over `$default function`, `$default call`.
        for _ in 0..3 {
            let mut progress = false;
            progress |= pass_by_name("$default function").run(&mut unit, &facts, &mut fuel);
            progress |= pass_by_name("$default call").run(&mut unit, &facts, &mut fuel);
            if !progress {
                break;
            }
        }

        // Also run `$default constructor` on `StrippedCtorDefaults`'s own unit.
        let mut ctor_cls_ast = ClassAst::new(ctor_cid, ctor_ty, AccessFlags(0x11));
        ctor_cls_ast.members.push(MemberAst::Method(m_ctor));
        ctor_cls_ast.members.push(MemberAst::Method(m_ctor_def));
        let mut ctor_unit = UnitAst::new(ctor_cid, vec![ctor_cls_ast]);
        let ctor_facts = UnitFacts {
            program,
            plan: full_plan,
            sigs: &sigs,
            methods: &[],
            lift_other: &lift,
            unit: ctor_uid,
        };
        assert!(pass_by_name("$default constructor").run(&mut ctor_unit, &ctor_facts, &mut fuel));
        let (_, ctor_def_after) = ctor_unit.method(ctor_def_mid).unwrap();
        assert!(
            ctor_def_after.hidden.is_some(),
            "metadata-free $default constructor stub must be folded and hidden"
        );

        // `compute$default` folded and hidden, `compute` has synthesized `KotlinFunDecl` with p0 = 5!
        let (_, comp_after) = unit.method(compute_mid).unwrap();
        let comp_kd = comp_after.kotlin.as_deref().expect("compute.kotlin");
        assert_eq!(comp_kd.params.len(), 2);
        assert_eq!(comp_kd.params[0].name.as_ref(), "p0");
        assert!(comp_kd.params[0].default.is_some());
        assert_eq!(comp_kd.params[1].name.as_ref(), "p1");
        let (_, comp_def_after) = unit.method(compute_def_mid).unwrap();
        assert!(
            comp_def_after.hidden.is_some(),
            "compute$default must be hidden"
        );

        // `extShift$default` MUST NOT be folded or hidden!
        let (_, ext_def_after) = unit.method(ext_def_mid).unwrap();
        assert!(
            ext_def_after.hidden.is_none(),
            "shifted metadata-less extension $default stub must NOT be hidden"
        );

        // In-unit named calls rewritten to `KCall(p1 = 7)` and `KNew(p1 = 9)`!
        let (_, in_caller_after) = unit.method(MethodId(u32::MAX - 1)).unwrap();
        let Stmt::Expr(Expr {
            kind: ExprKind::KNew(kn),
            ..
        }) = &in_caller_after.body.stmts[0]
        else {
            panic!("expected KNew, got {:?}", in_caller_after.body.stmts[0]);
        };
        assert_eq!(kn.ctor, ctor_mid);
        assert_eq!(kn.args.len(), 1);
        assert_eq!(kn.args[0].name.as_deref(), Some("p1"));

        let Stmt::Return(Some(Expr {
            kind: ExprKind::KCall(kc),
            ..
        })) = &in_caller_after.body.stmts[1]
        else {
            panic!("expected KCall, got {:?}", in_caller_after.body.stmts[1]);
        };
        assert_eq!(kc.target, compute_mid);
        assert_eq!(kc.args.len(), 1);
        assert_eq!(kc.args[0].name.as_deref(), Some("p1"));

        // 2. Cross-unit calls from `StrippedCaller`:
        //    - `compute$default(0, 7, 1, null)` rewrites to `KCall(p1 = 7)`
        //    - `extShift$default(null, 0, 5, 1, null)` is REFUSED (bit 0 shifts to param 1)!
        let mut m_cross = MethodAst::new(
            call_compute_mid,
            MethodKind::Static,
            AccessFlags(0x19),
            JType::INT,
        );
        m_cross.body.stmts = vec![
            Stmt::Expr(Expr::synth(
                ExprKind::Call {
                    recv: None,
                    target: InvokeTarget::Method(ext_def_mid),
                    kind: InvokeKind::Static,
                    type_args: Vec::new(),
                    args: vec![
                        Expr::lit(Literal::Null, JType::Null),
                        Expr::lit(Literal::Int(0), JType::INT),
                        Expr::lit(Literal::Int(5), JType::INT),
                        Expr::lit(Literal::Int(1), JType::INT),
                        Expr::lit(Literal::Null, JType::Null),
                    ],
                },
                JType::INT,
            )),
            Stmt::Return(Some(Expr::synth(
                ExprKind::Call {
                    recv: None,
                    target: InvokeTarget::Method(compute_def_mid),
                    kind: InvokeKind::Static,
                    type_args: Vec::new(),
                    args: vec![
                        Expr::lit(Literal::Int(0), JType::INT),
                        Expr::lit(Literal::Int(7), JType::INT),
                        Expr::lit(Literal::Int(1), JType::INT),
                        Expr::lit(Literal::Null, JType::Null),
                    ],
                },
                JType::INT,
            ))),
        ];
        let mut call_cls = ClassAst::new(call_cid, call_ty, AccessFlags(0x11));
        call_cls.members.push(MemberAst::Method(m_cross));
        let mut call_unit = UnitAst::new(call_cid, vec![call_cls]);
        let call_facts = UnitFacts {
            program,
            plan: full_plan,
            sigs: &sigs,
            methods: &[],
            lift_other: &lift,
            unit: call_uid,
        };
        let mut call_fuel = Fuel::new(2_000_000);
        assert!(pass_by_name("$default call").run(&mut call_unit, &call_facts, &mut call_fuel));

        let (_, cross_after) = call_unit.method(call_compute_mid).unwrap();
        assert!(
            matches!(
                &cross_after.body.stmts[0],
                Stmt::Expr(Expr {
                    kind: ExprKind::Call {
                        target: InvokeTarget::Method(m),
                        ..
                    },
                    ..
                }) if *m == ext_def_mid
            ),
            "cross-unit shifted metadata-less extension $default MUST stay raw Call"
        );
        let Stmt::Return(Some(Expr {
            kind: ExprKind::KCall(kc),
            ..
        })) = &cross_after.body.stmts[1]
        else {
            panic!(
                "expected cross-unit KCall, got {:?}",
                cross_after.body.stmts[1]
            );
        };
        assert_eq!(kc.target, compute_mid);
        assert_eq!(kc.args.len(), 1);
        assert_eq!(kc.args[0].name.as_deref(), Some("p1"));
    });
}
