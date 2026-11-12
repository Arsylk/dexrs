//! The manifest of `docs/DEOBF.md` §13.2 (`fixtures/src/deobf/manifest.tsv`): every row that
//! plugin stage 3 requires (stage 3, mode `default`, no `helper` flag; ROADMAP plugin stage
//! 3's acceptance) holds on dexrs's export of every variant of its set, with
//! `-P string-decrypt.min-sdk=21` (§13.1). The stage-3 rows of the other modes (`disabled`,
//! `fold-helper-calls=false`) are checked the same way. A row whose site R8 folded on its own
//! (`r8-folded`) tests nothing in the R8 variant and is reported, not asserted, there.
//!
//! The test also prints, per variant, the stage's outcome counts and the methods it cleaned,
//! refused or left unchanged with refusals, for the report of the run.

mod common;

#[allow(
    clippy::print_stdout,
    clippy::unwrap_used,
    clippy::panic,
    clippy::indexing_slicing,
    reason = "test output and failures are the test's"
)]
mod tests {
    use std::collections::BTreeMap;

    use dexrs_testkit::{DeobfRowMode, DeobfVariant};

    use super::common;

    #[test]
    fn stage_three_rows_hold_on_every_variant() {
        if common::class_set().is_none() {
            return;
        }
        let rows = dexrs_testkit::deobf_manifest().unwrap();
        let jdk = false;
        let modes = [
            DeobfRowMode::Default,
            DeobfRowMode::Disabled,
            DeobfRowMode::Option {
                name: "fold-helper-calls".into(),
                value: "false".into(),
            },
        ];
        let scratch = common::scratch("manifest");
        let mut failures: Vec<String> = Vec::new();
        let mut checked = 0usize;
        let mut vacuous = Vec::new();
        for mode in &modes {
            let required: Vec<_> = rows.iter().filter(|r| r.required("3", mode, jdk)).collect();
            if required.is_empty() {
                continue;
            }
            let plugins = common::plugin_options(mode);
            // Export each set once per variant in this mode.
            let mut exports: BTreeMap<(String, DeobfVariant), std::path::PathBuf> = BTreeMap::new();
            for (set, variant, dex) in common::variants() {
                if !required.iter().any(|r| r.set == set.name()) {
                    continue;
                }
                let out = scratch.join(format!("{mode}-{}{}", set.name(), variant.suffix()));
                let report = common::export(&dex, plugins.as_ref(), &out).unwrap();
                if let Some(stage) = &report.stage {
                    let outcomes = stage
                        .get("outcomes")
                        .map(dexrs_testkit::JsonValue::to_json)
                        .unwrap_or_default();
                    println!(
                        "{mode} {} {}: outcomes {outcomes}",
                        set.name(),
                        variant.name()
                    );
                }
                exports.insert((set.name().to_owned(), variant), out);
            }
            for row in &required {
                for variant in DeobfVariant::ALL {
                    let Some(out) = exports.get(&(row.set.clone(), variant)) else {
                        continue;
                    };
                    let path = common::class_file(out, &row.class);
                    let text = std::fs::read_to_string(&path)
                        .unwrap_or_else(|e| panic!("{}: {e}", path.display()));
                    let held = row.holds(&text);
                    let r8_vacuous = variant == DeobfVariant::R8 && row.r8_folded.is_some();
                    match held {
                        Ok(true) => checked += 1,
                        Ok(false) if r8_vacuous => {
                            vacuous.push(format!("{} {}", row.id, variant.name()));
                        }
                        Ok(false) => {
                            let method = row
                                .method
                                .as_deref()
                                .and_then(|m| dexrs_testkit::deobf_method_source(&text, m))
                                .unwrap_or(&text);
                            failures.push(format!(
                                "{} ({mode}, {}): {} {} {:?}\n{method}",
                                row.id,
                                variant.name(),
                                row.kind.name(),
                                row.text,
                                row.method
                            ));
                        }
                        Err(e) => {
                            failures.push(format!("{} ({mode}, {}): {e}", row.id, variant.name()));
                        }
                    }
                }
            }
        }
        println!(
            "manifest: {checked} row checks held; R8-folded rows not holding in r8: {vacuous:?}"
        );
        for f in &failures {
            println!("FAILED {f}");
        }
        assert!(
            failures.is_empty(),
            "{} manifest checks failed",
            failures.len()
        );
    }

    /// The stage with empty facts: `scan` and `merge` know nothing, `clean`, `notes` and
    /// `report` are the plugin's.
    struct NoFacts;

