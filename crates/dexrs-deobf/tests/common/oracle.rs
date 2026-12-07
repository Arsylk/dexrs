//! The probe, recompile and execute steps of the deobfuscation oracle (`docs/DEOBF.md` §13.2,
//! §13.3), shared by `dexrs-deobf`'s `tests/oracle.rs` (the JVM helper off) and `dexrs`'s
//! `tests/deobf_oracle.rs` (the helper on, which includes this file by path, since one crate's
//! tests cannot depend on another's). It needs nothing but the test kit and the standard
//! library.
//!
//! - [`probe_both_locales`]: `javacheck probe` of fold records under `en_US` and `tr_TR`.
//! - [`recompile`]: an export recompiled with javac against `android.jar`, removing each unit
//!   javac rejects, then against the originals too.
//! - [`exec_side`] and [`judge`]: `javacheck exec` of the originals against a recompiled
//!   export, and the verdict on the stage-on run against the stage-off run of the same set:
//!   no difference the stage-off run does not show with the same content, apart from the
//!   wrong folds the set makes on purpose with `trust-statics` on
//!   (`DeobfSet::expected_violations`), each of which must show, as pinned, where the
//!   stage-off run does not show it.

#![allow(
    dead_code,
    reason = "each test crate uses a different part of the helpers"
)]
#![allow(
    clippy::print_stdout,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    reason = "test support: failures are the test's"
)]

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::time::Duration;

use dexrs_testkit::{
    DeobfExecOptions, DeobfExecSet, DeobfLocale, DeobfProbeInput, DeobfProbeRecord, DeobfSet,
    DeobfViolation, Javacheck, JsonValue,
};

/// What one export recompiled to.
pub struct Recompiled {
    /// The class directory.
    pub classes: PathBuf,
    /// The units javac rejected, as dotted top-level class names.
    pub removed: Vec<String>,
}

/// The units javac rejected in the stage-on export `on` that it accepted in the stage-off
/// export `off`: the stage made them uncompilable, a failure of the oracle (their methods
/// would otherwise run as the originals and go unchecked).
pub fn units_the_stage_broke<'a>(on: &'a Recompiled, off: &Recompiled) -> Vec<&'a String> {
    on.removed
        .iter()
        .filter(|u| !off.removed.contains(u))
        .collect()
}

/// Every `.java` file under `dir`, by path relative to it.
pub fn java_units(dir: &Path) -> BTreeMap<String, PathBuf> {
    let mut out = BTreeMap::new();
    let mut work = vec![dir.to_path_buf()];
    while let Some(d) = work.pop() {
        let Ok(rd) = std::fs::read_dir(&d) else {
            continue;
        };
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() {
                work.push(p);
            } else if p.extension().is_some_and(|x| x == "java") {
                let rel = p.strip_prefix(dir).unwrap().display().to_string();
                out.insert(rel, p);
            }
        }
    }
    out
}

fn strs(paths: &[PathBuf]) -> JsonValue {
    JsonValue::Array(
        paths
            .iter()
            .map(|p| JsonValue::str(&p.display().to_string()))
            .collect(),
    )
}

/// Recompiles the units `units` (relative path to source file): rounds against `android.jar`
/// that remove each unit javac reports an error in, then a final compile against the
/// originals and `android.jar` (`docs/DECOMPILE.md` §13.2's protocol as the Phase 3 oracles
/// run it).
pub fn recompile(
    jc: &Javacheck,
    units: BTreeMap<String, PathBuf>,
    jar: &Path,
    originals: &Path,
    out: &Path,
) -> Recompiled {
    // Java 25 when the export's report lists a unit printing a flexible constructor body
    // (JEP 513, `docs/DECOMPILE.md` §8): its root is a source path without its unit path.
    let java25 = units
        .iter()
        .next()
        .and_then(|(rel, p)| p.to_str()?.strip_suffix(rel.as_str()).map(PathBuf::from))
        .and_then(|root| std::fs::read_to_string(root.join("report.json")).ok())
        .is_some_and(|t| t.contains("\"java25\""));
    let flags: Vec<&str> = if java25 {
        vec!["--release", "25"]
    } else {
        Vec::new()
    };
    let mut live = units;
    let mut removed = Vec::new();
    for round in 0..8 {
        let classpath = if round == 0 {
            vec![jar.to_path_buf()]
        } else {
            vec![originals.to_path_buf(), jar.to_path_buf()]
        };
        let _ = std::fs::remove_dir_all(out);
        let sources: Vec<PathBuf> = live.values().cloned().collect();
        let r = jc
            .run_with_timeout(
                "compile",
                &JsonValue::object([
                    ("sources", strs(&sources)),
                    ("flags", JsonValue::strs(&flags)),
                    ("classpath", strs(&classpath)),
                    ("output", JsonValue::str(&out.display().to_string())),
                ]),
                Duration::from_secs(900),
            )
            .unwrap();
        let errors: Vec<&JsonValue> = r
            .get("diagnostics")
            .map(JsonValue::items)
            .unwrap_or_default()
            .iter()
            .filter(|d| d.get("kind").and_then(JsonValue::as_string).as_deref() == Some("ERROR"))
            .collect();
        if errors.is_empty() && round > 0 {
            break;
        }
        let mut bad: BTreeSet<String> = BTreeSet::new();
        for d in &errors {
            let source = d.get("source").and_then(JsonValue::as_string);
            if let Some((rel, _)) = live
                .iter()
                .find(|(_, p)| Some(p.display().to_string()) == source)
            {
                bad.insert(rel.clone());
            }
            println!(
                "  javac: {} {}",
                source.unwrap_or_default(),
                d.get("message")
                    .and_then(JsonValue::as_string)
                    .unwrap_or_default()
            );
        }
        for rel in bad {
            live.remove(&rel);
            removed.push(rel.trim_end_matches(".java").replace('/', "."));
        }
    }
    Recompiled {
        classes: out.to_path_buf(),
        removed,
    }
}

