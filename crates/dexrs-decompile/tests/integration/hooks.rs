//! The hooks through the driver (`docs/PLUGINS.md` §3.2-§3.4, §4.1-§4.3, §7; ROADMAP plugin
//! stage 1):
//!
//! - a test-only IR stage that replaces every `const-string` with a `Text` constant of the
//!   same content exports every Java fixture set and variant with `.java` and `.java.map`
//!   byte-identical to [`Hooks::none`], and `report.json` without timings identical outside
//!   the stage's section and the plugin entries; every cleaned IR passes `verify_with`; the
//!   same export with `keep_stage_irs` 1 (every cleaned IR but one recomputed by `ir_of`) is
//!   byte-identical to the one with 0;
//! - a plan used with hooks whose plugins, options, pipelines or helper identity differ makes
//!   `decompile_unit` and `decompile_units` return `HooksMismatch` and `export` write no
//!   file;
//! - a test-only stage whose `clean` returns `Fatal` on one method makes
//!   `plan.stage().fatal()` report it, `decompile_unit` return `DecompileError::Stage` and
//!   `export` write no file;
//! - a test-only `Body` pass and a test-only `Class` pass registered through `Hooks::passes`
//!   run in the whole-unit and incremental rounds as §4.2 says; a pass named like a known
//!   row, a second stage and a second name provider are refused by `HookSet::finish`;
//! - numbering asked for by `Hooks::number_duplicates` reaches the printer;
//! - a cleaned IR the plan did not keep is recomputed on the plan's budgets, whatever the
//!   caller's options say, and `ir_of` refuses to recompute it with other hooks;
//! - a stage whose rerun meets a JVM helper failure stops the plan (a rerun the plan makes)
//!   or the unit and the export from that unit on (a rerun a unit makes), and a fatal
//!   failure stops the stage after its chunk;
//! - a cleaned IR that fails `verify_with` is refused as `verify`, without its folds;
//! - the references a cleaned IR adds (`docs/DEOBF.md` §1.4) move a synthetic class out of
//!   the unit it joined, and the types of the members it adds count for the obscured-root
//!   rule as an instruction's do;
//! - a `Text` constant the stage folds is a loaded string for `--rename-short`
//!   (`docs/PLUGINS.md` §6.2), whether or not the plan keeps the IR that loads it;
//! - an export with a stage does not depend on the thread count.

use super::common;

#[allow(
    clippy::print_stdout,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    reason = "test output and failures are the test's"
)]
mod tests {
    use std::any::Any;
    use std::collections::BTreeMap;
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

    use dexrs_ast::{MemberAst, UnitAst};
    use dexrs_decompile::{
        DecompileError, DecompileOptions, ExportReport, Hooks, LiftFailure, REPORT_FILE, StageRun,
        ir_of, stage_records,
    };
    use dexrs_idioms::{Pass, Plan, RefKey, StagePlan, UnitFacts};
    use dexrs_ir::{ConstValue, Fuel, InvokeTarget, MethodIr, Op, TextId};
    use dexrs_model::{ClassId, CodeUnit, MethodId, Program};
    use dexrs_plugin::json::JsonValue;
    use dexrs_plugin::{
        ClassScan, FoldKind, FoldRecord, FoldRoot, HookError, HookKind, HookSet, IrStage,
        JdkFailure, JdkIdentity, JdkOracle, JdkReply, JdkRequest, MethodDeobf, MethodOutcome,
        NameProvider, NameView, OptionKind, OptionSpec, PassScope, PipelineHost, PipelineMatcher,
        PipelineSpec, Plugin, PluginOptions, PluginValue, StageCx, StageFacts, StageMethod,
        StageOutcome, StageReport,
    };

    use super::common;

    /// The stage's facts: none.
    struct NoFacts;

    impl StageFacts for NoFacts {
        fn as_any(&self) -> &dyn Any {
            self
        }
    }

    /// The test-only stage of the acceptance: every `const-string` becomes a `Text`
    /// constant of the same UTF-16 content; a method without one is `Unchanged`.
    struct TextStage;

    impl IrStage for TextStage {
        fn scan(&self, _: &Program<'_>, _: ClassId, _: &StageCx<'_>, _: &mut Fuel) -> ClassScan {
            ClassScan(Box::new(()))
        }

        fn merge(
            &self,
            _: &Program<'_>,
            scans: Vec<ClassScan>,
            _: &StageCx<'_>,
            _: &mut Fuel,
        ) -> Box<dyn StageFacts> {
            assert!(scans.iter().all(|s| s.0.downcast_ref::<()>().is_some()));
            Box::new(NoFacts)
        }

        fn clean(
            &self,
            program: &Program<'_>,
            facts: &dyn StageFacts,
            ir: &MethodIr,
            _: &StageCx<'_>,
            fuel: &mut Fuel,
        ) -> StageOutcome {
            assert!(facts.as_any().downcast_ref::<NoFacts>().is_some());
            let mut out = ir.clone();
            let mut changed = false;
            for i in 0..out.insts.len() {
                if fuel.consume(1).is_err() {
                    return StageOutcome::Refused {
                        reason: "budget",
                        record: MethodDeobf::default(),
                    };
                }
                let Op::Const {
                    dst,
                    value: ConstValue::String(_),
                } = out.insts[i].op
                else {
                    continue;
                };
                let Some(units) = ir.const_string(program.symbols(), dst) else {
                    continue;
                };
                let id = TextId(u32::try_from(out.texts.len()).unwrap());
                out.texts.push(units.into_owned().into_boxed_slice());
                out.insts[i].op = Op::Const {
                    dst,
                    value: ConstValue::Text(id),
                };
                changed = true;
            }
            if changed {
                StageOutcome::Cleaned {
                    ir: out,
                    record: MethodDeobf::default(),
                }
            } else {
                StageOutcome::Unchanged {
                    record: MethodDeobf::default(),
                }
            }
        }

        fn notes(&self, _: &MethodDeobf, _: &PluginOptions) -> Vec<Box<str>> {
            Vec::new()
        }

