//! The assumption-mode oracle of `docs/DEOBF.md` §13.4 for device ranges (§11.1): every fold the
//! `device-ranges` mode makes runs against two stub sets, `stubs-low/` (the low end of every
//! modelled range) and `stubs-high/` (the high end), each layered over the set's `stubs/`
//! (`DeobfCompiled::stubs`), and must equal both. Its results are their own category, outside
//! the "no difference" assertion of §13.2 (`tests/oracle.rs`): this file asserts them itself.
//!
//! - `range_stubs_are_the_ends_of_the_stage_s_ranges`: the stub sets cannot drift from the
//!   stage's table (`dexrs_deobf::jdk::ranges::RANGES`): every method of `stubs-low/` and
//!   `stubs-high/` is a row of the table returning that row's low or high end, the two sets
//!   define the same members, and every row a fixture's DEX calls is defined in both (read
//!   from the sources, then run: `javacheck probe` of each member over the layered stub sets
//!   must return the end, and the AOSP stub's constant must lie in the range).
//! - `device_range_folds_equal_the_low_and_the_high_stubs`: each set with `device-ranges` rows
//!   is exported in that mode (`min-sdk` 21, no JVM helper), every fold record is probed and
//!   the recompiled export is executed against the originals under `stubs-low/` and under
//!   `stubs-high/`, in both locales (§13.3). The clock is a constant there, so no subject is
//!   declared nondeterministic. A difference that the export without the stage shows too, with
//!   the same content, is Phase 3's and listed; any other fails. A unit javac rejects in the
//!   stage's export but not in the export without the stage fails (it would run as the
//!   original, its folds unchecked), and so does a method named by a `device-ranges`
//!   `folds-to` row that shows no fold resting on a range (an assumption that is exactly the
//!   stage's text of range rows), and a run in which no fold rests on a range at all.
//!
//! Without a JDK, `android.jar` or the platform class set the run parts say why and pass.

mod common;

#[allow(
    clippy::print_stdout,
    clippy::unwrap_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::too_many_lines,
    reason = "test output and failures are the test's"
)]
mod tests {
    use std::collections::{BTreeMap, BTreeSet};
    use std::time::{Duration, Instant};

    use dexrs_deobf::jdk::ranges::{DeviceRange, RANGES, lookup};
    use dexrs_plugin::{FoldKind, FoldRecord, FoldRoot, WireValue};
    use dexrs_testkit::{
        DeobfCompiled, DeobfLocale, DeobfProbeInput, DeobfRowKind, DeobfRowMode, DeobfSet,
        DeobfStubs, DeobfVariant, JsonValue,
    };

    use super::common;
    use super::common::oracle;

    /// A static method of a stub source that returns a literal: its class (a descriptor), name,
    /// descriptor and value.
    #[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
    struct StubMember {
        class: String,
        name: String,
        descriptor: String,
        value: Option<i64>,
    }

    /// The `public static <int|long> <name>()` methods of the Java stub `text`, each with the
    /// literal its body returns (`return 255;`, `return 1L;`, `return Long.MAX_VALUE;`), `None`
    /// when the body computes its value.
    fn stub_members(text: &str) -> Vec<StubMember> {
        let package = text
            .lines()
            .find_map(|l| l.trim().strip_prefix("package "))
            .map(|p| p.trim_end_matches(';').replace('.', "/"))
            .unwrap_or_default();
        let class = text
            .lines()
            .find_map(|l| l.trim().strip_prefix("public class "))
            .and_then(|r| r.split_whitespace().next())
            .unwrap_or_default();
        let desc = format!("L{package}/{class};");
        let lines: Vec<&str> = text.lines().map(str::trim).collect();
        let mut out = Vec::new();
        for (i, l) in lines.iter().enumerate() {
            let Some(rest) = l.strip_prefix("public static ") else {
                continue;
            };
            let Some((ty, rest)) = rest.split_once(' ') else {
                continue;
            };
            let Some(name) = rest.strip_suffix("() {") else {
                continue;
            };
            let ret = match ty {
                "int" => "I",
                "long" => "J",
                _ => continue,
            };
            let value = lines.get(i + 1).and_then(|b| {
                let lit = b.strip_prefix("return ")?.strip_suffix(';')?;
                match lit {
                    "Long.MAX_VALUE" => Some(i64::MAX),
                    "Long.MIN_VALUE" => Some(i64::MIN),
                    "Integer.MAX_VALUE" => Some(i64::from(i32::MAX)),
                    "Integer.MIN_VALUE" => Some(i64::from(i32::MIN)),
                    l => l.trim_end_matches(['L', 'l']).parse::<i64>().ok(),
                }
            });
            out.push(StubMember {
                class: desc.clone(),
                name: name.to_owned(),
                descriptor: format!("(){ret}"),
                value,
            });
        }
        out
    }

