//! Stage D5 interactive `ProjectManager` latency & throughput benchmark
//! (`docs/DAEMON.md` §7, `docs/ROADMAP.md` Stage D5).
//!
//! Zero external benchmark dependencies: uses `std::time::Instant` with `harness = false` and prints
//! compact Markdown tables to stdout.
//!
//! Usage:
//! ```text
//! cargo bench -p dexrs-server --bench interactive
//! cargo bench -p dexrs-server --bench interactive -- --filter coroutines --iters 30
//! DEXRS_APKS=/path/a.apk:/path/b.apk cargo bench -p dexrs-server --bench interactive
//! ```

#![forbid(unsafe_code)]
#![allow(
    clippy::print_stdout,
    clippy::print_stderr,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::cast_precision_loss,
    clippy::panic
)]

use std::fs;
use std::hint::black_box;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

use dexrs_ast::NavTarget;
use dexrs_decompile::{FileKey, OutputTarget};
use dexrs_server::{
    ClassFilter, ProjectId, ProjectManager, ProjectSpec, Readiness, RenameKind, StringMatchMode,
    SymbolKindFilter, XrefDirection,
};

const BUNDLED_FIXTURES: &[(&str, OutputTarget)] = &[
    ("java-java17.r8.dex", OutputTarget::Java),
    ("kotlin-coroutines.dex", OutputTarget::Kotlin),
];

static TMP_SEQ: AtomicU64 = AtomicU64::new(0);

struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> Self {
        let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "dexrs-bench-interactive-{}-{tag}-{seq}",
            std::process::id()
        ));
        fs::create_dir_all(&dir).expect("create temp bench dir");
        Self(dir)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[derive(Debug)]
struct Args {
    filter: Option<String>,
    iters: usize,
}

fn parse_args() -> Args {
    let mut filter: Option<String> = None;
    let mut iters: usize = 20;

    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--bench" | "--nocapture" | "--exact" => {}
            "-h" | "--help" => {
                println!(
                    "Usage: interactive [--filter <substr>] [--iters <N>]\n\
                     \n\
                     Options:\n\
                     \x20 --filter <substr>  Run only fixtures/APKs whose name contains <substr>\n\
                     \x20 --iters <N>        Iterations per Level-1 query for p50/p95 (default: 20)\n\
                     \n\
                     Environment:\n\
                     \x20 DEXRS_APKS         Colon-separated APK paths to benchmark after fixtures"
                );
                std::process::exit(0);
            }
            "--filter" => {
                let val = args.next().expect("--filter requires a value");
                filter = Some(val);
            }
            "--iters" => {
                let val = args.next().expect("--iters requires a value");
                iters = val
                    .parse::<usize>()
                    .expect("--iters must be a positive integer")
                    .max(1);
            }
            other => {
                if let Some(val) = other.strip_prefix("--filter=") {
                    filter = Some(val.to_owned());
                } else if let Some(val) = other.strip_prefix("--iters=") {
                    iters = val
                        .parse::<usize>()
                        .expect("--iters must be a positive integer")
                        .max(1);
                } else if !other.starts_with('-') && filter.is_none() {
                    filter = Some(other.to_owned());
                }
            }
        }
    }

    Args { filter, iters }
}

fn matches_filter(name: &str, filter: Option<&str>) -> bool {
    filter.is_none_or(|f| name.contains(f))
}

fn ms(d: Duration) -> f64 {
    d.as_secs_f64() * 1_000.0
}

fn rate(count: usize, d: Duration) -> f64 {
    let secs = d.as_secs_f64();
    if secs <= 0.0 {
        0.0
    } else {
        (count as f64) / secs
    }
}

fn percentile(sorted: &[Duration], pct_num: usize) -> Duration {
    if sorted.is_empty() {
        return Duration::ZERO;
    }
    let idx = ((sorted.len() - 1) * pct_num + 50) / 100;
    sorted[idx.min(sorted.len() - 1)]
}

#[derive(Clone, Copy)]
struct QueryStats {
    p50: Duration,
    p95: Duration,
}

fn bench_query(iters: usize, mut f: impl FnMut()) -> QueryStats {
    let mut samples = Vec::with_capacity(iters);
    for _ in 0..iters {
        let t0 = Instant::now();
        f();
        samples.push(t0.elapsed());
    }
    samples.sort_unstable();
    QueryStats {
        p50: percentile(&samples, 50),
        p95: percentile(&samples, 95),
    }
}

