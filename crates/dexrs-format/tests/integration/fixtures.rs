//! Every external fixture opens and verifies with counts that agree with
//! its header and with the `dexdump -f` oracle; every malformed fixture
//! fails without panicking.

// Tests assert on fixtures they read themselves; unwrap, indexing and panic are the intended
// failure mode here, and the counts are printed on purpose so `--nocapture` shows them.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    clippy::print_stdout
)]

use std::panic::{AssertUnwindSafe, catch_unwind};

use dexrs_format::{ClassDefItem, Dex, EncodedValue, Version, container_sections};
use dexrs_testkit::{dex_fixtures, external_fixtures, malformed_fixtures};

use super::common;
use common::{MetadataCounts, walk_metadata};

/// The six table counts read straight from the header bytes at `at`, as an
/// oracle independent of the header parser.
fn raw_header_counts(bytes: &[u8], at: usize) -> [u32; 6] {
    let u32_at = |off: usize| {
        let b = &bytes[at + off..at + off + 4];
        u32::from_le_bytes([b[0], b[1], b[2], b[3]])
    };
    [
        u32_at(0x38),
        u32_at(0x40),
        u32_at(0x48),
        u32_at(0x50),
        u32_at(0x58),
        u32_at(0x60),
    ]
}

fn open_and_verify_all_sections(name: &str, bytes: &[u8]) -> Vec<dexrs_format::VerifyStats> {
    let sections = container_sections(bytes).unwrap_or_else(|e| panic!("{name}: {e}"));
    assert!(!sections.is_empty());
    let mut all = Vec::new();
    for (i, range) in sections.iter().enumerate() {
        let dex = Dex::open_at(bytes, range.start).unwrap_or_else(|e| panic!("{name}[{i}]: {e}"));
        let stats = dex
            .verify()
            .unwrap_or_else(|e| panic!("{name}[{i}]: verify: {e}"));
        let raw = raw_header_counts(bytes, range.start);
        let counted = [
            stats.strings,
            stats.types,
            stats.protos,
            stats.fields,
            stats.methods,
            stats.class_defs,
        ];
        assert_eq!(counted, raw, "{name}[{i}]: verify counts vs raw header");
        let h = dex.header();
        let parsed = [
            h.string_ids_size,
            h.type_ids_size,
            h.proto_ids_size,
            h.field_ids_size,
            h.method_ids_size,
            h.class_defs_size,
        ];
        assert_eq!(parsed, raw, "{name}[{i}]: parsed header vs raw header");
        assert_eq!(dex.header_offset(), range.start);
        assert_eq!(h.logical_range(), *range);
        assert!(
            dex.checksum_matches(),
            "{name}[{i}]: checksum {:#010x} stored, {:#010x} computed",
            h.checksum,
            dex.compute_checksum()
        );
        assert!(
            stats.strings > 0 && stats.types > 0 && stats.class_defs > 0,
            "{name}[{i}]"
        );
        assert!(
            stats.map_items >= 8,
            "{name}[{i}]: map has only {} items",
            stats.map_items
        );
        println!(
            "{name}[{i}] v{} at {:#x}: {} strings, {} types, {} protos, {} fields, {} methods, \
             {} class_defs, {} call_site_ids, {} method_handles, {} class_data, {} encoded fields, \
             {} encoded methods, {} code items ({} units), {} tries, {} handlers, {} type lists, \
             {} debug items ({} events), {} annotation directories, {} sets, {} ref lists, \
             {} annotations, {} encoded arrays, {} values, {} call sites \
             ({} ids out of order), {} hiddenapi classes",
            dex.version(),
            range.start,
            stats.strings,
            stats.types,
            stats.protos,
            stats.fields,
            stats.methods,
            stats.class_defs,
            stats.call_site_ids,
            stats.method_handles,
            stats.class_data_items,
            stats.encoded_fields,
            stats.encoded_methods,
            stats.code_items,
            stats.insn_units,
            stats.tries,
            stats.catch_handlers,
            stats.type_lists,
            stats.debug_info_items,
            stats.debug_events,
            stats.annotations_directories,
            stats.annotation_sets,
            stats.annotation_set_ref_lists,
            stats.annotations,
            stats.encoded_arrays,
            stats.encoded_values,
            stats.call_sites,
            stats.call_site_ids_out_of_order,
            stats.hiddenapi_classes,
        );
        all.push(stats);
    }
    all
}

