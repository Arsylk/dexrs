//! Structural robustness: files whose items overlap or are shared at a
//! scale no compiler writes, built with a raw writer. Bit flips of real
//! files (tests/mutation.rs) almost never make one offset into many
//! aliasing ones, so these shapes are written on purpose. Each would cost
//! memory or time that grows with the square of the file's size; the model
//! must stay within a small multiple of the file instead, recording what it
//! left out or refusing the entry.
//!
//! The ceilings are on `heap_bytes` and on what was recorded, not on time,
//! because the machine that runs the tests may be loaded.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    clippy::cast_possible_truncation,
    reason = "tests fail by panicking on the inputs they chose"
)]

mod common;

use common::dexgen::{CONST_STRING, ClassDefRaw, DexWriter, RETURN_VOID};
use dexrs_format::Dex;
use dexrs_model::{Anomaly, CodeError, Error, Program, Role, Subtype};

const PUBLIC: u32 = 0x1;
const ABSTRACT: u32 = 0x400;
const INTERFACE: u32 = 0x200;

/// `const-string v0, string@idx`.
fn const_string(idx: u32) -> [u16; 2] {
    [CONST_STRING, idx as u16]
}

/// The heap of `p` against a ceiling of `times` the file's size.
fn assert_heap_within(p: &Program<'_>, file: &[u8], times: usize) {
    let heap = p.heap_bytes();
    assert!(
        heap <= times * file.len(),
        "{heap} heap bytes for a file of {} bytes",
        file.len()
    );
}

#[test]
fn a_shared_interface_list_costs_once() {
    // 2,000 classes share one list of 2,000 interfaces: four million class
    // and interface pairs from a file of about 140 KB, which verify accepts.
    const N: usize = 2000;
    let mut w = DexWriter::new();
    let object = w.type_("Ljava/lang/Object;");
    let ifaces: Vec<u32> = (0..N).map(|i| w.type_(&format!("LI{i:04};"))).collect();
    let list = w.type_list(&ifaces);
    for i in 0..N {
        let class = w.type_(&format!("LC{i:04};"));
        w.class_def(ClassDefRaw {
            class,
            access: PUBLIC,
            superclass: Some(object),
            interfaces_off: list,
            class_data_off: 0,
        });
    }
    for &i in &ifaces {
        w.class_def(ClassDefRaw {
            class: i,
            access: PUBLIC | INTERFACE | ABSTRACT,
            superclass: Some(object),
            interfaces_off: 0,
            class_data_off: 0,
        });
    }
    let bytes = w.finish();
    let mut p = Program::new();
    p.add_dex("shared.dex", Dex::open(&bytes).unwrap(), Role::Primary)
        .unwrap();
    p.finish().unwrap();
    p.build_xrefs();
    let s = p.symbols();
    let t = |d: &str| s.lookup_type(d).unwrap();
    // Every class still implements every interface.
    for (c, i) in [
        ("LC0000;", "LI0000;"),
        ("LC1999;", "LI1999;"),
        ("LC1000;", "LI0007;"),
    ] {
        assert_eq!(p.is_subtype(t(c), t(i)), Subtype::Yes, "{c} {i}");
    }
    assert_eq!(p.is_subtype(t("LC1999;"), t("LC0000;")), Subtype::No);
    // The classes share one list.
    let first = p.class(t("LC0000;")).unwrap();
    let last = p.class(t("LC1999;")).unwrap();
    assert!(std::sync::Arc::ptr_eq(&first.interfaces, &last.interfaces));
    // The reverse edges stop at one per byte of the file, a whole class's
    // edges at a time, and every class left out is recorded.
    let kept = p.implementers(t("LI0000;")).len();
    assert_eq!(kept, bytes.len() / N);
    assert!(ifaces.iter().all(|&i| {
        p.implementers(t(&format!("LI{i:04};", i = i - ifaces[0])))
            .len()
            == kept
    }));
    let left_out = p
        .anomalies()
        .iter()
        .filter(|a| matches!(a, Anomaly::ImplementersTruncated { interfaces, .. } if *interfaces == N as u64))
        .count();
    assert_eq!(left_out, N - kept);
    assert_heap_within(&p, &bytes, 16);
}

