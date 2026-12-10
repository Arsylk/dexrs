//! Integration tests covering all Stage D1 `dexrs-server` core modules together.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic
)]

use std::fs;
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::thread;
use std::time::{Duration, SystemTime};

use dexrs_ast::{AliasTable, ClassAlias, NavKind, NavSpan, NavSpans, NavTarget, SourceMap};
use dexrs_container::Artifact;
use dexrs_decompile::{DecompileOptions, Hooks, decompile_unit, plan};
use dexrs_json::JsonValue;
use dexrs_model::{Program, Role};
use dexrs_server::{
    ArchiveEntry, CachedClassReport, CachedMethodReport, CachedSmali, CachedUnit,
    CallGraphDirection, CancelRegistry, ClassFilter, CommentKind, DeclRefKind, DiskCache,
    EditDelta, HookFactory, Level1Index, LineIndex, MAX_BATCH_LEN, MAX_COMPONENT_BYTES,
    MAX_FRAME_BYTES, MAX_REL_PATH_BYTES, NoopHookFactory, PathDisambiguator, Position, ProjectMeta,
    RenameKind, RequestId, RpcError, RpcMessage, RpcNotification, RpcRequest, RpcResponse,
    SidecarStore, StringMatchMode, SymbolKindFilter, XrefSource, XrefTarget, generate_session_id,
    glob_match, lock_path_for, path_to_uri, read_content_length_message, read_ndjson_message,
    sanitize_comment, sanitize_rel_path, uri_to_path, validate_identifier,
    write_content_length_message, write_ndjson_message,
};

static TEST_SEQ: AtomicU64 = AtomicU64::new(0);

struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> Self {
        let seq = TEST_SEQ.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "dexrs-server-it-{}-{tag}-{seq}",
            std::process::id()
        ));
        fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn load_fixture(name: &str) -> (Artifact, Vec<u8>) {
    let path = dexrs_testkit::fixtures_dir().join(name);
    let raw = fs::read(&path).unwrap();
    let art = Artifact::from_bytes(path, dexrs_container::Bytes::from_vec(raw.clone())).unwrap();
    (art, raw)
}

