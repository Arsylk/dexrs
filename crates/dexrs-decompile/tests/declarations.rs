//! The declarations oracle (`docs/DECOMPILE.md` §13.4): `dexrs-classfile` reads the original
//! class files of every Java fixture set and those of its final recompilation round (§13.2)
//! and compares, for every non-synthetic named class that compiled: access flags,
//! superclass, interfaces, `Signature`, its `InnerClasses` entry, `EnclosingMethod` and
//! `NestHost`; per non-synthetic field: name, descriptor, flags, `Signature`,
//! `ConstantValue`; per non-synthetic, non-bridge method: name, descriptor, flags,
//! `Signature`, `Exceptions`, `MethodParameters`, `AnnotationDefault`; runtime-visible
//! annotations and parameter annotations by type and element values; and
//! `PermittedSubclasses` only where the DEX carries `dalvik.annotation.PermittedSubclasses`.
//! On the R8 variant, the access flags of a class, its `InnerClasses` entry, a field or a
//! method that differ from the original's only by R8's widening (package-private or
//! protected in the original, public in the recompiled class and in the DEX, which R8
//! writes so even under `-keep`) are compared with the DEX's flags instead and listed under
//! a separate "R8 widening" heading, not as differences: no decompiler can recover the
//! original access from that input. A constructor dex-rs synthesised for a class the input
//! leaves without one (`docs/DECOMPILE.md` §9; the export reports its class) is left out of
//! the recompiled class's declarations.
//!
//! Acceptance: no difference on classes that compile. The test prints every difference
//! per set and variant and asserts only with `DEXRS_ORACLE_ASSERT` set, since the
//! declarations depend on passes still being written (inner classes, enums, records).

mod common;

#[allow(
    clippy::print_stdout,
    clippy::unwrap_used,
    clippy::panic,
    clippy::indexing_slicing,
    reason = "test output and failures are the test's"
)]
mod tests {
    use std::collections::{BTreeMap, BTreeSet};
    use std::path::{Path, PathBuf};

    use dexrs_classfile::{CfAnnotation, CfElementValue, ClassFile, CpValue, JvmAccess};

    use super::common::{self, oracle};

    /// Every class file under `dir`, by binary name (dotted).
    fn class_files(dir: &Path) -> BTreeMap<String, PathBuf> {
        let mut out = BTreeMap::new();
        let mut stack = vec![dir.to_path_buf()];
        while let Some(d) = stack.pop() {
            let Ok(rd) = std::fs::read_dir(&d) else {
                continue;
            };
            for e in rd.flatten() {
                let p = e.path();
                if p.is_dir() {
                    stack.push(p);
                } else if p.extension().is_some_and(|x| x == "class") {
                    let rel = p.strip_prefix(dir).unwrap().with_extension("");
                    out.insert(rel.to_string_lossy().replace('/', "."), p);
                }
            }
        }
        out
    }

    fn value(v: &CfElementValue<'_>) -> String {
        match v {
            CfElementValue::Const { tag, value, .. } => format!("{tag}:{}", cp(value)),
            CfElementValue::Enum {
                type_descriptor,
                const_name,
            } => format!("enum {type_descriptor}.{const_name}"),
            CfElementValue::Class { return_descriptor } => format!("class {return_descriptor}"),
            CfElementValue::Annotation(a) => annotation(a),
            CfElementValue::Array(items) => {
                format!(
                    "[{}]",
                    items.iter().map(value).collect::<Vec<_>>().join(",")
                )
            }
            other => format!("{other:?}"),
        }
    }

    fn cp(v: &CpValue<'_>) -> String {
        match v {
            CpValue::Integer(x) => x.to_string(),
            CpValue::Float(x) => format!("{:#x}", x.to_bits()),
            CpValue::Long(x) => x.to_string(),
            CpValue::Double(x) => format!("{:#x}", x.to_bits()),
            CpValue::String(s) => format!("{:?}", s.to_string_lossy()),
            other => format!("{other:?}"),
        }
    }

    fn annotation(a: &CfAnnotation<'_>) -> String {
        let mut elements: Vec<String> = a
            .elements
            .iter()
            .map(|e| format!("{}={}", e.name, value(&e.value)))
            .collect();
        elements.sort();
        format!("@{}({})", a.type_descriptor, elements.join(","))
    }