/// One execution difference: its subject's class, what it is about (its content, compared
/// between the stage-on and stage-off runs) and the whole record (for the message).
pub struct Difference {
    /// The subject's class (binary name), empty for a set error.
    pub class: String,
    /// The differing components with their original and recompiled values, or what is
    /// missing; whether the call was rerun is left out.
    pub content: String,
    /// The difference as `exec` wrote it.
    pub record: String,
    /// The difference as `exec` wrote it, parsed (`JsonValue::Null` for a set error).
    pub value: JsonValue,
}

/// The differences of an `exec` result, keyed by subject and arguments (or what is missing).
pub fn differences(result: &JsonValue) -> BTreeMap<String, Difference> {
    let mut out = BTreeMap::new();
    for set in result.get("sets").map(JsonValue::items).unwrap_or_default() {
        for d in set
            .get("differences")
            .map(JsonValue::items)
            .unwrap_or_default()
        {
            let subject = d.get("subject");
            let class = subject
                .and_then(|s| s.get("class"))
                .and_then(JsonValue::as_string)
                .unwrap_or_default();
            let subject = subject.map(JsonValue::to_json).unwrap_or_default();
            let args = d
                .get("arguments")
                .map(JsonValue::to_json)
                .unwrap_or_default();
            let missing = d.get("missing").map(JsonValue::to_json).unwrap_or_default();
            let components = d
                .get("components")
                .map(JsonValue::to_json)
                .unwrap_or_default();
            out.insert(
                format!("{subject} {args}{missing}"),
                Difference {
                    class,
                    content: format!("{missing}{components}"),
                    record: d.to_json(),
                    value: d.clone(),
                },
            );
        }
        if let Some(e) = set.get("error") {
            out.insert(
                format!("set error {}", e.to_json()),
                Difference {
                    class: String::new(),
                    content: e.to_json(),
                    record: e.to_json(),
                    value: JsonValue::Null,
                },
            );
        }
    }
    out
}

/// The number at `path` in `v`, 0 when it is missing.
pub fn num(v: &JsonValue, path: &[&str]) -> u64 {
    let mut cur = v;
    for p in path {
        match cur.get(p) {
            Some(x) => cur = x,
            None => return 0,
        }
    }
    cur.as_u64().unwrap_or(0)
}

/// The coverage counts of the first set of an `exec` result: executed and callable.
pub fn coverage(result: &JsonValue) -> (u64, u64) {
    let set = result
        .get("sets")
        .and_then(|s| s.items().first().cloned())
        .unwrap_or(JsonValue::Null);
    (
        num(&set, &["counts", "coverage_executed"]),
        num(&set, &["counts", "coverage_callable"]),
    )
}

/// Probes `records` over the original classes `originals` with `stubs`, under both locales
/// (`docs/DEOBF.md` §13.3): every record must be equal in both. Returns the problems, one
/// line each, and the number of records probed.
pub fn probe_both_locales(
    jc: &Javacheck,
    label: &str,
    records: &[DeobfProbeRecord],
    originals: &Path,
    stubs: &[PathBuf],
) -> (Vec<String>, u64) {
    let mut failures = Vec::new();
    let mut probed = 0;
    if records.is_empty() {
        return (failures, probed);
    }
    for locale in DeobfLocale::ALL {
        let input = DeobfProbeInput {
            classes: vec![originals.to_path_buf()],
            stubs: stubs.to_vec(),
            jvm_options: locale.jvm_options(),
            deadline_ms: None,
            records,
        };
        let report = dexrs_testkit::deobf_probe(jc, &input, Duration::from_secs(900))
            .unwrap_or_else(|e| panic!("{label}: {e}"));
        probed += report.totals.probed;
        for p in report.problems() {
            failures.push(format!(
                "probe {label} {} {}: {:?} {:?} original {} folded {} {:?}",
                locale.name(),
                p.id,
                p.status,
                p.reason,
                p.original
                    .as_ref()
                    .map(JsonValue::to_json)
                    .unwrap_or_default(),
                p.folded
                    .as_ref()
                    .map(JsonValue::to_json)
                    .unwrap_or_default(),
                p.diff
            ));
        }
        println!(
            "{label} {}: {} records, {} probed, {} equal",
            locale.name(),
            report.totals.records,
            report.totals.probed,
            report.totals.equal
        );
    }
    (failures, probed)
}

