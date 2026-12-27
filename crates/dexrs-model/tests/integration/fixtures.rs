//! The program model over every fixture: its tables against the format
//! crate's verify counts, every instruction's reference against the index,
//! and the index's counts against an independent decode loop.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    clippy::print_stdout,
    reason = "tests fail by panicking on the inputs they chose"
)]

use super::common;

use std::collections::{HashMap, HashSet};

use common::{dex_field_key, dex_method_key};
use dexrs_format::{FieldIdx, MethodIdx, ProtoIdx, StringIdx, TypeIdx};
use dexrs_insn::RefKind;
use dexrs_model::{CallSiteIdx, DexId, MethodHandleIdx, Site};
use dexrs_testkit::require_fixtures;

#[test]
fn tables_and_members_match_the_verify_counts() {
    let mut files = 0;
    for fixture in require_fixtures() {
        let artifact = common::open(&fixture.path);
        let entries = common::entries(&artifact);
        let program = common::build(&entries);
        let s = program.symbols();
        let mut distinct = [
            HashSet::new(),
            HashSet::new(),
            HashSet::new(),
            HashSet::new(),
            HashSet::new(),
        ];
        // Program::new interns these two whether or not an entry names them.
        for desc in [&b"Ljava/lang/Object;"[..], b"Ljava/lang/Throwable;"] {
            distinct[0].insert(desc.to_vec());
            distinct[1].insert(desc.to_vec());
        }
        assert_eq!(
            s.lookup_type("Ljava/lang/Throwable;"),
            Some(program.throwable_type())
        );
        assert_eq!(
            s.lookup_type("Ljava/lang/Object;"),
            Some(program.object_type())
        );
        let mut code_items = 0u64;
        for (n, entry) in entries.iter().enumerate() {
            let name = format!("{}: {entry}", fixture.name);
            let dex = entry.open().unwrap();
            let stats = dex.verify().unwrap_or_else(|e| panic!("{name}: {e}"));
            let id = DexId(n as u16);
            let map = program.dex_map(id).unwrap();
            let info = program.dex_info(id).unwrap();
            assert_eq!(map.strings().len() as u32, stats.strings, "{name}: strings");
            assert_eq!(map.types().len() as u32, stats.types, "{name}: types");
            assert_eq!(map.protos().len() as u32, stats.protos, "{name}: protos");
            assert_eq!(map.fields().len() as u32, stats.fields, "{name}: fields");
            assert_eq!(map.methods().len() as u32, stats.methods, "{name}: methods");
            assert_eq!(info.class_defs, stats.class_defs, "{name}: class_defs");
            assert_eq!(&*info.name, entry.to_string(), "{name}: label");
            assert_eq!(
                info.art_loadable,
                entry.is_art_loadable(),
                "{name}: loadable"
            );
            let defs: Vec<_> = program.definitions().filter(|d| d.dex == id).collect();
            assert_eq!(defs.len() as u32, stats.class_defs, "{name}: definitions");
            let fields: usize = defs.iter().map(|d| d.fields.len()).sum();
            let methods: usize = defs.iter().map(|d| d.methods.len()).sum();
            let with_code = defs
                .iter()
                .flat_map(|d| d.methods.iter())
                .filter(|m| m.code.is_some())
                .count();
            assert_eq!(
                fields as u32, stats.encoded_fields,
                "{name}: encoded fields"
            );
            assert_eq!(
                methods as u32, stats.encoded_methods,
                "{name}: encoded methods"
            );
            assert_eq!(
                with_code as u32, stats.code_items,
                "{name}: methods with code"
            );
            code_items += u64::from(stats.code_items);
            // The global tables hold every distinct symbol of every entry.
            for (i, &sid) in map.strings().iter().enumerate() {
                let bytes = dex.string(StringIdx(i as u32)).unwrap().as_bytes().to_vec();
                assert_eq!(s.string_mutf8(sid), &bytes[..], "{name}: string {i}");
                distinct[0].insert(bytes);
            }
            for (i, &tid) in map.types().iter().enumerate() {
                let bytes = dex
                    .type_desc(TypeIdx(i as u32))
                    .unwrap()
                    .as_bytes()
                    .to_vec();
                assert_eq!(common::type_key(s, tid), bytes, "{name}: type {i}");
                distinct[1].insert(bytes);
            }
            for (i, &pid) in map.protos().iter().enumerate() {
                let p = dex.proto(ProtoIdx(i as u32)).unwrap();
                let mut bytes = b"(".to_vec();
                for t in &p.params {
                    bytes.extend_from_slice(dex.type_desc(t).unwrap().as_bytes());
                }
                bytes.push(b')');
                bytes.extend_from_slice(dex.type_desc(p.return_type).unwrap().as_bytes());
                assert_eq!(common::proto_key(s, pid), bytes, "{name}: proto {i}");
                assert_eq!(s.string_mutf8(s.proto(pid).shorty), p.shorty.as_bytes());
                distinct[2].insert(bytes);
            }
            for (i, &fid) in map.fields().iter().enumerate() {
                let key = dex_field_key(&dex, FieldIdx(i as u32));
                assert!(s.field_descriptor(fid).len() > 3);
                distinct[3].insert(key);
            }
            for (i, &mid) in map.methods().iter().enumerate() {
                let key = dex_method_key(&dex, MethodIdx(i as u32));
                assert!(!s.method_descriptor(mid).is_empty());
                distinct[4].insert(key);
            }
            files += 1;
        }
        let name = &fixture.name;
        assert_eq!(
            s.string_count(),
            distinct[0].len(),
            "{name}: distinct strings"
        );
        assert_eq!(s.type_count(), distinct[1].len(), "{name}: distinct types");
        assert_eq!(
            s.proto_count(),
            distinct[2].len(),
            "{name}: distinct protos"
        );
        assert_eq!(
            s.field_count(),
            distinct[3].len(),
            "{name}: distinct fields"
        );
        assert_eq!(
            s.method_count(),
            distinct[4].len(),
            "{name}: distinct methods"
        );
        let stats = program.xref_stats().unwrap();
        assert_eq!(stats.methods_with_code, code_items, "{name}: swept methods");
        assert!(!stats.truncated, "{name}: truncated");
        assert_eq!(stats.bad_code, 0, "{name}: bad code");
        assert_eq!(stats.bad_references, 0, "{name}: bad references");
        // Real fixtures hold no anomaly other than duplicate classes.
        for a in program.anomalies() {
            assert!(
                matches!(a, dexrs_model::Anomaly::DuplicateClass { .. }),
                "{name}: {a:?}"
            );
        }
    }
    assert!(files >= 78, "only {files} DEX files among the fixtures");
}

