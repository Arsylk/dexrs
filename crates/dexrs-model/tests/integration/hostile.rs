//! Structural robustness: files whose items overlap or are shared at a
//! scale no compiler writes, built with a raw writer. Bit flips of real
//! files (tests/mutation.rs) almost never make one offset into many
//! aliasing ones, so these shapes are written on purpose. Each would cost
//! memory or time that grows with the square of the file's size; the model
//! must stay within a small multiple of the file instead, recording what it
//! left out or refusing the entry. The shapes cover the hierarchy, the
//! class members, the code and its index, the call sites and method handles
//! the index files, and the system annotations the declarations view reads.
//!
//! The ceilings are on `heap_bytes` and on what was recorded. Where time is
//! the only symptom, a ceiling on time far above the fixed cost (seconds
//! against minutes) leaves room for a loaded machine.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    clippy::cast_possible_truncation,
    reason = "tests fail by panicking on the inputs they chose"
)]

use super::common;

use common::dexgen::{
    CONST_STRING, ClassDefRaw, DexWriter, INVOKE_CUSTOM, INVOKE_STATIC_HANDLE, RETURN_VOID,
    VALUE_INT, VALUE_METHOD_HANDLE, VALUE_METHOD_TYPE, VALUE_STRING, VISIBILITY_SYSTEM,
    value_array, value_index,
};
use dexrs_format::Dex;
use dexrs_model::{
    Anomaly, CallSiteIdx, CodeError, DexId, Error, MAX_DECL_TEXT, Program, Role, Subtype,
};

