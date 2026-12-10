//! Integration tests for [`ProjectManager`] and stack-scoped project supervisor actors
//! (`docs/DAEMON.md` §3).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic
)]

use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::thread;
use std::time::Duration;

use dexrs_decompile::{FileKey, OutputTarget};
use dexrs_server::{
    CallGraphDirection, ClassFilter, CommentKind, CursorTarget, DisasmFormat, FallbackScope,
    HierarchyDirection, ProjectError, ProjectInputKind, ProjectManager, ProjectSpec, Readiness,
    RenameKind, StringMatchMode, SymbolKindFilter, XrefDirection, path_to_uri,
};

static TEST_SEQ: AtomicU64 = AtomicU64::new(0);

struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> Self {
        let seq = TEST_SEQ.fetch_add(1, Ordering::Relaxed);
        let dir =
            std::env::temp_dir().join(format!("dexrs-proj-it-{}-{tag}-{seq}", std::process::id()));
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

#[test]
fn multi_project_isolation_lru_eviction_transparent_reactivation_and_close() {
    let tmp = TempDir::new("isolation");
    let cache_dir = tmp.0.join("cache");
    let mgr = ProjectManager::with_defaults(&cache_dir)
        .unwrap()
        .with_max_resident_projects(2);

    // 1. Open two distinct fixture DEXs.
    let copy_a = tmp.0.join("a.dex");
    let copy_b = tmp.0.join("b.dex");
    fs::copy(fixture("java-interfaces.dex"), &copy_a).unwrap();
    fs::copy(fixture("java-invoke.dex"), &copy_b).unwrap();

    let mut spec_a = ProjectSpec::new(&copy_a);
    spec_a.project_file = Some(tmp.0.join("a.dexrs-project.json"));
    let sum_a = mgr.open_project(spec_a).unwrap();

    let mut spec_b = ProjectSpec::new(&copy_b);
    spec_b.project_file = Some(tmp.0.join("b.dexrs-project.json"));
    let sum_b = mgr.open_project(spec_b).unwrap();

    assert_ne!(sum_a.id, sum_b.id);
    assert_ne!(sum_a.input_sha256, sum_b.input_sha256);

    // 2. Open the SAME DEX with different options (`no_tidy = true`, and `target = Kotlin`).
    let mut spec_a_notidy = ProjectSpec::new(&copy_a);
    spec_a_notidy.no_tidy = true;
    spec_a_notidy.project_file = Some(tmp.0.join("a-notidy.dexrs-project.json"));
    let sum_a_notidy = mgr.open_project(spec_a_notidy).unwrap();

    let mut spec_a_kt = ProjectSpec::new(&copy_a);
    spec_a_kt.target = OutputTarget::Kotlin;
    spec_a_kt.project_file = Some(tmp.0.join("a-kt.dexrs-project.json"));
    let sum_a_kt = mgr.open_project(spec_a_kt).unwrap();

    // Every distinct option set yields a distinct content-derived ProjectId!
    assert_ne!(sum_a.id, sum_a_notidy.id);
    assert_ne!(sum_a.id, sum_a_kt.id);
    assert_ne!(sum_a_notidy.id, sum_a_kt.id);
    assert_eq!(sum_a.input_sha256, sum_a_notidy.input_sha256);

    // 3. With max_resident_projects == 2 and 4 registered projects, the two oldest (A and B)
    //    were evicted while the two newest remain resident, and all 4 remain listed.
    let listed = mgr.list_projects();
    assert_eq!(listed.len(), 4);
    let resident_count = listed.iter().filter(|p| p.resident).count();
    assert_eq!(resident_count, 2);
    assert!(!listed.iter().find(|p| p.id == sum_a.id).unwrap().resident);
    assert!(!listed.iter().find(|p| p.id == sum_b.id).unwrap().resident);
    assert!(
        listed
            .iter()
            .find(|p| p.id == sum_a_notidy.id)
            .unwrap()
            .resident
    );
    assert!(
        listed
            .iter()
            .find(|p| p.id == sum_a_kt.id)
            .unwrap()
            .resident
    );

    // 4. Transparent re-activation of the evicted project: querying it works seamlessly!
    let pkgs_a = mgr.list_packages(&sum_a.id, None, None, 50, None).unwrap();
    assert!(!pkgs_a.items.is_empty());
    let st_a = mgr.status(&sum_a.id).unwrap();
    assert!(st_a.summary.resident);

    // 5. Verify zero symbol or edit bleed between projects A and B.
    let cls_a = mgr
        .list_classes(&sum_a.id, &ClassFilter::default(), 5, None)
        .unwrap();
    let cls_b = mgr
        .list_classes(&sum_b.id, &ClassFilter::default(), 5, None)
        .unwrap();
    let desc_a = &cls_a.items[0].descriptor;
    let desc_b = &cls_b.items[0].descriptor;
    assert!(mgr.resolve_class(&sum_a.id, desc_b).is_err());
    assert!(mgr.resolve_class(&sum_b.id, desc_a).is_err());

    mgr.apply_comment(&sum_a.id, CommentKind::Class, desc_a, "Only on A")
        .unwrap();
    let edits_a = mgr.get_edits(&sum_a.id).unwrap();
    let edits_b = mgr.get_edits(&sum_b.id).unwrap();
    assert_eq!(edits_a.comments.classes.len(), 1);
    assert!(edits_b.comments.classes.is_empty());

    // 6. Explicit close removes project completely while preserving disk sidecar.
    assert!(mgr.close_project(&sum_a.id).unwrap());
    assert!(!mgr.close_project(&sum_a.id).unwrap());
    assert!(matches!(
        mgr.status(&sum_a.id),
        Err(ProjectError::NotFound(_))
    ));
    assert!(tmp.0.join("a.dexrs-project.json").exists());

    // 7. File-change detection on open_project/reload_project: overwriting `copy_b` with
    //    different DEX bytes opens a fresh ProjectId cleanly.
    thread::sleep(Duration::from_millis(20));
    fs::copy(fixture("java-strings.dex"), &copy_b).unwrap();
    let reloaded = mgr.reload_project(&sum_b.id).unwrap();
    assert_ne!(reloaded.id, sum_b.id);
    assert_ne!(reloaded.input_sha256, sum_b.input_sha256);
}

#[test]
fn instant_level1_readiness_and_fast_lane_queries() {
    let tmp = TempDir::new("level1");
    let mgr = ProjectManager::with_defaults(tmp.0.join("cache")).unwrap();
    let cancel = AtomicBool::new(false);

    // Also verify unpacked APK directory input containing `classes.dex` and `classes2.dex`.
    let unpacked = tmp.0.join("unpacked_apk");
    fs::create_dir_all(&unpacked).unwrap();
    fs::copy(fixture("java-invoke.dex"), unpacked.join("classes.dex")).unwrap();
    fs::copy(fixture("java-strings.dex"), unpacked.join("classes2.dex")).unwrap();

    let summary = mgr.open_project(ProjectSpec::new(&unpacked)).unwrap();
    assert_eq!(summary.input_kind, ProjectInputKind::UnpackedDir);
    assert_eq!(summary.dex_count, 2);
    assert_eq!(summary.readiness, Readiness::Indexed);
    assert!(summary.class_count > 0);
    assert!(summary.method_count > 0);

    // Status & APK info.
    let status = mgr.status(&summary.id).unwrap();
    assert_eq!(status.summary.readiness, Readiness::Indexed);
    let info = mgr.apk_info(&summary.id, true, 50, None).unwrap();
    assert_eq!(info.dex_entries.len(), 2);

    // Packages & classes.
    let pkgs = mgr
        .list_packages(&summary.id, None, None, 50, None)
        .unwrap();
    assert!(!pkgs.items.is_empty());
    let classes = mgr
        .list_classes(&summary.id, &ClassFilter::default(), 50, None)
        .unwrap();
    assert!(!classes.items.is_empty());

    // Symbol search.
    let syms = mgr
        .search_symbols(&summary.id, "Invoke", SymbolKindFilter::All, 20, None)
        .unwrap();
    assert!(
        syms.items
            .iter()
            .any(|s| s.descriptor.contains("Lfx/java/invoke/Invoke;"))
    );

    // String search (DEX pool, Level 1).
    let strings = mgr
        .search_strings(
            &summary.id,
            "",
            StringMatchMode::Contains,
            true,
            false,
            20,
            None,
            &cancel,
        )
        .unwrap();
    assert!(!strings.dex_strings.items.is_empty());
    assert!(strings.decrypted_strings.is_empty());

    // Class outline.
    let outline = mgr
        .class_outline(&summary.id, "fx.java.invoke.Invoke")
        .unwrap();
    assert_eq!(
        outline.outline.descriptor.as_ref(),
        "Lfx/java/invoke/Invoke;"
    );
    assert!(!outline.outline.methods.is_empty());

    // Xrefs (To, From, Both).
    let target_method = "Lfx/java/invoke/Invoke$Base;->twice(I)I";
    let xrefs_to = mgr
        .get_xrefs(
            &summary.id,
            target_method,
            XrefDirection::To,
            true,
            50,
            None,
        )
        .unwrap();
    assert!(!xrefs_to.items.is_empty());

    let caller_method = "Lfx/java/invoke/Invoke;->callStatic(I)I";
    let xrefs_from = mgr
        .get_xrefs(
            &summary.id,
            caller_method,
            XrefDirection::From,
            false,
            50,
            None,
        )
        .unwrap();
    assert!(!xrefs_from.items.is_empty());

    // Call graph.
    let cg = mgr
        .get_call_graph(
            &summary.id,
            caller_method,
            CallGraphDirection::Callees,
            2,
            25,
            &cancel,
        )
        .unwrap();
    assert!(cg.nodes.len() >= 2);
    assert!(!cg.edges.is_empty());

    // Type hierarchy.
    let hier = mgr
        .get_type_hierarchy(
            &summary.id,
            "Lfx/java/invoke/Invoke$Base;",
            HierarchyDirection::Both,
            4,
        )
        .unwrap();
    assert!(!hier.supertypes.is_empty() || !hier.subtypes.is_empty());

    // Disassemble class & method (Smali with # @0x offsets AND SSA IR).
    let smali_cls = mgr
        .disassemble_class(&summary.id, "Lfx/java/invoke/Invoke;")
        .unwrap();
    assert!(smali_cls.text.contains(".class"));
    assert!(smali_cls.text.contains("# @0x"));

    let smali_m = mgr
        .disassemble_method(&summary.id, caller_method, DisasmFormat::Smali)
        .unwrap();
    assert!(smali_m.text.contains(".method"));
    assert!(smali_m.text.contains("# @0x"));

    let ir_m = mgr
        .disassemble_method(&summary.id, caller_method, DisasmFormat::Ir)
        .unwrap();
    assert!(!ir_m.text.trim().is_empty());

    // Level-2 planning still hasn't been forced by any Level-1 fast-lane query!
    assert_eq!(
        mgr.status(&summary.id).unwrap().summary.readiness,
        Readiness::Indexed
    );
}

#[test]
fn cold_to_warm_dxu_disk_cache_reuse_across_new_project_manager_and_meta_discovery() {
    let tmp = TempDir::new("diskcache");
    let cache_dir = tmp.0.join("cache");
    let dex_copy = tmp.0.join("invoke.dex");
    fs::copy(fixture("java-invoke.dex"), &dex_copy).unwrap();
    let cancel = AtomicBool::new(false);

    let (pid, mat_path, mat_uri, first_text) = {
        let mgr1 = ProjectManager::with_defaults(&cache_dir).unwrap();
        let sum = mgr1.open_project(ProjectSpec::new(&dex_copy)).unwrap();

        let cold = mgr1
            .decompile_class(&sum.id, "Lfx/java/invoke/Invoke;", true, &cancel)
            .unwrap();
        assert!(!cold.from_disk_cache, "first decompile must be cold");
        assert!(cold.abs_path.exists());
        assert!(!cold.text.is_empty());
        assert!(!cold.nav.spans.is_empty());

        // Method extraction & cursor resolution.
        let mres = mgr1
            .decompile_method(
                &sum.id,
                "Lfx/java/invoke/Invoke;->callStatic(I)I",
                true,
                &cancel,
            )
            .unwrap();
        assert!(mres.code.contains("callStatic"));
        assert!(mres.range.is_some());

        let first_nav = cold.nav.spans[0];
        let cursor = mgr1
            .resolve_cursor(&cold.uri, first_nav.start, &cancel)
            .unwrap();
        assert!(matches!(cursor.target, Some(CursorTarget::Nav { .. })));

        // Cached fallback scan runs on fast lane without cold decompiles.
        let fb = mgr1
            .find_fallbacks(
                &sum.id,
                FallbackScope::Cached,
                None,
                None,
                50,
                None,
                &cancel,
            )
            .unwrap();
        assert!(fb.scanned_units >= 1);

        (
            sum.id,
            cold.abs_path.clone(),
            cold.uri.clone(),
            cold.text.clone(),
        )
    };

    // Brand-new ProjectManager instance sharing the same cache root!
    let mgr2 = ProjectManager::with_defaults(&cache_dir).unwrap();

    // Auto-discovery from the cached `src/<project_id>/...` path via `meta.json`!
    let discovered = mgr2.discover_for_path(&mat_path).unwrap().unwrap();
    assert_eq!(discovered.id, pid);

    // O(1) URI resolution.
    let (resolved_pid, resolved_rel) = mgr2.resolve_uri_to_project(&mat_uri).unwrap();
    assert_eq!(resolved_pid, pid);
    assert!(!resolved_rel.as_os_str().is_empty());

    // Decompiling the same class hits the persistent `.dxu` disk cache!
    let warm = mgr2
        .decompile_class(&pid, "Lfx/java/invoke/Invoke;", false, &cancel)
        .unwrap();
    assert!(
        warm.from_disk_cache,
        "expected warm .dxu disk cache hit in fresh ProjectManager"
    );
    assert_eq!(warm.text, first_text);

    // Lazy `materialize_for_uri` works even if the materialized `src/` file was deleted on disk.
    fs::remove_file(&mat_path).unwrap();
    assert!(!mat_path.exists());
    let remat = mgr2
        .materialize_for_uri(&path_to_uri(&mat_path), &cancel)
        .unwrap();
    assert!(mat_path.exists());
    assert_eq!(remat.text, first_text);
}

#[test]
fn live_renames_comments_override_propagation_and_cross_manager_sync() {
    let tmp = TempDir::new("edits-sync");
    let dex_copy = tmp.0.join("interfaces.dex");
    fs::copy(fixture("java-interfaces.dex"), &dex_copy).unwrap();
    let sidecar_path = tmp.0.join("shared.dexrs-project.json");
    let cancel = AtomicBool::new(false);

    // Two independent ProjectManagers with separate cache directories sharing the same sidecar.
    let mgr1 = ProjectManager::with_defaults(tmp.0.join("cache1")).unwrap();
    let mgr2 = ProjectManager::with_defaults(tmp.0.join("cache2")).unwrap();

    let mut spec1 = ProjectSpec::new(&dex_copy);
    spec1.project_file = Some(sidecar_path.clone());
    let sum1 = mgr1.open_project(spec1).unwrap();

    let mut spec2 = ProjectSpec::new(&dex_copy);
    spec2.project_file = Some(sidecar_path.clone());
    let sum2 = mgr2.open_project(spec2).unwrap();
    assert_eq!(sum1.id, sum2.id);

    // Locate an interface/overridden non-framework method in java-interfaces.dex.
    let classes = mgr1
        .list_classes(&sum1.id, &ClassFilter::default(), 100, None)
        .unwrap();
    let mut override_method: Option<(String, String)> = None;
    for cls in &classes.items {
        let outline = mgr1.class_outline(&sum1.id, &cls.descriptor).unwrap();
        for m in &outline.outline.methods {
            if m.name.as_ref() == "<init>" || m.name.as_ref() == "<clinit>" {
                continue;
            }
            let closure = mgr1.get_overrides(&sum1.id, m.id).unwrap();
            let info = mgr1
                .describe_symbol(&sum1.id, dexrs_ast::NavTarget::Method(m.id))
                .unwrap();
            if closure.len() >= 2 && info.can_rename {
                override_method = Some((cls.descriptor.to_string(), m.descriptor.to_string()));
                break;
            }
        }
        if override_method.is_some() {
            break;
        }
    }
    let (cls_desc, method_desc) =
        override_method.expect("java-interfaces.dex should contain a user override group");

    // Warm both managers BEFORE the edit.
    let before1 = mgr1
        .decompile_class(&sum1.id, &cls_desc, true, &cancel)
        .unwrap();
    let before2 = mgr2
        .decompile_class(&sum2.id, &cls_desc, true, &cancel)
        .unwrap();
    assert!(!before1.text.contains("renamedOverrideOp"));
    assert!(!before2.text.contains("renamedOverrideOp"));
    let orig_rel_path = before1.rel_path.clone();

    // Validation: reject Java keywords, Kotlin hard keywords, and <init>.
    assert!(
        mgr1.apply_rename(&sum1.id, RenameKind::Method, &method_desc, "class")
            .is_err()
    );
    assert!(
        mgr1.apply_rename(&sum1.id, RenameKind::Method, &method_desc, "fun")
            .is_err()
    );
    assert!(
        mgr1.apply_rename(&sum1.id, RenameKind::Method, &method_desc, "<init>")
            .is_err()
    );

    // Apply method rename + class comment in Manager 1.
    let ren_res = mgr1
        .apply_rename(
            &sum1.id,
            RenameKind::Method,
            &method_desc,
            "renamedOverrideOp",
        )
        .unwrap();
    assert!(ren_res.changed);
    assert_eq!(ren_res.revision, 1);
    assert!(!ren_res.affected_files.is_empty());
    assert!(sidecar_path.exists());

    let com_res = mgr1
        .apply_comment(
            &sum1.id,
            CommentKind::Class,
            &cls_desc,
            "Analyst note: core interface",
        )
        .unwrap();
    assert!(com_res.changed);
    assert_eq!(com_res.revision, 2);

    // Manager 1 sees the updated method name + comment immediately, with stable rel_path!
    let after1 = mgr1
        .decompile_class(&sum1.id, &cls_desc, true, &cancel)
        .unwrap();
    assert_eq!(
        after1.rel_path, orig_rel_path,
        "materialized path must stay stable across renames"
    );
    assert!(
        after1.text.contains("renamedOverrideOp"),
        "expected renamed method in:\n{}",
        after1.text
    );
    assert!(
        after1.text.contains("// Analyst note: core interface"),
        "expected class comment in:\n{}",
        after1.text
    );

    // Verify override propagation: every class in the method's override closure now prints
    // `renamedOverrideOp`!
    let mid = mgr1.resolve_method(&sum1.id, &method_desc).unwrap();
    let closure = mgr1.get_overrides(&sum1.id, mid).unwrap();
    assert!(closure.len() >= 2);
    for ov_mid in closure {
        let info = mgr1
            .describe_symbol(&sum1.id, dexrs_ast::NavTarget::Method(ov_mid))
            .unwrap();
        assert_eq!(info.printed_name.as_ref(), "renamedOverrideOp");
        if let Some(ov_cid) = info.declaring_class {
            let ov_file = mgr1
                .decompile_unit_by_class(&sum1.id, ov_cid, false, &cancel)
                .unwrap();
            assert!(
                ov_file.text.contains("renamedOverrideOp"),
                "override member should print renamed name in:\n{}",
                ov_file.text
            );
        }
    }

    // Manager 2 (sharing the same sidecar file) automatically detects the external edit on
    // re-fetch and reflects BOTH the rename and comment!
    let after2 = mgr2
        .decompile_class(&sum2.id, &cls_desc, false, &cancel)
        .unwrap();
    assert!(
        after2.text.contains("renamedOverrideOp"),
        "Manager 2 should live-sync rename from shared sidecar:\n{}",
        after2.text
    );
    assert!(
        after2.text.contains("// Analyst note: core interface"),
        "Manager 2 should live-sync comment from shared sidecar:\n{}",
        after2.text
    );

    // Revert rename with "" and delete comment with "".
    let rev = mgr1
        .apply_rename(&sum1.id, RenameKind::Method, &method_desc, "")
        .unwrap();
    assert!(rev.changed);
    let del_com = mgr1
        .apply_comment(&sum1.id, CommentKind::Class, &cls_desc, "")
        .unwrap();
    assert!(del_com.changed);

    let reverted = mgr1
        .decompile_class(&sum1.id, &cls_desc, false, &cancel)
        .unwrap();
    assert!(!reverted.text.contains("renamedOverrideOp"));
    assert!(!reverted.text.contains("Analyst note: core interface"));
}

#[test]
fn kotlin_multi_unit_file_group_materialization() {
    let tmp = TempDir::new("kotlin-group");
    let mgr = ProjectManager::with_defaults(tmp.0.join("cache")).unwrap();
    let cancel = AtomicBool::new(false);

    // 1. `kotlin-basics.dex` declares multiple top-level classes in one `.kt` file -> FileKey::Group.
    let mut basics_spec = ProjectSpec::new(fixture("kotlin-basics.dex"));
    basics_spec.target = OutputTarget::Kotlin;
    let basics_sum = mgr.open_project(basics_spec).unwrap();
    assert!(basics_sum.kotlin_class_count > 0);

    let basics_planned = mgr.list_planned_files(&basics_sum.id, &cancel).unwrap();
    let group = basics_planned
        .iter()
        .find(|f| matches!(f.key, FileKey::Group(_)) && f.is_kotlin && f.units.len() > 1)
        .expect("kotlin-basics.dex should produce at least one multi-unit FileKey::Group");

    let file = mgr
        .decompile_file(&basics_sum.id, group.key, true, &cancel)
        .unwrap();
    assert!(file.is_kotlin);
    assert!(
        std::path::Path::new(&file.rel_path)
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("kt")),
        "{}",
        file.rel_path
    );
    assert!(file.units.len() > 1);
    assert!(file.abs_path.exists());
    assert!(!file.text.trim().is_empty());
    assert!(!file.source_map.spans.is_empty());

    // 2. `kotlin-multifile.dex` also materializes Kotlin `.kt` files cleanly.
    let mut mf_spec = ProjectSpec::new(fixture("kotlin-multifile.dex"));
    mf_spec.target = OutputTarget::Kotlin;
    let mf_sum = mgr.open_project(mf_spec).unwrap();
    let mf_planned = mgr.list_planned_files(&mf_sum.id, &cancel).unwrap();
    let mf_kt = mf_planned
        .iter()
        .find(|f| f.is_kotlin)
        .expect("expected Kotlin file in kotlin-multifile.dex");
    let mf_file = mgr
        .decompile_file(&mf_sum.id, mf_kt.key, true, &cancel)
        .unwrap();
    assert!(mf_file.is_kotlin);
    assert!(mf_file.abs_path.exists());
    assert!(!mf_file.text.trim().is_empty());
}