fn pick_sample_class_l1(mgr: &ProjectManager, pid: &ProjectId) -> String {
    let classes = mgr
        .list_classes(pid, &ClassFilter::default(), 200, None)
        .expect("list_classes");
    assert!(!classes.items.is_empty(), "expected classes in project");
    for cls in &classes.items {
        if cls.descriptor.contains('$') {
            continue;
        }
        if let Ok(outline) = mgr.class_outline(pid, &cls.descriptor) {
            if outline
                .outline
                .methods
                .iter()
                .any(|m| m.has_code && m.name.as_ref() != "<init>" && m.name.as_ref() != "<clinit>")
            {
                return cls.descriptor.to_string();
            }
        }
    }
    classes.items[0].descriptor.to_string()
}

fn pick_single_unit_class(mgr: &ProjectManager, pid: &ProjectId, cancel: &AtomicBool) -> String {
    let classes = mgr
        .list_classes(pid, &ClassFilter::default(), 200, None)
        .expect("list_classes");
    let mut fallback: Option<String> = None;
    for cls in &classes.items {
        let Ok(entry) = mgr.planned_file_for_class(pid, cls.class_id, cancel) else {
            continue;
        };
        if !matches!(entry.key, FileKey::Unit(_)) {
            continue;
        }
        if fallback.is_none() {
            fallback = Some(cls.descriptor.to_string());
        }
        if cls.descriptor.contains('$') {
            continue;
        }
        if let Ok(outline) = mgr.class_outline(pid, &cls.descriptor) {
            if outline
                .outline
                .methods
                .iter()
                .any(|m| m.has_code && m.name.as_ref() != "<init>" && m.name.as_ref() != "<clinit>")
            {
                return cls.descriptor.to_string();
            }
        }
    }
    fallback.unwrap_or_else(|| classes.items[0].descriptor.to_string())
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

struct InteractiveRow {
    name: String,
    primary_target: &'static str,
    classes: usize,
    methods: usize,
    open_l1: Duration,
    search_symbols: QueryStats,
    search_strings: QueryStats,
    list_packages: QueryStats,
    get_xrefs: QueryStats,
    plan_java: Duration,
    plan_kotlin: Duration,
    cold_class: Duration,
    warm_ram: Duration,
    warm_dxu: Duration,
    apply_rename: Duration,
    export_all: Duration,
    export_files: usize,
}

fn bench_input(
    name: &str,
    input_path: &Path,
    primary_target: OutputTarget,
    iters: usize,
    export_timeout: Duration,
) -> InteractiveRow {
    let tag = name
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect::<String>();
    let tmp = TempDir::new(&tag);
    let cache_dir = tmp.path().join("cache");
    let alt_cache_dir = tmp.path().join("cache-alt");
    let sidecar = tmp.path().join("bench.dexrs-project.json");
    let alt_sidecar = tmp.path().join("bench-alt.dexrs-project.json");
    let cancel = AtomicBool::new(false);

    let mut primary_spec = ProjectSpec::new(input_path);
    primary_spec.target = primary_target;
    primary_spec.project_file = Some(sidecar);

    let (
        pid,
        classes,
        methods,
        open_l1,
        q_syms,
        q_strs,
        q_pkgs,
        q_xrefs,
        plan_primary,
        sample_cls,
        cold_class,
        warm_ram,
    ) = {
        let mgr = ProjectManager::with_defaults(&cache_dir).expect("create ProjectManager");

        // 1. Cold Level-1 open.
        let t0 = Instant::now();
        let summary = mgr
            .open_project(primary_spec.clone())
            .expect("open_project");
        let open_l1 = t0.elapsed();
        assert_eq!(summary.readiness, Readiness::Indexed);

        let l1_sample_cls = pick_sample_class_l1(&mgr, &summary.id);

        // 2. Level-1 fast-lane queries (p50/p95 over `iters`).
        let q_syms = bench_query(iters, || {
            let res = mgr
                .search_symbols(&summary.id, "a", SymbolKindFilter::All, 50, None)
                .expect("search_symbols");
            black_box(res.items.len());
        });

        let q_strs = bench_query(iters, || {
            let res = mgr
                .search_strings(
                    &summary.id,
                    "a",
                    StringMatchMode::Contains,
                    false,
                    false,
                    50,
                    None,
                    &cancel,
                )
                .expect("search_strings");
            black_box(res.dex_strings.items.len());
        });

        let q_pkgs = bench_query(iters, || {
            let res = mgr
                .list_packages(&summary.id, None, None, 50, None)
                .expect("list_packages");
            black_box(res.items.len());
        });

        let q_xrefs = bench_query(iters, || {
            let res = mgr
                .get_xrefs(
                    &summary.id,
                    &l1_sample_cls,
                    XrefDirection::Both,
                    true,
                    50,
                    None,
                )
                .expect("get_xrefs");
            black_box(res.items.len());
        });

        assert_eq!(
            mgr.status(&summary.id).expect("status").summary.readiness,
            Readiness::Indexed,
            "{name}: Level-1 queries must not trigger Level-2 planning"
        );

        // 3. Level-2 ensure_planned (primary target).
        let t0 = Instant::now();
        mgr.ensure_planned(&summary.id, &cancel)
            .expect("ensure_planned");
        let plan_primary = t0.elapsed();

        let sample_cls = pick_single_unit_class(&mgr, &summary.id, &cancel);

        // 4. Cold single-unit decompile_class (populates RAM + .dxu disk cache).
        let t0 = Instant::now();
        let cold = mgr
            .decompile_class(&summary.id, &sample_cls, false, &cancel)
            .expect("cold decompile_class");
        let cold_class = t0.elapsed();
        assert!(
            !cold.from_disk_cache,
            "{name}: first decompile_class should be cold"
        );
        black_box(cold.text.len());

        // 5. Warm RAM hit (median across `iters`).
        let q_ram = bench_query(iters, || {
            let warm = mgr
                .decompile_class(&summary.id, &sample_cls, false, &cancel)
                .expect("warm RAM decompile_class");
            black_box(warm.text.len());
        });

        (
            summary.id,
            summary.class_count,
            summary.method_count,
            open_l1,
            q_syms,
            q_strs,
            q_pkgs,
            q_xrefs,
            plan_primary,
            sample_cls,
            cold_class,
            q_ram.p50,
        )
    };

    // 6. Fresh ProjectManager over the SAME cache dir -> warm `.dxu` disk cache hit,
    //    live `apply_rename`, and `schedule_export_all`!
    let (warm_dxu, apply_rename, export_all, export_files) = {
        let mgr2 = ProjectManager::with_defaults(&cache_dir).expect("create fresh ProjectManager");
        let sum2 = mgr2
            .open_project(primary_spec.clone())
            .expect("reopen project");
        assert_eq!(sum2.id, pid);
        mgr2.ensure_planned(&sum2.id, &cancel)
            .expect("re-plan project");

        let t0 = Instant::now();
        let warm = mgr2
            .decompile_class(&sum2.id, &sample_cls, false, &cancel)
            .expect("warm .dxu decompile_class");
        let warm_dxu = t0.elapsed();
        assert!(
            warm.from_disk_cache,
            "{name}: expected warm .dxu disk cache hit in fresh ProjectManager"
        );
        black_box(warm.text.len());

        // 7. Live apply_rename latency.
        let apply_rename =
            if let Some((ren_kind, ren_target)) = pick_renamable_target(&mgr2, &sum2.id) {
                let t0 = Instant::now();
                let res = mgr2
                    .apply_rename(&sum2.id, ren_kind, &ren_target, "benchInteractiveRenamed")
                    .expect("apply_rename");
                let elapsed = t0.elapsed();
                assert!(res.changed);
                elapsed
            } else {
                Duration::ZERO
            };

        // 8. schedule_export_all wall time & files/sec.
        let t0 = Instant::now();
        let _ = mgr2
            .schedule_export_all(&sum2.id)
            .expect("schedule_export_all");
        let deadline = t0 + export_timeout;
        let final_exp = loop {
            let st = mgr2.status(&sum2.id).expect("status during export");
            if st.background_export.done {
                break st.background_export;
            }
            assert!(
                Instant::now() < deadline,
                "{name}: schedule_export_all timed out after {:.1}s (status: {:?})",
                export_timeout.as_secs_f64(),
                st.background_export
            );
            std::thread::sleep(Duration::from_millis(1));
        };
        let export_all = t0.elapsed();
        let _ = mgr2.close_project(&sum2.id);

        (warm_dxu, apply_rename, export_all, final_exp.exported_files)
    };

    // 9. Measure Level-2 ensure_planned for the alternate target (Java vs Kotlin).
    let alt_target = match primary_target {
        OutputTarget::Java => OutputTarget::Kotlin,
        OutputTarget::Kotlin => OutputTarget::Java,
    };
    let plan_alt = {
        let mgr_alt =
            ProjectManager::with_defaults(&alt_cache_dir).expect("create alt ProjectManager");
        let mut alt_spec = ProjectSpec::new(input_path);
        alt_spec.target = alt_target;
        alt_spec.project_file = Some(alt_sidecar);
        let sum_alt = mgr_alt.open_project(alt_spec).expect("open alt project");
        let t0 = Instant::now();
        mgr_alt
            .ensure_planned(&sum_alt.id, &cancel)
            .expect("ensure_planned (alt)");
        let elapsed = t0.elapsed();
        let _ = mgr_alt.close_project(&sum_alt.id);
        elapsed
    };

    let (plan_java, plan_kotlin, primary_label) = match primary_target {
        OutputTarget::Java => (plan_primary, plan_alt, "java"),
        OutputTarget::Kotlin => (plan_alt, plan_primary, "kotlin"),
    };

    InteractiveRow {
        name: name.to_owned(),
        primary_target: primary_label,
        classes,
        methods,
        open_l1,
        search_symbols: q_syms,
        search_strings: q_strs,
        list_packages: q_pkgs,
        get_xrefs: q_xrefs,
        plan_java,
        plan_kotlin,
        cold_class,
        warm_ram,
        warm_dxu,
        apply_rename,
        export_all,
        export_files,
    }
}

fn env_apk_paths() -> Vec<PathBuf> {
    std::env::var("DEXRS_APKS")
        .map(|raw| {
            raw.split(':')
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(PathBuf::from)
                .collect()
        })
        .unwrap_or_default()
}

fn print_tables(title: &str, rows: &[InteractiveRow], iters: usize) {
    println!("### {title}\n");
    println!(
        "| Input | Target | Cls | Meth | Open L1 | Syms p50/p95 (N={iters}) | Strs p50/p95 | Pkgs p50/p95 | Xrefs p50/p95 |"
    );
    println!("|---|---|---:|---:|---:|---:|---:|---:|---:|");
    for r in rows {
        println!(
            "| `{}` | {} | {} | {} | {:.2} ms | {:.3}/{:.3} ms | {:.3}/{:.3} ms | {:.3}/{:.3} ms | {:.3}/{:.3} ms |",
            r.name,
            r.primary_target,
            r.classes,
            r.methods,
            ms(r.open_l1),
            ms(r.search_symbols.p50),
            ms(r.search_symbols.p95),
            ms(r.search_strings.p50),
            ms(r.search_strings.p95),
            ms(r.list_packages.p50),
            ms(r.list_packages.p95),
            ms(r.get_xrefs.p50),
            ms(r.get_xrefs.p95),
        );
    }

    println!();
    println!(
        "| Input | Plan Java | Plan Kotlin | Cold Class | Warm RAM | Warm `.dxu` | Apply Rename | Export All (files/s) |"
    );
    println!("|---|---:|---:|---:|---:|---:|---:|---:|");
    for r in rows {
        println!(
            "| `{}` | {:.2} ms | {:.2} ms | {:.2} ms | {:.3} ms | {:.3} ms | {:.2} ms | {:.2} ms ({} files, {:.0}/s) |",
            r.name,
            ms(r.plan_java),
            ms(r.plan_kotlin),
            ms(r.cold_class),
            ms(r.warm_ram),
            ms(r.warm_dxu),
            ms(r.apply_rename),
            ms(r.export_all),
            r.export_files,
            rate(r.export_files, r.export_all),
        );
    }
}

fn main() {
    let args = parse_args();
    let profile = if cfg!(debug_assertions) {
        "dev"
    } else {
        "release"
    };

    let selected_fixtures: Vec<(&'static str, OutputTarget)> = BUNDLED_FIXTURES
        .iter()
        .copied()
        .filter(|(name, _)| matches_filter(name, args.filter.as_deref()))
        .collect();

    if !selected_fixtures.is_empty() {
        let mut rows = Vec::with_capacity(selected_fixtures.len());
        for (name, target) in selected_fixtures {
            let path = dexrs_testkit::fixtures_dir().join(name);
            rows.push(bench_input(
                name,
                &path,
                target,
                args.iters,
                Duration::from_secs(60),
            ));
        }
        print_tables(
            &format!("`dexrs-server` interactive benchmark — bundled fixtures ({profile})"),
            &rows,
            args.iters,
        );
    }

    let apks: Vec<PathBuf> = env_apk_paths()
        .into_iter()
        .filter(|p| {
            let label = p.file_name().map_or_else(
                || p.display().to_string(),
                |n| n.to_string_lossy().into_owned(),
            );
            matches_filter(&label, args.filter.as_deref())
        })
        .collect();

    if !apks.is_empty() {
        let mut apk_rows = Vec::new();
        for apk in &apks {
            if !apk.is_file() {
                eprintln!("skipping missing APK in DEXRS_APKS: {}", apk.display());
                continue;
            }
            let apk_name = apk.file_name().map_or_else(
                || apk.display().to_string(),
                |n| n.to_string_lossy().into_owned(),
            );
            apk_rows.push(bench_input(
                &apk_name,
                apk,
                OutputTarget::Java,
                args.iters,
                Duration::from_secs(600),
            ));
        }
        if !apk_rows.is_empty() {
            println!();
            print_tables(
                &format!(
                    "`dexrs-server` interactive benchmark — real APKs (`DEXRS_APKS`, {profile})"
                ),
                &apk_rows,
                args.iters,
            );
        }
    }
}
