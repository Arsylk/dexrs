//! The fallback bodies of `docs/DECOMPILE.md` §11: with every method of a fixture forced to
//! the bytecode tier, every member kind (methods, constructors of plain classes, enums and
//! records, static initialisers of classes and interfaces) prints a stub that javac
//! compiles: the smali in a comment, an accessible `super(..)` with cast default arguments,
//! `if (true) { throw ..; }`, an enum constructor and a record's canonical constructor that
//! only throw, a record constructor that delegates to the canonical one.

mod common;

#[allow(
    clippy::print_stdout,
    clippy::unwrap_used,
    clippy::panic,
    clippy::indexing_slicing,
    reason = "test output and failures are the test's"
)]
mod tests {
    use std::collections::BTreeSet;
    use std::path::PathBuf;

    use dexrs_ast::Tier;
    use dexrs_decompile::DecompileOptions;
    use dexrs_testkit::JsonValue;

    use super::common::{self, oracle};

    const FIXTURES: [&str; 9] = [
        "java-inner.dex",
        "java-enums.dex",
        "java-java17.dex",
        "java-records34.dex",
        "java-records35.release.dex",
        "java-interfaces.dex",
        "java-generics.r8.dex",
        "java-annotations.dex",
        "java-statics.dex",
    ];

    #[test]
    fn every_forced_member_kind_compiles() {
        let Some(inputs) = oracle::inputs("every_forced_member_kind_compiles") else {
            return;
        };
        let scratch = dexrs_testkit::ScratchDir::new("dexrs-stubs");
        let mut failed = Vec::new();
        for name in FIXTURES {
            let dir = scratch.join(name);
            let (sources, forced, stubs) = common::with_fixture(
                name,
                common::class_set(),
                &DecompileOptions::default(),
                |program, plan| {
                    let all: BTreeSet<_> = program
                        .classes()
                        .flat_map(|c| c.methods.iter())
                        .filter(|m| m.code.is_some())
                        .map(|m| m.id)
                        .collect();
                    let opts = DecompileOptions {
                        force_fallback: all.clone(),
                        ..DecompileOptions::default()
                    };
                    let report = dexrs_decompile::export(
                        program,
                        plan,
                        &dir,
                        &opts,
                        &dexrs_decompile::Hooks::none(),
                    );
                    let stubs = report
                        .methods()
                        .filter(|m| m.has_code && m.hidden.is_none())
                        .inspect(|m| assert_eq!(m.tier, Tier::Bytecode, "{}", m.name))
                        .count();
                    let sources: Vec<PathBuf> =
                        report.units.iter().map(|u| dir.join(&u.path)).collect();
                    (sources, all.len(), stubs)
                },
            );
            let out = scratch.join(format!("{name}.classes"));
            let r = inputs
                .jc
                .run_with_timeout(
                    "compile",
                    &JsonValue::object([
                        (
                            "sources",
                            JsonValue::Array(
                                sources
                                    .iter()
                                    .map(|p| JsonValue::str(&p.display().to_string()))
                                    .collect(),
                            ),
                        ),
                        (
                            "classpath",
                            JsonValue::Array(vec![JsonValue::str(
                                &inputs.android_jar.display().to_string(),
                            )]),
                        ),
                        ("output", JsonValue::str(&out.display().to_string())),
                    ]),
                    oracle::JAVACHECK_TIMEOUT,
                )
                .unwrap();
            let errors: Vec<String> = r
                .get("diagnostics")
                .map(JsonValue::items)
                .unwrap_or_default()
                .iter()
                .filter(|d| {
                    d.get("kind").and_then(JsonValue::as_string).as_deref() == Some("ERROR")
                })
                .map(|d| {
                    format!(
                        "{}:{}: {}",
                        d.get("source")
                            .and_then(JsonValue::as_string)
                            .unwrap_or_default(),
                        d.get("line").and_then(JsonValue::as_u64).unwrap_or(0),
                        d.get("message")
                            .and_then(JsonValue::as_string)
                            .unwrap_or_default()
                    )
                })
                .collect();
            println!(
                "{name:30} {forced:4} methods forced, {stubs:4} stubs printed, {} errors",
                errors.len()
            );
            for e in &errors {
                println!("    {e}");
            }
            if !errors.is_empty() {
                failed.push(name);
            }
        }
        assert!(failed.is_empty(), "stubs that do not compile in {failed:?}");
    }

