//! Integration tests for Phase 4 K1 (`docs/KOTLIN.md`, `docs/VERIFY.md`):
//!
//! - `--target kotlin` exports every Kotlin fixture variant with no panic, deterministically
//!   on 1 and 3 threads, with `.kt` / `.kt.map` files and `report.json`'s `kotlin` and
//!   `verify` sections;
//! - `--target java` (default) writes no `kotlin` or `verify` section in `report.json`, and
//!   `--verify report` keeps every `.java` and `.java.map` file byte-identical while adding
//!   only the `verify` section;
//! - `COMMON` fold records (`ClassAst::folds` and `ExprKind::Lambda::origin`) are populated
//!   without altering Java output;
//! - `Pass::targets()` filters plugin passes per unit target;
//! - `smart-naming` under `--target kotlin` (`docs/KOTLIN.md` §7): proposals obey Kotlin
//!   identifier rules, metadata names take precedence, and `KmProperty` accessors are not
//!   renamed by the accessor rule.

mod common;

#[allow(
    clippy::print_stdout,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    reason = "test output and failures are the test's"
)]
mod tests {
    use std::collections::{BTreeMap, BTreeSet};
    use std::path::{Path, PathBuf};
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use dexrs_ast::{
        Expr, ExprKind, HiddenReason, HideKind, JType, JavaFold, LocalDecl, MemberAst, MemberKey,
        NameHint, Stmt, Tier, UnitAst,
    };
    use dexrs_decompile::{DecompileOptions, Hooks, OutputTarget, REPORT_FILE, VerifyMode};
    use dexrs_idioms::{IdiomTarget, Pass, UnitFacts, walk};
    use dexrs_ir::{Fuel, MethodIr};
    use dexrs_kotlin::{KotlinPlanned, MemberDeclKind};
    use dexrs_model::{ClassId, FieldId, MethodId, Program, TypeId};
    use dexrs_plugin::{Accessor, LocalNameProvider, NameProvider, NameView, PassScope};
    use dexrs_testkit::JsonValue;
    use dexrs_verify::{Checked, VerifyInput, verify_unit};

    use super::common;

    /// Every file under `dir` except `report.json`, by relative path, with its bytes.
    fn tree(dir: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
        let mut out = BTreeMap::new();
        let mut stack = vec![dir.to_path_buf()];
        while let Some(d) = stack.pop() {
            for e in std::fs::read_dir(&d).unwrap().flatten() {
                let p = e.path();
                if p.is_dir() {
                    stack.push(p);
                } else {
                    let rel = p.strip_prefix(dir).unwrap().to_path_buf();
                    if rel != Path::new(REPORT_FILE) {
                        out.insert(rel, std::fs::read(&p).unwrap());
                    }
                }
            }
        }
        out
    }

    #[test]
    fn java_default_has_no_kotlin_or_verify_section_and_report_mode_is_non_invasive() {
        let framework = common::embedded();
        let path = dexrs_testkit::fixtures_dir().join("java-arith.dex");
        let artifact = common::open(&path);
        let entries = common::entries(&artifact);
        let program = common::program(&entries, Some(framework));
        let scratch = dexrs_testkit::ScratchDir::new("dexrs-k1-java-verify");

        let opts_off = DecompileOptions {
            threads: 2,
            ..DecompileOptions::default()
        };
        let plan_off = dexrs_decompile::plan(&program, &opts_off, &Hooks::none());
        assert!(plan_off.kotlin().is_none());
        let dir_off = scratch.join("off");
        let rep_off =
            dexrs_decompile::export(&program, &plan_off, &dir_off, &opts_off, &Hooks::none());
        assert!(rep_off.errors.is_empty());
        assert!(rep_off.kotlin.is_none());
        assert!(rep_off.verify.is_none());
        let json_off = JsonValue::parse(&rep_off.to_json(false)).unwrap();
        assert!(json_off.get("kotlin").is_none());
        assert!(json_off.get("verify").is_none());

        let opts_rep = DecompileOptions {
            verify: Some(VerifyMode::Report),
            ..opts_off.clone()
        };
        let plan_rep = dexrs_decompile::plan(&program, &opts_rep, &Hooks::none());
        let dir_rep = scratch.join("report");
        let rep_rep =
            dexrs_decompile::export(&program, &plan_rep, &dir_rep, &opts_rep, &Hooks::none());
        assert!(rep_rep.errors.is_empty());
        assert!(rep_rep.kotlin.is_none());
        assert!(rep_rep.verify.is_some());
        // Every exported `.java` and `.java.map` file is byte-identical (`docs/KOTLIN.md` §10.5).
        assert_eq!(tree(&dir_off), tree(&dir_rep));
        let json_rep = JsonValue::parse(&rep_rep.to_json(false)).unwrap();
        assert!(json_rep.get("kotlin").is_none());
        assert_eq!(
            json_rep
                .get("verify")
                .and_then(|v| v.get("mode"))
                .and_then(JsonValue::as_string)
                .as_deref(),
            Some("report")
        );

        // A Java unit under `--target kotlin` takes the Java default (`off`), not Kotlin's
        // `Enforce`: no Java method is checked and the files equal the `--target java` export
        // (`docs/VERIFY.md` §7).
        let opts_kt = DecompileOptions {
            target: OutputTarget::Kotlin,
            ..opts_off.clone()
        };
        let plan_kt = dexrs_decompile::plan(&program, &opts_kt, &Hooks::none());
        let dir_kt = scratch.join("kotlin");
        let rep_kt = dexrs_decompile::export(&program, &plan_kt, &dir_kt, &opts_kt, &Hooks::none());
        assert!(rep_kt.errors.is_empty());
        let json_kt = JsonValue::parse(&rep_kt.to_json(false)).unwrap();
        let java_checked: u64 = ["1", "2"]
            .iter()
            .filter_map(|t| {
                json_kt
                    .get("verify")?
                    .get("targets")?
                    .get("java")?
                    .get(t)?
                    .get("checked")?
                    .as_u64()
            })
            .sum();
        assert_eq!(
            java_checked, 0,
            "Java units must not be verified by default"
        );
        assert_eq!(tree(&dir_off), tree(&dir_kt));
    }

