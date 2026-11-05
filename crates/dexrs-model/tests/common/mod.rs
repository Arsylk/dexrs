//! Shared helpers of the model's integration tests: loading an artifact into
//! a program, an independent count of referencing instructions made with
//! `dexrs-format` and `dexrs-insn` alone, and the `tools/refmodel` listing
//! of a program.

#![allow(
    dead_code,
    reason = "each test crate uses a different part of the helpers"
)]

pub mod classfile;
pub mod dexgen;
pub mod smali;

use std::collections::{BTreeMap, HashMap};
use std::fmt::Write as _;
use std::path::Path;

use dexrs_container::{Artifact, DexEntry};
use dexrs_format::mutf8::Utf16Units;
use dexrs_format::{Dex, FieldIdx, MethodIdx, ProtoIdx, StringIdx, TypeIdx};
use dexrs_insn::RefKind;
use dexrs_model::{Program, ProtoId, Role, Symbols, TypeId};

/// Opens an artifact, panicking with its path on failure.
pub fn open(path: &Path) -> Artifact {
    Artifact::open(path).unwrap_or_else(|e| panic!("open {}: {e}", path.display()))
}

/// The DEX entries of an artifact in load order.
pub fn entries(artifact: &Artifact) -> Vec<DexEntry<'_>> {
    artifact
        .dex_entries()
        .unwrap_or_else(|e| panic!("{}: {e}", artifact.path().display()))
}

