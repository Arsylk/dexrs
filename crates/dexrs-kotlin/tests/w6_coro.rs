#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::too_many_lines
)]

//! Wave 6 Worker 1 (`w6-coro`) regression tests covering:
//! 1. `kotlinx-coroutines*` / `kotlin-stdlib` library-bytecode E6 rule (allowing verified
//!    `suspend` callees in Java fallback units when they belong to `kotlinx.coroutines` /
//!    `kotlin.coroutines` or have `module_name` starting with `"kotlinx-coroutines"` /
//!    `"kotlin-stdlib"`, while still rejecting non-library Java-unit callees).
//! 2. The 4 `coroutine: non-suspend callee` fixes:
//!    (a) R8-renamed `k = 4` `MultiFileClassFacade` pure static forwarder to a `k = 5` part,
//!    (b) Subclass `access$` virtual/interface forwarders (`SubVm.access$call` -> `BaseVm.call`),
//!    (c) R8-renamed `ACC_BRIDGE` override check (`G(Object, Cont)` -> `X9(String, Cont)`),
//!    (d) `$DefaultImpls` / `$-CC` static synthetic accessors and `private static` local
//!    `suspend fun`s owned by a `ContinuationImpl`.
//! 3. Metadata-free structural `suspend` recognition (with strict rejection of plain Java helpers
//!    taking `Continuation`) and JVM-fallback `build_suspend_fun_decl` (`Unit` vs `Any?` return
//!    type, `NotNull` for primitives and `checkNotNullParameter` params vs `Platform`).

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::Arc;

use dexrs_ast::{
    Body, ClassAst, ElvisDefault, Expr, ExprKind, JParam, JString, JType, KBlock, KFlags, KLambda,
    KNull, LambdaOrigin, Literal, LocalDecl, MemberAst, MethodAst, MethodKind, Stmt, UnitAst,
};
use dexrs_container::Artifact;
use dexrs_format::bytes::encode_uleb128;
use dexrs_format::header::adler32;
use dexrs_format::mutf8;
use dexrs_idioms::{UnitFacts, UnitId};
use dexrs_ir::{
    ConstValue, Def, Fuel, Inst, InstId, InvokeKind, InvokeTarget, Op, Operands, TypeHint, Value,
    ValueId,
};
use dexrs_kotlin::{
    KotlinOptions, KotlinPlanned, PlanCx, RuntimeRole, invert, languages, passes, plan,
};
use dexrs_model::{AccessFlags, ClassId, MethodId, Prim, Program, Role};
use dexrs_types::UnitSignatures;

#[allow(dead_code)]
#[path = "common/plan_util.rs"]
mod plan_util;

// ---------------------------------------------------------------------------
// Reusable multi-class spec-compliant DEX 035 builder for targeted tests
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
    /// `None` for abstract / bodyless methods.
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

