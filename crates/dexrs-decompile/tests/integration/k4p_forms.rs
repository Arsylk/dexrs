//! The K4p `dexrs-ast` forms end to end (`reports/k4p-api.md`): each fixture unit prints
//! through `dexrs_decompile` with the Kotlin form its pass now writes. The negative cases
//! (where a pass keeps the JVM form) are in `crates/dexrs-kotlin/tests/k4p_forms.rs`.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::print_stdout,
    clippy::print_stderr
)]

use std::path::{Path, PathBuf};

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/dex")
        .join(name)
}

/// The Kotlin text `dexrs_decompile` prints for the unit of `class` (a descriptor) in `dex`,
/// with the `--kotlin-lib` class path of fixture `set`, as `export`.
fn printed_kotlin(dex: &Path, set: &str, class: &str) -> String {
    let framework = dexrs_decompile::embedded_framework().expect("the embedded set");
    let artifact = dexrs_container::Artifact::open(dex).expect("open the fixture");
    let entries = artifact.dex_entries().expect("dex entries");
    let mut program = dexrs_model::Program::new();
    program.set_framework(&framework).expect("framework");
    for entry in &entries {
        let file = entry.open().expect("open dex");
        program
            .add_dex_with(
                &entry.to_string(),
                file,
                dexrs_model::Role::Primary,
                entry.is_art_loadable(),
            )
            .expect("add dex");
    }
    program.finish().expect("finish");
    program.build_xrefs();
    let opts = dexrs_decompile::DecompileOptions {
        target: dexrs_decompile::OutputTarget::Kotlin,
        kotlin_libraries: dexrs_testkit::kotlin_fixture_classpath(set).unwrap_or_default(),
        threads: 3,
        ..dexrs_decompile::DecompileOptions::default()
    };
    let hooks = dexrs_decompile::Hooks::none();
    let plan = dexrs_decompile::plan(&program, &opts, &hooks);
    let ty = program.symbols().lookup_type(class).expect("class type");
    let cid = program.class_id(ty).expect("class");
    let unit = plan.unit_of(cid).expect("unit");
    let out = dexrs_decompile::decompile_unit(&program, &plan, unit, &opts, &hooks)
        .expect("decompile the unit");
    assert!(
        Path::new(&out.path).extension().is_some_and(|e| e == "kt"),
        "{class} printed as Java: {}",
        out.path
    );
    out.text
}

/// Both builds of a fixture set: d8 and R8.
fn both(set: &str) -> [PathBuf; 2] {
    [
        fixture(&format!("kotlin-{set}.dex")),
        fixture(&format!("kotlin-{set}.r8.dex")),
    ]
}

fn has_line(text: &str, needle: &str) -> bool {
    text.lines().any(|l| l.trim_start().starts_with(needle))
}

/// Form 4: `object Quit : Event(0)` and `data object Tick : Event(1)` print their superclass
/// delegation (the unit fell back to Java before: "object superclass delegation").
#[test]
fn object_superclass_delegation_prints_its_arguments() {
    for dex in both("objects") {
        let text = printed_kotlin(&dex, "objects", "Lfx/kotlin/objects/Event$Quit;");
        assert!(has_line(&text, "object Quit : Event(0) {"), "{text}");
        assert!(has_line(&text, "data object Tick : Event(1) {"), "{text}");
        assert!(!text.contains("constructor() : super("), "{text}");
    }
}

/// Form 5 (`field`) stays consistent across units: `Account.label` is stored by the
/// constructor and its accessors are called from `BasicsKt` (another unit), which cannot see
/// whether the constructor store folds, so both keep the JVM accessors
/// (`backing_field_ctor_init`, `cross_unit_property_will_fold`).
#[test]
fn backing_field_with_a_constructor_store_and_outside_callers_keeps_the_accessors() {
    let dex = fixture("kotlin-basics.dex");
    let account = printed_kotlin(&dex, "basics", "Lfx/kotlin/basics/Account;");
    assert!(has_line(&account, "fun getLabel(): String?"), "{account}");
    assert!(!account.contains("field"), "{account}");
    let main = printed_kotlin(&dex, "basics", "Lfx/kotlin/basics/BasicsKt;");
    assert!(main.contains("acct.getLabel()"), "{main}");
}

