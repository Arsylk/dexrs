//! The inputs of javacheck's `exec` (`docs/DECOMPILE.md` §13.3) the Rust side computes: the
//! constants and signature of every DEX method with code, and the fallback-tainted
//! subjects. The same extraction as `dexrs-decompile`'s oracle tests (`tests/common`), which
//! another crate's tests cannot share.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    reason = "test support over the committed fixtures"
)]

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::path::Path;

use dexrs_container::Artifact;
use dexrs_format::{Dex, EncodedValue, TypeIdx};
use dexrs_insn::{Format, Payload, RefKind, insns};
use dexrs_model::{MethodId, Program};
use dexrs_testkit::JsonValue;

fn class_name(desc: &str) -> Option<String> {
    desc.strip_prefix('L')
        .and_then(|d| d.strip_suffix(';'))
        .map(|d| d.replace('/', "."))
}

fn type_desc(dex: &Dex<'_>, idx: TypeIdx) -> String {
    dex.type_desc(idx).unwrap().to_string_lossy().into_owned()
}

/// One `methods` entry per DEX method with code: its integer constants (literal operands
/// and switch keys), char constants (for a method with a `char` parameter), string
/// constants and generic signature. The same extraction as `dexrs-testkit`'s own tests.
pub fn dex_methods(path: &Path) -> Vec<JsonValue> {
    let artifact = Artifact::open(path).unwrap();
    let entries = artifact.dex_entries().unwrap();
    let mut out = Vec::new();
    for entry in &entries {
        let dex = entry.open().unwrap();
        for def in &dex.class_defs() {
            let Some(class) = class_name(&type_desc(&dex, def.class)) else {
                continue;
            };
            let Some(data) = dex.class_data(&def).unwrap() else {
                continue;
            };
            let annotations = dex.annotations_directory(&def).unwrap();
            for m in data.methods() {
                let m = m.unwrap();
                let Some(code_off) = m.code_off else {
                    continue;
                };
                let id = dex.method(m.method_idx).unwrap();
                let name = dex.string(id.name).unwrap().to_string_lossy().into_owned();
                let proto = dex.proto(id.proto).unwrap();
                let params: Vec<String> = proto.params.iter().map(|t| type_desc(&dex, t)).collect();
                let descriptor = format!(
                    "({}){}",
                    params.concat(),
                    type_desc(&dex, proto.return_type)
                );
                let code = dex.code(code_off).unwrap();
                let mut ints: Vec<i64> = Vec::new();
                let mut strings: Vec<JsonValue> = Vec::new();
                for insn in insns(code.insns) {
                    let insn = insn.unwrap();
                    if insn.is_payload() {
                        match Payload::of(code.insns, &insn) {
                            Some(Ok(Payload::PackedSwitch(p))) => {
                                ints.extend(p.keys().map(i64::from));
                            }
                            Some(Ok(Payload::SparseSwitch(s))) => {
                                ints.extend(s.keys().map(i64::from));
                            }
                            _ => {}
                        }
                        continue;
                    }
                    if matches!(
                        insn.format(),
                        Format::F11n
                            | Format::F21s
                            | Format::F21h
                            | Format::F31i
                            | Format::F51l
                            | Format::F22b
                            | Format::F22s
                    ) {
                        ints.push(insn.literal());
                    }
                    if let Some((RefKind::String, idx)) = insn.index() {
                        let s = dex.string(dexrs_format::StringIdx(idx)).unwrap();
                        strings.push(JsonValue::String(s.utf16_units().collect()));
                    }
                }
                let mut seen = BTreeSet::new();
                ints.retain(|v| seen.insert(*v));
                let chars: Vec<JsonValue> = if params.iter().any(|p| p == "C") {
                    ints.iter()
                        .filter(|v| (0..=0xFFFF).contains(*v))
                        .map(|v| JsonValue::int(*v))
                        .collect()
                } else {
                    Vec::new()
                };
                let mut signature = None;
                if let Some(dir) = &annotations {
                    if let Some(set) = dir.method_annotation_set(m.method_idx).unwrap() {
                        if let Some(a) = set.find(&dex, "Ldalvik/annotation/Signature;").unwrap() {
                            if let Some(EncodedValue::Array(parts)) =
                                a.annotation.element(&dex, "value").unwrap()
                            {
                                let mut s = String::new();
                                for part in &parts {
                                    if let EncodedValue::String(idx) = part.unwrap() {
                                        s.push_str(&dex.string(idx).unwrap().to_string_lossy());
                                    }
                                }
                                signature = Some(s);
                            }
                        }
                    }
                }
                let mut entry = vec![
                    ("class", JsonValue::str(&class)),
                    ("name", JsonValue::str(&name)),
                    ("descriptor", JsonValue::str(&descriptor)),
                    (
                        "ints",
                        JsonValue::Array(ints.iter().map(|v| JsonValue::int(*v)).collect()),
                    ),
                    ("chars", JsonValue::Array(chars)),
                    ("strings", JsonValue::Array(strings)),
                ];
                if let Some(s) = signature {
                    entry.push(("signature", JsonValue::str(&s)));
                }
                out.push(JsonValue::object(entry));
            }
        }
    }
    out
}

/// The subjects that can reach one of `bad` (methods forced or at tier 3 or 4) through the
/// program model: every call's `possible_targets`, plus an edge from every member of a
/// class to its `<clinit>` (a method of the class, or code reading or writing one of its
/// static fields). As javacheck subjects: class, name, erased descriptor.
pub fn fallback_tainted(program: &Program<'_>, bad: &BTreeSet<MethodId>) -> Vec<JsonValue> {
    let s = program.symbols();
    // Reverse edges: callee -> callers.
    let mut callers: BTreeMap<MethodId, Vec<MethodId>> = BTreeMap::new();
    for c in program.classes() {
        let clinit = c
            .methods
            .iter()
            .map(|m| m.id)
            .find(|&m| s.get_method(m).and_then(|x| s.get_string(x.name)) == Some("<clinit>"));
        for m in &c.methods {
            for (_, target, kind) in program.callees(m.id) {
                for t in program.possible_targets(target, kind) {
                    callers.entry(t).or_default().push(m.id);
                }
            }
            if let Some(ci) = clinit {
                if ci != m.id {
                    callers.entry(ci).or_default().push(m.id);
                }
            }
        }
        // A static field is a member too: code reading or writing it reaches <clinit>.
        if let Some(ci) = clinit {
            for f in c.fields.iter().filter(|f| f.access.is_static()) {
                for site in program
                    .xrefs_to_field(f.id)
                    .iter()
                    .chain(program.handle_refs_to_field(f.id))
                {
                    if site.method != ci {
                        callers.entry(ci).or_default().push(site.method);
                    }
                }
            }
        }
    }
    let mut tainted: BTreeSet<MethodId> = bad.clone();
    let mut queue: VecDeque<MethodId> = bad.iter().copied().collect();
    while let Some(m) = queue.pop_front() {
        for &c in callers.get(&m).into_iter().flatten() {
            if tainted.insert(c) {
                queue.push_back(c);
            }
        }
    }
    tainted
        .iter()
        .filter_map(|&m| {
            let sym = s.get_method(m)?;
            let class = class_name(s.type_desc(sym.class))?;
            Some(JsonValue::object([
                ("class", JsonValue::str(&class)),
                ("name", JsonValue::str(s.get_string(sym.name)?)),
                ("descriptor", JsonValue::str(&s.proto_descriptor(sym.proto))),
            ]))
        })
        .collect()
}
