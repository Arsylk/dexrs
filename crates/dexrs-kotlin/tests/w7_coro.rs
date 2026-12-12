#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::print_stdout,
    clippy::print_stderr,
    clippy::too_many_lines
)]

//! Wave 7 Unit 1 (`w7-coro-r8`) regression tests & real-APK diagnostics covering:
//! 1. R8 1-arg `throw-ISE(String)` and `return-ISE(String)` RBI outline helpers (e.g.
//!    `Lje0;->l(Ljava/lang/String;)V`, `Lokio/Segment$$ExternalSyntheticBUOutline0;->m(String)V`)
//!    with hoisted dominating-block RBI string constants (and strict rejection of wrong exception
//!    type or wrong message string).
//! 2. `$r8$lambda$` static nested-lambda helpers lacking `ACC_SYNTHETIC` on `SuspendLambda`
//!    classes (while still rejecting non-`$r8$lambda$` non-synthetic external static calls).
//! 3. R8 0-suspension-point `SuspendLambda` arms where R8 dead-code-eliminated `label` and the
//!    dispatch switch completely (retaining only `throwOnFailure(p1)` + dead sentinel load).
//! 4. Extended `ContinuationImpl.invokeSuspend` shapes: value-class / `kotlin.Result` boxing tails
//!    (`if (r == COROUTINE_SUSPENDED) return r; return Box.box-impl(r)` / R8-inlined
//!    `if (r != null) new Box(r) else null`) and `Nothing`-returning owners
//!    (`owner(..., this); return COROUTINE_SUSPENDED`).

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::Path;

use dexrs_container::Artifact;
use dexrs_format::bytes::encode_uleb128;
use dexrs_format::header::adler32;
use dexrs_format::mutf8;
use dexrs_idioms::{DeclRefs, Plan, PlanParts, RefKey, UnitId, UnitParts, referring_classes};
use dexrs_ir::{
    Block, BlockId, Cond, ConstValue, Def, EdgeKind, Fuel, Inst, InstId, InvokeKind, InvokeTarget,
    MethodIr, Op, Operands, Pred, Succ, Terminator, TypeHint, Value, ValueId,
};
use dexrs_kotlin::{
    DeletedRole, KotlinOptions, KotlinStage, PlanCx, RuntimeRole, StrippedKotlinMode, invert,
    languages, plan,
};
use dexrs_model::{ClassId, CodeUnit, Enclosing, MethodId, Program, Role};

#[allow(dead_code)]
#[path = "common/plan_util.rs"]
mod plan_util;

// ---------------------------------------------------------------------------
// Minimal spec-compliant DEX 035 builder for targeted coroutine tests
// ---------------------------------------------------------------------------

struct DexMethodSpec<'a> {
    class: &'a str,
    name: &'a str,
    shorty: &'a str,
    ret: &'a str,
    params: Vec<&'a str>,
    access: u32,
    is_virtual: bool,
    registers: u16,
    ins: u16,
    outs: u16,
    code: Option<Vec<u16>>,
}

struct DexClassSpec<'a> {
    desc: &'a str,
    super_desc: &'a str,
    interfaces: Vec<&'a str>,
    access: u32,
}

struct DexMethodRef<'a> {
    class: &'a str,
    name: &'a str,
    shorty: &'a str,
    ret: &'a str,
    params: Vec<&'a str>,
}