    /// A smali class `name` (internal name) extending `sup`, with the lines `body` after its
    /// header.
    fn smali(name: &str, sup: &str, body: &str) -> (String, String) {
        (
            format!("{}.smali", name.replace('/', "_")),
            format!(".class public L{name};\n.super L{sup};\n\n{body}"),
        )
    }

    /// A constructor `<init><desc>V` calling `Object()`, with `access` and the annotations
    /// `anns`.
    fn ctor(access: &str, params: &str, regs: usize, anns: &str) -> String {
        format!(
            ".method {access} constructor <init>({params})V\n    .registers {regs}\n{anns}\
             \x20   invoke-direct {{p0}}, Ljava/lang/Object;-><init>()V\n    return-void\n\
             .end method\n\n"
        )
    }

    /// A `Throws` annotation of `exception` (a descriptor).
    fn throws(exception: &str) -> String {
        format!(
            "    .annotation system Ldalvik/annotation/Throws;\n        value = {{\n\
             \x20           {exception}\n        }}\n    .end annotation\n"
        )
    }

    /// Package `st`:
    ///
    /// - `Base<T extends Number>` has `Base(T)` and `Base(String)`; `Sub extends Base<Integer>`
    ///   has a constructor (forced to a stub by the test) and `NoCtorG extends Base<Integer>`
    ///   none: their `super(..)` casts the `null` to `Integer`, the type `Sub` sees, since
    ///   `(Number) null` converts to neither constructor's parameter;
    /// - `Top` has only `protected Top(String) throws IOException`; `Mid extends Top`, `Low
    ///   extends Mid` and `Lower extends Low` have no constructor: `Mid` gets the
    ///   synthesised `protected Mid() throws IOException`, which javac's default
    ///   constructor of `Low` could not call, so `Low` gets one too (`super()`, the same
    ///   clause), and so does `Lower`;
    /// - `Thr` has `public Thr() throws IOException` and `ThrSub extends Thr` no constructor;
    ///   `Unc` has `public Unc() throws IllegalStateException` and `UncSub extends Unc` no
    ///   constructor: javac's default constructor compiles for `UncSub` only.
    fn stub_classes() -> Vec<(String, String)> {
        let base_integer = ".annotation system Ldalvik/annotation/Signature;\n    value = {\n\
                            \x20       \"Lst/Base<\",\n        \"Ljava/lang/Integer;\",\n\
                            \x20       \">;\"\n    }\n.end annotation\n";
        let t_param = "    .annotation system Ldalvik/annotation/Signature;\n        value = {\n\
                       \x20           \"(TT;)V\"\n        }\n    .end annotation\n";
        let io = throws("Ljava/io/IOException;");
        vec![
            smali(
                "st/Base",
                "java/lang/Object",
                &format!(
                    ".annotation system Ldalvik/annotation/Signature;\n    value = {{\n\
                     \x20       \"<T:\",\n        \"Ljava/lang/Number;\",\n        \">\",\n\
                     \x20       \"Ljava/lang/Object;\"\n    }}\n.end annotation\n\n{}{}",
                    ctor("public", "Ljava/lang/Number;", 2, t_param),
                    ctor("public", "Ljava/lang/String;", 2, ""),
                ),
            ),
            smali(
                "st/Sub",
                "st/Base",
                &format!(
                    "{base_integer}\n.method public constructor <init>(I)V\n    .registers 3\n\
                     \x20   const/4 v0, 0x0\n\
                     \x20   invoke-direct {{p0, v0}}, Lst/Base;-><init>(Ljava/lang/String;)V\n\
                     \x20   return-void\n.end method\n",
                ),
            ),
            smali("st/NoCtorG", "st/Base", base_integer),
            smali(
                "st/Top",
                "java/lang/Object",
                &ctor("protected", "Ljava/lang/String;", 2, &io),
            ),
            smali("st/Mid", "st/Top", ""),
            smali("st/Low", "st/Mid", ""),
            smali("st/Lower", "st/Low", ""),
            smali("st/Thr", "java/lang/Object", &ctor("public", "", 1, &io)),
            smali("st/ThrSub", "st/Thr", ""),
            smali(
                "st/Unc",
                "java/lang/Object",
                &ctor(
                    "public",
                    "",
                    1,
                    &throws("Ljava/lang/IllegalStateException;"),
                ),
            ),
            smali("st/UncSub", "st/Unc", ""),
        ]
    }