    /// The members of stub set `which` of `set`, from its sources.
    fn members(set: &DeobfSet, which: DeobfStubs) -> Vec<StubMember> {
        let mut out: Vec<StubMember> = set
            .stub_sources(which)
            .iter()
            .flat_map(|p| stub_members(&std::fs::read_to_string(p).unwrap()))
            .collect();
        out.sort();
        out
    }

    /// The rows of the range table that a variant of `set` calls (its `dexdump` references
    /// name each invoked method as `<class>.<name>:<descriptor>`).
    fn called_rows(set: &DeobfSet) -> BTreeSet<(String, String, String)> {
        let mut out = BTreeSet::new();
        for variant in DeobfVariant::ALL {
            let dump = dexrs_testkit::refs_dir().join(format!(
                "deobf-{}{}.dexdump.txt",
                set.name(),
                variant.suffix()
            ));
            let Ok(text) = std::fs::read_to_string(&dump) else {
                continue;
            };
            for row in RANGES {
                let named = format!("{}.{}:{}", row.class, row.name, row.descriptor);
                if text.contains(&named) {
                    out.insert((row.class.into(), row.name.into(), row.descriptor.into()));
                }
            }
        }
        out
    }

    /// The value of a row's end as its return type gives it.
    fn end_value(row: &DeviceRange, v: i64) -> WireValue {
        if row.descriptor.ends_with('J') {
            WireValue::Long(v)
        } else {
            WireValue::Int(i32::try_from(v).unwrap())
        }
    }

    #[test]
    fn range_stubs_are_the_ends_of_the_stage_s_ranges() {
        let mut checked = 0;
        let mut sets_with_ranges = 0;
        for set in dexrs_testkit::deobf_sets() {
            let (low, high) = (
                members(&set, DeobfStubs::Low),
                members(&set, DeobfStubs::High),
            );
            let called = called_rows(&set);
            if low.is_empty() && high.is_empty() {
                assert!(
                    called.is_empty(),
                    "{}: calls the device-range getters {called:?} but has no stubs-low/ or stubs-high/",
                    set.name()
                );
                continue;
            }
            sets_with_ranges += 1;
            let key = |m: &StubMember| (m.class.clone(), m.name.clone(), m.descriptor.clone());
            let keys: BTreeSet<_> = low.iter().map(key).collect();
            assert_eq!(
                keys,
                high.iter().map(key).collect::<BTreeSet<_>>(),
                "{}: stubs-low and stubs-high define other members",
                set.name()
            );
            for (which, list) in [(DeobfStubs::Low, &low), (DeobfStubs::High, &high)] {
                for m in list {
                    let row = lookup(&m.class, &m.name, &m.descriptor).unwrap_or_else(|| {
                        panic!(
                            "{} {}: {}.{}{} is no row of the range table",
                            set.name(),
                            which.dir_name(),
                            m.class,
                            m.name,
                            m.descriptor
                        )
                    });
                    let want = if which == DeobfStubs::Low {
                        row.lo
                    } else {
                        row.hi
                    };
                    assert_eq!(
                        m.value,
                        Some(want),
                        "{} {}: {}.{} returns {:?}, the range is [{}, {}]",
                        set.name(),
                        which.dir_name(),
                        m.class,
                        m.name,
                        m.value,
                        row.lo,
                        row.hi
                    );
                    checked += 1;
                }
            }
            for c in &called {
                assert!(
                    keys.contains(c),
                    "{}: its DEX calls the device-range getter {c:?}, which stubs-low/ and stubs-high/ do not define",
                    set.name()
                );
            }
            // The AOSP stubs' constants lie in the ranges.
            for m in members(&set, DeobfStubs::Aosp) {
                if let (Some(row), Some(v)) = (lookup(&m.class, &m.name, &m.descriptor), m.value) {
                    assert!(
                        (row.lo..=row.hi).contains(&v),
                        "{}: the AOSP stub {}.{} returns {v}, outside [{}, {}]",
                        set.name(),
                        m.class,
                        m.name,
                        row.lo,
                        row.hi
                    );
                }
            }
        }
        assert!(sets_with_ranges > 0, "the opaque set has its range stubs");
        println!(
            "{checked} range stub members match the stage's table ({} rows)",
            RANGES.len()
        );
        run_range_stubs();
    }

