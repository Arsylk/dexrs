//! The counts of plugin run P5's rules on the six corpora (`docs/ROADMAP.md`, "P5 also takes five
//! rewrites past the jadx golden"; the run's acceptance, `.orchestration/plugins/prompts.mjs`
//! `STAGE_ACCEPT.P5`): `hink` and `mobywatel` (`DEXRS_APKS`) and the four obfuscated samples
//! (`DEXRS_DEOBF_SAMPLES`: `com.mistral.jon`, `CrackMe_OLLVM`, `AliCrackme_1`, `gemalto`), each
//! exported by the `dexrs` binary as users run it, `min-sdk` 21, with the JVM helper when a JDK
//! is present:
//!
//! | config | plugin | tidy |
//! |---|---|---|
//! | `plain` | none | on |
//! | `plain-no-tidy` | none | `--no-tidy` |
//! | `sd` | `string-decrypt` | on |
//! | `sd-no-tidy` | `string-decrypt` | `--no-tidy` |
//! | `sd-ranges` | `string-decrypt`, `device-ranges=true` | on |
//! | `sd-appkey` | `string-decrypt`, `appended-key-cipher=true` | on |
//!
//! For each export it prints:
//! - the stage's rules from `report.json` (`string-decrypt` configs): the folds per category
//!   (`inlined-wrapper` §9, `out-param` §10.1, `assumption` §11, `pipeline`, and the rest), the
//!   sites the assumption modes would fold and §11.2's discards, the refusals, the outcomes,
//!   every count the facts report about junk and parity statics (§4.8, §10.3) and singletons
//!   (§10.6), and the methods at tier 1 or 2;
//! - what the five rewrites remove, counted in the exported Java (comments, and for all but
//!   the first the contents of literals, left out): 1 `Class.forName("<constant>");` as a
//!   statement; 2 `getField(` and `getDeclaredField(` lookups and `.get(null)` reads; 3
//!   remainders by 1 or -1 and mask comparisons with a constant result; 4 statements that call
//!   only a box's or `String`'s `valueOf` or a method of a string literal (a proxy: an unused
//!   pure expression is not recognisable in text); 5 `(Object)` casts and `(String) "` casts of
//!   string literals; and the `if (false) {` guards.
//!
//! The test needs a base: `DEXRS_BASE_CLI` naming another build of `dexrs`, or else the run's
//! base where it is (`target-shared/p4c-base/dexrs`, P4c's release CLI); without either it says
//! so and skips (the counts alone gate nothing). Every export is made with the base too, the counts are printed
//! side by side, `if (false) {` guards must be no more than the base's (P4c's acceptance kept
//! by P5), and for each rewrite up to [`SAMPLES`] files whose count fell are listed with the
//! base's lines, for reading side by side; with `DEXRS_P5_SITES` naming a directory the two
//! files of each listed site are copied there (`<corpus>/<config>/<rewrite>/<file>.{base,new}`).
//! Exports are removed once counted. `DEXRS_EXPORT_THREADS` sets `--threads`.
//! `DEXRS_P5_CORPORA` and `DEXRS_P5_CONFIGS` (comma-separated) keep only the corpora whose file
//! name contains one of the words, and only the configs so named, for a run in parts; unset,
//! every corpus and config runs.
//!
//! Env-gated and `#[ignore]`d (`scripts/check.sh --apk`); a corpus that is not there is said
//! and skipped.

#![cfg(feature = "string-decrypt")]
#![allow(
    clippy::print_stdout,
    clippy::print_stderr,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::too_many_lines,
    reason = "test output and failures are the test's"
)]

mod deobf_common;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use dexrs_testkit::JsonValue;

/// How many files per rewrite, corpus and config the comparison with the base lists.
const SAMPLES: usize = 5;

/// The `min-sdk` of every corpus: the samples' (`deobf_samples.rs`, `deobf_crackme.rs`) and the
/// real applications' runs of plugin runs P4 and P4c.
const MIN_SDK: u32 = 21;

/// The text counts of one export (or one file).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Counts {
    /// Rewrite 1: `Class.forName("<constant>");` statements.
    forname_stmt: usize,
    /// Rewrite 2: `getField(` and `getDeclaredField(`.
    get_field: usize,
    /// Rewrite 2: `.get(null)`.
    get_null: usize,
    /// Rewrite 3: remainders by 1 or -1.
    rem_one: usize,
    /// Rewrite 3: mask comparisons with a constant result.
    mask_compare: usize,
    /// Rewrite 4 (proxy): statements of only a box's or `String`'s `valueOf`, or a call on a
    /// string literal.
    pure_stmt: usize,
    /// Rewrite 5: `(Object)` casts.
    object_casts: usize,
    /// Rewrite 5: `(String) "` casts of literals.
    literal_casts: usize,
    /// `if (false) {` guards.
    false_guards: usize,
    /// Lines of Java.
    lines: usize,
}