    /// The constructor the export synthesises for a class without one.
    fn synthesised(access: &str, simple: &str, throws: &str, call: &str) -> String {
        format!(
            "    {access} {simple}(){throws} {{\n        {call}\n        \
             throw new AssertionError(\"dex-rs: no constructor in the input\");\n    }}"
        )
    }

    #[test]
    fn stub_super_calls_cast_through_the_generic_superclass_and_chains_declare_throws() {
        // `docs/DECOMPILE.md` §11 (the cast defaults as the class sees the superclass
        // constructor) and §9 (a class R8 left without a constructor whose superclass's
        // constructor without parameters, its own or the synthesised one, declares a
        // checked exception gets a synthesised constructor declaring it).
        let Some((_scratch, dex)) = common::smali::assemble("stub-generic", &stub_classes()) else {
            return;
        };
        let artifact = common::open(&dex);
        let entries = common::entries(&artifact);
        let program = common::program(&entries, Some(common::embedded()));
        let sub_ctor = program
            .symbols()
            .lookup_method_desc("Lst/Sub;-><init>(I)V")
            .unwrap();
        let opts = DecompileOptions {
            force_fallback: BTreeSet::from([sub_ctor]),
            ..DecompileOptions::default()
        };
        let hooks = dexrs_decompile::Hooks::none();
        let plan = dexrs_decompile::plan(&program, &opts, &hooks);
        let mut units: Vec<(String, String)> = Vec::new();
        for u in plan.unit_ids() {
            let o = dexrs_decompile::decompile_unit(&program, &plan, u, &opts, &hooks).unwrap();
            units.push((o.path, o.text));
        }
        let text = |file: &str| {
            units
                .iter()
                .find(|(p, _)| p == file)
                .map_or_else(|| panic!("no {file}"), |(_, t)| t.as_str())
        };
        let sub = text("st/Sub.java");
        assert!(sub.contains("super((Integer) null);"), "{sub}");
        assert!(!sub.contains("(Number) null"), "{sub}");
        let g = text("st/NoCtorG.java");
        assert!(
            g.contains(&synthesised(
                "private",
                "NoCtorG",
                "",
                "super((Integer) null);"
            )),
            "{g}"
        );
        let mid = text("st/Mid.java");
        assert!(
            mid.contains(&synthesised(
                "protected",
                "Mid",
                " throws IOException",
                "super(null);"
            )),
            "{mid}"
        );
        for (file, access, simple) in [
            ("st/Low.java", "protected", "Low"),
            ("st/Lower.java", "private", "Lower"),
            ("st/ThrSub.java", "private", "ThrSub"),
        ] {
            let t = text(file);
            assert!(
                t.contains(&synthesised(
                    access,
                    simple,
                    " throws IOException",
                    "super();"
                )),
                "{t}"
            );
        }
        let unc = text("st/UncSub.java");
        assert!(!unc.contains("UncSub("), "{unc}");
        assert!(!unc.contains("AssertionError"), "{unc}");
        let sources: Vec<(&str, &str)> = units
            .iter()
            .map(|(p, t)| (p.as_str(), t.as_str()))
            .collect();
        if let Some(r) = common::javac("stub-generic", &sources) {
            let all: Vec<&str> = units.iter().map(|(_, t)| t.as_str()).collect();
            r.unwrap_or_else(|e| panic!("javac rejects:\n{}\n{e}", all.join("\n")));
        }
    }

