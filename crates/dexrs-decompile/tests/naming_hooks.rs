//! The naming hooks' call sites (`docs/PLUGINS.md` §4.3), with test-only providers: the
//! plan asks a `NameProvider` only where the alias table would print a derived name, applies
//! its own rules and collision scheme to each proposal, names verified accessors after the
//! field aliases, and finish asks a `LocalNameProvider` before every print about exactly the
//! locals §4.3 lists, with the IR that defines their values. Providers that answer nothing
//! change no output.
//!
//! A field proposal is checked against the fields of the declaring class's hierarchy (an
//! export of generated classes whose static, interface, ambiguous and protected framework
//! fields all propose one name is compiled and run), proposals the short-name rule would
//! rename are ignored, anonymous classes are never asked about, and the proposal stages are
//! bounded on generated hostile inputs (a deep nesting chain of classes asked about, a class
//! with thousands of accessors, a deep superclass chain of accessors and fields).

mod common;

#[allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::print_stdout,
    reason = "test output and failures are the test's"
)]
mod tests {
    use std::collections::{BTreeMap, BTreeSet};
    use std::fmt::Write as _;
    use std::sync::Mutex;
    use std::time::{Duration, Instant};

    use dexrs_ast::{
        ClassNesting, LocalDecl, LocalRole, NameHint, RESTRICTED_IDENTIFIERS, is_java_identifier,
    };
    use dexrs_decompile::{DecompileError, DecompileOptions, Hooks};
    use dexrs_idioms::Plan;
    use dexrs_ir::MethodIr;
    use dexrs_model::{FieldId, MethodId, Program, TypeId};
    use dexrs_plugin::{Accessor, LocalNameProvider, NameProvider, NameView};

    use super::common;