const PUBLIC: u32 = 0x1;
const STATIC: u32 = 0x8;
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
            ..ClassDefRaw::default()
        });
    }
    for &i in &ifaces {
        w.class_def(ClassDefRaw {
            class: i,
            access: PUBLIC | INTERFACE | ABSTRACT,
            superclass: Some(object),
            interfaces_off: 0,
            class_data_off: 0,
            ..ClassDefRaw::default()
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
            ..ClassDefRaw::default()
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
            ..ClassDefRaw::default()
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
        ..ClassDefRaw::default()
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

/// A class `LA;` whose static method `run()V` makes `calls` `invoke-custom`
/// calls of call site `called`, in a file of `sites` call site ids that all
/// share one item. The item's bootstrap handle and its extra arguments are
/// `handles` method handles to the distinct methods `LA;->t0()V`,
/// `LA;->t1()V` ...
fn call_sites(handles: usize, sites: usize, calls: usize, called: u16) -> Vec<u8> {
    let mut w = DexWriter::new();
    let object = w.type_("Ljava/lang/Object;");
    let la = w.type_("LA;");
    let name = w.string("go");
    let proto = w.proto("V", &[]);
    for i in 0..handles {
        let m = w.method("LA;", &format!("t{i}"), "V", &[]);
        w.method_handle(INVOKE_STATIC_HANDLE, m as u16);
    }
    let mut values = vec![
        value_index(VALUE_METHOD_HANDLE, 0),
        value_index(VALUE_STRING, name),
        value_index(VALUE_METHOD_TYPE, proto),
    ];
    values.extend((1..handles).map(|h| value_index(VALUE_METHOD_HANDLE, h as u32)));
    let item = w.encoded_array_item(&values);
    for _ in 0..sites {
        w.call_site_id(item);
    }
    let mut insns = Vec::with_capacity(calls * 3 + 1);
    for _ in 0..calls {
        insns.extend([INVOKE_CUSTOM, called, 0]);
    }
    insns.push(RETURN_VOID);
    let code = w.code(0, 0, 0, &insns);
    let run = w.method("LA;", "run", "V", &[]);
    let data = w.class_data(&[(run, PUBLIC | STATIC, code)], &[]);
    w.class_def(ClassDefRaw {
        class: la,
        access: PUBLIC,
        superclass: Some(object),
        class_data_off: data,
        ..ClassDefRaw::default()
    });
    w.finish()
}

/// `LA;->t<i>()V`.
fn target(p: &Program<'_>, i: usize) -> dexrs_model::MethodId {
    p.symbols()
        .lookup_method_desc(&format!("LA;->t{i}()V"))
        .unwrap()
}

#[test]
fn handle_targets_of_invoke_custom_are_counted_and_stored_alike() {
    // A call site naming 8 methods, called 100 times: every call is filed
    // under the call site and under each method.
    let bytes = call_sites(8, 1, 100, 0);
    let mut p = Program::new();
    p.add_dex("calls.dex", Dex::open(&bytes).unwrap(), Role::Primary)
        .unwrap();
    p.finish().unwrap();
    p.build_xrefs();
    let stats = p.xref_stats().unwrap().clone();
    assert!(!stats.truncated);
    assert_eq!((stats.sites, stats.handle_target_sites), (100, 800));
    assert_eq!(stats.call_site_sites, 100);
    assert_eq!(p.xrefs_to_call_site(DexId(0), CallSiteIdx(0)).len(), 100);
    for i in 0..8 {
        assert_eq!(p.handle_refs_to_method(target(&p, i)).len(), 100, "t{i}");
    }
}

#[test]
fn invoke_custom_fan_out_is_counted_without_visiting_each_target() {
    // 65,536 calls of a call site that names 65,535 methods: 2^32 sites from
    // a file of about 2.4 MB. Counting them one by one took seconds in a
    // release build and the count wrapped to zero in 32 bits, which kept
    // the definition with no sites and recorded nothing. Counted per
    // instruction, the definition is refused with its whole count.
    let bytes = call_sites(65_535, 1, 65_536, 0);
    let mut p = Program::new();
    let start = std::time::Instant::now();
    p.add_dex("fanout.dex", Dex::open(&bytes).unwrap(), Role::Primary)
        .unwrap();
    p.finish().unwrap();
    p.build_xrefs();
    // A second or two in a debug build; visiting each target takes minutes.
    // The ceiling leaves room for a loaded machine.
    let took = start.elapsed();
    assert!(took.as_secs() < 60, "{took:?}");
    let stats = p.xref_stats().unwrap().clone();
    assert!(stats.truncated);
    let skipped: Vec<&Anomaly> = p
        .anomalies()
        .iter()
        .filter(|a| matches!(a, Anomaly::XrefsTruncated { .. }))
        .collect();
    assert_eq!(
        skipped,
        [&Anomaly::XrefsTruncated {
            definition: 0,
            sites: 1 << 32
        }]
    );
    assert!(p.handle_refs_to_method(target(&p, 7)).is_empty());
    assert_heap_within(&p, &bytes, 16);
}

#[test]
fn call_sites_sharing_one_item_cost_it_once() {
    // 4,000 call site ids share one item naming 4,000 methods: sixteen
    // million handle targets from a file of about 160 KB when each id keeps
    // its own copy.
    const N: usize = 4000;
    let bytes = call_sites(N, N, 1, (N - 1) as u16);
    let mut p = Program::new();
    p.add_dex("sites.dex", Dex::open(&bytes).unwrap(), Role::Primary)
        .unwrap();
    p.finish().unwrap();
    p.build_xrefs();
    let stats = p.xref_stats().unwrap().clone();
    assert!(!stats.truncated);
    assert_eq!(stats.handle_target_sites, N as u64);
    for i in [0, 1, N / 2, N - 1] {
        let sites = p.handle_refs_to_method(target(&p, i));
        assert_eq!(sites.len(), 1, "t{i}");
    }
    assert_eq!(
        p.xrefs_to_call_site(DexId(0), CallSiteIdx(N as u32 - 1))
            .len(),
        1
    );
    assert!(
        !p.anomalies()
            .iter()
            .any(|a| matches!(a, Anomaly::CallSiteTargetsTruncated { .. }))
    );
    assert_heap_within(&p, &bytes, 16);
}

#[test]
fn call_site_items_inside_one_another_are_decoded_within_the_entry_size() {
    // 3,000 call site ids, 9 bytes apart, each at an item that starts with
    // a size of 16,358 and its three required values, and whose further
    // values are the 9-byte blocks after it read as longs: every item
    // decodes the rest of the run, 4.5 million values from a file of about
    // 40 KB. The entry's items may decode one value per byte; the call
    // sites past that are left out and recorded.
    const N: usize = 3000;
    let mut w = DexWriter::new();
    w.type_("Ljava/lang/Object;");
    let block = [0xe6, 0x7f, 0x16, 0x00, 0x17, 0x00, 0x15, 0x00, 0x1e];
    let base = w.here();
    for _ in 0..N {
        w.raw(&block);
    }
    for k in 0..N {
        w.call_site_id(base + 9 * k as u32);
    }
    let bytes = w.finish();
    let dex = Dex::open(&bytes).unwrap();
    // The shape is what it claims: the first item reaches the last block.
    let first = dex.call_site(CallSiteIdx(0)).unwrap();
    assert!(first.extra_args().count() >= N);
    let mut p = Program::new();
    p.add_dex("overlap.dex", dex, Role::Primary).unwrap();
    p.finish().unwrap();
    p.build_xrefs();
    let left_out: Vec<(CallSiteIdx, u64)> = p
        .anomalies()
        .iter()
        .filter_map(|a| match a {
            Anomaly::CallSiteTargetsTruncated {
                dex,
                call_site,
                call_sites,
            } => {
                assert_eq!(*dex, DexId(0));
                Some((*call_site, *call_sites))
            }
            _ => None,
        })
        .collect();
    assert_eq!(left_out.len(), 1, "{left_out:?}");
    let (first_left_out, count) = left_out[0];
    assert!(first_left_out.0 > 0 && count > 0);
    // Every call site after the budget ran out is left out.
    assert_eq!(u64::from(first_left_out.0) + count, N as u64);
    assert!(!p.xref_stats().unwrap().truncated);
    assert_heap_within(&p, &bytes, 16);
}

/// A class `LS;` with a `Signature` annotation of `parts`, a class `LP;`
/// with an abstract method `m()V` whose `MethodParameters` names each
/// parameter `names[i]`, and the program of the file.
fn annotated(parts: &[&str], names: &[&str]) -> Vec<u8> {
    let mut w = DexWriter::new();
    let object = w.type_("Ljava/lang/Object;");
    let signature = w.type_("Ldalvik/annotation/Signature;");
    let parameters = w.type_("Ldalvik/annotation/MethodParameters;");
    let value = w.string("value");
    let names_name = w.string("names");
    let flags_name = w.string("accessFlags");
    let values: Vec<Vec<u8>> = parts
        .iter()
        .map(|part| value_index(VALUE_STRING, w.string(part)))
        .collect();
    let annotation = w.annotation(
        VISIBILITY_SYSTEM,
        signature,
        &[(value, value_array(&values))],
    );
    let class_set = w.annotation_set(&[annotation]);
    let ls_dir = w.annotations_directory(class_set, &[]);
    let names_values: Vec<Vec<u8>> = names
        .iter()
        .map(|n| value_index(VALUE_STRING, w.string(n)))
        .collect();
    let flags: Vec<Vec<u8>> = names.iter().map(|_| value_index(VALUE_INT, 0)).collect();
    let annotation = w.annotation(
        VISIBILITY_SYSTEM,
        parameters,
        &[
            (flags_name, value_array(&flags)),
            (names_name, value_array(&names_values)),
        ],
    );
    let method_set = w.annotation_set(&[annotation]);
    let m = w.method("LP;", "m", "V", &[]);
    let lp_dir = w.annotations_directory(0, &[(m, method_set)]);
    let lp_data = w.class_data(&[], &[(m, PUBLIC | ABSTRACT, 0)]);
    let ls = w.type_("LS;");
    let lp = w.type_("LP;");
    w.class_def(ClassDefRaw {
        class: ls,
        access: PUBLIC,
        superclass: Some(object),
        annotations_off: ls_dir,
        ..ClassDefRaw::default()
    });
    w.class_def(ClassDefRaw {
        class: lp,
        access: PUBLIC | ABSTRACT,
        superclass: Some(object),
        class_data_off: lp_data,
        annotations_off: lp_dir,
        ..ClassDefRaw::default()
    });
    w.finish()
}

/// Parameter names as the declarations view gives them.
type Names = Option<Vec<Option<Box<str>>>>;

/// The signature of `LS;` and the parameter names of `LP;->m()V` that the
/// declarations view gives for the file `annotated` writes.
fn declared(bytes: &[u8]) -> (Option<Box<str>>, Names) {
    let mut p = Program::new();
    p.add_dex("decl.dex", Dex::open(bytes).unwrap(), Role::Primary)
        .unwrap();
    p.finish().unwrap();
    let s = p.symbols();
    let class = p.class_decl(s.lookup_type("LS;").unwrap()).unwrap();
    let m = s.lookup_method_desc("LP;->m()V").unwrap();
    let params = p
        .method_decl(m)
        .unwrap()
        .parameters
        .map(|ps| ps.iter().map(|x| x.name.clone()).collect());
    (class.signature, params)
}

#[test]
fn declarations_copy_bounded_text_whatever_the_annotations_repeat() {
    // Parts are joined and names copied as they are.
    let (signature, params) = declared(&annotated(
        &["Ljava/util/List<", "TT;", ">;"],
        &["first", "second"],
    ));
    assert_eq!(signature.as_deref(), Some("Ljava/util/List<TT;>;"));
    assert_eq!(
        params,
        Some(vec![Some("first".into()), Some("second".into())])
    );
    // A signature as long as a class file allows is kept; one byte more is
    // malformed.
    let longest = "a".repeat(MAX_DECL_TEXT);
    let (signature, _) = declared(&annotated(&[&longest], &[]));
    assert_eq!(signature.map(|s| s.len()), Some(MAX_DECL_TEXT));
    let (signature, _) = declared(&annotated(&[&longest, "b"], &[]));
    assert_eq!(signature, None);
    // 4,000 parts, and 1,000 parameter names, that all name one string of
    // 100,000 bytes: 400 MB and 100 MB of text from a file of about 130 KB.
    // Both are left out instead of being copied.
    let long = "x".repeat(100_000);
    let parts = vec![long.as_str(); 4000];
    let names = vec![long.as_str(); 1000];
    let bytes = annotated(&parts, &names);
    assert!(bytes.len() < 150_000);
    let start = std::time::Instant::now();
    let (signature, params) = declared(&bytes);
    let took = start.elapsed();
    assert_eq!(signature, None);
    assert_eq!(params, None);
    // Milliseconds; copying the text takes seconds in a debug build.
    assert!(took.as_secs() < 30, "{took:?}");
}

#[test]
fn every_field_of_a_large_class_is_described_in_one_pass() {
    // A class of 20,000 static int fields, each with a static value: asked
    // field by field, each field's value is found by decoding the ones
    // before it, 200 million values in all; field_decls decodes them once.
    const N: u32 = 20_000;
    let mut w = DexWriter::new();
    let object = w.type_("Ljava/lang/Object;");
    let fields: Vec<u32> = (0..N)
        .map(|i| w.field("LF;", &format!("f{i:05}"), "I"))
        .collect();
    // Four bytes each: an int is sign-extended from its bytes.
    let values: Vec<Vec<u8>> = (0..N)
        .map(|i| {
            let mut v = vec![(3 << 5) | VALUE_INT];
            v.extend(i.to_le_bytes());
            v
        })
        .collect();
    let statics_off = w.encoded_array_item(&values);
    let statics: Vec<(u32, u32)> = (0..N as usize)
        .map(|i| (if i == 0 { fields[0] } else { 1 }, PUBLIC | STATIC | 0x10))
        .collect();
    let data = w.class_data_with_fields(&statics, &[], &[]);
    let class = w.type_("LF;");
    w.class_def(ClassDefRaw {
        class,
        access: PUBLIC,
        superclass: Some(object),
        class_data_off: data,
        static_values_off: statics_off,
        ..ClassDefRaw::default()
    });
    let bytes = w.finish();
    let mut p = Program::new();
    p.add_dex("fields.dex", Dex::open(&bytes).unwrap(), Role::Primary)
        .unwrap();
    p.finish().unwrap();
    let ty = p.symbols().lookup_type("LF;").unwrap();
    let start = std::time::Instant::now();
    let decls = p.field_decls(ty).unwrap();
    // Milliseconds; field by field takes tens of seconds in a debug build.
    let took = start.elapsed();
    assert!(took.as_secs() < 10, "{took:?}");
    assert_eq!(decls.len(), N as usize);
    for (i, d) in decls.iter().enumerate() {
        assert_eq!(d.constant, Some(dexrs_model::ProgramValue::Int(i as i32)));
    }
    let def = p.class(ty).unwrap();
    for i in [0, 1, N as usize / 2, N as usize - 1] {
        let one = p.field_decl(def.fields[i].id).unwrap();
        assert_eq!(one, decls[i]);
    }
    assert!(p.method_decls(ty).unwrap().is_empty());
}