/// Form 6: `this::name.isInitialized`.
#[test]
fn lateinit_checks_print_is_initialized() {
    for dex in both("special") {
        let text = printed_kotlin(&dex, "special", "Lfx/kotlin/special/Service;");
        assert!(has_line(&text, "lateinit var name: String"), "{text}");
        assert!(
            text.contains("this::name.isInitialized && this::callback.isInitialized"),
            "{text}"
        );
    }
}

/// Form 8: `class Greeter @JvmOverloads constructor(..)`, its JVM overloads hidden.
#[test]
fn jvm_overloads_on_the_primary_constructor() {
    for dex in both("special") {
        let text = printed_kotlin(&dex, "special", "Lfx/kotlin/special/Greeter;");
        assert!(
            text.contains(
                "class Greeter @JvmOverloads constructor(val greeting: String = \"hi\", val times: Int = 1)"
            ),
            "{text}"
        );
        assert!(!has_line(&text, "constructor(greeting: String)"), "{text}");
    }
}

/// Leftover statics (`docs/KOTLIN.md` §5.2): the lambda bodies and forwarder R8 left on
/// `Holder` print in a companion written for them, and calls name the class.
#[test]
fn leftover_lambda_bodies_print_in_a_companion() {
    let text = printed_kotlin(
        &fixture("kotlin-lambdas.r8.dex"),
        "lambdas",
        "Lfx/kotlin/lambdas/Holder;",
    );
    assert!(!text.contains("no Kotlin form"), "{text}");
    let (class, companion) = text
        .split_once("companion object {")
        .unwrap_or_else(|| panic!("no companion: {text}"));
    assert!(class.contains("Holder.`inc$lmb$0`(this, i)"), "{text}");
    assert!(
        companion.contains("@JvmStatic private fun `inc$lmb$0`("),
        "{text}"
    );
}

/// A static without metadata types a parameter it dereferences first as non-null when its
/// callers allow it (`docs/KOTLIN.md` §5.3).
#[test]
fn a_dereferenced_parameter_without_metadata_prints_non_null() {
    for dex in both("functions") {
        let text = printed_kotlin(&dex, "functions", "Lfx/kotlin/functions/FunctionsKt;");
        let (_, helper) = text
            .split_once("private fun `localFunctions$addTwice`(")
            .unwrap_or_else(|| panic!("no helper: {text}"));
        let head = helper.lines().next().unwrap();
        assert!(head.contains(": Ref.IntRef, "), "{head}");
    }
}

/// Form 9: d8's synthetic `LambdaMethod` annotation class is hidden once all lambda classes fold
/// in `CollectionsKt` (AST-level element body suppression is tested in `dexrs-ast/tests/kotlin.rs`).
#[test]
fn annotation_class_elements_print_no_member() {
    let text = printed_kotlin(
        &fixture("kotlin-collections.dex"),
        "collections",
        "Lfx/kotlin/collections/CollectionsKt;",
    );
    assert!(
        !text.contains("annotation class LambdaMethod("),
        "synthetic LambdaMethod should be hidden once all lambdas fold:\n{text}"
    );
}

/// Form 1: `Intrinsics.areEqual` on references prints structural `==`.
#[test]
fn are_equal_prints_structural_equality() {
    let text = printed_kotlin(
        &fixture("kotlin-classes.dex"),
        "classes",
        "Lfx/kotlin/classes/ClassesKt;",
    );
    assert!(text.contains("Money(1L) == Money(1L)"), "{text}");
    assert!(!text.contains("Intrinsics.areEqual"), "{text}");
}

