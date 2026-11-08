//! The declarations oracle (`docs/DECOMPILE.md` §13.4): `dexrs-classfile` reads the original
//! class files of every Java fixture set and those of its final recompilation round (§13.2)
//! and compares, for every non-synthetic named class that compiled: access flags,
//! superclass, interfaces, `Signature`, its `InnerClasses` entry, `EnclosingMethod` and
//! `NestHost`; per non-synthetic field: name, descriptor, flags, `Signature`,
//! `ConstantValue`; per non-synthetic, non-bridge method: name, descriptor, flags,
//! `Signature`, `Exceptions`, `MethodParameters`, `AnnotationDefault`; runtime-visible
//! annotations and parameter annotations by type and element values; and
//! `PermittedSubclasses` only where the DEX carries `dalvik.annotation.PermittedSubclasses`.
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

    use dexrs_classfile::{CfAnnotation, CfElementValue, ClassFile, CpValue};
    use dexrs_decompile::DecompileOptions;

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

    /// The declaration lines of a class, one per compared item, keyed so that two classes
    /// compare line by line.
    fn describe(c: &ClassFile<'_>, permitted: bool) -> BTreeMap<String, String> {
        let mut out = BTreeMap::new();
        out.insert("class access".to_owned(), c.access().to_string());
        out.insert(
            "superclass".to_owned(),
            opt(c.super_class().map(|s| s.name)),
        );
        out.insert(
            "interfaces".to_owned(),
            c.interfaces()
                .iter()
                .map(|i| i.name.to_string())
                .collect::<Vec<_>>()
                .join(","),
        );
        out.insert("signature".to_owned(), opt(c.signature()));
        out.insert(
            "inner class".to_owned(),
            c.own_inner_class().map_or_else(
                || "-".to_owned(),
                |i| {
                    format!(
                        "{} {} {}",
                        opt(i.outer_class.map(|o| o.name)),
                        opt(i.inner_name),
                        i.access
                    )
                },
            ),
        );
        out.insert(
            "enclosing method".to_owned(),
            c.enclosing_method().map_or_else(
                || "-".to_owned(),
                |e| {
                    format!(
                        "{} {}",
                        e.class.name,
                        opt(e.method.map(|m| format!("{}{}", m.name, m.descriptor)))
                    )
                },
            ),
        );
        out.insert("nest host".to_owned(), opt(c.nest_host().map(|n| n.name)));
        out.insert(
            "annotations".to_owned(),
            annotations(c.visible_annotations()).join(" "),
        );
        if permitted {
            let mut p: Vec<String> = c
                .permitted_subclasses()
                .unwrap_or(&[])
                .iter()
                .map(|x| x.name.to_string())
                .collect();
            p.sort();
            out.insert("permitted subclasses".to_owned(), p.join(","));
        }
        for f in c.fields() {
            if f.access.contains(dexrs_classfile::JvmAccess::SYNTHETIC) {
                continue;
            }
            out.insert(
                format!("field {}", f.name),
                format!(
                    "{} {} sig {} const {} {}",
                    f.descriptor,
                    f.access,
                    opt(f.signature),
                    opt(f.constant_value.as_ref().map(|k| cp(&k.value))),
                    annotations(f.visible_annotations.as_deref()).join(" ")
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
            out.insert(
                format!("method {}{}", m.name, m.descriptor),
                format!(
                    "{} sig {} throws {} params {} default {} {} {}",
                    m.access,
                    opt(m.signature),
                    exceptions.join(","),
                    opt(params),
                    opt(m.annotation_default.as_ref().map(value)),
                    annotations(m.visible_annotations.as_deref()).join(" "),
                    opt(param_anns)
                ),
            );
        }
        out
    }

    #[test]
    fn declarations() {
        let Some(inputs) = oracle::inputs("declarations") else {
            return;
        };
        let scratch = dexrs_testkit::ScratchDir::new("dexrs-declarations");
        let mut total = 0usize;
        oracle::run_all(&inputs, scratch.path(), |variant, outcomes, originals| {
            println!("== variant {} ==", variant.name);
            let mut variant_diffs = 0;
            for o in outcomes {
                // Classes that carry a PermittedSubclasses annotation in the DEX.
                let permitted: BTreeSet<String> = common::with_fixture(
                    &variant.dex(&o.set),
                    common::class_set(),
                    &DecompileOptions::default(),
                    |program, _| {
                        program
                            .classes()
                            .filter(|c| {
                                has_annotation(
                                    program,
                                    c,
                                    "Ldalvik/annotation/PermittedSubclasses;",
                                )
                            })
                            .map(|c| common::binary(program, c.ty).replace('/', "."))
                            .collect()
                    },
                );
                let originals = class_files(&originals[&o.set]);
                let recompiled = class_files(&o.final_classes);
                let compiled: BTreeSet<&str> =
                    o.compiled_units.iter().map(String::as_str).collect();
                let (mut compared, mut diffs) = (0, Vec::new());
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
                    let (orig, recomp) = (describe(&oc, sealed), describe(&rc, sealed));
                    let keys: BTreeSet<&String> = orig.keys().chain(recomp.keys()).collect();
                    for key in keys {
                        let (before, after) = (orig.get(key), recomp.get(key));
                        if before != after {
                            diffs.push(format!(
                                "{name}: {key}: {} | {}",
                                before.map_or("missing", String::as_str),
                                after.map_or("missing", String::as_str)
                            ));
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
                variant_diffs += diffs.len();
            }
            println!("variant {}: {variant_diffs} differences", variant.name);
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
