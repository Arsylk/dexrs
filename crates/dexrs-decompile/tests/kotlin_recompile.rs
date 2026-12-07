//! The kotlinc recompile oracle (`docs/KOTLIN.md` §10.2) over `dexrs_testkit::ktcheck`
//! (serve mode) and `dexrs_testkit::javacheck`.
//!
//! Exports the d8 and `.r8` variants of the Kotlin fixture sets with `--target kotlin`,
//! the platform-matched class set, each set's `--kotlin-lib` jars and `--verify report`,
//! runs round 0 (`ktcheck parse`), up to 6 + 1 compile rounds attributing errors through
//! `.kt.map` / `.java.map`, and a final round with the original compiled classes on the
//! class path. Also exports the `compose` set with `--compose-plain` (no Compose plugin).
//!
//! `DEXRS_ORACLE_SETS=a,b` limits the sets; `DEXRS_KOTLIN_VARIANTS=d8,r8,r8o` selects
//! variants (default: `d8,r8`). Thresholds (70% overall, 40% per set in d8 and `.r8`) are
//! asserted only when `DEXRS_ORACLE_ASSERT` is set (Phase 4 K1 reports the baseline without
//! a threshold, `docs/ROADMAP.md` Phase 4).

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
    use std::time::{Duration, Instant};

    use dexrs_ast::{ConcatMode, JvmDefaultMode, Tier};
    use dexrs_decompile::{
        DecompileOptions, ExportReport, Hooks, OutputTarget, TierCounts, VerifyMode,
    };
    use dexrs_idioms::{Plan, UnitId};
    use dexrs_kotlin::KotlinPlanned;
    use dexrs_model::MethodId;
    use dexrs_testkit::{Javacheck, JsonValue, Ktcheck};

    use super::common::{self, oracle};

    const ROUNDS: usize = 6;
    const KT_TIMEOUT: Duration = Duration::from_secs(600);

    #[derive(Clone, Copy)]
    struct KtVariant {
        name: &'static str,
        suffix: &'static str,
        use_libs: bool,
    }

    const ALL_VARIANTS: [KtVariant; 3] = [
        KtVariant {
            name: "d8",
            suffix: "",
            use_libs: true,
        },
        KtVariant {
            name: "r8",
            suffix: ".r8",
            use_libs: true,
        },
        KtVariant {
            name: "r8o",
            suffix: ".r8o",
            use_libs: false,
        },
    ];

    struct SetResult {
        set: String,
        ok: usize,
        denom: usize,
        candidate_denom: usize,
        tiers: TierCounts,
        fallbacks: Vec<(String, u64)>,
        removed: Vec<(String, String)>,
        factories: BTreeMap<String, usize>,
        forced: usize,
        rounds: usize,
        export_time: Duration,
        compile_time: Duration,
    }

    /// `DEXRS_ORACLE_VERBOSE` set prints every diagnostic, removed unit and forced method.
    fn verbose() -> bool {
        std::env::var_os("DEXRS_ORACLE_VERBOSE").is_some()
    }

    fn selected_sets() -> Vec<String> {
        let all = dexrs_testkit::kotlin_fixture_sets();
        match std::env::var("DEXRS_ORACLE_SETS") {
            Ok(v) if !v.trim().is_empty() => {
                let want: BTreeSet<String> = v
                    .split(',')
                    .map(|s| s.trim().to_owned())
                    .filter(|s| !s.is_empty())
                    .collect();
                all.into_iter().filter(|s| want.contains(s)).collect()
            }
            _ => all,
        }
    }

    fn selected_variants() -> Vec<KtVariant> {
        match std::env::var("DEXRS_KOTLIN_VARIANTS") {
            Ok(v) if !v.trim().is_empty() => {
                let want: BTreeSet<String> = v
                    .split(',')
                    .map(|s| s.trim().to_owned())
                    .filter(|s| !s.is_empty())
                    .collect();
                ALL_VARIANTS
                    .iter()
                    .copied()
                    .filter(|vr| want.contains(vr.name))
                    .collect()
            }
            _ => vec![ALL_VARIANTS[0], ALL_VARIANTS[1]],
        }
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

    /// Whether `orig` (dotted original class name from an R8 mapping file) belongs to one of
    /// the bundled libraries excluded from `.r8o` denominators (`docs/KOTLIN.md` §10.1).
    fn is_bundled_library_original(orig: &str) -> bool {
        orig.starts_with("kotlin.")
            || orig.starts_with("kotlinx.")
            || orig.starts_with("androidx.")
            || orig.starts_with("_COROUTINE.")
            || orig.starts_with("org.jetbrains.")
    }

    /// Parses an R8 `ProGuard` mapping file (`<orig> -> <obf>:`) and returns the binary names
    /// (`a/b/C`) of classes whose original names belong to bundled libraries.
    fn parse_r8o_excluded_classes(mapping: &str) -> BTreeSet<String> {
        let mut excluded = BTreeSet::new();
        for line in mapping.lines() {
            if line.is_empty()
                || line.starts_with('#')
                || line.starts_with(' ')
                || line.starts_with('\t')
            {
                continue;
            }
            let Some((orig, rest)) = line.split_once(" -> ") else {
                continue;
            };
            let obf = rest.trim().trim_end_matches(':');
            if !obf.is_empty() && is_bundled_library_original(orig.trim()) {
                excluded.insert(obf.replace('.', "/"));
            }
        }
        excluded
    }

    /// Loads the `.r8o` mapping file for `set` (if present) and returns the binary names of
    /// bundled library classes to exclude from `.r8o` denominators (`docs/KOTLIN.md` §10.1).
    fn r8o_excluded_classes(set: &str) -> BTreeSet<String> {
        let plain = dexrs_testkit::refs_dir().join(format!("kotlin-{set}.r8o.mapping.txt"));
        let gz = dexrs_testkit::refs_dir().join(format!("kotlin-{set}.r8o.mapping.txt.gz"));
        let path = if plain.is_file() {
            plain
        } else if gz.is_file() {
            gz
        } else {
            return BTreeSet::new();
        };
        let bytes = dexrs_testkit::read_ref(&path);
        let text = String::from_utf8_lossy(&bytes);
        parse_r8o_excluded_classes(&text)
    }

    /// Extracts error diagnostics from a `ktcheck` compile response, treating both `ERROR` and
    /// `EXCEPTION` diagnostics as errors and synthesising an unattributed error if `success` is
    /// not `true` without diagnostics.
    fn collect_kt_errors(resp: &JsonValue, out: &mut Vec<JsonValue>) {
        let before = out.len();
        if let Some(ds) = resp.get("diagnostics") {
            for d in ds.items() {
                let is_kind_err = d
                    .get("kind")
                    .and_then(JsonValue::as_string)
                    .is_some_and(|k| k.eq_ignore_ascii_case("ERROR"));
                let is_sev_err = d
                    .get("severity")
                    .and_then(JsonValue::as_string)
                    .is_some_and(|s| {
                        s.eq_ignore_ascii_case("ERROR") || s.eq_ignore_ascii_case("EXCEPTION")
                    });
                if is_kind_err || is_sev_err {
                    out.push(d.clone());
                }
            }
        }
        let succeeded = resp.get("success").and_then(JsonValue::as_bool) == Some(true);
        let nonzero_exit = resp
            .get("exit_code")
            .and_then(JsonValue::as_i64)
            .is_some_and(|c| c != 0);
        if (!succeeded || nonzero_exit) && out.len() == before {
            out.push(JsonValue::object([
                ("kind", JsonValue::str("ERROR")),
                (
                    "message",
                    JsonValue::str("kotlinc exited with failure without an error diagnostic"),
                ),
            ]));
        }
    }

    type KtGroupKey = (String, &'static str, Option<&'static str>, bool);

    /// Compiles one Kotlin file group (plus any live Java files so kotlinc can read them)
    /// and then compiles live Java files with javac against kotlinc's output.
    #[allow(
        clippy::too_many_arguments,
        reason = "oracle compile helper passes both compiler handles, groups, classpath, out dir, and timer"
    )]
    fn compile_round(
        kt: &Ktcheck,
        jc: &Javacheck,
        kt_groups: &[(KtGroupKey, Vec<PathBuf>)],
        java_files: &[PathBuf],
        classpath: &[PathBuf],
        out_dir: &Path,
        compile_time: &mut Duration,
    ) -> (Vec<JsonValue>, Vec<JsonValue>) {
        let mut kt_diags = Vec::new();
        let mut java_diags = Vec::new();
        let _ = std::fs::remove_dir_all(out_dir);
        std::fs::create_dir_all(out_dir).unwrap();

        for (i, ((module, jdef, concat, use_compose), kt_files)) in kt_groups.iter().enumerate() {
            if kt_files.is_empty() {
                continue;
            }
            let group_out = out_dir.join(format!("kt_{i}"));
            std::fs::create_dir_all(&group_out).unwrap();
            let mut sources = kt_files.clone();
            sources.extend(java_files.iter().cloned());
            let mut plugins = Vec::new();
            if *use_compose {
                if let Some(p) = &kt.kotlin().compose_plugin {
                    plugins.push(p.clone());
                }
            }
            let mut fields: Vec<(&str, JsonValue)> = vec![
                ("sources", path_array(&sources)),
                ("output", JsonValue::str(&group_out.display().to_string())),
                ("classpath", path_array(classpath)),
                ("module_name", JsonValue::str(module)),
                ("jvm_target", JsonValue::str("17")),
                ("jvm_default", JsonValue::str(jdef)),
                ("assertions", JsonValue::str("jvm")),
                ("flags", JsonValue::strs(["-nowarn"])),
            ];
            if let Some(sc) = concat {
                fields.push(("string_concat", JsonValue::str(sc)));
            }
            if !plugins.is_empty() {
                fields.push(("plugins", path_array(&plugins)));
            }
            let req = JsonValue::object(fields);
            let t = Instant::now();
            let resp = kt
                .run_with_timeout("compile", &req, KT_TIMEOUT)
                .unwrap_or_else(|e| panic!("ktcheck compile: {e}"));
            *compile_time += t.elapsed();
            collect_kt_errors(&resp, &mut kt_diags);
        }

        if !java_files.is_empty() {
            let java_out = out_dir.join("java");
            std::fs::create_dir_all(&java_out).unwrap();
            let mut cp = Vec::new();
            for i in 0..kt_groups.len() {
                let d = out_dir.join(format!("kt_{i}"));
                if d.is_dir() {
                    cp.push(d);
                }
            }
            cp.extend(classpath.iter().cloned());
            let req = JsonValue::object([
                ("sources", path_array(java_files)),
                ("output", JsonValue::str(&java_out.display().to_string())),
                ("classpath", path_array(&cp)),
                ("release", JsonValue::str("17")),
                ("options", JsonValue::strs(["-nowarn", "-Xmaxerrs", "500"])),
            ]);
            let t = Instant::now();
            let resp = jc
                .run_with_timeout("compile", &req, oracle::JAVACHECK_TIMEOUT)
                .unwrap_or_else(|e| panic!("javacheck compile: {e}"));
            *compile_time += t.elapsed();
            let before = java_diags.len();
            if let Some(ds) = resp.get("diagnostics") {
                for d in ds.items() {
                    if d.get("kind").and_then(JsonValue::as_string).as_deref() == Some("ERROR") {
                        java_diags.push(d.clone());
                    }
                }
            }
            if resp.get("success").and_then(JsonValue::as_bool) != Some(true)
                && java_diags.len() == before
            {
                java_diags.push(JsonValue::object([
                    ("kind", JsonValue::str("ERROR")),
                    (
                        "message",
                        JsonValue::str("javac exited with failure without an error diagnostic"),
                    ),
                ]));
            }
        }

        (kt_diags, java_diags)
    }

    #[allow(
        clippy::too_many_arguments,
        reason = "oracle driver per fixture set takes compiler handles, framework, variant, and scratch dir"
    )]
    fn run_set(
        kt: &Ktcheck,
        jc: &Javacheck,
        framework: &dexrs_model::ClassSet,
        set: &str,
        variant: KtVariant,
        compose_plain: bool,
        scratch: &Path,
    ) -> SetResult {
        let dex_name = format!("kotlin-{set}{}.dex", variant.suffix);
        let dex_path = dexrs_testkit::fixtures_dir().join(&dex_name);
        let artifact = common::open(&dex_path);
        let entries = common::entries(&artifact);
        let program = common::program(&entries, Some(framework));
        let libs = if variant.use_libs {
            dexrs_testkit::kotlin_fixture_classpath(set).unwrap_or_default()
        } else {
            Vec::new()
        };
        if verbose() {
            for l in &libs {
                println!("    [{set} {}] lib {}", variant.name, l.display());
            }
        }
        let mut base_cp = Vec::new();
        if let Ok(android) = dexrs_testkit::android_jar() {
            base_cp.push(android);
        }
        base_cp.extend(libs.iter().cloned());

        // Original compiled classes for the final round (§10.2 step 4).
        let orig_dir = scratch.join(format!(
            "orig-{set}-{}{}",
            variant.name,
            if compose_plain { "-plain" } else { "" }
        ));
        let orig_cp: Option<PathBuf> = if variant.use_libs {
            std::fs::create_dir_all(&orig_dir).unwrap();
            let orig_resp = dexrs_testkit::compile_kotlin_fixture(kt, set, &orig_dir)
                .unwrap_or_else(|e| panic!("compile_kotlin_fixture({set}) failed: {e}"));
            assert_eq!(
                orig_resp.get("success").and_then(JsonValue::as_bool),
                Some(true),
                "compile_kotlin_fixture({set}) did not succeed: {orig_resp:?}"
            );
            Some(orig_dir)
        } else {
            let jar = dexrs_testkit::fixtures_dir().join(format!("kotlin-{set}.r8o.jar"));
            jar.is_file().then_some(jar)
        };
        let excluded_r8o = if variant.name == "r8o" {
            r8o_excluded_classes(set)
        } else {
            BTreeSet::new()
        };

        let mut opts = DecompileOptions {
            target: OutputTarget::Kotlin,
            kotlin_libraries: libs,
            compose_plain,
            verify: Some(VerifyMode::Report),
            threads: 3,
            ..oracle::options()
        };
        let mut export_time = Duration::ZERO;
        let mut compile_time = Duration::ZERO;
        let mut removed: BTreeMap<UnitId, String> = BTreeMap::new();
        let mut factories: BTreeMap<String, usize> = BTreeMap::new();
        let mut forced_ever: BTreeSet<MethodId> = BTreeSet::new();
        let mut rounds = 0usize;

        let work = scratch.join(format!(
            "run-{set}-{}{}",
            variant.name,
            if compose_plain { "-plain" } else { "" }
        ));
        let do_export = |opts: &DecompileOptions,
                         dir: &Path,
                         export_time: &mut Duration|
         -> (Plan, ExportReport) {
            let _ = std::fs::remove_dir_all(dir);
            let t = Instant::now();
            let plan = dexrs_decompile::plan(&program, opts, &Hooks::none());
            let report = dexrs_decompile::export(&program, &plan, dir, opts, &Hooks::none());
            *export_time += t.elapsed();
            assert!(report.errors.is_empty(), "{dex_name}: {:?}", report.errors);
            (plan, report)
        };

        let mut src_dir = work.join("src_r0");
        let (mut plan, mut report) = do_export(&opts, &src_dir, &mut export_time);

        // Map relative file path -> units printed into that file.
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

        // Round 0: parse every `.kt` file.
        {
            let by_file = units_by_file(&report, &removed, &src_dir);
            let kt_files: Vec<PathBuf> = by_file
                .keys()
                .filter(|p| p.extension().is_some_and(|e| e == "kt"))
                .cloned()
                .collect();
            if !kt_files.is_empty() {
                let req = JsonValue::object([("sources", path_array(&kt_files))]);
                let t = Instant::now();
                let resp = kt
                    .run_with_timeout("parse", &req, KT_TIMEOUT)
                    .unwrap_or_else(|e| panic!("ktcheck parse: {e}"));
                compile_time += t.elapsed();
                if let Some(us) = resp.get("units") {
                    for u in us.items() {
                        let ok = u.get("ok").and_then(JsonValue::as_bool).unwrap_or(true);
                        if !ok {
                            let src = u
                                .get("source")
                                .and_then(JsonValue::as_string)
                                .unwrap_or_default();
                            let msg = u
                                .get("errors")
                                .and_then(|e| e.items().first())
                                .and_then(|e| e.get("message"))
                                .and_then(JsonValue::as_string)
                                .unwrap_or_else(|| "syntax error".to_owned());
                            if verbose() {
                                for e in u.get("errors").map_or(&[][..], JsonValue::items) {
                                    println!("    [{set} {}] parse {src}: {e}", variant.name);
                                }
                            }
                            if let Some(uids) = by_file.get(&PathBuf::from(&src)) {
                                for &uid in uids {
                                    removed.insert(uid, format!("parse: {msg}"));
                                }
                            }
                        }
                    }
                }
            }
        }

        // Helper to group live `.kt` files by Kotlin module (merging per-unit `jvm_default` and
        // `concat` modes across the module so mutually-referencing R8-split files stay in one
        // `kotlinc` invocation).
        let build_groups = |pl: &Plan,
                            rep: &ExportReport,
                            rem: &BTreeMap<UnitId, String>,
                            dir: &Path| {
            type ModBatch = (&'static str, Option<&'static str>, Vec<PathBuf>);
            let planned = pl
                .kotlin()
                .and_then(|k| k.as_any().downcast_ref::<KotlinPlanned>());
            let mut by_mod: BTreeMap<(String, bool), ModBatch> = BTreeMap::new();
            let mut java_files: Vec<PathBuf> = Vec::new();
            let mut seen_kt: BTreeSet<PathBuf> = BTreeSet::new();
            let use_compose = set == "compose" && !compose_plain;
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
                    let (module, jdef, concat) = if let Some(pk) = planned {
                        (
                            pk.units.module_name(u.unit).to_owned(),
                            jvm_default_str(pk.units.jvm_default_mode(u.unit)),
                            concat_str(pk.units.concat_mode(u.unit)),
                        )
                    } else {
                        ("main".to_owned(), "enable", None)
                    };
                    let entry =
                        by_mod
                            .entry((module, use_compose))
                            .or_insert(("enable", None, Vec::new()));
                    if jdef == "disable" || (jdef == "no-compatibility" && entry.0 == "enable") {
                        entry.0 = jdef;
                    }
                    if concat.is_some() {
                        entry.1 = concat;
                    }
                    entry.2.push(p);
                } else if p.extension().is_some_and(|e| e == "java") {
                    java_files.push(p);
                }
            }
            let groups: Vec<(KtGroupKey, Vec<PathBuf>)> = by_mod
                .into_iter()
                .map(|((module, comp), (jdef, concat, files))| {
                    ((module, jdef, concat, comp), files)
                })
                .collect();
            (groups, java_files)
        };

        // Rounds 1..=ROUNDS+1.
        for round in 1..=(ROUNDS + 1) {
            rounds = round;
            let (kt_groups, java_files) = build_groups(&plan, &report, &removed, &src_dir);
            if kt_groups.is_empty() && java_files.is_empty() {
                break;
            }
            let out_dir = work.join(format!("cls_r{round}"));
            let (kt_diags, java_diags) = compile_round(
                kt,
                jc,
                &kt_groups,
                &java_files,
                &base_cp,
                &out_dir,
                &mut compile_time,
            );
            if kt_diags.is_empty() && java_diags.is_empty() {
                break;
            }

            let by_file = units_by_file(&report, &removed, &src_dir);
            let mut changed = false;
            let mut unattributed_files: BTreeSet<PathBuf> = BTreeSet::new();
            let mut map_cache: BTreeMap<PathBuf, (dexrs_ast::SourceMap, Vec<u16>)> =
                BTreeMap::new();

            for d in kt_diags.iter().chain(java_diags.iter()) {
                let factory = d
                    .get("factory")
                    .or_else(|| d.get("code"))
                    .and_then(JsonValue::as_string)
                    .unwrap_or_else(|| "UNKNOWN".to_owned());
                *factories.entry(factory.clone()).or_default() += 1;
                if verbose() {
                    let msg = d
                        .get("message")
                        .and_then(JsonValue::as_string)
                        .unwrap_or_default();
                    let src = d
                        .get("source")
                        .and_then(JsonValue::as_string)
                        .unwrap_or_default();
                    let file = src.rsplit('/').next().unwrap_or_default().to_owned();
                    println!(
                        "    [{set} {} r{round}] {factory} {file}: {}",
                        variant.name,
                        msg.lines().next().unwrap_or_default()
                    );
                }
                let Some(src) = d.get("source").and_then(JsonValue::as_string) else {
                    continue;
                };
                let path = PathBuf::from(&src);
                if !by_file.contains_key(&path) {
                    continue;
                }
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
                    oracle::Place::Imports => {
                        let mut added = false;
                        if let Some(uids) = by_file.get(&path) {
                            for &uid in uids {
                                if let Some(up) = plan.unit(uid) {
                                    added |= opts.print.qualify_all.insert(up.top());
                                }
                            }
                        }
                        if added {
                            changed = true;
                        } else {
                            unattributed_files.insert(path);
                        }
                    }
                    oracle::Place::Declaration(c) => {
                        if opts.erase_class.insert(c) {
                            changed = true;
                        } else {
                            unattributed_files.insert(path);
                        }
                    }
                    oracle::Place::Method(m) => {
                        if opts.force_fallback.insert(m) {
                            forced_ever.insert(m);
                            changed = true;
                        } else {
                            unattributed_files.insert(path);
                        }
                    }
                }
            }

            if !changed || round > ROUNDS {
                let mut err_files: BTreeSet<PathBuf> = unattributed_files;
                for d in kt_diags.iter().chain(java_diags.iter()) {
                    if let Some(src) = d.get("source").and_then(JsonValue::as_string) {
                        err_files.insert(PathBuf::from(src));
                    }
                }
                let mut removed_any = false;
                for f in err_files {
                    if let Some(uids) = by_file.get(&f) {
                        for &uid in uids {
                            if removed
                                .entry(uid)
                                .or_insert_with(|| format!("compile error in round {round}"))
                                .contains("round")
                            {
                                removed_any = true;
                            }
                        }
                    }
                }
                if !removed_any {
                    // Errors with no source file: remove remaining files to terminate.
                    for uids in by_file.values() {
                        for &uid in uids {
                            removed
                                .entry(uid)
                                .or_insert_with(|| format!("unattributed error in round {round}"));
                        }
                    }
                    break;
                }
                continue;
            }
            src_dir = work.join(format!("src_r{round}"));
            let (new_plan, new_report) = do_export(&opts, &src_dir, &mut export_time);
            plan = new_plan;
            report = new_report;
        }

        // Final round: compile remaining files with original classes on classpath.
        let mut final_cp = base_cp.clone();
        if let Some(orig) = orig_cp {
            final_cp.push(orig);
        }
        let mut final_clean = false;
        for attempt in 0..64 {
            let (kt_groups, java_files) = build_groups(&plan, &report, &removed, &src_dir);
            if kt_groups.is_empty() && java_files.is_empty() {
                final_clean = true;
                break;
            }
            let out_dir = work.join(format!("cls_final_{attempt}"));
            let (kt_diags, java_diags) = compile_round(
                kt,
                jc,
                &kt_groups,
                &java_files,
                &final_cp,
                &out_dir,
                &mut compile_time,
            );
            if kt_diags.is_empty() && java_diags.is_empty() {
                final_clean = true;
                break;
            }
            let by_file = units_by_file(&report, &removed, &src_dir);
            let mut removed_any = false;
            for d in kt_diags.iter().chain(java_diags.iter()) {
                if let Some(src) = d.get("source").and_then(JsonValue::as_string) {
                    if let Some(uids) = by_file.get(&PathBuf::from(src)) {
                        for &uid in uids {
                            removed
                                .entry(uid)
                                .or_insert_with(|| "final round error".to_owned());
                            removed_any = true;
                        }
                    }
                }
            }
            if !removed_any {
                for uids in by_file.values() {
                    for &uid in uids {
                        removed
                            .entry(uid)
                            .or_insert_with(|| "final round unattributed error".to_owned());
                    }
                }
                break;
            }
        }
        if !final_clean {
            for u in &report.units {
                removed
                    .entry(u.unit)
                    .or_insert_with(|| "final round did not converge".to_owned());
            }
        }

        // Compute denominator, Kotlin coverage, and recompiling methods (§10.1, §10.2).
        let planned = plan
            .kotlin()
            .and_then(|k| k.as_any().downcast_ref::<KotlinPlanned>());
        let mut ok = 0usize;
        let mut denom = 0usize;
        let mut candidate_denom = 0usize;
        for u in &report.units {
            let top_excluded = !excluded_r8o.is_empty()
                && program
                    .get_class_by_id(u.top)
                    .is_some_and(|d| excluded_r8o.contains(&common::binary(&program, d.ty)));
            if top_excluded {
                continue;
            }
            let is_kt = planned.is_some_and(|pk| pk.units.is_kotlin_unit(u.unit));
            let is_cand = planned.is_some_and(|pk| pk.units.is_candidate(u.unit));
            let compiled = final_clean && !removed.contains_key(&u.unit);
            for m in &u.methods {
                if !m.has_code || m.hidden.is_some() {
                    continue;
                }
                if !excluded_r8o.is_empty()
                    && program
                        .symbols()
                        .get_method(m.method)
                        .is_some_and(|s| excluded_r8o.contains(&common::binary(&program, s.class)))
                {
                    continue;
                }
                let synthetic_or_bridge = program
                    .method_decl(m.method)
                    .is_some_and(|d| d.access.is_synthetic() || d.access.is_bridge());
                if synthetic_or_bridge {
                    continue;
                }
                if is_cand {
                    candidate_denom += 1;
                }
                if is_kt {
                    denom += 1;
                    if m.tier <= Tier::Statement && !forced_ever.contains(&m.method) && compiled {
                        ok += 1;
                    }
                }
            }
        }

        let fallbacks = report
            .kotlin
            .as_ref()
            .map(|k| k.fallbacks.clone())
            .unwrap_or_default();
        if verbose() {
            for (uid, why) in &removed {
                let name = plan
                    .unit(*uid)
                    .and_then(|u| program.get_class_by_id(u.top()))
                    .map_or_else(
                        || format!("unit#{}", uid.0),
                        |d| common::binary(&program, d.ty),
                    );
                println!(
                    "    [{set} {}] removed {name}: {}",
                    variant.name,
                    why.lines().next().unwrap_or_default()
                );
            }
            for m in &forced_ever {
                println!(
                    "    [{set} {}] forced {}",
                    variant.name,
                    program.symbols().method_descriptor(*m)
                );
            }
        }
        let removed_list: Vec<(String, String)> = removed
            .into_iter()
            .map(|(uid, why)| {
                let name = plan
                    .unit(uid)
                    .and_then(|u| program.get_class_by_id(u.top()))
                    .map_or_else(
                        || format!("unit#{}", uid.0),
                        |d| common::binary(&program, d.ty),
                    );
                (name, why)
            })
            .collect();

        SetResult {
            set: if compose_plain {
                format!("{set} (plain)")
            } else {
                set.to_owned()
            },
            ok,
            denom,
            candidate_denom,
            tiers: report.tiers,
            fallbacks,
            removed: removed_list,
            factories,
            forced: forced_ever.len(),
            rounds,
            export_time,
            compile_time,
        }
    }

    #[test]
    #[ignore = "measurement: prints the oracle's numbers and asserts them only with \
                DEXRS_ORACLE_ASSERT; run with --run-ignored (docs/TESTING.md)"]
    fn kotlin_recompilation() {
        let Some(kt) = dexrs_testkit::ktcheck_or_skip("kotlin_recompilation") else {
            return;
        };
        let Some(jc) = dexrs_testkit::javacheck_or_skip("kotlin_recompilation") else {
            return;
        };
        let framework = common::class_set().unwrap_or_else(|| common::embedded());
        let scratch = dexrs_testkit::ScratchDir::new("dexrs-kt-recompile");
        let sets = selected_sets();
        let variants = selected_variants();
        let mut failures = Vec::new();

        for variant in variants {
            println!("== kotlin variant {} ==", variant.name);
            let (mut total_ok, mut total_den, mut total_cand) = (0usize, 0usize, 0usize);
            let mut all_factories: BTreeMap<String, usize> = BTreeMap::new();
            let mut all_fallbacks: BTreeMap<String, u64> = BTreeMap::new();

            for set in &sets {
                let dex = dexrs_testkit::fixtures_dir()
                    .join(format!("kotlin-{set}{}.dex", variant.suffix));
                if !dex.is_file() {
                    continue;
                }
                let r = run_set(kt, jc, framework, set, variant, false, scratch.path());
                total_ok += r.ok;
                total_den += r.denom;
                total_cand += r.candidate_denom;
                for (f, n) in &r.factories {
                    *all_factories.entry(f.clone()).or_default() += n;
                }
                for (why, n) in &r.fallbacks {
                    *all_fallbacks.entry(why.clone()).or_default() += n;
                }
                println!(
                    "{:18} recompile {:4}/{:4} ({:5.1}%)  kt-cov {:4}/{:4} ({:5.1}%)  \
                     tiers {}/{}/{}/{}  forced {:3}  removed {:2}  rounds {}  \
                     export {:.1}s kt+javac {:.1}s",
                    r.set,
                    r.ok,
                    r.denom,
                    oracle::pct(r.ok, r.denom),
                    r.denom,
                    r.candidate_denom,
                    oracle::pct(r.denom, r.candidate_denom),
                    r.tiers.expression,
                    r.tiers.statement,
                    r.tiers.listing,
                    r.tiers.bytecode,
                    r.forced,
                    r.removed.len(),
                    r.rounds,
                    r.export_time.as_secs_f64(),
                    r.compile_time.as_secs_f64(),
                );
                if variant.use_libs && r.denom > 0 && oracle::pct(r.ok, r.denom) < 40.0 {
                    failures.push(format!(
                        "{} {}: {:.1}% < 40%",
                        variant.name,
                        r.set,
                        oracle::pct(r.ok, r.denom)
                    ));
                }

                // Also run `compose` with `--compose-plain` (§10.2).
                if set == "compose" && variant.use_libs {
                    let rp = run_set(kt, jc, framework, set, variant, true, scratch.path());
                    println!(
                        "{:18} recompile {:4}/{:4} ({:5.1}%)  kt-cov {:4}/{:4} ({:5.1}%)  \
                         removed {:2}  export {:.1}s kt+javac {:.1}s",
                        rp.set,
                        rp.ok,
                        rp.denom,
                        oracle::pct(rp.ok, rp.denom),
                        rp.denom,
                        rp.candidate_denom,
                        oracle::pct(rp.denom, rp.candidate_denom),
                        rp.removed.len(),
                        rp.export_time.as_secs_f64(),
                        rp.compile_time.as_secs_f64(),
                    );
                }
            }
            println!(
                "variant {}: {total_ok}/{total_den} methods recompile ({:.1}%), \
                 kotlin coverage {total_den}/{total_cand} ({:.1}%)",
                variant.name,
                oracle::pct(total_ok, total_den),
                oracle::pct(total_den, total_cand),
            );
            if !all_fallbacks.is_empty() {
                println!("  fallbacks:");
                for (why, n) in &all_fallbacks {
                    println!("    {n:5} {why}");
                }
            }
            if !all_factories.is_empty() {
                println!("  diagnostics:");
                for (f, n) in &all_factories {
                    println!("    {n:5} {f}");
                }
            }
            if variant.use_libs && total_den > 0 && oracle::pct(total_ok, total_den) < 70.0 {
                failures.push(format!(
                    "{}: {:.1}% < 70%",
                    variant.name,
                    oracle::pct(total_ok, total_den)
                ));
            }
        }
        if !failures.is_empty() {
            println!(
                "phase-4 thresholds not met (baseline):\n  {}",
                failures.join("\n  ")
            );
            assert!(
                !common::assert_thresholds(),
                "acceptance not met: {failures:?}"
            );
        }
    }

    #[test]
    fn collect_kt_errors_catches_exceptions_and_unattributed_failures() {
        let exc_resp = JsonValue::object([
            ("success", JsonValue::Bool(false)),
            (
                "diagnostics",
                JsonValue::Array(vec![JsonValue::object([
                    ("severity", JsonValue::str("EXCEPTION")),
                    ("kind", JsonValue::str("ERROR")),
                    ("message", JsonValue::str("internal compiler error")),
                ])]),
            ),
        ]);
        let mut errs = Vec::new();
        collect_kt_errors(&exc_resp, &mut errs);
        assert_eq!(errs.len(), 1);

        // Failure with no diagnostics must still produce a synthetic error.
        let crash_resp = JsonValue::object([
            ("success", JsonValue::Bool(false)),
            ("exit_code", JsonValue::int(2)),
            ("diagnostics", JsonValue::Array(vec![])),
        ]);
        let mut errs2 = Vec::new();
        collect_kt_errors(&crash_resp, &mut errs2);
        assert_eq!(errs2.len(), 1);

        // Clean success with only a warning produces zero errors.
        let ok_resp = JsonValue::object([
            ("success", JsonValue::Bool(true)),
            (
                "diagnostics",
                JsonValue::Array(vec![JsonValue::object([
                    ("severity", JsonValue::str("WARNING")),
                    ("kind", JsonValue::str("WARNING")),
                    ("message", JsonValue::str("unused")),
                ])]),
            ),
        ]);
        let mut errs3 = Vec::new();
        collect_kt_errors(&ok_resp, &mut errs3);
        assert!(errs3.is_empty());
    }

    #[test]
    fn r8o_mapping_parser_excludes_bundled_libraries_only() {
        let sample = "\
# header
fx.kotlin.classes.User -> a.b.c:
    1:1:void f() -> a
kotlin.Pair -> b5:
kotlinx.coroutines.Job -> c6:
androidx.compose.runtime.Composer -> d7:
_COROUTINE._BOUNDARY -> m7:
";
        let excluded = parse_r8o_excluded_classes(sample);
        assert!(!excluded.contains("a/b/c"));
        assert!(excluded.contains("b5"));
        assert!(excluded.contains("c6"));
        assert!(excluded.contains("d7"));
        assert!(excluded.contains("m7"));
    }
}
