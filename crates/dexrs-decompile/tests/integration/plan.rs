//! The plan of `docs/DECOMPILE.md` §2: units (rules 1 to 3, rule 2 to a fixpoint), aliases
//! by declaration and override group, the name environment, the throws summaries with
//! their call-graph fixpoint and precise rethrow, and the inner-class decisions (§8).
//!
//! `tests/data/plan.dex` is assembled from `tests/data/plan/*.smali` (the command is in
//! `A.smali`).

use super::common;

#[allow(
    clippy::print_stdout,
    clippy::unwrap_used,
    clippy::panic,
    clippy::indexing_slicing,
    reason = "test output and failures are the test's"
)]
mod tests {
    use std::path::PathBuf;

    use dexrs_decompile::DecompileOptions;
    use dexrs_idioms::Plan;
    use dexrs_model::{MethodId, Program};

    use super::common;

    fn plan_dex() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/data/plan.dex")
    }

    /// Runs `f` on the program and plan of `tests/data/plan.dex` with the embedded
    /// framework.
    fn with_plan_dex<R>(f: impl FnOnce(&Program<'_>, &Plan) -> R) -> R {
        let artifact = common::open(&plan_dex());
        let entries = common::entries(&artifact);
        let program = common::program(&entries, Some(common::embedded()));
        let plan = dexrs_decompile::plan(
            &program,
            &DecompileOptions::default(),
            &dexrs_decompile::Hooks::none(),
        );
        f(&program, &plan)
    }

    fn method(program: &Program<'_>, desc: &str) -> MethodId {
        program
            .symbols()
            .lookup_method_desc(desc)
            .unwrap_or_else(|| panic!("no method {desc}"))
    }

    fn printed_name(program: &Program<'_>, plan: &Plan, m: MethodId) -> String {
        plan.aliases().method_name(program.symbols(), m).to_owned()
    }

    #[test]
    fn units_follow_enclosing_annotations_and_references() {
        common::with_fixture(
            "java-inner.dex",
            Some(common::embedded()),
            &DecompileOptions::default(),
            |program, plan| {
                let top = common::class_named(program, "fx/java/inner/Inner");
                let unit = plan.unit_of(top).unwrap();
                assert_eq!(plan.unit(unit).unwrap().top(), top);
                // Rule (1): member, local and anonymous classes, transitively.
                for nested in [
                    "Inner$In",
                    "Inner$Nested",
                    "Inner$Nested$Deep",
                    "Inner$1",
                    "Inner$1LocalOp",
                    "Inner$Op",
                ] {
                    let c = common::class_named(program, &format!("fx/java/inner/{nested}"));
                    assert_eq!(plan.unit_of(c), Some(unit), "{nested}");
                }
                // Rule (2): d8's lambda classes, referenced only from the unit, and the
                // annotation class only they use.
                for synthetic in [
                    "fx/java/inner/Inner$0",
                    "fx/java/inner/Inner$9",
                    "com/android/tools/r8/annotations/LambdaMethod",
                ] {
                    let c = common::class_named(program, synthetic);
                    assert_eq!(plan.unit_of(c), Some(unit), "{synthetic}");
                }
                assert_eq!(plan.units().len(), 1, "one unit for the whole fixture");
            },
        );
    }

    #[test]
    fn rule_three_keeps_shared_and_plain_classes_apart() {
        with_plan_dex(|program, plan| {
            // Rule (2): Syn2, synthetic and referenced only from A, joins A's unit; Syn1,
            // referenced from A and from B, stays its own unit, as does every other class
            // of plan.dex but the nested enum Eh$Ev, its constant bodies Ev1 and Ev2 and one
            // of the cyclic Cy1 and Cy2
            // (enum_constant_bodies_without_annotations_join_their_enum_unit).
            let a = common::class_named(program, "t/A");
            let syn1 = common::class_named(program, "t/Syn1");
            let syn2 = common::class_named(program, "t/Syn2");
            assert_eq!(plan.unit_of(syn2), plan.unit_of(a), "Syn2 joins A's unit");
            assert_eq!(
                plan.unit(plan.unit_of(syn1).unwrap()).unwrap().top(),
                syn1,
                "Syn1 is referenced from two units"
            );
            let (cy1, cy2) = (
                common::class_named(program, "t/Cy1"),
                common::class_named(program, "t/Cy2"),
            );
            let nested = [
                syn2,
                common::class_named(program, "t/Eh$Ev"),
                common::class_named(program, "t/Ev1"),
                common::class_named(program, "t/Ev2"),
                common::class_named(program, "t/Io$In"),
                common::class_named(program, "t/Io$Leak"),
                cy1.max(cy2),
            ];
            assert_eq!(plan.units().len(), program.class_count() - nested.len());
            for c in program.classes().filter(|c| !nested.contains(&c.id)) {
                assert_eq!(plan.unit(plan.unit_of(c.id).unwrap()).unwrap().top(), c.id);
            }
        });
    }

    #[test]
    fn a_regenerated_bridge_is_renamed_with_its_target() {
        with_plan_dex(|program, plan| {
            // Bs extends Bx<String>: if(String) and its bridge if(Object) are one source
            // method, so the keyword `if` renames them with Bx.if, which the bridge
            // overrides; the printed if(String) still overrides Bx's method.
            let base = method(program, "Lt/Bx;->if(Ljava/lang/Object;)Ljava/lang/String;");
            let bridge = method(program, "Lt/Bs;->if(Ljava/lang/Object;)Ljava/lang/String;");
            let target = method(program, "Lt/Bs;->if(Ljava/lang/String;)Ljava/lang/String;");
            let names: Vec<String> = [base, bridge, target]
                .iter()
                .map(|&m| printed_name(program, plan, m))
                .collect();
            assert!(names[0].starts_with('m'), "{names:?}");
            assert_eq!(names[0], names[1], "{names:?}");
            assert_eq!(names[1], names[2], "the target is renamed with its bridge");
        });
    }

    #[test]
    fn printed_class_names_are_unique_and_legal() {
        with_plan_dex(|program, plan| {
            let s = program.symbols();
            let name = |d: &str| {
                let n = plan.aliases().class_name(s, s.lookup_type(d).unwrap());
                (n.package.into_owned(), n.simple.into_owned())
            };
            // a-b/X prints in package a_b, where a_b/X already lives: the made-printable
            // one is renamed, so the two units get different qualified names.
            let dashed = name("La-b/X;");
            let plain = name("La_b/X;");
            assert_eq!(plain, ("a_b".to_owned(), "X".to_owned()));
            assert_eq!(dashed.0, "a_b");
            assert_ne!(dashed, plain);
            assert!(dashed.1.starts_with('C'), "{dashed:?}");
            // `record` is a restricted identifier, not a legal class name.
            let record = name("Lt/record;");
            assert!(record.1.starts_with('C'), "{record:?}");
            let ty = s.lookup_type("Lt/record;").unwrap();
            assert_eq!(
                plan.aliases().class(ty).unwrap().renamed_from.as_deref(),
                Some("t.record")
            );
        });
    }

    #[test]
    fn fields_named_like_a_root_package_are_renamed_where_it_is_used() {
        with_plan_dex(|program, plan| {
            let s = program.symbols();
            let field = |class: &str, name: &str| {
                let f = s
                    .field_ids()
                    .find(|&f| {
                        let x = s.get_field(f).unwrap();
                        s.type_desc(x.class) == class && s.get_string(x.name) == Some(name)
                    })
                    .unwrap_or_else(|| panic!("no field {class}.{name}"));
                plan.aliases().field_name(s, f).to_owned()
            };
            // Frs, a subclass of Fq, names org.json.JSONObject: Fq.org is in its scope.
            assert!(field("Lt/Fq;", "org").starts_with('f'));
            // Nothing in Fq's scope names a javax class.
            assert_eq!(field("Lt/Fq;", "javax"), "javax");
            // Fr calls t.T.plain().
            assert!(field("Lt/Fr;", "t").starts_with('f'));
        });
    }

    #[test]
    fn methods_are_renamed_by_override_group() {
        with_plan_dex(|program, plan| {
            let a = method(program, "Lt/A;->if()V");
            let b = method(program, "Lt/B;->if()V");
            let i = method(program, "Lt/I;->if()V");
            let rep = a.min(b).min(i);
            let expected = format!("m{}", rep.0);
            for m in [a, b, i] {
                assert_eq!(
                    printed_name(program, plan, m),
                    expected,
                    "{}",
                    program.symbols().method_descriptor(m)
                );
                assert_eq!(
                    plan.aliases().method(m).unwrap().renamed_from.as_deref(),
                    Some("if")
                );
            }
            // A reference through a class that only inherits the method agrees.
            if let Some(via_c) = program.symbols().lookup_method_desc("Lt/C;->if()V") {
                assert_eq!(printed_name(program, plan, via_c), expected);
            }
            // Two methods with one parameter list: the later is renamed.
            let first = method(program, "Lt/F;->get()I");
            let second = method(program, "Lt/F;->get()Ljava/lang/String;");
            let (keep, renamed) = if first < second {
                (first, second)
            } else {
                (second, first)
            };
            let names = [
                printed_name(program, plan, keep),
                printed_name(program, plan, renamed),
            ];
            assert!(names.contains(&"get".to_owned()), "{names:?}");
            assert!(names.iter().any(|n| n.starts_with('m')), "{names:?}");
            // javac's lambda methods are always renamed.
            let lambda = method(program, "Lt/F;->lambda$x$0()V");
            assert_eq!(
                printed_name(program, plan, lambda),
                format!("m{}", lambda.0)
            );
            // A framework override group is never renamed.
            let run = method(program, "Lt/T;->run()V");
            assert_eq!(printed_name(program, plan, run), "run");
        });
    }

    #[test]
    fn an_inherited_implementation_of_a_framework_interface_keeps_its_name() {
        with_plan_dex(|program, plan| {
            // U extends S implements Runnable without declaring run(): the union-find link
            // between Runnable.run and the S.run()V that U inherits puts S.run()V in a
            // framework group, so of S's two run() methods the other one is renamed.
            let inherited = method(program, "Lt/S;->run()V");
            let other = method(program, "Lt/S;->run()I");
            assert_eq!(printed_name(program, plan, inherited), "run");
            assert_eq!(
                printed_name(program, plan, other),
                format!("m{}", other.0),
                "the duplicate outside the framework group is renamed"
            );
        });
    }

    #[test]
    fn throws_follow_the_call_graph_with_precise_rethrow() {
        with_plan_dex(|program, plan| {
            let s = program.symbols();
            let io = s.lookup_type("Ljava/io/IOException;").unwrap();
            let exception = s.lookup_type("Ljava/lang/Exception;").unwrap();
            let t = |d: &str| plan.throws(method(program, d)).cloned().unwrap_or_default();
            let declared = t("Lt/T;->io()V");
            assert!(declared.from_annotation);
            assert_eq!(&*declared.printed, &[io]);
            let caller = t("Lt/T;->callsIo()V");
            assert!(!caller.from_annotation);
            assert_eq!(
                &*caller.printed,
                &[io],
                "a caller without Throws prints its callee's"
            );
            let rethrow = t("Lt/T;->rethrow()V");
            assert_eq!(
                &*rethrow.printed,
                &[io],
                "catch (Exception e) {{ throw e; }} rethrows IOException only"
            );
            let caught = t("Lt/T;->caughtFirst()V");
            assert!(
                caught.printed.is_empty() && caught.raised.is_empty(),
                "{caught:?}"
            );
            let plain = t("Lt/T;->plain()V");
            assert_eq!(&*plain.printed, &[exception]);
            let run = t("Lt/T;->run()V");
            assert!(
                run.printed.is_empty(),
                "Runnable.run declares nothing: {run:?}"
            );
            assert_eq!(&*run.undeclarable, &[io]);
            // An override through a bridge (`String get()` of a `Supplier`) and a method a
            // subclass implements an interface with are held to that interface, annotated or
            // not; what they call prints nothing in turn.
            for m in ["Lt/Ov;->get()Ljava/lang/String;", "Lt/Ov;->run()V"] {
                let x = t(m);
                assert!(x.printed.is_empty(), "{m}: {x:?}");
                assert_eq!(&*x.undeclarable, &[io], "{m}");
            }
            let bridge = t("Lt/Ov;->get()Ljava/lang/Object;");
            assert!(bridge.raised.is_empty(), "{bridge:?}");
            // `throw null` raises NullPointerException: nothing checked, here or in callers;
            // an array's clone() declares nothing, even called as Object.clone().
            for m in [
                "Lt/T;->throwNull()V",
                "Lt/T;->callsThrowNull()V",
                "Lt/T;->arrayClone([I)Ljava/lang/Object;",
            ] {
                let x = t(m);
                assert!(x.printed.is_empty() && x.raised.is_empty(), "{m}: {x:?}");
            }
            // Two catch (Throwable) values merged into one variable and thrown: the variable
            // is no catch parameter, so its type is declared, not the precise IOException.
            let throwable = s.lookup_type("Ljava/lang/Throwable;").unwrap();
            assert_eq!(&*t("Lt/T;->merged(Z)V").printed, &[throwable]);
            // A static initialiser can declare nothing: what it raises is undeclarable.
            let clinit = t("Lt/K;-><clinit>()V");
            assert!(clinit.printed.is_empty(), "{clinit:?}");
            assert_eq!(&*clinit.undeclarable, &[io]);
        });
    }

    #[test]
    fn synthetic_field_names_are_renamed_everywhere() {
        common::with_fixture(
            "java-inner.dex",
            Some(common::embedded()),
            &DecompileOptions::default(),
            |program, plan| {
                let s = program.symbols();
                let mut seen = 0;
                for f in s.field_ids() {
                    let name = s.get_field(f).and_then(|x| s.get_string(x.name)).unwrap();
                    if name.starts_with("val$") {
                        let printed = plan.aliases().field_name(s, f);
                        assert!(printed.starts_with('f'), "{name} prints as {printed}");
                        assert_eq!(
                            plan.aliases().field(f).unwrap().renamed_from.as_deref(),
                            Some(name)
                        );
                        seen += 1;
                    }
                }
                assert!(seen > 0);
            },
        );
        common::with_fixture(
            "java-java17.dex",
            Some(common::embedded()),
            &DecompileOptions::default(),
            |program, plan| {
                let s = program.symbols();
                let asserts = s
                    .field_ids()
                    .filter(|&f| {
                        s.get_field(f).and_then(|x| s.get_string(x.name))
                            == Some("$assertionsDisabled")
                    })
                    .count();
                assert!(asserts > 0);
                for f in s.field_ids() {
                    if s.get_field(f).and_then(|x| s.get_string(x.name))
                        == Some("$assertionsDisabled")
                    {
                        assert_ne!(plan.aliases().field_name(s, f), "$assertionsDisabled");
                    }
                }
            },
        );
    }

    #[test]
    fn nested_classes_print_under_their_outer_class() {
        common::with_fixture(
            "java-inner.dex",
            Some(common::embedded()),
            &DecompileOptions::default(),
            |program, plan| {
                let s = program.symbols();
                let inner = s.lookup_type("Lfx/java/inner/Inner;").unwrap();
                let name = |d: &str| plan.aliases().class_name(s, s.lookup_type(d).unwrap());
                let member = name("Lfx/java/inner/Inner$In;");
                assert_eq!(member.simple, "In");
                assert_eq!(member.outer, Some(inner));
                assert_eq!(member.package, "fx.java.inner");
                // An anonymous class has a generated name, used only when finish places it.
                let anonymous = name("Lfx/java/inner/Inner$1;");
                assert!(anonymous.simple.starts_with('C'), "{}", anonymous.simple);
                // A synthetic class of rule (2) is a member of the top-level class.
                let lambda = name("Lfx/java/inner/Inner$0;");
                assert_eq!(lambda.outer, Some(inner));
                // The name environment knows the member types and the package's types.
                assert!(plan.env().has_member_type(inner, "In"));
                assert!(plan.env().has_member_type(inner, "Nested"));
                assert!(plan.env().package_has("fx.java.inner", "Inner"));
            },
        );
    }

    #[test]
    fn enum_constants_are_named_after_the_names_their_static_initialiser_passes() {
        with_plan_dex(|program, plan| {
            let s = program.symbols();
            let field = |desc: &str| {
                s.lookup_field_desc(desc)
                    .unwrap_or_else(|| panic!("no field {desc}"))
            };
            let printed = |desc: &str| plan.aliases().field_name(s, field(desc)).to_owned();
            let from = |desc: &str| {
                plan.aliases()
                    .field(field(desc))
                    .and_then(|a| a.renamed_from.as_deref().map(str::to_owned))
            };
            // R8 renamed the fields; the names `name()` returns come from <clinit>.
            assert_eq!(printed("Lt/En;->a:Lt/En;"), "RED");
            assert_eq!(printed("Lt/En;->b:Lt/En;"), "GREEN");
            assert_eq!(printed("Lt/En;->c:Lt/En;"), "BLUE");
            assert_eq!(from("Lt/En;->a:Lt/En;").as_deref(), Some("a"));
            // A name literal of the constructor the creation calls, passed on by `this(..)`.
            assert_eq!(printed("Lt/En;->d:Lt/En;"), "CONST");
            // No identifier, a keyword: the field keeps its name.
            assert_eq!(printed("Lt/En;->e:Lt/En;"), "e");
            assert_eq!(printed("Lt/En;->f:Lt/En;"), "f");
            // The field whose name a constant claims is renamed like any colliding field.
            let red = field("Lt/En;->RED:I");
            assert_eq!(printed("Lt/En;->RED:I"), format!("f{}", red.0));
            assert_eq!(from("Lt/En;->RED:I").as_deref(), Some("RED"));
            // The values array keeps its name; the pass hides it.
            assert_eq!(printed("Lt/En;->g:[Lt/En;"), "g");
            // A constant built through a body class's constructor, and a reference to it
            // through the body class, which resolves to the enum's field.
            assert_eq!(printed("Lt/Eh$Ev;->x:Lt/Eh$Ev;"), "ONE");
            assert_eq!(printed("Lt/Eh$Ev;->z:Lt/Eh$Ev;"), "TWO");
            assert_eq!(printed("Lt/Ev1;->x:Lt/Eh$Ev;"), "ONE");
            assert_eq!(from("Lt/Ev1;->x:Lt/Eh$Ev;").as_deref(), Some("x"));
        });
    }

    #[test]
    fn enum_constant_bodies_without_annotations_join_their_enum_unit() {
        with_plan_dex(|program, plan| {
            let unit = |name: &str| plan.unit_of(common::class_named(program, name)).unwrap();
            // Ev1 (ACC_ENUM, as javac and R8 mark bodies) and Ev2 (as kotlinc writes an entry
            // class, without the flag) extend the nested enum Eh$Ev, which rule (1) puts in
            // Eh's unit.
            let eh = unit("t/Eh");
            assert_eq!(unit("t/Eh$Ev"), eh);
            assert_eq!(unit("t/Ev1"), eh);
            assert_eq!(unit("t/Ev2"), eh);
            assert_eq!(
                plan.unit(eh).unwrap().top(),
                common::class_named(program, "t/Eh")
            );
            // A cycle of superclasses is cut: one unit, under the smaller class.
            let (cy1, cy2) = (
                common::class_named(program, "t/Cy1"),
                common::class_named(program, "t/Cy2"),
            );
            assert_eq!(unit("t/Cy1"), unit("t/Cy2"));
            assert_eq!(plan.unit(unit("t/Cy1")).unwrap().top(), cy1.min(cy2));
            // Enums that are no constant bodies stay their own units.
            let en = common::class_named(program, "t/En");
            assert_eq!(plan.unit(unit("t/En")).unwrap().top(), en);
            // The body class prints as a member of its enum when it prints at all.
            let s = program.symbols();
            let alias = plan
                .aliases()
                .class_name(s, s.lookup_type("Lt/Ev1;").unwrap());
            assert_eq!(alias.outer, s.lookup_type("Lt/Eh$Ev;"));
        });
    }

    #[test]
    fn a_static_accessor_reading_the_outer_field_keeps_the_class_out_of_the_inner_table() {
        // `sa/O$In` has javac's outer field, stored before `super()`, and a static method that
        // reads it from its parameter: Java names that instance through no `Outer.this`.
        let class = |name: &str, sup: &str, body: &str| {
            (
                format!("{}.smali", name.replace('/', "_")),
                format!(".class public L{name};\n.super L{sup};\n\n{body}"),
            )
        };
        let classes = [
            class("sa/O", "java/lang/Object", ""),
            class(
                "sa/O$In",
                "java/lang/Object",
                ".annotation system Ldalvik/annotation/EnclosingClass;\n    value = Lsa/O;\n\
                 .end annotation\n\n.annotation system Ldalvik/annotation/InnerClass;\n    \
                 accessFlags = 0x1\n    name = \"In\"\n.end annotation\n\n\
                 .field final synthetic this$0:Lsa/O;\n\n\
                 .method public constructor <init>(Lsa/O;)V\n    .registers 2\n    \
                 iput-object p1, p0, Lsa/O$In;->this$0:Lsa/O;\n    \
                 invoke-direct {p0}, Ljava/lang/Object;-><init>()V\n    return-void\n\
                 .end method\n\n.method public static synthetic a(Lsa/O$In;)Lsa/O;\n    \
                 .registers 1\n    iget-object p0, p0, Lsa/O$In;->this$0:Lsa/O;\n    \
                 return-object p0\n.end method\n",
            ),
        ];
        let Some((_scratch, dex)) = common::smali::assemble("static-accessor", &classes) else {
            return;
        };
        let artifact = common::open(&dex);
        let entries = common::entries(&artifact);
        let program = common::program(&entries, Some(common::embedded()));
        let plan = dexrs_decompile::plan(
            &program,
            &DecompileOptions::default(),
            &dexrs_decompile::Hooks::none(),
        );
        assert!(
            plan.inner(common::class_named(&program, "sa/O$In"))
                .is_none()
        );
    }

    /// The plan holds the program's inner-class decisions (`docs/DECOMPILE.md` §8): `t/Io$In`
    /// (R8-renamed outer field `b`, stored from the parameter before `super()`, read through
    /// `this` only) is inner with that field and parameter dropping; `t/Io$Leak`, whose outer
    /// field `t/IoR` reads in another unit, is not, whatever its unit would decide. javac's
    /// `Inner$In` is inner in all three builds of the inner fixture and the static
    /// `Inner$Nested` is not.
    #[test]
    fn the_plan_decides_once_which_member_classes_are_inner() {
        with_plan_dex(|program, plan| {
            let s = program.symbols();
            let table = plan.inner_table().unwrap();
            let in_ = common::class_named(program, "t/Io$In");
            let d = plan.inner(in_).unwrap();
            let b = s.lookup_field_desc("Lt/Io$In;->b:Lt/Io;").unwrap();
            assert_eq!(d.outer_field, Some(b));
            let ctor = method(program, "Lt/Io$In;-><init>(Lt/Io;)V");
            assert_eq!(d.dropped.get(&ctor), Some(&vec![(0, b)]));
            assert!(
                plan.inner(common::class_named(program, "t/Io$Leak"))
                    .is_none()
            );
            assert!(
                table
                    .iter()
                    .all(|(c, _)| c != common::class_named(program, "t/IoR"))
            );
            // In ClassId order, and the same whatever the thread count.
            let one = rayon::ThreadPoolBuilder::new()
                .num_threads(1)
                .build()
                .unwrap()
                .install(|| {
                    dexrs_decompile::plan(
                        program,
                        &DecompileOptions::default(),
                        &dexrs_decompile::Hooks::none(),
                    )
                });
            assert_eq!(one.inner_table(), Some(table));
        });
        for v in ["", ".release", ".r8"] {
            common::with_fixture(
                &format!("java-inner{v}.dex"),
                Some(common::embedded()),
                &DecompileOptions::default(),
                |program, plan| {
                    let inner = common::class_named(program, "fx/java/inner/Inner$In");
                    let nested = common::class_named(program, "fx/java/inner/Inner$Nested");
                    assert!(plan.inner(inner).is_some(), "Inner$In in java-inner{v}");
                    assert!(
                        plan.inner(nested).is_none(),
                        "Inner$Nested in java-inner{v}"
                    );
                },
            );
        }
    }

    /// A static class `<name>` with one static method `m()V` that calls `calls`.
    fn smali_class(name: &str, calls: &[&str]) -> (String, String) {
        let body: String = calls
            .iter()
            .map(|c| ["    invoke-static {}, L", c, ";->m()V\n"].concat())
            .collect::<Vec<_>>()
            .concat();
        (
            format!("{}.smali", name.replace('/', "_")),
            format!(
                ".class public L{name};\n.super Ljava/lang/Object;\n\n\
                 .method public static m()V\n    .registers 1\n{body}    return-void\n\
                 .end method\n"
            ),
        )
    }

    /// The plan guarantees that a type whose root package is obscured can be imported
    /// (`docs/DECOMPILE.md` §7, obscured packages): in `p.k`, whose own name obscures the
    /// root package `k`, the referenced `k.d` must print by its simple name, which `q.d`
    /// (also referenced) takes too, so `k.d` gets a class alias; `k.f` collides with `p.f`
    /// of the unit's package and is renamed as well. `q.d` (its root `q` is free) and `k.e`
    /// (no collision) keep their names, and so do the classes of `p`.
    #[test]
    fn a_type_under_an_obscured_root_package_whose_name_is_taken_gets_an_alias() {
        let classes = [
            smali_class("p/k", &["k/d", "q/d", "k/e", "k/f"]),
            smali_class("p/f", &[]),
            smali_class("k/d", &[]),
            smali_class("k/e", &[]),
            smali_class("k/f", &[]),
            smali_class("q/d", &[]),
        ];
        let Some((_scratch, dex)) = common::smali::assemble("obscured", &classes) else {
            return;
        };
        let artifact = common::open(&dex);
        let entries = common::entries(&artifact);
        let program = common::program(&entries, Some(common::embedded()));
        let plan = dexrs_decompile::plan(
            &program,
            &DecompileOptions::default(),
            &dexrs_decompile::Hooks::none(),
        );
        let s = program.symbols();
        let name = |d: &str| {
            let ty = s.lookup_type(d).unwrap();
            let a = plan.aliases().class_name(s, ty);
            format!("{}.{}", a.package, a.simple)
        };
        let kd = common::class_named(&program, "k/d");
        let kf = common::class_named(&program, "k/f");
        assert_eq!(name("Lk/d;"), format!("k.C{}", kd.0));
        assert_eq!(name("Lk/f;"), format!("k.C{}", kf.0));
        let alias = plan
            .aliases()
            .class(s.lookup_type("Lk/d;").unwrap())
            .unwrap();
        assert_eq!(alias.renamed_from.as_deref(), Some("k.d"));
        for (d, kept) in [
            ("Lq/d;", "q.d"),
            ("Lk/e;", "k.e"),
            ("Lp/k;", "p.k"),
            ("Lp/f;", "p.f"),
        ] {
            assert_eq!(name(d), kept);
        }
    }

    /// Runs `f` on the program (with the embedded framework) and plan of the smali
    /// `classes`, assembled at test time; nothing when smali cannot run.
    fn with_smali(name: &str, classes: &[(String, String)], f: impl FnOnce(&Program<'_>, &Plan)) {
        let Some((_scratch, dex)) = common::smali::assemble(name, classes) else {
            return;
        };
        let artifact = common::open(&dex);
        let entries = common::entries(&artifact);
        let program = common::program(&entries, Some(common::embedded()));
        let plan = dexrs_decompile::plan(
            &program,
            &DecompileOptions::default(),
            &dexrs_decompile::Hooks::none(),
        );
        f(&program, &plan);
    }

    /// The units holding the classes `names` (binary names), decompiled, as (path, text).
    fn decompiled(program: &Program<'_>, plan: &Plan, names: &[&str]) -> Vec<(String, String)> {
        let opts = DecompileOptions::default();
        let mut units: Vec<dexrs_idioms::UnitId> = names
            .iter()
            .map(|n| plan.unit_of(common::class_named(program, n)).unwrap())
            .collect();
        units.sort_unstable();
        units.dedup();
        units
            .into_iter()
            .map(|u| {
                let out = dexrs_decompile::decompile_unit(
                    program,
                    plan,
                    u,
                    &opts,
                    &dexrs_decompile::Hooks::none(),
                )
                .unwrap();
                (out.path.clone(), out.text)
            })
            .collect()
    }

    /// Compiles `units` together with javac, failing with their text when it rejects them.
    fn compiles(name: &str, units: &[(String, String)]) {
        let sources: Vec<(&str, &str)> = units
            .iter()
            .map(|(p, t)| (p.as_str(), t.as_str()))
            .collect();
        if let Some(r) = common::javac(name, &sources) {
            let all: Vec<&str> = units.iter().map(|(_, t)| t.as_str()).collect();
            r.unwrap_or_else(|e| panic!("javac rejects:\n{}\n{e}", all.join("\n")));
        }
    }

    /// `pkg/Lang`, an enum in javac's shape whose `<clinit>` creates its constants with the
    /// names `"java"` (in the field R8 renamed `a`) and `"kotlinx"`.
    fn lang_enum() -> (String, String) {
        let text = r#".class public final enum Lpkg/Lang;
.super Ljava/lang/Enum;
.source "SourceFile"

.annotation system Ldalvik/annotation/Signature;
    value = {
        "Ljava/lang/Enum<",
        "Lpkg/Lang;",
        ">;"
    }
.end annotation

.field private static final synthetic $VALUES:[Lpkg/Lang;
.field public static final enum a:Lpkg/Lang;
.field public static final enum kotlinx:Lpkg/Lang;

.method static constructor <clinit>()V
    .registers 4
    new-instance v0, Lpkg/Lang;
    const-string v1, "java"
    const/4 v2, 0x0
    invoke-direct {v0, v1, v2}, Lpkg/Lang;-><init>(Ljava/lang/String;I)V
    sput-object v0, Lpkg/Lang;->a:Lpkg/Lang;
    new-instance v0, Lpkg/Lang;
    const-string v1, "kotlinx"
    const/4 v2, 0x1
    invoke-direct {v0, v1, v2}, Lpkg/Lang;-><init>(Ljava/lang/String;I)V
    sput-object v0, Lpkg/Lang;->kotlinx:Lpkg/Lang;
    const/4 v0, 0x2
    new-array v0, v0, [Lpkg/Lang;
    sget-object v1, Lpkg/Lang;->a:Lpkg/Lang;
    const/4 v2, 0x0
    aput-object v1, v0, v2
    sget-object v1, Lpkg/Lang;->kotlinx:Lpkg/Lang;
    const/4 v2, 0x1
    aput-object v1, v0, v2
    sput-object v0, Lpkg/Lang;->$VALUES:[Lpkg/Lang;
    return-void
.end method

.method private constructor <init>(Ljava/lang/String;I)V
    .registers 3
    invoke-direct {p0, p1, p2}, Ljava/lang/Enum;-><init>(Ljava/lang/String;I)V
    return-void
.end method

.method public static valueOf(Ljava/lang/String;)Lpkg/Lang;
    .registers 2
    const-class v0, Lpkg/Lang;
    invoke-static {v0, p0}, Ljava/lang/Enum;->valueOf(Ljava/lang/Class;Ljava/lang/String;)Ljava/lang/Enum;
    move-result-object v0
    check-cast v0, Lpkg/Lang;
    return-object v0
.end method

.method public static values()[Lpkg/Lang;
    .registers 1
    sget-object v0, Lpkg/Lang;->$VALUES:[Lpkg/Lang;
    invoke-virtual {v0}, [Lpkg/Lang;->clone()Ljava/lang/Object;
    move-result-object v0
    check-cast v0, [Lpkg/Lang;
    return-object v0
.end method
"#;
        ("pkg_Lang.smali".to_owned(), text.to_owned())
    }

    /// An enum constant keeps the name its `<clinit>` creates it with (`docs/DECOMPILE.md`
    /// §2), which `name()`, `toString()` and `valueOf` return, even when that name is a root
    /// package used in its scope (`java`: `java.lang.Enum` is its superclass): the
    /// obscured-package rule handles the types under the root instead. `kotlinx/Use.f()`
    /// returns `Lang.a.name()`, which is `"java"` in the original and must stay so: both
    /// units print without a class-level fallback, compile, and `f()` returns `java`.
    #[test]
    fn an_enum_constant_named_like_a_root_package_keeps_its_name() {
        let use_class = (
            "kotlinx_Use.smali".to_owned(),
            ".class public Lkotlinx/Use;\n.super Ljava/lang/Object;\n\n\
             .method public constructor <init>()V\n    .registers 1\n    \
             invoke-direct {p0}, Ljava/lang/Object;-><init>()V\n    return-void\n.end method\n\n\
             .method public static f()Ljava/lang/String;\n    .registers 1\n    \
             sget-object v0, Lpkg/Lang;->a:Lpkg/Lang;\n    \
             invoke-virtual {v0}, Lpkg/Lang;->name()Ljava/lang/String;\n    \
             move-result-object v0\n    return-object v0\n.end method\n"
                .to_owned(),
        );
        let classes = [lang_enum(), use_class];
        with_smali("enum-root-name", &classes, |program, plan| {
            let s = program.symbols();
            let field = |name: &str| {
                let lang = s.lookup_type("Lpkg/Lang;").unwrap();
                let def = program.class(lang).unwrap();
                def.fields
                    .iter()
                    .map(|f| f.id)
                    .find(|&f| s.get_field(f).and_then(|x| s.get_string(x.name)) == Some(name))
                    .unwrap()
            };
            assert_eq!(plan.aliases().field_name(s, field("a")), "java");
            assert_eq!(plan.aliases().field_name(s, field("kotlinx")), "kotlinx");
            let units = decompiled(program, plan, &["pkg/Lang", "kotlinx/Use"]);
            let text: Vec<&str> = units.iter().map(|(_, t)| t.as_str()).collect();
            let all = text.join("\n");
            assert!(all.contains("    java,"), "{all}");
            assert!(!all.contains("class-level fallback"), "{all}");
            assert!(all.contains("Lang.java.name()"), "{all}");
            let mut sources = units.clone();
            sources.push((
                "m/Main.java".to_owned(),
                "package m;\npublic class Main {\n    public static void main(String[] a) {\n        \
                 System.out.print(kotlinx.Use.f() + \",\" + pkg.Lang.valueOf(\"java\").ordinal());\n    }\n}\n"
                    .to_owned(),
            ));
            let sources: Vec<(&str, &str)> = sources
                .iter()
                .map(|(p, t)| (p.as_str(), t.as_str()))
                .collect();
            if let Some(r) = common::java_run("enum-root-name", &sources, "m.Main") {
                assert_eq!(r.unwrap_or_else(|e| panic!("{all}\n{e}")), "java,0");
            }
        });
    }

    /// A static class `<name>` with one static method `m()V` that calls `calls`, and the
    /// annotation lines `annotations`.
    fn smali_class_with(name: &str, calls: &[&str], annotations: &str) -> (String, String) {
        let (file, text) = smali_class(name, calls);
        let text = text.replacen(
            ".super Ljava/lang/Object;\n",
            &format!(".super Ljava/lang/Object;\n{annotations}"),
            1,
        );
        (file, text)
    }

    /// A type of the unit's own package that a member type in scope shadows prints
    /// qualified, so under an obscured root it gets an alias too (`docs/DECOMPILE.md` §7): in
    /// package `k`, the class `k.k` obscures the root `k`, and `k.u`, whose member class `a`
    /// shadows `k.a`, can name `k.a` neither as `a` nor as `k.a`. `k.a` is renamed; `k.k`,
    /// `k.u` and its member keep their names, and the units compile.
    #[test]
    fn a_same_package_type_a_member_shadows_under_an_obscured_root_gets_an_alias() {
        let member = ".annotation system Ldalvik/annotation/EnclosingClass;\n    value = Lk/u;\n\
                      .end annotation\n.annotation system Ldalvik/annotation/InnerClass;\n    \
                      accessFlags = 0x9\n    name = \"a\"\n.end annotation\n";
        let outer = ".annotation system Ldalvik/annotation/MemberClasses;\n    value = {\n        \
                     Lk/u$a;\n    }\n.end annotation\n";
        let classes = [
            smali_class("k/k", &[]),
            smali_class("k/a", &[]),
            smali_class_with("k/u", &["k/a", "k/u$a", "k/k"], outer),
            smali_class_with("k/u$a", &[], member),
        ];
        with_smali("obscured-same-package", &classes, |program, plan| {
            let s = program.symbols();
            let name = |d: &str| {
                let a = plan.aliases().class_name(s, s.lookup_type(d).unwrap());
                format!("{}.{}", a.package, a.simple)
            };
            let ka = common::class_named(program, "k/a");
            assert_eq!(name("Lk/a;"), format!("k.C{}", ka.0));
            assert_eq!(name("Lk/k;"), "k.k");
            assert_eq!(name("Lk/u;"), "k.u");
            let units = decompiled(program, plan, &["k/u", "k/a", "k/k"]);
            compiles("obscured-same-package", &units);
        });
    }

    /// The name environment of a unit records a type of its package named like the first
    /// segment of a type it names (`docs/DECOMPILE.md` §2, "Name environment"): `p.x` names
    /// `k.d` and not `p.k`, whose name obscures the root `k` in package `p`, so the printer
    /// imports `k.d` instead of writing `k.d`, which javac would read as a member of `p.k`;
    /// also when it prints `p.x` with every type qualified (`qualify_all`, the
    /// recompilation oracle's retry), where only a type whose qualified name cannot mean it
    /// is imported.
    #[test]
    fn a_package_type_named_like_a_root_of_a_named_type_is_in_the_unit_s_environment() {
        let classes = [
            smali_class("p/x", &["k/d"]),
            smali_class("p/k", &[]),
            smali_class("k/d", &[]),
        ];
        with_smali("env-root-segment", &classes, |program, plan| {
            let mut units = decompiled(program, plan, &["p/x", "p/k", "k/d"]);
            let x_class = common::class_named(program, "p/x");
            let qualified = DecompileOptions {
                print: dexrs_ast::PrintOptions {
                    qualify_all: std::collections::BTreeSet::from([x_class]),
                    ..dexrs_ast::PrintOptions::default()
                },
                ..DecompileOptions::default()
            };
            let x_unit = plan.unit_of(x_class).unwrap();
            let x = dexrs_decompile::decompile_unit(
                program,
                plan,
                x_unit,
                &qualified,
                &dexrs_decompile::Hooks::none(),
            )
            .unwrap();
            for text in units
                .iter()
                .filter(|(p, _)| p.ends_with("p/x.java"))
                .map(|(_, t)| t.as_str())
                .chain([x.text.as_str()])
            {
                assert!(text.contains("import k.d;"), "{text}");
                assert!(!text.contains("k.d.m()"), "{text}");
            }
            compiles("env-root-segment", &units);
            units.retain(|(p, _)| !p.ends_with("p/x.java"));
            units.push((x.path.clone(), x.text));
            compiles("env-root-segment-qualified", &units);
        });
    }

    /// `e/E` is an abstract enum whose constant `A` is an instance of `e/Foo`, a subclass
    /// without `ACC_ENUM` or enclosing annotations that `e/Bar` creates too: it is no
    /// constant body (`docs/DECOMPILE.md` §2 admits `ACC_ENUM` bodies) and stays its own
    /// unit. `e/F`'s entry class `e/Ent`, which only `F`'s `<clinit>` creates (kotlinc's
    /// entry classes have no `ACC_ENUM`), joins `F`'s unit.
    #[test]
    fn a_subclass_of_an_enum_created_elsewhere_is_no_constant_body() {
        let enum_class = |name: &str, body: &str| {
            (
                format!("e_{name}.smali"),
                format!(
                    ".class public abstract enum Le/{name};\n.super Ljava/lang/Enum;\n\n\
                     .field public static final enum A:Le/{name};\n\n\
                     .method static constructor <clinit>()V\n    .registers 3\n    \
                     new-instance v0, Le/{body};\n    const-string v1, \"A\"\n    const/4 v2, 0x0\n    \
                     invoke-direct {{v0, v1, v2}}, Le/{body};-><init>(Ljava/lang/String;I)V\n    \
                     sput-object v0, Le/{name};->A:Le/{name};\n    return-void\n.end method\n\n\
                     .method protected constructor <init>(Ljava/lang/String;I)V\n    .registers 3\n    \
                     invoke-direct {{p0, p1, p2}}, Ljava/lang/Enum;-><init>(Ljava/lang/String;I)V\n    \
                     return-void\n.end method\n"
                ),
            )
        };
        let body = |name: &str, sup: &str| {
            (
                format!("e_{name}.smali"),
                format!(
                    ".class public final Le/{name};\n.super Le/{sup};\n\n\
                     .method public constructor <init>(Ljava/lang/String;I)V\n    .registers 3\n    \
                     invoke-direct {{p0, p1, p2}}, Le/{sup};-><init>(Ljava/lang/String;I)V\n    \
                     return-void\n.end method\n"
                ),
            )
        };
        let bar = (
            "e_Bar.smali".to_owned(),
            ".class public Le/Bar;\n.super Ljava/lang/Object;\n\n\
             .method public static g()Le/E;\n    .registers 3\n    new-instance v0, Le/Foo;\n    \
             const-string v1, \"B\"\n    const/4 v2, 0x1\n    \
             invoke-direct {v0, v1, v2}, Le/Foo;-><init>(Ljava/lang/String;I)V\n    \
             return-object v0\n.end method\n"
                .to_owned(),
        );
        let classes = [
            enum_class("E", "Foo"),
            body("Foo", "E"),
            bar,
            enum_class("F", "Ent"),
            body("Ent", "F"),
        ];
        with_smali("enum-body-elsewhere", &classes, |program, plan| {
            let unit = |n: &str| plan.unit_of(common::class_named(program, n)).unwrap();
            assert_ne!(unit("e/Foo"), unit("e/E"));
            assert_eq!(unit("e/Ent"), unit("e/F"));
        });
    }

    /// The program and plan of the smali `classes` with `opts`; nothing when smali cannot
    /// run.
    fn with_smali_opts(
        name: &str,
        classes: &[(String, String)],
        opts: &DecompileOptions,
        f: impl FnOnce(&Program<'_>, &Plan),
    ) {
        let Some((_scratch, dex)) = common::smali::assemble(name, classes) else {
            return;
        };
        let artifact = common::open(&dex);
        let entries = common::entries(&artifact);
        let program = common::program(&entries, Some(common::embedded()));
        let plan = dexrs_decompile::plan(&program, opts, &dexrs_decompile::Hooks::none());
        f(&program, &plan);
    }

    /// The smali of the `--rename-short` test (`docs/PLUGINS.md` §6.2), with `long` the name
    /// of a method longer than 64 code units.
    fn short_names(long: &str) -> Vec<(String, String)> {
        let ctor = "\n.method public constructor <init>()V\n    .registers 1\n    \
                    invoke-direct {p0}, Ljava/lang/Object;-><init>()V\n    return-void\n\
                    .end method\n";
        vec![
            (
                "ab.smali".to_owned(),
                format!(
                    ".class public Lp/ab;\n.super Ljava/lang/Object;\n\n.field public f:I\n{ctor}\n\
                     .method public m()V\n    .registers 1\n    return-void\n.end method\n\n\
                     .method public ld()V\n    .registers 2\n    const-string v0, \"ld\"\n    \
                     return-void\n.end method\n\n\
                     .method public {long}()V\n    .registers 1\n    return-void\n.end method\n\n\
                     .method public run()V\n    .registers 2\n    \
                     invoke-virtual {{p0}}, Lp/ab;->m()V\n    \
                     invoke-virtual {{p0}}, Lp/ab;->{long}()V\n    \
                     iget v0, p0, Lp/ab;->f:I\n    return-void\n.end method\n"
                ),
            ),
            (
                "Sub.smali".to_owned(),
                ".class public Lp/Sub;\n.super Lp/ab;\n\n\
                 .method public constructor <init>()V\n    .registers 1\n    \
                 invoke-direct {p0}, Lp/ab;-><init>()V\n    return-void\n.end method\n\n\
                 .method public m()V\n    .registers 1\n    return-void\n.end method\n"
                    .to_owned(),
            ),
            (
                "Ld.smali".to_owned(),
                format!(
                    ".class public Lp/Ld;\n.super Ljava/lang/Object;\n{ctor}\n\
                     .method public static name()Ljava/lang/String;\n    .registers 1\n    \
                     const-string v0, \"p.Ld\"\n    return-object v0\n.end method\n"
                ),
            ),
            (
                "Nv.smali".to_owned(),
                format!(
                    ".class public Lp/Nv;\n.super Ljava/lang/Object;\n{ctor}\n\
                     .method public native x()V\n.end method\n"
                ),
            ),
            (
                "Se.smali".to_owned(),
                format!(
                    ".class public Lp/Se;\n.super Ljava/lang/Object;\n\
                     .implements Ljava/io/Serializable;\n\n.field public g:I\n{ctor}"
                ),
            ),
        ]
    }

    /// `--rename-short` (`docs/PLUGINS.md` §6.2, `docs/DECOMPILE.md` §2) renames classes,
    /// fields and methods shorter than 3 or longer than 64 UTF-16 code units to their
    /// derived names, an override group as one, and leaves alone a name a `const-string`
    /// loads (a member's name, a class's dotted binary name), a native method and its class,
    /// and a field of a serializable class; off, nothing changes. The renamed units compile.
    #[test]
    #[allow(
        clippy::many_single_char_names,
        reason = "symbols, aliases and ids, briefly"
    )]
    fn rename_short_renames_short_and_long_names_but_its_exclusions() {
        let long = "a".repeat(65);
        let classes = short_names(&long);
        let on = DecompileOptions {
            rename_short: true,
            ..DecompileOptions::default()
        };
        with_smali_opts("rename-short", &classes, &on, |program, plan| {
            let s = program.symbols();
            let a = plan.aliases();
            let class = |n: &str| a.class_name(s, s.lookup_type(&format!("L{n};")).unwrap());
            let method = |d: &str| a.method_name(s, s.lookup_method_desc(d).unwrap());
            let ab = common::class_named(program, "p/ab");
            assert_eq!(class("p/ab").simple, format!("C{}", ab.0));
            let se = common::class_named(program, "p/Se");
            assert_eq!(class("p/Se").simple, format!("C{}", se.0));
            assert_eq!(class("p/Sub").simple, "Sub");
            assert_eq!(class("p/Ld").simple, "Ld", "its dotted name is loaded");
            assert_eq!(class("p/Nv").simple, "Nv", "it declares a native method");
            assert_eq!(method("Lp/Nv;->x()V"), "x", "native");
            assert_eq!(method("Lp/ab;->ld()V"), "ld", "loaded");
            assert_eq!(method("Lp/ab;->run()V"), "run");
            let m = s.lookup_method_desc("Lp/ab;->m()V").unwrap();
            let sub = s.lookup_method_desc("Lp/Sub;->m()V").unwrap();
            let group = format!("m{}", m.0.min(sub.0));
            assert_eq!(method("Lp/ab;->m()V"), group);
            assert_eq!(method("Lp/Sub;->m()V"), group, "one override group");
            let l = s.lookup_method_desc(&format!("Lp/ab;->{long}()V")).unwrap();
            assert_eq!(method(&format!("Lp/ab;->{long}()V")), format!("m{}", l.0));
            let field = |d: &str| {
                let (c, n) = d.split_once("->").unwrap();
                let (n, t) = n.split_once(':').unwrap();
                let ty = s.lookup_type(c).unwrap();
                let f = s.lookup_field(ty, n, s.lookup_type(t).unwrap()).unwrap();
                (f, a.field_name(s, f).to_owned())
            };
            let (f, printed) = field("Lp/ab;->f:I");
            assert_eq!(printed, format!("f{}", f.0));
            assert_eq!(field("Lp/Se;->g:I").1, "g", "a serializable class's field");
            // The renamed units compile together.
            let units = decompiled(program, plan, &["p/ab", "p/Sub", "p/Ld", "p/Nv", "p/Se"]);
            let joined: String = units.iter().map(|(_, t)| t.as_str()).collect();
            assert!(joined.contains(&format!("class C{}", ab.0)), "{joined}");
            assert!(joined.contains("/* renamed from: p.ab */"), "{joined}");
            let sources: Vec<(&str, &str)> = units
                .iter()
                .map(|(p, t)| (p.as_str(), t.as_str()))
                .collect();
            if let Some(r) = common::javac("rename-short", &sources) {
                r.unwrap_or_else(|e| panic!("javac rejects:\n{joined}\n{e}"));
            }
        });
        // Off, every name prints as it is.
        with_smali_opts(
            "rename-short-off",
            &classes,
            &DecompileOptions::default(),
            |program, plan| {
                let s = program.symbols();
                let a = plan.aliases();
                for c in ["Lp/ab;", "Lp/Se;"] {
                    assert!(a.class(s.lookup_type(c).unwrap()).is_none(), "{c}");
                }
                assert!(a.methods().next().is_none());
                assert!(a.fields().next().is_none());
            },
        );
    }

    /// The smali of the serializable test: interfaces `q/I1` (extending
    /// `java.io.Serializable`), `q/I2` (extending `I1`), `q/J` (extending
    /// `java.lang.Runnable`), the cycles `q/C1`/`q/C2` (neither reaching
    /// `java.io.Serializable`) and `q/D1`/`q/D2` (`D2` extending it too); and classes with one
    /// short field each, listing those interfaces (`Two` and `Three` both list `J` and `I2`,
    /// in the same order) or extending a class that does or a framework class.
    fn serializable_kinds() -> Vec<(String, String)> {
        let implements = |list: &[&str]| -> String {
            list.iter()
                .map(|e| format!(".implements L{e};\n"))
                .collect::<Vec<_>>()
                .concat()
        };
        let iface = |name: &str, extends: &[&str]| {
            (
                format!("{}.smali", name.replace('/', "_")),
                format!(
                    ".class public abstract interface L{name};\n.super Ljava/lang/Object;\n{}",
                    implements(extends)
                ),
            )
        };
        let class = |name: &str, sup: &str, interfaces: &[&str]| {
            (
                format!("{}.smali", name.replace('/', "_")),
                format!(
                    ".class public L{name};\n.super L{sup};\n{}\n.field public a:I\n",
                    implements(interfaces)
                ),
            )
        };
        vec![
            iface("q/I1", &["java/io/Serializable"]),
            iface("q/I2", &["q/I1"]),
            iface("q/J", &["java/lang/Runnable"]),
            iface("q/C1", &["q/C2"]),
            iface("q/C2", &["q/C1"]),
            iface("q/D1", &["q/D2"]),
            iface("q/D2", &["q/D1", "java/io/Serializable"]),
            class("q/One", "java/lang/Object", &["q/I2"]),
            class("q/OneSub", "q/One", &[]),
            class("q/Two", "java/lang/Object", &["q/J", "q/I2"]),
            class("q/Three", "java/lang/Object", &["q/J", "q/I2"]),
            class("q/Fail", "java/lang/Exception", &[]),
            class("q/Plain", "java/lang/Object", &["q/J"]),
            class("q/PlainSub", "q/Plain", &["q/C1"]),
            class("q/Cyc", "java/lang/Object", &["q/C2"]),
            class("q/Dyc", "java/lang/Object", &["q/D1"]),
            class("q/DycSub", "q/Dyc", &["q/C1"]),
        ]
    }

    /// `--rename-short` keeps the fields of every serializable class (`docs/PLUGINS.md`
    /// §6.2) and renames the others: a class is serializable through an interface extending
    /// `java.io.Serializable` at any depth, through a superclass (of the program or of the
    /// framework), and through a cycle of interfaces one of which extends it; a cycle that
    /// never reaches it leaves the class unserializable.
    #[test]
    fn rename_short_keeps_the_fields_of_serializable_classes_only() {
        let on = DecompileOptions {
            rename_short: true,
            ..DecompileOptions::default()
        };
        with_smali_opts(
            "rename-short-serializable",
            &serializable_kinds(),
            &on,
            |program, plan| {
                let s = program.symbols();
                let int = s.lookup_type("I").unwrap();
                let field = |n: &str| {
                    let ty = s.lookup_type(&format!("L{n};")).unwrap();
                    let f = s.lookup_field(ty, "a", int).unwrap();
                    (f, plan.aliases().field_name(s, f).to_owned())
                };
                for n in [
                    "q/One", "q/OneSub", "q/Two", "q/Three", "q/Fail", "q/Dyc", "q/DycSub",
                ] {
                    assert_eq!(field(n).1, "a", "{n} is serializable");
                }
                for n in ["q/Plain", "q/PlainSub", "q/Cyc"] {
                    let (f, name) = field(n);
                    assert_eq!(name, format!("f{}", f.0), "{n} is not serializable");
                }
            },
        );
    }

    /// A member class `<outer>$<name>` of `outer` (an `InnerClass` and `EnclosingClass`
    /// annotation), public static, with a constructor, the members `body` and, when
    /// `members` is not empty, a `MemberClasses` annotation listing them.
    fn member_class(outer: &str, name: &str, members: &[&str], body: &str) -> (String, String) {
        let full = format!("{outer}${name}");
        let listed = member_classes(members);
        (
            format!("{}.smali", full.replace(['/', '$'], "_")),
            format!(
                ".class public L{full};\n.super Ljava/lang/Object;\n\n\
                 .annotation system Ldalvik/annotation/EnclosingClass;\n    value = L{outer};\n\
                 .end annotation\n\n\
                 .annotation system Ldalvik/annotation/InnerClass;\n    accessFlags = 0x9\n    \
                 name = \"{name}\"\n.end annotation\n{listed}\n\
                 .method public constructor <init>()V\n    .registers 1\n    \
                 invoke-direct {{p0}}, Ljava/lang/Object;-><init>()V\n    return-void\n\
                 .end method\n{body}"
            ),
        )
    }

    /// The `MemberClasses` annotation listing `members` (binary names), empty without any.
    fn member_classes(members: &[&str]) -> String {
        if members.is_empty() {
            return String::new();
        }
        let list: Vec<String> = members.iter().map(|m| format!("        L{m};")).collect();
        let list = list.join(",\n");
        format!(
            "\n.annotation system Ldalvik/annotation/MemberClasses;\n    value = {{\n{list}\n    }}\n\
             .end annotation\n"
        )
    }

    /// A top-level class `name` with a constructor, the members `body` and the member
    /// classes `members`.
    fn top_class(name: &str, members: &[&str], body: &str) -> (String, String) {
        (
            format!("{}.smali", name.replace('/', "_")),
            format!(
                ".class public L{name};\n.super Ljava/lang/Object;\n{}\n\
                 .method public constructor <init>()V\n    .registers 1\n    \
                 invoke-direct {{p0}}, Ljava/lang/Object;-><init>()V\n    return-void\n\
                 .end method\n{body}",
                member_classes(members)
            ),
        )
    }

    /// `--rename-short` keeps the name of every class that encloses a protected class
    /// (`docs/PLUGINS.md` §6.2): a nested class's binary name starts with its enclosing
    /// class's, so renaming `p.Ab` would make `Class.forName("p.Ab$Ld")` fail and the JNI
    /// symbol of `p.Ab$Nat.f` change (`Java_p_Ab_00024Nat_f`). `p.Ab` encloses a class whose
    /// dotted binary name is loaded and a class declaring a native method; `p.Ef` and
    /// `p.Ef$Gh` enclose a native class two levels down. `p.Cd` and `p.Cd$In`, which
    /// enclose nothing protected, are renamed. The export compiles and `Class.forName` finds
    /// the class under the name the program loads.
    #[test]
    fn rename_short_keeps_the_classes_enclosing_a_protected_class() {
        let throws = "    .annotation system Ldalvik/annotation/Throws;\n        value = {\n            \
                      Ljava/lang/Exception;\n        }\n    .end annotation\n";
        let native = "\n.method public static native f()I\n.end method\n";
        let classes = vec![
            top_class(
                "p/Ab",
                &["p/Ab$Ld", "p/Ab$Nat"],
                &format!(
                    "\n.method public static load()Ljava/lang/String;\n    .registers 1\n{throws}    \
                     const-string v0, \"p.Ab$Ld\"\n    \
                     invoke-static {{v0}}, Ljava/lang/Class;->forName(Ljava/lang/String;)Ljava/lang/Class;\n    \
                     move-result-object v0\n    \
                     invoke-virtual {{v0}}, Ljava/lang/Class;->getName()Ljava/lang/String;\n    \
                     move-result-object v0\n    return-object v0\n.end method\n\n\
                     .method public static call()I\n    .registers 1\n    \
                     invoke-static {{}}, Lp/Ab$Nat;->f()I\n    move-result v0\n    return v0\n\
                     .end method\n"
                ),
            ),
            member_class(
                "p/Ab",
                "Ld",
                &[],
                "\n.method public value()I\n    .registers 1\n    const/4 v0, 0x1\n    \
                 return v0\n.end method\n",
            ),
            member_class("p/Ab", "Nat", &[], native),
            top_class("p/Ef", &["p/Ef$Gh"], ""),
            member_class("p/Ef", "Gh", &["p/Ef$Gh$Nn"], ""),
            member_class("p/Ef$Gh", "Nn", &[], native),
            top_class("p/Cd", &["p/Cd$In"], ""),
            member_class("p/Cd", "In", &[], ""),
            top_class(
                "p/Main",
                &[],
                &format!(
                    "\n.method public static main([Ljava/lang/String;)V\n    .registers 3\n{throws}    \
                     sget-object v0, Ljava/lang/System;->out:Ljava/io/PrintStream;\n    \
                     invoke-static {{}}, Lp/Ab;->load()Ljava/lang/String;\n    \
                     move-result-object v1\n    \
                     invoke-virtual {{v0, v1}}, Ljava/io/PrintStream;->println(Ljava/lang/String;)V\n    \
                     return-void\n.end method\n"
                ),
            ),
        ];
        let on = DecompileOptions {
            rename_short: true,
            ..DecompileOptions::default()
        };
        with_smali_opts("rename-short-nested", &classes, &on, |program, plan| {
            let s = program.symbols();
            let a = plan.aliases();
            let class = |n: &str| a.class_name(s, s.lookup_type(&format!("L{n};")).unwrap());
            let binary = |n: &str| {
                // The printed binary name: the enclosing classes' printed names, then its own.
                let mut ty = s.lookup_type(&format!("L{n};")).unwrap();
                let mut parts = Vec::new();
                let mut package = String::new();
                for _ in 0..8 {
                    let c = a.class_name(s, ty);
                    parts.push(c.simple.to_string());
                    package = c.package.to_string();
                    match c.outer {
                        Some(outer) => ty = outer,
                        None => break,
                    }
                }
                parts.reverse();
                format!("{package}.{}", parts.join("$"))
            };
            for n in [
                "p/Ab",
                "p/Ab$Ld",
                "p/Ab$Nat",
                "p/Ef",
                "p/Ef$Gh",
                "p/Ef$Gh$Nn",
            ] {
                assert_eq!(binary(n), n.replace('/', "."), "{n} keeps its binary name");
            }
            let cd = common::class_named(program, "p/Cd");
            assert_eq!(class("p/Cd").simple, format!("C{}", cd.0));
            let cd_in = common::class_named(program, "p/Cd$In");
            assert_eq!(class("p/Cd$In").simple, format!("C{}", cd_in.0));
            let units = decompiled(program, plan, &["p/Ab", "p/Ef", "p/Cd", "p/Main"]);
            let joined: String = units.iter().map(|(_, t)| t.as_str()).collect();
            assert!(joined.contains("class Ab"), "{joined}");
            assert!(joined.contains(&format!("class C{}", cd.0)), "{joined}");
            let sources: Vec<(&str, &str)> = units
                .iter()
                .map(|(p, t)| (p.as_str(), t.as_str()))
                .collect();
            if let Some(r) = common::java_run("rename-short-nested", &sources, "p.Main") {
                let out = r.unwrap_or_else(|e| panic!("{joined}\n{e}"));
                assert_eq!(out.trim(), "p.Ab$Ld", "{joined}");
            }
        });
    }

    /// The interfaces a unit names are known to the printer (`NameEnv::add_interface`,
    /// `docs/DECOMPILE.md` §2, §7): in the unnamed package, where no qualified name reaches
    /// a class, a field `I` obscures the interface `I` whose static method the class calls,
    /// which only the interface's name may qualify (JLS §15.12.3), so the printer writes its
    /// marker instead of a cast javac rejects (`((I) null).m()`), lists the class as
    /// obscured, and `report.json` lists the unit.
    #[test]
    fn an_interface_a_field_obscures_is_reported_as_obscured() {
        let classes = vec![
            (
                "I.smali".to_owned(),
                ".class public interface abstract LI;\n.super Ljava/lang/Object;\n\n\
                 .method public static m()I\n    .registers 1\n    const/4 v0, 0x1\n    \
                 return v0\n.end method\n"
                    .to_owned(),
            ),
            (
                "C.smali".to_owned(),
                ".class public LC;\n.super Ljava/lang/Object;\n\n.field public static I:I\n\n\
                 .method public static use()I\n    .registers 1\n    \
                 invoke-static {}, LI;->m()I\n    move-result v0\n    return v0\n\
                 .end method\n"
                    .to_owned(),
            ),
        ];
        let scratch = dexrs_testkit::ScratchDir::new("dexrs-obscured-interface");
        with_smali_opts(
            "obscured-interface",
            &classes,
            &DecompileOptions::default(),
            |program, plan| {
                let opts = DecompileOptions::default();
                let hooks = dexrs_decompile::Hooks::none();
                let unit = plan.unit_of(common::class_named(program, "C")).unwrap();
                let out =
                    dexrs_decompile::decompile_unit(program, plan, unit, &opts, &hooks).unwrap();
                assert!(out.text.contains("dexrs$obscured"), "{}", out.text);
                assert!(!out.text.contains("((I) null)"), "{}", out.text);
                assert_eq!(out.obscured, ["I"], "{}", out.text);
                let report = dexrs_decompile::export(program, plan, scratch.path(), &opts, &hooks);
                let json = report.to_json(false);
                assert!(json.contains("\"obscured\": ["), "{json}");
                assert!(json.contains("\"file\": \"C.java\""), "{json}");
                // A unit without one lists nothing: the key is absent.
                let other = report.units.iter().find(|u| u.path == "I.java").unwrap();
                assert!(other.obscured.is_empty());
            },
        );
    }

    #[test]
    fn the_plan_reports_its_framework() {
        with_plan_dex(|_, plan| {
            let f = plan.framework().unwrap();
            assert_eq!(f.label.as_deref(), Some("android-37.0/android.jar"));
            assert!(f.classes > 1000);
        });
    }
}