    /// Metadata that no longer describes the bytecode (`data/packed_account.smali`): a native
    /// method prints `external`, never `abstract`, and a native getter is not taken for the
    /// default one; a property's renamed field prints as the property; and `null` for a vararg is
    /// left out only where it is documented to mean no arguments. A capture stored before a
    /// framework constructor that keeps `this` to itself is stored after it.
    #[test]
    fn packed_class_prints_externals_property_names_and_empty_varargs() {
        let smali = include_str!("data/packed_account.smali");
        let receiver = include_str!("data/packed_account_receiver.smali");
        let classes = [
            ("Account.smali".to_owned(), smali.to_owned()),
            ("Receiver.smali".to_owned(), receiver.to_owned()),
            (
                "Sized.smali".to_owned(),
                include_str!("data/packed_account_sized.smali").to_owned(),
            ),
            (
                "Base.smali".to_owned(),
                include_str!("data/packed_account_base.smali").to_owned(),
            ),
        ];
        let Some((_scratch, dex)) = common::smali::assemble("packed-account", &classes) else {
            return;
        };
        let artifact = common::open(&dex);
        let entries = common::entries(&artifact);
        let program = common::program(&entries, Some(common::embedded()));
        let opts = DecompileOptions {
            target: OutputTarget::Kotlin,
            threads: 1,
            ..DecompileOptions::default()
        };
        let plan = dexrs_decompile::plan(&program, &opts, &Hooks::none());
        let ty = program
            .symbols()
            .lookup_type("Lfx/kotlin/basics/Account;")
            .unwrap();
        let unit = plan.unit_of(program.class_id(ty).unwrap()).unwrap();
        let out =
            dexrs_decompile::decompile_unit(&program, &plan, unit, &opts, &Hooks::none()).unwrap();
        let kt = &out.text;

        assert!(
            kt.contains("external fun deposit(amount: Long): Long"),
            "{kt}"
        );
        assert!(kt.contains("external fun getId(): Int"), "{kt}");
        assert!(!kt.contains("abstract"), "{kt}");

        assert!(kt.contains("var balance: Long"), "{kt}");
        assert!(kt.contains("this.balance != 0L"), "{kt}");
        assert!(!kt.contains("this.initial"), "{kt}");

        assert!(kt.contains(".getMethod(\"get\")"), "{kt}");
        assert!(kt.contains(".invoke(null)"), "{kt}");
        let refused = kt
            .matches("no Kotlin form: array passed to a vararg")
            .count();
        assert!(
            refused > 0,
            "`String.format(\"x\", null)` must be refused:\n{kt}"
        );

        assert!(kt.contains("class Receiver"), "{kt}");
        assert!(kt.contains("this.count = "), "{kt}");
        // Statements that compute an argument of the constructor call stand in it.
        assert!(
            kt.contains("constructor(i: Int, i2: Int) : this(run {"),
            "{kt}"
        );
        assert!(
            kt.contains("constructor(str: String?) : super(1) {"),
            "{kt}"
        );
        assert!(kt.contains("this.message = str"), "{kt}");
        assert!(!kt.contains("dex-rs: verify"), "{kt}");
    }

    /// A multi-file facade that extends its parts, renamed by R8: the part's `xs` still names
    /// the old facade, and a call names the function through the facade, which only inherits
    /// it. The call prints as the top-level function the part declares, and the part under the
    /// facade's name.
    #[test]
    fn renamed_facade_that_extends_its_part_calls_the_top_level_function() {
        let functions = r#"
                d1 = {
                    "\u0000\u000c\n\u0000\n\u0002\u0010\u000e\n\u0000\n\u0002\u0010\u0002\u001a\u0006\u0010\u0000\u001a\u00020\u0001\u001a\u0006\u0010\u0002\u001a\u00020\u0003"
                }
                d2 = { "useAll", "", "main", "" }
                mv = { 0x2, 0x4, 0x0 }
                xi = 0x30"#;
        let class = |name: &str, sup: &str, meta: &str, body: &str| {
            format!(
                ".class public {name}\n.super {sup}\n.annotation runtime Lkotlin/Metadata;\n\
                 {meta}\n.end annotation\n{body}"
            )
        };
        let methods = |call: &str| {
            format!(
                ".method public static final useAll()Ljava/lang/String;\n.registers 1\n\
                 const-string v0, \"x\"\nreturn-object v0\n.end method\n\
                 .method public static final main()V\n.registers 1\n{call}\nreturn-void\n\
                 .end method\n"
            )
        };
        let classes = [
            (
                "P.smali".to_owned(),
                class(
                    "La/P;",
                    "Ljava/lang/Object;",
                    &format!("k = 0x5\nxs = \"old/Facade\"{functions}"),
                    &methods(""),
                ),
            ),
            (
                "F.smali".to_owned(),
                class(
                    "La/F;",
                    "La/P;",
                    "k = 0x4\nd1 = { \"a/P\" }\nd2 = {}\nmv = { 0x2, 0x4, 0x0 }\nxi = 0x30",
                    "",
                ),
            ),
            (
                "MainKt.smali".to_owned(),
                class(
                    "Lb/MainKt;",
                    "Ljava/lang/Object;",
                    &format!("k = 0x2{functions}"),
                    &methods("invoke-static {}, La/F;->useAll()Ljava/lang/String;"),
                ),
            ),
        ];
        let Some((_scratch, dex)) = common::smali::assemble("facade-extends", &classes) else {
            return;
        };
        let artifact = common::open(&dex);
        let entries = common::entries(&artifact);
        let program = common::program(&entries, Some(common::embedded()));
        let opts = DecompileOptions {
            target: OutputTarget::Kotlin,
            threads: 1,
            ..DecompileOptions::default()
        };
        let plan = dexrs_decompile::plan(&program, &opts, &Hooks::none());
        let print = |class: &str| {
            let ty = program.symbols().lookup_type(class).unwrap();
            let unit = plan.unit_of(program.class_id(ty).unwrap()).unwrap();
            dexrs_decompile::decompile_unit(&program, &plan, unit, &opts, &Hooks::none())
                .unwrap()
                .text
        };
        let caller = print("Lb/MainKt;");
        assert!(caller.contains("import a.useAll\n"), "{caller}");
        assert!(!caller.contains("F.useAll"), "{caller}");
        let part = print("La/P;");
        assert!(part.contains("@file:JvmName(\"F\")"), "{part}");
    }

    #[test]
    fn common_fold_records_are_populated_for_verifier() {
        let framework = common::embedded();
        let opts = DecompileOptions::default();

        // `java-enums.dex`: `JavaFold::EnumConstant`.
        let mut enum_folds = 0usize;
        common::with_fixture("java-enums.dex", Some(framework), &opts, |program, plan| {
            for id in plan.unit_ids() {
                let out = dexrs_decompile::decompile_unit(program, plan, id, &opts, &Hooks::none())
                    .unwrap();
                for c in &out.ast.classes {
                    for f in &c.folds {
                        if matches!(f, JavaFold::EnumConstant { .. }) {
                            enum_folds += 1;
                        }
                    }
                }
            }
        });
        assert!(enum_folds > 0, "expected JavaFold::EnumConstant records");

        // `java-inner.dex`: `JavaFold::CtorParams` and `JavaFold::FieldInit`.
        let mut ctor_folds = 0usize;
        let mut field_folds = 0usize;
        common::with_fixture("java-inner.dex", Some(framework), &opts, |program, plan| {
            for id in plan.unit_ids() {
                let out = dexrs_decompile::decompile_unit(program, plan, id, &opts, &Hooks::none())
                    .unwrap();
                for c in &out.ast.classes {
                    for f in &c.folds {
                        match f {
                            JavaFold::CtorParams { .. } => ctor_folds += 1,
                            JavaFold::FieldInit { .. } => field_folds += 1,
                            JavaFold::EnumConstant { .. }
                            | JavaFold::EnumCtor { .. }
                            | JavaFold::EnumArray { .. }
                            | JavaFold::BranchedCall { .. } => {}
                        }
                    }
                }
            }
        });
        assert!(ctor_folds > 0, "expected JavaFold::CtorParams records");
        assert!(field_folds > 0, "expected JavaFold::FieldInit records");

        // `java-invokedynamic.dex`: `ExprKind::Lambda::origin`.
        let mut lambdas = 0usize;
        common::with_fixture(
            "java-invokedynamic.dex",
            Some(framework),
            &opts,
            |program, plan| {
                for id in plan.unit_ids() {
                    let out =
                        dexrs_decompile::decompile_unit(program, plan, id, &opts, &Hooks::none())
                            .unwrap();
                    for c in &out.ast.classes {
                        for m in c.methods() {
                            walk::for_each_expr(&m.body.stmts, &mut |e| {
                                if matches!(e.kind, ExprKind::Lambda { .. }) {
                                    lambdas += 1;
                                }
                            });
                        }
                    }
                }
            },
        );
        assert!(lambdas > 0, "expected folded Lambda nodes with origin");
    }

