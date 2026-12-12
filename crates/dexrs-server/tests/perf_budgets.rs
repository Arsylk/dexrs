//! Latency & performance budget verification for `dexrs-server` (`docs/DAEMON.md` §7):
//! - Non-ignored fixture latency test across real Java and Kotlin DEX fixtures.
//! - Ignored real-application APK benchmark (`DEXRS_APKS` / `DEXRS_MOBYWATEL_APK`) printing
//!   a structured timing table for `docs/ROADMAP.md` Stage D5.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    clippy::print_stdout,
    clippy::print_stderr
)]

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

use dexrs_ast::NavTarget;
use dexrs_decompile::{FileKey, OutputTarget};
use dexrs_server::{
    CallGraphDirection, ClassFilter, ProjectId, ProjectManager, ProjectSpec, Readiness, RenameKind,
    StringMatchMode, SymbolKindFilter, XrefDirection,
};

static TEST_SEQ: AtomicU64 = AtomicU64::new(0);

struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> Self {
        let seq = TEST_SEQ.fetch_add(1, Ordering::Relaxed);
        let dir =
            std::env::temp_dir().join(format!("dexrs-perf-it-{}-{tag}-{seq}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn fixture(name: &str) -> PathBuf {
    dexrs_testkit::fixtures_dir().join(name)
}

fn ms(d: Duration) -> f64 {
    d.as_secs_f64() * 1_000.0
}

fn percentile(sorted: &[Duration], pct_num: usize) -> Duration {
    if sorted.is_empty() {
        return Duration::ZERO;
    }
    let idx = ((sorted.len() - 1) * pct_num + 50) / 100;
    sorted[idx.min(sorted.len() - 1)]
}

struct FixtureTimings {
    name: &'static str,
    target: &'static str,
    classes: usize,
    methods: usize,
    sample_units: usize,
    open_l1: Duration,
    search_symbols: Duration,
    search_strings: Duration,
    get_xrefs: Duration,
    list_packages: Duration,
    get_call_graph: Duration,
    plan_l2: Duration,
    cold_unit: Duration,
    warm_ram: Duration,
    warm_disk_dxu: Duration,
    replan_rename: Duration,
}

fn pick_renamable_target(mgr: &ProjectManager, pid: &ProjectId) -> Option<(RenameKind, String)> {
    let classes = mgr
        .list_classes(pid, &ClassFilter::default(), 200, None)
        .ok()?;
    for cls in &classes.items {
        if let Ok(outline) = mgr.class_outline(pid, &cls.descriptor) {
            for m in &outline.outline.methods {
                if m.name.as_ref() == "<init>" || m.name.as_ref() == "<clinit>" {
                    continue;
                }
                if mgr
                    .describe_symbol(pid, NavTarget::Method(m.id))
                    .is_ok_and(|info| info.can_rename)
                {
                    return Some((RenameKind::Method, m.descriptor.to_string()));
                }
            }
        }
        if let Ok(cid) = mgr.resolve_class(pid, &cls.descriptor) {
            if mgr
                .describe_symbol(pid, NavTarget::Class(cid))
                .is_ok_and(|info| info.can_rename)
            {
                return Some((RenameKind::Class, cls.descriptor.to_string()));
            }
        }
    }
    None
}

fn pick_sample_class_and_method(mgr: &ProjectManager, pid: &ProjectId) -> (String, Option<String>) {
    let classes = mgr
        .list_classes(pid, &ClassFilter::default(), 200, None)
        .unwrap();
    assert!(!classes.items.is_empty(), "expected classes in project");
    for cls in &classes.items {
        if cls.descriptor.contains('$') {
            continue;
        }
        if let Ok(outline) = mgr.class_outline(pid, &cls.descriptor) {
            if let Some(m) = outline.outline.methods.iter().find(|m| {
                m.has_code && m.name.as_ref() != "<init>" && m.name.as_ref() != "<clinit>"
            }) {
                return (cls.descriptor.to_string(), Some(m.descriptor.to_string()));
            }
        }
    }
    let first = &classes.items[0].descriptor;
    let method = mgr
        .class_outline(pid, first)
        .ok()
        .and_then(|o| o.outline.methods.first().map(|m| m.descriptor.to_string()));
    (first.to_string(), method)
}

#[test]
fn fixture_interactive_latency_within_budgets() {
    let fixtures: [(&'static str, OutputTarget, &'static str); 4] = [
        ("java-interfaces.dex", OutputTarget::Java, "java"),
        ("java-trycatch.dex", OutputTarget::Java, "java"),
        ("kotlin-basics.dex", OutputTarget::Kotlin, "kotlin"),
        ("kotlin-coroutines.dex", OutputTarget::Kotlin, "kotlin"),
    ];

    let warm_ram_budget = if cfg!(debug_assertions) {
        Duration::from_millis(5)
    } else {
        Duration::from_millis(2)
    };
    let warm_disk_budget = if cfg!(debug_assertions) {
        Duration::from_millis(5)
    } else {
        Duration::from_millis(2)
    };
    let rename_budget = if cfg!(debug_assertions) {
        Duration::from_secs(1)
    } else {
        Duration::from_millis(50)
    };
    let l1_query_budget = if cfg!(debug_assertions) {
        Duration::from_millis(250)
    } else {
        Duration::from_millis(25)
    };

    let mut rows: Vec<FixtureTimings> = Vec::with_capacity(fixtures.len());

    for (name, target, target_label) in fixtures {
        let tmp = TempDir::new(name.trim_end_matches(".dex"));
        let cache_dir = tmp.0.join("cache");
        let dex_copy = tmp.0.join(name);
        fs::copy(fixture(name), &dex_copy).unwrap();
        let sidecar = tmp.0.join(format!("{name}.dexrs-project.json"));
        let cancel = AtomicBool::new(false);

        let mut spec = ProjectSpec::new(&dex_copy);
        spec.target = target;
        spec.project_file = Some(sidecar.clone());

        let (
            pid,
            class_count,
            method_count,
            sample_key,
            sample_units,
            open_l1,
            t_syms,
            t_strs,
            t_xrefs,
            t_pkgs,
            t_cg,
            t_plan,
            t_cold,
            t_warm_ram,
            t_rename,
        ) = {
            let mgr = ProjectManager::with_defaults(&cache_dir).unwrap();

            let t0 = Instant::now();
            let summary = mgr.open_project(spec.clone()).unwrap();
            let open_l1 = t0.elapsed();
            assert_eq!(summary.readiness, Readiness::Indexed);

            let (sample_cls, sample_method) = pick_sample_class_and_method(&mgr, &summary.id);

            // Level-1 fast-lane queries (must never force Level-2 planning).
            let t0 = Instant::now();
            let syms = mgr
                .search_symbols(&summary.id, "a", SymbolKindFilter::All, 50, None)
                .unwrap();
            let t_syms = t0.elapsed();
            assert!(!syms.items.is_empty());

            let t0 = Instant::now();
            let _strs = mgr
                .search_strings(
                    &summary.id,
                    "",
                    StringMatchMode::Contains,
                    false,
                    false,
                    50,
                    None,
                    &cancel,
                )
                .unwrap();
            let t_strs = t0.elapsed();

            let t0 = Instant::now();
            let _xrefs = mgr
                .get_xrefs(
                    &summary.id,
                    &sample_cls,
                    XrefDirection::Both,
                    true,
                    50,
                    None,
                )
                .unwrap();
            let t_xrefs = t0.elapsed();

            let t0 = Instant::now();
            let pkgs = mgr
                .list_packages(&summary.id, None, None, 50, None)
                .unwrap();
            let t_pkgs = t0.elapsed();
            assert!(!pkgs.items.is_empty());

            let cg_target = sample_method.as_deref().unwrap_or(&sample_cls);
            let t0 = Instant::now();
            if sample_method.is_some() {
                let cg = mgr
                    .get_call_graph(
                        &summary.id,
                        cg_target,
                        CallGraphDirection::Both,
                        2,
                        25,
                        &cancel,
                    )
                    .unwrap();
                assert!(!cg.nodes.is_empty());
            }
            let t_cg = t0.elapsed();

            assert_eq!(
                mgr.status(&summary.id).unwrap().summary.readiness,
                Readiness::Indexed,
                "Level-1 queries on {name} must not block on or force Level-2 planning"
            );

            // Level-2 plan.
            let t0 = Instant::now();
            mgr.ensure_planned(&summary.id, &cancel).unwrap();
            let t_plan = t0.elapsed();

            // Prefer a single-unit planned file (`FileKey::Unit(_)`) for exact single-unit `.dxu`
            // cold -> warm measurement; fall back to the smallest unit-count planned file.
            let planned = mgr.list_planned_files(&summary.id, &cancel).unwrap();
            let chosen_entry = planned
                .iter()
                .find(|e| matches!(e.key, FileKey::Unit(_)))
                .or_else(|| planned.iter().min_by_key(|e| e.units.len()))
                .expect("expected at least one planned file");
            let sample_key = chosen_entry.key;

            // Cold single-unit decompile (writes .dxu disk cache).
            let t0 = Instant::now();
            let cold = mgr
                .decompile_file(&summary.id, sample_key, true, &cancel)
                .unwrap();
            let t_cold = t0.elapsed();
            assert!(
                !cold.from_disk_cache,
                "{name}: first decompile must be cold"
            );
            assert!(!cold.text.is_empty());
            let sample_units = cold.units.len().max(1);

            // Warm RAM lookup.
            let t0 = Instant::now();
            let warm_ram = mgr
                .decompile_file(&summary.id, sample_key, false, &cancel)
                .unwrap();
            let t_warm_ram = t0.elapsed();
            assert_eq!(warm_ram.text, cold.text);

            // Measure replan_aliases (`apply_rename`) BEFORE reverting so disk cache still
            // matches the clean state for our fresh-manager `.dxu` warm test below.
            let (ren_kind, ren_target) = pick_renamable_target(&mgr, &summary.id)
                .expect("fixture should have at least one renamable symbol");
            let rev_before = mgr.status(&summary.id).unwrap().alias_plan_revision;
            let t0 = Instant::now();
            let ren_res = mgr
                .apply_rename(&summary.id, ren_kind, &ren_target, "perfBudgetRenamed")
                .unwrap();
            let t_rename = t0.elapsed();
            assert!(ren_res.changed);
            assert!(
                mgr.status(&summary.id).unwrap().alias_plan_revision > rev_before,
                "apply_rename should bump alias_plan_revision"
            );

            // Revert so `.dxu` cache hash matches clean edits when fresh ProjectManager opens.
            mgr.apply_rename(&summary.id, ren_kind, &ren_target, "")
                .unwrap();

            (
                summary.id,
                summary.class_count,
                summary.method_count,
                sample_key,
                sample_units,
                open_l1,
                t_syms,
                t_strs,
                t_xrefs,
                t_pkgs,
                t_cg,
                t_plan,
                t_cold,
                t_warm_ram,
                t_rename,
            )
        };

        // Fresh ProjectManager pointing at the SAME cache dir -> warm `.dxu` disk cache lookup!
        let mgr2 = ProjectManager::with_defaults(&cache_dir).unwrap();
        let sum2 = mgr2.open_project(spec).unwrap();
        assert_eq!(sum2.id, pid);
        mgr2.ensure_planned(&sum2.id, &cancel).unwrap();

        let t0 = Instant::now();
        let warm_disk = mgr2
            .decompile_file(&sum2.id, sample_key, false, &cancel)
            .unwrap();
        let t_warm_disk = t0.elapsed();
        assert!(
            warm_disk.from_disk_cache,
            "{name}: expected warm .dxu disk cache hit in fresh ProjectManager"
        );

        rows.push(FixtureTimings {
            name,
            target: target_label,
            classes: class_count,
            methods: method_count,
            sample_units,
            open_l1,
            search_symbols: t_syms,
            search_strings: t_strs,
            get_xrefs: t_xrefs,
            list_packages: t_pkgs,
            get_call_graph: t_cg,
            plan_l2: t_plan,
            cold_unit: t_cold,
            warm_ram: t_warm_ram,
            warm_disk_dxu: t_warm_disk,
            replan_rename: t_rename,
        });
    }

    let profile = if cfg!(debug_assertions) {
        "dev"
    } else {
        "release"
    };
    println!("\n=== dexrs-server fixture latency summary ({profile} build) ===");
    println!(
        "| {:<22} | {:<6} | {:>5} | {:>5} | {:>5} | {:>8} | {:>8} | {:>8} | {:>8} | {:>8} | {:>8} | {:>8} | {:>8} | {:>8} | {:>9} | {:>9} |",
        "Fixture",
        "Target",
        "Cls",
        "Meth",
        "Units",
        "Open L1",
        "Syms",
        "Strs",
        "Xrefs",
        "Pkgs",
        "CallGr",
        "Plan L2",
        "Cold",
        "WarmRAM",
        "WarmDXU",
        "ReplanRen"
    );
    println!(
        "|{:-<24}|{:-<8}|{:-<7}|{:-<7}|{:-<7}|{:-<10}|{:-<10}|{:-<10}|{:-<10}|{:-<10}|{:-<10}|{:-<10}|{:-<10}|{:-<10}|{:-<11}|{:-<11}|",
        "", "", "", "", "", "", "", "", "", "", "", "", "", "", "", ""
    );
    for r in &rows {
        println!(
            "| {:<22} | {:<6} | {:>5} | {:>5} | {:>5} | {:>6.2}ms | {:>6.2}ms | {:>6.2}ms | {:>6.2}ms | {:>6.2}ms | {:>6.2}ms | {:>6.2}ms | {:>6.2}ms | {:>6.2}ms | {:>7.2}ms | {:>7.2}ms |",
            r.name,
            r.target,
            r.classes,
            r.methods,
            r.sample_units,
            ms(r.open_l1),
            ms(r.search_symbols),
            ms(r.search_strings),
            ms(r.get_xrefs),
            ms(r.list_packages),
            ms(r.get_call_graph),
            ms(r.plan_l2),
            ms(r.cold_unit),
            ms(r.warm_ram),
            ms(r.warm_disk_dxu),
            ms(r.replan_rename),
        );
    }

    // Assertions against interactive budgets across all fixtures.
    for r in &rows {
        assert!(
            r.search_symbols < l1_query_budget,
            "{}: search_symbols took {:.2} ms (budget < {:.2} ms)",
            r.name,
            ms(r.search_symbols),
            ms(l1_query_budget)
        );
        assert!(
            r.search_strings < l1_query_budget,
            "{}: search_strings took {:.2} ms (budget < {:.2} ms)",
            r.name,
            ms(r.search_strings),
            ms(l1_query_budget)
        );
        assert!(
            r.get_xrefs < l1_query_budget,
            "{}: get_xrefs took {:.2} ms (budget < {:.2} ms)",
            r.name,
            ms(r.get_xrefs),
            ms(l1_query_budget)
        );
        assert!(
            r.list_packages < l1_query_budget,
            "{}: list_packages took {:.2} ms (budget < {:.2} ms)",
            r.name,
            ms(r.list_packages),
            ms(l1_query_budget)
        );
        assert!(
            r.warm_ram < warm_ram_budget,
            "{}: warm RAM lookup took {:.2} ms (budget < {:.2} ms)",
            r.name,
            ms(r.warm_ram),
            ms(warm_ram_budget)
        );
        assert!(
            r.warm_disk_dxu < r.cold_unit,
            "{}: warm .dxu ({:.2} ms) should be faster than cold ({:.2} ms)",
            r.name,
            ms(r.warm_disk_dxu),
            ms(r.cold_unit)
        );
        assert!(
            r.replan_rename < rename_budget,
            "{}: apply_rename (replan_aliases) took {:.2} ms (budget < {:.2} ms)",
            r.name,
            ms(r.replan_rename),
            ms(rename_budget)
        );
    }

    let mut dxu_per_unit: Vec<Duration> = rows
        .iter()
        .map(|r| r.warm_disk_dxu / (r.sample_units as u32))
        .collect();
    dxu_per_unit.sort_unstable();
    let median_dxu = percentile(&dxu_per_unit, 50);
    assert!(
        median_dxu < warm_disk_budget,
        "median warm .dxu disk lookup took {:.2} ms/unit (budget < {:.2} ms/unit)",
        ms(median_dxu),
        ms(warm_disk_budget)
    );
    let max_dxu_budget = if cfg!(debug_assertions) {
        Duration::from_millis(20)
    } else {
        Duration::from_millis(2)
    };
    for r in &rows {
        let per_unit = r.warm_disk_dxu / (r.sample_units as u32);
        assert!(
            per_unit < max_dxu_budget,
            "{}: warm .dxu disk lookup took {:.2} ms/unit (budget < {:.2} ms/unit; cold was {:.2} ms)",
            r.name,
            ms(per_unit),
            ms(max_dxu_budget),
            ms(r.cold_unit)
        );
    }
}

#[test]
fn level1_rename_immediately_searchable_without_level2() {
    let tmp = TempDir::new("l1-rename-search");
    let cache_dir = tmp.0.join("cache");
    let dex_copy = tmp.0.join("java-interfaces.dex");
    fs::copy(fixture("java-interfaces.dex"), &dex_copy).unwrap();
    let sidecar = tmp.0.join("l1-rename.dexrs-project.json");
    let cancel = AtomicBool::new(false);

    let mut spec = ProjectSpec::new(&dex_copy);
    spec.project_file = Some(sidecar);

    let mgr = ProjectManager::with_defaults(&cache_dir).unwrap();
    let summary = mgr.open_project(spec).unwrap();
    assert_eq!(summary.readiness, Readiness::Indexed);

    let (ren_kind, ren_target) =
        pick_renamable_target(&mgr, &summary.id).expect("expected renamable target");

    // Apply rename at Level 1 (before Level 2 has ever run).
    let res = mgr
        .apply_rename(&summary.id, ren_kind, &ren_target, "InstantL1SymbolName")
        .unwrap();
    assert!(res.changed);

    // Readiness MUST remain Level 1 (`Indexed`), proving Level 2 was not forced.
    assert_eq!(
        mgr.status(&summary.id).unwrap().summary.readiness,
        Readiness::Indexed
    );

    // Immediately searchable via `search_symbols` at Level 1!
    let found = mgr
        .search_symbols(
            &summary.id,
            "InstantL1SymbolName",
            SymbolKindFilter::All,
            20,
            None,
        )
        .unwrap();
    assert!(
        found.items.iter().any(|m| {
            m.descriptor.as_ref() == ren_target && m.printed_name.as_ref() == "InstantL1SymbolName"
        }),
        "Level-1 rename must be immediately searchable in search_symbols, got: {:?}",
        found.items
    );

    // Also test a class rename at Level 1.
    let classes = mgr
        .list_classes(&summary.id, &ClassFilter::default(), 20, None)
        .unwrap();
    let cls_desc = classes.items[0].descriptor.to_string();
    let cls_id = classes.items[0].class_id;
    mgr.apply_rename(&summary.id, RenameKind::Class, &cls_desc, "InstantL1Class")
        .unwrap();
    assert_eq!(
        mgr.status(&summary.id).unwrap().summary.readiness,
        Readiness::Indexed
    );
    let cls_hits = mgr
        .search_symbols(
            &summary.id,
            "InstantL1Class",
            SymbolKindFilter::Class,
            20,
            None,
        )
        .unwrap();
    assert!(
        cls_hits
            .items
            .iter()
            .any(|m| m.class_id == cls_id && m.printed_name.as_ref() == "InstantL1Class"),
        "Level-1 class rename must be immediately searchable, got: {:?}",
        cls_hits.items
    );
    let info = mgr
        .describe_symbol(&summary.id, NavTarget::Class(cls_id))
        .unwrap();
    assert_eq!(info.printed_name.as_ref(), "InstantL1Class");

    // Once Level 2 runs, the same renamed symbols remain searchable.
    mgr.ensure_planned(&summary.id, &cancel).unwrap();
    let found_l2 = mgr
        .search_symbols(
            &summary.id,
            "InstantL1SymbolName",
            SymbolKindFilter::All,
            20,
            None,
        )
        .unwrap();
    assert!(
        found_l2.items.iter().any(|m| {
            m.descriptor.as_ref() == ren_target && m.printed_name.as_ref() == "InstantL1SymbolName"
        }),
        "renamed symbol must remain searchable after Level-2 planning"
    );
}

#[test]
fn background_schedule_plan_reaches_planned_and_closes_cleanly() {
    let tmp = TempDir::new("bg-plan");
    let cache_dir = tmp.0.join("cache");
    let mgr = ProjectManager::with_defaults(&cache_dir).unwrap();
    let mut spec = ProjectSpec::new(fixture("kotlin-coroutines.dex"));
    spec.target = OutputTarget::Kotlin;
    spec.project_file = Some(tmp.0.join("bg.dexrs-project.json"));

    let summary = mgr.open_project(spec).unwrap();
    assert_eq!(summary.readiness, Readiness::Indexed);

    mgr.schedule_plan(&summary.id).unwrap();
    // Fast-lane queries stay responsive while background planning runs.
    let syms = mgr
        .search_symbols(&summary.id, "Coroutines", SymbolKindFilter::All, 20, None)
        .unwrap();
    assert!(!syms.items.is_empty());

    // Wait for background plan to finish cleanly.
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let st = mgr.status(&summary.id).unwrap();
        if st.summary.readiness == Readiness::Planned {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "background schedule_plan did not reach Planned (status: {:?})",
            st.summary.readiness
        );
        std::thread::sleep(Duration::from_millis(15));
    }

    assert!(mgr.close_project(&summary.id).unwrap());
}

#[test]
fn background_export_all_materializes_every_file_under_src_root() {
    let tmp = TempDir::new("bg-export-all");
    let cache_dir = tmp.0.join("cache");
    let mgr = ProjectManager::with_defaults(&cache_dir).unwrap();
    let mut spec = ProjectSpec::new(fixture("kotlin-basics.dex"));
    spec.target = OutputTarget::Kotlin;
    spec.project_file = Some(tmp.0.join("exp.dexrs-project.json"));

    let summary = mgr.open_project(spec).unwrap();
    assert!(!summary.src_root.as_os_str().is_empty());

    let _ = mgr.schedule_export_all(&summary.id).unwrap();
    let deadline = Instant::now() + Duration::from_secs(15);
    let final_exp = loop {
        let st = mgr.status(&summary.id).unwrap();
        if st.background_export.done {
            break st.background_export;
        }
        assert!(
            Instant::now() < deadline,
            "background export_all did not complete (status: {:?})",
            st.background_export
        );
        std::thread::sleep(Duration::from_millis(20));
    };

    assert!(!final_exp.running);
    assert!(final_exp.total_files > 0);
    assert_eq!(final_exp.exported_files, final_exp.total_files);

    // Verify materialized files actually exist on disk under `summary.src_root`.
    let mut on_disk = 0usize;
    let mut stack = vec![summary.src_root.clone()];
    while let Some(dir) = stack.pop() {
        if let Ok(entries) = fs::read_dir(&dir) {
            for e in entries.flatten() {
                let p = e.path();
                if p.is_dir() {
                    stack.push(p);
                } else if matches!(p.extension().and_then(|x| x.to_str()), Some("kt" | "java")) {
                    on_disk += 1;
                }
            }
        }
    }
    assert!(
        on_disk >= final_exp.total_files,
        "expected >= {} materialized files under {}, found {}",
        final_exp.total_files,
        summary.src_root.display(),
        on_disk
    );
    // Applying a rename invalidates `done` so a subsequent `schedule_export_all` refreshes disk.
    if let Some((kind, target)) = pick_renamable_target(&mgr, &summary.id) {
        let _ = mgr
            .apply_rename(&summary.id, kind, &target, "renamedAfterExport")
            .unwrap();
        let after_edit = mgr.status(&summary.id).unwrap().background_export;
        assert!(!after_edit.done, "edit must invalidate export done state");
        let _ = mgr.schedule_export_all(&summary.id).unwrap();
        let deadline = Instant::now() + Duration::from_secs(15);
        loop {
            let exp = mgr.status(&summary.id).unwrap().background_export;
            assert!(
                !(exp.running && exp.done),
                "running and done must never overlap"
            );
            if exp.done {
                break;
            }
            assert!(Instant::now() < deadline, "post-edit re-export timed out");
            std::thread::sleep(Duration::from_millis(15));
        }
    }
    assert!(mgr.close_project(&summary.id).unwrap());
}

// ---------------------------------------------------------------------------
// Ignored real-APK benchmark (`docs/DAEMON.md` §7 & `docs/ROADMAP.md` Stage D5)
// ---------------------------------------------------------------------------

fn env_apk_paths() -> Vec<PathBuf> {
    let mut paths = Vec::new();
    if let Ok(raw) = std::env::var("DEXRS_APKS") {
        for part in raw.split(':') {
            let trimmed = part.trim();
            if !trimmed.is_empty() {
                paths.push(PathBuf::from(trimmed));
            }
        }
    }
    if paths.is_empty() {
        if let Ok(single) = std::env::var("DEXRS_MOBYWATEL_APK") {
            let trimmed = single.trim();
            if !trimmed.is_empty() {
                paths.push(PathBuf::from(trimmed));
            }
        }
    }
    paths
}

struct ApkBenchRow {
    apk_name: String,
    size_mib: f64,
    dex_count: usize,
    classes: usize,
    methods: usize,
    open_l1: Duration,
    search_symbols: Duration,
    list_packages: Duration,
    search_strings: Duration,
    get_xrefs: Duration,
    ensure_planned: Duration,
    sampled_units: usize,
    cold_p50: Duration,
    cold_p95: Duration,
    cold_max: Duration,
    warm_ram_p50: Duration,
    warm_ram_max: Duration,
    warm_dxu_p50: Duration,
    warm_dxu_p95: Duration,
    warm_dxu_max: Duration,
    replan_rename: Duration,
}

fn benchmark_single_apk(apk_path: &Path) -> ApkBenchRow {
    let apk_name = apk_path.file_name().map_or_else(
        || apk_path.display().to_string(),
        |n| n.to_string_lossy().into_owned(),
    );
    let size_bytes = fs::metadata(apk_path)
        .unwrap_or_else(|e| panic!("failed to stat {}: {e}", apk_path.display()))
        .len();
    #[allow(clippy::cast_precision_loss)]
    let size_mib = (size_bytes as f64) / (1024.0 * 1024.0);

    let tmp = TempDir::new("apk-bench");
    let cache_dir = tmp.0.join("cache");
    let sidecar = tmp.0.join("bench.dexrs-project.json");
    let cancel = AtomicBool::new(false);

    let mut spec = ProjectSpec::new(apk_path);
    spec.project_file = Some(sidecar);

    let (
        pid,
        dex_count,
        classes,
        methods,
        open_l1,
        t_syms,
        t_pkgs,
        t_strs,
        t_xrefs,
        t_plan,
        sample_keys,
        cold_times,
        warm_ram_times,
        t_rename,
    ) = {
        let mgr = ProjectManager::with_defaults(&cache_dir).unwrap();

        // 1. Level-1 cold open.
        let t0 = Instant::now();
        let summary = mgr.open_project(spec.clone()).unwrap();
        let open_l1 = t0.elapsed();
        assert_eq!(summary.readiness, Readiness::Indexed);

        // Enforce docs/DAEMON.md §7 budget in release builds (< 2.5 s cold Level-1 open).
        #[cfg(not(debug_assertions))]
        assert!(
            open_l1 < Duration::from_millis(2_500),
            "{apk_name}: Level-1 cold open took {:.1} ms (budget < 2500 ms)",
            ms(open_l1)
        );

        // 2. Level-1 queries (must NOT block on or force Level 2!).
        let t0 = Instant::now();
        let _syms = mgr
            .search_symbols(&summary.id, "Main", SymbolKindFilter::All, 50, None)
            .unwrap();
        let t_syms = t0.elapsed();

        let t0 = Instant::now();
        let _pkgs = mgr
            .list_packages(&summary.id, None, None, 50, None)
            .unwrap();
        let t_pkgs = t0.elapsed();

        let t0 = Instant::now();
        let _strs = mgr
            .search_strings(
                &summary.id,
                "http",
                StringMatchMode::Contains,
                false,
                false,
                50,
                None,
                &cancel,
            )
            .unwrap();
        let t_strs = t0.elapsed();

        let (sample_cls, _) = pick_sample_class_and_method(&mgr, &summary.id);
        let t0 = Instant::now();
        let _xrefs = mgr
            .get_xrefs(
                &summary.id,
                &sample_cls,
                XrefDirection::Both,
                true,
                50,
                None,
            )
            .unwrap();
        let t_xrefs = t0.elapsed();

        assert_eq!(
            mgr.status(&summary.id).unwrap().summary.readiness,
            Readiness::Indexed,
            "{apk_name}: Level-1 queries must complete without blocking on Level 2"
        );

        // 3. Level-2 ensure_planned.
        let t0 = Instant::now();
        mgr.ensure_planned(&summary.id, &cancel).unwrap();
        let t_plan = t0.elapsed();

        // 4. Deterministic sample of 20 single-unit files spread evenly across the APK.
        let planned = mgr.list_planned_files(&summary.id, &cancel).unwrap();
        let single_units: Vec<FileKey> = planned
            .iter()
            .filter(|f| matches!(f.key, FileKey::Unit(_)))
            .map(|f| f.key)
            .collect();
        let target_sample = 20usize.min(single_units.len());
        let stride = (single_units.len() / target_sample.max(1)).max(1);
        let sample_keys: Vec<FileKey> = single_units
            .iter()
            .step_by(stride)
            .take(target_sample)
            .copied()
            .collect();

        // 5. Cold single-unit decompiles.
        let mut cold_times = Vec::with_capacity(sample_keys.len());
        for &fk in &sample_keys {
            let t0 = Instant::now();
            let file = mgr.decompile_file(&summary.id, fk, false, &cancel).unwrap();
            cold_times.push(t0.elapsed());
            assert!(!file.from_disk_cache, "expected cold decompile for {fk:?}");
        }

        // 6. Warm RAM lookups.
        let mut warm_ram_times = Vec::with_capacity(sample_keys.len());
        for &fk in &sample_keys {
            let t0 = Instant::now();
            let _file = mgr.decompile_file(&summary.id, fk, false, &cancel).unwrap();
            warm_ram_times.push(t0.elapsed());
        }

        // 7. apply_rename (replan_aliases) latency, then revert so fresh ProjectManager hits `.dxu`!
        let t_rename =
            if let Some((ren_kind, ren_target)) = pick_renamable_target(&mgr, &summary.id) {
                let t0 = Instant::now();
                let _ = mgr
                    .apply_rename(&summary.id, ren_kind, &ren_target, "benchReplanAlias")
                    .unwrap();
                let elapsed = t0.elapsed();
                let _ = mgr.apply_rename(&summary.id, ren_kind, &ren_target, "");
                elapsed
            } else {
                Duration::ZERO
            };

        (
            summary.id,
            summary.dex_count,
            summary.class_count,
            summary.method_count,
            open_l1,
            t_syms,
            t_pkgs,
            t_strs,
            t_xrefs,
            t_plan,
            sample_keys,
            cold_times,
            warm_ram_times,
            t_rename,
        )
    };

    // 8. Fresh ProjectManager over the SAME DiskCache -> warm `.dxu` disk lookups!
    let mgr2 = ProjectManager::with_defaults(&cache_dir).unwrap();
    let sum2 = mgr2.open_project(spec).unwrap();
    assert_eq!(sum2.id, pid);
    mgr2.ensure_planned(&sum2.id, &cancel).unwrap();

    let mut warm_dxu_times = Vec::with_capacity(sample_keys.len());
    for &fk in &sample_keys {
        let t0 = Instant::now();
        let file = mgr2.decompile_file(&sum2.id, fk, false, &cancel).unwrap();
        warm_dxu_times.push(t0.elapsed());
        assert!(
            file.from_disk_cache,
            "{apk_name}: expected warm .dxu disk cache hit in fresh ProjectManager for {fk:?}"
        );
    }

    let mut cold_sorted = cold_times;
    cold_sorted.sort_unstable();
    let mut ram_sorted = warm_ram_times;
    ram_sorted.sort_unstable();
    let mut dxu_sorted = warm_dxu_times;
    dxu_sorted.sort_unstable();

    ApkBenchRow {
        apk_name,
        size_mib,
        dex_count,
        classes,
        methods,
        open_l1,
        search_symbols: t_syms,
        list_packages: t_pkgs,
        search_strings: t_strs,
        get_xrefs: t_xrefs,
        ensure_planned: t_plan,
        sampled_units: sample_keys.len(),
        cold_p50: percentile(&cold_sorted, 50),
        cold_p95: percentile(&cold_sorted, 95),
        cold_max: cold_sorted.last().copied().unwrap_or(Duration::ZERO),
        warm_ram_p50: percentile(&ram_sorted, 50),
        warm_ram_max: ram_sorted.last().copied().unwrap_or(Duration::ZERO),
        warm_dxu_p50: percentile(&dxu_sorted, 50),
        warm_dxu_p95: percentile(&dxu_sorted, 95),
        warm_dxu_max: dxu_sorted.last().copied().unwrap_or(Duration::ZERO),
        replan_rename: t_rename,
    }
}

#[test]
#[ignore = "real-application benchmark (set DEXRS_APKS)"]
fn apk_server_latency_and_method_budget() {
    let apks = env_apk_paths();
    if apks.is_empty() {
        eprintln!(
            "skipping apk_server_latency_and_method_budget: set DEXRS_APKS or DEXRS_MOBYWATEL_APK"
        );
        return;
    }

    let mut rows = Vec::with_capacity(apks.len());
    for apk in &apks {
        if !apk.is_file() {
            eprintln!("skipping missing APK path: {}", apk.display());
            continue;
        }
        rows.push(benchmark_single_apk(apk));
    }

    if rows.is_empty() {
        eprintln!("no readable APK files found in DEXRS_APKS; skipping summary");
        return;
    }

    let profile = if cfg!(debug_assertions) {
        "dev"
    } else {
        "release"
    };
    println!("\n=== dexrs-server Stage D5 real-APK latency summary ({profile} build) ===");
    println!(
        "| APK | Size | DEX | Classes | Methods | Open L1 | Syms | Pkgs | Strs | Xrefs | Plan L2 | Cold p50/p95/max (N) | WarmRAM p50/max | WarmDXU p50/p95/max | ReplanRen |"
    );
    println!("|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|");
    for r in &rows {
        println!(
            "| {} | {:.1} MiB | {} | {} | {} | {:.1} ms | {:.2} ms | {:.2} ms | {:.2} ms | {:.2} ms | {:.1} ms | {:.2}/{:.2}/{:.2} ms ({}) | {:.3}/{:.3} ms | {:.2}/{:.2}/{:.2} ms | {:.2} ms |",
            r.apk_name,
            r.size_mib,
            r.dex_count,
            r.classes,
            r.methods,
            ms(r.open_l1),
            ms(r.search_symbols),
            ms(r.list_packages),
            ms(r.search_strings),
            ms(r.get_xrefs),
            ms(r.ensure_planned),
            ms(r.cold_p50),
            ms(r.cold_p95),
            ms(r.cold_max),
            r.sampled_units,
            ms(r.warm_ram_p50),
            ms(r.warm_ram_max),
            ms(r.warm_dxu_p50),
            ms(r.warm_dxu_p95),
            ms(r.warm_dxu_max),
            ms(r.replan_rename),
        );
    }
}
