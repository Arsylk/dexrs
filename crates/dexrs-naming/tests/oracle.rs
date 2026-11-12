//! The naming oracles of `docs/PLUGINS.md` §7 for the smart-naming plugin, over every Java
//! fixture set and variant, on the protocol of `docs/DECOMPILE.md` §13.2 to §13.4 (the
//! shared helpers of `dexrs-decompile`'s tests, with exports that carry the plugin's hooks):
//!
//! - with the plugin's default options, the recompilation rate of every set and variant is
//!   not lower than without it, and the execution oracle (§13.3) shows no difference (only
//!   locals change, and the members a §2 rule renames);
//! - with `--rename-short`, with and without the plugin: the recompilation rate is reported,
//!   every method keeps its override relations under the alias mapping (the declarations
//!   reader on the recompiled classes), and no two members of one class print the same name
//!   and parameter list. With the plugin, no set recompiles fewer methods than without it,
//!   no unit that compiles without it fails with it, no method is forced only with it, and
//!   every field reference of the recompiled classes resolves to the declaration the original
//!   one resolves to under the alias mapping, wherever it does without the plugin (a renamed
//!   field must not hide another one: the execution oracle, which matches members by name,
//!   cannot run on these exports).
//!
//! Run with `DEXRS_ORACLE_FRESH=1`; `DEXRS_ORACLE_SETS=a,b` limits the sets. Without a JDK,
//! `android.jar` or the platform class set the tests print why and pass.

#[path = "../../dexrs-decompile/tests/common/mod.rs"]
mod dcommon;
mod protocol;

#[allow(
    clippy::print_stdout,
    clippy::unwrap_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::too_many_lines,
    reason = "test output and failures are the test's"
)]
mod tests {
    use std::collections::{BTreeMap, BTreeSet};
    use std::path::{Path, PathBuf};
    use std::time::Duration;

    use dexrs_ast::{AliasTable, ClassNesting, Tier};
    use dexrs_classfile::{ClassFile, CpEntry, JvmAccess};
    use dexrs_decompile::{DecompileOptions, Hooks};
    use dexrs_idioms::Plan;
    use dexrs_model::{Program, Symbols, TypeId};
    use dexrs_plugin::{HookSet, PluginOptions};
    use dexrs_testkit::JsonValue;

    use super::dcommon::oracle::{self, Inputs, SetOutcome, Variant};
    use super::dcommon::{self, exec_input};
    use super::protocol;

    /// The options of a run with the plugin (default options) or without it.
    fn options(plugin: bool, rename_short: bool) -> DecompileOptions {
        let plugins = if plugin {
            PluginOptions::resolve(&[&dexrs_naming::PLUGIN], &[dexrs_naming::ID], &[]).unwrap()
        } else {
            PluginOptions::default()
        };
        DecompileOptions {
            plugins,
            rename_short,
            ..DecompileOptions::default()
        }
    }