/// Form 7: local delegated properties print `val x: T by ...` / `var y: T by ...` and hide
/// their `$lambda$` delegate accessor helpers and `$$delegatedProperties`.
#[test]
fn local_delegated_properties_print_by_and_hide_helpers() {
    let d8 = printed_kotlin(
        &fixture("kotlin-delegation.dex"),
        "delegation",
        "Lfx/kotlin/delegation/DelegationKt;",
    );
    assert!(has_line(&d8, "val lazyLocal: Int by lazy("), "{d8}");
    assert!(
        has_line(
            &d8,
            "var observedLocal: Int by object : ObservableProperty<Int>"
        ),
        "{d8}"
    );
    assert!(d8.contains("observedLocal = lazyLocal + 1"), "{d8}");
    assert!(d8.contains("return observedLocal"), "{d8}");
    assert!(!d8.contains("localDelegate$lambda$1"), "{d8}");
    assert!(!d8.contains("localDelegate$lambda$3"), "{d8}");
    assert!(!d8.contains("localDelegate$lambda$4"), "{d8}");

    let r8 = printed_kotlin(
        &fixture("kotlin-delegation.r8.dex"),
        "delegation",
        "Lfx/kotlin/delegation/DelegationKt;",
    );
    assert!(r8.contains(": Int by lazy("), "{r8}");
    assert!(
        has_line(
            &r8,
            "var observedLocal: Int by object : ObservableProperty<Int>"
        ),
        "{r8}"
    );
    assert!(!r8.contains("localDelegate$lambda$1"), "{r8}");
    assert!(!r8.contains("localDelegate$lambda$3"), "{r8}");
    assert!(!r8.contains("localDelegate$lambda$4"), "{r8}");
    assert!(!r8.contains("MutablePropertyReference0Impl"), "{r8}");
}

#[test]
fn anonymous_function_type_hides_generic_bridge() {
    for dex in ["kotlin-functions.dex", "kotlin-functions.r8.dex"] {
        let kt = printed_kotlin(
            &fixture(dex),
            "functions",
            "Lfx/kotlin/functions/FunctionsKt;",
        );
        assert!(
            kt.contains("override fun invoke(p1: Int): Int"),
            "{dex}:\n{kt}"
        );
        assert!(
            !kt.contains("override fun invoke(p1: Any?): Any?"),
            "{dex} should hide synthetic generic invoke bridge on anonymous function class:\n{kt}"
        );
    }
}

#[test]
fn covariant_class_method_synthesizes_unsafe_variance() {
    for dex in ["kotlin-generics.dex", "kotlin-generics.r8.dex"] {
        let kt = printed_kotlin(&fixture(dex), "generics", "Lfx/kotlin/generics/Maybe;");
        assert!(
            kt.contains("fun orElse(default: @UnsafeVariance T): T"),
            "{dex} should synthesize @UnsafeVariance on covariant out-T parameter:\n{kt}"
        );
    }
}

#[test]
fn function_reference_widens_function_n_return_arg() {
    let d8 = printed_kotlin(
        &fixture("kotlin-lambdas.dex"),
        "lambdas",
        "Lfx/kotlin/lambdas/LambdasKt;",
    );
    // `references` itself drops a tier on d8 since a nullable helper result in a non-null
    // slot no longer gets `!!` (review-k4p critical #1); the supertype widening below is what
    // this test covers.
    assert!(
        !d8.contains("FunctionReferenceImpl, Function2<Scaler, Int, Int>"),
        "kotlin-lambdas.dex must not emit inconsistent Function<out R> values:\n{d8}"
    );

    let r8 = printed_kotlin(
        &fixture("kotlin-lambdas.r8.dex"),
        "lambdas",
        "Lfx/kotlin/lambdas/LambdasKt;",
    );
    assert!(
        r8.contains("FunctionReferenceImpl, Function2<Scaler, Int, Any?>"),
        "kotlin-lambdas.r8.dex should widen Function2 return arg to Any? alongside FunctionReferenceImpl:\n{r8}"
    );
    assert!(
        !r8.contains("FunctionReferenceImpl, Function2<Scaler, Int, Int>"),
        "kotlin-lambdas.r8.dex must not emit inconsistent Function<out R> values:\n{r8}"
    );
}

#[test]
fn kcallable_property_getter_rewritten_to_property_read() {
    let d8_cfg = printed_kotlin(
        &fixture("kotlin-delegation.dex"),
        "delegation",
        "Lfx/kotlin/delegation/Config;",
    );
    assert!(
        !d8_cfg.contains(".getName()"),
        "KProperty.getName() should rewrite to .name:\n{d8_cfg}"
    );
    assert!(d8_cfg.contains(".name"), "{d8_cfg}");

    let r8_logged = printed_kotlin(
        &fixture("kotlin-delegation.r8.dex"),
        "delegation",
        "Lfx/kotlin/delegation/Logged;",
    );
    assert!(
        !r8_logged.contains(".getName()"),
        "KProperty.getName() should rewrite to .name in r8:\n{r8_logged}"
    );
    assert!(r8_logged.contains(".name"), "{r8_logged}");
}