    /// Package `pc`, as R8 leaves it when it drops constructors:
    ///
    /// - `Base` has `Base(String) throws IOException` and `Base(Object)`; `Mid extends Base`
    ///   has none, `Leaf extends Mid` calls `Base(String)` past it, and `Use.mid()` creates a
    ///   `Mid` through `Base(Object)`;
    /// - `Own()` stores 5 into its field, and `Use.own()` creates an `Own` through `Object()`;
    /// - `Plain` has none and `Use.plain()` creates one through `Object()`;
    /// - `Box<T>` has `Box(T)`, `Text extends Box<String>` none, and `Use.text()` creates one.
    fn removed_ctor_classes() -> Vec<(String, String)> {
        let create = |name: &str, ty: &str, arg: &str, call: &str| {
            format!(
                ".method public static {name}()Lpc/{ty};\n    .registers 2\n    new-instance v0, \
                 Lpc/{ty};\n    {arg}\n    invoke-direct {call}\n    return-object v0\n\
                 .end method\n\n"
            )
        };
        vec![
            smali(
                "pc/Base",
                "java/lang/Object",
                &format!(
                    "{}{}",
                    ctor(
                        "public",
                        "Ljava/lang/String;",
                        2,
                        &throws("Ljava/io/IOException;")
                    ),
                    ctor("public", "Ljava/lang/Object;", 2, ""),
                ),
            ),
            smali("pc/Mid", "pc/Base", ""),
            smali(
                "pc/Leaf",
                "pc/Mid",
                &format!(
                    ".method public constructor <init>()V\n    .registers 2\n{}    const-string \
                     v0, \"s\"\n    invoke-direct {{p0, v0}}, \
                     Lpc/Base;-><init>(Ljava/lang/String;)V\n    return-void\n.end method\n",
                    throws("Ljava/io/IOException;")
                ),
            ),
            smali(
                "pc/Own",
                "java/lang/Object",
                ".field public x:I\n\n.method public constructor <init>()V\n    .registers 2\n\
                 \x20   invoke-direct {p0}, Ljava/lang/Object;-><init>()V\n    const/4 v0, 0x5\n\
                 \x20   iput v0, p0, Lpc/Own;->x:I\n    return-void\n.end method\n",
            ),
            smali("pc/Plain", "java/lang/Object", ""),
            smali(
                "pc/Box",
                "java/lang/Object",
                &format!(
                    "{}\n{}",
                    signature(
                        "",
                        &["<T:", "Ljava/lang/Object;", ">", "Ljava/lang/Object;"]
                    ),
                    ctor(
                        "protected",
                        "Ljava/lang/Object;",
                        2,
                        &signature("    ", &["(TT;)V"])
                    ),
                ),
            ),
            smali(
                "pc/Text",
                "pc/Box",
                &signature("", &["Lpc/Box<", "Ljava/lang/String;", ">;"]),
            ),
            smali(
                "pc/Use",
                "java/lang/Object",
                &[
                    create(
                        "mid",
                        "Mid",
                        "const/4 v1, 0x0",
                        "{v0, v1}, Lpc/Base;-><init>(Ljava/lang/Object;)V",
                    ),
                    create("own", "Own", "nop", "{v0}, Ljava/lang/Object;-><init>()V"),
                    create(
                        "plain",
                        "Plain",
                        "nop",
                        "{v0}, Ljava/lang/Object;-><init>()V",
                    ),
                    create(
                        "text",
                        "Text",
                        "const-string v1, \"t\"",
                        "{v0, v1}, Lpc/Box;-><init>(Ljava/lang/Object;)V",
                    ),
                ]
                .concat(),
            ),
        ]
    }

    #[test]
    fn a_class_created_through_a_superclass_constructor_declares_it() {
        // `docs/DECOMPILE.md` §9, "Constructors R8 removed": each class prints a constructor
        // for the superclass constructors the program runs on it, and no other code of the
        // class runs in it. One with the parameters of the class's own leads with a marker.
        let Some((_scratch, dex)) =
            common::smali::assemble("removed-ctors", &removed_ctor_classes())
        else {
            return;
        };
        let artifact = common::open(&dex);
        let entries = common::entries(&artifact);
        let program = common::program(&entries, Some(common::embedded()));
        let opts = DecompileOptions::default();
        let hooks = dexrs_decompile::Hooks::none();
        let plan = dexrs_decompile::plan(&program, &opts, &hooks);
        let mut units: Vec<(String, String)> = Vec::new();
        for u in plan.unit_ids() {
            let o = dexrs_decompile::decompile_unit(&program, &plan, u, &opts, &hooks).unwrap();
            units.push((o.path, o.text));
        }
        for (file, wanted) in [
            (
                "pc/Mid.java",
                &[
                    "public Mid(String str) throws IOException {\n        super(str);\n    }",
                    "public Mid(Object obj) {\n        super(obj);\n    }",
                ][..],
            ),
            (
                "pc/Own.java",
                &[
                    "public int x;",
                    "public Own(java.lang.Void dexrs$marker0) {\n    }",
                    "this.x = 5;",
                ],
            ),
            (
                "pc/Text.java",
                &["protected Text(String str) {\n        super(str);\n    }"],
            ),
            (
                "pc/Use.java",
                &[
                    "new Mid((Object) null)",
                    "new Own((java.lang.Void) null)",
                    "new Plain()",
                    "new Text(\"t\")",
                ],
            ),
        ] {
            let text = units
                .iter()
                .find(|(p, _)| p == file)
                .map_or_else(|| panic!("no {file}"), |(_, t)| t.as_str());
            for w in wanted {
                assert!(text.contains(w), "{file} has no {w:?}:\n{text}");
            }
        }
        let all: Vec<&str> = units.iter().map(|(_, t)| t.as_str()).collect();
        let all = all.join("\n");
        assert!(!all.contains("AssertionError"), "{all}");
        assert!(!all.contains("Plain() {"), "{all}");
        let sources: Vec<(&str, &str)> = units
            .iter()
            .map(|(p, t)| (p.as_str(), t.as_str()))
            .collect();
        if let Some(r) = common::javac("removed-ctors", &sources) {
            r.unwrap_or_else(|e| panic!("javac rejects:\n{all}\n{e}"));
        }
    }