    /// The hooks of `opts`.
    fn hooks(opts: &DecompileOptions) -> Hooks<'static> {
        HookSet::collect(&[&dexrs_naming::PLUGIN], &opts.plugins).unwrap()
    }

    /// Runs `f` on the program of `variant`'s file of `set` with the platform class set and
    /// its plan under `opts` and its hooks.
    fn with_plan<R>(
        set: &str,
        variant: &Variant,
        opts: &DecompileOptions,
        f: impl FnOnce(&Program<'_>, &Plan, &Hooks<'_>) -> R,
    ) -> R {
        let path = dexrs_testkit::fixtures_dir().join(variant.dex(set));
        let artifact = dcommon::open(&path);
        let entries = dcommon::entries(&artifact);
        let program = dcommon::program(&entries, dcommon::class_set());
        let h = hooks(opts);
        let plan = dexrs_decompile::plan(&program, opts, &h);
        f(&program, &plan, &h)
    }

    /// The protocol for every set of `variant`, with or without the plugin.
    fn outcomes(
        inputs: &Inputs,
        scratch: &Path,
        variant: &Variant,
        sets: &[String],
        originals: &BTreeMap<String, PathBuf>,
        opts: &DecompileOptions,
        label: &str,
    ) -> Vec<SetOutcome> {
        oracle::parallel(sets, |set| {
            let dir = scratch.join(label).join(variant.name).join(set);
            std::fs::create_dir_all(&dir).unwrap();
            with_plan(set, variant, opts, |program, plan, h| {
                protocol::recompile_with(
                    inputs.jc,
                    program,
                    plan,
                    set,
                    variant,
                    &inputs.android_jar,
                    &originals[set],
                    &dir,
                    opts,
                    h,
                )
            })
        })
    }

    /// The original classes of every set.
    fn originals(inputs: &Inputs, scratch: &Path, sets: &[String]) -> BTreeMap<String, PathBuf> {
        sets.iter()
            .cloned()
            .zip(oracle::parallel(sets, |set| {
                oracle::originals(inputs, scratch, set)
            }))
            .collect()
    }

    fn count(v: &JsonValue, key: &str) -> u64 {
        v.get(key).and_then(JsonValue::as_u64).unwrap_or(0)
    }

    /// The execution oracle (`docs/DECOMPILE.md` §13.3) over `outcomes` of `variant`: per
    /// set its counts line and its differences, and whether the run was complete.
    fn execute(
        inputs: &Inputs,
        scratch: &Path,
        variant: &Variant,
        outcomes: &[SetOutcome],
        originals: &BTreeMap<String, PathBuf>,
        opts: &DecompileOptions,
    ) -> (BTreeMap<String, (String, Vec<String>)>, bool) {
        let mut sets = Vec::new();
        for o in outcomes {
            let set = &o.set;
            let orig = &originals[set];
            let sources = dexrs_testkit::java_fixture_harness_sources(set);
            let driver = (!sources.is_empty()).then(|| {
                let out = scratch.join("drivers").join(variant.name).join(set);
                let r = inputs
                    .jc
                    .run_with_timeout(
                        "compile",
                        &JsonValue::object([
                            (
                                "sources",
                                JsonValue::strs(sources.iter().map(|p| p.display().to_string())),
                            ),
                            ("classpath", JsonValue::strs([orig.display().to_string()])),
                            ("output", JsonValue::str(&out.display().to_string())),
                        ]),
                        oracle::JAVACHECK_TIMEOUT,
                    )
                    .unwrap();
                assert_eq!(
                    r.get("success").and_then(JsonValue::as_bool),
                    Some(true),
                    "{set} drivers"
                );
                out
            });
            let dex = dexrs_testkit::fixtures_dir().join(variant.dex(set));
            let methods = exec_input::dex_methods(&dex);
            let tainted = with_plan(set, variant, opts, |program, _, _| {
                let s = program.symbols();
                let bad: BTreeSet<_> = o
                    .methods
                    .iter()
                    .filter(|m| m.forced || m.tier > Tier::Statement)
                    .filter_map(|m| s.lookup_method_desc(&m.name))
                    .collect();
                exec_input::fallback_tainted(program, &bad)
            });
            let removed: Vec<&str> = o.removed.iter().map(|(u, _)| u.as_str()).collect();
            let mut entry = vec![
                ("name", JsonValue::str(set)),
                ("original", JsonValue::strs([orig.display().to_string()])),
                (
                    "recompiled",
                    JsonValue::strs([o.final_classes.display().to_string()]),
                ),
                ("removed_units", JsonValue::strs(removed)),
                ("fallback_tainted", JsonValue::Array(tainted)),
                ("methods", JsonValue::Array(methods)),
            ];
            if let Some(d) = driver {
                entry.push(("drivers", JsonValue::strs([d.display().to_string()])));
            }
            sets.push(JsonValue::object(entry));
        }
        let input = JsonValue::object([
            ("variant", JsonValue::str(variant.name)),
            ("sets", JsonValue::Array(sets)),
        ]);
        let result = inputs
            .jc
            .run_with_timeout("exec", &input, Duration::from_secs(4 * 3600))
            .unwrap_or_else(|e| panic!("exec {}: {e}", variant.name));
        let mut out = BTreeMap::new();
        for s in result.get("sets").map(JsonValue::items).unwrap_or_default() {
            let name = s
                .get("name")
                .and_then(JsonValue::as_string)
                .unwrap_or_default();
            if let Some(e) = s.get("error") {
                out.insert(
                    name,
                    (
                        format!("error: {}", e.as_string().unwrap_or_default()),
                        vec!["error".to_owned()],
                    ),
                );
                continue;
            }
            let c = s.get("counts").unwrap();
            let line = format!(
                "calls {:6} executed {:6} nondet {:4} diverges {:4} fallback-reached {:4} \
                 fallback-tainted {:5} unit-excluded {:5} differences {:3}",
                count(c, "calls"),
                count(c, "executed"),
                count(c, "nondeterministic"),
                count(c, "original_diverges"),
                count(c, "fallback_reached"),
                count(c, "fallback_tainted"),
                count(c, "unit_excluded"),
                count(c, "differences"),
            );
            let diffs: Vec<String> = s
                .get("differences")
                .map(JsonValue::items)
                .unwrap_or_default()
                .iter()
                .map(JsonValue::to_json)
                .collect();
            out.insert(name, (line, diffs));
        }
        let t = result.get("totals").unwrap();
        let complete = result.get("budget_exhausted").and_then(JsonValue::as_bool) != Some(true)
            && count(t, "subjects_unrun") == 0
            && count(t, "abandoned") == 0;
        (out, complete)
    }

    #[test]
    fn smart_naming_keeps_the_recompilation_rate_and_execution() {
        let Some(inputs) = oracle::inputs("smart_naming_keeps_the_recompilation_rate") else {
            return;
        };
        let scratch = dexrs_testkit::ScratchDir::new("dexrs-naming-oracle");
        let sets = oracle::selected_sets();
        let originals = originals(&inputs, scratch.path(), &sets);
        let with_opts = options(true, false);
        let without_opts = options(false, false);
        let mut failures: Vec<String> = Vec::new();
        for variant in &oracle::VARIANTS {
            let with = outcomes(
                &inputs,
                scratch.path(),
                variant,
                &sets,
                &originals,
                &with_opts,
                "with",
            );
            let without = outcomes(
                &inputs,
                scratch.path(),
                variant,
                &sets,
                &originals,
                &without_opts,
                "without",
            );
            let (mut ok_w, mut ok_n, mut den) = (0, 0, 0);
            for (w, n) in with.iter().zip(&without) {
                let (kw, dw) = w.rate();
                let (kn, dn) = n.rate();
                ok_w += kw;
                ok_n += kn;
                den += dw;
                println!(
                    "{:16} {}: with smart-naming {kw}/{dw}, without {kn}/{dn}",
                    w.set, variant.name
                );
                for (u, why) in &w.removed {
                    println!("    with: removed unit {u}: {why}");
                }
                if kw < kn || dw != dn {
                    failures.push(format!(
                        "{} {}: recompiles {kw}/{dw} with smart-naming, {kn}/{dn} without",
                        w.set, variant.name
                    ));
                }
            }
            println!(
                "== {}: recompiles {ok_w}/{den} ({:.1}%) with smart-naming, {ok_n}/{den} \
                 ({:.1}%) without",
                variant.name,
                oracle::pct(ok_w, den),
                oracle::pct(ok_n, den)
            );
            // The execution oracle on the exports with the plugin; a difference the export
            // without it shows too is a Phase 3 defect, listed apart.
            let (exec_with, complete_with) = execute(
                &inputs,
                scratch.path(),
                variant,
                &with,
                &originals,
                &with_opts,
            );
            let (exec_without, complete_without) = execute(
                &inputs,
                scratch.path(),
                variant,
                &without,
                &originals,
                &without_opts,
            );
            for (set, (line, diffs)) in &exec_with {
                println!("{set:16} {} exec with smart-naming: {line}", variant.name);
                let before: BTreeSet<&String> = exec_without
                    .get(set)
                    .map(|(_, d)| d.iter().collect())
                    .unwrap_or_default();
                for d in diffs {
                    if before.contains(d) {
                        println!("    difference without smart-naming too: {d}");
                    } else {
                        println!("    difference: {d}");
                        failures.push(format!("{set} {}: exec difference {d}", variant.name));
                    }
                }
            }
            for (set, (line, _)) in &exec_without {
                println!("{set:16} {} exec without: {line}", variant.name);
            }
            if !complete_with || !complete_without {
                failures.push(format!("{}: an execution run is incomplete", variant.name));
            }
        }
        for f in &failures {
            println!("!! {f}");
        }
        assert!(failures.is_empty(), "{} failures", failures.len());
    }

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
    /// printed binary name), the method names by (original class, name, descriptor), the
    /// members of a class that print alike, and how many classes, fields and methods it
    /// renamed.
    struct Mapping {
        classes: BTreeMap<String, String>,
        methods: BTreeMap<(String, String, String), String>,
        /// The printed name of every declared field by (original class, name, descriptor).
        fields: BTreeMap<FieldKey, String>,
        clashes: Vec<String>,
        renamed: (usize, usize, usize),
    }

    fn mapping(program: &Program<'_>, plan: &Plan) -> Mapping {
        let s = program.symbols();
        let aliases = plan.aliases();
        let mut classes = BTreeMap::new();
        let mut methods = BTreeMap::new();
        let mut field_names = BTreeMap::new();
        let mut clashes = Vec::new();
        let mut renamed = (0, 0, 0);
        for c in program.classes() {
            let original = dcommon::binary(program, c.ty);
            if aliases
                .class(c.ty)
                .is_some_and(|a| a.renamed_from.is_some())
            {
                renamed.0 += 1;
            }
            if let Some(p) = printed_binary(aliases, s, c.ty) {
                classes.insert(original.clone(), p);
            }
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
                if let Some(sym) = s.get_field(f.id) {
                    let dex = s.get_string(sym.name).unwrap_or("").to_owned();
                    let desc = s.type_desc(sym.ty).to_owned();
                    field_names.insert((original.clone(), dex, desc), n.to_owned());
                }
            }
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
            fields: field_names,
            clashes,
            renamed,
        }
    }

    /// Every class file under `dir`, by binary name (slashes).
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
            let direct = |c: &ClassFile<'_>| -> Vec<String> {
                c.super_class()
                    .map(|s| s.name.to_string())
                    .into_iter()
                    .chain(c.interfaces().iter().map(|i| i.name.to_string()))
                    .collect()
            };
            let mut supers: Vec<&str> = Vec::new();
            let mut seen: BTreeSet<String> = BTreeSet::new();
            let mut pending: Vec<String> = direct(cf);
            while let Some(s) = pending.pop() {
                if !seen.insert(s.clone()) {
                    continue;
                }
                if let Some((k, c)) = parsed.get_key_value(s.as_str()) {
                    supers.push(k);
                    pending.extend(direct(c));
                }
            }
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

    /// One field: its class (a binary name), name and descriptor.
    type FieldKey = (String, String, String);

    /// One set's export under `--rename-short`: its mapping, its outcome, and its field
    /// binding differences.
    type Side = (Mapping, SetOutcome, BTreeSet<String>);

    /// The class a field reference stands for when no class file of the directory declares
    /// the field (a framework field): only its name and descriptor are compared.
    const OUTSIDE: &str = "<outside>";

    /// The class declaring field `name`/`desc` looked up from `owner` among `parsed` (JVMS
    /// §5.4.3.2), and whether the field is synthetic; `None` when none of them declares it.
    fn resolve(
        parsed: &BTreeMap<&str, ClassFile<'_>>,
        owner: &str,
        name: &str,
        desc: &str,
        depth: usize,
    ) -> Option<(String, bool)> {
        let cf = parsed.get(owner)?;
        if depth > 64 {
            return None;
        }
        if let Some(f) = cf
            .fields()
            .iter()
            .find(|f| f.name.to_string() == name && f.descriptor.to_string() == desc)
        {
            return Some((owner.to_owned(), f.access.contains(JvmAccess::SYNTHETIC)));
        }
        for i in cf.interfaces() {
            if let Some(r) = resolve(parsed, &i.name.to_string(), name, desc, depth + 1) {
                return Some(r);
            }
        }
        let sup = cf.super_class()?.name.to_string();
        resolve(parsed, &sup, name, desc, depth + 1)
    }

    /// The fields the code of each class among `files` (by binary name) reads or writes: its
    /// constant pool's `Fieldref`s, each resolved (JVMS §5.4.3.2: the class, its
    /// superinterfaces, then its superclass) to the declaring class among `files`, or to
    /// [`OUTSIDE`] when none declares it. References to synthetic fields (`this$0`, `val$x`,
    /// `$assertionsDisabled`, `$VALUES`, switch maps) are left out: javac makes them and names
    /// some after locals.
    fn field_refs(files: &BTreeMap<String, Vec<u8>>) -> BTreeMap<String, BTreeSet<FieldKey>> {
        let parsed: BTreeMap<&str, ClassFile<'_>> = files
            .iter()
            .filter_map(|(c, bytes)| Some((c.as_str(), ClassFile::parse(bytes).ok()?)))
            .collect();
        let mut out = BTreeMap::new();
        for (&class, cf) in &parsed {
            let pool = cf.pool();
            let mut refs = BTreeSet::new();
            for (_, entry) in pool.entries() {
                let CpEntry::Fieldref {
                    class: owner,
                    name_and_type,
                } = entry
                else {
                    continue;
                };
                let (Some(owner), Some(nat)) =
                    (pool.class(owner), pool.name_and_type(name_and_type))
                else {
                    continue;
                };
                let (owner, name, desc) = (
                    owner.name.to_string(),
                    nat.name.to_string(),
                    nat.descriptor.to_string(),
                );
                match resolve(&parsed, &owner, &name, &desc, 0) {
                    Some((_, true)) => {}
                    Some((decl, false)) => {
                        refs.insert((decl, name, desc));
                    }
                    None => {
                        refs.insert((OUTSIDE.to_owned(), name, desc));
                    }
                }
            }
            out.insert(class.to_owned(), refs);
        }
        out
    }

    /// The field references of the original classes `common` that the recompiled ones do
    /// not make under the mapping `m`, and those they make that the originals do not, each
    /// described in the original names where the mapping can say them (so that the
    /// differences of two exports of one fixture compare).
    fn binding_differences(
        original: &Path,
        recompiled: &Path,
        common: &BTreeSet<String>,
        m: &Mapping,
    ) -> BTreeSet<String> {
        let before = field_refs(&class_files(original));
        let after = field_refs(&class_files(recompiled));
        let printed = |(c, n, d): &FieldKey| -> FieldKey {
            let desc = map_descriptor(d, &m.classes);
            if c == OUTSIDE {
                return (c.clone(), n.clone(), desc);
            }
            let name = m
                .fields
                .get(&(c.clone(), n.clone(), d.clone()))
                .cloned()
                .unwrap_or_else(|| n.clone());
            (
                m.classes.get(c).cloned().unwrap_or_else(|| c.clone()),
                name,
                desc,
            )
        };
        let inverse: BTreeMap<FieldKey, &FieldKey> =
            m.fields.keys().map(|k| (printed(k), k)).collect();
        let mut out = BTreeSet::new();
        for class in common {
            let Some(rec_class) = m.classes.get(class) else {
                continue;
            };
            let want: BTreeMap<FieldKey, &FieldKey> = before
                .get(class)
                .into_iter()
                .flatten()
                .map(|k| (printed(k), k))
                .collect();
            let got: BTreeSet<FieldKey> = after.get(rec_class).cloned().unwrap_or_default();
            for (p, k) in &want {
                if !got.contains(p) {
                    out.insert(format!(
                        "{class}: no longer reaches {}.{}:{}",
                        k.0, k.1, k.2
                    ));
                }
            }
            for p in &got {
                if !want.contains_key(p) {
                    let k = inverse.get(p).map_or(p, |k| *k);
                    out.insert(format!("{class}: newly reaches {}.{}:{}", k.0, k.1, k.2));
                }
            }
        }
        out
    }

    #[test]
    fn rename_short_with_and_without_smart_naming_keeps_overrides_and_signatures() {
        let Some(inputs) = oracle::inputs("rename_short_with_smart_naming") else {
            return;
        };
        let scratch = dexrs_testkit::ScratchDir::new("dexrs-naming-rename-short");
        let sets = oracle::selected_sets();
        let originals = originals(&inputs, scratch.path(), &sets);
        let mut failures: Vec<String> = Vec::new();
        // Per variant and side (with the plugin first): each set's mapping, outcome and
        // field-binding differences.
        let mut sides: BTreeMap<(&str, bool), Vec<Side>> = BTreeMap::new();
        for plugin in [true, false] {
            let opts = options(plugin, true);
            let label = if plugin { "with" } else { "without" };
            for variant in &oracle::VARIANTS {
                let results = oracle::parallel(&sets, |set| {
                    let dir = scratch.join(label).join(variant.name).join(set);
                    std::fs::create_dir_all(&dir).unwrap();
                    with_plan(set, variant, &opts, |program, plan, h| {
                        let m = mapping(program, plan);
                        let o = protocol::recompile_with(
                            inputs.jc,
                            program,
                            plan,
                            set,
                            variant,
                            &inputs.android_jar,
                            &originals[set],
                            &dir,
                            &opts,
                            h,
                        );
                        (m, o)
                    })
                });
                let (mut ok, mut den) = (0, 0);
                let (mut checked, mut renamed) = (0usize, (0usize, 0usize, 0usize));
                for (set, (m, o)) in sets.iter().zip(&results) {
                    let (k, d) = o.rate();
                    ok += k;
                    den += d;
                    for f in &o.forced {
                        println!("  {label} {set}: forced {f}");
                    }
                    for (u, why) in &o.removed {
                        println!("  {label} {set}: removed unit {u}: {why}");
                    }
                    renamed.0 += m.renamed.0;
                    renamed.1 += m.renamed.1;
                    renamed.2 += m.renamed.2;
                    for c in &m.clashes {
                        failures.push(format!("{label} {set} {}: {c}", variant.name));
                    }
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
                        let Some(printed) =
                            m.methods.get(&(class.clone(), name.clone(), desc.clone()))
                        else {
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
                            if !want.is_empty() {
                                failures.push(format!(
                                    "{label} {set} {}: {class}.{name}{desc} is missing as {key:?}",
                                    variant.name
                                ));
                            }
                            continue;
                        };
                        checked += 1;
                        if *got != want {
                            failures.push(format!(
                                "{label} {set} {}: {class}.{name}{desc}: overrides {want:?} \
                                 originally, {got:?} recompiled",
                                variant.name
                            ));
                        }
                    }
                }
                println!(
                    "== {} --rename-short {label} smart-naming: recompiles {ok}/{den} methods \
                     ({:.1}%); renamed {} classes, {} fields, {} methods; override sets \
                     compared for {checked} methods",
                    variant.name,
                    oracle::pct(ok, den),
                    renamed.0,
                    renamed.1,
                    renamed.2
                );
                assert!(checked > 0, "no method compared on {}", variant.name);
                let bindings = oracle::parallel(&results, |(m, o)| {
                    let set = &o.set;
                    let orig_files = class_files(&originals[set]);
                    let rec_files = class_files(&o.final_classes);
                    let common: BTreeSet<String> = orig_files
                        .keys()
                        .filter(|c| m.classes.get(*c).is_some_and(|p| rec_files.contains_key(p)))
                        .cloned()
                        .collect();
                    binding_differences(&originals[set], &o.final_classes, &common, m)
                });
                sides.insert(
                    (variant.name, plugin),
                    results
                        .into_iter()
                        .zip(bindings)
                        .map(|((m, o), b)| (m, o, b))
                        .collect(),
                );
            }
        }
        // With the plugin against without it, set by set.
        for variant in &oracle::VARIANTS {
            let (Some(with), Some(without)) = (
                sides.get(&(variant.name, true)),
                sides.get(&(variant.name, false)),
            ) else {
                continue;
            };
            let (mut bound, mut apart) = (0usize, 0usize);
            for ((_, w, bw), (_, n, bn)) in with.iter().zip(without) {
                let set = &w.set;
                let ((kw, dw), (kn, dn)) = (w.rate(), n.rate());
                if kw < kn || dw != dn {
                    failures.push(format!(
                        "{set} {}: --rename-short recompiles {kw}/{dw} with smart-naming, \
                         {kn}/{dn} without",
                        variant.name
                    ));
                }
                for u in n.compiled_units.difference(&w.compiled_units) {
                    failures.push(format!(
                        "{set} {}: unit {u} compiles under --rename-short without \
                         smart-naming, not with it",
                        variant.name
                    ));
                }
                for f in w.forced.difference(&n.forced) {
                    failures.push(format!(
                        "{set} {}: {f} is forced under --rename-short with smart-naming only",
                        variant.name
                    ));
                }
                bound += w.compiled_units.len();
                for d in bn {
                    apart += 1;
                    println!(
                        "  {set} {}: field binding without smart-naming too: {d}",
                        variant.name
                    );
                }
                for d in bw.difference(bn) {
                    failures.push(format!(
                        "{set} {}: field binding with smart-naming: {d}",
                        variant.name
                    ));
                }
            }
            println!(
                "== {} --rename-short: field bindings compared over {bound} compiled units; \
                 {apart} differences without smart-naming too",
                variant.name
            );
        }
        for f in &failures {
            println!("!! {f}");
        }
        assert!(failures.is_empty(), "{} failures", failures.len());
    }
}