        fn report(
            &self,
            _: &Program<'_>,
            _: &dyn StageFacts,
            methods: &[(MethodId, StageMethod<'_>)],
            _: &StageCx<'_>,
        ) -> StageReport {
            let cleaned = methods
                .iter()
                .filter(|(_, m)| m.outcome.name() == "cleaned")
                .count();
            let mut r = StageReport::new();
            r.set("cleaned", JsonValue::int(i64::try_from(cleaned).unwrap()));
            r.set(
                "methods",
                JsonValue::int(i64::try_from(methods.len()).unwrap()),
            );
            r
        }
    }

    static TEXT_STAGE: TextStage = TextStage;

    /// [`TextStage`] with one comment line for every method it cleans.
    struct NoteStage;

    const NOTE: &str = "dex-rs deobf: test note";

    impl IrStage for NoteStage {
        fn scan(&self, p: &Program<'_>, c: ClassId, cx: &StageCx<'_>, f: &mut Fuel) -> ClassScan {
            TEXT_STAGE.scan(p, c, cx, f)
        }

        fn merge(
            &self,
            p: &Program<'_>,
            scans: Vec<ClassScan>,
            cx: &StageCx<'_>,
            f: &mut Fuel,
        ) -> Box<dyn StageFacts> {
            TEXT_STAGE.merge(p, scans, cx, f)
        }

        fn clean(
            &self,
            p: &Program<'_>,
            facts: &dyn StageFacts,
            ir: &MethodIr,
            cx: &StageCx<'_>,
            f: &mut Fuel,
        ) -> StageOutcome {
            TEXT_STAGE.clean(p, facts, ir, cx, f)
        }

        fn notes(&self, _: &MethodDeobf, _: &PluginOptions) -> Vec<Box<str>> {
            vec![NOTE.into()]
        }

        fn report(
            &self,
            p: &Program<'_>,
            facts: &dyn StageFacts,
            methods: &[(MethodId, StageMethod<'_>)],
            cx: &StageCx<'_>,
        ) -> StageReport {
            TEXT_STAGE.report(p, facts, methods, cx)
        }
    }

    static NOTE_STAGE: NoteStage = NoteStage;

    /// The hooks of [`TextStage`] alone.
    fn text_hooks() -> Hooks<'static> {
        Hooks {
            stage: Some(&TEXT_STAGE),
            ..Hooks::none()
        }
    }

    /// Every file under `dir` but the report, by relative path, with its bytes.
    fn tree(dir: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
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

    /// Asserts that two exported trees hold the same files with the same bytes.
    fn same_tree(name: &str, what: &str, a: &Path, b: &Path) -> usize {
        let (ta, tb) = (tree(a), tree(b));
        assert_eq!(
            ta.keys().collect::<Vec<_>>(),
            tb.keys().collect::<Vec<_>>(),
            "{name}: {what}: the file lists differ"
        );
        for (p, bytes) in &ta {
            assert!(
                &tb[p] == bytes,
                "{name}: {what}: {} differs:\n--- first\n{}\n--- second\n{}",
                p.display(),
                String::from_utf8_lossy(bytes),
                String::from_utf8_lossy(&tb[p])
            );
        }
        ta.len()
    }

    /// The Java fixture DEX files: every set in every variant.
    fn java_fixtures() -> Vec<String> {
        let mut out = Vec::new();
        for set in dexrs_testkit::java_fixture_sets() {
            for suffix in ["", ".release", ".r8"] {
                let name = format!("java-{set}{suffix}.dex");
                if dexrs_testkit::fixtures_dir().join(&name).exists() {
                    out.push(name);
                }
            }
        }
        out
    }

    #[test]
    fn a_text_stage_changes_no_java_export() {
        let framework = common::class_set().unwrap_or_else(|| common::embedded());
        let scratch = dexrs_testkit::ScratchDir::new("dexrs-hooks-text");
        let fixtures = java_fixtures();
        assert!(!fixtures.is_empty(), "no Java fixture");
        let (mut files, mut cleaned, mut recomputed) = (0usize, 0usize, 0usize);
        for name in &fixtures {
            let path = dexrs_testkit::fixtures_dir().join(name);
            let artifact = common::open(&path);
            let entries = common::entries(&artifact);
            let program = common::program(&entries, Some(framework));
            let opts = DecompileOptions::default();
            // Phase 3: no hooks.
            let none = Hooks::none();
            let plan = dexrs_decompile::plan(&program, &opts, &none);
            assert!(plan.stage().is_none(), "{name}: no hooks, no record");
            let dir_none = scratch.join("none").join(name);
            let r_none = dexrs_decompile::export(&program, &plan, &dir_none, &opts, &none);
            assert!(r_none.errors.is_empty(), "{name}: {:?}", r_none.errors);
            // The stage, every cleaned IR kept.
            let hooks = text_hooks();
            let plan = dexrs_decompile::plan(&program, &opts, &hooks);
            let run = StageRun::of(&plan).expect("the plan records the run");
            assert!(run.ran());
            assert_eq!(run.verify_failures().count(), 0, "{name}");
            assert!(plan.stage().unwrap().fatal().is_none());
            let records: Vec<MethodId> = stage_records(&plan).map(|(m, _)| m).collect();
            cleaned += records.len();
            for &m in &records {
                assert!(run.cleaned(m));
                assert_eq!(
                    run.outcome(m).map(dexrs_plugin::MethodOutcome::name),
                    Some("cleaned")
                );
                let ir = ir_of(&program, Some(run), &opts, &hooks, m)
                    .unwrap()
                    .unwrap();
                assert!(!ir.texts.is_empty(), "{name}: {m}");
                dexrs_ir::verify_with(&ir, program.symbols())
                    .unwrap_or_else(|e| panic!("{name}: {m}: {e}"));
            }
            let dir_text = scratch.join("text").join(name);
            let mut r_text = dexrs_decompile::export(&program, &plan, &dir_text, &opts, &hooks);
            assert!(r_text.errors.is_empty(), "{name}: {:?}", r_text.errors);
            assert!(r_text.stage.is_some() && r_text.hooks.is_some());
            let text_json = r_text.to_json(false);
            assert!(text_json.contains("\"stage\": {"), "{text_json}");
            // The same run keeping one cleaned IR: `ir_of` recomputes every other one.
            let keep_one = DecompileOptions {
                keep_stage_irs: 1,
                ..DecompileOptions::default()
            };
            let plan1 = dexrs_decompile::plan(&program, &keep_one, &hooks);
            let kept = records
                .iter()
                .filter(|&&m| plan1.stage().unwrap().kept_ir(m).is_some())
                .count();
            assert_eq!(kept, records.len().min(1), "{name}");
            recomputed += records.len() - kept;
            let dir_keep = scratch.join("keep1").join(name);
            let r_keep = dexrs_decompile::export(&program, &plan1, &dir_keep, &keep_one, &hooks);
            assert!(r_keep.errors.is_empty(), "{name}: {:?}", r_keep.errors);
            files += same_tree(name, "none vs text stage", &dir_none, &dir_text);
            same_tree(name, "keep 0 vs keep 1", &dir_text, &dir_keep);
            assert_eq!(text_json, r_keep.to_json(false), "{name}: keep 0 vs keep 1");
            // report.json without timings, the stage's section and the plugin entries.
            r_text.stage = None;
            r_text.hooks = None;
            assert_eq!(
                r_none.to_json(false),
                r_text.to_json(false),
                "{name}: report.json"
            );
            // Every method the stage ran on reports its outcome; none without the stage.
            assert!(r_none.methods().all(|m| m.deobf.is_none()));
            for m in r_text.methods().filter(|m| records.contains(&m.method)) {
                assert_eq!(m.deobf.as_deref(), Some("cleaned"), "{}", m.name);
            }
        }
        println!(
            "text stage: {} fixtures, {files} files identical, {cleaned} methods cleaned, \
             {recomputed} recomputed by ir_of with keep_stage_irs 1",
            fixtures.len()
        );
        assert!(cleaned > 100, "{cleaned}");
    }

    /// The notes `IrStage::notes` renders for a cleaned method reach `MethodAst::notes` and
    /// print before the declaration of a method printed from its cleaned IR (tier 1 or 2);
    /// the stage's report is `report.json`'s stage section, before the timings.
    #[test]
    fn stage_notes_and_report_reach_the_output() {
        let scratch = dexrs_testkit::ScratchDir::new("dexrs-hooks-notes");
        with_fixture("java-strings.dex", |program| {
            let opts = DecompileOptions::default();
            let hooks = Hooks {
                stage: Some(&NOTE_STAGE),
                ..Hooks::none()
            };
            let plan = dexrs_decompile::plan(program, &opts, &hooks);
            let stage = plan.stage().unwrap();
            let cleaned: Vec<MethodId> = stage_records(&plan).map(|(m, _)| m).collect();
            assert!(!cleaned.is_empty());
            for &m in &cleaned {
                assert_eq!(stage.notes(m), [Box::<str>::from(NOTE)]);
            }
            // A const-string adds no reference.
            assert!(stage.added_refs().iter().next().is_none());
            let mut printed = 0;
            let mut notes = 0;
            for unit in plan.unit_ids() {
                let out =
                    dexrs_decompile::decompile_unit(program, &plan, unit, &opts, &hooks).unwrap();
                notes += out.text.matches(NOTE).count();
                for c in &out.ast.classes {
                    for m in c.methods() {
                        let from_cleaned = cleaned.contains(&m.id)
                            && m.tier <= dexrs_ast::Tier::Statement
                            && m.hidden.is_none()
                            && c.hidden.is_none();
                        if from_cleaned {
                            printed += 1;
                            assert_eq!(m.notes, [Box::<str>::from(NOTE)], "{}", out.text);
                        } else {
                            assert!(m.notes.is_empty() || cleaned.contains(&m.id));
                        }
                    }
                }
            }
            assert!(printed > 0);
            assert!(
                notes >= printed,
                "{notes} notes printed for {printed} methods"
            );
            let report = dexrs_decompile::export(program, &plan, scratch.path(), &opts, &hooks);
            let json = std::fs::read_to_string(scratch.join(REPORT_FILE)).unwrap();
            let stage_at = json.find("\"stage\": {").expect("the stage section");
            assert!(stage_at < json.find("\"timings\": {").unwrap());
            assert!(
                json.contains(&format!("\"cleaned\": {}", cleaned.len())),
                "{json}"
            );
            assert_eq!(report.stage.as_ref(), StageRun::of(&plan).unwrap().report());
        });
    }

    /// A test-only plugin with one boolean option.
    struct TestPlugin;

    static TEST_OPTIONS: [OptionSpec; 1] = [OptionSpec {
        name: "flag",
        kind: OptionKind::Bool,
        default: PluginValue::Bool(false),
        doc: "a test option",
    }];

    impl Plugin for TestPlugin {
        fn id(&self) -> &'static str {
            "test-plugin"
        }

        fn version(&self) -> &'static str {
            "1"
        }

        fn options(&self) -> &'static [OptionSpec] {
            &TEST_OPTIONS
        }

        fn hooks<'h>(&'h self, _: &PluginOptions, _: &mut HookSet<'h>) {}
    }

    /// A pipeline host that registers one pipeline and answers nothing.
    struct TestHost(Vec<PipelineSpec>);

    impl PipelineHost for TestHost {
        fn pipelines(&self) -> &[PipelineSpec] {
            &self.0
        }

        fn call(&self, _: usize, _: &str) -> Result<Box<str>, JdkFailure> {
            Err(JdkFailure::new("not called"))
        }
    }

    fn host(version: &str) -> TestHost {
        TestHost(vec![PipelineSpec {
            name: "p".into(),
            version: version.into(),
            matcher: PipelineMatcher::Name("decode".into()),
        }])
    }

    /// A JVM helper with an identity that answers nothing.
    struct TestJdk(JdkIdentity);

    impl JdkOracle for TestJdk {
        fn identity(&self) -> &JdkIdentity {
            &self.0
        }

        fn call(&self, _: &JdkRequest) -> Result<JdkReply, JdkFailure> {
            Err(JdkFailure::new("not called"))
        }
    }

    fn jdk(version: &str) -> TestJdk {
        TestJdk(JdkIdentity {
            vendor: "test".into(),
            version: version.into(),
        })
    }

