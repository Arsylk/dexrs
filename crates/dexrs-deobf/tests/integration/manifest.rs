//! The manifest of `docs/DEOBF.md` §13.2 (`fixtures/src/deobf/manifest.tsv`) on dexrs's export
//! of every variant of each row's set, with `-P string-decrypt.min-sdk=21` (§13.1):
//!
//! - every row that plugin stage 3 requires (stage 3, no `helper` flag; ROADMAP plugin stage
//!   3's acceptance), in each mode such rows name (`default`, `disabled`,
//!   `fold-helper-calls=false`);
//! - every row of plugin run P4 (stage `P4`: the first half of ROADMAP stage 4b, "4b is built in
//!   two plugin runs") that needs no JVM helper, in each mode it names (`default`, and
//!   `trust-statics=false` for the trust set of §13.1). The helper rows run where the helper
//!   lives, in `crates/dexrs/tests/deobf_oracle.rs`;
//! - every row of plugin run P5 (stage `P5`, the end of stage 4b) that needs no JVM helper, in
//!   each mode it names (`default`, `device-ranges`, `inline-forwarders=false`), with the
//!   sections it rests on (§4.8, §9, §10.1, §10.2, §10.6, §11): the opaque, scratch and
//!   stringfog rows the base listed as waiting, and the rows of the `forward` (§9) and `appkey`
//!   (§11.2, its rows without the mode) sets. The `appended-key-cipher` rows need the helper
//!   and run in `crates/dexrs/tests/deobf_oracle.rs`.
//!
//! A row whose site R8 folded on its own (`r8-folded`) tests nothing in the R8 variant and is
//! reported, not asserted, there. The tests also print, per variant, the stage's outcome
//! counts.

use super::common;

#[allow(
    clippy::print_stdout,
    clippy::unwrap_used,
    clippy::panic,
    clippy::indexing_slicing,
    reason = "test output and failures are the test's"
)]
mod tests {
    use std::collections::{BTreeMap, BTreeSet};
    use std::path::{Path, PathBuf};

    use dexrs_testkit::{DeobfManifestRow, DeobfRowMode, DeobfVariant};

    use super::common;

    /// What checking a list of rows found.
    #[derive(Default)]
    struct Checked {
        held: usize,
        vacuous: Vec<String>,
        failures: Vec<String>,
    }

    /// Checks `rows` on the export of every variant of their sets, each set exported once per
    /// variant and mode, under scratch directory `name`.
    fn check_rows(rows: &[&DeobfManifestRow], name: &str) -> Checked {
        let mut scratch = common::Scratch::new(name);
        let mut out = Checked::default();
        let modes: BTreeSet<String> = rows.iter().map(|r| r.mode.to_string()).collect();
        for mode_text in &modes {
            let mode_rows: Vec<&&DeobfManifestRow> = rows
                .iter()
                .filter(|r| &r.mode.to_string() == mode_text)
                .collect();
            let mode = &mode_rows[0].mode;
            let plugins = match common::try_plugin_options(mode) {
                Ok(p) => p,
                Err(e) => {
                    for r in &mode_rows {
                        out.failures.push(format!("{} ({mode}): {e}", r.id));
                    }
                    continue;
                }
            };
            let mut exports: BTreeMap<(String, DeobfVariant), PathBuf> = BTreeMap::new();
            for (set, variant, dex) in common::variants() {
                if !mode_rows.iter().any(|r| r.set == set.name()) {
                    continue;
                }
                let dir = scratch.join(format!("{mode}-{}{}", set.name(), variant.suffix()));
                let report = common::export(&dex, plugins.as_ref(), &dir).unwrap();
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
                exports.insert((set.name().to_owned(), variant), dir);
            }
            for row in &mode_rows {
                for variant in DeobfVariant::ALL {
                    let Some(dir) = exports.get(&(row.set.clone(), variant)) else {
                        continue;
                    };
                    check_one(row, variant, dir, &mut out);
                }
            }
        }
        if !out.failures.is_empty() {
            scratch.keep();
        }
        out
    }

