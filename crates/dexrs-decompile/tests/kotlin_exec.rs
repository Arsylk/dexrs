//! Automated Kotlin execution-equivalence oracle (`docs/KOTLIN.md` §10.3) over
//! `dexrs_testkit::ktcheck` (serve mode) and `dexrs_testkit::javacheck` (`exec`).
//!
//! Exports Kotlin fixture sets with `--target kotlin`, recompiles each set's original sources
//! and decompiled sources with `ktcheck` + `javacheck`, then runs `javacheck exec` comparing
//! original and decompiled methods side by side and asserting zero execution differences.
//!
//! `DEXRS_ORACLE_SETS=a,b` selects specific sets (`all` for all 20 Kotlin sets; default runs
//! `basics,classes,concat18,control,legacy,multifile,strings` so `cargo test` completes quickly).
//! `DEXRS_KOTLIN_VARIANTS=d8,r8` selects variants (default: `d8`).

mod common;

#[allow(
    clippy::print_stdout,
    clippy::print_stderr,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::too_many_lines,
    reason = "test output and failures are the test's"
)]
mod tests {
    use std::collections::{BTreeMap, BTreeSet};
    use std::path::{Path, PathBuf};
    use std::time::Duration;

    use dexrs_ast::{ConcatMode, JvmDefaultMode, Tier};
    use dexrs_decompile::{DecompileOptions, ExportReport, Hooks, OutputTarget, VerifyMode};
    use dexrs_idioms::{Plan, UnitId};
    use dexrs_kotlin::KotlinPlanned;
    use dexrs_model::MethodId;
    use dexrs_testkit::{Javacheck, JsonValue, Ktcheck};

    use super::common::{self, exec_input, oracle};

    const ROUNDS: usize = 4;
    const KT_TIMEOUT: Duration = Duration::from_secs(600);
    const DEFAULT_SETS: &[&str] = &[
        "basics", "classes", "concat18", "control", "legacy", "objects", "strings",
    ];

    fn count(v: &JsonValue, key: &str) -> u64 {
        v.get(key).and_then(JsonValue::as_u64).unwrap_or(0)
    }

    fn path_array(paths: &[PathBuf]) -> JsonValue {
        JsonValue::Array(
            paths
                .iter()
                .map(|p| JsonValue::str(&p.display().to_string()))
                .collect(),
        )
    }