    /// The stub sets compiled and run: `javacheck probe` of each range member, over the
    /// layered stub sets, returns the end (a fold record whose root is the getter and whose
    /// value is the end).
    fn run_range_stubs() {
        let Some(jc) = dexrs_testkit::javacheck_or_skip("range stubs") else {
            return;
        };
        let scratch = common::Scratch::new("range-stubs");
        for set in dexrs_testkit::deobf_sets() {
            if set.stub_sources(DeobfStubs::Low).is_empty() {
                continue;
            }
            let compiled = set
                .compile(jc.jdk(), &scratch.join(set.name()))
                .unwrap_or_else(|e| panic!("{e}"));
            assert!(compiled.has_stubs(DeobfStubs::Low) && compiled.has_stubs(DeobfStubs::High));
            let empty = scratch.join("empty");
            std::fs::create_dir_all(&empty).unwrap();
            for which in [DeobfStubs::Low, DeobfStubs::High] {
                let mut json = Vec::new();
                for m in members(&set, which) {
                    let row = lookup(&m.class, &m.name, &m.descriptor).unwrap();
                    let end = if which == DeobfStubs::Low {
                        row.lo
                    } else {
                        row.hi
                    };
                    json.push(
                        FoldRecord {
                            at: dexrs_model::CodeUnit(u32::try_from(json.len()).unwrap()),
                            kind: FoldKind::Assumption,
                            value: Some(end_value(row, end)),
                            root: FoldRoot::Call {
                                class: row.class.into(),
                                name: row.name.into(),
                                descriptor: row.descriptor.into(),
                                receiver: None,
                                args: Vec::new(),
                            },
                            assumption: Some(row.assumption().into()),
                        }
                        .to_json(),
                    );
                }
                let (records, skipped) =
                    dexrs_testkit::deobf_probe_records(which.dir_name(), &json);
                assert!(skipped.is_empty(), "{skipped:?}");
                let report = dexrs_testkit::deobf_probe(
                    jc,
                    &DeobfProbeInput {
                        classes: vec![empty.clone()],
                        stubs: compiled.stubs(which),
                        jvm_options: DeobfLocale::EnUs.jvm_options(),
                        deadline_ms: None,
                        records: &records,
                    },
                    Duration::from_secs(900),
                )
                .unwrap();
                let problems: Vec<String> = report
                    .problems()
                    .iter()
                    .map(|p| format!("{} {:?} {:?}", p.id, p.status, p.diff))
                    .collect();
                assert!(
                    problems.is_empty() && report.totals.equal == records.len() as u64,
                    "{} {}: {problems:?}",
                    set.name(),
                    which.dir_name()
                );
                println!(
                    "{} {}: {} members return their end when run",
                    set.name(),
                    which.dir_name(),
                    records.len()
                );
            }
        }
    }

    /// Whether a fold record rests on a device range (§11.1): its assumption is the stage's
    /// text of a set of rows (`RangeSources::text`: each row's `DeviceRange::assumption`, in
    /// table order, joined with `"; "`). Other assumptions that start with "assumes " (the
    /// appended-key decryptor's of §11.2) are not.
    fn rests_on_a_range(r: &FoldRecord) -> bool {
        r.assumption.as_deref().is_some_and(is_range_assumption)
    }

    /// Whether `text` is the assumption text of one or more rows of the range table.
    fn is_range_assumption(text: &str) -> bool {
        let mut rest = text;
        for row in RANGES {
            let line = row.assumption();
            if let Some(r) = rest.strip_prefix(line.as_str()) {
                if r.is_empty() {
                    return true;
                }
                let Some(r) = r.strip_prefix("; ") else {
                    return false;
                };
                rest = r;
            }
        }
        false
    }

