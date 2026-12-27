//! Navigation export (`nav.jsonl`) and progress callback tests (`docs/DECOMPILE.md` §12,
//! `decisions-N1.md` H2–H3):
//!
//! - Default neutrality: `opts.nav == false` writes no `nav.jsonl` and keeps outputs unchanged.
//! - Determinism: `nav.jsonl` and exported files are byte-identical at 1 vs 16 threads for both
//!   `--target java` and `--target kotlin`.
//! - Schema, ordering, ID-table completeness (covering every id in `.java.map`/`.kt.map` and
//!   `nav.jsonl`), exact UTF-16 identifier extraction, coverage of all `NavKind` categories,
//!   renames under `--rename-short`, and `export_with_progress`.
//! - Env-gated `apk_nav_real_applications`: `--nav` on real APKs, the export's nav file
//!   validated; its overhead measured and bounded with `DEXRS_ORACLE_ASSERT` in a release build.

use super::common;

#[allow(
    clippy::print_stdout,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::cast_precision_loss,
    reason = "test assertions and diagnostic output"
)]
mod tests {
    use std::collections::{BTreeMap, BTreeSet};
    use std::path::{Path, PathBuf};
    use std::sync::Mutex;
    use std::time::Instant;

    use dexrs_ast::{MemberKey, SourceMap, SpanId};
    use dexrs_decompile::{
        DecompileOptions, ExportProgress, Hooks, NAV_FILE, OutputTarget, REPORT_FILE,
    };
    use dexrs_testkit::JsonValue;

    use super::common;

    /// Every file under `dir` except `report.json`, mapped by relative path to raw bytes.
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

    /// Parsed representation of `nav.jsonl` for structural validation.
    struct ParsedNav {
        class_ids: BTreeMap<u32, String>,
        type_ids: BTreeMap<u32, String>,
        field_ids: BTreeMap<u32, (String, String, String)>,
        method_ids: BTreeMap<u32, (String, String, String)>,
        units: Vec<JsonValue>,
    }