    /// The program of one small Java fixture with the embedded framework.
    fn with_fixture<R>(name: &str, f: impl FnOnce(&Program<'_>) -> R) -> R {
        let path = dexrs_testkit::fixtures_dir().join(name);
        let artifact = common::open(&path);
        let entries = common::entries(&artifact);
        let program = common::program(&entries, Some(common::embedded()));
        f(&program)
    }

    /// Whether `dir` holds no file.
    fn empty_dir(dir: &Path) -> bool {
        tree(dir).is_empty() && !dir.join(REPORT_FILE).exists()
    }

    /// Asserts that `decompile_unit`, `decompile_units` and `export` with `hooks` and `opts`
    /// all refuse `plan` with `want`, and that the export wrote nothing.
    fn refused(
        program: &Program<'_>,
        plan: &Plan,
        opts: &DecompileOptions,
        hooks: &Hooks<'_>,
        want: &DecompileError,
        dir: &Path,
    ) {
        let unit = plan.unit_ids().next().unwrap();
        let e = dexrs_decompile::decompile_unit(program, plan, unit, opts, hooks).unwrap_err();
        assert_eq!(&e, want);
        let units: Vec<_> = plan.unit_ids().collect();
        let mut seen = 0;
        let e = dexrs_decompile::decompile_units(program, plan, &units, opts, hooks, |_| {
            seen += 1;
            Ok::<(), DecompileError>(())
        })
        .unwrap_err();
        assert_eq!(&e, want);
        assert_eq!(seen, 0, "no unit is handed out");
        let report: ExportReport = dexrs_decompile::export(program, plan, dir, opts, hooks);
        assert_eq!(report.stopped.as_ref(), Some(want));
        assert!(report.units.is_empty());
        assert!(report.first_error().is_some());
        assert!(empty_dir(dir), "{} holds files", dir.display());
    }

    #[test]
    fn hooks_that_differ_from_the_plan_are_refused() {
        let scratch = dexrs_testkit::ScratchDir::new("dexrs-hooks-mismatch");
        with_fixture("java-arith.dex", |program| {
            let mismatch = DecompileError::HooksMismatch;
            let plain = DecompileOptions::default();
            let mut dirs = 0;
            let mut dir = || {
                dirs += 1;
                scratch.join(format!("out{dirs}"))
            };
            // A plan without hooks, used with a stage; a plan with a stage, used without.
            let plan = dexrs_decompile::plan(program, &plain, &Hooks::none());
            refused(program, &plan, &plain, &text_hooks(), &mismatch, &dir());
            let staged = dexrs_decompile::plan(program, &plain, &text_hooks());
            refused(program, &staged, &plain, &Hooks::none(), &mismatch, &dir());
            // Options: the plan's plugin with another value.
            let mut with_plugin = DecompileOptions::default();
            with_plugin.plugins.enable(&TestPlugin).unwrap();
            let mut flagged = with_plugin.clone();
            flagged.plugins.set(&TestPlugin, "flag", "true").unwrap();
            let hooks = Hooks {
                plugins: vec![("test-plugin", "1")],
                ..Hooks::none()
            };
            let plan = dexrs_decompile::plan(program, &with_plugin, &hooks);
            assert!(StageRun::of(&plan).is_some_and(|r| !r.ran()));
            refused(program, &plan, &flagged, &hooks, &mismatch, &dir());
            refused(program, &plan, &plain, &Hooks::none(), &mismatch, &dir());
            // The plugin's version.
            let other = Hooks {
                plugins: vec![("test-plugin", "2")],
                ..Hooks::none()
            };
            refused(program, &plan, &with_plugin, &other, &mismatch, &dir());
            // The matching hooks run.
            let unit = plan.unit_ids().next().unwrap();
            dexrs_decompile::decompile_unit(program, &plan, unit, &with_plugin, &hooks).unwrap();
            // Pipelines: another version, or none.
            let (h1, h2) = (host("1"), host("2"));
            let piped = Hooks {
                pipelines: Some(&h1),
                ..Hooks::none()
            };
            let plan = dexrs_decompile::plan(program, &plain, &piped);
            let other = Hooks {
                pipelines: Some(&h2),
                ..Hooks::none()
            };
            refused(program, &plan, &plain, &other, &mismatch, &dir());
            refused(program, &plan, &plain, &Hooks::none(), &mismatch, &dir());
            dexrs_decompile::decompile_unit(program, &plan, unit, &plain, &piped).unwrap();
            // The helper's identity, or its absence.
            let (j1, j2) = (jdk("17"), jdk("21"));
            let helped = Hooks {
                jdk: Some(&j1),
                ..Hooks::none()
            };
            let plan = dexrs_decompile::plan(program, &plain, &helped);
            let other = Hooks {
                jdk: Some(&j2),
                ..Hooks::none()
            };
            refused(program, &plan, &plain, &other, &mismatch, &dir());
            refused(program, &plan, &plain, &Hooks::none(), &mismatch, &dir());
            dexrs_decompile::decompile_unit(program, &plan, unit, &plain, &helped).unwrap();
            // The record lists what the plan was computed with.
            let record = StageRun::of(&plan).unwrap().hooks();
            assert_eq!(
                record.jdk.as_ref().map(|(v, x)| (&**v, &**x)),
                Some(("test", "17"))
            );
        });
    }

    /// A stage whose `clean` meets a JVM helper failure on one method, the one named
    /// [`FATAL_METHOD`], and changes nothing else.
    struct FatalStage;

    const FATAL_METHOD: &str = "Lfx/java/arith/Arith;->intBinary(II)I";
    const FATAL_MESSAGE: &str = "the JVM helper crashed";

    impl IrStage for FatalStage {
        fn scan(&self, _: &Program<'_>, _: ClassId, _: &StageCx<'_>, _: &mut Fuel) -> ClassScan {
            ClassScan(Box::new(()))
        }

        fn merge(
            &self,
            _: &Program<'_>,
            _: Vec<ClassScan>,
            _: &StageCx<'_>,
            _: &mut Fuel,
        ) -> Box<dyn StageFacts> {
            Box::new(NoFacts)
        }

        fn clean(
            &self,
            program: &Program<'_>,
            _: &dyn StageFacts,
            ir: &MethodIr,
            _: &StageCx<'_>,
            _: &mut Fuel,
        ) -> StageOutcome {
            if program.symbols().method_descriptor(ir.method) == FATAL_METHOD {
                StageOutcome::Fatal(JdkFailure::new(FATAL_MESSAGE))
            } else {
                StageOutcome::Unchanged {
                    record: MethodDeobf::default(),
                }
            }
        }

        fn notes(&self, _: &MethodDeobf, _: &PluginOptions) -> Vec<Box<str>> {
            Vec::new()
        }

        fn report(
            &self,
            _: &Program<'_>,
            _: &dyn StageFacts,
            _: &[(MethodId, StageMethod<'_>)],
            _: &StageCx<'_>,
        ) -> StageReport {
            StageReport::new()
        }
    }

    static FATAL_STAGE: FatalStage = FatalStage;

    #[test]
    fn a_fatal_stage_stops_the_run() {
        let scratch = dexrs_testkit::ScratchDir::new("dexrs-hooks-fatal");
        with_fixture("java-arith.dex", |program| {
            assert!(
                program.symbols().lookup_method_desc(FATAL_METHOD).is_some(),
                "the fixture defines {FATAL_METHOD}"
            );
            let opts = DecompileOptions::default();
            let hooks = Hooks {
                stage: Some(&FATAL_STAGE),
                ..Hooks::none()
            };
            let plan = dexrs_decompile::plan(program, &opts, &hooks);
            assert_eq!(plan.stage().unwrap().fatal(), Some(FATAL_MESSAGE));
            let want = DecompileError::Stage(FATAL_MESSAGE.into());
            refused(program, &plan, &opts, &hooks, &want, &scratch.join("out"));
            assert!(
                dexrs_decompile::Error::from(want.clone())
                    .to_string()
                    .contains(FATAL_MESSAGE)
            );
        });
    }

    /// The comment the test passes add to every method they see.
    const BODY_MARK: &str = "test body pass";
    const CLASS_MARK: &str = "test class pass";

    /// How often each test pass ran.
    static BODY_RUNS: AtomicUsize = AtomicUsize::new(0);
    static CLASS_RUNS: AtomicUsize = AtomicUsize::new(0);

    /// Adds `mark` as a comment to every method of `unit` that lacks it.
    fn mark(unit: &mut UnitAst, mark: &str) -> bool {
        let mut changed = false;
        for c in &mut unit.classes {
            for m in &mut c.members {
                if let MemberAst::Method(m) = m {
                    if !m.comments.iter().any(|c| &**c == mark) {
                        m.comments.push(mark.into());
                        changed = true;
                    }
                }
            }
        }
        changed
    }

    /// A test-only pass of scope `Body`.
    struct BodyPass;

    impl Pass for BodyPass {
        fn name(&self) -> &'static str {
            BODY_MARK
        }

        fn run(&self, unit: &mut UnitAst, _: &UnitFacts<'_>, _: &mut Fuel) -> bool {
            BODY_RUNS.fetch_add(1, Ordering::Relaxed);
            mark(unit, BODY_MARK)
        }
    }

    /// A test-only pass of scope `Class`.
    struct ClassPass;

    impl Pass for ClassPass {
        fn name(&self) -> &'static str {
            CLASS_MARK
        }

        fn run(&self, unit: &mut UnitAst, _: &UnitFacts<'_>, _: &mut Fuel) -> bool {
            CLASS_RUNS.fetch_add(1, Ordering::Relaxed);
            mark(unit, CLASS_MARK)
        }
    }

    static BODY_PASS: BodyPass = BodyPass;
    static CLASS_PASS: ClassPass = ClassPass;

    /// The program of `tests/data/finish.dex`, whose unit `t/Dup` drops its constructor in
    /// two rounds after the first: a whole-unit round (it dropped to the statement tier for a
    /// missing constructor call, which the constructor-prologue row, a class pass, may give
    /// it), then an incremental one (a stub at the listing tier).
    fn with_finish_dex<R>(f: impl FnOnce(&Program<'_>) -> R) -> R {
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/data/finish.dex");
        let artifact = common::open(&path);
        let entries = common::entries(&artifact);
        let program = common::program(&entries, Some(common::embedded()));
        f(&program)
    }

    #[test]
    fn plugin_passes_run_in_the_rounds_their_scope_allows() {
        with_finish_dex(|program| {
            let opts = DecompileOptions::default();
            let c = common::class_named(program, "t/Dup");
            let ctor = program
                .symbols()
                .lookup_method_desc("Lt/Dup;-><init>(I)V")
                .unwrap();
            let run = |hooks: &Hooks<'_>| {
                let plan = dexrs_decompile::plan(program, &opts, hooks);
                dexrs_decompile::decompile_unit(
                    program,
                    &plan,
                    plan.unit_of(c).unwrap(),
                    &opts,
                    hooks,
                )
                .unwrap()
            };
            let base = run(&Hooks::none());
            assert_eq!((base.rounds.whole, base.rounds.incremental), (2, 1));
            let methods = base
                .ast
                .classes
                .iter()
                .flat_map(dexrs_ast::ClassAst::methods)
                .count();
            // A Body pass runs in the whole round and on every incremental rebuild: the
            // rebuilt constructor, built afresh, carries its mark again.
            let body = Hooks {
                passes: vec![(&BODY_PASS as &dyn Pass, PassScope::Body)],
                ..Hooks::none()
            };
            let before = BODY_RUNS.load(Ordering::Relaxed);
            let out = run(&body);
            assert!(BODY_RUNS.load(Ordering::Relaxed) > before);
            assert_eq!((out.rounds.whole, out.rounds.incremental), (2, 1));
            assert_eq!(out.text.matches(BODY_MARK).count(), methods, "{}", out.text);
            let r = out.methods.iter().find(|m| m.method == ctor).unwrap();
            assert!(r.passes.contains(&BODY_MARK), "{r:?}");
            // Apart from the comments, the unit prints as without the pass.
            let unmarked: String = out
                .text
                .lines()
                .filter(|l| !l.contains(BODY_MARK))
                .collect::<Vec<_>>()
                .join("\n");
            let plain: String = base.text.lines().collect::<Vec<_>>().join("\n");
            assert_eq!(unmarked, plain);
            // A Class pass runs in whole rounds only, and a method it changed is rebuilt in
            // a whole round.
            let class = Hooks {
                passes: vec![(&CLASS_PASS as &dyn Pass, PassScope::Class)],
                ..Hooks::none()
            };
            let out = run(&class);
            assert_eq!(out.rounds.incremental, 0, "{:?}", out.rounds);
            assert_eq!(out.rounds.whole, 3, "{:?}", out.rounds);
            assert_eq!(
                out.text.matches(CLASS_MARK).count(),
                methods,
                "{}",
                out.text
            );
            let r = out.methods.iter().find(|m| m.method == ctor).unwrap();
            assert!(r.passes.contains(&CLASS_MARK), "{r:?}");
            assert_eq!(
                r.tier,
                base.methods.iter().find(|m| m.method == ctor).unwrap().tier
            );
        });
    }

    /// A name provider that proposes nothing.
    struct NoNames;

    impl NameProvider for NoNames {
        fn class_base(&self, _: &Program<'_>, _: dexrs_model::TypeId) -> Option<Box<str>> {
            None
        }

        fn field_base(
            &self,
            _: &Program<'_>,
            _: &dyn NameView,
            _: dexrs_model::FieldId,
        ) -> Option<Box<str>> {
            None
        }

        fn accessor(
            &self,
            _: &Program<'_>,
            _: MethodId,
            _: &MethodIr,
        ) -> Option<dexrs_plugin::Accessor> {
            None
        }
    }

    /// A pass named like a row of the pass table.
    struct Lambdas;

    impl Pass for Lambdas {
        fn name(&self) -> &'static str {
            "lambdas"
        }

        fn run(&self, _: &mut UnitAst, _: &UnitFacts<'_>, _: &mut Fuel) -> bool {
            false
        }
    }