#[test]
fn every_reference_maps_to_a_global_id_and_is_indexed_under_it() {
    let mut checked = 0u64;
    for fixture in require_fixtures() {
        let artifact = common::open(&fixture.path);
        let entries = common::entries(&artifact);
        let program = common::build(&entries);
        let s = program.symbols();
        // Every site of the index, by what it references.
        let mut index: HashMap<(u8, u32, Site), u32> = HashMap::new();
        let mut add = |kind: u8, id: u32, sites: &[Site]| {
            for &site in sites {
                *index.entry((kind, id, site)).or_default() += 1;
            }
        };
        for m in s.method_ids() {
            add(0, m.0, program.xrefs_to_method(m));
        }
        for f in s.field_ids() {
            add(1, f.0, program.xrefs_to_field(f));
        }
        for t in s.type_ids() {
            add(2, t.0, program.xrefs_to_type(t));
        }
        for id in s.string_ids() {
            add(3, id.0, program.xrefs_to_string(id));
        }
        for p in s.proto_ids() {
            add(4, p.0, program.xrefs_to_proto(p));
        }
        for (dex, d) in program.dexes() {
            for i in 0..d.call_site_ids().len() {
                add(
                    5,
                    (u32::from(dex.0) << 24) | i,
                    program.xrefs_to_call_site(dex, CallSiteIdx(i)),
                );
            }
            for i in 0..d.method_handles().len() {
                add(
                    6,
                    (u32::from(dex.0) << 24) | i,
                    program.xrefs_to_method_handle(dex, MethodHandleIdx(i)),
                );
            }
        }
        let total: u32 = index.values().sum();
        assert_eq!(u64::from(total), program.xref_stats().unwrap().sites);
        // Decode everything again and take every reference out of it.
        for def in program.definitions() {
            let dex = program.dex(def.dex);
            let map = program.dex_map(def.dex).unwrap();
            for m in &def.methods {
                let Some(off) = m.code else { continue };
                let code = dex.code(off).unwrap();
                for insn in dexrs_insn::real_insns(code.insns) {
                    let insn = insn.unwrap();
                    let Some((kind, raw)) = insn.index() else {
                        continue;
                    };
                    let site = Site {
                        method: m.id,
                        at: insn.at(),
                        op: insn.opcode(),
                        dex: def.dex,
                    };
                    let mut keys = vec![match kind {
                        RefKind::Method => (0, map.method(MethodIdx(raw)).unwrap().0),
                        RefKind::Field => (1, map.field(FieldIdx(raw)).unwrap().0),
                        RefKind::Type => (2, map.ty(TypeIdx(raw)).unwrap().0),
                        RefKind::String => (3, map.string(StringIdx(raw)).unwrap().0),
                        RefKind::Proto => (4, map.proto(ProtoIdx(raw)).unwrap().0),
                        RefKind::CallSite => (5, (u32::from(def.dex.0) << 24) | raw),
                        RefKind::MethodHandle => (6, (u32::from(def.dex.0) << 24) | raw),
                        RefKind::None => unreachable!(),
                    }];
                    if let Some(p) = insn.proto_index() {
                        keys.push((4, map.proto(ProtoIdx(p)).unwrap().0));
                    }
                    for (kind, id) in keys {
                        let n = index.get_mut(&(kind, id, site)).unwrap_or_else(|| {
                            panic!(
                                "{}: {site:?} is not indexed under {kind}/{id}",
                                fixture.name
                            )
                        });
                        assert!(*n > 0, "{}: {site:?} indexed too rarely", fixture.name);
                        *n -= 1;
                        checked += 1;
                    }
                }
            }
        }
        let left: u32 = index.values().sum();
        assert_eq!(
            left, 0,
            "{}: the index holds sites no instruction makes",
            fixture.name
        );
    }
    assert!(checked > 15_000, "only {checked} references checked");
}