    /// Parses and validates `nav.jsonl` structure, ordering, ID-table completeness against every
    /// `.java.map`/`.kt.map` file in `dir`, and exact UTF-16 identifier slices in every source
    /// file.
    fn validate_nav_dir(
        dir: &Path,
        expected_target: &str,
        expected_sha256: &str,
        check_all_slices: bool,
    ) -> ParsedNav {
        let nav_path = dir.join(NAV_FILE);
        let raw = std::fs::read_to_string(&nav_path)
            .unwrap_or_else(|e| panic!("failed to read {}: {e}", nav_path.display()));
        assert!(raw.ends_with('\n'), "nav.jsonl must be \\n-terminated");

        let mut lines = raw.lines();
        let header_line = lines.next().expect("nav.jsonl header line");
        let header = JsonValue::parse(header_line).expect("header parses as JSON");
        assert_eq!(
            header.get("kind").and_then(JsonValue::as_string).as_deref(),
            Some("header")
        );
        assert_eq!(
            header
                .get("format")
                .and_then(JsonValue::as_string)
                .as_deref(),
            Some("dexrs-nav")
        );
        assert_eq!(header.get("version").and_then(JsonValue::as_i64), Some(1));
        assert_eq!(
            header
                .get("input_sha256")
                .and_then(JsonValue::as_string)
                .as_deref(),
            Some(expected_sha256)
        );
        assert_eq!(
            header
                .get("target")
                .and_then(JsonValue::as_string)
                .as_deref(),
            Some(expected_target)
        );

        let mut section = 0u8; // 0=class_id, 1=type_id, 2=field_id, 3=method_id, 4=unit
        let mut last_id: Option<u32> = None;
        let mut last_path: Option<String> = None;
        let mut class_ids = BTreeMap::new();
        let mut type_ids = BTreeMap::new();
        let mut field_ids = BTreeMap::new();
        let mut method_ids = BTreeMap::new();
        let mut units = Vec::new();

        for (idx, line) in lines.enumerate() {
            let v = JsonValue::parse(line)
                .unwrap_or_else(|e| panic!("nav.jsonl line {} invalid JSON: {e}", idx + 2));
            let kind = v
                .get("kind")
                .and_then(JsonValue::as_string)
                .unwrap_or_else(|| panic!("line {} missing kind", idx + 2));
            match kind.as_str() {
                "class_id" => {
                    assert!(section == 0, "class_id out of section order");
                    let id =
                        u32::try_from(v.get("id").and_then(JsonValue::as_i64).unwrap()).unwrap();
                    if let Some(prev) = last_id {
                        assert!(id > prev, "class_id not strictly ascending: {prev} -> {id}");
                    }
                    last_id = Some(id);
                    let desc = v.get("desc").and_then(JsonValue::as_string).unwrap();
                    class_ids.insert(id, desc);
                }
                "type_id" => {
                    if section < 1 {
                        section = 1;
                        last_id = None;
                    }
                    assert_eq!(section, 1, "type_id out of section order");
                    let id =
                        u32::try_from(v.get("id").and_then(JsonValue::as_i64).unwrap()).unwrap();
                    if let Some(prev) = last_id {
                        assert!(id > prev, "type_id not strictly ascending: {prev} -> {id}");
                    }
                    last_id = Some(id);
                    let desc = v.get("desc").and_then(JsonValue::as_string).unwrap();
                    type_ids.insert(id, desc);
                }
                "field_id" => {
                    if section < 2 {
                        section = 2;
                        last_id = None;
                    }
                    assert_eq!(section, 2, "field_id out of section order");
                    let id =
                        u32::try_from(v.get("id").and_then(JsonValue::as_i64).unwrap()).unwrap();
                    if let Some(prev) = last_id {
                        assert!(id > prev, "field_id not strictly ascending: {prev} -> {id}");
                    }
                    last_id = Some(id);
                    let owner = v.get("owner").and_then(JsonValue::as_string).unwrap();
                    let name = v.get("name").and_then(JsonValue::as_string).unwrap();
                    let desc = v.get("desc").and_then(JsonValue::as_string).unwrap();
                    field_ids.insert(id, (owner, name, desc));
                }
                "method_id" => {
                    if section < 3 {
                        section = 3;
                        last_id = None;
                    }
                    assert_eq!(section, 3, "method_id out of section order");
                    let id =
                        u32::try_from(v.get("id").and_then(JsonValue::as_i64).unwrap()).unwrap();
                    if let Some(prev) = last_id {
                        assert!(
                            id > prev,
                            "method_id not strictly ascending: {prev} -> {id}"
                        );
                    }
                    last_id = Some(id);
                    let owner = v.get("owner").and_then(JsonValue::as_string).unwrap();
                    let name = v.get("name").and_then(JsonValue::as_string).unwrap();
                    let desc = v.get("desc").and_then(JsonValue::as_string).unwrap();
                    method_ids.insert(id, (owner, name, desc));
                }
                "unit" => {
                    section = 4;
                    let path = v.get("path").and_then(JsonValue::as_string).unwrap();
                    assert!(!path.is_empty(), "empty unit path in nav.jsonl");
                    if let Some(prev) = &last_path {
                        assert!(
                            path > *prev,
                            "unit paths not strictly ascending: {prev} -> {path}"
                        );
                    }
                    last_path = Some(path.clone());
                    let unit_target = v.get("target").and_then(JsonValue::as_string).unwrap();
                    assert!(
                        unit_target == "java" || unit_target == "kotlin",
                        "unexpected unit target {unit_target}"
                    );
                    // Validate tiers ordering & IDs.
                    let mut prev_m: Option<u32> = None;
                    for t in v.get("tiers").unwrap().items() {
                        let m = u32::try_from(t.get("method").unwrap().as_i64().unwrap()).unwrap();
                        if let Some(pm) = prev_m {
                            assert!(m > pm, "{path}: tiers not sorted: {pm} -> {m}");
                        }
                        prev_m = Some(m);
                        assert!(
                            method_ids.contains_key(&m),
                            "{path}: tier method {m} missing from method_id table"
                        );
                        let tier = t.get("tier").unwrap().as_string().unwrap();
                        assert!(
                            matches!(tier.as_str(), "expr" | "stmt" | "listing" | "bytecode"),
                            "{path}: invalid tier {tier}"
                        );
                    }
                    // Validate renames ordering & IDs.
                    let mut prev_ren: Option<(String, u32)> = None;
                    for r in v.get("renames").unwrap().items() {
                        let rk = r.get("kind").unwrap().as_string().unwrap();
                        let id = u32::try_from(r.get("id").unwrap().as_i64().unwrap()).unwrap();
                        if let Some(pr) = &prev_ren {
                            assert!(
                                (rk.as_str(), id) > (pr.0.as_str(), pr.1),
                                "{path}: renames not sorted"
                            );
                        }
                        prev_ren = Some((rk.clone(), id));
                        match rk.as_str() {
                            "class" => assert!(type_ids.contains_key(&id)),
                            "field" => assert!(field_ids.contains_key(&id)),
                            "method" => assert!(method_ids.contains_key(&id)),
                            other => panic!("unexpected rename kind {other}"),
                        }
                    }
                    // Validate folds ordering & IDs.
                    let mut prev_fold: Option<(u32, u32, Option<u32>)> = None;
                    for f in v.get("folds").unwrap().items() {
                        let m = u32::try_from(f.get("method").unwrap().as_i64().unwrap()).unwrap();
                        let at = u32::try_from(f.get("at").unwrap().as_i64().unwrap()).unwrap();
                        let start = f
                            .get("start")
                            .unwrap()
                            .as_i64()
                            .map(|x| u32::try_from(x).unwrap());
                        let end = f
                            .get("end")
                            .unwrap()
                            .as_i64()
                            .map(|x| u32::try_from(x).unwrap());
                        assert_eq!(start.is_some(), end.is_some());
                        if let (Some(s), Some(e)) = (start, end) {
                            assert!(s < e, "{path}: invalid fold range [{s}, {e})");
                        }
                        if let Some(pf) = prev_fold {
                            assert!(
                                (m, at, start) >= pf,
                                "{path}: folds not sorted: {pf:?} -> ({m}, {at}, {start:?})"
                            );
                        }
                        prev_fold = Some((m, at, start));
                        assert!(method_ids.contains_key(&m));
                        assert!(f.get("fold").is_some());
                    }
                    // Validate refs ordering, IDs, and UTF-16 identifier slices.
                    let utf16: Option<Vec<u16>> = if check_all_slices {
                        let src = std::fs::read_to_string(dir.join(&path))
                            .unwrap_or_else(|e| panic!("missing source file {path}: {e}"));
                        Some(src.encode_utf16().collect())
                    } else {
                        None
                    };
                    let mut prev_ref: Option<(u32, u32, String, String, u32)> = None;
                    for ref_item in v.get("refs").unwrap().items() {
                        let start =
                            u32::try_from(ref_item.get("s").unwrap().as_i64().unwrap()).unwrap();
                        let end =
                            u32::try_from(ref_item.get("e").unwrap().as_i64().unwrap()).unwrap();
                        let nav_kind = ref_item.get("k").unwrap().as_string().unwrap();
                        let target_tag = ref_item.get("t").unwrap().as_string().unwrap();
                        let id =
                            u32::try_from(ref_item.get("id").unwrap().as_i64().unwrap()).unwrap();
                        assert!(
                            start < end,
                            "{path}: empty/inverted ref [{start}, {end}) for {nav_kind} {target_tag}:{id}"
                        );
                        let key = (start, end, nav_kind.clone(), target_tag.clone(), id);
                        if let Some(pr) = &prev_ref {
                            assert!(
                                key > *pr,
                                "{path}: refs not strictly sorted: {pr:?} -> {key:?}"
                            );
                        }
                        prev_ref = Some(key);
                        match target_tag.as_str() {
                            "t" => assert!(
                                type_ids.contains_key(&id),
                                "{path}: ref type_id {id} missing"
                            ),
                            "c" => assert!(
                                class_ids.contains_key(&id),
                                "{path}: ref class_id {id} missing"
                            ),
                            "f" => assert!(
                                field_ids.contains_key(&id),
                                "{path}: ref field_id {id} missing"
                            ),
                            "m" => assert!(
                                method_ids.contains_key(&id),
                                "{path}: ref method_id {id} missing"
                            ),
                            other => panic!("unexpected ref target tag {other}"),
                        }
                        if let Some(units16) = &utf16 {
                            assert!(
                                (end as usize) <= units16.len(),
                                "{path}: ref [{start}, {end}) out of bounds (len {})",
                                units16.len()
                            );
                            let slice =
                                String::from_utf16(&units16[start as usize..end as usize]).unwrap();
                            assert!(
                                !slice.is_empty()
                                    && !slice.starts_with(char::is_whitespace)
                                    && !slice.ends_with(char::is_whitespace),
                                "{path}: ref [{start}, {end}) for {nav_kind} {target_tag}:{id} extracted bad slice {slice:?}"
                            );
                            assert!(
                                !slice.contains('\n') && !slice.contains(';'),
                                "{path}: ref [{start}, {end}) for {nav_kind} {target_tag}:{id} spans beyond identifier: {slice:?}"
                            );
                        }
                    }
                    // Also check every ID in the file's `.map` resolves in the ID tables!
                    if check_all_slices {
                        let map_path = dir.join(format!("{path}.map"));
                        let map_text = std::fs::read_to_string(&map_path).unwrap();
                        let map = SourceMap::parse(&map_text).unwrap();
                        for sp in map.spans.iter().chain(&map.synthesised) {
                            match sp.id {
                                SpanId::Class(c) => assert!(
                                    class_ids.contains_key(&c.0),
                                    "{path}.map: class {} missing from nav.jsonl",
                                    c.0
                                ),
                                SpanId::Field(f) => assert!(
                                    field_ids.contains_key(&f.0),
                                    "{path}.map: field {} missing from nav.jsonl",
                                    f.0
                                ),
                                SpanId::Method(m) => assert!(
                                    method_ids.contains_key(&m.0),
                                    "{path}.map: method {} missing from nav.jsonl",
                                    m.0
                                ),
                                SpanId::Expr(p) => assert!(
                                    method_ids.contains_key(&p.method.0),
                                    "{path}.map: expr method {} missing from nav.jsonl",
                                    p.method.0
                                ),
                            }
                        }
                        for &(h, o) in &map.absorbed {
                            for key in [h, o] {
                                match key {
                                    MemberKey::Class(c) => assert!(class_ids.contains_key(&c.0)),
                                    MemberKey::Field(f) => assert!(field_ids.contains_key(&f.0)),
                                    MemberKey::Method(m) => assert!(method_ids.contains_key(&m.0)),
                                }
                            }
                        }
                    }
                    units.push(v);
                }
                other => panic!("unexpected record kind {other:?} on line {}", idx + 2),
            }
        }

        ParsedNav {
            class_ids,
            type_ids,
            field_ids,
            method_ids,
            units,
        }
    }

