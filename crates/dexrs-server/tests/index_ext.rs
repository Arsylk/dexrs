//! Integration tests for extended Level-1 RE queries in [`dexrs_server::index_ext`]:
//! lazy [`ConstantIndex`] + `search`, pattern-based [`find_calls`], and bounded
//! bidirectional BFS [`find_call_path`].

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic
)]

use std::collections::{BTreeSet, HashSet};
use std::sync::atomic::AtomicBool;

use dexrs_container::{Artifact, Bytes};
use dexrs_format::Dex;
use dexrs_model::{ClassId, CodeUnit, InvokeKind, MethodId, Program, Role};
use dexrs_server::Level1Index;
use dexrs_server::index_ext::{
    CallPathOptions, CallQuery, ConstantIndex, ConstantMatchKind, ConstantQuery, find_call_path,
    find_calls, parse_hex_bytes,
};

fn load_fixture_bytes(name: &str) -> Vec<u8> {
    let path = dexrs_testkit::fixtures_dir().join(name);
    std::fs::read(&path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()))
}

fn build_program_from_dex_bytes<'a>(name: &str, bytes: &'a [u8]) -> (Program<'a>, Level1Index) {
    let dex = Dex::open(bytes).unwrap();
    let mut program = Program::new();
    program.add_dex(name, dex, Role::Primary).unwrap();
    program.finish().unwrap();
    program.build_xrefs();

    let artifact = Artifact::from_bytes(name, Bytes::from_vec(bytes.to_vec())).unwrap();
    let entries = artifact.dex_entries().unwrap();
    let index = Level1Index::build(&program, &entries, Vec::new());
    (program, index)
}

fn find_method(program: &Program<'_>, class_desc: &str, name: &str) -> MethodId {
    let syms = program.symbols();
    syms.method_ids()
        .find(|&mid| {
            let sym = syms.method(mid);
            syms.type_desc(sym.class) == class_desc && syms.string(sym.name) == name
        })
        .unwrap_or_else(|| panic!("method {class_desc}->{name} not found"))
}

// ---------------------------------------------------------------------------
// Minimal synthetic DEX v035 builder for precise edge-case tests
// ---------------------------------------------------------------------------

fn write_uleb128(out: &mut Vec<u8>, mut val: u32) {
    loop {
        let mut byte = (val & 0x7f) as u8;
        val >>= 7;
        if val != 0 {
            byte |= 0x80;
        }
        out.push(byte);
        if val == 0 {
            break;
        }
    }
}

fn align4(out: &mut Vec<u8>) {
    while out.len() % 4 != 0 {
        out.push(0);
    }
}

fn adler32(data: &[u8]) -> u32 {
    let mut a: u32 = 1;
    let mut b: u32 = 0;
    for &byte in data {
        a = (a + u32::from(byte)) % 65_521;
        b = (b + a) % 65_521;
    }
    (b << 16) | a
}

struct SynthMethod<'a> {
    name: &'a str,
    registers: u16,
    ins: u16,
    outs: u16,
    /// Raw 16-bit code units.
    code: Vec<u16>,
}

struct SynthStaticField<'a> {
    name: &'a str,
    ty: &'a str,
    /// Raw `encoded_value` bytes (header + payload).
    encoded_value: Vec<u8>,
}

struct SynthClass<'a> {
    desc: &'a str,
    super_desc: &'a str,
    static_fields: Vec<SynthStaticField<'a>>,
    methods: Vec<SynthMethod<'a>>,
}