/// Walks every metadata item of every logical file of `bytes` through the
/// public entry points, returning the counts per logical file.
fn walk_all_sections(name: &str, bytes: &[u8]) -> Vec<MetadataCounts> {
    let sections = container_sections(bytes).unwrap_or_else(|e| panic!("{name}: {e}"));
    let mut all = Vec::new();
    for (i, range) in sections.iter().enumerate() {
        let dex = Dex::open_at(bytes, range.start).unwrap_or_else(|e| panic!("{name}[{i}]: {e}"));
        let stats = dex
            .verify()
            .unwrap_or_else(|e| panic!("{name}[{i}]: verify: {e}"));
        let counts =
            walk_metadata(&dex).unwrap_or_else(|e| panic!("{name}[{i}]: metadata walk: {e}"));
        // The walk and verify count the same things.
        assert_eq!(
            counts.annotations as u32, stats.annotations,
            "{name}[{i}]: annotations"
        );
        assert_eq!(
            counts.call_sites as u32, stats.call_sites,
            "{name}[{i}]: call sites"
        );
        assert_eq!(
            counts.method_handles as u32, stats.method_handles,
            "{name}[{i}]: method handles"
        );
        assert_eq!(
            counts.debug_items as u32, stats.debug_info_items,
            "{name}[{i}]: debug items"
        );
        assert_eq!(
            counts.debug_events as u64, stats.debug_events,
            "{name}[{i}]: debug events"
        );
        assert_eq!(
            counts.values as u64, stats.encoded_values,
            "{name}[{i}]: encoded values"
        );
        assert_eq!(stats.deeply_nested_items, 0, "{name}[{i}]");
        assert_eq!(stats.unlisted_debug_info_offs, 0, "{name}[{i}]");
        // Every item the references reach is an item of the map, and verify
        // counts each once.
        let map = dex.map_list().unwrap();
        let listed = |kind| map.find(kind).map_or(0, |item| item.size);
        assert_eq!(
            stats.annotations,
            listed(dexrs_format::MapItemType::AnnotationItem),
            "{name}[{i}]"
        );
        assert_eq!(
            stats.debug_info_items,
            listed(dexrs_format::MapItemType::DebugInfoItem),
            "{name}[{i}]"
        );
        assert_eq!(
            stats.encoded_arrays,
            listed(dexrs_format::MapItemType::EncodedArrayItem),
            "{name}[{i}]"
        );
        assert_eq!(
            stats.type_lists,
            listed(dexrs_format::MapItemType::TypeList),
            "{name}[{i}]"
        );
        println!(
            "{name}[{i}]: {} annotations ({} build, {} runtime, {} system), {} values, \
             {} static values ({} null), {} debug items, {} events, {} parameter names, \
             {} locals, {} call sites, {} extra args, {} method handles, {} hiddenapi flags",
            counts.annotations,
            counts.build,
            counts.runtime,
            counts.system,
            counts.values,
            counts.static_values,
            counts.null_static_values,
            counts.debug_items,
            counts.debug_events,
            counts.parameter_names,
            counts.locals,
            counts.call_sites,
            counts.extra_args,
            counts.method_handles,
            counts.hiddenapi_flags
        );
        all.push(counts);
    }
    all
}