    /// Plans `file` with `opts` and `hooks` and prints every unit, by path.
    fn texts(
        file: &str,
        opts: &DecompileOptions,
        hooks: &Hooks<'_>,
        f: impl FnOnce(&Program<'_>, &Plan),
    ) -> BTreeMap<String, String> {
        let path = dexrs_testkit::fixtures_dir().join(file);
        let artifact = common::open(&path);
        let entries = common::entries(&artifact);
        let program = common::program(&entries, Some(common::embedded()));
        let plan = dexrs_decompile::plan(&program, opts, hooks);
        f(&program, &plan);
        let units: Vec<_> = plan.unit_ids().collect();
        let mut out = BTreeMap::new();
        dexrs_decompile::decompile_units(&program, &plan, &units, opts, hooks, |u| {
            out.insert(u.path.clone(), u.text);
            Ok::<(), DecompileError>(())
        })
        .unwrap();
        out
    }

    /// A name provider that records what it is asked and answers from fixed tables.
    #[derive(Default)]
    struct Names {
        class: Option<&'static str>,
        field: Option<&'static str>,
        /// Whether `infers_accessors` says so.
        accessors: bool,
        /// Whether `accessor` names the field the body touches (else it answers nothing).
        answer_accessors: bool,
        asked_classes: Mutex<Vec<TypeId>>,
        asked_fields: Mutex<Vec<FieldId>>,
        asked_accessors: Mutex<Vec<MethodId>>,
    }

    impl NameProvider for Names {
        fn class_base(&self, _: &Program<'_>, ty: TypeId) -> Option<Box<str>> {
            self.asked_classes.lock().unwrap().push(ty);
            self.class.map(Into::into)
        }

        fn field_base(
            &self,
            _: &Program<'_>,
            names: &dyn NameView,
            f: FieldId,
        ) -> Option<Box<str>> {
            self.asked_fields.lock().unwrap().push(f);
            let _ = names;
            self.field.map(Into::into)
        }

        fn accessor(&self, p: &Program<'_>, m: MethodId, ir: &MethodIr) -> Option<Accessor> {
            self.asked_accessors.lock().unwrap().push(m);
            assert_eq!(ir.method, m, "the accessor's own IR");
            if !self.answer_accessors {
                return None;
            }
            // The field the body reads or writes, whatever the shape.
            let s = p.symbols();
            ir.insts.iter().find_map(|i| match i.op {
                dexrs_ir::Op::InstanceGet { field, .. }
                | dexrs_ir::Op::StaticGet {
                    field: dexrs_ir::FieldTarget::Field(field),
                    ..
                } => Some(Accessor {
                    field,
                    setter: false,
                }),
                dexrs_ir::Op::InstancePut { field, .. } | dexrs_ir::Op::StaticPut { field, .. } => {
                    let _ = s;
                    Some(Accessor {
                        field,
                        setter: true,
                    })
                }
                _ => None,
            })
        }

        fn infers_accessors(&self) -> bool {
            self.accessors
        }
    }

    /// A local name provider that records what it is asked and proposes `answer`, `None` for
    /// no proposal.
    #[derive(Default)]
    struct Locals {
        answer: Option<&'static str>,
        asked: Mutex<Vec<LocalDecl>>,
        mismatched: Mutex<Vec<String>>,
    }

    impl LocalNameProvider for Locals {
        fn propose(
            &self,
            program: &Program<'_>,
            _: &dyn NameView,
            ir: &MethodIr,
            decl: &LocalDecl,
        ) -> Option<Box<str>> {
            if let Some(o) = decl.origin {
                if o != ir.method {
                    self.mismatched.lock().unwrap().push(format!(
                        "origin {} but IR of {}",
                        program.symbols().method_descriptor(o),
                        program.symbols().method_descriptor(ir.method)
                    ));
                }
            }
            if decl.values.iter().any(|v| ir.value(*v).is_none()) {
                self.mismatched.lock().unwrap().push(format!(
                    "values {:?} outside the IR of {}",
                    decl.values,
                    program.symbols().method_descriptor(ir.method)
                ));
            }
            self.asked.lock().unwrap().push(decl.clone());
            self.answer.map(Into::into)
        }
    }

    fn hooks<'h>(names: Option<&'h Names>, locals: Option<&'h Locals>) -> Hooks<'h> {
        Hooks {
            names: names.map(|n| n as &dyn NameProvider),
            locals: locals.map(|l| l as &dyn LocalNameProvider),
            ..Hooks::none()
        }
    }

    fn opts(rename_short: bool) -> DecompileOptions {
        DecompileOptions {
            rename_short,
            ..DecompileOptions::default()
        }
    }

    #[test]
    fn providers_that_answer_nothing_change_nothing() {
        let names = Names {
            accessors: true,
            ..Names::default()
        };
        let locals = Locals::default();
        let silent = hooks(Some(&names), Some(&locals));
        let mut files: Vec<String> = Vec::new();
        for set in dexrs_testkit::java_fixture_sets() {
            for suffix in ["", ".release", ".r8"] {
                files.push(format!("java-{set}{suffix}.dex"));
            }
        }
        files.push("smali-naming.dex".to_owned());
        files.push("smali-misc.dex".to_owned());
        for file in &files {
            for rename_short in [false, true] {
                let o = opts(rename_short);
                let a = texts(file, &o, &Hooks::none(), |_, _| {});
                let b = texts(file, &o, &silent, |_, _| {});
                assert_eq!(a, b, "{file} rename_short {rename_short}");
            }
        }
        assert!(!locals.asked.lock().unwrap().is_empty());
        assert!(!names.asked_fields.lock().unwrap().is_empty());
        assert!(!names.asked_classes.lock().unwrap().is_empty());
        assert!(!names.asked_accessors.lock().unwrap().is_empty());
        assert_eq!(
            locals.mismatched.lock().unwrap().clone(),
            Vec::<String>::new()
        );
    }

    #[test]
    fn locals_are_asked_about_exactly_the_names_the_printer_would_not_take() {
        let locals = Locals {
            answer: Some("zzProposed"),
            ..Locals::default()
        };
        let h = hooks(None, Some(&locals));
        let out = texts("java-naming.dex", &opts(false), &h, |_, _| {});
        let asked = locals.asked.lock().unwrap().clone();
        assert!(!asked.is_empty());
        for d in &asked {
            assert!(!matches!(d.role, LocalRole::Captured(_)), "{d:?}");
            assert!(!matches!(d.name_hint, Some(NameHint::Proposed(_))), "{d:?}");
        }
        // The debug variant's `var` and `record` are asked about; `first` and `second` not.
        let locals_text = &out["fx/java/naming/Locals.java"];
        assert!(locals_text.contains("AtomicInteger zzProposed = new AtomicInteger(n);"));
        assert!(locals_text.contains("Properties zzProposed2 = new Properties();"));
        assert!(locals_text.contains("String first = a.trim();"));
        assert_eq!(
            locals.mismatched.lock().unwrap().clone(),
            Vec::<String>::new()
        );
        // In the release variant every local is asked about, and the proposal is the base the
        // printer numbers.
        let release = Locals {
            answer: Some("zz"),
            ..Locals::default()
        };
        let h = hooks(None, Some(&release));
        let out = texts("java-naming.release.dex", &opts(false), &h, |_, _| {});
        let text = &out["fx/java/naming/Locals.java"];
        assert!(text.contains("String zz = a.trim();"), "{text}");
        assert!(text.contains("String zz2 = b.trim();"), "{text}");
    }

    #[test]
    fn a_hint_the_printer_takes_is_never_asked_about() {
        let locals = Locals::default();
        let h = hooks(None, Some(&locals));
        let mut taken: Vec<String> = Vec::new();
        texts("java-naming.dex", &opts(false), &h, |_, _| {});
        let path = dexrs_testkit::fixtures_dir().join("java-naming.dex");
        let artifact = common::open(&path);
        let entries = common::entries(&artifact);
        let program = common::program(&entries, Some(common::embedded()));
        let s = program.symbols();
        for d in locals.asked.lock().unwrap().iter() {
            if let Some(NameHint::Dex(h)) = &d.name_hint {
                let n = s.get_string(*h).unwrap_or("");
                if is_java_identifier(n) && !RESTRICTED_IDENTIFIERS.contains(&n) {
                    taken.push(n.to_owned());
                }
            }
        }
        assert_eq!(taken, Vec::<String>::new());
    }

    #[test]
    fn an_invalid_local_proposal_is_ignored_by_the_printer() {
        for bad in ["1bad", "var", "class", "a-b"] {
            let locals = Locals {
                answer: Some(bad),
                ..Locals::default()
            };
            let h = hooks(None, Some(&locals));
            let with = texts("java-naming.release.dex", &opts(false), &h, |_, _| {});
            let without = texts(
                "java-naming.release.dex",
                &opts(false),
                &Hooks::none(),
                |_, _| {},
            );
            assert_eq!(with, without, "{bad}");
        }
    }

    /// The printed simple name of the class renamed from binary name `original` (dotted).
    fn renamed_class(texts: &BTreeMap<String, String>, original: &str) -> String {
        let marker = format!("/* renamed from: {original} */");
        for text in texts.values() {
            let mut lines = text.lines();
            while let Some(l) = lines.next() {
                if l.trim() == marker {
                    let decl = lines.next().unwrap();
                    let at = decl
                        .find("class ")
                        .or_else(|| decl.find("interface "))
                        .unwrap();
                    let rest = &decl[at..];
                    return rest.split_whitespace().nth(1).unwrap().to_owned();
                }
            }
        }
        panic!("no class renamed from {original}");
    }

    #[test]
    fn class_proposals_follow_the_tables_rules_and_ladder() {
        // Every renamed class proposes `Thing`: the first in TypeId order takes it, the next
        // its number, and the derived name stays for none (each number differs).
        let names = Names {
            class: Some("Thing"),
            ..Names::default()
        };
        let h = hooks(Some(&names), None);
        let out = texts("java-naming.release.dex", &opts(true), &h, |_, _| {});
        let mut printed: Vec<String> = ["ab", "ac", "ae", "Ov", "P4", "C4", "Va"]
            .iter()
            .map(|c| renamed_class(&out, &format!("fx.java.naming.{c}")))
            .collect();
        printed.sort();
        assert_eq!(
            printed.iter().filter(|p| *p == "Thing").count(),
            1,
            "{printed:?}"
        );
        for p in &printed {
            assert!(p.starts_with("Thing"), "{p}");
        }
        // The nested class's scope is its siblings and enclosing classes, not the package.
        assert_eq!(
            renamed_class(&out, "fx.java.naming.Members$q"),
            "Thing",
            "a nested class's proposal is checked in its own scope"
        );
        // Ignored proposals (not an identifier, a keyword, a restricted identifier, and for
        // the nested class its enclosing class's name) leave the derived name; one colliding
        // with an original name of the package takes its number.
        for (bad, want_prefix) in [
            ("1x", "C"),
            ("class", "C"),
            ("record", "C"),
            ("Worker", "Worker"),
            ("Members", "Members"),
        ] {
            let names = Names {
                class: Some(bad),
                ..Names::default()
            };
            let h = hooks(Some(&names), None);
            let mut number = 0;
            let out = texts("java-naming.release.dex", &opts(true), &h, |program, _| {
                number = common::class_named(program, "fx/java/naming/ac").0;
            });
            let ac = renamed_class(&out, "fx.java.naming.ac");
            assert!(ac.starts_with(want_prefix), "{bad}: {ac}");
            assert_ne!(ac, bad, "{bad}");
            let q = renamed_class(&out, "fx.java.naming.Members$q");
            let derived =
                |n: &str| n.starts_with('C') && n[1..].bytes().all(|b| b.is_ascii_digit());
            match bad {
                // Another top-level class of the package is called that: the class's number.
                "Worker" | "Members" => assert_eq!(ac, format!("{bad}{number}"), "{bad}"),
                _ => assert!(derived(&ac), "{bad}: {ac}"),
            }
            match bad {
                // A nested class's scope is its siblings, which do not hold `Worker`.
                "Worker" => assert_eq!(q, "Worker", "{bad}"),
                // Named like its enclosing class, or invalid: ignored.
                _ => assert!(derived(&q), "{bad}: {q}"),
            }
        }
    }

    #[test]
    fn field_proposals_follow_the_tables_rules_and_ladder() {
        let names = Names {
            field: Some("count"),
            ..Names::default()
        };
        let h = hooks(Some(&names), None);
        let mut constants: Vec<FieldId> = Vec::new();
        let out = texts("java-naming.release.dex", &opts(true), &h, |program, _| {
            for c in program.classes() {
                for f in &c.fields {
                    if c.access.is_enum() && f.access.is_static() && f.access.is_enum() {
                        constants.push(f.id);
                    }
                }
            }
        });
        let names_of = field_names(&out["fx/java/naming/Members.java"]);
        // Three renamed fields of one class: `count`, then `count<id>` twice.
        assert_eq!(
            names_of.iter().filter(|n| *n == "count").count(),
            1,
            "{names_of:?}"
        );
        assert_eq!(
            names_of
                .iter()
                .filter(|n| n.len() > 5
                    && n.starts_with("count")
                    && n[5..].bytes().all(|b| b.is_ascii_digit()))
                .count(),
            2,
            "{names_of:?}"
        );
        // No enum constant is ever asked about.
        let asked = names.asked_fields.lock().unwrap().clone();
        assert!(!asked.is_empty());
        assert!(asked.iter().all(|f| !constants.contains(f)));
        // A proposal named like a root package used in the field's scope is ignored: the
        // fields keep their derived names.
        let names = Names {
            field: Some("java"),
            ..Names::default()
        };
        let h = hooks(Some(&names), None);
        let out = texts("java-naming.release.dex", &opts(true), &h, |_, _| {});
        let names_of = field_names(&out["fx/java/naming/Members.java"]);
        assert!(
            !names_of.iter().any(|n| n.starts_with("java")),
            "{names_of:?}"
        );
        assert_eq!(
            names_of
                .iter()
                .filter(|n| n.len() > 1
                    && n.starts_with('f')
                    && n[1..].bytes().all(|b| b.is_ascii_digit()))
                .count(),
            3,
            "{names_of:?}"
        );
    }

    /// The names of the fields a class's text declares at its first indentation.
    fn field_names(text: &str) -> Vec<String> {
        text.lines()
            .filter(|l| l.starts_with("    ") && !l.starts_with("     "))
            .filter(|l| l.trim_end().ends_with(';') && !l.contains('('))
            .filter_map(|l| {
                let decl = l.trim().trim_end_matches(';');
                let decl = decl.split(" = ").next()?;
                decl.rsplit(' ').next().map(str::to_owned)
            })
            .collect()
    }

    #[test]
    fn accessors_are_asked_about_single_renamed_methods_only() {
        let names = Names {
            accessors: true,
            answer_accessors: true,
            ..Names::default()
        };
        let h = hooks(Some(&names), None);
        let mut groups_of_two: BTreeSet<MethodId> = BTreeSet::new();
        let out = texts("java-naming.release.dex", &opts(true), &h, |program, _| {
            let s = program.symbols();
            for c in program.classes() {
                let name = common::binary(program, c.ty);
                if name.ends_with("/Base1") || name.ends_with("/Sub1") {
                    for m in &c.methods {
                        if s.get_method(m.id).and_then(|x| s.get_string(x.name)) == Some("a") {
                            groups_of_two.insert(m.id);
                        }
                    }
                }
            }
        });
        let asked: BTreeSet<MethodId> = names
            .asked_accessors
            .lock()
            .unwrap()
            .iter()
            .copied()
            .collect();
        assert_eq!(groups_of_two.len(), 2);
        assert!(
            asked.is_disjoint(&groups_of_two),
            "a method of a group of two was asked about"
        );
        // The test provider calls Box.a and Box.b accessors of `value`.
        let b = &out["fx/java/naming/Box.java"];
        assert!(b.contains("String getValue() {"), "{b}");
        assert!(b.contains("void setValue(String v) {"), "{b}");
        // Without accessors the provider is never asked, and no IR is read for it.
        let names = Names::default();
        let h = hooks(Some(&names), None);
        let out = texts("java-naming.release.dex", &opts(true), &h, |_, _| {});
        assert!(names.asked_accessors.lock().unwrap().is_empty());
        assert!(!out["fx/java/naming/Box.java"].contains("getValue"));
    }

    #[test]
    fn locals_are_asked_before_every_print_and_answer_alike() {
        // Two exports of one plan give the same text: asking again gives the same answer.
        let locals = Locals {
            answer: Some("zz"),
            ..Locals::default()
        };
        let h = hooks(None, Some(&locals));
        let a = texts("java-loops.release.dex", &opts(false), &h, |_, _| {});
        let first = locals.asked.lock().unwrap().len();
        let b = texts("java-loops.release.dex", &opts(false), &h, |_, _| {});
        assert_eq!(a, b);
        assert_eq!(locals.asked.lock().unwrap().len(), 2 * first);
        assert_eq!(
            locals.mismatched.lock().unwrap().clone(),
            Vec::<String>::new()
        );
    }

    /// A name provider that proposes a field name by the field's type descriptor, and a
    /// class name for every class asked about.
    #[derive(Default)]
    struct ByType {
        fields: &'static [(&'static str, &'static str)],
        class: Option<&'static str>,
    }

    impl NameProvider for ByType {
        fn class_base(&self, _: &Program<'_>, _: TypeId) -> Option<Box<str>> {
            self.class.map(Into::into)
        }

        fn field_base(&self, p: &Program<'_>, _: &dyn NameView, f: FieldId) -> Option<Box<str>> {
            let s = p.symbols();
            let ty = s.type_desc(s.get_field(f)?.ty);
            self.fields
                .iter()
                .find(|(desc, _)| *desc == ty)
                .map(|(_, name)| (*name).into())
        }

        fn accessor(&self, _: &Program<'_>, _: MethodId, _: &MethodIr) -> Option<Accessor> {
            None
        }

        fn infers_accessors(&self) -> bool {
            false
        }
    }

    /// One generated class: its file name and smali text.
    fn class(name: &str, body: &str) -> (String, String) {
        (format!("{}.smali", name.replace('/', "_")), body.to_owned())
    }

    /// Assembles `classes`, joins the embedded framework when `framework`, plans with `opts`
    /// and each of `hooks` in turn, and runs `f` on the program, the index of the hooks, the
    /// plan and the time `plan()` took; nothing when smali cannot run.
    fn with_generated(
        name: &str,
        classes: &[(String, String)],
        framework: bool,
        opts: &DecompileOptions,
        hooks: &[&Hooks<'_>],
        mut f: impl FnMut(&Program<'_>, usize, &Plan, Duration),
    ) {
        let Some((_scratch, dex)) = common::smali::assemble(name, classes) else {
            return;
        };
        let artifact = common::open(&dex);
        let entries = common::entries(&artifact);
        let program = common::program(&entries, framework.then(common::embedded));
        for (k, h) in hooks.iter().enumerate() {
            let start = Instant::now();
            let plan = dexrs_decompile::plan(&program, opts, h);
            let t = start.elapsed();
            println!(
                "{name}: {} classes, plan {:.2} s with hooks {k}",
                program.class_count(),
                t.as_secs_f64()
            );
            f(&program, k, &plan, t);
        }
    }

    /// Every unit of `plan` printed, by path.
    fn printed(
        program: &Program<'_>,
        plan: &Plan,
        opts: &DecompileOptions,
        hooks: &Hooks<'_>,
    ) -> BTreeMap<String, String> {
        let units: Vec<_> = plan.unit_ids().collect();
        let mut out = BTreeMap::new();
        dexrs_decompile::decompile_units(program, plan, &units, opts, hooks, |u| {
            out.insert(u.path.clone(), u.text);
            Ok::<(), DecompileError>(())
        })
        .unwrap();
        out
    }

    /// A static class field with a `<clinit>` storing `value` into it, as smali.
    fn static_string(class: &str, field: &str, value: &str, finals: bool) -> String {
        let access = if finals {
            "public static final"
        } else {
            "static"
        };
        format!(
            ".field {access} {field}:Ljava/lang/String;\n\n\
             .method static constructor <clinit>()V\n    .registers 1\n    \
             const-string v0, \"{value}\"\n    \
             sput-object v0, L{class};->{field}:Ljava/lang/String;\n    return-void\n.end method\n"
        )
    }

    /// Classes whose renamed fields (keywords, so the table renames them without
    /// `--rename-short`) all propose one name per type, across hierarchies: a static field
    /// of a superclass read through the subclass (`p9/S`, `p9/C`), an interface field read
    /// through an implementing class (`p9/I`, `p9/D`), a field of a superclass and one of an
    /// interface that one class inherits both (`p9/X`, `p9/J`, `p9/Y`), and a field of a
    /// `FilterInputStream` subclass proposing `in`, the superclass's protected field
    /// (`p9/W`). `p9/Main` prints what each reads.
    fn hierarchy_fields() -> Vec<(String, String)> {
        let concat = "invoke-virtual {v0, v1}, Ljava/lang/String;->concat(Ljava/lang/String;)\
                      Ljava/lang/String;\n    move-result-object v0\n    return-object v0\n";
        let object_init = ".method public constructor <init>()V\n    .registers 1\n    \
                           invoke-direct {p0}, Ljava/lang/Object;-><init>()V\n    return-void\n\
                           .end method\n";
        vec![
            class(
                "p9/S",
                &format!(
                    ".class public Lp9/S;\n.super Ljava/lang/Object;\n\n{}",
                    static_string("p9/S", "if", "S.if", false)
                ),
            ),
            class(
                "p9/C",
                &format!(
                    ".class public Lp9/C;\n.super Lp9/S;\n\n{}\n\
                     .method public static show()Ljava/lang/String;\n    .registers 2\n    \
                     sget-object v0, Lp9/C;->if:Ljava/lang/String;\n    \
                     sget-object v1, Lp9/C;->do:Ljava/lang/String;\n    {concat}.end method\n",
                    static_string("p9/C", "do", "C.do", false)
                ),
            ),
            class(
                "p9/I",
                &format!(
                    ".class public abstract interface Lp9/I;\n.super Ljava/lang/Object;\n\n{}",
                    static_string("p9/I", "for", "I.for", true)
                ),
            ),
            class(
                "p9/D",
                &format!(
                    ".class public Lp9/D;\n.super Ljava/lang/Object;\n.implements Lp9/I;\n\n{}\n\
                     .method public static show()Ljava/lang/String;\n    .registers 2\n    \
                     sget-object v0, Lp9/D;->for:Ljava/lang/String;\n    \
                     sget-object v1, Lp9/D;->while:Ljava/lang/String;\n    {concat}.end method\n",
                    static_string("p9/D", "while", "D.while", false)
                ),
            ),
            class(
                "p9/X",
                ".class public Lp9/X;\n.super Ljava/lang/Object;\n\n\
                 .field public new:Ljava/lang/String;\n\n\
                 .method public constructor <init>()V\n    .registers 2\n    \
                 invoke-direct {p0}, Ljava/lang/Object;-><init>()V\n    \
                 const-string v0, \"X.new\"\n    \
                 iput-object v0, p0, Lp9/X;->new:Ljava/lang/String;\n    return-void\n\
                 .end method\n",
            ),
            class(
                "p9/J",
                &format!(
                    ".class public abstract interface Lp9/J;\n.super Ljava/lang/Object;\n\n{}",
                    static_string("p9/J", "try", "J.try", true)
                ),
            ),
            class(
                "p9/Y",
                &format!(
                    ".class public Lp9/Y;\n.super Lp9/X;\n.implements Lp9/J;\n\n\
                     .method public constructor <init>()V\n    .registers 1\n    \
                     invoke-direct {{p0}}, Lp9/X;-><init>()V\n    return-void\n.end method\n\n\
                     .method public show()Ljava/lang/String;\n    .registers 3\n    \
                     iget-object v0, p0, Lp9/Y;->new:Ljava/lang/String;\n    \
                     sget-object v1, Lp9/Y;->try:Ljava/lang/String;\n    {concat}.end method\n"
                ),
            ),
            class(
                "p9/W",
                ".class public Lp9/W;\n.super Ljava/io/FilterInputStream;\n\n\
                 .field public case:Ljava/io/InputStream;\n\n\
                 .method public constructor <init>(Ljava/io/InputStream;Ljava/io/InputStream;)V\n    \
                 .registers 3\n    \
                 invoke-direct {p0, p1}, Ljava/io/FilterInputStream;-><init>(Ljava/io/InputStream;)V\n    \
                 iput-object p2, p0, Lp9/W;->case:Ljava/io/InputStream;\n    return-void\n\
                 .end method\n\n\
                 .method public both()I\n    .registers 3\n    \
                 iget-object v0, p0, Lp9/W;->in:Ljava/io/InputStream;\n    \
                 invoke-virtual {v0}, Ljava/io/InputStream;->read()I\n    move-result v0\n    \
                 mul-int/lit8 v0, v0, 0xa\n    \
                 iget-object v1, p0, Lp9/W;->case:Ljava/io/InputStream;\n    \
                 invoke-virtual {v1}, Ljava/io/InputStream;->read()I\n    move-result v1\n    \
                 add-int/2addr v0, v1\n    return v0\n.end method\n",
            ),
            class(
                "p9/Main",
                &format!(
                    ".class public Lp9/Main;\n.super Ljava/lang/Object;\n\n{object_init}\n\
                     .method public static stream(I)Ljava/io/InputStream;\n    .registers 4\n    \
                     const/4 v0, 1\n    new-array v0, v0, [B\n    const/4 v1, 0\n    \
                     int-to-byte v2, p0\n    aput-byte v2, v0, v1\n    \
                     new-instance v1, Ljava/io/ByteArrayInputStream;\n    \
                     invoke-direct {{v1, v0}}, Ljava/io/ByteArrayInputStream;-><init>([B)V\n    \
                     return-object v1\n.end method\n\n\
                     .method public static main([Ljava/lang/String;)V\n    .registers 6\n    \
                     sget-object v0, Ljava/lang/System;->out:Ljava/io/PrintStream;\n    \
                     invoke-static {{}}, Lp9/C;->show()Ljava/lang/String;\n    \
                     move-result-object v1\n    \
                     invoke-virtual {{v0, v1}}, Ljava/io/PrintStream;->println(Ljava/lang/String;)V\n    \
                     invoke-static {{}}, Lp9/D;->show()Ljava/lang/String;\n    \
                     move-result-object v1\n    \
                     invoke-virtual {{v0, v1}}, Ljava/io/PrintStream;->println(Ljava/lang/String;)V\n    \
                     new-instance v1, Lp9/Y;\n    invoke-direct {{v1}}, Lp9/Y;-><init>()V\n    \
                     invoke-virtual {{v1}}, Lp9/Y;->show()Ljava/lang/String;\n    \
                     move-result-object v1\n    \
                     invoke-virtual {{v0, v1}}, Ljava/io/PrintStream;->println(Ljava/lang/String;)V\n    \
                     const/4 v2, 7\n    \
                     invoke-static {{v2}}, Lp9/Main;->stream(I)Ljava/io/InputStream;\n    \
                     move-result-object v2\n    const/4 v3, 2\n    \
                     invoke-static {{v3}}, Lp9/Main;->stream(I)Ljava/io/InputStream;\n    \
                     move-result-object v3\n    new-instance v1, Lp9/W;\n    \
                     invoke-direct {{v1, v2, v3}}, Lp9/W;-><init>(Ljava/io/InputStream;Ljava/io/InputStream;)V\n    \
                     invoke-virtual {{v1}}, Lp9/W;->both()I\n    move-result v1\n    \
                     invoke-virtual {{v0, v1}}, Ljava/io/PrintStream;->println(I)V\n    \
                     return-void\n.end method\n"
                ),
            ),
        ]
    }

    /// The printed name of field `name` of class `class` (a descriptor).
    fn field_alias(
        program: &Program<'_>,
        plan: &Plan,
        class: &str,
        name: &str,
        ty: &str,
    ) -> String {
        let s = program.symbols();
        let c = s.lookup_type(class).unwrap();
        let t = s.lookup_type(ty).unwrap();
        let f = s.lookup_field(c, name, t).unwrap();
        plan.aliases().field_name(s, f).to_owned()
    }

    #[test]
    fn field_proposals_are_checked_against_the_declaring_class_hierarchy() {
        let provider = ByType {
            fields: &[
                ("Ljava/lang/String;", "str"),
                ("Ljava/io/InputStream;", "in"),
            ],
            class: None,
        };
        let h = Hooks {
            names: Some(&provider),
            ..Hooks::none()
        };
        let o = opts(false);
        let mut outputs: Vec<String> = Vec::new();
        let all = [&Hooks::none(), &h];
        with_generated(
            "hierarchy-fields",
            &hierarchy_fields(),
            true,
            &o,
            &all,
            |program, k, plan, _| {
                let hooks = all[k];
                {
                    let string = "Ljava/lang/String;";
                    let pairs = [
                        ("Lp9/S;", "if", "Lp9/C;", "do"),
                        ("Lp9/I;", "for", "Lp9/D;", "while"),
                        ("Lp9/X;", "new", "Lp9/J;", "try"),
                    ];
                    for (a, fa, b, fb) in pairs {
                        let x = field_alias(program, plan, a, fa, string);
                        let y = field_alias(program, plan, b, fb, string);
                        assert_ne!(x, y, "{a}.{fa} and {b}.{fb} print alike");
                        if hooks.names.is_some() {
                            // One takes the base, the other its numbered form.
                            assert!(x.starts_with("str") && y.starts_with("str"), "{x} {y}");
                            assert!(x == "str" || y == "str", "{x} {y}");
                        }
                    }
                    let wrapped =
                        field_alias(program, plan, "Lp9/W;", "case", "Ljava/io/InputStream;");
                    assert_ne!(wrapped, "in", "the framework superclass's protected field");
                    if hooks.names.is_some() {
                        assert!(wrapped.starts_with("in"), "{wrapped}");
                    }
                    let texts = printed(program, plan, &o, hooks);
                    let sources: Vec<(&str, &str)> = texts
                        .iter()
                        .map(|(p, t)| (p.as_str(), t.as_str()))
                        .collect();
                    match common::java_run("hierarchy-fields", &sources, "p9.Main") {
                        None => {}
                        Some(Ok(out)) => outputs.push(out),
                        Some(Err(e)) => panic!("{e}\n{texts:#?}"),
                    }
                }
            },
        );
        // Each read binds to the field it reads in the bytecode, with and without the
        // proposals.
        for out in &outputs {
            assert_eq!(out, "S.ifC.do\nI.forD.while\nX.newJ.try\n72\n");
        }
    }

    #[test]
    fn anonymous_classes_are_never_asked_about() {
        let names = Names {
            class: Some("Thing"),
            ..Names::default()
        };
        let h = hooks(Some(&names), None);
        let mut anonymous = 0usize;
        for suffix in ["", ".release", ".r8"] {
            let file = format!("java-inner{suffix}.dex");
            names.asked_classes.lock().unwrap().clear();
            let path = dexrs_testkit::fixtures_dir().join(&file);
            let artifact = common::open(&path);
            let entries = common::entries(&artifact);
            let program = common::program(&entries, Some(common::embedded()));
            let plan = dexrs_decompile::plan(&program, &opts(true), &h);
            let aliases = plan.aliases();
            for c in program.classes() {
                if aliases
                    .class(c.ty)
                    .is_some_and(|a| a.nesting == ClassNesting::Anonymous)
                {
                    anonymous += 1;
                }
            }
            let asked = names.asked_classes.lock().unwrap().clone();
            assert!(!asked.is_empty(), "{file}: no class asked about");
            for ty in asked {
                let nesting = aliases.class(ty).map(|a| a.nesting);
                assert_ne!(
                    nesting,
                    Some(ClassNesting::Anonymous),
                    "{file}: asked about anonymous {}",
                    common::binary(&program, ty)
                );
            }
        }
        assert!(anonymous > 0, "no anonymous class in the inner set");
    }

    /// A class `h/Acc` with two instance fields named with 61 and 62 characters, and two
    /// methods `a()I` and `b()I` returning them: under `--rename-short` the methods are
    /// renamed, and their accessor names would have 64 and 65 characters.
    fn long_accessors() -> Vec<(String, String)> {
        let f61 = format!("x{}", "y".repeat(60));
        let f62 = format!("x{}", "y".repeat(61));
        vec![class(
            "h/Acc",
            &format!(
                ".class public Lh/Acc;\n.super Ljava/lang/Object;\n\n\
                 .field public {f61}:I\n.field public {f62}:I\n\n\
                 .method public a()I\n    .registers 2\n    \
                 iget v0, p0, Lh/Acc;->{f61}:I\n    return v0\n.end method\n\n\
                 .method public b()I\n    .registers 2\n    \
                 iget v0, p0, Lh/Acc;->{f62}:I\n    return v0\n.end method\n"
            ),
        )]
    }

    #[test]
    fn proposals_the_short_name_rule_would_rename_are_ignored() {
        // Fields: `l` is short, so under --rename-short the proposal is ignored and the
        // derived name stays; `count` is not.
        for (proposal, kept) in [("l", false), ("count", true)] {
            let names = Names {
                field: Some(proposal),
                ..Names::default()
            };
            let h = hooks(Some(&names), None);
            let out = texts("java-naming.release.dex", &opts(true), &h, |_, _| {});
            let names_of = field_names(&out["fx/java/naming/Members.java"]);
            let derived = names_of
                .iter()
                .filter(|n| {
                    n.len() > 1 && n.starts_with('f') && n[1..].bytes().all(|b| b.is_ascii_digit())
                })
                .count();
            assert_eq!(
                derived,
                if kept { 0 } else { 3 },
                "{proposal}: {names_of:?}"
            );
            assert!(!names_of.iter().any(|n| n == "l"), "{names_of:?}");
        }
        // Classes: `Ab` is short.
        let names = Names {
            class: Some("Ab"),
            ..Names::default()
        };
        let h = hooks(Some(&names), None);
        let out = texts("java-naming.release.dex", &opts(true), &h, |_, _| {});
        let ac = renamed_class(&out, "fx.java.naming.ac");
        assert!(
            ac.starts_with('C') && ac[1..].bytes().all(|b| b.is_ascii_digit()),
            "{ac}"
        );
        // Accessors: `get` and a 62-character field name is longer than 64; with 61 it is
        // not.
        let names = Names {
            accessors: true,
            answer_accessors: true,
            ..Names::default()
        };
        let h = hooks(Some(&names), None);
        with_generated(
            "long-accessors",
            &long_accessors(),
            true,
            &opts(true),
            &[&h],
            |program, _, plan, _| {
                let s = program.symbols();
                let a = s.lookup_method_desc("Lh/Acc;->a()I").unwrap();
                let b = s.lookup_method_desc("Lh/Acc;->b()I").unwrap();
                let name_a = plan.aliases().method_name(s, a);
                let name_b = plan.aliases().method_name(s, b);
                assert_eq!(name_a, format!("getX{}", "y".repeat(60)));
                assert_eq!(name_b, format!("m{}", b.0), "a 65-character accessor name");
            },
        );
    }

    /// `h/Top` and a chain of `n` abstract classes `h/c<i>` implementing `Runnable`, each
    /// nested in the previous (the first in `h/Top`) and named `do`, a keyword: the class
    /// rules rename each one, and the provider is asked about every one of them.
    fn runnable_chain(n: usize) -> Vec<(String, String)> {
        let mut out = vec![class(
            "h/Top",
            ".class public Lh/Top;\n.super Ljava/lang/Object;\n",
        )];
        for i in 1..=n {
            let outer = if i == 1 {
                "Lh/Top;".to_owned()
            } else {
                format!("Lh/c{};", i - 1)
            };
            let mut c = format!(
                ".class public abstract Lh/c{i};\n.super Ljava/lang/Object;\n\
                 .implements Ljava/lang/Runnable;\n"
            );
            let _ = write!(
                c,
                ".annotation system Ldalvik/annotation/EnclosingClass;\n    value = {outer}\n\
                 .end annotation\n.annotation system Ldalvik/annotation/InnerClass;\n    \
                 accessFlags = 0x409\n    name = \"do\"\n.end annotation\n"
            );
            out.push(class(&format!("h/c{i}"), &c));
        }
        out
    }

    #[test]
    fn class_proposals_on_a_deep_nesting_chain_cost_linear_time() {
        // Each proposal walked the whole subtree of its class before checking the name: a
        // release build took 1.78 s at 2,000 classes and 31.7 s at 8,000 with the provider,
        // 0.16 s and 0.51 s without.
        let names = Names {
            class: Some("RunnableImpl"),
            ..Names::default()
        };
        let h = hooks(Some(&names), None);
        let mut times = Vec::new();
        for n in [2_000, 8_000] {
            let tag = format!("runnable-chain-{n}");
            let mut base = Duration::ZERO;
            let all = [&Hooks::none(), &h];
            with_generated(
                &tag,
                &runnable_chain(n),
                false,
                &opts(false),
                &all,
                |program, k, plan, t| {
                    if k == 0 {
                        base = t;
                        return;
                    }
                    // The first class in TypeId order takes the base. Every class of the
                    // chain encloses or is nested in every other, so no two may print alike.
                    let s = program.symbols();
                    let names: Vec<String> = (1..=n)
                        .map(|i| {
                            let ty = s.lookup_type(&format!("Lh/c{i};")).unwrap();
                            plan.aliases().class_name(s, ty).simple.into_owned()
                        })
                        .collect();
                    let distinct: BTreeSet<&String> = names.iter().collect();
                    assert_eq!(distinct.len(), n, "two classes of the chain print alike");
                    assert_eq!(
                        names.iter().filter(|x| *x == "RunnableImpl").count(),
                        1,
                        "one class takes the base"
                    );
                    assert!(!distinct.contains(&"Top".to_owned()));
                    times.push((base, t));
                },
            );
        }
        if let [(b1, t1), (b2, t2)] = times[..] {
            let (o1, o2) = (t1.saturating_sub(b1), t2.saturating_sub(b2));
            println!("runnable chain: the provider added {o1:?} at 2,000 and {o2:?} at 8,000");
            assert!(
                o2 < o1.saturating_mul(8) + Duration::from_secs(5),
                "the provider added {o1:?} at 2,000 classes and {o2:?} at 8,000"
            );
        }
    }

    /// One class `h/Acc` with `n` int fields `x<i>` and `n` methods `m-<i>()I` (no valid
    /// name, so the table renames them) each returning one field.
    fn many_accessors(n: usize) -> Vec<(String, String)> {
        let mut c = String::from(".class public Lh/Acc;\n.super Ljava/lang/Object;\n\n");
        for i in 0..n {
            let _ = writeln!(c, ".field public x{i}:I");
        }
        for i in 0..n {
            let _ = write!(
                c,
                "\n.method public m-{i}()I\n    .registers 2\n    \
                 iget v0, p0, Lh/Acc;->x{i}:I\n    return v0\n.end method\n"
            );
        }
        vec![class("h/Acc", &c)]
    }

    #[test]
    fn accessors_of_one_large_class_are_named_in_near_linear_time() {
        // Each accessor scanned every method of the class: a release build took 0.14 s at
        // 2,000 accessors and 8.04 s at 16,000 with the provider, 0.07 s and 0.28 s without.
        let names = Names {
            accessors: true,
            answer_accessors: true,
            ..Names::default()
        };
        let h = hooks(Some(&names), None);
        let mut times = Vec::new();
        for n in [4_000, 16_000] {
            let tag = format!("many-accessors-{n}");
            let mut base = Duration::ZERO;
            let all = [&Hooks::none(), &h];
            with_generated(
                &tag,
                &many_accessors(n),
                true,
                &opts(false),
                &all,
                |program, k, plan, t| {
                    if k == 0 {
                        base = t;
                        return;
                    }
                    let s = program.symbols();
                    let last = s
                        .lookup_method_desc(&format!("Lh/Acc;->m-{}()I", n - 1))
                        .unwrap();
                    assert_eq!(
                        plan.aliases().method_name(s, last),
                        format!("getX{}", n - 1)
                    );
                    times.push((base, t));
                },
            );
        }
        if let [(b1, t1), (b2, t2)] = times[..] {
            let (o1, o2) = (t1.saturating_sub(b1), t2.saturating_sub(b2));
            println!("many accessors: the provider added {o1:?} at 4,000 and {o2:?} at 16,000");
            assert!(
                o2 < o1.saturating_mul(8) + Duration::from_secs(5),
                "the provider added {o1:?} at 4,000 accessors and {o2:?} at 16,000"
            );
        }
    }

    /// A superclass chain of `n` classes `h/k<i>`, each with a String field `v-<i>` and a
    /// method `g-<i>()` returning it (neither a valid name, so the table renames both): every
    /// class's related types are the whole chain.
    fn accessor_chain(n: usize) -> Vec<(String, String)> {
        (0..n)
            .map(|i| {
                let sup = if i == 0 {
                    "Ljava/lang/Object;".to_owned()
                } else {
                    format!("Lh/k{};", i - 1)
                };
                let c = format!(
                    ".class public Lh/k{i};\n.super {sup}\n\n\
                     .field public v-{i}:Ljava/lang/String;\n\n\
                     .method public g-{i}()Ljava/lang/String;\n    .registers 2\n    \
                     iget-object v0, p0, Lh/k{i};->v-{i}:Ljava/lang/String;\n    \
                     return-object v0\n.end method\n"
                );
                class(&format!("h/k{i}"), &c)
            })
            .collect()
    }

    /// A provider proposing `str` for every field and answering accessors as [`Names`]
    /// does.
    struct FieldsAndAccessors(Names);

    impl NameProvider for FieldsAndAccessors {
        fn class_base(&self, _: &Program<'_>, _: TypeId) -> Option<Box<str>> {
            None
        }

        fn field_base(&self, _: &Program<'_>, _: &dyn NameView, _: FieldId) -> Option<Box<str>> {
            Some("str".into())
        }

        fn accessor(&self, p: &Program<'_>, m: MethodId, ir: &MethodIr) -> Option<Accessor> {
            self.0.accessor(p, m, ir)
        }
    }

    #[test]
    fn proposals_on_a_deep_superclass_chain_are_bounded_by_their_work_budget() {
        // Every class's related types are the whole chain, so checking each class's field and
        // accessor against them is quadratic: past the work budget the remaining ones keep
        // their derived names. Without the budget a release build added 0.7 s at 2,000
        // classes and 12.3 s at 8,000 for the accessors alone.
        let provider = FieldsAndAccessors(Names {
            accessors: true,
            answer_accessors: true,
            ..Names::default()
        });
        let h = Hooks {
            names: Some(&provider),
            ..Hooks::none()
        };
        let n = 4_000;
        let tag = format!("accessor-chain-{n}");
        let mut base = Duration::ZERO;
        let all = [&Hooks::none(), &h];
        with_generated(
            &tag,
            &accessor_chain(n),
            true,
            &opts(false),
            &all,
            |program, k, plan, t| {
                if k == 0 {
                    base = t;
                    return;
                }
                let s = program.symbols();
                let string = s.lookup_type("Ljava/lang/String;").unwrap();
                let field = |i: usize| {
                    let class = s.lookup_type(&format!("Lh/k{i};")).unwrap();
                    let id = s.lookup_field(class, &format!("v-{i}"), string).unwrap();
                    (id, plan.aliases().field_name(s, id).to_owned())
                };
                let method = |i: usize| {
                    let id = s
                        .lookup_method_desc(&format!("Lh/k{i};->g-{i}()Ljava/lang/String;"))
                        .unwrap();
                    (id, plan.aliases().method_name(s, id).to_owned())
                };
                // The first class takes the base, the next ones their numbered forms; the
                // last ones are past the budget.
                assert_eq!(field(0).1, "str");
                let (f1, name1) = field(1);
                assert_eq!(name1, format!("str{}", f1.0));
                let (fl, last) = field(n - 1);
                assert_eq!(last, format!("f{}", fl.0), "past the budget");
                assert_eq!(method(0).1, "getStr");
                let (ml, last) = method(n - 1);
                assert_eq!(last, format!("m{}", ml.0), "past the budget");
                // Without the budget the provider took several times the plan's own time.
                let overhead = t.saturating_sub(base);
                println!("{tag}: the provider added {overhead:?} to {base:?}");
                assert!(
                    overhead < base.saturating_mul(2) + Duration::from_secs(5),
                    "{tag}: the provider added {overhead:?} to {base:?}"
                );
            },
        );
    }

    /// A local name provider that records the method of every IR it is given, with the
    /// declared type of the local, and proposes `zz`.
    #[derive(Default)]
    struct IrLocals {
        asked: Mutex<Vec<(MethodId, dexrs_ast::JType)>>,
    }

    impl LocalNameProvider for IrLocals {
        fn propose(
            &self,
            _: &Program<'_>,
            _: &dyn NameView,
            ir: &MethodIr,
            decl: &LocalDecl,
        ) -> Option<Box<str>> {
            self.asked
                .lock()
                .unwrap()
                .push((ir.method, decl.ty.clone()));
            Some("zz".into())
        }
    }

    /// `fo/K`: `<clinit>` stores `make()` into `PREFIX` and then a d8 lambda class bound to
    /// that same value, `PREFIX::startsWith`, into `P`. The bound receiver may be null, so
    /// the lambdas pass prints a lambda `str -> v.startsWith(str)` whose parameter is a new
    /// local of `<clinit>`; the field-initialisers pass then moves it into `P`'s initialiser.
    fn bound_receiver_initialiser() -> Vec<(String, String)> {
        vec![
            class(
                "fo/K",
                ".class public Lfo/K;\n.super Ljava/lang/Object;\n\n\
                 .field public static final PREFIX:Ljava/lang/String;\n\
                 .field public static final P:Ljava/util/function/Function;\n\
                 \x20   .annotation system Ldalvik/annotation/Signature;\n\
                 \x20       value = {\n\
                 \x20           \"Ljava/util/function/Function<\",\n\
                 \x20           \"Ljava/lang/String;Ljava/lang/Boolean;>;\"\n\
                 \x20       }\n\
                 \x20   .end annotation\n.end field\n\n\
                 .method static constructor <clinit>()V\n    .registers 2\n\
                 \x20   invoke-static {}, Lfo/K;->make()Ljava/lang/String;\n\
                 \x20   move-result-object v0\n\
                 \x20   sput-object v0, Lfo/K;->PREFIX:Ljava/lang/String;\n\
                 \x20   new-instance v1, Lfo/K$$ExternalSyntheticLambda0;\n\
                 \x20   invoke-direct {v1, v0}, Lfo/K$$ExternalSyntheticLambda0;-><init>(Ljava/lang/String;)V\n\
                 \x20   sput-object v1, Lfo/K;->P:Ljava/util/function/Function;\n\
                 \x20   return-void\n.end method\n\n\
                 .method public constructor <init>()V\n    .registers 1\n\
                 \x20   invoke-direct {p0}, Ljava/lang/Object;-><init>()V\n\
                 \x20   return-void\n.end method\n\n\
                 .method public static make()Ljava/lang/String;\n    .registers 1\n\
                 \x20   const-string v0, \"ab\"\n    return-object v0\n.end method\n",
            ),
            class(
                "fo/K$$ExternalSyntheticLambda0",
                ".class public final synthetic Lfo/K$$ExternalSyntheticLambda0;\n\
                 .super Ljava/lang/Object;\n.implements Ljava/util/function/Function;\n\
                 .source \"D8$$SyntheticClass\"\n\n\
                 .field public final synthetic f$0:Ljava/lang/String;\n\n\
                 .method public synthetic constructor <init>(Ljava/lang/String;)V\n    .registers 2\n\
                 \x20   invoke-direct {p0}, Ljava/lang/Object;-><init>()V\n\
                 \x20   iput-object p1, p0, Lfo/K$$ExternalSyntheticLambda0;->f$0:Ljava/lang/String;\n\
                 \x20   return-void\n.end method\n\n\
                 .method public final apply(Ljava/lang/Object;)Ljava/lang/Object;\n    .registers 3\n\
                 \x20   iget-object v0, p0, Lfo/K$$ExternalSyntheticLambda0;->f$0:Ljava/lang/String;\n\
                 \x20   check-cast p1, Ljava/lang/String;\n\
                 \x20   invoke-virtual {v0, p1}, Ljava/lang/String;->startsWith(Ljava/lang/String;)Z\n\
                 \x20   move-result p1\n\
                 \x20   invoke-static {p1}, Ljava/lang/Boolean;->valueOf(Z)Ljava/lang/Boolean;\n\
                 \x20   move-result-object p1\n    return-object p1\n.end method\n",
            ),
        ]
    }

    #[test]
    fn locals_a_field_initialiser_takes_from_clinit_are_asked_with_its_ir() {
        // The lambda's parameter moved from `<clinit>` into `P`'s initialiser carries
        // `<clinit>` as its origin (`docs/PLUGINS.md` §4.3), so finish asks about it with
        // `<clinit>`'s IR and the proposal prints; without an origin a field initialiser's
        // local is never asked about.
        let locals = IrLocals::default();
        let h = Hooks {
            locals: Some(&locals),
            ..Hooks::none()
        };
        let none = Hooks::none();
        let o = opts(false);
        let mut seen = 0;
        with_generated(
            "field-init-origin",
            &bound_receiver_initialiser(),
            true,
            &o,
            &[&none, &h],
            |program, k, plan, _| {
                let hooks = if k == 0 { &none } else { &h };
                let out = printed(program, plan, &o, hooks);
                let text = &out["fo/K.java"];
                let clinit = program
                    .symbols()
                    .lookup_method_desc("Lfo/K;-><clinit>()V")
                    .unwrap();
                if k == 0 {
                    assert!(
                        text.contains("public static final Function<String, Boolean> P = str -> "),
                        "{text}"
                    );
                    return;
                }
                assert!(
                    text.contains(
                        "public static final Function<String, Boolean> P = zz -> K.PREFIX.startsWith(zz);"
                    ),
                    "{text}"
                );
                let asked = locals.asked.lock().unwrap().clone();
                let string = dexrs_ast::JType::class(
                    program.symbols().lookup_type("Ljava/lang/String;").unwrap(),
                );
                assert!(asked.contains(&(clinit, string)), "{asked:?}\n{text}");
                seen += 1;
            },
        );
        // Nothing ran when smali is missing.
        assert!(seen <= 1);
    }

    /// A static class `<name>` with one static method `m()V` that calls `calls`' `m()V`.
    fn calling(name: &str, calls: &[&str]) -> (String, String) {
        let body: String = calls
            .iter()
            .map(|c| ["    invoke-static {}, L", c, ";->m()V\n"].concat())
            .collect();
        class(
            name,
            &format!(
                ".class public L{name};\n.super Ljava/lang/Object;\n\n\
                 .method public static m()V\n    .registers 1\n{body}    return-void\n\
                 .end method\n"
            ),
        )
    }

    /// A name provider proposing `answer` for every class it is asked about, recording what
    /// it is asked.
    struct ClassNames {
        answer: &'static str,
        asked: Mutex<Vec<TypeId>>,
    }

    impl NameProvider for ClassNames {
        fn class_base(&self, _: &Program<'_>, ty: TypeId) -> Option<Box<str>> {
            self.asked.lock().unwrap().push(ty);
            Some(self.answer.into())
        }

        fn field_base(&self, _: &Program<'_>, _: &dyn NameView, _: FieldId) -> Option<Box<str>> {
            None
        }

        fn accessor(&self, _: &Program<'_>, _: MethodId, _: &MethodIr) -> Option<Accessor> {
            None
        }
    }

    #[test]
    fn obscured_root_renames_ask_the_provider_like_the_other_renames() {
        // `docs/DECOMPILE.md` §7 (obscured packages): in `p.k`, whose own name obscures the
        // root package `k`, the referenced `k.d` collides with `q.d` and `k.f` with `p.f`, so
        // both get a class alias. Those are derived names the table prints, so the provider
        // is asked about them (`docs/PLUGINS.md` §4.3), and its proposal follows the table's
        // ladder: the first in type order takes it, the next its number. A proposal the class
        // rules would rename (a keyword, a restricted identifier) leaves the derived name; one
        // that is not unique (a root package, another class's printed or original name)
        // takes the number.
        let classes = [
            calling("p/k", &["k/d", "q/d", "k/e", "k/f"]),
            calling("p/f", &[]),
            calling("k/d", &[]),
            calling("k/e", &[]),
            calling("k/f", &[]),
            calling("q/d", &[]),
        ];
        let options = opts(false);
        let none = Hooks::none();
        for (answer, d_want, f_want) in [
            ("Widget", "Widget", "Widget{f}"),
            // A keyword and a restricted identifier: ignored.
            ("class", "C{d}", "C{f}"),
            ("record", "C{d}", "C{f}"),
            // A root package, another class's printed name, and an original name (`k.d`
            // was `d`): numbered.
            ("q", "q{d}", "q{f}"),
            ("e", "e{d}", "e{f}"),
            ("d", "d{d}", "d{f}"),
        ] {
            let names = ClassNames {
                answer,
                asked: Mutex::new(Vec::new()),
            };
            let with = Hooks {
                names: Some(&names),
                ..Hooks::none()
            };
            with_generated(
                "obscured-proposals",
                &classes,
                true,
                &options,
                &[&none, &with],
                |program, k, plan, _| {
                    let symbols = program.symbols();
                    let printed = |d: &str| {
                        let ty = symbols.lookup_type(d).unwrap();
                        let a = plan.aliases().class_name(symbols, ty);
                        format!("{}.{}", a.package, a.simple)
                    };
                    let kd = common::class_named(program, "k/d").0;
                    let kf = common::class_named(program, "k/f").0;
                    let want = |w: &str| {
                        format!(
                            "k.{}",
                            w.replace("{d}", &kd.to_string())
                                .replace("{f}", &kf.to_string())
                        )
                    };
                    if k == 0 {
                        assert_eq!(printed("Lk/d;"), format!("k.C{kd}"));
                        assert_eq!(printed("Lk/f;"), format!("k.C{kf}"));
                        return;
                    }
                    assert_eq!(printed("Lk/d;"), want(d_want), "{answer}");
                    assert_eq!(printed("Lk/f;"), want(f_want), "{answer}");
                    let alias = plan
                        .aliases()
                        .class(symbols.lookup_type("Lk/d;").unwrap())
                        .unwrap();
                    assert_eq!(alias.renamed_from.as_deref(), Some("k.d"));
                    for (desc, kept) in [
                        ("Lq/d;", "q.d"),
                        ("Lk/e;", "k.e"),
                        ("Lp/k;", "p.k"),
                        ("Lp/f;", "p.f"),
                    ] {
                        assert_eq!(printed(desc), kept, "{answer}");
                    }
                    let asked = names.asked.lock().unwrap().clone();
                    for desc in ["Lk/d;", "Lk/f;"] {
                        let ty = symbols.lookup_type(desc).unwrap();
                        assert!(asked.contains(&ty), "{answer}: {desc} not asked");
                    }
                    // What prints compiles: `p.k` imports both renamed classes.
                    let out = printed_units(program, plan, &options, &with);
                    let pk = &out["p/k.java"];
                    assert!(pk.contains(&format!("import {};", want(d_want))), "{pk}");
                    let sources: Vec<(&str, &str)> =
                        out.iter().map(|(p, t)| (p.as_str(), t.as_str())).collect();
                    if let Some(r) = common::javac("obscured-proposals", &sources) {
                        r.unwrap_or_else(|e| panic!("{answer}: javac rejects:\n{pk}\n{e}"));
                    }
                },
            );
        }
    }

    #[test]
    fn obscured_root_renames_take_proposals_in_type_order() {
        // `docs/PLUGINS.md` §4.3: the alias table decides in key order, classes by `TypeId`.
        // `k.d` extends `k.f`, so smali writes `k.f` first and `k.f` has the lower `ClassId`
        // while `Lk/d;` sorts before `Lk/f;`. Both are renamed (`k.d` collides with `q.d`,
        // `k.f` with `p.f`) and given the same proposal: `k.d` keeps it unnumbered and `k.f`
        // takes its number, as the alias table's other class renames would decide.
        let static_m = ".method public static m()V\n    .registers 1\n    return-void\n\
                        .end method\n";
        let classes = [
            calling("p/k", &["k/d", "q/d", "k/f", "p/f"]),
            calling("p/f", &[]),
            class(
                "k/d",
                &format!(".class public Lk/d;\n.super Lk/f;\n\n{static_m}"),
            ),
            calling("k/f", &[]),
            calling("q/d", &[]),
        ];
        let options = opts(false);
        let names = ClassNames {
            answer: "Widget",
            asked: Mutex::new(Vec::new()),
        };
        let with = Hooks {
            names: Some(&names),
            ..Hooks::none()
        };
        with_generated(
            "obscured-type-order",
            &classes,
            true,
            &options,
            &[&with],
            |program, _, plan, _| {
                let symbols = program.symbols();
                let printed = |d: &str| {
                    let ty = symbols.lookup_type(d).unwrap();
                    let a = plan.aliases().class_name(symbols, ty);
                    format!("{}.{}", a.package, a.simple)
                };
                let kd = common::class_named(program, "k/d");
                let kf = common::class_named(program, "k/f");
                let (td, tf) = (
                    symbols.lookup_type("Lk/d;").unwrap(),
                    symbols.lookup_type("Lk/f;").unwrap(),
                );
                // The shape the rule is about: id order and type order disagree.
                assert!(kf < kd && td < tf, "{kf:?} {kd:?} {td:?} {tf:?}");
                assert_eq!(printed("Lk/d;"), "k.Widget");
                assert_eq!(printed("Lk/f;"), format!("k.Widget{}", kf.0));
                let out = printed_units(program, plan, &options, &with);
                let sources: Vec<(&str, &str)> =
                    out.iter().map(|(p, t)| (p.as_str(), t.as_str())).collect();
                if let Some(r) = common::javac("obscured-type-order", &sources) {
                    r.unwrap_or_else(|e| panic!("javac rejects:\n{}\n{e}", out["p/k.java"]));
                }
            },
        );
    }

    /// [`printed`] under another name, for the closures that shadow it.
    fn printed_units(
        program: &Program<'_>,
        plan: &Plan,
        opts: &DecompileOptions,
        hooks: &Hooks<'_>,
    ) -> BTreeMap<String, String> {
        printed(program, plan, opts, hooks)
    }
}