    /// A class `Signature` annotation of the concatenated `parts`, indented by `indent`.
    fn signature(indent: &str, parts: &[&str]) -> String {
        let values: Vec<String> = parts
            .iter()
            .map(|p| format!("{indent}    \"{p}\""))
            .collect();
        format!(
            "{indent}.annotation system Ldalvik/annotation/Signature;\n{indent}    value = {{\n\
             {}\n{indent}    }}\n{indent}.end annotation\n",
            values.join(",\n")
        )
    }

    /// Package `er`: `Base<T extends Number>` has `Base(T)` and `Base(Constable)`; `Sub
    /// extends Base<Integer>` and `GSub<U extends Number> extends Base<U>` have a constructor
    /// (forced to a stub by the test), `NoCtorI extends Base<Integer>` and `GNoCtor<U extends
    /// Number> extends Base<U>` none.
    fn erased_classes() -> Vec<(String, String)> {
        let base_integer = signature("", &["Ler/Base<", "Ljava/lang/Integer;", ">;"]);
        let base_u = signature(
            "",
            &["<U:", "Ljava/lang/Number;", ">", "Ler/Base<", "TU;", ">;"],
        );
        let sub_ctor = "\n.method public constructor <init>(I)V\n    .registers 3\n\
                        \x20   const/4 v0, 0x0\n\
                        \x20   invoke-direct {p0, v0}, Ler/Base;-><init>(Ljava/lang/constant/Constable;)V\n\
                        \x20   return-void\n.end method\n";
        vec![
            smali(
                "er/Base",
                "java/lang/Object",
                &format!(
                    "{}\n{}{}",
                    signature(
                        "",
                        &["<T:", "Ljava/lang/Number;", ">", "Ljava/lang/Object;"]
                    ),
                    ctor(
                        "public",
                        "Ljava/lang/Number;",
                        2,
                        &signature("    ", &["(TT;)V"])
                    ),
                    ctor("public", "Ljava/lang/constant/Constable;", 2, ""),
                ),
            ),
            smali("er/Sub", "er/Base", &format!("{base_integer}{sub_ctor}")),
            smali("er/GSub", "er/Base", &format!("{base_u}{sub_ctor}")),
            smali("er/NoCtorI", "er/Base", &base_integer),
            smali("er/GNoCtor", "er/Base", &base_u),
        ]
    }