#[test]
fn every_metadata_item_of_every_fixture_decodes() {
    let mut names = Vec::new();
    for f in external_fixtures().iter().chain(&dex_fixtures()) {
        let bytes = f.bytes();
        let counts = walk_all_sections(&f.name, &bytes);
        names.push(f.name.clone());
        let total: MetadataCounts = counts.iter().fold(MetadataCounts::default(), |mut a, c| {
            a.annotations += c.annotations;
            a.build += c.build;
            a.runtime += c.runtime;
            a.system += c.system;
            a.static_values += c.static_values;
            a.null_static_values += c.null_static_values;
            a.debug_items += c.debug_items;
            a.locals += c.locals;
            a.call_sites += c.call_sites;
            a.extra_args += c.extra_args;
            a.method_handles += c.method_handles;
            a
        });
        match f.name.as_str() {
            "java-annotations" => {
                // Distinct annotation items; d8 shares identical ones.
                assert!(total.runtime >= 15 && total.system > 10, "{total:?}");
                assert_eq!(total.build, 0, "d8 drops build annotations");
            }
            "smali-misc" => {
                assert!(total.build >= 2, "the only build annotations: {total:?}");
                assert!(total.runtime >= 3 && total.system >= 3, "{total:?}");
            }
            "java-statics" => {
                assert!(total.static_values >= 20, "{total:?}");
                assert!(total.null_static_values >= 1, "{total:?}");
            }
            "java-debuginfo" | "smali-debug" => {
                assert!(total.debug_items >= 5 && total.locals >= 20, "{total:?}");
            }
            "java-invokedynamic" | "smali-opcodes" => {
                assert!(
                    total.call_sites >= 2 && total.method_handles >= 1,
                    "{total:?}"
                );
            }
            "v038" => {
                assert!(
                    total.call_sites > 0 && total.method_handles > 0,
                    "{total:?}"
                );
                assert!(total.annotations > 0 && total.debug_items > 0, "{total:?}");
            }
            "v039" | "v041" => {
                assert!(total.annotations > 0 && total.debug_items > 0, "{total:?}");
            }
            _ => {}
        }
    }
    for needed in [
        "java-annotations",
        "smali-misc",
        "java-statics",
        "smali-debug",
        "v038",
    ] {
        assert!(
            names.iter().any(|n| n == needed),
            "fixture {needed} not found"
        );
    }
}

#[test]
fn call_sites_of_the_invokedynamic_fixtures_decode_every_argument_kind() {
    let mut kinds = std::collections::BTreeSet::new();
    let mut handle_kinds = std::collections::BTreeSet::new();
    for f in dex_fixtures() {
        if !matches!(f.name.as_str(), "java-invokedynamic" | "smali-opcodes") {
            continue;
        }
        let bytes = f.bytes();
        let dex = Dex::open(&bytes).unwrap();
        for (idx, _) in dex.call_site_ids().entries() {
            let site = dex.call_site(idx).unwrap();
            let handle = dex.method_handle(site.method_handle).unwrap();
            handle_kinds.insert(handle.kind.to_string());
            assert!(
                handle.kind.is_method(),
                "{}: bootstrap {:?}",
                f.name,
                handle
            );
            for value in site.extra_args() {
                let value = value.unwrap();
                kinds.insert(value.value_type());
                if let EncodedValue::MethodHandle(h) = value {
                    handle_kinds.insert(dex.method_handle(h).unwrap().kind.to_string());
                }
            }
        }
        let stats = dex.verify().unwrap();
        if f.name == "java-invokedynamic" {
            assert!(
                stats.call_site_ids_out_of_order > 0,
                "d8 points two ids at one array"
            );
        } else {
            assert_eq!(stats.call_site_ids_out_of_order, 0);
        }
    }
    // smali-opcodes carries int, long, float, double, string, type, method
    // type and method handle extra arguments.
    for kind in [
        dexrs_format::encoded::VALUE_INT,
        dexrs_format::encoded::VALUE_LONG,
        dexrs_format::encoded::VALUE_FLOAT,
        dexrs_format::encoded::VALUE_DOUBLE,
        dexrs_format::encoded::VALUE_STRING,
        dexrs_format::encoded::VALUE_TYPE,
        dexrs_format::encoded::VALUE_METHOD_TYPE,
        dexrs_format::encoded::VALUE_METHOD_HANDLE,
    ] {
        assert!(
            kinds.contains(&kind),
            "no extra argument of kind {kind:#x}: {kinds:?}"
        );
    }
    assert!(handle_kinds.contains("invoke-static"), "{handle_kinds:?}");
}

#[test]
fn every_external_fixture_opens_and_verifies() {
    let fixtures = external_fixtures();
    assert!(!fixtures.is_empty(), "no external fixtures");
    let mut versions = Vec::new();
    for f in &fixtures {
        let bytes = f.bytes();
        let stats = open_and_verify_all_sections(&f.name, &bytes);
        // The plain entry point opens the first logical file.
        let dex = Dex::open(&bytes).unwrap_or_else(|e| panic!("{}: {e}", f.name));
        assert_eq!(dex.verify().as_ref(), Ok(&stats[0]), "{}", f.name);
        versions.push(dex.version());
        if f.name == "container041" {
            assert_eq!(stats.len(), 2, "the container holds two logical files");
            assert_eq!(dex.version(), Version::V041);
        } else {
            assert_eq!(stats.len(), 1, "{}", f.name);
        }
    }
    for v in [
        Version::V035,
        Version::V037,
        Version::V038,
        Version::V039,
        Version::V041,
    ] {
        assert!(versions.contains(&v), "no fixture of version {v}");
    }
}

