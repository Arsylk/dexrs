#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

//! Wave 5 Unit `w5-coro` regression tests covering:
//! 1. Unintercepted `suspendCoroutineUninterceptedOrReturn` wrappers (`ScopeCoroutine`,
//!    `UndispatchedCoroutine`, `DispatchedCoroutine`, `SupervisorCoroutine`, `FlowCoroutine`,
//!    `TimeoutCoroutine`) without triggering the `kotlinx.coroutines` poison cascade.
//! 2. R8-renamed `SpillingKt.nullOutSpilledVariable` and `public abstract` `DefaultConstructorMarker`
//!    resolution (disambiguated from `SerializationConstructorMarker` and functional interfaces).
//! 3. `coroutine: non-suspend callee` fixes for stale-`d2` R8 `@Metadata` (`SequenceScope`),
//!    `k = 4` facade / `$DefaultImpls` / `$-CC` / R8-stripped `$default` suspend stubs, and
//!    value-class mangled / `$-CC` `$default$` interface suspend helpers.
//! 4. End-to-end coroutine fixture inversion invariants.

use std::collections::{BTreeMap, HashMap};
use std::path::Path;

use dexrs_container::Artifact;
use dexrs_format::bytes::encode_uleb128;
use dexrs_format::header::adler32;
use dexrs_format::mutf8;
use dexrs_idioms::UnitId;
use dexrs_ir::{
    Catch, ConstValue, Def, Fuel, Inst, InstId, InvokeTarget, Op, Operands, TypeHint, Value,
    ValueId,
};
use dexrs_kotlin::{KotlinOptions, PlanCx, RuntimeRole, invert, languages, plan};
use dexrs_model::{ClassId, MethodId, Program, Role};

#[allow(dead_code)]
#[path = "common/plan_util.rs"]
mod plan_util;