#[test]
fn end_to_end_snapshot_decompile_cache_materialize_and_line_index() {
    let tmp = TempDir::new("e2e");
    let cache = DiskCache::new(tmp.0.join("cache"));

    // Snapshot real DEX fixture through DiskCache (both inline and blob paths).
    let fixture_path = dexrs_testkit::fixtures_dir().join("java-interfaces.dex");
    let snap = cache.snapshot_input(&fixture_path, 0).unwrap();
    assert!(snap.blob_path.as_ref().is_some_and(|p| p.exists()));

    let artifact = Artifact::from_bytes(&fixture_path, snap.bytes).unwrap();
    let entries = artifact.dex_entries().unwrap();
    let mut program = Program::new();
    for entry in &entries {
        program
            .add_dex(entry.name(), entry.open().unwrap(), Role::Primary)
            .unwrap();
    }
    program.finish().unwrap();
    program.build_xrefs();

    let (plugin_opts, hook_session) = NoopHookFactory.create(&[], &[]).unwrap();
    assert!(plugin_opts.is_empty());
    let hooks: Hooks<'_> = hook_session.hooks();

    let opts = DecompileOptions {
        nav: true,
        local_nav: true,
        ..DecompileOptions::default()
    };
    let planned = plan(&program, &opts, &hooks);
    let first_unit_id = planned.unit_ids().next().unwrap();
    let out = decompile_unit(&program, &planned, first_unit_id, &opts, &hooks).unwrap();

    let project_id = &snap.sha256_hex[..16];
    let _lease = cache.acquire_lease(project_id).unwrap();
    cache
        .write_project_meta(
            project_id,
            &ProjectMeta {
                project_id: project_id.to_owned(),
                input_path: fixture_path.display().to_string(),
                input_sha256: snap.sha256_hex.clone(),
                tool_version: env!("CARGO_PKG_VERSION").to_owned(),
                target: "java".to_owned(),
                last_used_unix: 1_700_000_000,
            },
        )
        .unwrap();
    let meta = cache.read_project_meta(project_id).unwrap().unwrap();
    assert_eq!(meta.project_id, project_id);

    let cached = CachedUnit {
        unit_id: first_unit_id.0,
        top_class: out.top,
        text: out.text.clone().into_boxed_str(),
        source_map: out.source_map.clone(),
        nav: out.nav.clone().unwrap_or_default(),
        local_nav: out
            .local_nav
            .as_deref()
            .unwrap_or(&[])
            .iter()
            .map(dexrs_server::CachedLocalNavSpan::from)
            .collect(),
        methods: out.methods.iter().map(CachedMethodReport::from).collect(),
        classes: out.classes.iter().map(CachedClassReport::from).collect(),
        verdicts: Vec::new(),
        folds: Vec::new(),
        kotlin: None,
    };

    cache.write_unit(project_id, "unit_0", &cached).unwrap();
    let loaded = cache.read_unit(project_id, "unit_0").unwrap().unwrap();
    assert_eq!(loaded, cached);

    // Materialize under cache src/ via sanitized path & round-trip RFC 8089 URI.
    let mut disambig = PathDisambiguator::new();
    let rel = disambig.register(&out.path);
    assert!(rel.len() <= MAX_REL_PATH_BYTES);
    for seg in rel.split('/') {
        assert!(seg.len() <= MAX_COMPONENT_BYTES);
    }
    let mat_path = cache
        .materialize_file(project_id, &rel, loaded.text.as_bytes())
        .unwrap();
    let uri = path_to_uri(&mat_path);
    assert_eq!(uri_to_path(&uri).unwrap(), mat_path);

    // Verify LineIndex over the real decompiled source & NavSpans.
    let line_index = LineIndex::new(&loaded.text);
    for span in &loaded.nav.spans {
        let slice = line_index.utf16_range_to_byte_slice(&loaded.text, span.start, span.end);
        assert!(!slice.is_empty(), "nav span should slice non-empty token");
        let pos = line_index.offset_to_position(span.start);
        assert_eq!(line_index.position_to_offset(pos), span.start);
    }
}