    fn annotations(list: Option<&[CfAnnotation<'_>]>) -> Vec<String> {
        let mut v: Vec<String> = list.unwrap_or(&[]).iter().map(annotation).collect();
        v.sort();
        v
    }

    fn opt<T: std::fmt::Display>(x: Option<T>) -> String {
        x.map_or_else(|| "-".to_owned(), |x| x.to_string())
    }

    /// Whether a class is named: its own `InnerClasses` entry, if any, has a name and an
    /// outer class.
    fn named(c: &ClassFile<'_>) -> bool {
        c.own_inner_class()
            .is_none_or(|i| i.inner_name.is_some() && i.outer_class.is_some())
    }

    /// One compared declaration item: its access flags, when it has them, and the rest of
    /// what is compared, apart, so that R8's widening of the flags alone can be told from
    /// any other difference; `shown` is the whole line as the test prints it.
    #[derive(Clone, Debug, PartialEq, Eq)]
    struct Line {
        access: Option<u16>,
        rest: String,
        shown: String,
    }

    impl Line {
        /// A line without access flags.
        fn plain(text: String) -> Self {
            Self {
                access: None,
                rest: text.clone(),
                shown: text,
            }
        }

        /// A line of access flags `access` and the rest `rest`, shown as `shown`.
        fn with_access(access: JvmAccess, rest: String, shown: String) -> Self {
            Self {
                access: Some(access.bits()),
                rest,
                shown,
            }
        }
    }

    /// The key [`describe`] gives the constructor dex-rs synthesises for a class the input
    /// leaves without one (`docs/DECOMPILE.md` §9): it takes no parameters.
    const SYNTHESISED_CTOR: &str = "method <init>()V";

    /// The access flags' visibility bits: public, private, protected.
    const VISIBILITY: u16 = 0x0007;

    /// Whether flags `orig` (the original's) and `recompiled` differ only by R8's widening,
    /// which `dex` (the variant's DEX flags of the same item) shows: the visibility alone
    /// differs, the original's is package-private or protected, and both the recompiled
    /// one's and the DEX's are public (`docs/DECOMPILE.md` §13.4).
    fn r8_widened(orig: u16, recompiled: u16, dex: u32) -> bool {
        orig & !VISIBILITY == recompiled & !VISIBILITY
            && matches!(orig & VISIBILITY, 0x0000 | 0x0004)
            && recompiled & VISIBILITY == 0x0001
            && dex & u32::from(VISIBILITY) == 0x0001
    }

    /// The access flags the variant's DEX gives one class's compared items, by the keys
    /// [`describe`] uses: `class access` (the `class_def` flags), `inner class` (the
    /// `InnerClass` annotation's flags), `field <name>` and `method <name><descriptor>`.
    type DexFlags = BTreeMap<String, u32>;

    /// The DEX flags of every class of `program`, by binary name (dotted).
    fn dex_flags(program: &dexrs_model::Program<'_>) -> BTreeMap<String, DexFlags> {
        let s = program.symbols();
        let mut out = BTreeMap::new();
        for c in program.classes() {
            let mut flags = DexFlags::new();
            flags.insert("class access".to_owned(), c.access.bits());
            if let Some(d) = program.class_decl(c.ty).filter(|d| d.nested) {
                flags.insert("inner class".to_owned(), d.access.bits());
            }
            for f in &c.fields {
                if let Some(name) = s.get_field(f.id).and_then(|x| s.get_string(x.name)) {
                    flags
                        .entry(format!("field {name}"))
                        .or_insert(f.access.bits());
                }
            }
            for m in &c.methods {
                let desc = s.method_descriptor(m.id);
                if let Some((_, name_desc)) = desc.split_once("->") {
                    flags
                        .entry(format!("method {name_desc}"))
                        .or_insert(m.access.bits());
                }
            }
            out.insert(common::binary(program, c.ty).replace('/', "."), flags);
        }
        out
    }

    /// The declaration lines of a class, one per compared item, keyed so that two classes
    /// compare line by line.
    fn describe(c: &ClassFile<'_>, permitted: bool) -> BTreeMap<String, Line> {
        let mut out = BTreeMap::new();
        out.insert(
            "class access".to_owned(),
            Line::with_access(c.access(), String::new(), c.access().to_string()),
        );
        out.insert(
            "superclass".to_owned(),
            Line::plain(opt(c.super_class().map(|s| s.name))),
        );
        out.insert(
            "interfaces".to_owned(),
            Line::plain(
                c.interfaces()
                    .iter()
                    .map(|i| i.name.to_string())
                    .collect::<Vec<_>>()
                    .join(","),
            ),
        );
        out.insert("signature".to_owned(), Line::plain(opt(c.signature())));
        out.insert(
            "inner class".to_owned(),
            c.own_inner_class().map_or_else(
                || Line::plain("-".to_owned()),
                |i| {
                    let rest = format!(
                        "{} {}",
                        opt(i.outer_class.map(|o| o.name)),
                        opt(i.inner_name)
                    );
                    let shown = format!("{rest} {}", i.access);
                    Line::with_access(i.access, rest, shown)
                },
            ),
        );
        out.insert(
            "enclosing method".to_owned(),
            Line::plain(c.enclosing_method().map_or_else(
                || "-".to_owned(),
                |e| {
                    format!(
                        "{} {}",
                        e.class.name,
                        opt(e.method.map(|m| format!("{}{}", m.name, m.descriptor)))
                    )
                },
            )),
        );
        out.insert(
            "nest host".to_owned(),
            Line::plain(opt(c.nest_host().map(|n| n.name))),
        );
        out.insert(
            "annotations".to_owned(),
            Line::plain(annotations(c.visible_annotations()).join(" ")),
        );
        if permitted {
            let mut p: Vec<String> = c
                .permitted_subclasses()
                .unwrap_or(&[])
                .iter()
                .map(|x| x.name.to_string())
                .collect();
            p.sort();
            out.insert("permitted subclasses".to_owned(), Line::plain(p.join(",")));
        }
        for f in c.fields() {
            if f.access.contains(dexrs_classfile::JvmAccess::SYNTHETIC) {
                continue;
            }
            let rest = format!(
                "sig {} const {} {}",
                opt(f.signature),
                opt(f.constant_value.as_ref().map(|k| cp(&k.value))),
                annotations(f.visible_annotations.as_deref()).join(" ")
            );
            out.insert(
                format!("field {}", f.name),
                Line::with_access(
                    f.access,
                    format!("{} {rest}", f.descriptor),
                    format!("{} {} {rest}", f.descriptor, f.access),
                ),
            );
        }
        for m in c.methods() {
            if m.access.contains(dexrs_classfile::JvmAccess::SYNTHETIC)
                || m.access.contains(dexrs_classfile::JvmAccess::BRIDGE)
            {
                continue;
            }
            let mut exceptions: Vec<String> = m
                .exceptions
                .iter()
                .flatten()
                .map(|e| e.name.to_string())
                .collect();
            exceptions.sort();
            let params = m.parameters.as_ref().map(|ps| {
                ps.iter()
                    .map(|p| format!("{} {}", opt(p.name), p.access))
                    .collect::<Vec<_>>()
                    .join(",")
            });
            let param_anns = m.visible_parameter_annotations.as_ref().map(|ps| {
                ps.iter()
                    .map(|l| annotations(Some(l)).join(" "))
                    .collect::<Vec<_>>()
                    .join("|")
            });
            let rest = format!(
                "sig {} throws {} params {} default {} {} {}",
                opt(m.signature),
                exceptions.join(","),
                opt(params),
                opt(m.annotation_default.as_ref().map(value)),
                annotations(m.visible_annotations.as_deref()).join(" "),
                opt(param_anns)
            );
            out.insert(
                format!("method {}{}", m.name, m.descriptor),
                Line::with_access(m.access, rest.clone(), format!("{} {rest}", m.access)),
            );
        }
        out
    }

    #[test]
    #[ignore = "measurement: prints the oracle's numbers and asserts them only with \
                DEXRS_ORACLE_ASSERT; run with --run-ignored (docs/TESTING.md)"]
    fn declarations() {
        let Some(inputs) = oracle::inputs("declarations") else {
            return;
        };
        let scratch = dexrs_testkit::ScratchDir::new("dexrs-declarations");
        let mut total = 0usize;
        oracle::run_all(&inputs, scratch.path(), |variant, outcomes, originals| {
            println!("== variant {} ==", variant.name);
            let (mut variant_diffs, mut variant_widened) = (0, 0);
            for o in outcomes {
                // Classes that carry a PermittedSubclasses annotation in the DEX, and on
                // the R8 variant the DEX's access flags.
                let r8 = variant.name == "r8";
                let (permitted, dex): (BTreeSet<String>, BTreeMap<String, DexFlags>) =
                    common::with_fixture(
                        &variant.dex(&o.set),
                        common::class_set(),
                        &oracle::options(),
                        |program, _| {
                            let permitted = program
                                .classes()
                                .filter(|c| {
                                    has_annotation(
                                        program,
                                        c,
                                        "Ldalvik/annotation/PermittedSubclasses;",
                                    )
                                })
                                .map(|c| common::binary(program, c.ty).replace('/', "."))
                                .collect();
                            let dex = if r8 {
                                dex_flags(program)
                            } else {
                                BTreeMap::new()
                            };
                            (permitted, dex)
                        },
                    );
                let originals = class_files(&originals[&o.set]);
                let recompiled = class_files(&o.final_classes);
                let compiled: BTreeSet<&str> =
                    o.compiled_units.iter().map(String::as_str).collect();
                let (mut compared, mut diffs, mut widened) = (0, Vec::new(), Vec::new());
                for (name, path) in &originals {
                    let outer = name.split('$').next().unwrap_or(name);
                    if !compiled.contains(outer) {
                        continue;
                    }
                    let ob = std::fs::read(path).unwrap();
                    let oc = ClassFile::parse(&ob).unwrap();
                    if oc.access().contains(dexrs_classfile::JvmAccess::SYNTHETIC) || !named(&oc) {
                        continue;
                    }
                    compared += 1;
                    let Some(rp) = recompiled.get(name) else {
                        diffs.push(format!("{name}: missing"));
                        continue;
                    };
                    let rb = std::fs::read(rp).unwrap();
                    let rc = ClassFile::parse(&rb).unwrap();
                    let sealed = permitted.contains(name);
                    let (orig, mut recomp) = (describe(&oc, sealed), describe(&rc, sealed));
                    if o.synthesised_ctors.contains(name) {
                        recomp.remove(SYNTHESISED_CTOR);
                    }
                    let keys: BTreeSet<&String> = orig.keys().chain(recomp.keys()).collect();
                    for key in keys {
                        let (before, after) = (orig.get(key), recomp.get(key));
                        if before == after {
                            continue;
                        }
                        let line = format!(
                            "{name}: {key}: {} | {}",
                            before.map_or("missing", |l| l.shown.as_str()),
                            after.map_or("missing", |l| l.shown.as_str())
                        );
                        // R8 widened the access: compared with the DEX's flags instead.
                        let dex_access = dex.get(name).and_then(|d| d.get(key.as_str()));
                        let r8_widening = match (before, after, dex_access) {
                            (Some(orig), Some(rec), Some(&dex_bits)) => {
                                orig.rest == rec.rest
                                    && matches!((orig.access, rec.access),
                                        (Some(o), Some(r)) if r8_widened(o, r, dex_bits))
                            }
                            _ => false,
                        };
                        if r8_widening {
                            widened.push(line);
                        } else {
                            diffs.push(line);
                        }
                    }
                }
                println!(
                    "{:14} classes compared {:3}  differences {:3}",
                    o.set,
                    compared,
                    diffs.len()
                );
                for d in &diffs {
                    println!("    {d}");
                }
                if !widened.is_empty() {
                    println!("    R8 widening (compared with the DEX's flags, not differences):");
                    for w in &widened {
                        println!("      {w}");
                    }
                }
                variant_widened += widened.len();
                variant_diffs += diffs.len();
            }
            println!(
                "variant {}: {variant_diffs} differences ({variant_widened} R8 widenings listed apart)",
                variant.name
            );
            total += variant_diffs;
        });
        if total > 0 {
            println!("acceptance not met: {total} declaration differences");
        }
        assert!(
            total == 0 || !common::assert_thresholds(),
            "{total} declaration differences"
        );
    }

    /// R8's widening is the visibility alone, from package-private or protected to public,
    /// with the DEX public too (its flags carry DEX-only bits such as `ACC_CONSTRUCTOR`).
    #[test]
    fn r8_widening_is_the_visibility_alone() {
        assert!(r8_widened(0x0000, 0x0001, 0x0001));
        assert!(r8_widened(0x0008, 0x0009, 0x0009));
        assert!(r8_widened(0x0004, 0x0001, 0x1_0001));
        assert!(!r8_widened(0x0002, 0x0001, 0x0001), "private");
        assert!(!r8_widened(0x0000, 0x0001, 0x0000), "the DEX is not public");
        assert!(!r8_widened(0x0000, 0x0011, 0x0011), "final differs");
        assert!(!r8_widened(0x0001, 0x0000, 0x0001), "narrowed");
    }

    /// Whether class `c` carries an annotation of type `t`.
    fn has_annotation(
        program: &dexrs_model::Program<'_>,
        c: &dexrs_model::ClassDef,
        desc: &str,
    ) -> bool {
        let Some(dex) = program.get_dex(c.dex) else {
            return false;
        };
        let Ok(item) = dex.class_def(c.def_idx) else {
            return false;
        };
        let Ok(Some(dir)) = dex.annotations_directory(&item) else {
            return false;
        };
        let Ok(Some(set)) = dir.class_annotations() else {
            return false;
        };
        set.find(dex, desc).ok().flatten().is_some()
    }
}