    #[test]
    fn stub_super_calls_of_a_class_printed_raw_cast_to_the_erasure() {
        // `docs/DECOMPILE.md` §11: the defaults are cast to the types the class sees through
        // its generic superclass only when it prints that superclass. A class in
        // `erase_class` prints `extends Base`, where `(U) null` names a type variable it no
        // longer declares and `(Integer) null` fits both `Base(Number)` and
        // `Base(Constable)`: the erasure `(Number) null` selects the one constructor. The
        // same program printed generic keeps the seen types.
        let Some((_scratch, dex)) = common::smali::assemble("stub-erased", &erased_classes())
        else {
            return;
        };
        let artifact = common::open(&dex);
        let entries = common::entries(&artifact);
        let program = common::program(&entries, Some(common::embedded()));
        let s = program.symbols();
        let forced = BTreeSet::from(["Ler/Sub;-><init>(I)V", "Ler/GSub;-><init>(I)V"].map(|d| {
            s.lookup_method_desc(d)
                .unwrap_or_else(|| panic!("no method {d}"))
        }));
        let erased = BTreeSet::from(
            ["er/Sub", "er/GSub", "er/NoCtorI", "er/GNoCtor"]
                .map(|c| common::class_named(&program, c)),
        );
        let hooks = dexrs_decompile::Hooks::none();
        for (erase, integer, u) in [
            (true, "(Number) null", "(Number) null"),
            (false, "(Integer) null", "(U) null"),
        ] {
            let opts = DecompileOptions {
                force_fallback: forced.clone(),
                erase_class: if erase {
                    erased.clone()
                } else {
                    BTreeSet::new()
                },
                ..DecompileOptions::default()
            };
            let plan = dexrs_decompile::plan(&program, &opts, &hooks);
            let mut units: Vec<(String, String)> = Vec::new();
            for id in plan.unit_ids() {
                let o =
                    dexrs_decompile::decompile_unit(&program, &plan, id, &opts, &hooks).unwrap();
                units.push((o.path, o.text));
            }
            let text = |file: &str| {
                units
                    .iter()
                    .find(|(p, _)| p == file)
                    .map_or_else(|| panic!("no {file}"), |(_, t)| t.as_str())
            };
            for (file, simple, cast, stub) in [
                ("er/Sub.java", "Sub", integer, true),
                ("er/GSub.java", "GSub", u, true),
                ("er/NoCtorI.java", "NoCtorI", integer, false),
                ("er/GNoCtor.java", "GNoCtor", u, false),
            ] {
                let t = text(file);
                let header = if erase {
                    " extends Base {"
                } else {
                    " extends Base<"
                };
                assert!(t.contains(header), "erase {erase}:\n{t}");
                let call = format!("super({cast});");
                if stub {
                    assert!(t.contains(&call), "erase {erase}:\n{t}");
                } else {
                    let want = synthesised("private", simple, "", &call);
                    assert!(t.contains(&want), "erase {erase}:\n{t}");
                }
                for wrong in ["(U) null", "(Integer) null", "(Number) null"] {
                    if wrong != cast {
                        assert!(!t.contains(wrong), "erase {erase}: {wrong}\n{t}");
                    }
                }
            }
            let sources: Vec<(&str, &str)> = units
                .iter()
                .map(|(p, t)| (p.as_str(), t.as_str()))
                .collect();
            if let Some(r) = common::javac("stub-erased", &sources) {
                let all: Vec<&str> = units.iter().map(|(_, t)| t.as_str()).collect();
                r.unwrap_or_else(|e| {
                    panic!("erase {erase}: javac rejects:\n{}\n{e}", all.join("\n"))
                });
            }
        }
    }

    #[test]
    fn identity_hash_through_invoke_super_on_another_object() {
        // `docs/DECOMPILE.md` §10: `invoke-super Object.hashCode()` on another object in a
        // class whose superclass is `Object` is that object's identity hash, with a
        // `NullPointerException` on `null`; under another superclass it may run an override
        // and stays raw.
        let method = ".method public h(Ljava/lang/Object;)I\n    .registers 3\n\
                      \x20   invoke-super {p1}, Ljava/lang/Object;->hashCode()I\n\
                      \x20   move-result v0\n    return v0\n.end method\n\n\
                      .method public static n(Ljava/lang/Object;)V\n    .registers 2\n\
                      \x20   invoke-static {p0}, Ljava/util/Objects;->requireNonNull(Ljava/lang/Object;)Ljava/lang/Object;\n\
                      \x20   sget-object v0, Ljava/lang/System;->out:Ljava/io/PrintStream;\n\
                      \x20   return-void\n.end method\n";
        let base = format!("{}{method}", ctor("public", "", 1, ""));
        let classes = vec![
            smali("ih/Plain", "java/lang/Object", &base),
            smali(
                "ih/Base",
                "java/lang/Object",
                &format!(
                    "{}.method public hashCode()I\n    .registers 2\n    const/4 v0, 0x1\n    return v0\n.end method\n",
                    ctor("public", "", 1, "")
                ),
            ),
            smali(
                "ih/Sub",
                "ih/Base",
                &base.replace("Ljava/lang/Object;-><init>()V", "Lih/Base;-><init>()V"),
            ),
        ];
        let Some((_scratch, dex)) = common::smali::assemble("identity-hash", &classes) else {
            return;
        };
        let artifact = common::open(&dex);
        let entries = common::entries(&artifact);
        let program = common::program(&entries, Some(common::embedded()));
        let opts = DecompileOptions::default();
        let hooks = dexrs_decompile::Hooks::none();
        let plan = dexrs_decompile::plan(&program, &opts, &hooks);
        for id in plan.unit_ids() {
            let o = dexrs_decompile::decompile_unit(&program, &plan, id, &opts, &hooks).unwrap();
            let rewritten = o
                .text
                .contains("return System.identityHashCode(Objects.requireNonNull(obj));");
            match o.path.as_str() {
                "ih/Plain.java" => assert!(rewritten, "{}", o.text),
                "ih/Sub.java" => {
                    assert!(!rewritten, "{}", o.text);
                    assert!(
                        o.text.contains("invoke-super on another object"),
                        "{}",
                        o.text
                    );
                }
                _ => {}
            }
        }
    }