/// A program of every entry, as primary code, before `finish`.
pub fn load<'a>(entries: &'a [DexEntry<'_>]) -> Program<'a> {
    let mut program = Program::new();
    for entry in entries {
        let dex = entry.open().unwrap_or_else(|e| panic!("{entry}: {e}"));
        program
            .add_dex_with(
                &entry.to_string(),
                dex,
                Role::Primary,
                entry.is_art_loadable(),
            )
            .unwrap_or_else(|e| panic!("{entry}: {e}"));
    }
    program
}

/// A finished program of every entry with its reverse-reference index.
pub fn build<'a>(entries: &'a [DexEntry<'_>]) -> Program<'a> {
    let mut program = load(entries);
    program.finish().unwrap();
    program.build_xrefs();
    program
}

/// What a reference names, as an independent key: the kind and the
/// symbol's descriptor bytes (an entry and an index for call sites and
/// method handles).
pub type Key = (u8, Vec<u8>);

pub const METHOD: u8 = 0;
pub const FIELD: u8 = 1;
pub const TYPE: u8 = 2;
pub const STRING: u8 = 3;
pub const PROTO: u8 = 4;
pub const CALL_SITE: u8 = 5;
pub const METHOD_HANDLE: u8 = 6;

/// Counts made by decoding every method of every class definition of every
/// entry with `dexrs-format` and `dexrs-insn`, without the model.
#[derive(Debug, Default)]
pub struct Plain {
    pub refs: HashMap<Key, u64>,
    pub instructions: u64,
    pub methods_with_code: u64,
    pub decode_errors: u64,
}

fn type_bytes(dex: &Dex<'_>, idx: TypeIdx) -> Vec<u8> {
    dex.type_desc(idx).unwrap().as_bytes().to_vec()
}

fn proto_bytes(dex: &Dex<'_>, idx: ProtoIdx) -> Vec<u8> {
    let proto = dex.proto(idx).unwrap();
    let mut out = b"(".to_vec();
    for t in &proto.params {
        out.extend_from_slice(&type_bytes(dex, t));
    }
    out.push(b')');
    out.extend_from_slice(&type_bytes(dex, proto.return_type));
    out
}

/// The descriptor bytes of method `idx` of `dex`: `Lclass;->name(params)ret`.
pub fn dex_method_key(dex: &Dex<'_>, idx: MethodIdx) -> Vec<u8> {
    let m = dex.method(idx).unwrap();
    let mut out = type_bytes(dex, m.class);
    out.extend_from_slice(b"->");
    out.extend_from_slice(dex.string(m.name).unwrap().as_bytes());
    out.extend_from_slice(&proto_bytes(dex, m.proto));
    out
}

/// The descriptor bytes of field `idx` of `dex`: `Lclass;->name:type`.
pub fn dex_field_key(dex: &Dex<'_>, idx: FieldIdx) -> Vec<u8> {
    let f = dex.field(idx).unwrap();
    let mut out = type_bytes(dex, f.class);
    out.extend_from_slice(b"->");
    out.extend_from_slice(dex.string(f.name).unwrap().as_bytes());
    out.push(b':');
    out.extend_from_slice(&type_bytes(dex, f.type_));
    out
}

/// Counts the referencing instructions of every entry.
pub fn plain_count(entries: &[DexEntry<'_>]) -> Plain {
    let mut plain = Plain::default();
    for (n, entry) in entries.iter().enumerate() {
        let dex = entry.open().unwrap();
        for def in &dex.class_defs() {
            let Some(data) = dex.class_data(&def).unwrap() else {
                continue;
            };
            for m in data.methods() {
                let Some(off) = m.unwrap().code_off else {
                    continue;
                };
                plain.methods_with_code += 1;
                let code = dex.code(off).unwrap();
                for insn in dexrs_insn::insns(code.insns) {
                    let Ok(insn) = insn else {
                        plain.decode_errors += 1;
                        break;
                    };
                    if insn.is_payload() {
                        continue;
                    }
                    plain.instructions += 1;
                    let Some((kind, raw)) = insn.index() else {
                        continue;
                    };
                    let key = match kind {
                        RefKind::Method => (METHOD, dex_method_key(&dex, MethodIdx(raw))),
                        RefKind::Field => (FIELD, dex_field_key(&dex, FieldIdx(raw))),
                        RefKind::Type => (TYPE, type_bytes(&dex, TypeIdx(raw))),
                        RefKind::String => (
                            STRING,
                            dex.string(StringIdx(raw)).unwrap().as_bytes().to_vec(),
                        ),
                        RefKind::Proto => (PROTO, proto_bytes(&dex, ProtoIdx(raw))),
                        RefKind::CallSite => (CALL_SITE, format!("{n}#{raw}").into_bytes()),
                        RefKind::MethodHandle => (METHOD_HANDLE, format!("{n}#{raw}").into_bytes()),
                        RefKind::None => unreachable!(),
                    };
                    *plain.refs.entry(key).or_default() += 1;
                    if let Some(p) = insn.proto_index() {
                        *plain
                            .refs
                            .entry((PROTO, proto_bytes(&dex, ProtoIdx(p))))
                            .or_default() += 1;
                    }
                }
            }
        }
    }
    plain
}

/// The descriptor bytes of type `t` as the model interned them.
pub fn type_key(s: &Symbols, t: TypeId) -> Vec<u8> {
    s.string_mutf8(s.type_string(t)).to_vec()
}

/// The descriptor bytes of prototype `p` as the model interned it.
pub fn proto_key(s: &Symbols, p: ProtoId) -> Vec<u8> {
    let proto = s.proto(p);
    let mut out = b"(".to_vec();
    for &t in &proto.params {
        out.extend_from_slice(&type_key(s, t));
    }
    out.push(b')');
    out.extend_from_slice(&type_key(s, proto.ret));
    out
}

/// The same counts, read from a program's reverse-reference index.
pub fn model_count(program: &Program<'_>) -> HashMap<Key, u64> {
    let s = program.symbols();
    let mut out = HashMap::new();
    let mut put = |key: Key, n: usize| {
        if n > 0 {
            assert!(out.insert(key, n as u64).is_none(), "a key twice");
        }
    };
    for m in s.method_ids() {
        let sym = s.method(m);
        let mut key = type_key(s, sym.class);
        key.extend_from_slice(b"->");
        key.extend_from_slice(s.string_mutf8(sym.name));
        key.extend_from_slice(&proto_key(s, sym.proto));
        put((METHOD, key), program.xrefs_to_method(m).len());
    }
    for f in s.field_ids() {
        let sym = s.field(f);
        let mut key = type_key(s, sym.class);
        key.extend_from_slice(b"->");
        key.extend_from_slice(s.string_mutf8(sym.name));
        key.push(b':');
        key.extend_from_slice(&type_key(s, sym.ty));
        put((FIELD, key), program.xrefs_to_field(f).len());
    }
    for t in s.type_ids() {
        put((TYPE, type_key(s, t)), program.xrefs_to_type(t).len());
    }
    for id in s.string_ids() {
        put(
            (STRING, s.string_mutf8(id).to_vec()),
            program.xrefs_to_string(id).len(),
        );
    }
    for p in s.proto_ids() {
        put((PROTO, proto_key(s, p)), program.xrefs_to_proto(p).len());
    }
    for (dex, d) in program.dexes() {
        for i in 0..d.call_site_ids().len() {
            let n = program
                .xrefs_to_call_site(dex, dexrs_model::CallSiteIdx(i))
                .len();
            put((CALL_SITE, format!("{}#{i}", dex.0).into_bytes()), n);
        }
        for i in 0..d.method_handles().len() {
            let n = program
                .xrefs_to_method_handle(dex, dexrs_model::MethodHandleIdx(i))
                .len();
            put((METHOD_HANDLE, format!("{}#{i}", dex.0).into_bytes()), n);
        }
    }
    out
}

/// Writes descriptor bytes as `tools/refmodel` does: `0x21..=0x7e` other than
/// `\` as themselves, every other byte as `\xNN`.
pub fn escape(out: &mut String, bytes: &[u8]) {
    for &b in bytes {
        if (0x21..=0x7e).contains(&b) && b != b'\\' {
            out.push(char::from(b));
        } else {
            let _ = write!(out, "\\x{b:02x}");
        }
    }
}

/// A string as `tools/refmodel` writes it: a JSON literal of the UTF-16
/// units of its MUTF-8 bytes.
pub fn json_string(out: &mut String, mutf8: &[u8]) {
    out.push('"');
    for u in Utf16Units::new(mutf8) {
        match u {
            0x22 => out.push_str("\\\""),
            0x5c => out.push_str("\\\\"),
            0x21..=0x7e => out.push(char::from(u as u8)),
            _ => {
                let _ = write!(out, "\\u{u:04x}");
            }
        }
    }
    out.push('"');
}

/// The listing `tools/refmodel` prints, made from the program model: a
/// `class` line per class definition in load order, then the `xref` lines
/// in byte order.
pub fn refmodel_listing(program: &Program<'_>) -> String {
    let s = program.symbols();
    let mut out = String::new();
    for def in program.definitions() {
        out.push_str("class ");
        escape(&mut out, &type_key(s, def.ty));
        out.push_str(" super=");
        match def.superclass {
            Some(t) => escape(&mut out, &type_key(s, t)),
            None => out.push('-'),
        }
        out.push_str(" ifaces=");
        if def.interfaces.is_empty() {
            out.push('-');
        }
        for (i, &t) in def.interfaces.iter().enumerate() {
            if i > 0 {
                out.push(',');
            }
            escape(&mut out, &type_key(s, t));
        }
        out.push('\n');
    }
    let mut lines = Vec::new();
    for m in s.method_ids() {
        let n = program.xrefs_to_method(m).len();
        if n > 0 {
            let sym = s.method(m);
            let mut line = String::from("xref method ");
            escape(&mut line, &type_key(s, sym.class));
            line.push_str("->");
            escape(&mut line, s.string_mutf8(sym.name));
            escape(&mut line, &proto_key(s, sym.proto));
            let _ = writeln!(line, " {n}");
            lines.push(line);
        }
    }
    for f in s.field_ids() {
        let n = program.xrefs_to_field(f).len();
        if n > 0 {
            let sym = s.field(f);
            let mut line = String::from("xref field ");
            escape(&mut line, &type_key(s, sym.class));
            line.push_str("->");
            escape(&mut line, s.string_mutf8(sym.name));
            line.push(':');
            escape(&mut line, &type_key(s, sym.ty));
            let _ = writeln!(line, " {n}");
            lines.push(line);
        }
    }
    for t in s.type_ids() {
        let n = program.xrefs_to_type(t).len();
        if n > 0 {
            let mut line = String::from("xref type ");
            escape(&mut line, &type_key(s, t));
            let _ = writeln!(line, " {n}");
            lines.push(line);
        }
    }
    for id in s.string_ids() {
        let n = program.xrefs_to_string(id).len();
        if n > 0 {
            let mut line = String::from("xref string ");
            json_string(&mut line, s.string_mutf8(id));
            let _ = writeln!(line, " {n}");
            lines.push(line);
        }
    }
    lines.sort_unstable_by(|a, b| a.as_bytes().cmp(b.as_bytes()));
    for line in lines {
        out.push_str(&line);
    }
    out
}

/// The differences between two listings, line by line, at most `limit` of
/// them, with the number of lines that differ.
pub fn diff_listings(expected: &str, actual: &str, limit: usize) -> (usize, Vec<String>) {
    let mut count = 0;
    let mut shown = Vec::new();
    let mut want: BTreeMap<&str, usize> = BTreeMap::new();
    for line in expected.lines() {
        *want.entry(line).or_default() += 1;
    }
    let mut have: BTreeMap<&str, usize> = BTreeMap::new();
    for line in actual.lines() {
        *have.entry(line).or_default() += 1;
    }
    for (line, &n) in &want {
        let m = have.get(line).copied().unwrap_or(0);
        if m < n {
            count += n - m;
            if shown.len() < limit {
                shown.push(format!("missing: {line}"));
            }
        }
    }
    for (line, &m) in &have {
        let n = want.get(line).copied().unwrap_or(0);
        if m > n {
            count += m - n;
            if shown.len() < limit {
                shown.push(format!("extra:   {line}"));
            }
        }
    }
    if count == 0 && expected != actual {
        // Same lines, other order.
        count = 1;
        shown.push("the lines are the same but their order differs".to_owned());
    }
    (count, shown)
}

/// A small platform class set: `Object`, `String`, `Enum`, `Record`,
/// `Runnable`, `Throwable`, `Exception`, the collection interfaces and
/// `ArrayList`, enough for the fixtures' supertypes to reach the set.
pub fn small_platform() -> dexrs_model::ClassSet {
    use dexrs_model::classset::{ClassRecord, ClassSetBuilder, MethodRecord};
    let class = |desc: &str,
                 access: u32,
                 sup: Option<&str>,
                 ifaces: &[&str],
                 methods: &[(&str, &str, u32)]| {
        ClassRecord {
            descriptor: desc.into(),
            access,
            superclass: sup.map(Into::into),
            interfaces: ifaces.iter().map(|&s| s.into()).collect(),
            methods: methods
                .iter()
                .map(|&(name, descriptor, access)| MethodRecord {
                    name: name.into(),
                    descriptor: descriptor.into(),
                    access,
                    ..MethodRecord::default()
                })
                .collect(),
            ..ClassRecord::default()
        }
    };
    let o = Some("Ljava/lang/Object;");
    let mut b = ClassSetBuilder::new();
    b.set_label("small platform");
    for record in [
        class(
            "Ljava/lang/Object;",
            0x21,
            None,
            &[],
            &[
                ("<init>", "()V", 0x1),
                ("toString", "()Ljava/lang/String;", 0x1),
                ("hashCode", "()I", 0x101),
                ("equals", "(Ljava/lang/Object;)Z", 0x1),
            ],
        ),
        class(
            "Ljava/lang/String;",
            0x31,
            o,
            &["Ljava/lang/CharSequence;"],
            &[("length", "()I", 0x1)],
        ),
        class(
            "Ljava/lang/CharSequence;",
            0x601,
            o,
            &[],
            &[("length", "()I", 0x401)],
        ),
        class(
            "Ljava/lang/Enum;",
            0x421,
            o,
            &["Ljava/lang/Comparable;"],
            &[("ordinal", "()I", 0x11)],
        ),
        class("Ljava/lang/Comparable;", 0x601, o, &[], &[]),
        class("Ljava/lang/Record;", 0x421, o, &[], &[]),
        class(
            "Ljava/lang/Runnable;",
            0x601,
            o,
            &[],
            &[("run", "()V", 0x401)],
        ),
        class(
            "Ljava/lang/Throwable;",
            0x21,
            o,
            &[],
            &[("getMessage", "()Ljava/lang/String;", 0x1)],
        ),
        class(
            "Ljava/lang/Exception;",
            0x21,
            Some("Ljava/lang/Throwable;"),
            &[],
            &[],
        ),
        class(
            "Ljava/lang/RuntimeException;",
            0x21,
            Some("Ljava/lang/Exception;"),
            &[],
            &[],
        ),
        class("Ljava/lang/Iterable;", 0x601, o, &[], &[]),
        class(
            "Ljava/util/Collection;",
            0x601,
            o,
            &["Ljava/lang/Iterable;"],
            &[("size", "()I", 0x401)],
        ),
        class(
            "Ljava/util/List;",
            0x601,
            o,
            &["Ljava/util/Collection;"],
            &[("get", "(I)Ljava/lang/Object;", 0x401)],
        ),
        class(
            "Ljava/util/ArrayList;",
            0x21,
            o,
            &["Ljava/util/List;"],
            &[
                ("<init>", "()V", 0x1),
                ("get", "(I)Ljava/lang/Object;", 0x1),
            ],
        ),
        class("Ljava/lang/annotation/Annotation;", 0x601, o, &[], &[]),
    ] {
        b.add(record).unwrap();
    }
    dexrs_model::ClassSet::from_bytes(b.build().unwrap()).unwrap()
}

/// A program of every entry, as primary code, joined to `set`, finished
/// and indexed.
pub fn build_with<'a>(entries: &'a [DexEntry<'_>], set: &'a dexrs_model::ClassSet) -> Program<'a> {
    let mut program = load(entries);
    program.set_framework(set).unwrap();
    program.finish().unwrap();
    program.build_xrefs();
    program
}