#[test]
fn xref_counts_equal_a_plain_decode_loop() {
    let mut sites = 0u64;
    for fixture in require_fixtures() {
        let artifact = common::open(&fixture.path);
        let entries = common::entries(&artifact);
        let program = common::build(&entries);
        let plain = common::plain_count(&entries);
        let model = common::model_count(&program);
        let stats = program.xref_stats().unwrap();
        let name = &fixture.name;
        assert_eq!(plain.decode_errors, 0, "{name}");
        assert_eq!(
            stats.instructions, plain.instructions,
            "{name}: instructions"
        );
        assert_eq!(
            stats.methods_with_code, plain.methods_with_code,
            "{name}: methods"
        );
        let mut missing: Vec<_> = plain
            .refs
            .iter()
            .filter(|(k, n)| model.get(*k) != Some(n))
            .map(|(k, n)| {
                format!(
                    "{} {} plain {n} model {:?}",
                    k.0,
                    String::from_utf8_lossy(&k.1),
                    model.get(k)
                )
            })
            .collect();
        missing.extend(
            model
                .iter()
                .filter(|(k, _)| !plain.refs.contains_key(*k))
                .map(|(k, n)| {
                    format!(
                        "{} {} only in the model: {n}",
                        k.0,
                        String::from_utf8_lossy(&k.1)
                    )
                }),
        );
        missing.sort();
        assert!(
            missing.is_empty(),
            "{name}: {} keys differ:\n{}",
            missing.len(),
            missing[..missing.len().min(20)].join("\n")
        );
        let total: u64 = plain.refs.values().sum();
        assert_eq!(stats.sites, total, "{name}: sites");
        assert_eq!(
            stats.method_sites
                + stats.field_reads
                + stats.field_writes
                + stats.type_sites
                + stats.string_sites
                + stats.proto_sites
                + stats.call_site_sites
                + stats.method_handle_sites,
            stats.sites,
            "{name}: the kinds add up"
        );
        sites += total;
    }
    println!("{sites} sites over every fixture");
    assert!(sites > 15_000, "only {sites} sites");
}