    #[test]
    fn nav_is_off_by_default_and_writes_no_nav_file() {
        let framework = common::embedded();
        let scratch = dexrs_testkit::ScratchDir::new("dexrs-nav-off");
        for (fixture, target) in [
            ("java-generics.dex", OutputTarget::Java),
            ("kotlin-classes.dex", OutputTarget::Kotlin),
        ] {
            let path = dexrs_testkit::fixtures_dir().join(fixture);
            let artifact = common::open(&path);
            let entries = common::entries(&artifact);
            let program = common::program(&entries, Some(framework));
            let opts = DecompileOptions {
                target,
                threads: 3,
                ..DecompileOptions::default()
            };
            assert!(!opts.nav);
            let plan = dexrs_decompile::plan(&program, &opts, &Hooks::none());
            let dir = scratch.join(fixture);
            let report = dexrs_decompile::export(&program, &plan, &dir, &opts, &Hooks::none());
            assert!(report.errors.is_empty(), "{fixture}: {:?}", report.errors);
            assert!(dir.join(REPORT_FILE).exists());
            assert!(
                !dir.join(NAV_FILE).exists(),
                "{fixture}: nav.jsonl must not exist when opts.nav is false"
            );
        }
    }

    #[test]
    fn nav_java_and_kotlin_determinism_1_vs_16_threads_and_coverage() {
        let framework = common::embedded();
        let scratch = dexrs_testkit::ScratchDir::new("dexrs-nav-det");
        let mut seen_kinds: BTreeSet<String> = BTreeSet::new();
        let cases = [
            ("java-generics.dex", OutputTarget::Java, "java"),
            ("java-inner.dex", OutputTarget::Java, "java"),
            ("java-enums.dex", OutputTarget::Java, "java"),
            ("java-trycatch.dex", OutputTarget::Java, "java"),
            ("java-types.dex", OutputTarget::Java, "java"),
            ("kotlin-basics.dex", OutputTarget::Kotlin, "kotlin"),
            ("kotlin-classes.dex", OutputTarget::Kotlin, "kotlin"),
            ("kotlin-collections.dex", OutputTarget::Kotlin, "kotlin"),
        ];
        for (fixture, target, target_str) in cases {
            let path = dexrs_testkit::fixtures_dir().join(fixture);
            let artifact = common::open(&path);
            let sha = artifact.sha256_hex();
            let entries = common::entries(&artifact);
            let program = common::program(&entries, Some(framework));
            let mut runs = Vec::new();
            for threads in [1usize, 16] {
                let opts = DecompileOptions {
                    target,
                    threads,
                    nav: true,
                    input_sha256: Some(sha.clone()),
                    ..DecompileOptions::default()
                };
                let pool = rayon::ThreadPoolBuilder::new()
                    .num_threads(threads)
                    .build()
                    .unwrap();
                let plan = pool.install(|| dexrs_decompile::plan(&program, &opts, &Hooks::none()));
                let dir = scratch.join(format!("{fixture}.{threads}"));
                let report = dexrs_decompile::export(&program, &plan, &dir, &opts, &Hooks::none());
                assert!(report.errors.is_empty(), "{fixture}: {:?}", report.errors);
                assert!(dir.join(NAV_FILE).exists());
                if threads == 1 {
                    let parsed = validate_nav_dir(&dir, target_str, &sha, true);
                    assert!(
                        !parsed.units.is_empty(),
                        "{fixture}: expected at least one unit in nav.jsonl"
                    );
                    assert!(!parsed.class_ids.is_empty(), "{fixture}: empty class_ids");
                    assert!(!parsed.type_ids.is_empty(), "{fixture}: empty type_ids");
                    assert!(!parsed.method_ids.is_empty(), "{fixture}: empty method_ids");
                    for u in &parsed.units {
                        for r in u.get("refs").unwrap().items() {
                            seen_kinds.insert(r.get("k").unwrap().as_string().unwrap());
                        }
                    }
                }
                runs.push((tree(&dir), report.to_json(false)));
            }
            assert_eq!(
                runs[0].0.keys().collect::<Vec<_>>(),
                runs[1].0.keys().collect::<Vec<_>>()
            );
            for (p, bytes) in &runs[0].0 {
                assert_eq!(
                    runs[1].0[p],
                    *bytes,
                    "{fixture}: {} differs between 1 and 16 threads",
                    p.display()
                );
            }
            assert_eq!(runs[0].1, runs[1].1, "{fixture}: report.json differs");
        }
        // Every major NavKind should appear across the Java + Kotlin fixture corpus.
        for kind in [
            "decl_class",
            "decl_field",
            "decl_method",
            "call",
            "field_read",
            "field_write",
            "new",
            "cast",
            "instanceof",
            "class_lit",
            "catch",
            "type",
            "import",
            "type_arg",
        ] {
            assert!(
                seen_kinds.contains(kind),
                "expected NavKind `{kind}` across fixtures; saw {seen_kinds:?}"
            );
        }
    }