    #[test]
    fn verifier_rejected_method_prints_hollowed_placeholder() {
        // `docs/DECOMPILE.md` §11: a method whose lift fails with a hard ART verifier
        // rejection (`dexrs_lift::Error::verifier_rejects()`) prints the hollowed
        // placeholder and is counted under `hollowed`, while a non-verifier lift failure
        // (such as an exhausted lift budget) keeps a tier-4 stub with its fallback reason.
        let body = format!(
            "{}\n.method public static junk()I\n    .registers 2\n    \
             add-int v0, v1, v1\n    return v0\n.end method\n\n\
             .method public static ok(I)I\n    .registers 3\n    \
             add-int/lit8 v0, p0, 0x1\n    return v0\n.end method\n",
            ctor("public", "", 1, ""),
        );
        let Some((_scratch, dex)) = common::smali::assemble(
            "verifier-hollowed",
            &[smali("vh/Pack", "java/lang/Object", &body)],
        ) else {
            return;
        };
        assert_eq!(
            dexrs_decompile::count_hollowed_dex_methods(&std::fs::read(&dex).unwrap()),
            Some(1)
        );
        let artifact = common::open(&dex);
        let entries = common::entries(&artifact);
        let program = common::program(&entries, Some(common::embedded()));
        let hooks = dexrs_decompile::Hooks::none();

        // Positive: `junk()` reads an undefined register -> hollowed placeholder, compiles.
        let opts = DecompileOptions::default();
        let plan = dexrs_decompile::plan(&program, &opts, &hooks);
        let out = dexrs_decompile::decompile_unit(
            &program,
            &plan,
            plan.unit_ids().next().unwrap(),
            &opts,
            &hooks,
        )
        .unwrap();
        let junk = out
            .methods
            .iter()
            .find(|m| m.name.contains("junk"))
            .unwrap();
        assert!(junk.hollowed, "{junk:?}");
        assert!(junk.reasons.is_empty(), "{junk:?}");
        assert!(
            out.text
                .contains("/* dex-rs: body removed by the packer */"),
            "{}",
            out.text
        );
        assert!(!out.text.contains("dex-rs: tier 4"), "{}", out.text);
        let mut counts = dexrs_decompile::TierCounts::default();
        for m in &out.methods {
            counts.add_method(m);
        }
        assert_eq!(counts.hollowed, 1, "{counts:?}");
        assert_eq!(counts.bytecode, 0, "{counts:?}");
        if let Some(r) = common::javac(
            "verifier-hollowed",
            &[(out.path.as_str(), out.text.as_str())],
        ) {
            r.unwrap_or_else(|e| panic!("javac rejects:\n{}\n{e}", out.text));
        }

        // Negative: exhausting lift budget on `ok(I)I` is NOT a verifier rejection.
        let mut tight = DecompileOptions::default();
        tight.budgets.lift = 1;
        let out_tight = dexrs_decompile::decompile_unit(
            &program,
            &plan,
            plan.unit_ids().next().unwrap(),
            &tight,
            &hooks,
        )
        .unwrap();
        let ok = out_tight
            .methods
            .iter()
            .find(|m| m.name.contains("ok"))
            .unwrap();
        assert!(!ok.hollowed, "{ok:?}");
        assert_eq!(ok.tier, dexrs_ast::Tier::Bytecode, "{ok:?}");
        assert!(ok.reasons.iter().any(|r| r == "budget"), "{ok:?}");
    }
}