    #[test]
    fn kotlin_target_exports_all_kotlin_fixtures_deterministically() {
        let framework = common::embedded();
        let scratch = dexrs_testkit::ScratchDir::new("dexrs-k1-kotlin-fixtures");
        let kotlin_fixtures: Vec<_> = dexrs_testkit::fixtures()
            .into_iter()
            .filter(|f| f.name.starts_with("kotlin-"))
            .collect();
        assert!(!kotlin_fixtures.is_empty(), "expected kotlin-* fixtures");

        let mut total_kt = 0usize;
        let mut total_java = 0usize;
        for fx in &kotlin_fixtures {
            let set = fx
                .name
                .strip_prefix("kotlin-")
                .unwrap()
                .split('.')
                .next()
                .unwrap();
            let is_r8o = fx.name.strip_suffix(".r8o").is_some();
            let is_r8s = fx.name.strip_suffix(".r8s").is_some();
            let libs = if is_r8o || is_r8s {
                Vec::new()
            } else {
                dexrs_testkit::kotlin_fixture_classpath(set).unwrap_or_default()
            };
            let artifact = common::open(&fx.path);
            let entries = common::entries(&artifact);
            let program = common::program(&entries, Some(framework));

            // Determinism on 1 vs 3 threads (`docs/KOTLIN.md` §10.4).
            let mut runs = Vec::new();
            for threads in [1usize, 3] {
                let opts = DecompileOptions {
                    target: OutputTarget::Kotlin,
                    kotlin_libraries: libs.clone(),
                    verify: Some(VerifyMode::Report),
                    threads,
                    ..DecompileOptions::default()
                };
                let pool = rayon::ThreadPoolBuilder::new()
                    .num_threads(threads)
                    .build()
                    .unwrap();
                let plan = pool.install(|| dexrs_decompile::plan(&program, &opts, &Hooks::none()));
                assert!(plan.kotlin().is_some());
                let dir = scratch.join(format!("{}.t{threads}", fx.name));
                let report = dexrs_decompile::export(&program, &plan, &dir, &opts, &Hooks::none());
                assert!(report.errors.is_empty(), "{}: {:?}", fx.name, report.errors);
                assert!(
                    report.kotlin.is_some(),
                    "{}: missing kotlin report",
                    fx.name
                );
                assert!(
                    report.verify.is_some(),
                    "{}: missing verify report",
                    fx.name
                );
                let json = report.to_json(false);
                let parsed = JsonValue::parse(&json).unwrap();
                assert!(parsed.get("kotlin").is_some());
                assert!(parsed.get("verify").is_some());
                runs.push((tree(&dir), json, report));
            }
            assert_eq!(
                runs[0].0, runs[1].0,
                "{}: files differ 1 vs 3 threads",
                fx.name
            );
            assert_eq!(
                runs[0].1, runs[1].1,
                "{}: report.json differs 1 vs 3 threads",
                fx.name
            );
            let kr = runs[0].2.kotlin.as_ref().unwrap();
            total_kt += kr.kotlin_units as usize;
            total_java += kr.java_units as usize;
            // `.r8s` has metadata stripped, so 0 candidate units (`docs/KOTLIN.md` §10.1).
            if is_r8s {
                assert_eq!(kr.candidates.units, 0, "{}: r8s had candidates", fx.name);
                assert_eq!(kr.kotlin_units, 0, "{}: r8s had Kotlin units", fx.name);
            }
            println!(
                "{:28} candidates={:3} (kt={:3}, java={:3}) files={:3}",
                fx.name,
                kr.candidates.units,
                kr.candidates.kotlin,
                kr.candidates.java,
                runs[0].0.len()
            );
        }
        assert!(total_kt > 0, "expected Kotlin units across fixtures");
        println!(
            "total across {} fixtures: kt_units={total_kt} java_units={total_java}",
            kotlin_fixtures.len()
        );
    }

    /// K4-7 / K4-8 fixture target on real `--kotlin-lib` exports with the final unit
    /// languages: the census rewrites at least 90% of the state machines
    /// (`machine.continuation` + `machine.suspend_lambda`) of each of `coroutines`,
    /// `coroutines.r8`, `coroutinesx` and `coroutinesx.r8`, and of all four together, with no
    /// machine excluded as a legitimate refusal; every unit is Kotlin (both builder rows apply,
    /// so no D3 refusal sends a facade to Java), and no printed `.kt` file names the raw
    /// machinery (`invokeSuspend`, the sentinel getter, `ContinuationImpl`, `SuspendLambda`).
    /// Exports `dex` with `--target kotlin` and the `--kotlin-lib` class path of `set`; the
    /// Kotlin report and every `.kt` file's text by relative path.
    fn export_kotlin(
        dex: &Path,
        set: &str,
        scratch: &dexrs_testkit::ScratchDir,
    ) -> (dexrs_decompile::KotlinReport, BTreeMap<PathBuf, String>) {
        let libs = dexrs_testkit::kotlin_fixture_classpath(set).unwrap_or_default();
        assert!(!libs.is_empty(), "{set}: no --kotlin-lib class path");
        let artifact = common::open(dex);
        let entries = common::entries(&artifact);
        let program = common::program(&entries, Some(common::embedded()));
        let opts = DecompileOptions {
            target: OutputTarget::Kotlin,
            kotlin_libraries: libs,
            verify: Some(VerifyMode::Report),
            threads: 3,
            ..DecompileOptions::default()
        };
        let plan = dexrs_decompile::plan(&program, &opts, &Hooks::none());
        let name = dex.file_name().unwrap().to_string_lossy().into_owned();
        let dir = scratch.join(&name);
        let report = dexrs_decompile::export(&program, &plan, &dir, &opts, &Hooks::none());
        assert!(report.errors.is_empty(), "{name}: {:?}", report.errors);
        let kr = report.kotlin.expect("kotlin report");
        let kt = tree(&dir)
            .into_iter()
            .filter(|(p, _)| p.extension().is_some_and(|e| e == "kt"))
            .map(|(p, b)| (p, String::from_utf8_lossy(&b).into_owned()))
            .collect();
        (kr, kt)
    }

