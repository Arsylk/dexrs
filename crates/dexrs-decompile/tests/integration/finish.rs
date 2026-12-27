//! Class assembly and finish over `tests/data/finish.dex` (assembled from
//! `tests/data/finish/*.smali`, the command is in `Cst.smali`): static finals of a fallback
//! `<clinit>`, bridges that need the generic header, an erased annotation type, an enum
//! without constants, a static initialiser raising a checked exception, ignored signatures,
//! a field obscuring a class inherited from an interface, the per-method time, tiny
//! budgets, an anonymous class another unit names, which prints as a member class, and the
//! incremental rebuild of a method that drops a tier, a reason reported in two rounds listed
//! once, a compact constructor that keeps its form through a forced rebuild, the erased
//! forms R8 left of methods a generic supertype requires, and the stubbed constructor of a
//! class the inner table holds (with `tests/data/plan.dex` for one only its unit creates).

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
    use std::time::Duration;

    use dexrs_ast::Tier;
    use dexrs_decompile::{Budgets, DecompileOptions, UnitOutput, decompile_unit};
    use dexrs_idioms::Plan;
    use dexrs_model::{MethodId, Program};

    use super::common;

    fn finish_dex() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/data/finish.dex")
    }

    /// Runs `f` on the program of `tests/data/finish.dex` with the embedded framework.
    fn with_finish_dex<R>(f: impl FnOnce(&Program<'_>) -> R) -> R {
        let artifact = common::open(&finish_dex());
        let entries = common::entries(&artifact);
        let program = common::program(&entries, Some(common::embedded()));
        f(&program)
    }

    fn method(program: &Program<'_>, desc: &str) -> MethodId {
        program
            .symbols()
            .lookup_method_desc(desc)
            .unwrap_or_else(|| panic!("no method {desc}"))
    }

    /// The unit holding class `name` (a binary name), decompiled with `opts`.
    fn unit_of(
        program: &Program<'_>,
        plan: &Plan,
        name: &str,
        opts: &DecompileOptions,
    ) -> UnitOutput {
        let c = common::class_named(program, name);
        decompile_unit(
            program,
            plan,
            plan.unit_of(c).unwrap(),
            opts,
            &dexrs_decompile::Hooks::none(),
        )
        .unwrap()
    }

    /// The Java of every unit of `tests/data/names.dex`, by path.
    fn names() -> std::collections::BTreeMap<String, String> {
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/data/names.dex");
        let artifact = common::open(&path);
        let entries = common::entries(&artifact);
        let program = common::program(&entries, Some(common::embedded()));
        let opts = DecompileOptions::default();
        let hooks = dexrs_decompile::Hooks::none();
        let plan = dexrs_decompile::plan(&program, &opts, &hooks);
        plan.unit_ids()
            .map(|u| decompile_unit(&program, &plan, u, &opts, &hooks).unwrap())
            .map(|o| (o.path, o.text))
            .collect()
    }

    #[test]
    fn a_class_prints_where_its_names_and_captures_are_in_scope() {
        let out = names();
        // A lambda class calls a static method of `Cap$1`, so it is a member class, which
        // keeps the variable it captured as a constructor parameter.
        let cap = &out["n/Cap.java"];
        assert!(cap.contains("return new C1(str);"), "{cap}");
        assert!(cap.contains("C1(String str) {"), "{cap}");
        // A lambda class that creates its own instance in a static field is a member class.
        let one = &out["n/One.java"];
        assert!(one.contains("\n    static final class C"), "{one}");
        assert!(one.contains(".INSTANCE;"), "{one}");
        // One created in the arguments of `super(..)`, before any declaration of the body.
        let sup = &out["n/Sup.java"];
        assert!(sup.contains("\n    static class C"), "{sup}");
    }

    #[test]
    fn names_other_units_use_are_accessible_and_legal() {
        let out = names();
        let hid = &out["n/Hid.java"];
        assert!(hid.contains("\n    static class P {"), "{hid}");
        assert!(hid.contains("public static class F {"), "{hid}");
        // A class and methods outside the program keep what Java can write of their names;
        // an override takes the name its superclass's references have.
        let ext = &out["n/Ext.java"];
        for part in [
            "import x.a_b._Base; /* renamed from: x.a-b.-Base */",
            "public class Ext extends _Base {",
            "public int size_impl(int i) {",
            "_Base./* renamed from: unbox-impl */ unbox_impl(i)",
        ] {
            assert!(ext.contains(part), "{part}: {ext}");
        }
        // The field `a` of `Fd` would hide the class `Fd.a` in the method reference.
        assert!(
            out["n/FdUse.java"].contains("return Fd.a::check;"),
            "{out:?}"
        );
        assert!(
            out["n/Fd.java"].contains("/* renamed from: a */"),
            "{out:?}"
        );
        // An enum constant's body class has no name; `$VALUES` prints for its reader.
        let col = &out["n/ColUse.java"];
        assert!(col.contains("public static Col last;"), "{col}");
        assert!(col.contains("return Col.V[0];"), "{col}");
        assert!(
            out["n/Col.java"].contains("public static final Col[] V = values();"),
            "{}",
            out["n/Col.java"]
        );
        // A protected field of another package behind a field of the same name.
        assert!(out["q/Low.java"].contains("return super.f;"), "{out:?}");
        assert!(out["n/St.java"].contains("return St0.g;"), "{out:?}");
        // Synthetic constructors print, so they take part in overload resolution.
        assert!(
            out["n/Amb.java"].contains("new Amb((String) null, 7, (Void) null)"),
            "{}",
            out["n/Amb.java"]
        );
    }

    #[test]
    fn a_fallback_static_initialiser_leaves_its_finals_blank() {
        with_finish_dex(|program| {
            // Forced, <clinit> has no IR: X is blank (the stub keeps it definitely
            // assigned), never `= 0`, which javac would inline into every reader.
            let clinit = method(program, "Lt/Cst;-><clinit>()V");
            let opts = DecompileOptions {
                force_fallback: BTreeSet::from([clinit]),
                ..DecompileOptions::default()
            };
            let plan = dexrs_decompile::plan(program, &opts, &dexrs_decompile::Hooks::none());
            let out = unit_of(program, &plan, "t/Cst", &opts);
            assert!(out.text.contains("static final int X;"), "{}", out.text);
            assert!(!out.text.contains("X = 0"), "{}", out.text);
            // An interface whose <clinit> runs statements besides its store (its nested class
            // fails a check, so there is a second round): X is still initialised by a helper
            // in every round, never left blank. The field-initialisers pass prints the
            // statements in `dexrs$clinit()` (`docs/DECOMPILE.md` §8, field initialisers row);
            // where it cannot, the class-level fallback's throwing `dexrs$clinitFailed()`.
            let opts = DecompileOptions::default();
            let plan = dexrs_decompile::plan(program, &opts, &dexrs_decompile::Hooks::none());
            let out = unit_of(program, &plan, "t/Ifc", &opts);
            assert!(
                out.methods
                    .iter()
                    .any(|m| m.tier > Tier::Expression && !m.reasons.is_empty()),
                "the unit takes more than one round"
            );
            assert!(
                out.text.contains("X = dexrs$clinit();")
                    || out.text.contains("X = dexrs$clinitFailed();"),
                "{}",
                out.text
            );
            assert!(!out.text.contains("X = 0"), "{}", out.text);
        });
    }

    #[test]
    fn a_bridge_prints_when_the_generic_header_does_not() {
        with_finish_dex(|program| {
            let hidden = |out: &UnitOutput, desc: &str| {
                let m = method(program, desc);
                out.methods
                    .iter()
                    .find(|r| r.method == m)
                    .unwrap()
                    .hidden
                    .is_some()
            };
            let bridge = "Lt/GenSub;->put(Ljava/lang/Object;)Ljava/lang/String;";
            // GenSub extends Gen<String>: javac regenerates the bridge.
            let opts = DecompileOptions::default();
            let plan = dexrs_decompile::plan(program, &opts, &dexrs_decompile::Hooks::none());
            let out = unit_of(program, &plan, "t/GenSub", &opts);
            assert!(hidden(&out, bridge), "{}", out.text);
            // Erased, GenSub extends raw Gen: put(String) overrides nothing, so the bridge
            // prints and keeps the dispatch.
            let erased = DecompileOptions {
                erase_class: BTreeSet::from([common::class_named(program, "t/GenSub")]),
                ..DecompileOptions::default()
            };
            let plan = dexrs_decompile::plan(program, &erased, &dexrs_decompile::Hooks::none());
            let out = unit_of(program, &plan, "t/GenSub", &erased);
            assert!(!hidden(&out, bridge), "{}", out.text);
            assert!(out.text.contains("extends Gen {"), "{}", out.text);
            // Without a Signature (R8 stripped it) the same.
            let out = unit_of(program, &plan, "t/RawSub", &erased);
            assert!(
                !hidden(
                    &out,
                    "Lt/RawSub;->put(Ljava/lang/Object;)Ljava/lang/String;"
                ),
                "{}",
                out.text
            );
        });
    }

    #[test]
    fn an_erased_annotation_type_keeps_its_defaults_and_retention() {
        with_finish_dex(|program| {
            let opts = DecompileOptions {
                erase_class: BTreeSet::from([common::class_named(program, "t/Ann")]),
                ..DecompileOptions::default()
            };
            let plan = dexrs_decompile::plan(program, &opts, &dexrs_decompile::Hooks::none());
            let out = unit_of(program, &plan, "t/Ann", &opts);
            assert!(out.text.contains("int level() default 3;"), "{}", out.text);
            assert!(out.text.contains("@Retention("), "{}", out.text);
        });
    }

    #[test]
    fn an_enum_without_constants_needs_no_class_level_fallback() {
        with_finish_dex(|program| {
            let opts = DecompileOptions::default();
            let plan = dexrs_decompile::plan(program, &opts, &dexrs_decompile::Hooks::none());
            let out = unit_of(program, &plan, "t/Util", &opts);
            assert!(
                out.classes.iter().all(|c| c.fallback.is_none()),
                "{:?}\n{}",
                out.classes,
                out.text
            );
            for m in &out.methods {
                assert!(
                    !m.reasons.iter().any(|r| r.contains("class-level fallback")),
                    "{}: {:?}",
                    m.name,
                    m.reasons
                );
            }
            assert!(out.text.contains("enum Util"), "{}", out.text);
        });
    }

    #[test]
    fn a_static_initialiser_raising_a_checked_exception_does_not_print_raw() {
        with_finish_dex(|program| {
            let opts = DecompileOptions::default();
            let plan = dexrs_decompile::plan(program, &opts, &dexrs_decompile::Hooks::none());
            let clinit = method(program, "Lt/Kc;-><clinit>()V");
            let t = plan.throws(clinit).unwrap();
            assert!(t.printed.is_empty() && !t.undeclarable.is_empty(), "{t:?}");
            let out = unit_of(program, &plan, "t/Kc", &opts);
            let r = out.methods.iter().find(|m| m.method == clinit).unwrap();
            // Either legalise rethrew the exception through dexrs$sneaky, or the static
            // initialiser fell back to a stub that raises nothing checked; a field
            // initialiser never calls load() unwrapped.
            let wrapped = out.text.contains("dexrs$sneaky");
            assert!(wrapped || r.tier > Tier::Statement, "{:?}\n{}", r, out.text);
            // The store may stay in the wrapped static block, never in the field's
            // initialiser.
            assert!(!out.text.contains("String S = load()"), "{}", out.text);
        });
    }

    #[test]
    fn an_ignored_signature_is_reported() {
        with_finish_dex(|program| {
            let opts = DecompileOptions::default();
            let plan = dexrs_decompile::plan(program, &opts, &dexrs_decompile::Hooks::none());
            let out = unit_of(program, &plan, "t/Sig", &opts);
            let f = method(program, "Lt/Sig;->f(I)V");
            let r = out.methods.iter().find(|m| m.method == f).unwrap();
            assert!(!r.ignored_signatures.is_empty(), "{r:?}");
            assert!(out.text.contains("f(int"), "{}", out.text);
        });
    }

    #[test]
    fn an_inherited_field_obscures_a_class_name() {
        with_finish_dex(|program| {
            // ObImpl inherits Ob.Cst: `Cst.compute()` would read the field, so the call
            // names the class fully qualified. The plan's environment holds no inherited
            // names; the unit's own completes it.
            let opts = DecompileOptions::default();
            let plan = dexrs_decompile::plan(program, &opts, &dexrs_decompile::Hooks::none());
            let ob_impl = program.symbols().lookup_type("Lt/ObImpl;").unwrap();
            assert!(!plan.env().has_field(ob_impl, "Cst"));
            let out = unit_of(program, &plan, "t/ObImpl", &opts);
            assert!(out.text.contains("t.Cst.compute()"), "{}", out.text);
        });
    }

    #[test]
    fn an_anonymous_class_another_unit_names_prints_as_a_member_class() {
        with_finish_dex(|program| {
            let opts = DecompileOptions::default();
            let plan = dexrs_decompile::plan(program, &opts, &dexrs_decompile::Hooks::none());
            let s = program.symbols();
            let ao = s.lookup_type("Lt/Ao;").unwrap();
            // The alias makes Ao$1 a member of Ao, so that AoUse names it `Ao.C<n>`.
            let alias = plan
                .aliases()
                .class_name(s, s.lookup_type("Lt/Ao$1;").unwrap());
            assert_eq!(alias.nesting, dexrs_ast::ClassNesting::Member);
            assert_eq!(alias.outer, Some(ao));
            let simple = alias.simple.into_owned();
            let out = unit_of(program, &plan, "t/Ao", &opts);
            assert!(
                out.text
                    .contains("anonymous class placed as a member by dex-rs"),
                "{}",
                out.text
            );
            assert!(
                out.text
                    .contains(&format!("public static class {simple} implements Runnable")),
                "{}",
                out.text
            );
            assert!(
                !out.text.contains("placed as a local class"),
                "{}",
                out.text
            );
            let user = unit_of(program, &plan, "t/AoUse", &opts);
            assert!(
                user.text.contains(&format!("public Ao.{simple} r")),
                "{}",
                user.text
            );
            assert!(
                user.text.contains(&format!("(Ao.{simple}) Ao.m()")),
                "{}",
                user.text
            );
            // Aq$1's type reaches AqUse through a field Aq declares: the local AqUse declares
            // names it.
            let alias = plan
                .aliases()
                .class_name(s, s.lookup_type("Lt/Aq$1;").unwrap());
            assert_eq!(alias.nesting, dexrs_ast::ClassNesting::Member);
            let simple = alias.simple.into_owned();
            let user = unit_of(program, &plan, "t/AqUse", &opts);
            assert!(
                user.text.contains(&format!("Aq.{simple} ")),
                "{}",
                user.text
            );
            // Ap$1, named only where it is created, stays an anonymous class of its method.
            let alias = plan
                .aliases()
                .class_name(s, s.lookup_type("Lt/Ap$1;").unwrap());
            assert_eq!(alias.nesting, dexrs_ast::ClassNesting::Anonymous);
            let out = unit_of(program, &plan, "t/Ap", &opts);
            assert!(
                !out.text.contains("placed as a member by dex-rs"),
                "{}",
                out.text
            );
        });
    }

    #[test]
    fn a_method_that_drops_is_rebuilt_alone() {
        // t/Dup's constructor fails `verify` at the expression and the statement tier (no
        // class pass changed it): the first round runs the idioms over the whole unit; the
        // second does too, since the constructor dropped to the statement tier for a missing
        // constructor call, which only the constructor-prologue row, a class pass, can give
        // it; the third rebuilds only the constructor, a stub at the listing tier. (Until
        // the types unit's array-operand repair, d8-release Types.casts showed this with
        // `types`.)
        with_finish_dex(|program| {
            let opts = DecompileOptions::default();
            let plan = dexrs_decompile::plan(program, &opts, &dexrs_decompile::Hooks::none());
            let out = unit_of(program, &plan, "t/Dup", &opts);
            let ctor = method(program, "Lt/Dup;-><init>(I)V");
            let r = out.methods.iter().find(|r| r.method == ctor).unwrap();
            assert_eq!(r.tier, Tier::Listing, "{r:?}");
            assert_eq!(
                (out.rounds.whole, out.rounds.incremental),
                (2, 1),
                "{:?}",
                out.rounds
            );
            // The other bodies keep what the whole round's passes made of them.
            assert!(out.text.contains("return \"n=\" + i;"), "{}", out.text);
            let structured = out
                .methods
                .iter()
                .filter(|r| r.method != ctor && r.has_code)
                .all(|r| r.tier <= Tier::Statement);
            assert!(structured, "{:?}", out.methods);
        });
    }

    #[test]
    fn every_method_reports_its_own_time_and_its_share() {
        with_finish_dex(|program| {
            let opts = DecompileOptions::default();
            let plan = dexrs_decompile::plan(program, &opts, &dexrs_decompile::Hooks::none());
            let out = unit_of(program, &plan, "t/Cst", &opts);
            let with_code: Vec<_> = out.methods.iter().filter(|m| m.has_code).collect();
            assert!(!with_code.is_empty());
            let shared: Duration = with_code.iter().map(|m| m.shared).sum();
            assert!(shared > Duration::ZERO, "the unit's own work is shared out");
            for m in with_code {
                assert_eq!(m.total_time(), m.time + m.shared);
            }
        });
    }

    /// The java17 `Records$Range` compact constructor, forced to the bytecode tier: its stub
    /// only throws, which a compact constructor may do, so it keeps the compact form (the
    /// DEX `MethodParameters` mark both parameters `MANDATED`, as javac does for a compact
    /// constructor only) and the recompiled constructor keeps them `MANDATED`.
    #[test]
    fn a_compact_constructor_keeps_its_flag_through_a_forced_rebuild() {
        let Some(set) = common::class_set() else {
            return;
        };
        common::with_fixture(
            "java-java17.dex",
            Some(set),
            &DecompileOptions::default(),
            |program, plan| {
                let ctor = method(program, "Lfx/java/java17/Records$Range;-><init>(II)V");
                let opts = DecompileOptions {
                    force_fallback: BTreeSet::from([ctor]),
                    ..DecompileOptions::default()
                };
                let out = unit_of(program, plan, "fx/java/java17/Records", &opts);
                let m = out
                    .ast
                    .classes
                    .iter()
                    .flat_map(dexrs_ast::ClassAst::methods)
                    .find(|m| m.id == ctor)
                    .unwrap();
                assert_eq!(m.tier, Tier::Bytecode);
                assert!(m.compact, "{}", out.text);
                assert!(out.text.contains("public Range {"), "{}", out.text);
                let r = out.methods.iter().find(|r| r.method == ctor).unwrap();
                assert_eq!(r.reasons, ["forced"]);
            },
        );
    }

    /// `t/Dup`'s constructor fails `verify` in the first round (a store before `super()` no
    /// pass can move), is rebuilt at the statement tier and fails it again: it drops two
    /// tiers for one reason, which its report lists once, with the first failure's detail.
    #[test]
    fn a_reason_is_listed_once_however_many_rounds_report_it() {
        with_finish_dex(|program| {
            let opts = DecompileOptions::default();
            let plan = dexrs_decompile::plan(program, &opts, &dexrs_decompile::Hooks::none());
            let out = unit_of(program, &plan, "t/Dup", &opts);
            let ctor = method(program, "Lt/Dup;-><init>(I)V");
            let r = out.methods.iter().find(|m| m.method == ctor).unwrap();
            assert!(r.tier >= Tier::Listing, "{r:?}");
            assert_eq!(r.reasons, ["verify"], "{r:?}");
            assert_eq!(r.details.len(), 1, "{r:?}");
            assert!(
                out.rounds.whole + out.rounds.incremental > 1,
                "{:?}",
                out.rounds
            );
        });
    }

    /// R8 merged a bridge into its target and kept the erased form (`docs/DECOMPILE.md` §9):
    /// `t/Rb implements Comparator<Rv>` declares only `compare(Object, Object)`, which prints
    /// as `compare(Rv, Rv)` so that javac regenerates the bridge (the leading casts are
    /// no-ops), `t/RbIt implements Iterator<String>` prints `String next()`, and
    /// `t/RbGet implements Supplier<String>` prints `String get()` casting the `Object` field
    /// it returns. `t/RbBoth` keeps javac's pair: its bridge is hidden and its target prints
    /// as declared.
    #[test]
    fn the_erased_form_r8_left_prints_with_the_supertype_s_types() {
        with_finish_dex(|program| {
            let opts = DecompileOptions::default();
            let plan = dexrs_decompile::plan(program, &opts, &dexrs_decompile::Hooks::none());
            let out = unit_of(program, &plan, "t/Rb", &opts);
            assert!(
                out.text.contains("public final int compare(Rv "),
                "{}",
                out.text
            );
            assert!(!out.text.contains("compare(Object"), "{}", out.text);
            let m = method(
                program,
                "Lt/Rb;->compare(Ljava/lang/Object;Ljava/lang/Object;)I",
            );
            let r = out.methods.iter().find(|r| r.method == m).unwrap();
            assert!(r.tier <= Tier::Statement, "{r:?}");
            let out = unit_of(program, &plan, "t/RbIt", &opts);
            assert!(
                out.text.contains("public final String next()"),
                "{}",
                out.text
            );
            // A narrowed return casts what the erased form returned.
            let out = unit_of(program, &plan, "t/RbGet", &opts);
            assert!(
                out.text.contains("public final String get()")
                    && out.text.contains("return (String) this.v;"),
                "{}",
                out.text
            );
            let m = method(program, "Lt/RbGet;->get()Ljava/lang/Object;");
            let r = out.methods.iter().find(|r| r.method == m).unwrap();
            assert!(r.tier <= Tier::Statement, "{r:?}");
            let out = unit_of(program, &plan, "t/RbBoth", &opts);
            assert!(
                out.text.contains("public final int compare(Rv "),
                "{}",
                out.text
            );
            assert!(!out.text.contains("compare(Object"), "{}", out.text);
        });
    }

    /// Compiles the units `units` (and the extra sources `extra`) together with javac,
    /// failing with their text when it rejects them.
    fn compiles(name: &str, units: &[&UnitOutput]) {
        let sources: Vec<(&str, &str)> = units
            .iter()
            .map(|u| (u.path.as_str(), u.text.as_str()))
            .collect();
        if let Some(r) = common::javac(name, &sources) {
            let all: Vec<&str> = units.iter().map(|u| u.text.as_str()).collect();
            r.unwrap_or_else(|e| panic!("javac rejects:\n{}\n{e}", all.join("\n")));
        }
    }

    /// kotlinc's bridge to an inherited implementation (`docs/DECOMPILE.md` §9): `t/Zc`
    /// extends the open `t/Zb` and implements `Comparator<String>`, its bridge
    /// `compare(Object, Object)` calling the `compare(String, String)` that `Zb` declares
    /// through `invoke-virtual` on itself. javac regenerates the bridge, so it is hidden and
    /// `Zc` declares no `compare`: narrowed, it would override `Zb`'s and call itself.
    /// `t/Zf` bridges to the final method of `t/Ze` the same way. Recompiled, the comparators
    /// give what the originals give (no `StackOverflowError`). `t/Zd`'s method is the same
    /// forwarder without the bridge flag: it keeps its erased form rather than recursing.
    #[test]
    fn a_bridge_to_an_inherited_method_is_hidden_and_never_calls_itself() {
        with_finish_dex(|program| {
            let opts = DecompileOptions::default();
            let plan = dexrs_decompile::plan(program, &opts, &dexrs_decompile::Hooks::none());
            let hidden = |out: &UnitOutput, desc: &str| {
                let m = method(program, desc);
                out.methods
                    .iter()
                    .find(|r| r.method == m)
                    .unwrap()
                    .hidden
                    .is_some()
            };
            let zb = unit_of(program, &plan, "t/Zb", &opts);
            let zc = unit_of(program, &plan, "t/Zc", &opts);
            assert!(
                hidden(
                    &zc,
                    "Lt/Zc;->compare(Ljava/lang/Object;Ljava/lang/Object;)I"
                ),
                "{}",
                zc.text
            );
            assert!(!zc.text.contains("compare("), "{}", zc.text);
            assert!(
                zc.text.contains("extends Zb implements Comparator<String>"),
                "{}",
                zc.text
            );
            let ze = unit_of(program, &plan, "t/Ze", &opts);
            let zf = unit_of(program, &plan, "t/Zf", &opts);
            assert!(
                hidden(
                    &zf,
                    "Lt/Zf;->compare(Ljava/lang/Object;Ljava/lang/Object;)I"
                ),
                "{}",
                zf.text
            );
            let zd = unit_of(program, &plan, "t/Zd", &opts);
            assert!(zd.text.contains("compare(Object "), "{}", zd.text);
            assert!(!zd.text.contains("compare(String "), "{}", zd.text);
            let main = "package m;\nimport java.util.Comparator;\npublic class Main {\n    \
                        public static void main(String[] a) {\n        \
                        Comparator<String> c = new t.Zc();\n        \
                        Comparator<String> f = new t.Zf();\n        \
                        System.out.print(c.compare(\"aaa\", \"b\") + \",\" + f.compare(\"aaa\", \"b\"));\n    \
                        }\n}\n";
            let sources = [
                (zb.path.as_str(), zb.text.as_str()),
                (zc.path.as_str(), zc.text.as_str()),
                (ze.path.as_str(), ze.text.as_str()),
                (zf.path.as_str(), zf.text.as_str()),
                ("m/Main.java", main),
            ];
            if let Some(r) = common::java_run("inherited-bridge", &sources, "m.Main") {
                let out = r.unwrap_or_else(|e| {
                    panic!("{}\n{}\n{}\n{}\n{e}", zb.text, zc.text, ze.text, zf.text)
                });
                assert_eq!(out, "2,-2");
            }
        });
    }

    /// `t/Rm<K extends Comparable<K>, V> extends AbstractMap<K, V>` declares only the erased
    /// `Object put(Object, Object)` R8 left: its parameters narrow to `(K, V)`, and its
    /// return type prints as `V` (`docs/DECOMPILE.md` §9), since `Object put(K, V)` would
    /// have the signature of `Map`'s `V put(K, V)` with a return type javac rejects. The
    /// returned `Object` takes the unchecked cast to `V`, and the class compiles.
    #[test]
    fn a_narrowed_method_returns_the_type_variable_the_supertype_declares() {
        with_finish_dex(|program| {
            let opts = DecompileOptions::default();
            let plan = dexrs_decompile::plan(program, &opts, &dexrs_decompile::Hooks::none());
            let out = unit_of(program, &plan, "t/Rm", &opts);
            assert!(out.text.contains("public final V put(K "), "{}", out.text);
            assert!(out.text.contains("return (V) "), "{}", out.text);
            let m = method(
                program,
                "Lt/Rm;->put(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;",
            );
            let r = out.methods.iter().find(|r| r.method == m).unwrap();
            assert!(r.tier <= Tier::Statement, "{r:?}");
            compiles("narrowed-return", &[&out]);
        });
    }

    /// `t/Pb$1` is an anonymous class that another unit names (`t/PbUse`), which finish
    /// places as a member of `t/Pb`; the local class `L` (`t/Pb$1$1`) that its `run()`
    /// declares, capturing a local, is placed in that method by the inner-classes pass
    /// before `Pb$1` moves, while the top-level class does not reach it yet. It is declared
    /// once, and both units compile.
    #[test]
    fn a_class_placed_inside_a_class_finish_moves_is_declared_once() {
        with_finish_dex(|program| {
            let opts = DecompileOptions::default();
            let plan = dexrs_decompile::plan(program, &opts, &dexrs_decompile::Hooks::none());
            let s = program.symbols();
            let simple = |d: &str| {
                plan.aliases()
                    .class_name(s, s.lookup_type(d).unwrap())
                    .simple
                    .into_owned()
            };
            let out = unit_of(program, &plan, "t/Pb", &opts);
            let member = simple("Lt/Pb$1;");
            assert!(
                out.text
                    .contains(&format!("static final class {member} implements Runnable")),
                "{}",
                out.text
            );
            let inner = simple("Lt/Pb$1$1;");
            assert_eq!(
                out.text
                    .matches(&format!("class {inner} implements Runnable"))
                    .count(),
                1,
                "{}",
                out.text
            );
            let user = unit_of(program, &plan, "t/PbUse", &opts);
            compiles("placed-once", &[&out, &user]);
        });
    }

    /// `t/Pc$1` is an anonymous class capturing `m(String)`'s parameter that another unit
    /// names (`t/PcUse`): Java names it there only as a member of `t/Pc`, which keeps its
    /// capture a constructor parameter, so it prints as one (`docs/DECOMPILE.md` §9, §10
    /// step 3), never as a local class of `m`, and both units compile. A constructor that
    /// had to drop a tier for it to stay a member reports why.
    #[test]
    fn a_captured_anonymous_class_another_unit_names_prints_as_a_member_class() {
        with_finish_dex(|program| {
            let opts = DecompileOptions::default();
            let plan = dexrs_decompile::plan(program, &opts, &dexrs_decompile::Hooks::none());
            let s = program.symbols();
            let alias = plan
                .aliases()
                .class_name(s, s.lookup_type("Lt/Pc$1;").unwrap());
            assert_eq!(alias.nesting, dexrs_ast::ClassNesting::Member);
            let simple = alias.simple.into_owned();
            let out = unit_of(program, &plan, "t/Pc", &opts);
            assert!(
                out.text
                    .contains("anonymous class placed as a member by dex-rs"),
                "{}",
                out.text
            );
            assert!(
                out.text
                    .contains(&format!("static final class {simple} implements Runnable")),
                "{}",
                out.text
            );
            assert!(
                !out.text.contains("placed as a local class"),
                "{}",
                out.text
            );
            for r in &out.methods {
                assert!(
                    r.reasons
                        .iter()
                        .all(|x| x == "no Java form: class named outside its enclosing class"),
                    "{r:?}"
                );
            }
            let user = unit_of(program, &plan, "t/PcUse", &opts);
            assert!(
                user.text.contains(&format!("Pc.{simple} r")),
                "{}",
                user.text
            );
            compiles("named-outside-captures", &[&out, &user]);
        });
    }

    /// A constructor of a class the plan's inner table holds and another unit creates,
    /// stubbed at the bytecode tier (forced; the listing tier takes the same stub), leaves out
    /// the outer parameter the table drops, as the creating unit's `fo.new In(3)` does, and
    /// the class stays non-static: both units compile together.
    #[test]
    fn a_stubbed_inner_constructor_takes_what_other_units_pass() {
        with_finish_dex(|program| {
            let ctor = method(program, "Lt/Fo$In;-><init>(Lt/Fo;I)V");
            let opts = DecompileOptions {
                force_fallback: BTreeSet::from([ctor]),
                ..DecompileOptions::default()
            };
            let plan = dexrs_decompile::plan(program, &opts, &dexrs_decompile::Hooks::none());
            let inner = common::class_named(program, "t/Fo$In");
            assert!(plan.inner(inner).is_some(), "Fo$In is in the table");
            let fo = unit_of(program, &plan, "t/Fo", &opts);
            let r = fo.methods.iter().find(|m| m.method == ctor).unwrap();
            assert_eq!(r.tier, Tier::Bytecode, "{r:?}");
            assert!(fo.text.contains("public final class In {"), "{}", fo.text);
            assert!(fo.text.contains("public In(int i) {"), "{}", fo.text);
            assert!(!fo.text.contains("In(Fo "), "{}", fo.text);
            let user = unit_of(program, &plan, "t/FoNew", &opts);
            assert!(user.text.contains(".new In(3)"), "{}", user.text);
            if let Some(r) = common::javac(
                "inner-stub",
                &[(&fo.path, &fo.text), (&user.path, &user.text)],
            ) {
                r.unwrap_or_else(|e| panic!("javac rejects:\n{}\n{}\n{e}", fo.text, user.text));
            }
        });
    }

    /// A class the table holds that only its own unit creates (plan.dex's Io$In, created in
    /// Io.make) keeps the outer parameter in its stubbed constructor: the inner-classes pass
    /// leaves the creation in Io.make passing it, and the unit compiles.
    #[test]
    fn a_stubbed_inner_constructor_only_its_unit_calls_keeps_its_parameters() {
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/data/plan.dex");
        let artifact = common::open(&path);
        let entries = common::entries(&artifact);
        let program = common::program(&entries, Some(common::embedded()));
        let ctor = method(&program, "Lt/Io$In;-><init>(Lt/Io;)V");
        let opts = DecompileOptions {
            force_fallback: BTreeSet::from([ctor]),
            ..DecompileOptions::default()
        };
        let plan = dexrs_decompile::plan(&program, &opts, &dexrs_decompile::Hooks::none());
        assert!(
            plan.inner(common::class_named(&program, "t/Io$In"))
                .is_some()
        );
        let io = unit_of(&program, &plan, "t/Io", &opts);
        assert!(io.text.contains("public In(Io io) {"), "{}", io.text);
        assert!(io.text.contains("new In(this)"), "{}", io.text);
        let make = method(&program, "Lt/Io;->make()Lt/Io$In;");
        let r = io.methods.iter().find(|m| m.method == make).unwrap();
        assert_eq!(r.tier, Tier::Expression, "{r:?}");
        if let Some(r) = common::javac("inner-stub-own", &[(&io.path, &io.text)]) {
            r.unwrap_or_else(|e| panic!("javac rejects:\n{}\n{e}", io.text));
        }
    }

    #[test]
    fn tiny_budgets_drop_every_method_and_terminate() {
        with_finish_dex(|program| {
            let tiny = Budgets {
                lift: 1,
                signatures: 1,
                infer: 1,
                structure: 1,
                idioms: 1,
                idioms_per_node: 0,
                check: 1,
                throws: 1,
                deobf: 1,
                deobf_plan: 1,
                kotlin_plan: 1,
                kotlin: 1,
                verify: 1,
            };
            let opts = DecompileOptions {
                budgets: tiny,
                ..DecompileOptions::default()
            };
            let plan = dexrs_decompile::plan(program, &opts, &dexrs_decompile::Hooks::none());
            let mut reported = 0;
            for id in plan.unit_ids() {
                let out =
                    decompile_unit(program, &plan, id, &opts, &dexrs_decompile::Hooks::none())
                        .unwrap();
                for m in out
                    .methods
                    .iter()
                    .filter(|m| m.has_code && m.hidden.is_none())
                {
                    reported += 1;
                    assert_eq!(m.tier, Tier::Bytecode, "{}: {:?}", m.name, m.reasons);
                    assert!(
                        m.reasons.iter().any(|r| r == "budget"),
                        "{}: {:?}",
                        m.name,
                        m.reasons
                    );
                }
            }
            assert!(reported > 10, "{reported}");
            // With room to lift but none for the idioms and legalise, the bodies that
            // structure drop with `budget` as well.
            let opts = DecompileOptions {
                budgets: Budgets {
                    idioms: 1,
                    idioms_per_node: 0,
                    ..Budgets::DEFAULT
                },
                ..DecompileOptions::default()
            };
            let plan = dexrs_decompile::plan(program, &opts, &dexrs_decompile::Hooks::none());
            let out = unit_of(program, &plan, "t/ObImpl", &opts);
            assert!(
                out.budgets_hit.contains("idioms") || out.budgets_hit.contains("legalise"),
                "{:?}",
                out.budgets_hit
            );
            let run = method(program, "Lt/ObImpl;->run()I");
            let r = out.methods.iter().find(|m| m.method == run).unwrap();
            assert!(r.tier > Tier::Statement, "{r:?}");
            assert!(r.reasons.iter().any(|x| x == "budget"), "{r:?}");
        });
    }

    /// `bk/Ctor` (mobywatel's `dj/a` reduced): `Ctor(Context)` computes the five arguments
    /// of its `this(..)` call before it, which the constructor-prologue row moves into
    /// `dexrs$arg` helpers once the body is at the statement tier; its `<clinit>` stores a
    /// constant into a `static final int`, which stays in the static block (an initialiser
    /// would make the field a constant variable).
    fn prologue_classes() -> Vec<(String, String)> {
        vec![
            ("Ctor.smali".to_owned(), CTOR_SMALI.to_owned()),
            ("R.smali".to_owned(), R_SMALI.to_owned()),
            ("Res.smali".to_owned(), RES_SMALI.to_owned()),
        ]
    }

    const CTOR_SMALI: &str = r".class public Lbk/Ctor;
.super Ljava/lang/Object;

.field private static final f:I

.field private final a:Z

.field private final b:I

.field private final c:I

.field private final d:I

.field private final e:F

.method static constructor <clinit>()V
    .registers 1

    const/4 v0, 0x5

    sput v0, Lbk/Ctor;->f:I

    return-void
.end method

.method public constructor <init>(Landroid/content/Context;)V
    .registers 10

    sget v0, Lbk/R;->k:I

    const/4 v1, 0x0

    invoke-static {p1, v0, v1}, Lbk/Res;->flag(Landroid/content/Context;IZ)Z

    move-result v3

    sget v0, Lbk/R;->j:I

    invoke-static {p1, v0, v1}, Lbk/Res;->size(Landroid/content/Context;II)I

    move-result v4

    sget v0, Lbk/R;->i:I

    invoke-static {p1, v0, v1}, Lbk/Res;->size(Landroid/content/Context;II)I

    move-result v5

    sget v0, Lbk/R;->g:I

    invoke-static {p1, v0, v1}, Lbk/Res;->size(Landroid/content/Context;II)I

    move-result v6

    invoke-virtual {p1}, Landroid/content/Context;->getResources()Landroid/content/res/Resources;

    move-result-object p1

    invoke-virtual {p1}, Landroid/content/res/Resources;->getDisplayMetrics()Landroid/util/DisplayMetrics;

    move-result-object p1

    iget v7, p1, Landroid/util/DisplayMetrics;->density:F

    move-object v2, p0

    invoke-direct/range {v2 .. v7}, Lbk/Ctor;-><init>(ZIIIF)V

    return-void
.end method

.method public constructor <init>(ZIIIF)V
    .registers 6

    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    iput-boolean p1, p0, Lbk/Ctor;->a:Z

    iput p2, p0, Lbk/Ctor;->b:I

    iput p3, p0, Lbk/Ctor;->c:I

    iput p4, p0, Lbk/Ctor;->d:I

    iput p5, p0, Lbk/Ctor;->e:F

    return-void
.end method
";

    const R_SMALI: &str = r".class public final Lbk/R;
.super Ljava/lang/Object;

.field public static g:I

.field public static i:I

.field public static j:I

.field public static k:I
";

    const RES_SMALI: &str = r".class public final Lbk/Res;
.super Ljava/lang/Object;

.method public static flag(Landroid/content/Context;IZ)Z
    .registers 3
    const/4 v0, 0x1
    return v0
.end method

.method public static size(Landroid/content/Context;II)I
    .registers 3
    return p1
.end method
";

    #[test]
    fn a_constructor_dropping_for_its_missing_call_gets_the_prologue_row_again() {
        // The constructor fails at tier 1 (statements before its call) and drops to tier 2,
        // where the prologue row moves them into helpers. It needs the class passes to run
        // over its rebuilt body: before the fix the static initialiser, which no class pass
        // changed, let the incremental rebuild take it (body passes only), and it dropped on
        // to the listing tier ("constructor without a constructor call"); it printed at
        // tier 2 only when the field-initialisers pass happened to hide the `<clinit>`.
        let Some((_scratch, dex)) = common::smali::assemble("ctor-prologue", &prologue_classes())
        else {
            return;
        };
        let artifact = common::open(&dex);
        let entries = common::entries(&artifact);
        let program = common::program(&entries, Some(common::embedded()));
        let opts = DecompileOptions::default();
        let plan = dexrs_decompile::plan(&program, &opts, &dexrs_decompile::Hooks::none());
        let out = unit_of(&program, &plan, "bk/Ctor", &opts);
        let ctor = method(&program, "Lbk/Ctor;-><init>(Landroid/content/Context;)V");
        let r = out.methods.iter().find(|m| m.method == ctor).unwrap();
        assert!(r.tier <= Tier::Statement, "{r:?}\n{}", out.text);
        assert!(out.text.contains("dexrs$arg"), "{}", out.text);
        // The static block stays: the constant would make `f` a constant variable.
        assert!(out.text.contains("static {"), "{}", out.text);
    }

    /// D8 adds a stand-in for a platform class of a newer API level that the program extends.
    /// The platform's class is meant, and a stand-in for a class no framework set has is no
    /// member of its subclass, which could not extend it then.
    #[test]
    fn a_stand_in_for_a_platform_class_is_no_member_of_its_subclass() {
        let stub = |name: &str| {
            format!(
                ".class public synthetic L{name};\n.super Ljava/lang/Object;\n\
                 .method static synthetic constructor <clinit>()V\n    .registers 1\n    \
                 new-instance v0, Ljava/lang/NoClassDefFoundError;\n    invoke-direct {{v0}}, \
                 Ljava/lang/NoClassDefFoundError;-><init>()V\n    throw v0\n.end method\n"
            )
        };
        let user = |name: &str, sup: &str| {
            format!(
                ".class public L{name};\n.super L{sup};\n.method public constructor \
                 <init>()V\n    .registers 1\n    invoke-direct {{p0}}, L{sup};-><init>()V\n    \
                 return-void\n.end method\n"
            )
        };
        let known = "android/app/AppComponentFactory";
        let classes = [
            ("Known.smali".to_owned(), stub(known)),
            ("New.smali".to_owned(), stub("android/app/NoSuchClass")),
            ("A.smali".to_owned(), user("st/A", known)),
            (
                "B.smali".to_owned(),
                user("st/B", "android/app/NoSuchClass"),
            ),
        ];
        let Some((_scratch, dex)) = common::smali::assemble("platform-stubs", &classes) else {
            return;
        };
        let artifact = common::open(&dex);
        let entries = common::entries(&artifact);
        let program = common::program(&entries, Some(common::embedded()));
        let ty = |d: &str| program.symbols().lookup_type(d).unwrap();
        let platform = ty("Landroid/app/AppComponentFactory;");
        assert!(program.is_framework(platform) && !program.is_defined(platform));
        assert_eq!(program.class_count(), 3);
        for c in program.classes() {
            assert_eq!(program.class_id(c.ty), Some(c.id));
        }
        let opts = DecompileOptions::default();
        let plan = dexrs_decompile::plan(&program, &opts, &dexrs_decompile::Hooks::none());
        for (class, sup) in [("st/A", "AppComponentFactory"), ("st/B", "NoSuchClass")] {
            let out = unit_of(&program, &plan, class, &opts);
            assert!(
                out.text.contains(&format!("extends {sup} {{")),
                "{}",
                out.text
            );
            assert!(!out.text.contains(&format!("class {sup}")), "{}", out.text);
        }
    }
}