#[test]
fn private_lambda_helper_renamed_and_curried_invoke_cast_stripped() {
    let r8 = printed_kotlin(
        &fixture("kotlin-lambdas.r8.dex"),
        "lambdas",
        "Lfx/kotlin/lambdas/LambdasKt;",
    );
    assert!(
        r8.contains("noArgs$lmb$0"),
        "private $lambda$ helper should be renamed to $lmb$:\n{r8}"
    );
    assert!(
        !r8.contains("fun `noArgs$lambda$0`"),
        "must not emit conflicting $lambda$ name:\n{r8}"
    );
    // `noArgs$lmb$0` only returns a string literal: `!!` on its result never throws, so it
    // is exact in the lambda's non-null return slot (review-k4p #4 keeps it only then).
    assert!(
        r8.contains("`noArgs$lmb$0`()!!"),
        "a surely non-null helper result may take `!!` in a non-null return slot:\n{r8}"
    );
    assert!(
        !r8.contains("as Function1<*, *>?"),
        "redundant raw Function1 cast on curried(1).invoke(2) should be stripped:\n{r8}"
    );

    let r8_del = printed_kotlin(
        &fixture("kotlin-delegation.r8.dex"),
        "delegation",
        "Lfx/kotlin/delegation/DelegationKt;",
    );
    assert!(
        r8_del.contains("val topLazy: List<Int> by lazy(`Config$0`(0x03.toByte()) as () -> "),
        "raw synthetic Function0 arg to by lazy(...) should be cast to () -> List/MutableList<Int>:\n{r8_del}"
    );
}

#[test]
fn jvmdisable_interface_default_impls_folds_private_helper_and_default_stub() {
    for dex in ["kotlin-jvmdisable.dex", "kotlin-jvmdisable.r8.dex"] {
        let fmt = printed_kotlin(
            &fixture(dex),
            "jvmdisable",
            "Lfx/kotlin/jvmdisable/Formatter;",
        );
        assert!(
            fmt.contains("interface Formatter"),
            "{dex} should print interface Formatter:\n{fmt}"
        );
        assert!(
            !fmt.contains("class DefaultImpls"),
            "{dex} should hide Formatter$DefaultImpls after folding private helpers and $default stubs:\n{fmt}"
        );
        assert!(
            fmt.contains("private fun "),
            "{dex} should fold private DefaultImpls helper into interface Formatter:\n{fmt}"
        );
    }
}

#[test]
fn raw_generic_return_cast_specialised() {
    for dex in ["kotlin-runtime.dex", "kotlin-runtime.r8.dex"] {
        let rt = printed_kotlin(&fixture(dex), "runtime", "Lfx/kotlin/runtime/RuntimeKt;");
        assert!(
            rt.contains("fun castGeneric(x: Any?): List<String>"),
            "{dex} missing castGeneric:\n{rt}"
        );
        assert!(
            rt.contains("as MutableList<String>") || rt.contains("as List<String>"),
            "{dex} should specialise raw List return cast to List/MutableList<String>:\n{rt}"
        );
    }
}

#[test]
fn delegation_r8_folds_config_and_coerces_sam_and_local_lazy() {
    for dex in ["kotlin-delegation.dex", "kotlin-delegation.r8.dex"] {
        let cfg = printed_kotlin(&fixture(dex), "delegation", "Lfx/kotlin/delegation/Config;");
        assert!(
            cfg.contains("class Config(map: Map<String, Any?>)"),
            "{dex} should fold Config primary constructor:\n{cfg}"
        );
        assert!(
            cfg.contains("var observed: Int by object : ObservableProperty<Int>(")
                && cfg.contains("var vetoed: Int by object : ObservableProperty<Int>("),
            "{dex} should fold observed and vetoed delegates cleanly:\n{cfg}"
        );
        assert!(
            !cfg.contains("as ReadWriteProperty<*, *>"),
            "{dex} should strip widening cast on anonymous ObservableProperty delegates:\n{cfg}"
        );
        assert!(
            cfg.contains("var late: String by Delegates.notNull()"),
            "{dex} should fold late delegate cleanly:\n{cfg}"
        );
    }

    let r8_del = printed_kotlin(
        &fixture("kotlin-delegation.r8.dex"),
        "delegation",
        "Lfx/kotlin/delegation/DelegationKt;",
    );
    assert!(
        r8_del.contains("`constant$lmb$0`(v, obj, kProperty) as T"),
        "SAM lambda returning erased Object for TypeVar T should be cast to T:\n{r8_del}"
    );
    assert!(
        r8_del.contains("by lazy(`Config$0`(0x02.toByte()) as () -> Int)"),
        "local delegated property by lazy(Config$0) should be cast to () -> Int:\n{r8_del}"
    );
    assert!(
        !r8_del.contains("as MutableList"),
        "a Kotlin read-only list must never be cast to MutableList (TypeIntrinsics rejects it):\n{r8_del}"
    );
}