    /// K4-8 builder rows on kotlinc output (`tests/data/k4_builders/Builders2.kt`, review
    /// fixup r2): a `suspendCancellableCoroutine` body with a try/catch (d8 restarts the
    /// continuation's debug alias in the catch block) folds; an anonymous object inside the
    /// builder lambda of an extension function prints its own parameter as itself and a
    /// capture of the receiver as `this@name`; every plan-accepted site folds.
    #[test]
    fn k4_builder_rows_fold_kotlinc_cases() {
        let scratch = dexrs_testkit::ScratchDir::new("dexrs-k4-builders");
        let dex =
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/data/k4_builders/builders.dex");
        let (kr, kt) = export_kotlin(&dex, "coroutinesx", &scratch);
        let text: String = kt.values().cloned().collect();
        let mut problems = Vec::new();
        if kr.java_units != 0 {
            problems.push(format!("Java units: {:?}", kr.fallbacks));
        }
        let folds = kr
            .passes
            .get("suspendCancellableCoroutine")
            .map_or(0, |l| l.rewrites);
        if folds != 3 {
            problems.push(format!(
                "suspendCancellableCoroutine rewrites {folds} (expected 3)"
            ));
        }
        for (reason, _) in &kr.fallbacks {
            if reason.contains("plan mismatch") {
                problems.push(format!("fallback {reason}"));
            }
        }
        for (_, code) in common::kotlin_code(&text) {
            for raw in [
                "CancellableContinuationImpl",
                "probeCoroutineSuspended",
                "getCOROUTINE_SUSPENDED",
                "intercepted(",
                "getResult()",
                "`this`",
            ] {
                if code.contains(raw) {
                    problems.push(format!("raw {raw}: {}", code.trim()));
                }
            }
        }
        for want in [
            "suspend fun trycc(): Int",
            "cont.cancel(e)",
            "suspend fun Int.extCc(tag: Int): Int",
            "(tag + this@extCc)",
            "suspend fun Service.await2(x: Int): Int",
            // k4p: an exact `Result.constructor-impl(v)` prints as `Result.success(v)`.
            "resumeWith(Result.success(java.lang.Integer.valueOf(value)))",
        ] {
            if !text.contains(want) {
                problems.push(format!("missing {want:?}"));
            }
        }
        assert!(problems.is_empty(), "\n  {}\n{text}", problems.join("\n  "));
    }

    /// Legalising the members of anonymous classes printed in place (K4 repair) must not
    /// bring back the d8 facade's `$$delegatedProperties` (of the local delegated property
    /// `observedLocal`) or print a file-level `init` block. The array's readers (the local
    /// delegate's accessors) drop to the listing tier; the round after that drop must be a
    /// whole one so the delegated-property cleanup sees the array unread and hides it with
    /// its `<clinit>` store (`finish::drops_read_synthetic_static`).
    #[test]
    fn kotlin_delegation_facade_keeps_delegated_properties_hidden() {
        let scratch = dexrs_testkit::ScratchDir::new("dexrs-k4-delegation");
        let name = "kotlin-delegation.dex";
        let dex = dexrs_testkit::fixtures_dir().join(name);
        let (_, kt) = export_kotlin(&dex, "delegation", &scratch);
        assert!(!kt.is_empty(), "{name}: no .kt output");
        for (path, text) in &kt {
            for (i, code) in common::kotlin_code(text) {
                assert!(
                    !code.contains("$$delegatedProperties") && !code.starts_with("init {"),
                    "{name}: {}:{}: {code}",
                    path.display(),
                    i + 1
                );
            }
        }
    }

    #[test]
    fn k4_fixture_census_rewrites_at_least_90_percent_of_machines() {
        let framework = common::embedded();
        let scratch = dexrs_testkit::ScratchDir::new("dexrs-k4-fixture-rate");
        let (mut all_cand, mut all_rew) = (0u64, 0u64);
        let mut problems = Vec::new();
        for (set, suffix, machines) in [
            ("coroutines", "", 17u64),
            ("coroutines", ".r8", 17),
            ("coroutinesx", "", 28),
            ("coroutinesx", ".r8", 28),
        ] {
            let name = format!("kotlin-{set}{suffix}.dex");
            let libs = dexrs_testkit::kotlin_fixture_classpath(set).unwrap_or_default();
            assert!(!libs.is_empty(), "{name}: no --kotlin-lib class path");
            let artifact = common::open(&dexrs_testkit::fixtures_dir().join(&name));
            let entries = common::entries(&artifact);
            let program = common::program(&entries, Some(framework));
            let opts = DecompileOptions {
                target: OutputTarget::Kotlin,
                kotlin_libraries: libs,
                verify: Some(VerifyMode::Report),
                threads: 3,
                ..DecompileOptions::default()
            };
            let plan = dexrs_decompile::plan(&program, &opts, &Hooks::none());
            let dir = scratch.join(&name);
            let report = dexrs_decompile::export(&program, &plan, &dir, &opts, &Hooks::none());
            assert!(report.errors.is_empty(), "{name}: {:?}", report.errors);
            let kr = report.kotlin.as_ref().expect("kotlin report");
            let row = |c: &str| {
                kr.census
                    .iter()
                    .find(|(k, _)| *k == c)
                    .map(|(_, r)| (r.candidate, r.rewritten))
                    .unwrap_or_default()
            };
            let (cc, rc) = row("machine.continuation");
            let (cl, rl) = row("machine.suspend_lambda");
            let (cand, rew) = (cc + cl, rc + rl);
            println!(
                "{name:28} machines={cand} rewritten={rew} kotlin_units={} java_units={}",
                kr.kotlin_units, kr.java_units
            );
            if cand != machines {
                problems.push(format!(
                    "{name}: {cand} machine candidates, expected {machines}"
                ));
            }
            if kr.java_units != 0 {
                problems.push(format!(
                    "{name}: {} Java units ({:?})",
                    kr.java_units, kr.fallbacks
                ));
            }
            if rew * 10 < cand * 9 {
                problems.push(format!("{name}: rewritten {rew}/{cand} < 90%"));
            }
            for (path, bytes) in tree(&dir) {
                if path.extension().is_none_or(|e| e != "kt") {
                    continue;
                }
                let text = String::from_utf8_lossy(&bytes);
                // A fallback comment quotes the Java form or the original IR; only code counts.
                for (i, code) in common::kotlin_code(&text) {
                    for raw in [
                        "invokeSuspend",
                        "getCOROUTINE_SUSPENDED",
                        "ContinuationImpl",
                        "SuspendLambda",
                        "probeCoroutineSuspended",
                        "getResult()",
                        "initCancellability",
                    ] {
                        if code.contains(raw) {
                            problems.push(format!(
                                "{name}: D3: {}:{} names {raw}",
                                path.display(),
                                i + 1
                            ));
                        }
                    }
                }
            }
            // Each builder row is logged under its own name, once per folded site
            // (`intrinsic` and `suspendCoroutine` in coroutines, `Service.await` in coroutinesx).
            let rewrites = |p: &str| kr.passes.get(p).map_or(0, |l| l.rewrites);
            let want: [(&str, u64); 3] = if set == "coroutines" {
                [
                    ("suspendCoroutineUninterceptedOrReturn", 1),
                    ("suspendCoroutine", 1),
                    ("suspendCancellableCoroutine", 0),
                ]
            } else {
                [
                    ("suspendCoroutineUninterceptedOrReturn", 0),
                    ("suspendCoroutine", 0),
                    ("suspendCancellableCoroutine", 1),
                ]
            };
            for (pass, n) in want {
                if rewrites(pass) != n {
                    problems.push(format!(
                        "{name}: pass {pass} rewrites {} (expected {n})",
                        rewrites(pass)
                    ));
                }
            }
            // A plan-accepted builder site always folds (no plan mismatch left).
            for (reason, _) in &kr.fallbacks {
                if reason.contains("plan mismatch") {
                    problems.push(format!("{name}: fallback {reason}"));
                }
            }
            for (pass, l) in &kr.passes {
                for reason in l.refusals.keys() {
                    if reason.contains("plan mismatch") {
                        problems.push(format!("{name}: {pass}: {reason}"));
                    }
                }
            }
            // `Service.await`'s callback resumes with its `Int` parameter, never with the
            // callback object (an in-place member's local sharing the extension receiver's id).
            if set == "coroutinesx" {
                let kt: String = tree(&dir)
                    .into_iter()
                    .filter(|(p, _)| p.extension().is_some_and(|e| e == "kt"))
                    .map(|(_, b)| String::from_utf8_lossy(&b).into_owned())
                    .collect();
                // k4p prints an exact `Result.constructor-impl(v)` as `Result.success(v)`.
                let resumes_value = [
                    "resumeWith(Result.`constructor-impl`(value))",
                    "resumeWith(Result.success(value))",
                    "resumeWith(Result.success(java.lang.Integer.valueOf(value)))",
                    "resumeWith(Result.success(i))",
                    "resumeWith(Result.success(java.lang.Integer.valueOf(i)))",
                ]
                .iter()
                .any(|want| kt.contains(want));
                if !resumes_value
                    || kt.contains("`constructor-impl`(this)")
                    || kt.contains("success(this)")
                {
                    problems.push(format!(
                        "{name}: await's callback does not resume with value"
                    ));
                }
            }
            all_cand += cand;
            all_rew += rew;
        }
        println!("overall machines={all_cand} rewritten={all_rew}");
        if all_rew * 10 < all_cand * 9 {
            problems.push(format!("overall: rewritten {all_rew}/{all_cand} < 90%"));
        }
        assert!(
            problems.is_empty(),
            "K4 fixture rate:\n  {}",
            problems.join("\n  ")
        );
    }