    static LAMBDAS: Lambdas = Lambdas;
    static NO_NAMES: NoNames = NoNames;

    #[test]
    fn hook_sets_refuse_what_a_run_cannot_take() {
        let mut set = HookSet::new();
        set.pass(&LAMBDAS, PassScope::Body);
        assert!(matches!(
            set.finish(),
            Err(HookError::PassNameTaken {
                pass: "lambdas",
                ..
            })
        ));
        let mut set = HookSet::new();
        set.stage(&TEXT_STAGE);
        set.stage(&FATAL_STAGE);
        assert!(matches!(
            set.finish(),
            Err(HookError::SecondOffer {
                kind: HookKind::Stage,
                ..
            })
        ));
        let mut set = HookSet::new();
        set.names(&NO_NAMES);
        set.names(&NO_NAMES);
        assert!(matches!(
            set.finish(),
            Err(HookError::SecondOffer {
                kind: HookKind::Names,
                ..
            })
        ));
        // What HookSet collects reaches the driver: a Body pass offered through it runs.
        let mut set = HookSet::new();
        set.pass(&BODY_PASS, PassScope::Body);
        let hooks = set.finish().unwrap();
        assert_eq!(hooks.passes.len(), 1);
    }

    #[test]
    fn numbering_asked_by_a_plugin_reaches_the_printer() {
        with_fixture("java-loops.dex", |program| {
            let opts = DecompileOptions::default();
            let numbered = Hooks {
                number_duplicates: true,
                ..Hooks::none()
            };
            let plan0 = dexrs_decompile::plan(program, &opts, &Hooks::none());
            let plan1 = dexrs_decompile::plan(program, &opts, &numbered);
            // Numbering is no identity the plan records: both plans take both hooks.
            let mut differ = 0;
            for unit in plan0.unit_ids() {
                let a = dexrs_decompile::decompile_unit(program, &plan0, unit, &opts, &numbered)
                    .unwrap();
                let b = dexrs_decompile::decompile_unit(program, &plan1, unit, &opts, &numbered)
                    .unwrap();
                assert_eq!(a.text, b.text);
                let off =
                    dexrs_decompile::decompile_unit(program, &plan0, unit, &opts, &Hooks::none())
                        .unwrap();
                // The print option asks for the same numbering as the hook.
                let mut by_option = opts.clone();
                by_option.print.number_duplicates = true;
                let c = dexrs_decompile::decompile_unit(
                    program,
                    &plan0,
                    unit,
                    &by_option,
                    &Hooks::none(),
                )
                .unwrap();
                assert_eq!(a.text, c.text);
                if a.text != off.text {
                    differ += 1;
                    // Off, a base's first local keeps it plain; on, every one is numbered.
                    assert!(
                        a.text.contains("1 ") || a.text.contains("1;") || a.text.contains("1 ="),
                        "{}",
                        a.text
                    );
                }
            }
            assert!(differ > 0, "numbering changes some unit of java-loops");
        });
    }

    /// A stage that runs [`TextStage`], hands its outcome to the closure, which may change
    /// it, and renders [`NOTE`] for every method it cleans.
    struct Wrapped<F>(F);

