//! The class-level fallback's member order (`docs/DECOMPILE.md` §11): an enum's constants
//! in ordinal order and a record's components in component order, never the DEX field
//! order (sorted by name). Over `tests/data/classlevel.dex` (assembled from
//! `tests/data/classlevel/*.smali`, the command is in `Ord.smali`) and the enum and record
//! fixtures, whose passes are made to fail by forcing a constructor to the bytecode tier;
//! and the `int` fields of an enum R8 unboxed, which are no constants. A forced `<clinit>`
//! is lifted on demand for the order and the constant bodies. The fallback enum's
//! `<clinit>` keeps its tier in the shapes R8, d8 and kotlinc give it (the array allocated
//! first, the array or the constants' locals read after it is built, constant bodies
//! outside the unit). A record's non-canonical constructor is never taken for the
//! canonical one.

use super::common;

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

    use dexrs_decompile::{DecompileOptions, UnitOutput, decompile_unit};
    use dexrs_model::{FieldId, MethodId, Program};

    use super::common;

    /// Runs `f` on the program of `tests/data/classlevel.dex` with the embedded framework.
    fn with_dex<R>(f: impl FnOnce(&Program<'_>) -> R) -> R {
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/data/classlevel.dex");
        let artifact = common::open(&path);
        let entries = common::entries(&artifact);
        let program = common::program(&entries, Some(common::embedded()));
        f(&program)
    }

    /// The constructors of class `name` (a binary name).
    fn ctors(program: &Program<'_>, name: &str) -> BTreeSet<MethodId> {
        methods_named(program, name, "<init>")
    }

    /// The methods of class `name` called `method`.
    fn methods_named(program: &Program<'_>, name: &str, method: &str) -> BTreeSet<MethodId> {
        let s = program.symbols();
        let c = common::class_named(program, name);
        program
            .get_class_by_id(c)
            .unwrap()
            .methods
            .iter()
            .map(|m| m.id)
            .filter(|&m| {
                s.get_method(m)
                    .and_then(|x| s.get_string(x.name))
                    .is_some_and(|n| n == method)
            })
            .collect()
    }

    /// The unit holding class `name`, decompiled with `forced` at the bytecode tier.
    fn unit(program: &Program<'_>, name: &str, forced: BTreeSet<MethodId>) -> UnitOutput {
        let opts = DecompileOptions {
            force_fallback: forced,
            ..DecompileOptions::default()
        };
        let plan = dexrs_decompile::plan(program, &opts, &dexrs_decompile::Hooks::none());
        let c = common::class_named(program, name);
        decompile_unit(
            program,
            &plan,
            plan.unit_of(c).unwrap(),
            &opts,
            &dexrs_decompile::Hooks::none(),
        )
        .unwrap()
    }

    fn field_name(program: &Program<'_>, f: FieldId) -> String {
        let s = program.symbols();
        s.get_field(f)
            .and_then(|x| s.get_string(x.name))
            .unwrap()
            .to_owned()
    }

    /// The class-level fallback class `name` printed through, with its order source.
    fn fallback(
        program: &Program<'_>,
        out: &UnitOutput,
        name: &str,
    ) -> (Option<&'static str>, Option<&'static str>) {
        let c = common::class_named(program, name);
        let r = out.classes.iter().find(|r| r.class == c).unwrap();
        (r.fallback, r.fallback_order)
    }

    /// The names of enum `name`'s printed constants, in order.
    fn constants(program: &Program<'_>, out: &UnitOutput, name: &str) -> Vec<String> {
        let c = common::class_named(program, name);
        let class = out.ast.classes.iter().find(|k| k.id == c).unwrap();
        class
            .enum_constants
            .iter()
            .map(|k| field_name(program, k.field))
            .collect()
    }

    /// The names of record `name`'s printed components, in order.
    fn components(program: &Program<'_>, out: &UnitOutput, name: &str) -> Vec<String> {
        let c = common::class_named(program, name);
        let class = out.ast.classes.iter().find(|k| k.id == c).unwrap();
        class
            .record_components
            .iter()
            .map(|k| field_name(program, k.field))
            .collect()
    }

    /// Asserts that `names` occur in `text` in this order, each after the previous one.
    fn in_order(text: &str, names: &[&str]) {
        let mut at = 0;
        for n in names {
            let found = text
                .get(at..)
                .and_then(|t| t.find(n))
                .unwrap_or_else(|| panic!("{n} not found after byte {at}:\n{text}"));
            at += found + n.len();
        }
    }

    #[test]
    fn enum_constants_print_in_ordinal_order_through_the_constructor_chain() {
        with_dex(|program| {
            // Unforced (the enums pass rejects a <clinit> building the constants out of
            // ordinal order) and with the constructor forced (its IR is lifted for the
            // trace, not taken from the unit's facts).
            for forced in [BTreeSet::new(), ctors(program, "t/Ord")] {
                let out = unit(program, "t/Ord", forced);
                assert_eq!(
                    fallback(program, &out, "t/Ord"),
                    (Some("enum"), Some("ordinal")),
                    "{}",
                    out.text
                );
                assert_eq!(
                    constants(program, &out, "t/Ord"),
                    ["GAMMA", "ALPHA", "BETA"],
                    "{}",
                    out.text
                );
                in_order(&out.text, &["GAMMA", "ALPHA", "BETA", "\"body\""]);
            }
        });
    }

    #[test]
    fn enum_constants_without_readable_ordinals_follow_the_values_array() {
        with_dex(|program| {
            let out = unit(program, "t/Arr", ctors(program, "t/Arr"));
            assert_eq!(
                fallback(program, &out, "t/Arr"),
                (Some("enum"), Some("array")),
                "{}",
                out.text
            );
            assert_eq!(
                constants(program, &out, "t/Arr"),
                ["ONE", "TWO", "THREE"],
                "{}",
                out.text
            );
            in_order(&out.text, &["ONE", "TWO", "THREE"]);
        });
    }

    #[test]
    fn enum_constants_keep_their_ordinal_order_across_a_removed_constant() {
        with_dex(|program| {
            let out = unit(program, "t/Gap", ctors(program, "t/Gap"));
            assert_eq!(
                fallback(program, &out, "t/Gap"),
                (Some("enum"), Some("ordinal")),
                "{}",
                out.text
            );
            assert_eq!(
                constants(program, &out, "t/Gap"),
                ["c", "b"],
                "{}",
                out.text
            );
            // The same without readable ordinals: the array, skipping the removed one.
            let out = unit(program, "t/GapArr", ctors(program, "t/GapArr"));
            assert_eq!(
                fallback(program, &out, "t/GapArr"),
                (Some("enum"), Some("array")),
                "{}",
                out.text
            );
            assert_eq!(
                constants(program, &out, "t/GapArr"),
                ["c", "b"],
                "{}",
                out.text
            );
        });
    }

    #[test]
    fn a_forced_static_initialiser_is_lifted_for_the_order() {
        with_dex(|program| {
            // <clinit> forced too: the unit's facts hold no IR for it, so it is lifted on
            // demand; the order still comes from its values array.
            let mut forced = ctors(program, "t/Arr");
            forced.extend(methods_named(program, "t/Arr", "<clinit>"));
            let out = unit(program, "t/Arr", forced);
            assert_eq!(
                fallback(program, &out, "t/Arr"),
                (Some("enum"), Some("array")),
                "{}",
                out.text
            );
            assert_eq!(
                constants(program, &out, "t/Arr"),
                ["ONE", "TWO", "THREE"],
                "{}",
                out.text
            );
        });
    }

    #[test]
    fn enum_constants_keep_the_field_order_only_when_the_static_initialiser_does_not_lift() {
        with_dex(|program| {
            // A lift budget of one unit: no method lifts, <clinit> included.
            let mut opts = DecompileOptions::default();
            opts.budgets.lift = 1;
            let plan = dexrs_decompile::plan(program, &opts, &dexrs_decompile::Hooks::none());
            let c = common::class_named(program, "t/Arr");
            let out = decompile_unit(
                program,
                &plan,
                plan.unit_of(c).unwrap(),
                &opts,
                &dexrs_decompile::Hooks::none(),
            )
            .unwrap();
            assert_eq!(
                fallback(program, &out, "t/Arr"),
                (Some("enum"), Some("fields")),
                "{}",
                out.text
            );
            assert_eq!(
                constants(program, &out, "t/Arr"),
                ["ONE", "THREE", "TWO"],
                "{}",
                out.text
            );
        });
    }

    /// The tier and the reasons of method `name` of class `class`.
    fn method_tier(
        program: &Program<'_>,
        out: &UnitOutput,
        class: &str,
        name: &str,
    ) -> (dexrs_ast::Tier, Vec<String>) {
        let m = *methods_named(program, class, name).iter().next().unwrap();
        let r = out.methods.iter().find(|r| r.method == m).unwrap();
        (r.tier, r.reasons.clone())
    }

    /// Asserts that the `<clinit>` of fallback enum `class` printed at tier 1 or 2.
    fn clinit_kept(program: &Program<'_>, out: &UnitOutput, class: &str) {
        let (tier, reasons) = method_tier(program, out, class, "<clinit>");
        assert!(
            tier <= dexrs_ast::Tier::Statement,
            "{class}.<clinit> at {tier:?} ({reasons:?})\n{}",
            out.text
        );
        assert!(!out.text.contains("dex-rs: verify"), "{}", out.text);
    }

    #[test]
    fn a_static_initialiser_storing_each_constant_into_a_preallocated_array_keeps_its_tier() {
        with_dex(|program| {
            // R8 allocates the array first and stores each constant into it right after
            // creating it: the array, its stores and the constants' locals go together.
            // The constructor forced so that the class reaches the fallback whatever the
            // enums pass accepts.
            let out = unit(program, "t/Apa", ctors(program, "t/Apa"));
            assert_eq!(
                fallback(program, &out, "t/Apa"),
                (Some("enum"), Some("ordinal")),
                "{}",
                out.text
            );
            assert_eq!(
                constants(program, &out, "t/Apa"),
                ["c", "d", "e"],
                "{}",
                out.text
            );
            clinit_kept(program, &out, "t/Apa");
            assert!(out.text.contains("g = 42;"), "{}", out.text);
            assert!(!out.text.contains("new Apa"), "{}", out.text);
        });
    }

    #[test]
    fn a_static_initialiser_passing_the_values_array_on_passes_values() {
        with_dex(|program| {
            let out = unit(program, "t/Ent", ctors(program, "t/Ent"));
            assert_eq!(
                fallback(program, &out, "t/Ent"),
                (Some("enum"), Some("ordinal")),
                "{}",
                out.text
            );
            clinit_kept(program, &out, "t/Ent");
            assert!(
                out.text.contains("g = EntHelper.a(values());"),
                "{}",
                out.text
            );
        });
    }

    #[test]
    fn an_enum_with_names_computed_at_run_time_keeps_its_arguments_and_constructor() {
        with_dex(|program| {
            let out = unit(program, "t/Nm", BTreeSet::new());
            let c = common::class_named(program, "t/Nm");
            let r = out.classes.iter().find(|r| r.class == c).unwrap();
            assert_eq!(r.fallback, Some("enum"), "{}", out.text);
            assert_eq!(r.fallback_reason.as_deref(), Some("name is no literal"));
            in_order(
                &out.text,
                &[
                    "name() is computed at run time: t.NmHelper.s(\"f00d\")",
                    "LOW(7),",
                    "s(\"beef\")",
                    "HIGH(9);",
                    "Nm(int ",
                    "this.k = ",
                ],
            );
            for m in ctors(program, "t/Nm") {
                let r = out.methods.iter().find(|r| r.method == m).unwrap();
                assert_eq!(r.tier, dexrs_ast::Tier::Expression, "{r:?}");
            }
        });
    }

    #[test]
    fn a_static_initialiser_reading_the_constants_locals_reads_the_constants() {
        with_dex(|program| {
            let out = unit(program, "t/Put", ctors(program, "t/Put"));
            assert_eq!(
                fallback(program, &out, "t/Put"),
                (Some("enum"), Some("ordinal")),
                "{}",
                out.text
            );
            clinit_kept(program, &out, "t/Put");
            // The constants print under the names <clinit> creates them with (R8 renamed
            // their fields a and b).
            in_order(
                &out.text,
                &["\"spread\", Put.SPREAD)", "\"packed\", Put.PACKED)"],
            );
            assert!(!out.text.contains("new Put"), "{}", out.text);
        });
    }

    #[test]
    fn constant_bodies_r8_moved_out_of_their_enum_join_its_unit_and_print_as_bodies() {
        with_dex(|program| {
            // DetA and DetB lost their annotations: as ACC_ENUM subclasses of Det they are in
            // its unit (DECOMPILE §2, Units). The constructor forced so that the class
            // reaches the fallback whatever the enums pass accepts.
            let det = common::class_named(program, "t/Det");
            let out = unit(program, "t/Det", ctors(program, "t/Det"));
            assert!(
                out.ast
                    .classes
                    .iter()
                    .any(|k| k.id == common::class_named(program, "t/DetA")),
                "DetA joins Det's unit"
            );
            assert_eq!(
                fallback(program, &out, "t/Det"),
                (Some("enum"), Some("ordinal")),
                "{}",
                out.text
            );
            assert_eq!(
                constants(program, &out, "t/Det"),
                ["a", "b"],
                "{}",
                out.text
            );
            // Each constant has its body, so the abstract method stays abstract; the
            // constants print under their creation names.
            let class = out.ast.classes.iter().find(|k| k.id == det).unwrap();
            assert!(
                class.enum_constants.iter().all(|k| k.body.is_some()),
                "{}",
                out.text
            );
            assert!(out.text.contains("abstract int k()"), "{}", out.text);
            in_order(&out.text, &["A {", "return 0;", "B {", "return 1;"]);
            assert!(out.text.contains("renamed from: a"), "{}", out.text);
            clinit_kept(program, &out, "t/Det");
            assert!(!out.text.contains("new DetA"), "{}", out.text);
            assert!(!out.text.contains("new DetB"), "{}", out.text);
            // The bodies' constructors call Det(String, int), whose parameters the fallback
            // removed: hidden with their class's fold, never a tier-4 stub.
            for body in ["t/DetA", "t/DetB"] {
                for m in ctors(program, body) {
                    let r = out.methods.iter().find(|r| r.method == m).unwrap();
                    assert!(r.hidden.is_some(), "{body}: {r:?}\n{}", out.text);
                }
            }
        });
    }

    #[test]
    fn kotlin_enum_entry_classes_print_as_constant_bodies() {
        with_dex(|program| {
            // mobywatel's ct/h0: Ke$a and Ke$b are named member classes without ACC_ENUM.
            // Before, they printed as `static final class a extends Ke` whose constructors
            // fell to tier 4 (they call a Ke constructor whose parameters the fallback
            // removed). The constructors forced so that the class reaches the fallback.
            let ke = common::class_named(program, "t/Ke");
            let out = unit(program, "t/Ke", ctors(program, "t/Ke"));
            assert_eq!(
                fallback(program, &out, "t/Ke"),
                (Some("enum"), Some("ordinal")),
                "{}",
                out.text
            );
            let class = out.ast.classes.iter().find(|k| k.id == ke).unwrap();
            assert!(
                class.enum_constants.iter().all(|k| k.body.is_some()),
                "{}",
                out.text
            );
            in_order(
                &out.text,
                &["PLAIN {", "return 16;", "HTML {", "return 17;"],
            );
            assert!(!out.text.contains("extends Ke"), "{}", out.text);
            assert!(
                !out.text.contains("parameters a pass removed"),
                "{}",
                out.text
            );
            for body in ["t/Ke$a", "t/Ke$b"] {
                for m in ctors(program, body) {
                    let r = out.methods.iter().find(|r| r.method == m).unwrap();
                    assert!(r.hidden.is_some(), "{body}: {r:?}\n{}", out.text);
                }
            }
        });
    }

    #[test]
    fn constant_bodies_outside_the_unit_are_not_created_in_the_static_initialiser() {
        with_dex(|program| {
            // DotA and DotB's EnclosingClass annotations put them in DotHost's unit. The
            // constructor forced so that the class reaches the fallback whatever the enums
            // pass accepts; the bodies' constructors are outside the unit.
            let out = unit(program, "t/Dot", ctors(program, "t/Dot"));
            assert_eq!(
                fallback(program, &out, "t/Dot"),
                (Some("enum"), Some("ordinal")),
                "{}",
                out.text
            );
            assert_eq!(
                constants(program, &out, "t/Dot"),
                ["a", "b"],
                "{}",
                out.text
            );
            clinit_kept(program, &out, "t/Dot");
            assert!(!out.text.contains("new DotA"), "{}", out.text);
            assert!(!out.text.contains("new DotB"), "{}", out.text);
            // The bodies cannot print: the abstract method is a throwing stub, so the
            // body-less constants stay legal.
            assert!(!out.text.contains("abstract int k()"), "{}", out.text);
        });
    }

    #[test]
    fn kotlin_entries_keep_their_static_initialiser() {
        // Planet's <clinit> stores enumEntries(..) of the values array into $ENTRIES: from
        // the $values() result (R8) or from a read of $VALUES (debug).
        for file in ["kotlin-classes.dex", "kotlin-classes.r8.dex"] {
            with_fixture(file, |program| {
                let planet = "fx/kotlin/classes/Planet";
                let out = unit(program, planet, ctors(program, planet));
                assert_eq!(
                    fallback(program, &out, planet).0,
                    Some("enum"),
                    "{file}\n{}",
                    out.text
                );
                clinit_kept(program, &out, planet);
                assert!(
                    out.text.contains("$ENTRIES = EnumEntriesKt.enumEntries("),
                    "{file}\n{}",
                    out.text
                );
                assert!(out.text.contains("values())"), "{file}\n{}", out.text);
                // The arguments printed are defaults, and the output says so.
                assert!(
                    out.text
                        .contains("dex-rs: constructor arguments not recovered"),
                    "{file}\n{}",
                    out.text
                );
            });
        }
    }

    #[test]
    fn kotlin_entries_with_external_stdlib_recover_without_class_fallback() {
        // Planet calls external `kotlin.enums.EnumEntriesKt.enumEntries(Enum[])` (not defined
        // in `kotlin-classes.dex`): without forcing its constructors, the enums pass recovers
        // it directly at Tier 1 with no class-level fallback and no Tier 4 constructors.
        with_fixture("kotlin-classes.dex", |program| {
            let planet = "fx/kotlin/classes/Planet";
            let out = unit(program, planet, BTreeSet::new());
            assert_eq!(
                fallback(program, &out, planet).0,
                None,
                "Planet should recover via enums pass without class-level fallback:\n{}",
                out.text
            );
            assert!(
                !out.text.contains("class-level fallback: enum"),
                "{}",
                out.text
            );
            assert!(
                out.text.contains("$ENTRIES = EnumEntriesKt.enumEntries("),
                "{}",
                out.text
            );
            assert!(out.text.contains("values())"), "{}", out.text);
        });
    }

    #[test]
    fn a_forced_static_initialiser_keeps_the_constant_bodies() {
        // Op's <clinit> and constructors forced: the bodies Op$1..3 still print in their
        // constants, in ordinal order, and `apply` stays abstract.
        for file in ["java-enums.dex", "java-enums.r8.dex"] {
            with_fixture(file, |program| {
                let op = "fx/java/enums/Enums$Op";
                let mut forced = ctors(program, op);
                forced.extend(methods_named(program, op, "<clinit>"));
                let out = unit(program, op, forced);
                assert_eq!(
                    fallback(program, &out, op),
                    (Some("enum"), Some("ordinal")),
                    "{file}\n{}",
                    out.text
                );
                assert_eq!(
                    constants(program, &out, op),
                    ["PLUS", "TIMES", "MINUS"],
                    "{file}\n{}",
                    out.text
                );
                let c = common::class_named(program, op);
                let class = out.ast.classes.iter().find(|k| k.id == c).unwrap();
                assert!(
                    class.enum_constants.iter().all(|k| k.body.is_some()),
                    "{file}\n{}",
                    out.text
                );
                assert!(out.text.contains("abstract"), "{file}\n{}", out.text);
            });
        }
    }

    /// R8's unboxed enum `Box$U` (the shape of hink's `r3.p0$e`, the holder of an ordinal
    /// switch map) keeps the enum flag of its `InnerClass` annotation but extends
    /// `java.lang.Object`: it prints as an ordinary class, without a class-level fallback.
    #[test]
    fn int_fields_of_an_unboxed_enum_are_no_constants() {
        with_dex(|program| {
            let out = unit(program, "t/Box", BTreeSet::new());
            assert_eq!(
                fallback(program, &out, "t/Box$U"),
                (None, None),
                "{}",
                out.text
            );
            assert!(
                out.text.contains("public static final class U {"),
                "{}",
                out.text
            );
            assert!(!out.text.contains("enum"), "{}", out.text);
            assert!(
                constants(program, &out, "t/Box$U").is_empty(),
                "{}",
                out.text
            );
            assert!(out.text.contains("int A = 1;"), "{}", out.text);
            assert!(out.text.contains("int B = 2;"), "{}", out.text);
        });
    }

    #[test]
    fn record_components_follow_the_canonical_constructor_and_types() {
        with_dex(|program| {
            let out = unit(program, "t/Rc", BTreeSet::new());
            assert_eq!(
                fallback(program, &out, "t/Rc"),
                (Some("record"), Some("constructor")),
                "{}",
                out.text
            );
            assert_eq!(
                components(program, &out, "t/Rc"),
                ["b", "a"],
                "{}",
                out.text
            );
            assert!(
                out.text.contains("record Rc(int b, String a)"),
                "{}",
                out.text
            );
        });
    }

    #[test]
    fn record_components_follow_the_names_to_string_passes() {
        with_dex(|program| {
            let out = unit(program, "t/Rn", BTreeSet::new());
            assert_eq!(
                fallback(program, &out, "t/Rn"),
                (Some("record"), Some("toString")),
                "{}",
                out.text
            );
            assert_eq!(
                components(program, &out, "t/Rn"),
                ["y", "x"],
                "{}",
                out.text
            );
            assert!(
                out.text.contains("record Rn(String y, String x)"),
                "{}",
                out.text
            );
        });
    }

    #[test]
    fn a_non_canonical_record_constructor_is_never_the_canonical_one() {
        with_dex(|program| {
            // Rx(int, String) { this(s, i); } sorts before the canonical Rx(String, int).
            let rx = "t/Rx";
            for forced in [BTreeSet::new(), ctors(program, rx)] {
                let out = unit(program, rx, forced);
                assert_eq!(
                    fallback(program, &out, rx),
                    (Some("record"), Some("constructor")),
                    "{}",
                    out.text
                );
                assert_eq!(components(program, &out, rx), ["s", "i"], "{}", out.text);
                assert!(
                    out.text.contains("record Rx(String s, int i)"),
                    "{}",
                    out.text
                );
            }
            // The non-canonical constructor forced: its stub calls the canonical one.
            let s = program.symbols();
            let non_canonical: BTreeSet<MethodId> = ctors(program, rx)
                .into_iter()
                .filter(|&m| {
                    s.get_method(m)
                        .and_then(|x| s.get_proto(x.proto))
                        .is_some_and(|p| s.type_desc(p.params[0]) == "I")
                })
                .collect();
            let out = unit(program, rx, non_canonical);
            assert!(out.text.contains("this((String) null, 0);"), "{}", out.text);
        });
    }

    /// Runs `f` on the program and plan-free decompilation of fixture `name`.
    fn with_fixture<R>(name: &str, f: impl FnOnce(&Program<'_>) -> R) -> Option<R> {
        let path = dexrs_testkit::fixtures_dir().join(name);
        if !path.is_file() {
            println!("{name}: skipped, no fixture");
            return None;
        }
        let artifact = common::open(&path);
        let entries = common::entries(&artifact);
        let program = common::program(&entries, Some(common::embedded()));
        Some(f(&program))
    }

    #[test]
    fn fixture_enums_print_their_constants_in_ordinal_order() {
        for file in [
            "java-enums.dex",
            "java-enums.release.dex",
            "java-enums.r8.dex",
        ] {
            with_fixture(file, |program| {
                // Planet: MERCURY, VENUS, EARTH (DEX order EARTH, MERCURY, VENUS).
                let planet = "fx/java/enums/Enums$Planet";
                let out = unit(program, planet, ctors(program, planet));
                assert_eq!(
                    fallback(program, &out, planet),
                    (Some("enum"), Some("ordinal")),
                    "{file}\n{}",
                    out.text
                );
                assert_eq!(
                    constants(program, &out, planet),
                    ["MERCURY", "VENUS", "EARTH"],
                    "{file}\n{}",
                    out.text
                );
                // Op: PLUS, TIMES, MINUS with constant bodies, built through the bodies'
                // constructors (DEX order MINUS, PLUS, TIMES).
                let op = "fx/java/enums/Enums$Op";
                let out = unit(program, op, ctors(program, op));
                assert_eq!(
                    fallback(program, &out, op),
                    (Some("enum"), Some("ordinal")),
                    "{file}\n{}",
                    out.text
                );
                assert_eq!(
                    constants(program, &out, op),
                    ["PLUS", "TIMES", "MINUS"],
                    "{file}\n{}",
                    out.text
                );
                in_order(&out.text, &["PLUS(", "TIMES(", "MINUS("]);
            });
        }
    }

    #[test]
    fn fixture_records_print_their_components_in_component_order() {
        // Records35.Tagged(String tag, long stamp): DEX order stamp, tag; no annotation.
        for file in [
            "java-records35.dex",
            "java-records35.release.dex",
            "java-records35.r8.dex",
        ] {
            with_fixture(file, |program| {
                let tagged = "fx/java/records35/Records35$Tagged";
                let out = unit(program, tagged, ctors(program, tagged));
                let (kind, order) = fallback(program, &out, tagged);
                assert_eq!(kind, Some("record"), "{file}\n{}", out.text);
                assert_ne!(order, Some("fields"), "{file}\n{}", out.text);
                assert_eq!(
                    components(program, &out, tagged),
                    ["tag", "stamp"],
                    "{file}\n{}",
                    out.text
                );
                assert!(
                    out.text.contains("record Tagged(String tag, long stamp)"),
                    "{file}\n{}",
                    out.text
                );
            });
        }
        // Records34.Interval(int start, int end): DEX order end, start; the annotation.
        with_fixture("java-records34.dex", |program| {
            let interval = "fx/java/records34/Records34$Interval";
            let out = unit(program, interval, ctors(program, interval));
            assert_eq!(
                fallback(program, &out, interval),
                (Some("record"), Some("annotation")),
                "{}",
                out.text
            );
            assert_eq!(
                components(program, &out, interval),
                ["start", "end"],
                "{}",
                out.text
            );
        });
    }
}