    #[test]
    fn pass_targets_filters_plugin_passes_by_unit_language() {
        static JAVA_TOPS: Mutex<BTreeSet<ClassId>> = Mutex::new(BTreeSet::new());
        static KOTLIN_TOPS: Mutex<BTreeSet<ClassId>> = Mutex::new(BTreeSet::new());

        struct JavaOnly;
        impl Pass for JavaOnly {
            fn name(&self) -> &'static str {
                "test-java-only"
            }
            fn run(&self, u: &mut UnitAst, _f: &UnitFacts<'_>, _fuel: &mut Fuel) -> bool {
                JAVA_TOPS.lock().unwrap().insert(u.top);
                false
            }
        }
        struct KotlinOnly;
        impl Pass for KotlinOnly {
            fn name(&self) -> &'static str {
                "test-kotlin-only"
            }
            fn run(&self, u: &mut UnitAst, _f: &UnitFacts<'_>, _fuel: &mut Fuel) -> bool {
                KOTLIN_TOPS.lock().unwrap().insert(u.top);
                false
            }
            fn targets(&self) -> &'static [IdiomTarget] {
                &[IdiomTarget::Kotlin]
            }
        }
        static J: JavaOnly = JavaOnly;
        static K: KotlinOnly = KotlinOnly;

        let mut hooks = Hooks::none();
        hooks.passes.push((&J, PassScope::Body));
        hooks.passes.push((&K, PassScope::Body));

        let framework = common::embedded();
        let path = dexrs_testkit::fixtures_dir().join("kotlin-basics.dex");
        let artifact = common::open(&path);
        let entries = common::entries(&artifact);
        let program = common::program(&entries, Some(framework));

        // Under `--target java`, only JavaOnly runs.
        JAVA_TOPS.lock().unwrap().clear();
        KOTLIN_TOPS.lock().unwrap().clear();
        let opts_java = DecompileOptions::default();
        let plan_java = dexrs_decompile::plan(&program, &opts_java, &hooks);
        for id in plan_java.unit_ids() {
            let _ = dexrs_decompile::decompile_unit(&program, &plan_java, id, &opts_java, &hooks)
                .unwrap();
        }
        assert!(!JAVA_TOPS.lock().unwrap().is_empty());
        assert!(KOTLIN_TOPS.lock().unwrap().is_empty());

        // Under `--target kotlin`, KotlinOnly visits Kotlin units and JavaOnly NEVER visits a
        // Kotlin unit (only Java-fallback units, if any).
        JAVA_TOPS.lock().unwrap().clear();
        KOTLIN_TOPS.lock().unwrap().clear();
        let opts_kt = DecompileOptions {
            target: OutputTarget::Kotlin,
            verify: Some(VerifyMode::Off),
            ..DecompileOptions::default()
        };
        let plan_kt = dexrs_decompile::plan(&program, &opts_kt, &hooks);
        let kp = plan_kt.kotlin().unwrap();
        let mut expected_kt = BTreeSet::new();
        let mut expected_java = BTreeSet::new();
        for id in plan_kt.unit_ids() {
            let top = plan_kt.unit(id).unwrap().top();
            if kp.is_kotlin_unit(id) {
                expected_kt.insert(top);
            } else {
                expected_java.insert(top);
            }
            let _ =
                dexrs_decompile::decompile_unit(&program, &plan_kt, id, &opts_kt, &hooks).unwrap();
        }
        let java_seen = JAVA_TOPS.lock().unwrap().clone();
        let kt_seen = KOTLIN_TOPS.lock().unwrap().clone();
        assert!(
            !kt_seen.is_empty(),
            "expected KotlinOnly to run on Kotlin units"
        );
        assert!(
            kt_seen.is_subset(&expected_kt),
            "KotlinOnly ran on non-Kotlin unit: {kt_seen:?} vs {expected_kt:?}"
        );
        assert!(
            java_seen.is_disjoint(&expected_kt),
            "JavaOnly ran on Kotlin unit(s): {:?}",
            java_seen.intersection(&expected_kt).collect::<Vec<_>>()
        );
        assert!(
            java_seen.is_subset(&expected_java),
            "JavaOnly saw unexpected units: {java_seen:?}"
        );
    }

    #[test]
    fn smart_naming_under_kotlin_respects_keywords_and_property_accessors() {
        static WHEN_PROPOSED: AtomicUsize = AtomicUsize::new(0);
        static SMART_PROPOSED: AtomicUsize = AtomicUsize::new(0);
        static ACCESSOR_METHODS: Mutex<Vec<MethodId>> = Mutex::new(Vec::new());

        struct KeywordAndValidLocals;
        impl LocalNameProvider for KeywordAndValidLocals {
            fn propose(
                &self,
                _program: &Program<'_>,
                _names: &dyn NameView,
                _ir: &MethodIr,
                decl: &LocalDecl,
            ) -> Option<Box<str>> {
                // Alternate between a Kotlin hard keyword ("when", must be refused) and a
                // bare Kotlin identifier ("smartVal", accepted when no stronger hint).
                if decl.values.first().is_some_and(|v| v.0 % 2 == 0) {
                    WHEN_PROPOSED.fetch_add(1, Ordering::Relaxed);
                    Some("when".into())
                } else {
                    SMART_PROPOSED.fetch_add(1, Ordering::Relaxed);
                    Some("smartVal".into())
                }
            }
        }
        struct RecordingAccessorNames;
        impl NameProvider for RecordingAccessorNames {
            fn class_base(&self, _p: &Program<'_>, _ty: TypeId) -> Option<Box<str>> {
                None
            }
            fn field_base(
                &self,
                _p: &Program<'_>,
                _n: &dyn NameView,
                _f: FieldId,
            ) -> Option<Box<str>> {
                None
            }
            fn accessor(&self, _p: &Program<'_>, m: MethodId, _ir: &MethodIr) -> Option<Accessor> {
                ACCESSOR_METHODS.lock().unwrap().push(m);
                None
            }
        }
        static LOCALS: KeywordAndValidLocals = KeywordAndValidLocals;
        static NAMES: RecordingAccessorNames = RecordingAccessorNames;

        let mut hooks = Hooks::none();
        hooks.locals = Some(&LOCALS);
        hooks.names = Some(&NAMES);

        WHEN_PROPOSED.store(0, Ordering::Relaxed);
        SMART_PROPOSED.store(0, Ordering::Relaxed);
        ACCESSOR_METHODS.lock().unwrap().clear();

        let framework = common::embedded();
        let path = dexrs_testkit::fixtures_dir().join("kotlin-classes.dex");
        let artifact = common::open(&path);
        let entries = common::entries(&artifact);
        let program = common::program(&entries, Some(framework));
        // Enable `rename_short: true` so the accessor naming path actually runs.
        let opts = DecompileOptions {
            target: OutputTarget::Kotlin,
            rename_short: true,
            verify: Some(VerifyMode::Off),
            ..DecompileOptions::default()
        };
        let plan = dexrs_decompile::plan(&program, &opts, &hooks);
        let planned = plan
            .kotlin()
            .unwrap()
            .as_any()
            .downcast_ref::<KotlinPlanned>()
            .unwrap();
        let queried = ACCESSOR_METHODS.lock().unwrap().clone();
        for m in &queried {
            let is_prop = planned.program.decl_of_method(*m).is_some_and(|d| {
                matches!(
                    d.kind,
                    MemberDeclKind::Getter(_)
                        | MemberDeclKind::Setter(_)
                        | MemberDeclKind::Annotations(_)
                        | MemberDeclKind::Delegate(_)
                )
            });
            assert!(
                !is_prop,
                "KmProperty accessor {} was passed to NameProvider::accessor under --target kotlin",
                program.symbols().method_descriptor(*m)
            );
        }

        let mut saw_kotlin = false;
        let mut accepted_smart_val = 0usize;
        for id in plan.unit_ids() {
            if !planned.units.is_kotlin_unit(id) {
                continue;
            }
            saw_kotlin = true;
            let out = dexrs_decompile::decompile_unit(&program, &plan, id, &opts, &hooks).unwrap();
            for c in &out.ast.classes {
                for m in c.methods() {
                    for d in &m.body.locals {
                        // A hard keyword proposal ("when") must never be accepted under Kotlin.
                        if let Some(NameHint::Proposed(p)) = &d.name_hint {
                            assert_ne!(&**p, "when", "hard keyword proposal accepted in Kotlin");
                            if &**p == "smartVal" {
                                accepted_smart_val += 1;
                            }
                        }
                    }
                }
            }
        }
        assert!(
            saw_kotlin,
            "expected at least one Kotlin unit in kotlin-classes.dex"
        );
        assert!(
            WHEN_PROPOSED.load(Ordering::Relaxed) > 0,
            "propose() was never called with \"when\""
        );
        assert!(
            SMART_PROPOSED.load(Ordering::Relaxed) > 0,
            "propose() was never called with \"smartVal\""
        );
        assert!(
            accepted_smart_val > 0,
            "expected at least one local to accept NameHint::Proposed(\"smartVal\")"
        );

        // Also check determinism (1 vs 3 threads) with plugins enabled (`docs/KOTLIN.md` §10.4).
        let scratch = dexrs_testkit::ScratchDir::new("dexrs-k1-plugin-det");
        let mut runs = Vec::new();
        for threads in [1usize, 3] {
            let dir = scratch.join(format!("t{threads}"));
            let o = DecompileOptions {
                target: OutputTarget::Kotlin,
                rename_short: true,
                verify: Some(VerifyMode::Report),
                threads,
                ..DecompileOptions::default()
            };
            let pl = dexrs_decompile::plan(&program, &o, &hooks);
            let rep = dexrs_decompile::export(&program, &pl, &dir, &o, &hooks);
            assert!(rep.errors.is_empty(), "{:?}", rep.errors);
            runs.push((tree(&dir), rep.to_json(false)));
        }
        assert_eq!(
            runs[0].0, runs[1].0,
            "files differ 1 vs 3 threads with hooks"
        );
        assert_eq!(
            runs[0].1, runs[1].1,
            "report differs 1 vs 3 threads with hooks"
        );
    }

    #[test]
    fn verify_unit_and_enforce_mode_behaviour() {
        let framework = common::embedded();
        let path = dexrs_testkit::fixtures_dir().join("kotlin-basics.dex");
        let artifact = common::open(&path);
        let entries = common::entries(&artifact);
        let program = common::program(&entries, Some(framework));

        // 1. Default `--target kotlin` runs `VerifyMode::Enforce`, emits `verify` in report,
        //    and verifies `kotlin-basics.dex` cleanly with zero `dex-rs: not verified:` markers.
        let scratch = dexrs_testkit::ScratchDir::new("dexrs-v2-enforce");
        let opts = DecompileOptions {
            target: OutputTarget::Kotlin,
            verify: None, // default = Enforce for Kotlin
            threads: 3,
            ..DecompileOptions::default()
        };
        let plan = dexrs_decompile::plan(&program, &opts, &Hooks::none());
        let report =
            dexrs_decompile::export(&program, &plan, scratch.path(), &opts, &Hooks::none());
        assert!(report.errors.is_empty(), "{:?}", report.errors);
        let vr = report
            .verify
            .as_ref()
            .expect("Enforce must populate report.verify");
        let vjson = vr.to_json().to_string();
        assert!(
            vjson.contains("\"kotlin\"") && vjson.contains("\"rejected\":0"),
            "expected Kotlin verification counts in report.verify: {vjson}"
        );
        let files = tree(scratch.path());
        let saw_marker = files.iter().any(|(p, bytes)| {
            p.extension().is_some_and(|e| e == "kt")
                && String::from_utf8_lossy(bytes).contains("dex-rs: not verified:")
        });
        assert!(
            !saw_marker,
            "expected VerifyMode::Enforce to verify kotlin-basics.dex without `dex-rs: not verified:` markers"
        );

        // 2. Unit-level check of `verify_unit` classification:
        //    printed tier 1/2 -> Printed, printed tier 3/4 -> omitted, inline anonymous class
        //    (class.hidden = Some(Anonymous), placed via New { body: Some }) -> Printed for tier 1
        //    and omitted for tier 3, hidden accessor -> Absorbed, hidden d8 lambda class ->
        //    Absorbed, hidden bridge -> Regenerated.
        let methods_with_code: Vec<(ClassId, MethodId)> = program
            .classes()
            .flat_map(|c| {
                c.methods
                    .iter()
                    .filter(|m| m.code.is_some())
                    .map(move |m| (c.id, m.id))
            })
            .collect();
        assert!(
            methods_with_code.len() >= 8,
            "need at least 8 methods with code"
        );
        let top_cls = methods_with_code[0].0;
        let anon_cls = ClassId(10_000);
        let lam_cls = ClassId(10_001);

        let m_t1 = methods_with_code[0].1;
        let m_t2 = methods_with_code[1].1;
        let m_t3 = methods_with_code[2].1;
        let m_t4 = methods_with_code[3].1;
        let m_acc = methods_with_code[4].1;
        let m_brg = methods_with_code[5].1;
        let m_anon_t1 = methods_with_code[6].1;
        let m_anon_t3 = methods_with_code[7].1;
        let m_lam = methods_with_code.get(8).map_or(m_anon_t3, |x| x.1);

        let make_m = |id: MethodId, tier: Tier, hidden: Option<HiddenReason>| {
            let mut m = dexrs_ast::MethodAst::new(
                id,
                dexrs_ast::MethodKind::Instance,
                dexrs_model::AccessFlags::PUBLIC,
                JType::VOID,
            );
            m.tier = tier;
            m.hidden = hidden;
            m
        };
        let mut top = dexrs_ast::ClassAst::new(
            top_cls,
            program.get_class_by_id(top_cls).unwrap().ty,
            dexrs_model::AccessFlags::PUBLIC,
        );
        let mut t1_ast = make_m(m_t1, Tier::Expression, None);
        // Place `anon_cls` inside `m_t1`'s body so `printed_classes` includes it.
        t1_ast.body.stmts.push(Stmt::Expr(Expr::synth(
            ExprKind::New {
                outer: None,
                ty: JType::class(top.ty),
                ctor: None,
                args: vec![],
                body: Some(anon_cls),
            },
            JType::class(top.ty),
        )));
        top.members = vec![
            MemberAst::Method(t1_ast),
            MemberAst::Method(make_m(m_t2, Tier::Statement, None)),
            MemberAst::Method(make_m(m_t3, Tier::Listing, None)),
            MemberAst::Method(make_m(m_t4, Tier::Bytecode, None)),
            MemberAst::Method(make_m(
                m_acc,
                Tier::Expression,
                Some(HiddenReason::new(HideKind::Accessor)),
            )),
            MemberAst::Method(make_m(
                m_brg,
                Tier::Expression,
                Some(HiddenReason::new(HideKind::Bridge)),
            )),
        ];

        let mut anon = dexrs_ast::ClassAst::new(anon_cls, top.ty, dexrs_model::AccessFlags::PUBLIC);
        anon.hidden = Some(HiddenReason::absorbed(
            HideKind::Anonymous,
            MemberKey::Method(m_t1),
        ));
        anon.members = vec![
            MemberAst::Method(make_m(m_anon_t1, Tier::Expression, None)),
            MemberAst::Method(make_m(m_anon_t3, Tier::Listing, None)),
        ];

        let mut lam = dexrs_ast::ClassAst::new(lam_cls, top.ty, dexrs_model::AccessFlags::PUBLIC);
        lam.hidden = Some(HiddenReason::absorbed(
            HideKind::Lambda,
            MemberKey::Method(m_t1),
        ));
        if m_lam != m_anon_t3 {
            lam.members = vec![MemberAst::Method(make_m(m_lam, Tier::Expression, None))];
        }

        let unit = UnitAst::new(top_cls, vec![top, anon, lam]);
        let passes = BTreeMap::new();
        let no_ref = |_m: MethodId| None;
        let verdicts = verify_unit(&VerifyInput {
            program: &program,
            unit: &unit,
            target: IdiomTarget::Kotlin,
            reference: &no_ref,
            passes: &passes,
            budget: 1_000_000,
            kotlin: None,
            aliases: None,
        });
        assert_eq!(
            verdicts.get(m_t1).unwrap().checked,
            Checked::Printed(Tier::Expression)
        );
        assert_eq!(
            verdicts.get(m_t2).unwrap().checked,
            Checked::Printed(Tier::Statement)
        );
        assert!(
            verdicts.get(m_t3).is_none(),
            "tier 3 stub must not be verified"
        );
        assert!(
            verdicts.get(m_t4).is_none(),
            "tier 4 stub must not be verified"
        );
        assert_eq!(verdicts.get(m_acc).unwrap().checked, Checked::Absorbed);
        assert_eq!(verdicts.get(m_brg).unwrap().checked, Checked::Regenerated);
        assert_eq!(
            verdicts.get(m_anon_t1).unwrap().checked,
            Checked::Printed(Tier::Expression),
            "placed anonymous class tier 1 method must be Checked::Printed"
        );
        assert!(
            verdicts.get(m_anon_t3).is_none(),
            "placed anonymous class tier 3 stub must not be verified"
        );
        if m_lam != m_anon_t3 {
            assert_eq!(
                verdicts.get(m_lam).unwrap().checked,
                Checked::Absorbed,
                "hidden d8 lambda class method must be Checked::Absorbed"
            );
        }
    }

    #[test]
    fn inherited_kotlin_method_call_preserves_notnull_nullability() {
        // In `kotlin-classes.dex`, `Bike` extends `Vehicle` without overriding `getLog(): String`.
        // `ClassesKt.useAll()` invokes `Lfx/kotlin/classes/Bike;->getLog()Ljava/lang/String;`.
        // Resolving the inherited reference in `SignaturesBuilder::kotlin_methods` must give
        // `NotNull` for that call's return slot.
        let framework = common::embedded();
        let path = dexrs_testkit::fixtures_dir().join("kotlin-classes.dex");
        let artifact = common::open(&path);
        let entries = common::entries(&artifact);
        let program = common::program(&entries, Some(framework));
        let s = program.symbols();
        let bike_get_log = s
            .lookup_method_desc("Lfx/kotlin/classes/Bike;->getLog()Ljava/lang/String;")
            .expect("Bike->getLog() ref in kotlin-classes.dex");
        let use_all = s
            .lookup_method_desc("Lfx/kotlin/classes/ClassesKt;->useAll()Ljava/lang/String;")
            .expect("ClassesKt->useAll() in kotlin-classes.dex");

        let opts = DecompileOptions {
            target: OutputTarget::Kotlin,
            verify: Some(VerifyMode::Off),
            ..DecompileOptions::default()
        };
        let plan = dexrs_decompile::plan(&program, &opts, &Hooks::none());
        let planned = plan
            .kotlin()
            .unwrap()
            .as_any()
            .downcast_ref::<KotlinPlanned>()
            .unwrap();
        // Direct lookup returns None because `getLog` is declared on `Vehicle`, not `Bike`.
        assert!(
            planned
                .program
                .kotlin_decl(&program, bike_get_log)
                .is_none()
        );

        // Decompiling `ClassesKt` must succeed cleanly and infer NotNull on the inherited call.
        let top_cid = program
            .class_id(s.lookup_type("Lfx/kotlin/classes/ClassesKt;").unwrap())
            .unwrap();
        let uid = plan.unit_of(top_cid).unwrap();
        let out =
            dexrs_decompile::decompile_unit(&program, &plan, uid, &opts, &Hooks::none()).unwrap();
        // Also verify directly through `UnitSignatures` + `dexrs_types::infer` using the same
        // resolution rule that `driver.rs` wires into `SignaturesBuilder`.
        let ir = dexrs_lift::lift_method(&program, use_all, &mut Fuel::new(opts.budgets.lift))
            .expect("lift useAll");
        let mut b = dexrs_types::UnitSignatures::builder(&program);
        b.add_method(use_all);
        b.add_ir(&ir);
        let kp = &planned.program;
        b.kotlin_methods(&|m| {
            kp.kotlin_decl(&program, m).or_else(|| {
                [
                    dexrs_model::InvokeKind::Virtual,
                    dexrs_model::InvokeKind::Interface,
                    dexrs_model::InvokeKind::Static,
                ]
                .into_iter()
                .find_map(|k| {
                    let (cid, idx) = program.resolve_method_def(m, k)?;
                    let def_id = program.get_class_by_id(cid)?.methods.get(idx)?.id;
                    (def_id != m)
                        .then(|| kp.kotlin_decl(&program, def_id))
                        .flatten()
                })
            })
        });
        let sigs = b.finish_charged(&mut Fuel::new(opts.budgets.signatures));
        let kdecl = sigs
            .kotlin_method(bike_get_log)
            .expect("inherited Bike->getLog() must resolve to Vehicle->getLog() KotlinDecl");
        assert_eq!(kdecl.ret.nullability, dexrs_types::Nullability::NotNull);
        assert!(!kdecl.ret.flexible);
        assert!(out.text.contains("fun useAll"));
    }

    /// Every body of a Kotlin unit gets a statement Kotlin cannot print, so each method falls
    /// back while the Java pipeline still prints it: the comment shows that Java text
    /// (`docs/KOTLIN.md` §6.1), and the method still counts as failed.
    #[test]
    fn a_failed_kotlin_method_shows_its_java_form() {
        struct Break;
        impl Pass for Break {
            fn name(&self) -> &'static str {
                "test-break-kotlin"
            }
            fn run(&self, u: &mut UnitAst, _f: &UnitFacts<'_>, _fuel: &mut Fuel) -> bool {
                let mut changed = false;
                for m in u.classes.iter_mut().flat_map(|c| &mut c.members) {
                    let MemberAst::Method(m) = m else { continue };
                    let raw = |s: &Stmt| matches!(s, Stmt::Monitor { .. });
                    if m.has_no_body() || m.tier >= Tier::Listing || m.body.stmts.iter().any(raw) {
                        continue;
                    }
                    let at =
                        usize::from(matches!(m.body.stmts.first(), Some(Stmt::CtorCall { .. })));
                    let obj = Expr::lit(dexrs_ast::Literal::Null, JType::Null);
                    let monitor = Stmt::Monitor { enter: true, obj };
                    m.body.stmts.insert(at, monitor);
                    changed = true;
                }
                changed
            }
            fn targets(&self) -> &'static [IdiomTarget] {
                &[IdiomTarget::Kotlin]
            }
        }
        static BREAK: Break = Break;
        const LABEL: &str = " * dex-rs: Java form of this method";

        let artifact = common::open(&dexrs_testkit::fixtures_dir().join("kotlin-classes.dex"));
        let entries = common::entries(&artifact);
        let program = common::program(&entries, Some(common::embedded()));
        let mut hooks = Hooks::none();
        hooks.passes.push((&BREAK, PassScope::Body));
        let print = |target: OutputTarget| {
            let opts = DecompileOptions {
                target,
                ..DecompileOptions::default()
            };
            let plan = dexrs_decompile::plan(&program, &opts, &hooks);
            let unit = |id| dexrs_decompile::decompile_unit(&program, &plan, id, &opts, &hooks);
            plan.unit_ids()
                .map(|id| unit(id).unwrap())
                .collect::<Vec<_>>()
        };
        let java: BTreeSet<String> = print(OutputTarget::Java)
            .iter()
            .flat_map(|u| u.text.lines().map(|l| l.trim().to_owned()))
            .collect();
        let (mut methods, mut constructors) = (0, 0);
        for u in print(OutputTarget::Kotlin) {
            let failed = u.methods.iter().filter(|m| m.tier >= Tier::Listing);
            assert!(failed.clone().all(|m| !m.reasons.is_empty()));
            let mut lines = u.text.lines();
            let mut shown = 0;
            while let Some(l) = lines.next() {
                if !l.trim_start().starts_with(LABEL.trim_start()) {
                    continue;
                }
                shown += 1;
                for l in lines.by_ref().take_while(|l| l.trim() != "*/") {
                    let l = l.trim_start().trim_start_matches('*').trim();
                    let l = l.replace("/ *", "/*").replace("* /", "*/");
                    assert!(java.contains(&l), "not in the Java output: {l}");
                }
                let end = lines.next().unwrap_or_default().trim();
                assert!(
                    end.starts_with("throw UnsupportedOperationException(\"dex-rs: ")
                        || end == "if (true) {",
                    "{end}"
                );
            }
            assert!(shown <= failed.count());
            methods += shown;
            constructors += u.text.matches(") : super(").count();
        }
        assert!(methods > 20 && constructors > 0, "{methods} {constructors}");
    }
}