    impl<F> IrStage for Wrapped<F>
    where
        F: Fn(&Program<'_>, &MethodIr, StageOutcome) -> StageOutcome + Send + Sync,
    {
        fn scan(&self, p: &Program<'_>, c: ClassId, cx: &StageCx<'_>, f: &mut Fuel) -> ClassScan {
            TEXT_STAGE.scan(p, c, cx, f)
        }

        fn merge(
            &self,
            p: &Program<'_>,
            scans: Vec<ClassScan>,
            cx: &StageCx<'_>,
            f: &mut Fuel,
        ) -> Box<dyn StageFacts> {
            TEXT_STAGE.merge(p, scans, cx, f)
        }

        fn clean(
            &self,
            p: &Program<'_>,
            facts: &dyn StageFacts,
            ir: &MethodIr,
            cx: &StageCx<'_>,
            f: &mut Fuel,
        ) -> StageOutcome {
            let out = TEXT_STAGE.clean(p, facts, ir, cx, f);
            (self.0)(p, ir, out)
        }

        fn notes(&self, _: &MethodDeobf, _: &PluginOptions) -> Vec<Box<str>> {
            vec![NOTE.into()]
        }

        fn report(
            &self,
            p: &Program<'_>,
            facts: &dyn StageFacts,
            methods: &[(MethodId, StageMethod<'_>)],
            cx: &StageCx<'_>,
        ) -> StageReport {
            TEXT_STAGE.report(p, facts, methods, cx)
        }
    }

    /// The options that keep one cleaned IR: every other one is recomputed.
    fn keep_one() -> DecompileOptions {
        DecompileOptions {
            keep_stage_irs: 1,
            ..DecompileOptions::default()
        }
    }

    /// Every method of `program` with code, in id order.
    fn methods_with_code(program: &Program<'_>) -> Vec<MethodId> {
        let mut out: Vec<MethodId> = program
            .classes()
            .flat_map(|c| c.methods.iter().filter(|m| m.code.is_some()).map(|m| m.id))
            .collect();
        out.sort_unstable();
        out.dedup();
        out
    }

    /// A cleaned IR the plan did not keep is recomputed on the budgets the plan ran the
    /// stage on (`docs/DEOBF.md` §1.3): a unit decompiled with options whose stage budget
    /// cleans nothing prints as with the plan's, every cleaned method from its cleaned IR
    /// with its notes and the outcome `cleaned`. `ir_of` gives the cleaned IR under those
    /// options too, and refuses to recompute one with hooks other than the plan's, while a
    /// kept IR and the IR of a method the stage left alone answer whatever the hooks.
    #[test]
    fn a_rerun_uses_the_plan_s_budgets_and_ir_of_the_plan_s_hooks() {
        with_fixture("java-strings.dex", |program| {
            let opts = keep_one();
            let hooks = Hooks {
                stage: Some(&NOTE_STAGE),
                ..Hooks::none()
            };
            let plan = dexrs_decompile::plan(program, &opts, &hooks);
            let run = StageRun::of(&plan).unwrap();
            let cleaned: Vec<MethodId> = stage_records(&plan).map(|(m, _)| m).collect();
            let recomputed: Vec<MethodId> = cleaned
                .iter()
                .copied()
                .filter(|&m| run.kept_ir(m).is_none())
                .collect();
            assert!(recomputed.len() >= 2, "{cleaned:?}");
            let mut starved = opts.clone();
            starved.budgets.deobf = 1;
            let mut notes = 0;
            for unit in plan.unit_ids() {
                let a =
                    dexrs_decompile::decompile_unit(program, &plan, unit, &opts, &hooks).unwrap();
                let b = dexrs_decompile::decompile_unit(program, &plan, unit, &starved, &hooks)
                    .unwrap();
                assert_eq!(a.text, b.text);
                notes += b.text.matches(NOTE).count();
                for m in b.methods.iter().filter(|m| cleaned.contains(&m.method)) {
                    assert_eq!(m.deobf.as_deref(), Some("cleaned"), "{}", m.name);
                }
            }
            assert!(notes > 0);
            for &m in &recomputed {
                let ir = ir_of(program, Some(run), &starved, &hooks, m)
                    .unwrap()
                    .unwrap();
                assert!(!ir.texts.is_empty(), "{m}");
                let e = ir_of(program, Some(run), &opts, &Hooks::none(), m)
                    .unwrap()
                    .unwrap_err();
                assert_eq!(e.reason(), LiftFailure::HOOKS_MISMATCH);
            }
            let kept = cleaned
                .iter()
                .copied()
                .find(|&m| run.kept_ir(m).is_some())
                .unwrap();
            let ir = ir_of(program, Some(run), &opts, &Hooks::none(), kept)
                .unwrap()
                .unwrap();
            assert!(!ir.texts.is_empty());
            let left = methods_with_code(program)
                .into_iter()
                .find(|&m| run.outcome(m) == Some(MethodOutcome::Unchanged))
                .unwrap();
            let ir = ir_of(program, Some(run), &opts, &Hooks::none(), left)
                .unwrap()
                .unwrap();
            assert!(ir.texts.is_empty());
        });
    }

    /// What the flaky stages' helper failure says.
    const FLAKY: &str = "the JVM helper died on a rerun";

    /// A stage whose rerun of a cleaned method the plan did not keep meets a JVM helper
    /// failure: the plan's own reruns (its throws summaries) meet it, and it becomes the
    /// plan's fatal error, which every unit and the export report.
    #[test]
    fn a_rerun_the_plan_makes_that_meets_a_helper_failure_stops_the_plan() {
        let scratch = dexrs_testkit::ScratchDir::new("dexrs-hooks-rerun-plan");
        with_fixture("java-strings.dex", |program| {
            let opts = keep_one();
            let probe = dexrs_decompile::plan(program, &opts, &text_hooks());
            let target = stage_records(&probe).map(|(m, _)| m).last().unwrap();
            assert!(probe.stage().unwrap().kept_ir(target).is_none());
            let calls = AtomicUsize::new(0);
            let flaky = Wrapped(|_: &Program<'_>, ir: &MethodIr, out: StageOutcome| {
                if ir.method == target && calls.fetch_add(1, Ordering::Relaxed) > 0 {
                    StageOutcome::Fatal(JdkFailure::new(FLAKY))
                } else {
                    out
                }
            });
            let hooks = Hooks {
                stage: Some(&flaky),
                ..Hooks::none()
            };
            let plan = dexrs_decompile::plan(program, &opts, &hooks);
            assert!(
                calls.load(Ordering::Relaxed) > 1,
                "the plan ran the stage again"
            );
            assert_eq!(plan.stage().unwrap().fatal(), Some(FLAKY));
            let want = DecompileError::Stage(FLAKY.into());
            refused(program, &plan, &opts, &hooks, &want, &scratch.join("out"));
        });
    }

    /// The smali of two top-level classes, `s/One` and `s/Two`, each with a static method
    /// loading a string.
    fn two_units() -> Vec<(String, String)> {
        ["One", "Two"]
            .iter()
            .map(|n| {
                (
                    format!("{n}.smali"),
                    format!(
                        ".class public Ls/{n};\n.super Ljava/lang/Object;\n\n\
                         .method public static m()Ljava/lang/String;\n    .registers 1\n    \
                         const-string v0, \"{n}\"\n    return-object v0\n.end method\n"
                    ),
                )
            })
            .collect()
    }

    /// The program of the smali `classes` with the embedded framework; nothing when smali
    /// cannot run.
    fn with_smali(name: &str, classes: &[(String, String)], f: impl FnOnce(&Program<'_>)) {
        let Some((_scratch, dex)) = common::smali::assemble(name, classes) else {
            return;
        };
        let artifact = common::open(&dex);
        let entries = common::entries(&artifact);
        let program = common::program(&entries, Some(common::embedded()));
        f(&program);
    }

    /// A stage whose rerun meets a JVM helper failure once the plan is made: the unit that
    /// runs it again returns `DecompileError::Stage`, another unit decompiles, and the export
    /// writes the units before it fails and stops with the failure as its first error,
    /// leaving that unit unwritten.
    #[test]
    fn a_rerun_a_unit_makes_that_meets_a_helper_failure_stops_the_unit_and_the_export() {
        let scratch = dexrs_testkit::ScratchDir::new("dexrs-hooks-rerun-unit");
        with_smali("rerun-unit", &two_units(), |program| {
            let opts = keep_one();
            let s = program.symbols();
            let one = s
                .lookup_method_desc("Ls/One;->m()Ljava/lang/String;")
                .unwrap();
            let two = s
                .lookup_method_desc("Ls/Two;->m()Ljava/lang/String;")
                .unwrap();
            let armed = AtomicBool::new(false);
            let flaky = Wrapped(|_: &Program<'_>, ir: &MethodIr, out: StageOutcome| {
                if ir.method == two && armed.load(Ordering::Relaxed) {
                    StageOutcome::Fatal(JdkFailure::new(FLAKY))
                } else {
                    out
                }
            });
            let hooks = Hooks {
                stage: Some(&flaky),
                ..Hooks::none()
            };
            let plan = dexrs_decompile::plan(program, &opts, &hooks);
            let stage = plan.stage().unwrap();
            assert!(stage.fatal().is_none());
            assert!(stage.kept_ir(one).is_some() && stage.cleaned(two));
            assert!(stage.kept_ir(two).is_none(), "Two.m is recomputed");
            armed.store(true, Ordering::Relaxed);
            let unit_of = |n: &str| plan.unit_of(common::class_named(program, n)).unwrap();
            let want = DecompileError::Stage(FLAKY.into());
            let e =
                dexrs_decompile::decompile_unit(program, &plan, unit_of("s/Two"), &opts, &hooks)
                    .unwrap_err();
            assert_eq!(e, want);
            let out =
                dexrs_decompile::decompile_unit(program, &plan, unit_of("s/One"), &opts, &hooks)
                    .unwrap();
            assert!(out.text.contains("\"One\""), "{}", out.text);
            let dir = scratch.join("out");
            let report = dexrs_decompile::export(program, &plan, &dir, &opts, &hooks);
            assert_eq!(report.stopped.as_ref(), Some(&want));
            assert!(report.first_error().is_some());
            let written: Vec<_> = report.units.iter().map(|u| u.unit).collect();
            assert_eq!(written, [unit_of("s/One")]);
            assert!(dir.join("s/One.java").is_file());
            assert!(!dir.join("s/Two.java").exists());
            let json = std::fs::read_to_string(dir.join(REPORT_FILE)).unwrap();
            assert!(json.contains(FLAKY), "{json}");
        });
    }

    /// `n` classes `g/C<k>`, each with one empty static method.
    fn many_methods(n: usize) -> Vec<(String, String)> {
        (0..n)
            .map(|k| {
                (
                    format!("C{k}.smali"),
                    format!(
                        ".class public Lg/C{k};\n.super Ljava/lang/Object;\n\n\
                         .method public static m()V\n    .registers 0\n    return-void\n\
                         .end method\n"
                    ),
                )
            })
            .collect()
    }

    /// A fatal failure stops the stage after the chunk of methods that met it (2,048 in
    /// method order) and the plan after the stage: of 5,000 methods the stage cleans at most
    /// one chunk, and the plan, whose units every caller refuses, holds no throws.
    #[test]
    fn a_fatal_failure_stops_the_stage_after_its_chunk() {
        let scratch = dexrs_testkit::ScratchDir::new("dexrs-hooks-fatal-chunk");
        let n = 5_000;
        with_smali("fatal-chunk", &many_methods(n), |program| {
            let opts = DecompileOptions::default();
            let first = methods_with_code(program)[0];
            let calls = AtomicUsize::new(0);
            let fatal = Wrapped(|_: &Program<'_>, ir: &MethodIr, out: StageOutcome| {
                calls.fetch_add(1, Ordering::Relaxed);
                if ir.method == first {
                    StageOutcome::Fatal(JdkFailure::new(FATAL_MESSAGE))
                } else {
                    out
                }
            });
            let hooks = Hooks {
                stage: Some(&fatal),
                ..Hooks::none()
            };
            let plan = dexrs_decompile::plan(program, &opts, &hooks);
            let calls = calls.load(Ordering::Relaxed);
            assert!(calls <= 2_048, "the stage ran on {calls} methods");
            assert_eq!(plan.stage().unwrap().fatal(), Some(FATAL_MESSAGE));
            assert_eq!(plan.unit_ids().count(), n);
            assert!(plan.throws(first).is_none(), "no throws summaries");
            let want = DecompileError::Stage(FATAL_MESSAGE.into());
            refused(program, &plan, &opts, &hooks, &want, &scratch.join("out"));
        });
    }

    /// A cleaned IR that fails `verify_with` (`docs/DEOBF.md` §1.1) is `Refused { reason:
    /// "verify" }`: its record keeps its refusals with one `verify` more and loses its
    /// folds, debug builds list it with what the check found, the method prints from its
    /// lifted IR, without notes, and reports `verify`.
    #[test]
    fn a_cleaned_ir_that_fails_verification_is_refused() {
        with_fixture("java-strings.dex", |program| {
            let opts = DecompileOptions::default();
            let broken = Wrapped(
                |_: &Program<'_>, _: &MethodIr, out: StageOutcome| match out {
                    StageOutcome::Cleaned { mut ir, .. } => {
                        // Every `Text` constant now names a text the method does not hold.
                        ir.texts.clear();
                        let mut record = MethodDeobf::default();
                        record.folds.push(FoldRecord {
                            at: CodeUnit(0),
                            kind: FoldKind::Constant,
                            value: None,
                            root: FoldRoot::Other,
                            assumption: None,
                        });
                        record.refuse("unrepresentable");
                        StageOutcome::Cleaned { ir, record }
                    }
                    other => other,
                },
            );
            let hooks = Hooks {
                stage: Some(&broken),
                ..Hooks::none()
            };
            let plan = dexrs_decompile::plan(program, &opts, &hooks);
            let run = StageRun::of(&plan).unwrap();
            assert_eq!(stage_records(&plan).count(), 0, "nothing is cleaned");
            let refused: Vec<MethodId> = methods_with_code(program)
                .into_iter()
                .filter(|&m| run.outcome(m) == Some(MethodOutcome::Refused("verify")))
                .collect();
            assert!(refused.len() >= 2, "{refused:?}");
            for &m in &refused {
                let r = run.record(m).unwrap();
                assert!(r.folds.is_empty(), "{r:?}");
                assert_eq!(r.refusals.get("verify"), Some(&1));
                assert_eq!(r.refusals.get("unrepresentable"), Some(&1));
            }
            // Listed in release builds too (docs/DEOBF.md §1.1, §1.3).
            let listed: Vec<MethodId> = run.verify_failures().map(|(m, _)| m).collect();
            assert_eq!(listed, refused);
            assert!(
                run.verify_failures()
                    .all(|(_, what)| what.contains("texts"))
            );
            let none = dexrs_decompile::plan(program, &opts, &Hooks::none());
            for unit in plan.unit_ids() {
                let a =
                    dexrs_decompile::decompile_unit(program, &none, unit, &opts, &Hooks::none())
                        .unwrap();
                let b =
                    dexrs_decompile::decompile_unit(program, &plan, unit, &opts, &hooks).unwrap();
                assert_eq!(a.text, b.text, "the lifted IRs print");
                assert!(!b.text.contains(NOTE));
                for m in b.methods.iter().filter(|m| refused.contains(&m.method)) {
                    assert_eq!(m.deobf.as_deref(), Some("verify"), "{}", m.name);
                }
            }
        });
    }