#[test]
fn version_038_fixture_has_call_sites_and_method_handles() {
    let f = external_fixtures()
        .into_iter()
        .find(|f| f.name == "v038")
        .expect("v038 fixture");
    let bytes = f.bytes();
    let dex = Dex::open(&bytes).unwrap();
    assert_eq!(dex.version(), Version::V038);
    assert!(!dex.call_site_ids().is_empty());
    assert!(!dex.method_handles().is_empty());
    for mh in &dex.method_handles() {
        assert!(mh.kind.is_field() || mh.kind.is_method());
    }
}

#[test]
fn built_fixtures_verify_when_present() {
    for f in dex_fixtures() {
        let bytes = f.bytes();
        open_and_verify_all_sections(&f.name, &bytes);
    }
}

#[test]
fn container_sections_cannot_be_opened_as_slices_when_they_share_data() {
    let f = external_fixtures()
        .into_iter()
        .find(|f| f.name == "container041")
        .expect("fixture");
    let bytes = f.bytes();
    let sections = container_sections(&bytes).unwrap();
    assert_eq!(sections.len(), 2);
    // The first logical file's string_ids live in the second; a slice of it
    // alone is rejected (its container_size does not fit), never a panic.
    let first = Dex::open(&bytes[sections[0].clone()]);
    assert!(
        matches!(first, Err(dexrs_format::Error::BadContainerSize { .. })),
        "{first:?}"
    );
    // The second logical file cannot be opened at offset zero of a slice,
    // because its offsets are container relative.
    let second = Dex::open(&bytes[sections[1].start..]);
    assert!(
        matches!(
            second,
            Err(dexrs_format::Error::HeaderOffsetMismatch { .. })
        ),
        "{second:?}"
    );
    // Both open over the whole container.
    let a = Dex::open_at(&bytes, sections[0].start).unwrap();
    let b = Dex::open_at(&bytes, sections[1].start).unwrap();
    assert_eq!(
        a.string_ids().offset(),
        b.string_ids().offset(),
        "the files share strings"
    );
    assert_ne!(a.class_defs().len(), b.class_defs().len());
}

#[test]
fn malformed_fixtures_fail_without_panicking() {
    let fixtures = malformed_fixtures();
    assert!(!fixtures.is_empty(), "no malformed fixtures");
    for f in fixtures {
        let bytes = f.bytes();
        let outcome = catch_unwind(AssertUnwindSafe(|| {
            let sections = container_sections(&bytes);
            let opened = Dex::open(&bytes).and_then(|d| d.verify().map(|_| ()));
            (sections.map(|_| ()), opened)
        }));
        let (sections, opened) = outcome.unwrap_or_else(|_| panic!("{}: panicked", f.name));
        match opened {
            Ok(()) => panic!("{}: opened and verified a malformed file", f.name),
            Err(e) => println!("{}: {e}", f.name),
        }
        if let Err(se) = sections {
            println!("{}: container_sections: {se}", f.name);
        }
    }
}

// ---------------------------------------------------------------------------
// dexdump -f oracle
// ---------------------------------------------------------------------------

#[derive(Debug, Default)]
struct OracleHeader {
    fields: Vec<(String, u64)>,
}

#[derive(Debug, Default)]
struct OracleMember {
    name: String,
    type_: String,
    access: u32,
    /// `(registers, ins, outs, insns_size)` when the method has code.
    code: Option<(u16, u16, u16, u32)>,
}

#[derive(Debug, Default)]
struct OracleClass {
    descriptor: String,
    access: u32,
    superclass: Option<String>,
    interfaces: Vec<String>,
    static_fields: Vec<OracleMember>,
    instance_fields: Vec<OracleMember>,
    direct_methods: Vec<OracleMember>,
    virtual_methods: Vec<OracleMember>,
}

#[derive(Debug, Default)]
struct OracleFile {
    header: OracleHeader,
    classes: Vec<OracleClass>,
}

fn quoted(s: &str) -> String {
    let s = s.trim();
    s.strip_prefix('\'')
        .and_then(|s| s.strip_suffix('\''))
        .unwrap_or(s)
        .to_string()
}