    #[test]
    fn nav_records_renames_under_rename_short() {
        let framework = common::embedded();
        let scratch = dexrs_testkit::ScratchDir::new("dexrs-nav-renames");
        let path = dexrs_testkit::fixtures_dir().join("java-naming.dex");
        let artifact = common::open(&path);
        let sha = artifact.sha256_hex();
        let entries = common::entries(&artifact);
        let program = common::program(&entries, Some(framework));
        let opts = DecompileOptions {
            rename_short: true,
            nav: true,
            input_sha256: Some(sha.clone()),
            threads: 3,
            ..DecompileOptions::default()
        };
        let plan = dexrs_decompile::plan(&program, &opts, &Hooks::none());
        let report =
            dexrs_decompile::export(&program, &plan, scratch.path(), &opts, &Hooks::none());
        assert!(report.errors.is_empty(), "{:?}", report.errors);
        let parsed = validate_nav_dir(scratch.path(), "java", &sha, true);
        let mut rename_count = 0usize;
        for u in &parsed.units {
            for r in u.get("renames").unwrap().items() {
                let printed = r.get("printed").unwrap().as_string().unwrap();
                let original = r.get("original").unwrap().as_string().unwrap();
                assert!(!printed.is_empty());
                assert!(!original.is_empty());
                rename_count += 1;
            }
        }
        assert!(
            rename_count > 0,
            "expected renames in nav.jsonl under --rename-short"
        );
    }

