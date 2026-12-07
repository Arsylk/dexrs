//! The reference-profile oracle (`docs/DECOMPILE.md` §13.5): the class files of every Java
//! fixture set's final recompilation round (§13.2) are dexed again with the variant's own
//! d8 or R8 mode and the set's `api`, `d8.flags` and `jvm.flags`; for every recompiled
//! method matched in both DEX files the test compares the multisets of invoke targets with
//! their kinds, field reads and writes, the types of `new-instance`, `new-array`,
//! `check-cast`, `instance-of` and `const-class`, string constants, catch-handler types, and
//! the counts of `monitor-enter` and `throw`. Calls of static methods that only access one
//! member (d8's accessors, and the same methods printed as ordinary ones) are followed to
//! what they access on both sides, and so are calls of a synthetic class's constructor
//! (R8's `RecordTag` among them) that only calls its superclass's no-argument constructor,
//! which R8 inlines in one build and not in the other; synthetic classes, and classes only
//! one of the two files defines (lambda, anonymous and helper classes printed under other
//! names), are compared by kind, not by name. Both files are lifted (`dexrs-lift`) and the profiles
//! read from the IR; the catch-handler types come from the code items' handler lists.
//!
//! Acceptance: at least 95% of recompiled methods have equal profiles in each variant;
//! every difference is listed. The threshold is asserted only with `DEXRS_ORACLE_ASSERT`.
//! `R8_JAR` overrides the R8 jar of the jadx distribution; without `d8` on `PATH` or the
//! R8 jar the test skips.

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
    use std::process::Command;

    use dexrs_container::{Artifact, DexEntry};
    use dexrs_ir::{ConstValue, Fuel, InvokeTarget, MethodIr, Op, Terminator};
    use dexrs_model::{FieldId, InvokeKind, MethodId, Program, TypeId};

    use super::common::{self, oracle};

    /// Equal profiles, compared methods and the differences of one set, or why it could
    /// not be dexed again.
    type SetProfiles = Result<(usize, usize, Vec<String>), String>;

    const R8_JAR: &str = "/opt/github/jadx/jadx-cli/build/install/jadx/lib/r8-9.5.28.jar";

    fn r8_jar() -> PathBuf {
        std::env::var_os("R8_JAR").map_or_else(|| PathBuf::from(R8_JAR), PathBuf::from)
    }

    fn class_files(dir: &Path) -> Vec<PathBuf> {
        let mut out = Vec::new();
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
                    out.push(p);
                }
            }
        }
        out.sort();
        out
    }

    /// Dexes `classes` with the variant's mode and the set's flags into `out`.
    fn redex(
        variant: &str,
        set: &str,
        classes: &Path,
        originals: &Path,
        out: &Path,
        jar: &Path,
    ) -> Result<PathBuf, String> {
        let files = class_files(classes);
        if files.is_empty() {
            return Err("no class files".to_owned());
        }
        std::fs::create_dir_all(out).unwrap();
        let api = dexrs_testkit::fixture_set_flags("java", set, "api")
            .first()
            .cloned()
            .unwrap_or_else(|| "26".to_owned());
        let d8_flags = dexrs_testkit::fixture_set_flags("java", set, "d8.flags");
        let jvm_flags = dexrs_testkit::fixture_set_flags("java", set, "jvm.flags");
        let lib = dexrs_testkit::android_jar().map_err(|e| e.clone())?;
        // The original classes of the removed units resolve what the recompiled ones still
        // reference; the classes recompiled are not on the class path, so that a set with
        // nothing removed is dexed exactly as the fixture build dexed it.
        let missing = out.with_extension("classpath");
        let _ = std::fs::remove_dir_all(&missing);
        std::fs::create_dir_all(&missing).unwrap();
        for f in class_files(originals) {
            let rel = f.strip_prefix(originals).unwrap();
            if !classes.join(rel).exists() {
                let to = missing.join(rel);
                std::fs::create_dir_all(to.parent().unwrap()).unwrap();
                std::fs::copy(&f, &to).unwrap();
            }
        }
        let originals = missing.as_path();
        let mut cmd = if variant == "r8" {
            let set_cfg = dexrs_testkit::fixture_src_dir("java", set).join("proguard.cfg");
            let pg = if set_cfg.exists() {
                set_cfg
            } else {
                dexrs_testkit::fixtures_dir().join("../src/java/r8-default.cfg")
            };
            let mut c = Command::new("java");
            c.args(&jvm_flags)
                .arg("-cp")
                .arg(jar)
                .arg("com.android.tools.r8.R8")
                .args(["--release", "--min-api", &api, "--no-minification", "--lib"])
                .arg(&lib)
                .arg("--pg-conf")
                .arg(pg)
                .arg("--classpath")
                .arg(originals);
            c
        } else {
            let mut c = Command::new("d8");
            for f in &jvm_flags {
                c.arg(format!("-J{}", f.trim_start_matches('-')));
            }
            c.arg(if variant == "d8-debug" {
                "--debug"
            } else {
                "--release"
            })
            .args(["--min-api", &api, "--lib"])
            .arg(&lib)
            .arg("--classpath")
            .arg(originals);
            c
        };
        cmd.args(&d8_flags).arg("--output").arg(out).args(&files);
        let o = cmd.output().map_err(|e| e.to_string())?;
        if !o.status.success() {
            return Err(String::from_utf8_lossy(&o.stderr).into_owned());
        }
        Ok(out.join("classes.dex"))
    }

    /// One DEX file's program and the IR of every method with code that lifts.
    struct Lifted<'a> {
        program: Program<'a>,
        irs: BTreeMap<MethodId, MethodIr>,
        /// Synthetic classes, and classes only one of the two files defines (lambda,
        /// anonymous and helper classes printed under other names): compared by kind.
        synthetic: BTreeSet<String>,
    }

    impl Lifted<'_> {
        fn type_text(&self, t: TypeId) -> String {
            let d = self.program.symbols().type_desc(t);
            if self.synthetic.contains(d) {
                "synthetic".to_owned()
            } else {
                d.to_owned()
            }
        }

        fn method_text(&self, m: MethodId) -> String {
            let s = self.program.symbols();
            let Some(sym) = s.get_method(m) else {
                return String::new();
            };
            let Some(proto) = s.get_proto(sym.proto) else {
                return String::new();
            };
            let params: Vec<String> = proto.params.iter().map(|&t| self.type_text(t)).collect();
            format!(
                "{}->{}({}){}",
                self.type_text(sym.class),
                s.get_string(sym.name).unwrap_or(""),
                params.concat(),
                self.type_text(proto.ret)
            )
        }

        fn field_text(&self, f: FieldId) -> String {
            let s = self.program.symbols();
            let Some(sym) = s.get_field(f) else {
                return String::new();
            };
            format!(
                "{}->{}:{}",
                self.type_text(sym.class),
                s.get_string(sym.name).unwrap_or(""),
                self.type_text(sym.ty)
            )
        }

        /// The profile entries of the references one instruction of `ir` makes: a `Text`
        /// constant by its content like a pool string, an `Extern` target as (class, name,
        /// descriptor) (`docs/DEOBF.md` §2.2).
        fn entries(&self, ir: &MethodIr, op: &Op, out: &mut Vec<String>) {
            let s = self.program.symbols();
            match op {
                Op::Invoke { kind, target, .. } => {
                    let name = format!("invoke-{}", format!("{kind:?}").to_lowercase());
                    match target {
                        InvokeTarget::Method(m) | InvokeTarget::Polymorphic { method: m, .. } => {
                            out.push(format!("{name} {}", self.method_text(*m)));
                        }
                        InvokeTarget::CallSite(_) => out.push(name),
                        InvokeTarget::Extern(x) => match ir.extern_method(*x) {
                            Some(e) => out.push(format!(
                                "{name} {}->{}{}",
                                self.type_text(e.class),
                                e.name,
                                e.descriptor
                            )),
                            None => out.push(name),
                        },
                    }
                }
                Op::InstanceGet { field, .. }
                | Op::StaticGet {
                    field: dexrs_ir::FieldTarget::Field(field),
                    ..
                } => {
                    out.push(format!("read {}", self.field_text(*field)));
                }
                // An extern field as (class, name, descriptor), like an extern call.
                Op::StaticGet {
                    field: dexrs_ir::FieldTarget::Extern(x),
                    ..
                } => match ir.extern_field(*x) {
                    Some(e) => out.push(format!(
                        "read {}->{}:{}",
                        self.type_text(e.class),
                        e.name,
                        e.descriptor
                    )),
                    None => out.push("read".to_owned()),
                },
                Op::InstancePut { field, .. } | Op::StaticPut { field, .. } => {
                    out.push(format!("write {}", self.field_text(*field)));
                }
                Op::NewInstance { ty, .. } => {
                    out.push(format!("new-instance {}", self.type_text(*ty)));
                }
                Op::NewArray { ty, .. } => out.push(format!("new-array {}", self.type_text(*ty))),
                Op::CheckCast { ty, .. } => out.push(format!("check-cast {}", self.type_text(*ty))),
                Op::InstanceOf { ty, .. } => {
                    out.push(format!("instance-of {}", self.type_text(*ty)));
                }
                Op::Const {
                    value: ConstValue::Class(ty),
                    ..
                } => out.push(format!("const-class {}", self.type_text(*ty))),
                Op::Const {
                    value: ConstValue::String(id),
                    ..
                } => out.push(format!("string {:?}", s.get_string(*id).unwrap_or(""))),
                Op::Const {
                    value: ConstValue::Text(t),
                    ..
                } => {
                    let text = ir
                        .text(*t)
                        .map(String::from_utf16_lossy)
                        .unwrap_or_default();
                    out.push(format!("string {text:?}"));
                }
                Op::MonitorEnter { .. } => out.push("monitor-enter".to_owned()),
                _ => {}
            }
        }
    }

    /// Lifts every method with code of the DEX file at `path`; `other` is the file it is
    /// compared with.
    fn lift_all<'a>(entries: &'a [DexEntry<'_>], other: &Path) -> Lifted<'a> {
        let (other, other_synthetic) = defined_classes(other);
        let program = common::program(entries, None);
        let s = program.symbols();
        let own: BTreeSet<String> = program
            .classes()
            .map(|c| s.type_desc(c.ty).to_owned())
            .collect();
        // Synthetic in either file (d8 marks the RecordTag it adds in one build and not in
        // another), or defined by one file only.
        let mut synthetic: BTreeSet<String> = program
            .classes()
            .filter(|c| c.access.is_synthetic())
            .map(|c| s.type_desc(c.ty).to_owned())
            .collect();
        synthetic.extend(other_synthetic);
        synthetic.extend(own.symmetric_difference(&other).cloned());
        let mut irs = BTreeMap::new();
        for c in program.classes() {
            for m in c.methods.iter().filter(|m| m.code.is_some()) {
                if let Ok(ir) = dexrs_lift::lift_method(&program, m.id, &mut Fuel::new(1 << 26)) {
                    irs.insert(m.id, ir);
                }
            }
        }
        Lifted {
            program,
            irs,
            synthetic,
        }
    }

    /// The profile of every non-synthetic method with code of a DEX file, by
    /// `class class->name descriptor`, from its lifted code: invoke targets with their
    /// kinds, field reads and writes, the types of `new-instance`, `new-array`,
    /// `check-cast`, `instance-of` and `const-class`, string constants, catch-handler types,
    /// and every `monitor-enter` and `throw`. A static call of an accessor (a static method
    /// whose code makes one reference, a call or a field access) counts as that reference,
    /// on both sides alike: javac compiles a printed accessor as an ordinary method.
    fn profiles(l: &Lifted<'_>) -> BTreeMap<String, Vec<String>> {
        let s = l.program.symbols();
        let accessors = accessors(l);
        let trivial = trivial_ctors(l);
        let mut out = BTreeMap::new();
        for c in l.program.classes() {
            for m in &c.methods {
                if m.access.is_synthetic() {
                    continue;
                }
                let Some(ir) = l.irs.get(&m.id) else {
                    continue;
                };
                let mut p = Vec::new();
                for inst in &ir.insts {
                    if let Op::Invoke {
                        kind: InvokeKind::Static,
                        target: InvokeTarget::Method(t),
                        ..
                    } = &inst.op
                    {
                        if let Some(inner) = accessors.get(t) {
                            p.push(inner.clone());
                            continue;
                        }
                    }
                    if let Op::Invoke {
                        kind: InvokeKind::Direct,
                        target: InvokeTarget::Method(t),
                        ..
                    } = &inst.op
                    {
                        if let Some(inner) = trivial.get(t) {
                            p.push(inner.clone());
                            continue;
                        }
                    }
                    l.entries(ir, &inst.op, &mut p);
                }
                for b in &ir.blocks {
                    if matches!(b.term, Terminator::Throw(_)) {
                        p.push("throw".to_owned());
                    }
                }
                // Catch-handler types from the code item, one per handler entry.
                if let Some(code) = m
                    .code
                    .and_then(|off| l.program.get_dex(c.dex)?.code(off).ok())
                {
                    let dex = l.program.get_dex(c.dex).unwrap();
                    for h in code.catch_handlers().iter().flatten() {
                        for (t, _) in h.catches() {
                            let d = dex
                                .type_desc(t)
                                .map(|x| x.to_string_lossy().into_owned())
                                .unwrap_or_default();
                            let d = if l.synthetic.contains(&d) {
                                "synthetic".to_owned()
                            } else {
                                d
                            };
                            p.push(format!("catch {d}"));
                        }
                        if h.catch_all().is_some() {
                            p.push("catch any".to_owned());
                        }
                    }
                }
                p.sort();
                let class = s.type_desc(c.ty);
                out.insert(format!("{class} {}", s.method_descriptor(m.id)), p);
            }
        }
        out
    }

    /// The classes a DEX file defines, and those of them that are synthetic.
    fn defined_classes(path: &Path) -> (BTreeSet<String>, BTreeSet<String>) {
        let artifact = Artifact::open(path).unwrap();
        let entries = artifact.dex_entries().unwrap();
        let (mut all, mut synthetic) = (BTreeSet::new(), BTreeSet::new());
        for e in &entries {
            let dex = e.open().unwrap();
            for d in &dex.class_defs() {
                let name = dex
                    .type_desc(d.class)
                    .map(|x| x.to_string_lossy().into_owned())
                    .unwrap_or_default();
                if d.access.is_synthetic() {
                    synthetic.insert(name.clone());
                }
                all.insert(name);
            }
        }
        (all, synthetic)
    }

    /// Constructors of synthetic classes (and of R8's `com.android.tools.r8.RecordTag`, which
    /// one build may mark synthetic and the other not) whose lifted code only calls the
    /// superclass's no-argument constructor, with the profile entry of that call. R8 inlines
    /// such a constructor into a record's in the original build (`Object.<init>` directly)
    /// but not when it shrinks the recompiled classes (`RecordTag.<init>`); both are the
    /// same code, so the call is followed to the superclass's on both sides alike.
    fn trivial_ctors(l: &Lifted<'_>) -> BTreeMap<MethodId, String> {
        let s = l.program.symbols();
        let mut out = BTreeMap::new();
        for c in l.program.classes() {
            let desc = s.type_desc(c.ty);
            if !(l.synthetic.contains(desc) || desc == "Lcom/android/tools/r8/RecordTag;") {
                continue;
            }
            let Some(sup) = c.superclass else {
                continue;
            };
            let super_init = format!("invoke-direct {}-><init>()V", l.type_text(sup));
            for m in &c.methods {
                if s.get_method(m.id).and_then(|x| s.get_string(x.name)) != Some("<init>") {
                    continue;
                }
                let Some(ir) = l.irs.get(&m.id) else {
                    continue;
                };
                let mut refs = Vec::new();
                for inst in &ir.insts {
                    l.entries(ir, &inst.op, &mut refs);
                }
                if refs == [super_init.as_str()] {
                    out.insert(m.id, super_init.clone());
                }
            }
        }
        out
    }

    /// Static methods whose lifted code makes one reference (a call or a field access):
    /// d8's accessors and the methods printed for them, with the profile entry of what they
    /// access.
    fn accessors(l: &Lifted<'_>) -> BTreeMap<MethodId, String> {
        let mut out = BTreeMap::new();
        for c in l.program.classes() {
            for m in c.methods.iter().filter(|m| m.access.is_static()) {
                let Some(ir) = l.irs.get(&m.id) else {
                    continue;
                };
                let mut refs = Vec::new();
                for inst in &ir.insts {
                    l.entries(ir, &inst.op, &mut refs);
                }
                let [only] = refs.as_slice() else {
                    continue;
                };
                if only.starts_with("invoke-")
                    || only.starts_with("read ")
                    || only.starts_with("write ")
                {
                    out.insert(m.id, only.clone());
                }
            }
        }
        out
    }

    #[test]
    #[ignore = "measurement: prints the oracle's numbers and asserts them only with \
                DEXRS_ORACLE_ASSERT; run with --run-ignored (docs/TESTING.md)"]
    fn reference_profiles() {
        let Some(inputs) = oracle::inputs("reference_profiles") else {
            return;
        };
        if Command::new("d8").arg("--version").output().is_err() || !r8_jar().exists() {
            println!("skipping reference_profiles: d8 or the R8 jar is missing");
            return;
        }
        let jar = r8_jar();
        let scratch = dexrs_testkit::ScratchDir::new("dexrs-profile");
        let mut failures = Vec::new();
        oracle::run_all(&inputs, scratch.path(), |variant, outcomes, originals| {
            println!("== variant {} ==", variant.name);
            let (mut equal, mut compared) = (0usize, 0usize);
            let results: Vec<(String, SetProfiles)> = std::thread::scope(|scope| {
                let handles: Vec<_> = outcomes
                    .iter()
                    .map(|o| {
                        let originals = &originals[&o.set];
                        let jar = &jar;
                        let dir = scratch.join("redex").join(variant.name).join(&o.set);
                        scope.spawn(move || {
                            let redexed = redex(
                                variant.name,
                                &o.set,
                                &o.final_classes,
                                originals,
                                &dir,
                                jar,
                            )?;
                            let fixture = dexrs_testkit::fixtures_dir().join(variant.dex(&o.set));
                            let (fa, ra) = (
                                Artifact::open(&fixture).unwrap(),
                                Artifact::open(&redexed).unwrap(),
                            );
                            let (fe, re) = (fa.dex_entries().unwrap(), ra.dex_entries().unwrap());
                            let original = profiles(&lift_all(&fe, &redexed));
                            let recompiled = profiles(&lift_all(&re, &fixture));
                            let mut diffs = Vec::new();
                            let (mut eq, mut n) = (0, 0);
                            for m in o.methods.iter().filter(|m| m.recompiles()) {
                                let key = method_key(&m.name);
                                let (Some(a), Some(b)) = (original.get(&key), recompiled.get(&key))
                                else {
                                    continue;
                                };
                                n += 1;
                                if a == b {
                                    eq += 1;
                                } else {
                                    diffs.push(format!("{key}: {}", multiset_diff(a, b)));
                                }
                            }
                            Ok((eq, n, diffs))
                        })
                    })
                    .collect();
                outcomes
                    .iter()
                    .zip(handles)
                    .map(|(o, h)| (o.set.clone(), h.join().unwrap()))
                    .collect()
            });
            for (set, r) in results {
                match r {
                    Ok((eq, n, diffs)) => {
                        println!("{set:14} equal {eq:4}/{n:4} ({:5.1}%)", oracle::pct(eq, n));
                        for d in &diffs {
                            println!("    {d}");
                        }
                        equal += eq;
                        compared += n;
                    }
                    Err(e) => {
                        println!("{set:14} redex failed: {}", e.lines().next().unwrap_or(""));
                        failures.push(format!("{} {set}: redex failed", variant.name));
                    }
                }
            }
            println!(
                "variant {}: {equal}/{compared} profiles equal ({:.1}%)",
                variant.name,
                oracle::pct(equal, compared)
            );
            if oracle::pct(equal, compared) < 95.0 {
                failures.push(format!(
                    "{}: {:.1}% < 95%",
                    variant.name,
                    oracle::pct(equal, compared)
                ));
            }
        });
        if !failures.is_empty() {
            println!("acceptance not met:\n  {}", failures.join("\n  "));
        }
        assert!(
            failures.is_empty() || !common::assert_thresholds(),
            "{failures:?}"
        );
    }

    /// `Lcom/x/Y;->m(I)V` as the profiles key it: `Lcom/x/Y; m(I)V`'s full descriptor.
    fn method_key(desc: &str) -> String {
        let class = desc.split("->").next().unwrap_or("");
        format!("{class} {desc}")
    }

    /// What `a` has that `b` lacks and the reverse.
    fn multiset_diff(a: &[String], b: &[String]) -> String {
        fn count(v: &[String]) -> BTreeMap<&str, i64> {
            let mut m: BTreeMap<&str, i64> = BTreeMap::new();
            for x in v {
                *m.entry(x.as_str()).or_default() += 1;
            }
            m
        }
        let (ca, cb) = (count(a), count(b));
        let keys: BTreeSet<&str> = ca.keys().chain(cb.keys()).copied().collect();
        let mut parts = Vec::new();
        for k in keys {
            let d = ca.get(k).copied().unwrap_or(0) - cb.get(k).copied().unwrap_or(0);
            if d > 0 {
                parts.push(format!("-{d} {k}"));
            } else if d < 0 {
                parts.push(format!("+{} {k}", -d));
            }
        }
        parts.join("; ")
    }
}