fn hex_prefix(s: &str) -> u32 {
    let s = s.trim();
    let s = s.strip_prefix("0x").unwrap_or(s);
    let digits: String = s.chars().take_while(char::is_ascii_hexdigit).collect();
    u32::from_str_radix(&digits, 16).unwrap_or_else(|_| panic!("bad hex {s:?}"))
}

fn first_number(s: &str) -> u64 {
    let digits: String = s.trim().chars().take_while(char::is_ascii_digit).collect();
    digits
        .parse()
        .unwrap_or_else(|_| panic!("bad number {s:?}"))
}

/// Splits `  key  : value` at the first colon after the key column.
fn key_value(line: &str) -> Option<(&str, &str)> {
    let (k, v) = line.split_once(':')?;
    Some((k.trim(), v))
}

fn parse_oracle(text: &str) -> Vec<OracleFile> {
    #[derive(PartialEq, Clone, Copy)]
    enum Section {
        None,
        Interfaces,
        StaticFields,
        InstanceFields,
        DirectMethods,
        VirtualMethods,
    }
    let mut files: Vec<OracleFile> = Vec::new();
    let mut in_header = false;
    let mut section = Section::None;
    for line in text.lines() {
        if line.starts_with("Opened '") {
            files.push(OracleFile::default());
            in_header = true;
            section = Section::None;
            continue;
        }
        let Some(file) = files.last_mut() else {
            continue;
        };
        if line.starts_with("Class #") {
            file.classes.push(OracleClass::default());
            in_header = false;
            section = Section::None;
            continue;
        }
        if in_header {
            if let Some((k, v)) = key_value(line)
                && (k.ends_with("_size") || k.ends_with("_off"))
            {
                file.header.fields.push((k.to_string(), first_number(v)));
            }
            continue;
        }
        let Some(class) = file.classes.last_mut() else {
            continue;
        };
        // Two-space indented lines are class-level keys or section headers.
        if line.starts_with("  ") && !line.starts_with("    ") {
            let body = &line[2..];
            if let Some(rest) = body.strip_prefix("Class descriptor") {
                class.descriptor = quoted(rest.trim_start().trim_start_matches(':'));
            } else if let Some(rest) = body.strip_prefix("Access flags") {
                class.access = hex_prefix(rest.trim_start().trim_start_matches(':'));
            } else if let Some(rest) = body.strip_prefix("Superclass") {
                let s = quoted(rest.trim_start().trim_start_matches(':'));
                class.superclass = if s.is_empty() { None } else { Some(s) };
            } else if body.starts_with("Interfaces") {
                section = Section::Interfaces;
            } else if body.starts_with("Static fields") {
                section = Section::StaticFields;
            } else if body.starts_with("Instance fields") {
                section = Section::InstanceFields;
            } else if body.starts_with("Direct methods") {
                section = Section::DirectMethods;
            } else if body.starts_with("Virtual methods") {
                section = Section::VirtualMethods;
            } else {
                section = Section::None;
            }
            continue;
        }
        if line.starts_with("    #") {
            // A new member or interface entry.
            let value = line.split_once(':').map_or("", |(_, v)| v);
            match section {
                Section::Interfaces => class.interfaces.push(quoted(value)),
                Section::StaticFields => class.static_fields.push(OracleMember::default()),
                Section::InstanceFields => class.instance_fields.push(OracleMember::default()),
                Section::DirectMethods => class.direct_methods.push(OracleMember::default()),
                Section::VirtualMethods => class.virtual_methods.push(OracleMember::default()),
                Section::None => {}
            }
            continue;
        }
        if line.starts_with("      ") && !line.starts_with("        ") {
            let member = match section {
                Section::StaticFields => class.static_fields.last_mut(),
                Section::InstanceFields => class.instance_fields.last_mut(),
                Section::DirectMethods => class.direct_methods.last_mut(),
                Section::VirtualMethods => class.virtual_methods.last_mut(),
                _ => None,
            };
            let Some(member) = member else { continue };
            let Some((k, v)) = key_value(line) else {
                continue;
            };
            match k {
                "name" => member.name = quoted(v),
                "type" => member.type_ = quoted(v),
                "access" => member.access = hex_prefix(v),
                "registers" => member.code.get_or_insert((0, 0, 0, 0)).0 = first_number(v) as u16,
                "ins" => member.code.get_or_insert((0, 0, 0, 0)).1 = first_number(v) as u16,
                "outs" => member.code.get_or_insert((0, 0, 0, 0)).2 = first_number(v) as u16,
                "insns size" => member.code.get_or_insert((0, 0, 0, 0)).3 = first_number(v) as u32,
                _ => {}
            }
        }
    }
    files
}

