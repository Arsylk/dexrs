//! `--rename-short` without a plugin (`docs/PLUGINS.md` §6.2, §7; `docs/DECOMPILE.md` §2):
//! every Java fixture set and variant is planned with `DecompileOptions::rename_short` and
//! run through the recompilation protocol of `docs/DECOMPILE.md` §13.2. The test reports the
//! recompilation rate and checks that
//!
//! - no two members of one class print the same name and parameter list (fields: the same
//!   name), a bridge javac regenerates beside its target excepted;
//! - every method keeps its override relations: the declarations reader (`dexrs-classfile`)
//!   finds, on the recompiled classes, for every non-synthetic method, the overridden set the
//!   original classes give it, under the alias mapping (classes by their printed binary
//!   names, methods by their printed names, descriptors through the class mapping). Classes
//!   are compared where both sides have them (a unit the protocol removed has none), and the
//!   overridden sets range over those classes.
//!
//! Exports with `--rename-short` cannot be run by the execution oracle, which matches
//! classes and members by name (`docs/PLUGINS.md` §6.2).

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

    use dexrs_ast::{AliasTable, ClassNesting};
    use dexrs_classfile::{ClassFile, JvmAccess};
    use dexrs_decompile::DecompileOptions;
    use dexrs_model::{Program, Symbols, TypeId};

    use super::common::{self, oracle};

    /// The binary name (slashes) javac gives class `ty` as the alias table prints it: a
    /// top-level class its package and simple name, a member class its outer class's and
    /// `$` and its simple name; `None` for a local or anonymous class, whose name javac
    /// numbers itself.
    fn printed_binary(aliases: &AliasTable, s: &Symbols, ty: TypeId) -> Option<String> {
        let mut parts: Vec<String> = Vec::new();
        let mut at = ty;
        for _ in 0..64 {
            let name = aliases.class_name(s, at);
            match (name.nesting, name.outer) {
                (ClassNesting::TopLevel, _) => {
                    parts.push(name.simple.into_owned());
                    parts.reverse();
                    let pkg = name.package.replace('.', "/");
                    let joined = parts.join("$");
                    return Some(if pkg.is_empty() {
                        joined
                    } else {
                        format!("{pkg}/{joined}")
                    });
                }
                (ClassNesting::Member, Some(o)) => {
                    parts.push(name.simple.into_owned());
                    at = o;
                }
                _ => return None,
            }
        }
        None
    }

    /// What the plan prints for one fixture: the class mapping (original binary name to
    /// printed binary name), the method names by (original class, name, descriptor), and
    /// the members of a class that print alike.
    struct Mapping {
        classes: BTreeMap<String, String>,
        methods: BTreeMap<(String, String, String), String>,
        clashes: Vec<String>,
        renamed: (usize, usize, usize),
    }

    fn mapping(program: &Program<'_>, plan: &dexrs_idioms::Plan) -> Mapping {
        let s = program.symbols();
        let aliases = plan.aliases();
        let mut classes = BTreeMap::new();
        let mut methods = BTreeMap::new();
        let mut clashes = Vec::new();
        let mut renamed = (0, 0, 0);
        for c in program.classes() {
            let original = common::binary(program, c.ty);
            if aliases
                .class(c.ty)
                .is_some_and(|a| a.renamed_from.is_some())
            {
                renamed.0 += 1;
            }
            if let Some(p) = printed_binary(aliases, s, c.ty) {
                classes.insert(original.clone(), p);
            }
            // Fields by printed name.
            let mut fields: BTreeSet<&str> = BTreeSet::new();
            for f in &c.fields {
                if aliases
                    .field(f.id)
                    .is_some_and(|a| a.renamed_from.is_some())
                {
                    renamed.1 += 1;
                }
                let n = aliases.field_name(s, f.id);
                if !fields.insert(n) {
                    clashes.push(format!("{original}: field {n}"));
                }
            }
            // Methods by printed name and parameter list; a bridge beside its target is one
            // source method.
            let mut by_sig: BTreeMap<(String, Vec<TypeId>), Vec<bool>> = BTreeMap::new();
            for m in &c.methods {
                let Some(sym) = s.get_method(m.id) else {
                    continue;
                };
                let Some(proto) = s.get_proto(sym.proto) else {
                    continue;
                };
                if aliases
                    .method(m.id)
                    .is_some_and(|a| a.renamed_from.is_some())
                {
                    renamed.2 += 1;
                }
                let name = aliases.method_name(s, m.id).to_owned();
                let desc = s.method_descriptor(m.id);
                let (_, name_desc) = desc.split_once("->").unwrap();
                let at = name_desc.find('(').unwrap();
                methods.insert(
                    (
                        original.clone(),
                        name_desc[..at].to_owned(),
                        name_desc[at..].to_owned(),
                    ),
                    name.clone(),
                );
                by_sig
                    .entry((name, proto.params.to_vec()))
                    .or_default()
                    .push(m.access.is_bridge());
            }
            for ((name, _), list) in by_sig {
                if list.iter().filter(|b| !**b).count() > 1 {
                    clashes.push(format!("{original}: method {name}"));
                }
            }
        }
        Mapping {
            classes,
            methods,
            clashes,
            renamed,
        }
    }

    /// Every class file under `dir`, by binary name (slashes), parsed.
    fn class_files(dir: &Path) -> BTreeMap<String, Vec<u8>> {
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
                    out.insert(
                        rel.to_string_lossy().into_owned(),
                        std::fs::read(&p).unwrap(),
                    );
                }
            }
        }
        out
    }

    /// One method as the override relation sees it.
    type MethodKey = (String, String, String);

    /// The override relation of the instance methods of `classes` (binary names, among
    /// `files`): for each non-synthetic, non-bridge, non-private, non-static method other
    /// than a constructor, the methods of its supertypes among `classes` it overrides
    /// (JVMS §5.4.5: same name and descriptor, not private; a package-private one only from
    /// its own package).
    fn overrides(
        files: &BTreeMap<String, Vec<u8>>,
        classes: &BTreeSet<String>,
    ) -> BTreeMap<MethodKey, BTreeSet<MethodKey>> {
        let parsed: BTreeMap<&str, ClassFile<'_>> = classes
            .iter()
            .filter_map(|c| {
                let bytes = files.get(c)?;
                Some((c.as_str(), ClassFile::parse(bytes).ok()?))
            })
            .collect();
        let package = |c: &str| c.rsplit_once('/').map_or("", |(p, _)| p).to_owned();
        let mut out = BTreeMap::new();
        for (name, cf) in &parsed {
            // Every supertype among the compared classes.
            let mut supers: Vec<&str> = Vec::new();
            let mut queue: Vec<&str> = Vec::new();
            let direct = |c: &ClassFile<'_>| -> Vec<String> {
                c.super_class()
                    .map(|s| s.name.to_string())
                    .into_iter()
                    .chain(c.interfaces().iter().map(|i| i.name.to_string()))
                    .collect()
            };
            let mut seen: BTreeSet<String> = BTreeSet::new();
            let mut pending: Vec<String> = direct(cf);
            while let Some(s) = pending.pop() {
                if !seen.insert(s.clone()) {
                    continue;
                }
                if let Some((k, c)) = parsed.get_key_value(s.as_str()) {
                    queue.push(k);
                    pending.extend(direct(c));
                }
            }
            supers.extend(queue);
            for m in cf.methods() {
                let a = m.access;
                if a.contains(JvmAccess::SYNTHETIC)
                    || a.contains(JvmAccess::BRIDGE)
                    || a.contains(JvmAccess::PRIVATE)
                    || a.contains(JvmAccess::STATIC)
                    || m.name.to_string().starts_with('<')
                {
                    continue;
                }
                let mut set = BTreeSet::new();
                for &sup in &supers {
                    for sm in parsed[sup].methods() {
                        let sa = sm.access;
                        if sm.name != m.name
                            || sm.descriptor != m.descriptor
                            || sa.contains(JvmAccess::PRIVATE)
                            || sa.contains(JvmAccess::STATIC)
                        {
                            continue;
                        }
                        let package_private =
                            !sa.contains(JvmAccess::PUBLIC) && !sa.contains(JvmAccess::PROTECTED);
                        if package_private && package(sup) != package(name) {
                            continue;
                        }
                        set.insert((
                            sup.to_owned(),
                            sm.name.to_string(),
                            sm.descriptor.to_string(),
                        ));
                    }
                }
                out.insert(
                    (
                        (*name).to_owned(),
                        m.name.to_string(),
                        m.descriptor.to_string(),
                    ),
                    set,
                );
            }
        }
        out
    }

    /// `desc` with every class the mapping renames replaced by its printed binary name.
    fn map_descriptor(desc: &str, classes: &BTreeMap<String, String>) -> String {
        let mut out = String::new();
        let mut rest = desc;
        while let Some(i) = rest.find('L') {
            out.push_str(&rest[..i]);
            let Some(end) = rest[i..].find(';') else {
                out.push_str(&rest[i..]);
                return out;
            };
            let name = &rest[i + 1..i + end];
            out.push('L');
            out.push_str(classes.get(name).map_or(name, String::as_str));
            out.push(';');
            rest = &rest[i + end + 1..];
        }
        out.push_str(rest);
        out
    }

    #[test]
    fn rename_short_keeps_overrides_and_member_signatures() {
        let Some(inputs) = oracle::inputs("rename_short") else {
            return;
        };
        let scratch = dexrs_testkit::ScratchDir::new("dexrs-rename-short");
        let opts = DecompileOptions {
            rename_short: true,
            ..DecompileOptions::default()
        };
        let sets = oracle::selected_sets();
        let originals: BTreeMap<String, PathBuf> = sets
            .iter()
            .cloned()
            .zip(oracle::parallel(&sets, |set| {
                oracle::originals(&inputs, scratch.path(), set)
            }))
            .collect();
        let mut failures: Vec<String> = Vec::new();
        for variant in &oracle::VARIANTS {
            let results = oracle::parallel(&sets, |set| {
                let dir = scratch.join(variant.name).join(set);
                std::fs::create_dir_all(&dir).unwrap();
                common::with_fixture(
                    &variant.dex(set),
                    common::class_set(),
                    &opts,
                    |program, plan| {
                        let m = mapping(program, plan);
                        let o = oracle::recompile(
                            inputs.jc,
                            program,
                            plan,
                            set,
                            variant,
                            &inputs.android_jar,
                            &originals[set],
                            &dir,
                        );
                        (m, o)
                    },
                )
            });
            let (mut ok, mut den) = (0, 0);
            let (mut checked, mut renamed) = (0usize, (0usize, 0usize, 0usize));
            for (set, (m, o)) in sets.iter().zip(&results) {
                let (k, d) = o.rate();
                ok += k;
                den += d;
                for f in &o.forced {
                    println!("  {set}: forced {f}");
                }
                for (u, why) in &o.removed {
                    println!("  {set}: removed unit {u}: {why}");
                }
                renamed.0 += m.renamed.0;
                renamed.1 += m.renamed.1;
                renamed.2 += m.renamed.2;
                for c in &m.clashes {
                    failures.push(format!("{set} {}: {c}", variant.name));
                }
                // The override relation on both sides, over the classes both have.
                let orig_files = class_files(&originals[set]);
                let rec_files = class_files(&o.final_classes);
                let common_orig: BTreeSet<String> = orig_files
                    .keys()
                    .filter(|c| m.classes.get(*c).is_some_and(|p| rec_files.contains_key(p)))
                    .cloned()
                    .collect();
                let common_rec: BTreeSet<String> = common_orig
                    .iter()
                    .filter_map(|c| m.classes.get(c).cloned())
                    .collect();
                let before = overrides(&orig_files, &common_orig);
                let after = overrides(&rec_files, &common_rec);
                for ((class, name, desc), over) in &before {
                    let Some(printed) = m.methods.get(&(class.clone(), name.clone(), desc.clone()))
                    else {
                        // A method javac wrote that the DEX does not hold (R8 removed it).
                        continue;
                    };
                    let key = (
                        m.classes[class].clone(),
                        printed.clone(),
                        map_descriptor(desc, &m.classes),
                    );
                    let want: BTreeSet<MethodKey> = over
                        .iter()
                        .filter_map(|(c, n, d)| {
                            let p = m.methods.get(&(c.clone(), n.clone(), d.clone()))?;
                            Some((
                                m.classes[c].clone(),
                                p.clone(),
                                map_descriptor(d, &m.classes),
                            ))
                        })
                        .collect();
                    let Some(got) = after.get(&key) else {
                        // The method printed as a stub of another shape or was hidden; its
                        // unit compiled, so a missing declaration is a difference only when
                        // it overrides something.
                        if !want.is_empty() {
                            failures.push(format!(
                                "{set} {}: {class}.{name}{desc} is missing as {key:?}",
                                variant.name
                            ));
                        }
                        continue;
                    };
                    checked += 1;
                    if *got != want {
                        failures.push(format!(
                            "{set} {}: {class}.{name}{desc}: overrides {want:?} originally, \
                             {got:?} recompiled",
                            variant.name
                        ));
                    }
                }
            }
            println!(
                "== {}: --rename-short recompiles {ok}/{den} methods ({:.1}%); renamed {} \
                 classes, {} fields, {} methods; override sets compared for {checked} methods",
                variant.name,
                oracle::pct(ok, den),
                renamed.0,
                renamed.1,
                renamed.2
            );
            assert!(checked > 0, "no method compared on {}", variant.name);
        }
        for f in &failures {
            println!("!! {f}");
        }
        assert!(failures.is_empty(), "{} failures", failures.len());
    }
}