    /// The methods (`(class descriptor, name)`) that a `device-ranges` `folds-to` row of set
    /// `set` names, with the row ids: each must show a fold resting on a range in every
    /// variant where R8 left its site, or the §13.4 oracle has nothing of that row to check.
    fn range_fold_methods(
        rows: &[dexrs_testkit::DeobfManifestRow],
        set: &str,
        variant: DeobfVariant,
    ) -> BTreeMap<(String, String), Vec<String>> {
        let mut out: BTreeMap<(String, String), Vec<String>> = BTreeMap::new();
        for r in rows {
            if r.set != set
                || r.mode != DeobfRowMode::DeviceRanges
                || r.kind != DeobfRowKind::FoldsTo
                || (variant == DeobfVariant::R8 && r.r8_folded.is_some())
            {
                continue;
            }
            let Some(method) = &r.method else {
                continue;
            };
            let class = format!("L{};", r.class.replace('.', "/"));
            out.entry((class, method.clone()))
                .or_default()
                .push(r.id.clone());
        }
        out
    }

    /// Whether `ranged` (fold texts by method descriptor) has a fold in method `name` of
    /// class `class` (a descriptor).
    fn has_range_fold(ranged: &BTreeMap<String, Vec<String>>, class: &str, name: &str) -> bool {
        let prefix = format!("{class}->{name}(");
        ranged
            .iter()
            .any(|(m, folds)| m.starts_with(&prefix) && !folds.is_empty())
    }