fn proto_string(dex: &Dex<'_>, idx: dexrs_format::ProtoIdx) -> String {
    let p = dex.proto(idx).unwrap();
    let mut s = String::from("(");
    for t in &p.params {
        s.push_str(&dex.type_desc(t).unwrap().to_string_lossy());
    }
    s.push(')');
    s.push_str(&dex.type_desc(p.return_type).unwrap().to_string_lossy());
    s
}

fn check_class_against_oracle(dex: &Dex<'_>, def: &ClassDefItem, oracle: &OracleClass, name: &str) {
    let desc = dex
        .type_desc(def.class)
        .unwrap()
        .to_string_lossy()
        .into_owned();
    assert_eq!(desc, oracle.descriptor, "{name}: class descriptor");
    let ctx = format!("{name}: {desc}");
    assert_eq!(def.access.bits(), oracle.access, "{ctx}: access flags");
    let superclass = def.superclass.is_some().then(|| {
        dex.type_desc(def.superclass)
            .unwrap()
            .to_string_lossy()
            .into_owned()
    });
    assert_eq!(superclass, oracle.superclass, "{ctx}: superclass");
    let interfaces: Vec<String> = dex
        .interfaces(def)
        .unwrap()
        .iter()
        .map(|t| dex.type_desc(t).unwrap().to_string_lossy().into_owned())
        .collect();
    assert_eq!(interfaces, oracle.interfaces, "{ctx}: interfaces");

    let data = dex.class_data(def).unwrap();
    let (sf, inf, dm, vm) = match &data {
        Some(d) => (
            d.static_fields().collect::<Result<Vec<_>, _>>().unwrap(),
            d.instance_fields().collect::<Result<Vec<_>, _>>().unwrap(),
            d.direct_methods().collect::<Result<Vec<_>, _>>().unwrap(),
            d.virtual_methods().collect::<Result<Vec<_>, _>>().unwrap(),
        ),
        None => (vec![], vec![], vec![], vec![]),
    };
    for (what, fields, expect) in [
        ("static fields", &sf, &oracle.static_fields),
        ("instance fields", &inf, &oracle.instance_fields),
    ] {
        assert_eq!(fields.len(), expect.len(), "{ctx}: number of {what}");
        for (f, o) in fields.iter().zip(expect) {
            let id = dex.field(f.field_idx).unwrap();
            assert_eq!(id.class, def.class, "{ctx}: field class");
            assert_eq!(
                dex.string(id.name).unwrap().to_string_lossy(),
                o.name,
                "{ctx}: field name"
            );
            assert_eq!(
                dex.type_desc(id.type_).unwrap().to_string_lossy(),
                o.type_,
                "{ctx}: field type"
            );
            assert_eq!(f.access.bits(), o.access, "{ctx}: field {} access", o.name);
        }
    }
    for (what, methods, expect) in [
        ("direct methods", &dm, &oracle.direct_methods),
        ("virtual methods", &vm, &oracle.virtual_methods),
    ] {
        assert_eq!(methods.len(), expect.len(), "{ctx}: number of {what}");
        for (m, o) in methods.iter().zip(expect) {
            let id = dex.method(m.method_idx).unwrap();
            assert_eq!(id.class, def.class, "{ctx}: method class");
            let mname = dex.string(id.name).unwrap().to_string_lossy().into_owned();
            assert_eq!(mname, o.name, "{ctx}: method name");
            assert_eq!(
                proto_string(dex, id.proto),
                o.type_,
                "{ctx}: {mname} prototype"
            );
            assert_eq!(m.access.bits(), o.access, "{ctx}: {mname} access");
            match (m.code_off, o.code) {
                (None, None) => {}
                (Some(off), Some((regs, ins, outs, units))) => {
                    let code = dex.code(off).unwrap();
                    assert_eq!(
                        (
                            code.registers_size,
                            code.ins_size,
                            code.outs_size,
                            code.insns_size()
                        ),
                        (regs, ins, outs, units),
                        "{ctx}: {mname} code header"
                    );
                }
                (ours, theirs) => panic!("{ctx}: {mname} code presence {ours:?} vs {theirs:?}"),
            }
        }
    }
}

