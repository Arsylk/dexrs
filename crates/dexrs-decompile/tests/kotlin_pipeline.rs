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
                            JavaFold::EnumConstant { .. } => {}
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
        //    and stamps `dex-rs: not verified:` onto printed tier 1-2 methods.
        let scratch = dexrs_testkit::ScratchDir::new("dexrs-k1-enforce");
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
        assert!(
            report.verify.is_some(),
            "Enforce must populate report.verify"
        );
        let files = tree(scratch.path());
        let saw_marker = files.iter().any(|(p, bytes)| {
            p.extension().is_some_and(|e| e == "kt")
                && String::from_utf8_lossy(bytes).contains("dex-rs: not verified:")
        });
        assert!(
            saw_marker,
            "expected VerifyMode::Enforce to emit `dex-rs: not verified:` in exported .kt files"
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
}