#[test]
fn level1_index_multi_fixture_queries() {
    // Load java-annotations, java-interfaces, java-invoke, java-trycatch, java-strings into one Program.
    let fixture_names = [
        "java-annotations.dex",
        "java-interfaces.dex",
        "java-invoke.dex",
        "java-trycatch.dex",
        "java-strings.dex",
        "kotlin-classes.dex",
    ];
    let artifacts: Vec<(Artifact, Vec<u8>)> =
        fixture_names.iter().map(|n| load_fixture(n)).collect();
    let mut all_entries = Vec::new();
    for (art, _) in &artifacts {
        all_entries.extend(art.dex_entries().unwrap());
    }

    let mut program = Program::new();
    for (i, entry) in all_entries.iter().enumerate() {
        program
            .add_dex(&format!("dex{i}.dex"), entry.open().unwrap(), Role::Primary)
            .unwrap();
    }
    program.finish().unwrap();
    program.build_xrefs();

    let archive = vec![ArchiveEntry {
        name: "lib/arm64-v8a/libnative.so".into(),
        compressed_size: 1000,
        uncompressed_size: 4000,
        is_dir: false,
    }];
    let index = Level1Index::build(&program, &all_entries, archive);
    assert_eq!(index.archive_entries().len(), 1);

    // 1. Package tree roll-up with depth=1 vs full depth.
    let top_pkgs = index.list_packages(None, Some(1), 100, None);
    let full_pkgs = index.list_packages(None, None, 100, None);
    assert!(!top_pkgs.items.is_empty());
    let top_sum: u32 = top_pkgs.items.iter().map(|p| p.class_count).sum();
    let full_sum: u32 = full_pkgs.items.iter().map(|p| p.class_count).sum();
    assert_eq!(top_sum, full_sum);

    // 2. Symbol search with user AliasTable rename lookup.
    let first_cls = program.classes().next().unwrap();
    let mut aliases = AliasTable::new();
    aliases.set_class(
        first_cls.ty,
        ClassAlias::top_level("com.custom", "TokenValidator").renamed("Original"),
    );
    let found = index.search_symbols(
        "TokenVal",
        SymbolKindFilter::Class,
        Some(&aliases),
        20,
        None,
    );
    assert!(
        found
            .items
            .iter()
            .any(|m| m.class_id == first_cls.id && m.printed_name.as_ref() == "TokenValidator"),
        "expected renamed class in search results"
    );
    // Exact/prefix rank should be <= 1.
    let hit = found
        .items
        .iter()
        .find(|m| m.class_id == first_cls.id)
        .unwrap();
    assert_eq!(hit.rank, 1);

    // 3. Annotation & catch-handler declaration refs exist and surface in xrefs_to.
    let mut saw_annotation_ref = false;
    let mut saw_catch_ref = false;
    for tid in program.symbols().type_ids() {
        for r in index.decl_refs_to_type(tid) {
            if matches!(r.kind, DeclRefKind::Annotation { .. }) {
                saw_annotation_ref = true;
                let xrefs = index.xrefs_to(&program, XrefTarget::Type(tid), false, 50, None);
                assert!(xrefs.items.iter().any(|x| x.kind.as_ref() == "annotation"));
            }
            if matches!(r.kind, DeclRefKind::CatchHandler { .. }) {
                saw_catch_ref = true;
                let xrefs = index.xrefs_to(&program, XrefTarget::Type(tid), false, 50, None);
                assert!(
                    xrefs
                        .items
                        .iter()
                        .any(|x| x.kind.as_ref() == "catch_handler")
                );
            }
        }
    }
    assert!(saw_annotation_ref, "expected annotation decl refs");
    assert!(saw_catch_ref, "expected catch_handler decl refs");

    // 4. xrefs_from on a class with methods.
    let cls_with_methods = program
        .classes()
        .find(|c| c.methods.iter().any(|m| m.code.is_some()))
        .unwrap();
    let out_refs = index.xrefs_from(&program, XrefSource::Class(cls_with_methods.id), 100, None);
    assert!(!out_refs.items.is_empty());

    // 5. Memoized callees & bounded call graph.
    let method_with_callees = program
        .classes()
        .flat_map(|c| c.methods.iter())
        .find(|m| program.callees(m.id).next().is_some())
        .unwrap();
    let c1 = index.callees_of(&program, method_with_callees.id);
    let c2 = index.callees_of(&program, method_with_callees.id);
    assert!(Arc::ptr_eq(&c1, &c2), "callees_of must be memoized");
    assert!(!c1.is_empty());

    let cancel = AtomicBool::new(false);
    let cg = index.call_graph(
        &program,
        method_with_callees.id,
        CallGraphDirection::Callees,
        2,
        10,
        &cancel,
    );
    assert!(!cg.edges.is_empty());
    assert!(cg.nodes.len() <= 10);

    // 6. String search modes: Contains, Prefix, Exact, Glob.
    let any_str = index.search_strings(&program, "", StringMatchMode::Contains, true, 5, None);
    assert!(!any_str.items.is_empty());
    let sample_str = &any_str.items[0].value;
    let exact = index.search_strings(&program, sample_str, StringMatchMode::Exact, true, 10, None);
    assert!(exact.items.iter().any(|s| &s.value == sample_str));

    // 7. Kotlin filter + dotted/descriptor class resolution.
    let kt = index.list_classes(
        &program,
        &ClassFilter {
            has_kotlin: Some(true),
            ..ClassFilter::default()
        },
        None,
        50,
        None,
    );
    assert!(!kt.items.is_empty());
    let kt_first = &kt.items[0];
    assert_eq!(
        index.resolve_class(&program, &kt_first.descriptor),
        Some(kt_first.class_id)
    );
    let dotted = program.symbols().java_name(kt_first.type_id);
    assert_eq!(
        index.resolve_class(&program, &dotted),
        Some(kt_first.class_id)
    );
}