/// Builds a valid DEX 035 with arbitrary classes, interfaces, virtual/direct methods, and bytecode.
/// `build_code` is invoked once method indices are assigned so bytecode can reference any method.
fn build_synth_dex<'a>(
    classes: &[DexClassSpec<'a>],
    extra_refs: &[DexMethodRef<'a>],
    mut methods: Vec<DexMethodSpec<'a>>,
    build_code: impl FnOnce(
        &HashMap<(&'a str, &'a str, &'a str), u16>,
        &HashMap<&'a str, u16>,
        &mut [DexMethodSpec<'a>],
    ),
) -> Vec<u8> {
    let mut string_set: BTreeSet<String> = BTreeSet::new();
    let mut type_set: BTreeSet<&'a str> = BTreeSet::new();
    let mut proto_set: BTreeSet<(&'a str, &'a str, Vec<&'a str>)> = BTreeSet::new();
    let mut method_keys: BTreeSet<(&'a str, &'a str, &'a str, &'a str, Vec<&'a str>)> =
        BTreeSet::new();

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

    build_code(&method_idx_map, &ty_idx_u16, &mut methods);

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
    // 1. string_data_items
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

    // 2. type_lists for protos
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

    // 3. interface type_lists for classes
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

    // 4. code_items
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
            data.extend_from_slice(&0u16.to_le_bytes()); // tries_size
            data.extend_from_slice(&0u32.to_le_bytes()); // debug_info_off
            data.extend_from_slice(&u32::try_from(code.len()).unwrap().to_le_bytes());
            for &cu in code {
                data.extend_from_slice(&cu.to_le_bytes());
            }
        }
    }

    // 5. class_data_items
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
        encode_uleb128(0, &mut data); // static_fields_size
        encode_uleb128(0, &mut data); // instance_fields_size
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

    // 6. map_list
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

/// Loads `kotlin-coroutines.dex` merged with a synthetic DEX buffer and runs `f`.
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
        .add_dex("w6_coro_synth.dex", s_dex, Role::Primary)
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

/// Replaces the first suspend call in `CoroutinesKt.twoSteps` with a call to `target_callee`
/// (with `args` matching `target_callee`'s arity: nulls for prefix args + the continuation) and
/// runs `invert(&ir, &cx)` so we directly exercise `check_suspend_callee_e6`.
fn invert_with_substituted_callee(
    program: &Program<'_>,
    kp: &dexrs_kotlin::KotlinProgram,
    is_kt: &(dyn Fn(UnitId) -> bool + Sync),
    unit_of: &(dyn Fn(ClassId) -> Option<UnitId> + Sync),
    lift: &(dyn Fn(MethodId) -> Option<dexrs_ir::MethodIr> + Sync),
    target_callee: MethodId,
    call_kind: InvokeKind,
) -> Result<Option<(dexrs_ir::MethodIr, dexrs_kotlin::Inversion)>, dexrs_kotlin::KotlinRefusal> {
    let two_steps = find_method(program, "Lfx/kotlin/coroutines/CoroutinesKt;", "twoSteps");
    let mut ir = lift(two_steps).expect("lift twoSteps");

    let sig_len = program
        .symbols()
        .get_method(target_callee)
        .and_then(|ms| program.symbols().get_proto(ms.proto))
        .map(|p| p.params.len())
        .unwrap();
    let is_static = program
        .method_def(target_callee)
        .and_then(|(c, i)| c.methods.get(i))
        .is_some_and(|d| d.access.is_static());
    let total_args = sig_len + usize::from(!is_static);

    // Find the first suspend call (`await(cont)`) in `twoSteps` and replace its target & args.
    let extra_null_count = total_args.saturating_sub(1);
    let mut null_vals: Vec<ValueId> = Vec::new();
    for _ in 0..extra_null_count {
        let vid = ValueId(u32::try_from(ir.values.len()).unwrap());
        let iid = InstId(u32::try_from(ir.insts.len()).unwrap());
        ir.values.push(Value {
            def: Def::Inst(iid),
            hint: TypeHint::Ref,
        });
        ir.insts.push(Inst {
            op: Op::Const {
                dst: vid,
                value: ConstValue::I32(0),
            },
            at: dexrs_model::CodeUnit(0),
            block: ir.entry,
        });
        ir.blocks[ir.entry.index()].insts.insert(0, iid);
        null_vals.push(vid);
    }

    let mut patch_idx: Option<(usize, ValueId)> = None;
    for (idx, inst) in ir.insts.iter().enumerate() {
        if let Op::Invoke {
            target: InvokeTarget::Method(cm),
            args,
            ..
        } = inst.op
        {
            if program
                .symbols()
                .get_string(program.symbols().method(cm).name)
                == Some("await")
            {
                let cont_val = *ir.operands_of(args).last().unwrap();
                patch_idx = Some((idx, cont_val));
                break;
            }
        }
    }
    let (idx, cont_val) = patch_idx.expect("failed to find await call in twoSteps");
    let mut new_args = null_vals;
    new_args.push(cont_val);
    let start = u32::try_from(ir.operands.len()).unwrap();
    let len = u32::try_from(new_args.len()).unwrap();
    ir.operands.extend(new_args);
    if let Op::Invoke {
        kind,
        target: InvokeTarget::Method(cm),
        args,
        ..
    } = &mut ir.insts[idx].op
    {
        *kind = call_kind;
        *cm = target_callee;
        *args = Operands { start, len };
    }

    let cx = PlanCx::new(
        program,
        kp,
        is_kt,
        unit_of,
        None,
        lift,
        Fuel::new(KotlinOptions::default().budgets.method),
    );
    invert(&ir, &cx)
}

/// Deliverable 1: `kotlinx.coroutines` / `kotlin.coroutines` library classes in Java fallback
/// units are allowed under `(E6)`, while non-library user classes in Java fallback units are
/// still strictly refused with `coroutine: callee in Java unit`.
#[test]
fn w6_coro_e6_allows_kotlinx_and_stdlib_in_java_unit_and_rejects_user_java_unit() {
    let cls_obj = "Ljava/lang/Object;";
    let cls_cont = "Lkotlin/coroutines/Continuation;";
    let cls_coro = "Lfx/kotlin/coroutines/CoroutinesKt;";
    let cls_kotlinx = "Lkotlinx/coroutines/TimeoutKt;";
    let cls_stdlib = "Lkotlin/coroutines/DelayKt;";
    let cls_user = "Ltest/UserJavaUnit;";

    let synth = build_synth_dex(
        &[
            DexClassSpec {
                desc: cls_kotlinx,
                super_desc: cls_obj,
                interfaces: vec![],
                access: 0x0001,
            },
            DexClassSpec {
                desc: cls_stdlib,
                super_desc: cls_obj,
                interfaces: vec![],
                access: 0x0001,
            },
            DexClassSpec {
                desc: cls_user,
                super_desc: cls_obj,
                interfaces: vec![],
                access: 0x0001,
            },
        ],
        &[DexMethodRef {
            class: cls_coro,
            name: "await",
            shorty: "LL",
            ret: cls_obj,
            params: vec![cls_cont],
        }],
        vec![
            DexMethodSpec {
                class: cls_kotlinx,
                name: "withTimeout",
                shorty: "LL",
                ret: cls_obj,
                params: vec![cls_cont],
                access: 0x0009,
                is_virtual: false,
                registers: 1,
                ins: 1,
                outs: 1,
                code: Some(vec![]),
            },
            DexMethodSpec {
                class: cls_stdlib,
                name: "delay",
                shorty: "LL",
                ret: cls_obj,
                params: vec![cls_cont],
                access: 0x0009,
                is_virtual: false,
                registers: 1,
                ins: 1,
                outs: 1,
                code: Some(vec![]),
            },
            DexMethodSpec {
                class: cls_user,
                name: "userSuspend",
                shorty: "LL",
                ret: cls_obj,
                params: vec![cls_cont],
                access: 0x0009,
                is_virtual: false,
                registers: 1,
                ins: 1,
                outs: 1,
                code: Some(vec![]),
            },
        ],
        |m_idx, _, defs| {
            let await_m = m_idx[&(cls_coro, "await", "LL")];
            for d in defs.iter_mut() {
                // invoke-static {v0}, CoroutinesKt.await; move-result-object v0; return-object v0
                d.code = Some(vec![0x1071, await_m, 0x0000, 0x000c, 0x0011]);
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
        // Mark the synthetic library + user classes' units as Java fallback (`is_kt = false`),
        // keeping `CoroutinesKt`'s unit as Kotlin (`is_kt = true`).
        let coro_cid = program
            .class_id(
                program
                    .symbols()
                    .lookup_type(cls_coro)
                    .expect("CoroutinesKt"),
            )
            .unwrap();
        let coro_uid = unit_of(coro_cid).unwrap();
        let is_kt = |u: UnitId| u == coro_uid;

        let m_kotlinx = find_method(program, cls_kotlinx, "withTimeout");
        let m_stdlib = find_method(program, cls_stdlib, "delay");
        let m_user = find_method(program, cls_user, "userSuspend");

        let r_kx = invert_with_substituted_callee(
            program,
            &kp,
            &is_kt,
            &unit_of,
            &lift,
            m_kotlinx,
            InvokeKind::Static,
        );
        assert!(
            matches!(r_kx, Ok(Some(_))),
            "kotlinx.coroutines class in Java unit must be allowed under E6, got {r_kx:?}"
        );

        let r_std = invert_with_substituted_callee(
            program,
            &kp,
            &is_kt,
            &unit_of,
            &lift,
            m_stdlib,
            InvokeKind::Static,
        );
        assert!(
            matches!(r_std, Ok(Some(_))),
            "kotlin.coroutines class in Java unit must be allowed under E6, got {r_std:?}"
        );

        let r_user = invert_with_substituted_callee(
            program,
            &kp,
            &is_kt,
            &unit_of,
            &lift,
            m_user,
            InvokeKind::Static,
        );
        match r_user {
            Err(r) => assert_eq!(
                r.as_str(),
                "coroutine: callee in Java unit",
                "non-library class in Java unit must still refuse as Java unit"
            ),
            other => panic!("expected Java-unit refusal for non-library class, got {other:?}"),
        }
    });
}

/// Deliverables 2(b), 2(c), 2(d) & 3:
/// - Subclass `access$` virtual forwarder (`SubVm.access$call` -> `BaseVm.call`),
/// - `$DefaultImpls` static synthetic accessor (`MyIface$DefaultImpls.access$execute` ->
///   `MyIface.execute`),
/// - R8-renamed `ACC_BRIDGE` override (`BridgeImpl.G(Object, Cont)` -> `BridgeImpl.X9(String, Cont)`),
/// - Metadata-free structural `suspend` recognition (positive: calls suspend, interface implemented
///   by suspend; negative: plain Java helper taking `Continuation` MUST be rejected!).
#[test]
fn w6_coro_forwarders_bridges_and_structural_suspend() {
    let cls_obj = "Ljava/lang/Object;";
    let cls_str = "Ljava/lang/String;";
    let cls_cont = "Lkotlin/coroutines/Continuation;";
    let cls_coro = "Lfx/kotlin/coroutines/CoroutinesKt;";

    let cls_base_vm = "Ltest/BaseVm;";
    let cls_sub_vm = "Ltest/SubVm;";
    let cls_iface = "Ltest/MyIface;";
    let cls_iface_impl = "Ltest/MyIfaceImpl;";
    let cls_def_impls = "Ltest/MyIface$DefaultImpls;";
    let cls_bridge_iface = "Ltest/BridgeIface;";
    let cls_bridge_impl = "Ltest/BridgeImpl;";
    let cls_plain = "Ltest/PlainHelper;";

    let synth = build_synth_dex(
        &[
            DexClassSpec {
                desc: cls_base_vm,
                super_desc: cls_obj,
                interfaces: vec![],
                access: 0x0001,
            },
            DexClassSpec {
                desc: cls_sub_vm,
                super_desc: cls_base_vm,
                interfaces: vec![],
                access: 0x0001,
            },
            DexClassSpec {
                desc: cls_iface,
                super_desc: cls_obj,
                interfaces: vec![],
                access: 0x0601, // PUBLIC INTERFACE ABSTRACT
            },
            DexClassSpec {
                desc: cls_iface_impl,
                super_desc: cls_obj,
                interfaces: vec![cls_iface],
                access: 0x0001,
            },
            DexClassSpec {
                desc: cls_def_impls,
                super_desc: cls_obj,
                interfaces: vec![],
                access: 0x0011, // PUBLIC FINAL
            },
            DexClassSpec {
                desc: cls_bridge_iface,
                super_desc: cls_obj,
                interfaces: vec![],
                access: 0x0601,
            },
            DexClassSpec {
                desc: cls_bridge_impl,
                super_desc: cls_obj,
                interfaces: vec![cls_bridge_iface],
                access: 0x0001,
            },
            DexClassSpec {
                desc: cls_plain,
                super_desc: cls_obj,
                interfaces: vec![],
                access: 0x0001,
            },
        ],
        &[
            DexMethodRef {
                class: cls_coro,
                name: "await",
                shorty: "LL",
                ret: cls_obj,
                params: vec![cls_cont],
            },
            DexMethodRef {
                class: cls_obj,
                name: "toString",
                shorty: "L",
                ret: cls_str,
                params: vec![],
            },
        ],
        vec![
            // BaseVm.call(Cont)Object -> calls CoroutinesKt.await(cont)
            DexMethodSpec {
                class: cls_base_vm,
                name: "call",
                shorty: "LL",
                ret: cls_obj,
                params: vec![cls_cont],
                access: 0x0001,
                is_virtual: true,
                registers: 2,
                ins: 2,
                outs: 1,
                code: Some(vec![]),
            },
            // SubVm.access$call(SubVm, Cont)Object [STATIC SYNTHETIC] -> invoke-virtual BaseVm.call
            DexMethodSpec {
                class: cls_sub_vm,
                name: "access$call",
                shorty: "LLL",
                ret: cls_obj,
                params: vec![cls_sub_vm, cls_cont],
                access: 0x1009, // PUBLIC STATIC SYNTHETIC
                is_virtual: false,
                registers: 2,
                ins: 2,
                outs: 2,
                code: Some(vec![]),
            },
            // MyIface.execute(Cont)Object [ABSTRACT]
            DexMethodSpec {
                class: cls_iface,
                name: "execute",
                shorty: "LL",
                ret: cls_obj,
                params: vec![cls_cont],
                access: 0x0401, // PUBLIC ABSTRACT
                is_virtual: true,
                registers: 0,
                ins: 0,
                outs: 0,
                code: None,
            },
            // MyIfaceImpl.execute(Cont)Object -> calls CoroutinesKt.await(cont)
            DexMethodSpec {
                class: cls_iface_impl,
                name: "execute",
                shorty: "LL",
                ret: cls_obj,
                params: vec![cls_cont],
                access: 0x0001,
                is_virtual: true,
                registers: 2,
                ins: 2,
                outs: 1,
                code: Some(vec![]),
            },
            // MyIface$DefaultImpls.access$execute(MyIface, Cont)Object [STATIC SYNTHETIC] ->
            // invoke-interface MyIface.execute(p0, p1)
            DexMethodSpec {
                class: cls_def_impls,
                name: "access$execute",
                shorty: "LLL",
                ret: cls_obj,
                params: vec![cls_iface, cls_cont],
                access: 0x1009,
                is_virtual: false,
                registers: 2,
                ins: 2,
                outs: 2,
                code: Some(vec![]),
            },
            // BridgeIface.G(Object, Cont)Object [ABSTRACT]
            DexMethodSpec {
                class: cls_bridge_iface,
                name: "G",
                shorty: "LLL",
                ret: cls_obj,
                params: vec![cls_obj, cls_cont],
                access: 0x0401,
                is_virtual: true,
                registers: 0,
                ins: 0,
                outs: 0,
                code: None,
            },
            // BridgeImpl.G(Object, Cont)Object [BRIDGE SYNTHETIC] -> check-cast p1 String; invoke-virtual X9
            DexMethodSpec {
                class: cls_bridge_impl,
                name: "G",
                shorty: "LLL",
                ret: cls_obj,
                params: vec![cls_obj, cls_cont],
                access: 0x1041, // PUBLIC BRIDGE SYNTHETIC
                is_virtual: true,
                registers: 3,
                ins: 3,
                outs: 3,
                code: Some(vec![]),
            },
            // BridgeImpl.X9(String, Cont)Object -> calls CoroutinesKt.await(cont)
            DexMethodSpec {
                class: cls_bridge_impl,
                name: "X9",
                shorty: "LLL",
                ret: cls_obj,
                params: vec![cls_str, cls_cont],
                access: 0x0001,
                is_virtual: true,
                registers: 3,
                ins: 3,
                outs: 1,
                code: Some(vec![]),
            },
            // PlainHelper.notSuspend(Cont)Object -> returns p0.toString() (NEVER suspends!)
            DexMethodSpec {
                class: cls_plain,
                name: "notSuspend",
                shorty: "LL",
                ret: cls_obj,
                params: vec![cls_cont],
                access: 0x0009,
                is_virtual: false,
                registers: 1,
                ins: 1,
                outs: 1,
                code: Some(vec![]),
            },
        ],
        |m_idx, ty_idx, defs| {
            let await_m = m_idx[&(cls_coro, "await", "LL")];
            let to_string_m = m_idx[&(cls_obj, "toString", "L")];
            let base_call = m_idx[&(cls_base_vm, "call", "LL")];
            let iface_exec = m_idx[&(cls_iface, "execute", "LL")];
            let bridge_x9 = m_idx[&(cls_bridge_impl, "X9", "LLL")];
            let str_ty = ty_idx[cls_str];

            for d in defs.iter_mut() {
                match (d.class, d.name) {
                    (c, "call") if c == cls_base_vm => {
                        // v0 = this, v1 = cont -> invoke-static {v1}, await
                        d.code = Some(vec![0x1071, await_m, 0x0001, 0x000c, 0x0011]);
                    }
                    (c, "access$call") if c == cls_sub_vm => {
                        // v0 = subVm, v1 = cont -> invoke-virtual {v0, v1}, BaseVm.call
                        d.code = Some(vec![0x206e, base_call, 0x0010, 0x000c, 0x0011]);
                    }
                    (c, "execute") if c == cls_iface_impl => {
                        // v0 = this, v1 = cont -> invoke-static {v1}, await
                        d.code = Some(vec![0x1071, await_m, 0x0001, 0x000c, 0x0011]);
                    }
                    (c, "access$execute") if c == cls_def_impls => {
                        // v0 = iface, v1 = cont -> invoke-interface {v0, v1}, MyIface.execute
                        d.code = Some(vec![0x2072, iface_exec, 0x0010, 0x000c, 0x0011]);
                    }
                    (c, "G") if c == cls_bridge_impl => {
                        // v0 = this, v1 = obj, v2 = cont
                        // check-cast v1, String; invoke-virtual {v0, v1, v2}, X9; move-result-object v0; return-object v0
                        d.code = Some(vec![
                            0x011f, str_ty, 0x306e, bridge_x9, 0x0210, 0x000c, 0x0011,
                        ]);
                    }
                    (c, "X9") if c == cls_bridge_impl => {
                        // v0 = this, v1 = str, v2 = cont -> invoke-static {v2}, await
                        d.code = Some(vec![0x1071, await_m, 0x0002, 0x000c, 0x0011]);
                    }
                    (c, "notSuspend") if c == cls_plain => {
                        // v0 = cont -> invoke-virtual {v0}, Object.toString; move-result-object v0; return-object v0
                        d.code = Some(vec![0x106e, to_string_m, 0x0000, 0x000c, 0x0011]);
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

        // 1. Subclass `access$` virtual forwarder (`SubVm.access$call` -> `BaseVm.call`).
        let m_sub_access = find_method(program, cls_sub_vm, "access$call");
        let r_sub = invert_with_substituted_callee(
            program,
            &kp,
            &is_kt,
            &unit_of,
            &lift,
            m_sub_access,
            InvokeKind::Static,
        );
        assert!(
            matches!(r_sub, Ok(Some(_))),
            "SubVm.access$call -> BaseVm.call must pass E6, got {r_sub:?}"
        );

        // 2. `$DefaultImpls` static synthetic accessor (`MyIface$DefaultImpls.access$execute` ->
        //    `MyIface.execute` abstract method structurally recognized via `MyIfaceImpl.execute`).
        let m_def_access = find_method(program, cls_def_impls, "access$execute");
        let r_def = invert_with_substituted_callee(
            program,
            &kp,
            &is_kt,
            &unit_of,
            &lift,
            m_def_access,
            InvokeKind::Static,
        );
        assert!(
            matches!(r_def, Ok(Some(_))),
            "MyIface$DefaultImpls.access$execute -> MyIface.execute must pass E6, got {r_def:?}"
        );

        // 3. R8-renamed bridge override: both `BridgeImpl.G` and `BridgeImpl.X9` and `BridgeIface.G`.
        for (cls, name, kind) in [
            (cls_bridge_impl, "G", InvokeKind::Virtual),
            (cls_bridge_impl, "X9", InvokeKind::Virtual),
            (cls_bridge_iface, "G", InvokeKind::Interface),
        ] {
            let mid = find_method(program, cls, name);
            let res =
                invert_with_substituted_callee(program, &kp, &is_kt, &unit_of, &lift, mid, kind);
            assert!(
                matches!(res, Ok(Some(_))),
                "{cls}->{name} must pass E6, got {res:?}"
            );
        }

        // 4. Negative check: plain Java helper taking `Continuation` that never suspends MUST be
        //    refused as `coroutine: non-suspend callee`!
        let m_plain = find_method(program, cls_plain, "notSuspend");
        let r_plain = invert_with_substituted_callee(
            program,
            &kp,
            &is_kt,
            &unit_of,
            &lift,
            m_plain,
            InvokeKind::Static,
        );
        match r_plain {
            Err(r) => assert_eq!(
                r.as_str(),
                "coroutine: non-suspend callee",
                "plain Java helper taking Continuation must be refused"
            ),
            other => panic!("expected non-suspend callee refusal for PlainHelper, got {other:?}"),
        }
    });
}

/// Deliverable 3: JVM-fallback `build_suspend_fun_decl` on metadata-stripped `suspend` functions
/// drops `$completion`, sets `KFlags::SUSPEND`, gives `NotNull` to primitives and
/// `checkNotNullParameter`-checked params (`Platform` to unchecked refs), and infers `Unit` vs
/// `Any?` return type from the inverted body.
#[test]
fn w6_coro_jvm_fallback_suspend_fun_decl_unit_and_any() {
    let cls_obj = "Ljava/lang/Object;";
    let cls_str = "Ljava/lang/String;";
    let cls_cont = "Lkotlin/coroutines/Continuation;";
    let cls_coro = "Lfx/kotlin/coroutines/CoroutinesKt;";
    let cls_host = "Ltest/StrippedHost;";

    let synth = build_synth_dex(
        &[DexClassSpec {
            desc: cls_host,
            super_desc: cls_obj,
            interfaces: vec![],
            access: 0x0001,
        }],
        &[DexMethodRef {
            class: cls_coro,
            name: "await",
            shorty: "LL",
            ret: cls_obj,
            params: vec![cls_cont],
        }],
        vec![
            DexMethodSpec {
                class: cls_host,
                name: "unitFn",
                shorty: "LILLL",
                ret: cls_obj,
                params: vec!["I", cls_str, cls_obj, cls_cont],
                access: 0x0009,
                is_virtual: false,
                registers: 4,
                ins: 4,
                outs: 1,
                code: Some(vec![]),
            },
            DexMethodSpec {
                class: cls_host,
                name: "anyFn",
                shorty: "LLL",
                ret: cls_obj,
                params: vec![cls_str, cls_cont],
                access: 0x0009,
                is_virtual: false,
                registers: 2,
                ins: 2,
                outs: 1,
                code: Some(vec![]),
            },
        ],
        |m_idx, _, defs| {
            let await_m = m_idx[&(cls_coro, "await", "LL")];
            for d in defs.iter_mut() {
                let cont_reg = d.ins - 1;
                d.code = Some(vec![0x1071, await_m, cont_reg, 0x000c, 0x0011]);
            }
        },
    );

    with_coroutines_and_synth(&synth, |program| {
        let libs = dexrs_testkit::kotlin_fixture_classpath("coroutines").unwrap_or_default();
        let opts = KotlinOptions {
            libraries: libs,
            ..KotlinOptions::default()
        };
        let base_plan = plan_util::build_units(program);
        let mut fuel = Fuel::new(opts.budgets.plan);
        let lift = |m| plan_util::lift_method(program, m);
        let kp = plan(program, &opts, &lift, &mut fuel);
        let ku = languages(&kp, program, base_plan.units(), None, &lift, &mut fuel);

        let s = program.symbols();
        let host_ty = s.lookup_type(cls_host).unwrap();
        let host_cid = program.class_id(host_ty).unwrap();
        let host_uid = base_plan.unit_of(host_cid).unwrap();
        let str_ty = s.lookup_type(cls_str).unwrap();
        let obj_ty = program.object_type();
        let cont_ty = s.lookup_type(cls_cont).unwrap();
        let unit_fn_id = find_method(program, cls_host, "unitFn");
        let any_fn_id = find_method(program, cls_host, "anyFn");
        let await_id = find_method(program, cls_coro, "await");
        let check_param_m = kp
            .runtime()
            .methods(RuntimeRole::CheckNotNullParameter)
            .first()
            .copied();

        // Build `MethodAst` for `unitFn(int p0, String p1, Object p2, Continuation cont)`:
        // - `checkNotNullParameter(p1, "label")` (if role resolved),
        // - calls `await(cont)`,
        // - returns `Return(None)` (void -> Kotlin `Unit`).
        let mut unit_body = Body::new();
        let l0 = unit_body
            .add_local(LocalDecl::param(JType::Prim(Prim::Int)))
            .unwrap();
        let l1 = unit_body
            .add_local(LocalDecl::param(JType::class(str_ty)))
            .unwrap();
        let l2 = unit_body
            .add_local(LocalDecl::param(JType::class(obj_ty)))
            .unwrap();
        let l_cont = unit_body
            .add_local(LocalDecl::param(JType::class(cont_ty)))
            .unwrap();
        if let Some(cm) = check_param_m {
            unit_body.stmts.push(Stmt::Expr(Expr::synth(
                ExprKind::Call {
                    recv: None,
                    target: InvokeTarget::Method(cm),
                    kind: InvokeKind::Static,
                    type_args: vec![],
                    args: vec![
                        Expr::local(l1, JType::class(str_ty)),
                        Expr::synth(
                            ExprKind::Lit(Literal::Str(JString::from("label"))),
                            JType::class(str_ty),
                        ),
                    ],
                },
                JType::Prim(Prim::Void),
            )));
        }
        unit_body.stmts.push(Stmt::Expr(Expr::synth(
            ExprKind::Call {
                recv: None,
                target: InvokeTarget::Method(await_id),
                kind: InvokeKind::Static,
                type_args: vec![],
                args: vec![Expr::local(l_cont, JType::class(cont_ty))],
            },
            JType::class(obj_ty),
        )));
        unit_body.stmts.push(Stmt::Return(None));

        let mut unit_method = MethodAst::new(
            unit_fn_id,
            MethodKind::Static,
            AccessFlags::PUBLIC | AccessFlags::STATIC,
            JType::class(obj_ty),
        );
        unit_method.params = vec![
            JParam {
                local: l0,
                annotations: vec![],
            },
            JParam {
                local: l1,
                annotations: vec![],
            },
            JParam {
                local: l2,
                annotations: vec![],
            },
            JParam {
                local: l_cont,
                annotations: vec![],
            },
        ];
        unit_method.body = unit_body;

        // Build `MethodAst` for `anyFn(String p0, Continuation cont)`:
        // - tail-calls `return await(cont);` -> non-Unit return -> `Any?`!
        let mut any_body = Body::new();
        let a0 = any_body
            .add_local(LocalDecl::param(JType::class(str_ty)))
            .unwrap();
        let a_cont = any_body
            .add_local(LocalDecl::param(JType::class(cont_ty)))
            .unwrap();
        any_body.stmts.push(Stmt::Return(Some(Expr::synth(
            ExprKind::Call {
                recv: None,
                target: InvokeTarget::Method(await_id),
                kind: InvokeKind::Static,
                type_args: vec![],
                args: vec![Expr::local(a_cont, JType::class(cont_ty))],
            },
            JType::class(obj_ty),
        ))));

        let mut any_method = MethodAst::new(
            any_fn_id,
            MethodKind::Static,
            AccessFlags::PUBLIC | AccessFlags::STATIC,
            JType::class(obj_ty),
        );
        any_method.params = vec![
            JParam {
                local: a0,
                annotations: vec![],
            },
            JParam {
                local: a_cont,
                annotations: vec![],
            },
        ];
        any_method.body = any_body;

        let mut cls = ClassAst::new(host_cid, host_ty, AccessFlags::PUBLIC);
        cls.members.push(MemberAst::Method(unit_method));
        cls.members.push(MemberAst::Method(any_method));
        let mut unit = UnitAst::new(host_cid, vec![cls]);

        let planned = Arc::new(KotlinPlanned {
            program: kp,
            units: ku,
        });
        let full_plan =
            base_plan.with_kotlin(Arc::clone(&planned) as Arc<dyn dexrs_idioms::KotlinPlan>);
        let sigs = UnitSignatures::default();
        let facts = UnitFacts {
            program,
            plan: &full_plan,
            sigs: &sigs,
            methods: &[],
            lift_other: &lift,
            unit: host_uid,
        };

        let tail_pass = passes()
            .iter()
            .find(|r| r.name() == "tail-call suspend function")
            .unwrap()
            .pass();
        let mut pass_fuel = Fuel::new(opts.budgets.method);
        let changed = tail_pass.run(&mut unit, &facts, &mut pass_fuel);
        assert!(
            changed,
            "tail-call suspend pass must rewrite metadata-stripped methods"
        );

        let members = &unit.classes[0].members;
        let MemberAst::Method(m_unit) = &members[0] else {
            panic!("expected unitFn");
        };
        let kd_unit = m_unit
            .kotlin
            .as_deref()
            .expect("unitFn must get JVM-fallback KotlinFunDecl");
        assert!(kd_unit.modifiers.flags.contains(KFlags::SUSPEND));
        assert_eq!(
            kd_unit.params.len(),
            3,
            "trailing $completion must be dropped"
        );
        assert_eq!(
            kd_unit.params[0].ty.null(),
            KNull::NotNull,
            "int param is NotNull"
        );
        if check_param_m.is_some() {
            assert_eq!(
                kd_unit.params[1].ty.null(),
                KNull::NotNull,
                "checkNotNullParameter param must be NotNull"
            );
            assert_eq!(kd_unit.params[1].name.as_ref(), "label");
        }
        assert_eq!(
            kd_unit.params[2].ty.null(),
            KNull::Platform,
            "unchecked reference param must be Platform"
        );
        assert!(
            kd_unit.ret.ty.is_void(),
            "unitFn returning Return(None) must infer Unit (void), got {:?}",
            kd_unit.ret
        );

        let MemberAst::Method(m_any) = &members[1] else {
            panic!("expected anyFn");
        };
        let kd_any = m_any
            .kotlin
            .as_deref()
            .expect("anyFn must get JVM-fallback KotlinFunDecl");
        assert!(kd_any.modifiers.flags.contains(KFlags::SUSPEND));
        assert_eq!(
            kd_any.params.len(),
            1,
            "trailing $completion must be dropped"
        );
        assert_eq!(kd_any.params[0].ty.null(), KNull::Platform);
        assert_eq!(
            kd_any.ret.ty.class_id(),
            Some(obj_ty),
            "anyFn returning Object must infer Any?"
        );
        assert!(
            kd_any.ret.nullable,
            "anyFn return type must be nullable Any?"
        );
    });
}

/// Deliverable 3: `.r8o` coroutine & runtime fixtures maintain 100% inversion soundness
/// (`verify_failed == false`).
#[test]
fn w6_coro_r8o_fixtures_soundness() {
    let dir = dexrs_testkit::fixtures_dir();
    for dex_name in [
        "kotlin-coroutines.r8o.dex",
        "kotlin-coroutinesx.r8o.dex",
        "kotlin-runtime.r8o.dex",
    ] {
        let path = dir.join(dex_name);
        if !path.is_file() {
            continue;
        }
        let opts = KotlinOptions::default();
        plan_util::with_program(&path, |program| {
            let unit_plan = plan_util::build_units(program);
            let mut fuel = Fuel::new(opts.budgets.plan);
            let lift = |m| plan_util::lift_method(program, m);
            let kp = plan(program, &opts, &lift, &mut fuel);
            let ku = languages(&kp, program, unit_plan.units(), None, &lift, &mut fuel);
            let is_kt = |u: UnitId| ku.is_kotlin_unit(u);
            let unit_of = |cid: ClassId| unit_plan.unit_of(cid);

            for (ui, u) in unit_plan.units().iter().enumerate() {
                let uid = UnitId(u32::try_from(ui).unwrap());
                if !ku.is_kotlin_unit(uid) {
                    continue;
                }
                for &cid in u.classes() {
                    let Some(def) = program.get_class_by_id(cid) else {
                        continue;
                    };
                    for m in &def.methods {
                        let Some(ir) = lift(m.id) else { continue };
                        let cx = PlanCx::new(
                            program,
                            &kp,
                            &is_kt,
                            &unit_of,
                            None,
                            &lift,
                            Fuel::new(opts.budgets.method),
                        );
                        let kir = dexrs_kotlin::kir_of(&ir, &cx);
                        assert!(
                            !kir.verify_failed,
                            "{dex_name}: kir verify_failed on {:?}",
                            m.id
                        );
                    }
                }
            }
        });
    }
}

/// Blind-review fix regressions:
/// 1. `all_returns_unit` descends into `ElvisDefault::Return(Some(_))` and `Run` blocks (so a
///    non-Unit return inside an expression forces `Any?`), while stopping at nested `KLambda`
///    boundaries (so a lambda returning `String` does NOT poison the enclosing `Unit` return type).
/// 2. `unwrap_one_forwarder_with` rejects unrelated classes (non-subclass, non-`$DefaultImpls`/
///    `$-CC` of the target) and refuses Java-unit forwarders when the call site does not inline `m`.
#[test]
fn w6_coro_blind_review_expression_returns_and_forwarder_strictness() {
    let cls_obj = "Ljava/lang/Object;";
    let cls_str = "Ljava/lang/String;";
    let cls_cont = "Lkotlin/coroutines/Continuation;";
    let cls_coro = "Lfx/kotlin/coroutines/CoroutinesKt;";
    let cls_host = "Ltest/ExprRetHost;";
    let cls_base = "Ltest/StrictBase;";
    let cls_sub = "Ltest/StrictSub;";
    let cls_unrelated = "Ltest/StrictUnrelated;";

    let synth = build_synth_dex(
        &[
            DexClassSpec {
                desc: cls_host,
                super_desc: cls_obj,
                interfaces: vec![],
                access: 0x0001,
            },
            DexClassSpec {
                desc: cls_base,
                super_desc: cls_obj,
                interfaces: vec![],
                access: 0x0001,
            },
            DexClassSpec {
                desc: cls_sub,
                super_desc: cls_base,
                interfaces: vec![],
                access: 0x0001,
            },
            DexClassSpec {
                desc: cls_unrelated,
                super_desc: cls_obj,
                interfaces: vec![],
                access: 0x0001,
            },
        ],
        &[DexMethodRef {
            class: cls_coro,
            name: "await",
            shorty: "LL",
            ret: cls_obj,
            params: vec![cls_cont],
        }],
        vec![
            DexMethodSpec {
                class: cls_host,
                name: "elvisAny",
                shorty: "LLL",
                ret: cls_obj,
                params: vec![cls_str, cls_cont],
                access: 0x0009,
                is_virtual: false,
                registers: 2,
                ins: 2,
                outs: 1,
                code: Some(vec![]),
            },
            DexMethodSpec {
                class: cls_host,
                name: "runAny",
                shorty: "LLL",
                ret: cls_obj,
                params: vec![cls_str, cls_cont],
                access: 0x0009,
                is_virtual: false,
                registers: 2,
                ins: 2,
                outs: 1,
                code: Some(vec![]),
            },
            DexMethodSpec {
                class: cls_host,
                name: "lambdaBoundaryUnit",
                shorty: "LLL",
                ret: cls_obj,
                params: vec![cls_str, cls_cont],
                access: 0x0009,
                is_virtual: false,
                registers: 2,
                ins: 2,
                outs: 1,
                code: Some(vec![]),
            },
            DexMethodSpec {
                class: cls_base,
                name: "call",
                shorty: "LL",
                ret: cls_obj,
                params: vec![cls_cont],
                access: 0x0001,
                is_virtual: true,
                registers: 2,
                ins: 2,
                outs: 1,
                code: Some(vec![]),
            },
            DexMethodSpec {
                class: cls_sub,
                name: "access$call",
                shorty: "LLL",
                ret: cls_obj,
                params: vec![cls_sub, cls_cont],
                access: 0x1009,
                is_virtual: false,
                registers: 2,
                ins: 2,
                outs: 2,
                code: Some(vec![]),
            },
            DexMethodSpec {
                class: cls_sub,
                name: "access$swapped",
                shorty: "LLL",
                ret: cls_obj,
                params: vec![cls_cont, cls_sub],
                access: 0x1009,
                is_virtual: false,
                registers: 2,
                ins: 2,
                outs: 2,
                code: Some(vec![]),
            },
            DexMethodSpec {
                class: cls_unrelated,
                name: "access$call",
                shorty: "LLL",
                ret: cls_obj,
                params: vec![cls_base, cls_cont],
                access: 0x1009,
                is_virtual: false,
                registers: 2,
                ins: 2,
                outs: 2,
                code: Some(vec![]),
            },
        ],
        |m_idx, _, defs| {
            let await_m = m_idx[&(cls_coro, "await", "LL")];
            let base_call = m_idx[&(cls_base, "call", "LL")];
            for d in defs.iter_mut() {
                match (d.class, d.name) {
                    (c, _) if c == cls_host => {
                        d.code = Some(vec![0x1071, await_m, 0x0001, 0x000c, 0x0011]);
                    }
                    (c, "call") if c == cls_base => {
                        d.code = Some(vec![0x1071, await_m, 0x0001, 0x000c, 0x0011]);
                    }
                    (c, "access$call") if c == cls_sub || c == cls_unrelated => {
                        d.code = Some(vec![0x206e, base_call, 0x0010, 0x000c, 0x0011]);
                    }
                    (c, "access$swapped") if c == cls_sub => {
                        // v0 = cont, v1 = sub -> invoke-virtual {v1, v0}, Base.call (reversed args!)
                        d.code = Some(vec![0x206e, base_call, 0x0001, 0x000c, 0x0011]);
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
        let base_plan = plan_util::build_units(program);
        let mut fuel = Fuel::new(opts.budgets.plan);
        let lift = |m| plan_util::lift_method(program, m);
        let kp = plan(program, &opts, &lift, &mut fuel);
        let ku = languages(&kp, program, base_plan.units(), None, &lift, &mut fuel);

        let s = program.symbols();
        let host_ty = s.lookup_type(cls_host).unwrap();
        let host_cid = program.class_id(host_ty).unwrap();
        let host_uid = base_plan.unit_of(host_cid).unwrap();
        let base_cid = program.class_id(s.lookup_type(cls_base).unwrap()).unwrap();
        let sub_cid = program.class_id(s.lookup_type(cls_sub).unwrap()).unwrap();
        let unrel_cid = program
            .class_id(s.lookup_type(cls_unrelated).unwrap())
            .unwrap();
        let sub_uid = base_plan.unit_of(sub_cid).unwrap();
        let base_uid = base_plan.unit_of(base_cid).unwrap();
        let unrel_uid = base_plan.unit_of(unrel_cid).unwrap();
        let str_ty = s.lookup_type(cls_str).unwrap();
        let obj_ty = program.object_type();
        let cont_ty = s.lookup_type(cls_cont).unwrap();
        let await_id = find_method(program, cls_coro, "await");

        // --- Part 1: Forwarder strictness ---
        let unit_of = |c: ClassId| base_plan.unit_of(c);
        let all_kt = |_u: UnitId| true;
        // 1a. Subclass forwarder whose params are NOT forwarded in exact order (`(Cont, Sub)` ->
        //     `Base.call(p1, p0)`) must NOT unwrap and must be refused as `non-suspend callee`.
        let m_swapped = find_method(program, cls_sub, "access$swapped");
        let r_swapped = invert_with_substituted_callee(
            program,
            &kp,
            &all_kt,
            &unit_of,
            &lift,
            m_swapped,
            InvokeKind::Static,
        );
        match r_swapped {
            Err(r) => assert_eq!(
                r.as_str(),
                "coroutine: non-suspend callee",
                "reordered-arg synthetic forwarder must not unwrap"
            ),
            other => {
                panic!("expected non-suspend callee refusal for access$swapped, got {other:?}")
            }
        }

        // 1b. `StrictSub.access$call` and `StrictUnrelated.access$call` in Java units forwarding
        //     to Kotlin `StrictBase.call` must be refused as `coroutine: callee in Java unit`.
        let m_sub = find_method(program, cls_sub, "access$call");
        let only_base_kt = |u: UnitId| u != sub_uid && u != unrel_uid || u == base_uid;
        if sub_uid != base_uid {
            let r_java_sub = invert_with_substituted_callee(
                program,
                &kp,
                &only_base_kt,
                &unit_of,
                &lift,
                m_sub,
                InvokeKind::Static,
            );
            match r_java_sub {
                Err(r) => assert_eq!(
                    r.as_str(),
                    "coroutine: callee in Java unit",
                    "Java-unit subclass forwarder must be refused"
                ),
                other => {
                    panic!("expected Java-unit refusal for StrictSub.access$call, got {other:?}")
                }
            }
        }
        let m_unrel = find_method(program, cls_unrelated, "access$call");
        if unrel_uid != base_uid {
            let r_java_unrel = invert_with_substituted_callee(
                program,
                &kp,
                &only_base_kt,
                &unit_of,
                &lift,
                m_unrel,
                InvokeKind::Static,
            );
            match r_java_unrel {
                Err(r) => assert_eq!(
                    r.as_str(),
                    "coroutine: callee in Java unit",
                    "Java-unit unrelated forwarder must be refused"
                ),
                other => panic!(
                    "expected Java-unit refusal for StrictUnrelated.access$call, got {other:?}"
                ),
            }
        }

        // --- Part 2: `all_returns_unit` expression returns & lambda boundary ---
        let make_method = |name: &str, extra_stmt: Stmt| {
            let mid = find_method(program, cls_host, name);
            let mut body = Body::new();
            let p0 = body
                .add_local(LocalDecl::param(JType::class(str_ty)))
                .unwrap();
            let p_cont = body
                .add_local(LocalDecl::param(JType::class(cont_ty)))
                .unwrap();
            body.stmts.push(extra_stmt);
            body.stmts.push(Stmt::Expr(Expr::synth(
                ExprKind::Call {
                    recv: None,
                    target: InvokeTarget::Method(await_id),
                    kind: InvokeKind::Static,
                    type_args: vec![],
                    args: vec![Expr::local(p_cont, JType::class(cont_ty))],
                },
                JType::class(obj_ty),
            )));
            body.stmts.push(Stmt::Return(None));
            let mut m = MethodAst::new(
                mid,
                MethodKind::Static,
                AccessFlags::PUBLIC | AccessFlags::STATIC,
                JType::class(obj_ty),
            );
            m.params = vec![
                JParam {
                    local: p0,
                    annotations: vec![],
                },
                JParam {
                    local: p_cont,
                    annotations: vec![],
                },
            ];
            m.body = body;
            m
        };

        // 2a. `ElvisDefault::Return(Some("hi"))` -> must infer `Any?` (not `Unit`).
        let m_elvis = make_method(
            "elvisAny",
            Stmt::Expr(Expr::synth(
                ExprKind::Elvis {
                    value: Box::new(Expr::synth(
                        ExprKind::Lit(Literal::Null),
                        JType::class(str_ty),
                    )),
                    default: Box::new(ElvisDefault::Return(Some(Expr::synth(
                        ExprKind::Lit(Literal::Str(JString::from("hi"))),
                        JType::class(str_ty),
                    )))),
                },
                JType::class(str_ty),
            )),
        );

        // 2b. `ExprKind::Run` containing `Stmt::Return(Some("hi"))` -> must infer `Any?`.
        let m_run = make_method(
            "runAny",
            Stmt::Expr(Expr::synth(
                ExprKind::Run(Box::new(KBlock {
                    stmts: vec![Stmt::Return(Some(Expr::synth(
                        ExprKind::Lit(Literal::Str(JString::from("hi"))),
                        JType::class(str_ty),
                    )))],
                    value: None,
                })),
                JType::Prim(Prim::Void),
            )),
        );

        // 2c. Nested `ExprKind::KLambda` returning `"hi"` -> boundary stops descent, so enclosing
        //     function (which only returns `Return(None)`) still infers `Unit`.
        let m_lambda = make_method(
            "lambdaBoundaryUnit",
            Stmt::Expr(Expr::synth(
                ExprKind::KLambda(Box::new(KLambda {
                    params: vec![],
                    receiver: None,
                    body: KBlock {
                        stmts: vec![Stmt::Return(Some(Expr::synth(
                            ExprKind::Lit(Literal::Str(JString::from("inside-lambda"))),
                            JType::class(str_ty),
                        )))],
                        value: None,
                    },
                    suspend: false,
                    composable: false,
                    sam_ctor: None,
                    origin: LambdaOrigin::KotlinClass(host_cid),
                })),
                JType::class(obj_ty),
            )),
        );

        let mut cls = ClassAst::new(host_cid, host_ty, AccessFlags::PUBLIC);
        cls.members.push(MemberAst::Method(m_elvis));
        cls.members.push(MemberAst::Method(m_run));
        cls.members.push(MemberAst::Method(m_lambda));
        let mut unit = UnitAst::new(host_cid, vec![cls]);

        let planned = Arc::new(KotlinPlanned {
            program: kp,
            units: ku,
        });
        let full_plan =
            base_plan.with_kotlin(Arc::clone(&planned) as Arc<dyn dexrs_idioms::KotlinPlan>);
        let sigs = UnitSignatures::default();
        let facts = UnitFacts {
            program,
            plan: &full_plan,
            sigs: &sigs,
            methods: &[],
            lift_other: &lift,
            unit: host_uid,
        };

        let tail_pass = passes()
            .iter()
            .find(|r| r.name() == "tail-call suspend function")
            .unwrap()
            .pass();
        let mut pass_fuel = Fuel::new(opts.budgets.method);
        assert!(tail_pass.run(&mut unit, &facts, &mut pass_fuel));

        let members = &unit.classes[0].members;
        let MemberAst::Method(r_elvis) = &members[0] else {
            panic!("expected elvisAny");
        };
        let kd_elvis = r_elvis.kotlin.as_deref().expect("elvisAny decl");
        assert_eq!(
            kd_elvis.ret.ty.class_id(),
            Some(obj_ty),
            "ElvisDefault::Return(Some(String)) must prevent Unit return inference"
        );
        assert!(kd_elvis.ret.nullable);

        let MemberAst::Method(r_run) = &members[1] else {
            panic!("expected runAny");
        };
        let kd_run = r_run.kotlin.as_deref().expect("runAny decl");
        assert_eq!(
            kd_run.ret.ty.class_id(),
            Some(obj_ty),
            "Stmt::Return(Some(String)) inside Run block must prevent Unit return inference"
        );
        assert!(kd_run.ret.nullable);

        let MemberAst::Method(r_lam) = &members[2] else {
            panic!("expected lambdaBoundaryUnit");
        };
        let kd_lam = r_lam.kotlin.as_deref().expect("lambdaBoundaryUnit decl");
        assert!(
            kd_lam.ret.ty.is_void(),
            "nested KLambda return must not poison enclosing Unit return type, got {:?}",
            kd_lam.ret
        );
    });
}