    impl dexrs_plugin::IrStage for NoFacts {
        fn scan(
            &self,
            _: &dexrs_model::Program<'_>,
            _: dexrs_model::ClassId,
            _: &dexrs_plugin::StageCx<'_>,
            _: &mut dexrs_ir::Fuel,
        ) -> dexrs_plugin::ClassScan {
            dexrs_plugin::ClassScan(Box::new(()))
        }

        fn merge(
            &self,
            _: &dexrs_model::Program<'_>,
            _: Vec<dexrs_plugin::ClassScan>,
            _: &dexrs_plugin::StageCx<'_>,
            _: &mut dexrs_ir::Fuel,
        ) -> Box<dyn dexrs_plugin::StageFacts> {
            Box::new(dexrs_deobf::EvalFacts::new())
        }

        fn clean(
            &self,
            p: &dexrs_model::Program<'_>,
            f: &dyn dexrs_plugin::StageFacts,
            ir: &dexrs_ir::MethodIr,
            cx: &dexrs_plugin::StageCx<'_>,
            fuel: &mut dexrs_ir::Fuel,
        ) -> dexrs_plugin::StageOutcome {
            dexrs_plugin::IrStage::clean(&dexrs_deobf::PLUGIN, p, f, ir, cx, fuel)
        }

        fn notes(
            &self,
            r: &dexrs_plugin::MethodDeobf,
            o: &dexrs_plugin::PluginOptions,
        ) -> Vec<Box<str>> {
            dexrs_plugin::IrStage::notes(&dexrs_deobf::PLUGIN, r, o)
        }

        fn report(
            &self,
            p: &dexrs_model::Program<'_>,
            f: &dyn dexrs_plugin::StageFacts,
            m: &[(dexrs_model::MethodId, dexrs_plugin::StageMethod<'_>)],
            cx: &dexrs_plugin::StageCx<'_>,
        ) -> dexrs_plugin::StageReport {
            dexrs_plugin::IrStage::report(&dexrs_deobf::PLUGIN, p, f, m, cx)
        }
    }

    static NO_FACTS: NoFacts = NoFacts;

    /// Which required rows rest on the whole-program facts (`docs/DEOBF.md` §4): the rows of
    /// stage 3, mode `default`, checked with a stage whose facts are empty. Reported, not
    /// asserted: an empty fact set is sound but folds no program static and no class's
    /// initialisation is init-pure.
    #[test]
    fn rows_that_rest_on_the_facts() {
        if common::class_set().is_none() {
            return;
        }
        let rows = dexrs_testkit::deobf_manifest().unwrap();
        let required: Vec<_> = rows
            .iter()
            .filter(|r| r.required("3", &DeobfRowMode::Default, false))
            .collect();
        let plugins = common::plugin_options(&DeobfRowMode::Default).unwrap();
        let hooks = dexrs_decompile::Hooks {
            plugins: vec![(dexrs_deobf::ID, dexrs_deobf::VERSION)],
            stage: Some(&NO_FACTS),
            ..dexrs_decompile::Hooks::none()
        };
        let scratch = common::scratch("manifest-nofacts");
        let mut failing: Vec<String> = Vec::new();
        for (set, variant, dex) in common::variants() {
            if !required.iter().any(|r| r.set == set.name()) {
                continue;
            }
            let out = scratch.join(format!("{}{}", set.name(), variant.suffix()));
            let artifact = dexrs_container::Artifact::open(&dex).unwrap();
            let entries = common::entries(&artifact);
            let program = common::program(&entries, common::class_set());
            let opts = common::decompile_options(Some(&plugins));
            let plan = dexrs_decompile::plan(&program, &opts, &hooks);
            std::fs::create_dir_all(&out).unwrap();
            let report = dexrs_decompile::export(&program, &plan, &out, &opts, &hooks);
            assert!(report.errors.is_empty(), "{:?}", report.errors);
            for row in required.iter().filter(|r| r.set == set.name()) {
                let text = std::fs::read_to_string(common::class_file(&out, &row.class)).unwrap();
                if variant == DeobfVariant::R8 && row.r8_folded.is_some() {
                    continue;
                }
                if row.holds(&text) != Ok(true) {
                    let id = format!("{} ({})", row.id, variant.name());
                    if !failing.contains(&id) {
                        failing.push(id);
                    }
                }
            }
        }
        println!("rows that fail without the facts: {failing:?}");
    }
}