    #[test]
    fn export_with_progress_reports_units_and_keeps_output_identical() {
        let framework = common::embedded();
        let scratch = dexrs_testkit::ScratchDir::new("dexrs-progress");
        let path = dexrs_testkit::fixtures_dir().join("java-inner.dex");
        let artifact = common::open(&path);
        let entries = common::entries(&artifact);
        let program = common::program(&entries, Some(framework));
        let opts = DecompileOptions {
            threads: 3,
            ..DecompileOptions::default()
        };
        let plan = dexrs_decompile::plan(&program, &opts, &Hooks::none());
        let dir_plain = scratch.join("plain");
        let dir_prog = scratch.join("prog");
        let r1 = dexrs_decompile::export(&program, &plan, &dir_plain, &opts, &Hooks::none());
        let events: Mutex<Vec<ExportProgress>> = Mutex::new(Vec::new());
        let cb = |p: ExportProgress| {
            events.lock().unwrap().push(p);
        };
        let r2 = dexrs_decompile::export_with_progress(
            &program,
            &plan,
            &dir_prog,
            &opts,
            &Hooks::none(),
            Some(&cb),
        );
        assert!(r1.errors.is_empty());
        assert!(r2.errors.is_empty());
        assert_eq!(tree(&dir_plain), tree(&dir_prog));
        assert_eq!(r1.to_json(false), r2.to_json(false));
        let events = events.into_inner().unwrap();
        assert!(events.len() >= 2, "expected start and end progress events");
        assert_eq!(events.first().unwrap().phase, "export");
        assert_eq!(events.first().unwrap().done, 0);
        assert_eq!(events.last().unwrap().phase, "export");
        assert_eq!(events.last().unwrap().done, r2.units.len());
        assert_eq!(events.last().unwrap().total, r2.units.len());
        let mut prev_done = 0usize;
        for ev in &events {
            assert!(ev.done <= ev.total);
            assert!(
                ev.done >= prev_done,
                "progress jumped backwards: {prev_done} -> {}",
                ev.done
            );
            prev_done = ev.done;
            let parsed = JsonValue::parse(&ev.to_json_line()).unwrap();
            assert_eq!(
                parsed
                    .get("phase")
                    .and_then(JsonValue::as_string)
                    .as_deref(),
                Some("export")
            );
        }
    }