impl Counts {
    /// The rewrites' counts by name, in order.
    fn rewrites(&self) -> [(&'static str, usize); 9] {
        [
            ("1-forname-stmt", self.forname_stmt),
            ("2-getfield", self.get_field),
            ("2-get-null", self.get_null),
            ("3-rem-one", self.rem_one),
            ("3-mask-compare", self.mask_compare),
            ("4-pure-stmt", self.pure_stmt),
            ("5-object-cast", self.object_casts),
            ("5-literal-cast", self.literal_casts),
            ("guards", self.false_guards),
        ]
    }

    fn add(&mut self, o: &Self) {
        self.forname_stmt += o.forname_stmt;
        self.get_field += o.get_field;
        self.get_null += o.get_null;
        self.rem_one += o.rem_one;
        self.mask_compare += o.mask_compare;
        self.pure_stmt += o.pure_stmt;
        self.object_casts += o.object_casts;
        self.literal_casts += o.literal_casts;
        self.false_guards += o.false_guards;
        self.lines += o.lines;
    }
}

/// Whether trimmed statement `t` (code only) is rewrite 4's proxy: a statement whose value is
/// unused and that starts with a box's or `String`'s `valueOf` or a string literal's call.
fn pure_statement(t: &str) -> bool {
    const STARTS: [&str; 11] = [
        "Boolean.valueOf(",
        "Byte.valueOf(",
        "Short.valueOf(",
        "Character.valueOf(",
        "Integer.valueOf(",
        "Long.valueOf(",
        "Float.valueOf(",
        "Double.valueOf(",
        "String.valueOf(",
        "\"\".",
        "((String) \"\").",
    ];
    t.ends_with(");") && STARTS.iter().any(|s| t.starts_with(s))
}

/// The lines of `text` (one Java file) that hold an instance of `rewrite`, with their numbers.
fn rewrite_lines(text: &str, rewrite: &str) -> Vec<(usize, String)> {
    let code = deobf_common::code_only(text);
    let lit_lines: Vec<&str> = text.lines().collect();
    let mut out = Vec::new();
    for (i, line) in code.lines().enumerate() {
        let t = line.trim();
        let hit = match rewrite {
            "1-forname-stmt" => t.starts_with("Class.forName(\"") && t.ends_with("\");"),
            "2-getfield" => t.contains("getField(") || t.contains("getDeclaredField("),
            "2-get-null" => t.contains(".get(null)"),
            "3-rem-one" => deobf_common::remainders_by_one(t) > 0,
            "3-mask-compare" => deobf_common::constant_mask_comparisons(t) > 0,
            "4-pure-stmt" => pure_statement(t),
            "5-object-cast" => t.contains("(Object)"),
            "5-literal-cast" => t.contains("(String) \""),
            "guards" => t.contains("if (false) {"),
            _ => false,
        };
        if hit {
            out.push((
                i + 1,
                lit_lines.get(i).copied().unwrap_or("").trim().to_owned(),
            ));
        }
    }
    out
}

/// The counts of one Java file.
fn file_counts(text: &str) -> Counts {
    let plain = dexrs_testkit::deobf_strip_comments(text);
    let code = deobf_common::code_only(text);
    let mut c = Counts {
        lines: text.lines().count(),
        ..Counts::default()
    };
    for line in plain.lines() {
        let t = line.trim();
        if t.starts_with("Class.forName(\"") && t.ends_with("\");") {
            c.forname_stmt += 1;
        }
    }
    for line in code.lines() {
        let t = line.trim();
        c.get_field += t.matches("getField(").count() + t.matches("getDeclaredField(").count();
        c.get_null += t.matches(".get(null)").count();
        c.rem_one += deobf_common::remainders_by_one(t);
        c.mask_compare += deobf_common::constant_mask_comparisons(t);
        c.pure_stmt += usize::from(pure_statement(t));
        c.object_casts += t.matches("(Object)").count();
        c.literal_casts += t.matches("(String) \"").count();
        c.false_guards += t.matches("if (false) {").count();
    }
    c
}

/// One export counted: the totals, the counts per file, and the stage's numbers.
struct Measured {
    total: Counts,
    files: BTreeMap<String, Counts>,
    stage: Vec<(String, String)>,
    tier12: u64,
    seconds: f64,
}

/// Every numeric leaf of `v` whose path names `words`, as `path = n`.
fn leaves(v: &JsonValue, path: &str, words: &[&str], out: &mut Vec<(String, String)>) {
    match v {
        JsonValue::Object(members) => {
            for (k, x) in members {
                leaves(x, &format!("{path}.{k}"), words, out);
            }
        }
        x => {
            let lower = path.to_ascii_lowercase();
            if let Some(n) = x
                .as_u64()
                .filter(|_| words.iter().any(|w| lower.contains(w)))
            {
                out.push((path.to_owned(), n.to_string()));
            }
        }
    }
}

/// The stage's numbers of a report: folds, would-fold sites, refusals, outcomes, and the
/// facts' counts of junk, parity and singletons.
fn stage_numbers(report: &JsonValue) -> Vec<(String, String)> {
    let Some(stage) = report.get("stage") else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for k in ["folds", "would_fold", "refusals", "outcomes"] {
        if let Some(v) = stage.get(k) {
            out.push((k.to_owned(), v.to_json()));
        }
    }
    if let Some(f) = stage.get("facts") {
        leaves(f, "facts", &["junk", "parity", "singleton"], &mut out);
    }
    out
}

fn measure(e: &deobf_common::CliExport) -> Measured {
    let mut total = Counts::default();
    let mut files = BTreeMap::new();
    for (rel, text) in deobf_common::java_texts(&e.dir) {
        let c = file_counts(&text);
        total.add(&c);
        files.insert(rel, c);
    }
    Measured {
        total,
        files,
        stage: stage_numbers(&e.report),
        tier12: e.tier12(),
        seconds: e.seconds,
    }
}

/// The comma-separated words of environment variable `var`, `None` when it is unset or
/// empty.
fn env_words(var: &str) -> Option<Vec<String>> {
    let v = std::env::var(var).ok()?;
    let words: Vec<String> = v
        .split(',')
        .map(str::trim)
        .filter(|w| !w.is_empty())
        .map(str::to_owned)
        .collect();
    (!words.is_empty()).then_some(words)
}

/// The corpora that exist (name, path), less those `DEXRS_P5_CORPORA` leaves out.
fn corpora() -> Vec<(String, PathBuf)> {
    let keep = env_words("DEXRS_P5_CORPORA");
    let mut out = all_corpora();
    if let Some(words) = keep {
        out.retain(|(_, p)| {
            let file = p
                .file_name()
                .map(|f| f.to_string_lossy().into_owned())
                .unwrap_or_default();
            words.iter().any(|w| file.contains(w.as_str()))
        });
    }
    out
}

/// The corpora that exist: (name, path).
fn all_corpora() -> Vec<(String, PathBuf)> {
    let mut out = Vec::new();
    if let Some(apks) = std::env::var_os("DEXRS_APKS") {
        for p in std::env::split_paths(&apks) {
            if p.is_file() {
                let name = p
                    .file_stem()
                    .map(|s| s.to_string_lossy().into_owned())
                    .unwrap_or_default();
                out.push((name, p));
            } else {
                eprintln!("apk_deobf_p5_counts: {} is missing", p.display());
            }
        }
    } else {
        eprintln!("apk_deobf_p5_counts: DEXRS_APKS is not set");
    }
    if let Some(dir) = deobf_common::samples("apk_deobf_p5_counts") {
        for f in [
            "com.mistral.jon.classes.dex",
            "CrackMe_OLLVM.apk",
            "AliCrackme_1.apk",
            "gemalto.heavy-obfuscate6.dex",
        ] {
            let p = dir.join(f);
            if p.is_file() {
                out.push((f.to_owned(), p));
            } else {
                eprintln!("apk_deobf_p5_counts: {} is missing", p.display());
            }
        }
    }
    out
}

/// The configs: (label, `-P` settings or none for no plugin, `--no-tidy`).
fn configs() -> Vec<(&'static str, Option<Vec<String>>, bool)> {
    let sd = |extra: &[&str]| {
        let mut s = vec![format!("string-decrypt.min-sdk={MIN_SDK}")];
        s.extend(extra.iter().map(|x| (*x).to_owned()));
        Some(s)
    };
    vec![
        ("plain", None, false),
        ("plain-no-tidy", None, true),
        ("sd", sd(&[]), false),
        ("sd-no-tidy", sd(&[]), true),
        (
            "sd-ranges",
            sd(&["string-decrypt.device-ranges=true"]),
            false,
        ),
        (
            "sd-appkey",
            sd(&["string-decrypt.appended-key-cipher=true"]),
            false,
        ),
    ]
}

/// Prints the files of rewrite `rewrite` whose count fell from `base` to `new`, up to
/// [`SAMPLES`], with the base's lines; copies the two files to `sites` when given.
#[allow(clippy::too_many_arguments, reason = "one comparison's pieces")]
fn list_sites(
    label: &str,
    rewrite: &str,
    base: &Measured,
    new: &Measured,
    base_dir: &Path,
    new_dir: &Path,
    sites: Option<&Path>,
) {
    let count = |c: &Counts| {
        c.rewrites()
            .iter()
            .find(|(n, _)| *n == rewrite)
            .map_or(0, |(_, v)| *v)
    };
    let mut listed = 0;
    for (rel, b) in &base.files {
        if listed == SAMPLES {
            break;
        }
        let n = new.files.get(rel).map_or(0, count);
        if count(b) <= n {
            continue;
        }
        listed += 1;
        let text = std::fs::read_to_string(base_dir.join(rel)).unwrap_or_default();
        println!("  {label} {rewrite}: {rel}: base {} -> new {n}", count(b));
        for (line, t) in rewrite_lines(&text, rewrite).iter().take(3) {
            println!("    base:{line}: {t}");
        }
        if let Some(dir) = sites {
            let to = dir.join(label.replace(' ', "/")).join(rewrite);
            std::fs::create_dir_all(&to).unwrap();
            let flat = rel.replace('/', ".");
            let _ = std::fs::copy(base_dir.join(rel), to.join(format!("{flat}.base")));
            let _ = std::fs::copy(new_dir.join(rel), to.join(format!("{flat}.new")));
        }
    }
}

/// The build of `dexrs` to compare with: `DEXRS_BASE_CLI`, or else the base of plugin run P5
/// when it is there (`target-shared/p4c-base/dexrs`, P4c's release CLI, which the run's gate
/// compares with); `None` without either.
fn base_cli() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("DEXRS_BASE_CLI") {
        return Some(PathBuf::from(p));
    }
    let p = dexrs_testkit::workspace_root()
        .join("target-shared")
        .join("p4c-base")
        .join("dexrs");
    p.is_file().then_some(p)
}