    /// Checks one row on the export in `dir` of `variant`.
    fn check_one(row: &DeobfManifestRow, variant: DeobfVariant, dir: &Path, out: &mut Checked) {
        let path = common::class_file(dir, &row.class);
        let text =
            std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        let r8_vacuous = variant == DeobfVariant::R8 && row.r8_folded.is_some();
        match row.holds(&text) {
            Ok(true) => out.held += 1,
            Ok(false) if r8_vacuous => out.vacuous.push(format!("{} {}", row.id, variant.name())),
            Ok(false) => {
                let method = row
                    .method
                    .as_deref()
                    .and_then(|m| dexrs_testkit::deobf_method_source(&text, m))
                    .unwrap_or(&text);
                out.failures.push(format!(
                    "{} ({}, {}): {} {} {:?}\n{method}",
                    row.id,
                    row.mode,
                    variant.name(),
                    row.kind.name(),
                    row.text,
                    row.method
                ));
            }
            Err(e) => out.failures.push(format!(
                "{} ({}, {}): {e}",
                row.id,
                row.mode,
                variant.name()
            )),
        }
    }

    fn report(label: &str, checked: &Checked) {
        println!(
            "{label}: {} row checks held; R8-folded rows not holding in r8: {:?}",
            checked.held, checked.vacuous
        );
        for f in &checked.failures {
            println!("FAILED {f}");
        }
        assert!(
            checked.failures.is_empty(),
            "{label}: {} manifest checks failed",
            checked.failures.len()
        );
    }

    #[test]
    fn stage_three_rows_hold_on_every_variant() {
        if common::class_set().is_none() {
            return;
        }
        let rows = dexrs_testkit::deobf_manifest().unwrap();
        let modes = [
            DeobfRowMode::Default,
            DeobfRowMode::Disabled,
            DeobfRowMode::Option {
                name: "fold-helper-calls".into(),
                value: "false".into(),
            },
        ];
        let required: Vec<&DeobfManifestRow> = rows
            .iter()
            .filter(|r| {
                modes
                    .iter()
                    .any(|m| r.stage == "3" && r.required("3", m, false))
            })
            .collect();
        report("manifest (stage 3)", &check_rows(&required, "manifest"));
    }

    /// The rows of plugin run P4 without the JVM helper, in every mode they name.
    #[test]
    fn p4_rows_hold_on_every_variant() {
        if common::class_set().is_none() {
            return;
        }
        let rows = dexrs_testkit::deobf_manifest().unwrap();
        let p4: Vec<&DeobfManifestRow> = rows
            .iter()
            .filter(|r| r.stage == "P4" && r.required("P4", &r.mode, false))
            .collect();
        let helper: Vec<&str> = rows
            .iter()
            .filter(|r| r.stage == "P4" && r.helper)
            .map(|r| r.id.as_str())
            .collect();
        println!(
            "P4 rows without the helper: {} ({} with trust-statics=false); with the helper (crates/dexrs/tests/deobf_oracle.rs): {helper:?}",
            p4.len(),
            p4.iter().filter(|r| r.mode == common::trust_off()).count()
        );
        report("manifest (P4)", &check_rows(&p4, "manifest-p4"));
    }

    /// The rows of plugin run P5 without the JVM helper, in every mode they name; the helper
    /// rows (the `appended-key-cipher` mode) are listed.
    #[test]
    fn p5_rows_hold_on_every_variant() {
        if common::class_set().is_none() {
            return;
        }
        let rows = dexrs_testkit::deobf_manifest().unwrap();
        let p5: Vec<&DeobfManifestRow> = rows
            .iter()
            .filter(|r| r.stage == "P5" && r.required("P5", &r.mode, false))
            .collect();
        for r in rows.iter().filter(|r| r.stage == "P5") {
            assert!(!r.waits_for().is_empty(), "{}: names no P5 section", r.id);
        }
        let helper: Vec<&str> = rows
            .iter()
            .filter(|r| r.stage == "P5" && r.helper)
            .map(|r| r.id.as_str())
            .collect();
        let per_mode: BTreeMap<String, usize> = p5.iter().fold(BTreeMap::new(), |mut m, r| {
            *m.entry(r.mode.to_string()).or_default() += 1;
            m
        });
        println!(
            "P5 rows without the helper: {} {per_mode:?}; with the helper (crates/dexrs/tests/deobf_oracle.rs): {helper:?}",
            p5.len()
        );
        report("manifest (P5)", &check_rows(&p5, "manifest-p5"));
    }