/// Builds a valid DEX v035 file with multiple classes, static field initializers,
/// external method references (all `()V`), and arbitrary bytecode per method.
///
/// Method indices in `code` are resolved via the returned `method_index_fn` ordering:
/// all `(class_desc, method_name)` pairs (defined + `extra_method_refs`) sorted
/// lexicographically by `(type_idx, name_idx)` as required by DEX.
fn build_synth_dex(
    classes: &[SynthClass<'_>],
    extra_method_refs: &[(&str, &str)],
    code_builder: impl Fn(&dyn Fn(&str, &str) -> u16) -> Vec<Vec<Vec<u16>>>,
) -> Vec<u8> {
    let mut strings: BTreeSet<&str> = BTreeSet::new();
    let mut types: BTreeSet<&str> = BTreeSet::new();
    strings.insert("V");
    types.insert("V");

    for cls in classes {
        strings.insert(cls.desc);
        strings.insert(cls.super_desc);
        types.insert(cls.desc);
        types.insert(cls.super_desc);
        for f in &cls.static_fields {
            strings.insert(f.name);
            strings.insert(f.ty);
            types.insert(f.ty);
        }
        for m in &cls.methods {
            strings.insert(m.name);
        }
    }
    for &(cd, mn) in extra_method_refs {
        strings.insert(cd);
        types.insert(cd);
        strings.insert(mn);
    }

    let strings: Vec<&str> = strings.into_iter().collect();
    let types: Vec<&str> = types.into_iter().collect();
    let str_idx = |s: &str| strings.iter().position(|&x| x == s).unwrap() as u32;
    let type_idx = |t: &str| types.iter().position(|&x| x == t).unwrap() as u32;

    // Collect & sort fields by (class_idx, name_idx, type_idx).
    let mut field_entries: Vec<(u16, u16, u32)> = Vec::new();
    for cls in classes {
        let cidx = type_idx(cls.desc) as u16;
        for f in &cls.static_fields {
            field_entries.push((cidx, type_idx(f.ty) as u16, str_idx(f.name)));
        }
    }
    field_entries.sort_unstable();
    field_entries.dedup();
    let field_idx = |cd: &str, ty: &str, name: &str| -> u32 {
        let key = (type_idx(cd) as u16, type_idx(ty) as u16, str_idx(name));
        field_entries.iter().position(|&x| x == key).unwrap() as u32
    };

    // Collect & sort methods (all proto 0 = ()V) by (class_idx, name_idx, proto_idx=0).
    let mut method_entries: Vec<(u16, u32)> = Vec::new();
    for cls in classes {
        let cidx = type_idx(cls.desc) as u16;
        for m in &cls.methods {
            method_entries.push((cidx, str_idx(m.name)));
        }
    }
    for &(cd, mn) in extra_method_refs {
        method_entries.push((type_idx(cd) as u16, str_idx(mn)));
    }
    method_entries.sort_unstable();
    method_entries.dedup();

    let method_idx_of = |cd: &str, mn: &str| -> u16 {
        let key = (type_idx(cd) as u16, str_idx(mn));
        method_entries.iter().position(|&x| x == key).unwrap() as u16
    };

    let dynamic_codes = code_builder(&method_idx_of);

    let mut buf = vec![0u8; 0x70];

    let string_ids_off = buf.len() as u32;
    buf.resize(buf.len() + strings.len() * 4, 0);

    let type_ids_off = buf.len() as u32;
    for &t in &types {
        buf.extend_from_slice(&str_idx(t).to_le_bytes());
    }

    let proto_ids_size = 1u32;
    let proto_ids_off = buf.len() as u32;
    buf.extend_from_slice(&str_idx("V").to_le_bytes());
    buf.extend_from_slice(&type_idx("V").to_le_bytes());
    buf.extend_from_slice(&0u32.to_le_bytes());

    let field_ids_size = field_entries.len() as u32;
    let field_ids_off = if field_ids_size > 0 {
        let off = buf.len() as u32;
        for &(cidx, tidx, nidx) in &field_entries {
            buf.extend_from_slice(&cidx.to_le_bytes());
            buf.extend_from_slice(&tidx.to_le_bytes());
            buf.extend_from_slice(&nidx.to_le_bytes());
        }
        off
    } else {
        0
    };

    let method_ids_size = method_entries.len() as u32;
    let method_ids_off = if method_ids_size > 0 {
        let off = buf.len() as u32;
        for &(cidx, nidx) in &method_entries {
            buf.extend_from_slice(&cidx.to_le_bytes());
            buf.extend_from_slice(&0u16.to_le_bytes()); // proto_idx 0
            buf.extend_from_slice(&nidx.to_le_bytes());
        }
        off
    } else {
        0
    };

    let class_defs_off = buf.len() as u32;
    buf.resize(buf.len() + classes.len() * 32, 0);

    align4(&mut buf);
    let data_off = buf.len() as u32;

    // string_data_items
    let mut str_offs = Vec::with_capacity(strings.len());
    for &s in &strings {
        str_offs.push(buf.len() as u32);
        write_uleb128(&mut buf, s.chars().count() as u32);
        buf.extend_from_slice(s.as_bytes());
        buf.push(0);
    }
    for (i, off) in str_offs.iter().enumerate() {
        let pos = string_ids_off as usize + i * 4;
        buf[pos..pos + 4].copy_from_slice(&off.to_le_bytes());
    }

    // code_items, static_values, and class_data_items
    let mut class_data_offs = vec![0u32; classes.len()];
    let mut static_val_offs = vec![0u32; classes.len()];

    for (ci, cls) in classes.iter().enumerate() {
        let mut method_code_offs = Vec::with_capacity(cls.methods.len());
        for (mi, m) in cls.methods.iter().enumerate() {
            let units: &[u16] = if !dynamic_codes.is_empty() && !dynamic_codes[ci][mi].is_empty() {
                &dynamic_codes[ci][mi]
            } else {
                &m.code
            };
            align4(&mut buf);
            let off = buf.len() as u32;
            buf.extend_from_slice(&m.registers.to_le_bytes());
            buf.extend_from_slice(&m.ins.to_le_bytes());
            buf.extend_from_slice(&m.outs.to_le_bytes());
            buf.extend_from_slice(&0u16.to_le_bytes()); // tries_size
            buf.extend_from_slice(&0u32.to_le_bytes()); // debug_info_off
            buf.extend_from_slice(&(units.len() as u32).to_le_bytes());
            for &u in units {
                buf.extend_from_slice(&u.to_le_bytes());
            }
            method_code_offs.push(off);
        }

        // Sort static fields by field_idx as DEX requires.
        let mut sorted_sfields: Vec<(u32, &[u8])> = cls
            .static_fields
            .iter()
            .map(|f| {
                (
                    field_idx(cls.desc, f.ty, f.name),
                    f.encoded_value.as_slice(),
                )
            })
            .collect();
        sorted_sfields.sort_by_key(|&(idx, _)| idx);

        if !sorted_sfields.is_empty() {
            static_val_offs[ci] = buf.len() as u32;
            write_uleb128(&mut buf, sorted_sfields.len() as u32);
            for &(_, enc) in &sorted_sfields {
                buf.extend_from_slice(enc);
            }
        }

        if !sorted_sfields.is_empty() || !cls.methods.is_empty() {
            // Sort direct methods by method_idx as DEX requires.
            let mut sorted_methods: Vec<(u32, u32)> = cls
                .methods
                .iter()
                .enumerate()
                .map(|(mi, m)| {
                    (
                        u32::from(method_idx_of(cls.desc, m.name)),
                        method_code_offs[mi],
                    )
                })
                .collect();
            sorted_methods.sort_by_key(|&(idx, _)| idx);

            class_data_offs[ci] = buf.len() as u32;
            write_uleb128(&mut buf, sorted_sfields.len() as u32);
            write_uleb128(&mut buf, 0); // instance_fields
            write_uleb128(&mut buf, sorted_methods.len() as u32);
            write_uleb128(&mut buf, 0); // virtual_methods

            let mut prev_f = 0u32;
            for &(fidx, _) in &sorted_sfields {
                write_uleb128(&mut buf, fidx - prev_f);
                write_uleb128(&mut buf, 0x19); // ACC_PUBLIC | ACC_STATIC | ACC_FINAL
                prev_f = fidx;
            }

            let mut prev_m = 0u32;
            for &(midx, coff) in &sorted_methods {
                write_uleb128(&mut buf, midx - prev_m);
                write_uleb128(&mut buf, 0x9); // ACC_PUBLIC | ACC_STATIC
                write_uleb128(&mut buf, coff);
                prev_m = midx;
            }
        }
    }

    for (ci, cls) in classes.iter().enumerate() {
        let pos = class_defs_off as usize + ci * 32;
        let words = [
            type_idx(cls.desc),
            0x1u32, // ACC_PUBLIC
            type_idx(cls.super_desc),
            0u32,
            0xffff_ffff,
            0u32,
            class_data_offs[ci],
            static_val_offs[ci],
        ];
        for (j, w) in words.iter().enumerate() {
            buf[pos + j * 4..pos + (j + 1) * 4].copy_from_slice(&w.to_le_bytes());
        }
    }

    align4(&mut buf);
    let map_off = buf.len() as u32;
    let map_items: Vec<(u16, u32, u32)> = vec![
        (0x0000, 1, 0),
        (0x0001, strings.len() as u32, string_ids_off),
        (0x0002, types.len() as u32, type_ids_off),
        (0x0003, proto_ids_size, proto_ids_off),
        (0x0006, classes.len() as u32, class_defs_off),
        (0x1000, 1, map_off),
    ];
    buf.extend_from_slice(&(map_items.len() as u32).to_le_bytes());
    for (ty, size, off) in map_items {
        buf.extend_from_slice(&ty.to_le_bytes());
        buf.extend_from_slice(&0u16.to_le_bytes());
        buf.extend_from_slice(&size.to_le_bytes());
        buf.extend_from_slice(&off.to_le_bytes());
    }

    let file_size = buf.len() as u32;
    let data_size = file_size - data_off;

    buf[0..8].copy_from_slice(b"dex\n035\0");
    buf[32..36].copy_from_slice(&file_size.to_le_bytes());
    buf[36..40].copy_from_slice(&0x70u32.to_le_bytes());
    buf[40..44].copy_from_slice(&0x1234_5678u32.to_le_bytes());
    buf[52..56].copy_from_slice(&map_off.to_le_bytes());
    buf[56..60].copy_from_slice(&(strings.len() as u32).to_le_bytes());
    buf[60..64].copy_from_slice(&string_ids_off.to_le_bytes());
    buf[64..68].copy_from_slice(&(types.len() as u32).to_le_bytes());
    buf[68..72].copy_from_slice(&type_ids_off.to_le_bytes());
    buf[72..76].copy_from_slice(&proto_ids_size.to_le_bytes());
    buf[76..80].copy_from_slice(&proto_ids_off.to_le_bytes());
    buf[80..84].copy_from_slice(&field_ids_size.to_le_bytes());
    buf[84..88].copy_from_slice(&field_ids_off.to_le_bytes());
    buf[88..92].copy_from_slice(&method_ids_size.to_le_bytes());
    buf[92..96].copy_from_slice(&method_ids_off.to_le_bytes());
    buf[96..100].copy_from_slice(&(classes.len() as u32).to_le_bytes());
    buf[100..104].copy_from_slice(&class_defs_off.to_le_bytes());
    buf[104..108].copy_from_slice(&data_size.to_le_bytes());
    buf[108..112].copy_from_slice(&data_off.to_le_bytes());

    let csum = adler32(&buf[12..]);
    buf[8..12].copy_from_slice(&csum.to_le_bytes());
    buf
}

/// Encodes `invoke-static {}, method@idx` (3 code units: `0x0071, idx, 0x0000`).
fn emit_invoke_static(idx: u16) -> [u16; 3] {
    [0x0071, idx, 0x0000]
}

// ---------------------------------------------------------------------------
// Tests: parse_hex_bytes
// ---------------------------------------------------------------------------

#[test]
fn parse_hex_bytes_handles_common_formats_and_errors() {
    assert_eq!(
        parse_hex_bytes("637c777b").unwrap(),
        vec![0x63, 0x7c, 0x77, 0x7b]
    );
    assert_eq!(
        parse_hex_bytes("0x637c777b").unwrap(),
        vec![0x63, 0x7c, 0x77, 0x7b]
    );
    assert_eq!(
        parse_hex_bytes("63 7c 77 7b").unwrap(),
        vec![0x63, 0x7c, 0x77, 0x7b]
    );
    assert_eq!(parse_hex_bytes("0x63, 0x7c").unwrap(), vec![0x63, 0x7c]);
    assert_eq!(
        parse_hex_bytes("0X63:0x7C-0x05").unwrap(),
        vec![0x63, 0x7c, 0x05]
    );
    assert_eq!(parse_hex_bytes("0x5, 0xa").unwrap(), vec![0x05, 0x0a]);

    assert!(parse_hex_bytes("").is_err());
    assert!(parse_hex_bytes("   ,  ").is_err());
    assert!(parse_hex_bytes("637").is_err());
    assert!(parse_hex_bytes("0x").is_err());
    assert!(parse_hex_bytes("zz").is_err());
}

// ---------------------------------------------------------------------------
// Tests: ConstantIndex on real DEX fixtures
// ---------------------------------------------------------------------------

#[test]
fn constant_index_finds_static_fields_floats_ranges_and_paginates_on_java_statics() {
    let bytes = load_fixture_bytes("java-statics.dex");
    let (program, _index) = build_program_from_dex_bytes("java-statics.dex", &bytes);
    let cidx = ConstantIndex::build(&program);
    assert!(!cidx.is_empty());

    // Exact static int field: Statics.I = 305419896 (0x12345678).
    let res_i = cidx.search(
        &program,
        &ConstantQuery::Int { value: 0x1234_5678 },
        None,
        20,
        None,
    );
    assert!(!res_i.truncated);
    assert!(res_i.items.iter().any(|m| {
        matches!(
            &m.kind,
            ConstantMatchKind::StaticField { field_descriptor, .. }
                if field_descriptor.contains("Lfx/java/statics/Statics;->I:I")
        )
    }));

    // Exact static long field: Statics.J = 81985529216486895 (0x0123456789abcdef).
    let res_j = cidx.search(
        &program,
        &ConstantQuery::Int {
            value: 0x0123_4567_89ab_cdef,
        },
        None,
        20,
        None,
    );
    assert!(res_j.items.iter().any(|m| {
        matches!(
            &m.kind,
            ConstantMatchKind::StaticField { field_descriptor, .. }
                if field_descriptor.contains("Lfx/java/statics/Statics;->J:J")
        )
    }));

    // Static float32 field: Statics.F = 1.25f (exact and with epsilon).
    let res_f_exact = cidx.search(
        &program,
        &ConstantQuery::Float32 {
            value: 1.25,
            epsilon: 0.0,
        },
        None,
        20,
        None,
    );
    assert!(res_f_exact.items.iter().any(|m| {
        matches!(
            &m.kind,
            ConstantMatchKind::StaticField { field_descriptor, .. }
                if field_descriptor.contains("->F:F")
        )
    }));

    let res_f_eps = cidx.search(
        &program,
        &ConstantQuery::Float32 {
            value: 1.24,
            epsilon: 0.02,
        },
        None,
        20,
        None,
    );
    assert!(res_f_eps.items.iter().any(|m| {
        matches!(
            &m.kind,
            ConstantMatchKind::StaticField { field_descriptor, .. }
                if field_descriptor.contains("->F:F")
        )
    }));

    // Static float64 field: Statics.D = -2.5e10 (exact and with epsilon).
    let res_d_exact = cidx.search(
        &program,
        &ConstantQuery::Float64 {
            value: -2.5e10,
            epsilon: 0.0,
        },
        None,
        20,
        None,
    );
    assert!(res_d_exact.items.iter().any(|m| {
        matches!(
            &m.kind,
            ConstantMatchKind::StaticField { field_descriptor, .. }
                if field_descriptor.contains("->D:D")
        )
    }));

    let res_d_eps = cidx.search(
        &program,
        &ConstantQuery::Float64 {
            value: -2.5e10 + 100.0,
            epsilon: 500.0,
        },
        None,
        20,
        None,
    );
    assert!(res_d_eps.items.iter().any(|m| {
        matches!(
            &m.kind,
            ConstantMatchKind::StaticField { field_descriptor, .. }
                if field_descriptor.contains("->D:D")
        )
    }));

    // IntRange matching Statics.S (-300), Statics.B (-8), Statics$Consts.K (10), Statics.C (81).
    let range_all = cidx.search(
        &program,
        &ConstantQuery::IntRange {
            min: -350,
            max: 100,
        },
        None,
        0,
        None,
    );
    assert!(range_all.total >= 4);

    // Pagination check over IntRange with page size 2.
    let mut collected = Vec::new();
    let mut cursor: Option<String> = None;
    loop {
        let page = cidx.search(
            &program,
            &ConstantQuery::IntRange {
                min: -350,
                max: 100,
            },
            None,
            2,
            cursor.as_deref(),
        );
        assert_eq!(page.total, range_all.total);
        collected.extend(page.items);
        cursor = page.next_cursor;
        if cursor.is_none() {
            break;
        }
    }
    assert_eq!(collected, range_all.items);

    // Inverted range returns empty.
    let empty_range = cidx.search(
        &program,
        &ConstantQuery::IntRange { min: 100, max: 10 },
        None,
        20,
        None,
    );
    assert_eq!(empty_range.total, 0);
    assert!(empty_range.items.is_empty());

    // allowed_classes filtering: restrict to Statics$Consts only -> hides Statics.I.
    let consts_cid = program
        .classes()
        .find(|c| program.symbols().type_desc(c.ty).contains("Statics$Consts"))
        .unwrap()
        .id;
    let only_consts = |cid: ClassId| cid == consts_cid;
    let filtered = cidx.search(
        &program,
        &ConstantQuery::Int { value: 0x1234_5678 },
        Some(&only_consts),
        20,
        None,
    );
    assert_eq!(filtered.total, 0);
    let filtered_k = cidx.search(
        &program,
        &ConstantQuery::Int { value: 10 },
        Some(&only_consts),
        20,
        None,
    );
    assert!(filtered_k.total >= 1);
    assert!(filtered_k.items.iter().all(|m| m.class_id == consts_cid));
}

#[test]
fn constant_index_finds_alu_literals_switch_keys_and_fill_array_data_on_real_fixtures() {
    // 1. ALU literals (`xor-int/lit16 0x5555`, `xor-int/lit8 0x55`) in java-arith.dex.
    let arith_bytes = load_fixture_bytes("java-arith.dex");
    let (arith_prog, _) = build_program_from_dex_bytes("java-arith.dex", &arith_bytes);
    let arith_cidx = ConstantIndex::build(&arith_prog);
    let xor16 = arith_cidx.search(
        &arith_prog,
        &ConstantQuery::Int { value: 0x5555 },
        None,
        50,
        None,
    );
    assert!(
        xor16
            .items
            .iter()
            .any(|m| matches!(m.kind, ConstantMatchKind::AluLiteral { .. })),
        "expected AluLiteral match for 0x5555 in java-arith.dex"
    );

    // 2. Sparse-switch keys (-1000, 500) in java-switches.dex.
    let sw_bytes = load_fixture_bytes("java-switches.dex");
    let (sw_prog, _) = build_program_from_dex_bytes("java-switches.dex", &sw_bytes);
    let sw_cidx = ConstantIndex::build(&sw_prog);
    let sw_hit = sw_cidx.search(
        &sw_prog,
        &ConstantQuery::Int { value: -1000 },
        None,
        50,
        None,
    );
    assert!(
        sw_hit
            .items
            .iter()
            .any(|m| matches!(m.kind, ConstantMatchKind::SwitchKey { .. })),
        "expected SwitchKey match for -1000 in java-switches.dex"
    );

    // 3. fill-array-data payloads in java-arrays.dex.
    let arr_bytes = load_fixture_bytes("java-arrays.dex");
    let (arr_prog, _) = build_program_from_dex_bytes("java-arrays.dex", &arr_bytes);
    let arr_cidx = ConstantIndex::build(&arr_prog);
    assert!(
        arr_cidx.array_payload_count() >= 5,
        "expected fill-array-data payloads in java-arrays.dex"
    );
}

#[test]
fn constant_index_handles_unsigned_32bit_hex_fill_array_bytes_and_static_byte_arrays() {
    // Build a synthetic DEX containing:
    // - Method `crypto()` with:
    //   - `const v0, 0xCAFEBABE` (3 units: 0x0014, 0xBABE, 0xCAFE)
    //   - `const v1, 0x67452301` (3 units: 0x0114, 0x2301, 0x6745)
    //   - `const/high16 v2, 0x3fc0` -> 1.5f32 (2 units: 0x0215, 0x3fc0)
    //   - `fill-array-data v0, +4` -> payload at CodeUnit(12): bytes [0x00, 0x63, 0x7c, 0x77, 0x7b, 0x01]
    //   - `return-void` (1 unit)
    //   - payload at CodeUnit(12): 0x0300, width=1, count=6 (0x0006, 0x0000), data=[0x6300, 0x777c, 0x017b]
    // - Static field `SBOX` initialized with `EncodedValue::Array` of 4 bytes [0xde, 0xad, 0xbe, 0xef]
    let mut static_arr_enc = vec![0x1c]; // VALUE_ARRAY, arg 0
    write_uleb128(&mut static_arr_enc, 4);
    for b in [0xdeu8, 0xad, 0xbe, 0xef] {
        static_arr_enc.push(0x00); // VALUE_BYTE, arg 0
        static_arr_enc.push(b);
    }

    // Code units:
    // 0..3: const v0, 0xCAFEBABE
    // 3..6: const v1, 0x67452301
    // 6..8: const/high16 v2, 0x3fc0 (1.5f)
    // 8..11: fill-array-data v0, +4 (8 + 4 = 12, even aligned!)
    // 11..12: return-void
    // 12..19: fill-array-data-payload (width=1, count=6)
    let crypto_code: Vec<u16> = vec![
        0x0014, 0xbabe, 0xcafe, // 0: const v0, 0xcafebabe
        0x0114, 0x2301, 0x6745, // 3: const v1, 0x67452301
        0x0215, 0x3fc0, // 6: const/high16 v2, 0x3fc0 (1.5f)
        0x0026, 0x0004, 0x0000, // 8: fill-array-data v0, +4 -> unit 12
        0x000e, // 11: return-void
        0x0300, 0x0001, 0x0006, 0x0000, 0x6300, 0x777c, 0x017b, // 12: payload
    ];

    let classes = vec![SynthClass {
        desc: "Lcom/test/Crypto;",
        super_desc: "Ljava/lang/Object;",
        static_fields: vec![SynthStaticField {
            name: "MAGIC_BYTES",
            ty: "[B",
            encoded_value: static_arr_enc,
        }],
        methods: vec![SynthMethod {
            name: "crypto",
            registers: 3,
            ins: 0,
            outs: 0,
            code: crypto_code,
        }],
    }];
    let dex_bytes = build_synth_dex(&classes, &[], |_| Vec::new());
    let (program, _) = build_program_from_dex_bytes("synth-crypto.dex", &dex_bytes);
    let cidx = ConstantIndex::build(&program);

    // Searching unsigned 32-bit `0xCAFEBABE_u32 as i64` matches sign-extended `const v0, 0xCAFEBABE`!
    let cafe_unsigned = cidx.search(
        &program,
        &ConstantQuery::Int {
            value: i64::from(0xCAFE_BABE_u32),
        },
        None,
        20,
        None,
    );
    assert_eq!(cafe_unsigned.total, 1);
    assert!(matches!(
        &cafe_unsigned.items[0].kind,
        ConstantMatchKind::InsnConst { at, .. } if *at == CodeUnit(0)
    ));

    // Searching signed 32-bit `0xCAFEBABE_u32 as i32 as i64` also matches!
    let cafe_signed = cidx.search(
        &program,
        &ConstantQuery::Int {
            value: i64::from(0xCAFE_BABE_u32 as i32),
        },
        None,
        20,
        None,
    );
    assert_eq!(cafe_signed.total, 1);

    // MD5 IV 0x67452301 display formatting check.
    let md5_iv = cidx.search(
        &program,
        &ConstantQuery::Int { value: 0x6745_2301 },
        None,
        20,
        None,
    );
    assert_eq!(md5_iv.total, 1);
    assert_eq!(
        md5_iv.items[0].value_display.as_ref(),
        "0x67452301 (1732584193)"
    );

    // const/high16 1.5f matched by Float32.
    let f15 = cidx.search(
        &program,
        &ConstantQuery::Float32 {
            value: 1.5,
            epsilon: 0.0,
        },
        None,
        20,
        None,
    );
    assert_eq!(f15.total, 1);
    assert!(matches!(
        f15.items[0].kind,
        ConstantMatchKind::InsnConst {
            at: CodeUnit(6),
            ..
        }
    ));

    // AES S-box prefix bytes `637c777b` inside fill-array-data at byte_offset +1.
    let sbox_needle = parse_hex_bytes("63 7c 77 7b").unwrap();
    let sbox_hits = cidx.search(&program, &ConstantQuery::Bytes(sbox_needle), None, 20, None);
    assert_eq!(sbox_hits.total, 1);
    assert!(matches!(
        &sbox_hits.items[0].kind,
        ConstantMatchKind::ArrayData {
            method: Some(_),
            at: Some(CodeUnit(8)),
            byte_offset: 1,
            ..
        }
    ));
    assert_eq!(sbox_hits.items[0].value_display.as_ref(), "bytes[4] @ +1");

    // Static EncodedValue::Array byte array `deadbeef` matched by ConstantQuery::Bytes.
    let static_needle = parse_hex_bytes("0xde, 0xad, 0xbe, 0xef").unwrap();
    let static_hits = cidx.search(
        &program,
        &ConstantQuery::Bytes(static_needle),
        None,
        20,
        None,
    );
    assert_eq!(static_hits.total, 1);
    assert!(matches!(
        &static_hits.items[0].kind,
        ConstantMatchKind::ArrayData {
            method: None,
            member_descriptor,
            at: None,
            byte_offset: 0,
        } if member_descriptor.contains("->MAGIC_BYTES:[B")
    ));
}

// ---------------------------------------------------------------------------
// Tests: find_calls
// ---------------------------------------------------------------------------

#[test]
fn find_calls_matches_defined_and_external_methods_globs_filters_pagination_and_cancel() {
    let bytes = load_fixture_bytes("java-invoke.dex");
    let (program, _) = build_program_from_dex_bytes("java-invoke.dex", &bytes);
    let cancel = AtomicBool::new(false);

    // 1. External JDK method: java.lang.Object.<init>()V using dotted Java name.
    let obj_init = find_calls(
        &program,
        &CallQuery {
            class_pattern: Some("java.lang.Object".to_owned()),
            method_pattern: Some("<init>".to_owned()),
            proto_pattern: Some("()V".to_owned()),
        },
        None,
        50,
        None,
        &cancel,
    );
    assert!(!obj_init.cancelled);
    assert!(!obj_init.truncated);
    assert_eq!(obj_init.matched_targets, 1);
    assert!(obj_init.total >= 2);
    assert!(obj_init.items.iter().all(|m| m.callee_descriptor.as_ref()
        == "Ljava/lang/Object;-><init>()V"
        && m.kind == InvokeKind::Direct));

    // 2. External JDK method via glob: String.len*
    let str_len = find_calls(
        &program,
        &CallQuery {
            class_pattern: Some("*String*".to_owned()),
            method_pattern: Some("len*".to_owned()),
            proto_pattern: None,
        },
        None,
        50,
        None,
        &cancel,
    );
    assert!(str_len.total >= 1);
    assert!(
        str_len
            .items
            .iter()
            .any(|m| m.callee_descriptor.as_ref() == "Ljava/lang/String;->length()I")
    );

    // 3. Defined app methods via glob on DEX descriptor.
    let app_calls = find_calls(
        &program,
        &CallQuery {
            class_pattern: Some("Lfx/java/invoke/*".to_owned()),
            method_pattern: None,
            proto_pattern: None,
        },
        None,
        0,
        None,
        &cancel,
    );
    assert!(app_calls.matched_targets >= 5);
    assert!(app_calls.total >= 5);

    // 4. Pagination over app_calls with limit = 3.
    let mut paged_all = Vec::new();
    let mut cursor: Option<String> = None;
    loop {
        let page = find_calls(
            &program,
            &CallQuery {
                class_pattern: Some("Lfx/java/invoke/*".to_owned()),
                method_pattern: None,
                proto_pattern: None,
            },
            None,
            3,
            cursor.as_deref(),
            &cancel,
        );
        assert_eq!(page.total, app_calls.total);
        paged_all.extend(page.items);
        cursor = page.next_cursor;
        if cursor.is_none() {
            break;
        }
    }
    assert_eq!(paged_all, app_calls.items);

    // 5. allowed_caller_class filtering.
    let base_cid = program
        .classes()
        .find(|c| program.symbols().type_desc(c.ty) == "Lfx/java/invoke/Invoke$Base;")
        .unwrap()
        .id;
    let only_base = |cid: ClassId| cid == base_cid;
    let filtered = find_calls(
        &program,
        &CallQuery {
            class_pattern: Some("java.lang.Object".to_owned()),
            method_pattern: Some("<init>".to_owned()),
            proto_pattern: None,
        },
        Some(&only_base),
        50,
        None,
        &cancel,
    );
    assert!(filtered.total >= 1);
    assert!(filtered.total < obj_init.total);
    assert!(filtered.items.iter().all(|m| m.caller_class == base_cid));

    // 6. Cooperative cancellation.
    let cancelled_flag = AtomicBool::new(true);
    let cancelled_res = find_calls(
        &program,
        &CallQuery {
            class_pattern: Some("java.lang.Object".to_owned()),
            method_pattern: None,
            proto_pattern: None,
        },
        None,
        50,
        None,
        &cancelled_flag,
    );
    assert!(cancelled_res.cancelled);
    assert!(cancelled_res.items.is_empty());
}

// ---------------------------------------------------------------------------
// Tests: find_call_path
// ---------------------------------------------------------------------------

#[test]
fn find_call_path_covers_zero_hop_shortest_multi_hop_cycles_bounds_filter_and_cancel() {
    // Build a synthetic call graph across distinct classes:
    //   Class A: a() -> calls C.c() AND B.b()
    //   Class B: b() -> calls E.e()
    //   Class C: c() -> calls D.d()
    //   Class E: e() -> calls D.d()
    //   Class D: d() -> calls external Ljavax/crypto/Cipher;->doFinal()V
    //   Class Loop1: l1() -> calls Loop2.l2()
    //   Class Loop2: l2() -> calls Loop1.l1()
    //   Class Iso: iso() -> return-void (unreachable)
    //
    // Paths from A.a to D.d:
    //   - 2-hop: A.a -> C.c -> D.d
    //   - 3-hop: A.a -> B.b -> E.e -> D.d
    // Path from A.a to Cipher.doFinal:
    //   - 3-hop: A.a -> C.c -> D.d -> Cipher.doFinal
    let classes = vec![
        SynthClass {
            desc: "Lcom/g/A;",
            super_desc: "Ljava/lang/Object;",
            static_fields: vec![],
            methods: vec![SynthMethod {
                name: "a",
                registers: 0,
                ins: 0,
                outs: 0,
                code: vec![],
            }],
        },
        SynthClass {
            desc: "Lcom/g/B;",
            super_desc: "Ljava/lang/Object;",
            static_fields: vec![],
            methods: vec![SynthMethod {
                name: "b",
                registers: 0,
                ins: 0,
                outs: 0,
                code: vec![],
            }],
        },
        SynthClass {
            desc: "Lcom/g/C;",
            super_desc: "Ljava/lang/Object;",
            static_fields: vec![],
            methods: vec![SynthMethod {
                name: "c",
                registers: 0,
                ins: 0,
                outs: 0,
                code: vec![],
            }],
        },
        SynthClass {
            desc: "Lcom/g/D;",
            super_desc: "Ljava/lang/Object;",
            static_fields: vec![],
            methods: vec![SynthMethod {
                name: "d",
                registers: 0,
                ins: 0,
                outs: 0,
                code: vec![],
            }],
        },
        SynthClass {
            desc: "Lcom/g/E;",
            super_desc: "Ljava/lang/Object;",
            static_fields: vec![],
            methods: vec![SynthMethod {
                name: "e",
                registers: 0,
                ins: 0,
                outs: 0,
                code: vec![],
            }],
        },
        SynthClass {
            desc: "Lcom/g/Loop1;",
            super_desc: "Ljava/lang/Object;",
            static_fields: vec![],
            methods: vec![SynthMethod {
                name: "l1",
                registers: 0,
                ins: 0,
                outs: 0,
                code: vec![],
            }],
        },
        SynthClass {
            desc: "Lcom/g/Loop2;",
            super_desc: "Ljava/lang/Object;",
            static_fields: vec![],
            methods: vec![SynthMethod {
                name: "l2",
                registers: 0,
                ins: 0,
                outs: 0,
                code: vec![],
            }],
        },
        SynthClass {
            desc: "Lcom/g/Iso;",
            super_desc: "Ljava/lang/Object;",
            static_fields: vec![],
            methods: vec![SynthMethod {
                name: "iso",
                registers: 0,
                ins: 0,
                outs: 0,
                code: vec![],
            }],
        },
    ];

    let dex_bytes = build_synth_dex(&classes, &[("Ljavax/crypto/Cipher;", "doFinal")], |midx| {
        let mut a_code = Vec::new();
        a_code.extend_from_slice(&emit_invoke_static(midx("Lcom/g/B;", "b")));
        a_code.extend_from_slice(&emit_invoke_static(midx("Lcom/g/C;", "c")));
        a_code.push(0x000e);

        let mut b_code = Vec::new();
        b_code.extend_from_slice(&emit_invoke_static(midx("Lcom/g/E;", "e")));
        b_code.push(0x000e);

        let mut c_code = Vec::new();
        c_code.extend_from_slice(&emit_invoke_static(midx("Lcom/g/D;", "d")));
        c_code.push(0x000e);

        let mut d_code = Vec::new();
        d_code.extend_from_slice(&emit_invoke_static(midx(
            "Ljavax/crypto/Cipher;",
            "doFinal",
        )));
        d_code.push(0x000e);

        let mut e_code = Vec::new();
        e_code.extend_from_slice(&emit_invoke_static(midx("Lcom/g/D;", "d")));
        e_code.push(0x000e);

        let mut l1_code = Vec::new();
        l1_code.extend_from_slice(&emit_invoke_static(midx("Lcom/g/Loop2;", "l2")));
        l1_code.push(0x000e);

        let mut l2_code = Vec::new();
        l2_code.extend_from_slice(&emit_invoke_static(midx("Lcom/g/Loop1;", "l1")));
        l2_code.push(0x000e);

        let iso_code = vec![0x000e];

        vec![
            vec![a_code],
            vec![b_code],
            vec![c_code],
            vec![d_code],
            vec![e_code],
            vec![l1_code],
            vec![l2_code],
            vec![iso_code],
        ]
    });

    let (program, index) = build_program_from_dex_bytes("synth-graph.dex", &dex_bytes);
    let cancel = AtomicBool::new(false);

    let m_a = find_method(&program, "Lcom/g/A;", "a");
    let m_b = find_method(&program, "Lcom/g/B;", "b");
    let m_c = find_method(&program, "Lcom/g/C;", "c");
    let m_d = find_method(&program, "Lcom/g/D;", "d");
    let m_e = find_method(&program, "Lcom/g/E;", "e");
    let m_cipher = find_method(&program, "Ljavax/crypto/Cipher;", "doFinal");
    let m_l1 = find_method(&program, "Lcom/g/Loop1;", "l1");
    let m_iso = find_method(&program, "Lcom/g/Iso;", "iso");

    // 1. 0-hop: source == target.
    let zero = find_call_path(
        &index,
        &program,
        &[m_a],
        &[m_a],
        None,
        &CallPathOptions::default(),
        &cancel,
    );
    assert!(!zero.cancelled);
    assert!(!zero.truncated);
    assert_eq!(zero.paths.len(), 1);
    assert_eq!(zero.paths[0].depth, 0);
    assert!(zero.paths[0].steps.is_empty());

    // 2. 1-hop: A.a -> C.c.
    let one = find_call_path(
        &index,
        &program,
        &[m_a],
        &[m_c],
        None,
        &CallPathOptions::default(),
        &cancel,
    );
    assert_eq!(one.paths.len(), 1);
    assert_eq!(one.paths[0].depth, 1);
    assert_eq!(one.paths[0].steps[0].caller, m_a);
    assert_eq!(one.paths[0].steps[0].callee, m_c);

    // 3. Shortest path from A.a to D.d must be 2-hop (A -> C -> D), NOT 3-hop (A -> B -> E -> D).
    let shortest = find_call_path(
        &index,
        &program,
        &[m_a],
        &[m_d],
        None,
        &CallPathOptions::default(),
        &cancel,
    );
    assert!(!shortest.truncated);
    assert_eq!(shortest.paths.len(), 1);
    assert_eq!(shortest.paths[0].depth, 2);
    assert_eq!(shortest.paths[0].steps[0].callee, m_c);
    assert_eq!(shortest.paths[0].steps[1].callee, m_d);

    // 4. Multi-path (`max_paths = 2`) finds BOTH 2-hop and 3-hop paths ordered shortest-first!
    let two_paths = find_call_path(
        &index,
        &program,
        &[m_a],
        &[m_d],
        None,
        &CallPathOptions {
            max_paths: 2,
            ..CallPathOptions::default()
        },
        &cancel,
    );
    assert_eq!(two_paths.paths.len(), 2);
    assert_eq!(two_paths.paths[0].depth, 2);
    assert_eq!(two_paths.paths[1].depth, 3);
    assert_eq!(two_paths.paths[1].steps[0].callee, m_b);
    assert_eq!(two_paths.paths[1].steps[1].callee, m_e);
    assert_eq!(two_paths.paths[1].steps[2].callee, m_d);

    // 5. Path to external framework sink Cipher.doFinal (3 hops: A -> C -> D -> doFinal).
    let to_sink = find_call_path(
        &index,
        &program,
        &[m_a],
        &[m_cipher],
        None,
        &CallPathOptions::default(),
        &cancel,
    );
    assert_eq!(to_sink.paths.len(), 1);
    assert_eq!(to_sink.paths[0].depth, 3);
    assert_eq!(to_sink.paths[0].steps[2].callee, m_cipher);

    // 6. allowed_class filtering: exclude Class C -> forces path through A -> B -> E -> D!
    let class_c = program.method_def(m_c).unwrap().0.id;
    let disallow_c = |cid: ClassId| cid != class_c;
    let rerouted = find_call_path(
        &index,
        &program,
        &[m_a],
        &[m_d],
        Some(&disallow_c),
        &CallPathOptions::default(),
        &cancel,
    );
    assert_eq!(rerouted.paths.len(), 1);
    assert_eq!(rerouted.paths[0].depth, 3);
    assert_eq!(rerouted.paths[0].steps[0].callee, m_b);
    assert_eq!(rerouted.paths[0].steps[1].callee, m_e);
    assert_eq!(rerouted.paths[0].steps[2].callee, m_d);

    // 7. Unreachable target terminates cleanly with truncated == false.
    let unreach = find_call_path(
        &index,
        &program,
        &[m_a],
        &[m_iso],
        None,
        &CallPathOptions::default(),
        &cancel,
    );
    assert!(unreach.paths.is_empty());
    assert!(!unreach.truncated);
    assert!(!unreach.cancelled);

    // 8. Cycle handling: Loop1 <-> Loop2 with unreachable target Iso terminates cleanly.
    let cycle = find_call_path(
        &index,
        &program,
        &[m_l1],
        &[m_iso],
        None,
        &CallPathOptions::default(),
        &cancel,
    );
    assert!(cycle.paths.is_empty());
    assert!(!cycle.truncated);
    assert!(!cycle.cancelled);

    // 9. max_depth truncation: A -> C -> D -> Cipher.doFinal requires 3 hops; max_depth = 2 truncates.
    let depth_cut = find_call_path(
        &index,
        &program,
        &[m_a],
        &[m_cipher],
        None,
        &CallPathOptions {
            max_depth: 2,
            ..CallPathOptions::default()
        },
        &cancel,
    );
    assert!(depth_cut.paths.is_empty());
    assert!(depth_cut.truncated);

    // 10. max_visited truncation: budget of 2 nodes (only seeds A and doFinal) truncates immediately.
    let visit_cut = find_call_path(
        &index,
        &program,
        &[m_a],
        &[m_cipher],
        None,
        &CallPathOptions {
            max_visited: 2,
            ..CallPathOptions::default()
        },
        &cancel,
    );
    assert!(visit_cut.paths.is_empty());
    assert!(visit_cut.truncated);

    // 11. Cancellation token stops immediately.
    let cancelled_flag = AtomicBool::new(true);
    let cancelled_res = find_call_path(
        &index,
        &program,
        &[m_a],
        &[m_cipher],
        None,
        &CallPathOptions::default(),
        &cancelled_flag,
    );
    assert!(cancelled_res.cancelled);
    assert!(cancelled_res.paths.is_empty());
}

#[test]
fn find_call_path_with_include_overrides_bridges_interface_dispatch_on_real_fixture() {
    let bytes = load_fixture_bytes("java-interfaces.dex");
    let (program, index) = build_program_from_dex_bytes("java-interfaces.dex", &bytes);
    let cancel = AtomicBool::new(false);

    // Find an interface method that has callers AND concrete overriding implementations.
    let syms = program.symbols();
    let mut tested_override_bridge = false;

    for def in program.classes() {
        if !def.is_interface() {
            continue;
        }
        for m in &def.methods {
            let callers: Vec<MethodId> = program
                .xrefs_to_method(m.id)
                .iter()
                .filter_map(|s| s.invoke_kind().map(|_| s.method))
                .collect();
            if callers.is_empty() {
                continue;
            }
            let overrides: Vec<MethodId> = index
                .override_closure(&program, m.id)
                .into_iter()
                .filter(|&ov| ov != m.id)
                .collect();
            if overrides.is_empty() {
                continue;
            }
            // Pick an override that `caller` does NOT directly invoke without override expansion.
            let caller = callers[0];
            let direct_callees: HashSet<MethodId> = index
                .callees_of(&program, caller)
                .iter()
                .map(|&(_, c, _)| c)
                .collect();
            if let Some(&impl_method) = overrides
                .iter()
                .find(|&&ov| ov != caller && !direct_callees.contains(&ov))
            {
                let without_ov = find_call_path(
                    &index,
                    &program,
                    &[caller],
                    &[impl_method],
                    None,
                    &CallPathOptions {
                        max_depth: 1,
                        include_overrides: false,
                        ..CallPathOptions::default()
                    },
                    &cancel,
                );
                assert!(
                    without_ov.paths.is_empty(),
                    "did not expect 1-hop direct path without include_overrides"
                );

                let with_ov = find_call_path(
                    &index,
                    &program,
                    &[caller],
                    &[impl_method],
                    None,
                    &CallPathOptions {
                        max_depth: 2,
                        include_overrides: true,
                        ..CallPathOptions::default()
                    },
                    &cancel,
                );
                assert!(
                    !with_ov.paths.is_empty(),
                    "expected override-aware call path from {} to {}",
                    syms.method_descriptor(caller),
                    syms.method_descriptor(impl_method)
                );
                assert_eq!(with_ov.paths[0].depth, 1);
                tested_override_bridge = true;
                break;
            }
        }
        if tested_override_bridge {
            break;
        }
    }

    assert!(
        tested_override_bridge,
        "expected at least one interface dispatch bridge in java-interfaces.dex"
    );
}

#[test]
fn constant_index_indexes_4byte_and_8byte_array_elements_and_zero_crossing_float_epsilon() {
    // Code units:
    //  0..2: const/high16 v0, 0xbfc0 (-1.5f)
    //  2..4: const-wide/high16 v1, 0xc000 (-2.0d)
    //  4..7: fill-array-data v0, +6 -> payload at CodeUnit(10) (width=4, count=2: [0x11223344, 0xCAFEBABE])
    //  7..10: fill-array-data v0, +11 -> payload at CodeUnit(18) (width=8, count=1: [0x0102030405060708])
    //  Wait: place return-void at 10? No, payloads must be even-aligned. Let's lay out cleanly:
    //  0..2: const/high16 v0, 0xbfc0 (-1.5f)
    //  2..4: const-wide/high16 v1, 0xc000 (-2.0d)
    //  4..7: fill-array-data v0, +8 -> unit 12
    //  7..10: fill-array-data v0, +13 -> unit 20
    //  10..11: return-void
    //  11..12: nop (alignment spacer)
    //  12..20: fill-array-data-payload width=4, count=2 (4 + 4 = 8 units)
    //  20..28: fill-array-data-payload width=8, count=1 (4 + 4 = 8 units)
    let code: Vec<u16> = vec![
        0x0015, 0xbfc0, // 0: const/high16 v0, -1.5f
        0x0119, 0xc000, // 2: const-wide/high16 v1, -2.0d
        0x0026, 0x0008, 0x0000, // 4: fill-array-data v0, +8 -> unit 12
        0x0026, 0x000d, 0x0000, // 7: fill-array-data v0, +13 -> unit 20
        0x000e, // 10: return-void
        0x0000, // 11: nop
        // 12: width=4, count=2: 0x11223344, 0xCAFEBABE
        0x0300, 0x0004, 0x0002, 0x0000, 0x3344, 0x1122, 0xbabe, 0xcafe,
        // 20: width=8, count=1: 0x0102030405060708
        0x0300, 0x0008, 0x0001, 0x0000, 0x0708, 0x0506, 0x0304, 0x0102,
    ];

    let classes = vec![SynthClass {
        desc: "Lcom/test/Tables;",
        super_desc: "Ljava/lang/Object;",
        static_fields: vec![],
        methods: vec![SynthMethod {
            name: "init",
            registers: 3,
            ins: 0,
            outs: 0,
            code,
        }],
    }];
    let dex_bytes = build_synth_dex(&classes, &[], |_| Vec::new());
    let (program, _) = build_program_from_dex_bytes("synth-tables.dex", &dex_bytes);
    let cidx = ConstantIndex::build(&program);

    // 4-byte element at byte_offset +4 matched via unsigned 32-bit hex 0xCAFEBABE.
    let hit4 = cidx.search(
        &program,
        &ConstantQuery::Int {
            value: i64::from(0xCAFE_BABE_u32),
        },
        None,
        20,
        None,
    );
    assert_eq!(hit4.total, 1);
    assert!(matches!(
        &hit4.items[0].kind,
        ConstantMatchKind::ArrayData {
            method: Some(_),
            at: Some(CodeUnit(4)),
            byte_offset: 4,
            ..
        }
    ));

    // 8-byte element at byte_offset 0.
    let hit8 = cidx.search(
        &program,
        &ConstantQuery::Int {
            value: 0x0102_0304_0506_0708,
        },
        None,
        20,
        None,
    );
    assert_eq!(hit8.total, 1);
    assert!(matches!(
        &hit8.items[0].kind,
        ConstantMatchKind::ArrayData {
            method: Some(_),
            at: Some(CodeUnit(7)),
            byte_offset: 0,
            ..
        }
    ));

    // Zero-crossing Float32 epsilon query: value = 0.0, epsilon = 2.0 matches -1.5f!
    let f32_cross = cidx.search(
        &program,
        &ConstantQuery::Float32 {
            value: 0.0,
            epsilon: 2.0,
        },
        None,
        20,
        None,
    );
    assert!(f32_cross.items.iter().any(|m| matches!(
        m.kind,
        ConstantMatchKind::InsnConst {
            at: CodeUnit(0),
            ..
        }
    )));

    // Zero-crossing Float64 epsilon query: value = -1.0, epsilon = 1.5 matches -2.0d!
    let f64_cross = cidx.search(
        &program,
        &ConstantQuery::Float64 {
            value: -1.0,
            epsilon: 1.5,
        },
        None,
        20,
        None,
    );
    assert!(f64_cross.items.iter().any(|m| matches!(
        m.kind,
        ConstantMatchKind::InsnConst {
            at: CodeUnit(2),
            ..
        }
    )));
}