    #[test]
    fn device_range_folds_equal_the_low_and_the_high_stubs() {
        let Some(jc) = dexrs_testkit::javacheck_or_skip("device-range oracle") else {
            return;
        };
        let jar = match dexrs_testkit::android_jar() {
            Ok(j) => j,
            Err(e) => {
                println!("skipped: {e}");
                return;
            }
        };
        if common::class_set().is_none() {
            return;
        }
        let rows = dexrs_testkit::deobf_manifest().unwrap();
        let sets: BTreeSet<String> = rows
            .iter()
            .filter(|r| r.mode == DeobfRowMode::DeviceRanges)
            .map(|r| r.set.clone())
            .collect();
        assert!(!sets.is_empty());
        let opts = common::plugin_options(&DeobfRowMode::DeviceRanges).unwrap();
        let scratch = common::Scratch::new("device-ranges");
        let started = Instant::now();
        let mut failures: Vec<String> = Vec::new();
        let mut defects: Vec<String> = Vec::new();
        let mut range_folds = 0usize;
        let mut probed = 0u64;
        // The originals, compiled once per set (the variants share the sources).
        let mut compiled: BTreeMap<String, DeobfCompiled> = BTreeMap::new();
        for (set, variant, dex) in common::variants() {
            if !sets.contains(set.name()) {
                continue;
            }
            let label = format!("{} {} device-ranges", set.name(), variant.name());
            let originals = compiled
                .entry(set.name().to_owned())
                .or_insert_with(|| {
                    set.compile(jc.jdk(), &scratch.join("originals").join(set.name()))
                        .unwrap_or_else(|e| panic!("{e}"))
                })
                .clone();
            // A set with device-ranges rows runs under its own range stubs; without them
            // `stubs(Low|High)` would be the AOSP stubs and the check would test nothing.
            assert!(
                originals.has_stubs(DeobfStubs::Low) && originals.has_stubs(DeobfStubs::High),
                "{label}: the set has device-ranges rows but no stubs-low/ or stubs-high/"
            );
            let dir = scratch.join(format!("{}{}", set.name(), variant.suffix()));
            let methods = common::exec_input::dex_methods(&dex);
            let on_src = dir.join("on");
            let (records, ranged) = common::with_plan(&dex, Some(&opts), |program, plan, o, h| {
                let _ = std::fs::remove_dir_all(&on_src);
                std::fs::create_dir_all(&on_src).unwrap();
                let report = dexrs_decompile::export(program, plan, &on_src, o, h);
                assert!(report.errors.is_empty(), "{label}: {:?}", report.errors);
                let defects = common::stage_defects(&report);
                assert!(defects.is_empty(), "{label}: {defects:?}");
                let s = program.symbols();
                let mut records = Vec::new();
                let mut ranged: BTreeMap<String, Vec<String>> = BTreeMap::new();
                for (m, record) in dexrs_decompile::stage_records(plan) {
                    for f in record.folds.iter().filter(|f| rests_on_a_range(f)) {
                        ranged
                            .entry(s.method_descriptor(m))
                            .or_default()
                            .push(format!(
                                "{} {}",
                                f.kind.name(),
                                f.assumption.as_deref().unwrap_or("")
                            ));
                    }
                    let json: Vec<JsonValue> =
                        record.folds.iter().map(FoldRecord::to_json).collect();
                    let (probe, _) =
                        dexrs_testkit::deobf_probe_records(&s.method_descriptor(m), &json);
                    records.extend(probe);
                }
                (records, ranged)
            })
            .unwrap();
            let n: usize = ranged.values().map(Vec::len).sum();
            range_folds += n;
            println!("{label}: {n} folds rest on a device range: {ranged:?}");
            // Every method a device-ranges folds-to row names has a range fold to check: a
            // mode that folds nothing would otherwise pass with nothing checked.
            for ((class, name), ids) in range_fold_methods(&rows, set.name(), variant) {
                if !has_range_fold(&ranged, &class, &name) {
                    failures.push(format!(
                        "{label}: {class}->{name} has no fold resting on a device range, so the rows {ids:?} have nothing checked under stubs-low and stubs-high"
                    ));
                }
            }
            let on = oracle::recompile(
                jc,
                oracle::java_units(&on_src),
                &jar,
                &originals.classes,
                &dir.join("on-classes"),
            );
            // The export without the stage: recompiled when javac rejects a unit of the
            // stage's side (a rejected unit runs as the original, so its folds would go
            // unchecked unless the stage-off export is rejected too) or when the stage's side
            // shows a difference.
            let make_off = || {
                let off_src = dir.join("off");
                let _ = common::export(&dex, None, &off_src).unwrap();
                oracle::recompile(
                    jc,
                    oracle::java_units(&off_src),
                    &jar,
                    &originals.classes,
                    &dir.join("off-classes"),
                )
            };
            let mut off: Option<oracle::Recompiled> = None;
            if !on.removed.is_empty() {
                let off = off.get_or_insert_with(make_off);
                println!(
                    "{label}: units removed by javac: on {:?}, off {:?}",
                    on.removed, off.removed
                );
                let removed_new = oracle::units_the_stage_broke(&on, off);
                if !removed_new.is_empty() {
                    failures.push(format!(
                        "{label}: the stage made units javac rejects: {removed_new:?}"
                    ));
                }
            }
            for which in [DeobfStubs::Low, DeobfStubs::High] {
                let stubs = originals.stubs(which);
                let (probe_failures, n) = oracle::probe_both_locales(
                    jc,
                    &format!("{label} {}", which.dir_name()),
                    &records,
                    &originals.classes,
                    &stubs,
                );
                failures.extend(probe_failures);
                probed += n;
                for locale in DeobfLocale::ALL {
                    let at = format!("{label} {} {}", which.dir_name(), locale.name());
                    let exec = |r: &oracle::Recompiled, side: &str| {
                        oracle::exec_side_with(
                            jc,
                            &format!("{} {side} {}", variant.name(), which.dir_name()),
                            &set,
                            &originals.classes,
                            &stubs,
                            &methods,
                            r,
                            locale,
                            Vec::new(),
                        )
                    };
                    let ron = exec(&on, "device-ranges");
                    let differences = oracle::differences(&ron).len();
                    let (executed, callable) = oracle::coverage(&ron);
                    println!(
                        "{at}: {} calls, {} executed, {differences} differences, coverage {executed}/{callable}",
                        oracle::num(&ron, &["totals", "calls"]),
                        oracle::num(&ron, &["totals", "executed"]),
                    );
                    if differences == 0 {
                        continue;
                    }
                    let off = off.get_or_insert_with(make_off);
                    let roff = exec(off, "off");
                    let verdict = oracle::judge(&at, &ron, &roff, &[]);
                    failures.extend(verdict.failures);
                    for d in verdict.defects {
                        if !defects.contains(&d) {
                            defects.push(d);
                        }
                    }
                }
            }
        }
        println!(
            "§13.4 device ranges: {range_folds} folds rest on a range; {probed} probes under stubs-low and stubs-high; {:.1} s",
            started.elapsed().as_secs_f64()
        );
        for d in &defects {
            println!("PHASE 3 DEFECT (also without the stage): {d}");
        }
        for f in &failures {
            println!("FAILED {f}");
        }
        assert!(
            range_folds > 0,
            "§13.4: no fold rests on a device range, so nothing was checked"
        );
        assert!(
            failures.is_empty(),
            "§13.4: {} device-range checks failed",
            failures.len()
        );
    }