    /// The plugin's own forwarding-wrapper example, `sb.append(dec(a, b)).append(s)`
    /// (`fw.W.chain`, `docs/DEOBF.md` §9), per variant: d8 `--debug` passes each parameter
    /// once and the call is inlined (`Dec.dec(0, 9)` folds in `fw.Use.chained`); d8
    /// `--release` and R8 know that `append` returns its receiver and use `sb` three times
    /// (two appends and the return), so "every parameter used exactly once" does not hold and
    /// the call stays. Not a manifest row: a row holds on every variant.
    #[test]
    fn the_plugins_chained_wrapper_is_inlined_only_where_each_parameter_is_used_once() {
        if common::class_set().is_none() {
            return;
        }
        let plugins = common::plugin_options(&DeobfRowMode::Default).unwrap();
        let scratch = common::Scratch::new("manifest-chain");
        let set = dexrs_testkit::DeobfSet::new("forward");
        let mut failures = Vec::new();
        for variant in DeobfVariant::ALL {
            let dir = scratch.join(variant.name());
            common::export(&set.dex(variant), Some(&plugins), &dir).unwrap();
            let text = std::fs::read_to_string(common::class_file(&dir, "fw.Use")).unwrap();
            let method = dexrs_testkit::deobf_method_source(&text, "chained")
                .unwrap()
                .to_owned();
            let code = dexrs_testkit::deobf_strip_comments(&method);
            let inlined = !code.contains("W.chain(") && code.contains("\"forwarded\"");
            let want = variant == DeobfVariant::Debug;
            println!(
                "fw.Use.chained {}: {}",
                variant.name(),
                if inlined { "inlined" } else { "kept" }
            );
            if inlined != want {
                failures.push(format!("{}:\n{method}", variant.name()));
            }
        }
        assert!(failures.is_empty(), "{failures:?}");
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
    /// stage 3, P4 and P5, mode `default`, no helper, checked with a stage whose facts are
    /// empty.
    /// Reported, not asserted: an empty fact set is sound but folds no program static and no
    /// class's initialisation is init-pure. The trust set's `default` rows that fold a table
    /// must be among them.
    #[test]
    fn rows_that_rest_on_the_facts() {
        if common::class_set().is_none() {
            return;
        }
        let rows = dexrs_testkit::deobf_manifest().unwrap();
        let required: Vec<_> = rows
            .iter()
            .filter(|r| r.required("P5", &DeobfRowMode::Default, false))
            .collect();
        let plugins = common::plugin_options(&DeobfRowMode::Default).unwrap();
        let hooks = dexrs_decompile::Hooks {
            plugins: vec![(dexrs_deobf::ID, dexrs_deobf::VERSION)],
            stage: Some(&NO_FACTS),
            ..dexrs_decompile::Hooks::none()
        };
        let scratch = common::Scratch::new("manifest-nofacts");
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
        for id in ["trust-01", "trust-05", "trust-09", "trust-11", "trust-19"] {
            assert!(
                failing.iter().any(|f| f.starts_with(&format!("{id} "))),
                "{id} folds a static table: it must rest on the facts"
            );
        }
    }

    #[test]
    fn a_scratch_directory_is_removed_unless_the_test_fails() {
        let kept = std::panic::catch_unwind(|| {
            let dir = common::Scratch::new("guard-failing");
            std::fs::write(dir.join("f"), "x").unwrap();
            std::panic::panic_any(dir.to_path_buf());
        })
        .err()
        .and_then(|p| p.downcast::<PathBuf>().ok())
        .unwrap();
        assert!(kept.join("f").is_file(), "{} is kept", kept.display());
        std::fs::remove_dir_all(&*kept).unwrap();
        let mut dir = common::Scratch::new("guard-kept");
        dir.keep();
        let path = dir.to_path_buf();
        drop(dir);
        assert!(path.is_dir(), "keep() keeps {}", path.display());
        std::fs::remove_dir_all(&path).unwrap();
        let dir = common::Scratch::new("guard-passing");
        std::fs::write(dir.join("f"), "x").unwrap();
        let path = dir.to_path_buf();
        drop(dir);
        assert!(!path.exists(), "{} is removed", path.display());
    }
}