/// A class `LA;` that lists `m0()V` `listings` times (or `m0()V`, `m1()V`,
/// ... when `distinct`), every listing with one code item of `strings`
/// `const-string`s of "x", and a class `LB;` with one method of one
/// `const-string` of "x".
fn shared_code(listings: usize, distinct: bool, strings: usize) -> Vec<u8> {
    let mut file = DexWriter::new();
    let object = file.type_("Ljava/lang/Object;");
    let text = file.string("x");
    let mut insns: Vec<u16> = (0..strings).flat_map(|_| const_string(text)).collect();
    insns.push(RETURN_VOID);
    let big = file.code(1, 1, 0, &insns);
    let small = file.code(1, 1, 0, &[CONST_STRING, text as u16, RETURN_VOID]);
    let first = file.method("LA;", "m0", "V", &[]);
    for k in 1..listings {
        if distinct {
            file.method("LA;", &format!("m{k}"), "V", &[]);
        }
    }
    let lb_method = file.method("LB;", "n", "V", &[]);
    let virtuals: Vec<(u32, u32, u32)> = (0..listings)
        .map(|k| {
            let delta = match (k, distinct) {
                (0, _) => first,
                (_, true) => 1,
                (_, false) => 0,
            };
            (delta, PUBLIC, big)
        })
        .collect();
    let la_data = file.class_data(&[], &virtuals);
    let lb_data = file.class_data(&[], &[(lb_method, PUBLIC, small)]);
    let la = file.type_("LA;");
    let lb = file.type_("LB;");
    for (class, data) in [(la, la_data), (lb, lb_data)] {
        file.class_def(ClassDefRaw {
            class,
            access: PUBLIC,
            superclass: Some(object),
            interfaces_off: 0,
            class_data_off: data,
        });
    }
    file.finish()
}

#[test]
fn a_method_listed_many_times_with_one_code_item_is_indexed_once() {
    // The review's file: 2,100 listings of one method and one code item of
    // 32,000 const-strings, which verify accepts. Indexed per listing it
    // made 67 million sites and emptied the whole index.
    let bytes = shared_code(2100, false, 32_000);
    let mut p = Program::new();
    p.add_dex("repeats.dex", Dex::open(&bytes).unwrap(), Role::Primary)
        .unwrap();
    p.finish().unwrap();
    p.build_xrefs();
    let stats = p.xref_stats().unwrap().clone();
    assert!(!stats.truncated);
    assert_eq!(stats.methods_with_code, 2101);
    assert_eq!(stats.code_items, 2);
    let x = p.symbols().lookup_string("x").unwrap();
    assert_eq!(p.xrefs_to_string(x).len(), 32_001);
    assert_eq!(stats.sites, 32_001);
    assert_eq!(stats.instructions, 32_003);
    // One anomaly for the whole run of repeated listings.
    let repeats: Vec<u32> = p
        .anomalies()
        .iter()
        .filter_map(|a| match a {
            Anomaly::RepeatedMethod { repeats, .. } => Some(*repeats),
            _ => None,
        })
        .collect();
    assert_eq!(repeats, [2099]);
    let a = p.class(p.symbols().lookup_type("LA;").unwrap()).unwrap();
    assert_eq!(a.methods.len(), 2100);
    assert_heap_within(&p, &bytes, 16);
}