#[test]
#[ignore = "reads DEXRS_APKS and DEXRS_DEOBF_SAMPLES; run by scripts/check.sh --apk"]
fn apk_deobf_p5_counts() {
    let corpora = corpora();
    if corpora.is_empty() {
        eprintln!("skipping apk_deobf_p5_counts: no corpus");
        return;
    }
    // Without a base build there is nothing to compare: the counts alone gate nothing. The
    // plugin's exports of these corpora are checked by `deobf_samples.rs`, `deobf_crackme.rs`
    // and `dexrs-deobf`'s `apk.rs`.
    let Some(base) = base_cli() else {
        eprintln!("skipping apk_deobf_p5_counts: no base build (DEXRS_BASE_CLI)");
        return;
    };
    let base_cli = Some(base);
    let tool = dexrs_testkit::jdkhelper().ok();
    let java = tool.map(|t| t.jdk().java.clone());
    let sites = std::env::var_os("DEXRS_P5_SITES").map(PathBuf::from);
    let this = PathBuf::from(deobf_common::bin());
    let out = deobf_common::Scratch::new("deobf-p5-counts");
    let cache = out.join("cache");
    println!(
        "apk_deobf_p5_counts: min-sdk {MIN_SDK}, helper {}, base {}",
        java.as_ref()
            .map_or_else(|| "none".to_owned(), |j| j.display().to_string()),
        base_cli
            .as_ref()
            .map_or_else(|| "none".to_owned(), |b| b.display().to_string())
    );
    let mut failures = Vec::new();
    let mut all: BTreeMap<(String, &str), (Counts, Option<Counts>)> = BTreeMap::new();
    let keep_configs = env_words("DEXRS_P5_CONFIGS");
    for (corpus, path) in &corpora {
        for (config, settings, no_tidy) in configs() {
            if keep_configs
                .as_ref()
                .is_some_and(|w| !w.iter().any(|c| c == config))
            {
                continue;
            }
            let label = format!("{corpus} {config}");
            let extra: Vec<&str> = if no_tidy {
                vec!["--no-tidy"]
            } else {
                Vec::new()
            };
            let java = settings.as_ref().and(java.as_deref());
            let new_dir = out.join("new");
            let new_e = deobf_common::cli_export_with(
                &this,
                path,
                &new_dir,
                None,
                settings.as_deref(),
                java,
                &cache,
                &extra,
            );
            let new = measure(&new_e);
            let base = base_cli.as_ref().map(|b| {
                let base_dir = out.join("base");
                let e = deobf_common::cli_export_with(
                    b,
                    path,
                    &base_dir,
                    None,
                    settings.as_deref(),
                    java,
                    &cache,
                    &extra,
                );
                (measure(&e), base_dir)
            });
            println!(
                "{label}: {} s, tier 1/2 {}{}",
                new.seconds,
                new.tier12,
                base.as_ref().map_or_else(String::new, |(b, _)| format!(
                    " (base {} s, tier 1/2 {})",
                    b.seconds, b.tier12
                ))
            );
            for (k, v) in &new.stage {
                println!("  {label} stage {k}: {v}");
            }
            if let Some((b, _)) = &base {
                for (k, v) in &b.stage {
                    println!("  {label} base stage {k}: {v}");
                }
            }
            for (name, n) in new.total.rewrites() {
                let was = base.as_ref().map(|(b, _)| {
                    b.total
                        .rewrites()
                        .iter()
                        .find(|(m, _)| *m == name)
                        .map_or(0, |(_, v)| *v)
                });
                println!(
                    "  {label} {name}: {n}{}",
                    was.map_or_else(String::new, |w| format!(" (base {w})"))
                );
            }
            if let Some((b, base_dir)) = &base {
                if new.total.false_guards > b.total.false_guards {
                    failures.push(format!(
                        "{label}: {} if (false) guards, more than the base's {}",
                        new.total.false_guards, b.total.false_guards
                    ));
                }
                for (name, _) in new.total.rewrites() {
                    if name != "guards" {
                        list_sites(&label, name, b, &new, base_dir, &new_dir, sites.as_deref());
                    }
                }
                let _ = std::fs::remove_dir_all(base_dir);
            }
            all.insert(
                (corpus.clone(), config),
                (new.total, base.as_ref().map(|(b, _)| b.total)),
            );
            let _ = std::fs::remove_dir_all(&new_dir);
        }
    }
    // The six corpora together, per config.
    let mut together: BTreeMap<&str, (Counts, Counts)> = BTreeMap::new();
    for ((_, config), (n, b)) in &all {
        let e = together.entry(config).or_default();
        e.0.add(n);
        if let Some(b) = b {
            e.1.add(b);
        }
    }
    for (config, (n, b)) in &together {
        println!(
            "all corpora {config}: {:?}{}",
            n.rewrites(),
            if base_cli.is_some() {
                format!(" (base {:?})", b.rewrites())
            } else {
                String::new()
            }
        );
    }
    for f in &failures {
        println!("FAILED {f}");
    }
    assert!(failures.is_empty(), "{} failures", failures.len());
}