#[test]
fn export_directory_auto_discovery_and_default_project_resolution() {
    let tmp = TempDir::new("export-discover");
    let export_root = tmp.0.join("exported");
    let nested_java = export_root.join("com").join("example").join("Foo.java");
    fs::create_dir_all(nested_java.parent().unwrap()).unwrap();
    fs::write(export_root.join("report.json"), r#"{"tool":"dex-rs"}"#).unwrap();
    fs::write(&nested_java, "package com.example;\nclass Foo {}\n").unwrap();

    let mgr = ProjectManager::with_defaults(tmp.0.join("cache")).unwrap();
    assert!(matches!(
        mgr.resolve_default_project(None),
        Err(ProjectError::NoActiveProjects)
    ));

    // Walking up from a nested source file discovers `report.json` and attaches the export project.
    let discovered = mgr.discover_for_path(&nested_java).unwrap().unwrap();
    assert_eq!(
        discovered.input_kind,
        ProjectInputKind::ExportDir { has_input: false }
    );
    assert_eq!(mgr.resolve_default_project(None).unwrap(), discovered.id);

    // O(1) resolution maps the nested export file back to `(project_id, rel_path)`.
    let (pid, rel) = mgr
        .resolve_uri_to_project(&path_to_uri(&nested_java))
        .unwrap();
    assert_eq!(pid, discovered.id);
    assert_eq!(rel, PathBuf::from("com/example/Foo.java"));

    // Opening a second project makes omitting `project_id` return AmbiguousProject.
    let second = mgr
        .open_project(ProjectSpec::new(fixture("java-strings.dex")))
        .unwrap();
    assert_ne!(second.id, discovered.id);
    assert!(matches!(
        mgr.resolve_default_project(None),
        Err(ProjectError::AmbiguousProject(list)) if list.len() == 2
    ));
}

#[test]
fn cooperative_cancellation_returns_cancelled() {
    let tmp = TempDir::new("cancel");
    let mgr = ProjectManager::with_defaults(tmp.0.join("cache")).unwrap();
    let sum = mgr
        .open_project(ProjectSpec::new(fixture("java-invoke.dex")))
        .unwrap();

    let cancelled = AtomicBool::new(true);

    assert!(matches!(
        mgr.ensure_planned(&sum.id, &cancelled),
        Err(ProjectError::Cancelled)
    ));
    assert!(matches!(
        mgr.decompile_class(&sum.id, "Lfx/java/invoke/Invoke;", false, &cancelled),
        Err(ProjectError::Cancelled)
    ));
    assert!(matches!(
        mgr.decompile_method(
            &sum.id,
            "Lfx/java/invoke/Invoke;->callStatic(I)I",
            false,
            &cancelled
        ),
        Err(ProjectError::Cancelled)
    ));
    assert!(matches!(
        mgr.find_fallbacks(
            &sum.id,
            FallbackScope::All,
            None,
            None,
            20,
            None,
            &cancelled
        ),
        Err(ProjectError::Cancelled)
    ));
    assert!(matches!(
        mgr.search_strings(
            &sum.id,
            "a",
            StringMatchMode::Contains,
            false,
            true,
            20,
            None,
            &cancelled
        ),
        Err(ProjectError::Cancelled)
    ));
    assert!(matches!(
        mgr.get_call_graph(
            &sum.id,
            "Lfx/java/invoke/Invoke;->callStatic(I)I",
            CallGraphDirection::Both,
            2,
            20,
            &cancelled
        ),
        Err(ProjectError::Cancelled)
    ));
}

#[test]
fn export_dir_without_input_and_binary_dex_never_collide_on_project_id() {
    let tmp = TempDir::new("export-no-collision");
    let mgr = ProjectManager::with_defaults(tmp.0.join("cache")).unwrap();

    // First compute the exact SHA-256 by opening a copy of java-invoke.dex in a temp manager,
    // then create an ExportDir whose `nav.jsonl` header carries THAT EXACT `input_sha256`!
    let dex_path = tmp.0.join("app.dex");
    fs::copy(fixture("java-invoke.dex"), &dex_path).unwrap();
    let probe_mgr = ProjectManager::with_defaults(tmp.0.join("probe-cache")).unwrap();
    let probe_sum = probe_mgr.open_project(ProjectSpec::new(&dex_path)).unwrap();
    let binary_sha = probe_sum.input_sha256;
    drop(probe_mgr);

    let export_dir = tmp.0.join("out");
    fs::create_dir_all(&export_dir).unwrap();
    fs::write(export_dir.join("report.json"), r#"{"tool":"dex-rs"}"#).unwrap();
    fs::write(
        export_dir.join("nav.jsonl"),
        format!("{{\"schema\":1,\"input_sha256\":\"{binary_sha}\"}}\n"),
    )
    .unwrap();

    // Open the export-only directory FIRST (0 DEX entries, same `input_sha256`), then open the
    // binary DEX directly: their ProjectIds MUST be distinct and the binary project MUST have
    // its real DEX entries and classes!
    let export_sum = mgr.open_project(ProjectSpec::new(&export_dir)).unwrap();
    assert_eq!(
        export_sum.input_kind,
        ProjectInputKind::ExportDir { has_input: false }
    );
    assert_eq!(export_sum.input_sha256, binary_sha);
    assert_eq!(export_sum.dex_count, 0);

    let binary_sum = mgr.open_project(ProjectSpec::new(&dex_path)).unwrap();
    assert_eq!(binary_sum.input_kind, ProjectInputKind::SingleFile);
    assert_eq!(binary_sum.input_sha256, binary_sha);
    assert_ne!(
        export_sum.id, binary_sum.id,
        "ExportDir without input must never collide with binary-backed project ID"
    );
    assert!(binary_sum.dex_count >= 1);
    assert!(binary_sum.class_count > 0);

    // Also opening the same ExportDir WITH `input_path = Some(app.dex)` must not wrongly reuse
    // the input-less ExportDir slot!
    let mut paired_spec = ProjectSpec::new(&export_dir);
    paired_spec.input_path = Some(dex_path);
    let paired_sum = mgr.open_project(paired_spec).unwrap();
    assert_eq!(
        paired_sum.input_kind,
        ProjectInputKind::ExportDir { has_input: true }
    );
    assert_ne!(paired_sum.id, export_sum.id);
    assert_ne!(paired_sum.id, binary_sum.id);
    assert!(paired_sum.class_count > 0);
}

#[test]
fn concurrent_edit_during_planning_and_decompile_never_poisons_cache() {
    let tmp = TempDir::new("concurrent-plan-edit");
    let dex_copy = tmp.0.join("invoke.dex");
    fs::copy(fixture("java-invoke.dex"), &dex_copy).unwrap();

    let mgr = std::sync::Arc::new(
        ProjectManager::with_defaults(tmp.0.join("cache"))
            .unwrap()
            .with_lane_threads(2, 4),
    );
    let mut spec = ProjectSpec::new(&dex_copy);
    spec.project_file = Some(tmp.0.join("conc.dexrs-project.json"));
    let sum = mgr.open_project(spec).unwrap();

    let cls_desc = "Lfx/java/invoke/Invoke;";
    let method_desc = "Lfx/java/invoke/Invoke;->callStatic(I)I";

    // Kick off Level-2 planning and concurrent decompiles WHILE applying a method rename +
    // class comment concurrently. Every decompile either sees the updated rename or cleanly
    // returns ContentModified; after the edit settles, the cache MUST reflect the rename.
    let mgr_plan = std::sync::Arc::clone(&mgr);
    let id_plan = sum.id.clone();
    let plan_thread = thread::spawn(move || {
        let cancel = AtomicBool::new(false);
        let _ = mgr_plan.ensure_planned(&id_plan, &cancel);
        for _ in 0..4 {
            let res = mgr_plan.decompile_class(&id_plan, cls_desc, true, &cancel);
            assert!(
                matches!(res, Ok(_) | Err(ProjectError::ContentModified)),
                "unexpected error during concurrent edit: {res:?}"
            );
        }
    });

    let mgr_edit = std::sync::Arc::clone(&mgr);
    let id_edit = sum.id.clone();
    let edit_thread = thread::spawn(move || {
        mgr_edit
            .apply_rename(
                &id_edit,
                RenameKind::Method,
                method_desc,
                "renamedStaticCall",
            )
            .unwrap();
        mgr_edit
            .apply_comment(&id_edit, CommentKind::Class, cls_desc, "Concurrent note")
            .unwrap();
    });

    plan_thread.join().unwrap();
    edit_thread.join().unwrap();

    // After both threads finish, the project MUST have caught up cleanly with zero stale cache!
    let cancel = AtomicBool::new(false);
    let final_file = mgr
        .decompile_class(&sum.id, cls_desc, true, &cancel)
        .unwrap();
    assert!(
        final_file.text.contains("renamedStaticCall"),
        "cache or plan missed concurrent rename:\n{}",
        final_file.text
    );
    assert!(
        final_file.text.contains("// Concurrent note"),
        "cache missed concurrent comment:\n{}",
        final_file.text
    );
    let disk_text = fs::read_to_string(&final_file.abs_path).unwrap();
    assert!(
        disk_text.contains("renamedStaticCall"),
        "materialized src/ file must reflect concurrent rename"
    );
}

#[test]
fn meta_json_round_trip_restores_non_default_options_on_discover() {
    let tmp = TempDir::new("meta-roundtrip");
    let cache_dir = tmp.0.join("cache");
    let dex_copy = tmp.0.join("invoke.dex");
    fs::copy(fixture("java-invoke.dex"), &dex_copy).unwrap();
    let custom_sidecar = tmp.0.join("custom.dexrs-project.json");
    let cancel = AtomicBool::new(false);

    let (orig_id, mat_path, orig_text) = {
        let mgr1 = ProjectManager::with_defaults(&cache_dir).unwrap();
        let mut spec = ProjectSpec::new(&dex_copy);
        spec.no_tidy = true;
        spec.rename_short = true;
        spec.project_file = Some(custom_sidecar.clone());

        let sum = mgr1.open_project(spec).unwrap();
        let file = mgr1
            .decompile_class(&sum.id, "Lfx/java/invoke/Invoke;", true, &cancel)
            .unwrap();
        assert!(file.abs_path.exists());
        (sum.id, file.abs_path.clone(), file.text.clone())
    };

    // Fresh ProjectManager discovers the project from its materialized src/ file via meta.json
    // and MUST restore `no_tidy = true`, `rename_short = true`, and `project_file`, yielding the
    // EXACT SAME ProjectId and hitting the warm `.dxu` disk cache!
    let mgr2 = ProjectManager::with_defaults(&cache_dir).unwrap();
    let discovered = mgr2.discover_for_path(&mat_path).unwrap().unwrap();
    assert_eq!(
        discovered.id, orig_id,
        "meta.json must persist non-default options so discover_for_path restores the same ProjectId"
    );
    assert_eq!(discovered.project_file, custom_sidecar);

    let warm = mgr2
        .decompile_class(&discovered.id, "Lfx/java/invoke/Invoke;", false, &cancel)
        .unwrap();
    assert!(warm.from_disk_cache);
    assert_eq!(warm.text, orig_text);
}

#[test]
fn close_evicted_project_returns_true_and_comments_do_not_bump_alias_plan_revision() {
    let tmp = TempDir::new("evicted-close-and-alias-rev");
    let mgr = ProjectManager::with_defaults(tmp.0.join("cache"))
        .unwrap()
        .with_max_resident_projects(1);
    let cancel = AtomicBool::new(false);

    let copy_a = tmp.0.join("a.dex");
    let copy_b = tmp.0.join("b.dex");
    fs::copy(fixture("java-invoke.dex"), &copy_a).unwrap();
    fs::copy(fixture("java-strings.dex"), &copy_b).unwrap();

    let sum_a = mgr.open_project(ProjectSpec::new(&copy_a)).unwrap();
    mgr.ensure_planned(&sum_a.id, &cancel).unwrap();

    // Comment edit must NOT increment `alias_plan_revision`.
    let st0 = mgr.status(&sum_a.id).unwrap();
    assert_eq!(st0.alias_plan_revision, 0);

    mgr.apply_comment(
        &sum_a.id,
        CommentKind::Class,
        "Lfx/java/invoke/Invoke;",
        "Just a comment",
    )
    .unwrap();
    let st1 = mgr.status(&sum_a.id).unwrap();
    assert_eq!(st1.summary.edits_revision, 1);
    assert_eq!(
        st1.alias_plan_revision, 0,
        "comment edits must not increment alias_plan_revision"
    );

    // Local rename must also NOT increment `alias_plan_revision`, and `#def:0x4` must canonicalize.
    mgr.apply_rename(
        &sum_a.id,
        RenameKind::Local,
        "Lfx/java/invoke/Invoke;->callStatic(I)I#def:0x4",
        "localVar",
    )
    .unwrap();
    let st2 = mgr.status(&sum_a.id).unwrap();
    assert_eq!(st2.summary.edits_revision, 2);
    assert_eq!(
        st2.alias_plan_revision, 0,
        "local renames must not increment alias_plan_revision"
    );
    let edits = mgr.get_edits(&sum_a.id).unwrap();
    assert!(
        edits
            .renames
            .locals
            .contains_key("Lfx/java/invoke/Invoke;->callStatic(I)I#def:@0x0004"),
        "expected canonicalized #def:@0x0004 key in {:?}",
        edits.renames.locals
    );

    // Method rename MUST increment `alias_plan_revision`.
    mgr.apply_rename(
        &sum_a.id,
        RenameKind::Method,
        "Lfx/java/invoke/Invoke;->callStatic(I)I",
        "renamedStatic",
    )
    .unwrap();
    let st3 = mgr.status(&sum_a.id).unwrap();
    assert_eq!(st3.summary.edits_revision, 3);
    assert_eq!(st3.alias_plan_revision, 1);

    // Opening B evicts A from resident actors (`max_resident_projects == 1`), while keeping A
    // registered. `close_project(&sum_a.id)` MUST return `Ok(true)` for the evicted slot!
    let _sum_b = mgr.open_project(ProjectSpec::new(&copy_b)).unwrap();
    let listed = mgr.list_projects();
    assert!(!listed.iter().find(|p| p.id == sum_a.id).unwrap().resident);
    assert!(
        mgr.close_project(&sum_a.id).unwrap(),
        "closing a registered LRU-evicted project must return Ok(true)"
    );
    assert!(!mgr.close_project(&sum_a.id).unwrap());
}

#[test]
fn materialized_src_refreshes_after_rename_on_ram_warm_hit_and_protects_no_tidy_override() {
    let tmp = TempDir::new("src-refresh-ram-hit");
    let dex_copy = tmp.0.join("invoke.dex");
    fs::copy(fixture("java-invoke.dex"), &dex_copy).unwrap();
    let mgr = ProjectManager::with_defaults(tmp.0.join("cache")).unwrap();
    let cancel = AtomicBool::new(false);

    let sum = mgr.open_project(ProjectSpec::new(&dex_copy)).unwrap();
    let cls_desc = "Lfx/java/invoke/Invoke;";
    let method_desc = "Lfx/java/invoke/Invoke;->callStatic(I)I";

    // 1. Materialize initial version to `src/`.
    let initial = mgr
        .decompile_class(&sum.id, cls_desc, true, &cancel)
        .unwrap();
    let disk_v0 = fs::read_to_string(&initial.abs_path).unwrap();
    assert!(!disk_v0.contains("freshRenamedMethod"));

    // 2. Rename the method (evicts RAM cache, leaving old `src/` file on disk).
    mgr.apply_rename(
        &sum.id,
        RenameKind::Method,
        method_desc,
        "freshRenamedMethod",
    )
    .unwrap();

    // 3. Re-warm RAM cache with `materialize = false` (disk `src/` is still stale v0!).
    let ram_warm = mgr
        .decompile_class(&sum.id, cls_desc, false, &cancel)
        .unwrap();
    assert!(ram_warm.text.contains("freshRenamedMethod"));
    let disk_still_stale = fs::read_to_string(&initial.abs_path).unwrap();
    assert!(
        !disk_still_stale.contains("freshRenamedMethod"),
        "materialize = false should not have updated disk yet"
    );

    // 4. Now request with `materialize = true`: hits RAM cache AND MUST rewrite stale `src/`!
    let refreshed = mgr
        .decompile_class(&sum.id, cls_desc, true, &cancel)
        .unwrap();
    assert_eq!(refreshed.abs_path, initial.abs_path);
    let disk_v1 = fs::read_to_string(&refreshed.abs_path).unwrap();
    assert!(
        disk_v1.contains("freshRenamedMethod"),
        "stale materialized src/ file must be refreshed on RAM cache hit"
    );

    // 5. One-off `no_tidy_override = Some(true)` (differs from project `no_tidy = false`) MUST
    //    NOT overwrite canonical `src/<rel_path>` even when `materialize = true`!
    let _override_file = mgr
        .decompile_class_with_options(&sum.id, cls_desc, Some(true), true, &cancel)
        .unwrap();
    let disk_after_override = fs::read_to_string(&refreshed.abs_path).unwrap();
    assert_eq!(
        disk_after_override, disk_v1,
        "no_tidy_override must never overwrite canonical src/ file"
    );
}

#[test]
fn reactivation_rejects_modified_input_and_unpacked_dir_detects_new_files() {
    let tmp = TempDir::new("reactivate-and-unpacked");
    let mgr = ProjectManager::with_defaults(tmp.0.join("cache"))
        .unwrap()
        .with_max_resident_projects(1);

    // 1. Open A, then open B to LRU-evict A, then overwrite A on disk -> reactivating A under
    //    its old ProjectId MUST fail with a clear error rather than loading different bytes!
    let copy_a = tmp.0.join("a.dex");
    let copy_b = tmp.0.join("b.dex");
    fs::copy(fixture("java-invoke.dex"), &copy_a).unwrap();
    fs::copy(fixture("java-strings.dex"), &copy_b).unwrap();

    let sum_a = mgr.open_project(ProjectSpec::new(&copy_a)).unwrap();
    let _sum_b = mgr.open_project(ProjectSpec::new(&copy_b)).unwrap();
    assert!(
        !mgr.list_projects()
            .iter()
            .find(|p| p.id == sum_a.id)
            .unwrap()
            .resident
    );

    fs::copy(fixture("java-interfaces.dex"), &copy_a).unwrap();
    let err = mgr.status(&sum_a.id).unwrap_err();
    assert!(
        matches!(err, ProjectError::InvalidInput(_)),
        "expected InvalidInput SHA mismatch error on reactivation, got: {err:?}"
    );

    // 2. UnpackedDir: dropping a new `classes2.dex` into the directory must be detected by
    //    `open_project` fast-reuse check so a fresh ProjectId with 2 DEX entries is opened!
    let unpacked = tmp.0.join("unpacked");
    fs::create_dir_all(&unpacked).unwrap();
    fs::copy(fixture("java-invoke.dex"), unpacked.join("classes.dex")).unwrap();
    let sum1 = mgr.open_project(ProjectSpec::new(&unpacked)).unwrap();
    assert_eq!(sum1.dex_count, 1);

    fs::copy(fixture("java-strings.dex"), unpacked.join("classes2.dex")).unwrap();
    let sum2 = mgr.open_project(ProjectSpec::new(&unpacked)).unwrap();
    assert_eq!(sum2.dex_count, 2);
    assert_ne!(sum1.id, sum2.id);
}