#[test]
fn edits_store_concurrent_workers_and_validation() {
    let tmp = TempDir::new("edits");
    let path = tmp.0.join("sample.dexrs-project.json");

    // Create a stale lockfile and verify reclamation before multi-threaded stress.
    let lock = lock_path_for(&path);
    let f = fs::File::create(&lock).unwrap();
    f.set_modified(SystemTime::now() - Duration::from_secs(45))
        .unwrap();
    drop(f);

    let shared_path = Arc::new(path.clone());
    let mut handles = Vec::new();
    for worker in 0..4usize {
        let p = Arc::clone(&shared_path);
        handles.push(thread::spawn(move || {
            let mut store = SidecarStore::open((*p).clone(), None, "sha256hex").unwrap();
            for i in 0..8usize {
                store
                    .mutate(&EditDelta::SetComment {
                        kind: CommentKind::Method,
                        target: format!("Lw{worker}/C;->m{i}()V"),
                        text: format!("worker {worker}\r\nitem {i}\u{202E}safe"),
                    })
                    .unwrap();
            }
        }));
    }
    for h in handles {
        h.join().unwrap();
    }

    let mut final_store = SidecarStore::open(path, None, "sha256hex").unwrap();
    assert_eq!(final_store.edits().comments.methods.len(), 32);
    assert_eq!(final_store.edits().revision, 32);
    final_store
        .mutate(&EditDelta::Rename {
            kind: RenameKind::Class,
            target: "Lw0/C;".to_owned(),
            new_name: "WorkerZero".to_owned(),
        })
        .unwrap();
    assert_eq!(
        final_store
            .edits()
            .renames
            .classes
            .get("Lw0/C;")
            .map(String::as_str),
        Some("WorkerZero")
    );
    assert_eq!(final_store.edits().revision, 33);
    assert_eq!(
        final_store
            .edits()
            .comments
            .methods
            .get("Lw0/C;->m0()V")
            .map(String::as_str),
        Some("worker 0\nitem 0safe")
    );

    assert!(validate_identifier("validName").is_ok());
    assert!(validate_identifier("<clinit>").is_err());
    assert!(validate_identifier("when").is_err());
    assert_eq!(sanitize_comment("a\u{2028}b\u{0000}c").unwrap(), "a\nbc");
}