#[test]
fn a_definition_past_the_limit_is_left_out_and_later_ones_kept() {
    // 64 distinct methods share one code item of 32,000 const-strings: two
    // million sites from a file of about 70 KB, which verify accepts. They
    // pass one site per byte of the entry, so LA is left out, and LB, which
    // comes after it, is still indexed.
    let bytes = shared_code(64, true, 32_000);
    let mut p = Program::new();
    p.add_dex("shared.dex", Dex::open(&bytes).unwrap(), Role::Primary)
        .unwrap();
    p.finish().unwrap();
    p.build_xrefs();
    let stats = p.xref_stats().unwrap().clone();
    assert!(stats.truncated);
    assert_eq!(stats.skipped_definitions, 1);
    assert_eq!(stats.definitions, 1);
    let skipped: Vec<_> = p
        .anomalies()
        .iter()
        .filter(|a| matches!(a, Anomaly::XrefsTruncated { .. }))
        .collect();
    assert_eq!(
        skipped,
        [&Anomaly::XrefsTruncated {
            definition: 0,
            sites: 64 * 32_000
        }]
    );
    let x = p.symbols().lookup_string("x").unwrap();
    let sites = p.xrefs_to_string(x);
    assert_eq!(sites.len(), 1);
    let lb = p.symbols().lookup_method_desc("LB;->n()V").unwrap();
    assert_eq!(sites[0].method, lb);
    assert_heap_within(&p, &bytes, 16);
}

#[test]
fn overlapping_string_data_refuses_the_entry() {
    // 8,192 string ids at consecutive offsets inside one run of 8 KB: 33
    // million bytes of distinct suffixes from a file of about 40 KB.
    let mut w = DexWriter::new();
    let run = w.raw(&[b'a'; 8192]);
    w.raw(&[0]);
    for i in 0..8192 {
        w.string_at(run + i);
    }
    let bytes = w.finish();
    let mut p = Program::new();
    let e = p
        .add_dex("strings.dex", Dex::open(&bytes).unwrap(), Role::Primary)
        .unwrap_err();
    assert!(
        matches!(
            &e,
            Error::Oversized { what: "string bytes", limit, .. } if *limit == bytes.len() as u64
        ),
        "{e}"
    );
    assert_eq!(p.dex_count(), 0);
    // What was interned before the refusal is held to about the file's size.
    assert_heap_within(&p, &bytes, 8);
}

#[test]
fn class_data_shared_by_many_classes_refuses_the_entry() {
    // 400 classes share one class data of 10,000 listings of one method:
    // four million members from a file of about 50 KB.
    let mut w = DexWriter::new();
    let object = w.type_("Ljava/lang/Object;");
    let m = w.method("LC000;", "m", "V", &[]);
    let listings: Vec<(u32, u32, u32)> = (0..10_000)
        .map(|k| (if k == 0 { m } else { 0 }, PUBLIC | ABSTRACT, 0))
        .collect();
    let data = w.class_data(&[], &listings);
    for i in 0..400 {
        let class = w.type_(&format!("LC{i:03};"));
        w.class_def(ClassDefRaw {
            class,
            access: PUBLIC | ABSTRACT,
            superclass: Some(object),
            interfaces_off: 0,
            class_data_off: data,
        });
    }
    let bytes = w.finish();
    let mut p = Program::new();
    let e = p
        .add_dex("members.dex", Dex::open(&bytes).unwrap(), Role::Primary)
        .unwrap_err();
    assert!(
        matches!(
            &e,
            Error::Oversized {
                what: "class members",
                ..
            }
        ),
        "{e}"
    );
    assert_eq!(p.class_count(), 0);
    assert_heap_within(&p, &bytes, 8);
}

#[test]
fn a_parameter_list_shared_by_many_prototypes_refuses_the_entry() {
    // 2,000 prototypes, with distinct return types, share one list of 2,000
    // parameters: four million parameters from a file of about 70 KB. This
    // one verify accepts, but no compiler writes it.
    let mut w = DexWriter::new();
    let params: Vec<u32> = (0..2000).map(|i| w.type_(&format!("LP{i:04};"))).collect();
    let list = w.type_list(&params);
    let shorty = "L".repeat(2001);
    for i in 0..2000 {
        w.proto_raw(&shorty, &format!("LR{i:04};"), list);
    }
    let bytes = w.finish();
    let mut p = Program::new();
    let e = p
        .add_dex("protos.dex", Dex::open(&bytes).unwrap(), Role::Primary)
        .unwrap_err();
    assert!(
        matches!(
            &e,
            Error::Oversized {
                what: "parameter list entries",
                ..
            }
        ),
        "{e}"
    );
    assert_heap_within(&p, &bytes, 8);
}