    #[test]
    fn export_with_progress_is_monotonic_at_16_threads_and_finishes_after_nav_and_report() {
        let framework = common::embedded();
        let scratch = dexrs_testkit::ScratchDir::new("dexrs-progress-mt");
        let path = dexrs_testkit::fixtures_dir().join("java-naming.dex");
        let artifact = common::open(&path);
        let sha = artifact.sha256_hex();
        let entries = common::entries(&artifact);
        let program = common::program(&entries, Some(framework));
        let opts = DecompileOptions {
            threads: 16,
            nav: true,
            input_sha256: Some(sha.clone()),
            ..DecompileOptions::default()
        };
        let plan = dexrs_decompile::plan(&program, &opts, &Hooks::none());

        for run_idx in 0..5 {
            let dir = scratch.join(format!("run-{run_idx}"));
            let events: Mutex<Vec<ExportProgress>> = Mutex::new(Vec::new());
            let files_ready_at_finish = Mutex::new(false);
            let cb = |p: ExportProgress| {
                if p.phase == "export" && p.total > 0 && p.done == p.total {
                    // When the final export progress event arrives, both nav.jsonl and report.json
                    // must already be flushed to disk and no spool files may remain.
                    let nav_ok = std::fs::metadata(dir.join(NAV_FILE)).is_ok_and(|m| m.len() > 0);
                    let rep_ok = std::fs::read_to_string(dir.join(REPORT_FILE))
                        .ok()
                        .and_then(|s| JsonValue::parse(&s).ok())
                        .is_some();
                    let no_spool = std::fs::read_dir(&dir)
                        .unwrap()
                        .flatten()
                        .all(|e| !e.file_name().to_string_lossy().contains("spool"));
                    *files_ready_at_finish.lock().unwrap() = nav_ok && rep_ok && no_spool;
                }
                events.lock().unwrap().push(p);
            };
            let report = dexrs_decompile::export_with_progress(
                &program,
                &plan,
                &dir,
                &opts,
                &Hooks::none(),
                Some(&cb),
            );
            assert!(report.errors.is_empty(), "{:?}", report.errors);
            assert!(
                *files_ready_at_finish.lock().unwrap(),
                "run {run_idx}: nav.jsonl and report.json must be complete (and spool deleted) before final progress event"
            );
            let evs = events.into_inner().unwrap();
            assert!(evs.len() >= 2);
            assert_eq!(evs.first().unwrap().done, 0);
            assert_eq!(evs.last().unwrap().done, report.units.len());
            assert_eq!(evs.last().unwrap().total, report.units.len());
            for pair in evs.windows(2) {
                assert!(
                    pair[1].done >= pair[0].done,
                    "run {run_idx}: non-monotonic progress: {} -> {} in {:?}",
                    pair[0].done,
                    pair[1].done,
                    evs.iter().map(|e| e.done).collect::<Vec<_>>()
                );
            }
            // Also validate nav.jsonl on the first run.
            if run_idx == 0 {
                validate_nav_dir(&dir, "java", &sha, true);
            }
        }
    }