    /// The smali of the added-references test: `u/A.m` calls the synthetic `u/S.x`, which
    /// rule (2) moves into `A`'s unit; `u/B.m` calls `A.m`.
    fn joined_synthetic() -> Vec<(String, String)> {
        let class = |name: &str, head: &str, body: &str| {
            (
                format!("{name}.smali"),
                format!(
                    "{head} Lu/{name};\n.super Ljava/lang/Object;\n\n\
                     .method public static {body}\n    .registers 0\n"
                ),
            )
        };
        let mut out = vec![
            class("A", ".class public", "m()V"),
            class("S", ".class final synthetic", "x()V"),
            class("B", ".class public", "m()V"),
        ];
        out[0].1.push_str("    invoke-static {}, Lu/S;->x()V\n");
        out[2].1.push_str("    invoke-static {}, Lu/A;->m()V\n");
        for c in &mut out {
            c.1.push_str("    return-void\n.end method\n");
        }
        out
    }

    /// The references a cleaned IR adds (`docs/DEOBF.md` §1.4) reach the units: a stage
    /// that turns `B`'s call of `A.m` into a call of the synthetic `S.x` adds `S.x` and `S`
    /// from `B`, so `S`, which only `A` referred to and which joined `A`'s unit, is now
    /// referred to from two units and is its own; the units compile.
    #[test]
    fn references_a_cleaned_ir_adds_move_a_synthetic_class_out_of_a_unit() {
        with_smali("added-refs", &joined_synthetic(), |program| {
            let s = program.symbols();
            let a_m = s.lookup_method_desc("Lu/A;->m()V").unwrap();
            let s_x = s.lookup_method_desc("Lu/S;->x()V").unwrap();
            let b_m = s.lookup_method_desc("Lu/B;->m()V").unwrap();
            let opts = DecompileOptions::default();
            let class = |n: &str| common::class_named(program, n);
            let none = dexrs_decompile::plan(program, &opts, &Hooks::none());
            assert_eq!(none.unit_of(class("u/S")), none.unit_of(class("u/A")));
            let retarget = Wrapped(|_: &Program<'_>, ir: &MethodIr, out: StageOutcome| {
                if ir.method != b_m {
                    return out;
                }
                let mut ir = ir.clone();
                for inst in &mut ir.insts {
                    if let Op::Invoke { target, .. } = &mut inst.op {
                        if *target == InvokeTarget::Method(a_m) {
                            *target = InvokeTarget::Method(s_x);
                        }
                    }
                }
                StageOutcome::Cleaned {
                    ir,
                    record: MethodDeobf::default(),
                }
            });
            let hooks = Hooks {
                stage: Some(&retarget),
                ..Hooks::none()
            };
            let plan = dexrs_decompile::plan(program, &opts, &hooks);
            let stage = plan.stage().unwrap();
            assert!(stage.cleaned(b_m));
            let added = stage.added_refs();
            let s_ty = s.lookup_type("Lu/S;").unwrap();
            assert_eq!(added.of(RefKey::Method(s_x)), [class("u/B")]);
            assert_eq!(added.of(RefKey::Class(s_ty)), [class("u/B")]);
            assert!(
                added.of(RefKey::Method(a_m)).is_empty(),
                "nothing removed is added"
            );
            let unit_s = plan.unit_of(class("u/S"));
            assert_ne!(unit_s, plan.unit_of(class("u/A")));
            assert_ne!(unit_s, plan.unit_of(class("u/B")));
            let mut sources = Vec::new();
            for unit in plan.unit_ids() {
                let out =
                    dexrs_decompile::decompile_unit(program, &plan, unit, &opts, &hooks).unwrap();
                sources.push((out.path.clone(), out.text));
            }
            let b = sources.iter().find(|(p, _)| p.ends_with("B.java")).unwrap();
            assert!(b.1.contains("S.x()"), "{}", b.1);
            let files: Vec<(&str, &str)> = sources
                .iter()
                .map(|(p, t)| (p.as_str(), t.as_str()))
                .collect();
            if let Some(r) = common::javac("added-refs", &files) {
                r.unwrap_or_else(|e| panic!("javac rejects:\n{sources:?}\n{e}"));
            }
        });
    }