#[test]
fn rewrites_are_counted_in_text() {
    let text = "class C {\n    void m() {\n        Class.forName(\"k2015.a1.Check\");\n        Class c = Class.forName(\"x\");\n        Field f = MathContext.class.getField((String) \"DECIMAL64\");\n        Object o = f.get(null);\n        if (i % 1 != 0 && (h & 0xF) < 0) {\n        }\n        Boolean.valueOf(\"4680\".equals(s)).booleanValue();\n        BigDecimal b = (BigDecimal) (Object) x;\n        if (false) {\n            throw (Exception) null;\n        }\n        // Class.forName(\"y\"); (Object) % 1\n    }\n}\n";
    let c = file_counts(text);
    assert_eq!(
        c,
        Counts {
            forname_stmt: 1,
            get_field: 1,
            get_null: 1,
            rem_one: 1,
            mask_compare: 1,
            pure_stmt: 1,
            object_casts: 1,
            literal_casts: 1,
            false_guards: 1,
            lines: 16,
        }
    );
    assert_eq!(rewrite_lines(text, "1-forname-stmt").len(), 1);
    assert_eq!(rewrite_lines(text, "5-object-cast")[0].0, 10);
    assert!(pure_statement("Integer.valueOf(i).intValue();"));
    assert!(!pure_statement("x = Integer.valueOf(i);"));
}