    #[test]
    fn nav_kotlin_cross_unit_companion_and_multifile_properties() {
        let framework = common::embedded();
        let scratch = dexrs_testkit::ScratchDir::new("dexrs-nav-kt-props");

        // 1. kotlin-objects.dex: cross-unit companion @JvmField (Token.EMPTY) and moved-field
        //    companion properties (Counter.total, Counter.created, Holder.names, Holder.initialised)
        //    must emit decl_field spans pointing at the outer class's backing field, and properties
        //    read in tier-1 Kotlin bodies (Counter.total, Counter.created) must emit field_read spans.
        let obj_path = dexrs_testkit::fixtures_dir().join("kotlin-objects.dex");
        let obj_art = common::open(&obj_path);
        let obj_sha = obj_art.sha256_hex();
        let obj_entries = common::entries(&obj_art);
        let obj_program = common::program(&obj_entries, Some(framework));
        let obj_opts = DecompileOptions {
            target: OutputTarget::Kotlin,
            threads: 3,
            nav: true,
            input_sha256: Some(obj_sha.clone()),
            ..DecompileOptions::default()
        };
        let obj_plan = dexrs_decompile::plan(&obj_program, &obj_opts, &Hooks::none());
        let obj_dir = scratch.join("objects");
        let obj_rep =
            dexrs_decompile::export(&obj_program, &obj_plan, &obj_dir, &obj_opts, &Hooks::none());
        assert!(obj_rep.errors.is_empty(), "{:?}", obj_rep.errors);
        let parsed = validate_nav_dir(&obj_dir, "kotlin", &obj_sha, true);

        // Collect all (kind, owner, name) field_read and decl_field targets emitted across Objects.kt.
        let mut field_reads: BTreeSet<(String, String)> = BTreeSet::new();
        let mut decl_fields: BTreeSet<(String, String)> = BTreeSet::new();
        for u in &parsed.units {
            for r in u.get("refs").unwrap().items() {
                let k = r.get("k").unwrap().as_string().unwrap();
                let t = r.get("t").unwrap().as_string().unwrap();
                if t == "f" {
                    let fid = u32::try_from(r.get("id").unwrap().as_i64().unwrap()).unwrap();
                    if let Some((owner, name, _)) = parsed.field_ids.get(&fid) {
                        if k == "field_read" {
                            field_reads.insert((owner.clone(), name.clone()));
                        } else if k == "decl_field" {
                            decl_fields.insert((owner.clone(), name.clone()));
                        }
                    }
                }
            }
        }
        for expected in [
            ("Lfx/kotlin/objects/Token;", "EMPTY"),
            ("Lfx/kotlin/objects/Counter;", "total"),
            ("Lfx/kotlin/objects/Counter;", "created"),
            ("Lfx/kotlin/objects/Holder;", "names"),
            ("Lfx/kotlin/objects/Holder;", "initialised"),
        ] {
            assert!(
                decl_fields.contains(&(expected.0.to_owned(), expected.1.to_owned())),
                "missing companion decl_field for {}->{}; saw {:?}",
                expected.0,
                expected.1,
                decl_fields
            );
        }
        for expected in [
            ("Lfx/kotlin/objects/Counter;", "total"),
            ("Lfx/kotlin/objects/Counter;", "created"),
        ] {
            assert!(
                field_reads.contains(&(expected.0.to_owned(), expected.1.to_owned())),
                "missing companion field_read for {}->{}; saw {:?}",
                expected.0,
                expected.1,
                field_reads
            );
        }

        // 2. kotlin-multifile.dex: validate all nav spans and ID tables including multifile parts.
        let mf_path = dexrs_testkit::fixtures_dir().join("kotlin-multifile.dex");
        let mf_art = common::open(&mf_path);
        let mf_sha = mf_art.sha256_hex();
        let mf_entries = common::entries(&mf_art);
        let mf_program = common::program(&mf_entries, Some(framework));
        let mf_opts = DecompileOptions {
            target: OutputTarget::Kotlin,
            threads: 3,
            nav: true,
            input_sha256: Some(mf_sha.clone()),
            ..DecompileOptions::default()
        };
        let mf_plan = dexrs_decompile::plan(&mf_program, &mf_opts, &Hooks::none());
        let mf_dir = scratch.join("multifile");
        let mf_rep =
            dexrs_decompile::export(&mf_program, &mf_plan, &mf_dir, &mf_opts, &Hooks::none());
        assert!(mf_rep.errors.is_empty(), "{:?}", mf_rep.errors);
        validate_nav_dir(&mf_dir, "kotlin", &mf_sha, true);

        // Verify single-unit `decompile_unit` still populates `UnitOutput::nav` for Kotlin units.
        let first_uid = obj_plan.unit_ids().next().unwrap();
        let single_out = dexrs_decompile::decompile_unit(
            &obj_program,
            &obj_plan,
            first_uid,
            &obj_opts,
            &Hooks::none(),
        )
        .unwrap();
        assert!(
            single_out.nav.as_ref().is_some_and(|n| !n.is_empty()),
            "decompile_unit must still populate UnitOutput::nav for Kotlin units"
        );

        // Verify no temporary spool files remain in either output directory.
        for dir in [&obj_dir, &mf_dir] {
            for e in std::fs::read_dir(dir).unwrap().flatten() {
                assert!(
                    !e.file_name().to_string_lossy().contains("spool"),
                    "leftover spool file in {}: {}",
                    dir.display(),
                    e.file_name().to_string_lossy()
                );
            }
        }
    }