    /// The export of a run with a stage does not depend on the thread count
    /// (`docs/DEOBF.md` §1.3): planned and exported on 1 thread and on 8, with one cleaned
    /// IR kept and every other one recomputed, the files and `report.json` without timings
    /// are identical.
    #[test]
    fn an_export_with_a_stage_does_not_depend_on_the_thread_count() {
        let scratch = dexrs_testkit::ScratchDir::new("dexrs-hooks-threads");
        let mut files = 0;
        for name in ["java-strings.dex", "java-enums.r8.dex", "java-invoke.dex"] {
            with_fixture(name, |program| {
                let hooks = Hooks {
                    stage: Some(&NOTE_STAGE),
                    ..Hooks::none()
                };
                let mut runs = Vec::new();
                for threads in [1usize, 8] {
                    let opts = DecompileOptions {
                        threads,
                        ..keep_one()
                    };
                    let pool = rayon::ThreadPoolBuilder::new()
                        .num_threads(threads)
                        .build()
                        .unwrap();
                    let plan = pool.install(|| dexrs_decompile::plan(program, &opts, &hooks));
                    let dir = scratch.join(format!("{name}.{threads}"));
                    let report = dexrs_decompile::export(program, &plan, &dir, &opts, &hooks);
                    assert!(report.errors.is_empty(), "{name}: {:?}", report.errors);
                    runs.push((dir, report.to_json(false)));
                }
                files += same_tree(name, "1 vs 8 threads", &runs[0].0, &runs[1].0);
                assert_eq!(runs[0].1, runs[1].1, "{name}: report.json");
            });
        }
        assert!(files > 0);
    }