fn build_synth_dex<'a>(
    classes: &[DexClassSpec<'a>],
    extra_refs: &[DexMethodRef<'a>],
    extra_strings: &[&'a str],
    mut methods: Vec<DexMethodSpec<'a>>,
    build_code: impl FnOnce(
        &HashMap<(&'a str, &'a str, &'a str), u16>,
        &HashMap<&'a str, u16>,
        &HashMap<&str, u16>,
        &mut [DexMethodSpec<'a>],
    ),
) -> Vec<u8> {
    let mut string_set: BTreeSet<String> = BTreeSet::new();
    let mut type_set: BTreeSet<&'a str> = BTreeSet::new();
    let mut proto_set: BTreeSet<(&'a str, &'a str, Vec<&'a str>)> = BTreeSet::new();
    let mut method_keys: BTreeSet<(&'a str, &'a str, &'a str, &'a str, Vec<&'a str>)> =
        BTreeSet::new();

    for &s in extra_strings {
        string_set.insert(s.to_owned());
    }
    for c in classes {
        string_set.insert(c.desc.to_owned());
        string_set.insert(c.super_desc.to_owned());
        type_set.insert(c.desc);
        type_set.insert(c.super_desc);
        for &iface in &c.interfaces {
            string_set.insert(iface.to_owned());
            type_set.insert(iface);
        }
    }
    for r in extra_refs {
        string_set.insert(r.class.to_owned());
        string_set.insert(r.name.to_owned());
        string_set.insert(r.shorty.to_owned());
        string_set.insert(r.ret.to_owned());
        type_set.insert(r.class);
        type_set.insert(r.ret);
        for &p in &r.params {
            string_set.insert(p.to_owned());
            type_set.insert(p);
        }
        proto_set.insert((r.shorty, r.ret, r.params.clone()));
        method_keys.insert((r.class, r.name, r.shorty, r.ret, r.params.clone()));
    }
    for m in &methods {
        string_set.insert(m.class.to_owned());
        string_set.insert(m.name.to_owned());
        string_set.insert(m.shorty.to_owned());
        string_set.insert(m.ret.to_owned());
        type_set.insert(m.class);
        type_set.insert(m.ret);
        for &p in &m.params {
            string_set.insert(p.to_owned());
            type_set.insert(p);
        }
        proto_set.insert((m.shorty, m.ret, m.params.clone()));
        method_keys.insert((m.class, m.name, m.shorty, m.ret, m.params.clone()));
    }

    let strings: Vec<String> = string_set.into_iter().collect();
    let str_idx: HashMap<&str, u32> = strings
        .iter()
        .enumerate()
        .map(|(i, s)| (s.as_str(), u32::try_from(i).unwrap()))
        .collect();
    let str_idx_u16: HashMap<&str, u16> = str_idx
        .iter()
        .map(|(&k, &v)| (k, u16::try_from(v).unwrap()))
        .collect();

    let mut type_descs: Vec<&'a str> = type_set.into_iter().collect();
    type_descs.sort_by_key(|s| str_idx[s]);
    let ty_idx: HashMap<&'a str, u32> = type_descs
        .iter()
        .enumerate()
        .map(|(i, &s)| (s, u32::try_from(i).unwrap()))
        .collect();
    let ty_idx_u16: HashMap<&'a str, u16> = ty_idx
        .iter()
        .map(|(&k, &v)| (k, u16::try_from(v).unwrap()))
        .collect();

    let mut protos: Vec<(&'a str, &'a str, Vec<&'a str>)> = proto_set.into_iter().collect();
    protos.sort_by_key(|(_, ret, ps)| {
        (
            ty_idx[ret],
            ps.iter().map(|p| ty_idx[p]).collect::<Vec<_>>(),
        )
    });
    let proto_idx = |shorty: &str, ret: &str, ps: &[&str]| -> u32 {
        u32::try_from(
            protos
                .iter()
                .position(|(s, r, p)| *s == shorty && *r == ret && p.as_slice() == ps)
                .unwrap(),
        )
        .unwrap()
    };

    let mut all_methods: Vec<(&'a str, &'a str, &'a str, &'a str, Vec<&'a str>)> =
        method_keys.into_iter().collect();
    all_methods.sort_by_key(|(c, n, s, r, ps)| (ty_idx[c], str_idx[n], proto_idx(s, r, ps)));
    let method_idx_map: HashMap<(&'a str, &'a str, &'a str), u16> = all_methods
        .iter()
        .enumerate()
        .map(|(i, &(c, n, s, _, _))| ((c, n, s), u16::try_from(i).unwrap()))
        .collect();

    build_code(&method_idx_map, &ty_idx_u16, &str_idx_u16, &mut methods);

    let string_ids_off = 0x70usize;
    let type_ids_off = string_ids_off + 4 * strings.len();
    let proto_ids_off = type_ids_off + 4 * type_descs.len();
    let method_ids_off = proto_ids_off + 12 * protos.len();
    let class_defs_off = method_ids_off + 8 * all_methods.len();
    let data_base = class_defs_off + 32 * classes.len();

    let align4 = |v: &mut Vec<u8>| {
        while v.len() % 4 != 0 {
            v.push(0);
        }
    };
    let u32_at = |buf: &mut [u8], at: usize, val: u32| {
        buf[at..at + 4].copy_from_slice(&val.to_le_bytes());
    };
    let u16_at = |buf: &mut [u8], at: usize, val: u16| {
        buf[at..at + 2].copy_from_slice(&val.to_le_bytes());
    };

    let mut data = Vec::new();
    let mut string_offs = Vec::new();
    for s in &strings {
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

    let mut proto_param_offs = Vec::new();
    for (_, _, ps) in &protos {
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

    let mut iface_offs = Vec::new();
    for c in classes {
        if c.interfaces.is_empty() {
            iface_offs.push(0u32);
            continue;
        }
        align4(&mut data);
        iface_offs.push(u32::try_from(data_base + data.len()).unwrap());
        data.extend_from_slice(&u32::try_from(c.interfaces.len()).unwrap().to_le_bytes());
        for &iface in &c.interfaces {
            data.extend_from_slice(&u16::try_from(ty_idx[iface]).unwrap().to_le_bytes());
        }
    }
    align4(&mut data);

    let mut code_offs: BTreeMap<u32, u32> = BTreeMap::new();
    for m in &methods {
        let mid = u32::from(method_idx_map[&(m.class, m.name, m.shorty)]);
        if let Some(code) = &m.code {
            align4(&mut data);
            let off = u32::try_from(data_base + data.len()).unwrap();
            code_offs.insert(mid, off);
            data.extend_from_slice(&m.registers.to_le_bytes());
            data.extend_from_slice(&m.ins.to_le_bytes());
            data.extend_from_slice(&m.outs.to_le_bytes());
            data.extend_from_slice(&0u16.to_le_bytes());
            data.extend_from_slice(&0u32.to_le_bytes());
            data.extend_from_slice(&u32::try_from(code.len()).unwrap().to_le_bytes());
            for &cu in code {
                data.extend_from_slice(&cu.to_le_bytes());
            }
        }
    }

    let mut class_data_offs = Vec::new();
    for c in classes {
        let mut direct: Vec<(u32, &DexMethodSpec<'_>)> = Vec::new();
        let mut virt: Vec<(u32, &DexMethodSpec<'_>)> = Vec::new();
        for m in &methods {
            if m.class == c.desc {
                let mid = u32::from(method_idx_map[&(m.class, m.name, m.shorty)]);
                if m.is_virtual {
                    virt.push((mid, m));
                } else {
                    direct.push((mid, m));
                }
            }
        }
        direct.sort_by_key(|(id, _)| *id);
        virt.sort_by_key(|(id, _)| *id);
        if direct.is_empty() && virt.is_empty() {
            class_data_offs.push(0u32);
            continue;
        }
        let off = u32::try_from(data_base + data.len()).unwrap();
        class_data_offs.push(off);
        encode_uleb128(0, &mut data);
        encode_uleb128(0, &mut data);
        encode_uleb128(u32::try_from(direct.len()).unwrap(), &mut data);
        encode_uleb128(u32::try_from(virt.len()).unwrap(), &mut data);
        let mut prev = 0u32;
        for (mid, m) in direct {
            encode_uleb128(mid - prev, &mut data);
            encode_uleb128(m.access, &mut data);
            encode_uleb128(code_offs.get(&mid).copied().unwrap_or(0), &mut data);
            prev = mid;
        }
        let mut prev = 0u32;
        for (mid, m) in virt {
            encode_uleb128(mid - prev, &mut data);
            encode_uleb128(m.access, &mut data);
            encode_uleb128(code_offs.get(&mid).copied().unwrap_or(0), &mut data);
            prev = mid;
        }
    }

    align4(&mut data);
    let map_off = u32::try_from(data_base + data.len()).unwrap();
    let map: [(u16, usize, usize); 7] = [
        (0x0000, 1, 0),
        (0x0001, strings.len(), string_ids_off),
        (0x0002, type_descs.len(), type_ids_off),
        (0x0003, protos.len(), proto_ids_off),
        (0x0005, all_methods.len(), method_ids_off),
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

    let mut out = vec![0u8; data_base];
    out[..8].copy_from_slice(b"dex\n035\0");
    u32_at(&mut out, 32, u32::try_from(data_base + data.len()).unwrap());
    u32_at(&mut out, 36, 0x70);
    u32_at(&mut out, 40, 0x1234_5678);
    u32_at(&mut out, 52, map_off);
    u32_at(&mut out, 56, u32::try_from(strings.len()).unwrap());
    u32_at(&mut out, 60, u32::try_from(string_ids_off).unwrap());
    u32_at(&mut out, 64, u32::try_from(type_descs.len()).unwrap());
    u32_at(&mut out, 68, u32::try_from(type_ids_off).unwrap());
    u32_at(&mut out, 72, u32::try_from(protos.len()).unwrap());
    u32_at(&mut out, 76, u32::try_from(proto_ids_off).unwrap());
    u32_at(&mut out, 88, u32::try_from(all_methods.len()).unwrap());
    u32_at(&mut out, 92, u32::try_from(method_ids_off).unwrap());
    u32_at(&mut out, 96, u32::try_from(classes.len()).unwrap());
    u32_at(&mut out, 100, u32::try_from(class_defs_off).unwrap());
    u32_at(&mut out, 104, u32::try_from(data.len()).unwrap());
    u32_at(&mut out, 108, u32::try_from(data_base).unwrap());

    for (i, &off) in string_offs.iter().enumerate() {
        u32_at(&mut out, string_ids_off + 4 * i, off);
    }
    for (i, &td) in type_descs.iter().enumerate() {
        u32_at(&mut out, type_ids_off + 4 * i, str_idx[td]);
    }
    for (i, ((shorty, ret, _), &poff)) in protos.iter().zip(&proto_param_offs).enumerate() {
        let at = proto_ids_off + 12 * i;
        u32_at(&mut out, at, str_idx[shorty]);
        u32_at(&mut out, at + 4, ty_idx[ret]);
        u32_at(&mut out, at + 8, poff);
    }
    for (i, (c, n, s, r, ps)) in all_methods.iter().enumerate() {
        let at = method_ids_off + 8 * i;
        u16_at(&mut out, at, u16::try_from(ty_idx[c]).unwrap());
        u16_at(
            &mut out,
            at + 2,
            u16::try_from(proto_idx(s, r, ps)).unwrap(),
        );
        u32_at(&mut out, at + 4, str_idx[n]);
    }
    for (i, c) in classes.iter().enumerate() {
        let at = class_defs_off + 32 * i;
        u32_at(&mut out, at, ty_idx[c.desc]);
        u32_at(&mut out, at + 4, c.access);
        u32_at(&mut out, at + 8, ty_idx[c.super_desc]);
        u32_at(&mut out, at + 12, iface_offs[i]);
        u32_at(&mut out, at + 16, 0xFFFF_FFFF);
        u32_at(&mut out, at + 24, class_data_offs[i]);
    }
    out.extend_from_slice(&data);

    let csum = adler32(&out[12..]);
    u32_at(&mut out, 8, csum);
    out
}

fn with_coroutines_and_synth(synth_dex: &[u8], f: impl FnOnce(&Program<'_>)) {
    let base_path = dexrs_testkit::fixtures_dir().join("kotlin-coroutines.dex");
    let art = Artifact::open(&base_path).expect("open kotlin-coroutines.dex");
    let entries = art.dex_entries().expect("entries");
    let mut program = Program::new();
    for entry in &entries {
        let dex = entry.open().expect("open dex");
        program
            .add_dex(&entry.to_string(), dex, Role::Primary)
            .expect("add base dex");
    }
    let s_dex = dexrs_format::Dex::open(synth_dex).expect("open synth dex");
    program
        .add_dex("w7_coro_synth.dex", s_dex, Role::Primary)
        .expect("add synth dex");
    program.finish().expect("finish");
    program.build_xrefs();
    f(&program);
}

fn find_method(program: &Program<'_>, cls: &str, name: &str) -> MethodId {
    let s = program.symbols();
    let ty = s
        .lookup_type(cls)
        .unwrap_or_else(|| panic!("missing {cls}"));
    let def = program
        .class(ty)
        .unwrap_or_else(|| panic!("not defined {cls}"));
    def.methods
        .iter()
        .find(|m| s.get_string(s.method(m.id).name) == Some(name))
        .map_or_else(|| panic!("missing {cls}->{name}"), |m| m.id)
}

/// Replaces the default RBI throw block in `ir` with a call to `helper_m(msg_val)` (where
/// `msg_val` is hoisted into `ir.entry` when `hoist_msg == true`), ending in either dead
/// `return null` (for `void` throwing helpers) or `throw dst` (for ISE-returning helpers).
fn rewrite_rbi_default_to_1arg_helper(
    ir: &mut MethodIr,
    program: &Program<'_>,
    helper_m: MethodId,
    msg_str: &str,
    hoist_msg: bool,
    throw_result: bool,
) {
    let rbi_orig = program
        .symbols()
        .lookup_string("call to 'resume' before 'invoke' with coroutine")
        .expect("rbi string");
    let msg_sid = program
        .symbols()
        .lookup_string(msg_str)
        .unwrap_or_else(|| panic!("missing string {msg_str}"));

    // Find the default block containing `ConstValue::String(rbi_orig)` and `Terminator::Throw`.
    let rbi_blk_idx = ir
        .blocks
        .iter()
        .position(|b| {
            matches!(b.term, Terminator::Throw(_))
                && b.insts.iter().any(|&ii| {
                    matches!(
                        ir.inst(ii).map(|i| i.op),
                        Some(Op::Const {
                            value: ConstValue::String(sid),
                            ..
                        }) if sid == rbi_orig
                    )
                })
        })
        .expect("failed to locate original RBI block");
    let rbi_bid = BlockId(u32::try_from(rbi_blk_idx).unwrap());

    // Allocate `msg_val = Const::String(msg_sid)` either in `ir.entry` (hoisted) or in `rbi_bid`.
    let msg_vid = ValueId(u32::try_from(ir.values.len()).unwrap());
    let msg_iid = InstId(u32::try_from(ir.insts.len()).unwrap());
    ir.values.push(Value {
        def: Def::Inst(msg_iid),
        hint: TypeHint::Ref,
    });
    let msg_block = if hoist_msg { ir.entry } else { rbi_bid };
    ir.insts.push(Inst {
        op: Op::Const {
            dst: msg_vid,
            value: ConstValue::String(msg_sid),
        },
        at: CodeUnit(0),
        block: msg_block,
    });
    if hoist_msg {
        ir.blocks[ir.entry.index()].insts.insert(0, msg_iid);
    }

    // Build `invoke-static helper_m(msg_vid)`.
    let call_start = u32::try_from(ir.operands.len()).unwrap();
    ir.operands.push(msg_vid);
    let call_dst = if throw_result {
        let vid = ValueId(u32::try_from(ir.values.len()).unwrap());
        let call_iid = InstId(u32::try_from(ir.insts.len()).unwrap());
        ir.values.push(Value {
            def: Def::Inst(call_iid),
            hint: TypeHint::Ref,
        });
        Some(vid)
    } else {
        None
    };
    let call_iid = InstId(u32::try_from(ir.insts.len()).unwrap());
    ir.insts.push(Inst {
        op: Op::Invoke {
            kind: InvokeKind::Static,
            target: InvokeTarget::Method(helper_m),
            args: Operands {
                start: call_start,
                len: 1,
            },
            dst: call_dst,
        },
        at: CodeUnit(0),
        block: rbi_bid,
    });

    // Replace `rbi_bid`'s instructions and terminator.
    let mut new_insts = Vec::new();
    if !hoist_msg {
        new_insts.push(msg_iid);
    }
    new_insts.push(call_iid);
    let new_term = if let Some(dst) = call_dst {
        Terminator::Throw(dst)
    } else {
        // Dead `const null; return null` after void throwing outline (exact R8 shape).
        let null_vid = ValueId(u32::try_from(ir.values.len()).unwrap());
        let null_iid = InstId(u32::try_from(ir.insts.len()).unwrap());
        ir.values.push(Value {
            def: Def::Inst(null_iid),
            hint: TypeHint::Ref,
        });
        ir.insts.push(Inst {
            op: Op::Const {
                dst: null_vid,
                value: ConstValue::I32(0),
            },
            at: CodeUnit(0),
            block: rbi_bid,
        });
        new_insts.push(null_iid);
        Terminator::Return(Some(null_vid))
    };
    ir.blocks[rbi_blk_idx].insts = new_insts;
    ir.blocks[rbi_blk_idx].term = new_term;
    ir.blocks[rbi_blk_idx].succs.clear();
}

/// Deliverable 1: R8 1-arg `throw-ISE(String)` and `return-ISE(String)` RBI outline helpers
/// (including hoisted dominating-block RBI strings), plus negative checks for wrong exception
/// class and wrong message string.
#[test]
fn w7_rbi_1arg_outline_helpers_and_hoisted_string() {
    let cls_obj = "Ljava/lang/Object;";
    let cls_str = "Ljava/lang/String;";
    let cls_ise = "Ljava/lang/IllegalStateException;";
    let cls_iae = "Ljava/lang/IllegalArgumentException;";
    let cls_out = "Ltest/RbiOutlines;";
    let rbi_str = "call to 'resume' before 'invoke' with coroutine";
    let bad_str = "not the coroutine resume message";

    let synth = build_synth_dex(
        &[DexClassSpec {
            desc: cls_out,
            super_desc: cls_obj,
            interfaces: vec![],
            access: 0x1011, // PUBLIC FINAL SYNTHETIC
        }],
        &[
            DexMethodRef {
                class: cls_ise,
                name: "<init>",
                shorty: "VL",
                ret: "V",
                params: vec![cls_str],
            },
            DexMethodRef {
                class: cls_iae,
                name: "<init>",
                shorty: "VL",
                ret: "V",
                params: vec![cls_str],
            },
        ],
        &[rbi_str, bad_str],
        vec![
            // static void throwIse(String p0) { throw new IllegalStateException(p0); }
            DexMethodSpec {
                class: cls_out,
                name: "throwIse",
                shorty: "VL",
                ret: "V",
                params: vec![cls_str],
                access: 0x1009,
                is_virtual: false,
                registers: 2,
                ins: 1,
                outs: 2,
                code: Some(vec![]),
            },
            // static IllegalStateException makeIse(String p0) { return new IllegalStateException(p0); }
            DexMethodSpec {
                class: cls_out,
                name: "makeIse",
                shorty: "LL",
                ret: cls_ise,
                params: vec![cls_str],
                access: 0x1009,
                is_virtual: false,
                registers: 2,
                ins: 1,
                outs: 2,
                code: Some(vec![]),
            },
            // static void throwIae(String p0) { throw new IllegalArgumentException(p0); }
            DexMethodSpec {
                class: cls_out,
                name: "throwIae",
                shorty: "VL",
                ret: "V",
                params: vec![cls_str],
                access: 0x1009,
                is_virtual: false,
                registers: 2,
                ins: 1,
                outs: 2,
                code: Some(vec![]),
            },
        ],
        |m_idx, ty_idx, _, defs| {
            let ise_ty = ty_idx[cls_ise];
            let iae_ty = ty_idx[cls_iae];
            let ise_init = m_idx[&(cls_ise, "<init>", "VL")];
            let iae_init = m_idx[&(cls_iae, "<init>", "VL")];
            for d in defs.iter_mut() {
                match d.name {
                    "throwIse" => {
                        // v0 = new-instance ISE; invoke-direct {v0, v1}, ISE.<init>; throw v0
                        d.code = Some(vec![0x0022, ise_ty, 0x2070, ise_init, 0x0010, 0x0027]);
                    }
                    "makeIse" => {
                        // v0 = new-instance ISE; invoke-direct {v0, v1}, ISE.<init>; return-object v0
                        d.code = Some(vec![0x0022, ise_ty, 0x2070, ise_init, 0x0010, 0x0011]);
                    }
                    "throwIae" => {
                        // v0 = new-instance IAE; invoke-direct {v0, v1}, IAE.<init>; throw v0
                        d.code = Some(vec![0x0022, iae_ty, 0x2070, iae_init, 0x0010, 0x0027]);
                    }
                    _ => {}
                }
            }
        },
    );

    with_coroutines_and_synth(&synth, |program| {
        let libs = dexrs_testkit::kotlin_fixture_classpath("coroutines").unwrap_or_default();
        let opts = KotlinOptions {
            libraries: libs,
            ..KotlinOptions::default()
        };
        let unit_plan = plan_util::build_units(program);
        let mut fuel = Fuel::new(opts.budgets.plan);
        let lift = |m| plan_util::lift_method(program, m);
        let kp = plan(program, &opts, &lift, &mut fuel);
        let unit_of = |c: ClassId| unit_plan.unit_of(c);
        let is_kt = |_u: UnitId| true;
        let cx = PlanCx::new(
            program,
            &kp,
            &is_kt,
            &unit_of,
            None,
            &lift,
            Fuel::new(opts.budgets.method),
        );

        let two_steps = find_method(program, "Lfx/kotlin/coroutines/CoroutinesKt;", "twoSteps");
        let base_ir = lift(two_steps).expect("lift twoSteps");
        let throw_ise = find_method(program, cls_out, "throwIse");
        let make_ise = find_method(program, cls_out, "makeIse");
        let throw_iae = find_method(program, cls_out, "throwIae");

        // 1. Positive: 1-arg void throw-ISE helper with RBI string hoisted to entry block.
        let mut ir_hoisted = base_ir.clone();
        rewrite_rbi_default_to_1arg_helper(
            &mut ir_hoisted,
            program,
            throw_ise,
            rbi_str,
            true,
            false,
        );
        let res = invert(&ir_hoisted, &cx);
        assert!(
            matches!(res, Ok(Some(_))),
            "1-arg void throw-ISE(hoisted RBI) must invert cleanly, got {res:?}"
        );

        // 2. Positive: 1-arg ISE-factory helper returning ISE followed by `throw dst`.
        let mut ir_factory = base_ir.clone();
        rewrite_rbi_default_to_1arg_helper(&mut ir_factory, program, make_ise, rbi_str, true, true);
        let res = invert(&ir_factory, &cx);
        assert!(
            matches!(res, Ok(Some(_))),
            "1-arg makeIse(hoisted RBI) + throw must invert cleanly, got {res:?}"
        );

        // 3. Negative: 1-arg helper throwing IllegalArgumentException must be rejected.
        let mut ir_bad_exc = base_ir.clone();
        rewrite_rbi_default_to_1arg_helper(
            &mut ir_bad_exc,
            program,
            throw_iae,
            rbi_str,
            true,
            false,
        );
        let res = invert(&ir_bad_exc, &cx);
        match res {
            Err(r) => assert_eq!(r.as_str(), "coroutine: dispatch default not RBI throw"),
            other => panic!("expected dispatch default refusal for IAE helper, got {other:?}"),
        }

        // 4. Negative: 1-arg throw-ISE called with wrong message string must be rejected.
        let mut ir_bad_msg = base_ir;
        rewrite_rbi_default_to_1arg_helper(
            &mut ir_bad_msg,
            program,
            throw_ise,
            bad_str,
            true,
            false,
        );
        let res = invert(&ir_bad_msg, &cx);
        match res {
            Err(r) => assert_eq!(r.as_str(), "coroutine: dispatch default not RBI throw"),
            other => panic!("expected dispatch default refusal for wrong message, got {other:?}"),
        }
    });
}

/// Deliverable 3: R8 0-suspension-point `SuspendLambda` where R8 dead-code-eliminated `label` and
/// the dispatch switch, retaining only `throwOnFailure(p1)` + dead `COROUTINE_SUSPENDED` load.
#[test]
fn w7_labelless_zero_point_suspend_lambda_inverts_cleanly() {
    let base_path = dexrs_testkit::fixtures_dir().join("kotlin-coroutines.dex");
    plan_util::with_program(&base_path, |program| {
        let libs = dexrs_testkit::kotlin_fixture_classpath("coroutines").unwrap_or_default();
        let opts = KotlinOptions {
            libraries: libs,
            ..KotlinOptions::default()
        };
        let unit_plan = plan_util::build_units(program);
        let mut fuel = Fuel::new(opts.budgets.plan);
        let lift = |m| plan_util::lift_method(program, m);
        let kp = plan(program, &opts, &lift, &mut fuel);
        let symbols = program.symbols();

        // Pick a real single-site SuspendLambda from `kotlin-coroutines.dex` and replace its
        // `invokeSuspend` IR with a label-less 0-point body: `s = getCOROUTINE_SUSPENDED();
        // throwOnFailure(p1); return Unit.INSTANCE` (and a negative variant without throwOnFailure).
        let (&sl_cid, _) = kp
            .facts()
            .machines()
            .iter()
            .find(|(_, mc)| mc.kind.is_suspend_lambda())
            .expect("suspend lambda in fixture");
        let sl_def = program.get_class_by_id(sl_cid).unwrap();
        let inv_m = sl_def
            .methods
            .iter()
            .find(|m| symbols.get_string(symbols.method(m.id).name) == Some("invokeSuspend"))
            .expect("invokeSuspend")
            .id;

        let orig_ir = lift(inv_m).expect("lift invokeSuspend");
        let get_susp = kp
            .runtime()
            .methods(RuntimeRole::GetCoroutineSuspended)
            .into_iter()
            .next()
            .expect("getCOROUTINE_SUSPENDED");
        let tof = kp
            .runtime()
            .methods(RuntimeRole::ThrowOnFailure)
            .into_iter()
            .next()
            .expect("throwOnFailure");

        // Build minimal 1-block IR: v0 = param 0 (this), v1 = param 1 (result),
        // v2 = getCOROUTINE_SUSPENDED(), throwOnFailure(v1), v3 = const null, return v3.
        let mut ir = orig_ir;
        ir.params = vec![ValueId(0), ValueId(1)];
        ir.values = vec![
            Value {
                def: Def::Param(0),
                hint: TypeHint::Ref,
            },
            Value {
                def: Def::Param(1),
                hint: TypeHint::Ref,
            },
            Value {
                def: Def::Inst(InstId(0)),
                hint: TypeHint::Ref,
            },
            Value {
                def: Def::Inst(InstId(2)),
                hint: TypeHint::Ref,
            },
        ];
        ir.insts = vec![
            Inst {
                op: Op::Invoke {
                    kind: InvokeKind::Static,
                    target: InvokeTarget::Method(get_susp),
                    args: Operands { start: 0, len: 0 },
                    dst: Some(ValueId(2)),
                },
                at: CodeUnit(0),
                block: BlockId(0),
            },
            Inst {
                op: Op::Invoke {
                    kind: InvokeKind::Static,
                    target: InvokeTarget::Method(tof),
                    args: Operands { start: 0, len: 1 },
                    dst: None,
                },
                at: CodeUnit(3),
                block: BlockId(0),
            },
            Inst {
                op: Op::Const {
                    dst: ValueId(3),
                    value: ConstValue::I32(0),
                },
                at: CodeUnit(6),
                block: BlockId(0),
            },
        ];
        ir.operands = vec![ValueId(1)];
        ir.blocks = vec![Block {
            start: CodeUnit(0),
            insts: vec![InstId(0), InstId(1), InstId(2)],
            term: Terminator::Return(Some(ValueId(3))),
            term_at: Some(CodeUnit(6)),
            preds: Vec::new(),
            succs: Vec::new(),
            catches: Vec::new(),
        }];
        ir.entry = BlockId(0);
        ir.switch_tables.clear();
        ir.array_data.clear();
        ir.local_bindings.clear();
        ir.locals_ended = 0;

        let unit_of = |c: ClassId| unit_plan.unit_of(c);
        let is_kt = |_u: UnitId| true;
        let cx = PlanCx::new(
            program,
            &kp,
            &is_kt,
            &unit_of,
            None,
            &lift,
            Fuel::new(opts.budgets.method),
        );

        let res = invert(&ir, &cx);
        let (new_ir, inv) = res
            .expect("invert ok")
            .expect("label-less 0-point suspend lambda must invert");
        assert!(dexrs_ir::verify_with(&new_ir, symbols).is_ok());
        assert!(inv.deleted_edges.is_empty());
        assert!(inv.deleted_blocks.is_empty());
        assert!(
            inv.deleted_insts
                .iter()
                .any(|&(_, r)| r == DeletedRole::ThrowOnFailure)
        );
        assert!(
            inv.deleted_insts
                .iter()
                .any(|&(_, r)| r == DeletedRole::Sentinel)
        );

        // Negative: without `throwOnFailure`, must still refuse with `no dispatch label read`.
        let mut ir_no_tof = ir.clone();
        ir_no_tof.blocks[0].insts.retain(|&ii| ii != InstId(1));
        let neg = invert(&ir_no_tof, &cx);
        match neg {
            Err(r) => assert_eq!(r.as_str(), "coroutine: no dispatch label read"),
            other => panic!("expected refusal without throwOnFailure, got {other:?}"),
        }

        // Negative (Spec Low #17): a sunken `InstanceGet` on `this` reading a non-param/non-capture
        // field (e.g. `this.label`) in a SUCCESSOR block (not `dispatch_entry`) must also be refused.
        let label_fid = sl_def
            .fields
            .iter()
            .find(|f| symbols.get_string(symbols.field(f.id).name) == Some("label"))
            .or_else(|| {
                sl_def
                    .fields
                    .iter()
                    .find(|f| symbols.type_desc(symbols.field(f.id).ty) == "I")
            })
            .expect("label/int field on SuspendLambda")
            .id;
        let mut ir_sunken = ir;
        let sunken_vid = ValueId(u32::try_from(ir_sunken.values.len()).unwrap());
        let sunken_iid = InstId(u32::try_from(ir_sunken.insts.len()).unwrap());
        ir_sunken.values.push(Value {
            def: Def::Inst(sunken_iid),
            hint: TypeHint::Int32,
        });
        ir_sunken.insts.push(Inst {
            op: Op::InstanceGet {
                dst: sunken_vid,
                obj: ValueId(0),
                field: label_fid,
                kind: dexrs_ir::ElemKind::Int,
            },
            at: CodeUnit(8),
            block: BlockId(1),
        });
        ir_sunken.blocks[0].term = Terminator::Goto(BlockId(1));
        ir_sunken.blocks[0].term_at = None;
        ir_sunken.blocks[0].succs = vec![Succ {
            block: BlockId(1),
            edge: EdgeKind::Fallthrough,
        }];
        ir_sunken.blocks.push(Block {
            start: CodeUnit(8),
            insts: vec![sunken_iid],
            term: Terminator::Return(Some(ValueId(3))),
            term_at: Some(CodeUnit(8)),
            preds: vec![Pred {
                block: BlockId(0),
                edge: EdgeKind::Fallthrough,
            }],
            succs: Vec::new(),
            catches: Vec::new(),
        });
        let neg_sunken = invert(&ir_sunken, &cx);
        match neg_sunken {
            Err(r) => assert_eq!(r.as_str(), "coroutine: unexpected pre-dispatch field read"),
            other => panic!("expected refusal for sunken field read in successor, got {other:?}"),
        }
    });
}

/// Deliverable 4: `ContinuationImpl.invokeSuspend` with value-class boxing tail (`if (r == S)
/// return r; return Box.box-impl(r)`) and `Nothing`-returning tail (`owner(..., this); return S`).
#[test]
fn w7_continuation_value_class_box_and_nothing_invoke_suspend() {
    let cls_obj = "Ljava/lang/Object;";
    let cls_box = "Ltest/ValBox;";
    let synth = build_synth_dex(
        &[DexClassSpec {
            desc: cls_box,
            super_desc: cls_obj,
            interfaces: vec![],
            access: 0x0011,
        }],
        &[],
        &[],
        vec![DexMethodSpec {
            class: cls_box,
            name: "box-impl",
            shorty: "LL",
            ret: cls_box,
            params: vec![cls_obj],
            access: 0x0009,
            is_virtual: false,
            registers: 1,
            ins: 1,
            outs: 0,
            code: Some(vec![0x0011]), // return-object v0 (shape-only)
        }],
        |_, _, _, _| {},
    );

    with_coroutines_and_synth(&synth, |program| {
        let libs = dexrs_testkit::kotlin_fixture_classpath("coroutines").unwrap_or_default();
        let opts = KotlinOptions {
            libraries: libs,
            ..KotlinOptions::default()
        };
        let unit_plan = plan_util::build_units(program);
        let mut fuel = Fuel::new(opts.budgets.plan);
        let base_lift = |m| plan_util::lift_method(program, m);
        let kp = plan(program, &opts, &base_lift, &mut fuel);
        let symbols = program.symbols();

        let two_steps = find_method(program, "Lfx/kotlin/coroutines/CoroutinesKt;", "twoSteps");
        let (&cont_cid, _) = kp
            .facts()
            .machines()
            .iter()
            .find(|(_, mc)| mc.kind.is_continuation() && mc.owner_function == Some(two_steps))
            .expect("twoSteps continuation class");
        let cont_def = program.get_class_by_id(cont_cid).unwrap();
        let inv_m = cont_def
            .methods
            .iter()
            .find(|m| symbols.get_string(symbols.method(m.id).name) == Some("invokeSuspend"))
            .expect("invokeSuspend")
            .id;
        let orig_cont_ir = base_lift(inv_m).expect("lift cont invokeSuspend");
        let get_susp = kp
            .runtime()
            .methods(RuntimeRole::GetCoroutineSuspended)
            .into_iter()
            .next()
            .expect("getCOROUTINE_SUSPENDED");
        let box_impl = find_method(program, cls_box, "box-impl");

        // Build value-class boxing variant of `cont.invokeSuspend`:
        // B0: ...; r = twoSteps(this); s = getCOROUTINE_SUSPENDED(); if (r == s) goto B1 else B2
        // B1: return r
        // B2: b = ValBox.box-impl(r); return b
        let mut box_ir = orig_cont_ir.clone();
        let ret_val = match box_ir.blocks[0].term {
            Terminator::Return(Some(v)) => v,
            other => panic!("unexpected cont invokeSuspend term: {other:?}"),
        };
        let susp_vid = ValueId(u32::try_from(box_ir.values.len()).unwrap());
        let susp_iid = InstId(u32::try_from(box_ir.insts.len()).unwrap());
        box_ir.values.push(Value {
            def: Def::Inst(susp_iid),
            hint: TypeHint::Ref,
        });
        box_ir.insts.push(Inst {
            op: Op::Invoke {
                kind: InvokeKind::Static,
                target: InvokeTarget::Method(get_susp),
                args: Operands { start: 0, len: 0 },
                dst: Some(susp_vid),
            },
            at: CodeUnit(0),
            block: BlockId(0),
        });
        box_ir.blocks[0].insts.push(susp_iid);
        box_ir.blocks[0].term = Terminator::If {
            cond: Cond::Eq,
            lhs: ret_val,
            rhs: Some(susp_vid),
            then_: BlockId(1),
            else_: BlockId(2),
        };
        box_ir.blocks[0].succs = vec![
            Succ {
                block: BlockId(1),
                edge: EdgeKind::IfTrue,
            },
            Succ {
                block: BlockId(2),
                edge: EdgeKind::IfFalse,
            },
        ];
        // B1: return ret_val
        box_ir.blocks.push(Block {
            start: CodeUnit(0),
            insts: Vec::new(),
            term: Terminator::Return(Some(ret_val)),
            term_at: Some(CodeUnit(0)),
            preds: vec![Pred {
                block: BlockId(0),
                edge: EdgeKind::IfTrue,
            }],
            succs: Vec::new(),
            catches: Vec::new(),
        });
        // B2: boxed = ValBox.box-impl(ret_val); return boxed
        let box_arg_start = u32::try_from(box_ir.operands.len()).unwrap();
        box_ir.operands.push(ret_val);
        let boxed_vid = ValueId(u32::try_from(box_ir.values.len()).unwrap());
        let boxed_iid = InstId(u32::try_from(box_ir.insts.len()).unwrap());
        box_ir.values.push(Value {
            def: Def::Inst(boxed_iid),
            hint: TypeHint::Ref,
        });
        box_ir.insts.push(Inst {
            op: Op::Invoke {
                kind: InvokeKind::Static,
                target: InvokeTarget::Method(box_impl),
                args: Operands {
                    start: box_arg_start,
                    len: 1,
                },
                dst: Some(boxed_vid),
            },
            at: CodeUnit(0),
            block: BlockId(2),
        });
        box_ir.blocks.push(Block {
            start: CodeUnit(0),
            insts: vec![boxed_iid],
            term: Terminator::Return(Some(boxed_vid)),
            term_at: Some(CodeUnit(0)),
            preds: vec![Pred {
                block: BlockId(0),
                edge: EdgeKind::IfFalse,
            }],
            succs: Vec::new(),
            catches: Vec::new(),
        });

        let unit_of = |c: ClassId| unit_plan.unit_of(c);
        let is_kt = |_u: UnitId| true;
        let lift_boxed = |m: MethodId| {
            if m == inv_m {
                Some(box_ir.clone())
            } else {
                base_lift(m)
            }
        };
        let cx_box = PlanCx::new(
            program,
            &kp,
            &is_kt,
            &unit_of,
            None,
            &lift_boxed,
            Fuel::new(opts.budgets.method),
        );
        let owner_ir = base_lift(two_steps).expect("lift twoSteps");
        let res_box = invert(&owner_ir, &cx_box);
        assert!(
            matches!(res_box, Ok(Some(_))),
            "value-class boxed ContinuationImpl.invokeSuspend must pass E5 and invert, got {res_box:?}"
        );

        // Also test `Nothing`-returning variant: `twoSteps(this); return getCOROUTINE_SUSPENDED()`.
        let mut nothing_ir = orig_cont_ir;
        let s_vid = ValueId(u32::try_from(nothing_ir.values.len()).unwrap());
        let s_iid = InstId(u32::try_from(nothing_ir.insts.len()).unwrap());
        nothing_ir.values.push(Value {
            def: Def::Inst(s_iid),
            hint: TypeHint::Ref,
        });
        nothing_ir.insts.push(Inst {
            op: Op::Invoke {
                kind: InvokeKind::Static,
                target: InvokeTarget::Method(get_susp),
                args: Operands { start: 0, len: 0 },
                dst: Some(s_vid),
            },
            at: CodeUnit(0),
            block: BlockId(0),
        });
        nothing_ir.blocks[0].insts.push(s_iid);
        nothing_ir.blocks[0].term = Terminator::Return(Some(s_vid));

        let lift_nothing = |m: MethodId| {
            if m == inv_m {
                Some(nothing_ir.clone())
            } else {
                base_lift(m)
            }
        };
        let cx_nothing = PlanCx::new(
            program,
            &kp,
            &is_kt,
            &unit_of,
            None,
            &lift_nothing,
            Fuel::new(opts.budgets.method),
        );
        let res_nothing = invert(&owner_ir, &cx_nothing);
        assert!(
            matches!(res_nothing, Ok(Some(_))),
            "Nothing-returning ContinuationImpl.invokeSuspend must pass E5 and invert, got {res_nothing:?}"
        );
    });
}

/// Deliverable 2: `$r8$lambda$` static nested-lambda helpers lacking `ACC_SYNTHETIC` on a
/// `SuspendLambda` class are allowed when called exclusively by a same-unit `d8_lambda` created
/// inside the suspend lambda, while ordinary non-synthetic static helpers remain strictly refused.
#[test]
fn w7_r8_lambda_helper_without_synthetic_flag() {
    let cls_obj = "Ljava/lang/Object;";
    let cls_cont = "Lkotlin/coroutines/Continuation;";
    let cls_sl_base = "Lkotlin/coroutines/jvm/internal/SuspendLambda;";
    let cls_fn0 = "Lkotlin/jvm/functions/Function0;";
    let cls_fn1 = "Lkotlin/jvm/functions/Function1;";
    let cls_rk = "Lkotlin/ResultKt;";

    let cls_outer1 = "Ltest/OuterGood;";
    let cls_sl1 = "Ltest/OuterGood$sl1;";
    let cls_d8_1 = "Ltest/OuterGood$sl1$$ExternalSyntheticLambda0;";

    let cls_outer2 = "Ltest/OuterBad;";
    let cls_sl2 = "Ltest/OuterBad$sl2;";
    let cls_d8_2 = "Ltest/OuterBad$sl2$$ExternalSyntheticLambda0;";

    let synth = build_synth_dex(
        &[
            DexClassSpec {
                desc: cls_outer1,
                super_desc: cls_obj,
                interfaces: vec![],
                access: 0x0011,
            },
            DexClassSpec {
                desc: cls_sl1,
                super_desc: cls_sl_base,
                interfaces: vec![cls_fn1],
                access: 0x0011,
            },
            DexClassSpec {
                desc: cls_d8_1,
                super_desc: cls_obj,
                interfaces: vec![cls_fn0],
                access: 0x1011, // PUBLIC FINAL SYNTHETIC
            },
            DexClassSpec {
                desc: cls_outer2,
                super_desc: cls_obj,
                interfaces: vec![],
                access: 0x0011,
            },
            DexClassSpec {
                desc: cls_sl2,
                super_desc: cls_sl_base,
                interfaces: vec![cls_fn1],
                access: 0x0011,
            },
            DexClassSpec {
                desc: cls_d8_2,
                super_desc: cls_obj,
                interfaces: vec![cls_fn0],
                access: 0x1011, // PUBLIC FINAL SYNTHETIC
            },
        ],
        &[
            DexMethodRef {
                class: cls_obj,
                name: "<init>",
                shorty: "V",
                ret: "V",
                params: vec![],
            },
            DexMethodRef {
                class: cls_sl_base,
                name: "<init>",
                shorty: "VIL",
                ret: "V",
                params: vec!["I", cls_cont],
            },
            DexMethodRef {
                class: cls_rk,
                name: "throwOnFailure",
                shorty: "VL",
                ret: "V",
                params: vec![cls_obj],
            },
        ],
        &[],
        vec![
            // OuterGood.make() -> new OuterGood$sl1(null)
            DexMethodSpec {
                class: cls_outer1,
                name: "make",
                shorty: "L",
                ret: cls_obj,
                params: vec![],
                access: 0x0009,
                is_virtual: false,
                registers: 2,
                ins: 0,
                outs: 2,
                code: Some(vec![]),
            },
            // OuterGood$sl1.<init>(Cont) -> super(1, p1)
            DexMethodSpec {
                class: cls_sl1,
                name: "<init>",
                shorty: "VL",
                ret: "V",
                params: vec![cls_cont],
                access: 0x10001, // PUBLIC CONSTRUCTOR
                is_virtual: false,
                registers: 3,
                ins: 2,
                outs: 3,
                code: Some(vec![]),
            },
            // OuterGood$sl1.$r8$lambda$test()V [PUBLIC STATIC — NO SYNTHETIC FLAG!]
            DexMethodSpec {
                class: cls_sl1,
                name: "$r8$lambda$test",
                shorty: "V",
                ret: "V",
                params: vec![],
                access: 0x0009, // PUBLIC STATIC (no ACC_SYNTHETIC)
                is_virtual: false,
                registers: 0,
                ins: 0,
                outs: 0,
                code: Some(vec![0x000e]), // return-void
            },
            // OuterGood$sl1.invokeSuspend(Object)Object
            DexMethodSpec {
                class: cls_sl1,
                name: "invokeSuspend",
                shorty: "LL",
                ret: cls_obj,
                params: vec![cls_obj],
                access: 0x0011,
                is_virtual: true,
                registers: 3,
                ins: 2,
                outs: 1,
                code: Some(vec![]),
            },
            // d8_1.<init>()V
            DexMethodSpec {
                class: cls_d8_1,
                name: "<init>",
                shorty: "V",
                ret: "V",
                params: vec![],
                access: 0x10001,
                is_virtual: false,
                registers: 1,
                ins: 1,
                outs: 1,
                code: Some(vec![]),
            },
            // d8_1.invoke()Object -> calls sl1.$r8$lambda$test(); return null
            DexMethodSpec {
                class: cls_d8_1,
                name: "invoke",
                shorty: "L",
                ret: cls_obj,
                params: vec![],
                access: 0x0011,
                is_virtual: true,
                registers: 2,
                ins: 1,
                outs: 0,
                code: Some(vec![]),
            },
            // OuterBad.make() -> new OuterBad$sl2(null)
            DexMethodSpec {
                class: cls_outer2,
                name: "make",
                shorty: "L",
                ret: cls_obj,
                params: vec![],
                access: 0x0009,
                is_virtual: false,
                registers: 2,
                ins: 0,
                outs: 2,
                code: Some(vec![]),
            },
            DexMethodSpec {
                class: cls_sl2,
                name: "<init>",
                shorty: "VL",
                ret: "V",
                params: vec![cls_cont],
                access: 0x10001,
                is_virtual: false,
                registers: 3,
                ins: 2,
                outs: 3,
                code: Some(vec![]),
            },
            // OuterBad$sl2.plainHelper()V [PUBLIC STATIC — NOT $r8$lambda$, NO SYNTHETIC!]
            DexMethodSpec {
                class: cls_sl2,
                name: "plainHelper",
                shorty: "V",
                ret: "V",
                params: vec![],
                access: 0x0009,
                is_virtual: false,
                registers: 0,
                ins: 0,
                outs: 0,
                code: Some(vec![0x000e]),
            },
            DexMethodSpec {
                class: cls_sl2,
                name: "invokeSuspend",
                shorty: "LL",
                ret: cls_obj,
                params: vec![cls_obj],
                access: 0x0011,
                is_virtual: true,
                registers: 3,
                ins: 2,
                outs: 1,
                code: Some(vec![]),
            },
            DexMethodSpec {
                class: cls_d8_2,
                name: "<init>",
                shorty: "V",
                ret: "V",
                params: vec![],
                access: 0x10001,
                is_virtual: false,
                registers: 1,
                ins: 1,
                outs: 1,
                code: Some(vec![]),
            },
            DexMethodSpec {
                class: cls_d8_2,
                name: "invoke",
                shorty: "L",
                ret: cls_obj,
                params: vec![],
                access: 0x0011,
                is_virtual: true,
                registers: 2,
                ins: 1,
                outs: 0,
                code: Some(vec![]),
            },
        ],
        |m_idx, ty_idx, _, defs| {
            let obj_init = m_idx[&(cls_obj, "<init>", "V")];
            let sl_base_init = m_idx[&(cls_sl_base, "<init>", "VIL")];
            let tof = m_idx[&(cls_rk, "throwOnFailure", "VL")];
            let sl1_ty = ty_idx[cls_sl1];
            let sl1_init = m_idx[&(cls_sl1, "<init>", "VL")];
            let sl1_helper = m_idx[&(cls_sl1, "$r8$lambda$test", "V")];
            let d8_1_ty = ty_idx[cls_d8_1];
            let d8_1_init = m_idx[&(cls_d8_1, "<init>", "V")];

            let sl2_ty = ty_idx[cls_sl2];
            let sl2_init = m_idx[&(cls_sl2, "<init>", "VL")];
            let sl2_helper = m_idx[&(cls_sl2, "plainHelper", "V")];
            let d8_2_ty = ty_idx[cls_d8_2];
            let d8_2_init = m_idx[&(cls_d8_2, "<init>", "V")];

            for d in defs.iter_mut() {
                match (d.class, d.name) {
                    (c, "make") if c == cls_outer1 => {
                        // v0 = new sl1; v1 = 0; invoke-direct {v0, v1}, sl1.<init>; return-object v0
                        d.code = Some(vec![
                            0x0022, sl1_ty, 0x0112, 0x2070, sl1_init, 0x0010, 0x0011,
                        ]);
                    }
                    (c, "<init>") if c == cls_sl1 => {
                        // regs=3, ins=2 (v1=this, v2=cont): v0 = 1; invoke-direct {v1, v0, v2}, base.<init>; return-void
                        d.code = Some(vec![0x1012, 0x3070, sl_base_init, 0x0201, 0x000e]);
                    }
                    (c, "invokeSuspend") if c == cls_sl1 => {
                        // regs=3, ins=2 (v1=this, v2=p1):
                        // invoke-static {v2}, throwOnFailure; v0 = new d8_1; invoke-direct {v0}, d8_1.<init>; return-object v0
                        d.code = Some(vec![
                            0x1071, tof, 0x0002, 0x0022, d8_1_ty, 0x1070, d8_1_init, 0x0000, 0x0011,
                        ]);
                    }
                    (c, "<init>") if c == cls_d8_1 => {
                        d.code = Some(vec![0x1070, obj_init, 0x0000, 0x000e]);
                    }
                    (c, "invoke") if c == cls_d8_1 => {
                        // invoke-static {}, sl1.$r8$lambda$test; v0 = 0; return-object v0
                        d.code = Some(vec![0x0071, sl1_helper, 0x0000, 0x0012, 0x0011]);
                    }
                    (c, "make") if c == cls_outer2 => {
                        d.code = Some(vec![
                            0x0022, sl2_ty, 0x0112, 0x2070, sl2_init, 0x0010, 0x0011,
                        ]);
                    }
                    (c, "<init>") if c == cls_sl2 => {
                        d.code = Some(vec![0x1012, 0x3070, sl_base_init, 0x0201, 0x000e]);
                    }
                    (c, "invokeSuspend") if c == cls_sl2 => {
                        d.code = Some(vec![
                            0x1071, tof, 0x0002, 0x0022, d8_2_ty, 0x1070, d8_2_init, 0x0000, 0x0011,
                        ]);
                    }
                    (c, "<init>") if c == cls_d8_2 => {
                        d.code = Some(vec![0x1070, obj_init, 0x0000, 0x000e]);
                    }
                    (c, "invoke") if c == cls_d8_2 => {
                        d.code = Some(vec![0x0071, sl2_helper, 0x0000, 0x0012, 0x0011]);
                    }
                    _ => {}
                }
            }
        },
    );

    with_coroutines_and_synth(&synth, |program| {
        let libs = dexrs_testkit::kotlin_fixture_classpath("coroutines").unwrap_or_default();
        let opts = KotlinOptions {
            libraries: libs,
            ..KotlinOptions::default()
        };
        let unit_plan = plan_util::build_units(program);
        let mut fuel = Fuel::new(opts.budgets.plan);
        let lift = |m| plan_util::lift_method(program, m);
        let kp = plan(program, &opts, &lift, &mut fuel);
        let unit_of = |c: ClassId| unit_plan.unit_of(c);
        let is_kt = |_u: UnitId| true;
        let cx = PlanCx::new(
            program,
            &kp,
            &is_kt,
            &unit_of,
            None,
            &lift,
            Fuel::new(opts.budgets.method),
        );

        let inv1 = find_method(program, cls_sl1, "invokeSuspend");
        let ir1 = lift(inv1).expect("lift sl1.invokeSuspend");
        let r1 = invert(&ir1, &cx);
        assert!(
            matches!(r1, Ok(Some(_))),
            "$r8$lambda$ helper without ACC_SYNTHETIC must be accepted, got {r1:?}"
        );

        let inv2 = find_method(program, cls_sl2, "invokeSuspend");
        let ir2 = lift(inv2).expect("lift sl2.invokeSuspend");
        let r2 = invert(&ir2, &cx);
        match r2 {
            Err(r) => assert_eq!(
                r.as_str(),
                "coroutine: suspend lambda member used outside it"
            ),
            other => {
                panic!("expected refusal for non-$r8$lambda$ non-synthetic helper, got {other:?}")
            }
        }
    });
}

/// Deliverable 5: R8 hoisted non-prologue instructions in `ir.entry` before `instanceof C`
/// (e.g. `iget` of a parameter's field used in the surviving body) stay alive in both `kir_of`
/// and V2's pruned original IR instead of failing with `coroutine: IR rebuild failed`.
#[test]
fn w7_named_prologue_hoisted_entry_inst_preserves_ssa() {
    let base_path = dexrs_testkit::fixtures_dir().join("kotlin-coroutines.dex");
    plan_util::with_program(&base_path, |program| {
        let libs = dexrs_testkit::kotlin_fixture_classpath("coroutines").unwrap_or_default();
        let opts = KotlinOptions {
            libraries: libs,
            ..KotlinOptions::default()
        };
        let unit_plan = plan_util::build_units(program);
        let mut fuel = Fuel::new(opts.budgets.plan);
        let lift = |m| plan_util::lift_method(program, m);
        let kp = plan(program, &opts, &lift, &mut fuel);
        let symbols = program.symbols();

        let two_steps = find_method(program, "Lfx/kotlin/coroutines/CoroutinesKt;", "twoSteps");
        let mut ir = lift(two_steps).expect("lift twoSteps");

        // Hoist a non-Const `NewInstance(Object)` into `ir.entry` BEFORE `instanceof`, and return
        // it from the surviving return block so it is live across the prologue!
        let obj_ty = program.object_type();
        let hoisted_vid = ValueId(u32::try_from(ir.values.len()).unwrap());
        let hoisted_iid = InstId(u32::try_from(ir.insts.len()).unwrap());
        ir.values.push(Value {
            def: Def::Inst(hoisted_iid),
            hint: TypeHint::Ref,
        });
        ir.insts.push(Inst {
            op: Op::NewInstance {
                dst: hoisted_vid,
                ty: obj_ty,
            },
            at: CodeUnit(0),
            block: ir.entry,
        });
        ir.blocks[ir.entry.index()].insts.insert(0, hoisted_iid);

        // Replace the normal (non-sentinel) `Return(Some(_))` with `Return(Some(hoisted_vid))` so
        // `hoisted_vid` is genuinely used in surviving code after the prologue.
        let get_susp = kp
            .runtime()
            .methods(RuntimeRole::GetCoroutineSuspended)
            .into_iter()
            .next();
        let mut patched_ret = false;
        for bi in (0..ir.blocks.len()).rev() {
            if let Terminator::Return(Some(rv)) = ir.blocks[bi].term {
                let is_sentinel = matches!(
                    ir.value(rv)
                        .and_then(|v| v.def.inst())
                        .and_then(|ii| ir.inst(ii))
                        .map(|i| i.op),
                    Some(Op::Invoke {
                        target: InvokeTarget::Method(m),
                        ..
                    }) if Some(m) == get_susp
                );
                if !is_sentinel {
                    ir.blocks[bi].term = Terminator::Return(Some(hoisted_vid));
                    patched_ret = true;
                    break;
                }
            }
        }
        assert!(
            patched_ret,
            "failed to find normal return block in twoSteps"
        );

        let unit_of = |c: ClassId| unit_plan.unit_of(c);
        let is_kt = |_u: UnitId| true;
        let cx = PlanCx::new(
            program,
            &kp,
            &is_kt,
            &unit_of,
            None,
            &lift,
            Fuel::new(opts.budgets.method),
        );
        let (new_ir, inv) = invert(&ir, &cx)
            .expect("hoisted entry instruction must invert cleanly")
            .expect("twoSteps must invert");
        assert!(
            dexrs_ir::verify_with(&new_ir, symbols).is_ok(),
            "inverted IR with hoisted entry inst must verify"
        );
        assert!(
            !inv.deleted_insts.iter().any(|&(ii, _)| ii == hoisted_iid),
            "hoisted entry instruction must NOT be marked DeletedRole::Prologue"
        );
        // Spec Med #10: hoisted entry instruction MUST live in a dedicated catch-free
        // `synthetic_entry` block (`new_ir.entry`) strictly preceding `new_kir_entry`, regardless
        // of `InstId` ordering (here `hoisted_iid` had the largest `InstId`!).
        let remapped_hoisted = inv
            .remap
            .inst(hoisted_iid)
            .expect("hoisted entry inst must survive remap");
        let new_entry_blk = new_ir.block(new_ir.entry).expect("new entry block");
        assert!(
            new_entry_blk.catches.is_empty(),
            "synthetic entry holding hoisted inst must be catch-free"
        );
        assert!(
            new_entry_blk.insts.contains(&remapped_hoisted),
            "hoisted entry inst must live in synthetic_entry (new_ir.entry)"
        );
        assert!(
            matches!(new_entry_blk.term, Terminator::Goto(target) if target != new_ir.entry),
            "synthetic_entry must unconditionally jump to new_kir_entry, got {:?}",
            new_entry_blk.term
        );

        // Also test transitive `touches_prologue`: a chain `p1 = unop(inst_of_dst);
        // p2 = unop(p1)` in `ir.entry` must BOTH be treated as prologue and deleted so `p2` is
        // never hoisted referencing deleted `p1`.
        let mut ir_trans = ir.clone();
        let inst_of_dst = ir_trans.blocks[ir_trans.entry.index()]
            .insts
            .iter()
            .find_map(|&ii| match ir_trans.inst(ii)?.op {
                Op::InstanceOf { dst, .. } => Some(dst),
                _ => None,
            })
            .expect("instanceof in entry");
        let p1_vid = ValueId(u32::try_from(ir_trans.values.len()).unwrap());
        let p1_iid = InstId(u32::try_from(ir_trans.insts.len()).unwrap());
        ir_trans.values.push(Value {
            def: Def::Inst(p1_iid),
            hint: TypeHint::Int32,
        });
        ir_trans.insts.push(Inst {
            op: Op::Unary {
                dst: p1_vid,
                op: dexrs_ir::UnOp::NegInt,
                src: inst_of_dst,
            },
            at: CodeUnit(0),
            block: ir_trans.entry,
        });
        let p2_vid = ValueId(u32::try_from(ir_trans.values.len()).unwrap());
        let p2_iid = InstId(u32::try_from(ir_trans.insts.len()).unwrap());
        ir_trans.values.push(Value {
            def: Def::Inst(p2_iid),
            hint: TypeHint::Int32,
        });
        ir_trans.insts.push(Inst {
            op: Op::Unary {
                dst: p2_vid,
                op: dexrs_ir::UnOp::NotInt,
                src: p1_vid,
            },
            at: CodeUnit(0),
            block: ir_trans.entry,
        });
        ir_trans.blocks[ir_trans.entry.index()].insts.push(p1_iid);
        ir_trans.blocks[ir_trans.entry.index()].insts.push(p2_iid);

        let (new_ir_trans, inv_trans) = invert(&ir_trans, &cx)
            .expect("transitive prologue chain must invert cleanly")
            .expect("twoSteps with transitive prologue chain must invert");
        assert!(
            dexrs_ir::verify_with(&new_ir_trans, symbols).is_ok(),
            "inverted IR with transitive prologue chain must verify"
        );
        assert!(
            inv_trans
                .deleted_insts
                .iter()
                .any(|&(ii, role)| ii == p1_iid && role == DeletedRole::Prologue),
            "p1 depending on inst_of_dst must be DeletedRole::Prologue"
        );
        assert!(
            inv_trans
                .deleted_insts
                .iter()
                .any(|&(ii, role)| ii == p2_iid && role == DeletedRole::Prologue),
            "p2 transitively depending on p1 must also be DeletedRole::Prologue"
        );
    });
}

/// Deliverable 6: R8-narrowed `suspend fun` JVM return types (`Ljava/lang/Enum;`,
/// `Ljava/io/Serializable;`) are recognized in `ContinuationImpl.invokeSuspend` and
/// `has_suspend_jvm_signature`.
#[test]
fn w7_narrowed_enum_serializable_suspend_return_type() {
    let cls_obj = "Ljava/lang/Object;";
    let cls_enum = "Ljava/lang/Enum;";
    let cls_ser = "Ljava/io/Serializable;";
    let cls_cont = "Lkotlin/coroutines/Continuation;";
    let cls_coro = "Lfx/kotlin/coroutines/CoroutinesKt;";
    let cls_host = "Ltest/NarrowedHost;";

    let synth = build_synth_dex(
        &[DexClassSpec {
            desc: cls_host,
            super_desc: cls_obj,
            interfaces: vec![],
            access: 0x0011,
        }],
        &[DexMethodRef {
            class: cls_coro,
            name: "await",
            shorty: "LL",
            ret: cls_obj,
            params: vec![cls_cont],
        }],
        &[],
        vec![
            DexMethodSpec {
                class: cls_host,
                name: "retEnum",
                shorty: "LL",
                ret: cls_enum,
                params: vec![cls_cont],
                access: 0x0009,
                is_virtual: false,
                registers: 1,
                ins: 1,
                outs: 1,
                code: Some(vec![]),
            },
            DexMethodSpec {
                class: cls_host,
                name: "retSer",
                shorty: "LL",
                ret: cls_ser,
                params: vec![cls_cont],
                access: 0x0009,
                is_virtual: false,
                registers: 1,
                ins: 1,
                outs: 1,
                code: Some(vec![]),
            },
        ],
        |m_idx, ty_idx, _, defs| {
            let await_m = m_idx[&(cls_coro, "await", "LL")];
            let enum_ty = ty_idx[cls_enum];
            let ser_ty = ty_idx[cls_ser];
            for d in defs.iter_mut() {
                let cast_ty = if d.name == "retEnum" { enum_ty } else { ser_ty };
                // invoke-static {v0}, await; move-result-object v0; check-cast v0, cast_ty; return-object v0
                d.code = Some(vec![
                    0x1071, await_m, 0x0000, 0x000c, 0x001f, cast_ty, 0x0011,
                ]);
            }
        },
    );

    with_coroutines_and_synth(&synth, |program| {
        let libs = dexrs_testkit::kotlin_fixture_classpath("coroutines").unwrap_or_default();
        let opts = KotlinOptions {
            libraries: libs,
            ..KotlinOptions::default()
        };
        let unit_plan = plan_util::build_units(program);
        let mut fuel = Fuel::new(opts.budgets.plan);
        let lift = |m| plan_util::lift_method(program, m);
        let kp = plan(program, &opts, &lift, &mut fuel);
        let unit_of = |c: ClassId| unit_plan.unit_of(c);
        let is_kt = |_u: UnitId| true;
        let cx = PlanCx::new(
            program,
            &kp,
            &is_kt,
            &unit_of,
            None,
            &lift,
            Fuel::new(opts.budgets.method),
        );

        // Substitute `twoSteps`'s first suspend call with `NarrowedHost.retEnum` / `retSer`:
        // both must be recognized as valid `suspend` callees under E6!
        let two_steps = find_method(program, cls_coro, "twoSteps");
        let base_ir = lift(two_steps).expect("lift twoSteps");
        for name in ["retEnum", "retSer"] {
            let target = find_method(program, cls_host, name);
            let mut ir = base_ir.clone();
            let mut patched = false;
            for inst in &mut ir.insts {
                if let Op::Invoke {
                    kind,
                    target: InvokeTarget::Method(cm),
                    ..
                } = &mut inst.op
                {
                    if program
                        .symbols()
                        .get_string(program.symbols().method(*cm).name)
                        == Some("await")
                    {
                        *kind = InvokeKind::Static;
                        *cm = target;
                        patched = true;
                        break;
                    }
                }
            }
            assert!(patched);
            let res = invert(&ir, &cx);
            assert!(
                matches!(res, Ok(Some(_))),
                "R8-narrowed suspend callee {name} must pass E6 and invert, got {res:?}"
            );
        }
    });
}

// ---------------------------------------------------------------------------
// Real-APK ignored diagnostics (with Rule 2 synthetic-class unit grouping)
// ---------------------------------------------------------------------------

/// Builds units with Rule 1 (`EnclosingClass`/`EnclosingMethod` + `$` fallback) AND Rule 2
/// (single-referrer synthetic class joining), matching `dexrs-decompile::plan::units::compute`.
fn build_units_with_rule2(program: &Program<'_>) -> Plan {
    let n = program.class_count();
    let symbols = program.symbols();
    let decl_refs = DeclRefs::default();
    let mut parent: Vec<Option<ClassId>> = vec![None; n];
    for (c_idx, slot) in parent.iter_mut().enumerate().take(n) {
        let cid = ClassId(u32::try_from(c_idx).unwrap());
        let def = program.class_by_id(cid);
        let p = program
            .class_decl(def.ty)
            .and_then(|d| match d.enclosing {
                Enclosing::None => None,
                Enclosing::Class(t) => program.class_id(t),
                Enclosing::Method(m) => program
                    .symbols()
                    .get_method(m)
                    .and_then(|ms| program.class_id(ms.class)),
            })
            .filter(|&p| p != cid)
            .or_else(|| {
                let desc = symbols.type_desc(def.ty);
                let stem = desc.strip_suffix(';')?;
                let mut cur = stem;
                let mut best = None;
                while let Some(idx) = cur.rfind('$') {
                    cur = &cur[..idx];
                    let cand = format!("{cur};");
                    if let Some(c) = symbols.lookup_type(&cand).and_then(|t| program.class_id(t)) {
                        best = Some(c);
                    }
                }
                best.filter(|&p| p != cid)
            });
        *slot = p;
    }
    let mut top1: Vec<ClassId> = (0..n).map(|i| ClassId(u32::try_from(i).unwrap())).collect();
    for (i, slot) in top1.iter_mut().enumerate().take(n) {
        let mut cur = ClassId(u32::try_from(i).unwrap());
        let mut seen = BTreeSet::new();
        while let Some(p) = parent[cur.index()] {
            if !seen.insert(cur) {
                break;
            }
            cur = p;
        }
        *slot = cur;
    }
    let candidates: Vec<ClassId> = (0..n)
        .map(|i| ClassId(u32::try_from(i).unwrap()))
        .filter(|&c| {
            parent[c.index()].is_none() && top1[c.index()] == c && {
                let def = program.class_by_id(c);
                let synth = def.access.is_synthetic()
                    || program
                        .class_decl(def.ty)
                        .is_some_and(|d| d.class_access.is_synthetic());
                synth
                    && program
                        .class_decl(def.ty)
                        .is_none_or(|d| matches!(d.enclosing, Enclosing::None))
            }
        })
        .collect();
    let referrers: Vec<Vec<ClassId>> = candidates
        .iter()
        .map(|&c| {
            let ty = program.class_by_id(c).ty;
            referring_classes(program, &decl_refs, RefKey::Class(ty))
        })
        .collect();
    let mut link: Vec<Option<ClassId>> = vec![None; n];
    let find = |link: &mut [Option<ClassId>], mut t: ClassId| -> ClassId {
        let mut root = t;
        for _ in 0..link.len() {
            match link[root.index()] {
                Some(next) => root = next,
                None => break,
            }
        }
        while t != root {
            let Some(next) = link[t.index()] else { break };
            link[t.index()] = Some(root);
            t = next;
        }
        root
    };
    let mut affected: Vec<Vec<usize>> = vec![Vec::new(); n];
    for (k, refs) in referrers.iter().enumerate() {
        let mut units: BTreeSet<ClassId> = BTreeSet::new();
        for &r in refs {
            units.insert(top1[r.index()]);
        }
        for u in units {
            affected[u.index()].push(k);
        }
    }
    let mut joined = vec![false; candidates.len()];
    let mut worklist: BTreeSet<usize> = (0..candidates.len()).collect();
    while let Some(k) = worklist.pop_first() {
        if joined[k] {
            continue;
        }
        let c = candidates[k];
        let own = find(&mut link, top1[c.index()]);
        let mut target: Option<ClassId> = None;
        let mut several = false;
        for &r in &referrers[k] {
            let u = find(&mut link, top1[r.index()]);
            if u == own {
                continue;
            }
            match target {
                None => target = Some(u),
                Some(t) if t == u => {}
                Some(_) => {
                    several = true;
                    break;
                }
            }
        }
        let (Some(t), false) = (target, several) else {
            continue;
        };
        joined[k] = true;
        link[own.index()] = Some(t);
        let mut moved = std::mem::take(&mut affected[own.index()]);
        worklist.extend(moved.iter().copied().filter(|&j| !joined[j]));
        if moved.len() > affected[t.index()].len() {
            std::mem::swap(&mut moved, &mut affected[t.index()]);
        }
        affected[t.index()].extend(moved);
    }
    let mut by_top: BTreeMap<ClassId, Vec<ClassId>> = BTreeMap::new();
    for (i, &t) in top1.iter().enumerate().take(n) {
        let cid = ClassId(u32::try_from(i).unwrap());
        let root = find(&mut link, t);
        by_top.entry(root).or_default().push(cid);
    }
    let units: Vec<UnitParts> = by_top
        .into_iter()
        .map(|(top, classes)| UnitParts { top, classes })
        .collect();
    Plan::new(
        program,
        PlanParts {
            units,
            ..PlanParts::default()
        },
    )
    .expect("Plan::new")
}

fn dump_apk_coro_census(name: &str, apk_path: &str, stripped: StrippedKotlinMode) {
    let path = Path::new(apk_path);
    if !path.is_file() {
        eprintln!("skipping {name}: {apk_path} not found");
        return;
    }
    let opts = KotlinOptions {
        stripped,
        ..KotlinOptions::default()
    };
    plan_util::with_program(path, |program| {
        let unit_plan = build_units_with_rule2(program);
        let mut fuel = Fuel::new(opts.budgets.plan);
        let lift = |m| plan_util::lift_method(program, m);
        let kp = plan(program, &opts, &lift, &mut fuel);
        let ku = languages(&kp, program, unit_plan.units(), None, &lift, &mut fuel);
        let symbols = program.symbols();

        let counts = ku.counts();
        let mut k4_reasons: BTreeMap<String, u64> = BTreeMap::new();
        let mut samples: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for i in 0..unit_plan.units().len() {
            if let Some(lang) = ku.language(UnitId(i as u32)) {
                if !lang.kotlin {
                    let top_desc = program
                        .get_class_by_id(unit_plan.units()[i].top())
                        .map_or("?", |d| symbols.type_desc(d.ty));
                    for r in &lang.reasons {
                        if r.owner() == KotlinStage::K4 {
                            *k4_reasons.entry(r.as_str().to_owned()).or_insert(0) += 1;
                            let v = samples.entry(r.as_str().to_owned()).or_default();
                            if v.len() < 8 {
                                v.push(top_desc.to_owned());
                            }
                        }
                    }
                }
            }
        }

        let mut cand_machines = 0usize;
        let mut cand_in_kt = 0usize;
        let mut cand_in_java_k4 = 0usize;
        let total_machines = kp.facts().machines().len();
        for &cid in kp.facts().machines().keys() {
            if let Some(uid) = unit_plan.unit_of(cid) {
                if ku.is_candidate(uid) {
                    cand_machines += 1;
                    if ku.is_kotlin_unit(uid) {
                        cand_in_kt += 1;
                    } else if ku.owners(uid).contains(KotlinStage::K4) {
                        cand_in_java_k4 += 1;
                    }
                }
            }
        }
        let rt = kp.runtime();
        println!("=== {name} (stripped={stripped:?}) ===");
        println!(
            "  runtime: singletons={:?}, get_susp={:?}, susp_field={:?}, throw_fail={:?}, cont={:?}, bases={}",
            rt.get(RuntimeRole::CoroutineSingletons),
            rt.get(RuntimeRole::GetCoroutineSuspended),
            rt.coroutine_suspended_field()
                .map(|f| symbols.field_descriptor(f)),
            rt.get(RuntimeRole::ThrowOnFailure),
            rt.get(RuntimeRole::Continuation),
            rt.machine_bases().len(),
        );
        println!(
            "  units: {}/{} kt ({} java), total_machines={total_machines}, cand_machines={cand_machines}, in_kt={cand_in_kt}, in_java_k4={cand_in_java_k4}",
            counts.kotlin, counts.units, counts.java
        );
        let mut sorted_reasons: Vec<(&String, &u64)> = k4_reasons.iter().collect();
        sorted_reasons.sort_by(|a, b| b.1.cmp(a.1));
        for (reason, cnt) in sorted_reasons.iter().take(20) {
            println!("  K4 [{cnt:>5}] {reason}  samples={:?}", samples[*reason]);
        }

        let all_kt = |_: UnitId| true;
        let unit_of = |c: ClassId| unit_plan.unit_of(c);
        let mut iso_ok = 0usize;
        let mut iso_reasons: BTreeMap<String, usize> = BTreeMap::new();
        let mut iso_samples: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for (&cid, mc) in kp.facts().machines() {
            if !unit_plan.unit_of(cid).is_some_and(|u| ku.is_candidate(u)) {
                continue;
            }
            let cx = PlanCx::new(
                program,
                &kp,
                &all_kt,
                &unit_of,
                None,
                &lift,
                Fuel::new(opts.budgets.method),
            );
            let cls_desc = program
                .get_class_by_id(cid)
                .map_or("?", |d| symbols.type_desc(d.ty));
            let target_m: Option<MethodId> = if mc.kind.is_suspend_lambda() {
                let def = program.get_class_by_id(cid).unwrap();
                let obj = program.object_type();
                let cands: Vec<MethodId> = def
                    .methods
                    .iter()
                    .filter(|m| {
                        !m.access.is_static()
                            && !m.access.is_abstract()
                            && !m.access.is_bridge()
                            && m.code.is_some()
                            && symbols
                                .get_method(m.id)
                                .and_then(|s| symbols.get_proto(s.proto))
                                .is_some_and(|p| p.params.as_ref() == [obj] && p.ret == obj)
                    })
                    .map(|m| m.id)
                    .collect();
                cands
                    .iter()
                    .copied()
                    .find(|&m| symbols.get_string(symbols.method(m).name) == Some("invokeSuspend"))
                    .or_else(|| cands.last().copied())
            } else {
                mc.owner_function
            };
            let Some(m) = target_m else {
                *iso_reasons
                    .entry(format!("no target ({:?})", mc.kind))
                    .or_default() += 1;
                let v = iso_samples
                    .entry(format!("no target ({:?})", mc.kind))
                    .or_default();
                if v.len() < 8 {
                    v.push(cls_desc.to_owned());
                }
                continue;
            };
            let Some(ir) = lift(m) else {
                *iso_reasons.entry("no lift".to_owned()).or_default() += 1;
                continue;
            };
            match invert(&ir, &cx) {
                Ok(Some(_)) => iso_ok += 1,
                Ok(None) => {
                    *iso_reasons.entry("Ok(None)".to_owned()).or_default() += 1;
                    let v = iso_samples.entry("Ok(None)".to_owned()).or_default();
                    if v.len() < 8 {
                        v.push(cls_desc.to_owned());
                    }
                }
                Err(r) => {
                    *iso_reasons.entry(r.as_str().to_owned()).or_default() += 1;
                    let v = iso_samples.entry(r.as_str().to_owned()).or_default();
                    if v.len() < 8 {
                        v.push(cls_desc.to_owned());
                    }
                }
            }
        }
        println!("  isolated: ok={iso_ok}/{cand_machines}");
        let mut sorted_iso: Vec<(&String, &usize)> = iso_reasons.iter().collect();
        sorted_iso.sort_by(|a, b| b.1.cmp(a.1));
        for (reason, cnt) in sorted_iso.iter().take(20) {
            println!(
                "  ISO [{cnt:>5}] {reason}  samples={:?}",
                iso_samples[*reason]
            );
        }
    });
}

/// Spec Low #16: `build_suspend_fun_decl_jvm_fallback` must emit `Any?` (never
/// `CoroutineSingletons?`) when a metadata-less/fallback `suspend fun` has JVM return type
/// `CoroutineSingletons`.
#[test]
fn w7_suspend_jvm_fallback_maps_coroutine_singletons_ret_to_any_nullable() {
    use dexrs_ast::{
        ClassAst, ConcatMode, Expr, GroupId, JParam, JType, JvmDefaultMode, KotlinUnit, LocalDecl,
        LocalId, MemberAst, MethodAst, MethodKind, Stmt, UnitAst,
    };
    use dexrs_idioms::UnitFacts;
    use dexrs_types::UnitSignatures;
    use std::sync::Arc;

    let cls_obj = "Ljava/lang/Object;";
    let cls_cs = "Lkotlin/coroutines/intrinsics/CoroutineSingletons;";
    let cls_cont = "Lkotlin/coroutines/Continuation;";
    let cls_coro = "Lfx/kotlin/coroutines/CoroutinesKt;";
    let cls_host = "Ltest/CsRetHost;";

    let dex = build_synth_dex(
        &[DexClassSpec {
            desc: cls_host,
            super_desc: cls_obj,
            interfaces: vec![],
            access: 0x0011,
        }],
        &[DexMethodRef {
            class: cls_coro,
            name: "await",
            shorty: "LL",
            ret: cls_obj,
            params: vec![cls_cont],
        }],
        &[],
        vec![DexMethodSpec {
            class: cls_host,
            name: "neverReturns",
            shorty: "LL",
            ret: cls_cs,
            params: vec![cls_cont],
            access: 0x0009, // public static
            is_virtual: false,
            registers: 1,
            ins: 1,
            outs: 1,
            code: Some(vec![]),
        }],
        |m_idx, ty_idx, _, defs| {
            let await_m = m_idx[&(cls_coro, "await", "LL")];
            let cs_t = ty_idx[cls_cs];
            // invoke-static {v0}, await; move-result-object v0; check-cast v0, cs_t; return-object v0
            defs[0].code = Some(vec![0x1071, await_m, 0x0000, 0x000c, 0x001f, cs_t, 0x0011]);
        },
    );

    with_coroutines_and_synth(&dex, |program| {
        let libs = dexrs_testkit::kotlin_fixture_classpath("coroutines").unwrap_or_default();
        let base_plan = plan_util::build_units(program);
        let lift = |m| plan_util::lift_method(program, m);
        let opts = KotlinOptions {
            libraries: libs,
            stripped: StrippedKotlinMode::Auto,
            ..KotlinOptions::default()
        };
        let mut fuel = Fuel::new(opts.budgets.plan);
        let kp = plan(program, &opts, &lift, &mut fuel);
        let ku = languages(&kp, program, base_plan.units(), None, &lift, &mut fuel);

        let host_ty = program.symbols().lookup_type(cls_host).unwrap();
        let host_cid = program.class_id(host_ty).unwrap();
        let host_u = base_plan.unit_of(host_cid).unwrap();
        let cs_ty = program.symbols().lookup_type(cls_cs).unwrap();
        let cont_ty = program.symbols().lookup_type(cls_cont).unwrap();
        let await_id = find_method(program, cls_coro, "await");
        let host_def = program.get_class_by_id(host_cid).unwrap();
        let m_id = host_def.methods[0].id;

        let mut cls_ast = ClassAst::new(host_cid, host_ty, host_def.access);
        let mut m_ast = MethodAst::new(
            m_id,
            MethodKind::Static,
            host_def.methods[0].access,
            JType::class(cs_ty),
        );
        m_ast
            .body
            .locals
            .push(LocalDecl::param(JType::class(cont_ty)));
        m_ast.params.push(JParam {
            local: LocalId(0),
            annotations: Vec::new(),
        });
        m_ast.body.stmts.push(Stmt::Return(Some(Expr::synth(
            dexrs_ast::ExprKind::Call {
                recv: None,
                target: InvokeTarget::Method(await_id),
                kind: InvokeKind::Static,
                type_args: Vec::new(),
                args: vec![Expr::local(LocalId(0), JType::class(cont_ty))],
            },
            JType::class(cs_ty),
        ))));
        cls_ast.members.push(MemberAst::Method(m_ast));

        let mut unit = UnitAst::new(host_cid, vec![cls_ast]);
        unit.kotlin = Some(KotlinUnit {
            group: GroupId(0),
            facade: None,
            module: Box::from("app"),
            jvm_default: JvmDefaultMode::Enable,
            concat: ConcatMode::Indy,
        });
        let full_plan = base_plan.with_kotlin(Arc::new(dexrs_kotlin::KotlinPlanned {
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
            unit: host_u,
        };
        let coro_pass = dexrs_kotlin::passes()
            .iter()
            .find(|r| r.name() == "tail-call suspend function")
            .unwrap()
            .pass();
        let mut pfuel = Fuel::new(100_000);
        let _ = coro_pass.run(&mut unit, &facts, &mut pfuel);

        let after_m = unit
            .class(host_cid)
            .unwrap()
            .methods()
            .find(|m| m.id == m_id)
            .unwrap();
        let kf = after_m
            .kotlin
            .as_deref()
            .expect("suspend fun decl must be synthesized via JVM fallback");
        assert!(
            kf.modifiers.flags.contains(dexrs_ast::KFlags::SUSPEND),
            "must be marked suspend"
        );
        assert_eq!(
            kf.ret.ty,
            JType::class(program.object_type()),
            "CoroutineSingletons return type must map to Any?, not CoroutineSingletons?"
        );
        assert!(
            kf.ret.nullable,
            "fallback return type must be nullable Any?"
        );
    });
}

/// Spec Med #13: `fold_stripped_compose_stable` must NOT hide a stripped `public static final int`
/// field (e.g. `MODE = 8`) when a `@Composable` method in the unit still references it in printed
/// AST code.
#[test]
fn w7_stripped_compose_stable_preserves_user_constant_read_in_composable() {
    use dexrs_ast::{
        ClassAst, ConcatMode, Expr, ExprKind, FieldAst, GroupId, JType, JvmDefaultMode, KotlinUnit,
        Literal, MemberAst, MethodAst, MethodKind, Stmt, UnitAst,
    };
    use dexrs_idioms::{UnitFacts, run_fixpoint};
    use dexrs_types::UnitSignatures;
    use std::sync::Arc;

    // Build a minimal DEX with `Landroidx/compose/runtime/Composer;` and `Ltest/ModeHost;`
    // declaring `public static final int MODE = 8` (written in `<clinit>`, read in
    // `render(Composer, int) -> int`).
    let cls_obj = "Ljava/lang/Object;";
    let cls_composer = "Landroidx/compose/runtime/Composer;";
    let cls_host = "Ltest/ModeHost;";

    let strings: Vec<&str> = {
        let mut s = vec![
            "<clinit>",
            "I",
            "ILI",
            cls_composer,
            cls_obj,
            cls_host,
            "MODE",
            "V",
            "render",
        ];
        s.sort_unstable();
        s
    };
    let sidx =
        |name: &str| u32::try_from(strings.iter().position(|&x| x == name).unwrap()).unwrap();
    let types: Vec<&str> = {
        let mut t = vec!["I", cls_composer, cls_obj, cls_host, "V"];
        t.sort_by_key(|x| sidx(x));
        t
    };
    let tidx = |desc: &str| u32::try_from(types.iter().position(|&x| x == desc).unwrap()).unwrap();

    // Protos sorted by (ret, params):
    // 0: (Composer, I) -> I  ("ILI")
    // 1: () -> V             ("V")
    let protos: Vec<(&str, &str, Vec<&str>)> = {
        let mut p = vec![("ILI", "I", vec![cls_composer, "I"]), ("V", "V", vec![])];
        p.sort_by_key(|(_, ret, params)| {
            (
                tidx(ret),
                params.iter().map(|x| tidx(x)).collect::<Vec<_>>(),
            )
        });
        p
    };
    let pidx = |shorty: &str| {
        u32::try_from(protos.iter().position(|(sh, _, _)| *sh == shorty).unwrap()).unwrap()
    };

    // Single field: (ModeHost, I, MODE) -> field_id 0.
    // Methods sorted by (class, name, proto):
    // 0: ModeHost.<clinit>()V
    // 1: ModeHost.render(Composer, I)I
    let m_clinit = (tidx(cls_host), pidx("V"), sidx("<clinit>"));
    let m_render = (tidx(cls_host), pidx("ILI"), sidx("render"));
    assert!((m_clinit.0, m_clinit.2, m_clinit.1) < (m_render.0, m_render.2, m_render.1));

    let string_ids_off = 0x70usize;
    let type_ids_off = string_ids_off + 4 * strings.len();
    let proto_ids_off = type_ids_off + 4 * types.len();
    let field_ids_off = proto_ids_off + 12 * protos.len();
    let method_ids_off = field_ids_off + 8; // 1 field
    let class_defs_off = method_ids_off + 8 * 2; // 2 methods
    let data_base = class_defs_off + 32 * 2; // 2 classes (Composer, ModeHost)

    let mut data: Vec<u8> = Vec::new();
    let align4 = |buf: &mut Vec<u8>| {
        while !(data_base + buf.len()).is_multiple_of(4) {
            buf.push(0);
        }
    };
    let mut str_offs = Vec::new();
    for s in &strings {
        str_offs.push(u32::try_from(data_base + data.len()).unwrap());
        encode_uleb128(u32::try_from(s.encode_utf16().count()).unwrap(), &mut data);
        data.extend_from_slice(&mutf8::encode(s));
        data.push(0);
    }
    align4(&mut data);
    let mut param_offs = Vec::new();
    for (_, _, params) in &protos {
        if params.is_empty() {
            param_offs.push(0u32);
        } else {
            align4(&mut data);
            param_offs.push(u32::try_from(data_base + data.len()).unwrap());
            data.extend_from_slice(&u32::try_from(params.len()).unwrap().to_le_bytes());
            for p in params {
                data.extend_from_slice(&u16::try_from(tidx(p)).unwrap().to_le_bytes());
            }
        }
    }
    align4(&mut data);
    let push_code = |data: &mut Vec<u8>, regs: u16, ins: u16, code: &[u16]| -> u32 {
        while !(data_base + data.len()).is_multiple_of(4) {
            data.push(0);
        }
        let off = u32::try_from(data_base + data.len()).unwrap();
        data.extend_from_slice(&regs.to_le_bytes());
        data.extend_from_slice(&ins.to_le_bytes());
        data.extend_from_slice(&0u16.to_le_bytes()); // outs
        data.extend_from_slice(&0u16.to_le_bytes()); // tries
        data.extend_from_slice(&0u32.to_le_bytes()); // debug
        data.extend_from_slice(&u32::try_from(code.len()).unwrap().to_le_bytes());
        for &cu in code {
            data.extend_from_slice(&cu.to_le_bytes());
        }
        off
    };
    // <clinit>: const/16 v0, 8; sput v0, field@0; return-void
    let clinit_code_off = push_code(&mut data, 1, 0, &[0x0013, 0x0008, 0x0067, 0x0000, 0x000e]);
    // render: sget v0, field@0; return v0
    let render_code_off = push_code(&mut data, 4, 3, &[0x0060, 0x0000, 0x000f]);

    let host_class_data_off = u32::try_from(data_base + data.len()).unwrap();
    encode_uleb128(1, &mut data); // static_fields = 1
    encode_uleb128(0, &mut data); // instance_fields = 0
    encode_uleb128(1, &mut data); // direct_methods = 1 (<clinit>)
    encode_uleb128(1, &mut data); // virtual_methods = 1 (render)
    // static field 0: MODE (public static final = 0x0019)
    encode_uleb128(0, &mut data);
    encode_uleb128(0x0019, &mut data);
    // direct method 0: <clinit> (static constructor = 0x10008)
    encode_uleb128(0, &mut data);
    encode_uleb128(0x10008, &mut data);
    encode_uleb128(clinit_code_off, &mut data);
    // virtual method 1: render (public = 0x0001)
    encode_uleb128(1, &mut data);
    encode_uleb128(0x0001, &mut data);
    encode_uleb128(render_code_off, &mut data);

    align4(&mut data);
    let map_off = u32::try_from(data_base + data.len()).unwrap();
    let map: [(u16, usize, usize); 8] = [
        (0x0000, 1, 0),
        (0x0001, strings.len(), string_ids_off),
        (0x0002, types.len(), type_ids_off),
        (0x0003, protos.len(), proto_ids_off),
        (0x0004, 1, field_ids_off),
        (0x0005, 2, method_ids_off),
        (0x0006, 2, class_defs_off),
        (0x1000, 1, map_off as usize),
    ];
    data.extend_from_slice(&u32::try_from(map.len()).unwrap().to_le_bytes());
    for (kind, count, at) in map {
        data.extend_from_slice(&kind.to_le_bytes());
        data.extend_from_slice(&[0u8; 2]);
        data.extend_from_slice(&u32::try_from(count).unwrap().to_le_bytes());
        data.extend_from_slice(&u32::try_from(at).unwrap().to_le_bytes());
    }

    let mut dex = vec![0u8; data_base];
    dex[..8].copy_from_slice(b"dex\n035\0");
    let u32_at =
        |buf: &mut [u8], at: usize, v: u32| buf[at..at + 4].copy_from_slice(&v.to_le_bytes());
    let u16_at =
        |buf: &mut [u8], at: usize, v: u16| buf[at..at + 2].copy_from_slice(&v.to_le_bytes());
    u32_at(&mut dex, 32, u32::try_from(data_base + data.len()).unwrap());
    u32_at(&mut dex, 36, 0x70);
    u32_at(&mut dex, 40, 0x1234_5678);
    u32_at(&mut dex, 52, map_off);
    u32_at(&mut dex, 56, u32::try_from(strings.len()).unwrap());
    u32_at(&mut dex, 60, u32::try_from(string_ids_off).unwrap());
    u32_at(&mut dex, 64, u32::try_from(types.len()).unwrap());
    u32_at(&mut dex, 68, u32::try_from(type_ids_off).unwrap());
    u32_at(&mut dex, 72, u32::try_from(protos.len()).unwrap());
    u32_at(&mut dex, 76, u32::try_from(proto_ids_off).unwrap());
    u32_at(&mut dex, 80, 1);
    u32_at(&mut dex, 84, u32::try_from(field_ids_off).unwrap());
    u32_at(&mut dex, 88, 2);
    u32_at(&mut dex, 92, u32::try_from(method_ids_off).unwrap());
    u32_at(&mut dex, 96, 2);
    u32_at(&mut dex, 100, u32::try_from(class_defs_off).unwrap());
    u32_at(&mut dex, 104, u32::try_from(data.len()).unwrap());
    u32_at(&mut dex, 108, u32::try_from(data_base).unwrap());
    for (i, &off) in str_offs.iter().enumerate() {
        u32_at(&mut dex, string_ids_off + 4 * i, off);
    }
    for (i, desc) in types.iter().enumerate() {
        u32_at(&mut dex, type_ids_off + 4 * i, sidx(desc));
    }
    for (i, (sh, ret, _)) in protos.iter().enumerate() {
        let at = proto_ids_off + 12 * i;
        u32_at(&mut dex, at, sidx(sh));
        u32_at(&mut dex, at + 4, tidx(ret));
        u32_at(&mut dex, at + 8, param_offs[i]);
    }
    // field 0: ModeHost.MODE:I
    u16_at(
        &mut dex,
        field_ids_off,
        u16::try_from(tidx(cls_host)).unwrap(),
    );
    u16_at(
        &mut dex,
        field_ids_off + 2,
        u16::try_from(tidx("I")).unwrap(),
    );
    u32_at(&mut dex, field_ids_off + 4, sidx("MODE"));
    // methods
    for (i, &(c, p, n)) in [m_clinit, m_render].iter().enumerate() {
        let at = method_ids_off + 8 * i;
        u16_at(&mut dex, at, u16::try_from(c).unwrap());
        u16_at(&mut dex, at + 2, u16::try_from(p).unwrap());
        u32_at(&mut dex, at + 4, n);
    }
    // class_def 0: Composer
    u32_at(&mut dex, class_defs_off, tidx(cls_composer));
    u32_at(&mut dex, class_defs_off + 4, 0x0601);
    u32_at(&mut dex, class_defs_off + 8, tidx(cls_obj));
    u32_at(&mut dex, class_defs_off + 16, 0xFFFF_FFFF);
    // class_def 1: ModeHost
    let at = class_defs_off + 32;
    u32_at(&mut dex, at, tidx(cls_host));
    u32_at(&mut dex, at + 4, 0x0011);
    u32_at(&mut dex, at + 8, tidx(cls_obj));
    u32_at(&mut dex, at + 16, 0xFFFF_FFFF);
    u32_at(&mut dex, at + 24, host_class_data_off);
    dex.extend_from_slice(&data);
    let csum = adler32(&dex[12..]);
    u32_at(&mut dex, 8, csum);

    let mut program = Program::new();
    let parsed = dexrs_format::Dex::open(&dex).expect("open synth dex");
    program
        .add_dex("mode_host.dex", parsed, Role::Primary)
        .expect("add dex");
    program.finish().expect("finish");
    program.build_xrefs();

    let base_plan = plan_util::build_units(&program);
    let lift = |m| plan_util::lift_method(&program, m);
    let opts = KotlinOptions {
        stripped: StrippedKotlinMode::Auto,
        ..KotlinOptions::default()
    };
    let mut fuel = Fuel::new(opts.budgets.plan);
    let kp = plan(&program, &opts, &lift, &mut fuel);
    let ku = languages(&kp, &program, base_plan.units(), None, &lift, &mut fuel);

    let host_ty = program.symbols().lookup_type(cls_host).unwrap();
    let host_cid = program.class_id(host_ty).unwrap();
    let host_u = base_plan.unit_of(host_cid).unwrap();
    let host_def = program.get_class_by_id(host_cid).unwrap();
    let f_mode = host_def.fields[0].id;
    let clinit_id = host_def.methods[0].id;
    let render_id = host_def.methods[1].id;

    let mut cls_ast = ClassAst::new(host_cid, host_ty, host_def.access);
    cls_ast.members.push(MemberAst::Field(FieldAst::new(
        f_mode,
        host_def.fields[0].access,
        JType::INT,
    )));

    let mut clinit_ast = MethodAst::new(
        clinit_id,
        MethodKind::StaticInit,
        host_def.methods[0].access,
        JType::VOID,
    );
    clinit_ast.body.stmts.push(Stmt::Expr(Expr::synth(
        ExprKind::Assign {
            target: Box::new(Expr::synth(
                ExprKind::Field {
                    obj: None,
                    field: f_mode,
                },
                JType::INT,
            )),
            op: None,
            value: Box::new(Expr::lit(Literal::Int(8), JType::INT)),
        },
        JType::INT,
    )));
    cls_ast.members.push(MemberAst::Method(clinit_ast));

    // `render` still prints `return MODE;` (not erased by Compose stability elision).
    let mut render_ast = MethodAst::new(
        render_id,
        MethodKind::Instance,
        host_def.methods[1].access,
        JType::INT,
    );
    render_ast.body.stmts.push(Stmt::Return(Some(Expr::synth(
        ExprKind::Field {
            obj: None,
            field: f_mode,
        },
        JType::INT,
    ))));
    cls_ast.members.push(MemberAst::Method(render_ast));

    let mut unit = UnitAst::new(host_cid, vec![cls_ast]);
    unit.kotlin = Some(KotlinUnit {
        group: GroupId(0),
        facade: None,
        module: Box::from("app"),
        jvm_default: JvmDefaultMode::Enable,
        concat: ConcatMode::Indy,
    });
    let full_plan = base_plan.with_kotlin(Arc::new(dexrs_kotlin::KotlinPlanned {
        program: kp,
        units: ku,
    }));
    let sigs = UnitSignatures::default();
    let facts = UnitFacts {
        program: &program,
        plan: &full_plan,
        sigs: &sigs,
        methods: &[],
        lift_other: &lift,
        unit: host_u,
    };
    let init_pass = dexrs_kotlin::passes()
        .iter()
        .find(|r| r.name() == "init")
        .unwrap()
        .pass();
    let mut pfuel = Fuel::new(100_000);
    let _ = run_fixpoint(&mut unit, &facts, &[init_pass], &mut pfuel);

    let after_cls = unit.class(host_cid).unwrap();
    let mode_after = after_cls.fields().find(|f| f.id == f_mode).unwrap();
    assert!(
        mode_after.hidden.is_none(),
        "MODE constant still read in printed @Composable code must NEVER be hidden"
    );
}

#[test]
#[ignore = "diagnostic census (set DEXRS_APKS)"]
fn diag_w7_coro_apks() {
    let Ok(env) = std::env::var("DEXRS_APKS") else {
        eprintln!("skipping diag_w7_coro_apks: DEXRS_APKS not set");
        return;
    };
    let apks: Vec<std::path::PathBuf> = env
        .split(':')
        .filter(|s| !s.is_empty())
        .map(std::path::PathBuf::from)
        .filter(|p| p.is_file())
        .collect();
    if apks.is_empty() {
        eprintln!("skipping diag_w7_coro_apks: DEXRS_APKS has no existing APK files");
        return;
    }
    for path in &apks {
        let name = path.file_stem().and_then(|s| s.to_str()).unwrap_or("apk");
        let stripped = if name.contains("mobywatel") {
            StrippedKotlinMode::Off
        } else {
            StrippedKotlinMode::Auto
        };
        if let Some(p) = path.to_str() {
            dump_apk_coro_census(name, p, stripped);
        }
    }
}