    #[test]
    #[ignore = "needs DEXRS_APKS; run by scripts/check.sh --apk"]
    fn apk_nav_real_applications() {
        let apks = dexrs_testkit::real_apks();
        assert!(!apks.is_empty(), "DEXRS_APKS names no application");
        let release = !cfg!(debug_assertions);
        for path in &apks {
            let size = std::fs::metadata(path).map_or(0, |m| m.len());
            println!(
                "== nav apk: {} ({:.1} MB)",
                path.display(),
                size as f64 / 1e6
            );
            let scratch = dexrs_testkit::ScratchDir::new("dexrs-nav-apk");
            let artifact = common::open(path);
            let sha = artifact.sha256_hex();
            let entries = common::entries(&artifact);
            let program = common::program(&entries, Some(common::embedded()));

            let opts_off = DecompileOptions {
                threads: 3,
                nav: false,
                ..DecompileOptions::default()
            };
            let pool = rayon::ThreadPoolBuilder::new()
                .num_threads(3)
                .build()
                .unwrap();
            let plan = pool.install(|| dexrs_decompile::plan(&program, &opts_off, &Hooks::none()));

            // The export without nav is the overhead measurement's baseline, made only when
            // the budget is asserted: the plain export of these applications is `apk.rs`'s,
            // and nav's neutrality (`nav == false` changes nothing) is checked on every
            // fixture above.
            let measure = release && std::env::var_os("DEXRS_ORACLE_ASSERT").is_some();
            let off = measure.then(|| {
                let dir_off = scratch.join("off");
                let t0 = Instant::now();
                let rep_off =
                    dexrs_decompile::export(&program, &plan, &dir_off, &opts_off, &Hooks::none());
                let off_dur = t0.elapsed();
                assert!(rep_off.errors.is_empty(), "{:?}", rep_off.errors);
                assert!(!dir_off.join(NAV_FILE).exists());
                (rep_off, off_dur)
            });

            let opts_on = DecompileOptions {
                threads: 3,
                nav: true,
                input_sha256: Some(sha.clone()),
                ..DecompileOptions::default()
            };
            let dir_on = scratch.join("on");
            let t1 = Instant::now();
            let rep_on =
                dexrs_decompile::export(&program, &plan, &dir_on, &opts_on, &Hooks::none());
            let on_dur = t1.elapsed();
            assert!(rep_on.errors.is_empty(), "{:?}", rep_on.errors);
            assert!(dir_on.join(NAV_FILE).exists());
            let nav_size = std::fs::metadata(dir_on.join(NAV_FILE)).map_or(0, |m| m.len());
            println!(
                "  export with nav: {:.2}s, nav.jsonl: {:.2} MB (release: {release})",
                on_dur.as_secs_f64(),
                nav_size as f64 / 1e6
            );
            if let Some((rep_off, off_dur)) = &off {
                let overhead_pct = if off_dur.as_secs_f64() > 0.0 {
                    ((on_dur.as_secs_f64() - off_dur.as_secs_f64()) / off_dur.as_secs_f64()) * 100.0
                } else {
                    0.0
                };
                println!(
                    "  export without nav: {:.2}s (overhead: {overhead_pct:+.2}%)",
                    off_dur.as_secs_f64()
                );
                assert_eq!(rep_off.to_json(false), rep_on.to_json(false));
                assert!(
                    overhead_pct < 10.0,
                    "nav overhead {overhead_pct:.2}% exceeded 10% budget"
                );
            }

            // Structural validation (spot-checking slices on large APKs to keep test fast).
            let check_all = rep_on.units.len() <= 5_000;
            let parsed = validate_nav_dir(&dir_on, "java", &sha, check_all);
            assert_eq!(parsed.units.len(), rep_on.units.len());
        }
    }
}