    fn jvm_default_str(m: JvmDefaultMode) -> &'static str {
        match m {
            JvmDefaultMode::Enable => "enable",
            JvmDefaultMode::Disable => "disable",
            JvmDefaultMode::NoCompatibility => "no-compatibility",
        }
    }

    fn concat_str(m: ConcatMode) -> Option<&'static str> {
        match m {
            ConcatMode::Indy => None,
            ConcatMode::Inline => Some("inline"),
        }
    }

    fn selected_sets() -> Vec<String> {
        let all = dexrs_testkit::kotlin_fixture_sets();
        match std::env::var("DEXRS_ORACLE_SETS") {
            Ok(v) if v.trim().eq_ignore_ascii_case("all") => all,
            Ok(v) if !v.trim().is_empty() => {
                let want: BTreeSet<String> = v
                    .split(',')
                    .map(|s| s.trim().to_owned())
                    .filter(|s| !s.is_empty())
                    .collect();
                all.into_iter().filter(|s| want.contains(s)).collect()
            }
            _ => all
                .into_iter()
                .filter(|s| DEFAULT_SETS.contains(&s.as_str()))
                .collect(),
        }
    }

    fn selected_variants() -> Vec<(&'static str, &'static str)> {
        let all = [("d8", ""), ("r8", ".r8")];
        match std::env::var("DEXRS_KOTLIN_VARIANTS") {
            Ok(v) if !v.trim().is_empty() => {
                let want: BTreeSet<String> = v
                    .split(',')
                    .map(|s| s.trim().to_owned())
                    .filter(|s| !s.is_empty())
                    .collect();
                all.into_iter()
                    .filter(|(name, _)| want.contains(*name))
                    .collect()
            }
            _ => vec![("d8", "")],
        }
    }

    fn collect_kt_errors(resp: &JsonValue, out: &mut Vec<JsonValue>) {
        let before = out.len();
        if let Some(ds) = resp.get("diagnostics") {
            for d in ds.items() {
                let is_err = d
                    .get("kind")
                    .and_then(JsonValue::as_string)
                    .is_some_and(|k| k == "ERROR" || k == "EXCEPTION");
                if is_err {
                    out.push(d.clone());
                }
            }
        }
        if resp.get("success").and_then(JsonValue::as_bool) != Some(true) && out.len() == before {
            out.push(JsonValue::object([
                ("kind", JsonValue::str("ERROR")),
                ("factory", JsonValue::str("KOTLINC_FAILED")),
                ("message", JsonValue::str("ktcheck returned success=false")),
            ]));
        }
    }

    fn compile_original_set(
        kt: &Ktcheck,
        jc: &Javacheck,
        set: &str,
        base_cp: &[PathBuf],
        out_dir: &Path,
    ) {
        let _ = std::fs::remove_dir_all(out_dir);
        std::fs::create_dir_all(out_dir).expect("mkdir orig out");
        let all_srcs = dexrs_testkit::kotlin_fixture_sources(set);
        let java_srcs: Vec<PathBuf> = all_srcs
            .iter()
            .filter(|p| p.extension().is_some_and(|e| e == "java"))
            .cloned()
            .collect();
        let mut kt_args = vec![
            ("sources", path_array(&all_srcs)),
            ("classpath", path_array(base_cp)),
            ("output", JsonValue::str(&out_dir.display().to_string())),
            ("jvm_target", JsonValue::str("17")),
            ("flags", JsonValue::strs(["-nowarn"])),
        ];
        if set == "compose" {
            if let Some(plugin) = &kt.kotlin().compose_plugin {
                kt_args.push(("plugins", path_array(std::slice::from_ref(plugin))));
            }
        } else if set == "jvmdisable" {
            kt_args.push(("jvm_default", JsonValue::str("disable")));
        } else if set == "concat18" {
            kt_args.push(("string_concat", JsonValue::str("inline")));
        }
        let resp = kt
            .run_with_timeout("compile", &JsonValue::object(kt_args), KT_TIMEOUT)
            .unwrap_or_else(|e| panic!("ktcheck original {set}: {e}"));
        assert_eq!(
            resp.get("success").and_then(JsonValue::as_bool),
            Some(true),
            "original Kotlin sources failed to compile for {set}: {}",
            resp.to_json()
        );
        if !java_srcs.is_empty() {
            let mut jcp = vec![out_dir.to_path_buf()];
            jcp.extend(base_cp.iter().cloned());
            let jreq = JsonValue::object([
                ("sources", path_array(&java_srcs)),
                ("classpath", path_array(&jcp)),
                ("output", JsonValue::str(&out_dir.display().to_string())),
                ("release", JsonValue::str("17")),
                ("options", JsonValue::strs(["-nowarn"])),
            ]);
            let jresp = jc
                .run_with_timeout("compile", &jreq, oracle::JAVACHECK_TIMEOUT)
                .unwrap_or_else(|e| panic!("javac original {set}: {e}"));
            assert_eq!(
                jresp.get("success").and_then(JsonValue::as_bool),
                Some(true),
                "original Java sources failed to compile for {set}: {}",
                jresp.to_json()
            );
        }
    }

    type KtGroup = (
        (String, &'static str, Option<&'static str>, bool),
        Vec<PathBuf>,
    );

    fn compile_round(
        kt: &Ktcheck,
        jc: &Javacheck,
        kt_groups: &[KtGroup],
        java_files: &[PathBuf],
        base_cp: &[PathBuf],
        out_dir: &Path,
    ) -> (Vec<JsonValue>, Vec<JsonValue>, Vec<PathBuf>) {
        let _ = std::fs::remove_dir_all(out_dir);
        std::fs::create_dir_all(out_dir).expect("mkdir out");
        let mut kt_diags = Vec::new();
        let mut java_diags = Vec::new();
        let mut produced_dirs = Vec::new();
        for (i, ((module, jvm_def, concat, use_compose), srcs)) in kt_groups.iter().enumerate() {
            if srcs.is_empty() {
                continue;
            }
            let group_out = out_dir.join(format!("kt_{i}"));
            std::fs::create_dir_all(&group_out).expect("mkdir kt group");
            let mut all_sources = srcs.clone();
            all_sources.extend(java_files.iter().cloned());
            let mut cp = produced_dirs.clone();
            cp.extend(base_cp.iter().cloned());
            let mut entries = vec![
                ("sources", path_array(&all_sources)),
                ("classpath", path_array(&cp)),
                ("output", JsonValue::str(&group_out.display().to_string())),
                ("jvm_target", JsonValue::str("17")),
                ("jvm_default", JsonValue::str(jvm_def)),
                ("module_name", JsonValue::str(module)),
                ("assertions", JsonValue::str("jvm")),
                ("flags", JsonValue::strs(["-nowarn"])),
            ];
            if let Some(sc) = concat {
                entries.push(("string_concat", JsonValue::str(sc)));
            }
            if *use_compose {
                if let Some(plugin) = &kt.kotlin().compose_plugin {
                    entries.push(("plugins", path_array(std::slice::from_ref(plugin))));
                }
            }
            let resp = kt
                .run_with_timeout("compile", &JsonValue::object(entries), KT_TIMEOUT)
                .unwrap_or_else(|e| panic!("ktcheck compile: {e}"));
            collect_kt_errors(&resp, &mut kt_diags);
            produced_dirs.push(group_out);
        }
        if !java_files.is_empty() {
            let java_out = out_dir.join("java");
            std::fs::create_dir_all(&java_out).expect("mkdir java out");
            let mut cp = produced_dirs.clone();
            cp.extend(base_cp.iter().cloned());
            let req = JsonValue::object([
                ("sources", path_array(java_files)),
                ("classpath", path_array(&cp)),
                ("output", JsonValue::str(&java_out.display().to_string())),
                ("release", JsonValue::str("17")),
                ("options", JsonValue::strs(["-nowarn", "-Xmaxerrs", "500"])),
            ]);
            let resp = jc
                .run_with_timeout("compile", &req, oracle::JAVACHECK_TIMEOUT)
                .unwrap_or_else(|e| panic!("javac compile: {e}"));
            if let Some(ds) = resp.get("diagnostics") {
                for d in ds.items() {
                    if d.get("kind").and_then(JsonValue::as_string).as_deref() == Some("ERROR") {
                        java_diags.push(d.clone());
                    }
                }
            }
            produced_dirs.push(java_out);
        }
        (kt_diags, java_diags, produced_dirs)
    }

    struct RecompiledSet {
        orig_dir: PathBuf,
        recomp_dirs: Vec<PathBuf>,
        stubs: Vec<PathBuf>,
        removed_units: Vec<String>,
        tainted: Vec<JsonValue>,
        methods: Vec<JsonValue>,
        expected_missing: BTreeSet<(String, String, String)>,
        compiled_units: usize,
    }

    fn prepare_set(
        kt: &Ktcheck,
        jc: &Javacheck,
        set: &str,
        variant_name: &str,
        suffix: &str,
        scratch: &Path,
    ) -> RecompiledSet {
        let dex_name = format!("kotlin-{set}{suffix}.dex");
        let dex_path = dexrs_testkit::fixtures_dir().join(&dex_name);
        let libs = dexrs_testkit::kotlin_fixture_classpath(set).unwrap_or_default();
        let mut base_cp = libs.clone();
        if let Ok(aj) = dexrs_testkit::android_jar() {
            base_cp.push(aj);
        }

        let work = scratch.join(format!("{set}-{variant_name}"));
        let orig_dir = work.join("orig_cls");
        compile_original_set(kt, jc, set, &base_cp, &orig_dir);

        let artifact = common::open(&dex_path);
        let entries = common::entries(&artifact);
        let program = common::program(&entries, common::class_set());

        let mut opts = DecompileOptions {
            target: OutputTarget::Kotlin,
            kotlin_libraries: libs.clone(),
            verify: Some(VerifyMode::Off),
            ..oracle::options()
        };
        let mut removed: BTreeMap<UnitId, String> = BTreeMap::new();
        let mut forced_ever: BTreeSet<MethodId> = BTreeSet::new();

        let do_export = |o: &DecompileOptions, dir: &Path| -> (Plan, ExportReport) {
            let _ = std::fs::remove_dir_all(dir);
            let plan = dexrs_decompile::plan(&program, o, &Hooks::none());
            let report = dexrs_decompile::export(&program, &plan, dir, o, &Hooks::none());
            assert!(report.errors.is_empty(), "{dex_name}: {:?}", report.errors);
            (plan, report)
        };

        let units_by_file = |rep: &ExportReport, rem: &BTreeMap<UnitId, String>, dir: &Path| {
            let mut m: BTreeMap<PathBuf, Vec<UnitId>> = BTreeMap::new();
            for u in &rep.units {
                if rem.contains_key(&u.unit) || u.path.is_empty() {
                    continue;
                }
                let p = dir.join(&u.path);
                if p.is_file() {
                    m.entry(p).or_default().push(u.unit);
                }
            }
            m
        };

        let build_groups =
            |pl: &Plan, rep: &ExportReport, rem: &BTreeMap<UnitId, String>, dir: &Path| {
                let planned = pl
                    .kotlin()
                    .and_then(|k| k.as_any().downcast_ref::<KotlinPlanned>());
                let mut kt_groups: BTreeMap<
                    (String, &'static str, Option<&'static str>, bool),
                    Vec<PathBuf>,
                > = BTreeMap::new();
                let mut java_files: Vec<PathBuf> = Vec::new();
                let mut seen_kt: BTreeSet<PathBuf> = BTreeSet::new();
                let use_compose = set == "compose";
                for u in &rep.units {
                    if rem.contains_key(&u.unit) || u.path.is_empty() {
                        continue;
                    }
                    let p = dir.join(&u.path);
                    if !p.is_file() {
                        continue;
                    }
                    if p.extension().is_some_and(|e| e == "kt") {
                        if !seen_kt.insert(p.clone()) {
                            continue;
                        }
                        let key = if let Some(pk) = planned {
                            (
                                pk.units.module_name(u.unit).to_owned(),
                                jvm_default_str(pk.units.jvm_default_mode(u.unit)),
                                concat_str(pk.units.concat_mode(u.unit)),
                                use_compose,
                            )
                        } else {
                            ("main".to_owned(), "enable", None, use_compose)
                        };
                        kt_groups.entry(key).or_default().push(p);
                    } else if p.extension().is_some_and(|e| e == "java") {
                        java_files.push(p);
                    }
                }
                (kt_groups.into_iter().collect::<Vec<_>>(), java_files)
            };

        let mut src_dir = work.join("src_r0");
        let (mut plan, mut report) = do_export(&opts, &src_dir);

        // Compile rounds with method-level forcing.
        for round in 1..=(ROUNDS + 1) {
            let (kt_groups, java_files) = build_groups(&plan, &report, &removed, &src_dir);
            if kt_groups.is_empty() && java_files.is_empty() {
                break;
            }
            let out_dir = work.join(format!("cls_r{round}"));
            let (kt_diags, java_diags, _) =
                compile_round(kt, jc, &kt_groups, &java_files, &base_cp, &out_dir);
            if kt_diags.is_empty() && java_diags.is_empty() {
                break;
            }
            let by_file = units_by_file(&report, &removed, &src_dir);
            let mut map_cache: BTreeMap<PathBuf, (dexrs_ast::SourceMap, Vec<u16>)> =
                BTreeMap::new();
            let mut changed = false;
            let mut unattributed_files: BTreeSet<PathBuf> = BTreeSet::new();
            for d in kt_diags.iter().chain(java_diags.iter()) {
                let Some(src) = d.get("source").and_then(JsonValue::as_string) else {
                    continue;
                };
                let path = PathBuf::from(&src);
                let pos = d
                    .get("start")
                    .or_else(|| d.get("position"))
                    .and_then(JsonValue::as_u64);
                let (map, utf16) = map_cache.entry(path.clone()).or_insert_with(|| {
                    let map_path = PathBuf::from(format!("{}.map", path.display()));
                    let m = oracle::read_map(&map_path);
                    let txt = std::fs::read_to_string(&path).unwrap_or_default();
                    (m, txt.encode_utf16().collect())
                });
                match oracle::place(map, utf16, pos) {
                    oracle::Place::Method(m) if opts.force_fallback.insert(m) => {
                        forced_ever.insert(m);
                        changed = true;
                    }
                    _ => {
                        unattributed_files.insert(path);
                    }
                }
            }
            if !changed || round > ROUNDS {
                let mut err_files = unattributed_files;
                for d in kt_diags.iter().chain(java_diags.iter()) {
                    if let Some(src) = d.get("source").and_then(JsonValue::as_string) {
                        err_files.insert(PathBuf::from(src));
                    }
                }
                for f in err_files {
                    if let Some(uids) = by_file.get(&f) {
                        for &uid in uids {
                            removed
                                .entry(uid)
                                .or_insert_with(|| format!("compile error in round {round}"));
                        }
                    }
                }
                break;
            }
            src_dir = work.join(format!("src_r{round}"));
            let (np, nr) = do_export(&opts, &src_dir);
            plan = np;
            report = nr;
        }

        // Final round against original classes.
        let mut final_cp = base_cp.clone();
        final_cp.push(orig_dir.clone());
        let recomp_root = work.join("recomp_cls");
        let mut recomp_dirs = Vec::new();
        for _ in 0..32 {
            let (kt_groups, java_files) = build_groups(&plan, &report, &removed, &src_dir);
            if kt_groups.is_empty() && java_files.is_empty() {
                recomp_dirs.clear();
                break;
            }
            let (kt_diags, java_diags, dirs) =
                compile_round(kt, jc, &kt_groups, &java_files, &final_cp, &recomp_root);
            if kt_diags.is_empty() && java_diags.is_empty() {
                recomp_dirs = dirs;
                break;
            }
            let by_file = units_by_file(&report, &removed, &src_dir);
            let mut any = false;
            for d in kt_diags.iter().chain(java_diags.iter()) {
                if let Some(src) = d.get("source").and_then(JsonValue::as_string) {
                    if let Some(uids) = by_file.get(&PathBuf::from(src)) {
                        for &uid in uids {
                            removed
                                .entry(uid)
                                .or_insert_with(|| "final round error".to_owned());
                            any = true;
                        }
                    }
                }
            }
            if !any {
                for uids in by_file.values() {
                    for &uid in uids {
                        removed
                            .entry(uid)
                            .or_insert_with(|| "final round unattributed".to_owned());
                    }
                }
                break;
            }
        }

        let mut bad: BTreeSet<MethodId> = forced_ever;
        let mut expected_missing: BTreeSet<(String, String, String)> = BTreeSet::new();
        let sym = program.symbols();
        for u in &report.units {
            for m in &u.methods {
                let renamed = plan
                    .aliases()
                    .method(m.method)
                    .and_then(|a| a.renamed_from.as_deref())
                    .is_some();
                if m.tier > Tier::Statement || renamed {
                    bad.insert(m.method);
                }
                let ms = sym.method(m.method);
                let mname = sym.get_string(ms.name).unwrap_or("");
                let is_synth_lambda = mname.contains("$lambda$");
                if renamed || (is_synth_lambda && (m.tier > Tier::Statement || m.hidden.is_some()))
                {
                    let cls = common::binary(&program, ms.class).replace('/', ".");
                    let desc = sym.proto_descriptor(ms.proto);
                    expected_missing.insert((cls, mname.to_owned(), desc));
                }
            }
        }
        let tainted = exec_input::fallback_tainted(&program, &bad);
        let methods = exec_input::dex_methods(&dex_path);

        let mut removed_units = Vec::new();
        let mut compiled_units = 0usize;
        for u in &report.units {
            if removed.contains_key(&u.unit) || u.path.is_empty() {
                if let Some(def) = program.get_class_by_id(u.top) {
                    removed_units.push(common::binary(&program, def.ty).replace('/', "."));
                }
            } else {
                compiled_units += 1;
            }
        }
        removed_units.sort();
        removed_units.dedup();

        RecompiledSet {
            orig_dir,
            recomp_dirs,
            stubs: libs,
            removed_units,
            tainted,
            methods,
            expected_missing,
            compiled_units,
        }
    }

    #[test]
    fn kotlin_execution_equivalence() {
        let Some(_) = common::class_set() else {
            return;
        };
        let kt = match dexrs_testkit::ktcheck() {
            Ok(kt) => kt,
            Err(why) => {
                eprintln!("kotlin_execution_equivalence: skipped ({why})");
                return;
            }
        };
        let jc = match dexrs_testkit::javacheck() {
            Ok(jc) => jc,
            Err(why) => {
                eprintln!("kotlin_execution_equivalence: skipped ({why})");
                return;
            }
        };

        let sets = selected_sets();
        let variants = selected_variants();
        let scratch = dexrs_testkit::ScratchDir::new("dexrs-kotlin-exec");
        let mut total_executed = 0u64;
        let mut differences = Vec::new();

        for (vname, suffix) in variants {
            let mut exec_sets = Vec::new();
            let mut expected_by_set: BTreeMap<String, BTreeSet<(String, String, String)>> =
                BTreeMap::new();
            for set in &sets {
                let prepared = prepare_set(kt, jc, set, vname, suffix, scratch.path());
                if prepared.compiled_units == 0 || prepared.recomp_dirs.is_empty() {
                    println!("kotlin-exec {vname} {set}: 0 compiled units (skipped)");
                    continue;
                }
                expected_by_set.insert(set.clone(), prepared.expected_missing);
                exec_sets.push(JsonValue::object([
                    ("name", JsonValue::str(set)),
                    (
                        "original",
                        JsonValue::strs([prepared.orig_dir.display().to_string()]),
                    ),
                    (
                        "recompiled",
                        JsonValue::strs(
                            prepared
                                .recomp_dirs
                                .iter()
                                .map(|p| p.display().to_string())
                                .collect::<Vec<_>>(),
                        ),
                    ),
                    (
                        "stubs",
                        JsonValue::strs(
                            prepared
                                .stubs
                                .iter()
                                .map(|p| p.display().to_string())
                                .collect::<Vec<_>>(),
                        ),
                    ),
                    ("removed_units", JsonValue::strs(prepared.removed_units)),
                    ("fallback_tainted", JsonValue::Array(prepared.tainted)),
                    ("methods", JsonValue::Array(prepared.methods)),
                ]));
            }
            if exec_sets.is_empty() {
                continue;
            }
            let input = JsonValue::object([
                ("variant", JsonValue::str(&format!("kotlin-{vname}"))),
                ("sets", JsonValue::Array(exec_sets)),
            ]);
            let result = jc
                .run_with_timeout("exec", &input, Duration::from_secs(1800))
                .unwrap_or_else(|e| panic!("javacheck exec kotlin-{vname}: {e}"));
            println!("== kotlin exec variant {vname} ==");
            for s in result.get("sets").map(JsonValue::items).unwrap_or_default() {
                let name = s
                    .get("name")
                    .and_then(JsonValue::as_string)
                    .unwrap_or_default();
                if let Some(err) = s.get("error") {
                    let msg = err.as_string().unwrap_or_default();
                    println!("{name:14} error: {msg}");
                    differences.push(format!("{vname} {name}: {msg}"));
                    continue;
                }
                let c = s.get("counts").unwrap();
                let executed = count(c, "executed");
                let diffs = count(c, "differences");
                total_executed += executed;
                println!(
                    "{name:14} calls {:5} executed {:5} nondet {:3} diverges {:3} fallback-reached {:3} fallback-tainted {:4} unit-excluded {:4} differences {:2} coverage {}/{}",
                    count(c, "calls"),
                    executed,
                    count(c, "nondeterministic"),
                    count(c, "original_diverges"),
                    count(c, "fallback_reached"),
                    count(c, "fallback_tainted"),
                    count(c, "unit_excluded"),
                    diffs,
                    count(c, "coverage_executed"),
                    count(c, "coverage_callable"),
                );
                let mut unexpected_diffs = 0u64;
                let expected = expected_by_set.get(&name);
                for d in s
                    .get("differences")
                    .map(JsonValue::items)
                    .unwrap_or_default()
                {
                    let is_expected_missing = d.get("missing").is_some()
                        && d.get("subject").is_some_and(|sub| {
                            let cls = sub
                                .get("class")
                                .and_then(JsonValue::as_string)
                                .unwrap_or_default();
                            let nm = sub
                                .get("name")
                                .and_then(JsonValue::as_string)
                                .unwrap_or_default();
                            let desc = sub
                                .get("descriptor")
                                .and_then(JsonValue::as_string)
                                .unwrap_or_default();
                            expected.is_some_and(|e| e.contains(&(cls, nm, desc)))
                        });
                    if !is_expected_missing {
                        unexpected_diffs += 1;
                        if unexpected_diffs <= 10 {
                            println!("    difference: {}", d.to_json());
                        }
                    }
                }
                if unexpected_diffs > 0 {
                    differences.push(format!("{vname} {name}: {unexpected_diffs} differences"));
                }
                let _ = diffs;
            }
        }

        assert!(
            total_executed > 0,
            "Kotlin execution oracle executed 0 calls across all selected sets"
        );
        assert!(
            differences.is_empty(),
            "Kotlin execution-equivalence differences found:\n  {}",
            differences.join("\n  ")
        );
    }
}