#[test]
fn tables_agree_with_the_dexdump_oracle() {
    let mut checked_classes = 0usize;
    let mut checked_files = 0usize;
    for f in external_fixtures() {
        let Some(path) = f.dexdump_header_ref() else {
            continue;
        };
        let text = String::from_utf8_lossy(&std::fs::read(&path).unwrap()).into_owned();
        let oracle = parse_oracle(&text);
        let bytes = f.bytes();
        let sections = container_sections(&bytes).unwrap();
        assert_eq!(
            oracle.len(),
            sections.len(),
            "{}: logical files in oracle",
            f.name
        );
        for (i, (range, ofile)) in sections.iter().zip(&oracle).enumerate() {
            let name = format!("{}[{i}]", f.name);
            let dex = Dex::open_at(&bytes, range.start).unwrap();
            let h = dex.header();
            assert!(!ofile.header.fields.is_empty(), "{name}: oracle header");
            for (k, v) in &ofile.header.fields {
                let ours = match k.as_str() {
                    "file_size" => u64::from(h.file_size),
                    "header_size" => u64::from(h.header_size),
                    "link_size" => u64::from(h.link_size),
                    "link_off" => u64::from(h.link_off.0),
                    "string_ids_size" => u64::from(h.string_ids_size),
                    "string_ids_off" => u64::from(h.string_ids_off.0),
                    "type_ids_size" => u64::from(h.type_ids_size),
                    "type_ids_off" => u64::from(h.type_ids_off.0),
                    "proto_ids_size" => u64::from(h.proto_ids_size),
                    "proto_ids_off" => u64::from(h.proto_ids_off.0),
                    "field_ids_size" => u64::from(h.field_ids_size),
                    "field_ids_off" => u64::from(h.field_ids_off.0),
                    "method_ids_size" => u64::from(h.method_ids_size),
                    "method_ids_off" => u64::from(h.method_ids_off.0),
                    "class_defs_size" => u64::from(h.class_defs_size),
                    "class_defs_off" => u64::from(h.class_defs_off.0),
                    "data_size" => u64::from(h.data_size),
                    "data_off" => u64::from(h.data_off.0),
                    "container_size" => u64::from(h.container_size),
                    "header_off" => u64::from(h.header_offset.0),
                    other => panic!("{name}: unexpected oracle field {other}"),
                };
                assert_eq!(ours, *v, "{name}: header field {k}");
            }
            checked_files += 1;
            if ofile.classes.is_empty() {
                continue;
            }
            assert_eq!(
                ofile.classes.len(),
                dex.class_defs().len() as usize,
                "{name}: class count"
            );
            for (def, oclass) in dex.class_defs().iter().zip(&ofile.classes) {
                check_class_against_oracle(&dex, &def, oclass, &name);
                checked_classes += 1;
            }
        }
    }
    println!("checked {checked_files} logical files and {checked_classes} classes against dexdump");
    assert!(checked_files >= 8, "only {checked_files} oracle files");
    assert!(
        checked_classes >= 200,
        "only {checked_classes} oracle classes"
    );
}

#[test]
fn every_string_and_descriptor_of_every_fixture_decodes() {
    for f in external_fixtures() {
        let bytes = f.bytes();
        for range in container_sections(&bytes).unwrap() {
            let dex = Dex::open_at(&bytes, range.start).unwrap();
            for (idx, _) in dex.string_ids().entries() {
                let s = dex.string(idx).unwrap();
                let strict = s
                    .decode()
                    .unwrap_or_else(|e| panic!("{}: string {idx}: {e}", f.name));
                assert_eq!(strict, s.to_string_lossy());
                assert_eq!(strict.encode_utf16().count() as u32, s.utf16_len());
                assert_eq!(s, strict.as_str());
            }
            for (idx, _) in dex.type_ids().entries() {
                let d = dex.type_descriptor(idx).unwrap();
                assert!(!d.java_name().is_empty());
                let raw = dex.type_desc(idx).unwrap();
                assert_eq!(d.as_bytes(), raw.as_bytes());
            }
        }
    }
}