/// Ensures all coroutine fixtures (d8, r8, r8o) resolve core runtime roles cleanly and invert
/// every coroutine machine in Kotlin units with `verify_failed == false`.
#[test]
fn w5_coro_fixtures_runtime_and_inversion_soundness() {
    let dir = dexrs_testkit::fixtures_dir();
    let cases = [
        ("kotlin-coroutines.dex", "coroutines"),
        ("kotlin-coroutines.r8.dex", "coroutines"),
        ("kotlin-coroutines.r8o.dex", "coroutines"),
        ("kotlin-coroutinesx.dex", "coroutinesx"),
        ("kotlin-coroutinesx.r8.dex", "coroutinesx"),
        ("kotlin-coroutinesx.r8o.dex", "coroutinesx"),
    ];

    for (dex_name, set_name) in cases {
        let path = dir.join(dex_name);
        let libs = if dex_name.contains(".r8o.") {
            Vec::new()
        } else {
            dexrs_testkit::kotlin_fixture_classpath(set_name).unwrap_or_default()
        };
        let opts = KotlinOptions {
            libraries: libs,
            ..KotlinOptions::default()
        };
        plan_util::with_program(&path, |program| {
            let unit_plan = plan_util::build_units(program);
            let mut fuel = Fuel::new(opts.budgets.plan);
            let lift = |m| plan_util::lift_method(program, m);
            let kp = plan(program, &opts, &lift, &mut fuel);
            let rt = kp.runtime();

            assert!(
                rt.get(RuntimeRole::Continuation).is_resolved(),
                "{dex_name}: Continuation role must resolve"
            );

            let ku = languages(&kp, program, unit_plan.units(), None, &lift, &mut fuel);
            let mut cls_to_unit: BTreeMap<ClassId, UnitId> = BTreeMap::new();
            for (ui, u) in unit_plan.units().iter().enumerate() {
                let uid = UnitId(u32::try_from(ui).unwrap());
                for &cid in u.classes() {
                    cls_to_unit.insert(cid, uid);
                }
            }
            let is_kt = |u: UnitId| ku.is_kotlin_unit(u);
            let unit_of = |cid: ClassId| cls_to_unit.get(&cid).copied();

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
                        let cx = dexrs_kotlin::PlanCx::new(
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

/// Real-APK regression check for Fix 1 (kotlinx poison cascade elimination) on `app-debug.apk`.
#[test]
#[ignore = "real APK regression test"]
fn apk_w5_coro_app_debug_no_kotlinx_poison_cascade() {
    let path = Path::new("/home/arsylk/Downloads/app-debug.apk");
    if !path.exists() {
        return;
    }
    let opts = KotlinOptions::default();
    plan_util::with_program(path, |program| {
        let unit_plan = plan_util::build_units(program);
        let mut fuel = Fuel::new(opts.budgets.plan);
        let lift = |m| plan_util::lift_method(program, m);
        let kp = plan(program, &opts, &lift, &mut fuel);
        let ku = languages(&kp, program, unit_plan.units(), None, &lift, &mut fuel);
        let s = program.symbols();

        let mut cls_to_unit: BTreeMap<ClassId, UnitId> = BTreeMap::new();
        for (ui, u) in unit_plan.units().iter().enumerate() {
            let uid = UnitId(u32::try_from(ui).unwrap());
            for &cid in u.classes() {
                cls_to_unit.insert(cid, uid);
            }
        }
        for desc in [
            "Lkotlinx/coroutines/BuildersKt__Builders_commonKt;",
            "Lkotlinx/coroutines/CoroutineScopeKt;",
            "Lkotlinx/coroutines/SupervisorKt;",
            "Lkotlinx/coroutines/flow/internal/FlowCoroutineKt;",
        ] {
            let cid = s
                .lookup_type(desc)
                .and_then(|t| program.class_id(t))
                .unwrap_or_else(|| panic!("missing {desc}"));
            let uid = cls_to_unit[&cid];
            let has_kotlinx = ku.language(uid).is_some_and(|l| {
                l.reasons
                    .iter()
                    .any(|r| r.as_str() == "coroutine: kotlinx builder")
            });
            assert!(
                !has_kotlinx,
                "{desc} must not be refused as `coroutine: kotlinx builder`"
            );
            assert!(
                ku.is_kotlin_unit(uid),
                "{desc} should plan as Kotlin, got {:?}",
                ku.language(uid).map(|l| &l.reasons)
            );
        }
    });
}

/// Real-APK regression check for Fix 2 (`DefaultConstructorMarker` + `SpillingKt` resolution)
/// on `mBank_3.120.0.apk` and `inpost-base.apk`.
#[test]
#[ignore = "real APK regression test"]
fn apk_w5_coro_runtime_roles_mbank_and_inpost() {
    let mbank = Path::new("/home/arsylk/mBank_3.120.0.apk");
    if mbank.exists() {
        let opts = KotlinOptions::default();
        plan_util::with_program(mbank, |program| {
            let mut fuel = Fuel::new(opts.budgets.plan);
            let lift = |m| plan_util::lift_method(program, m);
            let kp = plan(program, &opts, &lift, &mut fuel);
            let rt = kp.runtime();
            assert!(
                rt.get(RuntimeRole::DefaultConstructorMarker).is_resolved(),
                "mBank DefaultConstructorMarker must resolve, got {:?}",
                rt.get(RuntimeRole::DefaultConstructorMarker)
            );
            assert_eq!(
                program
                    .symbols()
                    .type_desc(rt.types(RuntimeRole::DefaultConstructorMarker)[0]),
                "Lup/k;"
            );
            assert!(
                rt.get(RuntimeRole::NullOutSpilledVariable).is_resolved(),
                "mBank NullOutSpilledVariable must resolve, got {:?}",
                rt.get(RuntimeRole::NullOutSpilledVariable)
            );
        });
    }

    let inpost = Path::new("/home/arsylk/Workspace/inpost-android/apk/inpost-base.apk");
    if inpost.exists() {
        let opts = KotlinOptions::default();
        plan_util::with_program(inpost, |program| {
            let mut fuel = Fuel::new(opts.budgets.plan);
            let lift = |m| plan_util::lift_method(program, m);
            let kp = plan(program, &opts, &lift, &mut fuel);
            let rt = kp.runtime();
            assert!(
                rt.get(RuntimeRole::NullOutSpilledVariable).is_resolved(),
                "inpost NullOutSpilledVariable must resolve, got {:?}",
                rt.get(RuntimeRole::NullOutSpilledVariable)
            );
            let m = rt.methods(RuntimeRole::NullOutSpilledVariable)[0];
            assert_eq!(
                program
                    .symbols()
                    .type_desc(program.symbols().method(m).class),
                "Lkotlin/coroutines/jvm/internal/l;"
            );
        });
    }
}

/// Minimal spec-compliant DEX 035 builder for crafting synthetic methods with real bytecode
/// alongside an existing fixture DEX.
struct SynthDexMethod<'a> {
    class: &'a str,
    name: &'a str,
    access: u32,
    registers: u16,
    ins: u16,
    outs: u16,
    code: Vec<u16>,
}

/// Builds a valid DEX 035 defining `Ltest/W5CoroFixtures;` with:
/// - cyclic synthetic forwarders `cycA -> cycB -> cycC -> cycA`,
/// - non-synthetic `$default`-shaped stubs: `cleanStub`, `sideEffectStub`, `doubleCallStub`,
///   and `contEscapeStub` calling `Lfx/kotlin/coroutines/CoroutinesKt;.await:(Continuation)Object`.
fn build_w5_coro_synth_dex() -> Vec<u8> {
    let cls_self = "Ltest/W5CoroFixtures;";
    let cls_obj = "Ljava/lang/Object;";
    let cls_cont = "Lkotlin/coroutines/Continuation;";
    let cls_coro = "Lfx/kotlin/coroutines/CoroutinesKt;";

    let mut string_set = std::collections::BTreeSet::new();
    for s in [
        "I",
        "LL",
        "LLIL",
        cls_self,
        cls_obj,
        cls_cont,
        cls_coro,
        "await",
        "flag",
        "leakedCont",
        "cycA",
        "cycB",
        "cycC",
        "cleanStub",
        "sideEffectStub",
        "doubleCallStub",
        "contEscapeStub",
    ] {
        string_set.insert(s.to_owned());
    }
    let strings: Vec<String> = string_set.into_iter().collect();
    let str_idx: HashMap<&str, u32> = strings
        .iter()
        .enumerate()
        .map(|(i, s)| (s.as_str(), u32::try_from(i).unwrap()))
        .collect();

    let mut type_descs = ["I", cls_coro, cls_obj, cls_cont, cls_self];
    type_descs.sort_by_key(|s| str_idx[s]);
    let ty_idx: HashMap<&str, u32> = type_descs
        .iter()
        .enumerate()
        .map(|(i, &s)| (s, u32::try_from(i).unwrap()))
        .collect();

    let mut protos: Vec<(&str, &str, Vec<&str>)> = vec![
        ("LL", cls_obj, vec![cls_cont]),
        ("LLIL", cls_obj, vec![cls_cont, "I", cls_obj]),
    ];
    protos.sort_by_key(|(_, ret, ps)| {
        (
            ty_idx[ret],
            ps.iter().map(|p| ty_idx[p]).collect::<Vec<_>>(),
        )
    });
    let proto_idx = |shorty: &str| -> u32 {
        u32::try_from(protos.iter().position(|(s, _, _)| *s == shorty).unwrap()).unwrap()
    };

    // Fields: (class, type, name)
    let mut fields: Vec<(&str, &str, &str)> =
        vec![(cls_self, "I", "flag"), (cls_self, cls_obj, "leakedCont")];
    fields.sort_by_key(|(c, t, n)| (ty_idx[c], str_idx[n], ty_idx[t]));
    let field_idx = |name: &str| -> u16 {
        u16::try_from(fields.iter().position(|(_, _, n)| *n == name).unwrap()).unwrap()
    };

    // Methods (declared + external ref `CoroutinesKt.await`): (class, proto_shorty, name)
    let mut methods: Vec<(&str, &str, &str)> = vec![
        (cls_coro, "LL", "await"),
        (cls_self, "LL", "cycA"),
        (cls_self, "LL", "cycB"),
        (cls_self, "LL", "cycC"),
        (cls_self, "LLIL", "cleanStub"),
        (cls_self, "LLIL", "sideEffectStub"),
        (cls_self, "LLIL", "doubleCallStub"),
        (cls_self, "LLIL", "contEscapeStub"),
    ];
    methods.sort_by_key(|(c, p, n)| (ty_idx[c], str_idx[n], proto_idx(p)));
    let method_idx = |cls: &str, name: &str| -> u16 {
        u16::try_from(
            methods
                .iter()
                .position(|(c, _, n)| *c == cls && *n == name)
                .unwrap(),
        )
        .unwrap()
    };

    let await_m = method_idx(cls_coro, "await");
    let cyc_a = method_idx(cls_self, "cycA");
    let cyc_b = method_idx(cls_self, "cycB");
    let cyc_c = method_idx(cls_self, "cycC");
    let flag_f = field_idx("flag");
    let leaked_f = field_idx("leakedCont");

    // DEX opcodes (little-endian 16-bit code units):
    //   invoke-static {v0}, method@M : [0x1071, M, 0x0000]
    //   move-result-object v0         : 0x000c
    //   return-object v0              : 0x0011
    //   const/4 v1, 1                 : 0x1112
    //   sput v1, field@F              : [0x0167, F]
    //   sput-object v0, field@F       : [0x0069, F]
    let defs: Vec<SynthDexMethod<'_>> = vec![
        SynthDexMethod {
            class: cls_self,
            name: "cycA",
            access: 0x1009, // PUBLIC STATIC SYNTHETIC
            registers: 1,
            ins: 1,
            outs: 1,
            code: vec![0x1071, cyc_b, 0x0000, 0x000c, 0x0011],
        },
        SynthDexMethod {
            class: cls_self,
            name: "cycB",
            access: 0x1009,
            registers: 1,
            ins: 1,
            outs: 1,
            code: vec![0x1071, cyc_c, 0x0000, 0x000c, 0x0011],
        },
        SynthDexMethod {
            class: cls_self,
            name: "cycC",
            access: 0x1009,
            registers: 1,
            ins: 1,
            outs: 1,
            code: vec![0x1071, cyc_a, 0x0000, 0x000c, 0x0011],
        },
        SynthDexMethod {
            class: cls_self,
            name: "cleanStub",
            access: 0x0009, // PUBLIC STATIC (non-synthetic!)
            registers: 3,
            ins: 3,
            outs: 1,
            code: vec![0x1071, await_m, 0x0000, 0x000c, 0x0011],
        },
        SynthDexMethod {
            class: cls_self,
            name: "sideEffectStub",
            access: 0x0009,
            registers: 3,
            ins: 3,
            outs: 1,
            code: vec![
                0x1071, await_m, 0x0000, 0x000c, 0x1112, 0x0167, flag_f, 0x0011,
            ],
        },
        SynthDexMethod {
            class: cls_self,
            name: "doubleCallStub",
            access: 0x0009,
            registers: 3,
            ins: 3,
            outs: 1,
            code: vec![
                0x1071, await_m, 0x0000, 0x1071, await_m, 0x0000, 0x000c, 0x0011,
            ],
        },
        SynthDexMethod {
            class: cls_self,
            name: "contEscapeStub",
            access: 0x0009,
            registers: 3,
            ins: 3,
            outs: 1,
            code: vec![0x0069, leaked_f, 0x1071, await_m, 0x0000, 0x000c, 0x0011],
        },
    ];
    let mut def_map: BTreeMap<u32, &SynthDexMethod<'_>> = BTreeMap::new();
    for d in &defs {
        def_map.insert(u32::from(method_idx(d.class, d.name)), d);
    }

    let string_ids_off = 0x70usize;
    let type_ids_off = string_ids_off + 4 * strings.len();
    let proto_ids_off = type_ids_off + 4 * type_descs.len();
    let field_ids_off = proto_ids_off + 12 * protos.len();
    let method_ids_off = field_ids_off + 8 * fields.len();
    let class_defs_off = method_ids_off + 8 * methods.len();
    let data_base = class_defs_off + 32;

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
        align4(&mut data);
        proto_param_offs.push(u32::try_from(data_base + data.len()).unwrap());
        data.extend_from_slice(&u32::try_from(ps.len()).unwrap().to_le_bytes());
        for p in ps {
            data.extend_from_slice(&u16::try_from(ty_idx[p]).unwrap().to_le_bytes());
        }
    }
    align4(&mut data);

    // 3. code_items
    let mut code_offs: BTreeMap<u32, u32> = BTreeMap::new();
    for (&mid, m) in &def_map {
        align4(&mut data);
        let off = u32::try_from(data_base + data.len()).unwrap();
        code_offs.insert(mid, off);
        data.extend_from_slice(&m.registers.to_le_bytes());
        data.extend_from_slice(&m.ins.to_le_bytes());
        data.extend_from_slice(&m.outs.to_le_bytes());
        data.extend_from_slice(&0u16.to_le_bytes()); // tries_size
        data.extend_from_slice(&0u32.to_le_bytes()); // debug_info_off
        data.extend_from_slice(&u32::try_from(m.code.len()).unwrap().to_le_bytes());
        for &cu in &m.code {
            data.extend_from_slice(&cu.to_le_bytes());
        }
    }

    // 4. class_data_item for `Ltest/W5CoroFixtures;`
    let class_data_off = u32::try_from(data_base + data.len()).unwrap();
    encode_uleb128(u32::try_from(fields.len()).unwrap(), &mut data); // static_fields_size
    encode_uleb128(0, &mut data); // instance_fields_size
    encode_uleb128(u32::try_from(def_map.len()).unwrap(), &mut data); // direct_methods_size
    encode_uleb128(0, &mut data); // virtual_methods_size
    let mut prev_f = 0u32;
    for fi in 0..u32::try_from(fields.len()).unwrap() {
        encode_uleb128(fi - prev_f, &mut data);
        encode_uleb128(0x0009, &mut data); // PUBLIC STATIC
        prev_f = fi;
    }
    let mut prev_m = 0u32;
    for (&mid, m) in &def_map {
        encode_uleb128(mid - prev_m, &mut data);
        encode_uleb128(m.access, &mut data);
        encode_uleb128(code_offs[&mid], &mut data);
        prev_m = mid;
    }

    // 5. map_list
    align4(&mut data);
    let map_off = u32::try_from(data_base + data.len()).unwrap();
    let map: [(u16, usize, usize); 8] = [
        (0x0000, 1, 0),
        (0x0001, strings.len(), string_ids_off),
        (0x0002, type_descs.len(), type_ids_off),
        (0x0003, protos.len(), proto_ids_off),
        (0x0004, fields.len(), field_ids_off),
        (0x0005, methods.len(), method_ids_off),
        (0x0006, 1, class_defs_off),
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
    u32_at(&mut out, 80, u32::try_from(fields.len()).unwrap());
    u32_at(&mut out, 84, u32::try_from(field_ids_off).unwrap());
    u32_at(&mut out, 88, u32::try_from(methods.len()).unwrap());
    u32_at(&mut out, 92, u32::try_from(method_ids_off).unwrap());
    u32_at(&mut out, 96, 1);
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
    for (i, (c, t, n)) in fields.iter().enumerate() {
        let at = field_ids_off + 8 * i;
        u16_at(&mut out, at, u16::try_from(ty_idx[c]).unwrap());
        u16_at(&mut out, at + 2, u16::try_from(ty_idx[t]).unwrap());
        u32_at(&mut out, at + 4, str_idx[n]);
    }
    for (i, (c, p, n)) in methods.iter().enumerate() {
        let at = method_ids_off + 8 * i;
        u16_at(&mut out, at, u16::try_from(ty_idx[c]).unwrap());
        u16_at(&mut out, at + 2, u16::try_from(proto_idx(p)).unwrap());
        u32_at(&mut out, at + 4, str_idx[n]);
    }
    // class_def for `Ltest/W5CoroFixtures;`
    u32_at(&mut out, class_defs_off, ty_idx[cls_self]);
    u32_at(&mut out, class_defs_off + 4, 0x0001); // PUBLIC
    u32_at(&mut out, class_defs_off + 8, ty_idx[cls_obj]);
    u32_at(&mut out, class_defs_off + 12, 0); // interfaces_off
    u32_at(&mut out, class_defs_off + 16, u32::MAX); // source_file_idx
    u32_at(&mut out, class_defs_off + 20, 0); // annotations_off
    u32_at(&mut out, class_defs_off + 24, class_data_off);
    u32_at(&mut out, class_defs_off + 28, 0); // static_values_off

    out.extend_from_slice(&data);
    let csum = adler32(&out[12..]);
    u32_at(&mut out, 8, csum);
    out
}

/// Loads `kotlin-coroutines.dex` together with `build_w5_coro_synth_dex()` into one `Program`,
/// and runs `f` with the program, planned `KotlinProgram`, `CoroutinesKt$viaLambda$2.invokeSuspend`
/// lifted IR, and the `await` `MethodId` it calls.
fn with_coro_synth_program(
    f: impl FnOnce(
        &Program<'_>,
        &dexrs_kotlin::KotlinProgram,
        &dexrs_idioms::Plan,
        &dexrs_kotlin::KotlinUnits,
        &dexrs_ir::MethodIr,
        MethodId,
    ),
) {
    let fixture_path = dexrs_testkit::fixtures_dir().join("kotlin-coroutines.dex");
    let libs = dexrs_testkit::kotlin_fixture_classpath("coroutines").unwrap_or_default();
    let artifact = Artifact::open(&fixture_path).unwrap();
    let entries = artifact.dex_entries().unwrap();
    let synth_bytes = build_w5_coro_synth_dex();

    let mut program = Program::new();
    for entry in &entries {
        let dex = entry.open().unwrap();
        program
            .add_dex(&entry.to_string(), dex, Role::Primary)
            .unwrap();
    }
    let synth_dex = dexrs_format::Dex::open(&synth_bytes).expect("open synth dex");
    program
        .add_dex("synth.dex", synth_dex, Role::Primary)
        .unwrap();
    program.finish().unwrap();
    program.build_xrefs();

    let opts = KotlinOptions {
        libraries: libs,
        ..KotlinOptions::default()
    };
    let unit_plan = plan_util::build_units(&program);
    let mut fuel = Fuel::new(opts.budgets.plan);
    let lift = |m| plan_util::lift_method(&program, m);
    let kp = plan(&program, &opts, &lift, &mut fuel);
    let ku = languages(&kp, &program, unit_plan.units(), None, &lift, &mut fuel);

    let sym = program.symbols();
    let lam_ty = sym
        .lookup_type("Lfx/kotlin/coroutines/CoroutinesKt$viaLambda$2;")
        .unwrap();
    let lam_cls = program.class(lam_ty).unwrap();
    let invoke_suspend_mid = lam_cls
        .methods
        .iter()
        .find(|m| sym.get_string(sym.method(m.id).name) == Some("invokeSuspend"))
        .unwrap()
        .id;
    let coro_ty = sym
        .lookup_type("Lfx/kotlin/coroutines/CoroutinesKt;")
        .unwrap();
    let coro_cls = program.class(coro_ty).unwrap();
    let await_mid = coro_cls
        .methods
        .iter()
        .find(|m| sym.get_string(sym.method(m.id).name) == Some("await"))
        .unwrap()
        .id;
    let ir = lift(invoke_suspend_mid).expect("lift invokeSuspend");

    f(&program, &kp, &unit_plan, &ku, &ir, await_mid);
}

fn find_synth_method(program: &Program<'_>, name: &str) -> MethodId {
    let sym = program.symbols();
    let ty = sym.lookup_type("Ltest/W5CoroFixtures;").unwrap();
    let cls = program.class(ty).unwrap();
    cls.methods
        .iter()
        .find(|m| sym.get_string(sym.method(m.id).name) == Some(name))
        .unwrap_or_else(|| panic!("missing synth method {name}"))
        .id
}

/// Regression test: a cyclic synthetic forwarder chain (`cycA -> cycB -> cycC -> cycA`) must
/// terminate cleanly with `Err(...)` in `check_suspend_callee_e6` rather than overflowing the stack.
#[test]
fn w5_coro_cyclic_synthetic_forwarder_no_stack_overflow() {
    with_coro_synth_program(|program, kp, unit_plan, ku, orig_ir, await_mid| {
        let cyc_a = find_synth_method(program, "cycA");
        let mut ir = orig_ir.clone();
        let mut replaced = false;
        for inst in &mut ir.insts {
            if let Op::Invoke {
                target: InvokeTarget::Method(cm),
                ..
            } = &mut inst.op
            {
                if *cm == await_mid {
                    *cm = cyc_a;
                    replaced = true;
                }
            }
        }
        assert!(replaced, "expected await invoke in invokeSuspend");

        let mut cls_to_unit: BTreeMap<ClassId, UnitId> = BTreeMap::new();
        for (ui, u) in unit_plan.units().iter().enumerate() {
            let uid = UnitId(u32::try_from(ui).unwrap());
            for &cid in u.classes() {
                cls_to_unit.insert(cid, uid);
            }
        }
        let is_kt = |u: UnitId| ku.is_kotlin_unit(u);
        let unit_of = |cid: ClassId| cls_to_unit.get(&cid).copied();
        let lift = |m| plan_util::lift_method(program, m);
        let cx = PlanCx::new(
            program,
            kp,
            &is_kt,
            &unit_of,
            None,
            &lift,
            Fuel::new(KotlinOptions::default().budgets.method),
        );

        let err = invert(&ir, &cx)
            .expect_err("cyclic synthetic forwarder chain must be refused cleanly, not overflow");
        assert!(
            err.as_str().contains("cyclic") || err.as_str().contains("non-suspend"),
            "unexpected refusal reason: {err:?}"
        );
    });
}

/// Regression test: `is_suspend_default_stub_body` accepts a clean non-synthetic `$default` stub
/// forwarding to a suspend target, and rejects stubs with post-call side effects, multiple target
/// calls, or continuation escapes outside the single call.
#[test]
fn w5_coro_default_stub_body_rejects_post_call_side_effects() {
    with_coro_synth_program(|program, kp, unit_plan, ku, orig_ir, await_mid| {
        let clean_stub = find_synth_method(program, "cleanStub");
        let side_effect_stub = find_synth_method(program, "sideEffectStub");
        let double_call_stub = find_synth_method(program, "doubleCallStub");
        let cont_escape_stub = find_synth_method(program, "contEscapeStub");

        let mut cls_to_unit: BTreeMap<ClassId, UnitId> = BTreeMap::new();
        for (ui, u) in unit_plan.units().iter().enumerate() {
            let uid = UnitId(u32::try_from(ui).unwrap());
            for &cid in u.classes() {
                cls_to_unit.insert(cid, uid);
            }
        }
        let is_kt = |u: UnitId| ku.is_kotlin_unit(u);
        let unit_of = |cid: ClassId| cls_to_unit.get(&cid).copied();
        let lift = |m| plan_util::lift_method(program, m);

        let rewrite_call = |stub_mid: MethodId| -> dexrs_ir::MethodIr {
            let mut ir = orig_ir.clone();
            let mut target_pos: Option<(usize, usize, InstId)> = None;
            for (bi, blk) in ir.blocks.iter().enumerate() {
                for (pos, &ii) in blk.insts.iter().enumerate() {
                    if let Op::Invoke {
                        target: InvokeTarget::Method(cm),
                        ..
                    } = ir.insts[ii.0 as usize].op
                    {
                        if cm == await_mid {
                            target_pos = Some((bi, pos, ii));
                            break;
                        }
                    }
                }
            }
            let (bi, pos, ii) = target_pos.expect("expected await invoke in invokeSuspend");
            let call_at = ir.insts[ii.0 as usize].at;
            let call_blk = ir.insts[ii.0 as usize].block;
            let zero_vid = ValueId(u32::try_from(ir.values.len()).unwrap());
            let zero_ii = InstId(u32::try_from(ir.insts.len()).unwrap());
            ir.values.push(Value {
                def: Def::Inst(zero_ii),
                hint: TypeHint::Int32,
            });
            ir.insts.push(Inst {
                op: Op::Const {
                    dst: zero_vid,
                    value: ConstValue::I32(0),
                },
                block: call_blk,
                at: call_at,
            });
            ir.blocks[bi].insts.insert(pos, zero_ii);
            if let Op::Invoke {
                target: InvokeTarget::Method(cm),
                args,
                ..
            } = &mut ir.insts[ii.0 as usize].op
            {
                let cont_arg = ir.operands[args.start as usize];
                let start = u32::try_from(ir.operands.len()).unwrap();
                ir.operands.push(cont_arg);
                ir.operands.push(zero_vid);
                ir.operands.push(zero_vid);
                *args = Operands { start, len: 3 };
                *cm = stub_mid;
            }
            ir
        };

        let run = |stub_mid: MethodId| {
            let ir = rewrite_call(stub_mid);
            let cx = PlanCx::new(
                program,
                kp,
                &is_kt,
                &unit_of,
                None,
                &lift,
                Fuel::new(KotlinOptions::default().budgets.method),
            );
            invert(&ir, &cx)
        };

        // 1. Clean non-synthetic `$default`-shaped stub is accepted.
        assert!(
            matches!(run(clean_stub), Ok(Some(_))),
            "clean non-synthetic suspend $default stub must be accepted"
        );
        // 2. Post-call side effect (`sput` after `await`) must be rejected.
        assert!(
            run(side_effect_stub).is_err(),
            "stub with post-call side effect must be rejected"
        );
        // 3. Multiple calls to `target` must be rejected.
        assert!(
            run(double_call_stub).is_err(),
            "stub calling target more than once must be rejected"
        );
        // 4. Using `cont_param` outside the single call (`sput-object`) must be rejected.
        assert!(
            run(cont_escape_stub).is_err(),
            "stub escaping continuation param outside target call must be rejected"
        );
        // 5. A stub whose block has a catch handler must be rejected.
        {
            let ir = rewrite_call(clean_stub);
            let lift_with_catch = |m: MethodId| {
                let mut mir = plan_util::lift_method(program, m)?;
                if m == clean_stub {
                    let target_blk = mir.entry;
                    mir.blocks[0].catches.push(Catch {
                        ty: None,
                        handler: target_blk,
                    });
                }
                Some(mir)
            };
            let cx = PlanCx::new(
                program,
                kp,
                &is_kt,
                &unit_of,
                None,
                &lift_with_catch,
                Fuel::new(KotlinOptions::default().budgets.method),
            );
            assert!(
                invert(&ir, &cx).is_err(),
                "stub with catch handler must be rejected"
            );
        }
    });
}