/// Runs `javacheck exec` of the originals of `set` against the recompiled classes `r` under
/// `locale`, with the set's stubs, the per-method constants `methods` and the set's clock
/// subjects declared nondeterministic.
#[allow(clippy::too_many_arguments, reason = "the pieces of one exec input")]
pub fn exec_side(
    jc: &Javacheck,
    variant: &str,
    set: &DeobfSet,
    originals: &Path,
    stubs: &[PathBuf],
    methods: &[JsonValue],
    r: &Recompiled,
    locale: DeobfLocale,
) -> JsonValue {
    exec_side_with(
        jc,
        variant,
        set,
        originals,
        stubs,
        methods,
        r,
        locale,
        set.clock_subjects(),
    )
}

/// [`exec_side`] with the subjects `nondeterministic` declared nondeterministic instead of the
/// set's clock subjects: none under the range stubs of `docs/DEOBF.md` §13.4, whose clock is a
/// constant.
#[allow(clippy::too_many_arguments, reason = "the pieces of one exec input")]
pub fn exec_side_with(
    jc: &Javacheck,
    variant: &str,
    set: &DeobfSet,
    originals: &Path,
    stubs: &[PathBuf],
    methods: &[JsonValue],
    r: &Recompiled,
    locale: DeobfLocale,
    nondeterministic: Vec<JsonValue>,
) -> JsonValue {
    let exec_set = DeobfExecSet {
        name: set.name().to_owned(),
        original: vec![originals.to_path_buf()],
        recompiled: vec![r.classes.clone()],
        stubs: stubs.to_vec(),
        methods: methods.to_vec(),
        removed_units: r.removed.clone(),
        nondeterministic,
        ..DeobfExecSet::default()
    };
    let eo = DeobfExecOptions {
        variant: format!("{variant} {}", locale.name()),
        jvm_options: locale.jvm_options(),
        ..DeobfExecOptions::default()
    };
    dexrs_testkit::deobf_exec(jc, &eo, &[exec_set], Duration::from_secs(3600))
        .unwrap_or_else(|e| panic!("{variant} {}: {e}", locale.name()))
}

/// The verdict of one stage-on run against the stage-off run of the same export.
#[derive(Default)]
pub struct Verdict {
    /// Differences the stage made, and expected violations that did not show: a failure each.
    pub failures: Vec<String>,
    /// Differences the stage-off run shows too: Phase 3 defects, listed with their subjects.
    pub defects: Vec<String>,
    /// The expected violations that showed (`docs/DEOBF.md` §13.1's deliberate wrong folds).
    pub violations: Vec<String>,
}

/// Judges the stage-on result `on` against the stage-off result `off` (`docs/DEOBF.md`
/// §13.2). A difference of `on` that matches one of `expected` (the set's deliberate wrong
/// folds, [`DeobfViolation::matches`]) where `off` shows no difference of that content is
/// that violation; every expected violation must show so, or it is a failure. Any other
/// difference of `on`, in the violating classes too, is a failure unless `off` shows it with
/// the same content.
pub fn judge(label: &str, on: &JsonValue, off: &JsonValue, expected: &[DeobfViolation]) -> Verdict {
    let (don, doff) = (differences(on), differences(off));
    let mut v = Verdict::default();
    let mut shown = vec![false; expected.len()];
    for (k, d) in &don {
        // Phase 3 showing the same difference would make it no wrong fold of the stage's.
        let same_off = doff.get(k).is_some_and(|o| o.content == d.content);
        let violation = (!same_off)
            .then(|| expected.iter().position(|e| e.matches(&d.value)))
            .flatten();
        if let Some(i) = violation {
            shown[i] = true;
            v.violations.push(format!("{label}: {}", d.record));
            continue;
        }
        match doff.get(k) {
            None => v
                .failures
                .push(format!("exec {label}: stage-only difference {}", d.record)),
            // A method Phase 3 already gets wrong, which the stage changes again.
            Some(o) if o.content != d.content => v.failures.push(format!(
                "exec {label}: the stage changes a Phase 3 difference: on {}, off {}",
                d.record, o.record
            )),
            Some(_) => {}
        }
    }
    for (e, shown) in expected.iter().zip(shown) {
        if !shown {
            v.failures.push(format!(
                "exec {label}: the deliberate violation's wrong fold (docs/DEOBF.md §13.1) did not show: {e}"
            ));
        }
    }
    for k in doff.keys() {
        v.defects.push(format!("{label}: {k}"));
    }
    v
}