#[test]
fn rpc_framing_cancellation_and_session_ids() {
    // Content-Length + NDJSON round-trips with both Int and Str IDs.
    let req_int = RpcMessage::Request(RpcRequest {
        id: RequestId::Int(1),
        method: "textDocument/hover".to_owned(),
        params: Some(JsonValue::object([("line", JsonValue::int(4))])),
    });
    let req_str = RpcMessage::Request(RpcRequest {
        id: RequestId::Str("1".into()),
        method: "tools/call".to_owned(),
        params: None,
    });
    let notif = RpcMessage::Notification(RpcNotification {
        method: "initialized".to_owned(),
        params: None,
    });
    let resp = RpcMessage::Response(RpcResponse::err(
        Some(RequestId::Int(1)),
        dexrs_server::REQUEST_CANCELLED,
        "cancelled",
    ));

    let mut cl_buf = Vec::new();
    for m in [&req_int, &req_str, &notif, &resp] {
        write_content_length_message(&mut cl_buf, m).unwrap();
    }
    let mut cl_reader = Cursor::new(cl_buf);
    assert_eq!(
        read_content_length_message(&mut cl_reader, MAX_FRAME_BYTES)
            .unwrap()
            .unwrap(),
        req_int
    );
    assert_eq!(
        read_content_length_message(&mut cl_reader, MAX_FRAME_BYTES)
            .unwrap()
            .unwrap(),
        req_str
    );
    assert_eq!(
        read_content_length_message(&mut cl_reader, MAX_FRAME_BYTES)
            .unwrap()
            .unwrap(),
        notif
    );
    assert_eq!(
        read_content_length_message(&mut cl_reader, MAX_FRAME_BYTES)
            .unwrap()
            .unwrap(),
        resp
    );

    let mut nd_buf = Vec::new();
    write_ndjson_message(&mut nd_buf, &req_str).unwrap();
    let mut nd_reader = Cursor::new(nd_buf);
    assert_eq!(
        read_ndjson_message(&mut nd_reader, MAX_FRAME_BYTES)
            .unwrap()
            .unwrap(),
        req_str
    );

    // Batch limit enforcement.
    let over_batch = format!(
        "[{}]",
        vec![r#"{"jsonrpc":"2.0","method":"ping"}"#; MAX_BATCH_LEN + 1].join(",")
    );
    assert!(matches!(
        RpcMessage::parse(&over_batch),
        Err(RpcError::InvalidRequest(_))
    ));

    // Concurrent cancel propagation.
    let registry = CancelRegistry::new();
    let guard = registry.register(RequestId::Int(99));
    let token = guard.token();
    let reg_clone = registry.clone();
    let canceller = thread::spawn(move || {
        assert!(reg_clone.cancel(&RequestId::Int(99)));
    });
    canceller.join().unwrap();
    assert!(token.load(Ordering::SeqCst));
    drop(guard);
    assert_eq!(registry.active_count(), 0);

    // 128-bit session ID format.
    let sid = generate_session_id();
    assert_eq!(sid.len(), 32);
    assert!(sid.chars().all(|c| c.is_ascii_hexdigit()));

    // Sanity check glob & URI & LineIndex helpers exported at crate root.
    assert!(glob_match("com.*.Main*", "com.example.MainActivity", true));
    assert_eq!(sanitize_rel_path("com/CON.java"), "com/_CON.java");
    let li = LineIndex::new("a\r\n😀b");
    assert_eq!(
        li.offset_to_position(5),
        Position {
            line: 1,
            character: 2
        }
    );
    assert_eq!(li.utf16_range_to_byte_slice("a\r\n😀b", 3, 5), "😀");

    // Smali & NavSpans sanity.
    let _ = CachedSmali {
        class_id: dexrs_model::ClassId(0),
        text: ".class La;".into(),
        method_spans: Vec::new(),
    };
    let _ = NavSpans {
        spans: vec![NavSpan {
            start: 0,
            end: 1,
            kind: NavKind::Type,
            target: NavTarget::Type(dexrs_model::TypeId(0)),
        }],
    };
    let _ = SourceMap::default();
    assert_eq!(
        uri_to_path("file:///c%3A/a/b.java").unwrap(),
        Path::new(r"C:\a\b.java")
    );
}

#[test]
fn level1_index_hierarchy_overrides_and_framework_components_on_external_dex() {
    let (artifact, _raw) = load_fixture("external-v037.dex");
    let entries = artifact.dex_entries().unwrap();
    let framework = dexrs_decompile::embedded_framework().unwrap();

    let mut program = Program::new();
    program.set_framework(&framework).unwrap();
    for entry in &entries {
        program
            .add_dex(entry.name(), entry.open().unwrap(), Role::Primary)
            .unwrap();
    }
    program.finish().unwrap();
    program.build_xrefs();

    let index = Level1Index::build(&program, &entries, Vec::new());

    // Verify hierarchy walk terminates cleanly and finds Object as a supertype for defined classes.
    if let Some(cls) = program.classes().find(|c| c.superclass.is_some()) {
        let supers = index.supertypes(&program, cls.ty, 8);
        assert!(!supers.is_empty());
    }

    // Verify override_closure is reflexive and handles virtual methods.
    if let Some(m) = program
        .classes()
        .flat_map(|c| c.methods.iter())
        .find(|m| !m.is_direct)
    {
        let closure = index.override_closure(&program, m.id);
        assert!(closure.contains(&m.id));
    }

    // Verify native_methods matches ACC_NATIVE across all defined methods.
    let expected_native = program
        .classes()
        .flat_map(|c| c.methods.iter())
        .filter(|m| m.access.is_native())
        .count();
    assert_eq!(index.native_methods().len(), expected_native);

    // Every discovered Android component must be a valid defined class.
    for comp in index.android_components() {
        assert!(program.get_class_by_id(comp.class_id).is_some());
        assert!(!comp.kind.as_str().is_empty());
    }
}

#[test]
fn regression_security_concurrency_and_fallback_guarantees() {
    // 1. 4-slash UNC and Windows device-namespace URIs rejected.
    assert!(uri_to_path("file:////evil-host/share/app.apk").is_err());
    assert!(uri_to_path("file:///%2Fevil-host/share/app.apk").is_err());
    assert!(uri_to_path("file:///%5Cevil-host/share/app.apk").is_err());
    assert!(uri_to_path("file:////%3F/C:/Windows/win.ini").is_err());
    assert!(uri_to_path("file:////./PhysicalDrive0").is_err());

    // 2. Concurrent materialize_file racing into the same brand-new nested package.
    let tmp = TempDir::new("reg-concurrent-mat");
    let cache = DiskCache::new(tmp.0.join("cache"));
    let mut handles = Vec::new();
    for i in 0..8usize {
        let c = cache.clone();
        handles.push(thread::spawn(move || {
            let rel = format!("com/race/pkg/sub/Unit{i}.java");
            let data = format!("class Unit{i} {{}}");
            let p = c
                .materialize_file("race_proj", &rel, data.as_bytes())
                .unwrap();
            assert_eq!(fs::read(p).unwrap(), data.as_bytes());
        }));
    }
    for h in handles {
        h.join().unwrap();
    }

    // 3. Symlink in evict_lru never deletes external files.
    #[cfg(unix)]
    {
        let external = tmp.0.join("external_keep");
        fs::create_dir_all(&external).unwrap();
        let keep_file = external.join("precious.txt");
        fs::write(&keep_file, vec![b'K'; 2048]).unwrap();

        let proj_dir = cache.project_dir("symlink_proj").unwrap();
        fs::create_dir_all(&proj_dir).unwrap();
        std::os::unix::fs::symlink(&external, proj_dir.join("units")).unwrap();

        let _ = cache.evict_lru(0).unwrap();
        assert!(
            keep_file.exists(),
            "symlink target outside cache must survive evict_lru"
        );
    }

    // 4. Read-only fallback preserves primary edits and persists across reopen.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;

        let ro_dir = tmp.0.join("ro_dir");
        let fb_dir = tmp.0.join("fb_dir");
        fs::create_dir_all(&ro_dir).unwrap();
        let primary = ro_dir.join("app.dexrs-project.json");
        let fallback = fb_dir.join("edits.json");

        {
            let mut s = SidecarStore::open(primary.clone(), Some(fallback.clone()), "sha").unwrap();
            s.mutate(&EditDelta::Rename {
                kind: RenameKind::Class,
                target: "La/First;".to_owned(),
                new_name: "FirstRenamed".to_owned(),
            })
            .unwrap();
        }
        fs::set_permissions(&ro_dir, fs::Permissions::from_mode(0o555)).unwrap();
        let mut s2 = SidecarStore::open(primary.clone(), Some(fallback.clone()), "sha").unwrap();
        let res = s2.mutate(&EditDelta::Rename {
            kind: RenameKind::Class,
            target: "La/Second;".to_owned(),
            new_name: "SecondRenamed".to_owned(),
        });
        let reopened = SidecarStore::open(primary, Some(fallback), "sha");
        let _ = fs::set_permissions(&ro_dir, fs::Permissions::from_mode(0o755));

        assert!(res.is_ok(), "{res:?}");
        let reopened = reopened.unwrap();
        assert_eq!(
            reopened
                .edits()
                .renames
                .classes
                .get("La/First;")
                .map(String::as_str),
            Some("FirstRenamed")
        );
        assert_eq!(
            reopened
                .edits()
                .renames
                .classes
                .get("La/Second;")
                .map(String::as_str),
            Some("SecondRenamed")
        );
    }
}