// ---- review-k4p fixes (`reports/fix-k4p.json`) ----

/// Critical #3: a fresh array literal (or kotlinc's `Arrays.copyOf` spread of one) in the
/// `vararg` slot of a Java static method is spliced into separate arguments.
#[test]
fn fix_vararg_literal_spliced_into_java_varargs_call() {
    let kt = printed_kotlin(
        &fixture("kotlin-strings.dex"),
        "strings",
        "Lfx/kotlin/strings/StringsKt;",
    );
    assert!(
        kt.contains("java.lang.String.format(\"%05d|%8.3f|%s\", num, obj, str)"),
        "Arrays.copyOf(arrayOf(..), n) should splice into String.format's vararg:\n{kt}"
    );
    assert!(
        !kt.contains("Arrays.copyOf(arrayOf"),
        "an unspread array must never reach a vararg slot (Kotlin passes it as one element):\n{kt}"
    );
}

/// Wave 6 (`ExprKind::Spread`): an array that is not a fresh literal reaches a `vararg` slot
/// through the spread operator `*`, staying at tier 1 instead of dropping a tier.
#[test]
fn fix_array_into_vararg_uses_spread() {
    let kt = printed_kotlin(
        &fixture("kotlin-functions.dex"),
        "functions",
        "Lfx/kotlin/functions/FunctionsKt;",
    );
    let at = kt.find("fun useVararg(").expect("useVararg printed");
    let body = &kt[at..];
    let body = &body[..body.find("\n}\n").unwrap_or(body.len())];
    assert!(
        !body.contains("dex-rs: no Kotlin form: array passed to a vararg"),
        "useVararg should recover via `*` spread instead of dropping a tier:\n{body}"
    );
    assert!(
        body.contains('*'),
        "useVararg must spread the IntArray argument with `*`:\n{body}"
    );
}

/// Critical #2: a cast to a mapped collection prints the read-only form (a plain
/// `checkcast`), never `as MutableList` (`TypeIntrinsics.asMutableList` rejects
/// `emptyList()`).
#[test]
fn fix_cast_to_mapped_collection_prints_read_only() {
    for dex in ["kotlin-runtime.dex", "kotlin-runtime.r8.dex"] {
        let kt = printed_kotlin(&fixture(dex), "runtime", "Lfx/kotlin/runtime/RuntimeKt;");
        assert!(
            dex.contains(".r8") || kt.contains("return x as List<String>"),
            "{dex}: castGeneric should cast to read-only List<String>:\n{kt}"
        );
        assert!(
            !kt.contains("as MutableList") && !kt.contains("is MutableList"),
            "{dex}: no cast or type test may print a Mutable* collection type:\n{kt}"
        );
    }
}

/// Critical #1: `!!` stays at dereferences (positive) and is not added at a return, store
/// or argument (negative: those methods drop a tier instead).
#[test]
fn fix_not_null_only_at_dereferences() {
    let kt = printed_kotlin(
        &fixture("kotlin-runtime.dex"),
        "runtime",
        "Lfx/kotlin/runtime/RuntimeKt;",
    );
    assert!(
        kt.contains("(obj as Number?)!!.toInt()"),
        "a dereference of a nullable cast keeps its `!!`:\n{kt}"
    );
    let lam = printed_kotlin(
        &fixture("kotlin-lambdas.dex"),
        "lambdas",
        "Lfx/kotlin/lambdas/LambdasKt;",
    );
    let at = lam.find("fun curried(").expect("curried printed");
    let body = &lam[at..];
    let body = &body[..body.find("\n}\n").unwrap_or(body.len())];
    assert!(
        !body.contains(")!!\n") && body.contains("dex-rs: types"),
        "a nullable helper result returned into a non-null slot must not get `!!`:\n{body}"
    );
}
