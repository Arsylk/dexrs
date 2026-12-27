//! The whole-program facts plugin run P5 adds (`docs/DEOBF.md` §4.8 junk and parity-only
//! statics, §10.3 through it, and §10.6 frozen singletons), counted on the six corpora: the
//! real applications of `DEXRS_APKS` (hink, mobywatel) and the obfuscated samples of
//! `DEXRS_DEOBF_SAMPLES` (`com.mistral.jon`, `CrackMe_OLLVM`, `AliCrackme_1`, `gemalto`),
//! `min-sdk` 21, with `trust-statics` on and off, and on the deobf fixtures. The facts are
//! computed as the plan computes them (`docs/DEOBF.md` §1.3: `scan` over every class in
//! parallel on its own `Budgets::deobf_plan`, then `merge` once on another; other methods lifted
//! on `Budgets::lift`), with the embedded framework class set and no JVM helper, since the
//! plan does not expose its facts. Reported for the gate (the corpus harness of the run's
//! acceptance; `crates/dexrs/tests/deobf_p5_counts.rs` counts the rules' effects in the
//! exports): the junk statics, the parity-only statics by parity, the kinds that rest on
//! `trust-statics`, the frozen singletons, and the times. Env-gated and `#[ignore]`d
//! (`scripts/check.sh --apk`).
//!
//! `p5_facts_on_the_fixtures` prints the same counts on every deobf fixture variant, with the
//! kinds of `op.Guarded`'s counters (`$10`, `$11`, and the negatives `$12`, whose value `peek`
//! hands out, and `$20`/`$21`, whose parity `bump` breaks) and the frozen singletons
//! (`op.Sbox.INSTANCE`; `op.Leaky.INSTANCE`, whose table `poke` rewrites): reported, since
//! facts5's tests pin them (`tests/junk*.rs`, `tests/singleton*.rs`).

use super::common;

#[allow(
    clippy::print_stdout,
    clippy::print_stderr,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    reason = "test output and failures are the test's"
)]
mod tests {
    use std::path::{Path, PathBuf};
    use std::time::Instant;

    use dexrs_container::Artifact;
    use dexrs_decompile::Budgets;
    use dexrs_deobf::{EvalFacts, StaticKind};
    use dexrs_ir::{Fuel, MethodIr};
    use dexrs_model::{ClassId, ClassSet, MethodId, Program};
    use dexrs_plugin::{IrStage, PluginOptions, StageCx};
    use rayon::prelude::*;

    use super::common;

    /// The facts' counts of one program.
    #[derive(Debug, Default, PartialEq, Eq)]
    struct FactCounts {
        junk: usize,
        parity_odd: usize,
        parity_even: usize,
        /// Kinds that rest on a `trust-statics` rule.
        kinds_on_trust: usize,
        singletons: usize,
    }

    /// Computes the stage's facts of `program` with `opts`, as the plan does, and runs `f` on
    /// them.
    fn with_facts<R>(
        program: &Program<'_>,
        opts: &PluginOptions,
        f: impl FnOnce(&EvalFacts) -> R,
    ) -> R {
        let budgets = Budgets::DEFAULT;
        let stage = &dexrs_deobf::PLUGIN;
        let lift = move |m: MethodId, fuel: &mut Fuel| -> Option<MethodIr> {
            let mut own = Fuel::new(budgets.lift);
            let ir = dexrs_lift::lift_method(program, m, &mut own).ok();
            fuel.consume(budgets.lift.saturating_sub(own.remaining()))
                .ok()?;
            ir
        };
        let cx = StageCx {
            opts,
            jdk: None,
            pipelines: None,
            lift: &lift,
        };
        let classes: Vec<ClassId> = program.classes().map(|c| c.id).collect();
        let scans = classes
            .par_iter()
            .map(|&c| stage.scan(program, c, &cx, &mut Fuel::new(budgets.deobf_plan)))
            .collect();
        let facts = stage.merge(program, scans, &cx, &mut Fuel::new(budgets.deobf_plan));
        let facts = facts
            .as_any()
            .downcast_ref::<EvalFacts>()
            .expect("the plugin's facts");
        f(facts)
    }

    fn counts(facts: &EvalFacts) -> FactCounts {
        let mut c = FactCounts::default();
        for (field, kind) in facts.static_kinds() {
            match kind {
                StaticKind::Junk => c.junk += 1,
                StaticKind::Parity(true) => c.parity_odd += 1,
                StaticKind::Parity(false) => c.parity_even += 1,
            }
            c.kinds_on_trust += usize::from(facts.kind_trust(field).is_some());
        }
        c.singletons = facts.singletons().len();
        c
    }