#[test]
fn class_definitions_mirror_the_class_defs() {
    for fixture in require_fixtures() {
        let artifact = common::open(&fixture.path);
        let entries = common::entries(&artifact);
        let program = common::build(&entries);
        let s = program.symbols();
        let mut defs = program.definitions();
        for (n, entry) in entries.iter().enumerate() {
            let dex = entry.open().unwrap();
            for (idx, item) in dex.class_defs().entries() {
                let def = defs.next().expect("a definition per class_def_item");
                let name = format!("{}: {entry} class {}", fixture.name, idx.0);
                assert_eq!(def.dex, DexId(n as u16), "{name}");
                assert_eq!(def.def_idx, idx, "{name}");
                assert_eq!(def.access, item.access, "{name}");
                assert_eq!(
                    common::type_key(s, def.ty),
                    dex.type_desc(item.class).unwrap().as_bytes(),
                    "{name}"
                );
                assert_eq!(
                    def.superclass.map(|t| common::type_key(s, t)),
                    item.superclass.is_some().then(|| dex
                        .type_desc(item.superclass)
                        .unwrap()
                        .as_bytes()
                        .to_vec()),
                    "{name}: superclass"
                );
                let ifaces: Vec<Vec<u8>> = dex
                    .interfaces(&item)
                    .unwrap()
                    .iter()
                    .map(|t| dex.type_desc(t).unwrap().as_bytes().to_vec())
                    .collect();
                let ours: Vec<Vec<u8>> = def
                    .interfaces
                    .iter()
                    .map(|&t| common::type_key(s, t))
                    .collect();
                assert_eq!(ours, ifaces, "{name}: interfaces");
                assert_eq!(
                    def.source_file.map(|t| s.string_mutf8(t).to_vec()),
                    item.source_file.is_some().then(|| dex
                        .string(item.source_file)
                        .unwrap()
                        .as_bytes()
                        .to_vec()),
                    "{name}: source file"
                );
                let data = dex.class_data(&item).unwrap();
                let members: Vec<_> = data
                    .iter()
                    .flat_map(dexrs_format::ClassData::methods)
                    .map(Result::unwrap)
                    .collect();
                assert_eq!(def.methods.len(), members.len(), "{name}: methods");
                for (i, (ours, theirs)) in def.methods.iter().zip(&members).enumerate() {
                    // The per-file identity the lifter reads the class data with.
                    assert_eq!(ours.idx, theirs.method_idx, "{name}");
                    assert_eq!(ours.index_in_class_data as usize, i, "{name}");
                    assert_eq!(ours.encoded(), *theirs, "{name}");
                    let sym = s.method(ours.id);
                    let mut key = common::type_key(s, sym.class);
                    key.extend_from_slice(b"->");
                    key.extend_from_slice(s.string_mutf8(sym.name));
                    key.extend_from_slice(&common::proto_key(s, sym.proto));
                    assert_eq!(key, dex_method_key(&dex, theirs.method_idx), "{name}");
                    assert_eq!(ours.access, theirs.access, "{name}");
                    assert_eq!(ours.code, theirs.code_off, "{name}");
                }
                let direct = data.map_or(0, |d| d.direct_methods_size() as usize);
                assert!(
                    def.methods.iter().take(direct).all(|m| m.is_direct),
                    "{name}"
                );
                assert!(
                    def.methods.iter().skip(direct).all(|m| !m.is_direct),
                    "{name}"
                );
                let fields: Vec<_> = data
                    .iter()
                    .flat_map(dexrs_format::ClassData::fields)
                    .map(Result::unwrap)
                    .collect();
                assert_eq!(def.fields.len(), fields.len(), "{name}: fields");
                let statics = data.map_or(0, |d| d.static_fields_size() as usize);
                for (i, (ours, theirs)) in def.fields.iter().zip(&fields).enumerate() {
                    assert_eq!(ours.access, theirs.access, "{name}");
                    assert_eq!(ours.is_static, i < statics, "{name}");
                    assert_eq!(ours.index_in_class_data as usize, i, "{name}");
                    let sym = s.field(ours.id);
                    let mut key = common::type_key(s, sym.class);
                    key.extend_from_slice(b"->");
                    key.extend_from_slice(s.string_mutf8(sym.name));
                    key.push(b':');
                    key.extend_from_slice(&common::type_key(s, sym.ty));
                    assert_eq!(key, dex_field_key(&dex, theirs.field_idx), "{name}");
                }
                // Every member of a winning definition is found again by id.
                if program.wins(def) {
                    for (i, m) in def.methods.iter().enumerate() {
                        let (found, at) = program.method_def(m.id).expect("declared method");
                        assert_eq!(
                            (found.ty, at),
                            (def.ty, def.method_index(m.id).unwrap()),
                            "{name}"
                        );
                        assert!(at <= i);
                    }
                    for f in &def.fields {
                        let (found, _) = program.field_def(f.id).expect("declared field");
                        assert_eq!(found.ty, def.ty, "{name}");
                    }
                    assert_eq!(program.class(def.ty).map(|d| d.id), Some(def.id), "{name}");
                }
            }
        }
        assert!(
            defs.next().is_none(),
            "{}: more definitions than class_defs",
            fixture.name
        );
        assert_eq!(
            program.classes().count() + program.definitions().filter(|d| !program.wins(d)).count(),
            program.definitions().len()
        );
    }
}