    #[test]
    fn range_assumptions_are_told_from_other_assumptions() {
        let one = RANGES[0].assumption();
        let two = format!("{one}; {}", RANGES[1].assumption());
        assert!(is_range_assumption(&one));
        assert!(is_range_assumption(&two));
        // The rows out of table order, a fragment, or anything after a row: not the stage's.
        assert!(!is_range_assumption(&format!(
            "{}; {one}",
            RANGES[1].assumption()
        )));
        assert!(!is_range_assumption(&format!("{one}; ")));
        assert!(!is_range_assumption(&format!("{one} and more")));
        assert!(!is_range_assumption("assumes "));
        // The appended-key assumption of §11.2 starts with "assumes " too.
        assert!(!is_range_assumption(
            &dexrs_deobf::jdk::appended::assumption("AES/ECB/PKCS5Padding", 16)
        ));
        assert!(!is_range_assumption("pipeline p 1.0"));
    }

    #[test]
    fn a_unit_only_the_stage_s_export_fails_to_compile_is_reported() {
        let rec = |removed: &[&str]| oracle::Recompiled {
            classes: std::path::PathBuf::new(),
            removed: removed.iter().map(|s| (*s).to_owned()).collect(),
        };
        let (on, off) = (rec(&["op.Guarded", "op.Leaky"]), rec(&["op.Leaky"]));
        assert_eq!(oracle::units_the_stage_broke(&on, &off), ["op.Guarded"]);
        assert!(oracle::units_the_stage_broke(&off, &on).is_empty());
        assert!(oracle::units_the_stage_broke(&rec(&[]), &rec(&[])).is_empty());
    }

    #[test]
    fn device_range_folds_to_rows_name_the_methods_that_must_show_a_range_fold() {
        let rows = dexrs_testkit::deobf_manifest().unwrap();
        let methods = range_fold_methods(&rows, "opaque", DeobfVariant::Debug);
        let names: BTreeSet<&str> = methods.keys().map(|(_, n)| n.as_str()).collect();
        for m in ["use1", "use3", "escapingSlot"] {
            assert!(names.contains(m), "{methods:?}");
        }
        assert!(
            methods.keys().all(|(c, _)| c == "Lop/Guarded;"),
            "{methods:?}"
        );
        let ranged = BTreeMap::from([(
            "Lop/Guarded;->use1()Ljava/lang/String;".to_owned(),
            vec!["assumption x".to_owned()],
        )]);
        assert!(has_range_fold(&ranged, "Lop/Guarded;", "use1"));
        assert!(!has_range_fold(&ranged, "Lop/Guarded;", "use"));
        assert!(!has_range_fold(&ranged, "Lop/Guarded;", "use3"));
    }

    #[test]
    fn stub_members_are_read_from_their_sources() {
        let text = "package android.view;\n\n/** x */\npublic class ViewConfiguration {\n\tpublic static int getTouchSlop() {\n\t\treturn 255;\n\t}\n\n\tpublic static long uptime() {\n\t\treturn Long.MAX_VALUE;\n\t}\n\n\tpublic static long clock() {\n\t\treturn System.nanoTime();\n\t}\n\n\tpublic static String name() {\n\t\treturn \"x\";\n\t}\n}\n";
        let m = stub_members(text);
        let view = |name: &str, d: &str, v: Option<i64>| StubMember {
            class: "Landroid/view/ViewConfiguration;".into(),
            name: name.into(),
            descriptor: d.into(),
            value: v,
        };
        assert_eq!(
            m,
            [
                view("getTouchSlop", "()I", Some(255)),
                view("uptime", "()J", Some(i64::MAX)),
                view("clock", "()J", None),
            ]
        );
    }
}