    /// The program of `path` with `framework`, loaded as the CLI loads it.
    fn load<R>(path: &Path, framework: &ClassSet, f: impl FnOnce(&Program<'_>) -> R) -> R {
        let artifact = Artifact::open(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        let entries = common::entries(&artifact);
        let program = common::program(&entries, Some(framework));
        f(&program)
    }

    /// The corpora that exist: (name, path).
    fn corpora() -> Vec<(String, PathBuf)> {
        let mut out = Vec::new();
        match std::env::var_os("DEXRS_APKS") {
            Some(apks) => {
                for p in std::env::split_paths(&apks) {
                    if p.is_file() {
                        let name = p
                            .file_stem()
                            .map(|s| s.to_string_lossy().into_owned())
                            .unwrap_or_default();
                        out.push((name, p));
                    } else {
                        eprintln!("apk_deobf_p5_facts: {} is missing", p.display());
                    }
                }
            }
            None => eprintln!("apk_deobf_p5_facts: DEXRS_APKS is not set"),
        }
        match std::env::var_os("DEXRS_DEOBF_SAMPLES") {
            Some(dir) => {
                for f in [
                    "com.mistral.jon.classes.dex",
                    "CrackMe_OLLVM.apk",
                    "AliCrackme_1.apk",
                    "gemalto.heavy-obfuscate6.dex",
                ] {
                    let p = PathBuf::from(&dir).join(f);
                    if p.is_file() {
                        out.push((f.to_owned(), p));
                    } else {
                        eprintln!("apk_deobf_p5_facts: {} is missing", p.display());
                    }
                }
            }
            None => eprintln!("apk_deobf_p5_facts: DEXRS_DEOBF_SAMPLES is not set"),
        }
        out
    }

    #[test]
    #[ignore = "reads DEXRS_APKS and DEXRS_DEOBF_SAMPLES; run by scripts/check.sh --apk"]
    fn apk_deobf_p5_facts() {
        let corpora = corpora();
        if corpora.is_empty() {
            eprintln!("skipping apk_deobf_p5_facts: no corpus");
            return;
        }
        let framework = dexrs_decompile::embedded_framework().unwrap();
        for (name, path) in &corpora {
            load(path, &framework, |program| {
                for (label, extra) in [
                    ("trust-statics", &[][..]),
                    ("strict", &["string-decrypt.trust-statics=false"][..]),
                ] {
                    let opts = common::stage_options(extra);
                    let started = Instant::now();
                    let c = with_facts(program, &opts, counts);
                    println!(
                        "{name} {label}: {c:?} ({:.1} s, {} classes)",
                        started.elapsed().as_secs_f64(),
                        program.classes().count()
                    );
                }
            });
        }
    }

    /// The field of class `class` (dotted) named `name` in `program`.
    fn field(program: &Program<'_>, class: &str, name: &str) -> dexrs_model::FieldId {
        let desc = format!("L{};", class.replace('.', "/"));
        let s = program.symbols();
        s.field_ids()
            .find(|&f| {
                let sym = s.field(f);
                s.type_desc(sym.class) == desc && s.string(sym.name) == name
            })
            .unwrap_or_else(|| panic!("no field {class}.{name}"))
    }

    #[test]
    fn p5_facts_on_the_fixtures() {
        let Some(set) = common::class_set() else {
            return;
        };
        for (s, variant, dex) in common::variants() {
            let opts = common::stage_options(&[]);
            load(&dex, set, |program| {
                let (c, kinds, frozen) = with_facts(program, &opts, |facts| {
                    let kinds: Vec<(String, Option<StaticKind>)> = if s.name() == "opaque" {
                        ["$10", "$11", "$12", "$20", "$21"]
                            .iter()
                            .map(|n| {
                                (
                                    (*n).to_owned(),
                                    facts.static_kind(field(program, "op.Guarded", n)),
                                )
                            })
                            .collect()
                    } else {
                        Vec::new()
                    };
                    let syms = program.symbols();
                    let frozen: Vec<String> = facts
                        .singletons()
                        .map(|(f, _, _)| {
                            let sym = syms.field(f);
                            format!("{}.{}", syms.type_desc(sym.class), syms.string(sym.name))
                        })
                        .collect();
                    (counts(facts), kinds, frozen)
                });
                println!(
                    "{} {}: {c:?} kinds {kinds:?} singletons {frozen:?}",
                    s.name(),
                    variant.name()
                );
            });
        }
    }
}