    /// A stage that does not clean on its rerun what it cleaned in the plan is impure (not
    /// a function of its inputs, `docs/DEOBF.md` §1.1): debug builds stop on it, naming the
    /// method; release builds print the method from its lifted IR, without the stage's
    /// notes, and report the outcome `rerun` rather than `cleaned`.
    #[test]
    fn a_method_an_impure_stage_does_not_clean_again_is_not_reported_cleaned() {
        with_fixture("java-strings.dex", |program| {
            let opts = keep_one();
            let probe = dexrs_decompile::plan(program, &opts, &text_hooks());
            let target = stage_records(&probe).map(|(m, _)| m).last().unwrap();
            let armed = AtomicBool::new(false);
            let impure = Wrapped(|_: &Program<'_>, ir: &MethodIr, out: StageOutcome| {
                if ir.method == target && armed.load(Ordering::Relaxed) {
                    StageOutcome::Unchanged {
                        record: MethodDeobf::default(),
                    }
                } else {
                    out
                }
            });
            let hooks = Hooks {
                stage: Some(&impure),
                ..Hooks::none()
            };
            let plan = dexrs_decompile::plan(program, &opts, &hooks);
            assert!(plan.stage().unwrap().kept_ir(target).is_none());
            armed.store(true, Ordering::Relaxed);
            let unit = plan
                .unit_of(
                    program
                        .class_id(program.symbols().get_method(target).unwrap().class)
                        .unwrap(),
                )
                .unwrap();
            let run = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                dexrs_decompile::decompile_unit(program, &plan, unit, &opts, &hooks)
            }));
            if cfg!(debug_assertions) {
                let Err(payload) = run else {
                    panic!("debug builds stop on an impure stage");
                };
                let what = payload
                    .downcast_ref::<String>()
                    .cloned()
                    .or_else(|| payload.downcast_ref::<&str>().map(|s| (*s).to_owned()))
                    .unwrap_or_default();
                assert!(what.contains("not pure"), "{what}");
            } else {
                let out = run.unwrap().unwrap();
                let r = out.methods.iter().find(|m| m.method == target).unwrap();
                assert_eq!(
                    r.deobf.as_deref(),
                    Some(dexrs_decompile::MethodReport::RERUN)
                );
                let m = out
                    .ast
                    .classes
                    .iter()
                    .flat_map(dexrs_ast::ClassAst::methods)
                    .find(|m| m.id == target)
                    .unwrap();
                assert!(m.notes.is_empty(), "{:?}", m.notes);
                assert!(
                    out.methods
                        .iter()
                        .filter(|m| m.method != target)
                        .all(|m| m.deobf.as_deref() != Some(dexrs_decompile::MethodReport::RERUN))
                );
            }
        });
    }

    /// A member class `<outer>$<name>` of `outer`, public static, with a constructor and
    /// the members `body`.
    fn member_smali(outer: &str, name: &str, body: &str) -> (String, String) {
        let full = format!("{outer}${name}");
        (
            format!("{}.smali", full.replace(['/', '$'], "_")),
            format!(
                ".class public L{full};\n.super Ljava/lang/Object;\n\n\
                 .annotation system Ldalvik/annotation/EnclosingClass;\n    value = L{outer};\n\
                 .end annotation\n\n\
                 .annotation system Ldalvik/annotation/InnerClass;\n    accessFlags = 0x9\n    \
                 name = \"{name}\"\n.end annotation\n{CTOR}{body}"
            ),
        )
    }

    /// A public constructor calling `java.lang.Object`'s.
    const CTOR: &str = "\n.method public constructor <init>()V\n    .registers 1\n    \
                        invoke-direct {p0}, Ljava/lang/Object;-><init>()V\n    return-void\n\
                        .end method\n";

    /// A top-level class `name`, public, with a constructor, the members `body` and the
    /// member classes `members` (binary names).
    fn top_smali(name: &str, members: &[&str], body: &str) -> (String, String) {
        let listed = if members.is_empty() {
            String::new()
        } else {
            let list: Vec<String> = members.iter().map(|m| format!("        L{m};")).collect();
            format!(
                "\n.annotation system Ldalvik/annotation/MemberClasses;\n    value = {{\n{}\n    }}\n\
                 .end annotation\n",
                list.join(",\n")
            )
        };
        (
            format!("{}.smali", name.replace('/', "_")),
            format!(".class public L{name};\n.super Ljava/lang/Object;\n{listed}{CTOR}{body}"),
        )
    }

    /// The smali of the folded-text test: short names to protect (`p/Ab`, `p/Cd` with its
    /// member class `p/Cd$In`, the field `p/Holder.fx` and the method `p/Holder.mz`), the
    /// carrier `p/Texts.carrier` loading the pool strings `t0` to `t3`, and `p/Early.first`
    /// loading `e`, whose method id comes first.
    fn folded_names() -> Vec<(String, String)> {
        let load = |name: &str, strings: &[&str]| {
            use std::fmt::Write as _;
            let mut body = format!("\n.method public static {name}()V\n    .registers 2\n");
            for s in strings {
                write!(
                    body,
                    "    const-string v0, \"{s}\"\n    \
                     invoke-virtual {{v0}}, Ljava/lang/String;->length()I\n"
                )
                .unwrap();
            }
            body.push_str("    return-void\n.end method\n");
            body
        };
        vec![
            top_smali("p/Early", &[], &load("first", &["e"])),
            top_smali("p/Ab", &[], ""),
            top_smali("p/Cd", &["p/Cd$In"], ""),
            member_smali("p/Cd", "In", ""),
            top_smali(
                "p/Holder",
                &[],
                "\n.field public fx:I\n\n\
                 .method public mz()V\n    .registers 1\n    return-void\n.end method\n",
            ),
            top_smali("p/Texts", &[], &load("carrier", &["t0", "t1", "t2", "t3"])),
        ]
    }

    /// `--rename-short` keeps a name equal to a `Text` constant the stage folded
    /// (`docs/PLUGINS.md` §6.2), a string no `const-string` loads: a stage that folds the
    /// carrier's strings into `p.Ab`, `p.Cd$In`, `fx` and `mz` keeps the names of `p.Ab`,
    /// of `p.Cd$In` and the class enclosing it, of the field `fx` and of the method `mz`,
    /// with every cleaned IR kept and with the carrier's IR recomputed (`keep_stage_irs`
    /// 1). Without the stage, each is renamed.
    #[test]
    fn rename_short_keeps_the_names_a_folded_text_loads() {
        with_smali("folded-names", &folded_names(), |program| {
            let s = program.symbols();
            let carrier = s.lookup_method_desc("Lp/Texts;->carrier()V").unwrap();
            let first = s.lookup_method_desc("Lp/Early;->first()V").unwrap();
            assert!(first < carrier, "the kept IR is the first method's");
            let fold = Wrapped(move |_: &Program<'_>, _: &MethodIr, out: StageOutcome| {
                let StageOutcome::Cleaned { mut ir, record } = out else {
                    return out;
                };
                if ir.method == carrier {
                    let names = [
                        ("t0", "p.Ab"),
                        ("t1", "p.Cd$In"),
                        ("t2", "fx"),
                        ("t3", "mz"),
                    ];
                    for t in &mut ir.texts {
                        let text = String::from_utf16(t).unwrap();
                        if let Some((_, to)) = names.iter().find(|(from, _)| *from == text) {
                            *t = to.encode_utf16().collect();
                        }
                    }
                }
                StageOutcome::Cleaned { ir, record }
            });
            let fold_hooks = Hooks {
                stage: Some(&fold),
                ..Hooks::none()
            };
            let int = s.lookup_type("I").unwrap();
            let holder = s.lookup_type("Lp/Holder;").unwrap();
            let fx = s.lookup_field(holder, "fx", int).unwrap();
            let mz = s.lookup_method_desc("Lp/Holder;->mz()V").unwrap();
            for keep in [0, 1] {
                let opts = DecompileOptions {
                    rename_short: true,
                    keep_stage_irs: keep,
                    ..DecompileOptions::default()
                };
                for (hooks, folded) in [(&fold_hooks, true), (&Hooks::none(), false)] {
                    let plan = dexrs_decompile::plan(program, &opts, hooks);
                    let a = plan.aliases();
                    let class = |n: &str| {
                        let id = common::class_named(program, n);
                        let name = a.class_name(s, s.lookup_type(&format!("L{n};")).unwrap());
                        (name.simple.to_string(), format!("C{}", id.0))
                    };
                    if folded {
                        let run = StageRun::of(&plan).unwrap();
                        assert!(run.cleaned(carrier));
                        assert_eq!(run.kept_ir(carrier).is_some(), keep == 0);
                    }
                    let what = format!("keep_stage_irs {keep}, folded {folded}");
                    for (n, own) in [("p/Ab", "Ab"), ("p/Cd", "Cd"), ("p/Cd$In", "In")] {
                        let (printed, derived) = class(n);
                        let want = if folded { own.to_owned() } else { derived };
                        assert_eq!(printed, want, "{n}, {what}");
                    }
                    let (field, method) = if folded {
                        ("fx".to_owned(), "mz".to_owned())
                    } else {
                        (format!("f{}", fx.0), format!("m{}", mz.0))
                    };
                    assert_eq!(a.field_name(s, fx), field, "{what}");
                    assert_eq!(a.method_name(s, mz), method, "{what}");
                }
            }
        });
    }

    /// The smali of the obscured-root test: `k/Y`; `p/k`, a class named like the root
    /// package `k`; `p/X` with a static field `f` of type `k.Y` and `g` of type `Object`,
    /// holding the same `Y`; `p/W` with `take(k.Y)` and `take2(Object)`; `p/U`, with a
    /// member class `p/U$Y`, whose `use` reads `X.g` and passes it to `take2` twice.
    fn obscured_by_stage() -> Vec<(String, String)> {
        vec![
            top_smali("k/Y", &[], "\n.field public v:I\n"),
            top_smali("p/k", &[], ""),
            top_smali(
                "p/X",
                &[],
                "\n.field public static f:Lk/Y;\n\n.field public static g:Ljava/lang/Object;\n\n\
                 .method static constructor <clinit>()V\n    .registers 1\n    \
                 new-instance v0, Lk/Y;\n    invoke-direct {v0}, Lk/Y;-><init>()V\n    \
                 sput-object v0, Lp/X;->f:Lk/Y;\n    sput-object v0, Lp/X;->g:Ljava/lang/Object;\n    \
                 return-void\n.end method\n",
            ),
            top_smali(
                "p/W",
                &[],
                "\n.field public static n:I\n\n\
                 .method public static take(Lk/Y;)V\n    .registers 3\n    \
                 sget v0, Lp/W;->n:I\n    iget v1, p0, Lk/Y;->v:I\n    add-int/2addr v0, v1\n    \
                 sput v0, Lp/W;->n:I\n    return-void\n.end method\n\n\
                 .method public static take2(Ljava/lang/Object;)V\n    .registers 3\n    \
                 sget v0, Lp/W;->n:I\n    \
                 invoke-virtual {p0}, Ljava/lang/Object;->hashCode()I\n    move-result v1\n    \
                 add-int/2addr v0, v1\n    sput v0, Lp/W;->n:I\n    return-void\n.end method\n",
            ),
            top_smali(
                "p/U",
                &["p/U$Y"],
                "\n.method public static use()I\n    .registers 2\n    \
                 sget-object v0, Lp/X;->g:Ljava/lang/Object;\n    \
                 invoke-static {v0}, Lp/W;->take2(Ljava/lang/Object;)V\n    \
                 invoke-static {v0}, Lp/W;->take2(Ljava/lang/Object;)V\n    \
                 sget v1, Lp/W;->n:I\n    return v1\n.end method\n\n\
                 .method public static mk()Lp/U$Y;\n    .registers 1\n    \
                 new-instance v0, Lp/U$Y;\n    invoke-direct {v0}, Lp/U$Y;-><init>()V\n    \
                 return-object v0\n.end method\n",
            ),
            member_smali("p/U", "Y", ""),
        ]
    }

    /// The members a cleaned IR adds (`docs/DEOBF.md` §1.4) name types for the
    /// obscured-root rule as an instruction's members do: a stage that makes `U.use` read
    /// `X.f` (of type `k.Y`) and call `W.take(k.Y)` makes `U`'s code name `k.Y`, which in
    /// `U` the class `p.k` (the root `k`) and the member class `U.Y` (the simple name) both
    /// hide, so the plan renames `k.Y`; `U` then names no obscured class and the units
    /// compile. Without the stage `k.Y` keeps its name.
    #[test]
    fn types_of_the_members_a_cleaned_ir_adds_reach_the_obscured_root_rule() {
        with_smali("obscured-by-stage", &obscured_by_stage(), |program| {
            let s = program.symbols();
            let use_m = s.lookup_method_desc("Lp/U;->use()I").unwrap();
            let k_y = s.lookup_type("Lk/Y;").unwrap();
            let x = s.lookup_type("Lp/X;").unwrap();
            let object = s.lookup_type("Ljava/lang/Object;").unwrap();
            let x_f = s.lookup_field(x, "f", k_y).unwrap();
            let x_g = s.lookup_field(x, "g", object).unwrap();
            let take = s.lookup_method_desc("Lp/W;->take(Lk/Y;)V").unwrap();
            let take2 = s
                .lookup_method_desc("Lp/W;->take2(Ljava/lang/Object;)V")
                .unwrap();
            let opts = DecompileOptions::default();
            let none = dexrs_decompile::plan(program, &opts, &Hooks::none());
            assert!(none.aliases().class(k_y).is_none(), "nothing to rename");
            let retarget = Wrapped(move |_: &Program<'_>, ir: &MethodIr, out: StageOutcome| {
                if ir.method != use_m {
                    return out;
                }
                let mut ir = ir.clone();
                for inst in &mut ir.insts {
                    match &mut inst.op {
                        Op::StaticGet { field, .. } if *field == x_g.into() => {
                            *field = x_f.into();
                        }
                        Op::Invoke { target, .. } if *target == InvokeTarget::Method(take2) => {
                            *target = InvokeTarget::Method(take);
                        }
                        _ => {}
                    }
                }
                StageOutcome::Cleaned {
                    ir,
                    record: MethodDeobf::default(),
                }
            });
            let hooks = Hooks {
                stage: Some(&retarget),
                ..Hooks::none()
            };
            let plan = dexrs_decompile::plan(program, &opts, &hooks);
            let stage = plan.stage().unwrap();
            assert!(stage.cleaned(use_m), "the cleaned IR verifies");
            let u = common::class_named(program, "p/U");
            assert_eq!(stage.added_refs().of(RefKey::Field(x_f)), [u]);
            assert_eq!(stage.added_refs().of(RefKey::Method(take)), [u]);
            let alias = plan.aliases().class(k_y).map(|a| a.simple.to_string());
            let k_y_id = common::class_named(program, "k/Y");
            assert_eq!(alias, Some(format!("C{}", k_y_id.0)), "k.Y is renamed");
            let mut sources = Vec::new();
            for unit in plan.unit_ids() {
                let out =
                    dexrs_decompile::decompile_unit(program, &plan, unit, &opts, &hooks).unwrap();
                assert!(out.obscured.is_empty(), "{:?}\n{}", out.obscured, out.text);
                sources.push((out.path.clone(), out.text));
            }
            let text_of = |name: &str| {
                &sources
                    .iter()
                    .find(|(p, _)| p.ends_with(name))
                    .unwrap_or_else(|| panic!("{name}: {sources:?}"))
                    .1
            };
            assert!(
                text_of("U.java").contains("W.take("),
                "{}",
                text_of("U.java")
            );
            let files: Vec<(&str, &str)> = sources
                .iter()
                .map(|(p, t)| (p.as_str(), t.as_str()))
                .collect();
            if let Some(r) = common::javac("obscured-by-stage", &files) {
                r.unwrap_or_else(|e| panic!("javac rejects:\n{sources:?}\n{e}"));
            }
        });
    }
}