#[test]
fn overlapping_code_items_are_not_decoded() {
    // 2,800 methods whose code items start 32 bytes apart, each 65,536 code
    // units long, so each one's instructions cover all the later ones:
    // 180 million code units to decode from a file of about 230 KB.
    const N: u32 = 2800;
    let mut w = DexWriter::new();
    let object = w.type_("Ljava/lang/Object;");
    let x = w.string("x");
    let methods: Vec<u32> = (0..N)
        .map(|k| w.method("LA;", &format!("m{k:04}"), "V", &[]))
        .collect();
    // Each 32-byte block is a code item header whose bytes also decode as
    // const-string, nops and a move, then four more const-strings.
    let mut block = Vec::new();
    for v in [CONST_STRING, x as u16, 0, 0] {
        block.extend(v.to_le_bytes());
    }
    block.extend(0u32.to_le_bytes());
    block.extend(0x0001_0000u32.to_le_bytes());
    for _ in 0..4 {
        for u in const_string(x) {
            block.extend(u.to_le_bytes());
        }
    }
    let mut tail = Vec::new();
    for _ in 0..65_536 / 2 {
        for u in const_string(x) {
            tail.extend(u.to_le_bytes());
        }
    }
    while w.here() % 4 != 0 {
        w.raw(&[0]);
    }
    let base = w.here();
    for _ in 0..N {
        w.raw(&block);
    }
    w.raw(&tail);
    let virtuals: Vec<(u32, u32, u32)> = (0..N)
        .map(|k| {
            let delta = if k == 0 { methods[0] } else { 1 };
            (delta, PUBLIC, base + 32 * k)
        })
        .collect();
    let data = w.class_data(&[], &virtuals);
    let a = w.type_("LA;");
    w.class_def(ClassDefRaw {
        class: a,
        access: PUBLIC,
        superclass: Some(object),
        interfaces_off: 0,
        class_data_off: data,
    });
    let bytes = w.finish();
    let dex = Dex::open(&bytes).unwrap();
    let mut p = Program::new();
    let start = std::time::Instant::now();
    p.add_dex("overlap.dex", dex.clone(), Role::Primary)
        .unwrap();
    p.finish().unwrap();
    p.build_xrefs();
    // About 0.05 s in a debug build; decoding every item takes tens of seconds. The
    // ceiling leaves room for a loaded machine.
    let took = start.elapsed();
    assert!(took.as_secs() < 10, "{took:?}");
    let stats = p.xref_stats().unwrap().clone();
    assert_eq!(stats.code_items, u64::from(N));
    assert_eq!(stats.bad_code, u64::from(N) - 1);
    let overlaps = p
        .anomalies()
        .iter()
        .filter(|a| {
            matches!(
                a,
                Anomaly::BadCode {
                    error: CodeError::Format(dexrs_format::Error::Malformed { .. }),
                    ..
                }
            )
        })
        .count();
    assert_eq!(overlaps, N as usize - 1);
    // Only the first item is decoded: its sites, and no others.
    let first = dex.code(dexrs_format::Offset(base)).unwrap();
    let want = dexrs_insn::real_insns(first.insns)
        .map(Result::unwrap)
        .filter(|i| i.opcode() == dexrs_insn::Opcode::ConstString)
        .count();
    assert_eq!(
        p.xrefs_to_string(p.symbols().lookup_string("x").unwrap())
            .len(),
        want
    );
    assert_eq!(stats.sites, want as u64);
    assert!(stats.instructions <= 65_536);
    assert_heap_within(&p, &bytes, 16);
}
